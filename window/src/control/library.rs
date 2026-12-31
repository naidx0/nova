//! What agents made for the person: files, pages, pictures, tables, charts, the newest first. In the Inbox it is that of all
//! sessions and computers, with a line to find something and what is looked for by kind and project. Beside Nova's talk it
//! is what Nova and its errands made. The rows are the same.

use std::collections::BTreeSet;
use std::rc::Rc;

use nova_desk::{Desk, Strip, words};
use nova_model::{Kind, Made, Piece, Profile, ThingId, files, tools::Shape};
use stencil_ui::{Document, NodeId, ui};

use super::{Page, change, row::Entry};
use crate::clock;
use crate::files as shown;
use crate::float::Under;
use crate::invites::Invites;
use crate::nova::Nova;
use crate::press::{choice, opens, press};
use crate::start::Icon;

/// So many stand there at first: beside the talk, where with more there is a line to find one, and in the Inbox.
const FEW: usize = 10;
const MANY: usize = 40;

#[derive(Default)]
pub struct Library {
    find: String,
    /// So many more than at first.
    more: usize,
    kind: Option<&'static str>,
    project: Option<String>,
    /// Of this one all versions show.
    open: Option<nova_model::PieceId>,
}

const NOTHING: Invites = Invites {
    member: "files",
    sign: Icon::Folder,
    name: "Nothing made yet",
    says: "What agents make for you is kept here",
    begins: "Ask for something",
};

type All<'a> = Vec<(usize, &'a Piece)>;

fn types(nova: &mut Nova, text: &str) {
    change(nova, |page, d| {
        (page.library.find, page.library.more) = (text.into(), 0);
        d.find_made(text);
    });
}

fn finds(doc: &mut Document, at: NodeId, page: &Page) -> NodeId {
    ui!(retain doc, at => <div class="centre-new">{|doc: &mut Document, at|
        Entry { id: "find-made", name: "Find", begins: &page.library.find, secret: false, types: Some(Rc::new(types)), enter: Rc::new(|_, _| ()), leave: None }.draw(doc, at)
    }</div>)
}

/// The rows, as many as there is place for, and a press for more.
fn rows(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, mut all: All, side: bool) -> NodeId {
    let place = if side { FEW } else { MANY } + page.library.more;
    let more = all.len().saturating_sub(place);
    all.truncate(place);
    ui!(retain doc, at => <div>
        if all.is_empty() { <p class="centre-lead">"Nothing like it."</p> }
        if !all.is_empty() { <div class="pieces" class:side-plate={side}>
            for (h, it) in all.iter().copied(), key = format!("{h}-{}-{}", it.item, name(it).0) { <div>{|doc: &mut Document, at| one(doc, at, nova, page, h, it, side)}</div> }
        </div> }
        if more > 0 { <button id="more-made" class="head" on:click={press(|n| change(n, |page, _| page.library.more += 100))}>{format!("{more} more")}</button> }
    </div>)
}

/// Beside Nova's talk.
pub fn of_nova(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let many = nova.desk.library().iter().filter(|it| it.1.own).count();
    let mut all = nova.desk.found_made(&page.library.find);
    all.retain(|it| it.1.own);
    ui!(retain doc, at => <div>if many == 0 { if nova.desk.knows_library() { <p class="centre-lead">"Nothing made yet."</p> } } else {
        <section class="library" aria-label="Library">
            if many > FEW { <div>{|doc: &mut Document, at| finds(doc, at, page)}</div> }
            <div>{|doc: &mut Document, at| rows(doc, at, nova, page, all, true)}</div>
        </section>
    }</div>)
}

