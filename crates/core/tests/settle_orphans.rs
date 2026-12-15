//! Closing the app kills every CLI tree, and only a run's `exit` event settled its thread, so a thread the closed app left
//! "running", "queued" or "waiting" stayed that way for good (docs/plans/PLAN-agent-loop.md, slice 2).
//! `Store::settle_orphans` ends those threads when the app opens the store again.
use sequence_core::store::Message;
use sequence_core::{AgentEvent, Store};
use serde_json::json;
use std::path::PathBuf;

const NOTE: &str = "This run ended when the app closed.";

fn thread(s: &Store, status: &str) -> i64 {
    let t = s.create_thread(status, "claude", None).unwrap();
    s.set_status(t, status).unwrap();
    t
}

fn status(s: &Store, t: i64) -> String {
    s.thread(t).unwrap().unwrap().status
}

fn all(s: &Store, t: i64) -> Vec<Message> {
    s.messages(t, 0, 1000).unwrap()
}

fn last(s: &Store, t: i64) -> Message {
    all(s, t).pop().expect("the thread has a message")
}

#[test]
fn a_thread_a_closed_app_left_running_ends_failed_with_the_reason() {
    let s = Store::memory_db().unwrap();
    let run = thread(&s, "running");
    s.add_message(run, "user", "text", "fix the build").unwrap();
    assert_eq!(s.settle_orphans(NOTE).unwrap(), 1);
    assert_eq!(status(&s, run), "failed");
    let rows = all(&s, run);
    assert_eq!(rows[1].kind, "error");
    assert_eq!(
        serde_json::from_str::<AgentEvent>(&rows[1].body).unwrap(),
        AgentEvent::Error {
            message: NOTE.into()
        }
    );
    assert_eq!(rows[2].kind, "exit");
    assert_eq!(
        serde_json::from_str::<AgentEvent>(&rows[2].body).unwrap(),
        AgentEvent::Exit {
            code: None,
            duration_ms: 0,
            stderr_tail: String::new(),
            termination: Some(sequence_core::ExitTermination::Unexpected),
        }
    );
    assert_eq!(s.turn_outcomes(run).unwrap()[0].result, "failed");
}

#[test]
fn a_restart_offers_the_error_and_exit_before_another_turn_wakes_sync() {
    let s = Store::memory_db().unwrap();
    let run = thread(&s, "running");
    s.add_message(run, "user", "text", "check").unwrap();
    let device = s.mem_device().unwrap();
    let before = s.mem_vector().unwrap()[&device];
    assert_eq!(s.settle_orphans(NOTE).unwrap(), 1);
    // A peer requests the tail only if this first vector advanced.
    let offered = s.mem_vector().unwrap()[&device];
    assert!(
        offered >= before + 2,
        "both terminal messages must already be on the chain"
    );
    let tail = s.mem_ops_since(&device, before).unwrap();
    assert_eq!(tail.iter().filter(|op| op.kind == "msg").count(), 2);
    assert_eq!(s.settle_orphans(NOTE).unwrap(), 0);
    assert_eq!(s.mem_vector().unwrap()[&device], offered);
}

#[test]
fn queued_and_waiting_threads_with_no_open_question_end_too() {
    let s = Store::memory_db().unwrap();
    let queued = thread(&s, "queued");
    let waiting = thread(&s, "waiting");
    assert_eq!(s.settle_orphans(NOTE).unwrap(), 2);
    for t in [queued, waiting] {
        assert_eq!(status(&s, t), "failed");
        assert_eq!(last(&s, t).kind, "exit");
    }
}

#[test]
fn a_finished_or_never_started_thread_is_left_alone() {
    let s = Store::memory_db().unwrap();
    let done = thread(&s, "done");
    s.add_message(
        done,
        "agent",
        "text",
        r#"{"type":"text","delta":"All green."}"#,
    )
    .unwrap();
    let failed = thread(&s, "failed");
    let idle = s.create_thread("never ran", "codex", None).unwrap();
    let snapshot = |s: &Store| {
        [done, failed, idle]
            .map(|t| (s.thread(t).unwrap().unwrap(), all(s, t)))
            .to_vec()
    };
    let before = snapshot(&s);
    let run = thread(&s, "running");
    assert_eq!(s.settle_orphans(NOTE).unwrap(), 1, "only the running one");
    assert_eq!(status(&s, run), "failed");
    assert_eq!(snapshot(&s), before, "status, time and messages unchanged");
}

#[test]
fn a_second_call_settles_nothing() {
    let s = Store::memory_db().unwrap();
    let run = thread(&s, "running");
    assert_eq!(s.settle_orphans(NOTE).unwrap(), 1);
    let n = all(&s, run).len();
    assert_eq!(s.settle_orphans(NOTE).unwrap(), 0);
    assert_eq!(all(&s, run).len(), n, "no second note");
    assert_eq!(status(&s, run), "failed");
}

