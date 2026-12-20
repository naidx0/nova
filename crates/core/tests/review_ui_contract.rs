//! Review (review/ui): contract checks the UI depends on.
//! 1. `thread_messages` (the Overview reopen) must return the newest part of a long thread.
//! 2. `billing_owner` must match the TypeScript mirror on random chats. The cases come from
//!    `node app/ui/tests/flows/review-gen-attr.mjs <file>` (TS results), passed as REVIEW_ATTR_CASES.
use sequence_core::event::AgentEvent;
use sequence_core::group::{billing_owner, ChatMember};
use sequence_core::store::Store;
use serde_json::Value;

#[test]
fn reopening_a_long_thread_keeps_its_newest_turn() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sequence.db");
    let s = Store::open(&path).unwrap();
    let raw = rusqlite::Connection::open(&path).unwrap();
    raw.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
    let t = s.create_thread("long", "codex", None).unwrap();
    // Codex streams `item/agentMessage/delta`: one stored row per delta, so a few replies pass 2000 rows.
    for turn in 0..5 {
        s.add_message(t, "user", "text", &format!("prompt {turn}"))
            .unwrap();
        for i in 0..500 {
            let ev = AgentEvent::Text {
                delta: format!("t{turn} d{i} "),
                phase: None,
            };
            s.record_event(t, "codex", "d0", &ev).unwrap();
        }
        // Changed contract (one reply rule): a reply this build streams is folded into one row once the next prompt ends
        // it. A thread this long is one an older build stored, one row per delta and no uid bound to any.
        raw.execute(
            "DELETE FROM sync_msg_uid WHERE msg_id IN (SELECT id FROM messages WHERE thread_id=?1)",
            [t],
        )
        .unwrap();
    }
    // What lib.rs `thread_messages` runs for the UI's `{ thread_id, limit: 2000 }`.
    let got = s.messages(t, 0, 2000).unwrap();
    assert_eq!(got.len(), 2000);
    let last = &got.last().unwrap().body;
    assert!(
        last.contains("t4 d499"),
        "the reopened thread ends at {last}: the newest {} rows (the latest turns) are never sent",
        5 * 501 - 2000
    );
}

#[test]
fn billing_owner_matches_the_typescript_rule_on_random_chats() {
    let Ok(path) = std::env::var("REVIEW_ATTR_CASES") else {
        eprintln!("REVIEW_ATTR_CASES not set: generate it with node app/ui/tests/flows/review-gen-attr.mjs");
        return;
    };
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut checked = 0;
    for c in &cases {
        let members: Vec<ChatMember> = serde_json::from_value(c["members"].clone()).unwrap();
        for e in c["expect"].as_array().unwrap() {
            let id = e[0].as_str().unwrap();
            let got = serde_json::to_value(billing_owner(&members, id)).unwrap();
            assert_eq!(got, e[1], "{}: member {id:?}", c["members"]);
            checked += 1;
        }
    }
    assert!(checked > 10_000, "only {checked} expectations ran");
    eprintln!("checked {checked} expectations against the TypeScript rule");
}
