//! Which folder a new thread works in.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use nova_desk::{Computer, HERE, Paper, Show, Strip, View, words};
use nova_model::files::{fits, names, same, words};
use nova_model::{ThingId, WorkspaceId};
use stencil_kit::MenuItem;
use stencil_kit::components::MenuChild;
use stencil_ui::{Document, Event, Key, NodeId, ScrollBlock, ui};
use stencil_window::system::{OpenDialog, Pick};

use super::folders::{self, Folders};
use crate::areas::Area;
use crate::float::Under;
use crate::left::{self, change};
use crate::news::News;
use crate::nova::Nova;
use crate::press::{choice, hand, item, press, taken, typing};
use crate::start::Icon;
use crate::{control, marks, pages};

const NAME: &str = "Folders";
/// So many that are found stand there.
const MOST: usize = 8;
#[cfg(target_os = "macos")]
const SYSTEM: &str = "Choose in Finder";
#[cfg(windows)]
const SYSTEM: &str = "Choose in Explorer";

#[derive(Clone, PartialEq)]
enum Row {
    Project(WorkspaceId),
    Folder(PathBuf),
    /// The system's own window for it.
    System,
}

/// What is typed, and which line the keys are at.
#[derive(Default)]
struct Typed {
    words: String,
    at: usize,
}

/// The projects whose folders are gone.
#[derive(Default, PartialEq)]
struct Gone(HashSet<WorkspaceId>);

/// A disk that is away takes long to say so, so nobody waits for this one.
fn looks_for_gone(nova: &Nova) {
    let all = nova.desk.projects().into_iter().filter(|it| is_here(nova, it));
    let all: Vec<_> = all.filter_map(|it| Some((it.id, PathBuf::from(it.folder?)))).collect();
    let post = nova.post();
    std::thread::spawn(move || {
        let gone = Gone(all.into_iter().filter(|(_, path)| !path.is_dir()).map(|it| it.0).collect());
        post.send(move |n: &mut Nova| {
            if *n.see::<Gone>() != gone {
                *n.my() = gone
            }
        });
    });
}

/// What is in no project is in one that nobody chose, and that has no name in the box.
pub fn chosen<'a>(paper: &Paper<'a>) -> Option<&'a str> {
    paper.project.filter(|it| *it != nova_desk::words::NO_PROJECT)
}

/// The box of a new session has a button for the project. An empty one has "Project" under it, but not in the side.
pub fn in_box(nova: &Nova, thing: ThingId) -> bool {
    let paper = nova.desk.paper(thing);
    chosen(&paper).is_some() || !paper.text.is_empty() || !paper.files.is_empty() || nova.desk.side_for(thing).is_some()
}

/// Under the word that says it: where one worked last, and any folder of this computer by a word of its name.
pub fn choose(nova: &mut Nova, thing: ThingId, place: String) {
    *nova.my() = Typed::default();
    let here = nova.desk.projects().into_iter().filter(|it| is_here(nova, it));
    let known = here.filter_map(|it| it.folder.map(PathBuf::from)).collect();
    folders::look(nova, known);
    looks_for_gone(nova);
    nova.sheet(Under::Below(place.clone()), NAME, move |_, at, _| {
        Box::new(Chooser { at, thing, place: place.clone(), first: true })
    });
}

/// What stands there. The system's own is always last.
fn rows(nova: &Nova, thing: ThingId) -> Vec<Row> {
    let typed = nova.see::<Typed>().words.trim();
    let mut projects = nova.desk.projects_near(thing);
    projects.retain(|it| !nova.see::<Gone>().0.contains(&it.id));
    let mut last: HashMap<_, _> = HashMap::new();
    for it in nova.desk.threads().iter().chain(nova.desk.settled()).filter_map(|id| nova.desk.thing(*id)) {
        let at = last.entry(it.workspace).or_insert(it.touched);
        *at = it.touched.max(*at);
    }
    // The newest first, and then the one that was used last.
    projects.reverse();
    projects.sort_by_key(|it| Reverse(last.get(&it.id).copied()));
    let mut all: Vec<Row> = vec![];
    if typed.is_empty() {
        let now = nova.desk.project_of(thing);
        projects.sort_by_key(|it| Some(it.id) != now);
        all.extend(projects.iter().map(|it| Row::Project(it.id)));
    } else {
        let plain = words(typed).0;
        let fits = projects.iter().filter(|it| !plain.is_empty() && fits(it.name, &plain).is_some());
        all.extend(fits.take(MOST).map(|it| Row::Project(it.id)));
        let mut found: Vec<PathBuf> = vec![];
        if far(nova, thing).is_none() {
            found.extend(folders::at(typed).into_iter().chain(folders::below(typed, MOST)));
            found.extend(nova.see::<Folders>().find(typed, MOST).into_iter().map(PathBuf::from));
        }
        for path in found {
            // One that is a project already is that one.
            let is = |it: &&nova_desk::Project| {
                it.folder.is_some_and(|folder| same(folder, &path.to_string_lossy())) && is_here(nova, it)
            };
            let row = projects.iter().find(is).map_or(Row::Folder(path.clone()), |it| Row::Project(it.id));
            if !all.contains(&row) {
                all.push(row);
            }
        }
        all.truncate(MOST);
    }
    all.push(Row::System);
    all
}

