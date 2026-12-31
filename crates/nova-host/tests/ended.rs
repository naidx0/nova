//! What an engine that ended leaves behind. It is ended hard in the middle of the work of its agents, each with something
//! behind it, and another one begins on the same folder: no program lives on, no talk runs twice, no wait is forgotten.
#![allow(clippy::unwrap_used)]

use crate::desk::{puppet::pick_of, *};
use nova_agents::{Acp, Agent, Claude, Codex, Omp, runs};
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
    /// When each program was first seen, so that its number is never taken for another's.
    born: HashMap<u32, i64>,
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
        Self { home, engine, born: HashMap::new() }
    }

    fn folder(&self) -> PathBuf {
        self.home.path().join("nova")
    }

    /// What is there now, by what it is and whose.
    fn programs(&mut self) -> Vec<(u32, String, String)> {
        let all = std::fs::read_to_string(self.home.path().join("programs")).unwrap();
        let one = |line: &str| {
            let mut words = line.split(' ');
            let [id, what, whose] = [(); 3].map(|()| words.next().unwrap_or_default().to_owned());
            (id.parse().unwrap(), what, whose)
        };
        let mut all: Vec<(u32, String, String)> = all.lines().map(one).collect();
        all.retain(|(id, ..)| {
            let Some(now) = runs::born(*id) else { return false };
            *self.born.entry(*id).or_insert(now) == now && !is_over(*id)
        });
        all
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
    // The person goes on in each of them, as soon as the next engine is there.
    let mut w = Window::open(&work.folder());
    for (_, thing) in &talks {
        w.look_at(*thing).await;
        w.say(*thing, "hello").await;
    }
    let mut left = None;
    while killed.elapsed() < Duration::from_secs(3)
        || talks.iter().any(|it| w.words(it.1).last() != Some(&"Hello there"))
    {
        assert!(killed.elapsed() < LONG_ENOUGH, "somebody never answered");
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
    let helper = "help Kim asks | Count the tea | Count it\nhelp Kim say Counting\nhelp Kim behind";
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
    let heard = |w: &Window, thing| -> Vec<String> {
        let said = |it: &Item| match &it.body {
            Body::Said(it) if it.by != Who::Me => Some(it.text.clone()),
            _ => None,
        };
        w.all(thing).filter_map(said).collect()
    };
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
            assert_eq!(heard[0].contains("ended with it"), *what != "Hosting", "{what}: {heard:?}");
            let notes = w.notes(*thing);
            assert!(!notes.iter().any(|it| it.contains("Exit status") || it.contains("Say something")), "{notes:?}");
        }
    }
}
