//! Transcript formats and the directories reserved for session logs. Usage accounting never calls this reader.
use crate::{
    claude, codex, omp,
    talk::{Desk, begun},
    words::Folder,
};
use nova_model::{Body, Call, CallState, Ms, Said, Sent, SessionRow, Tool, Who, clip, plain_line};
use serde_json::Value;
use std::path::Path;

pub const ROOTS: [(&str, &str, usize); 6] = [
    ("claude", ".claude/projects", 1),
    ("codex", ".codex/sessions", 3),
    ("codex", ".codex/archived_sessions", 3),
    ("omp", ".omp/agent/sessions", 2),
    ("grok", ".grok/sessions", 2),
    ("grok", ".grok/agent-host/sessions", 2),
];

pub fn accepts(agent: &str, name: &str) -> bool {
    match agent {
        "grok" => name == "updates.jsonl",
        "codex" => name.starts_with("rollout-") && (name.ends_with(".jsonl") || name.ends_with(".jsonl.zst")),
        _ => name.ends_with(".jsonl") && !name.starts_with("agent-"),
    }
}

pub fn label(agent: &str) -> &str {
    match agent {
        "claude" => claude::LABEL,
        "codex" => codex::LABEL,
        "omp" => omp::LABEL,
        "grok" => "Grok Build",
        other => other,
    }
}

pub fn can_fork(agent: &str) -> bool {
    matches!(agent, "codex" | "claude")
}

pub fn provider(name: &str) -> Option<&'static str> {
    match name {
        "claudeAgent" | "claude" => Some("claude"),
        "codex" => Some("codex"),
        "omp" => Some("omp"),
        _ => None,
    }
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default().trim()
}

fn at(v: &Value) -> Option<Ms> {
    if let Some(n) = v.as_f64() {
        return Some(if n < 1e12 { n * 1000. } else { n } as Ms);
    }
    chrono::DateTime::parse_from_rfc3339(text(v)).ok().map(|d| d.timestamp_millis())
}

#[derive(Default)]
pub struct Transcript {
    pub row: SessionRow,
    at: Ms,
    user_events: bool,
    agent_events: bool,
    named_by_event: bool,
}

impl Transcript {
    pub fn new(agent: &str, path: &Path) -> Self {
        let mut talk = Self::default();
        talk.row.agent = agent.into();
        if agent == "claude" {
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            if uuid::Uuid::parse_str(&stem).is_ok() {
                talk.row.session = stem.into_owned();
            }
        }
        talk
    }

    // Some releases wrote one kind of event and left the other side in response items.
    pub fn needs_events(&self) -> bool {
        self.row.agent == "codex" && !(self.user_events && self.agent_events)
    }

    pub fn event(&mut self, v: &Value) {
        if v["type"] == "event_msg" {
            match text(&v["payload"]["type"]) {
                "user_message" => self.user_events = true,
                "agent_message" => self.agent_events = true,
                _ => {}
            }
        }
    }

