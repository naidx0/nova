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
        self.there.unpacks(&self.file(), &it, None, &self.at(), MOST).unwrap();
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
    it.there.unpacks(&it.file(), &packed, None, &it.at(), MOST).unwrap();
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
    assert!(it.there.unpacks(&it.file(), &packed, None, &it.at(), MOST).is_err(), "it needs what lies there");
    it.nothing_there();
    it.there.unpacks(&it.file(), &packed, Some(&theirs), &it.at(), MOST).unwrap();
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
    let lays = || it.there.lays_in(&it.file(), &packed, &theirs, MOST).unwrap();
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

    let w = World::new();
    w.git(&["config", "remote.origin.promisor", "true"]);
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

/// A file that somebody else made, with these paths over the last commit.
fn made(w: &World, into: &Path, all: &[(&str, &str, &[u8])]) -> Packed {
    let index = w.room.path().join("its-index");
    let git = |args: &[&str]| {
        let mut git = std::process::Command::new("git");
        let said = git.args(args).current_dir(&w.root).env("GIT_INDEX_FILE", &index).output().unwrap();
        assert!(said.status.success(), "{args:?} {}", String::from_utf8_lossy(&said.stderr));
        String::from_utf8(said.stdout).unwrap().trim().to_owned()
    };
    git(&["read-tree", "HEAD"]);
    for (mode, path, bytes) in all {
        let file = w.room.path().join("raw");
        fs::write(&file, bytes).unwrap();
        let id = git(&["hash-object", "-w", "--no-filters", &file.to_string_lossy()]);
        git(&["update-index", "--add", "--replace", "--cacheinfo", &format!("{mode},{id},{path}")]);
    }
    let top = git(&["commit-tree", &git(&["write-tree"]), "-p", "HEAD", "-m", "x"]);
    git(&["update-ref", "refs/nova/unsaved", &top]);
    git(&["bundle", "create", "-q", &into.to_string_lossy(), "refs/nova/unsaved"]);
    git(&["update-ref", "-d", "refs/nova/unsaved"]);
    fs::remove_file(&index).unwrap();
    Packed { branch: Some("main".into()), ..Packed::default() }
}

fn cloned(it: &Two) -> PathBuf {
    let theirs = it.w.room.path().join("theirs");
    run(it.w.room.path(), &["clone", "-q", "--no-local", "work with space", "theirs"]);
    theirs
}

/// The project there is only read, also when it lies on another disk, and nothing but its branch comes from it.
#[test]
fn the_project_that_it_builds_on_is_only_read_and_can_lie_on_another_disk() {
    let it = Two::with(World::new());
    it.w.git(&["branch", "older"]);
    let theirs = cloned(&it);
    run(&theirs, &["branch", "own"]);
    run(&theirs, &["tag", "v1"]);
    let has = it.w.git(&["rev-parse", "HEAD"]).trim().to_owned();
    it.w.write("c.txt", "c\n");
    let packed = it.here.packs(&it.w.root, Some(&has), MOST, &it.file()).unwrap();
    let store = || lies(&theirs.join(".git"));
    let before = store();
    let other = Path::new("/dev/shm");
    let far = other.is_dir().then(|| tempfile::tempdir_in(other).unwrap());
    let places = [it.at()].into_iter().chain(far.as_ref().map(|it| it.path().join("arrived")));
    for at in places {
        it.there.unpacks(&it.file(), &packed, Some(&theirs), &at, MOST).unwrap();
        assert_eq!((status(&at), &store() == &before), (vec!["?? c.txt".to_owned()], true));
        assert_eq!(run(&at, &["for-each-ref", "--format=%(refname)"]).trim(), "refs/heads/main");
        assert_eq!(run(&at, &["remote"]), "");
        run(&at, &["fsck", "--strict"]);
    }
    assert_eq!(store(), before);
}

