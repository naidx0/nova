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
    /// The id of the row that holds the turn (its limit error or its pause): which limit this is, so a switch acts on
    /// the one the person saw and never on a newer turn that hit the same provider's limit since.
    #[serde(rename = "id")]
    pub row: i64,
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
                    row: m.id,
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
                    row: m.id,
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
    /// usage, with room, checked now. While the turn waits in its pause, the one its pause found, if it still passes.
    pub fn thread_limit_targets(&self, thread_id: i64) -> R<Vec<String>> {
        let hold = self.held(thread_id)?;
        Ok(self
            .checked_targets(&hold, thread_id)?
            .into_iter()
            .map(|(agent, _)| agent)
            .collect())
    }

    /// [`Self::thread_limit_targets`], each with the account it was checked on (signed in, plan and usage). Without a
    /// running engine nothing can be checked, so nothing is a target.
    fn checked_targets(&self, hold: &V2LimitHold, thread_id: i64) -> R<Vec<(String, String)>> {
        let live = self.live.get().ok_or("The engine is not running.")?;
        Ok(live
            .failover_candidates(&hold.provider, thread_id)
            .into_iter()
            .map(|(c, account)| (c.agent, account))
            .filter(|(agent, _)| *agent != hold.provider)
            .filter(|(agent, _)| !hold.waiting || hold.switch_to.as_deref() == Some(agent.as_str()))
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

    /// "Switch to `to` now": the held turn goes on at once on `to`, one of [`Self::thread_limit_targets`] checked again
    /// now. A waiting turn moves through its own pause; an ended one runs its prompt again on `to`, which stays the
    /// thread's agent, with a note saying why, and opens on the account `to` was just checked on or not at all.
    /// Anything else (the same provider, one signed out or out of usage) is refused and changes nothing.
    pub fn thread_limit_switch(&self, thread_id: i64, to: String) -> R<()> {
        let hold = self.held(thread_id)?;
        let account = self
            .checked_targets(&hold, thread_id)?
            .into_iter()
            .find_map(|(agent, account)| (agent == to).then_some(account))
            .ok_or_else(|| {
                format!(
                    "{} cannot take this turn now.",
                    sequence_core::failover::agent_label(&to)
                )
            })?;
        let live = self.live.get().ok_or("The engine is not running.")?;
        if hold.waiting {
            // The pause opens `to` on the account it was just checked on, not the one it was checked on at the pause.
            if !live.recheck_switch(thread_id, &to, &account) {
                return Err("This thread is no longer waiting on a usage limit.".into());
            }
            Api::thread_switch_now(thread_id);
            return Ok(());
        }
        let app = live.api().ok_or("The engine is not running.")?;
        let (retry, project, token) = {
            let s = self.store.lock().map_err(crate::e)?;
            let (retry, project) = commit_switch(&s, thread_id, &hold, &to, now_ms())?;
            // Bound while the lock is held and the thread reads as working: no send can start a turn that takes it.
            (retry, project, live.bind_switch(thread_id, &to, account))
        };
        let live = Arc::clone(live);
        let events = Arc::clone(&app.events);
        let emit: crate::Emit = Arc::new(move |event| {
            let _ = events.send(
                "thread://event",
                serde_json::json!({ "thread_id": thread_id, "event": event }),
            );
            true
        });
        crate::rt::spawn(async move {
            let ran = app
                .run_agent_as(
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
                    emit.clone(),
                    false,
                    None,
                    None,
                    &retry.mentions,
                    None,
                )
                .await;
            if let Err(message) = ran {
                live.unbind_switch(thread_id, token);
                if let Ok(s) = app.store.lock() {
                    if s.thread(thread_id).ok().flatten().is_some_and(|t| {
                        ThreadStatus::parse(&t.status) == Some(ThreadStatus::Queued)
                    }) {
                        let _ = s.set_status(thread_id, ThreadStatus::Failed.as_str());
                    }
                    let event = sequence_core::AgentEvent::Error {
                        message: message.clone(),
                    };
                    let _ = s.add_message(
                        thread_id,
                        "agent",
                        "error",
                        &crate::json_to_string(&event).unwrap_or_default(),
                    );
                }
                let _ = emit(sequence_core::AgentEvent::Error { message });
            }
        });
        Ok(())
    }
}

/// The ended turn's switch to `to`, under one store lock: every check first (the very limit the person saw, `seen`,
/// still holds it, nothing started on it since, and its prompt is the person's own to send again), then the writes (the
/// timed resume cancelled, `to` the thread's agent, the note, the thread queued). A refused switch writes nothing, so a
/// send that won the race keeps its state; one that comes after finds the thread working and waits its turn.
fn commit_switch(
    s: &Store,
    thread_id: i64,
    seen: &V2LimitHold,
    to: &str,
    now: i64,
) -> R<(sequence_core::turnqueue::Retry, Option<String>)> {
    let thread = s
        .thread(thread_id)
        .map_err(crate::e)?
        .ok_or_else(|| format!("thread {thread_id} not found"))?;
    thread_hold(s, &thread, now)
        .filter(|h| !h.waiting && h.row == seen.row && h.provider == seen.provider)
        .ok_or("This thread is no longer waiting on a usage limit.")?;
    let from = seen.provider.as_str();
    let mut retry = s.turn_retry(thread_id).map_err(|e| e.message)?;
    s.turn_resume_at(thread_id, None).map_err(|e| e.message)?;
    s.turn_clear_model(thread_id, to).map_err(|e| e.message)?;
    let event = sequence_core::AgentEvent::Failover {
        from: from.into(),
        to: to.into(),
        note: sequence_core::failover::note(from, to),
    };
    s.add_message(
        thread_id,
        "agent",
        "failover",
        &crate::json_to_string(&event).unwrap_or_default(),
    )
    .map_err(crate::e)?;
    s.set_status(thread_id, ThreadStatus::Queued.as_str())
        .map_err(crate::e)?;
    (retry.agent, retry.model) = (to.into(), None);
    Ok((retry, thread.project))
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
                row: 0,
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
        let (t, id) = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("t", "claude", None).unwrap();
            s.add_message(t, "user", "text", "fix the build").unwrap();
            let e = sequence_core::AgentEvent::Error {
                message: LIMIT.into(),
            };
            let id = s
                .add_message(t, "agent", "error", &crate::json_to_string(&e).unwrap())
                .unwrap();
            s.set_status(t, "failed").unwrap();
            (t, id)
        };
        let off = api.thread_auto_resume(t, false).unwrap().unwrap();
        assert!(!off.armed);
        assert!(!api.store.lock().unwrap().auto_resume().unwrap());
        let on = api.thread_auto_resume(t, true).unwrap().unwrap();
        assert!(on.armed);
        let detail = api.v2_thread_detail(t.to_string()).unwrap();
        assert_eq!(serde_json::to_value(detail).unwrap()["limit"]["id"], id);
        assert_eq!(serde_json::to_value(on).unwrap()["id"], id);
        assert_eq!(
            api.turn_next_get(t).unwrap().resume_at,
            Some(1_893_456_000_000)
        );
        assert!(api.store.lock().unwrap().auto_resume().unwrap());
    }

    /// A limited thread at rest: the person's own prompt (marked as theirs when `own`), the limit, its timed resume.
    fn limited(api: &Api, own: bool) -> i64 {
        let s = api.store.lock().unwrap();
        let t = s.create_thread("t", "claude", None).unwrap();
        let ask = s.add_message(t, "user", "text", "fix the build").unwrap();
        if own {
            s.mark_own_prompt(t, ask).unwrap();
        }
        let e = sequence_core::AgentEvent::Error {
            message: LIMIT.into(),
        };
        s.add_message(t, "agent", "error", &crate::json_to_string(&e).unwrap())
            .unwrap();
        s.set_status(t, "failed").unwrap();
        s.turn_resume_at(t, Some(1_893_456_000_000)).unwrap();
        t
    }

    /// The hold the card shows for `t` now: what the person presses "Switch now" on.
    fn seen(api: &Api, t: i64) -> V2LimitHold {
        api.thread_limit_hold(t).unwrap().unwrap()
    }

    fn failover_notes(api: &Api, t: i64) -> usize {
        let s = api.store.lock().unwrap();
        let rows = s.messages(t, 0, 100).unwrap();
        rows.iter().filter(|m| m.kind == "failover").count()
    }

    /// The switch is checked and written under one lock, checks first: one the store refuses (the prompt is not the
    /// person's own to send again), or one a send got to first (a newer prompt), leaves the timed resume, the agent and
    /// the notes as they were. Control: an allowed switch writes all three.
    #[test]
    fn a_refused_or_overtaken_switch_changes_nothing() {
        let api = super::super::tests::test_api();
        let unchanged = |t: i64| {
            let n = api.turn_next_get(t).unwrap();
            assert_eq!(
                n.resume_at,
                Some(1_893_456_000_000),
                "the resume stays armed"
            );
            assert_eq!(n.agent, None, "the agent stays");
            assert_eq!(failover_notes(&api, t), 0, "no note");
        };
        let not_own = limited(&api, false);
        let held = seen(&api, not_own);
        let s = api.store.lock().unwrap();
        assert!(commit_switch(&s, not_own, &held, "codex", NOW).is_err());
        drop(s);
        unchanged(not_own);

        let overtaken = limited(&api, true);
        let held = seen(&api, overtaken);
        api.store
            .lock()
            .unwrap()
            .add_message(overtaken, "user", "text", "never mind, do this")
            .unwrap();
        let s = api.store.lock().unwrap();
        assert!(commit_switch(&s, overtaken, &held, "codex", NOW).is_err());
        drop(s);
        unchanged(overtaken);

        let allowed = limited(&api, true);
        let held = seen(&api, allowed);
        let s = api.store.lock().unwrap();
        let (retry, _) = commit_switch(&s, allowed, &held, "codex", NOW).unwrap();
        drop(s);
        assert_eq!(
            (retry.agent.as_str(), retry.prompt.as_str()),
            ("codex", "fix the build")
        );
        let n = api.turn_next_get(allowed).unwrap();
        assert_eq!((n.resume_at, n.agent.as_deref()), (None, Some("codex")));
        assert_eq!(failover_notes(&api, allowed), 1);
    }

    /// A switch acts on the limit the person saw. A newer turn of theirs that hit the same provider's limit while the
    /// switch was being checked is a different hold: the switch is refused and writes nothing. Control: the same switch
    /// on the hold as it stands now goes through.
    #[test]
    fn a_switch_never_takes_a_newer_turn_that_hit_the_same_limit() {
        let api = super::super::tests::test_api();
        let t = limited(&api, true);
        let first = seen(&api, t);
        {
            let s = api.store.lock().unwrap();
            let ask = s.add_message(t, "user", "text", "now this").unwrap();
            s.mark_own_prompt(t, ask).unwrap();
            let e = sequence_core::AgentEvent::Error {
                message: LIMIT.into(),
            };
            s.add_message(t, "agent", "error", &crate::json_to_string(&e).unwrap())
                .unwrap();
            s.set_status(t, "failed").unwrap();
        }
        let now = seen(&api, t);
        assert_eq!(now.provider, first.provider, "the same provider's limit");
        assert_ne!(now.row, first.row, "but another limit");

        let s = api.store.lock().unwrap();
        assert!(commit_switch(&s, t, &first, "codex", NOW).is_err());
        drop(s);
        let n = api.turn_next_get(t).unwrap();
        assert_eq!(
            (n.resume_at, n.agent),
            (Some(1_893_456_000_000), None),
            "nothing written"
        );
        assert_eq!(failover_notes(&api, t), 0);

        let s = api.store.lock().unwrap();
        let (retry, _) = commit_switch(&s, t, &now, "codex", NOW).unwrap();
        assert_eq!(retry.prompt, "now this");
    }

    /// The switch leaves the thread working before the lock is let go, so a send that comes in before its turn starts
    /// queues behind it instead of starting a turn of its own (one that would take the switch's checked account).
    #[test]
    fn a_committed_switch_leaves_the_thread_working_so_a_send_waits() {
        let api = super::super::tests::test_api();
        let t = limited(&api, true);
        let held = seen(&api, t);
        let s = api.store.lock().unwrap();
        commit_switch(&s, t, &held, "codex", NOW).unwrap();
        let status = s.thread(t).unwrap().unwrap().status;
        assert!(
            ThreadStatus::parse(&status).is_some_and(ThreadStatus::is_working),
            "{status}"
        );
        drop(s);
        assert_eq!(api.thread_limit_hold(t).unwrap(), None, "the card is gone");
    }

    /// A turn waiting in its pause names the provider it would move to when it paused. That pick is checked again before
    /// it is offered or taken: with nothing to check it on (no engine), it is neither.
    #[test]
    fn a_waiting_turns_pick_is_checked_again_never_trusted() {
        let api = super::super::tests::test_api();
        let t = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("t", "claude", None).unwrap();
            s.add_message(t, "user", "text", "fix the build").unwrap();
            let paused = sequence_core::AgentEvent::Paused {
                resume_at: 1_893_456_000,
                switch_to: Some("codex".into()),
            };
            s.add_message(
                t,
                "agent",
                "paused",
                &crate::json_to_string(&paused).unwrap(),
            )
            .unwrap();
            s.set_status(t, "running").unwrap();
            t
        };
        assert!(api.thread_limit_hold(t).unwrap().unwrap().waiting);
        assert!(
            api.thread_limit_targets(t).is_err(),
            "never the paused pick unchecked"
        );
        assert!(api.thread_limit_switch(t, "codex".into()).is_err());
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
