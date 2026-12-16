//! Agent Client Protocol client on the official `agent-client-protocol` crate (3.4, v1 schema).
//! Runs the ACP agents Sequence knows how to start (`crate::acp_args`: Gemini CLI with `--experimental-acp`, OpenCode
//! with `acp`). Claude and Codex never come here: `crate::transport_for` sends them to their own drivers.
//! The connection runs in its own task; the session talks to it through a command channel.
use crate::codex::{gone, DEATH_POLL};
use crate::{
    login_flow, proc, AgentEvent, Decision, Error, LoginFlow, McpServerSpec, Result, Session,
    SessionSpec, WhereBlock,
};
use agent_client_protocol::schema::v1::{
    AuthMethod, AuthenticateRequest, CancelNotification, ContentBlock, CreateElicitationRequest,
    CreateElicitationResponse, EnvVariable, ForkSessionRequest, InitializeRequest,
    LoadSessionRequest, McpServer, McpServerStdio, NewSessionRequest, PermissionOptionKind,
    PromptRequest, RequestPermissionOutcome, RequestPermissionRequest, RequestPermissionResponse,
    SelectedPermissionOutcome, SessionConfigOption, SessionConfigOptionCategory,
    SessionConfigOptionValue, SessionConfigSelectOption, SessionConfigSelectOptions, SessionId,
    SessionNotification, SessionUpdate, SetSessionConfigOptionRequest, SetSessionModeRequest,
    TextContent, ToolCallStatus,
};
use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::{Agent, ByteStreams, Client, ConnectionTo};
use async_trait::async_trait;
use process_wrap::tokio::ChildWrapper;
use sequence_core::sync::Mutex;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot, Mutex as AMutex};
use tokio_util::compat::{TokioAsyncReadCompatExt, TokioAsyncWriteCompatExt};

/// How long an agent's stderr may take to close before its tail is read anyway: an agent that died closes it at once.
const TAIL_WAIT: std::time::Duration = std::time::Duration::from_millis(500);

/// How long steer waits for a cancelled prompt to settle before prompting again. Override with
/// `SEQ_ACP_CANCEL_DRAIN_MS` (milliseconds) so a regression can force the timeout path quickly.
fn cancel_drain_wait() -> std::time::Duration {
    std::env::var("SEQ_ACP_CANCEL_DRAIN_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .map(std::time::Duration::from_millis)
        .unwrap_or(std::time::Duration::from_secs(10))
}

/// Answers a permission or elicitation ask: `Some((decision, message))` is a normal reply (with optional deny
/// reason in `_meta`, #1243); `None` cancels it when the turn is cancelled or steered (ACP `Cancelled`).
type Answer = Box<dyn FnOnce(Option<(Decision, Option<&str>)>) + Send>;

async fn cancel_pending(
    answers: &Arc<Mutex<HashMap<String, Answer>>>,
    tx: &mpsc::Sender<AgentEvent>,
) {
    let pending: Vec<(String, Answer)> = answers.lock().unwrap().drain().collect();
    for (id, answer) in pending {
        answer(None);
        let _ = tx
            .send(AgentEvent::ApprovalResolved {
                id,
                decision: Decision::Deny,
            })
            .await;
    }
}

/// One field of an agent's form elicitation: its key, how it answers, and its choices as (label, value).
struct Asked {
    key: String,
    question: String,
    kind: &'static str,
    choices: Vec<(String, serde_json::Value)>,
}

/// A form elicitation's fields, or `None` for anything a card cannot ask (a URL, a type it does not know).
fn elicited(params: &serde_json::Value) -> Option<Vec<Asked>> {
    use serde_json::{json, Value};
    if params["mode"] != "form" {
        return None;
    }
    let props = params["requestedSchema"]["properties"].as_object()?;
    let labelled = |list: &Value, key: &str| -> Vec<(String, Value)> {
        list.as_array()
            .into_iter()
            .flatten()
            .map(|o| {
                let value = o.get(key).cloned().unwrap_or_else(|| o.clone());
                let label = o["title"]
                    .as_str()
                    .map(String::from)
                    .or_else(|| value.as_str().map(String::from))
                    .unwrap_or_default();
                (label, value)
            })
            .collect()
    };
    props
        .iter()
        .map(|(key, s)| {
            let question = s["title"]
                .as_str()
                .or(s["description"].as_str())
                .unwrap_or(key)
                .to_string();
            let (kind, choices) = match s["type"].as_str()? {
                "boolean" => (
                    "toggle",
                    vec![("Yes".into(), json!(true)), ("No".into(), json!(false))],
                ),
                "integer" | "number" => (
                    if s["type"] == "integer" {
                        "integer"
                    } else {
                        "number"
                    },
                    vec![],
                ),
                "array" => (
                    "picks",
                    if s["items"]["anyOf"].is_array() {
                        labelled(&s["items"]["anyOf"], "const")
                    } else {
                        labelled(&s["items"]["enum"], "")
                    },
                ),
                "string" if s["oneOf"].is_array() => ("pick", labelled(&s["oneOf"], "const")),
                "string" if s["enum"].is_array() => ("pick", labelled(&s["enum"], "")),
                "string" => ("text", vec![]),
                _ => return None,
            };
            Some(Asked {
                key: key.clone(),
                question,
                kind,
                choices,
            })
        })
        .collect::<Option<Vec<_>>>()
        .filter(|f| !f.is_empty())
        .map(|mut fields| {
            // The schema's properties arrive without their order; its `required` list keeps the agent's.
            let required: Vec<&str> = params["requestedSchema"]["required"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            fields.sort_by_key(|f| {
                required
                    .iter()
                    .position(|r| *r == f.key)
                    .unwrap_or(usize::MAX)
            });
            fields
        })
}

/// The fields as the card's questions (the `elicitation` vendor ask).
fn elicited_questions(fields: &[Asked], message: &str) -> serde_json::Value {
    let questions: Vec<serde_json::Value> = fields
        .iter()
        .map(|f| {
            let mut q = serde_json::json!({"id": f.key, "question": f.question});
            if !f.choices.is_empty() {
                q["options"] = f
                    .choices
                    .iter()
                    .map(|c| serde_json::json!({"label": c.0}))
                    .collect();
                q["multiSelect"] = (f.kind == "picks").into();
            }
            q
        })
        .collect();
    serde_json::json!({"message": message, "questions": questions})
}

/// The card's answers (by question text) as the form's content, or `None` when one is missing or does not fit.
fn elicited_content(fields: &[Asked], message: Option<&str>) -> Option<serde_json::Value> {
    use serde_json::Value;
    let v: Value = crate::json_from_str(message?).ok()?;
    let mut out = serde_json::Map::new();
    for f in fields {
        let said = v["answers"][f.question.as_str()].as_str()?;
        let of = |label: &str| f.choices.iter().find(|c| c.0 == label).map(|c| c.1.clone());
        let value = match f.kind {
            "pick" | "toggle" => of(said)?,
            "picks" => Value::Array(
                f.choices
                    .iter()
                    .filter(|c| said.split(", ").any(|s| s == c.0))
                    .map(|c| c.1.clone())
                    .collect(),
            ),
            "integer" => said.trim().parse::<i64>().ok()?.into(),
            "number" => said.trim().parse::<f64>().ok()?.into(),
            _ => said.into(),
        };
        out.insert(f.key.clone(), value);
    }
    Some(Value::Object(out))
}

/// An ACP agent takes a model or effort choice as a config option, not a flag: providers.json marks the
/// ask `seq-acp:<kind>=<value>` so failover reads it back like any flag, but it is applied over the
/// wire as `session/set_config_option` and never reaches the child's argv.
const ACP_MARK: &str = "seq-acp:";

/// Grok Build starts its ACP agent as `grok agent stdio`, and the run's flags (its model, the account's, the person's own
/// launch arguments) are options of `grok agent`: `stdio` takes none, and `grok agent stdio -m grok-4` exits 2
/// ("unexpected argument '-m' found") before it starts. `stdio` goes after them.
fn flags_before_stdio(spec: &mut SessionSpec) {
    let launch = spec.args.iter().take(2).map(String::as_str);
    if spec.account.provider != "grok" || !launch.eq(["agent", "stdio"]) {
        return;
    }
    spec.args.remove(1);
    // A friend's run starts without the person's launch arguments (`proc::spawn_with`).
    if !spec.asks {
        spec.args.append(&mut spec.launch_args);
    }
    spec.args.push("stdio".into());
}

/// The (kind, value) asks in the spec args: `model` and `effort` for now.
fn wanted_options(args: &[String]) -> Vec<(String, String)> {
    args.iter()
        .filter_map(|a| a.strip_prefix(ACP_MARK)?.split_once('='))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

/// The select the agent advertised for a `kind` ("model" or "effort"): its declared category, or an
/// uncategorized select whose id or name reads like one (agents predating the category field).
fn config_for<'o>(
    options: &'o [SessionConfigOption],
    kind: &str,
) -> Option<&'o SessionConfigOption> {
    use SessionConfigOptionCategory as C;
    options.iter().find(|o| {
        if !matches!(
            o.kind,
            agent_client_protocol::schema::v1::SessionConfigKind::Select(_)
        ) {
            return false;
        }
        match (&o.category, kind) {
            (Some(C::Model), "model") | (Some(C::ThoughtLevel), "effort") => true,
            (Some(_), _) => false,
            (None, _) => {
                let w = format!("{}{}", o.id, o.name).to_lowercase();
                match kind {
                    "model" => w.contains("model"),
                    "effort" => {
                        w.contains("thought") || w.contains("effort") || w.contains("reason")
                    }
                    _ => false,
                }
            }
        }
    })
}

/// A select's entries flattened over groups: every {value, name, description} the agent offers.
fn select_options(o: &SessionConfigOption) -> Vec<&SessionConfigSelectOption> {
    let agent_client_protocol::schema::v1::SessionConfigKind::Select(s) = &o.kind else {
        return vec![];
    };
    match &s.options {
        SessionConfigSelectOptions::Ungrouped(v) => v.iter().collect(),
        SessionConfigSelectOptions::Grouped(gs) => {
            gs.iter().flat_map(|g| g.options.iter()).collect()
        }
        _ => vec![],
    }
}

/// The asks as the agent's selects can take them. A model id its model select does not list but that ends in
/// `-<level>`, where the rest is a listed model and the level a listed thinking level, is that model plus that level:
/// Antigravity names `gemini-3.8-flash-low` (`agy models`) while its selects hold `gemini-3.8-flash` and `low`. An
/// explicit effort ask keeps its own level. Anything else passes through unchanged.
fn resolve_asks(
    options: &[SessionConfigOption],
    wanted: &[(String, String)],
) -> Vec<(String, String)> {
    let lists = |kind: &str, v: &str| {
        config_for(options, kind).is_some_and(|o| {
            select_options(o)
                .into_iter()
                .any(|s| s.value.to_string() == v || s.name.eq_ignore_ascii_case(v))
        })
    };
    let effort_asked = wanted.iter().any(|(k, _)| k == "effort");
    let mut out = Vec::with_capacity(wanted.len() + 1);
    for (kind, value) in wanted {
        if kind == "model" && !lists("model", value) {
            let split = value
                .rsplit_once('-')
                .filter(|(base, level)| lists("model", base) && lists("effort", level));
            if let Some((base, level)) = split {
                out.push(("model".to_string(), base.to_string()));
                if !effort_asked {
                    out.push(("effort".to_string(), level.to_string()));
                }
                continue;
            }
        }
        out.push((kind.clone(), value.clone()));
    }
    out
}

/// The current SDK drops the older session model list. Keep just that extension alongside its typed answer.
async fn open_session<R: agent_client_protocol::JsonRpcRequest>(
    conn: &ConnectionTo<Agent>,
    request: R,
) -> std::result::Result<(R::Response, serde_json::Value), agent_client_protocol::Error> {
    use agent_client_protocol::JsonRpcResponse;
    let mut answer = conn
        .send_request(request.to_untyped_message()?)
        .block_task()
        .await?;
    let models = answer
        .get_mut("models")
        .map(serde_json::Value::take)
        .unwrap_or_default();
    Ok((R::Response::from_value(request.method(), answer)?, models))
}

async fn legacy_model(
    conn: &ConnectionTo<Agent>,
    session: &SessionId,
    models: &serde_json::Value,
    wanted: &[(String, String)],
) -> Result<String> {
    let current = models["currentModelId"].as_str();
    let requested = wanted
        .iter()
        .find(|(k, _)| k == "model")
        .map(|(_, v)| v.as_str());
    let Some(id) = requested.or(current) else {
        return Ok(String::new());
    };
    let Some(model) = crate::models::parse_acp_models(models)
        .into_iter()
        .find(|m| m.id == id)
    else {
        if requested.is_some() {
            return Err(Error::Protocol(
                "The agent no longer offers the selected model.".into(),
            ));
        }
        return Ok(String::new());
    };
    if current != Some(id) {
        let req = agent_client_protocol::UntypedMessage::new(
            "session/set_model",
            serde_json::json!({"sessionId": session, "modelId": id}),
        )
        .map_err(|e| Error::Protocol(e.to_string()))?;
        conn.send_request(req)
            .block_task()
            .await
            .map_err(|_| Error::Protocol("The agent refused the selected model.".into()))?;
    }
    Ok(model.name)
}

/// A listed model must be confirmed before sending. Effort is optional on agents with limited levels.
async fn apply_options(
    conn: &ConnectionTo<Agent>,
    session: &SessionId,
    options: &[SessionConfigOption],
    models: &serde_json::Value,
    wanted: &[(String, String)],
) -> Result<String> {
    let mut model =
        if models["availableModels"].is_array() && config_for(options, "model").is_none() {
            legacy_model(conn, session, models, wanted).await?
        } else {
            String::new()
        };
    for (kind, value) in &resolve_asks(options, wanted) {
        let Some(o) = config_for(options, kind) else {
            continue;
        };
        let hit = select_options(o)
            .into_iter()
            .find(|s| s.value.to_string() == *value || s.name.eq_ignore_ascii_case(value));
        let Some(hit) = hit else {
            if kind == "model" {
                return Err(Error::Protocol(
                    "The agent no longer offers the selected model.".into(),
                ));
            }
            continue;
        };
        let req = SetSessionConfigOptionRequest::new(
            session.clone(),
            o.id.clone(),
            SessionConfigOptionValue::value_id(hit.value.clone()),
        );
        let answer = conn.send_request(req).block_task().await;
        if kind == "model" {
            answer.map_err(|_| Error::Protocol("The agent refused the selected model.".into()))?;
            model = hit.name.clone();
        }
    }
    if model.is_empty() {
        model = config_for(options, "model")
            .and_then(|o| {
                let agent_client_protocol::schema::v1::SessionConfigKind::Select(s) = &o.kind
                else {
                    return None;
                };
                select_options(o)
                    .into_iter()
                    .find(|x| x.value == s.current_value)
                    .map(|x| x.name.clone())
            })
            .unwrap_or_default();
    }
    Ok(model)
}

/// A prompt in flight: it settles into `rx` when the agent answers, and its end is not announced when `quiet` was set (a
/// steer replaced it: the cancelled turn's end must not read as the end of the turn the guidance started).
struct Inflight {
    rx: oneshot::Receiver<()>,
    quiet: Arc<AtomicBool>,
}

fn spawn_prompt(
    conn: ConnectionTo<Agent>,
    tx: mpsc::Sender<AgentEvent>,
    session: SessionId,
    text: String,
    ended: Arc<AtomicBool>,
    tail: proc::StderrTail,
) -> Inflight {
    let quiet = Arc::new(AtomicBool::new(false));
    let (done_tx, rx) = oneshot::channel();
    let q = quiet.clone();
    tokio::spawn(async move {
        let req = PromptRequest::new(session, vec![ContentBlock::Text(TextContent::new(text))]);
        let evs = match conn.send_request(req).block_task().await {
            Ok(r) => vec![AgentEvent::Done {
                summary: format!("{:?}", r.stop_reason).to_lowercase(),
            }],
            // The agent's output closed before it answered: the process ended mid-turn, a crash like any other provider's.
            // The connection task does not report it while the session is open (its loop waits on commands).
            Err(e) if agent_client_protocol::is_incoming_transport_closed(&e) => {
                vec![crate::exited()]
            }
            // The connection task found the agent dead and dropped the connection: the Exit is its to send.
            Err(_) if ended.load(Ordering::SeqCst) => vec![],
            // The agent answered the prompt with an error: the turn is over (the error, then Done), so the driver ends it
            // as failed at once.
            Err(e) => vec![
                AgentEvent::Error {
                    message: e.to_string(),
                },
                AgentEvent::Done {
                    summary: String::new(),
                },
            ],
        };
        if !q.load(Ordering::SeqCst) {
            for mut ev in evs {
                // One Exit for one death, with the settled stderr tail: the connection task sends none after this one.
                if let AgentEvent::Exit { stderr_tail, .. } = &mut ev {
                    if ended.swap(true, Ordering::SeqCst) {
                        continue;
                    }
                    *stderr_tail = tail.settled(TAIL_WAIT).await;
                }
                if tx.send(ev).await.is_err() {
                    break;
                }
            }
        }
        let _ = done_tx.send(());
    });
    Inflight { rx, quiet }
}

enum Cmd {
    Prompt(String),
    /// Cancel the running turn, wait for it to settle, then prompt (ACP v1 has no steer).
    Steer(String),
    Cancel,
    Fork(oneshot::Sender<Result<String>>),
}

/// One sign-in method the agent listed in its `initialize` response (`authMethods`), with the CLI
/// flow the UI runs in a PTY pane. Carries no secret.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AuthMethodInfo {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub flow: LoginFlow,
    /// The agent handles this sign-in itself (it opens the browser): the UI calls [`authenticate`], it does not run `flow`.
    #[serde(default)]
    pub via_acp: bool,
}

