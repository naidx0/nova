//! What an engine that ended leaves behind. It is ended hard in the middle of the work of its agents, each with something
//! behind it, and another one begins on the same folder: no program lives on, no talk runs twice, no wait is forgotten.
#![allow(clippy::unwrap_used)]

use crate::desk::{puppet::*, *};
use nova_agents::{Acp, Agent, Claude, Codex, Event, Omp, Tell, runs};
use nova_host::{Limits, Options};
use nova_model::*;
use serde_json::json;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::Arc,
    time::{Duration, Instant},
};

/// Whose engine the program of these tests is to be.
const OF: &str = "NOVA_TEST_ENGINE_OF";

const SEVEN: [(&str, &str); 7] = [
    ("claude", "claude"),
    ("codex", "codex"),
    ("antigravity", "antigravity"),
    ("grok", "grok"),
    ("omp", "omp"),
    ("devin", "devin"),
    ("opencode", "antigravity"),
];

/// Its pretend program, by its own name.
fn program(home: &Path, name: &str) -> PathBuf {
    home.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

fn agent(home: &Path, name: &str) -> Arc<dyn Agent> {
    let program = program(home, name);
    match name {
        "claude" => Arc::new(Claude::new(program)),
        "codex" => Arc::new(Codex { program, home: None }),
        "omp" => Arc::new(Omp { program }),
        _ => Arc::new(Acp { program, ..Acp::known().into_iter().find(|it| it.name == name).unwrap() }),
    }
}

/// No test: the engine of the one below, in a program of its own so that it can be ended as any program can. It has the real
/// drivers and the pretend programs of all seven.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "it is started by the test below"]
async fn the_engine_itself() {
    let Some(home) = std::env::var_os(OF).map(PathBuf::from) else { return };
    nova_agents::process::lives_in(home.join("nobody"));
    let folder = home.join("nova");
    let tools = Some((env!("CARGO_BIN_EXE_nova-host").into(), vec!["mcp".into(), folder.display().to_string()]));
    let options = Options {
        folder,
        name: "Here".into(),
        agents: SEVEN.iter().map(|it| agent(&home, it.0)).collect(),
        limits: Limits::default(),
        tools,
        outside: vec![],
        keys: None,
    };
    nova_host::run(options).await.unwrap();
}

/// Such an engine, and all that its agents start.
struct Work {
    home: tempfile::TempDir,
    engine: Child,
}

fn engine(home: &Path) -> Child {
    let mut it = Command::new(std::env::current_exe().unwrap());
    it.args(["--exact", "ended::the_engine_itself", "--ignored", "--nocapture"]).env(OF, home);
    it.stdout(std::process::Stdio::null()).spawn().unwrap()
}

impl Work {
    fn begins() -> Self {
        let home = tempfile::tempdir().unwrap();
        for (name, of) in SEVEN {
            let file = format!("fake-{of}{}", std::env::consts::EXE_SUFFIX);
            let file = Path::new(env!("CARGO_BIN_EXE_nova-host")).with_file_name(file);
            assert!(file.exists(), "first: cargo build -p nova-agents --bins ({})", file.display());
            std::fs::copy(&file, program(home.path(), name)).unwrap();
        }
        std::fs::write(home.path().join("programs"), "").unwrap();
        let engine = engine(home.path());
        Self { home, engine }
    }

    fn folder(&self) -> PathBuf {
        self.home.path().join("nova")
    }

    /// What is there now, by what it is and whose.
    fn programs(&mut self) -> Vec<(u32, String, String)> {
        let all = std::fs::read_to_string(self.home.path().join("programs")).unwrap();
        let one = |line: &str| {
            let mut words = line.split(' ');
            let [id, what, whose, born] = [(); 4].map(|()| words.next().unwrap_or_default().to_owned());
            (id.parse::<u32>().unwrap(), what, whose, born.parse().unwrap())
        };
        // Windows gives a number to the next one soon after.
        let there = |id, born| runs::born(id) == Some(born) && !is_over(id);
        let all = all.lines().map(one).filter(|it| there(it.0, it.3));
        all.map(|(id, what, whose, _)| (id, what, whose)).collect()
    }

    /// Those of the talks alone.
    fn of(&mut self, whose: ThingId) -> Vec<String> {
        let whose = whose.to_string();
        self.programs().into_iter().filter(|it| it.2 == whose).map(|it| it.1).collect()
    }

    fn kill(&mut self) {
        self.programs();
        self.engine.kill().unwrap();
        self.engine.wait().unwrap();
    }
}

/// Its end is known, and only nobody has asked for it yet: in a container without a first program that does that.
fn is_over(id: u32) -> bool {
    let state = std::fs::read_to_string(format!("/proc/{id}/stat")).unwrap_or_default();
    state.rsplit(')').next().is_some_and(|it| it.trim_start().starts_with('Z'))
}

/// Also when it failed nothing of it stays.
impl Drop for Work {
    fn drop(&mut self) {
        _ = self.engine.kill();
        _ = self.engine.wait();
        for (id, ..) in self.programs() {
            #[cfg(unix)]
            let mut ends = Command::new("/bin/kill");
            #[cfg(unix)]
            ends.arg("-9");
            #[cfg(windows)]
            let mut ends = Command::new("taskkill");
            #[cfg(windows)]
            ends.args(["/F", "/PID"]);
            _ = ends.arg(id.to_string()).output();
        }
    }
}

/// What was said there by nobody who sits at the window.
fn heard(w: &Window, thing: ThingId) -> Vec<String> {
    let said = |it: &Item| match &it.body {
        Body::Said(it) if it.by != Who::Me => Some(it.text.clone()),
        _ => None,
    };
    w.all(thing).filter_map(said).collect()
}

/// Seen on 30 December: the programs of nine agents lived on without anybody hearing them, and the next engine started the same
/// talks beside them, two of one kind on one folder.
#[tokio::test]
async fn the_programs_of_its_agents_end_with_an_engine_that_is_killed_and_no_talk_runs_twice() {
    let mut work = Work::begins();
    let mut w = Window::open(&work.folder());
    let mut talks = vec![];
    for (name, _) in SEVEN {
        let file = program(work.home.path(), name).display().to_string();
        w.ok(Act::Program { agent: name.into(), file: Some(file) }).await;
        let thing = w.thread_with(pick_of(name)).await;
        w.say(thing, "is deep in it").await;
        talks.push((name, thing));
    }
    // Its program, a command in front of its turn that has started another one, and one behind.
    let until = Instant::now() + LONG_ENOUGH;
    for (name, thing) in &talks {
        while work.of(*thing).len() < 4 {
            assert!(Instant::now() < until, "{name}: {:?}", work.of(*thing));
            w.wait(20).await;
        }
    }
    work.kill();
    let killed = Instant::now();
    work.engine = engine(work.home.path());
    let mut most: HashMap<&str, usize> = HashMap::new();
    // Nobody presses or writes anything: each goes on by itself.
    let mut w = Window::open(&work.folder());
    for (_, thing) in &talks {
        w.look_at(*thing).await;
    }
    let mut left = None;
    while killed.elapsed() < Duration::from_secs(3) || talks.iter().any(|it| w.ends(it.1).len() < 2 || w.busy(it.1)) {
        assert!(
            killed.elapsed() < LONG_ENOUGH,
            "somebody never answered: {:#?}",
            talks.iter().map(|it| (it.0, w.words(it.1), w.ends(it.1), w.busy(it.1))).collect::<Vec<_>>()
        );
        for (name, thing) in &talks {
            let its = work.of(*thing).iter().filter(|it| *it == name).count();
            let most = most.entry(name).or_default();
            *most = its.max(*most);
        }
        if killed.elapsed() > Duration::from_secs(2) && left.is_none() {
            let old: Vec<_> = work.programs().into_iter().filter(|it| it.1 != "-").collect();
            left = Some(old.iter().filter(|it| ["stays", "parent", "child"].contains(&&*it.1)).count());
        }
        w.wait(20).await;
    }
    let twice: Vec<_> = talks.iter().filter(|it| most[it.0] > 1).map(|it| it.0).collect();
    println!(
        "programs left over: {} agents, {} commands; talks that ran twice: {}",
        twice.len(),
        left.unwrap(),
        twice.len()
    );
    assert_eq!((left, twice), (Some(0), vec![]));
    for (name, thing) in &talks {
        assert_eq!(w.ends(*thing), [Why::CutOff, Why::Done], "{name}");
        let heard: Vec<_> = heard(&w, *thing);
        assert!(heard.len() == 1 && heard[0].starts_with("Nova ended in the middle of this"), "{name}: {heard:?}");
        assert!(heard[0].contains("This had no answer yet:"), "{name}: {heard:?}");
    }
}

/// After a night without power nobody finds an agent at work. What it waited for is said in its talk, and it hears that with
/// the next message, once.
#[tokio::test]
async fn after_an_hour_a_session_hears_with_the_next_message_what_it_waited_for() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    w.say(thing, "check").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    let call = Call { tool: Tool::Run, target: "cargo test".into(), behind: true, ..Call::default() };
    p.tell(Event::Call { part: "job".into(), call }).await;
    p.tell(Event::Left(1, vec!["cargo test".into()])).await;
    p.end(key, Why::Done).await;
    w.until("its end", |w| w.ends(thing).len() == 1).await;
    drop((w, host));
    let then = std::time::SystemTime::now() - Duration::from_secs(61 * 60);
    let alive = std::fs::File::options().write(true).open(folder.path().join("alive")).unwrap();
    alive.set_modified(then).unwrap();
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    w.look_at(thing).await;
    w.until("the line", |w| w.notes(thing) == ["Ended with Nova: cargo test"]).await;
    w.wait(300).await;
    assert!(programs.none() && !w.busy(thing), "it goes on after an hour");
    w.say(thing, "well?").await;
    let mut p = programs.next().await;
    let Tell::Say { text, .. } = p.hear().await else { panic!("not a message") };
    assert!(text.contains("well?") && text.matches("Nova ended, and").count() == 1, "{text}");
    assert!(text.contains("cargo test"), "{text}");
}

