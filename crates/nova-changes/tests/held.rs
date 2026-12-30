//! What stays in memory of what was looked at, counted in bytes. Each test has the process for itself with nextest, and
//! takes its turn with cargo.
#![allow(clippy::unwrap_used)]

mod world;

use nova_changes::{Book, Shelf, Tools, find};
use nova_model::{ThingId, changes::*};
use peak_alloc::PeakAlloc;
use std::{fs, path::Path, sync::Arc};
use world::*;

#[global_allocator]
static HELD: PeakAlloc = PeakAlloc;

const MEGA: usize = 1 << 20;

/// A project with a file that some program wrote anew: 20,000 lines went and as many came.
fn project(shelf: &Shelf, room: &Path, name: &str) -> Arc<Book> {
    let root = room.join(name);
    fs::create_dir(&root).unwrap();
    let git = |args: &[&str]| _ = run(&root, args);
    let lines =
        |of: usize| (0..20_000).map(|n| format!("package {} is at version {}\n", n * of, n)).collect::<String>();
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
    alone();
    let room = tempfile::tempdir().unwrap();
    let shelf = Shelf::new(room.path().join("nova"), || Some(Tools { git: find("git").unwrap(), gh: None }));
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
