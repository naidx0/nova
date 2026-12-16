//! The shell's side of a context handoff (`sequence_core::context_handoff`): the seat a chat turn takes, what the next
//! send would do (said before it), the session a handed turn prompts, which writes the record's state when the new
//! agent took the message or refused it, and the sentences a handoff that never reached its agent ends with.
use async_trait::async_trait;
use seq_providers::{Decision, Result, Session};
use sequence_core::context_handoff::{
    self as handoff, Built, Next, Plan, Seat, Settled, Side, State,
};
use sequence_core::event::AgentEvent;
use sequence_core::failover::agent_label;
use sequence_core::sync::Mutex;
use sequence_core::Store;
use std::sync::Arc;
use tokio::sync::mpsc;

/// The seat a chat turn of `agent` takes on `thread_id`, and for a thread from before the ledger the agent its last turn
/// ran on with the account that agent runs on now.
pub(crate) fn seat_of(
    lv: &crate::live::Live,
    store: &Mutex<Store>,
    thread_id: i64,
    agent: &str,
) -> (Seat, Option<(String, String)>) {
    let before = {
        let s = store.lock().unwrap();
        s.last_turn_identity(thread_id)
            .map(|(a, _)| a)
            .or_else(|| s.thread(thread_id).ok().flatten().map(|t| t.agent))
    };
    let account = |a: &str| lv.account_for(thread_id, a).account_id;
    (
        Seat {
            agent: agent.to_string(),
            account: account(agent),
        },
        before.map(|a| (account(&a), a)),
    )
}

/// Whether a chat turn of `agent` takes part in context handoff here: a chat can run it, it is on this computer
/// (`detected`), and it is not the CLI's own compaction (`text`, the message; `None` before there is one).
pub(crate) fn hands_off(
    detected: &[sequence_core::detect::DetectedCli],
    agent: &str,
    text: Option<&str>,
) -> bool {
    seq_providers::chat_runnable(agent)
        && detected.iter().any(|d| d.kind == agent)
        && !text
            .is_some_and(|t| seq_providers::compacts(agent) && t.trim() == seq_providers::COMPACT)
}

/// What a send on `seat` with `side` does to `thread_id` before its turn.
pub(crate) fn next(
    s: &Store,
    thread_id: i64,
    (seat, before): &(Seat, Option<(String, String)>),
    side: &Side,
) -> rusqlite::Result<Next> {
    s.handoff_next(thread_id, seat, side, |a| {
        before
            .as_ref()
            .filter(|(_, b)| b == a)
            .map(|(acc, _)| acc.clone())
            .unwrap_or_default()
    })
}

/// What the next send would do before its turn, said before the send; reading it writes nothing.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "next", rename_all = "snake_case")]
pub enum Preview {
    Same,
    ModelChange { from: Side, to: Side },
    Handoff { from: Vec<Side>, to: Side },
}

impl crate::Api {
    /// What the next chat turn of `thread_id` on `agent` with `model` and `effort` does before it runs, by the rule the
    /// turn decides with (docs/CORE-API.md "Context handoff"). Nothing is written and nothing is settled.
    pub fn handoff_preview(
        &self,
        thread_id: i64,
        agent: &str,
        model: Option<&str>,
        effort: Option<&str>,
    ) -> crate::R<Preview> {
        let Some(lv) = self
            .live
            .get()
            .filter(|lv| hands_off(&lv.detected(), agent, None))
        else {
            return Ok(Preview::Same);
        };
        let seat = seat_of(lv, &self.store, thread_id, agent);
        let s = self.store.lock().unwrap();
        // A send with no model runs the thread's default-model order (`start_turn`), so the preview names that model.
        let top = (s.thread(thread_id).ok().flatten()).is_some_and(|t| t.parent_id.is_none());
        let order = match model {
            None if top => sequence_core::groupchat::thread_default(&s, thread_id, agent),
            _ => None,
        };
        let side = Side {
            agent: agent.to_string(),
            model: (model.map(str::to_string))
                .or(order.as_ref().map(|m| m.model.clone()))
                .unwrap_or_default(),
            effort: effort.map(str::to_string).or(order.and_then(|m| m.effort)),
        };
        Ok(
            match next(&s, thread_id, &seat, &side).map_err(|e| e.to_string())? {
                Next::Same => Preview::Same,
                Next::ModelChanged { from, to } => Preview::ModelChange { from, to },
                Next::Handoff(plan) => Preview::Handoff {
                    from: plan.from,
                    to: plan.to,
                },
            },
        )
    }
}

