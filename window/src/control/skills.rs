//! Skills: folders with instructions that every agent finds. Those of this computer count in all projects, those of a
//! project only there. What they are and who gets them is the engine's; here they are seen, switched and added.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use nova_desk::skills::Is;
use nova_desk::works;
use nova_desk::{Absent, Desk, words};
use nova_model::{Ms, Skill, SkillFacts, SkillGoes, SkillGoneId, SkillId, SkillLink, WorkspaceId};
use stencil_ui::{Document, NodeId, ui};

use super::connect::typed;
use super::row::{Back, switch, was};
use super::{At, Links, Page, connected, links};
use crate::float::Under;
use crate::marks::{self, listed};
use crate::nova::Nova;
use crate::press::{choice, press};
use crate::signs;
use crate::start::Icon;
use crate::unroll::rolls;

struct In {
    id: WorkspaceId,
    name: String,
    on: bool,
}

pub struct One {
    key: u64,
    skill: Skill,
    /// The computers that have it. In the home folder of several it is one skill.
    hosts: Vec<usize>,
    /// It was taken away from these computers while one is here, and another one still has it.
    went: Vec<Went>,
    projects: Vec<In>,
    /// One plain reason why it is not quite as the switch says.
    note: Option<&'static str>,
    pub facts: Facts,
}

/// What the computers that have it say of it, together.
#[derive(Clone, Default)]
pub struct Facts {
    /// Since when it is here. The first of them.
    pub here: Option<Ms>,
    pub files: u32,
    pub more: bool,
    pub has: Vec<String>,
    /// So many words every session gets of it, and so many an agent reads once it takes it.
    pub adds: Option<u32>,
    pub reads: u32,
    pub times: u32,
    /// When it was used last, and by which agent.
    pub last: Option<(Ms, String)>,
    /// It came after they had begun to count, so that none is really none.
    pub never: bool,
}

impl Facts {
    fn and(&mut self, it: &SkillFacts, counts: Option<Ms>) {
        let first = self.adds.is_none();
        let new = it.uses.is_none() && it.here.zip(counts).is_some_and(|(here, counts)| here >= counts);
        self.never = new && (first || self.never);
        self.here = self.here.into_iter().chain(it.here).min();
        if first {
            (self.files, self.more, self.has) = (it.files, it.more, it.has.clone());
            (self.adds, self.reads) = (Some(it.adds), it.reads);
        }
        if let Some(uses) = &it.uses {
            self.times += uses.times;
            if self.last.as_ref().is_none_or(|(at, _)| *at < uses.last) {
                self.last = Some((uses.last, uses.agent.clone()));
            }
        }
    }
}

/// What the table is sorted by. Without `turned` a name begins with A, and all else with the most.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum By {
    Name,
    Added,
    #[default]
    Used,
    Adds,
}

/// How much room there is for the table.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Fit {
    Wide,
    #[default]
    Middle,
    Small,
}

/// One that was taken away and can come back.
pub struct Went {
    id: SkillGoneId,
    project: WorkspaceId,
    key: u64,
    name: String,
    host: Option<usize>,
    is: Is,
}

pub enum Row {
    Here(One),
    /// Where it stood, until one leaves the page.
    Went(Went),
}

impl Row {
    /// The keys can go to it.
    pub fn key(&self) -> Option<u64> {
        if let Self::Here(it) = self { Some(it.key) } else { None }
    }

    pub fn id(&self) -> String {
        match self {
            Self::Here(it) => id_of(it.key),
            Self::Went(it) => format!("gone-{}", it.id),
        }
    }

    fn order(&self) -> (String, u64) {
        match self {
            Self::Here(it) => (it.skill.name.to_lowercase(), it.key),
            Self::Went(it) => (it.name.to_lowercase(), it.key),
        }
    }

    pub fn high(&self) -> f32 {
        50.0
    }
}

#[derive(Default)]
pub struct Skills {
    /// What was last seen in each project. It stays while it is looked at again.
    known: HashMap<WorkspaceId, Vec<Skill>>,
    /// Those that are no longer in there.
    cleared: HashSet<SkillGoneId>,
    rows: Vec<Row>,
    /// Those that went while one is on this page, and those from before, the last one first.
    now: HashSet<SkillGoneId>,
    before: Vec<Went>,
    sees_before: bool,
    trouble: Option<String>,
    asked: HashSet<WorkspaceId>,
    /// Those to be looked at, by who may change something.
    pub wants: Vec<WorkspaceId>,
    /// What one looks for in the table, and how it stands.
    pub find: String,
    pub by: By,
    pub turned: bool,
    pub fit: Fit,
    /// Those that are shown, in their order.
    order: Rc<Vec<usize>>,
    /// Those that one chose.
    pub taken: BTreeSet<u64>,
    /// What each said last, also of one that went: it keeps its place.
    facts: HashMap<u64, Facts>,
    /// What a picture says of them, by name.
    #[cfg(test)]
    pub pretends: HashMap<String, Facts>,
    /// What the list of the table was last given.
    pub drawn: RefCell<Option<(NodeId, u64)>>,
    /// The link that one looks into, and for which project. Another word is typed, and nobody looks there any more.
    pub look: Option<(WorkspaceId, String)>,
}

