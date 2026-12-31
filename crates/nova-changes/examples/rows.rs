//! All that a person is told about folders of every odd kind, and all that Nova notes of them, word for word. Two versions of Nova
//! that say the same here say the same. Only what every version since 0.0.10 has is used, as in `starts.rs`.
//!
//!     cargo run --example rows -- [seeds]   the odd folders, then so many storms with git by hand in between
//!
//! Every name, date and commit is the same in each run. Where the folder lies and when it was is not said.
#![allow(clippy::unwrap_used)]

use nova_changes::{Book, Shelf, Tools, find};
use nova_model::{
    RunId, ThingId,
    changes::{Look, Span, What},
};
use std::{
    cell::{Cell, RefCell},
    env,
    fmt::Debug,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};
use uuid::Uuid;

const THING: ThingId = ThingId(Uuid::from_u128(7));

struct Here {
    room: tempfile::TempDir,
    root: PathBuf,
    shelf: Shelf,
    runs: Cell<u128>,
    last: Cell<Option<RunId>>,
    settled: Cell<u64>,
    said: RefCell<String>,
}

fn git(at: &Path, args: &[&str]) -> bool {
    let said = Command::new(find("git").unwrap()).current_dir(at).args(args).output().unwrap();
    said.status.success()
}

fn shelf(room: &Path) -> Shelf {
    Shelf::new(room.join("nova"), || Some(Tools { git: find("git").unwrap(), gh: None }))
}

impl Here {
    /// With these settings, and in `make` whatever else it is.
    fn new(name: &str, make: impl FnOnce(&Path) -> PathBuf) -> Self {
        let room = tempfile::tempdir().unwrap();
        let root = make(room.path());
        let shelf = shelf(room.path());
        let it =
            Self { room, root, shelf, runs: 1.into(), last: None.into(), settled: 0.into(), said: Default::default() };
        it.says("=====", &name);
        it
    }

    /// A repository with one commit.
    fn repo(name: &str, init: &[&str], settings: &[(&str, &str)]) -> Self {
        Self::new(name, |room| {
            let root = room.join("work with space");
            fs::create_dir(&root).unwrap();
            begins(&root, init, settings);
            write(&root, "a.txt", numbers(1..20));
            write(&root, "src/deep/b.txt", numbers(1..60));
            write(&root, "bin.dat", b"\0\x01\x02");
            assert!(git(&root, &["add", "-A"]) && git(&root, &["commit", "-qm", "First\n\nIts words."]));
            root
        })
    }

    /// Without where it lies and when it was.
    fn says(&self, what: &str, it: &impl Debug) {
        let room = self.room.path().to_string_lossy();
        let rooms = [room.to_string(), room.replace('\\', "\\\\"), room.replace('\\', "/")];
        let text = rooms.iter().rev().fold(format!("{it:#?}"), |text, room| text.replace(room, "ROOM"));
        let mut out = String::new();
        for word in text.split_inclusive(|c: char| !c.is_ascii_alphanumeric()) {
            let bare = word.trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
            let time = bare.len() == 13 && bare.starts_with('1') && bare.chars().all(|c| c.is_ascii_digit());
            out += if time { word.trim_start_matches(|c: char| c.is_ascii_digit()) } else { word };
        }
        *self.said.borrow_mut() += &format!("{what}: {out}\n");
    }

    fn git(&self, args: &[&str]) {
        let done = git(&self.root, args);
        self.says("git", &(args, done));
    }

    fn book(&self) -> Option<Arc<Book>> {
        match self.shelf.book(&self.root) {
            Ok(book) => Some(book),
            Err(no) => {
                self.says("no book", &(no.code, no.words));
                None
            }
        }
    }

    fn write(&self, path: &str, bytes: impl AsRef<[u8]>) {
        write(&self.root, path, bytes);
    }

