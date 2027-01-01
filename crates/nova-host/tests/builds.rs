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

/// Gigabytes that are used on this computer. The engine does not ask Linux for that.
fn used(load: &mut nova_host::load::Clock) -> Option<f64> {
    if cfg!(not(target_os = "linux")) {
        return load.since_last().map(|it| it.used.into());
    }
    let all = std::fs::read_to_string("/proc/meminfo").ok()?;
    let of =
        |name: &str| all.lines().find_map(|it| it.strip_prefix(name)?.split_whitespace().next()?.parse::<f64>().ok());
    Some((of("MemTotal:")? - of("MemAvailable:")?) / 1e6)
}

/// How long real builds take together, what they hold, and how late others are meanwhile: with memory short from the first moment to
/// the last, and never short, by turns. By hand: `Look: windows:engine:test(what_builds_take_together)` keeps it as `builds.md`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "numbers, by hand"]
async fn what_builds_take_together() {
    use std::fmt::Write as _;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap();
    let room = tempfile::tempdir().unwrap();
    let (a, _programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::with(room.path(), &[&a], Limits { short: |_| SHORT.load(SeqCst), ..Limits::default() });
    let mut w = Window::open(room.path());
    let cores = std::thread::available_parallelism().unwrap();
    let mut out = format!("{} {}, {cores} processors\n\n", std::env::consts::OS, std::env::consts::ARCH);
    writeln!(out, "| builds | memory | first / last done, s | GB more than before, most | in the middle | waited at most | 5 ms of sleep late by, 99 of 100 / worst, ms |").unwrap();
    writeln!(out, "|---|---|---:|---:|---:|---:|---:|").unwrap();
    for (many, rounds) in [(1, 3), (4, 2), (8, 2)] {
        for round in 0..rounds {
            for short in [round % 2 == 1, round % 2 == 0] {
                SHORT.store(short, SeqCst);
                let target = room.path().join(format!("target-{many}-{round}-{short}"));
                let mut builds = vec![];
                let mut load = nova_host::load::Clock::default();
                used(&mut load);
                tokio::time::sleep(Duration::from_secs(3)).await;
                let before = used(&mut load).unwrap();
                let began = Instant::now();
                for n in 0..many {
                    let thing = w.thread_with(pick_of("a")).await;
                    let said = room.path().join(format!("said-{many}-{round}-{short}-{n}"));
                    let does = "cargo build --locked --offline -p nova-link --quiet";
                    let line = format!("{does} && echo over> {}", said.display());
                    let env = [
                        (runs::SESSION.to_owned(), thing.0.to_string()),
                        ("CARGO_TARGET_DIR".to_owned(), target.join(n.to_string()).display().to_string()),
                    ];
                    builds.push((runs::pretends(&line, root, &env).unwrap(), said, None));
                }
                // Somebody who wants to do a little again and again, as a window does.
                let over = std::sync::Arc::new(AtomicBool::new(false));
                let feels = std::thread::spawn({
                    let over = over.clone();
                    move || {
                        let mut late = vec![];
                        while !over.load(SeqCst) {
                            let from = std::time::Instant::now();
                            std::thread::sleep(Duration::from_millis(5));
                            late.push(from.elapsed().as_secs_f64() * 1e3 - 5.0);
                        }
                        late.sort_by(f64::total_cmp);
                        (late[late.len() * 99 / 100], late[late.len() - 1])
                    }
                });
                let (mut held, mut most) = (vec![], 0);
                while builds.iter().any(|it| it.2.is_none()) {
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    for it in builds.iter_mut().filter(|it| it.2.is_none() && it.1.exists()) {
                        it.2 = Some(began.elapsed().as_secs_f64());
                    }
                    held.extend(used(&mut load).map(|it| it - before));
                    w.got.clear();
                    w.send(Up::Get { id: 7, get: Get::Takes { disk: false } });
                    w.until("who takes the computer", |w| w.got.iter().any(|it| matches!(it, Got::Takes(_)))).await;
                    if let Some(Got::Takes(all)) = w.got.pop() {
                        most = all
                            .iter()
                            .find_map(|it| if let By::Waits(n) = it.by { Some(n) } else { None })
                            .unwrap_or(0)
                            .max(most);
                    }
                    assert!(
                        began.elapsed() < Duration::from_secs(1_500),
                        "a build that never ends: {builds:?}",
                        builds = builds.iter().map(|it| it.2).collect::<Vec<_>>()
                    );
                }
                over.store(true, SeqCst);
                let (late, worst) = feels.join().unwrap();
                let mut done: Vec<f64> = builds.iter().filter_map(|it| it.2).collect();
                done.sort_by(f64::total_cmp);
                held.sort_by(f64::total_cmp);
                let how = if short { "always short" } else { "never short" };
                writeln!(
                    out,
                    "| {many} | {how} | {:.0} / {:.0} | {:.1} | {:.1} | {most} | {late:.1} / {worst:.0} |",
                    done[0],
                    done[done.len() - 1],
                    held[held.len() - 1],
                    held[held.len() / 2],
                )
                .unwrap();
                println!("{}", out.lines().last().unwrap());
                drop(builds);
                _ = std::fs::remove_dir_all(target);
            }
        }
    }
    println!("{out}");
    if let Some(folder) = std::env::var_os("NOVA_PICTURES") {
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(Path::new(&folder).join("builds.md"), out).unwrap();
    }
}
