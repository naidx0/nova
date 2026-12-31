//! Left: Nova, and under it the sessions, and nothing that is inside one. What is pinned stands over all groups, Default has every session
//! until the person puts it into a group of theirs, and the folders come behind. Under the one line of the window are the
//! open pages of the browser, and at the foot is always what is settled. How a name looks says how its session stands:
//! a light runs over one that works, one that calls is bright, one that was seen is grey. A right press on the empty
//! part, or the plus of Default, begins a session or a group. A pointer that rests on a session gets a card beside it.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};

use nova_desk::{Desk, Entry, Far, Group, Hold, Left as Line, Lines, Open, Show, Sign, Strip, TabId, View, words};
use nova_model::{Fares, Kind, Mark, STOPPED, ThingId, WorkspaceId};
use stencil_ui::{
    Document, Event, ExitTransition, ItemSelection, Key, NodeId, PointerButton, ScrollBlock, Sheet, Tag, sheet, ui,
};

use crate::areas::Area;
use crate::float::Under;
use crate::news::News;
use crate::nova::Nova;
use crate::once::once;
use crate::press::{hand, open, press, soon, taken};
use crate::start::Icon;
use crate::{clock, float, glide, marks, moving, pages, reach, rooms, rove, signs, top};

#[cfg(test)]
mod calm_tests;
mod card;
pub mod change;
pub mod edge;
#[cfg(test)]
mod sides_tests;
#[cfg(test)]
mod tests;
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
}

/// With more lines than this only those in sight are drawn.
const MOST: usize = 40;
/// So many of what is settled stand there at first, and so many come with each press.
const FEW: usize = 5;
const MORE: usize = 10;
/// So many of those who help have their sign in a line, and behind them stands how many more there are.
const SIGNS: usize = 4;
/// A list as wide as this or less has no room for all that its lines say, as in left.css.
const NARROW: f32 = 255.0;
/// With one line for each, a session that asks or failed is so high, because it says that in a second one.
const TWO: u32 = 54;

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
}

#[cfg(test)]
thread_local! { pub static DRAWS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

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
        }
    }

    fn stands(&self, doc: &Document) -> [glide::Lines; 2] {
        [
            glide::lines(doc, self.at, ".list", &[".pages-part", ".opened-all"]),
            glide::lines(doc, self.at, ".rest", &[".rest-more"]),
        ]
    }
}

/// It comes over the window, or goes again.
pub fn come(nova: &mut Nova) {
    let under = if nova.slim() { Under::Point(8.0, 56.0) } else { Under::Node("fold".into()) };
    nova.sheet(under, OVER, |_, at, _| Box::new(Left::new(at, true)));
}

/// Whether its lines are tiles: not while all of it lies over the window.
fn slim(nova: &Nova) -> bool {
    nova.slim() && !nova.is_open(OVER)
}

/// How high a session stands, and the air to the next.
fn tall(nova: &Nova) -> (u32, f32) {
    if slim(nova) { (36, 4.0) } else { (wide_row(nova), 2.0) }
}

/// The same where it has its name.
fn wide_row(nova: &Nova) -> u32 {
    [36, 56, 76][nova.desk.lines() as usize]
}

