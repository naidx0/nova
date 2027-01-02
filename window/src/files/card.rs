//! What came out of a turn, under its last words. Its one result is a card: what it looks like, as wide as the words, and under that
//! its name and "Open". All else is small: each with a small picture, what it is, how large and what changed: one thing in a line of
//! 44, more of them beside each other. Below it the names of what one hears, in one line. The whole of a thing opens it. The
//! pictures are made away from the window, once, when a row comes near the eye, and those that cost something are kept on the disk.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use nova_desk::{ASKING, Asking, CameOut, View, words};
use nova_model::files::{self, FileKind};
use nova_model::{Ended, ItemId, Kind, Profile, ThingId};
use stencil_image::PremulBitmap;
use stencil_math::Vec3;
use stencil_mesh::{AlphaMode, Mesh, Part, Primitive};
use stencil_ui::color::PremulRgba8;
use stencil_ui::gfx::{Rect, Size};
use stencil_ui::{Document, Event, NodeId, ui};

#[cfg(test)]
use super::draws::Draws;
use super::picture::Stage;
use super::read::{self, Drawn, Got, Seen};
use super::rows::cells;
use super::{Files, far, icon, kept, small};
use crate::fresh::runs;
use crate::news::News;
use crate::nova::{Nova, Post};
use crate::pages;
use crate::plugs::Plugged;
use crate::press::{self, hand, press};
use crate::shown::pictures;
use crate::signs::{self, Stands};
use crate::start::Icon;
use crate::talk::{self, rows};

/// The room of a small picture beside others, in points. Alone it is smaller, of the same form.
const ROOM: [f32; 2] = [132.0, 84.0];
/// The same in the Library, of the form that a card has there: how its room begins, and how large it is.
const IN_LIBRARY: (&str, [f32; 2]) = ("library-", [128.0, 96.0]);
/// The same of the one result of a turn: as wide as the words of a talk, and not higher than that. In a narrower pane it is less, of
/// the same form.
const RESULT: (&str, [f32; 2]) = ("result-", [680.0, 320.0]);
/// Before the name of the same picture, all of it.
const WHOLE: &str = "whole-";
/// The name of it, and where it opens.
const RESULT_LINE: f32 = 44.0;
/// The picture of a page is kept for so many: a card of the Library is larger than one in a talk.
const LAST: [f32; 2] = [160.0, 120.0];
/// A new picture replaces just the oldest one at capacity.
pub(super) const KEPT: usize = 80;
/// And so much memory. The disk has them all.
pub(super) const WEIGH: usize = 8 << 20;
/// Until a page that had nothing on it is looked at once more.
const AGAIN: std::time::Duration = std::time::Duration::from_millis(1_500);
/// So many stand beside each other. The rest comes with a press.
const BESIDE: usize = 2;

/// What the rows know of the things in them, besides their pictures.
#[derive(Default)]
pub struct Things {
    /// The turns of which all things are shown.
    all: HashSet<ItemId>,
    /// One quiet fact of a file, by its address.
    facts: HashMap<String, String>,
    /// Nothing lies there any more, or nobody answers.
    pub gone: HashSet<String>,
    /// These rooms wait for no picture: nobody could make one.
    none: HashSet<String>,
    /// So high are those of them that somebody looked at when that was known, until they are out of sight.
    held: HashMap<String, f32>,
}

/// Whether all that came out of it, or that waits under it, is shown.
pub fn stands_open(nova: &Nova, item: ItemId) -> bool {
    nova.see::<Things>().all.contains(&item)
}

pub fn changed(news: &News) -> bool {
    news.own::<Things>() || news.own::<kept::Kept>()
}

/// Another number: the row looks different now.
pub fn looks(nova: &Nova, thing: ThingId, item: ItemId, ended: &Ended) -> u64 {
    let (mine, mut hash) = (nova.see::<Things>(), DefaultHasher::new());
    mine.all.contains(&item).hash(&mut hash);
    kept::of(nova, thing).map(|it| &it.url).hash(&mut hash);
    ended.came().for_each(|it| (mine.gone.contains(it), mine.facts.get(it)).hash(&mut hash));
    ended.came().for_each(|it| {
        let id = result_id(nova, thing, item, it);
        (mine.none.contains(&id), mine.held.contains_key(&id)).hash(&mut hash);
    });
    pages::small::can(nova).hash(&mut hash);
    hash.finish()
}

pub fn card(doc: &mut Document, node: NodeId, nova: &Nova, thing: ThingId, item: ItemId, ended: &Ended) -> NodeId {
    let mut all = nova.desk.made(thing, item, ended);
    let main = if all.first().is_some_and(|it| it.main) { Some(all.remove(0)) } else { None };
    let (mut seen, mut named): (Vec<_>, Vec<_>) = all.iter().partition(|it| !it.old && !quiet(it.url));
    // Two stand there at first. What is made to be looked at has those places.
    seen.sort_by_key(|it| !matches!(FileKind::of(it.url), FileKind::Picture | FileKind::Video));
    // Keep one expansion target for a mixed batch. Hidden names need no watches or layout.
    let whole = nova.see::<Things>().all.contains(&item);
    // Beside a result nothing else asks for a look.
    let beside = if main.is_some() { 0 } else { BESIDE };
    let shown = if whole { seen.len() } else { seen.len().min(beside) };
    let folded = !whole && shown == beside;
    let more = seen.len() - shown + if folded { named.len() } else { 0 };
    if folded {
        named.clear();
    }
    // An older one says nothing but its name.
    let named: Vec<_> = named
        .into_iter()
        .map(|it| {
            let gone = !it.old && is_gone(nova, thing, it.url);
            (it, gone, if gone { Some(lost(it.url).to_owned()) } else { it.changes().filter(|_| !it.old) })
        })
        .collect();
    let mut line = NodeId::default();
    let node = ui!(retain doc, node =>
        <div class="made-all" class:stands-open={whole} role="group" aria-label="What came out of it">
            if let Some(it) = &main { <div class="result-place" style={held(nova, thing, item, it.url)}>{|doc: &mut Document, at| result(doc, at, nova, thing, item, it)}</div> }
            if main.is_some() && more > 0 { <button class="act bare made-more result-more" aria-expanded="false" on:click={move |doc: &mut Document, ev: &mut Event| turn(doc, ev, thing, item)}>{format!("{more} more")}</button> }
            if !seen.is_empty() && (whole || main.is_none()) {
                <div class="made" class:made-many={seen.len() > 1}>
                    for it in &seen[..shown], key = it.url.to_owned() {
                        <div class="made-place">{|doc: &mut Document, at| one(doc, at, nova, thing, item, it, seen.len() > 1)}</div>
                    }
                    if more > 0 { <button class="act bare made-more" aria-expanded="false" on:click={move |doc: &mut Document, ev: &mut Event| turn(doc, ev, thing, item)}>{format!("{more} more")}</button> }
                </div>
            }
            if whole || !named.is_empty() {
                <div ref={&mut line} class="made-names" class:made-whole={whole}>
                    for (it, gone, fact) in &named, key = it.url.to_owned() {
                        <button class="act bare made-last" class:made-old={it.old} data-go={if *gone { None } else { Some(it.url) }} data-name={&it.name} disabled={*gone} title={title(it.url)}
                            aria-label={says(&it.name, *gone, if it.old { "made again below" } else { fact.as_deref().unwrap_or(it.is) })}>
                            <i:{sign(it.url)}/><span class="fades">{&it.name}</span>
                            if let Some(fact) = fact { <span class="made-fact digits">{fact}</span> }
                        </button>
                    }
                    if whole { <button class="act bare made-less" aria-expanded="true" on:click={move |doc: &mut Document, ev: &mut Event| turn(doc, ev, thing, item)}>"Show less"</button> } else {
                        <button class="act bare digits made-rest away" aria-expanded="false" on:click={move |doc: &mut Document, ev: &mut Event| turn(doc, ev, thing, item)}>
                            for n in 1..=named.len(), key = n { <span>{format!("{n} more")}</span> }
                        </button>
                    }
                </div>
            }
        </div>
    );
    if !named.is_empty() {
        runs::in_line(doc, line);
    }
    if nova.desk.is_here(thing) {
        named.iter().filter(|it| !it.0.old).for_each(|it| nova.see::<super::watch::Watch>().looks(nova, it.0.url));
    }
    node
}

