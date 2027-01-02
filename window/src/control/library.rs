//! What agents made for the person: files, pages, pictures, tables, charts, the newest first. In the Inbox it is that of all
//! sessions and computers, with one line on top: what is looked for by, in menus, and the search. Beside Nova's talk it
//! is what Nova and its errands made. The rows are the same.
//! What belongs together is one stack there: of a session, a project or a kind. One click opens it where it is, and while one
//! searches there is none.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;

use nova_desk::table::{self, MadeBy, MadeIn};
use nova_desk::{Desk, Strip, is_code, known, words};
use nova_model::{Kind, Made, Ms, Piece, PieceId, Profile, ThingId, files, tools::Shape};
use stencil_kit::MenuItem;
use stencil_ui::gfx::Vec2;
use stencil_ui::{Document, ItemSelection, Key, NodeId, ScrollBlock, Tag, ui};

use super::{Page, bar::drop_down, change, row::Entry};
use crate::clock;
use crate::files as shown;
use crate::float::Under;
use crate::glide::{self, SLIDES};
use crate::invites::Invites;
use crate::nova::Nova;
use crate::press::{choice, item as lined, opens, press, soon};
use crate::rove::{goes as goes_to, stop};
use crate::signs::{self, Stands};
use crate::start::Icon;

/// So many stand beside the talk at first. With more there is a line to find one.
const FEW: usize = 10;
const FIND: &str = "find-made";
/// So much is between two cards. `.pieces` has the same.
const GAP: f32 = 16.0;
/// Two stand beside each other, and from this width on four: then one more for each so much more. Never more than eight,
/// for there is no `.pieces.across-9`.
const FOUR: f32 = 620.0;
const ONE_MORE: f32 = 300.0;
const MOST: usize = 8;
/// Under its picture, with the room to the next row, and how high that is for its width.
const UNDER: f32 = 62.0;
const HIGH: f32 = 0.75;
/// How high the line of an open stack is, with the room under it. `.stack-line` has the same.
const LINE: f32 = 46.0;
/// The same of what parts its last cards from those that stand behind it: `.stack-ends`.
const ENDS: f32 = 24.0;
/// Pictures go when they are so many rows out of sight.
const AWAY: usize = 12;
/// So many rows that went out of sight wait to become the next that come: as many as are made ready in one direction.
const SPARE: usize = 6;
/// What is in a card, a table or a page of words, takes longer than the card. So many come with one picture.
const FILLS: usize = 3;

#[derive(Default)]
pub struct Library {
    find: String,
    /// So many more than at first.
    more: usize,
    /// Of each menu only this. Nothing: all.
    chosen: Chosen,
    /// The card that the keys are at.
    at: Option<PieceId>,
    /// The keyboard is at that card now, and not in the search, a menu or what was open meanwhile.
    on: Cell<bool>,
    /// The stack that is open, by its `Heap::key`.
    open: Option<u64>,
    /// One was opened or closed, and the cards go from here to where they stand now.
    stood: RefCell<Option<Stood>>,
    seen: RefCell<Option<Rc<Seen>>>,
    laid: RefCell<Option<Laid>>,
    /// What came meanwhile is wanted now.
    brings: Cell<bool>,
    /// The row around which pictures were let go last.
    swept: Cell<usize>,
    /// Rows that stand nowhere now. To make a card anew is what scrolling would wait for.
    spare: RefCell<Vec<NodeId>>,
    /// The rooms that have only their sign yet.
    empty: RefCell<Vec<Room>>,
    /// The same, of those that are being made, and how many had come when one looked last.
    asked: RefCell<Vec<Room>>,
    arrived: Cell<u64>,
    /// In this picture so many were filled already: it is asked more than once in one.
    filled: Cell<(u64, usize)>,
}

/// What there is to see. To gather it takes a while, so that is done once for each change.
struct Seen {
    of: u64,
    /// The same, but for what there is: of what is looked for, and in which order.
    how: u64,
    all: Vec<(usize, Piece)>,
    /// What of it belongs together, and what stands beside each other while no stack is open.
    heaps: Vec<Heap>,
    places: Vec<Place>,
    /// It is in stacks. Of one alone there is none: it would stand there by itself and say nothing.
    stacked: bool,
    /// So many came since, and would push the cards away under the hand. And from where, when all are from one place.
    came: (usize, Option<String>),
    /// What there is to choose in each menu, and how much of it. Nothing where one alone chooses nothing.
    many: [Vec<(String, usize)>; MENUS.len()],
    /// There is nothing at all, whatever is looked for.
    empty: bool,
    /// The newest that there was on each computer when the cards were laid.
    knew: HashMap<usize, Ms>,
    /// Some that are no newer came behind the others, for the hand that was at these.
    late: bool,
}

/// Several that belong together.
struct Heap {
    /// What they have in common, as a number.
    key: u64,
    name: String,
    /// Each by its place among all, in that order, and the newest, which lies on top.
    all: Vec<usize>,
    top: usize,
}

/// A card, or several as a stack.
#[derive(Clone, Copy)]
enum Place {
    Card(usize),
    Stack(usize),
}

impl Seen {
    fn piece(&self, place: Place) -> &(usize, Piece) {
        match place {
            Place::Card(n) => &self.all[n],
            Place::Stack(n) => &self.all[self.heaps[n].top],
        }
    }
}

/// The menus, each with its name for the code and for the person.
const MENUS: [(&str, &str); 4] =
    [("made-kind", "Kind"), ("made-project", "Project"), ("made-agent", "Agent"), ("made-when", "When")];
const KIND: usize = 0;
const WHEN: usize = 3;
/// What this kind is called. "All" leaves it out.
const CODE: &str = "Code";
type Chosen = [Option<String>; MENUS.len()];

/// How the cards stand: in which list, how wide it is, and so many beside each other.
struct Laid {
    list: NodeId,
    seen: Rc<Seen>,
    wide: f32,
    across: usize,
    open: Option<u64>,
    /// One after the other, as the arrows go: in the place of a stack that is open stands what is in it.
    places: Vec<Place>,
    rows: Vec<Row>,
}

/// From side to side.
struct Row {
    key: u64,
    is: Line,
}

enum Line {
    /// Whose cards stand under it.
    Open(usize),
    /// Here its cards end, and others stand behind them.
    Ends,
    Places(Range<usize>),
}

/// Where each card stood in the list, and the newest of the stack that opens, from whose place all in it come.
struct Stood {
    at: HashMap<PieceId, Vec2>,
    opens: Option<u64>,
}

/// Where a small picture goes, the place of its thing among all, and its row.
type Room = (NodeId, usize, usize);

impl Laid {
    fn place_of(&self, at: Option<PieceId>) -> Option<usize> {
        let at = at?;
        self.places.iter().position(|it| self.seen.piece(*it).1.id == at)
    }

    fn row_of(&self, place: usize) -> Option<usize> {
        self.rows.iter().position(|it| matches!(&it.is, Line::Places(all) if all.contains(&place)))
    }

    /// The stack that is open, and not only asked for.
    fn opened(&self) -> Option<&Heap> {
        self.rows.iter().find_map(|it| if let Line::Open(n) = it.is { Some(&self.seen.heaps[n]) } else { None })
    }

