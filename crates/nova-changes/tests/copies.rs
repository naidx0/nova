//! A copy for one helper: what is in it, how its changes come back, and what happens when others changed the same.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_changes::Shelf;
use nova_model::changes::*;
use std::{fs, path::PathBuf};
use world::*;

struct Copies {
    w: World,
    shelf: Shelf,
}

impl Copies {
    fn new(settings: &[(&str, &str)]) -> Self {
        let w = World::with(settings);
        // Not the shelf of the world's own book: two of them know a folder twice, as an engine never does.
        let shelf = shelf(w.room.path(), None);
        Self { w, shelf }
    }

    fn at(&self, name: &str) -> PathBuf {
        self.w.room.path().join("copies").join(name)
    }

    fn make(&self, name: &str) -> PathBuf {
        self.shelf.copy(&self.w.root, &self.at(name)).unwrap();
        self.at(name)
    }

    fn take(&self, name: &str) -> Vec<String> {
        self.shelf.take(&self.at(name), self.w.thing, name).unwrap()
    }

    fn a(&self) -> String {
        String::from_utf8(self.w.read("a.txt")).unwrap()
    }

    /// Everything but git's own, with what is in it.
    fn all(&self) -> Vec<(String, Vec<u8>)> {
        let names = self.w.git(&["ls-files", "--cached", "--others", "--exclude-standard"]);
        let there = |name: &&str| self.w.root.join(name).is_file();
        names.lines().filter(there).map(|name| (name.into(), self.w.read(name))).collect()
    }
}

fn change(at: &std::path::Path, from: &str, to: &str) {
    let text = fs::read_to_string(at.join("a.txt")).unwrap();
    assert!(text.contains(from), "{from} is not in {text}");
    fs::write(at.join("a.txt"), text.replacen(from, to, 1)).unwrap();
}

#[test]
fn project_files_named_like_staging_survive_open_take_and_undo() {
    let it = Copies::new(&[]);
    it.w.write(".nova-part/0", "mine");
    let copy = it.make("one");
    assert_eq!(it.w.read(".nova-part/0"), b"mine");
    fs::write(copy.join("a.txt"), "changed").unwrap();
    assert!(it.take("one").is_empty());
    it.shelf.book(&it.w.root).unwrap().undo().unwrap();
    assert_eq!(it.w.read(".nova-part/0"), b"mine");
}

#[test]
fn a_copy_is_the_project_as_it_lies_there_and_leaves_no_trace_in_it() {
    let it = Copies::new(&[]);
    it.w.write("gone.txt", "gone\n");
    it.w.write(".gitignore", "built/\n.env\n");
    it.w.git(&["add", "-A"]);
    it.w.git(&["commit", "-qm", "Second"]);
    fs::remove_file(it.w.root.join("gone.txt")).unwrap();
    it.w.write("a.txt", "in no commit\n");
    it.w.write("new/b.txt", "nobody knows it\n");
    it.w.write("built/large.o", "left out\n");
    it.w.write(".env", "KEY=1\n");
    let (status, index) = (it.w.git(&["status", "--porcelain"]), it.w.read(".git/index"));
    let copy = it.make("one");
    assert_eq!(fs::read_to_string(copy.join("a.txt")).unwrap(), "in no commit\n");
    assert_eq!(fs::read_to_string(copy.join("new/b.txt")).unwrap(), "nobody knows it\n");
    assert!(!copy.join("gone.txt").exists() && !copy.join("built").exists() && !copy.join(".env").exists());
    assert_eq!(run(&copy, &["status", "--porcelain"]), status, "for git it is as the project");
    assert_eq!(it.shelf.changed(&copy).unwrap().0, 0);
    // The person's own things are as before: no branch, no other index.
    assert_eq!((it.w.git(&["branch", "--list"]), it.w.read(".git/index")), ("* main\n".into(), index));
    it.shelf.throw(&copy).unwrap();
    assert!(!copy.exists());
    assert_eq!(it.w.git(&["worktree", "list"]).lines().count(), 1);
    // A second time there is nothing to do, and that is no mistake.
    it.shelf.throw(&copy).unwrap();
}

