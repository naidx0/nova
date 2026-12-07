//! The op-log backlog sweep (`oplog::msg_pending`) on a store with thousands of rows no op names yet: the first send
//! after them logs the whole backlog inside its own write transaction, and every other writer waits on it. The sweep
//! stays cheap, and the log it writes stays the one device sync reads: one `msg` op per row, oldest first, with the
//! same uids and bodies.
use rusqlite::Connection;
use sequence_core::Store;
use std::time::{Duration, Instant};

const BACKLOG: i64 = 7_000;

/// A store on disk with `n` messages written past it (a raw connection, as an older build or an import would): rows
/// with no uid, in two threads, the second a Pilot's DM. `bound` keeps each row's uid binding from the insert trigger
/// (pinned to a fixed value), as rows written since the last offer have; otherwise the rows are an older build's, with
/// none. A trailing streamed piece (held back until its reply folds) and an imported thread's rows (never logged) ride
/// along.
fn seeded(n: i64, bound: bool) -> (tempfile::TempDir, Store, i64, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("backlog.db");
    let s = Store::open(&path).unwrap();
    let a = s.create_thread("Backlog", "claude", None).unwrap();
    let dm = s.create_thread("Rook", "claude", None).unwrap();
    let imported = s.create_thread("Past session", "claude", None).unwrap();
    // Everything the store logs of its own goes first, so the rows below are the whole backlog.
    s.mem_ops_since(&s.mem_device().unwrap(), 0).unwrap();
    let raw = Connection::open(&path).unwrap();
    raw.execute_batch("BEGIN").unwrap();
    raw.execute(
        "INSERT OR REPLACE INTO app_kv(key,value) VALUES(?1,'rook')",
        [sequence_core::teammates::dm_thread_key(dm)],
    )
    .unwrap();
    for (t, uid) in [(a, "a"), (dm, "d")] {
        raw.execute(
            "UPDATE sync_uids SET uid=?2 WHERE kind='thread' AND local=?1",
            rusqlite::params![t.to_string(), format!("{uid:0>32}")],
        )
        .unwrap();
    }
    for i in 0..n {
        let (t, role) = match i % 3 {
            0 => (a, "user"),
            1 => (a, "agent"),
            _ => (dm, if i % 2 == 0 { "user" } else { "agent" }),
        };
        raw.execute(
            "INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,?2,'text',?3,?4)",
            rusqlite::params![t, role, format!("line {i} of the backlog"), 1_000_000 + i],
        )
        .unwrap();
        raw.execute(
            "INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,'user','text',?2,?3)",
            rusqlite::params![imported, format!("past {i}"), 1_000_000 + i],
        )
        .unwrap();
    }
    raw.execute(
        "INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,'agent','text',?2,?3)",
        rusqlite::params![
            a,
            r#"{"type":"text","text":"still streaming"}"#,
            1_000_000 + n
        ],
    )
    .unwrap();
    // Marked imported once its rows are in: an imported thread takes no new rows.
    raw.execute(
        "UPDATE threads SET imported='claude:past' WHERE id=?1",
        [imported],
    )
    .unwrap();
    if bound {
        raw.execute_batch("UPDATE sync_msg_uid SET uid=printf('%032x', msg_id)")
            .unwrap();
    } else {
        raw.execute_batch("DELETE FROM sync_msg_uid").unwrap();
    }
    raw.execute_batch("COMMIT").unwrap();
    (dir, s, a, raw)
}

