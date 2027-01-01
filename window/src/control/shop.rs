//! The page Connections, in a tab as Usage is: at the left what one has, one line each and what needs the person on top, and at
//! the right what one could add. One of them pressed opens at the right, in the place of the shop. Which rows there are and how
//! each stands is `nova_desk::connected`, and what a press does is `connected` and `connect`.

use nova_desk::adds::Step;
use nova_desk::connected::{Does, Row, checking, here};
use nova_desk::services::Service;
use nova_desk::{Desk, words, works};
use stencil_ui::gfx::Vec2;
use stencil_ui::{Document, Event, Key, NodeId, ScrollBlock, ui};

use super::connected::{self, Line, Mark};
use super::{At, Page, What, came, carries, connect, links, row, skill_table, skills, whole};
use crate::clock;
use crate::devices;
use crate::first::round;
use crate::float::Under;
use crate::glide::{self, Lines};
use crate::marks;
use crate::nova::Nova;
use crate::pages::{extensions, signed};
use crate::press::{Press, drawn, hand, item, press, soon};
use crate::signs;
use crate::signs::boxed::sign_of;
use crate::start::Icon;

/// So many stand there until one wants them all: three rows of three.
const FEW: usize = 6;
/// So many rows of the directory at most before one asks for all of it, and so much at most that would help.
const ROWS: usize = 4;
const HELPS: usize = 3;
/// On so many of the last fourteen days somebody was at a site, and then it is a reason. A single visit is none.
const OFTEN: u32 = 3;
/// Asked once, of the first agent that has something newer.
const KEEPS: &str = "Update agents automatically?";

/// What stands beside what one has, while none of that is open.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub enum Side {
    #[default]
    Shop,
    Skills,
    /// Where one is signed in, and the passwords that are kept.
    Sites,
    /// Those that are not here.
    Agents,
    Computers,
    /// By its key.
    Extension(String),
}

/// This stands at the right from now on.
pub fn to(nova: &mut Nova, side: Side) {
    links(nova, |page, _| {
        page.connected.every |= side == Side::Agents;
        (page.at, page.open, page.side) = (None, None, side);
        (page.plugs.lists, page.plugs.every) = (false, false);
    });
}

/// The table of the skills, from wherever one is.
pub fn skills(nova: &mut Nova) {
    super::open(nova, super::List::Connected);
    to(nova, Side::Skills);
}

fn goes(side: Side) -> Press {
    press(move |n| to(n, side.clone()))
}

/// One of those at the left opens in the place of the shop.
fn opens(at: At) -> Press {
    press(move |n| shows(n, at))
}

pub fn shows(nova: &mut Nova, at: At) {
    let side = if matches!(at, At::Skill(_)) { Side::Skills } else { Side::Shop };
    links(nova, |page, _| (page.at, page.open, page.side, page.counts) = (Some(at), Some(at), side, true));
    // Whoever looks at a computer that is away wants it there.
    if matches!(at, At::Connected(Row::Computer(_))) {
        nova.retry_connections();
    }
}

