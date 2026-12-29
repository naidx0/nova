//! A person and two agents work in one folder at once, by chance but with a seed, while the person keeps, drops, undoes
//! and commits. Beside it runs a slow and simple model: files as lists of lines, each line only once in the world. After
//! every step the folder, the last commit and the person's index have to be what the model says, byte for byte.
//!
//! `NOVA_STORM=<seeds>x<steps>` makes it longer, `NOVA_SEED=<n>` runs one again.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_model::{NoCode, RunId, ThingId, changes::*};
use std::collections::{BTreeMap, BTreeSet};
use world::*;

type Files = BTreeMap<String, Vec<String>>;
type Lines = Option<Vec<String>>;

struct Luck(u64);

impl Luck {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

/// Lines with their own ends.
fn split(bytes: &[u8]) -> Vec<String> {
    String::from_utf8(bytes.to_vec()).unwrap().split_inclusive('\n').map(str::to_owned).collect()
}

fn bare(line: &str) -> &str {
    line.trim_end_matches(['\r', '\n'])
}

struct Job {
    run: RunId,
    thing: ThingId,
    name: &'static str,
    before: Files,
    /// How the folder lay when it ended.
    after: Option<Files>,
}

struct Storm {
    w: World,
    luck: Luck,
    count: usize,
    now: Files,
    head: Files,
    jobs: Vec<Job>,
    /// What each drop changed: the file, before and after it.
    back: Vec<(String, Lines, Lines)>,
    /// Changed lines that the person kept at some time.
    kept: BTreeSet<String>,
    told: Vec<String>,
}

impl Storm {
    fn new(seed: u64) -> Self {
        let w = World::with(&[("core.autocrlf", "false")]);
        w.git(&["rm", "-q", "a.txt"]);
        let mut it = Self {
            w,
            luck: Luck(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1),
            count: 0,
            now: Files::new(),
            head: Files::new(),
            jobs: vec![],
            back: vec![],
            kept: BTreeSet::new(),
            told: vec![],
        };
        for f in 0..4 {
            let end = if f == 1 { "\r\n" } else { "\n" };
            let mut lines: Vec<String> = (0..30).map(|_| it.line("old", end)).collect();
            if f == 2 {
                let last = lines.pop().unwrap();
                lines.push(bare(&last).into());
            }
            it.put(&format!("f{f} é.txt"), Some(lines));
        }
        it.w.git(&["add", "-A"]);
        it.w.git(&["commit", "-qm", "Start"]);
        it.head = it.now.clone();
        it
    }

    fn line(&mut self, who: &str, end: &str) -> String {
        self.count += 1;
        format!("{who} {}{end}", self.count)
    }

    /// Puts a file there, in the folder and in the model.
    fn put(&mut self, path: &str, lines: Option<Vec<String>>) {
        match lines {
            Some(lines) => {
                self.w.write(path, lines.concat());
                self.now.insert(path.into(), lines);
            }
            None => {
                std::fs::remove_file(self.w.root.join(path)).unwrap();
                self.now.remove(path);
            }
        }
    }

    fn some_file(&mut self) -> Option<String> {
        let n = self.luck.below(self.now.len());
        self.now.keys().nth(n).cloned()
    }

    /// Somebody changes a line, adds some, takes some away, makes a file or removes one.
    fn edit(&mut self, who: &str) -> String {
        let Some(path) = self.some_file().filter(|_| self.luck.below(12) > 0) else {
            let path = format!("f{} new.txt", self.count);
            let lines = (0..1 + self.luck.below(8)).map(|_| self.line(who, "\n")).collect();
            self.put(&path, Some(lines));
            return path;
        };
        if self.now.len() > 3 && self.luck.below(15) == 0 {
            self.put(&path, None);
            return path;
        }
        let mut lines = self.now[&path].clone();
        let end = if path.starts_with("f1 ") { "\r\n" } else { "\n" };
        let at = self.luck.below(lines.len());
        match self.luck.below(4) {
            0 if lines.len() > 1 => drop(lines.remove(at)),
            1 | 2 if !lines.is_empty() => {
                let own = lines[at][bare(&lines[at]).len()..].to_owned();
                lines[at] = self.line(who, &own);
            }
            _ => {
                for n in 0..1 + self.luck.below(4) {
                    let line = self.line(who, end);
                    lines.insert((at + n).min(lines.len().saturating_sub(1)), line);
                }
            }
        }
        self.put(&path, Some(lines));
        path
    }

