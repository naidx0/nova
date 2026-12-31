//! What Nova knows as a picture: a panel for each thing it is about, what sessions were given most first, and one of them
//! opened over the whole page. And how often sessions were given it in the last four weeks.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;

use nova_desk::{Desk, known, table::MemoryAs};
use nova_model::MemoryId;
use stencil_ui::anim::{Keyframe, Timing};
use stencil_ui::css::Property;
use stencil_ui::{Document, Event, Key, NodeId, ui};

use super::{At, Page, change, memory, moments};
use crate::chart::{self, Line, Plot, Read};
use crate::nova::Nova;
use crate::press::{hand, press};
use crate::rove::{LANDS, SLIDES};
use crate::start::Icon;

/// So many stand beside each other in the first rows, and in all after them.
const BESIDE: [usize; 3] = [2, 3, 4];
/// So many stand there at first.
const FIRST: usize = 9;
/// More sentences than that no panel has room for.
const ROOM: usize = 9;
const DAYS: i64 = 28;
const HIGH: u16 = 56;

/// What the page remembers of it.
#[derive(Default)]
pub struct Panels {
    /// This one has the page.
    pub open: Option<String>,
    /// The folders that it is about. They stay when its last sentence goes: what took that away can be undone there.
    pub of: Vec<Option<String>>,
    /// Of its moments this one is in front.
    pub front: usize,
    /// All of them stand there.
    whole: bool,
    /// The keys are at this one.
    at: usize,
    /// The place it opens from.
    from: Cell<Option<[f32; 4]>>,
}

impl Panels {
    pub fn opens(&mut self, d: &Desk, name: &str) {
        let mut of = vec![];
        // What waits for the person is no matter of its own.
        for it in all(d, "").into_iter().filter(|it| it.name == name && name != memory::WAITS).flat_map(|it| it.rows) {
            let folder = d.memory_of(it.0).and_then(|it| it.folder.clone());
            if !of.contains(&folder) {
                of.push(folder);
            }
        }
        (self.open, self.of, self.front) = (Some(name.into()), of, 0);
    }
}

pub struct Panel {
    pub name: String,
    /// Its sentences, and how often sessions were given each.
    pub rows: Vec<(MemoryId, u64)>,
    pub used: u64,
    /// So many of them, the first ones, are told to agents.
    awake: usize,
}

/// What was given most stands first, and what waits for the person before that.
pub fn all(d: &Desk, find: &str) -> Vec<Panel> {
    let times = d.times_given();
    let panel = |(name, rows): (String, Vec<At>)| {
        let id =
            |at| if let At::Sentence(id) = at { Some((id, times.get(&id).copied().unwrap_or_default())) } else { None };
        let mut rows: Vec<_> = rows.into_iter().filter_map(id).collect();
        let rests = |it: &(MemoryId, u64)| d.memory_of(it.0).is_some_and(|it| it.rests(d.now()));
        rows.sort_by_cached_key(|it| (rests(it), std::cmp::Reverse(it.1)));
        let awake = rows.iter().take_while(|it| !rests(it)).count();
        Panel { used: rows.iter().map(|it| it.1).sum(), awake, name, rows }
    };
    let mut all: Vec<_> = memory::groups(d, find, false).into_iter().map(panel).collect();
    all.sort_by_key(|it| (it.name != memory::WAITS, std::cmp::Reverse(it.used)));
    all
}

/// Its place on the screen, where a hand pressed it: from there it grows. By key it is there at once.
fn place(doc: &mut Document, at: NodeId) -> Option<[f32; 4]> {
    let it = doc.rect(at).raw();
    (!doc.reduced_motion && !doc.has_class(doc.root(), "by-key")).then_some([it.x, it.y, it.w, it.h])
}

fn presses(doc: &mut Document, ev: &mut Event, name: &str) {
    let (from, name) = (place(doc, ev.current), name.to_owned());
    hand(doc, move |n| {
        opens(n, &name);
        n.see::<super::Mine>().0.borrow().panels.from.set(from);
    });
}

pub fn opens(nova: &mut Nova, name: &str) {
    change(nova, |page, d| {
        page.shuts();
        page.panels.opens(d, name);
    });
}

/// Back to all of them, with the keys at the one that was open.
pub fn closes(nova: &mut Nova) {
    let at = change(nova, |page, d| {
        page.shuts();
        let open = page.panels.open.take();
        page.panels.at = all(d, &page.find).iter().position(|it| Some(&it.name) == open.as_ref()).unwrap_or_default();
        page.panels.at
    });
    nova.focus_on(format!("panel-{at}"), None);
}

