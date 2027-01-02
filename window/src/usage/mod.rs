//! Recorded token activity and the independent limits reported by each plan.

pub mod pace;
#[cfg(test)]
pub mod tests;

use std::rc::Rc;

use chrono::{DateTime, Days, Local};
use nova_desk::{
    Extra, Limit, ModelUse as Model, Much, Series, Show,
    seats::{Beside, Join, Joins, Seat, Seats},
    words,
};
use nova_model::{Mark, Ms};
use stencil_ui::{Document, Event, NodeId, Sheet, sheet, ui};

use crate::areas::Area;
use crate::chart::{self, Line, Part, Plot, Read};
use crate::clock;
use crate::control;
use crate::float::Under;
use crate::marks;
use crate::news::News;
use crate::nova::Nova;
use crate::press::{press, soon};
use crate::rove::several;
use crate::start::Icon;
use crate::unroll::rolls;

pub const SHEET: Sheet = sheet!("usage.css");

/// So many stand in a list. When there are more, a few of them do until one asks for the rest.
const MOST: usize = 8;
const FEW: usize = 5;
/// So many cards show at once when there are more than `MOST`.
const PLANS: usize = 6;
const JOINS: (usize, usize) = (4, 3);
/// So many have a line of their own under that of all together.
const LINES: usize = 3;
/// Seconds after which the page says anew how long each stretch still goes.
const EVERY: f64 = 60.0;

#[derive(Default)]
struct Minute;

#[derive(Default)]
struct Provider {
    agent: String,
    /// The one that the pointer is on.
    points: String,
    range: Range,
    by: By,
    /// Which lists are shown to their end: "seats", "joins", "providers", "by models", "by days", or the models of an agent.
    whole: Vec<String>,
}

impl Provider {
    fn many(&self, list: &str, all: usize) -> usize {
        if all <= MOST { all } else { if list == "seats" { PLANS } else { FEW } }
    }

    fn is_whole(&self, list: &str) -> bool {
        self.whole.iter().any(|it| it == list)
    }

    fn turns(&mut self, list: &str) {
        if self.is_whole(list) {
            self.whole.retain(|it| it != list);
        } else {
            self.whole.push(list.into());
        }
    }

    /// Its models show, and those of the one before no longer. The same again: of nobody.
    fn chooses(&mut self, agent: &str) {
        let on = self.agent == agent;
        self.agent = if on { String::new() } else { agent.into() };
    }
}

fn opened(nova: &mut Nova) {
    look(nova);
    nova.act(|d| {
        d.ask_spent();
    });
}

/// It stands open: what is old is asked again by itself, and what is used while somebody works.
fn goes_on(nova: &mut Nova) {
    look(nova);
    if !nova.desk.running().is_empty() {
        nova.act(|d| d.ask_spent());
    }
}

/// Asks the makers of the plans, on every computer.
pub fn refresh(nova: &mut Nova) {
    minute(nova);
    nova.act(|d| {
        d.ask_plans();
        d.ask_spent();
    });
}

/// Somebody looks at the limits: they are asked again when they are old.
pub fn look(nova: &mut Nova) {
    minute(nova);
    nova.act(|d| d.plans_again());
}

pub fn minute(nova: &mut Nova) {
    nova.act(|d| d.wall(control::wall()));
    nova.my::<Minute>();
}

pub struct Page {
    at: NodeId,
    /// When it is drawn again though nothing came. Nothing before the first time.
    next: Option<f64>,
    /// When the last turn ended, and whether that was since what was used was asked.
    ended: Option<Ms>,
    late: bool,
}

impl Page {
    pub fn new(at: NodeId) -> Self {
        Self { at, next: None, ended: None, late: false }
    }

    /// The store knows what a turn used once it ended. While one question is on its way the next one waits for it.
    fn counts_again(&mut self, doc: &mut Document, nova: &Nova) {
        // A short turn begins and ends between two pictures, so who works says nothing. What rests was touched when it ended.
        let rests = nova.desk.things().filter(|it| !matches!(it.mark, Mark::Working { .. })).map(|it| it.touched).max();
        if self.ended != rests {
            self.late |= self.ended.is_some();
            self.ended = rests;
        }
        if self.late && !nova.unseen && !nova.desk.asks_spent() {
            self.late = false;
            soon(doc, |n| n.act(|d| d.ask_spent()));
        }
    }
}

