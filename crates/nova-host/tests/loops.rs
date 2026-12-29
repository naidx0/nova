//! What the engine does by itself goes on after it broke. The routines have theirs in `routines.rs`.
#![allow(clippy::unwrap_used)]

use crate::desk::{puppet::*, *};
use nova_agents::Event;
use nova_host::{Limits, load::Room};
use nova_model::{
    health::Part,
    tools::{Use, Want},
    *,
};
use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    time::Duration,
};
use tokio::time::sleep;

async fn until(what: &str, is: impl Fn() -> bool) {
    for _ in 0..1_000 {
        if is() {
            return;
        }
        sleep(Duration::from_millis(20)).await;
    }
    panic!("never: {what}");
}

fn breaks(folder: &Path, name: &str, times: u32) {
    fs::write(folder.join(format!("breaks-{name}")), times.to_string()).unwrap();
}

#[tokio::test]
async fn each_part_that_breaks_begins_again() {
    let folder = tempfile::tempdir().unwrap();
    let all = ["connections", "letters", "background-commands", "usage", "questions"];
    all.iter().for_each(|name| breaks(folder.path(), name, 1));
    let ms = Duration::from_millis;
    let limits = Limits { logs: ms(100), mail: ms(200), calm: |_| true, ..Limits::default() };
    let _host = Here::with(folder.path(), &[], limits);
    let mut w = Window::open(folder.path());
    w.until("its Nova", |w| w.nova.is_some()).await;
    for name in all {
        until(name, || folder.path().join(format!("again-{name}")).exists()).await;
    }
}

#[tokio::test]
async fn what_breaks_again_and_again_is_said_until_it_is_well() {
    let folder = tempfile::tempdir().unwrap();
    breaks(folder.path(), "background-commands", 3);
    let _host = Here::with(folder.path(), &[], Limits { well: Duration::from_secs(2), ..Limits::default() });
    let mut w = Window::open(folder.path());
    let mut seen = vec![];
    for _ in 0..200 {
        let had = w.got.len();
        w.send(Up::Get { id: 7, get: Get::Check(Part::Here) });
        w.until("how it is", |w| w.got.len() > had).await;
        let Some(Got::Checked(it)) = w.got.last() else { panic!() };
        if seen.last() != Some(&it.breaks) {
            seen.push(it.breaks.clone());
        }
        if seen.len() == 3 {
            break;
        }
        sleep(Duration::from_millis(100)).await;
    }
    // Once is an accident, and nobody has to read of it.
    assert_eq!(seen, [vec![], vec!["background commands".to_owned()], vec![]]);
}

/// It breaks when a helper just got its place and nobody told it yet.
#[tokio::test]
async fn a_helper_that_got_its_place_as_nova_broke_begins_once() {
    static FREE: AtomicBool = AtomicBool::new(false);
    static ASKED: AtomicUsize = AtomicUsize::new(0);
    fn helpers(_: &mut Room, _: usize) -> Option<usize> {
        ASKED.fetch_add(1, SeqCst);
        Some(usize::from(FREE.load(SeqCst)))
    }
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let limits = Limits { helpers, ..Limits::default() };
    let _host = Here::by(folder.path(), &[&a], limits, Some(("nova".into(), vec!["mcp".into()])));
    let mut w = Window::open(folder.path());
    let boss = w.thread_with(pick_of("a")).await;
    w.say(boss, "Many things to do").await;
    let mut p = programs.next().await;
    p.begin().await;
    let want = |name: &str| Want::Start {
        words: format!("Do {name}."),
        name: Some(name.into()),
        agent: Some("a".into()),
        model: None,
        effort: None,
        project: None,
        alone: false,
        copy: false,
        part: Some(name.into()),
    };
    let asks = |name: &str| Up::Get {
        id: 0,
        get: Get::Use(Use { proof: p.proof.clone(), id: uuid::Uuid::now_v7(), want: want(name) }),
    };
    for name in ["One", "Two"] {
        let had = w.got.len();
        w.send(asks(name));
        w.until("it is started", |w| w.got.len() > had).await;
    }
    let (_one, _two) = (programs.next().await, programs.next().await);
    breaks(folder.path(), "helpers", 1);
    // Who says that it waits asks once more by itself. Until that is over there is no room, or it would have its place from
    // that and nothing would break. Should one ask later still, the next one tries.
    let broke = || fs::read_to_string(folder.path().join("breaks-helpers")).ok().as_deref() != Some("1");
    let mut all = vec![];
    for n in 3.. {
        assert!(n < 8, "nothing broke for any of them");
        FREE.store(false, SeqCst);
        w.send(asks(&format!("Number {n}")));
        w.until("it waits", |w| w.things.values().any(|it| it.waits)).await;
        let last = w.things.values().find(|it| it.waits).unwrap().id;
        let mut asked = 0;
        while asked != ASKED.load(SeqCst) {
            asked = ASKED.load(SeqCst);
            w.wait(300).await;
        }
        FREE.store(true, SeqCst);
        let mut program = programs.next().await;
        let key = program.begin().await;
        program.tell(Event::Ended(Some(key), Why::Done)).await;
        w.until("it is done", |w| !w.thing(last).waits && !w.busy(last)).await;
        assert!(programs.none(), "it was started twice");
        all.push(program);
        if broke() {
            break;
        }
    }
    assert!(folder.path().join("again-helpers").exists());
}
