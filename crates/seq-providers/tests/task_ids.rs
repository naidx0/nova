//! Task ids in the plan: the id is the one Claude Code reports, not one derived from the list.
use seq_providers::claude::map_line;
use seq_providers::models::claude_context;
use seq_providers::AgentEvent;
use sequence_core::event::PlanStatus;
use sequence_core::sync::Mutex;
use serde_json::{json, Value};
use std::collections::HashMap;

fn calls(blocks: Vec<(&str, &str, Value)>) -> String {
    let content: Vec<Value> = blocks
        .into_iter()
        .map(|(id, name, input)| json!({"type":"tool_use","id":id,"name":name,"input":input}))
        .collect();
    json!({"type":"assistant","message":{"role":"assistant","content":content}}).to_string()
}
fn results(blocks: Vec<(&str, Value, bool)>) -> String {
    let content: Vec<Value> = blocks
        .into_iter()
        .map(|(id, c, err)| json!({"type":"tool_result","tool_use_id":id,"content":c,"is_error":err}))
        .collect();
    json!({"type":"user","message":{"role":"user","content":content}}).to_string()
}
fn plan(evs: &[AgentEvent]) -> Option<Vec<(String, PlanStatus)>> {
    evs.iter().rev().find_map(|e| match e {
        AgentEvent::Plan { items } => {
            Some(items.iter().map(|i| (i.text.clone(), i.status)).collect())
        }
        _ => None,
    })
}

#[test]
fn two_tasks_created_in_one_message_get_their_own_ids_from_their_own_results() {
    let st = Mutex::new(HashMap::new());
    map_line(
        &calls(vec![
            ("c1", "TaskCreate", json!({"subject": "A"})),
            ("c2", "TaskCreate", json!({"subject": "B"})),
        ]),
        &st,
    );
    // Results arrive in the other order, with ids that skip (a high-water mark of 7).
    map_line(
        &results(vec![
            (
                "c2",
                json!([{"type":"text","text":"Task #9 created successfully: B"}]),
                false,
            ),
            ("c1", json!("Task #8 created successfully: A"), false),
        ]),
        &st,
    );
    let mut evs = map_line(
        &calls(vec![(
            "u1",
            "TaskUpdate",
            json!({"taskId": "9", "status": "completed"}),
        )]),
        &st,
    );
    assert_eq!(
        plan(&evs).unwrap(),
        [
            ("A".to_string(), PlanStatus::Pending),
            ("B".to_string(), PlanStatus::Done)
        ]
    );
    evs = map_line(
        &calls(vec![(
            "u2",
            "TaskUpdate",
            json!({"taskId": 8, "status": "in_progress"}),
        )]),
        &st,
    );
    assert_eq!(
        plan(&evs).unwrap()[0],
        ("A".to_string(), PlanStatus::Active)
    );
}

#[test]
fn a_task_create_that_failed_leaves_the_plan() {
    let st = Mutex::new(HashMap::new());
    map_line(
        &calls(vec![("c1", "TaskCreate", json!({"subject": "A"}))]),
        &st,
    );
    let evs = map_line(&results(vec![("c1", json!("boom"), true)]), &st);
    assert_eq!(plan(&evs).unwrap(), []);
}

#[test]
fn a_result_without_an_id_keeps_the_provisional_one() {
    let st = Mutex::new(HashMap::new());
    map_line(
        &calls(vec![("c1", "TaskCreate", json!({"subject": "A"}))]),
        &st,
    );
    map_line(&results(vec![("c1", json!("created"), false)]), &st);
    let evs = map_line(
        &calls(vec![(
            "u1",
            "TaskUpdate",
            json!({"taskId": "1", "status": "completed"}),
        )]),
        &st,
    );
    assert_eq!(plan(&evs).unwrap(), [("A".to_string(), PlanStatus::Done)]);
}

#[test]
fn a_date_in_the_minor_slot_is_not_a_minor_version() {
    for (id, want) in [
        ("claude-opus-4-1-20250805", 200_000),
        ("claude-opus-4-20250514", 200_000),
        ("claude-sonnet-4-20250514", 200_000),
        ("claude-sonnet-4-5-20250929", 200_000),
        ("claude-opus-4-7", 1_000_000),
        ("claude-opus-4-7-20261001", 1_000_000),
        ("claude-opus-4-10", 1_000_000),
        ("claude-sonnet-5", 1_000_000),
        ("claude-haiku-5-5", 1_000_000),
    ] {
        assert_eq!(claude_context(id, "x"), want, "{id}");
    }
}
