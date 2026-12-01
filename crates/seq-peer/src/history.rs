//! A chat's history for people who join later (owner decision 6, Oct 22 2026), and the shape of summaries.
//!
//! New members see the history from before they joined by default. The chat owner or an admin changes that per person
//! (`MemberOp::SetAccess`, "change permissions") and for new people (`MemberOp::SetDefaults`); a team sets the default
//! for its new chats (`TeamDefaults::history`). The live log still starts at a member's join: history arrives
//! separately, pulled page by page (`Frame::HistoryWant`, answered by `Frame::History`), and is display only, so an
//! old prompt is never run again on a new member's machine. Side threads stay with their people. An entry shows only
//! under a name its signer speaks for in this machine's roster, as on the live log.
//!
//! Persistent memory is the point of a shared chat, and a long chat outgrows what a joiner should replay. The hook for
//! that is a summary: a signed statement that entries `from..=to` say, in short, `text`, made by an agent or a person
//! and bound to the exact entries by a hash. Only the data model exists now ([`Summary`]); see the plan for when and
//! where summaries are made and how they stand in for the entries they cover.
use crate::id::sha256_hex;
use crate::wire::{PlacedFile, SignedEnvelope};
use serde::{Deserialize, Serialize};

/// History entries one page carries at most, and the bytes it aims to stay under.
pub const PAGE_ENTRIES: usize = 64;
pub const PAGE_BYTES: usize = 640 * 1024;

/// One past log entry, with its author's signature intact.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryItem {
    pub host_seq: u64,
    pub entry: SignedEnvelope,
}

/// What a joiner is shown of one past entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Past {
    Message {
        host_seq: u64,
        from: String,
        text: String,
    },
    /// A side thread this person was in.
    Thread {
        host_seq: u64,
        from: String,
        with: Vec<String>,
        text: String,
    },
    /// A reaction on the message at host log entry `target` (its own entry's `host_seq` orders it).
    Reaction {
        host_seq: u64,
        from: String,
        target: u64,
        emoji: String,
        on: bool,
    },
    /// One member's live session places (repo and touched paths). Not a chat message.
    Places {
        host_seq: u64,
        from: String,
        repo: String,
        files: Vec<PlacedFile>,
    },
    /// A file someone added; fetch it like any other.
    Artifact {
        host_seq: u64,
        hash: String,
        name: String,
        from: String,
    },
}

/// A summary of log entries `from..=to` (data model only; nothing makes or sends one yet).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Summary {
    pub chat: String,
    pub from: u64,
    pub to: u64,
    pub text: String,
    /// The member (an agent or a person) who wrote it.
    pub made_by: String,
    pub made_at: i64,
    /// [`entries_hash`] of the entries it covers, so a summary cannot be moved onto other entries.
    pub covers: String,
}

/// Longest summary text.
pub const MAX_SUMMARY_BYTES: usize = 16 * 1024;

/// Hash over the exact bodies of the covered entries, in order.
pub fn entries_hash(bodies: &[&str]) -> String {
    let mut parts: Vec<&[u8]> = vec![b"seq-peer/v1/summary\n"];
    for b in bodies {
        parts.push(b.as_bytes());
        parts.push(b"\n");
    }
    sha256_hex(&parts)
}

impl Summary {
    /// The shape checks: a range in order, a text within bounds, a hash in the only spelling.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.from == 0 || self.to < self.from {
            return Err("range");
        }
        if self.text.trim().is_empty() || self.text.len() > MAX_SUMMARY_BYTES {
            return Err("text");
        }
        let hex = self.covers.len() == 64
            && self
                .covers
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if !hex || self.made_by.is_empty() {
            return Err("covers");
        }
        Ok(())
    }

    /// True when it covers exactly these entry bodies.
    pub fn covers_bodies(&self, bodies: &[&str]) -> bool {
        bodies.len() as u64 == self.to - self.from + 1 && entries_hash(bodies) == self.covers
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s() -> Summary {
        Summary {
            chat: "c1".into(),
            from: 3,
            to: 4,
            text: "Ana and Bo agreed to ship on Friday.".into(),
            made_by: "claude".into(),
            made_at: 10,
            covers: entries_hash(&["a", "b"]),
        }
    }

    #[test]
    fn a_summary_is_bound_to_the_exact_entries_it_covers() {
        assert_eq!(s().validate(), Ok(()));
        assert!(s().covers_bodies(&["a", "b"]));
        assert!(!s().covers_bodies(&["a", "c"]));
        assert!(!s().covers_bodies(&["a"]));
        assert_ne!(entries_hash(&["ab"]), entries_hash(&["a", "b"]));
        let mut back = s();
        back.to = 2;
        assert_eq!(back.validate(), Err("range"));
        let mut empty = s();
        empty.text = " ".into();
        assert_eq!(empty.validate(), Err("text"));
        let j = crate::json_to_string(&s()).unwrap();
        assert_eq!(crate::json_from_str::<Summary>(&j).unwrap(), s());
    }
}
