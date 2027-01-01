//! A turn that was cut off with its engine goes on once by itself. Nothing is done twice: its agent hears which steps had no
//! answer yet and looks first, a second end in the same turn is left to the person, and what stood at a question to them
//! stands there again. All of that belongs to the turn that was cut off, and `ends` with it. Helpers, steps of a plan, runs
//! of a routine and goals have a way of their own, which goes before.

use crate::{Host, acts, commands, goals, health, plans, routines, there::End, tools, turn, waiting, words};
use nova_model::{
    Answer, Ask, AskKind, AskState, Body, CallState, Item, ItemId, Kind, Pick, Rights, RunId, Said, Sent, ThingId,
    Tool, Wants, Who, Why, of_account,
};
use nova_store::{Result, Turn, Wait, Write};

/// The first line is what the person sees of it.
pub const GOES_ON: &str = "Nova ended in the middle of this, and it goes on.";
/// What stays of that where it did not go on.
const ENDED: &str = "Nova ended in the middle of this.";
const LOOK: &str = "Look what is done already before you do any of it again. Do nothing a second time, and go on.";
const NOT_REACHED: &str = "and it may not have reached you:";
const STEPS: usize = 5;
const STEP: usize = 300;

/// By thread: the last message with which it went on, and those of others in it that may not have reached the agent.
const ONCE: &str = "goes-on";
#[derive(serde::Serialize, serde::Deserialize)]
struct Once {
    item: ItemId,
    carries: Vec<ItemId>,
}

/// By thread: the message that tells a session what it waited for and lost with its engine.
const LOST: &str = "hears-what-is-lost";

/// By thread: the tools of Nova that its agent waits for. They stand in no line of the talk until they are done.
const USES: &str = "uses-of-nova";

/// By thread: a turn that was cut off at questions to the person, and goes on when all of them have an answer.
const STANDS: &str = "stands-again";
#[derive(serde::Serialize, serde::Deserialize)]
struct Stands {
    agent: String,
    asks: Vec<ItemId>,
    /// That it goes on, and with what. Nobody says it before the last answer is there.
    says: String,
    /// What the person said to those that they have answered.
    answers: Vec<String>,
    /// The same without each yes and no to a step. This counts also when nothing of that turn goes on.
    #[serde(default)]
    words: Vec<String>,
    /// What waited behind that turn, and goes then.
    after: Vec<ItemId>,
}

/// By thread: a yes that came when the program that wanted it was gone. It counts in the next turn, once.
const YES: &str = "one-yes";
type Yes = (String, Tool, String);

/// Nova's own words about the last turn that was cut off, which goes before all that waits.
pub fn last(w: &Write, thing: ThingId) -> Result<Option<ItemId>> {
    Ok(w.kept::<Once>(ONCE, thing.0)?.map(|it| it.item))
}

/// Before anybody may write again, for each that was at work when the last engine ended.
pub fn cut_off(host: &Host, w: &mut Write, thing: ThingId, end: End) -> Result<()> {
    let Some(turn) = w.turn(thing)? else { return turn::cut_off_by_start(w, thing) };
    if went_on(w, thing, turn.run)? || end == End::Wanted || others_do(w, thing, turn.run)? {
        return turn::cut_off_by_start(w, thing);
    }
    let open = w.unfinished(thing)?;
    let mut asks = vec![];
    for item in &open {
        let Body::Ask(ask) = &item.body else { continue };
        // A window that was lent is so no more, and its agent asks for that anew.
        let of_program = item.run == Some(turn.run) && ask.window.is_none() && ask.needs.is_none();
        if ask.state == AskState::Open && (of_program || w.wait(item.id)?.is_some_and(|it| it.held)) {
            asks.push(item.clone());
        }
    }
    if let Some(first) = asks.first().map(|it| it.id) {
        return stands(w, thing, &turn, &open, asks, first);
    }
    if end != End::JustNow {
        return turn::cut_off_by_start(w, thing);
    }
    goes_on(host, w, thing, &turn, open)
}