/// Shows all of them, or folds them again. Where the row begins it stays.
fn turn(doc: &mut Document, ev: &mut Event, thing: ThingId, item: ItemId) {
    let Some(row) = doc.closest(ev.current, ".made-all") else { return };
    let stood = (row, doc.rect(row).raw().y);
    let held = doc.focused() == Some(ev.current);
    hand(doc, move |n| {
        let all = &mut n.my::<Things>().all;
        if !all.remove(&item) {
            all.insert(item);
        }
        talk::looks(n, thing, Some(stood));
        // The button that was pressed is gone, and the keyboard goes on with the one that undoes it.
        if held {
            n.later(move |doc, _| {
                let next = doc.query_all_in(row, ":is(.made-less, .made-more, .made-rest:not(.away))");
                if let Some(next) = next.ok().and_then(|it: Vec<_>| it.first().copied()) {
                    doc.focus(next);
                }
            });
        }
    });
}

/// The one of a site is that of the step that showed it, while the turn goes on and at its end: its page is opened once.
fn result_id(nova: &Nova, thing: ThingId, item: ItemId, url: &str) -> String {
    let item = if is_site(url) { nova.desk.shown_by(thing, item).unwrap_or(item) } else { item };
    format!("{}{item}-{url}", RESULT.0)
}

fn is_site(url: &str) -> bool {
    files::file_path(url).is_none()
}

/// The picture that did not come leaves its room there for as long as somebody looks at it, so that nothing moves.
fn held(nova: &Nova, thing: ThingId, item: ItemId, url: &str) -> String {
    let high = nova.see::<Things>().held.get(&result_id(nova, thing, item, url));
    high.map_or_else(String::new, |it| format!("min-height: {it}px"))
}

/// What the person is to look at. All of it opens the thing, and what else one can do with it stands behind the right click.
fn result(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, item: ItemId, it: &CameOut) -> NodeId {
    let (url, name, here) = (it.url, &it.name, nova.desk.is_here(thing));
    let (gone, id) = (is_gone(nova, thing, url), result_id(nova, thing, item, url));
    // What was there last is still to be seen.
    let looks = has_place(nova, thing, item, url, &id);
    let blender = here && FileKind::of(url) == FileKind::Blender && nova.see::<Files>().blender.find().is_none();
    let kind = match url {
        _ if gone => lost(url),
        _ if blender => super::NO_BLENDER,
        _ => it.is,
    };
    let mut room = NodeId::default();
    let at = ui!(retain doc, at =>
        <button class="made-go made-one result" class:made-gone={gone} data-go={if gone { None } else { Some(url) }} data-name={name} disabled={gone} aria-label={says(name, gone, kind)} title={title(url)}>
            if looks { <span class="made-picture"><i:{sign(url)}/><span ref={&mut room} id={&id} class="made-small"></span></span> }
            <span id={line_id(&id)} class="result-line">
                <i:{sign(url)}/>
                <b class="made-name fades">{name}</b>
                <span class="made-kind fades"><span>{kind}</span></span>
                if !gone { <span class="act main result-open">"Open"</span> }
            </span>
        </button>
    );
    if here {
        nova.see::<super::watch::Watch>().looks(nova, url);
    }
    if looks {
        small_in(doc, room, nova, here, id, url);
        if !here {
            doc.set_state(room, Afar(item, url.into()));
        }
    }
    at
}

/// The result of this turn lies on another computer, which is asked for its picture once somebody sees its place.
#[derive(Clone)]
struct Afar(ItemId, String);

/// Whether the card of this has a place for a picture.
fn has_place(nova: &Nova, thing: ThingId, item: ItemId, url: &str, id: &str) -> bool {
    if nova.see::<Things>().none.contains(id) {
        return false;
    }
    if nova.desk.is_here(thing) {
        // A server does something with each visit, so nobody comes there unseen whom the agent did not send.
        return can_show(nova, url) && (!is_site(url) || nova.desk.shown_by(thing, item).is_some());
    }
    // Only a picture comes over the road: a page is drawn where it lies.
    let picture = files::file_path(url).is_some_and(|it| FileKind::of(&it) == FileKind::Picture);
    picture && (nova.see::<Files>().small.contains_key(id) || far::keeps_shots(nova, thing).is_none())
}

/// How high the card is that this room is in, when somebody sees some of it.
fn in_sight(doc: &mut Document, room: NodeId) -> Option<f32> {
    let (place, scroll) = (doc.closest(room, ".result-place")?, doc.closest(room, ".talk-scroll")?);
    let (place, edge) = (doc.rect(place).raw(), doc.rect(scroll).raw());
    (place.y < edge.y + edge.h && place.y + place.h > edge.y).then_some(place.h)
}

/// The rows have their places. A room that is held for nobody goes, and what somebody sees is asked for.
pub fn stand(doc: &mut Document, nova: &Nova, thing: ThingId, scroll: NodeId) {
    for id in nova.see::<Things>().held.keys() {
        // The card has no room of its own any more, and its name stands for it.
        let seen = doc.get_element_by_id(&line_id(id)).and_then(|it| in_sight(doc, it));
        if seen.is_none() {
            let id = id.clone();
            hand(doc, move |n| _ = n.my::<Things>().held.remove(&id));
        }
    }
    asks_afar(doc, nova, thing, scroll);
}

fn line_id(id: &str) -> String {
    format!("line-{id}")
}

