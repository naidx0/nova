//! What Nova remembers, as a page to read: what is new, what is about the person, and each project. Each sentence stands
//! there large, and one quiet line under it says where it comes from and who had it last, so that one can trust it, change
//! it where it stands, or forget it.

use std::rc::Rc;

use nova_desk::{
    Desk, Sentence,
    table::MemoryAs,
    whence::{Known, WAITS, WAITS_WHY, Whence},
    words,
};
use nova_model::MemoryId;
use stencil_ui::{Document, Event, NodeId, ui};

use super::itself::fill;
use super::panels;
use super::row::{self, Entry, WORDS, groups as drawn, way, ways};
use super::{At, Field, Gone, Page, change, visit, wall, write, writing, written};
use crate::clock;
use crate::nova::Nova;
use crate::press::{self, ends, hand, press, typing};
use crate::rove::several;

/// A window that is no wider has no room for all that the field is for.
const NARROW: f32 = 640.0;

/// Everything here in its groups, from top to bottom, as far as every typed word is in it.
pub fn groups(d: &Desk, find: &str, panel: Option<&Known>) -> Vec<(String, Vec<At>)> {
    if find.trim().is_empty() && (panel.is_some() || d.memory_as() != MemoryAs::Words) {
        // The panel says already what it is about.
        let its = |of: &Known| (String::new(), d.on_panel(of).iter().map(|it| At::Sentence(it.id)).collect());
        return panel.map(its).into_iter().collect();
    }
    let all = d.remembers(find).into_iter();
    all.map(|(of, rows)| (of.name().to_owned(), rows.into_iter().map(|it| At::Sentence(it.id)).collect())).collect()
}

/// Enter: what was found opens, and what nobody knew is remembered.
fn remember(nova: &mut Nova, words: &str) {
    let words = words.trim();
    if words.is_empty() {
        return;
    }
    if writing::too_long(words) {
        return writing::says_too_long(nova);
    }
    let new = change(nova, |page, d| {
        let found = page.places(d).into_iter().find(|at| matches!(at, At::Sentence(_)));
        if let Some(at) = found {
            if page.open != Some(at) {
                page.toggle(at);
            }
            return false;
        }
        let here = d.own_computers().first().map_or(0, |(at, _)| *at);
        d.remember(here, words, None);
        page.returned.pop_if(|it| *it == page.find);
        page.find.clear();
        true
    });
    if new {
        fill(nova, writing::NEW, "");
    }
}

/// The field, and as what one sees it.
fn top(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let types = |n: &mut Nova, text: &str| change(n, |page, _| page.finds(text));
    let turns = |n: &mut Nova, to| {
        change(n, |page, d| {
            page.shuts();
            (page.panel, page.stood, page.at) = (None, 0.0, None);
            d.show_memory_as(to);
        });
    };
    // There is no room for all of it, and the button beside it needs its own.
    let name = if doc.viewport.w < NARROW { "Find" } else { "Find, or say what to remember" };
    ui!(retain doc, at =>
        <div class="knows-finds"><div class="centre-new">{|doc: &mut Document, at|
            Entry { id: writing::NEW, name, begins: &page.find, secret: false, types: Some(Rc::new(types)), enter: Rc::new(remember), leave: None }.draw(doc, at)
        }</div>
        {|doc: &mut Document, at| several(doc, at, "Seen as", "several", panels::WAYS.map(|(it, id, says)| (id.into(), says.into(), it)), nova.desk.memory_as(), turns)}</div>
    )
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let (typed, seen) = (!page.find.trim().is_empty(), nova.desk.memory_as());
    let lists = typed || seen == MemoryAs::Words;
    let mut all = if lists { vec![] } else { panels::all(&nova.desk) };
    let none = if lists { nova.desk.remembers(&page.find).is_empty() } else { all.is_empty() };
    let gone = page.gone.iter().any(|it| it.shows(page));
    let long = writing::counts(&page.find).filter(|_| writing::too_long(&page.find));
    let words = match () {
        () if none && let Some(long) = &long => long,
        () if none && typed => "Nothing like it. Enter remembers it.",
        () if none && !gone && nova.desk.came().facts.is_empty() => {
            "Nothing yet. What you wish or correct in your talk with Nova appears here."
        }
        () => "",
    };
    let node = ui!(retain doc, at =>
        <div>
            {|doc: &mut Document, at| top(doc, at, nova, page)}
            if !words.is_empty() { <p class="centre-none">{words}</p> }
            <div>{|doc: &mut Document, at| match &page.panel {
                _ if lists => ui!(retain doc, at => <div class="knows-page">{|doc: &mut Document, at| rows(doc, at, nova, page)}</div>),
                Some(of) => panels::opened(doc, at, nova, page, of),
                None if seen == MemoryAs::Use && !words.is_empty() => at,
                None if seen == MemoryAs::Use => panels::uses(doc, at, nova, std::mem::take(&mut all)),
                None => panels::draw(doc, at, nova, page, std::mem::take(&mut all)),
            }}</div>
        </div>
    );
    let now = Turned(seen, page.panel.clone());
    if doc.state::<Turned>(node).is_some_and(|was| *was != now) {
        crate::glide::turned(doc);
    }
    doc.set_state(node, now);
    node
}

