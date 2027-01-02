//! Left: Nova, and under it the sessions, and nothing that is inside one. What is pinned stands over all groups, Default has every session
//! until the person puts it into a group of theirs, and the folders come behind. Under the one line of the window are the
//! open pages of the browser, and at the foot is always what is settled. How a name looks says how its session stands:
//! a light runs over one that works, one that calls is bright, one that was seen is grey. A right press on the empty
//! part, or the plus of Default, begins a session or a group. A pointer that rests on a session gets a card beside it.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use nova_desk::{Desk, Far, Group, Hold, Left as Line, Lines, Open, Show, Sign, Strip, TabId, View, words};
use nova_model::{Fares, Kind, Leaving, Ms, STOPPED, ThingId, WorkspaceId};
use stencil_ui::{
    Document, Event, ExitTransition, ItemSelection, Key, NodeId, PointerButton, ScrollBehavior, ScrollBlock, Sheet,
    Tag, sheet, ui,
};

use crate::areas::Area;
use crate::float::Under;
use crate::gives::To;
use crate::news::News;
use crate::nova::Nova;
use crate::once::once;
use crate::press::{hand, leaves, open, press, soon, taken};
use crate::start::Icon;
use crate::{clock, float, glide, marks, moving, pages, reach, rooms, rove, signs, top};

pub mod bring;
mod card;
pub mod change;
pub mod edge;
#[cfg(test)]
mod heads_tests;
#[cfg(test)]
mod read_tests;
#[cfg(test)]
mod second_tests;
#[cfg(test)]
mod sides_tests;
#[cfg(test)]
mod tests;
pub mod unsent;
use change::Named;
use edge::Edge;

pub const SHEET: Sheet = sheet!("left.css");

/// What this area remembers.
#[derive(Default)]
pub struct Mine {
    /// So many of what is settled show. None: it is folded.
    settled: usize,
    /// This gets another name now.
    naming: Option<Named>,
    /// The list came over the window for that, and goes with it.
    came: bool,
    /// With two lines: how high each row stood when the pointer came into the list. It stays like that until it leaves.
    highs: HashMap<ThingId, u32>,
    /// How far to the right the list goes while it lies over the window.
    ends: Option<f32>,
    /// How high the rows with a question were laid out last.
    asks: HashMap<ThingId, u32>,
    /// The head of a group leads to this one: it comes into sight and has the keyboard, as soon as it is drawn.
    leads: Option<ThingId>,
    /// The last one that a head led to. The next press goes on behind it.
    led: Option<ThingId>,
    /// This head is in the hand. Default is the empty name, here and below.
    held: Option<String>,
    /// And this one was just put elsewhere. By key: it keeps the keyboard and comes into sight.
    put: Option<(String, bool)>,
}

/// How the list stood when a head was taken: where that was in it, how far it was scrolled and how high it was.
struct Stood {
    at: f32,
    down: f32,
    high: f32,
}

/// With more lines than this only those in sight are drawn.
const MOST: usize = 40;
/// So many of what is settled stand there at first, and so many come with each press.
const FEW: usize = 5;
const MORE: usize = 10;

/// So many of those who help have their sign in a row and over the box. With more of them it is one less, and how many more
/// there are (decided 118).
pub const SIGNS: usize = 3;

/// Narrower than this the list has the class `slender`.
pub const SLENDER: f32 = 232.0;

/// The name of the sheet in which it comes over a narrow window.
pub const OVER: &str = "Sessions";

pub struct Left {
    at: NodeId,
    over: bool,
    /// How high the card was laid out.
    card: f32,
    /// The page in front.
    front: Option<TabId>,
    /// The one that was in front when this was last laid out, how high the pages were, and whether its line was in sight.
    lay: (Option<TabId>, f32, bool),
    /// The lines, when there are so many that only those in sight are drawn.
    lines: Option<NodeId>,
    /// The same of what is settled.
    rest: Option<NodeId>,
    /// It was drawn as one column.
    slim: bool,
    /// How the lines stood before it was drawn, of the open sessions and of what is settled.
    stood: Option<[glide::Lines; 2]>,
    /// Whoever stands in it. What happens to others draws nothing.
    shown: HashSet<ThingId>,
    /// As long as it is folded for a head in the hand.
    folded: Option<Stood>,
    /// What is in the hand, and whether a new group can begin with that.
    hand: (Option<Hold>, bool),
}

