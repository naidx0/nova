//! An approval nobody answers must not stop a walk-away run for good (docs/plans/PLAN-agent-loop.md, slice 3: "held
//! approvals so questions time out to deny"). The bound already exists as the held run (`ApprovalHub::set_run_held`, wave
//! 35, the routines): these pin it through the public API and the store, as a walk-away run will use it, and pin that a
//! run without a hold is unchanged. Short real durations: tokio's `test-util` is not in this crate's dev-dependencies.
use sequence_core::approval::{ApprovalHub, Decision, Mode};
use sequence_core::{AgentEvent, Store};
use serde_json::json;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

const DAY: &str = "2026-10-26";
/// Far longer than any hold below: a wait that should end and does not fails instead of hanging the suite.
const GUARD: Duration = Duration::from_secs(5);

fn push() -> serde_json::Value {
    json!({ "command": "git push" })
}

/// A thread, its run id and its chat stream, attached as a run's chat is.
fn run(s: &Store, hub: &ApprovalHub) -> (i64, String, mpsc::Receiver<AgentEvent>) {
    let th = s
        .create_thread_as("Walk-away brief", "claude", None, "automation", None)
        .unwrap();
    let id = format!("t{th}");
    let (tx, rx) = mpsc::channel(16);
    hub.attach(&id, tx);
    (th, id, rx)
}

/// Store what the run's chat received, as the runner stores a run's events.
fn record(s: &Store, th: i64, chat: &mut mpsc::Receiver<AgentEvent>) {
    while let Ok(ev) = chat.try_recv() {
        s.record_event(th, "claude", DAY, &ev).unwrap();
    }
}

#[tokio::test]
async fn a_held_question_nobody_answers_is_denied_after_its_hold_and_audited_like_any_deny() {
    let s = Store::memory_db().unwrap();
    // The card's listener is there (as in the app), so the question is asked; nobody answers it.
    let (hub, _asks) = ApprovalHub::new(Mode::Auto);
    let (th, id, mut chat) = run(&s, &hub);
    hub.set_run_held(&id, 50);
    let started = Instant::now();
    let d = tokio::time::timeout(GUARD, hub.request(&id, "Bash", push()))
        .await
        .expect("the hold ends the wait");
    assert_eq!(d, Decision::Deny);
    assert!(
        started.elapsed() >= Duration::from_millis(50),
        "not before the hold"
    );
    assert!(hub.pending_ids().is_empty(), "the question is closed");
    record(&s, th, &mut chat);
    let audit = s.audit(10).unwrap();
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].thread_id, th);
    assert_eq!(audit[0].label, "Bash: git push");
    assert_eq!(audit[0].decision.as_deref(), Some("deny"));
}

#[tokio::test]
async fn an_answer_before_the_hold_runs_out_wins() {
    let s = Store::memory_db().unwrap();
    let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
    let (th, id, mut chat) = run(&s, &hub);
    hub.set_run_held(&id, 60_000);
    let h = hub.clone();
    let rid = id.clone();
    let call = tokio::spawn(async move { h.request(&rid, "Bash", push()).await });
    let q = asks.recv().await.unwrap();
    assert!(hub.respond(&q.id, Decision::Allow));
    let d = tokio::time::timeout(GUARD, call).await.unwrap().unwrap();
    assert_eq!(d, Decision::Allow);
    record(&s, th, &mut chat);
    assert_eq!(s.audit(10).unwrap()[0].decision.as_deref(), Some("allow"));
}

/// Negative control: a run with no hold (here an unattended one, Ask with no hold) still waits for whoever answers its
/// card, well past the hold above, and the answer is what counts. Nothing changed for existing callers.
#[tokio::test]
async fn with_no_hold_a_question_still_waits_for_its_answer() {
    let s = Store::memory_db().unwrap();
    let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
    let (th, id, mut chat) = run(&s, &hub);
    hub.set_run_unattended(&id);
    assert!(!hub.is_held(&id));
    let h = hub.clone();
    let rid = id.clone();
    let call = tokio::spawn(async move { h.request(&rid, "Bash", push()).await });
    let q = asks.recv().await.unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(!call.is_finished(), "nothing denied it on a timer");
    assert!(hub.pending_ids().contains(&q.id));
    assert!(hub.respond(&q.id, Decision::Allow));
    let d = tokio::time::timeout(GUARD, call).await.unwrap().unwrap();
    assert_eq!(d, Decision::Allow);
    record(&s, th, &mut chat);
    assert_eq!(s.audit(10).unwrap()[0].decision.as_deref(), Some("allow"));
}

