//! Something of the Inbox in the hand: a letter, a ticket, a question of an agent, or several of them. It moves nowhere. Where
//! it is let go it is given: into the box of a talk, where it lies until the person sends, or to its own page beside or as a
//! tab. How it is held is in `moving`.

use std::collections::HashMap;
use std::rc::Rc;

use nova_desk::came::Id;
use nova_desk::notice::About;
use nova_desk::through::At;
use nova_desk::{Hold, Onto, Show, Side, TabId, View};
use nova_model::brain::Kind as Came;
use nova_model::{How, Kind, Letter, MAIL, Ms, PersonId, ThingId, WorkspaceId, rooms::May};
use stencil_kit::MenuItem;
use stencil_math::Vec2;
use stencil_ui::{Document, NodeId, ui};

use crate::areas::Area;
use crate::control::{self, beside, came};
use crate::find;
use crate::float::Under;
use crate::glide;
use crate::left::{self, change::guest};
use crate::moving::{self, Box4};
use crate::news::News;
use crate::nova::Nova;
use crate::pages;
use crate::press::{drawn_in, item, press};
use crate::reach;
use crate::rooms;
use crate::signs;
use crate::start::Icon;
use crate::table::{self, Does, Place, Taken, What};
use crate::top;

pub mod files;
#[cfg(test)]
pub mod files_tests;

/// A fifth of a pane at its edge is beside it, but no less and no more than this.
const EDGE: (f32, f32) = (80.0, 160.0);
/// Held still over a session for so long, in seconds, one is in it and goes on pulling.
const OPENS: f64 = 0.6;
/// The light in the empty room of the list stays so far away from what is over and under it. Less room than that is none.
const AIR: f32 = 4.0;
const LEAST: f32 = 32.0;
/// So near to the left edge of a window without the list one asks for that.
const EDGE_OF_ALL: f32 = 12.0;
const LATELY: usize = 8;
pub const ASKS: &str = "Who can see this";
const HOLD_STILL: &str = "Hold to see your sessions";
const ELSEWHERE: &str = "On another computer";
pub const GONE: &str = "That session no longer exists.";
/// The box of a talk says itself what happens there.
const IN_ROOM: &str = "lands in-room";

/// What is in the hand.
#[derive(Clone, Debug, PartialEq)]
pub struct Given {
    pub of: Vec<About>,
    /// As they were when the hand took them: their lines can go meanwhile.
    pub letters: Vec<Letter>,
    /// Of the first, and how many more there are.
    pub name: String,
    /// The same in the hand, where several are a pile with its number.
    pile: String,
    /// Where the first one came from. Another window may not know that source yet.
    source: Option<(Came, String)>,
}

impl Given {
    pub fn new(nova: &Nova, of: Vec<About>) -> Option<Self> {
        // What went away meanwhile is not in the hand, and what has no words cannot be given.
        let (of, letters): (Vec<_>, Vec<_>) =
            of.into_iter().filter_map(|it| Some((it, nova.desk.letter_of(it)?))).unzip();
        let first = letters.first()?.says.clone();
        let name = if let more @ 1.. = of.len() - 1 { format!("{first} and {more} more") } else { first };
        let mut it = Self { of, letters, pile: name.clone(), name, source: None };
        it.source =
            it.letters.first().and_then(|it| nova.desk.came().feed(&it.feed)).map(|it| (it.kind, it.name.clone()));
        it.pile = match (it.of.len(), what(nova, &it.letters)) {
            (1, _) => it.pile,
            (many, "") => format!("{many} from the Inbox"),
            (many, what) => format!("{many} {what}s"),
        };
        Some(it)
    }

    /// What a new session with it is called before there is one.
    fn begins(&self, nova: &Nova) -> String {
        match (self.letters.len(), what(nova, &self.letters)) {
            (1, "") => "New session with this".into(),
            (1, what) => format!("New session with this {what}"),
            (many, "") => format!("New session with these {many}"),
            (many, what) => format!("New session with these {many} {what}s"),
        }
    }
}

/// What all of them are, when they are the same.
pub fn what(nova: &Nova, letters: &[Letter]) -> &'static str {
    let kind =
        |it: &Letter| if it.feed == MAIL { Some(Came::Mail) } else { Some(nova.desk.came().feed(&it.feed)?.kind) };
    let all = |is: Came| letters.iter().all(|it| kind(it) == Some(is));
    if all(Came::Mail) {
        "email"
    } else if all(Came::Message) {
        "message"
    } else if all(Came::Meeting) {
        "meeting"
    } else {
        ""
    }
}

impl Taken for Given {
    fn sign(&self, doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
        let (feed, about) = self.letters.first().map_or(("", ""), |it| (&it.feed, &it.about));
        match &self.source {
            Some((kind, name)) if nova.desk.came().feed(feed).is_none() => came::logo(doc, at, feed, *kind, name),
            _ => sign(doc, at, nova, feed, about),
        }
    }

    fn name(&self) -> String {
        self.pile.clone()
    }

    fn many(&self) -> usize {
        self.of.len()
    }

    fn over(&self, nova: &Nova, at: &Below, was: Option<&Over>) -> Option<Over> {
        over(nova, self, at, was)
    }

    fn lands(self: Rc<Self>, nova: &mut Nova, to: To, plate: Vec2) -> bool {
        lets_go(nova, &self, to, plate)
    }

    fn parcel(&self) -> Option<Parcel> {
        Some(Parcel::Letters(self.clone()))
    }
}

/// What goes from one window of Nova into another: which it is, and not how it looks here.
#[derive(Clone)]
pub enum Parcel {
    /// With what they are: a window that never opened its Inbox does not know them.
    Letters(Given),
    Files(files::Parcel),
    Session(ThingId),
}

