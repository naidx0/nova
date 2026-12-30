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
fn more(n: usize) {
    TIMES.fetch_add(1, Relaxed);
    ALL.fetch_add(n, Relaxed);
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
                let (peak, rss) = (PEAK.load(Relaxed), anon());
                PEAK.store(LIVE.load(Relaxed), Relaxed);
                let trimmed = if line.unwrap() == "trim" {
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
        self.say(&Up::Do(Do { id, act: Act::Say { thing, item: ItemId::new(), text: text.into(), files: vec![], pick: Some(pick()), how: How::Now } }));
        let (mut grown, mut came) = (0, 0);
        loop {
            match self.hear().await {
                Down::Grow { .. } => grown += 1,
                Down::Items { items, .. } => {
                    came += items.len();
                    if items.iter().any(|it| it.thing == thing && matches!(it.body, Body::Ended(_))) { return (grown, came); }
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
        w.turn(thing, "say hello").await;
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
    }
}

async fn days() {
    println!("\nC. Days of work: 50 sessions that each work and end, again and again");
    for quick in [false, true] {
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
