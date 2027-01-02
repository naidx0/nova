//! Taking hold of a tab, a pane or a session in the list and putting it down somewhere else. While it is held its name
//! goes with the pointer. In the row of tabs it is a tab, and a gap opens for it; over the panes a light shows where it would
//! land. Whoever can be held says so where it is pressed (`grip`); everything else is here. What is given and moves nowhere
//! (`gives`) is held in the same way, and only where it can go to is another question.

use std::path::PathBuf;
use std::rc::Rc;

use nova_desk::notice::About;
use nova_desk::{Bundle, Hold, Onto, Show, Side, Strip, TabId, View, words};
use nova_model::{Kind, ThingId};
use stencil_kit::drag::{Arm, AutoScroll, Axis, edge_speed, scroll_axis};
use stencil_math::Vec2;
use stencil_ui::top_layer::{InputTrap, LayerTier};
use stencil_ui::{Document, Event, EventKind, Key, NodeId, PointerButton, PointerType, Sheet, TimerId, sheet, ui};

use crate::areas::Area;
use crate::gives::{self, Given};
use crate::glide;
use crate::left::{self, change};
use crate::news::News;
use crate::nova::Nova;
use crate::over::{hand as under, larges};
use crate::press::{drawn_in, hand, soon};
use crate::start::Icon;
use crate::table::Taken;
use crate::top::{self, GAP, HAND, LINE, Slots};

mod sorts;
pub use sorts::{by_key, glides, is_folded, off, unfolds};

pub const SHEET: Sheet = sheet!("moving.css");

/// So far the pointer goes before a press is no press any more.
const FAR: f32 = 5.0;
/// So long a finger rests before it takes hold, in milliseconds: one that goes on at once scrolls.
const RESTS: f64 = 300.0;
/// So near the ends of the list it goes on under a hand, and so far in each picture.
const END: (f32, f32) = (36.0, 14.0);
/// How far below the row a hand still holds it there, so that it does not come and go at the edge.
const STAYS: f32 = 14.0;
/// Where a name is taken that is not as wide as a tab yet, and how wide one is that never stood in the row.
const INSIDE: (f32, f32) = (60.0, 17.0);
const WIDE: f32 = 160.0;
/// So far behind the last tab of a group one lets go beside it, and nearer than the half of that in it.
const BESIDE: f32 = 48.0;
/// So far outside the window a tab is let go beside it, and nearer than that somebody only went over the edge.
const OUT: f32 = 24.0;
/// So far beside the pointer what is given goes with it.
const UNDER: Vec2 = Vec2::new(12.0, 8.0);
/// And so far it stays away from the edges of the window.
const FREE: f32 = 8.0;
/// A closed group opens after so many seconds.
const HALF: f64 = 0.5;
/// Behind every tab there can be.
const FAR_RIGHT: f32 = 100_000.0;

/// x, y, how wide, how high, on the screen.
pub type Box4 = [f32; 4];

/// What it is, asked only when it is really pulled.
type Gets = Rc<dyn Fn(&Nova) -> Option<Rc<dyn Taken>>>;

#[derive(Clone)]
enum Holds {
    /// It gets another place.
    Place(Hold),
    /// It stays where it is, and is given to whoever is under the hand.
    Gives(Gets),
    /// It changes its place among those beside it.
    Sorts(sorts::Sorts),
}

/// What was pressed and may be pulled now.
struct Grip {
    hold: Holds,
    name: String,
    arm: Arm,
    at: (f32, f32),
    /// Where in it the hand is.
    inside: (f32, f32),
    in_row: bool,
    from: Took,
    /// A finger that did not rest yet: until then it scrolls.
    light: Option<TimerId>,
    scroll: AutoScroll,
    /// Something else moves it, and not a press here.
    outside: Option<Outside>,
}

#[derive(Clone)]
enum Outside {
    /// The system, and what they are it says when they are let go.
    Files(Rc<gives::files::Files>),
    /// The hand in this other window of Nova.
    Window(u32),
}

/// What was pressed, by its name when it has one, and where in it the hand was.
#[derive(Clone)]
struct Took {
    node: NodeId,
    id: Option<String>,
    inside: Vec2,
}

impl Took {
    fn new(doc: &mut Document, node: NodeId, at: Vec2) -> Self {
        let r = doc.rect(node).raw();
        Self { node, id: name_of(doc, node), inside: at - Vec2::new(r.x, r.y) }
    }

    /// Where the hand took it, wherever that is by now. Nothing when its line is gone or out of sight.
    fn now(&self, doc: &mut Document) -> Option<(f32, f32)> {
        if !doc.is_attached(self.node) || name_of(doc, self.node) != self.id {
            return None;
        }
        let root = doc.root();
        let (r, all) = (doc.rect(self.node).raw(), doc.rect(root).raw());
        let at = Vec2::new(r.x, r.y) + self.inside;
        let seen = r.w > 0.0 && at.x > all.x && at.y > all.y && at.x < all.x + all.w && at.y < all.y + all.h;
        seen.then_some((at.x, at.y))
    }
}

fn name_of(doc: &Document, node: NodeId) -> Option<String> {
    Some(doc.attr(node, "id")?.text()?.into_owned())
}

/// What is under the pointer.
enum Spot {
    /// The row of tabs: where the left edge of what is held is in it, in points.
    Row(f32),
    Pane(u64, f32, f32, Box4),
    /// The list at the left, and there the line or the head with this name.
    List(String, Box4),
    /// Beside the window. So far right and down of its corner is where the left edge and the top of what is held are.
    Out(f32, f32),
    Nowhere,
}

struct Held {
    hold: Hold,
    name: String,
    /// Where its left edge and its top are: under the hand as it was taken, or in the row.
    at: (f32, f32),
    in_row: bool,
    /// Where the light is, but in the row, where the gap says it.
    lands: Option<(Onto, Option<Box4>)>,
    /// Over somebody who gets it, or a new session begins with it there: it moves nowhere.
    room: Option<gives::Over>,
    /// In a window that has no room for it the list came for this, and goes with it.
    list: bool,
    /// It is outside, where it gets a window of its own.
    out: Option<(f32, f32)>,
    /// Another large window is under the hand and takes it.
    over: Option<u32>,
    /// The tab that was in front before the press brought this one there.
    before: Option<TabId>,
    /// That one is in front again and not drawn yet, so nobody knows what is under the pointer.
    blind: bool,
}

impl Held {
    /// A tab in its row, or a card with these words.
    fn looks(&self) -> (bool, Option<String>) {
        (self.in_row, self.room.as_ref().map(|it| it.says.clone()))
    }
}

#[derive(Default)]
struct Mine(Option<Held>);

/// What is given, while it is in the hand.
struct Offers {
    given: Rc<dyn Taken>,
    /// Where its plate is: beside the hand, and always in the window.
    plate: Vec2,
    over: Option<gives::Over>,
    back: Option<Back>,
    /// In a window that has no room for it the list came for this, and goes with it.
    list: bool,
    /// The hand is over this other window, which shows it and takes it.
    over_there: Option<u32>,
}

impl Offers {
    fn new(given: Rc<dyn Taken>) -> Self {
        Self { given, plate: Vec2::ZERO, over: None, back: None, list: false, over_there: None }
    }
}

/// It was let go over another window, which says whether anybody took it there.
#[derive(Default)]
struct Asks(Option<(Offers, Option<(f32, f32)>)>);

/// It was let go where nobody takes it: it goes back to its line, and is no more from then on.
enum Back {
    Starts,
    Until(f64),
}

#[derive(Default)]
struct Offered(Option<Offers>);

/// What the row of tabs has to know of it.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Row {
    /// This tab is in the hand.
    pub lifted: Option<TabId>,
    /// There is room for it before this one, or behind all.
    pub gap: Option<Option<TabId>>,
    /// There it is in the group of this tab.
    pub joins: Option<TabId>,
}

/// It was let go in the row, with its left edge and its top here.
#[derive(Default)]
pub struct Landed(pub Option<(f32, f32)>);

/// The tab in front, and the one that was there before the last press on a tab.
#[derive(Default)]
struct Front(Option<(TabId, TabId)>);