impl Skills {
    pub fn leave(&mut self) -> Self {
        let (known, cleared) = (std::mem::take(&mut self.known), std::mem::take(&mut self.cleared));
        let (by, turned, fit) = (self.by, self.turned, self.fit);
        Self { known, cleared, by, turned, fit, ..Self::default() }
    }

    /// The row that opens by itself: what stood in a line of its own is in there now, and stays in sight.
    pub fn turn(&mut self, d: &Desk) -> Option<At> {
        self.trouble = None;
        for it in d.skills_went() {
            if it.is == Is::Going {
                self.now.insert(it.id);
            } else if self.cleared.insert(it.id) {
                let (host, gone) = (d.host_of(it.project.0), key(it.project, &it.skill));
                for (project, all) in self.known.iter_mut().filter(|(project, _)| d.host_of(project.0) == host) {
                    all.retain(|it| key(*project, &it.id) != gone);
                }
            }
        }
        let of = |it: &nova_desk::skills::Went| (d.host_of(it.project.0), key(it.project, &it.skill));
        let going: Vec<_> = d.skills_went().iter().filter(|it| it.is == Is::Going).map(of).collect();
        let mut rows: Vec<One> = vec![];
        let mut places: HashMap<u64, usize> = HashMap::new();
        let mut before: Vec<(nova_model::Ms, Went)> = vec![];
        for project in d.projects() {
            let id = project.id;
            let host = d.host_of(id.0);
            if host.is_some_and(|at| works::taken_back(d, at)) {
                self.asked.remove(&id);
                continue;
            }
            // It is looked at when its computer is back. What it had stays, with the sign of that computer.
            if project.away {
                self.asked.remove(&id);
            } else {
                if self.asked.insert(id) {
                    self.wants.push(id);
                }
                match d.skills(id) {
                    Some(Ok(all)) => _ = self.known.insert(id, all.to_vec()),
                    Some(Err(why)) => self.trouble = Some(why.into()),
                    None => {}
                }
            }
            for it in d.skills_gone(id) {
                if !self.now.contains(&it.id) && before.iter().all(|(_, old)| old.id != it.id) {
                    let is = d.skills_went().iter().find(|now| now.id == it.id).map_or(Is::Gone, |now| now.is);
                    let (key, name) = (key(id, &it.skill), it.name.clone());
                    before.push((it.until, Went { id: it.id, project: id, key, name, host, is }));
                }
            }
            let facts: HashMap<&SkillId, &SkillFacts> = d.skills_facts(id).iter().map(|(id, it)| (id, it)).collect();
            let counts = d.skill_counts(id);
            for skill in self.known.get(&id).into_iter().flatten() {
                let key = key(id, &skill.id);
                if going.contains(&(host, key)) {
                    continue;
                }
                let there = In { id, name: project.name.into(), on: d.skill_on(id, &skill.id) };
                let at = *places.entry(key).or_insert_with(|| {
                    rows.push(One {
                        key,
                        skill: skill.clone(),
                        hosts: vec![],
                        went: vec![],
                        projects: vec![],
                        note: d.skill_note(id, skill),
                        facts: Facts::default(),
                    });
                    rows.len() - 1
                });
                let it = &mut rows[at];
                it.projects.push(there);
                // Every project of a computer says the same of one that lies in its home folder.
                if host.is_none_or(|at| !it.hosts.contains(&at)) {
                    it.hosts.extend(host);
                    if let Some(says) = facts.get(&skill.id) {
                        it.facts.and(says, counts);
                    }
                }
            }
        }
        #[cfg(test)]
        for it in &mut rows {
            if let Some(says) = self.pretends.get(&it.skill.name) {
                it.facts = says.clone();
            }
        }
        let mut went: Vec<Went> = vec![];
        for it in d.skills_went().iter().filter(|it| self.now.contains(&it.id)) {
            let (host, key) = of(it);
            if host.is_some_and(|at| works::taken_back(d, at)) {
                continue;
            }
            let gone = Went { id: it.id, project: it.project, key, name: it.name.clone(), host, is: it.is };
            match places.get(&key).map(|at| &mut rows[*at]) {
                // The list has it before its computer said so.
                Some(row) if it.is == Is::Coming && host.is_none_or(|at| row.hosts.contains(&at)) => {}
                Some(row) => row.went.push(gone),
                None => went.push(gone),
            }
        }
        before.sort_by_key(|(until, it)| std::cmp::Reverse((*until, it.id)));
        self.before = before.into_iter().map(|it| it.1).collect();
        let line = |id| self.rows.iter().any(|it| matches!(it, Row::Went(it) if it.id == id));
        let opens = rows.iter().find(|it| it.went.iter().any(|it| line(it.id))).map(|it| At::Skill(it.key));
        self.rows = rows.into_iter().map(Row::Here).chain(went.into_iter().map(Row::Went)).collect();
        self.rows.sort_by_cached_key(Row::order);
        for it in &self.rows {
            if let Row::Here(it) = it
                && it.facts.adds.is_some()
            {
                self.facts.insert(it.key, it.facts.clone());
            }
        }
        let there: HashSet<u64> = self.rows.iter().filter_map(Row::key).collect();
        self.taken.retain(|key| there.contains(key));
        self.order = Rc::new(self.sorted());
        opens
    }

