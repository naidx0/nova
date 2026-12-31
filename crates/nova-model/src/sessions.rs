//! Sessions that other programs on this computer began, for the person to choose from.

use crate::{Ms, ThingId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sessions {
    /// The last one first.
    pub rows: Vec<SessionRow>,
    /// What could not be looked at, in words for the person.
    pub issues: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionRow {
    /// What it is called here once it came over.
    pub id: ThingId,
    /// It is here already.
    pub here: bool,
    pub agent: String,
    /// How its own program finds it.
    pub session: String,
    pub name: String,
    pub folder: String,
    /// Of its log, in bytes.
    pub size: u64,
    pub start: Ms,
    pub end: Ms,
    pub model: String,
    /// It stands in the list of T3 Code.
    pub t3: bool,
    /// Why it can only be read here. Nothing: its agent goes on with it.
    pub reason: Option<String>,
}
