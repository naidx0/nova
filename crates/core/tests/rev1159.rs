//! Reviewer tests for PR 1159 (1147: a deleted message leaves search with it). Written from the done-when, not the
//! builder's tests. Deletes go through a second connection (the other process), as a real delete would.
use rusqlite::Connection;
use sequence_core::search::Query;
use sequence_core::Store;
use std::path::Path;
use std::time::Instant;

fn hits(s: &Store, q: &str) -> usize {
    s.search(&Query {
        query: q.into(),
        ..Default::default()
    })
    .unwrap()
    .total
}

fn raw(db: &Path) -> Connection {
    let c = Connection::open(db).unwrap();
    c.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
    c.execute_batch("PRAGMA foreign_keys=ON").unwrap();
    c
}

fn docs(db: &Path, sql: &str) -> i64 {
    raw(db).query_row(sql, [], |r| r.get(0)).unwrap()
}

/// (A) the done-when: one indexed message deleted alone from another connection, its id reused: search keeps working,
/// finds the new text only, and the other message of the same thread is untouched.
#[test]
fn rev_lone_delete_then_reuse_keeps_search_working() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("sequence.db");
    let s = Store::open(&db).unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    s.add_message(t, "user", "text", "keepword one").unwrap();
    let gone = s.add_message(t, "user", "text", "wombatgone two").unwrap();
    while s.index_messages().unwrap() {}
    raw(&db)
        .execute("DELETE FROM messages WHERE id=?1", [gone])
        .unwrap();
    assert_eq!(hits(&s, "wombatgone"), 0, "deleted text leaves at once");
    let again = s.add_message(t, "user", "text", "numbatnew three").unwrap();
    assert_eq!(again, gone, "the id is really reused");
    while s.index_messages().unwrap() {}
    assert_eq!(hits(&s, "numbatnew"), 1);
    assert_eq!(hits(&s, "wombatgone"), 0);
    assert_eq!(hits(&s, "keepword"), 1, "the sibling message stays, once");
    let orphans = docs(
        &db,
        "SELECT count(*) FROM search_docs WHERE src='message' AND ref NOT IN (SELECT id FROM messages)",
    );
    assert_eq!(orphans, 0);
}

/// (B) documents behaviour, not a requirement: deleting the FIRST row of a streamed agent turn drops the whole turn's
/// entry; deleting a LATER row leaves its text in the entry. Both are unreachable in production (no single-row delete
/// of an indexed row exists), so this pins what the trigger does if one is ever added.
#[test]
fn rev_multi_row_turn_first_and_later_row_deletes() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("sequence.db");
    let s = Store::open(&db).unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    let first = s.add_message(t, "assistant", "text", "alphaone ").unwrap();
    let mid = s.add_message(t, "assistant", "text", "betatwo ").unwrap();
    s.add_message(t, "assistant", "text", "gammathree").unwrap();
    s.add_message(t, "assistant", "exit", "{}").unwrap();
    while s.index_messages().unwrap() {}
    assert_eq!(hits(&s, "betatwo"), 1, "one entry for the turn");
    // A later row: its text stays searchable (stale) and the entry survives.
    raw(&db)
        .execute("DELETE FROM messages WHERE id=?1", [mid])
        .unwrap();
    let stale_mid = hits(&s, "betatwo");
    // The first row: the whole entry goes, the remaining row too.
    raw(&db)
        .execute("DELETE FROM messages WHERE id=?1", [first])
        .unwrap();
    let rest_after_first = hits(&s, "gammathree");
    eprintln!("REV-B stale_mid={stale_mid} rest_after_first={rest_after_first}");
    assert_eq!(
        stale_mid, 1,
        "a later row's text is not removed (documented)"
    );
    assert_eq!(
        rest_after_first, 0,
        "the remaining row left with the first (documented)"
    );
    // And nothing re-indexes it: the mark is past it.
    s.add_message(t, "user", "text", "laterword").unwrap();
    while s.index_messages().unwrap() {}
    assert_eq!(hits(&s, "gammathree"), 0, "unsearchable for good");
}

/// (C) cascade thread delete with the new trigger: no error, no leftovers, and its cost against the same delete with the
/// trigger dropped. 10k rows in one indexed thread.
#[test]
fn rev_cascade_thread_delete_10k_rows_cost() {
    fn run(with_trigger: bool) -> u128 {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sequence.db");
        let s = Store::open(&db).unwrap();
        let keep = s.create_thread("keep", "claude", None).unwrap();
        let big = s.create_thread("big", "claude", None).unwrap();
        s.add_message(keep, "user", "text", "survivorword").unwrap();
        {
            let c = raw(&db);
            c.execute_batch("BEGIN").unwrap();
            for i in 0..10_000 {
                // A person row each: 10k separate search entries, the worst case for a per-row lookup.
                c.execute(
                    "INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,'user','text',?2,1)",
                    rusqlite::params![big, format!("bulkrow{i} text")],
                )
                .unwrap();
            }
            c.execute_batch("COMMIT").unwrap();
        }
        while s.index_messages().unwrap() {}
        assert_eq!(
            docs(
                &db,
                &format!("SELECT count(*) FROM search_docs WHERE thread_id={big}")
            ),
            10_000
        );
        let c = raw(&db);
        if !with_trigger {
            c.execute_batch("DROP TRIGGER search_docs_follow_message")
                .unwrap();
        }
        let t0 = Instant::now();
        assert_eq!(
            c.execute("DELETE FROM threads WHERE id=?1", [big]).unwrap(),
            1
        );
        let ms = t0.elapsed().as_millis();
        assert_eq!(
            docs(
                &db,
                &format!("SELECT count(*) FROM messages WHERE thread_id={big}")
            ),
            0
        );
        assert_eq!(
            docs(
                &db,
                &format!("SELECT count(*) FROM search_docs WHERE thread_id={big}")
            ),
            0
        );
        assert_eq!(hits(&s, "survivorword"), 1);
        ms
    }
    let without = run(false);
    let with = run(true);
    eprintln!("REV-C 10k cascade delete: without trigger {without} ms, with trigger {with} ms");
    assert!(
        with < 5_000,
        "a 10k thread delete stays well under a few seconds: {with} ms"
    );
}

