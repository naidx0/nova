//! A folder goes to another computer in one file, with what is in no commit, and lies there as it did here.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_changes::Shelf;
use nova_model::{No, NoCode, afar::Packed};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use world::*;

const MOST: u64 = 1 << 30;

/// The first computer with its project, and the second one with a Nova of its own.
struct Two {
    w: World,
    here: Shelf,
    there: Shelf,
}

impl Two {
    fn with(w: World) -> Self {
        let (here, there) = (shelf(&w.room.path().join("one"), None), shelf(&w.room.path().join("two"), None));
        Self { w, here, there }
    }

    fn file(&self) -> PathBuf {
        self.w.room.path().join("parcel")
    }

    fn at(&self) -> PathBuf {
        self.w.room.path().join("arrived")
    }

    fn packs(&self) -> Packed {
        self.here.packs(&self.w.root, None, MOST, &self.file()).unwrap()
    }

    fn sends(&self) -> Packed {
        let it = self.packs();
        self.there.unpacks(&self.file(), &it, None, &self.at()).unwrap();
        it
    }

    /// Nothing of it lies there, whole or half.
    fn nothing_there(&self) {
        let all = fs::read_dir(self.w.room.path()).unwrap().map(|it| it.unwrap().file_name().into_string().unwrap());
        let odd: Vec<_> = all.filter(|it| it.contains("arrived") || it.starts_with('.')).collect();
        assert_eq!(odd, Vec::<String>::new());
    }
}

/// Every file and folder but git's own: its bytes, where a link leads, and whether it is a program.
fn lies(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let (mut all, mut left) = (BTreeMap::new(), vec![root.to_path_buf()]);
    while let Some(next) = left.pop() {
        for at in fs::read_dir(next).unwrap().map(|it| it.unwrap().path()) {
            let name = at.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            let about = fs::symlink_metadata(&at).unwrap();
            if name == ".git" {
            } else if about.is_symlink() {
                all.insert(name, format!("-> {}", fs::read_link(&at).unwrap().display()).into());
            } else if about.is_dir() {
                all.insert(name, vec![]);
                left.push(at);
            } else {
                #[cfg(unix)]
                let run = std::os::unix::fs::PermissionsExt::mode(&about.permissions()) & 0o100 != 0;
                #[cfg(not(unix))]
                let run = false;
                all.insert(name, [if run { &b"x "[..] } else { b"" }, &fs::read(&at).unwrap()].concat());
            }
        }
    }
    all
}

fn without(all: BTreeMap<String, Vec<u8>>, names: &[&str]) -> BTreeMap<String, Vec<u8>> {
    let is = |it: &str| names.iter().any(|name| it == *name || it.starts_with(&format!("{name}/")));
    all.into_iter().filter(|(it, _)| !is(it)).collect()
}

fn status(at: &Path) -> Vec<String> {
    let all = run(at, &["-c", "core.quotePath=false", "status", "--porcelain", "--untracked-files=all"]);
    all.lines().map(str::to_owned).collect()
}

