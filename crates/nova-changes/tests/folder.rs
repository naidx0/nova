//! A folder that came from anywhere, with its `.git` in it. Its settings can name programs, and nobody said yes to them.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_model::changes::*;
use std::{fs, path::Path};
use world::*;

/// A line for a shell, that leaves a mark when it runs.
fn marks(ran: &Path, name: &str, then: &str) -> String {
    format!("echo {name} >>'{}'; {then}", ran.to_string_lossy().replace('\\', "/"))
}

/// A filter is a program too, and git starts it whenever a changed file is read.
#[test]
fn looking_at_a_folder_starts_no_filter_that_its_settings_name() {
    let w = World::new();
    let ran = w.room.path().join("ran");
    // One that was open before is asked again.
    let before = shelf(&w.room.path().join("before"), None).book(&w.root).unwrap();
    before.look(w.thing, Span::Folder, "").unwrap();
    w.git(&["config", "filter.x.clean", &marks(&ran, "clean", "cat")]);
    w.write(".gitattributes", "*.txt filter=x\n");
    w.write("a.txt", "one\n");
    w.git(&["hash-object", "a.txt"]);
    assert!(ran.exists(), "the program is one that git starts");
    fs::remove_file(&ran).unwrap();
    let after = shelf(&w.room.path().join("after"), None).book(&w.root).unwrap();
    for book in [before, after] {
        let look = book.look(w.thing, Span::Folder, "").unwrap();
        assert!(!ran.exists(), "nobody said yes to it");
        assert_eq!(look.files.iter().map(|it| &*it.path).collect::<Vec<_>>(), [".gitattributes"]);
        assert!(look.notes.iter().any(|it| it.starts_with("Not shown: a.txt.")), "{:?}", look.notes);
    }
}

/// Git goes there by itself. What it needs is there, so only the way to it can be the reason.
#[test]
fn git_is_not_asked_about_a_folder_whose_repository_lies_on_another_computer() {
    let w = World::new();
    let (kept, dot) = (w.room.path().join("kept"), w.root.join(".git"));
    fs::rename(&dot, &kept).unwrap();
    w.write("a.txt", "one\n");
    let looks = |name: &str| shelf(&w.room.path().join(name), None).book(&w.root).map(|_| ());
    fs::write(&dot, format!("gitdir: {}\n", kept.display())).unwrap();
    looks("here").unwrap();
    let far = if cfg!(windows) { "//nobody.invalid/there".to_owned() } else { format!("/{}", kept.display()) };
    fs::write(&dot, format!("gitdir: {far}\n")).unwrap();
    let no = looks("far").unwrap_err();
    assert!(no.words.contains("on another computer"), "{}", no.words);
}

/// The same with a piece that is missing, which git fetches with a program that the folder names.
#[test]
fn looking_at_a_folder_fetches_nothing_with_a_program_that_its_settings_name() {
    let w = World::new();
    let ran = w.room.path().join("ran");
    let blob = w.git(&["rev-parse", "HEAD:a.txt"]).trim().to_owned();
    fs::remove_file(w.root.join(".git/objects").join(&blob[..2]).join(&blob[2..])).unwrap();
    for (name, value) in [
        ("core.repositoryformatversion", "1"),
        ("extensions.partialClone", "origin"),
        ("remote.origin.url", "ssh://nobody.invalid/shop"),
        ("remote.origin.promisor", "true"),
        ("core.sshCommand", &*marks(&ran, "ssh", "false")),
    ] {
        w.git(&["config", name, value]);
    }
    w.write("a.txt", "one\n");
    let book = shelf(&w.room.path().join("other"), None).book(&w.root).unwrap();
    let no = book.look(w.thing, Span::Folder, "").unwrap_err();
    assert!(!ran.exists(), "nobody said yes to it");
    assert!(no.words.starts_with("A piece of this project is not on this computer"), "{}", no.words);
}

