//! The shell's side of a context handoff (`sequence_core::context_handoff`): the session a handed turn prompts, which
//! writes the record's state when the new agent took the message or refused it, and the sentences a handoff that never
//! reached its agent ends with.
use async_trait::async_trait;
use seq_providers::{Decision, Result, Session};
use sequence_core::context_handoff::{Built, Seat, Settled, Side, State};
use sequence_core::event::AgentEvent;
use sequence_core::failover::agent_label;
use sequence_core::Store;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

/// Why a send that needed a handoff failed before anything was sent: the frame and the message do not fit.
pub fn too_small(agent: &str) -> String {
    format!(
        "{}'s window cannot hold this thread's context with your message. Shorten the message or pick a model with a larger window.",
        agent_label(agent)
    )
}

/// Settle the thread's newest handoff as failed when it is still pending: its turn ended before the new agent got it.
pub fn unsent(store: &Mutex<Store>, thread_id: i64, agent: &str, stopped: bool) {
    let why = if stopped {
        format!(
            "The turn was stopped before it reached {}.",
            agent_label(agent)
        )
    } else {
        format!("{} could not start.", agent_label(agent))
    };
    let s = store.lock().unwrap();
    if s.context_handoffs(thread_id)
        .ok()
        .and_then(|all| all.last().map(|r| r.state == State::Pending))
        .unwrap_or(false)
    {
        let _ = s.settle_context_handoff(thread_id, &Settled::Failed(why));
    }
}

/// A handed turn's session: its first prompt carries the handoff; when the agent takes it, the seat holds the thread up
/// to the person's message `mark` and the record says delivered, else failed. Every later call passes straight through.
pub struct Handing {
    pub inner: Box<dyn Session>,
    pub store: Arc<Mutex<Store>>,
    pub thread_id: i64,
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
            let _ = s.settle_context_handoff(self.thread_id, &how);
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
