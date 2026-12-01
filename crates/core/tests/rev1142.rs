//! Reviewer tests for PR 1142 (1132: the search mark follows a delete). Written from the done-when, not the builder's tests.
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
    c
}

fn mark(db: &Path) -> (String, String) {
    raw(db)
        .query_row(
            "SELECT value, typeof(value) FROM app_kv WHERE key='search.messages'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
}

fn max_id(db: &Path) -> i64 {
    raw(db)
        .query_row("SELECT COALESCE(MAX(id),0) FROM messages", [], |r| r.get(0))
        .unwrap()
}

/// (1)+(3): a many-row newest thread is deleted by FK cascade, interleaved with a kept thread, so the right mark is in the
/// middle. Every reused id is found, the deleted text is gone, nothing is doubled, and the mark stays TEXT.
#[test]
fn rev_cascade_delete_of_interleaved_newest_thread_then_reused_ids_are_found() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("sequence.db");
    let s = Store::open(&db).unwrap();
    let kept = s.create_thread("kept", "claude", None).unwrap();
    let gone = s.create_thread("gone", "claude", None).unwrap();
    let mut last_kept = 0;
    for i in 0..40 {
        if i % 4 == 0 {
            last_kept = s
                .add_message(kept, "user", "text", &format!("keptword{i}"))
                .unwrap();
        }
        s.add_message(gone, "user", "text", &format!("gonetext number{i}"))
            .unwrap();
    }
    while s.index_messages().unwrap() {}
    assert_eq!(mark(&db).0, max_id(&db).to_string());
    assert!(s.discard_thread(gone).unwrap());
    let (v, t) = mark(&db);
    assert_eq!(
        t, "text",
        "the mark keeps its TEXT type after the trigger writes it"
    );
    assert_eq!(v, last_kept.to_string(), "the mark is the highest id left");
    let mut new_ids = vec![];
    for i in 0..10 {
        new_ids.push(
            s.add_message(kept, "user", "text", &format!("zephyr{i}x afterwards"))
                .unwrap(),
        );
    }
    assert_eq!(
        new_ids[0],
        last_kept + 1,
        "ids are really reused: {new_ids:?}"
    );
    for i in 0..10 {
        assert_eq!(
            hits(&s, &format!("zephyr{i}x ")),
            1,
            "new message {i} found"
        );
    }
    assert_eq!(
        hits(&s, "gonetext "),
        0,
        "no deleted text under a reused id"
    );
    assert_eq!(hits(&s, "afterwards "), 10, "each new message once");
    assert_eq!(hits(&s, "keptword0 "), 1, "nothing indexed twice");
    // A reader of the mark as a string (the fold path reads `get::<String>`) still works: one more fold-shaped write.
    drop(s);
    let s = Store::open(&db).unwrap();
    assert_eq!(hits(&s, "zephyr9x "), 1);
}

/// (2): an unindexed message that survives above a deleted mark row stays pending (MIN, not MAX, of mark and max id).
#[test]
fn rev_an_unindexed_survivor_above_the_deleted_mark_is_still_indexed() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("sequence.db");
    let s = Store::open(&db).unwrap();
    let kept = s.create_thread("kept", "claude", None).unwrap();
    let gone = s.create_thread("gone", "claude", None).unwrap();
    s.add_message(kept, "user", "text", "alpha").unwrap();
    s.add_message(gone, "user", "text", "beta").unwrap();
    while s.index_messages().unwrap() {}
    // Written after the index ran: above the mark, not yet indexed.
    s.add_message(kept, "user", "text", "quokkaword late")
        .unwrap();
    assert!(s.discard_thread(gone).unwrap());
    assert_eq!(hits(&s, "quokkaword "), 1, "the late message is indexed");
    assert_eq!(hits(&s, "beta "), 0);
    assert_eq!(hits(&s, "alpha "), 1);
}

