//! The helpers that one session started for one message. Each names its batch in the write that makes it, so nobody guesses
//! later. A helper of a helper names none: it is in the batch of the one on top.

use crate::{Host, acts, foreign, loops, plans, tools::refuse, turn::Order, words};
use nova_model::{
    Act, Batch, BatchId, Body, DoBatch, HAD_ENDED_GOES_ON, Item, ItemId, Ms, NoCode, RunId, Said, Sent, StartedBy,
    Thing, ThingId, Who, goals::Stage, own_words, plain_line, plans::Plan,
};
use nova_store::{Error, Keep, Result, Write};
use std::{cmp::Reverse, sync::Arc};
use tokio::task::spawn_blocking;
use uuid::Uuid;

/// Under this name the store keeps for a session which message it is at, or was at last.
const AT: &str = "at-message";
/// So many letters of the first line go over the line.
const LINE: usize = 160;
/// So many of before go into one write.
const PART: usize = 100;

/// The session took this message. What only brings back what its helpers did, or lets it go on, is not another one.
pub fn took(w: &mut Write, item: &Item) -> Result<()> {
    if let Body::Said(said) = &item.body
        && let Some(session) = w.thing(item.thing)?.filter(|it| it.from.is_none())
        && begins(w, &session, item.id, said)?
    {
        w.keep(AT, session.id.0, Some(&item.id))?;
    }
    Ok(())
}

fn begins(w: &Write, session: &Thing, item: ItemId, said: &Said) -> Result<bool> {
    if !said.answers.is_empty() || said.text == words::GO_ON {
        return Ok(false);
    }
    Ok(match &said.by {
        // Nova wrote it in the name of the person, or an agent did.
        Who::Me if foreign::is_wrote(w, session.id, item)? => plans::step_of(w, session.id, item)?.is_some(),
        Who::Me | Who::Person(_) | Who::Caller(_) => true,
        // Nova sends it on towards what the person said once.
        Who::Agent(_) if session.goal.as_ref().is_some_and(|it| it.is == Stage::Works) => false,
        Who::Agent(by) => *by != session.id && w.thing(*by)?.is_none_or(|it| it.from != Some(session.id)),
    })
}

/// The batch of a helper that this session starts now.
pub fn joins(w: &mut Write, session: &Thing) -> Result<Option<BatchId>> {
    if session.from.is_some() {
        return Ok(None);
    }
    let item = match w.kept::<ItemId>(AT, session.id.0)? {
        Some(id) => w.item(id)?,
        // It took that one before this was written down.
        None => {
            let all = w.starts(session.id)?;
            let run = w.turn(session.id)?.map_or(RunId(Uuid::max()), |it| it.run);
            let item = message(w, session, &all, (run, u64::MAX))?;
            item.as_ref().map_or(Ok(()), |it| w.keep(AT, session.id.0, Some(&it.id)))?;
            item
        }
    };
    batch_of(w, session, item, w.now).map(Some)
}

fn batch_of(w: &mut Write, session: &Thing, item: Option<Item>, made: Ms) -> Result<BatchId> {
    let Some(item) = item else { return opens(w, session.id, session.id.0, None, made) };
    if let Some(plan) = plans::step_of(w, session.id, item.id)? {
        let (what, title) = of_plan(&plan);
        return opens(w, session.id, what, Some(StartedBy::Named(title)), made);
    }
    let by = started_by(w, session, &item)?;
    opens(w, session.id, item.id.0, by, made)
}

/// The last message that the session had taken when it did what stands at this place in this turn. Which turn took it counts,
/// and not when it was written: it can have waited until that was over.
fn message(w: &Write, session: &Thing, all: &[Item], (run, place): (RunId, u64)) -> Result<Option<Item>> {
    let at = |it: &Item| Some((it.run?, it.stands.unwrap_or(it.n)));
    let mut said: Vec<_> = all.iter().filter_map(|it| Some((at(it)?, it))).collect();
    said.retain(|(at, _)| *at <= (run, place));
    said.sort_by_key(|(at, _)| Reverse(*at));
    for (_, item) in said {
        if let Body::Said(it) = &item.body
            && !matches!(it.sent, Sent::Waiting | Sent::TakenBack)
            && begins(w, session, item.id, it)?
        {
            return Ok(Some(item.clone()));
        }
    }
    Ok(None)
}

