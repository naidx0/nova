//! The habits that burn the most tokens, found in code with no model (weekly habit review, step 1).
//!
//! Reads the last days of the CLIs' own logs (Claude Code transcripts under `<config>/projects`, Codex rollouts under
//! `<home>/sessions`) and the run rows of Nova's own usage database, and measures six habits, each with the dollars and
//! tokens it can be held responsible for and the sessions that show it most. The top three by dollars are the report; a
//! model may only write a proposal from these numbers, so it cannot invent a habit. Nothing is written: the logs are
//! read, Nova's database is opened read-only, and the usage rows go through a fresh in-memory [`Usage`] so the same
//! dedupe rules as the Usage page apply (a message logged twice counts once; a run row a log already counts is dropped).
//!
//! What each habit charges (all prices from `pricing.json`; a tool result's tokens are its bytes / 4, an estimate):
//! - `repeated_reads`: a file read again in the same context (same path and range, no edit of it in between). The
//!   repeat's tokens ride along in every later request of that context: one cache write plus a cache read per request.
//! - `large_outputs`: a tool result of 20 KB or more that is not a repeat read, charged the same way.
//! - `failing_retries`: the same command failing 3 or more times in one context: the requests that issued the second
//!   and later failing runs.
//! - `long_context`: the part of each request's prompt above 100k tokens, at that request's own prompt price.
//! - `many_subagents`: every sub-agent call of a session that started 4 or more sub-agents.
//! - `cache_misses`: a request (not the first of its context or after a compaction) whose prompt is mostly uncached
//!   with 20k or more uncached tokens: its uncached price minus the same tokens as cache reads.
use crate::{pricing, sources, LogRoot, Result, Source, Usage, UsageEvent};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

pub const DAY: i64 = 24 * crate::HOUR;
/// A tool result this big (bytes) is a large output.
pub const LARGE_OUTPUT_BYTES: u64 = 20 * 1024;
/// The same command failing this many times in one context is a retry loop.
pub const RETRY_FAILURES: usize = 3;
/// A session that starts this many sub-agents delegates too much.
pub const MANY_SUBAGENTS: u64 = 4;
/// Prompt tokens above this per request are long context.
pub const LONG_CONTEXT_TOKENS: u64 = 100_000;
/// Uncached prompt tokens at or above this in one request (mostly uncached) are a cache miss.
pub const CACHE_MISS_TOKENS: u64 = 20_000;
/// Bytes per token for a tool result (an estimate: the logs keep the text, not its token count).
pub const BYTES_PER_TOKEN: u64 = 4;
/// Habits in the report, and example sessions per habit.
pub const TOP: usize = 3;
pub const EXAMPLES: usize = 3;
/// Longest `detail` string (characters).
const DETAIL_CHARS: usize = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HabitKind {
    RepeatedReads,
    LargeOutputs,
    FailingRetries,
    LongContext,
    ManySubagents,
    CacheMisses,
}

impl HabitKind {
    pub const ALL: [HabitKind; 6] = [
        HabitKind::RepeatedReads,
        HabitKind::LargeOutputs,
        HabitKind::FailingRetries,
        HabitKind::LongContext,
        HabitKind::ManySubagents,
        HabitKind::CacheMisses,
    ];
    pub fn title(self) -> &'static str {
        match self {
            HabitKind::RepeatedReads => "Reads the same file again in one session",
            HabitKind::LargeOutputs => "Pulls large tool outputs into the context",
            HabitKind::FailingRetries => "Retries a failing command 3 or more times",
            HabitKind::LongContext => "Keeps working past 100k tokens of context",
            HabitKind::ManySubagents => "Starts 4 or more sub-agents for one session",
            HabitKind::CacheMisses => "Loses the prompt cache mid-session",
        }
    }
    pub fn measure(self) -> &'static str {
        match self {
            HabitKind::RepeatedReads => "repeat reads' tokens (bytes / 4) carried by every later request of the context: one cache write plus cache reads",
            HabitKind::LargeOutputs => "tool results of 20 KB or more (bytes / 4 tokens) carried by every later request: one cache write plus cache reads",
            HabitKind::FailingRetries => "the requests that issued the second and later failing runs of a command that failed 3 or more times",
            HabitKind::LongContext => "the share of each request's prompt above 100k tokens, at that request's prompt price",
            HabitKind::ManySubagents => "every sub-agent call of sessions that started 4 or more sub-agents",
            HabitKind::CacheMisses => "uncached prompt tokens (20k or more, most of the prompt) priced as fresh input minus as cache reads",
        }
    }
}

