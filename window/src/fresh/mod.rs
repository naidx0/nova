//! A new tab is a box. As long as it is empty, what one could go on with stands under it, and while one types what Enter
//! will do with it: a page, a command, a folder, or an agent. The likeliest is first, and Down means another.

use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use nova_desk::{HERE, Need, View, words};
use nova_model::ThingId;
use stencil_ui::{Document, Event, Key, NodeId, Sheet, sheet, ui};

use crate::nova::{Nova, box_id, now};
use crate::pages::{self, Hit, Is};
use crate::press::{focus, opens, press, soon};
use crate::start::Icon;
use crate::talk::{self, folders, models, projects};
use crate::top::{self, bundles};
use crate::{control, marks, panes, plugs, terminal};

pub mod runs;
#[cfg(test)]
mod tests;

pub const SHEET: Sheet = sheet!("fresh.css");

/// So many that wait stand there, and so many to go on with.
const WAITS: usize = 3;
const LATELY: usize = 5;
/// More ways than this nobody reads while they type, and more pages before one types.
const WAYS: usize = 5;
const PAGES: usize = 8;
const TALKS: usize = 2;

/// What can be done with what is typed.
#[derive(Clone, Debug, PartialEq)]
pub enum Way {
    Ask,
    Run(String),
    Folder(PathBuf),
    Page(Hit),
    /// A session with these words in its name.
    Talk(ThingId),
}

/// The person means this one, and not the first. An agent stays meant while the words go on. And whether it is meant only
/// because they took away what was written for them: then only until they type on.
#[derive(Default)]
pub struct Meant(Option<(ThingId, Way)>, bool);

/// The likeliest first. In doubt it is for an agent.
pub fn ways(nova: &Nova, thing: ThingId) -> Vec<Way> {
    if pages::begins(nova, thing) {
        return pages::all(nova, thing).into_iter().take(PAGES).map(Way::Page).collect();
    }
    let paper = nova.desk.paper(thing);
    let typed = paper.text.trim();
    if typed.is_empty() || !paper.files.is_empty() || nova.desk.thing(thing).is_some() {
        return vec![];
    }
    // Half a name that begins a site one knows means that site, as in every browser.
    let begins = |hit: &Hit| pages::bare(&hit.address).to_lowercase().starts_with(&typed.to_lowercase());
    let (sure, other): (Vec<_>, Vec<_>) =
        pages::fits(nova, thing).into_iter().partition(|it| it.is == Is::Typed || begins(it));
    // A file of the project is meant before a site that would be called so: `README.md`.
    let file = file(nova, thing, typed);
    let sure = sure.into_iter().filter(|it| file.is_none() || it.is != Is::Typed);
    let mut sure = file.iter().cloned().chain(sure).map(Way::Page);
    let run = terminal::command(typed).map(|it| Way::Run(it.into()));
    let folder = folders::at(typed).map(Way::Folder);
    let first: Vec<_> = folder.into_iter().chain(run).chain(sure.next()).collect();
    let mut two: Vec<_> = [Way::Ask].into_iter().chain(pages::look(nova, typed).map(Way::Page)).collect();
    // Behind a command or an address an agent comes first.
    if first.is_empty() && nova.desk.is_search(typed) {
        two.reverse();
    }
    // One or two letters would mean nearly all of them.
    let talks = if typed.chars().count() > 2 { nova.desk.talks_named(typed) } else { vec![] };
    let talks = talks.into_iter().take(TALKS).map(Way::Talk);
    let mut all: Vec<_> =
        first.into_iter().chain(two).chain(talks).chain(sure).chain(other.into_iter().map(Way::Page)).collect();
    all.truncate(WAYS);
    all
}

/// It leads nowhere out of the folder where it begins. This is asked at every letter, and to look for `//server/x` waits
/// for the network.
fn stays(path: &str) -> bool {
    Path::new(path).components().all(|it| matches!(it, Component::Normal(_) | Component::CurDir))
}

