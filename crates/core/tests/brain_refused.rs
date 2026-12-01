//! #902: a memory file that cannot be opened this once keeps what was imported from it (PR 980 review).
//! Temp folders and fake files only.
#![cfg(unix)]
use sequence_core::brain::{self, BrainStore};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

fn tree(name: &str) -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::Builder::new()
        .prefix("seq-902-")
        .tempdir()
        .unwrap();
    let root = dir.path().join(name);
    let mem = root.join("projects/-Users-sam-app/memory");
    std::fs::create_dir_all(&mem).unwrap();
    (dir, root, mem)
}

fn run(store: &mut BrainStore, root: &Path) -> brain::ImportReport {
    brain::import(store, &root.join("projects")).unwrap()
}

fn mode(path: &Path, bits: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(bits)).unwrap();
}

/// Permission denied here; the same branch takes "too many open files", an I/O error or a timed-out volume.
#[test]
fn a_note_that_cannot_be_opened_this_once_keeps_its_chunks() {
    let (_d, root, mem) = tree(".claude");
    let note = mem.join("notes.md");
    std::fs::write(&note, "# Tabs\nuse tabs\n").unwrap();
    let mut store = BrainStore::memory().unwrap();
    run(&mut store, &root);
    assert_eq!(store.texts().unwrap(), ["# Tabs\nuse tabs"]);
    mode(&note, 0o000);
    let r = run(&mut store, &root);
    let texts = store.texts().unwrap();
    mode(&note, 0o644);
    assert_eq!(
        (texts, r.chunks_removed),
        (vec!["# Tabs\nuse tabs".to_string()], 0),
        "an open error that is not a refusal dropped a healthy note: {r:?}"
    );
    assert_eq!(
        r.skipped.get("unreadable").copied(),
        Some(1),
        "the skip is still counted: {r:?}"
    );
}

/// The control: a real refusal still drops what was imported (the note became a link to another file).
#[test]
fn a_note_that_became_a_link_still_loses_its_chunks() {
    let (_d, root, mem) = tree(".claude");
    let note = mem.join("notes.md");
    std::fs::write(&note, "# Tabs\nuse tabs\n").unwrap();
    let mut store = BrainStore::memory().unwrap();
    run(&mut store, &root);
    let other = root.join("elsewhere.md");
    std::fs::write(&other, "# Other\nnot yours\n").unwrap();
    std::fs::remove_file(&note).unwrap();
    std::os::unix::fs::symlink(&other, &note).unwrap();
    let r = run(&mut store, &root);
    assert!(
        store.texts().unwrap().is_empty(),
        "a linked note keeps nothing: {r:?}"
    );
}

/// Restores the process's current folder. The other tests in this file name every path in full, so they do not see it.
struct Cwd(PathBuf);
impl Drop for Cwd {
    fn drop(&mut self) {
        std::env::set_current_dir(&self.0).unwrap();
    }
}

/// #902 (PR 980 review, a): `--from projects`, one relative word, purges a now-refused note as a full path does.
/// Through the real current folder, since that is what a relative root is read against.
#[test]
fn a_one_word_relative_root_purges_a_now_refused_note() {
    let (_d, root, mem) = tree(".claude");
    let note = mem.join("notes.md");
    std::fs::write(&note, "# Tabs\nuse tabs\n").unwrap();
    let other = root.join("elsewhere.md");
    std::fs::write(&other, "# Other\nnot yours\n").unwrap();
    let mut store = BrainStore::memory().unwrap();
    let back = Cwd(std::env::current_dir().unwrap());
    std::env::set_current_dir(&root).unwrap();
    brain::import(&mut store, Path::new("projects")).unwrap();
    let first = store.texts().unwrap();
    std::fs::remove_file(&note).unwrap();
    std::os::unix::fs::symlink(&other, &note).unwrap();
    let r = brain::import(&mut store, Path::new("projects")).unwrap();
    drop(back);
    assert_eq!(first, ["# Tabs\nuse tabs"]);
    assert_eq!(
        (store.texts().unwrap(), r.chunks_removed),
        (Vec::<String>::new(), 1),
        "a relative root left a refused note's chunks: {r:?}"
    );
}
