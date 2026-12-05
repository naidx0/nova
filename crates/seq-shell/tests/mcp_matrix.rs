//! The MCP matrix: a connector of each kind (a command on this computer, a server by URL), added the way the add sheet
//! adds it, against each agent's own way of getting servers: Claude Code (`--mcp-config`), Codex (`thread/start`
//! config) and an ACP agent (`session/new`). In every cell the agent's run must (a) be configured with the connector's
//! server by name, (b) start it, (c) list its tools and (d) call one: the person is asked once, by the connector's own
//! gate, and the answer comes back into the turn. A denied call never reaches the server. The last test is the Tools
//! page's probe (f): Test counts a live server's tools and says a dead one failed.
//!
//! Everything is real but the agents and the servers: the app's `Live`, the `seqd connector-run` wrapper, the approval
//! hub and the HTTP bridge, with the fake CLIs (`tests/fixtures/fake-bins`, their `MCPX` verb) and the fake MCP server
//! (`tests/fixtures/fake-mcp/server.mjs`, which records each request it got). No account, no token, nothing beyond this
//! computer. Needs a built `seqd`, which the test builds the way plugin_turn.rs does.
#![cfg(unix)]

use seq_providers::failover::Outcome;
use seq_shell::live::{AppHarness, Live};
use seq_shell::{Api, Emit, NoEvents, Turn};
use sequence_core::approval::{ApprovalHub, Decision, Mode};
use sequence_core::asks::ApprovalRequest;
use sequence_core::connectors::{Connector, Draft, Kind, Scope};
use sequence_core::detect::DetectedCli;
use sequence_core::runs::RunRegistry;
use sequence_core::sync::Mutex;
use sequence_core::Store;
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc::UnboundedReceiver, oneshot};

const WAIT: Duration = Duration::from_secs(90);

/// The agents of the matrix: the id a run names, and the fake CLI that stands in for it. `gemini` is the ACP agent
/// the other shell tests run on fake-acp; every ACP agent goes through the same driver.
const AGENTS: [(&str, &str); 3] = [
    ("claude", "fake-claude"),
    ("codex", "fake-codex"),
    ("gemini", "fake-acp"),
];

/// Each test points the process's data folder and debug profile at its own: one at a time.
static ENV: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn fixture(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(rel)
}

