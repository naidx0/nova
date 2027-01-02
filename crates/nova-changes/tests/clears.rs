//! Nova keeps each state of a changed file as a copy of its own. Here: which of them go, and that nothing goes that anybody can
//! still ask for.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_changes::{Book, Shelf};
use nova_model::{RunId, ThingId, changes::*};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
    time::{Duration, SystemTime},
};
use world::*;

struct Kept {
    w: World,
    shelf: Shelf,
    book: Arc<Book>,
}

impl Kept {
    fn new() -> Self {
        Self::of(World::new())
    }

    fn of(w: World) -> Self {
        // Not the shelf of the world's own book: two of them know a folder twice, as an engine never does.
        let shelf = shelf(&w.room.path().join("other"), None);
        let book = shelf.book(&w.root).unwrap();
        Self { w, shelf, book }
    }

    /// Git names what lies here by 64 signs and not by 40.
    fn with_long_names() -> Self {
        let mut w = World::new();
        w.root = w.room.path().join("long");
        fs::create_dir(&w.root).unwrap();
        w.git(&["init", "-q", "--object-format=sha256"]);
        w.git(&["config", "user.name", "Kim"]);
        w.git(&["config", "user.email", "kim@example.com"]);
        w.write("a.txt", "old\n");
        w.git(&["add", "-A"]);
        w.git(&["commit", "-qm", "First"]);
        Self::of(w)
    }

    fn packs(&self) -> usize {
        self.files().iter().filter(|it| it.extension().is_some_and(|it| it == "pack")).count()
    }

    fn turn(&self, path: &str, text: impl AsRef<[u8]>) -> RunId {
        let run = RunId::new();
        self.book.begins(self.w.thing, run).unwrap();
        self.w.write(path, text);
        self.book.step(run, None, Some(&self.w.root.join(path)), "so").unwrap();
        self.book.ends(run).unwrap();
        run
    }

    /// The folder that Nova has for the project, and not that of a copy.
    fn own(&self) -> PathBuf {
        let all = fs::read_dir(self.w.room.path().join("other/nova")).unwrap().map(|it| it.unwrap().path());
        all.into_iter().find(|it| it.join("objects").is_dir()).unwrap()
    }

    fn files(&self) -> Vec<PathBuf> {
        let folders = fs::read_dir(self.own().join("objects")).unwrap().map(|it| it.unwrap().path());
        let folders = folders.filter(|it| it.file_name().is_some_and(|it| it != "info"));
        folders.flat_map(|it| fs::read_dir(it).unwrap().map(|it| it.unwrap().path())).collect()
    }

    fn size(&self) -> u64 {
        self.files().iter().map(|it| fs::metadata(it).unwrap().len()).sum()
    }

    /// Weeks later, and Nova was started anew meanwhile: with that its book is written whole.
    fn ages(&self) {
        shelf(&self.w.room.path().join("other"), None).book(&self.w.root).unwrap().late(RunId::new());
        ages(&self.own());
    }

    /// Everything that the books name and that is there, down to the last file of each tree. It is asked of one git: each one
    /// that starts takes a twentieth of a second on Windows, and here there are thousands of names.
    fn named(&self) -> BTreeSet<String> {
        let mut ids = String::new();
        for own in fs::read_dir(self.w.room.path().join("other/nova")).unwrap() {
            let Ok(text) = fs::read_to_string(own.unwrap().path().join("state.json")) else { continue };
            for id in text.split(|c: char| !c.is_ascii_hexdigit()).filter(|it| it.len() == 40) {
                ids += id;
                ids += "\n";
            }
        }
        let there = self.git_of(&["cat-file", "--batch-check"], &ids);
        let there = there.lines().filter_map(|it| it.split_once(' ')).filter(|(_, kind)| *kind != "missing");
        let (trees, others): (Vec<_>, Vec<_>) = there.partition(|(_, kind)| kind.starts_with("tree"));
        let trees: String = trees.iter().flat_map(|(id, _)| [*id, "\n"]).collect();
        let below = ["rev-list", "--objects", "--no-object-names", "--missing=allow-any", "--stdin"];
        let below = self.git_of(&below, &trees);
        others.iter().map(|(id, _)| *id).chain(below.lines()).map(str::to_owned).collect()
    }

