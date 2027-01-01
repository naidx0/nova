//! One window of a person's computer, lent to an agent. As with a page, the window of Nova at which the person sits does
//! the work, and the host passes the calls on. A lend is only as long as that window of Nova, so nothing of it is kept.

use crate::{AskId, LentId, ThingId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A window of another program that a person lends to a thread now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lent {
    pub id: LentId,
    /// Only this thread can use it.
    pub to: ThingId,
    /// As it stands in its bar, and the program it belongs to.
    pub name: String,
    pub program: String,
    /// It is a tab of their browser, and is worked on as a page is.
    #[serde(default)]
    pub tab: bool,
    /// The person lends every window of its program for this session.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub whole: bool,
    /// It waits for the person, who may be somewhere else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<LentNeeds>,
}

/// Each time another id: it becomes the question of the thread, wherever the person looks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LentNeeds {
    pub id: AskId,
    pub what: Needs,
    pub text: String,
    /// In which window, and on which computer.
    pub why: String,
}

/// What a window that is lent needs the person for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Needs {
    /// Their own mouse, for a moment.
    Mouse,
    /// Something in it that only they can do.
    Turn,
}

/// What an agent wants of a lent window. The window of Nova that lends it answers with `Up::Paged` and the same `id`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowAsk {
    pub id: Uuid,
    pub lent: LentId,
    /// In milliseconds. After it there is an answer with what there is.
    pub limit: u32,
    pub want: WindowWant,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowWant {
    /// The window as short text.
    Look,
    Run {
        program: String,
    },
}

/// Another window of a program that is lent whole to this thread. The answer is `Up::Paged` with the same `id`, whose `ok` says
/// whether it is lent now. Nobody is asked for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Another {
    pub id: Uuid,
    pub to: ThingId,
    /// What stands in its bar.
    pub name: String,
}