#[cfg(test)]
thread_local! {
    pub static DRAWS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// How many rows were built or built anew.
    pub static BUILT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Left {
    /// `over`: over the window, and not beside the panes, because there is no room.
    pub fn new(at: NodeId, over: bool) -> Self {
        Self {
            at,
            over,
            card: 0.0,
            front: None,
            lay: (None, 0.0, false),
            lines: None,
            rest: None,
            slim: false,
            stood: None,
            shown: HashSet::new(),
            folded: None,
            hand: (None, false),
        }
    }

    fn stands(&self, doc: &Document) -> [glide::Lines; 2] {
        [
            glide::lines(doc, self.at, ".list", &[".pages-part", ".opened-all"]),
            glide::lines(doc, self.at, ".rest", &[".rest-more"]),
        ]
    }

    /// A head was taken, or let go, and the list was drawn for that. All is laid out around the hand, and afterwards where it
    /// was let go. Gives the list when it is folded now.
    fn folds(&mut self, doc: &mut Document, nova: &Nova) -> Option<NodeId> {
        let Mine { held, put, .. } = nova.see::<Mine>();
        if held.is_none() && put.is_none() && self.folded.is_none() {
            return None;
        }
        let list = crate::press::drawn_in(doc, self.at, ".list")?;
        let scrolls = |doc: &mut Document, to| doc.scroll_to(list, 0.0, to, ScrollBehavior::Instant);
        doc.rect(list);
        if let Some(name) = held {
            let was = self.folded.as_ref().filter(|_| !moving::is_folded(doc, list))?;
            if let Some(head) = head(doc, list, name) {
                let zoom = doc.current_zoom(list);
                let over = (was.at - doc.offset_in(head, list).y).max(0.0);
                let under = (was.high - doc.scroll_size(list).h - over).max(0.0);
                let px = |it: f32| format!("{}px", it / zoom);
                doc.style(list).var("--folds-over", &px(over)).var("--folds-under", &px(under));
                scrolls(doc, was.down);
            }
            return Some(list);
        }
        let at = put.as_ref().and_then(|it| head(doc, list, &it.0));
        if let Some(was) = self.folded.take() {
            let let_go = moving::unfolds(doc, list);
            doc.style(list).clear_var("--folds-over").clear_var("--folds-under");
            // With many lines only now those are made that one sees from there.
            for _ in 0..2 {
                let top = doc.rect(list).raw().y;
                let to = at.zip(let_go).map(|(at, y)| doc.offset_in(at, list).y + top - y);
                scrolls(doc, to.unwrap_or(was.down));
                if let Some(lines) = self.lines.filter(|it| doc.items_pending(*it)) {
                    bind(doc, lines, nova, false);
                }
            }
        } else if let (Some(at), Some((_, true))) = (at, put) {
            doc.scroll_into_view(at, ScrollBlock::Nearest);
            if let Some(button) = crate::press::drawn_in(doc, at, ".head") {
                doc.focus(button);
            }
        }
        if put.is_some() {
            soon(doc, |n| n.quiet::<Mine>().put = None);
        }
        None
    }
}

/// The head with this name.
fn head(doc: &Document, list: NodeId, name: &str) -> Option<NodeId> {
    let all = doc.query_all_in(list, ".line:not(.bye) [data-place]").ok()?;
    all.into_iter().find(|it| doc.attr(*it, "data-place").and_then(|it| it.text().map(|it| it == name)) == Some(true))
}

/// Whether the head of a group is in the hand.
pub fn holds_head(nova: &Nova) -> bool {
    nova.see::<Mine>().held.is_some()
}

/// The person puts this head before that one, or behind all.
pub fn puts(nova: &mut Nova, name: &str, before: Option<&str>, by_key: bool) {
    nova.my::<Mine>().put = Some((name.to_owned(), by_key));
    nova.act(|d| d.put_head(name, before));
}

/// It can be taken from here.
fn takes(doc: &mut Document, ev: &Event) {
    let folds = |n: &mut Nova, name: Option<&str>| {
        n.act(|d| d.in_hand(name.is_some()));
        n.my::<Mine>().held = name.map(str::to_owned);
    };
    moving::sorts_heads(doc, ev, |n, name, before| puts(n, name, before, false), folds);
}

/// Where a session is let go for a new group that begins with it.
pub const NEW: &str = "new-group";

/// The sessions in the hand that can go into a new group. A bundle brings every such session across all of its tabs.
pub fn to_group(nova: &Nova, hold: Hold) -> Vec<ThingId> {
    let mut all = vec![];
    let mut takes = |view: View| {
        if let Some(id) = view.thing()
            && nova.desk.can_group(id)
            && !change::guest(nova, id)
            && !all.contains(&id)
        {
            all.push(id);
        }
    };
    match hold {
        Hold::Bundle(id) => {
            let bundle = nova.desk.bundle_in(id);
            let tabs = nova.desk.tabs();
            let ids: Vec<_> = bundle.as_ref().map_or_else(|| vec![id], |it| nova.desk.bundled(it));
            for tab in ids.into_iter().filter_map(|it| tabs.iter().find(|t| t.id == it)) {
                takes(tab.main);
                tab.inside.iter().copied().for_each(&mut takes);
            }
        }
        _ => {
            if let Some(view) = moving::view(nova, hold) {
                takes(view);
            }
        }
    }
    all
}

/// Whether what is in the hand is a session of the person that can stand in a group. It can go while one holds it.
pub fn can_begin(nova: &Nova, hold: Option<Hold>) -> bool {
    hold.is_some_and(|it| !to_group(nova, it).is_empty())
}

/// It comes over the window, or goes again.
pub fn come(nova: &mut Nova) {
    card::away(nova);
    let under = if nova.slim() { Under::Point(8.0, 56.0) } else { Under::Node("fold".into()) };
    nova.sheet(under, OVER, |_, at, _| Box::new(Left::new(at, true)));
}

/// The same for a hand that holds something. While one pane fills the window it comes as it does for a pointer at the edge.
pub fn shows(nova: &mut Nova) {
    if nova.large() { edge::comes(nova) } else { come(nova) }
}

/// And it goes when the hand is empty.
pub fn hides(nova: &mut Nova) {
    edge::goes(nova);
    if nova.is_open(OVER) {
        nova.shut();
    }
}

/// The ids of the heads that hide what stands under them.
const DEFAULT: &str = "default";
const SETTLES: &str = "settled";
const MORE_OF_IT: &str = "more-default";
const GROUP: &str = "group-";

pub fn can_fold(id: &str) -> bool {
    [DEFAULT, SETTLES, MORE_OF_IT].contains(&id) || id.starts_with(GROUP)
}

/// As a press on this head: it opens, or closes.
pub fn folds(nova: &mut Nova, id: &str) {
    match id {
        SETTLES => {
            let mine = nova.my::<Mine>();
            mine.settled = if mine.settled > 0 { 0 } else { FEW };
        }
        DEFAULT => nova.act(|d| d.fold_default()),
        MORE_OF_IT => nova.act(|d| d.more_default()),
        _ => id.strip_prefix(GROUP).into_iter().for_each(|name| nova.act(|d| d.fold_group(name))),
    }
}

/// Whether one sees what stands under this head.
pub fn is_open(nova: &Nova, id: &str) -> bool {
    match id {
        SETTLES => nova.see::<Mine>().settled > 0,
        DEFAULT => nova.desk.is_unfolded(None),
        MORE_OF_IT => nova.desk.has_more_default(),
        _ => id.strip_prefix(GROUP).is_some_and(|name| nova.desk.is_unfolded(Some(name))),
    }
}

/// Under which head a group's sessions stand, and those in none.
pub fn head_named(group: Option<&str>) -> String {
    group.map_or(DEFAULT.into(), |name| format!("{GROUP}{name}"))
}

/// Whether what stands under `into` would go out of sight with this head.
pub fn shows_in(head: &str, into: &str) -> bool {
    head == into || head == MORE_OF_IT && into == DEFAULT
}

/// Under which head it stands when it was let go there.
pub fn head_of(nova: &Nova, to: &To) -> Option<String> {
    match to {
        To::Line(thing) => Some(head_named(nova.desk.thing(*thing)?.group.as_deref())),
        To::New(group) => Some(head_named(group.as_deref())),
        _ => None,
    }
}

pub fn is_there(nova: &Nova) -> bool {
    nova.is_open(OVER) || edge::is_out(nova, Edge::List) || !nova.narrow && !nova.large()
}

/// Whether its lines are tiles: not while all of it lies over the window.
fn slim(nova: &Nova) -> bool {
    nova.slim() && !nova.is_open(OVER)
}

/// How high a session stands, and the air to the next.
fn tall(nova: &Nova) -> (u32, f32) {
    if slim(nova) { (36, 4.0) } else { ([36, TWO, 76][nova.desk.lines() as usize], 2.0) }
}

/// One that is settled has its name and the day, unless three lines are chosen.
fn settled_row(nova: &Nova) -> u32 {
    [36, 36, 76][nova.desk.lines() as usize]
}

/// With two lines, and of a question as long as nobody measured it.
const TWO: u32 = 58;

/// With two lines only what one asks may take a line more.
fn asks(nova: &Nova, id: ThingId) -> bool {
    let sign = nova.desk.sign_of(id).filter(|_| !nova.desk.is_left(id));
    sign.is_some_and(|it| marks::stands(nova, id, it) == Sign::NeedsYou)
}

/// How high the row of this one is, and the air to the next. None: as high as what is in it.
fn high(nova: &Nova, id: ThingId) -> (Option<u32>, f32) {
    let (tall, gap) = tall(nova);
    if nova.desk.lines() != Lines::Two || slim(nova) {
        return (Some(tall), gap);
    }
    let held = nova.see::<Mine>().highs.get(&id).copied();
    (held.or_else(|| (!asks(nova, id)).then_some(tall)), gap)
}

/// The pointer or the keys came into the list or left it: until then no row changes its place or its height.
fn holds(nova: &mut Nova, held: bool) {
    let mine = nova.see::<Mine>();
    // Tiles are all as high as each other, and the list can become whole under the pointer.
    if held && mine.highs.is_empty() && nova.desk.lines() == Lines::Two && !slim(nova) {
        let all = nova.desk.left().iter();
        let all = all.filter_map(|it| if let Line::One(id) | Line::In(id) = it { Some(*id) } else { None });
        let stood = |id| high(nova, id).0.or_else(|| mine.asks.get(&id).copied()).unwrap_or(TWO);
        nova.quiet::<Mine>().highs = all.map(|id| (id, stood(id))).collect();
    } else if !held {
        // Only the kit knows how high a question is.
        if mine.highs.iter().any(|(id, was)| *was != TWO || asks(nova, *id)) {
            nova.my::<Mine>().highs.clear();
        } else {
            nova.quiet::<Mine>().highs.clear();
        }
    }
    nova.act(|d| d.hold(held));
}

/// A row whose height nobody knows before it is laid out, and who stands in it.
struct AsHigh(ThingId);

/// A press in it leads somewhere: that is in front now, so it goes.
fn leads(nova: &mut Nova, does: impl FnOnce(&mut Desk)) {
    nova.act_then_type(does);
    if nova.is_open(OVER) || nova.is_open(words::SETTLED) {
        nova.shut();
    }
}

fn go(nova: &mut Nova, id: ThingId) {
    leads(nova, |d| d.visit(View::Thing(id)));
}

impl Area for Left {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let turned = std::mem::replace(&mut self.slim, slim(nova)) != slim(nova);
        let hand = moving::in_hand(nova);
        let hand = (hand, can_begin(nova, hand));
        let taken = std::mem::replace(&mut self.hand, hand) != hand;
        let about = |show: &Show| match show {
            Show::List | Show::Tabs | Show::Thing(_) | Show::Computers | Show::Control => true,
            // Something was laid into the box of one that is not before the eyes. A new tab has no row, whatever one types there.
            Show::Box(id) => nova.desk.thing(*id).is_some() && !unsent::is_seen(nova, *id),
            _ => false,
        };
        let own = news.own::<Mine>()
            || news.own::<bring::Offers>()
            || news.own::<pages::Web>()
            || news.own::<edge::Edges>()
            || turned
            || taken;
        let changed = news.any(about) || own;
        // The card is about somebody by itself.
        if !self.over && (changed || news.own::<card::Rests>()) {
            edge::draw(doc, self.at, nova);
            card::draw(doc, self.at, nova);
        }
        let others = |show: &Show| about(show) && !matches!(show, Show::Thing(_));
        if !(news.any(others) || own || news.about(&nova.desk, &self.shown)) {
            return;
        }
        #[cfg(test)]
        DRAWS.set(DRAWS.get() + 1);
        // By key each line is where it belongs at once, and one column is another list.
        let held = nova.see::<Mine>().held.as_deref();
        let turns = held.is_some() != self.folded.is_some();
        if let (Some(name), true, Some(list)) = (held, turns, crate::press::drawn_in(doc, self.at, ".list")) {
            let at = head(doc, list, name).map_or(0.0, |it| doc.offset_in(it, list).y);
            self.folded = Some(Stood { at, down: doc.node(list).scroll.y, high: doc.scroll_size(list).h });
        }
        // In one column the heads of open groups are not there, so nothing of them can glide.
        let appears = turns && slim(nova);
        if turned || appears || crate::pace::at_once(doc) || doc.has_class(doc.root(), "by-key") {
            self.stood = None;
        } else if self.stood.is_none() {
            self.stood = Some(self.stands(doc));
        }
        // It is only in one place at a time.
        let out = !self.over && edge::is_out(nova, Edge::List);
        let here = self.over || out || !nova.narrow && !(nova.slim() && nova.is_open(OVER));
        let many = nova.desk.many_put_by();
        let shown = nova.see::<Mine>().settled.min(many);
        let settled = if shown > 0 { nova.desk.put_by() } else { vec![] };
        // In one column there is no room for what is settled: it comes beside it.
        let tiles = !self.over && nova.slim();
        let heard = marks::listed(&[
            words::SETTLED,
            &many.to_string(),
            &if shown > 0 && !tiles { format!("{shown} shown") } else { String::new() },
        ]);
        let lines = nova.desk.left();
        let first = lines.iter().position(is_head).unwrap_or(lines.len());
        // What is pinned stands over all groups and stays.
        let shows = |(at, line): (usize, &Line)| at < first || is_head(line) || matches!(line, Line::MoreFolders(_));
        let heads: Vec<_> = match held {
            Some(_) => lines.iter().enumerate().filter(|it| shows(*it)).map(|it| *it.1).collect(),
            None => vec![],
        };
        let lines = if held.is_some() { &heads } else { lines };
        let pages: Vec<_> = nova.desk.tabs().into_iter().filter(|tab| tab.strip == Strip::Browser).collect();
        let alike = |tab: &Open| pages.iter().filter(|it| it.look.name == tab.look.name).count() > 1;
        self.front = pages.iter().find(|tab| tab.here).map(|tab| tab.id);
        let stands = lines.iter().filter_map(|it| if let Line::One(id) | Line::In(id) = it { Some(*id) } else { None });
        let web = pages.iter().flat_map(|tab| tab.inside.iter().chain([&tab.main])).filter_map(|it| it.thing());
        self.shown = stands.chain(web).chain(settled[..shown].iter().copied()).chain(nova.desk.nova()).collect();
        ui!(retain doc, self.at =>
            <nav retain="fragment" class="left" class:over={self.over} class:slim={!self.over && nova.slim()} class:glass={out} class:deep={out}
                on:pointerenter={|doc: &mut Document, _: &mut Event| edge::at(doc, Edge::List, true)}
                on:pointerleave={|doc: &mut Document, _: &mut Event| edge::at(doc, Edge::List, false)} style:--tall={tall(nova).0} aria-label="Sessions"
                on:pointerdown={|doc: &mut Document, ev: &mut Event| {
                    // On a line it is for that line. A head that is no group is the list, and so is the room below the last line.
                    if doc.closest(ev.target, "button:not(.head), .session, .group-head").is_none() {
                        let first = doc.closest(ev.target, ".first-head").is_some();
                        float::asks(doc, ev, if first { change::default } else { change::list });
                    }
                }}>
                if nova.slim() && !self.over { {|doc: &mut Document, at| top::places(doc, at, nova)} }
                if here {
                {|doc: &mut Document, at| reach::tile(doc, at, nova)}
                if lines.is_empty() && !tiles {
                    <button id="bring-empty" class="row" on:click={press(bring::open)}><i:{Icon::ArrowDown}/>{bring::NAME}</button>
                }
                <div class="list scrolls" class:soft-end={!self.hand.1}
                    on:keydown={|doc: &mut Document, ev: &mut Event| {
                        crate::press::stands_by_key(doc, ev, holds);
                        keys(doc, ev);
                    }}
                    on:focusin={|doc: &mut Document, ev: &mut Event| if doc.matches(ev.target, ":focus-visible") {
                        crate::press::stands_by_key(doc, ev, holds);
                    }}
                    on:focusout={|doc: &mut Document, ev: &mut Event| crate::press::leaves_by_key(doc, ev)}
                    on:pointerenter={|doc: &mut Document, ev: &mut Event| crate::press::stands(doc, ev, holds)}
                    on:pointerleave={|doc: &mut Document, ev: &mut Event| leaves(doc, ev)}>
                    if matches!(lines.first(), Some(Line::One(_))) { <p class="head pins"><span>"Pinned"</span></p> }
                    if lines.len() > MOST && held.is_none() {
                        <div>{|doc: &mut Document, host| visible(doc, host, nova, lines)}</div>
                    } else {
                        for (n, line) in lines.iter().copied().enumerate(), key = key(nova, line) {
                            <div class={match line { Line::One(_) | Line::In(_) => "line holds", Line::More(_) => "line", _ => "line heads" }} class:around-hand={held.is_some() && n == first} style:--at={n * 2 + 1} style:--was={n * 2} exit={ExitTransition::class("bye")}>
                                {|doc: &mut Document, at| draw_line(doc, at, nova, line)}
                            </div>
                        }
                    }
                    if self.hand.1 {
                        <div id={NEW} class="takes new-group">if slim(nova) { <i:plus/> } else { {words::NEW_GROUP} }</div>
                    }
                </div>
                if !pages.is_empty() {
                    if !lines.is_empty() { <div class="pages-part"></div> }
                    <div class="opened-all scrolls soft-end" aria-label="Pages" on:keydown={|doc: &mut Document, ev: &mut Event| keys(doc, ev)} style={format!("--pages: {}", pages.len())}>
                        for tab in pages.iter(), key = tab.id { <div>{|doc: &mut Document, at| page(doc, at, nova, tab, alike(tab))}</div> }
                    </div>
                }
                <div class="left-rest"></div>
                if !tiles && !lines.is_empty() && bring::is_offered(nova) {
                    <div class="bring-offers">
                        <button id="bring-old" class="row" on:click={press(bring::open)}><i:{Icon::ArrowDown}/><span class="fades">{bring::NAME}</span></button>
                        <button id="bring-never" class="icon small" title="Do not show this again" aria-label={format!("Do not show {} again", bring::NAME)} on:click={press(bring::closes)}><i:x/></button>
                    </div>
                }
                if many > 0 {
                if tiles {
                    <button id="settled" class="head" aria-haspopup="dialog" title={words::SETTLED} aria-label={heard.clone()}
                        on:click={press(|n| n.sheet(Under::Beside("settled".into()), words::SETTLED, |_, at, _| Box::new(Away { at, rest: None })))}>
                        <i:{Icon::Settle}/><span class="count digits">{|doc: &mut Document, at| crate::count::draw(doc, at, &many.to_string())}</span>
                    </button>
                } else {
                <button id="settled" class="head" aria-expanded={(shown > 0).to_string()} aria-label={heard}
                    on:click={press(|n| folds(n, SETTLES))}>
                    <span>{words::SETTLED}</span>{|doc: &mut Document, at| arrow(doc, at, shown > 0)}<span class="grows"></span>
                    <span class="count digits">{|doc: &mut Document, at| crate::count::draw(doc, at, &many.to_string())}</span>
                </button>
                }
                if !tiles { {|doc: &mut Document, at| rest_place(doc, at, nova, &settled, many, shown)} }
                }
                }
            </nav>
        );
        self.lines = crate::press::drawn_in(doc, self.at, ".left-lines");
        // With so many that only those in sight are drawn, the same lines stand there already: none closes over them.
        if self.lines.is_some() {
            doc.query_all_in(self.at, ".list > .line.bye")
                .unwrap_or_default()
                .into_iter()
                .for_each(|it| doc.remove(it));
        }
        self.rest = crate::press::drawn_in(doc, self.at, ".rest-lines");
        if self.rest.is_some() {
            doc.query_all_in(self.at, ".rest > .line.bye")
                .unwrap_or_default()
                .into_iter()
                .for_each(|it| doc.remove(it));
        }
        for within in [".list", ".opened-all", ".rest"] {
            if let Some(at) = crate::press::drawn_in(doc, self.at, within) {
                rove::one_stop(doc, at, LINES);
            }
        }
    }

    fn beat(&mut self, doc: &mut Document, nova: &Nova) -> Option<f64> {
        if self.over {
            return None;
        }
        card::beat(doc, nova).into_iter().chain(edge::beat(doc, nova)).reduce(f64::min)
    }

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        if let Some(list) = self.lines.filter(|list| doc.items_pending(*list)) {
            bind(doc, list, nova, false);
        }
        if let Some(list) = self.rest.filter(|list| doc.items_pending(*list)) {
            bind_settled(doc, list, nova, &nova.desk.put_by(), false);
        }
        let asks: Vec<_> = crate::press::made_in::<AsHigh>(doc, self.at)
            .into_iter()
            // As its style has it: that is multiplied by how large everything is.
            .filter_map(|row| {
                Some((doc.state::<AsHigh>(row)?.0, (doc.box_size(row).h / doc.current_zoom(row)).round() as u32))
            })
            .collect();
        let mine = nova.see::<Mine>();
        let held = !mine.highs.is_empty();
        // Only what is new: whatever is handed over asks for one more picture, and so the pointer in the list asked for all of them.
        let new = |(id, high): &(ThingId, u32)| mine.asks.get(id) != Some(high) || held && !mine.highs.contains_key(id);
        if asks.iter().any(new) {
            soon(doc, move |n| {
                let mine = n.quiet::<Mine>();
                if held {
                    // One that came under the pointer keeps from now on what it has.
                    asks.iter().for_each(|(id, high)| _ = mine.highs.entry(*id).or_insert(*high));
                }
                mine.asks.extend(asks);
            });
        }
        // Where a sheet or a list from the edge ends: its card stands beside that, and no reckoning knows where it begins.
        if self.over || edge::is_out(nova, Edge::List) {
            let list = doc.closest(self.at, ".sheet").or_else(|| crate::press::drawn_in(doc, self.at, ".left"));
            let ends = list.map(|it| doc.rect(it).raw()).map(|it| (it.x + it.w) / nova.larger());
            if ends.is_some() && nova.see::<Mine>().ends != ends {
                soon(doc, move |n| n.quiet::<Mine>().ends = ends);
            }
        }
        let folded = self.folds(doc, nova);
        if let Some(was) = self.stood.take() {
            doc.rect(self.at);
            for ((was, now), list) in was.iter().zip(self.stands(doc)).zip([".list", ".rest"]) {
                if let Some(list) = crate::press::drawn_in(doc, self.at, list).filter(|_| !was.is_empty()) {
                    glide::slide(doc, list, was, &now);
                }
            }
        }
        folded.into_iter().for_each(|list| moving::folded(doc, list));
        let line = nova.see::<Mine>().leads.and_then(|id| doc.get_element_by_id(&line_of(nova, id)));
        if let Some(line) = line.filter(|line| doc.ancestors(*line).any(|it| it == self.at)) {
            let row = doc.closest(line, ".session").unwrap_or(line);
            doc.scroll_into_view(row, ScrollBlock::Nearest);
            doc.focus(line);
            soon(doc, |n| n.quiet::<Mine>().leads = None);
        }
        if !self.over {
            card::fit(doc, nova, &mut self.card);
        }
        // The page in front comes into sight, and stays there when there is less room. Whoever reads further up while it stays in
        // front goes on reading there.
        let row = self.front.and_then(|it| doc.get_element_by_id(&format!("web-{it}")));
        if let Some((row, list)) = row.and_then(|row| Some((row, doc.closest(row, ".opened-all")?))) {
            let high = doc.client_size(list).h;
            let (was, before, seen) = self.lay;
            let brings = was != self.front || (seen && before != high);
            if brings {
                doc.scroll_into_view(row, ScrollBlock::Nearest);
            }
            let (r, all) = (doc.rect(row).raw(), doc.rect(list).raw());
            self.lay = (self.front, high, brings || (r.y >= all.y - 1.0 && r.y + r.h <= all.y + all.h + 1.0));
        } else {
            self.lay.0 = None;
        }
    }
}