fn asks_afar(doc: &mut Document, nova: &Nova, thing: ThingId, scroll: NodeId) {
    if nova.desk.is_here(thing) {
        return;
    }
    let (room, mine) = (doc.rect(scroll).raw(), nova.see::<Files>());
    let mut free = far::free_for_shots(nova, thing);
    for at in doc.query_all_in(scroll, ".result .made-small").unwrap_or_default() {
        let Some(Afar(item, url)) = doc.state::<Afar>(at).cloned() else { continue };
        // As long as it is empty it has no place of its own.
        let place = doc.parent(at).map_or(Rect::default(), |it| doc.rect(it).raw());
        let id = result_id(nova, thing, item, &url);
        let seen = place.y < room.y + room.h && place.y + place.h > room.y;
        if free == 0 || !seen || mine.small.contains_key(&id) || mine.asked.borrow().contains_key(&id) {
            continue;
        }
        let Some(path) = files::file_path(&url) else { continue };
        free -= 1;
        mine.asked.borrow_mut().insert(id.clone(), url);
        // As wide as the card, and of a high one enough of it.
        let wide = (RESULT.1[0] * 2.0) as u32;
        let wants = pictures::Wants::of_card(thing, item, &path, [wide, wide * 3], id);
        hand(doc, move |n| far::asks_shot(n, wants));
    }
}

/// What came of it. Nothing: then there is no place for it either.
pub fn came_from_afar(nova: &mut Nova, id: String, seen: Option<Seen>) {
    match seen {
        Some(it) => {
            let got = upper(&id, Got::Picture(it)).with_tiny();
            came(nova, id, Some(got));
        }
        None => missed(nova, &id),
    }
}

/// The road broke. Once it is there again, whoever sees its place asks for it.
pub fn not_yet_from_afar(nova: &mut Nova, id: &str) {
    nova.my::<Files>().asked.get_mut().remove(id);
}

/// What the sessions that Nova tells of ask, each as the line of a result: a press goes there, where one sees all of it and
/// answers. `item`: the words that they stand under.
pub fn asking(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, item: ItemId, all: &[Asking<'_>]) -> NodeId {
    let whole = nova.see::<Things>().all.contains(&item);
    let shown = if whole { all.len() } else { all.len().min(ASKING) };
    let more = all.len() - shown;
    ui!(retain doc, at =>
        <div class="made-all asking" role="group" aria-label="What waits for your answer">
            for it in &all[..shown], key = it.thing {
                <button class="made-go made-one result" title={it.asks} on:click={{ let to = it.thing; press::opens(move |n| n.act_then_type(|d| d.go(View::Thing(to)))) }}>
                    <span class="result-line">
                        {|doc: &mut Document, at| signs::helps(doc, at, nova.desk.provider(it.thing), Stands::Named)}
                        <b class="made-name fades">{it.name}</b>
                        <span class="made-kind fades"><span>{it.asks}</span></span>
                        <span class="act main result-open">"Open"</span>
                    </span>
                </button>
            }
            if more > 0 { <button class="act bare made-more result-more" aria-expanded="false" on:click={move |doc: &mut Document, ev: &mut Event| turn(doc, ev, thing, item)}>{format!("{more} more")}</button> }
        </div>
    )
}

/// Whether there can be a picture of it at all, as far as one knows before somebody tries.
fn can_show(nova: &Nova, url: &str) -> bool {
    match files::file_path(url).map(|it| FileKind::of(&it)) {
        None | Some(FileKind::Page) => pages::small::can(nova),
        // The system makes them, where it can.
        Some(FileKind::Video | FileKind::Pdf) => cfg!(target_os = "macos"),
        Some(FileKind::Blender) => nova.see::<Files>().blender.find().is_some(),
        Some(FileKind::Sound) => false,
        Some(_) => true,
    }
}

/// One hears it: there is nothing to see of it.
fn quiet(url: &str) -> bool {
    files::file_path(url).is_some_and(|it| FileKind::of(&it) == FileKind::Sound)
}

/// Estimate the two bands once when building the list. Older files may collapse into names later.
pub fn row_height(nova: &Nova, thing: ThingId, item: ItemId, ended: &Ended) -> f32 {
    if let Some(it) = nova.desk.made(thing, item, ended).first().filter(|it| it.main) {
        let id = result_id(nova, thing, item, it.url);
        let looks = has_place(nova, thing, item, it.url, &id);
        let held = nova.see::<Things>().held.get(&id).map_or(0.0, |it| it - RESULT_LINE);
        let more = if ended.came().nth(1).is_some() { 32.0 } else { 0.0 };
        return RESULT_LINE + more + if looks { RESULT.1[1] } else { held };
    }
    let mut pictures = 0;
    let mut names = false;
    for url in ended.came() {
        if quiet(url) {
            names = true;
        } else {
            pictures += 1;
        }
        if pictures >= BESIDE {
            break;
        }
    }
    let previews = match pictures {
        0 => 0.,
        1 => 36.,
        _ => 118.,
    };
    previews + if names && pictures < BESIDE { 28. } else { 0. }
}

pub fn sign(url: &str) -> Icon {
    icon(&Kind::Page { url: url.into(), profile: Profile::Mine }).unwrap_or(Icon::Globe)
}

fn is_gone(nova: &Nova, thing: ThingId, url: &str) -> bool {
    nova.desk.is_here(thing) && nova.see::<Things>().gone.contains(url)
}

/// For who hears it.
fn says(name: &str, gone: bool, fact: &str) -> String {
    format!("{}{name}, {fact}", if gone { "" } else { "Open " })
}

/// Where it is.
fn title(url: &str) -> String {
    files::file_path(url)
        .map_or_else(|| url.split_once("://").map_or(url, |it| it.1).to_owned(), |it| words::short_path(&it))
}

/// The press and the menu are those of every link in a talk.
fn one(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId, item: ItemId, it: &CameOut, many: bool) -> NodeId {
    let (url, name, here) = (it.url, &it.name, nova.desk.is_here(thing));
    let gone = is_gone(nova, thing, url);
    let blender = || FileKind::of(url) == FileKind::Blender && here && nova.see::<Files>().blender.find().is_none();
    // What it is, how large, and what changed.
    let facts: Vec<String> = match it.port {
        _ if gone => vec![lost(url).to_owned()],
        Some(port) => vec![format!("localhost:{port}")],
        None if blender() => vec![super::NO_BLENDER.into()],
        None => {
            let changed = it.lines.map(|(more, less)| {
                let of = |n: u32, sign: &str| if n > 0 { format!("{sign}{n}") } else { String::new() };
                [of(more, "+"), of(less, "\u{2212}")].join(" ").trim().to_owned()
            });
            let large = nova.see::<Things>().facts.get(url).cloned();
            [Some(it.is.to_owned()), large, changed.or_else(|| it.changes())].into_iter().flatten().collect()
        }
    };
    let (id, mut room) = (format!("made-{item}-{url}"), NodeId::default());
    let (keeps, keep) =
        (kept::of(nova, thing).is_some_and(|it| it.url == url), kept::It { url: url.into(), name: name.clone() });
    let at = ui!(retain doc, at =>
        <div class="made-one" class:made-gone={gone}>
            <button class="made-go" data-go={if gone { None } else { Some(url) }} data-name={name} disabled={gone} aria-label={says(name, gone, &facts.join(", "))} title={title(url)}>
                <span class="made-picture"><i:{sign(url)}/><span ref={&mut room} id={&id} class="made-small"></span></span>
                <b class="made-name fades">{name}</b>
                <span class="made-kind digits fades">for fact in &facts, key = fact.clone() { <span>{fact}</span> }</span>
                if !many && !gone { <span class="made-beside"><i:split/></span> }
            </button>
            if !gone {
                <button class="icon mid made-keeps" class:on={keeps} title={kept::word(keeps)} aria-label={format!("{}: {name}", kept::word(keeps))} on:click={press(move |n| kept::turn(n, thing, keep.clone()))}><i:{if keeps { Icon::Pinned } else { Icon::Pin }}/></button>
            }
        </div>
    );
    if here {
        nova.see::<super::watch::Watch>().looks(nova, url);
    }
    small_in(doc, room, nova, here && !gone, id, url);
    at
}

/// Why it cannot be pressed.
pub fn lost(url: &str) -> &'static str {
    if files::file_path(url).is_some() { "Gone" } else { "Stopped" }
}