#[test]
fn a_project_lies_there_as_it_did_here_and_here_nothing_is_other_than_before() {
    let it = Two::with(World::new());
    let w = &it.w;
    w.write(".gitignore", "built/\n*.log\n");
    w.write("gone.txt", "gone\n");
    w.write("old name.txt", "it gets another name\n");
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "Second"]);
    w.git(&["checkout", "-qb", "fix/honey"]);
    w.write("a.txt", "in no commit\n");
    fs::remove_file(w.root.join("gone.txt")).unwrap();
    fs::rename(w.root.join("old name.txt"), w.root.join("Größe & Maß.txt")).unwrap();
    w.write("new/deep/b.bin", [0, 159, 146, 150, 0, 13, 10]);
    w.write("staged.txt", "staged\n");
    w.git(&["add", "staged.txt"]);
    w.write("built/large.o", "left out\n");
    w.write("own.log", "left out\n");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("new/deep/b.bin", w.root.join("link")).unwrap();
        w.write("run.sh", "#!/bin/sh\n");
        fs::set_permissions(w.root.join("run.sh"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    }
    let git = || {
        let refs = w.git(&["for-each-ref"]) + &w.git(&["stash", "list"]) + &w.git(&["count-objects", "-v"]);
        (w.read(".git/index"), w.read(".git/config"), w.read(".git/HEAD"), refs)
    };
    let before = (lies(&w.root), git(), status(&w.root));
    let packed = it.sends();
    assert!((lies(&w.root), git(), status(&w.root)) == before, "nothing here is other than before");
    assert_eq!(
        (packed.branch.as_deref(), &packed.stays[..]),
        (Some("fix/honey"), &["built".into(), "own.log".into()][..])
    );
    assert_eq!(lies(&it.at()), without(before.0, &["built", "own.log"]));
    let (ours, theirs) = (["log", "--format=%H %an %s"], ["symbolic-ref", "HEAD"]);
    assert_eq!((run(&it.at(), &ours), run(&it.at(), &theirs)), (w.git(&ours), "refs/heads/fix/honey\n".into()));
    // What was staged is unsaved like the rest.
    let mut unsaved = before.2;
    unsaved.iter_mut().filter(|it| *it == "A  staged.txt").for_each(|it| *it = "?? staged.txt".into());
    unsaved.sort_unstable();
    let mut there = status(&it.at());
    there.sort_unstable();
    assert_eq!(there, unsaved);
    assert_eq!(
        run(&it.at(), &["for-each-ref", "--format=%(refname)"]),
        "refs/heads/fix/honey\n",
        "and no ref of Nova's"
    );
    run(&it.at(), &["fsck", "--strict"]);
    // With nothing of the first one left it still stands.
    fs::remove_dir_all(&w.root).unwrap();
    run(&it.at(), &["fsck", "--strict"]);
}

#[test]
fn a_repository_without_a_commit_and_a_project_that_is_a_part_of_one() {
    let it = Two::with(World::empty(&[]));
    it.w.write("a.txt", "a\n");
    assert_eq!(it.sends().branch.as_deref(), Some("main"));
    assert_eq!((lies(&it.at()), status(&it.at())), (lies(&it.w.root), vec!["?? a.txt".to_owned()]));

    let it = Two::with(World::new());
    it.w.write("shop/till/b.txt", "b\n");
    let packed = it.here.packs(&it.w.root.join("shop/till"), None, MOST, &it.file()).unwrap();
    assert_eq!(packed.below, "shop/till");
    it.there.unpacks(&it.file(), &packed, None, &it.at()).unwrap();
    assert_eq!(lies(&it.at()), lies(&it.w.root), "the whole repository");
}

/// Windows keeps other line ends, and there only what somebody changed is unsaved.
#[test]
fn line_ends_are_those_of_the_other_computer_and_nothing_seems_changed_by_that() {
    let it = Two::with(World::with(&[("core.autocrlf", "true")]));
    it.w.write("b.txt", "one\r\ntwo\r\n");
    it.w.git(&["add", "-A"]);
    it.w.git(&["commit", "-qm", "Second"]);
    it.w.write("b.txt", "one\r\nthree\r\n");
    it.sends();
    assert_eq!(status(&it.at()), [" M b.txt"]);
    assert_eq!(fs::read(it.at().join("b.txt")).unwrap(), b"one\nthree\n");
}

#[test]
fn without_git_every_file_goes_as_it_lies_and_no_repository_is_made_of_it() {
    let it = Two::with(World::plain());
    let w = &it.w;
    w.write("notes/Käse.txt", "a\r\nb\nc\r\n");
    w.write(".gitattributes", "* text eol=lf\n*.bin filter=lfs\n");
    w.write("x.bin", [0, 13, 10, 0]);
    w.write("dist/page.html", "this is mine\n");
    fs::create_dir_all(w.root.join("empty/deep")).unwrap();
    w.write("web/node_modules/a/index.js", "can be got again\n");
    w.write("id_ed25519", "a key\n");
    w.write("sub/.env", "KEY=1\n");
    let before = lies(&w.root);
    let packed = it.sends();
    assert_eq!(
        (packed.branch, packed.stays),
        (None, ["id_ed25519", "sub/.env", "web/node_modules"].map(String::from).into())
    );
    assert_eq!(lies(&w.root), before);
    assert_eq!(lies(&it.at()), without(before, &["id_ed25519", "sub/.env", "web/node_modules", "sub", "web"]));
    assert!(!it.at().join(".git").exists());
}