impl Area for Page {
    fn draw(&mut self, doc: &mut Document, nova: &Nova, news: &News) {
        if news.any(|show| matches!(show, Show::List | Show::Thing(_) | Show::Computers)) {
            self.counts_again(doc, nova);
        }
        if !news.any(|show| matches!(show, Show::Computers | Show::Models | Show::Control))
            && !news.own::<Minute>()
            && !news.own::<Provider>()
        {
            return;
        }
        let its = nova.see::<Provider>();
        let Seats { plans, besides, joins } = nova.desk.seats();
        let (first, rest) = plans.split_at(its.many("seats", plans.len()));
        let nobody = plans.is_empty() && besides.is_empty() && joins.iter().all(|it| !signs_in(it));
        ui!(retain doc, self.at =>
            <div class="usage scrolls soft-end">
                <div class="usage-in">
                    <div class="usage-head"><h2>"Limits"</h2>if !plans.is_empty() { <button id="usage-again" class="icon" title="Refresh all" aria-label="Refresh all" on:click={press(refresh)}><i:refresh-cw/></button> }</div>
                    <div class="usage-seats digits">
                        if plans.is_empty() { <p class="usage-none">{if joins.iter().any(signs_in) { words::NO_PLAN_YET.into() } else { nova.desk.no_plan() }}</p> }
                        if !first.is_empty() { {|doc: &mut Document, at| cards(doc, at, nova, its, first, if rest.is_empty() { &joins[..] } else { &[] })} }
                        if !rest.is_empty() {
                            {|doc: &mut Document, at| rolls(doc, at, its.is_whole("seats"), |doc, at| ui!(retain doc, at =>
                                <div>{|doc: &mut Document, at| cards(doc, at, nova, its, rest, &[])}</div>
                            ))}
                            {|doc: &mut Document, at| more(doc, at, its, "seats", rest.len())}
                        }
                        if !joins.is_empty() && (first.is_empty() || !rest.is_empty()) { <section class="usage-plan usage-joins usage-wide" aria-label={ADD}>{|doc: &mut Document, at| add(doc, at, its, &joins, plans.is_empty())}</section> }
                        if !besides.is_empty() && !(plans.is_empty() && joins.is_empty()) { <p class="usage-besides"><span>"Also connected"</span>for it in besides.iter(), key = it.says.clone() { <span class="usage-beside-one">{|doc: &mut Document, at| beside(doc, at, it)}</span> }</p> }
                    </div>
                    if was_used(nova, nobody) { {|doc: &mut Document, at| activity(doc, at, nova)} }
                </div>
            </div>
        );
    }

    fn beat(&mut self, doc: &mut Document, nova: &Nova) -> Option<f64> {
        if nova.unseen || doc.occluded() {
            return None;
        }
        if self.next.is_none_or(|next| nova.clock + 0.001 >= next) {
            soon(doc, if self.next.is_none() { opened } else { goes_on });
            self.next = Some(nova.clock + EVERY);
        }
        self.next
    }
}

/// How high a card is, by its lines alone, in the measures of the sheet. What changes with a number is not in it, so that no
/// card goes to the other side for that.
fn high(it: &Seat) -> usize {
    let lines = |limits: &[Limit], extras: &[Extra]| {
        26 * (limits.len() + extras.len()) + groups(limits).iter().filter(|it| !it.0.is_empty()).count() * 28
    };
    let others = it.others.iter().map(|it| 28 + lines(&it.limits, &it.extras)).sum::<usize>();
    let all = lines(&it.limits, &it.extras) + others;
    all + if all == 0 { 48 } else { 62 }
}

/// All that there is to say stands in its head.
fn bare(it: &Seat) -> bool {
    it.limits.is_empty() && it.extras.is_empty() && it.others.is_empty() && it.no.is_empty()
}

/// Of a model with several stretches they stand together under its name. All others have none above them.
fn groups(all: &[Limit]) -> Vec<(&str, &[Limit])> {
    let name = |it: &Limit| if it.parts().1.is_empty() { 0 } else { it.parts().0.trim_end_matches(',').len() };
    let same = |a: &Limit, b: &Limit| a.name[..name(a)] == b.name[..name(b)];
    all.chunk_by(same).map(|all| (&all[0].name[..name(&all[0])], all)).collect()
}

/// Two columns, and each next card stands in the one that is less high by then. In a narrow window they are one again, by
/// the place that each has.
fn cards(doc: &mut Document, at: NodeId, nova: &Nova, its: &Provider, all: &[Seat], joins: &[Join]) -> NodeId {
    let (mut columns, mut ends) = ([vec![], vec![]], [0, 0]);
    for (place, it) in all.iter().map(Some).chain((!joins.is_empty()).then_some(None)).enumerate() {
        let to = usize::from(ends[1] < ends[0]);
        columns[to].push((place, it));
        ends[to] += it.map_or(0, high) + 12;
    }
    ui!(retain doc, at =>
        <div class="usage-plans">
            for (n, column) in columns.iter().enumerate(), key = n {
                <div class="usage-column">
                    for (place, it) in column.iter(), key = it.map_or(ADD, |it| &*it.id).to_owned() {
                        <section class="usage-plan" class:usage-joins={it.is_none()} style={format!("order: {place}")} aria-label={it.map_or(ADD.into(), |it| marks::listed(&[&it.name, &it.about]))}>{|doc: &mut Document, at| match it {
                            Some(it) => card(doc, at, nova, it),
                            None => add(doc, at, its, joins, false),
                        }}</section>
                    }
                </div>
            }
        </div>
    )
}

