//! What a thread does next (docs/redesign/GAPS.md 2.1). The durable next-turn queue (103 "Queued for next turn"): what
//! the person writes while a thread runs, sent in order once the running turn ends. It keeps the rule of the window's
//! own queue (app/ui/src/turnqueue.ts): nothing is taken while the thread runs; and a paused goal holds it too. Stored in
//! `turn_queue` (schema 36), so it survives a restart and every window sees the same queue. And a failed or limited
//! turn's retry, timed resume and model switch (113, 114; `turn_next`).
use crate::changes::Change;
use crate::chatapi::ApiError;
use crate::store::{now, Store};
use crate::threadstatus::ThreadStatus;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;

const ITEMS_MAX: i64 = 50;
const TEXT_MAX: usize = 20_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QueueItem {
    pub id: i64,
    pub thread_id: i64,
    pub text: String,
    /// 1 for the next to send.
    pub order: i64,
    /// Who queued it: `None` for the person's own message; a part of the app or another session otherwise (the PR
    /// watch's fix turn, a lead's wake, a session prompt), whose turn is sent held, as nobody may be at the computer.
    pub who: Option<String>,
}

/// Running, waiting on a question, or queued for a slot.
fn working(t: &crate::store::Thread) -> bool {
    ThreadStatus::parse(&t.status).is_some_and(ThreadStatus::is_working)
}

fn clean(text: &str) -> Result<String, ApiError> {
    let t = text.trim();
    if t.is_empty() || t.chars().count() > TEXT_MAX {
        return Err(ApiError::invalid(format!(
            "A queued message has 1 to {TEXT_MAX} characters."
        )));
    }
    Ok(t.to_string())
}

