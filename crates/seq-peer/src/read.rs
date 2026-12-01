//! Remote reads of another computer's own memory (MEMORY-SYNC S10): a member-signed [`ReadWant`] rides the sealed
//! link channel like `HistoryWant`, and the answering machine builds a [`ReadReply`] only under an explicit
//! [`ReadGrant`] its own machine key signed. Pairing proves who a computer is; it never grants a read by itself.
//!
//! Fail closed everywhere: no grant means the app holds the request for its person (Allow once / Always / Never) or
//! answers `allowed: false`; a removed computer's frames are refused before this code runs. Credentials, provider
//! accounts, vault keys, absolute paths, blobs, `local_only` notes, approvals, raw usage and other chats' material
//! never leave the answering machine — the reply builder, not the frame, keeps them local.
use crate::id::{hex, unhex, verify, Identity, KeyId};
use serde::{Deserialize, Serialize};

/// Rows per reply page, and caps on what one request or one row may carry (a reply page stays far under
/// [`crate::wire::MAX_AUTHORED_BYTES`], and paged reads resume by cursor instead of resending).
pub const MAX_READ_ITEMS: usize = 32;
pub const MAX_READ_ROW_BYTES: usize = 4096;
pub const MAX_READ_QUERY_BYTES: usize = 1024;
pub const MAX_READ_ID_BYTES: usize = 64;
const GRANT_DOMAIN: &[u8] = b"seq-peer/v1/read-grant\n";

/// What a remote read may touch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadScope {
    /// Paged text of a session log (its index row already syncs).
    SessionBody,
    /// This computer's own brain: its read-only local history index.
    Brain,
}

impl ReadScope {
    pub fn name(self) -> &'static str {
        match self {
            ReadScope::SessionBody => "session_body",
            ReadScope::Brain => "brain",
        }
    }
}

/// One remote read. `req` is a uid the asker mints; retries with the same `req` dedupe and a reply answers it
/// exactly like `History` answers a `before`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReadWant {
    /// Search this computer's session index for `query` (bounded by `limit` <= [`MAX_READ_ITEMS`]).
    SessionSearch {
        req: String,
        query: String,
        limit: u32,
    },
    /// The page of session `thread`'s messages after `cursor` (0 starts).
    SessionPage {
        req: String,
        thread: String,
        cursor: u64,
    },
    /// Query this computer's own brain (bounded like a session search).
    Brain {
        req: String,
        query: String,
        limit: u32,
    },
}

impl ReadWant {
    pub fn req(&self) -> &str {
        match self {
            ReadWant::SessionSearch { req, .. }
            | ReadWant::SessionPage { req, .. }
            | ReadWant::Brain { req, .. } => req,
        }
    }

    /// The grant scope this request needs.
    pub fn scope(&self) -> ReadScope {
        match self {
            ReadWant::SessionSearch { .. } | ReadWant::SessionPage { .. } => ReadScope::SessionBody,
            ReadWant::Brain { .. } => ReadScope::Brain,
        }
    }

    /// Within the wire caps: ids and text bounded, a limit never wider than a page.
    pub fn valid(&self) -> bool {
        let (req, text, limit) = match self {
            ReadWant::SessionSearch { req, query, limit } => (req, query, Some(*limit)),
            ReadWant::Brain { req, query, limit } => (req, query, Some(*limit)),
            ReadWant::SessionPage { req, thread, .. } => (req, thread, None),
        };
        !req.is_empty()
            && req.len() <= MAX_READ_ID_BYTES
            && !text.is_empty()
            && text.len() <= MAX_READ_QUERY_BYTES
            && limit.is_none_or(|l| l >= 1 && l as usize <= MAX_READ_ITEMS)
    }
}

/// Why a reply carries no rows: fail closed, never synthesized.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadRefused {
    /// No grant covers this asker and scope (the app may also hold it for its person instead of answering).
    NoGrant,
    /// The named thing stays on this computer by design (local_only, a credential, a path, a blob).
    LocalOnly,
    /// The named session does not exist here.
    Gone,
    /// The request failed [`ReadWant::valid`].
    BadReq,
}

/// One row of an answer. `source`/`thread`/`at` are the provenance a card shows ("From studio-pc's brain").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReadRow {
    /// "session" or "brain".
    pub source: String,
    /// The session uid this row came from; brain rows carry none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    /// A session row's role ("me", "agent", "note"); a brain row's tool or provider name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Bounded text only: paths, tokens and blob bytes never appear here.
    pub text: String,
    /// Unix millis of the source row.
    pub at: i64,
}

/// The answer to one [`ReadWant`]. `allowed: false` plus `refused` mirrors `History`'s `allowed` flag: a person
/// who may not see this still gets a final answer, not silence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReadReply {
    /// The `ReadWant::req` this answers.
    pub req: String,
    pub allowed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refused: Option<ReadRefused>,
    pub items: Vec<ReadRow>,
    /// Next cursor for paged reads; none when the read is done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more: Option<u64>,
}

