//! What an agent is told of a talk that it did not hear, so that nobody has to explain anything again. No model writes it.

use crate::{
    rooms,
    tools::{self, data},
    words::{by_itself, clip, doing, line, plan},
};
use nova_model::{
    Answer, Ask, AskKind, AskState, Body, CallState, Item, Said, Sent, Thing, ThingId, Tool, Who, tools::short,
};
use nova_store::{Result, Write};
use std::collections::{HashMap, HashSet};

/// So much at most, about 12,000 tokens. Of that so much for what the person wrote, for what was decided, and for one
/// message. The rest is for the newest of the talk.
const ALL: usize = 48 << 10;
const PERSON: usize = 20 << 10;
const DECIDED: usize = 6 << 10;
const FIRST: usize = 6 << 10;
const MESSAGE: usize = 1_500;
/// Of a message that stands above whole, and of what a command said last.
const AGAIN: usize = 200;
const OUT: usize = 2_000;
const FILES: usize = 30;
const HELPERS: usize = 10;
/// So many entries are looked at for the newest of the talk, and so many commands for one that failed.
const NEWEST: u32 = 300;

/// Ends what Nova tells in front of a message.
pub const TOLD: &str = "So far what Nova tells you. The message to you now:";

/// The talk after place `after`, for an agent that did not hear it. A short one is told as it was. Of a long one all that the
/// person wrote and what was decided comes first, else that would be what falls away.
/// It goes in front of a message, and some programs call their session after the first line they get: so that has the name
/// of this one, and never begins like a command.
pub fn before(w: &Write, thing: ThingId, after: u64) -> Result<String> {
    let Some(it) = w.thing(thing)? else { return Ok(String::new()) };
    let mut talk = talk(w, thing, after, ALL, false)?;
    if talk.words.is_empty() {
        return Ok(String::new());
    }
    let mut parts = vec![];
    // What others in a room may not see is not told here either.
    if talk.asked && rooms::table(w, thing)?.is_none() {
        parts.extend(stands(w, &it, after)?);
    }
    if talk.from.is_some() {
        let mut first = vec![persons(w, thing, after)?, decided(w, thing, after)?];
        first.retain(|it| !it.is_empty());
        first.append(&mut parts);
        parts = first;
        let room = ALL.saturating_sub(parts.iter().map(String::len).sum());
        talk = self::talk(w, thing, after, room, true)?;
        parts.push(format!(
            "The newest of the talk. What stands before it there is left out, except for what is above. If you miss something, \
             read this session with nova's tool read: {}",
            short(thing.0)
        ));
    }
    parts.push(talk.words);
    Ok(format!(
        "Session: {}\n\nNova tells you what was said in it before you came in. Nobody writes this to you now.\n\n{}\n\n{TOLD}",
        it.name,
        parts.join("\n\n")
    ))
}

struct Talk {
    words: String,
    /// Where it begins, when something before that is left out.
    from: Option<u64>,
    /// Somebody wrote in it.
    asked: bool,
}

/// The newest of the talk, as it was. `again`: what the person wrote and the plan stand above.
fn talk(w: &Write, thing: ThingId, after: u64, mut room: usize, again: bool) -> Result<Talk> {
    let items = w.newest(thing, after, NEWEST)?;
    let more = items.len() == NEWEST as usize;
    let mut from = items.last().filter(|_| more).map(|it| it.n);
    let (mut parts, mut planned, mut asked) = (vec![], again, false);
    for item in items {
        let itself = by_itself(&item);
        let part = match item.body {
            Body::Said(Said { by, text, files, sent: Sent::Taken, left_out: false, .. }) => {
                asked = true;
                match by {
                    Who::Me if again => format!("Person: {}", clip(&text, AGAIN)),
                    Who::Me => format!("Person: {text}{}", tools::along(&files)),
                    Who::Person(by) => rooms::quoted(&by.name, &text),
                    Who::Agent(by) if by == thing => format!("What the agent waited for: {text}"),
                    Who::Agent(_) => format!("Another agent: {text}"),
                }
            }
            Body::Words { text, .. } => format!("Agent: {text}"),
            Body::Call(call) if call.state != CallState::Running => format!("Agent did: {}", doing(&call).1),
            // The newest one says it all.
            Body::Plan(it) if !planned => {
                planned = true;
                plan(&it)
            }
            Body::Ask(ask) => question(&ask),
            Body::Note(text) => format!("Nova: {text}"),
            _ if itself.is_some() => itself.unwrap_or_default(),
            _ => continue,
        };
        if part.len() > room {
            // Its end says more than its beginning.
            parts.push(format!("…{}", &part[part.ceil_char_boundary(part.len() - room)..]));
            from = Some(item.n);
            break;
        }
        room -= part.len();
        parts.push(part);
    }
    parts.reverse();
    Ok(Talk { words: parts.join("\n\n"), from, asked })
}

fn question(ask: &Ask) -> String {
    format!("Agent asked the person: {} ({})", ask.text, tools::asked(ask))
}

/// Its beginning and its end.
fn shortened(text: &str, most: usize) -> String {
    if text.len() <= most {
        return text.into();
    }
    let (first, last) = (text.floor_char_boundary(most / 2), text.ceil_char_boundary(text.len() - most / 2));
    format!("{} … {}", text[..first].trim_end(), text[last..].trim_start())
}

