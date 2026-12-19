//! Wire types for portable remote Pilots and live presence (`docs/formal/RemotePilot.tla`,
//! `docs/plans/NOVA-V2-ENGINEERING-SPEC.md` §3.3).
//!
//! Remote Pilot runs carry an inline [`SignedPilotEnvelope`] on `Frame::Chat` (device-circle
//! prompts only; refused elsewhere). Signatures cover the exact UTF-8 `body` bytes behind
//! [`PILOT_ENVELOPE_DOMAIN`] using strict ed25519 verification (`crate::id::verify`) before JSON
//! parsing. Identity fields must never be stripped on the wire.

use crate::id::{hex, unhex, verify, Identity, KeyId};
use crate::roster::Roster;
use crate::wire::{has_unicode_tag_chars, MessageKind};
use sequence_core::approval::Mode;
use sequence_core::group::{Envelope, EnvelopeBody};
use sequence_core::ids::is_valid_uuid_v7;
use serde::{Deserialize, Serialize};
use std::fmt;

pub const PILOT_ENVELOPE_V: u32 = 1;
// A v1 runner would ignore work_repo and run in whatever now occupies the folder.
const CHECKOUT_ENVELOPE_V: u32 = 2;
pub const PILOT_ENVELOPE_DOMAIN: &[u8] = b"seq-peer/v1/pilot-envelope\n";
pub const MAX_PILOT_ENVELOPE_BYTES: usize = 64 * 1024;
pub const MAX_INSTRUCTIONS_BYTES: usize = 32 * 1024;
pub const MAX_MEMORY_ENTRIES: usize = 64;
pub const MAX_MEMORY_BODY_BYTES: usize = 4096;
pub const MAX_SKILLS: usize = 32;
pub const MAX_TOOLS: usize = 64;
pub const MAX_NAME_CHARS: usize = 80;
/// The longest asking-thread title an envelope carries (as a device ask's place did).
pub const MAX_TITLE_CHARS: usize = 200;
pub const MAX_PRESENCE_BYTES: usize = 16 * 1024;
pub const MAX_PRESENCE_CAPABILITIES: usize = 64;
pub const MAX_PRESENCE_ACTIVE_RUNS: usize = 64;
pub const MAX_PRESENCE_STEP_CHARS: usize = 160;

/// Why a [`SignedPilotEnvelope`] could not be sealed or verified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PilotEnvelopeError {
    Version(u32),
    TooLarge { len: usize, max: usize },
    WrongSigner,
    BadSignature,
    Malformed(String),
    ChatMismatch,
    MessageMismatch,
    TargetMismatch,
    InvalidPilotId,
    UnexpectedPilotId,
    InvalidField(&'static str),
}

impl fmt::Display for PilotEnvelopeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PilotEnvelopeError::Version(v) => {
                write!(f, "pilot envelope version {v} is not supported")
            }
            PilotEnvelopeError::TooLarge { len, max } => {
                write!(f, "pilot envelope of {len} B is over {max} B")
            }
            PilotEnvelopeError::WrongSigner => {
                f.write_str("pilot envelope signer does not match outer frame signer")
            }
            PilotEnvelopeError::BadSignature => f.write_str("bad pilot envelope signature"),
            PilotEnvelopeError::Malformed(e) => write!(f, "malformed pilot envelope: {e}"),
            PilotEnvelopeError::ChatMismatch => {
                f.write_str("pilot envelope chat_id does not match outer chat")
            }
            PilotEnvelopeError::MessageMismatch => {
                f.write_str("pilot envelope message_id does not match outer message")
            }
            PilotEnvelopeError::TargetMismatch => {
                f.write_str("pilot envelope target_key does not match target machine")
            }
            PilotEnvelopeError::InvalidPilotId => {
                f.write_str("pilot route requires a canonical lowercase RFC 9562 UUIDv7 pilot_id")
            }
            PilotEnvelopeError::UnexpectedPilotId => {
                f.write_str("machine route must not carry a pilot_id")
            }
            PilotEnvelopeError::InvalidField(field) => {
                write!(f, "invalid pilot envelope field: {field}")
            }
        }
    }
}

impl std::error::Error for PilotEnvelopeError {}

/// Signed wrapper around a [`PilotEnvelope`] carried inline on `Frame::Chat`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedPilotEnvelope {
    pub v: u32,
    /// Origin machine's ed25519 KeyId; MUST equal outer `SignedEnvelope.key` and linked device key.
    pub signer: KeyId,
    /// 128 lowercase hex chars: strict ed25519 over `PILOT_ENVELOPE_DOMAIN || body.as_bytes()`.
    pub sig: String,
    /// Exact UTF-8 JSON bytes of [`PilotEnvelope`] (verified before deserialization).
    pub body: String,
}

/// Whether a remote run invokes a named portable Pilot or a bare machine coding route.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PilotRoute {
    /// Named portable Pilot (requires persisted RFC 9562 UUIDv7 `pilot_id`, name, instructions/identity).
    Pilot,
    /// Bare machine-pinned coding route (no stored Teammate; never masquerades as a named Pilot).
    Machine,
    /// Resume an existing coding thread on its owner. Older receivers reject this unknown route.
    Continue,
    /// A distinct route makes older receivers reject a delegate instead of starting it at depth zero.
    DelegateMachine {
        depth: u32,
    },
    DelegatePilot {
        depth: u32,
    },
}

impl PilotRoute {
    pub fn is_pilot(self) -> bool {
        matches!(self, Self::Pilot | Self::DelegatePilot { .. })
    }

