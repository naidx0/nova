//! The risk notice (owner decision, Oct 22 2026). Members invited into a chat may prompt the agents that run on the
//! host's machine, on the host's plan, without the host starting each run. In exchange, before a machine hosts a chat,
//! connects one of its agents to a chat, or joins a team workspace, its person acknowledges in plain words that what
//! happens there runs on their own plan and is their responsibility.
//!
//! The acknowledgement is per machine: a small record signed by the machine key over the exact notice text, so a
//! changed notice needs a new acknowledgement and a record cannot be moved to another machine. The app keeps it with
//! its settings through [`ConsentStore`] (it is not a secret) and shows [`RISK_NOTICE`] in onboarding. Without a valid
//! record the gates stay shut: no hosting, no connecting an agent, no team enrollment (fail closed).
//!
//! This is the person's responsibility for their own plan. The network's responsibility is separate and absolute:
//! nobody can use someone else's plan by joining the network (signed roster, `speaks_for`, billing recomputed on every
//! machine, prompts only for agents of the chat you were let into).
use crate::id::{hex, sha256_hex, unhex, verify, Identity, KeyId};
use serde::{Deserialize, Serialize};

/// The text a person acknowledges. Shown verbatim; changing it means a new [`RISK_NOTICE_VERSION`].
pub const RISK_NOTICE: &str =
    "Whatever happens in chats you host runs on your own plan and is your \
responsibility; people you let into your chat can use your agents.";
/// Bumped whenever [`RISK_NOTICE`] changes, so every machine acknowledges the new words.
pub const RISK_NOTICE_VERSION: u32 = 1;
const DOMAIN: &[u8] = b"seq-peer/v1/consent\n";

/// SHA-256 of the notice text, domain separated: what an acknowledgement is bound to.
pub fn notice_hash() -> String {
    sha256_hex(&[b"seq-peer/v1/notice\n", RISK_NOTICE.as_bytes()])
}

/// One machine's acknowledgement of the notice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Consent {
    /// The machine key that signed it (the machine it is valid for).
    pub machine: KeyId,
    pub version: u32,
    /// [`notice_hash`] of the words the person saw.
    pub notice: String,
    /// Unix milliseconds.
    pub at: i64,
    /// 128 hex characters: ed25519 by `machine` over the fields above.
    pub sig: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConsentError {
    /// Nothing was acknowledged on this machine.
    NotGiven,
    /// The record belongs to another machine key.
    OtherMachine,
    /// The record is for an older or different notice: show the current one again.
    OldNotice,
    BadSignature,
    /// The app could not read or keep the record (fails closed like a missing one).
    Store,
}

impl std::fmt::Display for ConsentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ConsentError::NotGiven => "the risk notice has not been acknowledged on this machine",
            ConsentError::OtherMachine => "the acknowledgement belongs to another machine",
            ConsentError::OldNotice => "the risk notice changed: acknowledge it again",
            ConsentError::BadSignature => "the acknowledgement does not verify",
            ConsentError::Store => "the acknowledgement could not be read or kept",
        })
    }
}

fn signed_bytes(machine: &KeyId, version: u32, notice: &str, at: i64) -> Vec<u8> {
    let mut b = DOMAIN.to_vec();
    b.extend_from_slice(format!("{}\n{version}\n{notice}\n{at}", machine.to_hex()).as_bytes());
    b
}

impl Consent {
    /// The person read [`RISK_NOTICE`] and said yes, now, on this machine.
    pub fn acknowledge(id: &Identity, now: i64) -> Consent {
        let (machine, notice) = (id.key(), notice_hash());
        let sig = hex(&id.sign(&signed_bytes(&machine, RISK_NOTICE_VERSION, &notice, now)));
        Consent {
            machine,
            version: RISK_NOTICE_VERSION,
            notice,
            at: now,
            sig,
        }
    }

