//! Parallel tool calls: the "conform" turn's two `seq` calls must be pending at the same time. The
//! harness sees both approval asks before it answers either (conformance.rs answers each ask before
//! reading the next event, so a driver that ran the calls one at a time still passed it). It answers
//! the second ask first; each call's result still lands under its own call id, and the turn finishes
//! inside the deadline. A driver that surfaced the second ask only after the first answer misses the
//! deadline; a crossed or collapsed id fails the routing checks.

use seq_mcp::{Caller, Harness, HarnessError, HarnessServer, InboxView, MemoryEntry};
use seq_providers::{
    acp, claude, codex, AccountEnv, AgentEvent, Decision, McpServerSpec, Session, SessionSpec,
};
use sequence_core::approval::{ApprovalHub, Mode};
use sequence_core::asks::ApprovalRequest;
use sequence_core::sync::Mutex;
use sequence_core::StepStatus;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

const RUN_ID: &str = "par-run";

fn bin(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(format!("{name}{}", if cfg!(windows) { ".cmd" } else { "" }))
}

fn account(provider: &str, var: &str) -> (AccountEnv, tempfile::TempDir) {
    let d = tempfile::Builder::new()
        .prefix(&format!("par-{provider}-"))
        .tempdir()
        .unwrap();
    let a = AccountEnv {
        account_id: format!("acc_{provider}"),
        provider: provider.into(),
        config_dir: d.path().to_path_buf(),
        env: vec![(var.into(), d.path().to_string_lossy().into())].into(),
    };
    (a, d)
}

/// A `seq` harness that records every call that reaches it: the proof that a denied call never ran.
#[derive(Default)]
struct Rec {
    calls: Mutex<Vec<(String, Value)>>,
}

#[async_trait::async_trait]
impl Harness for Rec {
    async fn approve(&self, _: &Caller, _: &str, _: &Value) -> Decision {
        Decision::Allow
    }
    async fn delegate(
        &self,
        _: &Caller,
        _: &seq_mcp::DelegateArgs,
    ) -> Result<String, HarnessError> {
        unreachable!("the conformance turn delegates nothing")
    }
    async fn await_task(
        &self,
        _: &Caller,
        _: &str,
        _: u64,
    ) -> Result<seq_mcp::TaskResult, HarnessError> {
        unreachable!("the conformance turn awaits nothing")
    }
    async fn memory_read(
        &self,
        _: &Caller,
        _: &str,
        _: u32,
    ) -> Result<Vec<MemoryEntry>, HarnessError> {
        Ok(vec![])
    }
    async fn memory_write(&self, _: &Caller, entry: MemoryEntry) -> Result<(), HarnessError> {
        self.calls.lock().unwrap().push((
            "memory_write".into(),
            json!({"scope": entry.scope, "key": entry.key, "body": entry.body}),
        ));
        Ok(())
    }
    async fn inbox(&self, _: &Caller) -> Result<InboxView, HarnessError> {
        self.calls.lock().unwrap().push(("inbox".into(), json!({})));
        Ok(InboxView {
            thread_id: 0,
            pending: vec![],
            delivered: vec![],
            outgoing: vec![],
            team: vec![],
        })
    }
}

/// Serve one `HarnessServer` per connection on the ipc socket at `sock`; the fake providers reach it
/// through the `fake-mcp-stdio` bridge as their `seq` MCP server.
fn serve_seq(rec: Arc<Rec>, sock: PathBuf) {
    let listener = sequence_core::ipc::bind(&sock).expect("harness socket binds");
    let caller = Caller {
        run_id: RUN_ID.into(),
        depth: 0,
    };
    tokio::spawn(async move {
        while let Ok(conn) = listener.accept().await {
            let rec = rec.clone();
            let caller = caller.clone();
            tokio::spawn(async move {
                let Ok((r, w)) = conn.authenticate().await else {
                    return;
                };
                use rmcp::ServiceExt;
                let server = HarnessServer::new(rec, caller, seq_mcp::DEFAULT_MAX_DEPTH);
                if let Ok(running) = server.serve((r, w)).await {
                    let _ = running.waiting().await;
                }
            });
        }
    });
}

/// The `seq` server the run's provider gets: the Python bridge to the test's socket.
fn seq_spec(py: &Path, sock: &Path) -> McpServerSpec {
    let bridge = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins/fake-mcp-stdio");
    McpServerSpec {
        name: "seq".into(),
        command: py.to_path_buf(),
        args: vec![
            bridge.to_string_lossy().into_owned(),
            sock.to_string_lossy().into_owned(),
        ],
        env: vec![],
    }
}

/// What one turn left behind: the asks the transport surfaced, the prompts the person saw, the
/// resolutions in the order they went out, the steps, and the answer text.
struct Seen {
    asks: Vec<(String, String, String, Value)>, // (id, tool, label, input), in order
    prompts: Vec<ApprovalRequest>,
    resolved: Vec<String>, // approval ids in the order respond_with answered them
    steps: Vec<(Option<String>, String, String, StepStatus)>,
    text: String,
}

