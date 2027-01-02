//! A request that its model refused, and what Nova does about it by itself: each thing once for one message, and then it asks.
//! What it did for that message stays until a turn goes well, so neither a press nor another engine does it twice.

use crate::{rooms, words, words::GO_ON};
use nova_agents::Event;
use nova_model::{Body, Fill, Item, ItemId, Reason, ThingId, Tool};
use nova_store::{Result, Write};
use serde::{Deserialize, Serialize};

/// Goes before a message that its agent had begun with.
pub const BEGAN: &str = "Your last turn broke off after you had begun with this message. Look what is done already before you do any of it \
                         again. Do nothing a second time, and go on.\n\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mend {
    /// Its memory is made shorter first.
    Shorter,
    /// It begins without one, and is told what was said.
    Anew,
    /// As it was.
    Again,
}

/// By thread: what was done for the message that failed there last.
const MENDS: &str = "mends";

#[derive(Serialize, Deserialize)]
struct Mended {
    item: ItemId,
    did: Vec<Mend>,
    /// Its agent had done something for it already.
    began: bool,
    /// The memory is still to be made shorter before it goes.
    #[serde(default)]
    due: bool,
}

/// What a turn has done so far. Nova's own tools are in there too, which its rows do not show as calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Done {
    #[default]
    Nothing,
    /// It only looked.
    Looked,
    /// To do it again can be wrong.
    Changed,
}

impl Done {
    pub fn by(event: &Event) -> Self {
        match event {
            Event::Call { call, .. } if matches!(call.tool, Tool::Read | Tool::Search | Tool::Web) => Self::Looked,
            Event::Call { .. } | Event::Helper { .. } | Event::Ask { .. } | Event::Question { .. } => Self::Changed,
            _ => Self::Nothing,
        }
    }
}

/// The one thing to do now for the message that this turn was for. None: it is the turn of the person. `shortens`: its agent
/// can do that.
pub fn next(w: &mut Write, item: &Item, done: Done, reason: Reason, shortens: bool) -> Result<Option<Mend>> {
    let Body::Said(said) = &item.body else { return Ok(None) };
    let before = w.kept::<Mended>(MENDS, item.thing.0)?.filter(|it| it.item == item.id || said.text == GO_ON);
    let mut did = before.as_ref().map(|it| it.did.clone()).unwrap_or_default();
    let began = done > Done::Nothing || before.is_some_and(|it| it.began);
    // In a room others would be told what one of them has heard, so nothing begins anew there by itself.
    let anew = || Ok(Some(Mend::Anew).filter(|_| matches!(rooms::table(w, item.thing), Ok(None))));
    let mend: Result<Option<Mend>> = match reason {
        Reason::TooLong if shortens && !did.contains(&Mend::Shorter) => Ok(Some(Mend::Shorter)),
        Reason::TooLong | Reason::History => anew(),
        Reason::Silent if done < Done::Changed => Ok(Some(Mend::Again)),
        _ => Ok(None),
    };
    let Some(mend) = mend?.filter(|it| !did.contains(it)) else { return Ok(None) };
    did.push(mend);
    w.keep(MENDS, item.thing.0, Some(&Mended { item: item.id, did, began, due: mend == Mend::Shorter }))?;
    Ok(Some(mend))
}

/// Whether its memory is to be made shorter before this message goes.
pub fn is_due(w: &Write, item: &Item) -> Result<bool> {
    Ok(w.kept::<Mended>(MENDS, item.thing.0)?.is_some_and(|it| it.due && it.item == item.id))
}

pub fn waits(w: &Write, thing: ThingId) -> Result<bool> {
    Ok(w.kept::<Mended>(MENDS, thing.0)?.is_some_and(|it| it.due))
}

/// It is shorter now, or cannot be made so. Then the next thing is to begin anew, and gives whether that is for this message.
pub fn was_due(w: &mut Write, thing: ThingId, shorter: bool) -> Result<bool> {
    let Some(mut it) = w.kept::<Mended>(MENDS, thing.0)?.filter(|it| it.due) else { return Ok(false) };
    it.due = false;
    let anew = !shorter && !it.did.contains(&Mend::Anew) && rooms::table(w, thing)?.is_none();
    if anew {
        it.did.push(Mend::Anew);
    }
    w.keep(MENDS, thing.0, Some(&it))?;
    Ok(anew)
}

