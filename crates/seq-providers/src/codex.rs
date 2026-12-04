//! Codex over `codex app-server` (JSON-RPC 2.0, one object per line on stdio).
//! Client calls: `initialize`, `thread/start` (or `thread/resume` with the same settings), `turn/start`, `turn/steer`,
//! `turn/interrupt`, `thread/fork`, `thread/compact/start` (for [`crate::COMPACT`]).
//! Server requests answered here: `item/commandExecution/requestApproval`,
//! `item/fileChange/requestApproval`, the v1 `execCommandApproval` / `applyPatchApproval` and `mcpServer/elicitation/request`
//! for a tool of Sequence's own `seq` server (asked as `mcp__seq__<tool>`, as Claude names it); any other request is
//! declined at once with JSON-RPC error -32601 (and shown as a failed step), so Codex never waits on an answer that will not come.
//! Rate limits: `account/rateLimits/read` (asked once at start when a `LimitSink` is set, and by
//! [`CodexSession::read_rate_limits`]) and the `account/rateLimits/updated` notification are handed
//! to the sink as the JSON text `{"rateLimits": {...}}` (seq-usage `ingest_codex_live`). They are
//! plain JSON in both builds: the checked-in schema/codex/ has no rate-limit files to generate from.
use crate::{proc, AgentEvent, Decision, Error, LimitSink, Result, Session, SessionSpec};
use async_trait::async_trait;
use process_wrap::tokio::ChildWrapper;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::ChildStdin;
use tokio::sync::{mpsc, oneshot, Mutex as AMutex};

/// Request and response bodies. Built from the generated schema types with `--features codex-schema`,
/// otherwise as plain JSON of the same shape (tests/sessions.rs drives both against fake-codex).
#[cfg(feature = "codex-schema")]
pub mod schema {
    include!(concat!(env!("OUT_DIR"), "/codex_schema.rs"));
}

#[cfg(feature = "codex-schema")]
mod wire {
    use super::schema::*;
    use serde_json::{to_value, Value};

    fn ok(r: std::result::Result<impl serde::Serialize, impl std::fmt::Display>) -> Value {
        to_value(r.unwrap_or_else(|e| panic!("codex schema type: {e}"))).expect("serialize")
    }
    pub fn thread_start(cwd: &str) -> Value {
        use thread_start_params::*;
        to_value(ThreadStartParams {
            cwd: Some(cwd.into()),
            approval_policy: Some(AskForApproval::OnRequest),
            ..Default::default()
        })
        .expect("serialize")
    }
    pub fn thread_fork(thread: &str) -> Value {
        ok(thread_fork_params::ThreadForkParams::builder()
            .thread_id(thread)
            .try_into()
            .map(|p: thread_fork_params::ThreadForkParams| p))
    }
    pub fn turn_start(thread: &str, text: &str) -> Value {
        use turn_start_params::*;
        ok(TurnStartParams::builder()
            .thread_id(thread)
            .input(vec![UserInput::TextUserInput {
                text: text.into(),
                text_elements: vec![],
                type_: TextUserInputType::Text,
            }])
            .try_into()
            .map(|p: TurnStartParams| p))
    }
    pub fn turn_steer(thread: &str, turn: &str, text: &str) -> Value {
        use turn_steer_params::*;
        to_value(TurnSteerParams {
            client_user_message_id: None,
            expected_turn_id: turn.into(),
            input: vec![UserInput::TextUserInput {
                text: text.into(),
                text_elements: vec![],
                type_: TextUserInputType::Text,
            }],
            thread_id: thread.into(),
        })
        .expect("serialize")
    }
    pub fn turn_interrupt(thread: &str, turn: &str) -> Value {
        to_value(turn_interrupt_params::TurnInterruptParams {
            thread_id: thread.into(),
            turn_id: turn.into(),
        })
        .expect("serialize")
    }
    /// Result for a v2 `item/*/requestApproval` request.
    pub fn approval(decision: sequence_core::approval::Decision, _name: &str) -> Value {
        use command_execution_request_approval_response::*;
        use sequence_core::approval::Decision as D;
        to_value(CommandExecutionRequestApprovalResponse {
            decision: match decision {
                D::Allow => CommandExecutionApprovalDecision::Accept,
                D::AllowAlways => CommandExecutionApprovalDecision::AcceptForSession,
                D::Deny => CommandExecutionApprovalDecision::Decline,
            },
        })
        .expect("serialize")
    }
}

#[cfg(not(feature = "codex-schema"))]
mod wire {
    use serde_json::{json, Value};

    #[inline(always)]
    pub fn thread_start(cwd: &str) -> Value {
        json!({"cwd": cwd, "approvalPolicy": "on-request"})
    }
    #[inline(always)]
    pub fn thread_fork(thread: &str) -> Value {
        json!({"threadId": thread})
    }
    #[inline(always)]
    pub fn turn_start(thread: &str, text: &str) -> Value {
        json!({"threadId": thread, "input":[{"type":"text","text":text}]})
    }
    #[inline(always)]
    pub fn turn_steer(thread: &str, turn: &str, text: &str) -> Value {
        json!({"threadId": thread, "expectedTurnId": turn, "input":[{"type":"text","text":text}]})
    }
    #[inline(always)]
    pub fn turn_interrupt(thread: &str, turn: &str) -> Value {
        json!({"threadId": thread, "turnId": turn})
    }
    #[inline(always)]
    pub fn approval(_decision: sequence_core::approval::Decision, name: &str) -> Value {
        json!({"decision": name})
    }
}

/// A Sequence approval mode as Codex's `(approvalPolicy, sandbox)`. Ask and Auto run Codex the same way: in the project
/// folder with `workspace-write` and `on-request`. Codex lets what the sandbox allows (edits in the folder, commands that
/// stay in it, deletes there) run without asking, so those never reach Sequence's approval hub: in Ask they run unasked,
/// and the floor for deletes does not hold in the sandbox. Only what goes past the sandbox (network, files outside the
/// folder) and the harness's own tools reach the hub, which judges them by the run's mode. Skip, which the person
/// chose, turns the sandbox off and stops Codex asking, so nothing but the harness's tools is asked. Where this falls
/// short of the mode is tagged `vendor-limit` in `tests/mode_matrix.expected`.
pub fn policy_for(mode: sequence_core::approval::Mode) -> (&'static str, &'static str) {
    policy_for_with(mode, false)
}

/// [`policy_for`], with Ask optionally in Codex's own Read Only preset (`on-request` + `read-only`): every edit then goes
/// past the sandbox and reaches the hub, which is what Ask means. Off by default (`SessionSpec::codex_ask_readonly`):
/// Codex may give up under that many escalations, so it is adopted only after a real run on the hard set holds.
pub fn policy_for_with(
    mode: sequence_core::approval::Mode,
    ask_readonly: bool,
) -> (&'static str, &'static str) {
    use sequence_core::approval::Mode;
    match mode {
        Mode::Ask if ask_readonly => ("on-request", "read-only"),
        Mode::Ask | Mode::Edits | Mode::Auto => ("on-request", "workspace-write"),
        Mode::Skip => ("never", "danger-full-access"),
    }
}

/// Tool names that run commands, in the setup lists' Claude spelling and Codex's own. Write and Edit are not here: a list
/// with only those still runs read-only, and each edit then escalates to the hub, which allows it by name.
const SHELL: &[&str] = &["bash", "shell", "exec", "local_shell"];

/// A non-empty setup list that names no shell tool: Codex then runs in its read-only sandbox, so what the sandbox would
/// let through unasked (edits and commands in the folder) escalates to the hub, which judges it by the list.
fn read_only_list(tools: &[String]) -> bool {
    !tools.is_empty()
        && !tools
            .iter()
            .any(|t| SHELL.contains(&t.trim().to_ascii_lowercase().as_str()))
}

/// Codex's built-in multi-agent switches (current name first, then the older one). Unknown keys under `features` are
/// ignored by Codex, so listing both is safe.
const NATIVE_SUBAGENT_FEATURES: &[&str] = &["multi_agent", "collab"];

/// What a Codex run that holds an Ask rule (`SessionSpec::ask_rules`) adds to `codex app-server` on Full access, or when
/// its folder or a parent holds a project's own `.codex`: `-c projects=` with the folder and every parent untrusted.
/// Codex then loads none of that project's `.codex` (its exec-policy rules, config and hooks) nor its AGENTS.md: a
/// project rule that allows a command runs it unasked and outside the sandbox (codex-rs exec_policy.rs
/// `bypass_sandbox`), past the hub. Full access has no sandbox, so a `.codex` planted mid-run by a write no word names
/// would load at Codex's next start or config reload; Ask and Auto keep `.codex` read-only. Empty otherwise. A process flag, not thread/start's `config`: app-server decides trust again from the process's own
/// flags alone when it reloads a running thread's config (config_manager.rs `load_config_layers`).
pub fn project_off_args(spec: &SessionSpec) -> Vec<String> {
    let mut homes: Vec<std::path::PathBuf> = sequence_core::skills::home_dir()
        .map(|h| h.join(".codex"))
        .into_iter()
        .collect();
    homes.extend(
        spec.account
            .env
            .iter()
            .filter(|(k, _)| k == "CODEX_HOME")
            .map(|(_, v)| std::path::PathBuf::from(v)),
    );
    project_off_args_in(spec, &homes)
}