    /// Those that have every word that one typed, sorted as one wants them.
    fn sorted(&self) -> Vec<usize> {
        let words: Vec<_> = self.find.split_whitespace().map(str::to_lowercase).collect();
        let has = |row: &Row| {
            let all = match row {
                Row::Here(it) => format!("{} {}", it.skill.name, it.skill.description),
                Row::Went(it) => it.name.clone(),
            };
            let all = all.to_lowercase();
            words.iter().all(|word| all.contains(word))
        };
        // They stand by their names already, and those that are the same in all else stay so.
        let mut all: Vec<_> = (0..self.rows.len()).filter(|at| words.is_empty() || has(&self.rows[*at])).collect();
        let none = Facts::default();
        let of = |at: &usize| {
            let key = match &self.rows[*at] {
                Row::Here(it) => it.key,
                Row::Went(it) => it.key,
            };
            self.facts.get(&key).unwrap_or(&none)
        };
        let most = |it: i64| std::cmp::Reverse(it);
        match self.by {
            By::Name => {}
            By::Added => all.sort_by_key(|at| most(of(at).here.unwrap_or(0))),
            By::Adds => all.sort_by_key(|at| most(of(at).adds.map_or(-1, i64::from))),
            By::Used => all.sort_by_key(|at| {
                let it = of(at);
                let times = if self.fit == Fit::Wide { i64::from(it.times) } else { 0 };
                (most(times), most(it.last.as_ref().map_or(0, |it| it.0)))
            }),
        }
        // What nobody knows is neither the most nor the least, so it stands last both ways.
        let known = |at: &usize| match self.by {
            By::Name => true,
            By::Added => of(at).here.is_some(),
            By::Adds => of(at).adds.is_some(),
            By::Used => of(at).last.is_some() || of(at).never,
        };
        let (mut all, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(known);
        if self.turned {
            all.reverse();
        }
        all.extend(rest);
        all
    }

    pub fn sorts(&mut self, by: By) {
        (self.by, self.turned) = (by, self.by == by && !self.turned);
    }

    /// The one that stands there in the table.
    pub fn nth(&self, at: usize) -> Option<&Row> {
        self.rows.get(*self.order.get(at)?)
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn place(&self, key: u64) -> Option<usize> {
        self.shown().position(|it| it.key() == Some(key))
    }

    pub fn one(&self, key: u64) -> Option<&One> {
        self.rows.iter().find_map(|it| if let Row::Here(it) = it { Some(it).filter(|it| it.key == key) } else { None })
    }

    /// Whether one of them says that.
    pub fn says(&self, so: impl Fn(&Facts) -> bool) -> bool {
        self.rows.iter().any(|it| matches!(it, Row::Here(it) if so(&it.facts)))
    }

    /// Another order or other words: the list is new.
    pub fn stamp(&self) -> u64 {
        let mut stamp = DefaultHasher::new();
        self.shown().for_each(|it| it.id().hash(&mut stamp));
        stamp.finish()
    }

    /// It is one of the chosen ones, or no longer.
    pub fn takes(&mut self, key: u64) {
        if !self.taken.remove(&key) {
            self.taken.insert(key);
        }
    }

    pub fn chosen(&self) -> impl Iterator<Item = &One> {
        self.taken.iter().filter_map(|key| self.one(*key))
    }

    /// So many of them are not in the list, because one looks for something else.
    pub fn unseen(&self) -> usize {
        let seen: HashSet<u64> = self.keys().collect();
        self.taken.iter().filter(|key| !seen.contains(key)).count()
    }

    /// Those that the keys can go to.
    pub fn keys(&self) -> impl Iterator<Item = u64> {
        self.shown().filter_map(Row::key)
    }

    pub fn has(&self, key: u64) -> bool {
        self.rows.iter().any(|it| it.key() == Some(key))
    }

    /// The one that went last, of those that one sees and that can come back now.
    fn last(&self, d: &Desk, open: Option<At>) -> Option<&Went> {
        let seen = self.shown().flat_map(|row| match row {
            Row::Went(it) => std::slice::from_ref(it),
            Row::Here(it) if open == Some(At::Skill(it.key)) => &it.went,
            Row::Here(_) => &[],
        });
        let at = |it: &&Went| d.skills_went().iter().position(|went| went.id == it.id);
        seen.filter(|it| it.is == Is::Gone && absent(d, it.host).is_none()).max_by_key(at)
    }

    pub fn brings_last(&self, d: &mut Desk, open: Option<At>) {
        if let Some(it) = self.last(d, open) {
            d.bring_skill(it.project, it.id);
        }
    }

    pub fn shown(&self) -> impl Iterator<Item = &Row> {
        self.order.iter().filter_map(|at| self.rows.get(*at))
    }

    /// Those that are there. What was taken away is none.
    pub fn many(&self) -> usize {
        self.rows.iter().filter_map(Row::key).count()
    }

    pub fn any(&self) -> bool {
        !self.rows.is_empty() || !self.before.is_empty() || self.trouble.is_some()
    }
}

fn key(project: WorkspaceId, id: &SkillId) -> u64 {
    let mut key = DefaultHasher::new();
    let of = if let SkillId::Home(_) = id { None } else { Some(project) };
    (of, id).hash(&mut key);
    key.finish()
}

pub fn id_of(key: u64) -> String {
    format!("skill-{key:x}")
}

/// A link to one repository on GitHub, or to a folder in it.
pub fn is_link(words: &str) -> bool {
    let rest = words.strip_prefix("https://github.com/").unwrap_or_default();
    let mut parts = rest.split(['/', '?', '#']);
    [parts.next(), parts.next()].iter().all(|it| it.is_some_and(|it| !it.is_empty()))
}

/// The repository as one says it.
fn called(link: &str) -> String {
    link.trim_start_matches("https://github.com/").split(['/', '?', '#']).take(2).collect::<Vec<_>>().join("/")
}

/// The project one was in, else the first.
fn usual(d: &Desk) -> Option<WorkspaceId> {
    let tabs = d.tabs();
    let of = tabs.iter().filter_map(|it| it.main.thing()).find_map(|it| d.project_at(it).filter(|p| !p.away));
    of.or_else(|| d.projects().into_iter().find(|p| !p.away)).map(|p| p.id)
}

pub fn look(nova: &mut Nova, link: &str) {
    let Some(project) = usual(&nova.desk) else {
        return nova.tell("Open a project first");
    };
    look_in(nova, project, link);
}

fn look_in(nova: &mut Nova, project: WorkspaceId, link: &str) {
    links(nova, |page, d| {
        page.skills.look = Some((project, link.to_owned()));
        d.ask_skill_links(project, link);
    });
}

/// One plain line under the field while one looks into a link, and whether something is wrong.
pub fn says(d: &Desk, page: &Page) -> Option<(String, bool)> {
    let (project, link) = page.skills.look.as_ref()?;
    match d.skill_links(*project, link) {
        None => Some(("Searching for skills".into(), false)),
        Some(Err(why)) => Some((why.into(), true)),
        Some(Ok([])) => Some(("No SKILL.md found".into(), false)),
        Some(Ok(_)) => None,
    }
}

pub fn finds(d: &Desk, page: &Page) -> bool {
    let look = page.skills.look.as_ref();
    look.and_then(|(project, link)| d.skill_links(*project, link)).is_some_and(|it| it.is_ok_and(|all| !all.is_empty()))
}

/// What a link has, and one chooses.
pub fn found(doc: &mut Document, at: NodeId, d: &Desk, page: &Page) -> NodeId {
    let Some((project, link)) = &page.skills.look else { return at };
    let Some(Ok(all)) = d.skill_links(*project, link) else { return at };
    let name = d.project(*project).map_or("", |p| p.name).to_owned();
    let into = if name == words::NO_PROJECT { words::in_project(&name) } else { format!("Add to {name}") };
    // By the folder that each has in its project.
    let there = page.skills.known.get(project).into_iter().flatten();
    let there: HashSet<&str> =
        there.filter_map(|it| if let SkillId::Project(folder) = &it.id { Some(&**folder) } else { None }).collect();
    let project = *project;
    ui!(retain doc, at =>
        <div class="skills-found plug-looked" role="group" aria-label={format!("Skills in {}", called(link))}>
            <div class="skills-into">
                <b>{called(link)}</b>
                <button id="skills-project" class="act bare plug-no" aria-haspopup="menu" on:click={press(projects)}>{into}<i:{Icon::ChevronDown12} class="caret"/></button>
            </div>
            for it in all.iter(), key = it.folder.clone() {
                <div class="skill-found">
                    <span class="plug-what"><b>{&it.name}</b><span>{&it.description}</span></span>
                    <span class="plug-state">{words::many(it.files as usize, "file", "files")}</span>
                    if there.contains(&*it.name) {
                        <span class="skill-added"><i:check/>"Added"</span>
                    } else {
                        <button class="act main" aria-label={format!("Add {}", it.name)} on:click={press({
                            let it: SkillLink = it.clone();
                            move |n| links(n, |_, d| d.add_skill(project, it.clone()))
                        })}>{if d.skill_adding(project, it) { "Adding" } else { "Add" }}</button>
                    }
                </div>
            }
            <div class="plug-acts"><button id="skills-done" class="act bare plug-no" on:click={press(|n| typed(n, ""))}>"Done"</button></div>
        </div>
    )
}

/// Into which project it goes.
fn projects(nova: &mut Nova) {
    let Some((now, link)) = nova.see::<Links>().0.borrow().skills.look.clone() else { return };
    let all = nova.desk.projects().into_iter().filter(|p| !p.away);
    let one = |p: nova_desk::Project| {
        let (id, link) = (p.id, link.clone());
        choice(p.name, id == now, move |n| look_in(n, id, &link))
    };
    let all = all.map(one).collect();
    nova.menu(Under::Node("skills-project".into()), "Project", all);
}

/// Some lie only where one agent keeps its own.
pub fn are_apart(d: &Desk) -> bool {
    d.own_skills().is_some_and(|own| !own.skills.is_empty())
}

/// What "Not now" beside them is kept under.
const OWN: &str = "skills";

/// The same, as long as one wants to hear of it on the first page. The table of the skills always has them.
pub fn would_help(d: &Desk) -> bool {
    are_apart(d) && !d.needs_it_not(OWN)
}

/// Of which agents those are that can come, and which they are.
fn apart(d: &Desk) -> Option<(String, String)> {
    let own = d.own_skills()?;
    let can: Vec<_> = own.skills.iter().filter(|it| own.stays.iter().all(|stays| stays.0 != it.name)).collect();
    let mut agents: Vec<String> = vec![];
    for agent in can.iter().flat_map(|it| &it.agents) {
        let label = nova_desk::known::label(agent).unwrap_or(agent).to_owned();
        if !agents.contains(&label) {
            agents.push(label);
        }
    }
    // Two or three by name, and of more the first two.
    let shown = if can.len() > 3 { 2 } else { can.len() };
    let mut names: Vec<String> = can[..shown].iter().map(|it| it.name.clone()).collect();
    if can.len() > shown {
        names.push(format!("{} more", can.len() - shown));
    }
    (!can.is_empty()).then(|| (words::and(agents), words::and(names)))
}

/// The press with which all agents have them.
fn brings(doc: &mut Document, at: NodeId, d: &Desk) -> NodeId {
    let comes = d.brings_own_skills();
    ui!(retain doc, at => <button id="skills-over" class="act" title="Makes them available to all your agents" disabled={comes} on:click={press(|n| links(n, |_, d| d.bring_own_skills()))}>{if comes { "Bringing" } else { "Bring over" }}</button>)
}

fn stay(doc: &mut Document, at: NodeId, d: &Desk) -> NodeId {
    let stays = d.own_skills().map(|own| own.stays.clone()).unwrap_or_default();
    ui!(retain doc, at => <div>for (name, why) in stays.iter(), key = name.clone() { <p class="skills-trouble">{format!("Couldn't add {name}. {why}")}</p> }</div>)
}

/// On the first page, among what would help. Where none can come, only which ones and why.
pub fn next(doc: &mut Document, at: NodeId, d: &Desk) -> NodeId {
    let (all, over) = (apart(d), d.needs_it_not(OWN));
    let says = match &all {
        // It goes as soon as the pointer has left.
        _ if over => Some(("Skills".into(), "Won't be suggested again".into())),
        Some((agents, names)) => {
            Some((format!("Skills of {agents}"), format!("Makes {names} available to all agents")))
        }
        None => None,
    };
    ui!(retain doc, at =>
        <div class="own-skills">
            <div id="next-skills" class="shop-need" role="group" aria-label="Skills">
                <i class="shop-sign"><i:{Icon::Skill}/></i>
                if let Some((name, what)) = &says { <span class="shop-what"><b class="fades">{name}</b><span class="fades">{what}</span></span> }
                else { <div class="shop-what">{|doc: &mut Document, at| stay(doc, at, d)}</div> }
                if all.is_some() && !over { <span>{|doc: &mut Document, at| brings(doc, at, d)}</span> }
                if !over { <button id="next-not-skills" class="icon small" title="Not now" aria-label="Not now: skills" on:click={press(|n| links(n, |_, d| d.needs_not(OWN)))}><i:x/></button> }
            </div>
            if all.is_some() && !over { <div>{|doc: &mut Document, at| stay(doc, at, d)}</div> }
        </div>
    )
}

/// The same under the table of the skills, in one line.
fn own(doc: &mut Document, at: NodeId, d: &Desk) -> NodeId {
    let all = apart(d);
    ui!(retain doc, at =>
        <div class="own-skills">
            if let Some((agents, names)) = &all {
                <div class="whole-over"><p class="whole-line" role="status">{format!("Only {agents} can use: {names}")}</p>{|doc: &mut Document, at| brings(doc, at, d)}</div>
            }
            {|doc: &mut Document, at| stay(doc, at, d)}
        </div>
    )
}

/// What stands behind them: why some are not there, and those that went earlier.
pub fn ends(doc: &mut Document, at: NodeId, d: &Desk, page: &Page) -> NodeId {
    let skills = &page.skills;
    ui!(retain doc, at =>
        <div class="skills-ends">
            <div>{|doc: &mut Document, at| own(doc, at, d)}</div>
            if let Some(why) = &skills.trouble { <p class="skills-trouble">{why}</p> }
            if !skills.before.is_empty() {
                <div class="centre-ways"><button id="skills-gone" class="act bare need-quiet" aria-expanded={skills.sees_before.to_string()} on:click={press(|n| links(n, |page, _| page.skills.sees_before ^= true))}>{format!("Removed, {}", skills.before.len())}</button></div>
                {|doc: &mut Document, at| rolls(doc, at, skills.sees_before, |doc, at| ui!(retain doc, at =>
                    <div class="skills-gone" role="group" aria-label="Removed skills">
                        <p>"Kept for 30 days"</p>
                        for it in skills.before.iter(), key = it.id.to_string() {
                            <div>{|doc: &mut Document, at| went(doc, at, d, page, it)}</div>
                        }
                    </div>
                ))}
            }
        </div>
    )
}

/// With more than one computer: which of them, after this word.
fn which(d: &Desk, word: &str, host: Option<usize>) -> String {
    match host.filter(|h| d.computer_of(*h).is_some()) {
        Some(_) if host == nova_desk::connected::here(d) => format!(" {word} this computer"),
        Some(h) => format!(" {word} {}", d.nick(h)),
        None => String::new(),
    }
}

fn absent(d: &Desk, host: Option<usize>) -> Option<Absent> {
    host.and_then(|h| d.absent(h))
}

/// Why nothing can be done there now.
fn is_away(doc: &mut Document, at: NodeId, it: &Absent) -> NodeId {
    if it.engine {
        return ui!(retain doc, at => <p class="connected-when">{it.says()}</p>);
    }
    ui!(retain doc, at => <p class="connected-when skill-away">{|doc: &mut Document, at| signs::gone(doc, at, it, false)}<span>{format!(" {}", nova_desk::words::is_gone(it.silent))}</span></p>)
}

/// In place of one that was taken away.
pub fn went(doc: &mut Document, at: NodeId, d: &Desk, page: &Page, it: &Went) -> NodeId {
    let (project, id) = (it.project, it.id);
    let does = || press(move |n| links(n, |_, d| d.bring_skill(project, id)));
    let says = match it.is {
        Is::Going => "Removing".into(),
        Is::Gone => format!("Removed{}", which(d, "from", it.host)),
        Is::Coming => "Restoring".into(),
    };
    let away = absent(d, it.host);
    // Z brings this one back.
    let key = page.skills.last(d, page.open).is_some_and(|last| last.id == it.id);
    let back = (it.is == Is::Gone && away.is_none()).then(|| Back { words: "Restore", key, does: does() });
    ui!(retain doc, at =>
        <div class="skill-went">
            {|doc: &mut Document, at| was(doc, at, &it.name, (&says, it.is == Is::Gone), back)}
            if let Some(it) = &away { {|doc: &mut Document, at| is_away(doc, at, it)} }
        </div>
    )
}

/// Where it lies. One of a plugin lies with that plugin in Nova's own folder, and in none of the two.
fn lies(d: &Desk, id: &SkillId) -> Result<String, String> {
    match id {
        SkillId::Home(path) if path.starts_with("plugins/") => {
            let of = path.split('/').nth(1).and_then(|it| it.parse().ok());
            Err(match works::plugins(d).iter().find(|it| Some(it.id) == of) {
                Some(it) => format!("From the plugin {}", it.name),
                None => "From a plugin".into(),
            })
        }
        SkillId::Home(folder) => Ok(format!("In .agents/skills/{folder} in your home folder")),
        SkillId::Project(folder) => Ok(format!("In .agents/skills/{folder} in the project")),
    }
}

/// The skill on one of the computers that have it, or just had it.
struct On<'a> {
    host: usize,
    /// Nothing with one computer.
    name: Option<String>,
    /// Under the pointer.
    tells: String,
    /// The whole of it, for who has it read aloud.
    heard: String,
    /// Why it stays.
    why: Option<String>,
    away: Option<Absent>,
    /// By which project one asks for it, and whether others get it by git, too.
    goes: Option<(WorkspaceId, bool)>,
    went: Option<&'a Went>,
}

/// The one that one sits at comes first.
fn each<'a>(d: &Desk, it: &'a One, note: Option<&str>) -> Vec<On<'a>> {
    let (id, home) = (&it.skill.id, nova_desk::connected::here(d));
    let mut hosts: Vec<usize> = it.hosts.iter().copied().chain(it.went.iter().filter_map(|it| it.host)).collect();
    hosts.sort_by_key(|at| (Some(*at) != home, *at));
    hosts.dedup();
    let of = |host: usize| {
        let name = d.computer_of(host).map(|_| if Some(host) == home { "This computer".into() } else { d.nick(host) });
        let went = it.went.iter().find(|it| it.host == Some(host));
        let project = it.projects.iter().map(|it| it.id).find(|it| d.host_of(it.0) == Some(host));
        let goes = project.filter(|_| went.is_none()).and_then(|project| Some((project, d.skill_goes(project, id)?)));
        let lies = lies(d, id);
        let why = match (&lies, goes) {
            _ if went.is_some() => None,
            (Err(why), _) => Some(why.clone()),
            // The note says it already.
            (_, Some((_, SkillGoes::Stays(why)))) if note != Some(&**why) => Some(why.clone()),
            _ => None,
        };
        let goes = goes.and_then(|(project, it)| match it {
            SkillGoes::Alone => Some((project, false)),
            SkillGoes::Shared => Some((project, true)),
            SkillGoes::Stays(_) => None,
        });
        let away = d.absent(host);
        let lies = lies.unwrap_or_default();
        let tells = match &away {
            Some(it) if it.engine => it.says(),
            Some(_) if why.is_some() => lies.clone(),
            Some(it) => {
                format!(
                    "Can be {} when {} is back online",
                    if went.is_some() { "restored" } else { "removed" },
                    it.nick
                )
            }
            None => lies.clone(),
        };
        let all =
            goes.filter(|_| matches!(id, SkillId::Home(_))).map_or("", |_| "This removes it from all your projects");
        let is_away = away.as_ref().filter(|it| !it.engine).map(Absent::says).unwrap_or_default();
        let said = if tells == lies { "" } else { &*tells };
        let heard = listed(&[name.as_deref().unwrap_or_default(), &is_away, said, &lies, all]);
        On { host, name, tells, heard, why, away, goes, went }
    };
    hosts.into_iter().map(of).collect()
}

