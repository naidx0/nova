//! Middle: the panes of the tab in front, side by side. They lie at places of their own and not in each other, so what
//! one shows stays as it is when another comes or goes. What stands in one is an area of its own: see `areas::pane`.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet, hash_map::Entry};

use nova_desk::{Area as Place, Aside, Divider, Hold, Opens, Pane, PaneId, Show, Side, Sign, Tab, TabId, View, words};
use nova_model::{Kind, ThingId};
use stencil_kit::MenuItem;
use stencil_ui::gfx::{Rect, Vec2};
use stencil_ui::{Document, Event, ExitTransition, NodeId, PointerButton, Sheet, sheet, ui};

use crate::areas::{self, Area};
use crate::changes::{self, Changes};
use crate::files::{self, Files};
use crate::float::Under;
use crate::grip::grip;
use crate::keys::here;
use crate::left::change::{self, Named};
use crate::news::News;
use crate::nova::Nova;
use crate::over::larges;
use crate::press::{hand, in_groups, item, press, soon};
use crate::start::Icon;
use crate::talk::keep;
use crate::windows::{self, Lending};
use crate::{float, gives, glide, left, marks, moving, pages, reach, rooms, terminal, top};

mod holds;

/// A talk beside its side, and the side: no narrower than this.
pub const WITH_SIDE: (f32, f32) = (480.0, 328.0);
/// Three sessions beside each other, or more: each no narrower than this.
const EACH: f32 = 420.0;
/// Two beside each other: each no narrower than this.
const TALK: f32 = 368.0;
/// In a window that is narrower the side lies over its talk.
pub const OVER: f32 = 900.0;

#[cfg(test)]
pub mod tests;

pub const SHEET: Sheet = sheet!("panes.css");

/// Stays free beside the panes.
const BESIDE: f32 = 16.0;

/// Its place, what stands there, and whether that is known for a page or a terminal.
type Key = (PaneId, View, bool);

pub struct Panes {
    at: NodeId,
    bodies: HashMap<Key, Box<dyn Area>>,
    /// The tab as it was drawn last.
    was: (Option<TabId>, Vec<Pane>),
    /// What says how large each of them is, and how all stood before that changed, with the halves that are new since.
    sizes: Option<Sizes>,
    goes: Option<(Vec<Stood>, Vec<Half>)>,
    /// Halves that go, where one saw each, and the pane that gets its room and covers it, over which sides.
    leaves: Vec<(NodeId, Rect, PaneId, [bool; 4])>,
    /// They are still on the screen.
    gone: Vec<NodeId>,
    /// Whoever stands in the tab in front, at the head of a pane or behind another.
    shown: HashSet<ThingId>,
}

/// How the list is, how wide it and what is beside the panes are, the window, and each pane with its part of the room.
type Sizes = ((bool, bool), [f32; 4], Option<TabId>, Vec<(PaneId, Place)>);

/// A new half: which one it is, the one that made room for it, and at which sides it comes out of that one's edge, from the top
/// round to the left.
type Half = (PaneId, PaneId, [bool; 4]);

/// Where one saw a pane, and where what is in it stood: its body, and each thing in its head.
struct Stood {
    pane: NodeId,
    seen: Rect,
    /// The column of its words, and where that began.
    column: Option<(NodeId, f32)>,
    parts: Vec<(NodeId, Vec2)>,
    /// The rows of a talk that stands at its very top, and where they began: a head that comes over them moves them down.
    /// Further down the talk keeps what one reads where it is.
    rows: Option<(NodeId, f32)>,
}

/// Where the rows in this scroll begin in the window.
fn begins(doc: &Document, rows: NodeId) -> f32 {
    let down = doc.parent(rows).map_or(0.0, |it| doc.node(it).scroll.y);
    doc.offset_in(rows, doc.root()).y - down
}

fn stood(doc: &Document, pane: NodeId, words: bool) -> Stood {
    let parts = doc.query_all_in(pane, ".body, .pane-head > *").unwrap_or_default();
    let of = |it: NodeId| (it, doc.offset_in(it, doc.root()));
    let column = doc.query_all_in(pane, ".dock-in, .trace-rows").ok().filter(|_| words);
    let column = column.and_then(|it| it.first().copied()).map(|it| (it, doc.offset_in(it, doc.root()).x));
    let rows = doc.query_all_in(pane, ".talk-rows").ok().and_then(|it| it.first().copied());
    let rows = rows.filter(|it| doc.parent(*it).is_some_and(|it| doc.node(it).scroll.y < 1.0));
    let rows = rows.map(|it| (it, begins(doc, it)));
    Stood { pane, seen: glide::seen(doc, pane), column, parts: parts.into_iter().map(of).collect(), rows }
}

