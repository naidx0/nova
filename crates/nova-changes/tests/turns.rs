//! One git for all files of a turn: it says of each what one git for each said, and it is over with the turn.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_model::{RunId, ThingId, changes::*};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use world::*;

/// How it was asked before: one git for what was there, and one for what is there now.
struct Asks {
    root: PathBuf,
    tree: String,
    index: PathBuf,
}

impl Asks {
    fn git(&self, args: &[&str]) -> Option<String> {
        let mut git = std::process::Command::new(nova_changes::find("git").unwrap());
        let own = self.index.parent().unwrap();
        git.current_dir(&self.root).args(args).env("GIT_OBJECT_DIRECTORY", own.join("objects"));
        if own.join("git").is_dir() {
            git.env("GIT_DIR", own.join("git")).env("GIT_WORK_TREE", &self.root);
        }
        let said = git.env("GIT_INDEX_FILE", &self.index).output().unwrap();
        said.status
            .success()
            .then(|| String::from_utf8(said.stdout).unwrap().trim().to_owned())
            .filter(|it| !it.is_empty())
    }

    fn was(&self, path: &str) -> Option<String> {
        self.git(&["rev-parse", "--verify", "--quiet", &format!("{}:{path}", self.tree)])
    }

    fn is(&self, path: &str) -> Option<String> {
        let there = self.root.join(path);
        let is_file = fs::symlink_metadata(&there).is_ok_and(|it| it.is_file()) && fs::read(&there).is_ok();
        is_file.then(|| self.git(&["hash-object", &format!("--path={path}"), &there.to_string_lossy()])).flatten()
    }
}

/// What Nova noted of this folder: of each turn its name, the tree before it, and its steps. First in the whole, then in lines
/// after it.
fn all_noted(room: &Path) -> (PathBuf, Vec<(String, String, Vec<serde_json::Value>)>) {
    let own = fs::read_dir(room.join("nova")).unwrap().map(|it| it.unwrap().path());
    let own = own.filter(|it| it.join("state.json").exists()).last().unwrap();
    let whole: serde_json::Value = serde_json::from_slice(&fs::read(own.join("state.json")).unwrap()).unwrap();
    let word = |it: &serde_json::Value| it.as_str().unwrap().to_owned();
    let job = |it: &serde_json::Value| {
        (word(&it["run"]), word(&it["before"]["tree"]), it["steps"].as_array().cloned().unwrap_or_default())
    };
    let mut all: Vec<_> = whole["jobs"].as_array().unwrap().iter().map(job).collect();
    for line in fs::read_to_string(own.join("steps.jsonl")).unwrap_or_default().lines() {
        let line: serde_json::Value = serde_json::from_str(line).unwrap();
        let note = &line["note"];
        if note["begins"].is_array() {
            all.push(job(&note["begins"][0]));
        } else if note["step"].is_array() {
            let run = word(&note["step"][0]);
            all.iter_mut().find(|it| it.0 == run).unwrap().2.push(note["step"][1].clone());
        }
    }
    (own, all)
}

/// The last one.
fn noted(room: &Path) -> (PathBuf, String, Vec<serde_json::Value>) {
    let (own, mut all) = all_noted(room);
    let (_, tree, steps) = all.pop().unwrap();
    (own, tree, steps)
}

