//! A lead's team: the side threads it started with `delegate`, as the lead itself can list, read and message them
//! (asked whether it could talk to an old sub-thread, a lead used to say it could not reopen or message it).
//! The store is the record, so a thread of an earlier session is as reachable as one started a minute ago. Pure over
//! [`Store`]: the app's harness and the in-process one share it.
use crate::store::ThreadStatus;
use crate::sync::Mutex;
use crate::Store;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// How many side threads of one lead run at once. A `delegate` past this cap is refused (the lead
/// can start another after one finishes). A chat can lower or raise it with [`set_child_cap`].
pub const TEAM_LIMIT: usize = 3;

/// How many sub-threads one turn of a lead may start in all, and for how long after its first, so a lead never
/// opens sub-threads without end. Past either, `delegate` is refused and says how
/// to reopen one it already has (`thread_message`), or to report and let the person ask again.
pub const TURN_SPAWN_CAP: usize = 8;
pub const TURN_SPAWN_WINDOW_MS: i64 = 30 * 60 * 1000;

/// The sub-threads each run started: its count and when the first was.
#[derive(Default)]
pub struct TurnSpawns(Mutex<HashMap<String, (usize, i64)>>);

impl TurnSpawns {
    /// Count one more sub-thread for `run` at `now_ms`, or say why not.
    pub fn admit(&self, run: &str, now_ms: i64) -> Result<(), String> {
        let mut g = self.0.lock().unwrap();
        // Ended turns leave no weight: a run's count goes a few windows after its first sub-thread.
        g.retain(|_, (_, first)| now_ms - *first <= 4 * TURN_SPAWN_WINDOW_MS);
        let (n, first) = g.entry(run.to_string()).or_insert((0, now_ms));
        let why = if *n >= TURN_SPAWN_CAP {
            format!("this turn already started {TURN_SPAWN_CAP} sub-threads")
        } else if now_ms - *first > TURN_SPAWN_WINDOW_MS {
            "this turn has been starting sub-threads for 30 minutes".to_string()
        } else {
            *n += 1;
            return Ok(());
        };
        Err(format!("{why}: do not start another. Reopen one you have with thread_message, or report what you have so the person can ask again."))
    }
}

/// One slot pool per lead thread.
pub struct TeamSlots {
    pools: Mutex<HashMap<i64, Arc<Semaphore>>>,
    limit: usize,
}

impl Default for TeamSlots {
    fn default() -> Self {
        TeamSlots::new(TEAM_LIMIT)
    }
}

impl TeamSlots {
    pub fn new(limit: usize) -> Self {
        TeamSlots {
            pools: Mutex::default(),
            limit: limit.max(1),
        }
    }
    fn pool(&self, lead: i64) -> Arc<Semaphore> {
        self.pools
            .lock()
            .unwrap()
            .entry(lead)
            .or_insert_with(|| Arc::new(Semaphore::new(self.limit)))
            .clone()
    }
    /// A free slot under `lead` right now, or `None` when its batch is full.
    pub fn try_acquire(&self, lead: i64) -> Option<OwnedSemaphorePermit> {
        self.pool(lead).try_acquire_owned().ok()
    }
    /// Wait for a free slot under `lead`; the slot is released when the permit drops.
    pub async fn acquire(&self, lead: i64) -> OwnedSemaphorePermit {
        self.pool(lead)
            .acquire_owned()
            .await
            .expect("the pool is never closed")
    }
    pub fn limit(&self) -> usize {
        self.limit
    }
}

pub(crate) fn child_cap_key(lead: i64) -> String {
    format!("child_cap:{lead}")
}

pub(crate) fn profile_cap_key(lead: i64) -> String {
    format!("profile_cap:{lead}")
}

/// The threads `prompt` names with the composer's mention, in order. A mention is a whole token, as the composer writes
/// it: `@` at the start or after a space, `thread:`, the digits, then the end, a space, or a full stop, comma or other
/// sentence mark before one. So a word, path or link that only holds one (`me@thread:4`, `@thread:4/notes`,
/// `@thread:4notes`), code (a span or a fence) and the quoted text the picker writes after a mention (its thread's
/// title, which an agent can rename) or for a file name with spaces name nothing.
pub(crate) fn thread_mentions(prompt: &str) -> Vec<i64> {
    const TOKEN: &[u8] = b"@thread:";
    let b = prompt.as_bytes();
    let space = |i: usize| i >= b.len() || b[i].is_ascii_whitespace();
    let mut found = vec![];
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'`' {
            i = past_code(b, i);
        } else if b[i] == b'@' && (i == 0 || space(i - 1)) {
            if b.get(i + 1) == Some(&b'"') {
                i = past_quoted(b, i + 1);
                continue;
            }
            if b[i..].starts_with(TOKEN) {
                let at = i + TOKEN.len();
                let end = at + b[at..].iter().take_while(|c| c.is_ascii_digit()).count();
                let closed = space(end)
                    || (matches!(b[end], b'.' | b',' | b';' | b':' | b'!' | b'?')
                        && space(end + 1));
                if end > at && closed {
                    found.extend(prompt[at..end].parse::<i64>().ok());
                    i = match b[end..].starts_with(b" \"") {
                        true => past_quoted(b, end + 1),
                        false => end,
                    };
                    continue;
                }
            }
            // Any other @ word (a file, a Pilot, a token with more after it) is skipped whole.
            i += b[i..]
                .iter()
                .take_while(|c| !c.is_ascii_whitespace())
                .count();
        } else {
            i += 1;
        }
    }
    found
}

/// Past the JSON string that opens at `b[at]` (`"`); an unclosed one runs to the end.
fn past_quoted(b: &[u8], at: usize) -> usize {
    let mut i = at + 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'"' => return i + 1,
            _ => i += 1,
        }
    }
    b.len()
}

/// Past the code that a run of backticks opens at `b[at]`: to the end of the same run. With no such run, a fence
/// (three or more) is code to the end, as Markdown draws it, and a shorter run is a plain backtick.
fn past_code(b: &[u8], at: usize) -> usize {
    let run = b[at..].iter().take_while(|&&c| c == b'`').count();
    let mut i = at + run;
    while i < b.len() {
        let next = b[i..].iter().take_while(|&&c| c == b'`').count();
        if next == run {
            return i + run;
        }
        i += next.max(1);
    }
    if run >= 3 {
        b.len()
    } else {
        at + run
    }
}

/// The setup's `seq-max-agents` for `lead`. It only lowers the budget, never raises it.
pub fn set_profile_cap(store: &Store, lead: i64, n: usize) -> crate::store::Result<()> {
    store.set_kv(&profile_cap_key(lead), &n.max(1).to_string())
}

fn stored_cap(store: &Store, key: &str) -> Option<usize> {
    store
        .kv(key)
        .ok()
        .flatten()
        .and_then(|v| v.parse().ok())
        .filter(|&n| n >= 1)
}

/// The child-agent budget for `lead`: the lower of the chat's cap (a per-chat override, or `default`, the harness
/// team limit, usually [`TEAM_LIMIT`]) and the setup's cap.
pub fn child_cap(store: &Store, lead: i64, default: usize) -> usize {
    let chat = stored_cap(store, &child_cap_key(lead)).unwrap_or(default.max(1));
    stored_cap(store, &profile_cap_key(lead)).map_or(chat, |p| p.min(chat))
}

/// Persist a per-chat child-agent budget. `0` is stored as 1.
pub fn set_child_cap(store: &Store, lead: i64, n: usize) -> crate::store::Result<()> {
    store.set_kv(&child_cap_key(lead), &n.max(1).to_string())
}

/// Side threads of `lead` that still occupy a slot (`queued`, `running` or `waiting`).
pub fn in_flight(store: &Store, lead: i64) -> crate::store::Result<usize> {
    Ok(list(store, lead)?
        .into_iter()
        .filter(|t| {
            matches!(
                ThreadStatus::parse(&t.status),
                Some(ThreadStatus::Queued | ThreadStatus::Running)
            )
        })
        .count())
}

/// `Some(cap)` when another `delegate` would go past the child-agent budget.
pub fn extra_child_cap(
    store: &Store,
    lead: i64,
    default: usize,
) -> crate::store::Result<Option<usize>> {
    let cap = child_cap(store, lead, default);
    Ok((in_flight(store, lead)? >= cap).then_some(cap))
}

/// A side thread as its lead sees it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamThread {
    pub thread_id: i64,
    pub agent: String,
    /// The model label it was asked to run on ("GPT-6 Luna"), when it was asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub title: String,
    /// queued, running, done or failed.
    pub status: String,
    /// True once the lead archived it (`thread_archive`) or it sat finished and idle; a message to it clears this.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
}

/// What a lead's `thread rename` or `thread settle` changes on a thread it may edit ([`editable`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadEdit {
    Rename { title: String },
    Settle,
}

/// A thread as the sidebar shows it after a [`ThreadEdit`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditedThread {
    pub thread_id: i64,
    pub title: String,
    pub settled: bool,
    pub archived: bool,
}

/// One line of a side thread's conversation: who said it (`lead`, `agent`) and the text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamMessage {
    pub role: String,
    pub text: String,
}