    /// Up and down it stays in its column. The line of an open stack is none of the rows for that, and the last row can be a
    /// short one.
    fn beside(&self, now: usize, down: bool) -> usize {
        let Some(row) = self.row_of(now) else { return now };
        let places = |it: &Row| if let Line::Places(all) = &it.is { Some(all.clone()) } else { None };
        let Some(from) = places(&self.rows[row]).map(|it| it.start) else { return now };
        let (above, below) = (&self.rows[..row], &self.rows[row + 1..]);
        let next = if down { below.iter().find_map(places) } else { above.iter().rev().find_map(places) };
        next.map_or(now, |it| (it.start + now - from).min(it.end - 1))
    }
}

/// The rows of it. The line of an open stack comes where the row of that stack was, its cards under it, and whatever stood in
/// that row or after it goes down.
fn rows(seen: &Seen, across: usize, open: Option<u64>) -> (Vec<Place>, Vec<Row>) {
    let (mut places, mut rows) = (seen.places.clone(), vec![]);
    let key = |place: Place, part: u8| {
        let mut hash = DefaultHasher::new();
        (seen.piece(place).1.id, across, part).hash(&mut hash);
        hash.finish()
    };
    let is = |it: &Place| matches!(it, Place::Stack(n) if Some(seen.heaps[*n].key) == open);
    let at = places.iter().position(is).filter(|_| open.is_some());
    let mut ends = [0, 0, places.len()];
    let mut line = None;
    if let Some(at) = at
        && let Place::Stack(heap) = places[at]
    {
        let above = at / across * across;
        // The page holds on to the row on top of it by its key: with the one of the row that stood there, the line stays.
        line = Some(Row { key: key(places[above], 0), is: Line::Open(heap) });
        places.remove(at);
        let cards = &seen.heaps[heap].all;
        places.splice(above..above, cards.iter().map(|it| Place::Card(*it)));
        ends = [above, above + cards.len(), places.len()];
    }
    let mut from = 0;
    for (part, to) in ends.into_iter().enumerate() {
        // Without one that is open all of them are the last part.
        let part = if at.is_some() { part as u8 } else { 0 };
        rows.extend(
            (from..to)
                .step_by(across)
                .map(|n| Row { key: key(places[n], part), is: Line::Places(n..(n + across).min(to)) }),
        );
        rows.extend(line.take());
        if at.is_some() && part == 1 && to < places.len() {
            rows.push(Row { key: key(places[to], 3), is: Line::Ends });
        }
        from = to;
    }
    (places, rows)
}

type All<'a> = Vec<(usize, &'a Piece)>;

fn types(nova: &mut Nova, text: &str) {
    change(nova, |page, d| {
        (page.library.find, page.library.more, page.library.at) = (text.into(), 0, None);
        d.find_made(text);
    });
}

/// From the search to the cards: to the one where the keys were, or the first.
fn to_cards(nova: &mut Nova) {
    if nova.see::<super::Mine>().0.borrow().shows_library() {
        stands_at(nova, None);
        walks(nova, Key::Down);
    }
}

fn finds(doc: &mut Document, at: NodeId, page: &Page) -> NodeId {
    ui!(retain doc, at => <div class="centre-new">{|doc: &mut Document, at|
        Entry { id: FIND, name: "Search", begins: &page.library.find, secret: false, types: Some(Rc::new(types)), enter: Rc::new(|n, _| to_cards(n)), leave: None }.draw(doc, at)
    }</div>)
}

/// Beside the talk: two beside each other, as many as there is place for, and a press for more.
fn few(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, mut all: All) -> NodeId {
    let place = FEW + page.library.more;
    let more = all.len().saturating_sub(place);
    all.truncate(place);
    ui!(retain doc, at => <div>
        if all.is_empty() { <p class="centre-lead">{NONE}</p> }
        if !all.is_empty() { <div class="pieces across-2">
            for (h, it) in all.iter().copied(), key = it.id.0.to_string() { <div>{|doc: &mut Document, at| one(doc, at, nova, h, it, true, None)}</div> }
        </div> }
        if more > 0 { <button id="more-made" class="head" on:click={press(|n| change(n, |page, _| page.library.more += 100))}>{format!("{more} more")}</button> }
    </div>)
}

impl Library {
    /// Only the card where one was is still known with the stack that it is in, and what `closes` has yet to remove.
    pub fn leave(&self) -> Self {
        Self { at: self.at, open: self.open, spare: RefCell::new(self.spare.take()), ..Self::default() }
    }

    /// Every result is a card then.
    fn searches(&self) -> bool {
        !self.find.trim().is_empty()
    }

    /// The person has scrolled, or the pointer or the keys are at a card.
    fn is_held(&self, doc: &mut Document) -> bool {
        let Some(list) = self.laid.borrow().as_ref().map(|it| it.list).filter(|it| doc.is_attached(*it)) else {
            return false;
        };
        let Some(page) = doc.closest(list, ".centre-scroll") else { return false };
        let has = |it| std::iter::successors(Some(it), |it| doc.parent(*it)).any(|it| it == list);
        if doc.matches(list, ":hover") || doc.focused().is_some_and(has) {
            return true;
        }
        let Some(all) = doc.closest(list, ".library") else { return false };
        let (all, page) = (doc.rect(all).raw().y, doc.rect(page).raw().y);
        all < page - 0.5
    }

