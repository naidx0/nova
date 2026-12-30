//! `NOVA_HUNT=<folder with a filled nova.db, or an empty one> COUNTS=<file> LD_PRELOAD=slow.so ... -- --ignored hunt`
#![allow(clippy::all, clippy::pedantic, clippy::unwrap_used)]
use crate::{desk, thrift::Tools};
use desk::{puppet::*, *};
use nova_agents::Event;
use nova_model::*;
use nova_store::{Keep, Store};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::Instant;

fn counts() -> [i64; 9] {
    let Some(at) = std::env::var_os("COUNTS") else { return [0; 9] };
    let all = std::fs::read(at).unwrap_or_default();
    std::array::from_fn(|n| all.get(n * 8..n * 8 + 8).map_or(0, |it| i64::from_le_bytes(it.try_into().unwrap())))
}
struct Lap([i64; 9], Instant);
impl Lap {
    fn new() -> Self { Self(counts(), Instant::now()) }
    fn say(&self, what: &str, times: usize) {
        let (is, took, t) = (counts(), self.1.elapsed().as_secs_f64() * 1e3 / times as f64, times as f64);
        let of = |n: usize| (is[n] - self.0[n]) as f64 / t;
        println!("{what:44} {took:>8.2} ms | fsyncs {:>5.2} (log {:.2}, file {:.2}, other {:.2}) | written KB: log {:>7.1} file {:>7.1} other {:>6.1}",
            of(0), of(6), of(7), of(8), of(3) / 1024.0, of(4) / 1024.0, of(5) / 1024.0);
    }
}
fn mid(what: &str, mut all: Vec<f64>) {
    all.sort_by(f64::total_cmp);
    println!("{what:44} mid {:>8.2} ms  [{:.2} .. {:.2}] n={}", all[all.len() / 2], all[0], all[all.len() - 1], all.len());
}
async fn uses(tools: &mut Tools, name: &str, given: &Value) -> f64 {
    let began = Instant::now();
    tools.say("tools/call", json!({"name": name, "arguments": given})).await;
    let came = tools.next().await;
    let took = began.elapsed().as_secs_f64() * 1e3;
    if std::env::var_os("SHOW").is_some() { println!("{}", came.to_string().chars().take(200).collect::<String>()); }
    took
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "by hand"]
async fn hunt() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_HUNT").unwrap());
    let shop = folder.join("shop");
    std::fs::create_dir_all(&shop).unwrap();
    std::fs::write(shop.join("orders.ts"), "x\n").unwrap();
    let space = WorkspaceId::new();
    {
        let mut store = Store::open(&folder.join("nova.db")).unwrap();
        let at = Some(shop.display().to_string());
        store.write(Keep::Soon, |w| w.put_workspace(Workspace::new(space, "shop".into(), at, w.now))).unwrap();
    }
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let program = env!("CARGO_BIN_EXE_nova-host").into();
    let began = Instant::now();
    let _host = Here::by(&folder, &[&agent], Default::default(), Some((program, vec!["mcp".into()])));
    println!("engine starts {:.0} ms", began.elapsed().as_secs_f64() * 1e3);
    let began = Instant::now();
    let mut w = Window::open(&folder);
    w.until("rows", |w| w.things.len() > 0).await;
    println!("the list is there {:.0} ms, {} things", began.elapsed().as_secs_f64() * 1e3, w.things.len());
    w.wait(3_000).await;
    let make = |name: &str| (ThingId::new(), Kind::Thread { pick: Some(pick_of("a")) }, Some(name.to_owned()));
    let lap = Lap::new();
    w.wait(3_000).await;
    lap.say("3 s at rest", 1);
    let (boss, kind, name) = make("Boss");
    let lap = Lap::new();
    w.ok(Act::Make { id: boss, workspace: space, kind, name }).await;
    lap.say("make a session", 1);
    w.look_at(boss).await;
    let lap = Lap::new();
    w.say(boss, "Hello").await;
    let mut p = programs.next().await;
    let mut key = p.begin().await;
    lap.say("first message until the agent has it", 1);
    let lap = Lap::new();
    p.words("1", "Hi.").await;
    p.end(key, Why::Done).await;
    w.ended(boss, 1).await;
    lap.say("one word and its end", 1);
    w.wait(1_500).await;
    let lap = Lap::new();
    for _ in 0..10 {
        w.say(boss, "And now?").await;
        key = p.begin().await;
        p.words("1", "Hi.").await;
        p.end(key, Why::Done).await;
        w.wait(30).await;
    }
    lap.say("a short turn, each of 10 (30 ms are a pause)", 10);
    w.say(boss, "Work").await;
    key = p.begin().await;
    w.wait(100).await;
    let lap = Lap::new();
    for n in 0..100 {
        for state in [CallState::Running, CallState::Done] {
            let call = Call { tool: Tool::Read, target: format!("src/{n}.rs"), out: "line\n".repeat(400), state, ..Call::default() };
            p.tell(Event::Call { part: format!("c{n}"), call }).await;
        }
    }
    p.words("w", "x").await;
    w.until("the last", |w| w.all(boss).any(|i| matches!(i.body, Body::Words { done: false, .. }))).await;
    lap.say("a call and its 2 KB answer, each of 100", 100);
    let lap = Lap::new();
    for _ in 0..500 { p.words("w", "word word ").await; tokio::time::sleep(Duration::from_millis(10)).await; }
    lap.say("5 s of words, 100 pieces a second", 1);
    let mut tools = Tools::of(&folder, &p.proof, &p.who).await;
    let other = w.things.values().find(|t| t.id != boss && t.name.starts_with("Session")).map_or(boss, |t| t.id);
    let (peer, kind, name) = make("Clerk");
    w.ok(Act::Make { id: peer, workspace: space, kind, name }).await;
    let short = |t: ThingId| { let s = t.0.simple().to_string(); s[s.len() - 6..].to_owned() };
    for (what, tool, given) in [
        ("tool read of a file", "read", json!({"what": "orders.ts"})),
        ("tool read of a session by id", "read", json!({"what": short(peer)})),
        ("tool read of a session by name", "read", json!({"what": "Clerk"})),
        ("tool find without words", "find", json!({})),
        ("tool find one word", "find", json!({"words": "clerk"})),
    ] {
        let mut all = vec![];
        for _ in 0..7 { all.push(uses(&mut tools, tool, &given).await); w.wait(5).await; }
        mid(what, all);
    }
    let mut all = vec![];
    for n in 0..30 { let b = Instant::now(); w.ok(Act::Rename { id: peer, name: format!("N {n}") }).await; all.push(b.elapsed().as_secs_f64() * 1e3); }
    mid("rename, alone", all);
    let _ = other;
    for (n, (what, get)) in [("Get::Library", Get::Library), ("Get::Spent", Get::Spent { since: 0 }), ("Get::Logged", Get::Logged { since: 0 })].into_iter().enumerate() {
        let mut all = vec![];
        for k in 0..5 {
            let id = 1000 + (n * 10 + k) as u64; let had = w.got.len();
            let b = Instant::now(); w.send(Up::Get { id, get: get.clone() });
            w.until("got", |w| w.got.len() > had).await; all.push(b.elapsed().as_secs_f64() * 1e3);
        }
        mid(what, all);
    }
    let lap = Lap::new();
    p.end(key, Why::Done).await;
    w.ended(boss, 12).await;
    lap.say("the end of the long turn", 1);
    for n in 0..5 {
        let lap = Lap::new();
        w.ok(Act::Settle { id: peer, settled: n % 2 == 0 }).await;
        if n == 4 { lap.say("settle", 1); }
    }
}

