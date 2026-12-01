//! Stopping a lead thread stops the threads it delegated (the research swarm's Stop button).
use sequence_core::runs::ChildStops;
use tokio::sync::oneshot;

fn reg(c: &ChildStops, child: i64, parent: i64) -> oneshot::Receiver<()> {
    let (tx, rx) = oneshot::channel();
    c.register(child, parent, tx);
    rx
}

#[test]
fn stopping_a_lead_stops_its_children_and_their_children_only() {
    let c = ChildStops::default();
    let mut side_a = reg(&c, 2, 1);
    let mut side_b = reg(&c, 3, 1);
    let mut grand = reg(&c, 4, 2);
    let mut other = reg(&c, 10, 9);
    assert_eq!(c.stop_descendants(1), 3);
    assert!(
        side_a.try_recv().is_ok() && side_b.try_recv().is_ok() && grand.try_recv().is_ok(),
        "all three below thread 1 were told to stop"
    );
    assert!(
        matches!(other.try_recv(), Err(oneshot::error::TryRecvError::Empty)),
        "an unrelated lead's child is left alone"
    );
    assert_eq!(c.stop_descendants(1), 0, "a second stop finds nothing left");
    assert_eq!(c.stop_descendants(9), 1);
}

#[test]
fn a_child_that_finished_is_not_signalled_and_a_parent_loop_terminates() {
    let c = ChildStops::default();
    let _done = reg(&c, 2, 1);
    c.finish(2);
    assert_eq!(c.stop_descendants(1), 0);
    // 5 and 6 name each other as parent: the walk must end.
    let _a = reg(&c, 5, 6);
    let _b = reg(&c, 6, 5);
    assert_eq!(c.stop_descendants(5), 2);
}

#[test]
fn a_thread_below_a_finished_side_agent_still_stops_with_the_lead_and_the_tree_is_pruned_after() {
    let c = ChildStops::default();
    let _two = reg(&c, 2, 1);
    let mut three = reg(&c, 3, 2);
    let mut four = reg(&c, 4, 3);
    c.finish(2);
    c.finish(3);
    assert_eq!(c.stop_descendants(1), 1, "only thread 4 still runs");
    assert!(four.try_recv().is_ok());
    assert!(
        matches!(three.try_recv(), Err(oneshot::error::TryRecvError::Closed)),
        "a thread that ended by itself is not signalled"
    );
    assert_eq!(c.stop_descendants(1), 0);
}

#[test]
fn a_grandchild_finishing_prunes_its_finished_ancestors() {
    let c = ChildStops::default();
    let _two = reg(&c, 2, 1);
    let _three = reg(&c, 3, 2);
    c.finish(2);
    c.finish(3);
    // Nothing runs below 1 any more: nothing is left to signal, and nothing is kept.
    assert_eq!(c.stop_descendants(1), 0);
}

#[test]
fn a_side_agent_started_after_the_lead_was_stopped_is_refused_until_the_lead_runs_again() {
    let c = ChildStops::default();
    let mut two = reg(&c, 2, 1);
    assert_eq!(c.stop_descendants(1), 1);
    assert!(two.try_recv().is_ok());
    // The lead (or a side agent below it) delegates once more while it is being killed.
    let (tx, mut rx) = oneshot::channel();
    assert!(!c.register(5, 1, tx), "refused");
    assert!(
        rx.try_recv().is_ok(),
        "the refused thread is told to stop at once"
    );
    let (tx, mut rx) = oneshot::channel();
    assert!(
        !c.register(6, 5, tx),
        "a thread below a refused one is refused too"
    );
    assert!(rx.try_recv().is_ok());
    // The lead runs again: it takes children again.
    c.restart(1);
    let (tx, mut rx) = oneshot::channel();
    assert!(c.register(7, 1, tx));
    assert!(rx.try_recv().is_err());
}