#[cfg(test)]
thread_local! { pub static FRAMES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

/// So many sessions have room beside each other, also when one fills it now: the list comes back with the others.
pub fn most_beside(nova: &Nova) -> usize {
    let list = if nova.narrow { 0.0 } else { nova.left_wide() };
    let room = nova.wide - list - BESIDE - reach::panel(nova);
    ((room + GAP) / (EACH + GAP)) as usize
}

/// The side of a session has room beside it, with the list as the person has it.
pub fn has_side(nova: &Nova) -> bool {
    has_sides(nova, 1)
}

/// The same for the side of this session, beside those that the others have already.
pub fn has_side_of(nova: &Nova, thing: ThingId) -> bool {
    let its = nova.desk.tab().and_then(|tab| tab.pane_of(View::Thing(thing)));
    let others =
        |tab: &Tab| tab.panes().iter().filter(|it| !tab.tools(it.id).is_empty() && tab.owner(it.id) != its).count();
    has_sides(nova, 1 + nova.desk.tab().map_or(0, others))
}

fn has_sides(nova: &Nova, sides: usize) -> bool {
    let list = if nova.desk.slim() { SLIM } else { nova.list_wide() };
    let wants = match nova.desk.tab().map_or(1, Tab::sessions_beside) {
        0 | 1 => WITH_SIDE.0 + WITH_SIDE.1,
        2 => 2.0 * (TALK + GAP) + sides as f32 * (WITH_SIDE.1 + GAP) - GAP,
        // It comes in as one more column, as wide as they are. See `needs`.
        many => (many + sides) as f32 * (EACH + GAP),
    };
    !nova.large() && nova.wide >= OVER.max(list + wants + 24.0 + reach::panel(nova))
}

// A middle column gives four points to each divider. Of three sessions or more in `shown` none gives its room to a page.
fn needs<'a>(nova: &'a Nova, room: f32, shown: &Tab) -> impl Fn(&Pane) -> f32 + Copy + use<'a> {
    let tab = nova.desk.tab();
    let sessions = shown.sessions_beside();
    let least = if sessions > 2 && shown.panes().len() > sessions { EACH + GAP } else { TALK };
    move |p: &Pane| match p.view {
        _ if tab.is_some_and(|t| !t.tools(p.id).is_empty()) => {
            if nova.wide < OVER { room } else { WITH_SIDE.1 }
        }
        View::Thing(id) if talks(nova, id) && nova.desk.aside(p.id) == Some(Aside::Shown) => {
            if tab.is_some_and(|t| t.full.is_some() || t.panes().len() > 2) { least } else { WITH_SIDE.0 }
        }
        View::New(_) => least,
        View::Thing(id) if talks(nova, id) => least,
        _ => 328.0,
    } / room.max(1.0)
}

impl Panes {
    pub fn new(at: NodeId) -> Self {
        Self {
            at,
            bodies: HashMap::new(),
            was: (None, vec![]),
            sizes: None,
            goes: None,
            leaves: vec![],
            gone: vec![],
            shown: HashSet::new(),
        }
    }

    /// The places and the heads. Gives the node in which each body stands.
    fn frames(&mut self, doc: &mut Document, nova: &Nova) -> Vec<(Key, NodeId)> {
        #[cfg(test)]
        FRAMES.set(FRAMES.get() + 1);
        let tab = nova.desk.tab();
        let all = tab.map_or(vec![], |it| it.views()).into_iter().filter_map(View::thing);
        self.shown = all.chain(nova.desk.nova()).collect();
        let room = doc.viewport.w / nova.larger()
            - if nova.narrow || nova.large() { 0.0 } else { nova.left_wide() }
            - BESIDE
            - reach::panel(nova);
        // A narrow window has eight points free on both sides. The list already occupies the left margin otherwise.
        let across = room + if nova.narrow || nova.large() { 0.0 } else { 8.0 };
        let folded = crate::first::folded(nova);
        let (shown, behind) =
            tab.map(|t| t.fitting(|tab| folded.is_some() || tab.fit_width(needs(nova, room, tab)))).unzip();
        let behind = behind.unwrap_or_default();
        // The command centre is in no tab.
        let whole = Place { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };
        let mut panes =
            shown.as_ref().map_or_else(|| vec![Pane { id: 0, view: View::Control, area: whole }], Tab::panes);
        if let Some((page, _)) = folded
            && let Some(left) = panes.iter_mut().find(|p| p.view == View::New(page))
        {
            left.area = whole;
        }
        for (key, body) in &mut self.bodies {
            if !panes.iter().any(|it| (it.id, it.view) == (key.0, key.1)) {
                body.leaves(doc, nova);
            }
        }
        crate::talk::sees::shown(doc, nova, panes.iter().map(|it| it.view));
        let was = std::mem::replace(&mut self.was, (tab.map(|t| t.id), panes.clone()));
        let same = was.0 == self.was.0;
        let pulls = crate::grip::held(doc);
        let new = panes.iter().filter(|pane| same && !was.1.iter().any(|it| it.id == pane.id));
        let halves: Vec<Half> =
            new.filter_map(|it| comes_out(it.area, &was.1).map(|(of, sides)| (it.id, of, sides))).collect();
        let out = was.1.iter().filter(|it| !panes.iter().any(|now| now.id == it.id));
        let out: Vec<_> =
            out.filter_map(|it| Some((doc.get_element_by_id(&format!("pane-{}", it.id))?, it.clone()))).collect();
        self.leaves.clear();
        let several = panes.len() + behind.len() > 1 + usize::from(folded.is_some());
        let front = tab.map_or(0, |t| t.at);
        let mut hosts = vec![];
        // A window can stand before its engine has said what is in it. Until then a page or a terminal is taken for a talk.
        let tool = |it: &Pane| matches!(it.view, View::Thing(id) if nova.desk.thing(id).is_some_and(|t| matches!(t.kind, Kind::Page { .. } | Kind::Terminal { .. })));
        let key = |it: &Pane| (it.id, it.view, tool(it) || self.bodies.contains_key(&(it.id, it.view, true)));
        let now: Sizes = (
            (nova.slim(), nova.large()),
            [room, doc.viewport.w, doc.viewport.h, nova.larger()],
            tab.map(|it| it.id),
            panes.iter().map(|it| (it.id, it.area)).collect(),
        );
        if let Some(was) = self.sizes.replace(now).filter(|it| Some(it) != self.sizes.as_ref()) {
            let now = self.sizes.as_ref().unwrap();
            // The list goes also by key: without that nobody sees where the page went. A window that is pulled, another tab and
            // what is in the hand are there at once, and a plan that comes by itself.
            let list = was.0 != now.0;
            let moves = !pulls
                && !crate::plans::came(nova)
                && !crate::pace::at_once(doc)
                && was.1[1..] == now.1[1..]
                && was.2 == now.2;
            let moves = moves && !nova.narrow && (list || !doc.has_class(doc.root(), "by-key"));
            let all = panes.iter().filter_map(|it| Some((it, doc.get_element_by_id(&format!("pane-{}", it.id))?)));
            let all: Vec<_> = all.map(|(it, node)| stood(doc, node, words(nova, it.view))).collect();
            all.iter().for_each(|it| glide::lets_go(doc, it.pane));
            self.goes = moves.then_some((all, halves));
            for it in std::mem::take(&mut self.gone) {
                if doc.contains(it) {
                    doc.remove(it);
                }
            }
            for (node, it) in out.iter().filter(|_| moves && same) {
                // A web page and the picture of another window lie there by themselves, and would need a second one.
                let alone = doc.query_all_in(*node, ".page-lies").is_ok_and(|it| !it.is_empty());
                if let Some((of, sides)) =
                    comes_out(it.area, &panes).filter(|_| !alone && !matches!(it.view, View::Windows(_)))
                {
                    self.leaves.push((*node, glide::seen(doc, *node), of, sides));
                    glide::lets_go(doc, *node);
                }
            }
        }
        doc.toggle_class(self.at, "large", nova.large());
        ui!(retain doc, self.at =>
            <main id="panes" class="panes">
                for pane in panes.iter(), key = pane.id {
                    <section id={format!("pane-{}", pane.id)} class="pane" class:install-output={folded.is_some_and(|(_, id)| pane.view.thing() == Some(id))} class:on={pane.id == front || !several} class:plan-beside={pane.view.thing().is_some_and(|id| panes.iter().any(|it| it.view == View::Plan(id)))}
                        style={place(pane.area)} exit={ExitTransition::class("pane-gone")}
                        aria-label={called(nova, pane.view)}
                        on:pointerdown={press({
                            let id = pane.id;
                            move |n| focus(n, id)
                        })}>
                        // The command centre says itself what it is, and so do Usage and a new tab, which have a head only for their cross.
                        if pane.view != View::Control && (several || !matches!(pane.view, View::Usage | View::Connections | View::New(_))) { <div class="pane-head-place" class:head-floats={!several && alone(nova, pane)}>{|doc: &mut Document, at| head(doc, at, nova, pane, several, &behind, wide(pane.area, across))}</div> }
                        {|doc: &mut Document, at| host(doc, at, key(pane), words(nova, pane.view).then(|| wide(pane.area, across)), &mut hosts)}
                    </section>
                }
                for (line, ends) in shown.iter().filter(|_| folded.is_none()).flat_map(|t| t.dividers().into_iter().map(|it| (it, if it.down { (0.0, 1.0) } else { t.ends(&it, needs(nova, room, t)) }))), key = line.id {
                    <div class="between" style={between(line)}>
                        {|doc: &mut Document, at| divider(doc, at, line, ends)}
                    </div>
                }
                if !nova.narrow && !nova.large() {
                    <div class="between beside-list">{|doc: &mut Document, at| beside(doc, at, nova)}</div>
                }
            </main>
        );
        for (node, _) in out {
            if !doc.contains(node) {
                continue;
            }
            if self.leaves.iter().any(|it| it.0 == node) {
                // It is a picture of itself now, and no pane any more.
                doc.toggle_class(node, "pane", false);
                doc.toggle_class(node, "on", false);
                doc.remove_attr(node, "id");
                self.gone.push(node);
            } else {
                doc.remove(node);
            }
        }
        hosts
    }
}

