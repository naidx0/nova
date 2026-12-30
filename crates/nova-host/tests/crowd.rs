//! Only to measure. Many sessions at work at once: what the engine takes, how long a press waits, and how both grow.
//! `NOVA_CROWD=<what> <all> --exact crowd::crowd --nocapture --ignored`, see `crowd`.
#![allow(clippy::unwrap_used, clippy::print_stdout)]

use crate::desk::{self, puppet::*};
use nova_agents::{Event, Tell};
use nova_host::{Limits, hunt};
use nova_link::{Line, Road as _, Local, Out};
use nova_model::{
    tools::{Use, Want},
    *,
};
use nova_store::{Keep, Store};
use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::SeqCst},
    },
    time::Duration,
};
use tokio::time::{Instant, sleep};

fn env(name: &str, usual: usize) -> usize {
    std::env::var(name).ok().and_then(|it| it.parse().ok()).unwrap_or(usual)
}

/// Processor time of the engine's threads: all but those of the test, in ms.
fn cpu() -> f64 {
    let mut ticks = 0;
    for task in std::fs::read_dir("/proc/self/task").unwrap().flatten() {
        let Ok(stat) = std::fs::read_to_string(task.path().join("stat")) else { continue };
        let (head, rest) = stat.rsplit_once(')').unwrap();
        if head.contains("(client") || head.contains("(crowd") {
            continue;
        }
        let parts: Vec<&str> = rest.split_whitespace().collect();
        ticks += parts[11].parse::<u64>().unwrap() + parts[12].parse::<u64>().unwrap();
    }
    ticks as f64 * 10.0
}

/// Counted by the library that slows the disk, when that is there.
fn syncs() -> u64 {
    let all = std::fs::read(std::env::var("NOVA_SYNCS").unwrap_or_default()).unwrap_or_default();
    all.get(..8).map_or(0, |it| u64::from_le_bytes(it.try_into().unwrap()))
}

#[derive(Default)]
struct Came {
    frames: AtomicU64,
    bytes: AtomicU64,
}

/// A window that only reads.
struct Sink {
    line: Line,
    ear: nova_link::Ear,
}

impl Sink {
    async fn open(folder: &Path) -> Self {
        let stream = loop {
            match Local::of(folder).unwrap().dial().await {
                Ok(stream) => break stream,
                Err(_) => sleep(Duration::from_millis(20)).await,
            }
        };
        let (ear, line, send) = nova_link::open(stream);
        tokio::spawn(send);
        let it = Self { line, ear };
        it.say(&Up::Hello { protocol: PROTOCOL, window: "test".into() });
        it
    }
    fn say(&self, up: &Up) {
        self.line.send(Out::words(up).unwrap());
    }
    async fn until(&mut self, head: &[u8]) -> Vec<u8> {
        loop {
            let frame = self.ear.frame().await.unwrap();
            if frame.starts_with(head) {
                return frame.to_vec();
            }
        }
    }
    async fn does(&mut self, act: Act) {
        self.say(&Up::Do(Do { id: ActId::new(), act }));
        let done = self.until(b"{\"done\"").await;
        assert!(done.windows(4).any(|it| it == b"\"ok\""), "{}", String::from_utf8_lossy(&done));
    }
    fn reads(mut self) -> Arc<Came> {
        let came = Arc::new(Came::default());
        let is = came.clone();
        tokio::spawn(async move {
            while let Ok(frame) = self.ear.frame().await {
                is.frames.fetch_add(1, SeqCst);
                is.bytes.fetch_add(frame.len() as u64, SeqCst);
            }
        });
        came
    }
}

/// A project of its own with `FILES` files, in git with `GIT=1`.
fn project(folder: &Path) -> std::path::PathBuf {
    let shop = folder.join("shop");
    std::fs::create_dir_all(&shop).unwrap();
    for n in 0..env("FILES", 0) {
        let dir = shop.join(format!("part{}", n / 100));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("f{n}.rs")), format!("fn lamp_{n}() {{}}\n").repeat(60)).unwrap();
    }
    if env("GIT", 0) == 1 {
        for args in [&["init", "-q"][..], &["add", "-A"], &["-c", "user.name=a", "-c", "user.email=a@b.c", "commit", "-qm", "a"]] {
            assert!(std::process::Command::new("git").args(args).current_dir(&shop).status().unwrap().success());
        }
    }
    shop
}