#[test]
fn everything_comes_back_as_one_over_what_happened_meanwhile_and_can_be_undone() {
    let it = Copies::new(&[]);
    it.w.write("run.sh", "#!/bin/sh\n");
    it.w.write("old.bin", [0, 1, 2, 255]);
    it.w.git(&["add", "-A"]);
    it.w.git(&["commit", "-qm", "Second"]);
    it.w.write("mine.txt", "half a thought\n");
    let copy = it.make("one");
    change(&copy, "3\n", "three\n");
    fs::write(copy.join("old.bin"), [9, 0, 9]).unwrap();
    fs::create_dir(copy.join("new")).unwrap();
    fs::write(copy.join("new/b.txt"), "b\n").unwrap();
    fs::remove_file(copy.join("run.sh")).unwrap();
    // Its agent may commit there. That is no other thing.
    run(&copy, &["add", "a.txt"]);
    run(&copy, &["commit", "-qm", "Three"]);
    assert_eq!(it.shelf.changed(&copy).unwrap().0, 4);
    let look = it.shelf.book(&copy).unwrap().look(it.w.thing, Span::Last, "").unwrap();
    assert_eq!((look.count, look.commit.all), (4, false), "all of it is shown, and the person commits in the project");
    // What the person did in the meantime, in the same file and beside it.
    it.w.write("a.txt", it.a().replace("17\n", "seventeen\n"));
    it.w.write("mine.txt", "a thought\n");
    let before = it.all();

    assert_eq!(it.take("one"), Vec::<String>::new());
    assert!(it.a().contains("three\n") && it.a().contains("seventeen\n"), "{}", it.a());
    assert_eq!((it.w.read("old.bin"), it.w.read("new/b.txt")), (vec![9, 0, 9], b"b\n".to_vec()));
    assert_eq!(it.w.read("mine.txt"), b"a thought\n");
    assert!(!it.w.root.join("run.sh").exists());
    assert_eq!(it.w.git(&["log", "--format=%s"]), "Second\nFirst\n", "nothing is committed");
    // It is found among the changes, as that of its thread.
    let book = it.shelf.book(&it.w.root).unwrap();
    let look = book.look(it.w.thing, Span::Last, "").unwrap();
    let mut paths: Vec<_> = look.files.iter().map(|file| &*file.path).collect();
    paths.sort_unstable();
    assert_eq!(paths, ["a.txt", "new/b.txt", "old.bin", "run.sh"]);
    book.undo().unwrap();
    assert_eq!(it.all(), before);
}

/// The one that this is all for: the same line in the same second.
/// A session that works in a copy is forked: both go on from the same state, and each brings into the project what is its own.
#[test]
fn a_copy_of_a_copy_begins_as_that_one_lies_there_and_belongs_to_the_same_project() {
    let it = Copies::new(&[]);
    let first = it.make("first");
    change(&first, "3\n", "three\n");
    fs::write(first.join("new.txt"), "new").unwrap();
    it.w.write("b.txt", "the project goes on");
    let second = it.at("second");
    it.shelf.copy_too(&first, &second).unwrap();
    assert_eq!(fs::read(second.join("a.txt")).unwrap(), fs::read(first.join("a.txt")).unwrap());
    assert_eq!(fs::read_to_string(second.join("new.txt")).unwrap(), "new");
    assert_eq!(it.shelf.changed(&second).unwrap(), (2, vec![]), "counted from where the first one began");
    fs::write(second.join("more.txt"), "more").unwrap();
    assert!(!first.join("more.txt").exists() && !it.w.root.join("more.txt").exists());
    // It goes without the first one.
    it.shelf.throw(&first).unwrap();
    assert!(it.take("second").is_empty());
    assert!(it.a().contains("three\n"));
    assert_eq!((it.w.read("new.txt"), it.w.read("more.txt")), (b"new".to_vec(), b"more".to_vec()));
    assert_eq!(it.w.read("b.txt"), b"the project goes on");
}