/// What an agent let go of on purpose is no part of it: it lives on, and the next engine finds it again. The agent itself ends
/// with the engine also when it rests, and nothing of what Nova put beside it stays or stands in a list.
#[cfg(unix)]
#[tokio::test]
async fn what_let_go_of_its_agent_lives_on_and_is_found_again() {
    let mut work = Work::begins();
    let mut w = Window::open(&work.folder());
    let mut talks = vec![];
    for (name, _) in SEVEN {
        let file = program(work.home.path(), name).display().to_string();
        w.ok(Act::Program { agent: name.into(), file: Some(file) }).await;
        let thing = w.thread_with(pick_of(name)).await;
        w.say(thing, "lets one go").await;
        talks.push((name, thing));
    }
    let running =
        |w: &Window, thing| w.jobs.iter().filter(|it| it.thing == thing && it.state == JobState::Runs).count();
    for (name, thing) in &talks {
        w.until(name, |w| w.ends(*thing).len() == 1 && running(w, *thing) == 1).await;
        assert_eq!(work.of(*thing), [*name, "stays"], "{name}");
    }
    assert!(!format!("{:?}", w.jobs).contains("watch"), "{:#?}", w.jobs);
    // Other tests have watches of their own.
    let watches = || runs::left().into_iter().filter(|it| talks.iter().any(|talk| talk.1.0 == *it)).count();
    assert_eq!(watches(), SEVEN.len());
    // What they hold, for a person who asks: a `Look:` keeps it.
    if let Some(to) = std::env::var_os("NOVA_PICTURES") {
        let holds = "ps -A -o pid=,rss=,args= | grep '[n]ova-watch' | while read -r id rss _; do echo \"$id rss $rss KB\"; \
                     grep -E '^(Pss|Private_.*):' /proc/$id/smaps_rollup || footprint $id | grep -i footprint; done";
        let said = std::process::Command::new("/bin/sh").args(["-c", holds]).output().unwrap().stdout;
        std::fs::create_dir_all(&to).unwrap();
        std::fs::write(Path::new(&to).join("watches.txt"), said).unwrap();
    }
    work.kill();
    let until = Instant::now() + Duration::from_secs(3);
    while talks.iter().any(|it| work.of(it.1) != ["stays"]) {
        assert!(Instant::now() < until, "{:?}", work.programs());
        w.wait(10).await;
    }
    assert_eq!(watches(), 0, "a watch stays though nothing is left to it");
    work.engine = engine(work.home.path());
    let mut w = Window::open(&work.folder());
    for (name, thing) in &talks {
        w.look_at(*thing).await;
        w.until(name, |w| running(w, *thing) == 1).await;
    }
    w.wait(1_000).await;
    for (name, thing) in &talks {
        assert_eq!((heard(&w, *thing), w.notes(*thing)), (vec![], vec![]), "{name}: it did not end");
        assert_eq!(work.of(*thing), ["stays"], "{name}");
    }
}

