//! Approvals through a real Pilot launch: the turns run the way the app runs them (`run_agent` on a
//! Live, the failover drive judging every ask through the approval hub), not by driving a
//! `SessionSpec` by hand as parallel_approvals.rs and conformance.rs do. On fake Claude, fake Codex
//! and fake ACP alike, in Ask mode an edit and a delete each reach the hub's question stream with
//! the right tool and target, a Deny never runs (the file system proves it) and an Allow runs once
//! with the agent's own account of it on the thread. Codex goes through its native
//! `item/*/requestApproval` path, and Ask launches it in the read-only sandbox (#1890) so the edit
//! asks at all. Fake CLIs only; no network, no real account.
#![cfg(unix)]
use crate::journey_delegate_failover::{run_of, turn_said};
use seq_mcp::HarnessServer;
use seq_shell::live::{AppHarness, Live};
use seq_shell::{Api, Emit};
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::asks::ApprovalRequest;
use sequence_core::detect::DetectedCli;
use sequence_core::sync::Mutex;
use sequence_core::threadstatus::ThreadStatus;
use sequence_core::Store;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;

fn bin(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(name)
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A launcher for fake `name` with `env` exported (same shape as the other shell tests').
fn fake(dir: &Path, name: &str, env: &[(&str, String)]) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    let mut body = String::from("#!/bin/sh\n");
    for (k, v) in env {
        body.push_str(&format!("export {k}='{v}'\n"));
    }
    body.push_str(&format!("exec python3 '{}' \"$@\"\n", bin(name).display()));
    std::fs::write(&path, body).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// `seqd mcp --socket` for tests: the fake CLIs spawn it as their `seq` MCP server from
/// `--mcp-config`/mcp_servers. It names the run it was started for, then pipes the CLI's stdio
/// through (same shim as journey_delegate_failover.rs).
fn seqd(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join("seqd");
    std::fs::write(
        &path,
        r#"#!/usr/bin/env python3
import json, os, socket, sys, threading
a = sys.argv[1:]
s = socket.socket(socket.AF_UNIX)
s.connect(a[a.index("--socket") + 1])
caller = {"run_id": a[a.index("--run") + 1], "depth": int(a[a.index("--depth") + 1])}
s.sendall((json.dumps(caller) + "\n").encode())
def feed():
    try:
        while True:
            b = os.read(0, 65536)
            if not b:
                break
            s.sendall(b)
    except OSError:
        pass
    try:
        s.shutdown(socket.SHUT_WR)
    except OSError:
        pass
threading.Thread(target=feed, daemon=True).start()
try:
    while True:
        b = s.recv(65536)
        if not b:
            break
        sys.stdout.buffer.write(b)
        sys.stdout.buffer.flush()
except OSError:
    pass
"#,
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// The app side of the harness socket, as `seq_mcp::serve_socket` is in the app: one server per
/// connection, the shim's first line naming the run it stands in for.
fn serve_seq(live: &Arc<Live>, socket: PathBuf) {
    let listener = sequence_core::ipc::bind(&socket).expect("harness socket binds");
    let live = live.clone();
    tokio::spawn(async move {
        while let Ok(conn) = listener.accept().await {
            let live = live.clone();
            tokio::spawn(async move {
                let Ok((r, w)) = conn.authenticate().await else {
                    return;
                };
                use rmcp::ServiceExt;
                let mut br = tokio::io::BufReader::new(r);
                let Some(line) =
                    sequence_core::ipc::bounded_line(&mut br, sequence_core::ipc::REQUEST_LINE_MAX)
                        .await
                else {
                    return;
                };
                let v: Value = serde_json::from_str(&line).unwrap_or_default();
                let caller = seq_mcp::Caller {
                    run_id: v["run_id"].as_str().unwrap_or_default().to_string(),
                    depth: v["depth"].as_u64().unwrap_or_default() as u32,
                };
                let h: Arc<dyn seq_mcp::Harness> = Arc::new(AppHarness(live));
                let server = HarnessServer::new(h, caller, seq_mcp::DEFAULT_MAX_DEPTH);
                if let Ok(running) = server.serve((br, w)).await {
                    let _ = running.waiting().await;
                }
            });
        }
    });
}

fn boot(
    dir: &Path,
    detected: Vec<DetectedCli>,
) -> (Arc<Live>, Arc<Api>, UnboundedReceiver<ApprovalRequest>) {
    let (hub, asks) = ApprovalHub::new(Mode::Ask);
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let runs = Arc::new(sequence_core::runs::RunRegistry::default());
    let socket = dir.join("harness.sock");
    let live = Live::new_in(
        store.clone(),
        hub,
        runs.clone(),
        socket.clone(),
        seqd(dir),
        Arc::new(seq_shell::NoEvents),
        dir.join("data"),
        dir.join("home"),
        Box::new(move || detected.clone()),
    );
    serve_seq(&live, socket.clone());
    let api = Arc::new(Api {
        store,
        trace_db_path: None,
        hub: live.hub.clone(),
        socket,
        runs,
        events: Arc::new(seq_shell::NoEvents),
        live: Default::default(),
    });
    api.live.set(live.clone()).ok();
    live.api.set(Arc::downgrade(&api)).ok();
    (live, api, asks)
}

fn quiet() -> Emit {
    Arc::new(|_| false)
}

/// `dir` as the turn resolves it: settings are keyed by the canonical project folder.
fn canonical(dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::canonicalize(dir).unwrap()
}

fn thread(api: &Api, agent: &str, project: &Path) -> i64 {
    api.store
        .lock()
        .unwrap()
        .create_thread_as(agent, agent, None, "chat", Some(&project.to_string_lossy()))
        .unwrap()
}

/// `want` becomes true inside a generous bound (fake CLIs answer in ms; never a fixed sleep).
async fn wait_for(what: &str, mut want: impl FnMut() -> bool) {
    for _ in 0..1200 {
        if want() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timed out waiting for {what}");
}

async fn wait_idle(api: &Api, thread: i64) {
    wait_for("the turn to end", || {
        !api.store
            .lock()
            .unwrap()
            .thread(thread)
            .unwrap()
            .is_some_and(|t| ThreadStatus::parse(&t.status).is_some_and(ThreadStatus::is_working))
    })
    .await;
}

/// Changed contract (Dec 4, full auto: each agent runs on its own permissions and Nova adds none of its own), through the
/// app's own launch: a turn of the person's own starts Codex on `never` with no sandbox, on Auto in a workspace that asks
/// before deleting as on Full access with no rule; a turn from the person's own paired computer is theirs, full auto, with
/// the person's saved launch arguments (Settings, Providers). A friend's turn (a peer's prompt) never starts Codex: it
/// would load the person's own Codex rules, hooks and reviewer, which answer a friend's calls unasked, so the thread says
/// why and nothing is spawned (`seq_providers::refusal_for`). Was a_codex_turn_starts_full_auto_and_a_friends_turn_starts_it_asking
/// (a friend's Codex in `workspace-write`, which read anywhere and ran the person's allow rules unsandboxed).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_codex_turn_starts_full_auto_and_a_friends_turn_is_refused() {
    let full = ("never", "danger-full-access");
    for (tag, mode, settings, peer, device, want) in [
        (
            "auto-rule",
            Mode::Auto,
            json!({ "rules": { "delete": "ask" } }),
            false,
            false,
            full,
        ),
        ("skip-none", Mode::Skip, json!({}), false, false, full),
        (
            "friend",
            Mode::Auto,
            json!({}),
            true,
            false,
            ("on-request", "workspace-write"),
        ),
        ("device", Mode::Auto, json!({}), true, true, full),
    ] {
        let dir = scratch(&format!("seq-full-auto-{tag}"));
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let capture = dir.join("codex-start.json");
        let spawns = dir.join("spawns.jsonl");
        let detected = vec![DetectedCli {
            kind: "codex".into(),
            name: "codex".into(),
            path: fake(
                &dir,
                "fake-codex",
                &[
                    ("FAKE_CODEX_START", capture.to_string_lossy().into_owned()),
                    ("FAKE_SPAWN_LOG", spawns.to_string_lossy().into_owned()),
                ],
            ),
        }];
        let (_live, api, _asks) = boot(&dir, detected);
        api.provider_launch_args_set("codex".into(), "--profile work".into())
            .unwrap();
        let project = canonical(&dir.join("project"));
        {
            let s = api.store.lock().unwrap();
            let ws = s.create_workspace("Studio", "me").unwrap().id;
            s.workspace_link(
                &ws,
                "me",
                sequence_core::workspaces::LinkKind::Project,
                project.to_str().unwrap(),
            )
            .unwrap();
            // Contract change (full auto): a workspace's `rules` are no setting now, so an older build's are stored raw.
            s.set_kv(&format!("settings.workspace.{ws}"), &settings.to_string())
                .unwrap();
        }
        let t = thread(&api, "codex", &project);
        let started = seq_shell::start_turn(
            &api,
            seq_shell::Turn {
                thread_id: t,
                prompt: "hello".into(),
                agent: "codex".into(),
                mode,
                model: None,
                effort: None,
                project: Some(project.to_string_lossy().into_owned()),
                unattended: false,
                role: None,
                peer,
                device,
                teammate: None,
                class: seq_usage::RunClass::ChatTurn,
            },
            quiet(),
            None,
        )
        .await;
        if peer && !device {
            let why = started.expect_err("a friend's Codex turn is refused");
            assert!(
                why.contains("Codex would run a friend's prompt under your own Codex rules"),
                "{tag}: {why}"
            );
            assert!(
                !capture.exists() && !spawns.exists(),
                "{tag}: Codex never started"
            );
            continue;
        }
        started.unwrap();
        wait_idle(&api, t).await;
        let got: Value = serde_json::from_str(
            &std::fs::read_to_string(&capture).expect("Codex's thread/start params were captured"),
        )
        .unwrap();
        assert_eq!(
            (got["approvalPolicy"].as_str(), got["sandbox"].as_str()),
            (Some(want.0), Some(want.1)),
            "{tag}: {got}"
        );
        let spawned: Value = serde_json::from_str(
            std::fs::read_to_string(&spawns)
                .expect("Codex's argv was logged")
                .lines()
                .next()
                .unwrap(),
        )
        .unwrap();
        let argv: Vec<&str> = spawned["argv"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap())
            .collect();
        assert_eq!(argv.first(), Some(&"app-server"), "{tag}: {argv:?}");
        if peer && !device {
            assert!(!argv.contains(&"--profile"), "{tag}: {argv:?}");
        } else {
            assert_eq!(
                argv[argv.len() - 2..],
                ["--profile", "work"],
                "{tag}: {argv:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A run that only reads stays read only on an agent Nova cannot start read only: an ACP agent (Gemini, OpenCode, Grok)
/// has no read-only switch of its own, so the hub refuses its edit and delete asks for a read only Pilot, with no
/// question, and the file system stays as it was. Control: a plain Pilot's same asks run at once (full auto).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_read_only_pilot_on_an_acp_agent_is_refused_its_edit_and_delete_with_no_question() {
    let dir = scratch("seq-acp-read-only-pilot");
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let detected = vec![DetectedCli {
        kind: "gemini".into(),
        name: "gemini".into(),
        path: fake(&dir, "fake-acp", &[]),
    }];
    let (_live, api, mut asks) = boot(&dir, detected);
    {
        let s = api.store.lock().unwrap();
        for id in ["scout", "ada"] {
            let t: sequence_core::teammates::Teammate =
                serde_json::from_value(json!({ "id": id, "name": id, "agent": "gemini" })).unwrap();
            s.put_teammate(&t).unwrap();
        }
        s.pilot_set("scout", &json!({ "permission": "read_only" }))
            .unwrap();
    }
    for (id, wrote) in [("scout", false), ("ada", true)] {
        let project = canonical(&dir.join(format!("{id}-project")));
        std::fs::write(project.join("stale.txt"), "old\n").unwrap();
        let t = api
            .store
            .lock()
            .unwrap()
            .create_thread_as(id, "gemini", None, "chat", Some(&project.to_string_lossy()))
            .unwrap();
        seq_shell::start_turn(
            &api,
            seq_shell::Turn {
                thread_id: t,
                prompt: "perm-edit perm-delete".into(),
                agent: "gemini".into(),
                mode: Mode::Skip,
                model: None,
                effort: None,
                project: Some(project.to_string_lossy().into_owned()),
                unattended: false,
                role: None,
                peer: false,
                device: false,
                teammate: Some(id.into()),
                class: seq_usage::RunClass::ChatTurn,
            },
            quiet(),
            None,
        )
        .await
        .unwrap();
        wait_idle(&api, t).await;
        let rows = api.store.lock().unwrap().messages(t, 0, 200).unwrap();
        assert_eq!(project.join("made.txt").exists(), wrote, "{id}: {rows:?}");
        assert_eq!(!project.join("stale.txt").exists(), wrote, "{id}: {rows:?}");
        let answer = if wrote { "allow" } else { "reject" };
        let turn = run_of(&rows, "perm-edit perm-delete");
        assert!(
            turn_said(&rows, turn, &format!(" edit={answer}")),
            "{id}: {rows:?}"
        );
        assert!(
            turn_said(&rows, turn, &format!(" delete={answer}")),
            "{id}: {rows:?}"
        );
        assert!(asks.try_recv().is_err(), "{id}: nobody was asked");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A read only run grants a seq ask's reported name only with a read kind on a call it may make: the same `inbox`
/// read is allowed bound to the server with a read kind, refused bound under a write kind, and refused on a title
/// alone — the agent's report is metadata, not proof. Only the allowed ask really calls the tool. Control: a plain
/// Pilot's same asks all run (full auto).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_read_only_run_takes_a_seq_ask_only_from_a_bound_name_and_a_read_kind() {
    let dir = scratch("seq-acp-read-only-seq-ask");
    std::fs::create_dir_all(dir.join("home")).unwrap();
    let detected = vec![DetectedCli {
        kind: "gemini".into(),
        name: "gemini".into(),
        path: fake(&dir, "fake-acp", &[]),
    }];
    let (_live, api, mut asks) = boot(&dir, detected);
    {
        let s = api.store.lock().unwrap();
        for id in ["scout", "ada"] {
            let t: sequence_core::teammates::Teammate =
                serde_json::from_value(json!({ "id": id, "name": id, "agent": "gemini" })).unwrap();
            s.put_teammate(&t).unwrap();
        }
        s.pilot_set("scout", &json!({ "permission": "read_only" }))
            .unwrap();
    }
    for (id, reads) in [("scout", 1), ("ada", 3)] {
        let project = canonical(&dir.join(format!("{id}-project")));
        let t = api
            .store
            .lock()
            .unwrap()
            .create_thread_as(id, "gemini", None, "chat", Some(&project.to_string_lossy()))
            .unwrap();
        seq_shell::start_turn(
            &api,
            seq_shell::Turn {
                thread_id: t,
                prompt: "perm-seq".into(),
                agent: "gemini".into(),
                mode: Mode::Skip,
                model: None,
                effort: None,
                project: Some(project.to_string_lossy().into_owned()),
                unattended: false,
                role: None,
                peer: false,
                device: false,
                teammate: Some(id.into()),
                class: seq_usage::RunClass::ChatTurn,
            },
            quiet(),
            None,
        )
        .await
        .unwrap();
        wait_idle(&api, t).await;
        let rows = api.store.lock().unwrap().messages(t, 0, 200).unwrap();
        let turn = run_of(&rows, "perm-seq");
        let (read, title, del) = if reads == 1 {
            ("allow", "reject", "reject")
        } else {
            ("allow", "allow", "allow")
        };
        assert!(
            turn_said(&rows, turn, &format!(" seqread={read}")),
            "{id}: {rows:?}"
        );
        assert!(
            turn_said(&rows, turn, &format!(" seqtitle={title}")),
            "{id}: {rows:?}"
        );
        assert!(
            turn_said(&rows, turn, &format!(" seqdel={del}")),
            "{id}: {rows:?}"
        );
        // Every call in the thread counts, whichever row or run it landed in.
        let calls: usize = (rows.iter())
            .map(|m| m.body.matches(" inbox=").count())
            .sum();
        assert_eq!(
            calls, reads,
            "{id}: only the allowed asks may call: {rows:?}"
        );
        assert!(asks.try_recv().is_err(), "{id}: nobody was asked");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
