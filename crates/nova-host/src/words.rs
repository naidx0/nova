//! The few words Nova writes itself: names, what is happening, what came of it.

use crate::{
    memory, rooms,
    turn::{LEFT_LONG, LEFT_NOW, WITH_IT},
};
use nova_model::{
    Answer, AskKind, AskState, AtLimit, Body, Call, CallState, Ended, HELPER, Item, Lacks, Mark, Pick, RunId, Said,
    Sent, TRIES, Thing, ThingId, Tool, Who, Why, Work, by_name, first_line, first_name, given_name, own_name,
    plain_line,
    tools::{NAMED, What, short},
};
pub use nova_model::{NEW, clip};
use nova_store::{Result, Write};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

/// What is said to an agent that ended in the middle of something.
pub const GO_ON: &str = nova_model::GO_ON;
const LINE: usize = 160;
/// How much of the talk so far an agent gets that has not seen it, when nobody knows how much its model holds. Claude Code
/// and OMP get so much on their command line, and that of Windows ends at 32,767 letters. What is more goes with a message.
pub const BEFORE: usize = 24 << 10;
/// What stands around that at most: of what it is, and how the rest is read.
pub const AROUND: usize = 2 << 10;
/// The least and the most of it.
const LEAST: usize = 2 << 10;
const MOST: usize = 96 << 10;
/// Of that one part in so many for how it began, when all of it is more, and for what the person said and chose after that, of
/// each so much, and so many of them are looked at. And for what its own program made of it.
const BEGAN: usize = 6;
const WANTED: usize = 4;
const SUMMED: usize = 3;
const WANTED_EACH: usize = 600;
const WANTED_MOST: u32 = 100;
/// So many of its newest items are looked at.
const ITEMS: u32 = 300;
/// Of what a tool said, for who goes on behind it.
const CAME: usize = 2_000;

pub fn name(said: &str, files: &[String]) -> String {
    first_name(said, files).unwrap_or_else(|| NEW.into())
}

/// What a helper of this session is called: as it was given, else after its order, and as no other of them.
pub fn helper(w: &Write, of: ThingId, given: Option<&str>, order: &str) -> Result<String> {
    let name = given.and_then(|it| given_name(it, HELPER)).or_else(|| given_name(order, HELPER));
    unlike(w, of, None, name.unwrap_or_else(|| "Helper".into()))
}

/// The same name with a number, when another that this session started has it.
pub fn unlike(w: &Write, of: ThingId, me: Option<ThingId>, name: String) -> Result<String> {
    let all: Vec<_> =
        w.started_by(of)?.into_iter().filter(|it| Some(it.id) != me).map(|it| it.name.to_lowercase()).collect();
    let free = |it: &String| !all.contains(&it.to_lowercase());
    Ok(Some(name.clone()).filter(free).or_else(|| (2..).map(|n| format!("{name} {n}")).find(free)).unwrap_or(name))
}

/// It still has the name that these first words gave it.
pub fn is_from(it: &Thing, said: &Said) -> bool {
    let of = |name: &str| {
        it.name.strip_prefix(name).is_some_and(|more| more.is_empty() || more.trim().parse::<u32>().is_ok())
    };
    let helps = || given_name(&said.text, HELPER).is_some_and(|name| of(&name));
    it.name != NEW && if it.from.is_some() { helps() } else { it.name == name(&said.text, &said.files) }
}

/// What was sent is on its way, and nothing at all has come back.
pub const WAITS: &str = "Waiting for the model";
/// The same after a while, and how long Nova waits before it ends that program.
pub fn silent(waits: std::time::Duration) -> String {
    let (count, what) = match waits.as_secs() {
        secs if secs >= 60 => (secs / 60, "minute"),
        secs => (secs, "second"),
    };
    format!("No answer yet. Nova will wait {count} {what}{}", if count == 1 { "" } else { "s" })
}

/// How a turn ends when Nova itself broke in it.
pub const BROKE: &str = "Nova ran into a problem. Send it again.";
/// The same where no message was at work.
pub const BROKEN: &str = "Nova ran into a problem.";
/// The turn begins once Nova has noted how the folder is, and that takes long.
pub const LOOKS: &str = "Looking at the project";
pub use nova_model::SHORTENS;

