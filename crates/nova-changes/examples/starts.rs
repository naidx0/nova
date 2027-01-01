//! How often git starts for what Nova does in a folder, and how long that takes. Only what every version since 0.0.10 has is used
//! here, so that this one file measures any of them (`starts.py --git`).
//!
//!     cargo run --release --example starts -- count          each start by its name
//!     cargo run --release --example starts -- time [rounds]  milliseconds, one line for each time
//!     cargo run --release --example starts -- where [rounds] when each git of each step began and ended, in ms after its begin
//!
//! Git writes down each of its processes itself, also those that it starts on its own. That takes time, so nothing is counted while
//! the time is taken. A start through the `git` that Git for Windows puts into the path is two processes there, and counts as one.
#![allow(clippy::unwrap_used)]

use nova_changes::{Book, Shelf, Tools, find};
use nova_model::{RunId, ThingId, changes::Span};
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

pub const PLACES: [&str; 5] = ["a repository", "one inside another", "a worktree", "with text=auto", "no repository"];

fn git(at: &Path, args: &[&str]) -> String {
    let who = ["-c", "user.name=Kim", "-c", "user.email=kim@example.com", "-c", "protocol.file.allow=always"];
    let said = Command::new(find("git").unwrap()).current_dir(at).args(who).args(args).output().unwrap();
    assert!(said.status.success(), "{args:?}: {}", String::from_utf8_lossy(&said.stderr));
    String::from_utf8(said.stdout).unwrap()
}

pub fn write(root: &Path, path: &str, text: &str) {
    let to = root.join(path);
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    fs::write(to, text).unwrap();
}

/// Every branch of this repository is as it was an hour ago.
pub fn settles(root: &Path) {
    let dirs = git(root, &["rev-parse", "--git-dir", "--git-common-dir"]);
    let mut left: Vec<_> =
        dirs.lines().flat_map(|it| ["packed-refs", "refs"].map(|name| root.join(it).join(name))).collect();
    while let Some(it) = left.pop() {
        if it.is_dir() {
            left.extend(fs::read_dir(it).unwrap().map(|it| it.unwrap().path()));
        } else if let Ok(file) = fs::File::options().write(true).open(it) {
            file.set_modified(SystemTime::now() - Duration::from_secs(3_600)).unwrap();
        }
    }
}

/// A project as most are: it came from somewhere, somebody works in a branch of their own, and two commits were not sent yet.
pub fn place(room: &Path, which: &str) -> PathBuf {
    let from = room.join("from");
    fs::create_dir_all(&from).unwrap();
    for n in 0..300 {
        write(&from, &format!("src/{}/{n}.txt", n % 20), &format!("line {n}\n").repeat(20));
    }
    if which == "no repository" {
        return from;
    }
    if which == "with text=auto" {
        write(&from, ".gitattributes", "* text=auto\n");
    }
    git(&from, &["init", "-q", "-b", "main"]);
    git(&from, &["add", "-A"]);
    git(&from, &["commit", "-qm", "First"]);
    let source = from.to_string_lossy().into_owned();
    let root = match which {
        "one inside another" => {
            let outer = room.join("outer");
            fs::create_dir(&outer).unwrap();
            git(&outer, &["init", "-q", "-b", "main"]);
            git(&outer, &["submodule", "--quiet", "add", &source, "inner"]);
            git(&outer, &["commit", "-qm", "Outer"]);
            outer.join("inner")
        }
        _ => {
            git(room, &["clone", "-q", &source, "shop"]);
            room.join("shop")
        }
    };
    let root = if which == "a worktree" {
        let second = room.join("second").to_string_lossy().into_owned();
        git(&root, &["worktree", "add", "-q", "-b", "pay", &second]);
        room.join("second")
    } else {
        git(&root, &["switch", "-q", "-c", "pay"]);
        root
    };
    git(&root, &["config", "user.name", "Kim"]);
    git(&root, &["config", "user.email", "kim@example.com"]);
    for n in ["one", "two"] {
        write(&root, &format!("{n}.txt"), n);
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-qm", n]);
    }
    settles(&root);
    root
}