    /// Git looks again at a file that is as young as its index, and not at others. When a file of attributes is another by then, it
    /// is chance what it says. So all of them are old, each time a little less.
    fn settles(&self) {
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000 + self.settled.get());
        self.settled.set(self.settled.get() + 1);
        let mut left = vec![self.root.clone()];
        while let Some(next) = left.pop() {
            for it in fs::read_dir(next).into_iter().flatten().map(|it| it.unwrap().path()) {
                match it.is_dir() && !it.is_symlink() {
                    true if it.ends_with(".git") => {}
                    true => left.push(it),
                    // Larger than what Nova copies: that is known by its time.
                    false if it.ends_with("large.bin") => {}
                    false => drop(fs::File::options().write(true).open(it).and_then(|it| it.set_modified(old))),
                }
            }
        }
    }

    /// A turn that says of each of these that it wrote it. `f` does what it does.
    fn turn(&self, paths: &[&str], f: impl Fn(&str)) {
        self.settles();
        let Some(book) = self.book() else { return };
        let run = RunId(Uuid::from_u128(self.runs.replace(self.runs.get() + 1)));
        self.last.set(Some(run));
        let began = book.begins(THING, run);
        self.says("begins", &began);
        for path in paths {
            f(path);
            let done = book.step(run, None, Some(&self.root.join(path)), &format!("Because of {path}"));
            self.says("step", &done);
        }
        self.says("ends", &book.ends(run));
    }

    /// Each of them is changed by its agent.
    fn edits(&self, paths: &[&str], text: &str) {
        self.turn(paths, |path| {
            let was = fs::read(self.root.join(path)).unwrap_or_default();
            self.write(path, [text.as_bytes(), &was].concat());
        });
    }

    fn look(&self, span: Span) -> Option<Look> {
        let book = self.book()?;
        let look = match book.look(THING, span, "") {
            Ok(look) => look,
            Err(no) => {
                self.says("no look", &(no.code, no.words));
                return None;
            }
        };
        let lines: Vec<_> = (0..look.count).map(|at| book.lines(&look.id, at, 0, 200)).collect();
        self.says(&format!("look {span:?}"), &(&look, lines, book.files(&look.id, 0)));
        Some(look)
    }

    /// Everything that a person can look at.
    fn looks(&self) {
        self.settles();
        for span in
            [Span::Folder, Span::Last, Span::Branch, Span::Folder].into_iter().chain(self.last.get().map(Span::Job))
        {
            self.look(span);
        }
        if let Some(book) = self.book() {
            self.says("branches", &book.names());
        }
    }

    /// What Nova noted, and what lies in the folder. Then somebody drops one file and takes that back.
    fn ends(self) -> String {
        self.looks();
        self.noted();
        self.there("folder");
        if let (Some(book), Some(look)) = (self.book(), self.look(Span::Folder))
            && let Some(file) = look.files.iter().find(|it| !it.parts.is_empty())
        {
            let what = What { path: file.path.clone(), ids: vec![file.id.clone()], lines: None };
            self.says("drops", &book.put_back(THING, Span::Folder, &what));
            self.there("without it");
            self.says("undo", &book.undo());
            self.there("with it");
        }
        self.said.into_inner()
    }

    fn noted(&self) {
        let mut all: Vec<String> = vec![];
        for own in fs::read_dir(self.room.path().join("nova")).into_iter().flatten().map(|it| it.unwrap().path()) {
            for name in ["state.json", "steps.jsonl"] {
                for line in fs::read_to_string(own.join(name)).unwrap_or_default().lines() {
                    let mut it: serde_json::Value = serde_json::from_str(line).unwrap();
                    ["after", "whole", "stage"].iter().for_each(|name| _ = it.as_object_mut().unwrap().remove(*name));
                    without_raw(&mut it);
                    all.push(serde_json::to_string_pretty(&it).unwrap());
                }
            }
        }
        // Printed as it is, and not as Rust would write it.
        for text in all {
            self.said.borrow_mut().push_str(&format!("noted: {}\n", without_times(&text)));
        }
    }

    fn there(&self, what: &str) {
        let (mut left, mut all) = (vec![self.root.clone()], vec![]);
        while let Some(next) = left.pop() {
            for it in fs::read_dir(next).into_iter().flatten().map(|it| it.unwrap().path()) {
                match it.is_dir() && !it.is_symlink() {
                    true if it.ends_with(".git") => {}
                    true => left.push(it),
                    false => all.push((
                        it.clone(),
                        fs::read(it)
                            .map(|it| {
                                let short = &it[..it.len().min(300)];
                                String::from_utf8_lossy(short).into_owned()
                            })
                            .ok(),
                    )),
                }
            }
        }
        all.sort();
        self.says(what, &all);
    }
}

