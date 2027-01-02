//! A request that its model refused, and what Nova does about it by itself: each thing once for one message, and then it asks.
//! What it did for that message stays until that one goes well, so neither a press nor another engine does it twice.

use crate::{rooms, turn, words, words::GO_ON};
use nova_agents::Event;
use nova_model::{Body, Fill, Item, ItemId, Reason, Sent, ThingId, Tool, Why};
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
    /// What was done is about the memory of this one.
    #[serde(default)]
    agent: String,
    did: Vec<Mend>,
    /// Its agent had done something for it already.
    began: bool,
    /// The memory is still to be made shorter before it goes.
    #[serde(default)]
    due: bool,
    /// It could not be made shorter, and nobody knows why.
    #[serde(default)]
    failed: bool,
    /// Another message had a turn since. What goes on where that one stopped is not about this.
    #[serde(default)]
    passed: bool,
}

impl Mended {
    fn is_for(&self, item: &Item) -> bool {
        self.item == item.id || !self.passed && matches!(&item.body, Body::Said(said) if said.text == GO_ON)
    }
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
            Event::Call { .. }
            | Event::Helper { .. }
            | Event::Told { .. }
            | Event::Ask { .. }
            | Event::Question { .. } => Self::Changed,
            _ => Self::Nothing,
        }
    }
}

/// What is open to Nova here.
#[derive(Clone, Copy)]
pub struct Can {
    /// Its agent can make its memory shorter.
    pub shorten: bool,
    /// What was said here may be told again to whoever is signed in now.
    pub tell: bool,
}

/// The one thing to do now for the message that this turn was for. None: it is the turn of the person.
pub fn next(w: &mut Write, item: &Item, done: Done, reason: Reason, can: Can) -> Result<Option<Mend>> {
    let Body::Said(said) = &item.body else { return Ok(None) };
    let before = w.kept::<Mended>(MENDS, item.thing.0)?.filter(|it| it.is_for(item));
    let agent = said.pick.as_ref().map(|it| it.agent.clone()).unwrap_or_default();
    let mut did = before.as_ref().filter(|it| it.agent == agent).map(|it| it.did.clone()).unwrap_or_default();
    let began = done > Done::Nothing || before.is_some_and(|it| it.began);
    // Behind `/` nothing can tell its agent that it had begun. And another agent that is to go on here has all of it.
    if began && said.text.starts_with('/') || turn::is_handed_over(w, item.thing)? {
        return Ok(None);
    }
    let mend = match reason {
        Reason::TooLong if can.shorten && !did.contains(&Mend::Shorter) => Some(Mend::Shorter),
        Reason::TooLong | Reason::History if can.tell && !is_shared(w, item.thing)? => Some(Mend::Anew),
        Reason::Silent if done < Done::Changed => Some(Mend::Again),
        _ => None,
    };
    let Some(mend) = mend.filter(|it| !did.contains(it)) else { return Ok(None) };
    did.push(mend);
    let due = mend == Mend::Shorter;
    let it = Mended { item: item.id, agent, did, began, due, failed: false, passed: false };
    w.keep(MENDS, item.thing.0, Some(&it))?;
    Ok(Some(mend))
}

/// In a room others would be told what one of them has heard, so nothing begins anew there by itself.
fn is_shared(w: &Write, thing: ThingId) -> Result<bool> {
    Ok(rooms::table(w, thing)?.is_some())
}

/// A picture or a PDF that the message brings would be refused once more, and one from before goes with the history.
pub fn of_file(w: &Write, item: Option<ItemId>) -> Result<Reason> {
    let item = item.map_or(Ok(None), |it| w.item(it))?;
    let is = |it: &String| nova_changes::is_picture(it) || it.to_lowercase().ends_with(".pdf");
    let brings = matches!(item.map(|it| it.body), Some(Body::Said(said)) if said.files.iter().any(is));
    Ok(if brings { Reason::File } else { Reason::History })
}