impl Store {
    /// Commit a queued turn and the sender's bookkeeping together, or neither.
    pub fn queue_transaction<T>(
        &self,
        write: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|e| e.to_string())?;
        let result = write()?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(result)
    }

    /// Between desktop acceptance and the run's user row. Only one start owns a
    /// thread at a time. A failed claim leaves both the queue and receipt alone.
    pub fn stage_prompt(&self, run: &str, thread: i64, text: &str) -> rusqlite::Result<()> {
        self.set_kv(
            &format!("starting.prompt.{run}"),
            &serde_json::json!([thread, text]).to_string(),
        )
    }

    pub fn finish_prompt(&self, run: &str) -> rusqlite::Result<bool> {
        self.conn
            .execute(
                "DELETE FROM app_kv WHERE key=?1",
                [format!("starting.prompt.{run}")],
            )
            .map(|n| n > 0)
    }

    /// A restart cannot reproduce the original authority, model or folder.
    /// Leave the interrupted start visible ahead of later steers for review.
    pub fn recover_prompts(&self) -> rusqlite::Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute_batch(
            "INSERT INTO turn_queue(thread_id,text,position,created_at)
             SELECT t.id,json_extract(k.value,'$[1]'),
                    COALESCE((SELECT MIN(position) FROM turn_queue WHERE thread_id=t.id),1)-1,
                    t.updated_at
             FROM app_kv k JOIN threads t ON t.id=json_extract(k.value,'$[0]')
             WHERE k.key GLOB 'starting.prompt.*' ORDER BY k.rowid;
             DELETE FROM app_kv WHERE key GLOB 'starting.prompt.*';",
        )?;
        tx.commit()
    }

    fn thread_or_refuse(&self, thread_id: i64) -> Result<crate::store::Thread, ApiError> {
        self.thread(thread_id)?
            .ok_or_else(|| ApiError::not_found(format!("There is no thread {thread_id}.")))
    }

    fn queue_rows(&self, thread_id: i64) -> rusqlite::Result<Vec<QueueItem>> {
        let mut st = self.conn.prepare_cached(
            "SELECT id, thread_id, text, who FROM turn_queue WHERE thread_id=?1 ORDER BY position, id",
        )?;
        let rows = st.query_map([thread_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?;
        rows.enumerate()
            .map(|(i, r)| {
                r.map(|(id, thread_id, text, who)| QueueItem {
                    id,
                    thread_id,
                    text,
                    order: i as i64 + 1,
                    who,
                })
            })
            .collect()
    }

    fn queue_item(&self, id: i64) -> Result<QueueItem, ApiError> {
        let thread_id: i64 = self
            .conn
            .query_row("SELECT thread_id FROM turn_queue WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .optional()?
            .ok_or_else(|| ApiError::not_found(format!("There is no queued message {id}.")))?;
        Ok(self
            .queue_rows(thread_id)?
            .into_iter()
            .find(|q| q.id == id)
            .expect("read in the same call"))
    }

    pub fn queue_list(&self, thread_id: i64) -> Result<Vec<QueueItem>, ApiError> {
        self.thread_or_refuse(thread_id)?;
        Ok(self.queue_rows(thread_id)?)
    }

    /// Queue a message at the end. A shell sends at once when the thread is idle: `queue_add`, then `queue_take_next`.
    /// An imported thread takes no message, so it queues none: taking it would drop it before the send is refused.
    pub fn queue_add(&self, thread_id: i64, text: &str) -> Result<QueueItem, ApiError> {
        self.queue_add_as(thread_id, text, None)
    }

    /// `queue_add` that also records who asked (J1: a session prompt names its requester, [`Store::prompt_who`]).
    pub fn queue_add_as(
        &self,
        thread_id: i64,
        text: &str,
        who: Option<&str>,
    ) -> Result<QueueItem, ApiError> {
        self.thread_or_refuse(thread_id)?;
        if self.imported_key(thread_id)?.is_some() {
            return Err(ApiError::conflict(crate::store::READ_ONLY));
        }
        let text = clean(text)?;
        let (n, last): (i64, i64) = self.conn.query_row(
            "SELECT COUNT(*), COALESCE(MAX(position),0) FROM turn_queue WHERE thread_id=?1",
            [thread_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if n >= ITEMS_MAX {
            return Err(ApiError::conflict(format!(
                "A thread queues at most {ITEMS_MAX} messages."
            )));
        }
        self.conn.execute(
            "INSERT INTO turn_queue(thread_id, text, position, created_at, who) VALUES(?1,?2,?3,?4,?5)",
            params![thread_id, text, last + 1, now(), who],
        )?;
        let id = self.conn.last_insert_rowid();
        // Older stores may still have metadata for an id removed before the upgrade.
        self.delete_kv(&queue_origin_key(id))?;
        self.delete_kv(&queue_mode_key(id))?;
        self.changed(Change::Queue { thread_id });
        self.queue_item(id)
    }

    /// [`Self::queue_add_as`] for a turn that runs in `mode` whoever sends it (a lead's wake turn,
    /// queued behind the person's turn, keeps the mode the lead delegated in, not the mode the queue is sent with).
    /// With `origin`, the turn also keeps the run it is sent for ([`crate::approval::Origin`]): it goes to the turn with
    /// the row ([`Self::queue_take_next_with_origin`]), never through a slot of the thread's another turn could take.
    pub fn queue_add_in(
        &self,
        thread_id: i64,
        text: &str,
        who: Option<&str>,
        mode: Option<crate::approval::Mode>,
        origin: Option<&crate::approval::Origin>,
    ) -> Result<QueueItem, ApiError> {
        let item = self.queue_add_as(thread_id, text, who)?;
        if let Some(m) = mode.and_then(|m| serde_json::to_string(&m).ok()) {
            self.set_kv(&queue_mode_key(item.id), &m)?;
        }
        if let Some(o) = origin.and_then(|o| serde_json::to_string(o).ok()) {
            self.set_kv(&queue_origin_key(item.id), &o)?;
        }
        Ok(item)
    }

    /// The next turn of `thread_id` runs in `mode`, whatever it is started with ([`Self::take_next_mode`]).
    pub fn set_next_mode(
        &self,
        thread_id: i64,
        mode: crate::approval::Mode,
    ) -> Result<(), ApiError> {
        if let Ok(m) = serde_json::to_string(&mode) {
            self.set_kv(&next_mode_key(thread_id), &m)?;
        }
        Ok(())
    }

    /// The person's answer to the access question the chat box asks as they begin typing in `thread_id`:
    /// `true` gives the thread's turns full access, `false` keeps asking as they go.
    pub fn set_thread_access(&self, thread_id: i64, full: bool) -> Result<(), ApiError> {
        self.set_kv(&access_key(thread_id), if full { "full" } else { "ask" })?;
        Ok(())
    }

    /// [`Self::set_thread_access`]'s answer for `thread_id`, kept for every later turn; `None` until it is given.
    pub fn thread_access(&self, thread_id: i64) -> Option<bool> {
        match self.kv(&access_key(thread_id)).ok().flatten()?.as_str() {
            "full" => Some(true),
            "ask" => Some(false),
            _ => None,
        }
    }

    /// The permission mode the person picked in the composer for `thread_id`'s runs: `mode` in `provider`'s own words
    /// (`seq_providers::modes`), kept with the agent it belongs to so another agent's run never reads it.
    pub fn set_thread_permission_mode(
        &self,
        thread_id: i64,
        provider: &str,
        mode: &str,
    ) -> Result<(), ApiError> {
        self.set_kv(&perm_mode_key(thread_id), &format!("{provider}\n{mode}"))?;
        Ok(())
    }

    /// [`Self::set_thread_permission_mode`]'s `(provider, mode)` for `thread_id`; `None` until one is picked.
    pub fn thread_permission_mode(&self, thread_id: i64) -> Option<(String, String)> {
        self.checked_thread_permission_mode(thread_id)
            .ok()
            .flatten()
    }

    pub fn checked_thread_permission_mode(
        &self,
        thread_id: i64,
    ) -> rusqlite::Result<Option<(String, String)>> {
        self.kv(&perm_mode_key(thread_id))?
            .map(|v| {
                let (p, m) = v.split_once('\n').ok_or(rusqlite::Error::InvalidQuery)?;
                Ok((p.to_string(), m.to_string()))
            })
            .transpose()
    }

    /// The mode the queued turn taken last for `thread_id` runs in ([`Self::queue_add_in`]), once: the turn that starts
    /// reads it and it is gone.
    pub fn take_next_mode(&self, thread_id: i64) -> Option<crate::approval::Mode> {
        let k = next_mode_key(thread_id);
        let v = self.kv(&k).ok().flatten()?;
        let _ = self.delete_kv(&k);
        serde_json::from_str(&v).ok()
    }

    /// Who asked for the queued message `id` (J1 `session_prompt`); `None` for the window's own queue rows.
    pub fn prompt_who(&self, id: i64) -> Result<Option<String>, ApiError> {
        Ok(self
            .conn
            .query_row("SELECT who FROM turn_queue WHERE id=?1", [id], |r| r.get(0))
            .optional()?)
    }

    pub fn queue_edit(&self, id: i64, text: &str) -> Result<QueueItem, ApiError> {
        let text = clean(text)?;
        let item = self.queue_item(id)?;
        self.conn.execute(
            "UPDATE turn_queue SET text=?2 WHERE id=?1",
            params![id, text],
        )?;
        self.changed(Change::Queue {
            thread_id: item.thread_id,
        });
        self.queue_item(id)
    }

    /// A live prompt needs its signed grant, which expires when the bridge shuts down.
    pub fn clear_session_prompts(&self) -> rusqlite::Result<usize> {
        self.conn
            .execute("DELETE FROM turn_queue WHERE who GLOB 'live-session:*'", [])
    }

    pub fn remove_session_prompt(&self, thread: i64, marker: &str) -> rusqlite::Result<bool> {
        let removed = self.conn.execute(
            "DELETE FROM turn_queue WHERE thread_id=?1 AND who=?2 AND who GLOB 'live-session:*'",
            params![thread, marker],
        )?;
        if removed > 0 {
            self.changed(Change::Queue { thread_id: thread });
        }
        Ok(removed > 0)
    }

    /// Claim the queue head and reserve the thread before releasing the store lock.
    pub fn claim_session_prompt(&self, thread: i64, marker: &str) -> rusqlite::Result<bool> {
        let tx = self.conn.unchecked_transaction()?;
        if !self.thread(thread)?.is_some_and(|t| !working(&t))
            || self.goal_paused(thread)?
            || !self
                .queue_rows(thread)?
                .first()
                .is_some_and(|r| r.who.as_deref() == Some(marker))
            || !self.remove_session_prompt(thread, marker)?
        {
            return Ok(false);
        }
        crate::store::set_thread_status_tx(&tx, thread, ThreadStatus::Queued, now())?;
        tx.commit()?;
        Ok(true)
    }

    /// Remove a queued message; `false` when there is none with that id (it was sent or removed already).
    pub fn queue_remove(&self, id: i64) -> Result<bool, ApiError> {
        let item = match self.queue_item(id) {
            Err(e) if e.code == "not_found" => return Ok(false),
            r => r?,
        };
        self.conn
            .execute("DELETE FROM turn_queue WHERE id=?1", [id])?;
        self.changed(Change::Queue {
            thread_id: item.thread_id,
        });
        Ok(true)
    }

    /// Put the thread's queue in the order of `ids`, which must be exactly its queued messages: a list made before a send
    /// or an edit elsewhere is a `conflict`, never a silent drop.
    pub fn queue_reorder(&self, thread_id: i64, ids: &[i64]) -> Result<Vec<QueueItem>, ApiError> {
        let mut have: Vec<i64> = self.queue_list(thread_id)?.iter().map(|q| q.id).collect();
        let mut want = ids.to_vec();
        have.sort_unstable();
        want.sort_unstable();
        if have != want {
            return Err(ApiError::conflict(
                "The queue changed; read it again before reordering.",
            ));
        }
        let tx = self.conn.unchecked_transaction()?;
        for (i, id) in ids.iter().enumerate() {
            tx.execute(
                "UPDATE turn_queue SET position=?2 WHERE id=?1",
                params![id, i as i64 + 1],
            )?;
        }
        tx.commit()?;
        self.changed(Change::Queue { thread_id });
        Ok(self.queue_rows(thread_id)?)
    }

    /// The next message to send, taken off the queue: `None` while the thread runs, waits on a question or is queued for
    /// a slot, while its goal is paused, or when nothing is queued. A shell calls it when a turn ends.
    pub fn queue_take_next(&self, thread_id: i64) -> Result<Option<QueueItem>, ApiError> {
        Ok(self.queue_take_next_with_origin(thread_id)?.map(|(q, _)| q))
    }

    /// [`Self::queue_take_next`], with the run the message was queued for ([`Self::queue_add_in`]); one whose record
    /// does not read back is [`crate::approval::Origin::unknown`], never wider than it was.
    pub fn queue_take_next_with_origin(
        &self,
        thread_id: i64,
    ) -> Result<Option<(QueueItem, Option<crate::approval::Origin>)>, ApiError> {
        let t = self.thread_or_refuse(thread_id)?;
        if working(&t) || self.goal_paused(thread_id)? {
            return Ok(None);
        }
        // Discard expired fixes before transferring a mode or origin to the next turn.
        let mut rows = self.queue_rows(thread_id)?.into_iter();
        let mut head = loop {
            let Some(item) = rows.next() else {
                return Ok(None);
            };
            if item.who.as_deref() != Some(crate::sessions::PR_WATCH_WHO)
                || self.pr_fix_wanted(thread_id)
            {
                break item;
            }
            self.queue_remove(item.id)?;
            self.delete_kv(&queue_mode_key(item.id))?;
            self.delete_kv(&queue_origin_key(item.id))?;
        };
        head.order = 1;
        // Only the live session consumer can recheck the signed grant before dequeue.
        if head
            .who
            .as_deref()
            .is_some_and(|w| w.starts_with("live-session:"))
        {
            return Ok(None);
        }
        // Another process may have taken it between the read and now: only the one whose delete counts sends it.
        if self
            .conn
            .execute("DELETE FROM turn_queue WHERE id=?1", [head.id])?
            == 0
        {
            return Ok(None);
        }
        // Its own mode, if it was queued with one, goes to the turn that starts from it.
        let k = queue_mode_key(head.id);
        if let Some(m) = self.kv(&k)? {
            self.set_kv(&next_mode_key(thread_id), &m)?;
            self.delete_kv(&k)?;
        }
        let k = queue_origin_key(head.id);
        let origin = self.kv(&k)?.map(|o| {
            serde_json::from_str(&o).unwrap_or_else(|_| crate::approval::Origin::unknown())
        });
        if origin.is_some() {
            self.delete_kv(&k)?;
        }
        self.changed(Change::Queue { thread_id });
        Ok(Some((head, origin)))
    }
}

/// Why [`Store::turn_retry`] refuses a newest prompt no turn of the owner's on this computer vouched for: a friend's,
/// or one sent from another computer.
pub const NOT_YOURS_TO_RETRY: &str =
    "This message was not sent from here by you: Retry it from the computer it was sent on, or ask whoever wrote it.";

pub(crate) fn queue_mode_key(id: i64) -> String {
    format!("queue.mode.{id}")
}

pub(crate) fn queue_origin_key(id: i64) -> String {
    format!("queue.origin.{id}")
}

pub(crate) fn own_prompt_key(thread_id: i64) -> String {
    format!("turn.own_prompt.{thread_id}")
}

pub(crate) fn access_key(thread_id: i64) -> String {
    format!("thread.access.{thread_id}")
}

pub(crate) fn perm_mode_key(thread_id: i64) -> String {
    format!("thread.permission_mode.{thread_id}")
}

pub(crate) fn next_mode_key(thread_id: i64) -> String {
    format!("turn.mode_next.{thread_id}")
}

/// A thread's next-turn settings (`turn_next`): a timed resume (114 "Auto resume in 5 min") and a model switch (114
/// "Switch to GPT-5.6"), which stays the thread's model until switched again.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct TurnNext {
    pub thread_id: i64,
    pub resume_at: Option<i64>,
    pub agent: Option<String>,
    pub model: Option<String>,
    /// The effort picked with the switched model (a registry id, "high"); the next turns run at it. Kept in `app_kv`
    /// beside the row (no schema change); left out of the JSON when none was picked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

/// The `app_kv` key that holds a thread's switched effort.
pub(crate) fn effort_key(thread_id: i64) -> String {
    format!("turn_next.effort:{thread_id}")
}

/// A turn to run again: the person's last message, on the switched model when there is one, else the last turn's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Retry {
    #[serde(skip)]
    pub mentions: Vec<crate::store::ThreadMention>,
    pub thread_id: i64,
    pub prompt: String,
    pub agent: String,
    pub model: Option<String>,
}

impl Store {
    pub fn turn_next_get(&self, thread_id: i64) -> Result<TurnNext, ApiError> {
        self.thread_or_refuse(thread_id)?;
        Ok(self
            .conn
            .query_row(
                "SELECT resume_at, agent, model FROM turn_next WHERE thread_id=?1",
                [thread_id],
                |r| {
                    Ok(TurnNext {
                        thread_id,
                        resume_at: r.get(0)?,
                        agent: r.get(1)?,
                        model: r.get(2)?,
                        effort: None,
                    })
                },
            )
            .optional()?
            .map(|n| TurnNext {
                effort: self
                    .kv(&effort_key(thread_id))
                    .ok()
                    .flatten()
                    .filter(|e| !e.is_empty()),
                ..n
            })
            .unwrap_or(TurnNext {
                thread_id,
                ..Default::default()
            }))
    }

    fn put_turn_next(&self, n: &TurnNext) -> Result<TurnNext, ApiError> {
        self.conn.execute(
            "INSERT INTO turn_next(thread_id, resume_at, agent, model, updated_at) VALUES(?1,?2,?3,?4,?5)
             ON CONFLICT(thread_id) DO UPDATE SET resume_at=excluded.resume_at, agent=excluded.agent,
             model=excluded.model, updated_at=excluded.updated_at",
            params![n.thread_id, n.resume_at, n.agent, n.model, now()],
        )?;
        self.set_kv(&effort_key(n.thread_id), n.effort.as_deref().unwrap_or(""))?;
        self.turn_next_get(n.thread_id)
    }

    /// Run the thread's last turn again at `at` (epoch ms; `None` cancels). [`Store::turns_due`] hands it back then.
    pub fn turn_resume_at(&self, thread_id: i64, at: Option<i64>) -> Result<TurnNext, ApiError> {
        if at.is_some_and(|a| a <= 0) {
            return Err(ApiError::invalid("Resume at a time after 1970."));
        }
        let mut n = self.turn_next_get(thread_id)?;
        n.resume_at = at;
        self.put_turn_next(&n)
    }

    /// Switch the thread to `provider`'s `model` at `effort` (a registry id; none: the model's default) from its next
    /// turn on (the person's choice; never automatic).
    pub fn turn_switch_model(
        &self,
        thread_id: i64,
        provider: &str,
        model: &str,
        effort: Option<&str>,
    ) -> Result<TurnNext, ApiError> {
        let (provider, model) = (provider.trim().to_lowercase(), model.trim());
        if model.is_empty() {
            return Err(ApiError::invalid("Name the model to switch to."));
        }
        let run = crate::providers::delegate_args(&provider, Some(model), effort)
            .map_err(ApiError::invalid)?;
        let mut n = self.turn_next_get(thread_id)?;
        n.agent = Some(provider);
        n.model = Some(run.model.unwrap_or_else(|| model.to_string()));
        n.effort = run.effort;
        self.put_turn_next(&n)
    }

    /// Clear the thread's model pick (the person chose "Agent default"): the next turns run on `provider`'s first listed
    /// model (`groupchat::default_model`), never Settings' default. The row keeps the agent, which marks the choice as
    /// deliberate.
    pub fn turn_clear_model(&self, thread_id: i64, provider: &str) -> Result<TurnNext, ApiError> {
        let mut n = self.turn_next_get(thread_id)?;
        n.agent = Some(provider.trim().to_lowercase());
        n.model = None;
        n.effort = None;
        self.put_turn_next(&n)
    }

    /// The thread's last turn, to run again (113 "Retry"); refused while it runs or when the person has said nothing.
    pub fn turn_retry(&self, thread_id: i64) -> Result<Retry, ApiError> {
        let t = self.thread_or_refuse(thread_id)?;
        if working(&t) {
            return Err(ApiError::conflict("The turn is still running."));
        }
        // Only the prompt a turn of the owner's vouched for ([`Self::mark_own_prompt`], that row by its id) is sent again on
        // their seat; never the newest row because it is newest, has no author or says "me" (a friend's line kept after
        // it, or a line another computer synced here, is never theirs). With no such row, nothing: fail closed.
        let mark = self.kv(&own_prompt_key(thread_id))?;
        let (id, at) = mark
            .as_deref()
            .and_then(|m| m.split_once(':'))
            .and_then(|(i, a)| Some((i.parse::<i64>().ok()?, a.parse::<i64>().ok()?)))
            .ok_or_else(|| ApiError::conflict(NOT_YOURS_TO_RETRY))?;
        // The row as it was marked: a deleted row's id given to a newer row (no AUTOINCREMENT) differs in its time.
        let prompt: String = self
            .conn
            .query_row(
                "SELECT body FROM messages WHERE id=?1 AND thread_id=?2 AND created_at=?3 AND role='user' AND kind='text'",
                params![id, thread_id, at],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| ApiError::conflict(NOT_YOURS_TO_RETRY))?;
        let next = self.turn_next_get(thread_id)?;
        let last = self.last_turn_identity(thread_id);
        let (agent, model) = match (next.agent, next.model) {
            (Some(a), m) => (a, m),
            _ => last.map_or((t.agent, None), |(a, m)| {
                (a, Some(m).filter(|m| !m.is_empty()))
            }),
        };
        let mut selected = self.conn.prepare_cached(
            "SELECT thread_uid FROM thread_chips WHERE thread_id=?1 AND msg_id=?2 ORDER BY rowid",
        )?;
        let mentions = selected
            .query_map(params![thread_id, id], |r| {
                Ok(crate::store::ThreadMention {
                    thread_uid: r.get(0)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Retry {
            mentions,
            thread_id,
            prompt,
            agent,
            model,
        })
    }

    /// Prompt row `row_id` of `thread_id` is the owner's own, recorded by a turn of theirs on this computer (typed here, queued,
    /// their linked computer's, a routine's, or a child thread's whose lead is theirs): [`Self::turn_retry`] may send it
    /// again on their seat. Nothing else is ever sent again.
    pub fn mark_own_prompt(&self, thread_id: i64, row_id: i64) -> Result<(), ApiError> {
        let at: Option<i64> = self
            .conn
            .query_row(
                "SELECT created_at FROM messages WHERE id=?1 AND thread_id=?2 AND role='user' AND kind='text'",
                params![row_id, thread_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(at) = at {
            self.set_kv(&own_prompt_key(thread_id), &format!("{row_id}:{at}"))?;
        }
        Ok(())
    }

    /// Every timed resume due at `now_ms` whose thread is not running, as the retry to send; each is taken (its time
    /// cleared). A shell calls it on its minute tick.
    pub fn turns_due(&self, now_ms: i64) -> Result<Vec<Retry>, ApiError> {
        self.due_threads(now_ms)?
            .into_iter()
            .filter_map(|id| self.claim_due_turn(id, now_ms).transpose())
            .collect()
    }

    /// List candidates without consuming timers. The shell reserves one launch at a time.
    pub fn due_threads(&self, now_ms: i64) -> Result<Vec<i64>, ApiError> {
        Ok(self
            .conn
            .prepare(
                "SELECT thread_id FROM turn_next WHERE resume_at<=?1 ORDER BY resume_at, thread_id",
            )?
            .query_map([now_ms], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// Recheck the deadline at claim time. Working threads keep their timer, stopped or gone ones lapse.
    pub fn claim_due_turn(&self, thread_id: i64, now_ms: i64) -> Result<Option<Retry>, ApiError> {
        let thread = self.thread(thread_id)?;
        let eligible = thread.filter(|t| !t.archived && !ThreadStatus::Stopped.is(&t.status));
        if eligible.as_ref().is_some_and(working) {
            return Ok(None);
        }
        let taken = self.conn.execute(
            "UPDATE turn_next SET resume_at=NULL, updated_at=?3 WHERE thread_id=?1 AND resume_at<=?2",
            params![thread_id,now_ms,now()],
        )?;
        if taken == 0 || eligible.is_none() {
            return Ok(None);
        }
        Ok(self.turn_retry(thread_id).ok())
    }

    /// Earliest scheduled `resume_at` in Unix milliseconds the shell's resume loop can act on (`None` when none is
    /// scheduled). A resume on a thread that is working, stopped, archived or gone is not a wake: [`Store::turns_due`]
    /// skips or lapses it, and a past-due row here would spin the loop's wait to a millisecond. The loop's bounded
    /// reconciliation and its wake on a run's end cover the row once its thread can take it.
    pub fn next_resume_at(&self) -> Result<Option<i64>, ApiError> {
        let next: Option<i64> = self.conn.query_row(
            "SELECT MIN(tn.resume_at) FROM turn_next tn JOIN threads t ON t.id=tn.thread_id \
             WHERE tn.resume_at IS NOT NULL AND t.archived=0 AND t.status<>'stopped' \
             AND t.status NOT IN ('queued','running','waiting')",
            [],
            |r| r.get(0),
        )?;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::Mutex;
    use std::sync::Arc;

    fn texts(q: &[QueueItem]) -> Vec<(&str, i64)> {
        q.iter().map(|x| (x.text.as_str(), x.order)).collect()
    }

    #[test]
    fn only_unstarted_prompts_return_to_the_queue() {
        let s = Store::memory_db().unwrap();
        let tid = s.create_thread("chat", "codex", None).unwrap();
        s.stage_prompt("started", tid, "same").unwrap();
        s.add_run_message("started", tid, "user", "text", "same")
            .unwrap();
        s.stage_prompt("waiting", tid, "same").unwrap();
        s.queue_add(tid, "later").unwrap();
        s.recover_prompts().unwrap();
        s.recover_prompts().unwrap();
        assert_eq!(
            texts(&s.queue_list(tid).unwrap()),
            [("same", 1), ("later", 2)]
        );
        assert_eq!(s.messages(tid, 0, 10).unwrap().len(), 1);
    }

    /// The chat box asks for access when the person starts typing in it. The answer is the
    /// thread's own, kept for its later turns, and unasked until given.
    #[test]
    fn a_threads_access_answer_is_kept_for_that_thread_only() {
        let s = Store::memory_db().unwrap();
        let (a, b) = (
            s.create_thread("one", "claude", None).unwrap(),
            s.create_thread("two", "claude", None).unwrap(),
        );
        assert_eq!(s.thread_access(a), None, "not asked yet");
        s.set_thread_access(a, true).unwrap();
        assert_eq!((s.thread_access(a), s.thread_access(b)), (Some(true), None));
        assert_eq!(
            s.thread_access(a),
            Some(true),
            "kept, not taken like the next turn's mode"
        );
        s.set_thread_access(a, false).unwrap();
        assert_eq!(
            s.thread_access(a),
            Some(false),
            "keep asking is an answer too"
        );
    }

    /// The composer's permission mode is the thread's own, kept with its agent, and replaced by a later pick.
    #[test]
    fn a_threads_permission_mode_is_kept_with_its_agent() {
        let s = Store::memory_db().unwrap();
        let (a, b) = (
            s.create_thread("one", "claude", None).unwrap(),
            s.create_thread("two", "codex", None).unwrap(),
        );
        assert_eq!(s.thread_permission_mode(a), None, "none picked yet");
        s.set_thread_permission_mode(a, "claude", "plan").unwrap();
        assert_eq!(
            (s.thread_permission_mode(a), s.thread_permission_mode(b)),
            (Some(("claude".into(), "plan".into())), None)
        );
        s.set_thread_permission_mode(a, "codex", "read-only")
            .unwrap();
        assert_eq!(
            s.thread_permission_mode(a),
            Some(("codex".into(), "read-only".into()))
        );
    }

    #[test]
    fn the_queue_lists_edits_reorders_and_removes_in_order() {
        let mut s = Store::memory_db().unwrap();
        let seen = Arc::new(Mutex::new(0));
        let to = seen.clone();
        s.set_change_hook(move |c| {
            assert!(matches!(c, Change::Queue { .. }));
            *to.lock().unwrap() += 1;
        });
        let t = s.create_thread("nova-pricing", "claude", None).unwrap();
        let a = s
            .queue_add(t, " Post the summary to # launch-film ")
            .unwrap();
        let b = s.queue_add(t, "Ask Jordan for final copy").unwrap();
        let c = s.queue_add(t, "Draft the launch email").unwrap();
        assert_eq!(
            (a.text.as_str(), a.order, c.order),
            ("Post the summary to # launch-film", 1, 3)
        );
        let q = s.queue_reorder(t, &[b.id, a.id, c.id]).unwrap();
        assert_eq!(
            texts(&q),
            [
                ("Ask Jordan for final copy", 1),
                ("Post the summary to # launch-film", 2),
                ("Draft the launch email", 3)
            ]
        );
        assert_eq!(
            s.queue_reorder(t, &[a.id, c.id]).unwrap_err().code,
            "conflict",
            "a stale order drops nothing"
        );
        assert_eq!(
            s.queue_reorder(t, &[a.id, a.id, c.id]).unwrap_err().code,
            "conflict"
        );
        assert_eq!(
            s.queue_edit(c.id, "Draft the launch email for Friday")
                .unwrap()
                .order,
            3
        );
        assert!(s.queue_remove(a.id).unwrap());
        assert!(!s.queue_remove(a.id).unwrap());
        assert_eq!(
            texts(&s.queue_list(t).unwrap()),
            [
                ("Ask Jordan for final copy", 1),
                ("Draft the launch email for Friday", 2)
            ]
        );
        assert_eq!(s.queue_add(t, "   ").unwrap_err().code, "invalid");
        assert_eq!(s.queue_edit(4242, "x").unwrap_err().code, "not_found");
        assert_eq!(s.queue_add(4242, "x").unwrap_err().code, "not_found");
        assert_eq!(
            *seen.lock().unwrap(),
            6,
            "three adds, a reorder, an edit, a remove"
        );
    }

    #[test]
    fn the_next_message_waits_for_the_turn_to_end_and_for_a_paused_goal() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("nova-pricing", "claude", None).unwrap();
        assert_eq!(s.queue_take_next(t).unwrap(), None, "nothing queued");
        s.queue_add(t, "first").unwrap();
        s.queue_add(t, "second").unwrap();
        for busy in ["running", "waiting", "queued"] {
            s.set_status(t, busy).unwrap();
            assert_eq!(s.queue_take_next(t).unwrap(), None, "{busy}");
        }
        s.set_status(t, "done").unwrap();
        let goal = s.goal_set(t, "Launch", vec![]).unwrap().id.unwrap();
        s.goal_pause(goal, true).unwrap();
        assert_eq!(
            s.queue_take_next(t).unwrap(),
            None,
            "a paused goal holds the queue"
        );
        s.goal_pause(goal, false).unwrap();
        assert_eq!(s.queue_take_next(t).unwrap().unwrap().text, "first");
        assert_eq!(texts(&s.queue_list(t).unwrap()), [("second", 1)]);
        s.set_status(t, "failed").unwrap();
        assert_eq!(s.queue_take_next(t).unwrap().unwrap().text, "second");
        assert_eq!(s.queue_take_next(t).unwrap(), None);
    }

    #[test]
    fn a_cancelled_steer_cannot_claim_an_identical_repeat() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("Draft", "claude", None).unwrap();
        let old = s.queue_add(t, "Again").unwrap();
        assert!(s.queue_remove(old.id).unwrap());
        let repeat = s.queue_add(t, "Again").unwrap();
        assert!(!s.queue_remove(old.id).unwrap());
        assert_eq!(s.queue_take_next(t).unwrap(), Some(repeat));
    }

    #[test]
    fn the_queue_survives_a_restart() {
        let path = std::env::temp_dir().join(format!(
            "sequence-queue-{}-{}.db",
            std::process::id(),
            now()
        ));
        let s = Store::open(&path).unwrap();
        let t = s.create_thread("nova-pricing", "claude", None).unwrap();
        s.queue_add(t, "Draft the launch email").unwrap();
        drop(s);
        let s = Store::open(&path).unwrap();
        assert_eq!(
            texts(&s.queue_list(t).unwrap()),
            [("Draft the launch email", 1)]
        );
        drop(s);
        let _ = std::fs::remove_file(path);
    }

    /// The effort picked with a switched model is the thread's too, after a reopen (a fresh store on the same file),
    /// until the next switch picks another or none; an effort the model does not take is refused.
    #[test]
    fn a_switch_keeps_its_effort_until_the_next_switch() {
        let path = std::env::temp_dir().join(format!("seq-turn-effort-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let t = {
            let s = Store::open(&path).unwrap();
            let t = s.create_thread("nova-pricing", "claude", None).unwrap();
            let n = s
                .turn_switch_model(t, "claude", "sonnet", Some("high"))
                .unwrap();
            assert_eq!(
                (n.model.as_deref(), n.effort.as_deref()),
                (Some("sonnet"), Some("high"))
            );
            t
        };
        let s = Store::open(&path).unwrap();
        assert_eq!(
            s.turn_next_get(t).unwrap().effort.as_deref(),
            Some("high"),
            "a reopened thread keeps it"
        );
        let n = s.turn_resume_at(t, Some(1_000)).unwrap();
        assert_eq!(n.effort.as_deref(), Some("high"), "a resume keeps it");
        assert_eq!(
            s.turn_switch_model(t, "claude", "sonnet", Some("--yolo"))
                .unwrap_err()
                .code,
            "invalid"
        );
        let n = s.turn_switch_model(t, "codex", "gpt-6-sol", None).unwrap();
        assert_eq!(n.effort, None, "a switch with no effort clears it");
        assert_eq!(s.turn_next_get(t).unwrap().effort, None);
        drop(s);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn retry_resume_and_switch_shape_the_next_turn() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("nova-pricing", "claude", None).unwrap();
        assert_eq!(
            s.turn_retry(t).unwrap_err().code,
            "conflict",
            "nothing to send again"
        );
        let own = s
            .add_message(t, "user", "text", "Ship the pricing editor")
            .unwrap();
        // Changed contract (#327 round 2): only a prompt a turn of the owner's vouched for is sent again.
        s.mark_own_prompt(t, own).unwrap();
        s.add_message(t, "agent", "text", "Sending Composer 2.")
            .unwrap();
        s.remember_turn_identity(t, "cursor", "auto");
        s.set_status(t, "running").unwrap();
        assert_eq!(
            s.turn_retry(t).unwrap_err().code,
            "conflict",
            "still running"
        );
        s.set_status(t, "failed").unwrap();
        let r = s.turn_retry(t).unwrap();
        assert_eq!(
            (r.prompt.as_str(), r.agent.as_str(), r.model.as_deref()),
            ("Ship the pricing editor", "cursor", Some("auto"))
        );

        let n = s.turn_switch_model(t, "Codex", "gpt-6-sol", None).unwrap();
        assert_eq!(
            (n.agent.as_deref(), n.model.as_deref(), n.resume_at),
            (Some("codex"), Some("gpt-6-sol"), None)
        );
        assert_eq!(
            s.turn_retry(t).unwrap().agent,
            "codex",
            "the switch is the thread's model now"
        );
        // The registry passes an unlisted model id that is safe on a command line (a model newer than the build); it
        // refuses one that could be read as a flag, and an agent it cannot run.
        assert_eq!(
            s.turn_switch_model(t, "codex", "--yolo", None)
                .unwrap_err()
                .code,
            "invalid"
        );
        assert_eq!(
            s.turn_switch_model(t, "nonsense", "x", None)
                .unwrap_err()
                .code,
            "invalid"
        );

        let n = s.turn_resume_at(t, Some(1_000)).unwrap();
        assert_eq!(
            (n.resume_at, n.model.as_deref()),
            (Some(1_000), Some("gpt-6-sol")),
            "a resume keeps the switch"
        );
        assert_eq!(s.turn_resume_at(t, Some(0)).unwrap_err().code, "invalid");
        assert!(s.turns_due(999).unwrap().is_empty(), "not yet");
        s.set_status(t, "running").unwrap();
        assert!(
            s.turns_due(1_000).unwrap().is_empty(),
            "a running thread waits"
        );
        s.set_status(t, "failed").unwrap();
        let due = s.turns_due(1_000).unwrap();
        assert_eq!(
            (due.len(), due[0].prompt.as_str(), due[0].agent.as_str()),
            (1, "Ship the pricing editor", "codex")
        );
        assert!(s.turns_due(5_000).unwrap().is_empty(), "taken once");
        assert_eq!(s.turn_next_get(t).unwrap().resume_at, None);
        assert_eq!(
            s.turn_resume_at(4242, Some(1)).unwrap_err().code,
            "not_found"
        );
    }

    /// A thread the person stopped, archived or deleted is never resumed: its timer just lapses, and one bad row
    /// fails no other thread's due retry.
    #[test]
    fn a_due_resume_lapses_on_a_stopped_archived_or_deleted_thread() {
        let s = Store::memory_db().unwrap();
        for name in ["stopped", "archived", "deleted"] {
            let t = s.create_thread(name, "claude", None).unwrap();
            s.add_message(t, "user", "text", "again").unwrap();
            s.turn_resume_at(t, Some(1_000)).unwrap();
        }
        let stopped = s
            .conn
            .query_row("SELECT id FROM threads WHERE title='stopped'", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap();
        let archived = s
            .conn
            .query_row("SELECT id FROM threads WHERE title='archived'", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap();
        let deleted = s
            .conn
            .query_row("SELECT id FROM threads WHERE title='deleted'", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap();
        s.set_status(stopped, "stopped").unwrap();
        s.set_archived(archived, true, crate::store::ArchiveSource::Menu)
            .unwrap();
        s.discard_thread(deleted).unwrap();
        let ok = s.create_thread("fine", "claude", None).unwrap();
        let own = s.add_message(ok, "user", "text", "again").unwrap();
        // Changed contract (#327 round 2): only a prompt a turn of the owner's vouched for is sent again.
        s.mark_own_prompt(ok, own).unwrap();
        s.turn_resume_at(ok, Some(1_000)).unwrap();
        let due = s.turns_due(1_000).unwrap();
        assert_eq!(
            due.iter().map(|r| r.thread_id).collect::<Vec<_>>(),
            [ok],
            "only the live thread's resume fires"
        );
        assert!(
            s.turns_due(2_000).unwrap().is_empty(),
            "the lapsed timers do not come back"
        );
    }

    /// An overdue resume on a thread that is working is not a wake time: the shell's resume loop sleeps
    /// until `next_resume_at`, and a past-due blocked row would spin it at a millisecond. The row wakes the
    /// loop once its thread can take the turn again (the run's end tells the loop).
    #[test]
    fn next_resume_at_skips_a_thread_that_is_working() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("busy", "claude", None).unwrap();
        s.add_message(t, "user", "text", "again").unwrap();
        s.turn_resume_at(t, Some(1_000)).unwrap();
        s.set_status(t, "running").unwrap();
        assert_eq!(
            s.next_resume_at().unwrap(),
            None,
            "a working thread's overdue resume is not a wake"
        );
        s.set_status(t, "done").unwrap();
        assert_eq!(s.next_resume_at().unwrap(), Some(1_000));
    }
    #[test]
    fn coding_session_rows_need_the_live_grant_to_be_claimed() {
        let s = Store::memory_db().unwrap();
        let thread = s.create_thread("Session", "codex", None).unwrap();
        let row = s
            .queue_add_as(thread, "Review", Some("live-session:one"))
            .unwrap();
        assert_eq!(s.queue_take_next(thread).unwrap(), None);
        assert!(!s
            .claim_session_prompt(thread, "live-session:other")
            .unwrap());
        s.set_status(thread, "queued").unwrap();
        assert!(!s.claim_session_prompt(thread, "live-session:one").unwrap());
        s.set_status(thread, "done").unwrap();
        assert!(s.claim_session_prompt(thread, "live-session:one").unwrap());
        assert_eq!(s.thread(thread).unwrap().unwrap().status, "queued");
        assert!(!s.queue_remove(row.id).unwrap());
        s.set_status(thread, "done").unwrap();
        s.queue_add_as(thread, "Dropped", Some("live-session:two"))
            .unwrap();
        let local = s.queue_add(thread, "Local").unwrap();
        assert_eq!(s.clear_session_prompts().unwrap(), 1);
        assert_eq!(s.queue_take_next(thread).unwrap().unwrap().id, local.id);
    }
}
