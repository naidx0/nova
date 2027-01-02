//! What lies over the window: a menu, one sheet of glass, and words that go away by themselves. Whoever opens one says
//! what is in it; here is only where it stands, how it comes and goes, and that there is one at a time.

use std::cell::RefCell;
use std::rc::Rc;

use nova_desk::{Command, Over, Show};
use nova_model::{ThingId, clip};
use stencil_kit::{Menu, MenuHandle, MenuItem};
use stencil_ui::anim::{AnimId, Keyframe, Timing};
use stencil_ui::css::Property;
use stencil_ui::gfx::{Rect, Vec2};
use stencil_ui::placement::Side;
use stencil_ui::top_layer::{Anchor, AnchorPlacement, AnchorSizing, DismissReason, InputTrap, LayerTier};
use stencil_ui::{
    Document, Event, EventKind, ExitTransition, Key, NodeId, PointerButton, PxRect, Sheet, Tag, WindowPx, sheet, ui,
};
use stencil_window::Host;

use crate::areas::Area;
use crate::control::{self, List};
use crate::find;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{hand, press, rests, soon, taken};
use crate::start::Icon;

#[cfg(test)]
pub mod at_press_tests;
pub mod by;
mod picks;
#[cfg(test)]
pub mod tests;
#[cfg(test)]
pub mod tidied_tests;
mod yes;

use by::By;
pub use picks::{Group, Pick, Picks, Ticks, alters, sides};
pub use yes::{Ask, Writes, Yes};

pub const SHEET: Sheet = sheet!("float.css");

/// So many letters of a name stand in a menu. The kit makes one as wide as its longest name, also wider than the window.
const NAMED: usize = 48;

/// In `on:pointerdown`: the right button asks what can be done with something, and the menu comes where it was pressed.
pub fn asks(doc: &mut Document, ev: &Event, does: impl FnOnce(&mut Nova, Under) + 'static) {
    if ev.button == PointerButton::Secondary {
        let at = Under::Point(ev.x, ev.y);
        hand(doc, move |n| does(n, at));
    }
}

/// In `on:keydown`: the same by the keys, and the menu comes below what has them.
pub fn asks_by_keys(doc: &mut Document, ev: &mut Event, on: NodeId, does: impl FnOnce(&mut Nova, Under) + 'static) {
    if ev.key == Some(Key::F(10)) && ev.mods.shift {
        taken(ev);
        let r = doc.rect(on).raw();
        let at = Under::Point(r.x, r.y + r.h);
        hand(doc, move |n| does(n, at));
    }
}

/// What it belongs to: the node with this id, or where the pointer was.
#[derive(Clone, Debug, PartialEq)]
pub enum Under {
    Node(String),
    /// Right below it, where there is room.
    Below(String),
    /// Right below it, so wide, and it ends at the right edge of the row that this stands in.
    Row {
        pressed: String,
        wide: f32,
    },
    Point(f32, f32),
    /// The window: high up in the middle.
    Window,
    /// Under what was pressed and its line, or above it, whatever that is.
    Pressed(By),
    /// Where, its own look says, by the name of what opens it.
    Face(&'static str),
    /// Above this place, so wide, and both end at the same right edge. The second one is what was pressed. A menu is as wide
    /// as its lines.
    Above {
        place: String,
        pressed: String,
        wide: f32,
    },
    /// Beside the list that this stands in, and both end at the same height.
    Beside(String),
    /// In the view that comes out of the box of this talk, behind the line that this was pressed in.
    Box(ThingId, String),
}

impl Under {
    /// What was pressed for it.
    fn pressed(&self) -> Option<&str> {
        match self {
            Self::Node(id)
            | Self::Below(id)
            | Self::Row { pressed: id, .. }
            | Self::Beside(id)
            | Self::Above { pressed: id, .. }
            | Self::Box(_, id) => Some(id),
            Self::Face(id) => Some(id),
            Self::Point(..) | Self::Window | Self::Pressed(_) => None,
        }
    }