/// So many tokens in short, and to the last one for whoever points at it or hears it. Its digits roll where they stand.
fn count(doc: &mut Document, at: NodeId, much: u64) -> NodeId {
    let exact = words::exact(much);
    ui!(retain doc, at =>
        <span class="usage-count" title={exact.clone()} aria-label={exact.clone()}>{|doc: &mut Document, at| crate::count::draw(doc, at, &words::tokens(much))}</span>
    )
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Range {
    Day,
    #[default]
    Week,
    Month,
    Quarter,
}

const RANGES: [(Range, &str, &str); 4] = [
    (Range::Day, "usage-day", "24h"),
    (Range::Week, "usage-week", "7 days"),
    (Range::Month, "usage-month", "1 month"),
    (Range::Quarter, "usage-quarter", "90 days"),
];

/// Quarter-hour records allow a rolling 24 hours. Calendar days start at
/// local midnight, even when the clocks change during the selected period.
fn scale(now: i64, range: Range) -> Vec<DateTime<Local>> {
    let local = |at| DateTime::from_timestamp_millis(at).unwrap_or_default().with_timezone(&Local);
    if range == Range::Day {
        return (1..=24).rev().map(|n| local(now - n * 3_600_000)).collect();
    }
    let today = local(now).date_naive();
    let days = match range {
        Range::Month => (today - (today - chrono::Months::new(1))).num_days() as u64,
        Range::Quarter => 90,
        _ => 7,
    };
    (0..days)
        .rev()
        .map(|i| {
            let date = today - Days::new(i);
            (0..24)
                .find_map(|hour| date.and_hms_opt(hour, 0, 0)?.and_local_timezone(Local).earliest())
                .unwrap_or_else(|| local(date.and_time(chrono::NaiveTime::MIN).and_utc().timestamp_millis()))
        })
        .collect()
}

/// Of what the last list is.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum By {
    #[default]
    Models,
    Days,
}

/// What this bin of the scale is called: "13:00 to 14:00", "Saturday, Dec 27".
fn when(dates: &[DateTime<Local>], range: Range, n: usize) -> String {
    let now = n + 1 == dates.len();
    match range {
        Range::Day => {
            let ends = dates[n] + chrono::Duration::hours(1);
            let ends = if now { "now".into() } else { ends.format("%H:%M").to_string() };
            format!("{} to {ends}", dates[n].format("%H:%M"))
        }
        _ if now => "Today so far".into(),
        _ => dates[n].format("%A, %b %-d").to_string(),
    }
}

struct Kind {
    id: &'static str,
    name: &'static str,
    many: u64,
    /// Not all programs said it, so there was more. Of nothing: nobody did.
    misses: bool,
}

/// Those that there are, and those of which nobody said whether there are any. One alone says nothing that the sum does not.
fn kinds(it: &Much) -> Vec<Kind> {
    let kind = |id, name, many, misses| Kind { id, name, many, misses };
    let mut all = vec![
        kind("again", "Input from cache", it.again, it.misses.cached),
        kind("untold", "Input and output", it.untold, false),
        kind("read", "Input", it.read, false),
        kind("kept", "Written to cache", it.kept, it.misses.kept),
        // Where nobody told it apart it is in "Read and written".
        kind("wrote", "Output", it.wrote, it.misses.wrote && it.wrote > 0),
    ];
    all.retain(|it| it.many > 0 || it.misses);
    if all.len() > 1 { all } else { vec![] }
}

const NOT_TOLD: &str = "not reported";
const AT_LEAST: &str = "at least";

fn part_of(count: u64, sum: u64) -> String {
    match share(count, sum) {
        it if it > 0.0 && it < 0.05 => "<0.1%".into(),
        it => format!("{it:.1}%"),
    }
}

/// What nobody knows a price for is never nothing.
const NO_PRICE: &str = "no price";

/// The part of all and the cost, for whoever points at a row: a narrow one has no room for them.
fn tells(much: &Much, all: u64) -> String {
    let costs = much.costs().unwrap_or_else(|| NO_PRICE.into());
    format!("{}, {costs}{}", part_of(much.tokens(), all), without(much))
}

/// The cost is not of all of it.
fn without(much: &Much) -> String {
    if much.unpriced == 0 || much.costs().is_none() {
        return String::new();
    }
    format!(". Not included: {} tokens with no known price.", words::tokens(much.unpriced))
}

fn share(count: u64, sum: u64) -> f64 {
    count as f64 * 100.0 / sum.max(1) as f64
}