#[test]
fn a_clash_changes_nothing_and_its_agent_settles_it_in_the_copy() {
    let it = Copies::new(&[]);
    let (one, two) = (it.make("one"), it.make("two"));
    change(&one, "3\n", "one\n");
    change(&two, "3\n", "two\n");
    change(&two, "17\n", "seventeen\n");
    assert_eq!(it.take("one"), Vec::<String>::new());
    let before = it.all();
    assert_eq!(it.take("two"), ["a.txt"]);
    assert_eq!(it.all(), before, "nothing changes in the project");
    let both = fs::read_to_string(two.join("a.txt")).unwrap();
    assert!(["<<<<<<< ", "one\n", "two\n", "seventeen\n"].iter().all(|it| both.contains(it)), "{both}");
    // Left as it is, it is no result.
    assert_eq!(it.take("two"), ["a.txt"]);
    assert_eq!((it.all(), fs::read_to_string(two.join("a.txt")).unwrap()), (before, both.clone()));
    // Settled, it goes over. What the first one did stays, and what came meanwhile too.
    let start = both.find("<<<<<<< ").unwrap();
    let end = both.find(">>>>>>> ").unwrap();
    let end = end + both[end..].find('\n').unwrap() + 1;
    fs::write(two.join("a.txt"), format!("{}one and two\n{}", &both[..start], &both[end..])).unwrap();
    it.w.write("c.txt", "later\n");
    assert_eq!(it.shelf.changed(&two).unwrap().0, 1, "only its own, against the project that was put into it");
    assert_eq!(it.take("two"), Vec::<String>::new());
    assert!(it.a().contains("2\none and two\n4\n") && it.a().contains("seventeen\n"), "{}", it.a());
    assert_eq!(it.w.read("c.txt"), b"later\n");
}

/// There is no way to have both in one file. So nothing is touched, neither here nor there, and the person hears of it.
#[test]
fn a_picture_that_both_changed_and_a_file_that_one_took_away_are_not_lost() {
    for (name, theirs, ours) in
        [("face.png", Some([0, 2]), Some([0, 3])), ("a.txt", None, Some([51, 10])), ("a.txt", Some([51, 10]), None)]
    {
        let it = Copies::new(&[]);
        it.w.write("face.png", [0, 1]);
        it.w.git(&["add", "-A"]);
        it.w.git(&["commit", "-qm", "Second"]);
        let copy = it.make("one");
        let put = |at: PathBuf, bytes: Option<[u8; 2]>| match bytes {
            Some(bytes) => fs::write(at.join(name), bytes).unwrap(),
            None => fs::remove_file(at.join(name)).unwrap(),
        };
        put(copy.clone(), theirs);
        put(it.w.root.clone(), ours);
        for _ in 0..2 {
            let no = it.shelf.take(&copy, it.w.thing, "one").unwrap_err().words;
            assert!(no.starts_with(&format!("{name} was changed")), "{no}");
            let there = [&copy, &it.w.root].map(|at| fs::read(at.join(name)).ok());
            assert_eq!(there, [theirs, ours].map(|it| it.map(Vec::from)), "each has its own still");
        }
        // The person chose the one of the helper.
        put(it.w.root.clone(), theirs);
        assert_eq!(it.take("one"), Vec::<String>::new());
        assert_eq!(fs::read(it.w.root.join(name)).ok(), theirs.map(Vec::from));
    }
}

#[test]
fn line_ends_a_folder_below_and_what_is_too_large_to_compare() {
    let it = Copies::new(&[("core.autocrlf", "true")]);
    it.w.write("web/page.txt", "one\r\ntwo\r\n");
    it.w.git(&["add", "-A"]);
    it.w.git(&["commit", "-qm", "Second"]);
    let large = |byte| vec![byte; (32 << 20) + 1];
    it.w.write("film.mov", large(1));
    assert_eq!(it.shelf.copies(&it.w.root.join("web")), Ok("web".into()));
    // From a folder below its top it is the same repository.
    it.shelf.copy(&it.w.root.join("web"), &it.at("one")).unwrap();
    let copy = it.at("one");
    assert_eq!((fs::read(copy.join("film.mov")).unwrap(), it.shelf.changed(&copy).unwrap().0), (large(1), 0));
    fs::write(copy.join("web/page.txt"), "one\r\nand two\r\n").unwrap();
    assert_eq!(it.take("one"), Vec::<String>::new());
    assert_eq!(it.w.read("web/page.txt"), b"one\r\nand two\r\n");
    // Nova has no copy of what it was, so it does not write over it, and it says so.
    fs::write(copy.join("film.mov"), large(3)).unwrap();
    fs::write(copy.join("web/page.txt"), "one\r\nand two more\r\n").unwrap();
    let no = it.shelf.take(&copy, it.w.thing, "one").unwrap_err().words;
    assert!(no.starts_with("film.mov is larger than 32 MB"), "{no}");
    assert_eq!((it.w.read("web/page.txt"), it.w.read("film.mov")), (b"one\r\nand two\r\n".to_vec(), large(1)));
}

