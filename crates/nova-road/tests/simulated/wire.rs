//! What goes over the wire, in bytes below QUIC (both ways, with ACKs and retries) and in time on Tokio's own clock.
//! cargo test --release -p nova-road --test simulated -- --ignored --exact company::wire::NAME --nocapture --test-threads 1
//! WIRE_SIZES=100,2000,20000 WIRE_LINES=good,loss,bad,cable WIRE_WAYS=base,window,deflate,both,bbr,bbrdeflate
use super::*;
use crate::company::{Host, Memory};
use crate::net::{Day, Router};
use nova_model::*;
use nova_store::{Keep, Store};
use std::path::Path;
use std::sync::atomic::Ordering::Relaxed;
use tokio::time::Instant;

#[path = "wire_more.rs"]
mod more;

fn words(n: usize, many: usize) -> String {
    let parts =
        ["ba", "re", "sto", "ki", "lum", "ner", "pa", "tri", "von", "de", "sa", "gil", "mo", "fe", "chu", "wen"];
    let word = |i: usize| {
        let luck = (n * 977 + i).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 24;
        let which = (luck & 0xFFF).min(luck >> 14 & 0xFFF).min(luck >> 28 & 0xFFF);
        [which & 15, which >> 4 & 15, which >> 8 & 15].map(|it| parts[it]).concat()
    };
    (0..many).map(word).collect::<Vec<_>>().join(" ")
}

fn pick() -> Pick {
    Pick { agent: "pretend".into(), model: Some("claude-opus-5-5".into()), effort: Some("high".into()) }
}

/// Sessions as they are after weeks of use: a name, a first line, a last line, a branch, a few hours of work.
fn fill(folder: &Path, sessions: usize, items: usize) -> Vec<ThingId> {
    let mut store = Store::open(&folder.join("nova.db")).expect("store");
    let workspace = WorkspaceId::new();
    let mut all = vec![];
    store
        .write(Keep::Soon, |w| {
            let now = w.now;
            w.put_workspace(Workspace {
                id: workspace,
                rev: 0,
                name: "Work".into(),
                folder: None,
                closed: false,
                made: now,
                skills_off: vec![],
            })
        })
        .expect("a project");
    // As in life each has a rev of its own: many writes, not one.
    for from in (0..sessions).step_by(10) {
        let made = store.write(Keep::Soon, |w| {
            for n in from..(from + 10).min(sessions) {
                let id = ThingId::new();
                let at = w.now - (sessions - n) as Ms * 1_800_000;
                let mut it =
                    Thing::new(id, workspace, Kind::Thread { pick: Some(pick()) }, words(n * 3, 5), at);
                it.asked = Some(words(n * 3 + 1, 18));
                it.line = words(n * 3 + 2, 14);
                it.mark = Mark::Seen;
                it.settled = n % 3 == 0;
                it.spoke = Some(at);
                it.answers = Some(pick());
                it.branch = Some(format!("work/{}", words(n, 2).replace(' ', "-")));
                it.times.hours = (0..3).map(|h| (at / 3_600_000 + h, 1_234_567 + n as Ms)).collect();
                w.put_thing(it)?;
                all.push(id);
            }
            Ok(())
        });
        made.expect("sessions");
    }
    let last = *all.last().expect("one");
    for from in (0..items).step_by(500) {
        let made = store.write(Keep::Soon, |w| {
            for n in from..(from + 500).min(items) {
                let body = match n % 20 {
                    0 => Body::Said(Said {
                        by: Who::Me,
                        text: words(n, 40),
                        files: vec![],
                        pick: None,
                        sent: Sent::Taken,
                        answers: vec![],
                        left_out: false,
                    }),
                    1..7 => Body::Words { text: words(n, 60), done: true },
                    k => {
                        let runs = k % 2 == 0;
                        let long = [20, 60, 150, 400, 900][n / 20 % 5];
                        Body::Call(Call {
                            tool: if runs { Tool::Run } else { Tool::Read },
                            target: if runs { words(n, 8) } else { format!("crates/nova-host/src/{n}.rs") },
                            result: "exit 0".into(),
                            out: if runs { nova_text(&words(n, long)) } else { String::new() },
                            state: CallState::Done,
                            took: Some(1200),
                            ..Call::default()
                        })
                    }
                };
                w.add(last, ItemId::new(), None, body)?;
            }
            Ok(())
        });
        made.expect("items");
    }
    all
}

