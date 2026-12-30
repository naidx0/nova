//! What stays in memory of what was looked at, counted in bytes. Each test has the process for itself with nextest, and
//! takes its turn with cargo.
#![allow(clippy::unwrap_used)]

mod world;

use nova_changes::{Book, Shelf, Tools, find};
use nova_model::{NoCode, ThingId, changes::*};
use peak_alloc::PeakAlloc;
use std::{fs, path::Path, sync::Arc, time::Duration};
use world::*;

#[global_allocator]
static HELD: PeakAlloc = PeakAlloc;

const MEGA: usize = 1 << 20;

fn lines(of: usize) -> String {
    (0..20_000).map(|n| format!("package {} is at version {n}\n", n * of)).collect()
}

fn shelf(room: &Path) -> Shelf {
    alone();
    Shelf::new(room.join("nova"), || Some(Tools { git: find("git").unwrap(), gh: None }))
}

/// A project with a file that some program wrote anew: 20,000 lines went and as many came.
fn project(shelf: &Shelf, room: &Path, name: &str) -> Arc<Book> {
    let root = room.join(name);
    fs::create_dir(&root).unwrap();
    let git = |args: &[&str]| _ = run(&root, args);
    fs::write(root.join("yarn.lock"), lines(3)).unwrap();
    git(&["init", "-q", "-b", "main"]);
    git(&["config", "user.name", "Kim"]);
    git(&["config", "user.email", "kim@example.com"]);
    git(&["add", "-A"]);
    git(&["commit", "-qm", "First"]);
    fs::write(root.join("yarn.lock"), lines(7)).unwrap();
    shelf.book(&root).unwrap()
}

#[test]
fn what_was_looked_at_in_many_projects_does_not_stay_in_memory_and_is_there_when_somebody_reads_on() {
    let room = tempfile::tempdir().unwrap();
    let shelf = shelf(room.path());
    let books: Vec<_> = (0..8).map(|n| project(&shelf, room.path(), &format!("project{n}"))).collect();
    let thing = ThingId::new();
    let before = HELD.current_usage();
    let one = books[0].look(thing, Span::Folder, "").unwrap();
    let large = HELD.current_usage() - before;
    assert!(large > MEGA, "one of them is large, or this shows nothing: {large}");
    let read = |look: &Look| shelf.with(&look.id).unwrap().lines(&look.id, 0, 19_990, 20).unwrap();
    let words = read(&one);
    assert_eq!(words.len(), 20);
    let mut all = vec![one];
    all.extend(books[1..].iter().map(|book| book.look(thing, Span::Folder, "").unwrap()));

    let held = HELD.current_usage() - before;
    assert!(held < 8 * MEGA + large, "{} KB of 8 looks, one is {} KB", held >> 10, large >> 10);
    // Whoever still has one open reads on in it, and may commit what they saw.
    for look in &all {
        assert_eq!(read(look), words);
    }
    assert_eq!(shelf.with(&all[1].id).unwrap().files(&all[1].id, 0).unwrap(), all[1].files);
    books[0].commit_all(thing, Span::Folder, "All of it", &all[0].id).unwrap();
}

#[test]
fn whoever_reads_on_after_a_file_changed_again_never_gets_lines_of_another_state() {
    let room = tempfile::tempdir().unwrap();
    let shelf = shelf(room.path());
    let (book, thing) = (project(&shelf, room.path(), "shop"), ThingId::new());
    let old = book.look(thing, Span::Folder, "").unwrap();
    let words = book.lines(&old.id, 0, 19_990, 20).unwrap();
    // While it is in memory it is read on as it was, whatever became of the file.
    fs::write(book.root.join("yarn.lock"), lines(11)).unwrap();
    assert_eq!(book.lines(&old.id, 0, 19_990, 20).unwrap(), words);
    assert!(!shelf.rests(Duration::ZERO));
    let late = |it: Option<nova_model::No>| assert_eq!(it.map(|it| it.code), Some(NoCode::Late));
    late(book.lines(&old.id, 0, 19_990, 20).err());
    late(book.files(&old.id, 0).err());
    late(book.both(&old.id, &[0], &room.path().join("previews")).err());
    late(book.commit_all(thing, Span::Folder, "All of it", &old.id).err());
    // The window asks for the newest one then. That is of one state, with its own lines.
    let new = book.look(thing, Span::Folder, "").unwrap();
    assert!(new.id != old.id && book.lines(&new.id, 0, 19_990, 20).unwrap() != words);
    // The file is again as it was, so the old one is the true one.
    fs::write(book.root.join("yarn.lock"), lines(7)).unwrap();
    assert!(!shelf.rests(Duration::ZERO));
    assert_eq!(book.lines(&old.id, 0, 19_990, 20).unwrap(), words);
}

#[test]
fn two_who_read_the_same_look_both_get_all_of_it_while_it_is_let_go_again_and_again() {
    let room = tempfile::tempdir().unwrap();
    let shelf = shelf(room.path());
    let thing = ThingId::new();
    let others: Vec<_> = (0..5).map(|n| project(&shelf, room.path(), &format!("other{n}"))).collect();
    let look = project(&shelf, room.path(), "shop").look(thing, Span::Folder, "").unwrap();
    let read = |from: u32| shelf.with(&look.id).unwrap().lines(&look.id, 0, from, 2_000).unwrap();
    let whole: Vec<_> = (0..10).map(|n| read(n * 2_000)).collect();
    std::thread::scope(|all| {
        // One is quick. The other, say a phone, asks for the next lines when all else has changed places.
        for pause in [0, 60] {
            let (read, whole) = (&read, &whole);
            all.spawn(move || {
                for (n, lines) in whole.iter().enumerate() {
                    assert!(read(n as u32 * 2_000) == *lines, "lines from {}", n * 2_000);
                    std::thread::sleep(Duration::from_millis(pause));
                }
            });
        }
        // The ten minutes run out, and more than fits is looked at beside them.
        for book in &others {
            book.look(thing, Span::Folder, "").unwrap();
            shelf.rests(Duration::ZERO);
        }
    });
}

/// 5,000 new files with line ends as on Windows, and 50 turns: that was 83 MB for as long as the engine ran.
#[test]
fn what_is_remembered_of_many_turns_holds_the_name_of_a_file_once() {
    let w = World::with(&[("core.autocrlf", "true"), ("core.safecrlf", "false")]);
    (0..2_000).for_each(|n| w.write(&format!("src/parts/of/it/part{n}.ts"), format!("let a = {n}\n")));
    let turn = |n: usize| w.job(w.thing, &[("a.txt", &format!("{n}\n"), "So")]);
    turn(0);
    let before = HELD.current_usage();
    (1..25).for_each(|n| drop(turn(n)));
    let more = HELD.current_usage().saturating_sub(before);
    assert!(more < MEGA, "{} KB for 24 turns", more >> 10);
}