/// The small picture of what this address leads to, in a room with this id. Only the computer that has it can make it.
pub fn small_in(doc: &mut Document, room: NodeId, nova: &Nova, here: bool, id: String, url: &str) {
    let points = room_of(&id);
    picture_in(doc, room, nova, here, id, url, points);
}

/// Whose picture stands there, and that one: a press opens it, and it is seen until the whole one was read. The same one is not
/// made anew with every change around it.
struct Whose(String, Option<Got>);

/// So many have come for the Library. Another number: some of those that it asked for are here.
pub fn arrived(nova: &Nova) -> u64 {
    nova.see::<Files>().arrived
}

/// Whether the picture of this one has yet to come into its room. That of another one leaves it at once.
pub fn is_due(doc: &mut Document, room: NodeId, id: &str) -> bool {
    if doc.state::<Whose>(room).is_some_and(|it| it.0 != id) {
        doc.take_state::<Whose>(room);
        doc.children(room).to_vec().into_iter().for_each(|it| doc.remove(it));
        holds(doc, room, false);
    }
    doc.children(room).is_empty()
}

/// The same, made for so many points.
pub fn picture_in(doc: &mut Document, room: NodeId, nova: &Nova, here: bool, id: String, url: &str, points: [f32; 2]) {
    let mine = nova.see::<Files>();
    // It stood where the agent spoke of it, and stands at the end of that turn now.
    let moved = || {
        let of = mine.asked.borrow();
        let same = of.iter().find(|(was, of)| is_result(was) && *of == url && mine.small.contains_key(*was))?;
        mine.small.get(same.0, nova.clock)
    };
    let got = mine.small.get(&id, nova.clock).or_else(|| if is_result(&id) { moved() } else { None });
    // One that stands there needs no other copy of itself.
    let stands = |doc: &Document, there: bool| {
        doc.state::<Whose>(room).is_some_and(|it| it.0 == id && it.1.is_some() == there)
            && !doc.children(room).is_empty()
    };
    let whole = |it: &Whose| it.0 == id && it.1.as_ref().is_some_and(|it| !it.is_tiny());
    if got.is_none_or(Got::is_tiny) && doc.state::<Whose>(room).is_some_and(whole) && stands(doc, true) {
        return;
    }
    if !stands(doc, got.is_some()) {
        fill(doc, room, &id, got);
    }
    if !mine.small.contains_key(&id) && here && mine.asked.borrow_mut().insert(id.clone(), url.into()).is_none() {
        let more = match (is_site(url), is_result(&id)) {
            (true, true) => Some(0).filter(|_| !nova.see::<Things>().gone.contains(url)),
            // The agent only named it, and nobody looked at it.
            (true, false) if id.starts_with("made-") => None,
            _ => Some(2),
        };
        asks(nova, id, url.into(), points, more);
    }
}

/// The same of what stands in a talk as words: a table, a chart.
pub fn words_in(doc: &mut Document, room: NodeId, id: String, text: &str) {
    let text = &*crate::shown::charts(text);
    let same = |it: &Whose| it.0 == id && matches!(&it.1, Some(Got::Words(had)) if **had == *text);
    if !doc.state::<Whose>(room).is_some_and(same) {
        fill(doc, room, &id, Some(&Got::Words(text.into())));
    }
}

/// It waits to be made. When too many wait and nobody comes to it, it can be asked for again.
struct Waits(Option<(Post, String)>);

impl Waits {
    /// Somebody makes it now.
    fn begun(mut self) {
        self.0 = None;
    }
}

impl Drop for Waits {
    fn drop(&mut self) {
        if let Some((post, id)) = self.0.take() {
            post.send(move |n| _ = n.quiet::<Files>().asked.get_mut().remove(&id));
        }
    }
}

/// `more`: how often a page may still be opened when there is nothing on its picture yet. Nothing: it is not opened at all.
fn asks(nova: &Nova, id: String, url: String, points: [f32; 2], more: Option<u32>) {
    let (post, data) = (nova.post(), nova.data.clone());
    let path = files::file_path(&url).map(PathBuf::from);
    let kind = path.as_ref().map_or(FileKind::Page, |it| FileKind::of(&it.to_string_lossy()));
    let by_the_system = matches!(kind, FileKind::Video | FileKind::Pdf);
    let looks_only = kind == FileKind::Page && in_library(&id);
    let waits = Waits(Some((nova.post(), id.clone())));
    nova.see::<Files>().draws.soon(by_the_system, move |draws| {
        waits.begun();
        if looks_only {
            // For a look at many things no page is opened: the last picture of it, or its sign.
            let made = || path.as_ref().and_then(|path| small::of_file(path, ROOM, &data));
            let got = small::last_of(&url, &data).or_else(|| small::read(&made()?));
            let got = got.map(|it| begins(&id, no_finer(it)));
            return post.send(move |n| came(n, id, got));
        }
        // What Blender makes of its file comes later than the file.
        let kept = match &path {
            _ if kind == FileKind::Blender => None,
            Some(path) => small::of_file(path, points, &data),
            None => Some(small::of_page(&id, &data)),
        };
        // Some pictures take the system a while.
        if let Some(fact) = path.as_ref().and_then(|path| read::fact(path, kind)) {
            let url = url.clone();
            post.send(move |n| _ = n.my::<Things>().facts.insert(url, fact));
        }
        let had = kept.as_deref().and_then(small::read);
        if had.is_none() && kind == FileKind::Page {
            let once = || path.is_some() || !is_result(&id) || small::is_first(&id, &data);
            return match more.filter(|_| once()) {
                Some(more) => post.send(move |n| page(n, id, url, points, more, kept)),
                None => post.send(move |n| missed(n, &id)),
            };
        }
        let got = had.or_else(|| {
            let path = path.as_ref()?;
            let got = if by_the_system { draws.by_the_system(path) } else { sized(path, &data, points) }?;
            let got = if kind == FileKind::Pdf { begins(&id, got) } else { got };
            kept.iter().for_each(|at| small::write(at, &got));
            Some(got)
        });
        let size = got
            .as_ref()
            .and_then(|it| if let Got::Picture(it) = it { Some(it.size) } else { None })
            .filter(|_| kind == FileKind::Picture);
        // Its card shows only the upper part. Whoever opens it sees all of it at once, so that is kept too, small.
        let all = match &got {
            Some(Got::Picture(it)) if kind == FileKind::Picture && is_result(&id) => {
                Some((format!("{WHOLE}{id}"), Got::Picture(it.clone().fitting([512.0; 2]))))
            }
            _ => None,
        };
        let got = got.map(|it| upper(&id, it)).map(Got::with_tiny);
        post.send(move |n| {
            if let Some((id, all)) = all {
                n.quiet::<Files>().asked.get_mut().insert(id.clone(), url.clone());
                came(n, id, Some(all));
            }
            if let Some(size) = size {
                n.my::<Things>().facts.insert(url, format!("{:.0} by {:.0}", size.w, size.h));
            }
            match got {
                Some(Got::Plug(it)) => plugged(n, id, it, kept),
                None => missed(n, &id),
                got => came(n, id, got),
            }
        });
    });
}

