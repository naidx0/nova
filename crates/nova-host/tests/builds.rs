//! What agents build shares the memory: while it is short only the oldest compilers go on, and then all by themselves.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::{puppet::*, *};
use nova_agents::runs;
use nova_host::Limits;
use nova_model::{health::By, *};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
    time::Duration,
};
use tokio::time::Instant;

/// Where a pretended compiler writes that it goes on.
const HERE: &str = "NOVA_TEST_GOES_ON";

static SHORT: AtomicBool = AtomicBool::new(false);

/// No test by itself: what an agent starts here.
#[test]
fn a_pretended_compiler() {
    let Some(on) = std::env::var_os(HERE) else { return };
    let until = std::time::Instant::now() + Duration::from_secs(90);
    for n in 0u64.. {
        // The folder goes with the test.
        if std::fs::write(&on, n.to_string()).is_err() || std::time::Instant::now() > until {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// How many of these go on.
async fn go_on(folder: &Path, many: usize) -> usize {
    let says =
        || (0..many).map(|n| std::fs::read_to_string(folder.join(format!("on-{n}")))).map(Result::unwrap_or_default);
    let was: Vec<_> = says().collect();
    tokio::time::sleep(Duration::from_millis(500)).await;
    was.into_iter().zip(says()).filter(|(was, now)| was != now).count()
}

#[tokio::test]
async fn compilers_of_an_agent_wait_while_memory_is_short_and_none_of_another_nova() {
    let folder = tempfile::tempdir().unwrap();
    let (a, _programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::with(folder.path(), &[&a], Limits { short: |_| SHORT.load(SeqCst), ..Limits::default() });
    let mut w = Window::open(folder.path());
    let thing = w.thread_with(pick_of("a")).await;
    let name = format!("rustc{}", std::env::consts::EXE_SUFFIX);
    std::fs::copy(std::env::current_exe().unwrap(), folder.path().join(&name)).unwrap();
    // More than there are cores, else there is a core for each and none waits.
    let many = std::thread::available_parallelism().unwrap().get() + 2;
    // The shell stays over it, as cargo does.
    let line =
        format!("{}{name} --exact builds::a_pretended_compiler --nocapture", if cfg!(windows) { "" } else { "./" });
    let line = if cfg!(windows) { line } else { format!("{line}; true") };
    let starts = |n: usize, session: uuid::Uuid| {
        let on = (HERE.to_owned(), folder.path().join(format!("on-{n}")).display().to_string());
        runs::pretends(&line, folder.path(), &[(runs::SESSION.to_owned(), session.to_string()), on]).unwrap()
    };
    let mut all: Vec<_> = (0..many).map(|n| starts(n, thing.0)).collect();
    // Of a session that this engine does not know: another Nova looks after it, or nobody does.
    all.push(starts(many, uuid::Uuid::now_v7()));
    let until = |what: &'static str, is: fn(usize, usize) -> bool| {
        let folder = folder.path().to_owned();
        async move {
            let end = Instant::now() + Duration::from_secs(40);
            loop {
                let now = go_on(&folder, many).await;
                if is(now, many) {
                    return;
                }
                assert!(Instant::now() < end, "never: {what}, {now} of {many} go on");
            }
        }
    };
    async fn waits(w: &mut Window) -> Option<u32> {
        w.got.clear();
        w.send(Up::Get { id: 7, get: Get::Takes { disk: false } });
        w.until("who takes the computer", |w| w.got.iter().any(|it| matches!(it, Got::Takes(_)))).await;
        let Some(Got::Takes(all)) = w.got.pop() else { panic!("another answer") };
        all.iter().find_map(|it| if let By::Waits(many) = it.by { Some(many) } else { None })
    }
    until("all of them build", |now, many| now == many).await;
    assert_eq!(waits(&mut w).await, None);

    SHORT.store(true, SeqCst);
    until("the youngest pause", |now, many| now < many).await;
    assert!(go_on(folder.path(), many).await > 0, "the oldest goes on");
    assert!(waits(&mut w).await.is_some_and(|it| (1..many as u32).contains(&it)));
    let other = || std::fs::read_to_string(folder.path().join(format!("on-{many}"))).unwrap();
    let was = other();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_ne!(other(), was, "this one is not of a session here");

    // Nobody looks any more, and still nobody is forgotten.
    drop(w);
    SHORT.store(false, SeqCst);
    until("all of them go on by themselves", |now, many| now == many).await;
    let mut w = Window::open(folder.path());
    assert_eq!(waits(&mut w).await, None);
}