/// The file in the project of this tab that these words are the path of, on this computer.
fn file(nova: &Nova, thing: ThingId, typed: &str) -> Option<Hit> {
    let project = nova.desk.project(nova.desk.project_of(thing)?)?;
    let here = nova.desk.computer_at(HERE)?;
    if !typed.contains(['.', '/']) || !stays(typed) || project.computer.is_some_and(|it| it != here.name) {
        return None;
    }
    let there = Path::new(project.folder?).join(typed);
    let (address, name) = there.is_file().then(|| nova_model::files::there(&there))??;
    Some(Hit { is: Is::Typed, address, name })
}

fn is_look(way: &Way) -> bool {
    matches!(way, Way::Page(hit) if hit.is == Is::Look)
}

/// What Tab means instead: the web, when it would be an agent, and else an agent.
fn other(ways: &[Way], now: usize) -> Option<usize> {
    let asks = ways.get(now) == Some(&Way::Ask);
    ways.iter().position(|way| if asks { is_look(way) } else { *way == Way::Ask })
}

fn at(nova: &Nova, thing: ThingId, ways: &[Way]) -> usize {
    let meant = nova.see::<Meant>().0.as_ref().filter(|it| it.0 == thing);
    meant.and_then(|it| ways.iter().position(|way| *way == it.1 || is_look(way) && is_look(&it.1))).unwrap_or(0)
}

pub fn changed(news: &crate::news::News) -> bool {
    news.own::<Meant>() || news.own::<runs::Still>() || news.own::<runs::Whole>()
}

/// Down and Up in the box.
pub fn step(nova: &mut Nova, thing: ThingId, down: bool) {
    let ways = ways(nova, thing);
    let now = at(nova, thing, &ways);
    means(nova, thing, ways, if down { now + 1 } else { now.saturating_sub(1) });
}

/// Tab in the box.
pub fn turn(nova: &mut Nova, thing: ThingId) {
    let ways = ways(nova, thing);
    if let Some(to) = other(&ways, at(nova, thing, &ways)) {
        means(nova, thing, ways, to);
    }
}

fn means(nova: &mut Nova, thing: ThingId, ways: Vec<Way>, to: usize) {
    if let Some(way) = ways.into_iter().nth(to) {
        // The first one is what is meant without a word.
        *nova.my::<Meant>() = Meant((to > 0).then_some((thing, way)), false);
    }
}

/// The likeliest is a page: its site is near when Enter comes.
pub fn nears(nova: &mut Nova, thing: ThingId) {
    if let Some(Way::Page(hit)) = ways(nova, thing).into_iter().next() {
        pages::near(nova, &hit.address);
    }
}

/// The likeliest is a page whose address begins so: the rest of it stands there already. `was`: what stood there before.
pub fn completes(nova: &mut Nova, thing: ThingId, was: &str) {
    if nova.desk.thing(thing).is_some() {
        return;
    }
    let ways = ways(nova, thing);
    let hit = ways.first().and_then(|way| if let Way::Page(hit) = way { Some(hit) } else { None });
    let typed = nova.desk.paper(thing).text.to_owned();
    if pages::turns_down(was, &typed, hit) {
        if let Some(look) = ways.iter().find(|it| is_look(it)) {
            *nova.my::<Meant>() = Meant(Some((thing, look.clone())), true);
        }
    } else if nova.see::<Meant>().1 {
        forget(nova);
    }
    pages::completes(nova, box_id(thing), was, &typed, hit);
}

/// Nothing is typed any more, so nothing is meant.
pub fn forget(nova: &mut Nova) {
    if nova.see::<Meant>().0.is_some() {
        *nova.my::<Meant>() = Meant::default();
    }
}