/// The engine keeps at most 6,000 letters of what a command said.
fn nova_text(all: &str) -> String {
    all[..all.floor_char_boundary(6_000.min(all.len()))].into()
}

fn way(name: &str) {
    nova_link::SQUEEZE.store(matches!(name, "deflate" | "both" | "bbrdeflate"), Relaxed);
    // `lane-p16-w16`: replies first, a file in pieces of 16 KB, a window of 16 KB.
    let room = match name {
        "base" | "deflate" | "lane" | "p16" | "lane-p16" => 64 << 10,
        "lane-p16-w16" => 16 << 10,
        "256k" | "lane-256k" => 256 << 10,
        "1m" => 1 << 20,
        _ => 4 << 20,
    };
    nova_host::PIECE_NOW.store(if name.contains("p16") { 16 << 10 } else { 128 << 10 }, Relaxed);
    nova_road::SEND.store(room, Relaxed);
    nova_link::LANE.store(name.contains("lane"), Relaxed);
    nova_road::BBR.store(name.starts_with("bbr"), Relaxed);
}

fn seed() -> u64 {
    std::env::var("WIRE_SEED").ok().and_then(|it| it.parse().ok()).unwrap_or(71)
}

fn line(name: &str) -> Net {
    let (rtt, loss, rate) = match name {
        "lan" => (2, 0, 1_000_000_000),
        "good" => (60, 0, 100_000_000),
        "far" => (150, 0, 100_000_000),
        "loss" => (60, 1, 100_000_000),
        "slow" => (60, 0, 1_000_000),
        "bad" => (300, 5, 1_000_000),
        other => panic!("no line {other}"),
    };
    let net = Net::new(seed(), Day { delay: rtt / 2, loss, rate, router: [Router::Open; 2], ..clear() });
    net.fixed(rtt / 2);
    net
}

fn list(name: &str, usual: &str) -> Vec<String> {
    std::env::var(name).unwrap_or(usual.into()).split(',').map(String::from).collect()
}

async fn bind(net: &Net, at: u8, keys: &Arc<Memory>) -> Device {
    let who = Identity::open(keys.clone()).expect("device");
    let builder = net.builder(at, who.id());
    who.bind(builder, RelayMode::Disabled).await.expect("private line")
}

struct Took {
    net: Net,
    at: Instant,
    real: std::time::Instant,
    bytes: usize,
    packets: usize,
}

impl Took {
    fn new(net: &Net) -> Self {
        let it = net.count();
        Self {
            net: net.clone(),
            at: Instant::now(),
            real: std::time::Instant::now(),
            bytes: it.bytes,
            packets: it.packets,
        }
    }
    fn say(&self) -> String {
        let it = self.net.count();
        format!(
            "{:>10} B {:>6} pk {:>9.0} ms (cpu {:.0} ms)",
            it.bytes - self.bytes,
            it.packets - self.packets,
            self.at.elapsed().as_secs_f64() * 1000.,
            self.real.elapsed().as_secs_f64() * 1000.
        )
    }
}

async fn steps(w: &mut Window, ready: impl Fn(&Window) -> bool) {
    w.flush().expect("flush");
    while !ready(w) {
        w.step().await.expect("next message");
    }
}

/// Nothing more comes for a second.
async fn rest(w: &mut Window) {
    while let Ok(it) = timeout(Duration::from_secs(1), w.step()).await {
        it.expect("message");
    }
}

