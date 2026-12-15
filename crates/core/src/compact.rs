//! Rule-based compaction of the history a fresh vendor session gets, in place of resending the newest messages that fit
//! (the decision on the memory layer; the fallback when a thread has no warm or natively resumed session).
//!
//! - The last [`VERBATIM_TURNS`] turns go nearly verbatim: the request, the agent's text (cut in the middle past
//!   [`REPLY_MAX`]) and one line naming the tools it ran, never their output.
//! - Every earlier turn is one line ([`DIGEST_MAX`] bytes at most): who asked what (the request's first sentence), the
//!   outcome (the answer's first sentence), the files it changed (edit steps and artifacts) and the checks that failed.
//! - Those lines are the thread's running summary, kept in the store (`turn_digests`): a turn's line is written once,
//!   when the turn is over (the next request exists), by the done event that ends a later turn or by the next
//!   compaction, and read back after that, never recomputed.
//! - The block is held to [`history_bytes`]. When the lines do not fit, the oldest go in blocks of [`DROP_BLOCK`], so the
//!   lines kept, and the prompt's prefix, change rarely. Lines are appended in turn order, so the next turn's block
//!   starts with this turn's lines.
use crate::event::{AgentEvent, StepKind, StepStatus};
use crate::recall::cut;
use crate::store::{Message, Store, ThreadStatus};
use rusqlite::{params, OptionalExtension, Result};

/// The most bytes a history block takes, whatever the context budget.
pub const HISTORY_MAX_BYTES: usize = 16 * 1024;
/// How many of the newest turns go nearly verbatim.
pub const VERBATIM_TURNS: usize = 2;
/// The longest request a verbatim turn carries.
pub const ASK_MAX: usize = 1_500;
/// The longest agent reply a verbatim turn carries; a longer one keeps its start and its end.
pub const REPLY_MAX: usize = 2_000;
/// The longest one-line digest of an earlier turn.
pub const DIGEST_MAX: usize = 300;
/// When digests do not fit, the oldest are left out this many turns at a time.
pub const DROP_BLOCK: usize = 10;
const ASK_LINE: usize = 100;
const ANSWER_LINE: usize = 140;
const TOOLS_MAX: usize = 8;
const FILES_MAX: usize = 5;
const FAILED_MAX: usize = 3;
const OPEN: &str = "<history>\n";
const CLOSE: &str = "</history>\n";

/// The bytes a history block may take for a context `budget` of estimated tokens (about 4 bytes each): half the budget,
/// and never more than [`HISTORY_MAX_BYTES`].
pub fn history_bytes(budget: usize) -> usize {
    (budget.saturating_mul(4) / 2).min(HISTORY_MAX_BYTES)
}

/// A step as a turn's record names it: the last status its id reported.
#[derive(Debug, Clone)]
struct Step {
    id: Option<String>,
    kind: StepKind,
    label: String,
    target: String,
    failed: bool,
    exit: Option<i32>,
}

/// One turn: a request and what followed it until the next request.
#[derive(Debug, Default)]
struct Turn {
    who: Option<String>,
    ask: String,
    reply: String,
    done: String,
    errors: Vec<String>,
    steps: Vec<Step>,
    files: Vec<String>,
}

/// A path as a summary names it: forward slashes, its last two parts.
fn short_path(p: &str) -> String {
    let p = p.replace('\\', "/");
    let parts: Vec<&str> = p.split('/').filter(|x| !x.is_empty()).collect();
    if parts.len() > 2 {
        parts[parts.len() - 2..].join("/")
    } else {
        parts.join("/")
    }
}

/// The text up to the end of its first sentence (". ", "! ", "? " or a line break), whitespace collapsed, cut to `max`.
fn first_sentence(s: &str, max: usize) -> String {
    let line = s.trim().lines().next().unwrap_or_default();
    let one = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let end = [". ", "! ", "? "]
        .iter()
        .filter_map(|p| one.find(p).map(|i| i + 1))
        .min()
        .unwrap_or(one.len());
    cut(&one[..end], max)
}

