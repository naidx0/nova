//! Notifications (docs/redesign/GAPS.md 2.7; the panel 008, Settings 618): made from the store writes that matter (a
//! pilot finished, a run failed, something waits on the person, a pilot or person @-mentioned them), kept in
//! `notifications` (schema 38) with a read mark, and routed by the person's notify settings.
use crate::changes::Change;
use crate::chatapi::ApiError;
use crate::store::{now, Store};
use crate::AgentEvent;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS notifications(
  id INTEGER PRIMARY KEY, kind TEXT NOT NULL, captain TEXT, title TEXT NOT NULL,
  thread_id INTEGER REFERENCES threads(id) ON DELETE CASCADE, message_id INTEGER, route TEXT NOT NULL,
  quiet INTEGER NOT NULL DEFAULT 0, at INTEGER NOT NULL, read INTEGER NOT NULL DEFAULT 0, key TEXT UNIQUE,
  peer TEXT);
CREATE INDEX IF NOT EXISTS notifications_read ON notifications(read, id);
";
/// Add `peer` to a database from before it, the same guarded-column way as `add_failover_order`: no schema version,
/// so a store that is already current gains it on open and no version check moves.
pub(crate) fn add_peer(conn: &rusqlite::Connection) -> rusqlite::Result<()> {
    let has = || -> rusqlite::Result<bool> {
        conn.prepare("SELECT 1 FROM pragma_table_info('notifications') WHERE name='peer'")?
            .exists([])
    };
    if has()? {
        return Ok(());
    }
    match conn.execute_batch("ALTER TABLE notifications ADD COLUMN peer TEXT") {
        Err(_) if has()? => Ok(()),
        r => r,
    }
}