pub struct AcpSession {
    child: Arc<AMutex<Box<dyn ChildWrapper>>>,
    cmd: mpsc::UnboundedSender<Cmd>,
    rx: mpsc::Receiver<AgentEvent>,
    tx: mpsc::Sender<AgentEvent>,
    sid: Arc<Mutex<Option<String>>>,
    answers: Arc<Mutex<HashMap<String, Answer>>>,
    auth: Vec<AuthMethodInfo>,
    where_once: Option<WhereOnce>,
    /// The environment notice ([`SessionSpec::instructions`]) and whether this session has sent it: ACP has no system
    /// field, so it rides in front of the first prompt. A resumed session already holds it; a fork is a new session.
    notice: Option<(String, bool)>,
}

/// The workspace contract's where-you-are block as one ACP session gets it (W6): the rules and the
/// card on the first prompt, a changed card alone after, and the whole block again when `session/fork`
/// made this a new session.
struct WhereOnce {
    block: WhereBlock,
    sent: sequence_core::whereami::SessionBlock,
}

impl WhereOnce {
    /// `text` with the part of the block this session still needs in front of it.
    fn wrap(&mut self, text: &str) -> String {
        let Some(full) = (self.block)() else {
            return text.to_string();
        };
        match self.sent.send(&full) {
            Some(part) => format!("{part}\n\n{text}"),
            None => text.to_string(),
        }
    }
}

fn text_of(b: &ContentBlock) -> Option<String> {
    match b {
        ContentBlock::Text(t) => (!t.text.trim().is_empty()).then(|| t.text.clone()),
        _ => None,
    }
}

/// A call to the harness `artifact` or `show` tool: known by the tool's name or title ("artifact (seq MCP Server)",
/// "seq_show"), or by the shape of its input (an agent that titles a call with its arguments). Returns what the chat
/// shows for it: "Published artifact <title>", "Showed <widget kind>".
pub fn harness_call(
    title: &str,
    name: Option<&str>,
    raw_input: Option<&serde_json::Value>,
) -> Option<(String, String)> {
    harness_step(title, name, raw_input).map(|(_, label, target)| (label, target))
}

/// The `action` values of the harness `computer` tool (`seq_mcp::computer`), and the argument keys only it takes.
const COMPUTER_ACTIONS: &[&str] = &[
    "windows",
    "screenshot",
    "zoom",
    "click",
    "double_click",
    "triple_click",
    "right_click",
    "middle_click",
    "drag",
    "move",
    "scroll",
    "type",
    "key",
    "hold_key",
    "wait",
    "cursor_position",
    "focus_window",
    "elements",
];
const COMPUTER_KEYS: &[&str] = &[
    "coordinate",
    "start_coordinate",
    "region",
    "element",
    "scroll_direction",
    "window_id",
    "target",
];

/// `harness_call` with the step kind: the `computer` tool draws with its own icon ("Clicked in Notepad"), the others as
/// tools. Gemini and OpenCode name it by title ("computer (seq MCP Server)", "seq_computer") or send only its arguments.
pub fn harness_step(
    title: &str,
    name: Option<&str>,
    raw_input: Option<&serde_json::Value>,
) -> Option<(sequence_core::StepKind, String, String)> {
    use sequence_core::artifacts::{PUBLISH_KINDS, SHOW_KINDS};
    let text = format!("{} {}", name.unwrap_or_default(), title).to_lowercase();
    let words: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let input = raw_input
        .filter(|v| v.is_object())
        .cloned()
        .or_else(|| {
            crate::json_from_str::<serde_json::Value>(title)
                .ok()
                .filter(|v| v.is_object())
        })
        .unwrap_or_default();
    let kind = input["kind"].as_str().unwrap_or_default();
    let seq = words.contains(&"seq");
    let computer_args = input["action"]
        .as_str()
        .is_some_and(|a| COMPUTER_ACTIONS.contains(&a))
        && COMPUTER_KEYS
            .iter()
            .any(|k| input.get(*k).is_some_and(|v| !v.is_null()));
    let tool = if (seq && words.contains(&"computer")) || computer_args {
        "computer"
    } else if (seq && words.contains(&"artifact"))
        || (input["content"].is_string() && (PUBLISH_KINDS.contains(&kind) || kind == "md"))
    {
        "artifact"
    } else if (seq && words.contains(&"show"))
        || (input["data"].is_object() && SHOW_KINDS.contains(&kind))
    {
        "show"
    } else {
        return None;
    };
    let (label, target) = sequence_core::event::mcp_call_phrase("seq", tool, &input);
    Some((
        sequence_core::event::mcp_call_kind("seq", tool),
        label,
        target,
    ))
}

/// The wire name of one of Sequence's own MCP tools, whether the agent prefixes it (`mcp_seq_thread_read`,
/// `seq_thread_read`) or names it directly.
fn sequence_tool_name(title: &str, name: Option<&str>) -> Option<String> {
    const TOOLS: &[&str] = &[
        "memory",
        "memory_query",
        "memory_read",
        "memory_write",
        "inbox",
        "teammate_memory",
        "workspace",
        "whereami",
        "thread",
        "thread_read",
        "thread_post",
        "thread_child",
        "agent_spawn",
        "agent_wait",
        "approval_ask",
        "tickets_create",
        "settings_read",
        "settings_change",
        "goal_set",
        "thread_message",
        "thread_archive",
        "handoff",
        "artifact",
        "show",
        "computer",
        "browser_open",
        "browser_navigate",
        "browser_click",
        "browser_write",
        "browser_act",
        "browser_screenshot",
        "browser_evaluate",
        "browser_read",
        "request_tools",
        "chats",
        "bot_create",
        "query_user_brain",
        "corpus",
        "worktree",
        "delegate",
        "await",
        "approve",
        "team",
    ];
    let titled = title.strip_prefix("Run ").unwrap_or(title);
    for raw in [name.unwrap_or_default(), titled] {
        let stripped = raw
            .strip_prefix("mcp_seq_")
            .or_else(|| raw.strip_prefix("mcp__seq__"))
            .or_else(|| raw.strip_prefix("seq_"))
            .unwrap_or(raw);
        if TOOLS.contains(&stripped) {
            return Some(stripped.to_string());
        }
    }
    None
}

/// The tool an ACP permission ask is judged and labeled as. The ask names a Sequence call only when the session
/// bound the tool call to the `seq` server (`bound`, the `name` the call reported, kept by [`Mapper::tools`]): a
/// title is free text and a kind is only a hint, so neither alone can prove it — a title spelled like a name a read
/// only run trusts used to take the trusted name and let a write through. Otherwise a typed kind is the name, and
/// under ACP's `other` kind — a display hint, never a tool's name — the title stays the name, while a bare ask, or
/// a title spelled like a name a read only run trusts (the harness's, the connector ask), is only an action.
/// `read_only` is the run's own restriction (`SessionSpec::codes_elsewhere`): the name a call reported is metadata,
/// not proof, so the allow-list judges it first — a bound call the run may make keeps its seq name unless the kind
/// claims a write (`other` or no kind claims nothing); a bound call it may not make keeps its seq name and the
/// refusal it carries, whatever the kind claims — and an unbound, untyped ask is
/// [`sequence_core::approval::UNCLASSIFIED_ASK`]. `input` is the ask's payload (`seq_call_read` reads the `action`
/// of a mixed tool).
fn permission_tool(
    label: &str,
    kind: &str,
    bound: Option<&sequence_core::StepTool>,
    read_only: bool,
    input: &serde_json::Value,
) -> String {
    if let Some(t) = bound.filter(|t| t.server == "seq") {
        if read_only {
            // The name a call reported is metadata, not proof: the allow-list judges it first
            // (`seq_call_read`). A call it does not serve keeps its name — refused outright, never
            // reclassified by the ask's kind. One it serves keeps the name too, unless the kind
            // claims a write — judged as the write it claims.
            let named = format!("mcp__seq__{}", t.tool);
            if !sequence_core::approval::seq_call_read(&named, input) {
                return named;
            }
            // A call the allow-list serves keeps the name it reported: a read kind confirms it, and
            // `other` or no kind claims nothing against it (`other` is a display hint, never a tool's
            // name — a Pilot DM's delegate ask comes this way). Only a kind that claims a write is
            // judged as the write it claims.
            if sequence_core::approval::is_read_ask(kind) || matches!(kind, "other" | "") {
                return named;
            }
            return kind.into();
        }
        return format!("mcp__seq__{}", t.tool);
    }
    let untyped = matches!(kind, "other" | "");
    if !untyped {
        return kind.into();
    }
    // On a read only run a title proves nothing either: an unbound, untyped ask is unclassifiable.
    if read_only {
        return sequence_core::approval::UNCLASSIFIED_ASK.into();
    }
    let free = label.trim();
    let named = free.strip_prefix("Run ").unwrap_or(free);
    if free.is_empty()
        || label == "tool call"
        || named == sequence_core::connectors::APPROVAL_TOOL
        || ["mcp__seq__", "mcp_seq_", "seq_"]
            .iter()
            .any(|p| named.starts_with(p))
    {
        sequence_core::approval::UNCLASSIFIED_ASK.into()
    } else {
        label.into()
    }
}

/// One ACP call as the step the chat keeps: Nova's own MCP tools read in clean English; every other tool keeps the
/// agent's title. The internal call id belongs in the step's `id`, never in the visible target.
fn tool_phrase(
    title: &str,
    name: Option<&str>,
    raw_input: Option<&serde_json::Value>,
) -> (sequence_core::StepKind, String, String) {
    if let Some(p) = harness_step(title, name, raw_input) {
        return p;
    }
    if let Some(tool) = sequence_tool_name(title, name) {
        let input = raw_input.cloned().unwrap_or_default();
        let (label, target) = sequence_core::event::mcp_call_phrase("seq", &tool, &input);
        return (
            sequence_core::event::mcp_call_kind("seq", &tool),
            label,
            target,
        );
    }
    if let Some(p) = web_search_phrase(title, name, raw_input) {
        return p;
    }
    let label = if title.trim().is_empty() {
        name.unwrap_or(title).trim().to_string()
    } else {
        title.to_string()
    };
    let label = if label.trim().is_empty() {
        "Used a tool".to_string()
    } else {
        label
    };
    (sequence_core::StepKind::Tool, label, String::new())
}

/// A call of the Web search connector in the words Claude's step uses, whether the agent names it
/// `mcp__seqc_web_search__<tool>`, `mcp_seqc_web_search_<tool>` or `seqc_web_search_<tool>`.
fn web_search_phrase(
    title: &str,
    name: Option<&str>,
    raw_input: Option<&serde_json::Value>,
) -> Option<(sequence_core::StepKind, String, String)> {
    use sequence_core::connectors::{SERVER_PREFIX, WEB_SEARCH};
    let server = format!("{SERVER_PREFIX}{}", WEB_SEARCH.replace('-', "_"));
    let input = raw_input.cloned().unwrap_or_default();
    let titled = title.strip_prefix("Run ").unwrap_or(title);
    [name.unwrap_or_default(), titled]
        .into_iter()
        .find_map(|raw| {
            let raw = raw
                .strip_prefix("mcp__")
                .or_else(|| raw.strip_prefix("mcp_"))
                .unwrap_or(raw);
            let tool = raw.strip_prefix(server.as_str())?;
            let tool = tool.strip_prefix("__").or_else(|| tool.strip_prefix('_'))?;
            let (label, target) =
                sequence_core::connectors::web_search_phrase(&server, tool, &input)?;
            Some((sequence_core::StepKind::Tool, label, target))
        })
}