/// The line of the one that is chosen, or of all together with those of `own` under it.
fn plot(rows: &Rc<Vec<Series>>, index: usize, own: Vec<usize>, range: Range, dates: Vec<DateTime<Local>>) -> Plot {
    let line = |n: usize, ink| Line {
        values: rows[n].bins.iter().map(|it| Some(it.tokens() as f64)).collect(),
        ink,
        ..Line::default()
    };
    let steps = chart::steps(rows[0].bins.iter().map(Much::tokens).max().unwrap_or_default());
    let last = dates.len() - 1;
    let day = range == Range::Day;
    let pattern = match range {
        Range::Day => "%H:%M",
        Range::Week => "%a",
        _ => "%b %-d",
    };
    let label = |n: usize| match n {
        _ if n == last => if day { "Now" } else { "Today" }.to_string(),
        _ => dates[n].format(pattern).to_string(),
    };
    let ticks = if range == Range::Week { 6 } else { 4 };
    let at = chart::evenly(dates.len());
    let reads = {
        let (rows, dates, own) = (Rc::clone(rows), dates.clone(), own.clone());
        move |n: usize| Read {
            when: when(&dates, range, n),
            says: words::exact(rows[index].bins[n].tokens()),
            kinds: kinds(&rows[index].bins[n])
                .into_iter()
                .map(|it| {
                    let says = match words::tokens(it.many) {
                        _ if it.many == 0 => NOT_TOLD.into(),
                        many if it.misses => format!("{AT_LEAST} {many}"),
                        many => many,
                    };
                    Part { icon: None, ink: "", name: it.name.into(), says }
                })
                .collect(),
            parts: {
                let part = |it: &Series| Part {
                    icon: None,
                    ink: marks::ink(&it.agent),
                    name: it.name.clone(),
                    says: words::exact(it.bins[n].tokens()),
                };
                let mut parts: Vec<_> = own.iter().map(|at| part(&rows[*at])).collect();
                let rest = rows[0].bins[n].tokens() - own.iter().map(|at| rows[*at].bins[n].tokens()).sum::<u64>();
                if !own.is_empty() && rest > 0 {
                    parts.push(Part { icon: None, ink: "", name: "Others".into(), says: words::exact(rest) });
                }
                parts
            },
        }
    };
    Plot {
        name: format!("Tokens, {}", rows[index].name),
        high: 208,
        of: format!("{} {}", rows[index].agent, range as u8),
        long: if day { 1.0 } else { last as f64 },
        now: 0.0,
        lines: std::iter::once(line(index, ""))
            .chain(own.iter().map(|n| line(*n, marks::ink(&rows[*n].agent))))
            .collect(),
        top: steps.last().copied().unwrap_or(1) as f64,
        grid: steps.into_iter().map(|it| (it as f64, words::tokens(it))).collect(),
        names: (0..=ticks).map(|n| (last * n + ticks / 2) / ticks).map(|n| (at[n], label(n))).collect(),
        at,
        reads: Some(Rc::new(reads)),
    }
}

/// The line of this one comes forward, as long as the pointer is on it.
fn points(nova: &mut Nova, agent: &str) {
    if nova.see::<Provider>().points != agent {
        nova.my::<Provider>().points = agent.into();
    }
}

/// Shows the rest of a list, or no longer.
fn more(doc: &mut Document, at: NodeId, its: &Provider, list: &str, rest: usize) -> NodeId {
    let (id, whole, list) = (format!("usage-more-{}", list.replace(' ', "-")), its.is_whole(list), list.to_owned());
    ui!(retain doc, at =>
        <button id={id} class="act bare usage-more" aria-expanded={whole.to_string()} on:click={press(move |n| n.my::<Provider>().turns(&list))}>{if whole { "Show less".into() } else { format!("Show {rest} more") }}</button>
    )
}

/// How much of it was in Nova, and behind that what was elsewhere.
fn part(doc: &mut Document, at: NodeId, nova: f64, all: f64) -> NodeId {
    ui!(retain doc, at =>
        <div class="usage-full" aria-hidden="true">
            <div class="usage-out" style={format!("width: {all:.3}%")}></div>
            <div style={format!("width: {nova:.3}%")}></div>
        </div>
    )
}

/// Before the first number the lines above have said all there is. Whoever has no agent does not wait for one either.
fn was_used(nova: &Nova, nobody: bool) -> bool {
    let d = &nova.desk;
    d.usage_history(&[0]).len() > 1 || !nobody && (d.logs_read().is_some() || !d.spent_known())
}