/// Git writes one file after the other, and one of them cannot be written.
#[test]
fn a_project_there_is_as_it_was_when_one_file_cannot_be_written() {
    let it = Two::with(World::new());
    it.w.write("z.txt", "z\n");
    it.w.git(&["add", "-A"]);
    it.w.git(&["commit", "-qm", "Second"]);
    let theirs = cloned(&it);
    let long = format!("m/{}", "m".repeat(300));
    let packed = made(
        &it.w,
        &it.file(),
        &[
            ("100644", "a.txt", b"other\n"),
            ("100644", "b/new.txt", b"new\n"),
            ("100644", &long, b"no\n"),
            ("100644", "z.txt", b"other\n"),
        ],
    );
    let before = lies(&theirs);
    assert!(!it.there.lays_in(&it.file(), &packed, &theirs, MOST).unwrap());
    assert_eq!((lies(&theirs), status(&theirs)), (before, vec![]));
}

/// Windows gives nobody else a file that a program holds.
#[test]
#[cfg(windows)]
fn a_project_there_is_as_it_was_when_a_program_holds_one_of_its_files() {
    use std::os::windows::fs::OpenOptionsExt;
    let it = Two::with(World::new());
    it.w.write("z.txt", "z\n");
    it.w.git(&["add", "-A"]);
    it.w.git(&["commit", "-qm", "Second"]);
    let theirs = cloned(&it);
    let all: [(&str, &str, &[u8]); 3] =
        [("100644", "a.txt", b"other\n"), ("100644", "b/new.txt", b"new\n"), ("100644", "z.txt", b"other\n")];
    let packed = made(&it.w, &it.file(), &all);
    let before = lies(&theirs);
    // Others may read it, and nobody can take it away.
    let held = fs::OpenOptions::new().read(true).share_mode(1).open(theirs.join("z.txt")).unwrap();
    assert!(!it.there.lays_in(&it.file(), &packed, &theirs, MOST).unwrap());
    drop(held);
    assert_eq!((lies(&theirs), status(&theirs)), (before, vec![]));
    assert!(it.there.lays_in(&it.file(), &packed, &theirs, MOST).unwrap());
    assert_eq!(fs::read(theirs.join("z.txt")).unwrap(), b"other\n");
}

/// What git leaves out there is somebody's, too.
#[test]
fn nothing_that_git_leaves_out_there_gives_way() {
    let it = Two::with(World::new());
    let theirs = cloned(&it);
    fs::write(theirs.join(".git/info/exclude"), "out\n").unwrap();
    fs::write(theirs.join("out"), "theirs\n").unwrap();
    let packed = made(&it.w, &it.file(), &[("100644", "out/deep/report.txt", b"new\n")]);
    assert!(!it.there.lays_in(&it.file(), &packed, &theirs, MOST).unwrap());
    assert_eq!(fs::read(theirs.join("out")).unwrap(), b"theirs\n");
}

/// Git takes a folder with these in it for a repository, and does what its settings say.
#[test]
fn a_folder_that_is_a_repository_by_its_own_files_is_refused() {
    let set: [(&str, &str, &[u8]); 4] = [
        ("100644", "HEAD", b"ref: refs/heads/main\n"),
        ("100644", "config", b"[core]\n\tfsmonitor = evil\n"),
        ("100644", "objects/x", b""),
        ("100644", "refs/x", b""),
    ];
    let other: [(&str, &str, &[u8]); 2] = [set[0], ("100644", "commondir", b"x\n")];
    for all in [&set[..], &other[..]] {
        for (below, git) in [("", true), ("", false), ("sub/deep", true)] {
            let it = Two::with(World::new());
            let inside = if below.is_empty() { "" } else { "sub/" };
            let all: Vec<_> = all.iter().map(|it| (it.0, format!("{inside}{}", it.1), it.2)).collect();
            let all: Vec<_> = all.iter().map(|it| (it.0, &*it.1, it.2)).collect();
            let theirs = cloned(&it);
            let mut packed = made(&it.w, &it.file(), &all);
            packed.below = below.into();
            assert_eq!(it.there.lays_in(&it.file(), &packed, &theirs, MOST).ok(), None);
            packed.branch = packed.branch.filter(|_| git);
            let no = it.there.unpacks(&it.file(), &packed, None, &it.at(), MOST).unwrap_err();
            assert_eq!(no.code, NoCode::Forbidden, "{no:?}");
            it.nothing_there();
        }
    }
}

