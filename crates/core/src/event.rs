//! Event protocol. Every agent CLI line is normalized into one `AgentEvent`.
//! Sequence-native lines (`{"type":"step",...}`) parse directly; Claude Code
//! `stream-json` and Codex `--json` lines go through small adapters; anything
//! else becomes `Raw` so nothing is ever dropped.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepKind {
    Search,
    Read,
    Edit,
    Term,
    Web,
    Think,
    Tool,
    /// Computer use (the harness `computer` tool): drawn with its own icon.
    Computer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum StepStatus {
    Running,
    #[default]
    Done,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PlanStatus {
    #[default]
    Pending,
    Active,
    Done,
}

/// One line of an agent's to-do list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanItem {
    pub text: String,
    #[serde(default)]
    pub status: PlanStatus,
}

/// One of the agent's own slash commands, as it lists them (ACP `available_commands_update`): typed in the composer as
/// `/<name>`, it reaches the agent as written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentCommand {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// What the command's argument is ("query to search for"), when it takes one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// Which of the run's two folders a step worked in, when it is not the project folder. Auto treats the run's scratch
/// folder (the agent CLI's own temp files) as inside bounds like the project folder; the mark keeps the trace honest about
/// where an output came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepArea {
    /// The agent CLI's scratch folder for the run (Claude Code: `<temp>/claude/<project slug>`).
    Scratch,
}

/// The MCP server and tool a step's call went through: `{"server":"seqc_web_search","tool":"firecrawl_search"}`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct StepTool {
    pub server: String,
    pub tool: String,
}

impl StepTool {
    /// A stored or received identity: one this build cannot read is none, and the step stays.
    pub(crate) fn read<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Self>, D::Error> {
        Ok(Value::deserialize(d)
            .ok()
            .and_then(|v| serde_json::from_value(v).ok()))
    }

    /// The longest server or tool name an identity keeps: a longer one is no identity, so a step stays small.
    pub const MAX: usize = 128;

    /// The pair as the agent reported its two parts: each non-empty, without whitespace and at most [`Self::MAX`] bytes;
    /// `None` otherwise.
    pub fn new(server: &str, tool: &str) -> Option<Self> {
        let word =
            |w: &str| !w.is_empty() && w.len() <= Self::MAX && !w.contains(char::is_whitespace);
        (word(server) && word(tool)).then(|| Self {
            server: server.into(),
            tool: tool.into(),
        })
    }

    /// Claude Code's wire name for an MCP tool, `mcp__<server>__<tool>`, read only when it splits one way: exactly one
    /// `__`, and neither part starts or ends with `_` (`mcp__a___x` could be `a_` or `a`). `None` for any other name.
    pub fn of_wire(name: &str) -> Option<Self> {
        let rest = name.strip_prefix("mcp__")?;
        let (server, tool) = rest.split_once("__")?;
        let edge = |w: &str| w.starts_with('_') || w.ends_with('_');
        if tool.contains("__") || edge(server) || edge(tool) {
            return None;
        }
        Self::new(server, tool)
    }
}

/// A step's origin when it touched the run's scratch folder: `{"area":"scratch","path":"<the path it named>"}` on the wire.
/// A step with no `place` worked in the project folder (or touched nothing on disk).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepPlace {
    pub area: StepArea,
    pub path: String,
}

/// Where a tool call worked when it touched `scratch`, the run's scratch folder: the first path the call names (a file
/// field, or an absolute path in its command) that lies under it. Compared by name, `.` and `..` resolved, without the file
/// system; case-insensitively (Windows paths). A path that climbs out of the folder, or a sibling that only shares its
/// prefix, is not under it. `None` for a call that touched nothing there.
pub fn scratch_place(input: &Value, scratch: &std::path::Path) -> Option<StepPlace> {
    let mut bases = vec![path_parts(&scratch.to_string_lossy())?];
    // The folder as the file system names it (Windows short names, `\?\`), when it exists.
    if let Some(real) = std::fs::canonicalize(scratch)
        .ok()
        .and_then(|p| path_parts(&p.to_string_lossy()))
    {
        if !bases.contains(&real) {
            bases.push(real);
        }
    }
    let mut named: Vec<String> = vec![];
    for k in ["file_path", "notebook_path", "path"] {
        named.extend(input.get(k).and_then(Value::as_str).map(String::from));
    }
    if let Some(a) = input.get("paths").and_then(Value::as_array) {
        named.extend(a.iter().filter_map(Value::as_str).map(String::from));
    }
    if let Some(cmd) = input.get("command").and_then(Value::as_str) {
        for word in cmd.split(|c: char| c.is_whitespace() || "\"';|&<>()`".contains(c)) {
            // `--manifest-path=<path>`: the value is the path.
            let word = match word.split_once('=') {
                Some((k, v)) if k.starts_with('-') => v,
                _ => word,
            };
            named.push(word.to_string());
        }
    }
    named.into_iter().find_map(|p| {
        let parts = path_parts(&p)?;
        bases
            .iter()
            .any(|b| parts.starts_with(b))
            .then_some(StepPlace {
                area: StepArea::Scratch,
                path: p,
            })
    })
}

/// An absolute path as lower-case names, `.` and `..` resolved without the file system and the first name `/` for a rooted
/// path (so `tmp/x` is not `/tmp/x`). `None` for a relative path.
fn path_parts(p: &str) -> Option<Vec<String>> {
    let p = p.replace(char::from(0x5c), "/");
    let p = p.strip_prefix("//?/").unwrap_or(&p);
    let b = p.as_bytes();
    let drive = b.len() >= 3 && b[1] == b':' && b[0].is_ascii_alphabetic() && b[2] == b'/';
    if !(drive || p.starts_with('/')) {
        return None;
    }
    let mut out: Vec<String> = vec![];
    for (i, name) in p.split('/').enumerate() {
        match name {
            "" if i == 0 => out.push("/".into()),
            "" | "." => {}
            ".." if out.len() > 1 => {
                out.pop();
            }
            ".." => {}
            n => out.push(n.to_lowercase()),
        }
    }
    Some(out)
}

/// Longest `patch` a step carries; a bigger edit keeps its counts and cuts the text with a marker line.
pub const PATCH_MAX: usize = 6000;

/// Why an exit's process status alone does not describe how the turn ended. Missing reasons are legacy events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExitTermination {
    Unexpected,
    Stopped,
}

/// What a reply's words are to its turn, as the agent declares it: Codex's `agentMessage.phase` (on `item/started`, before
/// its first delta), or Claude's response shape (words in a response that goes on to call a tool are commentary; words in
/// the response that ends the turn are the final answer). A text event without one is undeclared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextPhase {
    /// Narration mid-turn: more work may follow.
    Commentary,
    /// Answer text that stands, though more output or work may follow it.
    PartialAnswer,
    /// The turn's answer.
    FinalAnswer,
    /// An empty item boundary without a new declaration. Never a phase on words.
    End,
}

impl TextPhase {
    /// A phase as the wire names it; anything else (null, a phase a newer agent adds) is undeclared.
    pub fn of_wire(v: &Value) -> Option<Self> {
        serde_json::from_value(v.clone())
            .ok()
            .filter(|p| *p != Self::End)
    }

    /// A stored or received phase: one this build cannot read is undeclared, and the words stay.
    fn read<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Self>, D::Error> {
        Ok(serde_json::from_value(Value::deserialize(d)?).ok())
    }

    /// Whether words of this phase are an answer that stands (`partial_answer` or `final_answer`), not narration.
    pub fn answers(self) -> bool {
        matches!(self, Self::PartialAnswer | Self::FinalAnswer)
    }

    /// Whether words declared `next` continue a reply declared `reply`: unless both are declared and differ. A reply's
    /// phase is the first one its pieces declare, kept past undeclared pieces, so undeclared words never join two phases
    /// (the store, the live run and the page join pieces by this one rule).
    pub fn continues(reply: Option<Self>, next: Option<Self>) -> bool {
        reply.is_none() || next.is_none() || reply == next
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentEvent {
    Session {
        session_id: String,
        #[serde(default)]
        model: String,
    },
    Thinking {
        text: String,
    },
    Step {
        kind: StepKind,
        label: String,
        #[serde(default)]
        target: String,
        #[serde(default)]
        status: StepStatus,
        /// The agent's own id for the tool call (Claude's `tool_use` id, Codex's item id). Its result carries the same one,
        /// so parallel calls of the same command are told apart. `None` when the agent gives none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        added: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        removed: Option<u32>,
        /// The change an edit made, as `-`/`+` prefixed lines (at most [`PATCH_MAX`] bytes), so the
        /// workbench can show a real diff. `None` for every step that is not a file edit.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        patch: Option<String>,
        /// A command's exit code as the agent's stream reports it (Claude `Bash`, Codex `commandExecution`). `None` for a
        /// step that is not a command, or when the stream does not say: never guessed (docs/TRACE.md).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exit_code: Option<i32>,
        /// SHA-256 (lowercase hex) of the whole output the tool returned, as Sequence received it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_hash: Option<String>,
        /// From the call to its result: Claude's own timestamps on the two lines, Codex's `durationMs`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        duration_ms: Option<u64>,
        /// Set when the step touched the run's scratch folder (see [`StepPlace`]); `None` for a step in the project folder.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        place: Option<StepPlace>,
        /// The output itself (at most [`crate::proof::OUTPUT_MAX`] bytes), for this machine's proof store only: it is never
        /// serialized, so it never reaches the page, a peer or the message history.
        #[serde(skip)]
        output: Option<String>,
        /// The size of the whole output before it was cut to `output` (security review of ux-w17, M2), for the proof
        /// record. Never serialized, like `output`.
        #[serde(skip)]
        output_bytes: Option<u64>,
        /// What came of it in a few words, from its whole output as it ended: a command's test counts or how many lines it
        /// printed ([`crate::proof::Outcome`]), and how many lines a read gave. Never a word of the output itself.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        result: Option<String>,
        /// The MCP server and tool the call went through, as the agent's stream names them; `None` for the agent's
        /// own tools, and for a step stored or sent before the field.
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "StepTool::read"
        )]
        tool: Option<StepTool>,
    },
    /// A command that runs, or just ended, printed `size` more bytes: how much, never what. For the window alone: it is
    /// not stored, and another computer is not sent it.
    Output {
        /// The command's step, when the agent names it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        size: u64,
    },
    /// The agent's own to-do list (Claude Code `TodoWrite`), replaced whole on every update.
    Plan {
        items: Vec<PlanItem>,
    },
    /// The agent's own slash commands (ACP `available_commands_update`), replaced whole on every update.
    Commands {
        commands: Vec<AgentCommand>,
    },
    /// The agent's own mode changed, by the id the agent gives it (ACP `current_mode_update`, or a session config
    /// option of category `mode`).
    Mode {
        mode: String,
        /// The mode's name as the agent lists it ("Architect"), when it lists one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    Text {
        delta: String,
        /// The phase the agent declared for the reply these words belong to ([`TextPhase`]); `None` when undeclared. A
        /// piece with no words declares the phase of the words right before it (Claude's shows only once the response
        /// calls a tool or ends the turn).
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "TextPhase::read"
        )]
        phase: Option<TextPhase>,
    },
    /// A tool call is waiting on the human (Allow / Reject / Always allow).
    Approval {
        id: String,
        label: String,
        #[serde(default)]
        tool: String,
        #[serde(default)]
        input: Value,
    },
    ApprovalResolved {
        id: String,
        decision: crate::approval::Decision,
    },
    /// Structured answer UI (GenUI, screen 19; live task card, screen 18). `kind` picks the renderer:
    /// "stats", "table", "sources", "dry_run", "task", "explorer", "chart", "checklist". `data` is the renderer's JSON, stored as-is.
    Widget {
        kind: String,
        #[serde(default)]
        data: serde_json::Value,
    },
    /// Something the agent produced that the artifacts pane can show (file write, HTML output).
    /// `content` may be empty for on-disk files; the harness loads them by `path`.
    Artifact {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        artifact_id: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<i64>,
        #[serde(default)]
        key: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        path: String,
        #[serde(default)]
        kind: String,
        #[serde(default)]
        language: String,
        #[serde(default)]
        content: String,
    },
    Memory {
        scope: String,
        key: String,
        body: String,
    },
    /// A live model-call snapshot, independent of billable usage.
    Context {
        context_tokens: u64,
        context_window: u64,
    },
    Compaction {
        running: bool,
        before: Option<u64>,
        after: Option<u64>,
    },
    /// First measured context after a boundary that did not include a count.
    CompactionReading {
        tokens: u64,
    },
    Usage {
        #[serde(default)]
        input_tokens: u64,
        #[serde(default)]
        output_tokens: u64,
        #[serde(default)]
        cache_read_tokens: u64,
        /// Tokens written to the prompt cache this turn (Claude `cache_creation_input_tokens`): on a first turn this is
        /// nearly the whole prompt.
        #[serde(default)]
        cache_creation_tokens: u64,
        /// Provider-reported reasoning tokens inside `output_tokens` (Codex `reasoningOutputTokens`); 0 when the provider
        /// does not break them out. Never added to output: it is already counted there.
        #[serde(default)]
        reasoning_tokens: u64,
        /// How full the context is now: the last call including output (input, output, cache read and cache write of
        /// Claude's last `usage.iterations` entry). 0 when the agent does not say; the totals above add up every call.
        #[serde(default)]
        context_tokens: u64,
        #[serde(default)]
        context_window: u64,
        /// Local reconciliation only. Each call id maps to input, output, cache writes, cache reads and reasoning.
        /// An empty key marks incomplete counters, so the turn total stays authoritative.
        #[serde(skip)]
        calls: std::collections::BTreeMap<String, [u64; 5]>,
        /// What the provider says the turn cost, in millionths of a US dollar (Claude `result.total_cost_usd`); `None` when it
        /// does not say, never a guess.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cost_micro_usd: Option<u64>,
    },
    Done {
        #[serde(default)]
        summary: String,
    },
    Error {
        message: String,
    },
    /// Non-protocol stdout line, kept verbatim.
    Raw {
        line: String,
    },
    /// The thread moved to a different agent because the previous one hit its usage limit (the
    /// project enabled "Fail over to another agent"). `note` is the one-line text the UI shows.
    Failover {
        from: String,
        to: String,
        note: String,
    },
    /// One hop between agents, stored with the thread and the time (the row's own) for audit and retro counts.
    /// `reason` is `limit`, `rate_limit` or `crash`.
    ProviderSwitch {
        from: String,
        to: String,
        reason: String,
    },
    /// Every agent is out of usage: the thread waits and resumes by itself at `resume_at` (epoch seconds, the earliest
    /// reset). `switch_to` is an agent that could take it now ("Switch now"); absent when none can. One per pause.
    Paused {
        resume_at: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        switch_to: Option<String>,
    },
    /// Emitted by the runner when the child exits.
    Exit {
        code: Option<i32>,
        duration_ms: u64,
        #[serde(default)]
        stderr_tail: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        termination: Option<ExitTermination>,
    },
}

