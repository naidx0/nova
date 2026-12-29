//! An independent judge for the browser walk. The relay is private unless asked.
mod room;
mod second;
use super::{Trial, handoff, launcher, scan, support, visit};
use iroh::{Endpoint, RelayMode, RelayUrl, endpoint::presets};
use iroh_relay::server::{RelayConfig, Server, ServerConfig};
use nova_road::{Device, Identity};
use std::{
    io::{self, Read, Write},
    net::Ipv4Addr,
    path::Path,
    time::Duration,
};
use tokio::{sync::oneshot, time::timeout};

async fn step() -> Trial<u8> {
    let (send, receive) = oneshot::channel();
    std::thread::spawn(move || {
        let mut byte = [0];
        if io::stdin().read_exact(&mut byte).is_ok() {
            let _ = send.send(byte[0]);
        }
    });
    receive.await.map_err(|_| "lost the test page")
}

fn reply(answer: u8) -> Trial<()> {
    let mut pipe = io::stdout().lock();
    pipe.write_all(&[answer]).and_then(|_| pipe.flush()).map_err(|_| "could not answer the page")
}

fn correct(log: &Path, stream: bool) -> bool {
    std::fs::read_to_string(log).is_ok_and(|text| if stream { visit::walked(&text) } else { visit::correct(&text) })
}

async fn check(device: &Device, log: &Path, command: u8, stream: bool) -> Trial<()> {
    match command {
        b'c' => return reply(b'c'), // Only the single-use handoff.
        b'r' => {}
        _ => return Err("expected device removal"),
    }
    if !correct(log, stream) {
        return Err("wrong order or count");
    }
    let peers = device.devices().map_err(|_| "list devices")?;
    let [peer] = peers.as_slice() else { return Err("expected exactly one device") };
    let path = device.path(peer.id).map_err(|_| "path")?.ok_or("tab has no live path")?;
    if !path.relay || path.sent == 0 || path.received == 0 {
        return Err("the tab must use a relay both ways");
    }
    device.remove(peer.id).await.map_err(|_| "revoke")?;
    reply(b'x')?;
    if step().await? != b'd' || !device.devices().map_err(|_| "list after removal")?.is_empty() || !correct(log, stream)
    {
        return Err("removal failed");
    }
    eprintln!(
        "one say, South, one steer, one stop, one live removal. Last relay path sent {} and received {} bytes",
        path.sent, path.received
    );
    reply(b'y')
}

type Engine = tokio::task::JoinHandle<Result<(), String>>;

async fn inbox(device: &Device, folder: &Path, log: &Path) -> Trial<()> {
    use crate::{Saved, Window};
    use nova_desk::{Need, Strip};
    let local = nova_link::Local::of(folder).map_err(|_| "test engine")?;
    let mut owner = Window::new(local, Saved::new(), 42);
    owner.until(|w| w.here() && w.listed && w.agents).await.map_err(|_| "owner list")?;
    let old = owner.desk.new_tab(Strip::Agent);
    let pick = owner.desk.pick_of(old);
    owner.desk.start(old, nova_model::Kind::Thread { pick }, "Market hours");
    let ask = owner.desk.new_tab(Strip::Agent);
    let pick = owner.desk.pick_of(ask);
    owner.desk.start(ask, nova_model::Kind::Thread { pick }, "Sunday hours");
    owner.say(ask, "choose Sunday: Closes at five, Sunday: Closes at six\nsay Closed at six").map_err(|_| "ask")?;
    owner.until(|w| w.desk.needs().contains(&Need::Asks(ask))).await.map_err(|_| "question")?;
    reply(b'k')?;
    if step().await? != b'j' {
        return Err("expected the other window to delete the thread");
    }
    owner.desk.delete(old);
    owner.until(|w| w.desk.thing(old).is_none()).await.map_err(|_| "deletion")?;
    reply(b'j')?;
    if step().await? != b'r' {
        return Err("expected removal after recovery");
    }
    owner.until(|w| w.has(ask, "Closed at six")).await.map_err(|_| "answer")?;
    let text = std::fs::read_to_string(log).map_err(|_| "agent log")?;
    let mut calls = visit::calls(&text);
    if calls.next() != Some("say choose Sunday: Closes at five, Sunday: Closes at six / say Closed at six")
        || !calls.next().is_some_and(|line| line.starts_with("answer ") && line.ends_with(" Picked([1])"))
        || calls.next().is_some()
    {
        return Err("wrong answer or extra message");
    }
    finish(device, log, &text).await?;
    eprintln!("Second Sunday answered once. No recovered draft was sent. Phone removed.");
    Ok(())
}

