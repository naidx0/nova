//! The desk as the window of the real `nova-host --pretend`. Both programs are killed at random while the person types
//! and sends the whole time. Nothing typed is lost, nothing is sent twice.
//!
//! `cargo test -p nova-desk --test real -- --nocapture`. `NOVA_KILLS` and `NOVA_SEED` choose how long and which.
#![cfg(not(target_arch = "wasm32"))]
#![allow(clippy::unwrap_used)]

#[path = "../examples/window.rs"]
mod window;
use crate::world;

use nova_desk::{Arrived, Desk, Is, Need, Out, Reach, View};
use nova_link::{Local, connect};
use nova_model::{Down, Mark, MemoryId, ThingId, Up};
use std::{
    collections::{BTreeMap, HashMap},
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    time::{Duration, Instant},
};
use tokio::sync::mpsc::{Receiver, UnboundedSender};
use window::Window;
use world::Rng;

/// The built programs, a copy for this test alone. Cargo makes them if they are not there; it does nothing when they are.
fn programs() -> (PathBuf, PathBuf) {
    // It goes with the thread of the test.
    thread_local!(static OWN: tempfile::TempDir = tempfile::tempdir().unwrap());
    let mut cargo = Command::new(env!("CARGO"));
    // Keep the workspace feature set so a full test run can reuse its own build.
    cargo.args(["build", "-q", "--workspace", "--bin", "nova-host", "--example", "desk-window"]);
    // ring watches these even before Cargo sets them for its own build script.
    // Inheriting the test package here makes every nested build recompile ring and its users.
    for name in [
        "CARGO_MANIFEST_DIR",
        "CARGO_PKG_NAME",
        "CARGO_PKG_VERSION_MAJOR",
        "CARGO_PKG_VERSION_MINOR",
        "CARGO_PKG_VERSION_PATCH",
        "CARGO_PKG_VERSION_PRE",
    ] {
        cargo.env_remove(name);
    }
    if !cfg!(debug_assertions) {
        cargo.arg("--release");
    }
    assert!(cargo.status().unwrap().success());
    let target = std::env::var("CARGO_TARGET_DIR").map_or(Path::new("../../target").into(), PathBuf::from);
    let built = target.join(if cfg!(debug_assertions) { "debug" } else { "release" });
    let name = |n: &str| format!("{n}{}", std::env::consts::EXE_SUFFIX);
    // Another build beside this one takes a program away for a moment and puts it there again.
    let own = |from: PathBuf| {
        let (to, end) =
            (OWN.with(|it| it.path().join(from.file_name().unwrap())), Instant::now() + Duration::from_secs(20));
        while let Err(e) = std::fs::copy(&from, &to) {
            assert!(Instant::now() < end, "{}: {e}", from.display());
            std::thread::sleep(Duration::from_millis(50));
        }
        to
    };
    (own(built.join(name("nova-host"))), own(built.join("examples").join(name("desk-window"))))
}

/// A program that is ended the hard way when it is not needed any more.
struct Program(Child);

impl Program {
    fn kill(&mut self) {
        let _ = self.0.kill();
        self.0.wait().unwrap();
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        self.kill();
    }
}

fn host(program: &Path, folder: &Path) -> Program {
    Program(Command::new(program).arg(folder).arg("--pretend").stderr(Stdio::null()).spawn().unwrap())
}

struct Typist {
    program: Program,
    says: ChildStdin,
    hears: BufReader<ChildStdout>,
    count: usize,
}

impl Typist {
    fn start(program: &Path, host: &Path, own: &Path) -> Self {
        let mut child = Command::new(program);
        child.arg(host).arg(own).stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = child.spawn().unwrap();
        let (says, hears) = (child.stdin.take().unwrap(), BufReader::new(child.stdout.take().unwrap()));
        Self { program: Program(child), says, hears, count: 0 }
    }

