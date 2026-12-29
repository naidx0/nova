//! An isolated computer for a simulator walk. Only the ephemeral loopback URL goes to stdout.
//! The control socket offers a pairing code and counts. Every desk action crosses the real road.
#![forbid(unsafe_code)]
#[path = "phone/inbox.rs"]
mod inbox;
#[path = "phone/projects.rs"]
mod projects;
#[path = "phone/report.rs"]
mod report;
#[path = "../tests/support/mod.rs"]
mod support;
#[cfg(test)]
#[path = "phone/tests.rs"]
mod tests;
#[path = "../tests/simulated/window.rs"]
#[allow(dead_code)]
mod window;

use iroh::{Endpoint, RelayMode, RelayUrl, endpoint::presets};
use iroh_relay::server::{RelayConfig, Server, ServerConfig};
use nova_host::{Limits, Options, Pretend, Within};
use nova_road::{Device, Identity};
use serde_json::{Value, json};
use std::{
    error::Error,
    io::Write,
    net::{Ipv4Addr, SocketAddr},
    path::Path,
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};
use window::{Saved, Window};

type Trial<T> = Result<T, Box<dyn Error>>;

async fn relay(address: SocketAddr) -> Trial<Server> {
    let mut cfg = ServerConfig::default();
    cfg.relay = Some(RelayConfig::new(address));
    Ok(Server::spawn(cfg).await?)
}

async fn online(url: &str) -> Trial<Device> {
    let mode = RelayMode::Custom(url.parse::<RelayUrl>()?.into());
    let builder = Endpoint::builder(presets::Minimal).clear_ip_transports();
    let device = Identity::open(support::Memory::new())?.bind(builder, mode).await?;
    timeout(Duration::from_secs(15), device.wait_online()).await?;
    Ok(device)
}

// Give the single pretend agent a list a person could actually choose from.
// Use the desk's own default on this computer, as for a new chat on the phone.
fn models(folder: &Path, laptop: bool) -> Trial<()> {
    let mut choices = ["GPT-6.3 Astra", "Opus 5.6"];
    if laptop {
        choices.reverse();
    }
    std::fs::write(folder.join("pretend-models"), choices.join("\n"))?;
    Ok(())
}

fn conversation(pick: Option<nova_model::Pick>) -> nova_model::Kind {
    nova_model::Kind::Thread { pick }
}

async fn session(folder: &Path) -> Trial<nova_model::ThingId> {
    let mut owner = Window::new(nova_link::Local::of(folder)?, Saved::new(), 31);
    owner.until(|w| w.listed && w.here() && w.agents).await.map_err(|_| "owner list")?;
    let id = owner.desk.new_tab(nova_desk::Strip::Agent);
    let pick = owner.desk.pick_of(id);
    owner.desk.start(id, conversation(pick), "Harbour lights");
    owner
        .until(|w| w.desk.thing(id).is_some_and(|t| t.rev > 0 && t.name == "Harbour lights"))
        .await
        .map_err(|_| "create remote thread")?;
    Ok(id)
}

// The computer asks while the phone has a different conversation open.
async fn permission(folder: &Path, id: nova_model::ThingId) -> Trial<()> {
    let mut owner = Window::new(nova_link::Local::of(folder)?, Saved::new(), 32);
    owner.until(|w| w.listed && w.here() && w.agents).await.map_err(|_| "owner list")?;
    owner.open(id).await.map_err(|_| "read original session")?;
    owner.say(id, "Verify the chart").map_err(|_| "request a check")?;
    owner.until(|w| w.desk.questions(id).iter().any(|q| q.wants.is_some())).await.map_err(|_| "permission")?;
    Ok(())
}

// Four more sessions beside the original one and the one started from the phone.
async fn day(folder: &Path) -> Trial<()> {
    let mut owner = Window::new(nova_link::Local::of(folder)?, Saved::new(), 33);
    owner.until(|w| w.listed && w.here() && w.agents).await.map_err(|_| "owner list")?;
    for (name, prompt) in [
        ("Route notes", ""),
        ("Departure board", "Check the ferry times"),
        ("Dock colours", "Brighten the pier labels"),
        ("Harbour map", "Refresh the map"),
    ] {
        let id = owner.desk.new_tab(nova_desk::Strip::Agent);
        let pick = owner.desk.pick_of(id);
        owner.desk.start(id, conversation(pick), name);
        owner
            .until(|w| w.desk.thing(id).is_some_and(|t| t.rev > 0 && t.name == name))
            .await
            .map_err(|_| "make session")?;
        if prompt.is_empty() {
            continue;
        }
        owner.say(id, prompt).map_err(|_| "seed a turn")?;
        owner
            .until(|w| match name {
                "Departure board" => {
                    w.desk.thing(id).is_some_and(|t| matches!(t.mark, nova_model::Mark::Working { .. }))
                }
                "Harbour map" => !w.desk.questions(id).is_empty(),
                _ => {
                    w.view(id).iter().any(|(own, text)| !own && text.contains("+let opacity = 1.0"))
                        && w.desk.thing(id).is_some_and(|t| !matches!(t.mark, nova_model::Mark::Working { .. }))
                }
            })
            .await
            .map_err(|_| "reach requested state")?;
    }
    Ok(())
}

