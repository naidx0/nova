//! Private pipe for tools/two.py. Only the parent holds the temporary key store across crashes.
#![forbid(unsafe_code)]
#[path = "../tests/support/mod.rs"]
mod support;
use iroh::{
    Endpoint, EndpointAddr, RelayMode,
    endpoint::{AfterHandshakeOutcome, BeforeConnectOutcome, Connection, EndpointHooks, Side, presets},
};
use nova_host::{Limits, Options, Pretend};
use nova_link::{Local, Road, connect_waking};
use nova_model::Up;
use nova_road::{Identity, KeyStore};
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, IsTerminal, Write},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};
use tokio::sync::{Notify, mpsc::UnboundedSender};

fn emit(v: Value) {
    let mut out = io::stdout().lock();
    if writeln!(out, "{v}").and_then(|()| out.flush()).is_err() {
        std::process::exit(1);
    }
}

#[derive(Debug)]
struct Timing;
impl EndpointHooks for Timing {
    async fn before_connect(&self, _: &EndpointAddr, _: &[u8]) -> BeforeConnectOutcome {
        emit(json!(["phase", "connect"]));
        BeforeConnectOutcome::Accept
    }

    async fn after_handshake(&self, peer: &Connection) -> AfterHandshakeOutcome {
        emit(json!(["phase", if peer.side() == Side::Client { "outgoing" } else { "incoming" }]));
        AfterHandshakeOutcome::accept()
    }
}

async fn bind(keys: Arc<support::Memory>, relay: bool) -> io::Result<nova_road::Device> {
    let builder = Endpoint::builder(presets::Minimal).hooks(Timing);
    let mode = match std::env::var("TWO_RELAY") {
        Ok(url) => RelayMode::Custom(url.parse::<iroh::RelayUrl>().map_err(io::Error::other)?.into()),
        Err(_) => RelayMode::Default,
    };
    let device = Identity::open(keys)?.bind(if relay { builder.clear_ip_transports() } else { builder }, mode).await?;
    assert_eq!(device.sockets().is_empty(), relay);
    emit(json!(["phase", "bound"]));
    Ok(device)
}

// Hold the same window and outbox when the test replaces the local transport.
struct Routes(tokio::sync::watch::Receiver<Option<nova_road::Road>>);
impl Road for Routes {
    fn patience(&self) -> Duration {
        self.0.borrow().as_ref().map_or(Duration::ZERO, Road::patience)
    }

    fn dial(&self) -> nova_link::Later<'_, io::Result<Box<dyn nova_link::Stream>>> {
        Box::pin(async {
            let mut routes = self.0.clone();
            let route = routes
                .wait_for(Option::is_some)
                .await
                .map_err(|_| io::ErrorKind::BrokenPipe)?
                .clone()
                .ok_or(io::ErrorKind::NotConnected)?;
            emit(json!(["phase", "dial"]));
            route.dial().await
        })
    }
}

fn watch(road: impl Road, side: &'static str, press: Arc<Notify>) -> UnboundedSender<Up> {
    let (up, mut down) = connect_waking(road, "walk", press);
    tokio::spawn(async move {
        while let Some(msg) = down.recv().await {
            emit(json!([side, msg]));
        }
    });
    up
}

/// A relay on this computer alone, until whoever started it ends it.
#[cfg(feature = "relay-test")]
async fn relay(port: u16) -> io::Result<()> {
    use iroh_relay::server::{RelayConfig, Server, ServerConfig};
    let mut settings = ServerConfig::default();
    settings.relay = Some(RelayConfig::new((std::net::Ipv4Addr::LOCALHOST, port)));
    let server = Server::spawn(settings).await.map_err(io::Error::other)?;
    emit(json!(["relay", format!("http://{}", server.http_addr().ok_or(io::ErrorKind::NotFound)?)]));
    std::future::pending().await
}

