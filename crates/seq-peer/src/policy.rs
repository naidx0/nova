//! Inbound policy: what a machine does with a peer's request before any agent sees it.
//!
//! Owner decision (Oct 22 2026): invited members may prompt the agents that run on this machine without the owner
//! starting each run (`prompts: allow` is the default). The gate in front of it is the risk notice
//! ([`crate::consent`]): a machine without a valid acknowledgement cannot host a chat or connect an agent at all, and
//! holds every prompt from others for its own agents. `hold` and `refuse` stay available, for everyone or per member.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Inbound {
    Allow,
    Hold,
    Refuse,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Policy {
    /// A key that is not in the roster. `allow` is read as `hold`: an unknown key can ask to join, never prompt.
    pub unknown_peers: Inbound,
    /// Another member's message that @-mentions an agent running on this machine (on this machine's plan).
    /// Default `allow` (the person acknowledged the risk notice before hosting or connecting the agent).
    pub prompts: Inbound,
    /// Per member id overrides of `prompts` and `guests`.
    #[serde(default)]
    pub per_member: BTreeMap<String, Inbound>,
    /// A link guest's prompt: someone in the chat who is neither a friend nor a teammate of this machine's person
    /// (Max, Nov 24 2026: trusted people prompt at once, a guest's prompt waits for the owner). Default `hold`.
    #[serde(default = "hold")]
    pub guests: Inbound,
}

fn hold() -> Inbound {
    Inbound::Hold
}

impl Default for Policy {
    fn default() -> Policy {
        Policy {
            unknown_peers: Inbound::Hold,
            prompts: Inbound::Allow,
            per_member: BTreeMap::new(),
            guests: Inbound::Hold,
        }
    }
}

impl Policy {
    /// Members' prompts run at once (the default; kept as a name for tests and callers that want to say so).
    pub fn allow_prompts() -> Policy {
        Policy::default()
    }

    /// Every member's prompt waits until the owner starts it.
    pub fn hold_prompts() -> Policy {
        Policy {
            prompts: Inbound::Hold,
            ..Policy::default()
        }
    }

    pub fn for_unknown(&self) -> Inbound {
        match self.unknown_peers {
            Inbound::Allow | Inbound::Hold => Inbound::Hold,
            Inbound::Refuse => Inbound::Refuse,
        }
    }

    pub fn for_prompt(&self, member: &str) -> Inbound {
        *self.per_member.get(member).unwrap_or(&self.prompts)
    }

    /// A person's prompt by trust: their override, else `prompts` when trusted, `guests` when not.
    pub fn for_person(&self, member: &str, trusted: bool) -> Inbound {
        let tier = if trusted { self.prompts } else { self.guests };
        *self.per_member.get(member).unwrap_or(&tier)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompts_are_allowed_by_default_and_unknown_peers_can_never_be_allowed() {
        // Owner decision Oct 22 2026: allow is the default for members' prompts (it was hold before).
        let p = Policy::default();
        assert_eq!(p.for_unknown(), Inbound::Hold);
        assert_eq!(p.for_prompt("ana"), Inbound::Allow);
        assert_eq!(Policy::hold_prompts().for_prompt("ana"), Inbound::Hold);
        let open = Policy {
            unknown_peers: Inbound::Allow,
            ..Policy::default()
        };
        assert_eq!(open.for_unknown(), Inbound::Hold);
        let shut = Policy {
            unknown_peers: Inbound::Refuse,
            ..Policy::default()
        };
        assert_eq!(shut.for_unknown(), Inbound::Refuse);
    }

    #[test]
    fn a_per_member_override_wins() {
        let mut p = Policy::hold_prompts();
        p.per_member.insert("ana".into(), Inbound::Allow);
        p.per_member.insert("bo".into(), Inbound::Refuse);
        assert_eq!(p.for_prompt("ana"), Inbound::Allow);
        assert_eq!(p.for_prompt("bo"), Inbound::Refuse);
        assert_eq!(p.for_prompt("cy"), Inbound::Hold);
        assert_eq!(Policy::allow_prompts().for_prompt("cy"), Inbound::Allow);
    }

    #[test]
    fn a_guest_is_held_by_default_and_an_override_wins_over_the_tier() {
        let mut p = Policy::default();
        assert_eq!(
            p.for_person("ana", true),
            Inbound::Allow,
            "a trusted person runs at once"
        );
        assert_eq!(
            p.for_person("eve", false),
            Inbound::Hold,
            "a link guest waits for the owner"
        );
        p.per_member.insert("eve".into(), Inbound::Allow);
        p.per_member.insert("ana".into(), Inbound::Hold);
        assert_eq!(
            (p.for_person("eve", false), p.for_person("ana", true)),
            (Inbound::Allow, Inbound::Hold)
        );
        // A policy saved before `guests` existed reads as hold.
        let old: Policy =
            serde_json::from_str(r#"{"unknown_peers":"hold","prompts":"allow"}"#).unwrap();
        assert_eq!(old.guests, Inbound::Hold);
    }
}
