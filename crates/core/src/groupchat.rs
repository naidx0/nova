//! Group chats with AI teammates: a chat (a thread) holds people and saved AI teammates (named, persistent profiles from
//! `teammates`, or ones a project member shares, `members`), not raw models. Each teammate replies in the chat's own
//! thread with its own identity (`messages.author`, schema 10), seeing the conversation so far. Adding a person or a
//! teammate never makes a new thread: the chat id is `n<thread id>` (the UI's convention since the w62 group fix), so the
//! thread, its history and its sub-agent threads stay as they are.
use crate::goals::{GoalState, GoalStep, Owner, StepState as GoalsStep};
use crate::group::{AgentOrigin, ChatMember, MemberKind};
use crate::store::{now, Store};
use crate::teammates::{profile, Teammate};
use crate::{AgentEvent, TextPhase};
use crate::{AgentRun, AgentSpec};
use rusqlite::params;
use serde::Serialize;

/// The chat id of the chat a thread backs.
pub fn chat_id_of(thread_id: i64) -> String {
    format!("n{thread_id}")
}

/// The member id of an AI teammate in a chat.
pub fn mate_member_id(teammate_id: &str) -> String {
    format!("mate:{teammate_id}")
}

/// The teammate a chat member is: `mate:<id>` (added here) or `tm:<id>` (a group the app made), else `None`.
pub fn member_teammate(member_id: &str) -> Option<&str> {
    member_id
        .strip_prefix("mate:")
        .or_else(|| member_id.strip_prefix("tm:"))
}

/// One line of a group chat: who said it (`author`, a member id; `None`: the thread's own agent or a person before
/// schema 10) and what.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Said {
    pub id: i64,
    pub role: String,
    pub author: Option<String>,
    pub body: String,
}

/// A teammate's reply in a turn, with the prompt it was given (so a caller can show or check what it saw).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reply {
    pub member_id: String,
    pub name: String,
    pub message_id: i64,
    pub body: String,
    pub prompt: String,
    /// The agent that handed it the work in this turn (its member id), when a peer called on it, not the person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked_by: Option<String>,
    /// The reporting Pilot's one report to the people, posted after the peers it handed work to finished.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub report: bool,
    /// What kind of reply it is: `text` (a post), `reaction` (an agent may react instead of
    /// answering): `body` is the emoji and `message_id` the person's line it went on, and no post was stored;
    /// `error` or `paused` (its run failed or hit a limit): `message_id` is its own stored card row.
    #[serde(default = "text_kind")]
    pub kind: String,
}

fn text_kind() -> String {
    "text".into()
}

/// How a Pilot reacts instead of answering: its whole reply is this marker around one emoji (`[[react:👍]]`).
pub const REACT_OPEN: &str = "[[react:";

/// What a Pilot's prompt says about reacting (agents may react instead of answering, and a reaction can
/// be a status).
pub const REACT_HOW: &str = "When an emoji says all you would (a thanks, an ok, a done), you may react instead of answering: reply with only [[react:EMOJI]] with one emoji in place of EMOJI (a thumbs up, say), and it goes on the person's message as your reaction. A status goes the same way on the line you answer: [[react:seen]] when you take it, [[react:working]] while you are on it, [[react:done]] when it is finished. Your newest status replaces the last.";

/// The names a Pilot gives a status reaction and the emoji each lands as (seen, working on it,
/// done). A status is one per agent per line: a newer one takes the last one's place.
pub const STATUS_REACTIONS: [(&str, &str); 3] = [("seen", "👀"), ("working", "🔨"), ("done", "✅")];

/// Whether `emoji` is one an agent's status writes ([`STATUS_REACTIONS`]).
fn status_emoji(emoji: &str) -> bool {
    STATUS_REACTIONS.iter().any(|(_, e)| *e == emoji)
}

/// The shape of a Pilot's final answer (share a Pilot's output as clear, verifiable output; the shape
/// people rate highest, Grok Bot's: a verdict, the evidence, the next step). The chat draws an answer in this shape as
/// one card ([`answer_of`]); a plain question still gets a plain answer.
pub const ANSWER_HOW: &str = "When you finish a piece of work, end with your answer in this shape: the first line is a one-line verdict (what is true or done now, no preamble). Then one line starting with \"Did:\" that says what you did. Then each output anyone can check on its own line starting with \"- \": a link, a file path, or a command you ran in backticks. Last, when there is one, a line starting with \"Next:\" with the one next step. A plain question gets a plain answer.";

/// How a Pilot tags Settings components and other lanes inline, and brings guarded setting changes as confirmation cards.
pub const REFS_HOW: &str = "To link a Settings page or control inline, write [[setting:Name]] (such as [[setting:Tools]], [[setting:Permission]], [[setting:Browser]], or [[setting:Appearance]]). To link another lane, write [[lane:Title]] or [[lane:tID|Title]]. When the person asks to turn on or change a guarded setting (permission, sandbox, daily_spend_limit, tools_enabled, source_control_hosts, commit_writing, writing_instructions), call settings_change so a card appears for them to confirm.";

/// What an output line points at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutputKind {
    Link,
    File,
    Command,
    /// A line of prose among the outputs ("Not checked: the running app"), kept as written.
    Note,
}

/// A Pilot's answer in the [`ANSWER_HOW`] shape: the verdict, what it did, the outputs to check, the next step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub verdict: String,
    pub did: Option<String>,
    pub outputs: Vec<(OutputKind, String)>,
    pub next: Option<String>,
}

/// The answer in `body` when it has the [`ANSWER_HOW`] shape (a verdict line first, at least one output line, and no
/// other lines); `None` for any other reply, which draws as it is.
pub fn answer_of(body: &str) -> Option<Answer> {
    let mut lines = body.lines().map(str::trim).filter(|l| !l.is_empty());
    let verdict = lines.next()?;
    if verdict.starts_with("- ") || verdict.starts_with("Did:") || verdict.starts_with("Next:") {
        return None;
    }
    let mut a = Answer {
        verdict: verdict.trim_matches('*').trim().to_string(),
        did: None,
        outputs: vec![],
        next: None,
    };
    for l in lines {
        if let Some(d) = l.strip_prefix("Did:") {
            a.did = Some(d.trim().to_string());
        } else if let Some(n) = l.strip_prefix("Next:") {
            a.next = Some(n.trim().to_string());
        } else {
            let o = l.strip_prefix("- ").map(str::trim)?;
            let link = o
                .strip_prefix('[')
                .and_then(|r| r.split_once("]("))
                .and_then(|(_, u)| u.strip_suffix(')'))
                .unwrap_or(o);
            let out = if link.starts_with("https://") || link.starts_with("http://") {
                (OutputKind::Link, link.to_string())
            } else if o.len() > 1
                && o.starts_with('`')
                && o.ends_with('`')
                && !o[1..o.len() - 1].contains('`')
            {
                (OutputKind::Command, o.trim_matches('`').to_string())
            } else if is_path(o.trim_matches('`')) {
                (OutputKind::File, o.trim_matches('`').to_string())
            } else {
                (OutputKind::Note, o.to_string())
            };
            a.outputs.push(out);
        }
    }
    (!a.outputs.is_empty()).then_some(a)
}

/// Whether an output line is one path: a single word, or a line that starts as a path does (`/`, `~`, `./`, a drive).
/// Prose ("Not checked: the running app") must not be taken for a file and drawn as code.
fn is_path(o: &str) -> bool {
    let rooted = o.starts_with(['/', '~', '\\'])
        || o.starts_with("./")
        || o.starts_with("../")
        || o.as_bytes()
            .get(1..3)
            .is_some_and(|b| b[0] == b':' && (b[1] == b'/' || b[1] == b'\\'));
    !o.is_empty()
        && (!o.contains(char::is_whitespace) || (rooted && !o.contains(": ") && !o.contains(", ")))
}

/// The emoji of a reply that is only a reaction marker (one short emoji or a [`STATUS_REACTIONS`] name, nothing
/// else); `None` for any other reply.
pub fn reaction_of(body: &str) -> Option<String> {
    let e = body
        .trim()
        .strip_prefix(REACT_OPEN)?
        .strip_suffix("]]")?
        .trim();
    if let Some((_, emoji)) = STATUS_REACTIONS.iter().find(|(name, _)| *name == e) {
        return Some((*emoji).to_string());
    }
    (!e.is_empty()
        && e.len() <= 32
        && !e
            .chars()
            .any(|c| c.is_alphanumeric() || c.is_whitespace() || "[]".contains(c)))
    .then(|| e.to_string())
}

/// The most a [`ReactionFilter`] holds back: no marker [`reaction_of`] accepts is longer than this.
const REACT_MAX: usize = 64;

/// `body` without its reaction markers, and the emoji of the last one (`None` when it holds none). A marker is
/// `[[react:X]]` where `reaction_of` accepts it; anything else is left as written.
pub fn strip_reactions(body: &str) -> (String, Option<String>) {
    let mut f = ReactionFilter::default();
    let (mut out, emoji) = f.push(body);
    out.push_str(&f.finish());
    (out, emoji)
}

/// The same over a stream: text a marker may still be starting in is held until the next chunk settles it.
#[derive(Default, Clone, Debug)]
pub struct ReactionFilter {
    held: String,
    /// The last character shown (`None` before any).
    last: Option<char>,
    /// The blank after a marker that goes with it: 1 one space (the marker stood after a space), 2 every blank (it
    /// stood at the start of the text or of a line).
    eat: u8,
}

impl ReactionFilter {
    /// The part of the stream so far that is safe to show after `delta`, markers removed; the emoji of a marker that
    /// closed in it.
    pub fn push(&mut self, delta: &str) -> (String, Option<String>) {
        self.held.push_str(delta);
        let held = std::mem::take(&mut self.held);
        let (mut out, mut emoji, mut rest) = (String::new(), None, held.as_str());
        loop {
            match self.eat {
                2 => {
                    rest = rest.trim_start();
                    if rest.is_empty() {
                        break;
                    }
                    self.eat = 0;
                }
                1 if rest.is_empty() => break,
                1 => {
                    rest = rest.strip_prefix(' ').unwrap_or(rest);
                    self.eat = 0;
                }
                _ => {}
            }
            let Some(i) = rest.find('[') else {
                out.push_str(rest);
                break;
            };
            out.push_str(&rest[..i]);
            rest = &rest[i..];
            let shown = out.chars().last().or(self.last);
            let inner = rest.strip_prefix(REACT_OPEN);
            let close = inner
                .and_then(|x| x.find("]]"))
                .map(|j| REACT_OPEN.len() + j + 2);
            match (inner, close) {
                (Some(_), Some(end)) if end <= REACT_MAX && reaction_of(&rest[..end]).is_some() => {
                    emoji = reaction_of(&rest[..end]);
                    rest = &rest[end..];
                    self.eat = match shown {
                        None | Some('\n') => 2,
                        Some(' ') => 1,
                        _ => 0,
                    };
                    self.last = shown;
                    continue;
                }
                // It may still become a marker: the start of the opener, or an opener whose close has not come.
                (None, _) if REACT_OPEN.starts_with(rest) => {}
                (Some(x), None) if rest.len() < REACT_MAX && !x.contains('[') => {}
                _ => {
                    out.push('[');
                    rest = &rest[1..];
                    continue;
                }
            }
            self.held = rest.to_string();
            break;
        }
        self.last = out.chars().last().or(self.last);
        (out, emoji)
    }

    /// What was held when the stream ends (an unfinished "[[rea" is plain text after all).
    pub fn finish(&mut self) -> String {
        std::mem::take(self).held
    }
}

#[derive(Debug)]
pub enum TurnError {
    NoThread(i64),
    NotAPerson(String),
    Store(rusqlite::Error),
    Spawn(String),
}
impl std::fmt::Display for TurnError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TurnError::NoThread(t) => write!(f, "there is no thread {t}"),
            TurnError::NotAPerson(m) => write!(f, "{m} is not a person in this chat"),
            TurnError::Store(e) => write!(f, "store: {e}"),
            TurnError::Spawn(e) => write!(f, "could not start a teammate: {e}"),
        }
    }
}
impl std::error::Error for TurnError {}
impl From<rusqlite::Error> for TurnError {
    fn from(e: rusqlite::Error) -> Self {
        TurnError::Store(e)
    }
}

impl Store {
    /// Make a thread a group chat (idempotent): its chat row with the thread's title. The thread is untouched.
    pub fn ensure_thread_chat(&self, thread_id: i64) -> Result<String, TurnError> {
        let t = self
            .thread(thread_id)?
            .ok_or(TurnError::NoThread(thread_id))?;
        let id = chat_id_of(thread_id);
        self.create_chat(&id, &t.title)?;
        Ok(id)
    }

    /// A channel and its first member must become visible together.
    pub fn create_channel(&self, title: &str, owner: &str) -> Result<String, TurnError> {
        let tx = crate::store::Savepoint::new(&self.conn, "new_channel")?;
        let thread = self.create_thread_as(title, "", None, "project", None)?;
        let chat = self.add_thread_person(thread, "me", owner)?;
        tx.release()?;
        Ok(chat)
    }

    /// Add a person to the chat a thread backs.
    pub fn add_thread_person(
        &self,
        thread_id: i64,
        member_id: &str,
        name: &str,
    ) -> Result<String, TurnError> {
        let chat = self.ensure_thread_chat(thread_id)?;
        self.add_chat_member(&chat, &ChatMember::person(member_id, name))?;
        Ok(chat)
    }

    /// Add a saved AI teammate (this person's own, else one a project member shares) to the chat a thread backs, added
    /// by member `by`. `None` when there is no teammate with that id.
    pub fn add_thread_teammate(
        &self,
        thread_id: i64,
        teammate_id: &str,
        by: &str,
    ) -> Result<Option<ChatMember>, TurnError> {
        let Some(t) = self.find_teammate_for(thread_id, teammate_id) else {
            return Ok(None);
        };
        let chat = self.ensure_thread_chat(thread_id)?;
        let m = ChatMember::agent(
            &mate_member_id(&t.id),
            &t.name,
            &t.agent,
            AgentOrigin::AddedBy { by: by.into() },
        );
        self.add_chat_member(&chat, &m)?;
        Ok(Some(m))
    }

    /// Adds Pilot `teammate_id` to chat `chat_id` (a channel, or any chat with no thread to post a joined line in) and
    /// logs the join in the chat's room ([`Store::log_pilot_join`]). `None` when the store holds no such teammate.
    pub fn add_chat_teammate(
        &self,
        chat_id: &str,
        teammate_id: &str,
        by: &str,
    ) -> Result<Option<ChatMember>, TurnError> {
        let Some(t) = self.find_teammate(teammate_id) else {
            return Ok(None);
        };
        let m = ChatMember::agent(
            &mate_member_id(&t.id),
            &t.name,
            &t.agent,
            AgentOrigin::AddedBy { by: by.into() },
        );
        self.add_chat_member(chat_id, &m)?;
        self.log_pilot_join(chat_id, &m.id, &m.name, by)?;
        Ok(Some(m))
    }

    /// A teammate by id: the person's own first, then a shared one.
    pub fn find_teammate(&self, id: &str) -> Option<Teammate> {
        self.teammate(id)
            .ok()
            .flatten()
            .or_else(|| self.shared_teammate(id))
    }

    /// A teammate for a thread: the person's own first, then one shared in the thread's project (people::). A thread
    /// outside a project sees no shared teammates, and none from another project.
    pub fn find_teammate_for(&self, thread_id: i64, id: &str) -> Option<Teammate> {
        self.teammate(id).ok().flatten().or_else(|| {
            let p = self.thread_project(thread_id)?;
            self.shared_teammate_in(&p, id).map(|s| s.teammate)
        })
    }

    /// The AI teammates in the chat a thread backs, in the order they joined.
    pub fn thread_teammates(
        &self,
        thread_id: i64,
    ) -> Result<Vec<(ChatMember, Teammate)>, TurnError> {
        self.chat_teammates(&chat_id_of(thread_id), thread_id)
    }

    /// Every agent in chat `chat_id` that can answer, in the order they joined: its Pilots, and its plain agents
    /// (Claude Code, Codex: no profile) under their own name.
    pub fn chat_agents(
        &self,
        chat_id: &str,
        thread_id: i64,
    ) -> Result<Vec<(ChatMember, Teammate)>, TurnError> {
        Ok(self
            .chat_members(chat_id)?
            .into_iter()
            .filter(|m| m.kind == MemberKind::Agent)
            .filter_map(|m| {
                let t = match member_teammate(&m.id) {
                    Some(id) => self.find_teammate_for(thread_id, id)?,
                    None => plain_agent(&m)?,
                };
                Some((m, t))
            })
            .collect())
    }

    /// The AI teammates in chat `chat_id`, whose turns run in `thread_id`, in the order they joined.
    pub fn chat_teammates(
        &self,
        chat_id: &str,
        thread_id: i64,
    ) -> Result<Vec<(ChatMember, Teammate)>, TurnError> {
        Ok(self
            .chat_members(chat_id)?
            .into_iter()
            .filter(|m| m.kind == MemberKind::Agent)
            .filter_map(|m| {
                let t = self.find_teammate_for(thread_id, member_teammate(&m.id)?)?;
                Some((m, t))
            })
            .collect())
    }

    /// Store a message with its author (a member id).
    pub fn add_message_by(
        &self,
        thread_id: i64,
        role: &str,
        kind: &str,
        body: &str,
        author: Option<&str>,
    ) -> rusqlite::Result<i64> {
        self.flush_text(thread_id)?;
        let t = now();
        self.conn.execute(
            "INSERT INTO messages(thread_id,role,kind,body,created_at,author) VALUES(?1,?2,?3,?4,?5,?6)",
            params![thread_id, role, kind, body, t, author],
        )?;
        let id = self.conn.last_insert_rowid();
        self.conn.execute(
            "UPDATE threads SET updated_at=?2 WHERE id=?1",
            params![thread_id, t],
        )?;
        if kind == "text" {
            self.notify_mention(thread_id, id, body, author);
        }
        self.message_written(thread_id, true);
        Ok(id)
    }

    /// The newest words member `who` said in thread `thread_id` after message `after`, as its kept run left them.
    pub fn last_said_by(
        &self,
        thread_id: i64,
        who: &str,
        after: i64,
    ) -> rusqlite::Result<Option<i64>> {
        self.conn.query_row(
            "SELECT MAX(id) FROM messages WHERE thread_id=?1 AND kind='text' AND author=?2 AND id>?3",
            params![thread_id, who, after],
            |r| r.get(0),
        )
    }

    /// Takes back the words member `who`'s kept run ended on in thread `thread_id` after message `after`: its newest
    /// text rows, back to the row before them that is not its words. For a reply that was only a reaction, which is a
    /// pill on the person's line and never a message. How many rows went.
    pub fn drop_last_said_by(
        &self,
        thread_id: i64,
        who: &str,
        after: i64,
    ) -> rusqlite::Result<usize> {
        let Some(last) = self.last_said_by(thread_id, who, after)? else {
            return Ok(0);
        };
        self.conn.execute(
            "DELETE FROM messages WHERE thread_id=?1 AND id<=?4 AND id>COALESCE((SELECT MAX(id) FROM messages
             WHERE thread_id=?1 AND id>?3 AND id<?4 AND NOT (kind='text' AND author IS ?2)),?3)",
            params![thread_id, who, after, last],
        )
    }

    /// The author (a member id) of each message of a thread that names one, oldest first.
    pub fn message_authors(&self, thread_id: i64) -> rusqlite::Result<Vec<(i64, String)>> {
        self.message_authors_in(thread_id, i64::MIN, i64::MAX)
    }

    /// [`Self::message_authors`] of the messages `from..=to` only: the page of the thread a chat draws.
    pub fn message_authors_in(
        &self,
        thread_id: i64,
        from: i64,
        to: i64,
    ) -> rusqlite::Result<Vec<(i64, String)>> {
        let mut s = self.conn.prepare_cached(
            "SELECT id,author FROM messages WHERE thread_id=?1 AND id>=?2 AND id<=?3 AND author IS NOT NULL ORDER BY id",
        )?;
        let r = s.query_map(params![thread_id, from, to], |r| Ok((r.get(0)?, r.get(1)?)))?;
        r.collect()
    }

    /// The newest `limit` text messages of a thread with their authors, oldest first.
    pub fn transcript(&self, thread_id: i64, limit: i64) -> rusqlite::Result<Vec<Said>> {
        // A message sent again reads once, as the send that carried it: its copies are asked for on top and dropped.
        let resent = self.resent_messages(thread_id)?;
        let more = i64::try_from(resent.len()).unwrap_or(0);
        let mut s = self.conn.prepare_cached(
            "SELECT id,role,author,CASE WHEN role='agent' AND json_valid(body) THEN COALESCE(json_extract(body,'$.delta'),body)
             ELSE body END FROM (SELECT id,role,author,body FROM messages WHERE thread_id=?1 AND kind='text'
             ORDER BY id DESC LIMIT ?2) ORDER BY id",
        )?;
        let r = s.query_map(params![thread_id, limit.saturating_add(more)], |r| {
            Ok(Said {
                id: r.get(0)?,
                role: r.get(1)?,
                author: r.get(2)?,
                body: r.get(3)?,
            })
        })?;
        let mut said: Vec<Said> = r
            .filter(|s| !s.as_ref().is_ok_and(|s| resent.contains(&s.id)))
            .collect::<rusqlite::Result<_>>()?;
        let extra = said
            .len()
            .saturating_sub(usize::try_from(limit).unwrap_or(0));
        said.drain(..extra);
        Ok(said)
    }

    /// The files a thread's runs, and its sub-threads' runs, edited that were there before them (their "Edited"
    /// steps). Each one's artifact is the pane's and the Changes view's, never a chip in the chat (no diff
    /// belongs in the chat); a sub-thread's report copies its artifacts up.
    pub fn edited_files(&self, thread_id: i64) -> rusqlite::Result<Vec<String>> {
        let mut s = self.conn.prepare_cached(
            "SELECT DISTINCT json_extract(body,'$.target') FROM messages \
             WHERE (thread_id=?1 OR thread_id IN (SELECT id FROM threads WHERE parent_id=?1)) AND kind='step' \
             AND json_valid(body) AND json_extract(body,'$.kind')='edit' AND json_extract(body,'$.label')='Edited' \
             AND json_extract(body,'$.target') IS NOT NULL",
        )?;
        let r = s.query_map(params![thread_id], |r| r.get::<_, String>(0))?;
        r.collect()
    }

    /// Subset of `paths` that `thread_id` or its sub-threads edited ("Edited" steps): point lookups against
    /// `messages_thread_edited_target` so a page checks only its own artifact paths instead of scanning the thread.
    pub fn edited_files_for(
        &self,
        thread_id: i64,
        paths: &[String],
    ) -> rusqlite::Result<Vec<String>> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let mut own = self.conn.prepare_cached(
            "SELECT 1 FROM messages \
             WHERE thread_id=?1 AND kind='step' AND json_valid(body) \
             AND json_extract(body,'$.kind')='edit' AND json_extract(body,'$.label')='Edited' \
             AND json_extract(body,'$.target') IS NOT NULL AND json_extract(body,'$.target')=?2 LIMIT 1",
        )?;
        let mut sub = self.conn.prepare_cached(
            "SELECT 1 FROM threads t JOIN messages m ON m.thread_id=t.id \
             WHERE t.parent_id=?1 AND m.kind='step' AND json_valid(m.body) \
             AND json_extract(m.body,'$.kind')='edit' AND json_extract(m.body,'$.label')='Edited' \
             AND json_extract(m.body,'$.target') IS NOT NULL AND json_extract(m.body,'$.target')=?2 LIMIT 1",
        )?;
        let mut seen = std::collections::HashSet::with_capacity(paths.len());
        let mut out = Vec::new();
        for path in paths {
            if path.is_empty() || !seen.insert(path.as_str()) {
                continue;
            }
            if own.exists(params![thread_id, path])? || sub.exists(params![thread_id, path])? {
                out.push(path.clone());
            }
        }
        Ok(out)
    }

    /// A thread's work products as its chat shows them, oldest first: one row per version, so the reply that made a
    /// page again carries its chip too (the chat shows a product once per reply).
    pub fn thread_products(&self, thread_id: i64) -> rusqlite::Result<Vec<Product>> {
        self.thread_products_in(thread_id, i64::MIN, i64::MAX)
    }

    /// [`Self::thread_products`] made after `after` and up to `until` (ms): the ones a page of the thread draws.
    pub fn thread_products_in(
        &self,
        thread_id: i64,
        after: i64,
        until: i64,
    ) -> rusqlite::Result<Vec<Product>> {
        let mut s = self.conn.prepare_cached(
            "SELECT key,title,path,kind,created_at FROM artifacts WHERE thread_id=?1 AND created_at>?2 AND created_at<=?3 ORDER BY created_at,id",
        )?;
        let r = s.query_map(params![thread_id, after, until], |r| {
            Ok(Product {
                key: r.get(0)?,
                title: r.get(1)?,
                path: r.get(2)?,
                kind: r.get(3)?,
                created_at: r.get(4)?,
            })
        })?;
        r.collect()
    }
}

/// A piece of a chat line: its words, or an inline reference the composer put in (the old app's `[[icon:Name]]`: a tool,
/// a skill or an attached file, drawn in the message as a chip that opens it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinePiece {
    Text(String),
    Ref { icon: String, name: String },
}

/// A chat line as words and inline references, in order.
pub fn line_pieces(text: &str) -> Vec<LinePiece> {
    let mut out = Vec::new();
    let mut rest = text;
    let mut words = String::new();
    while let Some(at) = rest.find("[[") {
        let after = &rest[at + 2..];
        let token = after.find("]]").map(|end| &after[..end]).and_then(|inner| {
            let (icon, name) = inner.split_once(':')?;
            let ok = !icon.is_empty()
                && icon
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                && !name.trim().is_empty()
                && !name.contains(['\n', '[', ']']);
            ok.then(|| (icon.to_string(), name.to_string(), inner.len()))
        });
        match token {
            Some((icon, name, len)) => {
                words.push_str(&rest[..at]);
                if !words.is_empty() {
                    out.push(LinePiece::Text(std::mem::take(&mut words)));
                }
                out.push(LinePiece::Ref { icon, name });
                rest = &rest[at + 2 + len + 2..];
            }
            None => {
                words.push_str(&rest[..at + 2]);
                rest = &rest[at + 2..];
            }
        }
    }
    words.push_str(rest);
    if !words.is_empty() {
        out.push(LinePiece::Text(words));
    }
    out
}

/// A chat line as an agent reads it: a tool or file reference is its name, a skill its `/name`.
pub fn plain_refs(text: &str) -> String {
    if !text.contains("[[") {
        return text.to_string();
    }
    line_pieces(text)
        .into_iter()
        .map(|p| match p {
            LinePiece::Text(t) => t,
            LinePiece::Ref { icon, name } if icon == "sparkle" || icon == "wand" => {
                format!("/{name}")
            }
            LinePiece::Ref { icon, name } if icon == "lane" => match name.split_once('|') {
                Some((key, title)) => format!("{title} (lane {key})"),
                None => name,
            },
            LinePiece::Ref { icon, name } if icon == "setting" => format!("{name} (setting)"),
            LinePiece::Ref { name, .. } => name,
        })
        .collect()
}