/// One pending ask: the transport's id and the tool and input to judge, plus the person's answer
/// when the policy asks.
struct PendingAsk {
    id: String,
    tool: String,
    input: Value,
    deny: bool,
}

/// Judge one pending ask and answer it on the transport: what failover::drive does with an approval,
/// here delayed until both asks are out.
async fn answer(
    hub: &Arc<ApprovalHub>,
    asks_rx: &mut mpsc::UnboundedReceiver<ApprovalRequest>,
    seen: &mut Seen,
    s: &mut dyn Session,
    ask: PendingAsk,
) {
    let hub2 = hub.clone();
    let tool = ask.tool.clone();
    let mut judge = tokio::spawn(async move { hub2.request_why(RUN_ID, &tool, ask.input).await });
    let (d, why) = tokio::select! {
        res = &mut judge => res.expect("request_why finished"),
        prompt = asks_rx.recv() => {
            let prompt = prompt.expect("asks stream open");
            seen.prompts.push(prompt.clone());
            assert!(
                hub.respond(&prompt.id, if ask.deny { Decision::Deny } else { Decision::Allow }),
                "the person's answer reached the pending question"
            );
            judge.await.expect("request_why finished")
        }
    };
    s.respond_with(&ask.id, d, why.as_deref()).await.unwrap();
}

/// The conformance turn with the answers held back: both approval asks are collected before either
/// is answered, then the second is answered first. Every event waits on the same deadline, so a turn
/// that deadlocks on a held-back answer fails here, it does not hang.
async fn run(provider: &str, mode: Mode) -> (Seen, Arc<Rec>) {
    let (acct, dir) = account(
        provider,
        match provider {
            "claude" => "CLAUDE_CONFIG_DIR",
            "codex" => "CODEX_HOME",
            _ => "HOME",
        },
    );
    let sock = std::env::temp_dir().join(format!("pa-{}-{provider}.sock", std::process::id()));
    let rec = Arc::new(Rec::default());
    serve_seq(rec.clone(), sock.clone());
    let py = PathBuf::from(if cfg!(windows) { "python" } else { "python3" });
    let mcp = seq_spec(&py, &sock);
    let mut spec = SessionSpec::new(
        bin(match provider {
            "claude" => "fake-claude",
            "codex" => "fake-codex",
            _ => "fake-acp",
        }),
        acct,
    );
    spec.cwd = dir.path().to_path_buf();
    match provider {
        "claude" => {
            spec.args = vec![
                "--mcp-config".into(),
                json!({"mcpServers": {"seq": {"command": mcp.command.to_string_lossy(), "args": mcp.args}}})
                    .to_string(),
            ];
        }
        _ => spec.mcp_servers.push(mcp),
    }
    let (hub, mut asks_rx) = ApprovalHub::new(mode);
    // A friend's run: the one run whose agent's asks reach the person (full auto, Dec 4).
    hub.set_run_peer(RUN_ID, mode);
    let mut s: Box<dyn Session> = match provider {
        "claude" => Box::new(claude::ClaudeSession::start(spec).await.unwrap()),
        "codex" => Box::new(codex::CodexSession::start(spec).await.unwrap()),
        _ => Box::new(acp::AcpSession::start(spec).await.unwrap()),
    };
    s.prompt("conform").await.unwrap();
    let mut seen = Seen {
        asks: vec![],
        prompts: vec![],
        resolved: vec![],
        steps: vec![],
        text: String::new(),
    };
    loop {
        let ev = tokio::time::timeout(Duration::from_secs(60), s.events().recv())
            .await
            .expect("timed out waiting for an event")
            .expect("event stream closed");
        match ev {
            AgentEvent::Approval {
                id,
                tool,
                input,
                label,
            } => {
                // No answer yet: the second ask must arrive while the first is still open, which is
                // the whole point. Once both are out they are answered second first; the turn's
                // first call (the inbox call) is the one the person denies.
                seen.asks
                    .push((id.clone(), tool.clone(), label, input.clone()));
                if seen.asks.len() == 2 {
                    let ask = |k: usize, deny: bool| {
                        let (id, tool, _, input) = seen.asks[k].clone();
                        PendingAsk {
                            id,
                            tool,
                            input,
                            deny,
                        }
                    };
                    let (b, a) = (ask(1, false), ask(0, true));
                    answer(&hub, &mut asks_rx, &mut seen, &mut *s, b).await;
                    answer(&hub, &mut asks_rx, &mut seen, &mut *s, a).await;
                }
            }
            AgentEvent::ApprovalResolved { id, .. } => seen.resolved.push(id),
            AgentEvent::Step {
                id,
                target,
                label,
                status,
                ..
            } => seen.steps.push((id, target, label, status)),
            AgentEvent::Text { delta, .. } => seen.text.push_str(&delta),
            AgentEvent::Done { .. } | AgentEvent::Exit { .. } => break,
            _ => {}
        }
    }
    s.close().await;
    (seen, rec)
}

/// Whether a step's label names the call (see conformance.rs).
fn is_call_step(label: &str, words: &[&str]) -> bool {
    let l = label.to_lowercase();
    words.iter().any(|w| l.contains(w))
}

