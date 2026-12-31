//! The helpers that one session started for one message.

use crate::{BatchId, ItemId, Ms, Rev, ThingId, plans::Plan};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Goes over the line once, and not with each of its helpers: those say only its id (`Thing::batch`). How many there are, how
/// they stand and when the last one ended follows from their rows, and is not said a second time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Batch {
    pub id: BatchId,
    pub rev: Rev,
    /// The session that started them. A helper of one of them belongs here too, by whoever started that one.
    pub of: ThingId,
    /// Nothing: nobody wrote it down.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<StartedBy>,
    /// When the first of them was started.
    pub made: Ms,
    /// Those that the person put away with one press, also within an agent's program, whose rows are settled anyway. One of
    /// them that works again is not away. That a helper is settled says nothing of it: Nova settles by itself, too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub away: Vec<ThingId>,
    /// Those of them that were settled already. They stay so when the batch comes back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settled: Vec<ThingId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartedBy {
    /// A message of a person: where it stands in the talk, and its first line.
    Said { item: ItemId, n: u64, line: String },
    /// No message, but this routine, plan, program or session.
    Named(String),
}

impl BatchId {
    /// The same start told twice is the same batch.
    pub fn of(session: ThingId, what: Uuid) -> Self {
        Self(Uuid::new_v5(&session.0, what.as_bytes()))
    }

    /// Each time that a plan is started is one.
    pub fn of_plan(plan: &Plan) -> Self {
        Self::of(plan.thing, plan.round())
    }
}

/// What one press does with a whole batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoBatch {
    Stop,
    PutAway,
    /// Those of `things` that were put away with such a press, and not one that was away before. No `things`: all of them.
    BringBack,
}
