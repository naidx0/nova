//! How often git is started for one turn. On Windows each start costs a person up to a tenth of a second.
#![allow(clippy::unwrap_used)]

#[path = "../examples/starts.rs"]
#[allow(dead_code)]
mod starts;
mod world;

use nova_changes::{Shelf, Tools, find};
use nova_model::{RunId, ThingId, changes::*};
use std::{fs, path::Path, sync::Mutex};
use world::*;

/// What git writes of itself it writes for the whole test program.
static ALONE: Mutex<()> = Mutex::new(());

/// How many times git starts in this.
fn count(calls: &Path, f: &mut dyn FnMut()) -> usize {
    let all = || fs::read_dir(calls).unwrap().count();
    let before = all();
    // Git itself writes a file for each of its processes.
    // Safety: `ALONE` keeps other tests out of the settings of this program.
    unsafe { std::env::set_var("GIT_TRACE2_EVENT", calls) };
    f();
    unsafe { std::env::remove_var("GIT_TRACE2_EVENT") };
    all() - before
}

#[test]
fn a_turn_in_which_nothing_changed_asks_git_once_before_and_once_after() {
    let _alone = ALONE.lock().unwrap_or_else(|it| it.into_inner());
    let (w, plain) = (World::new(), World::plain());
    let calls = tempfile::tempdir().unwrap();
    let count = |f: &mut dyn FnMut()| count(calls.path(), f);
    for root in [&w.root, &plain.root] {
        let shelf = Shelf::new(w.room.path().join("another"), || Some(Tools { git: find("git").unwrap(), gh: None }));
        let mut book = None;
        let opened = count(&mut || book = Some(shelf.book(root).unwrap()));
        let book = book.unwrap();
        let thing = ThingId::new();
        let turn = || {
            let run = RunId::new();
            [count(&mut || book.begins(thing, run).unwrap()), count(&mut || drop(book.ends(run).unwrap()))]
        };
        let (first, second) = (turn(), turn());
        assert_eq!((second, count(&mut || drop(shelf.book(root).unwrap()))), ([1, 1], 0), "{root:?}");
        // A folder that is no repository gets one of Nova's own, once.
        assert!(opened <= 2 && first == [2, 1], "to open it {opened}, the first turn {first:?}");
        // What is there already when a turn begins is still seen, also after a turn without any change.
        fs::write(root.join("mine.txt"), "half a thought\n").unwrap();
        let run = RunId::new();
        book.begins(thing, run).unwrap();
        fs::write(root.join("made.txt"), "by the agent\n").unwrap();
        book.step(run, None, Some(&root.join("made.txt")), "").unwrap();
        book.ends(run).unwrap();
        let look = book.look(thing, Span::Last, "").unwrap();
        assert_eq!(look.files.iter().map(|f| &*f.path).collect::<Vec<_>>(), ["made.txt"]);
    }
}

/// One git for each 64 new files was 80 of them for a `node_modules` of 5,000 that git does not ignore, in every turn.
#[test]
fn a_turn_asks_git_no_more_often_when_there_are_more_files() {
    let _alone = ALONE.lock().unwrap_or_else(|it| it.into_inner());
    let calls = tempfile::tempdir().unwrap();
    let count = |f: &mut dyn FnMut()| count(calls.path(), f);
    let turn = |w: &World| {
        let run = RunId::new();
        [count(&mut || w.book.begins(w.thing, run).unwrap()), count(&mut || drop(w.book.ends(run).unwrap()))]
    };
    let fill = |w: &World, folder: &str, many: usize| (0..many).for_each(|n| w.write(&format!("{folder}/{n}"), "x\n"));
    for w in [World::new(), World::plain()] {
        turn(&w);
        fill(&w, "node_modules/left", 200);
        assert_eq!(turn(&w), [1, 1], "what a tool left behind is asked about");
    }
    let first = [1, 64, 65, 400].map(|many| {
        let w = World::new();
        turn(&w);
        fill(&w, "new", many);
        turn(&w)
    });
    assert_eq!(first, [first[0]; 4], "for 1, 64, 65 and 400 new files");
}