    fn agent(&mut self) {
        let open = self.jobs.iter().rposition(|j| j.after.is_none()).filter(|_| self.luck.below(5) > 0);
        let running = self.jobs.iter().filter(|j| j.after.is_none()).count();
        let Some(at) = open.filter(|_| running > 1 || self.luck.below(3) > 0) else {
            if running < 2 {
                let name = if self.jobs.iter().any(|j| j.after.is_none() && j.name == "one") { "two" } else { "one" };
                let known = self.jobs.iter().find(|j| j.name == name).map(|j| j.thing);
                let (run, thing) = (RunId::new(), known.unwrap_or_else(ThingId::new));
                self.w.book.begins(thing, run).unwrap();
                self.jobs.push(Job { run, thing, name, before: self.now.clone(), after: None });
            }
            return;
        };
        let (run, name) = (self.jobs[at].run, self.jobs[at].name);
        if self.luck.below(4) == 0 {
            self.w.book.ends(run).unwrap();
            if self.jobs[at].before == self.now {
                self.jobs.remove(at);
            } else {
                self.jobs[at].after = Some(self.now.clone());
            }
            return;
        }
        let path = self.edit(name);
        self.w.book.step(run, None, Some(&self.w.root.join(path)), "Because.").unwrap();
    }

    /// Checks everything a look says against the model, and gives the lines of every file with it.
    fn read(&mut self, thing: ThingId, span: Span, before: &Files) -> (Look, Vec<Vec<Line>>) {
        let look = self.w.book.look(thing, span, "").unwrap();
        let mut all = vec![];
        for (at, file) in look.files.iter().enumerate() {
            let lines = self.w.book.lines(&look.id, at as u32, 0, 2_000).unwrap();
            assert_eq!(lines.len() as u32, file.lines, "all lines of {}", file.path);
            let none = vec![];
            let (old, new) = (before.get(&file.path).unwrap_or(&none), self.now.get(&file.path).unwrap_or(&none));
            for line in &lines {
                let of = if line.is == Is::Removed { old } else { new };
                assert_eq!(line.text, bare(&of[line.n as usize - 1]), "line {} of {}", line.n, file.path);
                if line.kept && line.is != Is::Same {
                    assert!(self.kept.contains(&line.text), "{} was never kept", line.text);
                }
            }
            all.push(lines);
        }
        if matches!(span, Span::Folder) {
            // Nothing that is different is left out.
            let paths: BTreeSet<&String> = before.keys().chain(self.now.keys()).collect();
            let other: Vec<&String> = paths.into_iter().filter(|p| before.get(*p) != self.now.get(*p)).collect();
            let mut told: Vec<&String> = look.files.iter().map(|f| &f.path).collect();
            told.sort();
            assert_eq!(told, other);
        }
        (look, all)
    }

    /// A folder, or a job that is over with nothing that came after it.
    fn span(&mut self) -> (ThingId, Span, Files) {
        let last = self.jobs.len().checked_sub(1).filter(|_| self.luck.below(2) == 0);
        match last {
            Some(at) => (self.jobs[at].thing, Span::Job(self.jobs[at].run), self.jobs[at].before.clone()),
            None => (self.w.thing, Span::Folder, self.head.clone()),
        }
    }

    fn drop_one(&mut self) {
        let (thing, span, before) = self.span();
        let (look, all) = self.read(thing, span, &before);
        let at = self.luck.below(look.files.len());
        let Some(file) = look.files.get(at).filter(|f| !f.parts.is_empty()).cloned() else { return };
        let which = self.luck.below(file.parts.len());
        let whole = self.luck.below(5) == 0;
        let seen = self.now.clone();
        // Sometimes the person writes on between looking and pressing.
        let late = self.luck.below(4) == 0;
        if late {
            self.edit("me");
        }
        let what = if whole { all_of(&file) } else { part(&file, which) };
        let was = self.now.get(&file.path).cloned();
        let done = self.w.book.put_back(thing, span, &what);
        self.told.push(format!("drop {what:?} of {span:?}, late {late}: {done:?}"));
        if let Err(no) = done {
            assert!(late && no.code == NoCode::Late, "{no:?}");
            return;
        }
        let mut want = if whole {
            assert_eq!(seen.get(&file.path), was.as_ref(), "a file that had changed was dropped as a whole");
            before.get(&file.path).cloned()
        } else {
            // The lines that were shown give their place to those that were there before.
            let first: usize = file.parts[..which].iter().map(|p| p.lines as usize).sum();
            let lines = &all[at][first..first + file.parts[which].lines as usize];
            let pick = |is: Is, of: Option<&Vec<String>>, from: u32| -> Vec<String> {
                let count = lines.iter().filter(|l| l.is == Is::Same || l.is == is).count();
                let from = (from as usize).saturating_sub(1);
                of.map(|l| l[from.min(l.len())..(from + count).min(l.len())].to_vec()).unwrap_or_default()
            };
            let old = pick(Is::Removed, before.get(&file.path), file.parts[which].old);
            let new = pick(Is::Added, seen.get(&file.path), file.parts[which].new);
            let mut lines = was.clone().unwrap_or_default();
            let place = if new.is_empty() {
                file.parts[which].new.min(lines.len() as u32) as usize
            } else {
                let same = |w: &[String]| w.iter().map(|l| bare(l)).eq(new.iter().map(|l| bare(l)));
                lines.windows(new.len()).position(same).expect("what was shown is still there")
            };
            lines.splice(place..place + new.len(), old);
            Some(lines)
        };
        if want.as_ref().is_some_and(Vec::is_empty) && !before.contains_key(&file.path) {
            want = None;
        }
        match &want {
            Some(lines) => drop(self.now.insert(file.path.clone(), lines.clone())),
            None => drop(self.now.remove(&file.path)),
        }
        self.back.push((file.path, was, want));
    }

