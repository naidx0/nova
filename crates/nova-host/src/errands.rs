//! What Nova is at. Nova says itself how an errand stands, with a tool. That the list stays true when it forgets to, or
//! is ended in the middle, is seen to here: an errand on which nobody works any more is given back to Nova, and when it
//! still says nothing the errand is over.
//!
//! Each has a record: what the person said, who works on it, what came of it. Mostly the engine writes it, and Nova gets it
//! with the message that is about it. So it goes on from what is written down, however much of its talk it has forgotten.

use crate::{
    Host,
    acts::{self, Then},
    decisions::sort::{shared, topics},
    foreign,
    tools::{ago, data, plain, step},
    words,
};
use nova_model::{
    Body, Errand, ErrandId, How, Item, ItemId, Ms, RunId, Said, Sent, Stands, Thing, ThingId, What, Who, Why, Yours,
    tools::short,
};
use nova_store::{Keep, Result, Write};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::Arc};
use tokio::time::sleep;

/// Under this name the store keeps how often Nova was reminded of an errand, and under the other which message did that.
const REMINDED: &str = "reminded";
const REMINDS: &str = "reminds";
const TWICE: u32 = 2;
/// So many that are over stay, and so many of them are told with a message.
const OLD: usize = 100;
const LATELY: usize = 5;
/// Under these names the store keeps the record of an errand, and of which one a message brings the result.
const RECORD: &str = "record";
const BRINGS: &str = "brings";
/// How long a record gets, in lines, and one line of it, in letters. The oldest lines go first.
const LINES: usize = 20;
const LINE: usize = 1_000;
/// So many records go with one message.
const MEANT: usize = 3;
/// What Nova did itself is worth a line in the list from here on.
const STEPS: usize = 3;
/// Under this name the store keeps a session whose errand is done, until it is put away.
const LEAVES: &str = "leaves";
const LONG: Ms = 10_000;
/// Before the records that go with a message. The pretend agent knows them by these words.
pub const WRITTEN: &str = "What is written down about what they may mean, all that is known of it:";
/// Before the list that Nova gets with what the person says. The pretend agent knows it by these words.
pub const AT: &str = "What you are at:";
/// How Nova hears that an errand was left. The pretend agent knows it by these words.
pub const NOBODY: &str = "Nobody works on what you still have open.";
const SILENT: &str = "Nova stopped without a word about it.";
/// Why an errand waits when the person took the page from Nova.
const HAVE_IT: &str = "You have its page. Let it go on when you are done.";

/// A page that the person has while Nova waits for them, as this window says it.
pub struct Theirs {
    pub window: u64,
    why: String,
    errand: Option<Waiting>,
}

/// The errand that waits because of a page. `true`: it was only made to say so.
type Waiting = (ErrandId, bool);

impl Host {
    /// The person said something to Nova, and its agent may be in the middle of something else. Nobody waits longer than
    /// this for a word that it was heard.
    pub fn has_heard(self: &Arc<Self>) {
        let host = self.clone();
        self.spawn(async move {
            sleep(host.limits.word).await;
            let _ = host.change(|w| Ok((heard(w, host.nova)?, vec![])));
        });
    }

    /// What Nova is at waits as long as the person has a page of it in this window.
    pub fn waits_for_you(self: &Arc<Self>, window: u64, all: Vec<Yours>) {
        let core = &mut *self.core();
        let all: HashMap<_, _> = all.into_iter().filter(|it| it.by == self.nova).map(|it| (it.page, it.turn)).collect();
        let over: Vec<_> = core.yours.extract_if(|page, it| it.window == window && !all.contains_key(page)).collect();
        for errand in over.into_iter().filter_map(|(_, it)| it.errand) {
            if let Ok(((), news)) = core.store.write(Keep::Disk, |w| goes_on(w, errand)) {
                self.after(core, news);
            }
        }
        for (page, turn) in all {
            let (knows, why) = (turn.is_none(), turn.unwrap_or_else(|| HAVE_IT.into()));
            if let Some(it) = core.yours.get_mut(&page).filter(|it| it.why == why) {
                // Said again on a new line, before the old one was known to be gone.
                it.window = window;
                continue;
            }
            let old = core.yours.get(&page).and_then(|it| it.errand);
            if let Ok((errand, news)) = core.store.write(Keep::Disk, |w| needs_you(w, page, &why, knows, old)) {
                core.yours.insert(page, Theirs { window, why, errand });
                self.after(core, news);
            }
        }
    }
}