impl Area for Panes {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        // The head of Nova's talk says how much it does by itself.
        if news.any(|show| {
            matches!(show, Show::Tabs | Show::Edge | Show::List) || *show == Show::Control && nova.desk.at_nova()
        }) || news.about(&nova.desk, &self.shown)
            || crate::first::changed(news)
            || crate::control::cards::changed(nova, news)
            || news.own::<left::Mine>()
            || news.own::<pages::Web>()
            || news.own::<Files>()
            || news.own::<Lending>()
            || news.own::<Changes>()
        {
            let hosts = self.frames(doc, nova);
            self.bodies.retain(|key, _| hosts.iter().any(|(it, _)| it == key));
            for (key, at) in hosts {
                match self.bodies.entry(key) {
                    Entry::Occupied(mut body) => body.get_mut().draw(doc, nova, news),
                    Entry::Vacant(slot) => {
                        slot.insert(areas::pane(doc, at, key.1, nova)).draw(doc, nova, &news.for_new_area());
                    }
                }
            }
        } else {
            self.bodies.values_mut().for_each(|body| body.draw(doc, nova, news));
        }
    }

    fn beat(&mut self, doc: &mut Document, nova: &Nova) -> Option<f64> {
        self.bodies.values_mut().filter_map(|body| body.beat(doc, nova)).reduce(f64::min)
    }

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        self.bodies.values_mut().for_each(|body| body.fit(doc, nova));
        let Some((all, halves)) = self.goes.take() else { return };
        let node = |id: PaneId, doc: &Document| doc.get_element_by_id(&format!("pane-{id}"));
        for (gone, from, of, sides) in std::mem::take(&mut self.leaves) {
            if let Some(of) = node(of, doc).filter(|_| doc.contains(gone)) {
                let to = edge_of(glide::seen(doc, gone), glide::seen(doc, of), sides, GAP * nova.larger());
                glide::covered(doc, gone, from, to, glide::SLIDES);
            }
        }
        for (id, of, sides) in halves {
            let Some(new) = node(id, doc) else { continue };
            if let Some(of) = node(of, doc).and_then(|of| all.iter().find(|it| it.pane == of)) {
                let from = edge_of(glide::seen(doc, new), of.seen, sides, GAP * nova.larger());
                glide::shapes(doc, new, from, glide::SLIDES);
            }
        }
        all.into_iter().for_each(|it| aside(doc, it));
    }
}

