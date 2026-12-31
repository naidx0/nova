//! Letters that the person writes in Nova. The engine that has the mailbox keeps them, so that each is there after a restart
//! and at their other computers. Nothing of it goes before the person presses Send, and no agent has a tool for that.

use crate::Ms;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// So long it can be taken back after Send.
pub const HOLDS: Ms = 10_000;
/// Mail takes no more in one letter, all files together.
pub const HEAVY: u64 = 25_000_000;

/// How it began.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Begins {
    #[default]
    New,
    Answer,
    /// To all that the letter named.
    All,
    /// To somebody else, with the files that lie in it.
    Forward,
}

/// Where it stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// It is being written.
    #[default]
    Draft,
    /// The person pressed Send. It goes at that time, and until then they can take it back.
    Holds(Ms),
    Goes,
    Sent(Ms),
    /// The line broke in the middle. Nobody knows whether it went, so it never goes again by itself.
    Unknown,
}

/// A file that goes with it. It lies at the engine.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Paper {
    pub name: String,
    pub size: u64,
}

/// What the person writes, and to whom: `Ada Byron <ada@example.com>`, or the address alone.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Says {
    pub to: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cc: Vec<String>,
    /// These read along, and nobody else hears of it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bcc: Vec<String>,
    pub subject: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wrote {
    pub id: Uuid,
    /// The mailbox it goes from, by the key of its place in the Inbox.
    pub feed: String,
    pub begins: Begins,
    /// The talk that it belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub talk: Option<i64>,
    pub says: Says,
    /// The letters before it, by the names that they have in every mailbox.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub before: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<Paper>,
    /// The files of the letter that goes on are still on their way.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub comes: bool,
    /// The letter before it, by its name in the mailbox, as long as that one did not say yet what it has: whom it names, or
    /// its files. `DoLetter::Begin` asks for them once more.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub lacks: String,
    #[serde(default)]
    pub stage: Stage,
    /// The address that the letter came from, when its answers go to another one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub elsewhere: String,
    /// What it has not of the letter that goes on.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// Why it did not go. Empty: nothing went wrong.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub wrong: String,
    /// When it was changed last.
    pub at: Ms,
}

/// What is done with a letter that the person writes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DoLetter {
    /// Begins one, and gives it as it is then. Asked again with the same `id` it is there once, and what it `lacks` is asked for.
    Begin {
        id: Uuid,
        feed: String,
        begins: Begins,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        talk: Option<i64>,
    },
    /// So it stands in the box now.
    Keep {
        id: Uuid,
        says: Says,
    },
    /// This file goes with it. It lies on the computer of the engine, which takes a copy.
    File {
        id: Uuid,
        path: String,
        /// It was brought here for this letter alone, so it goes away once the letter has its copy.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        gift: bool,
    },
    NoFile {
        id: Uuid,
        name: String,
    },
    /// It goes from this mailbox of the same computer.
    From {
        id: Uuid,
        feed: String,
    },
    /// The press on Send.
    Send {
        id: Uuid,
        says: Says,
    },
    /// It is taken back, and stands in the box as it was.
    Back(Uuid),
    /// Nobody wants it any more.
    Drop(Uuid),
}

impl DoLetter {
    pub fn id(&self) -> Uuid {
        match self {
            Self::Begin { id, .. }
            | Self::Keep { id, .. }
            | Self::File { id, .. }
            | Self::NoFile { id, .. }
            | Self::From { id, .. }
            | Self::Send { id, .. }
            | Self::Back(id)
            | Self::Drop(id) => *id,
        }
    }
}

/// What a letter says of whom it is from and to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Heads {
    /// Where its answer goes.
    pub from: Vec<String>,
    /// Who wrote it.
    pub sender: String,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub subject: String,
    pub before: Vec<String>,
    /// As it stands in the letter.
    pub date: String,
}

/// `Ada Byron <ada@example.com>`, or the address alone: only the address, in small letters.
pub fn address_of(who: &str) -> String {
    let at = who.trim().strip_suffix('>').and_then(|it| it.rsplit_once('<')).map_or(who, |it| it.1);
    at.trim().to_lowercase()
}

/// Whom one reads there: the name, or the address when it has none.
pub fn name_of(who: &str) -> &str {
    let name = who.trim().strip_suffix('>').and_then(|it| it.rsplit_once('<')).map_or("", |it| it.0);
    match name.trim().trim_matches('"') {
        "" => who.trim().trim_matches(['<', '>']),
        name => name,
    }
}