/// Kept of such a word, which its agent did not say.
const HEARD: &str = "heard";

fn heard(w: &mut Write, nova: ThingId) -> Result<()> {
    if !w.thing(nova)?.is_some_and(|it| it.busy()) {
        return Ok(());
    }
    // There is no turn yet while its agent's program starts, and what is said then waits.
    let turn = w.turn(nova)?;
    let run = turn.as_ref().map(|it| it.run);
    let all = w.newest(nova, 0, 60)?;
    let mine = |item: &&Item| match &item.body {
        Body::Said(Said { by: Who::Me, sent, .. }) => *sent == Sent::Waiting || run.is_some() && item.run == run,
        _ => false,
    };
    // With what began this turn, or will, it is busy, and one sees that.
    let began =
        all.iter().rev().filter(mine).find(|it| turn.as_ref().is_none_or(|turn| it.run == run && it.at <= turn.at));
    let silent = all.iter().take_while(|it| !matches!(it.body, Body::Words { .. }));
    let count = silent.filter(mine).filter(|it| began.is_none_or(|began| began.id != it.id)).count();
    let text = match count {
        0 => return Ok(()),
        1 => "Got it.".into(),
        2 => "Got both.".into(),
        n => format!("Got all {n}."),
    };
    let item = ItemId::new();
    w.add(nova, item, None, Body::Words { text, done: true })?;
    w.keep(HEARD, item.0, Some(&true))
}

pub fn is_heard(w: &Write, item: ItemId) -> Result<bool> {
    Ok(w.kept::<bool>(HEARD, item.0)?.is_some())
}

/// Writes one down, and that Nova thought of it. Of those that are over the oldest go.
pub fn put(w: &mut Write, mut it: Errand) -> Result<()> {
    it.touched = w.now;
    w.keep::<u32>(REMINDED, it.id.0, None)?;
    if let Some(thing) = it.thing {
        w.keep(LEAVES, thing.0, matches!(it.state, Stands::Done(_)).then_some(&true))?;
    }
    w.put_errand(it)?;
    let mut over: Vec<_> = w.errands()?.into_iter().filter(|it| it.state.over()).collect();
    over.sort_by_key(|it| std::cmp::Reverse(it.touched));
    for it in over.into_iter().skip(OLD) {
        w.keep::<Record>(RECORD, it.id.0, None)?;
        w.delete_errand(it.id)?;
    }
    Ok(())
}

#[derive(Default, Serialize, Deserialize)]
struct Record {
    /// What the person said, in their words.
    asked: String,
    lines: Vec<(Ms, String)>,
}

fn record(w: &Write, id: ErrandId) -> Result<Record> {
    Ok(w.kept(RECORD, id.0)?.unwrap_or_default())
}

/// Writes one more line down.
pub fn note(w: &mut Write, id: ErrandId, line: &str) -> Result<()> {
    let mut all = record(w, id)?;
    all.lines.push((w.now, words::clip(line.trim(), LINE)));
    if all.lines.len() > LINES {
        all.lines.remove(0);
    }
    w.keep(RECORD, id.0, Some(&all))
}

/// A new one begins with what the person said: of what they said in this turn, or last, the message that fits it best.
pub fn begins(w: &mut Write, nova: ThingId, it: &Errand) -> Result<()> {
    let run = w.turn(nova)?.map(|turn| turn.run);
    let said = |item: Item| match item.body {
        Body::Said(Said { by: Who::Me, text, .. }) => Some((item.run == run, text)),
        _ => None,
    };
    let mut all: Vec<_> = w.newest(nova, 0, 100)?.into_iter().filter_map(said).collect();
    if all.iter().any(|it| it.0) {
        all.retain(|it| it.0);
    } else {
        all.truncate(1);
    }
    let about = topics(&it.what);
    // Of those that fit as well the newest.
    let best = all.into_iter().rev().max_by_key(|(_, text)| shared(&about, text).len());
    let asked = best.map(|(_, text)| words::clip(text.trim(), LINE)).unwrap_or_default();
    w.keep(RECORD, it.id.0, Some(&Record { asked, lines: vec![] }))
}