/// Its edge goes to where it stands now, and what is in it goes along: the column of its words from where that began to where it
/// begins, so that nothing is ever cut at its left, the
/// buttons in its head with the side that they stand at, and anything else with its left edge.
fn aside(doc: &mut Document, was: Stood) {
    let long = glide::SLIDES;
    if !doc.is_attached(was.pane) {
        return;
    }
    glide::shapes(doc, was.pane, was.seen, long);
    for (it, at) in was.parts {
        if !doc.is_attached(it) {
            continue;
        }
        let mut by = at - doc.offset_in(it, doc.root());
        if let Some((column, begun)) =
            was.column.filter(|column| doc.has_class(it, "body") && doc.is_attached(column.0))
        {
            // Its end stands on the lower edge, which no head moves.
            by = Vec2::new(begun - doc.offset_in(column, doc.root()).x, 0.0);
        }
        if by.x.abs().max(by.y.abs()) > 0.5 {
            glide::goes(doc, it, by, long);
        }
    }
    if let Some((rows, at)) = was.rows.filter(|it| doc.is_attached(it.0)) {
        let by = at - begins(doc, rows);
        if by.abs() > 0.5 {
            glide::goes(doc, rows, Vec2::new(0.0, by), long);
        }
    }
}

/// What stands at the head of a pane.
pub fn called(nova: &Nova, view: View) -> Cow<'_, str> {
    match view {
        View::Windows(thread) => windows::called(nova, thread).into(),
        _ => nova.desk.look(view).name.into(),
    }
}

/// Its tab says already what it is, on top or beside the talk.
pub fn is_said(nova: &Nova, view: View) -> bool {
    nova.desk
        .tab()
        .is_some_and(|t| nova.desk.names(t) == view || t.pane_of(view).is_some_and(|pane| !t.tools(pane).is_empty()))
}

/// What the head says of a pane without a line of its own. A terminal says where its shell is and what runs in it, and until
/// its computer has said that where it began. The numbers of usage are their own head, and an empty one is only to be filled.
fn title(nova: &Nova, view: View) -> String {
    let its = view.thing().and_then(|it| nova.desk.thing(it));
    let runs = its.filter(|it| matches!(it.kind, Kind::Terminal { .. }));
    let name = || called(nova, view).into_owned();
    let says = match (view, runs) {
        (View::New(_) | View::Usage | View::Connections, _) => String::new(),
        (_, Some(it)) => terminal::says(nova, it.id).unwrap_or_else(|| {
            let began = || nova.desk.project_at(it.id)?.folder.map(nova_desk::words::short_path);
            if is_said(nova, view) { began().unwrap_or_default() } else { name() }
        }),
        _ => name(),
    };
    // A talk has its computer under the box. What one types in a terminal happens there as well.
    match runs.and_then(|it| nova.desk.entry(it.id)?.computer) {
        Some(it) if says.is_empty() => format!("On {it}"),
        Some(it) => format!("{says} on {it}"),
        None => says,
    }
}

/// What one reads, which is wrapped once for where it ends while its pane still moves.
fn words(nova: &Nova, view: View) -> bool {
    matches!(view, View::New(_) | View::Trace(_))
        || view.thing().is_some_and(|it| matches!(view, View::Thing(_)) && talks(nova, it))
}

/// Where the body stands. Another view is another node, so nothing of the last one is left over. `most` is said here and to
/// nothing inside: what is handed down goes through the whole talk for every width of an edge that is pulled.
fn host(doc: &mut Document, at: NodeId, key: Key, most: Option<f32>, all: &mut Vec<(Key, NodeId)>) -> NodeId {
    let mut inside = NodeId::default();
    let node = ui!(retain doc, at =>
        <div class="body" style={most.map_or(String::new(), |it| format!("max-width: {it}px"))} on:pointerup={move |doc: &mut Document, ev: &mut Event| {
            // In the side the line of a page or a file stands here and not in the head.
            if doc.closest(ev.target, ".page-line-top, .file-line").is_some() { float::asks(doc, ev, move |n, at| more(n, key.0, at)); }
        }}>for it in [key], key = format!("{:?} {}", it.1, it.2) { <div ref={&mut inside} class="inside"></div> }</div>
    );
    all.push((key, inside));
    clears(doc, node);
    node
}

/// A press anywhere in it gives it the keyboard.
fn focus(nova: &mut Nova, id: PaneId) {
    if nova.desk.tab().is_some_and(|t| t.at != id) {
        nova.act(|d| d.focus_pane(id));
        // A press into words leaves it there: in a plan, or in what one says to a commit. So does one that asked for a menu.
        nova.later(move |doc, _| {
            let there = format!("#pane-{id} textarea, #pane-{id} input, .pop");
            if doc.focused().is_none_or(|it| doc.closest(it, &there).is_none()) {
                hand(doc, Nova::focus_box);
            }
        });
    }
}

/// Which pane made room for a new half, and the sides of that at which it touches it.
fn comes_out(it: Place, was: &[Pane]) -> Option<(PaneId, [bool; 4])> {
    let sides = |a: Place| [a.y, 1.0 - a.x - a.w, 1.0 - a.y - a.h, a.x];
    was.iter().find_map(|p| {
        let (new, old) = (sides(it), sides(p.area));
        let by: [f32; 4] = std::array::from_fn(|n| new[n] - old[n]);
        let inside = by.iter().all(|by| *by > -0.001) && by.iter().any(|by| *by > 0.001);
        inside.then(|| (p.id, by.map(|by| by > 0.001)))
    })
}

/// What one sees of a new half before it moves: from its far side up to the edge of the pane that makes room for it, wherever
/// that is on its way. Where that has not made room for the gap yet it is less than nothing, so the gap is the same all the way.
fn edge_of(new: Rect, of: Rect, [top, right, bottom, left]: [bool; 4], gap: f32) -> Rect {
    let (mut x, mut y, mut ends, mut low) = (new.x, new.y, new.right(), new.bottom());
    if left {
        x = (of.right() + gap).max(x);
    }
    if top {
        y = (of.bottom() + gap).max(y);
    }
    if right {
        ends = (of.x - gap).min(ends);
    }
    if bottom {
        low = (of.y - gap).min(low);
    }
    Rect::new(x, y, ends - x, low - y)
}