/// The first page, from its top on: after a computer came in, and after the question that it brought.
pub fn from_top(nova: &mut Nova) {
    links(nova, |page, _| (page.at, page.open, page.plugs.lists, page.side) = (None, None, false, Side::Shop));
    nova.later(|doc, _| {
        if let Some(it) = drawn(doc, ".shop-side .shop-in") {
            doc.scroll_into_view(it, ScrollBlock::Start);
        }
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
    well: Vec<At>,
    over: bool,
    apart: bool,
    next: Vec<&'static Service>,
}

fn holds_now(nova: &Nova, page: &Page) -> Stood {
    let (d, over, apart) = (&nova.desk, carries::any(nova), skills::would_help(&nova.desk));
    let lacks = if round::of_all(nova) { vec![] } else { page.connected.lacks(d) };
    let before = [also(page, &lacks), whole::first(&lacks)].into_iter().flatten().filter(|_| lacks.len() > 1).collect();
    let all: Vec<_> = (0..GROUPS.len()).flat_map(|group| of(d, page, group)).collect();
    let lines = all.iter().filter_map(|at| line_of(nova, page, *at));
    let well = lines.filter(|it| is_well(page, it)).map(|it| it.at).collect();
    let next = next(d, page, HELPS - usize::from(over) - usize::from(apart));
    Stood { all, needs: page.needs.clone(), before, well, over, apart, next }
}

/// One that was not there at all is what somebody just connected, and they look for it here.
pub fn has_more(d: &Desk, page: &Page) -> bool {
    let new = |held: &Stood| {
        let mut all = (0..GROUPS.len()).flat_map(|group| of(d, page, group));
        // It may want them, or not work, only a moment after it came.
        let wants = |at: At| page.plugs.is_coming(at) && !held.needs.contains(&at) && is_bad(d, page, at);
        all.any(|at| !held.all.contains(&at) || wants(at))
    };
    page.stands.as_ref().is_some_and(new)
}

/// Before each picture.
pub fn holds(nova: &mut Nova) {
    let (is, was) = {
        let page = nova.see::<super::Links>().0.borrow();
        (page.seen && page.at_side && page.open.is_none() && page.side == Side::Shop, page.stands.is_some())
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

const GROUPS: [&str; 3] = ["Services", "Agents", "Computers"];
const AGENTS: usize = 1;
const COMPUTERS: usize = 2;

/// Everything the keys can go to, from top to bottom.
pub fn places(d: &Desk, page: &Page) -> Vec<At> {
    // Beside what one has, or in the table of the skills.
    if page.side == Side::Skills {
        return page.skills.keys().map(At::Skill).collect();
    }
    (0..GROUPS.len()).flat_map(|group| of(d, page, group)).collect()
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
        return ui!(retain doc, at => <span>{|doc: &mut Document, at| clock::tells(doc, at, then, |ms| connected::seen(&words::silent(ms)))}</span>);
    }
    let words = if it.bad { &it.about } else { it.ends.first().unwrap_or(&it.about) };
    ui!(retain doc, at => <span>{words}</span>)
}

/// One that needs the person, with its one press. What comes up hangs there.
fn need(doc: &mut Document, at: NodeId, it: &Line) -> NodeId {
    let id = row::id_of(it.at);
    let does = format!("does-{id}");
    let open = it.bad || it.goes;
    ui!(retain doc, at =>
        <div id={format!("need-{id}")} class="shop-need" role="group" aria-label={it.heard()}>
            <i class="shop-sign">{|doc: &mut Document, at| mark(doc, at, &it.mark)}</i>
            <button class="shop-what" on:click={Press::clone(&opens(it.at))}><b class="fades">{&it.name}</b>
                <span class="fades" class:asks={it.signs} class:good={!open}>{if open { &it.about } else { "Connected" }}</span></button>
            if let Some((words, press)) = it.act.as_ref().filter(|_| open) { <button id={does} class="act" data-does="does" on:click={Press::clone(press)}>{words}</button> }
        </div>
    )
}

fn line(doc: &mut Document, at: NodeId, page: &Page, it: &Line) -> NodeId {
    let on = page.open == Some(it.at);
    let says_it = it.silent.is_some() || it.bad || !it.ends.is_empty();
    let node = ui!(retain doc, at =>
        <button id={row::id_of(it.at)} class="shop-line" class:here={page.at == Some(it.at)} class:on={on} class:off={it.idle} class:comes={it.just} aria-pressed={on.to_string()} aria-label={it.heard()} on:click={Press::clone(&opens(it.at))}>
            <i class="shop-sign">{|doc: &mut Document, at| mark(doc, at, &it.mark)}</i><b class="fades">{&it.name}</b>
            if it.just { <span class="shop-end good">"Connected"<i:check/></span> }
            else if says_it { <span class="shop-end fades" class:asks={it.bad && it.signs} class:wrong={it.bad && !it.signs}>{|doc: &mut Document, at| says(doc, at, it)}</span> }
        </button>
    );
    it.hears(doc, node);
    node
}

/// What is told in numbers and opens at the right: the skills, the websites.
fn many(
    doc: &mut Document,
    at: NodeId,
    page: &Page,
    side: Side,
    (id, name): (&'static str, &'static str),
    n: usize,
    out: usize,
) -> NodeId {
    let on = page.open.is_none() && page.side == side;
    ui!(retain doc, at =>
        <button id={id} class="shop-line" class:shop-skills={side == Side::Skills} class:on={on} aria-pressed={on.to_string()} on:click={Press::clone(&goes(side.clone()))}>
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

fn yours(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let d = &nova.desk;
    let lines = |all: Vec<At>| all.into_iter().filter_map(|at| line_of(nova, page, at)).collect::<Vec<_>>();
    let groups: Vec<_> = GROUPS.into_iter().enumerate().map(|(n, name)| (n, name, lines(of(d, page, n)))).collect();
    let removed = page.gone_of(|it| matches!(it, What::Server(_)));
    let first = page.open.is_none() && page.side == Side::Shop;
    let adds = page.open.is_none() && page.side == Side::Computers;
    let news = |at: &At| matches!(at, At::Connected(row) if matches!(page.connected.stands(d, *row).does, Some((_, Does::Renew(_)))));
    let asks = d.asks_about_updates() && of(d, page, 1).iter().any(news);
    let (extended, sites) = (extensions::all(nova), signed::sites(nova).len());
    let browser = !extended.is_empty() || signed::has_any(nova);
    ui!(retain doc, at =>
        <div class="shop-yours-in" on:pointerenter={|doc: &mut Document, _: &mut Event| soon(doc, |n| connected::rests(n, true))} on:pointerleave={|doc: &mut Document, _: &mut Event| soon(doc, |n| connected::rests(n, false))}>
            <button id="overview" class="shop-line" class:on={first} aria-pressed={first.to_string()} on:click={Press::clone(&goes(Side::Shop))}><i class="shop-sign"><i:{Icon::Grid}/></i><b class="fades">"Overview"</b></button>
            if page.skills.any() { <div>{|doc: &mut Document, at| many(doc, at, page, Side::Skills, ("skills", "Skills"), page.skills.many(), 0)}</div> }
            for (n, name, all) in groups.iter().filter(|it| !it.2.is_empty() || it.0 == 0 && !removed.is_empty()), key = *name {
                <div role="group" aria-label={*name}>
                    <h3 class="shop-head">{*name}</h3>
                    for it in all.iter(), key = row::id_of(it.at) { <div>{|doc: &mut Document, at| line(doc, at, page, it)}</div> }
                    if *n == 0 { for it in removed.iter(), key = format!("gone-{}", it.id) { <div>{|doc: &mut Document, at| row::undo_just(doc, at, it)}</div> } }
                    if *n == COMPUTERS {
                        <button id="add-computer" class="shop-line" class:on={adds} aria-pressed={adds.to_string()} on:click={press(devices::adds)}><i class="shop-sign"><i:plus/></i><b class="fades">"Add a computer"</b></button>
                    }
                    if *n == 1 && asks {
                        <div class="shop-asks" role="group" aria-label={KEEPS}>
                            <p title="Only while they're idle">{KEEPS}</p>
                            <button id="updates-yes" class="act" on:click={press(|n| links(n, |_, d| d.asked_updates(true)))}>"Yes"</button>
                            <button id="updates-no" class="act bare need-quiet" on:click={press(|n| links(n, |_, d| d.asked_updates(false)))}>"No"</button>
                        </div>
                    }
                </div>
            }
            if browser {
                <div role="group" aria-label="Browser">
                    <h3 class="shop-head">"Browser"</h3>
                    if signed::has_any(nova) { <div>{|doc: &mut Document, at| many(doc, at, page, Side::Sites, ("websites", "Websites"), sites, signed::out(nova))}</div> }
                    for it in extended.iter(), key = it.key.clone() {
                        <div>{|doc: &mut Document, at| {
                            let side = Side::Extension(it.key.clone());
                            let on = page.open.is_none() && page.side == side;
                            ui!(retain doc, at => <button id={format!("extension-{}", it.key)} class="shop-line" class:on={on} class:off={!it.on} aria-pressed={on.to_string()} on:click={Press::clone(&goes(side.clone()))}>
                                <i class="shop-sign">{|doc: &mut Document, at| extensions::mark(doc, at, nova, &it.key)}</i><b class="fades">{&it.name}</b>if !it.on { <span class="shop-end">"Off"</span> }
                            </button>)
                        }}</div>
                    }
                </div>
            }
        </div>
    )
}

/// One that could be added: its sign, its name and two or three words. Those of the last part say it all with their name.
fn offer(doc: &mut Document, at: NodeId, id: &str, sign: Icon, words: (&str, &str), does: Press) -> NodeId {
    let (name, what) = words;
    ui!(retain doc, at =>
        <button id={id} class="shop-one" class:plain={what.is_empty()} on:click={Press::clone(&does)}>
            <i class="shop-sign"><i:{sign}/></i>
            <span class="shop-what"><b class="fades">{name}</b>if !what.is_empty() { <span class="fades">{what}</span> }</span>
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
        ("add-skills", Icon::Skill, "Skills from a folder", connect::plugin_folder),
        ("add-mailbox", Icon::Inbox, "A mailbox", |n| connected::show(n, Step::Mailbox)),
        ("add-agent", Icon::Cell, "Agent", |n| to(n, Side::Agents)),
        ("add-meetings", Icon::Mic, "Folder of meeting notes", came::adds_meetings),
        ("setup-here", Icon::Globe, "Import from another browser", crate::pages::setup),
    ];
    if cfg!(target_os = "macos") && !came::has(nova, "messages") {
        all.insert(4, ("add-messages", Icon::MessageSquare, "Messages on this Mac", came::adds_messages));
    }
    // With all of them here there is none to add, and without any the page begins with those that one could get.
    if !adds_agents(&nova.desk, page) {
        all.retain(|it| it.0 != "add-agent");
    }
    if extensions::runs(nova) {
        all.push(("extension-file", Icon::Puzzle, "Extension from a file", extensions::chooses));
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

/// Those that need the person now, whatever still stands under the pointer.
fn lacking(nova: &Nova, page: &Page) -> Vec<Line> {
    let all = [0, 1].into_iter().flat_map(|group| of(&nova.desk, page, group));
    all.filter(|at| is_bad(&nova.desk, page, *at)).filter_map(|at| line_of(nova, page, at)).collect()
}

/// What of it is still so.
fn next(d: &Desk, page: &Page, many: usize) -> Vec<&'static Service> {
    let has = |it: &&Service| !connect::has(d, it) && !d.needs_it_not(it.key);
    page.next.iter().copied().filter(has).take(many).collect()
}

/// One that would help: what one gets by it, and why it is said under the pointer.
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
            <span class="shop-what" title={format!("You visit it often, and {} isn't connected", it.name)}><b class="fades">{it.name}</b><span class="fades">{if let Some(over) = over { over.into() } else { it.gets().unwrap_or_default() }}</span></span>
            if over.is_none() {
            <button id={format!("next-{}", it.key)} class="act" aria-label={format!("Connect {}", it.name)} on:click={press(move |n| connect::one(n, it))}>"Connect"</button>
            <button id={format!("next-not-{}", it.key)} class="icon small" title="Not now" aria-label={format!("Not now: {}", it.name)} on:click={press(not)}><i:x/></button>
            }
        </div>
    )
}

/// It is connected and well, and somebody knows that. This computer is no news.
fn is_well(page: &Page, it: &Line) -> bool {
    let quiet = !it.bad && !it.idle && !it.goes && it.silent.is_none() && !page.needs.contains(&it.at);
    let own = it.at == At::Connected(Row::This);
    quiet && !own && matches!(it.mark, Mark::Is(..))
}

/// How all of it stands, in the largest words of the page. `through`: how much of it works through another computer, as the
/// card on the first page says it.
fn state(needs: &[Line], goes: bool, well: bool, through: Option<String>) -> Option<String> {
    match needs {
        [] if goes => Some("Signing in".into()),
        [] => well.then(|| through.unwrap_or_else(|| "Everything is working".into())),
        [it] => Some(format!("{} needs attention", it.name)),
        all => Some(format!("{} need attention", all.len())),
    }
}

/// The first page: what needs the person, what works, what would help them, and all that there is.
fn shop(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let d = &nova.desk;
    let lines = |all: Vec<At>| all.into_iter().filter_map(|at| line_of(nova, page, at)).collect::<Vec<_>>();
    let needs = lines(page.needs.clone());
    let goes = round::of_all(nova);
    let lacks = if goes { vec![] } else { page.connected.lacks(d) };
    let every = lacks.len() > 1;
    let now = page.stands.is_none().then(|| holds_now(nova, page));
    let Some(held) = page.stands.as_ref().or(now.as_ref()) else { return at };
    // No head stays over lines that are gone.
    let (before, over, apart, next) = (&held.before, held.over && carries::any(nova), held.apart, &held.next);
    let there: Vec<_> = (0..GROUPS.len()).flat_map(|group| of(d, page, group)).collect();
    let well = lines(held.well.iter().copied().filter(|at| there.contains(at)).collect());
    let through = page.connected.sum(d).filter(|it| !it.through.is_empty()).map(|it| it.says(d));
    let says = state(&lacking(nova, page), goes, !well.is_empty() || !needs.is_empty(), through);
    // While one types, what fits stands under the field.
    let quiet = page.plugs.words.trim().is_empty();
    // What would help stands above already.
    let mut all = connect::free(d, "");
    all.retain(|it| page.plugs.every || next.iter().all(|next| next.key != it.key));
    let many = if page.plugs.every {
        all.len()
    } else if page.room == 0 {
        FEW
    } else {
        page.room
    };
    let pages = extensions::offered(nova);
    let none = lacks_agents(d, page);
    ui!(retain doc, at =>
        <div class="shop-in" class:whole={page.plugs.every || !quiet}>
            if none {
                <section class="shop-agents" aria-label="Agents">
                    <h2>"No agents installed yet"</h2>
                    {|doc: &mut Document, at| agents(doc, at, nova, page)}
                </section>
            }
            if !needs.is_empty() || goes {
                <section class="shop-needs" aria-label="Needs attention" on:pointerenter={|doc: &mut Document, _: &mut Event| soon(doc, |n| connected::rests(n, true))} on:pointerleave={|doc: &mut Document, _: &mut Event| soon(doc, |n| connected::rests(n, false))}>
                    <div class="shop-needs-head"><h2>{says.as_deref().unwrap_or_default()}</h2>if every { <button id="sign-in-all" class="act main" on:click={press(round::all)}>"Sign in to all"</button> }</div>
                    for words in before.iter(), key = words.clone() { <p class="shop-first">{words}</p> }
                    if goes { <div>{|doc: &mut Document, at| round::draw(doc, at, nova)}</div> }
                    for it in needs.iter(), key = row::id_of(it.at) { <div>{|doc: &mut Document, at| need(doc, at, it)}</div> }
                </section>
            }
            if !well.is_empty() {
                <section class="shop-works" aria-label="Connected">
                    if needs.is_empty() && !goes && !none { <h2>{says.as_deref().unwrap_or_default()}</h2> } else { <h3>"Connected"</h3> }
                    <div class="shop-signs">for it in well.iter(), key = row::id_of(it.at) {
                        <button id={format!("works-{}", row::id_of(it.at))} title={&it.name} aria-label={&it.name} on:click={Press::clone(&opens(it.at))}><i class="shop-sign">{|doc: &mut Document, at| mark(doc, at, &it.mark)}</i></button>
                    }</div>
                </section>
            }
            if over || apart || !next.is_empty() {
                <section class="shop-next" aria-label="Suggested">
                    <h3>"Suggested"</h3>
                    if over { <div class="shop-over">{|doc: &mut Document, at| carries::over(doc, at, nova)}</div> }
                    if apart { <div>{|doc: &mut Document, at| skills::next(doc, at, d)}</div> }
                    for it in next.iter().copied(), key = it.key { <div>{|doc: &mut Document, at| help(doc, at, d, it)}</div> }
                </section>
            }
            if says.is_some() || none { <h3 class="shop-ask">"Which apps do you use?"</h3> } else { <h2>"Which apps do you use?"</h2> }
            <div class="shop-field">{|doc: &mut Document, at| connect::draw(doc, at, nova, page, None)}</div>
            if quiet {
                <div class="shop-grid" role="group" aria-label="Services">
                    for it in all.iter().copied().take(many), key = it.key {
                        <div>{|doc: &mut Document, at| offer(doc, at, &format!("connect-{}", it.key), connect::mark(it), (it.name, it.what), press(move |n| connect::one(n, it)))}</div>
                    }
                </div>
                if !page.plugs.every { <button id="shop-every" class="act bare need-quiet" on:click={press(|n| links(n, |page, _| page.plugs.every = true))}>"Show all"</button> } else {
                    if !pages.is_empty() {
                        <h3>"Passwords and websites"</h3>
                        <div class="shop-grid" role="group" aria-label="Passwords and websites">
                            for (name, what, comes) in pages.iter().copied(), key = name {
                                <div>{|doc: &mut Document, at| offer(doc, at, &format!("add-{}", name.to_lowercase().replace(' ', "-")), Icon::Puzzle, (short(name), if comes { "Coming soon" } else { what }), press(move |n| extensions::asks(n, name)))}</div>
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
            }
        </div>
    )
}

/// After it was laid out: so many rows of the directory that all of the page is in sight.
pub fn fit(doc: &mut Document, nova: &Nova) {
    let page = nova.see::<super::Links>().0.borrow();
    let Some(side) = drawn(doc, ".shop-side").filter(|_| page.open.is_none() && page.side == Side::Shop) else {
        return;
    };
    let first = |what: &str| doc.query_all_in(side, what).ok().and_then(|all| all.first().copied());
    let (Some(whole), Some(grid)) = (first(".shop-in:not(.whole)"), first(".shop-grid")) else { return };
    let all = doc.query_all_in(grid, ".shop-one").unwrap_or_default();
    let Some(one) = all.first().map(|it| doc.rect(*it).raw()).filter(|it| it.h > 0.0) else { return };
    // As many as fit side by side. Those that stand there can be fewer, when the window was narrower before.
    let row = (((doc.rect(grid).raw().w + 1.0) / one.w) as usize).max(1);
    let rows = all.len().div_ceil(row);
    let spare = (doc.rect(side).raw().h - doc.rect(whole).raw().h) / one.h;
    let rows = rows.saturating_add_signed(spare.floor() as isize).clamp(1, ROWS);
    if rows * row != page.room {
        soon(doc, move |n| links(n, |page, _| page.room = rows * row));
    }
}

/// What one can press at the head of what is open: which it is, its words, and whether it is the one that mends it.
type Act = (&'static str, String, bool, Press);

/// One of them in the place of the shop: its sign, its name and what it is, with the way back, and under that all that one
/// can do about it.
fn opened(
    doc: &mut Document,
    at: NodeId,
    sign: impl Fn(&mut Document, NodeId) -> NodeId,
    (id, name, what): (&str, &str, &str),
    acts: &[Act],
    more: impl Fn(&mut Document, NodeId) -> NodeId,
) -> NodeId {
    ui!(retain doc, at =>
        <div id={format!("open-{id}")} class="shop-in shop-open" role="group" aria-label={name}>
            <div class="shop-of"><i class="shop-sign">{|doc: &mut Document, at| sign(doc, at)}</i><h2 class="fades">{name}</h2>
                <button id="shop-shut" class="icon" title="Close" aria-label="Close" on:click={press(shuts)}><i:x/></button>
            </div>
            if !what.is_empty() || !acts.is_empty() {
                <div class="shop-is"><p>{what}</p>for (which, words, white, does) in acts.iter(), key = *which { <button id={format!("{which}-{id}")} class="act" class:main={*white} data-does={*which} on:click={Press::clone(does)}>{words}</button> }</div>
            }
            <div class="shop-more">{|doc: &mut Document, at| more(doc, at)}</div>
        </div>
    )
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
            page.side = Side::Shop;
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
        (&id, &it.name, &says),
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
        (&id, &skill.name, &skill.description),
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
fn agents(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let d = &nova.desk;
    let rows = page.connected.rows().iter().copied().filter(|row| row.group() == AGENTS && is_offer(d, page, *row));
    let all: Vec<_> = rows.map(|row| connected::line(nova, page, row)).collect();
    ui!(retain doc, at =>
        <div>
            for it in all.iter(), key = row::id_of(it.at) {
                <div id={row::id_of(it.at)} class="shop-need shop-way" role="group" aria-label={it.heard()}>
                    <i class="shop-sign">{|doc: &mut Document, at| mark(doc, at, &it.mark)}</i>
                    <button class="shop-what" on:click={{ let at = it.at; press(move |n| links(n, |page, _| page.open = Some(at))) }}><b class="fades">{&it.name}</b><span class="fades">{&it.about}</span></button>
                    if let Some((words, does)) = &it.act { <button id={format!("does-{}", row::id_of(it.at))} class="act" data-does="does" on:click={Press::clone(does)}>{words}</button> }
                </div>
            }
        </div>
    )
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
        Side::Skills => skill_table::draw(doc, at, nova, page),
        Side::Sites => {
            opened(doc, at, icon(Icon::Globe), ("websites", "Websites", ""), &[], |doc, at| signed::rows(doc, at, nova))
        }
        Side::Agents => opened(doc, at, icon(Icon::Cell), ("agents", "Add an agent", ""), &[], |doc, at| {
            agents(doc, at, nova, page)
        }),
        Side::Computers => opened(
            doc,
            at,
            icon(marks::computer(Default::default())),
            ("computers", "Add a computer", ""),
            &[],
            |doc, at| computers(doc, at, nova, page),
        ),
        Side::Extension(key) => match extensions::all(nova).iter().find(|it| it.key == *key) {
            Some(it) => opened(
                doc,
                at,
                |doc, at| extensions::mark(doc, at, nova, key),
                ("extension", &it.name, if it.on { "" } else { "Off" }),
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
    let open = page.open.and_then(|at| line_of(nova, page, at));
    let shops = open.is_none() && page.side == Side::Shop;
    // Whoever writes there sees what they write, also when the window gets narrow.
    let adds = !page.plugs.lists || !shops || !page.plugs.words.trim().is_empty();
    let key = open.as_ref().map_or_else(|| format!("{:?}", page.side), |it| row::id_of(it.at));
    let key = skill.map_or(key, |it| skills::id_of(it.key()));
    let in_skills = page.side == Side::Skills && open.is_none();
    let halves: [(&str, &str, bool, fn(&mut Nova)); 3] = [
        ("half-overview", "Overview", adds && shops, |n| to(n, Side::Shop)),
        ("half-yours", "Yours", !adds, |n| {
            links(n, |page, _| (page.plugs.lists, page.open, page.side) = (true, None, Side::Shop))
        }),
        ("half-skills", "Skills", in_skills, |n| to(n, Side::Skills)),
    ];
    let dots = connected::could_check(&nova.desk, page) || page.connected.found();
    let chooses = in_table(page) && !page.skills.taken.is_empty();
    ui!(retain doc, at =>
        <div class="shop" class:adds={adds} tabindex="-1" role="region" aria-label="Connections">
            <div class="shop-all">
                <div class="shop-halves" role="group" aria-label="What to see">
                    for (id, name, on, does) in halves.into_iter().filter(|it| it.0 != "half-skills" || page.skills.any()), key = id {
                        <button id={id} class:on={on} aria-pressed={on.to_string()} on:click={press(does)}>{name}</button>
                    }
                </div>
                <div class="shop-yours">
                    <div class="shop-list scrolls soft-end">{|doc: &mut Document, at| yours(doc, at, nova, page)}</div>
                    <div class="shop-foot">
                        <span class="foot-space"></span>
                        if dots { <button id="shop-dots" class="icon" aria-haspopup="menu" aria-busy={checking(&nova.desk).to_string()} title="More" aria-label="More" on:click={press(more)}><i:more-horizontal/></button> }
                    </div>
                </div>
                <div class="shop-side scrolls soft-end" on:pointerenter={|doc: &mut Document, _: &mut Event| soon(doc, |n| is_at(n, true))} on:pointerleave={|doc: &mut Document, _: &mut Event| soon(doc, |n| is_at(n, false))}>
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
        </div>
    );
}

/// So long the line that somebody just signed in to is on its way up.
const RISES: f64 = 250.0;

/// Where each line and each head of the first page stands on the screen, by its name.
pub fn stand(doc: &mut Document) -> Lines {
    let all = doc.query_all(".shop-side :is(.shop-need:not(.shop-way), h2, h3, .shop-signs)").unwrap_or_default();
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
