//! Wave 16 (plan slice 8): one light record per turn, read from what the thread already stores: when it began (the
//! person's message), how many steps it took, and how it ended (finished with a `done`, failed with an `error`, or still open).
use sequence_core::{AgentEvent, ExitTermination, Store};

fn say(s: &Store, t: i64, who: &str, text: &str) {
    s.add_message(t, who, "text", text).unwrap();
}

#[test]
fn a_thread_reads_back_one_outcome_per_turn() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("Work", "claude", None).unwrap();
    // Turn 1: two steps, then done.
    say(&s, t, "user", "do the thing");
    for i in 0..2 {
        s.record_event(
            t,
            "claude",
            "d1",
            &AgentEvent::Text {
                delta: format!("working {i}"),
                phase: None,
            },
        )
        .unwrap();
        s.add_message(t, "agent", "step", "{\"type\":\"step\"}")
            .unwrap();
    }
    s.record_event(
        t,
        "claude",
        "d1",
        &AgentEvent::Done {
            summary: "ok".into(),
        },
    )
    .unwrap();
    // Turn 2: an error.
    say(&s, t, "user", "again");
    s.record_event(
        t,
        "claude",
        "d1",
        &AgentEvent::Error {
            message: "limit".into(),
        },
    )
    .unwrap();
    // Turn 3: nothing came back yet.
    say(&s, t, "user", "and again");
    let o = s.turn_outcomes(t).unwrap();
    assert_eq!(o.len(), 3);
    assert_eq!((o[0].result.as_str(), o[0].steps), ("finished", 2));
    assert_eq!((o[1].result.as_str(), o[1].steps), ("failed", 0));
    assert_eq!((o[2].result.as_str(), o[2].steps), ("open", 0));
    assert!(o[0].ended_at.is_some() && o[2].ended_at.is_none());
}

#[test]
fn a_thread_with_no_turns_has_no_outcomes() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("Empty", "claude", None).unwrap();
    assert!(s.turn_outcomes(t).unwrap().is_empty());
}

#[test]
fn an_error_then_exit_zero_reads_failed_and_a_plain_turn_reads_done() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("Work", "claude", None).unwrap();
    let status = |t: i64| s.thread(t).unwrap().unwrap().status;
    let exit = AgentEvent::Exit {
        code: Some(0),
        duration_ms: 5,
        stderr_tail: String::new(),
        termination: None,
    };
    say(&s, t, "user", "go");
    s.record_event(
        t,
        "claude",
        "d1",
        &AgentEvent::Error {
            message: "You've hit your usage limit".into(),
        },
    )
    .unwrap();
    s.record_event(t, "claude", "d1", &exit).unwrap();
    assert_eq!(
        status(t),
        "failed",
        "the CLI exits 0 after reporting a limit: that is not done"
    );
    // The next turn starts clean: a plain finish is done again.
    say(&s, t, "user", "again");
    s.record_event(
        t,
        "claude",
        "d1",
        &AgentEvent::Done {
            summary: "ok".into(),
        },
    )
    .unwrap();
    s.record_event(t, "claude", "d1", &exit).unwrap();
    assert_eq!(status(t), "done");
}

#[test]
fn explicit_exit_reasons_distinguish_stop_unexpected_and_legacy_rows() {
    let s = Store::memory_db().unwrap();
    let stopped = s.create_thread("Stopped", "claude", None).unwrap();
    say(&s, stopped, "user", "stop");
    s.record_event(
        stopped,
        "claude",
        "d1",
        &AgentEvent::Error {
            message: "prompt recovery failed before Stop arrived".into(),
        },
    )
    .unwrap();
    s.record_event(
        stopped,
        "claude",
        "d1",
        &AgentEvent::Exit {
            code: Some(0),
            duration_ms: 1,
            stderr_tail: String::new(),
            termination: Some(ExitTermination::Stopped),
        },
    )
    .unwrap();
    assert_eq!(s.turn_outcomes(stopped).unwrap()[0].result, "stopped");
    // Changed contract (lane K2): a top-level thread the person stopped is stored `stopped`, as a stopped side thread
    // is (lane G), never `done`; the run path below stores it the same way.
    assert_eq!(s.thread(stopped).unwrap().unwrap().status, "stopped");

    let run_stopped = s.create_thread("Run stopped", "claude", None).unwrap();
    s.add_run_message("stop-run", run_stopped, "user", "text", "stop")
        .unwrap();
    s.record_run_event_id(
        "stop-run",
        run_stopped,
        "claude",
        "d1",
        &AgentEvent::Exit {
            code: Some(0),
            duration_ms: 1,
            stderr_tail: String::new(),
            termination: Some(ExitTermination::Stopped),
        },
    )
    .unwrap();
    assert_eq!(s.turn_outcomes(run_stopped).unwrap()[0].result, "stopped");
    assert_eq!(s.thread(run_stopped).unwrap().unwrap().status, "stopped");

    let unexpected = s.create_thread("Unexpected", "claude", None).unwrap();
    s.add_run_message("unexpected-run", unexpected, "user", "text", "crash")
        .unwrap();
    s.record_run_event_id(
        "unexpected-run",
        unexpected,
        "claude",
        "d1",
        &AgentEvent::Exit {
            code: None,
            duration_ms: 1,
            stderr_tail: String::new(),
            termination: Some(ExitTermination::Unexpected),
        },
    )
    .unwrap();
    assert_eq!(s.turn_outcomes(unexpected).unwrap()[0].result, "failed");
    assert_eq!(s.thread(unexpected).unwrap().unwrap().status, "failed");

    // Old persisted JSON has no discriminator. Keep the old turn-history interpretation.
    let legacy: AgentEvent =
        serde_json::from_str(r#"{"type":"exit","code":null,"duration_ms":1,"stderr_tail":""}"#)
            .unwrap();
    let old = s.create_thread("Legacy", "claude", None).unwrap();
    say(&s, old, "user", "old stop");
    s.record_event(old, "claude", "d1", &legacy).unwrap();
    assert_eq!(s.turn_outcomes(old).unwrap()[0].result, "stopped");
    assert_eq!(s.thread(old).unwrap().unwrap().status, "failed");
}