async fn account(size: usize, on: &str, by: &str) {
    way(by);
    let net = line(on);
    let dir = tempfile::tempdir().expect("folder");
    let all = fill(dir.path(), size, 2_000);
    let keys = Memory::new();
    let host = bind(&net, 0, &keys).await;
    let door = Box::new(host.door());
    let host = Host::in_folder(host, "host", dir, door);
    let client = device(&net, 1).await;
    let road = host.pair(&client).await;
    let who = format!("{size:>6} {on:>5} {by:>10}");
    let took = Took::new(&net);
    let mut w = Window::new(road, Saved::new(), 3);
    steps(&mut w, |w| w.desk.things().nth(20).is_some()).await;
    println!("{who} | first rows      {}", took.say());
    steps(&mut w, |w| w.listed && w.here()).await;
    println!("{who} | first connect   {}", took.say());
    rest(&mut w).await;

    let took = Took::new(&net);
    w.open(*all.last().expect("one")).await.expect("open");
    println!("{who} | talk begins     {}", took.say());
    let last = *all.last().expect("one");
    // Whatever was asked behind it is answered: all parts are there.
    let rows = w.desk.rows(last);
    rest(&mut w).await;
    println!("{who} | talk whole      {} (with 1000 ms of rest) rows {rows} {}", took.say(), w.desk.rows(last));

    if std::env::var_os("WIRE_FIRST").is_none() {
        let took = Took::new(&net);
        sleep(Duration::from_secs(30)).await;
        println!("{who} | 30 s idle       {}", took.say());
        net.cut();
        sleep(Duration::from_secs(5)).await;
        net.restore();
        let took = Took::new(&net);
        let before = w.welcomes;
        steps(&mut w, |w| w.welcomes > before && w.listed && w.here()).await;
        println!("{who} | after a cut     {}", took.say());
        rest(&mut w).await;

        let took = Took::new(&net);
        let mut near = Window::new(nova_link::Local::of(host.dir.path()).expect("local"), Saved::new(), 5);
        steps(&mut near, |w| w.listed && w.here()).await;
        near.desk.rename(all[0], "Another name");
        near.flush().expect("rename");
        let is = |w: &Window| w.desk.thing(all[0]).is_some_and(|it| it.name == "Another name");
        let step = async { steps(&mut near, is).await };
        let far = async { steps(&mut w, is).await };
        tokio::join!(step, far);
        println!("{who} | one rename      {}", took.say());
        drop(near);
    }
    w.desk.leave();
    w.flush().expect("saved");
    let mut saved = std::mem::take(&mut w.saved);
    drop(w);

    let mut host = host;
    let changes = if std::env::var_os("WIRE_FIRST").is_some() { vec![] } else { vec![0, 1, 100, 5_000] };
    for n in changes.into_iter().filter(|n| *n <= size) {
        host.engine.abort();
        let _ = (&mut host.engine).await;
        host.device.close().await;
        {
            let mut store = Store::open(&host.dir.path().join("nova.db")).expect("again");
            for part in all[..n].chunks(10) {
                store
                    .write(Keep::Soon, |w| {
                        for id in part {
                            let mut it = w.thing(*id)?.expect("there");
                            it.line = format!("{} {n}", it.line);
                            w.put_thing(it)?;
                        }
                        Ok(())
                    })
                    .expect("changed");
            }
        }
        let device = bind(&net, 0, &keys).await;
        let id = device.id();
        let door = Box::new(device.door());
        host = Host::in_folder(device, "host", host.dir, door);
        let took = Took::new(&net);
        let mut w = Window::new(client.road(id).expect("paired"), saved.clone(), 9);
        steps(&mut w, |w| w.listed && w.here()).await;
        println!("{who} | opened, {n:>4} new {}", took.say());
        w.desk.leave();
        w.flush().expect("saved");
        saved = std::mem::take(&mut w.saved);
    }
    host.end().await;
    client.close().await;
}