    /// Without waiting for the answer.
    fn throw(&mut self, what: &str) {
        self.count += 1;
        writeln!(self.says, "{} {what}", self.count).unwrap();
        self.says.flush().unwrap();
    }

    /// The thread in front and what is in its box, once it is done and kept.
    fn does(&mut self, what: &str) -> Option<(ThingId, String)> {
        self.throw(what);
        loop {
            let mut line = String::new();
            assert!(self.hears.read_line(&mut line).unwrap() > 0, "the window ended by itself");
            let mut parts = line.trim_end_matches(['\r', '\n']).splitn(3, ' ');
            if parts.next() == Some(&self.count.to_string()) {
                return Some((parts.next()?.parse().ok()?, parts.next()?.into()));
            }
        }
    }
}

fn number(name: &str, usual: u64) -> u64 {
    std::env::var(name).ok().and_then(|n| n.parse().ok()).unwrap_or(usual)
}

/// Everything there is, at the left and in tabs.
fn everything(w: &Window) -> Vec<ThingId> {
    let open = w.desk.tabs().into_iter().flat_map(|t| if t.inside.is_empty() { vec![t.main] } else { t.inside });
    let open = open.filter_map(|v| if let View::Thing(t) = v { Some(t) } else { None });
    open.chain(w.desk.threads().iter().chain(w.desk.settled()).copied()).collect()
}