    /// The same, as it is drawn now.
    fn node(&self, doc: &mut Document) -> Option<NodeId> {
        match self {
            Self::Pressed(by) => by.stands(doc),
            _ => doc.get_element_by_id(self.pressed()?),
        }
    }
}

type Make = Rc<dyn Fn(&mut Document, NodeId, &Nova) -> Box<dyn Area>>;

#[derive(Clone)]
struct Open {
    name: &'static str,
    under: Under,
    make: Make,
}

/// The sheet that is open.
#[derive(Default)]
struct Mine(Option<Open>);

/// The small one that is open over it, or over nothing.
#[derive(Default)]
struct Top(Option<Open>);

/// The menu that opened last, and the room it opened in.
#[derive(Default)]
struct Last(Rc<RefCell<Option<(Under, MenuHandle, Room)>>>);

/// The size of the window, and of the pane in which something was pressed.
#[derive(Clone, Copy, PartialEq)]
struct Room([f32; 2], Option<(NodeId, [f32; 2])>);

impl Room {
    fn of(doc: &mut Document, pane: Option<NodeId>) -> Self {
        let pane = pane.filter(|it| doc.contains(*it)).map(|it| {
            let r = doc.rect(it).raw();
            (it, [r.w, r.h])
        });
        Self([doc.viewport.w, doc.viewport.h], pane)
    }
}

/// Where the window stands, and how much of its foot hangs below the screen or lies behind the taskbar. The kit knows only
/// the window, and would open a menu down there.
#[derive(Default)]
pub struct Hangs(Rect, pub f32);

/// With each picture. The system is asked only after the window went somewhere.
pub fn hangs(nova: &mut Nova, host: &Host) {
    let at = host.window().frame();
    if at != nova.see::<Hangs>().0 {
        let screens: Vec<Rect> = host.displays().iter().map(|it| it.work_area).collect();
        *nova.my::<Hangs>() = Hangs(at, below(at, &screens));
    }
}

fn below(it: Rect, screens: &[Rect]) -> f32 {
    let (middle, end) = (it.x + it.w / 2.0, it.y + it.h);
    let under = screens.iter().filter(|on| on.x <= middle && middle < on.x + on.w && on.y < end);
    under.map(|on| on.y + on.h).reduce(f32::max).map_or(0.0, |last| (end - last).max(0.0))
}

impl Nova {
    /// A menu there. What a line does is said with `MenuItem::on_click` and `press::hand`. The same press again closes it.
    pub fn menu(&mut self, under: Under, label: &'static str, items: Vec<MenuItem>) {
        let fits = |mut it: MenuItem| {
            let whole = std::mem::take(&mut it.label);
            it.label = clip(&whole, NAMED);
            if it.label == whole { it } else { it.title(whole) }
        };
        let items: Vec<_> = items.into_iter().map(fits).collect();
        let (last, by) = (Rc::clone(&self.my::<Last>().0), self.by());
        self.later(move |doc, nova| {
            // The kit leaves what opened a menu to close it.
            if let Some((_, menu, _)) = last.take().filter(|(at, menu, _)| *at == under && menu.is_open(doc)) {
                return menu.close(doc);
            }
            rests(doc);
            let menu = Menu::default().label(label).items(items);
            // Then its left edge, and where it ends when it has to open upwards.
            let (menu, from, (left, over)) = match &under {
                Under::Point(x, y) => (menu.open_at(doc, *x, *y), (*x, *y), (*x, *y)),
                Under::Node(id)
                | Under::Below(id)
                | Under::Row { pressed: id, .. }
                | Under::Beside(id)
                | Under::Above { pressed: id, .. }
                | Under::Box(_, id) => {
                    let Some(node) = doc.get_element_by_id(id) else { return };
                    let at = doc.rect(node).raw();
                    (menu.open_below(doc, node), middle(doc, node), (at.x, at.y - 4.0 * nova.larger()))
                }
                Under::Window | Under::Face(_) | Under::Pressed(_) => return,
            };
            let at = under.pressed().and_then(|id| doc.get_element_by_id(id));
            by::menu(doc, at, by);
            // It is laid out here, and drawn smaller than it is while it comes.
            doc.rect(menu.root);
            let (is, size) = (doc.offset_in(menu.root, doc.root()), doc.box_size(menu.root));
            let pressed = under.pressed().and_then(|id| doc.get_element_by_id(id));
            // Before it hangs over the edge of the settings it ends where what was pressed ends.
            let within = pressed.and_then(|it| Some((it, doc.closest(it, ".set")?))).and_then(|(it, set)| {
                let (it, set) = (doc.rect(it).raw(), doc.rect(set).raw());
                (is.x + size.w > set.x + set.w).then(|| (it.x + it.w - size.w).max(set.x))
            });
            // Over this place, and both end at the same right edge.
            let above = match &under {
                Under::Above { place, .. } => doc.get_element_by_id(place).map(|it| doc.rect(it).raw()),
                _ => None,
            };
            let (within, over) =
                above.map_or((within, over), |it| (Some((it.x + it.w - size.w).max(0.0)), it.y - 4.0 * nova.larger()));
            // What the row of a box or the line on top opens covers none of its buttons: it stands 8 under it.
            let of_box = pressed.and_then(|it| doc.closest(it, ".box, .bar-top")).map(|it| doc.rect(it).raw());
            let below = of_box.map_or(is.y, |it| it.y + it.h + 8.0 * nova.larger());
            let upwards = above.is_some() || below + size.h > doc.viewport.h - nova.see::<Hangs>().1;
            if upwards || within.is_some() || of_box.is_some() {
                let top = if upwards { (over - size.h).max(0.0) } else { below };
                let left = if upwards || within.is_some() { left } else { is.x };
                stencil_kit::components::place_at(doc, menu.root, within.unwrap_or(left), top);
            }
            grows(doc, nova, menu.root, from);
            let pane = pressed.and_then(|it| doc.closest(it, ".pane"));
            let room = Room::of(doc, pane);
            last.replace(Some((under, menu, room)));
        });
    }