#[test]
fn stopping_a_delegated_thread_by_its_own_id_stops_it_and_what_it_started() {
    let c = ChildStops::default();
    let mut two = reg(&c, 2, 1);
    let mut three = reg(&c, 3, 2);
    let mut other = reg(&c, 4, 1);
    assert_eq!(c.stop_thread(2), 2);
    assert!(two.try_recv().is_ok() && three.try_recv().is_ok());
    assert!(
        matches!(other.try_recv(), Err(oneshot::error::TryRecvError::Empty)),
        "its sibling keeps running"
    );
}

// ---------------------------------------------------------------------------------------------------------------
// Security review of ux-w17, H2: Stop reaches side threads that are still queued for a slot. A side thread's turn is
// queued when it is asked for (`queue`, in `delegate` and `thread_message`) and registered when its slot frees, before
// its CLI opens (`register`, in `run_child`); nothing un-stops it in between.

/// The slot frees for a queued thread: it starts, or is told to stop at once.
fn start(c: &ChildStops, child: i64, parent: i64) -> (bool, oneshot::Receiver<()>) {
    let (tx, rx) = oneshot::channel();
    (c.register(child, parent, tx), rx)
}

/// H2 (a): the person stops a queued side thread by its own id; when its slot frees it does not start.
#[test]
fn a_queued_side_thread_stopped_by_its_own_id_never_starts() {
    let c = ChildStops::default();
    assert!(c.queue(7, 1));
    assert_eq!(c.stop_thread(7), 0, "nothing runs yet to signal");
    let (started, mut rx) = start(&c, 7, 1);
    assert!(!started, "the stop holds when the slot frees");
    assert!(rx.try_recv().is_ok(), "and its stop fires at once");
    // A new turn asked for later (thread_message) runs again.
    assert!(c.queue(7, 1));
    assert!(start(&c, 7, 1).0);
}

/// H2 (b): ten side threads, four run and six queue; Stop on the lead stops the four, and when their slots free the
/// six do not start.
#[test]
fn stopping_the_lead_stops_its_queued_side_threads_too() {
    let c = ChildStops::default();
    for t in 2..12 {
        assert!(c.queue(t, 1));
    }
    let mut running: Vec<_> = (2..6).map(|t| start(&c, t, 1)).collect();
    assert!(running.iter().all(|(ok, _)| *ok));
    assert_eq!(c.stop_descendants(1), 4, "the four running are signalled");
    assert!(running.iter_mut().all(|(_, rx)| rx.try_recv().is_ok()));
    for t in 2..6 {
        c.finish(t);
    }
    for t in 6..12 {
        assert!(
            !start(&c, t, 1).0,
            "queued thread {t} must not start after the lead's Stop"
        );
    }
}

/// H2 (c): the person stops the lead, then types to it again before a queued side thread got its slot: the lead runs
/// again (and may delegate anew), the old queued thread stays stopped.
#[test]
fn a_lead_that_runs_again_does_not_revive_its_stopped_queued_side_threads() {
    let c = ChildStops::default();
    assert!(c.queue(8, 1));
    c.stop_descendants(1);
    c.restart(1);
    assert!(!start(&c, 8, 1).0, "the old queued thread stays stopped");
    assert!(c.queue(9, 1), "the lead delegates anew");
    assert!(start(&c, 9, 1).0);
}

/// A queued thread waits in the tree: a sibling finishing (which prunes) does not drop it, so Stop still finds it.
#[test]
fn a_queued_side_thread_survives_pruning_until_it_starts() {
    let c = ChildStops::default();
    assert!(c.queue(2, 1));
    assert!(start(&c, 2, 1).0);
    assert!(c.queue(3, 1));
    c.finish(2);
    c.stop_descendants(1);
    assert!(!start(&c, 3, 1).0);
}

/// A lead that was stopped takes no new queued turns either.
#[test]
fn a_stopped_lead_takes_no_new_queued_side_thread() {
    let c = ChildStops::default();
    c.stop_descendants(1);
    assert!(!c.queue(4, 1));
    assert!(!start(&c, 4, 1).0);
}
