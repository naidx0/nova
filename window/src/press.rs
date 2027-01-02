//! The one way back. A view never changes anything: it hands over what a press means, and that is done with the whole of
//! Nova in hand before the next key or press is heard, so that nobody can type faster than the window follows.

use std::marker::PhantomData;
use std::panic::Location;
use std::rc::Rc;

use stencil_kit::{MenuChild, MenuItem};
use stencil_ui::css::Property;
use stencil_ui::input::FieldIdentity;
use stencil_ui::{Atom, Document, Event, EventKind, InputEvent, Key, NodeId, PointerButton, PointerType};

use crate::float::by;
use crate::nova::Nova;
use crate::signs::boxed::{Of, sign_of};
use crate::start::Icon;
use crate::talk::links;

pub type Job = Box<dyn FnOnce(&mut Nova)>;

#[derive(Default)]
struct Waiting {
    jobs: Vec<Job>,
    /// One of them does not wait for the next picture.
    now: bool,
}

/// What a press means. The kit carries it up from where it was pressed.
#[derive(Clone)]
pub struct Press {
    does: Rc<dyn Fn(&mut Nova)>,
    /// It leads to something that can have a tab of its own.
    opens: bool,
    /// Where it leads with these keys, when that has a place of its own elsewhere. False: it has none.
    there: Option<Rc<dyn Fn(&mut Nova) -> bool>>,
}

/// For `on:click` and the like: `on:click={press(move |n| n.act(|d| d.go_tab(id)))}`.
#[track_caller]
pub fn press(does: impl Fn(&mut Nova) + 'static) -> Press {
    let at = Location::caller();
    let does = Rc::new(move |nova: &mut Nova| {
        said(at);
        does(nova);
    });
    Press { does, opens: false, there: None }
}

/// For what opens something. With Cmd, or Ctrl on Windows, and with the middle button it opens in a tab behind this one,
/// and with Shift in front. A test finds every opening that is said with `press`.
#[track_caller]
pub fn opens(does: impl Fn(&mut Nova) + 'static) -> Press {
    Press { opens: true, ..press(does) }
}

/// The same from the middle of a handler of `on:click`.
#[track_caller]
pub fn open(doc: &mut Document, job: impl FnOnce(&mut Nova) + 'static) {
    let apart = doc.state::<Held>(doc.root()).and_then(|it| it.apart);
    said(Location::caller());
    wait(doc, Box::new(move |nova| in_a_tab(nova, apart, job)), true);
}

/// A file name can also be a fold. Only a request for a tab takes precedence over the fold.
pub fn wants_tab(doc: &Document) -> bool {
    doc.state::<Held>(doc.root()).is_some_and(|it| it.apart.is_some())
}

pub fn in_a_tab(nova: &mut Nova, apart: Option<bool>, does: impl FnOnce(&mut Nova)) {
    let Some(front) = apart else { return does(nova) };
    let stands = nova.act(|d| d.opens_in_a_tab(front));
    does(nova);
    nova.act(|d| d.opened_in_a_tab(stands));
    if !front && nova.desk.over() == nova_desk::Over::Nothing {
        nova.focus_box();
    }
}

/// What was held with the last press.
struct Held {
    /// A tab of its own, and whether it is in front.
    apart: Option<bool>,
    middle: bool,
}

/// Which line of ours was pressed, for `tests/quick.py`: so none is left out there.
fn said(at: &Location) {
    if cfg!(feature = "harness") {
        println!("pressed {at}");
    }
}

impl Press {
    /// Together with something else that the same press does.
    pub fn does(&self, nova: &mut Nova) {
        (self.does)(nova);
    }

    /// The same press, and before it this.
    #[track_caller]
    pub fn after(self, first: impl Fn(&mut Nova) + 'static) -> Self {
        Self {
            opens: self.opens,
            there: self.there.clone(),
            ..press(move |nova| {
                first(nova);
                self.does(nova);
            })
        }
    }

    /// With Cmd, or Ctrl on Windows, and with the middle button one goes there instead. Without such a place it does with
    /// these keys what it would have done.
    pub fn or_there(self, there: impl Fn(&mut Nova) -> bool + 'static) -> Self {
        Self { there: Some(Rc::new(there)), ..self }
    }

    pub fn now(&self, doc: &mut Document) {
        let does = Rc::clone(&self.does);
        if let Some(there) = self.there.clone().filter(|_| wants_tab(doc)) {
            let apart = doc.state::<Held>(doc.root()).and_then(|it| it.apart).filter(|_| self.opens);
            let job = move |nova: &mut Nova| {
                if !there(nova) {
                    in_a_tab(nova, apart, |n| does(n))
                }
            };
            return wait(doc, Box::new(job), true);
        }
        if self.opens {
            return open(doc, move |nova| does(nova));
        }
        hand(doc, move |nova| does(nova));
    }
}

/// A line of a menu with its picture. The same thing has the same one in every menu.
#[track_caller]
pub fn item(icon: Icon, name: impl Into<String>, does: impl Fn(&mut Nova) + 'static) -> MenuItem {
    let does = press(does);
    MenuItem::new(name).lead(icon).on_click(move |doc| does.now(doc))
}

/// The same line, and what kind of thing it is, for a menu that holds things of many kinds.
pub fn in_box(of: Option<Of>, mut line: MenuItem) -> MenuItem {
    if let Some(MenuChild::Icon(icon)) = line.lead {
        line.lead = Some(MenuChild::new(move |doc, at| _ = sign_of(doc, at, of, icon)));
    }
    line
}