/// What `read` returns: the thread and the newest of its conversation, oldest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamTranscript {
    #[serde(flatten)]
    pub thread: TeamThread,
    pub messages: Vec<TeamMessage>,
    /// Set when the page cap dropped earlier messages; says how many and how to reach them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// A side thread's title: the task's first sentence or line, at most 48 characters. A longer one ends on a whole
/// word and an ellipsis (a single word longer than the room is cut).
pub fn title_of(prompt: &str) -> String {
    task_excerpt(prompt.split(['.', '\n']).next().unwrap_or(prompt), 48)
}

/// Keep the end of a task title or report readable when it exceeds its character budget.
pub fn task_excerpt(text: &str, limit: usize) -> String {
    if limit == 0 {
        return String::new();
    }
    if text.chars().nth(limit).is_none() {
        return text.to_string();
    }
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(limit - 1).collect();
    let whole = chars.next().is_some_and(char::is_whitespace);
    let cut = match head.rfind(char::is_whitespace) {
        _ if whole => head.trim_end(),
        Some(at) if !head[..at].trim_end().is_empty() => head[..at].trim_end(),
        _ => head.as_str(),
    };
    format!("{cut}\u{2026}")
}

/// The `model` marker stored first in a side thread that was asked for a model or effort (`thread_messages` kind
/// `"model"`): a reopened thread's header shows the model it ran ("Haiku 5.5"), and a later re-prompt starts on the
/// same one. Not text: no prompt carries it.
pub fn model_marker(run: &crate::providers::DelegateRun) -> Option<String> {
    (run.model.is_some() || run.effort.is_some()).then(|| {
        serde_json::json!({ "type": "model", "model": run.model, "effort": run.effort, "label": run.label })
            .to_string()
    })
}

fn marker(store: &Store, thread: i64) -> Option<serde_json::Value> {
    // The thread's first model row, however many rows its runs added after it (`messages(_, 0, _)` reads the newest).
    store
        .messages(thread, -1, 8)
        .ok()?
        .into_iter()
        .find(|m| m.kind == "model")
        .and_then(|m| crate::json_from_str(&m.body).ok())
}

/// The model id and effort a side thread was started with (its marker), so a re-prompt runs on the same.
pub fn asked_of(store: &Store, thread: i64) -> (Option<String>, Option<String>) {
    let mark = marker(store, thread);
    let get = |k: &str| {
        mark.as_ref()
            .and_then(|v| v.get(k))
            .and_then(|x| x.as_str())
            .map(String::from)
    };
    (get("model"), get("effort"))
}

/// The model and effort a turn in `thread` runs on when the person (or the UI on their behalf) typed in it: a side thread
/// that was started on a model keeps it, so a reply in a thread a lead started on GPT-6 Luna does not move to the agent's
/// default (GPT-6.1 Sol), which is what the thread's composer sends, since it has no picker. Any other thread, and a side
/// thread started with no model asked, runs on what was passed in.
pub fn reply_model(
    store: &Store,
    thread: i64,
    model: Option<String>,
    effort: Option<String>,
) -> (Option<String>, Option<String>) {
    let side = store
        .thread(thread)
        .ok()
        .flatten()
        .is_some_and(|t| t.parent_id.is_some());
    if !side {
        return (model, effort);
    }
    match asked_of(store, thread) {
        (Some(m), e) => (Some(m), e.or(effort)),
        (None, _) => (model, effort),
    }
}

/// The marker a child thread inherits when no run explicitly named a model: the parent's own marker first, then the
/// default model settings give this agent, then the provider's default row. It keeps a hand-opened sub-thread's model
/// visible and makes its next turn continue on the same model instead of falling back silently.
pub fn inherited_model_marker(store: &Store, parent: i64, agent: &str) -> Option<String> {
    let make = |model: Option<&str>, effort: Option<&str>| {
        crate::providers::delegate_args(agent, model, effort)
            .ok()
            .and_then(|run| model_marker(&run))
    };
    let (parent_model, parent_effort) = asked_of(store, parent);
    if parent_model.is_some() || parent_effort.is_some() {
        if let Some(mark) = make(parent_model.as_deref(), parent_effort.as_deref()) {
            return Some(mark);
        }
    }
    let workspace = store.thread_workspace(parent).ok().flatten();
    let configured = store.app_settings(workspace.as_deref()).ok().and_then(|s| {
        let d = &s.values["default_model"];
        (d["provider"].as_str() == Some(agent))
            .then(|| d["model"].as_str().map(str::to_string))
            .flatten()
    });
    if let Some(mark) = make(configured.as_deref(), None) {
        return Some(mark);
    }
    crate::providers::registry()
        .provider(agent)
        .and_then(|p| p.model("default").map(|_| make(Some("default"), None)))
        .flatten()
}

/// The model label stored first in a side thread (`model` marker), when it has one.
pub fn model_of(store: &Store, thread: i64) -> Option<String> {
    marker(store, thread)?
        .get("label")?
        .as_str()
        .map(String::from)
}

fn status_word(raw: &str) -> &'static str {
    match raw {
        "queued" => "queued",
        "running" | "waiting" | "wait" | "run" => "running",
        "failed" | "error" => "failed",
        "stopped" => "stopped",
        _ => "done",
    }
}

fn view(store: &Store, t: crate::store::Thread) -> TeamThread {
    TeamThread {
        thread_id: t.id,
        model: model_of(store, t.id),
        agent: t.agent,
        title: t.title,
        status: status_word(&t.status).into(),
        archived: t.archived,
    }
}

/// The side threads `lead` started, oldest first.
pub fn list(store: &Store, lead: i64) -> crate::store::Result<Vec<TeamThread>> {
    let mut kids: Vec<_> = store
        .threads()?
        .into_iter()
        .filter(|t| t.parent_id == Some(lead) && t.kind == "chat")
        .collect();
    crate::sort::by_key(&mut kids, |t| t.id);
    Ok(kids.into_iter().map(|t| view(store, t)).collect())
}

/// One of `lead`'s side threads with the newest `limit` lines of its conversation. A thread that is not the lead's is
/// refused (a lead reads its own team, not every chat in the app).
pub fn read(store: &Store, lead: i64, thread: i64, limit: usize) -> Result<TeamTranscript, String> {
    read_page(store, lead, thread, limit, 0)
}

/// [`read`] past the newest `offset` lines (an earlier page's). C1c: the page spends one
/// [`crate::connectors::RESULT_BODY_MAX`] budget newest first on the lines as sent (`connectors::cap_items`): a line
/// that does not fit waits for the next page whole, only a first line over the budget alone is cut and marked, and
/// `note` says how many earlier lines are not shown and the `offset` that reads them.
pub fn read_page(
    store: &Store,
    lead: i64,
    thread: i64,
    limit: usize,
    offset: usize,
) -> Result<TeamTranscript, String> {
    let t = owned(store, lead, thread)?;
    let limit = limit.clamp(1, 200);
    // Streamed text arrives as many adjacent rows. Read enough recent rows to reconstruct the
    // requested number of conversation messages, while preserving non-text rows as boundaries.
    let row_limit = limit.saturating_add(offset).saturating_mul(100).min(20_000);
    let rows = store
        .messages_before(thread, i64::MAX, row_limit as i64)
        .map_err(|e| e.to_string())?;
    // A full window may have begun inside a line, and may not reach the first one.
    let more = rows.len() >= row_limit;
    let mut msgs: Vec<(String, String)> = Vec::new();
    let mut boundary = true;
    for row in rows {
        if row.kind != "text" {
            boundary = true;
            continue;
        }
        if !boundary && msgs.last().is_some_and(|(role, _)| role == &row.role) {
            let (_, body) = msgs.last_mut().expect("checked above");
            body.push_str(&row.body);
        } else {
            msgs.push((row.role, row.body));
        }
        boundary = false;
    }
    if more && !msgs.is_empty() {
        msgs.remove(0);
    }
    let reach = msgs.len();
    if offset > 0 && offset >= reach {
        return Ok(TeamTranscript {
            thread: view(store, t),
            messages: vec![],
            note: Some(format!(
                "no lines at offset {offset}; the thread has {reach}"
            )),
        });
    }
    msgs.truncate(reach - offset);
    let older = msgs.len().saturating_sub(limit);
    msgs.drain(..older);
    msgs.reverse();
    let mut page: Vec<TeamMessage> = msgs
        .into_iter()
        .map(|(role, text)| TeamMessage {
            role: if role == "user" { "lead" } else { "agent" }.into(),
            text,
        })
        .collect();
    let frame: Vec<usize> = page
        .iter()
        .map(|m| {
            let row = TeamMessage {
                role: m.role.clone(),
                text: String::new(),
            };
            crate::json_to_string(&row).map_or(64, |j| j.len() + 1)
        })
        .collect();
    let mut texts: Vec<String> = page
        .iter_mut()
        .map(|m| std::mem::take(&mut m.text))
        .collect();
    let (kept, _) = crate::connectors::cap_items(&mut texts, &frame);
    let dropped = older + page.len() - kept;
    page.truncate(kept);
    for (m, text) in page.iter_mut().zip(texts) {
        m.text = text;
    }
    page.reverse();
    let next = offset + kept;
    Ok(TeamTranscript {
        thread: view(store, t),
        messages: page,
        note: match (dropped, more) {
            (0, false) => None,
            (0, true) => Some(format!(
                "earlier messages may exist; read again with offset {next}"
            )),
            (n, false) => Some(format!(
                "{n} earlier messages not shown; read again with offset {next}"
            )),
            (n, true) => Some(format!(
                "{n} or more earlier messages not shown; read again with offset {next}"
            )),
        },
    })
}

