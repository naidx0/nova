//! Measuring only: `cargo test --release -p nova-host --features nova-host/pretend --test all -- --ignored --nocapture --test-threads=1 hunt_agents`.
#![allow(clippy::unwrap_used, clippy::pedantic)]
#![cfg(target_os = "linux")]

use crate::{desk, terminal::pane, thrift::Tools};
use desk::{puppet::*, *};
use nova_agents::{Event, Tell};
use nova_link::Local;
use nova_model::{terminal::*, *};
use nova_store::{Keep, Store};
use nova_terminal::{Screen, Seen};
use pane::{Pane, SIZE};
use serde_json::json;
use std::{path::Path, time::Duration};
use tokio::time::Instant;

fn show(what: &str, mut all: Vec<f64>) {
    all.sort_by(f64::total_cmp);
    println!("| {what} | {:.2} | {:.2} to {:.2} | {} |", all[all.len() / 2], all[0], all[all.len() - 1], all.len());
}

/// Seconds of the processor, and KB: all resident, and its own.
fn uses(pid: u32) -> (f64, u64, u64) {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    let words: Vec<&str> = stat.rsplit_once(')').unwrap().1.split_whitespace().collect();
    let ticks: f64 = words[11].parse::<f64>().unwrap() + words[12].parse::<f64>().unwrap();
    let smaps = std::fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).unwrap();
    let kb = |name: &str| -> u64 {
        smaps.lines().filter(|l| l.starts_with(name)).filter_map(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()).sum()
    };
    (ticks / 100.0, kb("Rss:"), kb("Private_"))
}

fn floods() -> Vec<(&'static str, String)> {
    let to = |one: &str, mb: usize| one.repeat((mb << 20) / one.len());
    vec![
        ("plain lines of 100", to(&format!("{}\r\n", "a line of a log with words ".repeat(4)), 20)),
        ("a colour each word", to(&format!("{}\r\n", (0..12).map(|i| format!("\x1b[3{}mword{i}\x1b[0m ", i % 7 + 1)).collect::<String>()), 20)),
        ("a true colour each letter", to(&format!("{}\r\n", (0..80).map(|i| format!("\x1b[38;2;{i};{};9m#", i * 2)).collect::<String>()), 20)),
        ("only `y`", to("y\r\n", 20)),
        ("one line without an end", to("0123456789abcdef", 20)),
        ("letters of others", to(&format!("{}\r\n", "日本語のログ ".repeat(8)), 20)),
        ("the screen drawn anew", to(&format!("\x1b[H{}", (0..39).map(|i| format!("\x1b[3{}mrow {i} of a program that fills it\x1b[K\r\n", i % 7 + 1)).collect::<String>()), 20)),
    ]
}

/// MB a second through the screen and its history, without a window.
#[test]
#[ignore]
fn throughput() {
    println!("| flood | MB/s | spread | times |");
    for (what, text) in floods() {
        let all = (0..5).map(|_| {
            let mut screen = Screen::new(Size { cols: 120, rows: 40 }, RunId::new(), 0);
            let began = Instant::now();
            text.as_bytes().chunks(64 << 10).for_each(|it| screen.take(it));
            (text.len() >> 20) as f64 / began.elapsed().as_secs_f64()
        });
        show(what, all.collect());
    }
    // What a window gets for one change, and what the others cost with a full history.
    let mut screen = Screen::new(Size { cols: 120, rows: 40 }, RunId::new(), 0);
    let line = "a line of a log with words \x1b[32mok\x1b[0m and number";
    let text: String = (0..101_000).map(|i| format!("{line} {i}\r\n")).collect();
    screen.take(text.as_bytes());
    let mut seen = Seen::default();
    let bytes = |it: &Frame| serde_json::to_vec(it).unwrap().len();
    println!("first frame: {} B", screen.frame(&mut seen).map_or(0, |it| bytes(&it)));
    screen.take(b"x");
    println!("one letter: {} B", screen.frame(&mut seen).map_or(0, |it| bytes(&it)));
    screen.take(format!("{line}\r\n").as_bytes());
    println!("one new line: {} B", screen.frame(&mut seen).map_or(0, |it| bytes(&it)));
    screen.take(text.as_bytes());
    println!("a flood: {} B", screen.frame(&mut seen).map_or(0, |it| bytes(&it)));
    let timed = |n: usize, mut f: Box<dyn FnMut() + '_>| -> Vec<f64> {
        (0..n).map(|_| { let began = Instant::now(); f(); began.elapsed().as_secs_f64() * 1e3 }).collect()
    };
    let took = timed(50, Box::new(|| { screen.take(b"x"); _ = screen.frame(&mut seen); }));
    show("a letter and its frame, ms", took);
    show("search in 100,000 rows, nothing found, ms", timed(7, Box::new(|| _ = screen.find("nowhere", 1000))));
    show("search in 100,000 rows, one letter, ms", timed(7, Box::new(|| _ = screen.find("log", 1000))));
    show("what is kept, ms", timed(7, Box::new(|| _ = serde_json::to_vec(&screen.keep()).unwrap())));
    println!("kept: {} KB", serde_json::to_vec(&screen.keep()).unwrap().len() >> 10);
    let mut cols = 120;
    show("another width, ms", timed(7, Box::new(|| { cols = if cols == 120 { 60 } else { 120 }; screen.resize(Size { cols, rows: 40 }) })));
    while screen.is_loose() { screen.presses(); }
    show("search when pressed, ms", timed(7, Box::new(|| _ = screen.find("nowhere", 1000))));
}

