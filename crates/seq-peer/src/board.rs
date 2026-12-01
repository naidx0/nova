//! A chat's task board: the work items its people and their agents add, claim and finish. Every change is an entry in
//! the chat's log, so the host's order decides a race, and every machine folds the same entries, with the host's time
//! for each, into the same board. No clock of the machine that folds is read.
use crate::roster::Roster;
use serde::{Deserialize, Serialize};

/// Most items a board holds, finished ones included.
pub const BOARD_ITEMS_MAX: usize = 256;
pub const BOARD_ID_MAX: usize = 64;
pub const BOARD_TITLE_MAX: usize = 200;
/// Most items one item waits for.
pub const BOARD_BLOCKERS_MAX: usize = 8;
/// How long a claim holds from the entry that made or renewed it. One that is not renewed frees the item.
pub const CLAIM_MS: i64 = 10 * 60_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum BoardOp {
    Add {
        id: String,
        title: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        blocked_by: Vec<String>,
    },
    /// Take the item, for the signer or for an agent the signer pays for. From its owner it renews the claim.
    Claim {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<String>,
    },
    Release {
        id: String,
    },
    Done {
        id: String,
    },
}

/// Who holds an item: a person, or one of their agents, until the host's time `until`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    pub person: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    pub until: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub title: String,
    /// The person who added it.
    pub by: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocked_by: Vec<String>,
    /// Its holder; on a finished item, who finished it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claim: Option<Claim>,
    #[serde(default)]
    pub done: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoardDenied {
    /// An id or a title out of bounds, too many blockers, or a blocker the board does not have.
    Bad,
    Full,
    Exists,
    Unknown,
    /// Someone else holds it and their claim has not run out.
    Taken,
    /// An item it waits for is not done.
    Blocked,
    /// An agent the signer does not pay for, or an item the signer does not hold.
    NotYours,
    Finished,
}

/// The items in the order they were added.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Board {
    #[serde(default)]
    pub items: Vec<Item>,
}