/// A key while all of them stand there. False: it is for something else.
pub fn walks(nova: &mut Nova, key: Key) -> bool {
    let by = match key {
        Key::Right | Key::Down | Key::Char('j') => 1,
        Key::Left | Key::Up | Key::Char('k') => -1,
        _ => return false,
    };
    let at = change(nova, |page, d| {
        let last = all(d, &page.find).len().min(if page.panels.whole { usize::MAX } else { FIRST }).saturating_sub(1);
        page.panels.at = page.panels.at.saturating_add_signed(by).min(last);
        page.panels.at
    });
    nova.focus_on(format!("panel-{at}"), None);
    true
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page) -> NodeId {
    let (d, mine) = (&nova.desk, &page.panels);
    let mut panels = all(d, &page.find);
    let most = panels.iter().map(|it| it.used).max().unwrap_or_default().max(1) as f32;
    let rest = panels.len().saturating_sub(FIRST);
    if !mine.whole {
        panels.truncate(FIRST);
    }
    let (mut rows, mut left) = (vec![], panels.iter().enumerate().peekable());
    while left.peek().is_some() {
        let beside = BESIDE.get(rows.len()).or(BESIDE.last()).copied().unwrap_or(1);
        rows.push(left.by_ref().take(beside).collect::<Vec<_>>());
    }
    ui!(retain doc, at =>
        <div class="memory-panels">
            for (n, row) in rows.iter().enumerate(), key = n {
                <div class={format!("memory-row row-{}", n.min(2))}>
                    for (i, it, name) in row.iter().map(|(i, it)| (i, it, it.name.clone())), key = it.name.clone() {
                        <button id={format!("panel-{i}")} class="memory-panel" style={format!("flex-grow: {:.2}", 1.0 + 0.5 * (it.used as f32 / most).sqrt())}
                            aria-label={format!("{}, {}", it.name, sentences(it.rows.len()))}
                            on:click={move |doc: &mut Document, ev: &mut Event| presses(doc, ev, &name)}>
                            <span class="memory-name fades">{&it.name}</span>
                            <span class="memory-few">
                                for (id, times) in it.rows.iter().take(if it.awake > 0 { it.awake.min(ROOM) } else { ROOM }), key = id.to_string() {
                                    <span class={light(*times)}>{d.memory_of(*id).map_or("", |it| &it.text)}</span>
                                }
                            </span>
                        </button>
                    }
                </div>
            }
            if rest > 0 && !mine.whole { <button id="panels-more" class="act bare" on:click={press(|n| change(n, |page, _| page.panels.whole = true))}>{format!("{rest} more")}</button> }
        </div>
    )
}

/// What is often given is brighter than what nobody needs.
fn light(times: u64) -> &'static str {
    match times {
        0 => "memory-still",
        1..5 => "memory-some",
        _ => "memory-often",
    }
}

fn sentences(many: usize) -> String {
    format!("{many} {}", if many == 1 { "sentence" } else { "sentences" })
}

pub fn opened(doc: &mut Document, at: NodeId, nova: &Nova, page: &Page, name: &str) -> NodeId {
    let has = !nova.desk.moments(&page.panels.of).is_empty();
    ui!(retain doc, at =>
        <section class="memory-open" aria-label={name}>
            <i class="memory-ground" aria-hidden="true"></i>
            <div class="memory-in">
                <button id="panel-back" class="act bare memory-back" aria-label={format!("Back from {name}")} on:click={press(closes)}><i:arrow-left/><span class="fades">{name}</span></button>
                <div class="memory-both">
                    <div class="memory-said">{|doc: &mut Document, at| memory::rows(doc, at, nova, page)}</div>
                    if has { <div class="memory-came">{|doc: &mut Document, at| moments::draw(doc, at, &nova.desk, &page.panels.of, page.panels.front)}</div> }
                </div>
            </div>
        </section>
    )
}

/// After it was laid out: its ground comes from where it was pressed, and what stands on it comes with that.
pub fn fit(doc: &mut Document, at: NodeId, page: &Page) {
    let Some(from) = page.panels.from.take() else { return };
    let part = |doc: &Document, what| doc.query_all_in(at, what).ok()?.first().copied();
    let Some((ground, words)) = part(doc, ".memory-ground").zip(part(doc, ".memory-in")) else { return };
    let to = doc.rect(ground).raw();
    let timing = || Timing { duration: SLIDES, easing: LANDS, ..Timing::default() };
    let frames = |of, says: [String; 2]| says.map(|it| Keyframe::new().text(of, &it)).into();
    let way = format!("{}px {}px", from[0] - to.x, from[1] - to.y);
    doc.animate(ground, frames(Property::Translate, [way, "0px 0px".into()]), timing());
    doc.animate(ground, frames(Property::Width, [from[2], to.w].map(|it| format!("{it}px"))), timing());
    doc.animate(ground, frames(Property::Height, [from[3], to.h].map(|it| format!("{it}px"))), timing());
    doc.animate(words, frames(Property::Opacity, ["0".into(), "1".into()]), timing());
}