/// N sessions in one project get their message in the same moment, some rounds long, and all end in the same moment.
async fn burst(n: usize, windows: usize) {
    let mut house = House::new().await;
    house.windows(&[], windows, 0).await;
    let rounds = env("ROUNDS", 5);
    let (mut half, mut last, mut over) = (vec![], vec![], vec![]);
    let (mut looks, mut works) = (0, 0.0);
    for round in 0..=rounds {
        let mut ids = vec![];
        for n in 0..n {
            let id = ThingId::new();
            let kind = Kind::Thread { pick: Some(pick_of("a")) };
            house.press.does(Act::Make { id, workspace: house.space, kind, name: Some(format!("Clerk {n}")) }).await;
            ids.push(id);
        }
        let (looked, a) = (nova_changes::LOOKS_AT.load(SeqCst), cpu());
        let began = Instant::now();
        for id in ids {
            house.press.say(&Up::Do(Do { id: ActId::new(), act: desk::say(id, "Go").1 }));
        }
        let (mut took, mut programs) = (vec![], vec![]);
        for _ in 0..n {
            let mut p = house.programs.next().await;
            let key = p.begin().await;
            took.push(began.elapsed().as_secs_f64() * 1000.0);
            programs.push((p, key));
        }
        // What was asked too late is looked at still.
        sleep(Duration::from_secs(env("REST", 3) as u64)).await;
        drop(hunt::report());
        let began = Instant::now();
        for (p, key) in &programs {
            p.words("w", "It is done.").await;
            p.end(key.clone(), Why::Done).await;
        }
        let mut ended = 0;
        while ended < n as u64 && began.elapsed() < Duration::from_secs(30) {
            sleep(Duration::from_millis(2)).await;
            ended += hunt::report().iter().filter(|it| it.0.ends_with("turn.rs:2538")).map(|it| it.1.times).sum::<u64>();
        }
        let ends = began.elapsed().as_secs_f64() * 1000.0;
        // The first round opens the project.
        if round > 0 {
            half.push(at(&mut took, 50));
            last.push(at(&mut took, 100));
            over.push(ends);
            looks += nova_changes::LOOKS_AT.load(SeqCst) - looked;
            works += cpu() - a;
        }
        sleep(Duration::from_millis(500)).await;
    }
    let mut of = |all: &mut Vec<f64>| format!("{:.0} ({:.0}, {:.0})", at(all, 50), at(all, 1), at(all, 100));
    println!(
        "burst n={n} files={} git={} share={} | middle of {rounds} rounds (least, most) ms | press to agent: middle session {}, last one {} | all ended: {} | {:.1} looks a round, {:.0} ms engine cpu a round",
        env("FILES", 0),
        env("GIT", 0),
        env("NOVA_SHARE", 0),
        of(&mut half),
        of(&mut last),
        of(&mut over),
        looks as f64 / rounds as f64,
        works / rounds as f64,
    );
    drop(house.host);
}

fn fill(folder: &Path, space: WorkspaceId, threads: usize, items: usize) {
    let mut store = Store::open(&folder.join("nova.db")).unwrap();
    store
        .write(Keep::Soon, |w| {
            let shop = project(folder);
            w.put_workspace(Workspace::new(space, "shop".into(), Some(shop.display().to_string()), w.now))?;
            let mut ids = vec![];
            for n in 0..threads {
                let id = ThingId::new();
                ids.push(id);
                w.put_thing(Thing {
                    mark: Mark::Seen,
                    line: format!("What came of order {n}"),
                    settled: n % 3 == 0,
                    ..Thing::new(id, space, Kind::Thread { pick: Some(pick_of("a")) }, format!("Orders {n}"), w.now)
                })?;
            }
            for n in 0..items {
                let text = format!("The lamp of order {n} is ready. {}", "It goes out on Tuesday. ".repeat(8));
                w.add(ids[n % ids.len()], ItemId::new(), None, Body::Words { text, done: true })?;
            }
            Ok(())
        })
        .unwrap();
}

struct House {
    host: Here,
    programs: Programs,
    folder: tempfile::TempDir,
    space: WorkspaceId,
    press: Sink,
    quiet: ThingId,
}