/// Each picture was one git, or two when it had been there before.
#[test]
fn a_look_asks_git_no_more_often_when_there_are_more_pictures() {
    let _alone = ALONE.lock().unwrap_or_else(|it| it.into_inner());
    let calls = tempfile::tempdir().unwrap();
    let picture = |size: usize| [&b"\x89PNG\0\0"[..], &vec![7; size]].concat();
    let look = |many: usize| {
        let w = World::new();
        w.write("changed.png", picture(10));
        w.write("gone.png", picture(20));
        w.git(&["add", "-A"]);
        w.git(&["commit", "-qm", "Second"]);
        w.write("changed.png", picture(30));
        fs::remove_file(w.root.join("gone.png")).unwrap();
        // Two of them are the same, byte for byte.
        w.write("again.png", picture(100));
        (0..many).for_each(|n| w.write(&format!("new/{n}.png"), picture(100 + n)));
        let mut look = None;
        let asked = count(calls.path(), &mut || look = Some(w.look(Span::Folder)));
        let size = |path: &str| look.as_ref().unwrap().files.iter().find(|it| it.path == path).unwrap().size;
        for (path, is) in [("changed.png", (16, 36)), ("gone.png", (26, 0)), ("again.png", (0, 106))] {
            assert_eq!(size(path), Some(is), "{path}");
        }
        (0..many).for_each(|n| assert_eq!(size(&format!("new/{n}.png")), Some((0, 106 + n as u64)), "{n}"));
        asked
    };
    assert_eq!(look(2), look(40), "for 2 and for 40 new pictures");
}

/// An agent that wrote 20 files had started git 46 times, and one look at what goes out 19 times. On Windows each start is about 50 ms,
/// and a scanner for viruses looks at each.
#[test]
fn a_turn_and_a_look_start_git_a_few_times_wherever_the_project_lies() {
    let _alone = ALONE.lock().unwrap_or_else(|it| it.into_inner());
    let calls = tempfile::tempdir().unwrap();
    let count = |f: &mut dyn FnMut()| count(calls.path(), f);
    let mut all = String::new();
    for which in starts::PLACES {
        let room = tempfile::tempdir().unwrap();
        let root = starts::place(room.path(), which);
        let shelf = Shelf::new(room.path().join("nova"), || Some(Tools { git: find("git").unwrap(), gh: None }));
        let book = shelf.book(&root).unwrap();
        book.look_ahead();
        let thing = ThingId::new();
        let turn = |says: bool, files: std::ops::Range<usize>, text: &str| {
            let run = RunId::new();
            count(&mut || {
                book.begins(thing, run).unwrap();
                for n in files.clone() {
                    let path = format!("src/{}/{n}.txt", n % 20);
                    starts::write(&root, &path, text);
                    if says {
                        book.step(run, None, Some(&root.join(path)), "").unwrap();
                    }
                }
                book.ends(run).unwrap();
            })
        };
        let look = |span: Span| count(&mut || drop(book.look(thing, span, "").unwrap()));
        turn(true, 1..2, "first");
        let mut is = |what: &str, most: usize, starts: usize| {
            if starts > most {
                all += &format!("{which}, {what}: {starts} and not {most}\n");
            }
        };
        is("nothing changes", 2, turn(true, 0..0, ""));
        is("1 file", 5, turn(true, 40..41, "one"));
        is("1 new file", 5, turn(true, 900..901, "new"));
        is("20 files", 5, turn(true, 60..80, "twenty"));
        is("20 files of a command", 5, turn(false, 100..120, "command"));
        is("the first look", 7, look(Span::Folder));
        is("another look", 2, look(Span::Folder));
        starts::write(&root, "src/2/2.txt", "once more");
        is("a look after a change", 6, look(Span::Folder));
        is("a look at the last turn", 6, look(Span::Last));
    }
    assert!(all.is_empty(), "\n{all}");
}

/// Each of its commits was asked about by itself, and all of it once more with each look.
#[test]
fn a_turn_that_went_to_another_branch_starts_git_no_more_often_with_more_commits() {
    let _alone = ALONE.lock().unwrap_or_else(|it| it.into_inner());
    let calls = tempfile::tempdir().unwrap();
    let looks = |commits: usize| {
        let w = World::new();
        w.git(&["checkout", "-q", "-b", "other"]);
        w.write("theirs.txt", "theirs\n");
        w.git(&["add", "-A"]);
        w.git(&["commit", "-qm", "Theirs"]);
        w.git(&["checkout", "-q", "main"]);
        let run = RunId::new();
        w.book.begins(w.thing, run).unwrap();
        for n in 0..commits {
            w.write(&format!("mine/{n}.txt"), "mine\n");
            w.git(&["add", "-A"]);
            w.git(&["commit", "-qm", "Mine"]);
        }
        w.git(&["checkout", "-q", "other"]);
        w.book.ends(run).unwrap();
        let mut look = || {
            count(calls.path(), &mut || {
                let look = w.look(Span::Last);
                assert_eq!((look.count, look.came), (commits as u32, 1));
            })
        };
        [look(), look()]
    };
    let few = looks(2);
    assert_eq!(looks(12), few, "for 2 and for 12 commits");
    assert!(few[1] <= 2, "another look: {few:?}");
}