impl Parcel {
    /// The same thing for the desk of that window. Nothing when it is not known there.
    pub fn opens(self, nova: &Nova) -> Option<Rc<dyn Taken>> {
        match self {
            Self::Letters(it) => Some(Rc::new(it)),
            Self::Files(it) => Some(Rc::new(files::Files::from(it))),
            Self::Session(it) => held(nova, it),
        }
    }
}

/// What is under the hand, by what is drawn there.
#[derive(Clone, Debug)]
pub enum Below {
    Box(ThingId, Box4),
    Pane(u64, f32, Box4),
    Line(ThingId, Box4),
    Group(String, Box4),
    /// The list where nothing stands.
    Empty(Box4),
    /// The button that brings the list, in a window that has no room for it, and the left edge of one without the list.
    Fold(Box4),
    /// The button that begins something new, and that of Nova.
    New(Box4),
    Nova(Box4),
    Tabs(Box4),
    /// Something that takes in its own way, by its id: where the hand is in it, from 0 to 1, and where it stands.
    Place(String, (f32, f32), Box4),
}

/// Where it goes when it is let go now.
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    Box(ThingId),
    /// The box of a session in the list. One stays where one is.
    Line(ThingId),
    Beside(u64, Side),
    Tab,
    New(Option<String>),
    /// Nobody takes it there: held still for a moment, the list comes.
    List,
    /// Nor there, and it says why.
    No,
    /// The place of somebody else's own, by whatever name that gave it.
    Place(String),
}

/// Over what it is, what is said there, and where the light is.
#[derive(Clone, Debug, PartialEq)]
pub struct Over {
    pub to: To,
    pub says: String,
    pub light: Box4,
    /// Its corners are those of what is under it.
    pub like: &'static str,
    /// It is the list where nothing stands, and not the plus.
    empty: bool,
    /// Since when it is there.
    since: f64,
}

impl Over {
    /// It goes to `to`, one reads `says`, and the light has the corners of a row.
    pub fn new(nova: &Nova, to: To, says: &str, light: Box4, was: Option<&Self>) -> Self {
        is_over(nova, to, says.into(), light, "lands gives-light over-row", was)
    }
}

pub fn under(doc: &mut Document, (x, y): (f32, f32)) -> Option<Below> {
    let hit = doc.hit_test(x, y)?;
    // Beside the list this is the list.
    let edge = EDGE_OF_ALL * doc.current_zoom(hit);
    let shows = |doc: &mut Document, it: NodeId| doc.rect(it).raw().w > 0.0;
    if (0.0..edge).contains(&x)
        && !doc.query_all(".left .list").unwrap_or_default().into_iter().any(|it| shows(doc, it))
    {
        return Some(Below::Fold([0.0, 0.0, edge, doc.viewport.h]));
    }
    let find = |doc: &mut Document, what: &str| {
        let node = doc.closest(hit, what)?;
        let id = doc.attr(node, "id").and_then(|it| Some(it.text()?.to_string())).unwrap_or_default();
        let r = doc.rect(node).raw();
        Some((id, [r.x, r.y, r.w, r.h]))
    };
    let thing = |id: &str| id.split_once('-').and_then(|it| it.1.parse().ok());
    if let Some((id, r)) = find(doc, ".takes") {
        let part = |at: f32, from: f32, all: f32| ((at - from) / all.max(1.0)).clamp(0.0, 1.0);
        return Some(Below::Place(id, (part(x, r[0], r[2]), part(y, r[1], r[3])), r));
    }
    if let Some((id, r)) = find(doc, ".box") {
        return thing(&id).map(|it| Below::Box(it, r));
    }
    if let Some((_, r)) = find(doc, "#new-tab") {
        return Some(Below::New(r));
    }
    if let Some((_, r)) = find(doc, "#fold") {
        return Some(Below::Fold(r));
    }
    if let Some((_, r)) = find(doc, "#nova, #nova-tile") {
        return Some(Below::Nova(r));
    }
    if let Some((_, r)) = find(doc, "#tabs") {
        return Some(Below::Tabs(r));
    }
    if let Some((id, r)) = find(doc, ".pane") {
        return Some(Below::Pane(id.strip_prefix("pane-")?.parse().ok()?, x - r[0], r));
    }
    // Also over "1 needs you", which stands in that head beside the name.
    if let Some((_, r)) = find(doc, ".group-head") {
        let head = doc.closest(hit, ".group-head")?;
        // That for helpers of sessions that cannot be seen is no group and has no place: nothing goes into it.
        doc.attr(head, "data-place")?;
        let head = drawn_in(doc, head, ".group")?;
        let id = doc.attr(head, "id")?.text()?;
        return Some(Below::Group(id.strip_prefix("group-")?.into(), r));
    }
    if let Some(line) = doc.closest(hit, ".line").and_then(|it| drawn_in(doc, it, ".what")) {
        let (id, (_, r)) = (doc.attr(line, "id")?.text()?.to_string(), find(doc, ".line")?);
        return thing(&id).map(|it| Below::Line(it, r));
    }
    // Where the list is full there is no empty place, and this head is always there.
    if let Some((_, r)) = find(doc, ".first-head") {
        return Some(Below::Empty(r));
    }
    let list = doc.closest(hit, ".left")?;
    empty(doc, list).filter(|r| (r[1]..r[1] + r[3]).contains(&y)).map(Below::Empty)
}

/// Where it ends up in the window, also while it is on its way there. `within`: what it scrolls in.
fn stands(doc: &mut Document, node: NodeId, within: NodeId) -> Box4 {
    let r = doc.rect(within).raw();
    let (at, size) = (doc.offset_in(node, within) - doc.node(within).scroll, doc.box_size(node));
    [r.x + at.x, r.y + at.y, size.w, size.h]
}