struct Here {
    /// Where git writes down what it starts. Nothing while the time is taken.
    calls: Option<PathBuf>,
    round: usize,
    which: &'static str,
    /// When each of them began and ended, and not how many there were.
    when: bool,
    /// Two seconds pass after the project was opened.
    rests: bool,
}

/// Milliseconds since midnight, of a time as git writes it.
fn clock(it: &str) -> Option<f64> {
    let (_, it) = it.trim_end_matches('Z').split_once('T')?;
    Some(it.split(':').filter_map(|it| it.parse::<f64>().ok()).fold(0.0, |all, it| all * 60.0 + it) * 1000.0)
}

impl Here {
    fn does<T>(&self, what: &str, f: impl FnOnce() -> T) -> T {
        let Some(calls) = &self.calls else {
            let began = Instant::now();
            let done = f();
            let ms = began.elapsed().as_secs_f64() * 1000.0;
            println!("{}\t{what}\t{}\t{ms:.2}", self.which, self.round);
            return done;
        };
        fs::create_dir_all(calls).unwrap();
        // Safety: nothing else runs in this program.
        unsafe { env::set_var("GIT_TRACE2_EVENT", calls) };
        let began =
            SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs_f64() * 1000.0 % 86_400_000.0;
        let done = f();
        let ended =
            SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs_f64() * 1000.0 % 86_400_000.0;
        unsafe { env::remove_var("GIT_TRACE2_EVENT") };
        if self.when {
            let mut all = vec![];
            for file in fs::read_dir(calls).unwrap().map(|it| it.unwrap().path()) {
                let text = fs::read_to_string(file).unwrap();
                let events: Vec<serde_json::Value> =
                    text.lines().filter_map(|it| serde_json::from_str(it).ok()).collect();
                let at = |it: &serde_json::Value| clock(it["time"].as_str()?);
                let words = events.iter().find(|it| it["event"] == "start").map(|it| it["argv"].to_string());
                let name = events.iter().find_map(|it| it["name"].as_str().filter(|_| it["event"] == "cmd_name"));
                let (Some(first), Some(last)) = (events.first().and_then(at), events.last().and_then(at)) else {
                    continue;
                };
                // The parts of it that git itself names, each with how long it took.
                let parts: Vec<_> = events
                    .iter()
                    .filter(|it| it["event"] == "region_leave")
                    .map(|it| {
                        format!(
                            "{}/{} {:.1}",
                            it["category"].as_str().unwrap_or(""),
                            it["label"].as_str().unwrap_or(""),
                            it["t_rel"].as_f64().unwrap_or(0.0) * 1000.0
                        )
                    })
                    .collect();
                all.push((
                    first - began,
                    last - began,
                    name.unwrap_or("?").to_owned(),
                    parts.join("; "),
                    words.unwrap_or_default(),
                ));
            }
            all.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (n, (from, to, name, parts, words)) in all.into_iter().enumerate() {
                println!("{}\t{what}\t{}\t{n} {name}\t{from:.2}\t{to:.2}\t{parts}\t{words}", self.which, self.round);
            }
            println!("{}\t{what}\t{}\tall of it\t0\t{:.2}\t\t", self.which, self.round, ended - began);
            fs::remove_dir_all(calls).unwrap();
            return done;
        }
        let (mut starts, mut own, mut names) = (0, 0, BTreeMap::<String, usize>::new());
        for file in fs::read_dir(calls).unwrap().map(|it| it.unwrap().path()) {
            let text = fs::read_to_string(file).unwrap();
            let start = text.lines().find(|it| it.contains(r#""event":"start""#)).unwrap_or_default();
            let it: serde_json::Value = serde_json::from_str(start).unwrap_or_default();
            // One that git itself started has the name of that one before its own.
            if it["sid"].as_str().is_some_and(|it| it.contains('/')) {
                own += 1;
                continue;
            }
            let words = it["argv"].as_array().cloned().unwrap_or_default();
            let mut words = words.iter().filter_map(|it| it.as_str()).skip(1);
            let mut name = words.next().unwrap_or_default();
            while name.starts_with('-') {
                let skips = usize::from(name == "-c");
                name = words.nth(skips).unwrap_or_default();
            }
            starts += 1;
            *names.entry(name.into()).or_default() += 1;
        }
        fs::remove_dir_all(calls).unwrap();
        let mut names: Vec<_> = names.into_iter().collect();
        names.sort_by_key(|it| std::cmp::Reverse(it.1));
        let names: Vec<_> = names.iter().map(|(name, n)| format!("{name} {n}")).collect();
        println!("{}\t{what}\t{starts}\t{own}\t{}", self.which, names.join(", "));
        done
    }

    fn turn(&self, what: &str, book: &Arc<Book>, thing: ThingId, says: bool, files: &[(String, String)]) {
        let run = RunId::new();
        self.does(what, || {
            book.begins(thing, run).unwrap();
            for (path, text) in files {
                write(&book.root, path, text);
                if says {
                    book.step(run, None, Some(&book.root.join(path)), "Because").unwrap();
                }
            }
            book.ends(run).unwrap();
        });
    }

    fn all(&self) {
        let room = tempfile::tempdir().unwrap();
        let root = place(room.path(), self.which);
        let home = room.path().join("nova");
        let shelf = Shelf::new(home, || Some(Tools { git: find("git").unwrap(), gh: None }));
        let thing = ThingId::new();
        let book = self.does("a project is opened", || {
            let book = shelf.book(&root).unwrap();
            book.look_ahead();
            book
        });
        // What was just written still goes to the disk. Between that and the first message of a person lie seconds.
        if self.rests {
            std::thread::sleep(Duration::from_secs(2));
        }

        let (first, last) = (vec![("src/1/1.txt".to_owned(), "changed\n".to_owned())], self.round);
        if self.calls.is_some() && !self.when {
            self.turn("the first turn, 1 file", &book, thing, true, &first);
        } else {
            let run = RunId::new();
            book.begins(thing, run).unwrap();
            write(&book.root, "src/1/1.txt", "changed\n");
            book.step(run, None, Some(&book.root.join("src/1/1.txt")), "Because").unwrap();
            book.ends(run).unwrap();
        }
        let many = |from: usize, word: &str| -> Vec<(String, String)> {
            (from..from + 20)
                .map(|n| {
                    (format!("src/{}/{n}.txt", n % 20), format!("{word} {last}\n{}", format!("line {n}\n").repeat(20)))
                })
                .collect()
        };
        self.turn("a turn that changes nothing", &book, thing, true, &[]);
        self.turn("a turn that changes 1 file", &book, thing, true, &many(40, "one")[..1]);
        self.turn("a turn that makes 1 file", &book, thing, true, &[("src/new.txt".into(), "new\n".into())]);
        self.turn("a turn that changes 20 files", &book, thing, true, &many(60, "twenty"));
        self.turn("a command changes 20 files", &book, thing, false, &many(100, "command"));
        self.does("the first look at the changes", || book.look(thing, Span::Folder, "").unwrap());
        self.does("another look, nothing is new", || book.look(thing, Span::Folder, "").unwrap());
        write(&root, "src/2/2.txt", "once more\n");
        self.does("a look after 1 file changed", || book.look(thing, Span::Folder, "").unwrap());
        self.does("a look at the last turn", || book.look(thing, Span::Last, "").unwrap());
    }
}

fn main() {
    let room = tempfile::tempdir().unwrap();
    let settings = room.path().join("settings");
    fs::write(&settings, "").unwrap();
    // This computer's own settings are not what is measured.
    unsafe { env::set_var("GIT_CONFIG_GLOBAL", &settings) };
    unsafe { env::set_var("GIT_CONFIG_NOSYSTEM", "1") };
    let words: Vec<String> = env::args().skip(1).collect();
    let when = words.first().is_some_and(|it| it == "where");
    let counts = when || words.first().is_none_or(|it| it == "count");
    let rounds = words.get(1).map_or(1, |it| it.parse().unwrap());
    let only = words.get(2).map_or("", |it| it);
    let rests = words.get(3).is_some_and(|it| it == "rests");
    for round in 0..rounds {
        for which in PLACES.into_iter().filter(|it| it.starts_with(only)) {
            Here { calls: counts.then(|| room.path().join("calls")), round, which, when, rests }.all();
        }
    }
}