/// A press brings this tab to the front. Over the talk it goes beside the one that was there before.
pub fn comes(nova: &mut Nova, id: TabId) {
    let was = nova.desk.tab().map(|it| it.id).filter(|was| *was != id);
    nova.my::<Front>().0 = was.map(|was| (id, was));
}

/// The closed heads of the list that opened while something was held over them, by their ids, and the one under the hand now
/// with when it does.
#[derive(Default)]
struct Opened {
    all: Vec<String>,
    waits: Option<(String, f64)>,
}

/// The button went down on something that can be held.
pub fn grip(doc: &mut Document, ev: &Event, hold: Hold, name: &str) {
    takes(doc, ev, ev.current, Holds::Place(hold), name);
}

/// The same on something that is only given: it stays where it is, whatever happens.
pub fn gives(doc: &mut Document, ev: &Event, of: impl Fn(&Nova) -> Vec<About> + 'static) {
    taken(doc, ev, move |nova| Some(Rc::new(Given::new(nova, of(nova))?)));
}

/// And whatever else is given: `table::Taken` says how.
pub fn taken(doc: &mut Document, ev: &Event, what: impl Fn(&Nova) -> Option<Rc<dyn Taken>> + 'static) {
    taken_at(doc, ev, ev.current, what);
}

/// The same where one place hears of the presses on many things: this one is it.
pub fn taken_at(doc: &mut Document, ev: &Event, node: NodeId, what: impl Fn(&Nova) -> Option<Rc<dyn Taken>> + 'static) {
    takes(doc, ev, node, Holds::Gives(Rc::new(what)), "");
}

/// The same on one of several that a person puts in the order they like. Its name stands at it as `data-place`, and `puts`
/// hears it with the name of the one that comes after it now.
pub fn sorts(doc: &mut Document, ev: &Event, puts: fn(&mut Nova, &str, Option<&str>)) {
    if let Some(it) = sorts::Sorts::new(doc, ev.current, puts) {
        takes(doc, ev, ev.current, Holds::Sorts(it), "");
    }
}

/// The same for the heads of a list. What stands under them is folded as long as one of them is in the hand: `folds` hears
/// which, and whoever drew it so says `folded`.
pub fn sorts_heads(doc: &mut Document, ev: &Event, puts: sorts::Puts, folds: sorts::Folds) {
    if let Some(it) = sorts::Sorts::heads(doc, ev.current, puts, folds).filter(|_| ev.button == PointerButton::Primary)
    {
        takes(doc, ev, ev.current, Holds::Sorts(it), "");
    }
}

/// It was let go before anybody saw it folded.
struct Quick;

/// All is folded and has its place.
pub fn folded(doc: &mut Document, list: NodeId) {
    sorts::folded(doc, list);
    over_again(doc);
    if doc.take_state::<Quick>(list).is_some() {
        ends(doc, true);
    }
}

/// Whether anything is.
pub fn is_held(nova: &Nova) -> bool {
    nova.see::<Offered>().0.is_some() || nova.see::<Mine>().0.is_some() || left::holds_head(nova)
}

/// What can get another place and is in the hand now.
pub fn in_hand(nova: &Nova) -> Option<Hold> {
    nova.see::<Mine>().0.as_ref().map(|it| it.hold)
}

fn takes(doc: &mut Document, ev: &Event, node: NodeId, hold: Holds, name: &str) {
    let arm = Arm::new(Vec2::new(ev.x, ev.y), FAR, Axis::Both);
    let tab = doc.closest(ev.target, ".tab").map(|it| doc.rect(it).raw());
    let inside = tab.map_or(INSIDE, |r| (ev.x - r.x, ev.y - r.y));
    let from = Took::new(doc, node, Vec2::new(ev.x, ev.y));
    lets(doc);
    let root = doc.root();
    let light = (ev.pointer.kind == PointerType::Touch).then(|| {
        doc.after_for(root, RESTS, |doc| {
            let root = doc.root();
            let grip = doc.state_mut::<Option<Grip>>(root).and_then(Option::as_mut);
            grip.into_iter().for_each(|it| it.light = None);
        })
    });
    let scroll = AutoScroll::default();
    let grip = Grip {
        hold,
        name: name.into(),
        arm,
        at: (ev.x, ev.y),
        inside,
        in_row: false,
        from,
        light,
        scroll,
        outside: None,
    };
    doc.set_state(root, Some(grip));
}

/// The hand is empty, and nothing waits for it.
fn lets(doc: &mut Document) -> Option<Grip> {
    let root = doc.root();
    let mut grip = doc.state_mut::<Option<Grip>>(root).and_then(Option::take)?;
    grip.scroll.stop(doc);
    grip.light.into_iter().for_each(|it| doc.cancel_timer_for(root, it));
    Some(grip)
}

pub fn listen(doc: &mut Document) {
    let root = doc.root();
    doc.on(root, EventKind::PointerMove, |doc, ev| {
        let root = doc.root();
        let Some(grip) = doc.state_mut::<Option<Grip>>(root).and_then(Option::as_mut) else { return };
        let was = grip.arm.active();
        if !grip.arm.advance(Vec2::new(ev.x, ev.y)) {
            return;
        }
        if grip.light.is_some() {
            lets(doc);
            return;
        }
        grip.at = (ev.x, ev.y);
        let (hold, name, line) = (grip.hold.clone(), grip.name.clone(), grip.from.node);
        if !was {
            doc.deny_click();
            // The line can go while it is held: a session opens in its place, or somebody else has done it.
            if matches!(hold, Holds::Gives(_)) {
                // One of several that are chosen takes all of them along.
                let all =
                    doc.closest(line, ".mail-taken").and_then(|_| doc.query_all_in(root, ".mail-taken .mail-one").ok());
                all.unwrap_or_default().into_iter().chain([line]).for_each(|it| doc.add_class(it, "lifted"));
                doc.set_pointer_capture(root);
            }
            if let Holds::Sorts(it) = &hold {
                doc.set_pointer_capture(root);
                it.begins(doc);
                return over(doc, false);
            }
            soon(doc, move |n| match hold {
                Holds::Sorts(_) => {}
                Holds::Place(hold) => begin(n, hold, name),
                Holds::Gives(of) => {
                    let given = of(n);
                    holds(n, given);
                }
            });
        }
        over(doc, false);
    });
    doc.on(root, EventKind::PointerUp, |doc, _| ends(doc, true));
    doc.on(root, EventKind::LostPointerCapture, |doc, _| ends(doc, false));
    let held = |doc: &Document, root| {
        doc.state::<Option<Grip>>(root).is_some_and(|grip| grip.as_ref().is_some_and(|g| g.arm.active()))
    };
    doc.on_capture_event(root, EventKind::KeyDown, move |doc, ev| {
        if ev.key == Some(Key::Escape) && held(doc, ev.current) {
            crate::press::taken(ev);
            ends(doc, false);
        }
    });
    // The other button takes it back too, and opens no menu.
    doc.on_capture_event(root, EventKind::PointerDown, move |doc, ev| {
        if ev.button == PointerButton::Secondary && held(doc, ev.current) {
            crate::press::taken(ev);
            ends(doc, false);
        }
    });
}

/// Files from outside are over the list, so many. True when somebody there could take them. The system moves them, and no
/// press began here.
pub fn brought(doc: &mut Document, many: usize, at: (f32, f32)) -> bool {
    use gives::Below;
    let there = matches!(
        gives::under(doc, at),
        Some(Below::Line(..) | Below::Group(..) | Below::Empty(_) | Below::Fold(_) | Below::New(_) | Below::Nova(_))
    ) || list_at(doc, at).is_some();
    if !there {
        brought_ends(doc, None);
        return false;
    }
    let root = doc.root();
    if let Some(grip) = doc.state_mut::<Option<Grip>>(root).and_then(Option::as_mut) {
        grip.at = at;
        over(doc, false);
        return true;
    }
    let given = Rc::new(gives::files::Files::outside(many));
    arrives(doc, at, Outside::Files(Rc::clone(&given)), Rc::new(move |_| Some(Rc::clone(&given) as Rc<dyn Taken>)));
    true
}

