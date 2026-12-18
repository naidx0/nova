//! Sequence's own MCP server for a Pilot inside a thread (`seqd mcp thread`, Nova MCP slices 1 to 3): `thread_read`,
//! `thread_post` and `thread_child` over the store (`sequence_core::threadtools`), scoped to the one thread and Pilot
//! its CLI was launched for ([`Scope`], from env; over HTTP from each connection's headers, [`serve_thread_http`]);
//! `memory_query`, `tickets_create` and `goal_set`; `settings_read` and `settings_change` over the person's settings
//! (`sequence_core::settingstools`); `agent_spawn`, `agent_wait` and `approval_ask` with the app. Every
//! write is told to the app over its harness socket, so the open thread draws it at once. The design's `thread.read`
//! names are written with an underscore: the model APIs accept tool names of letters, digits, `_` and `-` only.
use crate::{Caller, Harness};
use rmcp::handler::server::{router::tool::ToolRouter, wrapper::Parameters};
use rmcp::model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig};
use rmcp::{schemars, tool, tool_handler, tool_router, ErrorData as McpError, ServerHandler};
use sequence_core::sync::Mutex;
use sequence_core::threadtools::{Post, Scope, Spawned};
use sequence_core::Store;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

pub use sequence_core::threadtools::{
    ENV_ON_ITS_OWN, ENV_PILOT, ENV_READ_ONLY, ENV_RUN, ENV_SOCKET, ENV_THREAD, MAX_DEPTH, SERVER,
};