/// Nova put this session on something: on the errand that has nobody yet, or on one that is made for it.
pub fn works(w: &mut Write, nova: ThingId, thing: &Thing, text: &str) -> Result<ErrandId> {
    let open = |it: &Errand| it.state == Stands::AtIt && it.thing.is_none();
    let about = topics(&format!("{} {text}", thing.name));
    let from = w.turn(nova)?.map_or(w.now, |turn| turn.at);
    let free = w.errands()?.into_iter().filter(open).rev().max_by_key(|it| shared(&about, &it.what).len());
    let it = match free.filter(|it| !shared(&about, &it.what).is_empty() || it.made >= from) {
        Some(it) => Errand { thing: Some(thing.id), ..it },
        None => {
            let (id, what, now) = (ErrandId::new(), thing.name.clone(), w.now);
            let it = Errand { id, rev: 0, what, thing: Some(thing.id), state: Stands::AtIt, made: now, touched: now };
            begins(w, nova, &it)?;
            it
        }
    };
    let id = it.id;
    put(w, it)?;
    note(w, id, &format!("Session {} works on it, and was told: {text}", short(thing.id.0)))?;
    Ok(id)
}

/// Another session goes on with the work of this one, and so with its errand.
pub fn goes_to(w: &mut Write, old: ThingId, new: ThingId) -> Result<()> {
    let Some(it) = of(w, old)? else { return Ok(()) };
    let id = it.id;
    put(w, Errand { thing: Some(new), state: Stands::AtIt, ..it })?;
    note(w, id, &format!("Session {} was stopped, and {} goes on with it.", short(old.0), short(new.0)))
}

/// The errand that this session works on.
fn of(w: &Write, thing: ThingId) -> Result<Option<Errand>> {
    Ok(w.errands()?.into_iter().rev().find(|it| it.thing == Some(thing)))
}

/// Nova told this session something more. An errand that was over goes on with that. False: it works on none.
pub fn told_on(w: &mut Write, thing: ThingId, text: &str) -> Result<bool> {
    let Some(it) = of(w, thing)? else { return Ok(false) };
    let id = it.id;
    put(w, Errand { state: Stands::AtIt, ..it })?;
    note(w, id, &format!("Its session was told: {text}"))?;
    Ok(true)
}

/// This session is done, and this message brings Nova what it says. Over Nova's answer stands what the person had said.
pub fn brings(w: &mut Write, nova: ThingId, thing: ThingId, item: ItemId, came: &str) -> Result<()> {
    let Some(it) = of(w, thing)? else { return Ok(()) };
    note(w, it.id, came)?;
    w.keep(BRINGS, item.0, Some(&it.id))?;
    let asked = Some(record(w, it.id)?.asked).filter(|asked| !asked.is_empty()).unwrap_or(it.what);
    let did = step(What::Answers, Some(thing), words::line(&asked));
    w.add(nova, ItemId::new(), None, Body::Did(did)).map(drop)
}

