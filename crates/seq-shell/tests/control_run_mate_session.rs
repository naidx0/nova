//! #595: an assigned control task runs as the teammate's turn on the Session engine, the way a group
//! chat member's reply already does (#547): the hub judges every tool call, the CLI runs in full auto
//! (`bypassPermissions`, Dec 4), and a run engine that has not started fails closed.
#![cfg(any(windows, target_os = "linux"))]
use sequence_core::approval::{ApprovalHub, Decision, Mode};
use sequence_core::control::ControlItem;
use sequence_core::detect::DetectedCli;
use sequence_core::members::{Loopback, Role};
use sequence_core::sync::Mutex;
use sequence_core::teammates::Teammate;
use sequence_core::Store;
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::mpsc;

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("seq-mate-task-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A launcher that runs the fake CLI with `env` set, as live.rs's test helper builds one.
fn fake_with_env(dir: &std::path::Path, name: &str, env: &[(&str, String)]) -> PathBuf {
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(name);
    if cfg!(windows) {
        let path = dir.join(format!("{name}.cmd"));
        let mut body = String::from("@echo off\r\n");
        for (k, v) in env {
            body.push_str(&format!("set {k}={v}\r\n"));
        }
        body.push_str(&format!("python \"{}\" %*\r\n", script.display()));
        std::fs::write(&path, body).unwrap();
        path
    } else {
        let path = dir.join(name);
        let mut body = String::from("#!/bin/sh\n");
        for (k, v) in env {
            body.push_str(&format!("export {k}='{v}'\n"));
        }
        body.push_str(&format!("exec python3 '{}' \"$@\"\n", script.display()));
        std::fs::write(&path, body).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        path
    }
}

/// The app: a store, a hub and the fake Claude as the only agent, plus an automation already
/// assigned to `mate:ada` on a real project folder. `engine`: the run engine is wired in or not.
struct TaskApp {
    dir: PathBuf,
    api: Arc<seq_shell::Api>,
    project: String,
    item: String,
    questions: mpsc::UnboundedReceiver<sequence_core::asks::ApprovalRequest>,
}

fn task_app(tag: &str, mode: Mode, engine: bool) -> TaskApp {
    let dir = scratch(tag);
    let project_dir = dir.join("project");
    std::fs::create_dir_all(&project_dir).unwrap();
    let asks = dir.join("asks.json");
    let write = json!([["Write", { "file_path": "{ROOT}/out.txt", "content": "made\n" }]]);
    std::fs::write(&asks, write.to_string()).unwrap();
    let env = [
        ("FAKE_ASKS_FILE", asks),
        ("FAKE_ARG_CAPTURE", dir.join("argv")),
    ]
    .map(|(k, v)| (k, v.to_string_lossy().into_owned()));
    let claude = fake_with_env(&dir, "fake-claude", &env);
    let (hub, questions) = ApprovalHub::new(mode);
    let detected = DetectedCli {
        kind: "claude".into(),
        name: "claude".into(),
        path: claude,
    };
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let runs = Arc::new(sequence_core::runs::RunRegistry::default());
    let live = seq_shell::live::Live::new_in(
        store.clone(),
        hub.clone(),
        runs.clone(),
        dir.join("approvals.sock"),
        dir.join("seqd-not-built.exe"),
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
    if engine {
        api.live.set(live.clone()).ok();
        live.api.set(Arc::downgrade(&api)).ok();
    }
    let (project, item) = {
        let s = api.store.lock().unwrap();
        let project = project_dir.to_string_lossy().into_owned();
        s.ensure_owner(&project, "rae", "Rae").unwrap();
        let net = Loopback::default();
        let inv = s
            .invite(&net, &project, "rae", "kim", Role::Member)
            .unwrap();
        let ada: Teammate =
            serde_json::from_value(json!({ "id": "ada", "name": "Ada", "agent": "claude" }))
                .unwrap();
        s.accept_invite(&net, &inv.code, "kim", "Kim", &[ada])
            .unwrap();
        let item: ControlItem =
            serde_json::from_value(json!({ "kind": "automation", "name": "Nightly triage",
                "data": { "prompt": "write the file" } }))
            .unwrap();
        let item = s.control_put(&project, &item).unwrap();
        s.control_assign_mate(&project, &item.id, "rae", "mate:ada")
            .unwrap();
        (project, item.id)
    };
    TaskApp {
        dir,
        api,
        project,
        item,
        questions,
    }
}

/// Turns "Pilots decide" off: a Pilot's own permission and the rule's mode decide what asks.
fn pilots_do_not_decide(t: &TaskApp) {
    let s = t.api.store.lock().unwrap();
    assert!(seq_shell::live::pilots_decide(&s), "a fresh profile");
    let mut d = s.pilot_defaults().unwrap();
    d.permission = Some(sequence_core::pilots::Permission::AskFirst);
    s.set_pilot_defaults(&d).unwrap();
    assert!(!seq_shell::live::pilots_decide(&s));
}

/// The fake's captured argv (one argument a line) starts Claude in full auto.
fn full_auto(args: &str) -> bool {
    let lines: Vec<&str> = args.lines().collect();
    lines
        .windows(2)
        .any(|w| w == ["--permission-mode", "bypassPermissions"])
}

fn run(t: &TaskApp) -> tokio::task::JoinHandle<seq_shell::R<serde_json::Value>> {
    let (api, project, item) = (t.api.clone(), t.project.clone(), t.item.clone());
    tokio::spawn(async move { api.control_run_mate(project, item, "rae".into()).await })
}

/// An assigned control task under an Ask rule makes a write: exactly one request lands in the hub
/// and the file is not written until the person allows it. In Skip the same task runs without a
/// question. Changed contract (Dec 4, full auto: each agent runs on its own permissions): the task is
/// the person's own run, so its Session starts Claude with `--permission-mode bypassPermissions` in
/// both. With no run engine started the task refuses, closed. Was
/// control_run_mate_asks_the_hub_and_never_bypasses (no `bypassPermissions` on a Session run).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn control_run_mate_runs_a_full_auto_session_turn() {
    // Ask: the write waits on the person's Allow.
    let mut t = task_app("ask", Mode::Ask, true);
    // A fresh profile's Pilots approve on their own; the Ask rule is this test's subject, so that switch is off.
    pilots_do_not_decide(&t);
    let mut task = run(&t);
    let argv = || std::fs::read_to_string(t.dir.join("argv")).unwrap_or_default();
    let questions = &mut t.questions;
    let asked = async {
        tokio::select! {
            q = questions.recv() => q.expect("the hub's question"),
            r = &mut task => panic!("the task ended without asking the hub: {r:?}; argv: {}", argv()),
        }
    };
    let q = tokio::time::timeout(std::time::Duration::from_secs(60), asked)
        .await
        .expect("a question in 60 s");
    let out = t.dir.join("project").join("out.txt");
    assert!(!out.exists(), "the write waits for the person");
    assert_eq!(q.tool, "Write", "{q:?}");
    t.api.hub.respond(&q.id, Decision::Allow);
    let ran = tokio::time::timeout(std::time::Duration::from_secs(60), task)
        .await
        .expect("the task ended")
        .unwrap()
        .unwrap();
    assert_eq!(ran["reply"]["member_id"], "mate:ada", "{ran}");
    assert!(
        ran["reply"]["body"]
            .as_str()
            .unwrap_or_default()
            .contains("call 0 Write: allow"),
        "{ran}"
    );
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "made\n");
    assert!(t.questions.try_recv().is_err(), "exactly one question");
    let args = argv();
    let pairs: Vec<&str> = args.lines().collect();
    assert!(
        pairs
            .windows(2)
            .any(|w| w == ["--input-format", "stream-json"]),
        "a Session run, not a one-shot -p spec: {args}"
    );
    assert!(full_auto(&args), "{args}");
    let _ = std::fs::remove_dir_all(&t.dir);

    // Skip: the hub allows without a question; the CLI runs in full auto as well.
    let t = task_app("skip", Mode::Skip, true);
    let ran = tokio::time::timeout(std::time::Duration::from_secs(60), run(&t))
        .await
        .expect("the task ended")
        .unwrap()
        .unwrap();
    assert!(
        ran["reply"]["body"]
            .as_str()
            .unwrap_or_default()
            .contains("call 0 Write: allow"),
        "{ran}"
    );
    let args = std::fs::read_to_string(t.dir.join("argv")).unwrap_or_default();
    assert!(full_auto(&args), "{args}");
    let _ = std::fs::remove_dir_all(&t.dir);

    // No run engine: the task refuses closed and the item records why.
    let t = task_app("no-engine", Mode::Ask, false);
    let err = run(&t).await.unwrap().unwrap_err();
    assert!(err.contains("run engine has not started"), "{err}");
    let last = t
        .api
        .store
        .lock()
        .unwrap()
        .control_item(&t.project, &t.item)
        .unwrap()
        .data["last_run"]
        .clone();
    assert!(last["thread_id"].as_i64().unwrap() > 0, "{last}");
    assert!(last["error"].is_string(), "{last}");
    let _ = std::fs::remove_dir_all(&t.dir);
}

/// Why the test above gets no question: a fresh profile has "Pilots decide" on
/// (`PilotDefaults::default`), so the task's run approves on its own. With the switch off, the same
/// task's write is the person's question.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_same_task_asks_the_hub_once_pilots_do_not_decide() {
    let mut t = task_app("ask-first", Mode::Ask, true);
    pilots_do_not_decide(&t);
    let mut task = run(&t);
    let questions = &mut t.questions;
    let asked = async {
        tokio::select! {
            q = questions.recv() => q.expect("the hub's question"),
            r = &mut task => panic!("the task ended without asking the hub: {r:?}"),
        }
    };
    let q = tokio::time::timeout(std::time::Duration::from_secs(60), asked)
        .await
        .expect("a question in 60 s");
    assert_eq!(q.tool, "Write", "{q:?}");
    t.api.hub.respond(&q.id, Decision::Allow);
    let ran = tokio::time::timeout(std::time::Duration::from_secs(60), task)
        .await
        .expect("the task ended")
        .unwrap()
        .unwrap();
    assert!(
        ran["reply"]["body"]
            .as_str()
            .unwrap_or_default()
            .contains("call 0 Write: allow"),
        "{ran}"
    );
    let _ = std::fs::remove_dir_all(&t.dir);
}
