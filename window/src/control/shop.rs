//! The page Connections, in a tab as Usage is: one list from top to bottom. What needs the person is first, and then what one has:
//! the agents in one line that leads to their page, and services and computers, one line each and each once. What one could add
//! is a page of its own, and so is one of them that is open: it stands in the place of the list, with the way back. Which rows there are and how each stands is
//! `nova_desk::connected`, and what a press does is `connected` and `connect`.

use nova_desk::adds::Step;
use nova_desk::connected::{Does, Row, checking, here};
use nova_desk::services::{KINDS, Service};
use nova_desk::{Added, Desk, words, works};
use stencil_ui::gfx::Vec2;
use stencil_ui::{Document, Event, Key, NodeId, ScrollBlock, ui};

use super::connected::{self, Line, Mark};
use super::{At, Page, What, came, carries, connect, links, roster, row, skill_table, skills, whole};
use crate::clock;
use crate::devices;
use crate::first::round;
use crate::float::Under;
use crate::glide::{self, Lines};
use crate::marks;
use crate::nova::Nova;
use crate::pages::{extensions, signed};
use crate::press::{Press, drawn, drawn_in, hand, item, press, soon};
use crate::signs;
use crate::signs::boxed::sign_of;
use crate::start::Icon;

/// So many logos at most in the one line of all agents.
const LOGOS: usize = 8;
/// So many at most that would help.
const HELPS: usize = 3;
/// On so many of the last fourteen days somebody was at a site, and then it is a reason. A single visit is none.
const OFTEN: u32 = 3;
/// What the page shows while none of its lines is open.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum Side {
    /// All that one has.
    #[default]
    Shop,
    /// All that one could add.
    Add,
    Skills,
    /// Where one is signed in, and the passwords that are kept.
    Sites,
    /// Each agent that one has, and those that one could add.
    Agents,
    Computers,
    /// By its key.
    Extension(String),
}

/// Another page of it stands there now. What the pointer was at is gone and never says that it left, so nothing is held for it.
pub fn turns(page: &mut Page) {
    (page.at_side, page.stands, page.under, page.left_at) = (false, None, false, page.at);
}

/// The page for agents leads back to where one came from, and that is the list or what one could add.
fn comes_from(page: &mut Page, to: &Side) {
    if *to == Side::Agents && page.side != Side::Agents {
        page.back = if page.side == Side::Add { Side::Add } else { Side::Shop };
    }
}

/// The page shows this from now on.
pub fn to(nova: &mut Nova, side: Side) {
    links(nova, |page, d| {
        page.plugs.stays = side == Side::Add && d.added == Some(Added::Asked);
        comes_from(page, &side);
        (page.at, page.open, page.side) = (None, None, side);
        turns(page);
    });
}

/// How far down one was on each page of it. One that is deeper begins at its top, and back one stands where one was.
#[derive(Default)]
pub struct Places {
    shown: Option<(Side, Option<At>)>,
    all: Vec<(Side, f32)>,
    /// Put there as soon as it is laid out.
    to: Option<f32>,
    /// What the keys are at in the row of an agent or under it, and the button of that row.
    keys: Option<(NodeId, String)>,
}

impl Places {
    /// Before the page is drawn anew.
    pub fn leaves(&mut self, doc: &mut Document, at: NodeId, page: &Page) {
        let deep = |(side, open): &(Side, Option<At>)| {
            // One comes to the agents also from what one could add.
            let side = match side {
                Side::Shop => 0,
                Side::Agents => 2,
                _ => 1,
            };
            side + usize::from(open.is_some())
        };
        // What unrolls under its row stays on its page.
        let now = (page.side.clone(), page.open.filter(|at| !is_agent(*at)));
        let tops = page.tops.take();
        // What is old of the plans is asked again, as the page for usage does it when it opens.
        if now.0 == Side::Agents && self.shown.as_ref().is_none_or(|was| was.0 != Side::Agents) {
            soon(doc, crate::usage::look);
        }
        let Some(was) = self.shown.replace(now.clone()).filter(|was| *was != now || tops) else { return };
        let Some(side) = drawn_in(doc, at, ".shop-side") else { return };
        if was.1.is_none() {
            self.all.retain(|it| it.0 != was.0);
            self.all.push((was.0.clone(), doc.node(side).scroll.y));
        }
        let back = !tops && deep(&now) < deep(&was);
        let stood = self.all.iter().find(|it| back && it.0 == now.0).map_or(0.0, |it| it.1);
        self.to = Some(stood);
    }

    /// Once it is laid out.
    pub fn lands(&mut self, doc: &mut Document, at: NodeId) {
        self.keeps_keys(doc);
        let Some(to) = self.to.take() else { return };
        if let Some(side) = drawn_in(doc, at, ".shop-side") {
            doc.set_scroll(side, 0.0, to);
        }
    }
}

impl Places {
    /// What one pressed by key under an agent can go with that press. Then its row has the keys.
    fn keeps_keys(&mut self, doc: &mut Document) {
        let Some(now) = doc.focused() else {
            if let Some((_, id)) = self.keys.take_if(|it| !doc.is_attached(it.0))
                && let Some(row) = doc.get_element_by_id(&id)
            {
                doc.focus(row);
            }
            return;
        };
        if self.keys.as_ref().is_some_and(|it| it.0 == now) {
            return;
        }
        let of = |what: &str, before: &str| {
            let it = doc.closest(now, what)?;
            Some(doc.attr(it, "id")?.text()?.strip_prefix(before)?.to_owned())
        };
        self.keys = of(".roster-part", "open-").or_else(|| of(".roster-row", "need-")).map(|id| (now, id));
    }
}

/// The table of the skills, from wherever one is.
pub fn skills(nova: &mut Nova) {
    super::open(nova, super::List::Connected);
    to(nova, Side::Skills);
}

fn goes(side: Side) -> Press {
    press(move |n| to(n, side.clone()))
}

/// One of the lines opens in the place of the list that it stands in, and the way back leads there.
fn opens(at: At) -> Press {
    press(move |n| shows(n, at))
}

/// It opens under its row on the page for agents.
fn is_agent(at: At) -> bool {
    matches!(at, At::Connected(row) if row.group() == AGENTS)
}