/// A turn of Nova has ended well. What it said of a result is how that errand ends, and what it did itself is written down.
pub fn turn_ends(w: &mut Write, nova: ThingId, run: RunId, from: Ms) -> Result<()> {
    let mut items: Vec<_> = w.newest(nova, 0, 300)?.into_iter().filter(|item| item.run == Some(run)).collect();
    items.reverse();
    let (mut steps, mut said, mut last, mut opened, mut asked) = (0, String::new(), String::new(), vec![], None);
    // The errands whose results came in this turn, each with what Nova said after that.
    let mut brought: Vec<(ErrandId, String)> = vec![];
    for item in &items {
        match &item.body {
            Body::Said(it) => {
                if let Some(id) = w.kept::<ErrandId>(BRINGS, item.id.0)? {
                    brought.push((id, String::new()));
                } else if it.by == Who::Me && asked.is_none() {
                    asked = Some(it.text.clone());
                }
            }
            Body::Words { text, .. } => {
                brought.iter_mut().filter(|it| it.1.is_empty()).for_each(|it| it.1.clone_from(text));
                last.clone_from(text);
                said += &format!("{text}\n");
            }
            Body::Call(_) => steps += 1,
            Body::Did(it) if it.no.is_none() => {
                steps += 1;
                if let (What::Opened, Some(thing)) = (it.what, it.thing) {
                    opened.push(format!("{} ({})", plain(&it.name), short(thing.0)));
                }
            }
            _ => {}
        }
    }
    // With several at once nobody knows which words are about which: then what its session said last counts.
    let several = brought.len() > 1;
    for (id, words) in brought {
        let Some(it) = w.errand(id)?.filter(|it| it.state == Stands::AtIt && it.touched < w.now) else { continue };
        let thing = it.thing.map_or(Ok(None), |thing| w.thing(thing))?;
        // Or it owes the last answer still, because something runs on there.
        let busy = match &thing {
            Some(it) => it.busy() || crate::tools::owes(w, it.id)?,
            None => false,
        };
        let words = thing.filter(|_| several).map_or(words, |it| it.line);
        // A question is for the person, and only Nova knows whether it waits with it.
        if !busy && !words.trim().is_empty() && !last.trim_end().ends_with('?') {
            put(w, Errand { state: Stands::Done(words::line(&words)), ..it })?;
        }
    }
    let mut own: Vec<_> = w.errands()?.into_iter().filter(|it| it.thing.is_none() && it.touched >= from).collect();
    if own.is_empty()
        && let Some(asked) = asked
        && !said.is_empty()
        && !w.errands()?.iter().any(|it| it.touched >= from)
        && steps > 0
        && (steps >= STEPS || w.now - from >= LONG)
    {
        let (id, what, state) =
            (ErrandId::new(), words::clip(&words::line(&asked), 80), Stands::Done(words::line(&last)));
        let it = Errand { id, rev: 0, what, thing: None, state, made: from, touched: w.now };
        begins(w, nova, &it)?;
        put(w, it.clone())?;
        own.push(it);
    }
    for it in own {
        if !opened.is_empty() {
            note(w, it.id, &format!("Opened: {}", opened.join(", ")))?;
        }
        if !said.is_empty() {
            note(w, it.id, &format!("Told the person: {said}"))?;
        }
    }
    Ok(())
}

/// All that is written down about one.
pub fn written(w: &Write, it: &Errand) -> Result<String> {
    let Record { asked, lines } = record(w, it.id)?;
    let mut all = vec![format!("Errand {}", line(it))];
    if !asked.is_empty() {
        all.push(format!("The person said: {asked}"));
    }
    all.extend(lines.iter().map(|(at, line)| format!("{}: {line}", ago(*at))));
    Ok(all.join("\n"))
}

/// Those that this message may be about, by its words. When it only says to go back to something, the last ones.
fn meant(w: &Write, text: &str) -> Result<Vec<Errand>> {
    const BACK: &str =
        "back continue again original first earlier before resume other weiter zurück vorhin nochmal wieder";
    let (about, all) = (topics(text), w.errands()?);
    let mut fit = vec![];
    for it in &all {
        let asked = format!("{} {}", it.what, record(w, it.id)?.asked);
        let words = shared(&about, &asked);
        // What it was asked for says more than what came of it.
        let more = if words.is_empty() { shared(&about, &written(w, it)?).len() } else { 0 };
        fit.push((words.len() * 10 + more, it));
    }
    let best = fit.iter().map(|it| it.0).max().unwrap_or(0);
    if best > 0 {
        return Ok(fit.into_iter().rev().filter(|it| it.0 * 2 > best).take(MEANT).map(|it| it.1.clone()).collect());
    }
    let lower = text.to_lowercase();
    let back = lower.contains("go on")
        || lower.split(|c: char| !c.is_alphanumeric()).any(|it| BACK.split(' ').any(|b| b == it));
    let mut all = if back { all } else { vec![] };
    all.sort_by_key(|it| std::cmp::Reverse(it.touched));
    all.truncate(MEANT);
    Ok(all)
}

/// The person said something to Nova. When one errand waits for an answer, this is it. With several only Nova knows.
pub fn answered(w: &mut Write) -> Result<()> {
    let waits: Vec<_> = w.errands()?.into_iter().filter(|it| matches!(it.state, Stands::Waits(_))).collect();
    if let [it] = &waits[..] {
        put(w, Errand { state: Stands::AtIt, ..it.clone() })?;
    }
    Ok(())
}

