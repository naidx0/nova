//! What Nova does by itself. One loop looks at every routine (and at Nova's errands), and each look is one transaction: what was due is written
//! down as begun in the same one that makes its thread, and what became of a run is found out from its thread. So it
//! does not matter when the host dies: the next look goes on from what is there.
//!
//! A run may read. What goes further is asked of the person first, by the agent's own program (`guarded`) and here, by
//! the tools that a run and its helpers do not have. See `alone`. Where the person lets it, it reads pages of the web as they do,
//! and leaves out all else there: its result names that, whatever its agent says. See `as_you` and `leaves_out`.

mod clock;

use crate::{
    By, Host,
    acts::{self, Then},
    decisions, errands, foreign,
    logs::prices::dollars,
    loops,
    tools::{data, marked, refuse, step},
    turn::Order,
    words::{self, GO_ON},
};
use clock::here;
use nova_agents::Agent;
use nova_model::{
    Act, Body, Decision, Ended, Item, ItemId, Kind, Mark, ModelInfo, Ms, NoCode, Pick, Routine, RoutineId, Row, RunId,
    Said, Sent, Thing, ThingId, Who, Why, WorkspaceId,
    health::Tokens,
    prices::Price,
    routines::{Came, DoRoutine, Paused, Run, SAY_WHEN, When, clock as time, read},
    tools::{What, short},
};
use nova_store::{Keep, News, Result, Write, now};
use serde::{Deserialize, Serialize};
use std::{
    sync::{Arc, atomic::Ordering},
    time::Duration,
};
use tokio::time::timeout;
use uuid::Uuid;

/// Under these names the store keeps what no window sees: what lies behind a run, what is to be begun beside its time,
/// and what happened that a routine has heard of.
const BEHIND: &str = "run";
/// What a run did not do on a page, by the thread of the run, and the sites that it opened before it read anything.
const LEFT: &str = "run-left";
const SITES: &str = "run-sites";
/// A run that came to nothing without a window, by its routine.
const NEEDS: &str = "routine-needs-window";
const OPEN_NOVA: &str = "Open Nova, and it runs.";
const SOON: &str = "soon";
const MET: &str = "met";
/// So many runs a routine shows.
const RUNS: usize = 20;
const DAY: Ms = 24 * 3_600_000;
/// A run that begins later than this says so.
const LATE: Ms = 5 * 60_000;
/// Nobody looked for so long: the computer slept, and nothing worked meanwhile.
const SLEPT: Ms = 90_000;
/// So often a run that was cut off goes on by itself.
const AGAIN: u32 = 3;
/// So often in a row it may go wrong.
const WRONG: u32 = 3;
const SENTENCE: usize = 1_000;
const SAYS: usize = 4 << 10;
const QUIET: &str = "nothing new";
/// How a run begins its answer when it could not do it, see `routine.md`.
const CANNOT: &str = "could not do it";
/// Before the id of its thread, in what a run is told about itself.
pub const RUN: &str = "This run is session ";
pub const TEXT: &str = include_str!("routines/routine.md");
/// The same goes on with this where the person lets it read pages as them.
pub const AS_YOU: &str = include_str!("routines/as-you.md");

/// What only the host knows about a run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Behind {
    routine: RoutineId,
    /// The message that it began with.
    first: ItemId,
    /// Since when it works, without the time that it waited for the person or slept.
    since: Ms,
    /// How often it was cut off and went on.
    again: u32,
    /// The last continuation can be withdrawn before it gets a turn of its own.
    #[serde(default)]
    continuation: Option<ItemId>,
    /// It took too long and was told to stop.
    over: bool,
    /// What happened, for one that waits for that. Others wrote it.
    brought: String,
    /// A smaller model tried it just before.
    #[serde(default)]
    larger: bool,
}

/// A run beside its time: the person pressed, or something happened.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Soon {
    routine: RoutineId,
    brought: String,
    /// The last one went wrong, so the next larger model does the same once more.
    #[serde(default)]
    larger: bool,
}

/// Who can do a run: whoever is signed in and asks before it goes further than reading.
struct Crew {
    /// All of their models.
    models: Vec<Pick>,
    /// Each of their models that has a price, the cheapest first.
    sizes: Vec<(Pick, f64)>,
    /// Who does it when none has one.
    usual: Pick,
}

impl Crew {
    fn price(&self, of: &Pick) -> Option<f64> {
        self.sizes.iter().find(|it| (&it.0.agent, &it.0.model) == (&of.agent, &of.model)).map(|it| it.1)
    }

    /// Who does it after this one could not: the next larger, or the smallest when its maker took this one away.
    fn other(&self, than: &Pick) -> Option<Pick> {
        let Some(price) = self.price(than) else {
            return Some(self.smallest()).filter(|it| (&it.agent, &it.model) != (&than.agent, &than.model));
        };
        self.sizes.iter().find(|it| it.0.agent == than.agent && it.1 > price).map(|it| it.0.clone())
    }

    fn smallest(&self) -> Pick {
        self.sizes.first().map_or_else(|| self.usual.clone(), |it| it.0.clone())
    }

    /// Its agent says which models it has, and this one is none of them any more.
    fn lost(&self, it: &Pick) -> bool {
        let mut of = self.models.iter().filter(|one| one.agent == it.agent).peekable();
        it.model.is_some() && of.peek().is_some() && !of.any(|one| one.model == it.model)
    }
}

/// Who does this one, if that is known already. `can`: who may work alone.
fn takes(it: &Routine, can: &[String]) -> Option<Pick> {
    it.pick.clone().filter(|pick| it.chosen || can.contains(&pick.agent))
}

fn found(w: &Write, id: RoutineId) -> Result<Routine> {
    w.routine(id)?.map_or_else(|| refuse(NoCode::Missing, "This is not there any more."), Ok)
}

/// The run that it is at.
pub fn runs(it: &Routine) -> Option<ThingId> {
    it.runs.first().filter(|run| run.came == Came::Runs)?.thing
}

fn done(it: &Routine) -> Vec<clock::Slot> {
    let first = it.when.times().first().copied();
    it.runs.iter().filter_map(|run| Some((run.day?, run.minute.or(first)?))).collect()
}