pub fn shows(nova: &mut Nova, at: At) {
    let side = match at {
        At::Skill(_) => Side::Skills,
        at if is_agent(at) => Side::Agents,
        _ => Side::Shop,
    };
    links(nova, |page, _| {
        comes_from(page, &side);
        (page.at, page.open, page.side, page.counts) = (Some(at), Some(at), side, true);
        turns(page);
    });
    // Whoever looks at a computer that is away wants it there.
    if matches!(at, At::Connected(Row::Computer(_))) {
        nova.retry_connections();
    }
}

/// The first page, from its top on: after a computer came in, and after the question that it brought.
pub fn from_top(nova: &mut Nova) {
    links(nova, |page, _| {
        (page.at, page.open, page.side) = (None, None, Side::Shop);
        turns(page);
        page.tops.set(true);
    });
}

/// Not one of them is on this computer.
fn no_agent(d: &Desk) -> bool {
    here(d).and_then(|at| d.agents_at(at)).is_some_and(|all| all.iter().all(|it| it.version.is_none()))
}

/// None is here and none works through another computer. Whatever one connects, nobody uses it before one is there, so the
/// page begins with those that one can get.
fn lacks_agents(d: &Desk, page: &Page) -> bool {
    let works = |row: &Row| {
        let it = page.connected.stands(d, *row);
        // While the other computer is on its way it counts already, or the page would change as soon as it is there.
        let there = it.away.is_none() && page.connected.place(d, *row).at == works::Where::There;
        row.group() == AGENTS && !it.bad && (there || !it.idle)
    };
    no_agent(d) && !page.connected.rows().iter().any(works)
}

/// An agent that is not on this computer is something to add, and so is a phone.
fn is_offer(d: &Desk, page: &Page, row: Row) -> bool {
    if row == Row::Offer {
        return true;
    }
    let it = page.connected.stands(d, row);
    let brings = matches!(it.does, Some((_, Does::Run(_) | Does::Page(_) | Does::Program(_) | Does::Back(_))));
    // The first one stays among the others while it comes.
    let comes = no_agent(d) && matches!(it.does, Some((_, Does::Terminal)));
    let there = page.connected.place(d, row).at == works::Where::There;
    it.idle && (brings || comes) && !there && matches!(row, Row::Agent(_) | Row::Theirs { .. })
}

/// Of this kind, those that the person has. What was just removed is gone, and one of a plugin is a part of that.
fn of(d: &Desk, page: &Page, group: usize) -> Vec<At> {
    let rows = page.connected.rows().iter().copied().filter(|row| row.group() == group);
    let rows = rows.filter(|row| connected::plugin_of(d, *row).is_none() && !is_offer(d, page, *row));
    let rows = rows.map(At::Connected).filter(|at| !page.removing(*at));
    let plugins = works::plugins(d).into_iter().filter(|_| group == 0).map(|it| At::Plugin(it.id));
    rows.chain(plugins).collect()
}

/// Something is wrong with it, or its sign-in is on its way and may wait for the person.
fn is_bad(d: &Desk, page: &Page, at: At) -> bool {
    match at {
        At::Connected(row) => row.group() < 2 && (page.connected.stands(d, row).bad || connected::goes(d, page, row)),
        At::Plugin(id) => works::plugins(d).iter().any(|it| it.id == id && connected::is_bad(d, page, it)),
        _ => false,
    }
}

/// What the first page had when the pointer came to it. As long as it is there no row comes or goes, so that a press never
/// lands on another one than it was meant for. What a row says changes at once.
pub struct Stood {
    all: Vec<At>,
    needs: Vec<At>,
    before: Vec<String>,
    over: bool,
    apart: bool,
    next: Vec<&'static Service>,
}

fn holds_now(nova: &Nova, page: &Page) -> Stood {
    let (d, over, apart) = (&nova.desk, carries::any(nova), skills::would_help(&nova.desk));
    let lacks = if round::of_all(nova) { vec![] } else { page.connected.lacks(d) };
    let before = [also(page, &lacks), whole::first(&lacks)].into_iter().flatten().filter(|_| lacks.len() > 1).collect();
    let all: Vec<_> = (0..KINDS_OF_ROWS).flat_map(|group| of(d, page, group)).collect();
    let next = next(d, page, HELPS - usize::from(apart));
    Stood { all, needs: page.needs.clone(), before, over, apart, next }
}

/// One that was not there at all is what somebody just connected, and they look for it here.
pub fn has_more(d: &Desk, page: &Page) -> bool {
    let new = |held: &Stood| {
        let mut all = (0..KINDS_OF_ROWS).flat_map(|group| of(d, page, group));
        // It may want them, or not work, only a moment after it came.
        let wants = |at: At| page.plugs.is_coming(d, at) && !held.needs.contains(&at) && is_bad(d, page, at);
        all.any(|at| !held.all.contains(&at) || wants(at))
    };
    page.stands.as_ref().is_some_and(new)
}

/// Before each picture.
pub fn holds(nova: &mut Nova) {
    let (is, was) = {
        let page = nova.see::<super::Links>().0.borrow();
        (
            page.seen && page.at_side && page.open.is_none() && matches!(page.side, Side::Shop | Side::Add),
            page.stands.is_some(),
        )
    };
    if is && !was {
        let held = holds_now(nova, &nova.see::<super::Links>().0.borrow());
        nova.see::<super::Links>().0.borrow_mut().stands = Some(held);
    } else if was && !is {
        links(nova, |page, _| page.stands = None);
    }
}

fn is_at(nova: &mut Nova, at: bool) {
    links(nova, |page, _| {
        page.at_side = at;
        if !at {
            page.stands = None;
        }
    });
}

/// Those that need the person. While somebody points at them none goes away under the pointer.
pub fn needs(d: &Desk, page: &Page) -> Vec<At> {
    let all: Vec<_> = [0, 1].into_iter().flat_map(|group| of(d, page, group)).collect();
    if let Some(held) = page.stands.as_ref().filter(|_| !page.rises.get()) {
        return held.needs.iter().copied().filter(|at| all.contains(at)).collect();
    }
    if page.connected.still && !page.rises.get() && !page.needs.is_empty() {
        return page.needs.iter().copied().filter(|at| all.contains(at)).collect();
    }
    all.into_iter().filter(|at| is_bad(d, page, *at)).collect()
}

/// What stands on the first page one by one. The agents have one line, which leads to their page.
const GROUPS: [(usize, &str); 2] = [(0, "Services"), (COMPUTERS, "Computers")];
const KINDS_OF_ROWS: usize = 3;
const AGENTS: usize = 1;
const COMPUTERS: usize = 2;