fn is_here(nova: &Nova, it: &nova_desk::Project) -> bool {
    nova.desk.computer_at(HERE).is_none_or(|here| it.computer.is_none_or(|name| name == here.name))
}

/// The name of the computer it is for, when that is another one: what lies on this disk is nothing to it.
fn far(nova: &Nova, thing: ThingId) -> Option<&str> {
    nova.desk.computer_for(thing).filter(|it| it.road.is_some_and(|road| road != HERE)).map(|it| it.name)
}

struct Chooser {
    at: NodeId,
    thing: ThingId,
    /// What it hangs on.
    place: String,
    first: bool,
}

impl Area for Chooser {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        if !news.any(|show| matches!(show, Show::List))
            && !news.own::<Typed>()
            && !news.own::<Folders>()
            && !news.own::<Gone>()
        {
            return;
        }
        let (thing, typed, place) = (self.thing, nova.see::<Typed>(), &*self.place);
        let mut all = rows(nova, thing);
        let at = typed.at.min(all.len() - 1);
        let last = all.len() - 1;
        all.pop();
        let (mut field, mut lit) = (NodeId::default(), None);
        ui!(retain doc, self.at =>
            <div class="folders" on:keydown={move |doc: &mut Document, ev: &mut Event| keys(doc, ev, thing)}>
                <label class="types models-find"><i:search/>
                    <input ref={&mut field} id="folders-words" class="models-field" placeholder="Find a folder" aria-label="Find a folder"
                        on:input={|doc: &mut Document, ev: &mut Event| typing(doc, ev, |n, words| *n.my() = Typed { words, at: 0 })}/>
                </label>
                <div class="folders-all scrolls" role="listbox" aria-label={NAME}>
                    for (i, row) in all.iter().enumerate(), key = key(row) {
                        <div>{|doc: &mut Document, host| {
                            let node = one(doc, host, nova, (thing, place), row, i == at);
                            if i == at { lit = Some(node); }
                            node
                        }}</div>
                    }
                    if all.is_empty() && !typed.words.trim().is_empty() {
                        <p class="models-none">{if far(nova, thing).is_some() { "No project has this name.".into() } else { nova.see::<Folders>().says() }}</p>
                    }
                </div>
                <div class="folders-system">{|doc: &mut Document, host| one(doc, host, nova, (thing, place), &Row::System, at == last)}</div>
            </div>
        );
        if std::mem::take(&mut self.first) {
            doc.focus(field);
        }
        if let Some(lit) = lit.filter(|_| news.own::<Typed>()) {
            doc.scroll_into_view(lit, ScrollBlock::Nearest);
        }
    }
}

fn key(row: &Row) -> String {
    match row {
        Row::Project(id) => id.to_string(),
        Row::Folder(path) => path.to_string_lossy().into_owned(),
        Row::System => String::new(),
    }
}

fn one(doc: &mut Document, at: NodeId, nova: &Nova, (thing, place): (ThingId, &str), row: &Row, lit: bool) -> NodeId {
    let (icon, name, wher) = match row {
        Row::Project(id) => {
            let Some(it) = nova.desk.project(*id) else { return at };
            let on = it.computer.filter(|_| !is_here(nova, &it)).map(|name| format!("on {name}"));
            (Icon::Folder, it.name.to_owned(), on.unwrap_or_else(|| it.folder.map(folders::lies).unwrap_or_default()))
        }
        Row::Folder(path) => {
            let whole = path.to_string_lossy();
            (Icon::Folder, names(&whole).next().unwrap_or(&whole).to_owned(), folders::lies(&whole))
        }
        Row::System => (
            Icon::ArrowRight,
            far(nova, thing).map_or(SYSTEM.into(), |name| format!("Folders on {name}")),
            String::new(),
        ),
    };
    let project = if let Row::Project(id) = row { Some(*id) } else { None };
    let chosen = project.is_some() && project == nova.desk.project_of(thing);
    let (row, place) = (row.clone(), place.to_owned());
    ui!(retain doc, at =>
        <div class="row folder-row" class:on={lit}>
            <button class="folder-one" role="option" tabindex="-1" aria-selected={lit.to_string()} aria-label={marks::listed(&[&name, &wher])} title={wher.clone()}
                on:click={press(move |n| takes(n, thing, &row))}>
                <i:{icon}/><span class="fades folder-name">{name}</span><span class="fades folder-where">{wher}</span>
                if chosen { <span class="folder-now"><i:check/></span> }
            </button>
            if let Some(id) = project {
                <button class="icon small project-more" title="What to do with it" aria-label="What to do with it" on:click={press(move |n| {
                    n.shut();
                    change::project(n, id, place.clone());
                })}><i:more-horizontal/></button>
            }
        </div>
    )
}

