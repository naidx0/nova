//! Pinned notes, what a turn was given, and the plan an agent keeps (workbench data).
use sequence_core::context::pack;
use sequence_core::event::{PlanItem, PlanStatus};
use sequence_core::{AgentEvent, Store};

fn ids(v: &[(sequence_core::store::MemoryItem, &str)]) -> Vec<(String, String)> {
    v.iter()
        .map(|(m, w)| (m.key.clone(), w.to_string()))
        .collect()
}

fn seeded() -> Store {
    let s = Store::memory_db().unwrap();
    s.remember("workspace", "deploy", "deploy runs on vercel", "claude")
        .unwrap();
    s.remember("workspace", "lint", "cargo clippy before commit", "codex")
        .unwrap();
    s.remember("personal", "tone", "short answers, no filler", "claude")
        .unwrap();
    s
}

#[test]
fn pinned_notes_come_first_then_prompt_matches_then_recent() {
    let s = seeded();
    assert!(s.pin_memory("personal", "tone", true).unwrap());
    let got = ids(&s.recall_candidates("how do I deploy", 10).unwrap());
    assert_eq!(
        got,
        [("tone", "pinned"), ("deploy", "match"), ("lint", "recent")]
            .map(|(k, w)| (k.to_string(), w.to_string()))
    );
    // Negative control: nothing pinned and nothing matching is plain recency, newest first.
    let t = seeded();
    let got = ids(&t.recall_candidates("zebra", 10).unwrap());
    assert!(got.iter().all(|(_, w)| w == "recent"), "{got:?}");
    assert_eq!(got[0].0, "tone");
}

#[test]
fn the_limit_keeps_pinned_notes_over_matches() {
    let s = seeded();
    s.pin_memory("workspace", "lint", true).unwrap();
    let got = ids(&s.recall_candidates("deploy", 1).unwrap());
    assert_eq!(got, [("lint".to_string(), "pinned".to_string())]);
}

#[test]
fn pin_and_unpin_round_trip_and_unknown_notes_report_false() {
    let s = seeded();
    assert!(s.pin_memory("workspace", "deploy", true).unwrap());
    assert!(s.recall("deploy", 5).unwrap()[0].pinned);
    assert!(s.pin_memory("workspace", "deploy", false).unwrap());
    assert!(!s.recall("deploy", 5).unwrap()[0].pinned);
    assert!(!s.pin_memory("workspace", "missing", true).unwrap());
    // Rewriting a note keeps its pin: the agent updating a fact must not unpin it.
    s.pin_memory("workspace", "deploy", true).unwrap();
    s.remember("workspace", "deploy", "deploy runs on fly.io now", "codex")
        .unwrap();
    let n = &s.recall("fly", 5).unwrap()[0];
    assert!(n.pinned && n.source_agent == "codex");
}

#[test]
fn the_last_turn_recall_is_what_the_thread_was_given_and_forgotten_notes_drop_out() {
    let s = seeded();
    let t = s.create_thread("t", "claude", None).unwrap();
    assert!(s.last_recall(t).unwrap().is_empty());
    let turn = s.recall_candidates("deploy", 10).unwrap();
    let rows: Vec<(i64, &str, bool)> = turn
        .iter()
        .enumerate()
        .map(|(i, (m, w))| (m.id, *w, i < 2))
        .collect();
    s.record_recall(t, &rows).unwrap();
    let got = s.last_recall(t).unwrap();
    assert_eq!(got.len(), 3);
    assert_eq!(
        (got[0].item.key.as_str(), got[0].why.as_str(), got[0].packed),
        ("deploy", "match", true)
    );
    assert!(!got[2].packed, "the third note did not fit");
    // A newer turn replaces the answer; the first turn is not mixed in.
    std::thread::sleep(std::time::Duration::from_millis(3));
    let only = s.recall_candidates("clippy", 1).unwrap();
    s.record_recall(t, &[(only[0].0.id, only[0].1, true)])
        .unwrap();
    assert_eq!(s.last_recall(t).unwrap().len(), 1);
    // Forgetting a note removes it from the answer.
    s.forget(&only[0].0.scope, &only[0].0.key).unwrap();
    assert!(s.last_recall(t).unwrap().is_empty());
}

#[test]
fn a_database_from_before_pins_opens_and_gains_the_column() {
    let dir = std::env::temp_dir().join(format!("seq-pins-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("old.db");
    let _ = std::fs::remove_file(&path);
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch(
            "CREATE TABLE memory(id INTEGER PRIMARY KEY, scope TEXT NOT NULL, key TEXT NOT NULL, body TEXT NOT NULL,
               source_agent TEXT NOT NULL DEFAULT '', updated_at INTEGER NOT NULL, UNIQUE(scope, key));
             INSERT INTO memory(scope,key,body,source_agent,updated_at) VALUES('workspace','old','an old note','claude',1);",
        )
        .unwrap();
    }
    let s = Store::open(&path).unwrap();
    let n = s.recall("old", 5).unwrap();
    assert_eq!(n.len(), 1, "the old note is still found by full text");
    assert!(!n[0].pinned);
    assert!(s.pin_memory("workspace", "old", true).unwrap());
    drop(s);
    // Opening twice is fine (the column exists the second time).
    assert!(Store::open(&path).unwrap().recall("old", 5).unwrap()[0].pinned);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pack_reports_how_many_notes_fit_the_budget() {
    let s = Store::memory_db().unwrap();
    for i in 0..6 {
        s.remember("w", &format!("k{i}"), &"word ".repeat(10), "a")
            .unwrap();
    }
    let mem = s.recall("", 10).unwrap();
    let small = pack(&mem, &[], "hi", 200);
    let big = pack(&mem, &[], "hi", 24_000);
    assert!(
        small.memory_used < mem.len() && small.memory_used >= 1,
        "{}",
        small.memory_used
    );
    assert_eq!(big.memory_used, 6);
    assert_eq!(pack(&[], &[], "hi", 200).memory_used, 0);
}

#[test]
fn a_plan_is_stored_with_the_thread_so_a_reopened_chat_can_rebuild_it() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    let ev = AgentEvent::Plan {
        items: vec![
            PlanItem {
                text: "read".into(),
                status: PlanStatus::Done,
            },
            PlanItem {
                text: "write".into(),
                status: PlanStatus::Active,
            },
        ],
    };
    s.record_event(t, "claude", "2026-10-22", &ev).unwrap();
    let m = s.messages(t, 0, 10).unwrap();
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].kind, "plan");
    assert_eq!(serde_json::from_str::<AgentEvent>(&m[0].body).unwrap(), ev);
}