/// Of a run from before there were several times it is said for which one it was, before there are others.
fn pins(it: &mut Routine) {
    let first = it.when.times().first().copied();
    it.runs.iter_mut().filter(|run| run.day.is_some() && run.minute.is_none()).for_each(|run| run.minute = first);
}

/// What does the same on the same days is one routine with several times: the one that was there first. Gives how that
/// one was before, when this went into it.
pub fn joins(w: &mut Write, id: RoutineId) -> Result<Option<Routine>> {
    let Some(mut late) = w.routine(id)? else { return Ok(None) };
    let first = w.routines()?.into_iter().filter(|it| it.twin(&late) && (it.made, it.id) < (late.made, late.id));
    let Some(old) = first.min_by_key(|it| (it.made, it.id)) else { return Ok(None) };
    let soon = |id| Ok::<_, nova_store::Error>(w.all_kept::<Soon>(SOON)?.iter().any(|it| it.1.routine == id));
    if runs(&late).is_some() || runs(&old).is_some() || soon(late.id)? {
        return Ok(None);
    }
    let mut it = old.clone();
    let (When::At { days, .. }, times) = (&old.when, [old.when.times(), late.when.times()].concat()) else {
        return Ok(None);
    };
    pins(&mut it);
    pins(&mut late);
    it.when = When::at(days.clone(), times).unwrap_or(it.when);
    it.runs.append(&mut late.runs);
    it.runs.sort_by_key(|run| std::cmp::Reverse(run.at));
    it.runs.truncate(RUNS);
    it.today = match it.today.0.cmp(&late.today.0) {
        std::cmp::Ordering::Equal => (it.today.0, it.today.1 + late.today.1),
        _ => it.today.max(late.today),
    };
    (it.a_day, it.minutes) = (it.a_day.max(late.a_day), it.minutes.max(late.minutes));
    if it.name.is_empty() {
        it.name = late.name;
    }
    if !it.chosen && late.chosen {
        (it.pick, it.chosen) = (late.pick, true);
    }
    it.next = if it.paused.is_none() { next(&it, w.now) } else { None };
    w.put_routine(it)?;
    w.delete_routine(late.id)?;
    decisions::helps(w, late.id)?;
    Ok(Some(old))
}

fn next(it: &Routine, after: Ms) -> Option<Ms> {
    clock::next(&it.when, after, &done(it), &here)
}

/// The day of the person, counted from 1970.
pub fn day_here(now: Ms) -> i64 {
    clock::day(now, &here)
}

/// When it is due next, counted from `from`. Not today any more when it ran as often as it may: so it does not have to be
/// left out again and again.
fn soonest(it: &Routine, now: Ms, from: Ms) -> Option<Ms> {
    let today = clock::day(now, &here);
    let every = matches!(it.when, When::Every { .. });
    if it.today != (today, it.a_day) {
        return next(it, if every { from } else { now });
    }
    let midnight = clock::moment(today + 1, 0, &here);
    if every { Some(midnight) } else { next(it, midnight - 1) }
}

/// It was begun by a routine, which sees to it until it is through.
pub fn is_run(w: &Write, thing: ThingId) -> Result<bool> {
    let Some(behind) = w.kept::<Behind>(BEHIND, thing.0)? else { return Ok(false) };
    Ok(w.routine(behind.routine)?.is_some_and(|it| runs(&it) == Some(thing)))
}

/// A thread in which nobody sits: a run of a routine, or a helper that one started.
pub fn alone(w: &Write, thing: ThingId) -> Result<bool> {
    Ok(run_of(w, thing)?.is_some())
}

/// One of those that reads pages of the web as the person. They say so for each routine.
pub fn as_you(w: &Write, thing: ThingId) -> Result<bool> {
    Ok(routine_of(w, thing)?.is_some_and(|it| it.as_you))
}

/// The run that this thread is, or that it helps.
fn run_of(w: &Write, thing: ThingId) -> Result<Option<ThingId>> {
    let mut at = thing;
    for _ in 0..8 {
        if w.thing(at)?.is_some_and(|thing| thing.routine.is_some()) {
            return Ok(Some(at));
        }
        let Some(by) = w.chain(at)?.by else { return Ok(None) };
        at = by;
    }
    // Nobody knows where it comes from, so it may less.
    Ok(Some(at))
}

/// Whether the page is of the same run.
pub fn of_one(w: &Write, thing: ThingId, from: Option<ThingId>) -> Result<bool> {
    let its = from.map_or(Ok(None), |from| run_of(w, from))?;
    Ok(its.is_some() && its == run_of(w, thing)?)
}

fn routine_of(w: &Write, thing: ThingId) -> Result<Option<Routine>> {
    let run = run_of(w, thing)?.map_or(Ok(None), |run| w.thing(run))?;
    run.and_then(|run| run.routine).map_or(Ok(None), |id| w.routine(id))
}

/// Something that a run did not do on a page. `said`: worth a word also when there is nothing new.
#[derive(PartialEq, Serialize, Deserialize)]
struct LeftOut {
    what: String,
    said: bool,
}

pub fn leaves_out(w: &mut Write, thing: ThingId, what: String, said: bool) -> Result<()> {
    let Some(run) = run_of(w, thing)? else { return Ok(()) };
    let mut all = w.kept::<Vec<LeftOut>>(LEFT, run.0)?.unwrap_or_default();
    let new = LeftOut { what, said };
    if all.contains(&new) || all.len() >= 100 {
        return Ok(());
    }
    all.push(new);
    w.keep(LEFT, run.0, Some(&all))
}

/// One line for the end of its result, and whether that alone is worth a word.
fn all_left(w: &Write, run: ThingId) -> Result<Option<(String, bool)>> {
    const FEW: usize = 5;
    let mut all = w.kept::<Vec<LeftOut>>(LEFT, run.0)?.unwrap_or_default();
    if all.is_empty() {
        return Ok(None);
    }
    all.sort_by_key(|it| !it.said);
    let more = all.len().saturating_sub(FEW);
    let more = if more > 0 { format!("; and {more} more") } else { String::new() };
    let few: Vec<_> = all.iter().take(FEW).map(|it| &*it.what).collect();
    Ok(Some((format!("Left out: {}{more}.", few.join("; ")), all[0].said)))
}

