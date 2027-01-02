//! A goal that a command decides. The session works on towards it in a copy of its own, turn after turn, until that
//! command ends well.

use crate::{AskId, Ms};
use serde::{Deserialize, Serialize};
use std::fmt;

/// A message that begins so gives one.
pub const GOAL: &str = "/goal";
/// The answer that begins it.
pub const BEGIN: &str = "Start";
/// The same as a Nova before 0.0.15 asks it, and as a question from then still has it.
pub const BEGIN_BEFORE: &str = "Begin";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Goal {
    /// As the person said it.
    pub words: String,
    pub is: Stage,
    /// What decides. Nova runs it in the copy, never the agent.
    pub command: String,
    /// What this hangs on, files and folders, below the folder of the session. A change of them is asked about.
    pub files: Vec<String>,
    /// What the number in its last line has to be. Nothing: that it ends well is enough.
    pub aim: Option<Aim>,
    /// At most so many turns, and so much of the plan, in percent.
    pub turns: u32,
    pub share: u32,
    /// The turn that it is at.
    pub turn: u32,
    /// What was measured, from before any work on, without what went back.
    pub numbers: Vec<f64>,
    /// Since when its command runs now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<Ms>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Its agent looks for the command.
    Wished,
    /// Only the person can go on: to begin, or because of what came between.
    Asks(AskId),
    Works,
    Done,
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Aim {
    AtMost(f64),
    AtLeast(f64),
}

impl Goal {
    pub fn new(words: String) -> Self {
        let (command, files, numbers) = (String::new(), vec![], vec![]);
        Self {
            words,
            is: Stage::Wished,
            command,
            files,
            aim: None,
            turns: 20,
            share: 10,
            turn: 0,
            numbers,
            since: None,
        }
    }

    pub fn progress(&self) -> Option<(f64, f64)> {
        let (first, last) = (*self.numbers.first()?, *self.numbers.last()?);
        (first != last).then_some((first, last))
    }

    pub fn turns_taken(&self) -> String {
        if self.turn == 1 { "1 turn".into() } else { format!("{} turns", self.turn) }
    }

    pub fn over(&self) -> bool {
        matches!(self.is, Stage::Done | Stage::Stopped)
    }
}

impl Aim {
    pub fn met(self, number: f64) -> bool {
        match self {
            Aim::AtMost(most) => number <= most,
            Aim::AtLeast(least) => number >= least,
        }
    }

    /// Whether the first number is farther from it than the second.
    pub fn worse(self, now: f64, before: f64) -> bool {
        if let Aim::AtMost(_) = self { now > before } else { now < before }
    }
}

impl fmt::Display for Aim {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Aim::AtMost(it) => write!(f, "at most {it}"),
            Aim::AtLeast(it) => write!(f, "at least {it}"),
        }
    }
}