    /// A sheet of glass there, with an area of its own in it. The same press again closes it, and one elsewhere moves it.
    pub fn sheet(
        &mut self,
        under: Under,
        name: &'static str,
        make: impl Fn(&mut Document, NodeId, &Self) -> Box<dyn Area> + 'static,
    ) {
        // A narrow window has the list in a sheet, which makes way with all that is in it.
        let goes = name != crate::left::OVER && self.is_open(crate::left::OVER) && self.by().is_some();
        let under = match under {
            Under::Node(_) | Under::Below(_) | Under::Beside(_) if goes => self.at_press(),
            under => under,
        };
        let again = self.is_open_at(name, &under);
        if self.desk.over() != Over::Nothing {
            self.act(|d| d.run(Command::Escape));
        }
        self.my::<Mine>().0 = (!again).then(|| Open { name, under, make: Rc::new(make) });
    }

    /// Where what this press opens belongs. What nobody pressed for stands in the middle.
    pub fn at_press(&self) -> Under {
        self.by().map_or(Under::Window, Under::Pressed)
    }

    /// A small sheet over whatever is open, the settings above all, which stay. The same press again closes it.
    pub fn sheet_over(
        &mut self,
        under: Under,
        name: &'static str,
        make: impl Fn(&mut Document, NodeId, &Self) -> Box<dyn Area> + 'static,
    ) {
        let again = self.see::<Top>().0.as_ref().is_some_and(|open| open.name == name && open.under == under);
        self.my::<Top>().0 = (!again).then(|| Open { name, under, make: Rc::new(make) });
    }

    pub fn shut_over(&mut self) {
        let was = self.my::<Top>().0.take();
        if self.desk.over() == Over::Nothing && self.see::<Mine>().0.is_none() {
            self.focus_box();
        }
        match was.map(|open| open.name) {
            Some(yes::NAME) => yes::gone(self),
            Some(crate::talk::MODELS) => self.act(nova_desk::Desk::close_models),
            _ => {}
        }
    }

    pub fn is_open(&self, name: &str) -> bool {
        // The small window is that glass itself.
        self.small && name == crate::reach::NAME || self.see::<Mine>().0.as_ref().is_some_and(|open| open.name == name)
    }

    /// Something lies over the talk in which somebody may be in the middle of something: the search, a sheet, a question or
    /// the settings, but not their page with the news of Nova. Connections, too, where one signs in and pastes keys.
    pub fn is_covered(&self) -> bool {
        self.desk.over() != Over::Nothing && !crate::control::is_computers(self)
            || crate::control::connected::in_front(self)
            || self.see::<Mine>().0.is_some()
            || self.see::<Top>().0.is_some()
    }

    pub fn is_open_over(&self, name: &str) -> bool {
        self.see::<Top>().0.as_ref().is_some_and(|open| open.name == name)
    }

    pub fn is_open_at(&self, name: &str, under: &Under) -> bool {
        self.see::<Mine>().0.as_ref().is_some_and(|open| open.name == name && open.under == *under)
    }

    /// Neither a sheet nor a menu nor the settings lie over the window.
    pub fn nothing_is_open(&self) -> bool {
        self.desk.over() == Over::Nothing && self.see::<Mine>().0.is_none() && self.see::<Top>().0.is_none()
    }

    /// A small sheet is open over whatever lies there.
    pub fn is_over_all(&self) -> bool {
        self.see::<Top>().0.is_some()
    }

    /// The sheet that is open stands in the view of this box.
    pub fn is_open_in_box(&self, thing: ThingId) -> bool {
        self.see::<Mine>().0.as_ref().is_some_and(|open| matches!(open.under, Under::Box(of, _) if of == thing))
    }

    /// The sheet goes, and the keyboard stays where it is.
    pub fn puts_away(&mut self) {
        self.my::<Mine>().0 = None;
    }

