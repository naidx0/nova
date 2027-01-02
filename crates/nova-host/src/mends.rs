//! A request that its model refused, and what Nova does about it by itself: each thing once for one message, and then it asks.
//! What it did for that message stays until that one goes well, so neither a press nor another engine does it twice.

use crate::{accounts, rooms, turn, words, words::GO_ON};
use nova_agents::Event;
use nova_model::{Body, Fill, Item, ItemId, Pick, Reason, RunId, Said, Sent, ThingId, Tool, Who, Why, tools::NAMED};
use nova_store::{Result, Write};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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

/// By thread: what was done for each message that failed there and has not gone well since. The newest is the last.
const MENDS: &str = "mended";

/// What one agent was asked to do about its memory for a message.
#[derive(Default, Serialize, Deserialize)]
struct Tried {
    did: Vec<Mend>,
    /// The memory is still to be made shorter before it goes.
    #[serde(default)]
    due: bool,
    /// It was made shorter for it. What is too long after that is not the memory.
    #[serde(default)]
    shorter: bool,
    /// So often in a row that broke off, or nobody knows why it did not work.
    #[serde(default)]
    broke: u32,
}

#[derive(Serialize, Deserialize)]
struct Mended {
    item: ItemId,
    /// An agent had done something for it already.
    began: bool,
    /// By agent: each has a memory of its own.
    #[serde(default)]
    of: BTreeMap<String, Tried>,
    /// It goes again now, before all others.
    #[serde(default)]
    first: bool,
    /// Another message had a turn since. What goes on where that one stopped is not about this.
    #[serde(default)]
    passed: bool,
    /// Something ran behind for its agent then.
    #[serde(default)]
    behind: bool,
}

impl Mended {
    fn new(item: ItemId) -> Self {
        Self { item, began: false, of: BTreeMap::new(), first: false, passed: false, behind: false }
    }
}

fn all(w: &Write, thing: ThingId) -> Result<Vec<Mended>> {
    Ok(w.kept(MENDS, thing.0)?.unwrap_or_default())
}

fn keep(w: &mut Write, thing: ThingId, all: &[Mended]) -> Result<()> {
    w.keep(MENDS, thing.0, Some(&all).filter(|it| !it.is_empty()))
}

