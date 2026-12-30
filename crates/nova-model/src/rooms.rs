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
    /// Every agent that was asked here and that this window may know of, without its account, the last one first. For a
    /// guest from now on who may ask, the one that answers now stands before them, also when nobody asked it yet. Nothing:
    /// an engine from before, whose windows can only look into the talk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents: Option<Vec<String>>,
    /// Only for a guest: what is open and came after they did, wherever it stands in the talk. Not in `shared`, because an
    /// older window offers to end what stands there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open: Vec<Shared>,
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

/// What somebody took from the list behind `@`. It is that, whatever else is called so.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chosen {
    /// Where its `@` stands in the words, in bytes.
    pub at: usize,
    /// What stands behind it there.
    pub name: String,
    pub is: Called,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Called {
    /// Without its account.
    Agent(String),
    Person(PersonId),
    Shared(ItemId),
}

impl Chosen {
    /// The place behind it, when it still stands in these words. Else somebody changed them, and they count as typed.
    pub fn ends(&self, text: &str) -> Option<usize> {
        let rest = text.get(self.at..)?.strip_prefix('@')?.strip_prefix(&*self.name)?;
        (!self.name.is_empty() && over(rest)).then(|| self.at + 1 + self.name.len())
    }
}

/// The words became others. Whoever stands beside the change goes with them, and what was written into is only words now.
/// `behind`: where the change ended in the new words, for who knows it. Else the same letters can tell of several places:
/// those count that leave the most names whole, and one that is not the same in all of these is let go.
pub fn moves(chosen: &mut Vec<Chosen>, was: &str, now: &str, behind: Option<usize>) {
    if chosen.is_empty() || was == now {
        return;
    }
    let same = |a: &mut dyn Iterator<Item = char>, b: &mut dyn Iterator<Item = char>| -> usize {
        a.zip(b).take_while(|(a, b)| a == b).map(|it| it.0.len_utf8()).sum()
    };
    let front = same(&mut was.chars(), &mut now.chars());
    let back = same(&mut was.chars().rev(), &mut now.chars().rev());
    let least = was.len().min(now.len());
    let known = behind.and_then(|at| now.get(at..)).map(str::len).filter(|rest| *rest <= back);
    let ends: Vec<_> = chosen.iter().map(|it| it.ends(was)).collect();
    // Where each stands when the change began here and this much behind it is as it was.
    let read = |from: usize, rest: usize| -> Vec<Option<usize>> {
        let places = chosen.iter().zip(&ends).map(|(it, end)| {
            let at = match end {
                Some(end) if *end > from && it.at < was.len() - rest => return None,
                Some(end) if *end > from => it.at + now.len() - was.len(),
                // It stands before it, or was taken from the list just now and comes with this change.
                _ => it.at,
            };
            Chosen { at, ..it.clone() }.ends(now).map(|_| at)
        });
        places.collect()
    };
    let places = if let Some(rest) = known {
        read(front.min(least - rest), rest)
    } else if front + back <= least {
        read(front, back)
    } else {
        // Words were put in or taken out between two of the same. Only at the edges of a name it matters where.
        let (first, gone) = (least - back, was.len() - least);
        let edges = chosen.iter().zip(&ends).filter_map(|(it, end)| Some([it.at, it.at.checked_sub(gone)?, (*end)?]));
        let mut all: Vec<_> = edges.flatten().filter(|at| (first..=front).contains(at)).chain([first, front]).collect();
        all.sort_unstable();
        all.dedup();
        let all: Vec<_> = all.into_iter().map(|from| read(from, least - from)).collect();
        let whole = |it: &Vec<Option<usize>>| it.iter().flatten().count();
        let most = all.iter().map(whole).max().unwrap_or_default();
        let mut best = all.into_iter().filter(|it| whole(it) == most);
        let mut places = best.next().unwrap_or_default();
        for other in best {
            places.iter_mut().zip(other).filter(|(a, b)| **a != *b).for_each(|(a, _)| *a = None);
        }
        places
    };
    let mut places = places.into_iter();
    chosen.retain_mut(|it| places.next().flatten().map(|at| it.at = at).is_some());
}

/// Whether a name can end before this.
fn over(rest: &str) -> bool {
    !rest.starts_with(|c: char| c.is_alphanumeric() || c == '-' || c == '_')
}

/// How much of these words is this name, in whatever letters it is written.
pub fn is_named(words: &str, name: &str) -> Option<usize> {
    let mut rest = words.chars();
    let mut wanted = name.chars().flat_map(char::to_lowercase).peekable();
    wanted.peek()?;
    while wanted.peek().is_some() {
        if !rest.next()?.to_lowercase().all(|c| wanted.next() == Some(c)) {
            return None;
        }
    }
    over(rest.as_str()).then(|| words.len() - rest.as_str().len())
}

/// The names after an `@` in a message.
pub fn calls(text: &str) -> impl Iterator<Item = &str> {
    calls_at(text).map(|it| it.1)
}

/// The same, and where the `@` of each stands.
pub fn calls_at(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let begins = |at: usize| !text[..at].ends_with(|c: char| c.is_alphanumeric() || "._-/@".contains(c));
    text.match_indices('@').filter(move |(at, _)| begins(*at)).filter_map(|(at, _)| {
        let rest = &text[at + 1..];
        let end = rest.find(|c: char| !c.is_alphanumeric() && c != '-' && c != '_').unwrap_or(rest.len());
        // `@types/node` is a package and `@one.example` an address.
        let more = rest[end..].strip_prefix(['/', '.']).is_some_and(|r| r.starts_with(char::is_alphanumeric));
        (end > 0 && !more && !is_drive(&rest[..end], &rest[end..])).then(|| (at, &rest[..end]))
    })
}

/// `C:/` and `C:\` begin a path on Windows, so what stands before the `:` is nobody.
pub fn is_drive(name: &str, behind: &str) -> bool {
    name.len() == 1
        && name.starts_with(|c: char| c.is_ascii_alphabetic())
        && (behind.starts_with(":/") || behind.starts_with(":\\"))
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

    /// A file on Windows begins with the letter of its drive.
    #[test]
    fn a_drive_is_nobody() {
        let all = |text: &str| calls(text).map(String::from).collect::<Vec<_>>();
        for path in ["C:/plans/note.txt", "C:\\plans\\note.txt", "d:/note.txt", "d:\\note.txt"] {
            assert!(all(&format!("@{path}")).is_empty(), "{path} at the beginning");
            assert_eq!(all(&format!("Look at @{path}, @agent")), ["agent"], "{path} in the middle");
        }
        assert_eq!(all("@d: look"), ["d"]);
        assert_eq!(all("@d:look, @pretend:/ and @d"), ["d", "pretend", "d"]);
    }
}