/// What the Inbox does with sessions that are there already: the first start, the second, and each look.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "by hand"]
async fn inbox() {
    let folder = std::path::PathBuf::from(std::env::var("NOVA_HUNT").unwrap());
    let size = || std::fs::read_dir(&folder).unwrap().flatten().filter(|f| f.file_name().to_string_lossy().starts_with("brain"))
        .map(|f| format!("{:?} {} KB", f.file_name(), f.metadata().unwrap().len() >> 10)).collect::<Vec<_>>().join(", ");
    let most: u64 = std::env::var("MOST").map_or(150, |it| it.parse().unwrap());
    for start in ["first start", "second start"] {
        let (agent, _programs) = Puppet::new("a", Duration::ZERO);
        let (lap, began) = (Lap::new(), Instant::now());
        let _host = Here::by(&folder, &[&agent], Default::default(), None);
        let mut w = Window::open(&folder);
        w.until("rows", |w| w.things.len() > 0).await;
        // The person opens the Inbox half a second after the start.
        w.wait(500).await;
        let mut looks = vec![];
        for n in 0..6u64 {
            let had = w.got.len();
            let b = Instant::now();
            w.send(Up::Get { id: 5000 + n, get: Get::Inbox(brain::AskBrain::Look(brain::Look { count: 50, ..Default::default() })) });
            if n == 0 { while w.got.len() == had && b.elapsed().as_secs() < most { w.wait(20).await; } } else { w.until("look", |w| w.got.len() > had).await; }
            let got = w.got.len() > had;
            looks.push(b.elapsed().as_secs_f64() * 1e3);
            if n == 0 {
                println!("{start}: the first look took {:.0} ms, came: {got}. {}", looks[0], size());
                lap.say("   all until then", 1);
                let (mut last, mut at) = (counts()[5], began.elapsed());
                while began.elapsed() - at < Duration::from_secs(3) && began.elapsed().as_secs() < most {
                    w.wait(200).await;
                    if counts()[5] != last { (last, at) = (counts()[5], began.elapsed()); }
                }
                println!("   quiet after {:.1} s. {}", at.as_secs_f64(), size());
                lap.say("   all until then", 1);
            } else { w.wait(3_200).await; }
        }
        mid("   a look, when all is there", looks[1..].to_vec());
    }
}