/// The picture of a page was made for the card of a talk, which is larger.
fn no_finer(got: Got) -> Got {
    if let Got::Picture(it) = got { Got::Picture(it.fitting([1_000.0; 2])) } else { got }
}

/// Of a result only what its card shows: as wide as that, from the top.
fn upper(id: &str, got: Got) -> Got {
    match got {
        Got::Picture(it) if is_result(id) && is_cut(it.size) => Got::Picture(it.filling(RESULT.1.map(|it| it * 2.0))),
        got => got,
    }
}

/// The card of a turn has only the upper part of it.
pub(super) fn is_part(id: &str) -> bool {
    is_result(id)
}

fn is_result(id: &str) -> bool {
    id.starts_with(RESULT.0)
}

/// As wide as the card it is higher than that, and it is no small sign that would be seen much too large.
fn is_cut(size: Size) -> bool {
    let [w, h] = RESULT.1;
    size.w >= w / 1.5 && size.h * w > size.w * h * 1.02
}

/// Nobody can make this one. A result is its line alone then, in the room that its card had for as long as somebody looks at it. All
/// others have their sign.
fn missed(nova: &mut Nova, id: &str) {
    if !is_result(id) {
        return;
    }
    let id = id.to_owned();
    nova.later(move |doc, nova| {
        let high = doc.get_element_by_id(&id).and_then(|it| in_sight(doc, it)).map(|it| it / nova.larger());
        hand(doc, move |n| {
            // Not sooner, or whoever still sees its place asks for it once more.
            n.quiet::<Files>().asked.get_mut().remove(&id);
            let mine = n.my::<Things>();
            mine.held.extend(high.map(|it| (id.clone(), it)));
            mine.none.insert(id);
        });
    });
}

/// Of a page and a paper the Library shows the upper part as wide as its card, so that one can read it, and it fades out
/// to the end. That is in the picture itself and costs nothing any more.
fn begins(id: &str, got: Got) -> Got {
    let Got::Picture(Seen { is: Drawn::Dots(it), .. }) = &got else { return got };
    if !id.starts_with(IN_LIBRARY.0) {
        return got;
    }
    let [w, h] = IN_LIBRARY.1;
    let card = ((it.width as f32 * h / w) as u32).max(1);
    let high = card.min(it.height).max(1);
    let row = |y: usize| {
        let seen = 1.0 - ((y as f32 / high as f32 - FADES) / (1.0 - FADES)).max(0.0);
        move |dot: &[u8; 4]| PremulRgba8(dot.map(|part| (f32::from(part) * seen) as u8))
    };
    let wide = it.width as usize;
    let dots = it.bytes.as_chunks().0.iter().enumerate().take(wide * high as usize);
    let mut pixels: Vec<_> = dots.map(|(n, dot)| row(n / wide)(dot)).collect();
    // One that is lower than the card is not cut at its sides: under it is the ground.
    pixels.resize(wide * card as usize, PremulRgba8([0; 4]));
    // On the ground of the card, whatever was on its own.
    Got::Picture(Seen { on_light: false, ..Seen::dots(PremulBitmap { width: it.width, height: card, pixels }) })
}

/// Whether `begins` made its picture, which then fades in itself.
fn has_faded(id: &str) -> bool {
    let file = id.find("-file:").and_then(|at| files::file_path(&id[at + 1..]));
    let kind = file.map_or(FileKind::Page, |it| FileKind::of(&it));
    id.starts_with(IN_LIBRARY.0) && matches!(kind, FileKind::Page | FileKind::Pdf)
}

/// From here on it fades, of its height, evenly to the ground. `.made-upper .made-page` has the same.
const FADES: f32 = 0.45;

fn in_library(id: &str) -> bool {
    id.strip_prefix("beside-").unwrap_or(id).starts_with(IN_LIBRARY.0)
}

/// A drawing is drawn where the letters are, beside the pictures of the window.
fn plugged(nova: &mut Nova, id: String, it: Arc<Plugged>, kept: Option<PathBuf>) {
    nova.later(move |doc, _| {
        let then = move |doc: &mut Document, dots| {
            let got = Got::Picture(Seen { on_light: false, ..Seen::dots(dots) });
            let copy = got.clone();
            _ = std::thread::spawn(move || kept.iter().for_each(|at| small::write(at, &copy)));
            hand(doc, move |n| came(n, id, Some(got)));
        };
        (it.by.small)(doc, &*it.it, Box::new(then));
    });
}

/// As in a window that was just opened.
#[cfg(test)]
pub fn forgets(nova: &mut Nova) {
    let mine = nova.my::<Files>();
    mine.small.retain(|_| false);
    mine.asked.get_mut().clear();
    let mine = nova.my::<Things>();
    mine.none.clear();
    mine.held.clear();
}

/// Some of these are kept, or on their way.
pub fn has_small(nova: &Nova, which: impl Fn(&str) -> bool) -> bool {
    let mine = nova.see::<Files>();
    mine.small.keys().any(|id| which(id)) || mine.asked.borrow().keys().any(|id| which(id))
}

/// These are well out of sight. The disk has what took a while to make.
pub fn lets_go(nova: &mut Nova, which: impl Fn(&str) -> bool) {
    let mine = nova.quiet::<Files>();
    mine.small.retain(|id| !which(id));
    let small = &mine.small;
    // What is being made still comes, or was let go before somebody began with it.
    mine.asked.get_mut().retain(|id, _| !which(id) || small.contains_key(id));
}

/// The engine of the browser opens it for a moment, unseen.
fn page(nova: &mut Nova, id: String, url: String, points: [f32; 2], more: u32, kept: Option<PathBuf>) {
    let to = url.clone();
    pages::small(nova, &to, move |n, got| {
        let post = n.post();
        match got {
            Some(it) if blank(&it) && more > 0 => {
                _ = std::thread::spawn(move || {
                    std::thread::sleep(AGAIN);
                    post.send(move |n| asks(n, id, url, points, Some(more - 1)));
                })
            }
            Some(it) if !blank(&it) => {
                let data = n.data.clone();
                _ = std::thread::spawn(move || {
                    let got = of_a_site(it, [points[0].max(LAST[0]), points[1].max(LAST[1])]);
                    let shows = upper(&id, got.clone());
                    let at = kept.unwrap_or_else(|| small::of_page(&url, &data));
                    small::write_page(&at, &url, &data, &got);
                    post.send(move |n| {
                        // The Library looks once more.
                        let mine = n.my::<Files>();
                        mine.small.retain(|id| !(in_library(id) && id.ends_with(&url)));
                        mine.asked.get_mut().retain(|id, of| !in_library(id) || *of != url);
                        came(n, id, Some(shows));
                    });
                })
            }
            _ => missed(n, &id),
        }
    });
}