/// In the Inbox.
pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let (d, mine) = (&nova.desk, &page.library);
    let whole = d.library();
    let kinds: BTreeSet<_> = whole.iter().map(|it| name(it.1).1).collect();
    let projects: BTreeSet<_> = whole.iter().filter_map(|it| project(d, it.1)).collect();
    let mut all = d.found_made(&mine.find);
    all.retain(|(_, it)| {
        mine.kind.is_none_or(|kind| name(it).1 == kind)
            && (mine.project.is_none() || project(d, it) == mine.project.as_deref())
    });
    let kind_menu: Vec<_> = kinds.iter().copied().collect();
    let project_menu: Vec<String> = projects.iter().map(|it| (*it).to_owned()).collect();
    ui!(retain doc, at => <section class="library" aria-label="Library">
        if whole.is_empty() { if d.knows_library() { <div>{|doc: &mut Document, at| NOTHING.draw(doc, at, |n| n.act_then_type(|d| d.new_tab(Strip::Agent)))}</div> } } else {
            <div class="library-head">
                <div>{|doc: &mut Document, at| finds(doc, at, page)}</div>
                if kind_menu.len() > 1 { <button id="made-kind" class="act bare" aria-haspopup="menu" on:click={press(move |n| {
                    let now = n.see::<super::Mine>().0.borrow().library.kind;
                    let all = [None].into_iter().chain(kind_menu.iter().copied().map(Some));
                    let all = all.map(|it| choice(it.unwrap_or(KINDS), it == now, move |n| change(n, |page, _| (page.library.kind, page.library.more) = (it, 0))));
                    n.menu(Under::Node("made-kind".into()), "Kind", all.collect());
                })}>{mine.kind.unwrap_or(KINDS)}<i:{Icon::ChevronDown12} class="caret"/></button> }
                if project_menu.len() > 1 { <button id="made-project" class="act bare" aria-haspopup="menu" on:click={press(move |n| {
                    let now = n.see::<super::Mine>().0.borrow().library.project.clone();
                    let all = [None].into_iter().chain(project_menu.iter().cloned().map(Some));
                    let all = all.map(|it| choice(it.clone().unwrap_or(PROJECTS.into()), it == now, move |n| change(n, |page, _| (page.library.project, page.library.more) = (it.clone(), 0))));
                    n.menu(Under::Node("made-project".into()), "Project", all.collect());
                })}><span class="fades">{mine.project.as_deref().unwrap_or(PROJECTS)}</span><i:{Icon::ChevronDown12} class="caret"/></button> }
            </div>
            <div>{|doc: &mut Document, at| rows(doc, at, nova, page, all, false)}</div>
        }
    </section>)
}

const KINDS: &str = "All kinds";
const PROJECTS: &str = "All projects";

fn project<'a>(d: &'a Desk, it: &Piece) -> Option<&'a str> {
    d.project(it.project?).map(|it| it.name)
}

/// What it is called, and what it is.
pub fn name(it: &Piece) -> (String, &'static str) {
    let (name, kind) = match &it.is {
        Made::File(url) => nova_desk::words::made(url),
        Made::Shown { title, shape } => (
            title.clone(),
            match shape {
                Shape::Table => "Table",
                Shape::Cards => "Cards",
                _ => "Chart",
            },
        ),
    };
    (if it.name.is_empty() { name } else { it.name.clone() }, kind)
}

/// A file beside the talk that is in front there: Nova's, or that of the session it came from. What was only shown is
/// in that session.
fn goes(nova: &mut Nova, thing: ThingId, is: &Made, item: nova_model::ItemId, side: bool, host: Option<usize>) {
    match is {
        Made::File(url) => {
            // Nova can stand in for the maker only on the same computer.
            let d = &nova.desk;
            let maker = d.thing(thing).filter(|it| d.host_of(it.id.0) == host).map(|it| it.id);
            let main = d.nova().filter(|id| d.host_of(id.0) == host);
            let source = if side { main.or(maker) } else { maker.or(main) };
            let Some(from) = source else {
                return nova.tell("Its session is gone");
            };
            // Establish the source at the press. Closing it afterwards cancels a late reply.
            if !side || d.tab().and_then(|t| t.parent().thing()) != Some(from) {
                nova.act(|d| d.go_to(from, None));
            }
            crate::talk::links::follow(nova, from, url);
        }
        Made::Shown { .. } => super::visit(nova, thing, Some(item)),
    }
}

/// Found by its name, it stands beside the session that made it.
pub fn opens_made(nova: &mut Nova, id: nova_model::PieceId) {
    let it =
        nova.desk.library().into_iter().find(|it| it.1.id == id).map(|(h, it)| (h, it.thing, it.is.clone(), it.item));
    if let Some((h, thing, is, item)) = it {
        goes(nova, thing, &is, item, false, Some(h));
    }
}

