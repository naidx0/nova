//! What was said in a session that another program wrote down: the places of those logs, and what each line of them says. Only
//! what a person and their agent said comes over, and of a step what it was. Never what it was given or what it gave back.
use crate::{
    acp, claude, codex, omp,
    talk::{Desk, begun},
    words::Folder,
};
use nova_model::{Body, Call, CallState, Ms, Said, Sent, SessionRow, Tool, Who, clip, plain_line};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Where each program keeps its logs: the word that moves its folder, that folder at home, where they lie in it and how deep.
const PLACES: [(&str, &str, &str, &str, usize); 6] = [
    ("claude", "CLAUDE_CONFIG_DIR", ".claude", "projects", 1),
    ("codex", "CODEX_HOME", ".codex", "sessions", 3),
    ("codex", "CODEX_HOME", ".codex", "archived_sessions", 3),
    ("omp", "PI_CODING_AGENT_DIR", ".omp/agent", "sessions", 2),
    ("grok", "GROK_HOME", ".grok", "sessions", 2),
    ("grok", "GROK_HOME", ".grok", "agent-host/sessions", 2),
];

/// The agent, the folder and how deep to look in it. `moved`: the person can have moved them.
pub fn places(home: &Path, moved: bool) -> impl Iterator<Item = (&'static str, PathBuf, usize)> {
    PLACES.into_iter().map(move |(agent, word, usual, below, deep)| {
        let own = std::env::var_os(word).filter(|_| moved).map(PathBuf::from);
        (agent, own.unwrap_or_else(|| home.join(usual)).join(below), deep)
    })
}

/// Whether a file with this name is a log. No other is opened.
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

/// Whether its program goes on in a copy. The others would go on in the original, so theirs are only to be read.
pub fn copies(agent: &str) -> bool {
    matches!(agent, "codex" | "claude")
}

/// How T3 Code calls it.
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

/// When, in seconds, milliseconds or words.
fn at(v: &Value) -> Option<Ms> {
    if let Some(n) = v.as_f64() {
        return Some(if n < 1e12 { n * 1000. } else { n } as Ms);
    }
    chrono::DateTime::parse_from_rfc3339(text(v)).ok().map(|d| d.timestamp_millis())
}

/// One log as it is read, line by line.
#[derive(Default)]
pub struct Transcript {
    pub row: SessionRow,
    /// So many lines said something that nobody here knows.
    pub unknown: u64,
    /// Another agent began it, and the person never spoke there.
    pub helps: bool,
    at: Ms,
    /// Codex wrote what the person said twice, and in some versions only one side so. Its events are what stood on the screen.
    user_events: bool,
    agent_events: bool,
    named_by_event: bool,
    /// A message that comes in pieces, and whether the person said it.
    piece: Option<(bool, Ms, String)>,
}

