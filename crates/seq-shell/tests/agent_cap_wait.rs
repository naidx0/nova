//! 1054 follow-up: a chat turn waiting for the machine-wide agent cap is visible as queued work, takes its slot when
//! one frees, and a Stop before that settles it as stopped rather than failed. One integration binary owns this
//! process's global limiter; fake CLIs only.
#![cfg(unix)]
use seq_shell::live::Live;
use sequence_core::agent_slots::global;
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::detect::DetectedCli;
use sequence_core::sync::Mutex;
use sequence_core::threadtools::MAX_DEPTH;
use sequence_core::Store;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

#[derive(Default)]
struct Captured(Mutex<Vec<(String, Value)>>);

impl seq_shell::Events for Captured {
    fn emit(&self, topic: &str, payload: Value) {
        let mut payload = payload;
        if topic == "thread://agent_slot" {
            let tid = payload["thread_id"].as_i64().unwrap();
            payload["observed_wait"] = global().is_waiting(tid).into();
        }
        self.0.lock().unwrap().push((topic.into(), payload));
    }
}

impl Captured {
    fn take(&self, topic: &str) -> Option<Value> {
        let mut events = self.0.lock().unwrap();
        let at = events.iter().position(|(t, _)| t == topic)?;
        Some(events.remove(at).1)
    }
}

fn fake_claude(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-claude");
    let path = dir.join("fake-claude");
    std::fs::write(
        &path,
        format!("#!/bin/sh\nexec python3 '{}' \"$@\"\n", script.display()),
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn boot(dir: &Path, claude: PathBuf) -> (Arc<seq_shell::Api>, Arc<Captured>) {
    let events = Arc::new(Captured::default());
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
        events.clone(),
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
        events: events.clone(),
        live: Default::default(),
    });
    api.live.set(live.clone()).ok();
    live.api.set(Arc::downgrade(&api)).ok();
    (api, events)
}

fn quiet() -> seq_shell::Emit {
    Arc::new(|_| false)
}

async fn wait_status(api: &seq_shell::Api, thread: i64, want: &str) {
    for _ in 0..500 {
        let status = api
            .store
            .lock()
            .unwrap()
            .thread(thread)
            .unwrap()
            .map(|t| t.status);
        if status.as_deref() == Some(want) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("thread never became {want}");
}

async fn wait_event(events: &Captured, topic: &str) -> Value {
    for _ in 0..500 {
        if let Some(payload) = events.take(topic) {
            return payload;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("never saw {topic}");
}

fn fill_cap() -> Vec<sequence_core::agent_slots::Slot> {
    std::iter::from_fn(|| global().try_acquire(MAX_DEPTH as u32)).collect()
}

fn start(
    api: Arc<seq_shell::Api>,
    thread: i64,
    project: String,
) -> tokio::task::JoinHandle<Result<(), String>> {
    tokio::spawn(async move {
        api.run_agent(
            thread,
            "say hi".into(),
            "claude".into(),
            Mode::Skip,
            None,
            None,
            Some(project),
            None,
            None,
            None,
            quiet(),
        )
        .await
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_global_cap_wait_is_queued_then_acquired_or_stopped() {
    let dir = std::env::temp_dir().join(format!("seq-cap-wait-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let project = dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let project = project.to_string_lossy().into_owned();
    let (api, events) = boot(&dir, fake_claude(&dir));
    let pool = global();
    let mut held = fill_cap();
    assert_eq!(pool.running(), pool.cap(), "precondition: the cap is full");

    // A wait is visible as queued work with the machine-wide depth, then acquires when slots free.
    let first = api
        .store
        .lock()
        .unwrap()
        .create_thread("first", "claude", None)
        .unwrap();
    let waiting = |id: i64| {
        let detail = api.v2_thread_detail(id.to_string()).unwrap();
        serde_json::to_value(detail).unwrap()["waiting_for_agent_slot"].clone()
    };
    let queued_only = {
        let store = api.store.lock().unwrap();
        let id = store.create_thread("queued", "claude", None).unwrap();
        store.set_status(id, "queued").unwrap();
        id
    };
    assert_eq!(
        waiting(queued_only),
        false,
        "queued alone is not a slot wait"
    );
    let first_run = start(api.clone(), first, project.clone());
    let mut queued = false;
    for _ in 0..500 {
        if api
            .store
            .lock()
            .unwrap()
            .thread(first)
            .unwrap()
            .is_some_and(|t| t.status == "queued")
        {
            queued = true;
            break;
        }
        if first_run.is_finished() {
            panic!(
                "the first turn ended before queueing: {:?}",
                first_run.await
            );
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(queued, "thread never became queued");
    let notice = wait_event(&events, "thread://agent_slot").await;
    assert_eq!(notice["thread_id"], first);
    assert_eq!(notice["running"], pool.cap());
    assert_eq!(notice["cap"], pool.cap());
    assert!(pool.is_waiting(first));
    assert_eq!(notice["observed_wait"], true);
    assert_eq!(waiting(first), true);
    // All other holders are leaves, so freeing one slot admits the root.
    drop(held.pop().unwrap());
    tokio::time::timeout(Duration::from_secs(5), first_run)
        .await
        .expect("the queued turn opens once slots free")
        .unwrap()
        .unwrap();
    wait_status(&api, first, "done").await;
    assert_eq!(
        events.take("thread://agent_slot").unwrap()["observed_wait"],
        false
    );
    assert_eq!(waiting(first), false);

    // Reclaim the first CLI if it stayed warm. Otherwise the second turn could reclaim it and start before Stop.
    held.push(
        tokio::time::timeout(Duration::from_secs(5), pool.acquire_unthreaded())
            .await
            .expect("the first turn frees its slot or yields it from the warm pool"),
    );
    assert_eq!(held.len(), pool.cap(), "the test holds every slot");
    assert_eq!(pool.running(), pool.cap(), "precondition: full again");
    let second = api
        .store
        .lock()
        .unwrap()
        .create_thread("second", "claude", None)
        .unwrap();
    let second_run = start(api.clone(), second, project.clone());
    wait_status(&api, second, "queued").await;
    let notice = wait_event(&events, "thread://agent_slot").await;
    assert_eq!(notice["thread_id"], second);
    assert_eq!(notice["observed_wait"], true);
    assert_eq!(waiting(second), true);
    assert_eq!(waiting(first), false);
    api.stop_agent(second, None);
    tokio::time::timeout(Duration::from_secs(5), second_run)
        .await
        .expect("the queued turn stops instead of hanging")
        .unwrap()
        .unwrap();
    // Changed contract (lane K2): a thread the person stopped is stored `stopped`, no longer `done`.
    wait_status(&api, second, "stopped").await;
    assert_eq!(
        events.take("thread://agent_slot").unwrap()["observed_wait"],
        false
    );
    assert_eq!(waiting(second), false);
    assert!(!pool.is_waiting(second), "the waiting guard unregisters");
    let messages = api.store.lock().unwrap().messages(second, 0, 100).unwrap();
    assert!(
        messages
            .iter()
            .any(|m| m.kind == "exit" && m.body.contains("\"termination\":\"stopped\"")),
        "a stopped exit is stored: {messages:?}"
    );
    assert!(
        !messages.iter().any(|m| m.kind == "error"),
        "a clean stop is not an open failure: {messages:?}"
    );
    drop(held);
    let _ = std::fs::remove_dir_all(&dir);
}
