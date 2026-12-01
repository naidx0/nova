//! Harness note defects (plan slice 6, docs/ARCH-permissions-and-memory.md 2.6, factory ticket 6). Each test here was
//! red on the base commit 9a4f4deee; each says which defect it locks.
use sequence_core::store::{MemoryItem, NewNote, NoteKind, NoteOrigin};
use sequence_core::Store;
use std::path::PathBuf;

const A: &str = "/p/alpha";
const B: &str = "/p/beta";
/// An old time no write in this test can produce, so a restored note that kept it kept its own.
const LONG_AGO: i64 = 1_700_000_000_000;

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("seq-memholes-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn all(s: &Store) -> Vec<MemoryItem> {
    s.recall("", 100).unwrap()
}

fn one(s: &Store, key: &str, project: Option<&str>) -> MemoryItem {
    all(s)
        .into_iter()
        .find(|m| m.key == key && m.project.as_deref() == project)
        .unwrap_or_else(|| panic!("no note {key} in {project:?}"))
}

/// 6.1: forget a decision an agent wrote in a project's chat (pinned, from long ago), then Undo: the note comes back
/// with its id, kind, author, time, pin and place, and its words are searchable again.
#[test]
fn undo_after_forget_puts_back_the_exact_note_with_its_kind_author_and_time() {
    let dir = tmp("undo");
    let path = dir.join("sequence.db");
    let s = Store::open(&path).unwrap();
    let t = s
        .create_thread_as("Alpha chat", "codex", None, "chat", Some(A))
        .unwrap();
    let author = format!("t{t}-codex-1");
    s.remember_note(&NewNote {
        scope: "workspace",
        key: "release day",
        body: "Release on Fridays after the smoke test.",
        source_agent: &author,
        kind: Some(NoteKind::Decision),
        tags: s.memory_tags_for_thread(t).unwrap(),
    })
    .unwrap();
    let id = one(&s, "release day", Some(A)).id;
    assert!(s.pin_note(id, true).unwrap());
    // Written long ago: a restore that wrote the note again would give it the time of the Undo.
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute(
            "UPDATE memory SET updated_at=?1 WHERE id=?2",
            rusqlite::params![LONG_AGO, id],
        )
        .unwrap();
    let before = one(&s, "release day", Some(A));
    assert_eq!(
        (
            before.kind,
            before.source_agent.as_str(),
            before.updated_at,
            before.pinned,
            before.origin,
            before.chat,
            before.thread
        ),
        (
            Some(NoteKind::Decision),
            author.as_str(),
            LONG_AGO,
            true,
            NoteOrigin::Project,
            Some(t),
            Some(t)
        )
    );

    assert!(s.forget_note(id).unwrap());
    assert!(all(&s).is_empty(), "forgotten");
    assert!(!s.forget_note(id).unwrap(), "already forgotten");
    assert_eq!(s.restore_note(id).unwrap().as_ref(), Some(&before));
    assert_eq!(
        all(&s),
        std::slice::from_ref(&before),
        "the very row, nothing else"
    );
    assert_eq!(
        s.recall("Fridays", 10).unwrap(),
        std::slice::from_ref(&before),
        "searchable again"
    );
    assert_eq!(
        s.recall_for_turn_in("when do we release", 10, Some(A))
            .unwrap()
            .into_iter()
            .map(|(m, why)| (m.id, why))
            .collect::<Vec<_>>(),
        [(id, "pinned")],
        "given to the project's turns again, pinned"
    );
    // Nothing is left to restore: a second Undo changes nothing.
    assert_eq!(s.restore_note(id).unwrap(), None);
    assert_eq!(all(&s).len(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

/// 6.1, the edges of a restore: a note written under the same scope, project and key since the forget is newer and
/// stays (the restore is refused); a forgotten note whose id was given to a new note comes back under another id.
#[test]
fn a_restore_never_overwrites_a_note_written_since() {
    let s = Store::memory_db().unwrap();
    s.remember_in_project("workspace", "build", "cargo build", "claude", Some(A))
        .unwrap();
    let id = one(&s, "build", Some(A)).id;
    assert!(s.forget_note(id).unwrap());
    s.remember_in_project(
        "workspace",
        "build",
        "cargo build --release",
        "you",
        Some(A),
    )
    .unwrap();
    assert_eq!(s.restore_note(id).unwrap(), None, "the newer note wins");
    assert_eq!(
        all(&s)
            .into_iter()
            .map(|m| (m.key, m.body))
            .collect::<Vec<_>>(),
        [("build".to_string(), "cargo build --release".to_string())]
    );

    // The newest note forgotten, then a new note takes its id (SQLite reuses the largest rowid).
    let s = Store::memory_db().unwrap();
    s.remember_in_project("workspace", "lint", "cargo clippy", "claude", Some(A))
        .unwrap();
    let old = one(&s, "lint", Some(A));
    assert!(s.forget_note(old.id).unwrap());
    s.remember_in_project("workspace", "test", "cargo test", "claude", Some(A))
        .unwrap();
    let new = one(&s, "test", Some(A));
    let back = s.restore_note(old.id).unwrap().expect("restored");
    assert_ne!(back.id, new.id, "the new note keeps its id");
    assert_eq!(
        MemoryItem {
            id: old.id,
            ..back.clone()
        },
        old,
        "everything else as it was"
    );
    assert_eq!(one(&s, "test", Some(A)), new);
    assert_eq!(s.recall("clippy", 10).unwrap(), [back]);
}

/// 6.1: every way a note is forgotten keeps its row, so each can be undone: by id, by scope and key (the global note), and by
/// scope, key and project.
#[test]
fn every_forget_path_keeps_the_row_an_undo_needs() {
    let s = Store::memory_db().unwrap();
    s.remember_in_project("workspace", "build", "cargo build", "claude", Some(A))
        .unwrap();
    s.remember("workspace", "build", "make", "you").unwrap();
    s.remember_in_project("workspace", "lint", "cargo clippy", "codex", Some(B))
        .unwrap();
    let before = all(&s);
    let ids: Vec<i64> = [("build", Some(A)), ("build", None), ("lint", Some(B))]
        .into_iter()
        .map(|(k, p)| one(&s, k, p).id)
        .collect();
    assert!(s.forget_note(ids[0]).unwrap());
    assert!(s.forget("workspace", "build").unwrap(), "the global note");
    assert!(s.forget_in("workspace", "lint", Some(B)).unwrap());
    assert!(all(&s).is_empty());
    for id in &ids {
        assert!(s.restore_note(*id).unwrap().is_some(), "note {id}");
    }
    let mut after = all(&s);
    let mut want = before;
    after.sort_by_key(|m| m.id);
    want.sort_by_key(|m| m.id);
    assert_eq!(after, want);
}

/// 6.2: two projects and the global layer each keep key `build`. Pin and forget by id change exactly the one note they
/// name; the scope-and-key forms could only reach the global note, or none once it is gone.
#[test]
fn forget_and_pin_by_id_change_exactly_one_note_when_two_projects_and_the_global_layer_share_a_key()
{
    let s = Store::memory_db().unwrap();
    s.remember_in_project("workspace", "build", "cargo build", "claude", Some(A))
        .unwrap();
    s.remember_in_project("workspace", "build", "pnpm build", "codex", Some(B))
        .unwrap();
    s.remember("workspace", "build", "make", "you").unwrap();
    let (a, b, g) = (
        one(&s, "build", Some(A)),
        one(&s, "build", Some(B)),
        one(&s, "build", None),
    );
    assert_eq!(g.origin, NoteOrigin::Global);
    let state = |s: &Store| {
        let mut v: Vec<(String, bool)> = all(s).into_iter().map(|m| (m.body, m.pinned)).collect();
        v.sort();
        v
    };
    let row = |body: &str, pinned: bool| (body.to_string(), pinned);

    assert!(s.pin_note(b.id, true).unwrap());
    assert_eq!(
        state(&s),
        [
            row("cargo build", false),
            row("make", false),
            row("pnpm build", true)
        ]
    );
    assert!(s.forget_note(a.id).unwrap());
    assert_eq!(state(&s), [row("make", false), row("pnpm build", true)]);
    assert!(s.pin_note(b.id, false).unwrap());
    assert!(s.forget_note(g.id).unwrap());
    assert_eq!(state(&s), [row("pnpm build", false)]);
    // A note that is gone: nothing changes, and the call says so.
    assert!(!s.pin_note(a.id, true).unwrap());
    assert!(!s.forget_note(g.id).unwrap());
    assert_eq!(state(&s), [row("pnpm build", false)]);

    // Two projects and no global note: the old form names neither, the id names one.
    s.remember_in_project("workspace", "build", "cargo build", "claude", Some(A))
        .unwrap();
    assert!(!s.forget("workspace", "build").unwrap());
    assert!(s.forget_note(one(&s, "build", Some(A)).id).unwrap());
    assert_eq!(state(&s), [row("pnpm build", false)]);
}

/// 6.4: a note written in chat 7 (a chat with no project folder) is read back by chat 7 and by its side threads, never
/// by chat 8; a project chat reads its project's notes and its own chat's, and never another project's.
#[test]
fn a_memory_read_as_a_thread_sees_its_own_chat_s_notes_and_never_another_chat_s() {
    let s = Store::memory_db().unwrap();
    let c7 = s.create_thread("Chat 7", "claude", None).unwrap();
    let side = s.create_thread("Side of 7", "codex", Some(c7)).unwrap();
    let c8 = s.create_thread("Chat 8", "claude", None).unwrap();
    let pa = s
        .create_thread_as("Alpha chat", "claude", None, "chat", Some(A))
        .unwrap();
    let tags = |t: i64| s.memory_tags_for_thread(t).unwrap();
    s.remember_tagged(
        "workspace",
        "launch",
        "Launch is on Friday.",
        "you",
        &tags(c7),
    )
    .unwrap();
    s.remember_tagged(
        "workspace",
        "venue",
        "The venue is the hall.",
        "you",
        &tags(c8),
    )
    .unwrap();
    s.remember_tagged(
        "workspace",
        "deploy",
        "Deploy with the script.",
        "you",
        &tags(pa),
    )
    .unwrap();
    s.remember_in_project("workspace", "deploy", "Deploy by hand.", "you", Some(B))
        .unwrap();
    s.remember("personal", "tone", "Short answers.", "you")
        .unwrap();
    let read = |t: i64, q: &str| {
        let mut v: Vec<String> = s
            .recall_as(q, None, &tags(t), 50)
            .unwrap()
            .into_iter()
            .map(|m| m.key)
            .collect();
        v.sort();
        v
    };
    assert_eq!(read(c7, ""), ["launch", "tone"]);
    assert_eq!(
        read(side, ""),
        ["launch", "tone"],
        "a side thread reads as its chat"
    );
    assert_eq!(read(c7, "friday"), ["launch"], "by words too");
    assert_eq!(read(c8, ""), ["tone", "venue"]);
    assert!(read(c8, "friday").is_empty(), "never another chat's note");
    assert_eq!(read(pa, ""), ["deploy", "tone"]);
    assert_eq!(
        s.recall_as("deploy", None, &tags(pa), 50).unwrap()[0].body,
        "Deploy with the script.",
        "its own project's note, not another project's"
    );
    // Scope narrows as before.
    assert_eq!(read(c7, "").len(), 2);
    assert!(s
        .recall_as("", Some("personal"), &tags(c7), 50)
        .unwrap()
        .iter()
        .all(|m| m.key == "tone"));
}
