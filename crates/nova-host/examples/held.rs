//! What the engine holds and what each event asks of the allocator, exactly. The engine is this program again, so its numbers
//! are its own: `cargo run --release -p nova-host --features nova-host/pretend --example held [part]`.
#![allow(clippy::unwrap_used)]

use nova_link::{Ear, Line, Local, Out, Road};
use nova_model::*;
use nova_store::{Keep, Store};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
    time::{Duration, Instant},
};

struct Counts;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static ALL: AtomicUsize = AtomicUsize::new(0);
static TIMES: AtomicUsize = AtomicUsize::new(0);
/// With `HELD_TRACE` in the engine: who asks, one sample for every 16 KB.
static TRACE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static WHO: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(vec![]);
thread_local! { static IN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
#[cold]
fn sample(times: usize) {
    if IN.try_with(|it| it.replace(true)).unwrap_or(true) { return; }
    let all = std::backtrace::Backtrace::force_capture().to_string();
    // The names alone, the innermost first.
    let names = all.lines().map(str::trim).filter(|it| !it.starts_with("at ")).filter_map(|it| it.split_once(": ").map(|it| it.1));
    let own: Vec<&str> = names.filter(|it| it.contains("nova_") && !it.contains("held") && !it.contains("serde") && !it.contains("rusqlite") && !it.contains("tokio::")).take(5).collect();
    let own = own.join(" < ");
    if let Ok(mut who) = WHO.lock() { (0..times).for_each(|_| who.push(own.clone())); }
    IN.with(|it| it.set(false));
}
fn more(n: usize) {
    TIMES.fetch_add(1, Relaxed);
    let before = ALL.fetch_add(n, Relaxed);
    if TRACE.load(Relaxed) && (before + n) / (16 << 10) > before / (16 << 10) { sample((before + n) / (16 << 10) - before / (16 << 10)); }
    PEAK.fetch_max(LIVE.fetch_add(n, Relaxed) + n, Relaxed);
}
// SAFETY: it only counts and hands everything on.
unsafe impl GlobalAlloc for Counts {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        more(l.size());
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        LIVE.fetch_sub(l.size(), Relaxed);
        more(n);
        unsafe { System.realloc(p, l, n) }
    }
}
#[global_allocator]
static A: Counts = Counts;

unsafe extern "C" {
    fn malloc_trim(pad: usize) -> i32;
}

fn anon() -> usize {
    let all = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = all.lines().find_map(|it| it.strip_prefix("RssAnon:")).unwrap();
    line.split_whitespace().next().unwrap().parse::<usize>().unwrap() * 1024
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if std::env::var_os("HELD_HOST").is_some() {
        // SAFETY: nothing else runs yet.
        unsafe { std::env::remove_var("HELD_HOST") };
        std::thread::spawn(|| {
            for line in std::io::stdin().lock().lines() {
                // SAFETY: both only look or give back what nobody uses.
                let sqlite = unsafe { rusqlite::ffi::sqlite3_memory_used() } as usize;
                let threads = std::fs::read_dir("/proc/self/task").unwrap().count();
                let line = line.unwrap();
                if line == "trace on" { TRACE.store(true, Relaxed); }
                if line == "trace off" {
                    TRACE.store(false, Relaxed);
                    let who = std::mem::take(&mut *WHO.lock().unwrap());
                    let mut sums = std::collections::HashMap::<String, usize>::new();
                    let all = who.len();
                    for it in who { *sums.entry(it).or_default() += 1; }
                    let mut sums: Vec<_> = sums.into_iter().collect();
                    sums.sort_by_key(|it| std::cmp::Reverse(it.1));
                    eprintln!("    {all} samples of 16 KB");
                    for (who, n) in sums.iter().take(28) { eprintln!("    {:4.1}% {who}", *n as f64 * 100.0 / all.max(1) as f64); }
                }
                let (peak, rss) = (PEAK.load(Relaxed), anon());
                PEAK.store(LIVE.load(Relaxed), Relaxed);
                let trimmed = if line == "trim" {
                    // SAFETY: as above.
                    unsafe { malloc_trim(0) };
                    anon()
                } else {
                    rss
                };
                println!(
                    "HELD {} {} {} {} {} {} {} {}",
                    LIVE.load(Relaxed), peak, ALL.load(Relaxed), TIMES.load(Relaxed), sqlite, rss, trimmed, threads
                );
            }
        });
        let _ = nova_host::program(args.into_iter());
        return;
    }
    if args.first().is_some_and(|it| it == "mcp" || it == "pretend-server") {
        let _ = nova_host::program(args.into_iter());
        return;
    }
    let part = args.first().cloned().unwrap_or_default();
    let has = |it: &str| part.is_empty() || part.contains(it);
    tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap().block_on(async {
        if has("a") { sizes().await }
        if has("b") { events().await }
        if has("c") { days().await }
        if has("d") { slow().await }
        if has("e") { looks().await }
        if has("f") { long_talks().await }
        if has("g") { rows().await }
    });
}

