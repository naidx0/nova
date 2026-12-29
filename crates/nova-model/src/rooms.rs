//! A room is a thread in which more than one person writes. It lives on the computer of the one whose thread it is. The
//! others are guests: each came in by an invitation of their own, and may what stands on it and nothing else.

use crate::{ItemId, Ms, PersonId, Rev, RoomId, ThingId, changes::Span};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Who writes, for as long as the room is there. Two with one name have two ids and are shown apart.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "Written", into = "Written")]
pub struct Person {
    /// One per invitation. It opens nothing: only the key that came in with it does. The owner's is `RoomId`.
    pub id: PersonId,
    pub name: String,
}

/// Files from before there were rooms have only a name.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Written {
    Name(String),
    Both { id: PersonId, name: String },
}

impl From<Written> for Person {
    fn from(it: Written) -> Self {
        match it {
            Written::Name(name) => Self { id: PersonId(Uuid::nil()), name },
            Written::Both { id, name } => Self { id, name },
        }
    }
}

impl From<Person> for Written {
    fn from(Person { id, name }: Person) -> Self {
        if id.0.is_nil() { Self::Name(name) } else { Self::Both { id, name } }
    }
}

/// What a guest may do. Each holds what is above it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum May {
    #[default]
    Read,
    Write,
    /// Call the agent, stop it and answer what it wants to know. Never what it asks leave for.
    Ask,
}

/// What of the talk a guest gets to see.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum See {
    /// What is said after the invitation was made.
    #[default]
    FromNow,
    All,
}

/// Who is in a room. Everybody in it sees this.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Room {
    pub id: RoomId,
    pub rev: Rev,
    pub thing: ThingId,
    /// Whose thread, folder and plan it is.
    pub owner: Person,
    pub guests: Vec<Guest>,
    /// What the owner put in and did not end. Only the owner's windows get it: the others have the cards in the talk.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shared: Vec<Shared>,
    /// Who of them the window that reads this belongs to. Nothing: the owner.
    pub me: Option<PersonId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guest {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub workspace: bool,
    pub who: Person,
    pub may: May,
    pub see: See,
    pub came: Ms,
}

/// Something the owner put into the room, as a card in the talk. All but a terminal is a copy from that moment: what it
/// becomes later was not chosen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shared {
    pub id: ItemId,
    pub is: SharedIs,
    pub name: String,
    /// What it was made from. Others get it only when they can open it.
    pub from: Option<ThingId>,
    /// Else nobody gets to read it any more.
    pub open: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SharedIs {
    File,
    Change,
    /// Its address.
    Page,
    Thread,
    /// It goes on, and the others only look.
    Terminal,
}

/// What to put in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Share {
    File {
        path: String,
    },
    /// What was changed in the folder of this thread.
    Change {
        thing: ThingId,
        span: Span,
    },
    /// A page, a thread or a terminal.
    Thing(ThingId),
}

impl RoomId {
    /// A thread is one room at most.
    pub fn of(thing: ThingId) -> Self {
        Self(Uuid::new_v5(&thing.0, b"room"))
    }
}

impl Room {
    /// The owner is alone: it is a thread like any other.
    pub fn alone(&self) -> bool {
        self.guests.is_empty()
    }

    /// What this window's person may do here.
    pub fn may(&self) -> May {
        self.me.map_or(May::Ask, |me| self.guests.iter().find(|g| g.who.id == me).map_or(May::Read, |g| g.may))
    }
}

/// Only the owner invites, changes and ends. A guest can say who they are, and leave.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoRoom {
    /// Before the link is made. `guest` is what the road ties to the one key that comes in with it.
    Invite {
        #[serde(default)]
        workspace: bool,
        thing: ThingId,
        guest: PersonId,
        may: May,
        see: See,
    },
    Let {
        guest: PersonId,
        may: May,
    },
    /// At once, also in the middle of a word.
    End {
        guest: PersonId,
    },
    /// What the others call whoever says this.
    Name {
        thing: ThingId,
        name: String,
    },
    Leave {
        thing: ThingId,
    },
    /// Into the room of `thing`, as the item `id`.
    Share {
        thing: ThingId,
        id: ItemId,
        what: Share,
    },
    /// Nobody gets to read it from here on. Its card stays and says so.
    Unshare {
        thing: ThingId,
        id: ItemId,
    },
}

/// The names after an `@` in a message.
pub fn calls(text: &str) -> impl Iterator<Item = &str> {
    let begins = |at: usize| !text[..at].ends_with(|c: char| c.is_alphanumeric() || "._-/@".contains(c));
    text.match_indices('@').filter(move |(at, _)| begins(*at)).filter_map(|(at, _)| {
        let rest = &text[at + 1..];
        let end = rest.find(|c: char| !c.is_alphanumeric() && c != '-' && c != '_').unwrap_or(rest.len());
        // `@types/node` is a package and `@one.example` an address.
        let more = rest[end..].strip_prefix(['/', '.']).is_some_and(|r| r.starts_with(char::is_alphanumeric));
        (end > 0 && !more).then(|| &rest[..end])
    })
}

/// The agent of the thread, whatever its maker calls it.
pub const AGENT: &str = "agent";

/// Why this agent does not work where others are.
pub fn tells_own(label: &str) -> String {
    format!("{label} tells every session what your AGENTS.md says, so it cannot work in a room with others.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_is_called_by_a_word_of_its_own() {
        let all = |text| calls(text).collect::<Vec<_>>();
        assert_eq!(all("@agent look, and @claude-code too."), ["agent", "claude-code"]);
        assert_eq!(all("(@Codex)"), ["Codex"]);
        assert!(all("me@one.example, npm i @types/node, a @ b, @@agent, x/@agent").is_empty());
    }
}