    /// The sheet goes, and the keyboard is back in the box.
    pub fn shut(&mut self) {
        self.my::<Mine>().0 = None;
        if self.desk.over() != Over::Nothing {
            self.act(|d| d.run(Command::Escape));
        }
        self.focus_box();
    }
}

/// `--holds`.
const HOLDS: f64 = 900.0;
/// What opens something: the open one stays until that is there.
const OPENS: &str = "[aria-haspopup], [aria-expanded]";

/// A menu of the kit that waits: its fading had begun with the press, so it is held over that.
struct Waits(Vec<AnimId>);

/// The same press again closes what opened at it, and the second one of a double click does nothing: whoever asks there is not
/// asked once more.
fn again(doc: &mut Document, ev: &mut Event) {
    for it in doc.query_all(".sheet.at-press:not(.bye)").unwrap_or_default() {
        let Some((by, top)) = by::of_sheet(doc, it) else { continue };
        if by.stands(doc).is_some_and(|at| doc.inclusive_ancestors(ev.target).any(|it| it == at)) {
            if ev.clicks < 2 {
                hand(doc, if top { Nova::shut_over } else { Nova::shut });
            }
            return taken(ev);
        }
    }
}

/// Pressed while something is open, what opens another thing goes over to it. The open one closes with the press, and the new
/// one comes when the finger is lifted: between the two nothing was there, and that was a flash.
pub fn listen(doc: &mut Document) {
    let root = doc.root();
    doc.on_capture_event(root, EventKind::PointerDown, |doc, ev| {
        let over = doc.query_all(".sheet, body > .pop").is_ok_and(|it| !it.is_empty())
            && doc.closest(ev.target, OPENS).is_some_and(|it| doc.closest(it, ".sheet, .pop").is_none());
        let root = doc.root();
        doc.toggle_class(root, "goes-over", over);
        if over && !doc.reduced_motion {
            let frame = || Keyframe::new().set(Property::Opacity, 1.0);
            let timing = || Timing { duration: HOLDS, ..Timing::default() };
            let all = doc.query_all("body > .pop.closing").unwrap_or_default();
            let all = all.into_iter().map(|it| doc.animate(it, vec![frame(), frame()], timing())).collect();
            doc.set_state(root, Waits(all));
        }
    });
    doc.on_capture_event(root, EventKind::Click, again);
    doc.on_capture_event(root, EventKind::PointerUp, |doc, _| {
        if doc.has_class(doc.root(), "goes-over") {
            // The new one is there with the next picture.
            hand(doc, |n| {
                n.later(|doc, _| {
                    soon(doc, |n| {
                        n.later(|doc, _| {
                            let root = doc.root();
                            doc.remove_class(root, "goes-over");
                            let all = doc.take_state::<Waits>(root).map_or(vec![], |it| it.0);
                            all.into_iter().for_each(|it| doc.anim_cancel(it));
                        })
                    })
                })
            });
        }
    });
}

/// A sheet came or went.
pub fn changed(news: &News) -> bool {
    news.own::<Mine>() || news.own::<Top>()
}

/// What the desk says itself, because a key can say so too.
fn told(over: Over) -> Option<Open> {
    let (name, under, make): (_, _, Make) = match over {
        Over::Nothing => return None,
        Over::Find => (find::NAME, Under::Window, Rc::new(|doc, at, _| Box::new(find::Find::new(doc, at)))),
        Over::Settings => {
            ("Settings", Under::Face("foot-ways"), Rc::new(|_, at, _| Box::new(control::Control::settings(at))))
        }
    };
    Some(Open { name, under, make })
}

pub struct Float {
    window: NodeId,
    sheet: Option<(Open, NodeId, Box<dyn Area>)>,
    top: Option<(Open, NodeId, Box<dyn Area>)>,
    /// It opened beside something.
    hung: bool,
    /// How the two stand where something was pressed.
    stands: [by::Stands; 2],
    /// What was pressed for it, until it stands somewhere: it grows from there.
    from: Option<NodeId>,
    /// Where a note stands: the pane it is over, how high it is, how far down, and how far beside the middle.
    noted: Option<(Rect, f32, f32, f32)>,
    /// The line of all sign-ins stood there.
    round: bool,
    /// What went by itself, as long as nothing else is said there.
    went: Option<nova_desk::WentAway>,
}

/// What a note must not lie over: whatever one presses or types into, a picture that the system draws over everything, and
/// what the foot says.
const PRESSED: &str = "button:not(.to-end), .looks-up .to-end, a, input, textarea, [role=button], [role=separator], .box, .pane-head, .lent-live, .foot-away, .foot-still, .foot-refused";
/// Between a note and what stands around it, and how far it goes up at a time to look for its place.
const AROUND: f32 = 8.0;
/// What the foot has under its line, as foot.css says it.
const EDGE: f32 = 4.0;
const STEP: f32 = 4.0;
/// Under a note, down to the edge of its pane: it ends where the pill of a page does.
const UNDER: f32 = 24.0;

fn middle(doc: &mut Document, it: NodeId) -> (f32, f32) {
    let it = doc.rect(it).raw();
    (it.x + it.w / 2.0, it.y + it.h / 2.0)
}

/// What opens grows from here, where it was pressed for.
fn grows(doc: &mut Document, nova: &Nova, it: NodeId, (x, y): (f32, f32)) {
    let (at, part) = (doc.rect(it).raw(), nova.larger());
    doc.style(it).var("--from", &format!("{}px {}px", (x - at.x) / part, (y - at.y) / part));
}

/// Where a sheet stands that belongs to something, as that lies now.
fn place(doc: &mut Document, nova: &Nova, under: &Under) -> Option<(AnchorPlacement, AnchorSizing)> {
    let (larger, pressed) = (nova.larger(), under.pressed().and_then(|id| doc.get_element_by_id(id)));
    let anchor = match under {
        Under::Face(_) | Under::Window | Under::Box(..) | Under::Pressed(_) => return None,
        Under::Point(x, y) => Anchor::Point(Vec2::new(*x, *y)),
        Under::Above { place, wide, .. } if let Some(node) = doc.get_element_by_id(place) => {
            let at = doc.rect(node).raw();
            let (wide, air) = (wide * larger, 8.0 * larger);
            // It keeps to its pane where that has the room.
            let pane = doc.closest(node, ".pane").map(|it| doc.rect(it).raw()).filter(|it| it.w >= wide + 2.0 * air);
            let left = (at.x + at.w - wide).max(pane.map_or(0.0, |it| it.x) + air);
            Anchor::Rect(PxRect::<WindowPx>::new(Rect::new(
                left,
                at.y,
                (at.x + at.w - left).max(pane.map_or(0.0, |_| wide)),
                at.h,
            )))
        }
        Under::Row { wide, .. } => {
            let node = pressed?;
            let (at, row) = (doc.rect(node).raw(), doc.closest(node, ".plug-row, .shop-is").unwrap_or(node));
            let row = doc.rect(row).raw();
            Anchor::Rect(PxRect::<WindowPx>::new(Rect::new(row.x + row.w - wide * larger, at.y, wide * larger, at.h)))
        }
        Under::Beside(_) => {
            let node = pressed?;
            let (at, list) = (
                doc.rect(node).raw(),
                doc.closest(node, ".left").map_or(0.0, |it| {
                    let it = doc.rect(it).raw();
                    it.x + it.w
                }),
            );
            // It stands 8 above what it is anchored to.
            Anchor::Rect(PxRect::<WindowPx>::new(Rect::new(list + 4.0 * larger, at.y + at.h + 8.0 * larger, 1.0, 1.0)))
        }
        Under::Node(id) if id == "foot-says" => {
            let (button, width) = crate::foot::anchor(nova);
            let node = doc.get_element_by_id(button).or(pressed)?;
            let mut at = doc.rect(node).raw();
            at.x += (at.w - width * larger) / 2.0;
            Anchor::Rect(PxRect::<WindowPx>::new(at))
        }
        _ => Anchor::Node(pressed?),
    };
    // What stands above a box leaves the row of tabs in sight, where the panes are as wide as it.
    let panes = match under {
        Under::Above { .. } => pressed.and_then(|it| doc.closest(it, ".panes")),
        _ => None,
    };
    let tabs = panes.map_or(0.0, |it| doc.rect(it).raw().y);
    let within = panes.filter(|it| match under {
        Under::Above { wide, .. } => doc.rect(*it).raw().w >= (wide + 16.0) * larger,
        _ => false,
    });
    let (prefer, gap) = match under {
        Under::Below(_) | Under::Row { .. } => (Side::Below, 4.0),
        // It gets higher and lower while it is open and never changes its side for that: it takes the one with more
        // room. Above that begins under the row of tabs.
        Under::Above { place, .. }
            if doc
                .get_element_by_id(place)
                .map(|it| doc.rect(it).raw())
                .is_some_and(|at| doc.viewport.h - at.y - at.h > at.y - tabs) =>
        {
            (Side::Below, 8.0)
        }
        _ => (Side::Above, 8.0),
    };
    // Under a box there are no tabs, and it may go to the edge of the window. What it hangs from reaches up to the other
    // edge then, so that it does not turn round and lie over the tabs.
    let (anchor, within) = match anchor {
        Anchor::Rect(at) if matches!((under, prefer), (Under::Above { .. }, Side::Below)) => {
            let at = at.raw();
            (Anchor::Rect(PxRect::<WindowPx>::new(Rect::new(at.x, 0.0, at.w, at.y + at.h))), None)
        }
        anchor => (anchor, within),
    };
    Some((
        AnchorPlacement { anchor, prefer, gap: gap * larger, margin: 8.0 * larger },
        within.map_or(AnchorSizing::Fit, AnchorSizing::Within),
    ))
}

/// The same for what stands at what was pressed, which has to know how large it is.
fn at(
    doc: &mut Document,
    nova: &Nova,
    under: &Under,
    sheet: NodeId,
    stands: &mut by::Stands,
) -> Option<(AnchorPlacement, AnchorSizing)> {
    match under {
        Under::Pressed(by) => stands.place(doc, nova, sheet, by),
        _ => place(doc, nova, under),
    }
}

/// There, or in the middle of the window.
fn stands(doc: &mut Document, open: &Open, node: NodeId, at: Option<(AnchorPlacement, AnchorSizing)>) {
    if matches!(open.under, Under::Pressed(_)) {
        doc.toggle_class(node, "at-press", at.is_some());
        doc.toggle_class(node, middle_of(open.name), at.is_none());
    }
    let (place, sizing) = at.map_or((None, AnchorSizing::Fit), |(place, sizing)| (Some(place), sizing));
    doc.set_layer_anchor_sizing(node, place, sizing);
}

/// How it stands in the middle of the window.
fn middle_of(name: &str) -> &'static str {
    match name {
        yes::NAME => "yes-mid",
        crate::talk::projects::NAME => "folders-high",
        _ => "high",
    }
}

