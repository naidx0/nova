//! 1103: a folded reply keeps the time it started, not the time of its last delta. Temp stores only.
use rusqlite::Connection;
use sequence_core::event::AgentEvent;
use sequence_core::Store;

fn text(d: &str) -> AgentEvent {
    AgentEvent::Text {
        delta: d.into(),
        phase: None,
    }
}

#[test]
fn a_reply_streamed_over_time_keeps_its_first_deltas_time_after_the_fold() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("sequence.db");
    let s = Store::open(&p).unwrap();
    let raw = Connection::open(&p).unwrap();
    raw.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
    for run in [false, true] {
        let t = s.create_thread("t", "claude", None).unwrap();
        s.add_message(t, "user", "text", "go").unwrap();
        for (i, part) in ["one ", "two ", "three"].iter().enumerate() {
            let id = if run {
                s.record_run_event_id("r", t, "claude", "d0", &text(part))
                    .unwrap()
            } else {
                s.record_event_id(t, "claude", "d0", &text(part)).unwrap()
            }
            .unwrap();
            // The stream spans a minute: each delta lands 30 s after the one before it.
            raw.execute(
                "UPDATE messages SET created_at=?2 WHERE id=?1",
                rusqlite::params![id, 1_000_000 + 30_000 * i as i64],
            )
            .unwrap();
        }
        let done = AgentEvent::Done {
            summary: String::new(),
        };
        if run {
            s.record_run_event_id("r", t, "claude", "d0", &done)
                .unwrap();
        } else {
            s.record_event_id(t, "claude", "d0", &done).unwrap();
        }
        let rows: Vec<(String, i64)> = raw
            .prepare("SELECT body, created_at FROM messages WHERE thread_id=?1 AND role='agent' AND kind='text'")
            .unwrap()
            .query_map([t], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        assert_eq!(rows.len(), 1, "run={run}: the reply is folded");
        assert!(rows[0].0.contains("one two three"), "run={run}: {rows:?}");
        assert_eq!(
            rows[0].1, 1_000_000,
            "run={run}: the kept row shows the first delta's time"
        );
    }
}