/// What is settled, as many as show.
/// `settled`: only when some of the `many` show.
fn rest_place(doc: &mut Document, at: NodeId, nova: &Nova, settled: &[ThingId], many: usize, shown: usize) -> NodeId {
    let left = MORE.min(many - shown);
    // Of a single one its own row has that press.
    let today = if shown > 0 { nova.desk.settled_today().len() } else { 0 };
    ui!(retain doc, at =>
        <div class="rest-place" style:--tall={settled_row(nova)}>
            {|doc: &mut Document, at| crate::unroll::rolls(doc, at, shown > 0, |doc, at| ui!(retain doc, at =>
                <div class="rest scrolls soft-end" on:keydown={|doc: &mut Document, ev: &mut Event| keys(doc, ev)}>
                    if today > 1 { <button id="settled-today" class="head" on:click={press(|n| n.act(Desk::bring_back_today))}>"Bring back all of today"</button> }
                    if shown > MOST {
                        <div>{|doc: &mut Document, host| long(doc, host, nova, &settled[..shown])}</div>
                    } else {
                        for (at, id) in settled[..shown].iter().copied().enumerate(), key = id.0 {
                            <div style:--at={at} class="line holds" exit={ExitTransition::class("bye")}>{|doc: &mut Document, at| one(doc, at, nova, id, Place::Settled)}</div>
                        }
                    }
                    if many > FEW {
                        <div class="rest-more">
                            if left > 0 { <button id="settled-more" class="head in-default" on:click={press(move |n| n.my::<Mine>().settled = shown + left)}>{format!("Show {left} more")}</button> }
                            if shown > FEW { <button id="settled-less" class="head" class:in-default={left == 0} on:click={press(|n| n.my::<Mine>().settled = FEW)}>"Show less"</button> }
                        </div>
                    }
                </div>
            ))}
        </div>
    )
}