/// Whether its memory is to be made shorter before this message goes. Another agent has none yet that could be too long.
pub fn is_due(w: &mut Write, item: &Item, agent: &str) -> Result<bool> {
    if !w.kept::<Mended>(MENDS, item.thing.0)?.is_some_and(|it| it.due && it.item == item.id) {
        return Ok(false);
    }
    if w.talk(item.thing, agent)?.0.is_some() {
        return Ok(true);
    }
    was_due(w, item.thing, Came::Shorter, false)?;
    Ok(false)
}

/// The message that waits until its memory is shorter. One that the person took back waits for nothing.
pub fn waits(w: &Write, thing: ThingId) -> Result<Option<ItemId>> {
    let Some(it) = w.kept::<Mended>(MENDS, thing.0)?.filter(|it| it.due) else { return Ok(None) };
    let waits = |it: &Item| matches!(&it.body, Body::Said(said) if said.sent == Sent::Waiting);
    Ok(w.item(it.item)?.filter(waits).map(|it| it.id))
}

/// The message that goes again stands before all others.
pub fn is_first(w: &Write, thing: ThingId) -> Result<Option<ItemId>> {
    Ok(w.kept::<Mended>(MENDS, thing.0)?.map(|it| it.item))
}

/// What came of making it shorter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Came {
    Shorter,
    /// Its agent cannot.
    Never,
    /// It did not come about, for a reason that is over in a while. It is still to be done.
    NotNow,
    /// The same, and nobody knows the reason. The second time in a row its agent cannot.
    Odd,
}

impl Came {
    /// What the end of that turn says of it. `reason`: when its driver knows it.
    pub fn of(why: &Why, reason: Option<Reason>) -> Self {
        let words = match why {
            Why::Done => return Self::Shorter,
            Why::Failed(words) => words,
            _ => return Self::NotNow,
        };
        match reason.unwrap_or_else(|| Reason::of(None, words)) {
            Reason::TooLong | Reason::History | Reason::File => Self::Never,
            Reason::Other if nova_model::never_shorter(words) => Self::Never,
            Reason::Other => Self::Odd,
            _ => Self::NotNow,
        }
    }
}

/// Its agent was asked for that. When it cannot, the next thing is to begin anew. `tell`: as in `Can`.
pub fn was_due(w: &mut Write, thing: ThingId, came: Came, tell: bool) -> Result<Next> {
    let Some(mut it) = w.kept::<Mended>(MENDS, thing.0)?.filter(|it| it.due) else { return Ok(Next::Goes) };
    if came == Came::NotNow || came == Came::Odd && !it.failed {
        it.failed |= came == Came::Odd;
        w.keep(MENDS, thing.0, Some(&it))?;
        return Ok(Next::Ends);
    }
    it.due = false;
    let anew = came != Came::Shorter && tell && !it.did.contains(&Mend::Anew) && !is_shared(w, thing)?;
    if anew {
        it.did.push(Mend::Anew);
    }
    w.keep(MENDS, thing.0, Some(&it))?;
    Ok(if anew { Next::Anew } else { Next::Goes })
}

/// What happens with the message that waited for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Goes,
    Anew,
    /// It ends with that reason, and its memory stays.
    Ends,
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

