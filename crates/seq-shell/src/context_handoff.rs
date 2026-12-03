//! The shell's side of a context handoff (`sequence_core::context_handoff`): the seat a chat turn takes, what the next
//! send would do (said before it), the session a handed turn prompts, which writes the record's state when the new
//! agent took the message or refused it, and the sentences a handoff that never reached its agent ends with.
use async_trait::async_trait;
use seq_providers::{Decision, Result, Session};
use sequence_core::context_handoff::{Built, Next, Seat, Settled, Side, State};
use sequence_core::event::AgentEvent;
use sequence_core::failover::agent_label;
use sequence_core::Store;
use std::sync::{Arc, Mutex};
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
            .filter(|_| seq_providers::chat_runnable(agent))
        else {
            return Ok(Preview::Same);
        };
        let seat = seat_of(lv, &self.store, thread_id, agent);
        let side = Side {
            agent: agent.to_string(),
            model: model.unwrap_or_default().to_string(),
            effort: effort.map(str::to_string),
        };
        let s = self.store.lock().unwrap();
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
    /// The agent's CLI could not start.
    NoStart,
    /// Failover started the turn on, or moved it to, this agent before the handed prompt went out.
    Moved(&'a str),
    /// Rebuilt once the session was open, it no longer fit.
    TooSmall,
}

/// Settle the handoff of run `run` as failed when it is still pending: its turn ended before `agent` got it.
pub fn unsent(store: &Mutex<Store>, thread_id: i64, run: &str, agent: &str, why: Unsent) {
    let why = match why {
        Unsent::Stopped => format!(
            "The turn was stopped before it reached {}.",
            agent_label(agent)
        ),
        Unsent::NoStart => format!("{} could not start.", agent_label(agent)),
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
