//! A friend's run (a prompt from another person's computer) never reads without asking: a member could otherwise have the
//! host's agent read an ssh key or a CLI login file. Since full auto (Dec 4) every call of a friend's run asks, so a read
//! inside the chat's folder asks as well; the person's own runs read freely.
use sequence_core::approval::{ApprovalHub, Decision, Mode};
use serde_json::json;
use std::time::Duration;

async fn decided(hub: &ApprovalHub, tool: &str, input: serde_json::Value) -> Option<Decision> {
    tokio::time::timeout(Duration::from_millis(300), hub.request("p1", tool, input))
        .await
        .ok()
}

#[tokio::test]
async fn a_peer_run_with_no_folder_asks_for_every_read() {
    let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
    hub.set_run_peer("p1", Mode::Ask);
    assert_eq!(
        decided(&hub, "Read", json!({"file_path": "src/main.rs"})).await,
        None
    );
    assert!(asks.try_recv().is_ok());
}

#[tokio::test]
async fn your_own_runs_still_read_freely() {
    let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
    hub.set_run_mode("p1", Mode::Ask);
    assert_eq!(
        decided(&hub, "Read", json!({"file_path": "/home/me/anything"})).await,
        Some(Decision::Allow)
    );
    assert!(asks.try_recv().is_err());
}

/// A run someone else's prompt started may not message, stop or archive one of the channel's coding threads on its
/// own: the harness asks as `thread`, judged destructive, so the owner is asked in every mode, Skip included, on a card
/// naming the action and the thread.
#[tokio::test(start_paused = true)]
async fn a_peer_runs_thread_write_asks_the_owner_in_every_mode_naming_the_thread() {
    for mode in [Mode::Ask, Mode::Auto, Mode::Skip] {
        let (hub, mut asks) = ApprovalHub::new(mode);
        hub.set_run_peer("p1", mode);
        for (input, label) in [
            (
                json!({"action": "message", "thread_id": 4, "title": "Fix login", "prompt": "ship it"}),
                "Message thread \"Fix login\": ship it",
            ),
            (
                json!({"action": "stop", "thread_id": 5, "title": "Build"}),
                "Stop thread \"Build\"",
            ),
            (
                json!({"action": "archive", "thread_id": 6, "title": "Old notes", "archived": true}),
                "Archive thread \"Old notes\"",
            ),
            (
                json!({"action": "archive", "thread_id": 6, "title": "Old notes", "archived": false}),
                "Restore thread \"Old notes\"",
            ),
            (
                json!({"action": "handoff", "thread_id": 4, "title": "Fix login", "prompt": "check the logs"}),
                "Hand off to thread \"Fix login\": check the logs",
            ),
            (
                json!({"action": "delegate", "title": "Tree", "prompt": "draw a tree"}),
                "Start thread \"Tree\": draw a tree",
            ),
            // The folder the work goes to, whenever it has one.
            (
                json!({"action": "delegate", "title": "Tree", "prompt": "draw a tree", "folder": "/home/me/.ssh"}),
                "Start thread \"Tree\" in /home/me/.ssh: draw a tree",
            ),
            (
                json!({"action": "handoff", "thread_id": 4, "title": "Fix login", "prompt": "check the logs", "folder": "/w/site"}),
                "Hand off to thread \"Fix login\" in /w/site: check the logs",
            ),
            (
                json!({"action": "merge", "thread_id": 4, "title": "Fix login"}),
                "Merge thread \"Fix login\"",
            ),
            (
                json!({"action": "rename", "thread_id": 4, "title": "Fix login", "prompt": "Fix the login redirect"}),
                "Rename thread \"Fix login\": Fix the login redirect",
            ),
            (
                json!({"action": "settle", "thread_id": 4, "title": "Fix login"}),
                "Settle thread \"Fix login\"",
            ),
        ] {
            assert_eq!(
                decided(&hub, "thread", input).await,
                None,
                "{mode:?}: asked, not allowed"
            );
            let q = asks.try_recv().expect("the owner was asked");
            assert_eq!((q.tool.as_str(), q.label.as_str()), ("thread", label));
        }
    }
}

/// The agent CLI's own check of a write the harness asks the owner about itself lets a peer run through (one card, the
/// harness's named one); the same check of a read, and of the owner's own run, asks as before.
#[tokio::test(start_paused = true)]
async fn the_cli_check_of_a_write_the_harness_asks_about_lets_only_a_peer_run_through() {
    let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
    let write = [
        (
            "mcp__seq__thread",
            json!({"action": "message", "thread_id": 4, "prompt": "ship it"}),
        ),
        (
            "mcp__seq__thread",
            json!({"action": "stop", "thread_id": 4}),
        ),
        (
            "mcp__seq__thread",
            json!({"action": "archive", "thread_id": 4}),
        ),
        (
            "mcp__seq__thread",
            json!({"action": "rename", "title": "Drone RL benchmark"}),
        ),
        (
            "mcp__seq__thread",
            json!({"action": "settle", "thread_id": 4}),
        ),
        (
            "mcp__seq__thread_message",
            json!({"thread_id": 4, "prompt": "ship it"}),
        ),
        ("mcp__seq__thread_archive", json!({"thread_id": 4})),
        (
            "mcp__seq__handoff",
            json!({"to": 4, "stage": "s", "body": "b"}),
        ),
        (
            "mcp__seq__delegate",
            json!({"agent": "claude", "prompt": "draw a tree"}),
        ),
        (
            "mcp__seq__worktree",
            json!({"action": "commit", "thread_id": 4, "message": "m"}),
        ),
        (
            "mcp__seq__worktree",
            json!({"action": "merge", "thread_id": 4}),
        ),
        (
            "mcp__seq__worktree",
            json!({"action": "discard", "thread_id": 4}),
        ),
    ];
    for mode in [Mode::Ask, Mode::Auto] {
        hub.set_run_peer("p1", mode);
        for (tool, input) in write.iter().cloned() {
            assert_eq!(
                decided(&hub, tool, input.clone()).await,
                Some(Decision::Allow),
                "{mode:?} {tool} {input}"
            );
        }
        assert!(asks.try_recv().is_err(), "{mode:?}: a CLI card for a write");
        for (tool, input) in [
            (
                "mcp__seq__thread",
                json!({"action": "read", "thread_id": 4}),
            ),
            (
                "mcp__seq__worktree",
                json!({"action": "diff", "thread_id": 4}),
            ),
        ] {
            assert_eq!(decided(&hub, tool, input).await, None, "{mode:?} {tool}");
            assert_eq!(asks.try_recv().expect("asked").tool, tool);
        }
        // Changed contract (Dec 4, full auto): the owner's own run asks nothing.
        hub.set_run_mode("p1", mode);
        let (tool, input) = write[0].clone();
        assert_eq!(
            decided(&hub, tool, input).await,
            Some(Decision::Allow),
            "{mode:?}: the owner's run"
        );
        assert!(asks.try_recv().is_err(), "{mode:?}: the owner's run");
    }
}