/// The list was drawn anew and the hand did not move. What one read there still holds, whatever lies under the hand now: only
/// the light goes along. Nothing when it is not there any more.
pub fn light(doc: &mut Document, over: &Over) -> Option<Box4> {
    match over.to {
        To::Line(thing) => {
            let all = [format!("side-{thing}"), format!("in-{thing}")];
            let all = all.iter().filter_map(|it| doc.get_element_by_id(it)).collect::<Vec<_>>();
            let far = |r: &Box4| (r[1] - over.light[1]).abs();
            let all = all.into_iter().filter_map(|it| {
                let (line, list) = (doc.closest(it, ".line")?, doc.closest(it, ".scrolls")?);
                Some(stands(doc, line, list))
            });
            all.min_by(|a, b| far(a).total_cmp(&far(b)))
        }
        To::New(None) if over.empty => {
            let left = drawn_in(doc, doc.root(), ".left")?;
            let head = drawn_in(doc, left, ".first-head").map(|it| doc.rect(it).raw());
            empty(doc, left).or(head.map(|r| [r.x, r.y, r.w, r.h]))
        }
        _ => Some(over.light),
    }
}

/// The room between the last line of the list and what stands at its foot. By where the lines are laid out, and not by where
/// they are on their way: the hand may not move again when they have arrived.
fn empty(doc: &mut Document, left: NodeId) -> Option<Box4> {
    let list = drawn_in(doc, left, ".list")?;
    let all = |doc: &Document, at: NodeId, what: &str| doc.query_all_in(at, what).unwrap_or_default();
    let mut ends: f32 = 0.0;
    for (within, lines) in [(".list", ".line:not(.bye)"), (".opened-all", ".opened")] {
        let Some(at) = drawn_in(doc, left, within) else { continue };
        let r = doc.rect(at).raw();
        for line in all(doc, at, lines) {
            let [_, y, _, high] = stands(doc, line, at);
            ends = ends.max((y + high).min(r.y + r.h));
        }
    }
    let (r, side) = (doc.rect(list).raw(), doc.rect(left).raw());
    let foot = drawn_in(doc, left, "#settled").map(|it| doc.rect(it).raw().y);
    let (from, to) = (ends.max(r.y) + AIR, foot.unwrap_or(side.y + side.h) - AIR);
    (to - from >= LEAST).then_some([r.x, from, r.w, to - from])
}

/// A talk with a box into which the person can write.
pub fn takes(nova: &Nova, thing: ThingId) -> bool {
    talks(nova, thing) && refuses(nova, thing).is_none()
}

fn talks(nova: &Nova, thing: ThingId) -> bool {
    match nova.desk.thing(thing) {
        Some(it) => matches!(it.kind, Kind::Thread { .. }) && !it.inside || nova.desk.nova() == Some(thing),
        None => !pages::begins(nova, thing),
    }
}

/// Why this talk takes nothing, in no more than four words.
fn refuses(nova: &Nova, thing: ThingId) -> Option<&'static str> {
    // Only words go into the room of somebody else, and what came to the person is theirs.
    if guest(nova, thing) {
        return Some("This isn't your session");
    }
    nova.desk.room(thing).filter(|room| room.may() == May::Read).map(|_| "You have read-only access")
}

fn is_settled(nova: &Nova, thing: ThingId) -> bool {
    nova.desk.thing(thing).is_some_and(|it| it.settled)
}

/// It can go while one holds something over it, also at another computer. A new tab is no session yet.
fn is_there(nova: &Nova, thing: ThingId) -> bool {
    let new = |tab: &nova_desk::Tab| tab.panes().iter().any(|it| it.view == View::New(thing));
    nova.desk.thing(thing).is_some() || nova.desk.nova() == Some(thing) || nova.desk.tab().is_some_and(new)
}

/// What stands in the window already in the hand: a tab, a pane, a line of the list. Where it is given and moves nowhere.
/// Nothing where it gets another place, or stays where it is.
pub fn held_over(nova: &Nova, hold: Hold, at: &Below, was: Option<&Over>) -> Option<Over> {
    // It is there only for what can be in one.
    if let Below::Place(id, _, r) = at
        && id == left::NEW
        && left::can_begin(nova, Some(hold))
    {
        return Some(Over::new(nova, To::Place(id.clone()), "Move to new group", *r, was));
    }
    if let Below::Fold(r) = at
        && matches!(hold, Hold::Bundle(_))
        && left::can_begin(nova, Some(hold))
    {
        return Some(is_over(nova, To::List, HOLD_STILL.into(), *r, "lands gives-light over-row", was));
    }
    // A group of tabs stays in its row.
    let it = moving::view(nova, hold).filter(|_| !matches!(hold, Hold::Bundle(_)))?.thing()?;
    // An empty new tab is nothing yet that somebody could have.
    nova.desk.thing(it)?;
    let row = "lands gives-light over-row";
    let talks_itself = nova.desk.thing(it).is_some_and(|it| matches!(it.kind, Kind::Thread { .. }));
    let what = if talks_itself { What::Session } else { What::Page };
    let (place, whose, light) = match at {
        Below::Box(thing, r) => (Place::Box, Some(*thing), *r),
        Below::Nova(r) => (Place::Row, nova.desk.nova(), *r),
        Below::Line(thing, r) => (Place::Row, Some(*thing), *r),
        Below::Empty(r) => (Place::Empty, None, *r),
        Below::Group(_, r) => (Place::Group, None, *r),
        Below::Fold(r) => {
            return Some(is_over(nova, To::List, HOLD_STILL.into(), *r, row, was));
        }
        Below::Pane(..) | Below::New(_) | Below::Tabs(_) | Below::Place(..) => return None,
    };
    match table::does(what, place) {
        Does::Gives => {
            // What stands beside a session can be shown in a room. It is no thing that a box could have.
            let alone = matches!(moving::view(nova, hold), Some(View::Thing(_)));
            let thing = whose.filter(|thing| *thing != it && talks(nova, *thing))?;
            let to = if place == Place::Box { To::Box(thing) } else { To::Line(thing) };
            // In a room it is shared, with a question of its own.
            if let Some(names) = rooms::goes_in(nova, hold, thing) {
                let says = format!("Drop to share with {names}");
                return Some(is_over(nova, to, says, light, if place == Place::Box { IN_ROOM } else { row }, was));
            }
            if !alone {
                return None;
            }
            let no = refuses(nova, thing)
                .or(rooms::of(nova, thing).map(|_| "Can't add this to a shared session"))
                .or(nova.desk.chip_of(thing, it).is_none().then_some(ELSEWHERE));
            match no {
                // Over the box of a talk one sees whose it is.
                Some(_) if place == Place::Box => None,
                Some(why) => Some(is_over(nova, To::No, why.into(), light, row, was)),
                None if place == Place::Box => Some(is_over(nova, to, says(nova, thing), light, IN_ROOM, was)),
                None => Some(is_over(nova, to, says_row(nova, thing), light, row, was)),
            }
        }
        Does::Begins => {
            let group = if let Below::Group(name, _) = at { Some(name.clone()) } else { None };
            if !nova.desk.begins_beside(it, project_of(nova, group.as_deref())) {
                return Some(is_over(nova, To::No, ELSEWHERE.into(), light, row, was));
            }
            let says = group.as_ref().map(|name| format!("New session in {name}"));
            let (to, says) = (To::New(group), says.unwrap_or_else(|| "New session with this".into()));
            Some(Over { empty: matches!(at, Below::Empty(_)), ..is_over(nova, to, says, light, row, was) })
        }
        Does::Tab | Does::Beside | Does::Sorts => None,
    }
}

