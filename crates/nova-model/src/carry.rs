//! What one computer of a person has that another one of theirs can bring over: plugins, services, skills, extensions and
//! settings. First only what the person has to know before they say yes, and after that the files of what they ticked.
//!
//! Nothing that signs in to something is in here, only the names of keys. Each side looks for that by itself.

use crate::{Ms, changes::Line, servers::Reach};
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
    /// What is here under that name, when it is another one and either of the two can take the place of the other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub here: Option<Carried>,
    /// The person decided about these very two before.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub decided: bool,
}

/// Which one of two stays, as the computer says it on which the person decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stays {
    Here,
    There,
    /// Each computer keeps its own.
    Both,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Over {
    /// The stamp of the one that stood here.
    pub here: Uuid,
    pub stays: Stays,
}

/// What the person ticked, as they saw it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ticked {
    pub kind: Carries,
    pub key: String,
    pub stamp: Uuid,
    /// Both computers have it, and not the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over: Option<Over>,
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
    /// By this the one that it took the place of comes back, on the computer where that was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swap: Option<Uuid>,
}

/// One thing took the place of another of its name on this computer, and that one is kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Swapped {
    pub id: Uuid,
    pub kind: Carries,
    pub key: String,
    pub name: String,
    pub at: Ms,
    /// The computer on which the person said so. None: this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// Of a setting: a window of this computer still has to set it to this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sets: Option<String>,
}

/// A file of two skills, and the lines that are not the same in them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Words {
    pub path: String,
    /// None, and nothing below says why: there is nothing in it that one can read.
    pub lines: Vec<Line>,
    /// More of it is not the same than what is in here.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
    /// Each of its lines is the same, and only how they end is not, or whether the last one does.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ends: bool,
    /// Only one of the two has it, and there is nothing in it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub empty: bool,
}

/// What came of taking one back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Undone {
    pub id: Uuid,
    /// Why it stays as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// That computer is away.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub waits: bool,
    /// Nothing of it is kept any more. Else one can try again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
}

/// A window of this computer to its own engine, and nobody else.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskCarry {
    /// The extensions and the settings that the person has here. The engine tells them to their other computers.
    Has(Vec<Carried>),
    /// What there is on this computer, which is paired with this one. Nothing comes with that.
    From { road: String },
    /// The person said yes to these. One that is here already only with what they saw here, and which one stays.
    Bring { road: String, all: Vec<Ticked> },
    /// What took the place of something on this computer and can still go again, and what a window has to set.
    Swaps,
    /// A window of this computer has set these, or cannot.
    Set(Vec<Uuid>),
    /// What these took the place of comes back: `here`, and `there` on the computer behind that road.
    Undo { road: String, here: Vec<Uuid>, there: Vec<Uuid> },
    /// What is not the same in the words of two skills. What goes is removed in it, and what stays is added.
    Words { road: String, one: Ticked },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GotCarry {
    Has,
    There(Vec<Coming>),
    Came(Vec<Arrived>),
    Swaps(Vec<Swapped>),
    Undone(Vec<Undone>),
    Words(Vec<Words>),
}

/// Between the engines of two computers of the same person. An older Nova does not know it and hangs up.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Carry {
    CarryList,
    /// The files of a plugin or a skill, as long as they are what the person saw.
    CarryFiles(Ticked),
    /// This one is to take the place of the one with the stamp `over`, which the person saw. Only of something that is there.
    CarryPut {
        computer: String,
        it: Box<Carried>,
        over: Uuid,
        files: Vec<CarriedFile>,
    },
    CarryUndo(Vec<Uuid>),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FromCarry {
    List {
        computer: String,
        all: Vec<Carried>,
        /// It knows `CarryPut`. An older Nova does not say it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        puts: bool,
        /// About these two the person decided there, see `pair`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        decided: Vec<Uuid>,
    },
    Files(Vec<CarriedFile>),
    /// By this the one before it comes back. None: it stood there already, and nothing made room for it.
    Put(Option<Uuid>),
    Undone(Vec<Undone>),
}

/// Two things of one name that are not the same. Both computers call them by the same id, whichever of them asks.
pub fn pair(one: Uuid, other: Uuid) -> Uuid {
    let (a, b) = (one.min(other), one.max(other));
    Uuid::new_v5(&a, b.as_bytes())
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CarriedFile {
    /// With `/`, inside of the folder that comes.
    pub path: String,
    /// Base64.
    pub body: String,
    /// One can start it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub runs: bool,
}
