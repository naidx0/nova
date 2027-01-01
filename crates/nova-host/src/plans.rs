//! A plan at work. What the person or an agent changes in it is one transaction. What follows from that is found by
//! looking: a look reads what became of the threads that are at a step and begins what nothing holds any more, in one
//! transaction with the new thread and its first message. So it does not matter when the host dies, or who pressed how
//! often: the next look goes on from what is there, and each step begins once.

use crate::{
    Core, Host,
    acts::{self, Then},
    copies, decisions, foreign,
    history::History,
    rooms,
    routines::CUT_OFF,
    tools::{self, Me, data, given, marked, plain, refuse},
    turn::{self, Order},
    words::{self, GO_ON},
};
use nova_model::{
    Body, Copying, How, Item, ItemId, Kind, Mark, NoCode, Pick, PlanId, Row, RunId, Said, Sent, StepId, Thing, ThingId,
    Through, Want, What as Doing, Who, Why, Work, called,
    plans::{By, DoPlan, Elsewhere, Holds, Plan, STEPS, Set, State, Step, TITLE, Then as Next, WORDS, What},
    tools::{PlanState, WantStep, is, short},
};
use nova_store::{Chain, Keep, News, Result, Write};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};
use uuid::Uuid;

/// Under these names the store keeps what no window sees: what lies behind a step that has begun, and which step a
/// thread does.
const BEHIND: &str = "step";
const DOES: &str = "does";
// Keep the owner even when another attempt replaces Behind on the same thread.
const CORRECTION: &str = nova_store::PLAN_CORRECTION;
/// So often a step that was cut off goes on by itself.
const AGAIN: u32 = 3;
/// How much of what a step gave the next one gets to read, in bytes.
const GAVE: usize = 6 << 10;
/// How an agent hears that this is a step, and with a message how its plan stands. The pretend agent knows both.
pub const STEP: &str = "This is step ";
pub const STANDS: &str = "How the plan of this session stands now:";
/// What few need stands here and not in the list of tools, which is read at each step.
const CHANGES: &str = "To change it, give change: true and only those steps: step (its id) with what is new or with drop: true, \
                       or a new one with after (an id). A step can have a folder, a computer, and copy: true for its own copy of the project.";