/// Who gets what a line says.
pub type Emit<'a, E> = &'a mut dyn FnMut(Ms, Body) -> Result<(), E>;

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

    /// Whether it is still to be seen which side stands in events.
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

    /// The next line. Nothing: it is none that anybody could read.
    pub fn line<E>(&mut self, v: Option<&Value>, emit: Emit<'_, E>) -> Result<(), E> {
        let known = if let Some(v) = v { self.record(v, emit)? } else { false };
        self.unknown += u64::from(!known);
        Ok(())
    }

    /// The log is over.
    pub fn end<E>(&mut self, emit: Emit<'_, E>) -> Result<(), E> {
        let Some((person, at, said)) = self.piece.take() else { return Ok(()) };
        self.at = at;
        self.says(if person { "user" } else { "assistant" }, &said, emit).map(drop)
    }

    fn says<E>(&mut self, role: &str, said: &str, emit: Emit<'_, E>) -> Result<bool, E> {
        if said.trim().is_empty() {
            return Ok(false);
        }
        let body = match role {
            "user" => {
                let said = own(said);
                if said.is_empty() {
                    return Ok(true);
                }
                if self.row.name.is_empty() {
                    self.row.name = clip(&plain_line(&said), 120);
                }
                Body::Said(Said {
                    by: Who::Me,
                    text: said,
                    files: vec![],
                    pick: None,
                    sent: Sent::Taken,
                    answers: vec![],
                    left_out: false,
                    chosen: Default::default(),
                })
            }
            "assistant" => Body::Words { text: said.into(), done: true },
            _ => return Ok(false),
        };
        emit(self.at, body)?;
        Ok(true)
    }

    fn calls<E>(&mut self, name: &str, part: &Value, emit: Emit<'_, E>) -> Result<bool, E> {
        if name.is_empty() {
            return Ok(false);
        }
        emit(self.at, Body::Call(step(&self.row.agent, &self.row.folder, name, part)))?;
        Ok(true)
    }

    /// Grok Build writes a message down as it comes, some letters at a time. All of them together end where a window could no
    /// longer hold them.
    fn piece<E>(&mut self, person: bool, more: &str, emit: Emit<'_, E>) -> Result<bool, E> {
        match &mut self.piece {
            Some((same, _, said)) if *same == person => {
                let room = LONGEST.saturating_sub(said.len());
                if more.len() <= room {
                    said.push_str(more);
                } else if !said.ends_with(CUT) {
                    said.push_str(&more[..more.floor_char_boundary(room)]);
                    said.push_str(CUT);
                }
            }
            _ => {
                let at = self.at;
                self.end(emit)?;
                self.piece = Some((person, at, more.into()));
                self.at = at;
            }
        }
        Ok(true)
    }

    fn record<E>(&mut self, v: &Value, emit: Emit<'_, E>) -> Result<bool, E> {
        let kind = text(&v["type"]);
        let [p, m, params] = ["payload", "message", "params"].map(|name| &v[name]);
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
        let when = [&v["timestamp"], &p["timestamp"], &params["_meta"]["agentTimestampMs"]].into_iter().find_map(at);
        if let Some(when) = when {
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
        if row.session.is_empty() {
            row.session = native.into();
            // The first one tells of itself, those behind it of where it came from.
            self.helps =
                kind == "session_meta" && (!p["source"]["subagent"].is_null() || p["thread_source"] == "subagent");
        }
        if row.folder.is_empty()
            && let Some(folder) =
                [&v["cwd"], &p["cwd"], &params["cwd"], &update["cwd"]].into_iter().find_map(Value::as_str)
        {
            row.folder = folder.into();
        }
        let models = [&m["model"], &p["model"], &v["model"], &v["modelId"], &update["modelId"]];
        if let Some(model) = models.into_iter().find_map(Value::as_str) {
            row.model = clip(model, 150);
        }
        let (role, content) = match (row.agent.as_str(), kind) {
            ("claude", "custom-title" | "ai-title") => {
                let title = ["customTitle", "aiTitle"].map(|it| text(&v[it])).into_iter().find(|it| !it.is_empty());
                if let Some(title) = title {
                    row.name = clip(&plain_line(title), 120);
                }
                return Ok(title.is_some());
            }
            // What it keeps for itself beside the talk.
            ("claude", "summary" | "system" | "progress" | "file-history-snapshot" | "queue-operation") => {
                return Ok(true);
            }
            ("claude", "user" | "assistant") => (kind, &m["content"]),
            ("omp", "message") => (text(&m["role"]), &m["content"]),
            ("omp", "session" | "model_change" | "model_usage" | "thinking_level_change") => return Ok(true),
            ("codex", "session_meta" | "turn_context" | "compacted") => return Ok(true),
            ("codex", "event_msg") => {
                return match text(&p["type"]) {
                    "user_message" => self.says("user", text(&p["message"]), emit),
                    "agent_message" => self.says("assistant", text(&p["message"]), emit),
                    "token_count" | "task_started" | "task_complete" | "agent_reasoning" | "turn_aborted" => Ok(true),
                    _ => Ok(false),
                };
            }
            ("codex", "response_item") => match text(&p["type"]) {
                "function_call" | "custom_tool_call" => return self.calls(text(&p["name"]), p, emit),
                "web_search_call" => return self.calls("web_search", p, emit),
                "function_call_output" | "custom_tool_call_output" | "reasoning" => return Ok(true),
                "message" => {
                    let role = text(&p["role"]);
                    let twice = role == "user" && self.user_events || role == "assistant" && self.agent_events;
                    if twice || matches!(role, "developer" | "system") {
                        return Ok(true);
                    }
                    (role, &p["content"])
                }
                _ => return Ok(false),
            },
            ("grok", _) => {
                let more = update["content"]["text"].as_str().unwrap_or_default();
                match text(&update["sessionUpdate"]) {
                    "user_message_chunk" => return self.piece(true, more, emit),
                    "agent_message_chunk" => return self.piece(false, more, emit),
                    is => {
                        let at = self.at;
                        self.end(emit)?;
                        self.at = at;
                        return match is {
                            "tool_call" => self.calls(text(&update["title"]), update, emit),
                            "tool_call_update" | "turn_completed" | "agent_thought_chunk" => Ok(true),
                            _ => Ok(false),
                        };
                    }
                }
            }
            _ => return Ok(false),
        };
        if let Some(s) = content.as_str() {
            return self.says(role, s, emit);
        }
        let Some(parts) = content.as_array() else { return Ok(false) };
        let mut known = !parts.is_empty();
        for part in parts {
            known &= match text(&part["type"]) {
                "text" | "input_text" | "output_text" => {
                    self.says(role, part["text"].as_str().unwrap_or_default(), emit)?
                }
                "tool_use" | "toolCall" => self.calls(text(&part["name"]), part, emit)?,
                "thinking" | "redacted_thinking" | "tool_result" => true,
                _ => false,
            };
        }
        Ok(known)
    }
}

