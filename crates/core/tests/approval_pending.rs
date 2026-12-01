//! A question that is still waiting can be listed again (perf review W17): after the page reloads the card comes back
//! and answers the run, instead of the run waiting for ever on a card nobody can see.
use sequence_core::approval::{ApprovalHub, Decision, Mode};
use serde_json::json;
use std::time::Duration;

#[tokio::test]
async fn the_hub_lists_open_questions_with_their_run_and_forgets_an_answered_one() {
    let (hub, _asks) = ApprovalHub::new(Mode::Ask);
    let h = hub.clone();
    let asker = tokio::spawn(async move {
        h.request("t7", "Bash", json!({"command": "git push"}))
            .await
    });
    let mut listed = vec![];
    for _ in 0..100 {
        listed = hub.pending_requests();
        if !listed.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].run_id, "t7");
    assert_eq!(listed[0].tool, "Bash");
    assert_eq!(listed[0].label, "Bash: git push");
    assert!(hub.respond(&listed[0].id, Decision::Allow));
    assert_eq!(asker.await.unwrap(), Decision::Allow);
    assert!(
        hub.pending_requests().is_empty(),
        "an answered question is gone"
    );
}

#[tokio::test]
async fn a_question_whose_asker_went_away_is_not_listed() {
    let (hub, _asks) = ApprovalHub::new(Mode::Ask);
    let h = hub.clone();
    let asker = tokio::spawn(async move {
        h.request("t8", "Bash", json!({"command": "rm -rf x"}))
            .await
    });
    for _ in 0..6000 {
        if !hub.pending_requests().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        !hub.pending_requests().is_empty(),
        "the question was listed"
    );
    asker.abort();
    let _ = asker.await;
    assert!(hub.pending_requests().is_empty());
}

/// T-190: a setup's `tools` list is enforced by the hub for every agent, not left to the prompt.
#[tokio::test]
async fn a_tool_outside_the_running_setups_list_is_denied_by_name_for_claude_and_codex() {
    // Claude names its tools `Write`, `Bash`; codex's command approvals arrive as `Bash` and its patches as `Edit`.
    for (run, tool, input) in [
        (
            "claude-run",
            "Write",
            json!({"file_path": "a.txt", "content": "x"}),
        ),
        ("codex-run", "Bash", json!({"command": "ls"})),
    ] {
        // Skip would allow both, and an Always rule would too: the deny still comes first.
        let (hub, _asks) = ApprovalHub::new(Mode::Skip);
        hub.add_always(sequence_core::approval::rule_key(tool, &input));
        hub.set_run_setup_tools(run, "Reviewer", Some(vec!["Read".into(), "Grep".into()]));
        let (d, told) = hub.request_why_text(run, tool, input.clone()).await;
        assert_eq!(d, Decision::Deny, "{tool}");
        let told = told.expect("the denial names why");
        assert!(told.contains("Reviewer") && told.contains(tool), "{told}");
        assert_eq!(
            hub.harness_request(run, tool, input.clone()).await,
            Decision::Deny
        );
        assert_eq!(hub.request(run, tool, input).await, Decision::Deny);
    }
}

#[tokio::test]
async fn an_allowlisted_tool_still_goes_through_normal_approval_and_none_means_no_limit() {
    let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
    hub.set_run_setup_tools("r1", "Reviewer", Some(vec!["bash".into()]));
    let h = hub.clone();
    let asker = tokio::spawn(async move {
        h.request("r1", "Bash", json!({"command": "git push"}))
            .await
    });
    let q = asks
        .recv()
        .await
        .expect("an allowlisted tool is still asked");
    assert!(hub.respond(&q.id, Decision::Deny));
    assert_eq!(asker.await.unwrap(), Decision::Deny);
    assert!(hub.setup_tool_denial("r1", "Bash").is_none());
    // No list: today's behavior, and an empty list is no list.
    hub.set_run_setup_tools("r2", "Anyone", None);
    hub.set_run_setup_tools("r3", "Empty", Some(vec![]));
    assert!(hub.setup_tool_denial("r2", "Write").is_none());
    assert!(hub.setup_tool_denial("r3", "Write").is_none());
    // The rollback flag turns it off; a detached run forgets its list.
    hub.set_setup_tools_enforced(false);
    assert!(hub.setup_tool_denial("r1", "Write").is_none());
    hub.set_setup_tools_enforced(true);
    assert!(hub.setup_tool_denial("r1", "Write").is_some());
    hub.detach("r1");
    assert!(hub.setup_tool_denial("r1", "Write").is_none());
}
