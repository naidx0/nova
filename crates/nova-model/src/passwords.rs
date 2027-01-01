//! Saved passwords that go from one computer of a person to another one of theirs, after a yes at both. The window that
//! wants them makes a key for this one request, and the window that has them seals them with it. What lies between the two,
//! both engines and the line, carries one sealed piece, and no site and no name is said to anybody: before that the one has only
//! the marks of what the other has.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// All of them in one piece, in base64. Only the window that asked for it can open it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Sealed(pub String);

impl std::fmt::Debug for Sealed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("(sealed)")
    }
}

/// One request, and the half of its key that seals, in base64. The half that opens never leaves the window.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wish {
    pub id: Uuid,
    pub lock: String,
    /// The marks of those that are wanted. Empty: all that are there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub only: Vec<u64>,
}

/// Which passwords are saved there, without a word of them: a number for each, made of its site, who signs in there and the
/// computer that asks. So that one sees which of them it has, and which came before. Whoever knows a site and a name can see
/// whether they are among them. Nobody reads anything else out of it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Marks {
    /// The public id of the computer that asks, which makes its own numbers with it.
    pub of: String,
    pub all: Vec<u64>,
    /// Those of them that the person did not give to that computer when it asked.
    pub left: Vec<u64>,
}

/// A window of this computer to its own engine, and nobody else.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskPasswords {
    /// Which are saved on this computer, which is paired with this one, or from an older Nova how many.
    Count { road: String },
    /// The person wants them here. The one who sits there is asked, and that takes as long as it takes them.
    Bring { road: String, wish: Wish },
    /// They do not want it any more.
    Leave(Uuid),
    /// The answer to `Down::Passwords`. None: the person said no. `Count(0)` where the person is asked: this window knows of
    /// none, and another one may know of some.
    Says { id: Uuid, gives: Option<Gives> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gives {
    Count(u32),
    /// In place of the number, for who asks `which`.
    Which(Marks),
    /// Some are saved, or were, and the key store gives none of them. A window says it, and the other computer hears why.
    Unread,
    Sealed(Sealed),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GotPasswords {
    Count(u32),
    Which(Marks),
    Sealed(Sealed),
    /// `Leave` or `Says` was taken.
    Heard,
}

/// Another computer of the person asks, and only a window at this one can answer. It ends with `Down::PageCut`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasswordsAsk {
    pub id: Uuid,
    /// The public id of that computer, and what it says that it is. The name may be empty.
    pub device: String,
    pub name: String,
    /// None: it only wants to know what there is, and nobody is asked for that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wish: Option<Wish>,
    /// It knows the marks. An older Nova wants the number.
    #[serde(default)]
    pub which: bool,
}

/// Between the engines of two computers of the same person. An older Nova does not know it and hangs up.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Passwords {
    PasswordsCount,
    /// The same, and it knows the marks.
    PasswordsWhich,
    /// `name`: what the computer that asks calls itself. Its window says only that it is one.
    PasswordsWish {
        wish: Wish,
        name: String,
    },
}