impl ReadReply {
    pub fn refused(req: &str, why: ReadRefused) -> ReadReply {
        ReadReply {
            req: req.to_string(),
            allowed: false,
            refused: Some(why),
            items: vec![],
            more: None,
        }
    }

    /// Within the wire caps (the answering machine re-checks what it built).
    pub fn valid(&self) -> bool {
        !self.req.is_empty()
            && self.req.len() <= MAX_READ_ID_BYTES
            && self.items.len() <= MAX_READ_ITEMS
            && self.items.iter().all(|r| {
                r.text.len() <= MAX_READ_ROW_BYTES
                    && r.source.len() <= 32
                    && r.thread
                        .as_deref()
                        .is_none_or(|t| t.len() <= MAX_READ_ID_BYTES)
                    && r.role.as_deref().is_none_or(|s| s.len() <= 32)
            })
    }
}

/// A machine-signed "this computer allows `peer` to read `scope` of its own memory" record: the granter is the
/// answering machine itself, so a record cannot be moved between machines and only the granter's key can mint one.
/// `allow: false` is a signed never-again (a revoke the app keeps so a retry does not ask the person again).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadGrant {
    /// The answering machine (the granter); the signature must verify under this key.
    pub machine: KeyId,
    /// The peer machine allowed to read.
    pub peer: KeyId,
    pub scope: ReadScope,
    pub allow: bool,
    /// Unix milliseconds.
    pub at: i64,
    /// 128 hex: ed25519 by `machine` over the fields above.
    pub sig: String,
}

fn grant_bytes(machine: &KeyId, peer: &KeyId, scope: ReadScope, allow: bool, at: i64) -> Vec<u8> {
    let mut b = GRANT_DOMAIN.to_vec();
    b.extend_from_slice(
        format!(
            "{}\n{}\n{}\n{}\n{at}",
            machine.to_hex(),
            peer.to_hex(),
            scope.name(),
            allow
        )
        .as_bytes(),
    );
    b
}

impl ReadGrant {
    /// This machine's person said `allow` for `peer` reading `scope`, now.
    pub fn record(id: &Identity, peer: KeyId, scope: ReadScope, allow: bool, at: i64) -> ReadGrant {
        let machine = id.key();
        let sig = hex(&id.sign(&grant_bytes(&machine, &peer, scope, allow, at)));
        ReadGrant {
            machine,
            peer,
            scope,
            allow,
            at,
            sig,
        }
    }

    /// The signature verifies and the record belongs to `machine`. Scope/peer/allow are the caller's checks.
    pub fn valid_for(&self, machine: &KeyId) -> bool {
        if &self.machine != machine {
            return false;
        }
        let Some(sig): Option<[u8; 64]> = unhex(&self.sig).and_then(|v| v.try_into().ok()) else {
            return false;
        };
        verify(
            &self.machine,
            &grant_bytes(&self.machine, &self.peer, self.scope, self.allow, self.at),
            &sig,
        )
    }
}

/// Where the app keeps this machine's grant records (its settings, not the vault — they name no secret).
pub trait ReadGrantStore {
    fn grants(&self) -> Result<Vec<ReadGrant>, String>;
    fn store(&self, grants: &[ReadGrant]) -> Result<(), String>;
}