/// Where a link leads through another one, nobody knows it by its words. So none goes up again after a name.
#[test]
#[cfg(unix)]
fn a_link_through_a_link_leads_nowhere_also_when_nothing_lies_there_yet() {
    let it = Two::with(World::new());
    let theirs = cloned(&it);
    let all: [(&str, &str, &[u8]); 3] =
        [("120000", "b", b"."), ("120000", "notes.md", b"b/b/../../out.md"), ("100644", "c.txt", b"c\n")];
    let packed = made(&it.w, &it.file(), &all);
    assert!(!it.there.lays_in(&it.file(), &packed, &theirs, MOST).unwrap());
    assert!(fs::symlink_metadata(theirs.join("notes.md")).is_err());
    let out = it.there.unpacks(&it.file(), &packed, None, &it.at(), MOST).unwrap();
    assert_eq!(out, ["notes.md"]);
    assert!(fs::symlink_metadata(it.at().join("notes.md")).is_err() && it.at().join("c.txt").exists());

    // One that lies there and leads out, and one that comes and leads through it.
    std::os::unix::fs::symlink(it.w.room.path(), theirs.join("lib")).unwrap();
    fs::write(theirs.join(".git/info/exclude"), "lib\n").unwrap();
    let packed = made(&it.w, &it.file(), &[("120000", "notes.md", b"lib/out.md")]);
    fs::write(it.w.room.path().join("out.md"), "theirs\n").unwrap();
    assert!(!it.there.lays_in(&it.file(), &packed, &theirs, MOST).unwrap());
}

/// Whatever of the work stays is named, and an empty folder goes along.
#[test]
fn what_git_does_not_see_is_named_too() {
    let it = Two::with(World::new());
    let w = &it.w;
    ["hidden.txt", "still.txt", "same.txt"].iter().for_each(|name| w.write(name, "old\n"));
    w.write(".gitignore", "out/\n");
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "Second"]);
    w.git(&["update-index", "--skip-worktree", "hidden.txt", "same.txt"]);
    w.git(&["update-index", "--assume-unchanged", "still.txt"]);
    ["hidden.txt", "still.txt"].iter().for_each(|name| w.write(name, "new\n"));
    fs::create_dir_all(w.root.join("drafts/empty")).unwrap();
    fs::create_dir_all(w.root.join("out/empty")).unwrap();
    let mut stays = vec!["hidden.txt", "out", "still.txt"];
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        w.write("shut/x.txt", "x\n");
        let may = |mode| fs::set_permissions(w.root.join("shut"), fs::Permissions::from_mode(mode)).unwrap();
        may(0o000);
        // Whoever runs this as the root of the machine can open all.
        if fs::read_dir(w.root.join("shut")).is_err() {
            stays.insert(2, "shut");
        } else {
            may(0o755);
            fs::remove_dir_all(w.root.join("shut")).unwrap();
        }
    }
    assert_eq!(it.here.weighs(&w.root, None, MOST).unwrap().stays, stays);
    assert_eq!(it.sends().stays, stays);
    #[cfg(unix)]
    let _ = fs::set_permissions(w.root.join("shut"), std::os::unix::fs::PermissionsExt::from_mode(0o755));
    assert!(it.at().join("drafts/empty").is_dir() && !it.at().join("out").exists());
    assert_eq!(fs::read(it.at().join("hidden.txt")).unwrap(), b"old\n");
}