    fn git(&self, args: &[&str]) -> String {
        self.git_of(args, "")
    }

    /// What git says to these names, a line for each.
    fn git_of(&self, args: &[&str], ids: &str) -> String {
        let list = self.w.room.path().join("ids");
        fs::write(&list, ids).unwrap();
        let mut git = Command::new(nova_changes::find("git").unwrap());
        git.args(args).current_dir(&self.w.root).env("GIT_OBJECT_DIRECTORY", self.own().join("objects"));
        if !self.w.root.join(".git").exists() {
            git.env("GIT_DIR", self.own().join("git"));
        }
        let said = git.stdin(fs::File::open(&list).unwrap()).stderr(Stdio::null()).output().unwrap();
        String::from_utf8(said.stdout).unwrap()
    }
}

/// A text that packs badly, another one for each number.
fn text(n: u64, long: usize) -> String {
    let mut seed = n.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut one = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        format!("{seed:016x}\n")
    };
    (0..long / 17).map(|_| one()).collect()
}

fn there(root: &Path) -> Vec<(PathBuf, u64)> {
    let (mut all, mut left) = (vec![], vec![root.join(".git")]);
    while let Some(next) = left.pop() {
        for it in fs::read_dir(next).unwrap().map(|it| it.unwrap().path()) {
            if it.is_dir() { left.push(it) } else { all.push((it.clone(), fs::metadata(&it).unwrap().len())) }
        }
    }
    all.sort();
    all
}

/// A file of 100 KB that changes in each turn was kept in each of its states for ever. Nova remembers a hundred turns.
#[test]
fn what_no_turn_needs_any_more_goes_and_all_that_one_can_still_ask_for_stays() {
    let it = Kept::new();
    let runs: Vec<_> = (0..130).map(|n| it.turn("large.txt", text(n, 100_000))).collect();
    it.ages();
    let (was, named, theirs) = (it.size(), it.named(), there(&it.w.root));
    let went = it.shelf.sweeps(&|| true).unwrap();
    assert!(it.size() < was * 8 / 10, "{} KB of {} KB are still there", it.size() / 1_000, was / 1_000);
    assert_eq!(went, was - it.size());
    assert_eq!(it.named(), named, "something that a turn names");
    assert_eq!(there(&it.w.root), theirs, "nothing in the person's own git");
    // The oldest one that is remembered, and a step back.
    let look = it.book.look(it.w.thing, Span::Job(runs[30]), "").unwrap();
    let lines = it.book.lines(&look.id, 0, 0, 20_000).unwrap();
    assert!(lines.iter().any(|it| text(29, 100_000).contains(&it.text)), "how it was before");
    assert!(it.shelf.sweeps(&|| true).unwrap() == 0, "nothing is left to clear");
}

/// It lies in no turn yet, and git does not write it again as long as the file is as it was.
#[test]
fn what_nova_saw_last_stays_though_no_turn_names_it() {
    let it = Kept::new();
    it.w.write("mine.txt", "of the person\n");
    it.book.look_ahead();
    it.ages();
    it.shelf.sweeps(&|| true).unwrap();
    let run = it.turn("mine.txt", "of the agent\n");
    let look = it.book.look(it.w.thing, Span::Job(run), "").unwrap();
    let lines = it.book.lines(&look.id, 0, 0, 100).unwrap();
    assert!(lines.iter().any(|it| it.text == "of the person"), "{lines:?}");
}

/// A copy keeps what it has in the store of its project.
#[test]
fn what_a_copy_needs_stays_and_it_can_still_be_taken_over() {
    let it = Kept::new();
    let at = it.w.room.path().join("copies/one");
    it.w.write("only-here.txt", "in no commit\n");
    it.shelf.copy(&it.w.root, &at).unwrap();
    fs::write(at.join("new.txt"), "from the copy\n").unwrap();
    assert_eq!(it.shelf.changed(&at).unwrap().0, 1);
    it.ages();
    let named = it.named();
    it.shelf.sweeps(&|| true).unwrap();
    assert_eq!(it.named(), named);
    assert!(it.shelf.take(&at, it.w.thing, "one").unwrap().is_empty());
    assert_eq!(it.w.read("new.txt"), b"from the copy\n");
    it.book.undo().unwrap();
    assert!(!it.w.root.join("new.txt").exists());
}

