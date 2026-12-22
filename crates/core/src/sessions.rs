//! A thread's coding sessions as rows, and a prompt to one by id (J1,
//! docs/plans/PLAN-sessions-and-journeys.md). A session is a side thread of the
//! lead's — a delegated task, a `thread_message` turn, a linked-computer task
//! (`remote_tasks`) — so `rows` reads the threads with it as parent, and `prompt`
//! reuses the durable `turn_queue` and the person's role in the thread's project.
use crate::chatapi::ApiError;
use crate::event::{AgentEvent, ExitTermination};
use crate::members::Role;
use crate::store::{Store, Thread};
use crate::threadstatus::ThreadStatus;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Who the fix turns are from, on the stored prompt and the queue.
pub const PR_WATCH_WHO: &str = "PR watch";
/// The things a watch did that its row keeps, newest last.
const LOG_MAX: usize = 10;

/// A watch's row (`kv` `thread.pr_watch.<id>`; empty when unwatched). Rows from before `head` and the rest read with
/// those empty.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrWatch {
    pub verdict: Option<String>,
    /// Follow-ups sent in this watch.
    pub fixes: u32,
    pub stopped: bool,
    pub failing_heads: u32,
    pub last_failure: String,
    pub last_sent_at: i64,
    pub last_sent_head: String,
    pub deferred: bool,
    /// The head commit `tries` counts for.
    #[serde(default)]
    pub head: String,
    #[serde(default)]
    pub tries: u32,
    pub previous: std::collections::BTreeMap<String, u32>,
    /// The ids of the review comments and reviews already sent.
    #[serde(default)]
    pub sent: Vec<String>,
    /// The head `perms` were asked for: who can push is asked again after a push.
    pub perms_head: String,
    /// Who can push to the repository, as GitHub's permission check answered for `perms_head`.
    pub perms: Vec<(String, bool)>,
    #[serde(default)]
    pub log: Vec<PrWatchEntry>,
}

/// One thing a watch did, for the panel's "Watching PR...".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrWatchEntry {
    pub at: i64,
    pub text: String,
}

impl PrWatch {
    pub fn did(&mut self, at: i64, text: String) {
        if self.log.last().is_some_and(|d| d.text == text) {
            return;
        }
        self.log.push(PrWatchEntry { at, text });
        let over = self.log.len().saturating_sub(LOG_MAX);
        self.log.drain(..over);
    }

    /// Whether `login` can push, as GitHub answered for `head`; `None` when it was not asked for this head.
    pub fn can_push(&self, head: &str, login: &str) -> Option<bool> {
        if self.perms_head != head {
            return None;
        }
        self.perms
            .iter()
            .find(|(l, _)| l == login)
            .map(|(_, can)| *can)
    }

    /// GitHub's `answers` for `head`: a new head forgets what was answered for the last.
    pub fn knew(&mut self, head: &str, answers: &[(String, bool)]) {
        if self.perms_head != head {
            self.perms_head = head.to_string();
            self.perms.clear();
        }
        for (login, can) in answers {
            if self.can_push(head, login).is_none() {
                self.perms.push((login.clone(), *can));
            }
        }
    }
}

impl Store {
    pub fn pr_watch(&self, tid: i64) -> Result<Option<PrWatch>, ApiError> {
        Ok(self
            .kv(&format!("thread.pr_watch.{tid}"))?
            .and_then(|row| crate::json_from_str(&row).ok()))
    }

    pub fn pr_fix_wanted(&self, tid: i64) -> bool {
        self.pr_watch(tid)
            .is_ok_and(|watch| watch.is_some_and(|w| !w.stopped))
            && self
                .session_pr_state(tid)
                .is_ok_and(|state| !matches!(state.as_deref(), Some("merged" | "closed")))
    }
}

/// `runs_on` for a session that runs here; a session on a linked computer names it instead.
pub const RUNS_LOCAL: &str = "this computer";

/// One coding session of a thread, as its sessions list shows it (J1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SessionRow {
    pub id: i64,
    pub title: String,
    pub agent: String,
    /// The model the session's last turn ran on ("" when none was recorded).
    pub model: String,
    /// `queued`, `running`, `waiting`, `done`, `failed` or `stopped`.
    pub status: String,
    /// What the session's own worktree changed against its merge base (0 without one).
    pub files: u64,
    pub plus: u64,
    pub minus: u64,
    /// The pull request the session's run opened (kept on a done session).
    pub pr: Option<String>,
    /// The pull request's last read state: `open`, `draft`, `merged` or `closed`; `None` before the first read.
    pub pr_state: Option<String>,
    /// The newest thing the session did, folded to one line of at most [`LATEST_MAX`] characters.
    pub latest: String,
    /// [`RUNS_LOCAL`], or the linked computer's name for a remote session.
    pub runs_on: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine_name: Option<String>,
    /// It works in its lead's folder on this computer ([`in_lead_folder`]): only then do its file links open the
    /// lead's Files.
    pub parent_folder: bool,
}

/// What `prompt` did with a session prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PromptResult {
    /// The session is working: the prompt waits in its durable queue for the turn to end.
    pub queued: bool,
}

/// One line of a session's latest activity, at most this many characters.
const LATEST_MAX: usize = 120;