/// To whom an answer goes, and who gets a copy. `mine`: the person wrote the letter that it follows. `own`: their address,
/// which is never among them.
pub fn whom(begins: Begins, mine: bool, heads: &Heads, own: &str) -> (Vec<String>, Vec<String>) {
    let own = own.to_lowercase();
    let mut had = vec![own.clone()];
    let mut new = |all: &[String]| -> Vec<String> {
        let mut one = |it: &&String| {
            let at = address_of(it);
            let is = !had.contains(&at);
            had.push(at);
            is
        };
        all.iter().filter(|it| one(it)).cloned().collect()
    };
    let (mut to, cc) = match begins {
        Begins::New | Begins::Forward => return (vec![], vec![]),
        Begins::Answer => (new(if mine { &heads.to } else { &heads.from }), vec![]),
        Begins::All => {
            let from = if mine { vec![] } else { new(&heads.from) };
            (from.into_iter().chain(new(&heads.to)).collect::<Vec<_>>(), new(&heads.cc))
        }
    };
    // Who writes to themself is the only one there is.
    if to.is_empty() && cc.is_empty() {
        to.extend(heads.from.first().cloned());
    }
    (to, cc)
}

/// "Re: The proof", and that only once.
pub fn subject(begins: Begins, about: &str) -> String {
    let low = about.trim_start().to_lowercase();
    match begins {
        Begins::Answer | Begins::All if !low.starts_with("re:") => format!("Re: {about}"),
        Begins::Forward if !low.starts_with("fwd:") && !low.starts_with("fw:") => format!("Fwd: {about}"),
        _ => about.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(all: &[&str]) -> Vec<String> {
        all.iter().map(|it| (*it).into()).collect()
    }

    fn proof() -> Heads {
        Heads {
            from: all(&["Ada Byron <ada@example.com>"]),
            to: all(&["me@example.com", "\"Ek, Bo\" <bo@example.com>"]),
            cc: all(&["Cleo Marsh <cleo@example.com>", "ME@example.com", "BO@example.com"]),
            ..Heads::default()
        }
    }

    #[test]
    fn an_answer_goes_to_who_wrote_and_one_to_all_to_each_of_them_once_and_never_to_oneself() {
        let own = "Me@example.com";
        assert_eq!(whom(Begins::Answer, false, &proof(), own), (all(&["Ada Byron <ada@example.com>"]), vec![]));
        let (to, cc) = whom(Begins::All, false, &proof(), own);
        assert_eq!(to, all(&["Ada Byron <ada@example.com>", "\"Ek, Bo\" <bo@example.com>"]));
        assert_eq!(cc, all(&["Cleo Marsh <cleo@example.com>"]));
        for begins in [Begins::New, Begins::Forward] {
            assert_eq!(whom(begins, false, &proof(), own), (vec![], vec![]));
        }
    }

    #[test]
    fn what_follows_ones_own_letter_goes_to_those_it_went_to() {
        let mine = Heads { from: all(&["me@example.com"]), ..proof() };
        assert_eq!(whom(Begins::Answer, true, &mine, "me@example.com").0, all(&["\"Ek, Bo\" <bo@example.com>"]));
        // Who writes to themself is the only one there is.
        let alone = Heads { from: all(&["me@example.com"]), to: all(&["me@example.com"]), ..Heads::default() };
        for begins in [Begins::Answer, Begins::All] {
            assert_eq!(whom(begins, true, &alone, "me@example.com"), (all(&["me@example.com"]), vec![]));
        }
    }

    #[test]
    fn what_it_is_about_says_only_once_what_it_is() {
        assert_eq!(subject(Begins::Answer, "The proof"), "Re: The proof");
        assert_eq!(subject(Begins::All, "RE: The proof"), "RE: The proof");
        assert_eq!(subject(Begins::Forward, "The proof"), "Fwd: The proof");
        assert_eq!(subject(Begins::Forward, "FW: The proof"), "FW: The proof");
        assert_eq!(subject(Begins::New, ""), "");
    }

    #[test]
    fn a_name_is_read_without_its_address_and_an_address_without_its_name() {
        assert_eq!(name_of("\"Ek, Bo\" <Bo@example.com>"), "Ek, Bo");
        assert_eq!(name_of(" <bo@example.com>"), "bo@example.com");
        assert_eq!(name_of("bo@example.com"), "bo@example.com");
        assert_eq!(address_of("\"Ek, Bo\" <Bo@example.com>"), "bo@example.com");
        assert_eq!(address_of(" Bo@example.com "), "bo@example.com");
    }
}