/// The same beside the slim list.
struct Away {
    at: NodeId,
    rest: Option<NodeId>,
}

impl Area for Away {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        if !(news.any(|show| matches!(show, Show::List | Show::Tabs | Show::Thing(_) | Show::Computers))
            || news.own::<Mine>())
        {
            return;
        }
        let settled = nova.desk.put_by();
        if settled.is_empty() {
            return soon(doc, |n| {
                if n.is_open(words::SETTLED) {
                    n.shut()
                }
            });
        }
        let shown = nova.see::<Mine>().settled.max(FEW).min(settled.len());
        ui!(retain doc, self.at =>
            <div class="left over put-away">
                <p class="head"><span>{words::SETTLED}</span><span class="grows"></span><span class="count digits">{|doc: &mut Document, at| crate::count::draw(doc, at, &settled.len().to_string())}</span></p>
                {|doc: &mut Document, at| rest_place(doc, at, nova, &settled, settled.len(), shown)}
            </div>
        );
        self.rest = crate::press::drawn_in(doc, self.at, ".rest-lines");
        if let Some(at) = crate::press::drawn_in(doc, self.at, ".rest") {
            rove::one_stop(doc, at, LINES);
        }
    }

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        if let Some(list) = self.rest.filter(|list| doc.items_pending(*list)) {
            bind_settled(doc, list, nova, &nova.desk.put_by(), false);
        }
    }
}

fn is_head(line: &Line) -> bool {
    matches!(line, Line::Default { .. } | Line::Group(_))
}

fn draw_line(doc: &mut Document, at: NodeId, nova: &Nova, line: Line) -> NodeId {
    match line {
        Line::Default { asks, failed, open, .. } => first(doc, at, nova, [asks, failed], open && !holds_head(nova)),
        Line::One(id) | Line::In(id) => {
            // Most are as high as the list says, and a row that says so itself costs a look at its rules for each picture.
            let own = high(nova, id).0;
            match own.filter(|it| *it != tall(nova).0) {
                Some(own) => _ = doc.style(at).var("--tall", &own.to_string()),
                None => _ = doc.style(at).clear_var("--tall"),
            }
            // The pointer is in the list, and this one came after it.
            if let Some(own) =
                own.filter(|_| !nova.see::<Mine>().highs.is_empty() && !nova.see::<Mine>().highs.contains_key(&id))
            {
                soon(doc, move |n| _ = n.quiet::<Mine>().highs.entry(id).or_insert(own));
            }
            doc.toggle_class(at, "as-high", own.is_none());
            let row = one(doc, at, nova, id, if let Line::One(_) = line { Place::Default } else { Place::Group });
            if own.is_none() {
                doc.set_state(row, AsHigh(id));
                crate::press::made::<AsHigh>(doc, row);
            } else {
                doc.take_state::<AsHigh>(row);
            }
            row
        }
        Line::Group(g) => nova.desk.group(g).map_or(at, |g| group(doc, at, nova, g)),
        Line::More(more) => rest(doc, at, nova, "more-default", more, Desk::more_default),
        Line::MoreFolders(more) => rest(doc, at, nova, "more-folders", more, Desk::more_folders),
    }
}

