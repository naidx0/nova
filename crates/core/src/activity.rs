//! The Activity feed: one merged, time-ordered list for the Activity view. It is what the person has not seen plus
//! what still waits on them, read from `messages`, `held_approvals` and `thread_seen`: every message after a thread's
//! seen mark (a Mention when it @names the person, else a Reply), a reaction someone else left on the person's line,
//! a pilot's unanswered approval ask or a routine's held question, and a handoff a channel recorded. The person's
//! own words never appear; `activity_mark_seen` moves the seen marks.
use crate::chatapi::ApiError;
use crate::groupchat::{chat_id_of, mentions};
use crate::store::Store;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use serde_json::Value;

/// The most items one call returns.
pub const FEED_MAX: usize = 200;
/// A snippet's length cap, in characters; the line is whitespace-folded first.
const SNIPPET_CHARS: usize = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ActivityKind {
    Mention,
    Reply,
    Reaction,
    Approval,
    Handoff,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ActivityItem {
    /// `msg:<message id>` for an item a `messages` row is behind, `appr:<held_approvals id>` for a held question.
    pub id: String,
    pub kind: ActivityKind,
    pub thread_id: i64,
    /// The channel or direct message it happened in (the thread's title).
    pub place: String,
    /// The member id of who did it (`mate:<id>` for a pilot); `None` for the thread's own agent.
    pub author: Option<String>,
    /// One line, at most [`SNIPPET_CHARS`] characters.
    pub snippet: String,
    pub at: i64,
    /// Whether the person has not seen the row the item is behind (a pending approval stays listed once seen).
    pub unread: bool,
}

fn snippet(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(SNIPPET_CHARS)
        .collect()
}

/// `id`'s row number for a same-moment tiebreak (`msg:12` or `appr:7`).
fn seq(id: &str) -> i64 {
    id.rsplit(':')
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

/// Member id to display name for a thread's chat (empty for a thread with none).
fn member_names(s: &Store, thread_id: i64) -> Vec<(String, String)> {
    s.chat_members(&chat_id_of(thread_id))
        .unwrap_or_default()
        .into_iter()
        .map(|m| (m.id, m.name))
        .collect()
}

fn named<'a>(names: &'a [(String, String)], id: &'a str) -> &'a str {
    names
        .iter()
        .find(|(m, _)| m == id)
        .map(|(_, n)| n.as_str())
        .unwrap_or(id)
}

impl Store {
    /// The feed, newest first, at most `limit.min(FEED_MAX)` items: each message after its thread's seen mark
    /// (mention when it @names the person), each still-on reaction to the person's lines, every approval ask with no
    /// answer stored, each held question waiting, and each handoff row, all over threads that are not side threads.
    pub fn activity_feed(&self, limit: usize) -> rusqlite::Result<Vec<ActivityItem>> {
        let mut out = vec![];
        let threads: Vec<(i64, String)> = self
            .threads()?
            .into_iter()
            .filter(|t| t.parent_id.is_none())
            .map(|t| (t.id, t.title))
            .collect();
        for (tid, place) in threads {
            let last_seen = self.last_seen(tid)?;
            let me = self
                .chat_members(&chat_id_of(tid))
                .unwrap_or_default()
                .into_iter()
                .find(|m| m.id == "me")
                .map(|m| m.name);
            for s in self.said(tid, last_seen, false)? {
                let own = s.author.as_deref() == Some("me") || (s.person && s.author.is_none());
                if own {
                    continue;
                }
                let kind = match me.as_ref().is_some_and(|n| mentions(&s.text, n)) {
                    true => ActivityKind::Mention,
                    false => ActivityKind::Reply,
                };
                out.push(ActivityItem {
                    id: format!("msg:{}", s.id),
                    kind,
                    thread_id: tid,
                    place: place.clone(),
                    author: s.author,
                    snippet: snippet(&s.text),
                    at: s.at,
                    unread: true,
                });
            }
            self.feed_handoffs(tid, &place, last_seen, &mut out)?;
            self.feed_reactions(tid, &place, last_seen, &mut out)?;
            self.feed_asks(tid, &place, last_seen, &mut out)?;
        }
        self.feed_held(&mut out)?;
        crate::sort::by_key(&mut out, |i| std::cmp::Reverse((i.at, seq(&i.id))));
        out.truncate(limit.min(FEED_MAX));
        Ok(out)
    }

    /// Unread @mentions per top-level thread (for the sidebar badge): skips threads where the person is not a
    /// named `me` chat member or has no unseen text rows, avoiding the full activity feed scan.
    pub fn unread_mentions_by_thread(
        &self,
    ) -> rusqlite::Result<std::collections::HashMap<i64, u32>> {
        let mut st = self.conn.prepare_cached(
            "SELECT t.id, m.name, COALESCE(s.last_seen_id, 0)
             FROM chat_members m
             JOIN threads t ON m.chat_id = ('n' || t.id)
             LEFT JOIN thread_seen s ON s.thread_id = t.id
             WHERE m.id = 'me' AND t.parent_id IS NULL
               AND EXISTS(SELECT 1 FROM messages msg
                          WHERE msg.thread_id = t.id
                            AND msg.id > COALESCE(s.last_seen_id, 0)
                            AND msg.kind = 'text')",
        )?;
        let candidates: Vec<(i64, String, i64)> = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        drop(st);
        let mut out = std::collections::HashMap::new();
        for (tid, me, last_seen) in candidates {
            let mut count = 0u32;
            for s in self.said(tid, last_seen, false)? {
                let own = s.author.as_deref() == Some("me") || (s.person && s.author.is_none());
                if !own && mentions(&s.text, &me) {
                    count += 1;
                }
            }
            if count > 0 {
                out.insert(tid, count);
            }
        }
        Ok(out)
    }

    /// Each handoff row in the channel after its seen mark ("<from> handed <task> to <to>").
    fn feed_handoffs(
        &self,
        tid: i64,
        place: &str,
        last_seen: i64,
        out: &mut Vec<ActivityItem>,
    ) -> rusqlite::Result<()> {
        let mut st = self.conn.prepare_cached(
            "SELECT id, author, body, created_at FROM messages WHERE thread_id=?1 AND kind='handoff' AND id>?2 ORDER BY id",
        )?;
        let rows = st
            .query_map(params![tid, last_seen], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(st);
        if rows.is_empty() {
            return Ok(());
        }
        let names = member_names(self, tid);
        for (id, _author, body, at) in rows {
            let v: Value = crate::json_from_str(&body).unwrap_or_default();
            let (Some(from), Some(to)) = (v["from"].as_str(), v["to"].as_str()) else {
                continue;
            };
            if v["thread"].as_i64().is_none() {
                continue;
            }
            out.push(ActivityItem {
                id: format!("msg:{id}"),
                kind: ActivityKind::Handoff,
                thread_id: tid,
                place: place.into(),
                author: Some(from.into()),
                snippet: snippet(&format!(
                    "{} handed {} to {}",
                    named(&names, from),
                    v["task"].as_str().unwrap_or_default(),
                    named(&names, to)
                )),
                at,
                unread: true,
            });
        }
        Ok(())
    }

    /// Each still-on reaction someone else (not `me`, not no one) put on one of the person's lines after the mark.
    fn feed_reactions(
        &self,
        tid: i64,
        place: &str,
        last_seen: i64,
        out: &mut Vec<ActivityItem>,
    ) -> rusqlite::Result<()> {
        let mut st = self.conn.prepare_cached(
            "SELECT r.id, r.author, r.body, r.created_at FROM messages r
             WHERE r.thread_id=?1 AND r.kind='reaction' AND r.id>?2 AND r.author IS NOT NULL AND r.author<>'me'
             AND json_extract(r.body,'$.on')=1
             AND NOT EXISTS(SELECT 1 FROM messages x WHERE x.thread_id=r.thread_id AND x.kind='reaction' AND x.id>r.id
                AND x.author=r.author AND json_extract(x.body,'$.message')=json_extract(r.body,'$.message')
                AND json_extract(x.body,'$.emoji')=json_extract(r.body,'$.emoji'))
             AND EXISTS(SELECT 1 FROM messages m WHERE m.id=CAST(json_extract(r.body,'$.message') AS INTEGER)
                AND m.role='user' AND (m.author IS NULL OR m.author='me'))
             ORDER BY r.id",
        )?;
        let rows = st
            .query_map(params![tid, last_seen], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (id, author, body, at) in rows {
            let v: Value = crate::json_from_str(&body).unwrap_or_default();
            let emoji = v["emoji"].as_str().unwrap_or_default();
            let on_what = v["message"]
                .as_i64()
                .and_then(|m| {
                    self.conn
                        .query_row("SELECT body FROM messages WHERE id=?1", [m], |r| {
                            r.get::<_, String>(0)
                        })
                        .optional()
                        .ok()
                        .flatten()
                })
                .map(|b| crate::unread::text_of(&b))
                .unwrap_or_default();
            out.push(ActivityItem {
                id: format!("msg:{id}"),
                kind: ActivityKind::Reaction,
                thread_id: tid,
                place: place.into(),
                author,
                snippet: snippet(&format!("{emoji} on {on_what}")),
                at,
                unread: true,
            });
        }
        Ok(())
    }

    /// Every approval ask in the thread with no answer stored; `unread` only when the person has not seen it.
    fn feed_asks(
        &self,
        tid: i64,
        place: &str,
        last_seen: i64,
        out: &mut Vec<ActivityItem>,
    ) -> rusqlite::Result<()> {
        let mut st = self.conn.prepare_cached(
            "SELECT id, author, body, created_at FROM messages m
             WHERE m.thread_id=?1 AND m.kind='approval' AND json_extract(m.body,'$.id') IS NOT NULL
             AND NOT EXISTS(SELECT 1 FROM messages r WHERE r.thread_id=m.thread_id AND r.kind='approval_resolved'
                AND r.id>m.id AND json_extract(r.body,'$.id')=json_extract(m.body,'$.id'))
             ORDER BY m.id",
        )?;
        let rows = st
            .query_map(params![tid], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (id, author, body, at) in rows {
            let v: Value = crate::json_from_str(&body).unwrap_or_default();
            out.push(ActivityItem {
                id: format!("msg:{id}"),
                kind: ActivityKind::Approval,
                thread_id: tid,
                place: place.into(),
                author,
                snippet: snippet(v["label"].as_str().unwrap_or_default()),
                at,
                unread: id > last_seen,
            });
        }
        Ok(())
    }

    /// Each held question waiting on the person that names a thread (its id is `appr:<row>`); `unread` when it was
    /// asked after the thread's mark, which a mark to its newest moves past.
    fn feed_held(&self, out: &mut Vec<ActivityItem>) -> rusqlite::Result<()> {
        for h in self.held_pending()? {
            let Some(tid) = h.thread_id else { continue };
            let Some(t) = self.thread(tid)? else { continue };
            let seen_at: i64 = self
                .conn
                .query_row(
                    "SELECT seen_at FROM thread_seen WHERE thread_id=?1",
                    [tid],
                    |r| r.get(0),
                )
                .optional()?
                .unwrap_or(0);
            out.push(ActivityItem {
                id: format!("appr:{}", h.id),
                kind: ActivityKind::Approval,
                thread_id: tid,
                place: t.title,
                author: (!h.teammate.is_empty()).then(|| h.teammate.clone()),
                snippet: snippet(&h.label),
                at: h.asked_at,
                unread: h.asked_at > seen_at,
            });
        }
        Ok(())
    }

    /// Mark the threads behind `ids` seen: `msg:<id>` to that message, `appr:<id>` to the newest of its held row's
    /// thread; `None` marks every thread that is not a side thread to its newest. The mark never moves back; an id
    /// that names nothing is ignored.
    pub fn activity_mark_seen(&self, ids: Option<&[String]>) -> Result<(), ApiError> {
        match ids {
            None => {
                let threads: Vec<i64> = self
                    .conn
                    .prepare("SELECT id FROM threads WHERE parent_id IS NULL")?
                    .query_map([], |r| r.get(0))?
                    .collect::<rusqlite::Result<_>>()?;
                for t in threads {
                    self.thread_mark_seen(t, None)?;
                }
            }
            Some(ids) => {
                for id in ids {
                    let mid = id.strip_prefix("msg:").and_then(|s| s.parse::<i64>().ok());
                    let aid = id.strip_prefix("appr:").and_then(|s| s.parse::<i64>().ok());
                    if let Some(m) = mid {
                        let tid: Option<i64> = self
                            .conn
                            .query_row("SELECT thread_id FROM messages WHERE id=?1", [m], |r| {
                                r.get(0)
                            })
                            .optional()?;
                        if let Some(tid) = tid {
                            self.thread_mark_seen(tid, Some(m))?;
                        }
                    } else if let Some(a) = aid {
                        let tid: Option<i64> = self
                            .conn
                            .query_row(
                                "SELECT thread_id FROM held_approvals WHERE id=?1",
                                [a],
                                |r| r.get::<_, Option<i64>>(0),
                            )
                            .optional()?
                            .flatten();
                        if let Some(tid) = tid {
                            self.thread_mark_seen(tid, None)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::teammates::HeldState;
    use serde_json::json;

    fn turn(s: &Store, t: i64, deltas: &[&str]) {
        s.add_text_events(t, &deltas.iter().map(|d| d.to_string()).collect::<Vec<_>>())
            .unwrap();
        s.add_message(t, "agent", "exit", "{}").unwrap();
    }

    #[test]
    fn feed_is_newest_first_and_capped() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("chat", "claude", None).unwrap();
        for i in 0..205 {
            turn(&s, t, &[&format!("reply {i}")]);
        }
        let feed = s.activity_feed(500).unwrap();
        assert_eq!(feed.len(), 200, "capped at FEED_MAX");
        assert!(
            feed.windows(2)
                .all(|w| (w[0].at, seq(&w[0].id)) >= (w[1].at, seq(&w[1].id))),
            "newest first"
        );
        assert_eq!(feed[0].snippet, "reply 204");
        assert_eq!(feed[199].snippet, "reply 5");
        assert_eq!(s.activity_feed(3).unwrap().len(), 3);
        assert!(s.activity_feed(0).unwrap().is_empty());
    }

    #[test]
    fn own_messages_never_appear() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("chat", "claude", None).unwrap();
        s.add_message(t, "user", "text", "my question").unwrap();
        s.add_thread_person(t, "me", "Sam Doe").unwrap();
        s.add_message_by(t, "user", "text", "@ana note to self", Some("me"))
            .unwrap();
        s.add_message_by(t, "user", "text", "kim says hi", Some("kim"))
            .unwrap();
        turn(&s, t, &["agent answer"]);
        let feed = s.activity_feed(50).unwrap();
        assert!(
            feed.iter()
                .all(|i| !["my question", "@ana note to self"].contains(&i.snippet.as_str())),
            "the person's own words never appear: {feed:?}"
        );
        assert_eq!(feed.len(), 2);
    }

    #[test]
    fn a_mention_is_a_mention_and_a_reply_is_a_reply() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("the channel", "claude", None).unwrap();
        s.add_thread_person(t, "me", "Sam Doe").unwrap();
        let mention = s
            .add_message_by(t, "user", "text", "@Sam Doe look at this", Some("kim"))
            .unwrap();
        turn(&s, t, &["On it."]);
        let feed = s.activity_feed(50).unwrap();
        let kinds: Vec<(ActivityKind, &str)> =
            feed.iter().map(|i| (i.kind, i.id.as_str())).collect();
        assert_eq!(
            kinds,
            [
                (ActivityKind::Reply, feed[0].id.as_str()),
                (ActivityKind::Mention, feed[1].id.as_str())
            ]
        );
        assert_eq!(feed[1].id, format!("msg:{mention}"));
        assert_eq!(feed[1].place, "the channel");
        assert!(
            feed.iter()
                .filter(|i| i.snippet == "@Sam Doe look at this")
                .count()
                == 1,
            "a mention is a mention, not also a reply"
        );
    }

    #[test]
    fn a_pending_approval_appears_and_resolves_away() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("chat", "claude", None).unwrap();
        let ask = json!({ "type": "approval", "id": "a1", "label": "Approve $240 Figma renewal", "tool": "pay", "input": {} });
        s.add_message(t, "agent", "approval", &ask.to_string())
            .unwrap();
        let held = s
            .put_held(
                "h1",
                "r1",
                Some(t),
                "ada",
                "bash",
                "Deploy to prod?",
                &Value::Null,
                i64::MAX,
            )
            .unwrap();
        let feed = s.activity_feed(50).unwrap();
        let approvals: Vec<&ActivityItem> = feed
            .iter()
            .filter(|i| i.kind == ActivityKind::Approval)
            .collect();
        assert_eq!(approvals.len(), 2);
        assert!(approvals
            .iter()
            .any(|i| i.id.starts_with("msg:") && i.snippet == "Approve $240 Figma renewal"));
        assert!(approvals.iter().any(|i| i.id == format!("appr:{held}")));

        s.add_message(
            t,
            "agent",
            "approval_resolved",
            &json!({ "type": "approval_resolved", "id": "a1", "decision": "allow" }).to_string(),
        )
        .unwrap();
        s.settle_live_held("h1", HeldState::Denied).unwrap();
        assert!(
            s.activity_feed(50)
                .unwrap()
                .iter()
                .all(|i| i.kind != ActivityKind::Approval),
            "resolved questions leave the feed"
        );
    }

    #[test]
    fn mark_seen_clears_unread_and_never_moves_back() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("chat", "claude", None).unwrap();
        turn(&s, t, &["first"]);
        turn(&s, t, &["second"]);
        let feed = s.activity_feed(50).unwrap();
        assert_eq!(feed.len(), 2);
        assert!(feed.iter().all(|i| i.unread));

        s.activity_mark_seen(Some(&[feed[1].id.clone()])).unwrap();
        let feed = s.activity_feed(50).unwrap();
        assert_eq!(
            feed.len(),
            1,
            "the marked item and anything before it clear: {feed:?}"
        );
        assert_eq!(feed[0].snippet, "second");

        let ask = json!({ "type": "approval", "id": "a1", "label": "Approve it", "tool": "x", "input": {} });
        s.add_message(t, "agent", "approval", &ask.to_string())
            .unwrap();
        s.activity_mark_seen(None).unwrap();
        let feed = s.activity_feed(50).unwrap();
        assert!(
            feed.iter().all(|i| !i.unread),
            "all seen, the pending approval stays: {feed:?}"
        );
        s.activity_mark_seen(Some(&[feed[0].id.clone()])).unwrap();
        assert!(
            s.activity_feed(50).unwrap().iter().all(|i| !i.unread),
            "the mark never moves back"
        );
    }

    #[test]
    fn unknown_ids_are_ignored() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("chat", "claude", None).unwrap();
        turn(&s, t, &["hi"]);
        let before = s.activity_feed(50).unwrap();
        s.activity_mark_seen(Some(&[
            "bogus".into(),
            "msg:not-a-number".into(),
            "msg:99999999".into(),
            "appr:99999999".into(),
        ]))
        .unwrap();
        assert_eq!(s.activity_feed(50).unwrap(), before);
    }

    #[test]
    fn snippet_is_one_line_and_short() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("chat", "claude", None).unwrap();
        turn(&s, t, &["first line\nsecond line\n", &"x".repeat(200)]);
        let feed = s.activity_feed(50).unwrap();
        assert_eq!(feed.len(), 1);
        let snip = &feed[0].snippet;
        assert!(!snip.contains('\n'), "one line");
        assert!(snip.chars().count() <= 120, "at most 120 chars");
        assert!(snip.starts_with("first line second line"));
    }

    #[test]
    fn unread_mentions_by_thread_matches_activity_feed_mentions() {
        let s = Store::memory_db().unwrap();
        let t1 = s.create_thread("chan-1", "claude", None).unwrap();
        let t2 = s.create_thread("chan-2", "claude", None).unwrap();
        let side = s.create_thread("side", "claude", Some(t1)).unwrap();
        s.add_thread_person(t1, "me", "Sam Doe").unwrap();
        s.add_thread_person(side, "me", "Sam Doe").unwrap();
        // Own mention is excluded; someone else's mention is counted.
        s.add_message_by(t1, "user", "text", "@Sam Doe self note", Some("me"))
            .unwrap();
        s.add_message_by(t1, "user", "text", "@Sam Doe please check", Some("kim"))
            .unwrap();
        turn(&s, t1, &["@Sam Doe agent ping"]);
        // Side thread mention is excluded (top-level only); t2 has no `me` member so excluded.
        s.add_message_by(side, "user", "text", "@Sam Doe side ping", Some("kim"))
            .unwrap();
        s.add_message_by(t2, "user", "text", "@Sam Doe no me member", Some("kim"))
            .unwrap();

        let got = s.unread_mentions_by_thread().unwrap();
        assert_eq!(got.get(&t1), Some(&2), "counts kim + agent mentions on t1");
        assert!(!got.contains_key(&t2), "threads without me member skipped");
        assert!(!got.contains_key(&side), "side threads skipped");

        // Marking t1 seen clears its mentions.
        s.thread_mark_seen(t1, None).unwrap();
        assert!(
            s.unread_mentions_by_thread().unwrap().is_empty(),
            "seen mentions clear"
        );
    }
}
