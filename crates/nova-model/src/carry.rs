//! What one computer of a person has that another one of theirs can bring over: plugins, services, skills, extensions and
//! settings. First only what the person has to know before they say yes, and after that the files of what they ticked.
//!
//! Nothing that signs in to something is in here, only the names of keys. Each side looks for that by itself.

use crate::{Ms, servers::Reach};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Carries {
    Plugin,
    /// A server that the person added by itself. For them it is a plugin like the others.
    Service,
    Skill,
    Extension,
    Setting,
}

/// One thing as the computer says that has it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Carried {
    pub kind: Carries,
    /// By this both computers know that it is the same one: its name, or the folder of a skill.
    pub key: String,
    pub name: String,
    /// What it is, in one line. May be empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
    /// Where it came from there. Empty when nobody knows.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub from: String,
    /// What it starts, calls or reads.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub does: Vec<String>,
    /// The names of the keys that it needs. Their values stay.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wants: Vec<String>,
    /// One signs in to it in the browser.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub signs_in: bool,
    /// How its servers are reached: of a service the one. `${NAME}` stands for a key.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub starts: Vec<Reach>,
    /// So many files would come.
    #[serde(default, skip_serializing_if = "none")]
    pub files: u32,
    /// The person has it switched off there, and it comes like that.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
    /// Of a setting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// When it was added or changed last. None: that is not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Ms>,
    /// Of all that would come. The same on two computers when it is the same.
    pub stamp: Uuid,
    /// Why it stays there, in one short line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stays: Option<String>,
}

fn none(n: &u32) -> bool {
    *n == 0
}

/// How one of the other computer stands to what is here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Beside {
    Missing,
    Same,
    /// Another one is here under that name, since then.
    Other(Option<Ms>),
    /// It cannot come, and why.
    Stays(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Coming {
    pub it: Carried,
    pub beside: Beside,
}

/// What the person ticked, as they saw it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ticked {
    pub kind: Carries,
    pub key: String,
    pub stamp: Uuid,
}

/// What came of one of them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Arrived {
    pub kind: Carries,
    pub key: String,
    /// Of a plugin or a service: how this computer calls it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Uuid>,
    /// Why it is not here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// The other computer went away before it came. Nothing else is wrong with it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub waits: bool,
}

/// A window of this computer to its own engine, and nobody else.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskCarry {
    /// The extensions and the settings that the person has here. The engine tells them to their other computers.
    Has(Vec<Carried>),
    /// What there is on this computer, which is paired with this one. Nothing comes with that.
    From { road: String },
    /// The person said yes to these. Never one that is here already.
    Bring { road: String, all: Vec<Ticked> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GotCarry {
    Has,
    There(Vec<Coming>),
    Came(Vec<Arrived>),
}

/// Between the engines of two computers of the same person. An older Nova does not know it and hangs up.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Carry {
    CarryList,
    /// The files of a plugin or a skill, as long as they are what the person saw.
    CarryFiles(Ticked),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FromCarry {
    List { computer: String, all: Vec<Carried> },
    Files(Vec<CarriedFile>),
}

#[derive(Serialize, Deserialize)]
pub struct CarriedFile {
    /// With `/`, inside of the folder that comes.
    pub path: String,
    /// Base64.
    pub body: String,
    /// One can start it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub runs: bool,
}
