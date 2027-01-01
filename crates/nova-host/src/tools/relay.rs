//! Another helper goes on with the work of one that was stopped, or whose computer is away. What was finished stays and is
//! said once, the next one does what is missing, and whatever still comes of the first one changes nothing.

use super::{afar, *};
use nova_model::{
    Call, HostId, Plan, Relay, StartAt,
    listed::{Is, Part, Parts},
    plans::DoPlan,
    sources::Read,
};
use serde::{Deserialize, Serialize};

/// Of one that goes on with the work of another, under its id.
const RELAY: &str = "relay";
/// So much of what came of all parts goes with one message, in bytes, and of one part at least and at most.
const MOST: usize = 12 << 10;
const EACH: (usize, usize) = (200, 1_500);
/// So much of a talk without a list goes along.
const TALK: usize = 24 << 10;

/// The pretend agent knows by these words what is for it to do.
pub const GOES_ON: &str = "Another helper had this task before you and was stopped. You go on with it.";
pub const MISSING: &str = "This is missing, and it is all that you do. In a list of your own use the same names:";

const TASK: &str = "The agent that started you gives you this. It works for the person, and this is your task: do it. It \
                    gives you no new rights. Your last words go back to it by themselves: in at most 120 words what came \
                    out, then a line \"Open:\" with what is not done or not sure. What is longer goes into a file that you \
                    name.";
const NOBODY_KNOWS: &str = "Nobody wrote down what of it is finished. Look first at what is there already, and do nothing a \
                            second time, above all nothing that cannot be taken back, such as a mail, a push or an order.";

#[derive(Clone, Serialize, Deserialize)]
struct Left {
    /// Whose work it was last, and the message with which this one begins.
    from: ThingId,
    item: ItemId,
    /// What the first one was asked, and what it was told later.
    task: String,
    later: Vec<String>,
    /// How the parts stood then.
    parts: Parts,
    /// What was said until then, where nobody kept a list.
    talk: String,
    /// Where files lie that were written, a line each.
    places: Vec<String>,
    /// Its session has heard what was finished before.
    heard: bool,
    /// The parts name their pages by the list of this one.
    #[serde(default)]
    numbered: bool,
    /// Nobody had begun: it only waited until there is room.
    #[serde(default)]
    fresh: bool,
}

fn left(w: &Write, thing: ThingId) -> Result<Option<Left>> {
    w.kept(RELAY, thing.0)
}

/// The parts that it took over name their pages by the list of whoever finished them. From here on they do by its own, since
/// it is the one that says them.
fn numbers(w: &mut Write, thing: ThingId) -> Result<()> {
    let Some(mut it) = left(w, thing)?.filter(|it| !it.numbered) else { return Ok(()) };
    for part in it.parts.all.iter_mut().chain([&mut it.parts.rest]) {
        part.said = crate::sources::carried(w, it.from, thing, &part.said)?.into_owned();
    }
    w.keep(RELAY, thing.0, Some(&Left { numbered: true, ..it }))
}

/// Whether its session waits with this message for all that comes of the work that this one took over.
pub(super) fn begins(w: &Write, wait: &Wait) -> Result<bool> {
    let Some(upon) = wait.upon else { return Ok(false) };
    Ok(left(w, upon)?.is_some_and(|it| it.item == wait.id))
}

/// The list that its agent gave last.
pub fn last_list(w: &Write, thing: ThingId) -> Result<Option<Plan>> {
    let find = |it: Item| if let Body::Plan(it) = it.body { Some(it) } else { None };
    Ok(w.newest(thing, 0, 500)?.into_iter().find_map(find))
}

/// All parts of the work that this one does or did, with those of whoever had it before.
fn parts_of(w: &Write, thing: ThingId) -> Result<Parts> {
    let before = left(w, thing)?.map(|it| it.parts.all).unwrap_or_default();
    Ok(Parts::of(&w.oldest(thing, u32::MAX)?, &before))
}

/// The row of a helper says how far it is with the parts of its work.
pub fn counts(w: &mut Write, thing: ThingId) -> Result<()> {
    let Some(row) = w.thing(thing)?.filter(|it| it.from.is_some() && !it.inside) else { return Ok(()) };
    let relay = says(&parts_of(w, thing)?, row.relay.clone());
    if relay == row.relay { Ok(()) } else { w.change_thing(thing, |it| it.relay = relay) }
}