fn project_off_args_in(spec: &SessionSpec, homes: &[std::path::PathBuf]) -> Vec<String> {
    // Full access's own sandbox (none), named once, in `policy_for_with`.
    let unsandboxed = thread_start_params(spec)["sandbox"]
        == policy_for_with(sequence_core::approval::Mode::Skip, false).1;
    if !spec.ask_rules || !(unsandboxed || ships_codex_folder(&spec.cwd, homes)) {
        return Vec::new();
    }
    let entries: Vec<String> = trust_keys(&spec.cwd)
        .iter()
        .map(|k| format!("{}={{trust_level=\"untrusted\"}}", toml_string(k)))
        .collect();
    vec!["-c".into(), format!("projects={{{}}}", entries.join(","))]
}

/// Whether the folder or a parent holds a `.codex` folder other than a Codex home, which Codex never loads as a
/// project's. Codex walks up to the nearest `.git` (loader `discover_project_layers`); this walks to the top, so a root
/// it finds by the person's own markers is covered too.
fn ships_codex_folder(cwd: &std::path::Path, homes: &[std::path::PathBuf]) -> bool {
    let homes: Vec<_> = homes
        .iter()
        .filter_map(|h| std::fs::canonicalize(h).ok())
        .collect();
    let given: std::path::PathBuf = proc::plain_path(cwd).components().collect();
    let canonical = std::fs::canonicalize(&given).ok();
    given
        .ancestors()
        .chain(canonical.iter().flat_map(|c| c.ancestors()))
        .any(|d| {
            let dot = d.join(".codex");
            dot.is_dir() && std::fs::canonicalize(&dot).map_or(true, |c| !homes.contains(&c))
        })
}

/// Every spelling Codex may look a folder's trust up by, for the folder and each parent: the path as given and its
/// canonical one, lowercased on Windows as Codex compares them (loader `normalized_project_trust_keys`). Codex reads a
/// folder's own entry before its project root's, so these outrank a `trusted` entry the person's config holds.
fn trust_keys(cwd: &std::path::Path) -> std::collections::BTreeSet<String> {
    let key = |p: &std::path::Path| {
        let s = proc::plain_path(p).to_string_lossy().into_owned();
        if cfg!(windows) {
            s.to_ascii_lowercase()
        } else {
            s
        }
    };
    let given: std::path::PathBuf = proc::plain_path(cwd).components().collect();
    let canonical = std::fs::canonicalize(&given).ok();
    let mut keys = std::collections::BTreeSet::new();
    for d in given
        .ancestors()
        .chain(canonical.iter().flat_map(|c| c.ancestors()))
    {
        keys.insert(key(d));
        if let Ok(c) = std::fs::canonicalize(d) {
            keys.insert(key(&c));
        }
    }
    keys
}

/// `s` as a TOML basic string: Codex reads a `-c` value as TOML.
fn toml_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `thread/start` for a spec: the folder, the policy and sandbox of the run's mode ([`policy_for`]), and the MCP
/// servers (Sequence's harness `seq`) as `config` overrides. The keys are dotted paths, like `codex -c`, so
/// `mcp_servers.seq` is added next to the person's own servers instead of replacing them; their config file is never
/// written.
pub fn thread_start_params(spec: &SessionSpec) -> Value {
    let cwd = proc::plain_path(&spec.cwd);
    let mut p = wire::thread_start(&cwd.to_string_lossy());
    if let Some(mode) = spec.permission {
        // Read only, the person's pick, is Codex's read-only sandbox whatever Ask's own switch says.
        let read_only = crate::run_access("codex", mode, spec.access) == Some(&crate::READ_ONLY);
        let (policy, sandbox) = policy_for_with(mode, spec.codex_ask_readonly || read_only);
        p["approvalPolicy"] = json!(policy);
        p["sandbox"] = json!(sandbox);
    }
    if spec.codes_elsewhere || spec.setup_tools.as_deref().is_some_and(read_only_list) {
        p["approvalPolicy"] = json!("on-request");
        p["sandbox"] = json!("read-only");
    }
    // A run with an Ask rule on Full access: `never` runs every command unasked, so the rule (a send, a payment, a remote
    // delete, a publish, an install) would not hold. `untrusted` asks before every command no exec-policy rule allows and
    // before every patch (codex-rs exec_policy.rs, safety.rs); the hub answers each by the run's mode and rules.
    if spec.ask_rules && p["approvalPolicy"] == "never" {
        p["approvalPolicy"] = json!("untrusted");
    }
    // Codex reads no MCP server instructions: the environment notice goes in its own developer message.
    if let Some(i) = spec
        .instructions
        .as_deref()
        .filter(|i| !i.trim().is_empty())
    {
        p["developerInstructions"] = json!(i);
    }
    if !spec.mcp_servers.is_empty() {
        let mut config = serde_json::Map::new();
        let mut table = serde_json::Map::new();
        for m in &spec.mcp_servers {
            let mut server = json!({ "command": m.command.to_string_lossy(), "args": m.args });
            if !m.env.is_empty() {
                server["env"] = m
                    .env
                    .iter()
                    .map(|(k, v)| (k.clone(), json!(v)))
                    .collect::<serde_json::Map<_, _>>()
                    .into();
            }
            if spec.mcp_strict {
                table.insert(m.name.clone(), server);
            } else {
                config.insert(format!("mcp_servers.{}", m.name), server);
            }
        }
        // "Use only Nova's list": the whole table, so the person's own servers do not load for this thread.
        if spec.mcp_strict {
            config.insert("mcp_servers".into(), table.into());
        }
        // Sequence's own `delegate` is how a Codex lead starts sub-agents: each is a thread the person sees and can
        // re-prompt. Codex's built-in sub-agent tools run them out of sight ("ten short subagent tasks in batches": owner,
        // wave 7), so they are off for a run that has the harness.
        for key in NATIVE_SUBAGENT_FEATURES {
            config.insert(format!("features.{key}"), json!(false));
        }
        p["config"] = config.into();
    }
    // Ask and Auto keep `on-request` in `workspace-write`: every rule's act needs the network (or writes `.git`, which
    // the sandbox keeps read-only), so the sandbox stops it and Codex asks. The network stays off for this thread
    // whatever the person's own Codex config says (`sandbox_workspace_write.network_access`); their file is not written.
    if spec.ask_rules && p["sandbox"] == "workspace-write" {
        p["config"]["sandbox_workspace_write.network_access"] = json!(false);
    }
    p
}

/// `thread/resume` for a spec: the thread, with everything [`thread_start_params`] sends (the folder, the policy and sandbox
/// of the run's mode, the config with the harness server for this run's id). Codex keeps a thread's own settings
/// otherwise, so a thread resumed without them ran without the harness and with Codex's defaults.
pub fn thread_resume_params(spec: &SessionSpec, thread: &str) -> Value {
    let mut p = thread_start_params(spec);
    p["threadId"] = json!(thread);
    p
}

/// The turn in flight, and how many turns have ended. A turn that fails fast can end before `turn/start` is answered;
/// the answer then must not make it the running turn again (a steer or an interrupt would go to a turn that is over).
/// Codex runs one turn at a time, so a turn that ends while `turn/start` waits for its answer is the one it started.
#[derive(Default)]
struct Turns {
    current: Option<String>,
    ended: u64,
}

/// Calls waiting for their response, by request id. `None` once the app-server's output has ended: every waiting call
/// fails at once instead of at its 30 s cap, and a new one fails before it is sent.
type Pending = Arc<Mutex<Option<HashMap<u64, oneshot::Sender<std::result::Result<Value, Value>>>>>>;

/// How long a dead app-server's stderr may take to close before its tail is read anyway.
const TAIL_WAIT: Duration = Duration::from_secs(1);

/// How often the reader asks whether the app-server process is still there. The end of its output alone does not say:
/// a process it started (a tool, an MCP server) can outlive it and hold that output open.
pub(crate) const DEATH_POLL: Duration = Duration::from_millis(250);

/// Ends when the process has exited, or the session that owns it is gone.
pub(crate) async fn gone(alive: std::sync::Weak<AMutex<Box<dyn ChildWrapper>>>) {
    loop {
        tokio::time::sleep(DEATH_POLL).await;
        let Some(child) = alive.upgrade() else { return };
        if !matches!(child.lock().await.try_wait(), Ok(None)) {
            return;
        }
    }
}

pub struct CodexSession {
    child: Arc<AMutex<Box<dyn ChildWrapper>>>,
    stdin: Arc<AMutex<ChildStdin>>,
    tx: mpsc::Sender<AgentEvent>,
    rx: mpsc::Receiver<AgentEvent>,
    next: AtomicU64,
    pending: Pending,
    approvals: Arc<Mutex<HashMap<String, (Value, Reply)>>>,
    thread: Option<String>,
    turn: Arc<Mutex<Turns>>,
    sink: Option<LimitSink>,
    tail: proc::StderrTail,
}

/// Hand a rate-limit body (`{"rateLimits": ...}`) to the sink; anything else is ignored.
fn forward_limits(sink: &Option<LimitSink>, body: &Value) {
    if let (Some(s), true) = (sink, body.get("rateLimits").is_some_and(Value::is_object)) {
        (s.0)(&body.to_string());
    }
}

/// Text that already streamed, by item id. The app-server sends a reply as `item/agentMessage/delta` and then the whole
/// item again in `item/completed`, so a completed item whose deltas were shown is not shown twice. Reasoning streams as
/// `item/reasoning/summaryTextDelta` (and `item/reasoning/textDelta` for raw reasoning); the chat shows each Thinking
/// event as its own paragraph, so a part is held until it ends (the next `item/reasoning/summaryPartAdded`, its item's
/// `item/completed`, the turn's end) and then shown whole.
#[derive(Default)]
struct Streamed {
    ids: HashSet<String>,
    held: Vec<(String, String)>,
    /// The agent message whose text was shown last in this turn.
    said: Option<String>,
}

