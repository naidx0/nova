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

/// The person's own no names the call it refused.
#[tokio::test]
async fn a_declined_approval_refusal_is_told_what_to_do() {
    let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
    hub.set_run_peer("held", Mode::Auto);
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
    hub.set_run_peer("r", Mode::Auto);
    let (d, why) = hub
        .request_why_text("r", "Bash", json!({"command": "make deploy"}))
        .await;
    assert_eq!(d, Decision::Deny);
    told(
        &why.expect("a timed out ask is said"),
        &["Bash: make deploy", "did not run", "carry on"],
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