/// What lies between two panes.
const GAP: f32 = 8.0;

/// Between two panes are 8 px, and each gives half of them. At the edges of the room nothing is given.
fn edges(from: f32, size: f32) -> (f32, f32) {
    let first = if from < 0.001 { 0.0 } else { 4.0 };
    let last = if from + size > 0.999 { 0.0 } else { 4.0 };
    (first, first + last)
}

fn wide(a: Place, across: f32) -> f32 {
    across * a.w - edges(a.x, a.w).1
}

fn place(a: Place) -> String {
    let ((x, w), (y, h)) = (edges(a.x, a.w), edges(a.y, a.h));
    let part = |part: f32, px: f32| format!("calc({:.4}% + {px}px)", part * 100.0);
    format!("left: {}; top: {}; width: {}; height: {}", part(a.x, x), part(a.y, y), part(a.w, -w), part(a.h, -h))
}

/// A talk that has its tab for itself. The tab and the list say its name, so only its buttons are there, over the talk.
/// Where its name is being written there has to be a place for it.
fn alone(nova: &Nova, pane: &Pane) -> bool {
    matches!(pane.view, View::Thing(it) if talks(nova, it) && nova.desk.nova() != Some(it) && !change::in_head(nova, it))
}

fn head(
    doc: &mut Document,
    at: NodeId,
    nova: &Nova,
    pane: &Pane,
    several: bool,
    behind: &[Pane],
    width: f32,
) -> NodeId {
    let id = pane.id;
    let mut tools: Vec<View> = nova.desk.tab().map_or(vec![], |t| t.tools(id).to_vec());
    let name = &*called(nova, pane.view);
    let thing = pane.view.thing().filter(|it| nova.desk.thing(*it).is_some());
    let naming = thing.filter(|it| change::in_head(nova, *it));
    let called = name.to_string();
    let view = pane.view;
    let is_talk = thing.is_some_and(|it| talks(nova, it)) && matches!(view, View::Thing(_));
    let aside = nova.desk.aside(id).filter(|it| is_talk && (*it != Aside::Empty || thing != nova.desk.nova()));
    // No room for both: what stands there says so as if it were hidden.
    let its = |other: &&Pane| {
        !nova.desk.tab().is_none_or(|t| t.tools(other.id).is_empty()) && nova.desk.talk_of(other.id) == thing
    };
    let waits: Vec<_> = behind.iter().filter(its).map(|it| it.id).collect();
    let count = if aside.is_some() { nova.desk.runs_beside(id, &waits) } else { 0 };
    let waiting = waits.first().copied();
    let shown = aside == Some(Aside::Shown) && waiting.is_none();
    let share =
        rooms::beside(nova, view).map(|(room, _)| (rooms::of(nova, room).map_or(String::new(), rooms::names), room));
    // A talk and only its own tools beside it: the talk is what the tab is, so it is closed with that, and the room beside it
    // is taken. The three points still have both.
    let leads = several && nova.desk.leads(id);
    // A page for itself has its line up here. In a side the names stand here, and the line below them.
    let file = files::of(nova, view);
    let shuts = if tools.is_empty() { "Close pane" } else { HIDES };
    let floats = !several && alone(nova, pane);
    // The talk of one who helps has its own arrow, to the list of them. One is enough.
    let listed = matches!(view, View::Helpers(of) if nova.desk.looked_at(of).is_some());
    let web = tools.is_empty() && (file.is_some() || pages::has_line(nova, view));
    // Changes say themselves what they are, and what there is to do stands where it is done.
    let change = if let View::Changes(it) = view { tools.is_empty().then_some(it) } else { None };
    // The open tab keeps its close button. The others need room for a name as well as their sign.
    let buttons = usize::from(several && !leads) + usize::from(thing.is_some()) + usize::from(share.is_some());
    let mut room = width - 50.0 - 34.0 * buttons as f32 - 142.0 * behind.len() as f32;
    let mut hidden = vec![];
    const FRONT: f32 = 144.0;
    const OTHER: f32 = 92.0;
    // When not all fit, the list of them stands behind them with the number of the others. The same readable minimums hold on
    // either side of the cutoff.
    const LIST: f32 = 30.0;
    const NUMBER: f32 = 16.0;
    let all = FRONT + OTHER * tools.len().saturating_sub(1) as f32;
    let lists = !tools.is_empty() && all > room;
    room -= if lists { LIST } else { 0.0 };
    let stand = top::stand(room, tools.len(), FRONT, OTHER, NUMBER);
    if stand < tools.len() {
        room -= NUMBER;
        let mut others = stand - 1;
        tools.retain(|&tool| {
            if tool == view {
                return true;
            }
            if others > 0 {
                others -= 1;
                return true;
            }
            hidden.push(tool);
            false
        });
    }
    let active = (room - OTHER * tools.len().saturating_sub(1) as f32).clamp(104.0, 200.0);
    let overflow = hidden.len();
    let more_label = words::many(overflow, "more tab", "more tabs");
    let of = nova.desk.talk_of(id);
    let holder = of.filter(|_| overflow > 0);
    let node = ui!(retain doc, at =>
        <div class="pane-head" class:web-head={web} class:glass={floats} on:pointerdown={move |doc: &mut Document, ev: &mut Event| {
            // By all of it but what is typed in, pressed small, or pulled by itself. The address is pressed and pulled.
            if ev.button == PointerButton::Primary && doc.closest(ev.target, "input, .icon, .tools").is_none() {
                moving::grip(doc, ev, Hold::Pane(id), &called);
            }
        }} on:pointerup={move |doc: &mut Document, ev: &mut Event| {
            // Not when it goes down: that brings the pane to the front, which closes every menu.
            if web {
                float::asks(doc, ev, move |n, at| more(n, id, at));
            }
        }}>
            for other in behind.iter().filter(|it| !listed && (!is_talk || !its(it))), key = other.id {
                <div class="other-place">{|doc: &mut Document, at| to_other(doc, at, nova, other)}</div>
            }
            if let Some(it) = change {
                {|doc: &mut Document, at| changes::line(doc, at, nova, it, true)}
            } else if let Some(it) = naming {
                <h2>{|doc: &mut Document, at| change::field(doc, at, Named::Session(it), name)}</h2>
            } else if thing.is_some() && thing == nova.desk.nova() && tools.is_empty() && (nova.narrow || !nova.desk.at_nova()) {
                {|doc: &mut Document, at| reach::head(doc, at, nova)}
            } else if let Some(it) = file.filter(|_| web) {
                {|doc: &mut Document, at| files::line(doc, at, nova, it)}
            } else if web {
                {|doc: &mut Document, at| pages::line(doc, at, nova, pane.view)}
            } else if tools.is_empty() {
                if !floats { <h2 class="fades">{title(nova, view)}</h2> }
            } else {
                <div class="tools" style:--active={active} role="tablist" aria-label="Side pane">
                    for view in tools.iter().copied(), key = format!("{view:?}") {
                        <div class="tool-place">{|doc: &mut Document, at| tool(doc, at, nova, view, of, view == pane.view)}</div>
                    }
                    if let Some(of) = holder {
                        <button id={format!("more-tools-{id}")} class="more-tabs more-tools" aria-haspopup="dialog" title={more_label.clone()}
                            aria-label={more_label} on:click={press(move |n| holds::open(n, of, Under::Below(format!("more-tools-{id}"))))}>{format!("+{overflow}")}<i:{Icon::ChevronDown12} class="small"/></button>
                    }
                    <button id={format!("adds-{id}")} class="icon mid" title="Open another" aria-label="Open another" on:click={press(move |n| adds(n, id))}><i:plus/></button>
                </div>
            }
            if let Some(thing) = thing {
                {|doc: &mut Document, at| if is_talk { rooms::heads(doc, at, nova, thing) } else { rooms::shared_sign(doc, at, nova, thing) }}
            }
            if thing.is_some() && thing == nova.desk.nova() && nova.desk.at_nova() {
                {|doc: &mut Document, at| reach::does_button(doc, at, nova)}
            }
            if let Some((names, _)) = &share {
                <button class="icon" title={format!("Share with {names}")} aria-label={format!("Share with {names}")} on:click={press(move |n| rooms::share_beside(n, view))}><i:{Icon::Users}/></button>
            }
            // An empty one is only to be filled, or closed.
            if thing.is_some() && (!(web && several) || file.is_some()) && change.is_none() {
                <button id={format!("more-{id}")} class="icon" aria-haspopup="menu" title="More" aria-label="More" on:click={press(move |n| more(n, id, Under::Node(format!("more-{id}"))))}>
                    <i:more-horizontal/>
                </button>
            }
            if aside.is_some() {
                <button id={format!("turns-{id}")} class="icon side-turns" class:on={shown} title={if shown { HIDES } else { SHOWS }} aria-expanded={shown.to_string()}
                    aria-label={match (shown, count) { (true, 0) => HIDES.to_owned(), (true, n) => format!("{HIDES}, {n} running"), (false, 0) => SHOWS.to_owned(), (false, n) => format!("{SHOWS}, {n} in it") }}
                    on:click={press(move |n| turns(n, id, shown, waiting))}><i:split/>if count > 0 { <span class="side-many digits">{|doc: &mut Document, at| crate::count::bare(doc, at, &count.to_string())}</span> }</button>
            }
            if several && !leads {
                <button class="icon shuts" title={shuts} aria-label={shuts}
                    on:click={press(move |n| n.act_then_type(|d| d.close_pane(id)))}><i:x/></button>
            }
        </div>
    );
    if doc.state::<Buttons>(node).is_none() {
        doc.set_state(node, Buttons(0.0));
        doc.observe_size(node, |doc, node, room| {
            let wide = room.w / doc.current_zoom(node);
            doc.set_state(node, Buttons(wide));
            clears(doc, node);
        });
    }
    node
}