/// A file of more than 8 MB lies in a pack of its own, and those are the largest.
#[test]
fn a_large_file_that_nobody_needs_goes_too() {
    let it = Kept::new();
    it.w.write("film.bin", text(1, 9_000_000));
    it.book.look_ahead();
    assert_eq!(it.packs(), 1);
    it.w.write("film.bin", "short\n");
    it.book.look_ahead();
    it.ages();
    assert!(it.shelf.sweeps(&|| true).unwrap() > 4_000_000);
    assert_eq!(it.packs(), 0);
}

/// The first files of a folder without git lie in one pack. Most of them are needed as long as they lie in the folder, and the one that
/// somebody took out of it is not.
#[test]
fn of_a_pack_only_what_is_needed_stays() {
    let it = Kept::of(World::plain());
    (0..30).for_each(|n| it.w.write(&format!("{n}.txt"), text(n, 2_000)));
    it.w.write("secret.txt", text(99, 200_000));
    it.book.look_ahead();
    assert_eq!(it.packs(), 1);
    fs::write(it.w.room.path().join("first"), text(99, 200_000)).unwrap();
    let id = it.git(&["hash-object", "--no-filters", &it.w.room.path().join("first").display().to_string()]);
    let there = || it.git_of(&["cat-file", "--batch-check"], &id);
    fs::remove_file(it.w.root.join("secret.txt")).unwrap();
    it.book.look_ahead();
    assert!(there().contains("blob"), "{}", there());
    it.ages();
    // Each start of Nova looks at all files anew, and git makes the whole pack young for the first that it finds in it.
    found_again(&it);
    let was = it.size();
    let went = it.shelf.sweeps(&|| true).unwrap();
    assert!(there().contains("missing"), "{}", there());
    assert!(went > 100_000 && went == was - it.size(), "{went} of {was}, and {} are there", it.size());
    assert_eq!(it.packs(), 1);
    // All others are there, and nothing is written again for them.
    let run = it.turn("7.txt", "of the agent\n");
    let look = it.book.look(it.w.thing, Span::Job(run), "").unwrap();
    it.book.put_back(it.w.thing, Span::Job(run), &all(&look.files[0])).unwrap();
    assert_eq!(fs::read_to_string(it.w.root.join("7.txt")).unwrap(), text(7, 2_000));
    it.ages();
    let was = it.packs();
    it.shelf.sweeps(&|| true).unwrap();
    assert_eq!(it.packs(), was, "all that is in it is needed");
}

/// This morning, and it is noon.
fn found_again(it: &Kept) {
    for pack in it.files().iter().filter(|it| it.extension().is_some_and(|it| it == "pack")) {
        let hours = SystemTime::now() - Duration::from_secs(3 * 3_600);
        fs::File::options().write(true).open(pack).unwrap().set_modified(hours).unwrap();
    }
}

/// Nova was started anew, and somebody begins to work in the folder right after the clearing knew what is needed. A file is back
/// that lay there long ago: git finds it and writes nothing.
#[test]
fn what_a_turn_finds_again_while_it_goes_on_stays() {
    let mut begun = 0;
    for asked in 1..=3 {
        let it = Kept::of(World::plain());
        (0..30).for_each(|n| it.w.write(&format!("{n}.txt"), text(n, 2_000)));
        it.book.look_ahead();
        assert_eq!(it.packs(), 1);
        let (run, file) = (RunId::new(), it.w.root.join("7.txt"));
        fs::remove_file(&file).unwrap();
        it.book.look_ahead();
        it.ages();
        let (next, left) = (shelf(&it.w.room.path().join("other"), None), std::cell::Cell::new(asked));
        let rests = || {
            left.set(left.get() - 1);
            if left.get() == 0 {
                it.w.write("7.txt", text(7, 2_000));
                next.book(&it.w.root).unwrap().begins(it.w.thing, run).unwrap();
            }
            true
        };
        next.sweeps(&rests).unwrap();
        if left.get() > 0 {
            continue;
        }
        begun += 1;
        let book = next.book(&it.w.root).unwrap();
        it.w.write("7.txt", "of the agent\n");
        book.step(run, None, Some(&file), "so").unwrap();
        book.ends(run).unwrap();
        let look = book.look(it.w.thing, Span::Job(run), "").unwrap();
        book.put_back(it.w.thing, Span::Job(run), &all(&look.files[0])).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), text(7, 2_000), "the turn began when it asked {asked} times");
    }
    assert!(begun > 1, "{begun}");
}

