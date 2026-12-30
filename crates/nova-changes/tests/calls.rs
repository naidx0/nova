//! How often git is started for one turn. On Windows each start costs a person up to a tenth of a second.
#![allow(clippy::unwrap_used)]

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