/// The sessions of `lead`: its side threads that are sessions (kind `chat`), oldest first.
/// `data` is the app's data folder, needed only to read a session's worktree diff.
pub fn rows(s: &Store, data: Option<&Path>, lead: i64) -> Result<Vec<SessionRow>, ApiError> {
    let mut kids: Vec<Thread> = s
        .child_threads(lead)?
        .into_iter()
        .filter(|t| t.kind == "chat")
        .collect();
    crate::sort::by_key(&mut kids, |t| t.id);
    Ok(kids.iter().map(|t| row_of(s, data, t)).collect())
}

/// Session `id` as its row, whoever its lead is; `None` when there is no such thread.
pub fn row(s: &Store, data: Option<&Path>, id: i64) -> Option<SessionRow> {
    let t = s.thread(id).ok().flatten()?;
    Some(row_of(s, data, &t))
}

fn row_of(s: &Store, data: Option<&Path>, t: &Thread) -> SessionRow {
    let (files, plus, minus) = diffstat(s, data, t.id);
    let machine_name = runs_on(s, t.id);
    SessionRow {
        id: t.id,
        title: t.title.clone(),
        agent: t.agent.clone(),
        model: crate::team::model_of(s, t.id).unwrap_or_default(),
        status: status_of(s, t),
        files,
        plus,
        minus,
        pr: s.session_pr(t.id).ok().flatten(),
        pr_state: s.session_pr_state(t.id).ok().flatten(),
        latest: latest_of(s, t.id),
        runs_on: machine_name
            .clone()
            .unwrap_or_else(|| RUNS_LOCAL.to_string()),
        machine_name,
        parent_folder: in_lead_folder(s, t),
    }
}

/// A reader can inherit a worktree while keeping the project for workspace policy.
pub fn set_inherited_folder(s: &Store, id: i64, folder: &Path) -> rusqlite::Result<()> {
    s.conn.execute(
        "INSERT OR REPLACE INTO session_folders(thread_id,folder) VALUES(?1,?2)",
        rusqlite::params![id, folder.to_string_lossy()],
    )?;
    Ok(())
}

pub fn working_folder(s: &Store, t: &Thread) -> rusqlite::Result<Option<String>> {
    if let Some(w) = &t.worktree {
        return Ok(Some(w.path.clone()));
    }
    let inherited = if t.parent_id.is_some() {
        s.conn
            .query_row(
                "SELECT folder FROM session_folders WHERE thread_id=?1",
                [t.id],
                |r| r.get(0),
            )
            .optional()?
    } else {
        None
    };
    Ok(inherited
        .or_else(|| t.project.clone())
        .filter(|p| !p.trim().is_empty()))
}

fn in_lead_folder(s: &Store, t: &Thread) -> bool {
    if !matches!(destination(s, t.id), Ok(None))
        || !matches!(s.remote_task(&format!("remote-{}", t.id)), Ok(None))
        || !matches!(s.thread_worktree(t.id), Ok(None))
    {
        return false;
    }
    let Some(lead) = t.parent_id.and_then(|p| s.thread(p).ok().flatten()) else {
        return false;
    };
    let real = |thread| {
        working_folder(s, thread)
            .ok()
            .flatten()
            .and_then(|p| std::fs::canonicalize(p).ok())
    };
    real(t)
        .zip(real(&lead))
        .is_some_and(|(child, parent)| child == parent)
}

/// A side thread's run in one word for the row that points at it (`queued`, `running`, `waiting`, `done`, `failed`,
/// `stopped`), or `None` for a thread that has not run: idle with no turn ended.
pub fn state(s: &Store, thread: i64) -> Option<String> {
    let t = s.thread(thread).ok().flatten()?;
    let idle = matches!(
        ThreadStatus::parse(&t.status),
        None | Some(ThreadStatus::Idle)
    );
    let ended = || {
        s.conn
            .query_row(
                "SELECT 1 FROM messages WHERE thread_id=?1 AND kind='exit' LIMIT 1",
                [thread],
                |_| Ok(()),
            )
            .optional()
            .ok()
            .flatten()
            .is_some()
    };
    (!idle || ended()).then(|| status_of(s, &t))
}

/// The session's word for its run: the stored status while it works, else the last turn's persisted exit —
/// `stopped` for a stop, `failed` for a nonzero or unexpected end, `done` for a clean one. With no exit yet
/// the stored status is the word (`failed` or `done`); a newer turn's exit replaces the last one's word.
fn status_of(s: &Store, t: &Thread) -> String {
    let stored = ThreadStatus::parse(&t.status);
    if let Some(working) = stored.filter(|st| {
        matches!(
            st,
            ThreadStatus::Queued | ThreadStatus::Running | ThreadStatus::Waiting
        )
    }) {
        return working.as_str().to_string();
    }
    let exit = s
        .conn
        .query_row(
            "SELECT body FROM messages WHERE thread_id=?1 AND kind='exit' ORDER BY id DESC LIMIT 1",
            [t.id],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .ok()
        .flatten()
        .and_then(|body| crate::json_from_str::<AgentEvent>(&body).ok());
    match exit {
        Some(AgentEvent::Exit {
            termination, code, ..
        }) => match termination {
            Some(ExitTermination::Stopped) => "stopped",
            Some(ExitTermination::Unexpected) => "failed",
            None if code.is_some_and(|c| c != 0) => "failed",
            _ => "done",
        },
        _ if stored == Some(ThreadStatus::Failed) => "failed",
        _ if stored == Some(ThreadStatus::Stopped) => "stopped",
        _ => "done",
    }
    .to_string()
}

/// The session's worktree diff against its merge base: files, added and removed lines (`0` without a worktree).
fn diffstat(s: &Store, data: Option<&Path>, thread: i64) -> (u64, u64, u64) {
    let Some(data) = data else { return (0, 0, 0) };
    let Some((_, repo)) = s.thread_worktree(thread).ok().flatten() else {
        return (0, 0, 0);
    };
    let wt = crate::worktree::open(data, Path::new(&repo), &thread.to_string());
    let d = wt.ok().and_then(|wt| crate::worktree::diff(&wt, 0).ok());
    let Some(d) = d else { return (0, 0, 0) };
    (
        d.files.len() as u64,
        d.files.iter().filter_map(|f| f.added).sum(),
        d.files.iter().filter_map(|f| f.removed).sum(),
    )
}

/// What a turn at work is on now, from the newest thing it did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Doing {
    /// A step's kind, or `thinking` or `text`.
    pub kind: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// The start of a step's target, at most [`DOING_MAX`] characters.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub target: String,
}