impl AgentEvent {
    /// Parse one stdout line. Never fails: unknown input becomes `Raw`.
    /// Parse one stdout line into events. A Claude `Write` or `Edit` yields a step and an artifact.
    pub fn parse_lines(line: &str) -> Vec<AgentEvent> {
        let ev = Self::parse_line(line);
        let mut out = vec![];
        if let AgentEvent::Step {
            kind: StepKind::Edit,
            target,
            ..
        } = &ev
        {
            if let Ok(v) = crate::json_from_str::<Value>(line.trim()) {
                if let Some(input) = v.pointer("/message/content/0/input") {
                    let content = ["content", "new_string"]
                        .iter()
                        .find_map(|k| input.get(*k).and_then(Value::as_str))
                        .unwrap_or_default();
                    let full = input.get("content").is_some();
                    out.push(crate::artifacts::artifact_event(
                        target,
                        if full { content } else { "" },
                    ));
                }
            }
        }
        out.insert(0, ev);
        // A CLI's denied calls (Claude Code's `permission_denials`): one plain card each (T54).
        if line.contains("permission_denials") {
            if let Ok(v) = crate::json_from_str::<Value>(line.trim()) {
                out.extend(crate::denied::of_line(&v).iter().map(crate::denied::event));
            }
        }
        out
    }

    pub fn parse_line(line: &str) -> AgentEvent {
        let t = line.trim();
        if !t.starts_with('{') {
            return AgentEvent::Raw {
                line: line.to_string(),
            };
        }
        if let Ok(ev) = crate::json_from_str::<AgentEvent>(t) {
            return ev;
        }
        match crate::json_from_str::<Value>(t) {
            Ok(v) => adapt_foreign(&v).unwrap_or(AgentEvent::Raw {
                line: line.to_string(),
            }),
            Err(_) => AgentEvent::Raw {
                line: line.to_string(),
            },
        }
    }

    /// One-line human summary used for step rows and logs.
    pub fn summary(&self) -> String {
        match self {
            AgentEvent::Step { label, target, .. } if target.is_empty() => label.clone(),
            AgentEvent::Step { label, target, .. } => format!("{label} {target}"),
            AgentEvent::Text { delta, .. } => delta.clone(),
            AgentEvent::Done { summary } => summary.clone(),
            AgentEvent::Error { message } => message.clone(),
            other => format!("{other:?}"),
        }
    }
}

fn s(v: &Value, k: &str) -> String {
    v.get(k)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Minimal adapters for real CLIs (Claude Code `--output-format stream-json`, Codex `exec --json`).
fn adapt_foreign(v: &Value) -> Option<AgentEvent> {
    // Codex app-server JSON-RPC notifications: {"method": "...", "params": {...}}
    if let (Some(method), None) = (v.get("method").and_then(Value::as_str), v.get("id")) {
        let params = v.get("params")?;
        return match method {
            "thread/compacted" => Some(AgentEvent::Compaction {
                running: false,
                before: None,
                after: None,
            }),
            "item/completed" => codex_item(params.get("item")?),
            "item/started" => codex_started(params.get("item")?),
            "turn/plan/updated" => Some(AgentEvent::Plan {
                items: codex_plan_items(params),
            }),
            "thread/tokenUsage/updated" => codex_usage(params),
            "thread/started" => Some(AgentEvent::Session {
                session_id: params
                    .pointer("/thread/id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .into(),
                model: String::new(),
            }),
            // Every status ends the turn. A `failed` one comes after its `error` notification (the Error below); the
            // driver ends a turn whose Done follows an error as failed (seq-providers `failover::turn`).
            "turn/completed" => Some(AgentEvent::Done {
                summary: String::new(),
            }),
            "item/agentMessage/delta" => Some(AgentEvent::Text {
                delta: s(params, "delta"),
                phase: None,
            }),
            // The app-server reports a failed turn (usage limit, auth, ...) as an `error`
            // notification; one it is about to retry is not an error yet.
            "error" if params.get("willRetry").and_then(Value::as_bool) != Some(true) => {
                let message = params
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                Some(AgentEvent::Error {
                    message: message.into(),
                })
            }
            _ => None,
        };
    }
    let ty = v.get("type")?.as_str()?;
    match ty {
        // Claude Code
        "system" => Some(AgentEvent::Session {
            session_id: s(v, "session_id"),
            model: s(v, "model"),
        }),
        "assistant" => {
            let content = v.pointer("/message/content")?.as_array()?;
            for c in content {
                match c.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        return Some(AgentEvent::Text {
                            delta: s(c, "text"),
                            phase: None,
                        });
                    }
                    Some("thinking") => {
                        return Some(AgentEvent::Thinking {
                            text: s(c, "thinking"),
                        });
                    }
                    Some("tool_use") => {
                        let name = s(c, "name");
                        let input = c.get("input").cloned().unwrap_or(Value::Null);
                        if name == "TodoWrite" {
                            return Some(AgentEvent::Plan {
                                items: plan_items(&input),
                            });
                        }
                        let target = [
                            "file_path",
                            "command",
                            "pattern",
                            "url",
                            "path",
                            "query",
                            "key",
                        ]
                        .iter()
                        .find_map(|k| input.get(*k).and_then(Value::as_str))
                        .unwrap_or_default()
                        .to_string();
                        let kind = match name.as_str() {
                            "Read" => StepKind::Read,
                            "Edit" | "Write" | "MultiEdit" => StepKind::Edit,
                            "Bash" => StepKind::Term,
                            "Grep" | "Glob" => StepKind::Search,
                            "WebFetch" | "WebSearch" => StepKind::Web,
                            _ => StepKind::Tool,
                        };
                        let edit = (kind == StepKind::Edit)
                            .then(|| edit_patch(&name, &input))
                            .flatten();
                        return Some(AgentEvent::Step {
                            place: None,
                            kind,
                            label: name,
                            target,
                            status: StepStatus::Running,
                            id: c.get("id").and_then(Value::as_str).map(String::from),
                            detail: None,
                            added: edit.as_ref().map(|e| e.1),
                            removed: edit.as_ref().map(|e| e.2),
                            patch: edit.map(|e| e.0),
                            exit_code: None,
                            output_hash: None,
                            duration_ms: None,
                            output: None,
                            output_bytes: None,
                            tool: None,
                            result: None,
                        });
                    }
                    _ => {}
                }
            }
            None
        }
        "result" => {
            let u = v.get("usage");
            let g = |k: &str| {
                u.and_then(|u| u.get(k))
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
            };
            if v.get("is_error").and_then(Value::as_bool) == Some(true) {
                return Some(AgentEvent::Error {
                    message: s(v, "result"),
                });
            }
            if u.is_some() {
                // Emit usage; the runner emits Exit afterwards. Summary text arrives via assistant events.
                // The context is the last call including output; the totals sum every call of the turn.
                let last = u
                    .and_then(|u| u.get("iterations"))
                    .and_then(Value::as_array)
                    .and_then(|it| it.last());
                let lg = |k: &str| {
                    last.and_then(|x| x.get(k))
                        .and_then(Value::as_u64)
                        .unwrap_or(0)
                };
                return Some(AgentEvent::Usage {
                    input_tokens: g("input_tokens"),
                    output_tokens: g("output_tokens"),
                    cache_read_tokens: g("cache_read_input_tokens"),
                    cache_creation_tokens: g("cache_creation_input_tokens"),
                    reasoning_tokens: u
                        .and_then(|x| x.pointer("/output_tokens_details/thinking_tokens"))
                        .or_else(|| u.and_then(|x| x.get("thinking_tokens")))
                        .and_then(Value::as_u64)
                        .unwrap_or(0),
                    context_tokens: lg("input_tokens")
                        .saturating_add(lg("cache_read_input_tokens"))
                        .saturating_add(lg("cache_creation_input_tokens"))
                        .saturating_add(lg("output_tokens")),
                    context_window: 0,
                    calls: Default::default(),
                    cost_micro_usd: v
                        .get("total_cost_usd")
                        .and_then(Value::as_f64)
                        .filter(|c| c.is_finite() && *c >= 0.0)
                        .map(|c| (c * 1e6).round() as u64),
                });
            }
            Some(AgentEvent::Done {
                summary: s(v, "result"),
            })
        }
        // Codex exec --json
        "item.completed" => codex_item(v.get("item")?),
        "thread.started" => Some(AgentEvent::Session {
            session_id: s(v, "thread_id"),
            model: String::new(),
        }),
        "turn.completed" => {
            let u = v.get("usage")?;
            let g = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
            Some(AgentEvent::Usage {
                input_tokens: g("input_tokens"),
                output_tokens: g("output_tokens"),
                cache_read_tokens: g("cached_input_tokens"),
                cache_creation_tokens: 0,
                reasoning_tokens: g("reasoning_output_tokens"),
                context_tokens: 0,
                context_window: 0,
                calls: Default::default(),
                cost_micro_usd: None,
            })
        }
        _ => None,
    }
}