/// `s` cut to about `max` bytes by dropping its middle: the start says what the reply is about, the end what came of it.
pub(crate) fn cut_middle(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    const GAP: &str = "\n[...]\n";
    let keep = max.saturating_sub(GAP.len());
    let mut head = keep / 3;
    while !s.is_char_boundary(head) {
        head -= 1;
    }
    let mut tail = s.len() - (keep - head);
    while !s.is_char_boundary(tail) {
        tail += 1;
    }
    format!("{}{GAP}{}", &s[..head], &s[tail..])
}

/// Text that cannot open or close a block of the prompt the history sits in.
pub(crate) fn defang(s: &str) -> String {
    let mut s = s.to_string();
    for tag in [
        "history", "memory", "sequence", "note", "handoff", "message",
    ] {
        s = s
            .replace(&format!("</{tag}"), &format!("<\\/{tag}"))
            .replace(&format!("<{tag}"), &format!("<\\{tag}"));
    }
    s
}

impl Turn {
    /// The answer's first sentence, an error when the turn ended on one, or "(no reply)".
    fn outcome(&self) -> String {
        let answer = if self.done.trim().is_empty() {
            self.reply.rsplit("\n\n").next().unwrap_or_default()
        } else {
            self.done.as_str()
        };
        let answer = first_sentence(answer, ANSWER_LINE);
        if !answer.is_empty() {
            answer
        } else if let Some(e) = self.errors.first() {
            format!("error: {}", first_sentence(e, ANSWER_LINE))
        } else {
            "(no reply)".into()
        }
    }

    fn failed(&self) -> Vec<String> {
        self.steps
            .iter()
            .filter(|s| s.failed || s.exit.is_some_and(|c| c != 0))
            .map(|s| cut(&s.target, 60))
            .collect()
    }

    /// The turn as one line: `n. [who: ]ask -> outcome [files: ...] [failed: ...]`.
    fn digest(&self, n: i64) -> String {
        let who = self
            .who
            .as_deref()
            .map(|w| format!("{w}: "))
            .unwrap_or_default();
        let mut line = format!(
            "{n}. {who}{} -> {}",
            first_sentence(&self.ask, ASK_LINE),
            self.outcome()
        );
        let list = |v: &[String], most: usize| {
            let mut s = v.iter().take(most).cloned().collect::<Vec<_>>().join(", ");
            if v.len() > most {
                s.push_str(&format!(" +{}", v.len() - most));
            }
            s
        };
        if !self.files.is_empty() {
            line.push_str(&format!(" [files: {}]", list(&self.files, FILES_MAX)));
        }
        let failed = self.failed();
        if !failed.is_empty() {
            line.push_str(&format!(" [failed: {}]", list(&failed, FAILED_MAX)));
        }
        cut(&line.replace('<', "&lt;"), DIGEST_MAX)
    }

    /// The turn nearly verbatim: the request, the reply, the tools it ran.
    fn verbatim(&self) -> String {
        let who = self.who.as_deref().unwrap_or("user");
        let mut reply = self.reply.trim().to_string();
        if reply.is_empty() {
            reply = self.done.trim().to_string();
        }
        for e in &self.errors {
            reply.push_str(&format!("\nerror: {}", cut(e.trim(), 200)));
        }
        let reply = if reply.trim().is_empty() {
            "(no reply)".to_string()
        } else {
            cut_middle(reply.trim(), REPLY_MAX)
        };
        let mut out = format!("{who}: {}\nagent: {reply}\n", cut(self.ask.trim(), ASK_MAX));
        if !self.steps.is_empty() {
            let mut names: Vec<String> = vec![];
            for s in &self.steps {
                let target = match s.kind {
                    StepKind::Read | StepKind::Edit => short_path(&s.target),
                    _ => cut(&s.target, 60),
                };
                let mut n = format!("{} {target}", s.label).trim().to_string();
                match (s.exit, s.failed) {
                    (Some(c), _) if c != 0 => n.push_str(&format!(" (exit {c})")),
                    (_, true) => n.push_str(" (failed)"),
                    _ => {}
                }
                if !names.contains(&n) {
                    names.push(n);
                }
            }
            let more = names.len().saturating_sub(TOOLS_MAX);
            names.truncate(TOOLS_MAX);
            let mut line = names.join("; ");
            if more > 0 {
                line.push_str(&format!("; +{more} more"));
            }
            out.push_str(&format!("tools: {line}\n"));
            // Keep the latest results even when the tools line filled with earlier reads.
            for step in self
                .steps
                .iter()
                .rev()
                .filter(|s| s.kind == StepKind::Term)
                .take(FAILED_MAX)
            {
                let command = if step.target.is_empty() {
                    &step.label
                } else {
                    &step.target
                };
                let result = crate::context_handoff::command_result(command, step.exit);
                out.push_str(&format!(
                    "command: {}{result}\n",
                    cut(&crate::proof::redact(command), 160)
                ));
            }
        }
        defang(&out)
    }
}