/// How long `agent_wait` and `approval_ask` wait by default, and at most (seconds).
pub const WAIT_DEFAULT_S: u64 = 120;
pub const WAIT_MAX_S: u64 = 900;

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ReadArgs {
    /// read after message id (0/omit = start)
    #[serde(default)]
    pub cursor: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct CardArgs {
    /// question|approval|answer|form (omit for plain)
    #[serde(default)]
    pub kind: Option<String>,
    pub title: String,
    #[serde(default)]
    pub body: String,
    /// choices
    #[serde(default)]
    pub options: Vec<String>,
    /// form fields: [{id,label,type:pick|picks|text|toggle,options?}]
    #[serde(default)]
    pub fields: serde_json::Value,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ReactionArgs {
    /// from thread_read
    pub message_id: i64,
    pub emoji: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PostArgs {
    // A message.
    #[serde(default)]
    pub text: Option<String>,
    // Or a card.
    #[serde(default)]
    pub card: Option<CardArgs>,
    // Or an emoji on a message (not in a direct message).
    #[serde(default)]
    pub reaction: Option<ReactionArgs>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ChildArgs {
    /// one-line sub-thread goal
    pub goal: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SpawnArgs {
    /// The task, one paragraph: the subagent's first message in its sub-thread.
    pub task: String,
    /// A Pilot's id (its teammate id); absent: this thread's own agent.
    #[serde(default)]
    #[serde(alias = "captain")]
    pub pilot: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct WaitArgs {
    /// The `handle` agent_spawn returned.
    pub handle: String,
    /// Seconds to wait (default 120, at most 900).
    #[serde(default)]
    pub timeout: Option<u64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct AskArgs {
    // The question, one line.
    pub question: String,
    /// choices (default Approve, Deny)
    #[serde(default)]
    pub options: Vec<String>,
    /// seconds (default 120, max 900)
    #[serde(default)]
    pub timeout: Option<u64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct MemoryArgs {
    // Words to match in this thread's notes.
    pub query: String,
    /// max notes (default 8)
    #[serde(default)]
    pub limit: Option<i64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SettingsArgs {
    /// {key: value} from settings_read; null resets
    pub settings: serde_json::Map<String, Value>,
    /// this workspace only (default Main)
    #[serde(default)]
    pub this_workspace: bool,
    /// seconds (default 120, max 900)
    #[serde(default)]
    pub timeout: Option<u64>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TicketArgs {
    // Title, one line.
    pub title: String,
    // What and why, a few lines.
    #[serde(default)]
    pub body: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct GoalArgs {
    pub title: String,
    #[serde(default)]
    pub steps: Vec<GoalStepArg>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct GoalStepArg {
    pub text: String,
    /// waiting|running|done|failed
    #[serde(default)]
    pub state: Option<String>,
}

/// The workspace contract's block for the run `scope` names ([`ThreadServer::where_block`]), for a host that starts the
/// agent itself and tells it in its own channel (Codex, ACP). `siblings` is [`sequence_core::whereami::where_you_are`]'s:
/// false for the channel a session is given once, true for one that can answer again.
pub fn scope_block(store: &Store, scope: &Scope, siblings: bool) -> Option<String> {
    let mode = if scope.read_only {
        "read only"
    } else if scope.on_its_own {
        "full autonomy"
    } else {
        "asks before acting"
    };
    let ctx = sequence_core::whereami::Context {
        me: &scope.pilot,
        mode: Some(mode),
        runs_on: Some("this computer"),
    };
    sequence_core::whereami::where_you_are(store, scope.thread_id, &ctx, siblings)
}

/// The server: one store, one scope, and the app's harness when the CLI was started by the app.
#[derive(Clone)]
pub struct ThreadServer {
    store: Arc<Mutex<Store>>,
    pub(crate) scope: Scope,
    app: Option<(Arc<dyn Harness>, Caller)>,
    pub(crate) tool_router: ToolRouter<Self>,
}

fn answer(r: Result<Value, String>) -> Result<CallToolResult, McpError> {
    Ok(match r {
        Ok(v) => CallToolResult::success(vec![ContentBlock::text(v.to_string())]),
        Err(e) => CallToolResult::error(vec![ContentBlock::text(e)]),
    })
}

fn bounded(timeout: Option<u64>) -> Duration {
    Duration::from_secs(timeout.unwrap_or(WAIT_DEFAULT_S).clamp(1, WAIT_MAX_S))
}

#[tool_router(router = tool_router)]
impl ThreadServer {
    pub fn new(store: Arc<Mutex<Store>>, scope: Scope) -> Self {
        ThreadServer {
            store,
            scope,
            app: None,
            tool_router: Self::tool_router(),
        }
    }

    /// The app's harness (its socket) and the run this server acts for: writes are told to it, and agents start there.
    pub fn with_app(mut self, harness: Arc<dyn Harness>, caller: Caller) -> Self {
        self.app = Some((harness, caller));
        self
    }

    /// The workspace contract's block for this run: the rules, then the where-you-are card, from the store's state now.
    /// `siblings` is [`scope_block`]'s. `None` when the thread is gone.
    pub fn where_block(&self, siblings: bool) -> Option<String> {
        let store = self.store.lock().ok()?;
        scope_block(&store, &self.scope, siblings)
    }

    /// What the environment notice says about this run ([`sequence_core::whereami::facts`]). `None` when the thread is gone.
    pub fn facts(&self) -> Option<sequence_core::whereami::Facts> {
        let store = self.store.lock().ok()?;
        sequence_core::whereami::facts(&store, self.scope.thread_id, &self.scope.pilot)
    }

    fn newest(&self) -> i64 {
        let s = self.store.lock().unwrap();
        s.thread_max_id(self.scope.thread_id).unwrap_or_default()
    }

    /// Tell the app the rows this call wrote after `before`, so the open thread draws them now (best effort).
    async fn tell(&self, before: i64) {
        let Some((h, caller)) = &self.app else { return };
        let upto = self.newest();
        if upto > before {
            let _ = h
                .thread_changed(caller, self.scope.thread_id, before, upto)
                .await;
        }
    }

    async fn write<T>(&self, f: impl FnOnce(&Store) -> Result<T, String>) -> Result<T, String> {
        let before = self.newest();
        let r = f(&self.store.lock().unwrap());
        self.tell(before).await;
        r
    }

    /// Wait (bounded) for `pick` to find an answer to card `ask`; refused in one line when none comes in time (the card
    /// stays in the thread).
    async fn wait_for<T>(
        &self,
        ask: i64,
        timeout: Option<u64>,
        mut pick: impl FnMut(&Store) -> Result<Option<T>, String>,
    ) -> Result<T, String> {
        let wait = bounded(timeout);
        let timed_out = || {
            format!(
                "No answer within {}s; the card stays in the thread.",
                wait.as_secs()
            )
        };
        let until = tokio::time::Instant::now() + wait;
        if let Some(value) = pick(&self.store.lock().unwrap())? {
            return Ok(value);
        }
        if let Some((app, caller)) = &self.app {
            let wake = app.wait_card(caller, self.scope.thread_id, ask);
            match tokio::time::timeout_at(until, wake).await {
                Ok(Ok(false)) => {}
                Ok(Err(e)) => return Err(e.to_string()),
                // A committed pick can beat its notification to the deadline.
                Ok(Ok(true)) | Err(_) => {
                    return pick(&self.store.lock().unwrap())?.ok_or_else(|| {
                        if tokio::time::Instant::now() >= until {
                            timed_out()
                        } else {
                            "No valid card answer.".into()
                        }
                    });
                }
            }
        }
        // Standalone servers and hosts without notifications can only see external writes.
        let fallback = Duration::from_secs(2).min(wait / 2);
        loop {
            tokio::time::sleep_until(until.min(tokio::time::Instant::now() + fallback)).await;
            // The last interval can contain a committed answer too.
            if let Some(value) = pick(&self.store.lock().unwrap())? {
                return Ok(value);
            }
            if tokio::time::Instant::now() >= until {
                return Err(timed_out());
            }
        }
    }

    /// Tell the app an agent changed the settings, so its Settings pages and theme follow at once (best effort).
    async fn tell_settings(&self, changed: &Value) {
        if let Some((h, caller)) = &self.app {
            let _ = h
                .settings_changed(caller, changed["workspace"].as_str())
                .await;
        }
    }

    #[tool(
        description = "Read thread messages after cursor, members, and handoffs. Returns {thread_id, messages, members, handoffs, cursor}."
    )]
    async fn thread_read(
        &self,
        Parameters(a): Parameters<ReadArgs>,
    ) -> Result<CallToolResult, McpError> {
        let scope = self.scope.clone();
        answer(
            self.write(|s| s.tool_thread_read(&scope, a.cursor.unwrap_or(0)))
                .await,
        )
    }

    #[tool(
        description = "Workspace, place, members, mode, and sessions in this thread. Returns {card}."
    )]
    async fn whereami(&self) -> Result<CallToolResult, McpError> {
        answer(match self.where_block(true) {
            Some(card) => Ok(json!({ "card": card })),
            None => Err("This thread is not in the store.".to_string()),
        })
    }

    #[tool(
        description = "Post one of text, card, or reaction (no reactions in DMs) to this thread. Returns {thread_id, message_id}."
    )]
    async fn thread_post(
        &self,
        Parameters(a): Parameters<PostArgs>,
    ) -> Result<CallToolResult, McpError> {
        let post = match (a.text, a.card, a.reaction) {
            (Some(t), None, None) => Post::Message(t),
            (None, Some(c), None) => Post::Card {
                kind: c.kind.unwrap_or_default(),
                title: c.title,
                body: c.body,
                options: c.options,
                fields: c.fields,
            },
            (None, None, Some(r)) => Post::Reaction {
                message_id: r.message_id,
                emoji: r.emoji,
            },
            _ => return answer(Err("Send exactly one of text, card or reaction.".into())),
        };
        let scope = self.scope.clone();
        answer(self.write(|s| s.tool_thread_post(&scope, post)).await)
    }

    #[tool(
        description = "Open an empty sub-thread (max depth 2; nothing runs, use delegate to start work). Returns {thread_id, parent_id, depth}."
    )]
    async fn thread_child(
        &self,
        Parameters(a): Parameters<ChildArgs>,
    ) -> Result<CallToolResult, McpError> {
        let scope = self.scope.clone();
        answer(self.write(|s| s.tool_thread_child(&scope, &a.goal)).await)
    }

    #[tool(
        description = "Start a subagent on a task in a sub-thread of this thread: a Pilot by id, or this thread's own agent. It joins this thread working. Returns {handle, thread_id, pilot}; pass handle to agent_wait."
    )]
    async fn agent_spawn(
        &self,
        Parameters(a): Parameters<SpawnArgs>,
    ) -> Result<CallToolResult, McpError> {
        answer(self.spawn(a).await)
    }

    #[tool(
        description = "Wait for a subagent agent_spawn started to finish its turn (bounded: timeout seconds, default 120). Returns {status, answer}: its answer card's text."
    )]
    async fn agent_wait(
        &self,
        Parameters(a): Parameters<WaitArgs>,
    ) -> Result<CallToolResult, McpError> {
        let Some((h, caller)) = &self.app else {
            return answer(Err(NO_APP.into()));
        };
        let ms = bounded(a.timeout).as_millis() as u64;
        answer(
            h.await_task(caller, &a.handle, ms)
                .await
                .map(|r| {
                    let r = crate::capped(r);
                    json!({"handle": a.handle, "status": r.status, "answer": r.result})
                })
                .map_err(|e| e.to_string()),
        )
    }

    #[tool(
        description = "Ask the person via approval card (default 120s timeout). Returns {answer}."
    )]
    async fn approval_ask(
        &self,
        Parameters(a): Parameters<AskArgs>,
        context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        let scope = self.scope.clone();
        let asked = self
            .write(|s| s.tool_approval_ask(&scope, &a.question, &a.options))
            .await;
        let asked = match asked {
            Ok(v) => v,
            Err(e) => return answer(Err(e)),
        };
        if !asked["answer"].is_null() {
            return answer(Ok(json!({"answer": asked["answer"], "on_its_own": true})));
        }
        let ask = asked["ask_id"].as_i64().unwrap_or_default();
        let pick = tokio::select! {
            biased;
            _ = context.ct.cancelled() => Err("Request cancelled.".into()),
            result = self.wait_for(ask, a.timeout, |s| {
                s.card_answer_of(scope.thread_id, ask).map_err(|e| e.to_string())
            }) => result,
        };
        answer(pick.map(|pick| json!({"answer": pick})))
    }

    #[tool(
        description = "Read Main and workspace settings and key schema. Returns {main, this_workspace, keys}."
    )]
    async fn settings_read(&self) -> Result<CallToolResult, McpError> {
        let scope = self.scope.clone();
        answer(self.write(|s| s.tool_settings_read(&scope)).await)
    }

    #[tool(
        description = "Change settings (permission, sandbox, daily_spend_limit, tools_enabled require card approval). Returns {changed, values}."
    )]
    async fn settings_change(
        &self,
        Parameters(a): Parameters<SettingsArgs>,
        context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        let scope = self.scope.clone();
        let patch = Value::Object(a.settings);
        let first = self
            .write(|s| s.tool_settings_change(&scope, a.this_workspace, &patch))
            .await;
        let done = match first {
            Ok(v) if v["ask_id"].is_null() => Ok(v),
            Ok(asked) => {
                let ask = asked["ask_id"].as_i64().unwrap_or_default();
                let before = self.newest();
                let r = tokio::select! {
                    biased;
                    _ = context.ct.cancelled() => return answer(Err("Request cancelled.".into())),
                    result = self.wait_for(ask, a.timeout, |s| {
                        // Cancellation may have arrived while acquiring the store lock.
                        if context.ct.is_cancelled() {
                            return Err("Request cancelled.".into());
                        }
                        s.tool_settings_approved(&scope, ask)
                    }) => result,
                }.map_err(|e| format!("{e} Call settings_change again with the same settings to keep waiting on it."));
                self.tell(before).await;
                r
            }
            Err(e) => Err(e),
        };
        if let Ok(v) = &done {
            self.tell_settings(v).await;
        }
        answer(done)
    }

    #[tool(
        description = "Search this thread's memory notes (default limit 8). Returns {rows: [{source, key, text}]}."
    )]
    async fn memory_query(
        &self,
        Parameters(a): Parameters<MemoryArgs>,
    ) -> Result<CallToolResult, McpError> {
        let scope = self.scope.clone();
        let limit = a.limit.unwrap_or(8);
        answer(
            self.write(|s| s.tool_memory_query(&scope, &a.query, limit))
                .await,
        )
    }

    #[tool(description = "Create a ticket card from this thread. Returns {ticket_id}.")]
    async fn tickets_create(
        &self,
        Parameters(a): Parameters<TicketArgs>,
    ) -> Result<CallToolResult, McpError> {
        let scope = self.scope.clone();
        answer(
            self.write(|s| s.tool_tickets_create(&scope, &a.title, &a.body))
                .await,
        )
    }

    #[tool(description = "Set/update thread goal and steps shown above chat.")]
    async fn goal_set(
        &self,
        Parameters(a): Parameters<GoalArgs>,
    ) -> Result<CallToolResult, McpError> {
        let scope = self.scope.clone();
        let steps: Result<Vec<sequence_core::goals::GoalStep>, String> = a
            .steps
            .into_iter()
            .map(|s| {
                serde_json::from_value(serde_json::json!({"text": s.text, "state": s.state.as_deref().unwrap_or("waiting")}))
                    .map_err(|_| "A step's state is waiting, running, done or failed.".to_string())
            })
            .collect();
        answer(match steps {
            Ok(steps) => {
                self.write(|s| s.tool_goal_set(&scope, &a.title, steps))
                    .await
            }
            Err(e) => Err(e),
        })
    }
}

