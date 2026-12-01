//! Owner, wave 7: a Codex lead asked for ten GPT-6 Luna subagents "ran ten short subagent tasks in batches" and the user
//! could not see them. The fake Codex lead here starts the real `seqd mcp` the way the app configures a Codex run
//! (`thread/start` `config`, built by `seq_providers::codex::thread_start_params`), asks for ten Luna sub-agents, lists,
//! reads and messages them again. With the harness and Codex's own sub-agents switched off it uses `delegate`: ten
//! threads of the lead, on the model asked for. Without the harness it does what Codex does on its own, and nothing is
//! visible (the negative control).
use futures::FutureExt;
use seq_mcp::{ApprovalAsk, Approver, HarnessLog, LocalHarness, Spawn, Spawner};
use seq_providers::test_support::isolated;
use seq_providers::{AccountEnv, AgentEvent, McpServerSpec, SessionSpec};
use sequence_core::Store;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

fn bin(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(format!("{name}{}", if cfg!(windows) { ".cmd" } else { "" }))
}

fn account(provider: &str) -> AccountEnv {
    AccountEnv {
        account_id: format!("acc_{provider}"),
        provider: provider.into(),
        ..AccountEnv::default()
    }
}

/// A harness on a fresh endpoint whose side threads run on the fake CLIs, and its log.
async fn harness(tag: &str) -> (PathBuf, tokio::sync::mpsc::UnboundedReceiver<HarnessLog>) {
    let dir = std::env::temp_dir().join(format!("seqd-team-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("harness.sock");
    let approver: Approver = Arc::new(|_a: ApprovalAsk| async { seq_mcp::Decision::Allow }.boxed());
    let spawner: Spawner = Arc::new(|sp: Spawn| {
        async move {
            let b = if sp.agent == "claude" {
                "fake-claude"
            } else {
                "fake-codex"
            };
            let mut spec = SessionSpec::new(bin(b), account(&sp.agent));
            spec.args = sp.args;
            seq_providers::open(isolated(spec))
                .await
                .map_err(|e| e.to_string())
        }
        .boxed()
    });
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let h: Arc<dyn seq_mcp::Harness> = Arc::new(LocalHarness::with_log(
        Store::memory_db().unwrap(),
        approver,
        spawner,
        seq_mcp::DEFAULT_MAX_DEPTH,
        tx,
    ));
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

async fn lead_says(spec: SessionSpec) -> String {
    let mut s = seq_providers::open(isolated(spec)).await.unwrap();
    s.prompt("open ten luna subagents and check each item")
        .await
        .unwrap();
    let mut text = String::new();
    loop {
        let ev = tokio::time::timeout(Duration::from_secs(60), s.events().recv())
            .await
            .expect("the turn ends")
            .expect("events");
        match ev {
            AgentEvent::Text { delta } => text.push_str(&delta),
            AgentEvent::Done { .. } | AgentEvent::Error { .. } => break,
            _ => {}
        }
    }
    s.close().await;
    text
}

fn delegated(log: &mut tokio::sync::mpsc::UnboundedReceiver<HarnessLog>) -> usize {
    std::iter::from_fn(|| log.try_recv().ok())
        .filter(|l| matches!(l, HarnessLog::Delegated { .. }))
        .count()
}

/// The spec of a Codex lead as the app builds it: the harness server `seq`, whose `thread/start` config the fake reads.
fn lead_spec(sock: &std::path::Path) -> SessionSpec {
    let mut spec = SessionSpec::new(bin("fake-codex"), account("codex"));
    spec.mcp_servers.push(McpServerSpec {
        name: "seq".into(),
        command: env!("CARGO_BIN_EXE_seqd").into(),
        args: vec![
            "mcp".into(),
            "--socket".into(),
            sock.to_string_lossy().into_owned(),
            "--run".into(),
            "t1-codex-1".into(),
            "--depth".into(),
            "0".into(),
        ],
        env: vec![],
    });
    spec
}

#[tokio::test]
async fn a_codex_lead_asked_for_ten_luna_subagents_gets_ten_visible_rereachable_threads() {
    let (sock, mut log) = harness("ten").await;
    let text = lead_says(lead_spec(&sock)).await;
    let summary = text
        .split("team=")
        .nth(1)
        .unwrap_or_else(|| panic!("the lead started no team: {text}"));
    let v: serde_json::Value = serde_json::from_str(summary.trim()).unwrap();
    // Short children finish before the next delegate, so they never sit concurrent.
    // A 4th still-running child is refused (seq-mcp harness a_fourth_concurrent_child_is_refused).
    assert_eq!(v["threads"], 10, "{v}");
    assert_eq!(v["done"], 10, "{v}");
    assert_eq!(v["models"], serde_json::json!(["GPT-6 Luna"]), "{v}");
    assert_eq!(v["agents"], serde_json::json!(["codex"]), "{v}");
    assert_eq!(
        v["read"], 2,
        "an earlier thread read: its task and its reply: {v}"
    );
    assert_eq!(v["again_thread"], true, "{v}");
    assert_eq!(v["again_status"], "done", "{v}");
    assert_eq!(delegated(&mut log), 10, "ten threads of the harness");
}

#[tokio::test]
async fn without_the_harness_codex_runs_its_own_subagents_where_nobody_can_see_them() {
    let (_sock, mut log) = harness("none").await;
    let spec = SessionSpec::new(bin("fake-codex"), account("codex"));
    let text = lead_says(spec).await;
    assert!(
        text.contains("ten short subagent tasks in batches"),
        "{text}"
    );
    assert_eq!(delegated(&mut log), 0, "nothing the person could open");
}
