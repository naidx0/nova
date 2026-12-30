//! How often git is started for one turn. On Windows each start costs a person up to a tenth of a second.
#![allow(clippy::unwrap_used)]

mod world;

use nova_changes::{Shelf, Tools, find};
use nova_model::{RunId, ThingId, changes::*};
use std::fs;
use world::*;

#[test]
fn a_turn_in_which_nothing_changed_asks_git_once_before_and_once_after() {
    let (w, plain) = (World::new(), World::plain());
    let calls = tempfile::tempdir().unwrap();
    // Git itself writes a file for each of its processes.
    // Safety: nothing else runs in this test program yet.
    unsafe { std::env::set_var("GIT_TRACE2_EVENT", calls.path()) };
    let count = |f: &mut dyn FnMut()| {
        let all = || fs::read_dir(calls.path()).unwrap().count();
        let before = all();
        f();
        all() - before
    };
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
