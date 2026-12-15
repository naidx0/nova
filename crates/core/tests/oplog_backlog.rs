//! The op-log backlog sweep (`oplog::msg_pending`) on a store with thousands of rows no op names yet: the first send
//! after them logs the whole backlog inside its own write transaction, and every other writer waits on it. The sweep
//! stays cheap, and the log it writes stays the one device sync reads: one `msg` op per row, oldest first, with the
//! same uids and bodies.
use rusqlite::Connection;
use sequence_core::memlayers::MemOp;
use sequence_core::proof::sha256_hex;
use sequence_core::Store;
use std::time::Instant;

const BACKLOG: i64 = 7_000;

/// A store on disk with `n` messages written past it (a raw connection, as an older build or an import would): rows
/// with no uid, in two threads, the second a Pilot's DM. `bound` keeps each row's uid binding from the insert trigger
/// (pinned to a fixed value), as rows written since the last offer have; otherwise the rows are an older build's, with
/// none. A trailing streamed piece (held back until its reply folds) and an imported thread's rows (never logged) ride
/// along.
fn seeded(n: i64, bound: bool) -> (tempfile::TempDir, Store, i64, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("backlog.db");
    let mut s = Store::open(&path).unwrap();
    // A fresh store no longer backfills threads into the log on its own; this backlog is the thread rows a sweep logs.
    s.set_auto_thread_backfill(true);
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

/// A send after thousands of rows wait for the log logs them all in its own transaction. What the sweep costs is
/// counted in steps (`sweep_tests`), which no other job on the machine stretches; the time here is printed only. On an
/// Apple M-series laptop, 7,000 rows took 279 ms release and 535 ms debug with a fresh statement and a log read for
/// every row.
#[test]
fn a_send_after_a_large_backlog_logs_it_all() {
    let (_dir, s, a, raw) = seeded(BACKLOG, false);
    assert_eq!(backlog(&raw), BACKLOG, "the rows wait for the log");
    let t = Instant::now();
    s.add_run_message("run-1", a, "user", "text", "the next prompt")
        .unwrap();
    println!(
        "add_run_message after {BACKLOG} unlogged rows: {:?}",
        t.elapsed()
    );
    assert_eq!(backlog(&raw), 0, "the whole backlog joined the log");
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
    let new: Vec<&MemOp> = ops.iter().filter(|o| o.seq > before).collect();
    let seeded: Vec<&MemOp> = new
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
    continues(&raw, &device, before, &new);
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
    assert_eq!(
        digest(&seeded, None),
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

/// The first op a sweep appends follows the op that ended this device's chain before it: it takes the next seq and
/// names that op's hash.
fn continues(raw: &Connection, device: &str, before: i64, new: &[&MemOp]) {
    assert!(before > 0, "the chain had ops before the sweep");
    let tail: String = raw
        .query_row(
            "SELECT hash FROM mem_ops WHERE device=?1 AND seq=?2",
            rusqlite::params![device, before],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        new[0].seq,
        before + 1,
        "the sweep's first op is the next one"
    );
    assert_eq!(
        new[0].prev_hash, tail,
        "and names the op that ended the chain"
    );
}

/// A digest of `ops` over every field that does not hang on the clock or this machine's random device id. `minted`
/// stands a uid the run made up (random) in for a fixed name, so the digest holds across runs.
fn digest(ops: &[&MemOp], minted: Option<(&str, &str)>) -> String {
    let base = ops[0].seq;
    let mut text = String::new();
    for o in ops {
        let (body, body_hash) = match minted {
            Some((uid, name)) if o.body.contains(uid) => {
                assert_eq!(
                    o.body_hash,
                    sha256_hex(o.body.as_bytes()),
                    "the op hashes its body"
                );
                let body = o.body.replace(uid, name);
                let hash = sha256_hex(body.as_bytes());
                (body, hash)
            }
            _ => (o.body.clone(), o.body_hash.clone()),
        };
        text.push_str(&format!(
            "{}\n{}\n{}\n{}\n{}\n{}\n",
            o.seq - base,
            o.uid,
            o.kind,
            o.parent,
            body,
            body_hash
        ));
    }
    sha256_hex(text.as_bytes())
}

/// The same log from a send with no run (`add_message`): no transaction of the caller's, so the sweep opens one of its
/// own (`BEGIN IMMEDIATE`). Rows of kinds other than text ride along, in a thread no op has named yet and with no
/// portable id (`sync_uids`): its first row mints one, and every row of it carries that one. The digest was taken on
/// the per-row sweep the batched one replaced (51e6a33f).
#[test]
fn the_log_a_send_with_no_run_sweeps_is_the_same_op_for_op() {
    const LOOSE: i64 = 12;
    let (_dir, s, a, raw) = seeded(300, true);
    let loose = s.create_thread("Loose", "claude", None).unwrap();
    for i in 0..LOOSE {
        let (role, kind, body) = match i % 3 {
            0 => ("agent", "step", format!(r#"{{"tool":"read","n":{i}}}"#)),
            1 => ("agent", "exit", format!("exit {i}")),
            _ => ("user", "text", format!("loose {i}")),
        };
        raw.execute(
            "INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,?2,?3,?4,?5)",
            rusqlite::params![loose, role, kind, body, 2_000_000 + i],
        )
        .unwrap();
    }
    raw.execute_batch("UPDATE sync_msg_uid SET uid=printf('%032x', msg_id)")
        .unwrap();
    let uid_of_loose = || -> Option<String> {
        raw.query_row(
            "SELECT uid FROM sync_uids WHERE kind='thread' AND local=?1",
            [loose.to_string()],
            |r| r.get(0),
        )
        .ok()
    };
    assert_eq!(
        uid_of_loose(),
        None,
        "the loose thread has no portable id yet"
    );
    let device = s.mem_device().unwrap();
    let before: i64 = raw
        .query_row(
            "SELECT IFNULL(max(seq),0) FROM mem_ops WHERE device=?1",
            [&device],
            |r| r.get(0),
        )
        .unwrap();
    s.add_message(a, "user", "text", "the next prompt").unwrap();
    let minted = uid_of_loose().expect("the sweep minted the loose thread's id");
    let ops = s.mem_ops_since(&device, 0).unwrap();
    let new: Vec<&MemOp> = ops.iter().filter(|o| o.seq > before).collect();
    let seeded: Vec<&MemOp> = new
        .iter()
        .copied()
        .filter(|o| o.kind == "msg" && o.uid.starts_with("00000000"))
        .collect();
    assert_eq!(seeded.len(), 301 + LOOSE as usize, "one op per row");
    let send = new[seeded.len()];
    assert_eq!(
        (send.kind.as_str(), send.uid.starts_with("00000000")),
        ("msg", false),
        "and one for the send itself, after them"
    );
    // The read of the log names the loose thread once the send's write is in (`thread_pending`), after it.
    assert_eq!(new.len(), seeded.len() + 2);
    assert_eq!(
        (
            new.last().unwrap().kind.as_str(),
            new.last().unwrap().uid.as_str()
        ),
        ("thread", minted.as_str())
    );
    continues(&raw, &device, before, &new);
    for w in new.windows(2) {
        assert_eq!(w[1].seq, w[0].seq + 1, "one unbroken chain");
        assert_eq!(w[1].prev_hash, w[0].hash, "each op names the one before");
        assert!(w[1].hlc > w[0].hlc, "clock order is log order");
    }
    assert_eq!(
        seeded.iter().filter(|o| o.body.contains(&minted)).count(),
        LOOSE as usize,
        "every row of the loose thread carries the one id it minted"
    );
    assert_eq!(
        digest(&seeded, Some((&minted, "loose"))),
        "1e3e5f0638073f0f4d31f18a5fc9354cb906f806d115a8550916367e3fc492bf",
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