/// The newest valid grant `machine` signed that names `peer` and `scope`: `Some(true)` allows, `Some(false)`
/// denies, `None` means the app holds the request for its person. A store error, a bad record or a record for
/// another machine all read as no grant — fail closed. The caller still checks `peer` is a current circle member.
pub fn grant_for(
    store: &dyn ReadGrantStore,
    machine: &KeyId,
    peer: &KeyId,
    scope: ReadScope,
) -> Option<bool> {
    let grants = store.grants().ok()?;
    grants
        .iter()
        .filter(|g| g.peer == *peer && g.scope == scope && g.valid_for(machine))
        .max_by_key(|g| g.at)
        .map(|g| g.allow)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Mem(RefCell<Vec<ReadGrant>>, bool);
    impl ReadGrantStore for Mem {
        fn grants(&self) -> Result<Vec<ReadGrant>, String> {
            if self.1 {
                Ok(self.0.borrow().clone())
            } else {
                Err("read only".into())
            }
        }
        fn store(&self, grants: &[ReadGrant]) -> Result<(), String> {
            if self.1 {
                *self.0.borrow_mut() = grants.to_vec();
                Ok(())
            } else {
                Err("read only".into())
            }
        }
    }

    #[test]
    fn a_grant_verifies_only_for_its_machine_peer_and_scope() {
        let me = Identity::from_seed(&[1; 32]);
        let you = Identity::from_seed(&[2; 32]);
        let g = ReadGrant::record(&me, you.key(), ReadScope::Brain, true, 5);
        assert!(g.valid_for(&me.key()));
        assert!(!g.valid_for(&you.key()));
        let mut moved = g.clone();
        moved.machine = you.key();
        assert!(!moved.valid_for(&you.key()));
        let mut other = g.clone();
        other.scope = ReadScope::SessionBody;
        assert!(!other.valid_for(&me.key()));
        let j = crate::json_to_string(&g).unwrap();
        assert_eq!(crate::json_from_str::<ReadGrant>(&j).unwrap(), g);
    }

    #[test]
    fn the_newest_valid_grant_wins_and_errors_fail_closed() {
        let me = Identity::from_seed(&[1; 32]);
        let you = Identity::from_seed(&[2; 32]);
        let s = Mem(
            RefCell::new(vec![
                ReadGrant::record(&me, you.key(), ReadScope::Brain, true, 1),
                ReadGrant::record(&me, you.key(), ReadScope::Brain, false, 9),
                ReadGrant::record(&me, you.key(), ReadScope::SessionBody, true, 2),
            ]),
            true,
        );
        assert_eq!(
            grant_for(&s, &me.key(), &you.key(), ReadScope::Brain),
            Some(false)
        );
        assert_eq!(
            grant_for(&s, &me.key(), &you.key(), ReadScope::SessionBody),
            Some(true)
        );
        assert_eq!(
            grant_for(&s, &you.key(), &you.key(), ReadScope::Brain),
            None
        );
        let ro = Mem(RefCell::new(vec![]), false);
        assert_eq!(
            grant_for(&ro, &me.key(), &you.key(), ReadScope::Brain),
            None
        );
    }

    #[test]
    fn wants_and_replies_stay_inside_the_wire_caps() {
        assert!(ReadWant::Brain {
            req: "r1".into(),
            query: "deploys".into(),
            limit: 8
        }
        .valid());
        for w in [
            ReadWant::Brain {
                req: "".into(),
                query: "q".into(),
                limit: 1,
            },
            ReadWant::Brain {
                req: "r".into(),
                query: "".into(),
                limit: 1,
            },
            ReadWant::Brain {
                req: "r".into(),
                query: "q".into(),
                limit: 0,
            },
            ReadWant::Brain {
                req: "r".into(),
                query: "q".into(),
                limit: MAX_READ_ITEMS as u32 + 1,
            },
            ReadWant::SessionSearch {
                req: "r".into(),
                query: "q".repeat(MAX_READ_QUERY_BYTES + 1),
                limit: 1,
            },
            ReadWant::SessionPage {
                req: "x".repeat(MAX_READ_ID_BYTES + 1),
                thread: "t".into(),
                cursor: 0,
            },
        ] {
            assert!(!w.valid(), "{w:?}");
        }
        let w = ReadWant::SessionPage {
            req: "p9".into(),
            thread: "t-1".into(),
            cursor: 40,
        };
        assert_eq!(w.req(), "p9");
        assert_eq!(w.scope(), ReadScope::SessionBody);
        let ok = ReadReply {
            req: "p9".into(),
            allowed: true,
            refused: None,
            more: Some(80),
            items: vec![ReadRow {
                source: "session".into(),
                thread: Some("t-1".into()),
                role: Some("agent".into()),
                text: "done".into(),
                at: 7,
            }],
        };
        assert!(ok.valid());
        assert!(!ReadReply {
            items: vec![ReadRow {
                source: "s".into(),
                thread: None,
                role: None,
                text: "x".repeat(MAX_READ_ROW_BYTES + 1),
                at: 0
            }],
            ..ok.clone()
        }
        .valid());
        assert!(!ReadReply {
            req: "".into(),
            ..ok.clone()
        }
        .valid());
        let denied = ReadReply::refused("p9", ReadRefused::NoGrant);
        assert!(denied.valid() && !denied.allowed && denied.items.is_empty());
        let j = crate::json_to_string(&w).unwrap();
        assert_eq!(crate::json_from_str::<ReadWant>(&j).unwrap(), w);
        let j = crate::json_to_string(&ok).unwrap();
        assert_eq!(crate::json_from_str::<ReadReply>(&j).unwrap(), ok);
    }

    #[test]
    fn signed_bytes_are_domain_separated() {
        let me = Identity::from_seed(&[7; 32]);
        let g = ReadGrant::record(&me, me.key(), ReadScope::SessionBody, true, 1);
        let sig: [u8; 64] = unhex(&g.sig).unwrap().try_into().unwrap();
        assert!(!verify(&me.key(), b"seq-peer/v1/consent\nother", &sig));
        assert_eq!(crate::id::sha256_hex(&[GRANT_DOMAIN]).len(), 64);
    }
}