fn says(parts: &Parts, relay: Relay) -> Relay {
    Relay {
        done: parts.finished().count() as u32,
        of: parts.all.len() as u32,
        next: parts.next().map(|it| words::clip(&words::line(&it.name), 120)).unwrap_or_default(),
        ..relay
    }
}

/// Who goes on with the work of this one, for whoever still wants something from it.
pub fn is_over(w: &Write, thing: ThingId) -> Result<Option<String>> {
    if let Some(why) = moves::is_over(w, thing)? {
        return Ok(Some(why));
    }
    let Some(to) = w.thing(thing)?.and_then(|it| it.relay.to) else { return Ok(None) };
    let Some(to) = w.thing(to)? else {
        return Ok(Some("It was stopped, and another one went on with its work.".into()));
    };
    let at = afar::place(to.on.as_deref()).map(|it| format!(" on {it}")).unwrap_or_default();
    Ok(Some(format!("\"{}\" goes on with this{at}.", plain(&to.name))))
}

/// What a person or an agent may not do any more with one whose work went on elsewhere: it would come back to life.
pub fn refuses(w: &Write, act: &Act) -> Result<()> {
    let of = |item: &ItemId| Ok::<_, Error>(w.item(*item)?.map(|it| it.thing));
    let thing = match act {
        Act::Say { thing, .. } | Act::Switch { thing, .. } | Act::Shorten { thing } => Some(*thing),
        Act::SendAgain { item } | Act::SendAgainWith { item, .. } | Act::SendNow { item } => of(item)?,
        Act::Answer { ask, .. } => of(&ItemId(ask.0))?,
        Act::Goal { ask, .. } => of(&ItemId(ask.0))?,
        // What was at work can stop, and what stands there can go.
        Act::Plan(DoPlan::Stop { .. } | DoPlan::Remove { .. } | DoPlan::PutOff { .. }) => None,
        Act::Plan(it) => Some(it.thing()),
        _ => None,
    };
    match thing.map_or(Ok(None), |it| is_over(w, it))? {
        Some(why) => refuse(NoCode::Late, why),
        None => Ok(()),
    }
}

/// The person lets another helper go on with the work of this one, here or on another computer.
pub fn goes_on(w: &mut Write, host: &Host, which: (ThingId, ThingId, Option<HostId>)) -> Result<Vec<(ThingId, Order)>> {
    takes_over(w, host, which, false)
}

/// One waits until there is room, and another one begins with its order at a computer that has some.
pub fn begins_at(w: &mut Write, host: &Host, thing: ThingId, at: StartAt) -> Result<Vec<(ThingId, Order)>> {
    takes_over(w, host, (thing, at.new, Some(at.on)), true)
}