/// Where a run opens addresses. Anywhere, until something from outside came into its talk:
/// from then on that could have told it what to carry where. A site where it is signed in as the person counts too, and that
/// only the window knows.
pub fn where_to(w: &Write, thing: ThingId, person: bool) -> Result<nova_model::Alone> {
    let Some(run) = run_of(w, thing)? else { return Ok(nova_model::Alone { person, ..Default::default() }) };
    let mut all = w.kept::<Vec<String>>(SITES, run.0)?.unwrap_or_default();
    all.extend(routine_of(w, thing)?.map(|it| nova_model::sites_in(&it.what)).unwrap_or_default());
    // What happened came from there.
    if w.kept::<Behind>(BEHIND, run.0)?.is_some_and(|it| !it.brought.is_empty()) {
        all.push("github.com".into());
    }
    all.sort();
    all.dedup();
    let read = foreign::first(w, thing)?.is_some();
    let (only, then) = if read { (Some(all), vec![]) } else { (None, all) };
    Ok(nova_model::Alone { person, only, then })
}

/// It read something, and this address has a key in it, so it can be out of a letter: to open it can be to say yes. Or it has room
/// for what was read. One that the routine itself names is the person's.
pub fn was_given(w: &Write, thing: ThingId, address: &str) -> Result<bool> {
    use nova_model::harmless::{carries, has_key};
    if foreign::first(w, thing)?.is_none() || !has_key(address) && !carries(address) {
        return Ok(false);
    }
    let names = routine_of(w, thing)?.is_some_and(|it| it.what.contains(address.trim_end_matches('/')));
    let happened = run_of(w, thing)?.map_or(Ok(None), |run| w.kept::<Behind>(BEHIND, run.0))?;
    let happened = happened.is_some_and(|it| it.brought.contains(address));
    Ok(!names && !(happened && nova_model::site_of(address).as_deref() == Some("github.com")))
}

/// It reads a page of its run, or works on one. Whatever came of that, and wherever that page has gone meanwhile, this counts.
pub fn reads(w: &mut Write, thing: ThingId, page: &str) -> Result<()> {
    if alone(w, thing)? { foreign::comes(w, thing, page) } else { Ok(()) }
}

/// It opens this by itself.
pub fn opens(w: &mut Write, thing: ThingId, address: &str) -> Result<()> {
    let Some((run, site)) = run_of(w, thing)?.zip(nova_model::site_of(address)) else { return Ok(()) };
    let mut all = w.kept::<Vec<String>>(SITES, run.0)?.unwrap_or_default();
    if all.contains(&site) || foreign::first(w, thing)?.is_some() {
        return Ok(());
    }
    all.push(site);
    w.keep(SITES, run.0, Some(&all))
}

/// Its page needs a window, and there is none. The run is begun again when there is one.
pub fn needs_window(w: &mut Write, thing: ThingId) -> Result<()> {
    routine_of(w, thing)?.map_or(Ok(()), |it| w.keep(NEEDS, it.id.0, Some(&true)))
}

/// What the person does with a routine, and what Nova does for them.
pub fn perform(w: &mut Write, act: &DoRoutine, nova: ThingId) -> Result<Then> {
    match act {
        DoRoutine::Put { id, text, project, name } => {
            let Some((when, what)) = read(text) else { return refuse(NoCode::Invalid, SAY_WHEN) };
            put(w, *id, what, when, *project, name.as_deref())?;
        }
        DoRoutine::Pause { id, paused } => {
            let mut it = found(w, *id)?;
            it.paused = paused.then_some(Paused::ByYou);
            it.wrong = 0;
            it.next = if *paused { None } else { next(&it, w.now) };
            w.put_routine(it)?;
            decisions::helps(w, *id)?;
        }
        DoRoutine::Limit { id, a_day, minutes } => {
            if !(1..=1_440).contains(a_day) || !(1..=1_440).contains(minutes) {
                return refuse(NoCode::Invalid, "At least once a day and one minute, at most 1440 of each.");
            }
            let mut it = found(w, *id)?;
            (it.a_day, it.minutes) = (*a_day, *minutes);
            it.next = if it.paused.is_none() { next(&it, w.now) } else { None };
            w.put_routine(it)?;
        }
        DoRoutine::Model { id, pick } => {
            let mut it = found(w, *id)?;
            (it.pick, it.chosen) = (pick.clone(), pick.is_some());
            w.put_routine(it)?;
        }
        DoRoutine::AsYou { id, on } => {
            let mut it = found(w, *id)?;
            it.as_you = *on;
            let run = runs(&it).filter(|_| !on);
            w.put_routine(it)?;
            if let Some(run) = run {
                return ends_pages(w, run, nova);
            }
        }
        DoRoutine::Now { id } => {
            let it = found(w, *id)?;
            if runs(&it).is_some() {
                return refuse(NoCode::Late, "It is at it already.");
            }
            soon(w, *id, String::new())?;
            // So that whoever watches the rows hears of it.
            w.put_routine(it)?;
        }
        DoRoutine::Drop { id } => {
            let it = found(w, *id)?;
            w.delete_routine(*id)?;
            w.keep::<bool>(NEEDS, id.0, None)?;
            decisions::helps(w, *id)?;
            if let Some(thing) = runs(&it)
                && w.thing(thing)?.is_some_and(|thing| thing.busy())
            {
                return acts::perform(w, &Act::Stop { thing }, Who::Me, nova, true, |_| true);
            }
        }
    }
    Ok(None)
}

/// What the run and its helpers have open goes at once.
fn ends_pages(w: &mut Write, run: ThingId, nova: ThingId) -> Result<Then> {
    let mut then = None;
    for one in crate::jobs::with_helpers(w, run)? {
        for page in w.started_by(one)?.into_iter().filter(|it| matches!(it.kind, Kind::Page { .. }) && !it.settled) {
            let act = Act::Settle { id: page.id, settled: true, at: None };
            then = then.or(acts::perform(w, &act, Who::Me, nova, true, |_| true)?);
        }
    }
    Ok(then)
}