/// A message in pieces is no longer than this. In a line to a window one letter can take six, and that line holds 16 MB.
const LONGEST: usize = 2 << 20;
const CUT: &str = "\n\n(The rest was too long and did not come over.)";

/// What these programs write in the place of the person's words, and not in a tag.
const THEIRS: [&str; 5] = [
    "# AGENTS.md instructions",
    "This session is being continued from a previous conversation",
    "Another language model started to solve this problem",
    "Caveat: The messages below were generated by the user while running local commands",
    "[Request interrupted by user",
];
/// Tags of theirs. One of these that has no end goes on to the end of the text.
const TAGS: [&str; 7] = [
    "bash-",
    "local-command-",
    "command-",
    "user_shell_command",
    "system-reminder",
    "task-notification",
    "environment_context",
];

/// The name of the tag that begins here.
fn tag(s: &str) -> Option<&str> {
    let s = s.strip_prefix('<')?;
    let end = s.find(|c: char| !c.is_ascii_alphanumeric() && !"-_:".contains(c)).unwrap_or(s.len());
    s.starts_with(|c: char| c.is_ascii_alphabetic()).then_some(&s[..end])
}

/// What the person wrote themselves. A command that they ran with "!", what it gave back, and all that a program tells its
/// model stand in the log as words of the person, and a key can be in there. So what begins with a tag is not theirs, also when
/// nobody here knows that tag: rather one line too few. Within their words a part between two tags such as those goes.
fn own(said: &str) -> String {
    let mut rest = said.trim();
    // Codex in an editor: the open files and what is marked there stand before it.
    if rest.starts_with("# Context from my IDE") {
        rest = rest.split_once("## My request for Codex:").map_or("", |it| it.1).trim();
    }
    if tag(rest).is_some() || THEIRS.iter().any(|it| rest.starts_with(it)) {
        return String::new();
    }
    let (mut own, mut looked) = (String::new(), 0);
    while let Some(at) = rest.find('<') {
        let (before, from) = rest.split_at(at);
        own += before;
        let name = tag(from).filter(|it| it.contains(['-', '_'])).unwrap_or_default();
        // The last end: what a command gave back can have one in it.
        let end = format!("</{name}>");
        looked += usize::from(!name.is_empty());
        rest = match (!name.is_empty()).then(|| from.rfind(&end)).flatten() {
            // Each looks through all that is left. A text made of such tags would never be through.
            _ if looked > 200 => "",
            Some(at) => &from[at + end.len()..],
            None if TAGS.iter().any(|it| name.starts_with(it)) => "",
            None => {
                own.push('<');
                &from[1..]
            }
        };
    }
    own += rest;
    own.trim().into()
}