/// How files lay there in another form than git's is told by what comes back, and a version may note more of them.
fn without_raw(it: &mut serde_json::Value) {
    if let Some(begins) = it.pointer_mut("/note/begins/1") {
        *begins = serde_json::Value::Null;
    }
    match it {
        serde_json::Value::Object(all) => {
            all.remove("raw");
            all.values_mut().for_each(without_raw);
        }
        serde_json::Value::Array(all) => all.iter_mut().for_each(without_raw),
        _ => {}
    }
}

fn without_times(text: &str) -> String {
    let lines = text.lines().map(|line| if line.trim_start().starts_with("\"at\": ") { "at" } else { line });
    lines.collect::<Vec<_>>().join("\n")
}

fn begins(root: &Path, init: &[&str], settings: &[(&str, &str)]) {
    assert!(git(root, &[&["init", "-q", "-b", "main"], init].concat()));
    for (name, value) in [("user.name", "Kim"), ("user.email", "kim@example.com")].iter().chain(settings) {
        assert!(git(root, &["config", "--add", name, value]), "{name}");
    }
}

fn write(root: &Path, path: &str, bytes: impl AsRef<[u8]>) {
    let to = root.join(path);
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    fs::write(to, bytes).unwrap();
}

fn numbers(all: std::ops::Range<u32>) -> String {
    all.map(|n| format!("{n}\n")).collect()
}

/// What an agent does everywhere.
fn works(it: &Here) {
    it.looks();
    it.edits(&["a.txt", "new.txt", "src/deep/b.txt"], "one\n");
    it.look(Span::Last);
    // A command, that says nothing.
    it.turn(&[], |_| {});
    it.write("by hand.txt", "mine\n");
    it.edits(&["a.txt", "a.txt", "bin.dat"], "two\n");
}

fn far(it: &Here, name: &str) -> String {
    let at = it.room.path().join(format!("far-{}", name.replace('/', "-")));
    assert!(git(it.room.path(), &["init", "-q", "--bare", "-b", "main", &at.to_string_lossy()]));
    let at = at.to_string_lossy().into_owned();
    it.git(&["remote", "add", name, &at]);
    at
}