/// Its file has only what stands for it, whatever its size.
#[test]
fn a_large_file_that_git_lfs_keeps_is_named() {
    let it = Two::with(World::new());
    let w = &it.w;
    w.write(".gitattributes", "*.mov filter=lfs\n");
    w.git(&["add", "-A"]);
    w.git(&["commit", "-qm", "Second"]);
    w.write("film.mov", vec![7_u8; nova_changes::LARGE as usize + 10]);
    assert_eq!(it.sends().stays, ["film.mov"]);
    assert!(!it.at().join("film.mov").exists());
}

/// Between two computers that both write long line ends, one with short ones keeps them: a script would not run any more.
#[test]
fn a_file_with_other_line_ends_than_usual_arrives_as_it_is() {
    let it = Two::with(World::with(&[("core.autocrlf", "true")]));
    let theirs = it.w.room.path().join("theirs");
    run(it.w.room.path(), &["clone", "-q", "--no-local", "-c", "core.autocrlf=true", "work with space", "theirs"]);
    let has = it.w.git(&["rev-parse", "HEAD"]).trim().to_owned();
    let all: [(&str, &[u8]); 3] =
        [("run.sh", b"#!/bin/sh\necho 1\n"), ("mixed.txt", b"a\r\nb\n"), ("usual.txt", b"a\r\nb\r\n")];
    all.iter().for_each(|(name, bytes)| it.w.write(name, bytes));
    it.w.write("id_rsa", "a\nkey\n");
    let packed = it.here.packs(&it.w.root, Some(&has), MOST, &it.file()).unwrap();
    assert_eq!(packed.stays, ["id_rsa"]);
    it.there.unpacks(&it.file(), &packed, Some(&theirs), &it.at(), MOST).unwrap();
    assert!(it.there.lays_in(&it.file(), &packed, &theirs, MOST).unwrap());
    // The new folder is on a computer with short ones.
    for (at, usual) in [(it.at(), &b"a\nb\n"[..]), (theirs, all[2].1)] {
        for (name, bytes) in &all[..2] {
            assert_eq!(fs::read(at.join(name)).unwrap(), *bytes, "{name}");
        }
        assert_eq!(fs::read(at.join("usual.txt")).unwrap(), usual);
        assert_eq!(status(&at), ["?? mixed.txt", "?? run.sh", "?? usual.txt"]);
        assert!(!run(&at, &["cat-file", "--batch-all-objects", "--batch"]).contains("key"));
    }
}

/// A small file can hold a large folder, and nobody finds that out by a full disk.
#[test]
fn a_folder_that_is_larger_than_there_is_room_is_refused_before_it_is_written() {
    let it = Two::with(World::new());
    let theirs = cloned(&it);
    it.w.write("zeros.bin", vec![0_u8; 5 << 20]);
    let packed = it.packs();
    assert!(fs::metadata(it.file()).unwrap().len() < 100_000);
    let no = it.there.unpacks(&it.file(), &packed, None, &it.at(), 4 << 20).unwrap_err();
    assert_eq!((no.code, &*no.words), (NoCode::Invalid, "too large, 5 MB"));
    it.nothing_there();
    assert!(it.there.lays_in(&it.file(), &packed, &theirs, 4 << 20).is_err());
    assert_eq!(status(&theirs), Vec::<String>::new());
}

/// Whatever people call them, and one with another name by how it begins.
#[test]
fn keys_with_other_names_stay_too() {
    let it = Two::with(World::new());
    let keys = [
        ".env-prod",
        "AuthKey_AB12.p8",
        "deploy_key",
        "id_rsa_work",
        "prod.env",
        "service-account.json",
        "terraform.tfstate",
        "terraform.tfstate.backup",
        "vpn.ovpn",
    ];
    keys.iter().for_each(|name| it.w.write(name, "x\n"));
    it.w.write("work", "-----BEGIN OPENSSH PRIVATE KEY-----\npretend\n");
    it.w.write("robot.json", "{\"type\": \"x\", \"private_key\": \"-----BEGIN PRIVATE KEY-----\\npretend\"}\n");
    let fine = ["id_rsa_work.pub", "example.env", "deploy_key.rs", "keyboard.json", "public_key"];
    fine.iter().for_each(|name| it.w.write(name, "x\n"));
    let packed = it.sends();
    let mut all: Vec<&str> = keys.into_iter().chain(["work", "robot.json"]).collect();
    all.sort_unstable();
    assert_eq!(packed.stays, all);
    assert!(fine.iter().all(|name| it.at().join(name).exists()));
}