fn takes_over(
    w: &mut Write,
    host: &Host,
    (thing, new, on): (ThingId, ThingId, Option<HostId>),
    waits: bool,
) -> Result<Vec<(ThingId, Order)>> {
    let Some(old) = w.thing(thing)? else { return refuse(NoCode::Missing, "This is not there any more.") };
    if let Some(why) = is_over(w, thing)? {
        return refuse(NoCode::Clash, why);
    }
    let me = old.from.filter(|_| old.is_thread() && !old.inside).map_or(Ok(None), |it| w.thing(it))?;
    let Some(me) = me else { return refuse(NoCode::Invalid, "Only a helper of a session here can go on elsewhere.") };
    if w.row(new.0)?.is_some() {
        return refuse(NoCode::Clash, "This is already there.");
    }
    numbers(w, thing)?;
    let parts = parts_of(w, thing)?;
    if old.fares(w.now) == nova_model::Fares::Done && parts.missing().next().is_none() {
        return refuse(NoCode::Late, "It is done already.");
    }
    let to = match on.filter(|it| *it != host.me.id) {
        None => None,
        Some(id) => match afar::known(w, &host.me, id)? {
            Some(it) => Some(it),
            None => return refuse(NoCode::Missing, "This computer is not paired any more."),
        },
    };
    let Kind::Thread { pick } = &old.kind else { return refuse(NoCode::Invalid, "Nobody answers here.") };
    let usual = if let Kind::Thread { pick } = &me.kind { pick.clone() } else { None };
    // What it was asked for on its computer may not be on this one.
    let pick = pick.as_ref().map(crate::accounts::plain).filter(|it| to.is_some() || host.has(&it.agent));
    let Some(pick) = pick.or(usual) else { return refuse(NoCode::Invalid, "Choose who should answer first.") };

    let items = w.oldest(thing, u32::MAX)?;
    let item = ItemId::new();
    // On another computer it may have begun a moment ago.
    let fresh = waits && old.on.is_none() && w.turn(thing)?.is_none() && latest_end(w, thing)?.is_none();
    let mut had = Left { fresh, ..had(w, &old, &items, parts, item)? };
    let needs = needs_files(&items) || waits && has_folder(w, &old)?;
    let name = words::unlike(w, me.id, None, base_name(&old).into())?;
    let relay = says(&had.parts, Relay { from: Some(thing), ..Relay::default() });

    let there = host.at_work_in(w, me.id, old.workspace)?;
    // From here on nobody gives it a place. When it has one it works on, and nothing is done twice.
    if waits && (!old.waits || old.on.is_none() && !host.swarm.steps_aside(thing)) {
        return refuse(NoCode::Late, "It has just begun here.");
    }
    let mut orders = ends(w, host, &old, &name)?;

    let apart = old.copy.is_some() || afar::copy_there(w, thing)?.is_some();
    let mut only_reads = false;
    if let Some(to) = &to {
        let (part, batch, follows) = (old.part.clone(), old.batch, old.follows.clone());
        let begin = afar::Begin { new, name: name.clone(), pick, named: false, part, batch, follows, copy: apart };
        afar::goes_on(w, &me, old.workspace, to, needs, begin)?;
    } else {
        // What the old one had here the next one has, too.
        let (folder, reads) = if old.on.is_none() {
            (w.kept::<String>(WORKTREE, thing.0)?, w.kept::<bool>(READS, thing.0)?)
        } else {
            (None, None)
        };
        // Two never write into one folder. Without a copy it only reads, unless it takes the place of one that wrote there.
        let mut beside = false;
        for id in there.iter().filter(|it| **it != thing && folder.is_none() && reads.is_none()) {
            beside |= w.kept::<bool>(READS, id.0)?.is_none();
        }
        let copy = (apart || beside) && host.no_copy(w, old.workspace)?.is_none();
        only_reads = beside && !copy && !there.contains(&thing);
        w.put_thing(Thing {
            from: Some(me.id),
            part: old.part.clone(),
            // It does what that one was started for.
            batch: old.batch,
            follows: old.follows.clone(),
            copy: copy.then(|| host.copied(w, new, old.workspace)).transpose()?,
            ..Thing::new(new, old.workspace, Kind::Thread { pick: Some(pick) }, name.clone(), w.now)
        })?;
        w.keep(WORKTREE, new.0, folder.as_ref())?;
        w.keep(READS, new.0, reads.or(only_reads.then_some(true)).as_ref())?;
        health::like(w, me.id, new)?;
        crate::rooms::placed(w, new, Some(old.workspace))?;
        let chain = w.chain(me.id)?;
        w.set_chain(new, Chain { by: Some(me.id), depth: chain.depth + 1, hops: chain.hops + 1 })?;
    }
    foreign::sees(w, new, thing)?;
    _ = crate::sources::carried(w, thing, me.id, "")?;
    w.change_thing(new, |it| it.relay = relay)?;
    w.change_thing(thing, |it| it.relay.to = Some(new))?;

    let is_step = plans::goes_to(w, (thing, new), item, to.as_ref())?;
    had.heard = is_step;
    let task = had.task.clone();
    w.keep(RELAY, new.0, Some(&had))?;
    if is_step {
        // A step of a plan is said in the name of the person, and nobody waits for it but the plan.
        orders.extend(acts::generated(w, new, item, &task, How::Next, |it| host.has(it))?);
    } else {
        let has = |it: &str| host.has(it);
        orders.extend(acts::say(w, new, item, &task, &[], None, Who::Agent(me.id), How::Next, has)?);
        let wait = Wait { id: item, thing: me.id, upon: Some(new), held: false, answer: None };
        w.put_wait(&wait)?;
        afar::waits(w, &wait, true)?;
        errands::goes_to(w, thing, new)?;
    }
    let at = afar::place(to.as_ref()).unwrap_or_else(|| "this computer".into());
    let reads = if only_reads { " It only reads: others work there." } else { "" };
    let note = if fresh {
        format!("\"{}\" begins on {at} in the place of \"{}\", which waited.", plain(&name), plain(&old.name))
    } else {
        format!("\"{}\" goes on with the work of \"{}\", on {at}.{reads}", plain(&name), plain(&old.name))
    };
    w.add(me.id, ItemId::new(), None, Body::Note(note))?;
    for id in crate::jobs::whom_it_helps(w, new)? {
        w.change_thing(id, |it| it.settled = false)?;
    }
    Ok(orders)
}