#[derive(Clone, Copy, Debug)]
struct Now { live: usize, peak: usize, all: usize, times: usize, sqlite: usize, rss: usize, trimmed: usize, threads: usize }

struct Engine { child: Child, ask: ChildStdin, says: BufReader<ChildStdout> }

impl Engine {
    fn start(folder: &Path, quick: bool) -> Self {
        let mut it = Command::new(std::env::current_exe().unwrap());
        it.arg(folder).arg("--pretend").env("HELD_HOST", "1").env("SHELL", "/bin/sh");
        if quick { it.arg("--quick"); }
        let mut child = it.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let (ask, says) = (child.stdin.take().unwrap(), BufReader::new(child.stdout.take().unwrap()));
        Self { child, ask, says }
    }
    fn now(&mut self, how: &str) -> Now {
        writeln!(self.ask, "{how}").unwrap();
        loop {
            let mut line = String::new();
            assert!(self.says.read_line(&mut line).unwrap() > 0, "the engine is gone");
            let Some(all) = line.strip_prefix("HELD ") else { continue };
            let v: Vec<usize> = all.split_whitespace().map(|it| it.parse().unwrap()).collect();
            return Now { live: v[0], peak: v[1], all: v[2], times: v[3], sqlite: v[4], rss: v[5], trimmed: v[6], threads: v[7] };
        }
    }
    fn says(&mut self, what: &str) -> Now {
        let it = self.now("trim");
        println!(
            "  {what}: rust {:.2} MB (peak {:.2}), sqlite {:.2} MB, anonymous {:.1} MB, {:.1} once trimmed, {} threads",
            mb(it.live), mb(it.peak), mb(it.sqlite), mb(it.rss), mb(it.trimmed), it.threads
        );
        it
    }
}
impl Drop for Engine {
    fn drop(&mut self) { let _ = self.child.kill(); let _ = self.child.wait(); }
}

fn mb(n: usize) -> f64 { n as f64 / 1_048_576.0 }

const WORDS: &str = "The upload stops because the page reloads while the file is on its way. ";