/// As `what_a_turn_finds_again_while_it_goes_on_stays`, with one so large that git writes it straight into a pack. On that way git
/// does not make young what it finds there.
#[test]
fn a_large_file_that_a_turn_finds_again_while_it_goes_on_stays() {
    for asked in 1..=6 {
        let it = Kept::of(World::plain());
        (0..30).for_each(|n| it.w.write(&format!("{n}.txt"), text(n, 2_000)));
        it.w.write("film.txt", text(77, 9 << 20));
        // They lie there for a while: of what is just written git is not sure, and adds it once more.
        for file in fs::read_dir(&it.w.root).unwrap() {
            let hour = SystemTime::now() - Duration::from_secs(3_600);
            fs::File::options().write(true).open(file.unwrap().path()).unwrap().set_modified(hour).unwrap();
        }
        it.book.look_ahead();
        let (run, file) = (RunId::new(), it.w.root.join("film.txt"));
        fs::remove_file(&file).unwrap();
        it.book.look_ahead();
        it.ages();
        // Nova knows the folder since its start, so a turn has to look only at what is another.
        let (next, left) = (shelf(&it.w.room.path().join("other"), None), std::cell::Cell::new(asked));
        next.book(&it.w.root).unwrap().look_ahead();
        ages(&it.own());
        let rests = || {
            left.set(left.get() - 1);
            if left.get() == 0 {
                it.w.write("film.txt", text(77, 9 << 20));
                next.book(&it.w.root).unwrap().begins(it.w.thing, run).unwrap();
            }
            true
        };
        next.sweeps(&rests).unwrap();
        fs::write(it.w.room.path().join("first"), text(77, 9 << 20)).unwrap();
        let id = it.git(&["hash-object", "--no-filters", &it.w.room.path().join("first").display().to_string()]);
        let there = it.git_of(&["cat-file", "--batch-check"], &id);
        // It does not ask so often, so no turn began, and then nobody needs it.
        let began = left.get() <= 0;
        assert_eq!(there.contains("blob"), began, "a turn began when it asked {asked} times: {began}, {there}");
    }
}

/// The computer went off while git wrote a pack, and that can be half of a large folder.
#[test]
fn half_a_pack_that_a_git_left_behind_goes_too() {
    let it = Kept::new();
    it.w.write("mine.txt", "of the person\n");
    it.book.look_ahead();
    let half = it.own().join("objects/pack/tmp_pack_Ab12Cd");
    fs::create_dir_all(half.parent().unwrap()).unwrap();
    fs::write(&half, text(1, 100_000)).unwrap();
    it.shelf.sweeps(&|| true).unwrap();
    assert!(half.exists(), "a git may just be writing it");
    it.ages();
    assert!(it.shelf.sweeps(&|| true).unwrap() > 90_000);
    assert!(!half.exists());
}

/// Outside of a repository git reads the list of a pack as one with short names, and says no word when they are long. The first
/// clearing is there before Nova has such a repository of its own.
#[test]
fn a_large_file_that_a_turn_names_stays_also_where_git_has_long_names() {
    let it = Kept::with_long_names();
    it.w.write("film.bin", text(1, 9_000_000));
    let run = it.turn("film.bin", "short\n");
    assert_eq!(it.packs(), 1);
    it.ages();
    it.shelf.sweeps(&|| true).unwrap();
    assert_eq!(it.packs(), 1, "a step back needs it");
    let look = it.book.look(it.w.thing, Span::Job(run), "").unwrap();
    it.book.put_back(it.w.thing, Span::Job(run), &all(&look.files[0])).unwrap();
    assert_eq!(fs::read_to_string(it.w.root.join("film.bin")).unwrap(), text(1, 9_000_000));
}

