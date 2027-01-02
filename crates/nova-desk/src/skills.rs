//! The skills belong to the computer on which the project lives.
use crate::{Asked, Desk, Reach, Show};
use nova_model::{
    Act, Body, Get, Got, ItemId, No, RunId, Sent, Skill, SkillGoes, SkillGone, SkillGoneId, SkillId, SkillLink,
    SkillSource, ThingId, Who, WorkspaceId, first_line, plain_line,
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

/// How far it is with one that the person took away here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Is {
    Going,
    Gone,
    /// Also when it is back and the list does not have it yet.
    Coming,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Went {
    pub id: SkillGoneId,
    pub project: WorkspaceId,
    pub skill: SkillId,
    pub name: String,
    pub is: Is,
    /// Its computer said that it is there again.
    back: bool,
}

pub(crate) struct Preview {
    link: String,
    choices: Result<Vec<SkillLink>, String>,
}

/// Keep the request while the first answer is on its way, including across a reconnection.
pub(crate) type List = Option<Result<Vec<Skill>, String>>;

const AWAY: &str = "That computer is offline";
const SILENT: &str = "That computer isn't responding";

impl Desk {
    fn no_skills(&self, h: usize) -> Option<&'static str> {
        self.away(h).then(|| if self.hosts[h].trouble == crate::words::SILENT { SILENT } else { AWAY })
    }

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
            SkillNotice::Unreadable => "Nova can't read it",
            SkillNotice::Incomplete => "Only partly loaded",
            // It is about that one program, so whoever does not have it reads nothing of it.
            SkillNotice::Claude if !self.has_agent(project, "claude") => return None,
            SkillNotice::Claude => "Always available in Claude Code",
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
        if let Some(says) = self.no_skills(h) {
            return Some(Err(says));
        }
        let preview = self.skill_links.get(&project).filter(|a| a.link == link.trim())?;
        Some(preview.choices.as_deref().map_err(String::as_str))
    }

    pub(crate) fn links_came(&mut self, project: WorkspaceId, link: String, got: Result<Got, No>) {
        let choices = match got {
            Ok(Got::SkillLinks(choices)) => Ok(choices),
            Err(no) => Err(no.words),
            _ => Err("Update Nova there first".into()),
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
            return self.say_note("Reload it first");
        }
        if !self.skill_adding(project, &choice) {
            self.act(project.0, Act::AddSkill { workspace: project, source: SkillSource::Link(choice) });
            self.show(Show::Control);
        }
    }

    pub fn keep_skill(&mut self, thing: ThingId, items: Vec<ItemId>, name: String, description: String) {
        let Some(workspace) = self.thing(thing).map(|t| t.workspace) else {
            return self.say_note("Open this session first");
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
            all.push((
                item.run,
                Piece {
                    item: item.id,
                    mine,
                    line: if mine { first_line(text).into() } else { plain_line(text) },
                    last: false,
                },
            ));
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

    /// While the line to its computer does not stand it is only noted, and asked for once it does, like all that are known.
    pub fn ask_skills(&mut self, project: WorkspaceId) {
        let asks = self.asked.values().any(|(_, a)| matches!(a,Asked::Skills(id) if *id==project));
        let Some(h) = self.with_skills(project) else {
            self.skills.entry(project).or_insert(None);
            return;
        };
        if !asks {
            self.skills.insert(project, None);
            self.ask(h, Asked::Skills(project), Get::Skills(project));
            self.asked.retain(|_, (_, a)| !matches!(a, Asked::SkillWays(id) if *id == project));
            self.ask(h, Asked::SkillWays(project), Get::SkillWays(project));
        }
    }

    /// An older computer does not know the question. Then nothing is offered there.
    pub(crate) fn skill_ways_came(&mut self, project: WorkspaceId, got: Result<Got, No>) {
        match got {
            Ok(Got::SkillWays(ways)) => _ = self.skill_ways.insert(project, ways),
            _ => _ = self.skill_ways.remove(&project),
        }
        self.show(Show::Control);
    }

    /// Whether the person can take it away. Nothing: nobody said so yet, or its computer cannot do it.
    pub fn skill_goes(&self, project: WorkspaceId, id: &SkillId) -> Option<&SkillGoes> {
        self.with_skills(project)?;
        self.skill_ways.get(&project)?.goes.iter().find(|it| it.0 == *id).map(|it| &it.1)
    }

    /// What its computer knows of it beside that. Nothing: nobody said so yet, or that Nova is older.
    pub fn skill_facts(&self, project: WorkspaceId, id: &SkillId) -> Option<&nova_model::SkillFacts> {
        self.skills_facts(project).iter().find(|it| it.0 == *id).map(|it| &it.1)
    }

    /// The same of all that are there.
    pub fn skills_facts(&self, project: WorkspaceId) -> &[(SkillId, nova_model::SkillFacts)] {
        let ways = self.with_skills(project).and_then(|_| self.skill_ways.get(&project));
        ways.map_or(&[], |it| &it.facts)
    }

    /// Which skills lie only where one agent keeps its own, on the computer the person sits at. It looks anew each time.
    pub fn ask_own_skills(&mut self) {
        self.asks_own_skills(vec![]);
    }

    /// Those come to all agents. What cannot come says why in `own_skills`.
    pub fn bring_own_skills(&mut self) {
        let all = self.own_skills().into_iter().flat_map(|own| own.skills.iter().map(|it| it.key.clone())).collect();
        self.asks_own_skills(all);
    }

    fn asks_own_skills(&mut self, bring: Vec<String>) {
        let Some(h) = crate::connected::here(self).filter(|h| self.hosts[*h].reach == Reach::Here) else { return };
        if !self.brings_own_skills() {
            self.asked.retain(|_, (at, it)| *at != h || !matches!(it, Asked::OwnSkills(_)));
            self.ask(h, Asked::OwnSkills(!bring.is_empty()), Get::OwnSkills(bring));
            self.show(Show::Control);
        }
    }

    /// The first look has nothing to say of an older Nova. What was known stays when they could not come.
    pub(crate) fn own_skills_came(&mut self, h: usize, comes: bool, got: Result<Got, No>) {
        match got {
            Ok(Got::OwnSkills(own)) => self.hosts[h].own_skills = Some(own),
            _ if !comes => self.hosts[h].own_skills = None,
            _ => {}
        }
        self.show(Show::Control);
    }

    pub fn own_skills(&self) -> Option<&nova_model::OwnSkills> {
        self.hosts[crate::connected::here(self)?].own_skills.as_ref()
    }

    pub fn brings_own_skills(&self) -> bool {
        self.asked.values().any(|(_, it)| matches!(it, Asked::OwnSkills(true)))
    }

    /// Since when uses are counted there.
    pub fn skill_counts(&self, project: WorkspaceId) -> Option<nova_model::Ms> {
        self.with_skills(project)?;
        self.skill_ways.get(&project)?.counts
    }

    /// What was taken away there and can still come back, the last one first.
    pub fn skills_gone(&self, project: WorkspaceId) -> &[SkillGone] {
        let ways = self.with_skills(project).and_then(|_| self.skill_ways.get(&project));
        ways.map_or(&[], |it| &it.gone)
    }

    pub fn skills_went(&self) -> &[Went] {
        &self.skills_went
    }

    pub fn remove_skill(&mut self, project: WorkspaceId, skill: &Skill) {
        let goes = matches!(self.skill_goes(project, &skill.id), Some(SkillGoes::Alone | SkillGoes::Shared));
        let same = |it: &Went| it.is == Is::Going && it.project == project && it.skill == skill.id;
        if !goes || self.skills_went.iter().any(same) {
            return;
        }
        if let Some(h) = self.host_of(project.0) {
            self.takes_skill(h, project, skill.id.clone(), skill.name.clone(), None);
        }
    }

    /// `is`: only as long as it is still the one that came with this stamp.
    pub(crate) fn takes_skill(
        &mut self,
        h: usize,
        project: WorkspaceId,
        skill: SkillId,
        name: String,
        is: Option<uuid::Uuid>,
    ) -> SkillGoneId {
        let id = SkillGoneId::new();
        self.skills_went.push(Went { id, project, skill: skill.clone(), name, is: Is::Going, back: false });
        self.act_on(h, project.0, Act::RemoveSkill { id, workspace: project, skill, is });
        self.show(Show::Control);
        id
    }

    /// One that went from here, or one of `skills_gone`.
    pub fn bring_skill(&mut self, project: WorkspaceId, id: SkillGoneId) {
        match self.skills_went.iter_mut().find(|it| it.id == id) {
            Some(it) if it.is != Is::Gone => return,
            Some(it) => it.is = Is::Coming,
            None => {
                let Some(it) = self.skills_gone(project).iter().find(|it| it.id == id) else { return };
                let (skill, name) = (it.skill.clone(), it.name.clone());
                self.skills_went.push(Went { id, project, skill, name, is: Is::Coming, back: false });
            }
        }
        self.act(project.0, Act::BringSkill { id, workspace: project });
        self.show(Show::Control);
    }

    /// Its computer did it, or said why not.
    pub(crate) fn skill_moved(&mut self, id: SkillGoneId, back: bool, done: bool) {
        if !back {
            self.carry_put_aside(id, done);
        }
        let Some(at) = self.skills_went.iter().position(|it| it.id == id) else { return };
        match (back, done) {
            (false, false) => _ = self.skills_went.remove(at),
            (true, false) => self.skills_went[at].is = Is::Gone,
            (false, true) => {
                self.skills_went[at].is = Is::Gone;
                // Until the new lists are here, no project of that computer shows it any more.
                let Went { project, skill, .. } = self.skills_went[at].clone();
                let home = matches!(skill, SkillId::Home(_));
                let of = self.host_of(project.0);
                let mut lists = std::mem::take(&mut self.skills);
                for (it, list) in &mut lists {
                    if (*it == project || home && self.host_of(it.0) == of)
                        && let Some(Ok(all)) = list
                    {
                        all.retain(|it| it.id != skill);
                    }
                }
                self.skills = lists;
            }
            (true, true) => {
                self.skills_went[at].back = true;
                self.skill_ways.values_mut().for_each(|it| it.gone.retain(|it| it.id != id));
            }
        }
    }

    pub fn skills(&self, project: WorkspaceId) -> Option<Result<&[Skill], &str>> {
        let (_, h) = self.space(project)?;
        if let Some(says) = self.no_skills(h) {
            return Some(Err(says));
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
            _ => Err("Update Nova there first".into()),
        };
        self.skills.insert(project, Some(result));
        self.skills_went.retain(|it| !(it.back && it.project == project));
        self.show(Show::Control);
    }
}