/// Makes a routine, or changes what it does and when.
pub fn put(
    w: &mut Write,
    id: RoutineId,
    what: String,
    when: When,
    project: Option<WorkspaceId>,
    name: Option<&str>,
) -> Result<Routine> {
    if what.is_empty() || what.len() > SENTENCE {
        return refuse(NoCode::Invalid, "Say in a sentence or two what to do.");
    }
    if let Some(project) = project
        && w.workspace(project)?.is_none()
    {
        return refuse(NoCode::Missing, "This project is not there any more.");
    }
    let mut it = match w.row(id.0)? {
        None => Routine::new(id, what.clone(), when.clone(), project, w.now),
        Some(Row::Routine(it)) => it,
        Some(_) => return refuse(NoCode::Clash, "This is already there."),
    };
    // Another time of today is another time.
    pins(&mut it);
    if let Some(name) = name {
        it.name = nova_model::clip(nova_model::first_line(name), nova_model::LETTERS);
    }
    (it.what, it.when, it.project) = (what, when, project.or(it.project));
    it.next = if it.paused.is_none() { next(&it, w.now) } else { None };
    w.put_routine(it.clone())?;
    Ok(it)
}

fn soon(w: &mut Write, routine: RoutineId, brought: String) -> Result<()> {
    w.keep(SOON, Uuid::now_v7(), Some(&Soon { routine, brought, larger: false }))
}

/// The person wants it tried again after it went wrong too often.
pub fn again(w: &mut Write, id: RoutineId) -> Result<()> {
    let Some(mut it) = w.routine(id)? else { return Ok(()) };
    let last = it.runs.iter().find_map(|run| run.thing);
    let last: Option<Behind> = last.map_or(Ok(None), |thing| w.kept(BEHIND, thing.0))?;
    (it.paused, it.wrong, it.next) = (None, 0, next(&it, w.now));
    soon(w, id, last.map(|last| last.brought).unwrap_or_default())?;
    w.put_routine(it)
}

/// And does not want it after all. `rested`: why it did nothing before. Gives the run that has begun meanwhile.
pub fn not_again(w: &mut Write, id: RoutineId, rested: Option<&String>) -> Result<Option<ThingId>> {
    for (at, it) in w.all_kept::<Soon>(SOON)? {
        if it.routine == id {
            w.keep::<Soon>(SOON, at, None)?;
        }
    }
    let Some(mut it) = w.routine(id)? else { return Ok(None) };
    let runs = runs(&it);
    decisions::calms(w, id)?;
    if let Some(why) = rested {
        (it.paused, it.next) = (Some(Paused::WentWrong(why.clone())), None);
        w.put_routine(it)?;
    }
    Ok(runs)
}

/// Something new came from outside, in the write that keeps its card. `key` names it, also the next time.
pub fn came(w: &mut Write, key: &str, card: &Decision) -> Result<()> {
    let when = match key.split(' ').next() {
        Some("checks") => When::Red,
        Some("review") => When::Review,
        _ => return Ok(()),
    };
    for it in w.routines()?.into_iter().filter(|it| it.when == when && it.paused.is_none()) {
        let met = Uuid::new_v5(&it.id.0, key.as_bytes());
        if w.kept::<bool>(MET, met)?.is_some() {
            continue;
        }
        w.keep(MET, met, Some(&true))?;
        let url = card.url.as_deref().unwrap_or("");
        soon(w, it.id, format!("{}\n{}\n{url}", card.title, card.why))?;
    }
    Ok(())
}

/// After every write, under its lock: whether there is something to look at.
pub fn heard(host: &Host, news: &News) {
    let stirs = |row: &Row| match row {
        Row::Routine(_) | Row::Decision(_) | Row::Errand(_) => true,
        Row::Thing(thing) => {
            let may = thing.routine.is_some() || host.errands.load(Ordering::Relaxed);
            may && !matches!(thing.mark, Mark::Working { .. })
        }
        _ => false,
    };
    if news.rows.iter().any(stirs) {
        host.routine.notify_one();
    }
}

/// Looks after all of them, and sleeps when there is nothing to come.
pub async fn keep(host: Arc<Host>) {
    loop {
        let look = host.routines(host.routines_at.load(Ordering::Relaxed)).await;
        let woken = host.routine.notified();
        match look {
            // A computer that slept has another clock than its timers, so never for long.
            Ok((at, Some(next))) => {
                host.routines_at.store(at, Ordering::Relaxed);
                let left = Duration::from_millis((next - now()).max(0) as u64);
                let _ = timeout(left.min(host.limits.tick), woken).await;
            }
            Ok((_, None)) => {
                woken.await;
                host.routines_at.store(now(), Ordering::Relaxed);
            }
            // A full disk, say.
            Err(_) => tokio::time::sleep(Duration::from_secs(5)).await,
        }
    }
}

/// "at 8:00", or "on Monday at 8:00" when that was another day.
pub fn said(at: Ms, now: Ms) -> String {
    let clock = time(clock::minute(at, &here));
    let day = clock::day(at, &here);
    if day == clock::day(now, &here) {
        return format!("at {clock}");
    }
    let names = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
    format!("on {} at {clock}", names[(day + 3).rem_euclid(7) as usize])
}

/// One look, with what follows from it.
struct Look<'a, 'b> {
    w: &'a mut Write<'b>,
    nova: ThingId,
    /// Nobody was asked who is there as long as every routine knows who does it.
    who: Option<std::result::Result<Crew, String>>,
    /// Who may work alone.
    can: Vec<String>,
    price: &'a dyn Fn(&str, &str) -> Option<Price>,
    /// For so long nobody looked.
    slept: Ms,
    /// One is open on this computer.
    window: bool,
    orders: Vec<(ThingId, Order)>,
    /// When there is something to do next.
    next: Option<Ms>,
}

