//! The limit card over the composer: a turn a plan limit stopped, when its usage resets, whether it goes on by itself
//! then, and the person's three answers to it (auto-resume, switch to another signed-in provider now, dismiss).
//!
//! Switching is only ever to a *different* provider the person already signed in to ([`crate::live::Live`]'s
//! failover candidates): never a second account of the same vendor.
use super::now_ms;
use crate::{Api, R};
use sequence_core::store::{Message, Store, Thread, ThreadStatus};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// A turn a plan limit stopped, as the card draws it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct V2LimitHold {
    /// The provider that hit its limit (`claude`, `codex`, ...).
    pub provider: String,
    /// When its usage resets, ms since the epoch.
    pub resets_at_ms: i64,
    /// The turn goes on by itself at the reset: a timed resume is set, or the open turn waits in its pause.
    pub armed: bool,
    /// The turn is still open, waiting in its pause (failover on and every provider out of usage).
    pub waiting: bool,
    /// While it waits: the provider "Switch now" moves it to, when one can take it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub switch_to: Option<String>,
}

/// How many of the thread's newest rows are read for its hold: a limit is the turn's last word, so a few suffice.
const TAIL: i64 = 24;

/// The thread's hold, read from its newest rows (`rows`, oldest first): the last thing its turn said is a plan-limit
/// error with a reset still ahead (the turn ended; `resume_at` is its timed resume, epoch ms), or a pause the open
/// turn still waits in. A prompt, a reply or a move to another provider after it means there is none.
pub(crate) fn hold_of(
    rows: &[Message],
    agent: &str,
    status: &str,
    resume_at: Option<i64>,
    now: i64,
) -> Option<V2LimitHold> {
    let working = ThreadStatus::parse(status).is_some_and(ThreadStatus::is_working);
    let stopped = status == ThreadStatus::Stopped.as_str();
    let mut found: Option<V2LimitHold> = None;
    for m in rows.iter().rev() {
        if m.role == "user" {
            break;
        }
        let body: serde_json::Value = serde_json::from_str(&m.body).unwrap_or_default();
        match (m.kind.as_str(), found.as_mut()) {
            // The provider that hit the limit: the turn's last move names it.
            ("provider_switch", Some(h)) => {
                if let Some(to) = body["to"].as_str() {
                    h.provider = to.into();
                }
                break;
            }
            (_, Some(_)) => {}
            ("paused", None) if working => {
                found = Some(V2LimitHold {
                    provider: agent.into(),
                    resets_at_ms: body["resume_at"].as_i64()? * 1_000,
                    armed: true,
                    waiting: true,
                    switch_to: body["switch_to"].as_str().map(str::to_string),
                });
            }
            ("error", None) => {
                let message = body["message"].as_str().unwrap_or(&m.body);
                if working || stopped || !sequence_core::failover::is_limit_message(message) {
                    return None;
                }
                let resets_at_ms = resume_at
                    .or_else(|| sequence_core::failover::reset_at(message).map(|s| s * 1_000))?;
                if resets_at_ms <= now {
                    return None;
                }
                found = Some(V2LimitHold {
                    provider: agent.into(),
                    resets_at_ms,
                    armed: resume_at.is_some(),
                    waiting: false,
                    switch_to: None,
                });
            }
            ("paused" | "text" | "done" | "failover" | "provider_switch", None) => return None,
            _ => {}
        }
    }
    found
}

/// [`hold_of`] for `thread` as the store has it now.
pub(crate) fn thread_hold(s: &Store, thread: &Thread, now: i64) -> Option<V2LimitHold> {
    let rows = s.messages_before(thread.id, i64::MAX, TAIL).ok()?;
    let resume_at = s.turn_next_get(thread.id).ok().and_then(|n| n.resume_at);
    hold_of(&rows, &thread.agent, &thread.status, resume_at, now)
}

impl Api {
    /// The thread's hold now; `None` when no limit holds it.
    pub fn thread_limit_hold(&self, thread_id: i64) -> R<Option<V2LimitHold>> {
        let s = self.store.lock().map_err(crate::e)?;
        let thread = s
            .thread(thread_id)
            .map_err(crate::e)?
            .ok_or_else(|| format!("thread {thread_id} not found"))?;
        Ok(thread_hold(&s, &thread, now_ms()))
    }

    fn held(&self, thread_id: i64) -> R<V2LimitHold> {
        self.thread_limit_hold(thread_id)?
            .ok_or_else(|| "This thread is not waiting on a usage limit.".into())
    }

    /// The providers "Switch now" can move the held turn to: each signed in, of another provider than the one out of
    /// usage, with room. While the turn waits in its pause, the one its pause found.
    pub fn thread_limit_targets(&self, thread_id: i64) -> R<Vec<String>> {
        let hold = self.held(thread_id)?;
        if hold.waiting {
            return Ok(hold.switch_to.into_iter().collect());
        }
        let live = self.live.get().ok_or("The engine is not running.")?;
        Ok(live
            .failover_candidates(&hold.provider, thread_id)
            .into_iter()
            .map(|(c, _)| c.agent)
            .filter(|a| *a != hold.provider)
            .collect())
    }