fn removes(doc: &mut Document, at: NodeId, d: &Desk, skill: &Skill, project: WorkspaceId, on: &On) -> NodeId {
    let mut heard = format!("Remove {}{}", skill.name, which(d, "from", Some(on.host)));
    if on.name.is_none() {
        heard = listed(&[&heard, &on.heard]);
    }
    ui!(retain doc, at =>
        <button class="act bare" data-does="remove" aria-label={&heard} on:click={press({
            let skill = skill.clone();
            move |n| links(n, |_, d| d.remove_skill(project, &skill))
        })}>"Remove"</button>
    )
}

/// One line: which computer, and the one thing that one can do there. What was removed stands in the same line until one
/// leaves the page, and its way back in the place of the button.
fn on(doc: &mut Document, at: NodeId, d: &Desk, page: &Page, skill: &Skill, on: &On) -> NodeId {
    const GIT: &str = "It's in this project's Git repository. Others lose it too once you commit.";
    let shared = on.goes.is_some_and(|it| it.1);
    let made = d.own_computers().iter().find(|it| it.0 == on.host).map(|it| it.1.made).unwrap_or_default();
    let gone = on.away.as_ref().filter(|it| !it.engine);
    let back = format!("Restore {}{}", skill.name, which(d, "to", Some(on.host)));
    let key = on.went.is_some_and(|it| page.skills.last(d, page.open).is_some_and(|last| last.id == it.id));
    ui!(retain doc, at =>
        <div>
            if shared && on.name.is_some() { <p>{GIT}</p> }
            <div class="skill-on" role="group" title={&on.tells} aria-label={&on.heard}>
                if let Some(name) = &on.name {
                    if let Some(it) = gone { {|doc: &mut Document, at| signs::asleep(doc, at, made, it.silent)} } else { <i:{marks::computer(made)}/> }
                    <span class="fades">{name}</span>
                } else if shared { <span class="skill-git">{GIT}</span> }
                if let Some(why) = &on.why { <span class="skill-why">{why}</span> }
                if let Some(it) = on.went {
                    <span class="need-chose">if it.is == Is::Gone { <i:check/> }<span class="fades">{match it.is { Is::Going => "Removing", Is::Gone => "Removed", Is::Coming => "Restoring" }}</span></span>
                    if it.is == Is::Gone && on.away.is_none() {
                        <button class="act bare need-undo" aria-label={&back} on:click={press({
                            let (project, id) = (it.project, it.id);
                            move |n| links(n, |_, d| d.bring_skill(project, id))
                        })}>{"Restore"}if key { <kbd>"Z"</kbd> }</button>
                    }
                } else if let Some((project, _)) = on.goes { {|doc: &mut Document, at| removes(doc, at, d, skill, project, on)} }
            </div>
        </div>
    )
}