    /// `held`: somebody is at the cards, so they stay where they are.
    fn seen(&self, d: &Desk, held: bool) -> Rc<Seen> {
        let (now, ahead, by, within) = (d.now(), super::wall(), d.made_by(), d.made_in());
        let mut hash = DefaultHasher::new();
        (&self.find, &self.chosen, by, within).hash(&mut hash);
        let how = hash.finish();
        (d.library_state(), table::day_of(now, ahead)).hash(&mut hash);
        let of = hash.finish();
        let wanted = self.brings.take();
        let held = held && !wanted;
        if let Some(seen) = self.seen.borrow().as_ref().filter(|it| it.of == of && (held || it.came.0 == 0 && !it.late))
        {
            return seen.clone();
        }
        let had = self.seen.take().filter(|it| held && it.how == how);
        let had = had.filter(|it| !it.all.is_empty());
        let stood: HashMap<_, _> =
            had.iter().flat_map(|it| &it.all).enumerate().map(|(n, it)| (it.1.id, (n, &it.1))).collect();
        // Of a computer that says something for the first time all is new that would stand between them.
        let oldest = had.iter().flat_map(|it| &it.all).map(|it| it.1.at).min();
        let library = d.library_with_code();
        let knew = had.as_ref().map(|it| it.knew.clone()).unwrap_or_else(|| {
            let mut knew = HashMap::new();
            library.iter().for_each(|(h, it)| _ = knew.entry(*h).or_insert(it.at));
            knew
        });
        let is_new = |h: usize, it: &Piece| {
            had.is_some() && knew.get(&h).map_or(oldest.is_some_and(|oldest| it.at >= oldest), |knew| it.at > *knew)
        };
        let (mut came, mut places) = (0, HashSet::new());
        let place = |h: usize, it: &Piece| {
            let on = it.on.as_ref().map(|it| it.1.as_str());
            on.or_else(|| d.computer_of(h).filter(|_| h > 0)).unwrap_or_default().to_owned()
        };
        let its = |it: &Piece| {
            let project = project(d, it).unwrap_or_default().to_owned();
            [name(it).1.to_owned(), project, agent(d, it).to_owned(), table::day(it.at, now, ahead).to_owned()]
        };
        // How many there would be, and how many there are at all.
        let mut many: [HashMap<String, (usize, usize)>; MENUS.len()] = Default::default();
        // Beyond this something of another computer may be missing, and would come between.
        let looks = self.searches();
        let from = d.library_from().filter(|_| !looks && by == MadeBy::Newest);
        let mut all = if looks { d.found_made(&self.find) } else { library.clone() };
        // Programs show when somebody looks for one, or chose them.
        let asks = looks || self.chosen[KIND].as_deref() == Some(CODE);
        for (h, it) in &mut all {
            // Made again meanwhile, it would go to the front: until then it stands there as it was.
            if let Some((_, old)) = stood.get(&it.id).filter(|old| it.at > old.1.at) {
                came += 1;
                places.insert(place(*h, it));
                *it = old;
            }
        }
        all.retain(|(h, it)| {
            let stands = stood.contains_key(&it.id);
            let (its, hides) = (its(it), !asks && is_code(it));
            let mut fits: [bool; MENUS.len()] =
                std::array::from_fn(|n| self.chosen[n].as_ref().is_none_or(|it| *it == its[n]));
            fits[KIND] &= !hides;
            let there = stands || from.is_none_or(|from| it.at >= from);
            if !there {
                return false;
            }
            let shows = fits.iter().all(|it| *it);
            if shows && !stands && is_new(*h, it) {
                came += 1;
                places.insert(place(*h, it));
                return false;
            }
            for (n, its) in its.into_iter().enumerate().filter(|it| !it.1.is_empty() && (it.0 == KIND || !hides)) {
                // So many there would be with this one, whatever else is chosen in its own menu.
                let others = fits.iter().enumerate().all(|(other, fits)| other == n || *fits);
                let many = many[n].entry(its).or_default();
                *many = (many.0 + usize::from(others), many.1 + 1);
            }
            shows
        });
        // What of it belongs together. While one searches nothing does.
        let within = if looks { MadeIn::None } else { within };
        let mut all: Vec<_> = all.into_iter().map(|(h, it)| (belongs(d, it, within), h, it)).collect();
        // Of each so many, and the newest of them.
        let mut heaps: HashMap<u64, (usize, &Piece)> = HashMap::new();
        for (key, _, it) in all.iter().filter(|_| within != MadeIn::None) {
            let heap = heaps.entry(*key).or_insert((0, it));
            *heap = (heap.0 + 1, if it.at > heap.1.at { it } else { heap.1 });
        }
        // Under a hand no card goes into a stack, and none comes out of one.
        let stacked = had.as_ref().map_or(heaps.len() > 1, |it| it.stacked);
        heaps.retain(|_, it| stacked && it.0 > 1);
        match by {
            MadeBy::Newest => {}
            MadeBy::Name => {
                // A stack stands at its own name, and what is in it goes by theirs. Of one name the newest is first.
                let labels: HashMap<_, _> = heaps.iter().map(|(key, it)| (*key, called(d, it.1, within))).collect();
                let mut firsts = HashMap::new();
                let named = all.into_iter().enumerate().map(|(n, it)| {
                    let name = name(it.2).0;
                    let first = *firsts.entry(it.0).or_insert(n);
                    (Named(labels.get(&it.0).unwrap_or(&name).clone(), first, name), it)
                });
                let mut named: Vec<_> = named.collect();
                named.sort_by(|a, b| a.0.cmp(&b.0));
                all = named.into_iter().map(|it| it.1).collect();
            }
            MadeBy::Type => all.sort_by_key(|it| name(it.2).1),
        }
        // Under a hand none of them moves: what was only looked up now stands behind them.
        let late = had.is_some() && all.iter().any(|it| !stood.contains_key(&it.2.id));
        if had.is_some() {
            all.sort_by_key(|it| stood.get(&it.2.id).map_or(usize::MAX, |it| it.0));
        }
        let (mut stacks, mut stand): (Vec<Heap>, _) = (vec![], Vec::with_capacity(all.len()));
        let mut stacks_at = HashMap::new();
        for (n, (key, _, it)) in all.iter().enumerate() {
            let Some((many, top)) = heaps.get(key) else {
                stand.push(Place::Card(n));
                continue;
            };
            let at = *stacks_at.entry(*key).or_insert_with(|| {
                stand.push(Place::Stack(stacks.len()));
                let name = called(d, top, within);
                stacks.push(Heap { key: *key, name, all: Vec::with_capacity(*many), top: n });
                stacks.len() - 1
            });
            stacks[at].all.push(n);
            if it.id == top.id {
                stacks[at].top = n;
            }
        }
        let mut n = 0;
        let many = many.map(|many| {
            let (chosen, when) = (self.chosen[n].as_ref(), n == WHEN);
            // Alone the programs are something to choose too, for without that they do not show.
            let waits = n == KIND && !asks && many.contains_key(CODE);
            n += 1;
            if many.len() < 2 && chosen.is_none() && !waits {
                return vec![];
            }
            let mut many: Vec<_> = many.into_iter().collect();
            if when {
                many.sort_by_key(|it| table::DAYS.iter().position(|day| *day == it.0));
            } else {
                many.sort_by(|a, b| (b.1.1, &a.0).cmp(&(a.1.1, &b.0)));
            }
            // What would lead to nothing is not offered.
            let there = many.into_iter().map(|(name, many)| (name, many.0));
            there.filter(|it| it.1 > 0 || Some(&it.0) == chosen).collect()
        });
        let one = places.len() == 1;
        let seen = Rc::new(Seen {
            of,
            how,
            came: (came, places.into_iter().next().filter(|it| one && !it.is_empty())),
            many,
            all: all.into_iter().map(|(_, h, it)| (h, it.clone())).collect(),
            heaps: stacks,
            places: stand,
            stacked,
            empty: library.is_empty(),
            knew,
            late: late || had.as_ref().is_some_and(|it| it.late),
        });
        self.seen.replace(Some(seen.clone()));
        seen
    }
}

/// How it stands by its name: that of its stack or its own, the first of that stack among all, and its own.
struct Named(String, usize, String);

impl Named {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        let stacks = table::reads(&self.0, &other.0).then(self.1.cmp(&other.1));
        stacks.then_with(|| table::reads(&self.2, &other.2))
    }
}

/// The same number for all that belong together.
fn belongs(d: &Desk, it: &Piece, within: MadeIn) -> u64 {
    let mut hash = DefaultHasher::new();
    within.hash(&mut hash);
    match within {
        MadeIn::Session => it.thing.hash(&mut hash),
        MadeIn::Project => project(d, it).unwrap_or(words::NO_PROJECT).hash(&mut hash),
        MadeIn::Kind => name(it).1.hash(&mut hash),
        MadeIn::None => it.id.hash(&mut hash),
    }
    hash.finish()
}

