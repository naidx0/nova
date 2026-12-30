//! What Nova knows: about the person, about each project, and what it learned from their words. Everything says where
//! it comes from and who had it last, so that one can trust it, or change it where it stands.

use std::collections::HashMap;
use std::rc::Rc;

use nova_desk::{Desk, Sentence, table::MemoryAs};
use nova_model::{Came, Ms, ThingId};
use stencil_ui::{Document, NodeId, ui};

use super::itself::fill;
use super::moments::date;
use super::row::{self, Entry, Item, groups as drawn, switch_line, way, ways};
use super::{At, Field, Page, change, panels, visit, write};
use crate::clock;
use crate::nova::Nova;
use crate::rove::several;

const DAY: Ms = 24 * 3_600_000;
/// Nobody needed it for so long: that is worth a word.
const IDLE: Ms = 21 * DAY;
pub const YOU: &str = "You";
pub const WAITS: &str = "No agent hears it yet";
const TIDY: &str = "Tidy memory at night";
const LEARNED: &str = "Learned from what you said";

/// What of it the keys go through: all of it in words, or the panel that is open.
pub fn shown(d: &Desk, page: &Page) -> Vec<(String, Vec<At>)> {
    match (d.memory_as(), &page.panels.open) {
        (MemoryAs::Words, _) => groups(d, &page.find, true),
        (MemoryAs::Picture, Some(open)) => {
            let one = panels::all(d, &page.find).into_iter().find(|it| it.name == *open);
            one.map(|it| (it.name, it.rows.into_iter().map(|it| At::Sentence(it.0)).collect())).into_iter().collect()
        }
        _ => vec![],
    }
}

/// Everything here in its groups, from top to bottom, as far as every typed word is in it. `apart`: what was learned from
/// the person's words is a group of its own, and not with what it is about.
pub fn groups(d: &Desk, find: &str, apart: bool) -> Vec<(String, Vec<At>)> {
    let words = find.to_lowercase();
    let fits = |it: &Sentence| {
        let text = it.text.to_lowercase();
        words.split_whitespace().all(|word| text.contains(word))
    };
    let mut all: Vec<(String, Vec<At>)> = vec![(WAITS.into(), vec![]), (YOU.into(), vec![])];
    let mut learned = vec![];
    // A thousand sentences are of a few projects.
    let mut names: HashMap<String, String> = HashMap::new();
    // What no agent is told any more stands under the rest.
    let mut there = d.memories();
    there.sort_by_key(|it| it.rests(d.now()));
    for it in there.into_iter().filter(fits) {
        let at = At::Sentence(it.id);
        let name = match &it.folder {
            _ if !it.counts() => WAITS.into(),
            _ if it.learned && apart => {
                learned.push(at);
                continue;
            }
            Some(folder) => names.entry(folder.clone()).or_insert_with(|| project(d, folder)).clone(),
            None => YOU.into(),
        };
        match all.iter_mut().find(|(group, _)| *group == name) {
            Some((_, rows)) => rows.push(at),
            None => all.push((name, vec![at])),
        }
    }
    all.push((LEARNED.into(), learned));
    all.retain(|(_, rows)| !rows.is_empty());
    all
}

/// As it is called here, else as its folder. A project without a folder of the person has one of its own, named by its id.
pub fn project(d: &Desk, folder: &str) -> String {
    let last = folder.rsplit(['/', '\\']).next().unwrap_or(folder);
    let same = |it: &nova_desk::Project| it.folder == Some(folder) || it.id.to_string() == last;
    d.projects().into_iter().find(same).map_or(last, |it| it.name).to_owned()
}

/// Enter: what was found opens, and what nobody knew is remembered.
fn remember(nova: &mut Nova, words: &str) {
    let words = words.trim();
    if words.is_empty() {
        return;
    }
    let new = change(nova, |page, d| {
        let picture = d.memory_as() == MemoryAs::Picture;
        let found = groups(d, &page.find, !picture).into_iter().find_map(|(name, rows)| Some((name, *rows.first()?)));
        if let Some((name, at)) = found {
            if picture {
                page.panels.opens(d, &name);
            }
            if page.open != Some(at) {
                page.toggle(at);
            }
            return false;
        }
        let here = d.own_computers().first().map_or(0, |(at, _)| *at);
        d.remember(here, words, None);
        page.find.clear();
        true
    });
    if new {
        fill(nova, "remember", "");
    }
}

