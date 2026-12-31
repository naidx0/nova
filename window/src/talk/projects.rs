//! Which folder a new thread works in.

use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use nova_desk::{Computer, HERE, Paper, Show, Strip, View, words};
use nova_model::files::{fits, names, same, words};
use nova_model::{Thing, ThingId, WorkspaceId};
use stencil_kit::MenuItem;
use stencil_kit::components::MenuChild;
use stencil_ui::{Document, Event, Key, NodeId, ScrollBlock, ui};
use stencil_window::system::{OpenDialog, Pick};

use super::folders::{self, Asked, Folders, Leads};
use crate::areas::Area;
use crate::float::Under;
use crate::left::{self, change};
use crate::news::News;
use crate::nova::{Nova, Post};
use crate::press::{choice, hand, item, press, soon, taken, typing};
use crate::start::Icon;
use crate::{control, marks, pages};

pub const NAME: &str = "Folders";
/// So many that are found stand there.
const MOST: usize = 8;
/// A disk that has not answered by then may never do it.
const SLOW: Duration = Duration::from_millis(300);
/// After this a path is tried again that could not be asked for, because the disk did not answer for others.
const AGAIN: Duration = Duration::from_secs(1);
#[cfg(target_os = "macos")]
const SYSTEM: &str = "Choose in Finder";
#[cfg(not(target_os = "macos"))]
const SYSTEM: &str = "Choose in Explorer";

#[derive(Clone, PartialEq)]
enum Row {
    Project(WorkspaceId),
    Folder(PathBuf),
    /// The system's own window for it.
    System,
}

/// What is typed, and what stands there for it.
#[derive(Default)]
struct Typed {
    words: String,
    thing: Option<ThingId>,
    /// What the last picture showed, without the line of the system.
    picture: RefCell<Vec<Row>>,
    /// The line that it lit, or to which the keys went since. Enter opens this one and no other.
    lit: RefCell<Option<Row>>,
    /// Somebody went to that line. Else the sheet lit it by itself.
    stepped: bool,
    /// An arrow or the pointer was at the list. From then on no line leaves its place.
    touched: bool,
    group: Option<String>,
    paths: Vec<PathBuf>,
    /// Nothing has the very path that is typed.
    missing: bool,
    /// Enter was pressed for that one. Until then nobody is told while something begins so: they are still typing it.
    refused: bool,
    /// The disk has not answered yet. Until then no line is lit by itself, and Enter waits for the very path.
    pending: bool,
    enter: bool,
    /// It takes so long that it is said.
    slow: bool,
    requests: Option<Sender<String>>,
    session: Arc<()>,
}

/// The projects whose folders are gone.
#[derive(Default)]
struct Gone {
    those: HashSet<WorkspaceId>,
    /// The disk has not said it yet. It is asked once at a time.
    asked: bool,
}

/// A disk that is away takes long to say so, so nobody waits for this one.
fn looks_for_gone(nova: &mut Nova) {
    if std::mem::replace(&mut nova.quiet::<Gone>().asked, true) {
        return;
    }
    let all = nova.desk.projects().into_iter().filter(|it| is_here(nova, it));
    let all: Vec<_> = all.filter_map(|it| Some((it.id, PathBuf::from(it.folder?)))).collect();
    let post = nova.post();
    std::thread::spawn(move || {
        let those: HashSet<_> = all.into_iter().filter(|(_, path)| !path.is_dir()).map(|it| it.0).collect();
        post.send(move |n: &mut Nova| {
            n.quiet::<Gone>().asked = false;
            if n.see::<Gone>().those != those {
                n.my::<Gone>().those = those;
            }
        });
    });
}

/// The disk says that these are gone, and nothing more after that.
#[cfg(test)]
pub fn is_gone(nova: &mut Nova, names: &[&str]) {
    let those = nova.desk.projects().iter().filter(|it| names.contains(&it.name)).map(|it| it.id).collect();
    *nova.my() = Gone { those, asked: true };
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
    show(nova, Some(thing), Under::Below(place.clone()), place, None);
}

pub fn open(nova: &mut Nova, group: Option<String>) {
    show(nova, None, Under::Window, String::new(), group);
}