/// Folders that are not as one expects, and files.
fn odd() -> Vec<Here> {
    let mut all = vec![];
    let mut has = |it: Here, does: &dyn Fn(&Here)| {
        does(&it);
        all.push(it);
    };

    has(Here::repo("a repository", &[], &[]), &works);
    has(Here::repo("sha256", &["--object-format=sha256"], &[]), &works);
    has(Here::repo("an index of version 4", &[], &[("index.version", "4")]), &works);
    has(Here::repo("a split index", &[], &[("core.splitIndex", "true")]), &works);
    has(Here::repo("an index without its sum", &[], &[("index.skipHash", "true")]), &works);
    has(Here::repo("a sparse index", &[], &[]), &|it| {
        it.git(&["sparse-checkout", "init", "--cone", "--sparse-index"]);
        it.git(&["sparse-checkout", "set", "other"]);
        works(it);
        it.edits(&["src/deep/b.txt"], "again\n");
    });
    has(
        Here::new("no commit yet", |room| {
            let root = room.join("empty");
            fs::create_dir(&root).unwrap();
            begins(&root, &[], &[]);
            root
        }),
        &works,
    );
    has(
        Here::new("no repository", |room| {
            let root = room.join("plain");
            write(&root, "a.txt", numbers(1..20));
            root
        }),
        &works,
    );
    has(
        Here::new("a bare one", |room| {
            let root = room.join("bare");
            assert!(git(room, &["init", "-q", "--bare", &root.to_string_lossy()]));
            root
        }),
        &works,
    );
    has(Here::repo("a detached head", &[], &[]), &|it| {
        far(it, "origin");
        it.git(&["push", "-q", "origin", "main"]);
        it.git(&["checkout", "-q", "--detach"]);
        works(it);
    });
    has(
        Here::new("a worktree", |room| {
            let (first, second) = (room.join("first"), room.join("second"));
            fs::create_dir(&first).unwrap();
            begins(&first, &[], &[]);
            write(&first, "a.txt", numbers(1..20));
            assert!(git(&first, &["add", "-A"]) && git(&first, &["commit", "-qm", "First"]));
            assert!(git(&first, &["worktree", "add", "-q", "-b", "second/one", &second.to_string_lossy()]));
            second
        }),
        &|it| {
            works(it);
            it.git(&["add", "-A"]);
            it.git(&["commit", "-qm", "By hand"]);
            it.looks();
        },
    );
    has(
        Here::new("one inside of another", |room| {
            let (from, outer) = (room.join("from"), room.join("outer"));
            for it in [&from, &outer] {
                fs::create_dir(it).unwrap();
                begins(it, &[], &[]);
            }
            write(&from, "a.txt", numbers(1..20));
            assert!(git(&from, &["add", "-A"]) && git(&from, &["commit", "-qm", "First"]));
            let add = ["-c", "protocol.file.allow=always", "submodule", "add", "-q", &from.to_string_lossy(), "inner"];
            assert!(git(&outer, &add));
            begins(&outer.join("inner"), &[], &[]);
            outer.join("inner")
        }),
        &works,
    );
    has(Here::repo("one that has another inside", &[], &[]), &|it| {
        it.write("inner/x.txt", "x\n");
        begins(&it.root.join("inner"), &[], &[]);
        assert!(
            git(&it.root.join("inner"), &["add", "-A"]) && git(&it.root.join("inner"), &["commit", "-qm", "Inner"])
        );
        it.git(&["add", "inner"]);
        it.git(&["commit", "-qm", "With it"]);
        works(it);
        it.edits(&["inner/x.txt"], "y\n");
        assert!(git(&it.root.join("inner"), &["commit", "-qam", "Inner two"]));
        it.turn(&["inner"], |_| {});
        it.looks();
        it.git(&["rm", "-q", "--cached", "inner"]);
        it.turn(&["inner"], |_| {});
    });
    // Git does not trust a folder of somebody else.
    has(Here::repo("a folder of somebody else", &[], &[]), &|it| {
        works(it);
        unsafe { env::set_var("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1") };
        it.looks();
        it.edits(&["a.txt"], "three\n");
        unsafe { env::remove_var("GIT_TEST_ASSUME_DIFFERENT_OWNER") };
        it.looks();
    });
    // As when it lies on another computer, and the way there breaks.
    has(Here::repo("one that is not there for a while", &[], &[]), &|it| {
        works(it);
        let away = it.room.path().join("away");
        fs::rename(&it.root, &away).unwrap();
        it.looks();
        it.edits(&["a.txt"], "nowhere\n");
        let _ = fs::remove_dir_all(&it.root);
        fs::rename(&away, &it.root).unwrap();
        it.looks();
        let (objects, off) = (it.root.join(".git/objects"), it.room.path().join("objects"));
        fs::rename(&objects, &off).unwrap();
        it.looks();
        it.edits(&["src/deep/b.txt"], "half\n");
        let _ = fs::remove_dir_all(&objects);
        fs::rename(&off, &objects).unwrap();
        it.looks();
    });

    has(Here::repo("names", &[], &[]), &names);
    has(Here::repo("files that come and go", &[], &[]), &come_and_go);
    has(Here::repo("text=auto", &[], &[]), &|it| {
        it.write(".gitattributes", "* text=auto\n*.crlf text eol=crlf\n*.id ident\n*.dat binary\n");
        for (path, text) in
            [("dos.txt", "1\r\n2\r\n"), ("mixed.txt", "1\r\n2\n"), ("x.crlf", "1\n2\n"), ("y.id", "$Id$\n")]
        {
            it.write(path, text);
        }
        it.git(&["add", "-A"]);
        it.git(&["commit", "-qm", "Ends"]);
        works(it);
        it.edits(&["dos.txt", "mixed.txt", "x.crlf", "y.id"], "0\r\n");
        it.edits(&["dos.txt", "mixed.txt", "x.crlf", "y.id"], "0\n");
        it.looks();
        // In the middle of a turn another file says how they are kept.
        it.turn(
            &["dos.txt", ".gitattributes", "mixed.txt", "src/.gitattributes", "src/deep/b.txt"],
            |path| match path {
                ".gitattributes" => it.write(path, "* -text\n"),
                "src/.gitattributes" => it.write(path, "*.txt text\n"),
                _ => it.write(path, "9\r\n8\r\n"),
            },
        );
    });
    for word in ["true", "input"] {
        has(Here::repo(&format!("autocrlf={word}"), &[], &[("core.autocrlf", word)]), &|it| {
            works(it);
            it.edits(&["a.txt", "dos.txt"], "1\r\n2\r\n");
            it.git(&["config", "core.autocrlf", "false"]);
            it.edits(&["a.txt", "dos.txt"], "3\r\n");
        });
    }
    // The first is the person's own, the second only the folder's, and the third says no.
    has(Here::repo("filters", &[], &[("filter.theirs.clean", "tr a-z A-Z"), ("filter.no.clean", "false")]), &|it| {
        let global = env::var_os("GIT_CONFIG_GLOBAL").unwrap();
        let was = fs::read(&global).unwrap();
        for (name, value) in [
            ("filter.own.clean", "tr a-z n-za-m"),
            ("filter.own.smudge", "tr a-z n-za-m"),
            ("filter.no.clean", "false"),
            ("filter.no.required", "true"),
        ] {
            it.git(&["config", "--global", name, value]);
        }
        it.write(".gitattributes", "*.own filter=own\n*.theirs filter=theirs\n*.no filter=no\n");
        works(it);
        it.edits(&["x.own", "y.theirs", "a.txt", "x.own", "z.no", "a.txt"], "some words\n");
        it.looks();
        fs::remove_file(it.root.join("z.no")).unwrap();
        it.looks();
        it.git(&["config", "filter.own.clean", "cat"]);
        it.edits(&["x.own", "a.txt"], "more words\n");
        fs::write(global, was).unwrap();
    });
    has(Here::repo("attributes in other places", &[], &[]), &|it| {
        it.write(".git/info/attributes", "*.txt text\n");
        it.edits(&["a.txt", "dos.txt"], "1\r\n");
        it.write("ways", "*.txt -text\n*.more text\n");
        fs::remove_file(it.root.join(".git/info/attributes")).unwrap();
        it.git(&["config", "core.attributesFile", &it.root.join("ways").to_string_lossy()]);
        it.edits(&["a.txt", "dos.txt", "x.more"], "2\r\n");
    });
    goes_out(&mut has);
    all
}

