//! The skills belong to the computer on which the project lives.
use crate::{Asked, Desk, Reach, Show};
use nova_model::{
    Act, Body, Get, Got, ItemId, No, RunId, Sent, Skill, SkillId, SkillLink, SkillSource, ThingId, Who, WorkspaceId,
    first_line,
};

/// The engine takes no more messages than this into one skill.
const MOST: usize = 64;

/// One message of a talk that can become part of a skill.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub item: ItemId,
    /// The person said it, and not the agent.
    pub mine: bool,
    pub line: String,
    /// It belongs to the job that was done last.
    pub last: bool,
}

pub(crate) struct Preview {
    link: String,
    choices: Result<Vec<SkillLink>, String>,
}

/// Keep the request while the first answer is on its way, including across a reconnection.
pub(crate) type List = Option<Result<Vec<Skill>, String>>;

const AWAY: &str = "The computer with these skills is away.";

impl Desk {
    /// The computer of this project, while it can be asked about its skills.
    fn with_skills(&self, project: WorkspaceId) -> Option<usize> {
        let (_, h) = self.space(project)?;
        Some(h).filter(|h| self.hosts[*h].reach == Reach::Here && !self.hosts[*h].room())
    }

    /// Whether this program is on the computer of the project. Nobody knows yet: it may be.
    fn has_agent(&self, project: WorkspaceId, name: &str) -> bool {
        let known = self.space(project).and_then(|(_, h)| self.agents_at(h));
        known.is_none_or(|all| all.iter().any(|it| it.name == name && it.version.is_some()))
    }