/// What a stack is called that has this one in it.
fn called(d: &Desk, it: &Piece, within: MadeIn) -> String {
    match within {
        MadeIn::Project => reads(project(d, it).unwrap_or(words::NO_PROJECT)).into(),
        MadeIn::Kind => name(it).1.into(),
        _ => it.from.clone(),
    }
}

/// A project as a person reads it. Who works in none is at home, as in the list.
fn reads(name: &str) -> &str {
    if name == words::NO_PROJECT { words::FIRST_SPACE } else { name }
}

/// "3 new from Studio"
fn came((many, from): &(usize, Option<String>)) -> String {
    from.as_ref().map_or(format!("{many} new"), |from| format!("{many} new from {from}"))
}

/// They stand among the others now, the newest on top: there one looks for them.
fn brings(nova: &mut Nova) {
    change(nova, |page, _| page.library.brings.set(true));
    let list = nova.see::<super::Mine>().0.borrow().library.laid.borrow().as_ref().map(|it| it.list);
    nova.later(move |doc, _| {
        let scrolls = list.filter(|it| doc.is_attached(*it)).and_then(|it| doc.closest(it, ".centre-scroll"));
        scrolls.into_iter().for_each(|it| doc.scroll_to(it, 0.0, 0.0, stencil_ui::ScrollBehavior::Auto));
    });
}

/// Only this of a menu, or all of it.
fn turns(nova: &mut Nova, menu: usize, to: Option<String>) {
    change(nova, |page, _| {
        page.library.chosen[menu].clone_from(&to);
        page.library.at = None;
    });
}

/// The lines of this menu: all of it, and what there is with how much of it.
fn lines(seen: &Seen, chosen: &Chosen, menu: usize) -> Vec<MenuItem> {
    let now = chosen[menu].as_ref();
    let all = choice("All", now.is_none(), move |n| turns(n, menu, None));
    let one = |(name, many): &(String, usize)| {
        let to = name.clone();
        choice(reads(name), Some(name) == now, move |n| turns(n, menu, Some(to.clone()))).sub(many.to_string())
    };
    std::iter::once(all).chain(seen.many[menu].iter().map(one)).collect()
}

fn sorts(d: &Desk) -> Vec<MenuItem> {
    let now = d.made_by();
    SORTS.map(|(by, name)| choice(name, by == now, move |n| n.act(|d| d.sort_made(by)))).into()
}

const GROUP: &str = "made-group";
const GROUPS: [(MadeIn, &str); 4] =
    [(MadeIn::Session, "Session"), (MadeIn::Project, "Project"), (MadeIn::Kind, "Kind"), (MadeIn::None, "None")];

fn groups(d: &Desk) -> Vec<MenuItem> {
    let now = d.made_in();
    let turns = |n: &mut Nova, by| {
        change(n, |page, d| {
            (page.library.open, page.library.at) = (None, None);
            d.group_made(by);
        });
    };
    GROUPS.map(|(by, name)| choice(name, by == now, move |n| turns(n, by))).into()
}

fn group(nova: &mut Nova) {
    let all = groups(&nova.desk);
    nova.menu(Under::Node(GROUP.into()), "Group by", all);
}

fn what_is_there(nova: &Nova) -> (Rc<Seen>, Chosen) {
    let page = nova.see::<super::Mine>().0.borrow();
    (page.library.seen(&nova.desk, true), page.library.chosen.clone())
}

fn menu(nova: &mut Nova, menu: usize) {
    let (seen, chosen) = what_is_there(nova);
    let (id, name) = MENUS[menu];
    nova.menu(Under::Node(id.into()), name, lines(&seen, &chosen, menu));
}

const SORT: &str = "made-by";

fn sort(nova: &mut Nova) {
    let all = sorts(&nova.desk);
    nova.menu(Under::Node(SORT.into()), "Sort by", all);
}

const FILTERS: &str = "made-filters";

/// All menus behind one button, where there is no room for them beside each other.
fn filters(nova: &mut Nova) {
    let (seen, chosen) = what_is_there(nova);
    let there = (0..MENUS.len()).filter(|n| !seen.many[*n].is_empty());
    let mut all: Vec<_> = there.map(|n| MenuItem::submenu(MENUS[n].1, lines(&seen, &chosen, n))).collect();
    all.push(MenuItem::submenu("Sort by", sorts(&nova.desk)));
    if !nova.see::<super::Mine>().0.borrow().library.searches() {
        all.push(MenuItem::submenu("Group by", groups(&nova.desk)));
    }
    nova.menu(Under::Node(FILTERS.into()), "Filters", all);
}

/// The line on top: what is looked for by, each menu with what is chosen in it as its word, and the search.
fn bar(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, seen: &Seen) -> NodeId {
    let mine = &page.library;
    let there: Vec<_> = (0..MENUS.len()).filter(|n| !seen.many[*n].is_empty()).collect();
    let chosen: Vec<_> = mine.chosen.iter().flatten().map(|it| reads(it)).collect();
    let chosen = (!chosen.is_empty()).then(|| chosen.join(", "));
    let by = SORTS.iter().find(|it| it.0 == nova.desk.made_by()).map_or("", |it| it.1);
    ui!(retain doc, at =>
        <div class="bar-top library-bar glass"><div class="bar-in">
            <div class="bar-ways library-ways">
                for n in there, key = MENUS[n].0 {
                    <div>{|doc: &mut Document, at| drop_down(doc, at, MENUS[n].0, MENUS[n].1, mine.chosen[n].as_deref().map(reads), move |it| menu(it, n))}</div>
                }
                <div>{|doc: &mut Document, at| drop_down(doc, at, SORT, by, None, sort)}</div>
                if !mine.searches() { <div>{|doc: &mut Document, at| drop_down(doc, at, GROUP, "Group", None, group)}</div> }
            </div>
            <div class="library-folded">{|doc: &mut Document, at| drop_down(doc, at, FILTERS, "Filters", chosen.as_deref(), filters)}</div>
            <div class="bar-finds library-finds">{|doc: &mut Document, at| finds(doc, at, page)}</div>
        </div></div>
    )
}