const KEY: &str = "settings.notify";
/// Notifications kept; older ones go as new ones come.
const KEEP: i64 = 1000;
const PAGE: i64 = 50;
const TITLE_CHARS: usize = 140;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Route {
    AllDevices,
    ThisDevice,
    Off,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Routes {
    pub waiting: Route,
    pub mentions: Route,
    pub run_finished: Route,
    pub run_failed: Route,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Digest {
    /// `email`, `app` or `off`.
    pub channel: String,
    pub time: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quiet {
    pub on: bool,
    pub from: String,
    pub to: String,
    /// Let urgent ones (something waiting, a failed run) through.
    pub urgent: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotifySettings {
    pub routes: Routes,
    pub digest: Digest,
    pub quiet: Quiet,
}

impl Default for NotifySettings {
    fn default() -> Self {
        Self {
            routes: Routes {
                waiting: Route::AllDevices,
                mentions: Route::AllDevices,
                run_finished: Route::ThisDevice,
                run_failed: Route::AllDevices,
            },
            digest: Digest {
                channel: "off".into(),
                time: "08:00".into(),
            },
            quiet: Quiet {
                on: false,
                from: "22:00".into(),
                to: "07:00".into(),
                urgent: true,
            },
        }
    }
}

/// Minutes after midnight of an `HH:MM` time.
fn minutes(t: &str) -> Option<u32> {
    let (h, m) = t.split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60 && t.len() == 5).then_some(h * 60 + m)
}

impl Quiet {
    /// Whether `at` (minutes after local midnight) falls in quiet hours; `from` after `to` runs past midnight.
    pub fn holds(&self, at: u32) -> bool {
        match (self.on, minutes(&self.from), minutes(&self.to)) {
            (true, Some(f), Some(t)) if f <= t => f <= at && at < t,
            (true, Some(f), Some(t)) => at >= f || at < t,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Target {
    pub thread_id: Option<i64>,
    pub message_id: Option<i64>,
    /// The peer chat a person-to-person note opens (`peer:<id>` in the shell); peer notes have no thread row.
    pub peer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Notification {
    pub id: i64,
    /// `waiting`, `mention`, `run_finished` or `run_failed`.
    pub kind: String,
    pub pilot: Option<String>,
    pub title: String,
    pub at: i64,
    pub read: bool,
    /// Where the shell sends it: `all_devices` or `this_device`.
    pub route: Route,
    /// Made in quiet hours: listed, but no toast or push.
    pub quiet: bool,
    pub target: Target,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Page {
    pub items: Vec<Notification>,
    pub unread: usize,
    pub cursor: Option<String>,
}

fn first_line(s: &str) -> Option<String> {
    let l = s.lines().map(str::trim).find(|l| !l.is_empty())?;
    Some(l.chars().take(TITLE_CHARS).collect())
}

fn local_minutes() -> u32 {
    let z = jiff::Zoned::now();
    z.hour() as u32 * 60 + z.minute() as u32
}

/// A notification to make.
struct New {
    kind: &'static str,
    pilot: Option<String>,
    title: String,
    thread_id: Option<i64>,
    message_id: Option<i64>,
    /// The peer chat it came from (no thread row to point at).
    peer: Option<String>,
    /// Makes it once: a second with the same key is dropped.
    key: Option<String>,
}

impl Store {
    pub fn notify_settings(&self) -> Result<NotifySettings, ApiError> {
        Ok(self
            .kv(KEY)?
            .and_then(|j| crate::json_from_str(&j).ok())
            .unwrap_or_default())
    }

    /// `patch` merged into the settings (objects by key; anything else replaces); an unknown key or a bad value is refused.
    pub fn notify_settings_set(&self, patch: &Value) -> Result<NotifySettings, ApiError> {
        fn merge(a: &mut Value, b: &Value) {
            match (a, b) {
                (Value::Object(a), Value::Object(b)) => {
                    for (k, v) in b {
                        merge(a.entry(k).or_insert(Value::Null), v);
                    }
                }
                (a, b) => *a = b.clone(),
            }
        }
        if !patch.is_object() {
            return Err(ApiError::invalid(
                "The patch is an object of notify settings.",
            ));
        }
        let mut v = serde_json::to_value(self.notify_settings()?).unwrap_or_default();
        merge(&mut v, patch);
        let s: NotifySettings =
            serde_json::from_value(v).map_err(|e| ApiError::invalid(e.to_string()))?;
        if ![&s.digest.time, &s.quiet.from, &s.quiet.to]
            .iter()
            .all(|t| minutes(t).is_some())
        {
            return Err(ApiError::invalid("A time is HH:MM, 00:00 to 23:59."));
        }
        if !["email", "app", "off"].contains(&s.digest.channel.as_str()) {
            return Err(ApiError::invalid(
                "The digest goes by email, in the app, or off.",
            ));
        }
        self.set_kv(KEY, &crate::json_to_string(&s).unwrap_or_default())?;
        crate::memlayers::oplog::pref_logged(&self.conn, KEY, patch)?;
        Ok(s)
    }

    /// Store one notification as the settings route it; `None` when its route is off or its key was made already.
    fn notify(&self, n: New) -> rusqlite::Result<Option<i64>> {
        let s = self.notify_settings().unwrap_or_default();
        let route = match n.kind {
            "waiting" => s.routes.waiting,
            "mention" => s.routes.mentions,
            "run_finished" => s.routes.run_finished,
            _ => s.routes.run_failed,
        };
        if route == Route::Off {
            return Ok(None);
        }
        // One unread note per thread for a Pilot's finished turn (walk r4 C: a Pilot that waits on a sub-thread and is
        // woken ends several turns; each made a note of its own).
        if n.kind == "run_finished" {
            self.conn.execute(
                "DELETE FROM notifications WHERE kind='run_finished' AND read=0 AND thread_id=?1",
                params![n.thread_id],
            )?;
        }
        let urgent = matches!(n.kind, "waiting" | "run_failed");
        let quiet = s.quiet.holds(local_minutes()) && !(urgent && s.quiet.urgent);
        let made = self.conn.execute(
            "INSERT OR IGNORE INTO notifications(kind,captain,title,thread_id,message_id,route,quiet,at,key,peer)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![
                n.kind,
                n.pilot,
                n.title,
                n.thread_id,
                n.message_id,
                serde_json::to_value(route).ok().and_then(|r| r.as_str().map(String::from)),
                quiet,
                now(),
                n.key,
                n.peer
            ],
        )?;
        if made == 0 {
            return Ok(None);
        }
        let id = self.conn.last_insert_rowid();
        self.conn.execute(
            "DELETE FROM notifications WHERE id <= ?1 - ?2",
            params![id, KEEP],
        )?;
        self.changed(Change::Notification { id });
        Ok(Some(id))
    }

    /// After a stored agent event: a pilot's turn ending, a failed run, or a question for the person. Best effort: the
    /// event is stored either way. An answered question marks its notification read.
    pub(crate) fn notify_event(&self, thread_id: i64, message_id: i64, ev: &AgentEvent) {
        if !matches!(
            ev,
            AgentEvent::Done { .. }
                | AgentEvent::Error { .. }
                | AgentEvent::Approval { .. }
                | AgentEvent::ApprovalResolved { .. }
        ) {
            return;
        }
        let pilot = self.thread_teammate(thread_id);
        let title = || {
            self.thread(thread_id)
                .ok()
                .flatten()
                .map(|t| t.title)
                .unwrap_or_default()
        };
        let (kind, text, key) = match ev {
            AgentEvent::Done { summary } if pilot.is_some() => (
                "run_finished",
                first_line(summary).unwrap_or_else(|| format!("{} is done", title())),
                None,
            ),
            AgentEvent::Error { .. } => ("run_failed", format!("{} failed", title()), None),
            AgentEvent::Approval { id, label, .. } => (
                "waiting",
                label.clone(),
                Some(format!("ask:{thread_id}:{id}")),
            ),
            AgentEvent::ApprovalResolved { id, .. } => {
                return self.read_key(&format!("ask:{thread_id}:{id}"));
            }
            _ => return,
        };
        let _ = self.notify(New {
            kind,
            pilot: pilot.map(|t| t.id),
            title: text.chars().take(TITLE_CHARS).collect(),
            thread_id: Some(thread_id),
            message_id: Some(message_id),
            peer: None,
            key,
        });
    }

    /// A routine's question held for the person.
    pub(crate) fn notify_held(
        &self,
        ask_id: &str,
        thread_id: Option<i64>,
        teammate: &str,
        label: &str,
    ) {
        let _ = self.notify(New {
            kind: "waiting",
            pilot: Some(teammate.to_string()).filter(|t| !t.is_empty()),
            title: label.chars().take(TITLE_CHARS).collect(),
            thread_id,
            message_id: None,
            peer: None,
            key: Some(format!(
                "ask:{}:{ask_id}",
                thread_id.map_or(String::new(), |t| t.to_string())
            )),
        });
    }

    fn read_key(&self, key: &str) {
        if let Ok(n) = self.conn.execute(
            "UPDATE notifications SET read=1 WHERE key=?1 AND read=0",
            [key],
        ) {
            if n > 0 {
                self.changed(Change::NotificationsRead);
            }
        }
    }

    /// A message someone other than the person wrote in a chat: a mention when it says `@` and the person's name (the chat
    /// member `me`: the full name or its first word, any case).
    pub(crate) fn notify_mention(
        &self,
        thread_id: i64,
        message_id: i64,
        body: &str,
        author: Option<&str>,
    ) {
        let Some(author) = author.filter(|a| *a != "me") else {
            return;
        };
        let Some(me) = self
            .chat_members(&crate::groupchat::chat_id_of(thread_id))
            .ok()
            .and_then(|m| m.into_iter().find(|m| m.id == "me"))
        else {
            return;
        };
        let lower = body.to_lowercase();
        let full = me.name.trim().to_lowercase();
        let names = [
            full.clone(),
            full.split_whitespace().next().unwrap_or("").to_string(),
        ];
        let said = names.iter().filter(|n| !n.is_empty()).any(|n| {
            lower
                .match_indices(&format!("@{n}"))
                .any(|(i, m)| !lower[i + m.len()..].starts_with(|c: char| c.is_alphanumeric()))
        });
        if said {
            let _ = self.notify(New {
                kind: "mention",
                pilot: author.strip_prefix("mate:").map(String::from),
                title: first_line(body).unwrap_or_default(),
                thread_id: Some(thread_id),
                message_id: Some(message_id),
                peer: None,
                key: Some(format!("mention:{message_id}")),
            });
        }
    }

    /// Bots the retired engine left in this store (ticket 549: it ran them on a schedule; nothing
    /// does now): services says so once, the key keeping a restart from saying it twice. `None` when
    /// the table is empty or the notice was made already; the rows stay, unread.
    pub fn notify_bots_retired(&self) -> rusqlite::Result<Option<i64>> {
        let n: i64 = self
            .conn
            .query_row("SELECT count(*) FROM bots", [], |r| r.get(0))?;
        if n == 0 {
            return Ok(None);
        }
        self.notify(New {
            kind: "waiting",
            pilot: None,
            title: format!(
                "{n} {} from the earlier app no longer run. Set them up again as Automations.",
                if n == 1 { "bot" } else { "bots" }
            ),
            thread_id: None,
            message_id: None,
            peer: None,
            key: Some("bots-retired".into()),
        })
    }

    /// A person-to-person peer chat message someone else sent (peer chats have no thread row to point at): a
    /// mention-shaped notice naming the sender, the chat and the message's first line, its target the chat so a
    /// click opens it, made once per `chat`/`host_seq` so a replay cannot notify twice. `None` when the mentions
    /// route is off or it was made already; `Err` when the store cannot be written, so the caller can fail closed.
    pub fn notify_peer_message(
        &self,
        chat: &str,
        host_seq: u64,
        title: &str,
        sender: &str,
        body: &str,
    ) -> rusqlite::Result<Option<i64>> {
        let line = first_line(body).unwrap_or_default();
        self.notify(New {
            kind: "mention",
            pilot: None,
            title: format!("{sender} in {title}: {line}")
                .chars()
                .take(TITLE_CHARS)
                .collect(),
            thread_id: None,
            message_id: None,
            peer: Some(chat.to_string()),
            key: Some(format!("peer:{chat}:{host_seq}")),
        })
    }

    /// Newest first, [`PAGE`] at a time; `cursor` is the last page's.
    pub fn notifications_list(&self, cursor: Option<&str>) -> Result<Page, ApiError> {
        let before: i64 = match cursor {
            Some(c) => c
                .parse()
                .map_err(|_| ApiError::invalid("That cursor is not from this list."))?,
            None => i64::MAX,
        };
        let items: Vec<Notification> = self
            .conn
            .prepare_cached(
                "SELECT id,kind,captain,title,at,read,route,quiet,thread_id,message_id,peer FROM notifications WHERE id<?1
                 ORDER BY id DESC LIMIT ?2",
            )?
            .query_map(params![before, PAGE], |r| {
                Ok(Notification {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    pilot: r.get(2)?,
                    title: r.get(3)?,
                    at: r.get(4)?,
                    read: r.get(5)?,
                    route: serde_json::from_value(Value::String(r.get(6)?)).unwrap_or(Route::ThisDevice),
                    quiet: r.get(7)?,
                    target: Target {
                        thread_id: r.get(8)?,
                        message_id: r.get(9)?,
                        peer: r.get(10)?,
                    },
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        let more = items.len() as i64 == PAGE;
        Ok(Page {
            unread: self.unread_notifications()?,
            cursor: items.last().filter(|_| more).map(|n| n.id.to_string()),
            items,
        })
    }

    fn unread_notifications(&self) -> rusqlite::Result<usize> {
        self.conn
            .query_row("SELECT count(*) FROM notifications WHERE read=0", [], |r| {
                r.get::<_, i64>(0)
            })
            .map(|n| n as usize)
    }

    /// Mark the given notifications read, or every one; returns how many are still unread.
    pub fn notifications_mark_read(
        &self,
        ids: Option<&[i64]>,
        all: bool,
    ) -> Result<usize, ApiError> {
        match (ids, all) {
            (None, true) => {
                self.conn
                    .execute("UPDATE notifications SET read=1 WHERE read=0", [])?;
            }
            (Some(ids), false) => {
                for id in ids {
                    self.conn
                        .execute("UPDATE notifications SET read=1 WHERE id=?1", [id])?;
                }
            }
            _ => return Err(ApiError::invalid("Name the ids, or all: true.")),
        }
        self.changed(Change::NotificationsRead);
        Ok(self.unread_notifications()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::group::ChatMember;
    use crate::teammates::{marker, Teammate};
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    fn pilot_thread(s: &Store) -> i64 {
        let t: Teammate =
            serde_json::from_value(json!({ "id": "scout", "name": "Scout", "agent": "claude" }))
                .unwrap();
        s.put_teammate(&t).unwrap();
        let tid = s
            .create_thread("Competitor pricing", "claude", None)
            .unwrap();
        s.add_message(tid, "agent", "teammate", &marker(&t))
            .unwrap();
        tid
    }

    fn ev(s: &Store, t: i64, e: AgentEvent) {
        s.record_event(t, "claude", "d1", &e).unwrap();
    }

    fn items(s: &Store) -> Vec<Notification> {
        s.notifications_list(None).unwrap().items
    }

    fn approval(id: &str) -> AgentEvent {
        AgentEvent::Approval {
            id: id.into(),
            label: "Approve $240 Figma renewal".into(),
            tool: "pay".into(),
            input: Value::Null,
        }
    }

    #[test]
    fn a_pilot_finishing_a_failed_run_and_a_question_each_make_one() {
        let mut s = Store::memory_db().unwrap();
        let seen = Arc::new(Mutex::new(vec![]));
        let log = seen.clone();
        s.set_change_hook(move |c| log.lock().unwrap().push(c.event()));
        let plain = s.create_thread("My chat", "claude", None).unwrap();
        ev(
            &s,
            plain,
            AgentEvent::Done {
                summary: "Done.".into(),
            },
        );
        assert!(
            items(&s).is_empty(),
            "the person's own chat finishing is not news"
        );
        let t = pilot_thread(&s);
        ev(
            &s,
            t,
            AgentEvent::Done {
                summary: "\nCompetitor pricing changed 8%\nDetails".into(),
            },
        );
        ev(
            &s,
            t,
            AgentEvent::Error {
                message: "rate limited".into(),
            },
        );
        ev(&s, t, approval("a1"));
        ev(&s, t, approval("a1"));
        let n = items(&s);
        let got: Vec<(&str, &str, Option<&str>)> = n
            .iter()
            .map(|n| (n.kind.as_str(), n.title.as_str(), n.pilot.as_deref()))
            .collect();
        assert_eq!(
            got,
            [
                ("waiting", "Approve $240 Figma renewal", Some("scout")),
                ("run_failed", "Competitor pricing failed", Some("scout")),
                (
                    "run_finished",
                    "Competitor pricing changed 8%",
                    Some("scout")
                ),
            ],
            "newest first; one question makes one"
        );
        assert_eq!(n[0].target.thread_id, Some(t));
        assert!(n[0].target.message_id.is_some());
        assert_eq!(
            (n[0].route, n[2].route),
            (Route::AllDevices, Route::ThisDevice)
        );
        assert_eq!(s.notifications_list(None).unwrap().unread, 3);
        ev(
            &s,
            t,
            AgentEvent::ApprovalResolved {
                id: "a1".into(),
                decision: crate::approval::Decision::Allow,
            },
        );
        assert!(items(&s)[0].read, "an answered question is read");
        let events = seen.lock().unwrap().clone();
        assert_eq!(
            events
                .iter()
                .filter(|e| **e == "notifications://new")
                .count(),
            3
        );
        assert!(events.contains(&"notifications://read"));
    }

    /// Walk r4 lane C (owner, Nov 28, 51: "I keep getting repeat notifications from my pilots"): a Pilot that ends
    /// several turns in one thread (it waits on a sub-thread and is woken) leaves one unread note for that thread, the
    /// newest; once it is read, the next turn makes a new one.
    #[test]
    fn a_pilots_turns_in_one_thread_leave_one_unread_note() {
        let s = Store::memory_db().unwrap();
        let t = pilot_thread(&s);
        for line in [
            "Started a thread",
            "Waiting for its findings",
            "Findings are in",
        ] {
            ev(
                &s,
                t,
                AgentEvent::Done {
                    summary: line.into(),
                },
            );
        }
        let got: Vec<String> = items(&s).iter().map(|n| n.title.clone()).collect();
        assert_eq!(got, ["Findings are in"], "one note per thread, the newest");
        assert_eq!(s.notifications_list(None).unwrap().unread, 1);
        s.notifications_mark_read(None, true).unwrap();
        ev(
            &s,
            t,
            AgentEvent::Done {
                summary: "Next round".into(),
            },
        );
        let got: Vec<(String, bool)> = items(&s)
            .iter()
            .map(|n| (n.title.clone(), n.read))
            .collect();
        assert_eq!(
            got,
            [
                ("Next round".to_string(), false),
                ("Findings are in".to_string(), true)
            ],
            "a read note stays"
        );
    }

    #[test]
    fn a_mention_of_the_person_by_name_makes_one_and_their_own_words_do_not() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("nova-pricing", "claude", None).unwrap();
        s.add_message_by(
            t,
            "assistant",
            "text",
            "@Sam can you look?",
            Some("mate:scout"),
        )
        .unwrap();
        assert!(
            items(&s).is_empty(),
            "no person in the chat: nobody to mention"
        );
        let chat = crate::groupchat::chat_id_of(t);
        s.create_chat(&chat, "nova-pricing").unwrap();
        s.add_chat_member(&chat, &ChatMember::person("me", "Sam Doe"))
            .unwrap();
        s.add_message_by(t, "user", "text", "@sam note to self", Some("me"))
            .unwrap();
        s.add_message_by(
            t,
            "assistant",
            "text",
            "@Samwell is not you",
            Some("mate:scout"),
        )
        .unwrap();
        let m = s
            .add_message_by(
                t,
                "assistant",
                "text",
                "Ready for review, @SAM.\nMore",
                Some("mate:scout"),
            )
            .unwrap();
        s.add_message_by(t, "user", "text", "@Sam Doe see this", Some("ana"))
            .unwrap();
        let n = items(&s);
        let got: Vec<(&str, &str, Option<&str>)> = n
            .iter()
            .map(|n| (n.kind.as_str(), n.title.as_str(), n.pilot.as_deref()))
            .collect();
        assert_eq!(
            got,
            [
                ("mention", "@Sam Doe see this", None),
                ("mention", "Ready for review, @SAM.", Some("scout")),
            ]
        );
        assert_eq!(n[1].target.message_id, Some(m));
    }

    #[test]
    fn routes_quiet_hours_and_the_settings_shape_what_is_made() {
        let s = Store::memory_db().unwrap();
        assert_eq!(s.notify_settings().unwrap(), NotifySettings::default());
        let t = pilot_thread(&s);
        let set = s
            .notify_settings_set(
                &json!({ "routes": { "run_finished": "off" }, "digest": { "channel": "email" } }),
            )
            .unwrap();
        assert_eq!(
            (set.routes.run_finished, set.routes.waiting),
            (Route::Off, Route::AllDevices)
        );
        assert_eq!(
            (set.digest.channel.as_str(), set.digest.time.as_str()),
            ("email", "08:00")
        );
        ev(
            &s,
            t,
            AgentEvent::Done {
                summary: "Done".into(),
            },
        );
        assert!(items(&s).is_empty(), "a route that is off makes nothing");
        let now = local_minutes();
        let hhmm = |m: u32| format!("{:02}:{:02}", m / 60 % 24, m % 60);
        s.notify_settings_set(&json!({ "routes": { "run_finished": "this_device" },
            "quiet": { "on": true, "from": hhmm(now + 1439), "to": hhmm(now + 2) } }))
            .unwrap();
        ev(
            &s,
            t,
            AgentEvent::Done {
                summary: "Report ready".into(),
            },
        );
        ev(&s, t, approval("a2"));
        let n = items(&s);
        assert_eq!(
            n.iter()
                .map(|n| (n.kind.as_str(), n.quiet))
                .collect::<Vec<_>>(),
            [("waiting", false), ("run_finished", true)],
            "quiet hours hold what is not urgent"
        );
        for bad in [
            json!({ "routes": { "waiting": "email" } }),
            json!({ "quiet": { "from": "25:00" } }),
            json!({ "digest": { "channel": "pager" } }),
            json!({ "volume": 3 }),
            json!("off"),
        ] {
            assert_eq!(
                s.notify_settings_set(&bad).unwrap_err().code,
                "invalid",
                "{bad}"
            );
        }
        assert!(
            s.notify_settings().unwrap().quiet.on,
            "a refused patch writes nothing"
        );
    }

    #[test]
    fn quiet_hours_run_past_midnight() {
        let q = |on, from: &str, to: &str| Quiet {
            on,
            from: from.into(),
            to: to.into(),
            urgent: true,
        };
        let night = q(true, "22:00", "07:00");
        let day = q(true, "09:00", "17:00");
        let at = |t: &str| minutes(t).unwrap();
        assert!(night.holds(at("23:00")) && night.holds(at("06:59")) && night.holds(at("22:00")));
        assert!(!night.holds(at("07:00")) && !night.holds(at("12:00")));
        assert!(day.holds(at("09:00")) && !day.holds(at("17:00")) && !day.holds(at("08:59")));
        assert!(!q(false, "00:00", "23:59").holds(at("12:00")));
        assert_eq!(
            (minutes("7:00"), minutes("24:00"), minutes("12:60")),
            (None, None, None)
        );
    }

    #[test]
    fn a_peer_message_note_points_its_click_at_the_chat() {
        let s = Store::memory_db().unwrap();
        s.notify_peer_message("c9", 4, "Design crew", "ana", "ship it?")
            .unwrap();
        s.notify_peer_message("c9", 4, "Design crew", "ana", "ship it?")
            .unwrap();
        let n = items(&s);
        assert_eq!(n.len(), 1, "the same message still makes one row");
        let j = serde_json::to_value(&n[0]).unwrap();
        assert_eq!(
            (
                j["target"]["thread_id"].clone(),
                j["target"]["peer"].clone()
            ),
            (json!(null), json!("c9")),
            "the click's target is the peer chat, not a thread"
        );
    }

    #[test]
    fn the_list_pages_newest_first_and_marks_read_by_id_or_all() {
        let s = Store::memory_db().unwrap();
        let t = pilot_thread(&s);
        for i in 0..(PAGE + 5) {
            ev(&s, t, approval(&format!("q{i}")));
        }
        let first = s.notifications_list(None).unwrap();
        assert_eq!(
            (first.items.len() as i64, first.unread as i64),
            (PAGE, PAGE + 5)
        );
        let rest = s.notifications_list(first.cursor.as_deref()).unwrap();
        assert_eq!((rest.items.len(), rest.cursor), (5, None));
        assert!(rest.items[0].id < first.items[PAGE as usize - 1].id);
        let ids = [first.items[0].id, first.items[1].id];
        assert_eq!(
            s.notifications_mark_read(Some(&ids), false).unwrap() as i64,
            PAGE + 3
        );
        assert!(items(&s)[0].read && !items(&s)[2].read);
        assert_eq!(s.notifications_mark_read(None, true).unwrap(), 0);
        assert_eq!(
            s.notifications_mark_read(None, false).unwrap_err().code,
            "invalid"
        );
        assert_eq!(
            s.notifications_mark_read(Some(&ids), true)
                .unwrap_err()
                .code,
            "invalid"
        );
        assert_eq!(
            s.notifications_list(Some("soon")).unwrap_err().code,
            "invalid"
        );
    }

    #[test]
    fn a_held_routine_question_waits_and_only_the_newest_thousand_are_kept() {
        let s = Store::memory_db().unwrap();
        s.put_held(
            "ask-1",
            "run-1",
            None,
            "scout",
            "merge",
            "Merge pricing-editor to main",
            &Value::Null,
            0,
        )
        .unwrap();
        let n = items(&s);
        assert_eq!(
            (
                n[0].kind.as_str(),
                n[0].title.as_str(),
                n[0].pilot.as_deref()
            ),
            ("waiting", "Merge pricing-editor to main", Some("scout"))
        );
        let t = pilot_thread(&s);
        for i in 0..KEEP {
            ev(&s, t, approval(&format!("k{i}")));
        }
        let count: i64 = s
            .conn
            .query_row("SELECT count(*) FROM notifications", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, KEEP);
        assert!(items(&s)
            .iter()
            .all(|n| n.title != "Merge pricing-editor to main"));
    }
}
