//! The "Takes initiative" Bot card (native/scenes `chat/bot_cards`): the pilot's newest run the store started on its
//! own — a routine's side thread or a run one of its tasks recorded — that began without a person writing, and the
//! threads that run spawned. Read only; nothing starts here.
use crate::store::Store;
use rusqlite::{params, OptionalExtension, Result};
use serde::Serialize;

/// The card shows at most this much of the run's last reply.
const MESSAGE_CHARS: usize = 400;
/// A result's detail is its last reply folded to one line of at most this length.
const DETAIL_CHARS: usize = 120;
/// The card lists at most this many results.
const RESULTS_MAX: i64 = 8;
/// Recorded runs read before the newest qualifying one (or none) answers.
const RUNS_MAX: usize = 20;

/// The pilot's newest self-started run and what came of it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Morning {
    /// The run's last agent reply as `last_reply` joins it, its first [`MESSAGE_CHARS`] characters.
    pub message: String,
    /// The reply's time (epoch ms).
    pub at: i64,
    /// The threads the run's turn spawned, newest first, at most [`RESULTS_MAX`].
    pub results: Vec<MorningResult>,
}

/// One thread the run touched: its title, last reply on one line, its state and its thread.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MorningResult {
    pub title: String,
    pub detail: String,
    /// "done", "needs_you" (a held or still-open task) or "failed" (a stopped one reads as failed).
    pub status: String,
    pub thread_id: Option<i64>,
}

fn status_of(state: &str) -> &'static str {
    match state {
        "done" => "done",
        "failed" | "stopped" => "failed",
        _ => "needs_you",
    }
}

fn one_line(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(DETAIL_CHARS)
        .collect()
}

impl Store {
    /// `slug`'s newest recorded run that began without a person message and left an agent reply, or `None` when the
    /// slug is no pilot or no run qualifies. A run began with a person when its first `user`/`text` line names an
    /// author (an assigner's task text, a member's ask); the store's own prompt has no author.
    pub fn pilot_morning(&self, slug: &str) -> Result<Option<Morning>> {
        let slug = slug.to_lowercase();
        if self.teammate(&slug)?.is_none() {
            return Ok(None);
        }
        for tid in self.run_threads(&slug)? {
            if self.person_started(tid)? {
                continue;
            }
            let Some(reply) = self.last_reply(tid)? else {
                continue;
            };
            return Ok(Some(Morning {
                message: reply.chars().take(MESSAGE_CHARS).collect(),
                at: self.reply_at(tid)?,
                results: self.results_of(tid)?,
            }));
        }
        Ok(None)
    }

    /// The threads of the pilot's recorded runs, newest first: its routine runs and each of its tasks' last run
    /// (`data.last_thread` of a pilot's automation, `data.last_run.thread_id` of an assigned task).
    fn run_threads(&self, slug: &str) -> Result<Vec<i64>> {
        let mut tids: Vec<i64> = self
            .routine_runs(Some(slug), RUNS_MAX)?
            .into_iter()
            .filter_map(|r| r.thread_id)
            .collect();
        let mut st = self.conn.prepare(
            "SELECT data FROM control_items WHERE json_valid(data)
             AND (agent=?1 OR COALESCE(json_extract(data,'$.pilot'), json_extract(data,'$.captain'))=?2)",
        )?;
        let rows = st.query_map(params![format!("mate:{slug}"), slug], |r| {
            r.get::<_, String>(0)
        })?;
        for row in rows {
            let data: serde_json::Value = crate::json_from_str(&row?).unwrap_or_default();
            if let Some(t) = data["last_thread"]
                .as_i64()
                .or_else(|| data["last_run"]["thread_id"].as_i64())
            {
                tids.push(t);
            }
        }
        tids.sort_unstable_by(|a, b| b.cmp(a));
        tids.dedup();
        Ok(tids)
    }

    /// The thread's first `user`/`text` line names an author: a member opened it.
    fn person_started(&self, thread_id: i64) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT author IS NOT NULL FROM messages WHERE thread_id=?1 AND role='user' AND kind='text' ORDER BY id LIMIT 1",
                [thread_id],
                |r| r.get::<_, bool>(0),
            )
            .optional()?
            .unwrap_or(false))
    }

    /// The newest agent text's time in the thread (the reply `last_reply` reads).
    fn reply_at(&self, thread_id: i64) -> Result<i64> {
        Ok(self
            .conn
            .query_row(
                "SELECT created_at FROM messages WHERE thread_id=?1 AND role='agent' AND kind='text' ORDER BY id DESC LIMIT 1",
                [thread_id],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0))
    }

    /// The run's spawned threads, newest first, at most [`RESULTS_MAX`].
    fn results_of(&self, thread_id: i64) -> Result<Vec<MorningResult>> {
        let mut st = self.conn.prepare(
            "SELECT id, title, status FROM threads WHERE parent_id=?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = st.query_map(params![thread_id, RESULTS_MAX], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        let mut out = vec![];
        for row in rows {
            let (id, title, status) = row?;
            out.push(MorningResult {
                title,
                detail: self.last_reply(id)?.map_or(String::new(), |r| one_line(&r)),
                status: status_of(&status).into(),
                thread_id: Some(id),
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::teammates::Teammate;

    fn pilot(s: &Store, id: &str) -> Teammate {
        let t: Teammate = serde_json::from_value(
            serde_json::json!({ "id": id, "name": "Ada", "agent": "claude" }),
        )
        .unwrap();
        s.put_teammate(&t).unwrap();
        t
    }

    /// A routine run's side thread: the scheduler's un-authored prompt, then `answer` when given.
    fn routine(s: &Store, home: i64, t: &Teammate, answer: &str) -> i64 {
        let run = s.begin_routine_run(&t.id, "at", "running", "").unwrap();
        let tid = s
            .create_thread("Morning check", &t.agent, Some(home))
            .unwrap();
        s.set_routine_thread(run, tid).unwrap();
        s.add_message(tid, "user", "text", "look around").unwrap();
        if !answer.is_empty() {
            s.add_text_events(tid, &[answer.to_string()]).unwrap();
            s.add_message(tid, "agent", "exit", "{}").unwrap();
        }
        s.end_routine_run(run, "done", "").unwrap();
        tid
    }

    /// A run still speaking has no reply yet; the morning is the last run that left one.
    #[test]
    fn a_run_without_a_reply_yields_to_the_one_before() {
        let s = Store::memory_db().unwrap();
        let ada = pilot(&s, "ada");
        let home = s.create_thread("Ada", "claude", None).unwrap();
        routine(&s, home, &ada, "Yesterday's note.");
        routine(&s, home, &ada, "");
        assert_eq!(
            s.pilot_morning("ada").unwrap().unwrap().message,
            "Yesterday's note."
        );
    }
}