/// Which copies there are nobody knows then, and none is not the answer.
#[cfg(unix)]
#[test]
fn where_the_list_of_all_projects_cannot_be_read_nothing_goes() {
    use std::os::unix::fs::PermissionsExt as _;
    let it = Kept::new();
    (0..110).for_each(|n| _ = it.turn("a.txt", text(n, 2_000)));
    it.ages();
    let (home, was) = (it.w.room.path().join("other/nova"), it.size());
    let may = |how: u32| fs::set_permissions(&home, fs::Permissions::from_mode(how)).unwrap();
    let first = std::cell::Cell::new(true);
    let rests = || {
        // It could be read when the clearing began.
        if first.replace(false) {
            may(0o311);
        }
        true
    };
    let went = it.shelf.sweeps(&rests).unwrap();
    may(0o755);
    assert_eq!((went, it.size()), (0, was));
}

/// Nova ran for weeks and knows the project as it is, so git writes nothing anew for a copy. That is made right after the clearing
/// began, and then the project goes on.
#[test]
fn what_a_copy_needs_that_is_made_while_it_goes_on_stays() {
    let it = Kept::new();
    it.w.write("mine.txt", "of the person\n");
    it.book.look_ahead();
    it.ages();
    let (at, first) = (it.w.room.path().join("copies/one"), std::cell::Cell::new(true));
    let rests = || {
        if first.replace(false) {
            it.shelf.copy(&it.w.root, &at).unwrap();
            it.w.write("mine.txt", "of the person, later\n");
            it.book.look_ahead();
        }
        true
    };
    it.shelf.sweeps(&rests).unwrap();
    assert!(!first.get());
    fs::write(at.join("mine.txt"), "of the person\nand of the helper\n").unwrap();
    assert_eq!(it.shelf.changed(&at).unwrap().0, 1);
    assert!(it.shelf.take(&at, ThingId::new(), "Helper").is_ok());
}

#[test]
fn what_is_new_stays_and_so_does_all_when_the_project_is_not_there() {
    let it = Kept::new();
    for n in 0..110 {
        it.turn("a.txt", text(n, 2_000));
    }
    let was = it.size();
    assert_eq!(it.shelf.sweeps(&|| true).unwrap(), 0, "it was written a moment ago");
    it.ages();
    // On a disk that is not plugged in, say: then nobody knows what the trees have in them.
    let away = it.w.room.path().join("away");
    fs::rename(&it.w.root, &away).unwrap();
    assert_eq!((it.shelf.sweeps(&|| true).unwrap(), it.size()), (0, was));
    fs::rename(&away, &it.w.root).unwrap();
    assert!(it.shelf.sweeps(&|| true).unwrap() > 0);
}

/// Nobody has opened it since Nova started. That is where most of it lies.
#[test]
fn a_project_that_nobody_opened_since_the_start_is_cleared_too() {
    for w in [World::new(), World::plain()] {
        let it = Kept::of(w);
        for n in 0..120 {
            it.turn("a.txt", text(n, 20_000));
        }
        it.ages();
        let (was, named) = (it.size(), it.named());
        let next = shelf(&it.w.room.path().join("other"), None);
        assert!(next.sweeps(&|| true).unwrap() > was / 20);
        assert_eq!(it.named(), named);
    }
}

/// Half of a book says nothing of what the other half named.
/// Nova ended in the middle of a day, and is not started anew for weeks. The first thing after that is the clearing.
#[test]
fn every_turn_of_a_project_that_nobody_opened_again_can_still_be_read() {
    let k = Kept::new();
    let runs: Vec<_> = (0..12).map(|n| k.turn(["a.txt", "b.txt"][n % 2], text(n as u64, 3_000))).collect();
    let reads = |shelf: &Shelf| {
        let book = shelf.book(&k.w.root).unwrap();
        let all = runs.iter().map(|run| {
            let look = book.look(k.w.thing, Span::Job(*run), "").unwrap();
            let lines = book.lines(&look.id, 0, 0, 20_000).unwrap();
            lines.into_iter().map(|it| it.text).collect::<Vec<_>>()
        });
        all.collect::<Vec<_>>()
    };
    let was = reads(&shelf(&k.w.room.path().join("other"), None));
    assert!(was.iter().all(|it| it.len() > 100));
    ages(&k.own());
    let next = shelf(&k.w.room.path().join("other"), None);
    next.sweeps(&|| true).unwrap();
    assert_eq!(reads(&next), was);
}