/// With a stop, with a session that is put away and with an end that the person wanted that turn is over for good, and nothing
/// of it goes on later: not Nova's words, not a yes, not what waited behind its question. A message that Nova had not sent yet
/// is withdrawn. Gives whether anything of it was there.
pub fn ends(w: &mut Write, thing: ThingId) -> Result<bool> {
    no_yes(w, thing)?;
    commands::lets_go(w, thing, GOES_ON)?;
    let waits = not_begun(w, thing)?;
    let waited = waits.is_some();
    if let Some(mut item) = waits {
        withdraws(w, &mut item)?;
        if let Body::Said(said) = &mut item.body {
            said.sent = Sent::NotSent;
        }
        w.put_item(item)?;
        w.keep::<Once>(ONCE, thing.0, None)?;
        w.keep::<ItemId>(LOST, thing.0, None)?;
    }
    let Some(stands) = w.kept::<Stands>(STANDS, thing.0)? else { return Ok(waited) };
    w.keep::<Stands>(STANDS, thing.0, None)?;
    if !stands.words.is_empty() {
        // They stand at their questions as answered. Its agent hears them with what the person says next.
        commands::hold(w, thing, &stands.words.join("\n\n"))?;
    }
    for id in stands.asks {
        let Some(mut item) = w.item(id)? else { continue };
        // One that its agent asked with Nova's own tool stands there as after any turn.
        if let Body::Ask(ask) = &mut item.body
            && ask.state == AskState::Open
            && matches!(ask.kind, AskKind::Permission { .. })
        {
            ask.state = AskState::Over;
            w.put_item(item)?;
            w.end_wait(id)?;
        }
    }
    Ok(true)
}

/// What Nova was about to say by itself after an end, and nobody has heard.
fn not_begun(w: &Write, thing: ThingId) -> Result<Option<Item>> {
    for id in [last(w, thing)?, w.kept::<ItemId>(LOST, thing.0)?].into_iter().flatten() {
        if let Some(item) = w.item(id)?.filter(waiting::is_waiting) {
            return Ok(Some(item));
        }
    }
    Ok(None)
}

/// It no longer says that anything goes on. What its session lost it hears with the next words of the person.
fn withdraws(w: &mut Write, item: &mut Item) -> Result<()> {
    let Body::Said(said) = &mut item.body else { return Ok(()) };
    said.text = match commands::only_lost(&said.text) {
        Some((line, all)) => {
            commands::hold(w, item.thing, &all)?;
            line.into()
        }
        None => ENDED.into(),
    };
    Ok(())
}

/// This message wakes a session that waited for what ended with the engine.
pub fn hears_lost(w: &mut Write, thing: ThingId, item: ItemId) -> Result<()> {
    w.keep(LOST, thing.0, Some(&item))
}

/// The person stopped it. Where Nova was about to say that it goes on, that it was stopped is its end, as of any turn.
pub fn stopped(w: &mut Write, thing: ThingId) -> Result<()> {
    if let Some(mut item) = not_begun(w, thing)? {
        withdraws(w, &mut item)?;
        turn::is_not_sent(w, item, &Why::Stopped)?;
    }
    ends(w, thing).map(drop)
}

/// The person writes something else than an answer: what stood at its question is over. What goes on already is at work, and
/// their words wait behind it as behind any other turn.
pub fn written(w: &mut Write, thing: ThingId) -> Result<()> {
    if w.kept::<Stands>(STANDS, thing.0)?.is_some() { ends(w, thing).map(drop) } else { Ok(()) }
}