/// The turn of one that was stopped ends there after another one took over. Of all that comes with that only the pages count
/// that it had read before: they stand behind the parts that it finished.
pub(super) fn had_read(w: &mut Write, thing: ThingId, read: &Read, on: &str) -> Result<()> {
    let Some(old) = w.thing(thing)? else { return Ok(()) };
    let (Some(new), Some(to)) = (old.relay.to.map_or(Ok(None), |it| w.thing(it))?, old.from) else { return Ok(()) };
    let mut read = read.clone();
    read.pages.retain(|it| it.at <= new.made);
    read.against.retain(|two| two.iter().all(|n| read.pages.iter().any(|it| it.n == *n)));
    crate::sources::comes(w, thing, &mut read, on)?;
    crate::sources::carried(w, thing, to, "").map(drop)
}

/// It worked with files or commands, so its work is nothing without the folder.
pub(super) fn needs_files(items: &[Item]) -> bool {
    let uses = |it: &Call| matches!(it.tool, Tool::Read | Tool::Search | Tool::Write | Tool::Run);
    items.iter().any(|it| matches!(&it.body, Body::Call(call) if uses(call)))
}

/// One that has not begun says nothing of what it will need, and its order is about the project that it stands in.
pub(super) fn has_folder(w: &Write, it: &Thing) -> Result<bool> {
    Ok(w.workspace(it.workspace)?.is_some_and(|it| it.folder.is_some()))
}

/// Without the number that a name got because another had it.
fn base_name(it: &Thing) -> &str {
    let number = |(_, n): &(&str, &str)| it.relay.from.is_some() && n.bytes().all(|it| it.is_ascii_digit());
    it.name.rsplit_once(' ').filter(number).map_or(&it.name, |it| it.0)
}

/// All that the next one has to know of it.
fn had(w: &Write, old: &Thing, items: &[Item], parts: Parts, item: ItemId) -> Result<Left> {
    let before = left(w, old.id)?;
    let said = items.iter().filter_map(|it| match &it.body {
        Body::Said(said) if !matches!(said.sent, Sent::TakenBack) && !said.left_out && !said.takes_over(old.id) => {
            Some(said)
        }
        _ => None,
    });
    let mut said = said.filter(|it| it.by != Who::Agent(old.id) && it.text != words::GO_ON);
    let first = match said.next() {
        Some(it) => it.text.clone(),
        None => afar::first_words(w, old.id)?.unwrap_or_default(),
    };
    let who = |by: &Who| if *by == Who::Me { "The person" } else { "The agent that started it" };
    let later = said.map(|it| format!("{}: {}", who(&it.by), words::clip(&it.text, 2_000)));
    let (task, mut told) = before.as_ref().map_or((first, vec![]), |it| (it.task.clone(), it.later.clone()));
    told.extend(later);

    let mut places = before.as_ref().map(|it| it.places.clone()).unwrap_or_default();
    let wrote = items.iter().any(|it| match &it.body {
        Body::Call(call) => call.tool == Tool::Write && call.state == CallState::Done,
        Body::Ended(end) => !end.wrote.is_empty(),
        _ => false,
    });
    if wrote {
        let at = afar::place(old.on.as_deref());
        let copy = old.copy.as_ref().map(|it| it.folder.clone()).or(afar::copy_there(w, old.id)?);
        places.push(match (at, copy) {
            (Some(at), Some(copy)) => {
                format!("What {} wrote lies on {at}, in its own copy: {}", title(old), plain(&copy))
            }
            (Some(at), None) => format!("What {} wrote lies on {at}.", title(old)),
            (None, Some(copy)) => format!("What {} wrote lies in its own copy: {}", title(old), plain(&copy)),
            (None, None) => format!("What {} wrote lies in the project on this computer.", title(old)),
        });
    }
    let talk = if parts.all.is_empty() {
        let talk = [before.map(|it| it.talk).unwrap_or_default(), words::before(w, old.id, 0)?].join("\n\n");
        let talk = talk.trim();
        talk[talk.ceil_char_boundary(talk.len().saturating_sub(TALK))..].to_owned()
    } else {
        String::new()
    };
    Ok(Left { from: old.id, item, task, later: told, parts, talk, places, heard: false, numbered: false, fresh: false })
}