/// Which files are the memory of a project may change with each version of Nova. Whatever lies there and names a state keeps it.
#[test]
fn what_any_file_of_the_project_names_stays() {
    let k = Kept::new();
    let first = text(1, 400);
    k.turn("a.txt", &first);
    fs::write(k.w.room.path().join("first"), &first).unwrap();
    let id = k.git(&["hash-object", "--no-filters", &k.w.room.path().join("first").display().to_string()]);
    let id = id.trim();
    (2..=102).for_each(|n| _ = k.turn("a.txt", text(n, 400)));
    let there = || k.files().iter().any(|it| it.ends_with(format!("{}/{}", &id[..2], &id[2..])));
    assert!(there());
    let lines = k.own().join("more.jsonl");
    fs::write(&lines, format!("{{\"note\":{{\"step\":{{\"was\":\"{id}\"}}}}}}\n{{\"note\":{{\"st")).unwrap();
    k.ages();
    assert!(k.shelf.sweeps(&|| true).unwrap() > 0);
    assert!(there(), "a line beside the book names it");
    fs::remove_file(lines).unwrap();
    k.ages();
    k.shelf.sweeps(&|| true).unwrap();
    assert!(!there());
}

#[test]
fn where_something_is_damaged_or_cannot_be_read_all_of_it_stays() {
    let it = Kept::new();
    let at = it.w.room.path().join("copies/one");
    it.shelf.copy(&it.w.root, &at).unwrap();
    for n in 0..110 {
        it.turn("a.txt", text(n, 2_000));
    }
    it.ages();
    let (own, was) = (it.own(), it.size());
    let homes = fs::read_dir(it.w.room.path().join("other/nova")).unwrap().map(|it| it.unwrap().path());
    let copy = homes.into_iter().find(|it| it.is_dir() && *it != own).unwrap();
    // As the next engine finds it, which has no book open.
    let clears = || shelf(&it.w.room.path().join("other"), None).sweeps(&|| true).unwrap();
    for book in [&own, &copy] {
        let file = book.join("state.json");
        let whole = fs::read(&file).unwrap();
        fs::write(&file, &whole[..whole.len() / 2]).unwrap();
        assert_eq!((clears(), it.size()), (0, was), "half of {}", file.display());
        fs::write(&file, &whole).unwrap();
        fs::write(book.join("state.broken.json"), "{").unwrap();
        assert_eq!((clears(), it.size()), (0, was), "one was put aside in {}", book.display());
        fs::remove_file(book.join("state.broken.json")).unwrap();
        // No file at all, but something with its name.
        fs::rename(&file, book.join("away")).unwrap();
        fs::create_dir(&file).unwrap();
        assert_eq!((clears(), it.size()), (0, was), "{} cannot be read", file.display());
        fs::remove_dir(&file).unwrap();
        fs::rename(book.join("away"), &file).unwrap();
    }
    // Nova ended while it made this copy. What the half of it needs nobody knows.
    fs::rename(copy.join("state.json"), copy.join("away")).unwrap();
    assert_eq!((clears(), it.size()), (0, was), "half a copy");
    fs::rename(copy.join("away"), copy.join("state.json")).unwrap();
    assert!(clears() > 0);
}

/// Somebody begins to work, or the computer goes off.
#[test]
fn it_stops_at_once_and_what_it_left_half_done_is_done_the_next_time() {
    let it = Kept::new();
    it.w.write("film.bin", text(1, 9_000_000));
    it.book.look_ahead();
    fs::remove_file(it.w.root.join("film.bin")).unwrap();
    for n in 0..110 {
        it.turn("a.txt", text(n, 2_000));
    }
    it.ages();
    let named = it.named();
    assert_eq!(it.shelf.sweeps(&|| false).unwrap(), 0);
    for many in [3_usize, 5, 9] {
        let (left, was) = (std::cell::Cell::new(many), it.files().len());
        let rests = || left.replace(left.get().saturating_sub(1)) > 0;
        it.shelf.sweeps(&rests).unwrap();
        assert!(was - it.files().len() <= many + 2, "{} went", was - it.files().len());
        assert_eq!(it.named(), named);
    }
    // The pack is gone, and its list is still there.
    if let Some(pack) = it.files().into_iter().find(|it| it.extension().is_some_and(|it| it == "pack")) {
        fs::remove_file(pack).unwrap();
    }
    assert!(it.shelf.sweeps(&|| true).unwrap() > 0);
    assert_eq!(it.named(), named);
    let left = it.files().into_iter().filter(|it| it.extension().is_some());
    assert_eq!(left.collect::<Vec<_>>(), Vec::<PathBuf>::new());
    assert!(it.git(&["count-objects", "-v"]).contains("garbage: 0"));
}

