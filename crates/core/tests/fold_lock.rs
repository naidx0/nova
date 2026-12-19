//! 1113, adopted from the PR 1110 review: a foreign writer holding the write lock briefly is waited out, and the
//! reply fold still happens.
use sequence_core::{AgentEvent, Store};
use std::time::{Duration, Instant};

fn text_rows(s: &Store, t: i64) -> Vec<String> {
    s.messages(t, 0, 10_000)
        .unwrap()
        .into_iter()
        .filter(|m| m.kind == "text")
        .map(|m| m.body)
        .collect()
}

#[test]
fn a_short_foreign_write_lock_is_waited_out_and_the_fold_happens() {
    let d = tempfile::tempdir().unwrap();
    let db = d.path().join("sequence.db");
    let s = Store::open(&db).unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    s.add_text_events(t, &["a".into(), "b".into(), "c".into()])
        .unwrap();
    let w = rusqlite::Connection::open(&db).unwrap();
    w.execute_batch(
        "BEGIN IMMEDIATE; INSERT INTO threads(title,agent,created_at,updated_at) VALUES('w','claude',1,1);",
    )
    .unwrap();
    let h = std::thread::spawn(move || {
        // wait: a real SQLite write lock held by another connection for 800 ms; the fold must wait it out on its busy timeout.
        std::thread::sleep(Duration::from_millis(800));
        w.execute_batch("COMMIT").unwrap();
    });
    let t0 = Instant::now();
    let done = AgentEvent::Done {
        summary: String::new(),
    };
    s.record_event(t, "claude", "d0", &done).unwrap();
    let took = t0.elapsed();
    h.join().unwrap();
    assert!(took < Duration::from_secs(3), "{took:?}");
    let whole = serde_json::to_string(&AgentEvent::Text {
        delta: "abc".into(),
        phase: None,
    })
    .unwrap();
    assert_eq!(text_rows(&s, t), vec![whole]);
    let last = s.messages(t, 0, 10_000).unwrap().pop().unwrap();
    assert_eq!(last.kind, "done");
}