async fn sessions(device: &Device, folder: &Path, log: &Path) -> Trial<()> {
    use crate::{Saved, Window};
    use nova_desk::{Need, Strip};
    let local = nova_link::Local::of(folder).map_err(|_| "test engine")?;
    let mut owner = Window::new(local, Saved::new(), 43);
    owner.until(|w| w.here() && w.listed && w.agents).await.map_err(|_| "owner list")?;
    let project = owner.desk.make_project(0, "Market", Some(folder.display().to_string()));
    owner.until(|w| w.desk.projects().iter().any(|p| p.id == project)).await.map_err(|_| "project")?;
    let mut start = |title| {
        let id = owner.desk.new_tab(Strip::Agent);
        owner.desk.choose_project(id, project);
        let pick = owner.desk.pick_of(id);
        owner.desk.start(id, nova_model::Kind::Thread { pick }, title);
        id
    };
    let route = start("Plan the delivery route");
    let stock = start("Check the stock");
    let signs = start("Print the signs");
    let ask = start("Sunday hours");
    let work = start("Count the crates");
    owner.until(|w| w.desk.thing(signs).is_some() && w.desk.thing(work).is_some()).await.map_err(|_| "sessions")?;
    owner.desk.put_in_group(signs, Some("Weekend"));
    owner.say(stock, "say Stock checked").map_err(|_| "done")?;
    owner.say(signs, "fail The printer is offline").map_err(|_| "error")?;
    owner.say(ask, "choose Morning, Afternoon").map_err(|_| "ask")?;
    owner.say(work, "say Counting\nwait").map_err(|_| "work")?;
    owner
        .until(|w| {
            w.desk.needs().contains(&Need::Asks(ask))
                && w.desk.thing(signs).is_some_and(|t| t.group.as_deref() == Some("Weekend"))
                && w.desk.entry(stock).is_some_and(|e| e.sign == nova_desk::Sign::New)
                && w.desk.entry(signs).is_some_and(|e| e.sign == nova_desk::Sign::Stopped)
                && (0..w.desk.rows(work))
                    .filter_map(|i| w.desk.row(work, i))
                    .any(|r| matches!(r.is, nova_desk::Is::Words { text: "Counting", live: true }))
        })
        .await
        .map_err(|_| "list")?;
    reply(b'g')?;
    let command = step().await?;
    if command == b'b' {
        owner
            .until(|w| w.desk.devices_at(0).iter().any(|d| d.here))
            .await
            .map_err(|_| "the computer did not see a phone")?;
        let [phone] = owner.desk.devices_at(0) else { return Err("expected one phone") };
        if !matches!(phone.name.as_str(), "Phone" | "iPhone" | "iPad" | "Android") {
            return Err("the computer did not name the phone");
        }
        owner.desk.rename(stock, "Fresh stock");
        owner.flush().map_err(|_| "rename")?;
        let mut witness = Window::new(nova_link::Local::of(folder).map_err(|_| "observer")?, Saved::new(), 45);
        witness
            .until(|w| w.desk.thing(stock).is_some_and(|t| t.name == "Fresh stock"))
            .await
            .map_err(|_| "saved change")?;
        reply(b'b')?;
        if step().await? != b'r' {
            return Err("expected removal after opening the phone");
        }
        let text = std::fs::read_to_string(log).map_err(|_| "agent log")?;
        return finish(device, log, &text).await;
    }
    if command != b'u' {
        return Err("expected a change during sleep");
    }
    owner
        .until(|w| w.desk.thing(route).is_some_and(|t| t.name == "Morning route" && t.pinned))
        .await
        .map_err(|_| "phone edits")?;
    owner.desk.rename(stock, "Fresh stock");
    owner.flush().map_err(|_| "rename")?;
    let mut witness = Window::new(nova_link::Local::of(folder).map_err(|_| "observer")?, Saved::new(), 44);
    witness
        .until(|w| w.desk.thing(stock).is_some_and(|t| t.name == "Fresh stock"))
        .await
        .map_err(|_| "saved change")?;
    reply(b'u')?;
    if step().await? != b'r' {
        return Err("expected removal after arranging the list");
    }
    witness
        .until(|w| {
            w.desk.thing(route).is_some_and(|t| t.settled && t.pinned && t.name == "Morning route")
                && w.desk.thing(stock).is_some_and(|t| t.group.as_deref() == Some("Weekend"))
        })
        .await
        .map_err(|_| "saved order")?;
    let text = std::fs::read_to_string(log).map_err(|_| "agent log")?;
    finish(device, log, &text).await?;
    eprintln!("Another window saw the pin, name, group and settled session. Phone removed.");
    Ok(())
}