fn show(nova: &mut Nova, thing: Option<ThingId>, under: Under, place: String, group: Option<String>) {
    *nova.my() = Typed { thing, group, ..Typed::default() };
    if far(nova, thing).is_none() {
        let here = nova.desk.projects().into_iter().filter(|it| is_here(nova, it));
        let known = here.filter_map(|it| it.folder.map(PathBuf::from)).collect();
        folders::look(nova, known);
        looks_for_gone(nova);
    }
    nova.sheet(under, NAME, move |_, at, _| Box::new(Chooser { at, thing, place: place.clone(), first: true }));
}

fn search(nova: &mut Nova, thing: Option<ThingId>, words: String) {
    let path = folders::is_path(&words) && far(nova, thing).is_none();
    let typed = nova.my::<Typed>();
    typed.words = words;
    typed.lit.take();
    // What stood there for another path stays until the disk answers.
    (typed.touched, typed.missing, typed.refused, typed.pending, typed.enter) = (false, false, false, path, false);
    typed.stepped = false;
    if !path {
        (typed.paths, typed.slow) = (vec![], false);
        return;
    }
    if typed.requests.is_none() {
        let (send, receive) = channel();
        typed.requests = Some(send);
        let session = typed.session.clone();
        let (post, data, asked) = (nova.post(), nova.data.clone(), nova.see::<Asked>().clone());
        std::thread::spawn(move || asks_the_disk(&receive, &session, &post, &data, &asked, thing));
    }
    let typed = nova.see::<Typed>();
    if let Some(send) = &typed.requests {
        let _ = send.send(typed.words.clone());
    }
}

/// One path after the other, the last one that was typed. One that does not answer holds up no other.
fn asks_the_disk(
    receive: &Receiver<String>,
    session: &Arc<()>,
    post: &Post,
    data: &Path,
    asked: &Asked,
    thing: Option<ThingId>,
) {
    let waits = |n: &Nova, session: &Arc<()>| {
        let typed = n.see::<Typed>();
        n.is_open(NAME) && typed.pending && Arc::ptr_eq(session, &typed.session)
    };
    let is_slow = || {
        let of = session.clone();
        post.send(move |n| {
            if waits(n, &of) {
                n.my::<Typed>().slow = true;
            }
        });
    };
    // One that could not be asked yet.
    let mut held: Option<String> = None;
    loop {
        let first = match &held {
            None => receive.recv().ok(),
            Some(words) => match receive.recv_timeout(AGAIN) {
                Err(RecvTimeoutError::Timeout) => Some(words.clone()),
                new => new.ok(),
            },
        };
        let Some(first) = first else { return };
        let words = receive.try_iter().last().unwrap_or(first);
        let Some(question) = asked.may(&words, data) else {
            if held.replace(words).is_none() {
                is_slow();
            }
            continue;
        };
        held = None;
        let (over, answered) = channel::<()>();
        let (answers, of, data) = (post.clone(), session.clone(), data.to_owned());
        std::thread::spawn(move || {
            question.goes_down();
            let Leads { its, missing, all } = folders::completion(&words, &data, MOST);
            drop(question);
            answers.send(move |n| {
                if !waits(n, &of) || n.see::<Typed>().words != words {
                    return;
                }
                let typed = n.my::<Typed>();
                typed.paths = all;
                (typed.touched, typed.missing, typed.pending, typed.slow) = (false, missing, false, false);
                let enters = std::mem::take(&mut typed.enter);
                typed.refused = missing && enters;
                // An arrow may have gone to a line that is not there any more.
                let lit = typed.lit.take();
                let lit = lit.filter(|it| rows(n, thing).contains(it));
                let typed = n.quiet::<Typed>();
                typed.stepped &= lit.is_some();
                typed.lit.replace(lit);
                if let Some(path) = its.filter(|_| enters) {
                    takes(n, thing, &Row::Folder(path));
                }
            });
            drop(over);
        });
        if answered.recv_timeout(SLOW) == Err(RecvTimeoutError::Timeout) {
            is_slow();
        }
    }
}