/// How wide the buttons of a pane are.
struct Buttons(f32);
/// The room that what is in a pane keeps free for them.
struct Clear(f32);

/// Over a talk without a head its buttons lie on its upper corner. What stands there hears how much of it they take, with the
/// air around them: from pane to pane they are more or fewer.
fn clears(doc: &mut Document, at: NodeId) {
    const AIR: f32 = 8.0 + 24.0;
    let Some(pane) = doc.closest(at, ".pane") else { return };
    let head = doc.query_all_in(pane, ".head-floats > .pane-head").unwrap_or_default().first().copied();
    let clear = head.and_then(|it| doc.state::<Buttons>(it)).filter(|it| it.0 > 0.0).map_or(0.0, |it| it.0 + AIR);
    for inside in doc.query_all_in(pane, ".body > .inside").unwrap_or_default() {
        if doc.state::<Clear>(inside).map_or(0.0, |it| it.0) != clear {
            doc.set_state(inside, Clear(clear));
            doc.style(inside).var("--clear", &format!("{clear}px"));
        }
    }
}

fn talks(nova: &Nova, thing: ThingId) -> bool {
    nova.desk.thing(thing).is_some_and(|it| matches!(it.kind, Kind::Thread { .. }))
}

fn split(nova: &mut Nova, id: PaneId, side: Side) {
    nova.act_then_type(|d| {
        d.focus_pane(id);
        d.split(side);
    });
}

/// One name for it, wherever it stands.
pub const BESIDE_IT: &str = "New session to the side";

const HIDES: &str = "Hide side pane";
const SHOWS: &str = "Show side pane";

