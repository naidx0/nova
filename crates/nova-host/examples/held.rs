//! What the engine holds, counted: with 2,000 sessions, talks of 50,000 items and an Inbox of thousands, at rest, at its
//! largest moments, and after days of work. The agent only pretends, and lies in the engine, so its few bytes count too.
//!
//!     cargo run --release -p nova-host --features pretend --example held [days=3] [turns=200] [lines=40000]
//!
//! So many lines have changed in a file of each project that a program wrote.
//!
//! `asked` are the bytes that Rust asked for and did not give back, `SQLite` those of its library: both are the same
//! everywhere. `peak` is the most since the line before. `resident` is what the system counts without files, here alone.
#![allow(clippy::unwrap_used, unused_imports)]

#[path = "../tests/desk/mod.rs"]
mod desk;

use desk::*;
use nova_brain::{Brain, Came};
use nova_model::{brain::Kind as Feed, *};
use nova_store::{Keep, Store};
use peak_alloc::PeakAlloc;
use serde_json::json;
use std::{
    path::Path,
    process::{Command, ExitCode},
    time::Duration,
};

#[global_allocator]
static HELD: PeakAlloc = PeakAlloc;

const SESSIONS: usize = 2_000;
/// So many of them are long.
const LONG: usize = 3;
const ITEMS: usize = 50_000;
const SPACES: usize = 20;
const LETTERS: usize = 4_000;
const CARDS: usize = 300;

fn words(n: usize, many: usize) -> String {
    let all = ["river", "engine", "button", "window", "garden", "signal", "copper", "letter", "winter", "market"];
    (0..many).map(|i| all[(n / 7 + i * i + n) % 10]).collect::<Vec<_>>().join(" ")
}

/// A project in git, with a file that some program wrote and that is another one now.
fn project(at: &Path, lines: usize) {
    std::fs::create_dir_all(at.join("src")).unwrap();
    let git = |args: &[&str]| {
        let mut git = Command::new("git");
        git.current_dir(at).args(["-c", "user.name=Me", "-c", "user.email=me@example.com"]).args(args);
        assert!(git.output().unwrap().status.success());
    };
    (0..200).for_each(|n| std::fs::write(at.join(format!("src/{n}.rs")), words(n, 300).replace(' ', "\n")).unwrap());
    let locks = |of: usize| (0..lines).map(|n| format!("{} {}\n", n * of, words(n, 5))).collect::<String>();
    std::fs::write(at.join("yarn.lock"), locks(1)).unwrap();
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["commit", "-qm", "All"]);
    std::fs::write(at.join("yarn.lock"), locks(3)).unwrap();
}

