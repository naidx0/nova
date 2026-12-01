//! Review of PR 1065, round 2: the on_wait hook as live.rs registers it (`let warm = live.sessions.pop_lru()?;`) reads
//! an empty warm pool as "owner gone", so the first wait that finds the pool empty removes the hook for good. A later
//! waiter then never closes an idle warm CLI. Own limiter, never the global one.
use sequence_core::agent_slots::{AgentSlots, Slot};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_wait_that_finds_no_warm_session_keeps_the_hook_for_the_next_wait() {
    let s = AgentSlots::new(4);
    // The app's warm pool: each idle CLI holds its slot.
    let pool: Arc<Mutex<Vec<Slot>>> = Arc::default();
    let weak = Arc::downgrade(&pool);
    // Shaped exactly like the hook in seq-shell live.rs (Live::new).
    s.on_wait(Box::new(move || {
        let pool = weak.upgrade()?;
        let Some(warm) = pool.lock().unwrap().pop() else {
            return Some(false);
        };
        drop(warm);
        Some(true)
    }));

    // 1. Four busy CLIs, no warm one: a turn waits, then runs when one ends.
    let busy: Vec<Slot> = (0..4).map(|_| s.try_acquire(2).unwrap()).collect();
    let s1 = s.clone();
    let first = tokio::spawn(async move { s1.acquire(1, 2).await });
    tokio::time::sleep(Duration::from_millis(50)).await;
    drop(busy);
    drop(
        tokio::time::timeout(Duration::from_secs(2), first)
            .await
            .unwrap()
            .unwrap(),
    );

    // 2. Four idle warm CLIs hold every slot: a new turn must close one and run.
    for _ in 0..4 {
        let slot = s.try_acquire(2).unwrap();
        pool.lock().unwrap().push(slot);
    }
    let s2 = s.clone();
    let second = tokio::spawn(async move { s2.acquire(2, 2).await });
    let got = tokio::time::timeout(Duration::from_secs(2), second).await;
    assert!(
        got.is_ok(),
        "the hook was dropped after the first wait: {} idle warm CLIs hold every slot and the turn waits",
        pool.lock().unwrap().len()
    );
}
