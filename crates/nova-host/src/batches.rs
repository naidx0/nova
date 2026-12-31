//! The helpers that one session started for one message. Each names its batch in the write that makes it, so nobody guesses
//! later. A helper of a helper names none: it is in the batch of the one on top.

use crate::{acts, foreign, plans, tools::refuse, turn::Order, words};
use nova_model::{
    Act, Batch, BatchId, Body, DoBatch, Item, ItemId, Ms, NoCode, Said, StartedBy, Thing, ThingId, Who, goals::Stage,
    own_words, plain_line, plans::Plan,
};
use nova_store::{Error, Result, Write};
use uuid::Uuid;

/// Under this name the store keeps for a session which message it is at, or was at last.
const AT: &str = "at-message";
/// So many letters of the first line go over the line.
const LINE: usize = 160;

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
    let item = w.kept::<ItemId>(AT, session.id.0)?.map_or(Ok(None), |id| w.item(id))?;
    let Some(item) = item else { return opens(w, session.id, session.id.0, None).map(Some) };
    if let Some(plan) = plans::step_of(w, session.id, item.id)? {
        return joins_plan(w, session, of_plan(&plan));
    }
    let by = started_by(w, session, &item)?;
    opens(w, session.id, item.id.0, by).map(Some)
}

/// What a plan goes by here. Each time that it is started is one.
pub fn of_plan(plan: &Plan) -> (Uuid, String) {
    (Uuid::new_v5(&plan.id.0, &plan.starts.to_be_bytes()), plan.title.clone())
}

/// The batch of a step of this plan, whoever does it.
pub fn joins_plan(w: &mut Write, home: &Thing, (what, title): (Uuid, String)) -> Result<Option<BatchId>> {
    if home.from.is_some() {
        return Ok(None);
    }
    opens(w, home.id, what, Some(StartedBy::Named(title))).map(Some)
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

fn opens(w: &mut Write, of: ThingId, what: Uuid, by: Option<StartedBy>) -> Result<BatchId> {
    let id = BatchId::of(of, what);
    if w.batch(id)?.is_none() {
        w.put_batch(Batch { id, rev: 0, of, by, made: w.now, away: vec![] })?;
    }
    Ok(id)
}

/// The session is deleted, and nobody can look at them any more.
pub fn deleted(w: &mut Write, session: ThingId) -> Result<()> {
    w.batches()?.into_iter().filter(|it| it.of == session).try_for_each(|it| w.delete_batch(it.id))
}

/// One press. All of it is in the write of its act: after a kill either every one of these is so, or none.
pub fn press(
    w: &mut Write,
    (batch, things, does): (BatchId, &[ThingId], DoBatch),
    at: Option<Ms>,
    nova: ThingId,
    agent_is_here: impl Fn(&str) -> bool,
) -> Result<Vec<(ThingId, Order)>> {
    let Some(mut it) = w.batch(batch)? else { return refuse(NoCode::Missing, "These helpers are not there any more.") };
    let mut orders = vec![];
    let mut act = |w: &mut Write, act: Act| match acts::perform(w, &act, Who::Me, nova, true, &agent_is_here) {
        Ok(then) => {
            orders.extend(then);
            Ok(true)
        }
        // It ended by itself in that moment, say. That is no reason to leave the others at it.
        Err(Error::No(_)) => Ok(false),
        Err(e) => Err(e),
    };
    // Whoever started another one is first, so that it does not go on with what comes of that.
    let mut its = vec![];
    for id in things {
        if let Some(row) = w.thing(*id)?.filter(Thing::is_thread)
            && is_in(w, &row, batch)?
        {
            its.push((w.chain(*id)?.depth, row));
        }
    }
    its.sort_by_key(|(depth, _)| *depth);
    match does {
        DoBatch::Stop => {
            let mut any = false;
            for (_, row) in its {
                any |= match (row.inside, row.from, row.call) {
                    (true, Some(thing), Some(call)) => row.busy() && act(w, Act::StopCall { thing, call })?,
                    (true, ..) => false,
                    _ => act(w, Act::Stop { thing: row.id })?,
                };
            }
            if !any {
                return refuse(NoCode::Late, "Nothing is running here.");
            }
        }
        DoBatch::PutAway => {
            for (_, row) in its.into_iter().filter(|(_, row)| row.inside || !row.settled) {
                if row.inside || act(w, Act::Settle { id: row.id, settled: true, at })? {
                    it.away.retain(|id| *id != row.id);
                    it.away.push(row.id);
                }
            }
            w.put_batch(it)?;
        }
        DoBatch::BringBack => {
            for id in std::mem::take(&mut it.away) {
                // One that was spoken to is back already.
                if w.thing(id)?.is_some_and(|row| row.settled && !row.inside) {
                    act(w, Act::Settle { id, settled: false, at })?;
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