fn activity(doc: &mut Document, at: NodeId, nova: &Nova) -> NodeId {
    let its = nova.see::<Provider>();
    let range = its.range;
    let dates = scale(nova.desk.now(), range);
    let starts: Vec<_> = dates.iter().map(DateTime::timestamp_millis).collect();
    let rows = Rc::new(nova.desk.usage_history(&starts));
    let known = nova.desk.spent_known();
    let place = |agent: &String| rows.iter().position(|it| it.agent == *agent).filter(|it| *it > 0);
    let index = place(&its.agent).unwrap_or(0);
    let sums: Vec<Much> = rows.iter().map(|it| it.bins.iter().copied().sum()).collect();
    let (all, sum, elsewhere, unsure) =
        (sums[0].tokens(), sums[index].tokens(), rows[index].elsewhere, rows[index].unsure);
    let own = match place(&its.points) {
        _ if index > 0 || rows.len() < 3 => vec![],
        Some(one) => vec![one],
        None => (1..rows.len()).take(LINES).collect(),
    };
    // Where all of it was says nothing that the sum does not. Of one that is chosen it stays, so that no line moves.
    let (whole, apart, unknown) = (all, rows[0].elsewhere, rows[0].unsure);
    let divides = [whole - apart, apart.saturating_sub(unknown), unknown].iter().filter(|it| **it > 0).count() > 1;
    let since = nova.desk.whole_from(starts[0]);
    let plot = (rows.len() > 1).then(|| plot(&rows, index, own, range, dates.clone()));
    let named = its.many("providers", rows.len() - 1);
    let one = |doc: &mut Document, at, n: usize| {
        provider(doc, at, its, &rows[n], &sums[n], all, n == index, rows.len() == 2, divides)
    };
    let cost = sums[index].costs();
    let of = if index > 0 { format!(", {}", rows[index].name) } else { String::new() };
    let missing = without(&sums[index]);
    let plan = format!("What this would cost at pay-per-use prices{}", if missing.is_empty() { "." } else { &missing });
    let here =
        if nova.desk.own_computers().len() > 1 { "elsewhere on your computers" } else { "elsewhere on this computer" };
    ui!(retain doc, at =>
        <section class="usage-week digits" aria-label="Tokens">
            <div class="usage-overview">
                <div class="usage-sum">
                    if sum > 0 { <b class="usage-total">{|doc: &mut Document, at| count(doc, at, sum)}</b><span>{format!("{}{of}", if sum == 1 { "token" } else { "tokens" })}</span> }
                </div>
                {|doc: &mut Document, at| several(doc, at, "Time", "several", RANGES.map(|(it, id, says)| (id.into(), says.into(), it)), range, |n, it| n.my::<Provider>().range = it)}
            </div>
            if cost.is_some() || nova.desk.logs_read().is_some() {
                <p class="usage-counts">
                    if let Some(cost) = &cost { <span class="usage-costs" title={plan}>{format!("{cost} at list prices")}</span> }
                    if let Some(read) = nova.desk.logs_read() { <span class="usage-reads">{format!("Reading the logs, {read}%")}</span> }
                </p>
            }
            if let Some(plot) = &plot {
                <div class="usage-chart">{|doc: &mut Document, at| chart::draw(doc, at, plot)}</div>
                if let Some(since) = &since { <p class="usage-counts usage-since" title="The agent had already deleted older logs">{format!("Complete since {since}")}</p> }
                {|doc: &mut Document, at| by_kind(doc, at, &sums[index])}
                if divides {
                    <p class="usage-counts usage-where">
                        if sum > elsewhere { <span class="usage-in-nova">{format!("{} in Nova", words::tokens(sum - elsewhere))}</span> }
                        if elsewhere > unsure { <span class="usage-elsewhere" title="From the agents' own logs">{format!("{} {here}", words::tokens(elsewhere - unsure))}</span> }
                        if unsure > 0 { <span class="usage-unsure" title="From older logs. Some may be counted twice">{format!("{} of unknown origin", words::tokens(unsure))}</span> }
                    </p>
                }
                <div class="usage-providers" on:pointerleave={|doc: &mut Document, _: &mut Event| soon(doc, |n| points(n, ""))}>
                    for (n, it) in rows.iter().enumerate().skip(1).take(named), key = it.agent.clone() { <div>{|doc: &mut Document, at| one(doc, at, n)}</div> }
                    if named + 1 < rows.len() {
                        {|doc: &mut Document, at| rolls(doc, at, its.is_whole("providers"), |doc, at| ui!(retain doc, at =>
                            <div>for (n, it) in rows.iter().enumerate().skip(1 + named), key = it.agent.clone() { <div>{|doc: &mut Document, at| one(doc, at, n)}</div> }</div>
                        ))}
                        {|doc: &mut Document, at| more(doc, at, its, "providers", rows.len() - 1 - named)}
                    }
                </div>
                {|doc: &mut Document, at| breakdown(doc, at, its, &rows, &dates, all)}
            } else if known && nova.desk.logs_read().is_none() {
                <p class="usage-none">{format!("No usage in the last {}.", ["24 hours", "7 days", "month", "90 days"][range as usize])}</p>
            }
        </section>
    )
}

/// All of it by its kinds. What was read again is nearly all, so the others have a least width, and the words say how much
/// each of them is.
fn by_kind(doc: &mut Document, at: NodeId, much: &Much) -> NodeId {
    let all = kinds(much);
    let thinks = share(much.thought, much.wrote);
    let of_it = (much.thought > 0 || much.misses.thought).then(|| match much.thought {
        0 => "thinking not reported".to_owned(),
        some if much.misses.thought => format!("{AT_LEAST} {} of it thinking", words::tokens(some)),
        some => format!("{} of it thinking", words::tokens(some)),
    });
    ui!(retain doc, at =>
        <div class="usage-kinds">
            if !all.is_empty() {
                <div class="usage-bar" aria-hidden="true">
                    for it in all.iter().filter(|it| it.many > 0), key = it.id {
                        <div class={format!("usage-is-{}", it.id)} style={format!("flex-grow: {:.3}", share(it.many, much.tokens()))}>
                            if it.id == "wrote" && much.thought > 0 { <div class="usage-is-thought" style={format!("width: {thinks:.3}%")}></div> }
                        </div>
                    }
                </div>
                <div class="usage-words">
                    for it in all.iter(), key = it.id {
                        <div class="usage-word">
                            <span><i class={format!("usage-is-{}", it.id)}></i>{it.name}</span>
                            <p>
                                if it.many == 0 { <span>{NOT_TOLD}</span> } else {
                                    if it.misses { <span>{AT_LEAST}</span> }
                                    <b>{|doc: &mut Document, at| count(doc, at, it.many)}</b>
                                }
                                if let Some(says) = of_it.as_ref().filter(|_| it.id == "wrote") { <span class="usage-thinks">if much.thought > 0 { <i class="usage-is-thought"></i> }{says}</span> }
                            </p>
                        </div>
                    }
                </div>
            }
        </div>
    )
}