fn keys(doc: &mut Document, ev: &mut Event, thing: ThingId) {
    // On the dots Enter is for them.
    if doc.closest(ev.target, ".project-more").is_some() {
        return;
    }
    let does: fn(&mut Nova, ThingId) = match ev.key {
        Some(Key::Down) => |n, thing| step(n, thing, 1),
        Some(Key::Up) => |n, thing| step(n, thing, -1),
        Some(Key::Enter) => |n, thing| {
            let all = rows(n, thing);
            let at = n.see::<Typed>().at.min(all.len() - 1);
            takes(n, thing, &all[at]);
        },
        _ => return,
    };
    taken(ev);
    hand(doc, move |n| does(n, thing));
}

fn step(nova: &mut Nova, thing: ThingId, by: isize) {
    let last = rows(nova, thing).len() - 1;
    let typed = nova.my::<Typed>();
    typed.at = typed.at.min(last).saturating_add_signed(by).min(last);
}

fn takes(nova: &mut Nova, thing: ThingId, row: &Row) {
    nova.shut();
    match row {
        Row::Project(id) => take(nova, thing, *id),
        Row::Folder(path) => begin(nova, thing, path),
        Row::System => folder(nova, thing),
    }
}

/// The system's own window for it, or what the other computer says it has.
fn folder(nova: &mut Nova, thing: ThingId) {
    if super::elsewhere::open(nova, thing) {
        return;
    }
    let dialog = OpenDialog { pick: Pick::Directories, ..OpenDialog::default() };
    nova.choose(dialog, move |n, all| {
        if let Some(path) = all.first() {
            begin(n, thing, path);
        }
    });
}

/// Which computer it works on, and how there are more of them.
pub fn computers(nova: &mut Nova, thing: ThingId) {
    // By its road: two may have one name.
    let now = nova.desk.computer_for(thing).map(|it| it.road);
    let one = |i, it: Computer| {
        let on = now == Some(it.road);
        let line = choice(nova.desk.nick(i), on, move |n| n.act_then_type(|d| d.choose_computer(thing, i)));
        // Its sign stands where other menus have the tick, which ends the line here.
        let line = line.lead(marks::computer(it.made)).title(it.name);
        let gone = nova.desk.absent(i).filter(|it| !it.engine);
        let line = if let Some(it) = &gone { line.title(it.tells(crate::nova::now() - it.seen)) } else { line };
        let away = gone.is_some();
        let end = MenuChild::new(move |doc, at| {
            _ = ui!(retain doc, at => <span class="ends-away">if away { <span>{words::AWAY}</span> }if on { <i:{Icon::Check}/> }</span>);
        });
        if on || away { line.sub(end) } else { line }
    };
    let mut all: Vec<_> = nova.desk.own_computers().into_iter().map(|(i, c)| one(i, c)).collect();
    all.push(MenuItem::separator());
    all.push(item(Icon::Plus, "Add a computer", |n| control::open(n, control::List::Connected)));
    nova.menu(Under::Node(format!("computer-{thing}")), "Computer", all);
}

fn take(nova: &mut Nova, thing: ThingId, id: WorkspaceId) {
    let begun = nova.desk.thing(thing).is_some();
    nova.act_then_type(|d| {
        if begun {
            return d.move_to(thing, id);
        }
        d.choose_project(thing, id);
        if let Some(group) = d.group_here() {
            d.choose_group(thing, Some(group));
        }
    });
}

/// It is the project of a new thread from now on.
pub fn begin(nova: &mut Nova, thing: ThingId, path: &Path) {
    let id = of(nova, path);
    take(nova, thing, id);
}

/// The project of this folder. A new one when there is none.
pub fn of(nova: &mut Nova, path: &Path) -> WorkspaceId {
    nova.act(|d| d.project_for(0, path.to_string_lossy().into_owned()))
}

/// What is let go over the window, where no talk takes it: a folder begins a session there, and files one that has them. An
/// empty tab in front is that session.
pub fn tossed(nova: &mut Nova, all: Vec<PathBuf>) {
    let empty = if let View::New(thing) = nova.desk.front() {
        Some(thing).filter(|it| !pages::begins(nova, *it))
    } else {
        None
    };
    match &*all {
        [one]
            if let Some(thing) = empty
                && one.is_dir() =>
        {
            begin(nova, thing, one)
        }
        _ if let Some(thing) = empty => super::put(nova, thing, all),
        [one] if one.is_dir() => {
            let (project, group) = (of(nova, one), nova.desk.group_here());
            left::begin(nova, Some(project), group);
        }
        _ => {
            nova.act(|d| _ = d.new_tab(Strip::Agent));
            if let Some(thing) = nova.here() {
                super::put(nova, thing, all);
            }
        }
    }
}