/// A model of a hundred megabytes that lies by itself in its folder, and in no commit.
#[test]
fn a_large_file_alone_in_its_folder_comes_along() {
    let it = Copies::new(&[]);
    let large = vec![7; (32 << 20) + 1];
    it.w.write("models/small/big.bin", &large);
    let copy = it.make("one");
    assert!(fs::read(copy.join("models/small/big.bin")).unwrap() == large);
}

/// Letters of others, spaces, a path longer than Windows once took, a file that was a folder and one that is one now.
#[test]
fn every_kind_of_name_goes_over_and_comes_out_again() {
    let it = Copies::new(&[]);
    let long = format!("{0}/{0}/{0}/{0}/long.txt", "a folder with a long name, as some tools make them for nobody");
    let names = [
        "with space/a b.txt",
        "\u{fc}ber/\u{65e5}\u{672c}.txt",
        "it's (1) & [more] %PATH% $HOME.txt",
        "-dash.txt",
        ".hidden",
        &long,
    ];
    names.iter().for_each(|name| it.w.write(name, "old\n"));
    it.w.write("was/folder/a.txt", "old\n");
    it.w.write("file", "old\n");
    it.w.git(&["-c", "core.longpaths=true", "add", "-A"]);
    it.w.git(&["commit", "-qm", "Second"]);
    let copy = it.make("one");
    names.iter().for_each(|name| fs::write(copy.join(name), "new\n").unwrap());
    fs::remove_dir_all(copy.join("was")).unwrap();
    fs::write(copy.join("was"), "a file now\n").unwrap();
    fs::remove_file(copy.join("file")).unwrap();
    fs::create_dir(copy.join("file")).unwrap();
    fs::write(copy.join("file/in.txt"), "a folder now\n").unwrap();
    let before = it.all();
    assert_eq!(it.take("one"), Vec::<String>::new());
    names.iter().for_each(|name| assert_eq!(it.w.read(name), b"new\n", "{name}"));
    assert_eq!((it.w.read("was"), it.w.read("file/in.txt")), (b"a file now\n".to_vec(), b"a folder now\n".to_vec()));
    let status = it.w.git(&["-c", "core.longpaths=true", "status", "--porcelain", "--ignored"]);
    assert!(
        !status.contains(".nova-part")
            && fs::read_dir(&it.w.root).unwrap().flatten().all(|it| it.file_name() != ".nova-part"),
        "{status}"
    );
    it.shelf.book(&it.w.root).unwrap().undo().unwrap();
    assert_eq!(it.all(), before);
}

/// `readme.txt` is `README.txt` now, and so with a folder. For most disks both are one file.
#[test]
fn only_other_capitals_go_over_too() {
    let it = Copies::new(&[]);
    it.w.write("readme.txt", "read me\n");
    it.w.write("docs/one.txt", "one\n");
    it.w.git(&["add", "-A"]);
    it.w.git(&["commit", "-qm", "Second"]);
    let copy = it.make("one");
    fs::rename(copy.join("readme.txt"), copy.join("README.txt")).unwrap();
    fs::rename(copy.join("docs"), copy.join("Docs")).unwrap();
    assert_eq!(it.shelf.changed(&copy).unwrap().0, 4, "two went and two came");
    let there = || {
        let names = |at: PathBuf| {
            fs::read_dir(at).unwrap().map(|it| it.unwrap().file_name().into_string().unwrap()).collect::<Vec<_>>()
        };
        let mut all = names(it.w.root.clone());
        all.retain(|it| it.to_lowercase() == "readme.txt" || it.to_lowercase() == "docs");
        all.sort_unstable();
        all
    };
    assert_eq!(it.take("one"), Vec::<String>::new());
    assert_eq!(there(), ["Docs", "README.txt"]);
    assert_eq!((it.w.read("README.txt"), it.w.read("Docs/one.txt")), (b"read me\n".to_vec(), b"one\n".to_vec()));
    it.shelf.book(&it.w.root).unwrap().undo().unwrap();
    assert_eq!(there(), ["docs", "readme.txt"]);
}

