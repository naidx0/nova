//! Skills: folders with instructions that every agent finds. Those of this computer count in all projects, those of a
//! project only there. What they are and who gets them is the engine's; here they are seen, switched and added.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use nova_desk::works::{self, Place};
use nova_desk::{Desk, words};
use nova_model::{Skill, SkillId, SkillLink, WorkspaceId};
use stencil_ui::{Document, NodeId, ui};

use super::connect::typed;
use super::row::switch_line;
use super::{At, Mine, Page, change, connected};
use crate::float::Under;
use crate::nova::Nova;
use crate::press::{choice, press};
use crate::signs::boxed::Of;
use crate::start::Icon;

/// So many stand there until one wants them all: the agents and the computers come below.
const FEW: usize = 6;

struct In {
    id: WorkspaceId,
    name: String,
    on: bool,
}

pub struct One {
    pub key: u64,
    skill: Skill,
    /// The computers that have it. In the home folder of several it is one skill.
    hosts: Vec<usize>,
    projects: Vec<In>,
    /// One plain reason why it is not quite as the switch says.
    note: Option<&'static str>,
}

impl One {
    pub fn place(&self, d: &Desk) -> Place {
        works::among(d, &self.hosts)
    }
}

#[derive(Default)]
pub struct Skills {
    /// What was last seen in each project. It stays while it is looked at again.
    known: HashMap<WorkspaceId, Vec<Skill>>,
    rows: Vec<One>,
    trouble: Option<String>,
    asked: HashSet<WorkspaceId>,
    /// Those to be looked at, by who may change something.
    pub wants: Vec<WorkspaceId>,
    all: bool,
    /// Beside another computer they stand behind one line until one wants to see them.
    open: bool,
    /// The link that one looks into, and for which project. Another word is typed, and nobody looks there any more.
    pub look: Option<(WorkspaceId, String)>,
}

impl Skills {
    pub fn leave(&mut self) -> Self {
        Self { known: std::mem::take(&mut self.known), ..Self::default() }
    }

    pub fn turn(&mut self, d: &Desk) {
        self.trouble = None;
        let mut rows: Vec<One> = vec![];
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
            for skill in self.known.get(&id).into_iter().flatten() {
                let key = key(id, &skill.id);
                let there = In { id, name: project.name.into(), on: d.skill_on(id, &skill.id) };
                match rows.iter_mut().find(|it| it.key == key) {
                    Some(it) => {
                        it.projects.push(there);
                        it.hosts.extend(host.filter(|at| !it.hosts.contains(at)));
                    }
                    None => rows.push(One {
                        key,
                        skill: skill.clone(),
                        hosts: host.into_iter().collect(),
                        projects: vec![there],
                        note: d.skill_note(id, skill),
                    }),
                }
            }
        }
        rows.sort_by_cached_key(|it| (it.skill.name.to_lowercase(), it.key));
        self.rows = rows;
    }

    pub fn shown(&self) -> &[One] {
        // One more than that is not hidden behind a button.
        if self.all || self.rows.len() <= FEW + 1 { &self.rows } else { &self.rows[..FEW] }
    }

    pub fn many(&self) -> usize {
        self.rows.len()
    }

    pub fn open(&self) -> bool {
        self.open && !self.rows.is_empty()
    }

    pub fn opens(&mut self, open: bool) {
        self.open = open;
    }

    pub fn any(&self) -> bool {
        !self.rows.is_empty() || self.trouble.is_some()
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
    change(nova, |page, d| {
        page.skills.look = Some((project, link.to_owned()));
        d.ask_skill_links(project, link);
    });
}

