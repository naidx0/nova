//! A linked computer prepares one isolated checkout. The worker owns every outcome.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub repo: String,
    pub revision: String,
    pub idempotency_key: String,
    pub expires_ms: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub check_argv: Vec<String>,
}
impl Job {
    pub fn valid(&self) -> bool {
        // Leave room for JSON escaping and the receipt inside the signed 8 KiB packet.
        self.check_argv.len() <= 16
            && self
                .check_argv
                .iter()
                .all(|a| a.len() <= 256 && !a.chars().any(char::is_control))
            && self.check_argv.iter().map(String::len).sum::<usize>() <= 3072
            && self
                .check_argv
                .first()
                .is_none_or(|name| valid_program(name))
            && self.repo.len() == 64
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

fn valid_program(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
    stem.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b))
        && !stem.ends_with(".cmd")
        && !stem.ends_with(".bat")
        && !stem.ends_with('.')
        && !matches!(
            stem,
            "sh" | "bash" | "dash" | "fish" | "zsh" | "ksh" | "cmd" | "powershell" | "pwsh"
        )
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

/// Only structured outcomes cross the link. Neither pipe nor argument text is a review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Check {
    Exit(i32),
    TimedOut,
    OutputLimit,
    Interrupted,
    StartFailed,
}

impl Check {
    pub fn state(self) -> State {
        if self == Self::Exit(0) {
            Completed
        } else {
            Failed
        }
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
    pub fn of(history: &History, branch: &str, job: &Job, check: Option<Check>) -> Self {
        let state = history.state();
        let prepared = state == Completed || check.is_some();
        let revision = &job.revision;
        let uncertain = history.events().contains(&Running);
        Self {
            what_changed: if prepared {
                format!("Prepared {branch} at {revision}")
            } else if uncertain {
                format!("Preparation started for {branch}")
            } else {
                String::new()
            },
            what_passed: if prepared {
                let git = "Git registration, pinned revision and clean checkout";
                if let (Some(Check::Exit(0)), Some(program)) = (check, job.check_argv.first()) {
                    format!("{git}, {program} (exit 0)")
                } else {
                    git.into()
                }
            } else {
                String::new()
            },
            needs_decision: matches!(state, Blocked | Failed),
            next_action: match check {
                Some(Check::Exit(code)) if code != 0 => {
                    format!("Fix the failing check (exit {code}) and retry with a new key")
                }
                Some(Check::TimedOut) => {
                    "Shorten the timed out check and retry with a new key".into()
                }
                Some(Check::OutputLimit) => "Reduce check output and retry with a new key".into(),
                Some(Check::StartFailed) => {
                    "Check the program on the worker's PATH and retry with a new key".into()
                }
                Some(Check::Interrupted) => {
                    "Inspect the interrupted check and retry with a new key".into()
                }
                _ => match state {
                    Completed => "Review the checkout",
                    Cancelled => "No action needed",
                    Blocked | Failed if uncertain => "Inspect the worktree before retrying",
                    Blocked | Failed => "Check expiry and the shared work folder",
                    _ => "Wait for the worker",
                }
                .into(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connect_check_argv_is_optional_and_bounded() {
        let mut body = serde_json::json!({
            "repo": "a".repeat(64), "revision": "b".repeat(40),
            "idempotency_key": "test", "expires_ms": 1
        });
        let old: Job = serde_json::from_value(body.clone()).unwrap();
        assert_eq!(serde_json::to_value(old).unwrap(), body);
        body["check_argv"] = serde_json::json!(["git", "status"]);
        assert!(serde_json::from_value::<Job>(body.clone()).unwrap().valid());
        for invalid in [
            vec![" "],
            vec!["git", "a\0b"],
            vec!["x"; 17],
            vec![&"a".repeat(257)],
            vec!["cmd.exe", "/c", "echo hi"],
            vec!["/bin/sh", "-c", "echo hi"],
            vec!["tool.cmd"],
            vec!["git status"],
        ] {
            body["check_argv"] = serde_json::json!(invalid);
            assert!(!serde_json::from_value::<Job>(body.clone()).unwrap().valid());
        }
    }
}
