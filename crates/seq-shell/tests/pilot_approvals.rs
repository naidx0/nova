//! Approvals through a real Pilot launch: the turns run the way the app runs them (`run_agent` on a
//! Live, the failover drive judging every ask through the approval hub), not by driving a
//! `SessionSpec` by hand as parallel_approvals.rs and conformance.rs do. On fake Claude, fake Codex
//! and fake ACP alike, in Ask mode an edit and a delete each reach the hub's question stream with
//! the right tool and target, a Deny never runs (the file system proves it) and an Allow runs once
//! with the agent's own account of it on the thread. Codex goes through its native
//! `item/*/requestApproval` path, and Ask launches it in the read-only sandbox (#1890) so the edit
//! asks at all. Fake CLIs only; no network, no real account.
#![cfg(unix)]
use seq_mcp::HarnessServer;
use seq_shell::live::{AppHarness, Live};
use seq_shell::{Api, Emit};
use sequence_core::approval::{ApprovalHub, ApprovalRequest, Decision, Mode};
use sequence_core::detect::DetectedCli;
use sequence_core::threadstatus::ThreadStatus;
use sequence_core::Store;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;

const ASK_WAIT: Duration = Duration::from_secs(60);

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
        while let Ok((r, w)) = listener.accept().await {
            let live = live.clone();
            tokio::spawn(async move {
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

/// A turn the way the app starts one: `run_agent` in Ask, nobody reading the events live.
async fn start(api: &Api, thread: i64, agent: &str, prompt: &str, project: &Path) {
    api.run_agent(
        thread,
        prompt.into(),
        agent.into(),
        Mode::Ask,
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
}

async fn next_ask(asks: &mut UnboundedReceiver<ApprovalRequest>, what: &str) -> ApprovalRequest {
    tokio::time::timeout(ASK_WAIT, asks.recv())
        .await
        .unwrap_or_else(|_| panic!("no approval ask for {what} within {ASK_WAIT:?}"))
        .unwrap_or_else(|| panic!("asks closed before {what}"))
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

/// The last turn of `thread` closes with `result`.
async fn wait_outcome(api: &Api, thread: i64, result: &str) {
    let result = result.to_string();
    wait_for("the turn's outcome", || {
        api.store
            .lock()
            .unwrap()
            .turn_outcomes(thread)
            .unwrap()
            .last()
            .is_some_and(|o| o.result == result)
    })
    .await;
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

/// The thread's `kind="text"` bodies joined, event JSON decoded to its text.
fn text(api: &Api, thread: i64) -> String {
    api.store
        .lock()
        .unwrap()
        .messages(thread, 0, 1_000)
        .unwrap()
        .into_iter()
        .filter(|m| m.kind == "text")
        .map(|m| {
            serde_json::from_str::<Value>(&m.body)
                .ok()
                .and_then(|v| {
                    v["delta"]
                        .as_str()
                        .or_else(|| v["text"].as_str())
                        .map(String::from)
                })
                .unwrap_or(m.body)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_agents_edit_and_delete_wait_for_the_person_through_a_real_turn() {
    let dir = scratch("seq-pilot-approvals");
    std::fs::create_dir_all(dir.join("home")).unwrap();

    // fake-claude asks for a write and an `rm`, in every turn, from this list.
    let asks_file = dir.join("asks.json");
    std::fs::write(
        &asks_file,
        json!([
            ["Write", {"file_path": "{ROOT}/made.txt", "content": "made\n"}],
            ["Bash", {"command": "rm {ROOT}/stale.txt"}],
        ])
        .to_string(),
    )
    .unwrap();
    let detected = vec![
        DetectedCli {
            kind: "claude".into(),
            name: "claude".into(),
            path: fake(
                &dir,
                "fake-claude",
                &[("FAKE_ASKS_FILE", asks_file.to_string_lossy().into_owned())],
            ),
        },
        DetectedCli {
            kind: "codex".into(),
            name: "codex".into(),
            path: fake(
                &dir,
                "fake-codex",
                &[
                    (
                        "FAKE_CODEX_START",
                        dir.join("codex-start.json").to_string_lossy().into_owned(),
                    ),
                    (
                        "FAKE_CODEX_RESUME",
                        dir.join("codex-resume.json").to_string_lossy().into_owned(),
                    ),
                ],
            ),
        },
        DetectedCli {
            kind: "gemini".into(),
            name: "gemini".into(),
            path: fake(&dir, "fake-acp", &[]),
        },
    ];
    let (_live, api, mut asks) = boot(&dir, detected);

    // -- Claude: a Write and an `rm`, asked as the CLI's own can_use_tool requests. --
    let cproj = canonical(&dir.join("claude-project"));
    std::fs::write(cproj.join("stale.txt"), "old\n").unwrap();
    let ct = thread(&api, "claude", &cproj);
    let (made, stale) = (cproj.join("made.txt"), cproj.join("stale.txt"));

    // Denied: both asks reach the person, the file system stays untouched.
    start(&api, ct, "claude", "update the files please", &cproj).await;
    let q = next_ask(&mut asks, "the write").await;
    assert_eq!(q.tool, "Write", "{q:?}");
    assert_eq!(
        q.input["file_path"].as_str().unwrap_or_default(),
        made.to_string_lossy()
    );
    assert!(!made.exists(), "the write waits for the person");
    assert!(api.hub.respond(&q.id, Decision::Deny));
    let q = next_ask(&mut asks, "the delete").await;
    assert_eq!(q.tool, "Bash", "{q:?}");
    assert_eq!(
        q.input["command"].as_str().unwrap_or_default(),
        format!("rm {}", stale.display())
    );
    assert!(stale.exists(), "the delete waits for the person");
    assert!(api.hub.respond(&q.id, Decision::Deny));
    wait_outcome(&api, ct, "finished").await;
    wait_idle(&api, ct).await;
    assert!(!made.exists(), "a denied write must never happen");
    assert!(stale.exists(), "a denied delete must never happen");
    let said = text(&api, ct);
    assert!(said.contains(" call 0 Write: deny"), "{said}");
    assert!(said.contains(" call 1 Bash: deny"), "{said}");
    assert!(asks.try_recv().is_err(), "two asks, no more");

    // Allowed: the write lands once with its content, the delete runs once.
    start(&api, ct, "claude", "update the files please", &cproj).await;
    let q = next_ask(&mut asks, "the write").await;
    assert!(api.hub.respond(&q.id, Decision::Allow));
    let q = next_ask(&mut asks, "the delete").await;
    assert!(api.hub.respond(&q.id, Decision::Allow));
    wait_outcome(&api, ct, "finished").await;
    wait_idle(&api, ct).await;
    assert_eq!(std::fs::read_to_string(&made).unwrap(), "made\n");
    assert!(!stale.exists(), "the allowed delete ran");
    let said = text(&api, ct);
    assert!(said.contains(" call 0 Write: allow"), "{said}");
    assert!(said.contains(" call 1 Bash: allow"), "{said}");
    assert!(asks.try_recv().is_err(), "two asks, no more");

    // -- Codex: the app-server's own fileChange requestApproval; Ask runs it read-only (#1890). --
    let xproj = canonical(&dir.join("codex-project"));
    std::fs::write(xproj.join("stale.txt"), "old\n").unwrap();
    let xt = thread(&api, "codex", &xproj);
    let (added, stale) = (xproj.join("src/b.rs"), xproj.join("stale.txt"));

    start(&api, xt, "codex", "change files perm-delete", &xproj).await;
    let q = next_ask(&mut asks, "the patch").await;
    assert_eq!(q.tool, "Edit", "{q:?}");
    assert_eq!(q.input["paths"], json!(["src/a.rs", "src/b.rs"]), "{q:?}");
    assert!(!added.exists(), "the patch waits for the person");
    assert!(api.hub.respond(&q.id, Decision::Deny));
    let q = next_ask(&mut asks, "the delete").await;
    // A patch that deletes asks as a delete (destructive), the same as Claude's `rm`.
    assert_eq!(q.tool, "delete", "{q:?}");
    assert_eq!(q.input["paths"], json!(["stale.txt"]), "{q:?}");
    assert!(stale.exists(), "the delete waits for the person");
    assert!(api.hub.respond(&q.id, Decision::Deny));
    wait_outcome(&api, xt, "finished").await;
    wait_idle(&api, xt).await;
    assert!(!added.exists(), "a denied patch must never be applied");
    assert!(stale.exists(), "a denied delete must never happen");
    let said = text(&api, xt);
    assert!(said.contains(" patch=decline"), "{said}");
    assert!(said.contains(" rm=decline"), "{said}");

    // #1890: the run's Ask mode put Codex in its read-only sandbox, so the edit had to ask.
    let start_json: Value = serde_json::from_str(
        &std::fs::read_to_string(dir.join("codex-start.json"))
            .expect("Codex's thread/start params were captured"),
    )
    .unwrap();
    assert_eq!(
        start_json["sandbox"], "read-only",
        "Ask launches Codex read-only so every write asks: {start_json}"
    );
    assert_eq!(start_json["approvalPolicy"], "on-request", "{start_json}");

    start(&api, xt, "codex", "change files perm-delete", &xproj).await;
    let q = next_ask(&mut asks, "the patch").await;
    assert!(api.hub.respond(&q.id, Decision::Allow));
    let q = next_ask(&mut asks, "the delete").await;
    assert!(api.hub.respond(&q.id, Decision::Allow));
    wait_outcome(&api, xt, "finished").await;
    wait_idle(&api, xt).await;
    assert_eq!(std::fs::read_to_string(&added).unwrap(), "line1\nline2\n");
    assert!(!stale.exists(), "the allowed delete ran");
    let said = text(&api, xt);
    assert!(said.contains(" patch=accept"), "{said}");
    assert!(said.contains(" rm=accept"), "{said}");
    assert!(asks.try_recv().is_err(), "two asks per turn, no more");

    // -- ACP: request_permission asks whose kind is the tool, applied only on allow. --
    let aproj = canonical(&dir.join("acp-project"));
    std::fs::write(aproj.join("stale.txt"), "old\n").unwrap();
    let at = thread(&api, "gemini", &aproj);
    let (made, stale) = (aproj.join("made.txt"), aproj.join("stale.txt"));

    start(&api, at, "gemini", "perm-edit perm-delete", &aproj).await;
    let q = next_ask(&mut asks, "the edit").await;
    // ACP asks carry the toolCall's kind, title, raw input and file locations into the approval card.
    assert_eq!(q.tool, "edit", "{q:?}");
    assert_eq!(q.label, "Edit made.txt", "{q:?}");
    assert_eq!(q.input["file_path"], "made.txt", "{q:?}");
    assert_eq!(q.input["paths"][0], made.to_str().unwrap(), "{q:?}");
    assert!(!made.exists(), "the write waits for the person");
    assert!(api.hub.respond(&q.id, Decision::Deny));
    let q = next_ask(&mut asks, "the delete").await;
    assert_eq!(q.tool, "delete", "{q:?}");
    assert_eq!(q.label, "Delete stale.txt", "{q:?}");
    assert!(stale.exists(), "the delete waits for the person");
    assert!(api.hub.respond(&q.id, Decision::Deny));
    wait_outcome(&api, at, "finished").await;
    wait_idle(&api, at).await;
    assert!(!made.exists(), "a denied write must never happen");
    assert!(stale.exists(), "a denied delete must never happen");
    let said = text(&api, at);
    assert!(said.contains(" edit=reject"), "{said}");
    assert!(said.contains(" delete=reject"), "{said}");

    start(&api, at, "gemini", "perm-edit perm-delete", &aproj).await;
    let q = next_ask(&mut asks, "the edit").await;
    assert!(api.hub.respond(&q.id, Decision::Allow));
    let q = next_ask(&mut asks, "the delete").await;
    assert!(api.hub.respond(&q.id, Decision::Allow));
    wait_outcome(&api, at, "finished").await;
    wait_idle(&api, at).await;
    assert_eq!(std::fs::read_to_string(&made).unwrap(), "made\n");
    assert!(!stale.exists(), "the allowed delete ran");
    let said = text(&api, at);
    assert!(said.contains(" edit=allow"), "{said}");
    assert!(said.contains(" delete=allow"), "{said}");
    assert!(asks.try_recv().is_err(), "two asks per turn, no more");

    let _ = std::fs::remove_dir_all(&dir);
}

/// A turn that holds its workspace's Ask rule starts Codex so that it asks, through the app's own launch (`run_agent`):
/// on Full access in a folder of a workspace that asks before deleting, Codex starts on `untrusted`, not `never`, which
/// would run every command unasked. Control: the same turn in a workspace with no rule starts it on `never`.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_codex_turn_that_holds_an_ask_rule_starts_codex_so_that_it_asks() {
    for (tag, settings, want) in [
        ("rule", json!({ "rules": { "delete": "ask" } }), "untrusted"),
        ("none", json!({}), "never"),
    ] {
        let dir = scratch(&format!("seq-ask-rule-{tag}"));
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let capture = dir.join("codex-start.json");
        let detected = vec![DetectedCli {
            kind: "codex".into(),
            name: "codex".into(),
            path: fake(
                &dir,
                "fake-codex",
                &[("FAKE_CODEX_START", capture.to_string_lossy().into_owned())],
            ),
        }];
        let (_live, api, _asks) = boot(&dir, detected);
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
            s.app_settings_set(Some(&ws), &settings).unwrap();
        }
        let t = thread(&api, "codex", &project);
        api.run_agent(
            t,
            "hello".into(),
            "codex".into(),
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
        let got: Value = serde_json::from_str(
            &std::fs::read_to_string(&capture).expect("Codex's thread/start params were captured"),
        )
        .unwrap();
        assert_eq!(got["approvalPolicy"], want, "{tag}: {got}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