/// It was let go there. False when nobody takes it: then it is as if it had not been taken.
pub fn hold_lands(nova: &mut Nova, hold: Hold, to: &To, plate: Vec2) -> bool {
    if let To::Place(id) = to
        && id == left::NEW
    {
        let all = left::to_group(nova, hold);
        if all.is_empty() {
            if let Some(it) = moving::view(nova, hold).and_then(View::thing)
                && !is_there(nova, it)
            {
                nova.tell(GONE);
            }
            return false;
        }
        left::change::begin_with(nova, &all);
        return true;
    }
    let Some(it) = moving::view(nova, hold).and_then(View::thing) else { return false };
    if let To::Box(thing) | To::Line(thing) = to
        && !is_there(nova, *thing)
    {
        nova.tell(GONE);
        return false;
    }
    match to {
        To::Box(thing) | To::Line(thing) if rooms::goes_in(nova, hold, *thing).is_some() => {
            rooms::onto_box(nova, hold, *thing);
        }
        To::Box(thing) => chips(nova, *thing, it, true, None, plate),
        To::Line(thing) => chips(nova, *thing, it, false, None, plate),
        To::New(group) => {
            // Another tab can have come to the front since the hand was there.
            if !nova.desk.begins_beside(it, project_of(nova, group.as_deref())) {
                nova.tell(ELSEWHERE);
                return false;
            }
            let named = project_of(nova, group.as_deref());
            let place = nova.desk.place_to_give(it, named);
            if let Some((thing, began)) = begins_in(nova, None, group.clone().filter(|_| named.is_none())) {
                nova.act(|d| d.begins_at(thing, place));
                chips(nova, thing, it, true, began, plate);
            }
        }
        To::Beside(..) | To::Tab | To::List | To::No | To::Place(_) => return false,
    }
    true
}

fn chips(nova: &mut Nova, thing: ThingId, it: ThingId, goes: bool, began: Option<Began>, plate: Vec2) {
    if nova.desk.chip_of(thing, it).is_none() {
        return nova.tell(ELSEWHERE);
    }
    let had = nova.desk.paper(thing).files.len();
    nova.act(|d| d.add_chip(thing, it));
    nova.my::<Plate>().0 = Some(plate).filter(|it| *it != Vec2::ZERO);
    lies_there(nova, thing, had, goes, began);
    nova.my::<Plate>().0 = None;
}

fn says(nova: &Nova, thing: ThingId) -> String {
    if nova.desk.nova() == Some(thing) {
        return "Send to Nova".into();
    }
    let name = nova.desk.thing(thing).map(|it| it.name.clone());
    name.map_or_else(|| "Send to the new session".into(), |name| format!("Send to {name}"))
}

/// The same of a row. It can stand under Settled.
fn says_row(nova: &Nova, thing: ThingId) -> String {
    let says = says(nova, thing);
    if is_settled(nova, thing) { format!("{says} and reopen it") } else { says }
}

/// Of one alone, when it has a page of its own.
fn read_as_one(given: &Given) -> Option<Id> {
    if let [About::Talk(id)] = given.of[..] { Some(id) } else { None }
}

/// The session in this pane, at whose side the Inbox can come with a letter. It comes at the right.
fn reads_beside(nova: &Nova, pane: u64) -> Option<ThingId> {
    let view = nova.desk.tab()?.panes().iter().find(|it| it.id == pane)?.view;
    view.thing().filter(|it| talks(nova, *it) && matches!(view, View::Thing(_)) && nova.desk.nova() != Some(*it))
}

/// How a letter is over a pane. Beside its session it is read, but where the Inbox stands there already.
fn letter_in_pane(nova: &Nova, given: &Given, id: u64, x: f32, r: Box4) -> Option<(Place, Option<ThingId>, Box4)> {
    let there = nova.desk.front() != View::Control;
    let has = beside::at(nova).is_some_and(|it| reads_beside(nova, id) == Some(it.0));
    let side = read_as_one(given).is_some() && (!there || reads_beside(nova, id).is_some() && !has && x > r[2] / 2.0);
    in_pane(nova, id, x, r, side)
}