    pub fn depth(self) -> u32 {
        match self {
            Self::DelegateMachine { depth } | Self::DelegatePilot { depth } => depth,
            _ => 0,
        }
    }
}

/// One memory note carried inside a [`PilotEnvelope`] (scope/key/body only; no credentials).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemorySliceEntry {
    pub scope: String,
    pub key: String,
    pub body: String,
}

/// Full Pilot identity inlined with a remote run ask so metadata cannot race the prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PilotEnvelope {
    /// Context binding: MUST match outer `Frame::Chat` `env.chat_id` (prevents cross-chat replay).
    pub chat_id: String,
    /// Context binding: MUST match outer `Frame::Chat` `env.id` (prevents message transplant).
    pub message_id: String,
    /// Audience binding: target computer's `KeyId` (prevents forwarding a Mac ask to PC).
    pub target_key: KeyId,
    pub route: PilotRoute,
    /// Canonical lowercase 36-char RFC 9562 UUIDv7 (`sequence_core::ids::is_valid_uuid_v7`).
    /// Required on Pilot routes and absent on all others.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pilot_id: Option<String>,
    /// Display name (1..=80 chars, no control or Unicode tag chars).
    pub name: String,
    /// Pilot system instructions (<= 32 KiB, no Unicode tag chars).
    pub instructions: String,
    /// Provider id (`"claude"`, `"codex"`, `"gemini"`, `"opencode"`, `"cursor"`, `"pi"`). Must be non-empty.
    pub provider: String,
    /// Explicit model id (normalized by `runner::sent_model`, never silently swapped).
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// Atomic typed permission mode (replaces out-of-band `SocialFrame::DeviceAsk::mode`).
    pub mode: Mode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_tools: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    /// Real bounded memory notes populated via `Store::recall_as` (never empty stub bodies; no secrets).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub memory_slice: Vec<MemorySliceEntry>,
    /// Atomic placement (replaces out-of-band `SocialFrame::DeviceAsk::place`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_thread: Option<i64>,
    /// The asking thread's portable id (`Store::sync_uid("thread", id)`): the runner keeps one thread per asking
    /// thread. A frame id ([`crate::social::device_id_ok`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_thread_uid: Option<String>,
    /// The asking thread's title, for the runner's thread of it: one plain line of at most [`MAX_TITLE_CHARS`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_folder: Option<String>,
    /// The repository `work_folder` was reported as there (`host/owner/repo`): the runner refuses the prompt when the
    /// folder is no longer a checkout of it. Only with a `work_folder`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_repo: Option<String>,
}

fn signing_bytes(body: &str) -> Vec<u8> {
    [PILOT_ENVELOPE_DOMAIN, body.as_bytes()].concat()
}

fn clean_single_line(s: &str) -> bool {
    !s.trim().is_empty() && !s.chars().any(char::is_control) && !has_unicode_tag_chars(s)
}

fn is_canonical_lowercase_uuid_v7(s: &str) -> bool {
    is_valid_uuid_v7(s) && !s.bytes().any(|b| b.is_ascii_uppercase())
}

impl PilotEnvelope {
    fn wire_version(&self) -> u32 {
        if self.work_repo.is_some() {
            CHECKOUT_ENVELOPE_V
        } else {
            PILOT_ENVELOPE_V
        }
    }

    /// Validate route, canonical lowercase RFC 9562 UUIDv7 `pilot_id`, required fields, caps, and
    /// absence of Unicode tag / control characters.
    pub fn validate(&self) -> Result<(), PilotEnvelopeError> {
        if !clean_single_line(&self.chat_id) {
            return Err(PilotEnvelopeError::InvalidField("chat_id"));
        }
        if !clean_single_line(&self.message_id) {
            return Err(PilotEnvelopeError::InvalidField("message_id"));
        }
        if let PilotRoute::DelegateMachine { depth } | PilotRoute::DelegatePilot { depth } =
            self.route
        {
            if !(1..=sequence_core::threadtools::MAX_DEPTH as u32).contains(&depth) {
                return Err(PilotEnvelopeError::InvalidField("depth"));
            }
        }
        match self.route {
            PilotRoute::Pilot | PilotRoute::DelegatePilot { .. } => {
                if !self
                    .pilot_id
                    .as_deref()
                    .is_some_and(is_canonical_lowercase_uuid_v7)
                {
                    return Err(PilotEnvelopeError::InvalidPilotId);
                }
            }
            PilotRoute::Machine | PilotRoute::DelegateMachine { .. } | PilotRoute::Continue => {
                if self.route == PilotRoute::Continue
                    && (self.origin_thread_uid.is_none() || self.work_folder.is_some())
                {
                    return Err(PilotEnvelopeError::InvalidField("origin_thread_uid"));
                }
                if self.pilot_id.is_some() {
                    return Err(PilotEnvelopeError::UnexpectedPilotId);
                }
            }
        }
        if !clean_single_line(&self.name) || self.name.chars().count() > MAX_NAME_CHARS {
            return Err(PilotEnvelopeError::InvalidField("name"));
        }
        if self.instructions.len() > MAX_INSTRUCTIONS_BYTES
            || has_unicode_tag_chars(&self.instructions)
        {
            return Err(PilotEnvelopeError::InvalidField("instructions"));
        }
        if !clean_single_line(&self.provider) {
            return Err(PilotEnvelopeError::InvalidField("provider"));
        }
        if !clean_single_line(&self.model) {
            return Err(PilotEnvelopeError::InvalidField("model"));
        }
        if let Some(ref effort) = self.effort {
            if !clean_single_line(effort) {
                return Err(PilotEnvelopeError::InvalidField("effort"));
            }
        }
        if let Some(ref tools) = self.allowed_tools {
            if tools.len() > MAX_TOOLS || !tools.iter().all(|t| clean_single_line(t)) {
                return Err(PilotEnvelopeError::InvalidField("allowed_tools"));
            }
        }
        if self.skills.len() > MAX_SKILLS || !self.skills.iter().all(|s| clean_single_line(s)) {
            return Err(PilotEnvelopeError::InvalidField("skills"));
        }
        if self.memory_slice.len() > MAX_MEMORY_ENTRIES
            || !self.memory_slice.iter().all(|m| {
                clean_single_line(&m.scope)
                    && clean_single_line(&m.key)
                    && !m.body.trim().is_empty()
                    && m.body.len() <= MAX_MEMORY_BODY_BYTES
                    && !has_unicode_tag_chars(&m.body)
            })
        {
            return Err(PilotEnvelopeError::InvalidField("memory_slice"));
        }
        if let Some(ref uid) = self.origin_thread_uid {
            if !crate::social::device_id_ok(uid) {
                return Err(PilotEnvelopeError::InvalidField("origin_thread_uid"));
            }
        }
        if let Some(ref title) = self.origin_title {
            if !clean_single_line(title) || title.chars().count() > MAX_TITLE_CHARS {
                return Err(PilotEnvelopeError::InvalidField("origin_title"));
            }
        }
        if let Some(ref folder) = self.work_folder {
            if !clean_single_line(folder) {
                return Err(PilotEnvelopeError::InvalidField("work_folder"));
            }
        }
        if let Some(ref repo) = self.work_repo {
            if self.work_folder.is_none()
                || !clean_single_line(repo)
                || repo.len() > MAX_TITLE_CHARS
            {
                return Err(PilotEnvelopeError::InvalidField("work_repo"));
            }
        }
        Ok(())
    }
}