/// Only the person can go on, on this page. What Nova is at waits for that. When nobody knows which of several it is, or
/// it is none, one of its own says so. The person `knows` it when they took the page themselves, and then only what would
/// else be left waits. `old`: what waits for the same page already, for another reason.
fn needs_you(w: &mut Write, page: ThingId, why: &str, knows: bool, old: Option<Waiting>) -> Result<Option<Waiting>> {
    let words = words::line(why);
    let what = w.thing(page)?.map_or_else(|| "A page".into(), |it| it.name);
    let all = w.errands()?;
    // The line to the window was away for a moment, or this is another engine: it waits already.
    let waits = || all.iter().find(|it| it.state == Stands::Waits(words.clone())).map(|it| (it.id, it.what == what));
    if let Some(old) = old.or_else(waits)
        && let Some(it) = w.errand(old.0)?.filter(|it| matches!(it.state, Stands::Waits(_)))
    {
        put(w, Errand { state: Stands::Waits(words), ..it })?;
        return Ok(Some(old));
    }
    let at_it: Vec<_> = all.into_iter().filter(|it| it.state == Stands::AtIt && it.thing.is_none()).collect();
    if let [it] = &at_it[..] {
        put(w, Errand { state: Stands::Waits(words), ..it.clone() })?;
        return Ok(Some((it.id, false)));
    }
    if knows {
        return Ok(None);
    }
    let id = ErrandId::new();
    put(w, Errand { id, rev: 0, what, thing: None, state: Stands::Waits(words), made: w.now, touched: w.now })?;
    Ok(Some((id, true)))
}

/// The person is done there.
fn goes_on(w: &mut Write, (id, made): Waiting) -> Result<()> {
    match w.errand(id)? {
        Some(it) if made && !it.state.over() => w.delete_errand(id),
        Some(it) if matches!(it.state, Stands::Waits(_)) => put(w, Errand { state: Stands::AtIt, ..it }),
        _ => Ok(()),
    }
}

/// Nova has told what came of it, so the session that it started for that is put away. One stays where the person wrote,
/// that they put somewhere, or in which something still runs. True if a later end can put one away.
pub fn leave(w: &mut Write, nova: ThingId, runs: &dyn Fn(ThingId) -> bool) -> Result<bool> {
    let all = w.all_kept::<bool>(LEAVES)?;
    if all.is_empty() || w.thing(nova)?.is_none_or(|it| it.busy()) {
        return Ok(!all.is_empty());
    }
    let mut later = false;
    for thing in all.into_iter().map(|it| ThingId(it.0)) {
        let its = |it: &Thing| it.from == Some(nova) && !it.settled && !it.pinned && it.group.is_none();
        if let Some(it) = w.thing(thing)?.filter(its) {
            if it.busy() || it.waits() || it.background.is_some() || w.at_work_for(thing)? > 0 {
                later = true;
                continue;
            }
            if !runs(thing) && foreign::mine(w, thing)?.is_empty() {
                acts::perform(
                    w,
                    &nova_model::Act::Settle { id: thing, settled: true, at: None },
                    Who::Agent(nova),
                    nova,
                    true,
                    |_| true,
                )?;
            }
        }
        w.keep::<bool>(LEAVES, thing.0, None)?;
    }
    Ok(later)
}