/// A goal takes a turn back. The person's files and those of the turn before have the line ends they had.
#[test]
fn what_goes_back_keeps_the_ends_of_its_lines() {
    let it = Copies::new(&[("core.autocrlf", "true"), ("core.safecrlf", "false")]);
    let files = [("short.txt", "1\n2\n"), ("long.txt", "1\r\n2\r\n"), ("both.txt", "1\r\n2\n3")];
    files.iter().for_each(|(name, text)| it.w.write(name, text));
    let copy = it.make("one");
    fs::write(copy.join("made.txt"), "by the first turn\n").unwrap();
    fs::write(copy.join("both.txt"), "1\r\n2\nand 3").unwrap();
    let good = it.shelf.since(&copy, None, &[]).unwrap().0;
    let all = ["short.txt", "long.txt", "both.txt", "made.txt"];
    let lay = || all.map(|name| fs::read(copy.join(name)).unwrap());
    let before = lay();
    all.iter().for_each(|name| fs::write(copy.join(name), "worse\n").unwrap());
    it.shelf.back(&copy, &good).unwrap();
    assert_eq!(lay(), before);
}

/// Git is told to give long line ends, and here lie files with short ones and with both.
#[test]
fn lines_that_nobody_changed_keep_their_ends() {
    let it = Copies::new(&[("core.autocrlf", "true"), ("core.safecrlf", "false")]);
    for (name, text) in [("short.txt", "1\n2\n3\n"), ("long.txt", "1\r\n2\r\n3\r\n"), ("both.txt", "1\r\n2\r\n3\n4\n5")]
    {
        it.w.write(name, text);
    }
    it.w.git(&["add", "-A"]);
    it.w.git(&["commit", "-qm", "Second"]);
    let copy = it.make("one");
    for name in ["short.txt", "long.txt", "both.txt"] {
        let text = fs::read_to_string(copy.join(name)).unwrap();
        assert_eq!(text.as_bytes(), it.w.read(name), "{name} must reach the helper byte for byte");
        fs::write(copy.join(name), text.replacen('2', "two", 1)).unwrap();
    }
    fs::write(copy.join("run.sh"), "#!/bin/sh\n").unwrap();
    assert_eq!(it.take("one"), Vec::<String>::new());
    assert_eq!(it.w.read("short.txt"), b"1\ntwo\n3\n");
    assert_eq!(it.w.read("long.txt"), b"1\r\ntwo\r\n3\r\n");
    assert_eq!(it.w.read("both.txt"), b"1\r\ntwo\r\n3\n4\n5");
    assert_eq!(it.w.read("run.sh"), b"#!/bin/sh\n", "as its helper wrote it");
}

#[cfg(unix)]
#[test]
fn links_go_over_as_links_and_nothing_is_written_through_one() {
    use std::os::unix::fs::symlink;
    let it = Copies::new(&[]);
    symlink("a.txt", it.w.root.join("link")).unwrap();
    it.w.write("sub/b.txt", "b\n");
    it.w.git(&["add", "-A"]);
    it.w.git(&["commit", "-qm", "Second"]);
    let copy = it.make("one");
    fs::remove_file(copy.join("link")).unwrap();
    symlink("sub/b.txt", copy.join("link")).unwrap();
    symlink("nowhere", copy.join("new")).unwrap();
    let a = it.a();
    assert_eq!(it.take("one"), Vec::<String>::new());
    let to = |name: &str| fs::read_link(it.w.root.join(name)).unwrap();
    assert_eq!((to("link"), to("new"), it.a()), ("sub/b.txt".into(), "nowhere".into(), a));
    // A folder of the project leads out of it by now.
    fs::write(copy.join("sub/c.txt"), "c\n").unwrap();
    let out = it.w.room.path().join("out");
    fs::rename(it.w.root.join("sub"), &out).unwrap();
    symlink(&out, it.w.root.join("sub")).unwrap();
    assert!(it.shelf.take(&copy, it.w.thing, "one").is_err());
    assert!(!out.join("c.txt").exists());
}

/// Git leaves it out in the project, so nobody saw it there. In the copy it is a file like any other.
#[test]
fn what_git_does_not_see_in_the_project_is_not_written_over() {
    let it = Copies::new(&[]);
    it.w.write(".git/info/exclude", "notes.txt\n");
    let copy = it.make("one");
    it.w.write("notes.txt", "mine\n");
    run(&copy, &["config", "core.excludesFile", "none"]);
    fs::write(copy.join("a.txt"), "other\n").unwrap();
    fs::write(copy.join("notes.txt"), "of the helper\n").unwrap();
    run(&copy, &["add", "-f", "notes.txt"]);
    let (before, (_, left)) = (it.a(), it.shelf.changed(&copy).unwrap());
    if left.is_empty() {
        let no = it.shelf.take(&copy, it.w.thing, "one").unwrap_err().words;
        assert!(no.contains("notes.txt"), "{no}");
        assert_eq!(it.a(), before);
    } else {
        assert_eq!(left, ["notes.txt"], "it is named");
        assert_eq!(it.take("one"), Vec::<String>::new());
    }
    assert_eq!(it.w.read("notes.txt"), b"mine\n");
}