/// Before anybody may write again: what was ready to go on when the last engine ended, and had not begun.
pub fn starts(w: &mut Write, end: End) -> Result<()> {
    if end == End::JustNow {
        return Ok(());
    }
    let ids = |w: &Write| -> Result<Vec<ThingId>> {
        let once = w.all_kept::<Once>(ONCE)?.into_iter().map(|it| it.0);
        let yes = w.all_kept::<Vec<Yes>>(YES)?.into_iter().map(|it| it.0);
        let stands = w.all_kept::<Stands>(STANDS)?.into_iter().map(|it| it.0);
        let lost = w.all_kept::<ItemId>(LOST)?.into_iter().map(|it| it.0);
        let mut all: Vec<_> = once.chain(yes).chain(stands).chain(lost).map(ThingId).collect();
        all.sort_unstable();
        all.dedup();
        Ok(all)
    };
    for thing in ids(w)? {
        // The person may answer in the morning, and then it goes on.
        if end == End::LongAgo && w.kept::<Stands>(STANDS, thing.0)?.is_some() {
            no_yes(w, thing)?;
            continue;
        }
        rests(w, thing)?;
    }
    Ok(())
}

/// It ends, and where nothing else is to do its row says so.
pub fn rests(w: &mut Write, thing: ThingId) -> Result<()> {
    if ends(w, thing)? && w.turn(thing)?.is_none() && w.thing(thing)?.is_some_and(|it| it.busy()) {
        tools::let_go(w, thing)?;
        if !w.unfinished(thing)?.iter().any(waiting::is_waiting) {
            acts::rests(w, thing)?;
        }
    }
    Ok(())
}

/// This message goes along with what Nova is about to say, so it is not sent by itself as well.
pub fn goes_along(w: &Write, thing: ThingId, item: ItemId) -> Result<bool> {
    let Some(once) = w.kept::<Once>(ONCE, thing.0)?.filter(|it| it.carries.contains(&item)) else { return Ok(false) };
    let on_its_way =
        |it: Item| matches!(it.body, Body::Said(said) if matches!(said.sent, Sent::Waiting | Sent::Starting));
    Ok(w.item(once.item)?.is_some_and(on_its_way))
}

/// The engine ended in a turn that went on already.
fn went_on(w: &Write, thing: ThingId, run: RunId) -> Result<bool> {
    Ok(last(w, thing)?.map_or(Ok(None), |id| w.item(id))?.is_some_and(|it| it.run == Some(run)))
}

/// Its agent has these words of Nova, and with them what may not have reached it.
pub fn taken(w: &mut Write, thing: ThingId, item: ItemId) -> Result<()> {
    if w.kept::<ItemId>(LOST, thing.0)? == Some(item) {
        w.keep::<ItemId>(LOST, thing.0, None)?;
    }
    if let Some(once) = w.kept::<Once>(ONCE, thing.0)?.filter(|it| it.item == item && !it.carries.is_empty()) {
        for id in &once.carries {
            set(w, *id, Sent::Unsure, Sent::Taken)?;
        }
        w.keep(ONCE, thing.0, Some(&Once { carries: vec![], ..once }))?;
    }
    Ok(())
}

fn others_do(w: &Write, thing: ThingId, run: RunId) -> Result<bool> {
    let Some(it) = w.thing(thing)? else { return Ok(true) };
    Ok(it.settled
        || it.inside
        || turn::has_other_end(w, thing, run)?
        || goals::waiting(w, thing)?.is_some()
        || routines::is_run(w, thing)?
        || plans::is_step(w, thing)?
        || tools::is_order(w, &it, run)?)
}

