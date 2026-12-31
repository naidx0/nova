//! Nova's own activity monitor: what takes the computer in front, first what belongs to Nova, and the plans. A press on a
//! number at the foot opens it there.

use nova_desk::{Fact, Limit, Meter, Show, Taker, View, memory, percent};
use nova_model::health::By;
use stencil_ui::{Document, ExitTransition, NodeId, ui};

use super::more::meter;
use super::{Busy, front};
use crate::areas::Area;
use crate::clock;
use crate::float::Under;
use crate::marks;
use crate::news::News;
use crate::nova::{HERE, Nova};
use crate::pages::{self, Stands};
use crate::press::{opens, press};
use crate::rove::several;
use crate::signs;
use crate::start::Icon;

pub(crate) const NAME: &str = "Activity";
const HIGHEST: &str = "Highest";
const TABS: [(&str, &str, Fact); 5] = [
    ("activity-processor", "Processor", Fact::Processor),
    ("activity-memory", "Memory", Fact::Memory),
    ("activity-disk", "Disk", Fact::Disk),
    ("activity-network", "Network", Fact::Network),
    ("activity-plans", "Plans", Fact::Plans),
];

/// What it is about, and whether the other programs and the pages are named.
#[derive(Default)]
pub(super) struct Shown {
    fact: Fact,
    provider: String,
    anchor: String,
    others: bool,
    pages: bool,
    /// Where the last one went that was there before: to the left is 1, to the right -1, and 0 is nowhere.
    way: i8,
}

fn place() -> Under {
    Under::Node("foot-says".into())
}

/// What it is about, while it is open.
pub fn fact(nova: &Nova) -> Option<Fact> {
    nova.is_open(NAME).then(|| nova.see::<Shown>().fact)
}

/// The same press again closes it, and one on another number leads there.
pub fn selected(nova: &Nova, to: Fact, agent: &str) -> bool {
    fact(nova) == Some(to) && (to != Fact::Plans || nova.see::<Shown>().provider == agent)
}

/// Keep the sheet over the last footer button pressed, even when its internal tab changes.
pub(crate) fn anchor(nova: &Nova) -> (&str, f32) {
    let shown = nova.see::<Shown>();
    (&shown.anchor, if shown.provider.is_empty() { 440.0 } else { 332.0 })
}

pub fn show(nova: &mut Nova, to: Fact, agent: &str, key: &str) {
    nova.my::<Shown>().anchor = format!("says-{key}");
    super::card::away(nova);
    let close = selected(nova, to, agent);
    let was = fact(nova);
    if was.is_none() {
        let shown = nova.my::<Shown>();
        (shown.others, shown.pages) = (false, false);
    }
    turn(nova, to);
    if was.is_none() {
        nova.my::<Shown>().way = 0;
    }
    if to == Fact::Plans {
        nova.my::<Shown>().provider = agent.to_owned();
    }
    if was.is_none() || close {
        nova.sheet(place(), NAME, |_, at, _| Box::new(Activity { at }));
    }
}

fn turn(nova: &mut Nova, to: Fact) {
    let state = nova.my::<Shown>();
    let place = |fact| TABS.iter().position(|it| it.2 == fact);
    state.way = place(to).cmp(&place(state.fact)) as i8;
    state.fact = to;
    state.provider.clear();
    if to == Fact::Plans {
        crate::usage::look(nova);
    }
}

struct Activity {
    at: NodeId,
}