/// The person goes on, thinks better of it, and presses Undo in the line of the helper.
#[test]
fn what_was_taken_over_comes_out_again_and_nothing_of_it_is_lost() {
    let it = Copies::new(&[]);
    let copy = it.make("one");
    change(&copy, "3\n", "three\n");
    fs::write(copy.join("new.txt"), "new\n").unwrap();
    assert_eq!(it.take("one"), Vec::<String>::new());
    it.shelf.throw(&copy).unwrap();
    it.w.write("a.txt", it.a().replace("17\n", "seventeen\n"));
    it.shelf.gives_back(&it.w.root, &copy, it.w.thing, "one").unwrap();
    assert!(it.a().contains("2\n3\n4\n") && it.a().contains("seventeen\n"), "{}", it.a());
    assert!(!it.w.root.join("new.txt").exists());
    // It is there as before, and goes in once more.
    assert_eq!(it.shelf.changed(&copy).unwrap().0, 2);
    assert_eq!(it.take("one"), Vec::<String>::new());
    assert!(it.a().contains("three\n") && it.a().contains("seventeen\n") && it.w.read("new.txt") == b"new\n");
    // Where somebody wrote over it, nothing is taken out.
    it.shelf.throw(&copy).unwrap();
    change(&it.w.root, "three\n", "mine\n");
    let before = it.all();
    let no = it.shelf.gives_back(&it.w.root, &copy, it.w.thing, "one").unwrap_err().words;
    assert!(no.contains("a.txt"), "{no}");
    assert_eq!(it.all(), before);
}

const PAGES: usize = 60;

#[test]
fn a_stage_that_stayed_behind_does_not_block_the_next_write() {
    let it = Copies::new(&[]);
    let copy = it.make("one");
    change(&copy, "3\n", "three\n");
    assert!(it.take("one").is_empty());
    it.shelf.throw(&copy).unwrap();
    let books = fs::read_dir(it.w.room.path().join("nova")).unwrap();
    let bytes = books.flatten().find_map(|it| fs::read(it.path().join("state.json")).ok()).unwrap();
    let state: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let old = it.w.root.join(format!(".nova-part-{}", state["stage"].as_str().unwrap()));
    fs::create_dir(&old).unwrap();
    fs::write(old.join("4"), "left over").unwrap();
    it.shelf.book(&it.w.root).unwrap().undo().unwrap();
    assert!(it.a().contains("\n3\n"));
}

#[test]
#[ignore = "started by the next one"]
fn undoes_until_it_is_killed() {
    let Some(room) = std::env::var_os("NOVA_ROOM").map(PathBuf::from) else { return };
    shelf(&room, None).book(&room.join("work with space")).unwrap().undo().unwrap();
}

#[test]
fn a_kill_during_undo_leaves_no_stage_after_reopening() {
    let it = Copies::new(&[]);
    let before = it.all();
    let copy = it.make("one");
    change(&copy, "3\n", "three\n");
    assert!(it.take("one").is_empty());
    let stage = || {
        fs::read_dir(&it.w.root).unwrap().flatten().find(|f| f.file_name().to_string_lossy().starts_with(".nova-part-"))
    };
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "copies::undoes_until_it_is_killed"])
        .env("NOVA_ROOM", it.w.room.path())
        .spawn()
        .unwrap();
    while stage().is_none() && child.try_wait().unwrap().is_none() {
        std::thread::yield_now();
    }
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(stage().is_some(), "missed the write");
    let book = shelf(it.w.room.path(), None).book(&it.w.root).unwrap();
    assert!(stage().is_none(), "the stage was not recorded before writing");
    book.undo().unwrap();
    assert_eq!(it.all(), before);
}

