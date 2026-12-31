//! How long it takes from "Send now" until the agent has it, while a command of a minute runs: for each of the seven, through
//! its real driver and its pretend program.
#![allow(clippy::unwrap_used)]

use crate::desk::{puppet::pick_of, *};
use nova_agents::{Acp, Agent, Claude, Codex, Omp};
use nova_host::{Limits, Options, Within};
use nova_model::*;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

/// OpenCode speaks as the one of Antigravity does, and its driver does not count on being heard within a turn.
pub const SEVEN: [(&str, &str); 7] = [
    ("claude", "claude"),
    ("codex", "codex"),
    ("antigravity", "antigravity"),
    ("grok", "grok"),
    ("omp", "omp"),
    ("devin", "devin"),
    ("opencode", "antigravity"),
];

/// The pretend programs of `nova-agents`, which stand beside Nova's own once they are built. A copy for each session, so what one
/// is chosen for holds for no other.
pub fn program(of: &str, home: &Path) -> PathBuf {
    let file =
        Path::new(env!("CARGO_BIN_EXE_nova-host")).with_file_name(format!("fake-{of}{}", std::env::consts::EXE_SUFFIX));
    assert!(file.exists(), "first: cargo build -p nova-agents --bins ({})", file.display());
    let own = home.join(file.file_name().unwrap());
    std::fs::copy(&file, &own).unwrap();
    own
}

pub fn agent(name: &str, program: PathBuf) -> Arc<dyn Agent> {
    match name {
        "claude" => Arc::new(Claude::new(program)),
        "codex" => Arc::new(Codex { program, home: None }),
        "omp" => Arc::new(Omp { program }),
        _ => Arc::new(Acp { program, ..Acp::known().into_iter().find(|it| it.name == name).unwrap() }),
    }
}

/// What the person does with it.
#[derive(Clone, Copy, Debug)]
enum Press {
    /// It goes into the work, and is read when its agent gets to it.
    Into,
    /// "Send now" on one that waits for the end of the work.
    OfWaiting,
    /// The same at once on one that has just gone into the work.
    AtOnce,
    /// The same two seconds later, when the program has it already.
    After,
}

async fn takes(name: &str, press: Press) -> Duration {
    let home = tempfile::tempdir().unwrap();
    nova_agents::process::lives_in(std::env::temp_dir().join("nova agents no home"));
    let options = Options {
        folder: home.path().join("nova"),
        name: "Here".into(),
        agents: SEVEN.iter().filter(|it| it.0 == name).map(|it| agent(name, program(it.1, home.path()))).collect(),
        limits: Limits::default(),
        tools: None,
        outside: vec![],
        keys: None,
    };
    let _host = Within::new(options, None);
    let mut w = Window::open(&home.path().join("nova"));
    // OpenCode counts only when somebody added it.
    let file = program(SEVEN.iter().find(|it| it.0 == name).unwrap().1, home.path()).display().to_string();
    w.ok(Act::Program { agent: name.into(), file: Some(file) }).await;
    let thing = w.thread_with(pick_of(name)).await;
    w.say(thing, "step 60").await;
    w.until("the step runs", |w| {
        w.all(thing).any(|it| matches!(&it.body, Body::Call(it) if it.state == CallState::Running))
    })
    .await;
    // Long enough that no driver takes it for one that ends in a moment.
    w.wait(3_000).await;
    let (said, act) = if matches!(press, Press::OfWaiting) { say(thing, "hello") } else { say_now(thing, "hello") };
    let mut began = Instant::now();
    w.ok(act).await;
    if matches!(press, Press::After) {
        w.wait(2_000).await;
        began = Instant::now();
    }
    // One that listens may have it by then.
    if !matches!(press, Press::Into) && w.sent(said) != Some(Sent::Taken) {
        w.ok(Act::SendNow { item: said }).await;
    }
    while w.sent(said) != Some(Sent::Taken) {
        assert!(began.elapsed() < Duration::from_secs(80), "{name}, {press:?}: {:?}", w.sent(said));
        w.wait(20).await;
    }
    began.elapsed()
}

#[tokio::test]
#[ignore = "a minute, and only for the number"]
async fn how_long_words_take_until_the_agent_has_them() {
    let one = |name: &'static str| async move {
        let all = tokio::join!(
            takes(name, Press::Into),
            takes(name, Press::OfWaiting),
            takes(name, Press::AtOnce),
            takes(name, Press::After)
        );
        let s = |it: Duration| it.as_secs_f64();
        eprintln!("| {name} | {:.1} | {:.1} | {:.1} | {:.1} |", s(all.0), s(all.1), s(all.2), s(all.3));
        (name, all.1.max(all.2).max(all.3))
    };
    eprintln!(
        "| agent | goes into the work | Send now, of a waiting one | at once | when it has it |\n|---|---:|---:|---:|---:|"
    );
    let [a, b, c, d, e, f, g] = SEVEN.map(|it| one(it.0));
    let all: [_; 7] = tokio::join!(a, b, c, d, e, f, g).into();
    for (name, longest) in all {
        assert!(longest < Duration::from_secs(5), "{name} has it only after {longest:?}");
    }
}