fn visible(doc: &mut Document, host: NodeId, nova: &Nova, lines: &[Line]) -> NodeId {
    let list = ui!(retain doc, host => <div class="left-lines"></div>);
    // Each is asked once. With two thousand of them that is what a change costs.
    let high = |line: &Line| if let Line::One(id) | Line::In(id) = line { Some(high(nova, *id)) } else { None };
    let highs: Vec<_> = lines.iter().map(high).collect();
    let keys = lines.iter().zip(&highs).map(|(line, high)| {
        let mut hash = DefaultHasher::new();
        let height = match high {
            Some(high) => {
                line.hash(&mut hash);
                high.0.unwrap_or_default()
            }
            None => {
                key(nova, *line).hash(&mut hash);
                0
            }
        };
        (hash.finish(), u64::from(height))
    });
    doc.sync_items(list, ItemSelection::Widget, once(keys), |i, _| {
        highs[i].map_or(40.0, |(height, gap)| height.unwrap_or(TWO) as f32 + gap)
    });
    doc.set_item_overscan(list, 2);
    let leads = nova.see::<Mine>().leads.map(Named::Session);
    let put = nova.see::<Mine>().put.as_ref().map(|it| Named::Group(it.0.clone()));
    let naming = nova.see::<Mine>().naming.as_ref().or(leads.as_ref()).or(put.as_ref()).and_then(|name| {
        lines.iter().position(|line| match (line, name) {
            (Line::One(id) | Line::In(id), Named::Session(who)) => who == id,
            (Line::Group(g), Named::Group(name)) => nova.desk.group(*g).is_some_and(|group| &group.name == name),
            (Line::Default { .. }, Named::Group(name)) => name.is_empty(),
            _ => false,
        })
    });
    doc.pin_item(list, naming);
    // One that was let go stays where it is, and the list goes there.
    if let Some(i) = naming.filter(|_| put.as_ref().is_none() || nova.see::<Mine>().naming.is_some()) {
        doc.reveal_item(list, i, ScrollBlock::Nearest);
    }
    bind(doc, list, nova, true);
    list
}

/// The rows in sight, and a few. `drawn`: something changed in the list. Else one only scrolls, and those that stand there are
/// as they were: to build each of them anew for every turn of the wheel was most of what that cost.
fn bind(doc: &mut Document, list: NodeId, nova: &Nova, drawn: bool) {
    doc.bind_item_rows(list, |doc, i, _, old| {
        if let Some(at) = old.filter(|_| !drawn) {
            return at;
        }
        let at = old.unwrap_or_else(|| doc.create(Tag::Div));
        let line = nova.desk.left()[i];
        doc.toggle_class(at, "line", true);
        doc.toggle_class(at, "holds", matches!(line, Line::One(_) | Line::In(_)));
        doc.toggle_class(at, "heads", matches!(line, Line::Default { .. } | Line::Group(_) | Line::MoreFolders(_)));
        draw_line(doc, at, nova, line);
        at
    });
}

/// What is settled, when so much of it shows.
fn long(doc: &mut Document, host: NodeId, nova: &Nova, all: &[ThingId]) -> NodeId {
    let list = ui!(retain doc, host => <div class="rest-lines"></div>);
    let height = settled_row(nova);
    let keys = all.iter().map(|id| {
        let mut hash = DefaultHasher::new();
        id.hash(&mut hash);
        (hash.finish(), u64::from(height))
    });
    doc.sync_items(list, ItemSelection::Widget, once(keys), |_, _| height as f32 + 2.0);
    doc.set_item_overscan(list, 2);
    let naming =
        nova.see::<Mine>().naming.as_ref().and_then(|name| all.iter().position(|id| *name == Named::Session(*id)));
    doc.pin_item(list, naming);
    if let Some(i) = naming {
        doc.reveal_item(list, i, ScrollBlock::Nearest);
    }
    bind_settled(doc, list, nova, all, true);
    list
}

/// As `bind`.
fn bind_settled(doc: &mut Document, list: NodeId, nova: &Nova, all: &[ThingId], drawn: bool) {
    doc.bind_item_rows(list, |doc, i, _, old| {
        if let Some(at) = old.filter(|_| !drawn) {
            return at;
        }
        let at = old.unwrap_or_else(|| doc.create(Tag::Div));
        doc.toggle_class(at, "line", true);
        doc.toggle_class(at, "holds", true);
        one(doc, at, nova, all[i], Place::Settled);
        at
    });
}

fn key(nova: &Nova, line: Line) -> String {
    match line {
        Line::Default { .. } => "default".into(),
        Line::One(id) => id.to_string(),
        Line::In(id) => format!("in-{id}"),
        Line::Group(g) => nova.desk.group(g).map_or_else(String::new, |g| format!("of-{}", g.name)),
        Line::More(_) => "more".into(),
        Line::MoreFolders(_) => "more-folders".into(),
    }
}

/// A new session in this project.
pub fn begin_in(nova: &mut Nova, project: WorkspaceId) {
    begin(nova, Some(project), None);
}

/// A new session, in this group of the person.
pub fn begin(nova: &mut Nova, project: Option<WorkspaceId>, group: Option<String>) {
    leads(nova, |d| {
        let new = d.new_tab(Strip::Agent);
        project.into_iter().for_each(|it| d.choose_project(new, it));
        if group.is_some() {
            d.choose_group(new, group);
        }
    });
}

/// Behind the name of a group: whether what is in it shows.
fn arrow(doc: &mut Document, at: NodeId, open: bool) -> NodeId {
    ui!(retain doc, at => <i class="turns-open" class:open={open}><i:{Icon::ChevronRight12}/></i>)
}

/// Of a closed group in the slim list, whose number stands where a session has its sign.
fn short(name: &str) -> String {
    name.chars().take(2).collect()
}

/// To the next one of a group that waits for the person or failed. No name: Default.
fn lead(nova: &mut Nova, group: Option<&str>) {
    let stuck = match group {
        None => nova.desk.stuck_in_default(),
        Some(name) => {
            (0..).map_while(|at| nova.desk.group(at)).find(|it| it.name == name).map_or(&[][..], |it| &it.stuck)
        }
    };
    let led = nova.see::<Mine>().led;
    let behind = stuck.iter().position(|it| Some(*it) == led).map_or(0, |at| at + 1);
    let Some(id) = stuck.get(behind).or(stuck.first()).copied() else { return };
    nova.act(|d| d.unfold_to(id));
    let mine = nova.my::<Mine>();
    (mine.leads, mine.led) = (Some(id), Some(id));
}

/// At the end of a head, in place of how many are in it: how many wait for the person and how many failed.
fn stuck(doc: &mut Document, at: NodeId, name: &str, [asks, failed]: [u32; 2], group: Option<String>) -> NodeId {
    let [asks, failed] = [words::need_you(asks), words::fell(failed)];
    ui!(retain doc, at =>
        <button class="stuck digits" tabindex="-1" title="Go there" aria-label={marks::listed(&[name, &asks, &failed, "go there"])} on:click={press(move |n| lead(n, group.as_deref()))}>
            if !asks.is_empty() { <span class="asks">{asks}</span> }
            if !failed.is_empty() { <span class="fails">{failed}</span> }
        </button>
    )
}

/// The head of Default, and under the pointer the plus.
fn first(doc: &mut Document, at: NodeId, nova: &Nova, sorts: [u32; 2], open: bool) -> NodeId {
    let [asks, failed] = sorts;
    let count = nova.desk.in_default();
    let end = count.to_string();
    let heard = marks::listed(&[words::DEFAULT, &words::in_group(asks, failed, count)]);
    let says = !slim(nova) && asks + failed > 0;
    ui!(retain doc, at =>
        <div class="first-head" class:has-stuck={says} data-place={nova.desk.group(0).map(|_| "")} on:pointerdown={|doc: &mut Document, ev: &mut Event| takes(doc, ev)}>
            <button id="default" class="head" aria-expanded={open.to_string()} aria-label={heard} on:click={press(|n| n.act(|d| d.fold_default()))}>
                if slim(nova) { <span class="letters">{short(words::DEFAULT)}</span> } else { <span class="fades">{words::DEFAULT}</span>{|doc: &mut Document, at| arrow(doc, at, open)} }
                <span class="grows"></span>
                if !says { <span class="count digits" class:waits={asks > 0 && !open}>{|doc: &mut Document, at| crate::count::draw(doc, at, &end)}</span> }
            </button>
            <button id="list-more" class="icon small over" aria-haspopup="menu" title="New session or group" aria-label="New session or group"
                on:click={press(|n| change::list(n, Under::Node("list-more".into())))}><i:plus/></button>
            if says { {|doc: &mut Document, at| stuck(doc, at, words::DEFAULT, sorts, None)} }
        </div>
    )
}