/// What one looks for, or says, and as what one sees all of it.
pub fn head(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let types = |n: &mut Nova, text: &str| {
        change(n, |page, d| {
            page.find = text.into();
            if d.memory_as() == MemoryAs::Use {
                d.show_memory_as(MemoryAs::Picture);
            }
        })
    };
    let turns = |n: &mut Nova, to: MemoryAs| {
        change(n, |page, d| {
            page.shuts();
            page.panels.open = None;
            d.show_memory_as(to);
        })
    };
    let now = nova.desk.memory_as();
    ui!(retain doc, at =>
        <div class="memory-head">
            <div class="centre-new">{|doc: &mut Document, at|
                Entry { id: "remember", name: "Find, or say what to remember", begins: &page.find, secret: false, types: Some(types), enter: Rc::new(remember), leave: None }.draw(doc, at)
            }</div>
            {|doc: &mut Document, at| several(doc, at, "Seen as", "several", panels::WAYS.map(|(it, id, says)| (id.into(), says.into(), it)), now, turns)}
        </div>
    )
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let typed = !page.find.trim().is_empty();
    let none = groups(&nova.desk, &page.find, true).is_empty();
    let gone = page.gone.iter().any(|it| it.list == page.list);
    let words = match () {
        () if none && typed => "Nothing like it. Enter remembers it.",
        () if none && !gone && nova.desk.came().facts.is_empty() => "Nothing is known yet.",
        () => "",
    };
    let all_there = page.panels.open.is_none() && nova.desk.memory_as() != MemoryAs::Use;
    let tidies = nova.desk.tidies().filter(|_| all_there && !none && !typed);
    ui!(retain doc, at =>
        <div>
            if !words.is_empty() { <p class={if none { "centre-none" } else { "centre-lead" }}>{words}</p> }
            <div>{|doc: &mut Document, at| match (nova.desk.memory_as(), &page.panels.open) {
                (MemoryAs::Words, _) => rows(doc, at, nova, page),
                (_, Some(name)) => panels::opened(doc, at, nova, page, name),
                _ => panels::draw(doc, at, nova, page),
            }}</div>
            if let Some(on) = tidies { {|doc: &mut Document, at| switch_line(doc, at, "settings-line memory-tidy", (TIDY, Some("What it did can be taken back for 30 days")), ("tidy-memory", TIDY), on, move |n| n.act(|d| d.tidy_at_night(!on)))} }
        </div>
    )
}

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

fn named(d: &Desk, thing: ThingId) -> Option<&str> {
    d.thing(thing).map(|it| it.name.as_str()).filter(|name| !name.is_empty())
}