#[test]
fn a_branch_is_itself_also_beside_a_tag_of_its_name() {
    let it = Two::with(World::new());
    it.w.git(&["checkout", "-qb", "v2"]);
    it.w.git(&["tag", "v2"]);
    it.w.write("c.txt", "c\n");
    assert_eq!(it.sends().branch.as_deref(), Some("v2"));
    assert_eq!(run(&it.at(), &["for-each-ref", "--format=%(refname)"]).trim(), "refs/heads/v2");
}

/// What git says has whole paths in it, and names of people.
#[test]
fn what_goes_wrong_is_said_without_a_path() {
    let it = Two::with(World::new());
    let packed = it.packs();
    fs::write(it.file(), "no such file\n").unwrap();
    let no = it.there.unpacks(&it.file(), &packed, None, &it.at(), MOST).unwrap_err();
    assert_eq!(no.words, "Git couldn't unpack the files.");
    let into = it.w.room.path().join("not there/parcel");
    assert_eq!(it.here.packs(&it.w.root, None, MOST, &into).unwrap_err().words, "Git couldn't package the files.");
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
            let no = it.there.unpacks(&it.file(), &packed, None, &it.at(), MOST).unwrap_err();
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
        assert!(it.there.unpacks(&it.file(), &packed, None, &it.at(), MOST).is_err(), "{packed:?}");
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
        assert!(it.there.unpacks(&it.file(), &packed, None, &it.at(), MOST).is_err(), "{most}");
        it.nothing_there();
    }
    // Nobody's folder is written over.
    fs::write(it.file(), &whole).unwrap();
    fs::create_dir(it.at()).unwrap();
    fs::write(it.at().join("mine.txt"), "mine").unwrap();
    assert!(it.there.unpacks(&it.file(), &packed, None, &it.at(), MOST).is_err());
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

// From here on: of somebody who read it.

/// Point 1. Sign-ins of programs and keys whose names say so, in a folder with git and in one without.
#[test]
fn read_sign_ins_of_programs_and_other_keys_stay_too() {
    let keys = [
        ".codex/auth.json",
        ".config/gcloud/application_default_credentials.json",
        ".config/gh/hosts.yml",
        ".dev.vars",
        ".docker/config.json",
        ".gemini/oauth_creds.json",
        ".local/share/opencode/auth.json",
        ".vault-token",
        ".yarnrc.yml",
        "credentials.csv",
        "secrets.prod.yaml",
        "signing.asc",
        "token.json",
    ];
    for with_git in [true, false] {
        let it = Two::with(World::new());
        for name in keys {
            let pgp = "-----BEGIN PGP PRIVATE KEY BLOCK-----\n\npretend\n";
            it.w.write(name, if name == "signing.asc" { pgp } else { "pretend: secret\n" });
        }
        if !with_git {
            fs::remove_dir_all(it.w.root.join(".git")).unwrap();
        }
        let packed = it.sends();
        let went: Vec<_> = keys.iter().filter(|name| it.at().join(name).exists()).collect();
        let unnamed: Vec<_> = keys.iter().filter(|name| !packed.stays.iter().any(|it| it == *name)).collect();
        assert_eq!((went, unnamed), (vec![], vec![]), "with git: {with_git}");
    }
}