/// Which of them is about this message. "Go on" is about the one that stopped last.
fn about(all: &[Mended], item: &Item) -> Option<usize> {
    let goes_on = matches!(&item.body, Body::Said(said) if said.text == GO_ON);
    let own = all.iter().position(|it| it.item == item.id);
    own.or_else(|| all.len().checked_sub(1).filter(|at| goes_on && !all[*at].passed))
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
#[derive(Clone, Copy, Default)]
pub struct Can {
    /// Its agent can make its memory shorter.
    pub shorten: bool,
    /// What was said here may be told again to whoever is signed in now.
    pub tell: bool,
    /// Something runs behind for it, and would end with its memory.
    pub behind: bool,
}

/// More of them than that nobody sends again.
const MANY: usize = 50;

/// A message this long can be what is too long by itself.
const LARGE: usize = 32_000;

/// Whether the message itself can be too much for a model.
pub fn is_large(said: &Said) -> bool {
    said.text.len() > LARGE || said.files.iter().any(|it| !it.starts_with(NAMED))
}

/// The one thing to do now for the message that this turn was for. None: it is the turn of the person.
///
/// An agent loses its memory only when the reason is known, lies in that memory and not in the message or in what was done
/// for it, and nothing runs behind.
pub fn next(w: &mut Write, item: &Item, agent: &str, done: Done, reason: Reason, can: Can) -> Result<Option<Mend>> {
    let Body::Said(said) = &item.body else { return Ok(None) };
    let mut all = all(w, item.thing)?;
    let before = about(&all, item);
    let mut it = before.map_or_else(|| Mended::new(item.id), |at| all.remove(at));
    (it.item, it.passed, it.first, it.behind) = (item.id, false, false, can.behind);
    it.began |= done > Done::Nothing;
    let began = it.began;
    let tried = it.of.entry(agent.into()).or_default();
    let anew = can.tell && !can.behind && !began && !is_shared(w, item.thing)?;
    let mend = match reason {
        // Behind `/` nothing can tell its agent that it had begun. And another agent that is to go on here has all of it.
        _ if began && said.text.starts_with('/') || turn::is_handed_over(w, item.thing)? => None,
        Reason::TooLong if can.shorten => (!tried.did.contains(&Mend::Shorter)).then_some(Mend::Shorter),
        Reason::TooLong => (anew && !is_large(said)).then_some(Mend::Anew),
        Reason::History => anew.then_some(Mend::Anew),
        Reason::Silent if done < Done::Changed => Some(Mend::Again),
        _ => None,
    };
    let mend = mend.filter(|it| !tried.did.contains(it));
    if mend.is_none() && before.is_none() && !is_too_much(reason) {
        return Ok(None);
    }
    tried.did.extend(mend);
    tried.due |= mend == Some(Mend::Shorter);
    it.first = mend.is_some();
    all.push(it);
    all.drain(..all.len().saturating_sub(MANY));
    keep(w, item.thing, &all)?;
    Ok(mend)
}

/// Its model cannot take what it was given.
fn is_too_much(reason: Reason) -> bool {
    matches!(reason, Reason::TooLong | Reason::History | Reason::File)
}

/// In a room others would be told what one of them has heard, so nothing begins anew there by itself.
fn is_shared(w: &Write, thing: ThingId) -> Result<bool> {
    Ok(rooms::table(w, thing)?.is_some())
}

fn is_shown(it: &str) -> bool {
    nova_changes::is_picture(it) || it.to_lowercase().ends_with(".pdf")
}

/// The picture or PDF that the message brings, or that its agent opened for it: that one would be refused once more. None: it
/// is one from before, and goes with the history.
pub fn of_file(w: &Write, item: Option<ItemId>, run: RunId) -> Result<Option<String>> {
    let item = item.map_or(Ok(None), |it| w.item(it))?;
    let Some(item) = item else { return Ok(None) };
    let Body::Said(said) = &item.body else { return Ok(None) };
    let name = |it: &str| it.rsplit(['/', '\\']).next().unwrap_or(it).to_owned();
    let brings: Vec<_> = said.files.iter().filter(|it| is_shown(it)).collect();
    if let Some(first) = brings.first() {
        return Ok(Some(if brings.len() == 1 { name(first) } else { "one of these files".into() }));
    }
    let opened = |it: &Item| match &it.body {
        Body::Call(it) if it.tool == Tool::Read && is_shown(&it.target) => Some(name(&it.target)),
        _ => None,
    };
    Ok(w.newest(item.thing, 0, 200)?.iter().filter(|it| it.run == Some(run)).find_map(opened))
}

/// What is too much about the message itself, when that can be seen.
pub fn too_much(item: &Item, reason: Reason, label: &str) -> Option<String> {
    let Body::Said(said) = &item.body else { return None };
    (reason == Reason::TooLong && said.text.len() > LARGE).then(|| format!("Your message is too long for {label}."))
}

/// Its model refused it before anything came of it, so nobody has it. What its agent had begun with stays as it went.
pub fn goes_back(w: &mut Write, mut item: Item, reason: Reason) -> Result<()> {
    let began = all(w, item.thing)?.iter().any(|it| it.item == item.id && it.began);
    let Body::Said(said) = &mut item.body else { return Ok(()) };
    if began || !is_too_much(reason) || said.by != Who::Me || said.text == GO_ON || said.sent == Sent::TakenBack {
        return Ok(());
    }
    said.sent = Sent::NotSent;
    w.put_item(item)
}

/// Whether its memory is to be made shorter before this message goes. An agent without one has none that could be too long.
pub fn is_due(w: &mut Write, item: &Item, agent: &str) -> Result<bool> {
    let mut all = all(w, item.thing)?;
    let at = all.iter().position(|it| it.item == item.id);
    let Some(tried) = at.and_then(|at| all[at].of.get_mut(agent)).filter(|it| it.due) else { return Ok(false) };
    if w.talk(item.thing, agent)?.0.is_some() {
        return Ok(true);
    }
    tried.due = false;
    keep(w, item.thing, &all)?;
    Ok(false)
}

/// The message that waits until the memory of this agent is shorter, and for whom it is. None: for another one by now. One that
/// the person took back waits for nothing.
pub fn waits(w: &Write, thing: ThingId, agent: &str) -> Result<Option<(ItemId, Option<Pick>)>> {
    for it in all(w, thing)?.iter().filter(|it| it.of.get(agent).is_some_and(|it| it.due)) {
        if let Some(Body::Said(said)) = w.item(it.item)?.map(|it| it.body)
            && said.sent == Sent::Waiting
        {
            let whose = said.pick.map(|pick| accounts::resolve(w, thing, &pick)).transpose()?;
            return Ok(Some((it.item, whose.filter(|it| it.agent == agent))));
        }
    }
    Ok(None)
}

/// The message that goes again stands before all others, for as long as it can go.
pub fn is_first(w: &Write, thing: ThingId) -> Result<Option<ItemId>> {
    Ok(all(w, thing)?.iter().find(|it| it.first).map(|it| it.item))
}

/// It cannot go now, so the order of the person counts.
pub fn steps_back(w: &mut Write, thing: ThingId, item: ItemId) -> Result<()> {
    let mut all = all(w, thing)?;
    let Some(it) = all.iter_mut().find(|it| it.item == item && it.first) else { return Ok(()) };
    it.first = false;
    keep(w, thing, &all)
}

/// The words of this message are in the other one now, and so is what was done for it.
pub fn joins(w: &mut Write, thing: ThingId, item: ItemId, with: ItemId) -> Result<()> {
    let mut all = all(w, thing)?;
    let Some(at) = all.iter().position(|it| it.item == item) else { return Ok(()) };
    let it = all.remove(at);
    let to = all.iter().position(|it| it.item == with).unwrap_or_else(|| {
        all.push(Mended::new(with));
        all.len() - 1
    });
    let to = &mut all[to];
    (to.began, to.first) = (to.began || it.began, to.first || it.first);
    for (agent, tried) in it.of {
        let to = to.of.entry(agent).or_default();
        let new: Vec<_> = tried.did.into_iter().filter(|it| !to.did.contains(it)).collect();
        to.did.extend(new);
        (to.due, to.shorter, to.broke) = (to.due || tried.due, to.shorter || tried.shorter, to.broke.max(tried.broke));
    }
    keep(w, thing, &all)
}

/// What came of making it shorter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Came {
    /// Or it is as short as it gets.
    Shorter,
    /// It is too long for that, too, or cannot be read any more.
    Never,
    /// It did not come about, for a reason that is over in a while. It is still to be done.
    NotNow,
    /// The same, and it broke off or nobody knows the reason. That never takes a memory, however often it comes.
    Broke,
}