    fn keep(&mut self) {
        let (thing, span, before) = (self.w.thing, Span::Folder, self.head.clone());
        let (look, all) = self.read(thing, span, &before);
        let at = self.luck.below(look.files.len());
        let Some(file) = look.files.get(at).filter(|f| !f.parts.is_empty()) else { return };
        let which = self.luck.below(file.parts.len());
        let first: usize = file.parts[..which].iter().map(|p| p.lines as usize).sum();
        let count = file.parts[which].lines as usize;
        let (from, to) = if self.luck.below(3) == 0 {
            let from = self.luck.below(count);
            (from, from + 1 + self.luck.below(count - from))
        } else {
            (0, count)
        };
        let lines = &all[at][first..first + count];
        self.kept.extend(lines[from..to].iter().filter(|l| l.is != Is::Same).map(|l| l.text.clone()));
        let what = if (from, to) == (0, count) { part(file, which) } else { some(file, which, from as u32, to as u32) };
        self.w.book.keep(thing, span, &what, true).unwrap();
        self.told.push(format!("keep {what:?}"));
        // It is not a step that changes a file, but it is the last one that can be taken back.
        let (_, all) = self.read(thing, span, &before);
        let file =
            all.iter().flatten().filter(|l| l.kept && l.is != Is::Same).map(|l| &l.text).collect::<BTreeSet<_>>();
        assert!(
            lines[from..to].iter().filter(|l| l.is != Is::Same).all(|l| file.contains(&l.text)),
            "all of it is kept"
        );
        if self.luck.below(4) == 0 {
            self.w.book.undo().unwrap();
        }
        if self.luck.below(3) == 0 {
            self.commit();
        }
    }

    fn commit(&mut self) {
        let before = self.head.clone();
        let (look, all) = self.read(self.w.thing, Span::Folder, &before);
        if look.commit.no.is_some() {
            return;
        }
        let staged = self.staged();
        self.w.book.commit(self.w.thing, Span::Folder, "Some of it", look.kept).unwrap();
        self.told.push("commit".into());
        for (file, lines) in look.files.iter().zip(&all) {
            if !lines.iter().any(|l| l.kept && l.is != Is::Same) {
                continue;
            }
            let empty = vec![];
            let old = self.head.get(&file.path).unwrap_or(&empty);
            let new = self.now.get(&file.path).unwrap_or(&empty);
            let (mut out, mut at) = (vec![], 0);
            for line in lines {
                match line.is {
                    Is::Added if line.kept => out.push(new[line.n as usize - 1].clone()),
                    Is::Added => {}
                    // Up to it as it was. Its number is the one it has now, so it is found by its words.
                    _ => {
                        let place = at + old[at..].iter().position(|l| bare(l) == line.text).unwrap();
                        out.extend(old[at..place].iter().cloned());
                        if line.is == Is::Same || !line.kept {
                            out.push(old[place].clone());
                        }
                        at = place + 1;
                    }
                }
            }
            out.extend(old[at..].iter().cloned());
            if out.is_empty() && !self.now.contains_key(&file.path) {
                self.head.remove(&file.path);
            } else {
                self.head.insert(file.path.clone(), out);
            }
        }
        let is = self.staged();
        for (path, lines) in &staged {
            let gone = |l: &&String| {
                let was = before.get(path).is_some_and(|b| b.contains(l));
                !(was && !self.head.get(path).is_some_and(|h| h.contains(l)))
            };
            let now = is.get(path).cloned().unwrap_or_default();
            let lost: Vec<_> = lines.iter().filter(gone).filter(|l| !now.iter().any(|n| bare(n) == bare(l))).collect();
            assert!(lost.is_empty(), "{path}: the person had put {lost:?} in the index");
        }
    }