impl Area for Activity {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        let about = |show: &Show| matches!(show, Show::Computers | Show::Takes | Show::Tabs | Show::List);
        let Shown { fact, others, pages, way, ref provider, .. } = *nova.see::<Shown>();
        if !news.any(about) && !news.own::<Busy>() && !news.own::<Shown>() && !(pages && news.own::<pages::Web>()) {
            return;
        }
        let (road, busy) = (front(nova), nova.see::<Busy>());
        // The pages stand in this window, so only the sum of this computer is theirs.
        let open = if road == HERE { pages::open(nova) } else { vec![] };
        let load = busy.of(road).filter(|_| fact != Fact::Plans);
        let runs = matches!(fact, Fact::Processor | Fact::Memory)
            .then(|| nova.desk.runs(road, fact))
            .flatten()
            .unwrap_or_default();
        let mut lines = load.map_or_else(Vec::new, |it| {
            let minute = (fact == Fact::Network).then(|| busy.minute(road)).flatten();
            nova.desk.activity_meters(road, fact, it, minute)
        });
        let first = (!lines.is_empty()).then(|| lines.remove(0));
        let capacity = if fact == Fact::Memory { load.map_or(0.0, |it| it.all) } else { 1.0 };
        let plot = busy.plot(road, fact, true);
        let ours = match fact {
            Fact::Processor => nova.desk.ours(road).map(|it| (super::OURS, percent(it[0]))).into_iter().collect(),
            Fact::Memory => nova.desk.memory_parts(road),
            _ => vec![],
        };
        // Beside the memory stand three numbers of Nova's already, and the line shows the highest one.
        let peak = busy.peak(road, fact).filter(|_| plot.is_some() && fact != Fact::Memory).map(|it| (HIGHEST, it));
        let side: Vec<(&'static str, String)> = ours.into_iter().chain(peak).collect();
        let full =
            load.and_then(|it| it.disk).filter(|_| fact == Fact::Disk).map(|[free, all]| 1.0 - free / all.max(0.1));
        let one = format!("{fact:?} {provider}");
        ui!(retain doc, self.at =>
            <div class="foot-sheet">
            <div class="foot-ground"><i class="glass foot-glass" aria-hidden="true"></i>
            <div class="foot-more foot-all digits" class:plan-only={!provider.is_empty()}>
                <div class="foot-slides" class:foot-ahead={way > 0} class:foot-back={way < 0}>
                for _ in [()], key = one.clone() {
                <div id="activity" class="foot-in foot-way scrolls" exit={ExitTransition::class("bye")}>
                    if fact == Fact::Plans { {|doc: &mut Document, at| plans(doc, at, nova, provider)} }
                    if let Some(first) = &first { {|doc: &mut Document, at| now(doc, at, first, &side, full)} }
                    if let Some(plot) = &plot { <div class="foot-past">{|doc: &mut Document, at| crate::chart::draw(doc, at, plot)}</div> }
                    for (n, one) in lines.iter().enumerate(), key = n { <div>{|doc: &mut Document, at| meter(doc, at, one)}</div> }
                    if fact == Fact::Disk && let Some(size) = nova.desk.clears(road) {
                        <button id="clears" class="act foot-clears" disabled={size.is_empty()} on:click={press(|n| { let road = front(n).to_owned(); n.act(|d| d.clear_disk(&road)); })}>{if size.is_empty() { "Clear previews".into() } else { format!("Clear previews, {size}") }}</button>
                    }
                    for one in &runs, key = format!("{:?}", one.by) { <div>{|doc: &mut Document, at| { let open = (one.by == By::Pages).then_some((&open[..], pages)); run(doc, at, nova, one, others, open, capacity) }}</div> }
                </div>
                }
                </div>
                if provider.is_empty() {
                    {|doc: &mut Document, at| several(doc, at, NAME, "several slides", TABS.map(|(id, name, it)| (id.into(), name.into(), it)), fact, turn)}
                }
            </div>
            </div>
            </div>
        );
    }

    fn fit(&mut self, doc: &mut Document, nova: &Nova) {
        let ground = doc.query_all_in(self.at, ".foot-ground").ok().and_then(|it| it.first().copied());
        if let Some(ground) = ground {
            super::ground::goes_along(doc, ground, nova.larger());
        }
    }
}