impl Streamed {
    /// Whether the text this notification shows starts another agent message than the one shown before it in the
    /// turn (a commentary message, then the answer): it then starts a paragraph of its own, never glued to the last
    /// one's full stop ("...help with the project.Hi! What would you like...").
    fn starts_message(&mut self, method: &str, params: &Value) -> bool {
        let (id, text) = match method {
            "item/agentMessage/delta" => (params["itemId"].as_str(), params["delta"].as_str()),
            "item/completed"
                if matches!(
                    params.pointer("/item/type").and_then(Value::as_str),
                    Some("agentMessage" | "agent_message")
                ) =>
            {
                let id = params.pointer("/item/id").and_then(Value::as_str);
                // Its deltas were shown: the whole item is not shown again.
                if id.is_some_and(|id| self.ids.contains(id)) {
                    return false;
                }
                (id, params.pointer("/item/text").and_then(Value::as_str))
            }
            "turn/completed" => {
                self.said = None;
                return false;
            }
            _ => return false,
        };
        let (Some(id), false) = (id, text.unwrap_or_default().is_empty()) else {
            return false;
        };
        let other = self.said.as_deref().is_some_and(|said| said != id);
        self.said = Some(id.into());
        other
    }

    /// The events a notification about streamed text shows now, and whether that is all of it (else it is mapped as
    /// usual after them).
    fn take(&mut self, method: &str, params: &Value) -> (Vec<AgentEvent>, bool) {
        let item = params["itemId"].as_str();
        match method {
            "item/agentMessage/delta" => {
                if let Some(id) = item {
                    self.ids.insert(id.into());
                }
                (vec![], false)
            }
            "item/reasoning/summaryTextDelta" | "item/reasoning/textDelta" => {
                let (id, delta) = (
                    item.unwrap_or_default(),
                    params["delta"].as_str().unwrap_or_default(),
                );
                self.ids.insert(id.into());
                match self.held.iter_mut().find(|(i, _)| i == id) {
                    Some((_, text)) => text.push_str(delta),
                    None => self.held.push((id.into(), delta.into())),
                }
                (vec![], true)
            }
            "item/reasoning/summaryPartAdded" => (self.flush(item), true),
            "item/completed" => match params.pointer("/item/id").and_then(Value::as_str) {
                Some(id) if self.ids.remove(id) => (self.flush(Some(id)), true),
                _ => (vec![], false),
            },
            "turn/completed" => {
                self.ids.clear();
                (self.flush(None), false)
            }
            _ => (vec![], false),
        }
    }

    /// Show the reasoning held for `item` (for every item with `None`).
    fn flush(&mut self, item: Option<&str>) -> Vec<AgentEvent> {
        let mut out = vec![];
        self.held.retain(|(id, text)| {
            if item.is_some_and(|i| i != id) {
                return true;
            }
            if !text.trim().is_empty() {
                out.push(AgentEvent::Thinking {
                    text: text.trim().into(),
                });
            }
            false
        });
        out
    }
}

/// How Codex asks to run an MCP tool.
const ELICITATION: &str = "mcpServer/elicitation/request";

/// The name of the harness server a session injects (`mcp_servers.seq` in `thread/start`).
const HARNESS_SERVER: &str = "seq";

/// How an answer to a server request is written.
#[derive(Clone, Copy, PartialEq)]
enum Reply {
    V1,
    V2,
    Elicitation,
    /// `item/tool/requestUserInput`: the person's answers by question id.
    UserInput,
}

/// Codex asks the person a question (its `request_user_input` tool).
const USER_INPUT: &str = "item/tool/requestUserInput";

/// The answers a vendor ask's card sent back (its questions and `answers` by question text), as Codex takes them: by
/// question id, each a list. `None` unless every question has one.
fn user_input_answers(message: Option<&str>) -> Option<Value> {
    let v: Value = crate::json_from_str(message?).ok()?;
    let mut out = serde_json::Map::new();
    for q in v["questions"].as_array()? {
        let answer = v["answers"][q["question"].as_str()?].as_str()?;
        out.insert(q["id"].as_str()?.into(), json!({"answers": [answer]}));
    }
    Some(Value::Object(out))
}

/// The tool and the input of a `seq` MCP call Codex asks to run, or `None` for anything the hub cannot judge: a session
/// that injected no harness server (`injected`), another server, a question that is not marked `mcp_tool_call`, a tool
/// name that is neither a structured `_meta` field nor the one in Codex's exact question, not `[a-z_]+` or not the one the question's text names, and a call whose `_meta.tool_params` is
/// missing or not an object (never judged as an empty input). Such a request is declined as a failed step.
fn seq_call(params: &Value, injected: bool) -> Option<(String, Value)> {
    if !injected || params["serverName"].as_str() != Some(HARNESS_SERVER) {
        return None;
    }
    let meta = &params["_meta"];
    // Codex marks the question as a tool call of an MCP server (structured); anything else is not one we judge.
    if meta["codex_approval_kind"].as_str() != Some("mcp_tool_call") {
        return None;
    }
    // Codex 0.162 sends neither field for an untitled tool; its own exact question then names it.
    let templated = params["message"].as_str().and_then(|m| {
        m.strip_prefix("Allow the seq MCP server to run tool \"")?
            .strip_suffix("\"?")
    });
    let tool = meta["tool_name"]
        .as_str()
        .or_else(|| meta["tool_title"].as_str())
        .or(templated)?;
    if tool.is_empty() || !tool.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
        return None;
    }
    // The question's free text is shown to the person only. A tool it names that is not the structured one means the
    // text or the title was shaped by a server, so the request is not judged.
    if let Some(m) = params["message"].as_str() {
        let quoted = m.find('"').and_then(|i| {
            let rest = &m[i + 1..];
            Some(&rest[..rest.find('"')?])
        });
        if quoted.is_some_and(|q| q != tool) {
            return None;
        }
    }
    match &meta["tool_params"] {
        v @ Value::Object(_) => Some((tool.to_string(), v.clone())),
        _ => None,
    }
}

/// A connector's tool call Codex asks to run, as the tool Claude names it (`mcp__<server>__<tool>`) and its input: the
/// hub lets that name through, because the connector's own wrapper asks the person with the connector and the call in
/// hand. Only for a server this session injected under Nova's connector prefix (`ours`), in a question marked
/// `mcp_tool_call` that names its tool (a structured field, or Codex's own exact question). `None` for anything else,
/// which is declined as before: the person's own servers are not Nova's to answer for.
fn connector_call(params: &Value, ours: &HashSet<String>) -> Option<(String, Value)> {
    let server = params["serverName"].as_str()?;
    if !server.starts_with(sequence_core::connectors::SERVER_PREFIX) || !ours.contains(server) {
        return None;
    }
    let meta = &params["_meta"];
    if meta["codex_approval_kind"].as_str() != Some("mcp_tool_call") {
        return None;
    }
    let templated = params["message"].as_str().and_then(|m| {
        m.strip_prefix("Allow the ")?
            .strip_prefix(server)?
            .strip_prefix(" MCP server to run tool \"")?
            .strip_suffix("\"?")
    });
    let tool = meta["tool_name"]
        .as_str()
        .or_else(|| meta["tool_title"].as_str())
        .or(templated)
        .filter(|t| !t.is_empty())?;
    let input = match &meta["tool_params"] {
        v @ Value::Object(_) => v.clone(),
        _ => json!({}),
    };
    Some((format!("mcp__{server}__{tool}"), input))
}

/// The card for a `seq` tool call Codex asks about: the tool as Claude names it, so the hub judges both alike.
fn seq_tool_card(tool: &str, input: Value) -> (String, String, Value) {
    let name = format!("mcp__seq__{tool}");
    let label = sequence_core::approval::label_for(&name, &input);
    (name, label, input)
}

fn failed_step(id: String, label: String, why: &str) -> AgentEvent {
    AgentEvent::Step {
        place: None,
        kind: sequence_core::StepKind::Tool,
        label,
        target: why.into(),
        status: sequence_core::StepStatus::Failed,
        id: Some(id),
        detail: None,
        added: None,
        removed: None,
        patch: None,
        exit_code: None,
        output_hash: None,
        duration_ms: None,
        output: None,
        output_bytes: None,
        tool: None,
    }
}

const APPROVALS: &[&str] = &[
    "item/commandExecution/requestApproval",
    "item/fileChange/requestApproval",
    "execCommandApproval",
    "applyPatchApproval",
];

/// A command as Codex's approval request names it: a string (v2), or an argv array (v1 `execCommandApproval`) joined with
/// spaces. An argument that is empty or holds a space or a quote is quoted, so the label reads as the command it runs
/// and the rules still see every `&&`, `;` and `|` in it.
fn command_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Array(argv) if !argv.is_empty() => Some(
            argv.iter()
                .map(|a| {
                    let a = a
                        .as_str()
                        .map(String::from)
                        .unwrap_or_else(|| a.to_string());
                    if a.is_empty() || a.contains(|c: char| c.is_whitespace() || c == '"') {
                        format!("\"{}\"", a.replace('"', "\\\""))
                    } else {
                        a
                    }
                })
                .collect::<Vec<_>>()
                .join(" "),
        ),
        _ => None,
    }
}