/// A step that is over. Its command, its address or what it searched for can have a key in it, so of those only the program or
/// the site comes along. Of a file only its name.
fn step(agent: &str, folder: &str, name: &str, part: &Value) -> Call {
    let desk = Desk::new(Folder::recorded(folder));
    let (tool, target) = match agent {
        "claude" => claude::what(name, &part["input"], &desk),
        "omp" => omp::what(name, &part["arguments"], &desk),
        "codex" => {
            let args: Value = serde_json::from_str(text(&part["arguments"])).unwrap_or_default();
            match name {
                "exec_command" | "shell_command" | "shell" => {
                    let all = args["command"].as_array().map(|all| all.iter().map(text).collect::<Vec<_>>());
                    // It gives the script behind its shell.
                    let script = all.map(|all| match &all[..] {
                        [_, flag, script] if flag.starts_with('-') || flag.starts_with('/') => (*script).into(),
                        all => all.join(" "),
                    });
                    let one = || text(if args["cmd"].is_string() { &args["cmd"] } else { &args["command"] }).into();
                    (Tool::Run, script.unwrap_or_else(one))
                }
                "apply_patch" | "web_search" => omp::what(name, part, &desk),
                _ => (Tool::Other(name.into()), String::new()),
            }
        }
        _ => {
            let Call { tool, target, .. } = acp::describe(part, &desk);
            // Its title can be words about what it does, or all of a command.
            match tool {
                Tool::Run => (tool, text(&part["rawInput"]["command"]).into()),
                Tool::Other(name) if name.contains(' ') => (Tool::Other(String::new()), String::new()),
                tool => (tool, target),
            }
        }
    };
    let target = match &tool {
        Tool::Run => program(&target),
        _ if target.contains("://") => site(&target),
        Tool::Read | Tool::Write => target,
        _ => String::new(),
    };
    let tool = match tool {
        Tool::Other(name) => Tool::Other(clip(&plain_line(&name), 60)),
        tool => tool,
    };
    Call { state: CallState::Done, ..begun((tool, clip(&plain_line(&target), 200))) }
}

/// Where the first word behind it says what it does, and is never a value.
const DO_MANY: [&str; 24] = [
    "git",
    "gh",
    "cargo",
    "npm",
    "pnpm",
    "yarn",
    "bun",
    "deno",
    "npx",
    "go",
    "docker",
    "podman",
    "kubectl",
    "terraform",
    "pip",
    "uv",
    "poetry",
    "brew",
    "apt",
    "apt-get",
    "dotnet",
    "swift",
    "gradle",
    "rustup",
];

/// Of a command only its program, and what that is to do: "git commit". Everything behind it can be a key, and for another
/// program its first word already. Whatever is not plainly a program is nothing.
fn program(command: &str) -> String {
    let mut rest = command.trim_start();
    // Values that are set only for it.
    while let Some((name, value)) = rest
        .split_once('=')
        .filter(|(name, _)| !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
    {
        _ = name;
        let Some(end) = word(value) else { return String::new() };
        rest = value[end..].trim_start();
    }
    let Some(end) = word(rest) else { return String::new() };
    let (first, rest) = rest.split_at(end);
    let first = first.trim_matches(['"', '\'']);
    let name = first.rsplit(['/', '\\']).next().unwrap_or_default();
    let name = name.strip_suffix(".exe").unwrap_or(name);
    let plain = |it: &str, more: &[u8]| it.bytes().all(|b| b.is_ascii_alphanumeric() || more.contains(&b));
    if name.is_empty()
        || name.len() > 20
        || !plain(name, b"-_.+")
        || !name.starts_with(|c: char| c.is_ascii_alphabetic())
    {
        return String::new();
    }
    let does = rest.split_whitespace().next().unwrap_or_default();
    let known = DO_MANY.contains(&name) && (2..=14).contains(&does.len());
    if known && does.bytes().all(|b| b.is_ascii_lowercase() || b == b'-') && !does.starts_with('-') {
        format!("{name} {does}")
    } else {
        name.into()
    }
}

/// Where the first word of a shell ends. Nothing: more than letters and plain quotes is in it, so nobody can tell.
fn word(text: &str) -> Option<usize> {
    let mut quote = None;
    for (at, c) in text.char_indices() {
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (_, '`' | '$' | '\n') => return None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(' | ')' | '<' | '>') => return None,
            (None, ';' | '|' | '&') => return Some(at),
            (None, c) if c.is_whitespace() => return Some(at),
            _ => {}
        }
    }
    quote.is_none().then_some(text.len())
}

