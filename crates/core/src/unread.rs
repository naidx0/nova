//! What the person has not seen in a thread, and the replies a message drew (docs/redesign/GAPS.md 2.1): the sidebar's
//! unread counts and "12 replies, last reply 2m ago" under a message. Read from `messages`; the only state kept is the
//! newest message the person has seen in each thread (`thread_seen`, schema 36).
use crate::changes::Change;
use crate::chatapi::ApiError;
use crate::store::{now, Store};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use serde_json::Value;

/// Rows read per thread at most: a thread unseen for longer counts what fits.
const ROWS_MAX: i64 = 5000;
const PREVIEW_CHARS: usize = 140;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Unread {
    pub thread_id: i64,
    pub unread: usize,
    pub last_seen_id: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReplyPreview {
    pub thread_id: i64,
    pub who: String,
    pub text: String,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Replies {
    pub message_id: i64,
    pub replies: usize,
    pub last_reply_at: Option<i64>,
    pub thread_ids: Vec<i64>,
    /// The newest reply of each thread, newest first (every side thread lists, Slack-style).
    pub preview: Vec<ReplyPreview>,
}

/// The newest message of a thread ([`Store::last_message`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LastSaid {
    /// The member who said it; `None` for the person in their own thread or an unsigned agent.
    pub author: Option<String>,
    /// A person said it, not an agent.
    pub person: bool,
    pub text: String,
    /// When it started: its first row's time, which a streamed reply keeps through its fold.
    pub at: i64,
    /// The thread's newest text or turn-end row when it was read: how far a screen showing it has shown.
    pub id: i64,
}

/// One message as a person reads it.
pub(crate) struct Said {
    /// The newest row the message joined (`msg:` items mark the thread seen to it).
    pub(crate) id: i64,
    pub(crate) person: bool,
    pub(crate) author: Option<String>,
    pub(crate) text: String,
    pub(crate) at: i64,
}

pub(crate) fn text_of(body: &str) -> String {
    match crate::json_from_str::<Value>(body) {
        Ok(v) if v["type"] == "text" => v["delta"].as_str().unwrap_or_default().to_string(),
        _ => body.to_string(),
    }
}

impl Store {
    /// A thread's text and turn-end rows after `after` (the first [`ROWS_MAX`], or with `tail` the newest), as
    /// messages: each person's text is one message; an agent's streamed rows are one until its turn ends (`exit`), a
    /// person speaks, or another author starts.
    pub(crate) fn said(
        &self,
        thread_id: i64,
        after: i64,
        tail: bool,
    ) -> rusqlite::Result<Vec<Said>> {
        let order = if tail { "DESC" } else { "ASC" };
        let mut st = self.conn.prepare_cached(&format!(
            "SELECT id, role, kind, author, body, created_at FROM (SELECT id, role, kind, author, body, created_at
             FROM messages WHERE thread_id=?1 AND id>?2 AND kind IN ('text','exit') ORDER BY id {order} LIMIT ?3)
             ORDER BY id"
        ))?;
        let rows = st.query_map(params![thread_id, after, ROWS_MAX], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
            ))
        })?;
        let mut out: Vec<Said> = vec![];
        let mut open = false;
        for row in rows {
            let (id, role, kind, author, body, at) = row?;
            if kind == "exit" {
                open = false;
                continue;
            }
            let person = role == "user";
            let joins = open && !person && out.last().is_some_and(|l| l.author == author);
            match out.last_mut() {
                Some(l) if joins => {
                    l.text.push_str(&text_of(&body));
                    l.id = id;
                    l.at = at;
                }
                _ => {
                    let text = text_of(&body);
                    out.push(Said {
                        id,
                        person,
                        author,
                        text,
                        at,
                    })
                }
            }
            open = !person;
        }
        Ok(out)
    }

    pub(crate) fn last_seen(&self, thread_id: i64) -> rusqlite::Result<i64> {
        Ok(self
            .conn
            .query_row(
                "SELECT last_seen_id FROM thread_seen WHERE thread_id=?1",
                [thread_id],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0))
    }

    /// Counts unread messages after `after` without reading message bodies or parsing JSON.
    fn count_unread(&self, thread_id: i64, after: i64) -> rusqlite::Result<usize> {
        let mut st = self.conn.prepare_cached(
            "SELECT role, kind, author FROM messages
             WHERE thread_id=?1 AND id>?2 AND kind IN ('text','exit') ORDER BY id ASC LIMIT ?3",
        )?;
        let rows = st.query_map(params![thread_id, after, ROWS_MAX], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })?;
        let mut open = false;
        let mut last_author: Option<String> = None;
        let mut count = 0usize;
        for row in rows {
            let (role, kind, author) = row?;
            if kind == "exit" {
                open = false;
                continue;
            }
            let person = role == "user";
            let joins = open && !person && last_author == author;
            if !joins {
                // The person's own words are never news to them: unsigned in their own thread, or signed `me` (the
                // composer signs a thread's first message so; Activity reads it as theirs too).
                let own = person && (author.is_none() || author.as_deref() == Some("me"));
                if !own {
                    count += 1;
                }
                last_author = author;
            }
            open = !person;
        }
        Ok(count)
    }

    fn unread_of(&self, thread_id: i64) -> rusqlite::Result<Unread> {
        let last_seen_id = self.last_seen(thread_id)?;
        let unread = self.count_unread(thread_id, last_seen_id)?;
        Ok(Unread {
            thread_id,
            unread,
            last_seen_id,
        })
    }

    /// Unread messages per thread: the given ones, else every thread that is not a side thread.
    pub fn thread_unread(&self, thread_ids: Option<&[i64]>) -> rusqlite::Result<Vec<Unread>> {
        if let Some(ids) = thread_ids {
            return ids.iter().map(|&id| self.unread_of(id)).collect();
        }
        // One pass over top-level threads: seen threads with no newer text row skip `count_unread`.
        let mut st = self.conn.prepare_cached(&format!(
            "SELECT t.id, COALESCE(s.last_seen_id, 0),
                    EXISTS(SELECT 1 FROM messages m
                           WHERE m.thread_id=t.id AND m.id>COALESCE(s.last_seen_id, 0) AND m.kind='text')
             FROM threads t
             LEFT JOIN thread_seen s ON s.thread_id=t.id
             WHERE t.parent_id IS NULL AND {}
             ORDER BY t.id",
            crate::memlayers::oplog::not_dropped("t.id")
        ))?;
        let rows: Vec<(i64, i64, bool)> = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0)))?
            .collect::<rusqlite::Result<_>>()?;
        drop(st);
        rows.into_iter()
            .map(|(thread_id, last_seen_id, has_new)| {
                let unread = if has_new {
                    self.count_unread(thread_id, last_seen_id)?
                } else {
                    0
                };
                Ok(Unread {
                    thread_id,
                    unread,
                    last_seen_id,
                })
            })
            .collect()
    }

    /// The newest agent message of a thread as a person reads it (1236): its streamed text rows joined, each decoded
    /// from its stored `{"type":"text","delta":..}` (a reply folds into one such row when its turn ends). Rows the
    /// person wrote after it are passed over; `None` when no agent has spoken.
    pub fn last_reply(&self, thread_id: i64) -> rusqlite::Result<Option<String>> {
        self.newest_words(thread_id, "")
    }

    /// The words the newest agent message ended on, for a thread's sidebar line: [`Store::last_reply`] from the run's
    /// last step on, and from where the phase its words declare changes (Codex's narration, then the answer with no step
    /// between). What it said on the way to a tool call ("Let me look at the folder first.") is its work's, not its
    /// answer. A run that ends on a step, or says only blanks after it, gives its words before that step.
    pub fn last_answer(&self, thread_id: i64) -> rusqlite::Result<Option<String>> {
        self.newest_words(thread_id, "step")
    }

    /// A thread's newest agent text rows, joined: back to the row before them that is a turn's end, another author's
    /// words or of kind `cut` (`""`: no such kind).
    fn newest_words(&self, thread_id: i64, cut: &str) -> rusqlite::Result<Option<String>> {
        let mut st = self.conn.prepare_cached(
            "SELECT role, kind, author, body FROM messages
             WHERE thread_id=?1 AND kind IN ('text','exit',?3) ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = st.query_map(params![thread_id, ROWS_MAX, cut], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        let mut who: Option<Option<String>> = None;
        let mut parts: Vec<String> = vec![];
        // The phase the words read so far declare; only an answer (a cut) ends where it changes.
        let mut said: Option<crate::TextPhase> = None;
        let phase = |body: &str| match crate::json_from_str::<Value>(body) {
            Ok(v) if !cut.is_empty() => crate::TextPhase::of_wire(&v["phase"]),
            _ => None,
        };
        for row in rows {
            let (role, kind, author, body) = row?;
            let agent_text = role == "agent" && kind == "text";
            if !cut.is_empty()
                && agent_text
                && !parts.is_empty()
                && crate::json_from_str::<Value>(&body).is_ok_and(|v| {
                    v["reply_end"] == true || (v["delta"] == "" && v["phase"].is_string())
                })
            {
                break;
            }
            match &who {
                None if agent_text => {
                    said = phase(&body);
                    parts.push(text_of(&body));
                    who = Some(author);
                }
                None => {}
                Some(a)
                    if agent_text
                        && *a == author
                        && !crate::TextPhase::continues(said, phase(&body)) =>
                {
                    break
                }
                Some(a) if agent_text && *a == author => {
                    said = said.or(phase(&body));
                    parts.push(text_of(&body))
                }
                // Only blanks since the cut: the words before it.
                Some(_) if kind == cut && parts.iter().all(|p| p.trim().is_empty()) => {
                    parts.clear();
                    who = None;
                }
                Some(_) => break,
            }
        }
        Ok(who.map(|_| parts.into_iter().rev().collect()))
    }

    /// The newest message of a thread whoever said it, the person included (a channel's sidebar line). `None` when
    /// nothing has been said. The last of [`Store::said`]'s tail, read newest row first and only back to where that
    /// message starts: the sidebar asks it of every thread, so it never reads a whole thread.
    pub fn last_said(&self, thread_id: i64) -> rusqlite::Result<Option<String>> {
        Ok(self.last_message(thread_id)?.map(|m| m.text))
    }

    /// [`Store::last_said`] with who said it, when it started, and the newest row read.
    pub fn last_message(&self, thread_id: i64) -> rusqlite::Result<Option<LastSaid>> {
        let mut st = self.conn.prepare_cached(
            "SELECT role, kind, author, body, created_at, id FROM messages
             WHERE thread_id=?1 AND kind IN ('text','exit') ORDER BY id DESC LIMIT ?2",
        )?;
        let mut rows = st.query(params![thread_id, ROWS_MAX])?;
        // The newest row read, when the message so far started, and the agent whose streamed rows make it.
        let (mut at, mut id) = (0, 0);
        let mut by: Option<Option<String>> = None;
        let mut parts: Vec<String> = vec![];
        let mut person = false;
        while let Some(r) = rows.next()? {
            let (role, kind, author): (String, String, Option<String>) =
                (r.get(0)?, r.get(1)?, r.get(2)?);
            if id == 0 {
                id = r.get(5)?;
            }
            if kind == "exit" {
                // A turn's end after the message ends nothing; one before it is where it starts.
                if by.is_some() {
                    break;
                }
                continue;
            }
            let from_person = role == "user";
            match &by {
                None => {
                    parts.push(text_of(&r.get::<_, String>(3)?));
                    at = r.get(4)?;
                    // A person's text is a message of its own.
                    if from_person {
                        person = true;
                        by = Some(author);
                        break;
                    }
                    by = Some(author);
                }
                Some(a) if !from_person && *a == author => {
                    parts.push(text_of(&r.get::<_, String>(3)?));
                    at = r.get(4)?;
                }
                Some(_) => break,
            }
        }
        Ok(by.map(|author| LastSaid {
            author,
            person,
            text: parts.into_iter().rev().collect(),
            at,
            id,
        }))
    }

    /// The person has seen `thread_id` up to `message_id` (its newest message when absent). The mark never moves back.
    /// A `message_id` no longer stored (folded away since it was shown) marks up to the thread's newest message before it.
    pub fn thread_mark_seen(
        &self,
        thread_id: i64,
        message_id: Option<i64>,
    ) -> Result<Unread, ApiError> {
        if self.thread(thread_id)?.is_none() {
            return Err(ApiError::not_found(format!(
                "There is no thread {thread_id}."
            )));
        }
        let upto: i64 = match message_id {
            Some(m) => match self
                .conn
                .query_row("SELECT thread_id FROM messages WHERE id=?1", [m], |r| {
                    r.get::<_, i64>(0)
                })
                .optional()?
            {
                Some(t) if t == thread_id => m,
                Some(_) => {
                    return Err(ApiError::invalid(format!(
                        "Message {m} is not in thread {thread_id}."
                    )))
                }
                // Gone since the person was shown it (a reply's pieces fold into its last row): the thread's newest
                // message before it, never one that came after.
                None => self.conn.query_row(
                    "SELECT COALESCE(MAX(id),0) FROM messages WHERE thread_id=?1 AND id<?2",
                    params![thread_id, m],
                    |r| r.get(0),
                )?,
            },
            None => self.conn.query_row(
                "SELECT COALESCE(MAX(id),0) FROM messages WHERE thread_id=?1",
                [thread_id],
                |r| r.get(0),
            )?,
        };
        self.conn.execute(
            "INSERT INTO thread_seen(thread_id,last_seen_id,seen_at) VALUES(?1,?2,?3)
             ON CONFLICT(thread_id) DO UPDATE SET last_seen_id=MAX(last_seen_id,excluded.last_seen_id),seen_at=excluded.seen_at",
            params![thread_id, upto, now()],
        )?;
        self.changed(Change::Unread { thread_id });
        Ok(self.unread_of(thread_id)?)
    }

    /// Mark as unread (the thread's right-click menu, as T3 Code has it): the newest message that is news to the person
    /// (anything but their own words in their own thread) is unread again, so the row reads bold with one new message.
    /// The only call that moves the seen mark back. With no such message nothing changes and the count stays 0.
    pub fn thread_mark_unread(&self, thread_id: i64) -> Result<Unread, ApiError> {
        if self.thread(thread_id)?.is_none() {
            return Err(ApiError::not_found(format!(
                "There is no thread {thread_id}."
            )));
        }
        let said = self.said(thread_id, 0, true)?;
        let news = |s: &Said| !(s.person && s.author.is_none());
        if let Some(i) = said.iter().rposition(news) {
            // Seen up to the message before it; a message that starts the window is seen up to its own last row but one.
            let upto = match i.checked_sub(1) {
                Some(j) => said[j].id,
                None => said[i].id - 1,
            };
            self.conn.execute(
                "INSERT INTO thread_seen(thread_id,last_seen_id,seen_at) VALUES(?1,?2,?3)
                 ON CONFLICT(thread_id) DO UPDATE SET last_seen_id=excluded.last_seen_id,seen_at=excluded.seen_at",
                params![thread_id, upto, now()],
            )?;
            self.changed(Change::Unread { thread_id });
        }
        Ok(self.unread_of(thread_id)?)
    }

    /// Who a side thread speaks as: its pilot's name, else the model it was started on, else its agent.
    fn speaker(&self, thread_id: i64, agent: &str) -> rusqlite::Result<String> {
        let marks: Vec<(String, String)> = self
            .conn
            .prepare_cached(
                "SELECT kind, body FROM messages WHERE thread_id=?1 AND kind IN ('teammate','model') ORDER BY id LIMIT 4",
            )?
            .query_map([thread_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let pick = |kind: &str, key: &str| {
            marks.iter().filter(|(k, _)| k == kind).find_map(|(_, b)| {
                crate::json_from_str::<Value>(b).ok()?[key]
                    .as_str()
                    .map(String::from)
            })
        };
        Ok(pick("teammate", "name")
            .or_else(|| pick("model", "label"))
            .unwrap_or_else(|| agent.to_string()))
    }

    /// The replies each message drew: the side threads started in the turn that holds it (from the person's message that
    /// opened the turn to the next one), with their reply count, newest reply time and a preview of each.
    pub fn thread_replies_summary(&self, message_ids: &[i64]) -> Result<Vec<Replies>, ApiError> {
        use std::collections::HashMap;
        let mut out = Vec::with_capacity(message_ids.len());
        // Load child threads once per parent instead of scanning `threads` on every message id.
        let mut children_by_parent: HashMap<i64, Vec<(i64, String, Option<i64>)>> = HashMap::new();
        let mut side_cache: HashMap<i64, (usize, Option<i64>, Option<ReplyPreview>)> =
            HashMap::new();
        for &mid in message_ids {
            let thread: i64 = self
                .conn
                .prepare_cached("SELECT thread_id FROM messages WHERE id=?1")?
                .query_row([mid], |r| r.get(0))
                .optional()?
                .ok_or_else(|| ApiError::not_found(format!("There is no message {mid}.")))?;
            let children = match children_by_parent.entry(thread) {
                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    let list: Vec<(i64, String, Option<i64>)> = self
                        .conn
                        .prepare_cached(
                            "SELECT t.id, t.agent, (SELECT MIN(id) FROM messages WHERE thread_id=t.id)
                             FROM threads t WHERE t.parent_id=?1 ORDER BY t.id",
                        )?
                        .query_map([thread], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                        .collect::<rusqlite::Result<_>>()?;
                    e.insert(list)
                }
            };
            if children.is_empty() {
                out.push(Replies {
                    message_id: mid,
                    replies: 0,
                    last_reply_at: None,
                    thread_ids: vec![],
                    preview: vec![],
                });
                continue;
            }
            let (start, end): (i64, i64) = self
                .conn
                .prepare_cached(
                    "SELECT COALESCE((SELECT MAX(id) FROM messages WHERE thread_id=?1 AND role='user' AND kind='text' AND id<=?2),0),
                            COALESCE((SELECT MIN(id) FROM messages WHERE thread_id=?1 AND role='user' AND kind='text' AND id>?2),9223372036854775807)",
                )?
                .query_row(params![thread, mid], |r| Ok((r.get(0)?, r.get(1)?)))?;
            let sides: Vec<(i64, String)> = children
                .iter()
                .filter(|(_, _, first)| first.is_some_and(|m| m > start && m < end))
                .map(|(id, agent, _)| (*id, agent.clone()))
                .collect();
            let mut r = Replies {
                message_id: mid,
                replies: 0,
                last_reply_at: None,
                thread_ids: sides.iter().map(|(id, _)| *id).collect(),
                preview: vec![],
            };
            for (tid, agent) in &sides {
                let (cnt, last_at, preview) = match side_cache.entry(*tid) {
                    std::collections::hash_map::Entry::Occupied(e) => e.get().clone(),
                    std::collections::hash_map::Entry::Vacant(e) => {
                        let said = self.said(*tid, 0, false)?;
                        // A side thread opens with the words that started it; what follows are its replies.
                        let replies = &said[usize::from(said.first().is_some_and(|s| s.person))..];
                        let cnt = replies.len();
                        let last_at = replies.last().map(|s| s.at);
                        let preview = if let Some(last) = replies.iter().rev().find(|s| !s.person) {
                            let text = last.text.split_whitespace().collect::<Vec<_>>().join(" ");
                            Some(ReplyPreview {
                                thread_id: *tid,
                                who: self.speaker(*tid, agent)?,
                                text: text.chars().take(PREVIEW_CHARS).collect(),
                                at: last.at,
                            })
                        } else {
                            None
                        };
                        e.insert((cnt, last_at, preview)).clone()
                    }
                };
                r.replies += cnt;
                r.last_reply_at = r.last_reply_at.max(last_at);
                if let Some(p) = preview {
                    r.preview.push(p);
                }
            }
            r.preview
                .sort_by_key(|p| std::cmp::Reverse((p.at, p.thread_id)));
            out.push(r);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::Mutex;
    use std::sync::Arc;

    fn turn(s: &Store, t: i64, deltas: &[&str]) {
        s.add_text_events(t, &deltas.iter().map(|d| d.to_string()).collect::<Vec<_>>())
            .unwrap();
        s.add_message(t, "agent", "exit", "{}").unwrap();
    }

    /// Mark as unread brings back exactly the newest message that is news (a streamed answer counts once), skips the
    /// person's own words after it, and leaves a thread with nothing but the person's words at 0.
    #[test]
    fn mark_unread_brings_back_the_newest_news_and_nothing_of_the_persons_own() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("pricing", "claude", None).unwrap();
        s.add_message(t, "user", "text", "Draft three tiers")
            .unwrap();
        assert_eq!(
            s.thread_mark_unread(t).unwrap().unread,
            0,
            "only the person's own words: nothing to mark"
        );
        turn(&s, t, &["Three ", "tiers."]);
        turn(&s, t, &["Pricing ", "page ", "updated."]);
        s.add_message(t, "user", "text", "Thanks").unwrap();
        s.thread_mark_seen(t, None).unwrap();
        let u = s.thread_mark_unread(t).unwrap();
        assert_eq!(
            u.unread, 1,
            "the newest answer, streamed in three rows, is one unread message"
        );
        assert_eq!(
            s.thread_unread(Some(&[t])).unwrap()[0].unread,
            1,
            "and the sidebar's count reads it"
        );
        assert_eq!(
            s.thread_mark_seen(t, None).unwrap().unread,
            0,
            "Mark as read clears it again"
        );
        assert_eq!(s.thread_mark_unread(999).unwrap_err().code, "not_found");
    }

    /// A thread where the person said "hi" and nothing answered must not wear an unread mark: the composer signs the
    /// person's words `me`, and unsigned ones are theirs too.
    #[test]
    fn a_thread_holding_only_the_persons_own_words_is_not_unread() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("hi", "claude", None).unwrap();
        s.add_message_by(t, "user", "text", "hi", Some("me"))
            .unwrap();
        assert_eq!(
            s.thread_unread(Some(&[t])).unwrap()[0].unread,
            0,
            "his own words, signed me"
        );
        s.add_message_by(t, "user", "text", "Looks good", Some("kim"))
            .unwrap();
        assert_eq!(
            s.thread_unread(Some(&[t])).unwrap()[0].unread,
            1,
            "another person's words are news"
        );
    }

    #[test]
    fn unread_counts_messages_not_rows_and_the_seen_mark_only_moves_forward() {
        let mut s = Store::memory_db().unwrap();
        let seen = Arc::new(Mutex::new(vec![]));
        let to = seen.clone();
        // Only the changes this test is about: a message write also tells `thread://messages` (the sidebar's), which
        // `changes` tests on its own.
        s.set_change_hook(move |c| {
            if c.event() != "thread://messages" {
                to.lock().unwrap().push(c.clone())
            }
        });
        let t = s.create_thread("nova-pricing", "claude", None).unwrap();
        let other = s.create_thread("launch-film", "claude", None).unwrap();
        let mine = s
            .add_message(t, "user", "text", "Draft three tiers")
            .unwrap();
        assert_eq!(
            s.thread_unread(Some(&[t])).unwrap()[0].unread,
            0,
            "the person's own words"
        );
        turn(&s, t, &["Three ", "tiers, ", "free stays small."]);
        assert_eq!(
            s.thread_unread(Some(&[t])).unwrap()[0].unread,
            1,
            "one streamed answer"
        );
        turn(&s, t, &["Pricing page ", "updated."]);
        s.add_message_by(t, "assistant", "text", "Copy reviewed.", Some("mate:ada"))
            .unwrap();
        s.add_message_by(t, "user", "text", "Looks good", Some("kim"))
            .unwrap();
        let all = s.thread_unread(None).unwrap();
        assert_eq!(
            all.iter()
                .map(|u| (u.thread_id, u.unread))
                .collect::<Vec<_>>(),
            [(t, 4), (other, 0)]
        );

        let u = s.thread_mark_seen(t, None).unwrap();
        assert_eq!(u.unread, 0);
        let back = s.thread_mark_seen(t, Some(mine)).unwrap();
        assert_eq!(
            (back.unread, back.last_seen_id),
            (0, u.last_seen_id),
            "never moves back"
        );
        assert_eq!(
            s.thread_mark_seen(other, Some(mine)).unwrap_err().code,
            "invalid"
        );
        assert_eq!(s.thread_mark_seen(999, None).unwrap_err().code, "not_found");
        turn(&s, t, &["Done."]);
        assert_eq!(s.thread_unread(Some(&[t])).unwrap()[0].unread, 1);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                Change::Unread { thread_id: t },
                Change::Unread { thread_id: t }
            ]
        );
    }

    #[test]
    fn a_message_counts_the_side_threads_its_turn_started() {
        let s = Store::memory_db().unwrap();
        let chat = s.create_thread("nova-pricing", "claude", None).unwrap();
        s.add_message(chat, "user", "text", "@Researcher build the editor")
            .unwrap();
        let said = s.add_message(chat, "agent", "text", "On it.").unwrap();
        let ada: crate::teammates::Teammate = serde_json::from_value(
            serde_json::json!({ "id": "ada", "name": "Ada", "agent": "claude" }),
        )
        .unwrap();
        let one = s
            .create_thread("pricing-editor", "claude", Some(chat))
            .unwrap();
        s.add_message(one, "user", "text", "Build the editor")
            .unwrap();
        s.add_message(one, "agent", "teammate", &crate::teammates::marker(&ada))
            .unwrap();
        turn(&s, one, &["Editor saves ", "to the plans table."]);
        turn(&s, one, &["3 files changed."]);
        let two = s.create_thread("review", "claude", Some(chat)).unwrap();
        s.add_message(two, "user", "text", "Review the copy")
            .unwrap();
        s.add_message(
            two,
            "agent",
            "model",
            r#"{"type":"model","model":"sonnet","label":"Sonnet 4.5"}"#,
        )
        .unwrap();
        turn(&s, two, &["Copy reviewed. Two small fixes applied."]);
        let next = s
            .add_message(chat, "user", "text", "Now the email")
            .unwrap();
        let three = s.create_thread("email", "codex", Some(chat)).unwrap();
        s.add_message(three, "user", "text", "Draft the email")
            .unwrap();

        let r = s.thread_replies_summary(&[said, next]).unwrap();
        assert_eq!(
            (r[0].thread_ids.as_slice(), r[0].replies),
            ([one, two].as_slice(), 3)
        );
        assert_eq!(r[0].last_reply_at, Some(r[0].preview[0].at));
        let who: Vec<(&str, &str)> = r[0]
            .preview
            .iter()
            .map(|p| (p.who.as_str(), p.text.as_str()))
            .collect();
        assert_eq!(
            who,
            [
                ("Sonnet 4.5", "Copy reviewed. Two small fixes applied."),
                ("Ada", "3 files changed.")
            ]
        );
        assert_eq!(
            (r[1].thread_ids.as_slice(), r[1].replies, r[1].last_reply_at),
            ([three].as_slice(), 0, None)
        );
        assert!(r[1].preview.is_empty());
        assert_eq!(
            s.thread_replies_summary(&[424242]).unwrap_err().code,
            "not_found"
        );
    }

    #[test]
    fn threads_parent_index_backs_child_lookup_and_unread_skips_seen_threads() {
        let s = Store::memory_db().unwrap();
        let plan: String = s
            .conn
            .query_row(
                "EXPLAIN QUERY PLAN SELECT id FROM threads WHERE parent_id=?1",
                [1i64],
                |r| r.get(3),
            )
            .unwrap();
        assert!(
            plan.contains("threads_parent"),
            "expected index seek on threads_parent, got: {plan}"
        );
        let parent = s.create_thread("parent", "claude", None).unwrap();
        let empty = s.create_thread("empty", "claude", None).unwrap();
        assert!(!s.has_child_threads(parent).unwrap());
        let child = s.create_thread("side", "claude", Some(parent)).unwrap();
        assert!(s.has_child_threads(parent).unwrap());
        assert!(!s.has_child_threads(empty).unwrap());

        turn(&s, parent, &["hello ", "world"]);
        turn(&s, empty, &["seen message"]);
        s.thread_mark_seen(empty, None).unwrap();
        let all = s.thread_unread(None).unwrap();
        assert_eq!(all.len(), 2, "side thread {child} excluded");
        assert_eq!(
            all.iter().find(|u| u.thread_id == parent).unwrap().unread,
            1
        );
        assert_eq!(all.iter().find(|u| u.thread_id == empty).unwrap().unread, 0);
    }

    /// A run says a line before each tool call, then answers. A thread's sidebar line is the answer: it read the run's
    /// first words ("Let me look at the folder first."), because the reply was every text row of the turn joined, the
    /// steps between them unseen. Kept under a member's id (a Pilot in a coding thread) the same. A run that ends on a
    /// step, or says only blanks after it, gives its words before the step. Controls: a reply with no step reads
    /// whole, and `last_reply` still joins the turn.
    #[test]
    fn a_threads_last_answer_is_the_words_after_its_runs_last_step() {
        use crate::AgentEvent;
        let s = Store::memory_db().unwrap();
        let text = |d: &str| AgentEvent::Text {
            delta: d.into(),
            phase: None,
        };
        let step = |target: &str| -> AgentEvent {
            serde_json::from_value(serde_json::json!({
                "type": "step", "kind": "read", "label": "Read", "target": target, "status": "done"
            }))
            .unwrap()
        };
        let done = AgentEvent::Done {
            summary: String::new(),
        };
        let run = |by: Option<&str>, events: &[AgentEvent]| {
            let t = s.create_thread("t", "claude", None).unwrap();
            s.add_message(t, "user", "text", "research it").unwrap();
            for e in events {
                let id = s.keep_event(t, e).unwrap().unwrap();
                s.conn
                    .execute("UPDATE messages SET author=?2 WHERE id=?1", params![id, by])
                    .unwrap();
            }
            t
        };
        let narrated = [
            text("Let me look at the folder first."),
            step("a.rs"),
            text("Checking the notes next."),
            step("NOTES.md"),
            text("The brief "),
            text("is ready."),
            done.clone(),
        ];
        for by in [None, Some("mate:atlas")] {
            let t = run(by, &narrated);
            assert_eq!(
                s.last_answer(t).unwrap().as_deref(),
                Some("The brief is ready."),
                "{by:?}"
            );
            assert_eq!(
                s.last_reply(t).unwrap().as_deref(),
                Some("Let me look at the folder first.Checking the notes next.The brief is ready."),
                "{by:?}: the whole reply is unchanged"
            );
            // The person's next line is passed over, as in `last_reply`.
            s.add_message(t, "user", "text", "thanks").unwrap();
            assert_eq!(
                s.last_answer(t).unwrap().as_deref(),
                Some("The brief is ready.")
            );
        }
        let t = run(None, &[text("Looking."), step("a.rs"), done.clone()]);
        assert_eq!(
            s.last_answer(t).unwrap().as_deref(),
            Some("Looking."),
            "a run that ends on a step"
        );
        let t = run(
            None,
            &[text("Looking."), step("a.rs"), text("\n"), done.clone()],
        );
        assert_eq!(
            s.last_answer(t).unwrap().as_deref(),
            Some("Looking."),
            "only blanks after the step"
        );
        let t = run(None, &[text("All "), text("good."), done]);
        assert_eq!(s.last_answer(t).unwrap().as_deref(), Some("All good."));
        let quiet = s.create_thread("t", "claude", None).unwrap();
        assert_eq!(s.last_answer(quiet).unwrap(), None);
    }

    /// A thread's sidebar line is the answer its run declared, not the narration before it: Codex's commentary and the
    /// answer right after it, with no step between, read as the answer alone. `last_reply` still joins the turn.
    #[test]
    fn a_threads_last_answer_is_its_declared_answer_not_the_narration_before_it() {
        use crate::{AgentEvent, TextPhase};
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "codex", None).unwrap();
        s.add_message(t, "user", "text", "fix the parser").unwrap();
        for (delta, phase) in [
            ("Looking at the parser.", TextPhase::Commentary),
            ("\n\nThe parser is fixed.", TextPhase::FinalAnswer),
        ] {
            s.keep_event(
                t,
                &AgentEvent::Text {
                    delta: delta.into(),
                    phase: Some(phase),
                },
            )
            .unwrap();
        }
        assert_eq!(
            s.last_answer(t).unwrap().as_deref().map(str::trim),
            Some("The parser is fixed.")
        );
        assert_eq!(
            s.last_reply(t).unwrap().as_deref(),
            Some("Looking at the parser.\n\nThe parser is fixed.")
        );
    }

    /// A thread's last line is the newest message [`Store::said`] reads, whatever its tail: the person's own line, an
    /// agent's streamed rows back to a turn's end, another author or the person, turn ends after it, rows of another
    /// kind between them, a group chat's members (`assistant`, by author).
    #[test]
    fn last_said_is_the_newest_message_that_said_reads() {
        let s = Store::memory_db().unwrap();
        let line = |t: i64, role: &str, kind: &str, body: &str, by: Option<&str>| {
            s.add_message_by(t, role, kind, body, by).unwrap();
        };
        let new = || s.create_thread("t", "claude", None).unwrap();
        let empty = new();
        let person = new();
        line(person, "user", "text", "hello", None);
        let answered = new();
        line(answered, "user", "text", "research it", None);
        turn(&s, answered, &["The brief ", "is ready."]);
        let thanked = new();
        turn(&s, thanked, &["Done."]);
        line(thanked, "user", "text", "thanks", None);
        let streaming = new();
        line(streaming, "user", "text", "go", None);
        s.add_text_events(streaming, &["Work".into(), "ing".into()])
            .unwrap();
        let two_turns = new();
        turn(&s, two_turns, &["One."]);
        turn(&s, two_turns, &["Two."]);
        let handed = new();
        line(handed, "agent", "text", "From A.", Some("mate:a"));
        line(handed, "agent", "text", "From B.", Some("mate:b"));
        let group = new();
        line(group, "user", "text", "who is on it?", None);
        line(group, "assistant", "text", "On it. ", Some("mate:ada"));
        line(group, "assistant", "text", "Done.", Some("mate:ada"));
        let members = new();
        for who in ["mate:ada", "mate:wren", "mate:ada"] {
            line(members, "assistant", "text", who, Some(who));
        }
        let ended = new();
        line(ended, "user", "text", "bye", None);
        line(ended, "agent", "exit", "{}", None);
        line(ended, "agent", "exit", "{}", None);
        let stepped = new();
        line(stepped, "agent", "text", "Looking. ", None);
        line(stepped, "agent", "step", "{}", None);
        line(stepped, "agent", "text", "Found it.", None);
        let all = [
            empty, person, answered, thanked, streaming, two_turns, handed, group, members, ended,
            stepped,
        ];
        for t in all {
            assert_eq!(
                s.last_said(t).unwrap(),
                s.said(t, 0, true).unwrap().pop().map(|m| m.text),
                "thread {t}"
            );
        }
        let last = |t| s.last_said(t).unwrap();
        assert_eq!(last(empty), None);
        assert_eq!(last(person).as_deref(), Some("hello"));
        assert_eq!(last(answered).as_deref(), Some("The brief is ready."));
        assert_eq!(last(thanked).as_deref(), Some("thanks"));
        assert_eq!(last(streaming).as_deref(), Some("Working"));
        assert_eq!(last(two_turns).as_deref(), Some("Two."));
        assert_eq!(last(handed).as_deref(), Some("From B."));
        assert_eq!(last(group).as_deref(), Some("On it. Done."));
        assert_eq!(last(members).as_deref(), Some("mate:ada"));
        assert_eq!(last(ended).as_deref(), Some("bye"));
        assert_eq!(last(stepped).as_deref(), Some("Looking. Found it."));
    }

    /// A channel's or a Pilot's row says who spoke last and when: the newest message's author, whether the person said
    /// it, and the time of its newest row.
    #[test]
    fn last_message_says_who_spoke_last_and_when() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        assert_eq!(s.last_message(t).unwrap(), None);
        s.add_message_by(t, "user", "text", "hi how are you guys", Some("maya"))
            .unwrap();
        let said = s.last_message(t).unwrap().unwrap();
        assert_eq!(said.author.as_deref(), Some("maya"));
        assert!(said.person);
        assert_eq!(said.text, "hi how are you guys");
        s.add_message_by(t, "assistant", "text", "On it. ", Some("mate:ada"))
            .unwrap();
        s.add_message_by(t, "assistant", "text", "Done.", Some("mate:ada"))
            .unwrap();
        let said = s.last_message(t).unwrap().unwrap();
        assert_eq!(
            (said.author.as_deref(), said.person, said.text.as_str()),
            (Some("mate:ada"), false, "On it. Done.")
        );
        // Dated by its first row and named by its newest: the toast and the seen mark key on these.
        let (started, newest): (i64, i64) = s
            .conn
            .query_row(
                "SELECT MIN(created_at), MAX(id) FROM messages WHERE thread_id=?1 AND author='mate:ada'",
                [t],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((said.at, said.id), (started, newest));
    }

    /// A reply streams in as several rows and then folds into its last one with its first row's time. Through both, the
    /// message keeps the time it started, so neither a row that streams in nor the fold reads as a new message; its id
    /// is the newest row, which moves with every row and survives the fold.
    #[test]
    fn a_streamed_reply_keeps_its_start_while_it_streams_and_after_it_folds() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        s.add_message(t, "user", "text", "go").unwrap();
        s.add_text_events(t, &["The ".into()]).unwrap();
        s.conn
            .execute(
                "UPDATE messages SET created_at=1000 WHERE thread_id=?1 AND role='agent'",
                [t],
            )
            .unwrap();
        let first = s.last_message(t).unwrap().unwrap();
        assert_eq!(first.at, 1000);
        s.add_text_events(t, &["answer.".into()]).unwrap();
        let streaming = s.last_message(t).unwrap().unwrap();
        assert_eq!(streaming.text, "The answer.");
        assert_eq!(
            streaming.at, 1000,
            "a row that streams in is the same message"
        );
        assert!(streaming.id > first.id, "and moves its newest row");
        s.add_message(t, "agent", "exit", "{}").unwrap();
        crate::store::fold_ended_replies(&s.conn).unwrap();
        let rows: i64 = s
            .conn
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE thread_id=?1 AND role='agent' AND kind='text'",
                [t],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(rows, 1, "the reply folded");
        let folded = s.last_message(t).unwrap().unwrap();
        assert_eq!(
            (folded.text.as_str(), folded.at),
            ("The answer.", 1000),
            "the fold keeps the start"
        );
        assert!(folded.id >= streaming.id);
    }

    /// The app marks a thread seen up to the newest row it showed. A row folded away since reads as the thread's newest
    /// message before it, so the mark never passes what was on screen and a message that came after stays unread.
    #[test]
    fn seen_up_to_a_shown_row_that_is_gone_since() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        let first = s
            .add_message_by(t, "user", "text", "first", Some("maya"))
            .unwrap();
        let shown = s
            .add_message_by(t, "user", "text", "second", Some("maya"))
            .unwrap();
        s.add_message_by(t, "user", "text", "after the screen", Some("maya"))
            .unwrap();
        s.conn
            .execute("DELETE FROM messages WHERE id=?1", [shown])
            .unwrap();
        let u = s.thread_mark_seen(t, Some(shown)).unwrap();
        assert_eq!((u.last_seen_id, u.unread), (first, 1));
    }

    /// The sidebar asks every thread for its last line on each rebuild, so the line reads that message's rows, not
    /// the thread: a thread 2000 lines long costs the SQLite steps a short one with the same ending costs.
    #[test]
    fn last_said_reads_the_newest_message_not_the_whole_thread() {
        let mut s = Store::memory_db().unwrap();
        let thread = |s: &Store, lines: usize| {
            let t = s.create_thread("t", "claude", None).unwrap();
            for i in 0..lines {
                s.add_message(t, "user", "text", &format!("line {i}"))
                    .unwrap();
            }
            s.add_message(t, "user", "text", "ask").unwrap();
            turn(s, t, &["The ", "answer."]);
            t
        };
        let (short, long) = (thread(&s, 2), thread(&s, 2000));
        s.last_said(short).unwrap();
        let mut steps = |t| {
            let n = s.count_steps().unwrap();
            assert_eq!(s.last_said(t).unwrap().as_deref(), Some("The answer."));
            n.get()
        };
        let (few, many) = (steps(short), steps(long));
        assert!(
            many <= few,
            "the last line of a 2000-line thread took {many} steps, of a short one {few}"
        );
    }
}