/// It has no memory of the session any more, and was told what was said.
pub fn fresh(label: &str) -> String {
    format!("{label} started fresh with a summary.")
}

/// Another agent goes on here.
pub fn got_summary(label: &str) -> String {
    format!("{label} got a summary of this session.")
}

/// Nothing came for so long.
pub fn no_response(time: std::time::Duration) -> String {
    match time.as_secs() / 60 {
        0 => "No response for a while.".into(),
        1 => "No response for a minute.".into(),
        many => format!("No response for {many} minutes."),
    }
}
pub const THINKING: &str = "Thinking";
/// Its request got no answer, and its program sends it once more: "Overloaded. Trying again, 2 of 10".
pub fn again(why: &str, nth: Option<(u32, u32)>) -> String {
    let why = if why.is_empty() { "The model didn't respond" } else { why };
    let nth = nth.map_or_else(String::new, |(nth, of)| format!(", {nth} of {of}"));
    format!("{why}{TRIES}{nth}")
}

/// A message waits and its program is about to begin.
pub const STARTING: &str = "Starting";
/// A helper for which there is no room yet: what is missing, and how many begin before it.
pub fn waits_for(lacks: Lacks, before: usize) -> String {
    let what = match lacks {
        Lacks::Memory => "Waiting for free memory",
        Lacks::Processor => "Waiting for the processor",
        Lacks::Room => "Waiting for a free slot",
    };
    if before == 0 { what.into() } else { format!("{what}, {before} ahead") }
}

/// One whose plan is used up.
pub const WAITS_LIMIT: &str = "Waiting for the plan limit to reset";

/// It says of this moment neither what it thinks nor what it does.
pub const AT_WORK: &str = "Working";

/// What a call does, for the list, and once it is over what it did: "Running npm test", "Ran npm test".
pub fn doing(call: &Call) -> (Work, String) {
    let target = match &call.tool {
        Tool::Read | Tool::Write => own_name(first_line(&call.target)).to_owned(),
        Tool::Run => nova_model::shown_command(&call.target),
        Tool::Web => first_line(&call.target).into(),
        Tool::Agent => nova_model::short_job(first_line(&call.target)),
        _ => by_name(first_line(&call.target)),
    };
    let (work, [runs, did], some) = match &call.tool {
        Tool::Read => (Work::Read, ["Reading", "Read"], "a file"),
        Tool::Search => (Work::Read, ["Searching", "Searched"], ""),
        Tool::Web if target.contains("://") => (Work::Read, ["Opening", "Opened"], ""),
        Tool::Web => (Work::Read, ["Searching the web", "Searched the web"], ""),
        Tool::Write => (Work::Write, ["Editing", "Edited"], "a file"),
        Tool::Run => (Work::Run, ["Running", "Ran"], "a command"),
        Tool::Agent if target.is_empty() => (Work::Help, ["Asking a helper", "Asked a helper"], ""),
        Tool::Agent => (Work::Help, ["Asking a helper:", "Asked a helper:"], ""),
        Tool::Other(name) => {
            let it = nova_model::used::used(name);
            let verb = it.verb[if call.state == CallState::Running { 1 } else { 2 }];
            return (Work::Run, clip(format!("{verb} {}", it.thing).trim_start(), LINE));
        }
    };
    let verb = if call.state == CallState::Running { runs } else { did };
    let what = if target.is_empty() { some } else { &target };
    (work, clip(format!("{verb} {what}").trim_end(), LINE))
}

/// The same for a person: what it is for, when its agent said so. Another agent is told what was really done.
pub fn doing_for(call: &Call) -> (Work, String) {
    let (work, does) = doing(call);
    (work, if call.why.is_empty() { does } else { line(&call.why) })
}

pub fn line(text: &str) -> String {
    clip(&plain_line(text), LINE)
}

/// How a thread looks after a turn, before anyone has opened it.
pub fn came_of(w: &Write, thing: ThingId, run: Option<RunId>, ended: &Ended) -> Result<(Mark, String)> {
    Ok(match &ended.why {
        Why::Done => {
            let mut items = w.newest(thing, 0, 50)?.into_iter().filter(|i| i.run == run);
            let last = items.find_map(|i| if let Body::Words { text, .. } = i.body { Some(line(&text)) } else { None });
            (Mark::Fresh, last.unwrap_or_else(|| "Done".into()))
        }
        // The person did that. It is no failure, and nothing new for them to look at.
        Why::Stopped => (Mark::Seen, nova_model::STOPPED.into()),
        Why::CutOff => (Mark::Stopped, "Interrupted.".into()),
        Why::Failed(words) => (Mark::Stopped, line(words)),
        Why::Limit { .. } => (Mark::Stopped, "Plan limit reached.".into()),
    })
}