impl Came {
    /// What the end of that turn says of it. `reason`: when its driver knows it.
    pub fn of(why: &Why, reason: Option<Reason>) -> Self {
        let words = match why {
            Why::Done => return Self::Shorter,
            Why::CutOff => return Self::Broke,
            Why::Failed(words) => words,
            _ => return Self::NotNow,
        };
        match reason.unwrap_or_else(|| Reason::of(None, words)) {
            Reason::TooLong | Reason::History | Reason::File => Self::Never,
            Reason::Other if nova_model::is_short(words) => Self::Shorter,
            Reason::Other | Reason::Silent => Self::Broke,
            _ => Self::NotNow,
        }
    }
}

/// This agent was asked for that. What waited for it goes, or ends with that reason.
pub fn was_due(w: &mut Write, thing: ThingId, agent: &str, came: Came, can: Can) -> Result<Next> {
    let anew = can.tell && !can.behind && !is_shared(w, thing)?;
    let (mut all, mut next) = (all(w, thing)?, Next::Goes);
    for it in &mut all {
        let Some(tried) = it.of.get_mut(agent).filter(|it| it.due) else { continue };
        match came {
            Came::Shorter => (tried.due, tried.shorter, tried.broke) = (false, true, 0),
            Came::Never if anew && !tried.did.contains(&Mend::Anew) => {
                tried.did.push(Mend::Anew);
                tried.due = false;
                next = Next::Anew;
            }
            _ => {
                tried.broke += u32::from(came == Came::Broke);
                (it.first, it.behind) = (false, can.behind);
                next = if next == Next::Anew { next } else { Next::Ends };
            }
        }
    }
    keep(w, thing, &all)?;
    Ok(next)
}

/// What happens with the message that waited for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Goes,
    Anew,
    /// It ends with that reason, and its memory stays.
    Ends,
}

/// Whether the person is asked if this agent shall begin without its memory, because of this message, and whether something
/// would end with it. What is over in a while is no reason for it.
pub fn offers(w: &Write, item: &Item, agent: &str, reason: Reason) -> Result<Option<bool>> {
    let all = all(w, item.thing)?;
    let it = about(&all, item).map(|at| &all[at]);
    let tried = it.and_then(|it| it.of.get(agent));
    let helps = match reason {
        Reason::TooLong | Reason::History => true,
        // The one that the message brings would be refused anew, too.
        Reason::File => !matches!(&item.body, Body::Said(said) if said.files.iter().any(|it| is_shown(it))),
        _ => tried.is_some_and(|it| it.broke > 1),
    };
    let did = tried.is_some_and(|it| it.did.contains(&Mend::Anew));
    let may = helps && !did && w.talk(item.thing, agent)?.0.is_some() && !is_shared(w, item.thing)?;
    Ok(may.then(|| it.is_some_and(|it| it.behind)))
}