/// A turn is over. `item`: the message that it was for. `well`: and nothing is left to do for it.
pub fn over(w: &mut Write, thing: ThingId, item: Option<ItemId>, well: bool) -> Result<()> {
    let Some(mut it) = w.kept::<Mended>(MENDS, thing.0)? else { return Ok(()) };
    let Some(item) = item.map_or(Ok(None), |it| w.item(it))? else { return Ok(()) };
    match it.is_for(&item) {
        true if well => w.keep::<Mended>(MENDS, thing.0, None),
        false if !it.passed => {
            it.passed = true;
            w.keep(MENDS, thing.0, Some(&it))
        }
        _ => Ok(()),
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
    #![allow(clippy::unwrap_used)]
    use super::*;
    use nova_model::{Kind, Pick, Said, TAKES_OVER, Thing, Who, WorkspaceId};
    use nova_store::{Keep, Store};

    const ALL: Can = Can { shorten: true, tell: true };

    fn said(w: &mut Write, thing: ThingId, text: &str, by: Who) -> Item {
        let said = Said {
            sent: if by == Who::Me { Sent::Taken } else { Sent::Waiting },
            by,
            text: text.into(),
            files: vec![],
            pick: Some(Pick { agent: "pretend".into(), model: None, effort: None }),
            answers: vec![],
            left_out: false,
            chosen: vec![],
        };
        w.add(thing, ItemId::new(), None, Body::Said(said)).unwrap()
    }

    fn in_a_thread(does: impl Fn(&mut Write, ThingId)) {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
        let all = |w: &mut Write| {
            let id = ThingId::new();
            w.put_thing(Thing::new(id, WorkspaceId::new(), Kind::Thread { pick: None }, "One".into(), w.now))?;
            does(w, id);
            Ok(())
        };
        store.write(Keep::Soon, all).unwrap();
    }

    /// A program takes all behind `/` for its own words, so nothing can tell it there that it had begun.
    #[test]
    fn what_begins_with_a_slash_goes_again_only_when_no_step_had_run() {
        in_a_thread(|w, thing| {
            let item = said(w, thing, "/deploy now", Who::Me);
            for reason in [Reason::TooLong, Reason::History, Reason::Silent] {
                assert_eq!(next(w, &item, Done::Looked, reason, ALL).unwrap(), None, "{reason:?}");
                assert_eq!(next(w, &item, Done::Changed, reason, ALL).unwrap(), None, "{reason:?}");
            }
            assert_eq!(next(w, &item, Done::Nothing, Reason::TooLong, ALL).unwrap(), Some(Mend::Shorter));
            // It had begun with nothing the first time, and with something the second.
            assert_eq!(next(w, &item, Done::Looked, Reason::TooLong, ALL).unwrap(), None);
        });
    }

    /// Claude Code says to a helper of its own what to do with a tool that stands nowhere as a call.
    #[test]
    fn a_word_to_a_helper_is_a_step_that_changed_something() {
        let told = |no: Option<&str>| {
            Done::by(&Event::Told {
                helper: None,
                name: "Till".into(),
                text: "Go on".into(),
                no: no.map(str::to_owned),
            })
        };
        assert_eq!((told(None), told(Some("It is gone"))), (Done::Changed, Done::Changed));
    }

    /// The person pressed "Switch now" in the moment in which the turn ended. The next one goes on with all of it, and the
    /// message would be done by both.
    #[test]
    fn what_another_agent_goes_on_with_is_not_sent_again() {
        in_a_thread(|w, thing| {
            let item = said(w, thing, "Round the till", Who::Me);
            said(w, thing, TAKES_OVER, Who::Agent(thing));
            for reason in [Reason::TooLong, Reason::History, Reason::Silent] {
                assert_eq!(next(w, &item, Done::Nothing, reason, ALL).unwrap(), None, "{reason:?}");
            }
        });
    }

    /// What went well in between was another one, and the warning is still to come.
    #[test]
    fn what_was_done_for_a_message_is_known_until_that_one_went_well() {
        in_a_thread(|w, thing| {
            let (item, other) = (said(w, thing, "Round the till", Who::Me), said(w, thing, "And this", Who::Me));
            assert_eq!(next(w, &item, Done::Looked, Reason::TooLong, ALL).unwrap(), Some(Mend::Shorter));
            over(w, thing, Some(other.id), true).unwrap();
            assert!(told(w, thing, item.id, "Round the till".into()).unwrap().starts_with(BEGAN));
            over(w, thing, Some(item.id), true).unwrap();
            assert_eq!(told(w, thing, item.id, "Round the till".into()).unwrap(), "Round the till");
        });
    }

    #[test]
    fn each_of_the_three_numbers_makes_it_worn_by_itself() {
        let of = |times, full| Wear { times, full, ..Wear::default() };
        assert!(!of(TIMES - 1, IN_A_ROW - 1).is_out(Some(WEIGHS)) && !of(0, 0).is_out(None));
        assert!(of(TIMES, 0).is_out(None) && of(2, IN_A_ROW).is_out(None) && of(0, 0).is_out(Some(WEIGHS + 1)));
    }
}