fn names(it: &Here) {
    let long = format!("{}/{}.txt", "a".repeat(60), "b".repeat(60));
    let mut names =
        vec!["with space.txt", "it's.txt", "för 日本 кофе.txt", "-dash.txt", "[a].txt", "#x", " y", "HEAD", &long];
    if cfg!(not(windows)) {
        names.extend([
            "\"quoted\".txt",
            "\"begins",
            "back\\slash.txt",
            "tab\there.txt",
            "two\nlines.txt",
            "ends\r",
            ":(top)x",
            "z ",
        ]);
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let bad = it.root.join(std::ffi::OsStr::from_bytes(b"no-\xff-words.txt"));
            // A Mac takes no such name.
            let _ = fs::write(bad, "bad\n");
        }
    }
    it.edits(&names, "one\n");
    it.looks();
    it.git(&["add", "-A"]);
    it.git(&["commit", "-qm", "Names"]);
    it.edits(&names, "two\n");
    it.looks();
    // Other capitals, and the other way to write the same letter.
    it.turn(&["A.TXT", "fo\u{308}r.txt"], |path| {
        let _ = fs::rename(it.root.join("a.txt"), it.root.join("A.TXT"));
        it.write(path, "other\n");
    });
}

fn come_and_go(it: &Here) {
    it.turn(
        &["gone.txt", "a.txt", "src/deep", "folder/x.txt", "src/deep/b.txt", "deep", "../outside.txt", "empty"],
        |path| match path {
            // Written and gone at once.
            "gone.txt" => {
                it.write(path, "gone");
                fs::remove_file(it.root.join(path)).unwrap();
            }
            "src/deep" => {}
            "deep" => fs::create_dir(it.root.join(path)).unwrap(),
            "empty" => it.write(path, ""),
            "../outside.txt" => fs::write(it.room.path().join("outside.txt"), "out").unwrap(),
            _ => it.write(path, format!("{path}\n")),
        },
    );
    it.looks();
    // A file where a folder was, and a folder where a file was.
    it.turn(&["folder", "a.txt/b.txt", "bin.dat"], |path| {
        let at = it.root.join(path);
        let _ = fs::remove_dir_all(&at);
        match path {
            "a.txt/b.txt" => fs::remove_file(it.root.join("a.txt")).unwrap(),
            "bin.dat" => return fs::remove_file(&at).unwrap(),
            _ => {}
        }
        it.write(path, "other\n");
    });
    it.looks();
    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        it.turn(&["nowhere", "there", "src/deep/b.txt", "shut", "after.txt"], |path| {
            let at = it.root.join(path);
            match path {
                "nowhere" => symlink("is not", at).unwrap(),
                "there" => symlink("src/deep/b.txt", at).unwrap(),
                "shut" => {
                    it.write(path, "shut\n");
                    fs::set_permissions(at, fs::Permissions::from_mode(0o0)).unwrap();
                }
                "src/deep/b.txt" => fs::set_permissions(at, fs::Permissions::from_mode(0o755)).unwrap(),
                _ => it.write(path, "after\n"),
            }
        });
        it.looks();
        fs::set_permissions(it.root.join("shut"), fs::Permissions::from_mode(0o644)).unwrap();
    }
    // Somebody commits in the middle of a turn, and it goes on.
    it.turn(&["a1.txt", "a2.txt", "a3.txt"], |path| {
        it.write(path, "in between\n");
        if path == "a2.txt" {
            it.git(&["add", "-A"]);
            it.git(&["commit", "-qm", "In between"]);
            it.look(Span::Folder);
        }
    });
    // More than Nova copies.
    it.turn(&["large.bin"], |path| {
        it.write(path, vec![7; (32 << 20) + 1]);
        // It is known by its size and time.
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        fs::File::options().write(true).open(it.root.join(path)).unwrap().set_modified(time).unwrap();
    });
}