/// It is in the hand here now, though no press here took it.
fn arrives(doc: &mut Document, at: (f32, f32), outside: Outside, gets: Gets) {
    let root = doc.root();
    let point = Vec2::new(at.0, at.1);
    let mut arm = Arm::new(point, 0.0, Axis::Both);
    arm.advance(point);
    let from = Took::new(doc, root, point);
    let grip = Grip {
        hold: Holds::Gives(Rc::clone(&gets)),
        name: String::new(),
        arm,
        at,
        inside: INSIDE,
        in_row: false,
        from,
        light: None,
        scroll: AutoScroll::default(),
        outside: Some(outside),
    };
    doc.set_state(root, Some(grip));
    soon(doc, move |n| {
        let given = gets(n);
        holds(n, given);
    });
    over(doc, false);
}

/// The hand of another window is over this one, there, with this.
fn visits(doc: &mut Document, from: u32, parcel: gives::Parcel, at: (f32, f32)) {
    crate::pace::moved(doc);
    let root = doc.root();
    match doc.state_mut::<Option<Grip>>(root).and_then(Option::as_mut) {
        Some(grip) if matches!(grip.outside, Some(Outside::Window(it)) if it == from) => {
            grip.at = at;
            over(doc, false);
        }
        // Something is held here already.
        Some(_) => {}
        None => arrives(doc, at, Outside::Window(from), Rc::new(move |n| parcel.clone().opens(n))),
    }
}

/// The hand of that window went on, or let it go here.
fn visit_ends(nova: &mut Nova, from: u32, lands: bool) {
    nova.does_first(move |doc, _| {
        if !visit_over(doc, from, lands) && lands {
            hand(doc, move |_| larges::tells(from, |n| was_let_go(n, false)));
        }
    });
}

/// False when nothing of that window is in the hand here.
fn visit_over(doc: &mut Document, from: u32, lands: bool) -> bool {
    let root = doc.root();
    let is = doc.state::<Option<Grip>>(root).and_then(|it| it.as_ref()?.outside.clone());
    if !matches!(is, Some(Outside::Window(it)) if it == from) {
        return false;
    }
    lets(doc);
    // Behind what the last move said.
    soon(doc, move |n| {
        let taken = n.my::<Offered>().0.take().is_some_and(|mut it| {
            let to = empties(n, &mut it, lands);
            to.is_some_and(|to| it.given.lands(n, to, it.plate))
        });
        if taken {
            n.system(|host| host.window().show(true));
        }
        if lands {
            larges::tells(from, move |n| was_let_go(n, taken));
        }
    });
    true
}

/// This window closes. What it held over another one is not in the hand there any more.
pub fn leaves(nova: &mut Nova) {
    let from = nova.no;
    let given = nova.my::<Offered>().0.as_mut().and_then(|it| it.over_there.take());
    let held = nova.my::<Mine>().0.as_mut().and_then(|it| it.over.take());
    for no in given.into_iter().chain(held) {
        larges::tells(no, guest_leaves);
        larges::tells(no, move |n| visit_ends(n, from, false));
    }
}

/// The other window says whether somebody took it there. When nobody did, it goes back to its line.
fn was_let_go(nova: &mut Nova, taken: bool) {
    let Some((it, line)) = nova.my::<Asks>().0.take() else { return };
    if !taken {
        goes_back(nova, it, line);
    }
}

/// It is over that other window now, or over none. The one it was over before hears that it went.
fn goes_there(nova: &mut Nova, was: Option<u32>, there: Option<(u32, (f32, f32))>, parcel: Option<gives::Parcel>) {
    let from = nova.no;
    if let Some(was) = was.filter(|was| there.is_none_or(|it| it.0 != *was)) {
        larges::tells(was, move |n| visit_ends(n, from, false));
    }
    if let (Some((no, at)), Some(parcel)) = (there, parcel) {
        larges::tells(no, move |n| n.does_first(move |doc, _| visits(doc, from, parcel, at)));
    }
}

/// These are let go. True when they are for the list: for what one read last, whatever stands there now.
pub fn brought_lands(doc: &mut Document, all: Vec<PathBuf>, at: (f32, f32)) -> bool {
    let root = doc.root();
    let files = |it: &Grip| matches!(it.outside, Some(Outside::Files(_)));
    let there = doc.state::<Option<Grip>>(root).is_some_and(|it| it.as_ref().is_some_and(files));
    (there || brought(doc, all.len(), at)) && brought_ends(doc, Some(all))
}

/// They are let go there, or went away again: then nothing is left of them. True when it was here.
pub fn brought_ends(doc: &mut Document, all: Option<Vec<PathBuf>>) -> bool {
    let root = doc.root();
    // A press that holds something of ours hears nothing of files.
    let outside = doc.state::<Option<Grip>>(root).and_then(|it| it.as_ref()?.outside.clone());
    let Some(Outside::Files(given)) = outside else { return false };
    lets(doc);
    let lands = all.is_some();
    given.are(all.unwrap_or_default());
    // Behind what the last move said: it can be quicker than a picture.
    soon(doc, move |n| {
        let Some(mut it) = n.my::<Offered>().0.take() else { return };
        let to = empties(n, &mut it, lands);
        if let Some(to) = to {
            given.lands(n, to, it.plate);
        }
    });
    true
}

/// The window has the keyboard no more, also because the screen was locked: nobody may hear that the button goes up.
pub fn breaks(doc: &mut Document) {
    ends(doc, false);
}

/// It was let go: it stays where the gap or the light is. Or all is as it was before the press.
fn ends(doc: &mut Document, lands: bool) {
    let root = doc.root();
    let Some(grip) = lets(doc) else { return };
    if let Holds::Sorts(it) = &grip.hold {
        let it = it.clone();
        if !grip.arm.active() {
            return;
        }
        if lands && it.waits(doc) {
            doc.set_state(it.among(), Quick);
            return doc.set_state(root, Some(grip));
        }
        return it.ends(doc, lands);
    }
    if grip.arm.active() && matches!(grip.hold, Holds::Gives(_)) {
        let line = grip.from.now(doc).filter(|_| !doc.reduced_motion);
        let all = doc.query_all_in(root, ".lifted").unwrap_or_default();
        all.into_iter().for_each(|it| doc.remove_class(it, "lifted"));
        return hand(doc, move |n| {
            let Some(mut it) = n.my::<Offered>().0.take() else { return };
            let to = empties(n, &mut it, lands);
            if let Some(no) = it.over_there.take() {
                let from = n.no;
                larges::tells(no, move |n| visit_ends(n, from, lands));
                if lands {
                    n.my::<Asks>().0 = Some((it, line));
                    return;
                }
            }
            if to.is_none_or(|to| !Rc::clone(&it.given).lands(n, to, it.plate)) {
                goes_back(n, it, line);
            }
        });
    }
    if grip.arm.active() {
        let line = grip.from.now(doc).filter(|_| !doc.reduced_motion);
        hand(doc, move |n| {
            // Quicker than a picture: it lands when it is known where.
            if lands && n.see::<Mine>().0.as_ref().is_some_and(|it| it.blind) {
                return n.later(move |doc, _| {
                    let root = doc.root();
                    doc.set_state(root, Some(grip));
                    over(doc, true);
                    ends(doc, true);
                });
            }
            let Some(held) = n.my::<Mine>().0.take() else { return };
            under::ends();
            let into = match (&held.room, &held.lands) {
                (Some(over), _) => left::head_of(n, &over.to),
                (None, Some((Onto::Group(group), _))) => {
                    let name = group.and_then(|at| n.desk.group(at)).map(|it| it.name.as_str());
                    Some(left::head_named(name))
                }
                _ => None,
            };
            closes_heads(n, into.filter(|_| lands));
            if held.list {
                left::hides(n);
            }
            let joins = n.see::<Row>().joins;
            row(n, Row::default());
            if let (Some(to), Hold::Tab(id)) = (held.over, held.hold) {
                let (from, before) = (n.no, held.before);
                if lands {
                    let it = home(n, &held.name, held.hold, held.at);
                    n.my::<Asks>().0 = Some((it, line));
                    before.into_iter().for_each(|it| n.act(|d| d.go_tab(it)));
                    return larges::tells(to, move |n| n.does_first(move |doc, _| tab_lands(doc, from, id, to)));
                }
                larges::tells(to, guest_leaves);
                larges::tells(to, move |n| visit_ends(n, from, false));
            }
            if let (Some(to), Hold::Thing(_)) = (held.over, held.hold) {
                let from = n.no;
                larges::tells(to, move |n| visit_ends(n, from, lands));
                if lands {
                    let it = home(n, &held.name, held.hold, held.at);
                    n.my::<Asks>().0 = Some((it, line));
                    return held.before.into_iter().for_each(|it| n.act_then_type(|d| d.go_tab(it)));
                }
            }
            if let (Some(at), Hold::Tab(id)) = (held.out.filter(|_| lands), held.hold) {
                // What was in front before the press is that again in this window.
                held.before.into_iter().for_each(|it| n.act(|d| d.go_tab(it)));
                return larges::part_at(n, id, at);
            }
            if let Some(over) = held.room.filter(|_| lands) {
                let given = gives::hold_lands(n, held.hold, &over.to, Vec2::new(held.at.0, held.at.1));
                if !given {
                    goes_home(n, &held.name, held.hold, held.at, line);
                }
                // One stays where one was before the press, but for where one goes with it.
                if !given || matches!(over.to, gives::To::Line(_)) {
                    held.before.into_iter().for_each(|it| n.act_then_type(|d| d.go_tab(it)));
                }
                return;
            }
            match held.lands.filter(|_| lands) {
                Some((onto, _)) => {
                    // As after a press on a session: what lies there now is what one wants to see.
                    if matches!(onto, Onto::Pane(..)) {
                        left::hides(n);
                    }
                    if held.in_row {
                        n.my::<Landed>().0 = Some(held.at);
                    }
                    n.act_then_type(|d| match (held.hold, onto, joins) {
                        (Hold::Tab(tab), Onto::Strip(before), Some(of)) => d.put_in_bundle(tab, of, before),
                        _ => d.put_down(held.hold, onto),
                    });
                    if let (Hold::Tab(id), Onto::Strip(_)) = (held.hold, onto) {
                        top::moved(n, id);
                    }
                }
                _ => {
                    // In the row its gap has already said where it is.
                    if !held.in_row && !held.blind {
                        goes_home(n, &held.name, held.hold, held.at, line);
                    }
                    held.before.into_iter().for_each(|it| n.act_then_type(|d| d.go_tab(it)));
                }
            }
        });
    }
}