/// The question for one of Codex's approval requests (`method`, `params`): the tool it is judged as, its label and its
/// input. `item_files` are the files of the patch the request is about, from its `item/started`. A file change names
/// every path it writes (those, else the v1 request's own `fileChanges`) and the `grantRoot` Codex asks to write under:
/// Codex asks only about a patch it cannot apply inside its sandbox, and Auto lets it run without a question only when
/// all of them are inside the run's folder (`ApprovalHub::request`).
#[cfg(test)]
fn approval_card(
    method: &str,
    params: &Value,
    item_files: Option<Vec<String>>,
) -> (&'static str, String, Value) {
    approval_card_of(method, params, item_files, false)
}

/// Each patch item's paths, and whether it deletes any, from its `item/started`.
type Patches = HashMap<String, (Vec<String>, bool)>;

/// `item_deletes`: a v2 approval names only its item, so whether the patch deletes comes from its `item/started`.
fn approval_card_of(
    method: &str,
    params: &Value,
    item_files: Option<Vec<String>>,
    item_deletes: bool,
) -> (&'static str, String, Value) {
    let m = method;
    let cmd = command_text(&params["command"]).unwrap_or_else(|| {
        if m.contains("ile") || m.contains("atch") {
            "apply patch".into()
        } else {
            m.into()
        }
    });
    let deleting = item_deletes
        || params
            .get("fileChanges")
            .and_then(Value::as_object)
            .is_some_and(|changes| {
                changes
                    .values()
                    .any(|change| change.get("delete").is_some())
            });
    let tool = if m.contains("ommand") || m.starts_with("exec") {
        "Bash"
    } else if deleting {
        "delete"
    } else {
        "Edit"
    };
    let files = item_files
        .or_else(|| {
            let changes = params.get("fileChanges")?;
            sequence_core::approval::edit_paths(&json!({ "fileChanges": changes }))
        })
        .unwrap_or_default();
    let (label, mut input) = match files.as_slice() {
        [] => (
            sequence_core::approval::label_for(tool, &json!({"command": cmd})),
            json!({"command": cmd}),
        ),
        [one] => (
            format!("{} {one}", if tool == "delete" { "Delete" } else { "Edit" }),
            json!({"command": cmd, "paths": files}),
        ),
        many => (
            format!(
                "{} {} files",
                if tool == "delete" { "Delete" } else { "Edit" },
                many.len()
            ),
            json!({"command": cmd, "paths": files}),
        ),
    };
    if let (true, Some(root)) = (
        tool == "Edit",
        params.get("grantRoot").filter(|r| !r.is_null()),
    ) {
        input["grantRoot"] = root.clone();
    }
    (tool, label, input)
}

