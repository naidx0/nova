use super::*;

#[tokio::test]
async fn revocation_rejects_new_calls_cancels_waiters_and_drains_accepted_calls() {
    let fence = Arc::new(RunFence::default());
    let lease = fence.enter().expect("active fence accepts a call");
    let wait_fence = fence.clone();
    let draining = tokio::spawn(async move { wait_fence.wait_drained().await });
    tokio::task::yield_now().await;
    assert!(
        !draining.is_finished(),
        "teardown waits for an accepted call"
    );

    fence.revoke();
    assert!(fence.enter().is_none(), "closed fence rejects new calls");
    tokio::time::timeout(
        std::time::Duration::from_millis(100),
        fence.cancellation.cancelled(),
    )
    .await
    .expect("long calls receive cancellation");
    assert!(
        !draining.is_finished(),
        "existing calls still hold the drain"
    );
    drop(lease);
    tokio::time::timeout(std::time::Duration::from_millis(100), draining)
        .await
        .expect("drain completes when the accepted call exits")
        .unwrap();
}

#[test]
fn a_revoked_run_without_thread_context_cannot_become_a_global_memory_writer() {
    let runs = Mutex::new(HashMap::from([("run-a".to_string(), 42)]));
    assert_eq!(mapped_run_thread(&runs, "run-a").unwrap(), 42);
    runs.lock().unwrap().remove("run-a");
    assert!(matches!(
        mapped_run_thread(&runs, "run-a"),
        Err(HarnessError::Failed(message)) if message.contains("unknown run")
    ));
}