fn fill(folder: &Path, threads: usize, each: usize) -> Vec<ThingId> {
    std::fs::create_dir_all(folder).unwrap();
    std::fs::write(folder.join("seldom"), "").unwrap();
    let mut store = Store::open(&folder.join("nova.db")).unwrap();
    let space = WorkspaceId::new();
    store.write(Keep::Soon, |w| {
        w.put_workspace(Workspace { id: space, rev: 0, name: "Work".into(), folder: None, closed: false, made: w.now, skills_off: vec![] })
    }).unwrap();
    let mut ids = vec![];
    for from in (0..threads).step_by(500) {
        let (some, _) = store.write(Keep::Soon, |w| {
            let mut some = vec![];
            for n in from..threads.min(from + 500) {
                let id = ThingId::new();
                some.push(id);
                let kind = Kind::Thread { pick: Some(pick()) };
                let made = w.now - n as i64 * 60_000;
                w.put_thing(Thing {
                    line: WORDS.trim().into(), mark: Mark::Seen, settled: n % 10 != 0,
                    ..Thing::new(id, space, kind, format!("Make the upload page work on phone {n}"), made)
                })?;
                for k in 0..each {
                    let body = match k % 5 {
                        0 => Body::Said(Said { by: Who::Me, text: WORDS.repeat(2), files: vec![], pick: None, sent: Sent::Taken, answers: vec![], left_out: false }),
                        4 => Body::Words { text: WORDS.repeat(10), done: true },
                        _ => Body::Call(Call { out: "a line of what it said, as it is\n".repeat(40), tool: Tool::Run, target: format!("npm test part-{k}"), result: "120 lines".into(), state: CallState::Done, took: Some(12), ..Call::default() }),
                    };
                    w.add(id, ItemId::new(), None, body)?;
                }
            }
            Ok(some)
        }).unwrap();
        ids.extend(some);
    }
    ids
}

fn pick() -> Pick { Pick { agent: "pretend".into(), model: Some("fine".into()), effort: None } }

struct Window { ear: Ear, line: Line }
impl Drop for Window {
    /// Else the half that sends would keep the connection.
    fn drop(&mut self) { self.line.end(None) }
}