async fn finish(device: &Device, log: &Path, text: &str) -> Trial<()> {
    let peers = device.devices().map_err(|_| "peers")?;
    let [peer] = peers.as_slice() else { return Err("expected one phone") };
    device.remove(peer.id).await.map_err(|_| "remove")?;
    reply(b'x')?;
    if step().await? != b'd'
        || !device.devices().map_err(|_| "peers")?.is_empty()
        || std::fs::read_to_string(log).map_err(|_| "agent log")? != text
    {
        return Err("unexpected turn after removal");
    }
    reply(b'y')
}

async fn pause(engine: &mut Engine, command: u8) -> Trial<()> {
    engine.abort();
    if !matches!(engine.await, Err(e) if e.is_cancelled()) {
        return Err("engine ended before the cut");
    }
    reply(command)?;
    if step().await? != b'w' {
        return Err("expected the wake signal");
    }
    Ok(())
}

async fn online(url: &str) -> Trial<Device> {
    let mode = RelayMode::Custom(url.parse::<RelayUrl>().map_err(|_| "relay address")?.into());
    let who = Identity::open(support::Memory::new()).map_err(|_| "test store")?;
    let device = who.bind(Endpoint::builder(presets::Minimal).clear_ip_transports(), mode).await.map_err(|_| "bind")?;
    timeout(Duration::from_secs(6), device.wait_online()).await.map_err(|_| "relay timeout")?;
    if !device.sockets().is_empty() {
        return Err("a direct socket exists");
    }
    Ok(device)
}

fn give(invite: nova_road::Invitation, site: &str, url: &str) -> Trial<()> {
    let picture = invite.squares(site).map_err(|_| "draw the picture")?;
    let phone = scan::read(&picture).ok_or("read the picture")?;
    io::stdout()
        .write_all(&(url.len() as u16).to_be_bytes())
        .and_then(|_| io::stdout().write_all(url.as_bytes()))
        .and_then(|_| io::stdout().write_all(&(phone.len() as u16).to_be_bytes()))
        .and_then(|_| io::stdout().write_all(phone.as_bytes()))
        .map_err(|_| "send address")?;
    handoff(invite)
}

pub(super) async fn host(mode: &str) -> Trial<()> {
    launcher()?;
    let mut port = [0; 2];
    io::stdin().read_exact(&mut port).map_err(|_| "phone site")?;
    let protocol = if mode == "tab-https" { "https" } else { "http" };
    let site = format!("{protocol}://127.0.0.1:{}/site/", u16::from_be_bytes(port));
    let (device, relay, url) = if mode == "tab-public" {
        (super::endpoint().await?, None, "public".to_owned())
    } else {
        let mut settings = ServerConfig::default();
        settings.relay = Some(RelayConfig::new((Ipv4Addr::LOCALHOST, 0)));
        let relay = Server::spawn(settings).await.map_err(|_| "local relay")?;
        let url = format!("http://{}", relay.http_addr().ok_or("no listener")?);
        (online(&url).await?, Some(relay), url)
    };
    let dir = tempfile::tempdir().map_err(|_| "test folder")?;
    let mut engine = visit::engine(&device, dir.path(), "Over the relay");
    let control = visit::ready(dir.path()).await?;
    let (room, invite) = if mode == "tab-guest" {
        let (room, invite) = room::offer(dir.path(), &control).await?;
        (Some(room), invite)
    } else {
        (None, control.invite().await.map_err(|_| "invite")?)
    };
    give(invite, &site, &url)?;
    let result = async {
        let log = dir.path().join("pretend.log");
        if let Some(room) = room {
            return room.walk(&device, dir.path(), &mut engine).await;
        }
        let mut command = step().await?;
        if command == b'k' {
            return inbox(&device, dir.path(), &log).await;
        }
        if command == b'g' {
            return sessions(&device, dir.path(), &log).await;
        }
        if command == b'2' {
            return second::walk(&device, &log, &site, &url).await;
        }
        if matches!(command, b'p' | b's') {
            let after = command == b's';
            if after && !correct(&log, false) {
                return Err("the conversation is not complete");
            }
            pause(&mut engine, command).await?;
            if after {
                if !correct(&log, false) {
                    return Err("the stopped engine heard something");
                }
            } else if log.exists() {
                return Err("expected the first message to wait in the closed tab");
            }
            engine = visit::engine(&device, dir.path(), "Over the relay");
            visit::ready(dir.path()).await?;
            if after {
                eprintln!("Engine stopped and restarted with one complete conversation.");
            } else {
                eprintln!("Engine stopped and restarted. No turn had reached the agent.");
            }
            reply(b'w')?;
            command = step().await?;
        }
        let stream = command == b't';
        if stream {
            if log.exists() {
                return Err("unexpected turn before streaming");
            }
            reply(b't')?;
            command = step().await?;
        }
        check(&device, &log, command, stream).await
    }
    .await;
    engine.abort();
    device.close().await;
    if let Some(relay) = relay {
        relay.shutdown().await.map_err(|_| "close relay")?;
    }
    result
}

