//! The few words Nova writes itself: names, what is happening, what came of it.

use crate::turn::{LEFT, WITH_IT};
use nova_model::{
    AtLimit, Body, Call, CallState, Ended, HELPER, Item, Mark, RunId, Said, TRIES, Thing, ThingId, Tool, Why, Work,
    by_name, command, first_line, first_name, given_name, own_name, plain_line,
    tools::{What, short},
};
pub use nova_model::{NEW, clip};
use nova_store::{Result, Write};

/// What is said to an agent that ended in the middle of something.
pub const GO_ON: &str = "Go on where you stopped.";
const LINE: usize = 160;
<<<<<<< the-base
/// How much of the talk so far an agent gets that has not seen it.
const BEFORE: usize = 24 << 10;
/// Of what a tool said, for who goes on behind it.
const CAME: usize = 2_000;
||||||| 201bcb7a47
/// How much of the talk so far an agent gets that has not seen it.
const BEFORE: usize = 24 << 10;
=======
>>>>>>> as-it-was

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
/// How a turn ends when Nova itself broke in it.
pub const BROKE: &str = "Nova broke here. Send again.";
/// The same where no message was at work.
pub const BROKEN: &str = "Nova broke here.";
/// The turn begins once Nova has noted how the folder is, and that takes long.
pub const LOOKS: &str = "Looking at the project";
pub const SHORTENS: &str = "Shortening its memory";
pub const THINKING: &str = "Thinking";
/// Its request got no answer, and its program sends it once more: "Overloaded. Trying again, 2 of 10".
pub fn again(why: &str, nth: Option<(u32, u32)>) -> String {
    let why = if why.is_empty() { "The model did not answer" } else { why };
    let nth = nth.map_or_else(String::new, |(nth, of)| format!(", {nth} of {of}"));
    format!("{why}{TRIES}{nth}")
}

/// A message waits and its program is about to begin.
pub const STARTING: &str = "Starting";
/// A helper for which there is no room yet, and one whose plan is used up.
pub const WAITS_ROOM: &str = "Waits, its computer is busy";
pub const WAITS_LIMIT: &str = "Waits for the limit of its plan";

/// It says of this moment neither what it thinks nor what it does.
pub const AT_WORK: &str = "At work";