/// Of one name, day by day, the last of them today.
type Wave = (String, u64, Vec<u64>);

/// What was given most first, and how much each agent got.
fn given(d: &Desk, today: i64) -> (Vec<Wave>, Vec<(String, u64)>) {
    let (mut waves, mut agents) = (BTreeMap::<String, Vec<u64>>::new(), BTreeMap::<String, u64>::new());
    for it in d.days_given() {
        let Some(day) = usize::try_from(it.day - today + DAYS - 1).ok().filter(|day| *day < DAYS as usize) else {
            continue;
        };
        let name = it.folder.as_ref().map_or(memory::YOU.into(), |folder| memory::project(d, folder));
        waves.entry(name).or_insert_with(|| vec![0; DAYS as usize])[day] += it.times;
        *agents.entry(it.agent.clone()).or_default() += it.times;
    }
    let mut waves: Vec<Wave> = waves.into_iter().map(|(name, days)| (name, days.iter().sum(), days)).collect();
    waves.sort_by_key(|it| std::cmp::Reverse(it.1));
    let mut agents: Vec<_> = agents.into_iter().collect();
    agents.sort_by_key(|it| std::cmp::Reverse(it.1));
    (waves, agents)
}

fn times(many: u64) -> String {
    format!("{many} {}", if many == 1 { "time" } else { "times" })
}

/// Like "Tuesday, 22 December".
fn called(day: i64) -> String {
    chrono::DateTime::from_timestamp(day * 86_400, 0).map_or(String::new(), |it| it.format("%A, %-d %B").to_string())
}

/// Read only: when sessions were given what is known, and which agents.
pub fn uses(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let d = &nova.desk;
    let today = nova_desk::table::day_of(d.now(), super::wall());
    let (waves, agents) = given(d, today);
    // One measure for all of them, so that one that is twice as high was given twice as often.
    let top = waves.iter().flat_map(|it| &it.2).copied().max().unwrap_or(1) as f64;
    let most = agents.first().map_or(1, |it| it.1);
    let wave = |doc: &mut Document, at, (name, sum, days): &Wave| {
        let read = days.clone();
        let plot = Plot {
            name: format!("{name}, given to sessions {} in four weeks", times(*sum)),
            high: HIGH,
            of: name.clone(),
            long: DAYS as f64,
            now: today as f64,
            at: chart::evenly(days.len()),
            lines: vec![Line { values: days.iter().map(|it| Some(*it as f64)).collect(), ..Line::default() }],
            top,
            grid: vec![],
            names: vec![],
            reads: Some(Rc::new(move |n| Read {
                says: format!("{} on {}", read[n], called(today - DAYS + 1 + n as i64)),
                ..Read::default()
            })),
        };
        chart::draw(doc, at, &plot)
    };
    ui!(retain doc, at =>
        <section class="memory-use" aria-label="Given to sessions">
            if waves.is_empty() { <p class="centre-none">"No session was given anything yet."</p> } else {
                for it in waves.iter(), key = it.0.clone() {
                    <div class="memory-wave">
                        <div><b class="fades">{&it.0}</b><p class="digits">{times(it.1)}</p></div>
                        <div>{|doc: &mut Document, at| wave(doc, at, it)}</div>
                    </div>
                }
                <div class="memory-wave memory-when" aria-hidden="true"><p>"Given to sessions"</p><p><span>"4 weeks ago"</span><span>"Today"</span></p></div>
                <div class="memory-agents">
                    for (agent, many) in agents.iter(), key = agent.clone() {
                        <div class="memory-agent">
                            <p><span class="fades">{agent_name(agent)}</span><span class="digits">{many.to_string()}</span></p>
                            <div class="memory-bar" aria-hidden="true"><i style={format!("width: {:.1}%", *many as f64 * 100.0 / most as f64)}></i></div>
                        </div>
                    }
                </div>
            }
        </section>
    )
}

fn agent_name(agent: &str) -> String {
    known::known(agent).map_or(agent, |it| it.label).to_owned()
}

pub const WAYS: [(MemoryAs, &str, &str); 3] = [
    (MemoryAs::Picture, "memory-picture", "Picture"),
    (MemoryAs::Words, "memory-words", "Words"),
    (MemoryAs::Use, "memory-use", "Use"),
];