fn goes_on(host: &Host, w: &mut Write, thing: ThingId, turn: &Turn, open: Vec<Item>) -> Result<()> {
    let steps = steps(w, thing, &open)?;
    let mut on_its_way = vec![];
    for item in open {
        if let Body::Said(said) = item.body
            && said.sent == Sent::Starting
        {
            on_its_way.push((item.id, said));
        }
    }
    // Behind `/` a program does what is no words to its agent, and nobody knows whether it did.
    if on_its_way.iter().any(|(_, said)| said.text.trim_start().starts_with('/')) {
        return turn::cut_off_by_start(w, thing);
    }
    let usual = w.thing(thing)?.and_then(|it| if let Kind::Thread { pick } = it.kind { pick } else { None });
    let its = |it: &Pick| of_account(&it.agent).0 == of_account(&turn.agent).0;
    let before = on_its_way.iter().rev().find_map(|(_, said)| said.pick.clone());
    let pick = before.or(usual.clone().filter(its)).or(turn::spoke(w, thing)?.filter(its)).or(usual);

    let id = ItemId::new();
    turn::cut_off_for(w, thing, id)?;
    let (mut text, mut files, mut carries) = (format!("{GOES_ON}{steps}"), vec![], vec![]);
    for (id, said) in on_its_way {
        // Whoever it is from, it has no more rights than it had the first time.
        let told = tools::said_to(host, w, thing, id, &said, &turn.agent)?;
        text += &match said.by {
            Who::Me => format!("\nThe person wrote this, {NOT_REACHED}\n{told}{}", tools::along(&said.files)),
            _ => format!("\nThis came for you, {NOT_REACHED}\n{told}"),
        };
        files.extend(said.files);
        carries.push(id);
    }
    text += &format!("\n{LOOK}");
    let (by, sent) = (Who::Agent(thing), Sent::Waiting);
    let said = Said { by, text, files, pick, sent, answers: vec![], left_out: false, chosen: vec![] };
    w.add(thing, id, None, Body::Said(said))?;
    w.keep(ONCE, thing.0, Some(&Once { item: id, carries }))?;
    acts::by_itself(w, thing, |w| acts::goes_on(w, thing))
}

pub fn uses(w: &mut Write, thing: ThingId, now: &[String]) -> Result<()> {
    let before = w.kept::<Vec<String>>(USES, thing.0)?.unwrap_or_default();
    if before == now { Ok(()) } else { w.keep(USES, thing.0, (!now.is_empty()).then_some(&now.to_vec())) }
}

/// What it did not hear the end of.
fn steps(w: &Write, thing: ThingId, open: &[Item]) -> Result<String> {
    let step = |it: &Item| match &it.body {
        Body::Call(call) if call.state == CallState::Running && !call.behind => Some(match &call.tool {
            Tool::Run => call.target.clone(),
            Tool::Other(name) => format!("{name} {}", call.target),
            tool => format!("{tool:?} {}", call.target),
        }),
        _ => None,
    };
    let mut names: Vec<_> = open.iter().filter_map(step).collect();
    names.extend(w.kept::<Vec<String>>(USES, thing.0)?.unwrap_or_default());
    if names.is_empty() {
        return Ok(String::new());
    }
    let names: Vec<_> = names.iter().take(STEPS).map(|it| words::clip(it.trim(), STEP)).collect();
    Ok(format!("\nThis had no answer yet:\n{}", tools::data("your last steps", &names.join("\n"))))
}

/// Whoever asked is gone, and the person may still answer: the question stays where it is, as one that Nova asked. The answer
/// is the next message to the agent, and nothing goes on before it.
fn stands(w: &mut Write, thing: ThingId, turn: &Turn, open: &[Item], asks: Vec<Item>, first: ItemId) -> Result<()> {
    let says = format!("{GOES_ON}{}\n{LOOK}", steps(w, thing, open)?);
    let mut after = vec![];
    for item in open {
        if waiting::is_waiting(item) {
            after.push(item.id);
            set(w, item.id, Sent::Waiting, Sent::NotSent)?;
        }
    }
    let (agent, asks_) = (turn.agent.clone(), asks.iter().map(|it| it.id).collect());
    w.keep(STANDS, thing.0, Some(&Stands { agent, asks: asks_, says, answers: vec![], words: vec![], after }))?;
    for mut item in asks.into_iter().filter(|it| it.run.is_some()) {
        let id = item.id;
        item.run = None;
        w.put_item(item)?;
        w.put_wait(&Wait { id, thing, upon: None, held: false, answer: None })?;
    }
    turn::cut_off_for(w, thing, first)?;
    tools::shows(w, thing)
}