/// The server and tool an ACP call's programmatic `name` names (never its title, which is words for a person), on one of
/// `servers`: `mcp__<server>__<tool>` ([`sequence_core::StepTool::of_wire`]), `mcp_<server>_<tool>` or
/// `<server>_<tool>`. `None` when no given server owns it, or when two readings could (servers `a` and `a_b` both own
/// `a_b_x`).
fn call_tool(servers: &[String], name: Option<&str>) -> Option<sequence_core::StepTool> {
    let name = name?;
    if let Some(t) = sequence_core::StepTool::of_wire(name) {
        return servers.contains(&t.server).then_some(t);
    }
    let bare = [Some(name), name.strip_prefix("mcp_")];
    let mut owners = bare.into_iter().flatten().flat_map(|raw| {
        servers.iter().filter_map(move |s| {
            let tool = raw.strip_prefix(s.as_str())?.strip_prefix('_')?;
            sequence_core::StepTool::new(s, tool)
        })
    });
    let one = owners.next()?;
    owners.next().is_none().then_some(one)
}

/// ACP updates to Sequence events, remembering each tool call so its later updates (which often carry no title or
/// input) resolve the same row: the row is keyed by the tool call id.
#[derive(Default)]
pub struct Mapper {
    calls: HashMap<String, (sequence_core::StepKind, String, String)>,
    titles: HashMap<String, String>,
    inputs: HashMap<String, serde_json::Value>,
    /// A call's file changes (its `diff` content) until it ends: a later update with a status alone settles them.
    diffs: HashMap<String, Vec<FileEdit>>,
    /// A call's output so far (the text of its `content`) until it ends.
    outputs: HashMap<String, ToolOutput>,
    /// The calls that are commands: of kind `execute`, or showing a terminal.
    commands: std::collections::HashSet<String>,
    /// The session's modes by id, with the name its answer listed them by.
    modes: HashMap<String, String>,
    /// The MCP servers the session was given.
    servers: Vec<String>,
    /// The server and tool each call under way named at its start ([`call_tool`]), for the session in `session`.
    tools: HashMap<String, sequence_core::StepTool>,
    /// The session the calls in `tools` belong to: call ids are a session's own.
    session: String,
}

// ACP status-only updates refer to the previous content. Keep its bounded display and proof,
// so repeating a status neither retains the entire command log nor hashes and redacts it again.
struct ToolOutput {
    hash: String,
    bytes: u64,
    preview: String,
    error: String,
}

impl ToolOutput {
    fn new(text: &str) -> Self {
        Self {
            hash: sequence_core::proof::sha256_hex(text.as_bytes()),
            bytes: text.len() as u64,
            preview: sequence_core::proof::keep_output(text),
            error: sequence_core::event::first_error_line(text),
        }
    }
}

/// One file a call changed, as its edit step says it.
struct FileEdit {
    path: String,
    label: &'static str,
    patch: Option<String>,
    added: u32,
    removed: u32,
}

impl FileEdit {
    /// An ACP `diff`: a new file (`oldText` null) is written whole, as Claude's `Write`; any other is an `Edit`.
    fn of(d: &agent_client_protocol::schema::v1::Diff) -> Self {
        let (tool, input, label) = match &d.old_text {
            None => ("Write", serde_json::json!({"content": d.new_text}), "Wrote"),
            Some(old) => (
                "Edit",
                serde_json::json!({"old_string": old, "new_string": d.new_text}),
                "Edited",
            ),
        };
        let (patch, added, removed) = sequence_core::event::edit_patch(tool, &input)
            .map(|(p, a, r)| ((!p.is_empty()).then_some(p), a, r))
            .unwrap_or((None, 0, 0));
        Self {
            path: d.path.to_string_lossy().into_owned(),
            label,
            patch,
            added,
            removed,
        }
    }
}

impl Mapper {
    /// A mapper for a session given MCP servers `servers`: a call that names one says it went through it.
    pub fn with_servers(servers: impl IntoIterator<Item = String>) -> Self {
        Self {
            servers: servers.into_iter().filter(|s| !s.is_empty()).collect(),
            ..Self::default()
        }
    }

    /// The session's answer listed its modes: they name the later updates, and its current one is the first `mode`.
    pub fn start_mode(
        &mut self,
        state: &agent_client_protocol::schema::v1::SessionModeState,
    ) -> AgentEvent {
        self.modes = state
            .available_modes
            .iter()
            .map(|m| (m.id.to_string(), m.name.clone()))
            .collect();
        self.mode(state.current_mode_id.to_string())
    }

    /// The `mode` event for `id`, named when the session listed it.
    fn mode(&self, id: String) -> AgentEvent {
        AgentEvent::Mode {
            name: self.modes.get(&id).cloned(),
            mode: id,
        }
    }

    /// What an earlier tool-call notification established for `id`: ACP permission requests often repeat only the
    /// title and kind, so the ask is judged on the call's real input rather than `null`, and takes a harness tool's
    /// name only from the server the call named at its start.
    fn recall(
        &self,
        session: &str,
        id: &str,
    ) -> (
        Option<String>,
        Option<serde_json::Value>,
        Option<sequence_core::StepTool>,
    ) {
        if session != self.session {
            return (None, None, None);
        }
        (
            self.titles.get(id).filter(|t| !t.is_empty()).cloned(),
            self.inputs.get(id).cloned(),
            self.tools.get(id).cloned(),
        )
    }

    /// Every event one update of session `session` makes: the agent's plan, its slash commands, its mode and model, and
    /// each tool call as its step, a call's file changes as edit steps and its output kept on its step.
    pub fn events(&mut self, session: &str, u: &SessionUpdate) -> Vec<AgentEvent> {
        match u {
            SessionUpdate::Plan(p) => vec![AgentEvent::Plan {
                items: plan_items(p),
            }],
            SessionUpdate::AvailableCommandsUpdate(c) => vec![AgentEvent::Commands {
                commands: c.available_commands.iter().map(agent_command).collect(),
            }],
            SessionUpdate::CurrentModeUpdate(m) => vec![self.mode(m.current_mode_id.to_string())],
            SessionUpdate::ConfigOptionUpdate(c) => config_events(session, &c.config_options),
            SessionUpdate::ToolCall(_) | SessionUpdate::ToolCallUpdate(_) => {
                if self.session != session {
                    self.session = session.to_string();
                    self.calls.clear();
                    self.titles.clear();
                    self.inputs.clear();
                    self.commands.clear();
                    self.diffs.clear();
                    self.outputs.clear();
                    self.tools.clear();
                }
                self.tool_events(u)
            }
            _ => self.map(u).into_iter().collect(),
        }
    }

    fn forget_call(&mut self, id: &str) {
        self.calls.remove(id);
        self.titles.remove(id);
        self.inputs.remove(id);
        self.commands.remove(id);
        self.diffs.remove(id);
        self.outputs.remove(id);
        self.tools.remove(id);
    }

    fn tool_events(&mut self, u: &SessionUpdate) -> Vec<AgentEvent> {
        use agent_client_protocol::schema::v1::{ToolCallContent, ToolKind};
        let (id, kind, content, status) = match u {
            SessionUpdate::ToolCall(t) => (
                t.tool_call_id.to_string(),
                Some(t.kind),
                Some(&t.content),
                Some(t.status),
            ),
            SessionUpdate::ToolCallUpdate(x) => (
                x.tool_call_id.to_string(),
                x.fields.kind,
                x.fields.content.as_ref(),
                x.fields.status,
            ),
            _ => return vec![],
        };
        if matches!(u, SessionUpdate::ToolCall(_)) {
            self.forget_call(&id);
        }
        if kind == Some(ToolKind::Execute) {
            self.commands.insert(id.clone());
        }
        // An update's content replaces the call's whole content.
        if let Some(content) = content {
            let (mut edits, mut text) = (vec![], String::new());
            for c in content {
                match c {
                    ToolCallContent::Diff(d) => edits.push(FileEdit::of(d)),
                    ToolCallContent::Terminal(_) => {
                        self.commands.insert(id.clone());
                    }
                    ToolCallContent::Content(c) => {
                        if let ContentBlock::Text(t) = &c.content {
                            text.push_str(&t.text);
                        }
                    }
                    _ => {}
                }
            }
            if edits.is_empty() {
                self.diffs.remove(&id);
            } else {
                self.diffs.insert(id.clone(), edits);
            }
            if text.is_empty() {
                self.outputs.remove(&id);
            } else {
                self.outputs.insert(id.clone(), ToolOutput::new(&text));
            }
        }
        let ev = self.map(u);
        let status = status.map(step_status);
        let ended = matches!(
            status,
            Some(sequence_core::StepStatus::Done | sequence_core::StepStatus::Failed)
        );
        let out = if let Some(edits) = self.diffs.get(&id) {
            if ev.is_none() && content.is_none() {
                return vec![];
            }
            let status = status.unwrap_or(sequence_core::StepStatus::Running);
            edits
                .iter()
                .enumerate()
                .map(|(i, e)| {
                    let mut step = tool_step(e.label.into(), e.path.clone(), status);
                    if let AgentEvent::Step {
                        kind,
                        id: sid,
                        added,
                        removed,
                        patch,
                        tool,
                        ..
                    } = &mut step
                    {
                        *kind = sequence_core::StepKind::Edit;
                        *tool = (i == 0).then(|| self.tools.get(&id).cloned()).flatten();
                        *sid = Some(match i {
                            0 => id.clone(),
                            _ => format!("{id}:{}", e.path),
                        });
                        (*added, *removed, *patch) =
                            (Some(e.added), Some(e.removed), e.patch.clone());
                    }
                    step
                })
                .collect()
        } else {
            let Some(mut ev) = ev else { return vec![] };
            if let AgentEvent::Step {
                kind,
                status,
                detail,
                output,
                output_hash,
                output_bytes,
                ..
            } = &mut ev
            {
                if *kind == sequence_core::StepKind::Tool && self.commands.contains(&id) {
                    *kind = sequence_core::StepKind::Term;
                }
                if let Some(saved) = self.outputs.get(&id) {
                    *output_hash = Some(saved.hash.clone());
                    *output = Some(saved.preview.clone());
                    *output_bytes = Some(saved.bytes);
                    if *status == sequence_core::StepStatus::Failed {
                        *detail = Some(saved.error.clone());
                    }
                }
            }
            vec![ev]
        };
        if ended {
            self.forget_call(&id);
        }
        out
    }

    pub fn map(&mut self, u: &SessionUpdate) -> Option<AgentEvent> {
        let (id, phrase, status) = match u {
            SessionUpdate::ToolCall(t) => {
                let id = t.tool_call_id.to_string();
                let phrase = tool_phrase(&t.title, t.name.as_deref(), t.raw_input.as_ref());
                match call_tool(&self.servers, t.name.as_deref()) {
                    Some(tool) => self.tools.insert(id.clone(), tool),
                    None => self.tools.remove(&id),
                };
                self.titles.insert(
                    id.clone(),
                    if t.title.is_empty() {
                        t.name.clone().unwrap_or_default()
                    } else {
                        t.title.clone()
                    },
                );
                if let Some(raw) = t.raw_input.as_ref() {
                    self.inputs.insert(id.clone(), raw.clone());
                }
                self.calls.insert(id.clone(), phrase.clone());
                (id, phrase, step_status(t.status))
            }
            SessionUpdate::ToolCallUpdate(x) => {
                let id = x.tool_call_id.to_string();
                if let Some(title) = x.fields.title.as_deref().filter(|t| !t.trim().is_empty()) {
                    self.titles.insert(id.clone(), title.to_string());
                }
                if let Some(raw) = x.fields.raw_input.as_ref() {
                    self.inputs.insert(id.clone(), raw.clone());
                }
                let known = self
                    .titles
                    .get(&id)
                    .map(String::as_str)
                    .filter(|t| !t.is_empty());
                let title = x.fields.title.as_deref().or(known).unwrap_or_default();
                let effective_input = x.fields.raw_input.as_ref().or_else(|| self.inputs.get(&id));
                let fresh =
                    (x.fields.title.is_some() || x.fields.raw_input.is_some() || known.is_some())
                        .then(|| tool_phrase(title, None, effective_input));
                let phrase = if let Some(p) = fresh {
                    self.calls.insert(id.clone(), p.clone());
                    p
                } else {
                    self.calls
                        .get(&id)
                        .cloned()
                        .unwrap_or_else(|| tool_phrase(title, None, effective_input))
                };
                let Some(status) = x.fields.status else {
                    return if x.fields.title.is_some() || x.fields.raw_input.is_some() {
                        let mut ev =
                            tool_step(phrase.1, phrase.2, sequence_core::StepStatus::Running);
                        if let AgentEvent::Step {
                            id: tid,
                            kind: k,
                            tool,
                            ..
                        } = &mut ev
                        {
                            *tool = self.tools.get(&id).cloned();
                            *tid = Some(id);
                            *k = phrase.0;
                        }
                        Some(ev)
                    } else {
                        None
                    };
                };
                (id, phrase, step_status(status))
            }
            _ => return map_update(u),
        };
        let mut ev = tool_step(phrase.1, phrase.2, status);
        if let AgentEvent::Step {
            id: tid,
            kind: k,
            tool,
            ..
        } = &mut ev
        {
            *tool = self.tools.get(&id).cloned();
            *tid = Some(id);
            *k = phrase.0;
        }
        Some(ev)
    }
}

/// The agent's own MCP servers a session's step titles name ([`step_server`]), less the ones Nova gave it: the
/// account's `brought` record for an ACP agent, as Claude's init line is for Claude (#568). A server waiting for a
/// sign-in reads `needs-auth` until a later step uses it.
#[derive(Debug, Default)]
pub struct OwnServers {
    given: std::collections::HashSet<String>,
    seen: std::collections::BTreeMap<String, bool>,
}

impl OwnServers {
    pub fn new(given: impl IntoIterator<Item = String>) -> Self {
        let mut given: std::collections::HashSet<String> = given.into_iter().collect();
        given.insert("seq".into());
        Self {
            given,
            seen: Default::default(),
        }
    }

    /// The whole record when this update changed it, else None.
    pub fn note(
        &mut self,
        u: &SessionUpdate,
    ) -> Option<Vec<sequence_core::connectors::BroughtServer>> {
        let title = match u {
            SessionUpdate::ToolCall(t) => Some(t.title.as_str()),
            SessionUpdate::ToolCallUpdate(x) => x.fields.title.as_deref(),
            _ => None,
        }?;
        let (name, waits) = step_server(title)?;
        if self.given.contains(&name) || self.seen.get(&name) == Some(&waits) {
            return None;
        }
        self.seen.insert(name, waits);
        Some(
            self.seen
                .iter()
                .map(|(name, waits)| sequence_core::connectors::BroughtServer {
                    name: name.clone(),
                    status: if *waits { "needs-auth" } else { "connected" }.into(),
                })
                .collect(),
        )
    }
}