/// Everything the keys can go to, from top to bottom.
pub fn places(d: &Desk, page: &Page) -> Vec<At> {
    if page.side == Side::Skills {
        return page.skills.keys().map(At::Skill).collect();
    }
    if page.side == Side::Agents {
        let (have, free) = agents(d, page);
        return have.into_iter().chain(free).map(At::Connected).collect();
    }
    let mut all = page.needs.clone();
    all.extend(GROUPS.iter().flat_map(|it| rest(d, page, it.0)));
    all
}

/// Those of this kind that do not stand on top already: each of them stands there once.
fn rest(d: &Desk, page: &Page, group: usize) -> Vec<At> {
    of(d, page, group).into_iter().filter(|at| !page.needs.contains(at)).collect()
}

/// What is open is still there.
pub fn is_there(d: &Desk, page: &Page, at: At) -> bool {
    match at {
        At::Connected(row) => page.connected.rows().contains(&row) && !page.removing(at),
        At::Plugin(id) => works::plugins(d).iter().any(|it| it.id == id),
        At::Skill(key) => page.skills.has(key),
        _ => false,
    }
}

fn line_of(nova: &Nova, page: &Page, at: At) -> Option<Line> {
    match at {
        At::Connected(row) => Some(connected::line(nova, page, row)),
        At::Plugin(id) => {
            let it = works::plugins(&nova.desk).into_iter().find(|it| it.id == id)?;
            Some(connected::line_of_plugin(nova, page, &it))
        }
        _ => None,
    }
}

pub fn mark(doc: &mut Document, at: NodeId, it: &Mark) -> NodeId {
    match *it {
        Mark::Is(of, icon) => sign_of(doc, at, of, icon),
        Mark::Waits => signs::waits(doc, at),
        Mark::Away(made, silent) => signs::asleep(doc, at, made, silent),
    }
}

/// How it stands: since when it is silent, or what is wrong or unusual.
fn says(doc: &mut Document, at: NodeId, it: &Line) -> NodeId {
    if let Some(then) = it.silent {
        let node = ui!(retain doc, at => <span>{|doc: &mut Document, at| clock::tells(doc, at, then, |ms| connected::seen(&words::silent(ms)))}</span>);
        let had = it.had.clone();
        clock::names(doc, node, "title", then, move |ms| words::last_had(ms, &had));
        return node;
    }
    let words = if it.bad { &it.about } else { it.ends.first().unwrap_or(&it.about) };
    ui!(retain doc, at => <span>{words}</span>)
}

/// What the press beside it says already: then it is only the words under the pointer, and for who hears the page.
const SIGNS_IN: [&str; 2] = ["Not signed in", "Sign-in expired"];

/// One that needs the person, with its one press. What comes up hangs there. `alone`: nothing else needs them.
fn need(doc: &mut Document, at: NodeId, it: &Line, alone: bool) -> NodeId {
    let id = row::id_of(it.at);
    let does = format!("does-{id}");
    let open = it.bad || it.goes;
    let act = it.act.as_ref().filter(|_| open);
    let plain = act.is_some() && !it.goes && SIGNS_IN.contains(&&*it.about);
    ui!(retain doc, at =>
        <div id={format!("need-{id}")} class="shop-need" role="group" aria-label={it.heard()}>
            <i class="shop-sign">{|doc: &mut Document, at| mark(doc, at, &it.mark)}</i>
            <button id={id} class="shop-what" title={plain.then_some(it.about.as_str())} on:click={Press::clone(&opens(it.at))}><b class="fades">{&it.name}if !it.whose.is_empty() { <span class="shop-whose">{&it.whose}</span> }</b>
                if !plain { <span class:asks={it.signs} class:good={!open}>{if open { &it.about } else { "Connected" }}</span> }</button>
            if let Some((words, press)) = act { <button id={does} class="act" class:main={alone} data-does="does" on:click={Press::clone(press)}>{words}</button> }
        </div>
    )
}

fn line(doc: &mut Document, at: NodeId, page: &Page, it: &Line) -> NodeId {
    let says_it = it.silent.is_some() || it.bad || !it.ends.is_empty();
    let node = ui!(retain doc, at =>
        <button id={row::id_of(it.at)} class="shop-line" class:here={page.at == Some(it.at)} class:off={it.idle} class:comes={it.just} aria-label={it.heard()} on:click={Press::clone(&opens(it.at))}>
            <i class="shop-sign">{|doc: &mut Document, at| mark(doc, at, &it.mark)}</i><b class="fades">{&it.name}</b>
            if !it.whose.is_empty() { <span class="shop-whose fades">{&it.whose}</span> }
            if it.just { <span class="shop-end good">"Connected"<i:check/></span> }
            else if says_it { <span class="shop-end fades" class:asks={it.bad && it.signs} class:wrong={it.bad && !it.signs}>{|doc: &mut Document, at| says(doc, at, it)}</span> }
        </button>
    );
    it.hears(doc, node);
    node
}

/// What is told in numbers and has a page of its own: the skills, the websites.
fn many(
    doc: &mut Document,
    at: NodeId,
    side: Side,
    (id, name): (&'static str, &'static str),
    n: usize,
    out: usize,
) -> NodeId {
    ui!(retain doc, at =>
        <button id={id} class="shop-line" on:click={Press::clone(&goes(side.clone()))}>
            <i class="shop-sign"><i:{if side == Side::Skills { Icon::Skill } else { Icon::Globe }}/></i>
            <b class="fades">{name}</b>
            if out > 0 { <span class="shop-end digits asks">{format!("{out} signed out")}</span> }
            else if n > 0 { <span class="shop-end digits">{n.to_string()}</span> }
        </button>
    )
}

/// What one press for all signs in to as well, though it does not need the person: it works through another computer.
fn also(page: &Page, lacks: &[works::Lack]) -> Option<String> {
    let not_there = |it: &&works::Lack| !it.comes && !page.needs.contains(&At::Connected(it.row));
    let all: Vec<_> = lacks.iter().filter(not_there).map(|it| it.title.clone()).collect();
    (!all.is_empty()).then(|| format!("Also {}, on this computer", words::and(all)))
}