/// What stands there. From the list of sessions where one worked last, and then repositories. A session begins with the
/// project it already has, and a name with the projects that are called so. The system's own is always last.
fn rows(nova: &Nova, thing: Option<ThingId>) -> Vec<Row> {
    let query = nova.see::<Typed>();
    let typed = query.words.trim();
    let mut projects = match thing {
        Some(id) => nova.desk.projects_near(id),
        None => nova.desk.projects().into_iter().filter(|it| it.folder.is_some() && is_here(nova, it)).collect(),
    };
    projects.retain(|it| !nova.see::<Gone>().those.contains(&it.id));
    let mut last: HashMap<_, _> = HashMap::new();
    // The lists of the desk leave out what stands in a tab, and that is where one works. A helper and a run of a routine work
    // where nobody has to have been.
    let own = |it: &&Thing| it.is_thread() && !it.inside && it.from.is_none() && !nova.desk.by_itself(it);
    for it in nova.desk.things().filter(own) {
        let at = last.entry(it.workspace).or_insert(it.touched);
        *at = it.touched.max(*at);
    }
    // The newest first, and then the one that was used last.
    projects.reverse();
    let now = thing.filter(|_| typed.is_empty()).and_then(|id| nova.desk.project_of(id));
    projects.sort_by_key(|it| (now.is_some_and(|now| it.id != now), Reverse(last.get(&it.id).copied())));
    // One that is a project already is that one.
    let line = |path: &Path| {
        let is = |it: &&nova_desk::Project| {
            it.folder.is_some_and(|folder| same(folder, &path.to_string_lossy())) && is_here(nova, it)
        };
        projects.iter().find(is).map_or_else(|| Row::Folder(path.into()), |it| Row::Project(it.id))
    };
    let folders = nova.see::<Folders>();
    let mut found = vec![];
    if query.pending {
        // Only what stands there.
    } else if typed.is_empty() {
        // Those that nobody worked in come last, and a session has them all.
        let used = projects.partition_point(|it| thing.is_some() || last.contains_key(&it.id));
        found.extend(projects[..used].iter().map(|it| Row::Project(it.id)));
        if thing.is_none() {
            // Some of these are among them.
            found.extend(folders.recent(2 * MOST).map(|it| line(Path::new(it))));
        }
        found.extend(projects[used..].iter().map(|it| Row::Project(it.id)));
    } else if folders::is_path(typed) {
        found.extend(query.paths.iter().map(|it| line(it)));
    } else {
        let plain = words(typed).0;
        let fits = projects.iter().filter(|it| !plain.is_empty() && fits(it.name, &plain).is_some());
        found.extend(fits.take(MOST).map(|it| Row::Project(it.id)));
        if far(nova, thing).is_none() {
            found.extend(folders.find(typed, MOST).into_iter().map(|it| line(Path::new(it))));
        }
    }
    let most = if typed.is_empty() && thing.is_some() { usize::MAX } else { MOST };
    let there = |row: &Row| match row {
        Row::Folder(path) => Some(line(path)),
        Row::Project(id) => projects.iter().any(|it| it.id == *id).then(|| row.clone()),
        Row::System => None,
    };
    let mut all = vec![];
    if query.touched || query.pending {
        for row in query.picture.borrow().iter().filter_map(there) {
            if !all.contains(&row) {
                all.push(row);
            }
        }
    }
    for row in found {
        if all.len() < most && !all.contains(&row) {
            all.push(row);
        }
    }
    // What is lit stays in sight, also where others come before it.
    if let Some(row) = query.lit.borrow().as_ref().and_then(there).filter(|it| !all.contains(it)) {
        all.truncate(most - 1);
        all.push(row);
    }
    all.push(Row::System);
    all
}

/// Which of them is lit. By itself it is the first one, and from then on that very line. When it goes away the first one is
/// lit again, and one sees it before Enter opens it. But when somebody went to that line none is lit then, so Enter opens
/// nothing else.
fn lit(nova: &Nova, all: &[Row]) -> Option<usize> {
    let typed = nova.see::<Typed>();
    if let Some(lit) = &*typed.lit.borrow() {
        let at = all.iter().position(|it| it == lit);
        if at.is_some() || typed.stepped {
            return at;
        }
    }
    (!typed.pending && !typed.missing && !(all.len() == 1 && looks(nova))).then_some(0)
}