/// Every file is written by `writes`, and of each it is noted what git says of it, the way it was asked before.
fn same(name: &str, w: &World, paths: &[&str], writes: impl Fn(&str)) {
    let run = RunId::new();
    w.book.begins(w.thing, run).unwrap();
    let (own, tree, _) = noted(w.room.path());
    let index = own.join(format!("index-{}", std::process::id()));
    let asks = Asks { root: w.root.clone(), tree, index };
    let mut first = BTreeMap::new();
    let mut said = vec![];
    for (n, path) in paths.iter().enumerate() {
        writes(path);
        w.book.step(run, None, Some(&w.root.join(path)), "Because").unwrap();
        let was = if first.insert(*path, ()).is_none() { asks.was(path) } else { None };
        said.push((path.to_string(), was, asks.is(path)));
        // Somebody looks while the agent works.
        if n == paths.len() / 2 {
            w.look(Span::Folder);
        }
    }
    let (_, _, steps) = noted(w.room.path());
    let word = |it: &serde_json::Value| it.as_str().map(str::to_owned);
    let steps: Vec<_> =
        steps.iter().map(|it| (word(&it["path"]).unwrap(), word(&it["was"]), word(&it["is"]))).collect();
    assert_eq!(steps, said, "{name}");
    // What is there now can be shown later, so it is kept.
    for id in steps.iter().filter_map(|it| it.2.as_ref()) {
        assert!(asks.git(&["cat-file", "-t", id]).is_some(), "{name}: {id} is not kept");
    }
    w.book.ends(run).unwrap();
}

fn names() -> Vec<&'static str> {
    let mut names =
        vec!["a.txt", "with space.txt", "f\u{fc}r \u{65e5}\u{672c}.txt", "deep/er/x.txt", "-dash", " y", "a.txt"];
    if cfg!(not(windows)) {
        names.extend([
            "two\nlines.txt",
            "ends\r",
            "\"quoted\"",
            "\"begins",
            "back\\slash",
            "tab\t",
            ":(top)x",
            "a.txt",
        ]);
    }
    names
}