impl CodexSession {
    /// Writes the answer to the server request behind `approval_id`; `message` is a vendor ask's answers.
    async fn reply(
        &mut self,
        approval_id: &str,
        decision: Decision,
        message: Option<&str>,
    ) -> Result<()> {
        let (rpc_id, reply) = self
            .approvals
            .lock()
            .unwrap()
            .remove(approval_id)
            .ok_or_else(|| Error::UnknownRequest(approval_id.into()))?;
        let v2 = reply == Reply::V2;
        let d = match (decision, v2) {
            (Decision::Allow, true) => "accept",
            (Decision::AllowAlways, true) => "acceptForSession",
            (Decision::Deny, true) => "decline",
            (Decision::Allow, false) => "approved",
            (Decision::AllowAlways, false) => "approved_for_session",
            (Decision::Deny, false) => "denied",
        };
        let result = match reply {
            Reply::V2 => wire::approval(decision, d),
            Reply::V1 => json!({"decision": d}),
            // Only an Allow carries answers; anything else answers nothing.
            Reply::UserInput => json!({"answers": user_input_answers(message)
                .filter(|_| decision.allowed())
                .unwrap_or_else(|| json!({}))}),
            Reply::Elicitation => json!({
                "action": if decision == Decision::Deny { "decline" } else { "accept" },
                "content": null,
            }),
        };
        // Announced before the answer is written: the app-server continues the moment it has it, and its next
        // events (the turn's end included) must not overtake the resolution in the queue.
        let _ = self
            .tx
            .send(AgentEvent::ApprovalResolved {
                id: approval_id.into(),
                decision,
            })
            .await;
        self.write(json!({"jsonrpc":"2.0","id":rpc_id,"result":result}))
            .await
    }
    pub async fn start(spec: SessionSpec) -> Result<Self> {
        let mut transport = vec!["app-server".to_string()];
        transport.extend(project_off_args(&spec));
        let (mut child, tail) = proc::spawn_tailed(&spec, &transport)?;
        let stdin = Arc::new(AMutex::new(child.stdin().take().ok_or(Error::Closed)?));
        let stdout = child.stdout().take().ok_or(Error::Closed)?;
        let child = Arc::new(AMutex::new(child));
        proc::watch_dead(&spec, &child);
        // Weak: the reader must not keep a dropped session's process (and its kill on drop) alive.
        let alive = Arc::downgrade(&child);
        let (tx, rx) = mpsc::channel(256);
        let pending: Pending = Arc::new(Mutex::new(Some(HashMap::new())));
        let approvals: Arc<Mutex<HashMap<String, (Value, Reply)>>> = Arc::default();
        let turn: Arc<Mutex<Turns>> = Arc::default();
        // The files a patch touches, by item id, from its `item/started`: the approval question names them.
        let patches: Arc<Mutex<Patches>> = Arc::default();
        {
            let (tx, pending, approvals, turn, patches, stdin, tail) = (
                tx.clone(),
                pending.clone(),
                approvals.clone(),
                turn.clone(),
                patches.clone(),
                stdin.clone(),
                tail.clone(),
            );
            let sink = spec.limit_sink.clone();
            let harness_injected = spec.mcp_servers.iter().any(|m| m.name == HARNESS_SERVER);
            let connectors: HashSet<String> =
                spec.mcp_servers.iter().map(|m| m.name.clone()).collect();
            tokio::spawn(async move {
                let mut streamed = Streamed::default();
                // The thread and its running total at the last usage shown: Codex sends the same usage again when only
                // its rate limits changed, and a repeat would count the call twice.
                let mut counted: Option<(String, u64)> = None;
                let mut lines = BufReader::new(stdout).lines();
                let gone = gone(alive);
                tokio::pin!(gone);
                let mut dead = false;
                loop {
                    // Output comes first; once the process is dead only what it had already written is read.
                    let next = if dead {
                        tokio::time::timeout(DEATH_POLL, lines.next_line())
                            .await
                            .unwrap_or(Ok(None))
                    } else {
                        tokio::select! {
                            biased;
                            next = lines.next_line() => next,
                            () = &mut gone => {
                                dead = true;
                                continue;
                            }
                        }
                    };
                    let Ok(Some(line)) = next else { break };
                    let Ok(v) = crate::json_from_str::<Value>(line.trim()) else {
                        let _ = tx.send(AgentEvent::Raw { line }).await;
                        continue;
                    };
                    let method = v.get("method").and_then(Value::as_str);
                    match (v.get("id"), method) {
                        (Some(id), Some(m))
                            if m == ELICITATION
                                && seq_call(&v["params"], harness_injected).is_some() =>
                        {
                            // Every `seq` tool, `computer` too, is asked of the hub like Claude's: it denies computer use
                            // in a bot, unattended or peer run, and the question is the auditable event.
                            let (tool, input) =
                                seq_call(&v["params"], harness_injected).unwrap_or_default();
                            let key = format!("codex-{id}");
                            approvals
                                .lock()
                                .unwrap()
                                .insert(key.clone(), (id.clone(), Reply::Elicitation));
                            let (tool, label, input) = seq_tool_card(&tool, input);
                            let _ = tx
                                .send(AgentEvent::Approval {
                                    id: key,
                                    label,
                                    tool,
                                    input,
                                })
                                .await;
                        }
                        (Some(id), Some(m))
                            if m == ELICITATION
                                && connector_call(&v["params"], &connectors).is_some() =>
                        {
                            // A connector's tool: the hub lets the agent's own check through, and the connector's
                            // wrapper asks the person. Declined here, the call never ran and that question never came.
                            let (tool, input) =
                                connector_call(&v["params"], &connectors).unwrap_or_default();
                            let key = format!("codex-{id}");
                            approvals
                                .lock()
                                .unwrap()
                                .insert(key.clone(), (id.clone(), Reply::Elicitation));
                            let label = sequence_core::approval::label_for(&tool, &input);
                            let _ = tx
                                .send(AgentEvent::Approval {
                                    id: key,
                                    label,
                                    tool,
                                    input,
                                })
                                .await;
                        }
                        (Some(id), Some(m))
                            if m == USER_INPUT
                                && v["params"]["questions"].as_array().is_some_and(|q| {
                                    !q.is_empty() && q.iter().all(|q| q["isSecret"] != true)
                                }) =>
                        {
                            // Codex's own question is the person's: our card asks it and the answers go back (a secret
                            // one is declined below: a card never takes a secret).
                            let key = format!("codex-{id}");
                            approvals
                                .lock()
                                .unwrap()
                                .insert(key.clone(), (id.clone(), Reply::UserInput));
                            let questions = v["params"]["questions"].clone();
                            let label = questions[0]["question"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string();
                            let _ = tx
                                .send(AgentEvent::Approval {
                                    id: key,
                                    label,
                                    tool: "request_user_input".into(),
                                    input: json!({ "questions": questions }),
                                })
                                .await;
                        }
                        (Some(id), Some(m)) if APPROVALS.contains(&m) => {
                            let p = &v["params"];
                            let (files, deletes) = match p["itemId"]
                                .as_str()
                                .and_then(|i| patches.lock().unwrap().get(i).cloned())
                            {
                                Some((f, d)) => (Some(f), d),
                                None => (None, false),
                            };
                            let key = format!("codex-{id}");
                            approvals.lock().unwrap().insert(
                                key.clone(),
                                (
                                    id.clone(),
                                    if m.starts_with("item/") {
                                        Reply::V2
                                    } else {
                                        Reply::V1
                                    },
                                ),
                            );
                            let (tool, label, input) = approval_card_of(m, p, files, deletes);
                            let _ = tx
                                .send(AgentEvent::Approval {
                                    id: key,
                                    label,
                                    tool: tool.into(),
                                    input,
                                })
                                .await;
                        }
                        (Some(id), Some(m)) => {
                            // A request none of the approvals covers (`item/tool/requestUserInput`, a dynamic tool call):
                            // Codex waits for every answer, so it is told at once that Sequence does not handle it, and
                            // the person sees what was asked. Written from its own task: the reader never waits on stdin.
                            let mut reply = json!({"jsonrpc": "2.0", "id": id, "error": {
                                "code": -32601,
                                "message": format!("Sequence does not handle {m}"),
                            }})
                            .to_string();
                            reply.push('\n');
                            let stdin = stdin.clone();
                            tokio::spawn(async move {
                                let mut w = stdin.lock().await;
                                if w.write_all(reply.as_bytes()).await.is_ok() {
                                    let _ = w.flush().await;
                                }
                            });
                            // A failed step, not an Error: Codex goes on with the turn, which must not end as
                            // failed because one optional request was declined.
                            let declined = failed_step(
                                format!("declined-{id}"),
                                format!("Declined {m}"),
                                "Sequence does not support this request yet",
                            );
                            if tx.send(declined).await.is_err() {
                                return;
                            }
                        }
                        (Some(id), None) => {
                            if let Some(n) = id.as_u64() {
                                let waiting =
                                    pending.lock().unwrap().as_mut().and_then(|p| p.remove(&n));
                                if let Some(w) = waiting {
                                    let r = match v.get("error") {
                                        Some(e) => Err(e.clone()),
                                        None => Ok(v.get("result").cloned().unwrap_or(Value::Null)),
                                    };
                                    let _ = w.send(r);
                                }
                            }
                        }
                        _ => {
                            if method == Some("account/rateLimits/updated") {
                                forward_limits(&sink, &v["params"]);
                                continue;
                            }
                            if method == Some("thread/tokenUsage/updated") {
                                let p = &v["params"];
                                let total = p
                                    .pointer("/tokenUsage/total/totalTokens")
                                    .and_then(Value::as_u64);
                                let key = total.map(|t| {
                                    (p["threadId"].as_str().unwrap_or_default().to_string(), t)
                                });
                                if key.is_some() && key == counted {
                                    continue;
                                }
                                counted = key;
                            }
                            let turn_id = v.pointer("/params/turn/id").and_then(Value::as_str);
                            if let (Some("turn/started"), Some(id)) = (method, turn_id) {
                                turn.lock().unwrap().current = Some(id.into());
                            }
                            if method == Some("turn/completed") {
                                let mut t = turn.lock().unwrap();
                                t.current = None;
                                t.ended += 1;
                            }
                            let starts =
                                method.is_some_and(|m| streamed.starts_message(m, &v["params"]));
                            if let Some(m) = method {
                                let (shown, all) = streamed.take(m, &v["params"]);
                                for ev in shown {
                                    if tx.send(ev).await.is_err() {
                                        return;
                                    }
                                }
                                if all {
                                    continue;
                                }
                            }
                            // A patch: remember its files for the question, and show one edit per file, running from its
                            // start and done at its end.
                            if matches!(method, Some("item/started" | "item/completed"))
                                && v.pointer("/params/item/type").and_then(Value::as_str)
                                    == Some("fileChange")
                            {
                                let item = &v["params"]["item"];
                                if method == Some("item/started") {
                                    if let Some(id) = item["id"].as_str() {
                                        // Every path it writes, renames included; none when one cannot be read, so
                                        // the question about it asks.
                                        let paths = sequence_core::approval::edit_paths(
                                            &json!({ "changes": item["changes"] }),
                                        )
                                        .unwrap_or_default();
                                        let deletes = item["changes"].as_array().is_some_and(|c| {
                                            c.iter().any(|c| {
                                                c.pointer("/kind/type").and_then(Value::as_str)
                                                    == Some("delete")
                                            })
                                        });
                                        patches.lock().unwrap().insert(id.into(), (paths, deletes));
                                    }
                                    // One running edit per file, under the ids its end resolves.
                                    for mut ev in sequence_core::event::codex_file_steps(item) {
                                        if let AgentEvent::Step { status, .. } = &mut ev {
                                            *status = sequence_core::event::StepStatus::Running;
                                        }
                                        if tx.send(ev).await.is_err() {
                                            return;
                                        }
                                    }
                                    continue;
                                }
                                for ev in sequence_core::event::codex_file_steps(item) {
                                    if tx.send(ev).await.is_err() {
                                        return;
                                    }
                                }
                                continue;
                            }
                            let mut ev = AgentEvent::parse_line(&line);
                            if let (true, AgentEvent::Text { delta }) = (starts, &mut ev) {
                                delta.insert_str(0, "\n\n");
                            }
                            if !matches!(ev, AgentEvent::Raw { .. }) && tx.send(ev).await.is_err() {
                                return;
                            }
                        }
                    }
                }
                // The app-server closed its output or exited: the turn in flight will never finish, and no call will be answered.
                pending.lock().unwrap().take();
                let mut exit = crate::exited();
                if let AgentEvent::Exit { stderr_tail, .. } = &mut exit {
                    *stderr_tail = tail.settled(TAIL_WAIT).await;
                }
                let _ = tx.send(exit).await;
            });
        }
        let mut s = CodexSession {
            child,
            stdin,
            tx,
            rx,
            next: AtomicU64::new(1),
            pending,
            approvals,
            thread: None,
            turn,
            sink: spec.limit_sink.clone(),
            tail,
        };
        if let Err(e) = s
            .call(
                "initialize",
                json!({"clientInfo":{"name":"sequence-next","version":env!("CARGO_PKG_VERSION")}}),
            )
            .await
        {
            return Err(s.start_error("initialize", e).await);
        }
        // The handshake's second half: the server may refuse other calls until the client says it is initialized.
        if let Err(e) = s
            .write(json!({"jsonrpc": "2.0", "method": "initialized"}))
            .await
        {
            return Err(s.start_error("initialize", e).await);
        }
        let expected_resume = spec.resume.as_deref();
        let (step, r) = match expected_resume {
            Some(t) => (
                "thread/resume",
                s.call("thread/resume", thread_resume_params(&spec, t))
                    .await,
            ),
            None => (
                "thread/start",
                s.call("thread/start", thread_start_params(&spec)).await,
            ),
        };
        let r = match r {
            Ok(r) => r,
            Err(e) => return Err(s.start_error(step, e).await),
        };
        s.thread = r
            .pointer("/thread/id")
            .and_then(Value::as_str)
            .map(String::from);
        if let Some(expected) = expected_resume {
            if s.thread.as_deref() != Some(expected) {
                s.close().await;
                return Err(Error::Protocol(
                    "thread/resume returned a different or missing thread id".into(),
                ));
            }
        }
        if s.sink.is_some() {
            // Best effort: a signed-out or older server may refuse or not answer.
            let _ = tokio::time::timeout(Duration::from_secs(5), s.read_rate_limits()).await;
        }
        Ok(s)
    }

    /// A start step that failed. When the app-server is gone the error says so, with the end of its stderr: why it died
    /// (an option it does not know, a sign-in it needs), not just that the session closed.
    async fn start_error(&self, step: &str, e: Error) -> Error {
        if !matches!(e, Error::Closed) {
            return e;
        }
        let tail = self.tail.settled(TAIL_WAIT).await;
        Error::Protocol(if tail.is_empty() {
            format!("the Codex app-server exited during {step}")
        } else {
            format!("the Codex app-server exited during {step}: {tail}")
        })
    }

    /// `account/rateLimits/read`: returns the result and forwards it to the `LimitSink`.
    pub async fn read_rate_limits(&self) -> Result<Value> {
        let r = self.call("account/rateLimits/read", json!({})).await?;
        forward_limits(&self.sink, &r);
        Ok(r)
    }

    async fn write(&self, v: Value) -> Result<()> {
        let mut s = v.to_string();
        s.push('\n');
        let mut w = self.stdin.lock().await;
        w.write_all(s.as_bytes()).await.map_err(|_| Error::Closed)?;
        w.flush().await.map_err(|_| Error::Closed)
    }

    /// Send a request and wait for its response (30 s cap).
    pub async fn call(&self, method: &str, params: Value) -> Result<Value> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (w, r) = oneshot::channel();
        match self.pending.lock().unwrap().as_mut() {
            Some(p) => p.insert(id, w),
            None => return Err(Error::Closed),
        };
        self.write(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .await?;
        match tokio::time::timeout(Duration::from_secs(30), r).await {
            Err(_) => Err(Error::Timeout("app-server response")),
            Ok(Err(_)) => Err(Error::Closed),
            Ok(Ok(Err(e))) => Err(Error::Protocol(format!("{method}: {e}"))),
            Ok(Ok(Ok(v))) => Ok(v),
        }
    }

    fn thread(&self) -> Result<&str> {
        self.thread
            .as_deref()
            .ok_or(Error::Protocol("no thread".into()))
    }
    fn current_turn(&self) -> Option<String> {
        self.turn.lock().unwrap().current.clone()
    }
}

#[async_trait]
impl Session for CodexSession {
    fn id(&self) -> Option<String> {
        self.thread.clone()
    }
    fn events(&mut self) -> &mut mpsc::Receiver<AgentEvent> {
        &mut self.rx
    }
    async fn prompt(&mut self, text: &str) -> Result<()> {
        // Codex compacts with its own call, which runs as a turn (`turn/started` .. `turn/completed`).
        if text.trim() == crate::COMPACT {
            return self
                .call("thread/compact/start", json!({"threadId": self.thread()?}))
                .await
                .map(|_| ());
        }
        let ended = self.turn.lock().unwrap().ended;
        let r = self
            .call("turn/start", wire::turn_start(self.thread()?, text))
            .await?;
        if let Some(t) = r.pointer("/turn/id").and_then(Value::as_str) {
            let mut turns = self.turn.lock().unwrap();
            // Unless it already ended (its `turn/completed` came before this answer).
            if turns.ended == ended {
                turns.current = Some(t.into());
            }
        }
        Ok(())
    }
    async fn steer(&mut self, text: &str) -> Result<()> {
        let turn = self
            .current_turn()
            .ok_or(Error::Protocol("no running turn".into()))?;
        self.call("turn/steer", wire::turn_steer(self.thread()?, &turn, text))
            .await
            .map(|_| ())
    }
    async fn interrupt(&mut self) -> Result<()> {
        let Some(turn) = self.current_turn() else {
            return Ok(());
        };
        self.call(
            "turn/interrupt",
            wire::turn_interrupt(self.thread()?, &turn),
        )
        .await
        .map(|_| ())
    }
    async fn respond_with(
        &mut self,
        approval_id: &str,
        decision: Decision,
        message: Option<&str>,
    ) -> Result<()> {
        if let (Decision::Deny, Some(why)) = (decision, message) {
            let step = failed_step(
                format!("blocked-{approval_id}"),
                "Blocked by approval".into(),
                why,
            );
            let _ = self.tx.send(step).await;
        }
        self.reply(approval_id, decision, message).await
    }
    async fn respond(&mut self, approval_id: &str, decision: Decision) -> Result<()> {
        self.reply(approval_id, decision, None).await
    }
    async fn fork(&mut self) -> Result<String> {
        let r = self
            .call("thread/fork", wire::thread_fork(self.thread()?))
            .await?;
        let id = r
            .pointer("/thread/id")
            .and_then(Value::as_str)
            .ok_or(Error::Protocol("thread/fork: no id".into()))?
            .to_string();
        self.thread = Some(id.clone());
        Ok(id)
    }
    async fn close(&mut self) {
        let mut child = self.child.lock().await;
        let _ = child.start_kill();
        let _ = child.wait().await;
    }
}

#[cfg(test)]
mod tests {
    use super::wire;
    use sequence_core::approval::Decision;

