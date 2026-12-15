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

/// What one sweep of a 1,000-row backlog spread over four threads costs, in SQLite steps per row: a count, which no
/// other job on the machine stretches the way it stretches the clock. The per-row sweep it replaced read the chain's
/// tail, the newest clock of every device and the thread's fields again for every row, each a statement prepared anew;
/// the batched one reads them once a sweep and once a thread, through cached statements (whose preparing the count does
/// not see, so the clock gap, 79 ms to 25 ms here, is wider than the step gap).
#[test]
fn a_backlog_sweep_costs_a_fixed_number_of_steps_a_row() {
    const ROWS: i64 = 1_000;
    let mut s = Store::memory_db().unwrap();
    let threads: Vec<i64> = (0..4)
        .map(|i| {
            s.create_thread(&format!("Backlog {i}"), "claude", None)
                .unwrap()
        })
        .collect();
    let device = s.mem_device().unwrap();
    s.mem_ops_since(&device, 0).unwrap();
    for i in 0..ROWS {
        let role = if i % 2 == 0 { "user" } else { "agent" };
        s.conn
            .execute(
                "INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?1,?2,'text',?3,?4)",
                rusqlite::params![threads[(i % 4) as usize], role, format!("line {i}"), 1_000_000 + i],
            )
            .unwrap();
    }
    s.conn.execute_batch("DELETE FROM sync_msg_uid").unwrap();
    let logged = |s: &Store| -> i64 {
        s.conn
            .query_row("SELECT count(*) FROM mem_ops WHERE kind='msg'", [], |r| {
                r.get(0)
            })
            .unwrap()
    };
    let at = std::time::Instant::now();
    let steps = s.count_steps().unwrap();
    super::msg_pending(&s.conn).unwrap();
    let (n, took) = (steps.get(), at.elapsed());
    drop(steps);
    assert_eq!(logged(&s), ROWS, "the sweep logged the whole backlog");
    let per_row = n / ROWS as u64;
    println!("sweep of {ROWS} rows: {n} steps, {per_row} a row, {took:?}");
    assert!(per_row > 0, "the count counts");
    assert!(
        per_row < CEILING,
        "the sweep took {per_row} steps a row (ceiling {CEILING})"
    );
}

/// Steps a row the backlog sweep may take: between the batched sweep's 218 and the per-row sweep's 303 it replaced (the
/// test above, run on each).
const CEILING: u64 = 260;

/// Reading the vector would itself flush the reply and hide a missed wake on an idle link.
#[test]
fn a_finished_run_offers_its_reply_without_a_second_prompt() {
    use crate::AgentEvent;
    let mut s = Store::memory_db().unwrap();
    let t = s.create_thread("Scout", "claude", None).unwrap();
    let device = s.mem_device().unwrap();
    s.add_run_message("r", t, "user", "text", "plan").unwrap();
    let after = s.mem_vector().unwrap()[&device];
    let heard = std::sync::Arc::new(AtomicUsize::new(0));
    let h = heard.clone();
    s.on_mem_ops(move || {
        h.fetch_add(1, SeqCst);
    })
    .unwrap();
    s.add_run_text_events("r", t, &["ship ".into(), "first".into()])
        .unwrap();
    assert_eq!(heard.load(SeqCst), 0, "no partial reply");
    let done = AgentEvent::Done {
        summary: "ok".into(),
    };
    s.record_run_event_id("r", t, "claude", "d0", &done)
        .unwrap();
    assert_eq!(heard.load(SeqCst), 1, "the reply woke the link");
    let ops = s.mem_ops_since(&device, after).unwrap();
    assert_eq!(ops.len(), 2, "one complete reply and its end");
    assert!(ops[0].body.contains("ship first"));
    assert!(ops[1].body.contains("done"));
}