/// What such a filter keeps out of commits stays out: without it the file as one reads it would go in.
#[test]
fn a_file_whose_filter_does_not_run_is_in_no_commit() {
    let w = World::empty(&[("filter.hide.clean", "tr a-z b-za"), ("filter.hide.smudge", "tr b-za a-z")]);
    w.write(".gitattributes", "*.key filter=hide\n");
    w.write("my.key", "abc\n");
    w.write("a.txt", "one\n");
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "First"]);
    assert_eq!(w.git(&["cat-file", "blob", "HEAD:my.key"]), "bcd\n");
    w.write("my.key", "abcabc\n");
    w.write("new.key", "xy\n");
    w.write("a.txt", "two\n");
    let look = w.look(Span::Folder);
    assert_eq!(look.files.iter().map(|it| &*it.path).collect::<Vec<_>>(), ["a.txt"]);
    assert!(look.notes.iter().any(|it| it.starts_with("Not shown: my.key, new.key.")), "{:?}", look.notes);
    w.book.commit_all(w.thing, Span::Folder, "Two", &look.id).unwrap();
    assert_eq!(w.git(&["ls-tree", "-r", "--name-only", "HEAD"]), ".gitattributes\na.txt\nmy.key\n");
    assert_eq!(w.git(&["cat-file", "blob", "HEAD:my.key"]), "bcd\n");
    assert_eq!(w.read("my.key"), b"abcabc\n");
}

/// What the person named for themselves goes on, whatever the folder names for the same.
#[test]
fn a_filter_of_the_person_works_and_the_folder_cannot_put_another_in_its_place() {
    let w = World::new();
    let ran = w.room.path().join("ran");
    let settings = std::path::PathBuf::from(std::env::var_os("GIT_CONFIG_GLOBAL").unwrap());
    fs::write(&settings, "[filter \"up\"]\n\tclean = tr a-z A-Z\n\tsmudge = tr A-Z a-z\n").unwrap();
    w.git(&["config", "filter.up.clean", &marks(&ran, "clean", "cat")]);
    w.git(&["config", "filter.up.smudge", &marks(&ran, "smudge", "cat")]);
    w.write(".gitattributes", "*.up filter=up\n");
    w.write("b.up", "one\n");
    let look = w.look(Span::Folder);
    assert!(!ran.exists() && look.notes.is_empty(), "{:?}", look.notes);
    assert_eq!(w.lines(Span::Folder, "b.up"), ["+ONE"]);
    // With this one git would no longer ask theirs, and the file would go in as it lies there.
    w.git(&["config", "filter.up.process", &marks(&ran, "process", "false")]);
    w.write("c.up", "one\n");
    let look = w.look(Span::Folder);
    assert!(!ran.exists() && look.files.iter().all(|it| it.path != "c.up"), "{look:#?}");
    assert!(look.notes.iter().any(|it| it.starts_with("Not shown: ") && it.contains("c.up. ")), "{:?}", look.notes);
    fs::write(&settings, "").unwrap();
}

#[cfg(unix)]
mod unix {
    use super::*;
    use nova_changes::{Shelf, Tools, find};
    use std::{
        collections::BTreeSet,
        io::Write,
        os::unix::fs::PermissionsExt,
        process::{Command, Stdio},
    };