/// The rows the sweep must log: every message of a thread made here, but the trailing streamed piece.
fn backlog(raw: &Connection) -> i64 {
    raw.query_row(
        "SELECT count(*) FROM messages m JOIN threads t ON t.id=m.thread_id
         WHERE t.imported IS NULL AND (m.uid IS NULL OR m.uid='') AND m.body NOT LIKE '{%'",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

/// A send's own transaction stays short when thousands of rows wait for the log: the sweep it runs no longer holds the
/// writer lock for long. On an Apple M-series laptop, 7,000 rows took 279 ms release and 535 ms debug with a fresh
/// statement and a log read for every row.
#[test]
fn a_send_after_a_large_backlog_stays_fast() {
    let (_dir, s, a, raw) = seeded(BACKLOG, false);
    assert_eq!(backlog(&raw), BACKLOG, "the rows wait for the log");
    let t = Instant::now();
    s.add_run_message("run-1", a, "user", "text", "the next prompt")
        .unwrap();
    let took = t.elapsed();
    println!("add_run_message after {BACKLOG} unlogged rows: {took:?}");
    assert_eq!(backlog(&raw), 0, "the whole backlog joined the log");
    let budget = if cfg!(debug_assertions) {
        Duration::from_millis(450)
    } else {
        Duration::from_millis(150)
    };
    assert!(
        took < budget,
        "the send held the writer for {took:?} (budget {budget:?})"
    );
}

/// The log the sweep writes is the one it always wrote: one `msg` op per row, oldest first, each with the row's uid and
/// the same body, in one unbroken chain another computer accepts. The digest was taken on the per-row sweep the
/// batched one replaced, over every field that does not hang on the clock or this machine's random device id.
#[test]
fn the_swept_log_is_the_same_op_for_op() {
    let (_dir, s, a, raw) = seeded(300, true);
    let device = s.mem_device().unwrap();
    // Read past the store: its own read of the log would sweep first.
    let before: i64 = raw
        .query_row(
            "SELECT IFNULL(max(seq),0) FROM mem_ops WHERE device=?1",
            [&device],
            |r| r.get(0),
        )
        .unwrap();
    s.add_run_message("run-1", a, "user", "text", "the next prompt")
        .unwrap();
    let ops = s.mem_ops_since(&device, 0).unwrap();
    let new: Vec<&sequence_core::memlayers::MemOp> =
        ops.iter().filter(|o| o.seq > before).collect();
    let seeded: Vec<&sequence_core::memlayers::MemOp> = new
        .iter()
        .copied()
        .filter(|o| o.kind == "msg" && o.uid.starts_with("00000000"))
        .collect();
    assert_eq!(
        seeded.len(),
        301,
        "one op per row, the streamed piece too once the send ends its reply"
    );
    assert_eq!(new.len(), 302, "and one for the send itself, after them");
    assert_eq!(new.last().unwrap().kind, "msg");
    for w in new.windows(2) {
        assert_eq!(w[1].seq, w[0].seq + 1, "one unbroken chain");
        assert_eq!(w[1].prev_hash, w[0].hash, "each op names the one before");
        assert!(w[1].hlc > w[0].hlc, "clock order is log order");
    }
    for o in &seeded {
        let row: String = raw
            .query_row(
                "SELECT uid FROM messages WHERE id=?1",
                [i64::from_str_radix(&o.uid, 16).unwrap()],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(row, o.uid, "the op carries its row's uid");
    }
    let base = seeded[0].seq;
    let mut text = String::new();
    for o in &seeded {
        text.push_str(&format!(
            "{}\n{}\n{}\n{}\n{}\n{}\n",
            o.seq - base,
            o.uid,
            o.kind,
            o.parent,
            o.body,
            o.body_hash
        ));
    }
    assert_eq!(
        sequence_core::proof::sha256_hex(text.as_bytes()),
        "8ff5d8ebad5646d6ec3d8dd231466602b95693669e685e125d3bd69231dd9ece",
        "the swept ops, field for field"
    );
    let other = tempfile::tempdir().unwrap();
    let path = other.path().join("other.db");
    Store::open(&path).unwrap().mem_apply(&ops).unwrap();
    let theirs: Vec<String> = Connection::open(&path)
        .unwrap()
        .prepare("SELECT uid FROM messages ORDER BY id")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let sent: Vec<String> = new
        .iter()
        .filter(|o| o.kind == "msg")
        .map(|o| o.uid.clone())
        .collect();
    assert_eq!(theirs, sent, "another computer takes every row, in order");
}