/// The one line of all agents: the logos of those that one has, and how many of them have something newer.
fn to_agents(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let d = &nova.desk;
    let (have, _) = agents(d, page);
    let logos: Vec<_> = have.iter().filter_map(|row| roster::logo(d, *row)).take(LOGOS).collect();
    let newer = have.iter().filter(|row| is_newer(d, **row)).count();
    let says = (newer > 0).then(|| words::many(newer, "update", "updates"));
    // It goes from those that need the person, and that is said where it went.
    let just = have.iter().map(|row| connected::line(nova, page, *row)).find(|it| it.just);
    ui!(retain doc, at =>
        <button id="to-agents" class="shop-line" aria-label={marks::listed(&["Agents", says.as_deref().unwrap_or_default()])} on:click={Press::clone(&goes(Side::Agents))}>
            <i class="shop-sign"><i:{Icon::Agents}/></i><b>"Agents"</b>
            <span class="shop-logos">for (key, it) in logos.iter().copied().enumerate(), key = key { <i:{it}/> }</span>
            if let Some(it) = &just { <span class="shop-end good">{format!("{} connected", it.name)}<i:check/></span> }
            else if let Some(says) = &says { <span class="shop-end digits">{says}</span> }
        </button>
    )
}

/// There is something newer for it, which one press brings.
fn is_newer(d: &Desk, row: Row) -> bool {
    !roster::updates(d, row).is_empty()
}

/// One press for all of them on all computers, once there are several.
fn update_all(d: &Desk) -> Vec<Act> {
    let all = d.updates();
    let does = press(|n| n.act(|d| d.updates().iter().for_each(|it| d.renew_everywhere(it))));
    (all.len() > 1).then(|| (AT_HEAD, "Update all".to_owned(), false, does as Press)).into_iter().collect()
}

/// Whether the page for agents asks if Nova may keep them up to date.
pub(super) fn asks_to_keep(d: &Desk, page: &Page) -> bool {
    d.asks_about_updates() && agents(d, page).0.iter().any(|row| is_newer(d, *row))
}

/// What one has: the way to the agents, services, computers. A kind of which there is none has no head.
fn yours(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let d = &nova.desk;
    let lines = |all: Vec<At>| all.into_iter().filter_map(|at| line_of(nova, page, at)).collect::<Vec<_>>();
    let groups = GROUPS.into_iter().map(|(n, name)| (n, name, lines(rest(d, page, n))));
    let removed = page.gone_of(|it| matches!(it, What::Server(_)));
    let (extended, sites) = (extensions::all(nova), signed::has_any(nova));
    // The first service is added from here. Later the one button over the list is enough.
    let first = of(d, page, 0).is_empty() && removed.is_empty();
    let has = |it: &(usize, &str, Vec<Line>)| match it.0 {
        0 => !it.2.is_empty() || !removed.is_empty() || !extended.is_empty() || sites || first,
        _ => !it.2.is_empty(),
    };
    let groups: Vec<_> = groups.filter(has).collect();
    // Without any the page begins with those that one can get.
    let agents = !lacks_agents(d, page);
    ui!(retain doc, at =>
        <div class="shop-yours" on:pointerenter={|doc: &mut Document, _: &mut Event| soon(doc, |n| connected::rests(n, true))} on:pointerleave={|doc: &mut Document, _: &mut Event| soon(doc, |n| connected::rests(n, false))}>
            if agents || page.skills.any() {
                <div class="shop-first-of" role="group" aria-label="Agents">
                    if agents { <div>{|doc: &mut Document, at| to_agents(doc, at, nova, page)}</div> }
                    if page.skills.any() { <div>{|doc: &mut Document, at| many(doc, at, Side::Skills, ("skills", "Skills"), page.skills.many(), 0)}</div> }
                </div>
            }
            for (n, name, all) in groups.iter(), key = *name {
                <div role="group" aria-label={*name}>
                    <h3 class="shop-head">{*name}</h3>
                    for it in all.iter(), key = row::id_of(it.at) { <div>{|doc: &mut Document, at| line(doc, at, page, it)}</div> }
                    if *n == 0 {
                        for it in removed.iter(), key = format!("gone-{}", it.id) { <div>{|doc: &mut Document, at| row::undo_just(doc, at, it)}</div> }
                        if sites { <div>{|doc: &mut Document, at| many(doc, at, Side::Sites, ("websites", "Websites"), signed::sites(nova).len(), signed::out(nova))}</div> }
                        for it in extended.iter(), key = it.key.clone() {
                            <div><button id={format!("extension-{}", it.key)} class="shop-line" class:off={!it.on} on:click={Press::clone(&goes(Side::Extension(it.key.clone())))}>
                                <i class="shop-sign">{|doc: &mut Document, at| extensions::mark(doc, at, nova, &it.key)}</i><b class="fades">{&it.name}</b>if !it.on { <span class="shop-end">"Off"</span> }
                            </button></div>
                        }
                        if first { <button id="add-service" class="shop-line" on:click={press(connect::begin)}><i class="shop-sign"><i:plus/></i><b class="fades">"Add a service"</b></button> }
                    }
                    if *n == COMPUTERS {
                        <button id="add-computer" class="shop-line" on:click={press(devices::adds)}><i class="shop-sign"><i:plus/></i><b class="fades">"Add a computer"</b></button>
                    }
                </div>
            }
        </div>
    )
}

/// One that could be added: its sign, its name and what it is for.
fn offer(doc: &mut Document, at: NodeId, id: &str, sign: Icon, words: (&str, &str), does: Press) -> NodeId {
    let (name, what) = words;
    ui!(retain doc, at =>
        <button id={id} class="shop-one" on:click={Press::clone(&does)}>
            <i class="shop-sign"><i:{sign}/></i><span class="shop-what"><b>{name}</b>if !what.is_empty() { <span>{what}</span> }</span>
        </button>
    )
}

/// By the name that people say.
fn short(name: &str) -> &str {
    name.strip_suffix(" Password Manager").unwrap_or(name)
}

type Else = (&'static str, Icon, &'static str, fn(&mut Nova));

