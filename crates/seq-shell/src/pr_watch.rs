//! Watching a thread's pull request until it is green or merged (like T3 Code's babysit). The app's `gh` poll
//! ([`Live::start_pr_poll`]) already reads every request still in play once a minute; a watched thread is also told,
//! in its own chat, each time the request's verdict changes: checks failed, a conflict with its base, all green, or
//! landed. On a failed check or a conflict the thread's agent is sent a turn to fix it and push, at most
//! [`FIX_TURNS`] times per watch; it never merges. Landed ends the watch.
use crate::live::Live;
use sequence_core::store::ThreadStatus;
use sequence_core::worktree::PrStatus;
use serde_json::{json, Value};

/// Fix turns one watch sends before it only reports.
pub const FIX_TURNS: u32 = 3;
/// Who the fix turns are from, on the stored prompt and the queue.
pub const WHO: &str = "PR watch";

fn key(tid: i64) -> String {
    format!("thread.pr_watch.{tid}")
}

/// `merged`, `closed`, `conflict`, `red` (a check failed), `pending` (checks running, or GitHub still working out
/// whether it can merge) or `green` (every check passed and it can merge).
pub fn verdict(st: &PrStatus) -> &'static str {
    match st.state.as_str() {
        "merged" => "merged",
        "closed" => "closed",
        _ if st.mergeable == "CONFLICTING" => "conflict",
        _ if st.checks.1 > 0 => "red",
        _ if st.checks.2 > 0 || st.mergeable != "MERGEABLE" => "pending",
        _ => "green",
    }
}

/// What the chat is told for a verdict, and the fix turn when there is one.
fn says(st: &PrStatus, v: &str) -> (Option<String>, Option<String>) {
    let n = st.number;
    let failed: Vec<&str> = st
        .check_rows
        .iter()
        .filter(|c| c.state == "fail")
        .map(|c| c.name.as_str())
        .collect();
    match v {
        "merged" => (Some(format!("PR #{n} merged. Stopped watching.")), None),
        "closed" => (Some(format!("PR #{n} was closed without merging. Stopped watching.")), None),
        "green" => (
            Some(format!("PR #{n}: all {} checks passed and it can merge.", st.checks.0)),
            None,
        ),
        "red" => (
            Some(format!("PR #{n}: checks failed: {}.", failed.join(", "))),
            Some(format!(
                "The checks on pull request #{n} ({}) failed: {}. Read why with `gh pr checks {n}` and \
                 `gh run view --log-failed`, fix the cause on branch {}, commit and push. Do not merge.",
                st.url,
                failed.join(", "),
                st.head
            )),
        ),
        "conflict" => (
            Some(format!("PR #{n} conflicts with {}.", st.base)),
            Some(format!(
                "Pull request #{n} ({}) conflicts with {}. Merge {} into {}, resolve the conflicts, run the checks, \
                 commit and push. Do not force-push and do not merge.",
                st.url, st.base, st.base, st.head
            )),
        ),
        _ => (None, None),
    }
}

impl Live {
    /// Whether thread `tid`'s request is watched: `{watching, verdict, fixes}`.
    pub fn pr_watch_state(&self, tid: i64) -> Value {
        let raw = self.store.lock().unwrap().kv(&key(tid)).ok().flatten();
        match raw.and_then(|r| crate::json_from_str::<Value>(&r).ok()) {
            Some(v) => json!({ "watching": true, "verdict": v["verdict"], "fixes": v["fixes"] }),
            None => json!({ "watching": false, "verdict": null, "fixes": 0 }),
        }
    }

    /// Start (`on`) or stop watching thread `tid`'s request. Starting reads it at once, so the first verdict is told
    /// now, not after the next poll.
    pub async fn pr_watch_set(
        &self,
        tid: i64,
        on: bool,
        path: std::ffi::OsString,
    ) -> crate::R<Value> {
        let stored = self.store.lock().unwrap().set_kv(
            &key(tid),
            &if on {
                json!({ "verdict": null, "fixes": 0 }).to_string()
            } else {
                String::new()
            },
        );
        stored.map_err(crate::e)?;
        if on {
            let st = self.thread_pr_status(tid, path).await;
            if st["state"] == "none" {
                let _ = self.store.lock().unwrap().set_kv(&key(tid), "");
                return Err(format!("Thread {tid} has no pull request to watch."));
            }
        }
        Ok(self.pr_watch_state(tid))
    }