/// What was pressed is out of sight, and it stays all the same: only who scrolls that away closes it, and a question stays also
/// when that is gone.
fn outlives(doc: &mut Document, open: &Open, node: NodeId, its: &mut by::Stands) -> bool {
    let Under::Pressed(by) = &open.under else { return false };
    match its.lost(doc, by) {
        by::Lost::Settled => true,
        by::Lost::Resized => {
            stands(doc, open, node, None);
            true
        }
        by::Lost::Gone => open.name == yes::NAME,
        by::Lost::Scrolled => false,
    }
}

impl Float {
    /// The window, a pane or a box got another size. A sheet goes along with what it belongs to and closes with it. A menu
    /// closes, as every menu of a system does.
    fn goes_along(&mut self, doc: &mut Document, nova: &Nova) {
        let [low, high] = &mut self.stands;
        if let Some((open, node, _)) = &self.sheet {
            match at(doc, nova, &open.under, *node, low) {
                Some(it) => stands(doc, open, *node, Some(it)),
                None if self.hung && outlives(doc, open, *node, low) => {}
                None if self.hung
                    && !(matches!(open.under, Under::Box(..))
                        && doc.is_attached(*node)
                        && open.under.pressed().is_some_and(|id| doc.get_element_by_id(id).is_some())) =>
                {
                    let (name, under) = (open.name, open.under.clone());
                    hand(doc, move |n| {
                        if n.is_open_at(name, &under) {
                            n.shut()
                        }
                    });
                }
                None => {}
            }
        }
        if let Some((open, node, _)) = &self.top {
            match at(doc, nova, &open.under, *node, high) {
                Some(it) => stands(doc, open, *node, Some(it)),
                None if open.under == Under::Window || outlives(doc, open, *node, high) => {}
                // What was said yes to goes on, and how it ends is read where it was asked.
                None if open.name == yes::NAME && yes::stays(nova) => {}
                None => hand(doc, Nova::shut_over),
            }
        }
        let menu = nova.see::<Last>().0.borrow().as_ref().map(|(_, menu, room)| (*menu, *room));
        if let Some((menu, room)) = menu.filter(|(menu, _)| menu.is_open(doc))
            && Room::of(doc, room.1.map(|it| it.0)) != room
        {
            menu.close(doc);
        }
    }