fn fill(folder: &Path, lines: usize) -> Vec<ThingId> {
    (0..SPACES).for_each(|n| project(&folder.join(format!("project{n}")), lines));
    let mut store = Store::open(&folder.join("nova.db")).unwrap();
    let (spaces, ids): (Vec<_>, Vec<_>) =
        ((0..SPACES).map(|_| WorkspaceId::new()).collect(), (0..SESSIONS).map(|_| ThingId::new()).collect());
    let made = store.write(Keep::Soon, |w| {
        for (n, id) in spaces.iter().enumerate() {
            let at = folder.join(format!("project{n}")).display().to_string();
            w.put_workspace(Workspace::new(*id, format!("Project {n}"), Some(at), w.now))?;
        }
        for (n, &id) in ids.iter().enumerate() {
            let kind = Kind::Thread { pick: Some(pick("fine")) };
            w.put_thing(Thing {
                line: words(n, 12),
                mark: Mark::Seen,
                settled: n % 3 == 0,
                ..Thing::new(id, spaces[n % spaces.len()], kind, format!("Session {n} of the {}", words(n, 2)), w.now)
            })?;
        }
        for n in 0..CARDS {
            let mut card = Decision::new(DecisionId::new(), "github", words(n, 6), words(n, 40), w.now);
            card.url = Some(format!("https://example.com/pull/{n}"));
            w.put_decision(card)?;
        }
        Ok(())
    });
    made.unwrap();
    let body = |n: usize| match n % 10 {
        0 => Body::Said(
            serde_json::from_value(json!({"by": "me", "text": words(n, 30), "files": [], "sent": "taken"})).unwrap(),
        ),
        1..4 => Body::Words { text: words(n, 80), done: true },
        _ => Body::Call(Call {
            tool: Tool::Read,
            target: format!("src/{n}.rs"),
            result: "120 lines".into(),
            out: words(n, 60),
            state: CallState::Done,
            took: Some(12),
            ..Call::default()
        }),
    };
    let all: Vec<_> = (0..LONG * ITEMS).map(|n| ids[n % LONG]).chain(ids.iter().flat_map(|id| [*id; 20])).collect();
    for (at, some) in all.chunks(1_000).enumerate() {
        let done = store.write(Keep::Soon, |w| {
            some.iter()
                .enumerate()
                .try_for_each(|(n, id)| w.add(*id, ItemId::new(), None, body(at * 1_000 + n)).map(drop))
        });
        done.unwrap();
    }
    drop(store);
    let mut brain = Brain::open(&folder.join("brain.db")).unwrap();
    brain.feed("mail:1", Feed::Mail, "me@example.com", "").unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as Ms;
    let letter = |n: usize| Came {
        ext: format!("m{n}"),
        talk: format!("t{n}"),
        title: words(n, 5),
        handle: format!("p{}@example.com", n % 400),
        name: format!("Person {}", n % 400),
        at: now - n as Ms * 60_000,
        text: words(n, 200),
        ..Came::default()
    };
    brain.put("mail:1", &(0..LETTERS).map(letter).collect::<Vec<_>>(), None, now).unwrap();
    ids
}

/// The engine is this program once more, so that the one who asks is not counted.
fn engine(mut args: impl Iterator<Item = String>) -> ExitCode {
    let folder = args.next().unwrap();
    let at = Path::new(&folder).to_owned();
    std::fs::write(at.join("pid"), std::process::id().to_string()).unwrap();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(5));
            if std::fs::remove_file(at.join("count")).is_ok() {
                // SAFETY: they only give a number, and the second begins to count anew.
                let sqlite = unsafe { rusqlite::ffi::sqlite3_memory_used() };
                let most = unsafe { rusqlite::ffi::sqlite3_memory_highwater(1) };
                let told = format!("{} {} {sqlite} {most}", HELD.current_usage(), HELD.peak_usage());
                HELD.reset_peak_usage();
                std::fs::write(at.join("counted.new"), told).unwrap();
                std::fs::rename(at.join("counted.new"), at.join("counted")).unwrap();
            }
        }
    });
    nova_host::program([folder, "--pretend".into(), "--quick".into()].into_iter())
}

/// The programs that it started and that still run.
fn children(pid: u32, all: &[nova_host::takes::Program]) -> usize {
    if !cfg!(target_os = "linux") {
        return all.iter().filter(|it| it.parent == pid).count();
    }
    let said = Command::new("ps").args(["--ppid", &pid.to_string(), "-o", "pid="]).output().unwrap();
    String::from_utf8(said.stdout).unwrap().lines().count()
}

struct Count<'a> {
    folder: &'a Path,
    pid: u32,
    last: f64,
}