    /// One read of a watched thread's request (called by every good `gh pr view` read): a verdict that changed is
    /// told in the chat once and emitted as `thread://pr_watch`; a failed check or a conflict sends a fix turn while
    /// [`FIX_TURNS`] are left; landed ends the watch. An unwatched thread is left alone.
    pub(crate) fn pr_watch_step(&self, tid: i64, st: &PrStatus) {
        let w = self.pr_watch_state(tid);
        if w["watching"] != true {
            return;
        }
        let v = verdict(st);
        if w["verdict"] == v {
            return;
        }
        let (note, fix) = says(st, v);
        let mut fixes = w["fixes"].as_u64().unwrap_or(0) as u32;
        let fix = fix.filter(|_| fixes < FIX_TURNS);
        let landed = matches!(v, "merged" | "closed");
        {
            let s = self.store.lock().unwrap();
            if let Some(n) = &note {
                let _ = s.add_message(tid, "system", "system", n);
            }
            if fix.is_some() {
                fixes += 1;
            }
            let row = if landed {
                String::new()
            } else {
                json!({ "verdict": v, "fixes": fixes }).to_string()
            };
            let _ = s.set_kv(&key(tid), &row);
        }
        let sent = fix.map(|text| self.send_fix_turn(tid, text, WHO));
        let _ = self.events.send(
            "thread://pr_watch",
            json!({ "thread_id": tid, "verdict": v, "number": st.number, "url": st.url, "note": note,
                    "fix": sent, "fixes": fixes, "watching": !landed }),
        );
    }

    /// Send a fix turn from `who` (the PR watch, or the team checks of `check_fix`): behind a working thread it waits
    /// on the thread's queue; on an idle one it is the next turn. `queued` or `started`.
    pub(crate) fn send_fix_turn(&self, tid: i64, text: String, who: &'static str) -> &'static str {
        self.send_turn_as(tid, text, who.into(), None, None)
    }

    /// [`Self::send_fix_turn`] in `mode`, started or queued: a lead's wake turn runs in the mode its own turn ran in,
    /// whoever sends it. `None` is the fix turns' Ask, and a queued one the sender's mode. A started turn is the app's,
    /// and nobody may be at the computer: it is seated held, so its calls run (full auto), its questions wait for the
    /// person up to the hold and computer use is refused. With `origin` (a lead's wake) it keeps the run it is sent for
    /// instead: a friend's lead's wake is a friend's run, and a lead that only read still only reads.
    pub(crate) fn send_turn_as(
        &self,
        tid: i64,
        text: String,
        who: String,
        mode: Option<sequence_core::approval::Mode>,
        origin: Option<sequence_core::approval::Origin>,
    ) -> &'static str {
        let (busy, agent, project) = {
            let s = self.store.lock().unwrap();
            let t = s.thread(tid).ok().flatten();
            let busy = t.as_ref().is_none_or(|t| {
                ThreadStatus::parse(&t.status).is_some_and(ThreadStatus::is_working)
            });
            (
                busy,
                t.as_ref().map(|t| t.agent.clone()),
                t.and_then(|t| t.project),
            )
        };
        let api = self.api.get().and_then(std::sync::Weak::upgrade);
        let (Some(api), Some(agent), false) = (api, agent, busy) else {
            let _ = self.store.lock().unwrap().queue_add_in(
                tid,
                &text,
                Some(&who),
                mode,
                origin.as_ref(),
            );
            return "queued";
        };
        {
            let s = self.store.lock().unwrap();
            if let Some(m) = mode {
                let _ = s.set_next_mode(tid, m);
            }
            if let Some(o) = &origin {
                let _ = s.set_next_origin(tid, o);
            }
        }
        let events = self.events.clone();
        let emit: crate::Emit = std::sync::Arc::new(move |event| {
            let _ = events.send(
                "thread://event",
                json!({ "thread_id": tid, "event": event }),
            );
            true
        });
        let turn = crate::Turn {
            thread_id: tid,
            prompt: text,
            agent,
            mode: mode.unwrap_or(sequence_core::approval::Mode::Ask),
            model: None,
            effort: None,
            project,
            unattended: true,
            role: None,
            peer: false,
            device: false,
            teammate: None,
            class: seq_usage::RunClass::ChatTurn,
        };
        crate::rt::spawn(async move {
            if let Err(e) = crate::turn::start_turn_by(&api, turn, &who, emit, None).await {
                eprintln!("{who} could not start the fix turn: {e}");
            }
        });
        "started"
    }
}