/// So many rows, for as many cards beside each other as there is room for. True when they stand in another way now.
fn lays(doc: &mut Document, list: NodeId, page: &Library, seen: &Rc<Seen>) -> bool {
    let had = page.laid.borrow().as_ref().map(|it| (it.list, it.wide, it.across, it.open, Rc::ptr_eq(&it.seen, seen)));
    let wide = match doc.box_size(list).w {
        // Before it was laid out for the first time: as in a window of the usual size.
        0.0 => had.map_or(FOUR, |it| it.1),
        wide => wide,
    };
    let across = if wide < FOUR { 2 } else { (4 + ((wide - FOUR) / ONE_MORE) as usize).min(MOST) };
    let same = had == Some((list, wide, across, page.open, true));
    if !same {
        if had.is_some_and(|it| it.0 == list && it.3 != page.open) {
            remembers(doc, list, page);
        }
        let high = (wide - GAP * (across - 1) as f32) / across as f32 * HIGH + UNDER;
        let (places, rows) = rows(seen, across, page.open);
        let keys = rows.iter().map(|it| (it.key, wide.to_bits().into()));
        let high = |n: usize, _: &u64| match rows[n].is {
            Line::Open(_) => LINE,
            Line::Ends => ENDS,
            Line::Places(_) => high,
        };
        doc.sync_items(list, ItemSelection::Widget, keys, high);
        // With more of them ready they come many at once and seldom, and that one picture takes long.
        doc.set_item_overscan(list, 1);
        page.laid.replace(Some(Laid { list, seen: seen.clone(), wide, across, open: page.open, places, rows }));
    }
    let row = page.laid.borrow().as_ref().and_then(|it| it.row_of(it.place_of(page.at)?));
    doc.pin_item(list, row);
    !same
}

/// A stack opens or closes, and nothing has moved yet: where each card stands. By key, and for whoever wants less motion, all
/// of it is there at once.
fn remembers(doc: &mut Document, list: NodeId, page: &Library) {
    if crate::pace::at_once(doc) || doc.has_class(doc.root(), "by-key") {
        return;
    }
    let all = cards(doc, list).into_iter();
    let at = all.filter_map(|(it, _)| Some((piece_of(doc, it)?, doc.offset_in(it, list)))).collect();
    page.stood.replace(Some(Stood { at, opens: page.open }));
}

/// They go from there to where they stand now, and what was in a stack comes out of it.
fn glides(doc: &mut Document, list: NodeId, page: &Library) {
    let Some(Stood { at, opens }) = page.stood.take() else { return };
    let laid = page.laid.borrow();
    let heap = laid.as_ref().and_then(|it| it.opened().filter(|its| Some(its.key) == opens).map(|its| (&it.seen, its)));
    let from = heap.and_then(|(seen, its)| at.get(&seen.all[its.top].1.id));
    let within: HashSet<_> = heap.iter().flat_map(|(seen, its)| its.all.iter().map(|it| seen.all[*it].1.id)).collect();
    doc.rect(list);
    for (it, _) in cards(doc, list) {
        let Some(id) = piece_of(doc, it) else { continue };
        let Some(from) = at.get(&id).or(from.filter(|_| within.contains(&id))) else { continue };
        let by = *from - doc.offset_in(it, list);
        if let Some(card) = doc.parent(it).filter(|_| by.length() > 1.0) {
            glide::goes(doc, card, by, SLIDES);
        }
    }
}

/// Those that came in sight, and with `again` all that are.
fn bind(doc: &mut Document, list: NodeId, nova: &Nova, page: &Library, again: bool) {
    let laid = page.laid.borrow();
    let Some(laid) = laid.as_ref() else { return };
    let (seen, across, wide) = (&laid.seen, laid.across, laid.wide);
    // A small table and a chart fill their card, however large it is.
    let card = (wide - GAP * (across - 1) as f32) / across as f32;
    let parts =
        format!("--few: {:.2}; --chart: {:.2}", (card / 226.0).clamp(0.6, 1.1), (card / 330.0).clamp(0.45, 0.85));
    let rows = laid.rows.len();
    let pinned = laid.place_of(page.at).and_then(|it| laid.row_of(it));
    // In the stack of a session its name stands in the line, and not on each card once more.
    let within = laid.opened().filter(|_| nova.desk.made_in() == MadeIn::Session);
    let says = |n: usize| within.is_none_or(|it| it.all.binary_search(&n).is_err());
    let band = doc.item_band(list, doc.wanted_items(list));
    let there: Vec<_> = band.indices().map(|i| (i, doc.item_element(list, i))).collect();
    let stay: HashSet<_> = there.iter().filter_map(|it| it.1).collect();
    let left: Vec<_> = doc.children(list).iter().copied().filter(|it| !stay.contains(it)).collect();
    let first_time = stay.is_empty() && left.is_empty();
    if again {
        (page.empty.take(), page.asked.take());
    }
    let mut spare = page.spare.borrow_mut();
    for row in left {
        // One that has the keyboard does not become another one under it.
        if spare.len() < SPARE && !doc.matches(row, ":focus-within") {
            doc.detach(row);
            spare.push(row);
        } else {
            doc.remove(row);
        }
    }
    let (mut first, mut last) = (rows, 0);
    let mut all = Vec::with_capacity(there.len());
    for (i, old) in there {
        if pinned != Some(i) {
            (first, last) = (first.min(i), last.max(i));
        }
        if let Some(old) = old.filter(|_| !again) {
            all.push(old);
            continue;
        }
        let host = old.or_else(|| spare.pop()).unwrap_or_else(|| doc.create(Tag::Div));
        let is = &laid.rows[i].is;
        let room = |n| Some((&page.empty, n, i));
        ui!(retain doc, host => <div>
            if let Line::Open(heap) = is { <div>{|doc: &mut Document, at| line(doc, at, nova, seen, &seen.heaps[*heap])}</div> }
            if matches!(is, Line::Ends) { <div class="stack-ends"></div> }
            if let Line::Places(row) = is { <div class={format!("pieces across-{across}")} style={&parts}>
                for (n, place) in laid.places[row.clone()].iter().copied().enumerate(), key = n {
                    <div>{|doc: &mut Document, at| match place {
                        Place::Card(n) => one(doc, at, nova, seen.all[n].0, &seen.all[n].1, says(n), room(n)),
                        Place::Stack(heap) => stack(doc, at, nova, seen, &seen.heaps[heap], (&page.empty, seen.heaps[heap].top, i)),
                    }}</div>
                }
            </div> }
        </div>);
        all.push(host);
    }
    band.place(doc, &all);
    drop(spare);
    fills(doc, list, nova, page, if first_time { usize::MAX } else { FILLS });
    // All of them are one stop for Tab: the one that the keys are at, or the first in sight.
    let cards = cards(doc, list);
    let here = page.at.and_then(|at| cards.iter().position(|it| piece_of(doc, it.0) == Some(at))).unwrap_or(0);
    for (n, (card, more)) in cards.into_iter().enumerate() {
        std::iter::once(card).chain(more).for_each(|it| doc.set_attr(it, "tabindex", stop(n == here)));
    }
    if first < rows && first.abs_diff(page.swept.get()) >= AWAY {
        page.swept.set(first);
        let near = laid.rows[first.saturating_sub(AWAY)..(last + 1 + AWAY).min(rows)].iter();
        let near =
            near.filter_map(|it| if let Line::Places(all) = &it.is { Some(&laid.places[all.clone()]) } else { None });
        let near: HashSet<_> = near.flatten().map(|it| room_of(&seen.piece(*it).1)).collect();
        soon(doc, move |n| shown::lets_go(n, |id| id.starts_with(ROOM) && !near.contains(id)));
    }
}