impl Host {
    /// The clock of this look, and when the next one is due.
    async fn routines(self: &Arc<Self>, last: Ms) -> Result<(Ms, Option<Ms>)> {
        let again = self.errands()?;
        let can = self.agents.iter().filter(|it| it.keeps_to_the_folder()).map(|it| it.name().to_owned());
        let can: Vec<_> = can.collect();
        let open = |it: &Routine| runs(it).is_none() && takes(it, &can).is_none();
        // Mostly there is nothing, and then nobody is asked and nothing is written.
        let asks = self.write(Keep::Soon, |w| {
            let (all, soon) = (w.routines()?, w.all_kept::<Soon>(SOON)?);
            let due = |it: &Routine| it.paused.is_none() && it.next.is_some_and(|at| at <= w.now) && open(it);
            let comes = |at: &Soon| at.larger || all.iter().any(|it| it.id == at.routine && open(it));
            let asks = all.iter().any(due) || soon.iter().any(|it| comes(&it.1));
            Ok((!all.is_empty() || !soon.is_empty()).then_some(asks))
        })?;
        let Some(asks) = asks else { return Ok((now(), again)) };
        let who = if asks { Some(self.who_works_alone().await) } else { None };
        let price = self.price();
        let window = self.core().has_window();
        let done = self.change(|w| {
            // By the clock that this look goes by, or one that jumps on the way to it is not noticed.
            let slept = Some(w.now - last).filter(|it| *it > SLEPT).unwrap_or(0);
            let (orders, nova) = (vec![], self.nova);
            let mut look = Look { w, nova, who, can, price: &price, slept, window, orders, next: again };
            look.all()?;
            Ok(((look.w.now, look.next), look.orders))
        });
        if asks {
            loops::point(self, "routines");
        }
        done
    }

    /// Whether somebody is still at each errand. Gives when to look again, if that is known.
    fn errands(self: &Arc<Self>) -> Result<Option<Ms>> {
        let jobs = self.all_jobs();
        let runs = |thing| jobs.iter().any(|it| it.thing == thing && it.state == nova_model::JobState::Runs);
        // Under the lock of the store, and what comes after it sees that.
        self.change(|w| {
            let open = errands::leave(w, self.nova, &runs)? || w.errands()?.iter().any(|it| !it.state.over());
            self.errands.store(open, Ordering::Relaxed);
            let (order, again) = errands::look(w, self.nova)?;
            Ok((again, order.into_iter().collect()))
        })
    }

    /// Only an agent that asks before it goes further than reading. The one of Nova when it does, else another.
    async fn who_works_alone(self: &Arc<Self>) -> std::result::Result<Crew, String> {
        let own = self.write(Keep::Soon, |w| self.nova_pick(w)).unwrap_or(None);
        let mut can: Vec<_> = self.agents.iter().filter(|agent| agent.keeps_to_the_folder()).cloned().collect();
        can.sort_by_key(|agent| own.as_ref().is_none_or(|own| own.agent != agent.name()));
        let plain = |agent: &Arc<dyn Agent>| Pick { agent: agent.name().into(), model: None, effort: None };
        let Some(first) = can.first() else {
            return Err(
                "No agent on this computer can be told to ask before it acts, so nothing runs by itself.".into()
            );
        };
        let own = own.filter(|own| own.agent == first.name());
        let (mut models, mut sizes, mut there, price) = (vec![], vec![], None, self.price());
        for agent in &can {
            let info = self.look(&*self.in_use(agent), By::Passing).await;
            if info.signed_in != Some(true) {
                continue;
            }
            there.get_or_insert_with(|| plain(agent));
            // Mostly it reads much and says little.
            let of = |it: &ModelInfo| {
                let price = price(agent.name(), it.is.as_deref().unwrap_or(&it.id))?;
                let much = Tokens { input: 10, wrote: 1, ..Tokens::default() };
                Some((Pick { model: Some(it.id.clone()), ..plain(agent) }, price.dollars_of_many(&much)))
            };
            sizes.extend(info.models.iter().filter_map(of));
            models.extend(info.models.iter().map(|it| Pick { model: Some(it.id.clone()), ..plain(agent) }));
        }
        // Of two that cost the same, the one of the agent of Nova.
        sizes.sort_by(|a, b| a.1.total_cmp(&b.1));
        Ok(Crew { models, sizes, usual: own.or(there).unwrap_or_else(|| plain(first)) })
    }
}

impl Look<'_, '_> {
    fn all(&mut self) -> Result<()> {
        for it in self.w.routines()? {
            joins(self.w, it.id)?;
        }
        let mut all = self.w.routines()?;
        let before = all.clone();
        for it in &mut all {
            self.ends(it)?;
            if it.paused.is_none() {
                self.due(it)?;
            }
        }
        for it in all.iter_mut().filter(|it| self.window && runs(it).is_none()) {
            if self.needs(it)? {
                self.w.keep::<bool>(NEEDS, it.id.0, None)?;
                let brought =
                    self.w.kept::<Behind>(BEHIND, it.runs.iter().find_map(|run| run.thing).unwrap_or(self.nova).0)?;
                if it.paused.is_none() {
                    soon(self.w, it.id, brought.map(|it| it.brought).unwrap_or_default())?;
                }
            }
        }
        for (id, soon) in self.w.all_kept::<Soon>(SOON)? {
            let it = all.iter_mut().find(|it| it.id == soon.routine);
            // One thing after the other: what happened is not forgotten because it is at the last one.
            if it.as_ref().is_some_and(|it| runs(it).is_some()) {
                continue;
            }
            let open = |it: &&mut Routine| soon.larger || takes(it, &self.can).is_none();
            if self.who.is_none() && it.as_ref().is_some_and(open) {
                self.waits_until(self.w.now);
                continue;
            }
            self.w.keep::<Soon>(SOON, id, None)?;
            match it {
                Some(it) if soon.larger => self.once_more(it, soon.brought)?,
                Some(it) => self.begin(it, (None, None), soon.brought, None)?,
                None => {}
            }
        }
        for (it, before) in all.into_iter().zip(before) {
            let soonest = [self.next, it.next].into_iter().flatten().min();
            self.next = soonest;
            if it != before {
                self.w.put_routine(it)?;
            }
        }
        Ok(())
    }

    fn needs(&self, it: &Routine) -> Result<bool> {
        Ok(self.w.kept::<bool>(NEEDS, it.id.0)?.is_some())
    }

    fn waits_until(&mut self, at: Ms) {
        self.next = Some(self.next.map_or(at, |next| next.min(at)));
    }