/// What it costs, which part of all it is, and how many tokens. They stand under each other in every list.
fn numbers(doc: &mut Document, at: NodeId, much: &Much, all: u64) -> NodeId {
    let costs = much.costs();
    ui!(retain doc, at =>
        <span class="usage-numbers">
            <span class="usage-cost">{costs.as_deref().unwrap_or(NO_PRICE)}</span>
            <span class="usage-share">{part_of(much.tokens(), all)}</span>
            <span class="usage-amount">{|doc: &mut Document, at| count(doc, at, much.tokens())}</span>
        </span>
    )
}

/// One line of the last list: a model with the mark of its agent, or a day.
struct Each {
    agent: Option<String>,
    name: String,
    /// Who made the model.
    maker: &'static str,
    much: Much,
}

/// Every model of all agents, what was used most first, or every day on which something was, the last one first.
fn breakdown(
    doc: &mut Document,
    at: NodeId,
    its: &Provider,
    rows: &[Series],
    dates: &[DateTime<Local>],
    all: u64,
) -> NodeId {
    let (by, range) = (its.by, its.range);
    let (list, lines) = match by {
        By::Models => {
            let of = |it: &Series| {
                let line = |one: &Model| Each {
                    agent: Some(it.agent.clone()),
                    name: one.name.clone(),
                    maker: one.maker,
                    much: one.much,
                };
                it.models.iter().map(line).collect::<Vec<_>>()
            };
            let mut lines: Vec<_> = rows.iter().skip(1).flat_map(of).collect();
            lines.sort_by_key(|it| std::cmp::Reverse(it.much.tokens()));
            ("by models", lines)
        }
        By::Days => {
            let days = rows[0].bins.iter().enumerate().rev().filter(|it| it.1.tokens() > 0);
            let day = |(n, it): (usize, &Much)| Each { agent: None, name: when(dates, range, n), maker: "", much: *it };
            ("by days", days.map(day).collect())
        }
    };
    let most = lines.iter().map(|it| it.much.tokens()).max().unwrap_or_default();
    let (first, rest) = lines.split_at(its.many(list, lines.len()));
    let line = |doc: &mut Document, at, it: &Each| {
        ui!(retain doc, at =>
            <div class="usage-each" class:usage-of-day={it.agent.is_none()} title={format!("{}, {}", it.name, tells(&it.much, all))}>
                if let Some(agent) = &it.agent { <span class="usage-ink"><i:{marks::agent(agent)}/></span> }
                <span class="usage-made"><span class="usage-name fades">{&it.name}</span>if !it.maker.is_empty() { <span class="usage-more-of">{it.maker}</span> }</span>
                <div class="usage-full usage-beside" aria-hidden="true"><div style={format!("width: {:.3}%", share(it.much.tokens(), most))}></div></div>
                {|doc: &mut Document, at| numbers(doc, at, &it.much, all)}
            </div>
        )
    };
    let key = |it: &Each| format!("{} {}", it.agent.as_deref().unwrap_or_default(), it.name);
    let days = if range == Range::Day { "Hours" } else { "Days" };
    let choices = [("usage-by-models", "Models", By::Models), ("usage-by-days", days, By::Days)];
    ui!(retain doc, at =>
        <div class="usage-breakdown">
            {|doc: &mut Document, at| several(doc, at, "Group by", "several", choices.map(|(id, says, it)| (id.into(), says.into(), it)), by, |n, it| n.my::<Provider>().by = it)}
            for list in [list], key = list {
                <div class="usage-list" class:usage-to-end={rows.len() == 2}>
                    for it in first.iter(), key = key(it) { <div>{|doc: &mut Document, at| line(doc, at, it)}</div> }
                    if !rest.is_empty() {
                        {|doc: &mut Document, at| rolls(doc, at, its.is_whole(list), |doc, at| ui!(retain doc, at =>
                            <div>for it in rest.iter(), key = key(it) { <div>{|doc: &mut Document, at| line(doc, at, it)}</div> }</div>
                        ))}
                        {|doc: &mut Document, at| more(doc, at, its, list, rest.len())}
                    }
                </div>
            }
        </div>
    )
}