/// What has a place and keeps it, on its way there.
struct Home {
    name: String,
    of: Option<View>,
}

impl Taken for Home {
    fn sign(&self, doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
        top::sign(doc, at, nova, self.of.unwrap_or(View::Control), false)
    }

    fn name(&self) -> String {
        self.name.clone()
    }

    fn over(&self, _: &Nova, _: &gives::Below, _: Option<&gives::Over>) -> Option<gives::Over> {
        None
    }

    fn lands(self: Rc<Self>, _: &mut Nova, _: gives::To, _: Vec2) -> bool {
        false
    }
}

fn goes_home(nova: &mut Nova, name: &str, hold: Hold, at: (f32, f32), line: Option<(f32, f32)>) {
    let it = home(nova, name, hold, at);
    goes_back(nova, it, line);
}

fn home(nova: &Nova, name: &str, hold: Hold, at: (f32, f32)) -> Offers {
    let given = Rc::new(Home { name: name.into(), of: view(nova, hold) });
    Offers { plate: Vec2::new(at.0, at.1), ..Offers::new(given) }
}

/// This is in the hand now, and nothing changes its place under that. Nothing: there is no hand.
fn holds(nova: &mut Nova, given: Option<Rc<dyn Taken>>) {
    if given.is_some() {
        nova.act(|d| d.in_hand(true));
    }
    nova.my::<Offered>().0 = given.map(Offers::new);
}

/// What came for a hand that is empty now goes again. Gives where it lands, if it does.
fn empties(nova: &mut Nova, it: &mut Offers, lands: bool) -> Option<gives::To> {
    nova.act(|d| d.in_hand(false));
    let to = it.over.take().filter(|_| lands).map(|it| it.to);
    let into = to.as_ref().and_then(|to| left::head_of(nova, to));
    closes_heads(nova, into);
    if it.list {
        left::hides(nova);
    }
    to
}

/// To where the hand took it, and there it fades. Without a line, and with less movement, it fades where it is.
fn goes_back(nova: &mut Nova, mut it: Offers, line: Option<(f32, f32)>) {
    let was = it.plate;
    it.plate = line.map_or(was, |(x, y)| Vec2::new(x, y) + UNDER);
    let by = was - it.plate;
    it.back = Some(Back::Starts);
    nova.my::<Offered>().0 = Some(it);
    nova.later(move |doc, _| {
        let plate = drawn_in(doc, doc.root(), ".carried.returns").filter(|_| by != Vec2::ZERO);
        plate.into_iter().for_each(|it| glide::goes(doc, it, by, glide::SLIDES));
    });
}

fn row(nova: &mut Nova, now: Row) {
    if *nova.see::<Row>() != now {
        *nova.my::<Row>() = now;
    }
}

fn begin(nova: &mut Nova, hold: Hold, name: String) {
    let before = match (hold, nova.see::<Front>().0) {
        (Hold::Tab(id), Some((pressed, was))) if pressed == id => Some(was),
        _ => None,
    };
    // What is alone in its tab is that tab.
    let alone = view(nova, hold)
        .filter(|_| !matches!(hold, Hold::Bundle(_)))
        .and_then(|view| nova.desk.tabs().into_iter().find(|it| it.main == view && it.inside.len() < 2));
    let hold = alone
        .filter(|it| nova.desk.tab().is_none_or(|t| t.id != it.id || t.panes().len() == 1))
        .map_or(hold, |it| Hold::Tab(it.id));
    nova.my::<Mine>().0 = Some(Held {
        hold,
        name,
        at: (0.0, 0.0),
        in_row: false,
        lands: None,
        room: None,
        list: false,
        out: None,
        over: None,
        before,
        blind: false,
    });
}

/// What is seen of it.
pub fn view(nova: &Nova, hold: Hold) -> Option<View> {
    match hold {
        Hold::Tab(id) => nova.desk.tabs().iter().find(|t| t.id == id).map(|t| t.main),
        Hold::Pane(id) => nova.desk.tab()?.panes().iter().find(|p| p.id == id).map(|p| p.view),
        Hold::Thing(id) => Some(View::Thing(id)),
        Hold::Bundle(id) => nova.desk.tabs().iter().find(|t| t.id == id).map(|t| t.main),
    }
}