/// An answer to a question that stands without a turn, as its agent hears it. While another one of that turn is open nothing
/// goes: it would only ask for that step again. Then all of them go together.
pub fn all_answered(w: &mut Write, thing: ThingId, id: ItemId, text: String) -> Result<Option<String>> {
    let Some(mut stands) = w.kept::<Stands>(STANDS, thing.0)? else { return Ok(Some(text)) };
    let step = |it: Item| matches!(it.body, Body::Ask(Ask { kind: AskKind::Permission { .. }, .. }));
    if !w.item(id)?.is_some_and(step) {
        stands.words.push(text.clone());
    }
    stands.answers.push(text);
    for ask in stands.asks.iter().filter(|it| **it != id) {
        if w.item(*ask)?.is_some_and(|it| matches!(it.body, Body::Ask(ask) if ask.state == AskState::Open)) {
            w.keep(STANDS, thing.0, Some(&stands))?;
            tools::shows(w, thing)?;
            return Ok(None);
        }
    }
    commands::hold(w, thing, &stands.says)?;
    Ok(Some(stands.answers.join("\n\n")))
}

/// And right after them, what waited for the end of that turn, unless the person did something else with it meanwhile.
pub fn goes_behind(w: &mut Write, thing: ThingId) -> Result<()> {
    let Some(Stands { after, .. }) = w.kept::<Stands>(STANDS, thing.0)? else { return Ok(()) };
    w.keep::<Stands>(STANDS, thing.0, None)?;
    if after.is_empty() {
        return Ok(());
    }
    // They are older than the answer, and go after it all the same.
    let order = waiting::in_order(w, thing)?.into_iter().map(|it| it.id).chain(after.iter().copied()).collect();
    for id in after {
        set(w, id, Sent::NotSent, Sent::Waiting)?;
    }
    w.change_thing(thing, |it| it.waiting.order = order)
}

/// What the agent hears of such an answer. A yes is one for just what was asked.
pub fn answered(
    w: &mut Write,
    thing: ThingId,
    wants: Wants,
    (tool, target): (&Tool, &str),
    answer: &Answer,
) -> Result<&'static str> {
    if !matches!(answer, Answer::Allow | Answer::AllowAlways) {
        return Ok("No, do not do it.");
    }
    if wants != Wants::Title
        && tool.can_hold(target)
        && let Some(agent) = asked_by(w, thing)?
    {
        let mut all = w.kept::<Vec<Yes>>(YES, thing.0)?.unwrap_or_default();
        all.push((agent, tool.clone(), target.into()));
        w.keep(YES, thing.0, Some(&all))?;
    }
    Ok("Yes, do it.")
}

/// On one line, so that nothing in it looks like an answer.
pub fn asked(text: &str, target: &str) -> String {
    let target = target.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{text} {}", words::clip(&target, 1_000)).trim_end().into()
}

/// Whose question it was that stands there again.
pub fn asked_by(w: &Write, thing: ThingId) -> Result<Option<String>> {
    Ok(w.kept::<Stands>(STANDS, thing.0)?.map(|it| of_account(&it.agent).0.into()))
}

/// Its program asks for the very thing that the person said yes to meanwhile.
pub fn has_yes(w: &mut Write, thing: ThingId, agent: &str, tool: &Tool, target: &str) -> Result<bool> {
    let Some(mut all) = w.kept::<Vec<Yes>>(YES, thing.0)? else { return Ok(false) };
    if health::rights_of(w, thing)? == Rights::Reads {
        return Ok(false);
    }
    let at = all.iter().position(|(by, what, of)| by == agent && what == tool && of == target);
    let Some(at) = at else { return Ok(false) };
    all.remove(at);
    w.keep(YES, thing.0, Some(&all))?;
    Ok(true)
}

/// The turn is over, and with it what was allowed for it.
pub fn no_yes(w: &mut Write, thing: ThingId) -> Result<()> {
    w.keep::<Vec<Yes>>(YES, thing.0, None)
}

fn set(w: &mut Write, id: ItemId, from: Sent, to: Sent) -> Result<()> {
    let Some(mut item) = w.item(id)? else { return Ok(()) };
    if let Body::Said(said) = &mut item.body
        && said.sent == from
    {
        said.sent = to;
        w.put_item(item)?;
    }
    Ok(())
}