/// The to-do list of a `TodoWrite` input: `{"todos":[{"content","status"}]}`. Unknown statuses are pending.
pub fn plan_items(input: &Value) -> Vec<PlanItem> {
    input
        .get("todos")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|t| {
                    let text = t.get("content").and_then(Value::as_str)?.trim();
                    let status = match t.get("status").and_then(Value::as_str) {
                        Some("in_progress") => PlanStatus::Active,
                        Some("completed") => PlanStatus::Done,
                        _ => PlanStatus::Pending,
                    };
                    (!text.is_empty()).then(|| PlanItem {
                        text: text.to_string(),
                        status,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// What an `Edit`, `MultiEdit` or `Write` changed: the patch text and the added and removed line counts.
pub fn edit_patch(tool: &str, input: &Value) -> Option<(String, u32, u32)> {
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(String::from);
    let pairs: Vec<(String, String)> = match tool {
        "Write" => vec![(String::new(), text(input, "content")?)],
        "MultiEdit" => input
            .get("edits")?
            .as_array()?
            .iter()
            .filter_map(|e| Some((text(e, "old_string")?, text(e, "new_string")?)))
            .collect(),
        _ => vec![(text(input, "old_string")?, text(input, "new_string")?)],
    };
    if pairs.is_empty() {
        return None;
    }
    let (mut out, mut added, mut removed) = (String::new(), 0u32, 0u32);
    for (i, (old, new)) in pairs.iter().enumerate() {
        if i > 0 {
            out.push_str("@@\n");
        }
        // Lines both sides share at the start and the end are context (at most two each, prefixed with a space),
        // so a one-line change in a long replaced block shows as one line.
        let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
        let pre = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
        let suf = a[pre..]
            .iter()
            .rev()
            .zip(b[pre..].iter().rev())
            .take_while(|(x, y)| x == y)
            .count();
        let mut push = |sign: char, line: &str| {
            if out.len() < PATCH_MAX {
                out.push(sign);
                out.push_str(line);
                out.push('\n');
            }
        };
        for l in &a[pre.saturating_sub(2)..pre] {
            push(' ', l);
        }
        for l in &a[pre..a.len() - suf] {
            removed += 1;
            push('-', l);
        }
        for l in &b[pre..b.len() - suf] {
            added += 1;
            push('+', l);
        }
        for l in &a[a.len() - suf..(a.len() - suf + 2.min(suf))] {
            push(' ', l);
        }
    }
    if out.len() >= PATCH_MAX {
        let mut cut = PATCH_MAX;
        while !out.is_char_boundary(cut) {
            cut -= 1;
        }
        out.truncate(cut);
        out.push_str("\n@@ cut\n");
    }
    Some((out, added, removed))
}

/// The usage of Codex's last model call (app-server `thread/tokenUsage/updated`: `last` is that call, `total` the thread's
/// sum so far). Codex counts cached input inside `inputTokens`; here it is the cache reads and the input is the rest, as
/// for Claude and for Codex's own logs (seq-usage `codex_line`). The context is the call's input and output.
fn codex_usage(params: &Value) -> Option<AgentEvent> {
    let usage = params.get("tokenUsage")?;
    let last = usage.get("last")?;
    let g = |k: &str| last.get(k).and_then(Value::as_u64).unwrap_or(0);
    let (input, cached) = (g("inputTokens"), g("cachedInputTokens"));
    let input_tokens = input.saturating_sub(cached);
    let output = g("outputTokens");
    let reasoning = g("reasoningOutputTokens");
    let mut calls = std::collections::BTreeMap::new();
    // The rollout uses the same thread and cumulative count for this call, even on a limits-only repeat.
    if let (Some(thread), Some(total)) = (
        params["threadId"].as_str().filter(|s| !s.is_empty()),
        usage
            .pointer("/total/totalTokens")
            .and_then(Value::as_u64)
            .filter(|n| *n > 0),
    ) {
        calls.insert(
            format!("codex:{thread}:{total}"),
            [input_tokens, output, 0, cached, reasoning],
        );
    }
    Some(AgentEvent::Usage {
        calls,
        input_tokens,
        output_tokens: output,
        cache_read_tokens: cached,
        cache_creation_tokens: 0,
        reasoning_tokens: reasoning,
        context_tokens: g("totalTokens").max(input.saturating_add(output)),
        context_window: usage
            .get("modelContextWindow")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        cost_micro_usd: None,
    })
}

/// Codex's plan (app-server `turn/plan/updated`, `{"plan":[{"step","status"}]}`) as the agent's to-do list:
/// `inProgress` is active, `completed` done, anything else pending. An empty step is dropped.
pub fn codex_plan_items(params: &Value) -> Vec<PlanItem> {
    params
        .get("plan")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|p| {
                    let text = p.get("step").and_then(Value::as_str)?.trim();
                    let status = match p.get("status").and_then(Value::as_str) {
                        Some("inProgress" | "in_progress") => PlanStatus::Active,
                        Some("completed") => PlanStatus::Done,
                        _ => PlanStatus::Pending,
                    };
                    (!text.is_empty()).then(|| PlanItem {
                        text: text.to_string(),
                        status,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// What a Codex file-change item changed: one finished `Edit` step per file, with the file, the lines added and removed and
/// the change itself (cut to [`PATCH_MAX`]). A path may be named `path` (app-server) or `file`/`filename` (exec). Each
/// step's id is `<item id>:<path>`, the same at the item's start and end, so a running row resolves in place.
pub fn codex_file_steps(item: &Value) -> Vec<AgentEvent> {
    let Some(changes) = item.get("changes").and_then(Value::as_array) else {
        return vec![];
    };
    let item_id = item.get("id").and_then(Value::as_str);
    changes
        .iter()
        .filter_map(|c| {
            let path = ["path", "file", "filename"]
                .iter()
                .find_map(|k| c.get(*k).and_then(Value::as_str))?;
            let diff = c.get("diff").and_then(Value::as_str).unwrap_or_default();
            let (mut added, mut removed) = (0u32, 0u32);
            let mut patch = String::new();
            let is_add = c.pointer("/kind/type").and_then(Value::as_str) == Some("add");
            for l in diff.lines() {
                // A new file's diff is its text; an edit's is a unified diff.
                let (sign, rest) = if is_add {
                    ('+', l)
                } else if let Some(r) = l.strip_prefix('+') {
                    ('+', r)
                } else if let Some(r) = l.strip_prefix('-') {
                    ('-', r)
                } else {
                    continue;
                };
                if sign == '+' {
                    added += 1;
                } else {
                    removed += 1;
                }
                if patch.len() < PATCH_MAX {
                    patch.push(sign);
                    patch.push_str(rest);
                    patch.push('\n');
                }
            }
            Some(AgentEvent::Step {
                place: None,
                kind: StepKind::Edit,
                label: "Edited".into(),
                target: path.into(),
                status: StepStatus::Done,
                id: item_id.map(|i| format!("{i}:{path}")),
                detail: None,
                added: Some(added),
                removed: Some(removed),
                patch: (!patch.is_empty()).then_some(patch),
                exit_code: None,
                output_hash: None,
                duration_ms: None,
                output: None,
                output_bytes: None,
                tool: None,
                result: None,
            })
        })
        .collect()
}

/// A Codex item that started (app-server `item/started`): a command, a tool call or a patch (its first file; the driver
/// shows one step per file) is a running step with the id its `item/completed` carries, so the row resolves in place.
/// A message or reasoning shows when it streams or completes, so its start shows nothing.
fn codex_started(item: &Value) -> Option<AgentEvent> {
    match item.get("type").and_then(Value::as_str)? {
        "contextCompaction" | "context_compaction" => {
            return Some(AgentEvent::Compaction {
                running: true,
                before: None,
                after: None,
            })
        }
        "commandExecution" | "command_execution" | "mcpToolCall" | "mcp_tool_call"
        | "fileChange" | "file_change" => {}
        _ => return None,
    }
    let mut ev = codex_item(item)?;
    if let AgentEvent::Step { status, .. } = &mut ev {
        *status = StepStatus::Running;
    }
    Some(ev)
}

/// Codex item (exec `--json` uses snake_case types, app-server uses camelCase).
fn codex_item(item: &Value) -> Option<AgentEvent> {
    if matches!(
        item["type"].as_str(),
        Some("contextCompaction" | "context_compaction")
    ) {
        return Some(AgentEvent::Compaction {
            running: false,
            before: None,
            after: None,
        });
    }
    let step = |kind, label: &str, target: String| AgentEvent::Step {
        place: None,
        kind,
        label: label.into(),
        target,
        status: StepStatus::Done,
        id: item.get("id").and_then(Value::as_str).map(String::from),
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
        result: None,
    };
    match item.get("type").and_then(Value::as_str)? {
        "agent_message" | "agentMessage" => Some(AgentEvent::Text {
            delta: s(item, "text"),
            phase: item.get("phase").and_then(TextPhase::of_wire),
        }),
        "reasoning" => {
            // The app-server sends `summary` (what the model shows of its reasoning) and `content` (the raw reasoning,
            // when the model gives it) as arrays of parts, one paragraph each; `exec --json` sends one `text`.
            let parts = |k: &str| -> Vec<&str> {
                item.get(k)
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|p| p.as_str().or_else(|| p.get("text")?.as_str()))
                            .map(str::trim)
                            .filter(|t| !t.is_empty())
                            .collect()
                    })
                    .unwrap_or_default()
            };
            let (summary, content) = (parts("summary"), parts("content"));
            let text = match (summary.is_empty(), content.is_empty()) {
                (false, _) => summary.join("\n\n"),
                (true, false) => content.join("\n\n"),
                (true, true) => s(item, "text"),
            };
            (!text.trim().is_empty()).then_some(AgentEvent::Thinking { text })
        }
        "command_execution" | "commandExecution" => {
            let mut ev = step(StepKind::Term, "Ran", s(item, "command"));
            // The app-server spells the result camelCase, `exec --json` snake_case; a field that is absent or null stays absent.
            let field =
                |a: &str, b: &str| item.get(a).or_else(|| item.get(b)).filter(|v| !v.is_null());
            let code = field("exitCode", "exit_code")
                .and_then(Value::as_i64)
                .and_then(|c| i32::try_from(c).ok());
            let out = field("aggregatedOutput", "aggregated_output").and_then(Value::as_str);
            let failed = code.is_some_and(|c| c != 0)
                || matches!(s(item, "status").as_str(), "failed" | "declined");
            if let AgentEvent::Step {
                status,
                exit_code,
                output_hash,
                duration_ms,
                output,
                output_bytes,
                result,
                target,
                ..
            } = &mut ev
            {
                if failed {
                    *status = StepStatus::Failed;
                }
                *exit_code = code;
                *duration_ms = field("durationMs", "duration_ms").and_then(Value::as_u64);
                *output_hash = out.map(|o| crate::proof::sha256_hex(o.as_bytes()));
                *output = out.map(crate::proof::keep_output);
                *output_bytes = out.map(|o| o.len() as u64);
                *result = out.map(|o| crate::proof::Outcome::of(o).words(target));
            }
            Some(ev)
        }
        "file_change" | "fileChange" => {
            // One event per line of the stream: the first file here; `codex_file_steps` gives one step per file.
            let first = codex_file_steps(item).into_iter().next();
            Some(first.unwrap_or_else(|| step(StepKind::Edit, "Edited", String::new())))
        }
        "mcp_tool_call" | "mcpToolCall" => {
            let args = match item.get("arguments") {
                Some(Value::String(s)) => crate::json_from_str(s).unwrap_or(Value::Null),
                Some(v) => v.clone(),
                None => Value::Null,
            };
            let (label, target) = mcp_call_phrase(&s(item, "server"), &s(item, "tool"), &args);
            let failed = s(item, "status") == "failed"
                || item.get("error").is_some_and(|e| !e.is_null())
                || item.pointer("/result/isError") == Some(&Value::Bool(true));
            let kind = mcp_call_kind(&s(item, "server"), &s(item, "tool"));
            let mut ev = step(kind, &label, target);
            if let AgentEvent::Step { tool, .. } = &mut ev {
                *tool = StepTool::new(&s(item, "server"), &s(item, "tool"));
            }
            if let (true, AgentEvent::Step { status, detail, .. }) = (failed, &mut ev) {
                *status = StepStatus::Failed;
                *detail = Some(first_error_line(&codex_mcp_said(item)));
            }
            Some(ev)
        }
        _ => None,
    }
}

/// What a Codex MCP call's item says about how it ended: its error (an object's `message`, or words), else its
/// result's text (MCP content blocks, or words).
fn codex_mcp_said(item: &Value) -> String {
    let words = |v: Option<&Value>| {
        v.and_then(Value::as_str)
            .filter(|w| !w.trim().is_empty())
            .map(str::to_string)
    };
    let error = item.get("error");
    let result = item.get("result");
    let content = || {
        let blocks = result?.get("content")?.as_array()?;
        let text: Vec<&str> = blocks
            .iter()
            .filter_map(|b| b.get("text")?.as_str())
            .collect();
        (!text.is_empty()).then(|| text.join("\n"))
    };
    words(error.and_then(|e| e.get("message")))
        .or_else(|| words(error))
        .or_else(content)
        .or_else(|| words(result))
        .unwrap_or_default()
}

/// An agent's call about its shared chat: who is there, or a change to the chat's task board.
pub fn team_phrase(args: &Value) -> (String, String) {
    let g = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or_default();
    let label = match g("action") {
        "who" => return ("Checked who is here".into(), String::new()),
        "add" => return ("Added a task".into(), g("title").chars().take(80).collect()),
        "handoff" => return ("Handed work to".into(), g("to").chars().take(80).collect()),
        "claim" => "Took a task",
        "release" => "Let go of a task",
        "done" => "Finished a task",
        _ => "Read the task board",
    };
    (label.into(), g("id").chars().take(80).collect())
}

/// A teammate's own memory call: "Remembered" plus what, "Checked notes", or "Forgot a memory".
pub fn teammate_memory_phrase(args: &Value) -> (String, String) {
    let g = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or_default();
    match g("action") {
        "add" => ("Remembered".into(), g("text").chars().take(80).collect()),
        "remove" => ("Forgot a memory".into(), String::new()),
        _ => ("Checked notes".into(), String::new()),
    }
}

/// What a call to an MCP tool reads as in the chat when the agent names only the server and the tool (Codex
/// `mcpToolCall`, ACP tool calls): a deferred `use_tool` reads as the call it stands for and `find_tools` as the
/// search it is, the harness's `artifact` and `show` are "Published artifact <title>" and
/// "Showed <widget kind>", the other harness tools keep their phrases, anything else is "Used <tool> in <server>".
pub fn mcp_call_phrase(server: &str, tool: &str, args: &Value) -> (String, String) {
    if let Some(said) = crate::connectors::web_search_phrase(server, tool, args) {
        return said;
    }
    // A use_tool call is the call it names (toolsearch): it reads as that call, so a deferred browser step reads
    // exactly like a direct one.
    if tool == crate::toolsearch::USE {
        let inner = args.get("arguments").cloned().unwrap_or_default();
        return mcp_call_phrase(
            server,
            args.get("name").and_then(Value::as_str).unwrap_or_default(),
            &inner,
        );
    }
    if tool == crate::toolsearch::FIND {
        return (
            "Searched for a tool".into(),
            args.get("query")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .chars()
                .take(80)
                .collect(),
        );
    }
    let g = |k: &str| {
        args.get(k)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    if server == "seq" || server == "sequence" {
        return match tool {
            "artifact" => (
                if g("id").is_empty() {
                    "Published artifact".into()
                } else {
                    "Updated artifact".into()
                },
                if g("title").is_empty() {
                    g("id")
                } else {
                    g("title")
                },
            ),
            "show" => {
                let kind = g("kind");
                let title = args
                    .pointer("/data/title")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                (
                    if kind.is_empty() {
                        "Showed a card".into()
                    } else {
                        format!("Showed {kind}")
                    },
                    title,
                )
            }
            "memory_read" | "memory_query" => ("Looked up memory".into(), g("query")),
            "memory_write" => ("Remembered".into(), g("key")),
            "memory" if g("action") == "write" => ("Remembered".into(), g("key")),
            "memory" => ("Looked up memory".into(), g("query")),
            "inbox" => ("Checked inbox".into(), String::new()),
            "workspace" => ("Checked workspace".into(), String::new()),
            "whereami" => ("Checked location".into(), String::new()),
            "thread_read" => ("Read the thread".into(), String::new()),
            "thread_post" => (
                "Posted to thread".into(),
                if g("text").is_empty() {
                    g("title")
                } else {
                    g("text")
                }
                .chars()
                .take(80)
                .collect(),
            ),
            "thread_child" => ("Opened a sub-thread".into(), {
                let titled = g("title");
                let goal = g("goal");
                let prompt = g("prompt");
                (if !titled.is_empty() {
                    titled
                } else if !goal.is_empty() {
                    goal
                } else {
                    prompt
                })
                .chars()
                .take(80)
                .collect()
            }),
            "agent_spawn" => (
                "Started a subagent".into(),
                g("task").chars().take(80).collect(),
            ),
            "agent_wait" => ("Waited for a subagent".into(), String::new()),
            "approval_ask" => (
                "Asked the person".into(),
                g("question").chars().take(80).collect(),
            ),
            "tickets_create" => (
                "Opened a ticket".into(),
                g("title").chars().take(80).collect(),
            ),
            "settings_read" => ("Read the settings".into(), String::new()),
            "settings_change" => ("Changed the settings".into(), String::new()),
            "goal_set" => ("Set the goal".into(), g("title").chars().take(80).collect()),
            "thread" => match g("action").as_str() {
                "list" => ("Listed threads".into(), String::new()),
                "message" => ("Messaged a thread".into(), String::new()),
                "archive" => ("Archived a thread".into(), String::new()),
                "rename" => (
                    "Renamed a thread".into(),
                    g("title").chars().take(80).collect(),
                ),
                "settle" => ("Settled a thread".into(), String::new()),
                _ => ("Read a thread".into(), String::new()),
            },
            "teammate_memory" => teammate_memory_phrase(args),
            "team" => team_phrase(args),
            "delegate" => {
                let what = match (g("title"), g("model")) {
                    (title, model) if !title.is_empty() && !model.is_empty() => {
                        format!("{title} on {model}")
                    }
                    (title, _) if !title.is_empty() => title,
                    _ => g("prompt").chars().take(80).collect(),
                };
                ("Started a thread".into(), what)
            }
            "await" => ("Waited for a thread".into(), String::new()),
            "approve" => ("Asked to approve".into(), String::new()),
            "computer" => computer_phrase(args),
            t if t.starts_with("browser_") => browser_phrase(t, args),
            other => (format!("Used {other}"), String::new()),
        };
    }
    // A connector Nova gave the agent reads by its name, never its wire name.
    let server = match server.starts_with(crate::connectors::SERVER_PREFIX) {
        true => mcp_server_name(server),
        false => server.to_string(),
    };
    let label = if server.is_empty() {
        format!("Used {tool}")
    } else {
        format!("Used {tool} in {server}")
    };
    (label, g("title"))
}

/// Past tense for the first word of an MCP tool name: `get_design_context` reads "Got design context".
pub const MCP_VERBS: &[(&str, &str)] = &[
    ("add", "Added"),
    ("analyze", "Analyzed"),
    ("append", "Appended"),
    ("apply", "Applied"),
    ("archive", "Archived"),
    ("ask", "Asked"),
    ("assign", "Assigned"),
    ("attach", "Attached"),
    ("batch", "Batched"),
    ("call", "Called"),
    ("cancel", "Cancelled"),
    ("check", "Checked"),
    ("clear", "Cleared"),
    ("click", "Clicked"),
    ("clone", "Cloned"),
    ("close", "Closed"),
    ("comment", "Commented on"),
    ("compare", "Compared"),
    ("convert", "Converted"),
    ("copy", "Copied"),
    ("create", "Created"),
    ("delete", "Deleted"),
    ("describe", "Described"),
    ("download", "Downloaded"),
    ("edit", "Edited"),
    ("execute", "Ran"),
    ("export", "Exported"),
    ("extract", "Extracted"),
    ("fetch", "Fetched"),
    ("fill", "Filled"),
    ("find", "Found"),
    ("generate", "Generated"),
    ("get", "Got"),
    ("import", "Imported"),
    ("insert", "Inserted"),
    ("inspect", "Inspected"),
    ("install", "Installed"),
    ("invoke", "Called"),
    ("list", "Listed"),
    ("load", "Loaded"),
    ("lookup", "Looked up"),
    ("mark", "Marked"),
    ("merge", "Merged"),
    ("move", "Moved"),
    ("navigate", "Opened"),
    ("open", "Opened"),
    ("pin", "Pinned"),
    ("post", "Posted"),
    ("publish", "Published"),
    ("query", "Queried"),
    ("react", "Reacted to"),
    ("read", "Read"),
    ("remove", "Removed"),
    ("rename", "Renamed"),
    ("render", "Rendered"),
    ("replace", "Replaced"),
    ("reply", "Replied to"),
    ("request", "Requested"),
    ("resolve", "Resolved"),
    ("run", "Ran"),
    ("save", "Saved"),
    ("schedule", "Scheduled"),
    ("search", "Searched"),
    ("send", "Sent"),
    ("set", "Set"),
    ("share", "Shared"),
    ("show", "Showed"),
    ("start", "Started"),
    ("stop", "Stopped"),
    ("submit", "Submitted"),
    ("suggest", "Suggested"),
    ("switch", "Switched"),
    ("sync", "Synced"),
    ("take", "Took"),
    ("trash", "Trashed"),
    ("type", "Typed"),
    ("unpin", "Unpinned"),
    ("update", "Updated"),
    ("upload", "Uploaded"),
    ("use", "Used"),
    ("validate", "Validated"),
    ("verify", "Verified"),
    ("view", "Viewed"),
    ("write", "Wrote"),
];

/// Words of a tool or server name: split at `_`, `-` and lower-to-upper case changes, lower-cased.
pub fn name_words(s: &str) -> Vec<String> {
    let mut words: Vec<String> = vec![];
    let mut cur = String::new();
    let mut prev_lower = false;
    for c in s.chars() {
        if c == '_' || c == '-' || c == ' ' {
            if !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
            prev_lower = false;
            continue;
        }
        if c.is_uppercase() && prev_lower && !cur.is_empty() {
            words.push(std::mem::take(&mut cur));
        }
        prev_lower = c.is_lowercase() || c.is_ascii_digit();
        cur.extend(c.to_lowercase());
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    words
}

/// A server name a person reads: `claude_ai_Figma` is "Figma", `plugin_design_google_calendar` is "Google Calendar",
/// a connector's `seqc_web_search` is "Web Search".
/// A server registered under an id (a UUID) has no name worth showing, so it is empty.
pub fn mcp_server_name(raw: &str) -> String {
    let s = raw.strip_prefix("claude_ai_").unwrap_or(raw);
    let s = s
        .strip_prefix(crate::connectors::SERVER_PREFIX)
        .unwrap_or(s);
    let s = match s.strip_prefix("plugin_") {
        Some(rest) => rest.split_once('_').map_or(rest, |(_, server)| server),
        None => s,
    };
    let hex = s.chars().filter(char::is_ascii_hexdigit).count();
    if hex >= 16 && s.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return String::new();
    }
    s.split(['_', '-'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect::<String>())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// An MCP tool call's words as Claude Code's steps read: the tool's verb in the past tense, the rest of its name, and the
/// server by its name ("Got design context in Figma"); the Web search row's tools read as a person says them
/// ([`crate::connectors::web_search_phrase`]).
pub fn mcp_tool_label(server: &str, tool: &str) -> String {
    if let Some((words, _)) = crate::connectors::web_search_phrase(server, tool, &Value::Null) {
        return words;
    }
    let words = name_words(tool);
    let phrase = match words.split_first() {
        Some((verb, rest)) => match MCP_VERBS.iter().find(|(w, _)| w == verb) {
            Some((_, past)) if rest.is_empty() => past.to_string(),
            Some((_, past)) => format!("{past} {}", rest.join(" ")),
            None => format!("Used {}", words.join(" ")),
        },
        None => "Used a tool".to_string(),
    };
    let server = mcp_server_name(server);
    if server.is_empty() {
        phrase
    } else {
        format!("{phrase} in {server}")
    }
}

/// A call of a connector Nova gave the agent, by `name`, the connector's name as the person knows it: the tool's verb,
/// the name, the rest of the tool's name, and "for" before what a search looked for ("Searched GitHub issues for" plus
/// `target`). A tool whose name starts with no verb is "Used <tool> in <name>". `None` for the Web search row's tools,
/// which keep their own words ([`crate::connectors::web_search_phrase`]).
pub fn connector_call_phrase(
    name: &str,
    server: &str,
    tool: &str,
    target: &str,
) -> Option<(String, String)> {
    if crate::connectors::web_search_phrase(server, tool, &Value::Null).is_some() {
        return None;
    }
    let words = name_words(tool);
    let (verb, rest) = words.split_first()?;
    let Some((_, past)) = MCP_VERBS.iter().find(|(w, _)| w == verb) else {
        return Some((format!("Used {tool} in {name}"), target.into()));
    };
    let mut label = [*past, name]
        .into_iter()
        .chain(rest.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join(" ");
    if matches!(verb.as_str(), "search" | "find" | "query" | "lookup") && !target.is_empty() {
        label.push_str(" for");
    }
    Some((label, target.into()))
}

/// The first line of a failed tool's output that says something, without Claude's `<tool_use_error>` wrapper and past
/// a bare "Exit code 1" when a reason follows; "failed" when there is none. It is plain text ([`plain_text`]): the words
/// come from a server or a command.
pub fn first_error_line(text: &str) -> String {
    let text = plain_text(text);
    let lines: Vec<&str> = text
        .lines()
        .map(|l| {
            l.trim()
                .trim_start_matches("<tool_use_error>")
                .trim_end_matches("</tool_use_error>")
                .trim()
        })
        .filter(|l| !l.is_empty())
        .collect();
    let bare_exit = |l: &&str| {
        l.strip_prefix("Exit code ")
            .is_some_and(|n| n.chars().all(|c| c.is_ascii_digit() || c == '-'))
    };
    let line = lines
        .iter()
        .find(|l| !bare_exit(l))
        .or(lines.first())
        .copied();
    match line {
        Some(l) if l.chars().count() <= 160 => l.to_string(),
        Some(l) => format!("{}...", l.chars().take(160).collect::<String>()),
        None => "failed".into(),
    }
}

/// `text` without what a terminal or a renderer would act on: escape sequences (CSI, OSC and two-character ones),
/// bidirectional controls and every other control character but a line break; a tab reads as a space.
fn plain_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\u{1b}' => match it.next() {
                // CSI: parameters and intermediates, then one final byte.
                Some('[') => {
                    for c in it.by_ref() {
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
                // OSC: to a bell or a string terminator (ESC \\).
                Some(']') => {
                    while let Some(c) = it.next() {
                        if c == '\u{7}' || (c == '\u{1b}' && it.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\t' => out.push(' '),
            '\n' => out.push('\n'),
            '\u{200e}'
            | '\u{200f}'
            | '\u{061c}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// A `browser_*` harness call as a sentence: "Opened" plus the address, "Clicked on the page", "Pressed" plus the key.
fn browser_phrase(tool: &str, args: &Value) -> (String, String) {
    let g = |k: &str| {
        args.get(k)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let on = |k: &str| args.get(k).and_then(Value::as_bool).unwrap_or(false);
    let (label, target) = match tool {
        "browser_open" => ("Opened", g("url")),
        "browser_navigate" if on("close") => ("Closed the browser", String::new()),
        "browser_navigate" if on("back") => ("Went back", String::new()),
        "browser_navigate" if on("reload") => ("Reloaded the page", String::new()),
        "browser_navigate" => ("Opened", g("url")),
        "browser_click" => ("Clicked on the page", String::new()),
        "browser_write" => ("Typed on the page", g("text")),
        "browser_act" => match g("action").as_str() {
            "press" => ("Pressed", g("key")),
            "select" => ("Chose", g("text")),
            "hover" => ("Pointed at the page", String::new()),
            "scroll" => ("Scrolled the page", String::new()),
            "sign_in" => ("Asked to sign in", String::new()),
            _ => ("Acted on the page", String::new()),
        },
        "browser_screenshot" => ("Took a screenshot of the page", String::new()),
        "browser_evaluate" => ("Ran a script on the page", String::new()),
        "browser_read" => ("Read the page", String::new()),
        _ => ("Browsed", String::new()),
    };
    (label.into(), target.chars().take(80).collect())
}

/// The step kind of a harness MCP call: computer use draws with its own icon, the other tools as tools.
pub fn mcp_call_kind(server: &str, tool: &str) -> StepKind {
    if (server == "seq" || server == "sequence") && tool == "computer" {
        StepKind::Computer
    } else {
        StepKind::Tool
    }
}

/// A `computer` call as a sentence: "Clicked in Notepad", "Typed in Notepad" plus the text, "Took a screenshot".
pub fn computer_phrase(args: &Value) -> (String, String) {
    let g = |p: &str| {
        args.pointer(p)
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or_default()
            .to_string()
    };
    let verb = match g("/action").as_str() {
        "screenshot" => "Took a screenshot",
        "zoom" => "Zoomed in",
        "click" | "left_click" => "Clicked",
        "double_click" => "Double-clicked",
        "triple_click" => "Triple-clicked",
        "right_click" => "Right-clicked",
        "middle_click" => "Middle-clicked",
        "drag" | "left_click_drag" => "Dragged",
        "move" | "mouse_move" => "Moved the pointer",
        "scroll" => "Scrolled",
        "type" => "Typed",
        "key" => "Pressed",
        "hold_key" => "Held",
        "wait" => "Waited",
        "cursor_position" => "Found the pointer",
        "windows" => "Listed windows",
        "focus_window" => "Brought forward",
        "elements" => "Read the controls",
        _ => "Used the computer",
    };
    let app = [
        "/target/product",
        "/target/app",
        "/target/exe",
        "/app",
        "/exe",
    ]
    .iter()
    .map(|p| g(p))
    .find(|s| !s.is_empty());
    let label = match (verb, app) {
        ("Took a screenshot", Some(a)) => format!("Took a screenshot of {a}"),
        ("Listed windows", _) | (_, None) => verb.to_string(),
        (v, Some(a)) => format!("{v} in {a}"),
    };
    let target = match g("/action").as_str() {
        "type" | "key" | "hold_key" => g("/text").chars().take(80).collect(),
        _ => g("/element"),
    };
    (label, target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A Codex MCP call says its server and tool because the item names them; a command, and an item with no server,
    /// carry none.
    #[test]
    fn a_codex_mcp_call_carries_its_server_and_tool() {
        let tool_of = |item: Value| {
            let line = json!({"method": "item/completed", "params": {"item": item}}).to_string();
            match AgentEvent::parse_line(&line) {
                AgentEvent::Step { tool, .. } => tool,
                e => panic!("{e:?}"),
            }
        };
        assert_eq!(
            tool_of(
                json!({"type": "mcpToolCall", "id": "m1", "server": "seqc_web_search",
                "tool": "firecrawl_scrape", "status": "completed", "arguments": {"url": "https://example.com"}})
            ),
            Some(StepTool {
                server: "seqc_web_search".into(),
                tool: "firecrawl_scrape".into()
            })
        );
        assert_eq!(
            tool_of(json!({"type": "commandExecution", "id": "c1",
                "command": "curl https://example.com", "status": "completed"})),
            None
        );
        assert_eq!(
            tool_of(
                json!({"type": "mcpToolCall", "id": "m2", "server": "", "tool": "firecrawl_scrape"})
            ),
            None
        );
        let pair = |server: &str, tool: &str| {
            Some(StepTool {
                server: server.into(),
                tool: tool.into(),
            })
        };
        for (server, tool) in [
            ("seqc_web_search__other", "lookup"),
            ("seqc_web_search", "fire__crawl"),
            ("a_", "x"),
        ] {
            assert_eq!(
                tool_of(json!({"type": "mcpToolCall", "id": "m3", "server": server, "tool": tool})),
                pair(server, tool),
                "the two fields as they came"
            );
        }
        assert_eq!(
            tool_of(json!({"type": "mcpToolCall", "id": "m4", "tool": "firecrawl_scrape"})),
            None,
            "no server"
        );
        assert_eq!(
            tool_of(json!({"type": "mcpToolCall", "id": "m5", "server": "seqc_web_search"})),
            None,
            "no tool"
        );
        let long = "\u{00e9}".repeat(StepTool::MAX);
        assert_eq!(
            tool_of(
                json!({"type": "mcpToolCall", "id": "m6", "server": "seqc_web_search", "tool": long})
            ),
            None,
            "too long to keep"
        );
    }

    /// Claude Code's flat name is read only when it splits one way; the harness's own browser is its server, never a
    /// connector's.
    #[test]
    fn a_flat_tool_name_is_read_only_when_it_splits_one_way() {
        let of = |n: &str| StepTool::of_wire(n).map(|t| (t.server, t.tool));
        let pair = |s: &str, t: &str| Some((s.to_string(), t.to_string()));
        assert_eq!(
            of("mcp__seqc_web_search__firecrawl_scrape"),
            pair("seqc_web_search", "firecrawl_scrape")
        );
        assert_eq!(
            of("mcp__seq__browser_read"),
            pair("seq", "browser_read"),
            "the browser is the harness's"
        );
        for n in [
            "mcp__a__b__x",
            "mcp__a___x",
            "mcp___a__x",
            "mcp__a__x_",
            "mcp__a__",
            "mcp____x",
            "mcp__a",
            "WebFetch",
        ] {
            assert_eq!(of(n), None, "{n}");
        }
    }

    /// A step stored or sent by a build before the field reads with no identity and is kept whole; one with it round
    /// trips; an identity this build cannot read is no identity, never a dropped step.
    #[test]
    fn a_step_from_before_the_field_reads_with_no_identity() {
        let old = r#"{"type":"step","kind":"tool","label":"Read the page","target":"https://example.com","status":"done"}"#;
        let ev = AgentEvent::parse_line(old);
        let AgentEvent::Step { tool, label, .. } = &ev else {
            panic!("{ev:?}")
        };
        assert_eq!((tool, label.as_str()), (&None, "Read the page"));
        let line = crate::json_to_string(&ev).unwrap();
        assert!(!line.contains(r#""tool":"#), "{line}");
        let with = old.replace(
            r#""status":"done""#,
            r#""status":"done","tool":{"server":"seqc_web_search","tool":"firecrawl_scrape"}"#,
        );
        let ev = AgentEvent::parse_line(&with);
        assert!(
            matches!(&ev, AgentEvent::Step { tool: Some(t), .. } if t.server == "seqc_web_search"),
            "{ev:?}"
        );
        assert_eq!(
            AgentEvent::parse_line(&crate::json_to_string(&ev).unwrap()),
            ev
        );
        for odd in [
            r#""seqc_web_search""#,
            r#"{"server":"seqc_web_search"}"#,
            "7",
        ] {
            let line = old.replace(
                r#""status":"done""#,
                &format!(r#""status":"done","tool":{odd}"#),
            );
            match AgentEvent::parse_line(&line) {
                AgentEvent::Step { tool, label, .. } => {
                    assert_eq!((tool, label.as_str()), (None, "Read the page"), "{odd}")
                }
                e => panic!("{odd}: {e:?}"),
            }
        }
    }

    /// `p` with the platform separator written as `/`, the way an agent's JSON carries a path.
    fn fwd(p: &std::path::Path) -> String {
        p.to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/")
    }

    /// A step that touched the run's scratch folder says so: `place` is
    /// `{"area":"scratch","path":...}` on the wire, and absent for any other step, so a trace shows where an output came from.
    #[test]
    fn a_call_that_touched_the_scratch_folder_names_the_path_and_others_name_none() {
        let scratch = std::env::temp_dir().join("claude").join("work-slug");
        let s = fwd(&scratch);
        let at = |path: String| {
            Some(StepPlace {
                area: StepArea::Scratch,
                path,
            })
        };
        let touched = [
            (
                json!({"file_path": format!("{s}/e5/scratchpad/orig.js")}),
                at(format!("{s}/e5/scratchpad/orig.js")),
            ),
            (
                json!({"notebook_path": format!("{s}/./e5/../e5/n.ipynb")}),
                at(format!("{s}/./e5/../e5/n.ipynb")),
            ),
            (
                json!({"file_path": format!("{}/e5/x.js", s.to_uppercase())}),
                at(format!("{}/e5/x.js", s.to_uppercase())),
            ),
            (
                json!({"command": format!("cd proj && node --test \"{s}/e5/scratchpad/a.test.js\" 2>&1")}),
                at(format!("{s}/e5/scratchpad/a.test.js")),
            ),
            (
                json!({"command": format!("cargo test --manifest-path={s}/e5/c/Cargo.toml")}),
                at(format!("{s}/e5/c/Cargo.toml")),
            ),
            (
                json!({"command": "apply patch", "paths": ["src/a.rs", format!("{s}/e5/b.rs")]}),
                at(format!("{s}/e5/b.rs")),
            ),
        ];
        for (input, want) in touched {
            assert_eq!(scratch_place(&input, &scratch), want, "{input}");
        }
        let elsewhere = [
            json!({"file_path": "C:/proj/src/a.js"}),
            json!({"file_path": "src/a.js"}),
            json!({"file_path": format!("{s}2/e5/x.js")}),
            json!({"file_path": format!("{s}/../elsewhere/x.js")}),
            json!({"command": format!("node {s}/../elsewhere/x.js")}),
            json!({"command": "cd proj && node --test"}),
            json!({"command": format!("echo {s}")}),
            json!({"pattern": "*.rs"}),
            json!(null),
        ];
        for input in elsewhere {
            let found = scratch_place(&input, &scratch);
            // `echo <the scratch folder itself>` names the folder, which is under itself.
            if input.get("command").and_then(Value::as_str) == Some(&format!("echo {s}")) {
                assert_eq!(found, at(s.clone()), "{input}");
            } else {
                assert_eq!(found, None, "{input}");
            }
        }
        let step = AgentEvent::Step {
            kind: StepKind::Edit,
            label: "Wrote".into(),
            target: "x.js".into(),
            status: StepStatus::Done,
            id: None,
            detail: None,
            added: None,
            removed: None,
            patch: None,
            exit_code: None,
            output_hash: None,
            duration_ms: None,
            place: at("C:/t/claude/slug/x.js".into()),
            output: None,
            output_bytes: None,
            tool: None,
            result: None,
        };
        let wire = serde_json::to_value(&step).unwrap();
        assert_eq!(
            wire["place"],
            json!({"area": "scratch", "path": "C:/t/claude/slug/x.js"})
        );
        assert_eq!(serde_json::from_value::<AgentEvent>(wire).unwrap(), step);
        // A step with no place leaves the field off the wire, and a stored step from before it still reads.
        let mut plain = step.clone();
        if let AgentEvent::Step { place, .. } = &mut plain {
            *place = None;
        }
        assert!(serde_json::to_value(&plain).unwrap().get("place").is_none());
        let old =
            r#"{"type":"step","kind":"edit","label":"Wrote","target":"x.js","status":"done"}"#;
        assert!(matches!(
            AgentEvent::parse_line(old),
            AgentEvent::Step { place: None, .. }
        ));
    }

    #[test]
    fn a_computer_call_reads_as_what_it_did_in_which_app() {
        let p = |v: Value| computer_phrase(&v);
        assert_eq!(
            p(json!({"action": "left_click", "target": {"app": "Notepad"}, "coordinate": [1, 2]})),
            ("Clicked in Notepad".into(), String::new())
        );
        assert_eq!(
            p(json!({"action": "screenshot", "target": {"exe": "notepad.exe"}})),
            ("Took a screenshot of notepad.exe".into(), String::new())
        );
        assert_eq!(
            p(json!({"action": "type", "text": "hello", "target": {"app": "Notepad"}})),
            ("Typed in Notepad".into(), "hello".into())
        );
        assert_eq!(
            p(json!({"action": "click", "element": "Save", "target": {"app": "Notepad"}})).1,
            "Save"
        );
        assert_eq!(p(json!({"action": "windows"})).0, "Listed windows");
        // Negative control: an action nobody listed still reads as computer use, never as a raw name.
        assert_eq!(p(json!({"action": "rm_rf"})).0, "Used the computer");
        assert_eq!(mcp_call_kind("seq", "computer"), StepKind::Computer);
        assert_eq!(mcp_call_kind("seq", "show"), StepKind::Tool);
        assert_eq!(mcp_call_kind("other", "computer"), StepKind::Tool);
        assert_eq!(
            serde_json::to_value(StepKind::Computer).unwrap(),
            json!("computer")
        );
    }
    #[test]
    fn native_and_raw() {
        assert!(matches!(
            AgentEvent::parse_line(r#"{"type":"text","delta":"hi"}"#),
            AgentEvent::Text { .. }
        ));
        assert!(matches!(
            AgentEvent::parse_line("plain"),
            AgentEvent::Raw { .. }
        ));
        assert!(matches!(
            AgentEvent::parse_line("{broken"),
            AgentEvent::Raw { .. }
        ));
    }
    #[test]
    fn claude_tool_use() {
        let l = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"ls"}}]}}"#;
        match AgentEvent::parse_line(l) {
            AgentEvent::Step { kind, target, .. } => {
                assert_eq!(kind, StepKind::Term);
                assert_eq!(target, "ls");
            }
            e => panic!("{e:?}"),
        }
    }
    #[test]
    fn claude_edit_carries_a_patch_with_counts() {
        let l = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Edit","input":{"file_path":"src/a.ts","old_string":"one\ntwo","new_string":"one\n2\nthree"}}]}}"#;
        match AgentEvent::parse_line(l) {
            AgentEvent::Step {
                kind,
                target,
                added,
                removed,
                patch,
                ..
            } => {
                assert_eq!(kind, StepKind::Edit);
                assert_eq!(target, "src/a.ts");
                assert_eq!((added, removed), (Some(2), Some(1)));
                assert_eq!(patch.as_deref(), Some(" one\n-two\n+2\n+three\n"));
            }
            e => panic!("{e:?}"),
        }
        // Negative control: a Bash call has no patch and no counts.
        let b = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"ls"}}]}}"#;
        assert!(matches!(
            AgentEvent::parse_line(b),
            AgentEvent::Step {
                patch: None,
                added: None,
                ..
            }
        ));
    }
    #[test]
    fn a_huge_write_is_cut_but_keeps_its_counts() {
        let content = format!("{}\n", "x".repeat(40)).repeat(500);
        let input = serde_json::json!({"file_path":"big.txt","content":content});
        let (patch, added, removed) = edit_patch("Write", &input).unwrap();
        assert_eq!((added, removed), (500, 0));
        assert!(patch.len() <= PATCH_MAX + 16, "{}", patch.len());
        assert!(patch.ends_with("@@ cut\n"));
    }
    #[test]
    fn multi_edit_joins_hunks() {
        let input = serde_json::json!({"file_path":"f","edits":[{"old_string":"a","new_string":"b"},{"old_string":"c","new_string":"d"}]});
        let (patch, added, removed) = edit_patch("MultiEdit", &input).unwrap();
        assert_eq!(patch, "-a\n+b\n@@\n-c\n+d\n");
        assert_eq!((added, removed), (2, 2));
    }
    #[test]
    fn todo_write_becomes_a_plan() {
        let l = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"TodoWrite","input":{"todos":[{"content":"Read the picker","status":"completed"},{"content":"Wire detection","status":"in_progress"},{"content":"Ship","status":"pending"},{"content":"  ","status":"pending"}]}}]}}"#;
        let item = |text: &str, status| PlanItem {
            text: text.into(),
            status,
        };
        assert_eq!(
            AgentEvent::parse_line(l),
            AgentEvent::Plan {
                items: vec![
                    item("Read the picker", PlanStatus::Done),
                    item("Wire detection", PlanStatus::Active),
                    item("Ship", PlanStatus::Pending),
                ]
            }
        );
        let line = crate::json_to_string(&AgentEvent::parse_line(l)).unwrap();
        assert!(line.starts_with(r#"{"type":"plan""#), "{line}");
    }
    /// The `commands` and `mode` lines as docs/CORE-API.md writes them parse as those events and write back the same.
    #[test]
    fn an_agents_commands_and_mode_are_events_of_their_own() {
        let commands = r#"{"type":"commands","commands":[{"name":"review","description":"Review the branch"},{"name":"search","description":"Search the web","hint":"query to search for"}]}"#;
        let ev = AgentEvent::parse_line(commands);
        assert_eq!(
            ev,
            AgentEvent::Commands {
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
            }
        );
        assert_eq!(crate::json_to_string(&ev).unwrap(), commands);
        let mode = r#"{"type":"mode","mode":"architect"}"#;
        let ev = AgentEvent::parse_line(mode);
        assert_eq!(
            ev,
            AgentEvent::Mode {
                mode: "architect".into(),
                name: None,
            }
        );
        assert_eq!(crate::json_to_string(&ev).unwrap(), mode);
    }
    /// A mode the agent listed by name carries it, and a mode line without one (every line before) reads as before.
    #[test]
    fn a_mode_without_a_name_reads_as_before() {
        let named = r#"{"type":"mode","mode":"architect","name":"Architect"}"#;
        let ev = AgentEvent::parse_line(named);
        assert_eq!(
            ev,
            AgentEvent::Mode {
                mode: "architect".into(),
                name: Some("Architect".into()),
            }
        );
        assert_eq!(crate::json_to_string(&ev).unwrap(), named);
        assert_eq!(
            AgentEvent::parse_line(r#"{"type":"mode","mode":"ask"}"#),
            AgentEvent::Mode {
                mode: "ask".into(),
                name: None,
            }
        );
    }
    #[test]
    fn memory_tool_calls_show_their_key_or_query() {
        let l = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"mcp__seq__memory_read","input":{"query":"deploy"}}]}}"#;
        assert!(
            matches!(AgentEvent::parse_line(l), AgentEvent::Step { target, .. } if target == "deploy")
        );
    }
    #[test]
    fn codex_error_notification_is_an_error_unless_it_will_retry() {
        let l = r#"{"method":"error","params":{"error":{"message":"You've hit your usage limit.","codexErrorInfo":"usageLimitExceeded"},"willRetry":false,"threadId":"t","turnId":"u"}}"#;
        assert_eq!(
            AgentEvent::parse_line(l),
            AgentEvent::Error {
                message: "You've hit your usage limit.".into()
            }
        );
        let retry = l.replace("false", "true");
        assert!(matches!(
            AgentEvent::parse_line(&retry),
            AgentEvent::Raw { .. }
        ));
    }
    /// A failed Codex turn is its `error` notification, then a `turn/completed` that still ends the turn: mapping the
    /// latter to an Error would leave the turn without an end until the quiet deadline (POLISH-PLAN 0.1).
    #[test]
    fn a_failed_codex_turn_is_its_error_then_the_end_of_the_turn() {
        let error = r#"{"method":"error","params":{"error":{"message":"unexpected status 500","codexErrorInfo":"internalServerError"},"willRetry":false,"threadId":"t","turnId":"u"}}"#;
        let completed = r#"{"method":"turn/completed","params":{"threadId":"t","turn":{"id":"u","status":"failed","error":{"message":"unexpected status 500"}}}}"#;
        assert_eq!(
            AgentEvent::parse_line(error),
            AgentEvent::Error {
                message: "unexpected status 500".into()
            }
        );
        assert!(matches!(
            AgentEvent::parse_line(completed),
            AgentEvent::Done { .. }
        ));
    }
    #[test]
    fn failover_event_round_trips_with_its_note() {
        let ev = AgentEvent::Failover {
            from: "claude".into(),
            to: "codex".into(),
            note: "Claude hit its limit. Continuing on Codex.".into(),
        };
        let line = crate::json_to_string(&ev).unwrap();
        assert!(line.starts_with(r#"{"type":"failover""#), "{line}");
        assert_eq!(AgentEvent::parse_line(&line), ev);
    }
    #[test]
    fn provider_switch_event_round_trips() {
        let ev = AgentEvent::ProviderSwitch {
            from: "claude".into(),
            to: "codex".into(),
            reason: "limit".into(),
        };
        let line = crate::json_to_string(&ev).unwrap();
        assert!(line.starts_with(r#"{"type":"provider_switch""#), "{line}");
        assert_eq!(AgentEvent::parse_line(&line), ev);
    }
    #[test]
    fn paused_event_round_trips_and_omits_an_absent_switch_target() {
        let ev = AgentEvent::Paused {
            resume_at: 1_893_456_000,
            switch_to: Some("codex".into()),
        };
        let line = crate::json_to_string(&ev).unwrap();
        assert!(line.starts_with(r#"{"type":"paused""#), "{line}");
        assert_eq!(AgentEvent::parse_line(&line), ev);
        let none = AgentEvent::Paused {
            resume_at: 5,
            switch_to: None,
        };
        let line = crate::json_to_string(&none).unwrap();
        assert!(!line.contains("switch_to"), "{line}");
        assert_eq!(AgentEvent::parse_line(&line), none);
    }
    /// A Codex MCP call that failed says why in its first line, as Claude's and ACP's do, so a Web search call the
    /// credits stopped can be marked: from `error.message`, `error` as words, or the result's text. A call Codex reports
    /// completed whose result is `isError` failed too.
    #[test]
    fn a_failed_codex_mcp_call_carries_its_first_line() {
        let words =
            "Firecrawl's free credits are used up until January 1. So this search did not run.";
        let parse = |item: &Value| {
            let line = json!({"method": "item/completed", "params": {"item": item}}).to_string();
            match AgentEvent::parse_line(&line) {
                AgentEvent::Step { status, detail, .. } => (status, detail),
                e => panic!("{e:?}"),
            }
        };
        let with = |extra: Value| {
            let mut item = json!({"type": "mcpToolCall", "id": "m1", "server": "seqc_web_search",
                "tool": "firecrawl_search", "arguments": {"query": "q"}});
            for (k, v) in extra.as_object().unwrap() {
                item[k] = v.clone();
            }
            item
        };
        let said = |t: &str| json!({"content": [{"type": "text", "text": t}]});
        let mut stopped = said(words);
        stopped["isError"] = json!(true);
        for item in [
            with(json!({"status": "failed", "error": {"message": words}})),
            with(json!({"status": "failed", "error": words})),
            with(json!({"status": "failed", "result": said(words)})),
            with(json!({"status": "completed", "result": stopped.clone()})),
            // An empty message is no words: the result's text says why.
            with(json!({"status": "failed", "error": {"message": ""}, "result": stopped})),
        ] {
            assert_eq!(
                parse(&item),
                (StepStatus::Failed, Some(first_error_line(words))),
                "{item}"
            );
        }
        let through = with(json!({"status": "completed", "result": said("three results")}));
        assert_eq!(
            parse(&through),
            (StepStatus::Done, None),
            "control: a call that went through"
        );
    }

    /// A server's words reach the step's detail as plain text: an escape sequence, a bidirectional override and any
    /// other control character are dropped, a tab reads as a space. Control: words with none are unchanged.
    #[test]
    fn a_failed_tools_first_line_carries_no_control_characters() {
        let plain = "Firecrawl's free credits are used up until January 1.";
        assert_eq!(first_error_line(plain), plain, "control");
        for (raw, want) in [
            (
                "\u{1b}[31mOut of credits\u{1b}[0m now",
                "Out of credits now",
            ),
            (
                "\u{1b}]8;;https://x.test\u{7}link\u{1b}]8;;\u{7} here",
                "link here",
            ),
            ("pay \u{202e}moc.live\u{202c} now", "pay moc.live now"),
            ("a\u{2066}b\u{2069}c\u{200f}d", "abcd"),
            ("bell\u{7}\u{0}\u{8}s", "bells"),
            ("tab\there", "tab here"),
        ] {
            assert_eq!(first_error_line(raw), want, "{raw:?}");
        }
    }

    #[test]
    fn codex_harness_tool_calls_read_as_what_they_did() {
        let item = |tool: &str, args: &str, status: &str| {
            format!(
                r#"{{"method":"item/completed","params":{{"item":{{"type":"mcpToolCall","id":"m1","server":"seq","tool":"{tool}","status":"{status}","arguments":{args}}}}}}}"#
            )
        };
        let label = |l: &str| match AgentEvent::parse_line(l) {
            AgentEvent::Step {
                label,
                target,
                status,
                kind,
                ..
            } => (label, target, status, kind),
            e => panic!("{e:?}"),
        };
        let (l, t, st, k) = label(&item(
            "artifact",
            r#"{"title":"Landing page","kind":"html","content":"<h1>x</h1>"}"#,
            "completed",
        ));
        assert_eq!(
            (l.as_str(), t.as_str(), st, k),
            (
                "Published artifact",
                "Landing page",
                StepStatus::Done,
                StepKind::Tool
            )
        );
        // An update by id, arguments sent as a JSON string, a failed call.
        let (l, t, st, _) = label(&item(
            "artifact",
            r#""{\"id\":\"landing-page\",\"kind\":\"html\",\"content\":\"x\"}""#,
            "failed",
        ));
        assert_eq!(
            (l.as_str(), t.as_str(), st),
            ("Updated artifact", "landing-page", StepStatus::Failed)
        );
        let (l, t, _, _) = label(&item(
            "show",
            r#"{"kind":"chart","data":{"title":"Tokens per day"}}"#,
            "completed",
        ));
        assert_eq!((l.as_str(), t.as_str()), ("Showed chart", "Tokens per day"));
        // Negative control: another server's tool is named with its server.
        let other = item("search", r#"{}"#, "completed").replace("\"seq\"", "\"linear\"");
        assert_eq!(label(&other).0, "Used search in linear");
    }
    /// A step stored before exit codes existed still loads, with nothing invented; the new fields round-trip; the output
    /// itself is never written out (it is for this machine's proof store only).
    #[test]
    fn a_step_keeps_its_exit_code_hash_and_time_and_an_old_step_still_loads() {
        let old = r#"{"type":"step","kind":"term","label":"Ran","target":"cargo test","status":"done","id":"t1"}"#;
        match AgentEvent::parse_line(old) {
            AgentEvent::Step {
                exit_code,
                output_hash,
                duration_ms,
                output,
                ..
            } => assert_eq!(
                (exit_code, output_hash, duration_ms, output),
                (None, None, None, None)
            ),
            e => panic!("{e:?}"),
        }
        let ev = AgentEvent::Step {
            place: None,
            kind: StepKind::Term,
            label: "Ran".into(),
            target: "cargo test".into(),
            status: StepStatus::Failed,
            id: Some("t1".into()),
            detail: None,
            added: None,
            removed: None,
            patch: None,
            exit_code: Some(101),
            output_hash: Some("ab".repeat(32)),
            duration_ms: Some(1200),
            output: Some("test result: FAILED. token=s3cret".into()),
            output_bytes: None,
            tool: None,
            result: None,
        };
        let line = crate::json_to_string(&ev).unwrap();
        assert!(line.contains(r#""exit_code":101"#), "{line}");
        assert!(line.contains(r#""duration_ms":1200"#), "{line}");
        assert!(
            !line.contains("FAILED") && !line.contains("output\""),
            "{line}"
        );
        let back = AgentEvent::parse_line(&line);
        let AgentEvent::Step {
            exit_code, output, ..
        } = back
        else {
            panic!("{back:?}")
        };
        assert_eq!((exit_code, output), (Some(101), None));
    }

    /// Codex says how a command ended (app-server camelCase, `exec --json` snake_case): the exit code, the time and the
    /// output's hash are kept, a non-zero exit is a failed step, and a field Codex leaves null stays absent.
    #[test]
    fn codex_command_results_carry_exit_code_duration_and_output_hash() {
        let app = r#"{"method":"item/completed","params":{"item":{"type":"commandExecution","id":"c1","command":"cargo test","cwd":"/w","status":"failed","commandActions":[],"aggregatedOutput":"test result: FAILED. 1 passed; 1 failed","exitCode":101,"durationMs":5321}}}"#;
        let AgentEvent::Step {
            status,
            exit_code,
            duration_ms,
            output_hash,
            output,
            target,
            result,
            ..
        } = AgentEvent::parse_line(app)
        else {
            panic!()
        };
        assert_eq!(target, "cargo test");
        assert_eq!(result.as_deref(), Some("1 failed, 1 passed"));
        assert_eq!(
            (status, exit_code, duration_ms),
            (StepStatus::Failed, Some(101), Some(5321))
        );
        assert_eq!(
            output_hash.as_deref(),
            Some(crate::proof::sha256_hex(b"test result: FAILED. 1 passed; 1 failed").as_str())
        );
        assert_eq!(
            output.as_deref(),
            Some("test result: FAILED. 1 passed; 1 failed")
        );
        let exec = r#"{"type":"item.completed","item":{"type":"command_execution","command":"ls","aggregated_output":"a\n","exit_code":0,"status":"completed"}}"#;
        assert!(matches!(
            AgentEvent::parse_line(exec),
            AgentEvent::Step {
                status: StepStatus::Done,
                exit_code: Some(0),
                duration_ms: None,
                output_hash: Some(_),
                ..
            }
        ));
        // Negative control: a command still running (exit code null, no output) invents nothing.
        let open = r#"{"method":"item/completed","params":{"item":{"type":"commandExecution","id":"c2","command":"sleep 9","cwd":"/w","status":"inProgress","commandActions":[],"aggregatedOutput":null,"exitCode":null,"durationMs":null}}}"#;
        assert!(matches!(
            AgentEvent::parse_line(open),
            AgentEvent::Step {
                status: StepStatus::Done,
                exit_code: None,
                duration_ms: None,
                output_hash: None,
                output: None,
                output_bytes: None,
                ..
            }
        ));
    }

    /// A Codex reasoning item shows its summary parts (else its raw content parts) as paragraphs; `exec --json` keeps its
    /// one `text`, and a reasoning item with nothing in it shows nothing.
    #[test]
    fn codex_reasoning_shows_its_summary_or_content_parts() {
        let item = |body: &str| {
            format!(
                r#"{{"method":"item/completed","params":{{"item":{{"type":"reasoning","id":"rs_1",{body}}}}}}}"#
            )
        };
        let thinking = |l: &str| match AgentEvent::parse_line(l) {
            AgentEvent::Thinking { text } => Some(text),
            _ => None,
        };
        assert_eq!(
            thinking(&item(
                r#""summary":["Reading the parser"," Planning the fix "],"content":["raw"]"#
            ))
            .as_deref(),
            Some("Reading the parser\n\nPlanning the fix")
        );
        assert_eq!(
            thinking(&item(r#""summary":[],"content":["Step one","Step two"]"#)).as_deref(),
            Some("Step one\n\nStep two")
        );
        assert_eq!(
            thinking(
                r#"{"type":"item.completed","item":{"type":"reasoning","text":"exec thought"}}"#
            )
            .as_deref(),
            Some("exec thought")
        );
        // Negative control: an empty reasoning item is no Thinking at all.
        assert_eq!(thinking(&item(r#""summary":[],"content":[]"#)), None);
    }

    /// A Codex command or tool call is a running step from its `item/started`, with the id its `item/completed` carries;
    /// a message or reasoning that starts shows nothing yet.
    #[test]
    fn a_started_codex_item_is_a_running_step_with_its_id() {
        let started = |item: &str| {
            AgentEvent::parse_line(&format!(
                r#"{{"method":"item/started","params":{{"threadId":"t","turnId":"u","item":{item}}}}}"#
            ))
        };
        let completed = |item: &str| {
            AgentEvent::parse_line(&format!(
                r#"{{"method":"item/completed","params":{{"threadId":"t","turnId":"u","item":{item}}}}}"#
            ))
        };
        let head = |e: AgentEvent| match e {
            AgentEvent::Step {
                status,
                id,
                label,
                target,
                exit_code,
                ..
            } => (status, id, label, target, exit_code),
            e => panic!("{e:?}"),
        };
        let cmd = r#"{"type":"commandExecution","id":"c1","command":"cargo test","cwd":"/w","status":"inProgress","commandActions":[],"aggregatedOutput":null,"exitCode":null,"durationMs":null}"#;
        assert_eq!(
            head(started(cmd)),
            (
                StepStatus::Running,
                Some("c1".into()),
                "Ran".into(),
                "cargo test".into(),
                None
            )
        );
        let done = cmd
            .replace(r#""status":"inProgress""#, r#""status":"completed""#)
            .replace(r#""exitCode":null"#, r#""exitCode":0"#);
        assert_eq!(
            head(completed(&done)),
            (
                StepStatus::Done,
                Some("c1".into()),
                "Ran".into(),
                "cargo test".into(),
                Some(0)
            )
        );
        let call = r#"{"type":"mcpToolCall","id":"m1","server":"linear","tool":"search","status":"inProgress","arguments":{}}"#;
        assert_eq!(head(started(call)).0, StepStatus::Running);
        assert_eq!(head(started(call)).1.as_deref(), Some("m1"));
        let patch = r#"{"type":"fileChange","id":"f1","status":"inProgress","changes":[{"path":"src/a.rs","kind":{"type":"add"},"diff":"x\n"}]}"#;
        assert_eq!(
            head(started(patch)),
            (
                StepStatus::Running,
                Some("f1:src/a.rs".into()),
                "Edited".into(),
                "src/a.rs".into(),
                None
            )
        );
        assert_eq!(head(completed(patch)).1.as_deref(), Some("f1:src/a.rs"));
        // Negative controls: a message or reasoning that starts is not a step and not an empty reply.
        for quiet in [
            r#"{"type":"agentMessage","id":"a1","text":""}"#,
            r#"{"type":"reasoning","id":"r1","summary":[],"content":[]}"#,
        ] {
            assert!(matches!(started(quiet), AgentEvent::Raw { .. }), "{quiet}");
        }
    }

    /// Codex's plan (`turn/plan/updated`) is the agent's to-do list: `inProgress` (or `in_progress`) is active, `completed`
    /// done, anything else pending; an empty step is dropped.
    #[test]
    fn a_codex_plan_update_is_a_plan() {
        let l = r#"{"method":"turn/plan/updated","params":{"threadId":"t","turnId":"u","explanation":null,"plan":[{"step":"Read","status":"completed"},{"step":"Fix","status":"inProgress"},{"step":"Ship","status":"in_progress"},{"step":"Test","status":"pending"},{"step":" ","status":"pending"}]}}"#;
        let item = |text: &str, status| PlanItem {
            text: text.into(),
            status,
        };
        assert_eq!(
            AgentEvent::parse_line(l),
            AgentEvent::Plan {
                items: vec![
                    item("Read", PlanStatus::Done),
                    item("Fix", PlanStatus::Active),
                    item("Ship", PlanStatus::Active),
                    item("Test", PlanStatus::Pending),
                ]
            }
        );
    }

    #[test]
    fn context_signal_codex_boundaries_and_missing_total() {
        for (method, running) in [
            ("item/started", true),
            ("item/completed", false),
            ("thread/compacted", false),
        ] {
            let line =
                serde_json::json!({"method":method,"params":{"item":{"type":"contextCompaction"}}});
            let event = serde_json::to_value(AgentEvent::parse_line(&line.to_string())).unwrap();
            assert_eq!(event["type"], "compaction");
            assert_eq!(event["running"], running);
        }
        let line = r#"{"method":"thread/tokenUsage/updated","params":{"tokenUsage":{"last":{"inputTokens":20,"outputTokens":5,"reasoningOutputTokens":3}}}}"#;
        assert!(matches!(
            AgentEvent::parse_line(line),
            AgentEvent::Usage {
                context_tokens: 25,
                ..
            }
        ));
    }

    /// Codex's `thread/tokenUsage/updated` is the usage of its last model call (`last`; `total` is the thread's sum so
    /// far): input without its cached part, the cached part as cache reads, the call's input and output as the context.
    #[test]
    fn codex_token_usage_is_the_last_calls_usage() {
        let l = r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"t","turnId":"u","tokenUsage":{"total":{"totalTokens":9000,"inputTokens":8000,"cachedInputTokens":6000,"outputTokens":1000,"reasoningOutputTokens":400},"last":{"totalTokens":1650,"inputTokens":1200,"cachedInputTokens":800,"outputTokens":450,"reasoningOutputTokens":300},"modelContextWindow":272000}}}"#;
        let parsed = AgentEvent::parse_line(l);
        assert!(serde_json::to_value(&parsed)
            .unwrap()
            .get("calls")
            .is_none());
        assert_eq!(
            serde_json::to_value(&parsed).unwrap()["reasoning_tokens"],
            300,
            "the event carries the reasoning tokens Codex reported"
        );
        assert_eq!(
            parsed,
            AgentEvent::Usage {
                input_tokens: 400,
                output_tokens: 450,
                cache_read_tokens: 800,
                cache_creation_tokens: 0,
                reasoning_tokens: 300,
                context_tokens: 1650, // The generated output occupies context too.
                context_window: 272_000,
                calls: [("codex:t:9000".into(), [400, 450, 0, 800, 300])].into(),
                cost_micro_usd: None,
            }
        );
        // A window Codex does not know is 0, never guessed.
        let unknown = l.replace("272000", "null");
        assert!(matches!(
            AgentEvent::parse_line(&unknown),
            AgentEvent::Usage {
                context_window: 0,
                cost_micro_usd: None,
                ..
            }
        ));
        // Negative control: a notification without usage is no Usage.
        let empty =
            r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"t","turnId":"u"}}"#;
        assert!(matches!(
            AgentEvent::parse_line(empty),
            AgentEvent::Raw { .. }
        ));
    }

    #[test]
    fn codex_message() {
        let l = r#"{"type":"item.completed","item":{"type":"agent_message","text":"ok"}}"#;
        assert_eq!(
            AgentEvent::parse_line(l),
            AgentEvent::Text {
                delta: "ok".into(),
                phase: None
            }
        );
    }

    /// A text event keeps the phase its agent declared on the wire, stored and sent on; a whole Codex message that did not
    /// stream carries its item's own. No phase, null, or a phase this build does not know is undeclared: the event stays
    /// (never Raw) and says nothing it was not told.
    #[test]
    fn a_text_event_carries_its_declared_phase() {
        let json = |ev: &AgentEvent| serde_json::to_value(ev).unwrap();
        for phase in ["commentary", "partial_answer", "final_answer"] {
            let line = format!(r#"{{"type":"text","delta":"ok","phase":"{phase}"}}"#);
            assert_eq!(
                json(&AgentEvent::parse_line(&line)),
                serde_json::json!({"type": "text", "delta": "ok", "phase": phase})
            );
            let item = format!(
                r#"{{"method":"item/completed","params":{{"item":{{"type":"agentMessage","id":"m","text":"ok","phase":"{phase}"}}}}}}"#
            );
            assert_eq!(json(&AgentEvent::parse_line(&item))["phase"], phase);
        }
        for line in [
            r#"{"type":"text","delta":"ok"}"#,
            r#"{"type":"text","delta":"ok","phase":null}"#,
            r#"{"type":"text","delta":"ok","phase":"summary"}"#,
            r#"{"method":"item/completed","params":{"item":{"type":"agentMessage","id":"m","text":"ok","phase":null}}}"#,
        ] {
            assert_eq!(
                json(&AgentEvent::parse_line(line)),
                serde_json::json!({"type": "text", "delta": "ok"}),
                "{line}"
            );
        }
    }
}
