//! Two real processes. Only fabricated turns enter the relay. The invitation travels through an anonymous pipe.
#![forbid(unsafe_code)]
#[cfg(feature = "relay-test")]
#[path = "travel/phone.rs"]
mod phone;
#[cfg(feature = "relay-test")]
#[path = "../tests/support/scan.rs"]
mod scan;
#[path = "../tests/support/mod.rs"]
mod support;
#[cfg(feature = "relay-test")]
#[path = "travel/visit.rs"]
mod visit;
#[path = "../tests/simulated/window.rs"]
#[allow(dead_code)]
mod window;

use iroh::{Endpoint, RelayMode, endpoint::presets};
use nova_host::{Limits, Options, Pretend};
use nova_road::{Device, Identity};
use std::{
    io::{self, IsTerminal, Read, Write},
    process::{Command, ExitCode, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::time::{sleep, timeout};
use window::{Saved, Window};
use zeroize::Zeroizing;

const TURN: &str = "say copper-mango-718\ntype 8";
const REPLY: &str = "Typing: 1 2 3 4 5 6 7 8";
type Trial<T> = Result<T, &'static str>;

async fn endpoint() -> Trial<Device> {
    let identity = Identity::open(support::Memory::new()).map_err(|_| "temporary identity")?;
    let builder = Endpoint::builder(presets::Minimal).clear_ip_transports();
    let ep = identity.bind(builder, RelayMode::Default).await.map_err(|_| "bind relay")?;
    if !ep.sockets().is_empty() {
        return Err("a direct socket exists");
    }
    timeout(Duration::from_secs(15), ep.wait_online()).await.map_err(|_| "no home relay")?;
    Ok(ep)
}

fn launcher() -> Trial<()> {
    if io::stdout().is_terminal() || io::stdin().is_terminal() {
        return Err("the invitation needs a private pipe");
    }
    let mut start = [0u8; 5];
    io::stdin().read_exact(&mut start).map_err(|_| "no launcher")?;
    if &start != b"begin" {
        return Err("wrong launcher");
    }
    Ok(())
}

fn handoff(offer: nova_road::Invitation) -> Trial<()> {
    let mut pipe = io::stdout().lock();
    pipe.write_all(&(offer.link().len() as u16).to_be_bytes())
        .and_then(|_| pipe.write_all(offer.link().as_bytes()))
        .and_then(|_| pipe.write_all(offer.digits().as_bytes()))
        .and_then(|_| pipe.flush())
        .map_err(|_| "send invitation")
}

async fn host() -> Trial<()> {
    launcher()?;
    let dir = tempfile::tempdir().map_err(|_| "test folder")?;
    let device = endpoint().await?;
    let log = dir.path().join("pretend.log");
    let options = Options {
        folder: dir.path().into(),
        name: "pretend".into(),
        agents: vec![Arc::new(Pretend { log: log.clone() })],
        limits: Limits::default(),
        tools: None,
        outside: vec![],
        keys: None,
    };
    let engine = tokio::spawn(nova_host::run_with_door(options, Some(Box::new(device.door()))));
    handoff(device.invite().await.map_err(|_| "invitation")?)?;
    let mut observed = false;
    let mut finished = false;
    // Keep serving until the window received the reply and closed the connection.
    for _ in 0..600 {
        if engine.is_finished() {
            return Err("host stopped early");
        }
        if let Some(peer) = device.devices().map_err(|_| "list devices")?.first() {
            if let Some(path) = device.path(peer.id).map_err(|_| "host path")? {
                if !path.relay {
                    return Err("host used a direct path");
                }
                if path.sent + path.received > 500_000 {
                    return Err("host traffic bound");
                }
                observed = true;
            } else if observed {
                finished = true;
                break;
            }
        }
        sleep(Duration::from_millis(50)).await;
    }
    let history = std::fs::read_to_string(log).map_err(|_| "no agent log")?;
    let turns: Vec<_> = history.lines().filter(|line| line.starts_with("say ")).collect();
    if turns != [format!("say {}", TURN.replace('\n', " / "))] {
        return Err("agent log mismatch");
    }
    if !finished {
        return Err("no complete relay session");
    }
    engine.abort();
    device.close().await;
    eprintln!("host: relay only, one pretend turn");
    Ok(())
}

fn read_invite() -> Trial<(String, Zeroizing<[u8; 6]>)> {
    if io::stdin().is_terminal() {
        return Err("the window needs a private pipe");
    }
    let mut pipe = io::stdin().lock();
    let mut size = [0u8; 2];
    pipe.read_exact(&mut size).map_err(|_| "no invitation")?;
    let len = usize::from(u16::from_be_bytes(size));
    if !(1..=200).contains(&len) {
        return Err("link length");
    }
    let mut link = vec![0; len];
    let mut digits = Zeroizing::new([0u8; 6]);
    pipe.read_exact(&mut link).and_then(|_| pipe.read_exact(&mut digits[..])).map_err(|_| "short invitation")?;
    Ok((String::from_utf8(link).map_err(|_| "link encoding")?, digits))
}

async fn window() -> Trial<()> {
    let (link, digits) = read_invite()?;
    let device = endpoint().await?;
    let start = Instant::now();
    let road = device.pair(&link, std::str::from_utf8(&digits[..]).map_err(|_| "digits")?).await.map_err(|_| "pair")?;
    drop(digits);
    let mut window = Window::new(road, Saved::new(), 2);
    window.until(|w| w.listed && w.here() && w.agents).await.map_err(|_| "first list")?;
    let list_ms = start.elapsed().as_millis();
    let thing = window.desk.new_tab(nova_desk::Strip::Agent);
    window.say(thing, TURN).map_err(|_| "send turn")?;
    window.until(|w| w.has(thing, REPLY)).await.map_err(|_| "last word")?;
    if window.view(thing) != [(true, TURN.into()), (false, "copper-mango-718".into()), (false, REPLY.into())] {
        return Err("different words");
    }
    let peers = device.devices().map_err(|_| "device list")?;
    if peers.len() != 1 {
        return Err("unexpected device");
    }
    let path = device.path(peers[0].id).map_err(|_| "read path")?.ok_or("no selected path")?;
    if !path.relay || path.sent == 0 || path.received == 0 || path.sent + path.received > 500_000 {
        return Err("wrong path or traffic");
    }
    eprintln!(
        "window: relay only, first list {list_ms} ms, three rows, {} bytes sent, {} received",
        path.sent, path.received
    );
    drop(window);
    device.close().await;
    Ok(())
}

fn both() -> Trial<()> {
    let exe = std::env::current_exe().map_err(|_| "executable")?;
    let mut engine = Command::new(&exe)
        .arg("host")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| "start host")?;
    if !engine.stdin.take().is_some_and(|mut pipe| pipe.write_all(b"begin").is_ok()) {
        let _ = engine.kill();
        let _ = engine.wait();
        return Err("host input");
    }
    let result = Command::new(&exe).arg("window").stdin(engine.stdout.take().ok_or("host pipe")?).status();
    if !result.is_ok_and(|s| s.success()) {
        let _ = engine.kill();
        let _ = engine.wait();
        return Err("window did not finish");
    }
    if !engine.wait().is_ok_and(|s| s.success()) {
        return Err("host did not finish");
    }
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let result = match std::env::args().nth(1).as_deref() {
        Some("host") => timeout(Duration::from_secs(60), host()).await.unwrap_or(Err("host timeout")),
        Some("window") => timeout(Duration::from_secs(55), window()).await.unwrap_or(Err("window timeout")),
        Some("both") => both(),
        #[cfg(feature = "relay-test")]
        Some(mode @ ("tab-host" | "tab-guest" | "tab-https" | "tab-public")) => {
            timeout(Duration::from_secs(180), phone::host(mode)).await.unwrap_or(Err("tab timeout"))
        }
        _ => Err("use both to test two processes over public relays"),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}
