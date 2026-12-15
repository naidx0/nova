//! Peer group chats for Sequence: local first, no cloud.
//!
//! A chat is started by one person (the owner) and runs on the owner's machine (the host). Members on other
//! machines send signed frames to the host over a [`transport::Transport`]; the host checks, orders, logs and fans
//! them out. A member's @-mention of the owner's agent becomes a framed peer prompt that runs on the owner's machine
//! and plan; a member's own agents run on that member's machine and plan. Compute never moves, credentials never
//! move, and who pays is recomputed by every machine from the roster (`sequence_core::group::billing_owner`).
//!
//! No Tauri, no files, no network unless a transport feature is on. The plan is `docs/PEER-CHATS-PLAN.md`.
pub mod approvals;
pub mod blob;
#[cfg(test)]
mod blob_store;
pub mod board;
pub mod circle;
pub mod code;
pub mod codes;
pub mod consent;
pub mod devblob;
pub mod env;
pub mod guard;
pub mod history;
pub mod host;
pub mod id;
#[cfg(feature = "iroh")]
pub mod iroh;
#[cfg(feature = "local-relay-ca")]
pub mod local_relay_ca;
pub mod mailbox;
pub mod member;
pub mod pilot;
pub mod policy;
#[cfg(feature = "iroh")]
pub mod portmap;
pub mod prompt;
pub mod provider;
pub mod qr;
pub mod queue;
pub mod read;
pub mod recovery;
pub mod roster;
pub mod seal;
pub mod sealbox;
pub mod social;
pub mod stream;
pub mod team;
pub mod transport;
pub mod tunnel;
pub mod wire;
pub mod workspace;
#[cfg(feature = "ws")]
pub mod ws;
pub mod ws_invite;

pub use consent::{Consent, ConsentError, RISK_NOTICE};
pub use host::{ChatSpec, HostEvent, HostSession, HostState, OpenError};
pub use id::{sas_code_for_keys, Identity, KeyId};
pub use member::{Ended, MemberEvent, MemberSession};
pub use pilot::{
    LiveRunPresence, MemorySliceEntry, PilotEnvelope, PilotEnvelopeError, PilotRoute,
    PresenceEvent, RunPresenceStatus, SignedPilotEnvelope,
};
pub use policy::{Inbound, Policy};
pub use prompt::{PeerPrompt, PromptSink, RunSettings};
pub use provider::RemoteAgentProvider;
pub use queue::{OutboundQueue, QueueError, DEFAULT_CAPACITY as OUTBOX_DEFAULT_CAPACITY};
pub use roster::{Access, Change, Denied, MemberOp, Role, Roster};
pub use seal::Sealed;
pub use team::{Team, TeamLog, TeamOp, TeamRole};
pub use transport::{MemHub, Transport};
pub use wire::{Frame, MessageKind, Receipt, ReceiptState, Refusal, SignedEnvelope};

// serde_json instantiates each `Deserialize` impl once per deserializer type. Parsing every
// input through `serde_json::Value` keeps one copy per type: the same impl the many `from_value`
// callsites already link (the app binary's 17 MiB cap).
#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_string<T: serde::Serialize + ?Sized>(t: &T) -> serde_json::Result<String> {
    serde_json::to_string(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_vec<T: serde::Serialize + ?Sized>(t: &T) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_vec_pretty<T: serde::Serialize + ?Sized>(
    t: &T,
) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec_pretty(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_string_pretty<T: serde::Serialize + ?Sized>(
    t: &T,
) -> serde_json::Result<String> {
    serde_json::to_string_pretty(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_from_slice<T: serde::de::DeserializeOwned>(b: &[u8]) -> serde_json::Result<T> {
    // Everything this crate parses is wire or signed: an object that names a key twice is refused at any
    // depth, so no two verifiers can disagree on which value was signed (the `Value` route alone keeps the last).
    let mut d = serde_json::Deserializer::from_slice(b);
    if serde::de::DeserializeSeed::deserialize(Repeats, &mut d)? {
        return Err(serde::de::Error::custom("a JSON object names a key twice"));
    }
    serde_json::from_value(serde_json::from_slice(b)?)
}

/// Whether any object in a JSON value, at any depth, names a key twice. One non-generic visitor (the app's size cap).
struct Repeats;

impl<'de> serde::de::DeserializeSeed<'de> for Repeats {
    type Value = bool;
    fn deserialize<D: serde::Deserializer<'de>>(self, d: D) -> Result<bool, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> serde::de::Visitor<'de> for Repeats {
    type Value = bool;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("JSON")
    }
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut m: A) -> Result<bool, A::Error> {
        let (mut keys, mut repeats) = (std::collections::HashSet::new(), false);
        while let Some(k) = m.next_key::<String>()? {
            repeats |= m.next_value_seed(Repeats)?;
            repeats |= !keys.insert(k);
        }
        Ok(repeats)
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut s: A) -> Result<bool, A::Error> {
        let mut repeats = false;
        while let Some(r) = s.next_element_seed(Repeats)? {
            repeats |= r;
        }
        Ok(repeats)
    }
    fn visit_str<E: serde::de::Error>(self, _: &str) -> Result<bool, E> {
        Ok(false)
    }
    fn visit_f64<E: serde::de::Error>(self, _: f64) -> Result<bool, E> {
        Ok(false)
    }
    fn visit_i64<E: serde::de::Error>(self, _: i64) -> Result<bool, E> {
        Ok(false)
    }
    fn visit_u64<E: serde::de::Error>(self, _: u64) -> Result<bool, E> {
        Ok(false)
    }
    fn visit_bool<E: serde::de::Error>(self, _: bool) -> Result<bool, E> {
        Ok(false)
    }
    fn visit_unit<E: serde::de::Error>(self) -> Result<bool, E> {
        Ok(false)
    }
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_from_str<T: serde::de::DeserializeOwned>(s: &str) -> serde_json::Result<T> {
    json_from_slice(s.as_bytes())
}

/// Whether this build trusts a run's own relay root (the `local-relay-ca` feature): only a debug build. A shipped binary asserts
/// it is off.
pub const LOCAL_RELAY_CA: bool = cfg!(feature = "local-relay-ca");

/// A peer's person id as a computer keeps it: "me" is a store's word for its own person, so a peer's id that reads
/// as it (any case, any spaces around it) is "me-2". Every path that stores a peer's id goes through this.
pub fn peer_person_id(id: &str) -> String {
    if id.trim().eq_ignore_ascii_case("me") {
        "me-2".into()
    } else {
        id.to_string()
    }
}