/// `cat` of 100 MB in a real shell in the real engine.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn cat() {
    let folder = tempfile::tempdir().unwrap();
    let host = Engine::start(folder.path());
    let mut window = Window::open(folder.path());
    let thing = window.make(Kind::Terminal { shell: Some("/bin/sh".into()) }).await;
    let mut pane = Pane::open(folder.path(), thing);
    pane.write("PS1='> '; clear\r");
    pane.until("a clean prompt", |p| p.screen().trim() == ">").await;
    let all = floods();
    for (n, mb) in [(0, 100), (1, 100), (3, 100)] {
        let file = folder.path().join("flood");
        let text = all[n].1.replace("\r\n", "\n");
        std::fs::write(&file, text.repeat(mb / 20)).unwrap();
        for seen in [true, false] {
            let (mut took, mut cpu, mut frames) = (vec![], vec![], 0);
            for round in 0..5 {
                let done = folder.path().join(format!("done{n}{seen}{round}"));
                let (before, was, began) = (uses(host.pid()).0, pane.frames, Instant::now());
                pane.write(&format!("cat '{}'; touch '{}'\r", file.display(), done.display()));
                if seen {
                    while !done.exists() { pane.wait(5).await; }
                } else {
                    pane.wait(20).await;
                    // Nobody reads: at most three frames wait.
                    while !done.exists() { tokio::time::sleep(Duration::from_millis(5)).await; }
                }
                took.push(began.elapsed().as_secs_f64());
                pane.wait(300).await;
                cpu.push(uses(host.pid()).0 - before);
                frames += pane.frames - was;
            }
            let how = if seen { "seen" } else { "read by nobody" };
            show(&format!("cat {mb} MB, {}, {how}, s", all[n].0), took);
            show(&format!("  processor of the engine, s ({} frames each)", frames / 5), cpu);
        }
    }
    println!("engine: {:?}", uses(host.pid()));
    // The same without Nova: a console that only throws it away.
    let bare = "import os,pty,sys,time\npid,fd=pty.fork()\nif pid==0: os.execvp('cat',['cat',sys.argv[1]])\nt=time.time()\ntry:\n  while os.read(fd,65536): pass\nexcept OSError: pass\nprint('a console that throws it away: %.2f s'%(time.time()-t))";
    for _ in 0..3 {
        let _ = std::process::Command::new("python3").args(["-c", bare]).arg(folder.path().join("flood")).status();
    }
}