/// What one took, and under it its models once it is open. Those of an only one are the list below.
#[allow(clippy::too_many_arguments)]
fn provider(
    doc: &mut Document,
    at: NodeId,
    its: &Provider,
    it: &Series,
    much: &Much,
    all: u64,
    on: bool,
    only: bool,
    divides: bool,
) -> NodeId {
    // A line that is always whole says nothing, and its number is the sum above. That of an only one does when it has two parts.
    let (compares, sum) = (!only || divides, much.tokens());
    let named = its.many(&it.agent, it.models.len());
    let (first, rest) = it.models.split_at(named);
    let nova = if divides { sum - it.elsewhere } else { sum };
    let model = |doc: &mut Document, at, Model { name, much, .. }: &Model| {
        ui!(retain doc, at =>
            <div class="usage-model" title={format!("{name}, {}", tells(much, all))}>
                <span class="usage-name fades">{name.as_str()}</span>
                if it.models.len() > 1 { <div class="usage-full" aria-hidden="true"><div style={format!("width: {:.3}%", share(much.tokens(), all))}></div></div> } else { <span class="usage-alone"></span> }
                {|doc: &mut Document, at| numbers(doc, at, much, all)}
            </div>
        )
    };
    let over = it.agent.clone();
    ui!(retain doc, at =>
        <div>
            <button id={format!("usage-provider-{}", it.agent)} class="row usage-provider" class:on={on} aria-expanded={(!only).then(|| on.to_string())} disabled={only}
                title={tells(much, all)}
                on:pointerenter={move |doc: &mut Document, _: &mut Event| { let agent = over.clone(); soon(doc, move |n| points(n, &agent)) }}
                on:click={{ let agent = it.agent.clone(); press(move |n| n.my::<Provider>().chooses(&agent)) }}>
                <span class="usage-ink"><i:{marks::agent(&it.agent)}/></span>
                <span class="usage-who fades">{&it.name}</span>
                if compares {
                    {|doc: &mut Document, at| part(doc, at, share(nova, all), share(sum, all))}
                    {|doc: &mut Document, at| numbers(doc, at, much, all)}
                }
                if !only { <i:{Icon::ChevronDown12} class="small usage-opens"/> }
            </button>
            if !only { {|doc: &mut Document, at| rolls(doc, at, on, |doc, at| ui!(retain doc, at =>
                <div class="usage-models">
                    for (n, it) in first.iter().enumerate(), key = n { <div>{|doc: &mut Document, at| model(doc, at, it)}</div> }
                    if !rest.is_empty() {
                        {|doc: &mut Document, at| rolls(doc, at, its.is_whole(&it.agent), |doc, at| ui!(retain doc, at =>
                            <div>for (n, it) in rest.iter().enumerate(), key = n { <div>{|doc: &mut Document, at| model(doc, at, it)}</div> }</div>
                        ))}
                        {|doc: &mut Document, at| more(doc, at, its, &it.agent, rest.len())}
                    }
                </div>
            ))} }
        </div>
    )
}

/// All that one does with a provider, wherever it stands on this page.
fn dots(doc: &mut Document, at: NodeId, id: String, on: usize, key: &str, [name, says]: [&str; 2]) -> NodeId {
    let (key, name) = (key.to_owned(), name.to_owned());
    ui!(retain doc, at =>
        <button id={id.clone()} class="icon small usage-dots" title="More" aria-label={format!("More for {says}")} aria-haspopup="menu" on:click={press(move |n| control::accounts::choices(n, on, &key, &name, id.clone()))}><i:more-horizontal/></button>
    )
}

fn beside(doc: &mut Document, at: NodeId, it: &Beside) -> NodeId {
    ui!(retain doc, at =>
        <span><span>{&it.says}</span>{|doc: &mut Document, at| dots(doc, at, format!("beside-more-{}", it.key), it.at, &it.key, [&it.name, &it.says])}</span>
    )
}

/// Whose plan it is, how old its numbers are, and what is used of each stretch.
fn card(doc: &mut Document, at: NodeId, nova: &Nova, it: &Seat) -> NodeId {
    let name = marks::listed(&[&it.name, &it.about]);
    ui!(retain doc, at =>
        <div>
            <div class="usage-plan-head" class:usage-bare={bare(it)}>
                <span class="usage-ink"><i:{marks::agent(&it.agent)}/></span>
                <b>{&it.name}</b>
                if it.switches.is_some() { <span class="usage-uses" title="In use"><i:{Icon::Check12} class="small"/></span> }
                <span class="usage-about" title={if it.switches.is_some() { format!("{}, in use", it.about) } else { it.about.clone() }}>{&it.about}</span>
                <span class="usage-old" role={it.asks.then_some("status")}>if it.asks { "Checking" } else if !bare(it) { {|doc: &mut Document, at| clock::said(doc, at, it.said)} }</span>
                if let Some((on, account)) = &it.takes { <button id={format!("use-{}", it.id)} class="act bare usage-use" aria-label={format!("Use {}", account.name)} title={format!("Use {} from the next message on", account.name)} on:click={{
                    let (on, agent, account) = (*on, it.agent.clone(), account.clone());
                    press(move |n| control::accounts::uses_from_now(n, on, agent.clone(), &account))
                }}>"Use"</button> }
                {|doc: &mut Document, at| dots(doc, at, format!("plan-more-{}", it.id), it.at, &it.key, [&it.name, &name])}
            </div>
            <div class:usage-long={long(&it.limits)}>{|doc: &mut Document, at| stretches(doc, at, &it.limits)}</div>
            {|doc: &mut Document, at| extras(doc, at, &it.extras)}
            for (n, one) in it.others.iter().enumerate(), key = n {
                <div class="usage-theirs" class:usage-long={long(&one.limits)}><p><span>{&one.name}</span>if !one.about.is_empty() { <span class="usage-more-of">{&one.about}</span> }</p><div>{|doc: &mut Document, at| stretches(doc, at, &one.limits)}</div>{|doc: &mut Document, at| extras(doc, at, &one.extras)}</div>
            }
            if !it.no.is_empty() { <p class="usage-no">{&it.no}</p> }
        </div>
    )
}