const DOING_MAX: usize = 200;

/// `None` when nothing came since the last prompt. One row is read.
pub fn doing(s: &Store, thread: i64) -> crate::store::Result<Option<Doing>> {
    let sql = format!(
        "SELECT role, kind, CASE WHEN json_valid(body) THEN json_extract(body,'$.kind') END,
           CASE WHEN json_valid(body) THEN json_extract(body,'$.label') END,
           CASE WHEN json_valid(body) THEN substr(json_extract(body,'$.target'),1,{DOING_MAX}) END
         FROM messages WHERE thread_id=?1 AND kind IN ('text','step','thinking') ORDER BY id DESC LIMIT 1"
    );
    let mut newest = s.conn.prepare_cached(&sql)?;
    let text = |r: &rusqlite::Row, i| -> rusqlite::Result<String> {
        Ok(r.get::<_, Option<String>>(i)?.unwrap_or_default())
    };
    let found = newest.query_row([thread], |r| {
        if r.get::<_, String>(0)? == "user" {
            return Ok(None);
        }
        Ok(Some(match r.get::<_, String>(1)?.as_str() {
            "step" => Doing {
                kind: text(r, 2)?,
                label: text(r, 3)?,
                target: text(r, 4)?,
            },
            said => Doing {
                kind: said.into(),
                label: String::new(),
                target: String::new(),
            },
        }))
    });
    Ok(found.optional()?.flatten())
}

/// The files a thread's edits named, and the lines they added and removed as its agent said.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edits {
    pub files: u32,
    pub added: u32,
    pub removed: u32,
}

/// The edits of a thread that worked, less those in its agent's own scratch folder: [`EDITS_V60`] holds all of it, so
/// neither a message nor the folder is read. `None` without one.
pub fn edits(s: &Store, thread: i64) -> crate::store::Result<Option<Edits>> {
    let mut sums = s.conn.prepare_cached(&edits_sql())?;
    let edits = sums.query_row([thread], |r| {
        Ok(Edits {
            files: r.get(0)?,
            added: r.get::<_, Option<u32>>(1)?.unwrap_or(0),
            removed: r.get::<_, Option<u32>>(2)?.unwrap_or(0),
        })
    })?;
    Ok((edits.files > 0).then_some(edits))
}

fn edits_sql() -> String {
    format!(
        "SELECT COUNT(DISTINCT json_extract(body,'$.target')), SUM(json_extract(body,'$.added')),
           SUM(json_extract(body,'$.removed'))
         FROM messages INDEXED BY messages_thread_edits WHERE thread_id=?1 AND {EDIT}"
    )
}

macro_rules! edit {
    () => {
        "kind='step' AND json_valid(body) AND json_extract(body,'$.kind')='edit' \
         AND json_extract(body,'$.status')='done' AND json_extract(body,'$.place') IS NULL"
    };
}
const EDIT: &str = edit!();

/// Schema 60: every edit by its thread, with all [`edits`] reads.
pub(crate) const EDITS_V60: &str = concat!(
    "CREATE INDEX IF NOT EXISTS messages_thread_edits ON messages(thread_id, json_extract(body,'$.target'), \
     json_extract(body,'$.added'), json_extract(body,'$.removed')) WHERE ",
    edit!()
);