#[tokio::main(worker_threads = 2)]
async fn main() -> io::Result<()> {
    #[cfg(feature = "relay-test")]
    if let Some(port) = std::env::args().nth(1) {
        return relay(port.parse().map_err(io::Error::other)?).await;
    }
    if io::stdin().is_terminal() || io::stdout().is_terminal() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let folder = PathBuf::from(std::env::var_os("TWO_HOME").ok_or(io::ErrorKind::NotFound)?);
    let mut lines = io::stdin().lock().lines();
    let keys = support::Memory::new();
    if let Some(record) = serde_json::from_str::<Option<Vec<u8>>>(&lines.next().ok_or(io::ErrorKind::UnexpectedEof)??)?
    {
        keys.replace(&record)?;
    }
    let mut device = bind(keys.clone(), std::env::var_os("TWO_DIRECT").is_none()).await?;
    let (routes, _) = tokio::sync::watch::channel(None);
    let options = Options {
        folder: folder.clone(),
        name: "walk".into(),
        agents: vec![Arc::new(Pretend { log: folder.join("pretend.log") })],
        limits: Limits::default(),
        tools: std::env::var_os("TWO_MCP").map(|exe| (exe.into(), vec!["mcp".into(), folder.display().to_string()])),
        outside: vec![],
        keys: None,
    };
    let door = device.door();
    tokio::spawn(async move {
        let _ = nova_host::run_with_door(options, Some(Box::new(door))).await;
        std::process::exit(2);
    });
    tokio::time::timeout(Duration::from_secs(20), device.wait_online()).await?;
    let local = watch(Local::of(&folder)?, "local", Arc::default());
    let (mut remote, press) = (None, Arc::new(Notify::new()));
    emit(json!(["ready", true]));
    for line in lines {
        let cmd: Value = serde_json::from_str(&line?)?;
        let answer = match cmd[0].as_str().unwrap_or_default() {
            "offer" => {
                let offer = if cmd[1].is_null() {
                    device.invite().await?
                } else {
                    device.invite_thread(serde_json::from_value(cmd[1].clone())?).await?
                };
                json!([offer.link(), offer.digits()])
            }
            "pair" => match device.pair(cmd[1].as_str().unwrap_or_default(), cmd[2].as_str().unwrap_or_default()).await
            {
                Ok(road) => {
                    routes.send_replace(Some(road));
                    remote = Some(watch(Routes(routes.subscribe()), "remote", press.clone()));
                    Value::Null
                }
                Err(e) => json!(e.to_string()),
            },
            "switch" => {
                routes.send_replace(None);
                device.close().await;
                device = bind(keys.clone(), cmd[1].as_bool().ok_or(io::ErrorKind::InvalidInput)?).await?;
                tokio::time::timeout(Duration::from_secs(15), device.wait_online()).await?;
                let peer = device.devices()?.into_iter().find(|p| p.outgoing).ok_or(io::ErrorKind::NotFound)?;
                routes.send_replace(Some(device.road(peer.id)?));
                Value::Null
            }
            "save" => {
                emit(json!(["store", keys.read()?.as_deref()]));
                Value::Null
            }
            "press" => {
                press.notify_waiters();
                continue;
            }
            "look" => {
                let device = device.clone();
                tokio::spawn(async move { device.look().await });
                continue;
            }
            "path" => {
                let mut paths = vec![];
                for peer in device.devices()? {
                    if let Some(p) = device.path(peer.id)? {
                        paths.push(json!([p.relay, p.sent, p.received]));
                    }
                }
                json!(paths)
            }
            "log" => json!(
                std::fs::read_to_string(folder.join("pretend.log"))?
                    .lines()
                    .filter(|s| s.starts_with("say "))
                    .collect::<Vec<_>>()
            ),
            "local" | "remote" => {
                let up = if cmd[0] == "local" { &local } else { remote.as_ref().ok_or(io::ErrorKind::NotConnected)? };
                for msg in cmd.as_array().ok_or(io::ErrorKind::InvalidInput)?.iter().skip(1) {
                    up.send(serde_json::from_value(msg.clone())?).map_err(|_| io::ErrorKind::BrokenPipe)?;
                }
                continue;
            }
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        };
        emit(json!(["reply", answer]));
    }
    Ok(())
}
