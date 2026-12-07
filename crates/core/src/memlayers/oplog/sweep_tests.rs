//! The backlog sweep (`msg_pending`) outside a caller's transaction: it carries the chain's tail from row to row, so
//! it runs in one transaction of its own, where no other writer can append between two of its rows.
use crate::store::Store;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

/// A sweep that `add_message` or an offer runs (no transaction of the caller's) logs its rows in one commit: no other
/// process (seqd, the harness) can append to this device's chain halfway, and a backlog is one write, not one per row.
#[test]
fn a_sweep_outside_a_transaction_logs_its_backlog_in_one_commit() {
    let mut s = Store::memory_db().unwrap();
    let t = s.create_thread("Backlog", "claude", None).unwrap();
    let device = s.mem_device().unwrap();
    s.mem_ops_since(&device, 0).unwrap();
    for i in 0..50 {
        s.conn
            .execute(
                "INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,'user','text',?2,?3)",
                rusqlite::params![t, format!("line {i}"), 1_000_000 + i],
            )
            .unwrap();
    }
    s.conn.execute_batch("DELETE FROM sync_msg_uid").unwrap();
    let commits = std::sync::Arc::new(AtomicUsize::new(0));
    let c = commits.clone();
    s.on_mem_ops(move || {
        c.fetch_add(1, SeqCst);
    })
    .unwrap();
    let ops = s.mem_ops_since(&device, 0).unwrap();
    assert_eq!(ops.iter().filter(|o| o.kind == "msg").count(), 50);
    assert_eq!(commits.load(SeqCst), 1, "the backlog went in one commit");
    for w in ops.windows(2) {
        assert_eq!(w[1].prev_hash, w[0].hash, "one unbroken chain");
    }
    s.mem_ops_since(&device, 0).unwrap();
    assert_eq!(commits.load(SeqCst), 1, "nothing left: no write");
}