#[cfg(test)]
#[tokio::test]
async fn a_message_typed_while_the_other_engine_restarts_does_not_wait_for_an_old_handshake() {
    use crate::{Saved, Window};
    use std::sync::Arc;
    use tokio::time::{Instant, sleep_until};

    let mut config = ServerConfig::default();
    config.relay = Some(RelayConfig::new((Ipv4Addr::LOCALHOST, 0)));
    let relay = Server::spawn(config).await.expect("private relay");
    let url: RelayUrl = format!("http://{}", relay.http_addr().expect("local address")).parse().expect("url");
    let open = async |store: Arc<support::Memory>| {
        let builder = Endpoint::builder(presets::Minimal).clear_ip_transports();
        let device = Identity::open(store)
            .expect("temporary device")
            .bind(builder, RelayMode::Custom(url.clone().into()))
            .await
            .expect("test endpoint");
        timeout(Duration::from_secs(5), device.wait_online()).await.expect("online");
        assert!(device.sockets().is_empty());
        device
    };
    let (a, b) = (tempfile::tempdir().expect("host"), tempfile::tempdir().expect("window"));
    let store = support::Memory::new();
    let (host, window) = tokio::join!(open(store.clone()), open(support::Memory::new()));
    let run = visit::engine(&host, a.path(), "Harbour");
    let local = visit::engine(&window, b.path(), "Pier");
    let owner = visit::ready(a.path()).await.expect("host listening");
    visit::make_thread(a.path()).await.expect("one thread");
    let dial = visit::ready(b.path()).await.expect("window listening");
    let offer = owner.invite().await.expect("invite");
    let peer = dial.pair(offer.link(), offer.digits()).await.expect("joined");
    let mut view = Window::new(dial.road(peer), Saved::new(), 123);
    let ready = |w: &Window| w.here() && w.listed && w.agents;
    view.until(ready).await.expect("fresh list");
    let [id] = *view.desk.threads() else { panic!("expected the other thread") };
    view.open(id).await.expect("read work");

    run.abort();
    let _ = run.await;
    host.close().await;
    view.until(|w| !w.here()).await.expect("away");
    let away = Instant::now();
    view.say(id, "say Back at the gate").expect("send while away");
    // In the two-computer walk the engine and endpoint were ready again after 3475 ms.
    sleep_until(away + Duration::from_millis(3350)).await;
    let host = open(store).await;
    let run = visit::engine(&host, a.path(), "Harbour");
    visit::ready(a.path()).await.expect("back");
    let at = Instant::now();
    timeout(Duration::from_secs(14), view.until(ready)).await.expect("reconnected").expect("complete list");
    let elapsed = at.elapsed();
    eprintln!("engine available after {:?}, fresh list {:?} later", at - away, elapsed);
    view.until(|w| w.has(id, "Back at the gate")).await.expect("saved turn");
    let received = at.elapsed();
    eprintln!("finished offline turn {received:?} after the engine came back");
    let log = std::fs::read_to_string(a.path().join("pretend.log")).expect("one agent");
    assert_eq!(log.lines().filter(|line| line.starts_with("say ")).collect::<Vec<_>>(), ["say say Back at the gate"]);
    assert_eq!(view.byes, 1);
    assert_eq!(view.welcomes, 2);
    run.abort();
    local.abort();
    let _ = tokio::join!(run, local);
    tokio::join!(host.close(), window.close());
    relay.shutdown().await.expect("closed relay");
    eprintln!("test shutdown took {:?}", at.elapsed() - received);
    assert!(elapsed < Duration::from_secs(1), "the engine was back but the list was still away");
}