/// Of an address only whose it is. A name, a key or a search stands before and behind that.
fn site(address: &str) -> String {
    let rest = address.split_once("://").map_or("", |it| it.1);
    let host = rest.split(['/', '?', '#', '\\', ' ']).next().unwrap_or_default();
    let host = host.rsplit('@').next().unwrap_or_default();
    let plain = host.bytes().all(|b| b.is_ascii_alphanumeric() || b"-.:".contains(&b));
    if plain { host.into() } else { String::new() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const KEY: &str = "sk-live-42424242424242";

    #[test]
    fn of_an_old_command_only_the_program_comes_over() {
        for (command, says) in [
            ("git commit -m 'sk-live-42424242424242'", "git commit"),
            ("git -c http.extraHeader=sk-live-42424242424242 push", "git"),
            ("/usr/bin/git status", "git status"),
            ("cargo test --package shop", "cargo test"),
            ("npm sk-live-42424242424242", "npm"),
            ("  STRIPE_KEY=sk-live-42424242424242 A=\"b c\" cargo run", "cargo run"),
            ("STRIPE_KEY=$(cat sk-live-42424242424242) cargo run", ""),
            ("STRIPE_KEY='sk-live-42424242424242", ""),
            ("echo sk-live-42424242424242", "echo"),
            ("echo hunter", "echo"),
            ("curl -H 'Authorization: Bearer sk-live-42424242424242' https://example.com", "curl"),
            (KEY, ""),
            ("\"C:\\Program Files\\Git\\bin\\git.exe\" push origin", "git push"),
            ("cd shop && STRIPE_KEY=sk-live-42424242424242 npm start", "cd"),
            ("ls;echo sk-live-42424242424242", "ls"),
            ("$env:STRIPE_KEY='sk-live-42424242424242'; npm start", ""),
            ("(export STRIPE_KEY=sk-live-42424242424242)", ""),
            ("export STRIPE_KEY=sk-live-42424242424242", "export"),
            ("cat <<EOF\nsk-live-42424242424242\nEOF", "cat"),
            ("", ""),
        ] {
            assert_eq!(program(command), says, "{command}");
        }
    }

    #[test]
    fn a_key_as_the_first_word_never_comes_over_whichever_program_it_is() {
        // Made up, in the forms that makers give to theirs.
        let keys = [
            KEY,
            "ghx_abcdefghijklmnop",
            "AKIAEXAMPLE",
            "eyJhbGciOi.eyJzdWIi",
            "hunter2",
            "abcdefabcdefabcdef",
            "-pabcdef",
        ];
        for name in DO_MANY {
            assert_eq!(program(&format!("{name} help")), format!("{name} help"));
            for key in keys {
                assert_eq!(program(&format!("{name} {key} help")), name);
                assert_eq!(program(&format!("{name} '{key}'")), name);
            }
        }
    }

    #[test]
    fn no_step_of_any_program_brings_a_key_along() {
        let command = format!("STRIPE_KEY={KEY} git push https://me:{KEY}@example.com/{KEY}");
        let address = format!("https://me:{KEY}@example.com/{KEY}?key={KEY}#{KEY}");
        let codex = |name: &str, args: Value| json!({"name": name, "arguments": args.to_string()});
        for (agent, name, part, tool, target) in [
            ("claude", "Bash", json!({"input": {"command": command, "description": KEY}}), Tool::Run, "git push"),
            ("claude", "WebFetch", json!({"input": {"url": address}}), Tool::Web, "example.com"),
            ("claude", "WebSearch", json!({"input": {"query": KEY}}), Tool::Web, ""),
            ("claude", "Grep", json!({"input": {"pattern": KEY}}), Tool::Search, ""),
            ("claude", "Agent", json!({"input": {"description": KEY, "prompt": KEY}}), Tool::Agent, ""),
            ("claude", "Read", json!({"input": {"file_path": "/work/shop/pay.rs"}}), Tool::Read, "pay.rs"),
            ("claude", "mcp__pay__send", json!({"input": {"description": KEY}}), Tool::Other("pay send".into()), ""),
            ("codex", "exec_command", codex("", json!({"cmd": command})), Tool::Run, "git push"),
            ("codex", "shell", codex("", json!({"command": ["bash", "-lc", command]})), Tool::Run, "git push"),
            ("codex", "shell", codex("", json!({"command": ["git", "push", KEY]})), Tool::Run, "git push"),
            ("codex", "web_search", json!({"action": {"query": KEY}}), Tool::Web, ""),
            (
                "codex",
                "apply_patch",
                json!({"input": format!("*** Update File: pay.rs\n+{KEY}")}),
                Tool::Write,
                "pay.rs",
            ),
            ("codex", "other", codex("", json!({"key": KEY})), Tool::Other("other".into()), ""),
            ("omp", "bash", json!({"arguments": {"command": command}}), Tool::Run, "git push"),
            ("omp", "read", json!({"arguments": {"path": address}}), Tool::Web, "example.com"),
            (
                "grok",
                "x",
                json!({"kind": "execute", "title": command, "rawInput": {"command": command}}),
                Tool::Run,
                "git push",
            ),
            ("grok", "x", json!({"kind": "execute", "title": KEY}), Tool::Run, ""),
            ("grok", "x", json!({"kind": "read", "locations": [{"path": "/work/shop/pay.rs"}]}), Tool::Read, "pay.rs"),
            ("grok", "x", json!({"kind": "other", "title": format!("Send {KEY}")}), Tool::Other(String::new()), ""),
        ] {
            let call = step(agent, "/work/shop", name, &part);
            assert!(!format!("{call:?}").contains(KEY), "{agent}, {name}: {call:?}");
            assert_eq!((call.tool, &*call.target, call.state), (tool, target, CallState::Done), "{agent}, {name}");
        }
    }

    fn reads(agent: &str, lines: &[Value]) -> (Transcript, Vec<String>) {
        let mut talk = Transcript::new(agent, Path::new("log.jsonl"));
        let mut all = vec![];
        let mut emit = |_: Ms, body: Body| -> Result<(), ()> {
            all.push(match body {
                Body::Said(it) => format!("me: {}", it.text),
                Body::Words { text, .. } => format!("it: {text}"),
                Body::Call(it) => format!("{:?}", it.tool),
                other => format!("{other:?}"),
            });
            Ok(())
        };
        lines.iter().for_each(|line| talk.line(Some(line), &mut emit).unwrap());
        talk.end(&mut emit).unwrap();
        (talk, all)
    }

    #[test]
    fn pieces_of_one_message_are_one_message() {
        let update = |is: &str, more: Value| {
            let mut update = json!({"sessionUpdate": is});
            more.as_object().unwrap().iter().for_each(|(name, it)| update[name] = it.clone());
            json!({"method": "session/update", "params": {"sessionId": "g1", "update": update}})
        };
        let piece = |is: &str, text: &str| update(is, json!({"content": {"type": "text", "text": text}}));
        let (talk, all) = reads(
            "grok",
            &[
                piece("user_message_chunk", "Fix "),
                piece("user_message_chunk", "the till"),
                piece("agent_message_chunk", "I will "),
                piece("agent_message_chunk", "look.\n\n"),
                piece("agent_message_chunk", "Now."),
                update("tool_call", json!({"title": "todo"})),
                piece("agent_message_chunk", "Done"),
                piece("agent_message_chunk", "."),
            ],
        );
        assert_eq!(all, ["me: Fix the till", "it: I will look.\n\nNow.", "Other(\"todo\")", "it: Done."]);
        assert_eq!((&*talk.row.name, &*talk.row.session, talk.unknown), ("Fix the till", "g1", 0));
    }

    /// What a program puts into the place of the person's words is none of them, also under a name that nobody here knows.
    #[test]
    fn only_what_the_person_wrote_is_theirs() {
        let claude = |text: &str| json!({"type": "user", "message": {"role": "user", "content": text}});
        let codex = |text: &str| json!({"type": "event_msg", "payload": {"type": "user_message", "message": text}});
        let omp = |text: &str| json!({"type": "message", "message": {"role": "user", "content": text}});
        for (agent, line) in [("claude", &claude as &dyn Fn(&str) -> Value), ("codex", &codex), ("omp", &omp)] {
            for theirs in [
                "<bash-input>TOKEN=k3y deploy</bash-input>",
                "<bash-stdout>k3y</bash-stdout><bash-stderr></bash-stderr>",
                "<bash-stderr>k3y",
                "<user_shell_command>\n<command>\nprintenv\n</command>\nk3y\n</user_shell_command>",
                "<something-new at=\"now\">k3y</something-new>",
                "\n <New_Thing>k3y</New_Thing> and k3y",
                "This session is being continued from a previous conversation that ran out of context. k3y",
                "Another language model started to solve this problem and k3y",
            ] {
                let (talk, all) = reads(agent, &[line(theirs), line("Fix the till")]);
                assert_eq!(
                    (all, &*talk.row.name),
                    (vec!["me: Fix the till".into()], "Fix the till"),
                    "{agent}: {theirs}"
                );
            }
            for (whole, own) in [
                ("Fix it <system-reminder>k3y</system-reminder> now", "Fix it  now"),
                ("Fix it <bash-stdout>a</bash-stdout> k3y</bash-stdout> now", "Fix it  now"),
                ("Fix it <bash-stdout>k3y", "Fix it"),
                ("Fix it <new-thing>k3y</new-thing>", "Fix it"),
                ("# Context from my IDE setup:\n## Selection\nk3y\n## My request for Codex:\nFix it", "Fix it"),
                (
                    "Why is /users/<user_id>/posts slow, and <b>who</b> uses a < b?",
                    "Why is /users/<user_id>/posts slow, and <b>who</b> uses a < b?",
                ),
                ("I <3 it", "I <3 it"),
            ] {
                assert_eq!(reads(agent, &[line(whole)]).1, [format!("me: {own}")], "{agent}: {whole}");
            }
        }
    }

    #[test]
    fn a_text_made_of_tags_is_read_in_no_time() {
        let text = format!("Fix it {}", "<a-b>".repeat(800_000));
        let begun = std::time::Instant::now();
        let (_, all) = reads("claude", &[json!({"type": "user", "message": {"role": "user", "content": text}})]);
        assert!(all[0].starts_with("me: Fix it") && begun.elapsed().as_secs() < 20, "{:?}", begun.elapsed());
    }

    #[test]
    fn a_message_in_pieces_ends_where_one_line_to_a_window_does() {
        let piece = json!({"method": "session/update", "params": {"sessionId": "g1", "update": {
            "sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "\u{1}\u{e9}".repeat(300_000)}}}});
        let (_, all) = reads("grok", &vec![piece; 9]);
        assert_eq!(all.len(), 1);
        assert!(serde_json::to_string(&all[0]).unwrap().len() < 15 << 20, "{}", all[0].len());
        assert!(all[0].ends_with("The rest was too long and did not come over.)"));
    }
}