/// It begins without its memory of this session.
pub fn anew(w: &mut Write, thing: ThingId, agent: &str, label: &str, says: bool) -> Result<()> {
    w.set_talk(thing, agent, None, 0)?;
    // How full the one before was says nothing of this one.
    w.change_thing(thing, |it| it.fill = None)?;
    if says {
        w.add(thing, ItemId::new(), None, Body::Note(words::fresh(label)))?;
    }
    Ok(())
}

/// A turn went well.
pub fn went_well(w: &mut Write, thing: ThingId) -> Result<()> {
    match w.kept::<Mended>(MENDS, thing.0)? {
        Some(_) => w.keep::<Mended>(MENDS, thing.0, None),
        None => Ok(()),
    }
}

/// What its agent hears of it.
pub fn told(w: &Write, thing: ThingId, item: ItemId, text: String) -> Result<String> {
    let began = w.kept::<Mended>(MENDS, thing.0)?.is_some_and(|it| it.began && it.item == item);
    // Behind `/` a program takes all of it for its own words.
    Ok(if began && !text.starts_with('/') { format!("{BEGAN}{text}") } else { text })
}

/// A memory that stays so full after it was made shorter has room for a few messages only, and then it all begins again.
const FULL: u64 = 3;
/// So often in a row: once can be one large file that it had just read.
const IN_A_ROW: u32 = 2;
/// So often at all: each time some of what was said gets lost, and what is left is a summary of summaries.
const TIMES: u32 = 10;
/// So large a file its program reads at each start, before it says anything: Claude Code takes many seconds for it.
const WEIGHS: u64 = 100 << 20;

/// By thread: how the memory of its agent does since it began there.
const WEAR: &str = "wear";

#[derive(Default, Serialize, Deserialize)]
pub struct Wear {
    agent: String,
    times: u32,
    full: u32,
    /// It was made shorter, and has not said yet how full it is now.
    looks: bool,
}

impl Wear {
    /// It gets slower with each turn, and a fresh start helps. `weighs`: its file, when it is known.
    pub fn is_out(&self, weighs: Option<u64>) -> bool {
        self.full >= IN_A_ROW || self.times >= TIMES || weighs.is_some_and(|it| it > WEIGHS)
    }
}

pub fn wear(w: &Write, thing: ThingId, agent: &str) -> Result<Wear> {
    let it = w.kept::<Wear>(WEAR, thing.0)?.filter(|it| it.agent == agent);
    Ok(it.unwrap_or_else(|| Wear { agent: agent.into(), ..Wear::default() }))
}

/// A session of its own began in its program, and that one has no wear.
pub fn began(w: &mut Write, thing: ThingId) -> Result<()> {
    match w.kept::<Wear>(WEAR, thing.0)? {
        Some(_) => w.keep::<Wear>(WEAR, thing.0, None),
        None => Ok(()),
    }
}

/// Its memory was made shorter.
pub fn shortened(w: &mut Write, thing: ThingId, agent: &str) -> Result<()> {
    let it = wear(w, thing, agent)?;
    w.keep(WEAR, thing.0, Some(&Wear { times: it.times + 1, looks: true, ..it }))
}

/// It says how full it is. Only the first time after it was made shorter counts.
pub fn fills(w: &mut Write, thing: ThingId, agent: &str, fill: &Fill) -> Result<()> {
    let it = wear(w, thing, agent)?;
    if !it.looks {
        return Ok(());
    }
    let full = fill.used * FULL > fill.shortens_at.unwrap_or(fill.all);
    w.keep(WEAR, thing.0, Some(&Wear { full: if full { it.full + 1 } else { 0 }, looks: false, ..it }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_of_the_three_numbers_makes_it_worn_by_itself() {
        let of = |times, full| Wear { times, full, ..Wear::default() };
        assert!(!of(TIMES - 1, IN_A_ROW - 1).is_out(Some(WEIGHS)) && !of(0, 0).is_out(None));
        assert!(of(TIMES, 0).is_out(None) && of(2, IN_A_ROW).is_out(None) && of(0, 0).is_out(Some(WEIGHS + 1)));
    }
}