/// The pointer is somewhere else. `drawn`: what came to the front for it is.
fn over(doc: &mut Document, drawn: bool) {
    let root = doc.root();
    // What is under a point is looked up as it was laid out last, and only asking for a place lays it out again.
    let _ = doc.rect(root);
    let Some((at, inside, in_row)) =
        doc.state::<Option<Grip>>(root).and_then(|it| it.as_ref().map(|it| (it.at, it.inside, it.in_row)))
    else {
        return;
    };
    let grip = doc.state::<Option<Grip>>(root).and_then(Option::as_ref);
    if let Some(Grip { hold: Holds::Sorts(it), from, .. }) = grip {
        let (it, inside) = (it.clone(), from.inside);
        if !it.over(doc, Vec2::new(at.0, at.1), inside, |doc| over(doc, false)) {
            ends(doc, false);
        }
        return;
    }
    scrolls(doc, at);
    head(doc, at);
    if doc
        .state::<Option<Grip>>(root)
        .is_some_and(|it| it.as_ref().is_some_and(|it| matches!(it.hold, Holds::Gives(_))))
    {
        let all = doc.rect(root).raw();
        let outside = at.0 < all.x || at.1 < all.y || at.0 > all.x + all.w || at.1 > all.y + all.h;
        let below = gives::under(doc, at).filter(|_| !outside);
        let plate = plate(doc, at);
        let here = |it: &Grip| it.outside.is_none();
        let ours = doc.state::<Option<Grip>>(root).is_some_and(|it| it.as_ref().is_some_and(here));
        // Another window that is under the hand does not wait for the next picture of this one.
        let when: fn(&mut Document, _) = if outside && !drawn { hand } else { soon };
        return when(doc, move |n: &mut Nova| {
            let parcel = n.see::<Offered>().0.as_ref().filter(|_| outside && ours).and_then(|it| it.given.parcel());
            let there = parcel.as_ref().and_then(|_| larges::window_at(n, at));
            if let Some(it) = n.my::<Offered>().0.as_mut() {
                let was = std::mem::replace(&mut it.over_there, there.map(|it| it.0));
                goes_there(n, was, there, parcel);
            }
            let over = n.see::<Offered>().0.as_ref().and_then(|it| it.given.over(n, below.as_ref()?, it.over.as_ref()));
            let Some(it) = n.my::<Offered>().0.as_mut() else { return };
            let says = |over: &Option<gives::Over>| over.as_ref().map(|it| it.says.clone());
            let wider = says(&it.over) != says(&over);
            (it.plate, it.over) = (plate, over);
            // With other words it is as wide as they are, and the hand may not move again.
            if wider {
                n.later(|doc, _| over_again(doc));
            }
        });
    }
    let below = gives::under(doc, at);
    let plate = plate(doc, at);
    // The button that brings the list stands before the row.
    let fold = matches!(below, Some(gives::Below::Fold(_)));
    let spot = if fold { Spot::Nowhere } else { spot(doc, at, inside, in_row) };
    if let Some(grip) = doc.state_mut::<Option<Grip>>(root).and_then(Option::as_mut) {
        grip.in_row = matches!(spot, Spot::Row(_));
    }
    let strip = doc.get_element_by_id("tabs");
    let left = strip.map(|it| doc.rect(it).raw());
    let slots = strip.and_then(|it| doc.state::<Slots>(it)).cloned().unwrap_or_default();
    let all = doc.rect(root).raw();
    let outside = at.0 < all.x || at.1 < all.y || at.0 > all.x + all.w || at.1 > all.y + all.h;
    // Another window that is under the hand does not wait for the next picture of this one.
    let when: fn(&mut Document, _) = if outside { hand } else { soon };
    when(doc, move |n: &mut Nova| {
        let Some(held) = n.my::<Mine>().0.as_mut() else { return };
        let looked = held.looks();
        // Out of the row it is a card beside the hand, so that one sees what is under that.
        let air = if outside { (at.0 - inside.0, at.1 - inside.1) } else { (plate.x, plate.y) };
        let from = std::mem::replace(&mut held.at, air);
        held.in_row = false;
        if held.blind && !drawn {
            return;
        }
        (held.blind, held.out) = (false, None);
        let (hold, before) = (held.hold, held.before);
        let front = n.desk.tab().map(|it| it.id);
        let lifted = if let Hold::Tab(id) = hold { Some(id) } else { None };
        let there = lifted.filter(|_| outside).and_then(|id| larges::under_hand(n, id, at));
        let view = lifted.and_then(|_| view(n, hold));
        let alone = lifted.filter(|_| outside && there.is_none()).and_then(|_| larges::on_screens(n, at));
        // A session of the list has no tab that could go, and opens there.
        let session = |it: ThingId| matches!(n.desk.thing(it).map(|it| &it.kind), Some(Kind::Thread { .. }));
        let gives = if let Hold::Thing(it) = hold { Some(it).filter(|it| outside && session(*it)) } else { None };
        let there = there.or_else(|| gives.and_then(|_| larges::window_at(n, at)));
        // Between two windows it has one of its own.
        match alone.zip(lifted) {
            Some(((x, y), tab)) => under::lies(n, tab, (x - inside.0, y - inside.1)),
            None => under::rests(),
        }
        let own = n.no;
        let Some(held) = n.my::<Mine>().0.as_mut() else { return };
        let (was, name) = (std::mem::replace(&mut held.over, there.map(|it| it.0)), held.name.clone());
        if there.is_some() {
            (held.lands, held.room) = (None, None);
        }
        let changed = held.over != was;
        if matches!(hold, Hold::Thing(_)) {
            let is_there = there.is_some();
            goes_there(n, was, there, gives.map(gives::Parcel::Session));
            if is_there {
                return;
            }
        } else {
            was.filter(|_| changed).into_iter().for_each(|no| {
                larges::tells(no, guest_leaves);
                larges::tells(no, move |n| visit_ends(n, own, false));
            });
        }
        if let (Some((no, at)), Some(View::Thing(thing) | View::New(thing))) = (there, view) {
            row(n, Row { lifted, ..Row::default() });
            let (from, known) = (n.no, matches!(view, Some(View::Thing(_))));
            return larges::tells(no, move |n| {
                n.does_first(move |doc, _| {
                    // Who stands there under the hand gets it, as in its own window. Everywhere else its tab goes there.
                    if known && gives_there(doc, thing, at) {
                        guest_ends(doc);
                        return visits(doc, from, gives::Parcel::Session(thing), at);
                    }
                    visit_over(doc, from, false);
                    guest(doc, thing, name, at, inside);
                })
            });
        }
        if let Spot::Row(x) = spot {
            // It is itself again, with all that goes on in it.
            lifted.filter(|id| front != Some(*id)).into_iter().for_each(|id| n.act(|d| d.go_tab(id)));
            let (before, joins) = place(n, hold, &slots, x);
            row(n, Row { lifted, gap: Some(before), joins });
            let all = slots.tabs.iter().map(|it| it.1).chain(slots.heads.iter().map(|it| it.1));
            let (part, all) = (n.larger(), all.map(|wide| wide + GAP).sum::<f32>());
            if let (Some(held), Some(r)) = (n.my::<Mine>().0.as_mut(), left) {
                // It goes no further than the row does.
                let x = x.clamp(-8.0, all.max(8.0)) * part + r.x;
                (held.at, held.in_row, held.room, held.lands) =
                    ((x, r.y), true, None, Some((Onto::Strip(before), None)));
            }
            return;
        }
        if let (Spot::Out(x, y), Hold::Tab(id)) = (&spot, hold) {
            let out = larges::can_part(n, id).then_some((*x, *y));
            row(n, Row { lifted, ..Row::default() });
            if let Some(held) = n.my::<Mine>().0.as_mut() {
                (held.out, held.lands, held.room) = (out, None, None);
            }
            return;
        }
        // The one that was in front before comes back, and what is held goes beside that.
        let back = before.filter(|it| matches!(spot, Spot::Pane(..)) && front != Some(*it));
        let lands = lands(n, &spot)
            .filter(|(onto, _)| back.is_none() && !same(n, hold, *onto))
            .map(|(onto, r)| (onto, in_side(n, &spot, hold, onto).unwrap_or(r)));
        let was = n.see::<Mine>().0.as_ref().and_then(|it| it.room.as_ref());
        let room = below.as_ref().filter(|_| back.is_none()).and_then(|it| gives::held_over(n, hold, it, was));
        row(n, Row { lifted, ..Row::default() });
        if let Some(held) = n.my::<Mine>().0.as_mut() {
            held.lands = lands.filter(|_| room.is_none()).map(|(onto, r)| (onto, Some(r)));
            (held.room, held.blind) = (room, back.is_some());
            // With other words it is as wide as they are, and the hand may not move again.
            let now = held.looks();
            if looked != now {
                n.later(move |doc, _| {
                    if looked.0 {
                        lifts(doc, Vec2::new(from.0, from.1));
                    }
                    over_again(doc);
                });
            }
        }
        if let Some(before) = back {
            n.act(|d| d.go_tab(before));
            n.later(|doc, _| over(doc, true));
        }
    });
}

/// Beside the hand, and always in the window.
fn plate(doc: &mut Document, at: (f32, f32)) -> Vec2 {
    let root = doc.root();
    let (all, held) = (doc.viewport, drawn_in(doc, root, ".carried.gives").map(|it| doc.rect(it).raw()));
    let (wide, high) = held.map_or((0.0, 0.0), |it| (it.w, it.h));
    let inside = |at: f32, all: f32, held: f32| at.min(all - held - FREE).max(0.0);
    Vec2::new(inside(at.0 + UNDER.x, all.w, wide), inside(at.1 + UNDER.y, all.h, high))
}

/// Before each picture. Gives when what is held still over a session or a closed head opens that, or what goes back is there.
pub fn turn(nova: &mut Nova) -> Option<f64> {
    let head = opens_head(nova);
    [head, turns(nova)].into_iter().flatten().reduce(f64::min)
}