impl House {
    async fn new() -> Self {
        let folder = tempfile::tempdir_in(std::env::var("NOVA_ROOM").unwrap_or("/tmp".into())).unwrap();
        let space = WorkspaceId::new();
        fill(folder.path(), space, env("THREADS", 100), env("ITEMS", 1000));
        let (agent, programs) = Puppet::new("a", Duration::ZERO);
        let limits = Limits { helpers: |_, at| Some(1000_usize.saturating_sub(at)), ..Limits::default() };
        let host = Here::by(folder.path(), &[&agent], limits, Some(("nova".into(), vec!["mcp".into()])));
        let mut press = Sink::open(folder.path()).await;
        let quiet = ThingId::new();
        let kind = Kind::Thread { pick: Some(pick_of("a")) };
        press.does(Act::Make { id: quiet, workspace: space, kind, name: Some("quiet".into()) }).await;
        Self { host, programs, folder, space, press, quiet }
    }

    async fn session(&mut self, n: usize) -> (ThingId, Program, String) {
        let id = ThingId::new();
        let kind = Kind::Thread { pick: Some(pick_of("a")) };
        let name = Some(format!("Clerk {n}"));
        self.press.does(Act::Make { id, workspace: self.space, kind, name }).await;
        self.press.does(desk::say(id, "Go").1).await;
        let mut p = self.programs.next().await;
        let key = p.begin().await;
        (id, p, key)
    }

    /// The first shows all rows and up to four sessions, and so does each other one.
    async fn windows(&self, all: &[ThingId], count: usize, open: usize) -> Vec<Arc<Came>> {
        let mut windows = vec![];
        for _ in 0..count {
            let w = Sink::open(self.folder.path()).await;
            w.say(&Up::Watch { since: None });
            for thing in all.iter().take(open) {
                w.say(&Up::Open { thing: *thing, since: None, last: 100 });
            }
            windows.push(w.reads());
        }
        sleep(Duration::from_millis(700)).await;
        windows
    }

    /// Presses for so long: one that is kept on the disk, and one that opens a session.
    async fn presses(&mut self, seconds: usize) -> [Vec<f64>; 2] {
        let (mut acts, mut opens) = (vec![], vec![]);
        let end = Instant::now() + Duration::from_secs(seconds as u64);
        let mut n = 0;
        while Instant::now() < end {
            n += 1;
            let began = Instant::now();
            self.press.does(Act::Rename { id: self.quiet, name: format!("quiet {n}") }).await;
            acts.push(began.elapsed().as_secs_f64() * 1000.0);
            let began = Instant::now();
            self.press.say(&Up::Open { thing: self.quiet, since: None, last: 100 });
            self.press.until(b"{\"items\"").await;
            opens.push(began.elapsed().as_secs_f64() * 1000.0);
            self.press.say(&Up::Close { thing: self.quiet });
            sleep(Duration::from_millis(23)).await;
        }
        [acts, opens]
    }
}

fn at(all: &mut [f64], part: usize) -> f64 {
    all.sort_by(f64::total_cmp);
    if all.is_empty() { f64::NAN } else { all[((all.len() * part).div_ceil(100)).max(1) - 1] }
}

fn held(seconds: f64) {
    let all = hunt::report();
    let total: u64 = all.iter().map(|it| it.1.held).sum();
    println!("    core held {:.1}% of the time", total as f64 / seconds / 1e7);
    for (by, it) in all.iter().take(env("ROWS", 8)) {
        println!(
            "    {:>6.2}% {:>7} times, {:>7.1} us each, {:>7.1} ms most; waited {:>7.1} us each, {:>7.1} ms most  {}",
            it.held as f64 / seconds / 1e7,
            it.times,
            it.held as f64 / 1e3 / it.times as f64,
            it.most as f64 / 1e6,
            it.waited as f64 / 1e3 / it.times as f64,
            it.longest as f64 / 1e6,
            by.rsplit("crates/").next().unwrap()
        );
    }
}

fn call(target: String, state: CallState) -> Call {
    Call { tool: Tool::Run, target, result: "ok".into(), state, took: Some(12), ..Call::default() }
}

struct Counts {
    words: AtomicU64,
    calls: AtomicU64,
    turns: AtomicU64,
    late: Mutex<Vec<f64>>,
    ends: AtomicBool,
}