/// Not a test of its own: the engine that the next one ends.
#[test]
#[ignore = "started by the next one"]
fn takes_over_until_it_is_killed() {
    let Some(room) = std::env::var_os("NOVA_ROOM").map(PathBuf::from) else { return };
    let thing = serde_json::from_str(&std::env::var("NOVA_THING").unwrap()).unwrap();
    let shelf = shelf(&room, None);
    fs::write(room.join("begins"), "").unwrap();
    let took = shelf.take(&room.join("copies/one"), thing, "one").unwrap();
    assert_eq!(took, Vec::<String>::new());
}

/// Its end can come at any moment. The project is as it was or half there, never with half a file or one of Nova's own, and
/// the next engine brings it to its end, as one job and one step back.
#[test]
fn killed_at_any_moment_it_goes_on_and_is_one_step_back() {
    let mut cut = 0;
    for at in 0..24 {
        let it = Copies::new(&[]);
        (0..PAGES).for_each(|n| it.w.write(&format!("pages/{n}.txt"), format!("old {n}\n")));
        let copy = it.make("one");
        for n in 0..PAGES {
            fs::write(copy.join(format!("pages/{n}.txt")), format!("new {n}\n").repeat(500)).unwrap();
        }
        fs::remove_file(copy.join("a.txt")).unwrap();
        fs::write(copy.join("b.txt"), "b\n").unwrap();
        let before = it.all();
        let mut engine = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "copies::takes_over_until_it_is_killed"])
            .env("NOVA_ROOM", it.w.room.path())
            .env("NOVA_THING", serde_json::to_string(&it.w.thing).unwrap())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        // Observe an actual replacement, independent of the machine's speed. Also kill before and after it.
        let begins = it.w.room.path().join("begins");
        let first = it.w.root.join("pages/0.txt");
        let started = || if at % 3 == 0 { begins.exists() } else { fs::metadata(&first).is_ok_and(|m| m.len() > 100) };
        while !started() && engine.try_wait().unwrap().is_none() {
            std::thread::yield_now();
        }
        if at % 3 != 1 {
            std::thread::sleep(std::time::Duration::from_millis(at * if at % 3 == 0 { 12 } else { 2 }));
        }
        engine.kill().unwrap();
        engine.wait().unwrap();
        let page = |n: usize| it.w.read(&format!("pages/{n}.txt"));
        let new = |n: usize| format!("new {n}\n").repeat(500).into_bytes();
        let there = (0..PAGES).filter(|n| page(*n) == new(*n)).count();
        assert!((0..PAGES).all(|n| page(n) == new(n) || page(n) == format!("old {n}\n").into_bytes()), "half a file");
        cut += usize::from(0 < there && there < PAGES);

        let next = shelf(it.w.room.path(), None);
        assert_eq!(next.take(&copy, it.w.thing, "one").unwrap(), Vec::<String>::new());
        assert!(
            (0..PAGES).all(|n| page(n) == new(n)) && it.w.read("b.txt") == b"b\n" && !it.w.root.join("a.txt").exists()
        );
        assert!(
            fs::read_dir(&it.w.root)
                .unwrap()
                .flatten()
                .all(|f| !f.file_name().to_string_lossy().starts_with(".nova-part")),
            "nothing of Nova's stays there"
        );
        let book = next.book(&it.w.root).unwrap();
        assert_eq!(book.look(it.w.thing, Span::Last, "").unwrap().count as usize, PAGES + 2, "one job, after {there}");
        book.undo().unwrap();
        assert_eq!(it.all(), before, "one step back, after {there}");
    }
    assert!(cut > 0, "no process stopped between file replacements");
    println!("{cut} of 24 were cut off in the middle of writing");
}

/// A git that the engine before had started lives on for a moment. It puts what the next engine is just writing under its
/// own old name in the place of its index, half as it is.
#[test]
fn what_a_git_of_the_engine_before_still_writes_is_not_read() {
    let it = Copies::new(&[]);
    let copy = it.make("one");
    for (at, name) in ["index", "index-1"].into_iter().enumerate() {
        for own in fs::read_dir(it.w.room.path().join("nova")).unwrap().flatten().filter(|it| it.path().is_dir()) {
            fs::write(own.path().join(name), "DIRC").unwrap();
        }
        change(&copy, "3\n", &format!("three {at}\n3\n"));
        assert_eq!(it.take("one"), Vec::<String>::new());
        assert!(it.a().contains(&format!("three {at}\n")));
    }
}