/// The first of these, which says what it is about, and then the newest ones. They come newest first, and go in order.
fn fit(all: Vec<String>, mut room: usize) -> Vec<String> {
    let count = all.len();
    let mut all = all.into_iter().rev();
    let Some(first) = all.next() else { return vec![] };
    room = room.saturating_sub(first.len());
    let mut kept = vec![];
    for it in all.rev() {
        if it.len() > room {
            break;
        }
        room -= it.len();
        kept.push(it);
    }
    let left = count - 1 - kept.len();
    let gap = (left > 0).then(|| format!("({left} more are left out here)"));
    std::iter::once(first).chain(gap).chain(kept.into_iter().rev()).collect()
}

/// All that the person wrote.
fn persons(w: &Write, thing: ThingId, after: u64) -> Result<String> {
    let mut all: Vec<_> = w
        .newest_with(thing, after, &["\"body\":{\"said\""], u32::MAX)?
        .into_iter()
        .filter_map(|it| match it.body {
            Body::Said(Said { by: Who::Me, text, files, sent: Sent::Taken, left_out: false, .. }) => {
                Some(text + &tools::along(&files))
            }
            _ => None,
        })
        .collect();
    let first = all.len().saturating_sub(1);
    for (at, text) in all.iter_mut().enumerate() {
        *text = format!("- {}", shortened(text, if at == first { FIRST } else { MESSAGE }));
    }
    let all = fit(all, PERSON);
    Ok(if all.is_empty() { String::new() } else { format!("What the person wrote, in order:\n{}", all.join("\n")) })
}

/// The questions with their answers, and the newest plan. That a command was allowed decides nothing.
fn decided(w: &Write, thing: ThingId, after: u64) -> Result<String> {
    let says = |it: Item| match it.body {
        Body::Ask(ask) => {
            let chosen =
                matches!(ask.kind, AskKind::Choice { .. }) || matches!(ask.state, AskState::Answered(Answer::Words(_)));
            (chosen && matches!(ask.state, AskState::Answered(_))).then(|| shortened(&question(&ask), MESSAGE))
        }
        _ => None,
    };
    let asks = w.newest_with(thing, after, &["\"body\":{\"ask\""], u32::MAX)?.into_iter().filter_map(says).collect();
    let mut all = fit(asks, DECIDED);
    if let Some(Item { body: Body::Plan(it), .. }) =
        w.newest_with(thing, after, &["\"body\":{\"plan\""], 1)?.into_iter().next()
    {
        all.push(shortened(&plan(&it), DECIDED));
    }
    Ok(if all.is_empty() { String::new() } else { format!("What was decided:\n{}", all.join("\n")) })
}

/// What came out of it, by what was done and not by what somebody says of it.
fn stands(w: &Write, thing: &Thing, after: u64) -> Result<Vec<String>> {
    let mut all = vec![];
    let (mut order, mut files) = (vec![], HashMap::<String, (u32, u32)>::new());
    let mut wrote = |path: String, added, removed| {
        let it = files.entry(path.clone()).or_insert_with(|| {
            order.push(path);
            (0, 0)
        });
        (it.0, it.1) = (it.0 + added, it.1 + removed);
    };
    for item in w.newest_with(thing.id, after, &["\"tool\":\"write\"", "\"wrote\":["], u32::MAX)? {
        match item.body {
            Body::Call(call) if call.tool == Tool::Write && call.state == CallState::Done => {
                let it = call.changes.unwrap_or_default();
                wrote(call.target, it.added, it.removed);
            }
            Body::Ended(ended) => ended.wrote.into_iter().for_each(|it| wrote(it.path, it.added, it.removed)),
            _ => {}
        }
    }
    if !order.is_empty() {
        let lines = order.iter().take(FILES).map(|path| {
            let (added, removed) = files[path];
            format!("- {} (+{added} -{removed})", line(path))
        });
        let more = order.len().saturating_sub(FILES);
        let more = (more > 0).then(|| format!("- and {more} more"));
        let lines = lines.chain(more).collect::<Vec<_>>().join("\n");
        all.push(format!("Files that were changed, the last one first:\n{lines}"));
    }
    let mut well = HashSet::new();
    for item in w.newest_with(thing.id, after, &["\"tool\":\"run\""], NEWEST)? {
        let Body::Call(call) = item.body else { continue };
        match call.state {
            CallState::Done => _ = well.insert(call.target),
            CallState::Failed if !well.contains(&call.target) => {
                let out = if call.out.is_empty() { &call.result } else { &call.out };
                let end = &out[out.ceil_char_boundary(out.len().saturating_sub(OUT))..];
                let end = if end.trim().is_empty() { String::new() } else { format!("\n{}", data("its output", end)) };
                all.push(format!("This command failed last, and did not go well since: {}{end}", line(&call.target)));
                break;
            }
            _ => {}
        }
    }
    if let Some(it) = thing.background.as_ref().filter(|it| it.count > 0) {
        let names = it.names.iter().take(HELPERS).map(|it| line(it)).collect::<Vec<_>>().join(", ");
        all.push(format!(
            "Still running, started by whoever worked here before you: {}{}",
            it.count,
            if names.is_empty() { names } else { format!(" ({names})") }
        ));
    }
    let mut helpers = w.started_by(thing.id)?;
    helpers.retain(|it| !it.settled && matches!(it.kind, nova_model::Kind::Thread { .. }));
    helpers.sort_by_key(|it| std::cmp::Reverse(it.touched));
    if !helpers.is_empty() {
        let says = |it: &Thing| format!("- {} (session {}): {}", line(&it.name), short(it.id.0), line(&it.line));
        let lines = helpers.iter().take(HELPERS).map(says).collect::<Vec<_>>().join("\n");
        all.push(format!("Sessions that were started from here:\n{lines}"));
    }
    if let Some(branch) = &thing.branch {
        all.push(format!("Branch: {}", line(branch)));
    }
    Ok(all)
}
