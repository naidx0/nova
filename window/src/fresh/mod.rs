//! A new tab is a box. As long as it is empty, what one could go on with stands under it, and while one types what Enter
//! will do with it: a page, a command, a folder, or an agent. The likeliest is first, and Down means another.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use nova_desk::{HERE, View, words};
use nova_model::{Kind, Profile, ThingId};
use stencil_ui::{
    Document, Event, ExitTransition, ItemSelection, Key, NodeId, ScrollBehavior, ScrollBlock, Sheet, Tag, sheet, ui,
};

use crate::nova::{Nova, box_id, now};
use crate::once::once;
use crate::pages::{self, Hit, Is};
use crate::press::{drawn_in, focus, opens, press, soon};
use crate::start::Icon;
use crate::talk::{self, compose, folders, models, projects};
use crate::top::bundles;
use crate::{control, marks, plugs, rove, setup, terminal};

#[cfg(test)]
mod down_tests;
pub mod going;
#[cfg(test)]
mod going_tests;
pub mod half;
#[cfg(test)]
mod half_tests;
pub mod ideas;
#[cfg(test)]
mod middle_tests;
pub mod runs;
#[cfg(test)]
pub mod tests;

pub const SHEET: Sheet = sheet!("fresh.css");

/// What stays free over the box at the upper edge, how far a page goes at the least, and in how much a row goes out under
/// the box, as at the lower edge.
const EDGE: f32 = 12.0;
const LEAST: f32 = 48.0;
const FADES: f32 = 28.0;
/// So many stand there to go on with, and so many in one column of what goes on now. With less room it is fewer.
const LATELY: usize = 5;
pub const COLUMN: usize = 5;
/// In a low window the box goes up by as much as three to go on with need: the row of kinds, a heading, those three and the
/// press for all of them.
const NEEDS: f32 = 40.0 + 12.0 + 32.0 + 3.0 * ROW + WAY + FADES;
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