    /// Valid for `machine` and the current notice.
    pub fn check(&self, machine: &KeyId) -> Result<(), ConsentError> {
        if &self.machine != machine {
            return Err(ConsentError::OtherMachine);
        }
        if self.version != RISK_NOTICE_VERSION || self.notice != notice_hash() {
            return Err(ConsentError::OldNotice);
        }
        let sig: [u8; 64] = unhex(&self.sig)
            .and_then(|v| v.try_into().ok())
            .ok_or(ConsentError::BadSignature)?;
        let msg = signed_bytes(&self.machine, self.version, &self.notice, self.at);
        if verify(&self.machine, &msg, &sig) {
            Ok(())
        } else {
            Err(ConsentError::BadSignature)
        }
    }
}

/// Where the app keeps this machine's acknowledgement (its settings folder). Not a secret, so not the key vault.
pub trait ConsentStore {
    fn load(&self) -> Result<Option<Consent>, String>;
    fn store(&self, c: &Consent) -> Result<(), String>;
}

/// This machine's valid acknowledgement, or why there is none. Fails closed on a store error.
pub fn given(store: &dyn ConsentStore, machine: &KeyId) -> Result<Consent, ConsentError> {
    let c = store
        .load()
        .map_err(|_| ConsentError::Store)?
        .ok_or(ConsentError::NotGiven)?;
    c.check(machine)?;
    Ok(c)
}

/// Record that the person acknowledged the notice on this machine. Fails closed when the store cannot keep it.
pub fn acknowledge(
    store: &dyn ConsentStore,
    id: &Identity,
    now: i64,
) -> Result<Consent, ConsentError> {
    let c = Consent::acknowledge(id, now);
    store.store(&c).map_err(|_| ConsentError::Store)?;
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Mem(RefCell<Option<Consent>>, bool);
    impl ConsentStore for Mem {
        fn load(&self) -> Result<Option<Consent>, String> {
            Ok(self.0.borrow().clone())
        }
        fn store(&self, c: &Consent) -> Result<(), String> {
            if !self.1 {
                return Err("read only".into());
            }
            *self.0.borrow_mut() = Some(c.clone());
            Ok(())
        }
    }

    #[test]
    fn the_notice_says_it_in_plain_words() {
        for must in [
            "your own plan",
            "your responsibility",
            "can use your agents",
        ] {
            assert!(RISK_NOTICE.contains(must), "{must}");
        }
        assert!(!RISK_NOTICE.contains('\u{b7}'));
    }

    #[test]
    fn an_acknowledgement_is_valid_only_for_its_machine_and_the_current_words() {
        let a = Identity::from_seed(&[1; 32]);
        let b = Identity::from_seed(&[2; 32]);
        let c = Consent::acknowledge(&a, 5);
        assert_eq!(c.check(&a.key()), Ok(()));
        assert_eq!(c.check(&b.key()), Err(ConsentError::OtherMachine));
        let mut old = c.clone();
        old.version = 0;
        assert_eq!(old.check(&a.key()), Err(ConsentError::OldNotice));
        let mut other_words = c.clone();
        other_words.notice = sha256_hex(&[b"something else"]);
        assert_eq!(other_words.check(&a.key()), Err(ConsentError::OldNotice));
        let mut later = c.clone();
        later.at = 6;
        assert_eq!(later.check(&a.key()), Err(ConsentError::BadSignature));
        // Moving the record to another machine by rewriting the key breaks the signature.
        let mut moved = c.clone();
        moved.machine = b.key();
        assert_eq!(moved.check(&b.key()), Err(ConsentError::BadSignature));
        let j = crate::json_to_string(&c).unwrap();
        assert_eq!(crate::json_from_str::<Consent>(&j).unwrap(), c);
    }

    #[test]
    fn the_store_keeps_it_and_a_missing_or_unkept_record_fails_closed() {
        let a = Identity::from_seed(&[1; 32]);
        let s = Mem(RefCell::new(None), true);
        assert_eq!(given(&s, &a.key()), Err(ConsentError::NotGiven));
        let c = acknowledge(&s, &a, 9).unwrap();
        assert_eq!(given(&s, &a.key()), Ok(c));
        let ro = Mem(RefCell::new(None), false);
        assert_eq!(acknowledge(&ro, &a, 9), Err(ConsentError::Store));
        assert_eq!(given(&ro, &a.key()), Err(ConsentError::NotGiven));
    }
}