/// The button of a session: its side goes and comes as it was. With nothing in it, it begins with a new tab.
fn turns(nova: &mut Nova, id: PaneId, shown: bool, waiting: Option<PaneId>) {
    if nova.desk.aside(id) == Some(Aside::Empty) {
        return adds(nova, id);
    }
    if !shown && nova.large() {
        nova.act(|d| d.unfill());
    }
    if shown || matches!(nova.desk.aside(id), Some(Aside::Hidden(_))) {
        nova.act(|d| d.turn_side(id));
    }
    if !shown && let Some(tab) = nova.desk.tab() {
        let of = nova.desk.talk_of(id);
        let side = waiting.or_else(|| tab.tooled_panes().into_iter().find(|it| nova.desk.talk_of(*it) == of));
        // Showing a side can fold the list on the next draw (see start).
        let list = nova.left_wide();
        let narrow = nova.narrow || nova.wide < list + WITH_SIDE.0 + WITH_SIDE.1 + 24.0;
        let room = nova.wide - if narrow { 0.0 } else { list } - BESIDE - reach::panel(nova);
        // Fitting keeps the pane with the keyboard. Move it only if the requested side would be left behind.
        if let Some(side) = side
            && crate::first::folded(nova).is_none()
            && tab.fitting(|t| t.fit_width(needs(nova, room, t))).1.iter().any(|p| p.id == side)
        {
            nova.act(|d| d.focus_pane(side));
        }
    }
    nova.focus_box();
}

/// A new tab in the side of the session in this pane: what runs in it, and what else can be opened there (`fresh`).
fn adds(nova: &mut Nova, id: PaneId) {
    nova.act_then_type(|d| d.open_tool(id, Opens::Page));
}

/// What else can be done with a pane. What has a key says it.
fn more(nova: &mut Nova, id: PaneId, under: Under) {
    let Some(tab) = nova.desk.tab() else { return };
    let view = tab.panes().iter().find(|p| p.id == id).map(|p| p.view);
    let thing = view.and_then(View::thing);
    let thing = thing.filter(|it| nova.desk.nova() != Some(*it));
    let (full, whole) = (tab.full == Some(id), tab.id);
    let leads = nova.desk.leads(id);
    let file = view.and_then(|view| files::of(nova, view));
    let page = view.and_then(|view| pages::of(nova, view)).filter(|_| file.is_none());
    let tool = !tab.tools(id).is_empty();
    let of = |thing: Option<ThingId>, (icon, name, keys, does): (Icon, &str, &str, fn(&mut Nova, ThingId))| {
        thing.map(|it| item(icon, name, move |n| does(n, it)).keys(&here(keys)))
    };
    let first =
        files::MENU
            .map(|it| of(file.filter(|at| it.1 != files::PROGRAM || nova.desk.is_here(*at)), it))
            .into_iter()
            .chain(pages::MENU.map(|it| of(page, it)))
            .chain([page.and_then(|it| pages::fills_here(nova, it))])
            .chain(page.map(|it| {
                pages::was_slow(nova, it).map(|says| item(Icon::Clock, says, move |n| pages::says_why(n, it)))
            }));
    let (larger, fills) = if full { (Icon::Smaller, "Restore pane") } else { (Icon::Larger, "Maximize pane") };
    let shared = thing.is_some_and(|it| rooms::of(nova, it).is_some());
    let people = thing.filter(|it| shared || rooms::local_session(nova, *it) && talks(nova, *it));
    // What it is, where it stands, and what ends it: three kinds of things, each by itself.
    let its = [
        thing.map(|it| item(Icon::Pencil, "Rename", move |n| change::name(n, Named::Session(it)))),
        thing.and_then(|it| crate::talk::forked::offers(nova, it)),
        people.map(|it| {
            let line = item(Icon::Users, if shared { "People in this session" } else { "Invite people" }, move |n| {
                rooms::open(n, it)
            });
            if shared || rooms::invites(nova, it) {
                line
            } else {
                let why = if nova.desk.tells_own(it).is_some() {
                    "This agent's setup shares your personal instructions"
                } else {
                    "This agent can access files outside the folder"
                };
                line.sub(why).disabled(true)
            }
        }),
        view.and_then(|view| rooms::could_share(nova, view)).map(|(room, what)| {
            let names = rooms::of(nova, room).map_or(String::new(), rooms::names);
            item(Icon::Users, format!("Share with {names}"), move |n| n.act(|d| d.put_in(room, what.clone())))
                .keys(&here("Ctrl+Shift+S"))
        }),
        thing
            .filter(|it| keep::can(nova, *it))
            .map(|it| item(Icon::FileText, keep::NAME, move |n| keep::open(n, it, format!("more-{id}")))),
        thing.and_then(|it| crate::talk::may::line(nova, it, format!("more-{id}"))),
        thing
            .filter(|it| nova.desk.thing(*it).is_some_and(|it| it.allowed))
            .map(|it| item(Icon::Undo, words::DISALLOW, move |n| n.act(|d| d.disallow(it)))),
    ];
    let place = [
        gives::offers(nova, view.filter(|_| thing.is_some()).and_then(|it| gives::held_view(nova, it)), under.clone()),
        // A press here has already brought this pane to the front, so what could not begin does not stand there.
        nova.desk.has_room_beside().then(|| {
            item(Icon::Split, BESIDE_IT, move |n| n.act_then_type(|d| d.begin_beside(Some(id)))).keys(&here("Ctrl+D"))
        }),
        Some(
            item(Icon::SplitBelow, "New session below", move |n| split(n, id, Side::Down)).keys(&here("Ctrl+Shift+D")),
        ),
        nova.desk.talk_of(id).map(|_| {
            item(Icon::Globe, "Open a page to the side", move |n| n.act_then_type(|d| d.open_tool(id, Opens::Page)))
        }),
        larges::can_part(nova, whole).then(|| {
            item(Icon::ExternalLink, if tab.panes().len() > 1 { larges::PART_ALL } else { larges::PART }, move |n| {
                larges::part(n, whole)
            })
        }),
        Some(item(larger, fills, move |n| n.act_then_type(|d| d.fill(id))).keys(&here("Ctrl+Shift+Enter"))),
        thing.and_then(|it| crate::talk::leaving::line(nova, it, format!("more-{id}"))),
    ];
    let ends = [
        thing.map(|it| item(Icon::Settle, words::SETTLE, move |n| n.act(|d| d.settle(it, true))).keys(&here("Ctrl+E"))),
        // The side has its own button to hide it.
        view.map(|view| {
            let closes = if tool || leads { "Close tab" } else { "Close pane" };
            let ends = item(Icon::X, closes, move |n| {
                n.act_then_type(|d| {
                    if tool {
                        d.shut_tool(view)
                    } else if leads {
                        d.close_tab(whole)
                    } else {
                        d.close_pane(id)
                    }
                })
            });
            if tool { ends } else { ends.keys(&here("Ctrl+W")) }
        }),
    ];
    let all = in_groups([first.chain(its).collect(), place.into(), ends.into()]);
    nova.menu(under, "Pane options", all);
}