/// What a goal says was good is asked for again when a round made it worse, which can be weeks later.
#[test]
fn a_goal_can_go_back_to_what_was_good_weeks_ago() {
    let it = Kept::new();
    let at = it.w.room.path().join("copies/goal");
    it.shelf.copy(&it.w.root, &at).unwrap();
    it.shelf.since(&at, None, &["a.txt".into()]).unwrap();
    fs::write(at.join("a.txt"), text(7, 2_000)).unwrap();
    let (good, _) = it.shelf.since(&at, None, &[]).unwrap();
    for n in 10..20 {
        fs::write(at.join("a.txt"), text(n, 2_000)).unwrap();
        it.shelf.changed(&at).unwrap();
    }
    it.ages();
    assert!(it.shelf.sweeps(&|| true).unwrap() > 0);
    it.shelf.back(&at, &good).unwrap();
    assert_eq!(fs::read_to_string(at.join("a.txt")).unwrap(), text(7, 2_000));
}

/// How large it was after a year and is after the clearing. Twelve turns a day on 250 days in a project that is this crate, each
/// with three changes. `cargo nextest run -p nova-changes --run-ignored all --no-capture -E 'test(a_year)'`, some minutes.
#[test]
#[ignore = "a measurement"]
fn a_year() {
    let days: u64 = std::env::var("NOVA_DAYS").ok().map_or(250, |it| it.parse().unwrap());
    let it = Kept::new();
    let src = fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap().map(|it| it.unwrap().path());
    let mut files: Vec<_> =
        src.map(|it| (it.file_name().unwrap().to_owned(), fs::read_to_string(it).unwrap())).collect();
    files.sort();
    let mut n = 0;
    for day in 0..days {
        for _ in 0..12 {
            let run = RunId::new();
            it.book.begins(it.w.thing, run).unwrap();
            for _ in 0..3 {
                n += 1;
                let many = files.len();
                let (name, text) = &mut files[n * 7 % many];
                let at = text.match_indices('\n').nth(n * 13 % text.lines().count()).unwrap().0;
                text.insert_str(at, &format!("\n    // change {n}"));
                it.w.write(name.to_str().unwrap(), &*text);
                it.book.step(run, None, Some(&it.w.root.join(&*name)), "so").unwrap();
            }
            it.book.ends(run).unwrap();
        }
        // What was new today is as old as that day.
        let then = SystemTime::now() - Duration::from_secs((days - day) * 365 / 250 * 24 * 3_600);
        for file in it.files() {
            if fs::metadata(&file)
                .unwrap()
                .modified()
                .unwrap()
                .elapsed()
                .is_ok_and(|age| age < Duration::from_secs(3_600))
            {
                let mut may = fs::metadata(&file).unwrap().permissions();
                #[expect(clippy::permissions_set_readonly_false, reason = "a file of this test")]
                may.set_readonly(false);
                fs::set_permissions(&file, may).unwrap();
                fs::File::options().write(true).open(&file).unwrap().set_modified(then).unwrap();
            }
        }
    }
    let (was, many, began) = (it.size(), it.files().len(), std::time::Instant::now());
    it.shelf.sweeps(&|| true).unwrap();
    println!(
        "{} turns: {many} files, {} MB. After the clearing {} files, {} MB, in {} ms",
        days * 12,
        was / 1_000_000,
        it.files().len(),
        it.size() / 1_000_000,
        began.elapsed().as_millis()
    );
}