/// Whether a session has a second line although each has one.
fn has_two(nova: &Nova, line: Line) -> bool {
    let (Line::One(id) | Line::In(id)) = line else { return false };
    let calls =
        || nova.desk.waits(id) || nova.desk.thing(id).is_some_and(|t| [Mark::Asks, Mark::Stopped].contains(&t.mark));
    // Nearly all have nothing to say, and with two thousand of them each is asked.
    let entry = Some(id)
        .filter(|_| nova.desk.lines() == Lines::One && !slim(nova) && calls())
        .and_then(|id| nova.desk.entry(id));
    entry.is_some_and(|it| wants(nova, &it, marks::stands(nova, id, it.sign)).is_some())
}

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
        let about =
            |show: &Show| matches!(show, Show::List | Show::Tabs | Show::Thing(_) | Show::Computers | Show::Control);
        let own = news.own::<Mine>() || news.own::<pages::Web>() || news.own::<edge::Edges>() || turned;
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
        if turned || doc.reduced_motion || doc.has_class(doc.root(), "by-key") {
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
        let pages: Vec<_> = nova.desk.tabs().into_iter().filter(|tab| tab.strip == Strip::Browser).collect();
        let alike = |tab: &Open| pages.iter().filter(|it| it.look.name == tab.look.name).count() > 1;
        self.front = pages.iter().find(|tab| tab.here).map(|tab| tab.id);
        let stands = lines.iter().filter_map(|it| if let Line::One(id) | Line::In(id) = it { Some(*id) } else { None });
        let web = pages.iter().flat_map(|tab| tab.inside.iter().chain([&tab.main])).filter_map(|it| it.thing());
        self.shown = stands.chain(web).chain(settled[..shown].iter().copied()).chain(nova.desk.nova()).collect();
        ui!(retain doc, self.at =>
            <nav retain="fragment" class="left" class:over={self.over} class:slim={!self.over && nova.slim()} class:tight={self.over && nova.list_wide() <= NARROW} class:glass={out}
                on:pointerenter={|doc: &mut Document, _: &mut Event| edge::at(doc, Edge::List, true)}
                on:pointerleave={|doc: &mut Document, _: &mut Event| edge::at(doc, Edge::List, false)} style:--tall={tall(nova).0} aria-label="Sessions"
                on:pointerdown={|doc: &mut Document, ev: &mut Event| {
                    // On a line it is for that line. A head that is no group is the list, and so is the room below the last line.
                    if doc.closest(ev.target, "button:not(.head), .session, .group").is_none() {
                        float::asks(doc, ev, change::list);
                    }
                }}>
                if nova.slim() && !self.over { {|doc: &mut Document, at| top::places(doc, at, nova)} }
                if here {
                {|doc: &mut Document, at| reach::tile(doc, at, nova)}
                <div class="list scrolls soft-end" on:keydown={|doc: &mut Document, ev: &mut Event| keys(doc, ev)}
                    on:pointerenter={|doc: &mut Document, _: &mut Event| soon(doc, |n| n.act(|d| d.hold(true)))}
                    on:pointerleave={|doc: &mut Document, _: &mut Event| soon(doc, |n| n.act(|d| d.hold(false)))}>
                    if matches!(lines.first(), Some(Line::One(_))) { <p class="head pins"><span>"Pinned"</span></p> }
                    if lines.len() > MOST {
                        <div>{|doc: &mut Document, host| visible(doc, host, nova, lines)}</div>
                    } else {
                        for (n, line) in lines.iter().copied().enumerate(), key = key(nova, line) {
                            <div class={match line { Line::One(_) | Line::In(_) => "line holds", Line::More(_) => "line", _ => "line heads" }} class:two-lines={has_two(nova, line)} style:--at={n * 2 + 1} style:--was={n * 2} exit={ExitTransition::class("bye")}>
                                {|doc: &mut Document, at| draw_line(doc, at, nova, line)}
                            </div>
                        }
                    }
                </div>
                if !pages.is_empty() {
                    if !lines.is_empty() { <div class="pages-part"></div> }
                    <div class="opened-all scrolls soft-end" aria-label="Pages" on:keydown={|doc: &mut Document, ev: &mut Event| keys(doc, ev)} style={format!("--pages: {}", pages.len())}>
                        for tab in pages.iter(), key = tab.id { <div>{|doc: &mut Document, at| page(doc, at, nova, tab, alike(tab))}</div> }
                    </div>
                }
                <div class="left-rest"></div>
                if many > 0 {
                if tiles {
                    <button id="settled" class="head" aria-haspopup="dialog" title={words::SETTLED} aria-label={heard.clone()}
                        on:click={press(|n| n.sheet(Under::Beside("settled".into()), words::SETTLED, |_, at, _| Box::new(Away { at, rest: None })))}>
                        <i:{Icon::Settle}/><span class="count digits">{|doc: &mut Document, at| crate::count::draw(doc, at, &many.to_string())}</span>
                    </button>
                } else {
                <button id="settled" class="head" aria-expanded={(shown > 0).to_string()} aria-label={heard}
                    on:click={press(|n| { let mine = n.my::<Mine>(); mine.settled = if mine.settled > 0 { 0 } else { FEW }; })}>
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
            bind(doc, list, nova);
        }
        if let Some(list) = self.rest.filter(|list| doc.items_pending(*list)) {
            bind_settled(doc, list, nova, &nova.desk.put_by());
        }
        if let Some(was) = self.stood.take() {
            doc.rect(self.at);
            for ((was, now), list) in was.iter().zip(self.stands(doc)).zip([".list", ".rest"]) {
                if let Some(list) = crate::press::drawn_in(doc, self.at, list).filter(|_| !was.is_empty()) {
                    glide::slide(doc, list, was, &now);
                }
            }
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
    ui!(retain doc, at =>
        <div class="rest-place">
            {|doc: &mut Document, at| crate::unroll::rolls(doc, at, shown > 0, |doc, at| ui!(retain doc, at =>
                <div class="rest scrolls soft-end" on:keydown={|doc: &mut Document, ev: &mut Event| keys(doc, ev)}>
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
            <div class="left over put-away" style:--tall={wide_row(nova)}>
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
            bind_settled(doc, list, nova, &nova.desk.put_by());
        }
    }
}

fn draw_line(doc: &mut Document, at: NodeId, nova: &Nova, line: Line) -> NodeId {
    match line {
        Line::Default { asks, open, .. } => first(doc, at, nova, asks, nova.desk.in_default(), open),
        Line::One(id) => one(doc, at, nova, id, Place::Default),
        Line::In(id) => one(doc, at, nova, id, Place::Group),
        Line::Group(g) => nova.desk.group(g).map_or(at, |g| group(doc, at, nova, g)),
        Line::More(more) => rest(doc, at, nova, "more-default", more, Desk::more_default),
        Line::MoreFolders(more) => rest(doc, at, nova, "more-folders", more, Desk::more_folders),
    }
}

fn visible(doc: &mut Document, host: NodeId, nova: &Nova, lines: &[Line]) -> NodeId {
    let list = ui!(retain doc, host => <div class="left-lines"></div>);
    let (height, gap) = tall(nova);
    let high: Vec<_> = lines.iter().map(|line| if has_two(nova, *line) { TWO } else { height }).collect();
    let keys = lines.iter().zip(&high).map(|(line, high)| {
        let mut hash = DefaultHasher::new();
        match line {
            Line::One(_) | Line::In(_) => line.hash(&mut hash),
            _ => key(nova, *line).hash(&mut hash),
        }
        (hash.finish(), u64::from(*high))
    });
    doc.sync_items(list, ItemSelection::Widget, once(keys), |i, _| match lines[i] {
        Line::One(_) | Line::In(_) => high[i] as f32 + gap,
        _ => 40.0,
    });
    doc.set_item_overscan(list, 2);
    let naming = nova.see::<Mine>().naming.as_ref().and_then(|name| {
        lines.iter().position(|line| match (line, name) {
            (Line::One(id) | Line::In(id), Named::Session(who)) => who == id,
            (Line::Group(g), Named::Group(name)) => nova.desk.group(*g).is_some_and(|group| &group.name == name),
            _ => false,
        })
    });
    doc.pin_item(list, naming);
    if let Some(i) = naming {
        doc.reveal_item(list, i, ScrollBlock::Nearest);
    }
    bind(doc, list, nova);
    list
}

fn bind(doc: &mut Document, list: NodeId, nova: &Nova) {
    doc.bind_item_rows(list, |doc, i, _, old| {
        let at = old.unwrap_or_else(|| doc.create(Tag::Div));
        let line = nova.desk.left()[i];
        doc.toggle_class(at, "line", true);
        doc.toggle_class(at, "holds", matches!(line, Line::One(_) | Line::In(_)));
        doc.toggle_class(at, "two-lines", has_two(nova, line));
        doc.toggle_class(at, "heads", matches!(line, Line::Default { .. } | Line::Group(_) | Line::MoreFolders(_)));
        draw_line(doc, at, nova, line);
        at
    });
}

/// What is settled, when so much of it shows.
fn long(doc: &mut Document, host: NodeId, nova: &Nova, all: &[ThingId]) -> NodeId {
    let list = ui!(retain doc, host => <div class="rest-lines"></div>);
    let height = wide_row(nova);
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
    bind_settled(doc, list, nova, all);
    list
}

fn bind_settled(doc: &mut Document, list: NodeId, nova: &Nova, all: &[ThingId]) {
    doc.bind_item_rows(list, |doc, i, _, old| {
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

/// The head of Default, and under the pointer the plus.
fn first(doc: &mut Document, at: NodeId, nova: &Nova, asks: u32, count: u32, open: bool) -> NodeId {
    let end = if slim(nova) { count.to_string() } else { words::in_group(asks, count, open) };
    let heard = marks::listed(&[words::DEFAULT, &words::in_group(asks, count, open)]);
    ui!(retain doc, at =>
        <div class="first-head">
            <button id="default" class="head" aria-expanded={open.to_string()} aria-label={heard} on:click={press(|n| n.act(|d| d.fold_default()))}>
                if slim(nova) { <span class="letters">{short(words::DEFAULT)}</span> } else { <span>{words::DEFAULT}</span>{|doc: &mut Document, at| arrow(doc, at, open)} }
                <span class="grows"></span><span class="count digits" class:waits={asks > 0 && !open}>{|doc: &mut Document, at| crate::count::draw(doc, at, &end)}</span>
            </button>
            <button id="list-more" class="icon small over" aria-haspopup="menu" title="New session or group" aria-label="New session or group"
                on:click={press(|n| change::list(n, Under::Node("list-more".into())))}><i:plus/></button>
        </div>
    )
}

/// An open page of the browser. It is the same page as its tab, so a press goes there and the cross closes that.
/// `alike`: another one there has the same name, so its address stands behind it.
fn page(doc: &mut Document, at: NodeId, nova: &Nova, tab: &Open, alike: bool) -> NodeId {
    let (id, name) = (tab.id, tab.look.name);
    let live = tab.main.thing().filter(|it| pages::listens(nova, Some(*it)));
    let whose = tab.main.thing().filter(|_| alike).and_then(|it| pages::whose(nova, it));
    let called = marks::listed(&[name, whose.as_deref().unwrap_or_default()]);
    ui!(retain doc, at =>
        <div class="opened" class:on={tab.here} class:lives={live.is_some()}
            on:pointerdown={move |doc: &mut Document, ev: &mut Event| if ev.button == PointerButton::Auxiliary { hand(doc, move |n| top::close(n, id)) }}>
            <button id={format!("web-{id}")} class="opened-go" tabindex="-1" title={called.clone()} aria-label={marks::heard(&called, tab.look.sign)} aria-current={tab.here.then_some("page")}
                on:click={press(move |n| leads(n, |d| d.go_tab(id)))}>
                {|doc: &mut Document, at| top::sign(doc, at, nova, tab.main, tab.needs_you)}<span class="fades" class:grows={whose.is_none()}>{name}</span>if let Some(it) = &whose { <span class="opened-whose fades from-right">{it}</span> }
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
    let end = if empty { String::new() } else { words::in_group(it.asks, it.count as u32, it.open) };
    let heard = marks::listed(&[&it.name, &end]);
    let end = if slim(nova) && !empty { it.count.to_string() } else { end };
    let named = Named::Group(name.clone());
    let naming = nova.see::<Mine>().naming.as_ref() == Some(&named);
    let of = name.clone();
    ui!(retain doc, at =>
        <button id={format!("group-{name}")} class="head group" class:empty={empty} aria-label={heard} title={if slim(nova) { it.name.clone() } else { folder.unwrap_or_default() }} aria-expanded={it.open.to_string()}
            // With nothing in it there is nothing to open: a press begins there.
            on:click={press(move |n| match project.filter(|_| empty) {
                Some(project) => begin_in(n, project),
                None => n.act(|d| d.fold_group(&name)),
            })}
            on:pointerdown={move |doc: &mut Document, ev: &mut Event| {
                let name = of.clone();
                float::asks(doc, ev, move |n, at| change::group(n, &name, at));
            }}>
            if naming { {|doc: &mut Document, at| change::field(doc, at, named, &it.name)} }
            else if slim(nova) { <span class="letters">{short(&it.name)}</span> }
            else { <span class="fades">{&it.name}</span> {|doc: &mut Document, at| arrow(doc, at, it.open)} <span class="grows"></span> }
            <span class="count digits" class:waits={it.asks > 0 && !it.open}>{|doc: &mut Document, at| crate::count::draw(doc, at, &end)}</span>
        </button>
    )
}

/// What the arrows go through.
const LINES: &str = ".what, .head.group, #default, .opened-go, .rest-more .head";

/// Up and down go from line to line, right to what can be done with one, and left back to it. Shift+F10 opens its menu.
fn keys(doc: &mut Document, ev: &mut Event) {
    let line = doc.closest(ev.target, ".session, .opened");
    let own = |doc: &Document, what: &str| line.and_then(|it| doc.query_all_in(it, what).ok()).unwrap_or_default();
    let (own, acts) = (own(doc, ".what, .opened-go"), own(doc, ".can button, .opened-shut"));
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

/// How a row looked when it was drawn last, and whether it turned from work to that.
struct Was((&'static str, bool));

/// What a session does, unless its name or how it stands says that already. The sign of its computer says that it is away, and
/// nothing else does.
fn does<'a>(entry: &'a Entry<'_>, sign: Sign) -> &'a str {
    let same = entry.line.trim().trim_end_matches('.') == entry.name.trim().trim_end_matches('.');
    let state = if entry.halted { STOPPED } else { words::sign(sign) };
    let away = entry.absent.as_ref().is_some_and(|it| !it.engine) && entry.line == words::AWAY;
    if same || away || entry.line == state { "" } else { &entry.line }
}

/// It is the person's turn: the sign says how it stands, and the thing itself has a line. With one line for each only what it
/// asks and why it failed have one of their own.
fn wants<'a>(nova: &'a Nova, entry: &'a Entry<'_>, sign: Sign) -> Option<&'a str> {
    let turn = match sign {
        Sign::NeedsYou | Sign::Stopped => true,
        Sign::New => nova.desk.lines() != Lines::One,
        _ => false,
    };
    let state = if entry.halted { STOPPED } else { words::sign(sign) };
    let says = nova.desk.waits_for(entry.id).filter(|_| turn);
    let says = says.map_or(does(entry, sign), |it| if it.wants.is_empty() { it.text } else { it.wants });
    let says = nova_model::first_line(says).trim();
    Some(says).filter(|it| turn && !it.is_empty() && ![state, entry.stands(sign), entry.name].contains(it))
}

/// Those who help, one over the edge of the other. They stand still: the one light is that in the name of the session.
fn crew_signs(doc: &mut Document, at: NodeId, crew: &[(ThingId, Fares)], away: bool) -> NodeId {
    let more = crew.len().saturating_sub(SIGNS);
    ui!(retain doc, at =>
        <span class="crew-signs digits">
            for (id, fares) in crew.iter().copied().take(SIGNS), key = id {
                <span class="crew-one">{|doc: &mut Document, at| match fares {
                    Fares::Needs => signs::helper(doc, at, Some(id), Far::Waits),
                    Fares::Stopped { .. } => signs::helper(doc, at, Some(id), Far::Stopped),
                    // Nobody knows whether they still work.
                    _ if away => signs::helper(doc, at, Some(id), Far::ToCome),
                    _ => signs::named(doc, at, id),
                }}</span>
            }
            if more > 0 { <span class="crew-more">{|doc: &mut Document, at| crate::count::bare(doc, at, &format!("+{more}"))}</span> }
        </span>
    )
}

/// A session: at the left how it stands, then what it is about. With one line only who helps and a computer that is away stand
/// behind that, and its card says the rest. With two the time is at the end, and the project and the computer stand under it.
/// With three the project stands over it, with a word at its end when the person has to come, and under it the computer and the
/// time.
fn one(doc: &mut Document, at: NodeId, nova: &Nova, id: ThingId, place: Place) -> NodeId {
    let Some(entry) = nova.desk.entry(id) else { return at };
    let (lines, settled) = (nova.desk.lines(), place == Place::Settled);
    let tile = slim(nova) && !settled;
    let sign = marks::stands(nova, id, entry.sign);
    // Its colour in the list, and at its end the sign and the word.
    let ((light, picture), stands) = (marks::looks(sign), entry.stands(sign));
    let picture = picture.filter(|_| !settled);
    let busy = matches!(sign, Sign::Works(_));
    let state = if entry.halted { STOPPED } else { words::sign(sign) };
    // Of two that stand side by side it is the one with the keyboard.
    let front = nova.desk.front();
    let session = |view: View| {
        view.thing()
            .and_then(|it| nova.desk.thing(it))
            .is_some_and(|it| matches!(it.kind, Kind::Thread { .. }) && !it.inside)
    };
    // What stands over its name with three lines is what one hears with any.
    let calls = match sign {
        Sign::NeedsYou => Some("Asks you"),
        Sign::Stopped => Some("Failed"),
        _ => None,
    };
    // First whether it is in that tab at all: each line once looked through every tab.
    let main = || {
        nova.desk.tab().is_some_and(|t| t.views().contains(&View::Thing(id)))
            && nova.desk.tabs().iter().any(|t| t.here && t.main == View::Thing(id))
    };
    let here = front == View::Thing(id) || !matches!(front, View::Thing(_) if session(front)) && main();
    let pinned = !settled && nova.desk.thing(id).is_some_and(|t| t.pinned);
    let gone = entry.absent.as_ref().filter(|it| !it.engine);
    let does = does(&entry, sign);
    let waits = nova.desk.waits_for(id);
    let turn = !tile && !settled && matches!(sign, Sign::NeedsYou | Sign::New | Sign::Stopped);
    let wants = wants(nova, &entry, sign).filter(|_| turn);
    let stands = if turn || sign == Sign::Waits { "" } else { stands };
    let stands = if gone.is_some() && stands == words::AWAY { "" } else { stands };
    let stays = if pinned { "Pinned" } else { "" };
    // In the order it is read, and what the line leaves out.
    let helpers = nova.desk.who_helps(id);
    // Who helps never gives way to a long name of the project.
    let crew = if settled || tile { vec![] } else { nova.desk.crew(id) };
    let counts = !crew.is_empty();
    // With two lines there is room for the words when one of them needs the person or failed.
    let trouble = crew.first().is_some_and(|it| it.1 != Fares::Works);
    // The head of its folder says that name for all in it, and to be in no project is nothing to say.
    let said = place == Place::Group && nova.desk.thing(id).is_some_and(|it| it.group.is_none());
    let project = Some(entry.project).filter(|it| !said && *it != words::NO_PROJECT);
    // With nothing before it the computer begins its line.
    let alone = wants.is_none() && project.is_none() && !counts;
    let with = rooms::of(nova, id).map_or(String::new(), |room| format!("shared with {}", rooms::names(room)));
    let before = marks::listed(&[entry.name, calls.unwrap_or(state), waits.map_or("", |it| it.short), does]);
    let behind = marks::listed(&[&helpers, entry.project, entry.on, stays, &with]);
    // Among the settled when it was put away, or their order would look like none.
    let away_since = nova.desk.thing(id).filter(|_| settled).map(|it| it.put_away());
    let rests = away_since.unwrap_or(entry.touched);
    // The same as the row: how long it works, when its computer was seen last, or when something came.
    let (then, since) = (entry.since.or(entry.seen).unwrap_or(rests), entry.since.is_some());
    let away = entry.seen.is_some();
    let key = if place == Place::Group { format!("in-{id}") } else { format!("side-{id}") };
    // It can be in two places, and its name is written in one of them.
    let naming = nova.see::<Mine>().naming == Some(Named::Session(id)) && key == line_of(nova, id);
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
    let (of, called, held) = (key.clone(), entry.name.to_string(), !settled && !naming);
    let (begins, ends) = nova.desk.name_and_end(id, entry.name);
    let (mut whole, mut part, mut button) = (None, None, NodeId::default());
    // The time alone, or since when it is that it waits for. How it stands says the sign at the left.
    let end = |doc: &mut Document, at: NodeId| {
        ui!(retain doc, at =>
            <span class="end" class:digits={stands.is_empty()}>
                if sign == Sign::Limit && entry.until.is_some() { {|doc: &mut Document, at| pages::End::of(&entry).draw(doc, at)} }
                else if !stands.is_empty() { {stands} }
                else if let Some(since) = entry.since { {|doc: &mut Document, at| clock::short(doc, at, since)} }
                else { {|doc: &mut Document, at| clock::brief(doc, at, rests)} }
            </span>
        )
    };
    let far = |doc: &mut Document, at: NodeId, alone: bool| {
        ui!(retain doc, at => <span class="far" class:alone={alone}>
            if let Some(it) = gone { {|doc: &mut Document, at| signs::gone(doc, at, it, false)} }
            else { <i:{marks::computer(entry.made)}/>{&entry.nick} }
        </span>)
    };
    let row = ui!(retain doc, at =>
        <div class={format!("session {light}")} class:on={here} class:sleeps={gone.is_some()} class:naming-it={naming}
            on:pointerenter={move |doc: &mut Document, _: &mut Event| {
                let on = of.clone();
                soon(doc, move |n| card::over(n, id, on));
            }}
            on:pointermove={|doc: &mut Document, _: &mut Event| soon(doc, card::moved)}
            on:pointerleave={move |doc: &mut Document, _: &mut Event| soon(doc, move |n| card::out(n, id))}
            on:pointerdown={|doc: &mut Document, _: &mut Event| soon(doc, card::away)}>
            <button id={key.clone()} ref={&mut button} class="what" tabindex="-1" aria-current={here.then_some("page")}
                on:keydown={move |doc: &mut Document, ev: &mut Event| if ev.key == Some(Key::F(10)) && ev.mods.shift {
                    taken(ev);
                    let at = Under::Node(key.clone());
                    hand(doc, move |n| change::session(n, id, at));
                }}
                on:click={move |doc: &mut Document, ev: &mut Event| {
                    // Twice: another name.
                    let twice = own && ev.clicks == 2;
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
                    if let Some(it) = gone { <span class="far">{|doc: &mut Document, at| signs::gone(doc, at, it, false)}</span> }
                } else {
                if let Some(it) = picture { <span class="stands">{|doc: &mut Document, at| marks::picture(doc, at, it)}</span> }
                else if !settled { <span class="stands"><i:rests class="idle"/></span> }
                if lines == Lines::Three {
                    <span class="works-in">
                        <span class="grows fades">{project.unwrap_or_default()}</span>
                        if let Some(calls) = calls { <span class="comes-for">{calls}</span> }
                    </span>
                }
                <span class="first">
                    if naming { {|doc: &mut Document, at| change::field(doc, at, Named::Session(id), entry.name)} }
                    else {
                        <span ref={&mut whole} retain={if busy { stencil_ui::Retention::FRAGMENT } else { stencil_ui::Retention::NONE }} class="name grows fades" class:from-right={marks::from_right(entry.name)} class:parted={!ends.is_empty()}>if ends.is_empty() { {entry.name} } else { <span ref={&mut part} class="name-begins">{begins}</span><span class="name-ends">{ends}</span> }</span>
                        if !with.is_empty() { <i:{Icon::Users} class="shared-with"/> }
                        if lines == Lines::Two { {|doc: &mut Document, at| end(doc, at)} }
                        if lines == Lines::One && (counts || gone.is_some()) {
                            <span class="end">
                                if counts { {|doc: &mut Document, at| crew_signs(doc, at, &crew, gone.is_some())} }
                                if let Some(it) = gone { {|doc: &mut Document, at| signs::gone(doc, at, it, false)} }
                            </span>
                        }
                    }
                </span>
                if let Some(wants) = wants.filter(|_| lines == Lines::One) { <span class="works-in"><span class="wants grows fades">{wants}</span></span> }
                if lines == Lines::Two {
                    <span class="works-in">
                        if !alone { <span class="grows where-it-works">
                            if let Some(wants) = wants { <span class="wants fades">{wants}</span> }
                            else if let Some(name) = project { <span class="fades">{name}</span> }
                            if counts { <span class="how-many digits">
                                if trouble { {|doc: &mut Document, at| crate::count::bare(doc, at, &helpers)} }
                                else { {|doc: &mut Document, at| crew_signs(doc, at, &crew, gone.is_some())} }
                            </span> }
                        </span> }
                        {|doc: &mut Document, at| far(doc, at, alone)}
                    </span>
                }
                if lines == Lines::Three {
                    <span class="works-in at-foot">
                        {|doc: &mut Document, at| far(doc, at, true)}
                        <span class="grows"></span>
                        if counts { {|doc: &mut Document, at| crew_signs(doc, at, &crew, gone.is_some())} }
                        {|doc: &mut Document, at| end(doc, at)}
                    </span>
                }
                }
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
    // It ended while one looks at the list: its ring gives way to the sign. Nobody sees that of a row that comes with it.
    let was = doc.take_state::<Was>(row).map(|it| it.0);
    let turned = was
        .is_some_and(|(was, turned)| if was == light { turned } else { was == "busy" && !light.starts_with("read") });
    doc.toggle_class(row, "turned", turned);
    doc.set_state(row, Was((light, turned)));
    row
}