/// The MCP server a step's title names, and whether the step waits for the person to sign in to it, as Devin titles
/// them ("Called memory from seq", "Listed MCP tools for notion", "Connecting to notion...", "Waiting for auth for
/// higgsfield"). None for a title that names no server (the agent's own tools).
pub fn step_server(title: &str) -> Option<(String, bool)> {
    let t = title.trim().trim_end_matches("...");
    let word = |s: &str| {
        let s = s.trim();
        (!s.is_empty() && !s.contains(char::is_whitespace)).then(|| s.to_string())
    };
    if let Some(rest) = t.strip_prefix("Waiting for auth for ") {
        return word(rest).map(|s| (s, true));
    }
    if let Some(rest) = t.strip_prefix("Connecting to ") {
        return word(rest).map(|s| (s, false));
    }
    if let Some((_, rest)) = t.split_once("MCP tools for ") {
        return word(rest).map(|s| (s, false));
    }
    if t.starts_with("Call") {
        if let Some((_, rest)) = t.rsplit_once(" from ") {
            return word(rest).map(|s| (s, false));
        }
    }
    None
}

/// Map an ACP `session/update` to Sequence events. Public for fixture tests.
pub fn map_update(u: &SessionUpdate) -> Option<AgentEvent> {
    match u {
        SessionUpdate::AgentMessageChunk(c) => {
            text_of(&c.content).map(|delta| AgentEvent::Text { delta })
        }
        SessionUpdate::AgentThoughtChunk(c) => {
            text_of(&c.content).map(|text| AgentEvent::Thinking { text })
        }
        SessionUpdate::ToolCall(t) => Some(tool_step(
            t.title.clone(),
            t.tool_call_id.to_string(),
            step_status(t.status),
        )),
        // A status change on a known call. `target` is the tool call id, so a reader can match the
        // update to the Step that announced it. An update without a status changes nothing visible.
        SessionUpdate::ToolCallUpdate(u) => {
            let status = u.fields.status?;
            let id = u.tool_call_id.to_string();
            Some(tool_step(
                u.fields.title.clone().unwrap_or_else(|| id.clone()),
                id,
                step_status(status),
            ))
        }
        // How full the context is, and nothing else: no totals for the turn, and its cost is the whole session's.
        SessionUpdate::UsageUpdate(u) => Some(AgentEvent::Usage {
            input_tokens: 0,
            output_tokens: 0,
            cache_read_tokens: 0,
            cache_creation_tokens: 0,
            reasoning_tokens: 0,
            context_tokens: u.used,
            context_window: u.size,
            cost_micro_usd: None,
        }),
        _ => None,
    }
}

/// An ACP plan as the agent's to-do list: `in_progress` is active, `completed` done, anything else pending; an empty
/// entry is dropped.
fn plan_items(p: &agent_client_protocol::schema::v1::Plan) -> Vec<sequence_core::event::PlanItem> {
    use agent_client_protocol::schema::v1::PlanEntryStatus as S;
    use sequence_core::event::{PlanItem, PlanStatus};
    p.entries
        .iter()
        .filter(|e| !e.content.trim().is_empty())
        .map(|e| PlanItem {
            text: e.content.trim().to_string(),
            status: match e.status {
                S::InProgress => PlanStatus::Active,
                S::Completed => PlanStatus::Done,
                _ => PlanStatus::Pending,
            },
        })
        .collect()
}

fn agent_command(
    c: &agent_client_protocol::schema::v1::AvailableCommand,
) -> sequence_core::AgentCommand {
    use agent_client_protocol::schema::v1::AvailableCommandInput;
    sequence_core::AgentCommand {
        name: c.name.clone(),
        description: c.description.clone(),
        hint: match &c.input {
            Some(AvailableCommandInput::Unstructured(u)) => Some(u.hint.clone()),
            _ => None,
        },
    }
}

/// The agent's changed options as the picker's events: its model as the session event that names it at start, and its
/// mode (a select of category `mode`) by the value's id.
fn config_events(session: &str, options: &[SessionConfigOption]) -> Vec<AgentEvent> {
    use agent_client_protocol::schema::v1::SessionConfigKind;
    let current = |o: &SessionConfigOption| match &o.kind {
        SessionConfigKind::Select(s) => Some(s.current_value.clone()),
        _ => None,
    };
    let mut out = vec![];
    if let Some(o) = config_for(options, "model") {
        let name = current(o).and_then(|v| {
            select_options(o)
                .into_iter()
                .find(|x| x.value == v)
                .map(|x| x.name.clone())
        });
        if let Some(model) = name {
            out.push(AgentEvent::Session {
                session_id: session.to_string(),
                model,
            });
        }
    }
    let mode = options
        .iter()
        .find(|o| o.category == Some(SessionConfigOptionCategory::Mode))
        .and_then(|o| {
            let v = current(o)?;
            let name = select_options(o)
                .into_iter()
                .find(|x| x.value == v)
                .map(|x| x.name.clone());
            Some((v, name))
        });
    if let Some((mode, name)) = mode {
        out.push(AgentEvent::Mode {
            mode: mode.to_string(),
            name,
        });
    }
    out
}

fn step_status(s: ToolCallStatus) -> sequence_core::StepStatus {
    match s {
        ToolCallStatus::Completed => sequence_core::StepStatus::Done,
        ToolCallStatus::Failed => sequence_core::StepStatus::Failed,
        _ => sequence_core::StepStatus::Running,
    }
}