/// Its sides, for what can stand beside it, and else the box of its talk.
fn in_pane(nova: &Nova, id: u64, x: f32, r: Box4, beside: bool) -> Option<(Place, Option<ThingId>, Box4)> {
    let part = nova.larger();
    let edge = (r[2] * 0.2).clamp(EDGE.0 * part, EDGE.1 * part);
    let half = |left: f32| [left, r[1], r[2] / 2.0, r[3]];
    if beside && x < edge {
        return Some((Place::Side, None, half(r[0])));
    }
    if beside && x > r[2] - edge {
        return Some((Place::Side, None, half(r[0] + r[2] / 2.0)));
    }
    let pane = nova.desk.tab()?.panes().iter().find(|it| it.id == id)?.view;
    let (View::Thing(thing) | View::New(thing)) = pane else { return None };
    Some((Place::Box, Some(thing), r))
}

/// At which side of a pane that wide, and what is said there.
fn at_side(id: u64, x: f32, r: Box4) -> (To, String) {
    (To::Beside(id, if x < r[2] / 2.0 { Side::Left } else { Side::Right }), "Open beside".into())
}

/// It opens as a tab, and that goes beside this pane.
fn opens_beside(nova: &mut Nova, pane: u64, side: Side, opens: impl FnOnce(&mut Nova)) {
    let Some(was) = nova.desk.tab().map(|it| it.id) else { return };
    opens(nova);
    nova.act(|d| {
        let new = d.front().thing().filter(|_| d.tab().is_some_and(|it| it.id != was));
        d.go_tab(was);
        if let Some(new) = new {
            d.put_down(Hold::Thing(new), Onto::Pane(pane, side));
        }
    });
}

pub fn over(nova: &Nova, given: &Given, at: &Below, was: Option<&Over>) -> Option<Over> {
    // Over whom that is, for who takes it there.
    let (place, whose, light) = match at {
        Below::Box(thing, r) => (Place::Box, Some(*thing), *r),
        Below::Nova(r) => (Place::Row, nova.desk.nova(), *r),
        Below::Line(thing, r) => (Place::Row, Some(*thing), *r),
        Below::New(r) | Below::Empty(r) => (Place::Empty, None, *r),
        Below::Group(_, r) => (Place::Group, None, *r),
        Below::Tabs(r) => (Place::Tabs, None, *r),
        Below::Place(..) => return None,
        Below::Pane(id, x, r) => letter_in_pane(nova, given, *id, *x, *r)?,
        Below::Fold(r) => {
            return Some(is_over(nova, To::List, HOLD_STILL.into(), *r, "lands gives-light over-row", was));
        }
    };
    let (to, says) = match table::does(What::Letter, place) {
        Does::Gives => {
            let thing = whose.filter(|it| talks(nova, *it))?;
            match refuses(nova, thing) {
                Some(why) => (To::No, why.into()),
                None if place == Place::Box => (To::Box(thing), says(nova, thing)),
                None => (To::Line(thing), says_row(nova, thing)),
            }
        }
        Does::Begins => match at {
            Below::Group(name, _) => (To::New(Some(name.clone())), format!("New session in {name}")),
            _ => (To::New(None), given.begins(nova)),
        },
        Does::Tab => read_as_one(given).map(|_| (To::Tab, "Open in the Inbox".into()))?,
        Does::Beside => {
            let Below::Pane(id, x, r) = at else { return None };
            at_side(*id, *x, *r)
        }
        Does::Sorts => return None,
    };
    let like = match at {
        Below::Box(..) => "lands gives-light in-give",
        Below::Pane(..) => "lands gives-light in-pane",
        _ => "lands gives-light over-row",
    };
    let empty = matches!(at, Below::Empty(_));
    Some(Over { empty, ..is_over(nova, to, says, light, like, was) })
}

fn is_over(nova: &Nova, to: To, says: String, light: Box4, like: &'static str, was: Option<&Over>) -> Over {
    let since = was.filter(|it| it.to == to).map_or(nova.clock, |it| it.since);
    Over { to, says, light, like, empty: false, since }
}

/// Held still over a session it opens, and the list over the button that brings it. One goes on pulling there. Gives when, or
/// that it did. `stays`: what is in front is in the hand, and it keeps its tab.
pub fn opens(nova: &mut Nova, over: &Over, stays: bool) -> Result<(), f64> {
    let there = match over.to {
        To::Line(thing) => is_there(nova, thing),
        To::List => !left::is_there(nova),
        _ => false,
    };
    if !there {
        return Err(f64::MAX);
    }
    let at = over.since + OPENS;
    if nova.clock < at {
        return Err(at);
    }
    match over.to {
        To::Line(thing) if stays => nova.act(|d| d.go(View::Thing(thing))),
        To::Line(thing) => nova.act(|d| d.visit(View::Thing(thing))),
        _ => left::shows(nova),
    }
    Ok(())
}

/// It was let go there, with its plate here. False when there is nobody to take it any more.
pub fn lets_go(nova: &mut Nova, given: &Rc<Given>, to: To, plate: Vec2) -> bool {
    if matches!(to, To::List | To::No | To::Place(_)) {
        return false;
    }
    if let To::Box(thing) | To::Line(thing) = to
        && !is_there(nova, thing)
    {
        nova.tell(GONE);
        return false;
    }
    nova.my::<Plate>().0 = Some(plate).filter(|it| *it != Vec2::ZERO);
    // What is asked then belongs to where it was let go, and not to where it was taken.
    nova.as_pressed(None, |n| lands(n, given, to));
    nova.my::<Plate>().0 = None;
    true
}

pub fn lands(nova: &mut Nova, given: &Rc<Given>, to: To) {
    match to {
        To::Box(thing) => into(nova, given, thing, true, None),
        To::Line(thing) => into(nova, given, thing, false, None),
        To::List | To::No | To::Place(_) => {}
        To::New(group) => {
            if let Some((thing, began)) = begins(nova, group) {
                into(nova, given, thing, true, began);
            }
        }
        // It is read in Nova. Its page elsewhere opens with a press, and never because something was let go.
        To::Tab => given.of.first().into_iter().for_each(|of| control::reads(nova, *of)),
        To::Beside(pane, _) => match (read_as_one(given), reads_beside(nova, pane)) {
            (Some(id), Some(thing)) if nova.desk.front() != View::Control => beside::reads(nova, thing, id),
            (Some(id), _) => control::reads(nova, About::Talk(id)),
            _ => {}
        },
    }
}