/// A routine's question is still answerable after a restart ("Waiting on you"); answering it settles its thread.
#[test]
fn a_thread_whose_routine_question_still_waits_is_left_for_the_owner() {
    let s = Store::memory_db().unwrap();
    let held = |s: &Store, ask: &str, t: i64| {
        s.put_held(
            ask,
            &format!("t{t}"),
            Some(t),
            "juniper",
            "Bash",
            "Run git push",
            &json!({}),
            i64::MAX,
        )
        .unwrap();
    };
    let asked = thread(&s, "waiting");
    held(&s, "ap1", asked);
    // Negative control: a question that was already answered keeps nothing back.
    let answered = thread(&s, "waiting");
    held(&s, "ap2", answered);
    s.settle_live_held("ap2", sequence_core::teammates::HeldState::Denied)
        .unwrap();
    assert_eq!(s.settle_orphans(NOTE).unwrap(), 1);
    assert_eq!(status(&s, asked), "waiting");
    assert!(all(&s, asked).is_empty());
    assert_eq!(status(&s, answered), "failed");
}

/// The note is dated when the run last did anything, and the thread keeps its time: the lists keep their order and the
/// turn does not read "Worked for" the days the app was closed.
#[test]
fn the_note_is_dated_at_the_runs_last_activity() {
    let dir = Tmp::new();
    let path = dir.0.join("sequence.db");
    let s = Store::open(&path).unwrap();
    let run = thread(&s, "running");
    s.add_message(run, "user", "text", "fix the build").unwrap();
    let raw = rusqlite::Connection::open(&path).unwrap();
    raw.execute(
        "UPDATE messages SET created_at=1000 WHERE thread_id=?1",
        [run],
    )
    .unwrap();
    raw.execute("UPDATE threads SET updated_at=1000 WHERE id=?1", [run])
        .unwrap();
    assert_eq!(s.settle_orphans(NOTE).unwrap(), 1);
    assert_eq!(s.thread(run).unwrap().unwrap().updated_at, 1000);
    assert!(all(&s, run).iter().all(|m| m.created_at == 1000));
}

struct Tmp(PathBuf);
impl Tmp {
    fn new() -> Tmp {
        let p = std::env::temp_dir().join(format!("seq-settle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Nov 20: a `seqd brief` killed from outside (a timeout) left its thread "running". The next brief settles each
/// thread whose brief process is gone, once, with the reason; a brief whose process still runs, and a finished
/// thread, are left alone.
#[test]
fn a_brief_whose_process_is_gone_is_settled_and_a_live_one_is_not() {
    let s = Store::memory_db().unwrap();
    let dead = thread(&s, "running");
    let live = thread(&s, "running");
    let done = thread(&s, "finished");
    s.set_kv(&Store::brief_pid_key(dead), "111").unwrap();
    s.set_kv(&Store::brief_pid_key(live), "222").unwrap();
    s.set_kv(&Store::brief_pid_key(done), "333").unwrap();
    let running = |pid: u32| pid == 222;
    assert_eq!(
        s.settle_dead_briefs(running, "stopped from outside")
            .unwrap(),
        1
    );
    assert_eq!(status(&s, dead), "failed");
    assert_eq!(status(&s, live), "running");
    assert_eq!(status(&s, done), "finished");
    let said = all(&s, dead);
    assert!(said
        .iter()
        .any(|m| m.kind == "error" && m.body.contains("stopped from outside")));
    assert!(said.iter().any(|m| m.kind == "exit"));
    assert_eq!(
        s.kv(&Store::brief_pid_key(dead)).unwrap(),
        None,
        "the record goes"
    );
    assert_eq!(
        s.kv(&Store::brief_pid_key(done)).unwrap(),
        None,
        "a finished brief's record goes too"
    );
    assert_eq!(
        s.kv(&Store::brief_pid_key(live)).unwrap().as_deref(),
        Some("222")
    );
    assert_eq!(
        s.settle_dead_briefs(running, "stopped from outside")
            .unwrap(),
        0,
        "once"
    );
}

/// `pid_running`: this process runs; a child that has exited and been reaped does not.
#[test]
fn pid_running_tells_a_live_process_from_a_gone_one() {
    assert!(sequence_core::process::pid_running(std::process::id()));
    let mut c = std::process::Command::new(if cfg!(windows) { "cmd" } else { "true" });
    if cfg!(windows) {
        c.args(["/C", "exit"]);
    }
    sequence_core::process::hide_console(&mut c);
    let mut child = c.spawn().unwrap();
    let pid = child.id();
    child.wait().unwrap();
    assert!(!sequence_core::process::pid_running(pid));
}