/// `agent_spawn` and `agent_wait` refused when the CLI was not started by the app (no harness socket in its env).
pub const NO_APP: &str =
    "Starting agents needs the Sequence app: this thread's tools run without it.";

impl ThreadServer {
    async fn spawn(&self, a: SpawnArgs) -> Result<Value, String> {
        let task = a.task.trim().to_string();
        if task.is_empty() {
            return Err("A subagent needs a task.".into());
        }
        self.store.lock().unwrap().tool_spawn_check(&self.scope)?;
        let Some((h, caller)) = &self.app else {
            return Err(NO_APP.into());
        };
        let pilot = a.pilot.as_deref().map(str::trim).filter(|c| !c.is_empty());
        let v = h
            .agent_spawn(caller, self.scope.thread_id, &task, pilot)
            .await
            .map_err(|e| e.to_string())?;
        let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        let spawned = Spawned {
            pilot: v
                .get("pilot")
                .or(v.get("captain"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            name: s("name"),
            agent: s("agent"),
            task,
            thread_id: v["thread_id"].as_i64().unwrap_or_default(),
            handle: s("handle"),
        };
        let scope = self.scope.clone();
        self.write(|st| st.note_spawned(&scope, &spawned).map(|_| Value::Null))
            .await?;
        Ok(
            json!({"handle": spawned.handle, "thread_id": spawned.thread_id, "pilot": spawned.pilot, "captain": spawned.pilot}),
        )
    }
}

impl ThreadServer {
    /// Every tool this server answers, before any scope filter ([`crate::served_names`] filters).
    pub fn all_tool_names() -> Vec<String> {
        Self::tool_router()
            .list_all()
            .into_iter()
            .map(|t| t.name.to_string())
            .collect()
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for ThreadServer {
    /// A read-only scope lists the reads alone, as the merged `seq` server lists them ([`crate::THREAD_WRITES`]); a
    /// write call to a hidden tool is still refused by `tool_check` in the store.
    async fn list_tools(
        &self,
        _request: Option<rmcp::model::PaginatedRequestParams>,
        _context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<rmcp::model::ListToolsResult, McpError> {
        Ok(rmcp::model::ListToolsResult::with_all_items(
            self.tool_router
                .list_all()
                .into_iter()
                .filter(|t| {
                    !(self.scope.read_only && crate::THREAD_WRITES.contains(&t.name.as_ref()))
                })
                .collect(),
        ))
    }

    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(SERVER, env!("CARGO_PKG_VERSION")))
            .with_instructions(format!(
                "Sequence thread {}: read it, post into it, open a sub-thread, start a subagent and wait for its answer, ask the person, look up memory, or open a ticket. Each call shows in the thread as one quiet line.",
                self.scope.thread_id
            ))
    }
}

/// Serve the thread tools over stdio until the client closes.
pub async fn serve_thread_stdio(server: ThreadServer) -> std::io::Result<()> {
    use rmcp::ServiceExt;
    let running = server
        .serve(rmcp::transport::stdio())
        .await
        .map_err(std::io::Error::other)?;
    running.waiting().await.map_err(std::io::Error::other)?;
    Ok(())
}

/// The headers that scope one `seqd mcp http` connection: its thread and its Pilot, instead of env.
pub const HEADER_THREAD: &str = "x-sequence-thread";
pub const HEADER_PILOT: &str = "x-sequence-pilot";
/// The header before the rename: still accepted (an older seq-mcp against this daemon).
pub const HEADER_PILOT_LEGACY: &str = "x-sequence-captain";

/// Serve the thread tools over streamable HTTP (`seqd mcp http`, Nova MCP slice 3): one POST endpoint whose body is
/// newline JSON-RPC (initialize, notifications, tool calls) and whose answer is the server's lines for it, newline
/// JSON. Each connection is scoped by its own [`HEADER_THREAD`] and [`HEADER_PILOT`]; one without either, or naming
/// a thread that does not exist, is refused with one JSON error line. No app socket: `agent_spawn` answers [`NO_APP`].
pub async fn serve_thread_http(
    listener: tokio::net::TcpListener,
    store: Arc<Mutex<Store>>,
) -> std::io::Result<()> {
    loop {
        let (conn, _) = listener.accept().await?;
        let store = store.clone();
        tokio::spawn(async move {
            let _ = http_connection(conn, store).await;
        });
    }
}

async fn http_connection(
    conn: tokio::net::TcpStream,
    store: Arc<Mutex<Store>>,
) -> std::io::Result<()> {
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    let (r, mut w) = conn.into_split();
    let mut r = BufReader::new(r);
    let mut line = String::new();
    r.read_line(&mut line).await?;
    let post = line.starts_with("POST ");
    let mut headers = std::collections::HashMap::new();
    loop {
        line.clear();
        if r.read_line(&mut line).await? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut body = vec![0; len.min(4 << 20)];
    r.read_exact(&mut body).await?;
    let (status, out) = match http_scope(post, &headers, &store) {
        Err(e) => ("400 Bad Request", json!({"error": e}).to_string()),
        Ok(scope) => (
            "200 OK",
            http_answer(
                ThreadServer::new(store, scope),
                &String::from_utf8_lossy(&body),
            )
            .await?,
        ),
    };
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        out.len()
    );
    w.write_all(head.as_bytes()).await?;
    w.write_all(out.as_bytes()).await?;
    w.shutdown().await
}

/// The connection's scope from its headers, read as `seqd mcp thread` reads its env; the thread must exist.
fn http_scope(
    post: bool,
    headers: &std::collections::HashMap<String, String>,
    store: &Mutex<Store>,
) -> Result<Scope, String> {
    if !post {
        return Err("POST newline JSON-RPC to this endpoint.".into());
    }
    let scope = Scope::from_env(|k| match k {
        ENV_THREAD => headers.get(HEADER_THREAD).cloned(),
        ENV_PILOT => headers
            .get(HEADER_PILOT)
            .or_else(|| headers.get(HEADER_PILOT_LEGACY))
            .cloned(),
        _ => None,
    })
    .map_err(|_| "Send the X-Sequence-Thread and X-Sequence-Pilot headers.".to_string())?;
    match store.lock().unwrap().thread(scope.thread_id) {
        Ok(Some(_)) => Ok(scope),
        _ => Err(format!("Thread {} does not exist.", scope.thread_id)),
    }
}

/// Runs `body`'s JSON-RPC lines through `server` and returns its lines, once every request in it is answered.
async fn http_answer(server: ThreadServer, body: &str) -> std::io::Result<String> {
    use rmcp::ServiceExt;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let requests = body
        .lines()
        .filter_map(|l| crate::json_from_str::<Value>(l).ok())
        .filter(|v| v.get("method").is_some() && v.get("id").is_some_and(|i| !i.is_null()))
        .count();
    let (mut to_server, server_in) = tokio::io::duplex(1 << 16);
    let (server_out, from_server) = tokio::io::duplex(1 << 16);
    let running = tokio::spawn(async move {
        if let Ok(s) = server.serve((server_in, server_out)).await {
            let _ = s.waiting().await;
        }
    });
    to_server.write_all(body.as_bytes()).await?;
    if !body.ends_with('\n') {
        to_server.write_all(b"\n").await?;
    }
    let mut lines = BufReader::new(from_server).lines();
    let mut out = String::new();
    let until = Duration::from_secs(WAIT_MAX_S + 30);
    let mut answered = 0;
    while answered < requests {
        match tokio::time::timeout(until, lines.next_line()).await {
            Ok(Ok(Some(l))) => {
                if crate::json_from_str::<Value>(&l).is_ok_and(|v| v.get("id").is_some()) {
                    answered += 1;
                }
                out.push_str(&l);
                out.push('\n');
            }
            _ => break,
        }
    }
    running.abort();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Captain -> Pilot rename: a connection from an older seq-mcp sends `x-sequence-captain`; it still scopes the thread.
    #[test]
    fn the_old_captain_header_still_scopes_a_connection() {
        let store = Mutex::new(sequence_core::Store::memory_db().unwrap());
        let tid = store
            .lock()
            .unwrap()
            .create_thread("t", "claude", None)
            .unwrap();
        let mk = |pilot_header: &str| {
            let mut h = std::collections::HashMap::new();
            h.insert(HEADER_THREAD.to_string(), tid.to_string());
            h.insert(pilot_header.to_string(), "mate:ada".to_string());
            h
        };
        assert_eq!(
            http_scope(true, &mk(HEADER_PILOT), &store).unwrap().pilot,
            "mate:ada"
        );
        assert_eq!(
            http_scope(true, &mk(HEADER_PILOT_LEGACY), &store)
                .unwrap()
                .pilot,
            "mate:ada"
        );
        // Negative control: some other header does not scope it.
        assert!(http_scope(true, &mk("x-sequence-other"), &store).is_err());
    }

    /// A harness whose `await_task` is done with a set result.
    #[derive(Default)]
    struct Done {
        result: String,
        card: tokio::sync::Notify,
    }

    #[async_trait::async_trait]
    impl Harness for Done {
        async fn wait_card(&self, _: &Caller, _: i64, _: i64) -> Result<bool, crate::HarnessError> {
            self.card.notified().await;
            Ok(true)
        }

        async fn approve(&self, _: &Caller, _: &str, _: &Value) -> crate::Decision {
            crate::Decision::Deny
        }
        async fn delegate(
            &self,
            _: &Caller,
            _: &crate::DelegateArgs,
        ) -> Result<String, crate::HarnessError> {
            Ok("t".into())
        }
        async fn await_task(
            &self,
            _: &Caller,
            t: &str,
            _: u64,
        ) -> Result<crate::TaskResult, crate::HarnessError> {
            Ok(crate::TaskResult::new(
                t,
                crate::TaskStatus::Done,
                &self.result,
            ))
        }
        async fn memory_read(
            &self,
            _: &Caller,
            _: &str,
            _: u32,
        ) -> Result<Vec<crate::MemoryEntry>, crate::HarnessError> {
            Ok(vec![])
        }
        async fn memory_write(
            &self,
            _: &Caller,
            _: crate::MemoryEntry,
        ) -> Result<(), crate::HarnessError> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn mcp_card_fallback_reads_a_pick_in_the_last_interval() {
        let store = Store::memory_db().unwrap();
        let scope = Scope {
            thread_id: store.create_thread("Test", "claude", None).unwrap(),
            pilot: "claude".into(),
            read_only: false,
            on_its_own: false,
        };
        let thread = scope.thread_id;
        let ask = store.tool_approval_ask(&scope, "Ship?", &[]).unwrap()["ask_id"]
            .as_i64()
            .unwrap();
        let server = ThreadServer::new(Arc::new(Mutex::new(store)), scope);
        let wait = server.wait_for(ask, Some(1), |s| {
            s.card_answer_of(thread, ask).map_err(|e| e.to_string())
        });
        tokio::pin!(wait);
        // wait: commit after the 500 ms fallback check, before the one-second deadline.
        assert!(tokio::time::timeout(Duration::from_millis(750), &mut wait)
            .await
            .is_err());
        server
            .store
            .lock()
            .unwrap()
            .card_answer(thread, ask, "Deny", "me")
            .unwrap();
        assert_eq!(wait.await.unwrap(), "Deny");
    }

    #[tokio::test(start_paused = true)]
    async fn mcp_card_deadline_recovers_a_pick_with_a_late_or_missing_notification() {
        let store = Store::memory_db().unwrap();
        let scope = Scope {
            thread_id: store.create_thread("Test", "claude", None).unwrap(),
            pilot: "claude".into(),
            read_only: false,
            on_its_own: false,
        };
        let thread = scope.thread_id;
        let ask = store.tool_approval_ask(&scope, "Ship?", &[]).unwrap()["ask_id"]
            .as_i64()
            .unwrap();
        let app = Arc::new(Done::default());
        let server = ThreadServer::new(Arc::new(Mutex::new(store)), scope).with_app(
            app.clone(),
            Caller {
                run_id: "r".into(),
                depth: 0,
            },
        );
        let wait = || {
            server.wait_for(ask, Some(1), |s| {
                s.card_answer_of(thread, ask).map_err(|e| e.to_string())
            })
        };
        let (late, missing) = (wait(), wait());
        tokio::pin!(late, missing);
        assert!(futures::poll!(&mut late).is_pending());
        assert!(futures::poll!(&mut missing).is_pending());
        let deadline = tokio::time::Instant::now() + Duration::from_secs(1);
        // Commit before expiry, then deliver just one notification exactly at the deadline.
        tokio::time::advance(Duration::from_millis(750)).await;
        server
            .store
            .lock()
            .unwrap()
            .card_answer(thread, ask, "Deny", "me")
            .unwrap();
        tokio::time::advance(Duration::from_millis(250)).await;
        assert_eq!(tokio::time::Instant::now(), deadline);
        app.card.notify_one();
        let (a, b) = tokio::join!(late, missing);
        assert_eq!((a, b), (Ok("Deny".into()), Ok("Deny".into())));
    }

    #[tokio::test]
    async fn mcp_card_wait_does_not_reread_while_parked() {
        let store = Store::memory_db().unwrap();
        let scope = Scope {
            thread_id: store.create_thread("Test", "claude", None).unwrap(),
            pilot: "claude".into(),
            read_only: false,
            on_its_own: false,
        };
        let server = ThreadServer::new(Arc::new(Mutex::new(store)), scope).with_app(
            Arc::new(Done::default()),
            Caller {
                run_id: "r".into(),
                depth: 0,
            },
        );
        let start = tokio::time::Instant::now();
        let mut reads = Vec::new();
        let wait = server.wait_for(1, Some(1), |_| {
            reads.push(start.elapsed());
            Ok(None::<String>)
        });
        let error = tokio::time::timeout(Duration::from_secs(2), wait)
            .await
            .unwrap()
            .unwrap_err();
        assert!(error.contains("No answer within 1s"), "{error}");
        // One lookup before parking. At expiry SQLite can already hold a pick whose notification is late.
        assert_eq!(reads.len(), 2, "only the initial and deadline lookups");
        assert!(reads[0] < Duration::from_secs(1));
        assert!(reads[1] >= Duration::from_secs(1));
    }

    /// Lane F slice 1: `agent_wait` hands the caller the same capped result `await` returns
    /// (`crate::capped`), not the raw one. The side thread keeps the full text.
    #[tokio::test]
    async fn agent_wait_returns_the_capped_result() {
        let long: String = (1..=600).map(|n| format!("word{n} ")).collect::<String>() + "end";
        let store = sequence_core::Store::memory_db().unwrap();
        let thread_id = store.create_thread("t", "claude", None).unwrap();
        let scope = Scope {
            thread_id,
            pilot: "claude".into(),
            read_only: false,
            on_its_own: false,
        };
        let server = ThreadServer::new(Arc::new(Mutex::new(store)), scope).with_app(
            Arc::new(Done {
                result: long.clone(),
                ..Default::default()
            }),
            Caller {
                run_id: "r".into(),
                depth: 0,
            },
        );
        let r = server
            .agent_wait(Parameters(WaitArgs {
                handle: "h".into(),
                timeout: Some(1),
            }))
            .await
            .unwrap();
        let text = r
            .content
            .first()
            .and_then(|c| c.as_text())
            .unwrap()
            .text
            .clone();
        let v: Value = crate::json_from_str(&text).unwrap();
        assert_eq!(v["status"].as_str().unwrap(), "done");
        assert_eq!(
            v["answer"].as_str().unwrap(),
            sequence_core::runs::concise_result(&long)
        );
        assert_ne!(v["answer"].as_str().unwrap(), long.as_str());
    }

    #[tokio::test]
    async fn pilot_thread_read_refuses_a_live_review() {
        let db = sequence_core::Store::memory_db().unwrap();
        let parent = db.create_thread("Writer", "claude", None).unwrap();
        let run = db
            .create_thread_as("Review", "claude", Some(parent), "review", None)
            .unwrap();
        let db = Arc::new(Mutex::new(db));
        for (thread_id, denied) in [(parent, false), (run, true)] {
            let scope = Scope {
                thread_id,
                pilot: "claude".into(),
                read_only: true,
                on_its_own: false,
            };
            let reply = ThreadServer::new(db.clone(), scope)
                .thread_read(Parameters(ReadArgs { cursor: None }))
                .await
                .unwrap();
            assert_eq!(reply.is_error.unwrap_or(false), denied, "{thread_id}");
        }
    }

    /// Contract change (agents' settings tools): nine tools became eleven with settings_read and settings_change; twelve
    /// with goal_set (genui slice 7a: a Pilot can name the thread's goal).
    #[test]
    fn twelve_tools_with_api_safe_names() {
        let names: Vec<String> = super::ThreadServer::tool_router()
            .list_all()
            .into_iter()
            .map(|t| t.name.to_string())
            .collect();
        assert_eq!(names.len(), 12, "{names:?}");
        for n in [
            "thread_read",
            "thread_post",
            "thread_child",
            "agent_spawn",
            "agent_wait",
            "approval_ask",
            "memory_query",
            "tickets_create",
            "whereami",
            "settings_read",
            "settings_change",
            "goal_set",
        ] {
            assert!(names.iter().any(|x| x == n), "{n} in {names:?}");
        }
        assert!(names.iter().all(|n| n
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')));
    }
}