/// The limit that it stands at, when that is why it ended.
pub fn limit(why: &Why) -> Option<AtLimit> {
    if let Why::Limit { until } = why { Some(AtLimit { until: *until }) } else { None }
}

/// What a routine put into the talk with Nova, for its agent.
pub fn by_itself(item: &Item) -> Option<String> {
    let Body::Did(did) = &item.body else { return None };
    let thread = did.thing.map(|id| format!(" (session {})", short(id.0))).unwrap_or_default();
    (did.what == What::Routine && item.run.is_none()).then(|| format!("Automatic: {}{thread}", did.name))
}

/// A plan with how far it is, on one line.
pub fn plan(plan: &nova_model::Plan) -> String {
    let steps = plan.phases.iter().flat_map(|p| &p.steps);
    let sign = |s: &nova_model::Step| match s.state {
        nova_model::StepState::Done => "[x]",
        nova_model::StepState::Now => "[>]",
        nova_model::StepState::Todo => "[ ]",
    };
    format!("Plan: {}", steps.map(|s| format!("{} {}", sign(s), s.text)).collect::<Vec<_>>().join("  "))
}

/// The talk after place `after`, for an agent that comes into it: all of it, or its end.
pub fn before(w: &Write, thing: ThingId, after: u64) -> Result<String> {
    before_in(w, thing, after, BEFORE)
}

fn before_in(w: &Write, thing: ThingId, after: u64, room: usize) -> Result<String> {
    let it = talk(thing, w.newest(thing, after, ITEMS)?, room);
    Ok(if it.says.is_empty() { it.says } else { format!("{CAME_IN}\n\n{}", it.says) })
}

const CAME_IN: &str = "This is what was said in this session before you came in.";

/// How much of a talk a model gets that holds so many tokens: a quarter of them at most, three letters for each.
pub fn room(window: Option<u64>) -> usize {
    window.map_or(BEFORE, |all| usize::try_from(all / 4 * 3).unwrap_or(MOST).clamp(LEAST, MOST))
}

/// By agent and model: how many tokens it holds, as its program said last.
const WINDOW: &str = "window";

fn window_of(agent: &str, model: Option<&str>) -> Uuid {
    Uuid::new_v5(
        &Uuid::NAMESPACE_OID,
        format!("{} {}", nova_model::of_account(agent).0, model.unwrap_or_default()).as_bytes(),
    )
}

pub fn holds(w: &mut Write, pick: &Pick, all: u64) -> Result<()> {
    let id = window_of(&pick.agent, pick.model.as_deref());
    if all == 0 || w.kept::<u64>(WINDOW, id)? == Some(all) { Ok(()) } else { w.keep(WINDOW, id, Some(&all)) }
}

pub fn window(w: &Write, pick: &Pick) -> Result<Option<u64>> {
    w.kept(WINDOW, window_of(&pick.agent, pick.model.as_deref()))
}

/// By thread: what its agent's program made of the talk when it made its memory shorter last, and up to where that goes.
const SUMMARY: &str = "summary";

#[derive(Serialize, Deserialize)]
struct Summary {
    text: String,
    until: u64,
    /// The sentences that were remembered and that its agent had heard by then: they can stand in it.
    #[serde(default)]
    heard: HashSet<Uuid>,
}

pub fn sums_up(w: &mut Write, thing: ThingId, mut text: String) -> Result<()> {
    both_ends(&mut text, MOST / SUMMED);
    let until = w.last(thing)?;
    // It is made of the one before, also when that one may not be told any more.
    let before = w.kept::<Summary>(SUMMARY, thing.0)?.map(|it| it.heard).unwrap_or_default();
    let heard = memory::heard_here(w, thing)?.into_iter().chain(before).collect();
    w.keep(SUMMARY, thing.0, Some(&Summary { text, until, heard }))
}