/// The most messages of the asking chat a side thread's first turn reads, and the most bytes they take.
pub const LEAD_CONTEXT_MESSAGES: usize = 8;
pub const LEAD_CONTEXT_BYTES: usize = 4 * 1024;
const LEAD_CONTEXT_LINE: usize = 600;

/// A side thread's first prompt: the chat that started it (its title and its last few said lines, streamed parts
/// joined, oldest first, at most [`LEAD_CONTEXT_BYTES`]) and then `task`, so a run asked "ask Claude about this" knows
/// what "this" is. `task` alone when that chat said nothing.
pub fn with_lead_context(store: &Store, lead: i64, task: &str) -> String {
    let Ok(rows) = store.messages_before(lead, i64::MAX, 2_000) else {
        return task.to_string();
    };
    let mut said: Vec<(String, String)> = Vec::new();
    let mut boundary = true;
    for row in rows {
        if row.kind != "text" {
            boundary = true;
            continue;
        }
        let body = crate::json_from_str::<serde_json::Value>(&row.body)
            .ok()
            .and_then(|v| v["delta"].as_str().map(str::to_string))
            .unwrap_or(row.body);
        match said.last_mut() {
            Some((role, text)) if !boundary && *role == row.role => text.push_str(&body),
            _ => said.push((row.role, body)),
        }
        boundary = false;
    }
    let mut lines: Vec<String> = Vec::new();
    let mut used = 0;
    for (role, text) in said.iter().rev().take(LEAD_CONTEXT_MESSAGES) {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            continue;
        }
        let mut cut: String = text.chars().take(LEAD_CONTEXT_LINE).collect();
        if cut.len() < text.len() {
            cut.push_str("...");
        }
        let line = format!("{}: {cut}", if role == "user" { "Person" } else { "Agent" });
        if used + line.len() > LEAD_CONTEXT_BYTES {
            break;
        }
        used += line.len() + 1;
        lines.push(line);
    }
    if lines.is_empty() {
        return task.to_string();
    }
    lines.reverse();
    let title = store
        .thread(lead)
        .ok()
        .flatten()
        .map(|t| t.title)
        .unwrap_or_default();
    format!(
        "You were asked from the chat \"{title}\". It ended like this, oldest first:\n{}\n\nYour task:\n{task}",
        lines.join("\n")
    )
}

/// The side thread `thread` of `lead`, or why it is not reachable.
pub fn owned(store: &Store, lead: i64, thread: i64) -> Result<crate::store::Thread, String> {
    match store.thread(thread).map_err(|e| e.to_string())? {
        Some(t) if t.parent_id == Some(lead) => Ok(t),
        Some(_) => Err(format!(
            "thread {thread} is not one of your side threads. List yours with threads."
        )),
        None => Err(format!("no thread {thread}")),
    }
}

/// A side thread's `await` id. It names the thread, so the app started again after a close still knows which thread an
/// id means: a counter kept in the closed process named nothing in the next one, or another thread.
pub fn task_id(thread: i64) -> String {
    format!("thread-{thread}")
}

/// The thread an `await` id names: [`task_id`]'s, or a linked computer's (`remote-<thread>`, `Store::create_remote_task`).
pub fn task_thread(task_id: &str) -> Option<i64> {
    task_id
        .strip_prefix("thread-")
        .or_else(|| task_id.strip_prefix("remote-"))?
        .parse()
        .ok()
}

/// How many of a lead's side threads [`open_note`] names.
const OPEN_NOTE_MAX: usize = 8;

/// The side threads `lead` has not put away (working, or ended and not archived), newest last, for a fresh session's
/// prompt. After the app closed under a lead's turn, its Retry is a fresh session that did not see its `delegate`
/// calls: told what it already started, it awaits or messages those threads instead of starting the work again.
/// `None` when there are none.
pub fn open_note(store: &Store, lead: i64) -> Option<String> {
    let open: Vec<TeamThread> = list(store, lead)
        .ok()?
        .into_iter()
        .filter(|t| !t.archived)
        .collect();
    let skip = open.len().saturating_sub(OPEN_NOTE_MAX);
    let lines: Vec<String> = open[skip..]
        .iter()
        .map(|t| {
            format!(
                "- {} \"{}\" ({}): {}",
                task_id(t.thread_id),
                t.title,
                t.agent,
                t.status
            )
        })
        .collect();
    (!lines.is_empty()).then(|| {
        format!(
            "Sub-threads you started earlier, not archived. await one's task_id for its result, or thread_message it to go on; do not start the same work again:\n{}\n\n",
            lines.join("\n")
        )
    })
}

/// Archive (or restore) `lead`'s side thread `thread` (`thread_archive`). A thread that is still working is refused: it
/// is not finished, and the lead would lose sight of it. Returns the thread as the lead now sees it.
/// One of the lead's side threads as the lead sees it, or why it is not the lead's.
pub fn owned_view(store: &Store, lead: i64, thread: i64) -> Result<TeamThread, String> {
    owned(store, lead, thread).map(|t| view(store, t))
}

/// The thread `lead`'s run may rename, settle or archive: its own (`None`), one of its side threads, or a thread the
/// person named with `@thread:<id>` in a prompt of this chat's top thread. Only the person's words there count: a side
/// thread's prompts are its lead's (`delegate`, a thread message), an agent's. Any other thread stays the person's.
pub fn editable(
    store: &Store,
    lead: i64,
    thread: Option<i64>,
) -> Result<crate::store::Thread, String> {
    let id = thread.unwrap_or(lead);
    let t = store
        .thread(id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("no thread {id}"))?;
    if id == lead || t.parent_id == Some(lead) {
        return Ok(t);
    }
    let top = crate::inbox::root_of(store, lead)
        .and_then(|r| store.thread(r).ok().flatten())
        .filter(|r| r.parent_id.is_none());
    if let Some(top) = top {
        if store
            .owner_mentions_thread(top.id, id)
            .map_err(|e| e.to_string())?
        {
            return Ok(t);
        }
    }
    Err(format!(
        "thread {id} is in another chat. The person can hand it to you by mentioning it here as @thread:{id}."
    ))
}

/// Rename or settle a thread the lead may edit ([`editable`]). A title gets the rules of a chat's own name
/// ([`crate::naming::clean_title`]): one short line.
pub fn edit(
    store: &Store,
    lead: i64,
    thread: Option<i64>,
    edit: &ThreadEdit,
) -> Result<EditedThread, String> {
    let id = editable(store, lead, thread)?.id;
    let db = |e: rusqlite::Error| e.to_string();
    match edit {
        ThreadEdit::Rename { title } => {
            let title = crate::naming::clean_title(title)
                .ok_or("a title is one short line of at most 7 words")?;
            store.rename_thread(id, &title).map_err(db)?;
        }
        ThreadEdit::Settle => {
            store
                .set_thread_settled(id, true, crate::store::now())
                .map_err(db)?;
        }
    }
    let t = store.thread(id).map_err(db)?.ok_or("the thread is gone")?;
    let settled = store
        .thread_marks()
        .map_err(db)?
        .get(&id)
        .is_some_and(|m| m.settled_at.is_some());
    Ok(EditedThread {
        thread_id: id,
        title: t.title,
        settled,
        archived: t.archived,
    })
}

/// Archive (or restore) a finished thread the lead may edit ([`editable`]): one of its side threads, or one the person
/// mentioned in this chat.
pub fn set_archived(
    store: &Store,
    lead: i64,
    thread: i64,
    archived: bool,
) -> Result<TeamThread, String> {
    let t = editable(store, lead, Some(thread))?;
    // Legacy spellings ("wait"/"run") parse to no ThreadStatus but status_word still counts them as working.
    let word = status_word(&t.status);
    let still_working = ThreadStatus::parse(&t.status).map_or_else(
        || matches!(word, "running" | "queued"),
        ThreadStatus::is_working,
    );
    if archived && still_working {
        return Err(format!(
            "thread {thread} is still working. await it, then archive it."
        ));
    }
    store
        .set_archived(thread, archived, crate::store::ArchiveSource::Tool)
        .map_err(|e| e.to_string())?;
    let t = editable(store, lead, Some(thread))?;
    Ok(view(store, t))
}

/// The idle archive's sweep as of `now_ms`: finished side threads idle for `minutes` archive themselves; 0 minutes is off.
/// Returns the ids archived (the app tells the UI).
pub fn sweep_idle(store: &Store, now_ms: i64, minutes: u32) -> crate::store::Result<Vec<i64>> {
    if minutes == 0 {
        return Ok(Vec::new());
    }
    store.archive_idle(now_ms, i64::from(minutes) * 60_000)
}