/// Every transport keys a call's steps in `id`.
fn call_key(id: &Option<String>) -> Option<&str> {
    id.as_deref()
}

/// One expected call outcome: the running step's label word and the terminal status it reaches.
fn check_steps(seen: &Seen, provider: &str, words: &[&str], denied: bool) {
    let running: Vec<&str> = seen
        .steps
        .iter()
        .filter(|(_, _, label, status)| {
            *status == StepStatus::Running && is_call_step(label, words)
        })
        .filter_map(|(id, _, _, _)| call_key(id))
        .collect();
    assert_eq!(
        running.len(),
        1,
        "{provider}: exactly one running step names {words:?}: {:?}",
        seen.steps
    );
    let id = running[0];
    let terminal: Vec<StepStatus> = seen
        .steps
        .iter()
        .filter(|(sid, _, _, status)| call_key(sid) == Some(id) && *status != StepStatus::Running)
        .map(|(_, _, _, status)| *status)
        .collect();
    assert_eq!(
        terminal,
        vec![if denied {
            StepStatus::Failed
        } else {
            StepStatus::Done
        }],
        "{provider}: the {words:?} call's result returned under its own id {id}"
    );
}

#[tokio::test]
async fn two_calls_pending_at_once_answered_in_reverse() {
    for provider in ["claude", "codex", "acp"] {
        // Every provider's ask names the seq tool: the ACP mapper now keeps the call's Sequence identity instead of
        // leaking the vendor's generic kind ("other").
        let (ask_a, ask_b) = ("mcp__seq__inbox", "mcp__seq__memory");
        for (mode, prompts_wanted) in [(Mode::Ask, 2), (Mode::Auto, 2)] {
            let (seen, rec) = run(provider, mode).await;

            // Both asks were pending at once: two asks, distinct ids, first the inbox call then the
            // memory call — and no answer went out before both were in hand (the loop above holds
            // every answer until the second ask, so arriving here proves it).
            assert_eq!(seen.asks.len(), 2, "{provider}/{mode:?}: two asks");
            let ((id_a, tool_a, label_a, _), (id_b, tool_b, label_b, _)) =
                (&seen.asks[0], &seen.asks[1]);
            assert_ne!(id_a, id_b, "{provider}/{mode:?}: ask ids must not collapse");
            if provider == "acp" {
                assert_eq!(label_a, "mcp__seq__inbox", "{provider}/{mode:?}: ask 0");
                assert_eq!(label_b, "mcp__seq__memory", "{provider}/{mode:?}: ask 1");
            } else {
                assert_eq!(tool_a, ask_a, "{provider}/{mode:?}: ask 0");
                assert_eq!(tool_b, ask_b, "{provider}/{mode:?}: ask 1");
            }

            // The answers went out in reverse: the second call resolved before the first, and the
            // person's prompts arrived in that order too.
            assert_eq!(
                seen.resolved,
                vec![id_b.clone(), id_a.clone()],
                "{provider}/{mode:?}: the second ask was answered first"
            );
            assert_eq!(
                seen.prompts.len(),
                prompts_wanted,
                "{provider}/{mode:?}: one prompt per call while the policy asks"
            );
            if prompts_wanted > 0 {
                assert_eq!(
                    seen.prompts[0].tool, ask_b,
                    "{provider}/{mode:?}: asked 1 first"
                );
                assert_eq!(
                    seen.prompts[1].tool, ask_a,
                    "{provider}/{mode:?}: asked 0 second"
                );
            }

            // What the harness executed: in Skip both calls in order; otherwise the denied inbox
            // call never reached it and the allowed memory call did.
            let calls = rec.calls.lock().unwrap().clone();
            match mode {
                Mode::Skip => {
                    assert_eq!(calls.len(), 2, "{provider}/Skip: both calls ran");
                    assert_eq!(calls[0].0, "inbox", "{provider}/Skip: call order kept");
                    assert_eq!(
                        calls[1].0, "memory_write",
                        "{provider}/Skip: call order kept"
                    );
                    assert_eq!(calls[1].1["key"], "conform");
                }
                _ => {
                    assert_eq!(
                        calls.len(),
                        1,
                        "{provider}/{mode:?}: the denied call never executed: {calls:?}"
                    );
                    assert_eq!(calls[0].0, "memory_write");
                    assert_eq!(calls[0].1["key"], "conform");
                }
            }

            // Each result returned under its own call id: a denied call fails, an allowed one
            // finishes; both running steps precede either of their results.
            let denied = mode != Mode::Skip;
            check_steps(&seen, provider, &["inbox"], denied);
            check_steps(&seen, provider, &["memory", "remembered"], false);
            for k in 0..2 {
                assert!(
                    seen.text.contains(&format!(" conform {k} ")),
                    "{provider}/{mode:?}: call {k} was answered: {}",
                    seen.text
                );
                assert!(
                    seen.text.contains(&format!(" result {k}: ")),
                    "{provider}/{mode:?}: call {k}'s result: {}",
                    seen.text
                );
            }
        }
    }
}
