//! Reviewer cases for PR 1065 (concurrency and contract). Each uses its own limiter, never the global one.
use sequence_core::agent_slots::{AgentSlots, Slot, MIN_CAP};
use sequence_core::threadtools::MAX_DEPTH;
use std::any::Any;
use std::sync::Arc;
use std::time::Duration;

const LEAF: u32 = MAX_DEPTH as u32;

/// A tree as the harness grows it: a lead holds its slot while 3 children run, each holding while 2 grandchildren run.
/// `depth_of(d)` is the depth the CLI at real depth `d` asks the limiter for.
async fn tree(s: Arc<AgentSlots>, id: i64, depth_of: fn(u32) -> u32) {
    let _lead = s.acquire(id, depth_of(0)).await;
    let mut kids = vec![];
    for c in 0..3 {
        let s = s.clone();
        kids.push(tokio::spawn(async move {
            let _child = s.acquire(id * 10 + c, depth_of(1)).await;
            tokio::time::sleep(Duration::from_millis(5)).await;
            let mut gk = vec![];
            for g in 0..2 {
                let s = s.clone();
                gk.push(tokio::spawn(async move {
                    let _gc = s.acquire(id * 100 + c * 10 + g, depth_of(2)).await;
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }));
            }
            for h in gk {
                h.await.unwrap();
            }
        }));
    }
    for h in kids {
        h.await.unwrap();
    }
}

async fn trees_finish(cap: usize, n: i64, depth_of: fn(u32) -> u32) -> bool {
    let s = AgentSlots::new(cap);
    let all: Vec<_> = (1..=n)
        .map(|i| tokio::spawn(tree(s.clone(), i, depth_of)))
        .collect();
    tokio::time::timeout(Duration::from_secs(3), async {
        for h in all {
            h.await.unwrap();
        }
    })
    .await
    .is_ok()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn r1_trees_at_their_real_depths_never_deadlock_at_the_minimum_cap() {
    assert_eq!(MIN_CAP, 4);
    for n in [1, 3, 6] {
        assert!(
            trees_finish(MIN_CAP, n, |d| d).await,
            "{n} trees deadlocked"
        );
    }
}

/// `seqd brief` (daemon/src/brief.rs) opened every CLI through `seq_providers::open` with no slot in keepalive, so each
/// asked at the leaf depth and the lead plus 3 helpers held all 4 slots. It now takes the lead's slot at depth 0 and each
/// helper's at `Spawn::depth` (the real depth), as this tree does.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn r2_a_brief_tree_asking_at_its_real_depths_finishes_at_the_minimum_cap() {
    assert!(
        trees_finish(MIN_CAP, 1, |d| d).await,
        "one brief tree (lead + 3 helpers hold 4 slots, grandchildren wait) deadlocks at cap {MIN_CAP}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn r3_a_cancelled_wait_and_a_killed_or_panicking_holder_release_everything() {
    let s = AgentSlots::new(MIN_CAP);
    let held: Vec<Slot> = (0..MIN_CAP).map(|_| s.try_acquire(LEAF).unwrap()).collect();
    let s2 = s.clone();
    let waiter = tokio::spawn(async move { s2.acquire(9, 0).await });
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(s.is_waiting(9));
    waiter.abort();
    let _ = waiter.await;
    assert!(
        !s.is_waiting(9) && !s.has_waiters(),
        "an aborted wait still reads as waiting"
    );
    drop(held);
    // A holder whose task is aborted.
    let s3 = s.clone();
    let holder = tokio::spawn(async move {
        let _slot = s3.acquire(1, LEAF).await;
        std::future::pending::<()>().await;
    });
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(s.running(), 1);
    holder.abort();
    let _ = holder.await;
    assert_eq!(s.running(), 0, "an aborted holder kept its slot");
    // A holder that panics.
    let s4 = s.clone();
    let r = tokio::spawn(async move {
        let _slot = s4.acquire(2, LEAF).await;
        panic!("CLI driver crashed");
    })
    .await;
    assert!(r.is_err());
    assert_eq!(s.running(), 0, "a panicking holder kept its slot");
    // Still usable (no poisoned lock).
    drop(s.try_acquire(0).expect("usable after a panic"));
}

#[test]
fn r6_a_slot_passed_in_keepalive_is_found_so_open_takes_no_second_one() {
    let s = AgentSlots::new(MIN_CAP);
    let keepalive: Vec<Arc<dyn Any + Send + Sync>> = vec![
        Arc::new(String::from("cfg")),
        Arc::new(s.try_acquire(0).unwrap()),
    ];
    // Same expression as seq-providers `open`.
    assert!(keepalive.iter().any(|k| (**k).is::<Slot>()));
    drop(keepalive);
    assert_eq!(s.running(), 0);
}

/// Item 2 of the review: a turn that waits closes an idle CLI (a warm session) through the limiter's hook, whatever path
/// it waits on, instead of waiting up to the idle time for it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn r7_a_waiting_turn_closes_an_idle_cli_to_free_its_slot() {
    let s = AgentSlots::new(MIN_CAP);
    let idle: Arc<sequence_core::sync::Mutex<Vec<Slot>>> =
        Arc::new(sequence_core::sync::Mutex::new(
            (0..MIN_CAP).map(|_| s.try_acquire(LEAF).unwrap()).collect(),
        ));
    let pool = Arc::downgrade(&idle);
    s.on_wait(Box::new(move || {
        let pool = pool.upgrade()?;
        let closed = pool.lock().unwrap().pop();
        Some(closed.is_some())
    }));
    let got = tokio::time::timeout(Duration::from_secs(3), s.acquire(1, LEAF)).await;
    assert!(got.is_ok(), "a waiting turn left every slot to idle CLIs");
    assert_eq!(
        idle.lock().unwrap().len(),
        MIN_CAP - 1,
        "exactly one idle CLI closed"
    );
    drop(got);
    drop(idle);
    // An owner that is gone is dropped, not called again.
    let held: Vec<Slot> = (0..MIN_CAP).map(|_| s.try_acquire(LEAF).unwrap()).collect();
    let s2 = s.clone();
    let waiter = tokio::spawn(async move { s2.acquire(2, LEAF).await });
    tokio::time::sleep(Duration::from_millis(20)).await;
    drop(held);
    tokio::time::timeout(Duration::from_secs(3), waiter)
        .await
        .unwrap()
        .unwrap();
}
