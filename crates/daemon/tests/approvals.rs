//! End-to-end approval round trips over both transports, for the person's own run in every mode and for a friend's run:
//! Claude-style MCP prompt tool (fake agent -> `seqd mcp-approve` -> Unix socket -> hub) and
//! Codex app-server-style JSON-RPC on stdio (fake agent <-> runner -> hub).
use sequence_core::approval::{ApprovalHub, Decision, Mode};
use sequence_core::{AgentEvent, AgentRun, AgentSpec};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;

fn fake() -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-agent")
        .with_extension(if cfg!(windows) { "cmd" } else { "" })
        .to_string_lossy()
        .into()
}

#[derive(Clone, Copy)]
enum Transport {
    Mcp,
    Stdio,
}

struct Outcome {
    asked: Vec<String>,
    inputs: Vec<Value>,
    ran: bool,
    denied: bool,
    code: Option<i32>,
}

/// Run the fake agent once; `answer` decides each approval the human would see.
async fn run(
    hub: &Arc<ApprovalHub>,
    t: Transport,
    friend: bool,
    cmd: &str,
    answer: Decision,
) -> Outcome {
    let run_id = format!("r{}", rand_id());
    // A run is registered at spawn in the app; the socket refuses one it does not know.
    if friend {
        hub.set_run_peer(&run_id, hub.mode());
    } else {
        hub.set_run_mode(&run_id, hub.mode());
    }
    let spec = match t {
        Transport::Mcp => {
            let sock = std::env::temp_dir().join(format!("seq-{run_id}.sock"));
            hub.listen(&sock).unwrap();
            AgentSpec::claude(
                fake(),
                "fix it",
                env!("CARGO_BIN_EXE_seqd"),
                sock.to_str().unwrap(),
                &run_id,
            )
            .arg("--ask")
            .arg(cmd)
            .with_approvals(hub.clone(), &run_id)
        }
        Transport::Stdio => {
            let mut s = AgentSpec::new(fake())
                .arg("--approval")
                .arg("stdio")
                .arg("--ask")
                .arg(cmd)
                .with_approvals(hub.clone(), &run_id);
            s.rpc_stdio = true;
            s
        }
    }
    .env("FAKE_AGENT_DELAY", "0");
    let mut h = AgentRun::spawn(&spec).unwrap();
    let mut o = Outcome {
        asked: vec![],
        inputs: vec![],
        ran: false,
        denied: false,
        code: None,
    };
    let ev = tokio::time::timeout(std::time::Duration::from_secs(20), async {
        while let Some(e) = h.events.recv().await {
            match e {
                AgentEvent::Approval {
                    id, label, input, ..
                } => {
                    o.asked.push(label);
                    o.inputs.push(input);
                    assert!(hub.respond(&id, answer));
                }
                AgentEvent::Step { target, .. } if target == cmd => o.ran = true,
                AgentEvent::Text { delta, .. } if delta.contains("permission denied") => {
                    o.denied = true
                }
                AgentEvent::Exit {
                    code, stderr_tail, ..
                } => {
                    o.code = code;
                    assert_eq!(code, Some(0), "{stderr_tail}");
                }
                _ => {}
            }
        }
    });
    ev.await.expect("run timed out");
    o
}

fn rand_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    std::process::id() as u64 * 1000 + N.fetch_add(1, Ordering::Relaxed)
}

/// Replaces the three-mode matrix (Ask asks for a safe command, Auto asks for the network, Always allow sticks): Nova
/// no longer asks in the person's own runs. What still crosses each transport is a friend's run, which asks for every
/// call, and a yes covers that call only.
async fn matrix(t: Transport) {
    // The UI side of the hub: drain asks so the channel stays open (the run sink answers them).
    let (hub, mut asks) = ApprovalHub::new(Mode::Ask);
    tokio::spawn(async move { while asks.recv().await.is_some() {} });

    // The person's own run, in every mode: every call runs and nobody is asked.
    for mode in [Mode::Ask, Mode::Auto, Mode::Skip] {
        hub.set_mode(mode);
        for cmd in ["cargo test", "git push origin main"] {
            let o = run(&hub, t, false, cmd, Decision::Deny).await;
            assert!(o.asked.is_empty() && o.ran && !o.denied, "{mode:?} {cmd}");
        }
    }

    // A friend's run asks, even for a safe command. Deny -> the agent reports it skipped.
    hub.set_mode(Mode::Skip);
    let o = run(&hub, t, true, "cargo test", Decision::Deny).await;
    assert_eq!(o.asked, ["Bash: cargo test"]);
    assert_eq!(
        o.inputs[0]["command"], "cargo test",
        "approval event carries the complete input, not just its display label"
    );
    assert!(o.denied && !o.ran && o.code == Some(0));

    // Approve through the same hub response used by respond_approval; the fake agent resumes the pending call.
    let o = run(&hub, t, true, "cargo test", Decision::Allow).await;
    assert_eq!(o.asked, ["Bash: cargo test"]);
    assert!(
        o.ran && !o.denied && o.code == Some(0),
        "approved call continues"
    );

    // Always allow from a friend's run is a yes for that call only: the next one asks again.
    let o = run(&hub, t, true, "git fetch", Decision::AllowAlways).await;
    assert!(o.asked.len() == 1 && o.ran);
    let o = run(&hub, t, true, "git fetch", Decision::Deny).await;
    assert!(
        o.asked.len() == 1 && o.denied && !o.ran,
        "a friend's yes did not stick"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn claude_mcp_prompt_tool_all_modes() {
    matrix(Transport::Mcp).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn codex_stdio_json_rpc_all_modes() {
    matrix(Transport::Stdio).await;
}

#[tokio::test]
async fn mcp_server_lists_tool_and_rejects_unknown_methods() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let mut c = tokio::process::Command::new(env!("CARGO_BIN_EXE_seqd"));
    sequence_core::process::hide_console_tokio(&mut c);
    let mut c = c
        .args(["mcp-approve", "--socket", "/nonexistent.sock", "--run", "x"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut w = c.stdin.take().unwrap();
    let mut r = BufReader::new(c.stdout.take().unwrap()).lines();
    w.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"nope\"}\n").await.unwrap();
    w.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"approve\",\"arguments\":{\"tool_name\":\"Bash\",\"input\":{\"command\":\"ls\"}}}}\n").await.unwrap();
    let a = r.next_line().await.unwrap().unwrap();
    assert!(a.contains("\"approve\""));
    assert!(r.next_line().await.unwrap().unwrap().contains("-32601"));
    // Socket unreachable -> fail closed (deny).
    assert!(r.next_line().await.unwrap().unwrap().contains("deny"));
    drop(w);
    c.wait().await.unwrap();
}