impl One {
    pub fn key(&self) -> u64 {
        self.key
    }

    pub fn skill(&self) -> &Skill {
        &self.skill
    }

    /// Each project that could have it, and whether it has.
    pub fn places(&self) -> impl Iterator<Item = (WorkspaceId, &str, bool)> {
        self.projects.iter().map(|it| (it.id, &*it.name, it.on))
    }
}

impl Row {
    /// What its line in the list is known by.
    pub fn stands_as(&self) -> u64 {
        let mut key = DefaultHasher::new();
        self.id().hash(&mut key);
        key.finish()
    }
}

/// "All projects", "Shop", "Not in Shop", "2 of 5 projects".
fn state(it: &One) -> String {
    let (ons, offs): (Vec<&In>, Vec<&In>) = it.projects.iter().partition(|p| p.on);
    match (&it.skill.id, &ons[..]) {
        _ if !it.skill.switchable() => String::new(),
        (SkillId::Project(_), [one]) => connected::only(&one.name),
        (SkillId::Home(_), [_, ..]) if offs.is_empty() => String::new(),
        _ => {
            let on: Vec<_> = ons.iter().map(|p| &*p.name).collect();
            let off: Vec<_> = offs.iter().map(|p| &*p.name).collect();
            connected::reaches(&on, &off)
        }
    }
}