/// A send in a thread's own chat that calls only its one plain agent (a thread made from New is a chat of the person and
/// one agent): what it planned at send, as a one-to-one turn plans it, for the run that answers.
pub(crate) struct Own {
    pub member: String,
    pub run: String,
    pub seat: (Seat, Option<(String, String)>),
    pub side: Side,
    pub plan: Option<(Plan, usize)>,
}

impl crate::Api {
    /// A send to `chat_id` calling `to` decides what a one-to-one turn decides at send, when the call is its thread's own
    /// chat's one plain agent: a model change writes its row, a handoff's row goes in before the person's line. `Err`: not
    /// even the frame fits beside the message, and the row says why. `None`: a room, a Pilot, more than one called, a
    /// compaction or an agent this computer cannot run.
    pub(crate) fn own_turn(
        &self,
        chat_id: &str,
        thread_id: i64,
        to: &[String],
        text: &str,
    ) -> std::result::Result<Option<Own>, String> {
        use sequence_core::groupchat::{chat_id_of, is_room, member_teammate};
        let (Some(lv), [member]) = (self.live.get(), to) else {
            return Ok(None);
        };
        let (agent, picked) = {
            let s = self.store.lock().unwrap();
            let own = chat_id == chat_id_of(thread_id)
                && s.thread(thread_id)
                    .ok()
                    .flatten()
                    .is_some_and(|t| !is_room(&t.kind));
            let plain = s
                .chat_members(chat_id)
                .unwrap_or_default()
                .into_iter()
                .find(|m| {
                    m.id == *member
                        && m.kind == sequence_core::group::MemberKind::Agent
                        && member_teammate(&m.id).is_none()
                })
                .and_then(|m| m.agent)
                .filter(|a| own && !a.starts_with("tm:"));
            let Some(agent) = plain else { return Ok(None) };
            (agent, s.member_model(chat_id, member))
        };
        if !hands_off(&lv.detected(), &agent, Some(text)) {
            return Ok(None);
        }
        let seat = seat_of(lv, &self.store, thread_id, &agent);
        let side = Side {
            agent: agent.clone(),
            model: picked.as_ref().map(|m| m.model.clone()).unwrap_or_default(),
            effort: picked.and_then(|m| m.effort),
        };
        let run = self.runs.run_id(thread_id, &agent);
        let s = self.store.lock().unwrap();
        let e = |x: rusqlite::Error| x.to_string();
        s.settle_orphan_context_handoffs(thread_id).map_err(e)?;
        let plan = match next(&s, thread_id, &seat, &side).map_err(e)? {
            Next::Same => None,
            Next::ModelChanged { from, to } => {
                s.record_model_change(thread_id, &from, &to).map_err(e)?;
                None
            }
            Next::Handoff(plan) => {
                let needs = sequence_core::context::estimate_tokens(&handoff::with_message(text));
                let model = Some(side.model.as_str()).filter(|m| !m.is_empty());
                let budget = handoff::budget(handoff::window_for(&agent, model), needs);
                let turns = s
                    .handoff_turns(thread_id, plan.since, i64::MAX)
                    .map_err(e)?;
                if handoff::build(&turns, &plan.from, plan.since > 0, budget).is_none() {
                    let why = too_small(&agent);
                    s.record_context_handoff(thread_id, &plan, &run, Some(&why))
                        .map_err(e)?;
                    return Err(why);
                }
                s.record_context_handoff(thread_id, &plan, &run, None)
                    .map_err(e)?;
                Some((plan, budget))
            }
        };
        Ok(Some(Own {
            member: member.clone(),
            run,
            seat,
            side,
            plan,
        }))
    }
}

/// [`Own`] for its run. Dropped on every way out (the run ended, its agent could not start, or the person stopped it and
/// its task was aborted mid-open), it settles a handoff the agent never took, so no divider stays pending.
pub(crate) struct OwnRun {
    pub own: Own,
    lv: Arc<crate::live::Live>,
    thread_id: i64,
    /// The person's line the run opened at ([`own_open`]); `None` until its CLI is open.
    pub mark: Option<i64>,
}