/// The tools program of each session.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn tools_program() {
    let folder = tempfile::tempdir().unwrap();
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::by(folder.path(), &[&agent], Default::default(), Some((env!("CARGO_BIN_EXE_nova-host").into(), vec!["mcp".into()])));
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "Hello").await;
    let mut p = programs.next().await;
    let Tell::Say { key, .. } = p.hear().await else { panic!() };
    p.tell(Event::Began(Some(key))).await;
    let mut starts = vec![];
    let mut all = vec![];
    for _ in 0..50 {
        let began = Instant::now();
        let mut it = Tools::of(folder.path(), &p.proof, &p.who).await;
        it.say("tools/list", json!({})).await;
        let list = it.next().await;
        starts.push(began.elapsed().as_secs_f64() * 1e3);
        if all.is_empty() { println!("list: {} B", list.to_string().len()); }
        all.push(it);
    }
    show("program of the tools, until it has said its list, ms", starts);
    let me = std::process::id();
    let mine: Vec<u32> = std::fs::read_dir("/proc").unwrap().filter_map(|it| it.ok()?.file_name().to_str()?.parse().ok())
        .filter(|pid: &u32| std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| s.contains(&format!(") S {me} "))))
        .collect();
    println!("{} programs", mine.len());
    let before: f64 = mine.iter().map(|&pid| uses(pid).0).sum();
    show("each resident, KB", mine.iter().map(|&pid| uses(pid).1 as f64).collect());
    show("each its own, KB", mine.iter().map(|&pid| uses(pid).2 as f64).collect());
    w.wait(20_000).await;
    println!("50 of them in 20 s: {:.2} s of the processor", mine.iter().map(|&pid| uses(pid).0).sum::<f64>() - before);
}

/// 50 sessions that have answered once, in the real engine.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn idle() {
    let folder = tempfile::tempdir().unwrap();
    let host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    w.wait(3_000).await;
    let before = uses(host.pid());
    w.wait(20_000).await;
    println!("no session, 20 s: {:.2} s; {:?}", uses(host.pid()).0 - before.0, uses(host.pid()));
    for _ in 0..50 {
        let thing = w.thread().await;
        w.look_at(thing).await;
        w.say(thing, "say Hello").await;
        w.ended(thing, 1).await;
    }
    w.wait(3_000).await;
    let before = uses(host.pid());
    w.wait(20_000).await;
    println!("50 idle sessions, 20 s: {:.2} s; {:?}", uses(host.pid()).0 - before.0, uses(host.pid()));
}

fn fill(folder: &Path, space: WorkspaceId, threads: usize) {
    let shop = folder.join("shop");
    std::fs::create_dir_all(&shop).unwrap();
    std::fs::write(shop.join("big.txt"), "a line of a big file, some more words in it\n".repeat(90_000)).unwrap();
    let mut store = Store::open(&folder.join("nova.db")).unwrap();
    let at = Some(shop.display().to_string());
    store.write(Keep::Soon, |w| w.put_workspace(Workspace::new(space, "shop".into(), at, w.now))).unwrap();
    for start in (0..threads).step_by(500) {
        store.write(Keep::Soon, |w| {
            for n in start..(start + 500).min(threads) {
                let id = ThingId::new();
                w.put_thing(Thing::new(id, space, Kind::Thread { pick: Some(pick_of("a")) }, format!("Orders {n}"), w.now))?;
                for m in 0..5 {
                    let text = format!("The quartz lamp and the cobalt glass of order {n} are ready. {m}");
                    w.add(id, ItemId::new(), None, Body::Words { text, done: true })?;
                }
            }
            Ok(())
        }).unwrap();
    }
}