    /// What the index has, by path.
    fn staged(&self) -> Files {
        let names = self.w.git(&["ls-files", "-z"]);
        let names = names.split('\0').filter(|n| !n.is_empty());
        names.map(|n| (n.to_owned(), split(self.w.git(&["show", &format!(":{n}")]).as_bytes()))).collect()
    }

    fn undo(&mut self) {
        let look = self.w.look(Span::Folder);
        let Some(words) = look.undo else { return };
        let done = self.w.book.undo();
        self.told.push(format!("undo {words}: {done:?}"));
        if !words.starts_with("Drop") {
            return done.unwrap();
        }
        let Some((path, was, is)) = self.back.last().cloned() else { panic!("nothing was dropped") };
        // It may be as it was already, say when somebody removed again what the drop had brought back.
        if self.now.get(&path) == is.as_ref() || self.now.get(&path) == was.as_ref() {
            done.unwrap();
            match was {
                Some(lines) => drop(self.now.insert(path, lines)),
                None => drop(self.now.remove(&path)),
            }
            self.back.pop();
        } else {
            assert_eq!(done.unwrap_err().code, NoCode::Late);
        }
    }

    fn check(&self) {
        let mut there = Files::new();
        for entry in std::fs::read_dir(&self.w.root).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_file() {
                let name = entry.file_name().into_string().unwrap();
                there.insert(name.clone(), split(&self.w.read(&name)));
            }
        }
        // Some systems take letters apart.
        assert_eq!(there.values().collect::<Vec<_>>(), self.now.values().collect::<Vec<_>>(), "the folder");
        let names = self.w.git(&["ls-tree", "-r", "-z", "--name-only", "HEAD"]);
        let show = |n: &str| (n.to_owned(), split(self.w.git(&["show", &format!("HEAD:{n}")]).as_bytes()));
        let head: Files = names.split('\0').filter(|n| !n.is_empty()).map(show).collect();
        assert_eq!(head, self.head, "the last commit");
    }

    fn step(&mut self) {
        match self.luck.below(10) {
            0 | 1 => drop(self.edit("me")),
            2..=4 => self.agent(),
            5 | 6 => self.drop_one(),
            7 => self.keep(),
            8 => self.undo(),
            _ => {
                if let Some(path) = self.some_file() {
                    self.w.git(&["add", "--", &path]);
                }
            }
        }
        self.check();
    }
}

fn all_of(file: &FileChange) -> What {
    all(file)
}

#[test]
fn nothing_the_person_has_is_ever_lost() {
    let long = std::env::var("NOVA_STORM").unwrap_or_else(|_| "4x60".into());
    let (seeds, steps) = long.split_once('x').map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap())).unwrap();
    let one = std::env::var("NOVA_SEED").ok().map(|s| s.parse::<u64>().unwrap());
    let seeds: Vec<u64> = one.map_or_else(|| (1..=seeds).collect(), |s| vec![s]);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let did = std::sync::Mutex::new(BTreeMap::<String, usize>::new());
    std::thread::scope(|scope| {
        for _ in 0..4.min(seeds.len()) {
            scope.spawn(|| {
                while let Some(seed) = seeds.get(next.fetch_add(1, std::sync::atomic::Ordering::SeqCst)) {
                    let mut storm = Storm::new(*seed);
                    for step in 0..steps {
                        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| storm.step()));
                        if done.is_err() {
                            let last = storm.told.iter().rev().take(6).rev().cloned().collect::<Vec<_>>().join("\n");
                            panic!("seed {seed}, step {step}. It did last:\n{last}");
                        }
                    }
                    let mut did = did.lock().unwrap();
                    for told in &storm.told {
                        let word = told.split(' ').next().unwrap();
                        let no = if told.contains("Err(") { " refused" } else { "" };
                        *did.entry(format!("{word}{no}")).or_default() += 1;
                    }
                }
            });
        }
    });
    let did = did.into_inner().unwrap();
    println!("{} seeds of {steps} steps: {did:?}", seeds.len());
    for word in ["drop", "keep", "undo", "commit"] {
        assert!(one.is_some() || did.contains_key(word), "no {word} at all: {did:?}");
    }
}
