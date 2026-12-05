//! Adversarial review of the ux-int wave (13c0a57..ux-int), seq-providers. These tests FAIL on ux-int at c1218bf.
use seq_providers::claude::map_line;
use seq_providers::models::claude_context;
use seq_providers::AgentEvent;
use sequence_core::event::PlanStatus;
use sequence_core::sync::Mutex;
use serde_json::{json, Value};
use std::collections::HashMap;

/// models.rs claude_context(): the minor version is "the next dash part", so a dated id without a minor
/// (`claude-opus-4-20250514`, Opus 4) reads as Opus 4.20250514 >= 4.7 and gets a 1M window. Opus 4 has 200k:
/// the context popover then shows a fifth of the real fill. Control: the dated 4.1 id is right.
#[test]
fn a_dated_model_id_is_not_read_as_a_minor_version() {
    assert_eq!(claude_context("claude-opus-4-1-20250805", "x"), 200_000);
    assert_eq!(
        claude_context("claude-opus-4-20250514", "claude-opus-4-20250514"),
        200_000
    );
}

fn assistant(id: &str, name: &str, input: Value) -> String {
    json!({"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":id,"name":name,"input":input}]}})
        .to_string()
}
fn result(id: &str, text: &str) -> String {
    json!({"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":id,"content":text}]}})
        .to_string()
}

/// claude.rs fold_tasks(): a new task's id is guessed as max(live ids)+1. Claude Code numbers tasks from a high-water
/// mark and says so in the tool_result ("Task #4 created successfully"), so after the newest task is deleted the guess
/// reuses an id: the next TaskUpdate for the real id is ignored and the plan freezes. The tool_result carries the id;
/// the mapper never reads it.
#[test]
fn a_task_created_after_a_delete_is_found_by_its_real_id() {
    let st = Mutex::new(HashMap::new());
    let mut evs: Vec<AgentEvent> = vec![];
    let mut feed = |l: String| evs.extend(map_line(&l, &st));
    for (i, s) in ["A", "B", "C"].iter().enumerate() {
        let id = format!("toolu_c{i}");
        feed(assistant(
            &id,
            "TaskCreate",
            json!({"subject": s, "description": s}),
        ));
        feed(result(
            &id,
            &format!("Task #{} created successfully: {s}", i + 1),
        ));
    }
    feed(assistant(
        "toolu_d",
        "TaskUpdate",
        json!({"taskId": "3", "status": "deleted"}),
    ));
    feed(result("toolu_d", "Updated task #3 deleted"));
    feed(assistant(
        "toolu_e",
        "TaskCreate",
        json!({"subject": "D", "description": "D"}),
    ));
    feed(result("toolu_e", "Task #4 created successfully: D"));
    feed(assistant(
        "toolu_f",
        "TaskUpdate",
        json!({"taskId": "4", "status": "completed"}),
    ));
    feed(result("toolu_f", "Updated task #4 status"));
    let last = evs
        .iter()
        .rev()
        .find_map(|e| match e {
            AgentEvent::Plan { items } => Some(
                items
                    .iter()
                    .map(|i| (i.text.clone(), i.status))
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        last.last(),
        Some(&("D".to_string(), PlanStatus::Done)),
        "{last:?}"
    );
}
