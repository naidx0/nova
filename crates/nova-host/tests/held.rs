//! What the engine holds of work that is over, counted in bytes. More of it: `examples/held.rs`.
#![allow(clippy::unwrap_used)]

use crate::{HELD, desk, now, straight};
use desk::{puppet::*, *};
use nova_agents::Event;
use nova_model::{terminal::TerminalUp, *};
use std::{path::Path, time::Duration};

/// So many new sessions of one project work at once, each with ten commands and a long answer. Then nobody looks at them any
/// more, and their programs end.
async fn work(folder: &Path, workspace: WorkspaceId, programs: &mut Programs, sessions: usize) {
    let mut w = Window::open(folder);
    let mut all = vec![];
    for n in 0..sessions {
        let (thing, kind) = (ThingId::new(), Kind::Thread { pick: Some(pick_of("a")) });
        w.ok(Act::Make { id: thing, workspace, kind, name: None }).await;
        w.look_at(thing).await;
        w.say(thing, &format!("Look at part {n}")).await;
        let mut program = programs.next().await;
        let key = program.begin().await;
        for n in 0..10 {
            let target = format!("cat part{n}");
            for state in [CallState::Running, CallState::Done] {
                let out = if state == CallState::Done { "one more line\n".repeat(200) } else { String::new() };
                let call = Call { tool: Tool::Run, target: target.clone(), state, out, ..Call::default() };
                program.tell(Event::Call { part: format!("call{n}"), call }).await;
            }
        }
        program.words("words", &"It holds together. ".repeat(200)).await;
        program.end(key, Why::Done).await;
        all.push((thing, program));
    }
    for (thing, mut program) in all {
        w.ended(thing, 1).await;
        program.gone().await;
    }
    w.close().await;
}

/// What is held after a while in which nothing changes.
async fn rests() -> usize {
    let mut least = usize::MAX;
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        least = least.min(HELD.current_usage());
    }
    least
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn of_work_that_is_over_nothing_is_left_in_memory() {
    let (folder, room) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let short = Duration::from_millis(100);
    let limits = nova_host::Limits { idle: short, unseen: short, ..Default::default() };
    let _here = Here::with(folder.path(), &[&agent], limits);
    let (mut w, workspace) = (Window::open(folder.path()), WorkspaceId::new());
    let shop = Some(room.path().display().to_string());
    w.ok(Act::MakeWorkspace { id: workspace, name: "Shop".into(), folder: shop }).await;
    w.close().await;
    // With what is made once, at the first of each kind, and the last hundred turns of a folder, which Nova remembers.
    work(folder.path(), workspace, &mut programs, 110).await;
    let before = rests().await;
    work(folder.path(), workspace, &mut programs, 40).await;
    let middle = rests().await;
    work(folder.path(), workspace, &mut programs, 40).await;
    let after = rests().await;
    // A session has 40 KB of words here, and its name in a list somewhere would be a hundred bytes. The second of the two may
    // bring a list to its next size, and never both.
    let more = [middle.saturating_sub(before), after.saturating_sub(middle)];
    assert!(more.iter().any(|it| *it < 40 * 100), "{before}, then {middle}, then {after} bytes");
}

/// What the system counts for this program.
fn counted() -> usize {
    // Nova has no page about programs there.
    if cfg!(target_os = "linux") {
        // The tests are built with glibc there, which keeps what it was given back, now more and now less. Nova is built with
        // musl, which does not. So it is told to give back what is free, and what is counted is held by somebody.
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        // SAFETY: it only gives free memory back.
        unsafe {
            libc::malloc_trim(0);
        }
        let status = std::fs::read_to_string("/proc/self/status").unwrap();
        let line = status.lines().find_map(|it| it.strip_prefix("RssAnon:")).unwrap();
        return line.split_whitespace().next().unwrap().parse::<usize>().unwrap() << 10;
    }
    let programs = (nova_host::Limits::default().programs)();
    programs.iter().find(|it| it.id == std::process::id()).map(|it| it.bytes as usize).unwrap()
}