#[test]
#[ignore = "a measurement"]
fn accounts() {
    for size in list("WIRE_SIZES", "100,2000,20000") {
        for on in list("WIRE_LINES", "good,loss,bad") {
            for by in list("WIRE_WAYS", "base") {
                let mut runtime = tokio::runtime::Builder::new_current_thread();
                let runtime = runtime.enable_all().start_paused(true).build().expect("runtime");
                runtime.block_on(account(size.parse().expect("a number"), &on, &by));
            }
        }
    }
}

/// While it works: words, a command that prints, helpers. What the far window hears of it.
async fn live(on: &str, by: &str) {
    way(by);
    let net = line(on);
    let host = Host::start(&net, 0, "host").await;
    let client = device(&net, 1).await;
    let mut near = Window::new(nova_link::Local::of(host.dir.path()).expect("local"), Saved::new(), 5);
    steps(&mut near, |w| w.listed && w.here() && w.agents).await;
    let id = near.desk.new_tab(Strip::Agent);
    near.say(id, "say hello").expect("say");
    steps(&mut near, |w| w.has(id, "hello")).await;
    let mut far = Window::new(host.pair(&client).await, Saved::new(), 6);
    steps(&mut far, |w| w.listed && w.here() && w.agents).await;
    far.open(id).await.expect("open");
    rest(&mut far).await;

    // The script itself goes over first. It is not what is measured.
    let mut out = String::new();
    let mut fresh = 0;
    let mut build = String::from("sleep 20000\nrun build");
    for n in 0..60 {
        let more = format!("   Compiling {} v0.{n}.1\\n", words(n, 1));
        let more = more.repeat(4);
        fresh += more.len();
        out += &more;
        let from = out.len().saturating_sub(6_000);
        build += &format!("\nsleep 250\nprints build => {}", &out[out.ceil_char_boundary(from)..]);
    }
    let mut helpers = String::from("sleep 20000");
    for h in 0..20 {
        helpers += &format!("\nhelp h{h} asks Explore | Look into part {h} of the work | Look at {}", words(h, 30));
    }
    for n in 0..40 {
        for h in 0..20 {
            helpers += &format!("\nhelp h{h} run cargo test -p crate-{h} -- {}", words(n * 20 + h, 3));
        }
        helpers += "\nsleep 250";
    }
    let scripts = [
        ("60 s of words", "sleep 20000\nstream 60".to_owned(), 0),
        ("command, 60 prints in 15 s", build, fresh),
        ("20 helpers, 40 steps each in 10 s", helpers, 0),
    ];
    for (what, script, fresh) in scripts {
        let end = format!("over {}", what.len());
        near.say(id, &format!("{script}\nsay {end}")).expect("say");
        let mut took = None;
        let run = async {
            // Eighteen of the twenty seconds: the message is over by then on every line here.
            let _ = timeout(Duration::from_secs(18), async {
                loop {
                    far.step().await.expect("message")
                }
            })
            .await;
            took = Some((Took::new(&net), far.offsets.len()));
            steps(&mut far, |w| w.has(id, &end)).await;
        };
        tokio::join!(run, steps(&mut near, |w| w.has(id, &end)));
        let (took, at) = took.expect("begun");
        let text: usize = far.view(id).last().map_or(0, |_| {
            far.view(id).iter().rev().nth(1).filter(|it| !it.0).map_or(0, |it| it.1.len())
        });
        println!(
            "{on:>5} {by:>10} | {what:<34} {} fragments {} words {text} B, printed {fresh} B",
            took.say(),
            far.offsets.len() - at
        );
        rest(&mut far).await;
    }

    // A cut in the middle of a long answer.
    near.say(id, "stream 60\nsay after the cut").expect("say");
    let middle = async {
        let _ = timeout(Duration::from_secs(30), async {
            loop {
                far.step().await.expect("message")
            }
        })
        .await;
        net.cut();
        sleep(Duration::from_secs(5)).await;
        net.restore();
        let took = Took::new(&net);
        let before = far.offsets.len();
        steps(&mut far, |w| w.offsets.len() > before).await;
        println!("{on:>5} {by:>10} | words again after 5 s cut           {}", took.say());
        steps(&mut far, |w| w.has(id, "after the cut")).await;
    };
    tokio::join!(middle, steps(&mut near, |w| w.has(id, "after the cut")));
    assert_eq!(near.view(id), far.view(id));
    drop((near, far));
    host.end().await;
    client.close().await;
}