    pub fn new(window: NodeId) -> Self {
        Self {
            window,
            sheet: None,
            top: None,
            hung: false,
            stands: Default::default(),
            from: None,
            noted: None,
            round: false,
            went: None,
        }
    }

    /// Over the foot of the window, under the pane that it is about or that is in front, where nothing is read. When the foot is full there, over that
    /// pane, as low as nothing that can be pressed is there. It stays as long as that is so.
    fn place_note(&mut self, doc: &mut Document, nova: &Nova) {
        let larger = nova.larger();
        let all = |doc: &Document, what: &str| doc.query_all(what).unwrap_or_default();
        let (Some(notes), Some(note)) = (all(doc, ".notes").pop(), all(doc, ".note:not(.bye)").pop()) else {
            self.noted = None;
            return;
        };
        let own = nova.note_pane().and_then(|it| doc.get_element_by_id(&format!("pane-{it}")));
        let sheet = all(doc, ".sheet:not(.bye) .set").pop();
        let pane = sheet.or(own).or_else(|| all(doc, ".pane.on").pop()).unwrap_or(self.window);
        let (pane, note) = (doc.rect(pane).raw(), doc.rect(note).raw());
        let left = pane.x + (pane.w - note.w) / 2.0;
        let around = AROUND * larger;
        let near = |r: &Rect| r.w > 0.0 && r.h > 0.0 && r.x < left + note.w + around && r.x + r.w > left - around;
        // Of what scrolls only as much as one sees.
        let seen = |doc: &mut Document, it: NodeId| {
            let mut r = doc.rect(it).raw();
            if let Some(room) = doc.closest(it, ".scrolls").filter(|room| *room != it).map(|room| doc.rect(room).raw())
            {
                let end = (r.y + r.h).min(room.y + room.h);
                r.y = r.y.max(room.y);
                r.h = end - r.y;
            }
            r
        };
        let own = all(doc, ".note button");
        // What lies behind the settings is not pressed.
        let reached = |doc: &Document, it: NodeId| {
            sheet.is_none() || [".sheet", ".foot"].iter().any(|what| doc.closest(it, what).is_some())
        };
        let mut pressed = all(doc, PRESSED);
        pressed.retain(|it| !own.contains(it) && reached(doc, *it));
        let pressed: Vec<Rect> = pressed.into_iter().map(|it| seen(doc, it)).filter(near).collect();
        // How much it lies over, and then how much it nearly touches.
        let covers = |top: f32| {
            let all = |around: f32| {
                pressed.iter().filter(|r| r.y < top + note.h + around && r.y + r.h > top - around).count()
            };
            (all(0.0), all(around))
        };
        let room = (pane.h - note.h - UNDER * larger).max(0.0);
        let foot = all(doc, ".foot").pop().map(|it| doc.rect(it).raw()).filter(|foot| note.h <= foot.h);
        let foot = foot.map(|foot| foot.y + (foot.h - EDGE * larger - note.h) / 2.0);
        // In the foot it goes aside for what stands there, as long as it is under its pane.
        let aside = foot.and_then(|top| {
            let middle = pane.x + pane.w / 2.0;
            let (mut from, mut to) = (pane.x, pane.x + pane.w);
            for it in all(doc, PRESSED).into_iter().filter(|it| !own.contains(it)) {
                let r = seen(doc, it);
                if r.w <= 0.0 || r.y >= top + note.h + around || r.y + r.h <= top - around {
                    continue;
                }
                if r.x + r.w / 2.0 < middle { from = from.max(r.x + r.w) } else { to = to.min(r.x) }
            }
            let (from, to) = (from + around, to - around - note.w);
            (from <= to).then(|| (top, left.clamp(from, to) - left))
        });
        if let Some((top, aside)) = aside {
            return self.stands(doc, notes, (pane, note.h, top, aside), larger);
        }
        if self.noted.is_some_and(|(over, h, top, _)| over == pane && h == note.h && covers(top).0 == 0) {
            return;
        }
        let tops = (0..=(room / (STEP * larger)) as u32).map(|n| pane.y + room - n as f32 * STEP * larger);
        // The lowest that is free. Where all is full it lies over as little as it can, and a press goes through it.
        let top = foot.into_iter().chain(tops).min_by_key(|top| covers(*top)).unwrap_or(pane.y);
        self.stands(doc, notes, (pane, note.h, top, 0.0), larger);
    }