/// The `seqd` the wrappers are spawned from, built for this checkout in the target dir this test binary was built in
/// (the same helper as plugin_turn.rs: another package's binary is not built for a test).
fn seqd() -> PathBuf {
    static BUILT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    BUILT
        .get_or_init(|| {
            let exe = std::env::current_exe().unwrap();
            let profile_dir = exe
                .ancestors()
                .find(|a| {
                    a.file_name()
                        .is_some_and(|n| n == "debug" || n == "release")
                })
                .unwrap_or_else(|| panic!("no debug or release dir above {}", exe.display()));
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
            .env("CARGO_TARGET_DIR", profile_dir.parent().unwrap());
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

/// The fake MCP server over HTTP on a free port of this computer, recording to `record`; stopped when dropped.
struct HttpServer {
    child: Child,
    url: String,
}

impl HttpServer {
    fn start(record: &Path) -> Self {
        let mut node = Command::new("node");
        sequence_core::process::hide_console(&mut node);
        let mut child = node
            .arg(fixture("fake-mcp/server.mjs"))
            .args(["--http", "--tools", "2", "--record"])
            .arg(record)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("node starts the fake MCP server");
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let port = line
            .trim()
            .strip_prefix("PORT ")
            .unwrap_or_else(|| panic!("the fake server named no port: {line:?}"))
            .to_string();
        Self {
            child,
            url: format!("http://127.0.0.1:{port}/mcp"),
        }
    }
}

impl Drop for HttpServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Rig {
    api: Api,
    asks: UnboundedReceiver<ApprovalRequest>,
    _guard: tokio::task::JoinHandle<()>,
}

/// The app the turns run against, under `root`: an in-memory store, the approval hub in Ask, a real ipc socket served
/// by `AppHarness`, the real `seqd`, and the three fake CLIs as the detected agents.
fn rig(root: &Path) -> Rig {
    let (data, home) = (root.join("data"), root.join("home"));
    for d in [&data, &home, &root.join("project")] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::env::set_var("SEQUENCE_DATA", &data);
    std::env::set_var(seq_vault::DEBUG_PROFILE_VAR, &home);
    let (hub, asks) = ApprovalHub::new(Mode::Ask);
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let runs = Arc::new(RunRegistry::default());
    let socket = root.join("app.sock");
    let live = Live::new_in(
        store.clone(),
        hub.clone(),
        runs.clone(),
        socket.clone(),
        seqd(),
        Arc::new(NoEvents),
        data,
        home,
        Box::new(|| {
            AGENTS
                .iter()
                .map(|(kind, bin)| DetectedCli {
                    kind: (*kind).into(),
                    name: (*kind).into(),
                    path: fixture(&format!("fake-bins/{bin}")),
                })
                .collect()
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

/// The fake server as a command on this computer, recording to `record`.
fn local(name: &str, record: &Path) -> Draft {
    Draft {
        name: name.into(),
        kind: Kind::Stdio,
        command: "node".into(),
        args: vec![
            fixture("fake-mcp/server.mjs")
                .to_string_lossy()
                .into_owned(),
            "--tools".into(),
            "2".into(),
            "--record".into(),
            record.to_string_lossy().into_owned(),
        ],
        ..Draft::default()
    }
}

fn remote(name: &str, url: &str) -> Draft {
    Draft {
        name: name.into(),
        kind: Kind::Http,
        url: url.into(),
        ..Draft::default()
    }
}

/// A connector added the way the add sheet adds it, switched on for the three agents, with writes allowed: the fake
/// server's tools have no table and no hint, so a call to one is a write.
async fn add(api: &Api, draft: Draft) -> Connector {
    let c = api.connector_add(draft, None).await.unwrap();
    for (agent, _) in AGENTS {
        api.connector_set(c.id.clone(), agent.into(), Some(true))
            .unwrap();
    }
    api.connector_set_scope(c.id.clone(), Scope::Write, true)
        .unwrap()
}

/// The requests the fake server recorded so far: `{method, tool, arguments}` each.
fn recorded(record: &Path) -> Vec<Value> {
    std::fs::read_to_string(record)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

fn calls(record: &Path) -> Vec<Value> {
    recorded(record)
        .into_iter()
        .filter(|r| r["method"] == "tools/call")
        .collect()
}

/// What the agent said in the turn so far.
fn said(emitted: &Mutex<Vec<Value>>) -> String {
    emitted
        .lock()
        .unwrap()
        .iter()
        .filter(|e| e["type"] == "text")
        .filter_map(|e| e["delta"].as_str().or_else(|| e["text"].as_str()))
        .collect()
}

/// One turn of `agent`, in a chat of its own, that asks for `server`'s `tool_0`. `emitted` gets every event the
/// turn emits; the receiver gets its outcome.
async fn turn(
    api: &Api,
    agent: &str,
    server: &str,
    project: &Path,
    emitted: Arc<Mutex<Vec<Value>>>,
) -> oneshot::Receiver<Option<Outcome>> {
    let thread = api
        .store
        .lock()
        .unwrap()
        .create_thread(&format!("matrix {agent}"), agent, None)
        .unwrap();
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
            prompt: format!("MCPX {server} tool_0 {{\"from\": \"{agent}\"}}"),
            agent: agent.into(),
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

/// The connector gate's question about the call in flight. A turn that ends first never asked: the panic carries what
/// the agent said, which names the step that failed.
async fn gate_ask(
    asks: &mut UnboundedReceiver<ApprovalRequest>,
    ended: &mut oneshot::Receiver<Option<Outcome>>,
    emitted: &Mutex<Vec<Value>>,
    cell: &str,
) -> ApprovalRequest {
    let first = tokio::time::timeout(WAIT, async {
        tokio::select! {
            q = asks.recv() => Ok(q.expect("the asks stream is open")),
            o = ended => Err(o),
        }
    })
    .await;
    match first {
        Ok(Ok(q)) => q,
        Ok(Err(o)) => panic!(
            "{cell}: the turn ended ({o:?}) before the connector asked about the call. The agent said: {}",
            said(emitted)
        ),
        Err(_) => panic!(
            "{cell}: neither a question nor the turn's end within {WAIT:?}. The agent said: {}",
            said(emitted)
        ),
    }
}

async fn finished(ended: oneshot::Receiver<Option<Outcome>>, cell: &str) {
    let outcome = tokio::time::timeout(WAIT, ended)
        .await
        .unwrap_or_else(|_| panic!("{cell}: the turn did not end within {WAIT:?}"))
        .unwrap();
    assert!(
        matches!(outcome, Some(Outcome::Finished)),
        "{cell}: the turn's outcome: {outcome:?}"
    );
}

/// One cell: `agent` against connector `c`, whose fake server records to `record` and answers a call with text that
/// holds `answer`. Two turns, each in a chat of its own: the person says no, then yes.
async fn cell(
    rig: &mut Rig,
    project: &Path,
    agent: &str,
    c: &Connector,
    record: &Path,
    answer: &str,
) {
    let at = format!("{agent} and {}", c.name);
    let (seen, called) = (recorded(record).len(), calls(record).len());

    // The person says no.
    let emitted = Arc::new(Mutex::new(Vec::new()));
    let mut ended = turn(&rig.api, agent, &c.server, project, emitted.clone()).await;
    let ask = gate_ask(&mut rig.asks, &mut ended, &emitted, &at).await;
    assert_eq!(
        ask.tool, "connector",
        "{at}: the one question is the connector gate's"
    );
    assert_eq!(ask.input["connector"], c.id.as_str(), "{at}");
    assert_eq!(ask.input["tool"], "tool_0", "{at}");
    assert_eq!(ask.input["arguments"]["from"], agent, "{at}");
    assert_eq!(
        calls(record).len(),
        called,
        "{at}: the call must wait for the person"
    );
    assert!(rig.api.hub.respond(&ask.id, Decision::Deny));
    finished(ended, &at).await;
    let text = said(&emitted);
    // (a) The run's own config names the connector's server.
    let servers = text
        .split(" servers=")
        .nth(1)
        .and_then(|s| s.split(']').next())
        .unwrap_or_default();
    assert!(
        servers.contains(&format!("\"{}\"", c.server)),
        "{at}: (a) the server is not in the agent's config: {text}"
    );
    // (b) and (c) The agent started the server and listed its tools through the wrapper.
    assert!(
        recorded(record)[seen..]
            .iter()
            .any(|r| r["method"] == "tools/list"),
        "{at}: (b) the server never got the agent's tools/list: {text}"
    );
    assert!(
        text.contains(&format!(" tools {}=[\"tool_0\", \"tool_1\"]", c.server)),
        "{at}: (c) the agent did not list the server's tools: {text}"
    );
    // (d), denied: the agent's own check let the call through, the person said no, and the server never got it.
    assert!(
        text.contains(&format!(" call {}.tool_0: allow", c.server)),
        "{at}: (d) the agent's own check of the call: {text}"
    );
    assert_eq!(
        calls(record).len(),
        called,
        "{at}: (d) a denied call must never reach the server"
    );
    assert!(
        !text.contains(answer),
        "{at}: (d) a denied call has no answer: {text}"
    );
    assert!(rig.asks.try_recv().is_err(), "{at}: one question per call");

    // The person says yes: the call reaches the server once and its answer comes back into the turn.
    let emitted = Arc::new(Mutex::new(Vec::new()));
    let mut ended = turn(&rig.api, agent, &c.server, project, emitted.clone()).await;
    let ask = gate_ask(&mut rig.asks, &mut ended, &emitted, &at).await;
    assert_eq!(ask.tool, "connector", "{at}");
    assert_eq!(ask.input["tool"], "tool_0", "{at}");
    assert!(rig.api.hub.respond(&ask.id, Decision::Allow));
    finished(ended, &at).await;
    let text = said(&emitted);
    let got = calls(record);
    assert_eq!(
        got.len(),
        called + 1,
        "{at}: (d) the allowed call reached the server once: {text}"
    );
    let call = &got[called];
    assert_eq!(
        (&call["tool"], &call["arguments"]["from"]),
        (&Value::from("tool_0"), &Value::from(agent)),
        "{at}: (d) the server got the agent's call"
    );
    // The wrapper hands the answer over fenced as data from the connector; the tool's own text follows the fence.
    let result = text.split(" result: ").nth(1).unwrap_or_default();
    assert!(
        result.contains(answer),
        "{at}: (d) the tool's answer did not come back into the turn: {text}"
    );
    assert!(rig.asks.try_recv().is_err(), "{at}: one question per call");
}

/// One agent's row of the matrix: a command on this computer, then a server by URL.
async fn row(agent: &str) {
    let _one = ENV.lock().await;
    let root = tempfile::tempdir().unwrap();
    let mut rig = rig(root.path());
    let project = root.path().join("project");
    let (local_record, remote_record) = (
        root.path().join("local.jsonl"),
        root.path().join("remote.jsonl"),
    );
    let on_this_computer = add(&rig.api, local("Matrix local", &local_record)).await;
    let server = HttpServer::start(&remote_record);
    let by_url = add(&rig.api, remote("Matrix remote", &server.url)).await;
    cell(
        &mut rig,
        &project,
        agent,
        &on_this_computer,
        &local_record,
        &format!("called tool_0 with {{\"from\":\"{agent}\"}}"),
    )
    .await;
    cell(
        &mut rig,
        &project,
        agent,
        &by_url,
        &remote_record,
        "called tool_0;",
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn claude_code_starts_lists_and_calls_a_connector_of_each_kind() {
    row("claude").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn codex_starts_lists_and_calls_a_connector_of_each_kind() {
    row("codex").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_acp_agent_starts_lists_and_calls_a_connector_of_each_kind() {
    row("gemini").await;
}

/// (f) What the Tools page shows a connector can do comes from asking its server: Add counts the tools, Test counts
/// them again, and a server that is gone says so on the next Test instead of keeping its old count.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_probe_counts_a_live_servers_tools_and_says_a_dead_one_failed() {
    let _one = ENV.lock().await;
    let root = tempfile::tempdir().unwrap();
    let rig = rig(root.path());
    let api = &rig.api;
    let tools = ["tool_0", "tool_1"];

    // A command on this computer, through the same wrapper a run uses.
    let c = api
        .connector_add(local("Probe local", &root.path().join("local.jsonl")), None)
        .await
        .unwrap();
    assert_eq!(
        (c.tool_count, c.last_error.as_deref()),
        (Some(2), None),
        "Add counts a live server's tools"
    );
    let t = api.connector_test(c.id.clone()).await.unwrap();
    assert_eq!(t.error, None);
    assert_eq!(t.tools, tools);

    // Negative control: a command that exits at once has no tools and a reason.
    let dead = Draft {
        name: "Probe dead".into(),
        kind: Kind::Stdio,
        command: "node".into(),
        args: vec!["-e".into(), "process.exit(3)".into()],
        ..Draft::default()
    };
    let d = api.connector_add(dead, None).await.unwrap();
    assert_eq!(d.tool_count, None, "a dead server has no count");
    assert!(d.last_error.is_some(), "a dead server keeps its reason");
    let t = api.connector_test(d.id.clone()).await.unwrap();
    assert!(
        t.tools.is_empty() && t.error.is_some(),
        "Test says a dead server failed: {:?} {:?}",
        t.tools,
        t.error
    );

    // A server by URL, through the app's bridge; then the same server gone.
    let server = HttpServer::start(&root.path().join("remote.jsonl"));
    let h = api
        .connector_add(remote("Probe remote", &server.url), None)
        .await
        .unwrap();
    assert_eq!(
        (h.tool_count, h.last_error.as_deref()),
        (Some(2), None),
        "Add counts a live server's tools by URL"
    );
    let t = api.connector_test(h.id.clone()).await.unwrap();
    assert_eq!(t.error, None);
    assert_eq!(t.tools, tools);
    drop(server);
    let t = api.connector_test(h.id.clone()).await.unwrap();
    assert!(
        t.tools.is_empty() && t.error.is_some(),
        "Test says a server that is gone failed: {:?} {:?}",
        t.tools,
        t.error
    );
    assert!(
        t.connector.last_error.is_some(),
        "the stored row keeps the reason"
    );
}