// Neither an invitation nor a session identifier belongs in the evidence.
fn proof(device: &Device, turns: &Path) -> Trial<Value> {
    let peers = device.devices()?;
    let mut relay = false;
    let (mut up, mut down) = (0, 0);
    for peer in &peers {
        if let Some(path) = device.path(peer.id)? {
            relay |= path.relay;
            up += path.received;
            down += path.sent;
        }
    }
    let log = match std::fs::read_to_string(turns) {
        Ok(log) => log,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    let sent = log.lines().filter(|l| l.starts_with("say ")).count();
    let allowed = log.lines().filter(|l| l.starts_with("answer ") && l.ends_with(" Allow")).count();
    let steered = log.lines().filter(|l| *l == "steer Try the east pier").count();
    let stopped = log.lines().filter(|l| *l == "stop").count();
    Ok(json!({"paired":peers.len(),"sent":sent,"relay":relay,"up":up,"down":down,
        "allowed":allowed,"steered":steered,"stopped":stopped}))
}

// Never serve a browser origin or a host name that resolves to the loopback address.
async fn request(socket: &mut TcpStream) -> Trial<String> {
    let mut buf = [0; 8192];
    let mut n = 0;
    while !buf[..n].ends_with(b"\r\n\r\n") {
        let count = socket.read(&mut buf[n..]).await?;
        if count == 0 {
            return Err("incomplete request".into());
        }
        n += count;
    }
    let mut lines = std::str::from_utf8(&buf[..n])?.lines();
    let action = lines.next().ok_or("missing request")?.strip_suffix(" HTTP/1.1").ok_or("version")?;
    let local = socket.local_addr()?.to_string();
    let mut host = false;
    for (name, value) in lines.filter_map(|line| line.split_once(':')) {
        if name.eq_ignore_ascii_case("Origin") {
            return Err("browser origin".into());
        }
        if name.eq_ignore_ascii_case("Host") {
            if host || value.trim() != local {
                return Err("host".into());
            }
            host = true;
        }
    }
    if !host {
        return Err("no host".into());
    }
    Ok(action.into())
}

// One prompt and 1,999 distinct messages in the same open conversation.
// Each "say" starts a new item, unlike the increments of the logbook.
fn archive() -> String {
    let entries = [
        "The last ferry left on time.",
        "The backup light came on when we switched off the main supply.",
        "Both ramps passed inspection.",
        "The morning crew checked the west pier and replaced a damaged marker.",
    ];
    let mut script = String::new();
    for (n, entry) in (1..=1_998).zip(entries.iter().cycle()) {
        script.push_str(&format!("say Entry {n}. {entry}\n"));
    }
    script.push_str("say End of archive.");
    script
}

// One answer in 200 increments. The last line is visible only when the entire log arrives.
fn logbook() -> String {
    let page = [
        "The pier lights passed inspection before the first ferry arrived.",
        "A second check confirmed full contrast in the dark theme.",
        "The outer buoys remained visible even during the morning fog.",
        "All four stations reported matching timings for the next crossing.",
    ].join(" ");
    let mut script = String::new();
    for i in 1..=200 {
        let start = if i == 1 { "say " } else { "sleep 50\nmore \\n\\n" };
        let end = if i == 200 {
            "\\nAll harbour checks are complete and the log is closed."
        } else {
            " The next crew will repeat these checks after high tide."
        };
        script.push_str(&format!("{start}{page}{end}\n"));
    }
    script
}

fn computer(folder: &Path, name: &str, laptop: bool, device: &Device, plays: &Value) -> Trial<Within> {
    models(folder, laptop)?;
    std::fs::write(folder.join("plays.json"), plays.to_string())?;
    let options = Options {
        folder: folder.into(),
        name: name.into(),
        limits: Limits { mail: Duration::from_millis(350), ..Limits::default() },
        agents: vec![Arc::new(Pretend { log: folder.join("turns") })],
        tools: None,
        outside: vec![],
        keys: None,
    };
    Ok(Within::on_computer(options, Some(Box::new(device.door())), laptop))
}

async fn serve(listener: TcpListener) -> Trial<()> {
    let first = relay((Ipv4Addr::LOCALHOST, 0).into()).await?;
    let address = first.http_addr().ok_or("no relay")?;
    let mut server = Some(first);
    let url = format!("http://{address}");
    let device = online(&url).await?;
    let room = tempfile::tempdir()?;
    let folder = nova_model::files::real(room.path())?;
    let turns = folder.join("turns");
    // Hold a real partial response until the walk has seen it, regardless of simulator speed.
    let mut plays = json!({
        "Check the ferry times": "run cargo test --test departures ## Compare the island routes\nwait",
        "Brighten the pier labels": concat!(
            "ran cargo test --test colours => 4 passed\nsay The pier labels now use full contrast.\\n\\n",
            "~~~diff\\n--- a/Views/Pier.swift\\n+++ b/Views/Pier.swift\\n@@ -17 +17 @@\\n",
            "-let opacity = 0.4\\n+let opacity = 1.0\\n",
            "--- a/Tests/PierTests.swift\\n+++ b/Tests/PierTests.swift\\n@@ -23 +23 @@\\n",
            "-#expect(opacity == 0.4)\\n+#expect(opacity == 1.0)\\n~~~"
        ),
        "Refresh the map": "ask make map-tiles",
        "Check the beacon": "say The beacon\nhold\nmore \\sis offline.\nask cargo test --test beacon\nwait",
        "Check again": "say The light is back.",
        "Read the logbook": logbook(),
        "Read the archive": archive(),
        "Check the tide": "say High tide at noon.",
        "Verify the chart": "ask cargo test --test chart\nfail The tide table is missing."
    });
    for (_, prompt, play) in inbox::TURNS {
        plays[prompt] = play.into();
    }
    projects::scripts(&mut plays);
    let _host = computer(&folder, "Studio", false, &device, &plays)?;
    let mut laptop = None;
    let harbour = timeout(Duration::from_secs(20), session(&folder)).await??;
    println!("http://{}", listener.local_addr()?);
    std::io::stdout().flush()?;
    loop {
        let (mut socket, _) = listener.accept().await?;
        let Ok(Ok(action)) = timeout(Duration::from_secs(3), request(&mut socket)).await else { continue };
        let body = match action.as_str() {
            "GET /relay" => json!({"relay":url}),
            "GET /invite" => {
                let invite = device.invite().await?;
                json!({"relay":url,"link":invite.link(),"digits":invite.digits()})
            }
            "GET /invite2" => {
                if laptop.is_none() {
                    laptop = Some(timeout(Duration::from_secs(20), projects::Laptop::new(&url, &plays)).await??);
                }
                let Some(second) = &laptop else { continue };
                let invite = second.device.invite().await?;
                json!({"relay":url,"link":invite.link(),"digits":invite.digits()})
            }
            "GET /proof" => {
                let mut report = proof(&device, &turns)?;
                if let Some(second) = &laptop {
                    report["secondPaired"] = second.device.devices()?.len().into();
                }
                report
            }
            "POST /projects" => {
                let Some(second) = &laptop else { continue };
                timeout(Duration::from_secs(30), projects::fill(&folder, harbour, second)).await??;
                json!(true)
            }
            "POST /continue" => {
                std::fs::write(folder.join("go"), [])?;
                json!(true)
            }
            "POST /day" => {
                timeout(Duration::from_secs(20), day(&folder)).await??;
                json!(true)
            }
            "POST /inbox" => {
                timeout(Duration::from_secs(20), inbox::fill(&folder)).await??;
                json!(true)
            }
            "POST /permission" => {
                timeout(Duration::from_secs(15), permission(&folder, harbour)).await??;
                json!(true)
            }
            "POST /pause" => {
                if let Some(active) = server.take() {
                    active.shutdown().await?;
                }
                json!(true)
            }
            "POST /resume" => {
                if server.is_none() {
                    // Nova can already deliver the queued turn over a fresh connection
                    // while the home relay is backing off. Acknowledge the listener now.
                    // The walk checks the reply and the selected route together.
                    server = Some(relay(address).await?);
                }
                json!(true)
            }
            "POST /quit" => json!(true),
            _ => continue,
        }
        .to_string();
        let headers = format!(
            "HTTP/1.1 200 OK\r\nCache-Control: no-store\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        // URLSession may cancel after sending its request. Only this connection is lost.
        let response = async {
            socket.write_all(headers.as_bytes()).await?;
            socket.write_all(body.as_bytes()).await?;
            socket.shutdown().await
        };
        let _ = timeout(Duration::from_secs(3), response).await;
        if action == "POST /quit" {
            break;
        }
    }
    if let Some(second) = laptop {
        second.device.close().await;
    }
    device.close().await;
    if let Some(active) = server {
        active.shutdown().await?;
    }
    Ok(())
}

#[tokio::main(worker_threads = 2)]
async fn main() -> Trial<()> {
    serve(TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?).await
}
