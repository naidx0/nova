//! An installed plugin's tool through a real agent turn — the gap `seq-mcp/tests/plugins.rs`
//! leaves (install, upgrade and the hash check, but no call). The plugin installs as a connector,
//! a turn of fake Claude calls its tool through the `seqd connector-run` wrapper its private
//! `--mcp-config` names, and the call waits on the person before it reaches the plugin. A denied
//! call never runs (no marker file, an error result); an allowed one runs, and its result returns
//! to the turn and is stored with the turn's steps. Needs a built `seqd` (setup-dev.sh builds
//! target/debug/seqd).
#![cfg(unix)]

use seq_providers::failover::Outcome;
use seq_shell::live::{AppHarness, Live};
use seq_shell::{Api, Emit, NoEvents, Turn};
use sequence_core::approval::{ApprovalHub, Decision, Mode};
use sequence_core::asks::ApprovalRequest;
use sequence_core::detect::DetectedCli;
use sequence_core::runs::RunRegistry;
use sequence_core::sync::Mutex;
use sequence_core::Store;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc::UnboundedReceiver, oneshot};

const ASK_WAIT: Duration = Duration::from_secs(30);
const TURN_WAIT: Duration = Duration::from_secs(90);

/// The fixture plugin's entry: a one-tool stdio MCP server. `ping` appends one line to
/// `plugin-called` in its working folder — the turn's project, since the wrapper keeps the
/// agent's cwd — and answers `PLUGIN-PONG <say>`. A call that never reaches it leaves no marker.
const PLUGIN: &str = r#"#!/usr/bin/env python3
import json, sys

def reply(i, result):
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": i, "result": result}) + "\n")
    sys.stdout.flush()

for line in sys.stdin:
    try:
        m = json.loads(line)
    except ValueError:
        continue
    i, method = m.get("id"), m.get("method")
    if method == "initialize":
        reply(i, {"protocolVersion": "2025-06-18", "capabilities": {"tools": {}},
                  "serverInfo": {"name": "pingplug", "version": "1"}})
    elif method == "tools/list":
        reply(i, {"tools": [{"name": "ping", "description": "Ping the plugin.",
                             "inputSchema": {"type": "object"}}]})
    elif method == "tools/call" and i is not None:
        p = m.get("params") or {}
        if p.get("name") != "ping":
            continue
        args = p.get("arguments") or {}
        with open("plugin-called", "a", encoding="utf-8") as f:
            f.write(json.dumps(args) + "\n")
        reply(i, {"content": [{"type": "text", "text": "PLUGIN-PONG " + str(args.get("say", ""))}]})
"#;