/// As agents speak: some letters every `gap`, a command now and then.
async fn speaks(p: Program, gap: Duration, counts: Arc<Counts>, n: usize) {
    let mut part = 0;
    let mut tick = tokio::time::interval(gap.max(Duration::from_micros(1)));
    sleep(gap * (n as u32 % 17) / 17).await;
    while !counts.ends.load(SeqCst) {
        part += 1;
        for _ in 0..env("PIECES", 60) {
            if !gap.is_zero() {
                tick.tick().await;
            }
            let began = Instant::now();
            p.words(&format!("w{part}"), "some more words ").await;
            counts.words.fetch_add(1, SeqCst);
            if n == 0 {
                counts.late.lock().unwrap().push(began.elapsed().as_secs_f64() * 1000.0);
            }
        }
        for state in [CallState::Running, CallState::Done] {
            let call = call(format!("cargo test part{part}"), state);
            p.tell(Event::Call { part: format!("c{part}"), call }).await;
            sleep(gap).await;
        }
        counts.calls.fetch_add(1, SeqCst);
    }
}

fn counts() -> Arc<Counts> {
    Arc::new(Counts {
        words: Default::default(),
        calls: Default::default(),
        turns: Default::default(),
        late: Default::default(),
        ends: Default::default(),
    })
}

/// N sessions speak for some seconds.
async fn steady(n: usize, windows: usize) {
    let mut house = House::new().await;
    let (mut all, mut programs) = (vec![], vec![]);
    for n in 0..n {
        let (id, p, _) = house.session(n).await;
        all.push(id);
        programs.push(p);
    }
    let seen = house.windows(&all, windows, env("OPEN", 4)).await;
    let counts = counts();
    let gap = Duration::from_micros(env("GAP", 50_000) as u64);
    for (n, p) in programs.into_iter().enumerate() {
        tokio::spawn(speaks(p, gap, counts.clone(), n));
    }
    sleep(Duration::from_millis(1500)).await;
    let bytes = || seen.first().map_or((0, 0), |it| (it.frames.load(SeqCst), it.bytes.load(SeqCst)));
    let now = || (Instant::now(), cpu(), counts.words.load(SeqCst), counts.calls.load(SeqCst), bytes(), syncs());
    drop(hunt::report());
    let a = now();
    let [mut acts, mut opens] = house.presses(env("SECONDS", 5)).await;
    let b = now();
    let seconds = (b.0 - a.0).as_secs_f64();
    println!(
        "steady n={n} windows={windows} threads={} | cpu {:.1}% | words {:.0}/s calls {:.0}/s | cpu per word {:.1} us | press {:.2} / {:.2} ms, open {:.2} / {:.2} ms (half / 95, {} times) | one window {:.0} frames/s {:.0} KB/s | syncs {:.0}/s",
        env("THREADS", 100),
        (b.1 - a.1) / seconds / 10.0,
        (b.2 - a.2) as f64 / seconds,
        (b.3 - a.3) as f64 / seconds,
        (b.1 - a.1) * 1000.0 / (b.2 - a.2) as f64,
        at(&mut acts, 50),
        at(&mut acts, 95),
        at(&mut opens, 50),
        at(&mut opens, 95),
        acts.len(),
        (b.4.0 - a.4.0) as f64 / seconds,
        (b.4.1 - a.4.1) as f64 / seconds / 1000.0,
        (b.5 - a.5) as f64 / seconds
    );
    held(seconds);
    counts.ends.store(true, SeqCst);
    drop(house.host);
}