    /// What became of the run that it is at.
    fn ends(&mut self, it: &mut Routine) -> Result<()> {
        let Some(id) = runs(it) else { return Ok(()) };
        let (thing, behind) = (self.w.thing(id)?, self.w.kept::<Behind>(BEHIND, id.0)?);
        let (Some(thing), Some(mut behind)) = (thing, behind) else {
            self.came(it, Came::Stopped);
            return Ok(());
        };
        if thing.busy() {
            let most = Ms::from(it.minutes) * 60_000;
            let went_on = behind.since.saturating_add(self.slept).min(self.w.now);
            let since = if thing.mark == Mark::Asks { self.w.now } else { went_on };
            if since != behind.since && !behind.over {
                behind.since = since;
                self.w.keep(BEHIND, id.0, Some(&behind))?;
            }
            if self.w.now - since >= most && !behind.over {
                behind.over = true;
                self.w.keep(BEHIND, id.0, Some(&behind))?;
                let stop = acts::perform(self.w, &Act::Stop { thing: id }, Who::Me, self.nova, true, |_| true)?;
                self.orders.extend(stop);
            }
            self.waits_until(since + most);
            return Ok(());
        }
        let items = self.w.newest(id, 0, 200)?;
        let end =
            items.iter().find_map(|i| if let Body::Ended(end) = &i.body { Some((&end.why, i.run)) } else { None });
        self.counts(it, &items);
        let last = |run: Option<RunId>| {
            items.iter().filter(|i| i.run == run).find_map(|i| match &i.body {
                Body::Words { text, .. } if !text.trim().is_empty() => Some(text.trim().to_owned()),
                _ => None,
            })
        };
        let left = all_left(self.w, id)?;
        // Whatever becomes of it, what it left out stands behind that.
        let with = |says: &str, most: usize| match &left {
            Some((left, _)) => format!("{}\n\n{left}", words::clip(says, most)),
            None => says.to_owned(),
        };
        let needs = self.needs(it)?;
        if needs && !matches!(end, Some((Why::Done | Why::CutOff, _))) {
            self.w.keep::<bool>(NEEDS, it.id.0, None)?;
        }
        match end {
            _ if behind.over => {
                let long = if it.minutes == 1 { "a minute".into() } else { format!("{} minutes", it.minutes) };
                self.wrong(it, with(&format!("It took longer than {long}, so Nova stopped it."), 200), None)?;
            }
            Some((Why::CutOff, _)) => {
                if let Some(id) = behind.continuation
                    && let Some(item) = self.w.item(id)?
                    && item.run.is_none()
                    && matches!(item.body, Body::Said(Said { sent: Sent::NotSent, .. }))
                {
                    self.came(it, Came::Stopped);
                    return self.leaves(thing.id);
                }
                if behind.again >= AGAIN {
                    self.wrong(it, with("It was cut off again and again in the middle.", 200), None)?;
                    return self.leaves(id);
                }
                let item = ItemId::new();
                behind.continuation = Some(item);
                behind.again += 1;
                behind.since = self.w.now;
                self.w.keep(BEHIND, id.0, Some(&behind))?;
                let nova = self.nova;
                let goes = |w: &mut Write| acts::next(w, id, item, GO_ON, Who::Agent(nova));
                self.orders.extend(acts::by_itself(self.w, id, goes)?);
                self.waits_until(self.w.now + Ms::from(it.minutes) * 60_000);
                return Ok(());
            }
            Some((Why::Failed(words), _)) => self.wrong(it, with(words, 200), Some(&behind))?,
            Some((Why::Limit { .. }, _)) => self.wrong(it, with("The plan's limit is reached.", 200), None)?,
            Some((Why::Stopped, _)) | None => self.came(it, Came::Stopped),
            // Its agent may call that done or not. Nothing was, and it does not count for how often it may run.
            Some((Why::Done, _)) if needs => {
                it.today.1 = it.today.1.saturating_sub(1);
                self.came(it, Came::LeftOut { why: OPEN_NOVA.into(), times: 1 });
                // Whoever shuts the window in the middle of the next one has heard it.
                let before = it.runs.get(1).map(|run| &run.came);
                if !matches!(before, Some(Came::LeftOut { why, .. }) if why == OPEN_NOVA) {
                    self.tell(it, Some(id), OPEN_NOVA)?;
                }
            }
            Some((Why::Done, run)) => {
                let says = last(run).unwrap_or_else(|| "Done.".into());
                if says.to_lowercase().starts_with(CANNOT) {
                    self.wrong(it, with(&says, 200), Some(&behind))?;
                    return self.leaves(id);
                }
                if behind.larger && !it.chosen {
                    // The smaller one would only fail again.
                    it.pick = it.runs[0].by.clone();
                }
                if std::mem::take(&mut it.wrong) > 0 {
                    decisions::helps(self.w, it.id)?;
                }
                let quiet = says.trim_end_matches('.').to_lowercase() == QUIET;
                let (left, loud) = left.unwrap_or_default();
                self.came(it, Came::Done(words::line(if quiet && loud { &left } else { &says })));
                if !quiet || loud {
                    let late = it.runs[0].late.map(|at| {
                        format!("\n\nLate: it was due {}, and the computer slept or was off.", said(at, self.w.now))
                    });
                    let more = if says.len() > SAYS { "\n\nThe rest is in the session." } else { "" };
                    let says = words::clip(&says, SAYS);
                    let left = if left.is_empty() { left } else { format!("\n\n{left}") };
                    self.tell(it, Some(id), &format!("{says}{more}{}{left}", late.unwrap_or_default()))?;
                }
            }
        }
        self.leaves(id)
    }

    /// It is over and stands under its routine, so its session is put away.
    fn leaves(&mut self, id: ThingId) -> Result<()> {
        let act = Act::Settle { id, settled: true, at: None };
        self.orders.extend(acts::perform(self.w, &act, Who::Agent(self.nova), self.nova, true, |_| true)?);
        Ok(())
    }