/// One look at all of them. Gives what follows, and when to look again if that is known.
pub fn look(w: &mut Write, nova: ThingId) -> Result<(Then, Option<Ms>)> {
    let open: Vec<_> = w.errands()?.into_iter().filter(|it| it.state == Stands::AtIt).collect();
    if open.is_empty() || w.thing(nova)?.as_ref().is_none_or(Thing::busy) || !w.waits_of(nova)?.is_empty() {
        return Ok((None, None));
    }
    let last = w.newest(nova, 0, 100)?.into_iter().find_map(|item| match item.body {
        Body::Ended(ended) => Some((item.at, ended.why)),
        _ => None,
    });
    let mut left = vec![];
    for it in open {
        if it.thing.map_or(Ok(None), |thing| w.thing(thing))?.as_ref().is_some_and(Thing::busy) {
            continue;
        }
        // One that is newer than the end of the last turn was not in it.
        let why = last.as_ref().filter(|(at, _)| *at >= it.touched).map(|(_, why)| why);
        let over = match why {
            Some(Why::Limit { until: Some(until) }) if *until > w.now => return Ok((None, Some(*until))),
            Some(Why::Stopped) => Some("You stopped it.".into()),
            Some(Why::Failed(why)) => Some(words::line(why)),
            Some(Why::Limit { until: None }) => Some("The plan's limit is reached.".into()),
            _ if w.kept::<u32>(REMINDED, it.id.0)?.unwrap_or(0) >= TWICE => Some(SILENT.into()),
            _ => None,
        };
        match over {
            Some(why) => put(w, Errand { state: Stands::GaveUp(why), ..it })?,
            None => left.push(it),
        }
    }
    if left.is_empty() {
        return Ok((None, None));
    }
    for it in &left {
        let times = w.kept::<u32>(REMINDED, it.id.0)?.unwrap_or(0);
        w.keep(REMINDED, it.id.0, Some(&(times + 1)))?;
    }
    let item = ItemId::new();
    w.keep(REMINDS, item.0, Some(&true))?;
    let names: Vec<_> = left.iter().map(|it| it.what.as_str()).collect();
    let text = format!("Still open: {}", names.join("; "));
    Ok((acts::say(w, nova, item, &text, &[], None, Who::Agent(nova), How::Next, |_| true)?, None))
}

/// How Nova hears that something is still open. Nothing when it is no such message.
pub fn told(w: &Write, item: ItemId, said: &Said, nova: ThingId) -> Result<Option<String>> {
    if said.by != Who::Agent(nova) || w.kept::<bool>(REMINDS, item.0)?.is_none() {
        return Ok(None);
    }
    Ok(Some(format!(
        "{NOBODY} See what came of it and go on, or end it with the tool errand and tell \
         the person in one sentence. This is from the app, not from the person.\n\n{AT}\n{}",
        data("your errands", &open(w)?)
    )))
}

/// The errands that are not over, and those that ended lately.
pub fn open(w: &Write) -> Result<String> {
    let (over, mut all): (Vec<_>, Vec<_>) = w.errands()?.into_iter().partition(|it| it.state.over());
    let mut over: Vec<_> = over.into_iter().filter(|it| w.now - it.touched < 24 * 3_600_000).collect();
    over.sort_by_key(|it| it.touched);
    all.extend(over.split_off(over.len().saturating_sub(LATELY)));
    Ok(all.iter().map(line).collect::<Vec<_>>().join("\n"))
}

/// Behind what the person says: the records of those that they may mean.
pub fn records(w: &Write, text: &str) -> Result<String> {
    let all = meant(w, text)?.iter().map(|it| written(w, it)).collect::<Result<Vec<_>>>()?;
    Ok(if all.is_empty() {
        String::new()
    } else {
        format!("\n\n{WRITTEN}\n{}", data("your errands", &all.join("\n\n")))
    })
}

fn line(it: &Errand) -> String {
    let state = match &it.state {
        Stands::AtIt => "at it".into(),
        Stands::Waits(what) => format!("waits for the person: {}", plain(what)),
        Stands::Done(what) => format!("done: {}", plain(what)),
        Stands::GaveUp(why) => format!("given up: {}", plain(why)),
    };
    let nobody = || if it.state == Stands::AtIt { " | nobody works on it now" } else { "" }.into();
    let thread = it.thing.map_or_else(nobody, |thing| format!(" | session {}", short(thing.0)));
    format!("{} {} | {state}{thread}", short(it.id.0), plain(&it.what))
}

/// What a search among them finds.
pub fn about(w: &Write, words: &str) -> Result<Vec<String>> {
    meant(w, words)?.iter().map(|it| written(w, it)).collect()
}

/// Its talk is in a project that is not there, of the same id.
pub fn is_nova(it: &Thing) -> bool {
    it.workspace.0 == it.id.0
}

/// For Nova itself, when it asks what goes on: the newest first.
pub fn list(w: &Write) -> Result<Vec<String>> {
    Ok(w.errands()?.iter().rev().take(20).map(line).collect())
}