impl Count<'_> {
    async fn row(&mut self, what: &str) {
        std::fs::write(self.folder.join("count"), "").unwrap();
        let told = loop {
            tokio::time::sleep(Duration::from_millis(10)).await;
            if let Ok(told) = std::fs::read_to_string(self.folder.join("counted")) {
                std::fs::remove_file(self.folder.join("counted")).unwrap();
                break told;
            }
        };
        let mega = |bytes: &str| bytes.parse::<f64>().unwrap() / 1e6;
        let all: Vec<_> = told.split(' ').map(mega).collect();
        let status = std::fs::read_to_string(format!("/proc/{}/status", self.pid)).unwrap_or_default();
        let of = |name: &str| {
            let line = status.lines().find_map(|it| it.strip_prefix(name))?;
            line.split_whitespace().next()?.parse::<f64>().ok()
        };
        // Linux says it itself. For the others Nova asks, as it does for the page that shows what takes the computer.
        let programs = (nova_host::Limits::default().programs)();
        let mine = programs.iter().find(|it| it.id == self.pid).map_or(0.0, |it| it.bytes as f64 / 1e6);
        println!(
            "| {what} | {:.2} | {:+.2} | {:.1} | {:.2} | {:.1} | {:.0} | {:.0} | {} |",
            all[0],
            all[0] - self.last,
            all[1],
            all[2],
            all[3],
            of("RssAnon:").map_or(mine, |it| it / 1e3),
            of("Threads:").unwrap_or_default(),
            children(self.pid, &programs)
        );
        self.last = all[0];
    }
}

/// A window that takes whatever comes, and keeps nothing.
fn beside(folder: &Path, open: Vec<ThingId>) -> tokio::task::JoinHandle<()> {
    let folder = folder.to_owned();
    tokio::spawn(async move {
        let mut it = Raw::open(&folder).await;
        it.say(&Up::Watch { since: None });
        for thing in open {
            it.say(&Up::Open { thing, since: None, last: 100 });
        }
        loop {
            if tokio::time::timeout(Duration::from_secs(3_600), it.hear()).await.is_err() {}
        }
    })
}

async fn day(w: &mut Window, folder: &Path, ids: &[ThingId], turns: usize, big: &str) {
    w.got.clear();
    for (n, some) in (0..turns).collect::<Vec<_>>().chunks(10).enumerate() {
        let mut all = vec![];
        // The agent that pretends reads all that it was ever told at each message. No real one is in the engine.
        _ = std::fs::write(folder.join("pretend.log"), "");
        for &turn in some {
            // The last place is one that comes again every day, the others rest between their turns.
            let thing = ids[LONG + turn * 7 % 400];
            if !w.items.contains_key(&thing) {
                w.look_at(thing).await;
            }
            let had = w.ends(thing).len();
            let steps = match turn % 10 {
                0 => format!(
                    "tool start {}",
                    json!({"name": format!("Helper {turn}"), "words": "run ls\nran ls => a b c\nsay Done with it."})
                ),
                1 => format!("ran make => {big}"),
                2 => "flood 20".into(),
                3 => "tool find {\"words\": \"copper letter\"}".into(),
                4 => format!("tool read {}", json!({"what": ids[0]})),
                5 => {
                    (0..20)
                        .map(|n| format!("prints cargo test => {}", words(n, 50 * (n + 1))))
                        .collect::<Vec<_>>()
                        .join("\n")
                        + "\nran cargo test => ok"
                }
                _ => format!(
                    "edit src/{n}.rs {n} {turn}\nthink {}\nrun ls {n}\nran ls {n} => {}\ntype 40\nsay {}",
                    words(n, 30),
                    words(n, 80),
                    words(n, 60)
                ),
            };
            w.say(thing, &steps).await;
            all.push((thing, had));
        }
        for (thing, had) in all {
            w.until("the end of a turn", |w| w.ends(thing).len() > had && !w.busy(thing)).await;
            // As a window does that shows what changed.
            let look = Get::Changes(changes::AskChanges::Look { thing, span: changes::Span::Folder });
            let had = w.got.len() + w.no.len();
            w.send(Up::Get { id: 90_000 + had as u64, get: look });
            w.until("what changed", |w| w.got.len() + w.no.len() > had).await;
        }
    }
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1).peekable();
    match args.peek().map(String::as_str) {
        Some("mcp") => return nova_mcp::program(args.skip(1)),
        Some("engine") => return engine(args.skip(1)),
        _ => {}
    }
    measure(args);
    ExitCode::SUCCESS
}