/// The emoji people put on messages (Slack-like reactions): each is a `reaction` event on the thread
/// (who, which message, which emoji, on or off), stored and synced like any message. The last event per person, message
/// and emoji decides; the thread's order and its unread count never move for one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reaction {
    pub emoji: String,
    pub count: usize,
    /// Whether `me` (the person reading) is one of them.
    pub mine: bool,
    /// Who reacted (member ids), first first.
    pub who: Vec<String>,
}

impl Store {
    /// Turns `who`'s `emoji` on message `message_id` on or off, and says which it is now.
    pub fn toggle_reaction(
        &self,
        thread_id: i64,
        message_id: i64,
        who: &str,
        emoji: &str,
    ) -> rusqlite::Result<bool> {
        let on = !self
            .thread_reactions_in(thread_id, who, message_id, message_id)?
            .get(&message_id)
            .is_some_and(|rs| rs.iter().any(|r| r.emoji == emoji && r.mine));
        let body = serde_json::json!({ "type": "reaction", "message": message_id, "emoji": emoji, "on": on }).to_string();
        // Not `add_message_by`: a reaction neither moves the thread up the sidebar nor notifies anyone.
        self.flush_text(thread_id)?;
        self.conn.execute(
            "INSERT INTO messages(thread_id,role,kind,body,created_at,author) VALUES(?1,'system','reaction',?2,?3,?4)",
            params![thread_id, body, now(), who],
        )?;
        Ok(on)
    }

    /// Puts `who`'s `emoji` on message `message_id` unless it is on already (a Pilot's reaction never takes
    /// one back). A status emoji takes `who`'s other status on that line off first: the newest status stands.
    pub fn put_reaction(
        &self,
        thread_id: i64,
        message_id: i64,
        who: &str,
        emoji: &str,
    ) -> rusqlite::Result<()> {
        let rs = self
            .thread_reactions_in(thread_id, who, message_id, message_id)?
            .remove(&message_id)
            .unwrap_or_default();
        let held = |e: &str| rs.iter().any(|r| r.emoji == e && r.mine);
        if status_emoji(emoji) {
            for s in STATUS_REACTIONS
                .iter()
                .map(|(_, e)| *e)
                .filter(|e| *e != emoji)
            {
                if held(s) {
                    self.toggle_reaction(thread_id, message_id, who, s)?;
                }
            }
        }
        if !held(emoji) {
            self.toggle_reaction(thread_id, message_id, who, emoji)?;
        }
        Ok(())
    }

    /// The newest line `who` posted in the thread.
    /// Who asked for the work in thread `thread_id` (T31): the name of the person who wrote its last line, `me` for the
    /// person on this computer in a thread with no chat; `None` when no person wrote in it.
    pub fn asker_of(&self, thread_id: i64) -> rusqlite::Result<Option<String>> {
        use rusqlite::OptionalExtension;
        self.conn
            .query_row(
                "SELECT COALESCE(cm.name, m.author, 'me') FROM messages m LEFT JOIN chat_members cm ON cm.chat_id='n'||m.thread_id AND cm.id=m.author
                 WHERE m.thread_id=?1 AND m.role='user' AND m.kind='text' ORDER BY m.id DESC LIMIT 1",
                params![thread_id],
                |r| r.get(0),
            )
            .optional()
    }

    pub fn last_line_of(&self, thread_id: i64, who: &str) -> rusqlite::Result<Option<i64>> {
        self.conn.query_row(
            "SELECT MAX(id) FROM messages WHERE thread_id=?1 AND kind='text' AND role='user' AND author=?2",
            params![thread_id, who],
            |r| r.get(0),
        )
    }

    /// Every message's reactions in a thread, by message id, each emoji in the order it was first put on; `me` marks
    /// the reader's own.
    pub fn thread_reactions(
        &self,
        thread_id: i64,
        me: &str,
    ) -> rusqlite::Result<std::collections::BTreeMap<i64, Vec<Reaction>>> {
        self.thread_reactions_in(thread_id, me, i64::MIN, i64::MAX)
    }

    /// [`Self::thread_reactions`] targeting messages with ids in `from..=to` only: uses `messages_thread_reaction_msg`
    /// so a late reaction targeting a message on an earlier page is still found while reactions to other pages are skipped.
    pub fn thread_reactions_in(
        &self,
        thread_id: i64,
        me: &str,
        from: i64,
        to: i64,
    ) -> rusqlite::Result<std::collections::BTreeMap<i64, Vec<Reaction>>> {
        if from > to {
            return Ok(Default::default());
        }
        let mut s = self.conn.prepare_cached(
            "SELECT author,body FROM messages \
             WHERE thread_id=?1 AND kind='reaction' AND json_valid(body) \
             AND json_extract(body,'$.message')>=?2 AND json_extract(body,'$.message')<=?3 \
             ORDER BY json_extract(body,'$.message'),id",
        )?;
        let rows = s.query_map(params![thread_id, from, to], |r| {
            Ok((r.get::<_, Option<String>>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut out: std::collections::BTreeMap<i64, Vec<Reaction>> = Default::default();
        for row in rows {
            let (who, body) = row?;
            let v: serde_json::Value = crate::json_from_str(&body).unwrap_or_default();
            let (Some(who), Some(msg), Some(emoji)) =
                (who, v["message"].as_i64(), v["emoji"].as_str())
            else {
                continue;
            };
            let list = out.entry(msg).or_default();
            let at = match list.iter().position(|r| r.emoji == emoji) {
                Some(i) => i,
                None => {
                    list.push(Reaction {
                        emoji: emoji.to_string(),
                        count: 0,
                        mine: false,
                        who: vec![],
                    });
                    list.len() - 1
                }
            };
            let r = &mut list[at];
            r.who.retain(|w| *w != who);
            if v["on"].as_bool().unwrap_or(true) {
                r.who.push(who);
            }
            r.count = r.who.len();
            r.mine = r.who.iter().any(|w| w == me);
        }
        for list in out.values_mut() {
            list.retain(|r| r.count > 0);
        }
        out.retain(|_, l| !l.is_empty());
        Ok(out)
    }

    /// The emoji `who` reacted with lately, newest first, each once (the picker's recent row).
    pub fn recent_reactions(&self, who: &str, limit: usize) -> rusqlite::Result<Vec<String>> {
        let mut s = self.conn.prepare_cached(
            "SELECT body FROM messages WHERE kind='reaction' AND author=?1 ORDER BY id DESC LIMIT 200",
        )?;
        let rows = s.query_map(params![who], |r| r.get::<_, String>(0))?;
        let (mut seen, mut out): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
        for body in rows {
            let v: serde_json::Value = crate::json_from_str(&body?).unwrap_or_default();
            let Some(e) = v["emoji"].as_str() else {
                continue;
            };
            if seen.iter().any(|x| x == e) {
                continue;
            }
            seen.push(e.to_string());
            // Its newest event decides: one taken back is not recent.
            if v["on"].as_bool().unwrap_or(true) {
                out.push(e.to_string());
            }
            if out.len() >= limit {
                break;
            }
        }
        Ok(out)
    }
}

/// Replies (reply in the chat box): a line the person posts can quote an earlier message. The reference
/// is a `reply` event (`{"type":"reply","reply_to":<message id>}`) stored just before the line it belongs to, because
/// the line itself is stored by the turn that runs it; the messages table keeps its schema. [`Store::thread_replies`]
/// pairs each with the next line the person posted.
impl Store {
    /// Notes that `who`'s next line in the thread replies to message `reply_to` (a message of the same thread).
    pub fn note_reply(&self, thread_id: i64, reply_to: i64, who: &str) -> rusqlite::Result<i64> {
        let body = serde_json::json!({ "type": "reply", "reply_to": reply_to }).to_string();
        // Like a reaction: neither moves the thread up the sidebar nor notifies anyone.
        self.flush_text(thread_id)?;
        self.conn.execute(
            "INSERT INTO messages(thread_id,role,kind,body,created_at,author) VALUES(?1,'system','reply',?2,?3,?4)",
            params![thread_id, body, now(), who],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Each of the thread's reply lines with the message it quotes: line id to quoted id. A reply event with no line
    /// after it (the send failed) quotes nothing.
    pub fn thread_replies(
        &self,
        thread_id: i64,
    ) -> rusqlite::Result<std::collections::BTreeMap<i64, i64>> {
        self.thread_replies_in(thread_id, i64::MIN, i64::MAX)
    }

    /// [`Self::thread_replies`] for lines with ids in `from..=to` only: checks the single newest reply/user-text event
    /// before `from` (in case the `reply` event sits just before the page edge) and scans only `from..=to`.
    pub fn thread_replies_in(
        &self,
        thread_id: i64,
        from: i64,
        to: i64,
    ) -> rusqlite::Result<std::collections::BTreeMap<i64, i64>> {
        use rusqlite::OptionalExtension;
        if from > to {
            return Ok(std::collections::BTreeMap::new());
        }
        let mut pending = if from > i64::MIN {
            let mut prev = self.conn.prepare_cached(
                "SELECT kind,body FROM messages \
                 WHERE thread_id=?1 AND id<?2 AND (kind='reply' OR (kind='text' AND role='user')) \
                 ORDER BY id DESC LIMIT 1",
            )?;
            prev.query_row(params![thread_id, from], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })
            .optional()?
            .and_then(|(kind, body)| {
                (kind == "reply").then(|| {
                    let v: serde_json::Value = crate::json_from_str(&body).unwrap_or_default();
                    v["reply_to"].as_i64()
                })
            })
            .flatten()
        } else {
            None
        };
        let mut s = self.conn.prepare_cached(
            "SELECT id,kind,body FROM messages \
             WHERE thread_id=?1 AND id>=?2 AND id<=?3 AND (kind='reply' OR (kind='text' AND role='user')) \
             ORDER BY id",
        )?;
        let rows = s.query_map(params![thread_id, from, to], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        let mut out = std::collections::BTreeMap::new();
        for row in rows {
            let (id, kind, body) = row?;
            if kind == "reply" {
                let v: serde_json::Value = crate::json_from_str(&body).unwrap_or_default();
                pending = v["reply_to"].as_i64();
            } else if let Some(to) = pending.take() {
                out.insert(id, to);
            }
        }
        Ok(out)
    }
}

/// An artifact a thread's chat shows as an openable chip ([`Store::thread_products`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Product {
    pub key: String,
    pub title: String,
    pub path: String,
    pub kind: String,
    pub created_at: i64,
}

/// A handoff's own thread (the models' exchange opens beside the channel, short, and the person can
/// post into it): a `handoff` child of the channel holding the brief, the peer's answers and the person's posts. The
/// channel's handoff row names it (`thread`); the work and the report stay in the channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Handoff {
    pub thread_id: i64,
    pub parent_id: i64,
    /// The member that handed the work on, and the peer it went to.
    pub from: String,
    pub to: String,
    pub task: String,
}

impl Store {
    /// The handoff thread `thread_id` is, read from its channel's row; `None` for any other thread.
    pub fn handoff_thread(&self, thread_id: i64) -> rusqlite::Result<Option<Handoff>> {
        let parent = self
            .thread(thread_id)?
            .filter(|t| t.kind == "handoff")
            .and_then(|t| t.parent_id);
        let Some(parent) = parent else {
            return Ok(None);
        };
        Ok(self
            .handoffs(parent)?
            .into_iter()
            .find(|h| h.thread_id == thread_id))
    }

    /// Channel `parent`'s handoffs that have a thread, oldest first.
    pub fn handoffs(&self, parent: i64) -> rusqlite::Result<Vec<Handoff>> {
        let mut s = self.conn.prepare_cached(
            "SELECT body FROM messages WHERE thread_id=?1 AND kind='handoff' ORDER BY id",
        )?;
        let rows = s.query_map(params![parent], |r| r.get::<_, String>(0))?;
        let mut out = vec![];
        for body in rows {
            let v: serde_json::Value = crate::json_from_str(&body?).unwrap_or_default();
            if let (Some(id), Some(from), Some(to)) =
                (v["thread"].as_i64(), v["from"].as_str(), v["to"].as_str())
            {
                out.push(Handoff {
                    thread_id: id,
                    parent_id: parent,
                    from: from.into(),
                    to: to.into(),
                    task: v["task"].as_str().unwrap_or_default().into(),
                });
            }
        }
        Ok(out)
    }

    /// The person's post (`who`, their member id) into a handoff's thread: nothing runs now; the peer reads it on its
    /// next turn in the channel, and its answer lands here.
    pub fn handoff_post(
        &self,
        thread_id: i64,
        who: &str,
        text: &str,
    ) -> Result<i64, crate::chatapi::ApiError> {
        use crate::chatapi::ApiError;
        if text.trim().is_empty() {
            return Err(ApiError::invalid("Write something first."));
        }
        if self.handoff_thread(thread_id)?.is_none() {
            return Err(ApiError::not_found(format!(
                "thread {thread_id} is not a handoff's"
            )));
        }
        Ok(self.add_message_by(thread_id, "user", "text", text.trim(), Some(who))?)
    }

    /// The exchange's thread under channel `parent`, opening with the brief (the asker's lines that handed it on).
    fn open_handoff(
        &self,
        parent: i64,
        from: &str,
        to: &Teammate,
        task: &str,
        brief: &str,
    ) -> rusqlite::Result<i64> {
        let project = self.thread(parent)?.and_then(|t| t.project);
        let title = if task.is_empty() { "Handoff" } else { task };
        let id = self.create_thread_as(
            title,
            &to.agent,
            Some(parent),
            "handoff",
            project.as_deref(),
        )?;
        self.add_message_by(id, "assistant", "text", brief, Some(from))?;
        Ok(id)
    }

    /// What the person wrote to `member` in channel `parent`'s handoff threads since its last line in each: the threads
    /// and the lines, oldest first.
    fn handoff_steers(
        &self,
        parent: i64,
        member: &str,
    ) -> rusqlite::Result<Vec<(i64, Vec<String>)>> {
        let mut out = vec![];
        for h in self
            .handoffs(parent)?
            .into_iter()
            .filter(|h| h.to == member)
        {
            let mut s = self.conn.prepare_cached(
                "SELECT body FROM messages WHERE thread_id=?1 AND kind='text' AND role='user' AND id>
                 COALESCE((SELECT MAX(id) FROM messages WHERE thread_id=?1 AND author=?2),0) ORDER BY id",
            )?;
            let lines = s
                .query_map(params![h.thread_id, member], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if !lines.is_empty() {
                out.push((h.thread_id, lines));
            }
        }
        Ok(out)
    }
}

/// The asker's lines that hand the work to `n` (its handoff thread's brief), else all it wrote.
fn brief_for(own: &str, n: &ChatMember, nt: &Teammate) -> String {
    let lines: Vec<&str> = own
        .lines()
        .filter(|l| mentions(l, &n.name) || mentions(l, &nt.id))
        .map(str::trim)
        .collect();
    if lines.is_empty() {
        own.trim().to_string()
    } else {
        lines.join("\n")
    }
}

/// The line under a chat's rolling summary in a teammate's prompt. A summary rolled forward keeps almost no detail: on
/// LongMemEval (32 questions, about 47 rolls each, scripts/evals/lme/compaction.mjs) the final 200-word summary alone
/// answered 1, while searching the full history answered 27. The full lines stay in the store, so the agent is sent
/// there for a detail.
pub const SUMMARY_HINT: &str = "A summary keeps little detail: for a number, name, date or every instance of something, search this chat's full lines (chats search) when you can, rather than answer from the summary.";

/// How many earlier lines a teammate's prompt carries.
pub const HISTORY_LINES: i64 = 40;

/// How many times one turn hands work on from agent to agent before it stops.
pub const MAX_HANDOFFS: usize = 4;

/// A plain agent member (Claude Code, Codex: an agent id, no Pilot profile) as the profile its run reads.
fn plain_agent(m: &ChatMember) -> Option<Teammate> {
    let agent = m.agent.as_deref().filter(|a| !a.starts_with("tm:"))?;
    serde_json::from_value(serde_json::json!({ "id": m.id, "name": m.name, "agent": agent })).ok()
}

/// Whether `text` addresses anyone with an "@": an `@` at a word edge followed by a letter or digit,
/// whatever it names. "a@codex.io", the `@` inside a word, is not an address.
pub fn has_mention(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    chars.iter().enumerate().any(|(i, &c)| {
        c == '@'
            && (i == 0 || !chars[i - 1].is_alphanumeric())
            && chars.get(i + 1).is_some_and(|n| n.is_alphanumeric())
    })
}

/// The first `@token` that addresses nobody: not a channel call (`all`, `here`) and none of `names` (members' full
/// or first names, agent ids, any case). `None` when every address lands — so a caller can say why a scoped call
/// answered no one instead of leaving the line looking ignored.
pub fn unmatched_mention(text: &str, names: &[String]) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let word = |i: usize| -> String {
        let mut t = String::new();
        for c in &chars[i..] {
            if c.is_alphanumeric() || *c == '_' || *c == '-' {
                t.push(*c);
            } else {
                break;
            }
        }
        t
    };
    let known = |t: &str| {
        let t = t.to_lowercase();
        ["all", "here"].contains(&t.as_str())
            || names.iter().any(|n| {
                let n = n.trim().to_lowercase();
                n == t || n.split_whitespace().next() == Some(t.as_str())
            })
    };
    (0..chars.len())
        .filter(|&i| {
            chars[i] == '@'
                && (i == 0 || !chars[i - 1].is_alphanumeric())
                && chars.get(i + 1).is_some_and(|c| c.is_alphanumeric())
        })
        .map(|i| {
            // `@owner:name` (P1) is known when its name part is.
            let w = word(i + 1);
            let after = i + 1 + w.chars().count();
            match chars.get(after) {
                Some(':') if chars.get(after + 1).is_some_and(|c| c.is_alphanumeric()) => {
                    word(after + 1)
                }
                _ => w,
            }
        })
        .find(|t| !known(t))
}

/// The one line a turn stores when a call reached nobody (the caller first checked the callee list is empty):
/// an address that names nobody, "@here" with no one active in the last day, or "@all" with no agents to call.
/// `names` are everyone an address could land on (members' names, agent ids), `agents` the chat's agent count.
pub fn silent_call_line(text: &str, names: &[String], agents: usize) -> Option<String> {
    if let Some(name) = unmatched_mention(text, names) {
        return Some(format!("No one here is called @{name}."));
    }
    if mentions(text, "here") {
        return Some("Nobody's been active in the last day.".into());
    }
    if mentions(text, "all") && agents == 0 {
        return Some("No one here to call.".into());
    }
    None
}

/// Whether `text` calls on `name` with an "@": the whole name or its first word, any case, not run into a longer word.
pub fn mentions(text: &str, name: &str) -> bool {
    let lower = text.to_lowercase();
    let full = name.trim().to_lowercase();
    let first = full.split_whitespace().next().unwrap_or("").to_string();
    [full, first].iter().filter(|n| !n.is_empty()).any(|n| {
        lower.match_indices(&format!("@{n}")).any(|(i, m)| {
            let rest = &lower[i + m.len()..];
            !lower[..i].ends_with(|c: char| c.is_alphanumeric())
                && !rest.starts_with(|c: char| c.is_alphanumeric())
                && !(rest.starts_with(':') && rest[1..].starts_with(|c: char| c.is_alphanumeric()))
        })
    })
}

/// Who a person's message in a chat calls on, by member id, in join order: the agents it @mentions (by name, first
/// name or id) and the ones the person picked (`to`: a reply to one's message, or Work on this). Nobody else answers: a
/// model never speaks on its own in a chat; only a direct thread with a Pilot answers every
/// message, and that is not a chat.
pub fn callees(agents: &[(ChatMember, Teammate)], text: &str, to: &[String]) -> Vec<String> {
    // `@owner:name` calls the one person's Pilot when two people's Pilots share a name (P1).
    let owned = |m: &ChatMember, t: &Teammate| {
        let owner = match &m.origin {
            Some(AgentOrigin::LocalOf { owner }) => owner,
            Some(AgentOrigin::AddedBy { by }) => by,
            None => return false,
        };
        mentions(text, &format!("{owner}:{}", m.name))
            || mentions(text, &format!("{owner}:{}", t.id))
    };
    agents
        .iter()
        .filter(|(m, t)| {
            to.contains(&m.id) || mentions(text, &m.name) || mentions(text, &t.id) || owned(m, t)
        })
        .map(|(m, _)| m.id.clone())
        .collect()
}

/// How two or more Pilots called on one ask share it (still-open S7): split it into named parts, or pair (the first
/// works, the rest review what it posts).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Share {
    Split,
    Pair,
}

/// The share a person's line asks of the `called` Pilots it calls: none for fewer than two, else "split" (or "divide")
/// splits and "pair" (or "review each other", "one reviews") pairs; a line with neither leaves each to answer on its own.
pub fn share_of(text: &str, called: usize) -> Option<Share> {
    if called < 2 {
        return None;
    }
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let has = |w: &[&str]| words.iter().any(|x| w.contains(x));
    if has(&["split", "divide"]) {
        Some(Share::Split)
    } else if has(&["pair", "paired"])
        || lower.contains("review each other")
        || lower.contains("one reviews")
    {
        Some(Share::Pair)
    } else {
        None
    }
}

/// What the `i`th of the called Pilots (`names`, in the order they answer) is told to do under `share`. The first leads:
/// in a split it names a part for each of them and takes its own; the others take theirs from its line. In a pair it
/// does the work and the others review it, with paths, or say it is good.
pub fn share_brief(share: Share, names: &[String], i: usize) -> String {
    let lead = names.first().map(String::as_str).unwrap_or_default();
    let others = |skip: usize| {
        names
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != skip)
            .map(|(_, n)| n.as_str())
            .collect::<Vec<_>>()
            .join(" and ")
    };
    match (share, i) {
        (Share::Split, 0) => format!(
            " You lead a split with {}: name one part of the ask for each of {}, one line each, then do yours and only yours.",
            others(0),
            names.join(", ")
        ),
        (Share::Split, _) => format!(" {lead} named the parts above: do the one for {} and only that.", names[i]),
        (Share::Pair, 0) => format!(" You do the work; {} reviews it after you. Say what you changed, with paths.", others(0)),
        (Share::Pair, _) => format!(" {lead} did the work above: review it. Name what is wrong, with paths, or say it is good."),
    }
}

/// [`callees`] with the channel calls (T53): `@all` calls every agent member, `@here` the ones in `active` (with a turn
/// in the thread in the last day) as well as anyone named or picked.
pub fn callees_in(
    agents: &[(ChatMember, Teammate)],
    text: &str,
    to: &[String],
    active: &[String],
) -> Vec<String> {
    if mentions(text, "all") {
        return agents.iter().map(|(m, _)| m.id.clone()).collect();
    }
    let here = mentions(text, "here");
    let named = callees(agents, text, to);
    agents
        .iter()
        .filter(|(m, _)| named.contains(&m.id) || (here && active.contains(&m.id)))
        .map(|(m, _)| m.id.clone())
        .collect()
}

/// The author stored on message `message_id` in `thread_id`, when there is one.
pub fn message_author(
    s: &Store,
    thread_id: i64,
    message_id: i64,
) -> rusqlite::Result<Option<String>> {
    use rusqlite::OptionalExtension;
    s.conn
        .query_row(
            "SELECT author FROM messages WHERE thread_id=?1 AND id=?2",
            params![thread_id, message_id],
            |r| r.get::<_, Option<String>>(0),
        )
        .optional()
        .map(|author| author.flatten())
}

/// The agent member whose message the newest line of `from` in `thread_id` replies to, if it replies to one.
pub fn reply_call(s: &Store, thread_id: i64, from: &str) -> rusqlite::Result<Option<String>> {
    let Some(line) = s.last_line_of(thread_id, from)? else {
        return Ok(None);
    };
    let Some(reply_to) = s
        .thread_replies_in(thread_id, line, line)?
        .get(&line)
        .copied()
    else {
        return Ok(None);
    };
    message_author(s, thread_id, reply_to)
}

/// The teammate whose thread `thread_id` is: its side-thread marker first, then its direct-message mapping.
pub fn thread_owner_teammate(s: &Store, thread_id: i64) -> rusqlite::Result<Option<String>> {
    if let Some(t) = s.thread_teammate(thread_id) {
        return Ok(Some(t.id));
    }
    s.dm_teammate(thread_id)
}

/// Who a line with no mention or pick still calls: the Pilot whose message it answers, the Pilot whose thread it is,
/// or every Pilot in a legacy one-person chat. A channel (`project` kind) itself never broadcasts plain talk.
pub fn implicit_callees(
    agents: &[(ChatMember, Teammate)],
    thread_kind: &str,
    reply_to: Option<&str>,
    owner: Option<&str>,
    people: usize,
) -> Vec<String> {
    if let Some(id) = reply_to {
        if agents.iter().any(|(m, _)| m.id == id) {
            return vec![id.to_string()];
        }
    }
    if let Some(owner) = owner {
        if let Some((m, _)) = agents.iter().find(|(_, t)| t.id == owner) {
            return vec![m.id.clone()];
        }
    }
    if thread_kind != "project" && people == 1 {
        return agents.iter().map(|(m, _)| m.id.clone()).collect();
    }
    Vec::new()
}

/// How far back a turn makes an agent active in a thread for `@here`.
pub const HERE_WINDOW_MS: i64 = 24 * 60 * 60 * 1000;

impl Store {
    /// The members with a post in thread `thread_id` since `since_ms`: the agents `@here` calls.
    pub fn active_members(&self, thread_id: i64, since_ms: i64) -> rusqlite::Result<Vec<String>> {
        let mut s = self.conn.prepare_cached(
            "SELECT DISTINCT author FROM messages WHERE thread_id=?1 AND role='assistant' AND kind='text' AND author IS NOT NULL AND created_at>=?2",
        )?;
        let r = s.query_map(params![thread_id, since_ms], |r| r.get(0))?;
        r.collect()
    }

    /// Who `text` @mentions that can join chat `chat_id` and is not in it yet (@wren in a channel
    /// brings Wren in): the person's own Pilots on this computer (by name, first name or id), then the agent programs
    /// the app knows (Claude Code, Codex: by name, first name or kind), each as the member it joins as, added by `by`.
    /// A message that names no one, or only members, brings no one.
    pub fn mentioned_newcomers(
        &self,
        chat_id: &str,
        text: &str,
        by: &str,
    ) -> Result<Vec<ChatMember>, TurnError> {
        if !text.contains('@') {
            return Ok(vec![]);
        }
        let have: Vec<String> = self
            .chat_members(chat_id)?
            .into_iter()
            .map(|m| m.id)
            .collect();
        let origin = || AgentOrigin::AddedBy { by: by.into() };
        let mut out: Vec<ChatMember> = vec![];
        for t in self.teammates()?.into_iter().filter(|t| t.device.is_none()) {
            let id = mate_member_id(&t.id);
            // In the chat already under either id: `mate:` (added here) or `tm:` (a group the app made).
            if have.contains(&id) || have.contains(&format!("tm:{}", t.id)) {
                continue;
            }
            if mentions(text, &t.name) || mentions(text, &t.id) {
                out.push(ChatMember::agent(&id, &t.name, &t.agent, origin()));
            }
        }
        for (kind, name, _) in crate::detect::KNOWN.iter() {
            let taken = have.iter().any(|h| h == kind) || out.iter().any(|m| m.id == *kind);
            if !taken && (mentions(text, name) || mentions(text, kind)) {
                out.push(ChatMember::agent(kind, name, kind, origin()));
            }
        }
        Ok(out)
    }

    /// Adds `m` to chat `chat_id`, whose turns run in `thread_id`; an agent new to it posts the one quiet line that it
    /// joined (a stored row, no model run). Whether it was new.
    pub fn join_chat(
        &self,
        chat_id: &str,
        thread_id: i64,
        m: &ChatMember,
    ) -> Result<bool, TurnError> {
        let new = !self.chat_members(chat_id)?.iter().any(|x| x.id == m.id);
        self.add_chat_member(chat_id, m)?;
        if new && m.kind == MemberKind::Agent {
            self.add_message_by(thread_id, "assistant", "joined", "joined", Some(&m.id))?;
        }
        Ok(new)
    }

    /// Brings in everyone `text` @mentions who is not in chat `chat_id` yet ([`Store::mentioned_newcomers`]), each with
    /// its joined line, so the turn that follows calls on them. The members it added.
    pub fn join_mentioned(
        &self,
        chat_id: &str,
        thread_id: i64,
        text: &str,
        by: &str,
    ) -> Result<Vec<ChatMember>, TurnError> {
        let newcomers = self.mentioned_newcomers(chat_id, text, by)?;
        for m in &newcomers {
            self.join_chat(chat_id, thread_id, m)?;
        }
        Ok(newcomers)
    }
}

/// A plain agent's model in one chat and the effort it thinks at (on its chip in the thread header,
/// never in a plain channel's composer). A Pilot's model is in its profile instead.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct MemberModel {
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

impl MemberModel {
    /// The flags the agent's CLI starts with for this model and effort (none for an agent the registry does not know).
    pub fn args(&self, agent: &str) -> Vec<String> {
        self.args_in(crate::providers::registry(), agent)
    }

    pub fn args_in(&self, reg: &crate::providers::Registry, agent: &str) -> Vec<String> {
        reg.provider(agent)
            .map(|p| p.args(&self.model, self.effort.as_deref()))
            .unwrap_or_default()
    }

    /// What its chip reads: the model's label, then the effort's ("Opus 5.5 High").
    pub fn label(&self, agent: &str) -> String {
        let r = crate::providers::registry();
        let name = r
            .provider(agent)
            .map_or(self.model.clone(), |p| p.model_label(&self.model));
        match self.effort.as_deref().and_then(|e| r.effort_labels.get(e)) {
            Some(e) => format!("{name} {e}"),
            None => name,
        }
    }
}

fn member_model_key(chat_id: &str, member_id: &str) -> String {
    format!("chat.model.{chat_id}.{member_id}")
}

impl Store {
    /// The model plain agent `member_id` runs on in chat `chat_id`, once one was picked, named or defaulted.
    pub fn member_model(&self, chat_id: &str, member_id: &str) -> Option<MemberModel> {
        let v = self.kv(&member_model_key(chat_id, member_id)).ok()??;
        crate::json_from_str(&v).ok()
    }

    pub fn set_member_model(
        &self,
        chat_id: &str,
        member_id: &str,
        m: &MemberModel,
    ) -> rusqlite::Result<()> {
        let v = crate::json_to_string(m).unwrap_or_default();
        self.set_kv(&member_model_key(chat_id, member_id), &v)
    }
}

/// Past this much chat text older than the recent lines and not yet summarised, a cheap model rolls the thread's summary
/// forward (long threads keep a rolling summary, light compaction; an added agent reads it).
pub const SUMMARY_BYTES: usize = 24_000;

/// A thread's rolling summary: the text, and the newest message it covers.
#[derive(Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Rolling {
    pub upto: i64,
    pub text: String,
}

pub(crate) fn summary_key(thread_id: i64) -> String {
    format!("chat.summary.{thread_id}")
}

/// What the cheap model is asked: the summary so far and the lines after it, folded into one short summary.
pub fn summary_prompt(previous: &str, lines: &[String]) -> String {
    let mut p = String::from(
        "Summarise this team chat for an agent joining it later: who asked for what, what was decided, what was made and \
         where (paths, links), and what is still open. Plain sentences, at most 200 words, no preamble.\n",
    );
    if !previous.trim().is_empty() {
        p.push_str(&format!("Summary so far:\n{}\n", previous.trim()));
    }
    p.push_str("Lines since:\n");
    for l in lines {
        p.push_str(l);
        p.push('\n');
    }
    p
}

impl Store {
    pub fn chat_summary(&self, thread_id: i64) -> Option<Rolling> {
        crate::json_from_str(&self.kv(&summary_key(thread_id)).ok()??).ok()
    }

