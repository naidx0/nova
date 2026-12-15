#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThreadStatus {
    Idle,
    Queued,
    Running,
    Waiting,
    Done,
    Failed,
    /// The person (or its lead) stopped the run before it finished: neither done nor failed.
    Stopped,
}

impl ThreadStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Waiting => "waiting",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Stopped => "stopped",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "idle" => Some(Self::Idle),
            "queued" => Some(Self::Queued),
            "running" => Some(Self::Running),
            "waiting" => Some(Self::Waiting),
            "done" => Some(Self::Done),
            "failed" => Some(Self::Failed),
            "stopped" => Some(Self::Stopped),
            _ => None,
        }
    }

    pub fn is_working(self) -> bool {
        matches!(self, Self::Queued | Self::Running | Self::Waiting)
    }

    /// A run that ended this way is not tried again by a retry policy: it finished, or someone stopped it.
    pub fn ends_retries(self) -> bool {
        matches!(self, Self::Done | Self::Stopped)
    }

    /// `s` holds this status's stored text: `ThreadStatus::Done.is(&t.status)` is `t.status == "done"`.
    pub fn is(self, s: &str) -> bool {
        Self::parse(s) == Some(self)
    }
}

pub fn status_move(from: ThreadStatus, to: ThreadStatus) -> bool {
    use ThreadStatus::*;
    from != to
        && matches!(
            (from, to),
            (Idle | Done | Failed | Waiting | Running, Queued)
                | (Idle | Queued | Done | Failed | Waiting, Running)
                | (Idle | Queued | Running, Waiting)
                | (Idle | Queued | Running | Waiting | Done | Failed, Done)
                | (Idle | Queued | Running | Waiting | Done, Failed)
                | (Stopped, Queued | Running | Done | Failed)
                | (Idle | Queued | Running | Waiting | Done, Stopped)
        )
}

/// `Running -> Queued` is a chat turn parked behind the machine-wide agent cap after its receipt already marked it
/// running; the slot wait restores `Running` when it acquires or is cancelled.
///
/// What a lead's thread shows of a side thread while it works (`thread://child`): its state and its last step, so the
/// person sees "Editing index.html" or "Waiting for you" under the sub-agent without opening it. One per running side
/// thread; [`ChildPulse::after`] answers the payload only when the state or the step changed, so a burst of events is a
/// few lines. The end of the thread is `thread://report`, not a pulse.
#[derive(Debug, Default)]
pub struct ChildPulse {
    last: Option<(&'static str, Option<serde_json::Value>)>,
}

impl ChildPulse {
    /// The `thread://child` payload `{parent, thread_id, state, step}` after `ev` of side thread `thread` of `parent`:
    /// `state` is `running` or `waiting` (for the person's answer), `step` the last `{kind, label, target}` or `null`
    /// before the first one. `None` when `ev` changes neither.
    pub fn after(
        &mut self,
        parent: i64,
        thread: i64,
        ev: &crate::event::AgentEvent,
    ) -> Option<serde_json::Value> {
        use crate::event::AgentEvent::*;
        let (state, step) = match ev {
            Step {
                kind,
                label,
                target,
                ..
            } => (
                "running",
                Some(serde_json::json!({"kind": kind, "label": label, "target": target})),
            ),
            Approval { label, tool, .. } => (
                "waiting",
                Some(serde_json::json!({"kind": "approval", "label": label, "target": tool})),
            ),
            // Back to work after a question: only a thread that was shown waiting has anything to change.
            ApprovalResolved { .. } => match &self.last {
                Some(("waiting", step)) => ("running", step.clone()),
                _ => return None,
            },
            _ => return None,
        };
        let now = (state, step);
        if self.last.as_ref() == Some(&now) {
            return None;
        }
        let payload = serde_json::json!({"parent": parent, "thread_id": thread, "state": now.0, "step": now.1});
        self.last = Some(now);
        Some(payload)
    }
}