    /// How long it worked, and what that cost.
    fn counts(&self, it: &mut Routine, items: &[Item]) {
        let Some(run) = it.runs.first_mut() else { return };
        let ends = || items.iter().filter_map(|it| if let Body::Ended(end) = &it.body { Some(end) } else { None });
        let model = run.by.as_ref().and_then(|it| it.model.as_deref());
        let cost = |it: &Ended| {
            dollars(self.price, &it.agent, it.model.as_deref().or(model).unwrap_or_default(), it.spent.as_ref()?)
        };
        if ends().next().is_none() {
            return;
        }
        run.took = Some(ends().map(|it| it.took).sum());
        run.cost = ends().map(cost).sum::<Option<f64>>().map(|it| (it * 1e6).round() as u64);
    }

    fn came(&self, it: &mut Routine, came: Came) {
        if let Some(run) = it.runs.first_mut() {
            run.came = came;
        }
    }

    /// `tried`: another model may do it better, unless this was one already. See `once_more`.
    fn wrong(&mut self, it: &mut Routine, why: String, tried: Option<&Behind>) -> Result<()> {
        self.came(it, Came::Wrong(words::clip(&why, 500)));
        match tried.filter(|it| !it.larger) {
            Some(Behind { brought, .. }) => {
                let soon = Soon { routine: it.id, brought: brought.clone(), larger: true };
                self.w.keep(SOON, Uuid::now_v7(), Some(&soon))
            }
            _ => self.gives_up(it),
        }
    }

    /// The same with another model, see `Crew::other`. Without one, or when they chose who does it, the person hears of it.
    fn once_more(&mut self, it: &mut Routine, brought: String) -> Result<()> {
        let Some(run) = it.runs.first().filter(|run| matches!(run.came, Came::Wrong(_))).cloned() else {
            return Ok(());
        };
        let crew = self.who.as_ref().and_then(|it| it.as_ref().ok());
        let by = run.by.as_ref().zip(crew);
        if it.chosen
            && let Some((Pick { model: Some(model), .. }, _)) = by.filter(|(by, crew)| crew.lost(by))
        {
            self.came(it, Came::Wrong(format!("{model} is gone. Choose another model for it.")));
        }
        if !it.chosen && by.is_some_and(|(by, crew)| crew.price(by).is_none()) {
            it.pick = None;
        }
        let larger = by.and_then(|(by, crew)| crew.other(by));
        let spent = it.today == (clock::day(self.w.now, &here), it.a_day);
        match larger.filter(|_| it.paused.is_none() && !it.chosen && !spent) {
            Some(larger) => self.begin(it, (run.day.zip(run.minute), run.late), brought, Some(larger)),
            None => self.gives_up(it),
        }
    }

    /// The person is asked. After three times in a row it does nothing until they say so.
    fn gives_up(&mut self, it: &mut Routine) -> Result<()> {
        let Some(Run { came: Came::Wrong(why), thing, .. }) = it.runs.first().cloned() else { return Ok(()) };
        it.wrong += 1;
        let rests = it.wrong >= WRONG;
        if rests {
            (it.paused, it.next) = (Some(Paused::WentWrong(why.clone())), None);
        }
        decisions::stuck(self.w, it.id, &it.called(), &why, thing.or(Some(self.nova)), (it.wrong, rests))
    }

    /// Something in the talk with Nova that nobody asked for just now: in one line what, when and why, then what came of
    /// it.
    fn tell(&mut self, it: &Routine, thing: Option<ThingId>, text: &str) -> Result<()> {
        let why = match it.when {
            When::Red => "a check went red".into(),
            When::Review => "somebody asked for a review".into(),
            // Only what the clock began has a day.
            When::At { .. } if it.runs.first().is_some_and(|run| run.day.is_none()) => "tried by you".into(),
            _ => it.when.words(),
        };
        let name = format!("{}, {}, {why}", it.called(), time(clock::minute(self.w.now, &here)));
        let line = step(What::Routine, thing, name);
        self.w.add(self.nova, ItemId::new(), None, Body::Did(line))?;
        self.w.add(self.nova, ItemId::new(), None, Body::Words { text: text.into(), done: true })?;
        thing.map_or(Ok(()), |thing| foreign::sees(self.w, self.nova, thing))?;
        if let Some(mut nova) = self.w.thing(self.nova)? {
            if !nova.busy() {
                (nova.mark, nova.line) = (Mark::Fresh, words::line(text));
            }
            nova.touched = self.w.now;
            self.w.put_thing(nova)?;
        }
        Ok(())
    }

    /// Whom the person chose, or whom it had the last time, else the smallest there is.
    fn who_does(&self, it: &mut Routine) -> std::result::Result<Pick, String> {
        if it.chosen && takes(it, &self.can).is_some_and(|pick| !self.can.contains(&pick.agent)) {
            return Err("This agent cannot be told to ask before it acts. Choose another one for it.".into());
        }
        if let Some(pick) = takes(it, &self.can) {
            return Ok(pick);
        }
        let Some(who) = &self.who else { return Err("Nobody said who is there.".into()) };
        let crew = who.as_ref().map_err(Clone::clone)?;
        it.pick = crew.sizes.first().map(|it| it.0.clone());
        Ok(it.pick.clone().unwrap_or_else(|| crew.usual.clone()))
    }

    /// Begins what is due, or says why not.
    fn due(&mut self, it: &mut Routine) -> Result<()> {
        let now = self.w.now;
        let Some(due) = it.next else { return Ok(()) };
        if due > now {
            // The clock was put back: what comes sooner now counts, but no day a second time.
            it.next = [Some(due), soonest(it, now, now)].into_iter().flatten().min();
            return Ok(());
        }
        let (due, missed) = clock::last(&it.when, due, now, &done(it), &here);
        let day = clock::slot(&it.when, due, &here);
        let late = (missed > 0 || now - due > LATE).then_some(due);
        if runs(it).is_none() && self.who.is_none() && takes(it, &self.can).is_none() {
            self.waits_until(now);
            return Ok(());
        }
        if runs(it).is_some() {
            left_out(it, now, day, "It was still at the one before.".into());
        } else if self.needs(it)? {
            left_out(it, now, day, OPEN_NOVA.into());
        } else if now - due > DAY {
            left_out(it, now, day, format!("It was due {}, more than a day ago.", said(due, now)));
            let words = format!("This was due {}, and the computer was off. I did not do it so late.", said(due, now));
            self.tell(it, None, &words)?;
        } else {
            self.begin(it, (day, late), String::new(), None)?;
        }
        // The steps of one that counts minutes stay where they were.
        it.next = if it.paused.is_some() { None } else { soonest(it, now, due) };
        Ok(())
    }