fn tool_step(label: String, target: String, status: sequence_core::StepStatus) -> AgentEvent {
    AgentEvent::Step {
        place: None,
        kind: sequence_core::StepKind::Tool,
        label,
        target,
        status,
        id: None,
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

fn mcp_server(m: &McpServerSpec) -> McpServer {
    McpServer::Stdio(
        McpServerStdio::new(m.name.clone(), m.command.clone())
            .args(m.args.clone())
            .env(
                m.env
                    .iter()
                    .map(|(k, v)| EnvVariable::new(k.clone(), v.clone()))
                    .collect(),
            ),
    )
}

/// Turn the agent's `authMethods` into login flows. A `terminal` method names its own argv and env;
/// an `agent` method authenticates through the CLI, so it gets the provider's default login command.
pub(crate) fn auth_infos(methods: &[AuthMethod], spec: &SessionSpec) -> Vec<AuthMethodInfo> {
    let program = spec.program.to_string_lossy();
    methods
        .iter()
        .map(|m| {
            let flow = match m {
                AuthMethod::Terminal(t) => {
                    let mut argv = vec![program.to_string()];
                    argv.extend(t.args.iter().cloned());
                    let mut env = spec.account.env.clone();
                    env.extend(t.env.iter().map(|(k, v)| (k.clone(), v.clone())));
                    LoginFlow::Pty { argv, env }
                }
                _ => login_flow(&program, &spec.account),
            };
            AuthMethodInfo {
                id: m.id().to_string(),
                name: m.name().into(),
                description: m.description().map(String::from),
                flow,
                via_acp: matches!(m, AuthMethod::Agent(_)),
            }
        })
        .collect()
}

/// What a deny tells the agent, in the permission response's `_meta` (`{"reason": ...}`): ACP has no field of its own
/// for it. Only a deny carries one; an allow never does.
fn deny_meta(
    d: Decision,
    message: Option<&str>,
) -> Option<serde_json::Map<String, serde_json::Value>> {
    let reason = message.filter(|m| d == Decision::Deny && !m.trim().is_empty())?;
    let mut meta = serde_json::Map::new();
    meta.insert("reason".into(), reason.into());
    Some(meta)
}

fn pick(
    options: &[agent_client_protocol::schema::v1::PermissionOption],
    d: Decision,
) -> Option<String> {
    let want: &[PermissionOptionKind] = match d {
        Decision::Allow => &[
            PermissionOptionKind::AllowOnce,
            PermissionOptionKind::AllowAlways,
        ],
        Decision::AllowAlways => &[
            PermissionOptionKind::AllowAlways,
            PermissionOptionKind::AllowOnce,
        ],
        Decision::Deny => &[
            PermissionOptionKind::RejectOnce,
            PermissionOptionKind::RejectAlways,
        ],
    };
    want.iter()
        .find_map(|k| options.iter().find(|o| o.kind == *k))
        .map(|o| o.option_id.to_string())
}

/// Sign in through an agent-handled method (ACP `authenticate`): start the agent, check the method is one it listed and
/// the agent handles itself, then ask it to run it. The agent opens its own browser, so this waits for the person: up to
/// five minutes. Only the person's own action calls this: starting a session never does.
/// Agents last seen signed out, by program and account: set when a real start or model listing gets ACP's
/// `-32000` (auth required), cleared when one succeeds or a sign-in finishes. A status reads it without
/// spawning the agent, so a sign-in prompt shows only for an agent that really is signed out.
static SIGNED_OUT: Mutex<Vec<(PathBuf, String)>> = Mutex::new(Vec::new());

/// The agent at `program` on `account_id` answered its last start or model listing with "auth required".
pub fn auth_required(program: &std::path::Path, account_id: &str) -> bool {
    SIGNED_OUT
        .lock()
        .unwrap()
        .iter()
        .any(|(p, a)| p == program && a == account_id)
}

/// Record what the last start, model listing or sign-in learned for this agent and account.
pub(crate) fn note_auth(program: &std::path::Path, account_id: &str, required: bool) {
    let mut g = SIGNED_OUT.lock().unwrap();
    g.retain(|(p, a)| !(p == program && a == account_id));
    if required {
        g.push((program.to_path_buf(), account_id.to_string()));
    }
}

pub async fn authenticate(spec: SessionSpec, method_id: &str) -> Result<()> {
    let mut child = proc::spawn(&spec, &[])?;
    let stdin = child.stdin().take().ok_or(Error::Closed)?;
    let stdout = child.stdout().take().ok_or(Error::Closed)?;
    let transport = ByteStreams::new(stdin.compat_write(), stdout.compat());
    let (tx, rx) = oneshot::channel();
    let want = method_id.to_string();
    let mut task = tokio::spawn(async move {
        let result = Client
            .builder()
            .connect_with(transport, move |conn: ConnectionTo<Agent>| async move {
                let result = async {
                    let init = conn
                        .send_request(InitializeRequest::new(ProtocolVersion::V1))
                        .block_task()
                        .await
                        .map_err(|e| Error::Protocol(e.to_string()))?;
                    let handled = init
                        .auth_methods
                        .iter()
                        .any(|m| matches!(m, AuthMethod::Agent(_)) && m.id().to_string() == want);
                    if !handled {
                        return Err(Error::Protocol(format!(
                            "the agent does not sign in through {want} over ACP"
                        )));
                    }
                    conn.send_request(AuthenticateRequest::new(want.clone()))
                        .block_task()
                        .await
                        .map(|_| ())
                        .map_err(|e| Error::Protocol(e.to_string()))
                }
                .await;
                let _ = tx.send(result);
                Ok(())
            })
            .await;
        if let Err(e) = result {
            return Err(Error::Protocol(e.to_string()));
        }
        Ok(())
    });
    let result = match tokio::time::timeout(std::time::Duration::from_secs(300), rx).await {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => match (&mut task).await {
            Ok(Err(e)) => Err(e),
            _ => Err(Error::Closed),
        },
        Err(_) => Err(Error::Timeout("ACP authenticate")),
    };
    task.abort();
    let _ = child.start_kill();
    child.wait().await?;
    if result.is_ok() {
        note_auth(&spec.program, &spec.account.account_id, false);
    }
    result
}

pub async fn discover_auth_methods(spec: SessionSpec) -> Result<Vec<AuthMethodInfo>> {
    let mut child = proc::spawn(&spec, &[])?;
    let stdin = child.stdin().take().ok_or(Error::Closed)?;
    let stdout = child.stdout().take().ok_or(Error::Closed)?;
    let transport = ByteStreams::new(stdin.compat_write(), stdout.compat());
    let (tx, rx) = oneshot::channel();
    let mut task = tokio::spawn(async move {
        let result = Client
            .builder()
            .connect_with(transport, move |conn: ConnectionTo<Agent>| async move {
                let result = conn
                    .send_request(InitializeRequest::new(ProtocolVersion::V1))
                    .block_task()
                    .await
                    .map(|i| auth_infos(&i.auth_methods, &spec))
                    .map_err(|e| Error::Protocol(e.to_string()));
                let _ = tx.send(result);
                Ok(())
            })
            .await;
        if let Err(e) = result {
            return Err(Error::Protocol(e.to_string()));
        }
        Ok(())
    });
    let result = match tokio::time::timeout(std::time::Duration::from_secs(30), rx).await {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => match (&mut task).await {
            Ok(Err(e)) => Err(e),
            _ => Err(Error::Closed),
        },
        Err(_) => Err(Error::Timeout("ACP initialize")),
    };
    task.abort();
    let _ = child.start_kill();
    child.wait().await?;
    result
}

impl AcpSession {
    pub async fn start(mut spec: SessionSpec) -> Result<Self> {
        // `seq-acp:` args are wire asks, not child argv (see ACP_MARK): they reach the agent as
        // `session/set_config_option` once its session/new answer names its options.
        let wanted = wanted_options(&spec.args);
        spec.args.retain(|a| !a.starts_with(ACP_MARK));
        flags_before_stdio(&mut spec);
        // The person's pick of the agent's own modes (`modes::apply`), set by `session/set_mode` once its answer lists it.
        let want_mode = spec.permission_mode.clone().filter(|_| !spec.asks);
        let mode_provider = spec.account.provider.clone();
        let who = spec
            .program
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (mut child, tail) = proc::spawn_tailed(&spec, &[])?;
        let stdin = child.stdin().take().ok_or(Error::Closed)?;
        let stdout = child.stdout().take().ok_or(Error::Closed)?;
        let transport = ByteStreams::new(stdin.compat_write(), stdout.compat());
        let child = Arc::new(AMutex::new(child));
        proc::watch_dead(&spec, &child);
        // Weak: the connection task must not keep a dropped session's process (and its kill on drop) alive.
        let gone = gone(Arc::downgrade(&child));
        let (tx, rx) = mpsc::channel(256);
        let (cmd, mut cmd_rx) = mpsc::unbounded_channel::<Cmd>();
        let sid: Arc<Mutex<Option<String>>> = Arc::default();
        let answers: Arc<Mutex<HashMap<String, Answer>>> = Arc::default();
        let (ready_tx, ready_rx) = oneshot::channel::<Result<()>>();
        let cwd: PathBuf = proc::plain_path(&spec.cwd);
        let resume: Option<String> = spec.resume.clone();
        // The run's own restriction, for the permission asks its agent sends: a name the call reported is metadata,
        // not proof, so a read only run grants a seq name only on a read kind and a call it may make.
        let read_only = spec.codes_elsewhere;
        let (auth_program, auth_account) = (spec.program.clone(), spec.account.account_id.clone());
        let mcp: Vec<McpServer> = spec.mcp_servers.iter().map(mcp_server).collect();
        let (auth_tx, auth_rx) = oneshot::channel::<Vec<AuthMethodInfo>>();
        let auth_spec = spec.clone();

        let (ntx, ptx, stx, panswers, canswers, csid) = (
            tx.clone(),
            tx.clone(),
            tx.clone(),
            answers.clone(),
            answers.clone(),
            sid.clone(),
        );
        let etx = tx.clone();
        // Set once the turn's Exit has a sender: the prompt in flight and the connection task both see the death.
        let ended = Arc::new(AtomicBool::new(false));
        let pended = ended.clone();
        let etail = tail.clone();
        let ptail = tail.clone();
        let counter = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let (ecounter, eanswers, eatx) = (counter.clone(), answers.clone(), tx.clone());
        // Set for the whole cancel-drain (and past a drain timeout until the cancelled prompt
        // settles): late asks from that turn are Cancelled with no Approval event. ACP agents are
        // sequential, so the steered prompt cannot ask until the cancelled one returns.
        let mute_asks = Arc::new(AtomicBool::new(false));
        let (pmute, emute, cmute) = (mute_asks.clone(), mute_asks.clone(), mute_asks);
        let mapper = Arc::new(Mutex::new(Mapper::with_servers(
            spec.mcp_servers
                .iter()
                .map(|m| m.name.clone())
                .chain(["seq".to_string()]),
        )));
        let permission_mapper = mapper.clone();
        let start_mapper = mapper.clone();
        let own = Mutex::new(OwnServers::new(
            spec.mcp_servers.iter().map(|m| m.name.clone()),
        ));
        let brought = spec.brought_sink.clone();
        tokio::spawn(async move {
            let conn = Client
                .builder()
                .on_receive_notification(
                    async move |n: SessionNotification, _cx| {
                        if let Some(sink) = &brought {
                            let record = own.lock().unwrap().note(&n.update);
                            if let Some(record) = record {
                                (sink.0)(record);
                            }
                        }
                        let evs = mapper
                            .lock()
                            .unwrap()
                            .events(&n.session_id.to_string(), &n.update);
                        for ev in evs {
                            let _ = ntx.send(ev).await;
                        }
                        Ok(())
                    },
                    agent_client_protocol::on_receive_notification!(),
                )
                .on_receive_request(
                    async move |req: RequestPermissionRequest, responder, _cx| {
                        if pmute.load(Ordering::SeqCst) {
                            let _ = responder.respond(RequestPermissionResponse::new(
                                RequestPermissionOutcome::Cancelled,
                            ));
                            return Ok(());
                        }
                        let n = counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let id = format!("acp-perm-{n}");
                        let label = req
                            .tool_call
                            .fields
                            .title
                            .clone()
                            .unwrap_or_else(|| "tool call".into());
                        let kind = req
                            .tool_call
                            .fields
                            .kind
                            .map(|k| format!("{k:?}").to_lowercase())
                            .unwrap_or_default();
                        let (known_title, known_input, bound) =
                            permission_mapper.lock().unwrap().recall(
                                &req.session_id.to_string(),
                                &req.tool_call.tool_call_id.to_string(),
                            );
                        let fields = req.tool_call.fields;
                        let mut input = fields
                            .raw_input
                            .filter(serde_json::Value::is_object)
                            .or(known_input)
                            .unwrap_or_else(|| serde_json::json!({}));
                        let paths: Vec<String> = fields
                            .locations
                            .unwrap_or_default()
                            .into_iter()
                            .map(|location| location.path.to_string_lossy().into_owned())
                            .collect();
                        input["paths"] = serde_json::json!(paths);
                        let tool =
                            permission_tool(&label, &kind, bound.as_ref(), read_only, &input);
                        // The title a person reads is built from what the call is for, never a raw input field
                        // passed through (an edit call whose input carries its own "title" is not named by it). A
                        // delegate names its thread and model; anything else takes the call's own title.
                        let calls_own = if !label.trim().is_empty() && label != "tool call" {
                            label.clone()
                        } else {
                            known_title.clone().unwrap_or_else(|| label.clone())
                        };
                        let human = if tool == "mcp__seq__delegate" {
                            let t = input
                                .get("title")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("");
                            let m = input
                                .get("model")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or("");
                            match (t.is_empty(), m.is_empty()) {
                                (false, false) => format!("{t} on {m}"),
                                (false, true) => t.to_string(),
                                _ => calls_own,
                            }
                        } else {
                            calls_own
                        };
                        if !human.trim().is_empty() {
                            input["title"] = serde_json::json!(human);
                        }
                        let options = req.options.clone();
                        let answer: Answer = Box::new(move |reply| {
                            let (outcome, meta) = match reply {
                                Some((d, message)) => {
                                    let outcome = match pick(&options, d) {
                                        Some(o) => RequestPermissionOutcome::Selected(
                                            SelectedPermissionOutcome::new(o),
                                        ),
                                        None => RequestPermissionOutcome::Cancelled,
                                    };
                                    (outcome, deny_meta(d, message))
                                }
                                None => (RequestPermissionOutcome::Cancelled, None),
                            };
                            let _ = responder
                                .respond(RequestPermissionResponse::new(outcome).meta(meta));
                        });
                        panswers.lock().unwrap().insert(id.clone(), answer);
                        let _ = ptx
                            .send(AgentEvent::Approval {
                                id,
                                label,
                                tool,
                                input,
                            })
                            .await;
                        Ok(())
                    },
                    agent_client_protocol::on_receive_request!(),
                )
                .on_receive_request(
                    async move |req: CreateElicitationRequest, responder, _cx| {
                        // An agent's form asks the person through our card; anything else is declined at once.
                        let params = serde_json::to_value(&req).unwrap_or_default();
                        let respond = move |v: serde_json::Value| {
                            if let Ok(r) = serde_json::from_value::<CreateElicitationResponse>(v) {
                                let _ = responder.respond(r);
                            }
                        };
                        if emute.load(Ordering::SeqCst) {
                            respond(serde_json::json!({"action": "decline"}));
                            return Ok(());
                        }
                        let Some(fields) = elicited(&params) else {
                            respond(serde_json::json!({"action": "decline"}));
                            return Ok(());
                        };
                        let n = ecounter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let id = format!("acp-ask-{n}");
                        let input = elicited_questions(&fields, &req.message);
                        let answer: Answer = Box::new(move |reply| {
                            respond(match reply {
                                Some((d, message)) => match elicited_content(&fields, message)
                                    .filter(|_| d.allowed())
                                {
                                    Some(content) => {
                                        serde_json::json!({"action": "accept", "content": content})
                                    }
                                    None => serde_json::json!({"action": "decline"}),
                                },
                                None => serde_json::json!({"action": "decline"}),
                            })
                        });
                        eanswers.lock().unwrap().insert(id.clone(), answer);
                        let _ = eatx
                            .send(AgentEvent::Approval {
                                id,
                                label: req.message.clone(),
                                tool: "elicitation".into(),
                                input,
                            })
                            .await;
                        Ok(())
                    },
                    agent_client_protocol::on_receive_request!(),
                )
                .connect_with(transport, move |conn: ConnectionTo<Agent>| async move {
                    // The agent may ask the person through a form (an elicitation), drawn as our card.
                    let caps =
                        serde_json::from_value(serde_json::json!({"elicitation": {"form": {}}}))
                            .unwrap_or_default();
                    let init = conn
                        .send_request(
                            InitializeRequest::new(ProtocolVersion::V1).client_capabilities(caps),
                        )
                        .block_task()
                        .await;
                    let mut can_fork = false;
                    // A resume is only ever `session/load`, confirmed by its response before any prompt; an agent
                    // that cannot load sessions, or rejects this one, fails the start so the caller starts fresh.
                    let new = match init {
                        Ok(i) => {
                            can_fork = i.agent_capabilities.session_capabilities.fork.is_some();
                            let _ = auth_tx.send(auth_infos(&i.auth_methods, &auth_spec));
                            match resume.clone() {
                                Some(_) if !i.agent_capabilities.load_session => {
                                    let _ = ready_tx.send(Err(Error::Protocol(
                                        "the agent cannot load an earlier session".into(),
                                    )));
                                    return Ok(());
                                }
                                Some(id) => open_session(
                                    &conn,
                                    LoadSessionRequest::new(id.clone(), cwd.clone())
                                        .mcp_servers(mcp),
                                )
                                .await
                                .map(|(r, models)| {
                                    (
                                        SessionId::new(id),
                                        r.config_options.unwrap_or_default(),
                                        r.modes,
                                        models,
                                    )
                                }),
                                None => open_session(
                                    &conn,
                                    NewSessionRequest::new(cwd.clone()).mcp_servers(mcp),
                                )
                                .await
                                .map(|(s, models)| {
                                    (
                                        s.session_id,
                                        s.config_options.unwrap_or_default(),
                                        s.modes,
                                        models,
                                    )
                                }),
                            }
                        }
                        Err(e) => Err(e),
                    };
                    let (mut session, options, modes, models) = match new {
                        Ok(s) => {
                            note_auth(&auth_program, &auth_account, false);
                            s
                        }
                        Err(e) => {
                            // An agent that quit before answering (a CLI started as its terminal UI, a sign-in prompt)
                            // is a closed start, worded below with what it printed, not the wire error's JSON.
                            let e = if agent_client_protocol::is_incoming_transport_closed(&e) {
                                Error::Closed
                            } else if e.code == agent_client_protocol::ErrorCode::AuthRequired {
                                note_auth(&auth_program, &auth_account, true);
                                Error::AuthRequired(e.message.clone())
                            } else {
                                Error::Protocol(e.to_string())
                            };
                            let _ = ready_tx.send(Err(e));
                            return Ok(());
                        }
                    };
                    *csid.lock().unwrap() = Some(session.to_string());
                    let model =
                        match apply_options(&conn, &session, &options, &models, &wanted).await {
                            Ok(name) => name,
                            Err(e) => {
                                let _ = ready_tx.send(Err(e));
                                return Ok(());
                            }
                        };
                    let _ = tx
                        .send(AgentEvent::Session {
                            session_id: session.to_string(),
                            model,
                        })
                        .await;
                    if let Some(m) = modes {
                        let listed: Vec<_> = m
                            .available_modes
                            .iter()
                            .map(|x| (x.id.to_string(), x.name.clone(), x.description.clone()))
                            .collect();
                        crate::modes::remember_advertised(
                            &mode_provider,
                            &listed,
                            &m.current_mode_id.to_string(),
                        );
                        let mut ev = start_mapper.lock().unwrap().start_mode(&m);
                        if let Some(id) = want_mode
                            .as_deref()
                            .filter(|w| listed.iter().any(|(id, _, _)| id == w))
                        {
                            let req = SetSessionModeRequest::new(session.clone(), id.to_string());
                            if conn.send_request(req).block_task().await.is_ok() {
                                ev = start_mapper.lock().unwrap().mode(id.to_string());
                            }
                        }
                        let _ = tx.send(ev).await;
                    }
                    let _ = ready_tx.send(Ok(()));
                    let mut inflight: Option<Inflight> = None;
                    while let Some(c) = cmd_rx.recv().await {
                        match c {
                            Cmd::Prompt(text) => {
                                inflight = Some(spawn_prompt(
                                    conn.clone(),
                                    tx.clone(),
                                    session.clone(),
                                    text,
                                    pended.clone(),
                                    ptail.clone(),
                                ));
                            }
                            Cmd::Steer(text) => {
                                // Silence the cancelled turn before unblocking its pending asks so its end never
                                // races into the steered turn, wait (a bounded while) for it to settle, then prompt.
                                // Mute asks for the whole drain; if the wait times out, keep muting until the
                                // orphaned prompt settles so a late permission cannot surface on the new turn.
                                if let Some(old) = inflight.take() {
                                    old.quiet.store(true, Ordering::SeqCst);
                                    cmute.store(true, Ordering::SeqCst);
                                    cancel_pending(&canswers, &tx).await;
                                    let _ = conn.send_notification(CancelNotification::new(
                                        session.clone(),
                                    ));
                                    let mut settled = old.rx;
                                    match tokio::time::timeout(cancel_drain_wait(), &mut settled)
                                        .await
                                    {
                                        Ok(_) => cmute.store(false, Ordering::SeqCst),
                                        Err(_) => {
                                            let mute = cmute.clone();
                                            tokio::spawn(async move {
                                                let _ = settled.await;
                                                mute.store(false, Ordering::SeqCst);
                                            });
                                        }
                                    }
                                } else {
                                    cancel_pending(&canswers, &tx).await;
                                }
                                inflight = Some(spawn_prompt(
                                    conn.clone(),
                                    tx.clone(),
                                    session.clone(),
                                    text,
                                    pended.clone(),
                                    ptail.clone(),
                                ));
                            }
                            Cmd::Cancel => {
                                cancel_pending(&canswers, &tx).await;
                                let _ = conn
                                    .send_notification(CancelNotification::new(session.clone()));
                            }
                            Cmd::Fork(reply) if !can_fork => {
                                // Not advertised in `initialize`: never send a request the agent did not say it takes.
                                let _ = reply.send(Err(Error::Protocol(
                                    "this agent does not advertise session fork".into(),
                                )));
                            }
                            Cmd::Fork(reply) => {
                                let r = conn
                                    .send_request(ForkSessionRequest::new(
                                        session.clone(),
                                        cwd.clone(),
                                    ))
                                    .block_task()
                                    .await;
                                let _ = reply.send(match r {
                                    Ok(f) => {
                                        session = f.session_id;
                                        *csid.lock().unwrap() = Some(session.to_string());
                                        Ok(session.to_string())
                                    }
                                    Err(e) => Err(Error::Protocol(e.to_string())),
                                });
                            }
                        }
                    }
                    Ok(())
                });
            // The end of the agent's output alone does not say it died: a process it started (a tool, an MCP server) can
            // hold that output open. Once the process is dead only what it had already written is read; the connection
            // is dropped before the Exit, so a later command fails as closed.
            let (r, exit) = {
                tokio::pin!(conn, gone);
                tokio::select! {
                    biased;
                    r = &mut conn => (r, !ended.swap(true, Ordering::SeqCst)),
                    () = &mut gone => {
                        let r = tokio::time::timeout(DEATH_POLL, &mut conn).await;
                        (r.unwrap_or(Ok(())), !ended.swap(true, Ordering::SeqCst))
                    }
                }
            };
            if let Err(e) = r {
                let _ = etx
                    .send(AgentEvent::Error {
                        message: e.to_string(),
                    })
                    .await;
            }
            // The connection ended: the turn in flight will never finish. The end of the agent's stderr says why.
            if exit {
                let mut exit = crate::exited();
                if let AgentEvent::Exit { stderr_tail, .. } = &mut exit {
                    *stderr_tail = etail.settled(TAIL_WAIT).await;
                }
                let _ = etx.send(exit).await;
            }
        });
        let failed = match tokio::time::timeout(std::time::Duration::from_secs(30), ready_rx).await
        {
            Ok(Ok(Ok(()))) => None,
            Ok(Ok(Err(e))) => Some(e),
            Ok(Err(_)) => Some(Error::Closed),
            Err(_) => return Err(Error::Timeout("ACP initialize")),
        };
        if let Some(e) = failed {
            // An agent that died at start says why on stderr (a flag it does not know, a sign-in it needs). One that is
            // still running (it refused a resume) never closes stderr, so this waits a short while at most.
            let tail = tail.settled(TAIL_WAIT).await;
            return Err(match e {
                _ if tail.is_empty() => e,
                Error::Protocol(m) => Error::Protocol(format!(
                    "{m}
{tail}"
                )),
                Error::Closed => Error::Protocol(format!(
                    "the agent ({who}) exited before it started: {tail}"
                )),
                e => e,
            });
        }
        let auth = auth_rx.await.unwrap_or_default();
        let notice = spec
            .instructions
            .filter(|i| !i.trim().is_empty())
            .map(|i| (i, spec.resume.is_some()));
        let where_once = spec.where_block.map(|block| WhereOnce {
            block,
            sent: sequence_core::whereami::SessionBlock::default(),
        });
        Ok(AcpSession {
            child,
            cmd,
            rx,
            tx: stx,
            sid,
            answers,
            auth,
            where_once,
            notice,
        })
    }

    /// `text` with the part of the where-you-are block this session still needs in front of it
    /// ([`WhereOnce`]); a spec with no block source passes the text through.
    fn where_text(&mut self, text: &str) -> String {
        let text = match &mut self.where_once {
            Some(w) => w.wrap(text),
            None => text.to_string(),
        };
        match &mut self.notice {
            Some((notice, sent)) if !*sent => {
                *sent = true;
                format!("<sequence>\n{notice}\n</sequence>\n\n{text}")
            }
            _ => text,
        }
    }

    /// Sign-in methods the agent advertised at `initialize`; empty when it needs none.
    pub fn auth_methods(&self) -> &[AuthMethodInfo] {
        &self.auth
    }

    /// The flow to offer when the agent wants a login: the first advertised method's.
    pub fn login_flow(&self) -> Option<LoginFlow> {
        self.auth.first().map(|a| a.flow.clone())
    }
}

#[async_trait]
impl Session for AcpSession {
    fn id(&self) -> Option<String> {
        self.sid.lock().unwrap().clone()
    }
    fn events(&mut self) -> &mut mpsc::Receiver<AgentEvent> {
        &mut self.rx
    }
    async fn prompt(&mut self, text: &str) -> Result<()> {
        let text = self.where_text(text);
        self.cmd.send(Cmd::Prompt(text)).map_err(|_| Error::Closed)
    }
    async fn prompt_as_written(&mut self, text: &str) -> Result<()> {
        // Nothing in front: the notice and the block stay owed, so the next prompt carries them.
        self.cmd
            .send(Cmd::Prompt(text.to_string()))
            .map_err(|_| Error::Closed)
    }
    async fn steer(&mut self, text: &str) -> Result<()> {
        // ACP v1 has no steer: the connection task cancels the running turn, waits for it to settle, then prompts.
        let text = self.where_text(text);
        self.cmd.send(Cmd::Steer(text)).map_err(|_| Error::Closed)
    }
    async fn interrupt(&mut self) -> Result<()> {
        self.cmd.send(Cmd::Cancel).map_err(|_| Error::Closed)
    }
    async fn respond(&mut self, approval_id: &str, decision: Decision) -> Result<()> {
        self.respond_with(approval_id, decision, None).await
    }
    async fn respond_with(
        &mut self,
        approval_id: &str,
        decision: Decision,
        message: Option<&str>,
    ) -> Result<()> {
        let answer = self
            .answers
            .lock()
            .unwrap()
            .remove(approval_id)
            .ok_or_else(|| Error::UnknownRequest(approval_id.into()))?;
        answer(Some((decision, message)));
        let _ = self
            .tx
            .send(AgentEvent::ApprovalResolved {
                id: approval_id.into(),
                decision,
            })
            .await;
        Ok(())
    }
    async fn fork(&mut self) -> Result<String> {
        let (w, r) = oneshot::channel();
        self.cmd.send(Cmd::Fork(w)).map_err(|_| Error::Closed)?;
        let id = r.await.map_err(|_| Error::Closed)??;
        // A fork's session id is a new session: its next prompt gets the whole block again.
        if let Some(w) = &mut self.where_once {
            w.sent.reset();
        }
        if let Some((_, sent)) = &mut self.notice {
            *sent = false;
        }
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
    use super::*;
    use agent_client_protocol::schema::v1::{
        ContentChunk, ToolCall, ToolCallUpdate, ToolCallUpdateFields,
    };
    use sequence_core::StepKind;
    use serde_json::json;

    fn call(title: &str, name: Option<&str>, input: Option<serde_json::Value>) -> SessionUpdate {
        let mut t = ToolCall::new("t1", title);
        t.name = name.map(String::from);
        t.raw_input = input;
        SessionUpdate::ToolCall(t)
    }

    /// A Web search call reads as Claude's does, whichever way the agent spells the connector's wire name. A firecrawl
    /// tool on any other server, and the agent's own web search, keep the agent's title.
    #[test]
    fn a_web_search_call_reads_in_plain_words() {
        let args = json!({"query": "release notes", "url": "https://example.com/a"});
        for (title, name, want) in [
            (
                "mcp__seqc_web_search__firecrawl_search",
                None,
                ("Searched the web for", "release notes"),
            ),
            (
                "Run mcp_seqc_web_search_firecrawl_scrape",
                Some("mcp_seqc_web_search_firecrawl_scrape"),
                ("Read the page", "https://example.com/a"),
            ),
            (
                "seqc_web_search_firecrawl_parse",
                None,
                ("Read the document", "https://example.com/a"),
            ),
        ] {
            let (kind, label, target) = tool_phrase(title, name, Some(&args));
            assert_eq!(kind, sequence_core::StepKind::Tool, "{title}");
            assert_eq!((label.as_str(), target.as_str()), want, "{title}");
        }
        for title in [
            "mcp__firecrawl__firecrawl_search",
            "firecrawl_search",
            "Web search",
            "mcp__seqc_web_search__delete_all",
        ] {
            let (_, label, target) = tool_phrase(title, None, Some(&args));
            assert_eq!((label.as_str(), target.as_str()), (title, ""), "{title}");
        }
    }

    /// An ACP call says which server and tool it went through only from its programmatic `name` at its start, on a
    /// server the session was given (`mcp__s__t`, `mcp_s_t`, `s_t`); a status-only end keeps it. A title, however it is
    /// spelled, never gives one, and a titled update never changes one. A name two given servers could own, or one on a
    /// server the session was not given, gives none.
    #[test]
    fn an_acp_call_carries_the_server_and_tool_its_name_names() {
        let tool_of = |ev: Option<AgentEvent>| match ev {
            Some(AgentEvent::Step { tool, .. }) => tool,
            e => panic!("{e:?}"),
        };
        let web = |t: &str| {
            Some(sequence_core::StepTool {
                server: "seqc_web_search".into(),
                tool: t.into(),
            })
        };
        let given = || Mapper::with_servers(["seqc_web_search".to_string()]);
        let end = |status| {
            SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
                "t1",
                ToolCallUpdateFields::new().status(status),
            ))
        };
        for (name, t) in [
            ("mcp__seqc_web_search__firecrawl_search", "firecrawl_search"),
            ("mcp_seqc_web_search_firecrawl_scrape", "firecrawl_scrape"),
            ("seqc_web_search_firecrawl_parse", "firecrawl_parse"),
        ] {
            let mut m = given();
            assert_eq!(
                tool_of(m.map(&call("Searching", Some(name), None))),
                web(t),
                "{name}"
            );
            assert_eq!(
                tool_of(m.map(&end(ToolCallStatus::Completed))),
                web(t),
                "{name}: its end"
            );
        }
        for (title, name) in [
            ("mcp__seqc_web_search__firecrawl_search", Some("Bash")),
            ("mcp__seqc_web_search__firecrawl_search", None),
            ("Run mcp_seqc_web_search_firecrawl_scrape", None),
            ("Read the page", Some("mcp__seqc_other__firecrawl_scrape")),
            ("Read the page", Some("seqc_web_search")),
            ("Read the page", Some("mcp__seqc_web_search__fire__crawl")),
        ] {
            let mut m = given();
            assert_eq!(
                tool_of(m.map(&call(title, name, None))),
                None,
                "{title} {name:?}"
            );
        }
        let mut m = given();
        m.map(&call(
            "Searching",
            Some("seqc_web_search_firecrawl_search"),
            None,
        ));
        let mut titled = ToolCallUpdateFields::new().status(ToolCallStatus::InProgress);
        titled.title = Some("mcp__seqc_web_search__firecrawl_scrape".into());
        let update = SessionUpdate::ToolCallUpdate(ToolCallUpdate::new("t1", titled));
        assert_eq!(
            tool_of(m.map(&update)),
            web("firecrawl_search"),
            "a titled update changes nothing"
        );
        let both = || Mapper::with_servers(["seqc_web".to_string(), "seqc_web_search".to_string()]);
        let flat = call("Searching", Some("seqc_web_search_firecrawl_search"), None);
        assert_eq!(tool_of(both().map(&flat)), None, "two servers could own it");
        assert_eq!(
            tool_of(given().map(&flat)),
            web("firecrawl_search"),
            "control: one server owns it"
        );
    }

    /// A call's identity lasts from its start to its end in its own session: a later start with the same id and no
    /// identity, another session's call with the same id, and a late status-only update after the end carry none.
    #[test]
    fn an_acp_calls_identity_goes_with_its_call_and_session() {
        let mut m = Mapper::with_servers(["seqc_web_search".to_string()]);
        let tool_of = |evs: Vec<AgentEvent>| {
            evs.into_iter()
                .filter_map(|e| match e {
                    AgentEvent::Step { tool, .. } => Some(tool),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let start = |name: Option<&str>| {
            let mut v = json!({"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Working", "status": "pending"});
            if let Some(n) = name {
                v["name"] = n.into();
            }
            up(v)
        };
        let done = up(
            json!({"sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed"}),
        );
        let web = Some(sequence_core::StepTool {
            server: "seqc_web_search".into(),
            tool: "firecrawl_search".into(),
        });
        let named = Some("mcp__seqc_web_search__firecrawl_search");
        assert_eq!(tool_of(m.events("s1", &start(named))), vec![web.clone()]);
        assert_eq!(
            tool_of(m.events("s1", &done)),
            vec![web.clone()],
            "control: its own end"
        );
        assert_eq!(
            tool_of(m.events("s1", &done)),
            [None],
            "a late update after the end"
        );
        assert_eq!(tool_of(m.events("s1", &start(named))), vec![web.clone()]);
        assert_eq!(
            tool_of(m.events("s1", &start(None))),
            [None],
            "a new start replaces it"
        );
        assert_eq!(tool_of(m.events("s1", &start(named))), [web]);
        assert_eq!(
            tool_of(m.events("s2", &start(None))),
            [None],
            "another session's call"
        );
        assert_eq!(tool_of(m.events("s2", &done)), [None], "its end");
    }

    /// A call whose content is a diff keeps its identity on its first edit row, the call's own; the other files' rows
    /// carry none.
    #[test]
    fn a_diff_keeps_the_calls_identity_on_its_first_row() {
        let mut m = Mapper::with_servers(["seqc_files".to_string()]);
        let got = m.events(
            "s1",
            &up(json!({"sessionUpdate": "tool_call", "toolCallId": "e1", "title": "Write", "name": "mcp__seqc_files__write",
                "kind": "edit", "status": "in_progress", "content": [
                {"type": "diff", "path": "/w/a.rs", "oldText": "a\n", "newText": "b\n"},
                {"type": "diff", "path": "/w/b.rs", "oldText": null, "newText": "c\n"}
            ]})),
        );
        let tools: Vec<_> = got
            .iter()
            .filter_map(|e| match e {
                AgentEvent::Step { tool, .. } => Some(tool.clone()),
                _ => None,
            })
            .collect();
        let files = Some(sequence_core::StepTool {
            server: "seqc_files".into(),
            tool: "write".into(),
        });
        assert_eq!(tools, [files, None]);
    }
    fn step(ev: Option<AgentEvent>) -> (StepKind, String, String) {
        match ev {
            Some(AgentEvent::Step {
                kind,
                label,
                target,
                ..
            }) => (kind, label, target),
            other => panic!("not a step: {other:?}"),
        }
    }

    #[test]
    fn the_computer_tool_has_its_icon_and_phrase_for_gemini_and_opencode() {
        let click =
            json!({"action": "click", "target": {"app": "Notepad"}, "coordinate": [10, 20]});
        // Gemini names it by title, OpenCode by `seq_computer`, both with the arguments.
        for (title, name) in [
            ("computer (seq MCP Server)", None),
            ("seq_computer", Some("seq_computer")),
            ("Click", Some("computer")),
        ] {
            let mut m = Mapper::default();
            let got = step(m.map(&call(title, name, Some(click.clone()))));
            assert_eq!(got.0, StepKind::Computer, "{title}");
            assert_eq!(got.1, "Clicked in Notepad", "{title}");
        }
        // Arguments alone are enough (an agent that titles the call with them).
        let mut m = Mapper::default();
        let got = step(m.map(&call(&click.to_string(), None, None)));
        assert_eq!(got.0, StepKind::Computer);
        // The later update of the same call keeps the icon and the phrase.
        let mut m = Mapper::default();
        m.map(&call(
            "computer (seq MCP Server)",
            None,
            Some(click.clone()),
        ));
        let done = SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
            "t1",
            ToolCallUpdateFields::new().status(ToolCallStatus::Completed),
        ));
        let got = step(m.map(&done));
        assert_eq!(
            (got.0, got.1.as_str()),
            (StepKind::Computer, "Clicked in Notepad")
        );
        // The call announced bare, the arguments arriving with the update.
        let mut m = Mapper::default();
        step(m.map(&call("computer (seq MCP Server)", None, None)));
        let mut f = ToolCallUpdateFields::new().status(ToolCallStatus::InProgress);
        f.raw_input = Some(json!({"action": "type", "text": "hi", "target": {"app": "Notepad"}}));
        let got = step(m.map(&SessionUpdate::ToolCallUpdate(ToolCallUpdate::new("t1", f))));
        assert_eq!(
            (got.0, got.1.as_str()),
            (StepKind::Computer, "Typed in Notepad")
        );
    }

    /// Nov 20: Devin titles a call once ("Read file") and sends its updates with no title, so the run log kept every
    /// update and result as the bare call id. An update without a title keeps the call's own title.
    #[test]
    fn an_untitled_update_keeps_the_calls_title() {
        let mut m = Mapper::default();
        step(m.map(&call("Read file", None, None)));
        let done = SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
            "t1",
            ToolCallUpdateFields::new().status(ToolCallStatus::Completed),
        ));
        assert_eq!(step(m.map(&done)).1, "Read file");
        // Control: a call never announced still falls back to its id.
        let other = SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
            "t9",
            ToolCallUpdateFields::new().status(ToolCallStatus::Completed),
        ));
        // A bare unknown call still has words; the internal id never becomes the visible row.
        assert_eq!(step(m.map(&other)).1, "Used a tool");
    }

    /// The account's record of an ACP agent's own servers: Nova's (`seq`, the spec's) never in it; a sign-in wait reads
    /// `needs-auth` until a later step uses the server; an update that changes nothing reports nothing.
    #[test]
    fn the_agents_own_servers_become_its_record() {
        let mut own = OwnServers::new(["browser".to_string()]);
        let call = |title: &str| SessionUpdate::ToolCall(ToolCall::new("t", title));
        let names = |r: Option<Vec<sequence_core::connectors::BroughtServer>>| {
            r.map(|r| {
                r.into_iter()
                    .map(|b| format!("{}={}", b.name, b.status))
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(names(own.note(&call("Called memory from seq"))), None);
        assert_eq!(names(own.note(&call("Listed MCP tools for browser"))), None);
        assert_eq!(names(own.note(&call("Read file"))), None);
        assert_eq!(
            names(own.note(&call("Waiting for auth for higgsfield"))),
            Some(vec!["higgsfield=needs-auth".to_string()])
        );
        assert_eq!(
            names(own.note(&call("Listed MCP tools for notion"))),
            Some(vec![
                "higgsfield=needs-auth".to_string(),
                "notion=connected".to_string()
            ])
        );
        assert_eq!(names(own.note(&call("Called search from notion"))), None);
        assert_eq!(
            names(own.note(&call("Called generate from higgsfield"))),
            Some(vec![
                "higgsfield=connected".to_string(),
                "notion=connected".to_string()
            ])
        );
    }

    /// Nov 20: Devin brought the account's own connectors into a Pilot run (Notion, Higgsfield, which hung waiting for a
    /// sign-in). Its step titles name the server; the run reads them so the report can say so. Titles copied from the run.
    #[test]
    fn a_step_title_names_the_server_it_used() {
        for (title, want) in [
            ("Called memory from seq", Some(("seq", false))),
            ("Calling thread from seq", Some(("seq", false))),
            ("Listed MCP tools for notion", Some(("notion", false))),
            (
                "Failed to list MCP tools for higgsfield",
                Some(("higgsfield", false)),
            ),
            (
                "Connecting to github-mcp-server...",
                Some(("github-mcp-server", false)),
            ),
            (
                "Waiting for auth for higgsfield",
                Some(("higgsfield", true)),
            ),
            // Controls: the agent's own tools name no server.
            ("Ran grep", None),
            ("Read file", None),
            ("Listed MCP tools", None),
            ("Ran ls, find", None),
        ] {
            let got = step_server(title);
            assert_eq!(got.as_ref().map(|(s, w)| (s.as_str(), *w)), want, "{title}");
        }
    }

    /// Antigravity's ACP stream names Sequence's own MCP tools by their raw wire name and sends several updates for
    /// one call. Every update carries the call id, reads as clean English, and never shows the internal call id.
    #[test]
    fn antigravity_mcp_steps_have_stable_ids_and_clean_english() {
        let mut m = Mapper::default();
        let mut t = ToolCall::new("call_13724465920472984", "Run mcp_seq_memory_query");
        t.name = Some("mcp_seq_memory_query".into());
        t.raw_input = Some(json!({"query": "tree"}));
        let first = m.map(&SessionUpdate::ToolCall(t));
        let mut f = ToolCallUpdateFields::new().status(ToolCallStatus::InProgress);
        f.raw_input = Some(json!({"query": "tree"}));
        let middle = m.map(&SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
            "call_13724465920472984",
            f,
        )));
        let done = m.map(&SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
            "call_13724465920472984",
            ToolCallUpdateFields::new().status(ToolCallStatus::Completed),
        )));
        for ev in [first, middle, done] {
            let Some(AgentEvent::Step {
                id, label, target, ..
            }) = ev
            else {
                panic!("not a step: {ev:?}")
            };
            assert_eq!(id.as_deref(), Some("call_13724465920472984"));
            assert_eq!(label, "Looked up memory");
            assert_eq!(target, "tree");
            assert!(
                !target.contains("call_"),
                "target leaks the internal id: {target}"
            );
        }

        let mut m = Mapper::default();
        let mut t = ToolCall::new("call_child", "Run mcp_seq_thread_child");
        t.name = Some("mcp_seq_thread_child".into());
        t.raw_input = Some(json!({"goal": "draw a tree"}));
        let got = step(m.map(&SessionUpdate::ToolCall(t)));
        assert_eq!(got.1, "Opened a sub-thread");
        assert_eq!(got.2, "draw a tree");
        assert!(
            !got.2.contains("call_"),
            "target leaks the internal id: {}",
            got.2
        );

        let mut m = Mapper::default();
        let mut inbox = ToolCall::new("ca", "mcp__seq__inbox");
        inbox.name = Some("mcp__seq__inbox".into());
        inbox.raw_input = Some(json!({}));
        let inbox_step = step(m.map(&SessionUpdate::ToolCall(inbox)));
        assert_eq!(inbox_step.1, "Checked inbox");
        assert_eq!(inbox_step.2, "");

        let mut mem = ToolCall::new("cb", "mcp__seq__memory");
        mem.name = Some("mcp__seq__memory".into());
        mem.raw_input = Some(json!({"action": "write", "key": "conform"}));
        let mem_start = step(m.map(&SessionUpdate::ToolCall(mem)));
        assert_eq!(
            (mem_start.1.as_str(), mem_start.2.as_str()),
            ("Remembered", "conform")
        );
        let mem_done = step(
            m.map(&SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
                "cb",
                ToolCallUpdateFields::new()
                    .title("mcp__seq__memory")
                    .status(ToolCallStatus::Completed),
            ))),
        );
        assert_eq!(
            (mem_done.1.as_str(), mem_done.2.as_str()),
            ("Remembered", "conform")
        );
    }

    #[test]
    fn other_tools_named_computer_and_the_other_harness_tools_are_unchanged() {
        let mut m = Mapper::default();
        // Another server's `computer`, with no arguments of ours and no seq: a plain tool.
        let got = step(m.map(&call(
            "computer (other MCP Server)",
            None,
            Some(json!({"q": 1})),
        )));
        assert_eq!(got.0, StepKind::Tool);
        assert_eq!(got.1, "computer (other MCP Server)");
        // An action word without any of the computer tool's arguments is not enough.
        let got = step(m.map(&call("Run", None, Some(json!({"action": "click"})))));
        assert_eq!(got.0, StepKind::Tool);
        // The harness show tool is still "Showed ..." as a tool.
        let got = step(m.map(&call(
            "show (seq MCP Server)",
            None,
            Some(json!({"kind": "links", "data": {"title": "Docs"}})),
        )));
        assert_eq!((got.0, got.1.as_str()), (StepKind::Tool, "Showed links"));
    }
    /// Antigravity can announce a call bare and send its title only in a later update with no status.
    /// The row takes the late title, never a blank or the internal call id; empty thought chunks make no event.
    #[test]
    fn a_late_title_names_a_bare_call_and_empty_thoughts_are_dropped() {
        let mut m = Mapper::default();
        let bare = step(m.map(&call("", None, None)));
        assert_eq!(bare.1, "Used a tool");
        let mut f = ToolCallUpdateFields::new().title("Run mcp_seq_settings_read");
        f.raw_input = Some(json!({}));
        let late = step(m.map(&SessionUpdate::ToolCallUpdate(ToolCallUpdate::new("t1", f))));
        assert_eq!(late.1, "Read the settings");
        let done = step(m.map(&SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
            "t1",
            ToolCallUpdateFields::new().status(ToolCallStatus::Completed),
        ))));
        assert_eq!(done.1, "Read the settings");
        for empty in ["", "  \n "] {
            assert!(m
                .map(&SessionUpdate::AgentThoughtChunk(ContentChunk::new(
                    ContentBlock::Text(TextContent::new(empty),)
                )))
                .is_none());
        }

        // A title alone never proves a seq call: a title spelled like a name a read only run trusts is only an action.
        assert_eq!(
            permission_tool("Run mcp_seq_thread_child", "other", None, false, &json!({})),
            "action"
        );
        assert_eq!(
            permission_tool(
                "Run mcp_seq_browser_click",
                "other",
                None,
                false,
                &json!({})
            ),
            "action"
        );
        assert_eq!(
            permission_tool("deploy the site", "other", None, false, &json!({})),
            "deploy the site"
        );
        assert_eq!(
            permission_tool("", "other", None, false, &json!({})),
            "action"
        );
        assert_ne!(
            permission_tool("", "other", None, false, &json!({})),
            "other"
        );
    }

    /// A read only run trusts the harness's own tools and a connector call the app stamped. An ACP title is free text,
    /// so a bare word never takes one of those names: a typed kind wins over a title that is a harness tool's bare name,
    /// and a title spelled like the harness or the connector ask with no harness tool behind it is only an action.
    /// Controls: an untyped ask titled with a harness tool keeps its name, and so does a typed one whose title names the
    /// harness server (`two_calls_pending_at_once_answered_in_reverse` keeps the call's Sequence identity over its kind).
    #[test]
    fn an_acp_title_never_takes_a_name_a_read_only_run_trusts() {
        for (title, kind) in [
            ("delegate", "execute"),
            ("Run worktree", "execute"),
            ("show", "edit"),
        ] {
            assert_eq!(
                permission_tool(title, kind, None, false, &json!({})),
                kind,
                "{title}"
            );
        }
        for free in ["mcp__seq__anything", "connector", " connector "] {
            assert_eq!(
                permission_tool(free, "other", None, false, &json!({})),
                "action",
                "{free}"
            );
            assert_eq!(
                permission_tool(free, "", None, false, &json!({})),
                "action",
                "{free}"
            );
        }
        // Without a call bound to the seq server the title stays the name: an untyped ask titled `delegate` is the
        // ordinary tool `delegate` (a read only run refuses it), and a write titled `mcp__seq__inbox` is judged by
        // its `delete` kind — the spoof the prefix trust used to let through.
        assert_eq!(
            permission_tool("delegate", "other", None, false, &json!({})),
            "delegate"
        );
        assert_eq!(
            permission_tool("mcp__seq__inbox", "delete", None, false, &json!({})),
            "delete"
        );
        // A call the session bound to the seq server does name one — the name the call reported, whatever the title
        // or kind say — and a call bound anywhere else maps nothing.
        let bound = sequence_core::StepTool::new("seq", "inbox");
        assert_eq!(
            permission_tool("delete a file", "delete", bound.as_ref(), false, &json!({})),
            "mcp__seq__inbox"
        );
        assert_eq!(
            permission_tool("inbox", "other", bound.as_ref(), false, &json!({})),
            "mcp__seq__inbox"
        );
        let other = sequence_core::StepTool::new("other_server", "inbox");
        assert_eq!(
            permission_tool(
                "mcp__seq__inbox",
                "delete",
                other.as_ref(),
                false,
                &json!({})
            ),
            "delete"
        );
    }

    /// On a read only run the `name` a call reported is judged by the allow-list first: a seq-named ask on a call
    /// `seq_call_read` serves keeps its name unless the kind claims a write (`other` or no kind claims nothing —
    /// the bound name is the call itself). A write kind on an allowed read is judged as the write it claims, a
    /// name the allow-list does not serve keeps the name and the refusal it carries — never reclassified by a
    /// kind — and an unbound, untyped ask is only an action whatever its title spells.
    #[test]
    fn a_read_only_runs_acp_ask_needs_a_read_kind_on_an_allowed_seq_call() {
        let bound = sequence_core::StepTool::new("seq", "inbox");
        let no_args = json!({});
        // The name the call reported plus a read kind on a call the run may make: the seq name stands.
        assert_eq!(
            permission_tool("check the inbox", "read", bound.as_ref(), true, &no_args),
            "mcp__seq__inbox"
        );
        assert_eq!(
            permission_tool("look", "search", bound.as_ref(), true, &no_args),
            "mcp__seq__inbox"
        );
        // A write kind refuses, whatever the name or title say: judged as the write it claims.
        assert_eq!(
            permission_tool("read the inbox", "delete", bound.as_ref(), true, &no_args),
            "delete"
        );
        assert_eq!(
            permission_tool("read the inbox", "execute", bound.as_ref(), true, &no_args),
            "execute"
        );
        // An untyped kind claims nothing against a bound call the run may make: `other` is a display
        // hint, never a tool's name, so the name the call reported stands — a Pilot DM's delegate ask
        // comes this way, and the allow-list already judged the call.
        assert_eq!(
            permission_tool("read the inbox", "other", bound.as_ref(), true, &no_args),
            "mcp__seq__inbox"
        );
        assert_eq!(
            permission_tool("read the inbox", "", bound.as_ref(), true, &no_args),
            "mcp__seq__inbox"
        );
        let delegate = sequence_core::StepTool::new("seq", "delegate");
        for kind in ["other", ""] {
            assert_eq!(
                permission_tool(
                    "start a thread",
                    kind,
                    delegate.as_ref(),
                    true,
                    &json!({"title": "t", "prompt": "p"})
                ),
                "mcp__seq__delegate",
                "{kind}"
            );
        }
        // A call the allow-list does not serve keeps its seq name — refused outright by the allow-list,
        // never reclassified by a kind (a read kind once took "read" and got approved).
        let write = sequence_core::StepTool::new("seq", "tickets_create");
        for kind in ["read", "other", ""] {
            assert_eq!(
                permission_tool("file a ticket", kind, write.as_ref(), true, &no_args),
                "mcp__seq__tickets_create",
                "{kind}"
            );
        }
        let memory = sequence_core::StepTool::new("seq", "memory");
        assert_eq!(
            permission_tool(
                "make a note",
                "read",
                memory.as_ref(),
                true,
                &json!({"action": "write", "scope": "agent", "key": "k", "body": "b"})
            ),
            "mcp__seq__memory"
        );
        assert_eq!(
            permission_tool(
                "find a note",
                "read",
                memory.as_ref(),
                true,
                &json!({"action": "search", "query": "q"})
            ),
            "mcp__seq__memory"
        );
        // An untyped, unbound ask is only an action on a read only run — a title can prove nothing, not even a
        // title that is itself a read word or a seq read's name.
        for title in ["read", "search", "inbox", "mcp__seq__inbox", "delegate"] {
            for kind in ["other", ""] {
                assert_eq!(
                    permission_tool(title, kind, None, true, &no_args),
                    "action",
                    "{title} kind={kind}"
                );
            }
        }
        // Typed, unbound asks keep their kind: a read kind is a read, a write kind a write.
        assert_eq!(
            permission_tool("the file", "read", None, true, &no_args),
            "read"
        );
        assert_eq!(
            permission_tool("deploy it", "execute", None, true, &no_args),
            "execute"
        );
        // Control: a writable run takes the reported name as before.
        assert_eq!(
            permission_tool("read the inbox", "delete", bound.as_ref(), false, &no_args),
            "mcp__seq__inbox"
        );
    }

    /// An ACP agent says how full its context is with a `usage_update` (tokens in context, the window's size), and that
    /// is all it says: no token totals for the turn, and a cost that is the whole session's so far, not this turn's.
    /// So the event carries the context alone. A size of 0 stays 0, which the store and the view take as no figure.
    #[test]
    fn a_usage_update_says_how_full_the_context_is_and_nothing_else() {
        use agent_client_protocol::schema::v1::{Cost, UsageUpdate};
        let context = |u: UsageUpdate| match map_update(&SessionUpdate::UsageUpdate(u)) {
            Some(AgentEvent::Usage {
                input_tokens,
                output_tokens,
                cache_read_tokens,
                cache_creation_tokens,
                reasoning_tokens,
                context_tokens,
                context_window,
                cost_micro_usd,
            }) => {
                let totals = [
                    input_tokens,
                    output_tokens,
                    cache_read_tokens,
                    cache_creation_tokens,
                    reasoning_tokens,
                ];
                assert_eq!(totals, [0; 5], "no totals for the turn");
                assert_eq!(
                    cost_micro_usd, None,
                    "a session's running cost is not the turn's"
                );
                (context_tokens, context_window)
            }
            other => panic!("not a usage event: {other:?}"),
        };
        assert_eq!(
            context(UsageUpdate::new(41_000, 200_000)),
            (41_000, 200_000)
        );
        assert_eq!(
            context(UsageUpdate::new(53_000, 200_000).cost(Cost::new(0.045, "USD"))),
            (53_000, 200_000)
        );
        assert_eq!(
            context(UsageUpdate::new(41_000, 0)),
            (41_000, 0),
            "no window: never a guess"
        );
    }

    /// One `session/update` as the agent writes it on the wire.
    fn up(v: serde_json::Value) -> SessionUpdate {
        serde_json::from_value(v).expect("an ACP session update")
    }

    type Row = (
        StepKind,
        String,
        String,
        sequence_core::StepStatus,
        Option<String>,
        Option<u32>,
        Option<u32>,
        Option<String>,
    );
    fn rows(evs: &[AgentEvent]) -> Vec<Row> {
        evs.iter()
            .map(|e| match e {
                AgentEvent::Step {
                    kind,
                    label,
                    target,
                    status,
                    id,
                    added,
                    removed,
                    patch,
                    ..
                } => (
                    *kind,
                    label.clone(),
                    target.clone(),
                    *status,
                    id.clone(),
                    *added,
                    *removed,
                    patch.clone(),
                ),
                other => panic!("not a step: {other:?}"),
            })
            .collect()
    }

    /// Dropped before: an ACP agent's `plan` is the same to-do list Claude's TodoWrite and Codex's plan make, replaced
    /// whole, an empty entry left out.
    #[test]
    fn an_acp_plan_is_the_agents_to_do_list() {
        use sequence_core::event::{PlanItem, PlanStatus};
        let mut m = Mapper::default();
        let got = m.events(
            "s1",
            &up(json!({"sessionUpdate": "plan", "entries": [
                {"content": "Read the form", "priority": "high", "status": "completed"},
                {"content": "Fix the label", "priority": "medium", "status": "in_progress"},
                {"content": "Run the tests", "priority": "low", "status": "pending"},
                {"content": "  ", "priority": "low", "status": "pending"}
            ]})),
        );
        let item = |text: &str, status| PlanItem {
            text: text.into(),
            status,
        };
        assert_eq!(
            got,
            vec![AgentEvent::Plan {
                items: vec![
                    item("Read the form", PlanStatus::Done),
                    item("Fix the label", PlanStatus::Active),
                    item("Run the tests", PlanStatus::Pending),
                ]
            }]
        );
    }

    /// Dropped before: a tool call's `diff` content is an edit step per file with its counts and patch, as Codex's file
    /// changes are. The first file keeps the call's id, so the call's row becomes the edit; a later status alone settles
    /// the same edits.
    #[test]
    fn a_diff_in_a_tool_call_is_an_edit_step_with_its_patch() {
        use sequence_core::StepStatus::{Done, Running};
        let mut m = Mapper::default();
        m.events(
            "s1",
            &up(json!({"sessionUpdate": "tool_call", "toolCallId": "e1", "title": "Edit src/main.rs", "kind": "edit", "status": "pending"})),
        );
        let got = m.events(
            "s1",
            &up(json!({"sessionUpdate": "tool_call_update", "toolCallId": "e1", "status": "in_progress", "content": [
                {"type": "diff", "path": "/w/src/main.rs", "oldText": "fn main() {\n    println!(\"one\");\n}\n", "newText": "fn main() {\n    println!(\"two\");\n}\n"},
                {"type": "diff", "path": "/w/src/new.ts", "oldText": null, "newText": "export const a = 1\n"}
            ]})),
        );
        let want = |status| -> Vec<Row> {
            vec![
                (
                    StepKind::Edit,
                    "Edited".into(),
                    "/w/src/main.rs".into(),
                    status,
                    Some("e1".into()),
                    Some(1),
                    Some(1),
                    Some(
                        " fn main() {\n-    println!(\"one\");\n+    println!(\"two\");\n }\n"
                            .into(),
                    ),
                ),
                (
                    StepKind::Edit,
                    "Wrote".into(),
                    "/w/src/new.ts".into(),
                    status,
                    Some("e1:/w/src/new.ts".into()),
                    Some(1),
                    Some(0),
                    Some("+export const a = 1\n".into()),
                ),
            ]
        };
        assert_eq!(rows(&got), want(Running));
        let done = m.events(
            "s1",
            &up(json!({"sessionUpdate": "tool_call_update", "toolCallId": "e1", "status": "completed"})),
        );
        assert_eq!(
            rows(&done),
            want(Done),
            "the status alone settles the edits"
        );
        // Control: a call with no diff stays the tool step it was.
        let plain = m.events(
            "s1",
            &up(json!({"sessionUpdate": "tool_call", "toolCallId": "r1", "title": "Read README.md", "kind": "read", "status": "completed"})),
        );
        let plain = rows(&plain);
        assert_eq!(
            (plain[0].0, plain[0].1.as_str(), plain[0].5, &plain[0].7),
            (StepKind::Tool, "Read README.md", None, &None)
        );
    }

    /// Dropped before: a command's output (the text of its call's content) is kept on its step as Codex's is, its hash
    /// for the proof record, and a failed one says why. A call of kind `execute`, or one showing a terminal, is a
    /// command. A terminal is the client's, and Nova offers none, so no output is made up for it.
    #[test]
    fn acp_call_reuse_never_inherits_input_or_output() {
        let mut m = Mapper::default();
        let start = up(
            json!({"sessionUpdate":"tool_call","toolCallId":"x","title":"Run","kind":"execute","rawInput":{"command":"echo hello"},"content":[{"type":"content","content":{"type":"text","text":"hello"}}]}),
        );
        let next = up(
            json!({"sessionUpdate":"tool_call","toolCallId":"x","title":"Lookup","status":"pending"}),
        );
        let done =
            up(json!({"sessionUpdate":"tool_call_update","toolCallId":"x","status":"completed"}));
        m.events("a", &start);
        assert!(m.recall("a", "x").1.is_some());
        assert_eq!(m.recall("b", "x"), (None, None, None));
        for session in ["a", "b"] {
            let rows = m.events(session, &next);
            assert_eq!(m.recall(session, "x").1, None);
            assert!(matches!(
                rows.as_slice(),
                [AgentEvent::Step { output: None, .. }]
            ));
            assert!(!m.commands.contains("x"));
            m.events(session, &start);
        }
        m.events("b", &done);
        assert_eq!(m.recall("b", "x"), (None, None, None));
        assert!(m.calls.is_empty() && m.commands.is_empty());
        m.events("a", &start);
        let rows = m.events("c", &done);
        assert!(matches!(
            rows.as_slice(),
            [AgentEvent::Step { output: None, .. }]
        ));
    }

    #[test]
    fn acp_status_burst_preserves_proof_and_replacement_clears_it() {
        let mut m = Mapper::default();
        let text = "x".repeat(128 * 1024);
        let hash = sequence_core::proof::sha256_hex(text.as_bytes());
        let start = up(
            json!({"sessionUpdate":"tool_call","toolCallId":"x","title":"Lookup","content":[{"type":"content","content":{"type":"text","text":text}}]}),
        );
        m.events("a", &start);
        let tick =
            up(json!({"sessionUpdate":"tool_call_update","toolCallId":"x","status":"in_progress"}));
        let start = std::time::Instant::now();
        for _ in 0..64 {
            let events = m.events("a", &tick);
            assert!(
                matches!(events.as_slice(), [AgentEvent::Step {output:Some(out),output_hash:Some(h),output_bytes:Some(131072),..}] if h == &hash && out.len() <= sequence_core::proof::OUTPUT_MAX)
            );
        }
        eprintln!("ACP 64 status updates for 128 KiB in {:?}", start.elapsed());
        let empty = up(
            json!({"sessionUpdate":"tool_call_update","toolCallId":"x","content":[],"status":"completed"}),
        );
        assert!(matches!(
            m.events("a", &empty).as_slice(),
            [AgentEvent::Step {
                output: None,
                output_hash: None,
                output_bytes: None,
                ..
            }]
        ));
    }

    #[test]
    fn a_commands_output_is_kept_on_its_step() {
        let mut m = Mapper::default();
        let start = m.events(
            "s1",
            &up(json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "cargo test", "kind": "execute", "status": "in_progress"})),
        );
        assert_eq!(
            rows(&start)[0].0,
            StepKind::Term,
            "a command is a term step"
        );
        let out = "Exit code 101\nerror: test failed, to rerun pass `--lib`\n";
        let done = m.events(
            "s1",
            &up(json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "failed", "content": [
                {"type": "content", "content": {"type": "text", "text": out}}
            ]})),
        );
        let [AgentEvent::Step {
            kind,
            label,
            status,
            id,
            detail,
            output,
            output_hash,
            output_bytes,
            ..
        }] = done.as_slice()
        else {
            panic!("one step: {done:?}")
        };
        assert_eq!(
            (*kind, label.as_str(), *status, id.as_deref()),
            (
                StepKind::Term,
                "cargo test",
                sequence_core::StepStatus::Failed,
                Some("c1")
            )
        );
        assert_eq!(output.as_deref(), Some(out));
        assert_eq!(
            output_hash.as_deref(),
            Some(sequence_core::proof::sha256_hex(out.as_bytes()).as_str())
        );
        assert_eq!(*output_bytes, Some(out.len() as u64));
        assert_eq!(
            detail.as_deref(),
            Some("error: test failed, to rerun pass `--lib`")
        );

        let term = m.events(
            "s1",
            &up(json!({"sessionUpdate": "tool_call", "toolCallId": "c2", "title": "npm run dev", "kind": "other", "status": "in_progress",
                "content": [{"type": "terminal", "terminalId": "term-1"}]})),
        );
        let [AgentEvent::Step {
            kind,
            output,
            output_hash,
            ..
        }] = term.as_slice()
        else {
            panic!("one step: {term:?}")
        };
        assert_eq!(*kind, StepKind::Term, "a terminal is a command's");
        assert_eq!((output, output_hash), (&None, &None), "never made up");
    }

    /// Dropped before: the agent's own slash commands, the whole list on every update, each with its argument's hint.
    #[test]
    fn available_commands_are_the_agents_slash_list() {
        use sequence_core::AgentCommand;
        let mut m = Mapper::default();
        let got = m.events(
            "s1",
            &up(json!({"sessionUpdate": "available_commands_update", "availableCommands": [
                {"name": "review", "description": "Review the branch"},
                {"name": "search", "description": "Search the web", "input": {"hint": "query to search for"}}
            ]})),
        );
        assert_eq!(
            got,
            vec![AgentEvent::Commands {
                commands: vec![
                    AgentCommand {
                        name: "review".into(),
                        description: "Review the branch".into(),
                        hint: None,
                    },
                    AgentCommand {
                        name: "search".into(),
                        description: "Search the web".into(),
                        hint: Some("query to search for".into()),
                    },
                ]
            }]
        );
    }

    /// Dropped before: the agent's mode (`current_mode_update`, or a `mode` config option) and a model it switched to
    /// (a `model` config option) reach the picker: the model as the session event that names it at start.
    #[test]
    fn a_mode_or_model_change_reaches_the_picker() {
        let mut m = Mapper::default();
        assert_eq!(
            m.events(
                "s1",
                &up(json!({"sessionUpdate": "current_mode_update", "currentModeId": "architect"}))
            ),
            vec![AgentEvent::Mode {
                mode: "architect".into(),
                name: None,
            }]
        );
        let got = m.events(
            "s1",
            &up(json!({"sessionUpdate": "config_option_update", "configOptions": [
                {"id": "model", "name": "Model", "type": "select", "category": "model", "currentValue": "swe-2.1",
                 "options": [{"value": "swe-1.5", "name": "SWE-1.5"}, {"value": "swe-2.1", "name": "SWE-2.1"}]},
                {"id": "mode", "name": "Mode", "type": "select", "category": "mode", "currentValue": "code",
                 "options": [{"value": "ask", "name": "Ask"}, {"value": "code", "name": "Code"}]},
                {"id": "reasoning", "name": "Thinking", "type": "select", "category": "thought_level", "currentValue": "high",
                 "options": [{"value": "low", "name": "Low"}, {"value": "high", "name": "High"}]}
            ]})),
        );
        assert_eq!(
            got,
            vec![
                AgentEvent::Session {
                    session_id: "s1".into(),
                    model: "SWE-2.1".into()
                },
                // Changed contract: the mode select's option names the mode, so the chip reads the agent's word.
                AgentEvent::Mode {
                    mode: "code".into(),
                    name: Some("Code".into()),
                },
            ]
        );
    }

    /// The modes a session's answer lists name its later mode updates; the answer's current mode is the first `mode`
    /// event. An id the session did not list has no name (never a made-up one).
    #[test]
    fn a_mode_update_carries_the_name_the_session_listed() {
        let state: agent_client_protocol::schema::v1::SessionModeState =
            serde_json::from_value(json!({
                "currentModeId": "code",
                "availableModes": [{"id": "ask", "name": "Ask"}, {"id": "code", "name": "Code"}]
            }))
            .unwrap();
        let mut m = Mapper::default();
        assert_eq!(
            m.start_mode(&state),
            AgentEvent::Mode {
                mode: "code".into(),
                name: Some("Code".into()),
            }
        );
        let mode = |m: &mut Mapper, id: &str| {
            m.events(
                "s1",
                &up(json!({"sessionUpdate": "current_mode_update", "currentModeId": id})),
            )
        };
        assert_eq!(
            mode(&mut m, "ask"),
            vec![AgentEvent::Mode {
                mode: "ask".into(),
                name: Some("Ask".into()),
            }]
        );
        assert_eq!(
            mode(&mut m, "yolo"),
            vec![AgentEvent::Mode {
                mode: "yolo".into(),
                name: None,
            }]
        );
    }
}
