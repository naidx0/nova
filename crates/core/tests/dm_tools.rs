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

#[tokio::test]
async fn a_run_nobody_is_at_keeps_its_floor_for_the_teammates_memory() {
    let (hub, _asks) = ApprovalHub::new(Mode::Ask);
    hub.set_run_declining("dm-1", Mode::Ask);
    for door in [false, true] {
        assert_eq!(
            within(&hub, door, MEMORY, json!({"action": "add", "text": "x"})).await,
            Some(Decision::Deny),
            "an unattended run is refused at once (harness={door})"
        );
    }
    let (peer, _asks) = ApprovalHub::new(Mode::Ask);
    peer.set_run_peer("dm-1", Mode::Auto);
    peer.set_run_root("dm-1", "/work/site".into());
    assert_eq!(
        within(&peer, false, MEMORY, json!({"action": "add", "text": "x"})).await,
        None,
        "a peer's prompt waits for the owner"
    );
}

#[tokio::test]
async fn a_refusal_of_the_floor_says_why_in_plain_words() {
    let (hub, _asks) = ApprovalHub::new(Mode::Skip);
    hub.set_run_peer("dm-1", Mode::Skip);
    let (d, told) = hub
        .request_why_text("dm-1", "mcp__seq__memory", json!({"action": "write"}))
        .await;
    assert_eq!(d, Decision::Deny);
    // W3: the typed refusal message names who is not at the run and what it may still do.
    let told = told.expect("the refusal names its reason");
    assert!(told.contains("Nobody is at this run"), "{told}");
    assert!(told.contains("did not run"), "{told}");
}