impl SignedPilotEnvelope {
    /// Validate and sign a [`PilotEnvelope`] with `id`.
    pub fn seal(id: &Identity, envelope: &PilotEnvelope) -> Result<Self, PilotEnvelopeError> {
        envelope.validate()?;
        let body = crate::json_to_string(envelope)
            .map_err(|e| PilotEnvelopeError::Malformed(e.to_string()))?;
        if body.len() > MAX_PILOT_ENVELOPE_BYTES {
            return Err(PilotEnvelopeError::TooLarge {
                len: body.len(),
                max: MAX_PILOT_ENVELOPE_BYTES,
            });
        }
        let sig = id.sign(&signing_bytes(&body));
        Ok(SignedPilotEnvelope {
            v: envelope.wire_version(),
            signer: id.key(),
            sig: hex(&sig),
            body,
        })
    }

    /// Sign exact UTF-8 JSON bytes within [`MAX_PILOT_ENVELOPE_BYTES`] (for tools and tests).
    pub fn sign_body(id: &Identity, body: String) -> Result<Self, PilotEnvelopeError> {
        if body.len() > MAX_PILOT_ENVELOPE_BYTES {
            return Err(PilotEnvelopeError::TooLarge {
                len: body.len(),
                max: MAX_PILOT_ENVELOPE_BYTES,
            });
        }
        let sig = id.sign(&signing_bytes(&body));
        Ok(SignedPilotEnvelope {
            v: PILOT_ENVELOPE_V,
            signer: id.key(),
            sig: hex(&sig),
            body,
        })
    }

    /// Verify version, size, signer, strict ed25519 signature (before JSON parse), duplicate-key
    /// free JSON, chat/message context binding, and all field bounds.
    pub fn verify_wire(
        &self,
        expected_signer: &KeyId,
        chat_id: &str,
        message_id: &str,
    ) -> Result<PilotEnvelope, PilotEnvelopeError> {
        if !matches!(self.v, PILOT_ENVELOPE_V | CHECKOUT_ENVELOPE_V) {
            return Err(PilotEnvelopeError::Version(self.v));
        }
        if self.body.len() > MAX_PILOT_ENVELOPE_BYTES {
            return Err(PilotEnvelopeError::TooLarge {
                len: self.body.len(),
                max: MAX_PILOT_ENVELOPE_BYTES,
            });
        }
        if &self.signer != expected_signer {
            return Err(PilotEnvelopeError::WrongSigner);
        }
        let sig: [u8; 64] = unhex(&self.sig)
            .and_then(|v| v.try_into().ok())
            .ok_or(PilotEnvelopeError::BadSignature)?;
        if !verify(&self.signer, &signing_bytes(&self.body), &sig) {
            return Err(PilotEnvelopeError::BadSignature);
        }
        let pe: PilotEnvelope = crate::json_from_str(&self.body)
            .map_err(|e| PilotEnvelopeError::Malformed(e.to_string()))?;
        if pe.chat_id != chat_id {
            return Err(PilotEnvelopeError::ChatMismatch);
        }
        if pe.message_id != message_id {
            return Err(PilotEnvelopeError::MessageMismatch);
        }
        pe.validate()?;
        if self.v != pe.wire_version() {
            return Err(PilotEnvelopeError::Version(self.v));
        }
        Ok(pe)
    }

