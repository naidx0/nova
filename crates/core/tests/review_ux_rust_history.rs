//! Adversarial review of the ux-int wave (13c0a57..ux-int): what the next turn's prompt carries. FAILS on c1218bf.
use sequence_core::context::pack;
use sequence_core::event::{edit_patch, PlanItem, PlanStatus};
use sequence_core::{AgentEvent, StepKind, StepStatus, Store};

/// Every event the pump sees is stored as a message (live.rs pump_events -> record_event), and run_agent packs
/// `messages(thread, 0, 500)` into the next prompt as `agent: <event json>` lines (lib.rs:473, context.rs:97).
/// This wave added `patch` (up to 6000 bytes, on BOTH the running and the done step of every edit) and a whole-list
/// `plan` row per TaskCreate/TaskUpdate, so workbench data now fills the 24k-token history budget of every later turn
/// and pushes the conversation itself out. A patch is for the workbench, not for the model.
#[test]
fn the_next_turn_does_not_resend_edit_patches_as_history() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("t", "claude", None).unwrap();
    s.add_message(t, "user", "text", "rename the config keys")
        .unwrap();
    let old: String = (0..80)
        .map(|i| format!("key_{i} = old value {i}\n"))
        .collect();
    let new: String = (0..80)
        .map(|i| format!("key_{i} = new value {i}\n"))
        .collect();
    let input = serde_json::json!({"file_path": "conf.toml", "old_string": old, "new_string": new});
    let (patch, added, removed) = edit_patch("Edit", &input).unwrap();
    for status in [StepStatus::Running, StepStatus::Done] {
        s.record_event(
            t,
            "claude",
            "d1",
            &AgentEvent::Step {
                place: None,
                kind: StepKind::Edit,
                label: "Edited".into(),
                target: "conf.toml".into(),
                status,
                id: None,
                detail: None,
                added: Some(added),
                removed: Some(removed),
                patch: Some(patch.clone()),
                exit_code: None,
                output_hash: None,
                duration_ms: None,
                output: None,
                output_bytes: None,
                tool: None,
                result: None,
            },
        )
        .unwrap();
    }
    s.record_event(
        t,
        "claude",
        "d1",
        &AgentEvent::Plan {
            items: vec![PlanItem {
                text: "Rename keys".into(),
                status: PlanStatus::Done,
            }],
        },
    )
    .unwrap();
    s.add_message(t, "agent", "text", "Renamed all 80 keys.")
        .unwrap();
    let hist = s.messages(t, 0, 500).unwrap();
    let p = pack(&[], &hist, "now update the docs", 24_000);
    assert!(
        !p.prompt.contains("\"patch\""),
        "the next prompt carries {} bytes of history, patches included ({} tokens total)",
        p.prompt.len(),
        p.tokens
    );
}