/// The way back to a pane that does not fit beside the others, where every way back is: first, with an arrow.
fn to_other(doc: &mut Document, at: NodeId, nova: &Nova, other: &Pane) -> NodeId {
    let id = other.id;
    let name = &*called(nova, other.view);
    ui!(retain doc, at =>
        <button class="act bare other" title={format!("Open {name}")} on:click={press(move |n| n.act_then_type(|d| { d.unfill(); d.focus_pane(id); }))}><i:arrow-left/><span class="fades">{nova_desk::short_name(name)}</span></button>
    )
}

/// One tool: its picture and its name, and a cross on the one in front or under the pointer.
fn tool(doc: &mut Document, at: NodeId, nova: &Nova, view: View, of: Option<ThingId>, front: bool) -> NodeId {
    let (sign, name) = (nova.desk.look(view).sign, called(nova, view).into_owned());
    let kind = marks::view(nova, view);
    let held = name.clone();
    let sign = if matches!(sign, Sign::Seen) { Sign::None } else { sign };
    ui!(retain doc, at =>
        <div class="tool" class:on={front} on:pointerdown={move |doc: &mut Document, ev: &mut Event| {
            if let Some(of) = of {
                float::asks(doc, ev, move |n, at| holds::menu(n, view, of, at));
            }
        }}>
            <button class="tool-name" role="tab" aria-selected={front.to_string()} aria-label={name.clone()} title={name.clone()}
                on:pointerdown={move |doc: &mut Document, ev: &mut Event| {
                    if let (View::Thing(id), PointerButton::Primary) = (view, ev.button) {
                        moving::grip(doc, ev, Hold::Thing(id), &held);
                    }
                }}
                on:click={press(move |n| n.act_then_type(|d| d.choose_tool(view)))}>
                {|doc: &mut Document, at| marks::draw(doc, at, sign, kind)}
                <span class="fades">{name.clone()}</span>
            </button>
            <button class="icon small cross" title="Close" aria-label={format!("Close {name}")}
                on:click={press(move |n| n.act_then_type(|d| d.shut_tool(view)))}><i:{Icon::X12} class="small"/></button>
        </div>
    )
}

/// Where the gap between two panes lies.
fn between(line: Divider) -> String {
    let a = line.area;
    let part = |it: f32| it * 100.0;
    if line.down {
        let [x, w, y] = [part(a.x), part(a.w), part(a.y + a.h * line.share)];
        format!("left: {x}%; width: {w}%; top: calc({y}% - 4px); height: 8px")
    } else {
        let [y, h, x] = [part(a.y), part(a.h), part(a.x + a.w * line.share)];
        format!("top: {y}%; height: {h}%; left: calc({x}% - 4px); width: 8px")
    }
}

/// How wide the list is, as `--left-wide` in tokens.css says it, and between what a hand can pull it. More than this part
/// of the window it never gets.
pub const LIST: f32 = 272.0;
const LIST_IS: (f32, f32) = (200.0, 480.0);
const LIST_PART: f32 = 0.4;
/// One column of tiles, on a Mac as wide as the three buttons of the system need. Pulled under `SNAPS` the list is that.
pub const SLIM: f32 = if cfg!(target_os = "macos") { 78.0 } else { 60.0 };
const SNAPS: f32 = 160.0;

/// As wide as the person wants the list, as far as the window has room.
pub fn list(wants: f32, window: f32) -> f32 {
    wants.min(window * LIST_PART).clamp(LIST_IS.0, LIST_IS.1).round()
}

/// Between the list and the panes, which are pulled with it.
fn beside(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let now = (nova.left_wide(), nova.larger());
    grip(
        doc,
        at,
        ("divider", "Resize the sidebar", false, 16.0),
        move |_, _| now,
        |doc, _, wide| {
            soon(doc, move |n| {
                let slim = wide.is_some_and(|it| it < SNAPS);
                n.act(|d| d.make_slim(slim));
                // How wide it was is what it is again.
                if slim {
                    return;
                }
                let wide = wide.map(|it| list(it, n.wide)).filter(|it| *it != LIST);
                n.act(|d| d.make_left(wide.map(|it| it as u16)));
            });
        },
    )
}

fn divider(
    doc: &mut Document,
    at: NodeId,
    Divider { id, down, share, area }: Divider,
    (least, most): (f32, f32),
) -> NodeId {
    let now = move |doc: &mut Document, grip| {
        let room = doc.closest(grip, ".panes").map_or_else(Rect::default, |it| doc.rect(it).raw());
        (share, if down { room.h * area.h } else { room.w * area.w })
    };
    grip(doc, at, ("divider", "Resize panes", down, 0.02), now, move |doc, _, share| {
        soon(doc, move |n| {
            n.act(|d| if let Some(it) = share { d.share(id, it.min(most).max(least)) } else { d.share_again(id) })
        });
    })
}