/// Whether the walk through the disk can still find something for what is typed.
fn looks(nova: &Nova) -> bool {
    let typed = nova.see::<Typed>();
    nova.see::<Folders>().walks() && far(nova, typed.thing).is_none() && !folders::is_path(&typed.words)
}

/// What the picture shows, and which line of it is lit. It is kept: what somebody does next they do to what they saw.
fn pictured(nova: &Nova, thing: Option<ThingId>) -> (Vec<Row>, Option<usize>) {
    let all = rows(nova, thing);
    let (at, typed) = (lit(nova, &all), nova.see::<Typed>());
    if let Some(at) = at {
        typed.lit.replace(Some(all[at].clone()));
    }
    typed.picture.replace(all[..all.len() - 1].to_vec());
    (all, at)
}

/// Why there is nothing, or nothing yet.
fn why(nova: &Nova, thing: Option<ThingId>, nothing: bool) -> Option<String> {
    let typed = nova.see::<Typed>();
    let empty = typed.words.trim().is_empty();
    if typed.pending {
        typed.slow.then(|| "Looking.".into())
    } else if typed.missing {
        (nothing || typed.refused).then(|| "This folder is not there.".into())
    } else if !nothing || empty && !looks(nova) {
        None
    } else if far(nova, thing).is_some() {
        Some("No project has this name.".into())
    } else if folders::is_share(&typed.words) {
        Some("Choose this folder in Explorer.".into())
    } else {
        Some(nova.see::<Folders>().says())
    }
}

fn is_here(nova: &Nova, it: &nova_desk::Project) -> bool {
    nova.desk.computer_at(HERE).is_none_or(|here| it.computer.is_none_or(|name| name == here.name))
}

/// The name of the computer it is for, when that is another one: what lies on this disk is nothing to it.
fn far(nova: &Nova, thing: Option<ThingId>) -> Option<&str> {
    nova.desk.computer_for(thing?).filter(|it| it.road.is_some_and(|road| road != HERE)).map(|it| it.name)
}

