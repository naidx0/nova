use sequence_core::approval::{ApprovalHub, Decision, Mode};
use sequence_core::asks::label_for;
use serde_json::json;

#[test]
fn sequence_approval_labels_are_plain_and_never_the_acp_other_kind() {
    assert_eq!(
        label_for("mcp__seq__thread_child", &json!({"goal": "tree drawing"})),
        "Opened a sub-thread: tree drawing"
    );
    assert_eq!(
        label_for("mcp__seq__settings_read", &json!({})),
        "Read the settings"
    );
    assert_eq!(
        label_for("other", &json!({"title": "deploy the site"})),
        "deploy the site"
    );
    assert_eq!(label_for("other", &json!({})), "Allow this action?");
    assert!(!label_for("other", &json!({})).contains("other"));
}

/// An ACP agent's ask whose kind is `edit` or `execute` must not be labelled with the bare kind (the card and the
/// sidebar's Recent reading "edit", "execute"). The agent's own title names the call.
#[test]
fn an_acp_kind_never_labels_an_ask() {
    for kind in [
        "read",
        "edit",
        "delete",
        "move",
        "search",
        "execute",
        "think",
        "fetch",
        "switchmode",
    ] {
        let got = label_for(
            kind,
            &json!({"title": "Change the launch page", "paths": []}),
        );
        assert_eq!(got, "Change the launch page", "{kind}");
    }
    let bare = label_for("edit", &json!({"paths": []}));
    assert_ne!(bare, "edit", "no title: never the bare kind");
    assert_eq!(
        label_for("edit", &json!({"file_path": "src/a.rs"})),
        "Edit src/a.rs"
    );
}

/// Opening an empty sub-thread is Nova's own bookkeeping, not an action on the person's files: Auto lets it through
/// without a card. What the child later does is judged on its own run.
#[tokio::test]
async fn opening_a_subthread_does_not_ask_in_auto() {
    let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
    hub.set_run_mode("t1-claude-1", Mode::Auto);
    let got = hub
        .request(
            "t1-claude-1",
            "mcp__seq__thread_child",
            json!({"goal": "tree drawing"}),
        )
        .await;
    assert_eq!(got, Decision::Allow);
    assert!(asks.try_recv().is_err(), "no card was asked");
}

/// A form elicitation's card says what is asked (an ACP agent's message, or "<connector>: <message>" for a connector's
/// server), never the bare tool name: the card's fields alone do not say who asks or why.
#[test]
fn an_elicitation_is_labelled_by_its_message() {
    let input = json!({"message": "Tracker: Which project?", "questions": [{"id": "project", "question": "Project"}]});
    assert_eq!(label_for("elicitation", &input), "Tracker: Which project?");
    let long = json!({"message": "x".repeat(500), "questions": []});
    assert_eq!(label_for("elicitation", &long).chars().count(), 200);
    assert_ne!(
        label_for("elicitation", &json!({"questions": []})),
        "elicitation"
    );
}