fn one(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, h: usize, it: &Piece, side: bool) -> NodeId {
    let d = &nova.desk;
    let ((name, kind), here) = (name(it), d.is_here(it.thing) && it.on.is_none());
    let url = if let Made::File(url) = &it.is { Some(url.as_str()) } else { None };
    let path = url.and_then(files::file_path);
    let sign = match &it.is {
        Made::File(url) => {
            shown::icon(&Kind::Page { url: url.clone(), profile: Profile::Mine }).unwrap_or(Icon::FileText)
        }
        Made::Shown { shape: Shape::Table | Shape::Cards, .. } => Icon::Table,
        Made::Shown { .. } => Icon::Usage,
    };
    let (thing, item, is, piece) = (it.thing, it.item, it.is.clone(), it.id);
    // A copy of another computer's list cannot tell us that the file is here.
    let host = if it.on.is_none() { Some(h) } else { d.host_of(thing.0) };
    let on = it.on.as_ref().map(|it| it.1.clone());
    let from = if it.from.is_empty() { None } else { Some(it.from.clone()) };
    let from = from.into_iter().chain(on).collect::<Vec<_>>().join(", ");
    let place = if from.is_empty() { String::new() } else { format!("{from}, ") };
    let about: String = if side {
        place.clone()
    } else if it.line.is_empty() {
        kind.into()
    } else {
        it.line.clone()
    };
    let there = d.thing(thing).is_some();
    let open = !side && page.library.open == Some(piece);
    let id = format!("library-{h}-{item}-{name}");
    let (mut room, mut button) = (NodeId::default(), NodeId::default());
    let node = ui!(retain doc, at =>
        <div class="piece" class:wide={!side}>
            <button ref={&mut button} class="row piece-one" title={path.as_ref().map(|it| nova_desk::words::short_path(it))} on:click={opens(move |n| goes(n, thing, &is, item, side, host))}>
                <span class="piece-picture"><i:{sign}/><span ref={&mut room} id={&id} class="piece-small"></span></span>
                <span class="entry-words"><span class="entry-title fades">{&name}</span><span class="entry-about fades">{&about}if side { {|doc: &mut Document, at| clock::brief(doc, at, it.at)} }</span></span>
                if !side { <span class="piece-from fades">{&from}</span><span class="piece-when">{|doc: &mut Document, at| clock::brief(doc, at, it.at)}</span> }
            </button>
            <div class="piece-acts">
                if !side && !it.before.is_empty() { <button class="act bare piece-older" aria-expanded={open.to_string()} on:click={press(move |n| change(n, |page, _| page.library.open = if open { None } else { Some(piece) }))}>{format!("{} older", it.before.len())}</button> }
                if !side && there { <button class="icon piece-session" title="Go to its session" aria-label={format!("Go to the session of {name}")} on:click={opens(move |n| super::visit(n, thing, Some(item)))}><i:{Icon::ArrowRight}/></button> }
                if let Some(path) = path.clone().filter(|_| here) {
                    <button class="icon piece-folder" title="Show in its folder" aria-label={format!("Show {name} in its folder")} on:click={press(move |n| n.file(path.clone().into(), true))}><i:folder/></button>
                }
            </div>
            {|doc: &mut Document, at| crate::unroll::rolls(doc, at, open, |doc, at| ui!(retain doc, at => <div class="piece-before">
                for was in it.before.iter().rev(), key = was.item.to_string() {
                    <button class="row piece-was" disabled={d.thing(was.thing).is_none()} on:click={{ let (thing, item) = (was.thing, was.item); opens(move |n| super::visit(n, thing, Some(item))) }}>
                        <span class="fades">{if was.line.is_empty() { "As it was" } else { &was.line }}</span><span class="piece-when">{|doc: &mut Document, at| clock::brief(doc, at, was.at)}</span>
                    </button>
                }
            </div>))}
        </div>
    );
    let opens = format!("Open {name}, {kind}, {place}");
    clock::names(doc, button, "aria-label", it.at, move |ms| format!("{opens}{}", words::ago(ms)));
    if let Some(url) = url {
        shown::small_in(doc, room, nova, here, id, url);
    }
    node
}
