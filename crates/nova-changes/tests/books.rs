//! What Nova writes down about the changes of a folder, counted in bytes, and that all of it is there after a start.
#![allow(clippy::unwrap_used)]

use crate::world;

use nova_model::{RunId, changes::*};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use world::*;

/// Where it writes about the only folder that it has.
fn own(w: &World) -> PathBuf {
    let books = fs::read_dir(w.room.path().join("nova")).unwrap().flatten().map(|it| it.path());
    books.into_iter().find(|it| it.join("state.json").is_file()).unwrap()
}

fn files(own: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let all = fs::read_dir(own).unwrap().flatten().map(|it| it.path()).filter(|it| it.is_file());
    // Git's index is there as well.
    all.filter(|it| !it.file_name().unwrap().to_string_lossy().starts_with("index"))
        .map(|it| (it.clone(), fs::read(it).unwrap()))
        .collect()
}

/// Bytes that were written since: what was added to a file, or all of one that is another.
fn written(before: &BTreeMap<PathBuf, Vec<u8>>, now: &BTreeMap<PathBuf, Vec<u8>>) -> usize {
    let more = |(at, bytes): (&PathBuf, &Vec<u8>)| match before.get(at) {
        Some(was) if bytes == was => 0,
        Some(was) if bytes.starts_with(was) => bytes.len() - was.len(),
        _ => bytes.len(),
    };
    now.iter().map(more).sum()
}

/// As Git for Windows sets it, and with many new files that are in no commit yet. They have line ends of both kinds, so git
/// alone cannot say how they lay there.
fn windows(many: usize) -> World {
    let w = World::with(&[("core.autocrlf", "true"), ("core.safecrlf", "false")]);
    (0..many).for_each(|n| w.write(&format!("src/parts/of/it/part{n}.ts"), format!("let a = {n}\r\nlet b = 1\n")));
    w
}

fn step(w: &World, run: RunId, n: usize) {
    let path = format!("src/edit{}.ts", n % 3);
    w.write(&path, format!("let b = {n}\r\n"));
    w.book.step(run, None, Some(&w.root.join(&path)), &format!("Why number {n}")).unwrap();
}

/// 100 turns of 40 steps wrote 2 GB, and one step 8 MB where line ends are kept.
#[test]
fn a_step_of_an_agent_writes_itself_and_not_all_that_is_remembered() {
    let w = windows(300);
    for n in 0..10 {
        let run = RunId::new();
        w.book.begins(w.thing, run).unwrap();
        step(&w, run, n);
        w.book.ends(run).unwrap();
    }
    let run = RunId::new();
    w.book.begins(w.thing, run).unwrap();
    let mut before = files(&own(&w));
    for n in 10..15 {
        step(&w, run, n);
        let now = files(&own(&w));
        let bytes = written(&before, &now);
        assert!((1..2_000).contains(&bytes), "step {n} wrote {bytes} bytes");
        before = now;
    }
}

/// 1,000 new files with line ends as on Windows took 170 KB at each begin and at each end, for ever.
#[test]
fn names_of_files_that_nobody_touched_are_not_written_down_for_each_turn_again() {
    let w = windows(300);
    let turn = |n: usize| {
        let before = files(&own(&w));
        let run = RunId::new();
        w.book.begins(w.thing, run).unwrap();
        step(&w, run, n);
        w.book.ends(run).unwrap();
        written(&before, &files(&own(&w)))
    };
    w.job(w.thing, &[("a.txt", "1\n", "First")]);
    for n in 0..6 {
        let bytes = turn(n);
        assert!((1..4_000).contains(&bytes), "turn {n} wrote {bytes} bytes");
    }
}

/// The engine ends in the middle of a turn, also in the middle of a line. More of it: `src/noted.rs`.
#[test]
fn steps_are_there_after_a_start_and_none_of_them_twice() {
    let whys = |w: &World, book: &nova_changes::Book| {
        let look = book.look(w.thing, Span::Last, "").unwrap();
        let mut all: Vec<_> = look.files.iter().flat_map(|it| &it.whys).map(|it| it.words.clone()).collect();
        all.sort();
        all
    };
    let again = |w: &World| shelf(w.room.path(), None).book(&w.root).unwrap();
    let w = windows(3);
    let run = RunId::new();
    w.book.begins(w.thing, run).unwrap();
    (0..4).for_each(|n| step(&w, run, n));
    let all = whys(&w, &w.book);
    assert_eq!(all.len(), 4);
    assert_eq!(whys(&w, &again(&w)), all);
    let at = own(&w).join("steps.jsonl");
    let lines = fs::read(&at).unwrap();
    fs::write(&at, &lines[..lines.len() - 9]).unwrap();
    // What was cut off is lost, and what comes after it is not.
    let book = again(&w);
    assert_eq!(whys(&w, &book), all[..3]);
    w.write("src/edit1.ts", "let b = 5\r\n");
    book.step(run, None, Some(&w.root.join("src/edit1.ts")), "Why number 5").unwrap();
    let five = ["Why number 0", "Why number 1", "Why number 2", "Why number 5"];
    assert_eq!(whys(&w, &again(&w)), five);
}

/// What an agent did to a file is dropped after a start, and many turns later.
#[test]
fn a_file_is_put_back_byte_for_byte_from_what_was_written_down() {
    let w = windows(40);
    let lay = |n: usize| format!("src/parts/of/it/part{n}.ts");
    let mut runs = vec![];
    for n in 0..6 {
        let was = w.read(&lay(n));
        let run = w.job(w.thing, &[(&lay(n), "by the agent\r\nand more\r\n", "So")]);
        runs.push((run, n, was));
        // Somebody writes between the turns, too.
        w.write(&lay(20), format!("by hand {n}\r\n"));
    }
    let drops = |w: &World, (run, n, was): &(RunId, usize, Vec<u8>)| {
        let book = shelf(w.room.path(), None).book(&w.root).unwrap();
        let look = book.look(w.thing, Span::Job(*run), "").unwrap();
        let file = look.files.iter().find(|it| it.path == lay(*n)).unwrap();
        book.put_back(w.thing, Span::Job(*run), &all(file)).unwrap();
        assert_eq!(String::from_utf8(w.read(&lay(*n))), String::from_utf8(was.clone()), "turn {n}");
    };
    drops(&w, &runs[4]);
    drops(&w, &runs[0]);
    drops(&w, &runs[3]);
    drops(&w, &runs[1]);
}