/// This sentence is gone, or says something else now. That it was heard there stays known: its agent can say it again.
pub fn forgets_summaries_with(w: &mut Write, sentence: Uuid) -> Result<()> {
    for (thing, it) in w.all_kept::<Summary>(SUMMARY)? {
        if it.heard.contains(&sentence) {
            w.keep(SUMMARY, thing, Some(&Summary { text: String::new(), ..it }))?;
        }
    }
    Ok(())
}

/// Its agent begins anew and hears nothing that was taken back, so what it will say of the session is clean again.
pub fn cleans_summary(w: &mut Write, thing: ThingId) -> Result<()> {
    match w.kept::<Summary>(SUMMARY, thing.0)? {
        Some(it) if !memory::all_hold(w, &it.heard)? => forgets_summary(w, thing),
        _ => Ok(()),
    }
}

/// The person took something back that may stand in it.
pub fn forgets_summary(w: &mut Write, thing: ThingId) -> Result<()> {
    w.keep::<Summary>(SUMMARY, thing.0, None)
}

/// The same for one that has our tools. Of a talk that is too long it hears its first message, for that is what all of it is
/// about, then what the program of the last one made of it, then a word of all that the person said and chose since, then its
/// end, and how it reads what is between them. `room`: for all of it.
pub fn before_with_tools(w: &Write, thing: ThingId, after: u64, room: usize) -> Result<String> {
    let all = w.newest(thing, after, ITEMS)?;
    let is_first =
        |it: &Item| it.n > after && matches!(&it.body, Body::Said(said) if said.sent == Sent::Taken && !said.left_out);
    let first = w.oldest(thing, 64)?.into_iter().find(is_first);
    let whole = talk(thing, all.clone(), room);
    // What it is about can stand at the end of a long first message, and there it is with all behind it.
    let Some(mut first) = first.filter(|it| whole.from > it.n) else {
        return before_in(w, thing, after, room);
    };
    if let Body::Said(Said { text, .. }) = &mut first.body {
        both_ends(text, room / BEGAN);
    }
    let (n, next) = (first.n, all.first().map_or(0, |it| it.n + 1));
    let mut began = talk(thing, [first], usize::MAX).says;
    // Who came into a room has not heard all that its agent noted.
    let summary = w.kept::<Summary>(SUMMARY, thing.0)?.filter(|it| after == 0 && it.until > n && !it.text.is_empty());
    let summary = match summary {
        Some(it) if rooms::table(w, thing)?.is_none() && memory::all_hold(w, &it.heard)? => Some(it),
        _ => None,
    };
    if let Some(mut it) = summary {
        both_ends(&mut it.text, room / SUMMED);
        began = format!("{began}\n\n{}", crate::tools::data("what the last agent noted of it", &it.text));
    }
    let changed = changed(&all, room / WANTED / 4);
    let (wants, room) = (room / WANTED, room.saturating_sub(began.len() + changed.len()));
    let since = |room| talk(thing, all.iter().filter(|it| it.n > n).cloned(), room);
    // What the one does not need the other has.
    let needs = wanted(w, thing, (n, since(room.saturating_sub(wants)).from), wants)?.len();
    let end = since(room.saturating_sub(needs));
    let wanted = wanted(w, thing, (n, end.from), wants)?;
    let rest = format!("read {} from {}", short(thing.0), (end.from.saturating_add(end.cut.into())).min(next));
    let (also, wanted) = if wanted.is_empty() {
        ("", wanted)
    } else {
        (", what the person said and chose since,", format!("\n\n[…]\n\n{wanted}"))
    };
    Ok(format!(
        "{CAME_IN} Here are its first message{also} and its end. What is between them: {rest}.\n\n{began}{wanted}\n\n[…]\n\n{}{changed}",
        end.says
    ))
}

/// The files that its last turns changed, the newest first, each once.
fn changed(all: &[Item], mut room: usize) -> String {
    let mut files: Vec<&str> = vec![];
    for item in all {
        let those: Vec<&str> = match &item.body {
            Body::Call(call) if call.tool == Tool::Write && call.state == CallState::Done => vec![&call.target],
            Body::Ended(ended) => ended.wrote.iter().map(|it| &*it.path).collect(),
            _ => continue,
        };
        for path in those.into_iter().filter(|it| !it.is_empty()) {
            if !files.contains(&path) && path.len() + 2 <= room {
                room -= path.len() + 2;
                files.push(path);
            }
        }
    }
    if files.is_empty() { String::new() } else { format!("\n\nFiles changed here: {}", files.join(", ")) }
}