/// Why it is not as one would think: it cannot be read, somebody has it all the same, or its computer is away.
pub fn odd(d: &Desk, it: &One) -> String {
    let off = it.projects.iter().any(|p| !p.on);
    if let Some(note) = it.note.filter(|_| off || !it.skill.switchable()) {
        return note.into();
    }
    let place = works::among(d, &it.hosts);
    if let Some(gone) = super::places::away(d, place) {
        return gone.says();
    }
    place.needs.map(|at| format!("On {}", d.nick(at))).unwrap_or_default()
}

/// Where it works, and before that what is unusual about it. One that works everywhere says nothing.
pub fn works_in(d: &Desk, it: &One) -> String {
    let odd = odd(d, it);
    if odd.is_empty() { state(it) } else { odd }
}

/// By which project one asks each computer that has it to put it away, where it can.
pub fn goes(d: &Desk, it: &One) -> Vec<WorkspaceId> {
    each(d, it, None).into_iter().filter(|on| on.away.is_none()).filter_map(|on| Some(on.goes?.0)).collect()
}

/// Where it works, project by project.
pub fn places(doc: &mut Document, at: NodeId, it: &One) -> NodeId {
    let skill = &it.skill;
    let Skill { id, name, .. } = skill;
    let switchable = it.skill.switchable();
    ui!(retain doc, at =>
        <div class="centre-says">
            if let Some(note) = it.note { <p class="skill-note">{note}</p> }
            if switchable {
                <h3>"Available in"</h3>
                for p in it.projects.iter(), key = p.id.to_string() {
                    <div>{|doc: &mut Document, at| {
                        let (project, on, skill_id) = (p.id, p.on, id.clone());
                        ui!(retain doc, at =>
                            <div class="connected-line">
                                <span>{words::plain_project(&p.name)}</span>
                                {|doc: &mut Document, at| {
                                    let (skill, heard) = (skill_id.clone(), format!("{name} in {}", p.name));
                                    switch(doc, at, &format!("skill-in-{project}"), &heard, on, move |n| links(n, |_, d| d.switch_skill(project, skill.clone(), !on)))
                                }}
                            </div>
                        )
                    }}</div>
                }
            }
        </div>
    )
}

/// On which computers it lies, each with the way to put it away.
pub fn homes(doc: &mut Document, at: NodeId, d: &Desk, page: &Page, it: &One) -> NodeId {
    let mut all = each(d, it, it.note);
    // With one computer that cannot say yet whether it goes, the line would be empty.
    all.retain(|it| it.name.is_some() || it.why.is_some() || it.goes.is_some() || it.went.is_some());
    ui!(retain doc, at =>
        <div class="centre-says skill-lies">for on_it in all.iter(), key = on_it.host { <div>{|doc: &mut Document, at| on(doc, at, d, page, &it.skill, on_it)}</div> }</div>
    )
}