#[tokio::test]
async fn both_killed_at_random_nothing_typed_is_lost_or_sent_twice() {
    let (kills, seed) = (number("NOVA_KILLS", 100) as usize, number("NOVA_SEED", 1));
    let (host_exe, window_exe) = programs();
    let (folder, own) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut rng = Rng(seed);
    let mut engine = host(&host_exe, folder.path());
    let mut typist = Typist::start(&window_exe, folder.path(), own.path());
    // What the window said it has: every message that was sent, and the last draft of each thread.
    let mut sent: Vec<String> = vec![];
    // Sent, and killed before the window could answer: it is either sent or still in the box.
    let mut unsure: Vec<(ThingId, String)> = vec![];
    let mut drafts: HashMap<ThingId, String> = HashMap::new();
    let (mut hosts, mut windows, mut typed, mut back) = (0, 0, 0, 0);
    for round in 0..kills {
        if rng.one_in(3) {
            typist.does(if rng.one_in(3) { "split" } else { "new" });
        } else {
            typist.does(&format!("go {}", rng.to(1000)));
        }
        // Before typing over it: what the killed window was told to send is in the box still, or it went out.
        if let Some((thing, text)) = typist.does("")
            && let Some(at) = unsure.iter().position(|(t, _)| *t == thing)
        {
            let (_, was) = unsure.remove(at);
            if text == was { back += 1 } else { sent.push(was) }
        }
        // A turn of a moment, so that kills find it at work and messages wait behind it.
        let text = format!("say m{round}.\\ntype {}", rng.to(40));
        for end in [4, text.len() - 1, text.len()] {
            typed += 1;
            if let Some((thing, there)) = typist.does(&format!("type {}", &text[..end])) {
                assert_eq!(there, text[..end]);
                drafts.insert(thing, text[..end].replace("\\n", "\n"));
            }
        }
        let front = typist.does("").map(|(thing, _)| thing);
        let sends = !rng.one_in(4) && front.is_some();
        let early = rng.one_in(3);
        if let Some(thing) = front.filter(|_| sends && early) {
            typist.throw("send");
            unsure.push((thing, text.clone()));
            drafts.remove(&thing);
        } else if sends {
            typist.does("send");
            sent.push(text.clone());
            drafts.remove(&front.unwrap());
        }
        // Right after Enter: while it is written down, on its way, or taken and not yet answered.
        let while_it_goes = sends && early;
        tokio::time::sleep(Duration::from_millis(rng.to(if while_it_goes { 12 } else { 60 }) as u64)).await;
        if rng.one_in(2) || while_it_goes {
            windows += 1;
            typist.program.kill();
            typist = Typist::start(&window_exe, folder.path(), own.path());
        }
        if rng.one_in(2) {
            hosts += 1;
            engine.kill();
            // Away for a while, sometimes.
            tokio::time::sleep(Duration::from_millis(if rng.one_in(4) { 300 } else { 0 })).await;
            engine = host(&host_exe, folder.path());
        }
    }
    typist.program.kill();
    let mut unsure: Vec<String> = unsure.into_iter().map(|(_, text)| text).collect();
    for text in sent.iter_mut().chain(&mut unsure) {
        *text = text.replace("\\n", "\n");
    }

    // The last window looks at everything.
    let mut w = Window::open(folder.path(), own.path()).unwrap();
    let end = Instant::now() + Duration::from_secs(40);
    let mut looked = 0;
    let mut rows: BTreeMap<String, Vec<String>> = BTreeMap::new();
    loop {
        w.act().unwrap();
        let things = everything(&w);
        let busy = |t: &ThingId| w.desk.thing(*t).is_none_or(|t| matches!(t.mark, Mark::Working { .. } | Mark::Asks));
        let here = w.desk.computers().iter().all(|c| c.reach == Reach::Here);
        // At rest: look through the threads one by one.
        if here && !things.iter().any(busy) && !things.is_empty() {
            if looked == things.len() {
                break;
            }
            w.desk.go(View::Thing(things[looked]));
            w.act().unwrap();
            let around = w.desk.around(things[looked]);
            if around.loaded && !around.older {
                for at in 0..w.desk.rows(things[looked]) {
                    if let Is::Said(m) = w.desk.row(things[looked], at).unwrap().is {
                        rows.entry(m.text.into()).or_default().push(m.note.unwrap_or("taken".into()));
                    }
                }
                looked += 1;
                continue;
            }
        } else {
            looked = 0;
            rows.clear();
        }
        let left = end.saturating_duration_since(Instant::now());
        let more = tokio::time::timeout(left, w.hear()).await;
        assert!(more.unwrap_or(false), "it never came to rest: {:?} {rows:?}", w.desk.computers());
    }

    // All of it was typed in one place, so there is one project.
    assert_eq!(w.desk.projects().len(), 1, "{:?}", w.desk.projects());

    let log = std::fs::read_to_string(folder.path().join("pretend.log")).unwrap_or_default();
    let line = |text: &str| text.replace('\n', " / ");
    let told = |text: &str| {
        log.lines().filter(|l| *l == format!("say {}", line(text)) || *l == format!("steer {}", line(text))).count()
    };
    // On its way as an engine ended: it went along with what Nova said about that.
    let along = |text: &str| {
        let went =
            |l: &&str| l.starts_with("say Nova ended in the middle") && l.contains(&format!(" / {} / ", line(text)));
        log.lines().filter(went).count()
    };
    let mut ways: BTreeMap<String, usize> = BTreeMap::new();
    let mut check = |text: &String, sure: bool, drafts: &[String]| {
        let notes = rows.get(text).cloned().unwrap_or_default();
        let waits = drafts.iter().filter(|d| *d == text).count();
        assert!(notes.len() <= 1, "{text} is there {} times", notes.len());
        assert_eq!(notes.len() + waits, 1, "{text} is lost, or there as a message and as a draft");
        assert!(!sure || notes.len() == 1, "{text} was sent and is a draft again");
        let Some(note) = notes.first() else { return *ways.entry("still in the box".into()).or_default() += 1 };
        match (&**note, told(text)) {
            ("taken" | "Added to this turn", 0 | 1) if along(text) == 1 => {}
            ("taken" | "Added to this turn", 1) | ("Not sent", 0) | ("May not have been sent", 0 | 1) => {}
            (note, times) => panic!("{text}: \"{note}\", and the agent was told {times} times"),
        }
        *ways.entry(format!("{note}, told {}", told(text))).or_default() += 1;
    };
    let mut boxes: Vec<String> = vec![];
    for file in std::fs::read_dir(own.path()).unwrap() {
        let name = file.unwrap().file_name().to_string_lossy().into_owned();
        if let Some(thing) = name.strip_prefix("slip-").and_then(|n| n.parse().ok()) {
            boxes.push(w.desk.paper(thing).text.into());
        }
    }
    sent.iter().for_each(|text| check(text, true, &boxes));
    unsure.iter().for_each(|text| check(text, false, &boxes));
    for (thing, text) in &drafts {
        let there = w.desk.paper(*thing).text;
        assert_eq!(there, text, "the draft of {thing}");
    }
    let stray = w.desk.needs().iter().filter(|n| matches!(n, Need::Typed(_))).count();
    println!(
        "seed {seed}: typed {typed} times, {} messages, {} drafts ({stray} without a tab), {back} still in the box after a kill; host killed {hosts} times, window {windows}\n{ways:?}",
        sent.len() + unsure.len(),
        drafts.len()
    );
}

