//! What a person said and nobody has read: in which order it goes, and which of it is being changed.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{ItemId, Ms, Pick};

/// In the row of a session, so every window of the person has it at once.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waiting {
    /// As the person put them. What is not named here goes behind these, the oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub order: Vec<ItemId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<Box<Held>>,
}

impl Waiting {
    pub fn is_empty(&self) -> bool {
        self.order.is_empty() && self.held.is_none()
    }

    /// Where this one stands, for a sort that leaves alone what nobody moved.
    pub fn place(&self, item: ItemId) -> usize {
        self.order.iter().position(|it| *it == item).unwrap_or(self.order.len())
    }

    /// Which one is meant by who has not heard yet that its words are in another one now.
    pub fn now(&self, item: ItemId) -> ItemId {
        self.held.as_ref().filter(|it| it.was == Some(item)).map_or(item, |it| it.item)
    }

    pub fn holds(&self, item: ItemId) -> bool {
        self.held.as_ref().is_some_and(|it| it.item == item)
    }
}

/// Somebody changes this message. It and all behind it wait until they say that they are done, however long that takes: words
/// that somebody was changing are never sent without their word.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Held {
    pub item: ItemId,
    /// The window that does. Only that one ends it, until it has been silent for `SILENT`.
    pub by: Uuid,
    /// When it last said that it still does.
    pub at: Ms,
    /// As far as it is typed.
    pub draft: Words,
    /// It is to go with this draft, once its agent has said that it did not read the old words.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub done: bool,
    /// Its agent has read the old words. Whatever is not in them is in no message, until somebody sends it or takes it away.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub read: bool,
    /// The message that its agent was told to leave out, whose words `item` has now. Who holds it may still say that one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<ItemId>,
}

/// A window that changes a message says so at least three times in this time. After it any other may go on with the draft.
pub const SILENT: Ms = 60_000;

/// All of a message that a person can change.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Words {
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pick: Option<Pick>,
}

/// What a person does with messages that wait. `by`: the window it is done in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoWaiting {
    /// Begins to change it, or goes on: with what is typed so far.
    Hold { item: ItemId, by: Uuid, draft: Words },
    /// Done: it goes with these words, where it stands.
    Keep { item: ItemId, by: Uuid, words: Words },
    /// Done, and it stays as it was.
    LetGo { item: ItemId, by: Uuid },
    /// It was read before its new words could go: these go as a message of their own, or away.
    TooLate { item: ItemId, goes: bool },
    /// They go in this order. One that is not named keeps its place behind them.
    Order { items: Vec<ItemId> },
    /// The words and the files of `item` go behind those of `with`, which wait too, and it is gone.
    Join { item: ItemId, with: ItemId },
    /// What was taken back waits again, where it stood.
    Back { item: ItemId },
}