/// What no list has.
fn others(nova: &Nova, page: &Page) -> Vec<Else> {
    let mut all: Vec<Else> = vec![
        ("add-skills", Icon::Skill, "Skill", connect::plugin_folder),
        ("add-mailbox", Icon::Inbox, "Email account", |n| connected::show(n, Step::Mailbox)),
        ("add-agent", Icon::Agents, "Agent", |n| to(n, Side::Agents)),
        ("add-meetings", Icon::Mic, "Meetings folder", came::adds_meetings),
        ("setup-here", Icon::Globe, "Import from a browser", crate::pages::setup),
    ];
    if cfg!(target_os = "macos") && !came::has(nova, "messages") {
        all.insert(4, ("add-messages", Icon::MessageSquare, "Messages on this Mac", came::adds_messages));
    }
    // With all of them here there is none to add, and without any the page begins with those that one could get.
    if !adds_agents(&nova.desk, page) {
        all.retain(|it| it.0 != "add-agent");
    }
    if extensions::runs(nova) {
        all.push(("extension-file", Icon::Puzzle, "Extension file", extensions::chooses));
    }
    all
}

/// What would help somebody by where they really are, the most of it first. It is asked when one comes to the page.
pub fn helps(nova: &Nova) -> Vec<&'static Service> {
    let free = nova_desk::services::all().filter(|it| it.gets().is_some() && !nova.desk.needs_it_not(it.key));
    let days = |it: &Service| crate::pages::days_at(nova, |address| it.has_page(address));
    let mut all: Vec<_> = free.map(|it| (days(it), it)).filter(|it| it.0 >= OFTEN).collect();
    all.sort_by_key(|it| std::cmp::Reverse(it.0));
    all.into_iter().map(|it| it.1).collect()
}

/// What of it is still so.
fn next(d: &Desk, page: &Page, many: usize) -> Vec<&'static Service> {
    let has = |it: &&Service| !connect::has(d, it) && !d.needs_it_not(it.key);
    page.next.iter().copied().filter(has).take(many).collect()
}

/// One that would help, in the form of all others. What one gets by it is under the pointer.
fn help(doc: &mut Document, at: NodeId, d: &Desk, it: &'static Service) -> NodeId {
    let not = move |n: &mut Nova| links(n, |_, d| d.needs_not(it.key));
    // It goes as soon as the pointer has left.
    let over = if connect::has(d, it) {
        Some("Connected")
    } else {
        d.needs_it_not(it.key).then_some("Won't be suggested again")
    };
    ui!(retain doc, at =>
        <div class="shop-need" role="group" aria-label={it.name}>
            <i class="shop-sign"><i:{connect::mark(it)}/></i>
            <span class="shop-what" title={it.gets().unwrap_or_default()}><b class="fades">{it.name}</b></span>
            if let Some(over) = over { <span class="shop-end">{over}</span> } else {
            <button id={format!("next-{}", it.key)} class="act" aria-label={format!("Connect {}", it.name)} on:click={press(move |n| connect::one(n, it))}>"Connect"</button>
            <button id={format!("next-not-{}", it.key)} class="icon small" title="Not now" aria-label={format!("Not now: {}", it.name)} on:click={press(not)}><i:x/></button>
            }
        </div>
    )
}

/// The first page: what needs the person, and all that they have.
fn shop(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let d = &nova.desk;
    let needs: Vec<_> = page.needs.iter().filter_map(|at| line_of(nova, page, *at)).collect();
    let goes = round::of_all(nova);
    let every = !goes && page.connected.lacks(d).len() > 1;
    let now = page.stands.is_none().then(|| holds_now(nova, page));
    let Some(held) = page.stands.as_ref().or(now.as_ref()) else { return at };
    let (before, over) = (&held.before, held.over && carries::any(nova));
    let (apart, next) = (held.apart, &held.next);
    let dots = connected::could_check(d, page) || page.connected.found();
    ui!(retain doc, at =>
        <div class="shop-in" on:pointerenter={|doc: &mut Document, _: &mut Event| soon(doc, |n| is_at(n, true))} on:pointerleave={|doc: &mut Document, _: &mut Event| soon(doc, |n| is_at(n, false))}>
            <div class="shop-top"><h2>"Connections"</h2>
                <button id="shop-add" class="act" on:click={press(connect::begin)}><i:plus/>"Add"</button>
                if dots { <button id="shop-dots" class="icon" aria-haspopup="menu" aria-busy={checking(d).to_string()} title="More" aria-label="More" on:click={press(more)}><i:more-horizontal/></button> }
            </div>
            if lacks_agents(d, page) {
                <section class="shop-agents" aria-label="Agents">
                    <h3 class="shop-head">"No agents installed yet"</h3>
                    {|doc: &mut Document, at| offers(doc, at, nova, page)}
                </section>
            }
            if !needs.is_empty() || goes {
                <section class="shop-needs" aria-label="Needs you" on:pointerenter={|doc: &mut Document, _: &mut Event| soon(doc, |n| connected::rests(n, true))} on:pointerleave={|doc: &mut Document, _: &mut Event| soon(doc, |n| connected::rests(n, false))}>
                    <div class="shop-needs-head"><h3>{if needs.is_empty() { "Signing in" } else { "Needs you" }}</h3>if every { <button id="sign-in-all" class="act main" on:click={press(round::all)}>"Sign in to all"</button> }</div>
                    for words in before.iter(), key = words.clone() { <p class="shop-first">{words}</p> }
                    if goes { <div>{|doc: &mut Document, at| round::draw(doc, at, nova)}</div> }
                    for it in needs.iter(), key = row::id_of(it.at) { <div>{|doc: &mut Document, at| need(doc, at, it, needs.len() == 1 && !goes && !every)}</div> }
                </section>
            }
            if over { <section aria-label="Next"><div class="shop-over">{|doc: &mut Document, at| carries::over(doc, at, nova)}</div></section> }
            {|doc: &mut Document, at| yours(doc, at, nova, page)}
            if apart || !next.is_empty() {
                <section class="shop-next" aria-label="Suggested">
                    <h3 class="shop-head">"Suggested"</h3>
                    if apart { <div>{|doc: &mut Document, at| skills::next(doc, at, d)}</div> }
                    for it in next.iter().copied(), key = it.key { <div>{|doc: &mut Document, at| help(doc, at, d, it)}</div> }
                </section>
            }
        </div>
    )
}

