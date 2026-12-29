//! A shared goal. The parent has no agent. Each member is a normal thread with its own copy.
use crate::{Ms, Pick, ThingId, WorkspaceId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SwarmGoal {
    /// The check was approved in this project. Older windows only sent the session ID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<WorkspaceId>,
    pub words: String,
    pub picks: Vec<Pick>,
    pub command: String,
    pub files: Vec<String>,
    pub lower: bool,
    pub attempts: u32,
    /// Absolute fallback for hosts that predate duration_ms.
    pub until: Ms,
    /// A remote window and the measuring host can have different clocks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<Ms>,
    /// A smaller share requires a starting usage report. With 100, time and attempts still apply without reports.
    pub share: u32,
    /// A second measure of the winner. Neither command is sent to the agents.
    pub final_command: Option<String>,
    /// An inclusive bound in the chosen direction. Without it, keep improving until a limit.
    pub target: Option<f64>,
    /// Consecutive scored attempts with no improvement. A failed check still spends an attempt.
    #[serde(default = "patience")]
    pub patience: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Swarm {
    pub words: String,
    pub target: Option<f64>,
    pub patience: u32,
    pub stale: u32,
    pub reason: Option<Reason>,
    pub members: Vec<ThingId>,
    pub until: Ms,
    pub lower: bool,
    pub attempts: u32,
    pub tried: u32,
    pub pending: Option<Attempt>,
    pub share: u32,
    pub best: Option<Attempt>,
    /// Kept even when the one permitted final check was interrupted.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub final_requested: bool,
    pub final_score: Option<f64>,
    pub state: State,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Starting,
    Working,
    Finishing,
    Stopping,
    Done,
    Stopped,
}

fn patience() -> u32 {
    6
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Target,
    Plateau,
    Attempts,
    Deadline,
    Plan,
    Stopped,
    Finished,
    Failed,
}

impl Swarm {
    pub fn active(&self) -> bool {
        !matches!(self.state, State::Done | State::Stopped)
    }

    /// In a small group the three neighbours are everybody else.
    pub fn neighbours(&self, who: ThingId) -> impl Iterator<Item = ThingId> + '_ {
        let seat = self.members.iter().position(|id| *id == who);
        self.members
            .iter()
            .cycle()
            .skip(seat.unwrap_or_default() + 1)
            .take(if seat.is_some() { self.members.len().saturating_sub(1).min(3) } else { 0 })
            .copied()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Lane {
    pub how: String,
    pub claim: Option<Claim>,
    pub finding: Option<String>,
    /// Last scored attempt this member made or took. Zero is the starting copy.
    pub base: u32,
    pub last: Option<Attempt>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Claim {
    pub idea: String,
    pub until: Ms,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Attempt {
    pub number: u32,
    pub who: ThingId,
    pub base: u32,
    pub tree: String,
    /// Absent when the attempt was void. The call says why.
    pub score: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Entry {
    Part { who: ThingId, part: String, how: String },
    Claim { who: ThingId, claim: Claim },
    Finding { who: ThingId, text: String },
    Attempt(Attempt),
    Took { who: ThingId, number: u32 },
}