    /// Verify wire integrity plus audience binding (`pe.target_key == expected_target`).
    pub fn verify_for(
        &self,
        expected_signer: &KeyId,
        expected_target: &KeyId,
        chat_id: &str,
        message_id: &str,
    ) -> Result<PilotEnvelope, PilotEnvelopeError> {
        let pe = self.verify_wire(expected_signer, chat_id, message_id)?;
        if &pe.target_key != expected_target {
            return Err(PilotEnvelopeError::TargetMismatch);
        }
        Ok(pe)
    }
}

/// Wire-layer gate shared by `host.rs` and `member.rs`: verifies the signed envelope and ensures
/// it rides on a `MessageKind::Prompt` whose mentioned chat agents all run on `pe.target_key`.
pub fn pilot_envelope_ok(
    roster: &Roster,
    author_key: &KeyId,
    env: &Envelope,
    msg: &MessageKind,
    signed: &SignedPilotEnvelope,
) -> bool {
    if msg != &MessageKind::Prompt {
        return false;
    }
    let EnvelopeBody::Text { mentions, .. } = &env.body else {
        return false;
    };
    let Ok(pe) = signed.verify_wire(author_key, &env.chat_id, &env.id) else {
        return false;
    };
    let Some(target_person) = roster.person_by_key(&pe.target_key) else {
        return false;
    };
    let mut matched = false;
    for m in mentions {
        if roster.agent(m).is_some() {
            if !roster.may_run_here(m, &target_person.id) {
                return false;
            }
            matched = true;
        }
    }
    matched
}

/// Live status of one Pilot run on a device, for presence heartbeats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunPresenceStatus {
    Working,
    NeedsYou,
    Failed,
    Idle,
}

/// One active (or just-finished) Pilot run visible to every linked computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveRunPresence {
    pub pilot_id: String,
    pub room_id: String,
    pub status: RunPresenceStatus,
    /// Current step ticker text, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
}

/// Lightweight presence heartbeat: device capabilities plus every live Pilot run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PresenceEvent {
    /// Portable UUIDv7 device id.
    pub device_id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capabilities: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub active_runs: Vec<LiveRunPresence>,
}

impl PresenceEvent {
    /// Validate device id, capabilities, and active run status entries against wire bounds.
    pub fn validate(&self) -> Result<(), PilotEnvelopeError> {
        if !clean_single_line(&self.device_id) {
            return Err(PilotEnvelopeError::InvalidField("device_id"));
        }
        if self.capabilities.len() > MAX_PRESENCE_CAPABILITIES
            || !self.capabilities.iter().all(|c| clean_single_line(c))
        {
            return Err(PilotEnvelopeError::InvalidField("capabilities"));
        }
        if self.active_runs.len() > MAX_PRESENCE_ACTIVE_RUNS
            || !self.active_runs.iter().all(|r| {
                clean_single_line(&r.pilot_id)
                    && clean_single_line(&r.room_id)
                    && r.step.as_deref().is_none_or(|s| {
                        clean_single_line(s) && s.chars().count() <= MAX_PRESENCE_STEP_CHARS
                    })
            })
        {
            return Err(PilotEnvelopeError::InvalidField("active_runs"));
        }
        Ok(())
    }

    /// Validate and encode this presence heartbeat to bounded UTF-8 JSON wire bytes.
    pub fn encode_wire(&self) -> Result<Vec<u8>, PilotEnvelopeError> {
        self.validate()?;
        let bytes =
            crate::json_to_vec(self).map_err(|e| PilotEnvelopeError::Malformed(e.to_string()))?;
        if bytes.len() > MAX_PRESENCE_BYTES {
            return Err(PilotEnvelopeError::TooLarge {
                len: bytes.len(),
                max: MAX_PRESENCE_BYTES,
            });
        }
        Ok(bytes)
    }