/// As what it was seen, and which panel was open.
#[derive(PartialEq)]
struct Turned(MemoryAs, Option<Known>);

pub fn rows(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    drawn(doc, at, nova, page, row_of(nova, page))
}

/// Before each picture, when there are many: the rows that came into sight.
pub fn bind(doc: &mut Document, list: NodeId, nova: &Nova, page: &Page) {
    row::bind(doc, list, page, false, row_of(nova, page));
}

fn row_of<'a>(nova: &'a Nova, page: &'a Page) -> impl Fn(&mut Document, NodeId, At) -> NodeId + 'a {
    move |doc, at, row| match row {
        At::Sentence(id) => nova.desk.sentence_of(id).map_or(at, |it| one(doc, at, nova, page, &it)),
        _ => at,
    }
}

/// The name of a part of the page.
pub fn head(doc: &mut Document, at: NodeId, name: &str) -> NodeId {
    ui!(retain doc, at =>
        <div class="knows-top"><h3 class="knows-head">{name}</h3>if name == WAITS { <p class="knows-why">{WAITS_WHY}</p> }</div>
    )
}

fn one(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, it: &Sentence) -> NodeId {
    #[cfg(test)]
    crate::tests::BUILT.set(crate::tests::BUILT.get() + 1);
    let (id, d) = (it.id, &nova.desk);
    let row = At::Sentence(id);
    let (here, open, waits) = (page.at == Some(row), page.open == Some(row), !it.counts());
    // Open, the page is its sentences. Where one of them comes from it says once it is pressed, and what waits says it at once.
    let quiet = !waits && page.panel.is_some() && page.find.trim().is_empty();
    // Under the name of its project nobody needs to be told which one it is.
    let told = waits || d.came_lately(it) || !page.find.trim().is_empty();
    let project = it.folder.as_deref().filter(|_| told && !quiet).map(|folder| d.project_name(folder));
    let mut line = d.whence(it, project);
    if open {
        line.push(Whence::Words(format!(" {}", kept(d, it)).trim_end().into()));
    }
    let (says, ways_of) = if open { more(d, it) } else { Default::default() };
    let forget = move |n: &mut Nova| change(n, |page, d| page.forget(d, id));
    let from = |doc: &mut Document, at| ui!(retain doc, at => <p class="knows-from">for (n, part) in line.iter().enumerate(), key = n { <span>{|doc: &mut Document, at| tells(doc, at, page, id, part)}</span> }</p>);
    let writes = page.field == Some(Field::Sentence(id));
    let now = page.writes(id).unwrap_or(&it.text);
    let many = writing::counts(now).filter(|_| writes);
    let unrolls = open && quiet || !says.is_empty() || !ways_of.is_empty();
    ui!(retain doc, at =>
        <div id={row::id_of(row)} class="knows" class:here={here} class:open={open} class:knows-waits={waits} class:on-panel={quiet} role="group" aria-label={it.text.clone()}>
            <div class="knows-line">
                if writes {
                    {|doc: &mut Document, at| field(doc, at, id, now)}
                } else {
                    <button class="knows-says" aria-expanded={open.to_string()} on:click={press(move |n| opens(n, id, waits))}>{&it.text}</button>
                }
                <div class="knows-acts">
                    if let Some(many) = &many { <span class="knows-many digits" role="status">{many}</span> }
                    if waits { <button class="act pill" data-does="keep" on:click={{ let text = it.text.clone(); press(move |n| n.act(|d| d.reword(id, &text))) }}>"Keep"</button> }
                    <button class="act bare" data-does="forget" title="Forget, Delete" aria-label={format!("Forget: {}", it.text)} on:click={press(forget)}>"Forget"</button>
                </div>
            </div>
            if !quiet { {|doc: &mut Document, at| from(doc, at)} }
            {|doc: &mut Document, at| crate::unroll::rolls(doc, at, unrolls, |doc, at| ui!(retain doc, at =>
                <div class="knows-more">if quiet { {|doc: &mut Document, at| from(doc, at)} }if !says.is_empty() { <p>{&says}</p> }if !ways_of.is_empty() { <div>{|doc: &mut Document, at| ways(doc, at, &ways_of)}</div> }</div>
            ))}
        </div>
    )
}