/// A question whose asker went away (Stop, the run ended) leaves nothing behind.
#[tokio::test]
async fn a_dropped_question_leaves_no_pending_id_and_no_asking_mark() {
    let (hub, _asks) = ApprovalHub::new(Mode::Ask);
    let h = hub.clone();
    let asked = tokio::time::timeout(
        std::time::Duration::from_millis(100),
        h.request("r1", "Bash", serde_json::json!({"command": "git fetch"})),
    )
    .await;
    assert!(asked.is_err(), "nobody answered, the wait was dropped");
    assert!(
        hub.pending_ids().is_empty(),
        "no pending id: {:?}",
        hub.pending_ids()
    );
}

/// AGENTS rule 5 (fail closed): when the UI ask channel AND every attached chat/ancestor sink are
/// closed, an approval must deny immediately instead of hanging forever waiting for an answer.
#[tokio::test]
async fn an_unreachable_ui_with_closed_chat_sinks_fails_closed_at_once() {
    let (hub, asks) = ApprovalHub::new(Mode::Ask);
    drop(asks);
    let (tx, rx) = mpsc::channel(4);
    drop(rx);
    hub.attach("parent", tx);
    hub.set_run_mode("parent", Mode::Ask);
    hub.inherit_run("parent", "child");
    let (ctx, crx) = mpsc::channel(4);
    drop(crx);
    hub.attach("child", ctx);

    for run_id in ["parent", "child"] {
        let (d, why) = tokio::time::timeout(
            Duration::from_secs(2),
            hub.request_why(run_id, "Bash", push()),
        )
        .await
        .unwrap_or_else(|_| panic!("{run_id}: hung when UI and sinks were closed"));
        assert_eq!(d, Decision::Deny, "{run_id}");
        assert!(why.is_some(), "{run_id}: refusal explains why");
    }
    assert!(hub.pending_ids().is_empty(), "nothing left pending");
}

/// Computer use is forbidden for runs nobody is attending (Held, Declining, Unattended) even in
/// Skip, matching `request_tools` and `request_control`. Attended runs in Skip still allow it.
#[tokio::test]
async fn held_and_declining_runs_in_skip_still_refuse_computer_use() {
    let (hub, _asks) = ApprovalHub::new(Mode::Skip);
    hub.set_run_held_with_mode("held-skip", 5_000, Mode::Skip);
    hub.set_run_declining("declining-skip", Mode::Skip);
    hub.set_run_mode("attended-skip", Mode::Skip);
    let click = json!({"action": "click", "target": {"app": "Notepad"}});
    let want_why = sequence_core::refusal::Refusal::ModeForbids(
        sequence_core::refusal::Forbidden::ComputerUse,
    )
    .message();

    for run_id in ["held-skip", "declining-skip"] {
        for tool in ["computer", "mcp__seq__computer"] {
            let (d, why) = hub.request_why(run_id, tool, click.clone()).await;
            assert_eq!(d, Decision::Deny, "{run_id} {tool}");
            assert_eq!(why.as_deref(), Some(want_why.as_str()), "{run_id} {tool}");
        }
    }
    assert_eq!(
        hub.request("attended-skip", "computer", click).await,
        Decision::Allow,
        "positive control: attended Skip still allows computer use"
    );
}

/// With the "install" guardrail on, a compound command that combines a delete with a package install
/// (`rm -rf node_modules && npm install`) classifies as Destructive: Auto asks it, and Skip (full autonomy, which never
/// asks) runs it. Changed contract: the guardrail used to hold it under Skip too.
#[tokio::test]
async fn install_guard_word_and_a_compound_destructive_install_ask_in_auto_and_run_under_skip() {
    let compound = || json!({ "command": "rm -rf node_modules && npm install left-pad" });
    let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
    hub.set_run_mode("cap", Mode::Auto);
    hub.set_run_pilot("cap", false, &["install".into()]);
    let h = hub.clone();
    let call = tokio::spawn(async move { h.request("cap", "Bash", compound()).await });
    let q = tokio::time::timeout(Duration::from_secs(2), asks.recv())
        .await
        .expect("a compound destructive install asks in Auto")
        .unwrap();
    assert!(hub.respond(&q.id, Decision::Deny));
    assert_eq!(call.await.unwrap(), Decision::Deny);
    let (hub, _asks) = ApprovalHub::new(Mode::Skip);
    hub.set_run_mode("cap", Mode::Skip);
    hub.set_run_pilot("cap", false, &["install".into()]);
    assert_eq!(
        hub.request("cap", "Bash", compound()).await,
        Decision::Allow
    );
    assert_eq!(
        hub.request("cap", "Bash", json!({ "command": "rm -rf build" }))
            .await,
        Decision::Allow
    );
}
