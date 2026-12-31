//! What an engine counts of the skills and services that agents use on its computer. It stays there, and only a window of the
//! owner may ask.
use crate::{Ms, ServerId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimesUsed {
    pub times: u32,
    pub last: Ms,
    /// The agent that used it last, without the account. Empty: one on another computer, which does not say.
    pub agent: String,
}

/// For the services of one computer. One that is not in it was not used since then.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerUses {
    /// Since when this engine counts.
    pub since: Ms,
    pub uses: Vec<(ServerId, TimesUsed)>,
}

/// Beside what a skill says of itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillFacts {
    /// Since when its folder is here. Nothing: the system does not say.
    pub here: Option<Ms>,
    /// All the files in it. There can be more when `more` says so.
    pub files: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub more: bool,
    /// What lies in it at the top beside its `SKILL.md`, by name. A folder ends with a slash.
    pub has: Vec<String>,
    /// So many words every session gets of it, and so many an agent reads once it takes it.
    pub adds: u32,
    pub reads: u32,
    /// Nothing: not used since `SkillWays::counts`.
    pub uses: Option<TimesUsed>,
}