/// It is written where it stands from now on. One that waits for a yes is read first: other words are that yes.
pub fn opens(nova: &mut Nova, id: MemoryId, waits: bool) {
    let row = At::Sentence(id);
    let open = change(nova, |page, _| {
        page.toggle(row);
        page.open.is_some()
    });
    if open && !waits {
        write(nova, Field::Sentence(id));
    }
}

/// A piece of the line under it. What is a time goes on by itself, and a name leads there.
pub fn tells(doc: &mut Document, at: NodeId, page: &Page, of: MemoryId, part: &Whence) -> NodeId {
    match part {
        Whence::Words(words) => ui!(retain doc, at => <span>{words}</span>),
        Whence::Day(then) => {
            let (then, ahead) = (*then, wall());
            // The day is called anew when it is another one.
            let day = row::begins(then, ahead);
            clock::tells(doc, at, day, move |ms| words::on_day(then, day + ms, ahead))
        }
        Whence::Ago(then) => {
            let (then, ahead) = (*then, wall());
            clock::tells(doc, at, then, move |ms| words::used_ago(then, then + ms, ahead))
        }
        Whence::Session { name, id, item } => {
            let (id, item) = (*id, *item);
            ui!(retain doc, at => <button class="knows-lead" on:click={press::opens(move |n| visit(n, id, item))}>{name}</button>)
        }
        Whence::Place { name, whole } => {
            let shows = if page.whole == Some(of) { whole } else { name };
            let turns = move |page: &mut Page, _: &mut Desk| page.whole = (page.whole != Some(of)).then_some(of);
            ui!(retain doc, at => <button class="knows-lead knows-place" title={whole.clone()} on:click={press(move |n| change(n, turns))}>{shows}</button>)
        }
    }
}