fn turns(nova: &mut Nova) -> Option<f64> {
    if let Some(it) = nova.see::<Mine>().0.as_ref() {
        let (over, hold) = (it.room.clone()?, it.hold);
        // It is gone since the hand came there, and its place with it.
        if matches!(&over.to, gives::To::Place(id) if id == left::NEW) && !left::can_begin(nova, Some(hold)) {
            nova.my::<Mine>().0.as_mut()?.room = None;
            nova.later(|doc, _| over_again(doc));
            return None;
        }
        if let Err(at) = gives::opens(nova, &over, true) {
            return Some(at).filter(|at| *at < f64::MAX);
        }
        let front = nova.desk.tab().map(|it| it.id);
        if let Some(it) = nova.my::<Mine>().0.as_mut() {
            it.room = None;
            match over.to {
                gives::To::List => it.list = true,
                // That one is in front now, so what is held goes beside it.
                _ => it.before = front,
            }
        }
        nova.later(|doc, _| over_again(doc));
        return None;
    }
    let it = nova.see::<Offered>().0.as_ref()?;
    match it.back {
        Some(Back::Starts) => {
            let until = nova.clock + glide::SLIDES / 1000.0;
            nova.quiet::<Offered>().0.as_mut()?.back = Some(Back::Until(until));
            return Some(until);
        }
        Some(Back::Until(at)) if nova.clock < at => return Some(at),
        Some(Back::Until(_)) => {
            nova.my::<Offered>().0 = None;
            return None;
        }
        None => {}
    }
    let over = it.over.clone()?;
    match gives::opens(nova, &over, false) {
        Err(at) => return Some(at).filter(|at| *at < f64::MAX),
        Ok(()) => {}
    }
    if let Some(it) = nova.my::<Offered>().0.as_mut() {
        it.over = None;
        it.list |= matches!(over.to, gives::To::List);
    }
    // The hand did not move, and something else is under it now.
    nova.later(|doc, _| over_again(doc));
    None
}

/// The tab was in the row, there, and is a card now: it comes out of there.
fn lifts(doc: &mut Document, from: Vec2) {
    let root = doc.root();
    let Some(it) = drawn_in(doc, root, ".carried.gives").filter(|_| !doc.reduced_motion) else { return };
    let r = doc.rect(it).raw();
    glide::goes(doc, it, from - Vec2::new(r.x, r.y), glide::SLIDES);
}

/// The list this is over.
fn list_at(doc: &mut Document, (x, y): (f32, f32)) -> Option<(NodeId, Box4)> {
    let all = doc.query_all(".left .list").unwrap_or_default();
    all.into_iter().find_map(|it| {
        let r = doc.rect(it).raw();
        (x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h).then_some((it, [r.x, r.y, r.w, r.h]))
    })
}

/// Near its ends the list goes on, the quicker the nearer, so that what is out of sight comes into it.
fn scrolls(doc: &mut Document, at: (f32, f32)) {
    let root = doc.root();
    let speed = list_at(doc, at).map_or(0.0, |(_, [_, top, _, high])| {
        let part = doc.current_zoom(root);
        edge_speed(at.1, top, high, part, END.0, END.1)
    });
    let Some(mut scroll) = doc.state::<Option<Grip>>(root).and_then(|it| Some(it.as_ref()?.scroll)) else { return };
    scroll.update(doc, root, speed, goes_on);
    if let Some(grip) = doc.state_mut::<Option<Grip>>(root).and_then(Option::as_mut) {
        grip.scroll = scroll;
    }
}

/// Another line is under the hand, which did not move.
fn goes_on(doc: &mut Document) {
    let root = doc.root();
    let Some(grip) = doc.state_mut::<Option<Grip>>(root).and_then(Option::as_mut) else { return };
    let (speed, at) = (grip.scroll.tick(), grip.at);
    if let Some((list, _)) = list_at(doc, at)
        && scroll_axis(doc, list, speed, Axis::Vertical)
    {
        // The line that comes next is drawn with the next picture, and until then one reads what one read.
        if gives::under(doc, at).is_some() {
            over(doc, true);
        } else {
            scrolls(doc, at);
            soon(doc, |n| n.later(|doc, _| over_again(doc)));
        }
    }
}

/// Whether a head is under the hand that hides who is in it.
fn head(doc: &mut Document, at: (f32, f32)) {
    let hit = doc.hit_test(at.0, at.1);
    let head = hit.and_then(|it| doc.closest(it, ".left .head:not(.empty)"));
    let head = head.and_then(|it| name_of(doc, it)).filter(|it| left::can_fold(it));
    soon(doc, move |n| {
        let was = n.see::<Opened>().waits.as_ref();
        let head = head.filter(|it| !left::is_open(n, it));
        if is_held(n) && was.map(|it| &it.0) != head.as_ref() {
            let at = n.clock + HALF;
            n.quiet::<Opened>().waits = head.map(|it| (it, at));
        }
    });
}

/// Held still over a closed head it opens. Gives when.
fn opens_head(nova: &mut Nova) -> Option<f64> {
    let at = nova.see::<Opened>().waits.as_ref()?.1;
    if nova.clock < at {
        return Some(at);
    }
    let opened = nova.quiet::<Opened>();
    let (head, _) = opened.waits.take()?;
    if left::is_open(nova, &head) {
        return None;
    }
    nova.quiet::<Opened>().all.push(head.clone());
    left::folds(nova, &head);
    nova.later(|doc, _| over_again(doc));
    None
}

/// The hand is empty. What opened for it closes again, but for the one in which that is now what it held.
fn closes_heads(nova: &mut Nova, into: Option<String>) {
    let opened = std::mem::take(nova.quiet::<Opened>());
    for head in opened.all.into_iter().filter(|it| !into.as_ref().is_some_and(|into| left::shows_in(it, into))) {
        // Somebody else can have closed it meanwhile.
        if !left::is_open(nova, &head) {
            continue;
        }
        left::folds(nova, &head);
    }
}

fn over_again(doc: &mut Document) {
    over(doc, true);
}

/// The hand did not move, but what is under it did.
fn stands_still(doc: &mut Document, nova: &Nova) {
    let Some(over) = nova.see::<Offered>().0.as_ref().and_then(|it| it.over.as_ref()) else { return };
    let light = gives::light(doc, over).unwrap_or_default();
    if light != over.light {
        let to = over.to.clone();
        soon(doc, move |n| {
            let over = n.my::<Offered>().0.as_mut().and_then(|it| it.over.as_mut());
            over.into_iter().filter(|it| it.to == to).for_each(|it| it.light = light);
        });
    }
}

/// What is held in another window is over this one, which gets no word of the pointer itself: a gap opens in its row, where
/// the hand is or behind all.
fn guest(doc: &mut Document, thing: ThingId, name: String, at: (f32, f32), inside: (f32, f32)) {
    crate::pace::moved(doc);
    let root = doc.root();
    let _ = doc.rect(root);
    let plate = plate(doc, at);
    let in_row = if let Spot::Row(x) = spot(doc, at, inside, false) { Some(x) } else { None };
    let strip = doc.get_element_by_id("tabs");
    let left = strip.map(|it| doc.rect(it).raw());
    let slots = strip.and_then(|it| doc.state::<Slots>(it)).cloned().unwrap_or_default();
    soon(doc, move |n| {
        let hold = Hold::Thing(thing);
        let gap = place(n, hold, &slots, in_row.unwrap_or(FAR_RIGHT)).0;
        row(n, Row { lifted: None, gap: Some(gap), joins: None });
        let part = n.larger();
        let at = match (in_row, left) {
            (Some(x), Some(r)) => (x.max(-8.0) * part + r.x, r.y),
            _ => (plate.x, plate.y),
        };
        n.my::<Mine>().0 = Some(Held {
            hold,
            name,
            at,
            in_row: in_row.is_some(),
            lands: None,
            room: None,
            list: false,
            out: None,
            over: None,
            before: None,
            blind: false,
        });
    });
}

fn guest_leaves(nova: &mut Nova) {
    nova.does_first(|doc, _| guest_ends(doc));
}

fn guest_ends(doc: &mut Document) {
    soon(doc, |n| {
        if n.my::<Mine>().0.take().is_some() {
            row(n, Row::default());
        }
    });
}