    /// Decode and validate a presence heartbeat from UTF-8 JSON wire bytes (rejects oversized
    /// payloads, duplicate JSON keys, and invalid fields).
    pub fn decode_wire(bytes: &[u8]) -> Result<Self, PilotEnvelopeError> {
        if bytes.len() > MAX_PRESENCE_BYTES {
            return Err(PilotEnvelopeError::TooLarge {
                len: bytes.len(),
                max: MAX_PRESENCE_BYTES,
            });
        }
        let ev: PresenceEvent = crate::json_from_slice(bytes)
            .map_err(|e| PilotEnvelopeError::Malformed(e.to_string()))?;
        ev.validate()?;
        Ok(ev)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PILOT_UUID: &str = "0193a8b2-0000-7000-8000-000000000001";

    fn id(seed: u8) -> Identity {
        Identity::from_seed(&[seed; 32])
    }

    fn sample_pilot(target_key: KeyId) -> PilotEnvelope {
        PilotEnvelope {
            chat_id: "chat-1".into(),
            message_id: "m-1".into(),
            target_key,
            route: PilotRoute::Pilot,
            pilot_id: Some(PILOT_UUID.into()),
            name: "Scout".into(),
            instructions: "Be brief.\nCheck tests.".into(),
            provider: "claude".into(),
            model: "claude-sonnet-4-6".into(),
            effort: Some("high".into()),
            mode: Mode::Auto,
            allowed_tools: Some(vec!["Read".into(), "Bash".into()]),
            skills: vec!["review".into()],
            memory_slice: vec![MemorySliceEntry {
                scope: "project".into(),
                key: "tone".into(),
                body: "direct".into(),
            }],
            origin_thread: Some(42),
            origin_thread_uid: Some("ab12-t1".into()),
            origin_title: Some("Fix the site".into()),
            work_folder: Some("/tmp/nova".into()),
            work_repo: None,
        }
    }

    #[test]
    fn checkout_binding_requires_a_runner_that_checks_the_repository() {
        let (from, to) = (id(1), id(2));
        let mut pe = sample_pilot(to.key());
        let legacy = SignedPilotEnvelope::seal(&from, &pe).unwrap();
        assert_eq!(legacy.v, 1);
        pe.work_repo = Some("git.example.org/team/comet".into());
        let mut signed = SignedPilotEnvelope::seal(&from, &pe).unwrap();
        // Older runners refuse every version except 1 before deserializing the body.
        assert_ne!(signed.v, 1);
        assert_eq!(signed.verify_wire(&from.key(), "chat-1", "m-1"), Ok(pe));
        signed.v = 1;
        assert_eq!(
            signed.verify_wire(&from.key(), "chat-1", "m-1"),
            Err(PilotEnvelopeError::Version(1))
        );
    }

    #[test]
    fn linked_delegate_depth_is_checked_on_the_signed_wire() {
        let (from, to) = (id(1), id(2));
        let mut body = serde_json::to_value(sample_pilot(to.key())).unwrap();
        for (route, pilot) in [
            ("delegate_pilot", Some(PILOT_UUID)),
            ("delegate_machine", None),
        ] {
            body["pilot_id"] = serde_json::json!(pilot);
            for depth in [0, 1, 2, 3] {
                body["route"] = serde_json::json!({(route): {"depth": depth}});
                let signed = SignedPilotEnvelope::sign_body(&from, body.to_string()).unwrap();
                let got = signed.verify_for(&from.key(), &to.key(), "chat-1", "m-1");
                assert_eq!(
                    got.is_ok(),
                    (1..=2).contains(&depth),
                    "{route} depth {depth}"
                );
            }
        }
    }

    #[test]
    fn signed_pilot_envelope_round_trips_for_pilot_and_machine() {
        let mac = id(1);
        let pc = id(2);
        let pe = sample_pilot(pc.key());
        let signed = SignedPilotEnvelope::seal(&mac, &pe).unwrap();
        assert_eq!(signed.v, PILOT_ENVELOPE_V);
        assert_eq!(signed.signer, mac.key());
        assert_eq!(signed.sig.len(), 128);
        let raw = crate::json_to_string(&signed).unwrap();
        let back: SignedPilotEnvelope = crate::json_from_str(&raw).unwrap();
        assert_eq!(back, signed);
        let verified = back
            .verify_for(&mac.key(), &pc.key(), "chat-1", "m-1")
            .unwrap();
        assert_eq!(verified, pe);

        let machine = PilotEnvelope {
            route: PilotRoute::Machine,
            pilot_id: None,
            name: "Home PC".into(),
            instructions: String::new(),
            effort: None,
            allowed_tools: None,
            skills: vec![],
            memory_slice: vec![],
            origin_thread: None,
            origin_thread_uid: None,
            origin_title: None,
            work_folder: None,
            work_repo: None,
            ..pe
        };
        let signed_m = SignedPilotEnvelope::seal(&mac, &machine).unwrap();
        assert!(!signed_m.body.contains("\"pilot_id\""));
        assert_eq!(
            signed_m
                .verify_for(&mac.key(), &pc.key(), "chat-1", "m-1")
                .unwrap(),
            machine
        );
    }

    #[test]
    fn tampered_body_sig_signer_version_or_wrong_domain_is_rejected() {
        let mac = id(1);
        let pc = id(2);
        let eve = id(3);
        let pe = sample_pilot(pc.key());
        let signed = SignedPilotEnvelope::seal(&mac, &pe).unwrap();

        let mut tampered_body = signed.clone();
        tampered_body.body = tampered_body.body.replace("\"auto\"", "\"skip\"");
        assert_eq!(
            tampered_body.verify_for(&mac.key(), &pc.key(), "chat-1", "m-1"),
            Err(PilotEnvelopeError::BadSignature)
        );

        let mut bad_sig = signed.clone();
        let mut bytes = unhex(&bad_sig.sig).unwrap();
        bytes[0] ^= 0x01;
        bad_sig.sig = hex(&bytes);
        assert_eq!(
            bad_sig.verify_for(&mac.key(), &pc.key(), "chat-1", "m-1"),
            Err(PilotEnvelopeError::BadSignature)
        );

        let mut upper_sig = signed.clone();
        upper_sig.sig = upper_sig.sig.to_ascii_uppercase();
        assert_eq!(
            upper_sig.verify_for(&mac.key(), &pc.key(), "chat-1", "m-1"),
            Err(PilotEnvelopeError::BadSignature)
        );

        let mut short_sig = signed.clone();
        short_sig.sig = "00".into();
        assert_eq!(
            short_sig.verify_for(&mac.key(), &pc.key(), "chat-1", "m-1"),
            Err(PilotEnvelopeError::BadSignature)
        );

        let eve_signed = SignedPilotEnvelope::seal(&eve, &pe).unwrap();
        assert_eq!(
            eve_signed.verify_for(&mac.key(), &pc.key(), "chat-1", "m-1"),
            Err(PilotEnvelopeError::WrongSigner)
        );

        let mut swapped_signer = signed.clone();
        swapped_signer.signer = eve.key();
        assert_eq!(
            swapped_signer.verify_for(&eve.key(), &pc.key(), "chat-1", "m-1"),
            Err(PilotEnvelopeError::BadSignature)
        );

        let mut wrong_v = signed.clone();
        wrong_v.v = 2;
        assert_eq!(
            wrong_v.verify_for(&mac.key(), &pc.key(), "chat-1", "m-1"),
            Err(PilotEnvelopeError::Version(2))
        );

        let raw_sig = mac.sign(signed.body.as_bytes());
        let no_domain = SignedPilotEnvelope {
            sig: hex(&raw_sig),
            ..signed.clone()
        };
        assert_eq!(
            no_domain.verify_for(&mac.key(), &pc.key(), "chat-1", "m-1"),
            Err(PilotEnvelopeError::BadSignature)
        );
        let wire_domain_sig =
            mac.sign(&[b"seq-peer/v1/envelope\n", signed.body.as_bytes()].concat());
        let wrong_domain = SignedPilotEnvelope {
            sig: hex(&wire_domain_sig),
            ..signed.clone()
        };
        assert_eq!(
            wrong_domain.verify_for(&mac.key(), &pc.key(), "chat-1", "m-1"),
            Err(PilotEnvelopeError::BadSignature)
        );

        let bad_json_bad_sig = SignedPilotEnvelope {
            v: PILOT_ENVELOPE_V,
            signer: mac.key(),
            sig: "00".repeat(64),
            body: "{not valid json".into(),
        };
        assert_eq!(
            bad_json_bad_sig.verify_for(&mac.key(), &pc.key(), "chat-1", "m-1"),
            Err(PilotEnvelopeError::BadSignature)
        );
    }

    #[test]
    fn duplicate_json_key_in_signed_body_is_rejected() {
        let mac = id(1);
        let pc = id(2);
        let pe = sample_pilot(pc.key());
        let body = crate::json_to_string(&pe).unwrap();
        let dup = body.replacen(
            "\"mode\":\"auto\"",
            "\"mode\":\"auto\",\"mode\":\"skip\"",
            1,
        );
        assert_ne!(dup, body);
        let signed = SignedPilotEnvelope::sign_body(&mac, dup).unwrap();
        assert!(matches!(
            signed.verify_for(&mac.key(), &pc.key(), "chat-1", "m-1"),
            Err(PilotEnvelopeError::Malformed(_))
        ));
    }

    #[test]
    fn cross_chat_replay_message_transplant_and_cross_target_are_rejected() {
        let mac = id(1);
        let pc = id(2);
        let other_pc = id(3);
        let signed = SignedPilotEnvelope::seal(&mac, &sample_pilot(pc.key())).unwrap();

        assert_eq!(
            signed.verify_for(&mac.key(), &pc.key(), "chat-2", "m-1"),
            Err(PilotEnvelopeError::ChatMismatch)
        );
        assert_eq!(
            signed.verify_for(&mac.key(), &pc.key(), "chat-1", "m-2"),
            Err(PilotEnvelopeError::MessageMismatch)
        );
        assert_eq!(
            signed.verify_for(&mac.key(), &other_pc.key(), "chat-1", "m-1"),
            Err(PilotEnvelopeError::TargetMismatch)
        );
    }

    #[test]
    fn stripped_or_invalid_pilot_id_and_machine_with_pilot_id_are_rejected() {
        let mac = id(1);
        let pc = id(2);
        let base = sample_pilot(pc.key());

        let bad_ids = [
            None,
            Some(String::new()),
            Some("   ".into()),
            Some("not-a-uuid".into()),
            Some("0193a8b2-0000-4000-8000-000000000001".into()),
            Some("0193a8b2-0000-7000-c000-000000000001".into()),
            Some("0193A8B2-0000-7000-8000-000000000001".into()),
            Some("0193a8b2000070008000000000000001".into()),
        ];
        for bad in bad_ids {
            let pe = PilotEnvelope {
                pilot_id: bad.clone(),
                ..base.clone()
            };
            assert_eq!(
                SignedPilotEnvelope::seal(&mac, &pe),
                Err(PilotEnvelopeError::InvalidPilotId),
                "seal must reject {bad:?}"
            );
            let raw =
                SignedPilotEnvelope::sign_body(&mac, crate::json_to_string(&pe).unwrap()).unwrap();
            assert_eq!(
                raw.verify_for(&mac.key(), &pc.key(), "chat-1", "m-1"),
                Err(PilotEnvelopeError::InvalidPilotId),
                "verify_for must reject {bad:?}"
            );
        }

        let bad_machine = PilotEnvelope {
            route: PilotRoute::Machine,
            pilot_id: Some(PILOT_UUID.into()),
            ..base
        };
        assert_eq!(
            SignedPilotEnvelope::seal(&mac, &bad_machine),
            Err(PilotEnvelopeError::UnexpectedPilotId)
        );
        let raw_machine =
            SignedPilotEnvelope::sign_body(&mac, crate::json_to_string(&bad_machine).unwrap())
                .unwrap();
        assert_eq!(
            raw_machine.verify_for(&mac.key(), &pc.key(), "chat-1", "m-1"),
            Err(PilotEnvelopeError::UnexpectedPilotId)
        );
    }

    #[test]
    fn field_caps_empty_fields_and_unicode_tag_chars_are_rejected() {
        let mac = id(1);
        let pc = id(2);
        let base = sample_pilot(pc.key());

        let assert_invalid = |pe: PilotEnvelope, field: &'static str| {
            assert_eq!(
                SignedPilotEnvelope::seal(&mac, &pe),
                Err(PilotEnvelopeError::InvalidField(field)),
                "seal should reject {field}"
            );
            let body = crate::json_to_string(&pe).unwrap();
            if body.len() <= MAX_PILOT_ENVELOPE_BYTES {
                let raw = SignedPilotEnvelope::sign_body(&mac, body).unwrap();
                assert_eq!(
                    raw.verify_for(&mac.key(), &pc.key(), "chat-1", "m-1"),
                    Err(PilotEnvelopeError::InvalidField(field)),
                    "verify_for should reject {field}"
                );
            }
        };

        assert_invalid(
            PilotEnvelope {
                name: String::new(),
                ..base.clone()
            },
            "name",
        );
        assert_invalid(
            PilotEnvelope {
                name: "   ".into(),
                ..base.clone()
            },
            "name",
        );
        assert_invalid(
            PilotEnvelope {
                name: "a".repeat(MAX_NAME_CHARS + 1),
                ..base.clone()
            },
            "name",
        );
        assert_invalid(
            PilotEnvelope {
                name: "Scout\nEvil".into(),
                ..base.clone()
            },
            "name",
        );
        assert_invalid(
            PilotEnvelope {
                name: "Scout\u{E0001}".into(),
                ..base.clone()
            },
            "name",
        );
        assert_invalid(
            PilotEnvelope {
                provider: String::new(),
                ..base.clone()
            },
            "provider",
        );
        assert_invalid(
            PilotEnvelope {
                provider: "claude\u{E0001}".into(),
                ..base.clone()
            },
            "provider",
        );
        assert_invalid(
            PilotEnvelope {
                model: String::new(),
                ..base.clone()
            },
            "model",
        );
        assert_invalid(
            PilotEnvelope {
                model: "sonnet\u{E007F}".into(),
                ..base.clone()
            },
            "model",
        );
        assert_invalid(
            PilotEnvelope {
                instructions: "x".repeat(MAX_INSTRUCTIONS_BYTES + 1),
                ..base.clone()
            },
            "instructions",
        );
        assert_invalid(
            PilotEnvelope {
                instructions: "ok\u{E0020}hidden".into(),
                ..base.clone()
            },
            "instructions",
        );
        assert_invalid(
            PilotEnvelope {
                effort: Some("\u{E0001}".into()),
                ..base.clone()
            },
            "effort",
        );
        // A repository names what a folder is: never on its own.
        assert_invalid(
            PilotEnvelope {
                work_folder: None,
                work_repo: Some("github.com/acme/comet".into()),
                ..base.clone()
            },
            "work_repo",
        );
        assert_invalid(
            PilotEnvelope {
                work_folder: Some("/tmp/\u{E0001}".into()),
                work_repo: None,
                ..base.clone()
            },
            "work_folder",
        );
        assert_invalid(
            PilotEnvelope {
                origin_thread_uid: Some("not an id!".into()),
                ..base.clone()
            },
            "origin_thread_uid",
        );
        assert_invalid(
            PilotEnvelope {
                origin_title: Some("two\nlines".into()),
                ..base.clone()
            },
            "origin_title",
        );
        assert_invalid(
            PilotEnvelope {
                origin_title: Some("t".repeat(MAX_TITLE_CHARS + 1)),
                ..base.clone()
            },
            "origin_title",
        );
        assert_invalid(
            PilotEnvelope {
                skills: (0..=MAX_SKILLS).map(|i| format!("s{i}")).collect(),
                ..base.clone()
            },
            "skills",
        );
        assert_invalid(
            PilotEnvelope {
                skills: vec!["ok\u{E0001}".into()],
                ..base.clone()
            },
            "skills",
        );
        assert_invalid(
            PilotEnvelope {
                allowed_tools: Some((0..=MAX_TOOLS).map(|i| format!("t{i}")).collect()),
                ..base.clone()
            },
            "allowed_tools",
        );
        assert_invalid(
            PilotEnvelope {
                allowed_tools: Some(vec!["Read\u{E0001}".into()]),
                ..base.clone()
            },
            "allowed_tools",
        );
        assert_invalid(
            PilotEnvelope {
                memory_slice: (0..=MAX_MEMORY_ENTRIES)
                    .map(|i| MemorySliceEntry {
                        scope: "project".into(),
                        key: format!("k{i}"),
                        body: "v".into(),
                    })
                    .collect(),
                ..base.clone()
            },
            "memory_slice",
        );
        assert_invalid(
            PilotEnvelope {
                memory_slice: vec![MemorySliceEntry {
                    scope: "project".into(),
                    key: "big".into(),
                    body: "x".repeat(MAX_MEMORY_BODY_BYTES + 1),
                }],
                ..base.clone()
            },
            "memory_slice",
        );
        assert_invalid(
            PilotEnvelope {
                memory_slice: vec![MemorySliceEntry {
                    scope: "project".into(),
                    key: "stub".into(),
                    body: "   ".into(),
                }],
                ..base.clone()
            },
            "memory_slice",
        );
        assert_invalid(
            PilotEnvelope {
                memory_slice: vec![MemorySliceEntry {
                    scope: "project".into(),
                    key: "tag".into(),
                    body: "note\u{E0001}".into(),
                }],
                ..base.clone()
            },
            "memory_slice",
        );

        let huge = PilotEnvelope {
            memory_slice: (0..20)
                .map(|i| MemorySliceEntry {
                    scope: "project".into(),
                    key: format!("k{i}"),
                    body: "x".repeat(MAX_MEMORY_BODY_BYTES),
                })
                .collect(),
            ..base
        };
        assert!(matches!(
            SignedPilotEnvelope::seal(&mac, &huge),
            Err(PilotEnvelopeError::TooLarge { .. })
        ));
        let oversized_body = " ".repeat(MAX_PILOT_ENVELOPE_BYTES + 1);
        let oversized_sig = mac.sign(&signing_bytes(&oversized_body));
        let oversized = SignedPilotEnvelope {
            v: PILOT_ENVELOPE_V,
            signer: mac.key(),
            sig: hex(&oversized_sig),
            body: oversized_body,
        };
        assert!(matches!(
            oversized.verify_for(&mac.key(), &pc.key(), "chat-1", "m-1"),
            Err(PilotEnvelopeError::TooLarge { .. })
        ));
    }