/// What a person keeps out of commits can be a key, also when they forgot to say so. What is in a commit goes with that.
#[test]
fn a_key_that_is_in_no_commit_stays_and_is_named_first() {
    let it = Two::with(World::new());
    let w = &it.w;
    w.write(".gitignore", ".env\nnode_modules\n");
    w.write("deploy.key", "old\n");
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "Second"]);
    w.write("deploy.key", "new\n");
    let names = [".env", ".env.local", "cert.PEM", "home/.ssh/config", "id_rsa", "secrets.yaml"];
    names.iter().for_each(|name| w.write(name, "KEY=1\n"));
    let fine = [".env.example", "id_rsa.pub", "keys.rs", "src/secrets.rs"];
    fine.iter().for_each(|name| w.write(name, "no key\n"));
    w.write("node_modules/a.js", "");
    let packed = it.sends();
    let mut stays: Vec<&str> = packed.stays.iter().map(String::as_str).collect();
    assert_eq!(stays.pop(), Some("node_modules"));
    assert_eq!(stays, [".env", ".env.local", "cert.PEM", "deploy.key", "id_rsa", "secrets.yaml", "home/.ssh/config"]);
    assert!(names.iter().all(|name| !it.at().join(name).exists()) && fine.iter().all(|it_| it.at().join(it_).exists()));
    assert_eq!(fs::read(it.at().join("deploy.key")).unwrap(), b"old\n", "as its commit has it");
    let objects = run(&it.at(), &["cat-file", "--batch-all-objects", "--batch"]);
    assert!(
        objects.contains("old\n") && !objects.contains("KEY=1") && !objects.contains("new\n"),
        "nor in the file that went"
    );
}

#[test]
fn a_file_too_large_for_a_look_goes_and_the_weight_is_known_before() {
    let it = Two::with(World::new());
    let mut large = vec![7_u8; nova_changes::LARGE as usize + 10];
    large[5] = 1;
    it.w.write("film.mov", &large);
    let weighs = it.here.weighs(&it.w.root, None, MOST).unwrap();
    assert!(weighs.bytes > nova_changes::LARGE && weighs.stays.is_empty(), "{weighs:?}");
    let no = it.here.weighs(&it.w.root, None, 20 << 20).unwrap_err();
    assert_eq!((no.code, &*no.words), (NoCode::Invalid, "too large, 34 MB"));
    assert!(it.here.packs(&it.w.root, None, 20 << 20, &it.file()).is_err() && !it.file().exists());
    it.sends();
    assert!(fs::read(it.at().join("film.mov")).unwrap() == large);
}

/// The other computer has the repository, but not all of it.
#[test]
fn only_what_is_missing_there_goes() {
    let it = Two::with(World::new());
    let mut much = vec![0_u8; 3 << 20];
    let mut seed = 7_u32;
    much.iter_mut().for_each(|it| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *it = (seed >> 24) as u8;
    });
    it.w.write("much.bin", &much);
    it.w.git(&["add", "-A"]);
    it.w.git(&["commit", "-qm", "Second"]);
    let theirs = it.w.room.path().join("theirs");
    run(it.w.room.path(), &["clone", "-q", "--no-local", "work with space", "theirs"]);
    let has = it.w.git(&["rev-parse", "HEAD"]).trim().to_owned();
    it.w.write("b.txt", "b\n");
    it.w.git(&["add", "-A"]);
    it.w.git(&["commit", "-qm", "Third"]);
    it.w.write("c.txt", "c\n");
    let packed = it.here.packs(&it.w.root, Some(&has), MOST, &it.file()).unwrap();
    assert_eq!(packed.on.as_deref(), Some(&*has));
    assert!(fs::metadata(it.file()).unwrap().len() < 10_000);
    assert!(it.here.weighs(&it.w.root, Some(&has), MOST).unwrap().bytes < 10_000);
    let before = (lies(&theirs), run(&theirs, &["for-each-ref"]));
    assert!(it.there.unpacks(&it.file(), &packed, None, &it.at()).is_err(), "it needs what lies there");
    it.nothing_there();
    it.there.unpacks(&it.file(), &packed, Some(&theirs), &it.at()).unwrap();
    assert_eq!((lies(&theirs), run(&theirs, &["for-each-ref"])), before, "nobody else's folder is touched");
    // It needs nothing of the other folder from now on.
    fs::remove_dir_all(&theirs).unwrap();
    assert_eq!((lies(&it.at()), status(&it.at())), (lies(&it.w.root), vec!["?? c.txt".to_owned()]));
    run(&it.at(), &["fsck", "--strict"]);
    // A commit that nobody knows here counts for nothing.
    let packed = it.here.packs(&it.w.root, Some(&"1".repeat(40)), MOST, &it.file()).unwrap();
    assert_eq!(packed.on, None);
}