/// An editor holds one of the last files. None of the others is written, and it is said which one it is.
#[cfg(windows)]
#[test]
fn a_file_of_the_project_that_another_program_holds_keeps_all_of_it_out() {
    use std::os::windows::fs::OpenOptionsExt;
    let it = Copies::new(&[]);
    ["b.txt", "z.txt"].iter().for_each(|name| it.w.write(name, "old\n"));
    let copy = it.make("one");
    ["a.txt", "b.txt", "z.txt"].iter().for_each(|name| fs::write(copy.join(name), "new\n").unwrap());
    let before = it.all();
    // Others may read it, and nobody may put another in its place.
    let held = fs::OpenOptions::new().read(true).share_mode(1).open(it.w.root.join("z.txt")).unwrap();
    let no = it.shelf.take(&copy, it.w.thing, "one").unwrap_err().words;
    assert!(no.contains("z.txt") && no.contains("open in another app"), "{no}");
    assert_eq!(it.all(), before);
    drop(held);
    assert_eq!(it.take("one"), Vec::<String>::new());
    assert_eq!(it.w.read("z.txt"), b"new\n");
}

/// What another program holds cannot be read, so nobody knows whether it changed.
#[cfg(windows)]
#[test]
fn a_file_in_the_copy_that_another_program_holds_is_said_and_nothing_is_taken() {
    use std::os::windows::fs::OpenOptionsExt;
    let it = Copies::new(&[]);
    let copy = it.make("one");
    change(&copy, "3\n", "three\n");
    fs::write(copy.join("report.txt"), "what I found\n").unwrap();
    let held = fs::OpenOptions::new().read(true).share_mode(0).open(copy.join("report.txt")).unwrap();
    let before = it.a();
    let no = it.shelf.take(&copy, it.w.thing, "one").unwrap_err().words;
    assert!(no.contains("report.txt") && no.contains("open in another app"), "{no}");
    assert_eq!(it.a(), before);
    assert!(it.shelf.changed(&copy).is_err(), "it does not count as nothing");
    drop(held);
    assert_eq!(it.take("one"), Vec::<String>::new());
    assert_eq!(it.w.read("report.txt"), b"what I found\n");
}

#[test]
fn without_git_or_a_commit_there_is_no_copy() {
    let (plain, empty, with) = (World::plain(), World::empty(&[]), World::new());
    let copies = |w: &World| shelf(w.room.path(), None).copies(&w.root);
    assert!(copies(&plain).is_err() && copies(&empty).is_err());
    assert_eq!(copies(&with), Ok("".into()));
    // Nothing is read there, so what git would say is no question here.
    with.git(&["pack-refs", "--all"]);
    assert!(copies(&with).is_ok());
    let gone = Shelf::new(with.room.path().join("nova"), || None);
    assert!(gone.copies(&with.root).is_err() && gone.copy(&with.root, &with.room.path().join("c")).is_err());
}

/// One could begin a copy with it, and only at the end of all work hear that nothing of it comes back.
#[test]
fn an_old_git_makes_no_copy_and_says_why() {
    let w = World::new();
    let says = |version: &str| {
        let tools = nova_changes::Tools { git: env!("CARGO_BIN_EXE_pretend-gh").into(), gh: None };
        fs::write(std::env::var_os("NOVA_GIT_VERSION").unwrap(), version).unwrap();
        Shelf::new(w.room.path().join("other"), move || Some(tools.clone())).copies(&w.root)
    };
    let no = says("git version 2.37.3").unwrap_err();
    assert!(no.contains("needs Git 2.38 or later"), "{no}");
    for new in
        ["git version 2.38.0", "git version 2.51.1.windows.1", "git version 3.0", "git version 2.39.5 (Apple Git-154)"]
    {
        assert_eq!(says(new), Ok("".into()), "{new}");
    }
}

/// On a Mac the system brings it in ten minutes, and nobody closes Nova for that.
#[test]
fn a_git_that_comes_while_nova_runs_is_found() {
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    static THERE: AtomicBool = AtomicBool::new(false);
    let w = World::new();
    let tools =
        || THERE.load(Relaxed).then(|| nova_changes::Tools { git: nova_changes::find("git").unwrap(), gh: None });
    let shelf = Shelf::new(w.room.path().join("later"), tools);
    assert_eq!(shelf.book(&w.root).err().unwrap().words, nova_model::NO_GIT);
    THERE.store(true, Relaxed);
    assert!(shelf.book(&w.root).is_ok());
}
