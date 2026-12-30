//! What goes on now stands under the row of a new tab: who needs the person, the agents at work, the servers of this computer
//! and the commands in terminals. One press goes there. Nothing goes on: nothing stands there.

use std::collections::{HashMap, HashSet};

use nova_desk::{HERE, Need, View, words};
use nova_model::{Get, Got, Job, JobId, JobState, No, Port, Running, ThingId, Up};
use stencil_ui::{Document, Event, NodeId, ui};

use crate::nova::Nova;
use crate::pages::{self, End, Hit, Is};
use crate::press::{Press, opens, press, soon};
use crate::start::Icon;
use crate::{marks, unroll};

/// The window's own count for this starts here.
pub const MINE: u64 = 1 << 39;
/// So many stand in one column, and there are two at the most.
const COLUMN: usize = 5;
/// Seconds from one look at the computer to the next, while a new tab is in sight.
const EVERY: f64 = 5.0;

#[derive(Clone, Debug, PartialEq)]
enum One {
    Session(ThingId),
    Job(Job),
    Other(Running),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Id {
    Session(ThingId),
    Job(JobId),
    Port(u16),
    Terminal(Option<ThingId>),
}

impl One {
    fn id(&self) -> Id {
        match self {
            Self::Session(id) => Id::Session(*id),
            Self::Job(it) => Id::Job(it.id),
            Self::Other(Running { port: Some(it), .. }) => Id::Port(it.port),
            Self::Other(it) => Id::Terminal(it.terminal),
        }
    }

