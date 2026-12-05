//! Cross-provider conformance (pilot-agent gap 3): the same Pilot turn through fake Claude
//! (stream-json), fake Codex (app-server) and fake ACP, against a real `seq` harness server.
//!
//! The turn lists the harness's tools, then makes two `seq` calls — `inbox` and `memory write` —
//! before either result, each through its transport's own permission ask. Both classify `Term`, so
//! `approval::policy` says: Ask and Auto put one prompt per call to the person (the test denies the
//! inbox call, which must then never reach the harness); Skip asks nothing and runs both. On every
//! transport the harness must see the same thing: the same tool list, two distinct approval asks in
//! call order, exactly one prompt per call, the denied call absent, the allowed call's result under
//! its own call id. A dropped call, a crossed id or a skipped approval fails this test.
//!
//! ACP's `session/request_permission` carries no tool name or input, only the call's title and kind.
//! The client rejoins the ask to the tool call it already announced, so the hub sees the real Sequence
//! tool and input there too; the first kind (`delete`) still classifies destructive like a denial-sensitive call.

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

const RUN_ID: &str = "conform-run";

fn bin(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(format!("{name}{}", if cfg!(windows) { ".cmd" } else { "" }))
}

fn account(provider: &str, var: &str) -> (AccountEnv, tempfile::TempDir) {
    let d = tempfile::Builder::new()
        .prefix(&format!("conform-{provider}-"))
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

/// A `seq` harness that serves the real tool list and records every call that reaches it: the proof
/// that a denied call never executed and that two calls ran in order.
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
        while let Ok((r, w)) = listener.accept().await {
            let rec = rec.clone();
            let caller = caller.clone();
            tokio::spawn(async move {
                use rmcp::ServiceExt;
                let server = HarnessServer::new(rec, caller, seq_mcp::DEFAULT_MAX_DEPTH);
                if let Ok(running) = server.serve((r, w)).await {
                    let _ = running.waiting().await;
                }
            });
        }
    });
}

/// The `seq` server the run's provider gets: the Python bridge to the test's socket. Claude takes it
/// as `--mcp-config` inline JSON; Codex and ACP take the same spec as `mcp_servers.seq`.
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
/// steps, the answer text, and what the harness recorded.
struct Seen {
    asks: Vec<(String, String, String, Value)>, // (id, tool, label, input), in order
    prompts: Vec<ApprovalRequest>,
    // (id, target, label, status): Claude and Codex key a call's steps in `id`; ACP keys them in
    // `target` (its toolCallId), which is that transport's own pairing.
    steps: Vec<(Option<String>, String, String, StepStatus)>,
    text: String,
}

async fn run(provider: &str, mode: Mode) -> (Seen, Arc<Rec>, Vec<String>) {
    let (acct, dir) = account(
        provider,
        match provider {
            "claude" => "CLAUDE_CONFIG_DIR",
            "codex" => "CODEX_HOME",
            _ => "HOME",
        },
    );
    // Short on purpose: a unix socket path must fit SUN_LEN (104 on macOS).
    let sock = std::env::temp_dir().join(format!("sc-{}-{provider}.sock", std::process::id()));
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
    let expected_tools = expected_tools(rec.clone()).await;
    // The ask whose answer is a deny: Claude and Codex asks name the seq tool; ACP asks name only
    // the call's kind (`delete` for the denied inbox call).
    let deny_tool = match provider {
        "acp" => "delete",
        _ => "mcp__seq__inbox",
    };
    let mut s: Box<dyn Session> = match provider {
        "claude" => Box::new(claude::ClaudeSession::start(spec).await.unwrap()),
        "codex" => Box::new(codex::CodexSession::start(spec).await.unwrap()),
        _ => Box::new(acp::AcpSession::start(spec).await.unwrap()),
    };
    s.prompt("conform").await.unwrap();
    let mut seen = Seen {
        asks: vec![],
        prompts: vec![],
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
                // Exactly what failover::drive does with an approval event: the hub decides, the
                // session is answered. `request_why` blocks on the person when the policy asks, so
                // it runs beside the asks stream and the prompt is answered there.
                seen.asks
                    .push((id.clone(), tool.clone(), label, input.clone()));
                let hub2 = hub.clone();
                let mut judge =
                    tokio::spawn(async move { hub2.request_why(RUN_ID, &tool, input).await });
                let (d, why) = tokio::select! {
                    res = &mut judge => res.expect("request_why finished"),
                    prompt = asks_rx.recv() => {
                        let prompt = prompt.expect("asks stream open");
                        seen.prompts.push(prompt.clone());
                        let denied = prompt.tool == deny_tool || prompt.label.contains("inbox");
                        assert!(
                            hub.respond(&prompt.id, if denied { Decision::Deny } else { Decision::Allow }),
                            "the person's answer reached the pending question"
                        );
                        judge.await.expect("request_why finished")
                    }
                };
                s.respond_with(&id, d, why.as_deref()).await.unwrap();
            }
            AgentEvent::Step {
                id,
                target,
                label,
                status,
                ..
            } => seen.steps.push((id, target, label, status)),
            AgentEvent::Text { delta } => seen.text.push_str(&delta),
            AgentEvent::Done { .. } | AgentEvent::Exit { .. } => break,
            _ => {}
        }
    }
    s.close().await;
    (seen, rec, expected_tools)
}