impl OwnRun {
    pub(crate) fn new(own: Own, lv: Arc<crate::live::Live>, thread_id: i64) -> Self {
        OwnRun {
            own,
            lv,
            thread_id,
            mark: None,
        }
    }

    /// The handoff never reached its agent for `why`, said now rather than as a stop.
    pub(crate) fn unsent(&self, why: Unsent) {
        unsent(
            &self.lv.store,
            self.thread_id,
            &self.own.run,
            &self.own.side.agent,
            why,
        );
    }
}

impl Drop for OwnRun {
    fn drop(&mut self) {
        match self.mark {
            Some(mark) => own_end(&self.lv, self.thread_id, &self.own, mark),
            None => self.unsent(Unsent::Stopped),
        }
    }
}

/// [`Own`]'s run once its CLI is open (`resumed`: it holds the conversation already). A planned handoff's turns go in
/// front of `prompt` and the session settles the record when the agent takes them; with none, the seat holds the thread
/// up to the person's line now. Returns the session, the prompt and that line's id.
pub(crate) fn own_open(
    store: &Arc<Mutex<Store>>,
    thread_id: i64,
    own: &Own,
    session: Box<dyn Session>,
    resumed: bool,
    prompt: &str,
) -> (Box<dyn Session>, String, i64) {
    let mark = store
        .lock()
        .unwrap()
        .messages(thread_id, 0, 20)
        .unwrap_or_default()
        .iter()
        .rfind(|m| m.role == "user" && m.kind == "text")
        .map_or(0, |m| m.id);
    let Some((plan, budget)) = &own.plan else {
        let _ = store
            .lock()
            .unwrap()
            .handoff_begin(thread_id, &own.seat.0, &own.side, mark);
        return (session, prompt.to_string(), mark);
    };
    let after = if resumed { plan.since } else { 0 };
    let turns = store.lock().unwrap().handoff_turns(thread_id, after, mark);
    let Some(built) = turns
        .ok()
        .and_then(|turns| handoff::build(&turns, &plan.from, after > 0, *budget))
    else {
        // It no longer fits: the record says so and nothing moves, so the next send plans it again.
        unsent(
            store,
            thread_id,
            &own.run,
            &own.side.agent,
            Unsent::TooSmall,
        );
        return (session, prompt.to_string(), mark);
    };
    let prompt = sequence_core::context::pack_turn(&built.text, "", prompt);
    let session = Box::new(Handing {
        inner: session,
        store: store.clone(),
        thread_id,
        run: own.run.clone(),
        seat: own.seat.0.clone(),
        side: own.side.clone(),
        mark,
        built: Some(built),
    });
    (session, prompt, mark)
}

/// [`Own`]'s run has ended: a handoff it never delivered says why, and when failover finished the turn on another agent,
/// that agent's seat holds the thread.
pub(crate) fn own_end(lv: &crate::live::Live, thread_id: i64, own: &Own, mark: i64) {
    if own.plan.is_none() {
        return;
    }
    let moved = lv
        .store
        .lock()
        .unwrap()
        .handoff_run_moved_to(thread_id, &own.run)
        .ok()
        .flatten();
    let why = match &moved {
        Some(to) => Unsent::Moved(to),
        None => Unsent::Stopped,
    };
    unsent(&lv.store, thread_id, &own.run, &own.side.agent, why);
    if let Some(to) = moved {
        let seat = Seat {
            account: lv.account_for(thread_id, &to).account_id,
            agent: to.clone(),
        };
        let side = Side {
            agent: to,
            ..Side::default()
        };
        let _ = lv
            .store
            .lock()
            .unwrap()
            .handoff_moved(thread_id, &own.seat.0, &seat, &side, mark);
    }
}

/// Why a send that needed a handoff failed before anything was sent: the frame and the message do not fit.
pub fn too_small(agent: &str) -> String {
    format!(
        "{}'s window cannot hold this thread's context with your message. Shorten the message or pick a model with a larger window.",
        agent_label(agent)
    )
}