    fn ports(&self) -> &[Port] {
        match self {
            Self::Session(_) => &[],
            Self::Job(it) => &it.ports,
            Self::Other(it) => it.port.as_slice(),
        }
    }
}

#[derive(Default)]
pub struct Going {
    /// What this computer said last beside the jobs of its sessions.
    others: Vec<Running>,
    /// Which question is out, and when the next one is due.
    asked: u64,
    out: bool,
    next: f64,
    /// Nothing moves under a hand: the rows as they stood when the pointer came over them, for that new tab.
    held: Option<(ThingId, Vec<One>)>,
    /// The new tabs where one sees all of them, and those with room for one column only.
    open: HashSet<ThingId>,
    slim: HashSet<ThingId>,
}

fn is_seen(nova: &Nova) -> bool {
    let shows = |view: View| {
        let View::New(new) = view else { return false };
        pages::has_sessions(nova) && nova.desk.side_for(new).is_none() && super::ways(nova, new).is_empty()
    };
    !nova.unseen && nova.desk.tab().is_some_and(|tab| tab.views().into_iter().any(shows))
}

/// Looks at the computer only while somebody sees it. Gives when the next look is due.
pub fn turn(nova: &mut Nova) -> Option<f64> {
    if !is_seen(nova) {
        return None;
    }
    let (clock, it) = (nova.clock, nova.see::<Going>());
    if it.out {
        return None;
    }
    if clock < it.next {
        return Some(it.next);
    }
    let it = nova.my::<Going>();
    (it.asked, it.out, it.next) = (it.asked + 1, true, clock + EVERY);
    let id = MINE + it.asked;
    nova.ask_road(HERE, Up::Get { id, get: Get::Running });
    None
}

pub fn hear(nova: &mut Nova, id: u64, got: Result<Got, No>) {
    if id != MINE + nova.see::<Going>().asked {
        return;
    }
    let it = nova.my::<Going>();
    it.out = false;
    // An engine that cannot say it has said nothing.
    it.others = if let Ok(Got::Running(all)) = got { all } else { vec![] };
}

/// What this computer would say, and it is not asked again.
#[cfg(test)]
pub fn pretends(nova: &mut Nova, all: Vec<Running>) {
    let it = nova.my::<Going>();
    (it.asked, it.next, it.others) = (it.asked + 1, f64::MAX, all);
    it.out = false;
}

/// It was asked just now, and the answer is lost on the way.
#[cfg(test)]
pub fn loses(nova: &mut Nova) {
    let it = nova.my::<Going>();
    (it.asked, it.out) = (it.asked + 1, true);
}

/// How often it was looked for.
#[cfg(test)]
pub fn looks(nova: &Nova) -> u64 {
    nova.see::<Going>().asked
}

/// In their order: who needs the person, who works, what listens, what runs in a terminal.
fn live(nova: &Nova) -> Vec<One> {
    let d = &nova.desk;
    let asks = d.needs().iter().filter_map(|it| if let Need::Asks(id) = it { Some(*id) } else { None });
    let mut talks: Vec<_> = asks.collect();
    for id in d.running() {
        // A helper goes on within the session that it helps.
        let helps = d.thing(*id).and_then(|it| it.from).is_some_and(|it| d.thing(it).is_some_and(|it| it.is_thread()));
        if !helps && !talks.contains(id) {
            talks.push(*id);
        }
    }
    let jobs: Vec<_> = d.jobs_running().into_iter().cloned().map(One::Job).collect();
    let taken: HashSet<u16> = jobs.iter().flat_map(|it| it.ports().iter().map(|it| it.port)).collect();
    let own = |it: &&Running| it.port.as_ref().is_none_or(|it| !taken.contains(&it.port));
    let others = nova.see::<Going>().others.iter().filter(own).cloned().map(One::Other);
    let mut rest: Vec<_> = jobs.into_iter().chain(others).collect();
    rest.sort_by_key(|it| it.ports().is_empty());
    talks.into_iter().map(One::Session).chain(rest).collect()
}

/// Each with whether it still goes on.
fn rows(nova: &Nova, new: ThingId) -> Vec<(One, bool)> {
    let live = live(nova);
    let Some((_, held)) = nova.see::<Going>().held.as_ref().filter(|it| it.0 == new) else {
        return live.into_iter().map(|it| (it, true)).collect();
    };
    let mut now: HashMap<_, _> = live.iter().map(|it| (it.id(), it)).collect();
    let stays: Vec<_> = held.iter().map(|old| now.remove(&old.id()).map_or((old, false), |it| (it, true))).collect();
    let comes = live.iter().filter(|it| now.contains_key(&it.id())).map(|it| (it, true));
    stays.into_iter().chain(comes).map(|(it, there)| (it.clone(), there)).collect()
}

/// The sessions among them, which stand nowhere else under this box.
pub fn sessions(nova: &Nova) -> Vec<ThingId> {
    live(nova).into_iter().filter_map(|it| if let One::Session(id) = it { Some(id) } else { None }).collect()
}

fn holds(nova: &mut Nova, new: ThingId, over: bool) {
    let was = nova.see::<Going>().held.as_ref().is_some_and(|it| it.0 == new);
    if over != was {
        let now = over.then(|| (new, live(nova)));
        nova.my::<Going>().held = now;
    }
}

/// How wide its page is, from each picture.
pub fn fit(doc: &mut Document, nova: &Nova, new: ThingId, wide: f32) {
    let slim = wide < 640.0;
    if wide > 0.0 && nova.see::<Going>().slim.contains(&new) != slim {
        soon(doc, move |n| {
            let all = &mut n.my::<Going>().slim;
            if slim {
                all.insert(new)
            } else {
                all.remove(&new)
            };
        });
    }
}

pub fn draw(doc: &mut Document, at: NodeId, nova: &Nova, new: ThingId) -> NodeId {
    let all = rows(nova, new);
    let state = nova.see::<Going>();
    let most = if state.slim.contains(&new) { COLUMN } else { 2 * COLUMN };
    let (first, more) = all.split_at(all.len().min(most));
    let open = state.open.contains(&new);
    let says = if open { "Fewer".to_owned() } else { format!("{} more", more.len()) };
    if all.is_empty() {
        return at;
    }
    ui!(retain doc, at =>
        <div class="going" role="group" aria-label="Goes on now"
            on:pointerenter={move |doc: &mut Document, _: &mut Event| soon(doc, move |n| holds(n, new, true))}
            on:pointerleave={move |doc: &mut Document, _: &mut Event| soon(doc, move |n| holds(n, new, false))}>
            {|doc: &mut Document, at| columns(doc, at, nova, new, first, most)}
            if !more.is_empty() {
                {|doc: &mut Document, at| unroll::rolls(doc, at, open, |doc, at| columns(doc, at, nova, new, more, most))}
                <button class="act bare going-more digits" aria-expanded={open.to_string()} on:click={press(move |n| {
                    let all = &mut n.my::<Going>().open;
                    if !all.remove(&new) { all.insert(new); }
                })}><span>{says}</span></button>
            }
        </div>
    )
}

fn columns(doc: &mut Document, at: NodeId, nova: &Nova, new: ThingId, all: &[(One, bool)], most: usize) -> NodeId {
    // One goes down the first column and then down the second. The first ones fill theirs, the others share.
    let each = if most == COLUMN || all.len() <= COLUMN { all.len() } else { all.len().div_ceil(2).max(COLUMN) };
    ui!(retain doc, at =>
        <div class="going-columns">
            for (n, part) in all.chunks(each.max(1)).enumerate(), key = n {
                <div class="going-column">
                    for (it, there) in part.iter(), key = it.id() {
                        <div class="run">{|doc: &mut Document, at| one(doc, at, nova, new, it, *there)}</div>
                    }
                </div>
            }
        </div>
    )
}

fn sign(doc: &mut Document, at: NodeId, icon: Icon) -> NodeId {
    ui!(retain doc, at => <span class="goes-picture"><i:{icon}/></span>)
}

/// "Shop on Studio" when that is another computer.
fn from(what: &str, computer: Option<&str>) -> String {
    computer.map_or_else(|| what.to_owned(), |it| format!("{what} on {it}"))
}

fn one(doc: &mut Document, at: NodeId, nova: &Nova, new: ThingId, it: &One, there: bool) -> NodeId {
    match it {
        One::Session(id) => session(doc, at, nova, *id),
        One::Job(it) => job(doc, at, nova, new, it, there),
        One::Other(it) => other(doc, at, new, it, there),
    }
}

fn session(doc: &mut Document, at: NodeId, nova: &Nova, id: ThingId) -> NodeId {
    let Some(it) = nova.desk.entry(id) else { return at };
    let project = if it.project == words::NO_PROJECT { "" } else { it.project };
    let far = it.computer.filter(|_| !nova.desk.is_here(id));
    let second = match nova.desk.waits_for(id) {
        Some(it) if it.text.is_empty() => it.short.to_owned(),
        Some(it) => it.text.to_owned(),
        None if project.is_empty() => far.unwrap_or_default().to_owned(),
        None => from(project, far),
    };
    let picture = |doc: &mut Document, at| ui!(retain doc, at => <span class="goes-picture">{|doc: &mut Document, at| marks::draw(doc, at, it.sign, marks::kind(it.kind))}</span>);
    let goes = opens(move |n| n.act_then_type(|d| d.visit(View::Thing(id))));
    pages::leads(doc, at, false, picture, [it.name, &second], End::of(&it), goes)
}

/// Its page takes the place of the new tab.
fn page(new: ThingId, port: &Port, name: &str) -> Press {
    let hit = Hit { is: Is::Typed, address: port.address(), name: name.to_owned() };
    opens(move |n| pages::takes(n, new, hit.clone()))
}

fn goes(new: ThingId, to: View) -> Press {
    opens(move |n| {
        n.act_then_type(|d| {
            d.leaves(new);
            d.go(to);
        })
    })
}

/// The title of its page, or the folder it runs in: "node" would say nothing.
fn called(port: Option<&Port>, folder: &str) -> String {
    let title = port.and_then(|it| it.page.clone()).filter(|it| !it.is_empty());
    title.unwrap_or_else(|| nova_model::files::names(folder).next().unwrap_or(folder).to_owned())
}

fn job(doc: &mut Document, at: NodeId, nova: &Nova, new: ThingId, it: &Job, there: bool) -> NodeId {
    let shown = it.ports.iter().find(|it| it.page.is_some());
    let port = shown.or(it.ports.first());
    let name = if port.is_some() { called(port, &it.folder) } else { it.words.clone() };
    let talk = nova.desk.entry(it.thing);
    let second = talk
        .as_ref()
        .map_or(String::new(), |talk| from(talk.name, talk.computer.filter(|_| !nova.desk.is_here(it.thing))));
    // The page of another computer is on that one: from here the address leads to something else.
    let to = match (shown.filter(|_| nova.desk.is_here(it.thing)), it.terminal) {
        (Some(port), _) => page(new, port, &name),
        (_, Some(id)) => goes(new, View::Thing(id)),
        _ => {
            let (talk, call) = (it.thing, it.call);
            opens(move |n: &mut Nova| n.act(|d| d.go_to(talk, call)))
        }
    };
    let (talk, id) = (it.thing, it.id);
    let stops = (there && it.state == JobState::Runs).then(|| press(move |n| n.act(|d| d.turn_job(talk, id, false))));
    let end = if it.state == JobState::Stopping { Some("Stopping") } else { None };
    line(doc, at, [&name, &second], port, it.since, end.filter(|_| there), there, to, stops)
}

fn other(doc: &mut Document, at: NodeId, new: ThingId, it: &Running, there: bool) -> NodeId {
    let port = it.port.as_ref();
    let name = called(port, &it.name);
    let (second, to) = match (it.terminal, port) {
        (Some(id), None) => ("Terminal", goes(new, View::Thing(id))),
        (Some(_), Some(port)) => ("Terminal", page(new, port, &name)),
        (None, Some(port)) => ("Outside of Nova", page(new, port, &name)),
        (None, None) => ("Outside of Nova", press(|_| ())),
    };
    let stops = it.terminal.filter(|_| there);
    let stops = stops.map(|id| press(move |n| n.act(|d| d.turn_job(id, JobId(id.0), false))));
    line(doc, at, [&name, second], port, it.since, None, there, to, stops)
}

/// `end`: what stands there instead of its port or its time.
#[allow(clippy::too_many_arguments, reason = "each is one part of the row")]
fn line(
    doc: &mut Document,
    at: NodeId,
    [name, second]: [&str; 2],
    port: Option<&Port>,
    since: nova_model::Ms,
    end: Option<&'static str>,
    there: bool,
    to: Press,
    stops: Option<Press>,
) -> NodeId {
    let end = match (end, port) {
        _ if !there => End::says("Ended"),
        (Some(it), _) => End::says(it),
        (None, Some(it)) => End::says(it.port.to_string()),
        (None, None) => End::Ago(since),
    };
    let icon = if port.is_some() { Icon::Globe } else { Icon::Terminal };
    ui!(retain doc, at =>
        <div class="run-line" class:run-over={!there}>
            <div class="run-goes">{|doc: &mut Document, at| pages::leads(doc, at, false, |doc, at| sign(doc, at, icon), [name, second], end.clone(), to.clone())}</div>
            if let Some(stops) = stops {
                <button class="icon small run-does" title="Stop" aria-label={format!("Stop {name}")} on:click={stops}><i:{Icon::Stop}/></button>
            }
        </div>
    )
}