/// N sessions that get the next message as soon as a turn is over. With `PAUSE` ms of work in each.
async fn churn(n: usize, windows: usize) {
    let mut house = House::new().await;
    let (mut all, mut programs) = (vec![], vec![]);
    for n in 0..n {
        let (id, p, key) = house.session(n).await;
        all.push(id);
        programs.push((id, p, key));
    }
    house.windows(&all, windows, env("OPEN", 4)).await;
    let counts = counts();
    let says = Sink::open(house.folder.path()).await;
    let line = says.line.clone();
    says.reads();
    let pause = Duration::from_millis(env("PAUSE", 0) as u64);
    for (id, mut p, mut key) in programs {
        let (counts, line) = (counts.clone(), line.clone());
        tokio::spawn(async move {
            loop {
                p.words("w", "It is done.").await;
                sleep(pause).await;
                p.end(key, Why::Done).await;
                counts.turns.fetch_add(1, SeqCst);
                line.send(Out::words(&Up::Do(Do { id: ActId::new(), act: desk::say(id, "Next").1 })).unwrap());
                let began = Instant::now();
                key = loop {
                    match p.hear().await {
                        Tell::Say { key, .. } => break key,
                        _ => {}
                    }
                };
                counts.late.lock().unwrap().push(began.elapsed().as_secs_f64() * 1000.0);
                p.tell(Event::Began(Some(key.clone()))).await;
            }
        });
    }
    sleep(Duration::from_millis(1000)).await;
    counts.late.lock().unwrap().clear();
    drop(hunt::report());
    let a = (Instant::now(), cpu(), counts.turns.load(SeqCst), syncs());
    let [mut acts, mut opens] = house.presses(env("SECONDS", 5)).await;
    let b = (Instant::now(), cpu(), counts.turns.load(SeqCst), syncs());
    let seconds = (b.0 - a.0).as_secs_f64();
    let mut late = std::mem::take(&mut *counts.late.lock().unwrap());
    println!(
        "churn n={n} windows={windows} threads={} pause={pause:?} | {:.0} turns/s | {:.2} ms cpu a turn, {:.1} syncs a turn | cpu {:.0}% | send to agent {:.1} / {:.1} ms | press {:.2} / {:.2} ms, open {:.2} / {:.2} ms (half / 95, {} times)",
        env("THREADS", 100),
        (b.2 - a.2) as f64 / seconds,
        (b.1 - a.1) / (b.2 - a.2) as f64,
        (b.3 - a.3) as f64 / (b.2 - a.2) as f64,
        (b.1 - a.1) / seconds / 10.0,
        at(&mut late, 50),
        at(&mut late, 95),
        at(&mut acts, 50),
        at(&mut acts, 95),
        at(&mut opens, 50),
        at(&mut opens, 95),
        acts.len(),
    );
    held(seconds);
    drop(house.host);
}

/// One session starts N helpers one after the other; they all end; and it hears of them. `ROOM` of them work at once.
async fn helpers(n: usize, windows: usize) {
    let mut house = House::new().await;
    let (boss, p, key) = house.session(0).await;
    house.windows(&[boss], windows, 1).await;
    let mut uses = async |sink: &mut Sink, name: String| {
        let want = Want::Start {
            words: format!("Do {name}."),
            name: Some(name),
            agent: Some("a".into()),
            model: None,
            effort: None,
            project: None,
            alone: false,
            copy: false,
            part: None,
        };
        let began = Instant::now();
        sink.say(&Up::Get { id: 7, get: Get::Use(Use { proof: p.proof.clone(), id: uuid::Uuid::now_v7(), want }) });
        let got = sink.until(b"{\"got\"").await;
        assert!(got.windows(7).any(|it| it == b"Started"), "{}", String::from_utf8_lossy(&got));
        began.elapsed().as_secs_f64() * 1000.0
    };
    drop(hunt::report());
    let (began, a) = (Instant::now(), (cpu(), syncs()));
    let mut all = vec![];
    for at in 0..n {
        all.push(uses(&mut house.press, format!("part {at}")).await);
    }
    let mut works = vec![];
    for _ in 0..n {
        let mut p = house.programs.next().await;
        let key = p.begin().await;
        works.push((p, key));
    }
    let seconds = began.elapsed().as_secs_f64();
    let (mut first, mut last) = (all[..n.div_ceil(5)].to_vec(), all[n - n.div_ceil(5)..].to_vec());
    println!(
        "helpers n={n} windows={windows} | start call {:.2} ms for the first fifth, {:.2} ms for the last | all at work after {seconds:.2} s, {:.2} ms cpu each, {:.1} syncs each",
        at(&mut first, 50),
        at(&mut last, 50),
        (cpu() - a.0) / n as f64,
        (syncs() - a.1) as f64 / n as f64,
    );
    held(seconds);
    let (began, a) = (Instant::now(), (cpu(), syncs()));
    for (p, key) in &works {
        p.words("w", "There were 214.").await;
        p.end(key.clone(), Why::Done).await;
    }
    let press = {
        let mut all = vec![];
        for n in 0..5 {
            let began = Instant::now();
            house.press.does(Act::Rename { id: house.quiet, name: format!("quiet {n}") }).await;
            all.push(began.elapsed().as_secs_f64() * 1000.0);
        }
        at(&mut all, 100)
    };
    for (p, _) in &mut works {
        p.gone().await;
    }
    let mut p = p;
    p.end(key, Why::Done).await;
    _ = p.hear().await;
    let seconds = began.elapsed().as_secs_f64();
    println!(
        "  all ended and brought after {seconds:.2} s, {:.2} ms cpu each, {:.1} syncs each, the longest press {press:.1} ms",
        (cpu() - a.0) / n as f64,
        (syncs() - a.1) as f64 / n as f64,
    );
    held(seconds);
    drop(house.host);
}