/// A new session, there. With its tab when that is new: an empty one that was there already is no new one.
fn begins(nova: &mut Nova, group: Option<String>) -> Option<(ThingId, Option<Began>)> {
    let project = project_of(nova, group.as_deref());
    begins_in(nova, project, group.filter(|_| project.is_none()))
}

/// The one that this group stands for, when it is no group of the person.
fn project_of(nova: &Nova, group: Option<&str>) -> Option<WorkspaceId> {
    let name = group?;
    (0..).map_while(|at| nova.desk.group(at)).find(|it| it.name == name && !it.own)?.project
}

fn begins_in(nova: &mut Nova, project: Option<WorkspaceId>, group: Option<String>) -> Option<(ThingId, Option<Began>)> {
    let before = nova.desk.front();
    let had: Vec<TabId> = nova.desk.tabs().iter().map(|it| it.id).collect();
    left::begin(nova, project, group);
    let View::New(thing) = nova.desk.front() else { return None };
    let tab = nova.desk.tab().map(|it| it.id).filter(|it| !had.contains(it));
    Some((thing, tab.map(|tab| Began { tab, before })))
}

/// Where the plate of it was when it was let go, for the chip that it becomes.
#[derive(Default)]
struct Plate(Option<Vec2>);

/// The name of this chip in the box of this talk.
pub fn lies(thing: ThingId, file: &str) -> String {
    let what = Letter::of(file).map_or_else(|| file.to_owned(), |it| it.about);
    format!("lies-{thing}-{what}")
}

/// What was let go is the chip now: that comes from there to its place.
fn arrives(nova: &mut Nova, thing: ThingId, files: Vec<String>, from: Option<Vec2>) {
    let Some(from) = from else { return };
    nova.later(move |doc, _| {
        if doc.reduced_motion {
            return;
        }
        for file in files {
            let Some(it) = doc.get_element_by_id(&lies(thing, &file)) else { continue };
            let r = doc.rect(it).raw();
            glide::goes(doc, it, from - Vec2::new(r.x, r.y), glide::SLIDES);
        }
    });
}

/// To whom the person said that they may see what lies in a box, by the box and what it is. Not kept: after a new start it is
/// asked again.
#[derive(Default)]
struct Shown(HashMap<(ThingId, String), Vec<PersonId>>);

/// The others who are in it now.
fn others(nova: &Nova, thing: ThingId) -> Vec<PersonId> {
    let Some(room) = rooms::of(nova, thing) else { return vec![] };
    let all = room.guests.iter().map(|it| it.who.id).chain([room.owner.id]);
    all.filter(|it| *it != room.me.unwrap_or(room.owner.id)).collect()
}

fn letters(nova: &Nova, thing: ThingId) -> Vec<Letter> {
    nova.desk.paper(thing).files.iter().filter_map(|it| Letter::of(it)).collect()
}

/// With others in it first who that is: what came to the person is not for them until the person says so.
fn into(nova: &mut Nova, given: &Rc<Given>, thing: ThingId, goes: bool, began: Option<Began>) {
    if others(nova, thing).is_empty() {
        return puts(nova, given, thing, goes, began);
    }
    let given = Rc::clone(given);
    let name = given.name.clone();
    asks(nova, thing, name, move |n| puts(n, &given, thing, goes, began));
}

/// The tab that is there for what was given, and where one was before.
#[derive(Clone, Copy)]
struct Began {
    tab: TabId,
    before: View,
}

/// Out of that box again. What one wrote meanwhile stays, and so does what lay there before. A session that began with it and
/// has nothing else goes too.
fn back(nova: &mut Nova, thing: ThingId, new: &[String], began: Option<Began>, settled: bool) {
    let paper = nova.desk.paper(thing);
    let files: Vec<String> = paper.files.iter().filter(|it| !new.contains(it)).cloned().collect();
    if files.len() == paper.files.len() {
        return nova.tell("That's no longer there.");
    }
    let empty = files.is_empty() && paper.text.trim().is_empty();
    nova.act(|d| d.attach(thing, files));
    if settled && empty {
        nova.act(|d| d.settle(thing, true));
    }
    if let Some(it) = began.filter(|_| empty) {
        let here = nova.desk.front() == View::New(thing);
        nova.act(|d| d.close_tab(it.tab));
        if here {
            nova.act(|d| d.go(it.before));
        }
    }
}

/// Somebody is in this talk now who was not when a letter was put into its box, so it is asked before that goes. True when
/// it does not go yet. `how`: as it was to go.
pub fn holds(nova: &mut Nova, thing: ThingId, how: Option<How>) -> bool {
    let now = others(nova, thing);
    let shown = &nova.see::<Shown>().0;
    let knows =
        |it: &Letter| shown.get(&(thing, it.about.clone())).is_some_and(|of| now.iter().all(|it| of.contains(it)));
    let mut new = letters(nova, thing).into_iter().filter(|it| !knows(it));
    let Some(first) = new.next().filter(|_| !now.is_empty()) else { return false };
    let more = new.count();
    let name = if more > 0 { format!("{} and {more} more", first.says) } else { first.says };
    asks(nova, thing, name, move |n| {
        let all = letters(n, thing);
        says_yes(n, thing, &all);
        crate::talk::send_as(n, thing, None, how);
    });
    true
}