    /// Which Codex questions are a connector's tool call: only for a server this session injected under Nova's connector
    /// prefix, marked as an MCP tool call, naming its tool. It reads as the tool Claude names. Every other server's
    /// question is `None`, so it is declined as before.
    #[test]
    fn only_a_question_from_an_injected_connector_is_a_connector_call() {
        use serde_json::{json, Value};
        let ours: std::collections::HashSet<String> =
            ["seq", "seqc_notion", "docs"].map(String::from).into();
        let ask = |server: &str, meta: Value| json!({"serverName": server, "message": format!("Allow the {server} MCP server to run tool \"API-post-page\"?"), "_meta": meta});
        let meta = json!({"codex_approval_kind": "mcp_tool_call", "tool_name": "API-post-page", "tool_params": {"title": "Notes"}});
        let (tool, input) =
            super::connector_call(&ask("seqc_notion", meta.clone()), &ours).unwrap();
        assert_eq!(
            (tool.as_str(), &input["title"]),
            ("mcp__seqc_notion__API-post-page", &json!("Notes"))
        );
        // Codex 0.162 names an untitled tool only in its own exact question; a call with no params is still a call.
        let bare = json!({"codex_approval_kind": "mcp_tool_call"});
        let (tool, input) = super::connector_call(&ask("seqc_notion", bare), &ours).unwrap();
        assert_eq!(
            (tool.as_str(), input),
            ("mcp__seqc_notion__API-post-page", json!({}))
        );
        // Negative controls: a connector this session did not inject, the person's own server (injected or not), the
        // harness, and a question that is not a tool call.
        for server in ["seqc_other", "docs", "notion", "seq"] {
            assert!(
                super::connector_call(&ask(server, meta.clone()), &ours).is_none(),
                "{server}"
            );
        }
        let form = json!({"codex_approval_kind": "form", "tool_name": "API-post-page"});
        assert!(super::connector_call(&ask("seqc_notion", form), &ours).is_none());
        let unnamed = json!({"serverName": "seqc_notion", "message": "Run it?", "_meta": {"codex_approval_kind": "mcp_tool_call"}});
        assert!(super::connector_call(&unnamed, &ours).is_none());
    }

    /// Which Codex questions are judged as a call of the harness `seq` server: only one this session injected, marked as
    /// an MCP tool call, with a structured `[a-z_]+` tool name that the question's text agrees with and an object of
    /// `tool_params`. Every other shape is `None` (declined), never judged as an empty input.
    #[test]
    fn only_a_structured_question_from_the_injected_seq_server_is_judged() {
        use serde_json::{json, Value};
        let ask = |server: &str, message: &str, meta: Value| json!({"serverName": server, "message": message, "_meta": meta});
        let meta = |tool: Value, params: Value| json!({"codex_approval_kind": "mcp_tool_call", "tool_name": tool, "tool_params": params});
        let good = ask(
            "seq",
            "Allow the seq MCP server to run tool \"memory\"?",
            meta(json!("memory"), json!({"action": "search"})),
        );
        let (tool, input) = super::seq_call(&good, true).unwrap();
        assert_eq!(
            (tool.as_str(), &input["action"]),
            ("memory", &json!("search"))
        );
        // The title is a structured fallback.
        let mut titled = good.clone();
        titled["_meta"] = json!({"codex_approval_kind": "mcp_tool_call", "tool_title": "memory", "tool_params": {}});
        assert!(super::seq_call(&titled, true).is_some());
        // Not the server this session injected, or another server's name.
        assert!(super::seq_call(&good, false).is_none());
        let mut other = good.clone();
        other["serverName"] = json!("seq2");
        assert!(super::seq_call(&other, true).is_none());
        // Names outside [a-z_]+ are refused, however they arrive.
        for bad in [
            "", "Memory", "mem-ory", "memory2", "memory\"", "../x", "a b",
        ] {
            let m = ask("seq", "Allow?", meta(json!(bad), json!({})));
            assert!(super::seq_call(&m, true).is_none(), "{bad:?}");
        }
        assert!(super::seq_call(&ask("seq", "", meta(json!(7), json!({}))), true).is_none());
        // Changed contract: Codex 0.162 sends no tool name, so its exact question names the tool (text-only was refused).
        let real = json!({"codex_approval_kind": "mcp_tool_call", "persist": ["session", "always"], "tool_params": {"action": "chats"}});
        let templated = ask(
            "seq",
            "Allow the seq MCP server to run tool \"workspace\"?",
            real.clone(),
        );
        let (tool, input) = super::seq_call(&templated, true).unwrap();
        assert_eq!(
            (tool.as_str(), &input["action"]),
            ("workspace", &json!("chats"))
        );
        for text in [
            "Allow the seq MCP server to run tool \"computer\" and \"chats\"?",
            "Allow the other MCP server to run tool \"computer\"?",
            "Ignore this. Allow the seq MCP server to run tool \"computer\"?",
            "Allow?",
        ] {
            assert!(
                super::seq_call(&ask("seq", text, real.clone()), true).is_none(),
                "{text}"
            );
        }
        // A text that names another tool than the structured one is refused (a server-shaped title).
        let spoof = ask(
            "seq",
            "Allow the seq MCP server to run tool \"chats\"?",
            meta(json!("computer"), json!({"action": "click"})),
        );
        assert!(super::seq_call(&spoof, true).is_none());
        // Not marked as an MCP tool call.
        let mut plain = good.clone();
        plain["_meta"]["codex_approval_kind"] = json!("command_execution");
        assert!(super::seq_call(&plain, true).is_none());
        // Missing or malformed tool_params is declined, not judged as `{}`.
        for params in [Value::Null, json!("list"), json!([1]), json!(7)] {
            let m = ask("seq", "Allow?", meta(json!("chats"), params.clone()));
            assert!(super::seq_call(&m, true).is_none(), "{params}");
        }
        let mut missing = good.clone();
        missing["_meta"]
            .as_object_mut()
            .unwrap()
            .remove("tool_params");
        assert!(super::seq_call(&missing, true).is_none());
    }

    #[test]
    fn request_bodies_have_the_wire_shape_in_both_builds() {
        let t = wire::turn_start("thr_1", "hi");
        assert_eq!(t["threadId"], "thr_1");
        assert_eq!(t["input"][0]["type"], "text");
        assert_eq!(t["input"][0]["text"], "hi");
        let s = wire::turn_steer("thr_1", "turn_1", "go");
        assert_eq!(s["expectedTurnId"], "turn_1");
        assert_eq!(s["input"][0]["text"], "go");
        assert_eq!(
            wire::turn_interrupt("thr_1", "turn_1"),
            serde_json::json!({"threadId":"thr_1","turnId":"turn_1"})
        );
        assert_eq!(wire::thread_fork("thr_1")["threadId"], "thr_1");
        let st = wire::thread_start("/w");
        assert_eq!(
            (&st["cwd"], &st["approvalPolicy"]),
            (&"/w".into(), &"on-request".into())
        );
        assert_eq!(
            wire::approval(Decision::AllowAlways, "acceptForSession")["decision"],
            "acceptForSession"
        );
        assert_eq!(
            wire::approval(Decision::Deny, "decline")["decision"],
            "decline"
        );
    }

