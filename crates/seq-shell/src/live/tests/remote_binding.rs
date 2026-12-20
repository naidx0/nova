use super::{
    fail_remote_waiter, remote_binding_matches, remote_state_matches_outcome, RemoteSide,
    TaskResult, TaskStatus,
};
use sequence_core::store::{RemoteTask, RemoteTaskOutcome};
use tokio::sync::watch;

#[test]
fn remote_receipts_require_the_exact_peer_chat_run_and_prompt_binding() {
    let saved = RemoteTask {
        task_id: "remote-41".into(),
        thread_id: 41,
        parent_id: 1,
        agent: "codex".into(),
        title: "review".into(),
        state: "unknown".into(),
        terminal_outcome: None,
        peer_key: Some("peer-a".into()),
        chat_id: Some("chat-a".into()),
        run_id: Some("run-a".into()),
        message_id: Some("message-a".into()),
    };
    assert!(remote_binding_matches(
        &saved,
        "peer-a",
        "chat-a",
        "run-a",
        "message-a"
    ));
    assert!(!remote_binding_matches(
        &saved,
        "peer-b",
        "chat-a",
        "run-a",
        "message-a"
    ));
    assert!(!remote_binding_matches(
        &saved,
        "peer-a",
        "chat-b",
        "run-a",
        "message-a"
    ));
    assert!(!remote_binding_matches(
        &saved,
        "peer-a",
        "chat-a",
        "run-b",
        "message-a"
    ));
    assert!(!remote_binding_matches(
        &saved,
        "peer-a",
        "chat-a",
        "run-a",
        "message-b"
    ));
    let mut missing = saved;
    missing.message_id = None;
    assert!(!remote_binding_matches(
        &missing,
        "peer-a",
        "chat-a",
        "run-a",
        "message-a"
    ));
}

#[test]
fn remote_receipt_pairs_match_only_consistent_outcomes() {
    use RemoteTaskOutcome::{Completed, Failed, Stopped};
    for (state, stored, expected) in [
        ("completed", Some("completed"), Some(Completed)),
        ("failed", Some("failed"), Some(Failed)),
        ("failed", Some("stopped"), Some(Stopped)),
        ("completed", None, Some(Completed)),
        ("failed", None, Some(Failed)),
        ("completed", Some("failed"), None),
        ("completed", Some("stopped"), None),
        ("failed", Some("completed"), None),
        ("pending", Some("completed"), None),
        ("unknown", None, None),
    ] {
        for outcome in [Completed, Failed, Stopped] {
            assert_eq!(
                remote_state_matches_outcome(state, stored, outcome),
                expected == Some(outcome)
            );
        }
    }
}

#[test]
fn persisted_remote_stops_are_idempotent_only_with_matching_receipts() {
    assert!(remote_state_matches_outcome(
        "failed",
        Some("stopped"),
        RemoteTaskOutcome::Stopped
    ));
    assert!(!remote_state_matches_outcome(
        "failed",
        Some("stopped"),
        RemoteTaskOutcome::Failed
    ));
    assert!(!remote_state_matches_outcome(
        "failed",
        Some("failed"),
        RemoteTaskOutcome::Stopped
    ));
}

#[test]
fn failed_setup_persistence_still_resolves_the_local_waiter() {
    let (tx, rx) = watch::channel(TaskResult::new("remote-41", TaskStatus::Running, ""));
    let remote = RemoteSide {
        tid: 41,
        parent: 1,
        agent: "codex".into(),
        title: "review".into(),
        tx,
        binding: None,
        machine_pick: None,
    };
    fail_remote_waiter(
        &remote,
        "remote-41",
        "Could not save setup failure; unresolved after restart.",
    );
    let result = rx.borrow().clone();
    assert_eq!(result.status, TaskStatus::Failed);
    assert_eq!(result.thread_id, Some(41));
    assert!(result.result.contains("unresolved after restart"));
}