struct Chooser {
    at: NodeId,
    thing: Option<ThingId>,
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
        let (thing, place) = (self.thing, &*self.place);
        let (mut all, at) = pictured(nova, thing);
        let last = all.len() - 1;
        all.pop();
        let why = why(nova, thing, all.is_empty());
        // Below it stands what begins so.
        let (missing, why) = if nova.see::<Typed>().missing { (why, None) } else { (None, why) };
        let (mut field, mut seen) = (NodeId::default(), None);
        ui!(retain doc, self.at =>
            <div class="folders" on:keydown={move |doc: &mut Document, ev: &mut Event| keys(doc, ev, thing)}>
                <label class="types models-find"><i:search/>
                    <input ref={&mut field} id="folders-words" class="models-field" placeholder="Find a folder" aria-label="Find a folder"
                        on:input={move |doc: &mut Document, ev: &mut Event| typing(doc, ev, move |n, words| search(n, thing, words))}/>
                </label>
                <div class="folders-all scrolls" role="listbox" aria-label={NAME}
                    on:pointermove={|doc: &mut Document, _: &mut Event| soon(doc, touches)} on:wheel={|doc: &mut Document, _: &mut Event| soon(doc, touches)}>
                    if let Some(words) = missing {
                        <p class="models-none">{words}</p>
                    }
                    for (i, row) in all.iter().enumerate(), key = key(row) {
                        <div>{|doc: &mut Document, host| {
                            let node = one(doc, host, nova, (thing, place), row, at == Some(i));
                            if at == Some(i) { seen = Some(node); }
                            node
                        }}</div>
                    }
                    if let Some(words) = why {
                        <p class="models-none">{words}</p>
                    }
                </div>
                <div class="folders-system">{|doc: &mut Document, host| one(doc, host, nova, (thing, place), &Row::System, at == Some(last))}</div>
            </div>
        );
        if std::mem::take(&mut self.first) {
            doc.focus(field);
        }
        if let Some(seen) = seen.filter(|_| news.own::<Typed>()) {
            doc.scroll_into_view(seen, ScrollBlock::Nearest);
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

fn one(
    doc: &mut Document,
    at: NodeId,
    nova: &Nova,
    (thing, place): (Option<ThingId>, &str),
    row: &Row,
    lit: bool,
) -> NodeId {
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
    let chosen = project.is_some() && project == thing.and_then(|id| nova.desk.project_of(id));
    let (row, place) = (row.clone(), place.to_owned());
    ui!(retain doc, at =>
        <div class="row folder-row" class:on={lit}>
            <button class="folder-one" role="option" tabindex="-1" aria-selected={lit.to_string()} aria-label={marks::listed(&[&name, &wher])} title={wher.clone()}
                on:click={press(move |n| takes(n, thing, &row))}>
                <i:{icon}/><span class="fades folder-name">{name}</span><span class="fades folder-where">{wher}</span>
                if chosen { <span class="folder-now"><i:check/></span> }
            </button>
            if let Some(id) = project.filter(|_| thing.is_some()) {
                <button class="icon small project-more" title="What to do with it" aria-label="What to do with it" on:click={press(move |n| {
                    n.shut();
                    change::project(n, id, place.clone());
                })}><i:more-horizontal/></button>
            }
        </div>
    )
}

fn keys(doc: &mut Document, ev: &mut Event, thing: Option<ThingId>) {
    // On the dots Enter is for them.
    if doc.closest(ev.target, ".project-more").is_some() {
        return;
    }
    let does: fn(&mut Nova, Option<ThingId>) = match ev.key {
        Some(Key::Down) => |n, thing| step(n, thing, 1),
        Some(Key::Up) => |n, thing| step(n, thing, -1),
        Some(Key::Enter) => enter,
        _ => return,
    };
    taken(ev);
    hand(doc, move |n| does(n, thing));
}

fn step(nova: &mut Nova, thing: Option<ThingId>, by: isize) {
    let all = rows(nova, thing);
    let last = all.len() - 1;
    let at = nova.see::<Typed>().lit.borrow().as_ref().and_then(|lit| all.iter().position(|it| it == lit));
    let at = at.map_or(if by > 0 { 0 } else { last }, |at| at.saturating_add_signed(by).min(last));
    let typed = nova.my::<Typed>();
    (typed.lit, typed.touched, typed.enter) = (RefCell::new(Some(all[at].clone())), true, false);
    typed.stepped = true;
}

fn touches(nova: &mut Nova) {
    nova.quiet::<Typed>().touched = true;
}

fn enter(nova: &mut Nova, thing: Option<ThingId>) {
    // What would be lit only in the next picture nobody has seen yet.
    let lit = nova.see::<Typed>().lit.borrow().clone();
    match lit.filter(|it| rows(nova, thing).contains(it)) {
        Some(row) => takes(nova, thing, &row),
        None => {
            let typed = nova.my::<Typed>();
            (typed.enter, typed.refused) = (typed.pending, typed.missing);
        }
    }
}

fn takes(nova: &mut Nova, thing: Option<ThingId>, row: &Row) {
    let group = nova.see::<Typed>().group.clone();
    nova.shut();
    let apply = move |n: &mut Nova, id| match thing {
        Some(thing) => take(n, thing, id),
        None => left::begin(n, Some(id), group),
    };
    match row {
        Row::Project(id) => apply(nova, *id),
        Row::Folder(path) => {
            let id = of(nova, path);
            apply(nova, id);
        }
        Row::System => {
            if thing.is_some_and(|thing| super::elsewhere::open(nova, thing)) {
                return;
            }
            let dialog = OpenDialog { pick: Pick::Directories, ..OpenDialog::default() };
            nova.choose(dialog, move |n, all| {
                if let Some(path) = all.first() {
                    let id = of(n, path);
                    apply(n, id);
                }
            });
        }
    }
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
<<<<<<< the-base
    all.push(item(Icon::Plus, "Add a computer", |n| control::open(n, control::List::Connected)));
||||||| b5c282f18e
    all.push(item(Icon::Laptop, "Add a computer", |n| control::open(n, control::List::Connected)));
=======
    all.push(item(crate::marks::computer(Default::default()), "Add a computer", |n| {
        control::open(n, control::List::Connected)
    }));
>>>>>>> as-it-was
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