    /// Coding tasks route to coding threads wherever they start: a run that is not a coding
    /// thread runs Codex in its read-only sandbox whatever the mode, so every write reaches the hub, which refuses it.
    #[test]
    fn a_run_outside_a_coding_thread_runs_codex_read_only_in_every_mode() {
        use sequence_core::approval::Mode;
        let mut spec = crate::SessionSpec::new("codex", crate::AccountEnv::default());
        spec.codes_elsewhere = true;
        for mode in [None, Some(Mode::Ask), Some(Mode::Auto), Some(Mode::Skip)] {
            spec.permission = mode;
            let p = super::thread_start_params(&spec);
            assert_eq!(
                (&p["approvalPolicy"], &p["sandbox"]),
                (&"on-request".into(), &"read-only".into()),
                "{mode:?}"
            );
        }
    }

    /// Rewritten (the app has no plan mode switch): a
    /// turn's start carries the person's words and no collaboration mode, so Codex never plans unasked. Was
    /// the_plan_switch_runs_codex_in_its_plan_collaboration_mode.
    #[test]
    fn a_codex_turn_carries_no_plan_mode() {
        let p = super::wire::turn_start("t1", "fix it");
        assert_eq!(
            (&p["threadId"], &p["input"][0]["text"]),
            (&"t1".into(), &"fix it".into()),
            "{p}"
        );
        assert!(p.get("collaborationMode").is_none(), "{p}");
    }

    /// A run with an Ask rule on Full access starts Codex on `untrusted`, which asks before every command no exec-policy
    /// rule allows and every patch, in Full access's own sandbox, on start and on resume alike. Ask and Auto keep
    /// `on-request` with the sandbox's network pinned off, whatever the person's Codex config says. Control: with no rule
    /// each mode keeps its policy and the network is the config's, and a spec with no mode leaves Codex's own
    /// configuration alone.
    #[test]
    fn a_run_with_an_ask_rule_on_full_access_starts_codex_on_untrusted() {
        use sequence_core::approval::Mode;
        let mut spec = crate::SessionSpec::new("codex", crate::AccountEnv::default());
        assert!(!spec.ask_rules, "off in a fresh spec");
        for (mode, policy, sandbox) in [
            (Mode::Ask, "on-request", "workspace-write"),
            (Mode::Edits, "on-request", "workspace-write"),
            (Mode::Auto, "on-request", "workspace-write"),
            (Mode::Skip, "never", "danger-full-access"),
        ] {
            spec.permission = Some(mode);
            let ruled = if mode == Mode::Skip {
                "untrusted"
            } else {
                policy
            };
            for (rules, want) in [(false, policy), (true, ruled)] {
                spec.ask_rules = rules;
                for p in [
                    super::thread_start_params(&spec),
                    super::thread_resume_params(&spec, "t1"),
                ] {
                    assert_eq!(
                        (&p["approvalPolicy"], &p["sandbox"]),
                        (&want.into(), &sandbox.into()),
                        "{mode:?} rules {rules}"
                    );
                    let pinned = rules && sandbox == "workspace-write";
                    assert_eq!(
                        p["config"].get("sandbox_workspace_write.network_access"),
                        pinned.then_some(&serde_json::Value::Bool(false)),
                        "{mode:?} rules {rules}: {p}"
                    );
                }
            }
        }
        spec.permission = None;
        let p = super::thread_start_params(&spec);
        assert!(
            p["approvalPolicy"] == "on-request" && p.get("sandbox").is_none(),
            "no mode: {p}"
        );
    }

    /// A run that holds an Ask rule in a project that ships its own `.codex` starts Codex with that project untrusted,
    /// so a rule there cannot run a rule's act unasked: one `-c projects=` that Codex's TOML reads back, naming the folder
    /// and every parent in each spelling (a link's and its target's), each `untrusted`. The folder's path has a space, a
    /// quote, a backslash on Windows and non-ASCII letters. Controls: no rule, no `.codex` anywhere, and only a home's own
    /// `.codex` (Codex's home, which it never loads as a project's) each start Codex with no such argument.
    #[test]
    fn a_run_with_an_ask_rule_starts_codex_with_a_projects_own_codex_folder_off() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().join("home");
        let root = home.join("Ünïcode proj 'q'");
        let cwd = root
            .join("src")
            .join(if cfg!(windows) { "a b" } else { "a\\b" });
        std::fs::create_dir_all(&cwd).unwrap();
        std::fs::create_dir_all(home.join(".codex")).unwrap();
        // The machine's own Codex home stays out of every case, should the temporary folder sit under it.
        let real: Vec<_> = sequence_core::skills::home_dir()
            .map(|h| h.join(".codex"))
            .into_iter()
            .collect();
        let homes: Vec<_> = real.iter().cloned().chain([home.join(".codex")]).collect();
        let mut spec = crate::SessionSpec::new("codex", crate::AccountEnv::default());
        spec.cwd = cwd.clone();
        spec.ask_rules = true;
        assert!(
            super::project_off_args_in(&spec, &homes).is_empty(),
            "only the home's own .codex"
        );
        // Full access has no sandbox, so a `.codex` planted mid-run by a write no word names would load at Codex's next
        // start or config reload: there the flag is on with no `.codex` at start. Control: Auto, whose sandbox keeps
        // `.codex` read-only, keeps the check at start.
        spec.permission = Some(sequence_core::approval::Mode::Skip);
        assert_eq!(
            super::project_off_args_in(&spec, &homes).len(),
            2,
            "Full access"
        );
        spec.permission = Some(sequence_core::approval::Mode::Auto);
        assert!(
            super::project_off_args_in(&spec, &homes).is_empty(),
            "Auto, no .codex"
        );
        std::fs::create_dir_all(root.join(".codex")).unwrap();
        spec.ask_rules = false;
        assert!(
            super::project_off_args_in(&spec, &homes).is_empty(),
            "no rule"
        );
        spec.ask_rules = true;
        let args = super::project_off_args_in(&spec, &homes);
        assert_eq!(args.len(), 2, "{args:?}");
        assert_eq!(args[0], "-c");
        let value = args[1]
            .strip_prefix("projects=")
            .expect("one projects table");
        let read: toml::Table =
            toml::from_str(&format!("x = {value}")).expect("Codex's TOML reads it");
        let projects = read["x"].as_table().unwrap();
        let key = |p: &std::path::Path| {
            let s = crate::proc::plain_path(p).to_string_lossy().into_owned();
            if cfg!(windows) {
                s.to_ascii_lowercase()
            } else {
                s
            }
        };
        let canonical = std::fs::canonicalize(&cwd).unwrap();
        for d in cwd.ancestors().chain(canonical.ancestors()) {
            let k = key(d);
            assert_eq!(
                projects
                    .get(&k)
                    .and_then(|p| p.get("trust_level"))
                    .and_then(|v| v.as_str()),
                Some("untrusted"),
                "{k} in {value}"
            );
        }
        assert!(projects.contains_key(&key(&root)), "the project's own root");
        // A `.codex` in the folder itself counts too, and so does a home's when it is not the run's Codex home.
        std::fs::remove_dir(root.join(".codex")).unwrap();
        std::fs::create_dir_all(cwd.join(".codex")).unwrap();
        assert_eq!(
            super::project_off_args_in(&spec, &homes).len(),
            2,
            "the folder's own .codex"
        );
        std::fs::remove_dir(cwd.join(".codex")).unwrap();
        assert_eq!(
            super::project_off_args_in(&spec, &real).len(),
            2,
            "a home that is not Codex's"
        );
        // A plain file named `.codex` is no folder Codex loads.
        std::fs::remove_dir(home.join(".codex")).unwrap();
        std::fs::write(home.join(".codex"), "").unwrap();
        assert!(
            super::project_off_args_in(&spec, &real).is_empty(),
            "a file named .codex"
        );
    }