/// Enter. False when it is for an agent.
pub fn goes(nova: &mut Nova, thing: ThingId) -> bool {
    let ways = ways(nova, thing);
    let way = ways.get(at(nova, thing, &ways)).cloned();
    forget(nova);
    let either = |way: &Way| *way == Way::Ask || is_look(way);
    if !pages::begins(nova, thing)
        && let Some(way) = way.as_ref().filter(|way| either(way) && ways.first().is_some_and(either))
    {
        nova.act(|d| d.searched(thing, is_look(way)));
    }
    match way {
        None | Some(Way::Ask) => return false,
        Some(Way::Run(command)) => terminal::start(nova, thing, Some(command)),
        Some(Way::Page(hit)) => pages::takes(nova, thing, hit),
        Some(Way::Talk(id)) => {
            nova.act(|d| d.typed(thing, ""));
            nova.act_then_type(|d| d.go(View::Thing(id)));
        }
        Some(Way::Folder(path)) => {
            nova.act(|d| d.typed(thing, ""));
            projects::begin(nova, thing, &path);
        }
    }
    true
}

fn beside(nova: &Nova, thing: ThingId) -> Option<ThingId> {
    nova.desk.side_for(thing).filter(|_| nova.desk.paper(thing).text.trim().is_empty())
}

/// What waits for the person, and what they can go on with.
fn sessions(nova: &Nova) -> (Vec<ThingId>, Vec<ThingId>) {
    let asks = nova.desk.needs().iter().filter_map(|it| if let Need::Asks(id) = it { Some(*id) } else { None });
    let waits: Vec<_> = asks.take(WAITS).collect();
    let lately = nova.desk.threads().iter().copied().filter(|it| !waits.contains(it)).take(LATELY).collect();
    (waits, lately)
}

/// Whether this new tab shows this session by itself.
pub fn shows(nova: &Nova, new: ThingId, id: ThingId) -> bool {
    let (waits, lately) = sessions(nova);
    (waits.contains(&id) || lately.contains(&id)) && ways(nova, new).is_empty() && beside(nova, new).is_none()
}

/// Under the box.
pub fn draw(doc: &mut Document, at_: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let ways = ways(nova, thing);
    let meant = at(nova, thing, &ways);
    let web = pages::begins(nova, thing);
    let turns = other(&ways, meant).filter(|_| !web);
    let side = beside(nova, thing);
    let blank = nova.desk.paper(thing).text.is_empty();
    let (waits, lately) = sessions(nova);
    ui!(retain doc, at_ =>
        <div class="others" on:keydown={move |doc: &mut Document, ev: &mut Event| walks(doc, ev, thing)}>
            if let Some(talk) = side {
                {|doc: &mut Document, at| runs::draw(doc, at, nova, thing, talk)}
            }
            // Also over what a page is offered: it is the way back.
            if side.is_none() && (ways.is_empty() || web && nova.desk.paper(thing).text.is_empty()) {
                {|doc: &mut Document, at| kinds(doc, at, nova, thing)}
            }
            if ways.is_empty() && side.is_none() {
                for (name, its) in [("Needs you", &waits), ("Go on with", &lately)].into_iter().filter(|it| !it.1.is_empty()), key = name {
                    <div class="lasts" role="group" aria-label={name}>
                        <h3 class="head">{name}</h3>
                        for id in its.iter().copied(), key = id.0 { <div>{|doc: &mut Document, at| last(doc, at, nova, id, false, "")}</div> }
                    </div>
                }
                {|doc: &mut Document, at| closed(doc, at, nova, thing, None, &[&waits[..], &lately].concat())}
                {|doc: &mut Document, at| bundles::kept(doc, at, nova)}
                {|doc: &mut Document, at| pages::bookmarks(doc, at, nova, thing)}
            }
            if !ways.is_empty() {
                <div class="ways" role="group" aria-label="What Enter does">
                    for (i, way, to) in ways.iter().enumerate().map(|(i, way)| (i, way, site(way))), key = i {
                        <div on:pointermove={move |doc: &mut Document, _: &mut Event| { let to = to.clone(); soon(doc, move |n| pages::near(n, &to)) }}>{|doc: &mut Document, at| one(doc, at, nova, thing, way, if turns == Some(i) { "Tab" } else if i == meant { "Enter" } else if i == meant + 1 { "Down" } else { "" })}</div>
                    }
                </div>
                if blank && side.is_none() { {|doc: &mut Document, at| closed(doc, at, nova, thing, None, &[])} }
                if blank {
                    {|doc: &mut Document, at| bundles::kept(doc, at, nova)}
                    {|doc: &mut Document, at| pages::bookmarks(doc, at, nova, thing)}
                }
            }
            if side.is_some() { {|doc: &mut Document, at| closed(doc, at, nova, thing, side, &[])} }
        </div>
    )
}