/// A new turn of `lead`'s side thread `thread` with `prompt` (`thread_message`), or why not. The check that the thread
/// is not working and the claim (its prompt stored, status `queued`) are one call on the locked store, so two calls that
/// race cannot both pass the check (security review of ux-w17, M1). The caller sets `running` once a slot is its.
pub fn claim_turn(
    store: &Store,
    lead: i64,
    thread: i64,
    prompt: &str,
) -> Result<crate::store::Thread, String> {
    claim_turn_inner(store, lead, thread, prompt, None).map(|(t, _)| t)
}

/// Like [`claim_turn`], also tying the newly stored prompt to the actual run atomically. The thread, and the stored
/// prompt's message id.
pub fn claim_turn_for_run(
    store: &Store,
    lead: i64,
    thread: i64,
    prompt: &str,
    run_id: &str,
) -> Result<(crate::store::Thread, i64), String> {
    claim_turn_inner(store, lead, thread, prompt, Some(run_id))
}

fn claim_turn_inner(
    store: &Store,
    lead: i64,
    thread: i64,
    prompt: &str,
    run_id: Option<&str>,
) -> Result<(crate::store::Thread, i64), String> {
    let t = owned(store, lead, thread)?;
    if ThreadStatus::parse(&t.status).is_some_and(ThreadStatus::is_working) {
        return Err(format!(
            "thread {thread} is still working. await it, then message it."
        ));
    }
    let id = match run_id {
        Some(run_id) => store.add_run_message(run_id, thread, "user", "text", prompt),
        None => store.add_message(thread, "user", "text", prompt),
    }
    .map_err(|e| e.to_string())?;
    // A message brings an archived thread back.
    store
        .set_archived(thread, false, crate::store::ArchiveSource::Tool)
        .map_err(|e| e.to_string())?;
    store
        .set_status(thread, "queued")
        .map_err(|e| e.to_string())?;
    Ok((t, id))
}

/// Where a coding task handed off to a coding thread works ([`handoff_folder`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Folder {
    At(String),
    /// The person was asked which one on question card `ask` in the lead's thread; nothing is picked yet.
    Asked(i64),
    /// No folder anywhere and no project to pick: it runs where it would have without one.
    Here,
}

/// The question card's topic for a handoff's folder.
pub const FOLDER_TOPIC: &str = "folder";
/// The question card's topic for a handoff's model.
pub const MODEL_TOPIC: &str = "model";

/// The pick on the newest `topic` question card in `thread` ([`ask_once`]), or that card still waiting, or none asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    Picked(String),
    Waiting(i64),
    None,
}

/// Asks the person `question` once on the kit question card in `thread` (the card `approval_ask` draws), tagged with
/// `topic`: a card of that topic still waiting is not asked again, and a pick is returned.
pub fn ask_once(
    s: &Store,
    thread: i64,
    topic: &str,
    question: &str,
    options: &[String],
    by: Option<&str>,
) -> Result<Asked, String> {
    match asked(s, thread, topic)? {
        Asked::None => {}
        known => return Ok(known),
    }
    if options.is_empty() {
        return Ok(Asked::None);
    }
    let row = serde_json::json!({"type": "card", "card": "question", "title": question, "body": "", "options": options, "ask": true, "topic": topic});
    let id = s
        .add_message_by(thread, "assistant", "card", &row.to_string(), by)
        .map_err(|e| e.to_string())?;
    Ok(Asked::Waiting(id))
}

/// The newest `topic` question card in `thread`: its pick, or that it waits, or none.
fn asked(s: &Store, thread: i64, topic: &str) -> Result<Asked, String> {
    let card = s
        .conn
        .query_row(
            "SELECT id, body FROM messages WHERE thread_id=?1 AND kind='card' AND body LIKE ?2 ORDER BY id DESC LIMIT 1",
            rusqlite::params![thread, format!("%\"topic\":\"{topic}\"%")],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
        )
        .ok();
    let Some((id, body)) = card else {
        return Ok(Asked::None);
    };
    let v: serde_json::Value = crate::json_from_str(&body).unwrap_or_default();
    if v["topic"] != topic {
        return Ok(Asked::None);
    }
    Ok(
        match s.card_answer_of(thread, id).map_err(|e| e.to_string())? {
            Some(pick) => Asked::Picked(pick),
            None => Asked::Waiting(id),
        },
    )
}