/// Longer than a stretch of time is: the name of a model.
fn long(all: &[Limit]) -> bool {
    all.iter().any(|it| it.parts().1.is_empty() && it.name.len() > 8)
}

/// What it counts in a unit of its own: credits, requests, money.
fn extras(doc: &mut Document, at: NodeId, all: &[Extra]) -> NodeId {
    ui!(retain doc, at =>
        <div>
            for (n, one) in all.iter().enumerate(), key = n {
                <div class="usage-extra"><span class="fades" title={one.name.clone()}>{&one.name}</span><span class="usage-of">{&one.says}</span><span class="usage-until">{&one.until}</span></div>
            }
        </div>
    )
}

/// The name of a model may be cut, and never the stretch behind it, which tells it from the next one.
pub fn called(doc: &mut Document, at: NodeId, (name, stretch): (&str, &str)) -> NodeId {
    let whole = [name, stretch].join(" ");
    ui!(retain doc, at =>
        <span class="limit-name" title={whole.trim_end().to_owned()}><span class="fades">{name}</span>if !stretch.is_empty() { <span>{stretch}</span> }</span>
    )
}

/// What is used of each stretch.
fn stretches(doc: &mut Document, at: NodeId, all: &[Limit]) -> NodeId {
    ui!(retain doc, at =>
        <div>
            for (g, (model, all)) in groups(all).into_iter().enumerate(), key = g { <div class="usage-group">
            if !model.is_empty() { <p>{model}</p> }
            for (n, one) in all.iter().enumerate(), key = n {
                <div class="usage-limit" class:usage-nearly={one.nearly}>
                    {|doc: &mut Document, at| called(doc, at, (if model.is_empty() { &one.name } else { &one.stretch }, ""))}
                    {|doc: &mut Document, at| pace::bar(doc, at, one, "usage-full", true)}
                    <span class="usage-of" title={one.even.as_ref().map_or("Used", |it| &it.says).to_owned()}>{if one.anew { String::new() } else { format!("{}%", one.percent) }}</span>
                    <span class="usage-until">{if one.anew { "has reset" } else { &one.until }}</span>
                </div>
            }
            </div> }
        </div>
    )
}

const ADD: &str = "Add a provider";

fn signs_in(it: &Join) -> bool {
    matches!(it.does, Joins::SignsIn(..))
}

/// Who could answer too, each one press away. `alone`: there is no other card, so all of them show.
fn add(doc: &mut Document, at: NodeId, its: &Provider, all: &[Join], alone: bool) -> NodeId {
    let named = if alone || all.len() <= JOINS.0 { all.len() } else { JOINS.1 };
    let (first, rest) = all.split_at(named);
    ui!(retain doc, at =>
        <div>
            <div class="usage-plan-head"><span class="usage-ink"><i:plus/></span><b>{ADD}</b></div>
            <div class="usage-joined" class:usage-only={all.len() == 1}>for it in first.iter(), key = it.key.clone() { <div>{|doc: &mut Document, at| join(doc, at, it)}</div> }</div>
            if !rest.is_empty() {
                {|doc: &mut Document, at| rolls(doc, at, its.is_whole("joins"), |doc, at| ui!(retain doc, at =>
                    <div class="usage-joined">for it in rest.iter(), key = it.key.clone() { <div>{|doc: &mut Document, at| join(doc, at, it)}</div> }</div>
                ))}
                {|doc: &mut Document, at| more(doc, at, its, "joins", rest.len())}
            }
        </div>
    )
}

fn join(doc: &mut Document, at: NodeId, it: &Join) -> NodeId {
    let does = match it.does {
        Joins::SignsIn(..) => "Sign in",
        Joins::Installs(_) => "Install",
        Joins::Back => "Add",
    };
    let more = signs_in(it);
    let says = marks::listed(&[&it.name, &it.about]);
    ui!(retain doc, at =>
        <div class="usage-join-line">
        <button id={format!("joins-{}", it.key)} class="row usage-join" aria-label={format!("{does}: {}", marks::listed(&[&it.name, &it.about]))} on:click={{
            let it = it.clone();
            press(move |n| match &it.does {
                Joins::SignsIn(Some(account), _) => control::accounts::signs_in(n, it.at, &it.agent, account),
                Joins::SignsIn(None, _) if nova_desk::known::takes_others(&it.agent) => {
                    crate::first::offers(n, &it.agent, Under::Node(format!("joins-{}", it.key)));
                }
                Joins::SignsIn(None, command) | Joins::Installs(command) => crate::first::go(n, command),
                Joins::Back => n.act(|d| d.take_in(&it.agent)),
            })
        }}>
            <span class="usage-ink"><i:{marks::agent(&it.agent)}/></span>
            <span class="fades">{&it.name}if !it.about.is_empty() { <span class="usage-more-of">{&it.about}</span> }</span>
            <span class="usage-does">{does}</span>
        </button>
        if more { {|doc: &mut Document, at| dots(doc, at, format!("join-more-{}", it.key), it.at, &it.key, [&it.name, &says])} }
        </div>
    )
}