/// A Mac takes memory back only from a program that was told so at its start, as Nova tells its engine: from macOS 26 on all
/// of it stays without that. So a test that counts it runs once more in a program that heard it, and this one is done.
fn ran_as_the_engine_does(test: &str) -> bool {
    if !cfg!(target_os = "macos") || std::env::var_os("NOVA_TEST_LEAN").is_some() {
        return false;
    }
    let mut again = std::process::Command::new(std::env::current_exe().unwrap());
    again.args(["--exact", test, "--nocapture"]).env("NOVA_TEST_LEAN", "1");
    assert!(nova_first::lean(&mut again).status().unwrap().success(), "it says above why");
    true
}

/// Memory that is let go and not given back helps nobody. How much it is stands in the log of the run.
#[test]
fn what_is_let_go_of_large_changes_goes_back_to_the_system() {
    if ran_as_the_engine_does("held::what_is_let_go_of_large_changes_goes_back_to_the_system") {
        return;
    }
    let room = tempfile::tempdir().unwrap();
    let find = || Some(nova_changes::Tools { git: nova_changes::find("git").unwrap(), gh: None });
    let shelf = nova_changes::Shelf::new(room.path().join("nova"), find);
    let lines = |of: usize| (0..40_000).map(|n| format!("package {} is at version {n}\n", n * of)).collect::<String>();
    let thing = ThingId::new();
    let look = |n: usize| {
        let root = room.path().join(format!("project{n}"));
        std::fs::create_dir(&root).unwrap();
        let git = |args: &[&str]| {
            let who = ["-c", "user.name=Kim", "-c", "user.email=kim@example.com"];
            assert!(
                std::process::Command::new("git").current_dir(&root).args(who).args(args).status().unwrap().success()
            );
        };
        std::fs::write(root.join("yarn.lock"), lines(3)).unwrap();
        git(&["init", "-q"]);
        git(&["add", "-A"]);
        git(&["commit", "-qm", "First"]);
        std::fs::write(root.join("yarn.lock"), lines(7)).unwrap();
        shelf.book(&root).unwrap().look(thing, changes::Span::Folder, "").unwrap();
    };
    let (held, system) = (HELD.current_usage(), counted());
    let now = |what: &str| {
        let more = (HELD.current_usage().saturating_sub(held), counted().saturating_sub(system));
        println!("{what}: {:.1} MB more held, {:.1} MB more by the system", more.0 as f64 / 1e6, more.1 as f64 / 1e6);
        more
    };
    look(0);
    now("one project");
    (1..20).for_each(look);
    let all = now("twenty projects");
    assert!(!shelf.rests(Duration::ZERO));
    let after = now("ten minutes later");
    println!("the system counts {:.1} MB for all of this program", counted() as f64 / 1e6);
    assert!(all.0 < 14_000_000 && after.0 < 1_000_000, "{all:?}, then {after:?} bytes");
    // On Linux the tests are built with glibc, which keeps what it was given back. Nova is built with musl there, which does
    // not: `examples/held.rs` counts it.
    if !cfg!(target_os = "linux") {
        assert!(after.1 < 14_000_000, "{all:?}, then {after:?} bytes");
    }
}

/// What SQLite holds, which has its own way to the system.
fn pages() -> usize {
    // SAFETY: it only gives a number.
    usize::try_from(unsafe { rusqlite::ffi::sqlite3_memory_used() }).unwrap()
}

/// A program stays ready for the next message for minutes, and thirty may. Each held what its longest turn had taken: the room
/// for its longest line, twice, and that of all of its steps.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_program_that_waits_holds_little_of_its_long_turn() {
    let mut all = vec![];
    for (name, _) in now::SEVEN {
        let straight::Here { home, host: _host, mut w, thing } =
            straight::with(name, nova_host::Limits::default()).await;
        w.say(thing, "hello").await;
        w.ended(thing, 1).await;
        // What a window keeps is in this program too, and not what is asked here.
        w.close().await;
        let before = rests().await;
        let mut w = Window::open(&home.path().join("nova"));
        w.look_at(thing).await;
        w.say(thing, "steps 400").await;
        w.ended(thing, 2).await;
        w.close().await;
        let more = rests().await.saturating_sub(before);
        println!("{name}: {before} bytes with its program, and {more} more after a long turn");
        all.push((name, more));
    }
    assert!(all.iter().all(|it| it.1 < 100_000), "so many bytes more after a long turn: {all:?}");
}

