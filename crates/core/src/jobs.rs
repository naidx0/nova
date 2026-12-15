//! A linked computer prepares one isolated checkout. The worker owns every outcome.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub repo: String,
    pub revision: String,
    pub idempotency_key: String,
    pub expires_ms: i64,
}
impl Job {
    pub fn valid(&self) -> bool {
        self.repo.len() == 64
            && matches!(self.revision.len(), 40 | 64)
            && self
                .repo
                .bytes()
                .chain(self.revision.bytes())
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            && (1..=128).contains(&self.idempotency_key.len())
            && self.idempotency_key.bytes().all(|b| b.is_ascii_graphic())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Queued,
    Dispatched,
    Running,
    Verifying,
    Completed,
    Blocked,
    Cancelled,
    Failed,
}
use State::*;
impl State {
    pub fn terminal(self) -> bool {
        matches!(self, Completed | Blocked | Cancelled | Failed)
    }
    fn allows(self, next: Self) -> bool {
        matches!(
            (self, next),
            (Queued, Dispatched)
                | (Dispatched, Running | Blocked | Cancelled)
                | (Running, Verifying | Failed | Blocked)
                | (Verifying, Completed | Failed | Blocked)
        )
    }
}

/// A complete receipt is at most five states. Its length is the next exclusive cursor.
#[derive(Debug, Clone, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct History(Vec<State>);
impl Default for History {
    fn default() -> Self {
        Self(vec![Queued])
    }
}
impl History {
    pub fn state(&self) -> State {
        self.0.last().copied().unwrap_or(Blocked)
    }
    pub fn events(&self) -> &[State] {
        &self.0
    }
    pub fn after(&self, cursor: usize) -> Option<&[State]> {
        self.0.get(cursor..)
    }
    pub fn advance(&mut self, next: State) -> bool {
        if !self.state().allows(next) {
            return false;
        }
        self.0.push(next);
        true
    }
    pub fn recover(&mut self) {
        if matches!(self.state(), Running | Verifying) {
            self.advance(Blocked);
        }
    }
    /// Never take a fork, a gap, or a delayed prefix, even from the right signer.
    pub fn merge(&mut self, other: &Self) -> bool {
        if other.0.len() <= self.0.len()
            || !other.0.starts_with(&self.0)
            || !other.0.windows(2).all(|p| p[0].allows(p[1]))
        {
            return false;
        }
        self.clone_from(other);
        true
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Review {
    pub what_changed: String,
    pub what_passed: String,
    pub needs_decision: bool,
    pub next_action: String,
}
impl Review {
    pub fn of(history: &History, branch: &str, revision: &str) -> Self {
        let state = history.state();
        let done = state == Completed;
        let uncertain = history.events().contains(&Running);
        Self {
            what_changed: if done {
                format!("Prepared {branch} at {revision}")
            } else if uncertain {
                format!("Preparation started for {branch}")
            } else {
                String::new()
            },
            what_passed: if done {
                "Git registration, pinned revision and clean checkout".into()
            } else {
                String::new()
            },
            needs_decision: matches!(state, Blocked | Failed),
            next_action: match state {
                Completed => "Review the checkout",
                Cancelled => "No action needed",
                Blocked | Failed if uncertain => "Inspect the worktree before retrying",
                Blocked | Failed => "Check expiry and the shared work folder",
                _ => "Wait for the worker",
            }
            .into(),
        }
    }
}