/// Its beginning and its end, for what it is about can stand at either.
fn both_ends(text: &mut String, most: usize) {
    if text.len() > most {
        let (head, tail) = (text.floor_char_boundary(most / 2), text.ceil_char_boundary(text.len() - most / 2));
        *text = format!("{} … {}", &text[..head], &text[tail..]);
    }
}

/// What the people said between these places, and what they chose where they were asked. That a command was allowed says
/// nothing about the work.
fn wanted(w: &Write, thing: ThingId, between: (u64, u64), room: usize) -> Result<String> {
    let mut all = w.newest_of(thing, between, "said", WANTED_MOST)?;
    all.extend(w.newest_of(thing, between, "ask", WANTED_MOST)?);
    all.retain_mut(|it| match &mut it.body {
        Body::Said(Said { by: Who::Me | Who::Person(_), text, .. }) => {
            both_ends(text, WANTED_EACH);
            true
        }
        Body::Ask(ask) => {
            both_ends(&mut ask.text, WANTED_EACH);
            let AskState::Answered(answer) = &mut ask.state else { return false };
            if let Answer::Words(words) = answer {
                both_ends(words, WANTED_EACH);
            }
            matches!(ask.kind, AskKind::Choice { .. })
        }
        _ => false,
    });
    all.sort_unstable_by_key(|it| std::cmp::Reverse(it.n));
    Ok(talk(thing, all, room).says)
}

/// Stands between what an agent missed and its message. The pretend agent knows it by these words.
pub const FOR_NOW: &str = "\n\nThis is for you now:\n\n";

/// The person reads that a program broke. The message to its agent says so itself.
pub const TRIED_AGAIN: &str = "The agent didn't start. Nova tried again.";
/// One Stop for several, and these had ended while something else is at work there by now.
pub fn had_ended(names: &[String]) -> Option<String> {
    match names {
        [] => None,
        [one] => Some(format!("{one} had stopped. What runs there now continues.")),
        all => Some(format!("{} had stopped. What runs there now continues.", all.join(", "))),
    }
}

pub const BEGAN_AGAIN: &str = "The agent stopped unexpectedly. Nova restarted it.";

/// The same for one that goes on with its own talk, before its next message. What came to `nova` since the last turn there
/// goes with that message already. What Nova noted there for the person, say that its program was started anew, is no news by
/// itself.
pub fn meanwhile(w: &Write, thing: ThingId, after: u64, nova: bool) -> Result<String> {
    let since = w.newest(thing, after, ITEMS)?.into_iter();
    let it = talk(thing, since.skip_while(|it| nova && !matches!(it.body, Body::Ended(_))), BEFORE);
    Ok(if it.news {
        format!("This is what was said in this session while you were away.\n\n{}{FOR_NOW}", it.says)
    } else {
        String::new()
    })
}

/// Some of a talk, as an agent reads it.
struct Talk {
    says: String,
    /// It says more than what Nova noted for the person: what an agent left running and what became of that is its work.
    news: bool,
    /// Its first item, and whether that is only the end of it.
    from: u64,
    cut: bool,
}