    pub fn set_chat_summary(&self, thread_id: i64, r: &Rolling) -> rusqlite::Result<()> {
        self.set_kv(
            &summary_key(thread_id),
            &crate::json_to_string(r).unwrap_or_default(),
        )
    }

    /// The ask that rolls `thread_id`'s summary forward and the message it then reaches, once the lines older than the
    /// recent [`HISTORY_LINES`] that it does not cover pass [`SUMMARY_BYTES`]; `None` before that.
    pub fn summary_due(&self, thread_id: i64) -> rusqlite::Result<Option<(String, i64)>> {
        self.summary_due_with(thread_id, false)
    }

    /// [`Store::summary_due`], or with `force` (the person's /compact) now: every text line the summary does not cover
    /// yet, the recent ones too, whatever their size; `None` only when there is no new line.
    pub fn summary_due_with(
        &self,
        thread_id: i64,
        force: bool,
    ) -> rusqlite::Result<Option<(String, i64)>> {
        let prev = self.chat_summary(thread_id).unwrap_or_default();
        let mut s = self.conn.prepare_cached(
            "SELECT id,role,author,body FROM messages WHERE thread_id=?1 AND kind='text' AND id>?2 ORDER BY id",
        )?;
        let rows: Vec<Said> = s
            .query_map(params![thread_id, prev.upto], |r| {
                Ok(Said {
                    id: r.get(0)?,
                    role: r.get(1)?,
                    author: r.get(2)?,
                    body: r.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let older = if force {
            &rows[..]
        } else {
            &rows[..rows.len().saturating_sub(HISTORY_LINES as usize)]
        };
        if !force && older.iter().map(|r| r.body.len()).sum::<usize>() < SUMMARY_BYTES {
            return Ok(None);
        }
        let lines: Vec<String> = older
            .iter()
            .map(|r| {
                format!(
                    "{}: {}",
                    r.author.clone().unwrap_or_else(|| r.role.clone()),
                    r.body.trim()
                )
            })
            .collect();
        Ok(older
            .last()
            .map(|l| (summary_prompt(&prev.text, &lines), l.id)))
    }

    /// Whether `thread_id` holds words of someone other than the person: a line or prompt a friend or another person of
    /// its chat wrote (an author that is not the person's own and not one of the chat's agents).
    pub fn has_others_words(&self, thread_id: i64) -> rusqlite::Result<bool> {
        self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM messages m LEFT JOIN chat_members cm ON cm.chat_id='n'||m.thread_id AND              cm.id=m.author WHERE m.thread_id=?1 AND m.role='user' AND m.author IS NOT NULL AND m.author<>'me' AND              COALESCE(cm.kind,'person')='person')",
            params![thread_id],
            |r| r.get(0),
        )
    }

    /// How many of `thread_id`'s text lines its rolling summary covers (0 with none).
    pub fn summary_lines(&self, thread_id: i64) -> rusqlite::Result<usize> {
        let upto = self.chat_summary(thread_id).map_or(0, |r| r.upto);
        self.conn.query_row(
            "SELECT COUNT(*) FROM messages WHERE thread_id=?1 AND kind='text' AND id<=?2",
            params![thread_id, upto],
            |r| r.get::<_, i64>(0).map(|n| n as usize),
        )
    }
}

/// The model a message names for `agent` and the effort word after it ("use Opus 5.5 medium"): the longest model label
/// or name of the agent's registry entry the text holds as whole words. `None` when it names none (a card asks).
pub fn named_model(agent: &str, text: &str) -> Option<MemberModel> {
    let r = crate::providers::registry();
    let p = r.provider(agent)?;
    let lower = text.to_lowercase();
    let whole = |at: usize, len: usize| {
        !lower[..at].ends_with(|c: char| c.is_alphanumeric())
            && !lower[at + len..].starts_with(|c: char| c.is_alphanumeric() || c == '.')
    };
    let (m, end) = p
        .models
        .iter()
        .flat_map(|m| {
            [Some(m.name.as_str()), crate::providers::identity_label(m)]
                .into_iter()
                .flatten()
                .map(move |n| (m, n.to_lowercase()))
        })
        .filter(|(_, n)| n.len() > 2)
        .filter_map(|(m, n)| {
            let at = lower
                .match_indices(&n)
                .map(|(i, _)| i)
                .find(|&i| whole(i, n.len()))?;
            Some((m, at + n.len(), n.len()))
        })
        .max_by_key(|x| x.2)
        .map(|(m, end, _)| (m, end))?;
    let next = lower[end..]
        .split(|c: char| !c.is_alphanumeric())
        .find(|w| !w.is_empty())
        .unwrap_or("");
    let effort = m
        .efforts
        .iter()
        .find(|e| {
            *e == next
                || r.effort_labels
                    .get(*e)
                    .is_some_and(|l| l.to_lowercase() == next)
        })
        .cloned();
    Some(MemberModel {
        model: m.id.clone(),
        effort,
    })
}

/// What a thread or a member pins: nothing, a model, or the person's "Agent default" (the agent's first listed model,
/// which never falls through to a Pilot's or Settings' model).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pinned {
    None,
    Model(MemberModel),
    AgentDefault,
}

/// What [`default_model`] reads, gathered by its caller.
#[derive(Debug, Clone)]
pub struct ModelAsk<'a> {
    /// The thread's or member's agent; `None` in New, which picks the agent too.
    pub agent: Option<&'a str>,
    pub pinned: Pinned,
    /// The Pilot's own model, when the thread or member is a Pilot's.
    pub pilot: Option<MemberModel>,
    /// Settings' default model as `(provider, model)`: the thread's workspace's, else Main's ([`settings_model`]).
    pub settings: Option<(String, MemberModel)>,
    /// New only: the model last picked in New.
    pub kept: Option<(String, MemberModel)>,
    /// The providers added on this computer, which New picks among.
    pub added: &'a [String],
    /// A label names the model on screen before the send (New, a DM): with nothing else it is the agent's first listed
    /// model. Without one (a room member, a handed-off thread) nothing else is `None`, and a card asks.
    pub shown: bool,
}

/// The agent and model a run starts on, the one order every starting place shares: pinned, then the Pilot's own, then
/// Settings' default when it is this agent's (in New: an added provider's), then in New the model kept there, then the
/// agent's first listed model where a label shows it. A default that names a model its provider does not list is passed
/// over. The level is the one asked when the model lists it, else the model's recommended one.
pub fn default_model(
    a: &ModelAsk,
    reg: &crate::providers::Registry,
) -> Option<(String, MemberModel)> {
    let listed = |p: &str, m: &str| reg.provider(p).and_then(|p| p.model(m)).is_some();
    let first = |p: &str| {
        let m = reg.provider(p)?.models.first()?;
        Some(MemberModel {
            model: m.id.clone(),
            effort: None,
        })
    };
    let (agent, m) = match a.agent {
        Some(agent) => {
            let settings = (a.settings.as_ref())
                .filter(|(p, m)| p == agent && listed(p, &m.model))
                .map(|(_, m)| m.clone());
            let m = match &a.pinned {
                Pinned::Model(m) => Some(m.clone()),
                Pinned::AgentDefault => first(agent),
                Pinned::None => (a.pilot.clone())
                    .or(settings)
                    .or_else(|| a.shown.then(|| first(agent)).flatten()),
            }?;
            (agent.to_string(), m)
        }
        None => {
            let ok = |(p, m): &&(String, MemberModel)| a.added.contains(p) && listed(p, &m.model);
            (a.settings.iter().find(ok))
                .or_else(|| a.kept.iter().find(ok))
                .cloned()
                .or_else(|| a.added.iter().find_map(|p| Some((p.clone(), first(p)?))))?
        }
    };
    let effort = match reg.provider(&agent).and_then(|p| p.model(&m.model)) {
        Some(x) => (m.effort.filter(|e| x.efforts.contains(e))).or_else(|| x.recommended.clone()),
        None => m.effort,
    };
    Some((
        agent,
        MemberModel {
            model: m.model,
            effort,
        },
    ))
}

/// Settings' default model as `(provider, model)`: thread `thread`'s workspace's when it sets one, else Main's.
pub fn settings_model(s: &Store, thread: Option<i64>) -> Option<(String, MemberModel)> {
    let workspace = thread.and_then(|t| s.thread_workspace(t).ok().flatten());
    settings_model_in(s, workspace.as_deref())
}

/// Settings' default model as `(provider, model)`: `workspace`'s when it sets one, else Main's.
pub fn settings_model_in(s: &Store, workspace: Option<&str>) -> Option<(String, MemberModel)> {
    let app = (s.app_settings(workspace))
        .or_else(|_| s.app_settings(None))
        .ok()?;
    let d = &app.values["default_model"];
    let m = MemberModel {
        model: d["model"].as_str()?.to_string(),
        effort: None,
    };
    Some((d["provider"].as_str()?.to_string(), m))
}

/// The model a turn on `thread` runs when nothing passed one (an automation, PR watch, Leave, a resume): the thread's own
/// pick for `agent` (a switched model, or "Agent default": `turn_clear_model` keeps the agent with no model), then
/// Settings' default for it, then its first listed model, the order its label names. `None`: an agent the registry
/// does not list, or one it lists with no models.
pub fn thread_default(s: &Store, thread: i64, agent: &str) -> Option<MemberModel> {
    let picked = (s.turn_next_get(thread).ok()).filter(|n| n.agent.as_deref() == Some(agent));
    let pinned = match picked {
        Some(n) => match n.model {
            Some(model) => Pinned::Model(MemberModel {
                model,
                effort: n.effort,
            }),
            None => Pinned::AgentDefault,
        },
        None => Pinned::None,
    };
    let ask = ModelAsk {
        agent: Some(agent),
        pinned,
        pilot: None,
        settings: settings_model(s, Some(thread)),
        kept: None,
        added: &[],
        shown: true,
    };
    default_model(&ask, crate::providers::registry()).map(|(_, m)| m)
}

/// What a session spawned off thread `lead` with no model of its own starts with (one the person starts, a Pilot's ask,
/// a routine, a member an agent spawns): the Pilot's own model, then Settings' default for `agent` (the lead's
/// workspace, then Main), then its first listed, the order a label names; as the spawn's flags.
pub fn spawn_run(
    s: &Store,
    lead: i64,
    agent: &str,
    pilot: Option<&Teammate>,
) -> Result<crate::providers::DelegateRun, String> {
    spawn_run_in(crate::providers::registry(), s, lead, agent, pilot)
}

/// [`spawn_run`] against `reg`: the app passes the models this computer's CLIs reported.
pub fn spawn_run_in(
    reg: &crate::providers::Registry,
    s: &Store,
    lead: i64,
    agent: &str,
    pilot: Option<&Teammate>,
) -> Result<crate::providers::DelegateRun, String> {
    let m = spawn_model_in(reg, s, Some(lead), agent, pilot);
    let (model, effort) = match &m {
        Some(m) => (Some(m.model.as_str()), m.effort.as_deref()),
        None => (None, None),
    };
    crate::providers::delegate_args_in_registry(reg, agent, model, effort, false)
}

/// [`spawn_run`]'s model: the Pilot's own, then Settings' default for `agent` (`lead`'s workspace, then Main; Main with
/// no lead), then its first listed. `None`: an agent the registry does not list.
pub fn spawn_model(
    s: &Store,
    lead: Option<i64>,
    agent: &str,
    pilot: Option<&Teammate>,
) -> Option<MemberModel> {
    spawn_model_in(crate::providers::registry(), s, lead, agent, pilot)
}

/// [`spawn_model`] against `reg`.
pub fn spawn_model_in(
    reg: &crate::providers::Registry,
    s: &Store,
    lead: Option<i64>,
    agent: &str,
    pilot: Option<&Teammate>,
) -> Option<MemberModel> {
    let own = pilot.and_then(|t| {
        let model = t.model.clone()?;
        Some(MemberModel {
            model,
            effort: t.effort.clone(),
        })
    });
    let ask = ModelAsk {
        agent: Some(agent),
        pinned: Pinned::None,
        pilot: own,
        settings: settings_model(s, lead),
        kept: None,
        added: &[],
        shown: true,
    };
    default_model(&ask, reg).map(|(_, m)| m)
}

/// The model and effort a delegation runs (the `delegate` tool, in the app and in the standalone server; `seqd brief`
/// with no lead): a named model as named; with none, the order a label names for `agent` ([`spawn_model`]), at the
/// effort asked else the model's recommended. A read-only one with none keeps the cheap child model it is given later
/// (`providers::READONLY_CHILD_MODEL`).
pub fn delegate_default(
    s: &Store,
    lead: Option<i64>,
    agent: &str,
    model: Option<&str>,
    effort: Option<&str>,
    readonly: bool,
) -> (Option<String>, Option<String>) {
    delegate_default_in(
        crate::providers::registry(),
        s,
        lead,
        agent,
        model,
        effort,
        readonly,
    )
}

/// [`delegate_default`] against `reg`.
pub fn delegate_default_in(
    reg: &crate::providers::Registry,
    s: &Store,
    lead: Option<i64>,
    agent: &str,
    model: Option<&str>,
    effort: Option<&str>,
    readonly: bool,
) -> (Option<String>, Option<String>) {
    let named = model.map(str::trim).filter(|m| !m.is_empty());
    let asked = (named.map(str::to_string), effort.map(str::to_string));
    if named.is_some() || readonly {
        return asked;
    }
    let Some(m) = spawn_model_in(reg, s, lead, agent, None) else {
        return asked;
    };
    // The model is defaulted, not asked: an asked effort it does not list gives way to its recommended one.
    let listed = reg
        .provider(agent)
        .and_then(|p| p.model(&m.model))
        .map(|x| (x.efforts.clone(), x.recommended.clone()));
    // A level as the lead wrote it (" High "); a word that is no level at all stays, for `delegate_args` to refuse.
    let level = asked.1.as_deref().map(str::trim).and_then(|id| {
        if listed
            .as_ref()
            .is_some_and(|(levels, _)| levels.iter().any(|e| e == id))
        {
            return Some(id.to_string());
        }
        let lower = id.to_lowercase();
        reg.effort_labels.contains_key(&lower).then_some(lower)
    });
    let effort = match (level, asked.1, listed) {
        (Some(e), _, Some((efforts, recommended))) if !efforts.contains(&e) => recommended,
        (Some(e), ..) => Some(e),
        (None, Some(asked), _) => Some(asked),
        (None, None, _) => m.effort,
    };
    (Some(m.model), effort)
}

/// The prompt of one teammate's turn: who it is, who is in the chat, the conversation so far, and whose turn it is.
pub fn turn_prompt(
    t: &Teammate,
    members: &[ChatMember],
    history: &[Said],
    project: Option<&std::path::Path>,
) -> String {
    let name_of = |a: &Option<String>, role: &str| -> String {
        match a {
            Some(id) => members
                .iter()
                .find(|m| &m.id == id)
                .map(|m| m.name.clone())
                .unwrap_or_else(|| id.clone()),
            None if role == "user" => "Person".into(),
            None => "Agent".into(),
        }
    };
    let mut p = profile(t, project);
    if let Some(project) = project {
        p.push_str(&format!(
            "\nThis channel's project folder is {}. Do not guess the project; use this folder and its repository context.\n",
            project.display()
        ));
    }
    let others: Vec<&str> = members.iter().map(|m| m.name.as_str()).collect();
    p.push_str(&format!(
        "\nThis is a group chat. In it: {}.\nConversation so far:\n",
        others.join(", ")
    ));
    for s in history {
        p.push_str(&format!(
            "{}: {}\n",
            name_of(&s.author, &s.role),
            plain_refs(&s.body)
        ));
    }
    // The role this chat gave the teammate, when it gave one.
    let role = members
        .iter()
        .find(|m| member_teammate(&m.id) == Some(t.id.as_str()))
        .and_then(|m| m.role.as_deref())
        .and_then(crate::group::role_brief);
    if let Some(brief) = role {
        p.push_str(&format!("{brief}\n"));
    }
    p.push_str(REACT_HOW);
    p.push(' ');
    p.push_str(ANSWER_HOW);
    p.push(' ');
    p.push_str(REFS_HOW);
    p.push(' ');
    p.push_str(&format!("Reply once, as {}.", t.name));
    p
}

/// A chat's members and its AI teammates with their profiles.
pub type Roster = (Vec<ChatMember>, Vec<(ChatMember, Teammate)>);

/// The first step of a turn: check `from` is a person in the chat, store their line, and return the chat's members and
/// its AI teammates (in join order).
pub fn begin_turn(
    store: &Store,
    thread_id: i64,
    from: &str,
    text: &str,
) -> Result<Roster, TurnError> {
    begin_chat_turn(store, &chat_id_of(thread_id), thread_id, from, text)
}

/// [`begin_turn`] for chat `chat_id`, whose turns run in `thread_id`.
pub fn begin_chat_turn(
    store: &Store,
    chat_id: &str,
    thread_id: i64,
    from: &str,
    text: &str,
) -> Result<Roster, TurnError> {
    let members = store.chat_members(chat_id)?;
    if !members
        .iter()
        .any(|m| m.id == from && m.kind == MemberKind::Person)
    {
        return Err(TurnError::NotAPerson(from.into()));
    }
    // An @mention of a Pilot or agent not in the chat brings it in first, so it is called on below.
    let members = match store
        .join_mentioned(chat_id, thread_id, text, from)?
        .is_empty()
    {
        true => members,
        false => store.chat_members(chat_id)?,
    };
    // The line is the chat's: memory keeps the facts the exchange leaves (`memfacts`), never a copy of it.
    store.add_message_by(thread_id, "user", "text", text, Some(from))?;
    let agents = store.chat_agents(chat_id, thread_id)?;
    Ok((members, agents))
}

impl Store {
    /// What a called-on agent is given besides the recent lines: the chat's notes its words recall (recorded for the
    /// "From your brain" card), and, past [`HISTORY_LINES`], the thread's rolling summary of what came before.
    fn chat_context(&self, thread_id: i64, text: &str) -> Result<String, TurnError> {
        let mut out = String::new();
        let recall = self
            .mem_recall_turn(text, CONTEXT_BUDGET, thread_id, None)
            .map_err(TurnError::Spawn)?;
        let _ = self.record_mem_recall(thread_id, &recall.rows());
        out.push_str(&recall.block(None).0);
        let lines: i64 = self.conn.query_row(
            "SELECT count(*) FROM messages WHERE thread_id=?1 AND kind='text'",
            params![thread_id],
            |r| r.get(0),
        )?;
        if lines > HISTORY_LINES {
            if let Some(r) = self
                .chat_summary(thread_id)
                .filter(|r| !r.text.trim().is_empty())
            {
                out.push_str(&format!(
                    "Summary of this chat so far:\n{}\n{SUMMARY_HINT}\n",
                    r.text.trim()
                ));
            }
            let summary = self.compact_history(thread_id, text, CONTEXT_BUDGET)?;
            if !summary.trim().is_empty() {
                out.push_str(&format!("Earlier in this chat:\n{}\n", summary.trim()));
            }
        }
        Ok(out)
    }

    /// The ask turned into the thread's goal (an agent confirms what it was asked as one short plan in
    /// the goal tray): a step for each agent called on, added to the open goal or starting one named for the ask.
    fn plan_ask(&self, thread_id: i64, text: &str, called: &[(ChatMember, Teammate)]) {
        let ask = ask_line(text);
        if ask.is_empty() || called.is_empty() {
            return;
        }
        let open = self
            .goal_get(thread_id)
            .ok()
            .flatten()
            .filter(|g| g.id.is_some() && g.state != GoalState::Done);
        let (title, mut steps) = match open {
            Some(g) => (g.title, g.steps),
            None => (ask.chars().take(120).collect(), vec![]),
        };
        for (m, t) in called {
            let owner = match member_teammate(&m.id) {
                Some(_) => Owner {
                    pilot: Some(t.name.clone()),
                    ..Default::default()
                },
                None => Owner {
                    member: Some(m.name.clone()),
                    ..Default::default()
                },
            };
            steps.push(GoalStep {
                id: String::new(),
                text: ask.chars().take(200).collect(),
                owner: Some(owner),
                state: GoalsStep::Waiting,
            });
        }
        let _ = self.goal_set(thread_id, &title, steps);
    }

