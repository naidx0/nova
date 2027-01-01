//! A skill's folder identifies it even if two skills have the same name.
use crate::{ItemId, Ms, SkillGoneId, ThingId, Workspace};
use serde::{Deserialize, Serialize};

/// Path below .agents/skills, with forward slashes. The host keeps absolute paths to itself.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillId {
    Home(String),
    Project(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skill {
    pub id: SkillId,
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<SkillNotice>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillNotice {
    Unreadable,
    Incomplete,
    /// Claude Code finds this exact skill file itself.
    Claude,
}

impl Skill {
    pub fn switchable(&self) -> bool {
        !matches!(self.notice, Some(SkillNotice::Unreadable | SkillNotice::Incomplete))
    }
}

/// Beside `Skill`, so that who knows nothing of it reads the same list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillWays {
    pub goes: Vec<(SkillId, SkillGoes)>,
    /// The last one first.
    pub gone: Vec<SkillGone>,
    /// What else there is to know of each. An older computer says nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub facts: Vec<(SkillId, crate::SkillFacts)>,
    /// Since when their uses are counted there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counts: Option<Ms>,
}

/// Whether the person can take it away.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillGoes {
    Alone,
    /// The same, and it is in the git of its project.
    Shared,
    /// It cannot go. Why, in one line for the person.
    Stays(String),
}

/// One that was taken away and can come back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillGone {
    pub id: SkillGoneId,
    pub skill: SkillId,
    pub name: String,
    pub until: Ms,
}

/// Skills that lie where one agent keeps its own, so that the others do not have them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnSkills {
    pub skills: Vec<OwnSkill>,
    /// Those that were to come and did not, each with why, in one line for the person.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stays: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnSkill {
    /// Its folder there.
    pub key: String,
    pub agents: Vec<String>,
    pub name: String,
    pub description: String,
}

/// What the person saw before adding one folder. The tree id pins its contents even if the branch moves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillLink {
    pub repo: String,
    pub folder: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub commit: String,
    pub tree: String,
    pub name: String,
    pub description: String,
    pub files: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillSource {
    Link(SkillLink),
    /// Only the messages the person chose. Their text stays on the computer that owns the talk.
    Talk {
        thing: ThingId,
        items: Vec<ItemId>,
        name: String,
        description: String,
    },
}

impl Workspace {
    /// Both the saved row and the window waiting for its receipt take the same step.
    pub fn switch_skill(&mut self, skill: &SkillId, on: bool) -> bool {
        match self.skills_off.iter().position(|it| it == skill) {
            Some(at) if on => {
                self.skills_off.remove(at);
            }
            None if !on => self.skills_off.push(skill.clone()),
            _ => return false,
        }
        true
    }
}
