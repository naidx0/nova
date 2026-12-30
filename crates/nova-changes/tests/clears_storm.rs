//! The same storm twice: once Nova clears its store after every step, with all of it a month old, and once never. Whatever a
//! person can press or look at has the same answer in both.
//!
//! `NOVA_STORM=<seeds>x<steps>` makes it longer, `NOVA_SEED=<n>` runs one again.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_changes::{Book, Shelf};
use nova_model::{RunId, ThingId, changes::*};
use std::{
    fmt::{Debug, Write},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
};
use world::*;

struct Luck(u64);

impl Luck {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

/// Where the project lies.
#[derive(Clone, Copy, Debug)]
enum Lies {
    Repository,
    /// No git there at all.
    Plain,
    /// A second checkout, whose objects are in the first one.
    Worktree,
    /// Inside of another repository, that has its objects.
    Submodule,
    /// The person comes to it by a link.
    Linked,
    /// It has names of 64 letters.
    Long,
    /// Its book was written by the first Nova, which knew less.
    Older,
}

struct Storm {
    w: World,
    lies: Lies,
    root: PathBuf,
    shelf: Arc<Shelf>,
    luck: Luck,
    count: usize,
    runs: Vec<RunId>,
    copies: Vec<(PathBuf, ThingId)>,
    goal: Option<(PathBuf, String)>,
    made: usize,
    clears: bool,
    went: u64,
    said: Vec<String>,
}

impl Storm {
    fn new(lies: Lies, seed: u64, clears: bool) -> Self {
        let w = if matches!(lies, Lies::Plain) { World::plain() } else { World::new() };
        let room = w.room.path().to_owned();
        let place = |name: &str| room.join(name).to_string_lossy().into_owned();
        let root = match lies {
            Lies::Repository | Lies::Plain | Lies::Older => w.root.clone(),
            Lies::Worktree => {
                w.git(&["worktree", "add", "-q", "-b", "second", &place("second")]);
                room.join("second")
            }
            Lies::Submodule => {
                fs::create_dir(room.join("outer")).unwrap();
                run(&room.join("outer"), &["init", "-q"]);
                let from = w.root.to_string_lossy();
                let add = ["-c", "protocol.file.allow=always", "submodule", "add", "-q", &from, "inner"];
                run(&room.join("outer"), &add);
                room.join("outer/inner")
            }
            Lies::Linked => {
                #[cfg(unix)]
                std::os::unix::fs::symlink(&w.root, room.join("link")).unwrap();
                if cfg!(unix) { room.join("link") } else { w.root.clone() }
            }
            Lies::Long => {
                fs::create_dir(room.join("long")).unwrap();
                run(&room.join("long"), &["init", "-q", "--object-format=sha256"]);
                room.join("long")
            }
        };
        if !matches!(lies, Lies::Plain) {
            run(&root, &["config", "user.name", "Kim"]);
            run(&root, &["config", "user.email", "kim@example.com"]);
        }
        let shelf = Arc::new(shelf(&room.join("other"), None));
        let luck = Luck(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let (runs, copies, said) = (vec![], vec![], vec![]);
        let mut it =
            Self { w, lies, root, shelf, luck, count: 0, runs, copies, goal: None, made: 0, clears, went: 0, said };
        for path in ["a.txt", "src/deep/b.txt", "src/c.txt"] {
            let lines = (0..20).map(|_| it.line("old")).collect::<String>();
            it.write(&it.root.clone(), path, &lines);
        }
        if !matches!(lies, Lies::Plain) {
            it.commits("Start");
        }
        it
    }

    fn line(&mut self, who: &str) -> String {
        self.count += 1;
        format!("{who} {}\n", self.count)
    }

    fn write(&self, root: &Path, path: &str, text: &str) {
        let to = root.join(path);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::write(to, text).unwrap();
    }

    fn commits(&self, words: &str) {
        run(&self.root, &["add", "-A"]);
        run(&self.root, &["commit", "-q", "--allow-empty", "-m", words]);
    }

    fn book(&self) -> Arc<Book> {
        self.shelf.book(&self.root).unwrap()
    }

    /// Somebody changes, makes or removes a file there. Gives which one.
    fn edits(&mut self, root: &Path, who: &str) -> PathBuf {
        let path = ["a.txt", "src/deep/b.txt", "src/c.txt", "src/deep/new.txt", "d.txt"][self.luck.below(5)];
        let mut lines: Vec<String> =
            fs::read_to_string(root.join(path)).unwrap_or_default().split_inclusive('\n').map(str::to_owned).collect();
        if self.luck.below(12) == 0 && lines.len() > 1 {
            fs::remove_file(root.join(path)).unwrap();
            return root.join(path);
        }
        for _ in 0..1 + self.luck.below(3) {
            let (at, new) = (self.luck.below(lines.len()), self.line(who));
            if self.luck.below(2) == 0 && at < lines.len() { lines[at] = new } else { lines.insert(at, new) }
        }
        // Sometimes it is as it was before: git finds that it has it already.
        if self.luck.below(8) == 0 {
            lines = vec!["the same\n".into()];
        }
        self.write(root, path, &lines.concat());
        root.join(path)
    }

    /// What somebody was told, without what is another one in each run.
    fn says(&mut self, what: &str, it: &impl Debug) {
        let room = self.w.room.path().to_string_lossy();
        // As it is, as it is printed here, and as git says it.
        let rooms = [room.to_string(), room.replace('\\', "\\\\"), room.replace('\\', "/")];
        let text = rooms.iter().rev().fold(format!("{it:?}"), |text, room| text.replace(room, "ROOM"));
        let is_name = |it: &str| {
            let long = it.len() >= 32 && it.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
            long || it.len() == 13 && it.starts_with('1') && it.chars().all(|c| c.is_ascii_digit())
        };
        let mut out = format!("{what}: ");
        for word in text.split_inclusive(|c: char| !c.is_ascii_alphanumeric() && c != '-') {
            let bare = word.trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
            _ = write!(out, "{}", if is_name(bare) { "#" } else { word });
        }
        self.said.push(out);
    }

    fn turn(&mut self) {
        let (run, book, root) = (RunId::new(), self.book(), self.root.clone());
        book.begins(self.w.thing, run).unwrap();
        for _ in 0..1 + self.luck.below(3) {
            let path = self.edits(&root, "agent");
            book.step(run, None, Some(&path), "Because.").unwrap();
        }
        book.ends(run).unwrap();
        self.runs.push(run);
    }

    fn step(&mut self) {
        let root = self.root.clone();
        let is_repo = !matches!(self.lies, Lies::Plain);
        match self.luck.below(18) {
            0..=2 => drop(self.edits(&root, "me")),
            3..=7 => self.turn(),
            8 | 9 => {
                let span = self.runs.last().map_or(Span::Folder, |it| Span::Job(*it));
                let span = if self.luck.below(2) == 0 { Span::Folder } else { span };
                let Ok(look) = self.book().look(self.w.thing, span, "") else { return };
                let which = self.luck.below(look.files.len());
                let Some(file) = look.files.get(which) else { return };
                let what =
                    if file.parts.is_empty() { all(file) } else { part(file, self.luck.below(file.parts.len())) };
                let done = if self.luck.below(3) == 0 {
                    self.book().keep(self.w.thing, span, &what, true)
                } else {
                    self.book().put_back(self.w.thing, span, &what)
                };
                self.says("drop", &done);
            }
            10 | 11 => {
                let done = self.book().undo();
                self.says("undo", &done);
            }
            12 if is_repo => {
                let done = self.book().look(self.w.thing, Span::Folder, "");
                let done = done.and_then(|it| self.book().commit_all(self.w.thing, Span::Folder, "All of it", &it.id));
                self.says("commit", &done);
            }
            13 if is_repo => {
                self.commits("By hand");
                run(&root, &["gc", "-q"]);
            }
            14 if is_repo && self.copies.len() < 2 => {
                self.made += 1;
                let at = self.w.room.path().join(format!("copies/{}", self.made));
                let done = self.shelf.copy(&root, &at);
                self.says("copy", &done);
                if done.is_ok() {
                    self.edits(&at, "helper");
                    self.copies.push((at, ThingId::new()));
                }
            }
            15 if !self.copies.is_empty() => {
                let which = self.luck.below(self.copies.len());
                let (at, thing) = self.copies[which].clone();
                match self.luck.below(5) {
                    0 => drop(self.edits(&at, "helper")),
                    1 | 2 => {
                        let done = self.shelf.take(&at, thing, "Helper");
                        self.says("take", &done);
                    }
                    3 => {
                        let done = self.shelf.gives_back(&root, &at, thing, "Helper");
                        self.says("give back", &done);
                    }
                    _ => {
                        let done = self.shelf.throw(&at);
                        self.says("throw", &done);
                        self.copies.remove(which);
                        self.goal = self.goal.take().filter(|it| it.0 != at);
                    }
                }
            }
            16 if !self.copies.is_empty() => match self.goal.take() {
                Some((at, good)) => {
                    self.edits(&at, "goal");
                    let done = self.shelf.back(&at, &good);
                    self.says("back", &done);
                    self.goal = Some((at, good));
                }
                None => {
                    let at = self.copies[0].0.clone();
                    let begun = self.shelf.since(&at, None, &[]).map(|it| it.0);
                    self.edits(&at, "goal");
                    self.goal = begun.and_then(|it| self.shelf.since(&at, Some(&it), &[])).ok().map(|it| (at, it.0));
                }
            },
            // The next engine.
            _ => {
                self.shelf = Arc::new(shelf(&self.w.room.path().join("other"), None));
                if matches!(self.lies, Lies::Older) {
                    self.forgets();
                }
            }
        }
    }

    /// What the first Nova did not write.
    fn forgets(&self) {
        for own in fs::read_dir(self.w.room.path().join("other/nova")).unwrap().map(|it| it.unwrap().path()) {
            let Ok(text) = fs::read(own.join("state.json")) else { continue };
            let mut state: serde_json::Value = serde_json::from_slice(&text).unwrap();
            for (list, name) in [("jobs", "late"), ("undo", "run")] {
                let all = state[list].as_array_mut().unwrap().iter_mut();
                all.for_each(|it| _ = it.as_object_mut().unwrap().remove(name));
            }
            fs::write(own.join("state.json"), state.to_string()).unwrap();
        }
    }

    /// Everything that a person can look at.
    fn looks(&mut self) {
        let (book, thing) = (self.book(), self.w.thing);
        // An old one too: the last hundred are remembered.
        let some = [self.luck.below(self.runs.len()), self.runs.len().saturating_sub(1)];
        let jobs = some.iter().filter_map(|at| self.runs.get(*at)).map(|it| Span::Job(*it));
        for span in jobs.chain([Span::Last, Span::Folder, Span::Branch]).collect::<Vec<_>>() {
            let look = match book.look(thing, span, "") {
                Ok(look) => look,
                Err(no) => {
                    self.says("no look", &(no.code, no.words));
                    continue;
                }
            };
            let lines: Vec<_> = (0..look.files.len()).map(|at| book.lines(&look.id, at as u32, 0, 500)).collect();
            self.says("look", &(&look.files, &look.notes, &look.steps, &look.undo, look.kept, look.dropped, lines));
        }
        for (at, _) in self.copies.clone() {
            let changed = self.shelf.changed(&at);
            self.says("copy has", &changed);
        }
        let mut there = vec![];
        let mut left = vec![self.root.clone()];
        while let Some(next) = left.pop() {
            for it in fs::read_dir(next).unwrap().map(|it| it.unwrap().path()) {
                match it.is_dir() {
                    true if it.ends_with(".git") => {}
                    true => left.push(it),
                    false => there.push((it.clone(), fs::read_to_string(it).unwrap())),
                }
            }
        }
        there.sort();
        self.says("folder", &there);
    }

    /// All that lies there is old, and while somebody turns, copies, throws away or takes over, it is cleared again and again.
    fn steps_beside_it(&mut self) {
        ages(&self.w.room.path().join("other"));
        let (shelf, over) = (self.shelf.clone(), Arc::new(AtomicBool::new(false)));
        let ends = over.clone();
        let beside = std::thread::spawn(move || {
            let mut went = 0;
            while !ends.load(SeqCst) {
                went += shelf.sweeps(&|| true).unwrap();
            }
            went
        });
        self.step();
        over.store(true, SeqCst);
        self.went += beside.join().unwrap();
    }

    fn goes(mut self, steps: usize) -> (Vec<String>, u64) {
        // A hundred are remembered. From here on the oldest are forgotten.
        (0..98).for_each(|_| self.turn());
        for n in 0..steps {
            self.said.push(format!("step {n}"));
            if self.clears {
                self.steps_beside_it()
            } else {
                self.step()
            }
            if self.clears {
                ages(&self.w.room.path().join("other"));
                self.went += self.shelf.sweeps(&|| true).unwrap();
            }
            self.looks();
        }
        // Without Nova the person's own repository is whole.
        if !matches!(self.lies, Lies::Plain) {
            run(&self.root, &["fsck", "--strict", "--no-dangling"]);
        }
        (self.said, self.went)
    }
}

fn both(lies: Lies) {
    let long = std::env::var("NOVA_STORM").unwrap_or_else(|_| if cfg!(windows) { "1x15" } else { "1x40" }.into());
    let (seeds, steps) = long.split_once('x').map(|(a, b)| (a.parse::<u64>().unwrap(), b.parse().unwrap())).unwrap();
    let one = std::env::var("NOVA_SEED").ok().map(|it| it.parse::<u64>().unwrap());
    for seed in one.map_or(1..=seeds, |it| it..=it) {
        let goes = |clears| std::thread::spawn(move || Storm::new(lies, seed, clears).goes(steps));
        let two = [goes(true), goes(false)].map(|it| it.join().unwrap());
        let [(with, went), (without, _)] = &two;
        if let Some(at) = (0..with.len().max(without.len())).find(|at| with.get(*at) != without.get(*at)) {
            let step = with[..at].iter().rfind(|it| it.starts_with("step"));
            let (with, without) = (with.get(at), without.get(at));
            panic!("{lies:?}, seed {seed}, {step:?}. With the clearing:\n{with:?}\nand without:\n{without:?}");
        }
        assert!(*went > 0, "{lies:?}, seed {seed}: nothing was ever cleared");
        let no = with.iter().filter(|it| it.contains("Err(")).count();
        println!("{lies:?} {seed}: {} answers, {no} refused, {went} bytes cleared", with.len());
    }
}

#[test]
fn with_and_without_the_clearing_every_answer_is_the_same_in_a_repository() {
    both(Lies::Repository);
}

#[test]
fn and_in_a_folder_without_git() {
    both(Lies::Plain);
}

#[test]
fn and_in_a_second_checkout() {
    both(Lies::Worktree);
}

#[test]
fn and_in_a_repository_inside_of_another() {
    both(Lies::Submodule);
}

#[test]
fn and_in_a_project_behind_a_link() {
    both(Lies::Linked);
}

#[test]
fn and_where_git_has_long_names() {
    both(Lies::Long);
}

#[test]
fn and_with_a_book_of_the_first_nova() {
    both(Lies::Older);
}