/// Helpers of before the update, once, behind the start and in parts.
pub async fn from_before(host: Arc<Host>) {
    let Some(Err(e)) = loops::joined(spawn_blocking(move || puts_in(&host)).await) else { return };
    // Whoever still has none gets it at the next start.
    eprintln!("Helpers from before: {e}");
}

fn puts_in(host: &Arc<Host>) -> Result<()> {
    let finder = host.core().store.finder()?;
    for (session, helpers) in finder.unbatched()? {
        let all = finder.starts(session)?;
        // Within an agent's program it is the call, and else the line in the talk.
        let line = |id: ThingId| all.iter().find(|it| matches!(&it.body, Body::Did(did) if did.thing == Some(id)));
        let mut its = vec![];
        for it in helpers {
            let call = it.call.map_or(Ok(None), |id| finder.item(id))?;
            its.push((it.id, it.made, call.as_ref().or_else(|| line(it.id)).and_then(|it| Some((it.run?, it.n)))));
        }
        its.sort_by_key(|(id, made, _)| (*made, *id));
        for part in its.chunks(PART) {
            host.write(Keep::Soon, |w| {
                let Some(session) = w.thing(session)? else { return Ok(()) };
                for (id, made, at) in part {
                    let Some(row) = w.thing(*id)?.filter(|it| it.batch.is_none()) else { continue };
                    let batch = match (plans::plan_of(w, *id)?, at) {
                        (Some(plan), _) => {
                            let (what, title) = of_plan(&plan);
                            opens(w, session.id, what, Some(StartedBy::Named(title)), *made)?
                        }
                        (None, Some(at)) => {
                            let item = message(w, &session, &all, *at)?;
                            batch_of(w, &session, item, *made)?
                        }
                        (None, None) => batch_of(w, &session, None, *made)?,
                    };
                    w.put_thing(Thing { batch: Some(batch), ..row })?;
                }
                Ok(())
            })?;
        }
    }
    Ok(())
}

/// What a plan goes by here. Each time that it is started is one.
pub fn of_plan(plan: &Plan) -> (Uuid, String) {
    (plan.round(), plan.title.clone())
}

/// The batch of a step of this plan, whoever does it.
pub fn joins_plan(w: &mut Write, home: &Thing, (what, title): (Uuid, String)) -> Result<Option<BatchId>> {
    if home.from.is_some() {
        return Ok(None);
    }
    opens(w, home.id, what, Some(StartedBy::Named(title)), w.now).map(Some)
}

fn started_by(w: &Write, session: &Thing, item: &Item) -> Result<Option<StartedBy>> {
    let Body::Said(said) = &item.body else { return Ok(None) };
    Ok(match &said.by {
        Who::Me | Who::Person(_) => {
            let line = plain_line(own_words(&said.text));
            let line = if line.is_empty() { said.files.first().cloned().unwrap_or_default() } else { line };
            Some(StartedBy::Said { item: item.id, n: item.n, line: words::clip(&line, LINE) })
        }
        Who::Caller(it) => Some(StartedBy::Named(it.name.clone())),
        Who::Agent(_) if session.routine.is_some() => {
            let routine = session.routine.map_or(Ok(None), |it| w.routine(it))?;
            routine.map(|it| StartedBy::Named(it.called()))
        }
        Who::Agent(by) => w.thing(*by)?.map(|it| StartedBy::Named(it.name)),
    })
}

fn opens(w: &mut Write, of: ThingId, what: Uuid, by: Option<StartedBy>, made: Ms) -> Result<BatchId> {
    let id = BatchId::of(of, what);
    match w.batch(id)? {
        None => w.put_batch(Batch { id, rev: 0, of, by, made, away: vec![], settled: vec![] })?,
        // Another one of it was started since the update, before this one of before had its turn.
        Some(it) if it.made > made => w.put_batch(Batch { made, ..it })?,
        Some(_) => {}
    }
    Ok(id)
}

/// The session is deleted, and nobody can look at them any more.
pub fn deleted(w: &mut Write, session: ThingId) -> Result<()> {
    w.batches()?.into_iter().filter(|it| it.of == session).try_for_each(|it| w.delete_batch(it.id))
}