/// Nova was killed after the new pack was there and before the old one was gone. The next clearing ends with one of them, and with all
/// that is needed.
#[test]
fn a_clearing_that_was_killed_between_two_packs_loses_nothing() {
    let it = Kept::of(World::plain());
    (0..30).for_each(|n| it.w.write(&format!("{n}.txt"), text(n, 2_000)));
    it.w.write("secret.txt", text(99, 200_000));
    it.book.look_ahead();
    fs::remove_file(it.w.root.join("secret.txt")).unwrap();
    it.book.look_ahead();
    it.ages();
    let old: Vec<_> = it.files().into_iter().filter(|it| it.parent().unwrap().ends_with("pack")).collect();
    let bytes: Vec<_> = old.iter().map(|it| fs::read(it).unwrap()).collect();
    it.shelf.sweeps(&|| true).unwrap();
    assert!(old.iter().all(|it| !it.exists()));
    old.iter().zip(&bytes).for_each(|(it, bytes)| fs::write(it, bytes).unwrap());
    assert_eq!(it.packs(), 2);
    it.ages();
    it.shelf.sweeps(&|| true).unwrap();
    assert!(old.iter().all(|it| !it.exists()));
    assert_eq!(it.packs(), 1);
    let run = it.turn("7.txt", "of the agent\n");
    for n in 0..30 {
        let id = it.git(&["hash-object", "--no-filters", &format!("{}.txt", if n == 7 { 8 } else { n })]);
        assert!(it.git_of(&["cat-file", "--batch-check"], &id).contains("blob"), "{n}");
    }
    let look = it.book.look(it.w.thing, Span::Job(run), "").unwrap();
    it.book.put_back(it.w.thing, Span::Job(run), &all(&look.files[0])).unwrap();
    assert_eq!(fs::read_to_string(it.w.root.join("7.txt")).unwrap(), text(7, 2_000));
}

/// Nobody asks git where no folder above has one of its names. Wherever git would find a repository, Nova has to ask.
#[test]
fn every_kind_of_repository_is_still_found() {
    let w = World::new();
    let at = |name: &str| w.room.path().join(name);
    // For a folder in no repository Nova makes a git folder of its own.
    let none = |home: &Path| {
        let all = fs::read_dir(home.join("nova")).into_iter().flatten().flatten();
        all.filter(|it| it.path().join("git/HEAD").exists()).count()
    };
    let is = |folder: &Path| {
        let ask = ["rev-parse", "--absolute-git-dir"];
        let git = Command::new(nova_changes::find("git").unwrap()).args(ask).current_dir(folder).output().unwrap();
        let home = at(&RunId::new().to_string());
        let why = shelf(&home, None).book(folder).err();
        (git.status.success(), why.is_none() && none(&home) == 0, why)
    };
    w.write("below/deep/a.txt", "a");
    w.git(&["worktree", "add", "-q", "-b", "second", &at("second").to_string_lossy()]);
    w.git(&["clone", "-q", "--bare", ".", &at("bare.git").to_string_lossy()]);
    w.git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "--quiet",
        "add",
        &at("bare.git").to_string_lossy(),
        "sub",
    ]);
    for folder in [w.root.clone(), w.root.join("below/deep"), at("second"), w.root.join("sub")] {
        let (git, nova, why) = is(&folder);
        assert!(git && nova, "{}: {git} {nova} {why:?}", folder.display());
    }
    #[cfg(unix)]
    {
        let link = at("link");
        std::os::unix::fs::symlink(w.root.join("below/deep"), &link).unwrap();
        let (git, nova, why) = is(&link);
        assert!(git && nova, "behind a link: {git} {nova} {why:?}");
        // Its `.git` is a link, too.
        let linked = at("linked");
        fs::create_dir(&linked).unwrap();
        std::os::unix::fs::symlink(w.root.join(".git"), linked.join(".git")).unwrap();
        let (git, nova, why) = is(&linked);
        assert!(git && nova, "with a link for its `.git`: {git} {nova} {why:?}");
    }
    // One that is made while Nova runs.
    let later = at("later");
    fs::create_dir(&later).unwrap();
    fs::write(later.join("a.txt"), "a").unwrap();
    let nova = shelf(&at("one"), None);
    nova.book(&later).unwrap().look_ahead();
    assert_eq!(none(&at("one")), 1);
    w.git(&["init", "-q", &later.to_string_lossy()]);
    w.git(&["-C", &later.to_string_lossy(), "add", "a.txt"]);
    let look = nova.book(&later).unwrap().look(w.thing, Span::Folder, "").unwrap();
    assert_eq!(look.files.len(), 1, "{look:?}");
}