    pub fn record<E>(&mut self, v: &Value, emit: &mut dyn FnMut(Ms, Body) -> Result<(), E>) -> Result<bool, E> {
        let kind = text(&v["type"]);
        let p = &v["payload"];
        let m = &v["message"];
        let params = &v["params"];
        let update = &params["update"];
        self.event(v);
        let row = &mut self.row;
        if row.agent == "claude" && ["isMeta", "isSidechain", "isCompactSummary"].iter().any(|key| v[*key] == true) {
            return Ok(true);
        }
        if row.agent == "codex" && kind == "event_msg" && p["type"] == "user_message" && !self.named_by_event {
            row.name.clear();
            self.named_by_event = true;
        }
        if let Some(when) =
            at(&v["timestamp"]).or_else(|| at(&p["timestamp"])).or_else(|| at(&params["_meta"]["agentTimestampMs"]))
        {
            self.at = when;
            if row.start == 0 || when < row.start {
                row.start = when;
            }
            row.end = row.end.max(when);
        }
        let native = match row.agent.as_str() {
            "claude" => text(&v["sessionId"]),
            "codex" if kind == "session_meta" => p["id"].as_str().unwrap_or_else(|| text(&p["session_id"])),
            "omp" if kind == "session" => text(&v["id"]),
            "grok" => text(&params["sessionId"]),
            _ => "",
        };
        if row.session.is_empty() && !native.is_empty() {
            row.session = native.into();
        }
        if row.folder.is_empty() {
            if let Some(folder) =
                [&v["cwd"], &p["cwd"], &params["cwd"], &update["cwd"]].into_iter().find_map(Value::as_str)
            {
                row.folder = folder.into();
            }
        }
        if let Some(model) = [&m["model"], &p["model"], &v["model"], &v["modelId"], &update["modelId"]]
            .into_iter()
            .find_map(Value::as_str)
        {
            row.model = clip(model, 150);
        }
        let mut say = |role: &str, s: &str, part: &Value| -> Result<bool, E> {
            if s.trim().is_empty() {
                return Ok(false);
            }
            let body = match role {
                "user" => {
                    if generated(&row.agent, s.trim_start()) {
                        return Ok(true);
                    }
                    if row.name.is_empty() {
                        row.name = clip(&plain_line(s), 120);
                    }
                    Body::Said(Said {
                        by: Who::Me,
                        text: s.into(),
                        files: vec![],
                        pick: None,
                        sent: Sent::Taken,
                        answers: vec![],
                        left_out: false,
                    })
                }
                "assistant" => Body::Words { text: s.into(), done: true },
                "call" => Body::Call(step(&row.agent, &row.folder, s, part)),
                _ => return Ok(false),
            };
            emit(self.at, body)?;
            Ok(true)
        };
        let (role, content) = match (row.agent.as_str(), kind) {
            ("claude", "custom-title" | "ai-title") => {
                let title = text(&v["customTitle"]);
                let title = if title.is_empty() { text(&v["aiTitle"]) } else { title };
                if !title.is_empty() {
                    row.name = clip(title, 120);
                }
                return Ok(!title.is_empty());
            }
            ("claude", "user" | "assistant") => (kind, &m["content"]),
            ("omp", "message") => (text(&m["role"]), &m["content"]),
            ("omp", "session" | "model_change" | "model_usage" | "thinking_level_change") => return Ok(true),
            ("codex", "session_meta" | "turn_context") => return Ok(true),
            ("codex", "event_msg") => {
                return match text(&p["type"]) {
                    "user_message" | "agent_message" => {
                        say(if p["type"] == "user_message" { "user" } else { "assistant" }, text(&p["message"]), p)
                    }
                    "token_count" | "task_started" | "task_complete" | "agent_reasoning" | "turn_aborted" => Ok(true),
                    _ => Ok(false),
                };
            }
            ("codex", "response_item") => match text(&p["type"]) {
                "function_call" | "custom_tool_call" => return say("call", text(&p["name"]), p),
                "web_search_call" => return say("call", "Web search", p),
                "function_call_output" | "custom_tool_call_output" | "reasoning" => return Ok(true),
                "message" => {
                    let role = text(&p["role"]);
                    if matches!(role, "developer" | "system") {
                        return Ok(true);
                    }
                    if role == "user" && self.user_events || role == "assistant" && self.agent_events {
                        return Ok(true);
                    }
                    (role, &p["content"])
                }
                _ => return Ok(false),
            },
            ("grok", _) => {
                return match text(&update["sessionUpdate"]) {
                    "user_message_chunk" => say("user", text(&update["content"]["text"]), update),
                    "agent_message_chunk" => say("assistant", text(&update["content"]["text"]), update),
                    "tool_call" => say("call", text(&update["title"]), update),
                    "tool_call_update" | "turn_completed" | "agent_thought_chunk" => Ok(true),
                    _ => Ok(false),
                };
            }
            _ => return Ok(false),
        };
        if let Some(s) = content.as_str() {
            return say(role, s, content);
        }
        let Some(parts) = content.as_array() else { return Ok(false) };
        let mut known = !parts.is_empty();
        for part in parts {
            known &= match text(&part["type"]) {
                "text" | "input_text" | "output_text" => say(role, part["text"].as_str().unwrap_or_default(), part)?,
                "tool_use" | "toolCall" => say("call", text(&part["name"]), part)?,
                "thinking" | "redacted_thinking" | "tool_result" => true,
                _ => false,
            };
        }
        Ok(known)
    }
}

fn generated(agent: &str, s: &str) -> bool {
    let wrappers: &[&str] = match agent {
        "claude" => &[
            "<command-name>",
            "<command-message>",
            "<local-command-stdout>",
            "<local-command-stderr>",
            "<local-command-caveat>",
            "<system-reminder>",
            "<task-notification>",
        ],
        "codex" => &[
            "# AGENTS.md instructions",
            "<environment_context>",
            "<INSTRUCTIONS>",
            "<permissions instructions>",
            "<turn_aborted>",
            "<skill>",
        ],
        _ => &[],
    };
    wrappers.iter().any(|prefix| s.starts_with(prefix))
}

fn step(agent: &str, folder: &str, name: &str, part: &Value) -> Call {
    let desk = Desk::new(Folder::recorded(folder));
    let mut call = match agent {
        "claude" => claude::call_of(name, &part["input"], &desk),
        "omp" => begun(omp::what(name, &part["arguments"], &desk)),
        "codex" if part["type"] == "web_search_call" => begun((Tool::Web, text(&part["action"]["query"]).into())),
        "codex" => {
            let args: Value = serde_json::from_str(text(&part["arguments"])).unwrap_or_default();
            match name {
                "exec_command" | "shell_command" | "shell" => {
                    let command = if let Some(parts) = args["command"].as_array() {
                        parts.iter().map(text).collect::<Vec<_>>().join(" ")
                    } else {
                        args["cmd"].as_str().unwrap_or_else(|| text(&args["command"])).to_owned()
                    };
                    begun(codex::ran(&serde_json::json!({"command":command}), &desk))
                }
                "apply_patch" => begun(omp::what(name, part, &desk)),
                _ => begun((Tool::Other(clip(name, 100)), String::new())),
            }
        }
        _ => begun((Tool::Other(clip(name, 100)), String::new())),
    };
    call.state = CallState::Done;
    call.target = clip(&plain_line(&call.target), 200);
    call
}