/// One plain line under the field while one looks into a link, and whether something is wrong.
pub fn says(d: &Desk, page: &Page) -> Option<(String, bool)> {
    let (project, link) = page.skills.look.as_ref()?;
    match d.skill_links(*project, link) {
        None => Some(("Looking at what is in there".into(), false)),
        Some(Err(why)) => Some((why.into(), true)),
        Some(Ok([])) => Some(("No SKILL.md is in there".into(), false)),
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
                            move |n| change(n, |_, d| d.add_skill(project, it.clone()))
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
    let Some((now, link)) = nova.see::<Mine>().0.borrow().skills.look.clone() else { return };
    let all = nova.desk.projects().into_iter().filter(|p| !p.away);
    let one = |p: nova_desk::Project| {
        let (id, link) = (p.id, link.clone());
        choice(p.name, id == now, move |n| look_in(n, id, &link))
    };
    let all = all.map(one).collect();
    nova.menu(Under::Node("skills-project".into()), "Project", all);
}

pub fn draw(doc: &mut Document, at: NodeId, d: &Desk, page: &Page) -> NodeId {
    let skills = &page.skills;
    let shown = skills.shown();
    ui!(retain doc, at =>
        <div role="group" aria-label="Skills">
            <h2 class="head plug-head">"Skills"</h2>
            for it in shown.iter(), key = it.key {
                <div>{|doc: &mut Document, at| one(doc, at, d, page, it)}</div>
            }
            {|doc: &mut Document, at| ends(doc, at, page)}
        </div>
    )
}

/// What stands behind them: why some are not there, and the way to all.
pub fn ends(doc: &mut Document, at: NodeId, page: &Page) -> NodeId {
    let skills = &page.skills;
    let (all, shown) = (skills.rows.len(), skills.shown().len());
    ui!(retain doc, at =>
        <div>
            if let Some(why) = &skills.trouble { <p class="skills-trouble">{why}</p> }
            if shown < all {
                <button id="skills-all" class="act bare need-quiet" on:click={press(|n| change(n, |page, _| page.skills.all = true))}>{format!("Show all {all}")}</button>
            }
        </div>
    )
}

pub fn one(doc: &mut Document, at: NodeId, d: &Desk, page: &Page, it: &One) -> NodeId {
    let Skill { id, name, description, .. } = &it.skill;
    let switchable = it.skill.switchable();
    let (on, off): (Vec<&In>, Vec<&In>) = it.projects.iter().partition(|p| p.on);
    let state = match (id, &on[..]) {
        (SkillId::Project(_), [one]) => connected::only(&one.name),
        _ => connected::reaches(
            &on.iter().map(|p| &*p.name).collect::<Vec<_>>(),
            &off.iter().map(|p| &*p.name).collect::<Vec<_>>(),
        ),
    };
    // Beside the switch it is always said, and before that where one would believe something else.
    let note = it.note.filter(|_| page.open == Some(At::Skill(it.key)) || !switchable || !off.is_empty());
    let place = it.place(d);
    let gone = super::places::away(d, place);
    let nick = place.needs.filter(|_| gone.is_none()).map(|at| d.nick(at)).unwrap_or_default();
    let away = gone.as_ref().map(nova_desk::Absent::says);
    let heard = note.map(str::to_owned).or(away).unwrap_or_default();
    connected::plug_row(
        doc,
        at,
        page,
        At::Skill(it.key),
        "row-of plug-row skill",
        false,
        Some((Some(Of::Agents), Icon::FileText)),
        gone.as_ref(),
        (name, description, note, &heard),
        None,
        (&[if switchable { &state } else { "" }, &nick], !on.is_empty() && note.is_none() && gone.is_none(), false),
        None,
        |doc, at| {
            ui!(retain doc, at =>
                <div class="centre-says">
                    if switchable {
                        for p in it.projects.iter(), key = p.id.to_string() {
                            <div>{|doc: &mut Document, at| {
                                let (project, on, skill) = (p.id, p.on, id.clone());
                                switch_line(doc, at, "connected-line", (&words::in_project(&p.name), None), (&format!("skill-in-{project}"),
                                    &format!("{name} in {}", p.name)), on, move |n| change(n, |_, d| d.switch_skill(project, skill.clone(), !on)))
                            }}</div>
                        }
                    }
                    <p class="connected-when">{match id {
                        SkillId::Home(folder) => format!("In .agents/skills/{folder} of your home folder"),
                        SkillId::Project(folder) => format!("In .agents/skills/{folder} of the project"),
                    }}</p>
                </div>
            )
        },
    )
}