/// The sentence as a field, with the same letters in the same place. Whoever goes on elsewhere keeps what they wrote.
fn field(doc: &mut Document, at: NodeId, id: MemoryId, begins: &str) -> NodeId {
    let what = Field::Sentence(id);
    // One in another place has the same name.
    let fresh = row::stands(doc, at, WORDS).is_none();
    let node = ui!(retain doc, at =>
        <textarea id={WORDS} class="knows-says knows-field" rows="1" placeholder="Other words. None forget it." aria-label="Other words. None forget it."
            on:input={move |doc: &mut Document, ev: &mut Event| typing(doc, ev, move |n, text| writing::types(n, id, text))}
            on:keydown={move |doc: &mut Document, ev: &mut Event| if !super::fills(ev) {
                ends(doc, ev, move |n, text| match text {
                    Some(text) => written(n, what, &text),
                    None => change(n, |page, _| writing::drops(page)),
                });
            }}
            on:blur={move |doc: &mut Document, ev: &mut Event| {
                let this = ev.current;
                hand(doc, move |n| n.later(move |doc, _| {
                    // When the list is made in another way it stands there anew.
                    let anew = doc.query_all(&format!("#{WORDS}")).is_ok_and(|all| all.iter().any(|it| *it != this));
                    if !anew && doc.focused() != Some(this) {
                        hand(doc, move |n| change(n, |page, _| if page.field == Some(what) { page.unwrite() }));
                    }
                }));
            }}></textarea>
    );
    if fresh {
        doc.set_input_value(node, begins);
        if !writing::elsewhere(doc) {
            // In a long list its row is not in the page yet.
            hand(doc, move |n| {
                n.later(move |doc, _| {
                    if doc.is_attached(node) {
                        doc.focus(node);
                        doc.select_input_range(node, usize::MAX, usize::MAX);
                    }
                })
            });
        }
    }
    node
}

/// What one seldom needs: which one had to go for it, and where it is known. Only while it is open.
fn more(d: &Desk, it: &Sentence) -> (String, Vec<row::Way>) {
    let (id, on) = (it.id, it.at);
    let mut list = vec![];
    if !it.counts() {
        list.push(way("change", "Change", move |n| write(n, Field::Sentence(id))));
        return (String::new(), list);
    }
    // One for all work stays there when a project has it otherwise. The person can have forgotten it since.
    let over = it
        .over
        .as_deref()
        .filter(|over| it.folder.is_none() || over.folder.is_some() || d.memory_of(over.id).is_some());
    let says = over.map_or(String::new(), |over| match &it.folder {
        Some(folder) if over.folder.is_none() => format!(
            "In {} it counts in place of \u{201c}{}\u{201d}, which holds for all other work.",
            d.project_name(folder),
            over.text
        ),
        _ => format!("It took the place of \u{201c}{}\u{201d}.", over.text),
    });
    if let Some(over) = over.cloned() {
        list.push(way("both", "Both are true", move |n| _ = n.act(|d| d.recall(on, over.clone()))));
    }
    (says, list)
}

/// Where it stood that was just forgotten, as high as before: the way back.
pub fn gone(doc: &mut Document, at: NodeId, it: &Gone) -> NodeId {
    let id = it.id;
    let quiet = it.of.as_ref().is_some_and(|of| *of != Known::Waits) && it.find.trim().is_empty();
    ui!(retain doc, at =>
        <div class="knows knows-gone" class:on-panel={quiet} role="group" aria-label={format!("Forgotten: {}", it.title)}>
            <div class="knows-line"><p class="knows-says">{&it.title}</p>
                <div class="knows-acts"><button class="act bare need-undo" aria-label={format!("{} {}", words::UNDO, it.title)} on:click={press(move |n| change(n, |page, d| page.undo(d, id)))}>{words::UNDO}<kbd>"Z"</kbd></button></div></div>
            if !quiet { <p class="knows-from">"Forgotten"</p> }
        </div>
    )
}

/// Where it is known: what is about the person on all their computers.
fn kept(d: &Desk, it: &Sentence) -> String {
    let Some(on) = it.computer else { return String::new() };
    if it.folder.is_some() || !it.counts() {
        return format!("It is kept on {on}.");
    }
    let lacks = d.unheard(it);
    if lacks.is_empty() {
        "All your computers know it.".into()
    } else {
        format!("Not known yet on {}.", lacks.join(" and on "))
    }
}