/// One window over the engines of several computers.
struct Over {
    desk: Desk,
    lines: Vec<(UnboundedSender<Up>, Receiver<Down>)>,
}

impl Over {
    fn open(folders: &[&Path], luck: u8) -> Self {
        let mut desk = Desk::open([], window::now(), [luck; 16]);
        let link = |(at, folder): (usize, &&Path)| {
            desk.link(&at.to_string());
            connect(Local::of(folder).unwrap(), "a window over all of them")
        };
        let lines = folders.iter().enumerate().map(link).collect();
        Self { desk, lines }
    }

    async fn until(&mut self, what: &str, is: impl Fn(&Desk) -> bool) {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            self.desk.time(window::now());
            for out in self.desk.take() {
                if let Out::Say { road, up } = out {
                    self.lines[road.parse::<usize>().unwrap()].0.send(up).unwrap();
                }
            }
            if is(&self.desk) {
                return;
            }
            assert!(
                Instant::now() < end,
                "{what}: {:?} {:?} {:?} {:?}",
                self.desk.memories(),
                self.desk.library(),
                self.desk.computers(),
                self.desk.front().thing().map(|it| (0..self.desk.rows(it))
                    .map(|at| format!("{:?}", self.desk.row(it, at)))
                    .collect::<Vec<_>>())
            );
            for (at, (_, line)) in self.lines.iter_mut().enumerate() {
                while let Ok(down) = line.try_recv() {
                    self.desk.hear(&at.to_string(), down);
                }
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}

fn known(desk: &Desk) -> Vec<(MemoryId, String)> {
    let mut all: Vec<_> = desk.memories().iter().map(|it| (it.id, it.text.clone())).collect();
    all.sort();
    all
}

fn everywhere(desk: &Desk) -> bool {
    desk.memories().iter().all(|it| desk.unheard(it).is_empty())
}

#[tokio::test]
async fn what_i_say_about_me_on_one_computer_is_known_on_the_other_when_it_is_back() {
    let (engine, _) = programs();
    let folders = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    let folders = [folders[0].path(), folders[1].path()];
    let mut engines = folders.map(|folder| host(&engine, folder));
    let here = |count: usize| move |d: &Desk| d.computers().iter().filter(|c| c.reach == Reach::Here).count() == count;
    // Said on each of them before they ever met, in the same words.
    for (at, folder) in (1..).zip(folders) {
        let mut alone = Over::open(&[folder], at);
        alone.until("it is here", here(1)).await;
        alone.desk.remember(0, "Never work on Sundays.", None);
        let kept = |d: &Desk| d.memories().iter().any(|it| it.rev > 0);
        alone.until("it is kept", kept).await;
    }
    let mut w = Over::open(&folders, 3);
    w.until("both are here", here(2)).await;
    w.until("one line for what is said twice", |d| known(d).len() == 1 && everywhere(d)).await;
    let sundays = known(&w.desk)[0].0;
    let english = w.desk.remember(0, "Answer me in English.", None);
    w.until("both know it", |d| known(d).len() == 2 && everywhere(d)).await;

    let before = w.desk.memory_of(english).unwrap().changed;
    // One of them is off while I change my mind.
    engines[1].kill();
    w.until("it is off", here(1)).await;
    w.desk.reword(english, "Answer me in German.");
    w.desk.forget_memory(sundays);
    let german = vec![(english, "Answer me in German.".to_owned())];
    let kept = |d: &Desk| known(d) == german && d.memories()[0].rev > 0 && !everywhere(d);
    w.until("the other one does not know it yet", kept).await;
    engines[1] = host(&engine, folders[1]);
    w.until("it hears of it", |d| here(2)(d) && known(d) == german && everywhere(d)).await;

    // Each engine by itself, to a window that knows nothing.
    for (at, folder) in (4..).zip(folders) {
        let mut alone = Over::open(&[folder], at);
        alone.until("it says so itself", |d| known(d) == german).await;
        assert!(alone.desk.memory_of(english).unwrap().changed > before, "the edit advanced its time");
    }
}

/// A new session there, until it is done. Gives all that stands in it.
async fn says(w: &mut Over, computer: usize, words: &str) -> String {
    w.desk.new_tab(nova_desk::Strip::Agent);
    let thing = w.desk.front().thing().unwrap();
    w.desk.choose_computer(thing, computer);
    w.desk.typed(thing, words);
    w.desk.send(thing, None);
    let over = |d: &Desk| d.thing(thing).is_some_and(|it| it.rev > 0 && !it.busy() && d.rows(thing) > 1);
    w.until(words, over).await;
    (0..w.desk.rows(thing)).map(|at| format!("{:?}\n", w.desk.row(thing, at))).collect()
}

/// One window is disconnected. Another chooses a new model there before the first sends its next message.
#[tokio::test]
async fn remote_follow_up_a_reconnecting_window_does_not_change_the_desktops_model() {
    let (engine, _) = programs();
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _engine = host(&engine, at);
    let mut client = Over::open(&[at], 1);
    client.until("connected", |d| d.agents_at(0).is_some_and(|all| !all.is_empty())).await;
    says(&mut client, 0, "say First").await;
    let t = client.desk.front().thing().unwrap();
    let old = client.desk.pick_of(t).unwrap();
    let new = nova_model::Pick { model: Some("another".into()), ..old.clone() };
    let answered = |d: &Desk, word: &str| {
        d.thing(t).is_some_and(|it| !it.busy())
            && (0..d.rows(t))
                .any(|i| matches!(d.row(t, i).map(|r| r.is), Some(Is::Words { text, live: false }) if text == word))
    };
    client.lines.clear();
    client.desk.hear("0", Down::Bye { words: "Disconnected".into() });
    let mut desktop = Over::open(&[at], 2);
    desktop.until("original model", |d| d.pick_of(t).as_ref() == Some(&old) && d.thing(t).is_some()).await;
    desktop.desk.go(View::Thing(t));
    desktop.desk.pick(t, new.clone());
    desktop.desk.typed(t, "say Changed");
    desktop.desk.send(t, None);
    desktop.until("new model answered", |d| answered(d, "Changed")).await;
    assert_eq!(desktop.desk.pick_of(t), Some(new.clone()));
    assert_eq!(client.desk.pick_of(t), Some(old.clone()));
    client.desk.typed(t, "say Followed");
    client.desk.send(t, None);
    client.desk.link("0");
    client.lines.push(connect(Local::of(at).unwrap(), "reconnected"));
    client.until("reply on the client", |d| answered(d, "Followed")).await;
    desktop.until("reply on the desktop", |d| answered(d, "Followed")).await;
    assert_eq!(desktop.desk.pick_of(t), Some(new.clone()));
    assert_eq!(client.desk.pick_of(t), Some(new));
    client.desk.pick(t, old.clone());
    client.desk.typed(t, "say Chosen");
    client.desk.send(t, None);
    client.until("an explicit choice", |d| answered(d, "Chosen")).await;
    desktop.until("the choice arrived", |d| answered(d, "Chosen")).await;
    assert_eq!(desktop.desk.pick_of(t), Some(old));
}

/// An agent finds what was made on another computer of the person, and the window over both shows it once.
#[tokio::test]
async fn what_was_made_on_one_computer_agents_find_on_the_other() {
    let (engine, _) = programs();
    let folders = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    let folders = [folders[0].path(), folders[1].path()];
    let mut engines = folders.map(|folder| host(&engine, folder));
    let here = |count: usize| move |d: &Desk| d.computers().iter().filter(|c| c.reach == Reach::Here).count() == count;
    {
        let mut alone = Over::open(&[folders[0]], 1);
        alone.until("it is here", here(1)).await;
        says(&mut alone, 0, "quiet tea.md # Tea in winter\\n\nsay It is in tea.md.").await;
    }
    let mut w = Over::open(&folders, 3);
    w.until("both are here", here(2)).await;
    // The other one made something while both were there.
    says(&mut w, 0, "quiet cups.md # Cups\\n\nsay It is in cups.md.").await;
    let mut found = String::new();
    for _ in 0..8 {
        found = says(&mut w, 1, "tool find {\"words\": \"md\"}").await;
        if found.contains("cups.md") {
            break;
        }
    }
    assert!(
        found.contains("tea.md | document") && found.contains("Tea in winter") && found.contains(" | on "),
        "{found}"
    );
    w.desk.ask_library();
    w.until("each of them once", |d| d.library().len() == 2 && d.library().iter().all(|it| it.0 == 0)).await;
    // It is off, and still one sees what it has.
    engines[0].kill();
    w.until("it is off", here(1)).await;
    let mut late = Over::open(&folders[1..], 4);
    late.until("it is here", here(1)).await;
    late.desk.ask_library();
    late.until("what the other one has", |d| d.library().len() == 2 && d.library().iter().all(|it| it.1.on.is_some()))
        .await;
}

/// Hears what comes for a while.
async fn moment(w: &mut Over) {
    let end = Instant::now() + Duration::from_millis(200);
    w.until("a moment", |_| Instant::now() > end).await;
}

/// Written on one, cut off, written on both, also under the same name, both engines killed, and joined again: each thing is
/// there once on each computer, as it was written last, and none took the place of its namesake.
#[tokio::test]
async fn what_two_computers_made_while_they_were_apart_is_there_once_on_both() {
    let (engine, _) = programs();
    let folders = [tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()];
    let folders = [folders[0].path(), folders[1].path()];
    let mut engines = folders.map(|folder| host(&engine, folder));
    let here = |count: usize| move |d: &Desk| d.computers().iter().filter(|c| c.reach == Reach::Here).count() == count;
    let all = |d: &Desk| {
        let mut all: Vec<_> = d.library().iter().map(|(_, it)| format!("{} {}", it.name, it.line)).collect();
        all.sort();
        all
    };
    let mut w = Over::open(&folders, 1);
    w.until("both are here", here(2)).await;
    says(&mut w, 0, "quiet tea.md # Tea in winter\\n\nsay It is in tea.md.").await;
    let mut found = String::new();
    for _ in 0..8 {
        found = says(&mut w, 1, "tool find {\"words\": \"md\"}").await;
        if found.contains("Tea in winter") {
            break;
        }
    }
    assert!(found.contains("Tea in winter"), "{found}");
    // Nobody sees both of them any more.
    drop(w);
    for (at, (folder, more)) in (2..).zip(
        folders
            .into_iter()
            .zip([&["tea.md # Tea in spring", "cups.md # Cups"], &["tea.md # Tea of the other", "bread.md # Bread"]]),
    ) {
        let mut alone = Over::open(&[folder], at);
        alone.until("it is here", here(1)).await;
        for it in more {
            let name = it.split(' ').next().unwrap();
            says(&mut alone, 0, &format!("quiet {it}\\n\nsay It is in {name}.")).await;
        }
    }
    for (engine_of, folder) in engines.iter_mut().zip(folders) {
        engine_of.kill();
        *engine_of = host(&engine, folder);
    }
    let mut w = Over::open(&folders, 4);
    w.until("both are here again", here(2)).await;
    let whole = ["bread.md Bread", "cups.md Cups", "tea.md Tea in spring", "tea.md Tea of the other"];
    while all(&w.desk) != whole {
        w.desk.ask_library();
        w.until("each of them once", |d| all(d) == whole || d.library_due()).await;
    }
    // What went over is seen by asking each of them alone.
    for (at, folder) in (5..).zip(folders) {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let mut alone = Over::open(&[folder], at);
            alone.until("it is here", here(1)).await;
            alone.desk.ask_library();
            alone.until("what it has", Desk::knows_library).await;
            let its = all(&alone.desk);
            if its == whole {
                assert_eq!(alone.desk.library().iter().filter(|it| it.1.on.is_some()).count(), 2);
                break;
            }
            assert!(Instant::now() < end, "computer {at} has only {its:?}");
            // The window over both goes on carrying.
            moment(&mut w).await;
        }
    }
}

/// One session starts another, asks it something, and hears from it: each of it is one line where it was said and where it
/// was heard, and all of it is one list beside the session. All of it as the engine writes it down.
#[tokio::test]
async fn what_two_agents_say_is_one_line_in_both_talks_and_one_list_beside_them() {
    let (engine, _) = programs();
    let folder = tempfile::tempdir().unwrap();
    let _engine = host(&engine, folder.path());
    let mut w = Over::open(&[folder.path()], 1);
    w.until("it is here", |d| d.computers().iter().any(|c| c.reach == Reach::Here)).await;
    says(&mut w, 0, "tool start {\"words\": \"say The till is right.\", \"name\": \"Till\"}\nsay On it").await;
    let boss = w.desk.front().thing().unwrap();
    let lines = |d: &Desk, thing| -> Vec<(bool, ThingId, ThingId, String, Arrived)> {
        let rows = (0..d.rows(thing))
            .filter_map(|at| if let Is::Passed { all, .. } = d.row(thing, at)?.is { Some(all) } else { None });
        rows.flatten().map(|it| it.newest).map(|it| (it.answer, it.from, it.to, it.line.to_string(), it.is)).collect()
    };
    let last = |d: &Desk, thing, line: &str| {
        lines(d, thing).last().is_some_and(|it| it.0 && it.3 == line) && !d.thing(boss).unwrap().busy()
    };
    w.until("the answer to the order", |d| last(d, boss, "The till is right.")).await;
    let till = w.desk.things().find(|it| it.from == Some(boss)).unwrap().id;

    // It waits for this one within its turn, so the answer comes into the call and is no message of its own.
    w.desk.typed(boss, "tool say {\"to\": \"Till\", \"words\": \"say It is round.\", \"wait\": true}\nsay Asked");
    w.desk.send(boss, None);
    let asked = |d: &Desk| {
        !d.thing(boss).unwrap().busy()
            && (0..d.rows(boss)).any(|at| format!("{:?}", d.row(boss, at)).contains("\"Asked\""))
    };
    w.until("the answer to the question", asked).await;
    let folds: Vec<_> = (0..w.desk.rows(boss))
        .filter_map(|at| w.desk.row(boss, at))
        .filter(|it| matches!(it.is, Is::Fold { .. }))
        .map(|it| it.id)
        .collect();
    folds.into_iter().for_each(|id| w.desk.unfold(boss, id));
    let there = Arrived::There;
    let all = [
        (false, boss, till, "say The till is right.".to_owned(), there),
        (true, till, boss, "The till is right.".into(), there),
        (false, boss, till, "say It is round.".into(), there),
        (true, till, boss, "It is round.".into(), there),
    ];
    // The order itself is the row of the helper, and each later turn has one row for it.
    assert_eq!(lines(&w.desk, boss), all[1..3]);

    w.until("how many there are, before one follows them", |d| d.follows(boss) == "All 4 messages").await;
    // A press on an answer in the talk leads to the same words as one beside it.
    let answer = (0..w.desk.rows(boss))
        .filter_map(|at| {
            if let Is::Passed { all, .. } = w.desk.row(boss, at)?.is {
                all.into_iter().map(|it| it.newest).find(|it| it.answer).map(|it| it.place)
            } else {
                None
            }
        })
        .next()
        .unwrap();

    w.desk.follow_all(boss);
    w.until("all of it beside the session", |d| d.trace(boss).is_some_and(|it| it.many() == 4)).await;
    let trace = w.desk.trace(boss).unwrap();
    assert_eq!(
        trace.letters().map(|it| (it.answer, it.from, it.to, it.line.to_string(), it.is)).collect::<Vec<_>>(),
        all
    );
    assert!(answer.1.is_some() && trace.letters().any(|it| it.answer && it.place == answer), "{answer:?}");
    // A press on the last answer goes to the very words, in the talk of the one that said them.
    let place = trace.letters().last().unwrap().place;
    w.desk.go_to_letter(boss, place);
    w.until("the talk of the other one", |d| lines(d, till).len() == 1).await;
    assert_eq!((w.desk.front(), w.desk.came_by(till)), (View::Thing(till), Some(boss)));
    let words = (0..w.desk.rows(till))
        .filter_map(|at| w.desk.row(till, at))
        .find(|it| Some(it.id.item) == place.1)
        .expect("the place is in the talk");
    assert!(format!("{words:?}").contains("It is round."), "{words:?}");
    assert_eq!(lines(&w.desk, till), all[2..3]);
}

/// Two that one turn of a real session starts are one block in its talk, from the first moment until both are done.
#[tokio::test]
async fn two_that_one_turn_starts_are_one_block_until_both_are_done() {
    let (engine, _) = programs();
    let folder = tempfile::tempdir().unwrap();
    let _engine = host(&engine, folder.path());
    let mut w = Over::open(&[folder.path()], 1);
    w.until("it is here", |d| d.computers().iter().any(|c| c.reach == Reach::Here)).await;
    says(&mut w, 0, "tool start {\"words\": \"say The till is right.\", \"name\": \"Till\"}\ntool start {\"words\": \"say So are the prices.\", \"name\": \"Prices\"}\nsay On it").await;
    let boss = w.desk.front().thing().unwrap();
    let done = |d: &Desk| {
        let row = (0..d.rows(boss)).filter_map(|at| d.row(boss, at)).find(|it| matches!(it.is, Is::Job { .. }))?;
        let Is::Job { open, .. } = row.is else { return None };
        let job = d.job(boss, row.id, open);
        Some((
            job.name.split(", ").next().unwrap().to_owned(),
            // How long it took is another time in each run.
            if job.works() { job.says() } else { String::new() },
            job.crew.iter().map(|it| it.does.clone()).collect::<Vec<_>>(),
        ))
    };
    // Nobody is at it any more. The window folds it when nobody looks there, and then it is only the head.
    let head = ("2 helpers done".to_owned(), String::new(), vec![]);
    w.until("the block says that both are done", |d| done(d).is_some_and(|it| it.0 == head.0)).await;
    let id = (0..w.desk.rows(boss))
        .filter_map(|at| w.desk.row(boss, at))
        .find(|it| matches!(it.is, Is::Job { .. }))
        .unwrap()
        .id;
    w.desk.fold_block(boss, id);
    assert_eq!(done(&w.desk), Some(head.clone()));
    w.desk.unfold(boss, id);
    let all = (head.0, head.1, vec!["Till".to_owned(), "Prices".into()]);
    assert_eq!(done(&w.desk), Some(all));
    w.until("and how many messages there are", |d| d.follows(boss) == "All 4 messages").await;
}