/// Of each card what opens it and what stands on it, by the way they are built: to search for them goes through all that is
/// in the cards. On a stack nothing stands.
fn cards(doc: &Document, list: NodeId) -> Vec<(NodeId, Option<NodeId>)> {
    let mut all = vec![list];
    // The row, what it holds, the cards beside each other, the place of a card, the card.
    for _ in 0..5 {
        all = all.into_iter().flat_map(|it| doc.children(it).to_vec()).collect();
    }
    let parts =
        all.into_iter().filter_map(|it| doc.children(it).split_first().map(|(it, more)| (*it, more.first().copied())));
    parts.filter(|it| doc.attr(it.0, "data-piece").is_some()).collect()
}

/// So many of the cards that have only their sign get what is in them, those in sight first. The others come with the next
/// pictures, but for those that are out of sight again by then.
fn fills(doc: &mut Document, list: NodeId, nova: &Nova, page: &Library, most: usize) {
    let mut empty = page.empty.take();
    let arrived = shown::arrived(nova);
    if page.arrived.replace(arrived) != arrived {
        empty.append(&mut page.asked.borrow_mut());
    }
    let Some(seen) = page.laid.borrow().as_ref().map(|it| it.seen.clone()) else { return };
    let is_its = |doc: &Document, room: NodeId, it: &Piece| {
        doc.is_attached(room) && doc.attr(room, "id").is_some_and(|id| id.text().is_some_and(|id| *id == *room_of(it)))
    };
    empty.retain(|(room, n, _)| seen.all.get(*n).is_some_and(|it| is_its(doc, *room, &it.1)));
    let in_sight = doc.visible_items(list);
    empty.sort_by_key(|(_, _, row)| !in_sight.contains(row));
    let stamp = doc.refresh_stamp();
    let (_, mut came) = Some(page.filled.get()).filter(|it| it.0 == stamp).unwrap_or((stamp, 0));
    empty.retain(|(room, n, row)| {
        if came >= most {
            return true;
        }
        let it = &seen.all[*n].1;
        pictured(doc, *room, nova, it, room_of(it));
        if doc.children(*room).is_empty() {
            page.asked.borrow_mut().push((*room, *n, *row));
        } else {
            came += 1;
        }
        false
    });
    page.filled.set((stamp, came));
    if !empty.is_empty() {
        doc.wake_at(doc.now + 1.0);
        page.empty.replace(empty);
    }
}

/// Before each picture: the window has another size, or other cards came in sight.
pub fn fit(doc: &mut Document, list: NodeId, nova: &Nova, page: &Page) {
    let mine = &page.library;
    let Some(seen) = mine.laid.borrow().as_ref().filter(|it| it.list == list).map(|it| it.seen.clone()) else { return };
    // Nobody is at them any more: what waited behind the others goes to its place.
    if seen.late && !mine.is_held(doc) {
        soon(doc, |n| change(n, |_, _| ()));
    }
    let anew = lays(doc, list, mine, &seen);
    if anew || doc.items_pending(list) {
        bind(doc, list, nova, mine, anew);
    } else if !mine.empty.borrow().is_empty() || mine.arrived.get() != shown::arrived(nova) {
        fills(doc, list, nova, mine, FILLS);
    }
    glides(doc, list, mine);
}

/// This one is open from now on, or none. The keys are at the newest in it, or at the stack that it is again. `scrolls`: into
/// sight with that. Whoever pressed on it sees it, and it stays where it is.
fn opens_stack(nova: &mut Nova, open: Option<u64>, scrolls: bool) {
    let at = {
        let page = nova.see::<super::Mine>().0.borrow();
        let laid = page.library.laid.borrow();
        let Some(laid) = laid.as_ref() else { return };
        let heap = match open {
            Some(key) => laid.seen.heaps.iter().find(|it| it.key == key).and_then(|it| it.all.first().copied()),
            None => laid.opened().map(|it| it.top),
        };
        let Some(at) = heap else { return };
        laid.seen.all[at].1.id
    };
    change(nova, |page, _| (page.library.open, page.library.at) = (open, Some(at)));
    nova.later(move |doc, _| {
        let Some(it) = card_of(doc, at) else { return };
        if scrolls {
            return goes_to(doc, it);
        }
        doc.focus(it);
        // A stack can be pressed while its upper part is under the line on top of the page, and there nobody would see this.
        if let Some(line) = doc.query_all(".stack-line").ok().and_then(|it| it.first().copied()) {
            doc.scroll_into_view(line, ScrollBlock::Nearest);
        }
    });
}

fn card_of(doc: &Document, at: PieceId) -> Option<NodeId> {
    doc.query_all(&format!("[data-piece=\"{}\"]", at.0)).ok()?.first().copied()
}

/// The keys go from card to card in two directions, Enter opens, and Escape closes the stack that is open. False: it is for somebody else.
pub fn walks(nova: &mut Nova, key: Key) -> bool {
    if key == Key::Char('/') {
        nova.focus_on(FIND, None);
        return true;
    }
    let (now, to, heap, opened) = {
        let page = nova.see::<super::Mine>().0.borrow();
        let mine = &page.library;
        let laid = mine.laid.borrow();
        let Some(laid) = laid.as_ref() else { return false };
        let now = laid.place_of(mine.at);
        let last = laid.places.len().saturating_sub(1);
        let to = now.map_or(0, |now| match key {
            // From elsewhere one comes back to it first.
            _ if !mine.on.get() => now,
            Key::Left => now.saturating_sub(1),
            Key::Right => (now + 1).min(last),
            Key::Up | Key::Char('k') => laid.beside(now, false),
            Key::Down | Key::Char('j') => laid.beside(now, true),
            _ => now,
        });
        let to = laid.places.get(to).copied();
        let heap = to.and_then(|it| if let Place::Stack(n) = it { Some(laid.seen.heaps[n].key) } else { None });
        (now, to.map(|it| laid.seen.piece(it).1.id), heap, laid.opened().is_some())
    };
    match key {
        Key::Escape if opened => {
            opens_stack(nova, None, true);
            return true;
        }
        Key::Left | Key::Right | Key::Up | Key::Down | Key::Char('j' | 'k') | Key::Enter => {}
        _ => return false,
    }
    let Some(to) = to else { return true };
    if key == Key::Enter {
        match heap {
            _ if now.is_none() => {}
            Some(key) => opens_stack(nova, Some(key), true),
            None => opens_made(nova, to),
        }
        return true;
    }
    change(nova, |page, _| page.library.at = Some(to));
    nova.later(move |doc, _| {
        if let Some(it) = card_of(doc, to) {
            goes_to(doc, it);
        }
    });
    true
}

/// The card that has the keyboard.
pub fn piece_of(doc: &Document, it: NodeId) -> Option<PieceId> {
    doc.attr(it, "data-piece")?.text()?.parse().ok().map(PieceId)
}

/// The keyboard is at this one, by a press or by Tab too, or at none.
pub fn stands_at(nova: &mut Nova, at: Option<PieceId>) {
    let had = {
        let page = nova.see::<super::Mine>().0.borrow();
        page.library.on.set(at.is_some());
        page.library.at
    };
    if at.is_some() && had != at {
        change(nova, |page, _| page.library.at = at);
    }
}

const NONE: &str = "No results.";