/// What a call does, for the list, and once it is over what it did: "Running npm test", "Ran npm test".
pub fn doing(call: &Call) -> (Work, String) {
    let target = match &call.tool {
        Tool::Read | Tool::Write => own_name(first_line(&call.target)).to_owned(),
        Tool::Run => command(&call.target),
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
        Why::CutOff => (Mark::Stopped, "Cut off in the middle.".into()),
        Why::Failed(words) => (Mark::Stopped, line(words)),
        Why::Limit { .. } => (Mark::Stopped, "The plan's limit is reached.".into()),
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
    (did.what == What::Routine && item.run.is_none()).then(|| format!("By itself: {}{thread}", did.name))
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

<<<<<<< the-base
/// The talk after place `after`, for an agent that comes into it.
pub fn before(w: &Write, thing: ThingId, after: u64) -> Result<String> {
    let (talk, _) = talk(thing, w.newest(thing, after, 300)?);
    Ok(if talk.is_empty() {
        talk
    } else {
        format!("This is what was said in this session before you came in.\n\n{talk}")
    })
}

/// Stands between what an agent missed and its message. The pretend agent knows it by these words.
pub const FOR_NOW: &str = "\n\nThis is for you now:\n\n";

/// The person reads that a program broke. The message to its agent says so itself.
pub const TRIED_AGAIN: &str = "Its program did not start, so Nova tried it once more.";
pub const BEGAN_AGAIN: &str = "Its program ended in the middle, so Nova started it once more.";

/// The same for one that goes on with its own talk, before its next message. What came to `nova` since the last turn there
/// goes with that message already. What Nova noted there for the person, say that its program was started anew, is no news by
/// itself.
pub fn meanwhile(w: &Write, thing: ThingId, after: u64, nova: bool) -> Result<String> {
    let since = w.newest(thing, after, 300)?.into_iter();
    let (talk, news) = talk(thing, since.skip_while(|it| nova && !matches!(it.body, Body::Ended(_))));
    Ok(if news {
        format!("This is what was said in this session while you were away.\n\n{talk}{FOR_NOW}")
    } else {
        String::new()
    })
}

/// These, the newest first, as an agent reads them. Also whether they say more than what Nova noted for the person: what an
/// agent left running and what became of that is its work.
fn talk(thing: ThingId, items: impl IntoIterator<Item = Item>) -> (String, bool) {
    let mut news = false;
    let mut parts = vec![];
    let mut room = BEFORE;
    let mut planned = false;
    // What came of its last tools nobody took up yet.
    let mut last = true;
    for item in items {
        let itself = by_itself(&item);
        let noted = matches!(&item.body, Body::Note(it) if it != LEFT && !it.starts_with(WITH_IT));
        let part = match item.body {
            Body::Said(Said { by, text, files, sent: Sent::Taken, left_out: false, .. }) => match by {
                Who::Me => format!("Person: {text}{}", crate::tools::along(&files)),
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
            Body::Ask(ask) => format!("Agent asked the person: {} ({})", ask.text, crate::tools::asked(&ask)),
            Body::Note(text) => format!("Nova: {text}"),
            _ if itself.is_some() => itself.unwrap_or_default(),
            _ => continue,
        };
        news |= !noted;
        if part.len() > room {
            // Its end says more than its beginning.
            parts.push(format!("…{}", &part[part.ceil_char_boundary(part.len() - room)..]));
            break;
        }
        room -= part.len();
        parts.push(part);
    }
    parts.reverse();
    (parts.join("\n\n"), news)
}

||||||| 201bcb7a47
/// The talk after place `after`, for an agent that did not hear it.
pub fn before(w: &Write, thing: ThingId, after: u64) -> Result<String> {
    let mut parts = vec![];
    let mut room = BEFORE;
    let mut planned = false;
    for item in w.newest(thing, after, 300)? {
        let itself = by_itself(&item);
        let part = match item.body {
            Body::Said(Said { by, text, files, sent: Sent::Taken, left_out: false, .. }) => match by {
                Who::Me => format!("Person: {text}{}", crate::tools::along(&files)),
                Who::Person(by) => crate::rooms::quoted(&by.name, &text),
                Who::Agent(by) if by == thing => format!("What the agent waited for: {text}"),
                Who::Agent(_) => format!("Another agent: {text}"),
            },
            Body::Words { text, .. } => format!("Agent: {text}"),
            Body::Call(call) if call.state != CallState::Running => format!("Agent did: {}", doing(&call).1),
            // The newest one says it all.
            Body::Plan(it) if !planned => {
                planned = true;
                plan(&it)
            }
            Body::Ask(ask) => format!("Agent asked the person: {} ({})", ask.text, crate::tools::asked(&ask)),
            Body::Note(text) => format!("Nova: {text}"),
            _ if itself.is_some() => itself.unwrap_or_default(),
            _ => continue,
        };
        if part.len() > room {
            // Its end says more than its beginning.
            parts.push(format!("…{}", &part[part.ceil_char_boundary(part.len() - room)..]));
            break;
        }
        room -= part.len();
        parts.push(part);
    }
    parts.reverse();
    let talk = parts.join("\n\n");
    Ok(if talk.is_empty() {
        talk
    } else {
        format!("This is what was said in this session before you came in.\n\n{talk}")
    })
}

=======
>>>>>>> as-it-was
/// About how many bytes an item takes in a frame.
pub fn size(item: &Item) -> usize {
    500 + text_size(&item.body)
}

pub fn files_size(files: &[String]) -> usize {
    files.iter().map(|f| f.len() + 20).sum()
}

pub fn text_size(body: &Body) -> usize {
    match body {
        Body::Said(said) => said.text.len() + files_size(&said.files),
        Body::Words { text, .. } | Body::Thought { text, .. } => text.len(),
        Body::Call(call) => call.target.len() + call.result.len() + call.out.len(),
        Body::Plan(plan) => plan.phases.iter().flat_map(|p| &p.steps).map(|s| s.text.len() + 40).sum(),
        Body::Ask(ask) => ask.text.len() + ask.why.len() + format!("{:?}", ask.kind).len(),
        Body::Note(text) => text.len(),
        Body::Did(did) => did.name.len() + did.no.as_ref().map_or(0, String::len),
        Body::Shared(it) => it.name.len(),
        Body::Speaks(_) => 0,
        Body::Ended(ended) => ended.wrote.iter().map(|file| file.path.len() + 40).sum(),
        Body::Unknown(odd) => odd.to_string().len(),
    }
}
