//! Before and after of the first list of a new device. cargo test --release -p nova-road --test simulated -- --ignored
//! --exact company::first::NAME --nocapture --test-threads 1, with WIRE_SEED, WIRE_SIZES, WIRE_LINES.
use super::*;
use crate::company::{Host, Memory};
use crate::net::{Day, Router};
use nova_model::*;
use nova_store::{Keep, Store};
use std::{collections::HashSet, path::Path};
use tokio::time::Instant;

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


const NOTHING: Get = Get::Older { thing: ThingId(uuid::Uuid::nil()), before: 0, count: 0 };

fn ms(it: Duration) -> f64 {
    it.as_secs_f64() * 1000.
}

async fn first(on: &str, size: usize, cut: bool) {
    let net = line(on);
    let dir = tempfile::tempdir().expect("folder");
    let all = fill(dir.path(), size, 2_000);
    let newest = *all.last().expect("one");
    let host = bind(&net, 0, &Memory::new()).await;
    let door = Box::new(host.door());
    let host = Host::in_folder(host, "host", dir, door);
    let client = device(&net, 1).await;
    let (up, mut down) = connect(host.pair(&client).await, "score");
    let say = |it| up.send(it).expect("line");
    // The line stands already, so that only the list is measured.
    say(Up::Open { thing: newest, since: None, last: 1 });
    while timeout(Duration::from_secs(1), down.recv()).await.is_ok_and(|it| it.is_some()) {}
    say(Up::Close { thing: newest });
    let begun = Instant::now();
    say(Up::Watch { since: None });
    say(Up::Get { id: 1, get: NOTHING });
    let (mut asked, mut reply, mut talk, mut sight, mut whole) = (None, None, None, None, None);
    let mut rows = HashSet::new();
    while reply.is_none() || talk.is_none() || whole.is_none() {
        match down.recv().await.expect("line") {
            Down::Rows { rows: some, .. } => {
                rows.extend(some.iter().filter_map(Row::id));
                if sight.is_none() && rows.contains(&newest.0) {
                    sight = Some(ms(begun.elapsed()));
                }
                if asked.is_none() && (!cut || rows.len() * 2 > size) {
                    if cut {
                        net.cut();
                        sleep(Duration::from_secs(3)).await;
                        net.restore();
                    }
                    asked = Some(Instant::now());
                    say(Up::Get { id: 2, get: Get::Older { thing: newest, before: 1_000, count: 1 } });
                    say(Up::Open { thing: newest, since: None, last: 100 });
                }
            }
            Down::Got { id: 1, .. } => whole = Some(ms(begun.elapsed())),
            Down::Got { id: 2, .. } => reply = asked.map(|at| ms(at.elapsed())),
            Down::Items { rev, .. } if rev > 0 => talk = asked.map(|at| ms(at.elapsed())),
            _ => {}
        }
    }
    assert!(all.iter().all(|it| rows.contains(&it.0)));
    let [reply, talk, sight, whole] = [reply, talk, sight, whole].map(|it| it.unwrap_or(-1.));
    println!("DATA {size} {on} {} {} {reply:.0} {talk:.0} {sight:.0} {whole:.0}", if cut { "cut" } else { "whole" }, seed());
    drop((up, down));
    host.end().await;
    client.close().await;
}

#[test]
#[ignore = "a measurement"]
fn lists() {
    for size in list("WIRE_SIZES", "100,2000,20000") {
        for on in list("WIRE_LINES", "good,loss,slow,bad") {
            for cut in [false, true] {
                let size: usize = size.parse().expect("a number");
                if cut && size <= 100 {
                    continue;
                }
                let mut runtime = tokio::runtime::Builder::new_current_thread();
                let runtime = runtime.enable_all().start_paused(true).build().expect("runtime");
                runtime.block_on(first(&on, size, cut));
            }
        }
    }
}

fn holds() -> f64 {
    let pages = std::fs::read_to_string("/proc/self/statm").expect("linux");
    pages.split(' ').nth(1).and_then(|it| it.parse::<f64>().ok()).expect("pages") * 4096. / 1e6
}

/// The first list here, over the pipe, until the desk has it. Then what the engine holds for one that never reads: the
/// list, and 300 pages of a talk that it asks for.
#[test]
#[ignore = "a measurement"]
fn here() {
    for size in list("WIRE_SIZES", "100,2000,20000") {
        let size: usize = size.parse().expect("a number");
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("runtime");
        runtime.block_on(async {
            let net = line("lan");
            let dir = tempfile::tempdir().expect("folder");
            let all = fill(dir.path(), size, 2_000);
            let host = bind(&net, 0, &Memory::new()).await;
            let door = Box::new(host.door());
            let host = Host::in_folder(host, "host", dir, door);
            let local = || nova_link::Local::of(host.dir.path()).expect("local");
            // The first one waits for the engine.
            let (up, mut down) = connect(local(), "score");
            up.send(Up::Get { id: 1, get: NOTHING }).expect("line");
            while !matches!(down.recv().await.expect("line"), Down::Got { .. }) {}
            let mut took = vec![];
            for _ in 0..5 {
                let (up, mut down) = connect(local(), "score");
                while !matches!(down.recv().await.expect("line"), Down::Welcome { .. }) {}
                let begun = std::time::Instant::now();
                up.send(Up::Watch { since: None }).expect("line");
                up.send(Up::Get { id: 1, get: NOTHING }).expect("line");
                while !matches!(down.recv().await.expect("line"), Down::Got { .. }) {}
                took.push(ms(begun.elapsed()));
            }
            took.sort_by(f64::total_cmp);
            let before = holds();
            let mut lines = vec![];
            for _ in 0..4 {
                let (ear, line, send) = nova_link::open(nova_link::Road::dial(&local()).await.expect("line"));
                let send = tokio::spawn(send);
                let say = |up: Up| line.send(nova_link::Out::words(&up).expect("words"));
                say(Up::Hello { protocol: PROTOCOL, window: "deaf".into() });
                say(Up::Watch { since: None });
                let thing = *all.last().expect("one");
                (0..300).for_each(|id| say(Up::Get { id, get: Get::Older { thing, before: 1_900, count: 500 } }));
                lines.push((ear, line, send));
            }
            sleep(Duration::from_secs(4)).await;
            println!("DATA {size} here {:.1} {:.1} {:.1} deaf {:.1}", took[0], took[2], took[4], (holds() - before) / 4.);
            drop(lines);
            host.end().await;
        });
    }
}