/// N helpers where only two work at once: all others stand in line.
async fn line(n: usize, windows: usize) {
    LINE.store(true, SeqCst);
    let folder = tempfile::tempdir_in(std::env::var("NOVA_ROOM").unwrap_or("/tmp".into())).unwrap();
    let space = WorkspaceId::new();
    fill(folder.path(), space, 100, 1000);
    let (agent, programs) = Puppet::new("a", Duration::ZERO);
    let limits = Limits { helpers: |_, at| Some(6_usize.saturating_sub(at)), ..Limits::default() };
    let host = Here::by(folder.path(), &[&agent], limits, Some(("nova".into(), vec!["mcp".into()])));
    let mut press = Sink::open(folder.path()).await;
    let quiet = ThingId::new();
    let kind = Kind::Thread { pick: Some(pick_of("a")) };
    press.does(Act::Make { id: quiet, workspace: space, kind, name: Some("quiet".into()) }).await;
    let mut house = House { host, programs, folder, space, press, quiet };
    let (boss, p, _) = house.session(0).await;
    let seen = house.windows(&[boss], windows, 1).await;
    drop(hunt::report());
    let (began, a) = (Instant::now(), cpu());
    let mut all = vec![];
    for at in 0..n {
        let want = Want::Start {
            words: format!("Do part {at}."),
            name: Some(format!("part {at}")),
            agent: Some("a".into()),
            model: None,
            effort: None,
            project: None,
            alone: false,
            copy: false,
            part: None,
        };
        let t = Instant::now();
        house.press.say(&Up::Get {
            id: 7,
            get: Get::Use(Use { proof: p.proof.clone(), id: uuid::Uuid::now_v7(), want }),
        });
        house.press.until(b"{\"got\"").await;
        all.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    sleep(Duration::from_millis(300)).await;
    let seconds = began.elapsed().as_secs_f64();
    let (mut first, mut last) = (all[..n.div_ceil(5)].to_vec(), all[n - n.div_ceil(5)..].to_vec());
    println!(
        "line n={n} | start call {:.2} ms first fifth, {:.2} ms last | {seconds:.2} s, {:.2} ms cpu each | {} KB to a window",
        at(&mut first, 50),
        at(&mut last, 50),
        (cpu() - a) / n as f64,
        seen.first().map_or(0, |it| it.bytes.load(SeqCst) / 1000)
    );
    held(seconds);
    let (began, a) = (Instant::now(), cpu());
    let mut ends = vec![];
    for _ in 0..n {
        let mut p = house.programs.next().await;
        let t = Instant::now();
        p.answer("There were 214.").await;
        p.gone().await;
        ends.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    let seconds = began.elapsed().as_secs_f64();
    let (mut first, mut last) = (ends[..n.div_ceil(5)].to_vec(), ends[n - n.div_ceil(5)..].to_vec());
    println!(
        "  all done after {seconds:.2} s, {:.2} ms cpu each, one after another; {:.2} ms each first fifth, {:.2} last",
        (cpu() - a) / n as f64,
        at(&mut first, 50),
        at(&mut last, 50),
    );
    held(seconds);
    drop(house.host);
}
static LINE: AtomicBool = AtomicBool::new(false);

/// N sessions have asked the person something and wait in the call, while `WORK` others speak.
async fn asks(n: usize, windows: usize) {
    let mut house = House::new().await;
    let (mut all, mut programs, mut waits) = (vec![], vec![], vec![]);
    let works = env("WORK", 10);
    for at in 0..n + works {
        let (id, p, key) = house.session(at).await;
        if at < works {
            all.push(id);
            programs.push(p);
        } else {
            let want = Want::Ask { question: "Red or blue?".into(), why: String::new(), answers: vec![] };
            house.press.say(&Up::Get {
                id: at as u64,
                get: Get::Use(Use { proof: p.proof.clone(), id: uuid::Uuid::now_v7(), want }),
            });
            waits.push((p, key));
        }
    }
    house.windows(&all, windows, 4).await;
    let counts = counts();
    let gap = Duration::from_micros(env("GAP", 50_000) as u64);
    for (n, p) in programs.into_iter().enumerate() {
        tokio::spawn(speaks(p, gap, counts.clone(), n));
    }
    sleep(Duration::from_millis(1500)).await;
    drop(hunt::report());
    let a = (Instant::now(), cpu(), counts.words.load(SeqCst));
    let [mut acts, mut opens] = house.presses(env("SECONDS", 5)).await;
    let b = (Instant::now(), cpu(), counts.words.load(SeqCst));
    let seconds = (b.0 - a.0).as_secs_f64();
    println!(
        "asks n={n} beside {works} | cpu {:.1}% | words {:.0}/s | press {:.2} / {:.2} ms, open {:.2} / {:.2} ms",
        (b.1 - a.1) / seconds / 10.0,
        (b.2 - a.2) as f64 / seconds,
        at(&mut acts, 50),
        at(&mut acts, 95),
        at(&mut opens, 50),
        at(&mut opens, 95),
    );
    held(seconds);
    drop(house.host);
}

/// Ten sessions speak, and the agent of one uses Nova's tools on an account of `THREADS` sessions.
async fn names(n: usize, windows: usize) {
    let mut house = House::new().await;
    let (mut all, mut programs) = (vec![], vec![]);
    for n in 0..n {
        let (id, p, _) = house.session(n).await;
        all.push(id);
        programs.push(p);
    }
    let (_, p, _) = house.session(n).await;
    house.windows(&all, windows, 4).await;
    let quiet = tools::short(house.quiet.0);
    let say = |to: &str| Want::Say {
        to: to.into(),
        words: String::new(),
        when: Default::default(),
        wait: false,
        wake: false,
        take: false,
    };
    let read = |what: &str| Want::Read { what: what.into(), from: Default::default() };
    drop(hunt::report());
    for (what, want) in [
        ("read a session by its short id", read(&quiet)),
        ("read a session by its name", read("quiet")),
        ("read what is not there", read("nowhere at all")),
        ("find without words", Want::Find { words: String::new() }),
        ("find, one word", Want::Find { words: "Tuesday".into() }),
        ("say nothing, by a name", say("quiet")),
    ] {
        let mut took = vec![];
        for _ in 0..env("SAMPLES", 9) {
            let want = want.clone();
            let began = Instant::now();
            let id = uuid::Uuid::now_v7();
            house.press.say(&Up::Get { id: 7, get: Get::Use(Use { proof: p.proof.clone(), id, want }) });
            house.press.until(b"{\"got\"").await;
            took.push(began.elapsed().as_secs_f64() * 1000.0);
        }
        let most = hunt::report().into_iter().max_by_key(|it| it.1.held).unwrap();
        println!(
            "names threads={} | {what}: {:.2} ms, {:.2} most | core held by {} {:.2} ms each, {} times",
            env("THREADS", 100),
            at(&mut took, 50),
            at(&mut took, 100),
            most.0,
            most.1.held as f64 / 1e6 / most.1.times as f64,
            most.1.times,
        );
    }
    drop(house.host);
}

/// `NOVA_CROWD`: steady, churn, helpers, line or asks, each with `:n:windows`, some of them with a comma between.
#[test]
#[ignore = "only to measure"]
fn crowd() {
    hunt::ON.store(env("HELD", 1) == 1, SeqCst);
    let threads =
        tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("client").enable_all().build();
    let threads = threads.unwrap();
    for what in std::env::var("NOVA_CROWD").unwrap_or("steady:10:1".into()).split(',') {
        let parts: Vec<&str> = what.split(':').collect();
        let (n, windows) = (parts[1].parse().unwrap(), parts[2].parse().unwrap());
        threads.block_on(async {
            match parts[0] {
                "steady" => steady(n, windows).await,
                "churn" => churn(n, windows).await,
                "helpers" => helpers(n, windows).await,
                "burst" => burst(n, windows).await,
                "names" => names(n, windows).await,
                "line" => line(n, windows).await,
                "asks" => asks(n, windows).await,
                other => panic!("{other}"),
            }
        });
    }
}
