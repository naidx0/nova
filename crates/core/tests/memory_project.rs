//! Memory scoped per project (W13-34): a note remembered in one project is not given to a turn in another.
use sequence_core::Store;

fn keys(v: &[(sequence_core::store::MemoryItem, &str)]) -> Vec<String> {
    v.iter().map(|(m, _)| m.key.clone()).collect()
}

#[test]
fn a_turn_sees_global_notes_and_its_own_project_only() {
    let s = Store::memory_db().unwrap();
    s.remember("workspace", "tone", "short answers", "claude")
        .unwrap();
    s.remember_in_project(
        "workspace",
        "deploy-a",
        "deploy alpha on vercel",
        "claude",
        Some("/p/alpha"),
    )
    .unwrap();
    s.remember_in_project(
        "workspace",
        "deploy-b",
        "deploy beta on fly",
        "codex",
        Some("/p/beta"),
    )
    .unwrap();
    let a = keys(
        &s.recall_for_turn_in("how do I deploy", 10, Some("/p/alpha"))
            .unwrap(),
    );
    assert!(
        a.contains(&"deploy-a".into()) && a.contains(&"tone".into()),
        "{a:?}"
    );
    assert!(!a.contains(&"deploy-b".into()), "{a:?}");
    // A pinned note of another project stays out too.
    assert!(s.pin_memory("workspace", "deploy-b", true).unwrap());
    let a = keys(
        &s.recall_for_turn_in("deploy", 10, Some("/p/alpha"))
            .unwrap(),
    );
    assert!(!a.contains(&"deploy-b".into()), "{a:?}");
    // Changed contract (UI wave 2 slice 15, memory scope): a turn with no project folder no longer gets every note, which
    // gave it every project's (every workspace's); it gets the global notes only. The memory list keeps all three.
    let none = keys(&s.recall_for_turn_in("deploy", 10, None).unwrap());
    assert_eq!(none, ["tone"], "{none:?}");
    assert_eq!(s.recall("", 10).unwrap().len(), 3);
    // The project travels with the note.
    let m = s.recall_in("alpha", None, 5).unwrap();
    assert_eq!(m[0].project.as_deref(), Some("/p/alpha"));
    // An empty project string is global.
    s.remember_in_project("workspace", "g", "global note", "claude", Some(""))
        .unwrap();
    assert!(
        keys(&s.recall_for_turn_in("global", 10, Some("/p/beta")).unwrap()).contains(&"g".into())
    );
}

#[test]
fn a_version_7_store_gains_memory_project_and_keeps_its_old_notes_out_of_turns() {
    let dir = std::env::temp_dir().join(format!("seq-memproj-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("v7.db");
    let _ = std::fs::remove_file(&path);
    {
        let s = Store::open(&path).unwrap();
        s.remember("workspace", "old", "a note from before", "claude")
            .unwrap();
    }
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        // Setup changed (schema 12, wave 16): `project` is part of the table's unique key now, so SQLite will not drop the
        // column. The version 7 file is rebuilt the way version 7 made it (no project column, unique by scope and key), with
        // the table's triggers put back; the assertions below are as they were.
        let triggers: Vec<String> = c
            .prepare("SELECT sql FROM sqlite_master WHERE tbl_name='memory' AND type='trigger'")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        c.execute_batch(
            "CREATE TABLE memory_old(id INTEGER PRIMARY KEY, scope TEXT NOT NULL, key TEXT NOT NULL, body TEXT NOT NULL,
               source_agent TEXT NOT NULL DEFAULT '', updated_at INTEGER NOT NULL, pinned INTEGER NOT NULL DEFAULT 0, UNIQUE(scope, key));
             INSERT INTO memory_old SELECT id,scope,key,body,source_agent,updated_at,pinned FROM memory;
             DROP TABLE memory; ALTER TABLE memory_old RENAME TO memory; PRAGMA user_version=7",
        )
        .unwrap();
        for t in triggers {
            c.execute_batch(&t).unwrap();
        }
    }
    let s = Store::open(&path).unwrap();
    // Changed contract (UI wave 2 slice 15, memory scope): a note from before projects were recorded does not say where
    // it was saved, so it no longer reaches every project's turns. It is kept, read back with no project, and marked as
    // from before workspaces.
    let got = s.recall_for_turn_in("note", 10, Some("/p/any")).unwrap();
    assert!(got.is_empty(), "{got:?}");
    let all = s.recall("", 10).unwrap();
    assert_eq!(
        all.iter().map(|m| m.key.as_str()).collect::<Vec<_>>(),
        ["old"]
    );
    assert_eq!(all[0].project, None);
    assert_eq!(
        all[0].origin,
        sequence_core::store::NoteOrigin::BeforeWorkspaces
    );
    let _ = std::fs::remove_dir_all(&dir);
}