/// These, the newest first, in so much room.
fn talk(thing: ThingId, items: impl IntoIterator<Item = Item>, mut room: usize) -> Talk {
    let (mut news, mut from, mut cut) = (false, u64::MAX, false);
    let mut parts = vec![];
    let mut planned = false;
    // What came of its last tools nobody took up yet.
    let mut last = true;
    for item in items {
        let itself = by_itself(&item);
        let ends = |it: &str| [LEFT_NOW, LEFT_LONG, WITH_IT].iter().any(|begin| it.starts_with(begin));
        let noted = match &item.body {
            Body::Note(it) => !ends(it),
            it => matches!(it, Body::Compacted(_)),
        };
        let part = match item.body {
            Body::Said(Said { by, text, files, sent: Sent::Taken, left_out: false, .. }) => match by {
                Who::Me => format!("Person: {text}{}{}", crate::tools::along(&files), attached(&files)),
                Who::Person(by) => crate::rooms::quoted(&by.name, &text),
                Who::Agent(by) if by == thing => format!("What the agent waited for: {text}"),
                Who::Agent(_) => format!("Another agent: {text}"),
                Who::Caller(by) => crate::door::quoted(&by.name, &text),
            },
            Body::Words { text, .. } => {
                last = false;
                format!("Agent: {text}")
            }
            Body::Call(call) if call.state == CallState::CutOff => {
                format!("Agent did: {}, which was cut off. Look how far it came before you do it again", doing(&call).1)
            }
            Body::Call(call) if call.state != CallState::Running => {
                let out = if call.out.is_empty() { &call.result } else { &call.out };
                let came = &out[out.ceil_char_boundary(out.len().saturating_sub(CAME))..];
                // It can hold any words, also such as look like the person's.
                let came = (last && !came.is_empty()).then(|| crate::tools::data("what came of it", came));
                let did = format!("Agent did: {}", doing(&call).1);
                // Never without the mark at its beginning.
                match came.map(|came| format!("{did}\n{came}")).filter(|it| it.len() <= room) {
                    Some(it) => it,
                    None => did,
                }
            }
            // The newest one says it all.
            Body::Plan(it) if !planned => {
                planned = true;
                plan(&it)
            }
            Body::Ask(ask) => format!("Agent asked the person: {} ({})", ask.for_agents(), crate::tools::asked(&ask)),
            Body::Note(text) => format!("Nova: {text}"),
            Body::Compacted(_) => format!("Nova: {}", nova_model::SHORTENED),
            _ if itself.is_some() => itself.unwrap_or_default(),
            _ => continue,
        };
        news |= !noted;
        from = item.n;
        if part.len() > room {
            cut = true;
            // Its end says more than its beginning.
            parts.push(format!("…{}", &part[part.ceil_char_boundary(part.len() - room)..]));
            break;
        }
        room -= part.len();
        parts.push(part);
    }
    parts.reverse();
    Talk { says: parts.join("\n\n"), news, from, cut }
}

/// Pictures, PDFs and all else that came with a message, each by its path: whoever goes on looks at it when it has to.
fn attached(files: &[String]) -> String {
    let real = files.iter().filter(|it| !it.starts_with(NAMED) && nova_model::Along::of(it).is_none());
    real.map(|it| format!("\n(Attached: {it})")).collect()
}

/// About how many bytes an item takes in a frame.
pub fn size(item: &Item) -> usize {
    500 + text_size(&item.body)
}

pub fn files_size(files: &[String]) -> usize {
    files.iter().map(|f| f.len() + 20).sum()
}

pub fn plan_size(plan: &nova_model::Plan) -> usize {
    plan.phases.iter().flat_map(|p| &p.steps).map(|s| s.text.len() + 40).sum()
}

pub fn text_size(body: &Body) -> usize {
    match body {
        Body::Said(said) => said.text.len() + files_size(&said.files),
        Body::Words { text, .. } | Body::Thought { text, .. } => text.len(),
        Body::Call(call) => call.target.len() + call.result.len() + call.out.len(),
        Body::Plan(plan) => plan_size(plan),
        Body::Ask(ask) => ask.text.len() + ask.why.len() + format!("{:?}", ask.kind).len(),
        Body::Note(text) => text.len(),
        Body::Compacted(it) => it.says.len(),
        Body::Did(did) => did.name.len() + did.no.as_ref().map_or(0, String::len),
        Body::Shared(it) => it.name.len(),
        Body::Speaks(_) => 0,
        Body::Ended(ended) => ended.wrote.iter().map(|file| file.path.len() + 40).sum(),
        Body::Unknown(odd) => odd.to_string().len(),
    }
}

#[cfg(test)]
mod tests {
    use nova_model::{Call, CallState, Tool};

    /// The list, the helpers and whoever goes on with the work read this line, and nobody opened anything for it (#730).
    #[test]
    fn the_line_of_a_session_shows_no_key_of_its_command() {
        let does = |target: &str| {
            super::doing(&Call { tool: Tool::Run, state: CallState::Running, target: target.into(), ..Call::default() })
                .1
        };
        assert_eq!(does("cd shop && ./run --token abc"), "Running ./run --token ***");
        assert_eq!(does("docker login -u me -p abc"), "Running docker login");
        assert_eq!(does("npm test"), "Running npm test");
    }
}