/// What it is about, how much that is now, and beside it what of that is Nova's and how much it was at the most.
fn now(doc: &mut Document, at: NodeId, it: &Meter, side: &[(&'static str, String)], full: Option<f32>) -> NodeId {
    let (much, of) = it.words.split_at(it.words.find(" of ").unwrap_or(it.words.len()));
    ui!(retain doc, at =>
        <div class="foot-now">
            <div><p>{&it.name}</p><p class="foot-much"><b>{|doc: &mut Document, at| crate::count::awake(doc, at, much)}</b><span>{of}</span></p></div>
            <dl>for (name, says) in side.iter(), key = *name { <div><dt class:foot-ours={*name != HIGHEST}>{*name}</dt><dd>{|doc: &mut Document, at| crate::count::awake(doc, at, says)}</dd></div> }</dl>
            if let Some(full) = full { <div class="foot-line" aria-hidden="true"><div style={format!("width: {:.1}%", full.clamp(0.012, 1.0) * 100.0)}></div></div> }
        </div>
    )
}

fn share(doc: &mut Document, at: NodeId, it: &Taker, capacity: f32) -> NodeId {
    let part = if capacity > 0.0 { (it.amount / capacity).clamp(0.0, 1.0) } else { 0.0 };
    ui!(retain doc,at => <span class="foot-share" aria-hidden="true"><i style={format!("width:{:.2}%",part*100.0)}></i></span>)
}

/// Whose it is with its number, and under it what belongs to it.
fn run(
    doc: &mut Document,
    at: NodeId,
    nova: &Nova,
    it: &Taker,
    others: bool,
    pages: Option<(&[Stands], bool)>,
    capacity: f32,
) -> NodeId {
    let thing = if let By::Session(thing) = it.by { Some(thing) } else { None };
    let strangers = matches!(it.by, By::Other(_)) && !it.inside.is_empty();
    let sign = match it.by {
        By::Nova => Icon::Processor,
        By::Pages => Icon::Globe,
        By::Session(thing) => nova.desk.pick_of(thing).map_or(Icon::MessageSquare, |it| marks::agent(&it.agent)),
        _ => Icon::Grid,
    };
    let pages = pages.filter(|it| !it.0.is_empty());
    let unfolds = if strangers { Some(others) } else { pages.map(|it| it.1) };
    let pressable = thing.is_some() || unfolds.is_some();
    // Also one that waits for its plan, as everywhere else.
    let works = thing.filter(|it| nova.desk.running().contains(it) || nova.desk.waits_for_plan(*it).is_some());
    let inner = |doc: &mut Document, at: NodeId| {
        ui!(retain doc, at =>
            <div>for one in it.inside.iter(), key = format!("{:?}", one.by) {
                <div class="foot-run foot-inner"><span class="fades">{&one.name}</span>
                    if let By::Job { thing, job } = one.by {
                        <button class="icon small" title="Stop" aria-label={format!("Stop {}", one.name)} on:click={press(move |n| n.act(|d| d.turn_job(thing, job, false)))}><i:{Icon::Stop}/></button>
                    }
                    <b>{|doc: &mut Document, at| crate::count::awake(doc, at, &one.words)}</b>
                </div>
            }</div>
        )
    };
    ui!(retain doc, at =>
        <div role="group" aria-label={&it.name}>
            if pressable {
                <div class="foot-with"><button class="row foot-run" aria-expanded={unfolds.map(|it| it.to_string())} on:click={opens(move |n| match thing {
                    Some(thing) => { n.shut(); n.act(|d| d.go(View::Thing(thing))); }
                    None if strangers => n.my::<Shown>().others ^= true,
                    None => n.my::<Shown>().pages ^= true,
                })}><i:{sign}/><span class="fades">{&it.name}</span>{|doc:&mut Document,at|share(doc,at,it,capacity)}<b>{|doc: &mut Document, at| crate::count::awake(doc, at, &it.words)}</b></button>
                if let Some(thing) = works {
                    <button class="icon small" title="Stop" aria-label={format!("Stop {}", it.name)} on:click={press(move |n| n.act(|d| d.stop(thing)))}><i:{Icon::Stop}/></button>
                }</div>
            } else {
                <p class="foot-run">if it.by == By::Nova { {|doc: &mut Document, at| signs::nova(doc, at, nova, 16)} } else { <i:{sign}/> }<span class="fades">{&it.name}</span>{|doc:&mut Document,at|share(doc,at,it,capacity)}<b>{|doc: &mut Document, at| crate::count::awake(doc, at, &it.words)}</b></p>
            }
            if strangers { {|doc: &mut Document, at| crate::unroll::rolls(doc, at, others, inner)} } else { {|doc: &mut Document, at| inner(doc, at)} }
            if let Some((all, open)) = &pages {
                {|doc: &mut Document, at| crate::unroll::rolls(doc, at, *open, |doc, at| ui!(retain doc, at => <div>for one in all.iter(), key = one.thing { <div>{|doc: &mut Document, at| page(doc, at, one)}</div> }</div>))}
            }
        </div>
    )
}

/// An open page: a press goes there. What its program takes of the processor nobody knows.
fn page(doc: &mut Document, at: NodeId, it: &Stands) -> NodeId {
    let thing = it.thing;
    ui!(retain doc, at =>
        <div class="foot-with">
            <button class="row foot-run foot-inner" title={&it.name} on:click={opens(move |n| { n.shut(); n.act(|d| d.go(View::Thing(thing))); })}>
                <span class="fades">{&it.name}</span>
                if let Some(by) = &it.by { <span class="foot-by fades">{by}</span> }
                <b>{|doc: &mut Document, at| crate::count::awake(doc, at, &it.weighs.map(memory).unwrap_or_default())}</b>
            </button>
            <button class="icon small" title="Close" aria-label={format!("Close {}", it.name)} on:click={press(move |n| pages::close(n, thing))}><i:{Icon::X}/></button>
        </div>
    )
}

fn plans(doc: &mut Document, at: NodeId, nova: &Nova, provider: &str) -> NodeId {
    let mut plans = nova.desk.plan_limits();
    plans.retain(|it| provider.is_empty() || it.agent == provider);
    // Whose they are is said once, and the names of the accounts stand under each other.
    let again = |n: usize| n > 0 && plans[n - 1].agent == plans[n].agent;
    ui!(retain doc, at =>
        <div>
            if plans.is_empty() { <p class="foot-none">{nova.desk.no_plan()}</p> }
            for (n, it) in plans.iter().enumerate(), key = n {
                <section>
                    <h3>
                        if let Some(icon) = marks::maker(&it.agent) { <span class="foot-maker">if !again(n) || it.account.is_none() { <i:{icon}/> }</span> }
                        <span class="foot-named">{match &it.account { Some(account) if again(n) => account.clone(), Some(account) => format!("{}, {account}", it.name), None => it.name.clone() }}</span><span class="foot-when">{|doc: &mut Document, at| { let plan = it.clone(); clock::tells(doc, at, it.at, move |ms| plan.about(ms)) }}</span>
                    </h3>
                    for (i, one) in it.limits.iter().map(used).enumerate(), key = i { <div>{|doc: &mut Document, at| meter(doc, at, &one)}</div> }
                </section>
            }
        </div>
    )
}

fn used(it: &Limit) -> Meter {
    let under = it.until.chars().next().map(|first| first.to_uppercase().to_string() + &it.until[first.len_utf8()..]);
    Meter {
        name: it.name.clone(),
        words: format!("{}% used", it.percent),
        part: Some(f32::from(it.percent) / 100.0),
        under,
        limit: Some(it.clone()),
        ..Meter::default()
    }
}