/// All that one could add: the field, and every one of them by what it is for.
fn adds(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let d = &nova.desk;
    // While one types, what fits stands under the field.
    let quiet = page.plugs.words.trim().is_empty();
    let all = connect::free(d, "");
    let kinds: Vec<_> = KINDS
        .into_iter()
        .map(Some)
        .chain([None])
        .map(|kind| {
            (kind.unwrap_or("Services"), all.iter().copied().filter(|it| it.kind() == kind).collect::<Vec<_>>())
        })
        .filter(|it| !it.1.is_empty())
        .collect();
    let pages = extensions::offered(nova);
    ui!(retain doc, at =>
        <div class="shop-adds">
            <div class="shop-field">{|doc: &mut Document, at| connect::draw(doc, at, nova, page, None)}</div>
            if quiet {
                for (kind, all) in kinds.iter(), key = *kind {
                    <div>
                        <h3>{*kind}</h3>
                        <div class="shop-grid" role="group" aria-label={*kind}>
                            for it in all.iter().copied(), key = it.key {
                                <div>{|doc: &mut Document, at| offer(doc, at, &format!("connect-{}", it.key), connect::mark(it), (it.name, it.what), press(move |n| connect::one(n, it)))}</div>
                            }
                        </div>
                    </div>
                }
                if !pages.is_empty() {
                    <h3>"Browser extensions"</h3>
                    <div class="shop-grid" role="group" aria-label="Browser extensions">
                        for (name, what, comes) in pages.iter().copied(), key = name {
                            <div>{|doc: &mut Document, at| offer(doc, at, &format!("add-{}", name.to_lowercase().replace(' ', "-")), Icon::Puzzle, (short(name), if comes { "On its way" } else { what }), press(move |n| extensions::asks(n, name)))}</div>
                        }
                    </div>
                }
                <h3>"Other"</h3>
                <div class="shop-grid" role="group" aria-label="Other">
                    for (id, sign, name, does) in others(nova, page), key = id {
                        <div>{|doc: &mut Document, at| offer(doc, at, id, sign, (name, ""), press(does))}</div>
                    }
                </div>
            }
        </div>
    )
}