/// Where a branch goes, from everything that can decide it.
fn goes_out(has: &mut impl FnMut(Here, &dyn Fn(&Here))) {
    let commits = |it: &Here, words: &[&str]| {
        for word in words {
            it.git(&["commit", "-q", "--allow-empty", "-m", word]);
        }
    };
    has(Here::repo("a branch that was never sent", &[], &[]), &|it| {
        it.looks();
        far(it, "origin");
        it.looks();
        it.git(&["push", "-q", "origin", "main"]);
        it.looks();
        commits(it, &["On main"]);
        it.looks();
        it.git(&["switch", "-qc", "feature/pay"]);
        commits(it, &["Two\n\nwith a body\n\nof two parts", "Three", "Fourth: ümlaut 日本"]);
        it.looks();
        it.git(&["push", "-q", "origin", "feature/pay"]);
        it.looks();
        commits(it, &["Five"]);
        it.looks();
        it.git(&["pack-refs", "--all"]);
        it.git(&["gc", "-q"]);
        it.looks();
        // One of the same name in another place: the short name is another then.
        it.git(&["tag", "feature/pay"]);
        it.looks();
        it.git(&["tag", "-d", "feature/pay"]);
        it.git(&["branch", "origin/main"]);
        it.git(&["tag", "HEAD"]);
        it.looks();
    });
    has(Here::repo("one commit", &[], &[]), &|it| {
        far(it, "origin");
        it.git(&["push", "-q", "origin", "main"]);
        it.git(&["switch", "-qc", "One"]);
        commits(it, &["Only one\n\nBody of it.\n\n- a\n- b\n"]);
        it.looks();
        it.git(&["commit", "-q", "--amend", "--allow-empty", "-m", "  Spaces  \nand a second line\n\nbody"]);
        it.looks();
        it.git(&["commit", "-q", "--amend", "--allow-empty", "--allow-empty-message", "-m", ""]);
        it.looks();
        it.git(&["reset", "-q", "--hard", "HEAD~1"]);
        it.looks();
    });
    has(Here::repo("many ways out", &[], &[]), &|it| {
        for name in ["upstream", "b/slash", "Fork"] {
            far(it, name);
            it.git(&["push", "-q", name, "main"]);
        }
        it.git(&["switch", "-qc", "work"]);
        commits(it, &["One", "Two"]);
        it.looks();
        it.git(&["config", "remote.pushDefault", "Fork"]);
        it.looks();
        it.git(&["config", "remote.pushDefault", "not there"]);
        it.looks();
        it.git(&["config", "branch.work.remote", "b/slash"]);
        it.looks();
        it.git(&["config", "--unset", "remote.pushDefault"]);
        it.looks();
        it.git(&["config", "branch.work.pushRemote", "upstream"]);
        it.looks();
        it.git(&["config", "--add", "branch.work.pushRemote", "Fork"]);
        it.looks();
        it.git(&["config", "branch.work.remote", "."]);
        it.git(&["config", "--unset-all", "branch.work.pushRemote"]);
        it.looks();
        // Which branch the others start from there.
        it.git(&["push", "-q", "b/slash", "work:trunk"]);
        it.git(&["remote", "set-head", "b/slash", "trunk"]);
        it.looks();
        it.git(&["symbolic-ref", "refs/remotes/b/slash/HEAD", "refs/remotes/b/slash/gone"]);
        it.looks();
        it.git(&["symbolic-ref", "refs/remotes/b/slash/HEAD", "refs/heads/main"]);
        it.looks();
        it.git(&["update-ref", "--no-deref", "refs/remotes/b/slash/HEAD", "HEAD"]);
        it.looks();
        it.git(&["update-ref", "-d", "refs/remotes/b/slash/main"]);
        it.looks();
        it.git(&["remote", "remove", "b/slash"]);
        it.looks();
        // A place that is only a name in the settings, and one that was named without anything.
        it.git(&["config", "remote.aaa.prune", "true"]);
        it.looks();
        it.write(
            ".git/config",
            [
                fs::read(it.root.join(".git/config")).unwrap(),
                b"[branch \"work\"]\n\tremote\n[remote \"origin\"]\n".to_vec(),
            ]
            .concat(),
        );
        it.looks();
    });
    has(Here::repo("a very long branch", &[], &[]), &|it| {
        far(it, "origin");
        it.git(&["push", "-q", "origin", "main:master"]);
        it.git(&["switch", "-qc", "long"]);
        let all: Vec<String> = (0..70).map(|n| format!("Commit {n}")).collect();
        commits(it, &all.iter().map(String::as_str).collect::<Vec<_>>());
        it.looks();
        // Both went on, and one took the other in.
        it.git(&["push", "-q", "origin", "long~10:long"]);
        it.looks();
        it.git(&["switch", "-q", "main"]);
        commits(it, &["Beside it"]);
        it.git(&["push", "-q", "origin", "main:master"]);
        it.looks();
        it.git(&["switch", "-q", "long"]);
        it.git(&["merge", "-q", "--no-ff", "-m", "Both", "main"]);
        it.looks();
        it.git(&["reset", "-q", "--hard", "long~65"]);
        it.looks();
    });
    has(Here::repo("nobody's name", &[], &[]), &|it| {
        works(it);
        it.git(&["config", "--unset", "user.name"]);
        it.git(&["config", "--unset", "user.email"]);
        it.looks();
        it.git(&["config", "user.name", " ; "]);
        it.git(&["config", "user.email", "x@example.com"]);
        it.looks();
        it.git(&["config", "user.name", "Kim"]);
        it.looks();
    });
    has(Here::repo("a branch without its commit", &[], &[]), &|it| {
        it.git(&["switch", "-q", "--orphan", "alone"]);
        works(it);
        it.write(".git/HEAD", "ref: refs/heads/nowhere\n");
        it.looks();
        it.write(".git/HEAD", "ref: refs/other/x\n");
        it.git(&["update-ref", "refs/other/x", "main"]);
        it.looks();
    });
}