/// The lines of a menu that holds several kinds of things: a line between those kinds of which there is one.
pub fn in_groups<const N: usize>(all: [Vec<Option<MenuItem>>; N]) -> Vec<MenuItem> {
    let mut lines: Vec<MenuItem> = vec![];
    for some in all.into_iter().map(|it| it.into_iter().flatten().collect::<Vec<_>>()).filter(|it| !it.is_empty()) {
        if !lines.is_empty() {
            lines.push(MenuItem::separator());
        }
        lines.extend(some);
    }
    lines
}

/// One of several. The one that is chosen has a tick where others have their picture.
#[track_caller]
pub fn choice(name: impl Into<String>, on: bool, does: impl Fn(&mut Nova) + 'static) -> MenuItem {
    let does = press(does);
    MenuItem::new(name).radio(on).on_click(move |doc| does.now(doc))
}

/// It was for this one, and nobody else hears it.
pub fn taken(ev: &mut Event) {
    ev.prevent();
    ev.stop();
}

/// In `on:input` of a field: all that stands in it, after each letter. The kit hears only a closure that is written there,
/// so this is called in one, like `ends`.
pub fn typing(doc: &mut Document, ev: &Event, does: impl FnOnce(&mut Nova, String) + 'static) {
    let text = doc.input_value(ev.current).to_owned();
    // Nova has these words from now on. Else the kit takes the next empty field for the one before them.
    doc.sync_input_value(ev.current, FieldIdentity::Stable, &text);
    hand(doc, move |nova| does(nova, text));
}

/// In `on:keydown` of a field: Enter brings what stands in it, and Escape nothing. With Shift it is a new line where there
/// can be several.
pub fn ends(doc: &mut Document, ev: &mut Event, does: impl FnOnce(&mut Nova, Option<String>) + 'static) {
    let text = match ev.key {
        Some(Key::Enter) if !ev.mods.shift || doc.matches(ev.current, "input") => {
            Some(doc.input_value(ev.current).to_owned())
        }
        Some(Key::Escape) => None,
        _ => return,
    };
    taken(ev);
    hand(doc, move |nova| does(nova, text));
}

/// The hand has a track, and what goes along it so far from its middle.
struct Pulls(f32);

/// In `on:pointerdown`, `on:pointermove` and `on:lostpointercapture` of a track: how far along it the hand is, from 0 to 1,
/// for as long as it holds.
pub fn along(doc: &mut Document, ev: &mut Event, does: impl FnOnce(&mut Nova, f32) + 'static) {
    along_with(doc, ev, None, does);
}

/// The same with a piece that one pulls: how far its middle is on its way. Taken beside its middle it stays so under the hand.
pub fn along_with(doc: &mut Document, ev: &mut Event, knob: Option<&str>, does: impl FnOnce(&mut Nova, f32) + 'static) {
    let track = ev.current;
    let r = doc.rect(track).raw();
    // As it is drawn: everything can be larger.
    let knob = knob.and_then(|it| drawn_in(doc, track, it)).map(|it| doc.rect(it).raw());
    if ev.kind == EventKind::PointerDown && ev.button == PointerButton::Primary {
        doc.set_pointer_capture(track);
        let on = knob.filter(|it| (it.x..=it.x + it.w).contains(&ev.x));
        doc.set_state(track, Pulls(on.map_or(0.0, |it| ev.x - it.x - it.w / 2.0)));
    } else if ev.kind == EventKind::LostPointerCapture {
        doc.take_state::<Pulls>(track);
    }
    if let Some(Pulls(beside)) = doc.state::<Pulls>(track) {
        // The same air is round it on every side, so its middle begins that and one half of it behind the end.
        let end = knob.map_or(0.0, |it| (r.h - it.h + it.w) / 2.0);
        let to = ((ev.x - beside - r.x - end) / (r.w - 2.0 * end).max(1.0)).clamp(0.0, 1.0);
        soon(doc, move |nova| does(nova, to));
    }
}

/// A field shows what is known of it, also when nobody typed that there.
pub fn holds(doc: &mut Document, id: &str, words: &str) {
    if let Some(field) = doc.get_element_by_id(id).filter(|it| doc.input_value(*it) != words) {
        doc.set_input_value(field, words);
    }
}

/// The keyboard goes to what has this name, if it is drawn.
pub fn focus(doc: &mut Document, id: &str) -> bool {
    doc.get_element_by_id(id).inspect(|it| doc.focus(*it)).is_some()
}

/// The first of these that is drawn.
pub fn drawn(doc: &Document, what: &str) -> Option<NodeId> {
    drawn_in(doc, doc.root(), what)
}

/// It goes through all that is drawn, so nothing asks this in every picture.
pub fn drawn_in(doc: &Document, at: NodeId, what: &str) -> Option<NodeId> {
    #[cfg(test)]
    LOOKED.set(LOOKED.get() + 1);
    doc.query_all_in(at, what).ok()?.first().copied()
}

/// At the root: all of one kind that were drawn, in the order they came. An answer gets long, and most have none of them.
struct Made<Kind>(Vec<NodeId>, PhantomData<Kind>);

/// This is one of them from now on, for as long as it is there.
pub fn made<Kind: 'static>(doc: &mut Document, node: NodeId) {
    let root = doc.root();
    let mut all = doc.take_state::<Made<Kind>>(root).map(|it| it.0).unwrap_or_default();
    all.retain(|it| *it != node && doc.contains(*it));
    all.push(node);
    doc.set_state(root, Made::<Kind>(all, PhantomData));
}

