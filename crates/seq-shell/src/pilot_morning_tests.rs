#![cfg(test)]
//! `Api::pilot_morning` — the "Takes initiative" Bot card's data (native/scenes `chat/bot_cards`):
//! the pilot's newest run the store started on its own, never a run a person began, never invented.
use crate::{Api, Events};
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::control::ControlItem;
use sequence_core::sync::Mutex;
use sequence_core::teammates::{self, Teammate};
use sequence_core::Store;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

struct Sink;
impl Events for Sink {
    fn emit(&self, _: &str, _: Value) {}
}

fn api() -> Arc<Api> {
    let (hub, _) = ApprovalHub::new(Mode::Ask);
    Arc::new(Api {
        store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
        trace_db_path: None,
        hub,
        socket: PathBuf::new(),
        runs: Arc::default(),
        events: Arc::new(Sink),
        live: Default::default(),
    })
}

fn pilot(s: &Store, id: &str) -> Teammate {
    let t: Teammate =
        serde_json::from_value(json!({ "id": id, "name": "Ada", "agent": "claude" })).unwrap();
    s.put_teammate(&t).unwrap();
    t
}

/// An agent turn's answer as `said` reads it: streamed text rows, then the turn's `exit`.
fn said(s: &Store, tid: i64, text: &str) {
    s.add_text_events(tid, &[text.to_string()]).unwrap();
    s.add_message(tid, "agent", "exit", "{}").unwrap();
}

/// A routine run of `t`'s: a side thread of the pilot's chat whose first line is the scheduler's
/// un-authored prompt (`routines::run_routine` -> `Live::spawn_side`).
fn routine(s: &Store, home: i64, t: &Teammate, prompt: &str, answer: &str) -> i64 {
    let run = s.begin_routine_run(&t.id, "at", "running", "").unwrap();
    let tid = s
        .create_thread("Morning check", &t.agent, Some(home))
        .unwrap();
    s.set_routine_thread(run, tid).unwrap();
    s.add_message(tid, "user", "text", prompt).unwrap();
    s.add_message(tid, "agent", "teammate", &teammates::marker(t))
        .unwrap();
    if !answer.is_empty() {
        said(s, tid, answer);
    }
    s.end_routine_run(run, "done", "").unwrap();
    tid
}

/// A control task assigned to `mate:<t>` and run for `by` (`mate_tasks`): the item's `data.last_run`
/// records the thread, whose first line is the assigner's authored task.
fn task(s: &Store, t: &Teammate, by: &str, answer: &str) -> i64 {
    let tid = s.create_thread("Press list", &t.agent, None).unwrap();
    s.add_message_by(tid, "user", "text", "Task (research): Press list", Some(by))
        .unwrap();
    if !answer.is_empty() {
        said(s, tid, answer);
    }
    s.control_put(
        "/p",
        &ControlItem {
            id: String::new(),
            kind: "research".into(),
            name: "Press list".into(),
            detail: "the editors".into(),
            agent: format!("mate:{}", t.id),
            enabled: true,
            data: json!({ "last_run": { "thread_id": tid, "at": 1 } }),
            created_at: 0,
            updated_at: 0,
        },
    )
    .unwrap();
    tid
}

#[test]
fn no_routine_run_means_none() {
    let api = api();
    {
        let s = api.store.lock().unwrap();
        pilot(&s, "ada");
        let home = s.create_thread("Ada", "claude", None).unwrap();
        // The person's chat with the pilot is not a run the store started.
        s.add_message(home, "user", "text", "morning, ada").unwrap();
        said(&s, home, "Good morning.");
    }
    assert_eq!(api.pilot_morning("ada").unwrap(), None);
}

#[test]
fn the_newest_self_started_run_is_returned() {
    let api = api();
    {
        let s = api.store.lock().unwrap();
        let ada = pilot(&s, "ada");
        let home = s.create_thread("Ada", "claude", None).unwrap();
        routine(&s, home, &ada, "the night watch", "All quiet before dawn.");
        routine(
            &s,
            home,
            &ada,
            "morning scan",
            "Morning. Three launches, summed up.",
        );
    }
    let m = api.pilot_morning("ada").unwrap().unwrap();
    assert_eq!(m.message, "Morning. Three launches, summed up.");
    assert!(m.at > 0 && m.results.is_empty());
}

#[test]
fn a_run_a_person_started_does_not_count() {
    let api = api();
    {
        let s = api.store.lock().unwrap();
        let ada = pilot(&s, "ada");
        let home = s.create_thread("Ada", "claude", None).unwrap();
        routine(&s, home, &ada, "morning scan", "Yesterday's summary.");
        // The newer run is one a person assigned; the morning is still the routine's.
        task(&s, &ada, "me", "The press list is drafted.");
    }
    let m = api.pilot_morning("ada").unwrap().unwrap();
    assert_eq!(m.message, "Yesterday's summary.");
}

#[test]
fn results_are_capped_and_mapped_to_a_status() {
    let api = api();
    let run;
    {
        let s = api.store.lock().unwrap();
        let ada = pilot(&s, "ada");
        let home = s.create_thread("Ada", "claude", None).unwrap();
        run = routine(&s, home, &ada, "morning scan", "Two done, one waits.");
        for (i, status) in [
            "done", "done", "waiting", "failed", "running", "stopped", "queued", "done", "waiting",
            "done",
        ]
        .iter()
        .enumerate()
        {
            let t = s
                .create_thread(&format!("Task {i}"), "claude", Some(run))
                .unwrap();
            said(&s, t, &format!("line one\noutcome {i}"));
            s.set_status(t, status).unwrap();
        }
    }
    let m = api.pilot_morning("ada").unwrap().unwrap();
    assert_eq!(m.results.len(), 8, "capped");
    let seen: Vec<(String, String, String)> = m
        .results
        .iter()
        .map(|r| (r.title.clone(), r.detail.clone(), r.status.clone()))
        .collect();
    assert_eq!(
        seen,
        [
            ("Task 9", "line one outcome 9", "done"),
            ("Task 8", "line one outcome 8", "needs_you"),
            ("Task 7", "line one outcome 7", "done"),
            ("Task 6", "line one outcome 6", "needs_you"),
            ("Task 5", "line one outcome 5", "failed"),
            ("Task 4", "line one outcome 4", "needs_you"),
            ("Task 3", "line one outcome 3", "failed"),
            ("Task 2", "line one outcome 2", "needs_you"),
        ]
        .map(|(t, d, s)| (t.to_string(), d.to_string(), s.to_string())),
        "newest eight first, one line each, the task's state mapped"
    );
    assert!(m
        .results
        .iter()
        .all(|r| r.thread_id.is_some_and(|t| t > run)));
}

#[test]
fn an_unknown_slug_is_none() {
    assert_eq!(api().pilot_morning("ada").unwrap(), None);
    assert_eq!(api().pilot_morning("").unwrap(), None);
}