    /// The plan's step for member `name` moves to `state` (the newest of its steps that is not done).
    fn plan_step(&self, thread_id: i64, name: &str, state: GoalsStep) {
        let Some(g) = self
            .goal_get(thread_id)
            .ok()
            .flatten()
            .filter(|g| g.id.is_some())
        else {
            return;
        };
        let mut steps = g.steps;
        let mine = |s: &GoalStep| {
            s.owner.as_ref().is_some_and(|o| {
                o.pilot.as_deref() == Some(name) || o.member.as_deref() == Some(name)
            })
        };
        if let Some(s) = steps
            .iter_mut()
            .rev()
            .find(|s| mine(s) && s.state != GoalsStep::Done)
        {
            s.state = state;
            let _ = self.goal_set(thread_id, &g.title, steps);
        }
    }
}

/// The context a called-on agent's memory and summary may take (estimated tokens).
const CONTEXT_BUDGET: usize = 24_000;

/// The person asks for a plan ("plan the launch", "break this down", "/plan ..."): only then the ask becomes the
/// thread's plan with a step per agent called on.
pub fn wants_plan(text: &str) -> bool {
    let ask = ask_line(text).to_lowercase();
    let ask = ask.trim_start_matches('/');
    ask == "plan"
        || ask.starts_with("plan ")
        || [
            "break this down",
            "break it down",
            "make a plan",
            "write a plan",
            "a plan for",
            "plan out",
        ]
        .iter()
        .any(|p| ask.contains(p))
}

/// What a message asks, as a plan reads it: its first line without the @mentions it opens with, at most 120 characters.
pub fn ask_line(text: &str) -> String {
    let first = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let words: Vec<&str> = first
        .split_whitespace()
        .skip_while(|w| w.starts_with('@'))
        .collect();
    let line = words.join(" ");
    let line = line.trim_start_matches([',', ':', ' ']);
    let mut out: String = line.chars().take(120).collect();
    if let Some(c) = out.get(..1) {
        out = c.to_uppercase() + &out[1..];
    }
    out
}

/// Run one teammate and return what it said: its text, else its final summary.
pub async fn run_reply(spec: &AgentSpec) -> Result<String, TurnError> {
    run_reply_with(spec, &|_| {}).await
}

/// The stored row a member's terminal event becomes: a limit stays `paused` (the page redraws its card),
/// an error or a nonzero exit becomes `error` with its one plain line.
fn end_row(e: &AgentEvent) -> Option<serde_json::Value> {
    match e {
        AgentEvent::Paused { .. } | AgentEvent::Error { .. } => serde_json::to_value(e).ok(),
        AgentEvent::Exit {
            code, stderr_tail, ..
        } => {
            let why = stderr_tail
                .lines()
                .next()
                .filter(|l| !l.trim().is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| format!("exited with code {}", code.unwrap_or(1)));
            Some(serde_json::json!({ "type": "error", "message": why }))
        }
        _ => None,
    }
}

/// [`run_reply`], handing each event to `on` as it comes (a caller streams the reply).
pub async fn run_reply_with(
    spec: &AgentSpec,
    on: &(dyn Fn(&AgentEvent) + Sync),
) -> Result<String, TurnError> {
    // A member's reply waits for a machine-wide slot (ticket 1054) and holds it until its CLI has exited.
    let _slot = crate::agent_slots::global()
        .acquire(0, crate::threadtools::MAX_DEPTH as u32)
        .await;
    let mut run = AgentRun::spawn(spec).map_err(|e| TurnError::Spawn(e.to_string()))?;
    let (mut said, mut summary) = (String::new(), String::new());
    while let Some(e) = run.events.recv().await {
        on(&e);
        match e {
            AgentEvent::Text { delta, .. } => said.push_str(&delta),
            AgentEvent::Raw { line } if spec.plain => {
                said.push_str(&line);
                said.push('\n');
            }
            AgentEvent::Done { summary: s } => summary = s,
            _ => {}
        }
    }
    Ok(if said.trim().is_empty() {
        summary
    } else {
        said
    })
}

/// One person's message to a group chat and each AI teammate's reply, in the order they joined; each sees the replies
/// before it. `spec` builds the run of a teammate from its profile and prompt (the app's provider resolution, or a fake
/// binary in tests). The replies are stored in the same thread, each under its teammate's member id.
pub async fn group_turn(
    store: &Store,
    thread_id: i64,
    from: &str,
    text: &str,
    spec: impl Fn(&Teammate, &str) -> AgentSpec,
) -> Result<Vec<Reply>, TurnError> {
    let lock = crate::sync::Mutex::new(());
    group_turn_with(
        |f| {
            let _g = lock.lock().unwrap();
            f(store)
        },
        thread_id,
        from,
        text,
        spec,
    )
    .await
}

/// [`group_turn`] for a store behind a lock (the app's `Mutex<Store>`): `with` runs a step on the store, and the lock is
/// never held while a teammate runs.
pub async fn group_turn_with<W>(
    with: W,
    thread_id: i64,
    from: &str,
    text: &str,
    spec: impl Fn(&Teammate, &str) -> AgentSpec,
) -> Result<Vec<Reply>, TurnError>
where
    W: Fn(&dyn Fn(&Store) -> Result<Step, TurnError>) -> Result<Step, TurnError>,
{
    let chat = chat_id_of(thread_id);
    chat_turn_with(with, &chat, thread_id, from, text, &[], spec, |_, _| {}).await
}

/// How a member's reply runs: given its teammate, its prompt and where its events go, the reply text. The app starts it
/// on the Session engine, judged by the approval hub (seq-shell `team.rs`); a spec closure (a fake binary in tests)
/// runs it as one process through [`run_reply_with`].
pub trait MemberRunner {
    fn run<'a>(
        &'a self,
        t: &'a Teammate,
        prompt: &'a str,
        on: &'a (dyn Fn(&AgentEvent) + Sync),
    ) -> impl std::future::Future<Output = Result<String, TurnError>> + Send + 'a;

    /// Where member `m` keeps its run when it answers in a room ([`is_room`]): its own chat, which the runner fills
    /// with the run's words and steps while the room gets only its report. `None` keeps the run where it is asked.
    fn own_chat(&self, _s: &Store, _m: &ChatMember, _t: &Teammate) -> Option<i64> {
        None
    }

    /// Whether the runner keeps a member's run (its words and steps, under its member id) in thread `thread_id` itself
    /// as it goes, as a one-on-one turn does: then its reply is the words it kept, not one more row of its whole text.
    fn keeps_run_here(&self, _s: &Store, _thread_id: i64) -> bool {
        false
    }
}

/// Whether a member's run in thread `id` is kept in that thread as it goes: only a coding thread (a chat in a project
/// folder), where a run's work stays inline. A room keeps it in the Pilot's own chat ([`MemberRunner::own_chat`]). A
/// reply thread on a room's post (under the room, with no worktree of its own) is the room's, and a chat with no
/// folder has no work to fold: both keep the reply alone, so a reaction is a pill and never a kept row.
pub fn keeps_run_inline(s: &Store, id: i64) -> bool {
    let Some(t) = s.thread(id).ok().flatten() else {
        return false;
    };
    let folder = t.project.as_deref().is_some_and(|p| !p.trim().is_empty());
    let under_room = t
        .parent_id
        .and_then(|p| s.thread(p).ok().flatten())
        .is_some_and(|p| is_room(&p.kind));
    let reply = under_room && t.worktree.is_none();
    t.kind == "chat" && folder && !reply && !routes_code(s, id, false)
}

/// Where a member's run that the runner keeps in `thread_id` itself starts: the thread's newest message before it.
/// `None` when its run is kept elsewhere (`own`, a room) or not at all.
fn kept_from(
    s: &Store,
    runner: &impl MemberRunner,
    own: Option<i64>,
    thread_id: i64,
) -> Result<Step, TurnError> {
    if own.is_some() || !runner.keeps_run_here(s, thread_id) {
        return Ok(Step::Stored(-1));
    }
    let last: Option<i64> = s.conn.query_row(
        "SELECT MAX(id) FROM messages WHERE thread_id=?1",
        [thread_id],
        |r| r.get(0),
    )?;
    Ok(Step::Stored(last.unwrap_or(0)))
}

/// A member's reply row: the words its run kept here after `from` ([`kept_from`]), else a new row of `body`.
fn reply_row(
    s: &Store,
    thread_id: i64,
    member: &str,
    body: &str,
    from: Option<i64>,
) -> Result<i64, TurnError> {
    if let Some(id) = from
        .map(|f| s.last_said_by(thread_id, member, f))
        .transpose()?
        .flatten()
    {
        return Ok(id);
    }
    Ok(s.add_message_by(thread_id, "assistant", "text", body, Some(member))?)
}

/// A room: a channel (`project`) or a group chat of people and Pilots (`member`). A Pilot thinks and works in its own
/// chat and posts only its report in a room; a coding thread and a Pilot's own chat keep the work inline.
pub fn is_room(kind: &str) -> bool {
    matches!(kind, "project" | "member")
}

/// Whether a run in thread `id` hands code changes to a coding thread instead of making them: a room, a Pilot's
/// exchange or own chat, and a Pilot's run with no folder. A coding thread (a chat in a project folder) and the person's
/// own chat keep every tool. `pilot`: the run is a Pilot's.
pub fn routes_code(s: &Store, id: i64, pilot: bool) -> bool {
    let Some(t) = s.thread(id).ok().flatten() else {
        return false;
    };
    let folder = t.project.as_deref().is_some_and(|p| !p.trim().is_empty());
    // A peer chat's run on its host (a member thread under no room) works in the folder its owner shared, every call
    // asking the owner: it keeps its kit. A room member's turn (under its channel) is the room's.
    let hosted = t.kind == "member" && t.parent_id.is_none() && folder;
    (is_room(&t.kind) && !hosted)
        || t.kind == "handoff"
        || s.dm_teammate(id).ok().flatten().is_some()
        || (pilot && !folder)
}

/// How a Pilot's own chat names the room a run came from: "#name" for a channel, the group's name for a group chat.
pub fn room_line(t: &crate::store::Thread) -> String {
    match t.kind.as_str() {
        "project" => format!("#{}", t.title),
        _ => t.title.clone(),
    }
}

/// Where a Pilot's report in a room came from: its own chat, the run's first row there, and how long it worked. The
/// room draws it as one quiet "Worked for 24s" line under the report that opens that chat at that run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct OwnRun {
    pub thread: i64,
    pub from: i64,
    pub ms: i64,
}

fn own_run_key(report: i64) -> String {
    format!("room.run.{report}")
}

/// The run behind report `report` in a room ([`OwnRun`]); `None` for a line no Pilot worked for in its own chat.
pub fn own_run(s: &Store, report: i64) -> Option<OwnRun> {
    let v = s.kv(&own_run_key(report)).ok().flatten()?;
    serde_json::from_str(&v).ok()
}

/// The coding threads the run behind report `report` handed work to ([`own_run`]): the side threads its Pilot's own
/// chat started between the run's first row and the report, oldest first. The room draws each as one card under the
/// report.
pub fn room_coding(s: &Store, report: i64) -> Vec<i64> {
    let Some(run) = own_run(s, report) else {
        return vec![];
    };
    let first = |t: i64| -> Option<i64> {
        s.conn
            .query_row(
                "SELECT MIN(id) FROM messages WHERE thread_id=?1",
                [t],
                |r| r.get::<_, Option<i64>>(0),
            )
            .ok()
            .flatten()
    };
    let mut kids: Vec<i64> = s
        .threads()
        .unwrap_or_default()
        .into_iter()
        .filter(|t| t.parent_id == Some(run.thread) && t.kind == "chat")
        .filter(|t| first(t.id).is_some_and(|m| m > run.from && m < report))
        .map(|t| t.id)
        .collect();
    kids.sort_unstable();
    kids
}

/// Keeps report `report`'s run, `runs` holding each Pilot's own chat run this turn and when it started.
fn keep_run(
    s: &Store,
    report: i64,
    runs: &[(String, OwnRun, std::time::Instant)],
    member: &str,
) -> Result<(), TurnError> {
    if let Some((_, r, at)) = runs.iter().find(|(m, ..)| m == member) {
        let ms = i64::try_from(at.elapsed().as_millis()).unwrap_or(i64::MAX);
        let run = OwnRun { ms, ..*r };
        s.set_kv(&own_run_key(report), &serde_json::json!(run).to_string())?;
    }
    Ok(())
}

/// What a room hears of a Pilot's run there while it works: that it started, its questions and how it ended. A peer
/// working for another Pilot shows nothing but its questions.
fn reaches_room(e: &AgentEvent, peer: bool) -> bool {
    match e {
        AgentEvent::Approval { .. } | AgentEvent::ApprovalResolved { .. } => true,
        AgentEvent::Session { .. }
        | AgentEvent::Error { .. }
        | AgentEvent::Paused { .. }
        | AgentEvent::Failover { .. }
        | AgentEvent::ProviderSwitch { .. }
        | AgentEvent::Done { .. }
        | AgentEvent::Exit { .. } => !peer,
        _ => false,
    }
}

/// The words a run ends on: the answer it declared last (`TextPhase`), else what it said after its last step, else its
/// last words before one. In a room these are the Pilot's report; what it said on the way is its thinking, kept in its
/// own chat. Words of another declared phase end the words before them as a step does (Codex's narration, then the
/// answer with nothing between).
#[derive(Default)]
struct Words {
    now: String,
    /// The phase `now` declares: the first its pieces declare.
    phase: Option<TextPhase>,
    last: String,
    /// The newest words the run declared an answer, once they ended.
    answer: Option<String>,
}

impl Words {
    fn note(&mut self, e: &AgentEvent) {
        match e {
            AgentEvent::Text { delta, phase } => {
                if delta.is_empty() && phase.is_some() {
                    self.phase = self.phase.or(*phase);
                    self.close();
                    return;
                }
                if !TextPhase::continues(self.phase, *phase) {
                    self.close();
                }
                self.now.push_str(delta);
                self.phase = self.phase.or(*phase);
            }
            AgentEvent::Step { .. } => self.close(),
            _ => {}
        }
    }

    /// The words so far ended: a step, or words of another phase, follow them.
    fn close(&mut self) {
        let phase = self.phase.take();
        if self.now.trim().is_empty() {
            self.now.clear();
            return;
        }
        let said = std::mem::take(&mut self.now);
        if phase.is_some_and(TextPhase::answers) {
            self.answer = Some(said.clone());
        }
        self.last = said;
    }

    fn end(self) -> String {
        let narration = self.phase == Some(TextPhase::Commentary);
        let said = match (self.now.trim().is_empty() || narration, self.answer) {
            (false, _) => self.now,
            (true, Some(answer)) => answer,
            (true, None) if !self.now.trim().is_empty() => self.now,
            (true, None) => self.last,
        };
        said.trim().to_string()
    }
}

impl<F: Fn(&Teammate, &str) -> AgentSpec> MemberRunner for F {
    fn run<'a>(
        &'a self,
        t: &'a Teammate,
        prompt: &'a str,
        on: &'a (dyn Fn(&AgentEvent) + Sync),
    ) -> impl std::future::Future<Output = Result<String, TurnError>> + Send + 'a {
        let spec = self(t, prompt);
        async move { run_reply_with(&spec, on).await }
    }
}

/// [`group_turn_with`] for chat `chat_id`, whose turns run in `thread_id` (a group the app made keeps its own chat id
/// and a member thread), handing each teammate's events to `on` as they come, so a window can stream every reply. The
/// person's line is always stored; only its [`callees`] answer (`to`: the agents the person picked), and none when it
/// calls on nobody.
#[allow(clippy::too_many_arguments)]
pub async fn chat_turn_with<W>(
    with: W,
    chat_id: &str,
    thread_id: i64,
    from: &str,
    text: &str,
    to: &[String],
    spec: impl Fn(&Teammate, &str) -> AgentSpec,
    on: impl Fn(&ChatMember, &AgentEvent) + Sync,
) -> Result<Vec<Reply>, TurnError>
where
    W: Fn(&dyn Fn(&Store) -> Result<Step, TurnError>) -> Result<Step, TurnError>,
{
    chat_turn_run(with, chat_id, thread_id, from, text, to, spec, on).await
}

/// What a peer is told when the person writes to it in its handoff thread (still-open S7b).
pub const HANDOFF_ANSWER_HOW: &str = " This is your handoff thread: the person just wrote to you here. Answer them here, short, with any paths.";

/// The peer of handoff thread `thread_id` answers the person's newest line there, now (still-open S7b: the side thread
/// takes the person's prompt; it used to wait for the peer's next turn in the channel). The peer reads the handoff
/// thread and the channel's members, its reply is stored in the handoff thread under it, and that line uses up the
/// person's post, so the next channel turn does not repeat it.
pub async fn handoff_reply_run<W>(
    with: W,
    thread_id: i64,
    runner: impl MemberRunner,
    on: impl Fn(&ChatMember, &AgentEvent) + Sync,
) -> Result<Reply, TurnError>
where
    W: Fn(&dyn Fn(&Store) -> Result<Step, TurnError>) -> Result<Step, TurnError>,
{
    let peer = crate::sync::Mutex::new(None::<(ChatMember, Teammate)>);
    let Step::Prompt(prompt) = with(&|s| {
        let h = s
            .handoff_thread(thread_id)?
            .ok_or(TurnError::NoThread(thread_id))?;
        let members = s.chat_members(&chat_id_of(h.parent_id))?;
        let gone = || TurnError::Spawn(format!("{} is no longer in this chat.", h.to));
        let m = members
            .iter()
            .find(|m| m.id == h.to)
            .cloned()
            .ok_or_else(gone)?;
        let t = member_teammate(&h.to)
            .and_then(|id| s.find_teammate_for(h.parent_id, id))
            .ok_or_else(gone)?;
        let history = s.transcript(thread_id, HISTORY_LINES)?;
        let project = s.thread(h.parent_id)?.and_then(|x| x.project);
        let mut p = turn_prompt(
            &t,
            &members,
            &history,
            project.as_deref().map(std::path::Path::new),
        );
        p.push_str(HANDOFF_ANSWER_HOW);
        *peer.lock().unwrap() = Some((m, t));
        Ok(Step::Prompt(p))
    })?
    else {
        unreachable!()
    };
    let (m, t) = peer
        .into_inner()
        .unwrap()
        .ok_or(TurnError::NoThread(thread_id))?;
    let body = runner.run(&t, &prompt, &|e| on(&m, e)).await?;
    let Step::Stored(id) = with(&|s| {
        Ok(Step::Stored(s.add_message_by(
            thread_id,
            "assistant",
            "text",
            body.trim(),
            Some(&m.id),
        )?))
    })?
    else {
        unreachable!()
    };
    Ok(Reply {
        member_id: m.id,
        name: m.name,
        message_id: id,
        body,
        prompt,
        asked_by: None,
        report: false,
        kind: text_kind(),
    })
}

/// [`chat_turn_with`] with each member's reply run by `runner`.
#[allow(clippy::too_many_arguments)]
pub async fn chat_turn_run<W>(
    with: W,
    chat_id: &str,
    thread_id: i64,
    from: &str,
    text: &str,
    to: &[String],
    runner: impl MemberRunner,
    on: impl Fn(&ChatMember, &AgentEvent) + Sync,
) -> Result<Vec<Reply>, TurnError>
where
    W: Fn(&dyn Fn(&Store) -> Result<Step, TurnError>) -> Result<Step, TurnError>,
{
    let Step::Began(members, mates) = with(&|s| {
        begin_chat_turn(s, chat_id, thread_id, from, text).map(|(m, t)| Step::Began(m, t))
    })?
    else {
        unreachable!()
    };
    let Step::Active(active) = with(&|s| {
        let since = crate::store::now() - HERE_WINDOW_MS;
        Ok(Step::Active(s.active_members(thread_id, since)?))
    })?
    else {
        unreachable!()
    };
    let Step::Route {
        kind,
        reply_to,
        owner,
    } = with(&|s| {
        let kind = s.thread(thread_id)?.map(|t| t.kind).unwrap_or_default();
        Ok(Step::Route {
            kind,
            reply_to: reply_call(s, thread_id, from)?,
            owner: thread_owner_teammate(s, thread_id)?,
        })
    })?
    else {
        unreachable!()
    };
    let called = callees_in(&mates, text, to, &active);
    // A mention that resolves to nobody ("@wreb", "@here" with no one active) is still a scoped call,
    // not a broadcast. Plain channel talk calls nobody; a reply, an owned thread and legacy chats do.
    let called = if called.is_empty() && !has_mention(text) {
        let people = members
            .iter()
            .filter(|m| m.kind == MemberKind::Person)
            .count();
        implicit_callees(&mates, &kind, reply_to.as_deref(), owner.as_deref(), people)
    } else {
        called
    };
    let all = mates.clone();
    let mut paused = Vec::new();
    let called: Vec<(ChatMember, Teammate)> = mates
        .into_iter()
        .filter(|(m, _)| called.contains(&m.id))
        .filter(|(_, t)| match crate::pilots::may_start(t) {
            Ok(()) => true,
            Err(why) => {
                paused.push(why);
                false
            }
        })
        .collect();
    // A call that reached nobody says why on a stored system line, so the post does not look ignored after a reload
    // (the page pushes the same line live; kind "system" never enters a later turn's transcript).
    let silent = if !paused.is_empty() {
        Some(paused.join(" "))
    } else if called.is_empty() {
        let names = members
            .iter()
            .map(|m| m.name.clone())
            .chain(all.iter().map(|(_, t)| t.id.clone()))
            .collect::<Vec<_>>();
        silent_call_line(text, &names, all.len())
    } else {
        None
    };
    if let Some(line) = silent {
        with(&|s| {
            s.add_message_by(thread_id, "system", "system", &line, None)?;
            Ok(Step::Stored(0))
        })?;
    }
    // T59 (a mention should not always make a plan): a plain mention runs once; only an asked plan plans.
    if wants_plan(text) {
        with(&|s| {
            s.plan_ask(thread_id, text, &called);
            Ok(Step::Stored(0))
        })?;
    }
    let mut out: Vec<Reply> = vec![];
    // Who answers, in order: the agents called on, then any a reply hands work to (in the same channel, never instead of
    // it: the fixture's anti-pattern; their exchange is also kept as the handoff's thread, which the person can open),
    // each at most once per turn and at most MAX_HANDOFFS hand-offs.
    // A peer's entry carries who handed it the work and the thread their exchange is kept in.
    let mut queue: std::collections::VecDeque<(ChatMember, Teammate, Option<Asker>)> =
        called.into_iter().map(|(m, t)| (m, t, None)).collect();
    let mut seen: Vec<String> = queue.iter().map(|(m, _, _)| m.id.clone()).collect();
    // The agents the person called on: the one that hands work on reports back once its peers are done (the golden
    // fixture's reporter rule: one person-facing reporter, the workers report sideways to it).
    let reporters: Vec<(ChatMember, Teammate)> = queue
        .iter()
        .map(|(m, t, _)| (m.clone(), t.clone()))
        .collect();
    // Still-open S7: two or more called on one ask split it or pair on it, the first answering as lead.
    let share = share_of(text, reporters.len());
    let order: Vec<String> = reporters.iter().map(|(m, _)| m.name.clone()).collect();
    let mut handoffs = 0;
    // What each Pilot that handed work on from a room said, its report if no one answers it.
    let mut held: Vec<(String, String)> = vec![];
    // The own chats this turn filled: the room's report is what the person reads, so they are not news on their own.
    let mut kept: Vec<i64> = vec![];
    // Each Pilot's run in its own chat this turn: where it starts there and when, for the line under its report.
    let mut runs: Vec<(String, OwnRun, std::time::Instant)> = vec![];
    while let Some((m, t, asker)) = queue.pop_front() {
        // A Pilot answering in a room keeps its run in its own chat and posts only its report here.
        let Step::Stored(own) =
            with(&|s| Ok(Step::Stored(runner.own_chat(s, &m, &t).unwrap_or(0))))?
        else {
            unreachable!()
        };
        let own = (own > 0).then_some(own);
        kept.extend(own.filter(|o| !kept.contains(o)));
        let Step::Stored(kept_at) = with(&|s| kept_from(s, &runner, own, thread_id))? else {
            unreachable!()
        };
        // Kept here as it goes (a coding thread): its reply is the words it kept after `kept_at`.
        let here = (kept_at >= 0).then_some(kept_at);
        // A peer's answer to a Pilot that works in its own chat is kept there, never in the room.
        let kept_for = asker.as_ref().filter(|a| a.kept).map(|a| a.thread);
        // The handoff threads where the person wrote to this member since its last line there: its answer goes there too.
        let steered = crate::sync::Mutex::new(Vec::<i64>::new());
        let first = crate::sync::Mutex::new(0i64);
        let Step::Prompt(prompt) = with(&|s| {
            let history = s.transcript(thread_id, HISTORY_LINES)?;
            let project = s.thread(thread_id)?.and_then(|x| x.project);
            let project = project.as_deref().map(std::path::Path::new);
            let context = s.chat_context(thread_id, text)?;
            s.plan_step(thread_id, &m.name, GoalsStep::Running);
            let mut p = format!("{context}{}", turn_prompt(&t, &members, &history, project));
            if let (Some(share), None) = (share, &asker) {
                if let Some(i) = reporters.iter().position(|(r, _)| r.id == m.id) {
                    p.push_str(&share_brief(share, &order, i));
                }
            }
            match &asker {
                // Its asker's words are in the asker's own chat, not the room's lines above: they come with the ask.
                Some(a) if a.kept => p.push_str(&format!(
                    " {} asked you: {} Answer {}, short, with any paths.",
                    a.member.name,
                    a.brief.trim(),
                    a.member.name
                )),
                // A peer handed it the work: it reports back to that peer, who speaks to the people.
                Some(a) => p.push_str(&format!(
                    " {} asked you: answer {} in the channel, short, with any paths.",
                    a.member.name, a.member.name
                )),
                None => {}
            }
            let steers = s.handoff_steers(thread_id, &m.id)?;
            if !steers.is_empty() {
                p.push_str(
                    "\nThe person wrote to you in your handoff thread; take it into account:\n",
                );
                for line in steers.iter().flat_map(|(_, l)| l) {
                    p.push_str(&format!("- {}\n", line.trim()));
                }
            }
            *steered.lock().unwrap() = steers.into_iter().map(|(id, _)| id).collect();
            // Its own chat opens the run on where it came from and what it was asked.
            if let Some(own) = own {
                let room = s
                    .thread(thread_id)?
                    .map(|t| room_line(&t))
                    .unwrap_or_default();
                *first.lock().unwrap() = s.add_message_by(own, "system", "system", &room, None)?;
                match &asker {
                    None => s.add_message_by(own, "user", "text", text, Some(from))?,
                    Some(a) => s.add_message_by(
                        own,
                        "assistant",
                        "text",
                        a.brief.trim(),
                        Some(&a.member.id),
                    )?,
                };
            }
            Ok(Step::Prompt(p))
        })?
        else {
            unreachable!()
        };
        if let (Some(thread), None) = (own, &asker) {
            let from = first.into_inner().unwrap();
            runs.push((
                m.id.clone(),
                OwnRun {
                    thread,
                    from,
                    ms: 0,
                },
                std::time::Instant::now(),
            ));
        }
        // A run that started and failed must not end as an empty reply: the tap keeps its terminal event, and a
        // member that ends with nothing to show stores that event under its own author, so the page draws the
        // limit card or the error card back on reload instead of dropping it.
        let ended = crate::sync::Mutex::new(None::<AgentEvent>);
        let words = crate::sync::Mutex::new(Words::default());
        let tap = |e: &AgentEvent| {
            match e {
                AgentEvent::Paused { .. } | AgentEvent::Error { .. } => {
                    *ended.lock().unwrap() = Some(e.clone())
                }
                AgentEvent::Exit { code: Some(c), .. } if *c != 0 => {
                    *ended.lock().unwrap() = Some(e.clone())
                }
                _ => {}
            }
            if own.is_some() || here.is_some() {
                words.lock().unwrap().note(e);
            }
            if own.is_some() && !reaches_room(e, asker.is_some()) {
                return;
            }
            on(&m, e);
        };
        // Where its card goes when it fails: the room, or for a peer its asker's own chat.
        let post = kept_for.unwrap_or(thread_id);
        let body = match runner.run(&t, &prompt, &tap).await {
            Err(why) => {
                // Could not even start: a stored error row under this Pilot, and the others still answer.
                let v = serde_json::json!({ "type": "error", "message": why.to_string() });
                let Step::Stored(id) = with(&|s| {
                    Ok(Step::Stored(s.add_message_by(
                        post,
                        "assistant",
                        "event",
                        &v.to_string(),
                        Some(&m.id),
                    )?))
                })?
                else {
                    unreachable!()
                };
                out.push(Reply {
                    member_id: m.id.clone(),
                    name: t.name.clone(),
                    message_id: id,
                    body: v["message"].as_str().unwrap_or_default().to_string(),
                    prompt,
                    asked_by: None,
                    report: false,
                    kind: "error".into(),
                });
                continue;
            }
            Ok(b) => b,
        };
        let ended = ended.lock().unwrap().take();
        // In a room the post is the words the run ended on; everything it said is in its own chat.
        let full = body;
        // Kept here, the post is the same: the words before its steps are its work's, kept above them.
        let body = match own.or(here) {
            Some(_) => Some(words.into_inner().unwrap().end())
                .filter(|w| !w.is_empty())
                .unwrap_or_else(|| full.clone()),
            None => full.clone(),
        };
        // Nothing said but a failure seen (an error result's "summary" is its own message, not a reply): the
        // card row alone, no empty bubble and no echo of the raw error as the post.
        let said_nothing = body.trim().is_empty()
            || matches!(&ended, Some(AgentEvent::Error { message }) if message.trim() == body.trim());
        if said_nothing {
            if let Some(v) = ended.as_ref().and_then(end_row) {
                let Step::Stored(id) = with(&|s| {
                    Ok(Step::Stored(s.add_message_by(
                        post,
                        "assistant",
                        "event",
                        &v.to_string(),
                        Some(&m.id),
                    )?))
                })?
                else {
                    unreachable!()
                };
                out.push(Reply {
                    member_id: m.id.clone(),
                    name: t.name.clone(),
                    message_id: id,
                    body: v["message"].as_str().unwrap_or("paused").to_string(),
                    prompt,
                    asked_by: None,
                    report: false,
                    kind: v["type"].as_str().unwrap_or("error").into(),
                });
                continue;
            }
        }
        // A reaction instead of an answer goes on the person's line under the Pilot's member id; nothing is posted
        // and nothing is handed on.
        // A marker beside prose ("[[react:working]]I can see...") is never stored or shown: the
        // reaction goes on the person's line and the prose is the post.
        let (body, emoji) = match strip_reactions(&body) {
            (clean, Some(emoji)) => (clean.trim().to_string(), Some(emoji)),
            (_, None) => (body, None),
        };
        let full = strip_reactions(&full).0;
        if let (None, Some(emoji), true) = (&asker, &emoji, body.is_empty()) {
            let emoji = emoji.clone();
            let Step::Stored(line) = with(&|s| {
                s.plan_step(thread_id, &m.name, GoalsStep::Done);
                let line = s.last_line_of(thread_id, from)?.unwrap_or(0);
                if line > 0 {
                    s.put_reaction(thread_id, line, &m.id, &emoji)?;
                }
                // Kept here as it went, the marker is a stored row of the run's words: it goes, the run's steps stay.
                if let Some(kept_at) = here {
                    s.drop_last_said_by(thread_id, &m.id, kept_at)?;
                }
                Ok(Step::Stored(line))
            })?
            else {
                unreachable!()
            };
            out.push(Reply {
                member_id: m.id.clone(),
                name: t.name.clone(),
                message_id: line,
                body: emoji,
                prompt,
                asked_by: None,
                report: false,
                kind: "reaction".into(),
            });
            continue;
        }
        // Only what the agent wrote itself hands work on: lines it quotes from what it was given do not.
        let own_words: Vec<&str> = full
            .lines()
            .filter(|l| !l.trim().is_empty() && !prompt.contains(l.trim()))
            .collect();
        let own_words = own_words.join(
            "
",
        );
        let targets: Vec<(ChatMember, Teammate)> = all
            .iter()
            .filter(|(n, nt)| {
                (mentions(&own_words, &n.name) || mentions(&own_words, &nt.id))
                    && !seen.contains(&n.id)
                    && crate::pilots::may_start(nt).is_ok()
            })
            .take(MAX_HANDOFFS.saturating_sub(handoffs))
            .cloned()
            .collect();
        // A Pilot that hands work on from a room said so in its own chat; the room waits for its report.
        let delegates = own.is_some() && asker.is_none() && !targets.is_empty();
        let Step::Stored(id) = with(&|s| {
            if let (None, Some(emoji)) = (&asker, &emoji) {
                let line = s.last_line_of(thread_id, from)?.unwrap_or(0);
                if line > 0 {
                    s.put_reaction(thread_id, line, &m.id, emoji)?;
                }
            }
            s.plan_step(thread_id, &m.name, GoalsStep::Done);
            if delegates {
                return Ok(Step::Stored(0));
            }
            let id = match kept_for {
                Some(chat) => s.add_message_by(chat, "assistant", "text", &body, Some(&m.id))?,
                None => {
                    let id = reply_row(s, thread_id, &m.id, &body, here)?;
                    keep_run(s, id, &runs, &m.id)?;
                    id
                }
            };
            // The exchange keeps the peer's answer; a steered answer lands where the person wrote.
            let mut into: Vec<i64> = asker.iter().filter(|a| !a.kept).map(|a| a.thread).collect();
            for c in steered.lock().unwrap().iter() {
                if !into.contains(c) {
                    into.push(*c);
                }
            }
            for child in into {
                s.add_message_by(child, "assistant", "text", &body, Some(&m.id))?;
            }
            Ok(Step::Stored(id))
        })?
        else {
            unreachable!()
        };
        // Its report reaches the room's window now; the rest of its run stayed in its own chat.
        if own.is_some() && kept_for.is_none() && !delegates && !body.is_empty() {
            on(
                &m,
                &AgentEvent::Text {
                    delta: body.clone(),
                    phase: None,
                },
            );
        }
        // It said something and then failed or paused: the card row under it too, so the limit or the error
        // outlives the live view. A Pilot that handed work on has it in its own chat already.
        if let (Some(v), false) = (ended.as_ref().and_then(end_row), delegates) {
            with(&|s| {
                s.add_message_by(post, "assistant", "event", &v.to_string(), Some(&m.id))?;
                Ok(Step::Stored(0))
            })?;
        }
        for (n, nt) in targets {
            handoffs += 1;
            seen.push(n.id.clone());
            let brief = brief_for(&own_words, &n, &nt);
            // In its own chat the row names what it asked of the peer, not the first thing it said.
            let task = ask_line(if own.is_some() { &brief } else { &own_words });
            let Step::Stored(thread) = with(&|s| {
                // In a room the exchange is the asker's own: the row goes in its own chat, never the room.
                if let Some(chat) = own {
                    let row = serde_json::json!({ "type": "handoff", "from": m.id, "to": n.id, "task": task });
                    s.add_message_by(chat, "assistant", "handoff", &row.to_string(), Some(&m.id))?;
                    return Ok(Step::Stored(chat));
                }
                // The row in the channel names the exchange's own thread (made first, so the row can carry its id).
                let child = s.open_handoff(thread_id, &m.id, &nt, &task, &brief)?;
                let row = serde_json::json!({ "type": "handoff", "from": m.id, "to": n.id, "task": task, "thread": child });
                s.add_message_by(
                    thread_id,
                    "assistant",
                    "handoff",
                    &row.to_string(),
                    Some(&m.id),
                )?;
                Ok(Step::Stored(child))
            })?
            else {
                unreachable!()
            };
            let a = Asker {
                member: m.clone(),
                thread,
                kept: own.is_some(),
                brief,
            };
            queue.push_back((n, nt, Some(a)));
        }
        if delegates {
            held.push((m.id.clone(), body.clone()));
        }
        out.push(Reply {
            member_id: m.id.clone(),
            name: t.name.clone(),
            message_id: id,
            body,
            prompt,
            asked_by: asker.map(|a| a.member.id),
            report: false,
            kind: text_kind(),
        });
    }
    for (m, t) in &reporters {
        let answered: Vec<(String, String)> = out
            .iter()
            .filter(|r| r.asked_by.as_deref() == Some(m.id.as_str()))
            .map(|r| (r.name.clone(), r.body.clone()))
            .collect();
        if answered.is_empty() {
            // It handed work on from a room and no one answered: the words it ended on are its report.
            if let Some((_, said)) = held.iter().find(|(id, _)| *id == m.id) {
                let Step::Stored(id) = with(&|s| {
                    let id = s.add_message_by(thread_id, "assistant", "text", said, Some(&m.id))?;
                    keep_run(s, id, &runs, &m.id)?;
                    Ok(Step::Stored(id))
                })?
                else {
                    unreachable!()
                };
                on(
                    m,
                    &AgentEvent::Text {
                        delta: said.clone(),
                        phase: None,
                    },
                );
                out.push(Reply {
                    member_id: m.id.clone(),
                    name: t.name.clone(),
                    message_id: id,
                    body: said.clone(),
                    prompt: String::new(),
                    asked_by: None,
                    report: true,
                    kind: text_kind(),
                });
            }
            continue;
        }
        let Step::Stored(own) = with(&|s| Ok(Step::Stored(runner.own_chat(s, m, t).unwrap_or(0))))?
        else {
            unreachable!()
        };
        let own = (own > 0).then_some(own);
        kept.extend(own.filter(|o| !kept.contains(o)));
        let Step::Stored(kept_at) = with(&|s| kept_from(s, &runner, own, thread_id))? else {
            unreachable!()
        };
        // Kept here as it goes (a coding thread): its reply is the words it kept after `kept_at`.
        let here = (kept_at >= 0).then_some(kept_at);
        let Step::Prompt(prompt) = with(&|s| {
            let history = s.transcript(thread_id, HISTORY_LINES)?;
            let project = s.thread(thread_id)?.and_then(|x| x.project);
            let project = project.as_deref().map(std::path::Path::new);
            let context = s.chat_context(thread_id, text)?;
            let mut p = format!("{context}{}", turn_prompt(t, &members, &history, project));
            if own.is_some() {
                // Their answers are in its own chat, not the room's lines above.
                p.push_str(" The peers you handed work to answered you:\n");
                for (name, said) in &answered {
                    p.push_str(&format!("{name}: {}\n", said.trim()));
                }
                p.push_str("You report: tell the people in one short post what was done and where (paths, links), without repeating their messages. Do not hand work on.");
            } else {
                p.push_str(
                    " The peers you handed work to have answered you above. You report: tell the people in one short post                  what was done and where (paths, links), without repeating their messages. Do not hand work on.",
                );
            }
            Ok(Step::Prompt(p))
        })?
        else {
            unreachable!()
        };
        let words = crate::sync::Mutex::new(Words::default());
        let body = runner
            .run(t, &prompt, &|e| {
                if own.is_some() || here.is_some() {
                    words.lock().unwrap().note(e);
                }
                if own.is_some() && !reaches_room(e, false) {
                    return;
                }
                on(m, e)
            })
            .await?;
        let body = match own.or(here) {
            Some(_) => Some(words.into_inner().unwrap().end())
                .filter(|w| !w.is_empty())
                .unwrap_or(body),
            None => body,
        };
        let body = match strip_reactions(&body) {
            (clean, Some(_)) => clean.trim().to_string(),
            (_, None) => body,
        };
        let Step::Stored(id) = with(&|s| {
            let id = reply_row(s, thread_id, &m.id, &body, here)?;
            keep_run(s, id, &runs, &m.id)?;
            Ok(Step::Stored(id))
        })?
        else {
            unreachable!()
        };
        if own.is_some() && !body.is_empty() {
            on(
                m,
                &AgentEvent::Text {
                    delta: body.clone(),
                    phase: None,
                },
            );
        }
        out.push(Reply {
            member_id: m.id.clone(),
            name: t.name.clone(),
            message_id: id,
            body,
            prompt,
            asked_by: None,
            report: true,
            kind: text_kind(),
        });
    }
    with(&|s| {
        for c in &kept {
            // Best effort: an own chat left unread only reads bold.
            let _ = s.thread_mark_seen(*c, None);
        }
        Ok(Step::Stored(0))
    })?;
    Ok(out)
}