/// One press. All of it is in the write of its act: after a kill either every one of these is so, or none. `tasks`, `with`: see
/// `Act::Batch`.
pub fn press(
    w: &mut Write,
    (batch, things, does): (BatchId, &[ThingId], DoBatch),
    (tasks, with): (&[u32], &[ItemId]),
    at: Option<Ms>,
    nova: ThingId,
    agent_is_here: impl Fn(&str) -> bool,
) -> Result<Vec<(ThingId, Order)>> {
    let Some(mut it) = w.batch(batch)? else { return refuse(NoCode::Missing, "These helpers are not there any more.") };
    let mut orders = vec![];
    // Those that had ended, while something else is at work there by now.
    let mut go_on = vec![];
    let mut act = |w: &mut Write, row: &Thing, act: Act| {
        match acts::perform(w, &act, Who::Me, nova, true, &agent_is_here) {
            Ok(then) => {
                orders.extend(then);
                Ok(true)
            }
            // It ended by itself in that moment, say. That is no reason to leave the others at it.
            Err(Error::No(no)) => {
                if no.words == HAD_ENDED_GOES_ON {
                    go_on.push(row.name.clone());
                }
                Ok(false)
            }
            Err(e) => Err(e),
        }
    };
    // Whoever started another one is first, so that it does not go on with what comes of that.
    let mut its = vec![];
    for (n, id) in things.iter().enumerate() {
        if let Some(row) = w.thing(*id)?.filter(Thing::is_thread)
            && is_in(w, &row, batch)?
        {
            its.push((w.chain(*id)?.depth, row, tasks.get(n).copied().unwrap_or_default()));
        }
    }
    its.sort_by_key(|(depth, ..)| *depth);
    match does {
        DoBatch::Stop => {
            let mut any = false;
            for (_, row, task) in its {
                any |= match (row.inside, row.from, row.call) {
                    (true, Some(thing), Some(call)) => row.busy() && act(w, &row, Act::StopCall { thing, call })?,
                    (true, ..) => false,
                    _ if task == 0 => act(w, &row, Act::Stop { thing: row.id })?,
                    _ => act(w, &row, Act::Halt { thing: row.id, task, now: false, with: with.to_vec() })?,
                };
            }
            if !any {
                return refuse(
                    NoCode::Late,
                    if go_on.is_empty() { "Nothing is running here." } else { HAD_ENDED_GOES_ON },
                );
            }
            if let Some(says) = words::had_ended(&go_on) {
                w.add(it.of, ItemId::new(), None, Body::Note(says))?;
            }
        }
        DoBatch::PutAway => {
            for (_, row, _) in its {
                let was = row.settled && !row.inside;
                let known = it.away.contains(&row.id);
                if row.inside || was || act(w, &row, Act::Settle { id: row.id, settled: true, at })? {
                    if !known {
                        it.away.push(row.id);
                    }
                    if !was {
                        it.settled.retain(|id| *id != row.id);
                    } else if !known {
                        it.settled.push(row.id);
                    }
                }
            }
            w.put_batch(it)?;
        }
        DoBatch::BringBack => {
            let back = |id: &mut ThingId| things.is_empty() || things.contains(id);
            for id in it.away.extract_if(.., back).collect::<Vec<_>>() {
                let was = it.settled.iter().position(|one| *one == id).map(|at| it.settled.remove(at)).is_some();
                // One that was spoken to is back already.
                if let Some(row) = w.thing(id)?.filter(|row| !was && row.settled && !row.inside) {
                    act(w, &row, Act::Settle { id, settled: false, at })?;
                }
            }
            w.put_batch(it)?;
        }
    }
    Ok(orders)
}

/// Whether it was started for this message, by whoever.
fn is_in(w: &Write, helper: &Thing, batch: BatchId) -> Result<bool> {
    let mut top = helper.clone();
    // No chain is longer. Two that name each other would be one without an end.
    for _ in 0..8 {
        if top.batch.is_some() {
            break;
        }
        let Some(above) = top.from.map(|id| w.thing(id)).transpose()?.flatten() else { break };
        top = above;
    }
    Ok(top.batch == Some(batch))
}