/// It is stopped with all that it started, nobody waits for it any more, and it is set aside.
fn ends(w: &mut Write, host: &Host, old: &Thing, name: &str) -> Result<Vec<(ThingId, Order)>> {
    let (thing, parent) = (old.id, old.from);
    let mut orders = crate::door::stops(w, host, thing, DEPTH)?;
    if old.on.is_none() && !old.busy() && old.waits() {
        match acts::perform(w, &Act::Stop { thing }, Who::Me, host.nova, true, |_| true) {
            Ok(then) => orders.extend(then),
            Err(Error::No(_)) => {}
            Err(e) => return Err(e),
        }
    }
    let instead = format!("{} was stopped, and \"{}\" goes on with its work.", title(old), plain(name));
    let mut others = vec![];
    for wait in w.waits_upon(thing)?.into_iter().filter(|it| it.answer.is_none()) {
        if Some(wait.thing) == parent && !wait.held {
            w.end_wait(wait.id)?;
            continue;
        }
        let mine = Some(wait.thing) == parent;
        let more = if mine { " What comes of it arrives by itself, with what is finished already." } else { "" };
        if !wait.held {
            others.push(wait.thing);
        }
        w.put_wait(&Wait { answer: Some(format!("{instead}{more}")), ..wait })?;
    }
    for (id, it) in owed(w, |it| it.from == thing)? {
        if Some(it.to) != parent {
            gives(w, id, &it, None, instead.clone())?;
            others.push(it.to);
        }
        w.keep::<Owed>(OWED, id.0, None)?;
    }
    for wait in w.waits_of(thing)?.into_iter().filter(|it| it.upon.is_some()) {
        w.end_wait(wait.id)?;
    }
    let settle = Act::Settle { id: thing, settled: true, at: None };
    acts::perform(w, &settle, Who::Me, host.nova, true, |_| true)?;
    let far = afar::is_far(w, thing)?;
    w.change_thing(thing, |it| {
        // The turn of one that works here ends by itself in a moment, and says so.
        if far && (it.busy() || it.waits()) {
            (it.mark, it.line, it.limit) = (Mark::Seen, nova_model::STOPPED.into(), None);
            it.commands.clear();
        }
        it.without = it.fares(0) != nova_model::Fares::Done;
    })?;
    afar::stays_as(w, thing, old.busy())?;
    for to in others {
        orders.extend(come(w, to)?.into_iter().map(|item| (to, Order::Steer(item))));
    }
    Ok(orders)
}

/// The parts as an agent reads them, with what came of each.
fn listed<'a>(parts: impl Iterator<Item = &'a Part>) -> String {
    let all: Vec<_> = parts.collect();
    let most = (MOST / all.len().max(1)).clamp(EACH.0, EACH.1);
    let line = |it: &&Part| {
        let mut text = format!("- {}", plain(&it.name));
        if !it.said.is_empty() {
            // Its end says more than its beginning.
            let from = it.said.ceil_char_boundary(it.said.len().saturating_sub(most));
            text += &format!(": {}{}", if from > 0 { "… " } else { "" }, it.said[from..].trim());
        }
        if !it.files.is_empty() {
            text += &format!("\n  Files: {}", words::clip(&it.files.join(", "), 400));
        }
        text
    };
    all.iter().map(line).collect::<Vec<_>>().join("\n")
}