const NOTHING: Invites = Invites {
    sign: Icon::Folder,
    name: "Nothing here yet",
    says: "Files that agents make for you appear here",
    begins: "Ask an agent to make something",
};
/// So the room of each small picture here begins.
const ROOM: &str = "library-";

fn room_of(it: &Piece) -> String {
    let url = if let Made::File(url) = &it.is { url.as_str() } else { "" };
    format!("{ROOM}{}-{url}", it.id.0)
}

/// Nobody sees it any more: the small pictures go, and the list that was laid. Where one was stays.
pub fn closes(nova: &mut Nova) {
    let (looks_for, spare) = {
        let page = nova.see::<super::Mine>().0.borrow();
        page.library.seen.take();
        page.library.laid.take();
        (!page.library.find.is_empty(), page.library.spare.take())
    };
    if !spare.is_empty() {
        nova.later(move |doc, _| spare.into_iter().for_each(|it| doc.remove(it)));
    }
    if !looks_for && nova.desk.finds_made() {
        nova.act(|d| d.find_made(""));
    }
    if shown::has_small(nova, |id| id.starts_with(ROOM)) {
        shown::lets_go(nova, |id| id.starts_with(ROOM));
    }
}

/// Beside Nova's talk.
pub fn of_nova(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let many = nova.desk.library().iter().filter(|it| it.1.own).count();
    let mut all = nova.desk.found_made(&page.library.find);
    all.retain(|it| it.1.own);
    ui!(retain doc, at => <div>if many == 0 { if nova.desk.knows_library() && nova.desk.library_from().is_none() { <p class="centre-lead">"Nothing here yet."</p> } } else {
        <section class="library" aria-label="Library">
            if many > FEW { <div>{|doc: &mut Document, at| finds(doc, at, page)}</div> }
            <div>{|doc: &mut Document, at| few(doc, at, nova, page, all)}</div>
        </section>
    }</div>)
}

/// Why something that one looks for may not be there.
fn lacks(d: &Desk) -> Vec<String> {
    let short = d.library_short().map(|on| format!("There are more files on {on}. Update Nova there to see them."));
    let away = d.find_misses();
    let away = (!away.is_empty()).then(|| format!("Couldn't search files on {}: not responding.", away.join(", ")));
    short.into_iter().chain(away).collect()
}

/// In the Inbox.
pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let (d, mine) = (&nova.desk, &page.library);
    let seen = mine.seen(d, mine.is_held(doc));
    let waits = d.library_waits();
    let whole = waits.is_none() && d.library_from().is_none();
    let narrowed = !mine.find.trim().is_empty() || mine.chosen.iter().any(Option::is_some);
    ui!(retain doc, at => <section class="library" aria-label="Library">
        if seen.empty && whole { <div>{|doc: &mut Document, at| NOTHING.draw(doc, at, |n| n.act_then_type(|d| d.new_tab(Strip::Agent)))}</div> }
        if !seen.empty {
            <div class="library-top">{|doc: &mut Document, at| bar(doc, at, nova, page, &seen)}
                if seen.came.0 > 0 { <button class="glass act library-came" on:click={press(brings)}>{came(&seen.came)}</button> }
            </div>
            if seen.all.is_empty() && whole { <p class="centre-lead">{if narrowed { NONE } else { "Only code files so far. Choose Code under Kind to see them." }}</p> }
            <div>{|doc: &mut Document, at| {
                let list = ui!(retain doc, at => <div class="piece-list"></div>);
                lays(doc, list, mine, &seen);
                bind(doc, list, nova, mine, true);
                list
            }}</div>
        }
        for says in lacks(d), key = says.clone() { <p class="centre-none library-lacks">{&says}</p> }
        if let Some(on) = waits { <p class="centre-none library-waits">{format!("Searching {on}")}</p> }
    </section>)
}

const SORTS: [(MadeBy, &str); 3] = [(MadeBy::Newest, "Newest"), (MadeBy::Name, "Name"), (MadeBy::Type, "Type")];

/// Who made it. Nothing when its session is gone, for then nobody knows.
fn agent<'a>(d: &'a Desk, it: &Piece) -> &'a str {
    match d.thing(it.thing).map(|it| &it.kind) {
        _ if it.own => "Nova",
        Some(Kind::Thread { pick: Some(pick) }) => known::known(&pick.agent).map_or(&pick.agent, |it| it.label),
        _ => "",
    }
}

fn project<'a>(d: &'a Desk, it: &Piece) -> Option<&'a str> {
    d.project(it.project?).map(|it| it.name)
}

/// What it is called, and what it is.
pub fn name(it: &Piece) -> (String, &'static str) {
    let (name, kind) = match &it.is {
        Made::File(url) => {
            let (name, kind) = nova_desk::words::made(url);
            (name, if is_code(it) { CODE } else { kind })
        }
        Made::Shown { title, shape } => (
            title.clone(),
            match shape {
                Shape::Table => "Table",
                Shape::Cards => "Cards",
                _ => "Chart",
            },
        ),
    };
    let name = match &it.is {
        _ if it.name.is_empty() => name,
        // The end of a drawing's file is nothing that a person needs.
        Made::File(_) => nova_model::plugs::called(&it.name).into(),
        Made::Shown { .. } => it.name.clone(),
    };
    (name, kind)
}

/// On which computer it lies, or the name of the one that has it and is not here.
type Host = Result<usize, String>;

/// Another one that is here can only say that there is such a thing.
fn host_of(d: &Desk, h: usize, it: &Piece) -> Host {
    it.on.as_ref().map_or(Ok(h), |on| d.host_of(it.thing.0).ok_or_else(|| on.1.clone()))
}

