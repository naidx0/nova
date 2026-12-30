//! What Nova is at: things the person asked it for, from beginning to end.

use crate::{ErrandId, Ms, Rev, ThingId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Errand {
    pub id: ErrandId,
    pub rev: Rev,
    /// One sentence.
    pub what: String,
    /// The thread where it is worked on, when that is not the talk with Nova.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thing: Option<ThingId>,
    pub state: Stands,
    pub made: Ms,
    pub touched: Ms,
}

/// How an errand stands. The words are one sentence, too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stands {
    AtIt,
    /// For an answer to this.
    Waits(String),
    Done(String),
    /// And why.
    GaveUp(String),
}

impl Stands {
    pub fn over(&self) -> bool {
        matches!(self, Self::Done(_) | Self::GaveUp(_))
    }
}