/// With as many dots as the small picture of a file has at most.
fn of_a_site(it: PremulBitmap, points: [f32; 2]) -> Got {
    // One that is as wide as the words is read, so it has a dot for each of a fine screen.
    let most = if points[0] >= RESULT.1[0] { points[0] * 2.0 } else { (points[0] * 4.0).clamp(512.0, 1_000.0) };
    Got::Picture(Seen::dots(pages::no_wider(it, most.max(1_000.0) as u32 * 3 / 2)).fitting([most; 2]))
}

/// A page that has drawn nothing yet: one colour everywhere. It is no picture of anything.
fn blank(it: &PremulBitmap) -> bool {
    let Some(first) = it.pixels.first() else { return true };
    it.pixels.iter().all(|dot| dot.0.iter().zip(first.0).all(|(a, b)| a.abs_diff(b) < 6))
}

/// There is more to see of this file than when its cards were made.
pub fn again(nova: &mut Nova, path: &Path) {
    // One whose picture is not kept any more stands there still.
    let url = files::file_url(&path.to_string_lossy());
    let its = url.clone();
    nova.later(move |doc, nova| {
        let url = its;
        for at in doc.query_all(".made-small").unwrap_or_default() {
            let id = doc.attr(at, "id").and_then(|it| it.text()).filter(|it| it.ends_with(&url));
            let Some(id) = id.map(|it| it.into_owned()) else { continue };
            if nova.see::<Files>().asked.borrow_mut().insert(id.clone(), url.clone()).is_none() {
                asks(nova, id.clone(), url.clone(), room_of(&id), Some(2));
            }
        }
    });
    if nova.see::<Things>().none.iter().any(|it| it.ends_with(&url)) {
        nova.my::<Things>().none.retain(|it| !it.ends_with(&url));
    }
    let all = nova.see::<Files>().asked.borrow().clone();
    let its = all
        .into_iter()
        .filter(|(id, url)| !id.starts_with(WHOLE) && files::file_path(url).is_some_and(|it| Path::new(&it) == path));
    its.for_each(|(id, url)| {
        let room = room_of(&id);
        asks(nova, id, url, room, Some(2))
    });
}

fn room_of(id: &str) -> [f32; 2] {
    match id {
        _ if id.starts_with("large-") => super::kept::ROOM,
        _ if id.starts_with(IN_LIBRARY.0) => IN_LIBRARY.1,
        _ if is_result(id) => RESULT.1,
        _ => ROOM,
    }
}

pub(super) fn came(nova: &mut Nova, id: String, got: Option<Got>) {
    let Some(got) = got else { return };
    let now = nova.clock;
    let mine = nova.my::<Files>();
    for gone in mine.small.put(id.clone(), got.clone(), got.weighs(), now) {
        mine.asked.get_mut().remove(&gone);
    }
    // The Library puts the first ones in by itself, a few with each picture and those in sight before the others.
    let its = id.starts_with(IN_LIBRARY.0);
    mine.arrived += u64::from(its);
    nova.later(move |doc, _| match doc.get_element_by_id(&id) {
        Some(at) if its && doc.children(at).is_empty() => doc.wake_at(doc.now),
        Some(at) => fill(doc, at, &id, Some(&got)),
        None => {}
    });
}

/// Its beginning, and nothing for what only the pane itself can show.
#[cfg(test)]
pub fn small(path: &Path, data: &Path) -> Option<Got> {
    match FileKind::of(&path.to_string_lossy()) {
        FileKind::Video | FileKind::Pdf => Draws::default().by_the_system(path),
        _ => sized(path, data, ROOM),
    }
}

/// The same for a room of so many points.
pub fn sized(path: &Path, data: &Path, room: [f32; 2]) -> Option<Got> {
    let kind = FileKind::of(&path.to_string_lossy());
    // What Blender has made of its file already says more than the picture inside.
    let made = read::made(path, data).filter(|it| kind == FileKind::Blender && it.exists());
    let (path, kind) = made.as_deref().map_or((path, kind), |it| (it, FileKind::Solid));
    match read::read(path, kind, 4_096, (room[0] * 4.0).max(512.0) as u32).ok()? {
        // On the ground that it has in its pane, however dark it is.
        Got::Solid(it) => Some(Got::Picture(Seen { on_light: false, ..Seen::dots(model(&it.mesh, room)?) })),
        Got::Page => None,
        // Nothing is written in it yet: its sign stays.
        Got::Words(it) if it.trim().is_empty() => None,
        Got::Lines(it) if it.all.trim().is_empty() => None,
        Got::Table(it) if it.len() == 0 => None,
        got => Some(got),
    }
}

/// A table of so few rows and so few letters beside each other, which stands there in large letters.
const FEW: [usize; 2] = [5, 24];

fn is_few(text: &str) -> bool {
    // With the line under its head.
    text.starts_with("| ")
        && text.lines().count() <= FEW[0] + 1
        && text.lines().all(|it| it.starts_with("| -") || it.chars().count() <= FEW[1] + 6)
}

/// Its sign goes while there is more to see. Said by a class: to ask with `:has()` whether anything stands in it goes through
/// every word of every small picture, with each picture of the window in which one comes.
fn holds(doc: &mut Document, room: NodeId, shows: bool) {
    if let Some(picture) = doc.parent(room) {
        doc.toggle_class(picture, "made-shows", shows);
    }
}

fn fill(doc: &mut Document, at: NodeId, id: &str, got: Option<&Got>) {
    doc.set_state(at, Whose(id.into(), got.cloned()));
    doc.children(at).to_vec().into_iter().for_each(|it| doc.remove(it));
    holds(doc, at, matches!(got, Some(Got::Picture(_) | Got::Words(_) | Got::Lines(_) | Got::Table(_))));
    match got {
        Some(Got::Picture(seen)) => {
            // It fills its room when that costs only its edges. What is much longer is there as a whole.
            let size = seen.size;
            let [w, h] = room_of(id);
            let (x, y) = (w / size.w.max(1.0), h / size.h.max(1.0));
            let library = in_library(id);
            // What was cut from a higher one is just as high as the card.
            let cut = is_result(id) && size.w >= w / 1.5 && size.h * w >= size.w * h * 0.99;
            let shot = ui!(retain doc, at => <span class="made-shot" class:made-on-light={seen.on_light} class:made-fades={library && !has_faded(id) || cut}></span>);
            let near = match &seen.is {
                _ if is_result(id) => 1.0,
                _ if x.max(y) < x.min(y) * 1.4 => x.max(y) / x.min(y).min(1.0),
                _ => 1.0,
            };
            let mut stage = Stage::new(doc, shot, seen, near);
            (stage.upper, stage.card) = (library || cut, is_result(id));
            doc.set_painted(shot, stage);
        }
        Some(Got::Words(text)) => {
            // What it names cannot be reached in there: the whole is one button.
            let chart = text.starts_with("```");
            // Also in the library that stands beside a talk.
            let large = chart && in_library(id);
            let page = ui!(retain doc, at => <span class="made-page answer" class:made-chart={chart} class:graph-small={large} class:made-few={is_few(text)} inert={true}></span>);
            rows::page(doc, page, text);
        }
        Some(Got::Lines(text)) => {
            ui!(retain doc, at => <span class="made-page made-code">{text.all.as_str()}</span>);
        }
        Some(Got::Table(table)) => {
            let letters: usize = table.columns.iter().map(|it| it.0 + 3).sum();
            let few = table.len() <= FEW[0] && letters <= FEW[1];
            ui!(retain doc, at =>
                <span class="made-page" class:made-few={few}>
                    for i in 0..table.len().min(9), key = i { <span>{|doc: &mut Document, at| cells(doc, at, table, i)}</span> }
                </span>
            );
        }
        _ => {}
    }
}