/// Who sees this, read before it is so. `yes` comes only with the answer. It stands at what was pressed, and without a press at
/// the box of that talk, or at its row where one does not see the talk.
pub fn asks(nova: &mut Nova, thing: ThingId, name: String, yes: impl Fn(&mut Nova) + 'static) {
    let yes: Rc<dyn Fn(&mut Nova)> = Rc::new(yes);
    let seen = nova.desk.tab().is_some_and(|tab| tab.views().contains(&View::Thing(thing)));
    let there = if seen { format!("paper-{thing}") } else { left::line_of(nova, thing) };
    let under = nova.by().map_or(Under::Node(there), Under::Pressed);
    nova.sheet(under, ASKS, move |_, at, nova| {
        let of = others(nova, thing);
        Box::new(Asks { at, name: name.clone(), thing, of, yes: Rc::clone(&yes) })
    });
}

fn shares(nova: &mut Nova, hold: Hold, room: ThingId) {
    let Some(names) = rooms::goes_in(nova, hold, room) else { return nova.tell(GONE) };
    rooms::onto_box(nova, hold, room);
    nova.tell(format!("Shared with {names}"));
}

/// For these, and for nothing else that lies there.
fn says_yes(nova: &mut Nova, thing: ThingId, all: &[Letter]) {
    let of = others(nova, thing);
    nova.my::<Shown>().0.extend(all.iter().map(|it| ((thing, it.about.clone()), of.clone())));
}

fn puts(nova: &mut Nova, given: &Given, thing: ThingId, goes: bool, began: Option<Began>) {
    let had = nova.desk.paper(thing).files.len();
    nova.act(|d| d.add_letters(thing, &given.letters));
    says_yes(nova, thing, &given.letters);
    lies_there(nova, thing, had, goes, began);
}

/// All in the box of it but the first `had` came now. `goes`: one is there then, else one stays where one is.
fn lies_there(nova: &mut Nova, thing: ThingId, had: usize, goes: bool, began: Option<Began>) {
    // It comes back to the others with what lies in its box.
    let settled = !goes && is_settled(nova, thing);
    if settled {
        nova.act(|d| d.settle(thing, false));
    }
    let new: Vec<String> = nova.desk.paper(thing).files.iter().skip(had).cloned().collect();
    if goes {
        let from = nova.see::<Plate>().0;
        arrives(nova, thing, new.clone(), from);
    }
    if goes && nova.desk.nova() == Some(thing) {
        reach::show(nova);
        nova.focus_on(crate::nova::box_id(thing), Some(usize::MAX));
    } else if goes {
        // It can come from the Inbox at the side of that talk, and then that one is in front.
        if nova.desk.front() == View::Inbox(thing) {
            nova.act(|d| d.go(View::Thing(thing)));
        }
        nova.focus_box();
    }
    let to = says(nova, thing).replacen("Send", "Sent", 1);
    if new.is_empty() {
        return nova.tell(format!("Already {}", to));
    }
    nova.tell_back(to, move |n| back(n, thing, &new, began, settled));
}

struct Asks {
    at: NodeId,
    /// The first of them, and how many more.
    name: String,
    thing: ThingId,
    /// Who is named in it. Whoever comes in meanwhile is not, and then the yes is for nobody.
    of: Vec<PersonId>,
    yes: Rc<dyn Fn(&mut Nova)>,
}

impl Area for Asks {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        if !news.any(|show| matches!(show, Show::List | Show::Thing(_))) {
            return;
        }
        self.of = others(nova, self.thing);
        let (thing, of, yes) = (self.thing, self.of.clone(), Rc::clone(&self.yes));
        let who = rooms::of(nova, thing).map_or_else(|| "everyone who joins".into(), rooms::names);
        let says = move |n: &mut Nova| {
            // Somebody came in since it was read, and this is drawn again with their name.
            if others(n, thing) == of {
                n.shut();
                yes(n);
            }
        };
        ui!(retain doc, self.at =>
            <div class="deletes">
                <p>{format!("Share \"{}\" with {who}?", self.name)}</p>
                <div class="answers two">
                    <button id="gives-yes" class="act pill main" on:click={press(says)}>"Share"</button>
                    <button id="gives-no" class="act pill" on:click={press(Nova::shut)}>"Cancel"</button>
                </div>
            </div>
        );
        crate::float::safe(doc, self.at, "#gives-no");
    }
}

/// The menu with all who can have it.
pub const GIVE: &str = "Send to";

/// The same without a mouse: the last sessions, a new one, Nova, and every other by its name. The table is asked as by hand, so
/// nobody stands there who would not take it.
pub fn chooses(nova: &mut Nova, given: Rc<dyn Taken>, under: Under) {
    let mut all: Vec<(Ms, ThingId, String)> = nova
        .desk
        .awake()
        .filter(|it| nova.desk.nova() != Some(it.id) && would(nova, &*given, it.id))
        .map(|it| (it.touched, it.id, it.name.clone()))
        .collect();
    all.sort_by_key(|it| std::cmp::Reverse(it.0));
    let one = |name: String, to: To| -> MenuItem {
        let given = Rc::clone(&given);
        item(Icon::MessageSquare, name, move |n: &mut Nova| by_keys(n, &given, to.clone()))
    };
    let begins = given.over(nova, &Below::Empty(NOWHERE), None).is_some_and(|it| matches!(it.to, To::New(_)));
    let mut lines: Vec<_> = begins.then(|| one("New session".into(), To::New(None))).into_iter().collect();
    lines.extend(all.into_iter().take(LATELY).map(|(_, id, name)| one(name, To::Line(id))));
    if let Some(own) = nova.desk.nova().filter(|it| would(nova, &*given, *it)) {
        lines.push(one("Nova".into(), To::Box(own)));
    }
    lines.push(item(Icon::Search, "Search sessions", move |n: &mut Nova| find::gives(n, Rc::clone(&given))));
    nova.menu(under, GIVE, lines);
}

/// The table is asked for somebody, and not for a place in the window.
const NOWHERE: Box4 = [0.0; 4];

/// Whether this one takes it when it is let go on their row.
pub fn would(nova: &Nova, given: &dyn Taken, thing: ThingId) -> bool {
    given.over(nova, &Below::Line(thing, NOWHERE), None).is_some_and(|it| matches!(it.to, To::Line(_)))
}