/// Also when a test failed nothing of it stays: the machine waits for it.
#[cfg(windows)]
struct Ends(Vec<u32>, [ThingId; 2]);

#[cfg(windows)]
impl Drop for Ends {
    fn drop(&mut self) {
        runs::all().iter().filter(|it| self.1.contains(&ThingId(it.session))).for_each(|it| _ = runs::stop(it));
        for id in &self.0 {
            _ = Command::new("taskkill").args(["/F", "/PID", &id.to_string()]).output();
        }
    }
}

/// Windows puts a program of its Store into a job of its own, so that one does not end with the engine. An engine that leaves
/// ends it, and after one that was killed the next one does before anything goes on. Nothing of anybody else ends with it.
#[cfg(windows)]
#[tokio::test]
async fn what_an_agent_ran_from_the_store_of_windows_ends_with_the_engine_or_when_the_next_one_begins() {
    let mut work = Work::begins();
    let mut w = Window::open(&work.folder());
    let file = program(work.home.path(), "claude").display().to_string();
    w.ok(Act::Program { agent: "claude".into(), file: Some(file.clone()) }).await;
    let talks = [w.thread_with(pick_of("claude")).await, w.thread_with(pick_of("claude")).await];
    // One of an engine beside this one, and one that nobody marked.
    let another = |mark: Option<uuid::Uuid>, how: &str| {
        let mut it = Command::new(&file);
        it.args(["store", how]).env_remove(runs::SESSION).envs(mark.map(|it| (runs::SESSION, it.to_string())));
        let mut it = it.stdout(std::process::Stdio::piped()).spawn().unwrap();
        // Not to the end: the one of the Store has that end of the pipe too.
        let mut id = String::new();
        let mut said = std::io::BufReader::new(it.stdout.take().unwrap());
        std::io::BufRead::read_line(&mut said, &mut id).unwrap();
        it.wait().unwrap();
        id.trim().parse::<u32>().unwrap()
    };
    // What the agent opened for the person in a window. That of the Store itself stands in the tests of `nova-agents`.
    let window = another(Some(talks[1].0), "window");
    let others = [another(Some(uuid::Uuid::now_v7()), "goes"), another(None, "goes"), window];
    let lives = |id: u32| runs::born(id).is_some();
    let (mut all, mut wrong) = (Ends(others.to_vec(), talks), vec![]);
    for (thing, leaves) in talks.into_iter().zip([true, false]) {
        w.look_at(thing).await;
        w.say(thing, "runs one of the store").await;
        w.until("it runs one", |w| w.ends(thing).len() == 1).await;
        let said = w.words(thing).concat();
        let id: u32 = said.trim().parse().unwrap_or_else(|_| panic!("{said:?}, {:?}", w.ends(thing)));
        all.0.push(id);
        let began = lives(id);
        if leaves {
            // At rest it goes at once for another version, and any other program will do for that.
            let mut asks = crate::leave::Asks::of(&work.folder(), Path::new(&file)).await;
            asks.until(Stays::Leaves).await;
            work.engine.wait().unwrap();
        } else {
            // The next engine ends what this one has written down, and nothing that only looks like it.
            let left = work.folder().join("left.json");
            let end = Instant::now() + Duration::from_secs(20);
            while !std::fs::read_to_string(&left).is_ok_and(|it| it.contains(&id.to_string())) {
                assert!(Instant::now() < end, "{:?} and not {id}", std::fs::read_to_string(&left));
                w.wait(20).await;
            }
            work.kill();
        }
        let between = lives(id);
        work.engine = engine(work.home.path());
        w = Window::open(&work.folder());
        w.look_at(thing).await;
        let end = Instant::now() + Duration::from_secs(5);
        while lives(id) && Instant::now() < end {
            w.wait(20).await;
        }
        let after = [lives(id), lives(others[0]), lives(others[1]), lives(window)];
        // Killed it can end nothing, and that is why the next one looks.
        if (began, between, after) != (true, !leaves, [false, true, true, true]) {
            wrong.push((leaves, began, between, after));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// What an agent waits for behind its turn: a command, one of its own helpers, a command in a terminal that is to wake it, both
/// of the first two, and another session. Seen on 30 December: it was forgotten, and each rested until the person wrote.
#[tokio::test]
async fn each_session_hears_once_what_became_of_what_it_waited_for_when_the_engine_is_killed() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let long = if cfg!(windows) { "$ set /p line=" } else { "$ read line" };
    let open = format!("tool open {}", json!({"what": long, "wake": true}));
    let helper = "help Kim asks helper | Count the tea | Count it\nhelp Kim say Counting\nhelp Kim behind";
    let start = json!({"words": "hold", "name": "Hosting"});
    let scripts = [
        ("cargo test", "behind cargo test => running\nsay It runs".to_owned()),
        ("Count the tea", format!("{helper}\nsay It is out")),
        (&long[2..], format!("{open}\nsay It is open")),
        ("cargo build, Count the tea", format!("behind cargo build => running\n{helper}\nsay They run")),
        ("Hosting", format!("tool start {start}\nsay It has begun")),
    ];
    let mut all = vec![];
    for (what, script) in scripts {
        let thing = w.thread().await;
        w.say(thing, &script).await;
        w.until("the end of its turn", |w| w.ends(thing).len() == 1).await;
        all.push((what, thing));
    }
    // The session that another one waits for works on in the next engine, until this lets it.
    std::fs::write(at.join("go"), "").unwrap();
    // Killed once more it says nothing twice.
    for _ in 0..2 {
        host.kill_and_start();
        w = Window::open(at);
        let (until, mut lost) = (Instant::now() + LONG_ENOUGH / 2, vec![""]);
        for (_, thing) in &all {
            w.look_at(*thing).await;
        }
        while !lost.is_empty() && Instant::now() < until {
            w.wait(50).await;
            lost = all.iter().filter(|it| w.ends(it.1).len() < 2 || w.busy(it.1)).map(|it| it.0).collect();
        }
        println!("waits that were lost: {} of {}: {lost:?}", lost.len(), all.len());
        assert_eq!(lost, Vec::<&str>::new());
        for (what, thing) in &all {
            let heard = heard(&w, *thing);
            assert_eq!(heard.len(), 1, "{what}: {heard:?}");
            assert!(heard[0].contains(what), "{what}: {heard:?}");
            assert_eq!(
                heard[0].starts_with("Nova ended, and what you waited for ended with it.\n"),
                *what != "Hosting",
                "{what}: {heard:?}"
            );
            let notes = w.notes(*thing);
            assert!(!notes.iter().any(|it| it.contains("Exit status") || it.contains("Say something")), "{notes:?}");
        }
    }
}