#[test]
fn a_project_there_that_is_clean_and_at_the_same_commit_takes_it_and_no_other() {
    let it = Two::with(World::new());
    it.w.write(".gitignore", "own.txt\n");
    it.w.git(&["add", "-A"]);
    it.w.git(&["commit", "-qm", "Second"]);
    let has = it.w.git(&["rev-parse", "HEAD"]).trim().to_owned();
    let theirs = it.w.room.path().join("theirs");
    let anew = || {
        let _ = fs::remove_dir_all(&theirs);
        run(it.w.room.path(), &["clone", "-q", "--no-local", "work with space", "theirs"]);
    };
    it.w.write("a.txt", "in no commit\n");
    it.w.write("new.txt", "new\n");
    let packed = it.here.packs(&it.w.root, Some(&has), MOST, &it.file()).unwrap();
    let lays = || it.there.lays_in(&it.file(), &packed, &theirs).unwrap();
    // Somebody works there, on another branch, at another commit, or with a file that git leaves out and that would go.
    let others: [&dyn Fn(); 4] = [
        &|| fs::write(theirs.join("theirs.txt"), "theirs\n").unwrap(),
        &|| _ = run(&theirs, &["checkout", "-qb", "other"]),
        &|| _ = run(&theirs, &["-c", "user.name=x", "-c", "user.email=x", "commit", "-q", "--allow-empty", "-m", "x"]),
        &|| {
            fs::write(theirs.join(".git/info/exclude"), "new.txt\n").unwrap();
            fs::write(theirs.join("new.txt"), "theirs\n").unwrap();
        },
    ];
    for (n, other) in others.iter().enumerate() {
        anew();
        other();
        let before = (lies(&theirs), status(&theirs), run(&theirs, &["log", "--format=%H", "--all"]));
        assert!(!lays(), "{n}");
        assert_eq!((lies(&theirs), status(&theirs), run(&theirs, &["log", "--format=%H", "--all"])), before, "{n}");
    }
    anew();
    assert!(lays());
    // Asked once more it lies there already.
    assert!(lays());
    assert_eq!((lies(&theirs), status(&theirs)), (lies(&it.w.root), vec![" M a.txt".into(), "?? new.txt".into()]));
    assert_eq!(run(&theirs, &["diff", "--cached", "--name-only"]), "");
}

#[test]
fn what_stands_in_the_way_is_said_in_a_few_words() {
    let why = |w: World| {
        let it = Two::with(w);
        let No { words, .. } = it.here.weighs(&it.w.root, None, MOST).unwrap_err();
        assert_eq!(it.here.packs(&it.w.root, None, MOST, &it.file()).unwrap_err().words, words);
        words
    };
    let w = World::new();
    w.git(&["checkout", "-q", "--detach"]);
    assert_eq!(why(w), "its project is on no branch");

    let w = World::new();
    w.git(&["checkout", "-qb", "other"]);
    w.write("a.txt", "other\n");
    w.git(&["commit", "-qam", "Other"]);
    w.git(&["checkout", "-q", "main"]);
    w.write("a.txt", "main\n");
    w.git(&["commit", "-qam", "Main"]);
    let _ = std::process::Command::new("git").args(["merge", "-q", "other"]).current_dir(&w.root).output();
    assert_eq!(why(w), "a merge is half done");

    let w = World::new();
    fs::write(w.root.join(".git/shallow"), w.git(&["rev-parse", "HEAD"])).unwrap();
    assert_eq!(why(w), "only a part of its history is here");
}

