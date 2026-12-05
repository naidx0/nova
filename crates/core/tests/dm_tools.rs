use sequence_core::approval::{ApprovalHub, Decision, Mode};
use serde_json::{json, Value};
use std::time::Duration;

const MEMORY: &str = "mcp__seq__teammate_memory";

fn calls() -> Vec<(&'static str, Value)> {
    vec![
        ("mcp__seq__workspace", json!({"action": "chats"})),
        (
            "mcp__seq__workspace",
            json!({"action": "search", "query": "tickets"}),
        ),
        (
            MEMORY,
            json!({"action": "add", "text": "likes queued tickets first"}),
        ),
        (MEMORY, json!({"action": "list"})),
        (MEMORY, json!({"action": "remove", "id": 1})),
    ]
}

async fn within(hub: &ApprovalHub, door: bool, tool: &str, input: Value) -> Option<Decision> {
    let run = "dm-1";
    let ask = async {
        if door {
            hub.harness_request(run, tool, input).await
        } else {
            hub.request(run, tool, input).await
        }
    };
    tokio::time::timeout(Duration::from_millis(300), ask)
        .await
        .ok()
}

#[tokio::test]
async fn an_owner_attended_dm_run_reads_the_workspace_and_keeps_its_memory_in_every_mode() {
    for mode in [Mode::Ask, Mode::Auto, Mode::Skip] {
        let (hub, mut asks) = ApprovalHub::new(mode);
        hub.set_run_mode("dm-1", mode);
        for door in [false, true] {
            for (tool, input) in calls() {
                assert_eq!(
                    within(&hub, door, tool, input.clone()).await,
                    Some(Decision::Allow),
                    "{mode:?} harness={door} {tool} {input}"
                );
            }
        }
        assert!(asks.try_recv().is_err(), "{mode:?}: nobody was asked");
    }
}