impl Window {
    async fn open(folder: &Path) -> Self {
        let end = Instant::now() + Duration::from_secs(60);
        let stream = loop {
            match Local::of(folder).unwrap().dial().await {
                Ok(it) => break it,
                Err(e) => assert!(Instant::now() < end, "{e}"),
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        let (ear, line, send) = nova_link::open(stream);
        tokio::spawn(send);
        let it = Self { ear, line };
        it.say(&Up::Hello { protocol: PROTOCOL, window: "raw".into() });
        it
    }
    fn say(&self, up: &Up) { self.line.send(Out::words(up).unwrap()); }
    async fn hear(&mut self) -> Down {
        tokio::time::timeout(Duration::from_secs(60), self.ear.next()).await.expect("nothing came").expect("the line ended")
    }
    /// All the rows: gives the bytes of it.
    async fn watch(&mut self) -> usize {
        self.say(&Up::Watch { since: None });
        let mut size = 0;
        loop {
            let it = tokio::time::timeout(Duration::from_secs(60), self.ear.frame()).await.unwrap().unwrap();
            size += it.len();
            if let Ok(Down::Rights(_)) = serde_json::from_slice(&it) { return size; }
        }
    }
    async fn does(&mut self, act: Act) {
        let id = ActId::new();
        self.say(&Up::Do(Do { id, act }));
        loop {
            if let Down::Done { id: it, outcome } = self.hear().await && it == id {
                assert_eq!(outcome, Outcome::Ok);
                return;
            }
        }
    }
    /// Says it and waits for the end of the turn. Gives pieces of words and items that came.
    async fn turn(&mut self, thing: ThingId, text: &str) -> (usize, usize) {
        let id = ActId::new();
        let mine = ItemId::new();
        self.say(&Up::Do(Do { id, act: Act::Say { thing, item: mine, text: text.into(), files: vec![], pick: Some(pick()), how: How::Now } }));
        let (mut grown, mut came) = (0, 0);
        // A long page may still be on its way, with ends of older turns in it.
        let mut begun = false;
        loop {
            match self.hear().await {
                Down::Grow { .. } => grown += 1,
                Down::Items { items, .. } => {
                    came += items.len();
                    begun |= items.iter().any(|it| it.id == mine);
                    if begun && items.iter().any(|it| it.thing == thing && matches!(it.body, Body::Ended(_))) { return (grown, came); }
                }
                Down::Done { id: it, outcome } if it == id => assert_eq!(outcome, Outcome::Ok),
                _ => {}
            }
        }
    }
    async fn look(&mut self, thing: ThingId, last: u32) -> usize {
        self.say(&Up::Open { thing, since: None, last });
        loop {
            if let Down::Items { thing: it, items, .. } = self.hear().await && it == thing { return items.len(); }
        }
    }
}

async fn rest(ms: u64) { tokio::time::sleep(Duration::from_millis(ms)).await }

async fn sizes() {
    println!("\nA. The engine at rest, and with windows");
    for n in [0usize, 200, 2_000, 20_000] {
        let folder = tempfile::tempdir().unwrap();
        fill(folder.path(), n, if n > 5_000 { 5 } else { 10 });
        let size = |name: &str| std::fs::metadata(folder.path().join(name)).map_or(0, |it| it.len() as usize);
        println!(" {n} sessions, nova.db {:.1} MB", mb(size("nova.db") + size("nova.db-wal")));
        let mut host = Engine::start(folder.path(), false);
        let mut w = Window::open(folder.path()).await;
        w.hear().await;
        host.says("a window said hello");
        let before = host.now("");
        let bytes = w.watch().await;
        let after = host.now("");
        println!("  the whole list: {:.2} MB on the line, {:.2} MB in {} allocations, peak {:+.2} MB", mb(bytes), mb(after.all - before.all), after.times - before.times, mb(after.peak) - mb(before.live));
        host.says("it has the list");
        let sinks = tokio::spawn(async move { while w.ear.frame().await.is_ok() {} });
        rest(3_000).await;
        host.says("3 s later");
        println!("  brain.db {:.1} MB", mb(size("brain.db") + size("brain.db-wal")));
        rest(8_000).await;
        let one = host.says("11 s later");
        let mut all = vec![];
        for _ in 0..20 {
            let mut w = Window::open(folder.path()).await;
            w.watch().await;
            all.push(tokio::spawn(async move { while w.ear.frame().await.is_ok() {} }));
        }
        rest(500).await;
        let many = host.says("with 20 windows more");
        println!("  {:.0} KB a window", (many.live as f64 - one.live as f64) / 20.0 / 1024.0);
        all.iter().for_each(|it| it.abort());
        rest(2_500).await;
        host.says("they are gone");
        sinks.abort();
    }
}

async fn events() {
    println!("\nB. What each event asks of the allocator in the engine, one window watching");
    for (n, each) in [(20usize, 20usize), (2_000, 20), (20_000, 5), (20, 20_000)] {
        if std::env::var("HELD_ONLY").is_ok_and(|it| it != format!("{n}x{each}")) { continue; }
        let folder = tempfile::tempdir().unwrap();
        let all = fill(folder.path(), n, if each > 1_000 { 20 } else { each });
        let thing = all[0];
        if each > 1_000 {
            let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
            for _ in 0..each / 1_000 {
                store.write(Keep::Soon, |w| { for k in 0..1_000 { let body = if k % 10 == 0 { Body::Words { text: WORDS.repeat(5), done: true } } else { Body::Call(Call { out: "x".repeat(900), tool: Tool::Run, target: format!("part {k}"), state: CallState::Done, ..Call::default() }) }; w.add(thing, ItemId::new(), None, body)?; } Ok(()) }).unwrap();
            }
        }
        println!(" {n} sessions, {each} items in the one at work");
        let mut host = Engine::start(folder.path(), false);
        let mut w = Window::open(folder.path()).await;
        w.watch().await;
        rest(if n > 5_000 { 12_000 } else { 4_000 }).await;
        w.look(thing, 100).await;
        w.turn(thing, "say hello").await;
        w.say(&Up::Close { thing });
        rest(500).await;
        let mut idle = host.now("");
        rest(1_000).await;
        let it = host.now("");
        println!("  nothing for a second: {:.1} KB in {}", (it.all - idle.all) as f64 / 1024.0, it.times - idle.times);
        idle = it;
        let _ = idle;
        macro_rules! many { ($what:expr, $n:expr, $by:expr, $does:expr) => {{
            let mut got = vec![];
            let mut per = 1.0;
            for _ in 0..$n {
                let (a, t) = (host.now(""), Instant::now());
                let by: usize = $does;
                let ms = t.elapsed().as_secs_f64() * 1e3;
                rest(60).await;
                let b = host.now("");
                per = by.max(1) as f64;
                got.push(((b.all - a.all) as f64 / 1024.0 / per, (b.times - a.times) as f64 / per, ms, (b.peak as f64 - a.live as f64) / 1024.0));
            }
            let _ = per;
            got.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (lo, mid, hi) = (got[0], got[got.len() / 2], got[got.len() - 1]);
            println!("  {}: {:.1} KB in {:.0} allocations ({:.1} to {:.1} KB), peak +{:.0} KB, {:.1} ms, n={}{}", $what, mid.0, mid.1, lo.0, hi.0, mid.3, mid.2, got.len(), $by);
        }}; }
        let other = all[1];
        many!("a session is renamed", 9, "", { w.does(Act::Rename { id: other, name: "Another name".into() }).await; 1 });
        many!("a talk is opened at its end, 100 items", 9, "", { w.look(thing, 100).await; w.say(&Up::Close { thing }); 1 });
        w.look(thing, 100).await;
        many!("a whole small turn", 9, "", { w.turn(thing, "say hello").await; 1 });
        many!("a turn of 20 commands", 5, " (for each command)", { w.turn(thing, &(0..20).map(|k| format!("run c{k}\nran c{k} => it said this\n")).collect::<String>()).await; 20 });
        many!("a turn of 300 words that stream", 5, " (for each word)", { w.turn(thing, "type 300").await; 300 });
        let long = "a line of what it said as it is ".repeat(120);
        let text = (0..50).map(|k| format!("prints npm test => {long}{k}\n")).collect::<String>() + "ran npm test => done";
        many!("a command that prints 50 times, 4 KB of it kept", 5, " (for each time)", { w.turn(thing, &text).await; 50 });
        many!("200 thousand letters at once", 5, "", { w.turn(thing, "flood 200").await; 1 });
        host.says("after all that");
        if std::env::var_os("HELD_TRACE").is_some() {
            let commands = (0..200).map(|k| format!("run c{k}\nran c{k} => it said this\n")).collect::<String>();
            for (what, text) in [("a small turn, 10 times", "say hello".to_owned()), ("200 commands", commands), ("a command that prints", text.clone()), ("200 thousand letters", "flood 200".into())] {
                println!("  who asks: {what}");
                host.now("trace on");
                for _ in 0..if text == "say hello" { 10 } else { 1 } { w.turn(thing, &text).await; }
                host.now("trace off");
            }
        }
    }
}

async fn days() {
    println!("\nC. Days of work: 50 sessions that each work and end, again and again");
    for quick in if std::env::var_os("HELD_ONE").is_some() { vec![] } else { vec![false, true] } {
        let folder = tempfile::tempdir().unwrap();
        let all = fill(folder.path(), 400, 10);
        let mut host = Engine::start(folder.path(), quick);
        let mut w = Window::open(folder.path()).await;
        w.watch().await;
        rest(3_000).await;
        println!(" agents wait {}", if quick { "five seconds for more" } else { "ten minutes for more" });
        let first = host.says("before");
        let long = "a line of what it said as it is ".repeat(120);
        for round in 1..=6 {
            for at in 0..50 {
                // The second half works in others than the rounds before.
                let thing = all[if round > 3 { (round - 3) * 50 + at } else { at }];
                w.look(thing, 100).await;
                w.turn(thing, &format!("say {WORDS}\nran npm test => {long}\nread a.rs, b.rs\nthink {WORDS}\nflood 20\nsay Done")).await;
                w.say(&Up::Close { thing });
            }
            rest(if quick { 6_500 } else { 800 }).await;
            let now = host.says(&format!("after round {round}{}", if round > 3 { ", 50 others" } else { "" }));
            println!("   {:+.1} KB a session of those 50 since the beginning", (now.live as f64 - first.live as f64) / 1024.0 / 50.0);
        }
    }
    // A single session, many turns.
    let folder = tempfile::tempdir().unwrap();
    let all = fill(folder.path(), 5, 10);
    let mut host = Engine::start(folder.path(), false);
    let mut w = Window::open(folder.path()).await;
    w.watch().await;
    rest(2_000).await;
    println!(" one session, one agent that goes on");
    host.says("before");
    w.look(all[0], 100).await;
    w.look(all[1], 100).await;
    for k in 1..=600 {
        w.turn(all[0], "ran npm test => done\nread a.rs, b.rs\nsay Done").await;
        if [50, 200, 600].contains(&k) { rest(300).await; host.says(&format!("after {k} turns")); }
    }
    // One turn that is very long.
    for calls in [500, 3_000] {
        let text = (0..calls).map(|k| format!("run c{k}\nran c{k} => it said this\n")).collect::<String>();
        let before = host.now("");
        let t = Instant::now();
        w.turn(all[1], &text).await;
        let after = host.now("");
        println!("  one turn of {calls} commands: {:.1} KB for each, peak {:+.1} MB, {:.1} s", (after.all - before.all) as f64 / 1024.0 / calls as f64, mb(after.peak) - mb(before.live), t.elapsed().as_secs_f64());
    }
    host.says("after it");
}

/// The Inbox looks (every 2 minutes by itself, and every 3 s at most while somebody shows it), and what others wait for then.
async fn looks() {
    println!("\nE. One look into the Inbox, and how long another window waits meanwhile for the engine");
    for n in [2usize, 200, 2_000, 20_000] {
        let folder = tempfile::tempdir().unwrap();
        let all = fill(folder.path(), n, 5);
        let mut host = Engine::start(folder.path(), false);
        let mut w = Window::open(folder.path()).await;
        let mut probe = Window::open(folder.path()).await;
        w.watch().await;
        // The first look of all takes in every session.
        rest(if n > 5_000 { 14_000 } else { 4_000 }).await;
        let look = || Up::Get { id: 7, get: Get::Inbox(nova_model::brain::AskBrain::Look(nova_model::brain::Look { count: 50, ..Default::default() })) };
        let mut got = vec![];
        let mut quiet = vec![];
        for turn in 0..7 {
            rest(3_100).await;
            // As many opens as fit, without a look.
            let mut most = 0.0f64;
            for _ in 0..100 { let t = Instant::now(); probe.look(all[0], 1).await; most = most.max(t.elapsed().as_secs_f64() * 1e3); }
            quiet.push(most);
            // What the pretend services do all the time is taken off.
            let (a, t) = (host.now(""), Instant::now());
            rest(300).await;
            let (b, noise) = (host.now(""), t.elapsed().as_secs_f64());
            let noise = ((b.all - a.all) as f64 / noise, (b.times - a.times) as f64 / noise);
            let a = host.now("");
            let t = Instant::now();
            w.say(&look());
            let (mut most, mut took) = (0.0f64, 0.0);
            loop {
                let one = Instant::now();
                tokio::select! {
                    it = w.hear(), if took == 0.0 => { if let Down::Got { id: 7, .. } = it { took = t.elapsed().as_secs_f64(); } }
                    _ = probe.look(all[0], 1) => { most = most.max(one.elapsed().as_secs_f64() * 1e3); if took > 0.0 { break; } }
                }
            }
            let b = host.now("");
            let all = t.elapsed().as_secs_f64();
            if turn > 0 { got.push([((b.all - a.all) as f64 - noise.0 * all) / 1048576.0, (b.times - a.times) as f64 - noise.1 * all, took * 1e3, most, (b.peak as f64 - a.live as f64) / 1048576.0]); }
        }
        let mid = |at: usize| { let mut v: Vec<f64> = got.iter().map(|it| it[at]).collect(); v.sort_by(f64::total_cmp); (v[v.len() / 2], v[0], v[v.len() - 1]) };
        quiet.sort_by(f64::total_cmp);
        println!(" {n} sessions, n={}", got.len());
        for (at, what) in ["MB asked for (with the opens of the other window)", "allocations", "ms until its answer", "ms the other window waited at most", "MB peak over rest"].iter().enumerate() {
            let (m, lo, hi) = mid(at);
            println!("  {what}: {m:.1} ({lo:.1} to {hi:.1})");
        }
        println!("  without a look the other window waits at most {:.1} ms", quiet[quiet.len() / 2]);
    }
}

/// What a turn says in rows, and which of those rows make a window sort its whole list again (see `put` in nova-desk).
async fn rows() {
    println!("\nG. Rows that a turn tells, one session");
    let folder = tempfile::tempdir().unwrap();
    let all = fill(folder.path(), 20, 5);
    let _host = Engine::start(folder.path(), false);
    let mut w = Window::open(folder.path()).await;
    w.watch().await;
    rest(2_000).await;
    let steps: String = (0..10).map(|k| format!("run c{k}\nran c{k} => ok\nread a{k}.rs\nthink {WORDS}\nsay Next {k}\n")).collect();
    let id = ActId::new();
    w.say(&Up::Do(Do { id, act: Act::Say { thing: all[0], item: ItemId::new(), text: steps, files: vec![], pick: Some(pick()), how: How::Now } }));
    let (mut last, mut told, mut sorts, mut touched) = (None::<Thing>, 0, 0, 0);
    loop {
        match w.hear().await {
            Down::Rows { rows, .. } => for row in rows {
                let Row::Thing(it) = row else { continue };
                if it.id != all[0] { continue; }
                told += 1;
                if let Some(was) = &last {
                    sorts += usize::from(was.mark != it.mark || was.touched != it.touched || was.times.later != it.times.later);
                    touched += usize::from(was.touched != it.touched);
                }
                let over = last.is_some() && !it.busy();
                last = Some(it);
                if over { println!("  10 commands, 10 reads, 10 thoughts, 10 answers: {told} rows, {sorts} sort the list, {touched} of them by a new time"); return; }
            },
            _ => {}
        }
    }
}

/// Talks that are long: opened, read back to their beginning, and closed.
async fn long_talks() {
    println!("\nF. Long talks opened, read to their beginning and closed");
    let folder = tempfile::tempdir().unwrap();
    let all = fill(folder.path(), 20, 5_000);
    let mut host = Engine::start(folder.path(), false);
    let mut w = Window::open(folder.path()).await;
    w.watch().await;
    rest(8_000).await;
    host.says("before");
    for (k, thing) in all.iter().enumerate() {
        w.look(*thing, 100).await;
        let mut before = 4_901;
        while before > 1 {
            w.say(&Up::Get { id: 9, get: Get::Older { thing: *thing, before, count: 100 } });
            before = loop {
                if let Down::Got { id: 9, got: Ok(Got::Older { items, .. }) } = w.hear().await { break items.last().map_or(1, |it| it.n); }
            };
        }
        w.say(&Up::Close { thing: *thing });
        if [0, 4, 19].contains(&k) { host.says(&format!("{} of 5,000 items each", k + 1)); }
    }
}

async fn slow() {
    println!("\nD. Windows that do not read");
    let folder = tempfile::tempdir().unwrap();
    let all = fill(folder.path(), 20_000, 2);
    let mut host = Engine::start(folder.path(), false);
    let mut w = Window::open(folder.path()).await;
    w.watch().await;
    rest(10_000).await;
    host.says("one that reads");
    let mut deaf = vec![];
    for _ in 0..5 {
        let it = Window::open(folder.path()).await;
        it.say(&Up::Watch { since: None });
        it.say(&Up::Open { thing: all[0], since: None, last: 100 });
        deaf.push(it);
    }
    rest(3_000).await;
    host.says("5 more asked for the list and read nothing");
    w.look(all[0], 100).await;
    for k in 1..=4 {
        w.turn(all[0], &"flood 250\n".repeat(16)).await;
        rest(300).await;
        host.says(&format!("{} MB of words later", 4 * k));
    }
    drop(deaf);
    rest(3_000).await;
    host.says("they are gone");
}