/// Why a handoff never reached its agent.
pub enum Unsent<'a> {
    /// The person stopped the turn first.
    Stopped,
    /// The agent's CLI could not start, and the error its open gave.
    NoStart(&'a str),
    /// It never reached its open, for a reason already worded for the person (the agent is not installed, cannot
    /// run in a chat, or a workspace policy bars it).
    Refused(&'a str),
    /// Failover started the turn on, or moved it to, this agent before the handed prompt went out.
    Moved(&'a str),
    /// Rebuilt once the session was open, it no longer fit.
    TooSmall,
}

/// How much of what an agent printed as it failed to start a handoff's record keeps: its stderr can run to kilobytes.
const REASON_TAIL: usize = 280;

/// `why` as a handoff's record keeps it: any secret redacted, on one line, its first line (the plain sentence) whole
/// and of the rest the last [`REASON_TAIL`] characters, where the agent says why it stopped.
fn kept(why: &str) -> String {
    let why = sequence_core::proof::redact_secrets(why);
    let flat = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let (first, rest) = why.split_once('\n').unwrap_or((why.as_str(), ""));
    let rest = flat(rest);
    let rest = match rest.char_indices().rev().nth(REASON_TAIL - 1) {
        Some((at, _)) if at > 0 => format!("\u{2026}{}", rest[at..].trim_start()),
        _ => rest,
    };
    [flat(first), rest]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Settle the handoff of run `run` as failed when it is still pending: its turn ended before `agent` got it.
pub fn unsent(store: &Mutex<Store>, thread_id: i64, run: &str, agent: &str, why: Unsent) {
    let why = match why {
        Unsent::Stopped => format!(
            "The turn was stopped before it reached {}.",
            agent_label(agent)
        ),
        Unsent::NoStart(error) => kept(&crate::turn::start_failure(agent, error)),
        Unsent::Refused(line) => kept(line),
        Unsent::Moved(to) => format!(
            "The turn moved to {} before it reached {}.",
            agent_label(to),
            agent_label(agent)
        ),
        Unsent::TooSmall => too_small(agent),
    };
    let s = store.lock().unwrap();
    let pending = s
        .context_handoffs(thread_id)
        .ok()
        .and_then(|all| all.into_iter().rfind(|r| r.run == run))
        .is_some_and(|r| r.state == State::Pending);
    if pending {
        let _ = s.settle_context_handoff(thread_id, run, &Settled::Failed(why));
    }
}

/// A handed turn's session: its first prompt carries the handoff; when the agent takes it, the seat holds the thread up
/// to the person's message `mark` and the record of run `run` says delivered, else failed. Every later call passes
/// straight through.
pub struct Handing {
    pub inner: Box<dyn Session>,
    pub store: Arc<Mutex<Store>>,
    pub thread_id: i64,
    pub run: String,
    pub seat: Seat,
    pub side: Side,
    pub mark: i64,
    pub built: Option<Built>,
}

#[async_trait]
impl Session for Handing {
    fn id(&self) -> Option<String> {
        self.inner.id()
    }

    fn events(&mut self) -> &mut mpsc::Receiver<AgentEvent> {
        self.inner.events()
    }

    async fn prompt(&mut self, text: &str) -> Result<()> {
        let sent = self.inner.prompt(text).await;
        if let Some(built) = self.built.take() {
            let s = self.store.lock().unwrap();
            let how = match &sent {
                Ok(()) => {
                    let _ = s.handoff_begin(self.thread_id, &self.seat, &self.side, self.mark);
                    Settled::Delivered(built)
                }
                Err(_) => Settled::Failed(format!(
                    "The message did not reach {}.",
                    agent_label(&self.side.agent)
                )),
            };
            let _ = s.settle_context_handoff(self.thread_id, &self.run, &how);
        }
        sent
    }

    // A command hands nothing: what was planned stays planned for the next ordinary prompt.
    async fn prompt_as_written(&mut self, text: &str) -> Result<()> {
        self.inner.prompt_as_written(text).await
    }

    async fn steer(&mut self, text: &str) -> Result<()> {
        self.inner.steer(text).await
    }

    async fn interrupt(&mut self) -> Result<()> {
        self.inner.interrupt().await
    }

    async fn respond(&mut self, approval_id: &str, decision: Decision) -> Result<()> {
        self.inner.respond(approval_id, decision).await
    }

    async fn respond_with(
        &mut self,
        approval_id: &str,
        decision: Decision,
        message: Option<&str>,
    ) -> Result<()> {
        self.inner
            .respond_with(approval_id, decision, message)
            .await
    }

    async fn fork(&mut self) -> Result<String> {
        self.inner.fork().await
    }

    async fn close(&mut self) {
        self.inner.close().await
    }
}

#[cfg(test)]
mod tests {
    use super::Preview;

    /// The reason a pending handoff's record keeps once `why` settles it.
    fn settled_reason(agent: &str, why: super::Unsent) -> String {
        use sequence_core::context_handoff::{Plan, Side, State};
        let store = sequence_core::sync::Mutex::new(sequence_core::Store::memory_db().unwrap());
        let t = store
            .lock()
            .unwrap()
            .create_thread("t", "claude", None)
            .unwrap();
        let plan = Plan {
            from: vec![],
            to: Side::default(),
            since: 0,
        };
        store
            .lock()
            .unwrap()
            .record_context_handoff(t, &plan, "r1", None)
            .unwrap();
        super::unsent(&store, t, "r1", agent, why);
        let r = store.lock().unwrap().context_handoffs(t).unwrap();
        let r = r.into_iter().rfind(|r| r.run == "r1").unwrap();
        assert_eq!(r.state, State::Failed);
        r.reason.unwrap()
    }

    /// "Handoff to Grok default medium failed: Grok Build could not start." said nothing of why: the open's own error
    /// (what the agent printed as it exited) never reached the handoff's record. It does now, on one line.
    #[test]
    fn a_handoff_that_could_not_start_says_why() {
        let error =
            "protocol: the agent (grok) exited before it started: error: unknown model 'default'";
        let reason = settled_reason("grok", super::Unsent::NoStart(error));
        assert!(reason.starts_with("Grok Build "), "{reason}");
        assert!(
            reason.ends_with("error: unknown model 'default'"),
            "{reason}"
        );
        assert!(!reason.contains('\n'), "{reason}");
    }

    /// The agent's stderr can run to kilobytes and can hold a secret. The record keeps the plain sentence and the end
    /// of what the agent printed, where it says why it stopped, with any secret in it redacted.
    #[test]
    fn a_long_start_error_keeps_its_end_and_no_secret() {
        let error = format!(
            "protocol: the agent (grok) exited before it started: {}API_KEY=plantedvalue123\nerror: unexpected argument '-m' found",
            "loading the workspace settings\n".repeat(200)
        );
        let reason = settled_reason("grok", super::Unsent::NoStart(&error));
        assert!(
            reason.starts_with("Grok Build stopped before it could answer. \u{2026}"),
            "{reason}"
        );
        assert!(
            reason.ends_with("error: unexpected argument '-m' found"),
            "{reason}"
        );
        assert!(!reason.contains("plantedvalue123"), "{reason}");
        assert!(reason.chars().count() <= 400, "{reason}");
    }

    /// A handoff that never reached its open (the agent is not installed, or a policy bars it) keeps the line it was
    /// refused with: worded again as a start failure, "Install it or sign in" read as a lost sign-in.
    #[test]
    fn a_refusal_before_the_open_keeps_its_own_words() {
        let line = "grok is not installed or not signed in on this computer. Install it or sign in, then send again.";
        assert_eq!(settled_reason("grok", super::Unsent::Refused(line)), line);
    }

    /// The previews docs/CORE-API.md "Context handoff" shows parse as [`Preview`] and write back the same bytes.
    #[test]
    fn the_contracts_previews_are_the_previews_read() {
        let doc = include_str!("../../../docs/CORE-API.md").replace('\r', "");
        let section = doc
            .split("## Context handoff (`sequence_core::context_handoff`)")
            .nth(1)
            .and_then(|s| s.split("\n## ").next())
            .expect("the section");
        let lines: Vec<&str> = section
            .lines()
            .filter(|l| l.starts_with("{\"next\":"))
            .collect();
        assert_eq!(lines.len(), 3, "{lines:?}");
        for line in lines {
            let p: Preview = serde_json::from_str(line).unwrap_or_else(|e| panic!("{line}: {e}"));
            assert_eq!(serde_json::to_string(&p).unwrap(), line);
        }
    }
}