    pub fn skill_note(&self, project: WorkspaceId, skill: &Skill) -> Option<&'static str> {
        use nova_model::SkillNotice;
        Some(match skill.notice? {
            SkillNotice::Unreadable => "Nova could not read this skill. Check the folder and try again.",
            SkillNotice::Incomplete => "Nova could only read part of this folder.",
            // It is about that one program, so whoever does not have it reads nothing of it.
            SkillNotice::Claude if !self.has_agent(project, "claude") => return None,
            SkillNotice::Claude => "Claude Code finds this skill on its own. This switch applies to the other agents.",
        })
    }
    /// Asked only when the person wants a preview. An old answer must not replace a later choice.
    pub fn ask_skill_links(&mut self, project: WorkspaceId, link: &str) {
        let Some(h) = self.with_skills(project) else { return };
        self.asked.retain(|_, (_, a)| !matches!(a, Asked::SkillLinks(p,_) if *p==project));
        self.skill_links.remove(&project);
        let link = link.trim().to_owned();
        self.ask(h, Asked::SkillLinks(project, link.clone()), Get::SkillLinks { workspace: project, link });
        self.show(Show::Control);
    }

    pub fn skill_links(&self, project: WorkspaceId, link: &str) -> Option<Result<&[SkillLink], &str>> {
        let (_, h) = self.space(project)?;
        if self.hosts[h].reach != Reach::Here {
            return Some(Err(AWAY));
        }
        let preview = self.skill_links.get(&project).filter(|a| a.link == link.trim())?;
        Some(preview.choices.as_deref().map_err(String::as_str))
    }

    pub(crate) fn links_came(&mut self, project: WorkspaceId, link: String, got: Result<Got, No>) {
        let choices = match got {
            Ok(Got::SkillLinks(choices)) => Ok(choices),
            Err(no) => Err(no.words),
            _ => Err("Update Nova on that computer to add a skill.".into()),
        };
        self.skill_links.insert(project, Preview { link, choices });
        self.show(Show::Control);
    }

    pub fn skill_adding(&self, project: WorkspaceId, choice: &SkillLink) -> bool {
        let of = |act: &Act| matches!(act, Act::AddSkill { source: SkillSource::Link(it), .. } if it == choice);
        self.slips.get(&project.0).is_some_and(|slip| slip.acts.iter().any(|it| !it.done && of(&it.act)))
    }

    pub fn add_skill(&mut self, project: WorkspaceId, choice: SkillLink) {
        let choices = self.skill_links.get(&project).and_then(|p| p.choices.as_ref().ok());
        if !choices.is_some_and(|all| all.contains(&choice)) {
            return self.say_note("Look at this skill again before adding it.");
        }
        if !self.skill_adding(project, &choice) {
            self.act(project.0, Act::AddSkill { workspace: project, source: SkillSource::Link(choice) });
            self.show(Show::Control);
        }
    }

    pub fn keep_skill(&mut self, thing: ThingId, items: Vec<ItemId>, name: String, description: String) {
        let Some(workspace) = self.thing(thing).map(|t| t.workspace) else {
            return self.say_note("Open this talk before keeping its steps.");
        };
        let source = SkillSource::Talk { thing, items, name, description };
        self.act(workspace.0, Act::AddSkill { workspace, source });
    }

    /// What of a talk can be kept as a skill, in order: what the person said, and how each turn ended.
    pub fn skill_pieces(&self, thing: ThingId) -> Vec<Piece> {
        let mut all: Vec<(Option<RunId>, Piece)> = vec![];
        for item in self.chat(thing).into_iter().flat_map(|chat| chat.items()) {
            let (text, mine) = match &item.body {
                Body::Said(said) if said.by == Who::Me && said.sent != Sent::Waiting => (&said.text, true),
                Body::Words { text, done: true } => (text, false),
                _ => continue,
            };
            if text.trim().is_empty() {
                continue;
            }
            // What it said on the way there is not the result.
            if !mine && all.last().is_some_and(|(run, last)| !last.mine && *run == item.run) {
                all.pop();
            }
            all.push((item.run, Piece { item: item.id, mine, line: first_line(text).into(), last: false }));
        }
        if let Some(end) = all.iter().rposition(|(_, it)| !it.mine) {
            let from = all[..end].iter().rposition(|(_, it)| !it.mine).map_or(0, |at| at + 1);
            all[from..=end].iter_mut().for_each(|(_, it)| it.last = true);
        }
        all.drain(..all.len().saturating_sub(MOST));
        all.into_iter().map(|(_, it)| it).collect()
    }

    /// The computer was asked to keep something of this talk and has not answered.
    pub fn skill_keeping(&self, thing: ThingId) -> bool {
        let of = |act: &Act| matches!(act, Act::AddSkill { source: SkillSource::Talk { thing: it, .. }, .. } if *it == thing);
        self.slips.values().flat_map(|slip| &slip.acts).any(|it| !it.done && of(&it.act))
    }

    pub(crate) fn refresh_skills(&mut self, project: WorkspaceId) {
        self.asked.retain(|_, (_, a)| !matches!(a,Asked::Skills(id) if *id==project));
        self.skills.remove(&project);
        self.ask_skills(project);
        self.show(Show::Control);
    }

    pub fn ask_skills(&mut self, project: WorkspaceId) {
        let asks = self.asked.values().any(|(_, a)| matches!(a,Asked::Skills(id) if *id==project));
        if let Some(h) = self.with_skills(project).filter(|_| !asks) {
            self.skills.insert(project, None);
            self.ask(h, Asked::Skills(project), Get::Skills(project));
        }
    }

    pub fn skills(&self, project: WorkspaceId) -> Option<Result<&[Skill], &str>> {
        let (_, h) = self.space(project)?;
        if self.hosts[h].reach != Reach::Here {
            return Some(Err(AWAY));
        }
        self.skills.get(&project)?.as_ref().map(|r| r.as_deref().map_err(String::as_str))
    }

    fn switchable(&self, project: WorkspaceId, id: &SkillId) -> bool {
        let all = self.skills(project).and_then(Result::ok);
        all.and_then(|all| all.iter().find(|s| s.id == *id)).is_none_or(Skill::switchable)
    }

    pub fn skill_on(&self, project: WorkspaceId, id: &SkillId) -> bool {
        self.switchable(project, id) && self.space(project).is_some_and(|(w, _)| !w.skills_off.contains(id))
    }

    pub fn switch_skill(&mut self, project: WorkspaceId, skill: SkillId, on: bool) {
        if self.switchable(project, &skill) {
            self.act(project.0, Act::SwitchSkill { workspace: project, skill, on });
        }
    }

    pub(crate) fn skills_came(&mut self, project: WorkspaceId, got: Result<Got, No>) {
        let result = match got {
            Ok(Got::Skills(all)) => Ok(all),
            Err(no) => Err(no.words),
            _ => Err("Update Nova on that computer to see its skills.".into()),
        };
        self.skills.insert(project, Some(result));
        self.show(Show::Control);
    }
}
