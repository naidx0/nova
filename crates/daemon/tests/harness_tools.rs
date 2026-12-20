//! The harness `artifact` and `show` tools reach every kind of agent the way its CLI is configured: Claude through
//! `--mcp-config`, Codex through `thread/start` `config` (`mcp_servers.seq`), ACP agents through `session/new`
//! `mcpServers`. Each fake CLI starts the real `seqd mcp`, which reaches this test's harness over the IPC endpoint, and
//! each call reads in the chat as what it did ("Published artifact <title>", "Showed <widget kind>").
use futures::FutureExt;
use seq_mcp::{ApprovalAsk, Approver, HarnessLog, LocalHarness, Spawner};
use seq_providers::test_support::isolated;
use seq_providers::{AccountEnv, AgentEvent, McpServerSpec, Session, SessionSpec};
use sequence_core::{StepStatus, Store};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

fn bin(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(format!("{name}{}", if cfg!(windows) { ".cmd" } else { "" }))
}

/// A harness on a fresh endpoint, and the log of what it did.
async fn harness(
    tag: &str,
    run_id: &str,
) -> (PathBuf, tokio::sync::mpsc::UnboundedReceiver<HarnessLog>) {
    let dir = std::env::temp_dir().join(format!("seqd-tools-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("harness.sock");
    let approver: Approver = Arc::new(|_a: ApprovalAsk| async { seq_mcp::Decision::Deny }.boxed());
    let spawner: Spawner = Arc::new(|_a: seq_mcp::Spawn| {
        async { Err::<Box<dyn Session>, String>("no sessions".into()) }.boxed()
    });
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let store = Store::memory_db().unwrap();
    let thread = store.create_thread("harness test", tag, None).unwrap();
    let local = LocalHarness::with_log(store, approver, spawner, seq_mcp::DEFAULT_MAX_DEPTH, tx);
    local.bind_run(run_id, thread);
    let h: Arc<dyn seq_mcp::Harness> = Arc::new(local);
    let s = sock.clone();
    tokio::spawn(async move { seq_mcp::serve_socket(&s, h).await });
    for _ in 0..6000 {
        if sock.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(sock.exists(), "the harness socket never appeared");
    (sock, rx)
}

fn seq_server(sock: &std::path::Path, run: &str) -> McpServerSpec {
    McpServerSpec {
        name: "seq".into(),
        command: env!("CARGO_BIN_EXE_seqd").into(),
        args: vec![
            "mcp".into(),
            "--socket".into(),
            sock.to_string_lossy().into_owned(),
            "--run".into(),
            run.into(),
            "--depth".into(),
            "0".into(),
        ],
        env: vec![],
    }
}

/// Prompt "publish" and read the turn to its end.
async fn publish(spec: SessionSpec) -> Vec<AgentEvent> {
    let mut s = seq_providers::open(isolated(spec)).await.unwrap();
    s.prompt("publish the landing page").await.unwrap();
    let mut seen = vec![];
    loop {
        let ev = tokio::time::timeout(Duration::from_secs(30), s.events().recv())
            .await
            .expect("the turn ends")
            .expect("events");
        let end = matches!(ev, AgentEvent::Done { .. } | AgentEvent::Error { .. });
        seen.push(ev);
        if end {
            break;
        }
    }
    s.close().await;
    seen
}

/// The finished steps, as (label, target), and the reply text.
fn read(evs: &[AgentEvent]) -> (Vec<(String, String)>, String) {
    let mut steps = vec![];
    let mut text = String::new();
    for e in evs {
        match e {
            AgentEvent::Step {
                label,
                target,
                status: StepStatus::Done,
                ..
            } => steps.push((label.clone(), target.clone())),
            AgentEvent::Text { delta, .. } => text.push_str(delta),
            _ => {}
        }
    }
    (steps, text)
}

/// What the harness was asked to do, by whom.
fn calls(log: &mut tokio::sync::mpsc::UnboundedReceiver<HarnessLog>) -> Vec<String> {
    std::iter::from_fn(|| log.try_recv().ok())
        .filter_map(|l| match l {
            HarnessLog::Artifact {
                run_id,
                id,
                version,
                ..
            } => Some(format!("{run_id} artifact {id} v{version}")),
            HarnessLog::Widget { run_id, widget, .. } => Some(format!("{run_id} show {widget}")),
            _ => None,
        })
        .collect()
}

fn account(provider: &str) -> AccountEnv {
    AccountEnv {
        account_id: format!("acc_{provider}"),
        provider: provider.into(),
        ..AccountEnv::default()
    }
}

fn expect_published(evs: &[AgentEvent]) {
    let (steps, text) = read(evs);
    let want = |l: &str, t: &str| (l.to_string(), t.to_string());
    assert!(
        steps.contains(&want("Published artifact", "Sequence landing page")),
        "{steps:?}"
    );
    assert!(
        steps.contains(&want("Showed checklist", "Launch")),
        "{steps:?}"
    );
    // The agent read the tool's answer: the id to update it with, and the version.
    assert!(
        text.contains(r#"published={"id": "sequence-landing-page", "kind": "html", "title": "Sequence landing page", "version": 1}"#),
        "{text}"
    );
}

#[tokio::test]
async fn codex_gets_the_harness_through_thread_start_config() {
    let (sock, mut log) = harness("codex", "t1-codex-1").await;
    let mut spec = SessionSpec::new(bin("fake-codex"), account("codex"));
    spec.mcp_servers.push(seq_server(&sock, "t1-codex-1"));
    let evs = publish(spec).await;
    expect_published(&evs);
    assert_eq!(
        calls(&mut log),
        [
            "t1-codex-1 artifact sequence-landing-page v1",
            "t1-codex-1 show checklist"
        ]
    );
    // Negative control: a Codex session without the server cannot publish (the observed "the artifact tool isn't
    // available here"), and the harness hears nothing.
    let evs = publish(SessionSpec::new(bin("fake-codex"), account("codex"))).await;
    assert!(read(&evs).1.contains("isn't available here"));
    assert!(calls(&mut log).is_empty());
}

#[tokio::test]
async fn an_acp_agent_gets_the_harness_through_session_new() {
    let (sock, mut log) = harness("acp", "t2-gemini-1").await;
    let mut spec = SessionSpec::new(bin("fake-acp"), account("gemini"));
    spec.mcp_servers.push(seq_server(&sock, "t2-gemini-1"));
    let evs = publish(spec).await;
    expect_published(&evs);
    // Each harness call is one row: its update (no title) resolves the row its start opened, by tool call id.
    let ids: Vec<Option<String>> = evs
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Step { label, id, .. } if label.starts_with("Published") => {
                Some(id.clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(ids, [Some("h0".to_string()), Some("h0".to_string())]);
    assert_eq!(
        calls(&mut log),
        [
            "t2-gemini-1 artifact sequence-landing-page v1",
            "t2-gemini-1 show checklist"
        ]
    );
}

#[tokio::test]
async fn claude_gets_the_harness_through_mcp_config() {
    let (sock, mut log) = harness("claude", "t3-claude-1").await;
    let mut spec = SessionSpec::new(bin("fake-claude"), account("claude"));
    spec.args = vec![
        "--mcp-config".into(),
        seq_mcp::claude_mcp_config(
            env!("CARGO_BIN_EXE_seqd"),
            &sock.to_string_lossy(),
            "t3-claude-1",
            0,
        ),
    ];
    let evs = publish(spec).await;
    expect_published(&evs);
    assert_eq!(
        calls(&mut log),
        [
            "t3-claude-1 artifact sequence-landing-page v1",
            "t3-claude-1 show checklist"
        ]
    );
}
