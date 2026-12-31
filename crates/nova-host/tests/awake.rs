//! The computer stays awake while an agent works, and only then. Nothing here holds the real one.
#![allow(clippy::unwrap_used)]

use crate::desk::{puppet::*, *};
use nova_host::{Limits, Power};
use nova_model::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::time::Duration;
use tokio::time::sleep;

static POWER: AtomicBool = AtomicBool::new(true);
static HELD: AtomicUsize = AtomicUsize::new(0);
static BEGAN: AtomicUsize = AtomicUsize::new(0);

struct Holds;

impl Drop for Holds {
    fn drop(&mut self) {
        HELD.fetch_sub(1, SeqCst);
    }
}

struct Pretends;

impl Power for Pretends {
    fn on(&self) -> bool {
        POWER.load(SeqCst)
    }

    fn hold(&self) -> Box<dyn Send> {
        HELD.fetch_add(1, SeqCst);
        BEGAN.fetch_add(1, SeqCst);
        Box::new(Holds)
    }
}

async fn until(held: usize, when: &str) {
    for _ in 0..1_000 {
        if HELD.load(SeqCst) == held {
            return;
        }
        sleep(Duration::from_millis(20)).await;
    }
    panic!("{when}: held {} times", HELD.load(SeqCst));
}

/// One story, as what is held belongs to the whole program.
#[tokio::test]
async fn the_computer_stays_awake_while_an_agent_works_and_is_on_power() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let ms = Duration::from_millis;
    let host = Here::with(folder.path(), &[&a], Limits { awake: Some(&Pretends), ..Limits::default() });
    let mut w = Window::open(folder.path());
    let (one, two) = (w.thread_with(pick_of("a")).await, w.thread_with(pick_of("a")).await);
    sleep(ms(200)).await;
    assert_eq!(BEGAN.load(SeqCst), 0, "nobody works");

    w.say(one, "go").await;
    let mut p = programs.next().await;
    let first = p.begin().await;
    until(1, "one works").await;
    w.say(two, "go").await;
    let mut other = programs.next().await;
    let second = other.begin().await;
    p.end(first, Why::Done).await;
    w.ended(one, 1).await;
    sleep(ms(1_800)).await;
    assert_eq!((HELD.load(SeqCst), BEGAN.load(SeqCst)), (1, 1), "the other one still works");

    // The plug is pulled, and comes back.
    POWER.store(false, SeqCst);
    until(0, "on a battery").await;
    POWER.store(true, SeqCst);
    until(1, "on power again").await;

    // The next message comes soon, so it never let go.
    let began = BEGAN.load(SeqCst);
    other.end(second, Why::Done).await;
    w.ended(two, 1).await;
    w.say(two, "more").await;
    let third = other.begin().await;
    sleep(ms(1_800)).await;
    assert_eq!((HELD.load(SeqCst), BEGAN.load(SeqCst)), (1, began));
    other.end(third, Why::Done).await;
    until(0, "nobody works any more").await;

    // One that waits for the person does not work.
    w.say(two, "ask").await;
    let fourth = other.begin().await;
    until(1, "it works").await;
    let (kind, wants) = (AskKind::Choice { options: vec![], many: false, free: true }, Wants::Leave);
    let ask = nova_agents::Event::Ask {
        site: None,
        key: "q".into(),
        kind,
        text: "Which one?".into(),
        why: String::new(),
        wants,
        helper: None,
    };
    other.tell(ask).await;
    until(0, "it asks").await;
    other.end(fourth, Why::Done).await;

    // One that is deleted at work does not work any more.
    w.say(one, "again").await;
    p.begin().await;
    until(1, "it works once more").await;
    w.ok(Act::Delete { id: one }).await;
    until(0, "it is gone").await;

    // One that waits for its plan does not work, and that can take days.
    let three = w.thread_with(Pick { model: Some("full".into()), ..pick_of("a") }).await;
    w.say(three, "go").await;
    let mut p = programs.next().await;
    let last = p.begin().await;
    until(1, "the third works").await;
    p.end(last, Why::Limit { until: Some(nova_store::now() + 3_600_000) }).await;
    w.until("it waits", |w| w.thing(three).waits).await;
    until(0, "it waits for its plan").await;

    // The engine goes, whoever works.
    w.say(two, "last").await;
    other.begin().await;
    until(1, "it works").await;
    drop(host);
    until(0, "the engine is gone").await;
}

/// One look at the real thing: the system itself says who holds it.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn a_mac_says_that_nova_holds_it_awake_while_an_agent_works() {
    let held = || {
        let all = std::process::Command::new("/usr/bin/pmset").args(["-g", "assertions"]).output().unwrap();
        let own = format!("pid {}(", std::process::id());
        let all = String::from_utf8(all.stdout).unwrap();
        all.lines().any(|it| it.contains(&own) && it.contains("PreventUserIdleSystemSleep"))
    };
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::with(folder.path(), &[&a], Limits { awake: Some(&nova_host::ThisComputer), ..Limits::default() });
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    assert!(!held());
    w.say(thing, "go").await;
    let mut p = programs.next().await;
    let key = p.begin().await;
    sleep(Duration::from_secs(1)).await;
    assert_eq!(held(), nova_first::on_power(), "on a battery nothing is held");
    p.end(key, Why::Done).await;
    let ended = std::time::Instant::now();
    while held() {
        assert!(ended.elapsed() < Duration::from_secs(8), "nobody works any more");
        sleep(Duration::from_millis(100)).await;
    }
}
