use sequence_core::{team, Store};

#[test]
fn waiting_side_thread_is_running_to_its_lead() {
    let store = Store::memory_db().unwrap();
    let lead = store.create_thread("Lead", "codex", None).unwrap();
    let child = store.create_thread("Side", "codex", Some(lead)).unwrap();
    store.set_status(child, "waiting").unwrap();

    assert_eq!(team::list(&store, lead).unwrap()[0].status, "running");
}

#[test]
fn waiting_side_thread_rejects_claim_turn() {
    let store = Store::memory_db().unwrap();
    let lead = store.create_thread("Lead", "codex", None).unwrap();
    let child = store.create_thread("Side", "codex", Some(lead)).unwrap();
    store.set_status(child, "waiting").unwrap();

    let result = team::claim_turn(&store, lead, child, "hello");
    assert!(result.is_err());
    assert!(store.text_messages(child, 10).unwrap().is_empty());
    assert_eq!(store.thread(child).unwrap().unwrap().status, "waiting");
}

#[test]
fn waiting_side_thread_counts_in_flight() {
    let store = Store::memory_db().unwrap();
    let lead = store.create_thread("Lead", "codex", None).unwrap();
    let child = store.create_thread("Side", "codex", Some(lead)).unwrap();
    store.set_status(child, "waiting").unwrap();

    assert_eq!(team::in_flight(&store, lead).unwrap(), 1);
    assert_eq!(team::extra_child_cap(&store, lead, 1).unwrap(), Some(1));
}

#[test]
fn thread_status_round_trips_and_identifies_working_states() {
    use sequence_core::store::ThreadStatus;

    for (status, text, working) in [
        (ThreadStatus::Idle, "idle", false),
        (ThreadStatus::Queued, "queued", true),
        (ThreadStatus::Running, "running", true),
        (ThreadStatus::Waiting, "waiting", true),
        (ThreadStatus::Done, "done", false),
        (ThreadStatus::Failed, "failed", false),
        // Changed contract (lane G): a side thread the person stopped keeps its own word, so "stopped" now parses.
        (ThreadStatus::Stopped, "stopped", false),
    ] {
        assert_eq!(status.as_str(), text);
        assert_eq!(ThreadStatus::parse(text), Some(status));
        assert_eq!(status.is_working(), working);
    }
    for text in ["", "unknown", "Stopped", "Idle", " RUNNING "] {
        assert_eq!(ThreadStatus::parse(text), None);
    }
}

#[test]
fn thread_status_transition_table() {
    use sequence_core::store::{status_move, ThreadStatus::*};

    let states = [Idle, Queued, Running, Waiting, Done, Failed, Stopped];
    let allowed = [
        (Idle, Queued),
        (Done, Queued),
        (Failed, Queued),
        (Waiting, Queued),
        (Running, Queued),
        (Idle, Running),
        (Queued, Running),
        (Done, Running),
        (Failed, Running),
        (Waiting, Running),
        (Idle, Waiting),
        (Queued, Waiting),
        (Running, Waiting),
        (Idle, Done),
        (Queued, Done),
        (Running, Done),
        (Waiting, Done),
        (Failed, Done),
        (Idle, Failed),
        (Queued, Failed),
        (Running, Failed),
        (Waiting, Failed),
        (Done, Failed),
        // A stop lands on a run that is working, or just after its exit wrote `done`; a stopped thread runs again.
        (Idle, Stopped),
        (Queued, Stopped),
        (Running, Stopped),
        (Waiting, Stopped),
        (Done, Stopped),
        (Stopped, Queued),
        (Stopped, Running),
        (Stopped, Done),
        (Stopped, Failed),
    ];
    for from in states {
        for to in states {
            assert_eq!(
                status_move(from, to),
                allowed.contains(&(from, to)),
                "{from:?} -> {to:?}"
            );
        }
    }
}

/// The rows added over the first table each name a flow the store already does:
/// `Waiting -> Queued` is a held question answered, requeueing the turn;
/// `Idle -> Waiting` and `Queued -> Waiting` are a held question or a pause
/// parking a thread before its turn runs;
/// `Idle|Queued -> Done`/`Idle|Queued|Done -> Failed`/`Failed -> Done` are a
/// run's exit event or a remote finish landing on a thread in any state:
/// interleaved runs exit out of order, and a queued or idle thread can end
/// without ever reading `running`. Without them the setter refuses writes the
/// product already makes.
#[test]
fn the_table_covers_the_moves_live_flows_actually_make() {
    use sequence_core::store::{status_move, ThreadStatus::*};

    for (from, to) in [
        (Waiting, Queued),
        (Running, Queued),
        (Idle, Waiting),
        (Queued, Waiting),
        (Idle, Done),
        (Queued, Done),
        (Failed, Done),
        (Idle, Failed),
        (Done, Failed),
    ] {
        assert!(status_move(from, to), "{from:?} -> {to:?}");
    }
}

/// A run that finished or that someone stopped is not tried again by a retry policy (`seqd run`'s retries); a failed one
/// is, and a working one is not over (lane K2: a stopped run reads `stopped` now, no longer `done`).
#[test]
fn a_stopped_or_finished_run_is_not_retried() {
    use sequence_core::store::ThreadStatus::*;
    for (st, ends) in [
        (Done, true),
        (Stopped, true),
        (Failed, false),
        (Idle, false),
        (Queued, false),
        (Running, false),
        (Waiting, false),
    ] {
        assert_eq!(st.ends_retries(), ends, "{st:?}");
    }
}