struct Luck(u64);

impl Luck {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

/// An agent, its commands and a person in a terminal, one after another.
fn storm(seed: u64) -> Here {
    let mut luck = Luck(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let settings: &[(&str, &str)] = [&[][..], &[("core.autocrlf", "true")], &[("index.version", "4")]][luck.below(3)];
    let mut it = Here::repo(&format!("storm {seed}"), &[], settings);
    far(&it, "origin");
    let files = ["a.txt", "src/deep/b.txt", "src/c.txt", "new.txt", "bin.dat", "x/y/z.txt"];
    let ends = ["\n", "\r\n"][luck.below(2)];
    for n in 0..60 {
        let text = format!("step {n}{ends}");
        let some: Vec<&str> = (0..1 + luck.below(3)).map(|_| files[luck.below(files.len())]).collect();
        it.says("step", &n);
        match luck.below(16) {
            0..=4 => it.edits(&some, &text),
            5 => it.turn(&[], |_| {}),
            6 => it.write(some[0], &text),
            7 => drop(fs::remove_file(it.root.join(some[0]))),
            8 => {
                it.git(&["add", "-A"]);
                it.git(&["commit", "-qm", &format!("Commit {n}")]);
            }
            9 => it.git(&["push", "-q", "origin", "HEAD"]),
            10 => it.git(&["switch", "-qc", &format!("branch{n}")]),
            11 => it.git(&["switch", "-q", "main"]),
            12 => it.git(&["gc", "-q"]),
            13 => it.write(".gitattributes", ["* text=auto\n", "* -text\n", "*.txt text eol=crlf\n"][luck.below(3)]),
            14 => it.shelf = shelf(it.room.path()),
            _ => {
                // While the agent works somebody looks.
                it.turn(&some, |path| {
                    it.write(path, &text);
                    it.look(Span::Last);
                });
            }
        }
        it.settles();
        for span in [Span::Folder, Span::Last, Span::Branch] {
            it.look(span);
        }
    }
    it
}

fn main() {
    let room = tempfile::tempdir().unwrap();
    let settings = room.path().join("settings");
    fs::write(&settings, "").unwrap();
    // Nothing of this computer, and each commit has the same name in every run.
    for (name, value) in [
        ("GIT_CONFIG_GLOBAL", settings.to_str().unwrap()),
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_AUTHOR_DATE", "1700000000 +0100"),
        ("GIT_COMMITTER_DATE", "1700000000 +0100"),
    ] {
        // Safety: nothing else runs in this program.
        unsafe { env::set_var(name, value) };
    }
    let seeds = env::args().nth(1).map_or(1, |it| it.parse().unwrap());
    for it in odd().into_iter().chain((1..=seeds).map(storm)) {
        println!("{}", it.ends());
    }
}