#[test]
fn one_git_for_a_turn_says_of_every_file_what_one_for_each_said() {
    type Kind = (&'static str, fn() -> World);
    let kinds: [Kind; 9] = [
        ("a repository", World::new),
        ("no commit yet", || World::empty(&[])),
        ("no repository", World::plain),
        ("version 4", || World::with(&[("index.version", "4")])),
        ("split", || World::with(&[("core.splitIndex", "true")])),
        ("without a sum", || World::with(&[("index.skipHash", "true")])),
        ("autocrlf", || World::with(&[("core.autocrlf", "true")])),
        ("text=auto", || {
            let w = World::new();
            w.write(".gitattributes", "* text=auto\n*.txt eol=crlf\n");
            w
        }),
        ("a filter that says no", || {
            let w = World::new();
            w.write(".gitattributes", "deep/** filter=no\n");
            w.git(&["config", "--global", "filter.no.clean", "false"]);
            w
        }),
    ];
    for (name, make) in kinds {
        let w = make();
        for text in ["one\n", "two\r\n"] {
            same(name, &w, &names(), |path| w.write(path, [text.as_bytes(), path.as_bytes()].concat()));
        }
    }
}

/// What lies in a folder without git goes into one pack the first time, and what git turns into another form does not. It is what git
/// itself makes of the same files.
#[test]
fn all_that_is_noted_of_a_folder_at_once_is_what_git_makes_of_it() {
    let odd: Vec<u8> = (0..600).flat_map(|n| [1 + (n % 7) as u8, b'x', b'\r', b'\n']).collect();
    let wide: Vec<u8> = b"one\r\ntwo\r\n".iter().flat_map(|it| [*it, 0]).collect();
    let texts: [(&str, &[u8]); 11] = [
        ("lf", b"one\ntwo\n"),
        ("crlf", b"one\r\ntwo\r\n"),
        ("mixed", b"one\ntwo\r\n"),
        ("lone", b"one\rtwo\r\n"),
        ("zero", b"\0one\r\ntwo\r\n"),
        ("odd", &odd),
        ("nothing", b""),
        ("letter", b"1"),
        ("sign", b"\r"),
        ("id", b"$Id$\nsmall\n"),
        ("wide", &wide),
    ];
    let attributes = "*.a text\n*.b -text\n*.c eol=crlf\n*.d filter=loud\n*.e text=auto\n*.f ident\n\
                      *.h working-tree-encoding=UTF-16LE\n";
    for ends in ["false", "true", "input"] {
        for attributes in ["", attributes] {
            world::alone();
            let set = std::env::var_os("GIT_CONFIG_GLOBAL").unwrap();
            fs::write(set, format!("[core]\nautocrlf = {ends}\n[filter \"loud\"]\nclean = tr a-z A-Z\n")).unwrap();
            let w = World::plain();
            w.write(".gitattributes", attributes);
            for (name, text) in texts {
                for kind in ["a", "b", "c", "d", "e", "f", "g", "h"] {
                    // Each of the first starts a program, and of the others git wants letters of two bytes.
                    if kind == "d" && name != "crlf" || kind == "h" && name != "wide" {
                        continue;
                    }
                    // None of them is another one's twin.
                    let more: &[u8] = if name == "wide" { b"z\0" } else { b"z" };
                    (0..2)
                        .for_each(|n| w.write(&format!("{kind}/{name}-{n}.{kind}"), [text, &more.repeat(n)].concat()));
                }
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::{PermissionsExt, symlink};
                symlink("lf-0.g", w.root.join("g/link")).unwrap();
                fs::set_permissions(w.root.join("g/lf-1.g"), fs::Permissions::from_mode(0o755)).unwrap();
            }
            w.book.begins(w.thing, RunId::new()).unwrap();
            let (own, tree, _) = noted(w.room.path());

            let theirs = w.room.path().join("theirs");
            let git = |args: &[&str], store: Option<&Path>| {
                let mut git = std::process::Command::new(nova_changes::find("git").unwrap());
                git.current_dir(&w.root).args(args).env("GIT_DIR", &theirs).env("GIT_WORK_TREE", &w.root);
                store.map(|it| git.env("GIT_OBJECT_DIRECTORY", it));
                let said = git.output().unwrap();
                assert!(said.status.success(), "{args:?}: {}", String::from_utf8_lossy(&said.stderr));
                String::from_utf8(said.stdout).unwrap()
            };
            git(&["init", "-q"], None);
            git(&["add", "-A"], None);
            let what = format!("`core.autocrlf={ends}`, attributes {attributes:?}");
            let all = |tree: &str, store: Option<&Path>| git(&["ls-tree", "-r", tree], store);
            let objects = own.join("objects");
            let its = git(&["write-tree"], None);
            assert_eq!(all(&tree, Some(&objects)), all(its.trim(), None), "{what}");
            // Each of them is there.
            git(&["rev-list", "--objects", "--quiet", &tree], Some(&objects));
        }
    }
}

/// The git of a turn has read the settings when it began, and a file in which nothing stood yet is in no list that git gives.
#[test]
fn the_first_setting_that_a_person_ever_makes_counts_at_once() {
    let kinds: [(&str, fn() -> World); 2] = [("a repository", World::new), ("no repository", World::plain)];
    for (name, make) in kinds {
        world::alone();
        fs::write(std::env::var_os("GIT_CONFIG_GLOBAL").unwrap(), "").unwrap();
        let w = make();
        w.write(".gitattributes", "*.txt filter=loud\n");
        same(name, &w, &["a.txt", "b.txt"], |path| {
            if path == "b.txt" {
                run(w.room.path(), &["config", "--global", "filter.loud.clean", "tr a-z A-Z"]);
            }
            w.write(path, "one\n");
        });
    }
}

/// Three agents in one project, a person who looks, writes and commits, in any order. Of each file each turn knows what was there
/// when that turn began.
#[test]
fn turns_that_go_on_at_once_each_know_what_was_there_before_them() {
    for seed in 1..=if cfg!(windows) { 2 } else { 12_u64 } {
        let w = match seed % 3 {
            0 => World::plain(),
            1 => World::empty(&[]),
            _ => World::new(),
        };
        let mut luck = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        let mut below = |n: u64| {
            luck ^= luck << 13;
            luck ^= luck >> 7;
            luck ^= luck << 17;
            luck % n
        };
        let mut going: Vec<Option<RunId>> = vec![None; 3];
        for n in 0..60 {
            let path = ["a.txt", "b.txt", "deep/c.txt", "deep/er/d.txt", "e.txt"][below(5) as usize];
            let which = below(3) as usize;
            match (below(10), going[which]) {
                (0, _) => drop(w.look(Span::Folder)),
                (1, _) => w.write(path, format!("mine {n}\n")),
                (2, _) => drop(fs::remove_file(w.root.join(path))),
                (3, _) if seed % 3 > 0 => {
                    w.git(&["add", "-A"]);
                    w.git(&["commit", "-q", "--allow-empty", "-m", "By hand"]);
                }
                (4 | 5, Some(run)) => {
                    w.book.ends(run).unwrap();
                    going[which] = None;
                }
                (_, Some(run)) => {
                    w.write(path, format!("agent {}\n", below(4)));
                    w.book.step(run, None, Some(&w.root.join(path)), "").unwrap();
                }
                (_, None) => {
                    let run = RunId::new();
                    w.book.begins(ThingId::new(), run).unwrap();
                    going[which] = Some(run);
                }
            }
        }
        let (own, all) = all_noted(w.room.path());
        let index = own.join(format!("index-{}", std::process::id()));
        let mut asks = Asks { root: w.root.clone(), tree: String::new(), index };
        let mut count = 0;
        for (run, tree, steps) in all {
            asks.tree = tree;
            let mut first = std::collections::BTreeSet::new();
            for step in steps {
                let path = step["path"].as_str().unwrap().to_owned();
                let was = if first.insert(path.clone()) { asks.was(&path) } else { None };
                assert_eq!(step["was"].as_str(), was.as_deref(), "seed {seed}, {run}, {path}");
                count += 1;
            }
        }
        assert!(count > 5, "seed {seed}: {count} steps");
    }
}

/// It dies at the first file that it cannot open. The next one is noted all the same.
#[test]
fn a_file_that_git_cannot_open_holds_none_of_the_others_up() {
    let w = World::new();
    fs::create_dir(w.root.join("folder")).unwrap();
    let paths =
        ["1.txt", "gone.txt", "2.txt", "folder", "3.txt", "nowhere", "4.txt", "shut.txt", "5.txt", "empty", "6.txt"];
    let mut held = std::cell::RefCell::new(None::<fs::File>);
    same("odd files", &w, &paths, |path| match path {
        "gone.txt" => {
            w.write(path, "gone");
            fs::remove_file(w.root.join(path)).unwrap();
        }
        "folder" => {}
        #[cfg(unix)]
        "nowhere" => std::os::unix::fs::symlink("is not", w.root.join(path)).unwrap(),
        // Another program has it, and lets nobody read.
        #[cfg(windows)]
        "shut.txt" => {
            use std::os::windows::fs::OpenOptionsExt;
            w.write(path, "shut");
            *held.borrow_mut() = Some(fs::File::options().read(true).share_mode(0).open(w.root.join(path)).unwrap());
        }
        #[cfg(unix)]
        "shut.txt" => {
            w.write(path, "shut");
            let shut = std::os::unix::fs::PermissionsExt::from_mode(0o0);
            fs::set_permissions(w.root.join(path), shut).unwrap();
        }
        "empty" => w.write(path, ""),
        _ => w.write(path, path),
    });
    held.get_mut().take();
    let look = w.look(Span::Last);
    for path in ["1.txt", "2.txt", "3.txt", "4.txt", "5.txt", "6.txt", "empty"] {
        assert!(look.files.iter().any(|it| it.path == path), "{path} is not in {look:#?}");
    }
}

/// A folder can come from anywhere. What says there how files are kept may have no end, or never say anything.
#[cfg(unix)]
#[test]
fn a_folder_whose_attributes_have_no_end_holds_nothing_up() {
    for at in [".gitattributes", "deep/.gitattributes", ".git/info/attributes"] {
        let w = World::new();
        w.write("deep/x.txt", "x\n");
        // As much as nobody writes there. With `/dev/zero` this test would take all memory when it is red.
        let large = w.room.path().join("large");
        fs::File::create(&large).unwrap().set_len(1 << 30).unwrap();
        fs::create_dir_all(w.root.join(at).parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&large, w.root.join(at)).unwrap();
        let began = std::time::Instant::now();
        w.job(w.thing, &[("deep/x.txt", "1\n", "One"), ("deep/y.txt", "2\n", "Two")]);
        assert_eq!(
            w.look(Span::Last)
                .files
                .iter()
                .filter(|it| it.path.starts_with("deep/") && it.path.ends_with("txt"))
                .count(),
            2
        );
        println!("{at}: {:?}, {} MB", began.elapsed(), held());
        assert!(held() < 500, "{at}: Nova read all of it");
    }
}

/// The most memory that this program ever had, in MB.
#[cfg(unix)]
fn held() -> i64 {
    let of = fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = of.lines().find_map(|it| it.strip_prefix("VmHWM:"));
    line.and_then(|it| it.trim().trim_end_matches(" kB").parse::<i64>().ok()).unwrap_or(0) / 1024
}

/// On Windows nobody can take a folder away in which a program runs.
#[test]
fn the_folder_can_go_as_soon_as_the_turn_is_over() {
    for round in 0..5 {
        let w = World::new();
        w.job(w.thing, &[("a.txt", "1\n", "One"), ("b.txt", "2\n", "Two")]);
        let away = w.room.path().join("away");
        fs::rename(&w.root, &away).unwrap_or_else(|e| panic!("round {round}: {e}"));
        fs::remove_dir_all(&away).unwrap_or_else(|e| panic!("round {round}: {e}"));

        let w = World::new();
        let (shelf, at) = (shelf(w.room.path(), None), w.room.path().join("copy"));
        shelf.copy(&w.root, &at).unwrap();
        let book = shelf.book(&at).unwrap();
        let (thing, run) = (ThingId::new(), RunId::new());
        book.begins(thing, run).unwrap();
        fs::write(at.join("a.txt"), "helper\n").unwrap();
        book.step(run, None, Some(&at.join("a.txt")), "").unwrap();
        // With its turn, or in the middle of it.
        if round % 2 == 0 {
            book.ends(run).unwrap();
        }
        shelf.throw(&at).unwrap();
        assert!(!at.exists(), "round {round}");
    }
}

/// Several are written within one thousandth of a second now, and a person reads them in the order in which that was done.
#[test]
fn files_of_one_moment_stand_in_the_order_in_which_they_were_written() {
    let w = World::new();
    let names: Vec<String> = (0..30).map(|n| format!("{}.txt", (n * 7) % 30)).collect();
    let edits: Vec<_> = names.iter().map(|it| (&**it, "x\n", &**it)).collect();
    w.job(w.thing, &edits);
    let look = w.look(Span::Last);
    let steps: Vec<_> = look.steps.iter().map(|it| it.words.clone()).filter(|it| !it.is_empty()).collect();
    assert_eq!(steps, names);
}

/// How a file is kept can change in the middle of a turn, by another file or by the settings.
#[test]
fn a_git_that_stays_knows_when_files_are_kept_in_another_way() {
    let w = World::new();
    let ways = ["* text\n", "* -text\n", "*.txt text\n"];
    let paths = ["a.txt", "ways", "a.txt", "deep/b.txt", "deep/ways", "deep/b.txt", "set", "a.txt", "info", "a.txt"];
    same("ways", &w, &paths, |path| match path {
        "ways" => w.write(".gitattributes", ways[0]),
        "deep/ways" => w.write("deep/.gitattributes", ways[1]),
        "set" => {
            fs::remove_file(w.root.join(".gitattributes")).unwrap();
            w.git(&["config", "core.autocrlf", "input"]);
        }
        "info" => w.write(".git/info/attributes", ways[1]),
        _ => w.write(path, "1\r\n2\r\n"),
    });
}