/// The newest agent activity line (`text`, `step`, `error` or `done`): plumbing kinds and markers are not activity.
fn latest_of(s: &Store, thread: i64) -> String {
    let found = s
        .conn
        .query_row(
            "SELECT kind, body FROM messages WHERE thread_id=?1 AND role='agent'
             AND kind IN ('text','step','error','done') ORDER BY id DESC LIMIT 1",
            [thread],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()
        .ok()
        .flatten();
    let Some((kind, body)) = found else {
        return String::new();
    };
    let raw = match crate::json_from_str::<AgentEvent>(&body) {
        Ok(ev) => ev.summary(),
        Err(_) if kind == "text" => body,
        Err(_) => String::new(),
    };
    fold(&raw)
}

/// One line: whitespace folded, capped at [`LATEST_MAX`] characters.
fn fold(line: &str) -> String {
    let one: String = line.split_whitespace().collect::<Vec<_>>().join(" ");
    one.chars().take(LATEST_MAX).collect()
}

pub(crate) fn runs_on_key(thread: i64) -> String {
    format!("runs_on_machine:{thread}")
}

/// The linked computer side thread `thread` runs on, by name: the one it was sent to ([`set_runs_on`]), else the
/// computer of the teammate it is for; `None` for a thread of this computer.
pub fn runs_on(s: &Store, thread: i64) -> Option<String> {
    destination(s, thread)
        .ok()
        .flatten()
        .filter(|n| !n.trim().is_empty())
}

fn destination(s: &Store, thread: i64) -> crate::store::Result<Option<String>> {
    let sent = s.kv(&runs_on_key(thread))?;
    if sent.as_ref().is_some_and(|name| !name.is_empty()) {
        return Ok(sent);
    }
    // Even an unnamed destination marks remote work after its receipt expires.
    Ok(s.thread_teammate(thread)
        .and_then(|t| t.device)
        .map(|d| d.name)
        .or(sent))
}

/// Older children may only have a receipt. A failed lookup must never permit a local start.
pub fn check_local_resume(s: &Store, row: &Thread) -> Result<(), ApiError> {
    if row.parent_id.is_none() || row.kind != "chat" {
        return Ok(());
    }
    let thread = row.id;
    // Read the receipt first: pruning may replace it with a durable marker between reads.
    let has_receipt = s.remote_task(&format!("remote-{thread}"))?.is_some();
    let name = destination(s, thread)?;
    if name.is_none() && !has_receipt {
        return Ok(());
    }
    let name = name
        .as_deref()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or("another computer");
    Err(ApiError::conflict(format!(
        "Thread {thread} ran on {name}. Delegate the next step to that computer."
    )))
}

/// Record the linked computer a side thread was sent to run on, when it is opened there.
pub fn set_runs_on(s: &Store, thread: i64, name: &str) -> crate::store::Result<()> {
    s.set_kv(&runs_on_key(thread), name)
}

/// A prompt to a session by id (`Api::session_prompt`). The session is one of the lead's side threads; anything else
/// is `not_found`. A viewer in the thread's project cannot prompt. A working session's prompt goes on its durable
/// queue (`queued`), recorded with who asked; an idle session's is its next turn (`!queued`) — the shell that
/// resumes it stores the message with the author stamped. The prompt text itself is stored by the send.
pub fn prompt(s: &Store, session_id: i64, text: &str, who: &str) -> Result<PromptResult, ApiError> {
    let t = s
        .thread(session_id)?
        .filter(|t| t.parent_id.is_some() && t.kind == "chat")
        .ok_or_else(|| ApiError::not_found(format!("There is no session {session_id}.")))?;
    if text.trim().is_empty() {
        return Err(ApiError::invalid("Write something to send."));
    }
    if s.role_in(t.project.as_deref(), who) == Role::Viewer {
        return Err(ApiError::conflict(format!(
            "{who} can read this project, not prompt it."
        )));
    }
    check_local_resume(s, &t)?;
    if ThreadStatus::parse(&t.status).is_some_and(ThreadStatus::is_working) {
        s.queue_add_as(session_id, text, Some(who))?;
        return Ok(PromptResult { queued: true });
    }
    Ok(PromptResult { queued: false })
}

impl Store {
    /// The pull request a session's run opened (J1). "" clears it.
    pub fn set_session_pr(&self, thread_id: i64, url: &str) -> Result<(), ApiError> {
        self.conn.execute(
            "UPDATE threads SET pr=?2 WHERE id=?1",
            params![thread_id, url.trim()],
        )?;
        Ok(())
    }

    /// The pull request a session's run opened, when it left one.
    pub fn session_pr(&self, thread_id: i64) -> Result<Option<String>, ApiError> {
        Ok(self
            .conn
            .query_row("SELECT pr FROM threads WHERE id=?1", [thread_id], |r| {
                r.get::<_, Option<String>>(0)
            })
            .optional()?
            .flatten()
            .filter(|u| !u.is_empty()))
    }

    /// The pull request's last read state (`open`, `draft`, `merged`, `closed`); `None` clears it, and it is `None`
    /// until the first `gh pr view` lands — surfaces draw what they have, never a guess.
    pub fn set_session_pr_state(
        &self,
        thread_id: i64,
        state: Option<&str>,
    ) -> Result<(), ApiError> {
        self.conn.execute(
            "UPDATE threads SET pr_state=?2 WHERE id=?1",
            params![thread_id, state],
        )?;
        Ok(())
    }

    /// The pull request's last read state, when one was read.
    pub fn session_pr_state(&self, thread_id: i64) -> Result<Option<String>, ApiError> {
        Ok(self
            .conn
            .query_row(
                "SELECT pr_state FROM threads WHERE id=?1",
                [thread_id],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten()
            .filter(|s| !s.is_empty()))
    }

    /// The threads whose stored pull request is still in play (its last read was not `merged` or
    /// `closed`), the set the app's `gh` poll re-reads.
    pub fn pr_threads_open(&self) -> Result<Vec<i64>, ApiError> {
        let mut st = self.conn.prepare(
            "SELECT id FROM threads WHERE pr IS NOT NULL AND pr <> '' \
             AND (pr_state IS NULL OR pr_state NOT IN ('merged', 'closed'))",
        )?;
        let rows = st
            .query_map([], |r| r.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{AgentEvent, ExitTermination};
    use crate::store::Store;

    /// A lead thread and one session of it, in a memory store.
    fn lead_and_session(s: &Store) -> (i64, i64) {
        let lead = s.create_thread("Lead", "codex", None).unwrap();
        let side = s
            .create_thread_as("Check it", "claude", Some(lead), "chat", None)
            .unwrap();
        (lead, side)
    }

    fn row_status(s: &Store, lead: i64, side: i64) -> String {
        rows(s, None, lead)
            .unwrap()
            .into_iter()
            .find(|r| r.id == side)
            .unwrap()
            .status
    }

    #[test]
    fn sessions_rows_come_from_the_leads_side_threads() {
        let s = Store::memory_db().unwrap();
        let (lead, side) = lead_and_session(&s);
        let other = s.create_thread("Elsewhere", "codex", None).unwrap();
        s.create_thread_as("Not this lead's", "claude", Some(other), "chat", None)
            .unwrap();
        s.create_thread_as("A member turn", "claude", Some(lead), "member", None)
            .unwrap();
        let list = rows(&s, None, lead).unwrap();
        assert_eq!(list.len(), 1);
        let r = &list[0];
        assert_eq!(
            (r.id, r.agent.as_str(), r.title.as_str()),
            (side, "claude", "Check it")
        );
        assert_eq!(r.runs_on, RUNS_LOCAL);
        assert_eq!(
            (r.files, r.plus, r.minus),
            (0, 0, 0),
            "no worktree, no diff"
        );
        assert_eq!(r.pr, None);
    }

    #[test]
    fn sessions_status_is_one_of_the_six_words() {
        let s = Store::memory_db().unwrap();
        let (lead, side) = lead_and_session(&s);
        for (stored, word) in [
            ("queued", "queued"),
            ("running", "running"),
            ("waiting", "waiting"),
            ("done", "done"),
            ("failed", "failed"),
        ] {
            s.set_status(side, stored).unwrap();
            assert_eq!(row_status(&s, lead, side), word, "{stored}");
        }
        // A turn that ended stopped (its persisted exit) reads stopped while the thread says done.
        s.set_status(side, "done").unwrap();
        s.add_message(side, "user", "text", "do it").unwrap();
        s.add_message(
            side,
            "agent",
            "exit",
            &crate::json_to_string(&AgentEvent::Exit {
                code: Some(0),
                duration_ms: 0,
                stderr_tail: String::new(),
                termination: Some(ExitTermination::Stopped),
            })
            .unwrap(),
        )
        .unwrap();
        assert_eq!(row_status(&s, lead, side), "stopped");
        // A later turn that finished clears it: the run's last outcome is the word.
        s.add_message(side, "user", "text", "again").unwrap();
        s.add_message(
            side,
            "agent",
            "exit",
            &crate::json_to_string(&AgentEvent::Exit {
                code: Some(0),
                duration_ms: 0,
                stderr_tail: String::new(),
                termination: None,
            })
            .unwrap(),
        )
        .unwrap();
        assert_eq!(row_status(&s, lead, side), "done");
    }

    #[test]
    fn sessions_a_remote_task_stopped_reads_stopped_and_names_the_computer() {
        let s = Store::memory_db().unwrap();
        let lead = s.create_thread("Lead", "codex", None).unwrap();
        let key = "a".repeat(64);
        s.put_teammate(
            &serde_json::from_value(serde_json::json!({
                "id": "studio", "name": "Studio", "agent": "claude",
                "device": {"key": key, "name": "Studio Mac"}
            }))
            .unwrap(),
        )
        .unwrap();
        let (side, task) = s
            .create_remote_task(
                "Check it",
                "claude",
                lead,
                None,
                "the prompt",
                &serde_json::json!({"id": "studio"}).to_string(),
            )
            .unwrap();
        s.bind_remote_task(&task, &key, "chat-1", "run-1", "msg-1")
            .unwrap();
        let r = rows(&s, None, lead).unwrap().remove(0);
        assert_eq!(r.id, side);
        assert_eq!(r.status, "running", "a pending remote task's thread runs");
        assert_eq!(r.runs_on, "Studio Mac");
        s.finish_remote_task(&task, crate::store::RemoteTaskOutcome::Stopped, "halted")
            .unwrap();
        let r = rows(&s, None, lead).unwrap().remove(0);
        assert_eq!(r.status, "stopped");
        assert_eq!(r.runs_on, "Studio Mac");
    }

    #[test]
    fn linked_delegate_cannot_queue_local_work_or_mark_a_reused_id() {
        let s = Store::memory_db().unwrap();
        let (lead, child) = lead_and_session(&s);
        set_runs_on(&s, child, "Studio").unwrap();
        for status in ["running", "done"] {
            s.set_status(child, status).unwrap();
            assert!(prompt(&s, child, "again", "me")
                .unwrap_err()
                .message
                .contains("Studio"));
        }
        s.discard_thread(child).unwrap();
        let local = s.create_thread("Local", "claude", Some(lead)).unwrap();
        assert_eq!(local, child);
        assert_eq!(runs_on(&s, local), None);
        assert!(!prompt(&s, local, "again", "me").unwrap().queued);
    }

    /// A lead's `delegate {machine}` sends a side thread to a linked computer with no teammate: its row names the
    /// computer it was sent to, which outranks a teammate's own computer; a thread of this computer names none.
    #[test]
    fn a_side_thread_sent_to_a_linked_computer_names_it_without_a_teammate() {
        let s = Store::memory_db().unwrap();
        let lead = s.create_thread("Lead", "codex", None).unwrap();
        let (side, _) = s
            .create_remote_task("Run the tests", "claude", lead, None, "run them", "")
            .unwrap();
        assert_eq!(rows(&s, None, lead).unwrap()[0].runs_on, RUNS_LOCAL);
        set_runs_on(&s, side, "Home PC").unwrap();
        assert_eq!(rows(&s, None, lead).unwrap()[0].runs_on, "Home PC");
        assert_eq!(runs_on(&s, side).as_deref(), Some("Home PC"));
        let (_, local) = lead_and_session(&s);
        assert_eq!(runs_on(&s, local), None, "a thread of this computer");
        // Sent elsewhere than its teammate's own computer, it names where it was sent.
        s.put_teammate(
            &serde_json::from_value(serde_json::json!({
                "id": "studio", "name": "Studio", "agent": "claude",
                "device": {"key": "a".repeat(64), "name": "Studio Mac"}
            }))
            .unwrap(),
        )
        .unwrap();
        let (placed, _) = s
            .create_remote_task(
                "Check it",
                "claude",
                lead,
                None,
                "check it",
                &serde_json::json!({"id": "studio"}).to_string(),
            )
            .unwrap();
        assert_eq!(runs_on(&s, placed).as_deref(), Some("Studio Mac"));
        set_runs_on(&s, placed, "Home PC").unwrap();
        assert_eq!(runs_on(&s, placed).as_deref(), Some("Home PC"));
    }

    /// What a list says of a thread: the newest thing its turn did, and what all its edits came to.
    #[test]
    fn a_thread_says_what_it_does_now_and_what_it_changed() {
        let s = Store::memory_db().unwrap();
        let (lead, side) = lead_and_session(&s);
        let row = |body: serde_json::Value| {
            let kind = body["type"].as_str().unwrap().to_owned();
            s.add_message(lead, "agent", &kind, &body.to_string())
                .unwrap();
        };
        let step = |kind: &str, target: &str, more: serde_json::Value| {
            let mut step = serde_json::json!({"type":"step","kind":kind,"label":"Did","target":target,"status":"done"});
            step.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            step
        };
        let now = || doing(&s, lead).unwrap().map(|d| (d.kind, d.target));
        let is = |kind: &str, target: &str| Some((kind.to_owned(), target.to_owned()));
        assert_eq!((now(), edits(&s, lead).unwrap()), (None, None));
        let edit = |more| step("edit", "/w/a.rs", more);
        row(edit(serde_json::json!({"added":3,"removed":1})));
        row(edit(serde_json::json!({"added":2,"removed":0})));
        assert_eq!(now(), is("edit", "/w/a.rs"));
        row(step("edit", "/w/b.rs", serde_json::json!({"added":1})));
        // None of these changed the project.
        row(edit(serde_json::json!({"added":50,"status":"failed"})));
        row(edit(serde_json::json!({"added":50,"status":"running"})));
        let scratch = serde_json::json!({"added":50,"place":{"area":"scratch","path":"/tmp/c"}});
        row(step("edit", "/tmp/c", scratch));
        row(step(
            "term",
            &"x".repeat(900),
            serde_json::json!({"added":50}),
        ));
        let changed = Edits {
            files: 2,
            added: 6,
            removed: 1,
        };
        assert_eq!(edits(&s, lead).unwrap(), Some(changed));
        assert_eq!(now(), is("term", &"x".repeat(DOING_MAX)));
        row(serde_json::json!({"type":"thinking","text":"Hm"}));
        assert_eq!(now(), is("thinking", ""));
        row(serde_json::json!({"type":"text","delta":"Done"}));
        row(serde_json::json!({"type":"compaction","running":true}));
        assert_eq!(now(), is("text", ""));
        s.add_message(lead, "user", "text", "Next").unwrap();
        assert_eq!(now(), None, "a new turn has done nothing yet");
        s.add_message(lead, "agent", "step", "not json").unwrap();
        assert_eq!(now(), is("", ""), "an odd row is no error");
        assert_eq!(edits(&s, lead).unwrap(), Some(changed));
        assert_eq!(edits(&s, side).unwrap(), None);
    }

    /// The index is what makes this cheap: no step of the program reads a column of a message.
    #[test]
    fn a_threads_edits_are_read_from_their_index_alone() {
        let s = Store::memory_db().unwrap();
        let reads_a_message = |sql: &str| {
            let mut program = s.conn.prepare(&format!("EXPLAIN {sql}")).unwrap();
            let step = |r: &rusqlite::Row| Ok((r.get::<_, String>(1)?, r.get(2)?, r.get(4)?));
            let steps = program.query_map([1], step).unwrap();
            let steps: Vec<(String, i64, i64)> = steps.map(Result::unwrap).collect();
            // It names the messages as its third number, where a row would be looked up if one were needed.
            let seek = steps.iter().find(|s| s.0 == "DeferredSeek").unwrap();
            steps.iter().any(|s| s.0 == "Column" && s.1 == seek.2)
        };
        let sql = edits_sql();
        assert!(!reads_a_message(&sql));
        assert!(reads_a_message(&sql.replacen("$.target", "$.label", 1)));
    }

    /// A session works in its lead's folder here only when it runs on this computer (no destination, named or not,
    /// and no receipt of work sent away), has no worktree of its own and shares the actual directory: only then do its
    /// file links open the lead's Files.
    #[test]
    fn a_session_shares_its_leads_folder_only_on_this_computer_without_its_own() {
        let s = Store::memory_db().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        let lead = s
            .create_thread_as("Plan", "claude", None, "chat", Some(root))
            .unwrap();
        let kid = |title: &str, project: Option<&str>| {
            s.create_thread_as(title, "claude", Some(lead), "chat", project)
                .unwrap()
        };
        kid("Reader", Some(root));
        let writer = kid("Writer", Some(root));
        s.set_thread_worktree(writer, Some(("/wt/writer", root)))
            .unwrap();
        kid("Elsewhere", Some("/other"));
        kid("No folder", None);
        let named = kid("Named", Some(root));
        set_runs_on(&s, named, "Laptop").unwrap();
        let unnamed = kid("Unnamed", Some(root));
        s.set_kv(&runs_on_key(unnamed), "").unwrap();
        s.create_remote_task("Sent", "claude", lead, Some(root), "go", "")
            .unwrap();
        // An older child keeps only its receipt.
        let (receipt, _) = s
            .create_remote_task("Receipt", "claude", lead, Some(root), "go", "")
            .unwrap();
        s.conn
            .execute("DELETE FROM app_kv WHERE key=?1", [runs_on_key(receipt)])
            .unwrap();
        let shares: Vec<(String, bool)> = rows(&s, None, lead)
            .unwrap()
            .into_iter()
            .map(|r| (r.title, r.parent_folder))
            .collect();
        let want = [
            ("Reader", true),
            ("Writer", false),
            ("Elsewhere", false),
            ("No folder", false),
            ("Named", false),
            ("Unnamed", false),
            ("Sent", false),
            ("Receipt", false),
        ];
        assert_eq!(shares, want.map(|(t, here)| (t.to_string(), here)));
    }

    #[test]
    fn reader_naming_project_root_does_not_share_leads_worktree() {
        let s = Store::memory_db().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        let tree = dir.path().join("wt/lead");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::create_dir_all(&tree).unwrap();
        let root = repo.to_str().unwrap();
        let wt = tree.to_str().unwrap();
        let lead = s
            .create_thread_as("Plan", "claude", None, "chat", Some(root))
            .unwrap();
        s.set_thread_worktree(lead, Some((wt, root))).unwrap();
        let reader = s
            .create_thread_as("Reader", "claude", Some(lead), "chat", Some(root))
            .unwrap();
        assert!(!in_lead_folder(&s, &s.thread(reader).unwrap().unwrap()));
        set_inherited_folder(&s, reader, &tree).unwrap();
        assert!(in_lead_folder(&s, &s.thread(reader).unwrap().unwrap()));
        let same = s
            .create_thread_as(
                "Here",
                "claude",
                Some(lead),
                "chat",
                Some(&format!("{wt}/.")),
            )
            .unwrap();
        assert!(in_lead_folder(&s, &s.thread(same).unwrap().unwrap()));
    }

    #[test]
    fn sessions_latest_is_the_newest_activity_line_capped() {
        let s = Store::memory_db().unwrap();
        let (lead, side) = lead_and_session(&s);
        let long = "word ".repeat(60);
        s.add_message(side, "agent", "text", &long).unwrap();
        s.add_message(
            side,
            "agent",
            "model",
            "{\"type\":\"model\",\"label\":\"x\"}",
        )
        .unwrap();
        s.add_message(
            side,
            "agent",
            "step",
            &serde_json::json!({"type":"step","kind":"read","label":"Read","target":"src/lib.rs"})
                .to_string(),
        )
        .unwrap();
        let r = rows(&s, None, lead).unwrap().remove(0);
        assert_eq!(r.latest, "Read src/lib.rs");
        // The markers and plumbing kinds are not activity: the long text is the line, folded.
        s.add_message(side, "agent", "exit", "{}").unwrap();
        let r = rows(&s, None, lead).unwrap().remove(0);
        assert_eq!(r.latest, "Read src/lib.rs");
    }

    #[test]
    fn sessions_latest_folds_a_long_line_to_120() {
        let s = Store::memory_db().unwrap();
        let (lead, side) = lead_and_session(&s);
        s.add_message(side, "agent", "text", &"word ".repeat(60))
            .unwrap();
        let r = rows(&s, None, lead).unwrap().remove(0);
        assert_eq!(r.latest.chars().count(), 120);
        assert_eq!(r.latest.matches("  ").count(), 0, "whitespace folded");
    }

    #[test]
    fn sessions_a_done_session_with_a_pr_keeps_it() {
        let s = Store::memory_db().unwrap();
        let (lead, side) = lead_and_session(&s);
        s.set_status(side, "done").unwrap();
        s.set_session_pr(side, "https://github.com/naidx0/codeforge/pull/42")
            .unwrap();
        let r = rows(&s, None, lead).unwrap().remove(0);
        assert_eq!(r.status, "done");
        assert_eq!(
            r.pr.as_deref(),
            Some("https://github.com/naidx0/codeforge/pull/42")
        );
    }

    /// `pr_threads_open` lists only the sessions whose request could still move: unset, open or draft reads;
    /// merged and closed ones are settled and left to rest, a thread with no request at all never lists.
    #[test]
    fn sessions_pr_threads_open_lists_only_unsettled() {
        let s = Store::memory_db().unwrap();
        let (lead, side) = lead_and_session(&s);
        let other = s
            .create_thread_as("Other", "codex", Some(lead), "chat", None)
            .unwrap();
        assert!(s.pr_threads_open().unwrap().is_empty(), "no pr stored");
        for (id, state) in [(side, None), (other, Some("merged"))] {
            s.set_session_pr(id, "https://example.test/o/r/pull/9")
                .unwrap();
            s.set_session_pr_state(id, state).unwrap();
        }
        assert_eq!(
            s.pr_threads_open().unwrap(),
            vec![side],
            "only the unsettled one re-reads"
        );
        s.set_session_pr_state(side, Some("closed")).unwrap();
        assert!(s.pr_threads_open().unwrap().is_empty());
    }

    /// `pr_state` keeps the pull request's last read on the row: unset before the first read, written by each read,
    /// cleared by `None` — never a guess in between.
    #[test]
    fn sessions_a_sessions_pr_state_round_trips() {
        let s = Store::memory_db().unwrap();
        let (lead, side) = lead_and_session(&s);
        s.set_status(side, "done").unwrap();
        assert_eq!(s.session_pr_state(side).unwrap(), None);
        let r = rows(&s, None, lead).unwrap().remove(0);
        assert_eq!(r.pr_state, None);

        s.set_session_pr_state(side, Some("open")).unwrap();
        assert_eq!(s.session_pr_state(side).unwrap().as_deref(), Some("open"));
        let r = rows(&s, None, lead).unwrap().remove(0);
        assert_eq!(r.pr_state.as_deref(), Some("open"));

        s.set_session_pr_state(side, Some("merged")).unwrap();
        let r = rows(&s, None, lead).unwrap().remove(0);
        assert_eq!(r.pr_state.as_deref(), Some("merged"));

        s.set_session_pr_state(side, None).unwrap();
        assert_eq!(s.session_pr_state(side).unwrap(), None);
    }

    #[test]
    fn sessions_prompt_to_a_working_session_queues_and_keeps_who() {
        let s = Store::memory_db().unwrap();
        let (_lead, side) = lead_and_session(&s);
        s.set_status(side, "running").unwrap();
        let res = prompt(&s, side, " also fix the typo ", "me").unwrap();
        assert!(res.queued);
        let q = s.queue_list(side).unwrap();
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].text, "also fix the typo");
        assert_eq!(s.prompt_who(q[0].id).unwrap().as_deref(), Some("me"));
        // The message itself is written by the send that takes the item, with the author stamped on it.
        assert!(s
            .messages(side, 0, 10)
            .unwrap()
            .iter()
            .all(|m| !(m.role == "user" && m.kind == "text")));
    }

    #[test]
    fn sessions_prompt_to_an_idle_session_reports_next_turn() {
        let s = Store::memory_db().unwrap();
        let (_lead, side) = lead_and_session(&s);
        for status in ["idle", "done", "failed"] {
            s.set_status(side, status).unwrap();
            let res = prompt(&s, side, "run it", "me").unwrap();
            assert!(!res.queued, "{status}: the prompt is the next turn");
        }
        assert!(s.queue_list(side).unwrap().is_empty(), "nothing queued");
        assert!(
            s.messages(side, 0, 10).unwrap().is_empty(),
            "nothing stored yet"
        );
    }

    #[test]
    fn sessions_a_viewer_cannot_prompt() {
        let s = Store::memory_db().unwrap();
        let project = "/tmp/seq-sessions-viewer";
        s.ensure_owner(project, "me", "Me").unwrap();
        let lb = crate::members::Loopback::default();
        let inv = s
            .invite(&lb, project, "me", "sam", crate::members::Role::Viewer)
            .unwrap();
        s.accept_invite(&lb, &inv.code, "sam", "Sam", &[]).unwrap();
        let lead = s.create_thread("Lead", "codex", None).unwrap();
        let side = s
            .create_thread_as("Check it", "claude", Some(lead), "chat", Some(project))
            .unwrap();
        for status in ["running", "done"] {
            s.set_status(side, status).unwrap();
            let e = prompt(&s, side, "do it", "sam").unwrap_err();
            assert_eq!(e.code, "conflict", "{status}");
        }
        assert!(
            s.queue_list(side).unwrap().is_empty(),
            "a refusal queues nothing"
        );
    }

    #[test]
    fn sessions_an_empty_prompt_is_refused() {
        let s = Store::memory_db().unwrap();
        let (_lead, side) = lead_and_session(&s);
        for text in ["", "   ", " \n "] {
            assert_eq!(prompt(&s, side, text, "me").unwrap_err().code, "invalid");
        }
    }

    #[test]
    fn sessions_an_unknown_session_is_an_error() {
        let s = Store::memory_db().unwrap();
        let (_lead, side) = lead_and_session(&s);
        assert_eq!(prompt(&s, 4242, "x", "me").unwrap_err().code, "not_found");
        // The lead itself is not a session: only its side threads are.
        s.set_status(side, "running").unwrap();
        let top = s.thread(side).unwrap().unwrap().parent_id.unwrap();
        assert_eq!(prompt(&s, top, "x", "me").unwrap_err().code, "not_found");
    }
}