    #[test]
    fn presence_event_round_trips() {
        let p = PresenceEvent {
            device_id: "01234567-89ab-7cde-8f01-23456789abce".into(),
            capabilities: vec!["claude".into(), "ram:8192".into()],
            active_runs: vec![LiveRunPresence {
                pilot_id: "01234567-89ab-7cde-8f01-23456789abcd".into(),
                room_id: "01234567-89ab-7cde-8f01-23456789abcf".into(),
                status: RunPresenceStatus::NeedsYou,
                step: Some("awaiting approval".into()),
            }],
        };
        let raw = crate::json_to_string(&p).unwrap();
        let back: PresenceEvent = crate::json_from_str(&raw).unwrap();
        assert_eq!(back, p);
        assert_eq!(back.active_runs[0].status, RunPresenceStatus::NeedsYou);
    }

    #[test]
    fn presence_event_wire_encode_decode_round_trips_and_rejects_bad_input() {
        let ev = PresenceEvent {
            device_id: "01234567-89ab-7cde-8f01-23456789abce".into(),
            capabilities: vec![
                "claude".into(),
                "codex".into(),
                "os:windows".into(),
                "ram:32768".into(),
            ],
            active_runs: vec![
                LiveRunPresence {
                    pilot_id: "01234567-89ab-7cde-8f01-23456789abcd".into(),
                    room_id: "01234567-89ab-7cde-8f01-23456789abcf".into(),
                    status: RunPresenceStatus::Working,
                    step: Some("running tests".into()),
                },
                LiveRunPresence {
                    pilot_id: "01234567-89ab-7cde-8f01-23456789ab01".into(),
                    room_id: "01234567-89ab-7cde-8f01-23456789ab02".into(),
                    status: RunPresenceStatus::Idle,
                    step: None,
                },
            ],
        };
        let wire = ev.encode_wire().unwrap();
        let decoded = PresenceEvent::decode_wire(&wire).unwrap();
        assert_eq!(decoded, ev);

        // Rejects empty device_id, control chars, Unicode tags, oversized payloads, and duplicate JSON keys.
        let bad_dev = PresenceEvent {
            device_id: "  ".into(),
            ..ev.clone()
        };
        assert_eq!(
            bad_dev.encode_wire(),
            Err(PilotEnvelopeError::InvalidField("device_id"))
        );

        let bad_cap = PresenceEvent {
            capabilities: vec!["claude\u{E0001}".into()],
            ..ev.clone()
        };
        assert_eq!(
            bad_cap.encode_wire(),
            Err(PilotEnvelopeError::InvalidField("capabilities"))
        );

        let bad_step = PresenceEvent {
            active_runs: vec![LiveRunPresence {
                pilot_id: "p1".into(),
                room_id: "r1".into(),
                status: RunPresenceStatus::Failed,
                step: Some("line1\nline2".into()),
            }],
            ..ev.clone()
        };
        assert_eq!(
            bad_step.encode_wire(),
            Err(PilotEnvelopeError::InvalidField("active_runs"))
        );

        let oversized = vec![b' '; MAX_PRESENCE_BYTES + 1];
        assert!(matches!(
            PresenceEvent::decode_wire(&oversized),
            Err(PilotEnvelopeError::TooLarge { .. })
        ));

        let dup_json = br#"{"device_id":"d1","device_id":"d2"}"#;
        assert!(matches!(
            PresenceEvent::decode_wire(dup_json),
            Err(PilotEnvelopeError::Malformed(_))
        ));
    }