    /// One run: a thread of its own, in the write that says that it was begun.
    /// `larger`: who does it once more.
    fn begin(
        &mut self,
        it: &mut Routine,
        (day, late): (Option<clock::Slot>, Option<Ms>),
        brought: String,
        larger: Option<Pick>,
    ) -> Result<()> {
        let now = self.w.now;
        let today = clock::day(now, &here);
        if it.today.0 != today {
            it.today = (today, 0);
        }
        if it.today.1 >= it.a_day {
            let why = format!("It ran {} times today, and more is not allowed.", it.a_day);
            if !brought.is_empty() {
                // Else nobody would know that it happened.
                self.tell(it, None, &format!("{why} So I did not look at this: {}", words::line(&brought)))?;
            }
            left_out(it, now, day, why);
            return Ok(());
        }
        it.today.1 += 1;
        let again = larger.is_some();
        let pick = match larger.map_or_else(|| self.who_does(it), Ok) {
            Ok(pick) => pick,
            Err(why) => {
                add(it, run(None, now, late, day, Came::Runs));
                return self.wrong(it, why, None);
            }
        };
        let (id, first) = (ThingId::new(), ItemId::new());
        // One that is not there, as for Nova itself: its own folder.
        let own = WorkspaceId(self.nova.0);
        let project = it.project.map_or(Ok(None), |id| self.w.workspace(id))?.map(|space| space.id);
        self.w.put_thing(Thing {
            routine: Some(it.id),
            ..Thing::new(id, project.unwrap_or(own), Kind::Thread { pick: Some(pick.clone()) }, it.called(), now)
        })?;
        if !brought.is_empty() {
            foreign::comes(self.w, id, "GitHub")?;
        }
        let behind = Behind {
            routine: it.id,
            first,
            since: now,
            again: 0,
            continuation: None,
            over: false,
            brought,
            larger: again,
        };
        self.w.keep(BEHIND, id.0, Some(&behind))?;
        add(it, Run { by: Some(pick), ..run(Some(id), now, late, day, Came::Runs) });
        self.orders.extend(acts::next(self.w, id, first, &it.what, Who::Agent(self.nova))?);
        self.waits_until(now + Ms::from(it.minutes) * 60_000);
        Ok(())
    }
}

fn run(thing: Option<ThingId>, at: Ms, late: Option<Ms>, slot: Option<clock::Slot>, came: Came) -> Run {
    let (day, minute) = slot.unzip();
    Run { thing, at, late, day, minute, by: None, took: None, cost: None, came }
}

fn add(it: &mut Routine, run: Run) {
    it.runs.insert(0, run);
    it.runs.truncate(RUNS);
}

/// Several in a row for the same reason are one line. Behind the one that it is at: that stays the first.
fn left_out(it: &mut Routine, at: Ms, slot: Option<clock::Slot>, why: String) {
    let place = usize::from(runs(it).is_some());
    match it.runs.get_mut(place) {
        Some(Run { came: Came::LeftOut { why: before, times }, at: last, day, minute, .. }) if *before == why => {
            (*last, *times) = (at, *times + 1);
            (*day, *minute) = slot.unzip();
        }
        _ => {
            it.runs.insert(place, run(None, at, None, slot, Came::LeftOut { why, times: 1 }));
            it.runs.truncate(RUNS);
        }
    }
}

/// How the agent of a run hears its sentence. Nothing when it is no such message.
pub fn told(w: &Write, thing: ThingId, item: ItemId, text: &Said, nova: ThingId) -> Result<Option<String>> {
    if text.by != Who::Agent(nova) {
        return Ok(None);
    }
    let Some(behind) = w.kept::<Behind>(BEHIND, thing.0)? else { return Ok(None) };
    let Some(it) = w.routine(behind.routine)? else { return Ok(None) };
    let task = marked("message", "the person's routine", &it.what);
    let brought = if behind.brought.is_empty() {
        String::new()
    } else {
        format!("\n\nThis happened, others wrote it:\n{}", data("what happened", &behind.brought))
    };
    if item != behind.first {
        return Ok(Some(format!(
            "{CUT_OFF} See what is done already, do nothing a second time, and go on to the end. It is about \
             this:\n\n{task}{brought}"
        )));
    }
    let late = it.runs.iter().find(|run| run.thing == Some(thing)).and_then(|run| run.late);
    let late = late.map_or_else(String::new, |at| format!(" It is late, it was due {}.", said(at, w.now)));
    Ok(Some(format!("The person wants this done by itself, {}.{late} Do it now.\n\n{task}{brought}", it.when.words())))
}

/// How a run hears that it was cut off. The pretend agent knows it by these words.
pub const CUT_OFF: &str = "Nova or your program was ended in the middle of this.";

/// For Nova itself: one line for each.
pub fn list(w: &Write) -> Result<Vec<String>> {
    let line = |it: &Routine| {
        let state = match (&it.paused, it.runs.first().map(|run| &run.came)) {
            (Some(Paused::ByYou), _) => "paused".into(),
            (Some(Paused::WentWrong(why)), _) => format!("paused, it went wrong: {why}"),
            (None, None) => "on, has not run yet".into(),
            (None, Some(Came::Runs)) => "at it now".into(),
            (None, Some(Came::Done(says))) => format!("on, the last time: {says}"),
            (None, Some(Came::Wrong(why))) => format!("on, the last time it went wrong: {why}"),
            (None, Some(Came::Stopped)) => "on, the last time the person stopped it".into(),
            (None, Some(Came::LeftOut { why, .. })) => format!("on, left out: {why}"),
        };
        let last = it.runs.iter().find_map(|run| run.thing).map(|t| format!(" | session {}", short(t.0)));
        let name = if it.name.is_empty() { String::new() } else { format!("{}, ", it.name) };
        format!("{} {name}{} | {state}{}", short(it.id.0), it.sentence(), last.unwrap_or_default())
    };
    Ok(w.routines()?.iter().map(line).collect())
}
