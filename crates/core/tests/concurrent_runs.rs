//! Two agents running on one stored thread (a group chat) must not share approval sinks or stop
//! handles.
use sequence_core::approval::{ApprovalHub, Decision, Mode};
use sequence_core::runs::RunRegistry;
use sequence_core::AgentEvent;
use tokio::sync::{mpsc, oneshot};

#[test]
fn run_ids_are_unique_per_run_even_on_one_thread() {
    let r = RunRegistry::default();
    let a = r.run_id(7, "claude");
    let b = r.run_id(7, "codex");
    let c = r.run_id(7, "claude");
    assert!(a != b && a != c && b != c, "{a} {b} {c}");
    assert!(a.starts_with("t7-claude-"));
}

#[test]
fn stop_stops_the_right_run_and_finish_forgets_only_its_own() {
    let r = RunRegistry::default();
    let (a, b) = (r.run_id(1, "claude"), r.run_id(1, "codex"));
    let (ta, mut ra) = oneshot::channel();
    let (tb, mut rb) = oneshot::channel();
    r.register(&a, 1, ta);
    r.register(&b, 1, tb);
    assert!(r.stop_run(&a));
    assert!(ra.try_recv().is_ok());
    assert!(rb.try_recv().is_err(), "the other run was stopped too");
    assert!(!r.stop_run(&a), "already stopped");
    // The first run finishing does not take the second's handle with it.
    r.finish(&a);
    assert!(r.stop_run(&b));
    assert!(rb.try_recv().is_ok());
    // Thread-level stop reaches every run of that thread and no other thread.
    let (c1, d1, e2) = (r.run_id(1, "x"), r.run_id(1, "y"), r.run_id(2, "x"));
    let (t1, mut r1) = oneshot::channel();
    let (t2, mut r2) = oneshot::channel();
    let (t3, mut r3) = oneshot::channel();
    r.register(&c1, 1, t1);
    r.register(&d1, 1, t2);
    r.register(&e2, 2, t3);
    assert_eq!(r.stop_thread(1), 2);
    assert!(r1.try_recv().is_ok() && r2.try_recv().is_ok());
    assert!(r3.try_recv().is_err());
}

#[tokio::test]
async fn two_concurrent_runs_on_one_thread_get_their_own_approvals() {
    let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
    let r = RunRegistry::default();
    let (a, b) = (r.run_id(1, "claude"), r.run_id(1, "codex"));
    let (sa, mut ea) = mpsc::channel(8);
    let (sb, mut eb) = mpsc::channel(8);
    hub.attach(&a, sa);
    hub.attach(&b, sb);
    let (h1, h2) = (hub.clone(), hub.clone());
    let (a2, b2) = (a.clone(), b.clone());
    let ja = tokio::spawn(async move {
        h1.ask_person(&a2, "Bash", serde_json::json!({"command": "git push"}))
            .await
    });
    let jb = tokio::spawn(async move {
        h2.ask_person(&b2, "Bash", serde_json::json!({"command": "rm -rf x"}))
            .await
    });
    // Each approval card reaches the sink of its own run.
    let ev_a = ea.recv().await.unwrap();
    let ev_b = eb.recv().await.unwrap();
    let label = |e: &AgentEvent| match e {
        AgentEvent::Approval { label, .. } => label.clone(),
        other => panic!("{other:?}"),
    };
    assert!(label(&ev_a).contains("git push"), "{}", label(&ev_a));
    assert!(label(&ev_b).contains("rm -rf"), "{}", label(&ev_b));
    // The first run ends: detaching it leaves the second's sink in place.
    hub.detach(&a);
    let (r1, r2) = (asks.recv().await.unwrap(), asks.recv().await.unwrap());
    for q in [&r1, &r2] {
        if q.run_id == a {
            // A detached run's pending approval is denied immediately and cannot be answered later.
            assert!(!hub.respond(&q.id, Decision::Allow));
        } else {
            assert_eq!(q.run_id, b);
            assert!(hub.respond(&q.id, Decision::Allow));
        }
    }
    assert_eq!(ja.await.unwrap(), Decision::Deny);
    assert_eq!(jb.await.unwrap(), Decision::Allow);
    assert!(matches!(
        eb.recv().await,
        Some(AgentEvent::ApprovalResolved {
            decision: Decision::Allow,
            ..
        })
    ));
}