    #[test]
    fn a_pilot_run_presence_crosses_the_in_memory_transport() {
        use crate::transport::{MemHub, Received, Route, Transport};
        let hub = MemHub::new(8);
        let home = Identity::from_seed(&[1; 32]);
        let laptop = Identity::from_seed(&[2; 32]);
        let mut from = hub.connect(home.key());
        let mut to = hub.connect(laptop.key());
        let ev = PresenceEvent {
            device_id: home.key().to_hex(),
            capabilities: vec!["claude".into()],
            active_runs: vec![LiveRunPresence {
                pilot_id: PILOT_UUID.into(),
                room_id: "0193a8b2-0000-7000-8000-000000000002".into(),
                status: RunPresenceStatus::Working,
                step: Some("reading the diff".into()),
            }],
        };
        from.send(&Route::Peer(laptop.key()), ev.encode_wire().unwrap())
            .unwrap();
        let mut heard = None;
        while let Some(got) = to.try_recv() {
            if let Received::Frame { bytes, .. } = got {
                heard = Some(PresenceEvent::decode_wire(&bytes).unwrap());
            }
        }
        let heard = heard.expect("the other machine received the heartbeat");
        assert_eq!(heard.active_runs.len(), 1);
        assert_eq!(heard.active_runs[0].pilot_id, PILOT_UUID);
        assert_eq!(heard.active_runs[0].status, RunPresenceStatus::Working);
        assert_eq!(
            heard.active_runs[0].step.as_deref(),
            Some("reading the diff")
        );
    }
}