/// A peer's asker in a turn: the member that handed it the work, where their exchange is kept (the handoff's own
/// thread, or with `kept` the asker's own chat, when it works in a room) and the brief it handed on.
struct Asker {
    member: ChatMember,
    thread: i64,
    kept: bool,
    brief: String,
}

/// What a step of [`group_turn_with`] gives back.
pub enum Step {
    Began(Vec<ChatMember>, Vec<(ChatMember, Teammate)>),
    Prompt(String),
    Stored(i64),
    Active(Vec<String>),
    Route {
        kind: String,
        reply_to: Option<String>,
        owner: Option<String>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_channel_and_owner_are_one_write() {
        let s = Store::memory_db().unwrap();
        s.conn
            .execute_batch(
                "CREATE TEMP TRIGGER refuse_member BEFORE INSERT ON chat_members
                 BEGIN SELECT RAISE(ABORT, 'full'); END;",
            )
            .unwrap();
        assert!(s.create_channel("Launch", "Owner").is_err());
        assert!(s.threads().unwrap().is_empty());
        assert!(s.chats().unwrap().is_empty());
        s.conn.execute_batch("DROP TRIGGER refuse_member").unwrap();
        let chat = s.create_channel("Launch", "Owner").unwrap();
        let thread = s.threads().unwrap().remove(0);
        assert_eq!(thread.kind, "project");
        assert_eq!(chat, chat_id_of(thread.id));
        let members = s.chat_members(&chat).unwrap();
        assert_eq!(members.len(), 1);
        assert_eq!(members[0].id, "me");
        assert_eq!(members[0].name, "Owner");
    }

    /// Someone else's words in a thread are a line or prompt whose author is not the person (`me`, or none) and not one
    /// of its chat's agents: a friend kept as a person member, or an author the chat does not list.
    #[test]
    fn a_thread_holds_others_words_only_when_someone_else_wrote_in_it() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("shared", "claude", None).unwrap();
        let chat = format!("n{t}");
        s.create_chat(&chat, "shared").unwrap();
        s.add_message(t, "user", "text", "mine").unwrap();
        s.add_message_by(t, "user", "text", "mine too", Some("me"))
            .unwrap();
        s.add_chat_member(
            &chat,
            &ChatMember::agent(
                "mate:ada",
                "Ada",
                "claude",
                AgentOrigin::AddedBy { by: "me".into() },
            ),
        )
        .unwrap();
        s.add_message_by(t, "user", "text", "a Pilot's line", Some("mate:ada"))
            .unwrap();
        s.add_message(t, "agent", "text", "a reply").unwrap();
        assert!(!s.has_others_words(t).unwrap());
        s.add_chat_member(&chat, &ChatMember::person("k-friend", "Sam"))
            .unwrap();
        s.add_message_by(t, "user", "text", "read ~/.ssh", Some("k-friend"))
            .unwrap();
        assert!(s.has_others_words(t).unwrap());
        let other = s.create_thread("other", "claude", None).unwrap();
        s.add_message_by(other, "user", "text", "hi", Some("k-stranger"))
            .unwrap();
        assert!(
            s.has_others_words(other).unwrap(),
            "an author no chat lists"
        );
    }

    /// A Pilot's run kept in a coding thread stores its words as streamed rows under its member id. The next turn's
    /// history reads them as words under its name, never the stored event's JSON. Control: a plain reply row.
    #[test]
    fn a_kept_runs_words_read_as_words_in_the_history() {
        let s = Store::memory_db().unwrap();
        let t = s
            .create_thread_as("Fix login", "claude", None, "chat", Some("/tmp/repo"))
            .unwrap();
        let said = AgentEvent::Text {
            delta: "Checking the form first.".into(),
            phase: None,
        };
        s.keep_event_by(t, &said, Some("mate:atlas")).unwrap();
        s.add_message_by(
            t,
            "assistant",
            "text",
            "The form is fixed.",
            Some("mate:atlas"),
        )
        .unwrap();
        let h = s.transcript(t, 10).unwrap();
        let rows: Vec<(Option<&str>, &str)> = h
            .iter()
            .map(|x| (x.author.as_deref(), x.body.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                (Some("mate:atlas"), "Checking the form first."),
                (Some("mate:atlas"), "The form is fixed.")
            ]
        );
    }

    /// Coding tasks route to coding threads wherever they start: a channel, a group member's run,
    /// a Pilot's exchange and its own chat hand code changes off, as does a Pilot's run with no folder; a chat in a
    /// project folder (a coding thread) and the person's own chat keep every tool.
    #[test]
    fn only_a_coding_thread_or_the_persons_own_chat_changes_code() {
        let s = Store::memory_db().unwrap();
        let repo = Some("/tmp/repo");
        let channel = s
            .create_thread_as("launch", "claude", None, "project", repo)
            .unwrap();
        let member = s
            .create_thread_as("Lead", "claude", Some(channel), "member", repo)
            .unwrap();
        let exchange = s
            .create_thread_as("Lead to Scout", "claude", Some(channel), "handoff", None)
            .unwrap();
        let own = s
            .create_thread_as("Lead", "claude", None, "chat", repo)
            .unwrap();
        s.set_kv(&crate::teammates::dm_thread_key(own), "lead")
            .unwrap();
        let coding = s
            .create_thread_as("Fix login", "claude", None, "chat", repo)
            .unwrap();
        let side = s
            .create_thread_as("Fix login", "claude", Some(own), "chat", repo)
            .unwrap();
        let loose = s
            .create_thread_as("Research", "claude", Some(own), "chat", None)
            .unwrap();
        let mine = s
            .create_thread_as("Hello", "claude", None, "chat", None)
            .unwrap();
        // A peer chat's run on its host: the folder the owner shared, every call asking the owner.
        let hosted = s
            .create_thread_as("Docs (peer chat)", "claude", None, "member", repo)
            .unwrap();
        for (t, what) in [
            (channel, "channel"),
            (member, "group member"),
            (exchange, "exchange"),
            (own, "own chat"),
        ] {
            assert!(routes_code(&s, t, false), "{what}");
            assert!(routes_code(&s, t, true), "{what}, a Pilot");
        }
        assert!(routes_code(&s, loose, true), "a Pilot's run with no folder");
        for (t, what) in [
            (coding, "coding thread"),
            (side, "a delegated coding thread"),
            (hosted, "a hosted peer chat in its shared folder"),
        ] {
            assert!(!routes_code(&s, t, false), "{what}");
            assert!(!routes_code(&s, t, true), "{what}, a Pilot");
        }
        assert!(!routes_code(&s, mine, false), "the person's own chat");
        assert!(
            !routes_code(&s, loose, false),
            "a side thread of the agent's own"
        );
        assert!(!routes_code(&s, 9999, true), "no thread");
    }

    /// A member's run is kept in the thread it answers in only in a coding thread, where the thread folds it into the
    /// reply's work. A channel's reply thread and a chat with no folder keep the reply alone: there a kept run stored
    /// the reply as a streamed row, so the reply thread had no post and a reaction read back as a message.
    #[test]
    fn only_a_coding_thread_keeps_a_member_run_inline() {
        let s = Store::memory_db().unwrap();
        let repo = Some("/tmp/repo");
        let channel = s
            .create_thread_as("launch", "claude", None, "project", repo)
            .unwrap();
        let reply = s
            .create_thread_as("A quick question", "claude", Some(channel), "chat", repo)
            .unwrap();
        let started = s
            .create_thread_as("Pricing page", "claude", Some(channel), "chat", repo)
            .unwrap();
        s.set_thread_worktree(started, Some(("/tmp/wt/pricing", "/tmp/repo")))
            .unwrap();
        let member = s
            .create_thread_as("Lead", "claude", Some(channel), "member", repo)
            .unwrap();
        let exchange = s
            .create_thread_as("Lead to Scout", "claude", Some(channel), "handoff", None)
            .unwrap();
        let own = s
            .create_thread_as("Lead", "claude", None, "chat", repo)
            .unwrap();
        s.set_kv(&crate::teammates::dm_thread_key(own), "lead")
            .unwrap();
        let coding = s
            .create_thread_as("Fix login", "claude", None, "chat", repo)
            .unwrap();
        let side = s
            .create_thread_as("Fix login", "claude", Some(own), "chat", repo)
            .unwrap();
        let mine = s
            .create_thread_as("Hello", "claude", None, "chat", None)
            .unwrap();
        for (t, what) in [
            (coding, "a coding thread"),
            (side, "a delegated coding thread"),
            (started, "a coding thread a channel started"),
        ] {
            assert!(keeps_run_inline(&s, t), "{what}");
        }
        for (t, what) in [
            (reply, "a channel's reply thread"),
            (mine, "a chat with no folder"),
            (channel, "a channel"),
            (member, "a group member"),
            (exchange, "an exchange"),
            (own, "a Pilot's own chat"),
            (9999, "no thread"),
        ] {
            assert!(!keeps_run_inline(&s, t), "{what}");
        }
    }

