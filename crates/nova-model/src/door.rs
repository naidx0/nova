//! What another program on this computer and the engine say to each other, over a door of its own. It is much less than a
//! window can say: a program starts sessions, follows them, says more and stops them, and sees only its own.

use crate::{CallerId, ItemId, Ms, No, Rights, Since, ThingId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Where in the folder of the engine it is. A window's own door lies beside it.
pub const PLACE: &str = "door";
/// Raised when an older program or engine would get something wrong with the new words.
pub const VERSION: u32 = 1;
/// So many programs may ask at the same time.
pub const ASKING: usize = 5;
/// So many sessions of one program work at the same time.
pub const AT_WORK: usize = 5;
/// So many it begins within a minute.
pub const A_MINUTE: usize = 20;

/// Another program that the person let start sessions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Caller {
    pub id: CallerId,
    /// As it named itself when it asked, made so that no other has the same.
    pub name: String,
}

/// The door as the person sees it in the settings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Door {
    pub open: bool,
    /// The person opened it, and it is not. Why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub broken: Option<String>,
    /// Those that may, the oldest first.
    pub programs: Vec<Program>,
    /// Those that ask now.
    pub asks: Vec<Asking>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Program {
    pub id: CallerId,
    pub name: String,
    /// What its sessions may do at most.
    pub may: Rights,
    pub since: Ms,
    /// What it did last, and when. Nothing: it has done nothing yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<(Ms, String)>,
    /// It is on the line now.
    pub here: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asking {
    pub id: CallerId,
    pub name: String,
    /// The program shows the same digits, so that nobody says yes to another one of that name.
    pub code: String,
    pub at: Ms,
}

/// What the person does about it. All but `End`, `No` and closing only at this computer itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoDoor {
    Open(bool),
    /// Yes to one that asks.
    Let {
        id: CallerId,
        may: Rights,
    },
    No {
        id: CallerId,
    },
    May {
        id: CallerId,
        may: Rights,
    },
    /// Takes the yes back. What it has at work stops, and its sessions stay.
    End {
        id: CallerId,
    },
}

/// What a program says. One at a time, each with an answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Call {
    /// The first word of one that has no key: it asks the person for one.
    Knock {
        version: u32,
        name: String,
    },
    /// The first word of one that has.
    Enter {
        version: u32,
        key: String,
    },
    /// The program makes both ids, so that it can send this again after a break and it is done once.
    Start(Start),
    Say {
        thing: ThingId,
        item: ItemId,
        text: String,
        #[serde(default)]
        files: Vec<String>,
        /// Into the turn that runs, when the agent can take it there.
        #[serde(default)]
        now: bool,
    },
    Stop {
        thing: ThingId,
    },
    List,
    /// How it goes until the session rests: what stands behind place `after`. After a break only what came since then.
    Follow {
        thing: ThingId,
        after: u64,
        #[serde(default)]
        since: Option<Since>,
    },
    /// A file from outside the project, in pieces. The program read it with its own rights.
    Bring {
        id: Uuid,
        name: String,
        at: u64,
        /// In base64.
        piece: String,
        last: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Start {
    pub thing: ThingId,
    pub item: ItemId,
    /// In a project that Nova has.
    pub folder: String,
    pub agent: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub effort: Option<String>,
    /// Nothing: it is called after its first words.
    #[serde(default)]
    pub name: Option<String>,
    pub text: String,
    /// Paths in the project, and what `Bring` gave.
    #[serde(default)]
    pub files: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    /// It stands in the settings now, with these digits, until the person says something.
    Asks {
        name: String,
        code: String,
    },
    /// The person said yes. This is the only time that the key is said.
    Key {
        name: String,
        key: String,
    },
    In {
        name: String,
    },
    /// The message stands at this place, so whoever follows from before it hears all of it.
    Said {
        thing: ThingId,
        n: u64,
    },
    Stops,
    Sessions(Vec<Session>),
    /// The path of a file whose last piece came.
    Brought(Option<String>),
    /// Something of a session that is followed.
    Told(Told),
    /// All up to here was told. Whoever loses the line goes on from it.
    UpTo(Since),
    /// The session rests.
    Over(Session),
    No(No),
    /// The engine ends the line, and why.
    Bye(No),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub id: ThingId,
    pub name: String,
    pub project: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    pub state: State,
    /// What happens, or what came of it, in a few words.
    pub line: String,
    pub made: Ms,
    pub touched: Ms,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Works,
    /// Only the person can go on, in Nova.
    Asks,
    Done,
    Failed,
    /// Somebody stopped it, or it was cut off.
    Stopped,
    #[serde(other)]
    Unknown,
}

/// One thing in a session. What changes comes again with the same id.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Told {
    Said {
        id: ItemId,
        /// The name of the program, `person`, `guest` or `agent`.
        by: String,
        text: String,
        /// `waiting`, `read`, `not_sent` or `taken_back`.
        state: String,
    },
    /// What the agent says, once it has said all of it.
    Words {
        id: ItemId,
        text: String,
    },
    Step {
        id: ItemId,
        /// `run`, `read`, `write`, or the name of a tool.
        tool: String,
        target: String,
        /// `running`, `done`, `failed`, `cut_off` or `refused`.
        state: String,
        /// When the clock of its program ended it: whose, and after how long.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by_the_clock: Option<String>,
    },
    /// Only the person answers it, in Nova.
    Asks {
        id: ItemId,
        text: String,
        open: bool,
    },
    Note {
        id: ItemId,
        text: String,
    },
    /// One turn is over.
    Ended {
        id: ItemId,
        /// `done`, `stopped`, `cut_off`, `failed` or `limit`.
        why: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        words: Option<String>,
        took: Ms,
    },
}