fn one(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, it: &Sentence) -> NodeId {
    let (id, d, now) = (it.id, &nova.desk, nova.desk.now());
    let from = it.from.map(|from| named(d, from).unwrap_or("a session that is gone").to_owned());
    // Each with the time in the middle, which goes on by itself.
    let mut came: (String, String) = match &from {
        None => ("You wrote it down ".into(), ".".into()),
        Some(from) if it.learned => ("You said it ".into(), format!(", in \u{201c}{from}\u{201d}.")),
        Some(from) => ("It was noted ".into(), format!(", in \u{201c}{from}\u{201d}.")),
    };
    let by = it.by.and_then(|by| if d.nova() == Some(by) { Some("Nova") } else { named(d, by) });
    let by = by.map(|by| format!(", by {by}."));
    let place =
        it.folder.as_ref().filter(|_| it.learned).map(|folder| format!(" It counts in {}.", project(d, folder)));
    let over = it.over.as_ref().map(|over| match &it.folder {
        Some(folder) if over.folder.is_none() => {
            format!(
                " In {} it counts in place of \u{201c}{}\u{201d}, which holds for all other work.",
                project(d, folder),
                over.text
            )
        }
        _ => format!(" It took the place of \u{201c}{}\u{201d}.", over.text),
    });
    let on = if page.open == Some(At::Sentence(id)) { kept(d, it) } else { String::new() };
    let mut rest = place.unwrap_or_default() + &over.unwrap_or_default() + &on;
    let waits = if let Came::Outside { what, .. } = &it.came { Some(what) } else { None };
    if let Some(what) = waits {
        let where_ = from.as_deref().unwrap_or_default();
        came = (
            "An agent noted it ".into(),
            format!(
                ", in \u{201c}{where_}\u{201d}, where it had read what others wrote: {what}. Keep it only if it is true."
            ),
        );
        rest = on.clone();
    }
    let (rests, asleep) = (it.rests(now), it.asleep.is_some());
    if asleep {
        rest.push_str(" It sleeps, for nobody needed it: no agent is told it.");
    }
    let there = it.from.filter(|from| d.thing(*from).is_some());
    let said = it.said;
    let more = |doc: &mut Document, at: NodeId| {
        let mut list = vec![];
        if waits.is_some() {
            let text = it.text.clone();
            list.push(way("keep", "Keep", move |n| n.act(|d| d.reword(id, &text))));
        }
        if let Some(over) = it.over.clone() {
            let on = it.at;
            list.push(way("both", "Both are true", move |n| _ = n.act(|d| d.recall(on, *over.clone()))));
        }
        if rests {
            list.push(way("wake", if asleep { "Wake" } else { "It still holds" }, move |n| {
                n.act(|d| d.wake_memory(id))
            }));
        }
        list.push(way("change", "Change", move |n| write(n, Field::Sentence(id))));
        list.push(way("forget", "Forget", move |n| change(n, |page, d| page.forget(d, id))));
        if let Some(from) = there {
            list.push(way("where", "Show me where", move |n| visit(n, from, said)));
        }
        ui!(retain doc, at => <div class="centre-says"><p>
            <span>{|doc: &mut Document, at| { let (before, behind) = came.clone(); clock::tells(doc, at, it.made, move |ms| format!("{before}{}{behind}", day(ms))) }}</span>
            if waits.is_none() {
                if let Some(by) = by.clone() { <span>{|doc: &mut Document, at| { let by = by.clone(); clock::tells(doc, at, it.used, move |ms| format!(" Last used {}{by}", day(ms))) }}</span> }
                else { <span>" No agent has used it yet."</span> }
            }
            <span>{&rest}</span>
        </p><div>{|doc: &mut Document, at| ways(doc, at, &list)}</div></div>)
    };
    let idle = if waits.is_some() { 0 } else { now - it.used };
    let item = Item {
        bare: true,
        title: it.text.clone(),
        // In its group nobody sees for whom it is.
        about: match &it.folder {
            _ if asleep => "asleep".into(),
            _ if rests => it.until.map_or(String::new(), |it| format!("until {}", date(it))),
            _ if idle > IDLE => format!("not used for {} weeks", idle / DAY / 7),
            Some(folder) if it.learned || waits.is_some() => project(d, folder),
            _ => String::new(),
        },
        place: from.unwrap_or_default(),
        // One that nobody has said yes to is no sentence to change.
        calls: waits.is_some(),
        more: Some(Box::new(more)),
        writes: Some((Field::Sentence(id), "Other words. None forget it.", it.text.clone())),
        ..Item::default()
    };
    row::draw(doc, at, page, At::Sentence(id), &item)
}

/// Where it is known: what is about the person on all their computers.
fn kept(d: &Desk, it: &Sentence) -> String {
    let Some(on) = it.computer else { return String::new() };
    if it.folder.is_some() || !it.counts() {
        return format!(" It is kept on {on}.");
    }
    let lacks = d.unheard(it);
    if lacks.is_empty() {
        " All your computers know it.".into()
    } else {
        format!(" Not known yet on {}.", lacks.join(" and on "))
    }
}

/// The day, as one says it.
fn day(ms: Ms) -> String {
    match ms.max(0) / DAY {
        0 if ms < 60_000 => "just now".into(),
        0 => "in the last 24 hours".into(),
        1 => "yesterday".into(),
        days @ 2..14 => format!("{days} days ago"),
        days @ 14..61 => format!("{} weeks ago", days / 7),
        days => format!("{} months ago", days / 30),
    }
}