/// It is let go there, with no hand from which its chip could come.
pub fn by_keys(nova: &mut Nova, given: &Rc<dyn Taken>, to: To) {
    Rc::clone(given).lands(nova, to, Vec2::ZERO);
}

/// In the menu of what can be given: all who can have it. Nothing for what nobody takes.
pub fn offers(nova: &Nova, given: Option<Rc<dyn Taken>>, under: Under) -> Option<MenuItem> {
    let given = given?;
    let someone = nova.desk.awake().any(|it| would(nova, &*given, it.id));
    let own = || nova.desk.nova().is_some_and(|it| would(nova, &*given, it));
    (someone || own()).then(|| {
        item(Icon::MessageSquare, format!("{GIVE}\u{2026}"), move |n: &mut Nova| {
            chooses(n, Rc::clone(&given), under.clone());
        })
    })
}

/// All that one can do with something that has no other menu.
pub fn only(nova: &mut Nova, given: Option<Rc<dyn Taken>>, opens: MenuItem, under: Under) {
    let gives = offers(nova, given, under.clone());
    nova.menu(under, "More options", [opens].into_iter().chain(gives).collect());
}

/// What stands in the window already, by the keys: a tab, a session, a page.
struct Held(Hold, String);

/// Of what stands in a tab or a pane. Changes, a plan or the Inbox of a session are no things of their own.
pub fn held_view(nova: &Nova, view: View) -> Option<Rc<dyn Taken>> {
    if let View::Thing(it) = view { held(nova, it) } else { None }
}

pub fn held(nova: &Nova, thing: ThingId) -> Option<Rc<dyn Taken>> {
    Some(Rc::new(Held(Hold::Thing(thing), nova.desk.thing(thing)?.name.clone())))
}

impl Held {
    /// Where a new session begins with it from the menu: where it works, whatever is in front. A session sorts itself.
    fn begins(&self, nova: &Nova) -> Option<WorkspaceId> {
        let Hold::Thing(it) = self.0 else { return None };
        let page = nova.desk.thing(it).is_some_and(|it| !matches!(it.kind, Kind::Thread { .. }));
        nova.desk.project_of(it).filter(|project| page && nova.desk.begins_beside(it, Some(*project)))
    }
}

impl Taken for Held {
    fn sign(&self, doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
        top::sign(doc, at, nova, moving::view(nova, self.0).unwrap_or(View::Control), false)
    }

    fn name(&self) -> String {
        self.1.clone()
    }

    fn over(&self, nova: &Nova, at: &Below, was: Option<&Over>) -> Option<Over> {
        // In its own window it is moved there. Here it came out of another one, and opens.
        match at {
            Below::Tabs(r) => {
                Some(is_over(nova, To::Tab, "Open as a tab".into(), *r, "lands gives-light over-row", was))
            }
            Below::Pane(id, x, r) => match in_pane(nova, *id, *x, *r, true)? {
                (Place::Side, _, light) => {
                    let (to, says) = at_side(*id, *x, *r);
                    Some(is_over(nova, to, says, light, "lands gives-light in-pane", was))
                }
                (_, thing, light) => held_over(nova, self.0, &Below::Box(thing?, light), was),
            },
            Below::Empty(r) if *r == NOWHERE && self.begins(nova).is_some() => Some(is_over(
                nova,
                To::New(None),
                "New session with this".into(),
                *r,
                "lands gives-light over-row",
                was,
            )),
            _ => held_over(nova, self.0, at, was),
        }
    }

    fn lands(self: Rc<Self>, nova: &mut Nova, to: To, plate: Vec2) -> bool {
        let Hold::Thing(thing) = self.0 else { return hold_lands(nova, self.0, &to, plate) };
        match to {
            // With no hand no card said who gets it, so it asks before it is shared.
            To::Line(room) | To::Box(room) if plate == Vec2::ZERO && rooms::goes_in(nova, self.0, room).is_some() => {
                let hold = self.0;
                asks(nova, room, self.1.clone(), move |n| shares(n, hold, room));
            }
            To::New(None)
                if plate == Vec2::ZERO
                    && let Some(project) = self.begins(nova) =>
            {
                if let Some((new, began)) = begins_in(nova, Some(project), None) {
                    chips(nova, new, thing, true, began, plate);
                }
            }
            To::Tab => nova.act_then_type(|d| d.go(View::Thing(thing))),
            To::Beside(pane, side) => {
                nova.act_then_type(|d| d.put_down(Hold::Thing(thing), Onto::Pane(pane, side)));
            }
            to => return hold_lands(nova, self.0, &to, plate),
        }
        true
    }
}

/// The sign of its source, by its key. What a session asks has the icon of its provider. `about`: what it is of (`went::about_of`).
pub fn sign(doc: &mut Document, at: NodeId, nova: &Nova, feed: &str, about: &str) -> NodeId {
    if let Some(About::Need(need)) = nova_desk::went::about_of(about)
        && let Some(agent) = crate::control::inbox::asker(nova, At::Need(need))
    {
        return signs::helps(doc, at, agent, signs::Stands::Named);
    }
    if feed.is_empty() {
        return ui!(retain doc, at => <span class="logo"><i:{Icon::Cell}/></span>);
    }
    let of = nova.desk.came().feed(feed);
    let kind = of.map_or(if feed == MAIL { Came::Mail } else { Came::Service }, |it| it.kind);
    came::logo(doc, at, feed, kind, of.map_or("", |it| &it.name))
}

/// How it lies in the box, when there is something to say about that.
pub fn state(nova: &Nova, it: &Letter) -> Option<String> {
    use nova_desk::went::Lies;
    match nova.desk.lies(it) {
        Lies::Here | Lies::Comes => None,
        Lies::Cut => Some("Only the last part".into()),
        Lies::Away(says) => Some(says),
        Lies::Gone => Some("No longer in the Inbox".into()),
    }
}