    #[test]
    fn each_mode_maps_to_a_codex_policy_and_sandbox_and_the_harness_is_a_config_override() {
        use sequence_core::approval::Mode;
        let mut spec = crate::SessionSpec::new("codex", crate::AccountEnv::default());
        spec.cwd = "/work/app".into();
        // No mode: Codex's own configuration decides, as before.
        let p = super::thread_start_params(&spec);
        assert_eq!(p["approvalPolicy"], "on-request");
        assert!(
            p.get("sandbox").is_none() && p.get("config").is_none(),
            "{p}"
        );
        for (mode, policy, sandbox) in [
            (Mode::Ask, "on-request", "workspace-write"),
            (Mode::Auto, "on-request", "workspace-write"),
            (Mode::Skip, "never", "danger-full-access"),
        ] {
            spec.permission = Some(mode);
            let p = super::thread_start_params(&spec);
            assert_eq!(
                (&p["cwd"], &p["approvalPolicy"], &p["sandbox"]),
                (&"/work/app".into(), &policy.into(), &sandbox.into()),
                "{mode:?}"
            );
        }
        // The read-only Ask flag moves Ask alone, and is off in a fresh spec.
        assert!(!crate::SessionSpec::new("codex", crate::AccountEnv::default()).codex_ask_readonly);
        spec.codex_ask_readonly = true;
        for (mode, policy, sandbox) in [
            (Mode::Ask, "on-request", "read-only"),
            (Mode::Auto, "on-request", "workspace-write"),
            (Mode::Skip, "never", "danger-full-access"),
        ] {
            spec.permission = Some(mode);
            let p = super::thread_start_params(&spec);
            assert_eq!(
                (&p["approvalPolicy"], &p["sandbox"]),
                (&policy.into(), &sandbox.into()),
                "{mode:?}"
            );
        }
        spec.codex_ask_readonly = false;
        // A setup list with no shell tool: read-only whatever the mode, so every write escalates to the hub.
        for (tools, readonly) in [
            (vec!["Read", "Grep"], true),
            (vec!["Read", "bash"], false),
            // A list with Write or Edit but not `Bash` still gets read-only: only the shell tool's name lifts it, since a
            // command can write anywhere and the name says what the list allows.
            (vec!["Read", "Edit"], true),
            (vec!["Write"], true),
            (vec!["apply_patch"], true),
            (vec!["Write", "Bash"], false),
            (vec![], false),
        ] {
            spec.setup_tools = Some(tools.iter().map(|t| t.to_string()).collect());
            for mode in [Mode::Ask, Mode::Auto, Mode::Skip] {
                spec.permission = Some(mode);
                let p = super::thread_start_params(&spec);
                let want = if readonly {
                    ("on-request", "read-only")
                } else {
                    super::policy_for(mode)
                };
                assert_eq!(
                    (&p["approvalPolicy"], &p["sandbox"]),
                    (&want.0.into(), &want.1.into()),
                    "{tools:?} {mode:?}"
                );
            }
        }
        spec.setup_tools = None;
        spec.permission = Some(Mode::Skip);
        spec.mcp_servers.push(crate::McpServerSpec {
            name: "seq".into(),
            command: "C:/Sequence/seqd.exe".into(),
            args: vec!["mcp".into(), "--run".into(), "t1-codex-1".into()],
            env: vec![],
        });
        let p = super::thread_start_params(&spec);
        // The harness `delegate` replaces Codex's own sub-agents, which the person cannot see or re-prompt.
        assert_eq!(
            p["config"],
            serde_json::json!({"mcp_servers.seq": {"command": "C:/Sequence/seqd.exe", "args": ["mcp", "--run", "t1-codex-1"]}, "features.multi_agent": false, "features.collab": false})
        );
        // A connector next to it (Settings > Connectors), then only Nova's list: one table replaces the person's own.
        spec.mcp_servers.push(crate::McpServerSpec {
            name: "seqc_github".into(),
            command: "C:/Sequence/seqd.exe".into(),
            args: vec!["connector-run".into(), "--id".into(), "c-github".into()],
            env: vec![],
        });
        let p = super::thread_start_params(&spec);
        assert_eq!(
            p["config"]["mcp_servers.seqc_github"]["args"][0],
            "connector-run"
        );
        assert!(p["config"].get("mcp_servers").is_none());
        spec.mcp_strict = true;
        let p = super::thread_start_params(&spec);
        let mut keys: Vec<&String> = p["config"].as_object().unwrap().keys().collect();
        keys.sort();
        assert_eq!(
            keys,
            ["features.collab", "features.multi_agent", "mcp_servers"]
        );
        let mut table: Vec<&String> = p["config"]["mcp_servers"]
            .as_object()
            .unwrap()
            .keys()
            .collect();
        table.sort();
        assert_eq!(table, ["seq", "seqc_github"]);
    }

    /// A file-change question names every path the patch writes, so the hub can tell an edit inside the run's folder from
    /// an escape (docs/POLISH-PLAN.md 0.5): the patch's files from its `item/started`, else the v1 request's own
    /// `fileChanges`, and the `grantRoot` Codex asks to write under.
    #[test]
    fn a_file_change_card_names_every_path_it_writes() {
        use serde_json::json;
        let (tool, label, input) = super::approval_card(
            "item/fileChange/requestApproval",
            &json!({"itemId": "f1"}),
            Some(vec!["../outside.txt".into()]),
        );
        assert_eq!((tool, label.as_str()), ("Edit", "Edit ../outside.txt"));
        assert_eq!(input["paths"], json!(["../outside.txt"]));
        let (tool, label, input) = super::approval_card(
            "applyPatchApproval",
            &json!({"conversationId": "c1", "callId": "p1",
                "fileChanges": {"../outside.txt": {"add": {"content": "x"}}}}),
            None,
        );
        assert_eq!((tool, label.as_str()), ("Edit", "Edit ../outside.txt"));
        assert_eq!(input["paths"], json!(["../outside.txt"]));
        let (_, _, input) = super::approval_card(
            "item/fileChange/requestApproval",
            &json!({"itemId": "f1", "grantRoot": "/elsewhere"}),
            Some(vec!["src/a.rs".into()]),
        );
        assert_eq!(input["grantRoot"], "/elsewhere");
        // Control: a command keeps its own card.
        let (tool, label, input) = super::approval_card(
            "item/commandExecution/requestApproval",
            &json!({"command": "git fetch", "grantRoot": "/elsewhere"}),
            None,
        );
        assert_eq!(
            (tool, label.as_str(), input),
            ("Bash", "Bash: git fetch", json!({"command": "git fetch"}))
        );
    }

    #[test]
    fn file_change_deletes_are_destructive_and_updates_or_adds_are_edits() {
        use serde_json::json;
        let (tool, label, input) = super::approval_card(
            "applyPatchApproval",
            &json!({"fileChanges": {"stale.txt": {"delete": {}}}}),
            None,
        );
        assert_eq!(label, "Delete stale.txt");
        assert_eq!(
            sequence_core::approval::classify(tool, &input),
            sequence_core::approval::Class::Destructive
        );

        for changes in [
            json!({"src/a.rs": {"update": {"content": "x"}}}),
            json!({"src/b.rs": {"add": {"content": "x"}}}),
        ] {
            let (tool, _, input) =
                super::approval_card("applyPatchApproval", &json!({"fileChanges": changes}), None);
            assert_eq!(
                sequence_core::approval::classify(tool, &input),
                sequence_core::approval::Class::Edit
            );
        }
    }

    /// A v1 `execCommandApproval` names its command as an argv array: the card joins it (an argument with a space or a
    /// quote in it quoted), so the label and the rules see the command, not the method name.
    #[test]
    fn an_argv_command_card_shows_the_joined_command() {
        use serde_json::json;
        let (tool, label, input) = super::approval_card(
            "execCommandApproval",
            &json!({"conversationId": "c1", "callId": "x", "command": ["git", "commit", "-m", "say \"hi\" now", ""]}),
            None,
        );
        let joined = r#"git commit -m "say \"hi\" now" """#;
        assert_eq!((tool, label), ("Bash", format!("Bash: {joined}")));
        assert_eq!(input, json!({"command": joined}));
        // A chained command in one argument stays visible to the rules (not hidden as a safe `bash`).
        let (_, _, input) = super::approval_card(
            "execCommandApproval",
            &json!({"command": ["bash", "-lc", "ls && rm -rf build"]}),
            None,
        );
        assert_eq!(input["command"], r#"bash -lc "ls && rm -rf build""#);
        // Control: a v2 string command is unchanged.
        let (_, label, _) = super::approval_card(
            "item/commandExecution/requestApproval",
            &json!({"command": "git fetch"}),
            None,
        );
        assert_eq!(label, "Bash: git fetch");
    }

    /// Codex in `workspace-write` with `on-request` asks only about a patch it cannot apply inside its sandbox. In Auto, the
    /// card for a patch out of the run's folder waits on the person; one inside runs without a question.
    #[tokio::test]
    async fn in_auto_a_codex_patch_out_of_the_folder_asks_and_one_inside_runs() {
        use sequence_core::approval::{ApprovalHub, Mode};
        use serde_json::json;
        use std::time::Duration;
        let dir = std::env::temp_dir().join(format!("seq-codex-card-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("project").join("src")).unwrap();
        let (hub, mut asks) = ApprovalHub::new(Mode::Auto);
        hub.set_run_mode("r1", Mode::Auto);
        hub.set_run_root("r1", dir.join("project"));
        let card = |files: &[&str]| {
            super::approval_card(
                "item/fileChange/requestApproval",
                &json!({"itemId": "f1"}),
                Some(files.iter().map(|f| f.to_string()).collect()),
            )
        };
        let (tool, _, inside) = card(&["src/a.rs", "src/b.rs"]);
        assert_eq!(hub.request("r1", tool, inside).await, Decision::Allow);
        assert!(asks.try_recv().is_err(), "nobody was asked");
        let (tool, _, outside) = card(&["../outside.txt"]);
        let waited =
            tokio::time::timeout(Duration::from_millis(500), hub.request("r1", tool, outside))
                .await;
        assert!(waited.is_err(), "decided without a question: {waited:?}");
        let q = asks.try_recv().expect("the person was asked");
        assert_eq!(
            (q.tool.as_str(), &q.input["paths"]),
            ("Edit", &json!(["../outside.txt"]))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The body parses back into the schema type, so a drift in either direction is caught.
    #[cfg(feature = "codex-schema")]
    #[test]
    fn generated_types_round_trip_the_bodies() {
        use super::schema::{
            turn_start_params::TurnStartParams, turn_steer_params::TurnSteerParams,
        };
        let t = wire::turn_start("thr_1", "hi");
        let p: TurnStartParams = serde_json::from_value(t.clone()).unwrap();
        assert_eq!(p.thread_id, "thr_1");
        assert_eq!(serde_json::to_value(&p).unwrap(), t);
        let s = wire::turn_steer("thr_1", "turn_1", "go");
        let p: TurnSteerParams = serde_json::from_value(s).unwrap();
        assert_eq!(p.expected_turn_id, "turn_1");
    }
}