/// An open page of the browser. It is the same page as its tab, so a press goes there and the cross closes that.
/// `alike`: another one there has the same name, so its address stands behind it.
fn page(doc: &mut Document, at: NodeId, nova: &Nova, tab: &Open, alike: bool) -> NodeId {
    let (id, name) = (tab.id, tab.look.name);
    let live = tab.main.thing().filter(|it| pages::listens(nova, Some(*it)));
    let whose = tab.main.thing().filter(|_| alike).and_then(|it| pages::whose(nova, it));
    // One without a title is called like its site, and its address says that too: then the address is its one name.
    let (name, whose) = match &whose {
        Some(it) if it.starts_with(name) => (&**it, None),
        it => (name, it.as_deref()),
    };
    let called = marks::listed(&[name, whose.unwrap_or_default()]);
    ui!(retain doc, at =>
        <div class="opened" class:on={tab.here} class:lives={live.is_some()}
            on:pointerdown={move |doc: &mut Document, ev: &mut Event| if ev.button == PointerButton::Auxiliary { hand(doc, move |n| top::close(n, id)) }}>
            <button id={format!("web-{id}")} class="opened-go" tabindex="-1" title={called.clone()} aria-label={marks::heard(nova, tab.main.thing(), &called, tab.look.sign)} aria-current={tab.here.then_some("page")}
                on:click={press(move |n| leads(n, |d| d.go_tab(id)))}>
                {|doc: &mut Document, at| top::sign(doc, at, nova, tab.main, tab.needs_you)}<span class="fades" class:grows={whose.is_none()}>{name}</span>if let Some(it) = whose { <span class="opened-whose fades from-right">{it}</span> }
            </button>
            if let Some(it) = live { {|doc: &mut Document, at| pages::live(doc, at, nova, Some(it))} }
            <button class="icon small opened-shut" tabindex="-1" aria-label={format!("Close {called}")} on:click={press(move |n| top::close(n, id))}><i:x/></button>
        </div>
    )
}

/// What a part of the list leaves out.
fn rest(doc: &mut Document, at: NodeId, nova: &Nova, id: &str, more: u32, does: fn(&mut Desk)) -> NodeId {
    let heard = if more == 0 { "Show fewer".to_string() } else { format!("{more} more") };
    let says = if !slim(nova) {
        heard.clone()
    } else if more == 0 {
        "Less".into()
    } else {
        format!("+{more}")
    };
    ui!(retain doc, at =>
        <button id={id.to_string()} class="head" class:in-default={id == "more-default"} title={if heard == says { String::new() } else { heard.clone() }} aria-label={heard} aria-expanded={(more == 0).to_string()} on:click={press(move |n| n.act(does))}>{says}</button>
    )
}

/// A group: its name and how many sessions are in it, or who waits in it when that stands nowhere else.
fn group(doc: &mut Document, at: NodeId, nova: &Nova, it: &Group) -> NodeId {
    let (name, project, empty) = (it.name.clone(), it.project.filter(|_| !it.own), it.count == 0);
    let folder = project.and_then(|id| nova.desk.project(id)?.folder.map(str::to_owned));
    let heard = if empty { String::new() } else { words::in_group(it.asks, it.failed, it.count as u32) };
    let heard = marks::listed(&[&it.name, &heard]);
    let end = if empty { String::new() } else { it.count.to_string() };
    let says = !slim(nova) && it.asks + it.failed > 0;
    let named = Named::Group(name.clone());
    let naming = nova.see::<Mine>().naming.as_ref() == Some(&named);
    let (of, open) = (name.clone(), it.open && !holds_head(nova));
    ui!(retain doc, at =>
        <div class="group-head" class:has-stuck={says} data-place={&*it.name} on:pointerdown={move |doc: &mut Document, ev: &mut Event| {
            takes(doc, ev);
            let name = of.clone();
            float::asks(doc, ev, move |n, at| change::group(n, &name, at));
        }}>
        <button id={format!("group-{name}")} class="head group" class:empty={empty} aria-label={heard} title={if slim(nova) { it.name.clone() } else { folder.unwrap_or_default() }} aria-expanded={open.to_string()}
            // With nothing in it there is nothing to open: a press begins there.
            on:click={press(move |n| match project.filter(|_| empty) {
                Some(project) => begin_in(n, project),
                None => n.act(|d| d.fold_group(&name)),
            })}>
            if naming { {|doc: &mut Document, at| change::field(doc, at, named, &it.name)} }
            else if slim(nova) { <span class="letters">{short(&it.name)}</span> }
            else { <span class="fades">{&it.name}</span> {|doc: &mut Document, at| arrow(doc, at, open)} <span class="grows"></span> }
            if !says { <span class="count digits" class:waits={it.asks > 0 && !open}>{|doc: &mut Document, at| crate::count::draw(doc, at, &end)}</span> }
        </button>
        if says { {|doc: &mut Document, at| stuck(doc, at, &it.name, [it.asks, it.failed], Some(it.name.clone()))} }
        </div>
    )
}

/// What the arrows go through.
const LINES: &str = ".what, .head.group, #default, .opened-go, .rest-more .head";

/// Up and down go from line to line, right to what can be done with one, and left back to it. Shift+F10 opens its menu. With
/// Alt a head goes up and down among the others.
fn keys(doc: &mut Document, ev: &mut Event) {
    // A name is written there, and its keys are its own.
    if doc.closest(ev.target, "#naming").is_some() {
        return;
    }
    if ev.key == Some(Key::Escape) && doc.get_element_by_id("about").is_some() {
        taken(ev);
        return soon(doc, card::hush);
    }
    let up = ev.key == Some(Key::Up);
    if (up || ev.key == Some(Key::Down))
        && ev.mods.alt
        && !(ev.mods.shift || ev.mods.primary || ev.mods.secondary)
        && let Some(name) = doc.closest(ev.target, "[data-place]").and_then(|it| doc.attr(it, "data-place")?.text())
    {
        let name = name.into_owned();
        taken(ev);
        // What a key opens is there at once. This one is moved, as by a hand.
        doc.toggle_class(doc.root(), "by-key", false);
        return hand(doc, move |n| {
            if let Some(to) = n.desk.head_beside(&name, up) {
                puts(n, &name, to.as_deref(), true);
            }
        });
    }
    let line = doc.closest(ev.target, ".session, .opened, .has-stuck");
    let own = |doc: &Document, what: &str| line.and_then(|it| doc.query_all_in(it, what).ok()).unwrap_or_default();
    let (own, acts) = (own(doc, ".what, .opened-go, .head"), own(doc, ".can button, .opened-shut, .stuck"));
    let at = acts.iter().position(|it| *it == ev.target);
    let to = match ev.key {
        Some(Key::Right) => acts.get(at.map_or(0, |at| at + 1)),
        Some(Key::Left) => at.and_then(|at| at.checked_sub(1).map_or(own.first(), |at| acts.get(at))),
        _ => {
            rove::along(doc, ev, ev.current, LINES, [&[Key::Up], &[Key::Down]]);
            return;
        }
    };
    if let Some(to) = to.copied() {
        taken(ev);
        rove::goes(doc, to);
    }
}

/// Which line of a session this is. One whose folder is open has two.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    Default,
    Group,
    Settled,
}

/// The id of the line that a session has now: that in Default, or that in its group.
fn line_of(nova: &Nova, id: ThingId) -> String {
    let settled = nova.desk.thing(id).is_some_and(|t| t.settled);
    if settled || nova.desk.is_default(id) { format!("side-{id}") } else { format!("in-{id}") }
}

/// Nova settled it, and on which day.
fn went(doc: &mut Document, at: NodeId, nova: &Nova, then: Ms) -> NodeId {
    let ahead = nova.desk.wall_ahead();
    clock::tells(doc, at, then, move |ms| words::by_itself(then, then + ms, ahead))
}

/// One who helps, and how that goes. `away`: with the computer of the session, so nobody knows whether they still work.
fn helper(doc: &mut Document, at: NodeId, id: ThingId, fares: Fares, away: bool) -> NodeId {
    match fares {
        Fares::Needs => signs::helper(doc, at, Some(id), Far::Waits),
        Fares::Stopped { .. } => signs::helper(doc, at, Some(id), Far::Stopped),
        _ if away => signs::helper(doc, at, Some(id), Far::ToCome),
        _ => signs::named(doc, at, id),
    }
}