#[test]
#[ignore = "a measurement"]
fn works() {
    for on in list("WIRE_LINES", "good,loss,bad") {
        for by in list("WIRE_WAYS", "base") {
            let mut runtime = tokio::runtime::Builder::new_current_thread();
            let runtime = runtime.enable_all().start_paused(true).build().expect("runtime");
            runtime.block_on(live(&on, &by));
        }
    }
}

/// Sizes and the time of putting into words, without a line.
#[test]
#[ignore = "a measurement"]
fn sizes() {
    let size = |down: &Down| serde_json::to_vec(down).expect("words").len();
    let id = ThingId::new();
    println!(
        "one word: {} B",
        size(&Down::Grow { thing: id, item: ItemId::new(), at: 1234, text: " word".into() })
    );
    let talk = |n: usize| nova_model::brain::Talk {
        id: n as i64,
        feed: "mail:someone@example.invalid".into(),
        kind: nova_model::brain::Kind::Mail,
        same: format!("<{n}.12345678@mail.example.invalid>"),
        title: words(n, 6),
        who: words(n + 1, 2),
        line: words(n + 2, 20),
        at: 1_750_000_000_000,
        many: 3,
        stand: nova_model::brain::Stand::Seen,
        waits: true,
        bulk: false,
        until: None,
        url: None,
        thing: None,
        card: None,
        topic: String::new(),
        worth: true,
        why: words(n + 3, 6),
    };
    for many in [10, 100, 1000] {
        println!("{many} talks wait: {} B each time", size(&Down::Waits((0..many).map(talk).collect())));
    }
    let folder = tempfile::tempdir().expect("folder");
    let all = fill(folder.path(), 20_000, 400);
    let store = Store::open(&folder.path().join("nova.db")).expect("open");
    for _ in 0..5 {
        let at = std::time::Instant::now();
        let rows = store.rows(0).expect("rows");
        let read = at.elapsed();
        let at = std::time::Instant::now();
        let (mut raw, mut small, mut pack) = (0, 0, Duration::ZERO);
        let mut frames = vec![];
        for part in rows.chunks(200) {
            frames.push(serde_json::to_vec(&Down::Rows { rev: 1, rows: part.to_vec(), anew: false }).expect("words"));
        }
        let write = at.elapsed();
        for frame in &frames {
            let at = std::time::Instant::now();
            let mut to = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::fast());
            std::io::Write::write_all(&mut to, frame).expect("deflate");
            small += to.finish().expect("deflate").len();
            pack += at.elapsed();
            raw += frame.len();
        }
        println!("{} rows: read {read:?}, words {write:?}, {raw} B, deflate {small} B in {pack:?}", rows.len());
    }
    let items = store.open_thread(*all.last().expect("one"), 0, None, 100).expect("items");
    let body = serde_json::to_vec(&items).expect("words");
    let outs: usize = items
        .iter()
        .map(|it| if let Body::Call(call) = &it.body { serde_json::to_vec(&call.out).expect("words").len() } else { 0 })
        .sum();
    let mut to = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::fast());
    std::io::Write::write_all(&mut to, &body).expect("deflate");
    println!("a page of {} items: {} B, of it what commands said {outs} B, deflate {} B", items.len(), body.len(), to.finish().expect("deflate").len());
}
