//! Structured notes (memory layer): a note may say what kind it is (fact, decision, preference, todo); where it was
//! written (its thread tag) and when (`updated_at`) are kept already. A turn reads each note as one short line. Notes from
//! before kinds open unchanged and read as free text.
use sequence_core::store::{MemoryTags, NewNote, NoteKind};
use sequence_core::Store;
use std::path::PathBuf;

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "seq-structured-{tag}-{}-{}",
        std::process::id(),
        uniq()
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_note_keeps_its_kind_and_its_line_says_it() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    let tags = s.memory_tags_for_thread(t).unwrap();
    s.remember_note(&NewNote {
        scope: "workspace",
        key: "db",
        body: "we keep sqlite, no server database",
        source_agent: "claude",
        kind: Some(NoteKind::Decision),
        tags: tags.clone(),
    })
    .unwrap();
    let n = &s.recall("sqlite", 5).unwrap()[0];
    assert_eq!(n.kind, Some(NoteKind::Decision));
    assert_eq!(n.thread, Some(t), "the thread it was written in");
    assert!(n.updated_at > 0);
    // Changed contract (UI wave 2 slice 15, memory scope): the note was written in thread t, a chat with no project
    // folder, so it is that chat's note: a turn in that chat (its tags as the reader) gets it, a turn elsewhere does not.
    let (block, c1) = s
        .recall_turn_for("sqlite", 24_000, &tags)
        .unwrap()
        .block(None);
    assert!(
        block.contains("- workspace/db (decision): we keep sqlite, no server database\n"),
        "{block}"
    );
    assert_eq!(s.recall_for_turn("sqlite", 24_000, None).unwrap().0, "");
    // A rewrite that does not say a kind keeps the kind, as a rewrite keeps a pin.
    s.remember(
        "workspace",
        "db",
        "we keep sqlite, no server database",
        "codex",
    )
    .unwrap();
    s.remember_note(&NewNote {
        scope: "workspace",
        key: "db",
        body: "we keep sqlite, no server database",
        source_agent: "codex",
        kind: None,
        tags: MemoryTags::default(),
    })
    .unwrap();
    assert_eq!(
        s.recall("sqlite", 5).unwrap()[0].kind,
        Some(NoteKind::Decision)
    );
    assert_eq!(
        s.recall_for_turn("sqlite", 24_000, Some(&c1)).unwrap().0,
        ""
    );
    // Changing the kind changes the line, so a continuing session reads it again.
    assert!(s
        .set_memory_kind("workspace", "db", None, Some(NoteKind::Fact))
        .unwrap());
    let (again, _) = s.recall_for_turn("sqlite", 24_000, Some(&c1)).unwrap();
    assert!(again.contains("- workspace/db (fact): "), "{again}");
    // Clearing it makes it free text again; an unknown note reports false.
    assert!(s.set_memory_kind("workspace", "db", None, None).unwrap());
    assert_eq!(s.recall("sqlite", 5).unwrap()[0].kind, None);
    assert!(!s
        .set_memory_kind("workspace", "missing", None, Some(NoteKind::Todo))
        .unwrap());
}

#[test]
fn kinds_parse_and_serialize_as_lower_case_words_and_a_free_note_has_no_kind_key() {
    for (k, w) in [
        (NoteKind::Fact, "fact"),
        (NoteKind::Decision, "decision"),
        (NoteKind::Preference, "preference"),
        (NoteKind::Todo, "todo"),
    ] {
        assert_eq!(k.as_str(), w);
        assert_eq!(NoteKind::parse(w), Some(k));
        assert_eq!(NoteKind::parse(&w.to_uppercase()), Some(k));
    }
    assert_eq!(NoteKind::parse(""), None);
    assert_eq!(NoteKind::parse("opinion"), None);
    let s = Store::memory_db().unwrap();
    s.remember("personal", "tone", "short answers", "you")
        .unwrap();
    s.remember_note(&NewNote {
        scope: "personal",
        key: "todo-1",
        body: "add a footer test",
        source_agent: "you",
        kind: Some(NoteKind::Todo),
        tags: MemoryTags::default(),
    })
    .unwrap();
    let all = s.recall("", 10).unwrap();
    let json = |k: &str| serde_json::to_value(all.iter().find(|m| m.key == k).unwrap()).unwrap();
    assert!(json("tone").get("kind").is_none(), "{}", json("tone"));
    assert_eq!(json("todo-1")["kind"], "todo");
}

#[test]
fn notes_from_before_kinds_open_unchanged_and_read_as_free_text() {
    let dir = tmp("v20");
    let path = dir.join("s.db");
    {
        let s = Store::open(&path).unwrap();
        s.remember("workspace", "old", "an old note about the parser", "claude")
            .unwrap();
    }
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch("PRAGMA user_version=20;").unwrap();
        crate::common::drop_columns(&c, "memory", &["kind"]);
    }
    let s = Store::open(&path).unwrap();
    let v: i64 = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert!(v >= 21, "{v}");
    let n = &s.recall("parser", 5).unwrap()[0];
    assert_eq!((n.key.as_str(), n.kind), ("old", None));
    assert!(s
        .recall_for_turn("parser", 24_000, None)
        .unwrap()
        .0
        .contains("- workspace/old: an old note"));
    assert!(s
        .set_memory_kind("workspace", "old", None, Some(NoteKind::Fact))
        .unwrap());
    drop(s);
    assert_eq!(
        Store::open(&path).unwrap().recall("parser", 5).unwrap()[0].kind,
        Some(NoteKind::Fact)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The time, then a count that makes the name this test's own: the clock ticks in microseconds on macOS, so two tests
/// starting in one tick were given the same folder and the first to finish removed it under the other (ticket 985).
fn uniq() -> u128 {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    (now << 32) | u128::from(n)
}