/// What a day took goes back when nobody works any more, and without somebody asking for it: what SQLite read, and what the
/// system counts.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_work_took_goes_back_when_it_is_over() {
    if ran_as_the_engine_does("held::what_work_took_goes_back_when_it_is_over") {
        return;
    }
    // `counted` cannot give back the free end of what each thread has. By itself glibc lets that grow to as much as the largest
    // piece that was ever let go of; this is what it begins with.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: it only sets a number of the allocator.
    unsafe {
        libc::mallopt(libc::M_TRIM_THRESHOLD, 128 << 10);
    }
    let mut it = straight::with("claude", nova_host::Limits::default()).await;
    it.w.say(it.thing, "hello").await;
    it.w.ended(it.thing, 1).await;
    tokio::time::sleep(Duration::from_secs(8)).await;
    let (first, before, held) = (counted(), pages(), HELD.current_usage());
    it.w.items.clear();
    for _ in 0..6 {
        it.w.say(it.thing, "steps 300").await;
        it.w.ended(it.thing, 1).await;
        (it.w.items, it.w.told) = Default::default();
    }
    let (most, read) = (counted(), pages());
    let end = std::time::Instant::now() + Duration::from_secs(20);
    let rest = loop {
        it.w.wait(500).await;
        let now = (counted(), pages());
        if now.1 < before + 300_000 && now.0 < first + 5_000_000 || std::time::Instant::now() > end {
            break now;
        }
    };
    println!("the system: {first}, at most {most}, at rest {}; SQLite: {before}, {read}, {}", rest.0, rest.1);
    println!("asked for by the program itself: {held}, at rest {}", HELD.current_usage());
    assert!(rest.1 < before + 300_000, "SQLite still holds {} bytes, after {before} and {read}", rest.1);
    assert!(rest.0 < first + 5_000_000, "the system still counts {} bytes, after {first} and {most}", rest.0);
}

/// Whoever wonders why the engine takes so much asks it. It names kinds, how many and how large, and nothing of a person.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_engine_says_by_owner_what_it_holds() {
    let mut it = straight::with("claude", nova_host::Limits::default()).await;
    it.w.say(it.thing, "Tell Kim of the secret payments").await;
    it.w.ended(it.thing, 1).await;
    let terminal = it.w.make(Kind::Terminal { shell: None }).await;
    let size = terminal::Size { cols: 80, rows: 24 };
    it.w.send(Up::Terminal { thing: terminal, up: TerminalUp::Open { size, front: true, pen: None } });
    it.w.until("it stands there", |w| w.screens > 0).await;
    it.w.send(Up::Get { id: 7, get: Get::Held });
    it.w.until("it says so", |w| w.got.iter().any(|it| matches!(it, Got::Held(_)))).await;
    let held = it.w.got.iter().find_map(|it| if let Got::Held(held) = it { Some(held.clone()) } else { None }).unwrap();
    println!("{held:#?}");
    let of = |what: &str| held.owners.iter().find(|it| it.what == what).unwrap_or_else(|| panic!("nobody says {what}"));
    for (what, many) in
        [("sessions with a worker", 1), ("programs of agents", 1), ("windows and phones", 1), ("terminals", 1)]
    {
        assert_eq!(of(what).many, many, "{what}");
        assert!(of(what).bytes > 0, "{what}");
    }
    assert!(of("pages of the file of all work").bytes > 100_000);
    assert!(held.owners.is_sorted_by(|a, b| a.bytes >= b.bytes), "the largest first");
    let known: u64 = held.owners.iter().map(|it| it.bytes).sum();
    assert!(held.used.is_some_and(|used| used > known) && held.free.is_some(), "{held:?}, {known} known");
    let words = serde_json::to_string(&held).unwrap();
    for word in ["Kim", "secret", "claude", it.home.path().file_name().unwrap().to_str().unwrap()] {
        assert!(!words.contains(word), "{word} is in {words}");
    }
}
