//! The to-do list and the edits of a real Claude Code 2.1 run (`tests/fixtures/claude/task-edit-stream.jsonl`, four lines
//! captured from one `claude -p --output-format stream-json --verbose` call and sanitized: paths and ids removed).
//! Claude Code 2.1 keeps its list with `TaskCreate` and `TaskUpdate` calls, not `TodoWrite`.
//! Step labels are the chat lane's verbs ("Wrote", "Edited"), not the raw tool names this test first matched on.
//! The `TaskUpdate` lines below are NOT captured: their shape (`taskId`, `status`) follows the tool's documented inputs.
use seq_providers::claude::map_line;
use seq_providers::AgentEvent;
use sequence_core::event::{PlanItem, PlanStatus, StepKind};
use sequence_core::sync::Mutex;
use serde_json::Value;
use std::collections::HashMap;

type State = Mutex<HashMap<String, Value>>;

fn real_lines() -> Vec<String> {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/claude/task-edit-stream.jsonl"
    );
    std::fs::read_to_string(p)
        .unwrap()
        .lines()
        .map(String::from)
        .collect()
}

fn update(id: &str, status: &str) -> String {
    format!(
        r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","name":"TaskUpdate","input":{{"taskId":"{id}","status":"{status}"}}}}]}}}}"#
    )
}

fn plans(ev: &[AgentEvent]) -> Vec<Vec<(String, PlanStatus)>> {
    ev.iter()
        .filter_map(|e| match e {
            AgentEvent::Plan { items } => {
                Some(items.iter().map(|i| (i.text.clone(), i.status)).collect())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_real_run_yields_the_plan_as_it_grows_and_the_edits_with_their_patch() {
    let st = State::default();
    let ev: Vec<AgentEvent> = real_lines().iter().flat_map(|l| map_line(l, &st)).collect();
    use PlanStatus::Pending;
    assert_eq!(
        plans(&ev),
        vec![
            vec![("Create file".to_string(), Pending)],
            vec![
                ("Create file".to_string(), Pending),
                ("Edit file".to_string(), Pending)
            ],
        ],
        "one whole-list plan event per TaskCreate"
    );
    // The write: a step with the new lines, and the artifact event that already existed.
    let write = ev.iter().find_map(|e| match e {
        AgentEvent::Step {
            label,
            target,
            added,
            removed,
            patch,
            kind: StepKind::Edit,
            ..
        } if label == "Wrote" => Some((target.clone(), *added, *removed, patch.clone())),
        _ => None,
    });
    assert_eq!(
        write,
        Some((
            "/work/hello.txt".into(),
            Some(2),
            Some(0),
            Some("+hi\n+there\n".into())
        ))
    );
    // The edit: the shared second line is context, only the changed line counts.
    let edit = ev.iter().find_map(|e| match e {
        AgentEvent::Step {
            label,
            added,
            removed,
            patch,
            ..
        } if label == "Edited" => Some((*added, *removed, patch.clone())),
        _ => None,
    });
    assert_eq!(
        edit,
        Some((Some(1), Some(1), Some("-hi\n+hello\n there\n".into())))
    );
    assert!(
        ev.iter().any(|e| matches!(e, AgentEvent::Artifact { .. })),
        "a written file still opens the artifacts pane"
    );
}

#[test]
fn task_updates_move_items_and_delete_them() {
    let st = State::default();
    for l in real_lines().iter().filter(|l| l.contains("TaskCreate")) {
        map_line(l, &st);
    }
    let last = |l: String| plans(&map_line(&l, &st)).pop().unwrap();
    use PlanStatus::*;
    assert_eq!(
        last(update("1", "in_progress")),
        vec![
            ("Create file".to_string(), Active),
            ("Edit file".to_string(), Pending)
        ]
    );
    assert_eq!(
        last(update("1", "completed")),
        vec![
            ("Create file".to_string(), Done),
            ("Edit file".to_string(), Pending)
        ]
    );
    assert_eq!(
        last(update("#2", "in_progress")),
        vec![
            ("Create file".to_string(), Done),
            ("Edit file".to_string(), Active)
        ],
        "the id may carry a #"
    );
    assert_eq!(
        last(update("1", "deleted")),
        vec![("Edit file".to_string(), Active)]
    );
    // A new task after a delete gets the next id, never one in use.
    let create = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"TaskCreate","input":{"subject":"Ship"}}]}}"#;
    assert_eq!(last(create.into()).len(), 2);
    assert_eq!(
        last(update("3", "completed")),
        vec![
            ("Edit file".to_string(), Active),
            ("Ship".to_string(), Done)
        ]
    );
}

#[test]
fn updates_for_unknown_tasks_and_other_tools_change_nothing() {
    let st = State::default();
    // A resumed session: task 7 was created before this process started. Ignored, not guessed.
    assert!(plans(&map_line(&update("7", "completed"), &st)).is_empty());
    let bash = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"ls"}}]}}"#;
    assert!(plans(&map_line(bash, &st)).is_empty());
    // An update without a status keeps the item as it was (negative control for the status switch).
    for l in real_lines().iter().filter(|l| l.contains("TaskCreate")) {
        map_line(l, &st);
    }
    let rename = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"TaskUpdate","input":{"taskId":"1","subject":"Make the file"}}]}}"#;
    assert_eq!(
        plans(&map_line(rename, &st)).pop().unwrap()[0],
        ("Make the file".to_string(), PlanStatus::Pending)
    );
}

#[test]
fn the_claude_code_plan_item_type_is_the_core_one() {
    // The UI reads `{"type":"plan","items":[{"text","status"}]}`; the same shape comes from TodoWrite and from tasks.
    let st = State::default();
    let ev = map_line(&real_lines()[1], &st);
    let plan = ev
        .iter()
        .find(|e| matches!(e, AgentEvent::Plan { .. }))
        .unwrap();
    let j = serde_json::to_value(plan).unwrap();
    assert_eq!(j["type"], "plan");
    assert_eq!(
        j["items"][0],
        serde_json::json!({"text":"Create file","status":"pending"})
    );
    let _ = PlanItem {
        text: String::new(),
        status: PlanStatus::Done,
    };
}