/// Those who help, one over the edge of the other. They stand still: the one light is that in the name of the session.
fn crew(doc: &mut Document, at: NodeId, all: &[(ThingId, Fares)], away: bool) -> NodeId {
    let signs = if all.len() > SIGNS { SIGNS - 1 } else { all.len() };
    let more = all.len() - signs;
    ui!(retain doc, at =>
        <span class="crew digits">
            for (id, fares) in all.iter().copied().take(signs), key = id {
                <span class="crew-one">{|doc: &mut Document, at| helper(doc, at, id, fares, away)}</span>
            }
            if more > 0 { <span class="crew-more">{|doc: &mut Document, at| crate::count::bare(doc, at, &format!("+{more}"))}</span> }
        </span>
    )
}

/// A session: at the left how it stands, then what it is about, and at the end the time. With two lines the project and the
/// computer stand under it, also while it rests. With three the project stands over it, with a word at its end when the person has to come, and
/// under it the computer and the time.
fn one(doc: &mut Document, at: NodeId, nova: &Nova, id: ThingId, place: Place) -> NodeId {
    #[cfg(test)]
    BUILT.set(BUILT.get() + 1);
    let Some(entry) = nova.desk.entry(id) else { return at };
    let (lines, settled) = (nova.desk.lines(), place == Place::Settled);
    let tile = slim(nova) && !settled;
    // What is settled says only its name with two lines.
    let lines = if lines == Lines::Two && settled { Lines::One } else { lines };
    let two_lines = lines == Lines::Two && !tile;
    let sign = marks::stands(nova, id, entry.sign);
    // Its colour in the list, and at its end the sign and the word.
    let ((light, picture), stands) = (marks::looks(sign), entry.stands(sign));
    let picture = picture.filter(|_| !settled);
    let busy = matches!(sign, Sign::Works(_));
    // Whoever hears it hears the same words: for whom it waits, and until when.
    let state = match sign {
        _ if entry.halted => STOPPED,
        Sign::NeedsYou | Sign::New | Sign::Waits | Sign::Limit | Sign::Stopped if !stands.is_empty() => stands,
        _ => words::sign(sign),
    };
    // Of two that stand side by side it is the one with the keyboard.
    let front = nova.desk.front();
    let session = |view: View| {
        view.thing()
            .and_then(|it| nova.desk.thing(it))
            .is_some_and(|it| matches!(it.kind, Kind::Thread { .. }) && !it.inside)
    };
    // With three lines, and with two when nothing better is to be said. With one the sign says it alone (decided 88), and the card
    // has the word. What works has a light that goes round, and what rests has its dot.
    let left = Some(&*entry.left).filter(|it| !it.is_empty() && !settled);
    let word = match sign {
        _ if let Some(left) = left => left,
        Sign::NeedsYou | Sign::New | Sign::Stopped | Sign::Waits if !settled => stands,
        _ => "",
    };
    // First whether it is in that tab at all: each line once looked through every tab.
    let main = || {
        nova.desk.tab().is_some_and(|t| t.views().contains(&View::Thing(id)))
            && nova.desk.tabs().iter().any(|t| t.here && t.main == View::Thing(id))
    };
    let here = front == View::Thing(id) || !matches!(front, View::Thing(_) if session(front)) && main();
    let pinned = !settled && nova.desk.thing(id).is_some_and(|t| t.pinned);
    // Never the title twice.
    let same = entry.line.trim().trim_end_matches('.') == entry.name.trim().trim_end_matches('.');
    // The sign of its computer says that it is away, and nothing else does.
    let gone = entry.absent.as_ref().filter(|it| !it.engine);
    let says_it = |word: &str| gone.is_some_and(|it| it.word() == word);
    let does = if same || entry.line == state || says_it(&entry.line) { "" } else { &*entry.line };
    let waits = nova.desk.waits_for(id);
    // The person's turn: the sign says how it stands, and the thing itself has the second line.
    let turn = !tile && !settled && matches!(sign, Sign::NeedsYou | Sign::New | Sign::Stopped);
    let wants = waits.map_or(does, |it| if it.wants.is_empty() { it.text } else { it.wants });
    let wants = nova_model::first_line(wants).trim();
    // Of one that went on elsewhere it says where, whatever was said last.
    let wants =
        Some(wants).filter(|it| turn && left.is_none() && !it.is_empty() && ![state, stands, entry.name].contains(it));
    let stands = if turn || sign == Sign::Waits { "" } else { stands };
    let stands = if says_it(stands) { "" } else { stands };
    // With one line there is no more room for it.
    let is_there =
        || nova.desk.thing(id).and_then(|it| it.elsewhere.as_ref()).is_some_and(|it| it.way == Leaving::Went);
    let stands = match left {
        Some(_) if lines == Lines::One && !tile => {
            if is_there() {
                "Went on"
            } else {
                "Goes"
            }
        }
        _ => stands,
    };
    let word = if says_it(word) { "" } else { word };
    // What it asks, what went wrong and its last words say that themselves.
    let says = if wants.is_some() { "" } else { word };
    let stays = if pinned { "Pinned" } else { "" };
    // In the order it is read, and what the line leaves out.
    let helpers = nova.desk.who_helps(id);
    // With two lines the second one is for what is asked, for what went wrong or for the last words, when there is such a thing.
    let helped = !settled && !tile && !(two_lines && turn);
    let helps = if helped { nova.desk.crew(id) } else { vec![] };
    let counts = !helps.is_empty();
    // The head of its folder says that name for all in it.
    let said = place == Place::Group && nova.desk.thing(id).is_some_and(|it| it.group.is_none());
    let project = Some(entry.reads).filter(|_| !said);
    // With nothing before it the computer begins its line. Whoever waits or has something to say has the line for that.
    let whole_asks = wants.filter(|_| two_lines && asks(nova, id));
    let two = gone.is_some() && whole_asks.is_none() && nova.desk.stands_alike(id, &nova.desk.away_alike());
    // It has all of the line, or a long name would leave half a word of it.
    let whole_line = sign == Sign::Waits || left.is_some();
    let works_there = two || !whole_line && wants.is_none();
    let alone = says.is_empty() && wants.is_none() && project.is_none();
    let with = rooms::of(nova, id).map_or(String::new(), |room| format!("shared with {}", rooms::names(room)));
    // Nobody pressed that, and the day stands behind it for the eye.
    let by_itself = nova.desk.settled_by_itself(id).filter(|_| settled);
    let its = if by_itself.is_some() { "settled by itself" } else { "" };
    let before = marks::listed(&[entry.name, state, waits.map_or("", |it| it.short), does]);
    let lies = unsent::of(nova, id).filter(|_| !tile);
    let unsent = lies.as_ref().map_or("", |it| &it.says);
    let behind = marks::listed(&[&helpers, entry.reads, entry.on, stays, &with, its, unsent]);
    // Among the settled when it was put away, or their order would look like none.
    let away_since = nova.desk.thing(id).filter(|_| settled).map(|it| it.put_away());
    let rests = away_since.unwrap_or(entry.touched);
    // The same as the row: how long it works, when its computer was seen last, or when something came.
    let (then, since) = (entry.since.or(entry.seen).unwrap_or(rests), entry.since.is_some());
    let away = entry.seen.is_some();
    let key = if place == Place::Group { format!("in-{id}") } else { format!("side-{id}") };
    // It can be in two places, and its name is written in one of them.
    let naming = nova.see::<Mine>().naming == Some(Named::Session(id)) && key == line_of(nova, id);
    // That sign has a place of its own, which nothing takes from it. Where a line says the computer it is the one of that.
    let sleeps = gone.filter(|_| !tile && (lines == Lines::One || lines == Lines::Two && !works_there));
    // It is not theirs to sort whose session it is not.
    let own = !change::guest(nova, id);
    // A terminal without a session is only closed, and opens again.
    let closed = settled && nova.desk.thing(id).is_some_and(|t| !t.settled);
    let settle = if closed {
        "Open again"
    } else if settled {
        "Bring back"
    } else {
        words::SETTLE
    };
    let pin = if pinned { "Unpin" } else { "Pin" };
    let (of, by_key, called, held) = (key.clone(), key.clone(), entry.name.to_string(), !settled && !naming);
    let (begins, ends) = nova.desk.name_and_end(id, entry.name);
    let (mut whole, mut part, mut button) = (None, None, NodeId::default());
    // The time alone, or since when it is that it waits for. How it stands says the sign at the left.
    let end = |doc: &mut Document, at: NodeId| {
        ui!(retain doc, at =>
            <span class="end" class:digits={stands.is_empty()}>
                if sign == Sign::Limit && entry.until.is_some() { {|doc: &mut Document, at| pages::End::of(&entry).draw(doc, at)} }
                else if !stands.is_empty() { {stands} }
                else if let Some(then) = by_itself { {|doc: &mut Document, at| went(doc, at, nova, then)} }
                else if let Some(since) = entry.since { {|doc: &mut Document, at| clock::short(doc, at, since)} }
                else { {|doc: &mut Document, at| clock::brief(doc, at, entry.seen.unwrap_or(rests))} }
            </span>
        )
    };
    let far = |doc: &mut Document, at: NodeId, alone: bool| {
        ui!(retain doc, at => <span class="far" class:alone={alone}>
            if let Some(it) = gone {
                // Where the sign of one that is awake stands, and as bright. Without a mark one that does not answer would look
                // like that.
                if lines == Lines::Two { <span class="far-gone">{|doc: &mut Document, at| signs::asleep(doc, at, it.made, it.silent)}if it.silent { <i:{Icon::Unheard} class="gone-asks"/> }</span> }
                else { {|doc: &mut Document, at| signs::asleep(doc, at, it.made, it.silent)} }
                // Its sign alone does not say which of two that look the same it is, and with two lines each says its computer.
                if two || lines == Lines::Two { <span class="far-name">{&it.nick}</span> }
            } else { <i:{marks::computer(entry.made)}/><span class="far-name">{&entry.nick}</span> }
        </span>)
    };
    let row = ui!(retain doc, at =>
        <div class={format!("session {light}")} class:from-top={lines != Lines::Three && !tile} class:sleeps={sleeps.is_some()} class:on={here} class:naming-it={naming}
            // Not when it enters: a row that goes to its new place comes under a pointer that lies still.
            on:pointermove={move |doc: &mut Document, _: &mut Event| {
                let on = of.clone();
                soon(doc, move |n| card::over(n, id, on));
            }}
            on:pointerleave={move |doc: &mut Document, _: &mut Event| soon(doc, move |n| card::out(n, id))}
            on:pointerdown={|doc: &mut Document, _: &mut Event| soon(doc, card::hush)}
            on:focusin={move |doc: &mut Document, ev: &mut Event| if doc.matches(ev.target, ":focus-visible") {
                let on = by_key.clone();
                soon(doc, move |n| card::by_key(n, id, on));
            }}
            on:focusout={|doc: &mut Document, _: &mut Event| soon(doc, card::leaves)}>
            <button id={key.clone()} ref={&mut button} class="what" tabindex="-1" aria-current={here.then_some("page")}
                on:keydown={move |doc: &mut Document, ev: &mut Event| if ev.key == Some(Key::F(10)) && ev.mods.shift {
                    taken(ev);
                    let at = Under::Node(key.clone());
                    hand(doc, move |n| change::session(n, id, at));
                }}
                on:click={move |doc: &mut Document, ev: &mut Event| {
                    // Twice: another name.
                    let twice = own && ev.clicks == 2;
                    soon(doc, card::hush);
                    open(doc, move |n| if twice {
                        n.act(|d| d.keep_tab(View::Thing(id)));
                        change::name(n, Named::Session(id));
                    } else {
                        go(n, id);
                    });
                }}
                on:pointerdown={move |doc: &mut Document, ev: &mut Event| {
                    if held && ev.button == PointerButton::Primary {
                        moving::grip(doc, ev, Hold::Thing(id), &called);
                    }
                    float::asks(doc, ev, move |n, at| change::session(n, id, at));
                }}>
                if tile {
                    <span ref={&mut whole} retain={if busy { stencil_ui::Retention::FRAGMENT } else { stencil_ui::Retention::NONE }} class="name letters">{nova.desk.letters(id)}</span>
                    if let Some(it) = picture.filter(|_| !busy) { <span class="end">{|doc: &mut Document, at| marks::picture(doc, at, it)}</span> }
                } else {
                if !settled {
                    <span class="stands">
                        if busy { <span class="ring-in" exit={signs::GIVES}>{|doc: &mut Document, at| signs::one_of_many(doc, at, false)}</span> }
                        else if let Some(it) = picture { {|doc: &mut Document, at| marks::picture(doc, at, it)} }
                        else { <i:rests class="idle"/> }
                    </span>
                }
                if lines == Lines::Three {
                    <span class="works-in">
                        // For whom it waits has all of the line.
                        if whole_line && !word.is_empty() { <span class="comes-for grows fades">{word}</span> }
                        else {
                            <span class="grows fades">{project.unwrap_or_default()}</span>
                            if !word.is_empty() { <span class="comes-for">{word}</span> }
                        }
                    </span>
                }
                <span class="first">
                    if naming { {|doc: &mut Document, at| change::field(doc, at, Named::Session(id), entry.name)} }
                    else {
                        <span ref={&mut whole} retain={if busy { stencil_ui::Retention::FRAGMENT } else { stencil_ui::Retention::NONE }} class="name grows fades" class:from-right={marks::from_right(entry.name)} class:parted={!ends.is_empty()}>if ends.is_empty() { {entry.name} } else { <span ref={&mut part} class="name-begins">{begins}</span><span class="name-ends">{ends}</span> }</span>
                        if !with.is_empty() { <i:{Icon::Users} class="shared-with"/> }
                        if let Some(it) = lies.as_ref().filter(|_| lines == Lines::One || whole_asks.is_some()) { {|doc: &mut Document, at| unsent::draw(doc, at, it)} }
                        if counts && lines == Lines::One { {|doc: &mut Document, at| crew(doc, at, &helps, gone.is_some())} }
                        if lines != Lines::Three { {|doc: &mut Document, at| end(doc, at)} }
                    }
                </span>
                if let Some(asks) = whole_asks {
                    <span class="wants asks-whole" class:asks-short={high(nova, id).0.is_some_and(|it| it <= TWO)}>{asks}</span>
                } else if lines == Lines::Two {
                    <span class="works-in">
                        if !alone { <span class="grows where-it-works">
                            if !says.is_empty() { <span class="how" class:fades={whole_line}>{says}</span> }
                            if whole_line {}
                            else if let Some(wants) = wants { <span class="wants fades">{wants}</span> }
                            else if let Some(name) = project { <span class="fades">{name}</span> }
                        </span> }
                        if alone {
                            if works_there { {|doc: &mut Document, at| far(doc, at, true)} }
                            <span class="grows"></span>
                        }
                        if let Some(it) = &lies { {|doc: &mut Document, at| unsent::draw(doc, at, it)} }
                        if counts { {|doc: &mut Document, at| crew(doc, at, &helps, gone.is_some())} }
                        if !alone && works_there { {|doc: &mut Document, at| far(doc, at, false)} }
                    </span>
                }
                if lines == Lines::Three {
                    <span class="works-in at-foot">
                        {|doc: &mut Document, at| far(doc, at, true)}
                        <span class="grows"></span>
                        if let Some(it) = &lies { {|doc: &mut Document, at| unsent::draw(doc, at, it)} }
                        if counts { {|doc: &mut Document, at| crew(doc, at, &helps, gone.is_some())} }
                        {|doc: &mut Document, at| end(doc, at)}
                    </span>
                }
                }
                if let Some(it) = sleeps { <span class="moon">{|doc: &mut Document, at| signs::asleep(doc, at, it.made, it.silent)}</span> }
            </button>
            if pages::listens(nova, Some(id)) { {|doc: &mut Document, at| pages::live(doc, at, nova, Some(id))} }
            if own && !naming && !tile {
                <div class="can">
                    if !settled {
                        <button class="icon mid pin" tabindex="-1" title={pin} aria-label={format!("{pin} {}", entry.name)} on:click={press(move |n| n.act(|d| d.pin(id, !pinned)))}>
                            <i:{if pinned { Icon::Pinned } else { Icon::Pin }}/>
                        </button>
                    }
                    <button class="icon mid tick" tabindex="-1" title={settle} aria-label={format!("{settle} {}", entry.name)} on:click={press(move |n| if closed { go(n, id) } else { n.act(|d| d.settle(id, !settled)) })}>
                        <i:{if settled { Icon::RefreshCw } else { Icon::Settle }}/>
                    </button>
                </div>
            }
        </div>
    );
    let absent = gone.cloned();
    crate::clock::names(doc, button, "aria-label", then, move |ms| {
        let time = match () {
            // The whole of it, and what it did last where nobody knows whether it still does.
            () if let Some(it) = &absent => {
                let last = if away { String::new() } else { words::ago(ms) };
                return marks::listed(&[&before, &last, &behind, &it.tells(then + ms - it.seen)]);
            }
            // Its seconds are for the eye only.
            () if since && ms < 60_000 => String::new(),
            () if away => words::last_seen(ms).trim_start_matches(", ").to_owned(),
            () => words::ago(ms),
        };
        marks::listed(&[&before, &time, &behind])
    });
    crate::clock::passes(doc, part.or(whole), busy);
    signs::turns(doc, row, light);
    row
}