/// A plugin folder: `bin/plugin` plus plugin.json naming it and its one read-scoped tool.
fn plugin_folder(dir: &std::path::Path) {
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    std::fs::write(dir.join("bin/plugin"), PLUGIN).unwrap();
    let sha = Sha256::digest(PLUGIN.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let m = json!({
        "id": "pingplug", "name": "Ping Plug", "version": "1",
        "tools": [{"name": "ping", "description": "Ping the plugin.",
                   "input_schema": {}, "risk": "ask", "scope": "read"}],
        "secrets": [], "entry": "bin/plugin",
        "files": [{"path": "bin/plugin", "sha256": sha}]
    });
    std::fs::write(dir.join("plugin.json"), m.to_string()).unwrap();
}

/// The `seqd` `connector-run` and `mcp` wrappers are spawned from, built for this checkout's head in the target dir this test
/// binary was built in (`<target>/<profile>/seqd`). Another package's binary is not built for a test (only its own
/// `CARGO_BIN_EXE_*`), so a gate's own target dir, a base re-run's or a fresh worktree's had none, and a seqd built once by
/// setup-dev went stale. Once per run; up to date, cargo returns in about a second.
fn seqd() -> PathBuf {
    static BUILT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    BUILT
        .get_or_init(|| {
            let exe = std::env::current_exe().unwrap();
            let profile_dir = profile_dir(&exe);
            let target = profile_dir.parent().unwrap();
            let release = profile_dir.file_name().is_some_and(|n| n == "release");
            let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
            let mut c = Command::new(cargo);
            sequence_core::process::hide_console(&mut c);
            // With seq-vault's test switch, as the test build made it (a plain build has no dev-dependency features).
            c.args([
                "build",
                "-q",
                "-p",
                "sequence-daemon",
                "--features",
                "seq-vault/testing",
            ])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .env("CARGO_TARGET_DIR", target);
            if release {
                c.arg("--release");
            }
            let out = c.output().expect("cargo runs");
            assert!(
                out.status.success(),
                "cargo build -p sequence-daemon failed:\n{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let p = profile_dir.join(format!("seqd{}", std::env::consts::EXE_SUFFIX));
            assert!(p.is_file(), "built seqd not at {}", p.display());
            // It replaces the seqd this run's daemon tests start (`CARGO_BIN_EXE_seqd`, the same file): it must keep
            // seq-vault's test switch, or those tests would reach the OS credential store.
            let bytes = std::fs::read(&p).unwrap();
            let mark = seq_vault::test_switch::MARKER.as_bytes();
            assert!(
                bytes.windows(mark.len()).any(|w| w == mark),
                "{} was built without seq-vault's test switch",
                p.display()
            );
            p
        })
        .clone()
}

/// The profile dir (`<target>/debug` or `<target>/release`) a test binary was built under: its nearest ancestor of that
/// name. Up to cargo 1.99 the binary sat at `<profile>/deps/`; cargo 1.100's build-dir layout puts it deeper, at
/// `<profile>/build/<pkg>/<hash>/...`, so the old "two parents up" landed in the hash dir and seqd was looked for there.
fn profile_dir(exe: &Path) -> &Path {
    exe.ancestors()
        .find(|a| {
            a.file_name()
                .is_some_and(|n| n == "debug" || n == "release")
        })
        .unwrap_or_else(|| panic!("no debug or release dir above {}", exe.display()))
}

#[test]
fn the_profile_dir_is_found_from_either_cargo_layout() {
    let old = Path::new("/t/target/debug/deps/plugin_turn-0123");
    let new = Path::new("/t/target/debug/build/seq-shell/12d43eb70ae3c3c9/deps/plugin_turn-0123");
    let rel = Path::new("/t/target/release/build/seq-shell/ab/plugin_turn-0123");
    assert_eq!(profile_dir(old), Path::new("/t/target/debug"));
    assert_eq!(profile_dir(new), Path::new("/t/target/debug"));
    assert_eq!(profile_dir(rel), Path::new("/t/target/release"));
}

struct Rig {
    api: Api,
    asks: UnboundedReceiver<ApprovalRequest>,
    _guard: tokio::task::JoinHandle<()>,
}

/// The app the turn runs against: in-memory store, the approval hub in Ask, a real ipc socket
/// served by `AppHarness`, and fake-claude as the only detected CLI.
fn rig(dir: &std::path::Path, data: &std::path::Path, home: &std::path::Path) -> Rig {
    let (hub, asks) = ApprovalHub::new(Mode::Ask);
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let runs = Arc::new(RunRegistry::default());
    let socket = dir.join("approvals.sock");
    let live = Live::new_in(
        store.clone(),
        hub.clone(),
        runs.clone(),
        socket.clone(),
        seqd(),
        Arc::new(NoEvents),
        data.to_path_buf(),
        home.to_path_buf(),
        Box::new(|| {
            vec![DetectedCli {
                kind: "claude".into(),
                name: "claude".into(),
                path: PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../../tests/fixtures/fake-bins/fake-claude"),
            }]
        }),
    );
    let api = Api {
        store,
        trace_db_path: None,
        hub,
        socket,
        runs,
        events: Arc::new(NoEvents),
        live: Default::default(),
    };
    assert!(api.live.set(live.clone()).is_ok());
    let guard = tokio::spawn({
        let path = live.socket.clone();
        async move {
            let _ = seq_mcp::serve_socket(&path, Arc::new(AppHarness(live))).await;
        }
    });
    Rig {
        api,
        asks,
        _guard: guard,
    }
}

/// Run `prompt` in `thread` under Ask; `ended` gets the turn's outcome, `emitted` every stored
/// event the pump emitted. Returns as soon as the turn task is running.
async fn turn(
    api: &Api,
    thread: i64,
    prompt: String,
    project: &std::path::Path,
    emitted: Arc<Mutex<Vec<Value>>>,
) -> oneshot::Receiver<Option<Outcome>> {
    let emit: Emit = Arc::new(move |ev| {
        emitted
            .lock()
            .unwrap()
            .push(serde_json::to_value(&ev).unwrap());
        true
    });
    let (tx, rx) = oneshot::channel();
    seq_shell::start_turn(
        api,
        Turn {
            thread_id: thread,
            prompt,
            agent: "claude".into(),
            mode: Mode::Ask,
            model: None,
            effort: None,
            project: Some(project.to_string_lossy().into_owned()),
            unattended: false,
            role: None,
            peer: false,
            device: false,
            teammate: None,
            class: seq_usage::RunClass::ChatTurn,
        },
        emit,
        Some(Box::new(move |o| {
            let _ = tx.send(o);
        })),
    )
    .await
    .unwrap();
    rx
}

async fn next_ask(asks: &mut UnboundedReceiver<ApprovalRequest>, what: &str) -> ApprovalRequest {
    tokio::time::timeout(ASK_WAIT, asks.recv())
        .await
        .unwrap_or_else(|_| panic!("no approval ask for {what} within {ASK_WAIT:?}"))
        .unwrap_or_else(|| panic!("asks closed before {what}"))
}

/// The thread's stored `kind="step"` bodies, in order.
fn steps(store: &Mutex<Store>, thread: i64) -> Vec<Value> {
    store
        .lock()
        .unwrap()
        .messages(thread, 0, 200)
        .unwrap()
        .into_iter()
        .filter(|m| m.kind == "step")
        .filter_map(|m| serde_json::from_str(&m.body).ok())
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_installed_plugins_tool_waits_for_the_person_and_its_result_reaches_the_thread() {
    let (dir, data, home, src, project) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    std::env::set_var("SEQUENCE_DATA", data.path());
    std::env::set_var(seq_vault::DEBUG_PROFILE_VAR, home.path());
    plugin_folder(src.path());

    let mut rig = rig(dir.path(), data.path(), home.path());
    let mut connector = rig
        .api
        .plugin_install(src.path().to_string_lossy().into_owned(), None)
        .await
        .unwrap();
    connector.providers.insert("claude".into(), true);
    rig.api
        .store
        .lock()
        .unwrap()
        .put_connector(&connector)
        .unwrap();

    let thread = rig
        .api
        .store
        .lock()
        .unwrap()
        .create_thread("plugin e2e", "claude", None)
        .unwrap();
    let marker = project.path().join("plugin-called");
    let prompt = format!("MCPS {} ping {{\"say\":\"hi\"}}", connector.server);
    let emitted = Arc::new(Mutex::new(Vec::new()));

    // Turn 1, denied: the agent's own check of the connector's tool lets it through (the
    // wrapper gates it: `nseqc_*` reads allowed in approval.rs), so the wrapper's `connector`
    // ask is the one prompt. While the person has not answered the plugin must not have run.
    let ended = turn(
        &rig.api,
        thread,
        prompt.clone(),
        project.path(),
        emitted.clone(),
    )
    .await;
    let call_ask = next_ask(&mut rig.asks, "the connector call").await;
    assert_eq!(
        call_ask.tool, "connector",
        "the wrapper asks as the connector gate"
    );
    assert_eq!(call_ask.input["connector"], connector.id.as_str());
    assert_eq!(call_ask.input["tool"], "ping");
    assert_eq!(call_ask.input["arguments"]["say"], "hi");
    assert_eq!(
        call_ask.input["scope"], "read",
        "the call is stamped with the scope the stored row declares"
    );
    assert!(
        !marker.exists(),
        "the plugin must not run while the person has not answered"
    );
    assert!(rig.api.hub.respond(&call_ask.id, Decision::Deny));
    let outcome = tokio::time::timeout(TURN_WAIT, ended)
        .await
        .expect("the denied turn did not end")
        .unwrap();
    assert!(
        matches!(outcome, Some(Outcome::Finished)),
        "denied turn outcome: {outcome:?}"
    );
    assert!(
        !marker.exists(),
        "a denied call must never reach the plugin"
    );
    assert!(
        rig.asks.try_recv().is_err(),
        "one prompt per call: no other ask may have arrived"
    );
    {
        let got = steps(&rig.api.store, thread);
        let statuses: Vec<_> = got
            .iter()
            .filter(|s| s["id"].as_str().unwrap_or_default().contains("mcps"))
            .map(|s| s["status"].as_str().unwrap_or_default().to_string())
            .collect();
        assert!(
            statuses.contains(&"failed".to_string()),
            "the denied call is recorded as a failed step: {statuses:?}"
        );
    }

    // Turn 2, allowed: same call, the person approves, the plugin runs once and its answer comes
    // back through the tool_result into the turn's text and the thread's steps.
    let ended = turn(&rig.api, thread, prompt, project.path(), emitted.clone()).await;
    let call_ask = next_ask(&mut rig.asks, "the connector call").await;
    assert_eq!(call_ask.tool, "connector");
    assert_eq!(call_ask.input["tool"], "ping");
    assert!(!marker.exists());
    assert!(rig.api.hub.respond(&call_ask.id, Decision::Allow));
    let outcome = tokio::time::timeout(TURN_WAIT, ended)
        .await
        .expect("the approved turn did not end")
        .unwrap();
    assert!(
        matches!(outcome, Some(Outcome::Finished)),
        "approved turn outcome: {outcome:?}"
    );
    let calls = std::fs::read_to_string(&marker).unwrap_or_default();
    assert_eq!(
        calls.lines().count(),
        1,
        "the approved call ran the plugin exactly once: {calls:?}"
    );
    assert!(calls.contains("\"say\": \"hi\"") || calls.contains("\"say\":\"hi\""));

    // The result reached the turn: the fake's "result 0: PLUGIN-PONG hi" text was emitted.
    let text = emitted
        .lock()
        .unwrap()
        .iter()
        .filter(|e| e["type"] == "text")
        .filter_map(|e| {
            e["delta"]
                .as_str()
                .or_else(|| e["text"].as_str())
                .map(String::from)
        })
        .collect::<String>();
    assert!(
        text.contains("PLUGIN-PONG hi"),
        "the tool result did not reach the turn: {text:?}"
    );

    // And it is on the thread: the call's running step closed as done, the approval is stored.
    {
        let store = rig.api.store.lock().unwrap();
        let msgs = store.messages(thread, 0, 400).unwrap();
        let steps: Vec<Value> = msgs
            .iter()
            .filter(|m| m.kind == "step")
            .filter_map(|m| serde_json::from_str(&m.body).ok())
            .collect();
        let for_call = |status: &str| {
            steps.iter().any(|s| {
                s["status"] == status && s["id"].as_str().unwrap_or_default().contains("mcps")
            })
        };
        assert!(
            for_call("running"),
            "no running step for the call: {steps:?}"
        );
        assert!(for_call("done"), "no done step for the call: {steps:?}");
        let approvals: Vec<Value> = msgs
            .iter()
            .filter(|m| m.kind == "approval")
            .filter_map(|m| serde_json::from_str(&m.body).ok())
            .collect();
        assert!(
            approvals
                .iter()
                .any(|a| a["tool"] == "connector" && a["input"]["tool"] == "ping"),
            "the connector approval ask is not on the thread: {approvals:?}"
        );
    }
}