/// Those of them that stand in there. It goes through none of what else does.
pub fn made_in<Kind: 'static>(doc: &Document, at: NodeId) -> Vec<NodeId> {
    let all = doc.state::<Made<Kind>>(doc.root()).map_or(&[][..], |it| &it.0);
    all.iter().copied().filter(|it| doc.contains(*it) && doc.ancestors(*it).any(|up| up == at)).collect()
}

#[cfg(test)]
thread_local! { pub static LOOKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

/// A menu or a sheet that a key opens comes under a pointer that lies still, and that means nothing there: it lit a second
/// line beside the one the keys are at. As if it were out of the window, until it moves.
pub fn rests(doc: &mut Document) {
    if doc.has_class(doc.root(), "by-key") {
        doc.handle_input(InputEvent::PointerLeave);
    }
}

type Holds = Rc<dyn Fn(&mut Nova, bool)>;

/// What stands still because the pointer is over it, or because the keys are in it. The kit does not say to what goes away under
/// the pointer that it left, and over Remote Desktop the pointer goes elsewhere without a word: it lets go as well when nothing
/// moved for a while. The keys let go in the same way.
#[derive(Default)]
struct Stands {
    pointer: By,
    keys: By,
}

#[derive(Default)]
struct By {
    all: Vec<(NodeId, Holds)>,
    /// When the pointer moved last over one of them or was pressed there, and when the last key came.
    moved: f64,
    held: bool,
}

impl By {
    fn holds(&self, at: NodeId) -> bool {
        self.held && self.all.iter().any(|it| it.0 == at)
    }
}

type Which = fn(&mut Stands) -> &mut By;
const POINTER: Which = |it| &mut it.pointer;
const KEYS: Which = |it| &mut it.keys;

/// At the root: there are some.
struct Standing;

/// Nobody means to press what the pointer has lain on for so long without a movement, or goes on by key after so long.
const LIES: f64 = 2.0;

/// In `on:pointerenter`: this stands still from now on, until the pointer leaves it or lies still for a while.
pub fn stands(doc: &mut Document, ev: &Event, holds: impl Fn(&mut Nova, bool) + 'static) {
    begins(doc, ev.current, POINTER, holds);
}

/// In `on:keydown` and `on:focusin`: the same while the keys are in it.
pub fn stands_by_key(doc: &mut Document, ev: &Event, holds: impl Fn(&mut Nova, bool) + 'static) {
    begins(doc, ev.current, KEYS, holds);
}

fn begins(doc: &mut Document, at: NodeId, which: Which, holds: impl Fn(&mut Nova, bool) + 'static) {
    let root = doc.root();
    doc.set_state(root, Standing);
    soon(doc, move |n| {
        let clock = n.clock;
        let holds: Holds = Rc::new(holds);
        let by = which(n.quiet::<Stands>());
        let had = by.holds(at);
        by.all.retain(|it| it.0 != at);
        by.all.push((at, Rc::clone(&holds)));
        (by.moved, by.held) = (clock, true);
        if !had {
            holds(n, true);
        }
    });
}

/// In `on:pointerleave` of the same.
pub fn leaves(doc: &mut Document, ev: &Event) {
    let at = ev.current;
    soon(doc, move |n| lets_go(n, POINTER, |it| it != at));
}

/// In `on:focusout` of the same. From one line to the next they do not leave it.
pub fn leaves_by_key(doc: &mut Document, ev: &Event) {
    let at = ev.current;
    doc.debounce(at, 0.0, move |doc| {
        if doc.focused_within(at).is_none() {
            soon(doc, move |n| lets_go(n, KEYS, |it| it != at));
        }
    });
}

fn lets_go(nova: &mut Nova, which: Which, stay: impl Fn(NodeId) -> bool) {
    let by = which(nova.quiet::<Stands>());
    let (stay, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut by.all).into_iter().partition(|it| stay(it.0));
    by.all = stay;
    frees(nova, gone);
}

/// What the other one still holds stays as it is.
fn frees(nova: &mut Nova, gone: Vec<(NodeId, Holds)>) {
    for (at, holds) in gone {
        let it = nova.see::<Stands>();
        if !it.pointer.holds(at) && !it.keys.holds(at) {
            holds(nova, false);
        }
    }
}

/// The pointer does something over one of them.
fn moves(nova: &mut Nova) {
    let clock = nova.clock;
    let by = &mut nova.quiet::<Stands>().pointer;
    by.moved = clock;
    if !by.all.is_empty() && !std::mem::replace(&mut by.held, true) {
        let all = by.all.clone();
        all.into_iter().for_each(|it| (it.1)(nova, true));
    }
}

/// After what changed is drawn.
pub fn goes(doc: &mut Document, nova: &Nova) {
    let it = nova.see::<Stands>();
    let all = || it.pointer.all.iter().chain(&it.keys.all).map(|it| it.0);
    let gone: Vec<_> = all().filter(|it| !doc.contains(*it)).collect();
    let none = all().next().is_none();
    if !gone.is_empty() {
        soon(doc, move |n| [POINTER, KEYS].into_iter().for_each(|by| lets_go(n, by, |it| !gone.contains(&it))));
    }
    if none {
        doc.take_state::<Standing>(doc.root());
    }
}

/// Before each picture. When the next one is due.
pub fn turn(nova: &mut Nova) -> Option<f64> {
    let next = [POINTER, KEYS].map(|which| turns(nova, which));
    next.into_iter().flatten().reduce(f64::min)
}

fn turns(nova: &mut Nova, which: Which) -> Option<f64> {
    let clock = nova.clock;
    let by = which(nova.quiet::<Stands>());
    let until = by.moved + LIES;
    if by.all.is_empty() || !by.held {
        by.held = false;
        return None;
    }
    if clock < until {
        return Some(until);
    }
    by.held = false;
    let all = by.all.clone();
    frees(nova, all);
    None
}

/// Everything that is pressed anywhere comes here.
pub fn listen(doc: &mut Document) {
    let root = doc.root();
    struct Middle(Option<NodeId>);
    struct Released(stencil_ui::Modifiers);
    const TARGET: &str = "button, [href], [data-href], [data-go], [data-tab-file], [data-tab-thing]";
    doc.receive_action::<Press>(root, |doc, _, pressed| {
        pressed.now(doc);
        true
    });
    doc.on_capture_event(root, EventKind::PointerDown, |doc, ev| {
        by::begins(doc, ev.target, Some(ev.x));
        let first = ev.button == PointerButton::Primary && ev.pointer.kind == PointerType::Mouse;
        // A screen reader presses what lies out of sight as well. No pointer is there, so none can miss it.
        let button = doc
            .closest(ev.target, &format!("button, {LINKS}"))
            .filter(|it| first && lies_under(doc, *it, (ev.x, ev.y)));
        let aim =
            button.map(|button| Aim { button, part: ev.target, at: (ev.x, ev.y), same: same_button(doc, button) });
        let root = doc.root();
        // The second press at once is for what the first one was for, and not for what came there because of that.
        let now = doc.closest(ev.target, "button").map(|it| (it, kind(doc, it)));
        let was = doc.take_state::<Pressed>(root).and_then(|it| it.on);
        let (other, alike) =
            was.zip(now.as_ref()).map_or((false, false), |(was, now)| (was.0 != now.0, was.1 == now.1));
        let stray = ev.clicks > 1 && other && !alike;
        let again = other && alike;
        // The next one of the same kind comes there because of this press. It is meant as well, so it shows and counts at
        // once as long as the pointer stays.
        let goes_on = first && now.as_ref().is_some_and(|it| comes_with_pointer(doc, it.0));
        doc.toggle_class(root, "goes-on", goes_on);
        doc.set_state(root, Pressed { on: now, at: (ev.x, ev.y), stray });
        let aim = aim.filter(|_| !stray);
        doc.toggle_class(root, "by-key", false);
        if ev.button == PointerButton::Auxiliary {
            doc.set_state(root, Middle(doc.closest(ev.target, TARGET)));
        }
        doc.set_state(root, Aimed(aim));
        let presses = ev.clicks;
        soon(doc, move |n| {
            (n.pressed, n.down, n.presses, n.again) = (n.clock, n.clock, presses, again);
            n.hand = crate::nova::now();
            n.act(nova_desk::Desk::somebody_is_here);
            moves(n);
        });
    });
    doc.on_capture_event(root, EventKind::PointerMove, |doc, ev| {
        let root = doc.root();
        let far = |it: &mut Pressed| (ev.x - it.at.0).hypot(ev.y - it.at.1) > STILL && it.on.take().is_some();
        if doc.state_mut::<Pressed>(root).is_some_and(far) {
            doc.toggle_class(root, "goes-on", false);
        }
        if doc.state::<Standing>(doc.root()).is_some() {
            soon(doc, moves);
        }
    });
    doc.on_capture_event(root, EventKind::Click, |doc, ev| {
        let root = doc.root();
        by::begins(doc, ev.target, Some(ev.x));
        if doc.state::<Pressed>(root).is_some_and(|it| it.stray) && ev.clicks > 1 {
            return taken(ev);
        }
        if let Some(Released(mods)) = doc.take_state::<Released>(root) {
            ev.mods = mods;
        }
        if doc.state::<Held>(root).is_none_or(|it| !it.middle) {
            doc.set_state(root, Held { apart: ev.mods.primary.then_some(ev.mods.shift), middle: false });
        }
        // A sign inside a fold or a switch can name a session of its own.
        if wants_tab(doc)
            && let Some(at) = doc.closest(ev.target, "[data-tab-thing]")
            && let Some(id) = doc.attr(at, "data-tab-thing").and_then(|it| it.text()?.parse().ok())
        {
            taken(ev);
            open(doc, move |n| n.act_then_type(|d| d.go(nova_desk::View::Thing(id))));
        }
    });
    doc.on_capture_event(root, EventKind::KeyDown, |doc, ev| {
        // A letter that is typed opens nothing.
        if matches!(ev.key, Some(Key::Char(_))) && !ev.mods.primary && !ev.mods.secondary {
            by::ends(doc);
        } else {
            by::begins(doc, ev.target, None);
        }
        soon(doc, |n| {
            (n.presses, n.typed, n.hand) = (1, n.clock, crate::nova::now());
            n.act(nova_desk::Desk::somebody_is_here);
        });
        let root = doc.root();
        doc.set_state(root, Held { apart: ev.mods.primary.then_some(ev.mods.shift), middle: false });
        doc.toggle_class(root, "by-key", true);
        if ev.key == Some(Key::Tab) {
            // Now the keyboard is there, and what comes into sight for it scrolls with the next picture.
            soon(doc, |n| {
                n.later(|doc, _| {
                    if lies_under_nova(doc) {
                        hand(doc, crate::nova::Nova::puts_away);
                    }
                });
            });
        }
    });
    // What is spoken or put together from several keys comes without one.
    doc.on_capture_event(root, EventKind::Input, |doc, _| {
        soon(doc, |n| (n.typed, n.hand) = (n.clock, crate::nova::now()))
    });
    doc.on_capture_event(root, EventKind::PointerUp, |doc, ev| {
        let root = doc.root();
        by::begins(doc, ev.target, Some(ev.x));
        soon(doc, |n| (n.pressed, n.hand) = (n.clock, crate::nova::now()));
        if ev.button == PointerButton::Auxiliary
            && let Some(Middle(Some(it))) = doc.take_state::<Middle>(root)
            && doc.hit_test(ev.x, ev.y).and_then(|at| doc.closest(at, TARGET)) == Some(it)
            && doc.attr(it, "disabled").is_none()
        {
            doc.set_state(root, Held { apart: Some(ev.mods.shift), middle: true });
            doc.click(it);
            doc.set_state(root, Held { apart: None, middle: false });
        }
        let aim = doc.state_mut::<Aimed>(root).and_then(|it| it.0.take());
        if let Some(target) =
            aim.filter(|_| ev.button == PointerButton::Primary).and_then(|aim| aim.lost(doc, (ev.x, ev.y)))
        {
            // The kit takes the keys at release. Its programmatic click comes without them.
            doc.set_state(root, Released(ev.mods));
            doc.click(target);
            doc.take_state::<Released>(root);
            doc.take_state::<Held>(root);
        }
    });
}

/// What has the keyboard stands under Nova's talk, where nobody sees it.
fn lies_under_nova(doc: &mut Document) -> bool {
    let Some(at) = doc.focused() else { return false };
    let it = doc.rect(at).raw();
    let above = doc.hit_test(it.x + it.w / 2.0, it.y + it.h / 2.0);
    doc.closest(at, ".reach-in").is_none() && above.is_some_and(|it| doc.closest(it, ".reach-in").is_some())
}

/// What leads somewhere in an answer and is no button.
const LINKS: &str = ".answer [href], .answer [data-href], .answer [data-go]";

/// What was pressed last, and whether that press was for nothing there.
struct Pressed {
    on: Option<(NodeId, Kind)>,
    at: (f32, f32),
    stray: bool,
}

/// It shows only while the pointer is there (`not-yet` in look.css).
fn comes_with_pointer(doc: &Document, button: NodeId) -> bool {
    let waits = |it| doc.node(it).style().computed.get(Property::AnimationName).to_string().contains("not-yet");
    doc.inclusive_ancestors(button).take(4).any(waits)
}

/// What two buttons have in common that do the same to two things. How one of them stands is no part of that.
type Kind = (String, Vec<Atom>);

fn kind(doc: &Document, button: NodeId) -> Kind {
    let does = doc.attr(button, "data-does").and_then(|it| it.text()).unwrap_or_default().into_owned();
    let stands = ["on", "open", "main", "unseen"].map(Atom::from);
    (does, doc.node(button).classes.iter().copied().filter(|it| !stands.contains(it)).collect())
}

/// How far a hand that wants to press moves at most.
const STILL: f32 = 4.0;

/// The button that the pointer went down on, or the link in an answer.
struct Aim {
    button: NodeId,
    /// What of it was under the pointer, like its sign.
    part: NodeId,
    at: (f32, f32),
    /// So a redraw that replaces its node does not lose the press.
    same: Option<Same>,
}

enum Same {
    /// Its selector and words.
    Button(String, String),
    /// The line of a link is built anew with each word that comes behind it. In which answer it is, which place it has there, its
    /// name and where it leads. An answer grows at its end, so none comes before it.
    Link(String, usize, String, Option<String>),
}

struct Aimed(Option<Aim>);

/// What stands on it, without the key that says the same. That comes and goes with the line that the keys are for.
fn words_on(doc: &Document, button: NodeId) -> String {
    let is_key = |it: &NodeId| doc.matches(*it, "kbd");
    doc.children(button).iter().filter(|it| !is_key(it)).map(|it| doc.text_content(*it)).collect()
}

/// What finds this button again after it was drawn anew, where it has a name.
pub fn named(doc: &Document, button: NodeId) -> Option<String> {
    match same_button(doc, button)? {
        Same::Button(selector, _) => Some(selector),
        Same::Link(..) => None,
    }
}

fn same_button(doc: &Document, button: NodeId) -> Option<Same> {
    let safe = |node, name| {
        let s = doc.attr(node, name)?.text()?;
        (!s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')))
            .then(|| s.into_owned())
    };
    if let Some(id) = safe(button, "id") {
        return Some(Same::Button(format!("#{id}"), words_on(doc, button)));
    }
    if doc.closest(button, "button").is_none() {
        let answer = doc.inclusive_ancestors(button).skip(1).find_map(|it| safe(it, "id"))?;
        let there = LINKS.split(", ").map(|it| format!("#{answer} {it}")).collect::<Vec<_>>().join(", ");
        let nth = doc.query_all(&there).ok()?.into_iter().position(|it| it == button)?;
        return Some(Same::Link(there, nth, doc.text_content(button), links::address(doc, button)));
    }
    let does = safe(button, "data-does")?;
    // A line without a name of its own has it from what stands in it.
    let host = doc.inclusive_ancestors(button).skip(1).find_map(|it| {
        let beside = || doc.children(it).iter().find_map(|it| safe(*it, "id")).map(|id| format!(":has(> #{id})"));
        safe(it, "id").map(|id| format!("#{id}")).or_else(beside)
    })?;
    Some(Same::Button(format!("{host} [data-does=\"{does}\"]"), words_on(doc, button)))
}

fn lies_under(doc: &Document, button: NodeId, (x, y): (f32, f32)) -> bool {
    doc.hit_test(x, y).is_some_and(|hit| doc.inclusive_ancestors(hit).any(|it| it == button))
}

impl Aim {
    /// The kit counts a press where the pointer is let go. While agents work, a button moves in the meantime, gets
    /// another sign, or is rebuilt with the same words, and a person who held still has pressed it all the same.
    fn lost(&self, doc: &Document, (x, y): (f32, f32)) -> Option<NodeId> {
        if (x - self.at.0).hypot(y - self.at.1) > STILL {
            return None;
        }
        if doc.contains(self.button) {
            let missed = doc.attr(self.button, "disabled").is_none()
                && !(doc.contains(self.part) && lies_under(doc, self.button, (x, y)));
            return missed.then_some(self.button);
        }
        match self.same.as_ref()? {
            Same::Button(selector, words) => {
                let all = doc.query_all(selector).ok()?;
                let [now] = all.as_slice() else { return None };
                (doc.attr(*now, "disabled").is_none() && words_on(doc, *now) == *words).then_some(*now)
            }
            Same::Link(there, nth, name, to) => {
                let now = *doc.query_all(there).ok()?.get(*nth)?;
                let (says, leads) = (doc.text_content(now), links::address(doc, now));
                // While it comes its name can be a part of it, and nobody knows its address.
                let comes = to.as_deref() == Some(links::COMES) && leads != *to && says.starts_with(name);
                (comes || says == *name && leads == *to).then_some(now)
            }
        }
    }
}

/// The same from the middle of a handler, when what it means is only known there: letters that were typed, what
/// was chosen.
#[track_caller]
pub fn hand(doc: &mut Document, job: impl FnOnce(&mut Nova) + 'static) {
    // Custom click handlers come here too. Only `open` takes a middle click.
    if doc.state::<Held>(doc.root()).is_some_and(|it| it.middle) {
        return;
    }
    said(Location::caller());
    wait(doc, Box::new(job), true);
}

/// For what comes many times between two pictures, or while one is made: scrolling, pulling, a pointer that passes. It is
/// done once before the next picture.
pub fn soon(doc: &mut Document, job: impl FnOnce(&mut Nova) + 'static) {
    wait(doc, Box::new(job), false);
}

fn wait(doc: &mut Document, job: Job, now: bool) {
    let root = doc.root();
    let job = match by::now(doc) {
        Some(by) => Box::new(move |nova: &mut Nova| nova.as_pressed(Some(by), job)),
        None => job,
    };
    if doc.state::<Waiting>(root).is_none() {
        doc.set_state(root, Waiting::default());
    }
    if let Some(waiting) = doc.state_mut::<Waiting>(root) {
        waiting.jobs.push(job);
        waiting.now |= now;
    }
    doc.wake_at(doc.now);
}

/// Something was pressed or typed that does not wait for the next picture.
pub fn urgent(doc: &Document) -> bool {
    doc.state::<Waiting>(doc.root()).is_some_and(|waiting| waiting.now)
}

/// Everything that was handed over since the last time.
pub fn take(doc: &mut Document) -> Vec<Job> {
    by::ends(doc);
    let root = doc.root();
    doc.state_mut::<Waiting>(root).map_or(vec![], |waiting| std::mem::take(waiting).jobs)
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use stencil_ui::{InputEvent, Key, Modifiers, NodeId, Pointer, PointerButton};

    use crate::tests::Screen;

    /// The kit hears a closure only where it is written. One that comes through a name or a function goes up as an action
    /// that nobody takes, and the button is dead. `Press::clone` lets nothing through but a press.
    #[test]
    fn nothing_that_is_pressed_or_typed_is_lost() {
        let mut left = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")];
        let mut heard = 0;
        while let Some(it) = left.pop() {
            left.extend(it.read_dir().into_iter().flatten().map(|it| it.unwrap().path()));
            let text = fs::read_to_string(&it).unwrap_or_default();
            let all = text.split(" on:").skip(1).filter_map(|it| it.split_once("={"));
            for (kind, does) in all.filter(|(kind, _)| kind.bytes().all(|it| it.is_ascii_lowercase())) {
                let there = ["|", "move |", "press(", "opens(", "press::opens(", "Press::clone("]
                    .iter()
                    .any(|begins| does.starts_with(begins));
                let block = does.starts_with('{')
                    && does.split("}}").next().is_some_and(|it| it.contains("press(") || it.contains("opens("));
                assert!(there || block, "{}: on:{kind}={{{}", it.display(), does.chars().take(60).collect::<String>());
                heard += 1;
            }
        }
        assert!(heard > 300, "{heard}");
    }

    /// Whatever goes to a thing, a page or a file does it by `opens` or `open`, so that Cmd and the middle button work there.
    /// Found by what a press calls, so that a new one is found as well.
    #[test]
    fn what_opens_something_opens_it_in_a_tab_of_its_own_too() {
        /// What has no tab of its own: it only stands beside its session. Then a dialog that asks for files, and a letter that
        /// is typed beside a talk and goes into its box.
        const ONLY_BESIDE: [&str; 4] =
            ["View::Changes(", "View::Windows(", "n.choose(", "(doc, move |n| n.act(|d| d.go(View::Thing(thing)))"];
        const GOES: [&str; 15] = [
            "d.go(",
            "d.visit(",
            "d.go_to(",
            "d.follow(",
            ".look_beside(",
            "helpers::shows(",
            ".page_beside(",
            "follow(n",
            "files::open(n",
            "open_file(n",
            "visit(n",
            "reads(n",
            "takes(n, thing, hit",
            "go(n, hit",
            "go_to(n",
        ];
        let inner = |text: &str| {
            let mut open = 0;
            let end = text.char_indices().find(|(_, it)| {
                open += i32::from(*it == '(') - i32::from(*it == ')');
                open == 0
            });
            text[..end.map_or(0, |it| it.0)].to_owned()
        };
        let finds = |text: &str| {
            let mut all = vec![];
            for by in ["press(", "hand(", "opens(", "open("] {
                for (at, _) in text
                    .match_indices(by)
                    .filter(|(at, _)| !text[..*at].ends_with(|it: char| it.is_alphanumeric() || "_.".contains(it)))
                {
                    let does = inner(&text[at + by.len() - 1..]);
                    if does.contains("move |n")
                        && does.len() < 1500
                        && GOES.iter().any(|it| does.contains(it))
                        && !ONLY_BESIDE.iter().any(|it| does.contains(it))
                    {
                        all.push((by.starts_with("open"), does));
                    }
                }
            }
            all
        };
        assert_eq!(
            finds("on:click={press(move |n| n.act(|d| d.go(View::Thing(it))))}>")
                .iter()
                .map(|it| it.0)
                .collect::<Vec<_>>(),
            [false],
            "one that forgets it is found"
        );
        let mut left = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")];
        let (mut right, mut wrong) = (0, vec![]);
        while let Some(it) = left.pop() {
            left.extend(it.read_dir().into_iter().flatten().map(|it| it.unwrap().path()));
            let name = it.file_name().unwrap().to_string_lossy().into_owned();
            if !name.ends_with(".rs")
                || ["tests.rs", "scene.rs", "replay.rs", "storm.rs", "crowd.rs"].iter().any(|end| name.ends_with(end))
            {
                continue;
            }
            let text = fs::read_to_string(&it).unwrap_or_default();
            for (well, does) in finds(text.split("#[cfg(test)]\nmod tests {").next().unwrap()) {
                if well { right += 1 } else { wrong.push(format!("{}: {does}", it.display())) }
            }
        }
        assert!(wrong.is_empty(), "said with `press` or `hand`, so Cmd does nothing there:\n{}", wrong.join("\n"));
        assert!(right > 25, "{right}");
    }

    /// In Japanese Enter takes the word that is being put together, and Escape leaves it. The kit gives neither to a
    /// listener so long, and no field has to ask.
    #[test]
    fn enter_and_escape_are_for_a_word_that_is_still_put_together() {
        let mut s = Screen::new();
        let composes = |s: &mut Screen| {
            s.does(InputEvent::Preedit { text: "にほん".into(), cursor: None });
            s.key(Key::Enter, Modifiers::default());
            s.key(Key::Escape, Modifiers::default());
        };
        let takes = |s: &mut Screen| {
            s.types("日本");
            s.key(Key::Enter, Modifiers::default());
        };
        s.until("the agents were looked for", |s| s.all(".agents-come").is_empty());
        s.press(".pane.on .field");
        s.types("say ");
        composes(&mut s);
        s.run(400.0);
        assert!(s.window.nova.desk.threads().is_empty(), "nothing was sent");
        takes(&mut s);
        s.until("the message", |s| s.says(".answer") == "日本");
        // A field that goes by `ends`, in what Escape would close.
        s.until("Nova is there", |s| s.window.nova.desk.nova().is_some());
        crate::control::itself::knows(&mut s.window.nova);
        s.until("its field", |s| !s.all("#remember").is_empty());
        s.press("#remember");
        s.types("Say ");
        composes(&mut s);
        s.run(400.0);
        assert!(s.window.nova.desk.memories().is_empty() && s.all("#remember").len() == 1, "it still stands there");
        takes(&mut s);
        s.until("it is remembered", |s| s.window.nova.desk.memories().iter().any(|it| it.text.contains("日本")));
    }

    fn down(s: &mut Screen, node: NodeId) -> (f32, f32) {
        down_with(s, node, Modifiers::default())
    }

    fn down_with(s: &mut Screen, node: NodeId, mods: Modifiers) -> (f32, f32) {
        let ((x, y), pointer) = (s.middle(node), Pointer::default());
        s.does(InputEvent::PointerMove { x, y, pointer, mods });
        s.does(InputEvent::PointerDown { x, y, button: PointerButton::Primary, clicks: 1, pointer, mods });
        s.frame();
        (x, y)
    }

    fn up(s: &mut Screen, at: (f32, f32)) {
        up_with(s, at, Modifiers::default());
    }

    fn up_with(s: &mut Screen, (x, y): (f32, f32), mods: Modifiers) {
        let pointer = Pointer::default();
        s.does(InputEvent::PointerUp { x, y, button: PointerButton::Primary, pointer, mods });
        s.run(48.0);
    }

    #[test]
    fn a_session_that_moves_under_cmd_still_opens_behind() {
        let mut s = Screen::new();
        s.say("say Opening hours");
        s.until("the answer", |s| s.says(".answer").contains("Opening hours"));
        let other = s.window.nova.here().unwrap();
        let tab = s.window.nova.desk.tab().unwrap().id;
        s.press("#new-tab");
        s.window.nova.act(|d| d.close_tab(tab));
        s.run(400.0);
        let here = s.window.nova.here().unwrap();
        assert_ne!(here, other);
        assert_eq!(s.window.nova.desk.tabs().len(), 1);
        let row = s.one(&format!("#side-{other}"));
        let cmd = Modifiers { primary: true, ..Modifiers::default() };
        let at = down_with(&mut s, row, cmd);
        s.window.ui.set_style(row, "transform: translateY(80px)");
        s.frame();
        assert!(!super::lies_under(&s.window.ui, row, at));
        up_with(&mut s, at, cmd);
        s.window.ui.set_style(row, "");
        s.still("behind");
        assert_eq!(s.window.nova.desk.tabs().len(), 2);
        assert_eq!(s.window.nova.here(), Some(here));
        let row = s.one(&format!("#side-{other}"));
        s.press_modified(row, PointerButton::Primary, Modifiers { shift: true, ..cmd });
        assert_eq!(s.window.nova.here(), Some(other));
        assert_eq!(s.window.nova.desk.tabs().len(), 1, "the empty tab went when it was left");
        s.still("in-front");
    }

    /// Something above it comes or goes between down and up, as when an agent answers.
    #[test]
    fn a_button_that_moves_away_under_the_pointer_is_pressed() {
        let mut s = Screen::new();
        // Before that the box of the very first tab is only a line that says so, without its buttons.
        s.until("the agents were looked for", |s| s.all(".agents-come").is_empty());
        let thing = s.window.nova.here().unwrap();
        let plus = s.one(&format!("#plus-{thing}"));
        let menu = |s: &mut Screen, way: f32| {
            let files = |s: &mut Screen, all: Vec<String>| {
                s.window.nova.act(|d| d.attach(thing, all));
                s.run(48.0);
            };
            files(s, vec![]);
            let (x, y) = down(s, plus);
            files(s, vec!["/shop/hours.txt".into()]);
            let now = s.middle(plus);
            assert!((now.1 - y).abs() > 16.0, "it has moved: {y}, {now:?}");
            up(s, (x + way, y));
            s.says(".pop:not(.closing) .mi").contains("Connect a service")
        };
        assert!(!menu(&mut s, 60.0), "whoever lets go elsewhere does not want it");
        assert!(menu(&mut s, 0.0));
    }

    /// The pointer goes down on it before the agent gave a sign, and up when it is at work.
    #[test]
    fn stop_is_pressed_also_when_the_agent_begins_under_the_pointer() {
        let mut s = Screen::new();
        s.say("sleep 900\nsay Hello\nsleep 60000");
        let button = |s: &Screen| s.window.nova.here().map(|it| s.window.nova.desk.button(it));
        s.until("it was sent", |s| button(s) == Some(nova_desk::Round::Waits));
        let square = s.one(".send .ico");
        let at = down(&mut s, square);
        s.until("the agent begins", |s| button(s) == Some(nova_desk::Round::Stop));
        assert!(!s.window.nova.desk.running().is_empty());
        up(&mut s, at);
        s.until("it stops", |s| s.window.nova.desk.running().is_empty());
    }

    /// A redraw replaces a button's node between down and up: the same button with the same words is still pressed,
    /// and one whose words changed is not.
    #[test]
    fn a_button_that_is_rebuilt_between_down_and_up_is_pressed() {
        use super::press;
        use std::cell::Cell;
        use std::rc::Rc;
        use stencil_ui::{Tag, ui};
        let mut s = Screen::new();
        let host = s.one(".window");
        let hits = Rc::new(Cell::new(0usize));
        let draw = |s: &mut Screen, label: &str| {
            let slot = s.window.ui.create(Tag::Div);
            s.window.ui.append(host, slot);
            let h = Rc::clone(&hits);
            let node = ui!(retain &mut s.window.ui, slot => <button id="rebuilt-test" on:click={press(move |_| h.set(h.get() + 1))}>{label}</button>);
            s.frame();
            (slot, node)
        };
        let (s1, first) = draw(&mut s, "Sign out");
        let at = down(&mut s, first);
        s.window.ui.remove(s1);
        let (s2, second) = draw(&mut s, "Sign out");
        assert_ne!(first, second);
        up(&mut s, at);
        assert_eq!(hits.get(), 1, "same button with same words is pressed");

        let at = down(&mut s, second);
        s.window.ui.remove(s2);
        let (_, third) = draw(&mut s, "Remove");
        assert_ne!(second, third);
        up(&mut s, at);
        assert_eq!(hits.get(), 1, "a button whose words changed is not pressed");
    }

    #[test]
    fn a_rebuilt_button_uses_the_keys_held_at_release() {
        use super::opens;
        use std::{cell::RefCell, rc::Rc};
        use stencil_ui::{Tag, ui};
        let mut s = Screen::new();
        let host = s.one(".window");
        let tabs = Rc::new(RefCell::new(vec![]));
        let draw = |s: &mut Screen| {
            let slot = s.window.ui.create(Tag::Div);
            s.window.ui.append(host, slot);
            let tabs = Rc::clone(&tabs);
            let node = ui!(retain &mut s.window.ui, slot =>
                <button id="rebuilt-open" on:click={opens(move |n| tabs.borrow_mut().push(n.desk.in_a_tab()))}>"Open"</button>
            );
            s.frame();
            (slot, node)
        };
        let plain = Modifiers::default();
        let cmd = Modifiers { primary: true, ..plain };
        let shift = Modifiers { shift: true, ..cmd };
        for (from, to) in [(cmd, cmd), (cmd, shift), (shift, plain)] {
            let (slot, first) = draw(&mut s);
            let at = down_with(&mut s, first, from);
            s.window.ui.remove(slot);
            let (slot, next) = draw(&mut s);
            assert_ne!(first, next);
            up_with(&mut s, at, to);
            s.window.ui.remove(slot);
        }
        assert_eq!(*tabs.borrow(), [Some(false), Some(true), None]);
    }
}
