//! 114: a turn a usage limit ended carries its reset into `turn_next.resume_at`, and
//! [`Api::resume_due`] (the services tick's one pass) starts its retry when that time comes — not a
//! moment before, never twice, and never on a thread the person stopped. Fake CLIs only.
#![cfg(unix)]
use seq_shell::live::Live;
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::detect::DetectedCli;
use sequence_core::sync::Mutex;
use sequence_core::threadstatus::ThreadStatus;
use sequence_core::Store;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The reset `fake-claude` reports with `FAKE_LIMIT` (epoch seconds), in the epoch ms `turn_next` keeps.
const RESET_MS: i64 = 1_893_456_000_000;

/// A launcher for the fake Claude with `env` exported (same shape as the other shell tests').
fn fake_with_env(dir: &Path, env: &[(&str, String)]) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-claude");
    let path = dir.join("fake-claude");
    let mut body = String::from("#!/bin/sh\n");
    for (k, v) in env {
        body.push_str(&format!("export {k}='{v}'\n"));
    }
    body.push_str(&format!("exec python3 '{}' \"$@\"\n", script.display()));
    std::fs::write(&path, body).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn boot(dir: &Path, claude: PathBuf) -> (Arc<Live>, Arc<seq_shell::Api>) {
    let (hub, _questions) = ApprovalHub::new(Mode::Skip);
    let detected = DetectedCli {
        kind: "claude".into(),
        name: "claude".into(),
        path: claude,
    };
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let runs = Arc::new(sequence_core::runs::RunRegistry::default());
    let live = Live::new_in(
        store.clone(),
        hub,
        runs.clone(),
        dir.join("approvals.sock"),
        dir.join("seqd-not-built"),
        Arc::new(seq_shell::NoEvents),
        dir.join("data"),
        dir.join("home"),
        Box::new(move || vec![detected.clone()]),
    );
    let api = Arc::new(seq_shell::Api {
        store,
        trace_db_path: None,
        hub: live.hub.clone(),
        socket: dir.join("approvals.sock"),
        runs,
        events: Arc::new(seq_shell::NoEvents),
        live: Default::default(),
    });
    api.live.set(live.clone()).ok();
    live.api.set(Arc::downgrade(&api)).ok();
    (live, api)
}

/// Nobody reads this turn's events; they are stored either way.
fn quiet() -> seq_shell::Emit {
    Arc::new(|_| false)
}

/// The thread's turn ends inside a generous bound (a fake CLI answers in ms; never a fixed sleep).
async fn wait_idle(api: &seq_shell::Api, thread: i64) {
    for _ in 0..600 {
        let busy = api
            .store
            .lock()
            .unwrap()
            .thread(thread)
            .unwrap()
            .is_some_and(|t| ThreadStatus::parse(&t.status).is_some_and(ThreadStatus::is_working));
        if !busy {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("the turn did not end");
}

/// The settle writes `resume_at` a tick after the thread's status flips: read it to the value wanted.
async fn wait_resume_at(api: &seq_shell::Api, thread: i64, want: Option<i64>) {
    for _ in 0..600 {
        if api.turn_next_get(thread).unwrap().resume_at == want {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("resume_at never became {want:?}");
}

fn user_turns(api: &seq_shell::Api, thread: i64) -> usize {
    api.store
        .lock()
        .unwrap()
        .messages(thread, 0, 1_000)
        .unwrap()
        .iter()
        .filter(|m| m.role == "user")
        .count()
}

#[tokio::test]
async fn a_limited_turn_resumes_itself_at_the_reset_and_a_stopped_threads_lapses() {
    let dir = std::env::temp_dir().join(format!("seq-limit-resume-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let claude = fake_with_env(&dir, &[("FAKE_LIMIT", "1".into())]);
    let (_live, api) = boot(&dir, claude);
    let t = {
        let s = api.store.lock().unwrap();
        s.create_thread_as(
            "t",
            "claude",
            None,
            "chat",
            Some(&project.to_string_lossy()),
        )
        .unwrap()
    };
    api.run_agent(
        t,
        "say hi".into(),
        "claude".into(),
        Mode::Skip,
        None,
        None,
        Some(project.to_string_lossy().into_owned()),
        None,
        None,
        None,
        quiet(),
    )
    .await
    .unwrap();
    wait_idle(&api, t).await;
    wait_resume_at(&api, t, Some(RESET_MS)).await;
    assert_eq!(user_turns(&api, t), 1, "the limited turn");

    // A pass a moment before the reset starts nothing.
    assert_eq!(api.resume_due(RESET_MS - 1).await.unwrap(), 0);
    assert_eq!(user_turns(&api, t), 1, "not yet");

    // At the reset exactly one turn runs; it ends limited again and re-arms, once.
    assert_eq!(api.resume_due(RESET_MS).await.unwrap(), 1);
    assert_eq!(user_turns(&api, t), 2, "the resume ran once");
    wait_resume_at(&api, t, Some(RESET_MS)).await;

    // A thread the person stopped is never resumed: its timer lapses (the live thread's re-armed
    // timer is cleared first, so only the stopped thread is due).
    api.turn_resume_at(t, None).unwrap();
    let stopped = {
        let s = api.store.lock().unwrap();
        let t = s
            .create_thread_as(
                "stopped",
                "claude",
                None,
                "chat",
                Some(&project.to_string_lossy()),
            )
            .unwrap();
        s.add_message(t, "user", "text", "again").unwrap();
        s.turn_resume_at(t, Some(RESET_MS)).unwrap();
        s.set_status(t, "stopped").unwrap();
        t
    };
    assert_eq!(api.resume_due(RESET_MS).await.unwrap(), 0, "{stopped}");
    assert_eq!(user_turns(&api, stopped), 1, "nothing started on it");
    wait_resume_at(&api, stopped, None).await;
    let _ = std::fs::remove_dir_all(&dir);
}