/// One session that shows a habit.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Example {
    pub provider: String,
    pub session_id: String,
    pub project: String,
    pub instances: u64,
    pub tokens: u64,
    pub usd: f64,
    /// The biggest single item (a file, a command's first words, a tool), never a tool's output.
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Habit {
    pub id: HabitKind,
    pub title: String,
    pub measure: String,
    pub instances: u64,
    pub tokens: u64,
    /// Priced part only; `unpriced` instances are on models the price list does not know.
    pub usd: f64,
    pub unpriced: u64,
    /// `usd` over the window's total, when the total is priced.
    pub share: Option<f64>,
    pub sessions: u64,
    pub examples: Vec<Example>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Totals {
    pub sessions: u64,
    pub requests: u64,
    pub tokens: u64,
    pub usd: f64,
    pub unpriced_requests: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ReadFrom {
    pub files: u64,
    pub lines: u64,
    pub claude_roots: Vec<String>,
    pub codex_roots: Vec<String>,
    /// Run rows taken from Nova's usage database, or why it was not read.
    pub nova_db: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HabitReport {
    pub since: i64,
    pub until: i64,
    pub days: u32,
    pub totals: Totals,
    /// The top habits by dollars (at most [`TOP`]); empty in a week without any.
    pub habits: Vec<Habit>,
    /// Every habit found, in rank order, with its dollars (the top ones included).
    pub considered: Vec<(HabitKind, f64)>,
    pub read: ReadFrom,
}

/// What a call was, so its result can be judged when it arrives.
enum Call {
    Read(String),
    Cmd(String, String),
    Other(String),
}

/// A tool result waiting to learn how many requests carried it.
struct Carry {
    kind: HabitKind,
    key: String,
    tokens: u64,
    at: u64,
}

/// One context: a transcript file (a session, or one sub-agent of it) or a rollout.
#[derive(Default)]
struct Ctx {
    provider: String,
    session: String,
    project: String,
    model: String,
    sidechain: bool,
    requests: u64,
    after_compact: bool,
    carries: Vec<Carry>,
    calls: HashMap<String, Call>,
    reads: HashMap<String, u32>,
    fails: HashMap<String, Vec<String>>,
    msgs: HashMap<String, (Option<f64>, u64)>,
}

#[derive(Default)]
struct Acc {
    instances: u64,
    tokens: u64,
    usd: f64,
    unpriced: u64,
    items: BTreeMap<String, (u64, u64)>,
}

#[derive(Default)]
struct Sess {
    provider: String,
    project: String,
    spawns: u64,
    sub_tokens: u64,
    sub_usd: f64,
    sub_unpriced: u64,
    sub_calls: u64,
}

struct Scan {
    since: i64,
    until: i64,
    mem: Usage,
    acc: HashMap<(HabitKind, String), Acc>,
    sess: HashMap<String, Sess>,
    read: ReadFrom,
}

fn ts_of(v: &Value) -> Option<i64> {
    v.get("timestamp")?
        .as_str()?
        .parse::<jiff::Timestamp>()
        .ok()
        .map(|t| t.as_millisecond())
}

fn clip(s: &str) -> String {
    let s: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= DETAIL_CHARS {
        s
    } else {
        let tail: String = s
            .chars()
            .rev()
            .take(DETAIL_CHARS - 3)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        format!("...{tail}")
    }
}

/// A command as the habit names it: its first two words, never its arguments (they may carry values).
fn command_words(cmd: &str) -> String {
    cmd.split_whitespace()
        .filter(|w| !w.contains('='))
        .take(2)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The exit code a Codex tool output reports, when it reports one.
fn exit_code(text: &str) -> Option<i64> {
    for pat in ["Exit code:", "exit_code\":", "exited with code"] {
        if let Some(i) = text.find(pat) {
            let rest = text[i + pat.len()..].trim_start();
            let n: String = rest
                .chars()
                .take_while(|c| c.is_ascii_digit() || *c == '-')
                .collect();
            if let Ok(n) = n.parse() {
                return Some(n);
            }
        }
    }
    None
}

/// The text of a tool result or output: a string, an array of `{text}` items, or `{output}`.
fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .filter_map(|x| x.get("text").and_then(Value::as_str).map(str::to_string))
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Object(o) => o.get("output").map(text_of).unwrap_or_default(),
        _ => String::new(),
    }
}

/// A Codex call's command line, from its JSON arguments (`command` as a string or a list, or `cmd`) or its raw input.
fn codex_command(p: &Value) -> Option<String> {
    let raw = p
        .get("arguments")
        .or_else(|| p.get("input"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let args: Value = crate::json_from_str(raw).unwrap_or(Value::Null);
    let pick = |v: &Value| match v {
        Value::String(s) => Some(s.clone()),
        Value::Array(a) => Some(
            a.iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" "),
        ),
        _ => None,
    };
    let from_json = ["command", "cmd"]
        .iter()
        .find_map(|k| args.get(*k).and_then(pick))
        .or_else(|| p.pointer("/action/command").and_then(pick));
    let name = p.get("name").and_then(Value::as_str).unwrap_or("");
    let cmd = match from_json {
        Some(c) => c,
        None if name.contains("exec") || name.contains("shell") => raw.to_string(),
        None => return None,
    };
    // `bash -lc "..."` and `powershell -Command ...`: the command is what the shell runs.
    let c = cmd.trim();
    let c = [
        "bash -lc ",
        "bash -c ",
        "sh -c ",
        "powershell -Command ",
        "pwsh -Command ",
    ]
    .iter()
    .find_map(|p| c.strip_prefix(p))
    .unwrap_or(c);
    Some(
        c.trim_matches(|ch| ch == '"' || ch == '\'')
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
    )
}

const READERS: &[&str] = &[
    "cat",
    "sed",
    "head",
    "tail",
    "nl",
    "type",
    "get-content",
    "gc",
    "bat",
    "less",
    "more",
];

impl Scan {
    fn add(&mut self, kind: HabitKind, session: &str, key: &str, tokens: u64, usd: Option<f64>) {
        let a = self.acc.entry((kind, session.to_string())).or_default();
        a.instances += 1;
        a.tokens += tokens;
        match usd {
            Some(u) => a.usd += u,
            None => a.unpriced += 1,
        }
        let item = a.items.entry(key.to_string()).or_default();
        item.0 += 1;
        item.1 += tokens;
    }

    fn sess(&mut self, c: &Ctx) -> &mut Sess {
        let s = self.sess.entry(c.session.clone()).or_default();
        if s.provider.is_empty() {
            s.provider = c.provider.clone();
            s.project = c.project.clone();
        }
        s
    }

    /// One counted request of a context: long context, cache misses, sub-agent spend.
    fn request(&mut self, c: &mut Ctx, e: &UsageEvent) {
        c.requests += 1;
        if !e.model.is_empty() && e.model != "unknown" {
            c.model = e.model.clone();
        }
        let prompt = e.input + e.cache_read + e.cache_write;
        let prompt_usd = pricing::cost(&e.model, e.input, 0, e.cache_write, e.cache_read);
        if prompt > LONG_CONTEXT_TOKENS {
            let excess = prompt - LONG_CONTEXT_TOKENS;
            let usd = prompt_usd.map(|u| u * excess as f64 / prompt as f64);
            self.add(
                HabitKind::LongContext,
                &c.session,
                "requests over 100k tokens",
                excess,
                usd,
            );
        }
        let uncached = e.input + e.cache_write;
        let first = c.requests == 1 || c.after_compact;
        c.after_compact = false;
        if !first && uncached >= CACHE_MISS_TOKENS && e.cache_read < uncached {
            let usd = match (
                pricing::cost(&e.model, e.input, 0, e.cache_write, 0),
                pricing::cost(&e.model, 0, 0, 0, uncached),
            ) {
                (Some(a), Some(b)) => Some((a - b).max(0.0)),
                _ => None,
            };
            self.add(
                HabitKind::CacheMisses,
                &c.session,
                "uncached prompts",
                uncached,
                usd,
            );
        }
        if c.sidechain || e.sidechain {
            let s = self.sess(c);
            s.sub_calls += 1;
            s.sub_tokens += e.tokens();
            match e.cost_usd {
                Some(u) => s.sub_usd += u,
                None => s.sub_unpriced += 1,
            }
        } else {
            self.sess(c);
        }
    }

    /// A tool result arrived: judge it by its call.
    fn result(&mut self, c: &mut Ctx, id: &str, bytes: u64, failed: bool) {
        let tokens = bytes / BYTES_PER_TOKEN;
        let large = bytes >= LARGE_OUTPUT_BYTES;
        let at = c.requests;
        let mut carry = |kind, key: String| {
            c.carries.push(Carry {
                kind,
                key,
                tokens,
                at,
            })
        };
        match c.calls.remove(id) {
            Some(Call::Read(key)) => {
                let n = c.reads.entry(key.clone()).or_insert(0);
                *n += 1;
                if *n >= 2 {
                    carry(HabitKind::RepeatedReads, key);
                } else if large {
                    carry(HabitKind::LargeOutputs, "Read".into());
                }
            }
            Some(Call::Cmd(cmd, msg)) => {
                if failed {
                    c.fails.entry(cmd.clone()).or_default().push(msg);
                }
                // A reader command run again unchanged is a repeat read (Codex reads files through the shell).
                let program = cmd
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let reader = READERS.contains(&program.as_str()) && !failed;
                let n = if reader {
                    let n = c.reads.entry(format!("$ {cmd}")).or_insert(0);
                    *n += 1;
                    *n
                } else {
                    0
                };
                if n >= 2 {
                    carry(HabitKind::RepeatedReads, cmd);
                } else if large {
                    carry(HabitKind::LargeOutputs, command_words(&cmd));
                }
            }
            Some(Call::Other(name)) if large => carry(HabitKind::LargeOutputs, name),
            None if large => carry(HabitKind::LargeOutputs, "tool".into()),
            _ => {}
        }
    }

    /// Price what the context carried up to now, and forget it (a compaction drops it; so does the end).
    fn settle(&mut self, c: &mut Ctx) {
        for k in std::mem::take(&mut c.carries) {
            let n = c.requests.saturating_sub(k.at);
            if n == 0 {
                continue;
            }
            let usd = pricing::cost(&c.model, 0, 0, k.tokens, k.tokens * (n - 1));
            self.add(k.kind, &c.session, &k.key, k.tokens * n, usd);
        }
        c.reads.clear();
    }

    fn finish(&mut self, mut c: Ctx) {
        self.settle(&mut c);
        for (cmd, msgs) in std::mem::take(&mut c.fails) {
            if msgs.len() < RETRY_FAILURES {
                continue;
            }
            for m in &msgs[1..] {
                let (usd, tokens) = c.msgs.get(m).cloned().unwrap_or((None, 0));
                self.add(
                    HabitKind::FailingRetries,
                    &c.session,
                    &command_words(&cmd),
                    tokens,
                    usd,
                );
            }
        }
    }

    fn in_window(&self, ts: Option<i64>) -> bool {
        ts.is_some_and(|t| t >= self.since && t <= self.until)
    }

    fn claude_file(&mut self, root: &LogRoot, path: &Path) -> std::io::Result<()> {
        let parent = path
            .parent()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        // `projects/<slug>/<session>/subagents/agent-*.jsonl` is one sub-agent of that session.
        let sidechain = parent == "subagents";
        let project = if sidechain {
            path.ancestors()
                .nth(3)
                .and_then(|p| p.file_name())
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default()
        } else {
            parent
        };
        let mut c = Ctx {
            provider: "claude".into(),
            project: project.clone(),
            sidechain,
            ..Ctx::default()
        };
        let mut r = BufReader::new(std::fs::File::open(path)?);
        let mut line = String::new();
        loop {
            line.clear();
            if r.read_line(&mut line)? == 0 {
                break;
            }
            self.read.lines += 1;
            if !(line.contains("\"usage\"")
                || line.contains("tool_use")
                || line.contains("tool_result")
                || line.contains("compact_boundary"))
            {
                continue;
            }
            let Ok(v) = crate::json_from_str::<Value>(&line) else {
                continue;
            };
            let kind = v.get("type").and_then(Value::as_str).unwrap_or("");
            if kind == "system"
                && v.get("subtype").and_then(Value::as_str) == Some("compact_boundary")
            {
                self.settle(&mut c);
                c.after_compact = true;
                continue;
            }
            if !self.in_window(ts_of(&v)) || !(kind == "assistant" || kind == "user") {
                continue;
            }
            if c.session.is_empty() {
                c.session = v
                    .get("sessionId")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
            }
            let content = v
                .pointer("/message/content")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if kind == "assistant" {
                let msg = v
                    .pointer("/message/id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if let Some(e) = sources::claude_line(&line, &root.account_id, &project) {
                    if self.mem.insert(&e).unwrap_or(false) {
                        c.msgs.insert(msg.clone(), (e.cost_usd, e.tokens()));
                        self.request(&mut c, &e);
                    }
                }
                for item in content
                    .iter()
                    .filter(|i| i.get("type").and_then(Value::as_str) == Some("tool_use"))
                {
                    let id = item
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let name = item.get("name").and_then(Value::as_str).unwrap_or("");
                    let input = item.get("input").cloned().unwrap_or(Value::Null);
                    let path = input
                        .get("file_path")
                        .or_else(|| input.get("notebook_path"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let call = match name {
                        "Read" => {
                            let range =
                                |k: &str| input.get(k).map(|x| x.to_string()).unwrap_or_default();
                            let (o, l) = (range("offset"), range("limit"));
                            Call::Read(if o.is_empty() && l.is_empty() {
                                path.to_string()
                            } else {
                                format!("{path} [{o}:{l}]")
                            })
                        }
                        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => {
                            if !path.is_empty() {
                                c.reads.retain(|k, _| !k.starts_with(path));
                            }
                            Call::Other(name.into())
                        }
                        "Bash" | "PowerShell" => Call::Cmd(
                            input
                                .get("command")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .split_whitespace()
                                .collect::<Vec<_>>()
                                .join(" "),
                            msg.clone(),
                        ),
                        "Task" | "Agent" => {
                            self.sess(&c).spawns += 1;
                            Call::Other(name.into())
                        }
                        _ => Call::Other(name.into()),
                    };
                    c.calls.insert(id, call);
                }
            } else {
                for item in content
                    .iter()
                    .filter(|i| i.get("type").and_then(Value::as_str) == Some("tool_result"))
                {
                    let id = item
                        .get("tool_use_id")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let bytes = item.get("content").map(text_of).unwrap_or_default().len() as u64;
                    let failed = item
                        .get("is_error")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    self.result(&mut c, id, bytes, failed);
                }
            }
        }
        if !c.session.is_empty() {
            self.finish(c);
        }
        Ok(())
    }

    fn codex_file(&mut self, root: &LogRoot, path: &Path) -> std::io::Result<()> {
        let mut st = sources::CodexState::default();
        let mut c = Ctx {
            provider: "codex".into(),
            ..Ctx::default()
        };
        let mut r = BufReader::new(std::fs::File::open(path)?);
        let mut line = String::new();
        let mut turn = 0u64;
        loop {
            line.clear();
            if r.read_line(&mut line)? == 0 {
                break;
            }
            self.read.lines += 1;
            for o in sources::codex_line(&line, &mut st, &root.account_id) {
                if let sources::CodexOut::Usage(e) = o {
                    c.session = st.session.clone();
                    c.project = st.cwd.clone();
                    if self.in_window(Some(e.ts)) && self.mem.insert(&e).unwrap_or(false) {
                        turn += 1;
                        c.msgs
                            .insert(format!("turn-{turn}"), (e.cost_usd, e.tokens()));
                        self.request(&mut c, &e);
                    }
                }
            }
            if !(line.contains("\"response_item\"") || line.contains("\"compacted\"")) {
                continue;
            }
            let Ok(v) = crate::json_from_str::<Value>(&line) else {
                continue;
            };
            if v.get("type").and_then(Value::as_str) == Some("compacted") {
                self.settle(&mut c);
                c.after_compact = true;
                continue;
            }
            if !self.in_window(ts_of(&v)) {
                continue;
            }
            if c.session.is_empty() {
                c.session = st.session.clone();
                c.project = st.cwd.clone();
            }
            let p = &v["payload"];
            let id = p
                .get("call_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            match p.get("type").and_then(Value::as_str).unwrap_or("") {
                "function_call" | "custom_tool_call" | "local_shell_call" => {
                    let name = p
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("shell")
                        .to_string();
                    let call = if name == "apply_patch" {
                        c.reads.clear();
                        Call::Other(name)
                    } else {
                        match codex_command(p) {
                            // The request that issued it is the next one counted.
                            Some(cmd) => Call::Cmd(cmd, format!("turn-{}", turn + 1)),
                            None => Call::Other(name),
                        }
                    };
                    c.calls.insert(id, call);
                }
                "function_call_output" | "custom_tool_call_output" => {
                    let text = p.get("output").map(text_of).unwrap_or_default();
                    let failed = exit_code(&text).is_some_and(|n| n != 0);
                    self.result(&mut c, &id, text.len() as u64, failed);
                }
                _ => {}
            }
        }
        if !c.session.is_empty() {
            self.finish(c);
        }
        Ok(())
    }
}

/// Folders the person's default homes keep their logs in, when they exist: `$CLAUDE_CONFIG_DIR` or `~/.claude`,
/// `$CODEX_HOME` or `~/.codex`.
pub fn default_roots(home: &Path) -> Vec<LogRoot> {
    let claude = std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".claude"));
    let codex = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".codex"));
    vec![
        LogRoot::claude("default", &claude),
        LogRoot::codex("default", &codex),
    ]
}

/// The log folders of the accounts Nova knows, read from its `accounts.db` without changing it (missing or unreadable:
/// none).
pub fn account_roots(accounts_db: &Path) -> Vec<LogRoot> {
    let flags =
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let Ok(db) = rusqlite::Connection::open_with_flags(accounts_db, flags) else {
        return vec![];
    };
    let rows = db
        .prepare("SELECT id, provider, home FROM accounts ORDER BY id")
        .and_then(|mut st| {
            st.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()
        });
    rows.unwrap_or_default()
        .into_iter()
        .filter_map(|(id, provider, home)| match provider.as_str() {
            "claude" => Some(LogRoot::claude(&id, Path::new(&home))),
            "codex" => Some(LogRoot::codex(&id, Path::new(&home))),
            _ => None,
        })
        .collect()
}

/// Measure the habits of `days` days before `now` in `roots`, plus the run rows of Nova's usage database at `nova_db`
/// (skipped when absent). Read-only. A file that cannot be read is skipped; a root seen twice is read once.
pub fn scan(roots: &[LogRoot], nova_db: Option<&Path>, days: u32, now: i64) -> Result<HabitReport> {
    let days = days.clamp(1, 90);
    let since = now - days as i64 * DAY;
    let mut s = Scan {
        since,
        until: now,
        mem: Usage::memory(jiff::tz::TimeZone::UTC)?,
        acc: HashMap::new(),
        sess: HashMap::new(),
        read: ReadFrom::default(),
    };
    let mut seen_dirs = std::collections::HashSet::new();
    for root in roots {
        let key = crate::cursor_path(&root.dir);
        if !root.dirs().iter().any(|d| d.is_dir()) || !seen_dirs.insert(key) {
            continue;
        }
        let dir = root.dir.to_string_lossy().into_owned();
        match root.provider.as_str() {
            "claude" => s.read.claude_roots.push(dir),
            "codex" => s.read.codex_roots.push(dir),
            _ => continue,
        }
        let mut files = vec![];
        for dir in root.dirs() {
            crate::jsonl_files(&dir, &mut files);
        }
        files.sort();
        for f in files {
            // A file last written before the window holds nothing in it.
            let recent = std::fs::metadata(&f)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .is_some_and(|d| d.as_millis() as i64 >= since);
            if !recent {
                continue;
            }
            s.read.files += 1;
            let _ = match root.provider.as_str() {
                "claude" => s.claude_file(root, &f),
                _ => s.codex_file(root, &f),
            };
        }
    }
    s.read.nova_db = match nova_db {
        Some(p) if p.is_file() => match Usage::open_read_only(p, jiff::tz::TimeZone::UTC)
            .and_then(|u| u.events(since, None))
        {
            Ok(evs) => {
                let mut n = 0;
                for e in evs
                    .into_iter()
                    .filter(|e| e.source == Source::Run && e.ts <= now)
                {
                    if s.mem.insert(&e).unwrap_or(false) {
                        n += 1;
                        // One row per turn, with no order inside a context: only the size of its prompt is judged.
                        let mut c = Ctx {
                            provider: e.provider.clone(),
                            session: e.session_id.clone(),
                            project: e.project.clone(),
                            ..Ctx::default()
                        };
                        s.request(&mut c, &e);
                    }
                }
                format!("{n} run rows")
            }
            Err(e) => format!("not read: {e}"),
        },
        Some(_) => "none".into(),
        None => "not asked".into(),
    };
    for (id, sess) in &s.sess {
        if sess.spawns >= MANY_SUBAGENTS && sess.sub_calls > 0 {
            let a = s
                .acc
                .entry((HabitKind::ManySubagents, id.clone()))
                .or_default();
            a.instances += sess.spawns;
            a.tokens += sess.sub_tokens;
            a.usd += sess.sub_usd;
            a.unpriced += sess.sub_unpriced;
            a.items
                .insert("sub-agents".into(), (sess.spawns, sess.sub_tokens));
        }
    }
    // Totals from the deduplicated rows, priced on read like the Usage page.
    let mut totals = Totals::default();
    let mut sessions = std::collections::HashSet::new();
    for e in s
        .mem
        .events(since, None)?
        .into_iter()
        .filter(|e| e.ts <= now)
    {
        totals.requests += 1;
        totals.tokens += e.tokens();
        match e.cost_usd {
            Some(u) => totals.usd += u,
            None => totals.unpriced_requests += 1,
        }
        sessions.insert((e.provider, e.session_id));
    }
    totals.sessions = sessions.len() as u64;
    let mut habits: Vec<Habit> = HabitKind::ALL
        .iter()
        .filter_map(|&kind| {
            let mut rows: Vec<(&String, &Acc)> = s
                .acc
                .iter()
                .filter(|((k, _), _)| *k == kind)
                .map(|((_, id), a)| (id, a))
                .collect();
            if rows.is_empty() {
                return None;
            }
            rows.sort_by(|a, b| {
                b.1.usd
                    .total_cmp(&a.1.usd)
                    .then(b.1.tokens.cmp(&a.1.tokens))
                    .then(a.0.cmp(b.0))
            });
            let usd: f64 = rows.iter().map(|r| r.1.usd).sum();
            let examples = rows
                .iter()
                .take(EXAMPLES)
                .map(|(id, a)| {
                    let meta = s.sess.get(*id);
                    let (key, (n, t)) = a
                        .items
                        .iter()
                        .max_by(|x, y| x.1 .1.cmp(&y.1 .1).then(y.0.cmp(x.0)))
                        .map(|(k, v)| (k.clone(), *v))
                        .unwrap_or_default();
                    Example {
                        provider: meta.map(|m| m.provider.clone()).unwrap_or_default(),
                        session_id: (*id).clone(),
                        project: meta
                            .map(|m| crate::friendly_project_name(&m.project))
                            .unwrap_or_default(),
                        instances: a.instances,
                        tokens: a.tokens,
                        usd: a.usd,
                        detail: clip(&format!("{key} ({n}x, {t} tokens)")),
                    }
                })
                .collect();
            Some(Habit {
                id: kind,
                title: kind.title().into(),
                measure: kind.measure().into(),
                instances: rows.iter().map(|r| r.1.instances).sum(),
                tokens: rows.iter().map(|r| r.1.tokens).sum(),
                usd,
                unpriced: rows.iter().map(|r| r.1.unpriced).sum(),
                share: (totals.usd > 0.0).then(|| usd / totals.usd),
                sessions: rows.len() as u64,
                examples,
            })
        })
        .collect();
    habits.sort_by(|a, b| {
        b.usd
            .total_cmp(&a.usd)
            .then(b.tokens.cmp(&a.tokens))
            .then(a.id.cmp(&b.id))
    });
    let considered = habits.iter().map(|h| (h.id, h.usd)).collect();
    habits.truncate(TOP);
    Ok(HabitReport {
        since,
        until: now,
        days,
        totals,
        habits,
        considered,
        read: s.read,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_codes_and_commands_read_from_codex_items() {
        assert_eq!(exit_code("Exit code: 1\nWall time: 0.2 seconds"), Some(1));
        assert_eq!(
            exit_code("{\"output\":\"x\",\"metadata\":{\"exit_code\":0}}"),
            Some(0)
        );
        assert_eq!(exit_code("Process exited with code 101"), Some(101));
        assert_eq!(exit_code("all good"), None);
        let p = serde_json::json!({"type":"function_call","name":"shell","arguments":"{\"command\":[\"bash\",\"-lc\",\"cargo test\"]}"});
        assert_eq!(codex_command(&p).as_deref(), Some("cargo test"));
        let p = serde_json::json!({"type":"custom_tool_call","name":"exec_command","input":"cat src/main.rs"});
        assert_eq!(codex_command(&p).as_deref(), Some("cat src/main.rs"));
        let p = serde_json::json!({"type":"custom_tool_call","name":"apply_patch","input":"*** Begin Patch"});
        assert_eq!(codex_command(&p), None);
        // A command's arguments never reach the report: two words, and no NAME=value word.
        assert_eq!(
            command_words("API_KEY=abc cargo test -p seq-usage"),
            "cargo test"
        );
    }
}