    fn stands(&mut self, doc: &mut Document, notes: NodeId, at: (Rect, f32, f32, f32), larger: f32) {
        if self.noted != Some(at) {
            self.noted = Some(at);
            let [x, y, w] = [at.0.x + at.3, at.2, at.0.w].map(|it| it / larger);
            doc.set_style(notes, format!("left: {x}px; top: {y}px; width: {w}px"));
        }
    }

    fn open(&mut self, doc: &mut Document, nova: &Nova, open: Open, top: bool) {
        // The one before is drawn until it has faded. It can be the same one, and whoever looks for a name means this one.
        for it in doc.query_all(".sheet.bye [id]").unwrap_or_default() {
            doc.remove_attr(it, "id");
        }
        let node = doc.create(Tag::Div);
        doc.add_class(node, "sheet");
        doc.add_class(node, "glass");
        // One reads whole lists there, as in Settings: "too transparent to read anything" (decided 88).
        doc.toggle_class(node, "deep", matches!(open.name, crate::left::OVER | nova_desk::words::SETTLED));
        // Its glass lies in it by itself: `.foot-glass`.
        doc.toggle_class(node, "foot-holds", open.name == crate::foot::ACTIVITY);
        doc.set_attr(node, "role", "dialog");
        doc.set_attr(node, "aria-label", open.name);
        let invoker = open.under.node(doc);
        // A layer is laid out where it hangs, so this one is as wide as the view and stands on the line.
        let view =
            invoker.filter(|_| matches!(open.under, Under::Box(..))).and_then(|it| doc.closest(it, ".box-above"));
        let view = view.and_then(|it| doc.query_all_in(it, ".over-slot").ok()?.first().copied());
        doc.append(view.unwrap_or(self.window), node);
        doc.toggle_class(node, "over-sheet", view.is_some());
        doc.show_top_layer(node, LayerTier::Popover, InputTrap::None);
        let by = if let Under::Pressed(by) = &open.under { Some(by.clone()) } else { None };
        by::sheet(doc, node, (invoker, by.clone()), top);
        let place = place(doc, nova, &open.under);
        let pressed = by.is_some() && invoker.is_some();
        self.stands[usize::from(top)] = by::Stands::default();
        if !top {
            self.hung = place.is_some() || view.is_some() || pressed;
        }
        if let Some((place, sizing)) = place {
            doc.set_layer_anchor_sizing(node, Some(place), sizing);
        } else if let Under::Face(name) = open.under {
            doc.add_class(node, &format!("from-{name}"));
            doc.add_class(node, "deep");
        } else if pressed {
            // `goes_along` gives it its place before it is seen.
            doc.add_class(node, "at-press");
        } else if view.is_none() {
            doc.add_class(node, middle_of(open.name));
        }
        doc.set_layer_light_dismiss(node, invoker);
        // Who came by key to what opened it is there again after Escape. A press beside it goes to the box, as ever.
        let from = doc.focused().filter(|it| doc.matches(*it, ":focus-visible:not(input):not(textarea)"));
        doc.on_layer_dismiss_with_reason(node, move |doc, why| {
            if why == DismissReason::Light && top {
                hand(doc, yes::beside);
            }
            hand(doc, if top { Nova::shut_over } else { Nova::shut });
            if why == DismissReason::Request
                && let Some(from) = from
            {
                hand(doc, move |n| {
                    n.later(move |doc, _| {
                        if doc.contains(from) {
                            doc.focus(from)
                        }
                    })
                });
            }
        });
        // Nova stays while one works beside it. In every other sheet Tab goes round, and not to what lies under it.
        doc.set_focus_boundary(node, open.name != crate::reach::NAME);
        let mut inside = (open.make)(doc, node, nova);
        inside.draw(doc, nova, &News::first());
        rests(doc);
        self.from = invoker.filter(|_| !matches!(open.under, Under::Face(_) | Under::Box(..)));
        *(if top { &mut self.top } else { &mut self.sheet }) = Some((open, node, inside));
    }
}

/// Yes deletes for good or hands something out: the keyboard is at the no, so that a quick Enter does neither.
pub fn safe(doc: &mut Document, at: NodeId, no: &str) {
    let has = doc.focused().is_some_and(|it| doc.inclusive_ancestors(it).any(|it| it == at));
    if !has {
        let node = doc.query_all_in(at, no).ok().and_then(|it| it.first().copied());
        node.into_iter().for_each(|it| doc.focus(it));
    }
}