/// What the person closed, the last one first: a press opens it as it was, in place of the new tab. `beside`: only what
/// stood beside this session. `named`: these stand on the page already.
fn closed(
    doc: &mut Document,
    at: NodeId,
    nova: &Nova,
    new: ThingId,
    beside: Option<ThingId>,
    named: &[ThingId],
) -> NodeId {
    let mut all = nova.desk.closed_lately(beside);
    all.retain(|it| !matches!(it.view, View::Thing(id) if named.contains(&id)));
    if all.is_empty() {
        // Without a place of its own nobody meets a list of nothing, and no gap says that there is one.
        return ui!(retain doc, at => <i class="away"></i>);
    }
    ui!(retain doc, at =>
        <div class="lasts closed" role="group" aria-label="Recently closed">
            <h3 class="head">"Recently closed"</h3>
            for it in all.iter(), key = it.tab {
                <div>{|doc: &mut Document, at| {
                    let (tab, view) = (it.tab, it.view);
                    let name = panes::called(nova, view);
                    let of = it.beside.filter(|_| beside.is_none()).map(|it| panes::called(nova, View::Thing(it)));
                    pages::leads(
                        doc,
                        at,
                        false,
                        |doc, at| ui!(retain doc, at => <span class="goes-picture">{|doc: &mut Document, at| top::sign(doc, at, nova, view, false)}</span>),
                        [&name, of.as_deref().unwrap_or("")],
                        it.when.map_or(pages::End::says(""), pages::End::Ago),
                        opens(move |n| n.act_then_type(|d| {
                            d.open_closed(tab);
                            d.leaves(new);
                        })),
                    )
                }}</div>
            }
        </div>
    )
}

/// What it can be, for who would rather press. Also where nobody can answer: none of them but one needs an agent.
pub fn kinds(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let web = pages::begins(nova, thing);
    // There is no box then to say which project was chosen.
    let paper = nova.desk.paper(thing);
    let project = projects::chosen(&paper).filter(|_| crate::first::minute(nova, thing).is_some());
    type Does = fn(&mut Nova, ThingId);
    type One<'a> = (String, Icon, &'a str, Rc<dyn Fn(&mut Nova, ThingId)>);
    let one = |id: &str, icon, name, does: Does| -> One { (id.into(), icon, name, Rc::new(does)) };
    let mut all = vec![
        one(
            "new-page",
            Icon::Globe,
            "Page",
            |n, thing| {
                if pages::begins(n, thing) { n.focus_box() } else { pages::begin(n) }
            },
        ),
        // Where the box is for one already, this is about which.
        one("new-agent", Icon::MessageSquare, "Agent", |n, thing| {
            let was = pages::begins(n, thing);
            let thing = if was { pages::turns_back(n, thing) } else { thing };
            // Nobody can answer: how to get one stands there, and all that there are is one press more.
            match crate::first::minute(n, thing) {
                Some(_) if was => {}
                Some(_) => control::connected::all_agents(n),
                None => models::open(n, thing),
            }
        }),
        one("new-terminal", Icon::Terminal, "Terminal", |n, thing| terminal::start(n, thing, None)),
        one("new-project", Icon::Folder, project.unwrap_or("Project"), |n, thing| {
            projects::choose(n, thing, "new-project".into())
        }),
    ];
    let plugs = plugs::PLUGS.iter().map(|it| -> One {
        let is = it.is();
        (format!("new-{}", it.key), it.icon, is.name, Rc::new(|n, thing| plugs::begin(n, thing, is)))
    });
    all.splice(3..3, plugs);
    // What the box is for as it stands.
    let is_for = |id: &str| match id {
        "new-page" => Some(web),
        "new-agent" => Some(!web),
        _ => None,
    };
    ui!(retain doc, at =>
        <div class="kinds" role="group" aria-label="A new tab for">
            for (id, icon, name, does) in all, key = id.clone() {
                <button id={id.clone()} class="act bare kind" class:on={is_for(&id) == Some(true)} aria-pressed={is_for(&id).map(|it| it.to_string())} on:click={press(move |n| does(n, thing))}><i:{icon}/><span>{name}</span></button>
            }
        </div>
    )
}

