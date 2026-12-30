//! What the person typed in a thread and did not send yet, from each device. See `nova_model::DoDraft` for the rule. No
//! agent reads it, and a guest never hears that it is there.

use crate::acts::OLD;
use nova_model::{DoDraft, Kind, NoCode, ThingId, begins, drafts::LONG};
use nova_store::{Error, Result, Write, no};

/// One device wrote something, or nothing any more.
pub fn perform(w: &mut Write, act: &DoDraft) -> Result<()> {
    if let Some(last) = act.last {
        w.forget_act(last)?;
    }
    // It was deleted while that device slept. Nobody misses the words.
    let Some(thing) = w.thing(act.thing)? else { return Ok(()) };
    if !matches!(thing.kind, Kind::Thread { .. } | Kind::Room) {
        return Err(Error::No(no(NoCode::Invalid, OLD)));
    }
    if act.text.len() > LONG || act.on.len() > 200 {
        return Err(Error::No(no(NoCode::Invalid, "This is too long to keep for the other devices.")));
    }
    let all = w.drafts(act.thing)?;
    if !all.iter().any(|it| it.id == act.draft) && w.taken(act.draft)? {
        return Err(Error::No(no(NoCode::Clash, "This is already there.")));
    }
    let mut lost = None;
    let said = || {
        // Store::act already answered first-save retries. A new save can predate the echo of a send.
        if !act.again {
            return false;
        }
        let after = act.over.iter().map(|(_, rev)| *rev).max().unwrap_or(0);
        w.sent_draft_after(act.thing, after, &act.text).unwrap_or_else(|e| {
            lost = Some(e);
            true
        })
    };
    let becomes = act.does(&all, said, w.now);
    if let Some(e) = lost {
        return Err(e);
    }
    for id in becomes.gone {
        w.delete_draft(id)?;
    }
    becomes.put.map_or(Ok(()), |it| w.put_draft(it))
}

/// The person sent this. What it went on from is in it, on whichever device it was typed.
pub fn sent(w: &mut Write, thing: ThingId, text: &str) -> Result<()> {
    for it in w.drafts(thing)?.iter().filter(|it| begins(text, &it.text)) {
        w.delete_draft(it.id)?;
    }
    Ok(())
}

pub fn deleted(w: &mut Write, thing: ThingId) -> Result<()> {
    w.drafts(thing)?.iter().try_for_each(|it| w.delete_draft(it.id))
}
