//! What a run of a routine presses in the pages of the person. Before a press that is not known to be harmless its page stops,
//! and here the person says whether it may.

use crate::{Host, routines, tools::Held};
use nova_model::{
    Alone, Answer, AskId, AskKind, AskState, Body, Choice, ItemId, PRESS_MAY, PagePress, RoutineId, ThingId, Wants,
};
use nova_store::{Keep, Result, Write};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use uuid::Uuid;

/// A press that the person was asked about, by the id of the question.
const ASKED: &str = "press-asked";
/// The sites where a routine presses anything, by its id.
const ALWAYS: &str = "press-always";

#[derive(Serialize, Deserialize)]
struct Asked {
    thing: ThingId,
    press: PagePress,
    /// What the routine was told to do when it asked: a yes is for these words.
    routine: Option<(RoutineId, String)>,
    /// One yes is one press.
    used: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct Always {
    what: String,
    sites: Vec<String>,
}

#[derive(PartialEq)]
enum Said {
    Nothing,
    Once,
    Always,
    No,
}

fn said(w: &Write, ask: Uuid) -> Result<Option<Said>> {
    let Some(Body::Ask(ask)) = w.item(ItemId(ask))?.map(|it| it.body) else { return Ok(None) };
    Ok(match ask.state {
        AskState::Open => Some(Said::Nothing),
        AskState::Answered(Answer::Picked(it)) => Some(match it[..] {
            [0] => Said::Once,
            [1] => Said::Always,
            _ => Said::No,
        }),
        AskState::Answered(_) => Some(Said::No),
        _ => None,
    })
}

/// What it presses without a question, when nobody sits there.
pub fn of(w: &Write, thing: ThingId) -> Result<Option<Alone>> {
    if !routines::alone(w, thing)? {
        return Ok(None);
    }
    let routine = routines::of(w, thing)?;
    let always = match &routine {
        Some((id, what)) => w.kept::<Always>(ALWAYS, id.0)?.filter(|it| it.what == *what).map(|it| it.sites),
        None => None,
    };
    let once = once(w, thing)?.map(|it| it.1.press);
    Ok(Some(Alone { always: always.unwrap_or_default(), once }))
}

/// The yes to one press that it did not use yet.
fn once(w: &Write, thing: ThingId) -> Result<Option<(Uuid, Asked)>> {
    for (id, it) in w.all_kept::<Asked>(ASKED)? {
        if it.thing == thing && !it.used && said(w, id)? == Some(Said::Once) {
            return Ok(Some((id, it)));
        }
    }
    Ok(None)
}

/// It goes to the page with this. Whatever becomes of the page, nobody can say later that it was not used.
pub fn goes(w: &mut Write, thing: ThingId) -> Result<Option<Uuid>> {
    let Some((id, it)) = once(w, thing)? else { return Ok(None) };
    w.keep(ASKED, id, Some(&Asked { used: true, ..it }))?;
    Ok(Some(id))
}

/// The page says that it came to no such press.
pub fn stays(w: &mut Write, yes: Uuid) -> Result<()> {
    let Some(it) = w.kept::<Asked>(ASKED, yes)? else { return Ok(()) };
    w.keep(ASKED, yes, Some(&Asked { used: false, ..it }))
}

/// The person said always: for this routine alone, and for as long as it is told the same.
pub fn heard(w: &mut Write, ask: AskId) -> Result<()> {
    let Some(it) = w.kept::<Asked>(ASKED, ask.0)? else { return Ok(()) };
    let Some((id, what)) = it.routine.filter(|_| !it.press.site.is_empty()) else { return Ok(()) };
    if said(w, ask.0)? != Some(Said::Always) {
        return Ok(());
    }
    let mut all = w.kept::<Always>(ALWAYS, id.0)?.filter(|it| it.what == what).unwrap_or_default();
    all.what = what;
    if !all.sites.contains(&it.press.site) {
        all.sites.push(it.press.site);
    }
    w.keep(ALWAYS, id.0, Some(&all))
}

/// To an agent that heard yes.
const YES: &str =
    "The person said yes to that step. Do it again now and go on from there: what was done before it stands.";
const NO: &str = "The person said no to that step. Leave it out, and look for no other way to it. Go on with the rest, and say \
                  at the end what you left out.";

impl Host {
    /// The page stopped before this. What its agent hears comes above what the page says, outside of its mark.
    pub(crate) async fn asks_before(self: &Arc<Self>, thing: ThingId, press: PagePress) -> Result<String> {
        let id = Uuid::now_v7();
        let before = self.write(Keep::Disk, |w| {
            for (id, was) in w.all_kept::<Asked>(ASKED)? {
                if (was.thing, &was.press) != (thing, &press) {
                    continue;
                }
                match said(w, id)? {
                    // It stands there since before, and nobody is asked twice.
                    Some(Said::Nothing) => return Ok(Some(Held::Later.words())),
                    Some(Said::No) => return Ok(Some(NO.into())),
                    _ => {}
                }
            }
            let routine = routines::of(w, thing)?;
            w.keep(ASKED, id, Some(&Asked { thing, press: press.clone(), routine, used: false }))?;
            Ok(None)
        })?;
        if let Some(words) = before {
            return Ok(words);
        }
        let options = PRESS_MAY.map(|label| Choice { label: label.into(), note: String::new() }).into();
        let kind = AskKind::Choice { options, many: false, free: false };
        let asks = format!("{} at {}?", press.what, press.site);
        let held = self.question(thing, id, kind, asks, String::new(), None, Wants::Leave).await?;
        Ok(match self.write(Keep::Soon, |w| said(w, id))? {
            Some(Said::Once | Said::Always) => YES.into(),
            Some(Said::No) => NO.into(),
            Some(Said::Nothing) => format!("{} If it is yes, do that step again then.", held.words()),
            None => held.words(),
        })
    }
}
