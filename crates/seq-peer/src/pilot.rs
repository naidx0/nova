//! Wire types for portable remote Pilots and live presence (`docs/formal/RemotePilot.tla`,
//! `docs/plans/NOVA-V2-ENGINEERING-SPEC.md` §3.3).
//!
//! Checkpoint 4 (`seq-shell`) embeds a signed [`PilotEnvelope`] in every remote run request and
//! broadcasts [`PresenceEvent`] heartbeats. Identity fields must never be stripped on the wire.

use serde::{Deserialize, Serialize};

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
    /// Portable UUIDv7 Pilot id (`sequence_core::ids::PilotId` as hyphenated string).
    pub pilot_id: String,
    pub name: String,
    pub instructions: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// Permission mode for this run (`ask`, `auto`, …); rides atomically with the ask.
    pub mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_tools: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub memory_slice: Vec<MemorySliceEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_folder: Option<String>,
}

impl PilotEnvelope {
    /// Refuse a stripped envelope: `pilot_id` must be a non-empty hyphenated id.
    pub fn is_complete(&self) -> bool {
        !self.pilot_id.trim().is_empty() && !self.name.is_empty()
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pilot_envelope_round_trips_and_rejects_stripped_id() {
        let e = PilotEnvelope {
            pilot_id: "01234567-89ab-7cde-8f01-23456789abcd".into(),
            name: "Reviewer".into(),
            instructions: "Be brief.".into(),
            model: "claude".into(),
            effort: Some("high".into()),
            mode: "ask".into(),
            allowed_tools: Some(vec!["bash".into()]),
            skills: vec!["review".into()],
            memory_slice: vec![MemorySliceEntry {
                scope: "project".into(),
                key: "tone".into(),
                body: "direct".into(),
            }],
            work_folder: Some("/tmp/w".into()),
        };
        assert!(e.is_complete());
        let v = serde_json::to_value(&e).unwrap();
        let back: PilotEnvelope = serde_json::from_value(v).unwrap();
        assert_eq!(back, e);
        assert!(!PilotEnvelope {
            pilot_id: String::new(),
            ..e.clone()
        }
        .is_complete());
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
}