/// A model as its stage shows it at first, without a graphics card: from the eye of its scene, else as a whole, a little
/// from the side and from above.
fn model(mesh: &Mesh, room: [f32; 2]) -> Option<PremulBitmap> {
    // Twice as many dots as a fine screen shows, and then half of them.
    let (wide, high) = (room[0] as usize * 4, room[1] as usize * 4);
    let eye = mesh.viewpoint.as_ref().filter(|it| it.ortho.is_none());
    let back = eye.map_or(Vec3::new(0.5, 0.45, 0.74), |it| -it.direction).normalize();
    let right = eye.map_or(Vec3::Y, |it| it.up).cross(back).normalize();
    let up = back.cross(right);
    // From here on x goes to the right, y down and z to the eye, which is at nought when the scene has one.
    let turned = |it: Vec3| Vec3::new(it.dot(right), -it.dot(up), it.dot(back));
    let light = turned(Vec3::new(0.25, 0.8, 0.55).normalize());
    let from = eye.map_or(Vec3::ZERO, |it| it.position);
    let seen: Vec<Vec3> = mesh.positions.iter().map(|it| turned(*it - from)).collect();
    let used = || mesh.indices.iter().filter_map(|i| seen.get(*i as usize)).filter(|it| it.is_finite()).copied();
    let (least, most) = (used().reduce(Vec3::min)?, used().reduce(Vec3::max)?);
    let size = (most - least).max(Vec3::splat(f32::EPSILON));
    let middle = Vec3::new(wide as f32, high as f32, 0.0) / 2.0;
    let by = eye.map_or((wide as f32 / size.x).min(high as f32 / size.y) * 0.84, |it| middle.y / (it.fov / 2.0).tan());
    // On the picture. The nearer, the more is its z.
    let flat = |it: Vec3| match eye {
        Some(_) => Vec3::new(it.x * by, it.y * by, 1.0) / -it.z + middle,
        None => (it - (least + most) / 2.0) * by + middle,
    };
    let near = -size.length() / 10_000.0;
    let mut dots = vec![(f32::NEG_INFINITY, PremulRgba8([0; 4])); wide * high];
    let glass = |it: &Part| {
        it.material.and_then(|it| mesh.materials.get(it)).is_some_and(|it| it.alpha_mode == AlphaMode::Blend)
    };
    let parts = || mesh.parts.iter().filter(|it| it.primitive == Primitive::Triangles);
    // Glass hides nothing, unless all of it says that it is glass.
    let all = parts().all(glass);
    for part in parts().filter(|it| all || !glass(it)) {
        let material = part.material.and_then(|it| mesh.materials.get(it));
        let colour = material.and_then(|it| it.diffuse).unwrap_or([0.79; 3]);
        let glow = material.filter(|it| it.emissive_map.is_none()).and_then(|it| it.emissive).unwrap_or_default();
        for three in mesh.indices.get(part.range.start as usize..part.range.end as usize)?.as_chunks().0 {
            let [Some(a), Some(b), Some(c)] = three.map(|i| seen.get(i as usize).copied()) else { continue };
            let side = (b - a).cross(c - a);
            if !side.is_finite() || side == Vec3::ZERO {
                continue;
            }
            // The side that one sees.
            let to_eye = if eye.is_some() { -a } else { Vec3::Z };
            let shade = 0.42 + 0.58 * (side.normalize() * side.dot(to_eye).signum()).dot(light).max(0.0);
            let [red, green, blue] = [0, 1, 2].map(|i| ((colour[i] * shade + glow[i]).clamp(0.0, 1.0) * 255.0) as u8);
            // What lies behind the eye is cut off.
            let mut corners = vec![];
            for (one, next) in [(a, b), (b, c), (c, a)] {
                let (here, there) = (eye.is_none() || one.z <= near, eye.is_none() || next.z <= near);
                corners.extend(here.then_some(one));
                corners.extend((here != there).then(|| one + (next - one) * ((near - one.z) / (next.z - one.z))));
            }
            let corners: Vec<Vec3> = corners.into_iter().map(flat).collect();
            for i in 2..corners.len() {
                let (a, b, c) = (corners[0], corners[i - 1], corners[i]);
                let room = (b - a).cross(c - a).z;
                let (from, to) = (a.min(b).min(c).max(Vec3::ZERO), a.max(b).max(c).max(Vec3::ZERO));
                for y in from.y as usize..=(to.y as usize).min(high - 1) {
                    for x in from.x as usize..=(to.x as usize).min(wide - 1) {
                        let (px, py) = (x as f32 + 0.5 - a.x, y as f32 + 0.5 - a.y);
                        let v = (px * (c.y - a.y) - (c.x - a.x) * py) / room;
                        let w = ((b.x - a.x) * py - px * (b.y - a.y)) / room;
                        let near = a.z + v * (b.z - a.z) + w * (c.z - a.z);
                        let dot = &mut dots[y * wide + x];
                        if v >= 0.0 && w >= 0.0 && v + w <= 1.0 && near > dot.0 {
                            *dot = (near, PremulRgba8([red, green, blue, 255]));
                        }
                    }
                }
            }
        }
    }
    let all =
        PremulBitmap { width: wide as u32, height: high as u32, pixels: dots.into_iter().map(|it| it.1).collect() };
    Some(stencil_image::halve(&all))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// White paper goes evenly to the ground from about the middle on: no dark stain at its end.
    #[test]
    fn a_paper_in_the_library_fades_evenly_from_its_middle() {
        let white = || PremulBitmap { width: 128, height: 400, pixels: vec![PremulRgba8([255; 4]); 128 * 400] };
        let Got::Picture(Seen { is: Drawn::Dots(it), .. }) = begins("library-1", Got::Picture(Seen::dots(white())))
        else {
            panic!("no picture")
        };
        assert_eq!((it.width, it.height), (128, 96));
        let rows: Vec<i32> = (0..96).map(|y| i32::from(it.bytes[y * 128 * 4])).collect();
        assert!(rows[..43].iter().all(|it| *it == 255), "{rows:?}");
        assert!(rows[95] < 8, "{rows:?}");
        let steps: Vec<_> = rows[44..].windows(2).map(|it| it[0] - it[1]).collect();
        assert!(steps.iter().all(|it| (3..=6).contains(it)), "{steps:?}");
    }

    /// A window is wider than a card. All of its width is there, with the ground under it.
    #[test]
    fn a_low_page_in_the_library_keeps_its_sides() {
        let low = PremulBitmap { width: 128, height: 64, pixels: vec![PremulRgba8([255; 4]); 128 * 64] };
        let Got::Picture(Seen { is: Drawn::Dots(it), .. }) = begins("library-1", Got::Picture(Seen::dots(low))) else {
            panic!("no picture")
        };
        assert_eq!((it.width, it.height), (128, 96));
        let row = |y: usize| it.bytes[y * 128 * 4];
        assert_eq!((row(0), row(28), row(64), row(95)), (255, 255, 0, 0));
        assert!((1..12).contains(&row(63)), "{}", row(63));
    }

    /// The card under an answer may open a page for its picture. The Library shows the last one there is, and opens none.
    #[test]
    fn the_library_opens_no_page_for_its_picture() {
        let mut s = crate::tests::Screen::new();
        // Closed it would let go of what comes for it.
        s.window.nova.act(|d| d.go(nova_desk::View::Control));
        s.run(300.0);
        s.press("#came-library");
        s.until("the Library", |s| !s.all(".library").is_empty());
        let path = s.folder().join("till.html");
        std::fs::write(&path, "<h1>Till</h1>").unwrap();
        let url = files::file_url(&path.to_string_lossy());
        let nova = &mut s.window.nova;
        pages::small::fills(nova);
        asks(nova, format!("library-1-{url}"), url.clone(), IN_LIBRARY.1, Some(2));
        // What is asked for later has come: so has this.
        asks(nova, format!("made-1-{url}"), url.clone(), ROOM, Some(2));
        s.until("the card of the talk asks", |s| pages::small::waits(&s.window.nova) > 0);
        s.run(100.0);
        let nova = &mut s.window.nova;
        assert_eq!(pages::small::waits(nova), 1, "the Library asked for one, too");
        assert!(!nova.see::<Files>().small.contains_key(&format!("library-1-{url}")));
        small::saw(&url, &nova.data, vec![PremulRgba8([200, 90, 60, 255]); 640 * 480]);
        asks(nova, format!("library-1-{url}"), url.clone(), IN_LIBRARY.1, Some(2));
        s.until("its last picture", |s| s.window.nova.see::<Files>().small.contains_key(&format!("library-1-{url}")));
        assert_eq!(pages::small::waits(&s.window.nova), 1);
    }

    /// "Each picture is written once. Then the 200 hold as many pages as before."
    #[test]
    fn the_picture_of_a_page_is_written_once_for_its_card_and_for_the_library() {
        let mut s = crate::tests::Screen::new();
        s.window.nova.act(|d| d.go(nova_desk::View::Control));
        s.run(300.0);
        s.press("#came-library");
        s.until("the Library", |s| !s.all(".library").is_empty());
        let path = s.folder().join("till.html");
        std::fs::write(&path, "<h1>Till</h1>").unwrap();
        let (url, site) = (files::file_url(&path.to_string_lossy()), "http://localhost:8080/".to_owned());
        let nova = &mut s.window.nova;
        pages::small::fills(nova);
        for (n, of) in [(1, &url), (2, &url), (1, &site)] {
            let nova = &mut s.window.nova;
            nova.my::<Files>().small.retain(|_| false);
            let had = std::fs::read_dir(nova.data.join("small")).map_or(0, Iterator::count);
            let id = format!("made-{n}-{of}");
            asks(nova, id.clone(), of.clone(), ROOM, Some(2));
            if n == 1 {
                s.until("it is to be drawn", |s| pages::small::waits(&s.window.nova) == 1);
                let mut pixels = vec![PremulRgba8([200, 90, 60, 255]); 1_280 * 960];
                pixels[..9_000].fill(PremulRgba8([20, 20, 20, 255]));
                pages::small::shows(&mut s.window.nova, PremulBitmap { width: 1_280, height: 960, pixels });
            }
            s.until("its picture", |s| s.window.nova.see::<Files>().small.contains_key(&id));
            let nova = &mut s.window.nova;
            let all = std::fs::read_dir(nova.data.join("small")).unwrap().count();
            assert_eq!(all - had, usize::from(n == 1), "{id}");
            asks(nova, format!("library-1-{of}"), of.clone(), IN_LIBRARY.1, Some(2));
            let its =
                |s: &crate::tests::Screen| s.window.nova.see::<Files>().small.contains_key(&format!("library-1-{of}"));
            s.until("the Library has it, too", its);
        }
    }

    #[test]
    fn a_new_preview_keeps_the_other_warm_previews_and_unfinished_requests() {
        let mut s = crate::tests::Screen::new();
        let nova = &mut s.window.nova;
        let fresh = |nova: &mut Nova, i: usize| {
            let id = format!("thumb-{i}");
            nova.my::<Files>().asked.borrow_mut().insert(id.clone(), format!("file:///{i}.svg"));
            came(nova, id, Some(Got::Words("ready".into())));
        };
        for i in 0..KEPT {
            fresh(nova, i);
        }
        nova.my::<Files>().asked.borrow_mut().insert("pending".into(), "file:///slow.svg".into());
        fresh(nova, KEPT);
        let files = nova.see::<Files>();
        println!("after {} previews, {} warm, {} tracked", KEPT + 1, files.small.len(), files.asked.borrow().len());
        assert_eq!(files.small.len(), KEPT);
        assert!(files.small.contains_key("thumb-1"));
        assert!(!files.small.contains_key("thumb-0"));
        assert!(files.asked.borrow().contains_key("pending"));
        assert!(!files.asked.borrow().contains_key("thumb-0"));
        fresh(nova, KEPT);
        assert_eq!(nova.see::<Files>().small.len(), KEPT, "a refresh needs no eviction");
        fresh(nova, KEPT + 1);
        assert_eq!(nova.see::<Files>().small.len(), KEPT);
        assert!(!nova.see::<Files>().small.contains_key("thumb-1"));
    }

    /// It had 1,000 across for a card of 132 points: 2.4 MB, and as much again at the graphics card.
    #[test]
    fn the_picture_of_a_site_has_no_more_dots_than_that_of_a_file() {
        let dots = |points| {
            let pixels = vec![PremulRgba8([200, 100, 0, 255]); 2_000 * 1_180];
            match of_a_site(PremulBitmap { width: 2_000, height: 1_180, pixels }, points) {
                Got::Picture(Seen { is: read::Drawn::Dots(it), .. }) => [it.width, it.height],
                _ => [0, 0],
            }
        };
        assert_eq!(dots(ROOM), [528, 312]);
        assert_eq!(dots(super::super::kept::ROOM), [1_000, 590]);
    }
}