impl Board {
    pub fn item(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    /// Apply `op` signed by `person`, at the host's time `at` for its log entry. A refused op changes nothing.
    pub fn apply(
        &mut self,
        roster: &Roster,
        person: &str,
        op: &BoardOp,
        at: i64,
    ) -> Result<(), BoardDenied> {
        let plain = |s: &str, max: usize| {
            !s.is_empty() && s.len() <= max && !s.chars().any(char::is_control)
        };
        if let BoardOp::Add {
            id,
            title,
            blocked_by,
        } = op
        {
            if !plain(id, BOARD_ID_MAX)
                || !plain(title, BOARD_TITLE_MAX)
                || blocked_by.len() > BOARD_BLOCKERS_MAX
                || blocked_by.iter().any(|b| self.item(b).is_none())
            {
                return Err(BoardDenied::Bad);
            }
            if self.item(id).is_some() {
                return Err(BoardDenied::Exists);
            }
            if self.items.len() >= BOARD_ITEMS_MAX {
                return Err(BoardDenied::Full);
            }
            self.items.push(Item {
                id: id.clone(),
                title: title.clone(),
                by: person.into(),
                blocked_by: blocked_by.clone(),
                claim: None,
                done: false,
            });
            return Ok(());
        }
        let (BoardOp::Claim { id, .. } | BoardOp::Release { id } | BoardOp::Done { id }) = op
        else {
            return Err(BoardDenied::Bad);
        };
        let at_item = self
            .items
            .iter()
            .position(|i| &i.id == id)
            .ok_or(BoardDenied::Unknown)?;
        if self.items[at_item].done {
            return Err(BoardDenied::Finished);
        }
        let holder = self.items[at_item]
            .claim
            .as_ref()
            .map(|c| c.person.as_str());
        match op {
            BoardOp::Claim { agent, .. } => {
                if let Some(a) = agent {
                    if roster.billing(a).person() != Some(person) {
                        return Err(BoardDenied::NotYours);
                    }
                }
                let open = |b: &String| self.item(b).is_some_and(|i| !i.done);
                if self.items[at_item].blocked_by.iter().any(open) {
                    return Err(BoardDenied::Blocked);
                }
                let held = self.items[at_item].claim.as_ref();
                if held.is_some_and(|c| c.until > at && (c.person != person || &c.agent != agent)) {
                    return Err(BoardDenied::Taken);
                }
                self.items[at_item].claim = Some(Claim {
                    person: person.into(),
                    agent: agent.clone(),
                    until: at + CLAIM_MS,
                });
            }
            _ if holder != Some(person) => return Err(BoardDenied::NotYours),
            BoardOp::Release { .. } => self.items[at_item].claim = None,
            _ => self.items[at_item].done = true,
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roster::MemberOp;
    use sequence_core::group::{AgentOrigin, ChatMember};

    fn roster() -> Roster {
        let (alex, bo) = (crate::id::KeyId([1; 32]), crate::id::KeyId([2; 32]));
        let mut r = Roster::new("c1", "Editor", "alex", "Alex", alex, 1);
        let admit = MemberOp::Admit {
            id: "bo".into(),
            name: "Bo".into(),
            key: bo,
            access: None,
        };
        r.apply(&alex, &admit, 2).unwrap();
        let origin = AgentOrigin::AddedBy { by: "bo".into() };
        let op = MemberOp::AddAgent {
            member: ChatMember::agent("juniper-bo", "Juniper", "claude", origin),
            attribution: None,
        };
        r.apply(&bo, &op, 3).unwrap();
        r
    }

    fn add(id: &str, blocked_by: &[&str]) -> BoardOp {
        BoardOp::Add {
            id: id.into(),
            title: format!("do {id}"),
            blocked_by: blocked_by.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn claim(id: &str, agent: Option<&str>) -> BoardOp {
        BoardOp::Claim {
            id: id.into(),
            agent: agent.map(String::from),
        }
    }

    #[test]
    fn the_first_claim_in_the_hosts_order_owns_the_item_until_it_runs_out() {
        let (r, mut b) = (roster(), Board::default());
        b.apply(&r, "alex", &add("t1", &[]), 0).unwrap();
        b.apply(&r, "bo", &claim("t1", Some("juniper-bo")), 1_000)
            .unwrap();
        assert_eq!(
            b.apply(&r, "alex", &claim("t1", None), 1_001),
            Err(BoardDenied::Taken)
        );
        // Bo's own claim does not take it from his agent either: one holder.
        assert_eq!(
            b.apply(&r, "bo", &claim("t1", None), 1_002),
            Err(BoardDenied::Taken)
        );
        let held = b.item("t1").unwrap().claim.clone().unwrap();
        assert_eq!(
            (held.agent.as_deref(), held.until),
            (Some("juniper-bo"), 1_000 + CLAIM_MS)
        );
        // Renewed by its holder, it holds from the renewal; not renewed, the next claim after it ran out takes it.
        b.apply(&r, "bo", &claim("t1", Some("juniper-bo")), 5_000)
            .unwrap();
        let last = 5_000 + CLAIM_MS;
        assert_eq!(
            b.apply(&r, "alex", &claim("t1", None), last - 1),
            Err(BoardDenied::Taken)
        );
        b.apply(&r, "alex", &claim("t1", None), last).unwrap();
        assert_eq!(b.item("t1").unwrap().claim.as_ref().unwrap().person, "alex");
    }

    #[test]
    fn only_its_holder_releases_or_finishes_an_item_and_a_blocked_one_waits() {
        let (r, mut b) = (roster(), Board::default());
        b.apply(&r, "alex", &add("t1", &[]), 0).unwrap();
        b.apply(&r, "alex", &add("t2", &["t1"]), 0).unwrap();
        assert_eq!(
            b.apply(&r, "bo", &claim("t2", None), 1),
            Err(BoardDenied::Blocked)
        );
        b.apply(&r, "bo", &claim("t1", None), 1).unwrap();
        let (release, done) = (
            BoardOp::Release { id: "t1".into() },
            BoardOp::Done { id: "t1".into() },
        );
        assert_eq!(b.apply(&r, "alex", &release, 2), Err(BoardDenied::NotYours));
        assert_eq!(b.apply(&r, "alex", &done, 2), Err(BoardDenied::NotYours));
        b.apply(&r, "bo", &release, 3).unwrap();
        assert_eq!(b.item("t1").unwrap().claim, None);
        assert_eq!(b.apply(&r, "bo", &done, 4), Err(BoardDenied::NotYours));
        b.apply(&r, "bo", &claim("t1", None), 5).unwrap();
        b.apply(&r, "bo", &done, 6).unwrap();
        assert_eq!(
            b.apply(&r, "bo", &claim("t1", None), 7),
            Err(BoardDenied::Finished)
        );
        b.apply(&r, "alex", &claim("t2", None), 8).unwrap();
    }

    #[test]
    fn a_bad_add_or_a_claim_for_someone_elses_agent_changes_nothing() {
        let (r, mut b) = (roster(), Board::default());
        b.apply(&r, "alex", &add("t1", &[]), 0).unwrap();
        let before = b.clone();
        let long = "x".repeat(BOARD_TITLE_MAX + 1);
        let bad = [
            (add("t1", &[]), BoardDenied::Exists),
            (add("", &[]), BoardDenied::Bad),
            (add("t2", &["nope"]), BoardDenied::Bad),
            (
                BoardOp::Add {
                    id: "t2".into(),
                    title: long,
                    blocked_by: vec![],
                },
                BoardDenied::Bad,
            ),
            (
                BoardOp::Add {
                    id: "t2".into(),
                    title: "a\nb".into(),
                    blocked_by: vec![],
                },
                BoardDenied::Bad,
            ),
            (claim("t9", None), BoardDenied::Unknown),
            (claim("t1", Some("juniper-bo")), BoardDenied::NotYours),
            (claim("t1", Some("nobody")), BoardDenied::NotYours),
        ];
        for (op, why) in bad {
            assert_eq!(b.apply(&r, "alex", &op, 1), Err(why), "{op:?}");
        }
        assert_eq!(b, before);
        for n in 2..=BOARD_ITEMS_MAX {
            b.apply(&r, "alex", &add(&format!("t{n}"), &[]), 1).unwrap();
        }
        assert_eq!(
            b.apply(&r, "alex", &add("more", &[]), 1),
            Err(BoardDenied::Full)
        );
    }
}