    /// The card's "Auto-resume on reset": the app's setting (Settings > Usage) and this held turn with it. On sets the
    /// turn's timed resume at the reset; off cancels it, and ends a turn that waits in its pause.
    pub fn thread_auto_resume(&self, thread_id: i64, on: bool) -> R<Option<V2LimitHold>> {
        let hold = self.held(thread_id)?;
        self.store
            .lock()
            .map_err(crate::e)?
            .set_auto_resume(on)
            .map_err(crate::e)?;
        if hold.waiting {
            if !on {
                self.stop_thread(thread_id)?;
            }
        } else {
            let at = on.then_some(hold.resets_at_ms);
            self.store
                .lock()
                .map_err(crate::e)?
                .turn_resume_at(thread_id, at)
                .map_err(|e| e.message)?;
            if let (true, Some(live)) = (on, self.live.get()) {
                live.resume_wake.notify_one();
            }
        }
        self.thread_limit_hold(thread_id)
    }

    /// "Switch to `to` now": the held turn goes on at once on `to`, one of [`Self::thread_limit_targets`]. A waiting
    /// turn moves through its own pause; an ended one runs its prompt again on `to`, which stays the thread's agent,
    /// with a note saying why. Anything else (the same provider, one signed out or out of usage) is refused.
    pub fn thread_limit_switch(&self, thread_id: i64, to: String) -> R<()> {
        let hold = self.held(thread_id)?;
        if !self.thread_limit_targets(thread_id)?.contains(&to) {
            return Err(format!(
                "{} cannot take this turn now.",
                sequence_core::failover::agent_label(&to)
            ));
        }
        if hold.waiting {
            Api::thread_switch_now(thread_id);
            return Ok(());
        }
        let app = self
            .live
            .get()
            .and_then(|l| l.api())
            .ok_or("The engine is not running.")?;
        let (retry, project) = {
            let s = self.store.lock().map_err(crate::e)?;
            s.turn_resume_at(thread_id, None).map_err(|e| e.message)?;
            s.turn_clear_model(thread_id, &to).map_err(|e| e.message)?;
            let note = sequence_core::failover::note(&hold.provider, &to);
            let event = sequence_core::AgentEvent::Failover {
                from: hold.provider.clone(),
                to: to.clone(),
                note,
            };
            s.add_message(
                thread_id,
                "agent",
                "failover",
                &crate::json_to_string(&event).unwrap_or_default(),
            )
            .map_err(crate::e)?;
            let project = s.thread(thread_id).ok().flatten().and_then(|t| t.project);
            (s.turn_retry(thread_id).map_err(|e| e.message)?, project)
        };
        let events = Arc::clone(&app.events);
        let emit: crate::Emit = Arc::new(move |event| {
            let _ = events.send(
                "thread://event",
                serde_json::json!({ "thread_id": thread_id, "event": event }),
            );
            true
        });
        crate::rt::spawn(async move {
            let _ = app
                .run_agent(
                    thread_id,
                    retry.prompt,
                    retry.agent,
                    sequence_core::approval::Mode::Ask,
                    None,
                    None,
                    project,
                    None,
                    None,
                    None,
                    emit,
                )
                .await;
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_000_000;

    fn row(role: &str, kind: &str, body: serde_json::Value) -> Message {
        Message {
            id: 0,
            thread_id: 1,
            role: role.into(),
            kind: kind.into(),
            body: body.to_string(),
            created_at: 0,
            run_id: None,
        }
    }

    fn limit(text: &str) -> Message {
        row(
            "agent",
            "error",
            serde_json::json!({"type":"error","message":text}),
        )
    }

    fn ask() -> Message {
        row("user", "text", serde_json::json!("fix the build"))
    }

    const LIMIT: &str = "Claude AI usage limit reached|1893456000";

    #[test]
    fn a_limit_that_ended_the_turn_holds_it_until_the_reset() {
        let rows = [ask(), limit(LIMIT)];
        let armed = hold_of(&rows, "claude", "failed", Some(1_893_456_000_000), NOW).unwrap();
        assert_eq!(
            armed,
            V2LimitHold {
                provider: "claude".into(),
                resets_at_ms: 1_893_456_000_000,
                armed: true,
                waiting: false,
                switch_to: None,
            }
        );
        // Auto-resume off: the reset comes from the limit's own words, and nothing is armed.
        let paused = hold_of(&rows, "claude", "failed", None, NOW).unwrap();
        assert_eq!(
            (paused.resets_at_ms, paused.armed),
            (1_893_456_000_000, false)
        );
        // Once the reset has passed, nothing holds the thread.
        assert_eq!(
            hold_of(&rows, "claude", "failed", None, 1_893_456_000_001),
            None
        );
    }

    #[test]
    fn only_a_plan_limit_on_a_thread_at_rest_holds_it() {
        assert_eq!(
            hold_of(
                &[ask(), limit("Rate limit reached for tokens per min")],
                "claude",
                "failed",
                None,
                NOW
            ),
            None
        );
        assert_eq!(
            hold_of(&[ask(), limit(LIMIT)], "claude", "stopped", None, NOW),
            None
        );
        assert_eq!(
            hold_of(&[ask(), limit(LIMIT)], "claude", "running", None, NOW),
            None
        );
        // A newer prompt or reply is past it.
        assert_eq!(
            hold_of(&[limit(LIMIT), ask()], "claude", "failed", None, NOW),
            None
        );
        let reply = row(
            "agent",
            "text",
            serde_json::json!({"type":"text","delta":"done"}),
        );
        assert_eq!(
            hold_of(&[ask(), limit(LIMIT), reply], "claude", "failed", None, NOW),
            None
        );
    }

    #[test]
    fn the_provider_is_the_one_the_turn_last_moved_to() {
        let moved = row(
            "agent",
            "provider_switch",
            serde_json::json!({"type":"provider_switch","from":"claude","to":"codex","reason":"limit"}),
        );
        let rows = [
            ask(),
            moved,
            limit("You've hit your usage limit|1893456000"),
        ];
        assert_eq!(
            hold_of(&rows, "claude", "failed", Some(1_893_456_000_000), NOW)
                .unwrap()
                .provider,
            "codex"
        );
    }

    #[test]
    fn a_turn_waiting_in_its_pause_is_held_and_armed() {
        let paused = row(
            "agent",
            "paused",
            serde_json::json!({"type":"paused","resume_at":1_893_456_000,"switch_to":"codex"}),
        );
        let rows = [ask(), limit(LIMIT), paused];
        let hold = hold_of(&rows, "claude", "running", None, NOW).unwrap();
        assert!(hold.waiting && hold.armed);
        assert_eq!(hold.switch_to.as_deref(), Some("codex"));
        assert_eq!(hold.resets_at_ms, 1_893_456_000_000);
        // A pause the thread no longer waits in (Stop) holds nothing.
        assert_eq!(hold_of(&rows, "claude", "stopped", None, NOW), None);
    }

    /// The thread view carries the hold, and Stop cancels the turn's timed resume.
    #[test]
    fn the_thread_view_carries_the_hold_and_stop_cancels_its_resume() {
        let api = super::super::tests::test_api();
        let t = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("t", "claude", None).unwrap();
            s.add_message(t, "user", "text", "fix the build").unwrap();
            let e = sequence_core::AgentEvent::Error {
                message: LIMIT.into(),
            };
            s.add_message(t, "agent", "error", &crate::json_to_string(&e).unwrap())
                .unwrap();
            s.set_status(t, "failed").unwrap();
            s.turn_resume_at(t, Some(1_893_456_000_000)).unwrap();
            t
        };
        let detail = api.v2_thread_detail(t.to_string()).unwrap();
        assert!(detail.limit.as_ref().is_some_and(|h| h.armed), "{detail:?}");
        api.v2_stop_thread(t.to_string()).unwrap();
        assert_eq!(
            api.turn_next_get(t).unwrap().resume_at,
            None,
            "Stop cancels the resume"
        );
        let hold = api.thread_limit_hold(t).unwrap().unwrap();
        assert!(!hold.armed, "the card says it is paused at the limit");
    }

    /// The card's toggle is the app's setting too, and arms or cancels this turn's resume at its reset.
    #[test]
    fn the_cards_toggle_sets_the_app_setting_and_this_turns_resume() {
        let api = super::super::tests::test_api();
        let t = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("t", "claude", None).unwrap();
            s.add_message(t, "user", "text", "fix the build").unwrap();
            let e = sequence_core::AgentEvent::Error {
                message: LIMIT.into(),
            };
            s.add_message(t, "agent", "error", &crate::json_to_string(&e).unwrap())
                .unwrap();
            s.set_status(t, "failed").unwrap();
            t
        };
        let off = api.thread_auto_resume(t, false).unwrap().unwrap();
        assert!(!off.armed);
        assert!(!api.store.lock().unwrap().auto_resume().unwrap());
        let on = api.thread_auto_resume(t, true).unwrap().unwrap();
        assert!(on.armed);
        assert_eq!(
            api.turn_next_get(t).unwrap().resume_at,
            Some(1_893_456_000_000)
        );
        assert!(api.store.lock().unwrap().auto_resume().unwrap());
    }

    /// "Switch now" never goes to the provider that is out of usage, and nothing moves without a running engine to
    /// check the target is signed in.
    #[test]
    fn switch_now_refuses_the_same_provider_and_an_unchecked_target() {
        let api = super::super::tests::test_api();
        let t = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("t", "claude", None).unwrap();
            s.add_message(t, "user", "text", "fix the build").unwrap();
            let e = sequence_core::AgentEvent::Error {
                message: LIMIT.into(),
            };
            s.add_message(t, "agent", "error", &crate::json_to_string(&e).unwrap())
                .unwrap();
            s.set_status(t, "failed").unwrap();
            t
        };
        assert!(api.thread_limit_switch(t, "claude".into()).is_err());
        assert!(api.thread_limit_switch(t, "codex".into()).is_err());
        assert_eq!(api.turn_next_get(t).unwrap().agent, None, "nothing moved");
    }
}