    fn program(at: &Path, text: &str) {
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::write(at, format!("#!/bin/sh\n{text}\n")).unwrap();
        fs::set_permissions(at, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// `git lfs install --local` writes its filter into the folder, and the program is the person's own.
    #[test]
    fn a_large_file_of_lfs_is_not_changed_until_it_is_and_goes_into_a_commit_as_its_pointer() {
        let w = World::empty(&[
            ("filter.lfs.clean", "git-lfs clean -- %f"),
            ("filter.lfs.smudge", "git-lfs smudge -- %f"),
            ("filter.lfs.required", "true"),
        ]);
        w.write(".gitattributes", "*.big filter=lfs\n");
        w.write("film.big", "a long film\n");
        w.git(&["add", "-A"]);
        w.git(&["commit", "-qm", "First"]);
        let pointer = |rev: &str| w.git(&["cat-file", "blob", &format!("{rev}:film.big")]);
        assert!(pointer("HEAD").starts_with("version pretend"), "{}", pointer("HEAD"));
        // The same bytes, written again.
        w.write("film.big", "a longer film\n");
        w.write("film.big", "a long film\n");
        let look = w.look(Span::Folder);
        assert!(look.files.is_empty() && look.notes.is_empty(), "{look:#?}");
        w.write("film.big", "a longer film\n");
        let look = w.look(Span::Folder);
        assert_eq!(look.files.len(), 1);
        w.book.commit_all(w.thing, Span::Folder, "Two", &look.id).unwrap();
        assert!(pointer("HEAD").starts_with("version pretend") && pointer("HEAD") != pointer("HEAD~1"));

        // It starts programs that its own settings name, also when the person has it for all folders.
        let ran = w.room.path().join("ran");
        w.git(&["config", "lfs.extension.x.clean", &marks(&ran, "extension", "cat")]);
        w.write("film.big", "another film\n");
        w.git(&["hash-object", "film.big"]);
        assert!(ran.exists(), "the program is one that it starts");
        fs::remove_file(&ran).unwrap();
        let look = w.look(Span::Folder);
        assert!(!ran.exists(), "nobody said yes to it");
        assert!(look.files.is_empty() && look.notes[0].starts_with("Not shown: film.big."), "{look:#?}");
    }

    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Call {
        /// By itself, or for somebody who only wants to see, keep or undo. Nothing that a folder names may start.
        Looks,
        /// The person pressed for just this, and it is as in a terminal.
        Pressed,
        /// A word of git's that Nova writes and never calls.
        Word,
    }
    use Call::*;

    /// Everything that Nova asks git for. A new one has no line here, and then these tests are red until somebody has
    /// thought about it.
    const CALLS: [(&str, Call); 48] = [
        ("add", Word),
        ("am", Word),
        ("branch", Looks),
        ("bundle", Looks),
        ("cat-file", Looks),
        ("check-attr", Looks),
        ("check-ref-format", Looks),
        ("cherry-pick", Word),
        ("clean", Word),
        // From a folder of this computer, and what comes of it is none of anybody's yet.
        ("clone", Looks),
        ("commit", Pressed),
        ("commit-tree", Looks),
        ("config", Looks),
        ("credential", Word),
        ("diff", Word),
        ("diff-tree", Looks),
        ("fetch", Word),
        ("for-each-ref", Looks),
        ("hash-object", Looks),
        ("init", Looks),
        ("log", Looks),
        ("ls-files", Looks),
        ("ls-tree", Looks),
        ("merge", Word),
        ("merge-base", Looks),
        ("merge-file", Looks),
        ("merge-ours", Word),
        ("merge-tree", Looks),
        // In the git folder that Nova made, from its own store into it. None of the person's settings count there.
        ("pack-objects", Looks),
        ("push", Pressed),
        ("read-tree", Looks),
        ("rebase", Word),
        // The one that `clone` left.
        ("remote", Looks),
        // The folder of that name. A newer git has a word for it, too.
        ("refs", Word),
        ("reset", Looks),
        // This and show-index only read objects.
        ("rev-list", Looks),
        ("rev-parse", Looks),
        ("revert", Word),
        ("show-index", Looks),
        ("status", Looks),
        ("switch", Pressed),
        ("symbolic-ref", Looks),
        ("update-index", Looks),
        // Only in a repository that Nova has just made.
        ("update-ref", Looks),
        ("var", Looks),
        ("version", Looks),
        ("worktree", Looks),
        ("write-tree", Looks),
    ];

    fn of(call: Call) -> BTreeSet<&'static str> {
        CALLS.iter().filter(|it| it.1 == call).map(|it| it.0).collect()
    }

    /// The first word of every text in the source that is a name of git's.
    #[test]
    fn whatever_is_asked_of_git_stands_in_the_table() {
        let builtin = run(Path::new("."), &["--list-cmds=builtins"]);
        let builtin: BTreeSet<&str> = builtin.lines().collect();
        let table: BTreeSet<&str> = CALLS.iter().map(|it| it.0).collect();
        let mut pressed = BTreeSet::new();
        for file in fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap() {
            let path = file.unwrap().path();
            let text = fs::read_to_string(&path).unwrap();
            for line in text.lines().filter(|it| !it.trim_start().starts_with("//")) {
                let words = line.split('"').skip(1).step_by(2).filter_map(|it| it.split(' ').next());
                for word in words.filter(|it| builtin.contains(it)) {
                    assert!(table.contains(word), "{word} in {} has no line in CALLS:\n{line}", path.display());
                }
                if let Some((_, rest)) = line.split_once(".pressed()") {
                    pressed.insert(rest.split('"').nth(1).unwrap_or(line).to_owned());
                }
            }
        }
        assert_eq!(pressed.iter().map(|it| &**it).collect::<BTreeSet<_>>(), of(Pressed));
    }

    /// Settings of a folder that git starts something by, and with what it does so. None: never from a folder's own
    /// settings, or only in front of a terminal, which Nova never gives it.
    const PLANTS: [(&str, &str, Option<&[&str]>); 21] = [
        ("filter.x.clean", "cat", Some(&["hash-object", "a.x"])),
        ("filter.x.smudge", "cat", Some(&["cat-file", "--filters", "HEAD:a.x"])),
        ("filter.p.process", "false", Some(&["hash-object", "a.p"])),
        ("diff.x.command", "true", Some(&["diff", "HEAD~", "HEAD", "--", "a.md"])),
        ("diff.y.textconv", "cat", Some(&["diff", "--no-ext-diff", "HEAD~", "HEAD", "--", "a.log"])),
        ("diff.external", "true", Some(&["diff", "HEAD~", "HEAD", "--", "a.txt"])),
        ("merge.x.driver", "false", Some(&["merge-tree", "--write-tree", "left", "right"])),
        ("core.fsmonitor", ":", Some(&["status"])),
        ("core.editor", ":", Some(&["config", "--edit"])),
        ("core.sshCommand", "false", Some(&["ls-remote", "ssh://nobody.invalid/x"])),
        ("core.gitProxy", "false", Some(&["ls-remote", "git://nobody.invalid/x"])),
        ("credential.helper", ":", Some(&["credential", "fill"])),
        ("gpg.program", "false", Some(&["commit-tree", "-S", "-m", "x", "HEAD^{tree}"])),
        ("gpg.x509.program", "false", Some(&["-c", "gpg.format=x509", "commit-tree", "-S", "-m", "x", "HEAD^{tree}"])),
        ("remote.origin.uploadpack", "false", Some(&["ls-remote", "origin"])),
        ("alias.x", "true", Some(&["x"])),
        ("alias.status", "true", None),
        ("core.alternateRefsCommand", "true", None),
        ("core.pager", "cat", None),
        ("pager.log", "cat", None),
        ("uploadpack.packObjectsHook", "false", None),
    ];

    /// One folder with all of them in it. Nova goes everywhere in it, and nothing starts until the person presses.
    #[test]
    fn nothing_that_a_folder_names_starts_while_nova_looks() {
        let w = World::empty(&[]);
        let (ran, room) = (w.room.path().join("ran"), w.room.path());
        let write = |at: &Path, text: &str| {
            for name in ["a.x", "a.p", "a.i", "a.md", "a.log", "a.txt"] {
                fs::write(at.join(name), format!("{text}\n")).unwrap();
            }
        };
        w.write(".gitattributes", "*.x filter=x\n*.p filter=p\n*.i filter=i\n*.md diff=x merge=x\n*.log diff=y\n");
        for (branch, text) in [("main", "one"), ("left", "two"), ("right", "three")] {
            if branch != "main" {
                w.git(&["switch", "-qC", branch, "main"]);
            }
            write(&w.root, text);
            w.git(&["add", "-A"]);
            w.git(&["commit", "-qm", text]);
        }
        run(room, &["init", "-q", "--bare", "far.git"]);
        w.git(&["remote", "add", "origin", &room.join("far.git").to_string_lossy()]);
        w.git(&["push", "-q", "origin", "main"]);

        // Every program that it can name.
        for (name, then, _) in PLANTS {
            let shell = if name.starts_with("alias.") || name == "credential.helper" { "!" } else { "" };
            // Some are given a line for a shell, and some the name of a file.
            let file = room.join("programs").join(name);
            program(&file, &marks(&ran, name, then));
            let own = name.starts_with("gpg.") || name == "core.gitProxy" || name == "diff.external";
            let value = if own { file.display().to_string() } else { format!("{shell}{}", marks(&ran, name, then)) };
            w.git(&["config", name, &value]);
        }
        let (more, file) = (room.join("more"), room.join("programs/include"));
        program(&file, &marks(&ran, "include.path", "cat"));
        fs::write(&more, format!("[filter \"i\"]\n\tclean = '{}'\n", file.display())).unwrap();
        w.git(&["config", "include.path", &more.to_string_lossy()]);
        for hook in
            ["post-index-change", "reference-transaction", "post-checkout", "pre-commit", "commit-msg", "pre-push"]
        {
            program(&room.join("hooks").join(hook), &marks(&ran, hook, ":"));
        }
        w.git(&["config", "core.hooksPath", &room.join("hooks").to_string_lossy()]);
        // The settings can also be those of one checkout alone.
        w.git(&["config", "extensions.worktreeConfig", "true"]);
        w.git(&["config", "--worktree", "filter.x.clean", &marks(&ran, "filter.x.clean", "cat")]);
        let began = || {
            let all = fs::read_to_string(&ran).unwrap_or_default();
            let _ = fs::remove_file(&ran);
            all.lines().map(str::to_owned).collect::<BTreeSet<_>>()
        };

        // Each of them is one that git does start.
        write(&w.root, "four");
        let hooks: [(&str, Option<&[&str]>); 3] = [
            ("include.path", Some(&["hash-object", "a.i"])),
            ("post-index-change", Some(&["update-index", "--refresh"])),
            ("reference-transaction", Some(&["update-ref", "refs/heads/z", "HEAD"])),
        ];
        for (name, args) in PLANTS.map(|it| (it.0, it.2)).into_iter().chain(hooks) {
            let Some(args) = args else { continue };
            began();
            let mut child = Command::new(find("git").unwrap())
                .args(args)
                .current_dir(&w.root)
                .env("GIT_TERMINAL_PROMPT", "0")
                .env_remove("GIT_EDITOR")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let _ = child.stdin.take().unwrap().write_all(b"protocol=https\nhost=nobody.invalid\n\n");
            child.wait().unwrap();
            let all = began();
            assert!(all.contains(name), "git {args:?} starts {name}, and began {all:?}");
        }

        // The same git, that writes down what it is asked.
        let (asked, git) = (room.join("asked"), room.join("bin/git"));
        let real = find("git").unwrap();
        program(
            &git,
            &format!(
                "for it; do case \"$last$it\" in -c*) last=; [ \"$it\" = -c ] && last=-c;; --no-literal-pathspecs) ;; \
                 *) echo \"$it\" >>'{}'; break;; esac; done\nexec '{}' \"$@\"",
                asked.display(),
                real.display()
            ),
        );
        let open = |home: &str| {
            let git = git.clone();
            Shelf::new(room.join(home), move || Some(Tools { git: git.clone(), gh: None }))
        };
        let nova = open("other");
        let book = nova.book(&w.root).unwrap();
        w.git(&["-c", "core.fsmonitor=", "config", "user.name", "Kim"]);
        // Only git knows who that is then.
        w.git(&["-c", "core.fsmonitor=", "config", "committer.name", "Kim"]);
        began();
        let run_of = nova_model::RunId::new();
        book.begins(w.thing, run_of).unwrap();
        write(&w.root, "five");
        for name in ["a.md", "a.txt", "a.x"] {
            book.step(run_of, None, Some(&w.root.join(name)), "Better").unwrap();
        }
        book.ends(run_of).unwrap();
        let mut look = book.look(w.thing, Span::Folder, "").unwrap();
        let names: Vec<_> = look.files.iter().map(|it| &*it.path).collect();
        assert_eq!(names.iter().collect::<BTreeSet<_>>(), ["a.log", "a.md", "a.txt"].iter().collect());
        for at in 0..look.files.len() {
            assert!(!book.lines(&look.id, at as u32, 0, 100).unwrap().is_empty());
        }
        book.words(w.thing, Span::Last, 10_000).unwrap();
        book.both(&look.id, &[0, 1, 2], &room.join("both")).unwrap();
        let md = look.files.iter().find(|it| it.path == "a.md").unwrap();
        book.put_back(w.thing, Span::Folder, &all(md)).unwrap();
        book.undo().unwrap();
        book.look(w.thing, Span::Branch, "").unwrap();
        book.names().unwrap();
        book.branches(&[w.root.display().to_string()]);
        assert!(book.branch("no name..").is_err());
        assert_eq!(began(), BTreeSet::new(), "somebody looked, and dropped a change");

        // A helper works in a copy, both change the same line, and it comes back.
        nova.copies(&w.root).unwrap();
        for (name, both) in [("one", false), ("two", true)] {
            let copy = room.join(name);
            nova.copy(&w.root, &copy).unwrap();
            let (now, _) = nova.since(&copy, None, &["a.md".into()]).unwrap();
            fs::write(copy.join("a.md"), format!("{name}\nof the copy\n")).unwrap();
            nova.back(&copy, &now).unwrap();
            fs::write(copy.join("a.md"), format!("{name}\nof the copy\n")).unwrap();
            nova.changed(&copy).unwrap();
            if both {
                fs::write(w.root.join("a.md"), "of the project\n").unwrap();
            }
            let clash = nova.take(&copy, w.thing, name).unwrap();
            assert_eq!(!clash.is_empty(), both, "{clash:?}");
            nova.throw(&copy).unwrap();
        }
        let plain = room.join("plain");
        fs::create_dir(&plain).unwrap();
        fs::write(plain.join("a.txt"), "one\n").unwrap();
        let new = nova.book(&plain).unwrap();
        new.look(w.thing, Span::Folder, "").unwrap();
        new.ready("Ada Lovelace ada@example.com").unwrap();
        assert_eq!(began(), BTreeSet::new(), "helpers worked in copies");

        // It goes to another computer, and what is new there comes after it. The settings here can name what they want.
        let (parcel, moved) = (room.join("parcel"), room.join("moved"));
        let packed = nova.packs(&w.root, None, 1 << 30, &parcel).unwrap();
        nova.unpacks(&parcel, &packed, None, &moved, 1 << 30).unwrap();
        run(&moved, &["checkout", "-qf"]);
        let head = run(&moved, &["rev-parse", "HEAD"]);
        let packed = nova.packs(&w.root, Some(head.trim()), 1 << 30, &parcel).unwrap();
        nova.unpacks(&parcel, &packed, Some(&w.root), &room.join("moved again"), 1 << 30).unwrap();
        assert!(nova.lays_in(&parcel, &packed, &moved, 1 << 30).unwrap());
        let packed = nova.packs(&plain, None, 1 << 30, &parcel).unwrap();
        nova.unpacks(&parcel, &packed, None, &room.join("plain again"), 1 << 30).unwrap();
        assert_eq!(began(), BTreeSet::new(), "it went to another computer");

        // A month later nobody needs most of it any more. A large file is kept in a pack.
        fs::write(plain.join("film.bin"), vec![7; 9_000_000]).unwrap();
        new.look(w.thing, Span::Folder, "").unwrap();
        fs::remove_file(plain.join("film.bin")).unwrap();
        ages(&room.join("other"));
        assert!(nova.sweeps(&|| true).unwrap() > 0);
        assert_eq!(began(), BTreeSet::new(), "Nova cleared what it kept");

        // Now the person presses, and what is theirs to choose here counts again.
        look = book.look(w.thing, Span::Folder, "").unwrap();
        // The index has another part of it than the commit, so git's three versions are put together.
        fs::write(w.root.join("a.log"), "staged\n").unwrap();
        w.git(&["add", "a.log"]);
        fs::write(w.root.join("a.log"), "five\nsix\n").unwrap();
        look = book.look(w.thing, look.span, "").unwrap();
        book.commit_all(w.thing, Span::Folder, "All", &look.id).unwrap();
        assert!(began().contains("pre-commit"), "the hooks of the person's own project count");
        book.branch("away").unwrap();
        let out = book.look(w.thing, Span::Folder, "").unwrap().out.unwrap();
        w.git(&["config", "--unset", "remote.origin.uploadpack"]);
        book.push(&out.head).unwrap();
        assert!(began().contains("pre-push"));
        // What is not in the commit would keep git where it is. This filter ends at once, and with it whatever git does.
        w.git(&["config", "--unset", "filter.p.process"]);
        w.git(&["reset", "-q", "--hard"]);
        book.switch("left").unwrap();

        let asked = fs::read_to_string(&asked).unwrap();
        let asked: BTreeSet<&str> = asked.lines().map(|it| it.trim_start_matches("--")).collect();
        let table: BTreeSet<&str> = of(Looks).union(&of(Pressed)).copied().collect();
        assert_eq!(asked, table, "left is what this folder was asked, right the table");
    }
}

/// Somebody looked at a folder under more than one name, and then it got its git.
#[test]
fn a_look_is_of_the_book_that_made_it_when_the_folder_got_its_git_later() {
    let w = World::plain();
    let shelf = shelf(&w.room.path().join("books"), None);
    // Other names of the same folder. A book without git stands under each of them.
    let mut name = w.root.clone();
    for _ in 0..12 {
        name = name.join("..").join(w.root.file_name().unwrap());
        shelf.book(&name).unwrap();
    }
    w.git(&["init", "-q", "-b", "main"]);
    w.write("a.txt", "one\n");
    let book = shelf.book(&w.root).unwrap();
    let look = book.look(w.thing, Span::Folder, "").unwrap();
    assert!(std::sync::Arc::ptr_eq(&shelf.with(&look.id).unwrap(), &book), "a commit would go to the old one");
}
