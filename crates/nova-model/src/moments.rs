//! When something came into what is remembered, or changed there. It is asked for and no row, so no window loads it at its
//! start.

use crate::{MemoryId, MomentId, Ms, ThingId};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What one session, the person or one night did there in one go.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moment {
    pub id: MomentId,
    /// When it began.
    pub at: Ms,
    pub by: MomentBy,
    /// As in `Memory`. Nothing: about everything.
    pub folder: Option<String>,
    pub did: Vec<MomentLine>,
    /// Until then all of it can be taken back. Nothing: only what was added there can still be removed.
    pub until: Option<Ms>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MomentBy {
    Session(ThingId),
    Person,
    /// It put itself in order.
    Night,
    /// The person kept it from this talk of the Inbox.
    Inbox(i64),
    /// Of a later version.
    #[serde(untagged)]
    Unknown(Value),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MomentLine {
    /// Its number in this moment. It keeps it, also when another line goes.
    pub n: i64,
    pub change: MomentChange,
    /// It was taken back. The words of what was added go for good an hour later, and the line with them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub back: bool,
}

/// With its words as they were then, so that an old one still reads right.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MomentChange {
    Added {
        id: MemoryId,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        until: Option<Ms>,
    },
    /// Other words, or it took the place of another one.
    Changed {
        id: MemoryId,
        was: String,
        text: String,
    },
    /// It has another last day, or none any more.
    Lasts {
        id: MemoryId,
        text: String,
        until: Option<Ms>,
    },
    Gone {
        id: MemoryId,
        text: String,
    },
    /// These said the same, and one is left of them.
    Merged {
        id: MemoryId,
        was: Vec<String>,
        text: String,
    },
    /// No agent is told it any more. A search finds it.
    Slept {
        id: MemoryId,
        text: String,
    },
    Woke {
        id: MemoryId,
        text: String,
    },
    /// Of a later version.
    #[serde(untagged)]
    Unknown(Value),
}

impl MomentChange {
    /// The sentence that it is about, and what that says since then.
    pub fn about(&self) -> Option<(MemoryId, &str)> {
        match self {
            Self::Added { id, text, .. }
            | Self::Changed { id, text, .. }
            | Self::Lasts { id, text, .. }
            | Self::Gone { id, text }
            | Self::Merged { id, text, .. }
            | Self::Slept { id, text }
            | Self::Woke { id, text } => Some((*id, text)),
            Self::Unknown(_) => None,
        }
    }
}

/// The newest first, at most `count` of those before `before`: the last one that came.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskMoments {
    pub folder: Option<String>,
    pub before: Option<(Ms, MomentId)>,
    pub count: u32,
}

/// The step of a talk that tells of this line. From the line alone, so that whoever takes it back finds it.
pub fn step_of_line(moment: MomentId, n: i64) -> crate::ItemId {
    crate::ItemId(uuid::Uuid::new_v5(&moment.0, &n.to_le_bytes()))
}