#[tokio::main]
async fn measure(args: impl Iterator<Item = String>) {
    let mut numbers = args.map(|it| it.parse::<usize>().unwrap());
    let mut number = |usual| numbers.next().unwrap_or(usual);
    let (days, turns, lines) = (number(3), number(200), number(40_000));
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path();
    let ids = fill(folder, lines);
    // `HELD_BY`: a program that starts it, as `heaptrack -o <file>`.
    let by = std::env::var("HELD_BY").unwrap_or_default();
    let start = || {
        let me = std::env::current_exe().unwrap().display().to_string();
        let mut words = by.split_whitespace().map(str::to_owned).chain([me]);
        let mut command = Command::new(words.next().unwrap());
        command.args(words).arg("engine").env("SHELL", "/bin/sh");
        Engine::launch(command, folder, &[])
    };
    let host = start();
    println!(
        "| When | asked, MB | since the line before | peak, MB | SQLite, MB | its peak, MB | resident, MB | threads | programs |"
    );
    println!("|---|---:|---:|---:|---:|---:|---:|---:|---:|");
    let mut count = Count { folder, pid: host.pid(), last: 0.0 };
    let rest = Duration::from_secs(12);
    // It is there when it answers.
    drop(Raw::open(folder).await);
    tokio::time::sleep(rest).await;
    count.row("at rest, no window").await;
    let mut w = Window::open(folder);
    w.until("every row", |w| w.things.len() > SESSIONS).await;
    count.row("a window has the list").await;
    w.look_at(ids[0]).await;
    count.row("it opens a long talk").await;
    let others: Vec<_> = (0..3).map(|n| beside(folder, ids[..=n].to_vec())).collect();
    w.wait(3_000).await;
    count.row("and three more windows").await;
    let mut asks = 0;
    let mut ask = |get| {
        asks += 1;
        Up::Get { id: asks, get }
    };
    for before in (0..ITEMS as u64).rev().step_by(500).take(20) {
        w.send(ask(Get::Older { thing: ids[0], before, count: 500, light: false }));
    }
    w.until("the older ones", |w| w.got.len() == 20).await;
    count.row("10,000 older items of it are read").await;
    for n in 0..10 {
        w.send(ask(Get::Find { text: words(n, 3), count: 50 }));
    }
    w.until("found", |w| w.got.len() == 30).await;
    count.row("ten searches").await;
    let look = brain::Look { count: 200, ..brain::Look::default() };
    for _ in 0..5 {
        w.send(ask(Get::Inbox(brain::AskBrain::Look(look.clone()))));
    }
    w.until("the inbox", |w| w.got.len() == 35).await;
    count.row("the Inbox is looked at").await;
    w.got.clear();
    w.wait(rest.as_millis() as u64).await;
    count.row("then it rests").await;
    let big = words(7, 60_000);
    for n in 1..=days {
        day(&mut w, folder, &ids, turns, &big).await;
        count.row(&format!("day {n}: {turns} turns")).await;
        w.wait(rest.as_millis() as u64).await;
        count.row("then it rests").await;
    }
    others.iter().for_each(|it| it.abort());
    drop(w);
    tokio::time::sleep(rest).await;
    count.row("all windows are closed").await;
    if by.is_empty() {
        // The first start put every talk into the Inbox. This is every other one.
        drop(host);
        let host = start();
        count.pid = host.pid();
        drop(Raw::open(folder).await);
        tokio::time::sleep(rest).await;
        count.row("started again").await;
        let mut w = Window::open(folder);
        w.until("every row", |w| w.things.len() > SESSIONS).await;
        w.look_at(ids[0]).await;
        w.ok(Act::Delete { id: ids[0] }).await;
        w.wait(rest.as_millis() as u64).await;
        count.row("a long talk is deleted").await;
    } else {
        // Ended by hand and not with force, so that whoever counts can write it down.
        let id = std::fs::read_to_string(folder.join("pid")).unwrap();
        let _ = Command::new("kill").args(["-TERM", &id]).status();
        tokio::time::sleep(Duration::from_secs(20)).await;
    }
}