/// Where a coding task a lead in `lead` hands off works: the folder it names (one of the person's projects by name or
/// path, else a folder that exists; `~/` is `home`), else the lead thread's project, else the newest coding thread's;
/// when none tells, the person is asked once on a question card listing their projects.
pub fn handoff_folder(
    s: &Store,
    lead: i64,
    named: Option<&str>,
    home: &std::path::Path,
    by: Option<&str>,
) -> Result<Folder, String> {
    let projects = s.projects().map_err(|e| e.to_string())?;
    let trim = |p: &str| p.trim().trim_end_matches(['/', '\\']).to_string();
    let known = |n: &str| {
        projects
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(n.trim()) || trim(&p.path) == trim(n))
            .map(|p| trim(&p.path))
    };
    if let Some(n) = named.map(str::trim).filter(|n| !n.is_empty()) {
        if let Some(p) = known(n) {
            return Ok(Folder::At(p));
        }
        let path = match n.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None if n == "~" => home.to_path_buf(),
            None => std::path::PathBuf::from(n),
        };
        return std::fs::canonicalize(&path)
            .ok()
            .filter(|p| p.is_dir())
            .map(|p| Folder::At(p.to_string_lossy().into_owned()))
            .ok_or_else(|| format!("There is no folder {n}: name one of the person's projects or a folder that exists."));
    }
    let lead_thread = s.thread(lead).map_err(|e| e.to_string())?;
    if let Some(p) = lead_thread
        .and_then(|t| t.project)
        .filter(|p| !p.trim().is_empty())
    {
        return Ok(Folder::At(p));
    }
    let newest = s
        .threads()
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|t| t.kind == "chat" && t.project.as_deref().is_some_and(|p| !p.trim().is_empty()))
        .find(|t| !crate::groupchat::routes_code(s, t.id, false));
    if let Some(p) = newest.and_then(|t| t.project) {
        return Ok(Folder::At(p));
    }
    let names: Vec<String> = projects.iter().map(|p| p.name.clone()).collect();
    match ask_once(
        s,
        lead,
        FOLDER_TOPIC,
        "Which project is this in?",
        &names,
        by,
    )? {
        Asked::Picked(pick) => known(&pick)
            .map(Folder::At)
            .ok_or_else(|| format!("{pick} is not one of the person's projects.")),
        Asked::Waiting(id) => Ok(Folder::Asked(id)),
        // No project to pick from: nothing to ask, so it runs where it would have.
        Asked::None => Ok(Folder::Here),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A coding thread whose run left more than a
    /// page of rows (its edit's steps, its answer, the check after the edit) still names the model it started on.
    #[test]
    fn a_long_thread_keeps_the_model_it_started_on() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Fix the typo", "claude", None).unwrap();
        s.add_message(t, "user", "text", "Fix the typo in README.md.")
            .unwrap();
        s.add_message(
            t,
            "agent",
            "model",
            r#"{"type":"model","model":"sonnet","effort":"high","label":"Sonnet 4.6"}"#,
        )
        .unwrap();
        assert_eq!(
            model_of(&s, t).as_deref(),
            Some("Sonnet 4.6"),
            "control: a short thread"
        );
        for k in 0..12 {
            s.add_message(t, "agent", "step", &format!(r#"{{"type":"step","kind":"edit","label":"Edited","target":"README.md","status":"done","id":"e{k}"}}"#)).unwrap();
        }
        assert_eq!(model_of(&s, t).as_deref(), Some("Sonnet 4.6"));
        assert_eq!(
            asked_of(&s, t),
            (Some("sonnet".into()), Some("high".into()))
        );
    }

    fn dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("seq-handoff-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("home/demo")).unwrap();
        std::fs::canonicalize(&d).unwrap()
    }

    /// Coding tasks hand off from a channel, a Pilot session or a group chat alike. The folder a handoff works in: the one named (a project by name or path, or a folder that
    /// exists), else the lead thread's, else the newest coding thread's.
    #[test]
    fn a_handoff_works_in_the_named_folder_else_the_threads_else_the_newest_coding_threads() {
        let d = dir("pick");
        let home = d.join("home");
        let s = Store::memory_db().unwrap();
        s.add_project("site", "Site", "/work/site").unwrap();
        let own = s
            .create_thread_as("Lead", "claude", None, "chat", None)
            .unwrap();
        s.set_kv(&crate::teammates::dm_thread_key(own), "lead")
            .unwrap();
        let at = |named: Option<&str>| handoff_folder(&s, own, named, &home, None).unwrap();
        assert_eq!(
            at(Some("Site")),
            Folder::At("/work/site".into()),
            "a project by name"
        );
        assert_eq!(
            at(Some("/work/site/")),
            Folder::At("/work/site".into()),
            "a project by path"
        );
        let demo = home.join("demo").to_string_lossy().into_owned();
        assert_eq!(
            at(Some("~/demo")),
            Folder::At(demo.clone()),
            "a folder that exists"
        );
        assert!(
            handoff_folder(&s, own, Some("~/nowhere"), &home, None).is_err(),
            "a folder that does not"
        );
        s.create_thread_as("Older", "claude", None, "chat", Some("/work/old"))
            .unwrap();
        let newer = s
            .create_thread_as("Fix login", "claude", None, "chat", Some("/work/app"))
            .unwrap();
        s.set_status(newer, "done").unwrap();
        // A room and a Pilot's own chat with a folder are not coding threads.
        s.create_thread_as("launch", "claude", None, "project", Some("/work/room"))
            .unwrap();
        assert_eq!(
            at(None),
            Folder::At("/work/app".into()),
            "the newest coding thread's"
        );
        let room = s
            .create_thread_as("Lead", "claude", None, "project", Some("/work/site"))
            .unwrap();
        assert_eq!(
            handoff_folder(&s, room, None, &home, None).unwrap(),
            Folder::At("/work/site".into()),
            "the lead thread's own"
        );
        std::fs::remove_dir_all(&d).ok();
    }

    /// When nothing tells which folder, the person is asked once on the question card with their projects; a second
    /// handoff while it waits asks nothing new, and their pick is the folder.
    #[test]
    fn a_handoff_with_no_folder_asks_the_person_once_and_takes_the_pick() {
        let d = dir("ask");
        let s = Store::memory_db().unwrap();
        s.add_project("site", "Site", "/work/site").unwrap();
        s.add_project("app", "App", "/work/app").unwrap();
        let own = s
            .create_thread_as("Lead", "claude", None, "chat", None)
            .unwrap();
        s.set_kv(&crate::teammates::dm_thread_key(own), "lead")
            .unwrap();
        let ask = match handoff_folder(&s, own, None, &d, Some("mate:lead")).unwrap() {
            Folder::Asked(id) => id,
            other => panic!("asked: {other:?}"),
        };
        let cards = |s: &Store| {
            s.messages(own, 0, 100)
                .unwrap()
                .into_iter()
                .filter(|m| m.kind == "card")
                .collect::<Vec<_>>()
        };
        let made = cards(&s);
        assert_eq!(made.len(), 1);
        let card: serde_json::Value = serde_json::from_str(&made[0].body).unwrap();
        assert_eq!(
            (card["card"].as_str(), card["ask"].as_bool()),
            (Some("question"), Some(true))
        );
        assert_eq!(card["options"], serde_json::json!(["Site", "App"]));
        assert_eq!(
            handoff_folder(&s, own, None, &d, Some("mate:lead")).unwrap(),
            Folder::Asked(ask)
        );
        assert_eq!(cards(&s).len(), 1, "asked once");
        s.card_answer(own, ask, "App", "me").unwrap();
        assert_eq!(
            handoff_folder(&s, own, None, &d, Some("mate:lead")).unwrap(),
            Folder::At("/work/app".into())
        );
        std::fs::remove_dir_all(&d).ok();
    }

    /// With no project to pick and no folder anywhere, there is nothing to ask: the handoff runs where it would have
    /// (a research task from a Pilot's own chat still starts), never refused.
    #[test]
    fn a_handoff_with_no_project_anywhere_runs_where_it_would_have() {
        let d = dir("none");
        let s = Store::memory_db().unwrap();
        let own = s
            .create_thread_as("Lead", "claude", None, "chat", None)
            .unwrap();
        s.set_kv(&crate::teammates::dm_thread_key(own), "lead")
            .unwrap();
        assert_eq!(
            handoff_folder(&s, own, None, &d, Some("mate:lead")).unwrap(),
            Folder::Here
        );
        assert!(
            s.messages(own, 0, 100)
                .unwrap()
                .iter()
                .all(|m| m.kind != "card"),
            "no card with nothing on it"
        );
        std::fs::remove_dir_all(&d).ok();
    }

    /// A finished sub-thread could be archived with no one asking. Each archive now says who did it: the
    /// idle sweep, a lead's tool or the person's menu. A restore records nothing.
    #[test]
    fn every_archive_says_who_did_it() {
        use crate::store::ArchiveSource;
        let s = Store::memory_db().unwrap();
        let lead = s.create_thread("Lead", "codex", None).unwrap();
        let mk = || {
            let t = s
                .create_thread_as("kid", "claude", Some(lead), "chat", None)
                .unwrap();
            s.set_status(t, "done").unwrap();
            t
        };
        let swept = mk();
        let at = s.thread(swept).unwrap().unwrap().updated_at;
        assert_eq!(
            sweep_idle(&s, at + 721 * 60_000, 720).unwrap(),
            [swept],
            "control: the sweep took it"
        );
        let (asked, menu) = (mk(), mk());
        set_archived(&s, lead, asked, true).unwrap();
        s.set_archived(menu, true, ArchiveSource::Menu).unwrap();
        assert_eq!(s.archive_sources(swept).unwrap(), ["sweep"]);
        assert_eq!(s.archive_sources(asked).unwrap(), ["mcp"]);
        assert_eq!(s.archive_sources(menu).unwrap(), ["menu"]);
        set_archived(&s, lead, asked, false).unwrap();
        assert_eq!(
            s.archive_sources(asked).unwrap(),
            ["mcp"],
            "a restore records nothing"
        );
    }

    #[test]
    fn a_turn_starts_at_most_its_cap_of_sub_threads_and_only_in_its_window() {
        let spawns = TurnSpawns::default();
        for _ in 0..TURN_SPAWN_CAP {
            assert!(spawns.admit("run-a", 0).is_ok());
        }
        let why = spawns.admit("run-a", 1).unwrap_err();
        assert!(
            why.contains("thread_message"),
            "it names the way to reopen one: {why}"
        );
        assert!(
            spawns.admit("run-b", 1).is_ok(),
            "another turn has its own count"
        );
        let late = spawns
            .admit("run-b", 1 + TURN_SPAWN_WINDOW_MS + 1)
            .unwrap_err(); // run-b began at 1
        assert!(
            late.contains("thread_message"),
            "past the window too: {late}"
        );
    }

    #[test]
    fn a_lead_lists_and_reads_only_its_own_threads_across_sessions() {
        let s = Store::memory_db().unwrap();
        let lead = s.create_thread("Lead", "codex", None).unwrap();
        let other = s.create_thread("Other chat", "codex", None).unwrap();
        let a = s
            .create_thread_as("Check A", "claude", Some(lead), "chat", None)
            .unwrap();
        let b = s
            .create_thread_as("Check B", "codex", Some(lead), "chat", None)
            .unwrap();
        let foreign = s
            .create_thread_as("Not yours", "codex", Some(other), "chat", None)
            .unwrap();
        s.add_message(a, "user", "text", "look at A").unwrap();
        s.add_message(
            a,
            "agent",
            "model",
            "{\"type\":\"model\",\"model\":\"claude-haiku-5-5\",\"effort\":\"low\",\"label\":\"Haiku 5.5\"}",
        )
        .unwrap();
        s.add_message(a, "agent", "text", "A is fine").unwrap();
        s.set_status(a, "done").unwrap();
        s.set_status(b, "queued").unwrap();
        let l = list(&s, lead).unwrap();
        assert_eq!(l.iter().map(|t| t.thread_id).collect::<Vec<_>>(), [a, b]);
        assert_eq!(l[0].model.as_deref(), Some("Haiku 5.5"));
        assert_eq!(
            (l[0].status.as_str(), l[1].status.as_str()),
            ("done", "queued")
        );
        assert_eq!(
            asked_of(&s, a),
            (Some("claude-haiku-5-5".into()), Some("low".into())),
            "a re-prompt starts on the same model and effort"
        );
        assert_eq!(asked_of(&s, b), (None, None));
        let t = read(&s, lead, a, 10).unwrap();
        assert_eq!(
            t.messages,
            [
                TeamMessage {
                    role: "lead".into(),
                    text: "look at A".into()
                },
                TeamMessage {
                    role: "agent".into(),
                    text: "A is fine".into()
                },
            ],
            "the model marker is not conversation"
        );
        // Negative control: another chat's thread, and one that does not exist, are refused.
        assert!(read(&s, lead, foreign, 10)
            .unwrap_err()
            .contains("not one of your"));
        assert!(read(&s, lead, 9999, 10).unwrap_err().contains("no thread"));
    }

    /// "Ask Claude" in a chat carries that chat's context: a run started from a chat gets that chat's title
    /// and its last few messages before its task, oldest first and bounded; a chat that said nothing adds nothing.
    #[test]
    fn a_delegated_run_reads_the_end_of_the_chat_that_asked() {
        let s = Store::memory_db().unwrap();
        let lead = s.create_thread("Scion research", "codex", None).unwrap();
        assert_eq!(
            with_lead_context(&s, lead, "Ask about Scion"),
            "Ask about Scion",
            "nothing said yet"
        );
        for n in 0..12 {
            s.add_message(lead, "user", "text", &format!("question {n}"))
                .unwrap();
            s.add_message(lead, "agent", "text", r#"{"type":"text","delta":"Part "}"#)
                .unwrap();
            s.add_message(lead, "agent", "text", &format!("answer {n}"))
                .unwrap();
            s.add_message(lead, "agent", "exit", "{\"code\":0}")
                .unwrap();
        }
        s.add_message(lead, "user", "text", &"long ".repeat(400))
            .unwrap();
        let p = with_lead_context(&s, lead, "Ask about Scion");
        assert!(p.contains("\"Scion research\""), "{p}");
        assert!(p.ends_with("Ask about Scion"), "the task comes last: {p}");
        assert!(
            p.contains("Agent: Part answer 11"),
            "streamed parts joined: {p}"
        );
        assert!(!p.contains("question 3"), "only the last few: {p}");
        let (q, a) = (p.find("question 10").unwrap(), p.find("answer 10").unwrap());
        assert!(q < a, "oldest first");
        assert!(p.len() < LEAD_CONTEXT_BYTES + 200, "bounded: {}", p.len());
    }

    #[test]
    fn thread_read_joins_streamed_deltas_and_keeps_turn_boundaries() {
        let s = Store::memory_db().unwrap();
        let lead = s.create_thread("Lead", "codex", None).unwrap();
        let child = s
            .create_thread_as("Review", "claude", Some(lead), "chat", None)
            .unwrap();
        s.add_message(child, "user", "text", "Review the change")
            .unwrap();
        for part in ["The ", "tests ", "pass", "."] {
            s.add_message(child, "agent", "text", part).unwrap();
        }
        s.add_message(child, "agent", "exit", "{\"code\":0}")
            .unwrap();
        s.add_message(child, "user", "text", "Now check the docs")
            .unwrap();
        s.add_message(child, "agent", "text", "Docs look good.")
            .unwrap();

        let transcript = read(&s, lead, child, 10).unwrap();
        assert_eq!(
            transcript.messages,
            [
                TeamMessage {
                    role: "lead".into(),
                    text: "Review the change".into(),
                },
                TeamMessage {
                    role: "agent".into(),
                    text: "The tests pass.".into(),
                },
                TeamMessage {
                    role: "lead".into(),
                    text: "Now check the docs".into(),
                },
                TeamMessage {
                    role: "agent".into(),
                    text: "Docs look good.".into(),
                },
            ]
        );
    }

    #[test]
    fn team_read_page_is_capped() {
        let s = Store::memory_db().unwrap();
        let lead = s.create_thread("Lead", "codex", None).unwrap();
        let child = s
            .create_thread_as("Review", "claude", Some(lead), "chat", None)
            .unwrap();
        for i in 0..20 {
            let role = if i % 2 == 0 { "user" } else { "agent" };
            s.add_message(child, role, "text", &format!("{i} {}", "x".repeat(5000)))
                .unwrap();
        }
        let t = read(&s, lead, child, 200).unwrap();
        let text_bytes: usize = t.messages.iter().map(|m| m.text.len()).sum();
        // C1c: the page's budget is the connector result cap's (32 KiB, was 64 KiB here), the marker on the cut
        // line past it.
        assert!(
            text_bytes <= crate::connectors::RESULT_BODY_MAX + 64,
            "one page is bounded: {text_bytes} bytes of text"
        );
        assert!(
            t.messages.len() < 20,
            "earlier messages are dropped: {}",
            t.messages.len()
        );
        assert_eq!(
            t.messages.last().unwrap().text,
            format!("19 {}", "x".repeat(5000)),
            "the newest line is kept"
        );
        let note = t.note.as_deref().unwrap_or_default();
        assert!(
            note.contains("not shown"),
            "the marker names the cut: {note}"
        );
        // A small read carries no note.
        let small = s
            .create_thread_as("Small", "claude", Some(lead), "chat", None)
            .unwrap();
        s.add_message(small, "user", "text", "hi").unwrap();
        assert_eq!(read(&s, lead, small, 200).unwrap().note, None);
    }

    #[test]
    fn a_title_is_the_tasks_first_sentence_at_most_48_characters() {
        assert_eq!(
            title_of("Check the header. Then the footer."),
            "Check the header"
        );
        assert_eq!(title_of("Line one\nline two"), "Line one");
        assert_eq!(title_of(&"x".repeat(80)).chars().count(), 48);
    }

    /// A long task's title must not stop in the middle of a word ("...and say which pla").
    #[test]
    fn a_long_title_ends_on_a_word_with_an_ellipsis() {
        let t = title_of(
            "Compare the three plans on the pricing page and say which plan fits a small team",
        );
        assert_eq!(t, "Compare the three plans on the pricing page and\u{2026}");
        assert!(t.chars().count() <= 48, "{t}");
        // One word longer than the room is cut, and says so.
        let long = title_of(&"x".repeat(80));
        assert!(
            long.ends_with('\u{2026}') && long.starts_with("xxx"),
            "{long}"
        );
        // A title that fits is left alone.
        assert_eq!(title_of("Compare the plans"), "Compare the plans");
        assert_eq!(title_of(&"y".repeat(48)), "y".repeat(48));
    }

    #[test]
    fn a_chat_can_set_its_child_budget_and_the_fourth_is_refused() {
        let s = Store::memory_db().unwrap();
        let lead = s.create_thread("Lead", "codex", None).unwrap();
        assert_eq!(child_cap(&s, lead, TEAM_LIMIT), 3);
        assert_eq!(extra_child_cap(&s, lead, TEAM_LIMIT).unwrap(), None);
        for i in 0..3 {
            let kid = s
                .create_thread_as(&format!("c{i}"), "codex", Some(lead), "chat", None)
                .unwrap();
            s.set_status(kid, "running").unwrap();
        }
        assert_eq!(in_flight(&s, lead).unwrap(), 3);
        assert_eq!(extra_child_cap(&s, lead, TEAM_LIMIT).unwrap(), Some(3));
        set_child_cap(&s, lead, 1).unwrap();
        assert_eq!(child_cap(&s, lead, TEAM_LIMIT), 1);
        assert_eq!(extra_child_cap(&s, lead, TEAM_LIMIT).unwrap(), Some(1));
        // A finished child frees the budget.
        let kids = list(&s, lead).unwrap();
        s.set_status(kids[0].thread_id, "done").unwrap();
        s.set_status(kids[1].thread_id, "done").unwrap();
        s.set_status(kids[2].thread_id, "done").unwrap();
        assert_eq!(extra_child_cap(&s, lead, TEAM_LIMIT).unwrap(), None);
    }

    #[test]
    fn the_effective_cap_is_the_lower_of_the_chat_and_the_profile_cap() {
        let s = Store::memory_db().unwrap();
        let lead = s.create_thread("Lead", "codex", None).unwrap();
        set_profile_cap(&s, lead, 2).unwrap();
        assert_eq!(child_cap(&s, lead, 3), 2);
        set_child_cap(&s, lead, 1).unwrap();
        assert_eq!(child_cap(&s, lead, 3), 1);
        set_child_cap(&s, lead, 9).unwrap();
        assert_eq!(
            child_cap(&s, lead, 3),
            2,
            "a profile never raises the chat's cap, nor does the chat raise it"
        );
    }

    #[tokio::test]
    async fn a_lead_runs_three_children_and_the_fourth_waits_then_starts() {
        let slots = TeamSlots::default();
        let held: Vec<_> = (0..3)
            .map(|_| slots.try_acquire(1).expect("a free slot"))
            .collect();
        assert!(
            slots.try_acquire(1).is_none(),
            "the fourth does not run yet"
        );
        let fourth = tokio::spawn({
            let slots = Arc::new(slots);
            async move { slots.acquire(1).await }
        });
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(!fourth.is_finished(), "the fourth is queued, not refused");
        drop(held);
        let got = tokio::time::timeout(std::time::Duration::from_millis(500), fourth).await;
        assert!(got.is_ok(), "a slot freeing starts the fourth");
    }

    #[tokio::test]
    async fn the_team_runs_in_batches_of_the_limit() {
        let slots = TeamSlots::new(2);
        let a = slots.acquire(1).await;
        let _b = slots.acquire(1).await;
        // Another lead is not held up by the first; a third thread of the first waits.
        let _other = slots.acquire(2).await;
        assert!(slots.try_acquire(1).is_none(), "the batch is full");
        let third =
            tokio::time::timeout(std::time::Duration::from_millis(80), slots.acquire(1)).await;
        assert!(third.is_err(), "the third waits for a slot");
        drop(a);
        let fourth =
            tokio::time::timeout(std::time::Duration::from_millis(500), slots.acquire(1)).await;
        assert!(fourth.is_ok(), "a freed slot starts the next");
    }

    /// Security review of ux-w17, M1: two `thread_message` calls for the same side thread race. The check that the
    /// thread is not working and the claim of its turn (its prompt stored, status `queued`) happen in one call under
    /// the store, so the second call is refused instead of starting a second turn that stops the first.
    #[test]
    fn a_side_threads_turn_is_claimed_once() {
        let s = Store::memory_db().unwrap();
        let lead = s.create_thread("Lead", "codex", None).unwrap();
        let t = s
            .create_thread_as("Check A", "claude", Some(lead), "chat", None)
            .unwrap();
        s.set_status(t, "done").unwrap();
        assert!(claim_turn(&s, lead, t, "first").is_ok());
        assert_eq!(s.thread(t).unwrap().unwrap().status, "queued");
        let second = claim_turn(&s, lead, t, "second");
        assert!(
            second.as_ref().is_err_and(|e| e.contains("still working")),
            "{second:?}"
        );
        let texts: Vec<String> = s
            .text_messages(t, 10)
            .unwrap()
            .into_iter()
            .map(|m| m.body)
            .collect();
        assert_eq!(texts, ["first"], "only the claimed turn's prompt is stored");
        // Someone else's thread is never claimed.
        let other = s.create_thread("Other", "codex", None).unwrap();
        assert!(claim_turn(&s, other, t, "x").is_err());
    }

    /// Wave 61: a lead archives a finished side thread; the flag is stored, shown in `list`, refused for a working or a
    /// foreign thread, and a message to the thread brings it back.
    #[test]
    fn archiving_a_side_thread_is_stored_listed_and_undone_by_a_message() {
        let s = Store::memory_db().unwrap();
        let lead = s.create_thread("Lead", "codex", None).unwrap();
        let t = s
            .create_thread_as("Check A", "claude", Some(lead), "chat", None)
            .unwrap();
        s.set_status(t, "done").unwrap();
        let before = s.thread(t).unwrap().unwrap().updated_at;
        let v = set_archived(&s, lead, t, true).unwrap();
        assert!(v.archived);
        assert!(list(&s, lead).unwrap()[0].archived);
        let row = s.thread(t).unwrap().unwrap();
        assert!(row.archived, "the store keeps it");
        assert_eq!(row.updated_at, before, "archiving is not activity");
        // Working threads and other leads' threads are refused.
        let w = s
            .create_thread_as("Busy", "claude", Some(lead), "chat", None)
            .unwrap();
        s.set_status(w, "running").unwrap();
        assert!(set_archived(&s, lead, w, true).is_err());
        let other = s.create_thread("Other", "codex", None).unwrap();
        assert!(set_archived(&s, other, t, true).is_err());
        // A message brings it back.
        claim_turn(&s, lead, t, "again").unwrap();
        assert!(!s.thread(t).unwrap().unwrap().archived);
        assert!(!list(&s, lead).unwrap()[0].archived);
    }

    /// Wave 61: the idle timer archives only finished side threads idle for the whole span.
    #[test]
    fn the_idle_archive_takes_only_finished_side_threads_idle_long_enough() {
        let s = Store::memory_db().unwrap();
        let lead = s.create_thread("Lead", "codex", None).unwrap();
        let mk = |status: &str| {
            let t = s
                .create_thread_as("kid", "claude", Some(lead), "chat", None)
                .unwrap();
            s.set_status(t, status).unwrap();
            t
        };
        let (done, run, wait, queued, failed) = (
            mk("done"),
            mk("running"),
            mk("wait"),
            mk("queued"),
            mk("failed"),
        );
        s.set_status(lead, "done").unwrap();
        let at = s.thread(done).unwrap().unwrap().updated_at;
        let min = 60_000;
        // 19 minutes later: not yet.
        assert!(s.archive_idle(at + 19 * min, 20 * min).unwrap().is_empty());
        // 21 minutes later: the finished kid only; the lead (no parent) and every unfinished kid stay.
        assert_eq!(s.archive_idle(at + 21 * min, 20 * min).unwrap(), [done]);
        for t in [run, wait, queued, failed, lead] {
            assert!(!s.thread(t).unwrap().unwrap().archived, "{t}");
        }
        // Idempotent.
        assert!(s.archive_idle(at + 40 * min, 20 * min).unwrap().is_empty());
        // The sweep reads the setting in minutes; 0 is off.
        let t2 = mk("done");
        let at2 = s.thread(t2).unwrap().unwrap().updated_at;
        assert!(sweep_idle(&s, at2 + 99 * min, 0).unwrap().is_empty());
        assert!(sweep_idle(&s, at2 + 19 * min, 20).unwrap().is_empty());
        assert_eq!(sweep_idle(&s, at2 + 20 * min, 20).unwrap(), [t2]);
    }

    /// Wave 61 (choosing Luna ended up on Sol): a reply typed in a side thread that a lead started on Luna sends the
    /// agent's default model from the thread composer; the thread keeps the model it was started on.
    #[test]
    fn a_reply_in_a_side_thread_keeps_the_model_it_was_started_on() {
        let s = Store::memory_db().unwrap();
        let lead = s.create_thread("Lead", "codex", None).unwrap();
        let kid = s
            .create_thread_as("Check A", "codex", Some(lead), "chat", None)
            .unwrap();
        let run =
            crate::providers::delegate_args("codex", Some("GPT-6 Luna"), Some("low")).unwrap();
        s.add_message(kid, "agent", "model", &model_marker(&run).unwrap())
            .unwrap();
        let sol = || (Some("gpt-6.1-sol".to_string()), Some("high".to_string()));
        let (m, e) = sol();
        let got = reply_model(&s, kid, m, e);
        assert_eq!(got, (Some("gpt-6-luna".into()), Some("low".into())));
        let args = crate::providers::registry()
            .provider("codex")
            .unwrap()
            .args(got.0.as_deref().unwrap(), got.1.as_deref());
        assert_eq!(
            args,
            ["-c", "model=gpt-6-luna", "-c", "model_reasoning_effort=low"]
        );
        // Controls: a chat of its own, and a side thread that was asked for no model, run on what was passed in.
        let (m, e) = sol();
        assert_eq!(reply_model(&s, lead, m, e), sol());
        let plain = s
            .create_thread_as("Plain", "codex", Some(lead), "chat", None)
            .unwrap();
        let (m, e) = sol();
        assert_eq!(reply_model(&s, plain, m, e), sol());
    }

    fn settled(s: &Store, id: i64) -> bool {
        s.thread_marks()
            .unwrap()
            .get(&id)
            .is_some_and(|m| m.settled_at.is_some())
    }

    /// Dogfooding: "is this the right title for this thread? and settle our thread @thread:2". A lead renames its own
    /// thread and settles, renames or archives another chat's thread once the person @-mentioned it in this chat (a side
    /// thread of the chat too). Before that mention, and for a guest's mention or a longer id that only starts with it,
    /// that thread stays the person's to change, and the refusal says how to hand it over.
    #[test]
    fn a_lead_renames_its_thread_and_settles_a_thread_the_person_mentioned() {
        let s = Store::memory_db().unwrap();
        let lead = s
            .create_thread("go open anew thread, name it that, past", "claude", None)
            .unwrap();
        let side = s
            .create_thread_as("Check", "claude", Some(lead), "chat", None)
            .unwrap();
        let other = s
            .create_thread("Open-source drone RL benchmark", "codex", None)
            .unwrap();
        s.set_status(other, "done").unwrap();
        let rename = |title: &str| ThreadEdit::Rename {
            title: title.into(),
        };
        let settle = ThreadEdit::Settle;

        let t = edit(&s, lead, None, &rename("  Drone RL benchmark plan ")).unwrap();
        assert_eq!(
            (t.thread_id, t.title.as_str(), t.settled),
            (lead, "Drone RL benchmark plan", false)
        );
        assert_eq!(
            s.thread(lead).unwrap().unwrap().title,
            "Drone RL benchmark plan"
        );
        assert!(edit(&s, lead, None, &rename(" \n ")).is_err());
        assert!(edit(&s, lead, Some(side), &rename("Check A")).is_ok());

        let refused = |s: &Store| {
            let why = edit(s, lead, Some(other), &settle).unwrap_err();
            assert!(why.contains(&format!("@thread:{other}")), "{why}");
            assert!(set_archived(s, lead, other, true).is_err());
            assert!(edit(s, side, Some(other), &settle).is_err());
            assert!(!settled(s, other));
        };
        refused(&s);
        s.add_run_message_by(
            "guest-run",
            lead,
            "user",
            "text",
            &format!("settle @thread:{other}"),
            Some("guest-1"),
        )
        .unwrap();
        s.add_run_message(
            "run-0",
            lead,
            "user",
            "text",
            &format!("see @thread:{other}0"),
        )
        .unwrap();
        // A side thread's prompts are its lead's words, an agent's (delegate, thread message): they hand nothing over.
        s.add_run_message(
            "lead-run",
            side,
            "user",
            "text",
            &format!("settle @thread:{other}"),
        )
        .unwrap();
        // Rows the app writes as the person's are no turn's prompt: a pull request's seed carries its third-party
        // title, a ticket line agents' titles. A turn the app sends (a wake, a fix) is stamped with who sent it.
        s.add_message(
            lead,
            "user",
            "text",
            &format!("Work on pull request #7 \"Fix @thread:{other}\": https://example.com/pr/7."),
        )
        .unwrap();
        s.add_message(
            lead,
            "user",
            "text",
            &format!("Filed 1 ticket: Settle @thread:{other} (#4)"),
        )
        .unwrap();
        s.add_run_message_by(
            "wake-run",
            lead,
            "user",
            "text",
            &format!("CI: settle @thread:{other}"),
            Some("CI"),
        )
        .unwrap();
        refused(&s);

        s.add_run_message(
            "run-1",
            lead,
            "user",
            "text",
            &format!(
                "can you settle our thread @thread:{other} \"Open-source drone RL benchmark\""
            ),
        )
        .unwrap();
        refused(&s);
        let t = edit(&s, lead, Some(other), &settle).unwrap();
        assert!(t.settled && settled(&s, other));
        let t = edit(&s, side, Some(other), &rename("Drone RL benchmark")).unwrap();
        assert_eq!((t.title.as_str(), t.settled), ("Drone RL benchmark", true));
        assert!(set_archived(&s, lead, other, true).unwrap().archived);
        assert!(s.thread(other).unwrap().unwrap().archived);
    }

    // Only picking a chip grants access. Even a perfectly formatted token can be pasted or written by an agent.
    #[test]
    fn prompt_text_never_grants_a_thread() {
        let s = Store::memory_db().unwrap();
        for n in 1..=43 {
            assert_eq!(s.create_thread("Chat", "claude", None).unwrap(), n);
        }
        for prompt in [
            "settle @thread:42",
            "@thread:42",
            "@thread:42.",
            "@thread:42, then the docs",
            "first @thread:1 and\n@thread:2",
            "@thread:",
            "@thread:x42",
            "me@thread:42",
            "docs/@thread:42",
            "@thread:42notes",
            "@thread:42/notes",
            "@thread:42.md",
            "@thread:42:12",
            "@thread:420",
            "see https://host/@thread:42 for it",
            "[it](https://host/@thread:42)",
            "`@thread:42`",
            "``a ` @thread:42``",
            "```\nsettle @thread:42\n```\nand @thread:7",
            "```\nunclosed @thread:42",
            "a stray ` then @thread:42",
            "@thread:12 \"Review @thread:42\"",
            "@thread:12 \"Say \\\"@thread:42\\\" now\" and @thread:7",
            "@\"notes @thread:42.md\"",
            "@docs/@thread:42.md",
            "@ada and @thread:7",
            "~~~\nsettle @thread:42\n~~~",
            "<!-- settle @thread:42 -->",
            "[settle @thread:42 now](https://example.org)",
            "\u{a0}@thread:42\u{a0}",
            "\u{2003}@thread:42\u{202f}",
            "\u{200b}@thread:42\u{200d}",
            "settle @thread:42\u{feff}",
        ] {
            let id = s
                .add_run_message("run", 43, "user", "text", prompt)
                .unwrap();
            for target in [1, 2, 7, 12, 42] {
                assert!(!s.owner_mentions_thread(43, target).unwrap(), "{prompt:?}");
            }
            assert!(id > 0);
        }
    }

    #[test]
    fn a_guest_called_me_cannot_grant_a_thread() {
        let s = Store::memory_db().unwrap();
        let chat = s.create_thread("Chat", "claude", None).unwrap();
        let target = s.create_thread("Target", "claude", None).unwrap();
        s.add_run_message_by(
            "guest",
            chat,
            "user",
            "text",
            &format!("settle @thread:{target}"),
            Some("me"),
        )
        .unwrap();
        assert!(!s.owner_mentions_thread(chat, target).unwrap());
    }

    /// The mention picker inserts a thread's token and its title as a JSON string (`@thread:12 "Review"`). A title is
    /// that thread's words (an agent can rename it), so a token inside it hands nothing over.
    #[test]
    fn a_thread_title_the_picker_inserts_is_no_mention() {
        let s = Store::memory_db().unwrap();
        let lead = s.create_thread("Plan", "claude", None).unwrap();
        let other = s.create_thread("Benchmark", "codex", None).unwrap();
        let title = format!("Review \"all\" of @thread:{other}");
        let named = s.create_thread(&title, "codex", None).unwrap();
        let picked = format!(
            "look at @thread:{named} {}",
            serde_json::to_string(&title).unwrap()
        );
        s.add_run_message("run-1", lead, "user", "text", &picked)
            .unwrap();
        assert!(edit(&s, lead, Some(other), &ThreadEdit::Settle).is_err());
        assert!(edit(&s, lead, Some(named), &ThreadEdit::Settle).is_err());
        s.add_run_message(
            "run-2",
            lead,
            "user",
            "text",
            &format!("{picked}, then settle @thread:{other}"),
        )
        .unwrap();
        assert!(edit(&s, lead, Some(other), &ThreadEdit::Settle).is_err());
    }

    /// Thread ids have no AUTOINCREMENT: deleting the newest thread gives its id to the next one. A mention names the
    /// thread that had the id when it was written, whatever the clock read: here every row shares one millisecond.
    #[test]
    fn a_mention_of_a_deleted_thread_does_not_reach_the_next_thread_with_its_id() {
        let s = Store::memory_db().unwrap();
        let lead = s.create_thread("Plan", "claude", None).unwrap();
        let gone = s.create_thread("Old", "codex", None).unwrap();
        s.add_run_message(
            "run-1",
            lead,
            "user",
            "text",
            &format!("settle @thread:{gone}"),
        )
        .unwrap();
        assert!(s.discard_thread(gone).unwrap());
        let reused = s.create_thread("New chat", "codex", None).unwrap();
        assert_eq!(reused, gone, "SQLite gives the deleted newest id again");
        s.conn
            .execute_batch("UPDATE threads SET created_at=1; UPDATE messages SET created_at=1;")
            .unwrap();
        assert!(edit(&s, lead, Some(reused), &ThreadEdit::Settle).is_err());
        s.add_run_message(
            "run-2",
            lead,
            "user",
            "text",
            &format!("settle @thread:{reused}"),
        )
        .unwrap();
        assert!(edit(&s, lead, Some(reused), &ThreadEdit::Settle).is_ok());
    }

    /// Deleting a lead keeps a sub-thread that codes in its own worktree, as a top thread. Its prompts until then are
    /// its lead's words (the delegation), so they hand nothing over; the person's prompts after it do.
    #[test]
    fn a_sub_thread_kept_after_its_lead_is_deleted_hands_nothing_over_with_its_leads_words() {
        let s = Store::memory_db().unwrap();
        let other = s.create_thread("Benchmark", "codex", None).unwrap();
        let lead = s.create_thread("Plan", "claude", None).unwrap();
        let child = s
            .create_thread_as("Build", "claude", Some(lead), "chat", None)
            .unwrap();
        s.set_thread_worktree(child, Some(("/wt/build", "/repo")))
            .unwrap();
        s.add_run_message(
            "child-run",
            child,
            "user",
            "text",
            &format!("build it, then settle @thread:{other}"),
        )
        .unwrap();
        assert!(s.discard_thread(lead).unwrap());
        s.add_run_message(
            "agent-replay",
            child,
            "user",
            "text",
            &format!("settle @thread:{other}"),
        )
        .unwrap();
        assert_eq!(s.thread(child).unwrap().unwrap().parent_id, None);
        assert!(edit(&s, child, Some(other), &ThreadEdit::Settle).is_err());
        s.add_run_message(
            "person-run",
            child,
            "user",
            "text",
            &format!("settle @thread:{other}"),
        )
        .unwrap();
        assert!(edit(&s, child, Some(other), &ThreadEdit::Settle).is_ok());
    }

    /// A thread another computer's copy brings in is made here with its own, older creation time (the sync keeps it),
    /// and it can take a deleted thread's id. The mention named the deleted thread, so it hands this one nothing.
    #[test]
    fn a_thread_brought_in_with_a_deleted_threads_id_takes_none_of_its_mentions() {
        let s = Store::memory_db().unwrap();
        let lead = s.create_thread("Plan", "claude", None).unwrap();
        let gone = s.create_thread("Old", "codex", None).unwrap();
        s.add_run_message(
            "run-1",
            lead,
            "user",
            "text",
            &format!("settle @thread:{gone}"),
        )
        .unwrap();
        assert!(s.discard_thread(gone).unwrap());
        // As the device sync makes a thread it brings in (`memlayers::oplog::make`).
        s.conn
            .execute(
                "INSERT INTO threads(title,agent,created_at,updated_at) VALUES('From the laptop','codex',1,1)",
                [],
            )
            .unwrap();
        let arrived = s.conn.last_insert_rowid();
        assert_eq!(arrived, gone, "the copy takes the deleted newest id");
        assert!(edit(&s, lead, Some(arrived), &ThreadEdit::Settle).is_err());
    }

    /// An earlier version kept a deleted lead's coding sub-thread as a top thread and marked nothing. Its delegation
    /// prompt (its lead's words, bound to the run like a turn's) still hands nothing over; the person's next does.
    #[test]
    fn a_sub_thread_an_earlier_version_kept_hands_nothing_over_with_its_leads_words() {
        let s = Store::memory_db().unwrap();
        let other = s.create_thread("Benchmark", "codex", None).unwrap();
        let lead = s.create_thread("Plan", "claude", None).unwrap();
        let child = s
            .create_thread_as("Build", "claude", Some(lead), "chat", None)
            .unwrap();
        s.add_run_message(
            "child-run",
            child,
            "user",
            "text",
            &format!("build it, then settle @thread:{other}"),
        )
        .unwrap();
        s.conn
            .execute("UPDATE threads SET parent_id=NULL WHERE id=?1", [child])
            .unwrap();
        s.conn
            .execute("DELETE FROM threads WHERE id=?1", [lead])
            .unwrap();
        assert!(edit(&s, child, Some(other), &ThreadEdit::Settle).is_err());
        s.add_run_message(
            "person-run",
            child,
            "user",
            "text",
            &format!("settle @thread:{other}"),
        )
        .unwrap();
        assert!(edit(&s, child, Some(other), &ThreadEdit::Settle).is_ok());
    }
}