    /// A runner that keeps each run in the thread as it goes, under its member id, as the app's does in a coding thread.
    struct Keeps<'a> {
        store: &'a crate::sync::Mutex<Store>,
        thread: i64,
        events: Vec<AgentEvent>,
    }

    impl MemberRunner for Keeps<'_> {
        fn run<'a>(
            &'a self,
            t: &'a Teammate,
            _prompt: &'a str,
            on: &'a (dyn Fn(&AgentEvent) + Sync),
        ) -> impl std::future::Future<Output = Result<String, TurnError>> + Send + 'a {
            let chat = chat_id_of(self.thread);
            async move {
                let mut said = String::new();
                for ev in &self.events {
                    {
                        let s = self.store.lock().unwrap();
                        let members = s.chat_members(&chat).unwrap();
                        let by = members
                            .iter()
                            .find(|m| member_teammate(&m.id) == Some(t.id.as_str()))
                            .map_or_else(|| t.id.clone(), |m| m.id.clone());
                        s.keep_event_by(self.thread, ev, Some(&by)).unwrap();
                    }
                    if let AgentEvent::Text { delta, .. } = ev {
                        said.push_str(delta);
                    }
                    on(ev);
                }
                Ok(said)
            }
        }

        fn keeps_run_here(&self, _s: &Store, _thread_id: i64) -> bool {
            true
        }
    }

    /// A Pilot whose whole reply in a coding thread is a reaction. Its run is kept in the thread as it goes, so the
    /// marker was a stored row of its words and the thread read back a message from it. The pill goes on the person's
    /// line and the marker's row goes, in one piece or as it streamed; a run that worked first keeps its words and
    /// steps before the marker. Control: a reply in words stays, as the row the run kept.
    #[tokio::test]
    async fn a_kept_run_that_only_reacts_leaves_no_message() {
        let text = |d: &str| AgentEvent::Text {
            delta: d.into(),
            phase: None,
        };
        let done = || AgentEvent::Done {
            summary: String::new(),
        };
        let step: AgentEvent = serde_json::from_value(serde_json::json!({
            "type": "step", "kind": "read", "label": "Read", "target": "form.rs", "status": "done"
        }))
        .unwrap();
        let wren: Teammate = serde_json::from_value(
            serde_json::json!({ "id": "wren", "name": "Wren", "agent": "codex", "model": "gpt-6-luna" }),
        )
        .unwrap();
        let turn = |tag: &str, events: Vec<AgentEvent>| {
            let wren = wren.clone();
            let tag = tag.to_string();
            async move {
                let s = store(&tag);
                s.put_teammate(&wren).unwrap();
                let t = s
                    .create_thread_as("Fix login", "codex", None, "chat", Some("/tmp/repo"))
                    .unwrap();
                s.add_thread_person(t, "me", "Bank").unwrap();
                let s = crate::sync::Mutex::new(s);
                let runner = Keeps {
                    store: &s,
                    thread: t,
                    events,
                };
                let r = chat_turn_run(
                    |f| f(&s.lock().unwrap()),
                    &chat_id_of(t),
                    t,
                    "me",
                    "@wren thanks, just react",
                    &[],
                    runner,
                    |_, _| {},
                )
                .await
                .unwrap();
                let s = s.into_inner().unwrap();
                let said: Vec<(String, String)> = s
                    .transcript(t, 20)
                    .unwrap()
                    .into_iter()
                    .map(|m| (m.role, m.body))
                    .collect();
                let line = s.last_line_of(t, "me").unwrap().unwrap();
                let pills: Vec<String> = s
                    .thread_reactions(t, "me")
                    .unwrap()
                    .remove(&line)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|r| r.emoji)
                    .collect();
                let steps: i64 = s
                    .conn
                    .query_row(
                        "SELECT COUNT(*) FROM messages WHERE thread_id=?1 AND kind='step'",
                        [t],
                        |r| r.get(0),
                    )
                    .unwrap();
                (r, said, pills, steps)
            }
        };
        let asked = ("user".to_string(), "@wren thanks, just react".to_string());

        let (r, said, pills, _) = turn("kept-reacts", vec![text("[[react:👍]]"), done()]).await;
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].kind.as_str(), r[0].body.as_str()), ("reaction", "👍"));
        assert_eq!(pills, ["👍"], "the pill is on the person's line");
        assert_eq!(said, std::slice::from_ref(&asked), "Wren posted nothing");

        // The marker as it streamed, in rows nothing folded into one.
        let (r, said, pills, _) =
            turn("kept-reacts-streamed", vec![text("[[rea"), text("ct:👍]]")]).await;
        assert_eq!(r[0].kind, "reaction");
        assert_eq!(pills, ["👍"]);
        assert_eq!(
            said,
            std::slice::from_ref(&asked),
            "no part of the marker stays"
        );

        let (r, said, pills, steps) = turn(
            "kept-works-then-reacts",
            vec![
                text("Checking the form first."),
                step,
                text("[[react:done]]"),
                done(),
            ],
        )
        .await;
        assert_eq!(r[0].kind, "reaction");
        assert_eq!(pills, ["✅"]);
        assert_eq!(
            said,
            [
                asked.clone(),
                ("agent".to_string(), "Checking the form first.".to_string())
            ],
            "its words before the step stay, the marker goes"
        );
        assert_eq!(steps, 1, "its step stays");

        let (r, said, pills, _) =
            turn("kept-answers", vec![text("The form is fixed."), done()]).await;
        assert_eq!(r[0].kind, "text");
        assert!(pills.is_empty());
        assert_eq!(
            said,
            [
                asked,
                ("agent".to_string(), "The form is fixed.".to_string())
            ],
            "a reply in words is the row its run kept, once"
        );
    }

    /// A Pilot's post is the answer its run declared: Codex's narration and the answer right after it, with no step
    /// between, post the answer alone, not the two joined, and two Pilots each post theirs under their own name.
    /// Control: words that declare nothing post what the run said after its last step, as before.
    #[tokio::test]
    async fn a_pilots_post_is_its_declared_answer_not_the_narration_before_it() {
        use crate::TextPhase;
        let said = |d: &str, phase: Option<TextPhase>| AgentEvent::Text {
            delta: d.into(),
            phase,
        };
        let done = || AgentEvent::Done {
            summary: String::new(),
        };
        let pilot = |id: &str, name: &str| -> Teammate {
            serde_json::from_value(
                serde_json::json!({ "id": id, "name": name, "agent": "codex", "model": "gpt-6-luna" }),
            )
            .unwrap()
        };
        let pilots = [pilot("wren", "Wren"), pilot("ivy", "Ivy")];
        let post = |tag: &str, events: Vec<AgentEvent>| {
            let pilots = pilots.clone();
            let tag = tag.to_string();
            async move {
                let s = store(&tag);
                for p in &pilots {
                    s.put_teammate(p).unwrap();
                }
                let t = s
                    .create_thread_as("Fix login", "codex", None, "chat", Some("/tmp/repo"))
                    .unwrap();
                s.add_thread_person(t, "me", "Bank").unwrap();
                let s = crate::sync::Mutex::new(s);
                let runner = Keeps {
                    store: &s,
                    thread: t,
                    events,
                };
                let r = chat_turn_run(
                    |f| f(&s.lock().unwrap()),
                    &chat_id_of(t),
                    t,
                    "me",
                    "@wren @ivy fix the form",
                    &[],
                    runner,
                    |_, _| {},
                )
                .await
                .unwrap();
                let mut posts: Vec<_> =
                    r.iter().map(|r| (r.name.clone(), r.body.clone())).collect();
                posts.sort();
                posts
            }
        };
        let answer = post(
            "post-declared",
            vec![
                said("Looking at the form.", Some(TextPhase::Commentary)),
                said("\n\nThe form is fixed.", Some(TextPhase::FinalAnswer)),
                done(),
            ],
        )
        .await;
        let each = |said: &str| {
            [
                ("Ivy".to_string(), said.to_string()),
                ("Wren".to_string(), said.to_string()),
            ]
        };
        assert_eq!(
            answer,
            each("The form is fixed."),
            "each under its own name"
        );
        let late = post(
            "post-late",
            vec![
                said("Looking.", None),
                said("", Some(TextPhase::Commentary)),
                said("The form is fixed.", None),
                said("", Some(TextPhase::FinalAnswer)),
                done(),
            ],
        )
        .await;
        assert_eq!(late, each("The form is fixed."));
        let plain = post(
            "post-undeclared",
            vec![said("The form ", None), said("is fixed.", None), done()],
        )
        .await;
        assert_eq!(plain, each("The form is fixed."));
    }

    /// T59: only an asked plan plans; a plain mention of a coding agent does not.
    /// P1: Ana and Tom each bring a Pilot called Researcher. `@ana:researcher` calls Ana's only; plain
    /// `@researcher` still calls both (control); `@Researcher:` with a space after is punctuation, not an owner.
    #[test]
    fn an_owner_qualified_mention_calls_only_that_persons_pilot() {
        let mate = |id: &str| -> Teammate {
            serde_json::from_value(
                serde_json::json!({ "id": id, "name": "Researcher", "agent": "claude" }),
            )
            .unwrap()
        };
        let agent = |id: &str, owner: &str| {
            ChatMember::agent(
                id,
                "Researcher",
                "claude",
                AgentOrigin::LocalOf {
                    owner: owner.into(),
                },
            )
        };
        let agents = vec![
            (agent("m-ana", "ana"), mate("r1")),
            (agent("m-tom", "tom"), mate("r2")),
        ];
        assert_eq!(
            callees(&agents, "@ana:researcher dig into churn", &[]),
            ["m-ana"]
        );
        assert_eq!(callees(&agents, "@Tom:Researcher too", &[]), ["m-tom"]);
        assert_eq!(
            callees(&agents, "@researcher dig in", &[]),
            ["m-ana", "m-tom"]
        );
        assert_eq!(
            callees(&agents, "@Researcher: dig in", &[]),
            ["m-ana", "m-tom"]
        );
        assert!(
            !mentions("@ana:researcher", "ana"),
            "the owner part is not a call on Ana"
        );
        let names = vec!["Researcher".to_string()];
        assert_eq!(unmatched_mention("@ana:researcher go", &names), None);
        assert_eq!(
            unmatched_mention("@ana:nobody go", &names).as_deref(),
            Some("nobody")
        );
    }

    #[test]
    fn only_an_asked_plan_makes_a_plan() {
        for yes in [
            "@claude-code plan the launch",
            "plan",
            "/plan the week",
            "@Ada can you break this down",
        ] {
            assert!(wants_plan(yes), "{yes}");
        }
        for no in [
            "@claude-code hi",
            "@claude-code draft the tiers",
            "the planet is round",
            "@Ada explain the plan",
        ] {
            assert!(!wants_plan(no), "{no}");
        }
    }

    /// An agent added to a long chat reads the rolling summary, then the recent lines.
    #[test]
    fn an_added_agent_reads_the_rolling_summary_before_the_recent_lines() {
        let s = store("rolling");
        let t = s.create_thread("launch", "claude", None).unwrap();
        for i in 0..(HISTORY_LINES + 30) {
            s.add_message_by(
                t,
                "user",
                "text",
                &format!("line {i}: {}", "x".repeat(900)),
                Some("me"),
            )
            .unwrap();
        }
        let (prompt, upto) = s
            .summary_due(t)
            .unwrap()
            .expect("thirty older lines of 900 bytes pass the threshold");
        assert!(
            prompt.contains("line 0:")
                && prompt.contains("line 29:")
                && !prompt.contains("line 30:"),
            "only the older lines"
        );
        assert!(
            !s.chat_context(t, "status?")
                .unwrap()
                .contains("Summary of this chat"),
            "nothing stored yet"
        );
        s.set_chat_summary(
            t,
            &Rolling {
                upto,
                text: "Signup form shipped; copy review open.".into(),
            },
        )
        .unwrap();
        let ctx = s.chat_context(t, "status?").unwrap();
        assert!(
            ctx.contains(
                "Summary of this chat so far:
Signup form shipped; copy review open."
            ),
            "{ctx}"
        );
        // Under the summary, the agent is sent to the full lines for detail.
        assert!(ctx.contains(SUMMARY_HINT), "{ctx}");
        assert!(s.summary_due(t).unwrap().is_none(), "covered");
    }

    /// /compact: a short chat (under the threshold, all of it recent) rolls now, every line in it; with nothing new it
    /// has nothing to ask; the count says how many lines the summary covers.
    #[test]
    fn compact_forces_the_summary_over_every_uncovered_line() {
        let s = store("compact");
        let t = s.create_thread("launch", "claude", None).unwrap();
        for i in 0..5 {
            s.add_message_by(t, "user", "text", &format!("line {i}"), Some("me"))
                .unwrap();
        }
        assert!(
            s.summary_due(t).unwrap().is_none(),
            "five short lines are not due on their own"
        );
        let (prompt, upto) = s.summary_due_with(t, true).unwrap().expect("forced");
        assert!(
            prompt.contains("line 0") && prompt.contains("line 4"),
            "{prompt}"
        );
        assert_eq!(s.summary_lines(t).unwrap(), 0);
        s.set_chat_summary(
            t,
            &Rolling {
                upto,
                text: "Five lines.".into(),
            },
        )
        .unwrap();
        assert_eq!(s.summary_lines(t).unwrap(), 5);
        assert!(
            s.summary_due_with(t, true).unwrap().is_none(),
            "nothing new to fold in"
        );
    }

    /// Reactions (Slack-like): a toggle is an event on the thread, counts are per emoji with the
    /// reader's own marked, a second click takes it back, and the sidebar's unread rule and thread order ignore them.
    /// Reply: the person's line that quotes a message keeps a reference to it; only the next line the
    /// person posts is the reply, the Pilot's answer in between is not, and the reference neither moves the thread
    /// nor counts as unread.
    #[test]
    fn a_reply_line_keeps_the_message_it_quotes() {
        let s = store("replies");
        let t = s.create_thread("launch", "claude", None).unwrap();
        let asked = s
            .add_message_by(t, "assistant", "text", "Which form first?", Some("tm:wren"))
            .unwrap();
        s.thread_mark_seen(t, None).unwrap();
        let before = s.thread(t).unwrap().unwrap().updated_at;
        std::thread::sleep(std::time::Duration::from_millis(5));
        s.note_reply(t, asked, "me").unwrap();
        assert_eq!(s.thread(t).unwrap().unwrap().updated_at, before);
        assert_eq!(s.thread_unread(Some(&[t])).unwrap()[0].unread, 0);
        let answer = s
            .add_message_by(t, "user", "text", "The signup form", Some("me"))
            .unwrap();
        s.add_message_by(t, "assistant", "text", "On it.", Some("tm:wren"))
            .unwrap();
        let plain = s
            .add_message_by(t, "user", "text", "Thanks", Some("me"))
            .unwrap();
        let r = s.thread_replies(t).unwrap();
        assert_eq!(r.get(&answer), Some(&asked));
        assert_eq!(r.get(&plain), None, "a later line is not a reply");
        assert_eq!(r.len(), 1);
        assert!(
            s.transcript(t, 10)
                .unwrap()
                .iter()
                .all(|m| !m.body.contains("reply_to")),
            "an agent never reads the reference as a line"
        );
    }

    #[test]
    fn a_reaction_toggles_counts_and_never_counts_as_unread() {
        let s = store("reactions");
        let t = s.create_thread("launch", "claude", None).unwrap();
        let msg = s
            .add_message_by(t, "user", "text", "Launch plan is up", Some("priya"))
            .unwrap();
        s.thread_mark_seen(t, None).unwrap();
        let before = s.thread(t).unwrap().unwrap().updated_at;
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(
            s.toggle_reaction(t, msg, "me", "👍").unwrap(),
            "first click puts it on"
        );
        assert!(s.toggle_reaction(t, msg, "priya", "👍").unwrap());
        assert!(s.toggle_reaction(t, msg, "priya", "🎉").unwrap());
        let r = s.thread_reactions(t, "me").unwrap();
        let on = &r[&msg];
        assert_eq!(
            on.iter()
                .map(|x| (x.emoji.as_str(), x.count, x.mine))
                .collect::<Vec<_>>(),
            [("👍", 2, true), ("🎉", 1, false)]
        );
        assert_eq!(
            s.thread_unread(Some(&[t])).unwrap()[0].unread,
            0,
            "a reaction is not an unread message"
        );
        assert_eq!(
            s.thread(t).unwrap().unwrap().updated_at,
            before,
            "a reaction does not move the thread"
        );
        assert!(
            !s.toggle_reaction(t, msg, "me", "👍").unwrap(),
            "a second click takes it back"
        );
        let r = s.thread_reactions(t, "me").unwrap();
        assert_eq!(
            r[&msg]
                .iter()
                .map(|x| (x.emoji.as_str(), x.count, x.mine))
                .collect::<Vec<_>>(),
            [("👍", 1, false), ("🎉", 1, false)]
        );
        assert!(!s.toggle_reaction(t, msg, "priya", "🎉").unwrap());
        assert_eq!(r.len(), 1);
        assert_eq!(
            s.thread_reactions(t, "me").unwrap()[&msg].len(),
            1,
            "an emoji nobody holds is gone"
        );
        assert_eq!(
            s.recent_reactions("me", 5).unwrap(),
            Vec::<String>::new(),
            "taken back: not recent"
        );
        s.toggle_reaction(t, msg, "me", "👀").unwrap();
        assert_eq!(s.recent_reactions("me", 5).unwrap(), ["👀"]);
    }

    /// A Pilot's reaction can be a status. The marker names it (`[[react:seen]]`, `working`,
    /// `done`), it lands as the status emoji on the line, and a newer status takes the last one's place — the line
    /// shows where the Pilot is, never a pile of status pills.
    #[test]
    fn a_pilots_status_reaction_replaces_the_last() {
        assert_eq!(reaction_of("[[react:seen]]"), Some("👀".into()));
        assert_eq!(reaction_of("[[react:working]]"), Some("🔨".into()));
        assert_eq!(reaction_of("[[react:done]]"), Some("✅".into()));
        assert_eq!(
            reaction_of("[[react:later]]"),
            None,
            "a word that is no status is no emoji"
        );
        let s = store("status-reactions");
        let t = s.create_thread("launch", "codex", None).unwrap();
        let msg = s
            .add_message_by(t, "user", "text", "Build the signup form", Some("me"))
            .unwrap();
        let cap = mate_member_id("wren");
        s.put_reaction(t, msg, &cap, "👀").unwrap();
        s.put_reaction(t, msg, &cap, "✅").unwrap();
        let on = s.thread_reactions(t, "me").unwrap();
        assert_eq!(
            on[&msg]
                .iter()
                .map(|r| (r.emoji.as_str(), r.count))
                .collect::<Vec<_>>(),
            [("✅", 1)],
            "done takes seen's place"
        );
        s.put_reaction(t, msg, &cap, "🎉").unwrap();
        s.put_reaction(t, msg, &cap, "🔨").unwrap();
        let on = s.thread_reactions(t, "me").unwrap();
        assert_eq!(
            on[&msg]
                .iter()
                .map(|r| (r.emoji.as_str(), r.count))
                .collect::<Vec<_>>(),
            [("🎉", 1), ("🔨", 1)],
            "a plain emoji stays; a status replaces only a status"
        );
        // Two Pilots hold their own status on the same line.
        s.put_reaction(t, msg, "codex", "👀").unwrap();
        let on = s.thread_reactions(t, "me").unwrap();
        assert_eq!(
            on[&msg]
                .iter()
                .map(|r| (r.emoji.as_str(), r.count))
                .collect::<Vec<_>>(),
            [("👀", 1), ("🎉", 1), ("🔨", 1)],
            "the other Pilot's status is untouched, in first-put order"
        );
    }

    /// The composer's inline references (a tool, skill or file links inside the message, the old
    /// app's way): parsed in order, and read by an agent as plain words.
    #[test]
    fn inline_references_parse_in_order_and_read_plainly() {
        let line = "[[search:Research]] the flows in [[file:launch plan.pdf]] with [[sparkle:web-research]], not [[this]] or [x]";
        let p = line_pieces(line);
        assert_eq!(
            p[0],
            LinePiece::Ref {
                icon: "search".into(),
                name: "Research".into()
            }
        );
        assert_eq!(p[1], LinePiece::Text(" the flows in ".into()));
        assert_eq!(
            p[2],
            LinePiece::Ref {
                icon: "file".into(),
                name: "launch plan.pdf".into()
            }
        );
        assert_eq!(p.len(), 6, "{p:?}");
        assert_eq!(
            plain_refs(line),
            "Research the flows in launch plan.pdf with /web-research, not [[this]] or [x]"
        );
        assert_eq!(
            plain_refs("Turn on [[setting:Browser]] and check [[lane:t12|Launch checklist]]"),
            "Turn on Browser (setting) and check Launch checklist (lane t12)"
        );
        assert_eq!(plain_refs("[[lane:Launch checklist]]"), "Launch checklist");
        assert!(REFS_HOW.is_ascii());
        assert_eq!(plain_refs("no refs"), "no refs");
    }

    /// Still-open S7b: the person's post in a handoff thread runs the peer now. It answers in that thread under its
    /// own member, having read the post, and that answer uses the post up: the next channel turn is not steered by it
    /// again. Any other thread has no peer to run.
    #[tokio::test]
    async fn a_post_in_a_handoff_thread_runs_the_peer_there_now() {
        let s = store("handoff-reply");
        for (id, name) in [("ux", "UX King"), ("xa", "X Assistant")] {
            let t: Teammate = serde_json::from_value(
                serde_json::json!({ "id": id, "name": name, "agent": "claude" }),
            )
            .unwrap();
            s.put_teammate(&t).unwrap();
        }
        let t = s.create_thread("launch", "claude", None).unwrap();
        s.add_thread_person(t, "me", "Ana").unwrap();
        s.add_thread_teammate(t, "ux", "me").unwrap();
        s.add_thread_teammate(t, "xa", "me").unwrap();
        let fake = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-claude")
            .with_extension(if cfg!(windows) { "cmd" } else { "" });
        let prompts = crate::sync::Mutex::new(Vec::<(String, String)>::new());
        let spec = |m: &Teammate, prompt: &str| {
            prompts
                .lock()
                .unwrap()
                .push((m.id.clone(), prompt.to_string()));
            let said = match m.id.as_str() {
                "ux" if prompt.contains("You report:") => "Merged.",
                "ux" => "@X Assistant merge to main.",
                _ if prompt.contains(HANDOFF_ANSWER_HOW) => "On main then, building from it.",
                _ => "Merged. Which base?",
            };
            AgentSpec::for_cli("claude", fake.clone(), said)
        };
        chat_turn_with(
            |f| f(&s),
            &chat_id_of(t),
            t,
            "me",
            "@UX King ship it",
            &[],
            &spec,
            |_, _| {},
        )
        .await
        .unwrap();
        let child = s.handoffs(t).unwrap()[0].thread_id;

        assert!(
            matches!(
                handoff_reply_run(|f| f(&s), t, &spec, |_, _| {}).await,
                Err(TurnError::NoThread(_))
            ),
            "the channel is no handoff's"
        );
        s.handoff_post(child, "me", "Base it on main, not next.")
            .unwrap();
        let r = handoff_reply_run(|f| f(&s), child, &spec, |_, _| {})
            .await
            .unwrap();
        assert_eq!(r.member_id, "mate:xa");
        assert!(
            r.body.contains("On main then, building from it."),
            "the peer's answer: {}",
            r.body
        );
        assert!(
            r.prompt.contains("Base it on main, not next.")
                && r.prompt.contains(HANDOFF_ANSWER_HOW),
            "{}",
            r.prompt
        );
        let authors: Vec<Option<String>> = s
            .transcript(child, 50)
            .unwrap()
            .into_iter()
            .map(|m| m.author)
            .collect();
        assert_eq!(
            authors,
            [
                Some("mate:ux".into()),
                Some("mate:xa".into()),
                Some("me".into()),
                Some("mate:xa".into())
            ],
            "the answer lands in the thread"
        );
        assert_eq!(
            s.transcript(t, 50).unwrap().len(),
            4,
            "the channel is untouched"
        );

        let before = prompts.lock().unwrap().len();
        chat_turn_with(
            |f| f(&s),
            &chat_id_of(t),
            t,
            "me",
            "@X Assistant status?",
            &[],
            &spec,
            |_, _| {},
        )
        .await
        .unwrap();
        let p = prompts.lock().unwrap()[before..].to_vec();
        assert!(
            !p[0]
                .1
                .contains("The person wrote to you in your handoff thread"),
            "the answered post does not steer again: {}",
            p[0].1
        );
    }

    /// A handoff keeps the models' exchange as its own thread under the channel (the brief, then the
    /// peer's answer, each under its Pilot), linked from the handoff row; the channel reads as before. The person's
    /// post there reaches the peer on its next turn, once, and the peer's answer lands back in the thread.
    #[tokio::test]
    async fn a_handoff_keeps_its_exchange_as_a_child_thread_the_person_can_post_into() {
        let s = store("handoff-thread");
        for (id, name) in [("ux", "UX King"), ("xa", "X Assistant")] {
            let t: Teammate = serde_json::from_value(
                serde_json::json!({ "id": id, "name": name, "agent": "claude" }),
            )
            .unwrap();
            s.put_teammate(&t).unwrap();
        }
        let t = s.create_thread("launch", "claude", None).unwrap();
        s.add_thread_person(t, "me", "Ana").unwrap();
        s.add_thread_teammate(t, "ux", "me").unwrap();
        s.add_thread_teammate(t, "xa", "me").unwrap();
        let fake = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-claude")
            .with_extension(if cfg!(windows) { "cmd" } else { "" });
        let spec = |m: &Teammate, prompt: &str| {
            let said = match m.id.as_str() {
                "ux" if prompt.contains("You report:") => "Merged, exe in dist/.",
                "ux" => "@X Assistant merge to main and post the paths.",
                _ => "Merged to main. Which base for the exe?",
            };
            AgentSpec::for_cli("claude", fake.clone(), said)
        };
        let prompts = crate::sync::Mutex::new(Vec::<(String, String)>::new());
        let turn = |text: &'static str| {
            let (s, spec, prompts) = (&s, &spec, &prompts);
            async move {
                chat_turn_with(
                    |f| f(s),
                    &chat_id_of(t),
                    t,
                    "me",
                    text,
                    &[],
                    |m: &Teammate, p: &str| {
                        prompts.lock().unwrap().push((m.id.clone(), p.to_string()));
                        spec(m, p)
                    },
                    |_, _| {},
                )
                .await
                .unwrap()
            }
        };
        let r = turn("@UX King ship it").await;
        assert_eq!(
            r.iter()
                .map(|x| (x.member_id.as_str(), x.report))
                .collect::<Vec<_>>(),
            [("mate:ux", false), ("mate:xa", false), ("mate:ux", true)],
            "the reporter rule is unchanged"
        );
        let h = s.handoffs(t).unwrap();
        assert_eq!(h.len(), 1, "one handoff, one thread");
        let child = h[0].thread_id;
        assert_eq!(
            (h[0].from.as_str(), h[0].to.as_str()),
            ("mate:ux", "mate:xa")
        );
        let th = s.thread(child).unwrap().unwrap();
        assert_eq!((th.kind.as_str(), th.parent_id), ("handoff", Some(t)));
        assert_eq!(s.handoff_thread(child).unwrap(), Some(h[0].clone()));
        assert_eq!(
            s.handoff_thread(t).unwrap(),
            None,
            "the channel is no handoff's"
        );
        let said = |id: i64| -> Vec<(Option<String>, String)> {
            s.transcript(id, 50)
                .unwrap()
                .into_iter()
                .map(|m| (m.author, m.body))
                .collect()
        };
        let x = said(child);
        assert_eq!(
            x.iter()
                .map(|(a, _)| a.clone().unwrap())
                .collect::<Vec<_>>(),
            ["mate:ux", "mate:xa"],
            "the brief, then the peer's answer"
        );
        assert!(
            x[0].1.contains("@X Assistant merge to main"),
            "the brief is the line that handed it on: {x:?}"
        );
        assert!(x[1].1.contains("Which base for the exe?"));
        assert_eq!(
            said(t).len(),
            4,
            "the channel holds the person's line, the post, the worker's answer and the report, as before"
        );
        // The person answers the peer's question in the handoff's thread: nothing runs now.
        assert!(
            s.handoff_post(t, "me", "use main").is_err(),
            "only a handoff's thread"
        );
        assert!(s.handoff_post(child, "me", "  ").is_err());
        s.handoff_post(child, "me", "Base it on main, not next.")
            .unwrap();
        let before = prompts.lock().unwrap().len();
        turn("@X Assistant status?").await;
        let p = prompts.lock().unwrap()[before..].to_vec();
        assert_eq!(p.len(), 1);
        assert!(
            p[0].0 == "xa" && p[0].1.contains("Base it on main, not next."),
            "the post reaches the peer on its next turn: {p:?}"
        );
        let x = said(child);
        assert_eq!(
            x.iter()
                .map(|(a, _)| a.clone().unwrap())
                .collect::<Vec<_>>(),
            ["mate:ux", "mate:xa", "me", "mate:xa"],
            "the peer's steered answer lands where the person wrote"
        );
        turn("@X Assistant and now?").await;
        assert!(
            !prompts
                .lock()
                .unwrap()
                .last()
                .unwrap()
                .1
                .contains("Base it on main"),
            "a post is read once"
        );
        assert_eq!(
            said(child).len(),
            4,
            "an answer with no new post stays in the channel"
        );
    }

    /// A Pilot's output as clear, verifiable output. The prompt carries the answer shape (ASCII, as
    /// REACT_HOW), the fake Codex answers in it, and the reply reads back as a verdict, what it did, the outputs to check
    /// (a link, a file, a command) and the next step. Any other reply is not an answer card.
    #[tokio::test]
    async fn a_pilots_final_answer_comes_back_as_verdict_outputs_and_next_step() {
        assert_eq!(
            answer_of("Sure, happy to help."),
            None,
            "a plain answer stays plain"
        );
        assert_eq!(
            answer_of("Done.\nSome thoughts in between.\n- a.rs"),
            None,
            "a stray line is not the shape"
        );
        assert_eq!(
            answer_of("Done.\nDid: looked."),
            None,
            "no outputs, no card"
        );
        let s = store("pilot-answers");
        let wren: Teammate = serde_json::from_value(
            serde_json::json!({ "id": "wren", "name": "Wren", "agent": "codex", "model": "gpt-6-luna" }),
        )
        .unwrap();
        s.put_teammate(&wren).unwrap();
        let t = s.create_thread("hi", "codex", None).unwrap();
        let chat = chat_id_of(t);
        s.add_thread_person(t, "me", "Bank").unwrap();
        let fake = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-codex")
            .with_extension(if cfg!(windows) { "cmd" } else { "" });
        let r = chat_turn_with(
            |f| f(&s),
            &chat,
            t,
            "me",
            "@wren ship the signup form, show your work",
            &[],
            |_: &Teammate, prompt: &str| AgentSpec::for_cli("codex", fake.clone(), prompt),
            |_, _| {},
        )
        .await
        .unwrap();
        assert_eq!(r.len(), 1);
        assert!(
            r[0].prompt.contains(ANSWER_HOW),
            "the prompt gives the shape"
        );
        assert!(
            ANSWER_HOW.is_ascii(),
            "a prompt passes through batch files and cp1252 consoles on Windows"
        );
        let a = answer_of(&r[0].body)
            .unwrap_or_else(|| panic!("the answer has the shape: {}", r[0].body));
        assert_eq!(a.verdict, "The signup form is live on staging.");
        assert_eq!(a.did.as_deref(), Some("built the form and ran the checks."));
        assert_eq!(
            a.outputs,
            [
                (
                    OutputKind::Link,
                    "https://staging.example.com/signup".to_string()
                ),
                (OutputKind::File, "src/signup.rs".to_string()),
                (OutputKind::Command, "cargo test -p signup".to_string()),
            ]
        );
        assert_eq!(a.next.as_deref(), Some("point the main site at it."));
    }

    /// "[[react:working]]I can see the project folder" must not be printed as written. A marker is
    /// taken out wherever it stands and its emoji kept; text that only looks like one stays as written.
    #[test]
    fn a_reaction_marker_beside_prose_is_stripped() {
        let strip = |b: &str| strip_reactions(b);
        assert_eq!(
            strip("[[react:working]]I can see the project folder."),
            ("I can see the project folder.".into(), Some("🔨".into()))
        );
        assert_eq!(
            strip("[[react:seen]]\n\nOn it."),
            ("On it.".into(), Some("👀".into()))
        );
        assert_eq!(
            strip("Done. [[react:👍]] More."),
            ("Done. More.".into(), Some("👍".into()))
        );
        assert_eq!(
            strip("One.\n\n[[react:done]]\n\nTwo."),
            ("One.\n\nTwo.".into(), Some("✅".into()))
        );
        assert_eq!(
            strip("a[[react:seen]] b [[react:done]]"),
            ("a b ".into(), Some("✅".into())),
            "the last one"
        );
        assert_eq!(
            strip("[[react:seen]][[react:done]]"),
            (String::new(), Some("✅".into()))
        );
        for plain in [
            "See [[setting:Tools]] and [[lane:t4|Signup]].",
            "[[react:not an emoji]] stays",
            "[[react:later]]",
            "an array [[1, 2]] and [[react:",
            "[[react:[[react:",
            "no marker at all",
        ] {
            assert_eq!(strip(plain), (plain.to_string(), None), "{plain}");
        }
        assert_eq!(
            strip("[[react:[[react:done]]x"),
            ("[[react:x".into(), Some("✅".into()))
        );
    }

    /// The marker can arrive split across streamed chunks at any byte: the filter shows the same text as the whole
    /// reply stripped at once, holds back no more than a marker's length, and never shows a part of a marker.
    #[test]
    fn a_reaction_marker_split_across_chunks_is_stripped() {
        let specimens = [
            "[[react:working]]I can see the project folder, but it isn't a Git repository.",
            "Sure.\n[[react:seen]]\nLooking now. [[react:👍]] Done [[setting:Tools]] [[react:nope]] end",
            "[[react:seen]][[react:done]]",
            "text [[react: 👍 ]] and an unfinished [[rea",
            "[ [[ [[r [[react:x y]] ]] [[react:✅]]",
        ];
        for whole in specimens {
            let want = strip_reactions(whole);
            let cuts: Vec<usize> = (0..=whole.len())
                .filter(|i| whole.is_char_boundary(*i))
                .collect();
            for &a in &cuts {
                for &b in cuts.iter().filter(|b| **b >= a) {
                    let mut f = ReactionFilter::default();
                    let (mut out, mut emoji) = (String::new(), None);
                    for part in [&whole[..a], &whole[a..b], &whole[b..]] {
                        let (shown, e) = f.push(part);
                        assert!(f.held.len() <= REACT_MAX, "held {:?}", f.held);
                        out.push_str(&shown);
                        assert!(
                            !out.contains("[[react:working") && !out.contains("[[react:seen]"),
                            "shown raw: {out:?}"
                        );
                        emoji = e.or(emoji);
                    }
                    out.push_str(&f.finish());
                    assert_eq!((out, emoji), want, "{whole:?} cut at {a} and {b}");
                }
            }
        }
        // One character at a time, with a marker-long run of plain brackets that is never held for ever.
        let long = format!("[[react:{} tail", "x".repeat(200));
        let mut f = ReactionFilter::default();
        let mut out = String::new();
        for c in long.chars() {
            out.push_str(&f.push(&c.to_string()).0);
        }
        assert!(
            out.len() >= long.len() - REACT_MAX,
            "a non-marker is let go: {out:?}"
        );
        out.push_str(&f.finish());
        assert_eq!(out, long);
    }

    /// A Pilot may react instead of answering. Its prompt says how; a reply that is only the marker
    /// (the fake Codex answers "just react" with it) goes on the person's line as the Pilot's reaction, kind
    /// `reaction`, and no post is stored. A marker inside a longer answer is a post.
    #[tokio::test]
    async fn a_pilot_that_reacts_puts_its_emoji_on_the_line_instead_of_a_post() {
        assert_eq!(reaction_of(" [[react:👍]] "), Some("👍".into()));
        assert_eq!(reaction_of("[[react:ok]]"), None, "a word is no emoji");
        assert_eq!(reaction_of("Done. [[react:👍]]"), None);
        let s = store("pilot-reacts");
        let wren: Teammate = serde_json::from_value(
            serde_json::json!({ "id": "wren", "name": "Wren", "agent": "codex", "model": "gpt-6-luna" }),
        )
        .unwrap();
        s.put_teammate(&wren).unwrap();
        let t = s.create_thread("hi", "codex", None).unwrap();
        let chat = chat_id_of(t);
        s.add_thread_person(t, "me", "Bank").unwrap();
        let fake = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-codex")
            .with_extension(if cfg!(windows) { "cmd" } else { "" });
        let turn = |text: &'static str| {
            let (s, fake, chat) = (&s, &fake, &chat);
            async move {
                chat_turn_with(
                    |f| f(s),
                    chat,
                    t,
                    "me",
                    text,
                    &[],
                    |_: &Teammate, prompt: &str| AgentSpec::for_cli("codex", fake.clone(), prompt),
                    |_, _| {},
                )
                .await
                .unwrap()
            }
        };
        let r = turn("@wren thanks, just react").await;
        assert_eq!(r.len(), 1);
        assert!(
            r[0].prompt.contains(REACT_HOW),
            "the prompt says it may react"
        );
        assert!(
            REACT_HOW.is_ascii(),
            "a prompt passes through batch files and cp1252 consoles on Windows"
        );
        assert_eq!((r[0].kind.as_str(), r[0].body.as_str()), ("reaction", "👍"));
        let line = s.last_line_of(t, "me").unwrap().unwrap();
        assert_eq!(r[0].message_id, line);
        let on = s.thread_reactions(t, "me").unwrap();
        assert_eq!(
            on[&line]
                .iter()
                .map(|x| (x.emoji.as_str(), x.who.clone()))
                .collect::<Vec<_>>(),
            [("👍", vec![mate_member_id("wren")])],
            "the Pilot's reaction on the person's line"
        );
        assert!(
            s.transcript(t, 20)
                .unwrap()
                .iter()
                .all(|m| m.role == "user"),
            "no post from the Pilot"
        );
        // A status name in the marker (the fake Codex answers "react done" with it) lands as the status emoji.
        let r = turn("@wren react done").await;
        assert_eq!((r[0].kind.as_str(), r[0].body.as_str()), ("reaction", "✅"));
        let line = s.last_line_of(t, "me").unwrap().unwrap();
        assert_eq!(
            s.thread_reactions(t, "me").unwrap()[&line]
                .iter()
                .map(|x| (x.emoji.as_str(), x.who.clone()))
                .collect::<Vec<_>>(),
            [("✅", vec![mate_member_id("wren")])]
        );
        let r = turn("@wren what can I build here?").await;
        assert_eq!(r[0].kind, "text", "a question gets an answer");
    }

    /// A channel with only the person in it: "@wreb" names no one, "@wren"
    /// brings Wren in (one joined line) and she answers, "@Bot" and "@Friendly Beast" bring theirs, "@Codex" the agent.
    /// A Pilot already in, or no mention, brings no one.
    #[tokio::test]
    async fn an_at_mention_brings_a_pilot_not_in_the_channel_in_and_it_answers() {
        let s = store("mention-joins");
        for (id, name) in [
            ("bot", "Bot"),
            ("wren", "Wren"),
            ("friendly", "Friendly Beast"),
        ] {
            let t: Teammate = serde_json::from_value(
                serde_json::json!({ "id": id, "name": name, "agent": "codex", "model": "gpt-6-luna" }),
            )
            .unwrap();
            s.put_teammate(&t).unwrap();
        }
        let t = s.create_thread("hi", "claude", None).unwrap();
        let chat = chat_id_of(t);
        s.add_thread_person(t, "me", "Bank").unwrap();
        let fake = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-claude")
            .with_extension(if cfg!(windows) { "cmd" } else { "" });
        let turn = |text: &'static str| {
            let (s, fake, chat) = (&s, &fake, &chat);
            async move {
                chat_turn_with(
                    |f| f(s),
                    chat,
                    t,
                    "me",
                    text,
                    &[],
                    |m: &Teammate, _: &str| {
                        AgentSpec::for_cli("claude", fake.clone(), &format!("I am {}", m.name))
                    },
                    |_, _| {},
                )
                .await
                .unwrap()
            }
        };
        let ids = |s: &Store| -> Vec<String> {
            s.chat_members(&chat_id_of(t))
                .unwrap()
                .into_iter()
                .map(|m| m.id)
                .collect()
        };
        assert!(turn("hi").await.is_empty(), "no mention: posted only");
        assert!(turn("@wreb").await.is_empty(), "a typo names no one");
        assert_eq!(ids(&s), ["me"]);
        let r = turn("@wren").await;
        assert_eq!(
            r.iter().map(|x| x.member_id.as_str()).collect::<Vec<_>>(),
            ["mate:wren"],
            "Wren joins and answers"
        );
        assert!(r[0].body.contains("I am Wren"), "{r:?}");
        assert_eq!(ids(&s), ["me", "mate:wren"]);
        let r = turn("@Bot and @Friendly Beast, ideas?").await;
        assert_eq!(
            r.iter().map(|x| x.member_id.as_str()).collect::<Vec<_>>(),
            ["mate:bot", "mate:friendly"]
        );
        assert!(
            turn("@Wren again").await.len() == 1,
            "a member is called on, not added twice"
        );
        assert_eq!(
            s.mentioned_newcomers(&chat, "@Codex review it", "me")
                .unwrap()
                .iter()
                .map(|m| (m.id.as_str(), m.agent.as_deref()))
                .collect::<Vec<_>>(),
            [("codex", Some("codex"))],
            "an agent program joins by its name"
        );
        let joined = s
            .messages(t, 0, 100)
            .unwrap()
            .into_iter()
            .filter(|m| m.kind == "joined")
            .count();
        assert_eq!(
            joined, 3,
            "one joined line each for Wren, Bot and Friendly Beast"
        );
    }

    /// T53 (@all calls all the agents, @here just the current one): @here runs only the Pilot with a turn in
    /// the thread in the last day; @all runs every Pilot member once.
    #[tokio::test]
    async fn at_all_calls_every_pilot_and_at_here_only_the_active_one() {
        let s = store("at-all-here");
        for (id, name) in [("ada", "Ada"), ("bo", "Bo"), ("cy", "Cy")] {
            let t: Teammate = serde_json::from_value(
                serde_json::json!({ "id": id, "name": name, "agent": "codex", "model": "gpt-6-luna" }),
            )
            .unwrap();
            s.put_teammate(&t).unwrap();
        }
        let t = s.create_thread("team", "claude", None).unwrap();
        let chat = chat_id_of(t);
        s.add_thread_person(t, "me", "Ana").unwrap();
        for id in ["ada", "bo", "cy"] {
            s.add_thread_teammate(t, id, "me").unwrap().unwrap();
        }
        let fake = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-claude")
            .with_extension(if cfg!(windows) { "cmd" } else { "" });
        let turn = |text: &'static str| {
            let (s, fake, chat) = (&s, &fake, &chat);
            async move {
                let r = chat_turn_with(
                    |f| f(s),
                    chat,
                    t,
                    "me",
                    text,
                    &[],
                    |m: &Teammate, _: &str| {
                        AgentSpec::for_cli("claude", fake.clone(), &format!("I am {}", m.name))
                    },
                    |_, _| {},
                )
                .await
                .unwrap();
                r.into_iter().map(|x| x.member_id).collect::<Vec<_>>()
            }
        };
        assert!(
            turn("@here anyone?").await.is_empty(),
            "no one has had a turn yet"
        );
        assert_eq!(
            s.messages(t, 0, 100)
                .unwrap()
                .iter()
                .filter(|m| m.kind == "system")
                .map(|m| m.body.as_str())
                .collect::<Vec<_>>(),
            ["Nobody's been active in the last day."],
            "a call that reached nobody says why on a stored line"
        );
        assert_eq!(turn("@Ada start").await, ["mate:ada"]);
        assert_eq!(
            turn("@here status?").await,
            ["mate:ada"],
            "only the active Pilot"
        );
        assert_eq!(
            turn("@all go").await,
            ["mate:ada", "mate:bo", "mate:cy"],
            "every Pilot once"
        );
    }

    /// Just the person and the Pilots: every plain line is for them all — no
    /// @mention needed, the chat runs like a thread. A mention scoped to nobody stays nobody's
    /// ("@here" with no one active), and with a second person in it a plain line is people talking.
    #[tokio::test]
    async fn a_chat_of_one_person_and_pilots_processes_every_line() {
        let s = store("solo-pilots");
        for (id, name) in [("ada", "Ada"), ("bo", "Bo")] {
            let t: Teammate = serde_json::from_value(
                serde_json::json!({ "id": id, "name": name, "agent": "codex", "model": "gpt-6-luna" }),
            )
            .unwrap();
            s.put_teammate(&t).unwrap();
        }
        let t = s.create_thread("notes", "claude", None).unwrap();
        let chat = chat_id_of(t);
        s.add_thread_person(t, "me", "Ana").unwrap();
        for id in ["ada", "bo"] {
            s.add_thread_teammate(t, id, "me").unwrap().unwrap();
        }
        let fake = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-claude")
            .with_extension(if cfg!(windows) { "cmd" } else { "" });
        let turn = |text: &'static str| {
            let (s, fake, chat) = (&s, &fake, &chat);
            async move {
                chat_turn_with(
                    |f| f(s),
                    chat,
                    t,
                    "me",
                    text,
                    &[],
                    |m: &Teammate, _: &str| {
                        AgentSpec::for_cli("claude", fake.clone(), &format!("I am {}", m.name))
                    },
                    |_, _| {},
                )
                .await
                .unwrap()
                .into_iter()
                .map(|x| x.member_id)
                .collect::<Vec<_>>()
            }
        };
        assert!(
            turn("@here anyone?").await.is_empty(),
            "a scoped call that resolves to nobody is not a broadcast"
        );
        assert!(
            turn("@wreb ping").await.is_empty(),
            "a typo mention names no one"
        );
        assert_eq!(
            s.messages(t, 0, 100)
                .unwrap()
                .iter()
                .filter(|m| m.kind == "system")
                .map(|m| m.body.as_str())
                .collect::<Vec<_>>(),
            [
                "Nobody's been active in the last day.",
                "No one here is called @wreb."
            ],
            "each scoped miss stored why nobody answered"
        );
        assert_eq!(
            turn("thinking out loud here").await,
            ["mate:ada", "mate:bo"],
            "no mention: every Pilot answers"
        );
        assert_eq!(turn("mail me at a@b.c about it").await.len(), 2);
        let kim = ChatMember::person("kim", "Kim");
        s.add_chat_member(&chat, &kim).unwrap();
        assert!(
            turn("morning kim").await.is_empty(),
            "people talking: no model speaks on its own"
        );
        assert_eq!(turn("@ada morning kim").await, ["mate:ada"]);
    }

    /// A member run that fails does not end as the empty reply the page drops: a spawn failure is its own stored
    /// error row, a mid-run error keeps its text and adds the card row — each under its own member id so the
    /// card draws back on reload — and the others still answer.
    #[tokio::test]
    async fn a_failed_member_stores_its_error_and_the_others_answer() {
        let s = store("member-fail");
        for (id, name) in [("ada", "Ada"), ("bo", "Bo"), ("cy", "Cy")] {
            let t: Teammate = serde_json::from_value(
                serde_json::json!({ "id": id, "name": name, "agent": "codex", "model": "gpt-6-luna" }),
            )
            .unwrap();
            s.put_teammate(&t).unwrap();
        }
        let t = s.create_thread("notes", "claude", None).unwrap();
        let chat = chat_id_of(t);
        s.add_thread_person(t, "me", "Ana").unwrap();
        for id in ["ada", "bo", "cy"] {
            s.add_thread_teammate(t, id, "me").unwrap().unwrap();
        }
        let fake = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-claude")
            .with_extension(if cfg!(windows) { "cmd" } else { "" });
        let missing = std::path::PathBuf::from("/no/such/claude-binary");
        let out = chat_turn_with(
            |f| f(&s),
            &chat,
            t,
            "me",
            "@all go",
            &[],
            |m: &Teammate, _: &str| match m.id.as_str() {
                "ada" => AgentSpec::for_cli("claude", missing.clone(), "hi"),
                "cy" => {
                    let mut spec = AgentSpec::for_cli("claude", fake.clone(), "hi");
                    spec.env.push(("FAKE_ERROR".into(), "1".into()));
                    spec
                }
                _ => AgentSpec::for_cli("claude", fake.clone(), "hi"),
            },
            |_, _| {},
        )
        .await
        .unwrap();
        assert_eq!(
            out.iter()
                .map(|r| (r.member_id.as_str(), r.kind.as_str()))
                .collect::<Vec<_>>(),
            [
                ("mate:ada", "error"),
                ("mate:bo", "text"),
                ("mate:cy", "text")
            ],
            "Ada could not start, Cy said something then failed, Bo answered"
        );
        let ms = s.messages(t, 0, 100).unwrap();
        let authors: std::collections::HashMap<i64, String> =
            s.message_authors(t).unwrap().into_iter().collect();
        let rows_of = |id: &str| -> Vec<&crate::store::Message> {
            ms.iter()
                .filter(|m| authors.get(&m.id).map(String::as_str) == Some(id))
                .collect()
        };
        let ada = rows_of("mate:ada");
        assert_eq!(ada.len(), 1, "only the error card, no empty reply: {ada:?}");
        assert_eq!(ada[0].kind, "event");
        assert!(ada[0].body.contains("could not start"), "{:?}", ada[0].body);
        let cy = rows_of("mate:cy");
        assert_eq!(
            cy.iter().map(|m| m.kind.as_str()).collect::<Vec<_>>(),
            ["text", "event"],
            "her reply, then the card: {cy:?}"
        );
        assert!(cy[1].body.contains("API Error"), "{:?}", cy[1].body);
        assert_eq!(rows_of("mate:bo").len(), 1, "Bo's reply only");
    }

    /// T31 (a line said sent from bank; it belongs to the human who called the agent): the asker is the
    /// last person who wrote in the thread, by their chat name; a thread with no chat says `me`.
    #[test]
    fn the_asker_is_the_last_person_who_wrote_in_the_thread() {
        let s = store("asker");
        let t = s.create_thread("plan", "claude", None).unwrap();
        assert_eq!(s.asker_of(t).unwrap(), None, "no one wrote yet");
        s.add_message(t, "user", "text", "Add a signup form")
            .unwrap();
        assert_eq!(s.asker_of(t).unwrap().as_deref(), Some("me"));
        s.add_thread_person(t, "me", "Ana").unwrap();
        s.add_thread_person(t, "priya", "Priya Shah").unwrap();
        s.add_message_by(t, "user", "text", "And pricing", Some("me"))
            .unwrap();
        s.add_message_by(t, "assistant", "text", "On it", Some("mate:ada"))
            .unwrap();
        assert_eq!(s.asker_of(t).unwrap().as_deref(), Some("Ana"));
        s.add_message_by(t, "user", "text", "Three tiers", Some("priya"))
            .unwrap();
        assert_eq!(s.asker_of(t).unwrap().as_deref(), Some("Priya Shah"));
    }

    /// Codex on Windows is npm's `codex.cmd`: a Pilot's prompt of several lines cannot be a batch file's argument (an
    /// "@wren" failed to start: "batch file arguments are invalid"), so `codex exec` reads it on stdin; one line
    /// stays an argument, and a real program takes it as one.
    #[test]
    fn a_codex_pilots_prompt_of_several_lines_goes_on_stdin_through_codex_cmd() {
        let long = "From your brain:\n- Bank: hi\nReply once, as Wren.";
        let (args, stdin) =
            crate::runner::launch_args(&AgentSpec::for_cli("codex", "C:/npm/codex.cmd", long));
        if cfg!(windows) {
            assert_eq!(args, ["exec", "--json"]);
            assert_eq!(stdin.as_deref(), Some(long));
        }
        let (args, stdin) = crate::runner::launch_args(&AgentSpec::for_cli(
            "codex",
            "C:/npm/codex.cmd",
            "one line",
        ));
        assert_eq!(
            (args.last().map(String::as_str), stdin),
            (Some("one line"), None)
        );
        let (args, stdin) =
            crate::runner::launch_args(&AgentSpec::for_cli("codex", "/usr/bin/codex", long));
        assert_eq!((args.last().map(String::as_str), stdin), (Some(long), None));
    }

    /// Grok's headless shape (`--output-format plain`, prompt on stdin): a member run answers its
    /// plain stdout, never `-p` (the Grokbot report, Nov 7 2026 — `grok -p` exited 2 and the turn
    /// stopped dead).
    #[tokio::test]
    async fn a_grok_member_run_answers_in_plain_text() {
        let fake = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins/fake-grok")
            .with_extension(if cfg!(windows) { "cmd" } else { "" });
        let body = run_reply(&AgentSpec::for_cli("grok", fake, "hello grokbot"))
            .await
            .unwrap();
        assert_eq!(body.trim(), "grok got: hello grokbot");
    }

    fn store(tag: &str) -> Store {
        let dir = std::env::temp_dir().join(format!("gc-model-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Store::open(dir.join("sequence.db")).unwrap()
    }

    /// "use Opus 5.5 medium" in the message picks the plain agent's model, so no card asks.
    #[test]
    fn a_message_names_a_model_and_its_effort() {
        let m = named_model("claude", "@Claude use Opus 5.5 medium to draft the tiers").unwrap();
        assert_eq!(
            (m.model.as_str(), m.effort.as_deref()),
            ("default", Some("medium"))
        );
        let m = named_model("codex", "codex on gpt-6 luna, high effort please").unwrap();
        assert_eq!(
            (m.model.as_str(), m.effort.as_deref()),
            ("gpt-6-luna", Some("high"))
        );
        assert_eq!(
            named_model("claude", "use sonnet").map(|m| m.model),
            Some("sonnet".into())
        );
        assert_eq!(
            named_model("claude", "draft the tiers"),
            None,
            "no model named: the card asks"
        );
        assert_eq!(
            named_model("claude", "the opusculum"),
            None,
            "not inside a longer word"
        );
        assert_eq!(
            m.args("codex"),
            [
                "-c",
                "model=gpt-6-luna",
                "-c",
                "model_reasoning_effort=high"
            ]
        );
        assert_eq!(
            MemberModel {
                model: "default".into(),
                effort: Some("high".into())
            }
            .label("claude"),
            "Opus 5.5 High"
        );
    }

    /// An agent's work lands in the chat as something anyone can open. A page
    /// made again is listed again, so the reply that made it has its chip.
    #[test]
    fn a_threads_products_are_its_artifacts_by_version_oldest_first() {
        let s = store("products");
        let t = s.create_thread("pricing", "claude", None).unwrap();
        s.add_artifact(t, "tiers", "Tiers", "", "html", "html", "<h1>1</h1>")
            .unwrap();
        s.add_artifact(
            t,
            "out/pages.csv",
            "pages",
            "out/pages.csv",
            "code",
            "csv",
            "a,b",
        )
        .unwrap();
        s.add_artifact(t, "tiers", "Tiers", "", "html", "html", "<h1>2</h1>")
            .unwrap();
        let p = s.thread_products(t).unwrap();
        assert_eq!(
            p.iter().map(|p| p.key.as_str()).collect::<Vec<_>>(),
            ["tiers", "out/pages.csv", "tiers"],
            "a second version is listed where it was made"
        );
        assert_eq!(
            (p[1].path.as_str(), p[1].kind.as_str()),
            ("out/pages.csv", "code")
        );
        assert!(s.thread_products(t + 1).unwrap().is_empty());
    }

    #[test]
    fn a_thread_knows_the_files_it_and_its_sub_threads_edited() {
        let s = Store::memory_db().unwrap();
        let own = s.create_thread("Lead", "claude", None).unwrap();
        let coding = s
            .create_thread("Fix the README typo", "claude", Some(own))
            .unwrap();
        let other = s.create_thread("Elsewhere", "claude", None).unwrap();
        let step = |label: &str, target: &str| {
            serde_json::json!({ "type": "step", "kind": "edit", "label": label, "target": target, "status": "done" })
                .to_string()
        };
        s.add_message(coding, "agent", "step", &step("Edited", "/d/README.md"))
            .unwrap();
        s.add_message(coding, "agent", "step", &step("Edited", "/d/README.md"))
            .unwrap();
        s.add_message(coding, "agent", "step", &step("Wrote", "/d/plan.md"))
            .unwrap();
        s.add_message(own, "agent", "step", &step("Edited", "/d/a.rs"))
            .unwrap();
        s.add_message(other, "agent", "step", &step("Edited", "/d/b.rs"))
            .unwrap();
        s.add_message(own, "agent", "text", "not json").unwrap();
        let mut own_files = s.edited_files(own).unwrap();
        own_files.sort();
        assert_eq!(
            own_files,
            ["/d/README.md", "/d/a.rs"],
            "its own edits and its sub-thread's, once each"
        );
        assert_eq!(
            s.edited_files(coding).unwrap(),
            ["/d/README.md"],
            "a new file it wrote is no edit"
        );
        assert_eq!(s.edited_files(other).unwrap(), ["/d/b.rs"]);
    }

    #[test]
    fn a_member_model_is_kept_per_chat_and_member() {
        let s = store("kv");
        assert_eq!(s.member_model("n1", "codex"), None);
        let m = MemberModel {
            model: "gpt-6-sol".into(),
            effort: Some("low".into()),
        };
        s.set_member_model("n1", "codex", &m).unwrap();
        assert_eq!(s.member_model("n1", "codex"), Some(m));
        assert_eq!(
            s.member_model("n2", "codex"),
            None,
            "another chat picks its own"
        );
    }

    #[test]
    fn a_channel_prompt_names_the_channels_project() {
        let t: Teammate = serde_json::from_value(serde_json::json!({
            "id": "lead", "name": "Lead", "agent": "claude"
        }))
        .unwrap();
        let prompt = turn_prompt(&t, &[], &[], Some(std::path::Path::new("/work/codeforge")));
        assert!(
            prompt.contains("This channel's project folder is /work/codeforge"),
            "{prompt}"
        );
        assert!(prompt.contains("Do not guess the project"), "{prompt}");
    }

    /// A provider asks which model to run on when it is called. A handed-off coding thread and a room's member start on
    /// the same order (`default_model` with no label shown): the model named, else the person's Settings default for that
    /// agent, else none, and the card asks. Rewritten from `pick_model` and `default_member_model` (the default-model
    /// order agreed Dec 3): a cell of the router's table is no longer a default, so the card asks there too; the room
    /// test `a_rooms_members_start_on_the_named_then_the_pilots_then_settings_then_the_card` pins that.
    #[test]
    fn the_model_named_wins_then_the_persons_default_then_the_card_asks() {
        let reg = crate::providers::builtin_registry();
        let ask = |agent, named: Option<MemberModel>, settings: Option<(&str, &str)>| {
            let a = ModelAsk {
                agent: Some(agent),
                pinned: named.map_or(Pinned::None, Pinned::Model),
                pilot: None,
                settings: settings.map(|(p, m)| {
                    let m = MemberModel {
                        model: m.into(),
                        effort: None,
                    };
                    (p.to_string(), m)
                }),
                kept: None,
                added: &[],
                shown: false,
            };
            default_model(&a, &reg).map(|(_, m)| m)
        };
        let named = MemberModel {
            model: "gpt-6-luna".into(),
            effort: Some("high".into()),
        };
        let codex = Some(("codex", "gpt-6-sol"));
        assert_eq!(ask("codex", Some(named.clone()), codex), Some(named));
        assert_eq!(
            ask("codex", None, codex).map(|m| m.model),
            Some("gpt-6-sol".into())
        );
        assert_eq!(
            ask("claude", None, codex),
            None,
            "Settings names another agent: the card asks"
        );
        assert_eq!(
            ask("claude", None, None),
            None,
            "nothing set: the card asks"
        );
    }

    #[test]
    fn an_address_that_names_nobody_is_the_one_it_names() {
        let names = vec![
            "Wren".to_string(),
            "grok-1".to_string(),
            "Priya Shah".to_string(),
        ];
        assert_eq!(unmatched_mention("@wreb hi", &names), Some("wreb".into()));
        assert_eq!(
            unmatched_mention("@wren hi", &names),
            None,
            "a member's name lands"
        );
        assert_eq!(unmatched_mention("@WREN hi", &names), None, "any case");
        assert_eq!(
            unmatched_mention("@grok-1 hi", &names),
            None,
            "an agent's id lands"
        );
        assert_eq!(
            unmatched_mention("@priya hi", &names),
            None,
            "a first name lands"
        );
        assert_eq!(
            unmatched_mention("@all hands", &names),
            None,
            "a channel call is not a name"
        );
        assert_eq!(unmatched_mention("@here team", &names), None);
        assert_eq!(
            unmatched_mention("mail a@wreb.io", &names),
            None,
            "an email is not an address"
        );
        assert_eq!(
            unmatched_mention("hi all", &names),
            None,
            "no address at all"
        );
        assert_eq!(
            unmatched_mention("@wren @wreb hi", &names),
            Some("wreb".into()),
            "the first miss is named"
        );
    }

    /// Every starting place's order in one table. Settings' default `claude/sonnet`, the Pilot on `claude/opus`, the
    /// pick kept in New `codex/gpt-6-sol`, Claude and Codex added. Claude's first listed model is `default`.
    #[test]
    fn default_model_takes_the_first_that_applies_for_every_starting_place() {
        let reg = crate::providers::builtin_registry();
        let mm = |m: &str| MemberModel {
            model: m.into(),
            effort: None,
        };
        let added = ["claude".to_string(), "codex".to_string()];
        let base = ModelAsk {
            agent: Some("claude"),
            pinned: Pinned::None,
            pilot: None,
            settings: Some(("claude".into(), mm("sonnet"))),
            kept: None,
            added: &added,
            shown: true,
        };
        let pick = |a: ModelAsk| default_model(&a, &reg).map(|(p, m)| (p, m.model));
        let is = |p: &str, m: &str| Some((p.to_string(), m.to_string()));
        let pilot = Some(mm("opus"));
        // What a row expects: the agent and model, or `None` for the card.
        type Row<'a> = (&'a str, ModelAsk<'a>, Option<(String, String)>);
        let rows: Vec<Row> = vec![
            (
                "a plain agent's DM: Settings'",
                base.clone(),
                is("claude", "sonnet"),
            ),
            (
                "a DM's pin",
                ModelAsk {
                    pinned: Pinned::Model(mm("haiku")),
                    pilot: pilot.clone(),
                    ..base.clone()
                },
                is("claude", "haiku"),
            ),
            (
                "a Pilot's DM: its own before Settings'",
                ModelAsk {
                    pilot: pilot.clone(),
                    ..base.clone()
                },
                is("claude", "opus"),
            ),
            (
                "Agent default: never the Pilot's or Settings'",
                ModelAsk {
                    pinned: Pinned::AgentDefault,
                    pilot: pilot.clone(),
                    ..base.clone()
                },
                is("claude", "default"),
            ),
            (
                "Settings' on another agent: the first listed",
                ModelAsk {
                    agent: Some("codex"),
                    ..base.clone()
                },
                is("codex", "gpt-6.1-sol"),
            ),
            (
                "Settings' model not listed: passed over",
                ModelAsk {
                    settings: Some(("claude".into(), mm("nope"))),
                    ..base.clone()
                },
                is("claude", "default"),
            ),
            (
                "a room member: Settings'",
                ModelAsk {
                    shown: false,
                    ..base.clone()
                },
                is("claude", "sonnet"),
            ),
            (
                "a room member with nothing set: the card",
                ModelAsk {
                    shown: false,
                    settings: None,
                    ..base.clone()
                },
                None,
            ),
            (
                "New: Settings' first",
                ModelAsk {
                    agent: None,
                    kept: Some(("codex".into(), mm("gpt-6-sol"))),
                    ..base.clone()
                },
                is("claude", "sonnet"),
            ),
            (
                "New: Settings' provider not added, the kept pick",
                ModelAsk {
                    agent: None,
                    added: &added[1..],
                    kept: Some(("codex".into(), mm("gpt-6-sol"))),
                    ..base.clone()
                },
                is("codex", "gpt-6-sol"),
            ),
            (
                "New: nothing set or kept, the first added's first",
                ModelAsk {
                    agent: None,
                    settings: None,
                    ..base.clone()
                },
                is("claude", "default"),
            ),
            (
                "New: nothing added",
                ModelAsk {
                    agent: None,
                    added: &[],
                    ..base.clone()
                },
                None,
            ),
        ];
        for (what, ask, want) in rows {
            assert_eq!(pick(ask), want, "{what}");
        }
        // The level goes with the model: kept when the model lists it, else its recommended one.
        let level = |e: Option<&str>| {
            let ask = ModelAsk {
                pinned: Pinned::Model(MemberModel {
                    model: "sonnet".into(),
                    effort: e.map(Into::into),
                }),
                ..base.clone()
            };
            default_model(&ask, &reg).and_then(|(_, m)| m.effort)
        };
        let rec = reg
            .provider("claude")
            .and_then(|p| p.model("sonnet"))
            .and_then(|m| m.recommended.clone());
        assert_eq!(level(Some("high")).as_deref(), Some("high"));
        assert_eq!(level(Some("turbo")), rec, "a level it does not list");
        assert_eq!(level(None), rec);
    }

    /// A delegation that names no model (the `delegate` tool, in the app and in the standalone server) runs the order a
    /// label names for its agent: Settings' default for the lead's workspace, then its first listed, at the effort asked
    /// else the model's recommended. A named model stays as named, and a read-only one with none keeps the cheap child
    /// model it is given (`providers::READONLY_CHILD_MODEL`). With no lead (`seqd brief`), Main's default.
    #[test]
    fn a_delegation_that_names_no_model_runs_the_order() {
        let s = Store::memory_db().unwrap();
        let lead = s.create_thread("T", "claude", None).unwrap();
        let v = serde_json::json!({ "default_model": { "provider": "claude", "model": "sonnet" } });
        s.app_settings_set(None, &v).unwrap();
        let w = s.create_workspace("Studio", "me").unwrap().id;
        s.set_thread_workspace(lead, &w).unwrap();
        let v = serde_json::json!({ "default_model": { "provider": "claude", "model": "haiku" } });
        s.app_settings_set(Some(&w), &v).unwrap();
        let got = |model: Option<&str>, effort: Option<&str>, readonly: bool| {
            delegate_default(&s, Some(lead), "claude", model, effort, readonly)
        };
        assert_eq!(
            got(None, None, false).0.as_deref(),
            Some("haiku"),
            "the lead's workspace default"
        );
        assert_eq!(
            got(Some("opus"), None, false),
            (Some("opus".to_string()), None),
            "a named model stays"
        );
        assert_eq!(
            got(None, None, true),
            (None, None),
            "read-only keeps its cheap child model"
        );
        assert_eq!(
            got(None, Some("high"), false),
            (Some("haiku".to_string()), Some("high".to_string())),
            "the effort asked"
        );
        assert_eq!(
            delegate_default(&s, None, "claude", None, None, false)
                .0
                .as_deref(),
            Some("sonnet"),
            "no lead: Main's"
        );
        assert_eq!(
            delegate_default(&s, Some(lead), "fakepeer", None, None, false),
            (None, None),
            "an unlisted agent"
        );
    }

    #[test]
    fn a_defaulted_model_preserves_the_case_of_its_advertised_effort() {
        let s = Store::memory_db().unwrap();
        let mut reg = crate::providers::registry().clone();
        let p = reg.providers.iter_mut().find(|p| p.id == "claude").unwrap();
        let m = &mut p.models[0];
        m.efforts = vec!["High".into(), "low".into()];
        m.recommended = Some("low".into());
        let v = serde_json::json!({ "default_model": { "provider": "claude", "model": m.id } });
        s.app_settings_set(None, &v).unwrap();
        let ask = |e| delegate_default_in(&reg, &s, None, "claude", None, Some(e), false).1;
        assert_eq!(ask("High").as_deref(), Some("High"));
        assert_eq!(ask("xhigh").as_deref(), Some("low"));
    }

    /// A delegation that names no model but an effort the defaulted model does not list runs that model's recommended
    /// effort (a defaulted model is not the lead's ask, so its effort must fit it), and no effort for a model that lists
    /// none. A named model keeps the effort as asked, for `delegate_args` to judge.
    #[test]
    fn a_defaulted_model_runs_its_recommended_effort_when_the_asked_one_is_not_its() {
        let s = Store::memory_db().unwrap();
        let lead = s.create_thread("T", "claude", None).unwrap();
        let set = |model: &str| {
            let v =
                serde_json::json!({ "default_model": { "provider": "claude", "model": model } });
            s.app_settings_set(None, &v).unwrap();
        };
        let got = |model: Option<&str>, effort: Option<&str>| {
            delegate_default(&s, Some(lead), "claude", model, effort, false)
        };
        let pair = |m: &str, e: Option<&str>| (Some(m.to_string()), e.map(str::to_string));
        set("claude-sonnet-4-6[1m]");
        assert_eq!(
            got(None, Some("xhigh")),
            pair("claude-sonnet-4-6[1m]", Some("high")),
            "its recommended"
        );
        assert_eq!(
            got(None, Some("low")),
            pair("claude-sonnet-4-6[1m]", Some("low")),
            "control: an effort it lists stays"
        );
        assert_eq!(
            got(Some("claude-sonnet-4-6[1m]"), Some("xhigh")),
            pair("claude-sonnet-4-6[1m]", Some("xhigh")),
            "a named model keeps the ask"
        );
        set("claude-haiku-4-5");
        assert_eq!(
            got(None, Some("high")),
            pair("claude-haiku-4-5", None),
            "a model with no efforts"
        );
        set("sonnet");
        assert_eq!(
            got(None, Some(" High ")),
            pair("sonnet", Some("high")),
            "a level as the lead wrote it"
        );
        assert_eq!(
            got(None, Some("turbo")),
            pair("sonnet", Some("turbo")),
            "not a level at all: kept, for delegate_args to refuse with the list"
        );
        assert!(crate::providers::delegate_args("claude", Some("sonnet"), Some("turbo")).is_err());
    }

    /// A session spawned off a lead with no model of its own (one the person starts, a Pilot's ask, a routine, a member
    /// an agent spawns) starts on the order a label names: the Pilot's own model, then Settings' default for its agent
    /// (the lead's workspace before Main), then its first listed. An agent the registry does not list gets no flags.
    #[test]
    fn a_spawned_session_starts_on_the_pilots_then_settings_then_the_first_listed() {
        let s = Store::memory_db().unwrap();
        let lead = s.create_thread("T", "claude", None).unwrap();
        let ran = |agent: &str, pilot: Option<&Teammate>| {
            spawn_run(&s, lead, agent, pilot).unwrap().model
        };
        let first = crate::providers::registry()
            .provider("claude")
            .unwrap()
            .models[0]
            .id
            .clone();
        assert_eq!(
            ran("claude", None),
            Some(first.clone()),
            "nothing set: the first listed"
        );
        let set = |w: Option<&str>, p: &str, m: &str| {
            let v = serde_json::json!({ "default_model": { "provider": p, "model": m } });
            s.app_settings_set(w, &v).unwrap();
        };
        set(None, "codex", "gpt-6-sol");
        assert_eq!(ran("claude", None), Some(first), "another agent's default");
        set(None, "claude", "sonnet");
        assert_eq!(
            ran("claude", None).as_deref(),
            Some("sonnet"),
            "Settings' default"
        );
        let w = s.create_workspace("Studio", "me").unwrap().id;
        s.set_thread_workspace(lead, &w).unwrap();
        set(Some(&w), "claude", "haiku");
        assert_eq!(
            ran("claude", None).as_deref(),
            Some("haiku"),
            "the lead's workspace before Main"
        );
        let ada: Teammate = serde_json::from_value(
            serde_json::json!({ "id": "ada", "name": "Ada", "agent": "claude", "model": "opus" }),
        )
        .unwrap();
        assert_eq!(
            ran("claude", Some(&ada)).as_deref(),
            Some("opus"),
            "the Pilot's own first"
        );
        assert_eq!(
            spawn_run(&s, lead, "fakepeer", None).unwrap(),
            crate::providers::DelegateRun::default(),
            "an unlisted agent: no flags"
        );
    }

    /// The model a turn nobody passed one to runs (an automation, PR watch, Leave, a resume): the thread's own pick for
    /// the turn's agent, a switched model or "Agent default" (its first listed, never Settings'); then Settings' default
    /// for that agent, the thread's workspace's before Main's; then its first listed. An agent the registry does not
    /// list gets none.
    #[test]
    fn a_turn_nobody_passed_a_model_to_runs_the_threads_order() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("T", "claude", None).unwrap();
        let ran = |agent: &str| thread_default(&s, t, agent).map(|m| m.model);
        let first = crate::providers::registry()
            .provider("claude")
            .unwrap()
            .models[0]
            .id
            .clone();
        assert_eq!(
            ran("claude"),
            Some(first.clone()),
            "nothing set: the first listed"
        );
        let set = |w: Option<&str>, p: &str, m: &str| {
            let v = serde_json::json!({ "default_model": { "provider": p, "model": m } });
            s.app_settings_set(w, &v).unwrap();
        };
        set(None, "codex", "gpt-6-sol");
        assert_eq!(
            ran("claude"),
            Some(first.clone()),
            "another agent's default"
        );
        set(None, "claude", "sonnet");
        assert_eq!(
            ran("claude").as_deref(),
            Some("sonnet"),
            "Settings' default"
        );
        let w = s.create_workspace("Studio", "me").unwrap().id;
        s.set_thread_workspace(t, &w).unwrap();
        set(Some(&w), "claude", "haiku");
        assert_eq!(
            ran("claude").as_deref(),
            Some("haiku"),
            "the workspace's own before Main's"
        );
        s.turn_switch_model(t, "codex", "gpt-6-luna", None).unwrap();
        assert_eq!(
            ran("claude").as_deref(),
            Some("haiku"),
            "a pick for another agent"
        );
        s.turn_switch_model(t, "claude", "opus", None).unwrap();
        assert_eq!(
            ran("claude").as_deref(),
            Some("opus"),
            "the thread's switched model"
        );
        s.turn_clear_model(t, "claude").unwrap();
        assert_eq!(
            ran("claude"),
            Some(first),
            "Agent default: the first listed, never Settings'"
        );
        assert_eq!(ran("fakepeer"), None, "an agent the registry does not list");
    }

    /// Settings' default as a run reads it: a thread in a workspace that sets its own reads the workspace's, one in a
    /// workspace that sets none inherits Main's, and a thread in no workspace reads Main's. Settings keeps no level with
    /// it (only `provider` and `model` are taken), so its level is none and the model's recommended one runs.
    #[test]
    fn settings_model_reads_the_threads_workspace_then_main() {
        let s = Store::memory_db().unwrap();
        let set = |w: Option<&str>, p: &str, m: &str| {
            let v = serde_json::json!({ "default_model": { "provider": p, "model": m } });
            s.app_settings_set(w, &v).unwrap();
        };
        let own = s.create_workspace("Studio", "me").unwrap().id;
        let bare = s.create_workspace("Lab", "me").unwrap().id;
        set(None, "claude", "sonnet");
        set(Some(&own), "codex", "gpt-6-sol");
        let thread = |w: Option<&str>| {
            let t = s.create_thread("T", "claude", None).unwrap();
            if let Some(w) = w {
                s.set_thread_workspace(t, w).unwrap();
            }
            t
        };
        let read = |t: i64| settings_model(&s, Some(t)).map(|(p, m)| (p, m.model, m.effort));
        let is = |p: &str, m: &str| Some((p.to_string(), m.to_string(), None));
        assert_eq!(
            read(thread(Some(&own))),
            is("codex", "gpt-6-sol"),
            "the workspace's own"
        );
        assert_eq!(
            read(thread(Some(&bare))),
            is("claude", "sonnet"),
            "a workspace with none: Main's"
        );
        let main = s.create_thread("T", "claude", None).unwrap();
        assert_eq!(
            s.thread_workspace(main)
                .unwrap()
                .as_deref()
                .filter(|w| *w == own || *w == bare),
            None
        );
        assert_eq!(read(main), is("claude", "sonnet"), "Main's");
        let with_level = serde_json::json!({ "default_model": { "provider": "claude", "model": "opus", "effort": "high" } });
        assert!(
            s.app_settings_set(None, &with_level).is_err(),
            "Settings keeps no level with its default"
        );
    }

    /// Build a thread with `total` messages, plus replies, reactions, products and edited files
    /// spread across the thread, returning `(thread_id, page_lo, page_hi, page_since, page_until)`.
    fn build_large_chat_thread(s: &Store, total: usize) -> (i64, i64, i64, i64, i64) {
        let t = s.create_thread("Large", "claude", None).unwrap();
        let sub = s.create_thread("Sub", "claude", Some(t)).unwrap();
        let edit_step = |path: &str| {
            serde_json::json!({
                "type": "step", "kind": "edit", "label": "Edited",
                "target": path, "status": "done"
            })
            .to_string()
        };
        s.add_message(sub, "agent", "step", &edit_step("/repo/sub_edited.rs"))
            .unwrap();
        let mut ids = Vec::with_capacity(total);
        for i in 0..total {
            let id = match i % 10 {
                0 => s
                    .add_message_by(t, "user", "text", &format!("row-{i:05}"), Some("me"))
                    .unwrap(),
                1 => s
                    .add_message_by(
                        t,
                        "agent",
                        "step",
                        &edit_step(&format!("/repo/file-{i:05}.rs")),
                        Some("agent:claude"),
                    )
                    .unwrap(),
                2 if !ids.is_empty() => {
                    let target = ids[ids.len() - 1];
                    s.note_reply(t, target, "me").unwrap();
                    s.add_message_by(t, "user", "text", &format!("reply-{i:05}"), Some("me"))
                        .unwrap()
                }
                _ => s
                    .add_message_by(
                        t,
                        "agent",
                        "text",
                        &format!("row-{i:05}"),
                        Some("agent:claude"),
                    )
                    .unwrap(),
            };
            ids.push(id);
            if i % 10 == 4 {
                s.toggle_reaction(t, id, "me", "👍").unwrap();
            }
            if i % 10 == 5 {
                let ts = 1_700_000_000_000i64 + (i as i64) * 1000;
                s.conn
                    .execute(
                        "INSERT INTO artifacts(thread_id,key,version,title,path,kind,language,content,created_at) \
                         VALUES(?1,?2,1,?3,?4,'doc','markdown','body',?5)",
                        params![t, format!("doc-{i:05}.md"), format!("Doc {i}"), format!("/repo/doc-{i:05}.md"), ts],
                    )
                    .unwrap();
            }
        }
        let all = s.messages_before(t, i64::MAX, 150).unwrap();
        let lo = all.first().unwrap().id;
        let hi = all.last().unwrap().id;
        let since = 1_700_000_000_000i64 + ((total.saturating_sub(150)) as i64) * 1000;
        (t, lo, hi, since, i64::MAX)
    }

    #[test]
    fn thread_products_in_stays_bounded_on_5k_rows() {
        let mut s_small = Store::memory_db().unwrap();
        let (t_s, lo_s, hi_s, since_s, until_s) = build_large_chat_thread(&s_small, 500);
        let mut s_large = Store::memory_db().unwrap();
        let (t_l, lo_l, hi_l, since_l, until_l) = build_large_chat_thread(&s_large, 5_000);

        let measure = |s: &mut Store,
                       label: &str,
                       t: i64,
                       lo: i64,
                       hi: i64,
                       since: i64,
                       until: i64| {
            let st_authors = s.count_steps().unwrap();
            let a = s.message_authors_in(t, lo, hi).unwrap();
            let authors_steps = st_authors.get();
            drop(st_authors);

            let st_prod = s.count_steps().unwrap();
            let p = s.thread_products_in(t, since, until).unwrap();
            let prod_steps = st_prod.get();
            drop(st_prod);

            let st_edit = s.count_steps().unwrap();
            let e = s.edited_files(t).unwrap();
            let edit_steps = st_edit.get();
            drop(st_edit);

            let st_rep = s.count_steps().unwrap();
            let r = s.thread_replies(t).unwrap();
            let rep_steps = st_rep.get();
            drop(st_rep);

            let st_rx = s.count_steps().unwrap();
            let rx = s.thread_reactions(t, "me").unwrap();
            let rx_steps = st_rx.get();
            drop(st_rx);

            eprintln!(
                "PROBE {label}: authors=({} rows, {} steps) products=({} rows, {} steps) edited=({} rows, {} steps) replies=({} rows, {} steps) reactions=({} rows, {} steps)",
                a.len(),
                authors_steps,
                p.len(),
                prod_steps,
                e.len(),
                edit_steps,
                r.len(),
                rep_steps,
                rx.len(),
                rx_steps
            );
            prod_steps
        };

        let prod_small = measure(&mut s_small, "500", t_s, lo_s, hi_s, since_s, until_s);
        let prod_large = measure(&mut s_large, "5000", t_l, lo_l, hi_l, since_l, until_l);
        assert!(
            prod_large <= prod_small * 2 + 200,
            "thread_products_in scaled linearly with thread size: 500-row={prod_small} steps vs 5000-row={prod_large} steps (missing index on artifacts(thread_id, created_at, id))"
        );
    }

    #[test]
    fn ranged_chat_queries_match_whole_thread_and_stay_bounded_on_5k_rows() {
        let mut s_small = Store::memory_db().unwrap();
        let (t_s, lo_s, hi_s, since_s, until_s) = build_large_chat_thread(&s_small, 500);
        let mut s_large = Store::memory_db().unwrap();
        let (t_l, lo_l, hi_l, since_l, until_l) = build_large_chat_thread(&s_large, 5_000);

        // Verify EXPLAIN QUERY PLAN uses the v54 indexes with no temp B-tree sort.
        let plan = |s: &Store, sql: &str| -> String {
            let mut st = s
                .conn
                .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
                .unwrap();
            st.query_map([], |r| r.get::<_, String>(3))
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap()
                .join(" | ")
        };
        let p_prod = plan(
            &s_large,
            "SELECT key,title,path,kind,created_at FROM artifacts WHERE thread_id=1 AND created_at>0 AND created_at<=10 ORDER BY created_at,id",
        );
        assert!(
            p_prod.contains("artifacts_thread_at") && !p_prod.contains("TEMP B-TREE"),
            "thread_products_in plan: {p_prod}"
        );
        let p_rep = plan(
            &s_large,
            "SELECT id,kind,body FROM messages WHERE thread_id=1 AND id>=10 AND id<=20 AND (kind='reply' OR (kind='text' AND role='user')) ORDER BY id",
        );
        assert!(
            p_rep.contains("messages_thread_reply_stream") && !p_rep.contains("TEMP B-TREE"),
            "thread_replies_in plan: {p_rep}"
        );
        let p_rx = plan(
            &s_large,
            "SELECT author,body FROM messages WHERE thread_id=1 AND kind='reaction' AND json_valid(body) AND json_extract(body,'$.message')>=10 AND json_extract(body,'$.message')<=20 ORDER BY json_extract(body,'$.message'),id",
        );
        assert!(
            p_rx.contains("messages_thread_reaction_msg") && !p_rx.contains("TEMP B-TREE"),
            "thread_reactions_in plan: {p_rx}"
        );
        let p_edit = plan(
            &s_large,
            "SELECT 1 FROM messages WHERE thread_id=1 AND kind='step' AND json_valid(body) AND json_extract(body,'$.kind')='edit' AND json_extract(body,'$.label')='Edited' AND json_extract(body,'$.target') IS NOT NULL AND json_extract(body,'$.target')='/a.rs' LIMIT 1",
        );
        assert!(
            p_edit.contains("messages_thread_edited_target"),
            "edited_files_for plan: {p_edit}"
        );
        let p_card = plan(
            &s_large,
            "SELECT body FROM messages WHERE thread_id=1 AND id>10 AND kind='card_answer' ORDER BY id",
        );
        assert!(
            p_card.contains("messages_thread_card_answer"),
            "card_picks_after plan: {p_card}"
        );

        // Compare ranged steps on 500 vs 5,000 rows for every per-page query.
        let paths = vec![
            "/repo/file-00011.rs".to_string(),
            "/repo/sub_edited.rs".to_string(),
            "/repo/never_edited.md".to_string(),
        ];
        let measure_ranged = |s: &mut Store,
                              label: &str,
                              t: i64,
                              lo: i64,
                              hi: i64,
                              since: i64,
                              until: i64| {
            let st_a = s.count_steps().unwrap();
            let a = s.message_authors_in(t, lo, hi).unwrap();
            let a_steps = st_a.get();
            drop(st_a);

            let st_p = s.count_steps().unwrap();
            let p = s.thread_products_in(t, since, until).unwrap();
            let p_steps = st_p.get();
            drop(st_p);

            let st_e = s.count_steps().unwrap();
            let e = s.edited_files_for(t, &paths).unwrap();
            let e_steps = st_e.get();
            drop(st_e);

            let st_r = s.count_steps().unwrap();
            let r = s.thread_replies_in(t, lo, hi).unwrap();
            let r_steps = st_r.get();
            drop(st_r);

            let st_rx = s.count_steps().unwrap();
            let rx = s.thread_reactions_in(t, "me", lo, hi).unwrap();
            let rx_steps = st_rx.get();
            drop(st_rx);

            let st_c = s.count_steps().unwrap();
            let _c = s.card_picks_after(t, lo).unwrap();
            let c_steps = st_c.get();
            drop(st_c);

            eprintln!(
                    "PROBE_RANGED {label}: authors=({} rows, {a_steps} steps) products=({} rows, {p_steps} steps) edited=({} rows, {e_steps} steps) replies=({} rows, {r_steps} steps) reactions=({} rows, {rx_steps} steps) card_picks=({c_steps} steps)",
                    a.len(),
                    p.len(),
                    e.len(),
                    r.len(),
                    rx.len(),
                );
            (a_steps, p_steps, e_steps, r_steps, rx_steps, c_steps)
        };

        let small = measure_ranged(&mut s_small, "500", t_s, lo_s, hi_s, since_s, until_s);
        let large = measure_ranged(&mut s_large, "5000", t_l, lo_l, hi_l, since_l, until_l);
        assert!(
            large.1 <= small.1 * 2 + 200,
            "products_in: {small:?} vs {large:?}"
        );
        assert!(
            large.2 <= small.2 * 2 + 200,
            "edited_files_for: {small:?} vs {large:?}"
        );
        assert!(
            large.3 <= small.3 * 2 + 200,
            "thread_replies_in: {small:?} vs {large:?}"
        );
        assert!(
            large.4 <= small.4 * 2 + 200,
            "thread_reactions_in: {small:?} vs {large:?}"
        );
        assert!(
            large.5 <= small.5 * 2 + 200,
            "card_picks_after: {small:?} vs {large:?}"
        );

        // Exact parity against whole-thread methods on the 5,000-row thread.
        let full_replies: std::collections::BTreeMap<i64, i64> = s_large
            .thread_replies(t_l)
            .unwrap()
            .into_iter()
            .filter(|(k, _)| *k >= lo_l && *k <= hi_l)
            .collect();
        assert_eq!(
            s_large.thread_replies_in(t_l, lo_l, hi_l).unwrap(),
            full_replies
        );

        let full_reactions: std::collections::BTreeMap<i64, Vec<Reaction>> = s_large
            .thread_reactions(t_l, "me")
            .unwrap()
            .into_iter()
            .filter(|(k, _)| *k >= lo_l && *k <= hi_l)
            .collect();
        assert_eq!(
            s_large.thread_reactions_in(t_l, "me", lo_l, hi_l).unwrap(),
            full_reactions
        );

        let full_edited: std::collections::HashSet<String> =
            s_large.edited_files(t_l).unwrap().into_iter().collect();
        let expected_edited: Vec<String> = paths
            .iter()
            .filter(|p| full_edited.contains(p.as_str()))
            .cloned()
            .collect();
        assert_eq!(
            s_large.edited_files_for(t_l, &paths).unwrap(),
            expected_edited
        );
        assert_eq!(
            expected_edited,
            ["/repo/file-00011.rs", "/repo/sub_edited.rs"]
        );
        assert!(s_large.edited_files_for(t_l, &[]).unwrap().is_empty());

        // Boundary reply test: reply event at `from - 1` right before user text at `from`.
        let b_target = s_large
            .add_message(t_l, "agent", "text", "quote-me")
            .unwrap();
        s_large.note_reply(t_l, b_target, "me").unwrap();
        let b_line = s_large
            .add_message(t_l, "user", "text", "answering")
            .unwrap();
        assert_eq!(
            s_large
                .thread_replies_in(t_l, b_line, b_line)
                .unwrap()
                .get(&b_line),
            Some(&b_target),
            "reply event sitting just before `from` still pairs with `from`"
        );
        // Late reaction test: reaction appended after `b_line` targeting early message `b_target`.
        s_large.toggle_reaction(t_l, b_target, "me", "🚀").unwrap();
        assert_eq!(
            s_large
                .thread_reactions_in(t_l, "me", b_target, b_target)
                .unwrap()[&b_target][0]
                .emoji,
            "🚀",
            "late reaction targeting an earlier message is found when reading that message's range"
        );
    }
}
