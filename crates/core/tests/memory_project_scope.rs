//! Project-safe shared memory (plan slice 4, schema 12): a key is unique per scope and project, so two projects each keep
//! their own note under one key and a write in one never moves the other's; and a memory read for a project applies the
//! rule a turn's automatic recall uses (the global notes and that project's, never another project's).
use sequence_core::store::{MemoryItem, MemoryTags};
use sequence_core::Store;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const A: &str = "/p/alpha";
const B: &str = "/p/beta";

fn keys(v: &[MemoryItem]) -> Vec<String> {
    v.iter().map(|m| m.key.clone()).collect()
}

fn bodies(v: &[MemoryItem]) -> Vec<String> {
    let mut b: Vec<String> = v.iter().map(|m| m.body.clone()).collect();
    b.sort();
    b
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("seq-memscope-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn version(path: &Path) -> i64 {
    rusqlite::Connection::open(path)
        .unwrap()
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap()
}

#[test]
fn a_read_from_project_a_never_returns_b_private_note() {
    let s = Store::memory_db().unwrap();
    s.remember_in_project(
        "workspace",
        "deploy-a",
        "deploy alpha on vercel",
        "claude",
        Some(A),
    )
    .unwrap();
    // Written last, so it is the newest: a limit must not let it crowd A's own note out.
    s.remember_in_project(
        "workspace",
        "deploy-b",
        "deploy beta with the staging token",
        "codex",
        Some(B),
    )
    .unwrap();
    // Every read path: the newest (empty query), full text, the substring fallback ("eta wit" is no word prefix), and
    // each of them narrowed to a scope.
    for q in ["", "deploy", "staging token", "eta wit"] {
        for scope in [None, Some("workspace")] {
            let got = s.recall_in_project(q, scope, Some(A), 50).unwrap();
            assert!(
                got.iter().all(|m| m.project.as_deref() != Some(B)),
                "{q:?} {scope:?}: {got:?}"
            );
        }
    }
    assert_eq!(
        keys(&s.recall_in_project("deploy", None, Some(A), 50).unwrap()),
        ["deploy-a"]
    );
    assert_eq!(
        keys(&s.recall_in_project("", None, Some(A), 1).unwrap()),
        ["deploy-a"],
        "the limit counts only what the reader may see"
    );
    // Changed contract (UI wave 2 slice 15, memory scope): a reader with no project (or an empty one) reads like a turn
    // with no project, which now sees the global notes only, never a project's. The memory list still finds both.
    assert!(s
        .recall_in_project("deploy", None, None, 50)
        .unwrap()
        .is_empty());
    assert!(s
        .recall_in_project("deploy", None, Some(""), 50)
        .unwrap()
        .is_empty());
    assert_eq!(s.recall("deploy", 50).unwrap().len(), 2);
}

#[test]
fn the_memory_read_sees_what_a_turns_automatic_recall_sees() {
    let s = Store::memory_db().unwrap();
    s.remember("workspace", "style", "tabs, not spaces", "you")
        .unwrap();
    s.remember_in_project("workspace", "build", "cargo build", "claude", Some(A))
        .unwrap();
    s.remember_in_project("team", "secret-ish", "beta staging host", "codex", Some(B))
        .unwrap();
    assert!(s
        .pin_memory_in("team", "secret-ish", Some(B), true)
        .unwrap());
    for p in [Some(A), Some(B), None] {
        let read: BTreeSet<i64> = s
            .recall_in_project("", None, p, 100)
            .unwrap()
            .iter()
            .map(|m| m.id)
            .collect();
        let turn: BTreeSet<i64> = s
            .recall_for_turn_in("", 100, p)
            .unwrap()
            .iter()
            .map(|(m, _)| m.id)
            .collect();
        assert_eq!(read, turn, "{p:?}");
    }
}

#[test]
fn two_projects_both_hold_key_build_and_each_reads_its_own() {
    let s = Store::memory_db().unwrap();
    s.remember_in_project(
        "workspace",
        "build",
        "cargo build --release",
        "claude",
        Some(A),
    )
    .unwrap();
    s.remember_in_project("workspace", "build", "pnpm build", "codex", Some(B))
        .unwrap();
    let all = s.recall("", 50).unwrap();
    assert_eq!(all.len(), 2, "B's write must not move A's note: {all:?}");
    assert_eq!(
        bodies(&s.recall_in_project("build", None, Some(A), 50).unwrap()),
        ["cargo build --release"]
    );
    assert_eq!(
        bodies(&s.recall_in_project("build", None, Some(B), 50).unwrap()),
        ["pnpm build"]
    );
    let turn = |p: &str| -> Vec<String> {
        s.recall_for_turn_in("build", 50, Some(p))
            .unwrap()
            .into_iter()
            .map(|(m, _)| m.body)
            .collect()
    };
    assert_eq!(turn(A), ["cargo build --release"]);
    assert_eq!(turn(B), ["pnpm build"]);
    // Rewriting A's note, also through the tagged write the harness uses, changes A's only.
    let tags = MemoryTags {
        project: Some(A.into()),
        chat: Some(7),
        thread: Some(8),
    };
    s.remember_tagged("workspace", "build", "cargo build", "claude", &tags)
        .unwrap();
    assert_eq!(
        bodies(&s.recall_in_project("build", None, Some(A), 50).unwrap()),
        ["cargo build"]
    );
    assert_eq!(
        bodies(&s.recall_in_project("build", None, Some(B), 50).unwrap()),
        ["pnpm build"]
    );
    assert_eq!(s.recall("", 50).unwrap().len(), 2);
}

#[test]
fn a_global_note_is_visible_to_both() {
    let s = Store::memory_db().unwrap();
    s.remember("workspace", "style", "tabs, not spaces", "you")
        .unwrap();
    s.remember_in_project("workspace", "build", "cargo build", "claude", Some(A))
        .unwrap();
    for p in [A, B] {
        let got = s.recall_in_project("", None, Some(p), 50).unwrap();
        assert!(
            got.iter().any(|m| m.key == "style" && m.project.is_none()),
            "{p}: {got:?}"
        );
    }
    // A global note under a key a project uses too: both stay, and each project sees the global one and its own.
    s.remember("workspace", "build", "make", "you").unwrap();
    assert_eq!(
        bodies(&s.recall_in_project("build", None, Some(A), 50).unwrap()),
        ["cargo build", "make"]
    );
    assert_eq!(
        bodies(&s.recall_in_project("build", None, Some(B), 50).unwrap()),
        ["make"]
    );
}

#[test]
fn old_call_forms_address_the_global_note_and_project_forms_exactly_one() {
    let s = Store::memory_db().unwrap();
    s.remember_in_project("workspace", "build", "cargo build", "claude", Some(A))
        .unwrap();
    s.remember("workspace", "build", "make", "you").unwrap();
    // `remember`, `pin_memory` and `forget` without a project act on the global note, as before.
    s.remember("workspace", "build", "make all", "you").unwrap();
    assert_eq!(
        bodies(&s.recall("build", 50).unwrap()),
        ["cargo build", "make all"]
    );
    assert!(s.pin_memory("workspace", "build", true).unwrap());
    let pinned: Vec<Option<String>> = s
        .recall("build", 50)
        .unwrap()
        .into_iter()
        .filter(|m| m.pinned)
        .map(|m| m.project)
        .collect();
    assert_eq!(pinned, [None]);
    assert!(s.forget("workspace", "build").unwrap());
    assert_eq!(bodies(&s.recall("build", 50).unwrap()), ["cargo build"]);
    // With no global note they act on the one project note that has the key, as before; a key two projects hold
    // needs the project.
    assert!(s.pin_memory("workspace", "build", true).unwrap());
    s.remember_in_project("workspace", "build", "pnpm build", "codex", Some(B))
        .unwrap();
    assert!(
        !s.forget("workspace", "build").unwrap(),
        "two projects hold it: the old form names neither"
    );
    assert_eq!(s.recall("build", 50).unwrap().len(), 2);
    // The project forms address exactly one note.
    assert!(s
        .pin_memory_in("workspace", "build", Some(B), true)
        .unwrap());
    assert!(s.forget_in("workspace", "build", Some(A)).unwrap());
    assert!(!s.forget_in("workspace", "build", Some(A)).unwrap());
    assert!(
        !s.forget_in("workspace", "build", None).unwrap(),
        "there is no global build note"
    );
    let left = s.recall("build", 50).unwrap();
    assert_eq!(
        (left.len(), left[0].project.as_deref(), left[0].pinned),
        (1, Some(B), true)
    );
}

/// A file as schema 11 left it: the memory table keyed by scope and key (its later columns added one by one, as the
/// migrations did), its full-text index and triggers, a global pinned note, a project note tagged to a chat, another
/// project's note, and a turn's recall list that points at notes by id.
#[test]
fn an_old_database_keeps_every_row_through_the_migration() {
    let dir = tmp("mig");
    let path = dir.join("sequence.db");
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch(
            "CREATE TABLE threads(id INTEGER PRIMARY KEY, title TEXT NOT NULL, agent TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'idle',
               parent_id INTEGER REFERENCES threads(id), created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
             CREATE TABLE memory(id INTEGER PRIMARY KEY, scope TEXT NOT NULL, key TEXT NOT NULL, body TEXT NOT NULL,
               source_agent TEXT NOT NULL DEFAULT '', updated_at INTEGER NOT NULL, UNIQUE(scope, key));
             CREATE TABLE recalls(
               thread_id INTEGER NOT NULL REFERENCES threads(id) ON DELETE CASCADE, turn_at INTEGER NOT NULL, memory_id INTEGER NOT NULL,
               why TEXT NOT NULL, packed INTEGER NOT NULL DEFAULT 1, rank INTEGER NOT NULL, PRIMARY KEY(thread_id, turn_at, memory_id));
             CREATE VIRTUAL TABLE memory_fts USING fts5(key, body, content='memory', content_rowid='id');
             CREATE TRIGGER memory_ai AFTER INSERT ON memory BEGIN
               INSERT INTO memory_fts(rowid,key,body) VALUES(new.id,new.key,new.body);
             END;
             CREATE TRIGGER memory_ad AFTER DELETE ON memory BEGIN
               INSERT INTO memory_fts(memory_fts,rowid,key,body) VALUES('delete',old.id,old.key,old.body);
             END;
             CREATE TRIGGER memory_au AFTER UPDATE ON memory BEGIN
               INSERT INTO memory_fts(memory_fts,rowid,key,body) VALUES('delete',old.id,old.key,old.body);
               INSERT INTO memory_fts(rowid,key,body) VALUES(new.id,new.key,new.body);
             END;
             ALTER TABLE memory ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;
             ALTER TABLE memory ADD COLUMN project TEXT;
             ALTER TABLE memory ADD COLUMN chat_id INTEGER;
             ALTER TABLE memory ADD COLUMN thread_id INTEGER;
             INSERT INTO threads(id,title,agent,created_at,updated_at) VALUES(1,'old chat','claude',1,1);
             INSERT INTO memory(id,scope,key,body,source_agent,updated_at,pinned,project,chat_id,thread_id) VALUES
               (3,'workspace','style','tabs, not spaces','you',1,1,NULL,NULL,NULL),
               (5,'workspace','build','cargo build --release','claude',2,0,'/p/alpha',1,1),
               (9,'team','deploy','deploy beta on fly','codex',3,0,'/p/beta',NULL,NULL);
             INSERT INTO recalls(thread_id,turn_at,memory_id,why,packed,rank) VALUES(1,10,5,'match',1,0),(1,10,3,'pinned',1,1);
             PRAGMA user_version=11;",
        )
        .unwrap();
    }
    let s = Store::open(&path).unwrap();
    // Every row, under its own id, with its project (none: global), pin and tags.
    let mut all = s.recall("", 50).unwrap();
    all.sort_by_key(|m| m.id);
    let got: Vec<_> = all
        .iter()
        .map(|m| (m.id, m.key.as_str(), m.project.as_deref(), m.pinned, m.chat))
        .collect();
    assert_eq!(
        got,
        [
            (3, "style", None, true, None),
            (5, "build", Some(A), false, Some(1)),
            (9, "deploy", Some(B), false, None)
        ]
    );
    // On disk a global note is labelled with the empty project.
    let raw: Vec<(i64, Option<String>)> = {
        let c = rusqlite::Connection::open(&path).unwrap();
        let mut q = c
            .prepare("SELECT id, project FROM memory ORDER BY id")
            .unwrap();
        let rows = q
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        rows
    };
    assert_eq!(
        raw,
        [
            (3, Some(String::new())),
            (5, Some(A.to_string())),
            (9, Some(B.to_string()))
        ]
    );
    assert_eq!(version(&path), crate::common::current_schema_version());
    // The full-text index still points at the same rows, and the turn's recall list still resolves.
    assert_eq!(keys(&s.recall("cargo", 10).unwrap()), ["build"]);
    let recalled: Vec<i64> = s
        .last_recall(1)
        .unwrap()
        .iter()
        .map(|r| r.item.id)
        .collect();
    assert_eq!(recalled, [5, 3]);
    // The new key holds in the migrated file, and the index triggers are back: B's build note is a second row that
    // full text finds, and a rewrite is indexed with its new body.
    s.remember_in_project("workspace", "build", "pnpm build", "codex", Some(B))
        .unwrap();
    assert_eq!(
        bodies(&s.recall_in_project("build", None, Some(A), 10).unwrap()),
        ["cargo build --release"]
    );
    assert_eq!(
        bodies(&s.recall_in_project("pnpm", None, Some(B), 10).unwrap()),
        ["pnpm build"]
    );
    s.remember("workspace", "style", "spaces now", "you")
        .unwrap();
    assert!(s.recall("tabs", 10).unwrap().is_empty());
    assert_eq!(keys(&s.recall("spaces", 10).unwrap()), ["style"]);
    drop(s);
    // Opening it again changes nothing.
    let s = Store::open(&path).unwrap();
    assert_eq!(s.recall("", 50).unwrap().len(), 4);
    assert_eq!(version(&path), crate::common::current_schema_version());
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}