/// The person wants that.
pub fn wants_anew(w: &mut Write, thing: ThingId, agent: &str) -> Result<()> {
    let mut all = all(w, thing)?;
    for tried in all.iter_mut().filter_map(|it| it.of.get_mut(agent)) {
        (tried.due, tried.broke) = (false, 0);
        tried.did.push(Mend::Anew);
    }
    keep(w, thing, &all)?;
    w.keep(WANTS, thing.0, Some(&agent))
}

/// By thread: the agent that is to begin without its memory there.
const WANTS: &str = "begins-anew";

/// Whether this agent is to do that now. It is asked once.
pub fn is_wanted(w: &mut Write, thing: ThingId, agent: &str) -> Result<bool> {
    let is = w.kept::<String>(WANTS, thing.0)?.is_some_and(|it| it == agent);
    if is {
        w.keep::<String>(WANTS, thing.0, None)?;
    }
    Ok(is)
}

/// It begins without its memory of this session.
pub fn anew(w: &mut Write, thing: ThingId, agent: &str, label: &str, says: bool) -> Result<()> {
    w.set_talk(thing, agent, None, 0)?;
    words::cleans_summary(w, thing)?;
    // How full the one before was says nothing of this one.
    w.change_thing(thing, |it| it.fill = None)?;
    if says {
        w.add(thing, ItemId::new(), None, Body::Note(words::fresh(label)))?;
    }
    Ok(())
}

/// A turn is over. `item`: the message that it was for. `well`: and nothing is left to do for it.
pub fn over(w: &mut Write, thing: ThingId, item: Option<ItemId>, well: bool) -> Result<()> {
    let mut all = all(w, thing)?;
    let Some(item) = item.filter(|_| !all.is_empty()).map_or(Ok(None), |it| w.item(it))? else { return Ok(()) };
    match about(&all, &item) {
        Some(at) if well => _ = all.remove(at),
        Some(_) => return Ok(()),
        None => all.iter_mut().for_each(|it| it.passed = true),
    }
    keep(w, thing, &all)
}

/// What its agent hears of it.
pub fn told(w: &Write, thing: ThingId, item: ItemId, text: String) -> Result<String> {
    let began = all(w, thing)?.iter().any(|it| it.began && it.item == item);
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

/// Its memory was made shorter, also when nobody asked for it: no message needs that any more.
pub fn shortened(w: &mut Write, thing: ThingId, agent: &str) -> Result<()> {
    was_due(w, thing, agent, Came::Shorter, Can::default())?;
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
    use nova_model::{Kind, TAKES_OVER, Thing, WorkspaceId};
    use nova_store::{Keep, Store};

    const ALL: Can = Can { shorten: true, tell: true, behind: false };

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
                assert_eq!(next(w, &item, "pretend", Done::Looked, reason, ALL).unwrap(), None, "{reason:?}");
                assert_eq!(next(w, &item, "pretend", Done::Changed, reason, ALL).unwrap(), None, "{reason:?}");
            }
            let item = said(w, thing, "/deploy now", Who::Me);
            assert_eq!(next(w, &item, "pretend", Done::Nothing, Reason::TooLong, ALL).unwrap(), Some(Mend::Shorter));
            // It had begun with nothing the first time, and with something the second.
            assert_eq!(next(w, &item, "pretend", Done::Looked, Reason::TooLong, ALL).unwrap(), None);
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
                assert_eq!(next(w, &item, "pretend", Done::Nothing, reason, ALL).unwrap(), None, "{reason:?}");
            }
        });
    }

    /// What went well in between was another one, and the warning is still to come.
    #[test]
    fn what_was_done_for_a_message_is_known_until_that_one_went_well() {
        in_a_thread(|w, thing| {
            let (item, other) = (said(w, thing, "Round the till", Who::Me), said(w, thing, "And this", Who::Me));
            assert_eq!(next(w, &item, "pretend", Done::Looked, Reason::TooLong, ALL).unwrap(), Some(Mend::Shorter));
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