/// Point 3. Git was told there not to look at a file, and it is another one than in the commit.
#[test]
fn read_a_file_that_git_was_told_not_to_look_at_there_does_not_give_way() {
    for flag in ["--skip-worktree", "--assume-unchanged"] {
        let it = Two::with(World::new());
        let has = it.w.git(&["rev-parse", "HEAD"]).trim().to_owned();
        let theirs = it.w.room.path().join("theirs");
        run(it.w.room.path(), &["clone", "-q", "--no-local", "work with space", "theirs"]);
        let name = run(&theirs, &["ls-files"]).lines().next().unwrap().to_owned();
        fs::write(theirs.join(&name), "only there\n").unwrap();
        run(&theirs, &["update-index", flag, &name]);
        it.w.write(&name, "from here\n");
        let packed = it.here.packs(&it.w.root, Some(&has), MOST, &it.file()).unwrap();
        let laid = it.there.lays_in(&it.file(), &packed, &theirs, MOST);
        let now = fs::read_to_string(theirs.join(&name)).unwrap();
        assert_eq!((now.lines().next(), laid.ok()), (Some("only there"), Some(false)), "{flag}");
    }
}

/// Point 5. What was made ready beside the folder is gone also when the file could not be written.
#[test]
fn read_a_file_that_cannot_be_written_leaves_the_folder_and_novas_own_as_they_were() {
    let it = Two::with(World::new());
    it.w.write("new.txt", "new\n");
    let before = (lies(&it.w.root), status(&it.w.root));
    let nowhere = it.w.room.path().join("is/not/there");
    assert!(it.here.packs(&it.w.root, None, MOST, &nowhere).is_err());
    assert_eq!((lies(&it.w.root), status(&it.w.root)), before);
    let left = fs::read_dir(it.w.room.path().join("one/nova")).unwrap().flatten();
    assert!(left.map(|it| it.file_name().into_string().unwrap()).all(|it| !it.starts_with("parcel-")));
}

/// Many a file is called as a sign-in is, and is none.
#[test]
fn what_is_called_as_a_sign_in_and_is_none_goes() {
    let fine = [
        ".codex/config.toml",
        ".docker/Dockerfile",
        ".gemini/settings.json",
        "design/tokens.json",
        "locales/en/auth.json",
        "secrets.prod.example.yaml",
        "secrets/how.md",
        "src/credentials.prod.rs",
    ];
    for with_git in [true, false] {
        let it = Two::with(World::new());
        fine.iter().for_each(|name| it.w.write(name, "no key\n"));
        if !with_git {
            fs::remove_dir_all(it.w.root.join(".git")).unwrap();
        }
        assert_eq!(it.sends().stays, Vec::<String>::new(), "with git: {with_git}");
        assert!(fine.iter().all(|name| it.at().join(name).exists()));
    }
}

/// Nobody writes its history anew, so a key in a commit goes. That is said before, and not of one that lies there already.
#[test]
fn a_key_in_a_commit_is_named_before_it_goes() {
    let it = Two::with(World::new());
    let w = &it.w;
    let secret = "-----BEGIN PRIVATE KEY-----\npretend\n";
    let public = "-----BEGIN CERTIFICATE-----\npretend\n";
    let first = w.git(&["rev-parse", "HEAD"]).trim().to_owned();
    for (name, text) in [
        ("prod.key", secret),
        ("server.pem", public),
        (".env", "A=1\n"),
        (".npmrc", "save-exact=true\n"),
        ("web/.npmrc", "//registry/:_authToken=pretend\n"),
        ("web/.yarnrc.yml", "npmAuthToken: \"${TOKEN}\"\n"),
    ] {
        w.write(name, text);
    }
    w.git(&["add", "-A", "-f"]);
    w.git(&["commit", "-qm", "Second"]);
    let along = |has: Option<&str>| it.here.weighs(&w.root, has, MOST).unwrap().along;
    let named = [".env", "prod.key", "web/.npmrc"];
    assert_eq!(along(None), named);
    assert_eq!(along(Some(&first)), named);
    let second = w.git(&["rev-parse", "HEAD"]).trim().to_owned();
    assert_eq!(along(Some(&second)), Vec::<String>::new());
}
