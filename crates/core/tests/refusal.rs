//! The refusal table at the tool boundary (W3): every refusal kind returns one message of two
//! parts — what happened naming the refused thing, then what to do next (who can change it, where).
use sequence_core::approval::{ApprovalHub, Decision, Mode};
use sequence_core::refusal::check;
use sequence_core::workspace_policy::WorkspacePolicy;
use serde_json::json;

fn told(told: &str, names: &[&str]) {
    assert!(check(told).is_ok(), "{told}");
    for n in names {
        assert!(told.contains(n), "{told:?} names {n}");
    }
}

/// p7: a run a workspace policy caps asks before the call, and the ask nobody answered names the
/// policy's ceiling — not a bare "rejected".
#[tokio::test]
async fn a_policy_ceiling_refusal_names_the_ceiling_and_the_call() {
    let (hub, asks) = ApprovalHub::new(Mode::Skip);
    hub.set_run_workspace_policy(
        "cap",
        &WorkspacePolicy {
            highest_mode: Mode::Ask,
            ..Default::default()
        },
    );
    drop(asks);
    let (d, why) = hub
        .request_why_text("cap", "Bash", json!({"command": "make deploy"}))
        .await;
    assert_eq!(d, Decision::Deny);
    told(
        &why.expect("a policy ceiling is said"),
        &[
            "workspace policy",
            "Bash: make deploy",
            "did not run",
            "admin",
        ],
    );
}

/// The person's own no names the call it refused.
#[tokio::test]
async fn a_declined_approval_refusal_is_told_what_to_do() {
    let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
    hub.set_run_held_with_mode("held", 60_000, Mode::Auto);
    let h = hub.clone();
    let t = tokio::spawn(async move {
        h.request_why_text("held", "Bash", json!({"command": "make deploy"}))
            .await
    });
    let q = asks.recv().await.unwrap();
    assert!(hub.respond(&q.id, Decision::Deny));
    let (d, why) = t.await.unwrap();
    assert_eq!(d, Decision::Deny);
    told(
        &why.expect("a declined call is said"),
        &["did not allow", "Bash: make deploy", "carry on"],
    );
}

/// An ask nobody answered in time keeps its carry-on note, now naming the call.
#[tokio::test]
async fn a_timed_out_approval_refusal_says_how_to_carry_on() {
    let (hub, asks) = ApprovalHub::new(Mode::Ask);
    drop(asks);
    let (d, why) = hub
        .request_why_text("r", "Bash", json!({"command": "make deploy"}))
        .await;
    assert_eq!(d, Decision::Deny);
    told(
        &why.expect("a timed out ask is said"),
        &["Bash: make deploy", "did not run", "carry on"],
    );
}

/// A run that never asks (a bot's) names the limit that refused the class.
#[tokio::test]
async fn a_never_asks_refusal_names_its_limit() {
    let (hub, _asks) = ApprovalHub::new(Mode::Ask);
    hub.set_run_declining("bot", Mode::Auto);
    let (d, why) = hub
        .request_why_text("bot", "Bash", json!({"command": "make deploy"}))
        .await;
    assert_eq!(d, Decision::Deny);
    told(
        &why.expect("a declining run's limit is said"),
        &["never asks", "did not run"],
    );
}

/// A connector outside the policy's allow list names the policy and who can add it.
#[tokio::test]
async fn a_connector_allow_list_refusal_names_the_policy() {
    let (hub, _asks) = ApprovalHub::new(Mode::Skip);
    hub.set_run_workspace_policy(
        "ws",
        &WorkspacePolicy {
            highest_mode: Mode::Skip,
            allowed_connectors: Some(vec!["c-other".into()]),
            ..Default::default()
        },
    );
    let (d, why) = hub
        .request_why_text(
            "ws",
            sequence_core::connectors::APPROVAL_TOOL,
            json!({"connector": "c-slack", "tool": "send_message", "name": "Slack"}),
        )
        .await;
    assert_eq!(d, Decision::Deny);
    told(
        &why.expect("a policy refusal is said"),
        &["workspace policy", "c-slack", "admin"],
    );
}

/// A plugin outside the policy's allow list names the plugin.
#[tokio::test]
async fn a_plugin_allow_list_refusal_names_it() {
    let (hub, _asks) = ApprovalHub::new(Mode::Skip);
    hub.set_run_workspace_policy(
        "ws",
        &WorkspacePolicy {
            highest_mode: Mode::Skip,
            allowed_plugins: Some(vec!["p-other".into()]),
            ..Default::default()
        },
    );
    let (d, why) = hub
        .request_why_text(
            "ws",
            sequence_core::connectors::APPROVAL_TOOL,
            json!({"connector": "c-slack", "plugin": "p-slack", "tool": "send_message", "name": "Slack"}),
        )
        .await;
    assert_eq!(d, Decision::Deny);
    told(
        &why.expect("a policy refusal is said"),
        &["workspace policy", "p-slack", "admin"],
    );
}

/// An agent outside the policy's allow list is refused before a turn starts, with who can add it.
#[test]
fn an_agent_allow_list_refusal_names_who_can_add_it() {
    let p = WorkspacePolicy {
        allowed_agents: Some(vec!["claude".into()]),
        ..Default::default()
    };
    let m = p.agent_denial("codex").expect("codex is refused");
    told(&m, &["codex", "workspace policy", "admin"]);
}

/// A tool outside the running setup's list names the setup and the list's own tools.
#[tokio::test]
async fn a_setup_tool_refusal_names_the_list() {
    let (hub, _asks) = ApprovalHub::new(Mode::Ask);
    hub.set_run_setup_tools("kid", "reviewer", Some(vec!["Read".into(), "Write".into()]));
    let (d, why) = hub
        .request_why_text("kid", "Bash", json!({"command": "ls"}))
        .await;
    assert_eq!(d, Decision::Deny);
    told(
        &why.expect("the setup's list is said"),
        &["setup reviewer", "Bash", "Read, Write"],
    );
}

/// A read only Pilot's refusal keeps its text.
#[tokio::test]
async fn a_read_only_pilot_refusal_says_what_it_may_do() {
    let (hub, _asks) = ApprovalHub::new(Mode::Auto);
    hub.set_run_mode("cap", Mode::Auto);
    hub.set_run_pilot("cap", true, &[]);
    let (d, why) = hub
        .request_why_text(
            "cap",
            "Write",
            json!({"file_path": "a.txt", "content": "x"}),
        )
        .await;
    assert_eq!(d, Decision::Deny);
    assert_eq!(
        why.as_deref(),
        Some(sequence_core::approval::READ_ONLY_PILOT)
    );
}