/// A file beside the talk that is in front there: Nova's, or that of the session it came from. What was only shown is
/// in that session.
fn goes(nova: &mut Nova, thing: ThingId, is: &Made, item: nova_model::ItemId, side: bool, host: Host) {
    let host = match host {
        Ok(host) => Some(host),
        Err(away) => return nova.tell(format!("{away} is offline")),
    };
    match is {
        Made::File(url) => {
            // Nova can stand in for the maker only on the same computer.
            let d = &nova.desk;
            let maker = d.thing(thing).filter(|it| d.host_of(it.id.0) == host).map(|it| it.id);
            let main = d.nova().filter(|id| d.host_of(id.0) == host);
            let source = if side { main.or(maker) } else { maker.or(main) };
            let Some(from) = source else {
                return nova.tell("Its session no longer exists");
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
    let d = &nova.desk;
    let it = d.library_with_code().into_iter().find(|it| it.1.id == id);
    let it = it.map(|(h, it)| (host_of(d, h, it), it.thing, it.is.clone(), it.item));
    if let Some((host, thing, is, item)) = it {
        goes(nova, thing, &is, item, false, host);
    }
}

/// What one can do with it beside opening it, and how it was before.
fn choices(nova: &mut Nova, under: String, it: &Piece, folder: Option<String>) {
    let (thing, item) = (it.thing, it.item);
    let goes = nova
        .desk
        .thing(thing)
        .map(|_| lined(Icon::ArrowRight, "Open session", move |n| super::visit(n, thing, Some(item))));
    let folder =
        folder.map(|path| lined(Icon::Folder, "Show in its folder", move |n| n.file(path.clone().into(), true)));
    let now = nova.desk.now();
    let before = it.before.iter().rev().filter(|was| nova.desk.thing(was.thing).is_some()).map(|was| {
        let (thing, item) = (was.thing, was.item);
        let (day, at) = (words::on_day(was.at, now, super::wall()), words::hour(was.at + super::wall()));
        let says = format!("Version from {day} at {at}");
        Some(lined(Icon::Clock, says, move |n| super::visit(n, thing, Some(item))))
    });
    let all = crate::press::in_groups([vec![goes, folder], before.collect()]);
    nova.menu(Under::Node(under), "More", all);
}

/// Rooms that wait for what is in them, and of this one the place among all and the row.
type Empty<'a> = (&'a RefCell<Vec<Room>>, usize, usize);

/// A card: what it looks like, what it is called, and from which session and when. Beside the talk are only a few, and
/// nothing waits. `says`: from where it is, for nothing over it says that.
fn one(doc: &mut Document, at: NodeId, nova: &Nova, h: usize, it: &Piece, says: bool, waits: Option<Empty>) -> NodeId {
    #[cfg(test)]
    crate::tests::BUILT.set(crate::tests::BUILT.get() + 1);
    let side = waits.is_none();
    let d = &nova.desk;
    let ((name, kind), here) = (name(it), d.is_here(it.thing) && it.on.is_none());
    let url = if let Made::File(url) = &it.is { Some(url.as_str()) } else { None };
    let path = url.and_then(files::file_path);
    let (thing, item, is) = (it.thing, it.item, it.is.clone());
    let host = host_of(d, h, it);
    let on = it.on.as_ref().map(|it| it.1.clone());
    let from = Some(it.from.clone()).filter(|it| !it.is_empty()).into_iter().chain(on).collect::<Vec<_>>().join(", ");
    let place = if from.is_empty() { String::new() } else { format!("{from}, ") };
    let id = format!("{}{}", if side { "beside-" } else { "" }, room_of(it));
    let more = format!("more-{id}");
    let (mut room, mut button) = (NodeId::default(), NodeId::default());
    let (whole, folder, under) = (it.clone(), path.clone().filter(|_| here), more.clone());
    let node = ui!(retain doc, at =>
        <div class="piece made-upper">
            <button ref={&mut button} class="piece-one" data-piece={it.id.0.to_string()} title={path.as_ref().map(|it| nova_desk::words::short_path(it))} on:click={opens(move |n| goes(n, thing, &is, item, side, host.clone()))}>
                <span class="made-picture"><span class="made-none"><b>{&name}</b><span>{kind}</span></span><span ref={&mut room} id={&id} class="made-small"></span></span>
                <span class="piece-name fades">{&name}</span>
                <span class="piece-about">if says { <span class="piece-from fades">{&from}</span> }<span class="piece-when">{|doc: &mut Document, at| clock::brief(doc, at, it.at)}</span></span>
            </button>
            <button id={&more} class="icon mid piece-more" title="More" aria-label={format!("More for {name}")} aria-haspopup="menu" on:click={press(move |n| choices(n, under.clone(), &whole, folder.clone()))}><i:more-horizontal/></button>
        </div>
    );
    let opens = format!("Open {name}, {kind}, {place}");
    clock::names(doc, button, "aria-label", it.at, move |ms| format!("{opens}{}", words::ago(ms)));
    match waits {
        Some((empty, n, row)) if shown::is_due(doc, room, &id) => empty.borrow_mut().push((room, n, row)),
        _ => pictured(doc, room, nova, it, id),
    }
    node
}

/// What belongs together, as one: the newest of it on top as it looks as a card, and behind it the edges of two more at most.
/// These are plain fills, in the room between two rows, so that it stands in line with the cards beside it.
fn stack(doc: &mut Document, at: NodeId, nova: &Nova, seen: &Seen, heap: &Heap, (empty, n, row): Empty) -> NodeId {
    #[cfg(test)]
    crate::tests::BUILT.set(crate::tests::BUILT.get() + 1);
    let it = &seen.all[heap.top].1;
    let ((top, kind), id, key) = (name(it), room_of(it), heap.key);
    let many = format!("{} items", heap.all.len());
    let (mut room, mut button) = (NodeId::default(), NodeId::default());
    let node = ui!(retain doc, at =>
        <div class="piece made-upper stack">
            <button ref={&mut button} class="piece-one" data-piece={it.id.0.to_string()} title={&heap.name} aria-expanded="false" on:click={press(move |n| opens_stack(n, Some(key), false))}>
                if heap.all.len() > 2 { <span class="stack-under stack-far"></span> }
                <span class="stack-under"></span>
                <span class="made-picture"><span class="made-none"><b>{&top}</b><span>{kind}</span></span><span ref={&mut room} id={&id} class="made-small"></span></span>
                <span class="piece-name fades">{&heap.name}</span>
                <span class="piece-about"><span class="piece-from fades">{&many}</span><span class="piece-when">{|doc: &mut Document, at| clock::brief(doc, at, it.at)}</span></span>
            </button>
        </div>
    );
    let says = format!("{}, {many}, ", heap.name);
    clock::names(doc, button, "aria-label", it.at, move |ms| format!("{says}{}", words::ago(ms)));
    if shown::is_due(doc, room, &id) {
        empty.borrow_mut().push((room, n, row));
    } else {
        pictured(doc, room, nova, it, id);
    }
    node
}

/// Over the cards of an open stack: whose they are, and the way back.
fn line(doc: &mut Document, at: NodeId, nova: &Nova, seen: &Seen, heap: &Heap) -> NodeId {
    let session = nova.desk.made_in() == MadeIn::Session;
    let agent = nova.desk.provider(seen.all[heap.top].1.thing);
    ui!(retain doc, at =>
        <div class="stack-line">
            if session { <span class="stack-who">{|doc: &mut Document, at| signs::helps(doc, at, agent, Stands::Named)}</span> }
            <span class="stack-name fades">{&heap.name}</span>
            <button class="act stack-close" aria-label={format!("Close {}", heap.name)} on:click={press(|n| opens_stack(n, None, false))}>"Close"</button>
        </div>
    )
}

/// What it looks like, in its room.
fn pictured(doc: &mut Document, room: NodeId, nova: &Nova, it: &Piece, id: String) {
    #[cfg(test)]
    super::tests::library::PICTURED.with_borrow_mut(|all| all.insert(id.clone()));
    let (d, thing, item) = (&nova.desk, it.thing, it.item);
    match &it.is {
        Made::File(url) => shown::small_in(doc, room, nova, d.is_here(thing) && it.on.is_none(), id, url),
        Made::Shown { title, .. } => {
            if d.showed(item).is_none() {
                soon(doc, move |n| n.act(|d| d.ask_showed(thing, item)));
            }
            if let Some(text) = d.showed(item) {
                shown::words_in(doc, room, id, text.strip_prefix(&format!("**{title}**")).unwrap_or(text).trim());
            }
        }
    }
}
