//! A pinned chat is stored with the thread, so it survives a reinstall of the UI and shows on every window.
use sequence_core::Store;

fn tmp(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("seq-pin-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn pinned(s: &Store, id: i64) -> bool {
    s.threads()
        .unwrap()
        .iter()
        .find(|t| t.id == id)
        .unwrap()
        .pinned
}

#[test]
fn pinning_a_thread_is_listed_and_unpinning_clears_it() {
    let dir = tmp("set");
    let path = dir.join("s.db");
    let s = Store::open(&path).unwrap();
    let a = s.create_thread("a", "claude", None).unwrap();
    let b = s.create_thread("b", "claude", None).unwrap();
    assert!(!pinned(&s, a));
    let before = s
        .threads()
        .unwrap()
        .iter()
        .find(|t| t.id == a)
        .unwrap()
        .updated_at;
    assert!(s.set_thread_pinned(a, true).unwrap());
    assert!(pinned(&s, a) && !pinned(&s, b));
    assert_eq!(
        s.threads()
            .unwrap()
            .iter()
            .find(|t| t.id == a)
            .unwrap()
            .updated_at,
        before,
        "pinning never makes a thread look active"
    );
    drop(s);
    let s = Store::open(&path).unwrap();
    assert!(pinned(&s, a), "the pin survives reopening");
    assert!(s.set_thread_pinned(a, false).unwrap());
    assert!(!pinned(&s, a));
    assert!(
        !s.set_thread_pinned(a + 1000, true).unwrap(),
        "no such thread"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pin_and_archive_are_independent() {
    let dir = tmp("both");
    let s = Store::open(dir.join("s.db")).unwrap();
    let a = s.create_thread("a", "claude", None).unwrap();
    s.set_thread_pinned(a, true).unwrap();
    s.set_archived(a, true, sequence_core::store::ArchiveSource::Menu)
        .unwrap();
    s.set_archived(a, false, sequence_core::store::ArchiveSource::Menu)
        .unwrap();
    assert!(pinned(&s, a));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_database_from_before_pins_keeps_its_threads() {
    let dir = tmp("migrate");
    let path = dir.join("s.db");
    {
        let s = Store::open(&path).unwrap();
        let id = s.create_thread("kept", "claude", None).unwrap();
        s.add_message(id, "user", "text", "hello").unwrap();
        s.set_archived(id, true, sequence_core::store::ArchiveSource::Menu)
            .unwrap();
    }
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute_batch("PRAGMA user_version=34;").unwrap();
    crate::common::drop_columns(&c, "threads", &["pinned"]);
    drop(c);
    let s = Store::open(&path).unwrap();
    let t = s.threads().unwrap();
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].title, "kept");
    assert!(t[0].archived && !t[0].pinned);
    assert_eq!(s.messages(t[0].id, 0, 10).unwrap().len(), 1);
    assert!(s.set_thread_pinned(t[0].id, true).unwrap());
    let v: i64 = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, crate::common::current_schema_version());
    let _ = std::fs::remove_dir_all(&dir);
}