/// Another session is under the hand there, in the list or by its box.
fn gives_there(doc: &mut Document, thing: ThingId, at: (f32, f32)) -> bool {
    match gives::under(doc, at) {
        Some(gives::Below::Line(it, _) | gives::Below::Box(it, _)) => it != thing,
        Some(gives::Below::Nova(_)) => true,
        _ => false,
    }
}

/// A tab of that window was let go over this one. Whoever is under the hand gets it, or else the tab itself goes here.
fn tab_lands(doc: &mut Document, from: u32, id: TabId, to: u32) {
    if visit_over(doc, from, true) {
        return;
    }
    hand(doc, move |_| {
        larges::tells(from, move |n| {
            was_let_go(n, true);
            larges::goes_over(n, id, to);
            larges::tells(to, |n| n.does_first(|doc, _| soon(doc, guest_lands)));
        })
    });
}

fn guest_lands(nova: &mut Nova) {
    let (held, before) = (nova.my::<Mine>().0.take(), nova.see::<Row>().gap.flatten());
    row(nova, Row::default());
    if let Some(held) = held.filter(|it| it.in_row) {
        nova.my::<Landed>().0 = Some(held.at);
    }
    larges::comes_over(nova, before);
}

/// Before which tab it stands, and in whose group: where its left edge is the nearest to such a place. Sessions and pages
/// keep their sides. A tab that is let go at the edge of a group is in it: over its head, or over its last tab and close
/// behind that. One that was beside it and hardly moved stays beside it.
fn place(nova: &Nova, hold: Hold, slots: &Slots, x: f32) -> (Option<TabId>, Option<TabId>) {
    let tabs = nova.desk.tabs();
    let side = |it: Option<View>| it.map_or(Strip::Agent, |it| nova.desk.strip(it));
    let page = side(view(nova, hold)) == Strip::Browser;
    let own = if let Hold::Bundle(id) | Hold::Tab(id) = hold { nova.desk.bundle_in(id) } else { None };
    let whole = matches!(hold, Hold::Bundle(_));
    let goes = |id| hold == Hold::Tab(id) || whole && own.is_some() && nova.desk.bundle_in(id) == own;
    let was = tabs.iter().take_while(|it| !goes(it.id)).last().map(|it| it.id);
    let others: Vec<_> = tabs.iter().filter(|it| !goes(it.id)).collect();
    let joins = page && matches!(hold, Hold::Tab(_));
    let alone = own.is_some() && others.iter().all(|it| nova.desk.bundle_in(it.id) != own);
    let (mut at, mut best) = (0.0, (f32::MAX, None, None));
    for n in 0..=others.len() {
        let (last, next) = (n.checked_sub(1).map(|n| others[n]), others.get(n));
        let first_page = next.is_none_or(|it| it.strip == Strip::Browser);
        if last.is_some_and(|it| it.strip == Strip::Agent) && first_page && page {
            at += LINE;
        }
        // The head of a group that is in the hand whole stays where it was until that is let go.
        if last.map(|it| it.id) == was && alone {
            at += slots.heads.iter().find(|head| Some(&head.0) == own.as_ref()).map_or(0.0, |it| it.1 + GAP);
        }
        let may = if page { first_page } else { last.is_none_or(|it| it.strip == Strip::Agent) };
        let mut takes = |place: f32, of: Option<TabId>| {
            if may && (place - x).abs() < best.0 {
                best = ((place - x).abs(), next.map(|it| it.id), of);
            }
        };
        let group = |id: Option<TabId>| id.and_then(|id| nova.desk.bundle_in(id));
        let (left, right) = (group(last.map(|it| it.id)), group(next.map(|it| it.id)));
        let opens = |it: &Option<Bundle>| joins && it.as_ref().is_some_and(|it| !nova.desk.is_folded(it));
        let head =
            right.as_ref().filter(|_| left != right).and_then(|it| slots.heads.iter().find(|head| head.0 == *it));
        let head = head.map_or(0.0, |it| it.1 + GAP);
        if left.is_some() && left == right {
            // Between two that do not show there is no place.
            if opens(&left) || !joins {
                takes(at, last.map(|it| it.id).filter(|_| joins));
            }
        } else if opens(&left) {
            let beside = if head > 0.0 { head / 2.0 } else { BESIDE };
            let stood = last.map(|it| it.id) == was && own != left;
            let (into, out) = if stood { (at - BESIDE / 2.0, at) } else { (at, at + beside) };
            takes(into, last.map(|it| it.id));
            takes(out, None);
        } else {
            takes(at, None);
        }
        at += head;
        if left != right && opens(&right) {
            takes(at, next.map(|it| it.id));
        }
        let Some(wide) = next.and_then(|it| slots.tabs.iter().find(|slot| slot.0 == it.id)) else { continue };
        at += wide.1 + GAP;
    }
    (best.1, best.2)
}

fn spot(doc: &mut Document, (x, y): (f32, f32), inside: (f32, f32), in_row: bool) -> Spot {
    let root = doc.root();
    let all = doc.rect(root).raw();
    if x < all.x - OUT || y < all.y - OUT || x > all.x + all.w + OUT || y > all.y + all.h + OUT {
        return Spot::Out(x - inside.0, y - inside.1);
    }
    if let Some(strip) = doc.get_element_by_id("tabs") {
        let (r, part) = (doc.rect(strip).raw(), doc.current_zoom(strip));
        if y < r.y + r.h + 6.0 * part + if in_row { STAYS * part } else { 0.0 } && (in_row || x > r.x - inside.0) {
            return Spot::Row((x - inside.0 - r.x) / part);
        }
    }
    let Some(hit) = doc.hit_test(x, y) else { return Spot::Nowhere };
    let named = |doc: &Document, of: &str| {
        let node = doc.closest(hit, of)?;
        Some((node, doc.attr(node, "id")?.text()?.to_string()))
    };
    let on = |doc: &mut Document, node: NodeId| {
        let r = doc.rect(node).raw();
        [r.x, r.y, r.w, r.h]
    };
    let number = |id: &str, before: &str| id.strip_prefix(before)?.parse().ok();
    if let Some((node, id)) = named(doc, ".pane") {
        let r = on(doc, node);
        let (x, y) = ((x - r[0]) / r[2].max(1.0), (y - r[1]) / r[3].max(1.0));
        return number(&id, "pane-").map_or(Spot::Nowhere, |id| Spot::Pane(id, x, y, r));
    }
    let Some(list) = doc.closest(hit, ".list") else { return Spot::Nowhere };
    // Also over "1 needs you", which stands in that head beside the name.
    if let Some(head) = doc.closest(hit, ".group-head") {
        let id = drawn_in(doc, head, ".group").and_then(|it| Some(doc.attr(it, "id")?.text()?.to_string()));
        return Spot::List(id.unwrap_or_default(), on(doc, head));
    }
    let line = doc.closest(hit, ".line").and_then(|it| drawn_in(doc, it, ".what"));
    let id = line.and_then(|it| Some(doc.attr(it, "id")?.text()?.to_string()));
    Spot::List(id.unwrap_or_default(), on(doc, list))
}

/// Where that is for the desk, and where the light is then.
fn lands(nova: &Nova, spot: &Spot) -> Option<(Onto, Box4)> {
    match spot {
        Spot::Pane(id, x, y, [left, top, w, h]) => {
            let sides = [(*x, Side::Left), (1.0 - x, Side::Right), (*y, Side::Up), (1.0 - y, Side::Down)];
            let side = sides.into_iter().min_by(|a, b| a.0.total_cmp(&b.0))?.1;
            let (left, top, w, h) = match side {
                Side::Left => (*left, *top, w / 2.0, *h),
                Side::Right => (left + w / 2.0, *top, w / 2.0, *h),
                Side::Up => (*left, *top, *w, h / 2.0),
                Side::Down => (*left, top + h / 2.0, *w, h / 2.0),
            };
            Some((Onto::Pane(*id, side), [left, top, w, h]))
        }
        Spot::List(id, r) => {
            let group = match id.split_once('-') {
                Some(("group", name)) => (0..).map_while(|at| nova.desk.group(at)).position(|it| it.name == name),
                Some((_, session)) => session.parse().ok().and_then(|id| nova.desk.group_of(id)),
                None => None,
            };
            // Who helps a session that cannot be seen now stands there by itself, and nothing else does.
            let takes = group.and_then(|at| nova.desk.group(at)).is_none_or(|it| !it.helpers);
            takes.then_some((Onto::Group(group), *r))
        }
        Spot::Row(_) | Spot::Out(..) | Spot::Nowhere => None,
    }
}