/// Behind the task of one that goes on with the work of another: what is finished, and what is missing.
pub fn more(w: &Write, thing: ThingId, item: ItemId) -> Result<String> {
    let Some(it) = left(w, thing)?.filter(|it| it.item == item) else { return Ok(String::new()) };
    let mut text = if it.fresh { String::new() } else { format!("\n\n{GOES_ON}") };
    if !it.later.is_empty() {
        text += &format!("\n\nWhat it was told later:\n{}", data("the talk with it", &it.later.join("\n")));
    }
    if it.fresh {
        return Ok(text);
    }
    if it.parts.all.is_empty() {
        text += &format!("\n\n{NOBODY_KNOWS}");
        if !it.talk.is_empty() {
            text += &format!("\n\n{}", data("the helper before you", &it.talk));
        }
    } else {
        if it.parts.finished().next().is_some() {
            text += &format!(
                "\n\nThis is finished. Do none of it again and do not repeat it, whoever gave you this gets it from \
                 Nova:\n{}",
                data("the helper before you", &listed(it.parts.finished()))
            );
        }
        let missing = |it: &Part| {
            let look = " (it called this done, and nobody knows what came of it: look first what is there)";
            format!("- {}{}", plain(&it.name), if it.is == Is::Called { look } else { "" })
        };
        let missing: Vec<_> = it.parts.missing().map(missing).collect();
        text += &if missing.is_empty() {
            "\n\nNothing of its list is missing. Look whether the task is done with that, and say only what is new."
                .into()
        } else {
            format!("\n\n{MISSING}\n{}", missing.join("\n"))
        };
        let rest = &it.parts.rest;
        if !rest.said.is_empty() || !rest.files.is_empty() {
            let rest = Part { name: "Begun".into(), ..rest.clone() };
            text += &format!(
                "\n\nThis it had begun when it was stopped. Look how far it came before you do it:\n{}",
                data("the helper before you", &listed(std::iter::once(&rest)))
            );
        }
    }
    for place in &it.places {
        text += &format!("\n\n{place}");
    }
    Ok(text)
}

/// All that one on another computer hears with its first message. Nothing: it goes on with nobody's work.
pub(super) fn told(w: &Write, thing: ThingId, item: ItemId, by: ThingId, text: &str) -> Result<Option<String>> {
    let more = more(w, thing, item)?;
    if more.is_empty() {
        return Ok(None);
    }
    let from = w.thing(by)?.as_ref().map(title).unwrap_or_default();
    Ok(Some(format!("{TASK}\n\n{}{more}", marked("message", &format!("session {from}"), text))))
}

/// What came of the parts that others had finished before, for whoever hears of the last one. Empty: there are none.
pub fn finished(w: &Write, thing: ThingId) -> Result<String> {
    let Some(it) = left(w, thing)?.filter(|it| it.parts.finished().next().is_some()) else { return Ok(String::new()) };
    let places = it.places.iter().map(|it| format!("\n{it}")).collect::<String>();
    Ok(format!("{}{places}", listed(it.parts.finished())))
}

/// The answer of `upon` to its session. The first one from its end has what was finished before in it, once.
pub(super) fn answer(w: &mut Write, upon: ThingId, to: ThingId, text: String) -> Result<String> {
    let Some(it) = left(w, upon)?.filter(|it| !it.heard) else { return Ok(text) };
    if w.thing(upon)?.is_none_or(|row| row.from != Some(to)) {
        return Ok(text);
    }
    numbers(w, upon)?;
    let finished = finished(w, upon)?;
    if finished.is_empty() {
        return Ok(text);
    }
    let old = w.thing(it.from)?.as_ref().map_or_else(|| "a helper that was deleted".into(), title);
    if latest_end(w, upon)?.is_none_or(|it| !matches!(it.body, Body::Ended(end) if end.why == Why::Done)) {
        let names: Vec<_> = it.parts.finished().map(|it| plain(&it.name)).collect();
        return Ok(format!("{text}\nFinished before that, by {old}: {}.", names.join(", ")));
    }
    w.keep(RELAY, upon.0, left(w, upon)?.map(|it| Left { heard: true, ..it }).as_ref())?;
    Ok(format!("It went on with the work of {old}. What was finished before:\n{finished}\n\nAnd now: {text}"))
}