/// What Nova says to one that stopped and does not say why.
pub const WHY: &str = "Say in one sentence why it stopped.";
const BY_YOU: &str = "You stopped it.";
const BEGUN: &str = "This plan has started, so it is not written anew. Give only the steps that change, with change: true. \
                     The person sees each beside the step and takes it or leaves it. When the person wants all of it gone, give \
                     state: removed. After that you can write another one.";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Behind {
    /// The message that it began with, and the one that it is at.
    first: ItemId,
    item: ItemId,
    /// The message of its first try, when the thread of the plan did that one too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tried: Option<ItemId>,
    /// While a correction waits, Stop must still reach the work it corrects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    previous: Option<ItemId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    original: Option<String>,
    /// How often it was cut off and went on.
    again: u32,
    /// What its agent says of it: whether it is done, and what came of it.
    says: Option<(bool, String)>,
    /// It was told to stop.
    told: bool,
    /// The place of the last end that was counted.
    end: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Does {
    plan: PlanId,
    step: StepId,
}

/// Behind a plan that the person removed another one begins: what lay behind its steps goes now.
fn clears(w: &mut Write, thing: ThingId) -> Result<()> {
    match of(w, thing)? {
        old if old.gone => leaves(w, &old, &Plan::new(thing, w.now)),
        _ => Ok(()),
    }
}

/// The plan of a thread. One that nobody wrote yet is empty.
fn of(w: &Write, thing: ThingId) -> Result<Plan> {
    match w.row(PlanId::of(thing).0)? {
        None => Ok(Plan::new(thing, w.now)),
        Some(Row::Plan(it)) => Ok(it),
        Some(_) => {
            refuse(NoCode::Failed, "This plan was made with a newer Nova. Update Nova on this computer to use it.")
        }
    }
}

/// What the person does with one.
pub fn perform(w: &mut Write, act: &DoPlan, agent_is_here: impl Fn(&str) -> bool) -> Result<Then> {
    let Some(home) = w.thing(act.thing())?.filter(|thing| thing.is_thread()) else {
        return refuse(NoCode::Missing, "This is not there any more.");
    };
    let mut before = of(w, home.id)?;
    if let DoPlan::PutOff { version, away, .. } = act {
        let mut now = home.clone();
        before.puts_off(&mut now, *version, *away);
        if now != home {
            w.put_thing(now)?;
        }
        return Ok(None);
    }
    if !matches!(act, DoPlan::Remove { .. } | DoPlan::Keep { .. } | DoPlan::Stop { .. }) {
        let old = before.gone;
        before = before.open().or_else(|why| refuse(NoCode::Late, why))?;
        if old {
            clears(w, home.id)?;
        }
    }
    let mut it = before.clone();
    let mut then = None;
    match act {
        DoPlan::Take { list, .. } => {
            if !it.blank() && !it.over() {
                return refuse(NoCode::Late, "There is a plan here already.");
            }
            let Some(Body::Plan(all)) = w.item(*list)?.map(|item| item.body) else {
                return refuse(NoCode::Missing, "This list is not there any more.");
            };
            it = Plan { starts: before.starts, ..Plan::of_list(home.id, *list, &all, &home.name, w.now) };
        }
        DoPlan::Tell { step, .. } => {
            let Some(at) = it.steps.iter().position(|it| it.id == *step) else {
                return refuse(NoCode::Missing, "This step is not there any more.");
            };
            let step = &before.steps[at];
            let Some(thing) = step.thing.filter(|_| step.old.is_some()) else {
                return refuse(NoCode::Late, "It works by these words already.");
            };
            // Count the other workers only. A correction keeps this step's place.
            it.steps[at].state = State::Todo;
            if step.state == State::Todo || step.then.is_some() || step.proposed() || it.holds(at).is_some() {
                return refuse(NoCode::Late, "This step cannot go on just now.");
            }
            let owner = Does { plan: it.id, step: step.id };
            let Some(mut behind) = w.kept::<Behind>(BEHIND, step.id.0)? else {
                return refuse(NoCode::Late, "This step has no work to go on with.");
            };
            let current = w.item(behind.item)?.filter(|i| i.thing == thing && matches!(i.body, Body::Said(_)));
            if w.kept::<Does>(DOES, thing.0)? != Some(owner)
                || (step.by == By::Here) != (thing == home.id)
                || current.is_none()
                || behind.told
                || behind.previous.is_some()
            {
                return refuse(NoCode::Late, "This session has moved on.");
            }
            let busy = if step.at_work() {
                let run = current.and_then(|item| item.run);
                let other = |i: &nova_model::Item| i.id != behind.item && matches!(i.body, Body::Said(_));
                w.turn(thing)?.is_some_and(|turn| Some(turn.run) != run) || w.unfinished(thing)?.iter().any(other)
            } else {
                !free(w, thing)?
            };
            if busy {
                return refuse(NoCode::Late, "This session is busy with something else.");
            }
            let text = format!("I changed the words of what you do here. Now they are:\n\n{}", step.words);
            let new = ItemId::new();
            foreign::wrote(w, thing, new)?;
            then = acts::generated(w, thing, new, &text, How::Now, agent_is_here)?;
            w.keep(CORRECTION, new.0, Some(&Correction { owner, steer: None }))?;
            behind.previous = step.at_work().then_some(behind.item);
            behind.item = new;
            if step.at_work() {
                behind.original = step.old.clone();
            } else {
                behind.again = 0;
                behind.says = None;
            }
            w.keep(BEHIND, step.id.0, Some(&behind))?;
            let step = &mut it.steps[at];
            (step.state, step.old, step.due) = (State::Works, None, false);
            step.came.clear();
        }
        DoPlan::Step { set: Set::By(By::Helper(Some(pick))), .. } if !agent_is_here(&pick.agent) => {
            return refuse(NoCode::Invalid, "This agent is not on this computer.");
        }
        act => it.does(act).or_else(|why| refuse(NoCode::Late, why))?,
    }
    leaves(w, &before, &it)?;
    if let DoPlan::Stop { step: only, .. } = act {
        // Nor does it go on by itself once its limit is over.
        for step in it.steps.iter().filter(|step| step.state.at_limit() && only.is_none_or(|only| only == step.id)) {
            step.thing.map_or(Ok(()), |thing| decisions::helped(w, thing))?;
        }
    }
    w.put_plan(it)?;
    Ok(then)
}

/// Threads that did a step before nobody has to help any more, and what lay behind a step that is gone goes, too.
fn leaves(w: &mut Write, before: &Plan, it: &Plan) -> Result<()> {
    for old in &before.steps {
        let new = it.step(old.id);
        if new.is_none() {
            w.keep::<Behind>(BEHIND, old.id.0, None)?;
        }
        let stays = new.is_some_and(|new| new.thing == old.thing && new.state == old.state);
        if let Some(thing) = old.thing.filter(|_| !stays && matches!(old.state, State::Stopped(_))) {
            decisions::helped(w, thing)?;
        }
    }
    Ok(())
}

/// A thread is about to be deleted: its own plan goes with it, and a step that it did has nobody any more.
pub fn deleted(w: &mut Write, thing: ThingId) -> Result<()> {
    if let Some(it) = w.plan(PlanId::of(thing))? {
        for step in &it.steps {
            w.keep::<Behind>(BEHIND, step.id.0, None)?;
        }
        w.delete_plan(thing)?;
    }
    let Some(does) = w.kept::<Does>(DOES, thing.0)? else { return Ok(()) };
    let Some(before) = w.plan(does.plan)? else { return Ok(()) };
    let mut it = before.clone();
    for step in it.steps.iter_mut().filter(|step| step.thing == Some(thing)) {
        step.thing = None;
        if step.at_work() {
            (step.state, step.then) = (State::Stopped("Its session was deleted.".into()), None);
        }
    }
    w.put_plan(it.clone())?;
    shows(w, it.thing, &before, &it)
}

/// The person stopped a thread in which nothing runs but its plan.
pub fn stop(w: &mut Write, thing: ThingId) -> Result<()> {
    let Some(mut it) = w.plan(PlanId::of(thing))?.filter(Plan::at_work) else { return Ok(()) };
    let _ = it.does(&DoPlan::Stop { thing, step: None, seen: None });
    w.put_plan(it)
}

/// What a step waited for came as this message, so the step goes on with it. `stopped`: one that had stopped does, too.
pub fn goes_on(w: &mut Write, thing: ThingId, item: ItemId, stopped: bool) -> Result<()> {
    let Some((_, step, behind)) = does(w, thing)? else { return Ok(()) };
    if step.at_work() && behind.previous.is_none() || stopped && matches!(step.state, State::Stopped(_)) {
        w.keep(BEHIND, step.id.0, Some(&Behind { item, previous: None, original: None, says: None, ..behind }))?;
    }
    Ok(())
}

/// The step that a thread does or did last.
fn does(w: &Write, thing: ThingId) -> Result<Option<(Plan, Step, Behind)>> {
    let Some(does) = w.kept::<Does>(DOES, thing.0)? else { return Ok(None) };
    let Some(it) = w.plan(does.plan)? else { return Ok(None) };
    let step = it.step(does.step).filter(|step| step.thing == Some(thing)).cloned();
    let behind = w.kept::<Behind>(BEHIND, does.step.0)?;
    Ok(step.zip(behind).map(|(step, behind)| (it, step, behind)))
}

/// The plan whose step it does.
pub fn plan_of(w: &Write, helper: ThingId) -> Result<Option<Plan>> {
    Ok(does(w, helper)?.map(|it| it.0))
}

/// The plan whose step begins with this message.
pub fn step_of(w: &Write, thing: ThingId, item: ItemId) -> Result<Option<Plan>> {
    Ok(does(w, thing)?.filter(|(.., behind)| behind.first == item || behind.item == item).map(|it| it.0))
}

#[derive(Serialize, Deserialize)]
struct Correction {
    owner: Does,
    steer: Option<RunId>,
}

/// Send again reuses the message id. Reserve its place before the worker can see it.
pub fn resend(w: &mut Write, thing: ThingId, item: ItemId) -> Result<()> {
    let correction = w.kept::<Correction>(CORRECTION, item.0)?;
    let work = does(w, thing)?;
    // A pending correction from an older host still has its original message.
    if correction.is_none() && !work.as_ref().is_some_and(|(_, _, b)| b.item == item && b.previous.is_some()) {
        return Ok(());
    }
    let Some((mut it, step, behind)) = work else {
        return refuse(NoCode::Late, "This session has moved on.");
    };
    let owner = Does { plan: it.id, step: step.id };
    if correction.is_some_and(|it| it.owner != owner)
        || behind.item != item
        || (step.by == By::Here) != (thing == it.thing)
    {
        return refuse(NoCode::Late, "This session has moved on.");
    }
    let Some(at) = it.steps.iter().position(|other| other.id == step.id) else {
        return refuse(NoCode::Late, "This step is not there any more.");
    };
    if !matches!(step.state, State::Stopped(_))
        || step.then.is_some()
        || behind.told
        || step.proposed()
        || it.holds(at).is_some()
        || !free(w, thing)?
    {
        return refuse(NoCode::Late, "This step cannot go on just now.");
    }
    w.keep(CORRECTION, item.0, Some(&Correction { owner, steer: None }))?;
    it.steps[at].state = State::Works;
    w.put_plan(it)
}

pub fn steering(w: &mut Write, item: ItemId, run: RunId) -> Result<()> {
    if let Some(mut correction) = w.kept::<Correction>(CORRECTION, item.0)? {
        correction.steer = Some(run);
        w.keep(CORRECTION, item.0, Some(&correction))?;
    }
    Ok(())
}

pub fn awaiting(w: &Write, item: ItemId, run: RunId) -> Result<bool> {
    Ok(w.kept::<Correction>(CORRECTION, item.0)?.is_some_and(|it| it.steer == Some(run)))
}

/// Record delivery even during Stop. Only the current step may put a refusal back in the queue.
pub fn receipt(w: &mut Write, mut item: nova_model::Item, sent: Sent, replay: Option<RunId>) -> Result<()> {
    let Body::Said(said) = &mut item.body else { return Ok(()) };
    if !matches!(said.sent, Sent::Starting | Sent::Unsure) {
        return Ok(());
    }
    if let Some(mut correction) = w.kept::<Correction>(CORRECTION, item.id.0)? {
        if correction.steer.is_none() || correction.steer != item.run {
            return Ok(());
        }
        correction.steer = None;
        w.keep(CORRECTION, item.id.0, Some(&correction))?;
        let current = does(w, item.thing)?.filter(|(it, step, behind)| {
            it.id == correction.owner.plan
                && step.id == correction.owner.step
                && step.at_work()
                && behind.item == item.id
        });
        if sent == Sent::Taken && !said.left_out && said.sent == Sent::Unsure && current.is_some() {
            item.run = replay.or(item.run);
        } else if sent == Sent::Waiting && current.is_none_or(|(_, step, _)| step.then.is_some()) {
            said.sent = Sent::NotSent;
            return w.put_item(item);
        }
    }
    said.sent = sent;
    // One that waits again stands behind everything anyway.
    if item.stands.is_some() {
        item.stands = Some(w.last(item.thing)?);
    }
    w.put_item(item)
}

/// How a thread looks that has no turn while others do the steps of its plan.
pub fn waiting(w: &Write, thing: ThingId) -> Result<Option<(Mark, String)>> {
    let Some(it) = w.plan(PlanId::of(thing))? else { return Ok(None) };
    let at = || it.steps.iter().filter(|step| step.at_work() && step.thing != Some(thing));
    let Some(first) = at().find(|step| step.state == State::Waits).or_else(|| at().next()) else { return Ok(None) };
    let waits = if first.state == State::Waits { "Needs you: " } else { "" };
    Ok(Some((Mark::Working { work: Work::Help }, words::line(&format!("{waits}{}", called(&first.words))))))
}

/// A plan of this thread is at work, or it does a step of the plan of another one.
pub fn is_on(w: &Write, thing: ThingId) -> Result<bool> {
    if w.plan(PlanId::of(thing))?.is_some_and(|it| it.at_work()) {
        return Ok(true);
    }
    Ok(does(w, thing)?.is_some_and(|(_, step, _)| step.at_work()))
}

/// The threads whose news a plan may be about.
pub fn stirs(news: &News) -> Vec<ThingId> {
    let of = |row: &Row| match row {
        Row::Plan(it) => Some(it.thing),
        Row::Thing(thing) => Some(thing.id),
        _ => None,
    };
    // A steer acknowledgement or a withdrawal can change just the message.
    let changed = news.items.iter().filter_map(|item| match &item.body {
        Body::Said(said) if said.sent == Sent::TakenBack || item.run.is_some() => Some(item.thing),
        _ => None,
    });
    news.rows.iter().filter_map(of).chain(changed).collect()
}

/// The computers that the steps name. Nothing: that is this one.
type Places = HashMap<String, Option<Elsewhere>>;

impl Host {
    /// After a write, under its lock. What cannot be written now is found again at the next change or start.
    pub fn plans(self: &Arc<Self>, core: &mut Core, stirred: &[ThingId]) {
        if stirred.is_empty() {
            return;
        }
        let looked = core.store.write(Keep::Disk, |w| {
            let mut all = vec![];
            for thing in stirred {
                all.push(PlanId::of(*thing));
                all.extend(w.kept::<Does>(DOES, thing.0)?.map(|does| does.plan));
            }
            all.sort();
            all.dedup();
            let (mut orders, mut through) = (vec![], vec![]);
            for id in all {
                let was = w.plan(id)?.is_some_and(|it| is_through(&it));
                orders.extend(look(w, self, id, &core.receipts)?);
                if !was && let Some(it) = w.plan(id)?.filter(is_through) {
                    through.extend(comes_to(w, &it)?);
                }
            }
            Ok((orders, through))
        });
        let Ok(((orders, through), news)) = looked else { return };
        through.into_iter().for_each(|(end, runs, it)| self.tells_through(end, runs, it));
        for (thing, order) in orders {
            self.order(core, thing, order);
        }
        self.after(core, news);
    }

    /// An agent writes a plan, changes one, says how its own step went, or reads.
    pub async fn plan(self: &Arc<Self>, thing: ThingId, call: Uuid, want: Want) -> Result<String> {
        let mut places = Places::new();
        if let Want::Plan { steps, .. } = &want {
            for name in steps.iter().filter_map(|it| it.computer.as_deref()) {
                if !places.contains_key(name) {
                    let there = if name.trim().is_empty() { None } else { self.names_computer(name).await? };
                    places.insert(name.into(), there);
                }
            }
        }
        self.write(Keep::Disk, |w| {
            let me = self.me(w, thing)?;
            wants(w, (self, &places), &me, call, want)
        })
    }
}

fn is_through(it: &Plan) -> bool {
    !it.steps.is_empty() && it.steps.iter().all(|step| step.state == State::Done)
}

/// What a plan came to that is through, without the files: its last end, all its turns, and the rest. Nothing for
/// one of which the thread itself did one step or none, for there the turn says it all.
fn comes_to(w: &Write, it: &Plan) -> Result<Option<(Item, Vec<RunId>, Through)>> {
    let thing = it.thing;
    let (mut first, mut end) = (None::<Item>, 0);
    let here: Vec<_> = it.steps.iter().filter(|step| step.thing == Some(thing)).collect();
    for step in &here {
        let Some(behind) = w.kept::<Behind>(BEHIND, step.id.0)? else { return Ok(None) };
        let Some(began) = w.item(behind.tried.unwrap_or(behind.first))? else { return Ok(None) };
        end = end.max(behind.end);
        first = first.filter(|it| it.n <= began.n).or(Some(began));
    }
    let Some(from) = first.filter(|_| here.len() > 1).map(|it| it.n) else { return Ok(None) };
    let Some(last) = w.newest_before(thing, 0, end + 1, 1)?.pop().filter(|it| it.n == end) else { return Ok(None) };
    let (mut took, mut runs, mut before) = (0, vec![], end + 1);
    loop {
        let all = w.newest_before(thing, from, before, 500)?;
        let Some(oldest) = all.last() else { break };
        before = oldest.n;
        for item in &all {
            if let Body::Ended(it) = &item.body {
                took += it.took;
                runs.extend(item.run);
            }
        }
    }
    runs.reverse();
    let helpers = it.steps.iter().filter(|step| step.thing.is_some_and(|it| it != thing)).count() as u32;
    let Some(turns) = last.run.map(|it| [it; 2]) else { return Ok(None) };
    let it = Through { from, turns, steps: it.steps.len() as u32, helpers, took, files: vec![], unsure: 0 };
    Ok(Some((last, runs, it)))
}

/// After a start, once every turn that was cut off has its end.
pub fn pick_up(w: &mut Write, host: &Host) -> Result<Vec<(ThingId, Order)>> {
    let mut orders = vec![];
    for it in w.plans()? {
        orders.extend(look(w, host, it.id, &HashSet::new())?);
    }
    Ok(orders)
}

/// One look at a plan.
fn look(w: &mut Write, host: &Host, id: PlanId, receipts: &HashSet<(ItemId, RunId)>) -> Result<Vec<(ThingId, Order)>> {
    let mut orders = vec![];
    let Some(before) = w.plan(id)? else { return Ok(orders) };
    let Some(home) = w.thing(before.thing)? else { return Ok(orders) };
    let mut it = before.clone();
    for step in &mut it.steps {
        follow(w, step, &mut orders, receipts)?;
    }
    for at in 0..it.steps.len() {
        let step = &it.steps[at];
        if !step.due || step.state != State::Todo || step.proposed() {
            continue;
        }
        // Another one works in its folder: then it gets a copy, where there can be one.
        let folder = step.by != By::Here && matches!(it.holds(at), Some(Holds::Folder(_)));
        if (folder || step.copy) && step.elsewhere().is_none() {
            it.steps[at].copy = host.no_copy(w, it.project.unwrap_or(home.workspace))?.is_none();
        }
        if it.holds(at).is_none() {
            begin(w, host, &mut it, at, &home, &mut orders)?;
        } else if folder {
            it.steps[at].copy = false;
        }
    }
    if it != before {
        for thing in it.steps.iter().filter(|step| !step.came.is_empty()).filter_map(|step| step.thing) {
            foreign::sees(w, home.id, thing)?;
        }
        w.put_plan(it.clone())?;
        shows(w, home.id, &before, &it)?;
    }
    Ok(orders)
}

enum Now {
    AtIt,
    Waits,
    /// The place of the end, why, and which run it was.
    Ended(u64, Why, Option<RunId>),
    TakenBack,
    NotSent,
    Gone,
}

/// What became of the message that a step is at.
fn now(w: &Write, thing: ThingId, item: ItemId, cancelled: bool) -> Result<Now> {
    // Only that computer knows how it stands, and what it said last is in the row.
    if tools::afar::at_it(w, thing, item)? {
        let asks = w.thing(thing)?.is_some_and(|it| it.mark == Mark::Asks);
        return Ok(if asks { Now::Waits } else { Now::AtIt });
    }
    let (Some(thread), Some(item)) = (w.thing(thing)?, w.item(item)?) else { return Ok(Now::Gone) };
    let Body::Said(said) = &item.body else { return Ok(Now::Gone) };
    let at_it = if thread.mark == Mark::Asks { Now::Waits } else { Now::AtIt };
    match said.sent {
        Sent::Waiting | Sent::Starting => return Ok(at_it),
        Sent::TakenBack => return Ok(Now::TakenBack),
        Sent::Taken if said.left_out => return Ok(Now::TakenBack),
        Sent::NotSent | Sent::Unsure | Sent::Taken => {}
    }
    let end = |other: nova_model::Item| match other.body {
        Body::Ended(end) if other.run == item.run => Some((other.n, end.why)),
        _ => None,
    };
    let end = if item.run.is_some() { w.newest(thing, 0, 200)?.into_iter().find_map(end) } else { None };
    Ok(match end {
        // A later wake's requests cannot keep a cancelled correction at work.
        Some((n, why)) if cancelled && w.kept::<Correction>(CORRECTION, item.id.0)?.is_some() => {
            Now::Ended(n, why, item.run)
        }
        // Its turn is over, but it asked something or has helpers of its own.
        Some(_) if !w.waits_of(thing)?.is_empty() => at_it,
        Some((n, why)) => Now::Ended(n, why, item.run),
        None if item.run.is_some() && w.turn(thing)?.is_some_and(|turn| Some(turn.run) == item.run) => at_it,
        None => Now::NotSent,
    })
}

/// Brings a step that has begun up to what its thread did.
fn follow(
    w: &mut Write,
    step: &mut Step,
    orders: &mut Vec<(ThingId, Order)>,
    receipts: &HashSet<(ItemId, RunId)>,
) -> Result<()> {
    if matches!(step.state, State::Todo | State::Done) {
        return Ok(());
    }
    if tools::afar::step_looks(w, step.id)? {
        if step.then.is_some() {
            tools::afar::step_leaves(w, step.id)?;
            step.state = State::Stopped(BY_YOU.into());
            if step.then.take() == Some(Next::Again) {
                step.anew();
            }
        }
        return Ok(());
    }
    let (Some(thing), Some(mut behind)) = (step.thing, w.kept::<Behind>(BEHIND, step.id.0)?) else {
        step.then = None;
        if step.at_work() {
            step.state = State::Stopped("Nobody knows what became of it.".into());
        }
        return Ok(());
    };
    let kept = behind.clone();
    if let Some(previous) = behind.previous {
        let item = w.item(behind.item)?;
        let waiting = item.as_ref().and_then(|i| i.run).is_some_and(|run| receipts.contains(&(behind.item, run)));
        let sent = item.and_then(|item| match item.body {
            Body::Said(said) if said.left_out => Some(Sent::TakenBack),
            Body::Said(said) => Some(said.sent),
            _ => None,
        });
        let sent = if sent == Some(Sent::Waiting) && step.then.is_some() {
            stops(w, thing, behind.item, orders)?;
            Some(Sent::TakenBack)
        } else {
            sent
        };
        match sent {
            Some(Sent::TakenBack) => {
                behind.item = previous;
                behind.previous = None;
                step.old = behind.original.take().filter(|words| words != &step.words);
            }
            Some(Sent::Waiting | Sent::Starting) => {}
            // A restart has no driver left to answer. Never consume the first turn's end as a receipt.
            Some(Sent::Unsure) if step.at_work() && waiting => {
                // A stop sent to the first run cannot stop a replay.
                if behind.told {
                    behind.told = false;
                    w.keep(BEHIND, step.id.0, Some(&behind))?;
                }
                return Ok(());
            }
            // A late confirmation is history once the step has given up its place.
            Some(Sent::Taken) if !step.at_work() => return Ok(()),
            Some(Sent::Unsure | Sent::NotSent) if step.then.is_none() => {
                step.state = State::Stopped("The agent did not confirm it received the correction.".into());
                return Ok(());
            }
            _ => {
                // An idle answer or expiry has no replay. Leave other work in this thread alone.
                if step.then.is_some() && (waiting || sent == Some(Sent::Unsure)) {
                    behind.told = true;
                }
                behind.previous = None;
                behind.original = None;
                behind.again = 0;
                behind.says = None;
            }
        }
    }
    // Follow a switch only once the first turn has handed the task on. Stop and status need the same message.
    if behind.previous.is_none()
        && let Some(Item { n, run: Some(run), .. }) = w.item(behind.item)?
        && w.turn(thing)?.is_none_or(|turn| turn.run != run)
        && let Some(item) = History::of(thing).handed_on(w, n, run)?
    {
        behind.item = item.id;
    }
    if step.then.is_some() && step.at_work() && !behind.told {
        behind.told = true;
        if stops(w, thing, behind.item, orders)? {
            (step.state, behind.end) = (State::Stopped(BY_YOU.into()), w.last(thing)?);
        }
    }
    let had_stopped = matches!(step.state, State::Stopped(_));
    let asked = step.then.is_some();
    let stopped = |why: &str| State::Stopped(why.into());
    let far = tools::afar::is_far(w, thing)?;
    match now(w, thing, behind.item, asked || had_stopped)? {
        Now::AtIt => step.state = State::Works,
        Now::Waits => step.state = State::Waits,
        Now::Ended(n, why, run) if n > behind.end => {
            behind.end = n;
            step.state = match (why, behind.says.take()) {
                _ if asked => stopped(BY_YOU),
                (_, Some((true, came))) => done(step, came),
                (Why::Done | Why::CutOff, Some((false, why))) => {
                    gave_up(w, thing, n, &why)?;
                    State::Stopped(why)
                }
                (Why::Done, None) => {
                    let came = gave(w, thing, run)?.map_or_else(|| "Done".into(), |text| words::line(&text));
                    done(step, came)
                }
                (Why::CutOff, None) if behind.again < AGAIN => {
                    behind.again += 1;
                    behind.item = ItemId::new();
                    w.keep(BEHIND, step.id.0, Some(&behind))?;
                    let goes = |w: &mut Write| acts::generated(w, thing, behind.item, GO_ON, How::Next, |_| true);
                    orders.extend(acts::by_itself(w, thing, goes)?);
                    State::Works
                }
                (Why::Stopped, _) => stopped(BY_YOU),
                (Why::CutOff, _) => stopped("It was cut off again and again in the middle."),
                (Why::Failed(why), _) => State::Stopped(words::line(&why)),
                (Why::Limit { .. }, _) => stopped(nova_model::plans::AT_LIMIT),
            };
        }
        // Nothing is new since it stopped.
        Now::Ended(..) => {}
        Now::TakenBack if !had_stopped => step.state = stopped("You took it back."),
        Now::NotSent if asked && !had_stopped => step.state = stopped(BY_YOU),
        // Nothing more comes from there, and its row stays to be read.
        Now::NotSent | Now::Gone if far && !had_stopped => {
            let why = tools::afar::is_over(w, thing)?;
            step.state = State::Stopped(why.unwrap_or_else(|| "It did not get through to its agent.".into()));
        }
        Now::NotSent if !had_stopped => step.state = stopped("It did not get through to its agent."),
        Now::TakenBack | Now::NotSent => {}
        Now::Gone if far => {}
        Now::Gone => (step.state, step.thing) = (stopped("Its session was deleted."), None),
    }
    if step.state == State::Done
        && step.apart()
        && let Some(other) = brings(w, thing)?
    {
        step.came.clear();
        step.state = other;
        if step.at_work() {
            // The next look finds the same end.
            return Ok(());
        }
    }
    if !step.at_work() {
        behind.told = false;
        if step.then.take() == Some(Next::Again) {
            step.anew();
        }
    }
    if behind != kept {
        w.keep(BEHIND, step.id.0, Some(&behind))?;
    }
    Ok(())
}

/// A step in a copy is done when its changes are in the project. Nothing: they are.
fn brings(w: &mut Write, thing: ThingId) -> Result<Option<State>> {
    let Some(it) = w.thing(thing)? else { return Ok(None) };
    let Some(copy) = &it.copy else { return Ok(None) };
    Ok(match &copy.is {
        Copying::ToCome | Copying::Taken | Copying::Returns => None,
        Copying::Thrown => Some(State::Stopped("What it changed was thrown away.".into())),
        Copying::There if copy.stuck.is_some() => Some(State::Waits),
        // What cannot go along waits there for the person, and for nobody else.
        Copying::There if copy.counted == it.touched && copy.changed == 0 => None,
        Copying::There if copy.counted == it.touched && !it.busy() => {
            copies::wants(w, thing, Some(Who::Me))?;
            Some(State::Works)
        }
        Copying::There | Copying::Goes(_) => Some(State::Works),
    })
}

/// Where the turn ends stands the same as at its step: nobody reads "Done" of what was not done.
fn gave_up(w: &mut Write, thing: ThingId, n: u64, why: &str) -> Result<()> {
    let Some(mut item) = w.newest_before(thing, 0, n + 1, 1)?.pop().filter(|it| it.n == n) else { return Ok(()) };
    let Body::Ended(end) = &mut item.body else { return Ok(()) };
    end.gave_up = Some(why.to_owned());
    w.put_item(item)
}

fn done(step: &mut Step, came: String) -> State {
    step.came = came;
    State::Done
}

/// Tells the thread of a step to stop. True when it has already, because nothing ran.
fn stops(w: &mut Write, thing: ThingId, item: ItemId, orders: &mut Vec<(ThingId, Order)>) -> Result<bool> {
    if tools::afar::is_far(w, thing)? {
        let works = tools::afar::at_it(w, thing, item)?;
        if works {
            tools::afar::stops(w, thing)?;
        }
        return Ok(!works);
    }
    let Some(mut item) = w.item(item)? else { return Ok(false) };
    let run = item.run;
    // Behind a turn that its agent began by itself it waits with a run of its own.
    let handed = matches!(&item.body, Body::Said(said) if said.sent == Sent::Starting);
    if let Body::Said(said) = &mut item.body
        && said.sent == Sent::Waiting
    {
        said.sent = Sent::TakenBack;
        w.put_item(item)?;
    } else if let Some(turn) = w.turn(thing)?
        && let Some(run) = run.filter(|run| handed || *run == turn.run)
    {
        if run == turn.run {
            turn::nobody_goes_on(w, thing)?;
        }
        turn::stop_run(w, run, w.last(thing)?)?;
        orders.push((thing, Order::Stop));
        return Ok(false);
    } else if w.waits_of(thing)?.is_empty() {
        return Ok(false);
    }
    if w.turn(thing)?.is_none() {
        tools::let_go(w, thing)?;
        if w.unfinished(thing)?.is_empty() {
            acts::rests(w, thing)?;
        }
    }
    Ok(true)
}

/// Whether a thread is at a step now.
pub fn is_step(w: &Write, thing: ThingId) -> Result<bool> {
    Ok(w.plans()?.iter().any(|it| it.steps.iter().any(|step| step.thing == Some(thing) && step.at_work())))
}

/// Whether the thread itself could do a step now.
pub fn free(w: &Write, thing: ThingId) -> Result<bool> {
    let said = w.unfinished(thing)?.iter().any(|item| matches!(item.body, Body::Said(_)));
    Ok(!said && w.turn(thing)?.is_none() && w.waits_of(thing)?.is_empty())
}

/// The one write in which a step begins: its state, its thread and the message with exactly its words.
fn begin(
    w: &mut Write,
    host: &Host,
    it: &mut Plan,
    at: usize,
    home: &Thing,
    orders: &mut Vec<(ThingId, Order)>,
) -> Result<()> {
    if it.steps[at].by == By::Here && !free(w, home.id)? {
        return Ok(());
    }
    let (plan, workspace) = (it.id, it.project.unwrap_or(home.workspace));
    let batch = crate::batches::of_plan(it);
    let step = &mut it.steps[at];
    if let Some(on) = step.on.clone().filter(|_| step.by != By::Here) {
        // Nova asks that computer first, and what it says decides.
        tools::afar::step_wants(w, plan, step.id, on, workspace)?;
        (step.state, step.thing) = (State::Works, None);
        (step.due, step.then, step.came) = (false, None, String::new());
        return Ok(());
    }
    let Kind::Thread { pick: usual } = &home.kind else { return Ok(()) };
    let own = if let By::Helper(own) = &step.by { own.clone() } else { None };
    let why = match own.or_else(|| usual.clone()) {
        None => Some("Nobody was chosen to do it."),
        Some(pick) if !host.has(&pick.agent) => Some("Its agent is not on this computer."),
        Some(_) if step.by != By::Here && w.workspace(workspace)?.is_none() => {
            Some("Its helper has no project to work in.")
        }
        Some(pick) => {
            let (thing, item) = (if step.by == By::Here { home.id } else { ThingId::new() }, ItemId::new());
            if thing != home.id {
                let batch = crate::batches::joins_plan(w, home, batch)?;
                w.put_thing(Thing {
                    from: Some(home.id),
                    batch,
                    copy: step.apart().then(|| host.copied(w, thing, workspace)).transpose()?,
                    ..Thing::new(
                        thing,
                        workspace,
                        Kind::Thread { pick: Some(pick) },
                        words::name(&step.words, &[]),
                        w.now,
                    )
                })?;
                crate::rooms::placed(w, thing, Some(workspace))?;
                let depth = w.chain(home.id)?.depth + 1;
                w.set_chain(thing, Chain { by: Some(home.id), depth, hops: 0 })?;
            }
            let was = step.before.first().is_some_and(|it| thing == home.id && it.thing == Some(thing));
            let was = if was { w.kept::<Behind>(BEHIND, step.id.0)? } else { None };
            let tried = was.map(|it| it.tried.unwrap_or(it.first));
            let behind = Behind {
                first: item,
                item,
                tried,
                previous: None,
                original: None,
                again: 0,
                says: None,
                told: false,
                end: 0,
            };
            w.keep(BEHIND, step.id.0, Some(&behind))?;
            w.keep(DOES, thing.0, Some(&Does { plan, step: step.id }))?;
            // An agent may have written them, and what other steps came to stands behind them.
            foreign::wrote(w, thing, item)?;
            foreign::sees(w, thing, home.id)?;
            orders.extend(acts::tried(w, thing, item, &step.words, step.before.len(), How::Next, |_| true)?);
            (step.state, step.thing) = (State::Works, Some(thing));
            None
        }
    };
    if let Some(why) = why {
        step.state = State::Stopped(why.into());
    }
    (step.due, step.then, step.came) = (false, None, String::new());
    Ok(())
}

/// That computer was asked whether it can do this step. Now it begins there, or stops with what is in the way.
pub fn begins_there(
    w: &mut Write,
    plan: PlanId,
    step: StepId,
    ready: std::result::Result<(nova_model::afar::On, Option<nova_model::afar::Repo>), nova_model::No>,
) -> Result<Vec<(ThingId, Order)>> {
    let mut orders = vec![];
    let Some(before) = w.plan(plan)? else { return Ok(orders) };
    let Some(home) = w.thing(before.thing)? else { return Ok(orders) };
    let mut it = before.clone();
    let space = it.project.unwrap_or(home.workspace);
    let Some(step) = it.steps.iter_mut().find(|it| it.id == step && it.at_work()) else { return Ok(orders) };
    let Kind::Thread { pick: usual } = &home.kind else { return Ok(orders) };
    let own = if let By::Helper(own) = &step.by { own.clone() } else { None };
    match (own.or_else(|| usual.clone()), ready) {
        (None, _) => step.state = State::Stopped("Nobody was chosen to do it.".into()),
        (_, Err(why)) => step.state = State::Stopped(words::line(&why.words)),
        // One that was written before this was refused.
        (_, Ok(_)) if step.apart() => step.state = State::Stopped(NO_COPY.into()),
        (_, Ok(_)) if crate::routines::alone(w, home.id)? => {
            step.state = State::Stopped(tools::afar::ONLY_HERE.into());
        }
        (Some(pick), Ok((on, repo))) => {
            let (thing, item) = (ThingId::new(), ItemId::new());
            let start = tools::afar::Begin {
                new: thing,
                name: words::name(&step.words, &[]),
                pick: crate::accounts::plain(&pick),
                named: true,
                follows: None,
                part: None,
                batch: crate::batches::joins_plan(w, &home, crate::batches::of_plan(&before))?,
                copy: false,
            };
            tools::afar::begins_there(w, &tools::afar::Home { me: &home, space, on, repo }, start)?;
            let behind = Behind {
                first: item,
                item,
                tried: None,
                previous: None,
                original: None,
                again: 0,
                says: None,
                told: false,
                end: 0,
            };
            w.keep(BEHIND, step.id.0, Some(&behind))?;
            w.keep(DOES, thing.0, Some(&Does { plan, step: step.id }))?;
            (step.state, step.thing) = (State::Works, Some(thing));
            let (words, times) = (step.words.clone(), step.before.len());
            w.put_plan(it.clone())?;
            orders.extend(acts::tried(w, thing, item, &words, times, How::Next, |_| true)?);
        }
    }
    w.put_plan(it.clone())?;
    shows(w, home.id, &before, &it)?;
    Ok(orders)
}

/// Another one goes on with the step that this one did, from this message on. False: it did none.
pub fn goes_to(
    w: &mut Write,
    (old, new): (ThingId, ThingId),
    item: ItemId,
    to: Option<&nova_model::afar::On>,
) -> Result<bool> {
    let Some((before, step, _)) = does(w, old)? else { return Ok(false) };
    if step.state == State::Done {
        return Ok(false);
    }
    let place = |on: &nova_model::afar::On| nova_model::plans::Elsewhere {
        host: on.host.id,
        name: tools::afar::place(Some(on)).unwrap_or_default(),
    };
    let to = to.map(place);
    // What was not begun and names the computer that is away goes along.
    let away = w.thing(old)?.and_then(|it| it.on).filter(|it| it.away.is_some() || it.lost).map(|it| it.host.id);
    let mut it = before.clone();
    for other in it.steps.iter_mut().filter(|other| other.state == State::Todo) {
        if other.on.as_ref().is_some_and(|on| Some(on.host) == away) {
            other.on.clone_from(&to);
        }
    }
    let behind = Behind {
        first: item,
        item,
        tried: None,
        previous: None,
        original: None,
        again: 0,
        says: None,
        told: false,
        end: 0,
    };
    w.keep(BEHIND, step.id.0, Some(&behind))?;
    w.keep(DOES, new.0, Some(&Does { plan: it.id, step: step.id }))?;
    if let Some(step) = it.steps.iter_mut().find(|other| other.id == step.id) {
        (step.state, step.thing, step.on) = (State::Works, Some(new), to);
        (step.due, step.then, step.came) = (false, None, String::new());
        // Then it is done when what it changed is in the project. On another computer there is no copy.
        step.copy = step.on.is_none() && (step.copy || w.thing(new)?.is_some_and(|it| it.copy.is_some()));
    }
    w.put_plan(it.clone())?;
    shows(w, it.thing, &before, &it)?;
    Ok(true)
}

/// It does a step that is at work.
pub fn is_at_step(w: &Write, thing: ThingId) -> Result<bool> {
    Ok(does(w, thing)?.is_some_and(|(_, step, _)| step.at_work()))
}

const NO_COPY: &str = "A step on another computer can have no copy of its own: what it changed would stay in that one.";

/// Its agent works on another computer, and said there how the step went.
pub fn says_from(w: &mut Write, thing: ThingId, is_done: bool, came: String) -> Result<()> {
    if let Some((_, step, behind)) = does(w, thing)?
        && step.at_work()
    {
        w.keep(BEHIND, step.id.0, Some(&Behind { says: Some((is_done, came)), ..behind }))?;
    }
    Ok(())
}

/// The row of the thread says how its plan stands, as long as the thread itself does nothing.
fn shows(w: &mut Write, thing: ThingId, before: &Plan, it: &Plan) -> Result<()> {
    if w.turn(thing)?.is_some() || w.unfinished(thing)?.iter().any(|item| matches!(item.body, Body::Said(_))) {
        return Ok(());
    }
    let Some(mut row) = w.thing(thing)? else { return Ok(()) };
    let rests = before.at_work() && !it.at_work();
    // One at a limit is no fault, and its session says itself until when.
    let stopped = it.steps.iter().find_map(|step| match &step.state {
        State::Stopped(why) if !step.state.at_limit() => Some((why, step)),
        _ => None,
    });
    if let Some(waits) = tools::waiting(w, thing)? {
        (row.mark, row.line) = waits;
    } else if rests && it.over() {
        (row.mark, row.line, row.touched) = (Mark::Fresh, "The plan is done".into(), w.now);
    } else if let Some((why, step)) = stopped.filter(|_| rests) {
        let line = format!("{}: {why}", words::name(&step.words, &[]));
        row.fails(words::line(&line));
        row.touched = w.now;
    } else if row.busy() {
        return acts::rests(w, thing);
    }
    w.put_thing(row)
}

/// The last words of a run.
fn gave(w: &Write, thing: ThingId, run: Option<RunId>) -> Result<Option<String>> {
    let words = |item: nova_model::Item| match item.body {
        Body::Words { text, .. } if item.run == run && !text.trim().is_empty() => Some(text.trim().to_owned()),
        _ => None,
    };
    Ok(w.newest(thing, 0, 200)?.into_iter().find_map(words))
}

/// How an agent hears that it does a step, or goes on with one. Nothing when the message is no such thing.
pub fn told(w: &Write, thing: ThingId, item: ItemId, said: &Said) -> Result<Option<String>> {
    if said.by != Who::Me {
        return Ok(None);
    }
    if let Some((it, step, behind)) = does(w, thing)? {
        if item == behind.first {
            return task(w, &it, &step, &said.text).map(Some);
        }
        if item == behind.item && said.text == GO_ON {
            let words = step.old.as_ref().unwrap_or(&step.words);
            let task = task(w, &it, &step, words)?;
            return Ok(Some(format!(
                "{CUT_OFF} See what is done already, do nothing a second time, and go on. {task}"
            )));
        }
    }
    Ok(None)
}

/// Behind what the person says in a thread that has a plan: how that stands.
pub fn stands(w: &Write, thing: ThingId) -> Result<String> {
    let Some(it) = w.plan(PlanId::of(thing))?.filter(|it| !it.blank()) else { return Ok(String::new()) };
    // One that is over is only new until the thread has heard of it.
    let heard = w.newest(thing, 0, 60)?.into_iter().find(|item| matches!(item.body, Body::Ended(_)));
    if it.over() && heard.is_some_and(|end| end.rev > it.rev) {
        return Ok(String::new());
    }
    Ok(all(&it))
}

fn task(w: &Write, it: &Plan, step: &Step, words: &str) -> Result<String> {
    let at = it.steps.iter().position(|other| other.id == step.id).unwrap_or(0);
    let mut text = format!("{STEP}{} ({}) of a plan that the person started", at + 1, short(step.id.0));
    if !it.title.is_empty() {
        text += &format!(": \"{}\"", plain(&it.title));
    }
    text += ". Do this step and nothing else, the others are seen to.";
    if !step.folder.is_empty() {
        text += &format!(" Work only in the folder {}: others may be at work beside it.", plain(&step.folder));
    }
    if !step.done_when.is_empty() {
        text += &format!(" It is done when: {}.", plain(&step.done_when).trim_end_matches('.'));
    }
    text += " End with one short sentence on what came of it, the person sees that beside the step. If it cannot be done, \
             say so with the tool plan: {\"state\": \"stopped\", \"came\": \"why\"}. What only the person can decide, ask \
             with the tool ask.";
    text += &format!("\n\n{}", marked("message", "the person", words));
    let mut before = vec![];
    for need in it.needs(at) {
        let Some(need) = it.step(need) else { continue };
        let behind = w.kept::<Behind>(BEHIND, need.id.0)?;
        // What this very thread did it knows.
        let from = need.thing.filter(|thing| Some(*thing) != step.thing).zip(behind);
        let gave = match &from {
            Some((thing, behind)) => gave(w, *thing, w.item(behind.item)?.and_then(|item| item.run))?,
            None => None,
        };
        let gave = gave.filter(|gave| gave.len() >= need.came.len()).unwrap_or_else(|| need.came.clone());
        if !gave.is_empty() {
            // Another helper may have done a part of it first.
            let first = from.map_or(Ok(String::new()), |(thing, _)| tools::relay::finished(w, thing))?;
            let first = if first.is_empty() { first } else { words::clip(&first, GAVE) + "\n" };
            before.push(format!("{}\n{first}{}", plain(&need.words), words::clip(&gave, GAVE)));
        }
    }
    if !before.is_empty() {
        text += &format!("\n\nWhat came of the steps before it:\n{}", data("other steps", &before.join("\n\n")));
    }
    // Others hear what the agent of a room says, so there it knows only what it needs.
    if rooms::table(w, step.thing.unwrap_or(it.thing))?.is_some() {
        return Ok(text);
    }
    let why = if it.why.is_empty() { String::new() } else { format!("Why: {}\n", plain(&it.why)) };
    let steps: Vec<_> = it.real().enumerate().map(|(at, it)| format!("{}. {}", at + 1, plain(&it.words))).collect();
    text += &format!("\n\nAll of the plan:\n{}", data("the plan", &format!("{why}{}", steps.join("\n"))));
    Ok(text)
}

/// A plan as a model reads it: one line for each step.
fn all(it: &Plan) -> String {
    let number = |id: StepId| it.steps.iter().position(|step| step.id == id).map_or(0, |at| at + 1);
    let numbers = |all: &[StepId]| all.iter().map(|id| number(*id).to_string()).collect::<Vec<_>>().join(", ");
    let mut lines = vec![];
    if !it.title.is_empty() {
        lines.push(plain(&it.title));
    }
    if !it.why.is_empty() {
        lines.push(plain(&it.why));
    }
    for (at, step) in it.steps.iter().enumerate() {
        let state = match &step.state {
            _ if step.proposed() => "proposed, the person has not taken it yet".into(),
            State::Todo if step.due => match it.holds(at) {
                Some(Holds::Needs(needs)) => format!("comes after {}", numbers(&needs)),
                Some(Holds::Folder(other)) => format!("comes after {}, which works in the same folder", number(other)),
                _ => "comes next".into(),
            },
            State::Todo => "not started".into(),
            State::Works => "at work".into(),
            State::Waits => "waits for the person".into(),
            State::Done if step.came.is_empty() => "done".into(),
            State::Done => format!("done: {}", plain(&step.came)),
            State::Stopped(why) => format!("stopped: {}", plain(why)),
        };
        let mut line = format!("{} {} | {} | {state}", at + 1, short(step.id.0), plain(&step.words));
        let mut more = |what: &str| line += &format!(" | {what}");
        if let By::Helper(pick) = &step.by {
            more(&pick.as_ref().map_or("helper".into(), |pick| format!("helper {}", plain(&pick.agent))));
        }
        if let Some(on) = &step.on {
            more(&format!("on {}", plain(&on.name)));
        }
        if let Some(needs) = &step.needs {
            more(&if needs.is_empty() { "needs nothing".into() } else { format!("needs {}", numbers(needs)) });
        }
        if !step.done_when.is_empty() {
            more(&format!("done when: {}", plain(&step.done_when)));
        }
        if !step.folder.is_empty() {
            more(&format!("in {}", plain(&step.folder)));
        }
        if step.apart() {
            more("in its own copy of the project");
        }
        if let Some(thing) = step.thing {
            more(&format!("session {}", short(thing.0)));
        }
        if step.yours {
            more("in the person's own words");
        }
        if step.old.is_some() {
            more("the person changed its words after it began");
        }
        lines.push(line);
    }
    lines.join("\n")
}

fn wants(w: &mut Write, (host, places): (&Host, &Places), me: &Me, call: Uuid, want: Want) -> Result<String> {
    let Want::Plan { title, why, steps, change, project, state, came } = want else {
        return refuse(NoCode::Invalid, "This is not a plan.");
    };
    let home = me.thing.id;
    let (title, why, came) = (given(title), given(why), given(came));
    if w.item(ItemId(call))?.is_some() {
        return Ok("It is written down.".into());
    }
    if state == Some(PlanState::Removed) {
        return removes(w, me, call);
    }
    if state.is_some() || came.is_some() {
        return own(w, me, call, state, came);
    }
    let old = of(w, home)?;
    let removed = old.gone;
    let before = old.open().or_else(|why| refuse(NoCode::Late, why))?;
    if title.is_none() && why.is_none() && steps.is_empty() && project.is_none() {
        return Ok(if before.blank() {
            "This session has no plan yet.".into()
        } else {
            format!("{}\n{CHANGES}", data("the plan of this session", &all(&before)))
        });
    }
    let mut it = before.clone();
    let proposes = it.begun() && !it.over();
    if proposes && (!change || steps.is_empty()) {
        return refuse(NoCode::Late, BEGUN);
    }
    if it.over() && !change {
        // The one before is done, and its threads stay where they are.
        it = Plan { rev: before.rev, starts: before.starts, ..Plan::new(home, w.now) };
    }
    if title.as_ref().is_some_and(|it| it.len() > TITLE) || why.as_ref().is_some_and(|it| it.len() > WORDS) {
        return refuse(NoCode::Invalid, "A title of a few words and one sentence why, please.");
    }
    if !proposes {
        it.title = title.map_or(it.title, |title| plain(&title));
        it.why = why.map_or(it.why, |why| why.split_whitespace().collect::<Vec<_>>().join(" "));
        it.project = given(project).map(|to| host.project(w, me, &to)).transpose()?.or(it.project);
    }
    let kept = if change {
        for (at, one) in steps.into_iter().enumerate() {
            changes((host, places), me, &mut it, one, StepId(Uuid::new_v5(&call, &at.to_le_bytes())), proposes)?;
        }
        vec![]
    } else if steps.is_empty() {
        vec![]
    } else {
        writes((host, places), me, &mut it, steps, call)?
    };
    if it.steps.len() > STEPS {
        return refuse(NoCode::Invalid, "A plan has sixty steps at most. Put small ones together.");
    }
    let helps = it.steps.iter().any(|step| step.by != By::Here);
    if helps && it.project.is_none() && w.workspace(me.thing.workspace)?.is_none() {
        return refuse(NoCode::Invalid, "Say in which project its helpers work: its name or its folder.");
    }
    // Asks whether some of them wait for each other, and changes nothing.
    it.does(&DoPlan::Rules { thing: home, at_once: it.at_once, together: it.together })
        .or_else(|why| refuse(NoCode::Invalid, why))?;
    if removed {
        clears(w, home)?;
    }
    leaves(w, &before, &it)?;
    let name = if it.title.is_empty() { format!("{} steps", it.real().count()) } else { it.title.clone() };
    tools::did_as(w, me, ItemId(call), Doing::Plan, Some(home), &name)?;
    let then = if proposes {
        "The person sees this beside the step. It counts when they take it."
    } else {
        "The person sees it at the box of this session, changes it and starts it. Do not begin yourself: end your turn with one \
         sentence."
    };
    let kept = if kept.is_empty() {
        String::new()
    } else {
        format!(" These are the person's own, so they stayed: {}.", kept.join("; "))
    };
    let text = data("the plan of this session", &all(&it));
    w.put_plan(it)?;
    Ok(format!("{then}{kept}\n{text}\n{CHANGES}"))
}

/// All of it goes, as with a press of the person, and they can have it back where the talk says so.
fn removes(w: &mut Write, me: &Me, call: Uuid) -> Result<String> {
    let home = me.thing.id;
    let before = of(w, home)?;
    if before.blank() {
        return Ok("This session has no plan.".into());
    }
    let mut it = before.clone();
    it.does(&DoPlan::Remove { thing: home }).or_else(|why| refuse(NoCode::Late, why))?;
    // A stop for the step that this very turn does would cut off the turn, and the person said more than that.
    for step in it.steps.iter_mut().filter(|step| step.thing == Some(home) && step.at_work()) {
        (step.state, step.then) = (State::Stopped(BY_YOU.into()), None);
    }
    leaves(w, &before, &it)?;
    tools::did_as(w, me, ItemId(call), Doing::Removed, Some(home), &before.called())?;
    w.put_plan(it)?;
    Ok("The plan is gone, and its helpers stop. The person sees Undo beside this. Go on with what else they said: this turn \
        does not end with it."
        .into())
}

/// How the step went that this very thread does.
fn own(w: &mut Write, me: &Me, call: Uuid, state: Option<PlanState>, came: Option<String>) -> Result<String> {
    let thing = me.thing.id;
    let is_done = state != Some(PlanState::Stopped);
    let came = came.map(|came| words::line(&came)).or(is_done.then(|| "Done".into()));
    if let Some(said) = tools::afar::step_went(w, me, call, is_done, came.as_deref())? {
        return Ok(said);
    }
    let Some((mut it, step, behind)) = does(w, thing)?.filter(|(_, step, _)| step.state != State::Done) else {
        return refuse(NoCode::Invalid, "You do no step of a plan now. With title and steps you write one.");
    };
    if behind.previous.is_some() {
        return refuse(NoCode::Late, "The person changed this step. Wait for the new words before reporting on it.");
    }
    let Some(came) = came else {
        return refuse(NoCode::Invalid, WHY);
    };
    // Its words stand at the step, so the talk has no second line of them.
    tools::did_as(w, me, ItemId(call), Doing::Plan, Some(it.thing), "")?;
    if step.at_work() {
        w.keep(BEHIND, step.id.0, Some(&Behind { says: Some((is_done, came)), ..behind }))?;
        return Ok("The person sees this beside the step when your turn ends.".into());
    }
    // It had stopped, and the person went on with it here.
    if let Some(step) = it.steps.iter_mut().find(|other| other.id == step.id) {
        if is_done {
            decisions::helped(w, thing)?;
            step.state = done(step, came);
        } else {
            step.state = State::Stopped(came);
        }
    }
    w.put_plan(it)?;
    Ok("The person sees this beside the step.".into())
}

/// The step that is meant, by its id or its number.
fn find(steps: &[Step], name: &str) -> Result<usize> {
    let name = name.trim();
    let at = match name.parse::<usize>() {
        Ok(number) if name.len() < 4 => number.checked_sub(1).filter(|at| *at < steps.len()),
        _ => steps.iter().position(|step| is(step.id.0, name)),
    };
    at.map_or_else(|| refuse(NoCode::Missing, format!("There is no step {} in this plan.", plain(name))), Ok)
}

/// What a step is told to be beside its words. None of it is said: it stays.
fn fields((host, places): (&Host, &Places), me: &Me, step: &mut Step, one: &WantStep) -> Result<()> {
    if let Some(folder) = &one.folder {
        if folder.len() > TITLE {
            return refuse(NoCode::Invalid, "This folder has too long a name.");
        }
        step.folder = plain(folder);
    }
    step.copy = one.copy.unwrap_or(step.copy);
    if let Some(name) = &one.computer {
        step.on = places.get(name).cloned().flatten();
        if step.on.is_some() && step.by == By::Here {
            step.by = By::Helper(None);
        }
    }
    let (agent, model, effort) = (given(one.agent.clone()), given(one.model.clone()), given(one.effort.clone()));
    let usual = if let Kind::Thread { pick: Some(pick) } = &me.thing.kind { Some(pick.agent.clone()) } else { None };
    if agent.is_some() || model.is_some() || effort.is_some() {
        let (agent, model, effort) = match host.names((agent.clone(), model.clone(), effort.clone())) {
            Err(_) if step.on.is_some() => (agent, model, effort),
            names => names?,
        };
        let effort = effort.map(|it| it.to_lowercase());
        let named = agent.is_some();
        let Some(agent) = agent.or(usual) else { return refuse(NoCode::Invalid, "Say which agent.") };
        let mut pick = Pick { agent, model, effort };
        if step.on.is_none() {
            pick = host.meant(pick, named)?;
        } else if !named && let Ok(it) = host.meant(pick.clone(), named) {
            // Another computer has its own models and finds them when the step begins there. Only whose this one is, is known here.
            pick.agent = it.agent;
        }
        step.by = By::Helper(Some(pick));
    } else if let Some(helper) = one.helper {
        match (&step.by, helper) {
            (By::Helper(_), true) => {}
            (_, true) => step.by = By::Helper(None),
            (_, false) => step.by = By::Here,
        }
    }
    // Only now it is known who does it.
    if step.copy && step.elsewhere().is_some() {
        return refuse(NoCode::Invalid, format!("{NO_COPY} Give copy: false."));
    }
    Ok(())
}

fn text(words: Option<&String>, most: usize) -> Result<Option<String>> {
    let words = words.map(|words| words.trim().to_owned()).filter(|words| !words.is_empty());
    match words {
        Some(words) if words.len() > most => {
            refuse(NoCode::Invalid, "This is too long for a step. Put it in a file and name that.")
        }
        words => Ok(words),
    }
}

/// The whole list anew, before it is started. Gives the words of those that the person wrote and that are not in it.
fn writes(
    (host, places): (&Host, &Places),
    me: &Me,
    it: &mut Plan,
    all: Vec<WantStep>,
    call: Uuid,
) -> Result<Vec<String>> {
    let mut old = std::mem::take(&mut it.steps);
    let was = old.clone();
    for (at, one) in all.iter().enumerate() {
        let words = text(one.words.as_ref(), WORDS)?;
        let there = match &one.step {
            Some(name) => Some(was[find(&was, name)?].id),
            None => was.iter().find(|step| Some(&step.words) == words.as_ref()).map(|step| step.id),
        };
        let there = there.and_then(|id| old.iter().position(|step| step.id == id)).map(|at| old.remove(at));
        let mut step = match (there, &words) {
            (Some(step), _) => step,
            (None, Some(words)) => Step::new(StepId(Uuid::new_v5(&call, &at.to_le_bytes())), words),
            (None, None) => return refuse(NoCode::Invalid, format!("Step {} has no words.", at + 1)),
        };
        if let Some(words) = words.filter(|words| *words != step.words) {
            if step.yours {
                let what = What::Words { words, done_when: None };
                step.propose(me.thing.id, what);
            } else {
                step.words = words;
            }
        }
        step.done_when = text(one.done.as_ref(), WORDS)?.unwrap_or(step.done_when);
        if step.by == By::Here && me.nova && one.helper.is_none() {
            step.by = By::Helper(None);
        }
        fields((host, places), me, &mut step, one)?;
        it.steps.push(step);
    }
    // What the person wrote stays, where it stood.
    let stay: Vec<Step> = old.into_iter().filter(|step| step.yours).collect();
    let kept = stay.iter().map(|step| plain(&step.words)).collect();
    // Before those are put in, so that a number is one of this list.
    for (at, one) in all.iter().enumerate() {
        let Some(needs) = &one.needs else { continue };
        let needs = needs.iter().map(|name| Ok(it.steps[find(&it.steps, name)?].id)).collect::<Result<_>>()?;
        it.steps[at].needs = Some(needs);
    }
    for step in stay {
        let place = was.iter().position(|it| it.id == step.id).unwrap_or(0);
        let below = |above: &Step| it.steps.iter().position(|step| step.id == above.id).map(|at| at + 1);
        let at = was[..place].iter().rev().find_map(below).unwrap_or(place.min(it.steps.len()));
        it.steps.insert(at, step);
    }
    let ids: Vec<StepId> = it.steps.iter().map(|step| step.id).collect();
    for needs in it.steps.iter_mut().filter_map(|step| step.needs.as_mut()) {
        needs.retain(|need| ids.contains(need));
    }
    Ok(kept)
}

/// One step of a plan that is there. `proposes`: it was started, so this only stands beside it.
fn changes(
    (host, places): (&Host, &Places),
    me: &Me,
    it: &mut Plan,
    one: WantStep,
    new: StepId,
    proposes: bool,
) -> Result<()> {
    let from = me.thing.id;
    let (words, done) = (text(one.words.as_ref(), WORDS)?, text(one.done.as_ref(), WORDS)?);
    let needs = match &one.needs {
        Some(all) => Some(all.iter().map(|name| Ok(it.steps[find(&it.steps, name)?].id)).collect::<Result<Vec<_>>>()?),
        None => None,
    };
    let Some(name) = &one.step else {
        let Some(words) = words else {
            return refuse(NoCode::Invalid, "Say what the new step is, or which one changes.");
        };
        let mut step = Step::new(new, &words);
        (step.done_when, step.needs) = (done.unwrap_or_default(), needs);
        if me.nova {
            step.by = By::Helper(None);
        }
        fields((host, places), me, &mut step, &one)?;
        if proposes {
            step.propose(from, What::New);
        }
        let at =
            one.after.as_ref().map(|after| find(&it.steps, after)).transpose()?.map_or(it.steps.len(), |at| at + 1);
        it.steps.insert(at, step);
        return Ok(());
    };
    let at = find(&it.steps, name)?;
    let step = &mut it.steps[at];
    // What is itself only proposed is no part of the plan yet, so it changes at once.
    let proposes = proposes && !step.proposed();
    let wish = proposes || step.yours;
    if one.drop {
        if wish {
            step.propose(from, What::Gone);
            return Ok(());
        }
        let (thing, step) = (it.thing, step.id);
        return it.does(&DoPlan::Step { thing, step, set: Set::Gone }).or_else(|why| refuse(NoCode::Late, why));
    }
    let others = needs.is_some() || one.helper.is_some() || one.agent.is_some() || one.model.is_some();
    if proposes && (others || one.effort.is_some() || one.folder.is_some()) {
        return refuse(
            NoCode::Forbidden,
            "It has started: who does a step, where and after what is changed by the person.",
        );
    }
    let new = words.filter(|words| *words != step.words);
    if wish && (new.is_some() || done.as_ref().is_some_and(|done| *done != step.done_when)) {
        let what = What::Words { words: new.unwrap_or_else(|| step.words.clone()), done_when: done };
        step.propose(from, what);
    } else if !wish {
        step.words = new.unwrap_or_else(|| step.words.clone());
        step.done_when = done.unwrap_or_else(|| step.done_when.clone());
    }
    step.needs = needs.or(step.needs.take());
    fields((host, places), me, &mut it.steps[at], &one)
}
