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
        h.ask_person("t7", "Bash", json!({"command": "git push"}))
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
        h.ask_person("t8", "Bash", json!({"command": "rm -rf x"}))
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