/// What one can press at the head of what is open: which it is, its words, and whether it is the one that mends it.
type Act = (&'static str, String, bool, Press);
/// This one stands beside the name of the page, where nothing moves when it comes or goes.
const AT_HEAD: &str = "update";

/// The way back, where one looks for it: before the name.
pub fn back(doc: &mut Document, at: NodeId) -> NodeId {
    ui!(retain doc, at => <button id="shop-shut" class="icon" title="Back, Escape" aria-label="Back" on:click={press(leaves)}><i:arrow-left/></button>)
}

/// One of them in the place of the list: the way back, its sign, its name and what it is, and under that all that one can do
/// about it.
fn opened(
    doc: &mut Document,
    at: NodeId,
    sign: impl Fn(&mut Document, NodeId) -> NodeId,
    (id, name, heard, what): (&str, &str, &str, &str),
    acts: &[Act],
    more: impl Fn(&mut Document, NodeId) -> NodeId,
) -> NodeId {
    let (head, acts): (Vec<_>, Vec<_>) = acts.iter().partition(|it| it.0 == AT_HEAD);
    ui!(retain doc, at =>
        <div id={format!("open-{id}")} class="shop-in shop-open" role="group" aria-label={heard} on:pointerenter={|doc: &mut Document, _: &mut Event| soon(doc, |n| is_at(n, true))} on:pointerleave={|doc: &mut Document, _: &mut Event| soon(doc, |n| is_at(n, false))}>
            <div class="shop-of">{|doc: &mut Document, at| back(doc, at)}<i class="shop-sign">{|doc: &mut Document, at| sign(doc, at)}</i><h2 class="fades">{name}</h2>for (which, words, _, does) in head.iter(), key = *which { <button id={format!("{which}-{id}")} class="act" data-does={*which} on:click={Press::clone(does)}>{words}</button> }</div>
            if !what.is_empty() || !acts.is_empty() {
                <div class="shop-is"><p>{what}</p>for (which, words, white, does) in acts.iter(), key = *which { <button id={format!("{which}-{id}")} class="act" class:main={*white} data-does={*which} on:click={Press::clone(does)}>{words}</button> }</div>
            }
            <div class="shop-more">{|doc: &mut Document, at| more(doc, at)}</div>
        </div>
    )
}

/// The way back leaves the page for agents also while one of them is open there.
fn leaves(nova: &mut Nova) {
    links(nova, |page, _| page.open = page.open.filter(|at| !is_agent(*at)));
    shuts(nova);
}

/// Back to where it was opened from.
pub fn shuts(nova: &mut Nova) {
    // The digits for another computer are good only while one looks at them.
    let pairs = {
        let page = nova.see::<super::Links>().0.borrow();
        page.open.is_none() && page.side == Side::Computers
    };
    if pairs && !devices::rests(nova) {
        devices::step(nova, devices::Step::No);
    }
    links(nova, |page, _| {
        if page.open.take().is_none() {
            let back = std::mem::take(&mut page.back);
            page.side = if page.side == Side::Agents { back } else { Side::Shop };
        }
        turns(page);
    });
    // The list begins at its top again, and one was further down.
    nova.later(|doc, _| {
        if let Some(it) = drawn(doc, ".shop .here") {
            doc.scroll_into_view(it, ScrollBlock::Nearest);
        }
    });
    skill_table::sees(nova);
}

/// The table of the skills is what one looks at.
fn in_table(page: &Page) -> bool {
    page.open.is_none() && page.side == Side::Skills
}

fn one(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, it: &Line) -> NodeId {
    let d = &nova.desk;
    let what = if let At::Connected(row) = it.at { connected::known(d, row).map_or("", |it| it.what) } else { "" };
    // Of a service that works all of that stands below, one by one.
    let said = |about: &str| about.contains(" for all agents") || about == "Available to your agents";
    let good = matches!(it.at, At::Connected(Row::Server(_))) && !it.bad && said(&it.about);
    let what = if it.whose.is_empty() { what } else { &it.whose };
    let mut says: Vec<&str> = vec![what, if good { "" } else { &it.about }];
    says.extend(it.ends.iter().filter(|_| !good).map(|it| &**it).filter(|end| *end != it.about));
    let says = says.into_iter().filter(|it| !it.is_empty()).collect::<Vec<_>>().join(". ");
    let id = row::id_of(it.at);
    let act = |which, white, (words, does): &(String, Press)| (which, words.clone(), white, Press::clone(does));
    let also = it.also.as_ref().map(|it| act("also", false, it));
    let acts: Vec<_> = also.into_iter().chain(it.act.as_ref().map(|one| act("does", it.bad, one))).collect();
    opened(
        doc,
        at,
        |doc, at| mark(doc, at, &it.mark),
        (&id, &it.name, &it.heard(), &says),
        &acts,
        |doc, at| match it.at {
            At::Connected(row) => connected::more(doc, at, nova, page, row, &page.connected.stands(d, row)),
            At::Plugin(id) => match works::plugins(d).iter().find(|it| it.id == id) {
                Some(it) => connected::of_plugin(doc, at, nova, page, it),
                None => at,
            },
            _ => at,
        },
    )
}

fn of_skill(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, it: &skills::One) -> NodeId {
    let skill = it.skill();
    let id = skills::id_of(it.key());
    opened(
        doc,
        at,
        |doc, at| ui!(retain doc, at => <i:{Icon::Skill}/>),
        (&id, &skill.name, &skill.name, &skill.description),
        &[],
        |doc, at| skill_table::opened(doc, at, &nova.desk, page, it),
    )
}

/// Whether any agent is still to be had.
pub fn adds_agents(d: &Desk, page: &Page) -> bool {
    // Those that nobody asked for are among the rows only once one looks at all of them.
    let more = || here(d).and_then(|at| d.agents_at(at)).is_some_and(|all| all.iter().any(|it| it.version.is_none()));
    let offers = page.connected.rows().iter().any(|row| row.group() == AGENTS && is_offer(d, page, *row));
    !lacks_agents(d, page) && (offers || !page.connected.every && more())
}

/// Agents that are not here, each with the press that brings it.
fn offers(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let d = &nova.desk;
    let rows = page.connected.rows().iter().copied().filter(|row| row.group() == AGENTS && is_offer(d, page, *row));
    let all: Vec<_> = rows.map(|row| connected::line(nova, page, row)).collect();
    ui!(retain doc, at =>
        <div>
            for it in all.iter(), key = row::id_of(it.at) {
                <div id={row::id_of(it.at)} class="shop-need shop-way" role="group" aria-label={it.heard()}>
                    <i class="shop-sign">{|doc: &mut Document, at| mark(doc, at, &it.mark)}</i>
                    <button class="shop-what" on:click={{ let at = it.at; opens(at) }}><b class="fades">{&it.name}</b><span class="fades">{&it.about}</span></button>
                    if let Some((words, does)) = &it.act { <button id={format!("does-{}", row::id_of(it.at))} class="act" data-does="does" on:click={Press::clone(does)}>{words}</button> }
                </div>
            }
        </div>
    )
}

/// Those that the person has, and those that one could bring here. They stand in the same order always, or a row would go up
/// as soon as it needs somebody.
pub(super) fn agents(d: &Desk, page: &Page) -> (Vec<Row>, Vec<Row>) {
    let rows = page.connected.rows().iter().copied().filter(|row| row.group() == AGENTS);
    let mut all: Vec<_> = rows.filter(|row| !page.removing(At::Connected(*row))).collect();
    all.sort_by_key(|row| match *row {
        Row::Agent(at) => (0, at),
        Row::Theirs { computer, at } => (1 + computer, at),
        _ => (usize::MAX, 0),
    });
    all.into_iter().partition(|row| !is_offer(d, page, *row))
}

/// Another computer, or a phone: a link from here at once, and quietly the field for one that the other shows.
fn computers(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let phone = page.connected.rows().contains(&Row::Offer).then(|| connected::line(nova, page, Row::Offer));
    let phone = phone.and_then(|it| it.act);
    let (rests, came) = (devices::rests(nova), devices::came(nova));
    ui!(retain doc, at =>
        <div class="shop-computers">
            {|doc: &mut Document, at| devices::draw(doc, at, nova)}
            if rests || came || devices::is_shown(nova) {
                <div class="centre-ways shop-others">
                    if rests || came { <button id="add-device" class="act" class:bare={came} class:need-quiet={came} on:click={press(|n| devices::offer(n, None))}>{if came { "Add another one" } else { "Show a new link" }}</button> }
                    if let Some(link) = devices::link_aside(nova) { <button id="device-link" class="act bare need-quiet" on:click={press(move |n| devices::copies(n, link.clone()))}>"Copy the link"</button> }
                    if !came { <button id="join" class="act bare need-quiet" on:click={press(devices::join)}>"I have a code"</button> }
                    if let Some((words, does)) = phone.as_ref().filter(|_| !came) { <span id="no-phone"><button id="does-no-phone" data-does="does" class="act bare need-quiet" on:click={Press::clone(does)}>{words}</button></span> }
                </div>
            }
        </div>
    )
}

fn side(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let icon = |icon: Icon| move |doc: &mut Document, at: NodeId| ui!(retain doc, at => <i:{icon}/>);
    match &page.side {
        Side::Shop => shop(doc, at, nova, page),
        Side::Add => opened(doc, at, |_, at| at, ("add", "Add", "Add", ""), &[], |doc, at| adds(doc, at, nova, page)),
        Side::Skills => skill_table::draw(doc, at, nova, page),
        Side::Sites => opened(doc, at, icon(Icon::Globe), ("websites", "Websites", "Websites", ""), &[], |doc, at| {
            signed::rows(doc, at, nova)
        }),
        Side::Agents => opened(
            doc,
            at,
            icon(Icon::Agents),
            ("agents", "Agents", "Agents", ""),
            &update_all(&nova.desk),
            |doc, at| roster::draw(doc, at, nova, page),
        ),
        Side::Computers => opened(
            doc,
            at,
            icon(marks::computer(Default::default())),
            ("computers", "Add a computer", "Add a computer", ""),
            &[],
            |doc, at| computers(doc, at, nova, page),
        ),
        Side::Extension(key) => match extensions::all(nova).iter().find(|it| it.key == *key) {
            Some(it) => opened(
                doc,
                at,
                |doc, at| extensions::mark(doc, at, nova, key),
                ("extension", &it.name, &it.name, if it.on { "" } else { "Off" }),
                &[],
                |doc, at| extensions::more(doc, at, it),
            ),
            // It was removed here.
            None => shop(doc, at, nova, page),
        },
    }
}

/// A key that nothing in the page took, while it has the keyboard or nothing has it.
pub fn key(doc: &mut Document, ev: &mut Event, held: bool) -> bool {
    let Some(page) = drawn(doc, ".shop") else { return false };
    let focused = doc.focused();
    let writes = focused.is_some_and(|it| doc.matches(it, "textarea, input"));
    let elsewhere = focused.is_some_and(|it| doc.closest(it, ".shop") != Some(page));
    if doc.top_layer().is_some() || writes || elsewhere || ev.mods.primary || ev.mods.secondary || ev.mods.alt {
        return false;
    }
    // Beside another page nobody has the keyboard only while this one is in front.
    if focused.is_none() && doc.closest(page, ".pane").is_some_and(|it| !doc.has_class(it, "on")) {
        return false;
    }
    let is = match ev.key {
        // It is for the button that has the ring.
        Some(Key::Enter) if focused.is_some_and(|it| it != page) => return false,
        Some(it @ (Key::Enter | Key::Up | Key::Down)) => it,
        Some(Key::Escape) if doc.query_all(".shop-open").is_ok_and(|all| !all.is_empty()) => Key::Escape,
        Some(Key::Char(c)) if "jkxzu/".contains(c.to_ascii_lowercase()) => Key::Char(c.to_ascii_lowercase()),
        _ => return false,
    };
    ev.prevent();
    if !held || matches!(is, Key::Up | Key::Down | Key::Char('j' | 'k')) {
        hand(doc, move |n| pressed(n, is));
    }
    true
}

fn pressed(nova: &mut Nova, key: Key) {
    let (table, chooses) = {
        let page = nova.see::<super::Links>().0.borrow();
        (in_table(&page), in_table(&page) && !page.skills.taken.is_empty())
    };
    let by = match key {
        Key::Down | Key::Char('j') => 1,
        Key::Up | Key::Char('k') => -1,
        Key::Enter => {
            let at = nova.see::<super::Links>().0.borrow().at;
            return at.into_iter().for_each(|at| shows(nova, at));
        }
        // What is chosen goes first.
        Key::Escape if chooses => return links(nova, |page, _| page.skills.taken.clear()),
        Key::Escape => return shuts(nova),
        Key::Char('/') if table => return nova.focus_on(skill_table::FIND, None),
        Key::Char('/') => return connect::begin(nova),
        Key::Char('x') => {
            return links(nova, |page, _| {
                if let Some(At::Skill(key)) = page.at.filter(|_| table) {
                    page.skills.takes(key);
                }
            });
        }
        _ => {
            return links(nova, |page, d| match page.gone.last().map(|it| it.id) {
                Some(id) => page.undo(d, id),
                None => page.skills.brings_last(d, page.open),
            });
        }
    };
    if table {
        return skill_table::goes(nova, by);
    }
    links(nova, |page, d| {
        let all = places(d, page);
        let now = page.at.and_then(|at| all.iter().position(|it| *it == at));
        let to = now.map_or(0, |now| now.saturating_add_signed(by).min(all.len().saturating_sub(1)));
        page.at = all.get(to).copied().or(page.at);
    });
    nova.later(|doc, _| {
        if let Some(it) = drawn(doc, ".shop .here") {
            doc.scroll_into_view(it, ScrollBlock::Nearest);
        }
    });
}

/// What is there for all of them, behind three dots.
fn more(nova: &mut Nova) {
    let (could, found, lacks) = {
        let page = nova.see::<super::Links>().0.borrow();
        let found = page.connected.found() && !checking(&nova.desk);
        (
            connected::could_check(&nova.desk, &page),
            found,
            page.needs.is_empty() && !page.connected.lacks(&nova.desk).is_empty(),
        )
    };
    let mut all = vec![];
    // Nothing needs the person, as all of it works through another computer.
    if lacks && !round::of_all(nova) {
        all.push(item(Icon::Check, "Sign in to all here too", round::all));
    }
    if could {
        all.push(item(Icon::RefreshCw, "Check all", connected::checks));
    }
    if found {
        all.push(item(Icon::Copy, "Copy results", connected::copies));
    }
    nova.menu(Under::Node("shop-dots".into()), "More", all);
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) {
    let skill = if let Some(At::Skill(key)) = page.open { page.skills.one(key) } else { None };
    let open = page.open.filter(|at| !is_agent(*at)).and_then(|at| line_of(nova, page, at));
    let key = open.as_ref().map_or_else(|| format!("{:?}", page.side), |it| row::id_of(it.at));
    let key = skill.map_or(key, |it| skills::id_of(it.key()));
    let chooses = in_table(page) && !page.skills.taken.is_empty();
    ui!(retain doc, at =>
        <div class="shop" tabindex="-1" role="region" aria-label="Connections">
            <div class="shop-side scrolls soft-end">
                for one_of in [&open], key = key.clone() {
                    <div>{|doc: &mut Document, at| match (one_of, skill) {
                        (Some(it), _) => one(doc, at, nova, page, it),
                        (None, Some(it)) => of_skill(doc, at, nova, page, it),
                        _ => side(doc, at, nova, page),
                    }}</div>
                }
            </div>
            <div class="shop-bar">if chooses { <div>{|doc: &mut Document, at| skill_table::taken(doc, at, page)}</div> }</div>
        </div>
    );
}

/// So long the line that somebody just signed in to is on its way up.
const RISES: f64 = 250.0;

/// Where each line and each head of the first page stands on the screen, by its name.
pub fn stand(doc: &mut Document) -> Lines {
    let all = doc.query_all(".shop-side :is(.shop-need:not(.shop-way), .shop-line, h2, h3)").unwrap_or_default();
    let mut lines: Lines = vec![];
    for it in all {
        let name = doc.query_all_in(it, "b").ok().and_then(|it| it.first().copied()).unwrap_or(it);
        lines.push((doc.text_content(name), it, doc.rect(it).raw().y));
    }
    // Two of one name are not told apart here, so they go nowhere.
    let twice = |name: &String| lines.iter().filter(|it| it.0 == *name).count() > 1;
    let names: Vec<_> = lines.iter().map(|it| it.0.clone()).filter(|it| twice(it)).collect();
    lines.retain(|it| !names.contains(&it.0));
    lines
}

/// What somebody signed in to goes to its place from where it stood, and what is between makes room for it as fast.
pub fn rises(doc: &mut Document, was: &Lines) {
    if doc.reduced_motion || was.is_empty() {
        return;
    }
    let now = stand(doc);
    glide::passes(doc, was, &now);
    for (name, node, y) in &now {
        let stood = was.iter().find(|it| it.0 == *name).map(|it| it.2 - y).filter(|by| by.abs() > 1.0);
        if let Some(by) = stood {
            glide::goes(doc, *node, Vec2::new(0.0, by), RISES);
        }
    }
}