/// How often it was looked for what the words in the box can mean.
#[cfg(test)]
thread_local! { pub static FOUND: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

/// The likeliest first. In doubt it is for an agent.
pub fn ways(nova: &Nova, thing: ThingId) -> Vec<Way> {
    #[cfg(test)]
    FOUND.set(FOUND.get() + 1);
    if let Some(link) = link(nova, thing) {
        return setup::named(nova, &link).map(Way::Talk).into_iter().collect();
    }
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
    let (sure, other): (Vec<_>, Vec<_>) = pages::fits(nova, thing)
        .into_iter()
        .partition(|it| matches!(it.is, Is::Typed | Is::Named | Is::There(_)) || begins(it));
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
    // In the half of a split what is open comes there at once, so it is first.
    let mut talks = talks;
    let offered = nova.desk.offered(thing);
    talks.sort_by_key(|id| !offered.iter().any(|it| it.main == View::Thing(*id)));
    let talks = talks.into_iter().take(TALKS).map(Way::Talk);
    let mut all: Vec<_> =
        first.into_iter().chain(two).chain(talks).chain(sure).chain(other.into_iter().map(Way::Page)).collect();
    all.truncate(WAYS);
    all
}

/// Whether there is any, which is asked in every picture. To find them goes through all sessions and all pages that one knows,
/// and for words in the box there is always an agent to ask.
pub fn has_ways(nova: &Nova, thing: ThingId) -> bool {
    if link(nova, thing).is_some() || pages::begins(nova, thing) {
        return !ways(nova, thing).is_empty();
    }
    let paper = nova.desk.paper(thing);
    !paper.text.trim().is_empty() && paper.files.is_empty() && nova.desk.thing(thing).is_none()
}

/// The link of Nova that stands in the box of a new tab. In a talk it is a message.
pub fn link(nova: &Nova, thing: ThingId) -> Option<String> {
    let paper = nova.desk.paper(thing);
    let new = nova.desk.thing(thing).is_none() && paper.files.is_empty();
    (new && setup::is_link(&paper.text)).then(|| paper.text.to_string())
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
    news.own::<Meant>()
        || news.own::<Down>()
        || news.own::<Fits>()
        || news.own::<half::All>()
        || news.own::<runs::Still>()
        || news.own::<runs::Whole>()
        || news.own::<going::Going>()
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

/// A letter came or went in the box of a new tab. The likeliest can be a page: its site is near when Enter comes, and the rest
/// of its address stands there already. `was`: what stood there before.
pub fn typed(nova: &mut Nova, thing: ThingId, was: &str) {
    if nova.desk.thing(thing).is_some() {
        return;
    }
    // Once for both: with many sessions that is most of what a letter costs.
    let ways = ways(nova, thing);
    let hit = ways.first().and_then(|way| if let Way::Page(hit) = way { Some(hit) } else { None });
    if let Some(hit) = hit.filter(|hit| !matches!(hit.is, Is::There(_))) {
        pages::near(nova, &hit.address);
    }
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

/// Ctrl and Enter on a page that is open already: a second time, here. False when something else is meant.
pub fn goes_again(nova: &mut Nova, thing: ThingId) -> bool {
    let ways = ways(nova, thing);
    let Some(Way::Page(hit)) = ways.get(at(nova, thing, &ways)) else { return false };
    if !matches!(hit.is, Is::There(_)) {
        return false;
    }
    let (page, name) = (Kind::Page { url: hit.address.clone(), profile: Profile::Mine }, hit.name.clone());
    forget(nova);
    nova.act(|d| d.typed(thing, ""));
    nova.act_then_type(|d| d.start(thing, page, &name));
    true
}

/// Enter. False when it is for an agent.
pub fn goes(nova: &mut Nova, thing: ThingId) -> bool {
    if let Some(link) = link(nova, thing) {
        forget(nova);
        if setup::named(nova, &link).is_some() {
            nova.act(|d| d.typed(thing, ""));
        }
        return setup::follows(nova, &link);
    }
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
            nova.act_then_type(|d| d.finds_into(thing, id));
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

/// Those at work or waiting for the person, and what they can go on with.
fn sessions(nova: &Nova, thing: ThingId) -> (Vec<ThingId>, Vec<ThingId>) {
    if !pages::has_sessions(nova) {
        return (vec![], vec![]);
    }
    let busy = going::sessions(nova);
    let lately =
        nova.desk.threads().iter().copied().filter(|it| !busy.contains(it)).take(room(nova, thing).lately).collect();
    (busy, lately)
}

/// Whoever pressed "All sessions" on these new tabs, and sees the rest of them.
#[derive(Default)]
struct Down(HashSet<ThingId>);

/// How many stand under the box: rows of what goes on now in one column, sessions to go on with, and whether the groups that
/// were saved have room there too.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub rows: usize,
    lately: usize,
    saved: bool,
}

/// For each new tab, and what was so in the last one: the next is mostly as large.
#[derive(Default)]
struct Fits(HashMap<ThingId, Room>, Option<Room>);

pub fn room(nova: &Nova, new: ThingId) -> Room {
    let it = nova.see::<Fits>();
    it.0.get(&new).copied().or(it.1).unwrap_or(Room { rows: COLUMN, lately: LATELY, saved: true })
}

/// What there is for the room under the box. Counted when the page is drawn: it is drawn anew for all that is counted here.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Wanted {
    /// So many go on now, and in so many columns.
    now: usize,
    columns: usize,
    /// All the other sessions, those among them that one can go on with, and the saved groups.
    others: usize,
    lately: usize,
    saved: usize,
}

/// Up to so many stand in one column, and their names have its whole width.
pub const ALONE: usize = 3;

/// So many stand in the first column.
pub fn tall(now: usize, rows: usize) -> usize {
    if now <= rows.min(ALONE) { now } else { now.div_ceil(2).min(rows) }
}

impl Wanted {
    fn of(nova: &Nova, thing: ThingId) -> Self {
        #[cfg(test)]
        COUNTED.set(COUNTED.get() + 1);
        let (busy, d) = (going::sessions(nova), &nova.desk);
        let others = d.threads().iter().filter(|it| !busy.contains(it)).count();
        let (now, columns) = going::many(nova, thing);
        let saved = d.kept_bundles().len();
        Self { now, columns, others: others + d.settled().len(), lately: others.min(LATELY), saved }
    }

    fn high(&self, it: Room) -> f32 {
        let list = |rows: usize| if rows == 0 { 0.0 } else { 12.0 + 32.0 + ROW * rows as f32 };
        let now = match self.now {
            0 => 0.0,
            now => {
                let tall = if self.columns == 1 { now.min(it.rows) } else { tall(now, it.rows) };
                16.0 + ROW * tall as f32 + if now > it.rows * self.columns { WAY } else { 0.0 }
            }
        };
        let (lately, saved) = (self.lately.min(it.lately), if it.saved { self.saved } else { 0 });
        let more = self.others > lately || self.saved > saved;
        now + list(lately) + list(saved) + if more { WAY } else { 0.0 }
    }

    /// First the groups give way, then those to go on with down to three. Then what goes on now goes down to three rows, so
    /// that three stay in one column, and both to two. In the lowest window one row of what goes on now is left.
    fn in_room(&self, room: f32) -> Room {
        let all = |rows, lately| [true, false].map(|saved| Room { rows, lately, saved });
        let less =
            [(5, 5), (5, 4), (5, 3), (4, 3), (3, 3), (3, 2), (2, 3), (2, 2), (3, 1), (2, 1), (3, 0), (2, 0), (1, 0)];
        let mut each = less.into_iter().flat_map(|(rows, lately)| all(rows, lately));
        // "1 more" would take the room of that one.
        let one_more = |it: &Room| self.now == it.rows * self.columns + 1;
        each.find(|it| self.high(*it) <= room && !one_more(it)).unwrap_or(Room { rows: 1, lately: 0, saved: false })
    }
}

/// All that is under the first: also what is settled, what somebody was in last first. When it was put away counts only among
/// the settled.
fn rest(nova: &Nova, thing: ThingId) -> impl Iterator<Item = ThingId> {
    let (busy, lately) = sessions(nova, thing);
    let touched = move |id: &ThingId| nova.desk.thing(*id).map(|it| Reverse(it.touched));
    let mut open =
        nova.desk.threads().iter().copied().filter(move |it| !busy.contains(it) && !lately.contains(it)).peekable();
    let mut settled = nova.desk.settled().to_vec();
    settled.sort_by_key(touched);
    let mut settled = settled.into_iter().peekable();
    std::iter::from_fn(move || match (open.peek(), settled.peek()) {
        (Some(a), Some(b)) if touched(b) < touched(a) => settled.next(),
        (Some(_), _) => open.next(),
        _ => settled.next(),
    })
}

/// There is more than stands under the box at rest.
fn goes_on(nova: &Nova, thing: ThingId) -> bool {
    pages::has_sessions(nova)
        && !pages::begins(nova, thing)
        && nova.desk.side_for(thing).is_none()
        && (rest(nova, thing).next().is_some() || !room(nova, thing).saved && !nova.desk.kept_bundles().is_empty())
}

/// Under the box.
pub fn draw(doc: &mut Document, at_: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let ways = ways(nova, thing);
    let meant = at(nova, thing, &ways);
    let web = pages::begins(nova, thing);
    let turns = other(&ways, meant).filter(|_| !web);
    let side = beside(nova, thing);
    let blank = nova.desk.paper(thing).text.is_empty();
    let lately = sessions(nova, thing).1;
    let (more, down) = (goes_on(nova, thing), nova.see::<Down>().0.contains(&thing));
    let others = ui!(retain doc, at_ =>
        <div class="others" class:by-talk={nova.desk.side_for(thing).is_some()} on:keydown={move |doc: &mut Document, ev: &mut Event| walks(doc, ev, thing)}>
            if let Some(talk) = side {
                {|doc: &mut Document, at| runs::draw(doc, at, nova, thing, talk)}
            }
            if side.is_some() && blank {
                {|doc: &mut Document, at| pages::sites(doc, at, nova, thing, true)}
            }
            // Also over what a page is offered: it is the way back.
            if side.is_none() && (ways.is_empty() || web && nova.desk.paper(thing).text.is_empty()) {
                {|doc: &mut Document, at| kinds(doc, at, nova, thing)}
                {|doc: &mut Document, at| pages::sites(doc, at, nova, thing, false)}
            }
            if ways.is_empty() && side.is_none() && !web {
                if ideas::there(nova, thing) { {|doc: &mut Document, at| ideas::draw(doc, at)} }
                if pages::has_sessions(nova) { {|doc: &mut Document, at| going::draw(doc, at, nova, thing)} }
                if !lately.is_empty() {
                    <div class="lasts lately" role="group" aria-label="Recent"
                        on:pointerenter={move |doc: &mut Document, _: &mut Event| soon(doc, move |n| going::holds(n, thing, true, true))}
                        on:pointerleave={move |doc: &mut Document, _: &mut Event| soon(doc, move |n| going::holds(n, thing, true, false))}>
                        <h3 class="head">"Recent"</h3>
                        for id in lately.iter().copied(), key = id.0 { <div>{|doc: &mut Document, at| last(doc, at, nova, thing, id, false, "")}</div> }
                    </div>
                }
                if more && !down {
                    <button class="act bare all-sessions" on:click={press(move |n| _ = n.my::<Down>().0.insert(thing))}><span>"All sessions"</span></button>
                }
                if down || room(nova, thing).saved {
                    <div class:further={down} exit={ExitTransition::class("bye")}>
                        if down { <div>{|doc: &mut Document, at| all(doc, at, nova, thing)}</div> }
                        {|doc: &mut Document, at| bundles::kept(doc, at, nova)}
                    </div>
                }
            }
            if !ways.is_empty() {
                <div class="ways" role="group" aria-label="What Enter does">
                    for (i, way, to) in ways.iter().enumerate().map(|(i, way)| (i, way, site(way))), key = i {
                        <div on:pointermove={move |doc: &mut Document, _: &mut Event| { let to = to.clone(); soon(doc, move |n| pages::near(n, &to)) }}>{|doc: &mut Document, at| one(doc, at, nova, thing, way, if turns == Some(i) { "Tab" } else if i == meant { "Enter" } else if i == meant + 1 { "Down" } else { "" })}</div>
                    }
                </div>
                if !web && ways.get(meant) == Some(&Way::Ask) {
                    <p class="begins-behind"><span class="tab-key">{crate::keys::here("Ctrl+Enter")}</span>"starts it in the background"</p>
                }
            }
            if web && blank { {|doc: &mut Document, at| bundles::kept(doc, at, nova)} }
        </div>
    );
    doc.take_state::<First>(others);
    doc.set_state(others, Wanted::of(nova, thing));
    others
}

#[cfg(test)]
thread_local! { static MERGED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

/// How often all sessions were counted for the room under the box.
#[cfg(test)]
thread_local! { static COUNTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

/// What the list was made of, and what stands in it.
#[derive(Default)]
struct All {
    /// The open ones, the settled ones, who works or waits for the person, and what one can go on with.
    of: [Vec<ThingId>; 4],
    is: Rc<[ThingId]>,
}

/// As high as `.goes`.
const ROW: f32 = 36.0;
/// As high as `.now-on-more` and `.all-sessions`, with what is over them.
const WAY: f32 = 32.0;

/// All the others. Only those in sight are made.
fn all(doc: &mut Document, at: NodeId, nova: &Nova, thing: ThingId) -> NodeId {
    let list = ui!(retain doc, at => <div class="further-rows" role="group" aria-label="All sessions"></div>);
    let (mut busy, lately) = sessions(nova, thing);
    // Only who is among them counts here, and not in which order.
    busy.sort_unstable();
    let of = [nova.desk.threads(), nova.desk.settled(), &*busy, &*lately];
    if doc.state::<All>(list).is_none_or(|was| was.of != of) {
        #[cfg(test)]
        MERGED.set(MERGED.get() + 1);
        let is: Rc<[_]> = rest(nova, thing).collect();
        let keys = is.iter().map(|id| {
            let mut hash = DefaultHasher::new();
            id.hash(&mut hash);
            (hash.finish(), 0)
        });
        doc.sync_items(list, ItemSelection::Widget, once(keys), |_, _| ROW);
        doc.set_item_overscan(list, 2);
        doc.set_state(list, All { of: of.map(<[_]>::to_vec), is });
    }
    bind(doc, list, nova, thing);
    list
}

fn bind(doc: &mut Document, list: NodeId, nova: &Nova, thing: ThingId) {
    let Some(all) = doc.state::<All>(list).map(|it| Rc::clone(&it.is)) else { return };
    doc.bind_item_rows(list, |doc, i, _, old| {
        let at = old.unwrap_or_else(|| doc.create(Tag::Div));
        last(doc, at, nova, thing, all[i], false, "");
        at
    });
}

/// How a new tab stands, from one picture to the next.
#[derive(Default)]
pub struct Stands {
    /// How far down one is, while nothing is typed.
    down: f32,
    types: bool,
    said: [f32; 5],
    /// Somebody pressed "All sessions", and the page is on its way there.
    goes: bool,
    was_down: bool,
    /// How high the box is with nothing in it, and how much stands over it.
    rests: f32,
    over: f32,
}

/// The box stands in the middle. With all sessions under it, it goes up with the page as far as its upper edge, where it
/// stays, and what one types brings it no other place.
pub fn fit(doc: &mut Document, dock: NodeId, nova: &Nova, thing: ThingId, stands: &mut Stands) {
    let by_id = |doc: &Document, what: &str| doc.get_element_by_id(&format!("{what}-{thing}"));
    let (Some(paper), Some(under)) = (by_id(doc, "paper"), by_id(doc, "under")) else { return };
    let (part, types) = (nova.larger(), !nova.desk.paper(thing).text.is_empty());
    let went = nova.see::<Down>().0.contains(&thing);
    let wide = doc.rect(dock).raw().w / part;
    going::fit(doc, nova, thing, (under, wide));
    // At rest there is none, and one that is on its way out is none either.
    let list = if went { drawn_in(doc, under, ".further:not(.bye) .further-rows") } else { None };
    let (y, high) = (doc.node(dock).scroll.y / part, doc.rect(paper).raw().h / part);
    // So far the page goes until the box is there.
    let far = ((doc.rect(under).raw().y - doc.rect(dock).raw().y) / part + y - high - EDGE).max(0.0);
    let turns = std::mem::replace(&mut stands.types, types) != types;
    if !turns && !types {
        stands.down = y;
    }
    // The box stands in the middle by itself: what comes over it goes up, and what one writes goes down.
    if y < 0.5 {
        let inside = doc.rect(doc.closest(paper, ".dock-in").unwrap_or(dock)).raw().y;
        stands.over = (doc.rect(paper).raw().y - inside) / part;
        if !types && nova.desk.paper(thing).files.is_empty() {
            stands.rests = high;
            fits(doc, dock, under, nova, thing);
        }
    }
    let presses = went && !std::mem::replace(&mut stands.was_down, went);
    stands.was_down = went;
    // Every page that goes on can take the box to the edge, however little there is on it.
    let room = if went {
        // Until the others are made their room is there, so that a quick hand is not held up.
        let many = if list.is_some() || types { 0 } else { nova.desk.threads().len() + nova.desk.settled().len() };
        far.max(LEAST) + ROW * many as f32
    } else if types {
        far.min(stands.down)
    } else {
        0.0
    };
    let to = if types { stands.down.min(far) } else { stands.down };
    let gone = (((if turns { to } else { y }) - far) / FADES).clamp(0.0, 1.0);
    let said = [room, EDGE + high, gone, stands.over + stands.rests / 2.0, stands.over + stands.rests + NEEDS];
    if std::mem::replace(&mut stands.said, said) != said {
        doc.style(dock)
            .var("--further", &format!("{room}px"))
            .var("--covers", &format!("{}px", EDGE + high))
            .var("--gone", &gone.to_string())
            .var("--to-middle", &format!("{}px", said[3]))
            .var("--needs", &format!("{}px", said[4]));
    }
    if turns {
        doc.rect(dock);
        doc.set_scroll(dock, 0.0, to * part);
    }
    if presses {
        shows_all(doc, dock, under, thing, far.max(1.0) * part);
        stands.goes = true;
    }
    if let Some(list) = list {
        // A row that has the keyboard keeps it, also out of sight.
        let has = doc.focused().and_then(|it| doc.item_index(list, it));
        doc.pin_item(list, has);
        if doc.items_pending(list) {
            bind(doc, list, nova, thing);
        }
        if let Some(Wants(i)) = doc.state::<Wants>(list).copied() {
            to_row(doc, list, i);
        }
    }
    // Back at the top there are only the few again. Who has the keys on one of the others is not there yet.
    stands.goes &= y <= 0.5 && went;
    let has = doc.focused().is_some_and(|it| doc.closest(it, ".further").is_some());
    if went && !types && !turns && !stands.goes && y <= 0.5 && !has {
        soon(doc, move |n| _ = n.my::<Down>().0.remove(&thing));
    }
}

/// All of them were asked for: the box goes up to its edge and they stand under it. Who pressed a key goes on in them, and
/// who pressed with the pointer can write at once.
fn shows_all(doc: &mut Document, dock: NodeId, under: NodeId, thing: ThingId, to: f32) {
    let by_key = doc.has_class(doc.root(), "by-key");
    doc.rect(dock);
    let how = if by_key || crate::pace::at_once(doc) { ScrollBehavior::Instant } else { ScrollBehavior::Smooth };
    doc.scroll_to(dock, 0.0, to, how);
    match drawn_in(doc, under, ".further:not(.bye) .further-rows").filter(|list| by_key && doc.items_len(*list) > 0) {
        Some(list) => doc.set_state(list, Wants(0)),
        None => _ = focus(doc, &box_id(thing)),
    }
}

/// The first under the box of what has more rows or fewer, as it was found after the last drawing.
struct First(Option<NodeId>);

/// Who pulls an edge asks for it in every picture, so it is looked for only when something was drawn or when it went.
fn first(doc: &mut Document, under: NodeId) -> Option<NodeId> {
    let others = doc.children(under).first().copied()?;
    if let Some(&First(it)) = doc.state::<First>(others)
        && it.is_none_or(|it| doc.is_attached(it))
    {
        return it;
    }
    let it = drawn_in(doc, others, ":is(.now-on, .lasts, .all-sessions)");
    doc.set_state(others, First(it));
    it
}

/// Only as many stand under the box as there is room for. While the pointer is on them nothing changes under it.
fn fits(doc: &mut Document, dock: NodeId, under: NodeId, nova: &Nova, thing: ThingId) {
    let Some(first) = first(doc, under).filter(|_| !going::is_held(nova, thing)) else { return };
    // Not searched for: who pulls an edge asks for it in every picture.
    let Some(&wanted) = doc.children(under).first().and_then(|it| doc.state::<Wanted>(*it)) else { return };
    let (page, first) = (doc.rect(dock).raw(), doc.rect(first).raw().y);
    let free = (page.y + page.h - first) / nova.larger() - FADES;
    let it = wanted.in_room(free);
    if nova.see::<Fits>().0.get(&thing) != Some(&it) {
        soon(doc, move |n| {
            let all = n.my::<Fits>();
            all.0.insert(thing, it);
            all.1 = Some(it);
        });
    }
}

/// Down out of the box: to the first one in sight.
pub fn enters(doc: &mut Document, field: NodeId) -> bool {
    let (Some(paper), Some(page)) = (doc.closest(field, ".box"), doc.closest(field, ".dock")) else { return false };
    let low = doc.rect(paper).raw();
    let all = doc.query_all_in(page, ".goes, .all-sessions").unwrap_or_default();
    let first = all.into_iter().find(|it| doc.rect(*it).raw().y >= low.y + low.h);
    first.map(|it| rove::goes(doc, it)).is_some()
}

/// To the upper end of the page, with the keyboard in the box. False when one is there.
pub fn to_top(doc: &mut Document, from: NodeId, thing: ThingId) -> bool {
    let Some(page) = doc.closest(from, ".fresh .dock") else { return false };
    let was = doc.node(page).scroll.y > 0.0;
    doc.scroll_to(page, 0.0, 0.0, ScrollBehavior::Auto);
    focus(doc, &box_id(thing));
    was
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
    // Who answers stands in the box, with the sign of its agent. Here it is the way back from a page, and to who could answer.
    // While it looks for them the box says that, and nothing moves when it knows.
    let says = compose::says_who(nova, thing) || nova.desk.looks_for_agents(thing);
    if !web && crate::first::minute(nova, thing).is_none() && !nova.desk.nobody(thing) && says {
        all.retain(|it| it.0 != "new-agent");
    }
    // What the box is for as it stands.
    let is_for = |id: &str| match id {
        "new-page" => Some(web),
        "new-agent" => Some(!web),
        _ => None,
    };
    ui!(retain doc, at =>
        <div class="kinds" role="group" aria-label="New tab type">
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
        Way::Talk(id) => return last(doc, at, nova, thing, *id, meant, key),
        Way::Ask if paper.model.is_empty() => (Icon::MessageSquare, "Ask an agent".into(), project.into()),
        Way::Ask => (Icon::MessageSquare, format!("Ask {}", paper.model), project.into()),
        Way::Run(command) => (Icon::Terminal, format!("Run {command}"), String::from("in a terminal")),
        Way::Folder(path) => {
            let name = path.file_name().map_or_else(|| path.to_string_lossy(), |it| it.to_string_lossy());
            (Icon::Folder, format!("Open {name}"), path.to_string_lossy().into_owned())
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
/// It comes into the new tab where it stands when that is the half of a split.
fn last(doc: &mut Document, at: NodeId, nova: &Nova, new: ThingId, id: ThingId, meant: bool, key: &str) -> NodeId {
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
        opens(move |n| n.act_then_type(|d| d.finds_into(new, id))),
    )
}

/// The keys go from line to line, over the first one back into the box, and Escape goes there from anywhere.
fn walks(doc: &mut Document, ev: &mut Event, thing: ThingId) {
    let down = match ev.key {
        Some(Key::Down) => true,
        Some(Key::Up) => false,
        Some(Key::Escape) => {
            to_top(doc, ev.current, thing);
            return ev.prevent();
        }
        _ => return,
    };
    ev.prevent();
    // Of the long list only some are made. The next one is brought into sight, and has the keys once it is there.
    let list = drawn_in(doc, ev.current, ".further:not(.bye) .further-rows");
    let many = list.map_or(0, |list| doc.items_len(list));
    let now = |list| doc.state::<Wants>(list).map(|it| it.0).or_else(|| doc.item_index(list, ev.target));
    if let Some((list, now)) = list.and_then(|list| Some((list, now(list)?)))
        && let Some(to) = if down { Some(now + 1) } else { now.checked_sub(1) }.filter(|to| *to < many)
    {
        return to_row(doc, list, to);
    }
    let all = doc.query_all_in(ev.current, ".goes, .all-sessions").unwrap_or_default();
    let now = doc.closest(ev.target, ".goes, .all-sessions").and_then(|it| all.iter().position(|node| *node == it));
    let to = if down { Some(now.map_or(0, |now| now + 1)) } else { now.and_then(|now| now.checked_sub(1)) };
    match to.map(|to| all.get(to).copied()) {
        // It goes into the long list at its near end, also when that is far out of sight.
        Some(Some(row)) if let Some(list) = list.filter(|list| doc.item_index(*list, row).is_some()) => {
            to_row(doc, list, if down { 0 } else { many - 1 });
        }
        Some(row) => row.into_iter().for_each(|row| rove::goes(doc, row)),
        None => _ = focus(doc, &box_id(thing)),
    }
}

/// The keys went to this row of the long list, which is not made yet: it has them with the next picture.
#[derive(Clone, Copy)]
struct Wants(usize);

fn to_row(doc: &mut Document, list: NodeId, i: usize) {
    match doc.item_element(list, i).and_then(|it| drawn_in(doc, it, ".goes")) {
        Some(row) => {
            doc.take_state::<Wants>(list);
            rove::goes(doc, row);
        }
        None => {
            doc.set_state(list, Wants(i));
            doc.reveal_item(list, i, ScrollBlock::Nearest);
            doc.wake_at(doc.now);
        }
    }
}