/// The `seq` tool set the test's server offers: the expected list every transport must report.
async fn expected_tools(rec: Arc<Rec>) -> Vec<String> {
    let caller = Caller {
        run_id: RUN_ID.into(),
        depth: 0,
    };
    let server = HarnessServer::new(rec, caller, seq_mcp::DEFAULT_MAX_DEPTH);
    let mut names: Vec<String> = server
        .listed_tools()
        .await
        .iter()
        .map(|t| t.name.to_string())
        .collect();
    names.sort();
    names
}

/// The `seq` tool names the turn reported (` tools=[...]` in the agent's text).
fn listed_tools(seen: &Seen) -> Vec<String> {
    let i = seen
        .text
        .find(" tools=")
        .expect("the turn reported its tool list");
    let start = seen.text[i + " tools=".len()..]
        .find('[')
        .map(|j| i + " tools=".len() + j)
        .unwrap();
    let rest = &seen.text[start..];
    let end = rest.find(']').unwrap() + 1;
    let names: Vec<String> = serde_json::from_str(&rest[..end]).expect("a JSON tool list");
    names
}

/// Whether a step's label names the call: Codex and Claude phrase `memory write` as "Remembered",
/// ACP steps carry the call's `mcp__seq__<tool>` title.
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
async fn two_seq_calls_conform_across_providers_and_modes() {
    let mut tool_lists: Vec<(String, Vec<String>)> = vec![];
    for provider in ["claude", "codex", "acp"] {
        // Claude and Codex asks name the seq tool and carry its input. ACP repeats no input in its
        // permission request, so the client rejoins it to the announced call before the hub sees it.
        let (ask_a, ask_b) = ("mcp__seq__inbox", "mcp__seq__memory");
        for (mode, prompts_wanted) in [(Mode::Ask, 2), (Mode::Auto, 2), (Mode::Skip, 0)] {
            let (seen, rec, expected) = run(provider, mode).await;

            // (a) the same `seq` tool set on every transport — the real server's own list.
            let got = listed_tools(&seen);
            assert_eq!(got, expected, "{provider}/{mode:?}: the seq tool set");
            tool_lists.push((format!("{provider}/{mode:?}"), got));

            // (b) two asks in call order, distinct ids, each answered exactly once.
            assert_eq!(
                seen.asks.len(),
                2,
                "{provider}/{mode:?}: two calls, two asks"
            );
            let ((id_a, tool_a, label_a, input_a), (id_b, tool_b, label_b, input_b)) =
                (&seen.asks[0], &seen.asks[1]);
            assert_ne!(id_a, id_b, "{provider}/{mode:?}: ask ids must not collapse");
            match provider {
                "acp" => {
                    assert_eq!(
                        label_a, "mcp__seq__inbox",
                        "{provider}/{mode:?}: ask 0 is the inbox call"
                    );
                    assert_eq!(
                        label_b, "mcp__seq__memory",
                        "{provider}/{mode:?}: ask 1 is the memory call"
                    );
                    assert_eq!(
                        input_b["action"], "write",
                        "{provider}/{mode:?}: ask 1 keeps the announced input"
                    );
                }
                _ => {
                    assert_eq!(
                        tool_a, ask_a,
                        "{provider}/{mode:?}: ask 0 is the inbox call"
                    );
                    assert_eq!(
                        tool_b, ask_b,
                        "{provider}/{mode:?}: ask 1 is the memory call"
                    );
                    assert_eq!(input_a, &json!({}), "{provider}/{mode:?}: ask 0's input");
                    assert_eq!(
                        input_b["action"], "write",
                        "{provider}/{mode:?}: ask 1's input"
                    );
                }
            }

            // Exactly one approval prompt per call, and only when approval::policy asks: Term asks
            // in Ask and Auto, runs in Skip.
            assert_eq!(
                seen.prompts.len(),
                prompts_wanted,
                "{provider}/{mode:?}: one prompt per call while the policy asks"
            );
            if prompts_wanted > 0 {
                assert_eq!(seen.prompts[0].tool, ask_a);
                assert_eq!(seen.prompts[1].tool, ask_b);
                assert_eq!(seen.prompts[0].run_id, RUN_ID);
                assert_eq!(seen.prompts[1].run_id, RUN_ID);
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
                    assert_eq!(calls[0].1["body"], "two-call");
                }
            }

            // Each call's result returned under its own call id: a denied call fails, an allowed one
            // finishes; the two running steps of the turn precede either of their results.
            let denied = mode != Mode::Skip;
            check_steps(&seen, provider, &["inbox"], denied);
            check_steps(&seen, provider, &["memory", "remembered"], false);
            let call_step = |l: &str| is_call_step(l, &["inbox", "memory", "remembered"]);
            let first_terminal = seen
                .steps
                .iter()
                .position(|(_, _, l, s)| *s != StepStatus::Running && call_step(l))
                .expect("a call result");
            let running_calls = seen.steps[..first_terminal]
                .iter()
                .filter(|(_, _, l, s)| *s == StepStatus::Running && call_step(l))
                .count();
            assert_eq!(
                running_calls, 2,
                "{provider}/{mode:?}: both calls were made before either result"
            );

            // The turn's own account of what happened: both calls answered, both results named.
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
    // The tool list is one set: identical on every transport, in every mode.
    let all_same = tool_lists.windows(2).all(|w| w[0].1 == w[1].1);
    assert!(
        all_same,
        "the seq tool list differs by transport: {tool_lists:?}"
    );
}