impl Area for Float {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let round = crate::first::round::is_alone(nova) && nova.note().is_none();
        let opens = news.own::<Mine>() || news.own::<Top>() || news.any(|show| matches!(show, Show::Tabs));
        if opens || news.any(|show| matches!(show, Show::Note(_) | Show::Tidied)) || round || self.round {
            self.round = round;
            // It stays for long, so it lies over nothing that one opened.
            let free = !round
                && nova.note().is_none()
                && !nova.small
                && told(nova.desk.over()).is_none()
                && nova.see::<Mine>().0.is_none()
                && nova.see::<Top>().0.is_none();
            self.went = free.then(|| nova.desk.went_away()).flatten();
            let notes = ui!(retain doc, self.window =>
                <div class="notes" role="status">
                    for words in nova.note().into_iter(), key = words.to_owned() {
                        <p class="glass note" class:stays={!nova.note_goes() || nova.way().is_some()} exit={ExitTransition::class("bye")}>
                            <span>{words}</span>
                            if let Some((says, does)) = nova.way() {
                                <button id="note-undo" class="act page-way" on:click={press(move |n| { n.untell(); does(n); })}>{says}</button>
                            }
                            if !nova.note_goes() {
                                if nova.warns_of_a_connection() { <button class="act page-way" on:click={press(|n| control::open(n, List::Connected))}>"Connections"</button> }
                                <button class="icon" title="Close" aria-label="Close" on:click={press(Nova::heeds)}><i:x/></button>
                            }
                        </p>
                    }
                    if round { <div class="glass note stays note-round" exit={ExitTransition::class("bye")}>{|doc: &mut Document, at| crate::first::round::draw(doc, at, nova)}</div> }
                    if let Some(it) = &self.went {
                        <p id="tidied" class="glass note stays" exit={ExitTransition::class("bye")}>
                            <span>{&it.says}</span>
                            <button class="act page-way" on:click={press(|n| n.act(|d| d.bring_back_tidied()))}>"Reopen"</button>
                            if it.never {
                                <button class="act page-way" title="Never settle sessions or close tabs" aria-label="Never settle sessions or close tabs" on:click={press(|n| n.act(|d| d.never_tidy()))}>"Never"</button>
                            }
                            <button class="icon" title="Close" aria-label="Close" on:click={press(|n| n.act(|d| d.heard_of_tidied()))}><i:x/></button>
                        </p>
                    }
                </div>
            );
            // Over the settings, too.
            doc.show_top_layer(notes, LayerTier::Tooltip, InputTrap::None);
        }
        if news.own::<Mine>() || news.any(|show| matches!(show, Show::Tabs)) {
            let wanted = told(nova.desk.over()).or_else(|| nova.see::<Mine>().0.clone());
            let same = |a: &Open, b: &Open| a.name == b.name && a.under == b.under;
            if !matches!((&self.sheet, &wanted), (Some((a, ..)), Some(b)) if same(a, b)) {
                if let Some((_, node, _)) = self.sheet.take() {
                    doc.retire_top_layer(node);
                    doc.exit_node(node, ExitTransition::class("bye"));
                }
                // Tab does not go through what lies under Nova's glass.
                let under = wanted.as_ref().is_some_and(|it| it.name == crate::reach::NAME);
                for it in doc.query_all(".left, .beside-list").unwrap_or_default() {
                    if under { doc.set_attr(it, "inert", true) } else { doc.remove_attr(it, "inert") }
                }
                if let Some(open) = wanted {
                    self.open(doc, nova, open, false);
                }
            }
        }
        if news.own::<Top>() {
            let wanted = nova.see::<Top>().0.clone();
            if !matches!((&self.top, &wanted), (Some((a, ..)), Some(b)) if a.name == b.name && a.under == b.under) {
                if let Some((_, node, _)) = self.top.take() {
                    doc.retire_top_layer(node);
                    doc.exit_node(node, ExitTransition::class("bye"));
                }
                if let Some(open) = wanted {
                    self.open(doc, nova, open, true);
                }
            }
        }
        if let Some((_, _, inside)) = &mut self.top {
            inside.draw(doc, nova, news);
        }
        if let Some((_, _, inside)) = &mut self.sheet {
            inside.draw(doc, nova, news);
        }
    }

    fn beat(&mut self, doc: &mut Document, nova: &Nova) -> Option<f64> {
        let both = [&mut self.sheet, &mut self.top].into_iter().flatten();
        both.filter_map(|(_, _, inside)| inside.beat(doc, nova)).reduce(f64::min)
    }

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        if nova.note().is_some() || self.round || self.went.is_some() {
            self.place_note(doc, nova);
        }
        self.goes_along(doc, nova);
        // The cards of the foot have glass of their own, and one in the view of a box stands in its talk.
        let glass = |it: &NodeId| !doc.has_class(*it, "foot-holds") && !doc.has_class(*it, "over-sheet");
        let sheets: Vec<_> = self.sheet.iter().chain(&self.top).map(|it| it.1).filter(glass).collect();
        crate::signs::under::lies(doc, &sheets);
        // What came last grows from what was pressed for it.
        if let Some((_, node, inside)) = self.top.as_mut() {
            if let Some(from) = self.from.take() {
                let from = middle(doc, from);
                grows(doc, nova, *node, from);
            }
            inside.fit(doc, nova);
        }
        if let Some((_, node, inside)) = &mut self.sheet {
            if let Some(from) = self.from.take() {
                let from = middle(doc, from);
                grows(doc, nova, *node, from);
            }
            inside.fit(doc, nova);
        }
    }
}