/// How an agent waits as the list of sessions grows.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore]
async fn sessions() {
    for threads in [100, 2_000, 20_000] {
        let folder = tempfile::tempdir().unwrap();
        let space = WorkspaceId::new();
        fill(folder.path(), space, threads);
        let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
        let _host = Here::by(folder.path(), &[&agent], Default::default(), Some((env!("CARGO_BIN_EXE_nova-host").into(), vec!["mcp".into()])));
        let mut w = Window::open(folder.path());
        w.wait(1_000).await;
        println!("## {threads} sessions");
        let ms = |began: Instant| began.elapsed().as_secs_f64() * 1e3;
        let (mut first, mut next, mut piece) = (vec![], vec![], vec![]);
        let mut last = None;
        for _ in 0..10 {
            let id = ThingId::new();
            w.ok(Act::Make { id, workspace: space, kind: Kind::Thread { pick: Some(pick_of("a")) }, name: Some("Clerk".into()) }).await;
            let began = Instant::now();
            w.say(id, "Hello").await;
            let mut p = programs.next().await;
            let key = p.begin().await;
            first.push(ms(began));
            p.end(key, Why::Done).await;
            w.wait(20).await;
            let began = Instant::now();
            w.say(id, "And now?").await;
            let key = p.begin().await;
            next.push(ms(began));
            w.look_at(id).await;
            // Until all of an answer of 2,000 pieces has been there.
            let began = Instant::now();
            for i in 0..2_000 { p.words("m", &format!("word {i} ")).await; }
            p.words("m", "the end").await;
            w.until("the end", |w| w.words(id).last().is_some_and(|it| it.ends_with("the end"))).await;
            piece.push(ms(began));
            last = Some((p, key, id));
        }
        show("first message, ms", first);
        show("next message, ms", next);
        show("answer in 2,000 pieces at the window, ms", piece);
        let (p, _key, _) = last.unwrap();
        let mut tools = Tools::of(folder.path(), &p.proof, &p.who).await;
        for (what, name, given) in [
            ("find", "find", json!({})),
            ("find one word", "find", json!({"words": "quartz"})),
            ("find two, never together", "find", json!({"words": "quartz marble"})),
            ("read 4 MB file, first page", "read", json!({"what": "big.txt"})),
            ("read 4 MB file, late page", "read", json!({"what": "big.txt", "from": 80_000})),
            ("history of itself", "read", json!({"what": "me"})),
        ] {
            let mut all = vec![];
            for n in 0..11 {
                let began = Instant::now();
                tools.say("tools/call", json!({"name": name, "arguments": given})).await;
                let came = tools.next().await;
                if n > 0 { all.push(ms(began)); } else if came["result"]["isError"] == true { println!("({what}: {})", came["result"]); }
                w.wait(1).await;
            }
            show(&format!("{what}, ms"), all);
        }
    }
}

/// An answer in 20,000 pieces through the engine to a window that looks at it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore]
async fn pieces() {
    for count in [200, 2_000, 20_000, 60_000] {
        let folder = tempfile::tempdir().unwrap();
        let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
        let _host = Here::start(folder.path(), &[&agent]);
        let mut w = Window::open(folder.path());
        let mut all = vec![];
        for _ in 0..5 {
            let id = w.thread_with(pick_of("a")).await;
            w.look_at(id).await;
            w.say(id, "Hello").await;
            let mut p = programs.next().await;
            let key = p.begin().await;
            let began = Instant::now();
            let sender = tokio::spawn(async move {
                for i in 0..count { p.words("m", &format!("word {i} ")).await; }
                p.words("m", "the end").await;
                p.end(key, Why::Done).await;
                p
            });
            w.ended(id, 1).await;
            all.push(began.elapsed().as_secs_f64() * 1e3);
            assert!(w.words(id).last().unwrap().ends_with("the end"));
            drop(sender.await.unwrap());
        }
        show(&format!("{count} pieces, ms"), all);
    }
}

/// The processor of an engine at rest, each five seconds: which of its threads, with a window and without.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn rest() {
    let folder = tempfile::tempdir().unwrap();
    // The pretend one looks at files of its tests all the time. This is the real one, which finds no agent at all.
    let mut program = std::process::Command::new(env!("CARGO_BIN_EXE_nova-host"));
    for (name, value) in [("PATH", "/nowhere"), ("SHELL", "/bin/false")] {
        program.env(name, value);
    }
    program.env("HOME", folder.path());
    let host = Engine::launch(program, folder.path(), &[]);
    let mut w = Some(Window::open(folder.path()));
    println!("pid {} (perf or strace may look now)", host.pid());
    let mut was = uses(host.pid()).0;
    for at in 1..=12 {
        if at == 9 {
            w = None;
        }
        match &mut w {
            Some(w) => w.wait(5_000).await,
            None => tokio::time::sleep(Duration::from_secs(5)).await,
        }
        let now = uses(host.pid()).0;
        println!("| {} s, {} | {:.0} ms |", at * 5, if w.is_some() { "a window" } else { "none" }, (now - was) * 1e3);
        was = now;
    }
}