/// (2): a single indexed message deleted by id (not with its thread) leaves its search_docs row; once its id is reused,
/// the indexer's plain INSERT meets UNIQUE(src, ref). Before 1132 the reused id was never reached. No production path
/// deletes one indexed row today; this pins what would happen if one did.
#[test]
fn rev_a_lone_deleted_indexed_row_then_reused_id() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("sequence.db");
    let s = Store::open(&db).unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    s.add_message(t, "user", "text", "first").unwrap();
    let last = s.add_message(t, "user", "text", "stalewords").unwrap();
    while s.index_messages().unwrap() {}
    raw(&db)
        .execute("DELETE FROM messages WHERE id=?1", [last])
        .unwrap();
    let again = s.add_message(t, "user", "text", "freshwords").unwrap();
    assert_eq!(again, last, "id reused");
    let r = s.search(&Query {
        query: "freshwords ".into(),
        ..Default::default()
    });
    eprintln!(
        "REV1142 lone-delete search result: {:?}",
        r.as_ref().map(|f| f.total).map_err(|e| format!("{e:?}"))
    );
}

/// Legacy: a store that hit the bug before the upgrade (mark above every id) gains the trigger on open. Is a new message
/// written after the upgrade found? (Probe turned into an assert by the builder, 1132.)
#[test]
fn rev_a_store_already_past_the_bug_before_upgrade() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("sequence.db");
    let s = Store::open(&db).unwrap();
    let kept = s.create_thread("kept", "claude", None).unwrap();
    s.add_message(kept, "user", "text", "older").unwrap();
    let gone = s.create_thread("gone", "claude", None).unwrap();
    for i in 0..5 {
        s.add_message(gone, "user", "text", &format!("draft{i}"))
            .unwrap();
    }
    while s.index_messages().unwrap() {}
    drop(s);
    let c = raw(&db);
    c.execute_batch("PRAGMA foreign_keys=ON; DROP TRIGGER search_mark_follows_delete")
        .unwrap();
    c.execute("DELETE FROM threads WHERE id=?1", [gone])
        .unwrap();
    drop(c);
    let s = Store::open(&db).unwrap();
    s.add_message(kept, "user", "text", "upgradedword after")
        .unwrap();
    eprintln!("REV1142 legacy: mark={:?} max={}", mark(&db), max_id(&db));
    assert_eq!(
        hits(&s, "upgradedword "),
        1,
        "a message written after the upgrade is found"
    );
    assert_eq!(mark(&db).1, "text", "the repaired mark stays TEXT");
}

fn fill(db: &Path, thread: i64, n: usize) {
    let mut c = raw(db);
    let tx = c.transaction().unwrap();
    {
        let mut st = tx
            .prepare("INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,'agent','tool',?2,0)")
            .unwrap();
        for i in 0..n {
            st.execute(rusqlite::params![thread, format!("row {i}")])
                .unwrap();
        }
    }
    tx.commit().unwrap();
}

/// (4): a 10k-row thread deleted with and without the trigger; worst case is every row at or above the mark.
#[test]
fn rev_ten_thousand_row_delete_timing() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("sequence.db");
    let s = Store::open(&db).unwrap();
    let base = s.create_thread("base", "claude", None).unwrap();
    for _ in 0..100 {
        fill(&db, base, 100);
    }
    s.add_message(base, "user", "text", "seed").unwrap();
    while s.index_messages().unwrap() {}
    let run = |label: &str, drop_trigger: bool| {
        let t = s.create_thread(label, "claude", None).unwrap();
        fill(&db, t, 10_000);
        let c = raw(&db);
        let had: bool = c
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='search_mark_follows_delete')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        if drop_trigger && had {
            c.execute_batch("DROP TRIGGER search_mark_follows_delete")
                .unwrap();
        }
        c.execute_batch("PRAGMA foreign_keys=ON").unwrap();
        let t0 = Instant::now();
        let n = c.execute("DELETE FROM threads WHERE id=?1", [t]).unwrap();
        let el = t0.elapsed();
        let left: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE thread_id=?1",
                [t],
                |r| r.get(0),
            )
            .unwrap();
        eprintln!(
            "REV1142 timing {label}: trigger={} deleted={n} left={left} {:?}",
            had && !drop_trigger,
            el
        );
        assert_eq!(left, 0);
        el
    };
    let with = run("with", false);
    let without = run("without", true);
    assert!(
        with < without * 20 + std::time::Duration::from_millis(500),
        "with={with:?} without={without:?}"
    );
}