/// Repositories in it, and files that a program of its own settings keeps, are named and stay.
#[test]
fn what_git_cannot_carry_is_named() {
    let it = Two::with(World::new());
    let w = &it.w;
    w.write("inner/x.txt", "x");
    run(&w.root.join("inner"), &["init", "-q"]);
    let head = w.git(&["rev-parse", "HEAD"]);
    w.git(&["update-index", "--add", "--cacheinfo", &format!("160000,{},part", head.trim())]);
    w.git(&["commit", "-qm", "Second"]);
    fs::create_dir(w.root.join("part")).unwrap();
    w.git(&["config", "filter.own.clean", "tr a b"]);
    w.write(".gitattributes", "*.own filter=own\n");
    w.write("a.own", "as it can be read\n");
    let packed = it.sends();
    assert_eq!(packed.stays, ["a.own", "inner", "part"]);
    assert!(["a.own", "inner", "part/x"].iter().all(|name| !it.at().join(name).exists()));
}

/// A repository can come from anywhere: with programs in its settings, its hooks and its links.
#[test]
#[cfg(unix)]
fn no_link_leads_out_and_no_hook_and_no_setting_comes_along() {
    use std::os::unix::fs::symlink;
    let it = Two::with(World::new());
    let w = &it.w;
    let ran = w.room.path().join("ran");
    let program = format!("#!/bin/sh\ntouch '{}'\n", ran.display());
    for hook in ["post-checkout", "post-index-change", "reference-transaction"] {
        w.write(&format!(".git/hooks/{hook}"), &program);
        fs::set_permissions(w.root.join(".git/hooks").join(hook), std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
    }
    w.write("sub/in.txt", "in\n");
    symlink("/etc/passwd", w.root.join("whole")).unwrap();
    symlink("../../secret", w.root.join("sub/up")).unwrap();
    symlink("../.git/hooks", w.root.join("sub/hooks")).unwrap();
    symlink("in.txt", w.root.join("sub/fine")).unwrap();
    w.git(&["-c", "core.hooksPath=/dev/null", "add", "-A"]);
    w.git(&["-c", "core.hooksPath=/dev/null", "commit", "-qm", "Second"]);
    // One through another: each looks harmless.
    symlink("sub", w.root.join("a")).unwrap();
    fs::create_dir_all(w.root.join("b/c")).unwrap();
    symlink("../..", w.root.join("b/c/top")).unwrap();
    symlink("b/c/top/../secret", w.root.join("chain")).unwrap();
    fs::write(w.room.path().join("secret"), "theirs\n").unwrap();
    w.git(&["config", "core.fsmonitor", &format!("touch '{}'", ran.display())]);
    w.git(&["config", "core.sshCommand", "evil"]);
    let packed = it.sends();
    let out = ["chain", "whole", "sub/hooks", "sub/up"];
    assert_eq!(packed.stays, out);
    assert!(out.iter().all(|name| fs::symlink_metadata(it.at().join(name)).is_err()));
    assert_eq!(fs::read(it.at().join("a/fine")).unwrap(), b"in\n");
    let set = fs::read_to_string(it.at().join(".git/config")).unwrap();
    assert!(!set.contains("fsmonitor") && !set.contains("evil") && !set.contains("hooks"), "{set}");
    let hooks = fs::read_dir(it.at().join(".git/hooks")).map_or(0, Iterator::count);
    assert_eq!((hooks, ran.exists()), (0, false));
    let there = status(&it.at());
    assert!(there.iter().all(|it| it.starts_with("??")), "nobody took a link away there: {there:?}");
}

/// Somebody else made this file. Nothing of it may lie outside of its folder, or among what git runs.
#[test]
fn a_file_with_names_that_lead_out_is_refused_whole() {
    let evil: [&[&str]; 9] = [
        &["..", "out.txt"],
        &[".git", "hooks", "pre-commit"],
        &[".GIT", "config"],
        &[".g\u{200c}it", "config"],
        &["git~1", "config"],
        &[".git ", "config"],
        &["sub", "..", "..", "out.txt"],
        &["sub", ".git", "config"],
        &[".", "x"],
    ];
    for path in evil {
        for saved in [false, true] {
            let it = Two::with(World::new());
            let writes = |kind: &str, bytes: &[u8]| {
                let file = it.w.room.path().join("raw");
                fs::write(&file, bytes).unwrap();
                let file = file.to_string_lossy().into_owned();
                it.w.git(&["hash-object", "-w", "--literally", "-t", kind, &file]).trim().to_owned()
            };
            let mut last = writes("blob", b"evil");
            for (n, name) in path.iter().rev().enumerate() {
                let id = (0..40).step_by(2).map(|at| u8::from_str_radix(&last[at..at + 2], 16).unwrap());
                let mode = if n == 0 { "100644" } else { "40000" };
                last = writes("tree", &[format!("{mode} {name}\0").into_bytes(), id.collect()].concat());
            }
            let commit = |tree: &str, on: &str| it.w.git(&["commit-tree", tree, "-p", on, "-m", "x"]).trim().to_owned();
            let head = it.w.git(&["rev-parse", "HEAD"]).trim().to_owned();
            // In what is unsaved, or in the commit below it.
            let mut top = commit(&last, &head);
            if saved {
                top = commit(it.w.git(&["rev-parse", "HEAD^{tree}"]).trim(), &top);
            }
            it.w.git(&["update-ref", "refs/nova/unsaved", &top]);
            let file = it.file().to_string_lossy().into_owned();
            it.w.git(&["bundle", "create", "-q", &file, "refs/nova/unsaved"]);
            let packed = Packed { branch: Some("main".into()), ..Packed::default() };
            let no = it.there.unpacks(&it.file(), &packed, None, &it.at()).unwrap_err();
            assert_eq!(no.words, "It has names that lead out of its folder.", "{path:?} {saved}");
            it.nothing_there();
            assert!(!it.w.room.path().join("out.txt").exists());
        }
    }
}

#[test]
fn what_that_computer_says_beside_the_file_is_checked_as_well() {
    let it = Two::with(World::new());
    let good = it.packs();
    let odd = [
        Packed { branch: Some("--upload-pack=x".into()), ..good.clone() },
        Packed { branch: Some("../../HEAD".into()), ..good.clone() },
        Packed { on: Some("--all".into()), ..good.clone() },
        Packed { branch: None, empty: vec!["../out".into()], ..good.clone() },
        Packed {
            branch: None,
            empty: vec![if cfg!(windows) { "C:/out" } else { "/tmp/nova-out" }.into()],
            ..good.clone()
        },
        Packed { below: "../..".into(), ..good.clone() },
    ];
    for packed in odd {
        assert!(it.there.unpacks(&it.file(), &packed, None, &it.at()).is_err(), "{packed:?}");
        it.nothing_there();
    }
}

#[test]
fn half_a_file_leaves_nothing_behind() {
    let it = Two::with(World::new());
    let packed = it.packs();
    let whole = fs::read(it.file()).unwrap();
    for most in [0, 10, whole.len() / 2, whole.len() - 1] {
        fs::write(it.file(), &whole[..most]).unwrap();
        assert!(it.there.unpacks(&it.file(), &packed, None, &it.at()).is_err(), "{most}");
        it.nothing_there();
    }
    // Nobody's folder is written over.
    fs::write(it.file(), &whole).unwrap();
    fs::create_dir(it.at()).unwrap();
    fs::write(it.at().join("mine.txt"), "mine").unwrap();
    assert!(it.there.unpacks(&it.file(), &packed, None, &it.at()).is_err());
    assert_eq!(lies(&it.at()).len(), 1);
}

#[test]
#[cfg(unix)]
fn what_was_left_when_nova_ended_in_the_middle_goes_a_month_later() {
    let it = Two::with(World::new());
    it.packs();
    let home = it.w.room.path().join("one/nova");
    let names = || fs::read_dir(&home).unwrap().map(|it| it.unwrap().file_name().into_string().unwrap());
    assert!(names().all(|it| !it.starts_with("parcel-")));
    let (old, new) = (home.join("parcel-old"), home.join("parcel-new"));
    [&old, &new].map(|it| fs::create_dir_all(it.join("objects")).unwrap());
    let month = std::time::SystemTime::now() - std::time::Duration::from_secs(30 * 24 * 3_600);
    fs::File::open(&old).unwrap().set_modified(month).unwrap();
    it.here.sweeps(&|| true).unwrap();
    assert!(!old.exists() && new.exists());
}