/// The start of each turn of a thread: the id, time and author of its request.
#[derive(Debug, Clone)]
pub(crate) struct Start {
    pub(crate) id: i64,
    pub(crate) at: i64,
    pub(crate) who: Option<String>,
}

#[derive(Debug, serde::Serialize)]
pub struct IdleCompactStatus {
    pub ready: bool,
    pub context_percent: u8,
    pub threshold_percent: u8,
}

impl Store {
    /// The requests that start the turns of `thread_id` after message `after`, oldest first.
    pub(crate) fn turn_starts(&self, thread_id: i64, after: i64) -> Result<Vec<Start>> {
        let mut s = self.conn.prepare_cached(
            "SELECT id,created_at,author FROM messages WHERE thread_id=?1 AND role='user' AND kind='text' AND id>?2 ORDER BY id",
        )?;
        let rows = s
            .query_map(params![thread_id, after], |r| {
                Ok(Start {
                    id: r.get(0)?,
                    at: r.get(1)?,
                    who: r.get(2)?,
                })
            })?
            .collect();
        rows
    }

    /// The turn that starts at `start` and ends before message `end` (and before time `end_at` for artifacts not tied
    /// to a run).
    fn load_turn(&self, thread_id: i64, start: &Start, end: i64, end_at: i64) -> Result<Turn> {
        let mut t = Turn {
            who: start.who.clone(),
            ..Turn::default()
        };
        let msgs: Vec<Message> = self
            .conn
            .prepare_cached("SELECT id,thread_id,role,kind,body,created_at FROM messages WHERE thread_id=?1 AND id>=?2 AND id<?3 ORDER BY id")?
            .query_map(params![thread_id, start.id, end], |r| {
                Ok(Message {
                    id: r.get(0)?,
                    thread_id: r.get(1)?,
                    role: r.get(2)?,
                    kind: r.get(3)?,
                    body: r.get(4)?,
                    created_at: r.get(5)?,
                    run_id: None,
                })
            })?
            .collect::<Result<_>>()?;
        let mut files: Vec<String> = vec![];
        let mut add_file = |p: &str| {
            let p = short_path(p);
            if !p.is_empty() && !files.contains(&p) {
                files.push(p);
            }
        };
        let mut texts: Vec<Message> = vec![];
        for m in &msgs {
            if m.id == start.id {
                t.ask = m.body.clone();
                continue;
            }
            if m.role != "agent" {
                continue;
            }
            match m.kind.as_str() {
                "text" => texts.push(m.clone()),
                "step" | "done" | "error" => match crate::json_from_str::<AgentEvent>(&m.body) {
                    Ok(AgentEvent::Step {
                        kind,
                        label,
                        target,
                        status,
                        id,
                        exit_code,
                        ..
                    }) => {
                        let failed = status == StepStatus::Failed;
                        if kind == StepKind::Edit && !failed {
                            add_file(&target);
                        }
                        let same = t.steps.iter_mut().find(|s| match (&s.id, &id) {
                            (Some(a), Some(b)) => a == b,
                            (None, None) => s.label == label && s.target == target,
                            _ => false,
                        });
                        match same {
                            Some(s) => {
                                s.failed = failed;
                                s.exit = exit_code.or(s.exit);
                            }
                            None => t.steps.push(Step {
                                id,
                                kind,
                                label,
                                target,
                                failed,
                                exit: exit_code,
                            }),
                        }
                    }
                    Ok(AgentEvent::Done { summary }) => t.done = summary,
                    Ok(AgentEvent::Error { message }) => t.errors.push(message),
                    _ => {}
                },
                _ => {}
            }
        }
        t.reply = crate::context::prompt_history(&texts)
            .into_iter()
            .map(|(_, body)| body)
            .collect::<Vec<_>>()
            .join("\n");
        // Artifacts: those a run of this turn wrote, and those written in the turn's time with no run.
        let mut s = self.conn.prepare_cached(
            "SELECT a.path FROM artifacts a WHERE a.thread_id=?1 AND a.path<>'' AND (
               a.id IN (SELECT ra.artifact_id FROM run_artifacts ra JOIN run_messages rm ON rm.run_id=ra.run_id AND rm.thread_id=ra.thread_id
                        WHERE ra.thread_id=?1 AND rm.msg_id=?2)
               OR (a.created_at>=?3 AND a.created_at<?4 AND NOT EXISTS(SELECT 1 FROM run_artifacts ra WHERE ra.artifact_id=a.id)))
             ORDER BY a.id",
        )?;
        let paths: Vec<String> = s
            .query_map(params![thread_id, start.id, start.at, end_at], |r| r.get(0))?
            .collect::<Result<_>>()?;
        for p in paths {
            add_file(&p);
        }
        t.files = files;
        Ok(t)
    }

    /// Write the one-line digest of every turn of `thread_id` that is over (another request follows it) and has none
    /// yet, oldest first. Returns how many it wrote. Each line is written once: what is stored is read back as it is.
    pub fn summarize_turns(&self, thread_id: i64) -> Result<usize> {
        let last: Option<(i64, i64)> = self
            .conn
            .query_row(
                "SELECT turn,first_msg FROM turn_digests WHERE thread_id=?1 ORDER BY first_msg DESC LIMIT 1",
                params![thread_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (mut n, after) = last.unwrap_or((0, 0));
        let starts = self.turn_starts(thread_id, after)?;
        if starts.len() < 2 {
            return Ok(0);
        }
        let tx = self.conn.unchecked_transaction()?;
        let mut wrote = 0;
        for w in starts.windows(2) {
            n += 1;
            let line = self
                .load_turn(thread_id, &w[0], w[1].id, w[1].at)?
                .digest(n);
            wrote += tx.execute(
                "INSERT OR IGNORE INTO turn_digests(thread_id,turn,first_msg,line,created_at) VALUES(?1,?2,?3,?4,?5)",
                params![thread_id, n, w[0].id, line, crate::store::now()],
            )?;
        }
        tx.commit()?;
        Ok(wrote)
    }

    /// The running summary of `thread_id`: one line per turn that is over, oldest first.
    pub fn thread_summary(&self, thread_id: i64) -> Result<Vec<String>> {
        let mut s = self.conn.prepare_cached(
            "SELECT line FROM turn_digests WHERE thread_id=?1 ORDER BY first_msg",
        )?;
        let rows = s.query_map(params![thread_id], |r| r.get(0))?.collect();
        rows
    }

    /// Use a private WAL connection. A simultaneous turn can write while we pack.
    pub fn compact_idle_file(
        path: &std::path::Path,
        thread_id: i64,
        budget: usize,
        percent: u8,
    ) -> Result<bool> {
        let s = Self::open_existing(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        s.compact_idle(thread_id, budget, percent)
    }

    pub fn cached_history(&self, thread_id: i64, budget: usize) -> Result<Option<String>> {
        self.conn
            .prepare_cached(
                "SELECT brief FROM idle_briefs WHERE thread_id=?1 AND budget=?2
            AND last_msg=(SELECT max(id) FROM messages WHERE thread_id=?1)",
            )?
            .query_row(params![thread_id, budget as i64], |r| r.get(0))
            .optional()
    }

    fn context_percent(&self, thread_id: i64, agent: &str) -> Result<u8> {
        let (used, window) = match self.thread_context(thread_id) {
            Some((used, window)) if window > 0 => (used, window),
            _ => {
                let bytes: u64 = self.conn.query_row(
                    "SELECT coalesce(sum(length(CAST(body AS BLOB))),0) FROM messages WHERE thread_id=?1",
                    [thread_id], |r|r.get(0),
                )?;
                (
                    bytes.div_ceil(4),
                    crate::context_handoff::window_for(agent, None),
                )
            }
        };
        Ok(((u128::from(used) * 100 / u128::from(window)).min(100)) as u8)
    }

    pub fn idle_compact_status(
        &self,
        thread_id: i64,
        budget: usize,
        threshold_percent: u8,
    ) -> Result<IdleCompactStatus> {
        let t = self
            .thread(thread_id)?
            .ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        Ok(IdleCompactStatus {
            ready: self.cached_history(thread_id, budget)?.is_some(),
            context_percent: self.context_percent(thread_id, &t.agent)?,
            threshold_percent,
        })
    }

    /// Pack only a settled turn above the context watermark. Never cache an unanswered
    /// user row: the next request might be that very row. A racing write invalidates
    /// the deferred transaction's snapshot, so it cannot publish an obsolete result.
    pub fn compact_idle(&self, thread_id: i64, budget: usize, percent: u8) -> Result<bool> {
        let Some(t) = self.thread(thread_id)? else {
            return Ok(false);
        };
        if !matches!(
            ThreadStatus::parse(&t.status),
            Some(ThreadStatus::Idle | ThreadStatus::Done)
        ) || !(1..=100).contains(&percent)
        {
            return Ok(false);
        }
        if self.context_percent(thread_id, &t.agent)? < percent
            || self.cached_history(thread_id, budget)?.is_some()
        {
            return Ok(false);
        }
        self.summarize_turns(thread_id)?;
        let tx = self.conn.unchecked_transaction()?;
        let last: Option<i64> = tx.query_row(
            "SELECT id FROM messages WHERE thread_id=?1 AND id=(SELECT max(id) FROM messages WHERE thread_id=?1)
             AND role!='user' AND EXISTS(SELECT 1 FROM threads WHERE id=?1 AND status IN (?2,?3))",
            params![thread_id,ThreadStatus::Done.as_str(),ThreadStatus::Idle.as_str()], |r|r.get(0),
        ).optional()?;
        let Some(last) = last else { return Ok(false) };
        let brief = self.pack_history(thread_id, "", budget)?;
        if brief.is_empty() {
            return Ok(false);
        }
        tx.execute(
            "INSERT OR REPLACE INTO idle_briefs(thread_id,last_msg,budget,brief) VALUES(?1,?2,?3,?4)",
            params![thread_id,last,budget as i64,brief],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// The `<history>` block a fresh session of `thread_id` gets before `request`, held to [`history_bytes`] of the
    /// context `budget`: the digests of earlier turns, then the last [`VERBATIM_TURNS`] turns. Empty for a thread with
    /// no turn. Call it before the request is stored; a request already stored with nothing after it is left out.
    pub fn compact_history(&self, thread_id: i64, request: &str, budget: usize) -> Result<String> {
        if let Some(brief) = self.cached_history(thread_id, budget)? {
            return Ok(brief);
        }
        self.summarize_turns(thread_id)?;
        self.pack_history(thread_id, request, budget)
    }

    fn pack_history(&self, thread_id: i64, request: &str, budget: usize) -> Result<String> {
        let mut starts = self.turn_starts(thread_id, 0)?;
        // The request itself, stored before the call with nothing after it, is not history.
        if let Some(last) = starts.last() {
            let (body, after): (String, i64) = self.conn.query_row(
                "SELECT body,(SELECT count(*) FROM messages WHERE thread_id=?1 AND id>?2) FROM messages WHERE id=?2",
                params![thread_id, last.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            if after == 0 && body.trim() == request.trim() {
                starts.pop();
            }
        }
        if starts.is_empty() {
            return Ok(String::new());
        }
        let cap = history_bytes(budget);
        let from = starts.len().saturating_sub(VERBATIM_TURNS);
        let mut verbatim: Vec<String> = vec![];
        for start in &starts[from..] {
            // The next request ends the turn, the one left out above included.
            let (end, end_at) = match self.turn_starts(thread_id, start.id)?.first() {
                Some(next) => (next.id, next.at),
                None => (i64::MAX, i64::MAX),
            };
            verbatim.push(self.load_turn(thread_id, start, end, end_at)?.verbatim());
        }
        // The newest turn always goes in; the one before it when it fits; a newest turn too big alone is cut.
        let room = cap.saturating_sub(OPEN.len() + CLOSE.len());
        while verbatim.len() > 1 && verbatim.iter().map(String::len).sum::<usize>() > room {
            verbatim.remove(0);
        }
        let mut tail = verbatim.concat();
        if tail.len() > room {
            tail = cut_middle(&tail, room);
        }
        let digests: Vec<String> = {
            let mut s = self.conn.prepare_cached(
                "SELECT line FROM turn_digests WHERE thread_id=?1 AND first_msg<?2 ORDER BY first_msg",
            )?;
            let first_verbatim = starts[starts.len() - verbatim.len()].id;
            let rows = s
                .query_map(params![thread_id, first_verbatim], |r| r.get(0))?
                .collect::<Result<_>>()?;
            rows
        };
        let left = room.saturating_sub(tail.len());
        let size = |v: &[String]| v.iter().map(|l| l.len() + 1).sum::<usize>();
        let mut dropped = 0;
        let note = |d: usize| {
            if d == 0 {
                String::new()
            } else {
                format!("({d} earlier turns not shown)\n")
            }
        };
        while dropped < digests.len() && size(&digests[dropped..]) + note(dropped).len() > left {
            dropped = (dropped + DROP_BLOCK).min(digests.len());
        }
        let mut out = String::from(OPEN);
        out.push_str(&note(dropped));
        for l in &digests[dropped..] {
            out.push_str(l);
            out.push('\n');
        }
        out.push_str(&tail);
        out.push_str(CLOSE);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_first_sentence_ends_at_its_stop_and_skips_dots_in_paths() {
        assert_eq!(
            first_sentence("Fix src/a.rs now. Then test.", 100),
            "Fix src/a.rs now."
        );
        assert_eq!(first_sentence("  one\ntwo", 100), "one");
        assert_eq!(first_sentence("Why? Because.", 100), "Why?");
        assert_eq!(first_sentence("", 100), "");
        assert!(first_sentence(&"word ".repeat(100), 40).len() <= 40);
    }

    #[test]
    fn a_long_reply_keeps_its_start_and_its_end() {
        let s = format!("START {} END", "x".repeat(5000));
        let c = cut_middle(&s, 300);
        assert!(c.len() <= 300, "{}", c.len());
        assert!(
            c.starts_with("START") && c.ends_with("END") && c.contains("[...]"),
            "{c}"
        );
        assert_eq!(cut_middle("short", 300), "short");
        let u = "é".repeat(400);
        assert!(cut_middle(&u, 100).len() <= 101);
    }

    #[test]
    fn a_short_path_is_its_last_two_parts() {
        assert_eq!(short_path("crates/core/src/a.rs"), "src/a.rs");
        assert_eq!(short_path("C:\\work\\app\\b.ts"), "app/b.ts");
        assert_eq!(short_path("a.rs"), "a.rs");
        assert_eq!(history_bytes(24_000), HISTORY_MAX_BYTES);
        assert_eq!(history_bytes(2_000), 4_000);
    }
}