/// A page or a terminal that goes into the side of a session: the light is where that is, whatever edge is near.
fn in_side(nova: &Nova, spot: &Spot, hold: Hold, onto: Onto) -> Option<Box4> {
    let (Spot::Pane(id, _, _, all @ [left, top, w, h]), Some(_)) = (spot, nova.desk.into_side(hold, onto)) else {
        return None;
    };
    let is_side = nova.desk.tab().is_some_and(|t| !t.tools(*id).is_empty());
    Some(if is_side { *all } else { [left + w * 0.54, *top, w * 0.46, *h] })
}

/// Whether it would stand where it stands already.
fn same(nova: &Nova, held: Hold, onto: Onto) -> bool {
    let (d, thing) = (&nova.desk, |held| match held {
        Hold::Thing(id) => Some(id),
        Hold::Tab(id) => nova.desk.tabs().iter().find(|t| t.id == id)?.main.thing(),
        Hold::Pane(_) | Hold::Bundle(_) => None,
    });
    match (held, onto) {
        // A group stays in the row.
        (Hold::Bundle(_), _) => true,
        // The command centre is no pane of a tab.
        (_, Onto::Pane(..)) if d.tab().is_none() => true,
        (Hold::Tab(id), Onto::Pane(..)) => d.tab().is_some_and(|t| t.id == id),
        (Hold::Pane(id), Onto::Pane(to, _)) => id == to,
        (Hold::Thing(id), Onto::Pane(to, _)) => d.tab().is_some_and(|t| t.pane_of(View::Thing(id)) == Some(to)),
        // A pane, a page and a terminal are in no group.
        (held, Onto::Group(to)) => thing(held).is_none_or(|id| !change::is_listed(nova, id) || d.group_of(id) == to),
        _ => false,
    }
}

/// What goes with the pointer, and the light.
pub struct Moving {
    at: NodeId,
    /// So wide it was in the row last.
    wide: f32,
    held: Option<NodeId>,
}

impl Moving {
    pub fn new(at: NodeId) -> Self {
        Self { at, wide: WIDE, held: None }
    }
}

impl Area for Moving {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        // A note that comes meanwhile goes under it, too.
        if let Some(it) = self.held.filter(|_| news.any(|show| matches!(show, Show::Note(_)))) {
            doc.hide_top_layer(it);
            doc.show_top_layer(it, LayerTier::Tooltip, InputTrap::None);
        }
        // The hand holds still, and what is under it went or came.
        let stands = |show: &Show| matches!(show, Show::List | Show::Tabs | Show::Computers);
        if nova.see::<Offered>().0.as_ref().is_some_and(|it| it.back.is_none()) && news.any(stands) {
            soon(doc, |n| n.later(stands_still));
        }
        if !news.own::<Mine>() && !news.own::<Offered>() {
            return;
        }
        let part = nova.larger();
        let place = |all: Box4| {
            let [x, y, w, h] = all.map(|it| it / part);
            format!("transform: translate({x}px, {y}px); width: {w}px; height: {h}px")
        };
        let held = nova.see::<Mine>().0.as_ref();
        // While another window has it under the hand, that one shows it.
        let offers = nova.see::<Offered>().0.as_ref().filter(|it| it.over_there.is_none());
        let over = offers.and_then(|it| it.over.as_ref());
        // Over the box of a talk that says it, and over the list the hand.
        let room = held.and_then(|it| it.room.as_ref());
        let in_box = |it: &&gives::Over| matches!(it.to, gives::To::Box(_));
        let (into, onto) = (room.filter(in_box), room.filter(|it| !in_box(it)));
        let joins = nova.see::<Row>().joins.and_then(|it| nova.desk.bundle_in(it));
        // Where a gap is for it, it is as wide as that.
        let slots = doc.get_element_by_id("tabs").and_then(|it| doc.state::<Slots>(it));
        let gap = slots.and_then(|it| it.tabs.iter().find(|slot| slot.0 == HAND)).map(|it| it.1);
        self.wide = if held.is_some() { gap.unwrap_or(self.wide) } else { WIDE };
        let wide = self.wide;
        let light = held.and_then(|it| it.lands).and_then(|(onto, r)| Some((onto, r?)));
        let node = ui!(retain doc, self.at =>
            <div class="carries" aria-hidden="true">
                if let Some((onto, r)) = light {
                    <div class="lands" class:in-pane={matches!(onto, Onto::Pane(..))} style={place(r)}></div>
                }
                if let Some(it) = into { <div class={it.like} style={place(it.light)}>{&it.says}</div> }
                if let Some(it) = over.or(onto).filter(|it| it.to != gives::To::No) { <div class={it.like} style={place(it.light)}></div> }
                if let Some(it) = offers {
                    <div id="in-hand" class="carried gives glass" class:pile={it.given.many() > 1} class:returns={it.back.is_some()} style={format!("transform: translate({}px, {}px)", it.plate.x / part, it.plate.y / part)}>
                        <span class="sign">{|doc: &mut Document, at| it.given.sign(doc, at, nova)}</span>
                        <span class="gives-what"><span class="fades">{it.given.name()}</span><span class="gives-to fades">{over.map_or("", |it| &it.says)}</span></span>
                    </div>
                }
                if let Some(it) = held {
                    <div class="carried" class:glass={!it.in_row} class:in-row={it.in_row} class:gives={!it.in_row} style={if !it.in_row { beside(it.at, part) } else { carried(it.at, wide, part) }}>
                        <span class="sign">{|doc: &mut Document, at| match (it.hold, view(nova, it.hold)) {
                            // What is in the hand is the tab, with how it stands.
                            (Hold::Tab(id), _) if let Some(tab) = nova.desk.tabs().iter().find(|tab| tab.id == id) => top::picture(doc, at, nova, tab),
                            (_, view) => top::sign(doc, at, nova, view.unwrap_or(View::Control), false),
                        }}</span>
                        if it.in_row {
                            <span class="grows fades">{&it.name}</span>
                        } else {
                            <span class="grows gives-what"><span class="fades">{&it.name}</span><span class="gives-to fades">{onto.map_or_else(|| it.lands.map_or(String::new(), |it| goes_to(nova, it.0)), |it| it.says.clone())}</span></span>
                        }
                        if let Some(group) = joins.as_ref() { <i class="bundle-hue" style:--hue={&*top::bundles::hue(group)}></i> }
                        if it.in_row { <span class="cross"><i:x/></span> }
                    </div>
                }
            </div>
        );
        // The light too lies over a list that came for the hand, and under what that holds.
        let had = self.held.take().is_some();
        self.held = drawn_in(doc, node, ".carried").map(|_| node);
        match self.held {
            Some(it) => doc.show_top_layer(it, LayerTier::Tooltip, InputTrap::None),
            None if had => doc.hide_top_layer(node),
            None => {}
        }
        let all = doc.root();
        doc.toggle_class(all, "hand-full", offers.is_some_and(|it| it.back.is_none()) || held.is_some());
    }
}

/// What happens to it when it is let go now.
fn goes_to(nova: &Nova, onto: Onto) -> String {
    match onto {
        Onto::Pane(_, Side::Left | Side::Right) => "Open beside".into(),
        Onto::Pane(_, Side::Up) => "Open above".into(),
        Onto::Pane(_, Side::Down) => "Open below".into(),
        Onto::Group(group) => {
            format!("Move to {}", group.and_then(|at| nova.desk.group(at)).map_or(words::DEFAULT, |it| &it.name))
        }
        Onto::Tab(_) => "Add to this tab".into(),
        Onto::Strip(_) => String::new(),
    }
}

fn beside((x, y): (f32, f32), part: f32) -> String {
    format!("transform: translate({}px, {}px)", x / part, y / part)
}

fn carried((x, y): (f32, f32), wide: f32, part: f32) -> String {
    format!(
        "transform: translate({}px, {}px); width: {wide}px; padding-left: {}px",
        x / part,
        y / part,
        (wide * 0.26).min(12.0)
    )
}