/// (D) trigger-order independence: the deleted row is at once the newest (mark trigger fires) and a search entry's
/// first row (new trigger fires). Whatever order they run in, the mark lands on the highest id left and the entry goes.
#[test]
fn rev_newest_row_is_both_mark_and_entry_first() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("sequence.db");
    let s = Store::open(&db).unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    let older = s.add_message(t, "user", "text", "olderword").unwrap();
    let newest = s.add_message(t, "user", "text", "dingogone").unwrap();
    while s.index_messages().unwrap() {}
    let order: Vec<String> = raw(&db)
        .prepare("SELECT name FROM sqlite_master WHERE type='trigger' AND tbl_name='messages' AND name LIKE 'search%' ORDER BY rowid")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    eprintln!("REV-D trigger creation order: {order:?}");
    raw(&db)
        .execute("DELETE FROM messages WHERE id=?1", [newest])
        .unwrap();
    let mark: String = raw(&db)
        .query_row(
            "SELECT value FROM app_kv WHERE key='search.messages'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        mark,
        older.to_string(),
        "mark pulled to the highest id left"
    );
    assert_eq!(hits(&s, "dingogone"), 0);
    let again = s.add_message(t, "user", "text", "emuword").unwrap();
    assert_eq!(again, newest);
    while s.index_messages().unwrap() {}
    assert_eq!(hits(&s, "emuword"), 1);
    assert_eq!(hits(&s, "olderword"), 1);
}

/// (E) an old store (below schema 38: no `search_docs` yet) whose upgrade runs an ALTER TABLE ... RENAME before step 38
/// (here the bot_runs AUTOINCREMENT rebuild). The new trigger, created by the store SCHEMA before `migrate`, names
/// `search_docs`, which does not exist yet during that rename.
#[test]
fn rev_pre_38_store_with_a_rename_step_still_opens() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("sequence.db");
    drop(Store::open(&db).unwrap());
    {
        let c = raw(&db);
        let sql: String = c
            .query_row(
                "SELECT sql FROM sqlite_master WHERE name='bot_runs'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(sql.contains("AUTOINCREMENT"));
        let triggers: Vec<String> = c
            .prepare(
                "SELECT name FROM sqlite_master WHERE type='trigger' AND (name LIKE 'search%')",
            )
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        for t in &triggers {
            c.execute_batch(&format!("DROP TRIGGER {t};")).unwrap();
        }
        c.execute_batch(
            "DROP TABLE search_fts; DROP TABLE search_docs; DELETE FROM app_kv WHERE key='search.messages';",
        )
        .unwrap();
        // Rebuild bot_runs as an old store had it: no AUTOINCREMENT.
        let plain = sql.replace("AUTOINCREMENT", "");
        c.execute_batch(&format!(
            "PRAGMA foreign_keys=OFF; DROP TABLE bot_runs; {plain}; PRAGMA user_version=36;"
        ))
        .unwrap();
    }
    let opened = Store::open(&db).map(|_| ()).map_err(|e| e.to_string());
    eprintln!("REV-E open of a pre-38 store with a rename step: {opened:?}");
    opened.expect("a pre-38 store must still open");
}

/// (F) the raw SQLite rule behind (E), with the bundled SQLite: a trigger naming a missing table, then ADD COLUMN and
/// RENAME on an unrelated table.
#[test]
fn rev_sqlite_alter_with_a_trigger_naming_a_missing_table() {
    let c = Connection::open_in_memory().unwrap();
    c.execute_batch(
        "CREATE TABLE m(id INTEGER PRIMARY KEY); CREATE TABLE other(a);
         CREATE TRIGGER tg AFTER DELETE ON m BEGIN DELETE FROM missing WHERE ref=OLD.id; END;",
    )
    .unwrap();
    let add = c.execute_batch("ALTER TABLE other ADD COLUMN b INTEGER");
    let ren = c.execute_batch("ALTER TABLE other RENAME TO other2");
    eprintln!(
        "REV-F sqlite {} add_column={:?} rename={:?}",
        rusqlite::version(),
        add.as_ref().map_err(|e| e.to_string()),
        ren.as_ref().map_err(|e| e.to_string())
    );
}