/// Where a press on it leads, which is likely to come once the pointer moves there. A row that comes under a pointer that lies still means nothing.
fn site(way: &Way) -> String {
    if let Way::Page(hit) = way { hit.address.clone() } else { String::new() }
}

/// `key`: what brings it. Enter is for the one that is meant.
fn one(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, way: &Way, key: &str) -> NodeId {
    let meant = key == "Enter";
    let paper = nova.desk.paper(thing);
    let project = projects::chosen(&paper).unwrap_or("");
    let (icon, first, second) = match way {
        Way::Page(hit) => return pages::offer(doc, at, nova, thing, hit, meant, key),
        Way::Talk(id) => return last(doc, at, nova, *id, meant, key),
        Way::Ask if paper.model.is_empty() => (Icon::MessageSquare, "Ask an agent".into(), project.into()),
        Way::Ask => (Icon::MessageSquare, format!("Ask {}", paper.model), project.into()),
        Way::Run(command) => (Icon::Terminal, format!("Run {command}"), String::from("in a terminal")),
        Way::Folder(path) => {
            let name = path.file_name().map_or_else(|| path.to_string_lossy(), |it| it.to_string_lossy());
            (Icon::Folder, format!("Work in {name}"), path.to_string_lossy().into_owned())
        }
    };
    let does = way.clone();
    pages::leads(
        doc,
        at,
        meant,
        |doc, at| ui!(retain doc, at => <span class="goes-picture"><i:{icon}/></span>),
        [&first, &second],
        pages::End::says(key),
        press(move |n| {
            *n.my::<Meant>() = Meant(Some((thing, does.clone())), false);
            talk::send(n, thing, None);
        }),
    )
}

/// A session: what it is called, what it waits for or where it is, and when it was last heard of, or the key that brings it.
fn last(doc: &mut Document, at: NodeId, nova: &Nova, id: ThingId, meant: bool, key: &str) -> NodeId {
    let Some(it) = nova.desk.entry(id) else { return at };
    let waits = nova.desk.waits_for(id);
    let project = if it.project == words::NO_PROJECT { "" } else { it.project };
    let second = waits.map_or(project, |it| if it.text.is_empty() { it.short } else { it.text });
    let picture = |doc: &mut Document, at| ui!(retain doc, at => <span class="goes-picture">{|doc: &mut Document, at| marks::draw(doc, at, it.sign, marks::kind(it.kind))}</span>);
    let end = if key.is_empty() { pages::End::of(&it) } else { pages::End::says(key) };
    pages::leads(
        doc,
        at,
        meant,
        picture,
        [it.name, second],
        end,
        opens(move |n| n.act_then_type(|d| d.go(View::Thing(id)))),
    )
}

/// The keys go from line to line, and over the first one back into the box.
fn walks(doc: &mut Document, ev: &mut Event, thing: ThingId) {
    let down = match ev.key {
        Some(Key::Down) => true,
        Some(Key::Up) => false,
        _ => return,
    };
    let all = doc.query_all_in(ev.current, ".goes").unwrap_or_default();
    let now = doc.closest(ev.target, ".goes").and_then(|it| all.iter().position(|node| *node == it));
    let to = if down { Some(now.map_or(0, |now| now + 1)) } else { now.and_then(|now| now.checked_sub(1)) };
    ev.prevent();
    match to {
        Some(to) => all.get(to).into_iter().for_each(|node| doc.focus(*node)),
        None => _ = focus(doc, &box_id(thing)),
    }
}
