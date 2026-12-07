//! Chat on the person's store: threads and DMs read from seq-shell, and the turn events that build a thread's items
//! (the same builder reads stored messages and live events, so a reopened thread looks like the live one).

use std::sync::Arc;

use gpui::SharedString;
use nova_data::sequence_core::goals::{GoalState, StepState as CoreStep};
use nova_data::serde_json::Value;
use nova_data::Api;
use nova_kit::controls::composer::{Command, Face, Mention};
use nova_kit::icons::Mark;
use nova_kit::MarkState;

use super::data::{
    spans_with, t, Call, ChatSource, DocChip, Drove, ErrorInfo, Shot, Work, Goal, GoalStep, Item, Kind, Members, PreviewEntry, Question, RateLimit, RealRef, Replies, Step, StepState, ThreadModel, Who,
};
use crate::real::{agent_mark, mark_of, status_of, thread_id};
use nova_data::sequence_core::group::{ChatMember, MemberKind};
use nova_data::sequence_core::groupchat::member_teammate;
use nova_data::sequence_core::connectors::Connector;
use nova_data::sequence_core::StepTool;
use std::collections::{BTreeSet, HashMap};
use nova_kit::theme::avatar;

pub struct Real(pub Arc<Api>);

/// "10:31" in the person's clock style.
pub fn time_label(ms: i64) -> SharedString {
    nova_data::local_time(ms).map(|(_, _, _, h, m)| nova_kit::platform::clock(h, m)).unwrap_or_default().into()
}

/// An agent's face in a row or mention: its provider's logo, its monogram when it has none.
fn agent_face(kind: &str, name: &str) -> Face {
    match nova_kit::logos::key(kind).or_else(|| nova_kit::logos::key(name)) {
        Some(k) => Face::Icon(k),
        None => Face::Person { initials: initials(name).into(), fill: avatar::UNKNOWN },
    }
}

/// A goal step owner's face: the pilot's own mark, the model's provider logo, or the name's monogram.
fn step_face(api: &Api, who: &str) -> Face {
    if let Some(t) = api.teammates_list(None).unwrap_or_default().into_iter().find(|t| t.id == who || t.name == who) {
        return Face::Mark(mark_of(&t));
    }
    match nova_kit::catalog::model_icon(who) {
        Some(i) => Face::Icon(i),
        None => Face::Person { initials: initials(who).into(), fill: avatar::UNKNOWN },
    }
}

pub(crate) fn glyph(kind: &str) -> &'static str {
    match kind {
        "search" => "search",
        "read" => "file",
        "edit" => "code",
        "term" => "play",
        "web" => "globe",
        // Thinking is not memory; the brain glyph read as "from your brain" on every turn.
        "think" => "lightbulb",
        "computer" => "monitor",
        // A tool call or a kind we have not seen: the wrench, never a default box.
        _ => "wrench",
    }
}

/// An error's inline line: its first line, cut at a word near 80 characters.
pub fn short_error(message: &str) -> String {
    let line = message.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("The turn stopped.");
    if line.chars().count() <= 80 {
        return line.to_string();
    }
    let cut: String = line.chars().take(80).collect();
    let cut = cut.rsplit_once(' ').map(|(a, _)| a).filter(|a| a.len() > 40).unwrap_or(&cut);
    format!("{}\u{2026}", cut.trim_end_matches([',', ';', ':', '.', ' ']))
}

/// A failed turn's line in words for a person: what happened and what to do. The CLI's own text (a status line, what a
/// crashed CLI left on stderr, a path, JSON) is never the line: it stays in the row's detail, behind its disclosure. A
/// line already written for a person is kept, cut as [`short_error`] cuts it.
pub fn error_line(message: &str) -> String {
    let line = message.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    let lower = line.to_lowercase();
    let has = |keys: &[&str]| keys.iter().any(|k| lower.contains(k));
    // The window filled: core's run log already starts the next prompt on a fresh session that reads on from it.
    if nova_data::sequence_core::failover::is_context_full_message(line) {
        return "The context is full. Send your message again and it carries on in a fresh session.".into();
    }
    // "Claude stopped unexpectedly: <its stderr line>" (seq-providers `crash_message`): who, never the stderr line.
    if let Some((who, _)) = line.split_once(" stopped unexpectedly") {
        return format!("{who} stopped unexpectedly. Try again.");
    }
    let json = line.starts_with('{');
    if !json && has(&["429", "rate limit", "too many requests", "overloaded"]) {
        return "The model's service is busy right now. Try again in a moment.".into();
    }
    if !json && has(&["internal server error", "bad gateway", "service unavailable", "gateway timeout", "status 5", "error: 5"]) {
        return "The model's service had a problem. Try again in a moment.".into();
    }
    if !json && has(&["connection", "network", "timeout", " timed ", "dns error", "enotfound", "econnre", "unreachable"]) {
        return "Couldn't reach the model's service. Check your connection and try again.".into();
    }
    // Anything else that is not a sentence for a person: JSON, a path, a URL, a code or a stack frame.
    let code = |w: &str| w.len() >= 5 && w.chars().all(|c| c.is_ascii_uppercase() || c == '_');
    let raw = line.is_empty()
        || ["{", "}", "://", "Error:", "error:", "Exception", "\\", "::", " at ", "0x", "panicked", "request id", "os error"].iter().any(|k| line.contains(k))
        || line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(code)
        || nova_data::plain_error(line).1.is_some();
    if raw {
        return "The reply stopped on an error. Try again.".into();
    }
    short_error(message)
}

/// A used-up plan says what happened and what to do in one line, beside its Retry: which limit,
/// when it resets (the CLI's own words for the time), and that another model goes on now. `None` for any other error.
pub fn limit_line(message: &str) -> Option<String> {
    use nova_data::sequence_core::failover::is_limit_message;
    let line = message.lines().map(str::trim).find(|l| is_limit_message(l))?;
    let lower = line.to_lowercase();
    let which = ["weekly", "session", "5-hour", "opus", "sonnet"].into_iter().find(|k| lower.contains(&format!("{k} limit")));
    let limit = which.map_or("its usage limit".to_string(), |k| format!("the {k} limit"));
    // "... resets Dec 3, 7am (America/Toronto)": the words after "resets", never an epoch (Claude's "reached|1764...").
    let when = line
        .char_indices()
        .find(|(i, _)| line[*i..].to_lowercase().starts_with("resets "))
        .map(|(i, _)| line[i + "resets ".len()..].trim().trim_end_matches('.').to_string())
        .filter(|w| !w.is_empty() && !w.contains('|'));
    Some(match when {
        Some(when) => format!("Out of usage: {limit} resets {when}. Pick another model below to go on now, or retry then."),
        None => format!("Out of usage: {limit} is used up. Pick another model below to go on now, or retry later."),
    })
}

/// The seconds a [`nova_kit::platform::duration`] string says ("45s", "4m 12s", "1h 5m"); 0 for anything else.
fn duration_secs(d: &str) -> u32 {
    d.split_whitespace()
        .filter_map(|tok| {
            let (n, unit) = tok.split_at(tok.len().checked_sub(1)?);
            let n: u32 = n.parse().ok()?;
            Some(n * match unit { "h" => 3600, "m" => 60, "s" => 1, _ => 0 })
        })
        .sum()
}

/// What a lead's thread shows of the side thread it opened while that works (`thread://child`
/// `{parent, thread_id, state, step}`): the "Opened a sub-thread" step names the child's state and its last step at its
/// right, so the person sees it work without opening it. Returns whether a step took it.
pub fn child_pulse(items: &mut [Item], pulse: &Value) -> bool {
    let Some(child) = pulse["thread_id"].as_i64() else { return false };
    let said = if pulse["state"].as_str() == Some("waiting") {
        "Needs you".to_string()
    } else {
        let (label, target) = (pulse["step"]["label"].as_str().unwrap_or_default(), pulse["step"]["target"].as_str().unwrap_or_default());
        let line = target.lines().next().unwrap_or_default();
        // A long target does not fit its row: the label says what kind of step it is.
        match (label.is_empty(), line.chars().count() <= 28) {
            (true, _) => "Running".to_string(),
            (false, true) => format!("{label} {line}").trim().to_string(),
            (false, false) => label.to_string(),
        }
    };
    let mut hit = false;
    for item in items.iter_mut() {
        if let Item::Activity { steps, .. } = item {
            for step in steps.iter_mut().filter(|s| s.opens == Some(child)) {
                step.meta = Some(said.clone().into());
                hit = true;
            }
        }
    }
    hit
}

/// Sub-thread `child` ended (`thread://report`): the step that opened it drops the live line [`child_pulse`] gave it.
pub fn child_ended(items: &mut [Item], child: i64) -> bool {
    let mut hit = false;
    for item in items.iter_mut() {
        if let Item::Activity { steps, .. } = item {
            for step in steps.iter_mut().filter(|s| s.opens == Some(child) && s.meta.is_some()) {
                step.meta = None;
                hit = true;
            }
        }
    }
    hit
}

/// A step joins a work row's steps. One call's two rows are one, found by the call's id; two calls the agent named are
/// two rows whatever their words (a call made again draws as one row with its count, `items::work_steps`). Words join
/// a row only where a side has no call id: `step` is then the quiet activity row Sequence's own MCP server leaves for
/// a call the agent already drew (or a step stored before calls had ids). The stored row names only the act ("Looked up
/// memory"); the agent's step can carry the arguments ("Looked up memory tree"). One of the two stays, with the thread
/// the activity row opened and the fuller words.
fn absorb_step(steps: &mut Vec<Step>, step: Step) {
    let own_tool = |text: &str| {
        matches!(
            text,
            "Posted"
                | "Posted to thread"
                | "Read the thread"
                | "Looked up memory"
                | "Checked notes"
                | "Checked workspace"
                | "Checked location"
                | "Opened a sub-thread"
                | "Opened a ticket"
                | "Asked the person"
        )
    };
    let duplicate = |a: &str, b: &str| {
        if a == b {
            return true;
        }
        let pair = if a.len() < b.len() { (a, b) } else { (b, a) };
        let (short, long) = pair;
        (own_tool(short) || (short == "Posted" && long.starts_with("Posted to thread")))
            && long
                .strip_prefix(short)
                .is_some_and(|rest| rest.starts_with(char::is_whitespace))
    };
    let call = |s: &Step| s.call.as_ref().map(|c| c.id.clone()).filter(|id| !id.is_empty());
    for have in steps.iter_mut() {
        let same = match (call(have), call(&step)) {
            (Some(a), Some(b)) => a == b,
            _ => duplicate(&have.text, &step.text),
        };
        if !same {
            continue;
        }
        if step.text.len() > have.text.len() {
            have.text = step.text.clone();
            have.glyph = step.glyph;
        }
        if have.opens.is_none() {
            have.opens = step.opens;
        }
        if have.call.is_none() {
            have.call = step.call.clone();
        }
        have.running = step.running;
        if have.meta.is_none() {
            have.meta = step.meta.clone();
        }
        return;
    }
    steps.push(step);
}

/// The words a step that starts a sub-thread begins with: the agent's own (`claude.rs`, `event.rs`) and Nova's MCP row.
const STARTS_THREAD: [&str; 4] = ["Started a thread", "Started a subagent", "Opened a sub-thread", "Delegated to "];

/// A Pilot that starts a sub-thread drew a "Started a thread tree drawing" step and,
/// beside it, the sub-thread's own session row. One event, one row: the step goes once its session row is in.
fn drop_session_steps(items: &mut [Item]) -> bool {
    let sessions: Vec<(Option<i64>, String)> = items.iter().filter_map(|i| match i {
        Item::Session { thread, title, .. } => Some((*thread, title.trim().to_string())),
        _ => None,
    }).collect();
    if sessions.is_empty() {
        return false;
    }
    let started = |s: &Step| {
        let text = s.text.trim();
        STARTS_THREAD.iter().any(|p| text.starts_with(p))
            && sessions.iter().any(|(thread, title)| (thread.is_some() && s.opens == *thread) || (!title.is_empty() && text.trim_end_matches('\u{2026}').ends_with(title.as_str())))
    };
    let mut dropped = false;
    for i in items.iter_mut() {
        if let Item::Activity { steps, .. } | Item::Message { work: Some(Work { steps, .. }), .. } = i {
            let n = steps.len();
            steps.retain(|s| !started(s));
            dropped |= steps.len() != n;
        }
    }
    dropped
}

/// A page a turn published before its words were stored drew as a post of its own (the
/// page's chip under a name) over the reply, whose words named the page again as a second chip. The page goes on the
/// reply it belongs to, the next Pilot post before the person speaks again: one chip, under the words.
fn fold_products(items: &mut Vec<Item>) -> bool {
    let mut merged = false;
    let mut i = 0;
    while i < items.len() {
        let lone = matches!(&items[i], Item::Message { who: Who::Pilot(_), body, products, chip: None, error: None, rate_limit: None, replies: None, reactions, quote: None, .. } if body.is_empty() && !products.is_empty() && reactions.is_empty());
        let to = lone
            .then(|| {
                items[i + 1..]
                    .iter()
                    .take_while(|x| !matches!(x, Item::Bubble { .. } | Item::Message { who: Who::Person { .. }, .. } | Item::Day(_)))
                    .position(|x| matches!(x, Item::Message { who: Who::Pilot(_), body, error: None, .. } if !body.is_empty()))
                    .map(|k| i + 1 + k)
            })
            .flatten();
        let Some(to) = to else {
            i += 1;
            continue;
        };
        let Item::Message { products: moved, work, brain, .. } = &mut items[i] else { unreachable!() };
        let moved = std::mem::take(moved);
        let empty = work.is_none() && brain.is_none();
        if let Item::Message { products, .. } = &mut items[to] {
            let mut all: Vec<_> = moved.into_iter().filter(|c| products.iter().all(|p| p.open != c.open)).collect();
            all.append(products);
            *products = all;
        }
        merged = true;
        if empty {
            items.remove(i);
        } else {
            i += 1;
        }
    }
    merged
}

/// A Pilot's `agent_spawn` rows are stored before its reply, so they read in under the person's message. Each moves
/// under the first reply of the Pilot that started it in the same turn, in the order they started, to hang on its
/// tree, so everything it started reads under it. A turn not answered yet keeps them where they are.
fn hang_sessions(items: &mut Vec<Item>) -> bool {
    let person = |i: &Item| matches!(i, Item::Message { who: Who::Person { .. }, .. } | Item::Bubble { .. });
    let says = |i: &Item, by: Mark| matches!(i, Item::Message { who: Who::Pilot(m), .. } | Item::PilotLine { mark: m, .. } if *m == by);
    let mut moved = false;
    let mut start = 0;
    while start < items.len() {
        let end = (start + 1..items.len()).find(|&k| person(&items[k])).unwrap_or(items.len());
        // Each movable session's reply, by index in the turn.
        let mut under: Vec<(usize, usize)> = vec![];
        for ix in start..end {
            let (Item::Session { by, .. } | Item::Relay { by, out: true, .. }) = &items[ix] else { continue };
            let by = *by;
            if (start..ix).any(|k| says(&items[k], by)) {
                continue;
            }
            if let Some(r) = (ix + 1..end).find(|&k| says(&items[k], by)) {
                under.push((ix, r));
            }
        }
        if !under.is_empty() {
            let turn: Vec<Item> = items.drain(start..end).collect();
            let mut out = Vec::with_capacity(turn.len());
            for (k, item) in turn.iter().enumerate() {
                if under.iter().any(|&(ix, _)| ix == start + k) {
                    continue;
                }
                out.push(item.clone());
                out.extend(under.iter().filter(|&&(_, r)| r == start + k).map(|&(ix, _)| turn[ix - start].clone()));
            }
            items.splice(start..start, out);
            moved = true;
        }
        start = end;
    }
    moved
}

/// A Pilot's asks of other Pilots in one turn read as one "Messaged" line: the lines that follow each other join, each
/// Pilot once. The run's own steps for them ("Started a subagent" on that sub-thread, "Messaged a thread") go: the line
/// is the record.
fn join_relays(items: &mut Vec<Item>) -> bool {
    let mut changed = false;
    // First the run's own rows for the Pilots asked: they stand between the lines and would keep them apart.
    let person = |i: &Item| matches!(i, Item::Message { who: Who::Person { .. }, .. } | Item::Bubble { .. });
    let mut start = 0;
    while start < items.len() {
        let end = (start + 1..items.len()).find(|&k| person(&items[k])).unwrap_or(items.len());
        let asked: Vec<Option<i64>> = items[start..end].iter().flat_map(|i| match i {
            Item::Relay { out: true, pilots, .. } => pilots.iter().map(|p| p.1).collect(),
            _ => vec![],
        }).collect();
        let mut gone = 0;
        if !asked.is_empty() {
            let mut k = start;
            while k < end - gone {
                let mine = |steps: &mut Vec<Step>| {
                    let n = steps.len();
                    steps.retain(|s| {
                        let text = s.text.trim();
                        !(text.starts_with(MESSAGED_THREAD) || (STARTS_THREAD.iter().any(|p| text.starts_with(p)) && s.opens.is_some() && asked.contains(&s.opens)))
                    });
                    steps.len() != n
                };
                let emptied = match &mut items[k] {
                    Item::Activity { steps, closing, .. } => {
                        let cut = mine(steps);
                        changed |= cut;
                        cut && steps.is_empty() && closing.is_none()
                    }
                    Item::Message { work: Some(Work { steps, .. }), .. } => {
                        changed |= mine(steps);
                        false
                    }
                    _ => false,
                };
                if emptied {
                    items.remove(k);
                    gone += 1;
                } else {
                    k += 1;
                }
            }
        }
        start = end - gone;
    }
    let mut i = 1;
    while i < items.len() {
        let joins = matches!((&items[i - 1], &items[i]), (Item::Relay { by: a, out: true, .. }, Item::Relay { by: b, out: true, .. }) if a == b);
        if !joins {
            i += 1;
            continue;
        }
        let Item::Relay { pilots: more, .. } = items.remove(i) else { unreachable!() };
        if let Item::Relay { pilots, .. } = &mut items[i - 1] {
            for p in more {
                if !pilots.iter().any(|q| q.0 == p.0) {
                    pilots.push(p);
                }
            }
        }
        changed = true;
    }
    changed
}

/// A Pilot's file drops always sit under its message: a Pilot's files that came as a row of their own in a turn join
/// that Pilot's last words in the turn, before or after them, so they draw under that message. Files with no words of
/// their author in the turn stay where they are. Run where a draw ends (after the replies cards are read), not in
/// [`fold_work`].
pub fn fold_files(items: &mut Vec<Item>) -> bool {
    fold_files_before(items, &mut items.len())
}

/// [`fold_files`], keeping `body` the count of the items before it that remain.
fn fold_files_before(items: &mut Vec<Item>, body: &mut usize) -> bool {
    let person = |i: &Item| matches!(i, Item::Message { who: Who::Person { .. }, .. } | Item::Bubble { .. });
    let alone = |i: &Item| match i {
        Item::Message { who: Who::Pilot(m), body, chip: None, brain: None, replies: None, error: None, rate_limit: None, work: None, products, .. }
            if body.is_empty() && !products.is_empty() => Some(*m),
        _ => None,
    };
    let speaks = |i: &Item, m: Mark| match i {
        Item::Message { who: Who::Pilot(x), body, error: None, rate_limit: None, .. } => *x == m && !body.is_empty(),
        Item::PilotLine { mark, text, question: None, citations, .. } => *mark == m && citations.is_empty() && !text.trim().is_empty(),
        _ => false,
    };
    let mut changed = false;
    let mut start = 0;
    while start < items.len() {
        let mut end = (start + 1..items.len()).find(|&k| person(&items[k])).unwrap_or(items.len());
        let mut k = start;
        while k < end {
            let Some(m) = alone(&items[k]) else {
                k += 1;
                continue;
            };
            let Some(to) = (start..end).rev().find(|&j| j != k && speaks(&items[j], m)) else {
                k += 1;
                continue;
            };
            let Item::Message { products: moved, .. } = items.remove(k) else { unreachable!() };
            if k < *body {
                *body -= 1;
            }
            end -= 1;
            let to = if to > k { to - 1 } else { to };
            if let Item::PilotLine { mark, text, id, reactions, .. } = &items[to] {
                let mut said = Item::message(Who::Pilot(*mark), "", vec![super::data::t(text)]);
                if let Item::Message { id: at, reactions: on, .. } = &mut said {
                    *at = *id;
                    *on = reactions.clone();
                }
                items[to] = said;
            }
            if let Item::Message { products, .. } = &mut items[to] {
                for p in moved {
                    if products.iter().all(|q| q.open != p.open) {
                        products.push(p);
                    }
                }
            }
            changed = true;
        }
        start = end;
    }
    changed
}

/// The step a `thread` message reads as in the run ("Messaged a thread", `event.rs` and `claude.rs`).
const MESSAGED_THREAD: &str = "Messaged a thread";

/// A turn's work is one row (not "Worked", "Worked", "Worked for 23s": one Worked for everything): a later work row of
/// the same turn and Pilot joins the first, wherever it stands, its steps in order, the longest of their times its time.
/// Rows no run wrote (Nova's own tool rows, a store from before turns were kept) join as they did before ids: the next
/// work row of the same Pilot, past at most one plain line of its words, which becomes a thought step. Two rows of two
/// turns never join. Returns whether it merged any.
pub fn fold_work(items: &mut Vec<Item>) -> bool {
    let mut merged = hang_sessions(items);
    merged |= join_relays(items);
    merged |= fold_answers(items);
    merged |= fold_products(items);
    merged |= drop_session_steps(items);
    merged |= super::items::settle_waits(items);
    let mut i = 0;
    while i < items.len() {
        let drop = match &mut items[i] {
            Item::Activity { steps, closing, .. } => {
                steps.retain(|s| !s.text.trim().is_empty());
                steps.is_empty() && closing.is_none()
            }
            _ => false,
        };
        if drop {
            items.remove(i);
            merged = true;
        } else {
            i += 1;
        }
    }
    let mut i = 0;
    while i < items.len() {
        let Item::Activity { mark, turn, .. } = &items[i] else {
            i += 1;
            continue;
        };
        let (mark, turn) = (*mark, turn.clone());
        // A later row of the same turn and Pilot, whatever stands between them.
        let same = turn.as_ref().and_then(|k| (i + 1..items.len()).find(|&j| matches!(&items[j], Item::Activity { mark: m, turn: Some(t), .. } if *m == mark && t == k)));
        let (next, thought) = match same {
            Some(j) => (j, None),
            None => {
                // A row no run wrote: the next work row of the same Pilot, past at most one plain line of its words.
                let thought = match items.get(i + 1) {
                    Some(Item::PilotLine { mark: m, text, question: None, citations, .. }) if *m == mark && citations.is_empty() && !text.trim().is_empty() => Some(text.split_whitespace().collect::<Vec<_>>().join(" ")),
                    _ => None,
                };
                let next = i + 1 + usize::from(thought.is_some());
                if !matches!(items.get(next), Some(Item::Activity { mark: m, turn: t, .. }) if *m == mark && (turn.is_none() || t.is_none())) {
                    i += 1;
                    continue;
                }
                (next, thought)
            }
        };
        let Item::Activity { steps: more, duration: d2, collapsed: c2, verb: v2, turn: t2, .. } = items.remove(next) else { unreachable!() };
        if thought.is_some() {
            items.remove(i + 1);
        }
        let Item::Activity { steps, duration, collapsed, verb, turn, .. } = &mut items[i] else { unreachable!() };
        if turn.is_none() {
            *turn = t2;
        }
        steps.extend(thought.map(|w| Step { glyph: "brain", text: w.into(), meta: None, running: false, failed: false, opens: None, call: None }));
        for step in more {
            if !step.text.trim().is_empty() {
                absorb_step(steps, step);
            }
        }
        if duration_secs(&d2) > duration_secs(duration) {
            *duration = d2;
        }
        *collapsed = *collapsed || c2;
        if *verb != v2 {
            *verb = "worked".into();
        }
        merged = true;
    }
    merged
}

/// An answered approval is a quiet line in its turn's track ("Always allowed ls"), never a lone "Always allow" pill
/// between two "Worked for" rows. Returns whether it moved any.
fn fold_answers(items: &mut Vec<Item>) -> bool {
    let mut moved = false;
    let mut i = 0;
    while i < items.len() {
        let line = match &items[i] {
            Item::PilotLine { mark, text, question: Some(q), .. } if text.trim().is_empty() && q.other.is_empty() && q.options.iter().any(|o| o.0.as_ref() == "Always allow") => {
                q.picked.and_then(|p| q.options.get(p)).map(|(pick, _)| {
                    let said = match pick.as_ref() {
                        "Allow" => "Allowed",
                        "Always allow" => "Always allowed",
                        _ => "Declined",
                    };
                    let what = if q.detail.is_empty() { &q.title } else { &q.detail };
                    (*mark, said == "Declined", format!("{said} {what}"))
                })
            }
            _ => None,
        };
        let track = line.as_ref().and_then(|(mark, ..)| {
            items[..i].iter().rposition(|x| matches!(x, Item::Activity { mark: m, .. } if m == mark)).filter(|&a| !items[a..i].iter().any(|x| matches!(x, Item::Bubble { .. } | Item::Message { who: Who::Person { .. }, .. })))
        });
        // An answer that opens the turn has no track before it; it opens the track of the work after it.
        let after = line.as_ref().filter(|_| track.is_none()).and_then(|(mark, ..)| matches!(items.get(i + 1), Some(Item::Activity { mark: m, .. }) if m == mark).then_some(i));
        match (line, track, after) {
            (Some((_, declined, text)), Some(a), _) => {
                items.remove(i);
                if let Item::Activity { steps, .. } = &mut items[a] {
                    steps.push(Step { glyph: if declined { "x" } else { "check" }, text: text.into(), meta: None, running: false, failed: false, opens: None, call: None });
                }
                moved = true;
            }
            (Some((_, declined, text)), None, Some(a)) => {
                items.remove(i);
                if let Item::Activity { steps, .. } = &mut items[a] {
                    steps.insert(0, Step { glyph: if declined { "x" } else { "check" }, text: text.into(), meta: None, running: false, failed: false, opens: None, call: None });
                }
                moved = true;
            }
            _ => i += 1,
        }
    }
    moved
}

/// Builds a thread's items from its events, one at a time.
pub struct Builder {
    pub dm: bool,
    /// Who speaks for the agent rows: the DM's pilot, the thread's agent, or the one a `who` marker named.
    pub base: Mark,
    pub speaker: Mark,
    /// Inside a live turn: steps stay running until the next arrives.
    pub live: bool,
    /// The newest agent message can take more text.
    open_text: bool,
    activity_at: Option<i64>,
    /// Who joined and has not posted yet: their first post says they joined.
    joined: Vec<Mark>,
    /// The names a person's "@" can call ([`mention_names`]): each reads back as one mention in its Pilot's colour.
    pub names: Vec<(SharedString, Option<Mark>)>,
    /// The earliest row an event changed in place above the newest one (a split reply's head taking work), so the
    /// view measures it again.
    pub touched: Option<usize>,
    /// The stored text since the last other row and how many rows it came in, for [`CODEX_ECHO_BEFORE`].
    echo: (String, usize),
    /// Reaction markers (`[[react:working]]`) are taken out of the agent's text as it streams, even when a chunk ends in
    /// the middle of one.
    react: nova_data::sequence_core::groupchat::ReactionFilter,
    /// Where a reply's words since its last step start (its row, its span, the byte): a step folds them into the work.
    said: Option<(usize, usize, usize)>,
    /// The turn the next events belong to: the stored row's run ([`Self::row`]), or a live run's own key ([`Self::turn`]).
    /// `None` for a row no run wrote: its work joins by position, as before turns were kept.
    turn: Option<SharedString>,
    /// The call under way (its running step came, its end not yet): a screenshot that arrives belongs to its row.
    open_call: Option<String>,
    /// A screenshot that came before any step of its call: the next step is that call.
    pending: Option<(Drove, Option<Shot>, Option<SharedString>)>,
    /// A coding thread's live turn: the agent's reasoning streams into its run as thought rows (coding threads only,
    /// never a Pilot's).
    pub thinks: bool,
    /// The files this run edited that were there before it ("Edited" steps): the pane keeps each one's artifact, the
    /// chat draws no chip for it.
    edited: Vec<String>,
    /// The steps out of Web search's credits in the thread, as `(run, step id)` ([`web_search_marks`]): read from the
    /// run log only when a step needs them.
    pub marks: Option<Box<dyn Fn() -> Marks + Send>>,
    /// What [`Self::marks`] read: once a build, and again by a live build for a step it does not know yet.
    read_marks: Option<Marks>,
    /// The stored connector rows, read only when a connector's step comes: its step reads by the row's name.
    pub connectors: Option<Box<dyn Fn() -> Vec<Connector> + Send>>,
    /// What [`Self::connectors`] read, once a build.
    read_connectors: Option<Vec<Connector>>,
}

/// `(run, step id)` of each step the chat marks out of Web search's credits.
pub type Marks = std::collections::HashSet<(String, String)>;

/// Codex replies stored before the Oct 29 2026 dedupe (seq-providers `Streamed`) hold their streamed deltas and then the
/// whole text again in one row; a stored row before this time that repeats the deltas just before it is not drawn.
const CODEX_ECHO_BEFORE: i64 = 1_793_318_400_000;

/// A live reply's text past this many bytes starts a row of its own at its next paragraph break, so a streamed token
/// lays out only the newest paragraphs, never the whole reply. The rows draw as one reply and merge at the turn's end
/// ([`merge_tails`]).
pub const TAIL_SPLIT: usize = 1200;
/// The id that marks a split reply's later row (no stored message has it).
const TAIL: i64 = i64::MIN;
/// How far back from the newest row a screenshot looks for its call's step: the turn's work is among the last rows.
const SHOT_REACH: usize = 64;

/// A live reply's later row, split off its first ([`TAIL_SPLIT`]).
pub fn split_tail(item: &Item) -> bool {
    matches!(item, Item::Message { id: Some(TAIL), .. })
}

/// A live reply's later rows go back into its first: one message, its whole text, for copy, quote and reactions.
pub fn merge_tails(items: &mut Vec<Item>) -> bool {
    let mut merged = false;
    let mut i = items.len();
    while i > 1 {
        i -= 1;
        if !matches!(&items[i], Item::Message { id: Some(TAIL), .. }) {
            continue;
        }
        let Item::Message { body, .. } = items.remove(i) else { continue };
        merged = true;
        if let Some(Item::Message { body: head, .. }) = items[..i].iter_mut().rev().find(|x| matches!(x, Item::Message { .. })) {
            for span in body {
                match (head.last_mut(), span) {
                    (Some(super::data::Span::Text(a)), super::data::Span::Text(b)) => *a = format!("{a}{b}").into(),
                    (_, span) => head.push(span),
                }
            }
        }
    }
    merged
}

impl Builder {
    /// Items `0..cut` of the list it builds on gave way to `added` others (A2's earlier page): the items it points at
    /// move with them.
    pub fn shift(&mut self, cut: usize, added: usize) {
        let at = |i: usize| (i >= cut).then(|| i - cut + added);
        self.said = self.said.and_then(|(i, span, byte)| Some((at(i)?, span, byte)));
        self.touched = self.touched.and_then(at);
    }

    pub fn new(dm: bool, base: Mark) -> Self {
        Self { dm, base, speaker: base, live: false, open_text: false, activity_at: None, joined: Vec::new(), names: Vec::new(), touched: None, echo: (String::new(), 0), react: Default::default(), said: None, turn: None, open_call: None, pending: None, thinks: false, edited: Vec::new(), marks: None, read_marks: None, connectors: None, read_connectors: None }
    }

    /// A builder for thread `id`: the names "@" can call, and the run log's credits marks ([`web_search_marks`]).
    pub fn of_thread(api: &Api, id: i64, dm: bool, base: Mark) -> Self {
        let mut b = Self::new(dm, base);
        b.names = mention_names(api);
        b.marks = Some(web_search_marks(api, id));
        let store = api.ui_store();
        b.connectors = Some(Box::new(move || store.lock().ok().and_then(|s| s.connectors().ok()).unwrap_or_default()));
        b
    }

    /// Whether step `id` of the row's run is marked out of Web search's credits ([`Marks`]): decided from the run log
    /// alone, so every build marks the same steps. A live build streams one run whose id it does not hold: its step
    /// is known by id, and its run log lines are written before it streams, so a step it does not know yet reads the
    /// log again.
    fn credits_marked(&mut self, id: &str) -> bool {
        let Some(read) = self.marks.as_ref() else { return false };
        if id.is_empty() {
            return false;
        }
        let known = |m: &Marks, live: bool, run: Option<&str>| match live {
            true => m.iter().any(|(_, s)| s == id),
            false => run.is_some_and(|r| m.contains(&(r.to_string(), id.to_string()))),
        };
        let run = self.turn.clone();
        let run = run.as_deref();
        if self.read_marks.as_ref().is_some_and(|m| known(m, self.live, run)) {
            return true;
        }
        if self.read_marks.is_some() && !self.live {
            return false;
        }
        let m = read();
        let yes = known(&m, self.live, run);
        self.read_marks = Some(m);
        yes
    }

    /// A call of a connector Nova gave the agent in words with the name the person knows it by
    /// (`connectors::shown_name`, `event::connector_call_phrase`). The rows are read on the first such step of a build;
    /// a server no row runs keeps the driver's words.
    fn connector_words(&mut self, tool: &StepTool, target: &str) -> Option<(String, String)> {
        if !tool.server.starts_with(nova_data::sequence_core::connectors::SERVER_PREFIX) {
            return None;
        }
        if self.read_connectors.is_none() {
            self.read_connectors = Some(self.connectors.as_ref()?());
        }
        let row = self.read_connectors.as_ref()?.iter().find(|c| c.server == tool.server)?;
        let name = nova_data::seq_shell::connectors::shown_name(row)?;
        nova_data::sequence_core::event::connector_call_phrase(name, &tool.server, &tool.tool, target)
    }

    /// A work product (a doc, sheet, diagram, CSV or artifact) lands in the chat as a chip anyone can open, on the
    /// speaker's reply (a message of its own when the speaker has none yet). Once per reply: a page published
    /// again in a later reply carries its chip there too.
    /// A file the run edited that was there before it: its artifact is the pane's, never a chip in the chat (no diff
    /// belongs in the chat).
    fn edited(&self, path: &str) -> bool {
        !path.is_empty() && self.edited.iter().any(|e| e == path)
    }

    /// A stored or streamed artifact: its chip on the reply it came with, unless it is a file the run [`Self::edited`].
    /// That one still opens the reply, as its chip did: the turn's replies card (its coding thread, in the Pilot's own
    /// chat) hangs on that reply.
    fn artifact(&mut self, items: &mut Vec<Item>, key: &str, title: &str, path: &str, kind: &str, at: i64) {
        if self.edited(path) {
            // A live DM's answer is its bubble and no replies card comes live: an empty reply would draw only its name
            // row. A stored one keeps it for the card (`items_of` drops it if none came).
            if !(self.dm && self.live) {
                let _ = self.head(items, at);
            }
        } else {
            self.product(items, super::products::artifact_chip(key, title, path, kind), at);
        }
    }

    pub fn product(&mut self, items: &mut Vec<Item>, c: DocChip, at: i64) {
        if let Some(Item::Message { products, .. }) = self.head(items, at) {
            if products.iter().all(|p| p.open != c.open) {
                products.push(c);
            }
        }
    }

    /// The speaker's reply in a channel: its newest message when nothing of anyone else's came after it, else a new
    /// one. One message per reply: its text, its work row and its products, never split around them.
    fn reply<'a>(&mut self, items: &'a mut Vec<Item>, at: i64) -> Option<&'a mut Item> {
        let speaker = self.speaker;
        let open = matches!(items.last(), Some(Item::Message { who: Who::Pilot(m), error: None, rate_limit: None, .. }) if *m == speaker);
        if !open {
            self.open_text = false;
            let mut post = Item::message(Who::Pilot(speaker), &time_label(at), vec![]);
            if let (Some(i), Item::Message { joined, .. }) = (self.joined.iter().position(|m| *m == speaker), &mut post) {
                self.joined.remove(i);
                *joined = true;
            }
            items.push(post);
        }
        items.last_mut()
    }

    /// The speaker's reply as `reply` finds it, but a split reply's first row: its work and products live there.
    fn head<'a>(&mut self, items: &'a mut Vec<Item>, at: i64) -> Option<&'a mut Item> {
        self.reply(items, at)?;
        let ix = items.iter().rposition(|x| !matches!(x, Item::Message { id: Some(TAIL), .. }))?;
        if ix + 1 < items.len() {
            self.touched = Some(self.touched.map_or(ix, |t| t.min(ix)));
        }
        items.get_mut(ix)
    }

    /// A live run's clock: the turn's work row says how long the run has gone on at `now`, as an event's arrival sets
    /// it. Between events nothing set it, so "Working for 10s" stood still through a long step. The row whose words
    /// changed, if any did.
    pub fn clock(&self, items: &mut [Item], now: i64) -> Option<usize> {
        let start = self.activity_at.filter(|_| self.live)?;
        let took: SharedString = nova_kit::platform::duration(((now - start).max(0) / 1000) as u32).into();
        let ix = items.iter().rposition(|i| matches!(i, Item::Activity { .. } | Item::Message { work: Some(_), .. }))?;
        match &mut items[ix] {
            Item::Activity { duration, .. } | Item::Message { work: Some(Work { duration, .. }), .. } if duration_secs(duration) < duration_secs(&took) => {
                *duration = took;
                Some(ix)
            }
            _ => None,
        }
    }

    /// How long from `now` until a live run's work row shows its next second: one second while no work has begun.
    pub fn next_second(&self, now: i64) -> std::time::Duration {
        nova_kit::motion::until_next_second(self.activity_at.map_or(0, |start| (now - start).max(0) as u64))
    }

    /// The stored row read next was written by run `run` (core `Message::run_id`): its events key on that turn.
    pub fn row(&mut self, run: Option<&str>) {
        self.turn = run.map(|r| r.to_string().into());
    }

    /// The turn this event belongs to. A live builder streams one run: it keys that run the first time it is asked.
    fn turn(&mut self) -> Option<SharedString> {
        if self.live && self.turn.is_none() {
            static LIVE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
            self.turn = Some(format!("live-{}", LIVE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)).into());
        }
        self.turn.clone()
    }

    /// The speaker's work for this turn in a channel's reply, and the words said just before this event, taken out of
    /// the reply they were said in as a thought ([`said_thought`]). A turn's work is where its first step put it: a
    /// question, a sub-thread's row or words said after them never start a second, and a reply said after them that
    /// is left with nothing goes, its words now the work's. A row no run wrote takes the speaker's reply, as before.
    fn reply_work<'a>(&mut self, items: &'a mut Vec<Item>, said: Option<(usize, usize, usize)>, at: i64) -> Option<(&'a mut Work, Option<Step>)> {
        let last = items.len().checked_sub(1);
        let plain = !matches!(items.last(), Some(Item::Message { id: Some(TAIL), .. }));
        let thought = match (last, items.last_mut()) {
            (Some(l), Some(Item::Message { body, .. })) => said_thought(body, said, plain, l),
            _ => None,
        };
        let turn = self.turn();
        let speaker = self.speaker;
        let own = turn.as_ref().and_then(|k| items.iter().rposition(|i| matches!(i, Item::Message { who: Who::Pilot(m), work: Some(Work { turn: Some(t), .. }), .. } if *m == speaker && t == k)));
        let ix = match own {
            Some(ix) => {
                if thought.is_some() && last.is_some_and(|l| l > ix) && items.last().is_some_and(bare_reply) {
                    items.pop();
                }
                if ix + 1 < items.len() {
                    self.touched = Some(self.touched.map_or(ix, |t| t.min(ix)));
                }
                ix
            }
            None => {
                self.head(items, at)?;
                items.iter().rposition(|x| !matches!(x, Item::Message { id: Some(TAIL), .. }))?
            }
        };
        let Some(Item::Message { work, .. }) = items.get_mut(ix) else { return None };
        Some((work.get_or_insert_with(|| Work { duration: "".into(), steps: vec![], collapsed: true, turn }), thought))
    }

    /// The next agent rows are `mark`'s, in a message of their own (a group chat's next Pilot).
    pub fn speak_as(&mut self, mark: Mark) {
        if self.speaker == mark {
            return;
        }
        self.speaker = mark;
        self.open_text = false;
        self.activity_at = None;
    }

    /// An agent joined the thread: no row of its own; the header's member cluster shows it, and its
    /// first post's first line says it joined.
    pub fn joined(&mut self, mark: Mark) {
        self.open_text = false;
        self.activity_at = None;
        if !self.joined.contains(&mark) {
            self.joined.push(mark);
        }
    }

    /// The person spoke: a bubble in a one-on-one DM, a message in a channel or a group.
    pub fn person(&mut self, items: &mut Vec<Item>, text: &str, at: i64) {
        self.react = Default::default();
        self.speaker = self.base;
        self.open_text = false;
        self.activity_at = None;
        items.push(if self.dm { Item::bubble_with(text, &self.names) } else { Item::message(Who::me(), &time_label(at), spans_with(text, &self.names)) });
    }

    /// A handoff row. In a Pilot's own chat the words it handed on with are the row's task: the line that said them
    /// goes, so the handoff reads once.
    pub fn handoff(&mut self, items: &mut Vec<Item>, row: Item) {
        if let (true, Item::Handoff { from, task, .. }, Some(Item::PilotLine { mark, text, .. })) = (self.dm, &row, items.last()) {
            if mark == from && says_task(text, task) {
                items.pop();
                self.open_text = false;
            }
        }
        items.push(row);
    }

    /// An Auto turn's own prompt (autonomy-2): never a person's line, one quiet row "Continuing (n of 5)".
    pub fn continuing(&mut self, items: &mut Vec<Item>, n: u32) {
        self.speaker = self.base;
        self.open_text = false;
        self.activity_at = None;
        items.push(Item::System(continuing_label(n).into()));
    }

    fn agent_text(&mut self, items: &mut Vec<Item>, delta: &str, at: i64) {
        // A Pilot that reacts instead of answering (core `reaction_of`): its emoji goes on the person's line once the
        // turn is stored, never as a post of its own.
        if !self.open_text && nova_data::sequence_core::groupchat::reaction_of(delta).is_some() {
            return;
        }
        if self.open_text {
            match items.last_mut() {
                Some(Item::Message { body, who, time, .. }) => {
                    if let Some(super::data::Span::Text(s)) = body.last_mut() {
                        // A long reply's next paragraph starts a row of its own (never inside a code fence, never an
                        // indented line that would read as code alone).
                        let split = self.live && !self.dm && s.len() >= TAIL_SPLIT && s.ends_with("\n\n") && s.matches("```").count() % 2 == 0 && !delta.starts_with(char::is_whitespace);
                        if !split {
                            *s = format!("{s}{delta}").into();
                            return;
                        }
                        let mut tail = Item::message(who.clone(), time, vec![t(delta)]);
                        if let Item::Message { id, .. } = &mut tail {
                            *id = Some(TAIL);
                        }
                        items.push(tail);
                        return;
                    }
                }
                Some(Item::PilotLine { text, .. }) => {
                    *text = format!("{text}{delta}").into();
                    return;
                }
                _ => {}
            }
        }
        // Fresh words start a paragraph (or a line) of their own, so the breaks that led them (a takeover's) go.
        let delta = delta.trim_start_matches(['\n', '\r']);
        if delta.trim().is_empty() {
            return;
        }
        if !self.dm {
            let fresh = !self.open_text;
            let mut said = None;
            if let Some(Item::Message { body, work, .. }) = self.reply(items, at) {
                // The reasoning ends once the reply speaks.
                if let Some(w) = work.as_mut().filter(|_| fresh) {
                    w.steps.iter_mut().filter(|s| s.glyph == "brain").for_each(|s| s.running = false);
                }
                // Words after its work start a new paragraph of the same reply.
                match body.last_mut() {
                    Some(super::data::Span::Text(s)) if fresh => {
                        let kept = s.trim_end().len();
                        *s = format!("{}

{delta}", s.trim_end()).into();
                        said = Some((body.len() - 1, kept));
                    }
                    _ => {
                        body.push(t(delta));
                        said = fresh.then_some((body.len() - 1, 0));
                    }
                }
            }
            if fresh {
                self.said = said.map(|(span, byte)| (items.len() - 1, span, byte));
            }
            self.open_text = true;
            return;
        }
        self.open_text = true;
        items.push(if self.dm { Item::line(self.speaker, delta) } else { Item::message(Who::Pilot(self.speaker), &time_label(at), vec![t(delta)]) });
    }

    fn step(&mut self, items: &mut Vec<Item>, v: &Value, at: i64) {
        // A question must not show three times: as an "Asked ..." row, its card and the live line.
        if v.get("label").and_then(Value::as_str) == Some("Asked")
            && v.get("target").and_then(Value::as_str).is_some_and(|t| asked_in(items, t))
        {
            return;
        }
        // Words the agent said just before this step ("I'll check the run log first").
        let said_before = self.open_text;
        self.open_text = false;
        let said = self.said.take().filter(|_| said_before);
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let tool = (v["kind"] == "tool").then(|| nova_data::serde_json::from_value::<StepTool>(v["tool"].clone()).ok()).flatten();
        // empty is the safe answer: a step no stored row names keeps the driver's own words (connector_step_tests, "Gone").
        let (label, target) = tool.as_ref().and_then(|t| self.connector_words(t, &s("target"))).unwrap_or_else(|| (s("label"), s("target")));
        let text = super::shots::step_words(&s("kind"), &label, &target);
        let meta = match (v.get("added").and_then(Value::as_u64), v.get("removed").and_then(Value::as_u64)) {
            (Some(a), Some(r)) if r > 0 => Some(format!("+{a} -{r}").into()),
            (Some(a), _) => Some(format!("+{a}").into()),
            _ => None,
        };
        let running = self.live && s("status") == "running";
        if s("kind") == "edit" && s("label") == "Edited" && !self.edited(&s("target")) {
            self.edited.push(s("target"));
        }
        // A finished write of a doc, sheet, diagram or CSV is a product (code stays a step row). An edit to a file that
        // was there is a step too (no diff belongs in the chat): the
        // run's +/- is its panel's.
        let made = (s("kind") == "edit" && s("label") == "Wrote" && !matches!(s("status").as_str(), "running" | "failed")).then(|| super::products::file_chip(&s("target"))).flatten();
        if text.trim().is_empty() && made.is_none() {
            return;
        }
        let id = s("id");
        // A computer step always says it drove the computer; its glyph is its action's, the fold row's is the computer's.
        let computer = s("kind") == "computer";
        let call = (computer || !id.is_empty()).then(|| Call { id: id.clone().into(), drove: computer.then_some(Drove::Computer), ..Default::default() });
        let drawn = if computer { super::shots::action_glyph(&text).unwrap_or("monitor") } else { glyph(&s("kind")) };
        let mut step = Step { glyph: drawn, text: text.into(), meta, running, failed: s("status") == "failed", opens: None, call };
        // A search the month's free credits stopped: Nova's own answer (`connectors::limited`) is its result's first line.
        // Only a call of the Web search connector this computer sent stands behind one, never a step that says so.
        if let Some(said) = nova_data::sequence_core::connectors::credits_sentence(&s("detail")).filter(|_| step.failed) {
            if tool.is_some() && self.credits_marked(&id) {
                step.call.get_or_insert_with(Default::default).out_of_credits = Some(said.to_string().into());
            }
        }
        if let Some((drove, shot, said)) = self.pending.take() {
            super::shots::mark(&mut step, drove, shot);
            if let Some(said) = said {
                super::shots::name(&mut step, said);
            }
        }
        match s("status").as_str() {
            "running" if !id.is_empty() => self.open_call = Some(id.clone()),
            _ if self.open_call.as_deref() == Some(id.as_str()) => self.open_call = None,
            _ => {}
        }
        if !self.dm {
            // A channel's reply carries its own work row, folded until someone opens it.
            let start = *self.activity_at.get_or_insert(at);
            if let Some((w, thought)) = self.reply_work(items, said, at) {
                w.steps.extend(thought);
                add_step(&mut w.steps, step, &id);
                w.duration = nova_kit::platform::duration(((at - start).max(0) / 1000) as u32).into();
            }
        } else {
            // Words said before a step are the work's own, a "thought" step inside
            // the folded "Worked for" line, never a bubble of their own; only the words after the last step are the
            // answer's bubble.
            let thought = match items.last() {
                Some(Item::PilotLine { text, question: None, citations, .. }) if said_before && citations.is_empty() => {
                    Some(text.split_whitespace().collect::<Vec<_>>().join(" "))
                }
                _ => None,
            };
            if thought.is_some() {
                items.pop();
            }
            let thought = thought.filter(|w| !w.is_empty()).map(|w| Step { glyph: "brain", text: w.into(), meta: None, running: false, failed: false, opens: None, call: None });
            // Not "Worked for 1s", then "Worked for 18s": a turn's steps go to its one track, whatever came between
            // them. The turn's own track, wherever it stands; a row no run wrote looks back to the person's last words.
            let turn = self.turn();
            let speaker = self.speaker;
            let track = match &turn {
                Some(k) => items.iter().rposition(|x| matches!(x, Item::Activity { turn: Some(t), mark, .. } if t == k && *mark == speaker)),
                None => self
                    .activity_at
                    .and(items.iter().rposition(|x| matches!(x, Item::Bubble { .. } | Item::Message { who: Who::Person { .. }, .. } | Item::Activity { .. })))
                    .filter(|&k| matches!(&items[k], Item::Activity { mark, .. } if *mark == speaker)),
            };
            match track {
                Some(k) => {
                    let start = *self.activity_at.get_or_insert(at);
                    if let Some(Item::Activity { steps, duration, .. }) = items.get_mut(k) {
                        steps.extend(thought);
                        add_step(steps, step, &id);
                        *duration = nova_kit::platform::duration(((at - start).max(0) / 1000) as u32).into();
                    }
                    if k + 1 < items.len() {
                        self.touched = Some(self.touched.map_or(k, |t| t.min(k)));
                    }
                }
                None => {
                    self.activity_at = Some(at);
                    let mut steps: Vec<Step> = thought.into_iter().collect();
                    add_step(&mut steps, step, &id);
                    // A direct thread keeps its work to one quiet line in the bubbles.
                    items.push(Item::Activity { mark: self.speaker, verb: "worked".into(), duration: "".into(), steps, closing: None, collapsed: true, turn });
                }
            }
        }
        if let Some(c) = made {
            self.product(items, c, at);
        }
    }

    /// While it works, its thinking and commands stream; once done, they fold behind the work row: a coding run's
    /// reasoning is a thought row in its work, streaming while the turn is live; the next piece of the same reasoning
    /// joins that row, and a step or the run's end closes it.
    fn thinking(&mut self, items: &mut Vec<Item>, text: &str, at: i64) {
        if text.trim().is_empty() {
            return;
        }
        let said_before = self.open_text;
        self.open_text = false;
        let said = self.said.take().filter(|_| said_before);
        let start = *self.activity_at.get_or_insert(at);
        let live = self.live;
        let Some((w, thought)) = self.reply_work(items, said, at) else { return };
        match w.steps.last_mut() {
            Some(st) if thought.is_none() && st.glyph == "brain" && st.running => st.text = format!("{}{text}", st.text).into(),
            _ => {
                super::view::finish_steps(&mut w.steps);
                w.steps.extend(thought);
                w.steps.push(Step { glyph: "brain", text: text.trim_start().to_string().into(), meta: None, running: live, failed: false, opens: None, call: None });
            }
        }
        w.duration = nova_kit::platform::duration(((at - start).max(0) / 1000) as u32).into();
    }

    /// The Pilot a report names (`pilot`, CORE-API "Delegation"): its mark among the Pilots a person can call, else one
    /// drawn for it. `None` when no other Pilot did the work.
    fn reporter(&self, v: &Value) -> Option<Mark> {
        let p = v.get("pilot")?;
        let name = p.get("name")?.as_str().filter(|n| !n.is_empty())?;
        let id = p.get("id").and_then(Value::as_str).unwrap_or(name);
        let known = self.names.iter().find(|(n, _)| n.as_ref() == name).and_then(|(_, m)| *m);
        Some(known.unwrap_or_else(|| nova_kit::icons::pilot(id, name, nova_kit::marks::MarkSpec::from_seed(crate::real::seed(id)))))
    }

    /// A computer-use or browser result (the `screen` and `browser` widgets): the row of the call under way carries
    /// what it drove and its screenshot. The harness never learns the provider's id for the call, so the shot goes to
    /// the call whose step is open, or to the next step when none is.
    fn shot(&mut self, items: &mut [Item], v: &Value) {
        let kind = v.get("kind").and_then(Value::as_str).unwrap_or_default();
        let drove = if kind == "screen" { Drove::Computer } else { Drove::Browser };
        let shot = super::shots::from_widget(kind, v.get("data").unwrap_or(&Value::Null));
        // A browser click on a ref names what it clicked; a click at a point names nothing.
        let said = (kind == "browser" && v.pointer("/data/action").and_then(Value::as_str) == Some("click"))
            .then(|| v.pointer("/data/label").and_then(Value::as_str).map(str::trim).filter(|l| !l.is_empty()))
            .flatten()
            .map(super::shots::clicked);
        let n = items.len();
        let found = self.open_call.as_deref().and_then(|id| {
            items.iter_mut().enumerate().rev().take(SHOT_REACH).find_map(|(k, i)| {
                let steps = match i {
                    Item::Activity { steps, .. } | Item::Message { work: Some(Work { steps, .. }), .. } => steps,
                    _ => return None,
                };
                let row = steps.iter_mut().rfind(|s| s.call.as_ref().is_some_and(|c| c.id == id))?;
                super::shots::mark(row, drove, shot.clone());
                if let Some(said) = said.clone() {
                    super::shots::name(row, said);
                }
                Some(k)
            })
        });
        match found {
            Some(k) if k + 1 < n => self.touched = Some(self.touched.map_or(k, |t| t.min(k))),
            Some(_) => {}
            None => self.pending = Some((drove, shot, said)),
        }
    }

    /// The last agent message, for an error or a limit to sit on.
    fn last_reply(items: &mut [Item]) -> Option<&mut Item> {
        items.iter_mut().rev().find(|i| matches!(i, Item::Message { who: Who::Pilot(_), .. } | Item::PilotLine { .. }))
    }

    /// One stored or live agent event.
    pub fn event(&mut self, items: &mut Vec<Item>, v: &Value, at: i64) {
        let ty = v.get("type").and_then(Value::as_str).unwrap_or_default();
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        if ty != "text" {
            self.echo = (String::new(), 0);
            // Text a marker may have been starting in is plain after all once something else arrives.
            let held = self.react.finish();
            if !held.is_empty() {
                self.agent_text(items, &held, at);
            }
        }
        match ty {
            "text" => {
                let delta = s("delta");
                if !self.live && at < CODEX_ECHO_BEFORE && self.echo.1 >= 2 && delta == self.echo.0 {
                    self.echo = (String::new(), 0);
                    return;
                }
                self.echo.0.push_str(&delta);
                self.echo.1 += 1;
                let (shown, _) = self.react.push(&delta);
                if !shown.is_empty() {
                    self.agent_text(items, &shown, at);
                }
            }
            "step" => self.step(items, v, at),
            // The turn moved to another agent: its words start a paragraph (a line in a Pilot's chat) of their own,
            // never glued onto the half sentence said before the move.
            "failover" | "provider_switch" => self.open_text = false,
            "thinking" if self.thinks && !self.dm => self.thinking(items, &s("text"), at),
            "who" => self.speaker = agent_mark(&s("agent")),
            // A walk-away run's plan or result card (`seq_shell::leave`): its words, then its pills. Other reports
            // are not drawn here.
            "report" => {
                if let Some((text, question)) = super::leave::card(v) {
                    self.open_text = false;
                    items.push(Item::PilotLine { mark: self.speaker, text: text.into(), citations: vec![], question, id: None, reactions: vec![] });
                } else if let Some(mark) = self.reporter(v) {
                    // Another Pilot's report speaks as that Pilot, nested under the one that asked;
                    // its first paragraph shows and the rest folds (`items::report_summary`).
                    self.open_text = false;
                    // "Message from" that Pilot; its face opens the two Pilots' talk. In a Pilot's DM the line is the
                    // whole record (the other Pilot's words live in the talk); elsewhere the answer
                    // still posts under it.
                    items.push(Item::Relay { by: self.speaker, out: false, pilots: vec![(mark, v["thread_id"].as_i64())] });
                    if !self.dm {
                        items.push(Item::message(Who::Pilot(mark), &time_label(at), spans_with(&s("text"), &self.names)));
                    }
                }
            }
            // A stored card (setup's steps, T44): the kit's question card with its pills; its tag says whose it is.
            "question" => {
                self.open_text = false;
                let options = v["options"].as_array().map(|o| o.iter().enumerate().filter_map(|(i, x)| Some((x.as_str()?.to_string().into(), i == 0))).collect()).unwrap_or_default();
                let q = Question { title: s("title").into(), options, other: s("tag").into(), detail: "".into(), picked: None };
                items.push(Item::PilotLine { mark: self.speaker, text: "".into(), citations: vec![], question: Some(q), id: None, reactions: vec![] });
            }
            // Bring my setup (T85): the summary card's rows, then its line; a failure is the kit's error card, one line
            // and a Retry pill (the question card with one choice).
            "bring" => {
                self.open_text = false;
                let mut rows: Vec<(SharedString, SharedString)> = v["rows"]
                    .as_array()
                    .map(|r| r.iter().filter_map(|x| Some((x[0].as_str()?.to_string().into(), x[1].as_str()?.to_string().into()))).collect())
                    .unwrap_or_default();
                rows.push(("Summary".into(), s("line").into()));
                items.push(Item::Status(rows));
            }
            "bring_error" => {
                self.open_text = false;
                let q = Question { title: s("title").into(), options: vec![("Retry".into(), true)], other: s("tag").into(), detail: "".into(), picked: None };
                items.push(Item::PilotLine { mark: self.speaker, text: s("line").into(), citations: vec![], question: Some(q), id: None, reactions: vec![] });
            }
            "artifact" => self.artifact(items, &s("key"), &s("title"), &s("path"), &s("kind"), at),
            "context_handoff" | "model_change" => {
                self.open_text = false;
                items.extend(super::switch::of_row(v).map(Item::Switch));
            }
            "context_handoff_state" => super::switch::settle(items, v),
            "context_handoff_again" => super::switch::again(items, v),
            "error" => {
                self.open_text = false;
                // One hierarchy node per failure (462): the plain reason on its header, each retry a
                // child under it, the raw detail last - a second error on the same reply nests as an
                // attempt rather than a ghost message of its own.
                // One notice says it, never a "Failed" caption over it, and a reply
                // whose words only repeat the error's raw detail ("Not logged in, please run /login") is that notice.
                // A lost sign-in says so plainly and offers Sign in; the provider's words stay folded.
                let sign_in = nova_data::seq_shell::turn::signed_out("", &s("message"));
                let text = sign_in.as_deref().map_or_else(|| limit_line(&s("message")).unwrap_or_else(|| error_line(&s("message"))), nova_data::seq_shell::turn::signed_out_line);
                let info = ErrorInfo { text: text.into(), detail: s("message").into(), attempts: vec![], sign_in: sign_in.map(Into::into) };
                match Self::last_reply(items) {
                    Some(Item::Message { error: e @ None, body, .. }) => {
                        let said: String = body.iter().map(|x| match x { super::data::Span::Text(t) => t.to_string(), super::data::Span::Mention { name, .. } => format!("@{name}") }).collect();
                        if !said.trim().is_empty() && s("message").lines().any(|l| l.trim() == said.trim()) {
                            body.clear();
                        }
                        *e = Some(info)
                    }
                    Some(Item::Message { error: Some(e), .. }) => e.attempts.push(Step { glyph: "refresh", text: error_line(&s("message")).into(), meta: None, running: false, failed: true, opens: None, call: None }),
                    _ => items.push(Item::Message {
                        who: Who::Pilot(self.speaker),
                        time: time_label(at),
                        body: vec![],
                        chip: None,
                        brain: None,
                        replies: None,
                        error: Some(info),
                        rate_limit: None,
                        work: None,
                        products: vec![],
                        joined: false,
                        id: None,
                        reactions: vec![],
                        quote: None,
                    }),
                }
            }
            "paused" => {
                let resume = v.get("resume_at").and_then(Value::as_i64).unwrap_or_default() * 1000;
                let limit = RateLimit {
                    title: format!("{} hit its usage limit", self.speaker.name()).into(),
                    body: format!("Resets at {}.", time_label(resume)).into(),
                    resume: "Resume when it resets".into(),
                    switch_to: s("switch_to").into(),
                };
                items.push(Item::Message {
                    who: Who::Pilot(self.speaker),
                    time: time_label(at),
                    body: vec![],
                    chip: None,
                    brain: None,
                    replies: None,
                    error: None,
                    rate_limit: Some(limit),
                    work: None,
                    products: vec![],
                    joined: false,
                    id: None,
                    reactions: vec![],
                    quote: None,
                });
            }
            "widget" if s("kind") == nova_data::sequence_core::denied::KIND => {
                self.open_text = false;
                let d = |k: &str| v.pointer(&format!("/data/{k}")).and_then(Value::as_str).unwrap_or_default().to_string();
                // 1140: the page comes from what was denied, never from the event's own `link` (any agent or peer can send one);
                // a tool-grant card's from its connector id and scope only (#1051 slice 2b).
                let link = nova_data::sequence_core::denied::link_of_card(v.get("data").unwrap_or(&Value::Null));
                items.push(Item::Denied { what: d("what").into(), why: d("why").into(), link: link.into() });
            }
            "widget" if s("kind") == nova_data::sequence_core::connectors::CONNECT_KIND => {
                self.open_text = false;
                let d = |k: &str| v.pointer(&format!("/data/{k}")).and_then(Value::as_str).unwrap_or_default().to_string();
                // 1140: the card carries no link (a forged one would open nowhere the app did not choose); its Connect
                // asks connector `id`'s own row to sign in, and an `id` that is not a row fails closed there.
                items.push(Item::Connect { connector: d("connector").into(), name: d("name").into() });
            }
            "widget" if s("kind") == "setting" || s("kind") == super::items::FIRST_RUN_CARD || crate::pages::surfaces::doc::CHAT_CARDS.contains(&s("kind").as_str()) => {
                self.open_text = false;
                items.push(Item::Card { kind: s("kind").into(), data: std::sync::Arc::new(v.get("data").cloned().unwrap_or(Value::Null)) });
            }
            "widget" if matches!(s("kind").as_str(), "screen" | "browser") => self.shot(items, v),
            "approval" if self.live => {
                self.open_text = false;
                // A vendor CLI's own question is our question or form, not a yes or no on a tool (slice 5a).
                if let Some(asks) = vendor_ask(self.speaker, &s("tool"), v.get("input"), &s("id")) {
                    items.extend(asks);
                    return drop_asked_steps(items);
                }
                let q = Question {
                    title: s("label").into(),
                    options: vec![("Allow".into(), true), ("Always allow".into(), false), ("Deny".into(), false)],
                    other: s("id").into(),
                    detail: super::data::approval_detail(&s("tool"), v.get("input")).into(),
                    picked: None,
                };
                items.push(Item::PilotLine { mark: self.speaker, text: "".into(), citations: vec![], question: Some(q), id: None, reactions: vec![] });
            }
            "done" | "exit" => {
                self.open_text = false;
                // The turn's work took from its first step to here, never a bare "Worked".
                if let Some(start) = self.activity_at.take() {
                    let took: SharedString = nova_kit::platform::duration((((at - start).max(0) + 999) / 1000).max(1) as u32).into();
                    match items.iter_mut().rev().find(|i| matches!(i, Item::Activity { .. } | Item::Message { work: Some(_), .. })) {
                        Some(Item::Activity { duration, .. } | Item::Message { work: Some(Work { duration, .. }), .. }) if duration_secs(duration) < duration_secs(&took) => *duration = took,
                        _ => {}
                    }
                }
                for i in items.iter_mut() {
                    match i {
                        Item::Activity { steps, .. } | Item::Message { work: Some(Work { steps, .. }), .. } => super::view::finish_steps(steps),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

/// As T3 Code: the words a reply said just before a step (`said`: its row, span and byte) are the work's own, a
/// thought in "Worked for", so the folded reply shows only its answer.
fn said_thought(body: &mut Vec<super::data::Span>, said: Option<(usize, usize, usize)>, plain: bool, last: usize) -> Option<Step> {
    said.filter(|(row, _, _)| plain && *row == last).and_then(|(_, span, byte)| {
        let super::data::Span::Text(s) = body.get_mut(span)? else { return None };
        let words = s.get(byte..)?.split_whitespace().collect::<Vec<_>>().join(" ");
        *s = s[..byte].trim_end().to_string().into();
        if s.is_empty() && span + 1 == body.len() {
            body.pop();
        }
        (!words.is_empty()).then(|| Step { glyph: "brain", text: words.into(), meta: None, running: false, failed: false, opens: None, call: None })
    })
}

/// A step joins a reply's work: the calls before it stop running, and a call's update (its result, a failure said in
/// its words) replaces the row its id names, whatever the words. A call never seen before is a row of its own, even in
/// the words of another: a call made again is one row with its count only as it is drawn (`items::work_steps`).
fn add_step(steps: &mut Vec<Step>, step: Step, id: &str) {
    for st in steps.iter_mut() {
        st.running = false;
    }
    match steps.iter().rposition(|x| !id.is_empty() && x.call.as_ref().is_some_and(|c| c.id == id)) {
        Some(i) => {
            let old = std::mem::replace(&mut steps[i], step);
            super::shots::keep(&mut steps[i], old);
        }
        // A step with no id (an older store's), or Nova's own row for an act the agent named in its words: one row.
        None => absorb_step(steps, step),
    }
}

/// A reply with nothing left in it: no words, work, products, card or reactions.
fn bare_reply(i: &Item) -> bool {
    matches!(i, Item::Message { who: Who::Pilot(_), body, chip: None, brain: None, replies: None, error: None, rate_limit: None, work: None, products, joined: false, reactions, quote: None, .. } if body.is_empty() && products.is_empty() && reactions.is_empty())
}

/// The run receipt as one line: "your run; 3 tool calls; Read 2, Write 1; asked 2 ..." (whose run it was, tool calls,
/// scopes, approvals, provider switches, files; a part holds commas of its own, so the parts are set off by semicolons).
/// A part with nothing in it is left out; a run of the person's own that did nothing has no line, a friend's always has.
pub fn receipt_line(r: &nova_data::sequence_core::receipt::Receipt) -> Option<String> {
    use nova_data::sequence_core::approval::Whose;
    let plural = |n: u64, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let mut parts = Vec::new();
    let calls: u64 = r.tool_calls.values().sum();
    if calls > 0 {
        parts.push(plural(calls, "tool call", "tool calls"));
    }
    let scopes: Vec<String> = [("Read", r.scopes.read), ("Draft", r.scopes.draft), ("Write", r.scopes.write), ("Send", r.scopes.send)]
        .into_iter()
        .filter(|(_, n)| *n > 0)
        .map(|(w, n)| format!("{w} {n}"))
        .collect();
    if !scopes.is_empty() {
        parts.push(scopes.join(", "));
    }
    let asked: Vec<String> = [("asked", r.asks), ("allowed", r.allowed), ("denied", r.denied)].into_iter().filter(|(_, n)| *n > 0).map(|(w, n)| format!("{w} {n}")).collect();
    if !asked.is_empty() {
        parts.push(asked.join(", "));
    }
    if r.provider_switches > 0 {
        parts.push(plural(r.provider_switches, "provider switch", "provider switches"));
    }
    if !r.files_written.is_empty() {
        parts.push(plural(r.files_written.len() as u64, "file", "files"));
    }
    if parts.is_empty() && r.whose != Some(Whose::Friend) {
        return None;
    }
    if let Some(w) = r.whose {
        parts.insert(0, w.words().to_string());
    }
    Some(parts.join("; "))
}

/// The thread's receipt as a footer item: none when its log is unavailable or the run did nothing.
pub fn receipt_item(api: &Api, thread_id: i64) -> Option<Item> {
    api.run_receipt(thread_id).ok().as_ref().and_then(receipt_line).map(|t| Item::Receipt(t.into()))
}

/// Who wrote each agent message of a thread's chat: its mark, and a plain agent's program for its logo.
/// A plain read on the UI's read-only connection (ticket 1055), so a page reload does not wait behind the writer.
/// The guard is dropped before `f`'s value returns: never call another `ui_read` inside `f`.
pub(super) fn ui_read<T: Default>(api: &Api, f: impl FnOnce(&nova_data::sequence_core::Store) -> T) -> T {
    api.ui_store().lock().map(|s| f(&s)).unwrap_or_default()
}

/// The words after a replies row's count: how its side threads stand, in the session words the
/// tray uses (`nova_shell::SessionStatus::word`), and "Finished" for a clean end. One still at work or waiting for
/// the person leads, then a failure, then a stop; `ago` is when the last of them spoke. A thread that has not run
/// keeps "Last reply 2m ago".
pub(super) fn replies_state(states: &[String], ago: Option<String>) -> String {
    use nova_shell::SessionStatus as S;
    let has = |w: &[&str]| states.iter().any(|s| w.contains(&s.as_str()));
    let word = if has(&["waiting"]) {
        return S::NeedsYou.word().into();
    } else if has(&["queued", "running"]) {
        return S::Working.word().into();
    } else if has(&["failed"]) {
        S::Failed.word()
    } else if has(&["stopped"]) {
        S::Stopped.word()
    } else if has(&["done"]) {
        "Finished"
    } else {
        "Last reply"
    };
    match ago {
        Some(ago) if word == "Last reply" => format!("{word} {ago}"),
        Some(ago) => format!("{word} {}", ago.to_lowercase()),
        None if word == "Last reply" => String::new(),
        None => word.into(),
    }
}

fn group_authors(api: &Api, id: i64, said: &[(i64, String)]) -> HashMap<i64, (Mark, Option<SharedString>)> {
    if said.is_empty() {
        return HashMap::new();
    }
    let mates = ui_read(api, |s| s.teammates().unwrap_or_default());
    // A handoff's thread speaks with its channel's members.
    let members = chat_of(api, ui_read(api, |s| s.handoff_thread(id).ok().flatten()).map_or(id, |h| h.parent_id));
    said.iter()
        .filter_map(|(msg, author)| {
            if let Some(t) = member_teammate(author).and_then(|mate| mates.iter().find(|t| t.id == mate)) {
                return Some((*msg, (mark_of(t), None)));
            }
            let agent = members.iter().find(|m| m.id == *author && m.kind == MemberKind::Agent)?.agent.clone()?;
            Some((*msg, (agent_mark(&agent), Some(agent.into()))))
        })
        .collect()
}

/// The marks of the agents in the chat thread `id` backs, by member id.
pub fn member_marks(api: &Api, id: i64) -> Vec<(String, Mark)> {
    let agents = ui_read(api, |s| s.chat_agents(&nova_data::sequence_core::groupchat::chat_id_of(id), id).unwrap_or_default());
    agents.iter().map(|(m, t)| (m.id.clone(), member_mark(m, t))).collect()
}

/// The mark of the Pilot behind member `member`, in no chat: a handoff a Pilot keeps in its own chat names its peer so.
fn teammate_mark(api: &Api, member: &str) -> Option<Mark> {
    let mate = member_teammate(member)?;
    ui_read(api, |s| s.teammates().unwrap_or_default()).iter().find(|t| t.id == mate).map(mark_of)
}

/// The members of the chat thread `id` backs (none for a thread from before chats).
pub fn chat_of(api: &Api, id: i64) -> Vec<ChatMember> {
    ui_read(api, |s| s.chat_members(&chat_id(id)).unwrap_or_default())
}

pub fn chat_id(id: i64) -> String {
    nova_data::sequence_core::groupchat::chat_id_of(id)
}

/// The one line a turn shows when the app's tools program (`seqd`, which serves an agent Sequence's workspace and memory
/// tools) is not where the run engine starts it (a build with no seqd.exe beside it left the Pilot saying it could not see
/// Sequence's tools and could not set things up). None when it is there.
pub fn tools_missing(seqd: &std::path::Path) -> Option<SharedString> {
    if seqd.is_file() {
        return None;
    }
    let name = seqd.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "seqd".into());
    Some(format!("Pilots can't use Sequence's tools: {name} is missing next to the app.").into())
}

/// [`tools_missing`] for the run engine on `api`.
pub fn tools_missing_on(api: &Api) -> Option<SharedString> {
    tools_missing(&api.live.get()?.seqd)
}


/// A thread's stored messages as items.
/// "Today 10:20", "Yesterday 9:02", "Nov 3 10:20": a direct thread's day divider for a message at `ms`.
pub fn day_label(ms: i64, now: i64) -> SharedString {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (Some((y, mo, d, h, mi)), Some(today)) = (nova_data::local_time(ms), nova_data::local_time(now)) else { return "".into() };
    let yesterday = nova_data::local_time(now - 86_400_000);
    let clock = nova_kit::platform::clock(h, mi);
    let day = if (y, mo, d) == (today.0, today.1, today.2) {
        "Today".to_string()
    } else if yesterday.is_some_and(|x| (y, mo, d) == (x.0, x.1, x.2)) {
        "Yesterday".to_string()
    } else {
        format!("{} {d}", MONTHS[(mo as usize).clamp(1, 12) - 1])
    };
    format!("{day} {clock}").into()
}

/// A direct thread's day for `ms` (year, month, day).
fn day_of(ms: i64) -> Option<(i16, i8, i8)> {
    nova_data::local_time(ms).map(|(y, m, d, ..)| (y, m, d))
}

/// Thread `id` as chat items. A direct thread reads as Grok Bot's DM: a day divider where the day changes before the
/// person speaks, and "Seen" under the last bubble; reading it marks it seen.
pub fn items_of(api: &Api, id: i64, dm: bool, base: Mark) -> Vec<Item> {
    items_drawn(api, id, dm, base, None).map(|x| x.0).unwrap_or_default()
}

/// What a thread view drew from the store (1056): its last row's id and time, how many items it drew and how many of
/// them trail its rows (products after the last row, "Seen", the footer, open questions). A turn's end reads only the
/// rows after `last_id` and draws them in place of the items from `len - tail` on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drawn {
    pub last_id: i64,
    pub last_at: i64,
    pub len: usize,
    pub tail: usize,
    /// A drawn row can still change with no row of its own (1198): a Thinking row (a spawned member's Working dot,
    /// read from its sub-thread's status), or a reply's text that a later fold (core `coalesce_reply`) moves into a
    /// newer row. The next read then draws the whole thread and keeps no item, so no kept item is ever a Thinking row.
    pub live: bool,
    /// Rows the read took from the store, counted where it read them (1056's test hook).
    pub read: usize,
    /// The oldest drawn row's id when older rows wait before it (1057): the cursor of the page before.
    pub older: Option<i64>,
    /// Author and product rows the read took from the store (A2's test hook).
    pub side: usize,
}

/// The rows a thread draws at once (1057): past them the newest page is drawn under [`OLDER`], never cut silently. A
/// long chat opens on this page and reads earlier ones as the reader goes up (A2).
pub const PAGE: i64 = 150;
/// The rows one "Load earlier" reads, by the pill or by scrolling near the top (A2).
pub const EARLIER: i64 = 200;
/// The pill over a thread's drawn rows when older rows wait before them: a click draws the page before (1057).
pub const OLDER: &str = "Load earlier";

/// A page of a thread's rows, oldest first (1057): the newest `page`, or with `before` the `page` rows just before that
/// id, and the id of its oldest row when older rows wait before it. Pages joined by that cursor have no gap or duplicate.
pub fn thread_page(api: &Api, id: i64, before: Option<i64>, page: i64) -> Result<(Vec<nova_data::sequence_core::store::Message>, Option<i64>), String> {
    let mut rows = api.thread_messages(id, Some(page + 1), before).map_err(|e| e.to_string())?;
    let more = rows.len() as i64 > page;
    if more {
        rows.remove(0);
    }
    let older = rows.first().map(|m| m.id).filter(|_| more);
    Ok((rows, older))
}

/// Every row of thread `id` from row `from` on, and `from` when older rows wait before it: the range "Load earlier"
/// widened (1057).
fn rows_from(api: &Api, id: i64, from: i64) -> Result<(Vec<nova_data::sequence_core::store::Message>, Option<i64>), String> {
    let rows = ui_read(api, |s| Some(s.messages(id, from - 1, i64::MAX).map_err(|e| e.to_string()))).ok_or("the store is busy")??;
    let more = !thread_page(api, id, Some(from), 1)?.0.is_empty();
    Ok((rows, more.then_some(from)))
}

/// The first row of the page before the drawn range, which starts at `from` (the newest `page` when `None`): the
/// range's new start after "Load earlier". `None` when nothing older waits.
pub fn earlier(api: &Api, id: i64, from: Option<i64>, page: i64) -> Option<i64> {
    let start = match from {
        Some(f) => f,
        None => thread_page(api, id, None, page).ok()?.1?,
    };
    thread_page(api, id, Some(start), page).ok()?.0.first().map(|m| m.id)
}

impl Drawn {
    /// The items a read after the cursor keeps: the ones its rows made, none when one of them is live.
    pub fn kept(&self) -> usize {
        if self.live {
            0
        } else {
            self.len - self.tail
        }
    }
}

/// A turn's new rows drawn onto `items`, which `drawn` describes: the items its rows made stay, the rest are drawn
/// again from the store. Returns what is now drawn.
pub fn append_drawn(items: &mut Vec<Item>, drawn: Drawn, (more, now): (Vec<Item>, Drawn)) -> Drawn {
    items.truncate(drawn.kept().min(items.len()));
    items.extend(more);
    fold_work(items);
    fold_files(items);
    Drawn { len: items.len(), ..now }
}

/// [`items_of`] with what it drew; with `after`, only the rows after `after.last_id` (a turn's end, 1056). `None` when
/// those rows change older ones (a reaction, a reply, a card's answer, an Auto continue's count): read it all again.
pub fn items_drawn(api: &Api, id: i64, dm: bool, base: Mark, after: Option<Drawn>) -> Option<(Vec<Item>, Drawn)> {
    items_range(api, id, dm, base, after, None, PAGE)
}

/// [`items_drawn`] of the range a view loaded: with `from` every row from that id on, else the newest `page` (1057).
pub fn items_range(api: &Api, id: i64, dm: bool, base: Mark, after: Option<Drawn>, from: Option<i64>, page: i64) -> Option<(Vec<Item>, Drawn)> {
    items_in(api, id, dm, base, after, from, page, None)
}

/// Rows a read is given instead of reading them (A2): the earlier page and the drawn rows it is drawn with, or one
/// row a reply quotes.
struct Given {
    rows: Vec<nova_data::sequence_core::store::Message>,
    older: Option<i64>,
    /// The top of a range: only the items its rows make, no tail under them.
    top: bool,
    /// A reply quoting a row these rows do not hold reads that row (never inside such a read itself).
    quotes: bool,
}

/// A stored message the person sent: the turn starts again from it, so no builder state crosses it (A2's seam).
fn sent(m: &nova_data::sequence_core::store::Message) -> bool {
    m.role == "user" && m.kind == "text" && m.body.trim() != nova_data::seq_shell::chat::AUTO_CONTINUE
}

/// The stored row an item was drawn for, when it names one.
fn item_row(i: &Item) -> Option<i64> {
    match i {
        Item::Message { id, .. } | Item::Bubble { id, .. } => *id,
        _ => None,
    }
}

/// "Load earlier" without drawing the loaded range again (A2): the page before row `first` (the oldest drawn) is drawn
/// with the drawn rows up to the first the person sent, and stands in for the items those rows made. With no such row
/// near, it is drawn with every row the cursor `drawn` drew, and stands in for their items; what came after them (a
/// running turn, the tail) stays. A run cut by the page's edge folds once and a Day divider is drawn once. Returns the
/// items that went, the items that came, the new first row and what the read took; `None` when neither fits.
#[allow(clippy::type_complexity, clippy::too_many_arguments)] // one call site, an alias would not be reused
pub fn prepend(api: &Api, id: i64, dm: bool, base: Mark, items: &mut Vec<Item>, first: i64, drawn: Option<Drawn>, to: Option<i64>) -> Option<(usize, usize, i64, Drawn)> {
    let (mut rows, older) = earlier_rows(api, id, first, to)?;
    let start = rows.first()?.id;
    let next = ui_read(api, |s| s.messages(id, first - 1, PAGE).ok())?;
    let seam = next.iter().position(sent).and_then(|k| Some((k, items.iter().position(|i| item_row(i) == Some(next[k].id))? + 1)));
    let (cut, more) = match seam {
        Some((k, cut)) => (cut, next.into_iter().take(k + 1).collect()),
        None => {
            let d = drawn.filter(|d| d.len - d.tail <= items.len())?;
            let all = ui_read(api, |s| s.messages(id, first - 1, i64::MAX).ok())?;
            (d.len - d.tail, all.into_iter().filter(|m| m.id <= d.last_id).collect::<Vec<_>>())
        }
    };
    let last = seam.map(|_| more.last().map(|m: &nova_data::sequence_core::store::Message| m.id));
    rows.extend(more);
    let (mut head, read) = items_in(api, id, dm, base, None, None, 0, Some(Given { rows, older, top: true, quotes: true }))?;
    if last.is_some_and(|l| head.last().and_then(item_row) != l) {
        return None;
    }
    super::items::settle_waits(&mut head);
    let added = head.len();
    items.splice(0..cut, head);
    Some((cut, added, start, read))
}

/// The range from the page before row `first` on, drawn whole in one read (A2): "Load earlier" where no seam fits and
/// nothing runs. Returns its items, what it drew and its first row.
pub fn widen(api: &Api, id: i64, dm: bool, base: Mark, first: i64, to: Option<i64>) -> Option<(Vec<Item>, Drawn, i64)> {
    let (mut rows, older) = earlier_rows(api, id, first, to)?;
    let start = rows.first()?.id;
    rows.extend(ui_read(api, |s| s.messages(id, first - 1, i64::MAX).ok())?);
    let (items, drawn) = items_in(api, id, dm, base, None, None, 0, Some(Given { rows, older, top: false, quotes: true }))?;
    Some((items, drawn, start))
}

/// The rows a load draws before row `first`: the page before it, or with `to` every row from `to` on (a search result,
/// in one read); and the cursor of the rows before them, when there are any.
#[allow(clippy::type_complexity)] // one shape, read twice
fn earlier_rows(api: &Api, id: i64, first: i64, to: Option<i64>) -> Option<(Vec<nova_data::sequence_core::store::Message>, Option<i64>)> {
    let Some(to) = to.filter(|t| *t < first) else {
        return thread_page(api, id, Some(first), EARLIER).ok();
    };
    let rows = ui_read(api, |s| s.messages_between(id, to, first).ok())?;
    let start = rows.first()?.id;
    let more = !thread_page(api, id, Some(start), 1).ok()?.0.is_empty();
    Some((rows, more.then_some(start)))
}

/// The quote of stored row `row`, drawn alone: a reply quotes a row outside the drawn page too (A2).
fn quote_row(api: &Api, id: i64, dm: bool, base: Mark, row: i64) -> Option<super::data::Quote> {
    let m = ui_read(api, |s| s.messages(id, row - 1, 1).ok()).into_iter().flatten().find(|m| m.id == row)?;
    let (items, _) = items_in(api, id, dm, base, None, None, 0, Some(Given { rows: vec![m], older: None, top: true, quotes: false }))?;
    items.iter().filter_map(super::data::Quote::of).find(|q| q.id == Some(row))
}

/// Where a view trims back to its newest page (A2): the item of the first message the person sent among the newest
/// [`PAGE`] rows, what stands over it from then on (the pill, and in a direct thread its Day), and that row's id.
pub fn trim_at(api: &Api, id: i64, dm: bool, items: &[Item]) -> Option<(usize, Vec<Item>, i64)> {
    let (rows, older) = thread_page(api, id, None, PAGE).ok()?;
    older?;
    let r = rows.iter().find(|m| sent(m))?;
    let ix = items.iter().position(|i| item_row(i) == Some(r.id))?;
    let cut = if ix > 0 && matches!(items[ix - 1], Item::Day(_)) { ix - 1 } else { ix };
    let mut head = vec![Item::System(OLDER.into())];
    if dm && cut == ix {
        head.push(Item::Day(day_label(r.created_at, nova_data::now_ms())));
    }
    (cut > head.len()).then_some((cut, head, r.id))
}

/// [`items_range`], or the rows it is `given` (A2).
#[allow(clippy::too_many_arguments)]
fn items_in(api: &Api, id: i64, dm: bool, base: Mark, after: Option<Drawn>, from: Option<i64>, page: i64, given: Option<Given>) -> Option<(Vec<Item>, Drawn)> {
    let (top, quotes, load) = given.as_ref().map_or((false, true, false), |g| (g.top, g.quotes, true));
    // A live row drawn before: the whole thread is read again (1198).
    let after = after.filter(|d| !d.live);
    let mut b = Builder::of_thread(api, id, dm, base);
    let mut items = Vec::new();
    let mut last = after.map_or(0, |d| d.last_at);
    // The turn an Auto continue is: the person's own send is 1.
    let mut auto_n = 1u32;
    let now = nova_data::now_ms();
    let mut day = after.and_then(|d| day_of(d.last_at));
    // A load of earlier rows reads nothing new: it marks nothing seen.
    if dm && !load {
        let _ = api.thread_mark_seen(id, None);
    }
    let (mut messages, cursor) = match (given, after) {
        (Some(g), _) => (g.rows, g.older),
        (None, Some(d)) => (ui_read(api, |s| s.messages(id, d.last_id, i64::MAX).ok())?, d.older),
        // A history that cannot be read says so instead of leaving the page blank (T90).
        (None, None) => from.map_or_else(|| thread_page(api, id, None, page), |f| rows_from(api, id, f)).unwrap_or_else(|e| {
            items.push(Item::Verified { ok: false, text: format!("Could not read this thread: {}", short_error(&e)).into() });
            (Vec::new(), None)
        }),
    };
    // A run of another of the person's computers shown live here: the rows the device sync already brought of it wait
    // for its end, so nothing shows twice (`peers/env.rs`).
    let live = nova_data::peers::env(api).map(|e| e.live_uids(id)).unwrap_or_default();
    if !live.is_empty() {
        let shown: std::collections::HashSet<i64> = ui_read(api, |s| messages.iter().filter(|m| s.message_uid(m.id).ok().flatten().is_some_and(|u| live.contains(&u))).map(|m| m.id).collect());
        messages.retain(|m| !shown.contains(&m.id));
    }
    // The authors of the drawn rows only, never the whole thread's (A2).
    let (lo, hi) = (messages.first().map_or(0, |m| m.id), messages.last().map_or(-1, |m| m.id));
    let said = if lo <= hi { ui_read(api, |s| s.message_authors_in(id, lo, hi).unwrap_or_default()) } else { Vec::new() };
    let authors = group_authors(api, id, &said);
    let mut side = said.len();
    // A chat's people other than the viewer speak under their own names.
    let people: HashMap<i64, ChatMember> = {
        let members = chat_of(api, id);
        said.into_iter()
            .filter_map(|(msg, a)| members.iter().find(|m| m.id == a && m.kind == MemberKind::Person && m.id != "me").map(|m| (msg, m.clone())))
            .collect()
    };
    if after.is_none() && cursor.is_some() {
        items.push(Item::System(OLDER.into()));
    }
    // Products made beside rows still under the pill wait with them. A single-row quote read (`!quotes`) needs none.
    let since = if after.is_none() && cursor.is_some() { messages.first().map_or(last, |m| m.created_at - 1) } else { last };
    // The top of a range draws the products up to its last row; the rows after it draw the rest.
    let until = if top { messages.last().map_or(i64::MAX, |m| m.created_at) } else { i64::MAX };
    let products = if quotes { ui_read(api, |s| s.thread_products_in(id, since, until).unwrap_or_default()) } else { Vec::new() };
    side += products.len();
    let read = messages.len();
    // An edit's artifact is stored before its step row, and a sub-thread's report copies its artifacts up: check only
    // the artifact paths this page draws, never every edited file in the whole thread (A2b).
    if quotes {
        let mut paths: Vec<String> = products.iter().filter(|p| !p.path.is_empty()).map(|p| p.path.clone()).collect();
        for m in &messages {
            if (m.kind == "artifact" || (m.role != "user" && m.body.contains("\"artifact\""))) && !m.body.is_empty() {
                if let Ok(v) = crate::json_from_str::<Value>(&m.body) {
                    if v["type"] == "artifact" {
                        if let Some(p) = v["path"].as_str().filter(|p| !p.is_empty()) {
                            paths.push(p.to_string());
                        }
                    }
                }
            }
        }
        paths.sort();
        paths.dedup();
        if !paths.is_empty() {
            let edited = ui_read(api, |s| s.edited_files_for(id, &paths).unwrap_or_default());
            side += edited.len();
            b.edited.extend(edited);
        }
    }
    let mut products = products.into_iter().peekable();
    // The agent's text last: a reply a later fold can move, with the rows after it, into a newer row's id (1198).
    let open = messages.iter().max_by_key(|m| m.id).is_some_and(|m| m.role == "agent" && m.kind == "text");
    let older =|m: &nova_data::sequence_core::store::Message| {
        matches!(m.kind.as_str(), "reaction" | "reply" | "card_answer") || (m.role == "user" && m.body.trim() == nova_data::seq_shell::chat::AUTO_CONTINUE)
    };
    if after.is_some() && messages.iter().any(older) {
        return None;
    }
    let last_id = messages.iter().map(|m| m.id).max().unwrap_or(after.map_or(0, |d| d.last_id));
    let picks = picks_of(&messages);
    for m in messages {
        if m.kind == "reaction" || m.kind == "reply" || m.kind == "card_answer" {
            // Drawn on the message it names, after the loop; never a row of its own.
            continue;
        }
        while let Some(p) = products.next_if(|p| p.created_at <= m.created_at) {
            b.artifact(&mut items, &p.key, &p.title, &p.path, &p.kind, p.created_at);
        }
        last = m.created_at;
        if dm && (m.role == "user" || day.is_none()) && day_of(m.created_at) != day {
            day = day_of(m.created_at);
            items.push(Item::Day(day_label(m.created_at, now)));
        }
        b.row(m.run_id.as_deref());
        let by = authors.get(&m.id).cloned();
        match &by {
            Some((mark, _)) => b.speak_as(*mark),
            // A Pilot's own chat keeps a peer's answer under the peer: the rows after it are the Pilot's own again.
            None if dm && m.role != "user" => b.speak_as(base),
            None => {}
        }
        if m.kind == "joined" {
            if let Some((mark, _)) = by {
                b.joined(mark);
            }
        } else if TOOL_KINDS.contains(&m.kind.as_str()) {
            tool_row(api, id, &mut b, &mut items, &m, by.map(|x| x.0), &picks);
        } else if let (Some(p), "user") = (people.get(&m.id), m.role.as_str()) {
            items.push(Item::message(Who::Person { name: p.name.clone().into(), initials: initials(&p.name).into(), fill: crate::people::fill(&p.id) }, &time_label(m.created_at), spans_with(&m.body, &b.names)));
        } else if m.role == "user" && m.body.trim() == nova_data::seq_shell::chat::AUTO_CONTINUE {
            auto_n += 1;
            b.continuing(&mut items, auto_n);
        } else if m.role == "user" && m.kind == "widget" {
            if let Ok(v) = crate::json_from_str::<Value>(&m.body) {
                b.event(&mut items, &v, m.created_at);
            }
        } else if m.role == "user" {
            auto_n = 1;
            // A setup card keeps no pick: the person's next message naming one of its options is the answer (688).
            if let Some(Item::PilotLine { question: Some(q), .. }) = items.last_mut() {
                q.picked = q.picked.or(q.options.iter().position(|o| o.0.as_ref() == m.body.trim()).filter(|_| q.other.starts_with(crate::pages::settings::setup::TAG)));
            }
            // A walk-away run's prompt reads as what the person said, not the rules the agent got with it.
            let said = nova_data::seq_shell::leave::shown(&m.body);
            b.person(&mut items, said.as_deref().unwrap_or(&m.body), m.created_at);
        } else if m.kind == "system" {
            // A call that reached nobody said why on this row ("Ada is paused.", "No one here is called @wreb.").
            items.push(Item::System(m.body.clone().into()));
        } else if let Ok(v) = crate::json_from_str::<Value>(&m.body) {
            b.event(&mut items, &v, m.created_at);
        } else if m.kind == "aside" {
            // A /btw answer stays its own row, never part of the reply it was asked during.
            b.speak_as(b.speaker);
            items.push(Item::Aside { mark: b.speaker, question: "".into(), answer: Some(m.body.clone().into()), thread: None });
        } else if m.kind == "text" {
            b.event(&mut items, &nova_data::serde_json::json!({ "type": "text", "delta": m.body }), m.created_at);
        }
        // A post's first stored row is the message its reactions name.
        if let Some(Item::Message { id: at @ None, .. } | Item::Bubble { id: at @ None, .. } | Item::PilotLine { id: at @ None, .. }) = items.last_mut() {
            *at = Some(m.id);
        }
    }
    fold_work(&mut items);
    // The items the rows made: the next read keeps these and draws the rest (`Drawn::tail`) again. What is removed from
    // among them below comes off this count.
    let mut body = items.len();
    // A reply line quotes the message it answers (core `thread_replies_in`, bounded to this page's rows).
    let replies = if quotes && lo <= hi { ui_read(api, |s| s.thread_replies_in(id, lo, hi).unwrap_or_default()) } else { Default::default() };
    side += replies.len();
    if !replies.is_empty() {
        let by_id: HashMap<i64, super::data::Quote> = items
            .iter()
            .filter_map(|i| super::data::Quote::of(i).and_then(|q| q.id.map(|k| (k, q))))
            .collect();
        for item in items.iter_mut() {
            if let Item::Message { id: Some(k), quote, .. } | Item::Bubble { id: Some(k), quote, .. } = item {
                *quote = replies.get(k).and_then(|to| by_id.get(to).cloned().or_else(|| quotes.then(|| quote_row(api, id, dm, base, *to)).flatten()));
            }
        }
    }
    let mut reactions = if quotes && lo <= hi { ui_read(api, |s| s.thread_reactions_in(id, "me", lo, hi).unwrap_or_default()) } else { Default::default() };
    side += reactions.values().map(Vec::len).sum::<usize>();
    if !reactions.is_empty() {
        // A pill marks the agents holding its emoji (ticket 463): the chat's members by id.
        let marks: HashMap<String, Mark> = member_marks(api, id).into_iter().collect();
        for item in items.iter_mut() {
            if let Item::Message { id: Some(k), reactions: on, .. } | Item::Bubble { id: Some(k), reactions: on, .. } | Item::PilotLine { id: Some(k), reactions: on, .. } = item {
                if let Some(list) = reactions.remove(k) {
                    *on = list
                        .into_iter()
                        .map(|r| super::data::Reaction {
                            emoji: r.emoji.into(),
                            count: r.count,
                            mine: r.mine,
                            agents: r.who.iter().filter_map(|w| marks.get(w).copied()).collect(),
                        })
                        .collect();
                }
            }
        }
    }
    for p in products {
        b.artifact(&mut items, &p.key, &p.title, &p.path, &p.kind, p.created_at);
    }
    // A10: a message whose turn started side threads carries the replies card (core `thread_replies_summary`);
    // the card opens the newest of them beside the chat. Skip the per-message lookup when the thread has no children.
    let summaries: HashMap<i64, nova_data::sequence_core::unread::Replies> = if quotes && ui_read(api, |s| s.has_child_threads(id).unwrap_or(true)) {
        let said: Vec<i64> = items.iter().filter_map(|i| match i { Item::Message { id: Some(k), replies: None, .. } => Some(*k), _ => None }).collect();
        if said.is_empty() {
            HashMap::new()
        } else {
            ui_read(api, |s| s.thread_replies_summary(&said).unwrap_or_default()).into_iter().filter(|r| !r.thread_ids.is_empty()).map(|r| (r.message_id, r)).collect()
        }
    } else {
        HashMap::new()
    };
    if !summaries.is_empty() {
        let threads: HashMap<i64, (String, String)> = api.list_threads().unwrap_or_default().into_iter().map(|t| (t.id, (t.title, t.agent))).collect();
        let glyph = |tid: i64| threads.get(&tid).and_then(|(_, a)| nova_kit::catalog::Provider::parse(a)).map(|p| p.icon()).unwrap_or("code");
        for item in items.iter_mut() {
            let Item::Message { id: Some(k), replies: slot @ None, .. } = item else { continue };
            let Some(s) = summaries.get(k) else { continue };
            let open = s.preview.first().map_or_else(|| *s.thread_ids.last().unwrap(), |p| p.thread_id);
            let title = threads.get(&open).map(|(t, _)| t.clone()).unwrap_or_else(|| "Thread".into());
            *slot = Some(Replies {
                count: if s.replies == 1 { "1 reply".into() } else { format!("{} replies", s.replies).into() },
                last: replies_state(&s.thread_ids.iter().filter_map(|id| ui_read(api, |st| nova_data::sequence_core::sessions::state(st, *id))).collect::<Vec<_>>(), s.last_reply_at.map(|at| nova_kit::platform::ago(((now - at).max(0) / 60_000) as u32))).into(),
                title: title.into(),
                entries: s
                    .preview
                    .iter()
                    .map(|p| PreviewEntry {
                        glyph: glyph(p.thread_id),
                        meta: format!("{}, {}", p.who, nova_kit::platform::ago(((now - p.at).max(0) / 60_000) as u32)).into(),
                        text: p.text.clone().into(),
                    })
                    .collect(),
                thread: Some(open),
            });
        }
    }
    // Files join their words after the replies cards are read: a Pilot's line in a DM never carried one, and taking one
    // with its files would draw it as a post, not a bubble.
    fold_files_before(&mut items, &mut body);
    if dm {
        // A reply made for a card that never came (an edited file's, `Builder::artifact`) would draw only its name row.
        let (made, mut k) = (body, 0);
        items.retain(|i| {
            let keep = !bare_reply(i);
            if !keep && k < made {
                body -= 1;
            }
            k += 1;
            keep
        });
    }
    if top {
        items.truncate(body);
        // A plan the person answered closes in the loaded rows as in a full read.
        super::leave::settle(api, &mut items);
        let len = items.len();
        return Some((items, Drawn { last_id, last_at: last, len, tail: 0, live: false, read, older: cursor, side }));
    }
    if dm {
        let mine = match items.last() {
            Some(Item::Bubble { .. }) => Some(true),
            Some(Item::PilotLine { question: None, .. }) => Some(false),
            // A Pilot's words with its files under them (`fold_files`) are a bubble too.
            Some(Item::Message { who: Who::Pilot(_), body, chip: None, brain: None, replies: None, error: None, rate_limit: None, .. }) if !body.is_empty() => Some(false),
            _ => None,
        };
        if let Some(mine) = mine {
            items.push(Item::Seen { mine });
        }
    }
    // The last turn's footer, when its run settled after everything stored (a newer turn has not begun).
    let settled = ui_read(api, |s| s.latest_settle_summary(id).ok().flatten()).filter(|p| p.created_at >= last);
    // No verdict row ("Not verified ...") under a turn; the run's record keeps it.
    if settled.is_some() {
        items.extend(receipt_item(api, id));
    }
    // A question still waiting is held in the hub's memory, not the store: reopening the thread draws its
    // card again, or the run waits with nothing on screen (persona gate ux-02).
    for q in api.approvals_pending().into_iter() {
        let Some(child) = q.thread_id() else { continue };
        let asker = if child == id {
            None
        } else {
            approval_child_in(api, child, id)
        };
        if child != id && asker.is_none() {
            continue;
        }
        if let Some(asks) = vendor_ask(base, q.tool(), Some(q.input()), q.id()) {
            items.extend(asks);
            continue;
        }
        let title = match asker {
            Some(name) => format!("{name}: {}", q.label()),
            None => q.label().to_string(),
        };
        items.push(Item::PilotLine {
            mark: base,
            text: "".into(),
            citations: vec![],
            question: Some(Question { title: title.into(), options: vec![("Allow".into(), true), ("Always allow".into(), false), ("Deny".into(), false)], other: q.id().into(), detail: super::data::approval_detail(q.tool(), Some(q.input())).into(), picked: None }),
            id: None,
            reactions: vec![],
        });
    }
    let live = open || items[..body].iter().any(|i| matches!(i, Item::Thinking { .. }) || i.live_session());
    let drawn = Drawn { last_id, last_at: last, len: items.len(), tail: items.len() - body, live, read, older: cursor, side };
    super::leave::settle(api, &mut items);
    Some((items, drawn))
}

/// The title of the sub-thread whose question `child` carries when it belongs under `parent`: a reopened lead draws
/// the waiting card too, named for the subagent. Cycles and broken chains end the walk.
fn approval_child_in(api: &Api, child: i64, parent: i64) -> Option<String> {
    ui_read(api, |s| {
        let mut at = child;
        let mut title = None;
        for _ in 0..16 {
            let t = s.thread(at).ok().flatten()?;
            if title.is_none() {
                title = Some(t.title.clone());
            }
            match t.parent_id {
                Some(p) if p == parent => return title,
                Some(p) if p != at => at = p,
                _ => return None,
            }
        }
        None
    })
}

/// Whether the talk already holds the question card an "Asked" step names (its target is the question, cut at 80).
fn asked_in(items: &[Item], target: &str) -> bool {
    let t = target.trim_end_matches('\u{2026}').trim();
    !t.is_empty() && items.iter().any(|i| matches!(i, Item::PilotLine { question: Some(q), .. } if q.title.starts_with(t)))
}

/// An "Asked" step that came before its question card goes once the card is in: the card is the question.
fn drop_asked_steps(items: &mut Vec<Item>) {
    let cards: Vec<Item> = items.iter().filter(|i| matches!(i, Item::PilotLine { question: Some(_), .. })).cloned().collect();
    for i in items.iter_mut() {
        if let Item::Activity { steps, .. } = i {
            steps.retain(|s| !s.text.strip_prefix("Asked ").is_some_and(|t| asked_in(&cards, t)));
        }
    }
    items.retain(|i| !matches!(i, Item::Activity { steps, closing: None, .. } if steps.is_empty()));
}

/// A vendor CLI's own question (Claude's `AskUserQuestion`) waiting as approval `id`: our question card, or a form
/// when it asks several things. `None` for any other tool.
fn vendor_ask(mark: Mark, tool: &str, input: Option<&Value>, id: &str) -> Option<Vec<Item>> {
    let fields = nova_data::sequence_core::asks::vendor_fields(tool, input?)?;
    super::data::form_cards(mark, "", &fields, id, None)
}

/// The rows Sequence's own thread tools write (Nova MCP): a call's quiet step, a handoff, a kit card, a member joining.
const TOOL_KINDS: [&str; 5] = ["activity", "handoff", "card", "spawned", "messaged"];

/// The picks stored for `approval_ask` cards: card message id -> the option picked.
fn picks_of(messages: &[nova_data::sequence_core::store::Message]) -> HashMap<i64, String> {
    messages
        .iter()
        .filter(|m| m.kind == "card_answer")
        .filter_map(|m| {
            let v: Value = crate::json_from_str(&m.body).ok()?;
            Some((v["ask"].as_i64()?, v["pick"].as_str()?.to_string()))
        })
        .collect()
}

/// R10o: the thread a hand-off opened, by its title, with its project's tile (its own project, else its lead's).
fn made_of(api: &Api, id: i64) -> Option<super::data::Made> {
    let t = api.store.lock().ok()?.thread(id).ok().flatten()?;
    let path = match t.project.clone().filter(|p| !p.is_empty()) {
        Some(p) => Some(p),
        None => t.parent_id.and_then(|p| api.store.lock().ok()?.thread(p).ok().flatten()).and_then(|l| l.project).filter(|p| !p.is_empty()),
    };
    let rows = api.projects_list().unwrap_or_default();
    Some(super::data::Made { title: t.title.into(), tile: crate::project::thread_tile(path.as_deref(), &rows) })
}

/// Whether a Pilot's line says the task its handoff row carries (core's `ask_line` of it: the mentions and case aside,
/// cut at 120 characters).
fn says_task(line: &str, task: &str) -> bool {
    let plain = |x: &str| -> String {
        let words: Vec<String> = x.split_whitespace().filter(|w| !w.starts_with('@')).map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()).filter(|w| !w.is_empty()).collect();
        words.join(" ")
    };
    let (line, task) = (plain(line), plain(task));
    !task.is_empty() && (line == task || (task.len() >= 100 && line.starts_with(&task)))
}

/// One row a thread tool wrote, as the thread draws it; `by` is its Pilot's mark when the store names one.
fn tool_row(api: &Api, id: i64, b: &mut Builder, items: &mut Vec<Item>, m: &nova_data::sequence_core::store::Message, by: Option<Mark>, picks: &HashMap<i64, String>) {
    let v: Value = crate::json_from_str(&m.body).unwrap_or_default();
    let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    let mark = by.unwrap_or(b.speaker);
    match m.kind.as_str() {
        // A Pilot's call to Sequence's own tools: a step of one quiet work row, never a post; a card is its own record.
        "activity" if s("text") != "posted a card" => {
            let mut step = super::data::mcp_step(&s("text"));
            if step.text.trim().is_empty() {
                return;
            }
            step.opens = v["thread"].as_i64();
            match items.last_mut() {
                Some(Item::Activity { mark: at, verb, steps, .. }) if *at == mark && verb.as_ref() == "used the thread tools" => absorb_step(steps, step),
                _ => items.push(super::data::mcp_activity(mark, &[]).with_step(step)),
            }
        }
        // One quiet row in the channel: who handed what to whom (the work stays in this channel).
        "handoff" => {
            let to = v["to"].as_str().and_then(|to| member_marks(api, id).into_iter().find(|(m, _)| m == to).map(|x| x.1).or_else(|| teammate_mark(api, to)));
            if let (Some(from), Some(to)) = (by, to) {
                let thread = v["thread"].as_i64();
                b.handoff(items, Item::Handoff { from, to, task: s("task").into(), thread, made: thread.and_then(|t| made_of(api, t)) });
            }
        }
        "card" if s("card") == "ticket" => {
            b.open_text = false;
            items.push(Item::Ticket { mark, title: s("title").into(), body: s("body").into(), status: s("status").into(), id: Some(m.id) });
        }
        "card" if s("card") == "form" && super::data::form_cards(mark, "", &v["fields"], &m.id.to_string(), None).is_some() => {
            b.open_text = false;
            let answers = ui_read(api, |st| st.form_answers_of(id, m.id).ok().flatten());
            items.extend(super::data::form_cards(mark, &s("title"), &v["fields"], &m.id.to_string(), answers.as_ref()).unwrap_or_default());
        }
        "card" => {
            b.open_text = false;
            let options: Vec<String> = v["options"].as_array().map(|o| o.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            items.push(super::data::tool_card(mark, &s("card"), &s("title"), &s("body"), &options, v["ask"].as_bool().unwrap_or(false).then_some(m.id), picks.get(&m.id).map(String::as_str), &time_label(m.created_at)));
            if let Some(Item::Message { id: at, .. } | Item::PilotLine { id: at, .. }) = items.last_mut() {
                *at = Some(m.id);
            }
        }
        // A Pilot asking another Pilot (`agent_spawn` of a Pilot, a `thread` message to one): the quiet "Messaged" line,
        // whose face opens the two Pilots' talk.
        "spawned" | "messaged" if member_teammate(&s("pilot")).is_some() => {
            b.open_text = false;
            let pilot = s("pilot");
            let who = member_marks(api, id).into_iter().find(|(m, _)| *m == pilot).map(|x| x.1).or_else(|| teammate_mark(api, &pilot));
            if let Some(who) = who {
                items.push(Item::Relay { by: mark, out: true, pilots: vec![(who, v["thread"].as_i64())] });
            }
        }
        // `agent_spawn`: the session line, in the state its sub-thread is in now (J3).
        "spawned" => {
            b.open_text = false;
            let pilot = s("pilot");
            let who = member_marks(api, id).into_iter().find(|(m, _)| *m == pilot).map_or_else(|| agent_mark(&s("agent")), |x| x.1);
            let child = v["thread"].as_i64();
            let status = child.and_then(|c| ui_read(api, |s| s.thread(c).ok().flatten())).and_then(|t| nova_shell::SessionStatus::from_thread(&t.status, false)).or_else(|| {
                // A run that finished says nothing of its own; its pull request's last read does (`from_thread`'s doc).
                child.and_then(|c| ui_read(api, |s| s.session_pr_state(c).ok().flatten())).and_then(|st| match st.as_str() {
                    "merged" => Some(nova_shell::SessionStatus::Merged),
                    "open" | "draft" => Some(nova_shell::SessionStatus::PrReady),
                    _ => None,
                })
            });
            // Where it runs, as `sequence_core::sessions` reads it: the linked computer its thread is for, else here.
            let on = child.and_then(|c| ui_read(api, |s| s.thread_teammate(c))).and_then(|t| t.device).map(|d| crate::computers::by_key(api, &d.key, &d.name));
            // What its runs used, as the store keeps it for a side thread (`thread_spend`).
            let used = child.and_then(|c| ui_read(api, |s| s.thread_spend(c).ok().flatten())).and_then(|u| super::data::used_words(u.input_tokens, u.output_tokens, u.cost_micro_usd));
            let item = super::data::session_used(super::data::session_on_computer(super::data::spawned_item(mark, who, &s("task"), child, status, None), on), used.map(Into::into));
            items.push(super::data::session_since(item, Some(m.created_at)));
        }
        _ => {}
    }
}

/// The prompts this person typed in thread `id`, oldest first, as the composer's Up recalls them: their own lines
/// only (not a member's, not an auto-continue), a walk-away run's prompt as they wrote it, and a prompt sent twice in
/// a row once.
pub fn own_prompts(api: &Api, id: i64) -> Vec<String> {
    let said = ui_read(api, |s| s.transcript(id, 200).unwrap_or_default());
    let mut out: Vec<String> = Vec::new();
    for m in said.into_iter().filter(|m| m.role == "user" && m.author.is_none()) {
        let body = m.body.trim();
        if body.is_empty() || body == nova_data::seq_shell::chat::AUTO_CONTINUE {
            continue;
        }
        let text = nova_data::seq_shell::leave::shown(body).unwrap_or_else(|| body.to_string());
        if out.last() != Some(&text) {
            out.push(text);
        }
    }
    out
}

/// The rows the thread tools wrote in `(after, upto]`, drawn onto `items` without reading the thread again: what
/// `thread://tools` brings while the thread is open (Nova MCP slice 2). A Pilot's post among them reads as its line.
pub fn tool_rows_after(api: &Api, id: i64, items: &mut Vec<Item>, base: Mark, after: i64, upto: i64) {
    let mut rows = ui_read(api, |s| s.messages(id, after, (upto - after).clamp(1, 500)).unwrap_or_default());
    rows.retain(|m| m.id <= upto);
    let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
        return;
    };
    let raw_said = ui_read(api, |s| s.message_authors_in(id, first.id, last.id).unwrap_or_default());
    let authors = group_authors(api, id, &raw_said);
    // A card's answer comes after it: read card_answer picks only when these rows carry a card (1056, A2b).
    let picks = if rows.iter().any(|m| m.kind == "card") {
        ui_read(api, |s| s.card_picks_after(id, after).unwrap_or_default())
    } else {
        HashMap::new()
    };
    let mut b = Builder::of_thread(api, id, false, base);
    // A shared thread's member writes under their own name (share-thread S3), as `items_range` draws them.
    let people: HashMap<String, String> = chat_of(api, id).into_iter().filter(|m| m.kind == MemberKind::Person && m.id != "me").map(|m| (m.id, m.name)).collect();
    let said: HashMap<i64, String> = if people.is_empty() { HashMap::new() } else { raw_said.into_iter().collect() };
    for m in rows {
        b.row(m.run_id.as_deref());
        let by = authors.get(&m.id).map(|x| x.0);
        if let Some(mark) = by {
            b.speak_as(mark);
        }
        if let (Some((key, name)), "user", "text") = (said.get(&m.id).and_then(|a| people.get_key_value(a)), m.role.as_str(), m.kind.as_str()) {
            items.push(Item::message(Who::Person { name: name.clone().into(), initials: initials(name).into(), fill: crate::people::fill(key) }, &time_label(m.created_at), spans_with(&m.body, &b.names)));
            if let Some(Item::Message { id: at, .. }) = items.last_mut() {
                *at = Some(m.id);
            }
        } else if TOOL_KINDS.contains(&m.kind.as_str()) {
            tool_row(api, id, &mut b, items, &m, by, &picks);
        } else if m.kind == "text" && m.role == "assistant" {
            let mark = by.unwrap_or(b.speaker);
            items.push(Item::message(Who::Pilot(mark), &time_label(m.created_at), spans_with(&m.body, &b.names)));
            if let Some(Item::Message { id: at, .. }) = items.last_mut() {
                *at = Some(m.id);
            }
        }
    }
    fold_work(items);
    fold_files(items);
}

/// The thread's open goal (or the plan standing in for it) and its queue, for the tray.
pub fn goal_of(api: &Api, id: i64) -> (Option<Goal>, Option<i64>, Vec<i64>) {
    let queue = api.queue_list(id).unwrap_or_default();
    let g = api.goal_get(id).ok().flatten().filter(|g| matches!(g.state, GoalState::Active | GoalState::Paused));
    let goal = g.as_ref().map(|g| Goal {
        title: g.title.clone().into(),
        steps: g
            .steps
            .iter()
            .map(|s| {
                let owner = s.owner.as_ref();
                let who = owner.and_then(|o| o.pilot.clone().or(o.model.clone()).or(o.member.clone())).unwrap_or_default();
                GoalStep {
                    title: s.text.clone().into(),
                    owner: who.clone().into(),
                    face: step_face(api, &who),
                    state: match s.state {
                        CoreStep::Done => StepState::Done,
                        CoreStep::Running => StepState::Running,
                        _ => StepState::Waiting,
                    },
                }
            })
            .collect(),
        queue: queue.iter().map(|q| q.text.clone().into()).collect(),
        paused: g.state == GoalState::Paused,
    });
    // A message can wait with no goal open (sent while a turn runs): the tray then shows the queue alone.
    let goal = goal.or_else(|| (!queue.is_empty()).then(|| Goal { title: "".into(), steps: vec![], queue: queue.iter().map(|q| q.text.clone().into()).collect(), paused: false }));
    (goal, g.and_then(|g| g.id), queue.iter().map(|q| q.id).collect())
}

/// What the last turn read from memory: (date, note) for the "From your brain" card. Only a note the request's words
/// matched (T51, core `Recalled::read_from_memory`): the chat's own lines and the notes that ride along on every turn
/// are not a card.
pub fn brain_of(api: &Api, id: i64) -> Option<super::data::Brain> {
    let r = api.memory_recalled(id).ok()?.into_iter().find(|r| r.read_from_memory())?;
    let date = nova_data::local_time(r.item.updated_at).map(|(_, mo, d, _, _)| format!("{} {d}", MONTHS[(mo as usize).clamp(1, 12) - 1])).unwrap_or_default();
    Some(super::data::Brain { date: date.into(), quote: r.item.body.lines().next().unwrap_or_default().trim_start_matches(['-', ' ']).chars().take(140).collect::<String>().into(), open: false })
}

/// The turn's card on its answer only (T51): the last agent post after the person's last line, once, never on an
/// earlier reply and never while the turn streams (no answer yet: no card). Any other card goes.
pub fn attach_brain(items: &mut [Item], brain: Option<super::data::Brain>) {
    for i in items.iter_mut() {
        if let Item::Message { brain: b, .. } = i {
            *b = None;
        }
    }
    let Some(brain) = brain else { return };
    let asked = items.iter().rposition(|i| matches!(i, Item::Bubble { .. } | Item::Message { who: Who::Person { .. }, .. })).map_or(0, |p| p + 1);
    if items[asked..].iter().any(|i| matches!(i, Item::Thinking { .. }) || i.live_session()) {
        return;
    }
    if let Some(Item::Message { brain: b, .. }) = items[asked..].iter_mut().rev().find(|i| matches!(i, Item::Message { who: Who::Pilot(_), .. })) {
        *b = Some(brain);
    }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// "PS" for "Priya Shah": the first letters of the first two words.
fn initials(name: &str) -> String {
    name.split_whitespace().take(2).filter_map(|w| w.chars().next()).flat_map(char::to_uppercase).collect()
}

/// A chat agent's mark: a Pilot's own, else its agent program's.
pub fn member_mark(m: &ChatMember, t: &nova_data::sequence_core::teammates::Teammate) -> Mark {
    match member_teammate(&m.id) {
        Some(_) => mark_of(t),
        None => agent_mark(&t.agent),
    }
}

/// A group chat's member cluster: its people (the viewer first, as the OS account shows them), its Pilots by their
/// marks and its plain agents (Claude Code, Codex) by their brand logos and the model picked for each in chat `chat`.
pub fn group_members(api: &Api, chat: &str, members: &[ChatMember]) -> Members {
    let mates = api.teammates_list(None).unwrap_or_default();
    let picked: HashMap<String, String> = ui_read(api, |s| {
        members
            .iter()
            .filter_map(|m| Some((m.id.clone(), s.member_model(chat, &m.id)?.label(m.agent.as_deref()?))))
            .collect()
    });
    let me = nova_kit::platform::me();
    let mut people: Vec<(SharedString, u32)> = Vec::new();
    let mut pilots = Vec::new();
    let mut agents = Vec::new();
    for m in members.iter() {
        match m.kind {
            MemberKind::Person if m.id == "me" => people.insert(0, (me.initials.clone().into(), crate::people::fill(crate::people::ME))),
            MemberKind::Person => people.push((initials(&m.name).into(), crate::people::fill(&m.id))),
            MemberKind::Agent => match member_teammate(&m.id).and_then(|id| mates.iter().find(|t| t.id == id)) {
                Some(t) if !pilots.contains(&mark_of(t)) => pilots.push(mark_of(t)),
                Some(_) => {}
                None => agents.push(super::data::AgentChip {
                    id: m.id.clone().into(),
                    name: m.name.clone().into(),
                    agent: m.agent.clone().unwrap_or_default().into(),
                    model: picked.get(&m.id).cloned().unwrap_or_default().into(),
                }),
            },
        }
    }
    let everyone = members.iter().map(|m| {
        let lead = match (&m.kind, member_teammate(&m.id).and_then(|id| mates.iter().find(|t| t.id == id))) {
            (MemberKind::Person, _) => nova_kit::overlays::Lead::Avatar(initials(&m.name).into(), crate::people::fill(&m.id)),
            (_, Some(t)) => nova_kit::overlays::Lead::Mark(mark_of(t)),
            _ => match nova_kit::catalog::Provider::parse(m.agent.as_deref().unwrap_or("")) {
                Some(p) => nova_kit::overlays::Lead::Icon(p.icon()),
                None => nova_kit::overlays::Lead::Avatar(initials(&m.name).into(), avatar::UNKNOWN),
            },
        };
        (SharedString::from(m.name.clone()), lead)
    });
    let roles = ui_read(api, |s| {
        let thread = chat.strip_prefix('n').and_then(|id| id.parse::<i64>().ok());
        let project = thread.and_then(|id| s.thread(id).ok()??.project);
        members
            .iter()
            .filter(|m| m.kind == MemberKind::Person)
            .map(|m| (SharedString::from(m.name.clone()), SharedString::from(s.role_in(project.as_deref(), &m.id).label())))
            .collect()
    });
    Members { people, pilots, agents, count: members.len(), everyone: everyone.collect(), roles }
}

/// Thread `id`'s group chat, when it has one (`n<id>` for a thread's own chat, or a legacy member-thread group),
/// resolved directly from the single thread and the chat list without scanning every thread in the store.
pub fn group_for_thread(api: &Api, id: i64) -> Option<crate::real::Group> {
    let (th, chats) = ui_read(api, |s| {
        if s.dm_teammate(id).ok().flatten().is_some() {
            return (None, Vec::new());
        }
        let Some(th) = s.thread(id).ok().flatten() else { return (None, Vec::new()) };
        let chats = s.chats().ok().unwrap_or_default();
        (Some(th), chats)
    });
    let th = th?;
    let own_id = nova_data::sequence_core::groupchat::chat_id_of(id);
    let mut mates: Option<Vec<nova_data::sequence_core::teammates::Teammate>> = None;
    for chat in chats {
        if chat.id == own_id {
            let members = ui_read(api, |s| s.chat_members(&chat.id).ok().unwrap_or_default());
            return Some(crate::real::Group { chat, members, thread: Some(th) });
        }
        if th.kind == "member" && !chat.id.starts_with('n') && chat.title == th.title {
            let members = ui_read(api, |s| s.chat_members(&chat.id).ok().unwrap_or_default());
            let lead = members.iter().find(|m| m.kind == MemberKind::Agent).and_then(|m| {
                let agent = m.agent.clone().unwrap_or_else(|| m.id.clone());
                match agent.strip_prefix("tm:") {
                    Some(tid) => {
                        let roster = mates.get_or_insert_with(|| api.teammates_list(None).unwrap_or_default());
                        roster.iter().find(|t| t.id == tid).map(|t| t.agent.clone())
                    }
                    None => Some(agent),
                }
            });
            if lead.as_deref() == Some(th.agent.as_str()) {
                return Some(crate::real::Group { chat, members, thread: Some(th) });
            }
        }
    }
    None
}

/// The sticky model a new thread starts on (after T3 Code's sticky composer model): the default set in Settings, else
/// the one picked last, while a connected provider still lists it, else the first connected provider's first model.
pub const NEW_MODEL_KEY: &str = "new_thread.model";
/// The level the kept pick was made at (a level id; empty for none): New starts its box and its picker on both.
pub const NEW_EFFORT_KEY: &str = "new_thread.effort";

pub fn new_thread_model(api: &Api) -> Option<(String, String)> {
    new_thread_choice(api).map(|(a, m, _)| (a, m))
}

/// The agent, model and level a new thread starts on, from the default-model order (`default_model`): the default set
/// in Settings for the workspace New opens in (where a thread made from it lands), then the pick kept in New, each while an added provider lists it, then the first added provider's first
/// listed model. The kept pick's level goes with the model it was kept for; any other start has none (the box then runs
/// the model's recommended one).
fn new_thread_choice(api: &Api) -> Option<(String, String, Option<String>)> {
    use nova_data::sequence_core::groupchat::{default_model, settings_model_in, MemberModel, ModelAsk, Pinned};
    let reg = Api::list_models();
    // Only a provider the person added, never one the registry happens to list first. With none
    // added there is no model to start on (`None`): the box says the way on and a send starts nothing.
    let added: Vec<String> = api.accounts_list().unwrap_or_default().into_iter().filter(|p| !p.accounts.is_empty()).map(|p| p.provider).collect();
    let kept = ui_read(api, |s| s.kv(NEW_MODEL_KEY).ok().flatten());
    let kept = kept.and_then(|v| v.split_once('/').map(|(a, m)| (a.to_string(), MemberModel { model: m.to_string(), effort: None })));
    let workspace = crate::pages::foundations::workspace::current_id(api);
    let settings = ui_read(api, |s| settings_model_in(s, workspace.as_deref()));
    let ask = ModelAsk { agent: None, pinned: Pinned::None, pilot: None, settings, kept: kept.clone(), added: &added, shown: true };
    let (a, m) = default_model(&ask, &reg)?;
    let level = ui_read(api, |s| s.kv(NEW_EFFORT_KEY).ok().flatten());
    let same = kept.is_some_and(|(ka, km)| ka == a && km.model == m.model);
    let listed = reg.provider(&a).and_then(|p| p.model(&m.model));
    let e = level.filter(|e| same && listed.is_some_and(|x| x.efforts.contains(e)));
    Some((a, m.model, e))
}

/// A test's person has added a provider, so New has an agent to start on (a program that is only found on the
/// computer starts nothing).
#[cfg(test)]
pub(crate) fn add_test_provider(cx: &gpui::App) {
    let api = nova_data::api(cx).expect("a booted back end");
    api.accounts_add("claude", "Work", nova_data::seq_shell::accounts::NewAccount::CliSignIn).expect("an added provider");
}

/// The level a new thread on `agent`'s `model` starts at: the kept pick's, when that is the model.
pub fn new_thread_effort(api: &Api, agent: &str, model: &str) -> Option<String> {
    new_thread_choice(api).filter(|(a, m, _)| a == agent && m == model).and_then(|(_, _, e)| e)
}

/// Keeps `agent`'s `model`, at level `effort`, as the next new thread's.
pub fn keep_new_thread_model(api: &Api, agent: &str, model: &str, effort: Option<&str>) {
    if let Ok(s) = api.store.lock() {
        let _ = s.set_kv(NEW_MODEL_KEY, &format!("{agent}/{model}"));
        let _ = s.set_kv(NEW_EFFORT_KEY, effort.unwrap_or_default());
    }
}

/// Thread `id`'s one plain agent (no Pilot beside it), when its chat has exactly one: member id, agent, and its model.
pub fn sole_agent(api: &Api, id: i64) -> Option<(String, String, Option<nova_data::sequence_core::groupchat::MemberModel>)> {
    let chat = chat_id(id);
    let members = ui_read(api, |s| s.chat_members(&chat).ok().unwrap_or_default());
    let mut agents = members.iter().filter(|m| m.kind == MemberKind::Agent);
    let a = agents.next()?;
    let agent = a.agent.clone().unwrap_or_else(|| a.id.clone());
    if agents.next().is_some() || agent.starts_with("tm:") {
        return None;
    }
    let model = ui_read(api, |s| s.member_model(&chat, &a.id));
    Some((a.id.clone(), agent, model))
}

/// A stored channel's member cluster: its group chat's members, else the person and every agent that spoke in it.
/// What the chat box says while it is empty: "Message #name" in a channel (only a channel's name takes "#"), "Message
/// name" anywhere else. In a channel a Pilot answers only when called (DECISIONS, Channel), so a channel with one Pilot
/// or agent to call names it and how it answers: plain talk there starts nothing.
pub(crate) fn room_placeholder(channel: bool, name: &str, members: Option<&Members>) -> String {
    if !channel {
        return format!("Message {name}");
    }
    match members.and_then(sole_callee) {
        Some(who) => format!("Message {}, @{who} answers when called", nova_kit::typeface::channel_name(name)),
        None => format!("Message {}", nova_kit::typeface::channel_name(name)),
    }
}

/// The one Pilot or plain agent a channel's members can call, by the name an "@" takes (its first word), if only one.
fn sole_callee(m: &Members) -> Option<String> {
    let name = match (m.pilots.as_slice(), m.agents.as_slice()) {
        ([p], []) => m.everyone.iter().find(|(_, l)| matches!(l, nova_kit::overlays::Lead::Mark(x) if x == p)).map_or_else(|| p.name().to_string(), |(n, _)| n.to_string()),
        ([], [a]) => a.name.to_string(),
        _ => return None,
    };
    name.split_whitespace().next().map(str::to_string)
}

pub fn members_of(api: &Api, id: i64, items: &[Item], base: Mark) -> Members {
    if let Some(g) = group_for_thread(api, id) {
        return group_members(api, &g.chat.id, &g.members);
    }
    let mut pilots: Vec<Mark> = Vec::new();
    for i in items {
        let m = match i {
            Item::Message { who: Who::Pilot(m), .. } | Item::Activity { mark: m, .. } | Item::PilotLine { mark: m, .. } => *m,
            _ => continue,
        };
        if !pilots.contains(&m) {
            pilots.push(m);
        }
    }
    if pilots.is_empty() {
        pilots.push(base);
    }
    let me = nova_kit::platform::me();
    let mut everyone = vec![(SharedString::from(me.name.clone()), nova_kit::overlays::Lead::Avatar(me.initials.clone().into(), crate::people::fill(crate::people::ME)))];
    everyone.extend(pilots.iter().map(|m| (SharedString::from(m.name()), nova_kit::overlays::Lead::Mark(*m))));
    let roles = vec![(SharedString::from(me.name.clone()), SharedString::from("Owner"))];
    Members { people: vec![(me.initials.into(), crate::people::fill(crate::people::ME))], count: 1 + pilots.len(), pilots, agents: vec![], everyone, roles }
}

impl Real {
    fn model_label(&self, agent: &str, model: Option<&str>) -> (SharedString, &'static str) {
        let reg = Api::list_models();
        let p = reg.provider(agent);
        let name = match (p, model) {
            (Some(p), Some(m)) => p.models.iter().find(|x| x.id == m).map(|x| x.label.clone().unwrap_or(x.name.clone())).unwrap_or(m.to_string()),
            // No model of its own: the one the provider runs by default, by its name (never the provider's).
            (Some(p), None) => p.models.first().map_or(p.name.clone(), |m| {
                let name = m.label.clone().unwrap_or(m.name.clone());
                name.strip_suffix(super::dm::DEFAULT_TAIL).map_or(name.clone(), str::to_string)
            }),
            (None, m) => m.unwrap_or(agent).to_string(),
        };
        let icon = nova_kit::catalog::Provider::parse(agent).map(|p| p.icon()).unwrap_or("");
        (name.into(), icon)
    }

    #[allow(clippy::too_many_arguments)]
    fn thread_model(&self, key: &str, id: i64, kind: Kind, name: String, pilot: Option<(Mark, MarkState, SharedString)>, teammate: Option<String>, th: Option<nova_data::sequence_core::store::Thread>) -> ThreadModel {
        let api = &self.0;
        let th = th.or_else(|| ui_read(api, |s| s.thread(id).ok().flatten()));
        let agent = th.as_ref().map(|t| t.agent.clone()).unwrap_or_else(|| "claude".into());
        let next = api.turn_next_get(id).ok();
        let model = next.as_ref().and_then(|n| n.model.clone());
        // A pick that names an agent and no model is the deliberate "Agent default" (`turn_clear_model`), as the run reads it.
        let deliberate_default = next.as_ref().is_some_and(|n| n.agent.is_some() && n.model.is_none());
        let agent = next.and_then(|n| n.agent).unwrap_or(agent);
        // A Pilot's direct thread runs on the Pilot's agent and, when it has one, its own model (CM2).
        let mate = teammate.as_ref().filter(|_| kind == Kind::Dm).and_then(|id| self.pilots().into_iter().find(|t| t.id == *id));
        let pilots_dm = mate.is_some();
        let (agent, model) = match mate {
            Some(_) if deliberate_default => (agent, None),
            Some(t) => (t.agent, model.or(t.model)),
            None => (agent, model),
        };
        // A sub-thread shows the model it was started on, not only its agent.
        let model = model.or_else(|| th.as_ref().filter(|t| t.parent_id.is_some()).and_then(|_| ui_read(api, |s| nova_data::sequence_core::team::asked_of(s, id).0)));
        let base = pilot.as_ref().map(|c| c.0).unwrap_or_else(|| agent_mark(&agent));
        let (mut items, drawn) = items_drawn(api, id, kind == Kind::Dm, base, None).unwrap_or_default();
        // A running turn has no card yet: it goes on the answer when the turn ends (T51).
        if !th.as_ref().is_some_and(crate::real::busy) {
            attach_brain(&mut items, brain_of(api, id));
        }
        let (goal, goal_id, queue_ids) = goal_of(api, id);
        let mut members = matches!(kind, Kind::Channel | Kind::Group).then(|| members_of(api, id, &items, base));
        // No thread shows a model in its composer (it's just a thread): a Pilot's is in its
        // profile, a plain agent's on its chip in the header. A thread from before chats shows the agent it ran on as
        // that chip, read from its last switch. A handoff's thread runs nothing itself: no chip either.
        let chat = ui_read(api, |s| s.chat_members(&nova_data::sequence_core::groupchat::chat_id_of(id)).is_ok_and(|m| !m.is_empty())) || api.handoff_thread(id).is_ok();
        // A thread that names its own model (a DM, one agent's thread) names and sends the model the run's order picks
        // (`default_model`): its pick ("Agent default" is the agent's first listed), the Pilot's own, Settings' default
        // for its agent, the agent's first listed. A sub-thread keeps the model it was started on.
        let model = if chat || th.as_ref().is_some_and(|t| t.parent_id.is_some()) {
            model
        } else {
            use nova_data::sequence_core::groupchat::{default_model, settings_model, MemberModel, ModelAsk, Pinned};
            let pinned = match (deliberate_default, model.clone()) {
                (true, _) => Pinned::AgentDefault,
                (false, Some(model)) => Pinned::Model(MemberModel { model, effort: None }),
                (false, None) => Pinned::None,
            };
            let settings = ui_read(api, |s| settings_model(s, Some(id)));
            let ask = ModelAsk { agent: Some(&agent), pinned, pilot: None, settings, kept: None, added: &[], shown: true };
            let reg = Api::list_models();
            let resolved = default_model(&ask, &reg).map(|(_, m)| m.model);
            let first = reg.provider(&agent).and_then(|p| p.models.first()).map(|m| m.id.clone());
            // A Pilot's DM on its agent's first listed model keeps no model of its own: its header says "Agent default",
            // and its run (`direct_turn_in`) names that first listed model.
            match pilots_dm && model.is_none() && resolved == first {
                true => None,
                false => resolved.or(model),
            }
        };
        let (label, icon) = if chat {
            (SharedString::default(), "")
        } else {
            let (label, icon) = self.model_label(&agent, model.as_deref());
            // A sub-thread's marker keeps the label its lead asked for ("Haiku 5.5"), even for a model no list names.
            let asked = th.as_ref().filter(|t| t.parent_id.is_some()).and_then(|_| ui_read(api, |s| {
                s.messages(id, 0, 8).ok()?.into_iter().find(|m| m.kind == "model").and_then(|m| crate::json_from_str::<Value>(&m.body).ok()).and_then(|v| v["label"].as_str().map(String::from))
            }));
            (asked.filter(|l| !l.is_empty()).map_or(label, Into::into), icon)
        };
        if let (Some(m), false) = (members.as_mut(), chat) {
            if m.agents.is_empty() {
                let name = nova_data::sequence_core::detect::KNOWN.iter().find(|k| k.0 == agent).map_or(agent.as_str(), |k| k.1);
                // What it runs and where: "Haiku 5.5 on Claude Code".
                let name = if label.is_empty() || label.as_ref() == name { name.to_string() } else { format!("{label} on {name}") };
                m.pilots.retain(|c| *c != base);
                m.count = m.people.len() + m.pilots.len() + 1;
                m.agents.push(super::data::AgentChip { id: agent.clone().into(), name: name.into(), agent: agent.clone().into(), model: label.clone() });
            }
        }
        // A thread always shows its model and can change it. A chat with one agent (a thread made from
        // New) shows that agent's model in its chat box.
        let (label, icon) = match chat.then(|| sole_agent(api, id)).flatten() {
            Some((_, agent, Some(m))) => (m.label(&agent).into(), nova_kit::catalog::Provider::parse(&agent).map(|p| p.icon()).unwrap_or("")),
            _ => (label, icon),
        };
        // Only a channel's name takes "#": a chat or coding thread is not one.
        let channel = kind == Kind::Channel && th.as_ref().is_none_or(|t| crate::real::room_kind(t) == nova_shell::Kind::Channel);
        let placeholder = room_placeholder(channel, &name, members.as_ref());
        ThreadModel {
            key: key.to_string().into(),
            kind,
            name: name.into(),
            placeholder: placeholder.into(),
            model_icon: icon,
            model: label,
            items,
            goal,
            pilot,
            members,
            real: Some(RealRef {
                thread_id: Some(id),
                agent,
                model,
                teammate,
                project: th.and_then(|t| t.project),
                goal_id,
                queue_ids,
                imported: ui_read(api, |s| s.imported_key(id).ok().flatten()).is_some(),
                drawn: Some(drawn),
                ..Default::default()
            }),
        }
    }

    /// A group chat's model: a direct thread (the channel's flat rows) of its people and Pilots on the thread its turns run on;
    /// with none yet it is empty, with its members, and the first message starts that thread (`turn.rs`,
    /// `create_thread`).
    fn group_model(&self, key: &str, g: &crate::real::Group) -> ThreadModel {
        if let Some(t) = g.thread.as_ref() {
            return self.thread_model(key, t.id, Kind::Group, g.chat.title.clone(), None, None, Some(t.clone()));
        }
        let agent = g
            .members
            .iter()
            .find(|m| m.kind == MemberKind::Agent)
            .and_then(|m| m.agent.clone())
            .and_then(|a| match a.strip_prefix("tm:") {
                Some(id) => self.pilots().into_iter().find(|t| t.id == id).map(|t| t.agent),
                None => Some(a),
            })
            .unwrap_or_else(|| "claude".into());
        let (label, icon) = self.model_label(&agent, None);
        ThreadModel {
            key: key.to_string().into(),
            kind: Kind::Group,
            name: g.chat.title.clone().into(),
            placeholder: format!("Message {}", g.chat.title).into(),
            model_icon: icon,
            model: label,
            items: vec![],
            goal: None,
            pilot: None,
            members: Some(group_members(&self.0, &g.chat.id, &g.members)),
            real: Some(RealRef {
                thread_id: None,
                agent,
                model: None,
                teammate: None,
                project: None,
                group: Some(g.chat.title.clone()),
                ..Default::default()
            }),
        }
    }

    fn pilots(&self) -> Vec<nova_data::sequence_core::teammates::Teammate> {
        self.0.teammates_list(None).unwrap_or_default().into_iter().filter(|t| t.device.is_none()).collect()
    }
}

impl ChatSource for Real {
    fn thread(&self, key: &str) -> ThreadModel {
        let api = &self.0;
        let group_of = |chat: &str| {
            let threads = api.list_threads().unwrap_or_default();
            crate::real::groups(api, &threads).into_iter().find(|g| g.chat.id == chat)
        };
        // A group chat is a direct thread, whichever key reached it (394): its own `g<chat>` Direct key, a
        // `dm:g<chat>` view key, or the member thread its turns run on.
        if let Some(id) = thread_id(key) {
            let th = ui_read(api, |s| s.thread(id).ok().flatten());
            // A group chat's member thread (kind "member") reads back as the group's Direct model; a thread's own
            // `n<id>` chat keeps it a channel.
            if th.as_ref().is_some_and(|t| t.kind == "member") {
                if let Some(g) = group_for_thread(api, id) {
                    return self.group_model(key, &g);
                }
            }
            // A Pilot's DM reached by its thread key (a route kept from before 826, a surface) is still that DM.
            if let Some(mate) = crate::real::dm_pilot(api, id) {
                return self.thread(&format!("dm:{mate}"));
            }
            // Read from the store, not the list: a removed Pilot's old DM is left out of `list_threads` (826).
            let name = th.as_ref().map(|t| t.title.clone()).unwrap_or_default();
            return self.thread_model(key, id, Kind::Channel, name, None, None, th);
        }
        if let Some(chat) = key.strip_prefix('g').filter(|c| !c.is_empty()) {
            if let Some(g) = group_of(chat) {
                return self.group_model(key, &g);
            }
        }
        if let Some(cid) = key.strip_prefix("dm:") {
            if let Some(g) = cid.strip_prefix('g').filter(|c| !c.is_empty()).and_then(group_of) {
                return self.group_model(key, &g);
            }
            let status = api.pilots_status().unwrap_or_default();
            if let Some(mate) = self.pilots().into_iter().find(|t| t.id == cid) {
                let (state, label, _) = status_of(status.iter().find(|s| s.id == mate.id));
                let pilot = Some((mark_of(&mate), state, label));
                if let Some(id) = api.teammate_dm(mate.id.clone(), None).ok().and_then(|v| v["thread_id"].as_i64()) {
                    return self.thread_model(key, id, Kind::Dm, mate.name.clone(), pilot, Some(mate.id.clone()), None);
                }
            }
        }
        // A new thread never sits stuck on "Add an agent to choose its model": it starts on a model, as a
        // T3 Code chat does: the one picked last, else the first connected provider's first model. It shows in the
        // chat box and the first message brings that agent into the thread on it.
        let (agent, model, effort) = new_thread_choice(api).map_or((None, None, None), |(a, m, e)| (Some(a), Some(m), e));
        let (label, icon) = match &agent {
            Some(a) => self.model_label(a, model.as_deref()),
            None => (super::CONNECT_PROVIDER.into(), ""),
        };
        ThreadModel {
            key: "new".into(),
            kind: Kind::NewThread,
            name: "New thread".into(),
            placeholder: "Message".into(),
            model_icon: icon,
            model: label,
            items: vec![],
            goal: None,
            pilot: None,
            members: None,
            real: Some(RealRef {
                agent: agent.unwrap_or_default(),
                model,
                effort,
                project: crate::real::listed(api).into_iter().find_map(|t| t.project),
                ..Default::default()
            }),
        }
    }

    /// Every Pilot on this computer, then every agent it found ("@" offers all of them; picking
    /// one not in the thread brings it in when the message is sent).
    fn mentions(&self) -> Vec<Mention> {
        let pilots = self.pilots().into_iter().map(|t| Mention { name: t.name.clone().into(), hint: "Pilot".into(), face: Face::Mark(mark_of(&t)), provider: t.agent.clone().into(), owner: "you".into(), detail: "".into(), insert: None });
        let agents = connected_agents(&self.0).into_iter().map(|(kind, name)| Mention {
            face: agent_face(&kind, &name),
            name: name.into(),
            hint: "Agent".into(),
            provider: kind.into(),
            owner: "you".into(),
            detail: "".into(),
            insert: None,
        });
        let listed = crate::real::listed(&self.0);
        let routines = routines(&self.0, &listed);
        let plugins = self.0.connectors_list(None).map(|v| super::refs::plugin_mentions(&v.connectors)).unwrap_or_default();
        let people = self.0.live.get().and_then(|l| l.peers.get().cloned()).map(|p| person_mentions(&nova_data::peers::friends(&p))).unwrap_or_default();
        let settings = super::refs::setting_mentions();
        let sessions = super::refs::session_mentions(&listed);
        let devices = self.0.devices_list().map(|l| device_mentions(&l)).unwrap_or_default();
        // Reason's groups in our words, so calls are one consistent format: people and Pilots, then sessions, then
        // tools and settings (threads included).
        super::data::channel_calls().into_iter().chain(people).chain(pilots).chain(agents).chain(devices).chain(sessions).chain(plugins).chain(settings).chain(routines).collect()
    }


    fn commands(&self) -> Vec<Command> {
        let mut out: Vec<Command> =
            Api::slash_commands().iter().map(|c| Command { name: format!("/{}", c.name.trim_start_matches('/')).into(), description: c.summary.into(), immediate: false, kind: nova_kit::controls::composer::CommandKind::Slash, insert: None }).collect();
        out.push(Command { name: "/queue".into(), description: "Add to next turn".into(), immediate: false, kind: nova_kit::controls::composer::CommandKind::Slash, insert: None });
        out.push(Command { name: "/model".into(), description: "Choose an agent's model and effort".into(), immediate: false, kind: nova_kit::controls::composer::CommandKind::Slash, insert: None });
        out.push(Command { name: "/stop".into(), description: "Stop the run".into(), immediate: true, kind: nova_kit::controls::composer::CommandKind::Slash, insert: None });
        out.push(Command { name: crate::pages::factory::split::COMMAND.into(), description: "Turn into tickets".into(), immediate: true, kind: nova_kit::controls::composer::CommandKind::Slash, insert: None });
        out.extend(super::tools::chat_commands());
        out
    }
}

/// The workspace's people as "@" rows: their initials, their name, and a pick writes `@name`.
pub fn person_mentions(friends: &[nova_data::peers::Friend]) -> Vec<Mention> {
    friends
        .iter()
        .map(|f| Mention {
            name: f.name.clone().into(),
            hint: "Person".into(),
            face: Face::Person { initials: crate::chat::add::initials(&f.name).into(), fill: crate::people::fill(&f.key) },
            provider: "".into(),
            owner: "".into(),
            detail: "".into(),
            insert: None,
        })
        .collect()
}

/// The person's linked computers as "@" rows under Devices ("@" links the devices too): the computers Run
/// on offers, never this one, each saying whether it is on.
pub fn device_mentions(list: &nova_data::seq_shell::peers::devices::DeviceList) -> Vec<Mention> {
    super::run_on::choices(list)
        .into_iter()
        .filter(|c| !c.this)
        // Online is just a green status: the row's green dot, no word.
        .map(|c| Mention { name: c.name, hint: "Device".into(), face: Face::Device { online: c.online }, provider: "".into(), owner: "".into(), detail: if c.online { "" } else { "Offline" }.into(), insert: None })
        .collect()
}

/// Every routine stored for this computer's projects (and none), named with when it runs.
fn routines(api: &Api, listed: &[nova_data::sequence_core::store::Thread]) -> Vec<Mention> {
    let mut projects: Vec<Option<String>> = vec![None];
    for p in listed.iter().filter_map(|t| t.project.as_ref()) {
        if !projects.iter().any(|existing| existing.as_deref() == Some(p.as_str())) {
            projects.push(Some(p.clone()));
        }
    }
    let mut seen = std::collections::HashSet::new();
    projects
        .into_iter()
        .flat_map(|p| api.control_list("automation".into(), p).unwrap_or_default())
        .filter(|it| seen.insert(it.id.clone()))
        .map(|it| super::refs::routine_mention(&it.name, &crate::pages::automations::real::trigger(&it.data).summary()))
        .collect()
}

/// The agent programs on this computer (kind, name): the ones the run engine found, else a fresh look.
pub fn agents_here(api: &Api) -> Vec<(String, String)> {
    let found = match api.live.get() {
        Some(l) => l.detected(),
        None => Api::detect_agents(),
    };
    found.into_iter().map(|d| (d.kind, d.name)).collect()
}

/// The providers "@" may call: added accounts whose sign-in can run now. A CLI only found on PATH is not connected.
pub fn connected_agent_kinds(api: &Api) -> BTreeSet<String> {
    api.accounts_list()
        .unwrap_or_default()
        .into_iter()
        .filter(|p| p.accounts.iter().any(|a| a.sign_in == nova_data::sequence_core::accounts::SignIn::SignedIn))
        .map(|p| p.provider)
        .collect()
}

/// The detected agent programs "@" offers (kind, name): shown providers that are on and connected, in detection order.
pub fn connected_agents(api: &Api) -> Vec<(String, String)> {
    let connected = connected_agent_kinds(api);
    let off = crate::pages::settings::providers::stored_ids(crate::pages::settings::providers::OFF_KEY);
    agents_here(api)
        .into_iter()
        .filter(|(kind, _)| nova_data::sequence_core::providers::shown(kind) && connected.contains(kind) && !off.contains(kind))
        .collect()
}

/// Reads the steps marked out of Web search's credits in thread `thread` from its run log and the stored rows
/// (`connectors::web_search_marks`), through the UI's reader, only when called: a build calls it once, on its first
/// failed step with the credits sentence. A store that keeps no run log, or a log that can't be read, marks none.
pub fn web_search_marks(api: &Api, thread: i64) -> Box<dyn Fn() -> Marks + Send> {
    let store = api.ui_store();
    Box::new(move || {
        let Ok((root, rows)) = store.lock().map(|s| (s.runlog_root().map(std::path::Path::to_path_buf), s.connectors().unwrap_or_default())) else {
            return Marks::new();
        };
        let Some(root) = root else { return Marks::new() };
        let records = nova_data::sequence_core::runlog::RunLog::at(&root).read(thread, 1, None).unwrap_or_default();
        nova_data::sequence_core::connectors::web_search_marks(&records, &rows)
    })
}

/// The names "@" can call in a sent message, longest first when read back: the person's Pilots with their marks, then
/// the agent programs the app knows (no mark: an agent's mention reads in the text colour).
pub fn mention_names(api: &Api) -> Vec<(SharedString, Option<Mark>)> {
    let pilots = ui_read(api, |s| s.teammates().unwrap_or_default()).into_iter().filter(|t| t.device.is_none()).map(|t| (SharedString::from(t.name.clone()), Some(mark_of(&t))));
    let agents = nova_data::sequence_core::detect::KNOWN.iter().map(|k| (SharedString::from(k.1), None));
    pilots.chain(agents).collect()
}

/// Nothing connected yet (`SEQUENCE_EMPTY=1`): every thread empty, no one to mention.
pub struct Empty;

impl ChatSource for Empty {
    fn thread(&self, key: &str) -> ThreadModel {
        let mut m = super::data::Fixtures.thread(key);
        m.items.clear();
        m.goal = None;
        m
    }
    fn mentions(&self) -> Vec<Mention> {
        Vec::new()
    }
    fn commands(&self) -> Vec<Command> {
        super::data::Fixtures.commands()
    }
}

/// The quiet row an Auto turn shows: "Continuing (2 of 5)".
pub fn continuing_label(n: u32) -> String {
    format!("Continuing ({n} of {})", nova_data::seq_shell::chat::AUTO_TURNS)
}

#[cfg(test)]
mod tests {
    use nova_data::sequence_core::receipt::{Receipt, ScopeCounts};

    /// Typing "@" links the devices: it lists the person's linked
    /// computers under Devices, each with whether it is on; never this one, never one still waiting for its yes.
    #[test]
    fn at_lists_the_linked_devices() {
        use nova_data::seq_shell::peers::devices::{DeviceList, DeviceRow};
        let row = |key: &str, name: &str, this: bool, online: bool, pair: Option<&str>| DeviceRow {
            key: key.into(), name: name.into(), this, online, seen_at: None, path: None, memory: None, synced_at: None, folder: None, pair_number: pair.map(Into::into), agents: vec![], remote: false, account: false, form: None,
        };
        let list = DeviceList {
            devices: vec![row("", "Here", true, true, None), row("aa11", "Studio", false, true, None), row("bb22", "Home PC", false, false, None), row("cc33", "Waiting", false, true, Some("12 34"))],
            waiting: vec![], confirm: vec![], ended: vec![], ended_there: vec![],
        };
        let got: Vec<(String, String, String)> = super::device_mentions(&list).into_iter().map(|m| (m.name.to_string(), m.hint.to_string(), m.detail.to_string())).collect();
        // Online is just a green status, a little status blob styled like the blue ones: an online computer has no
        // word after its name; an offline one says so.
        assert_eq!(got, [("Studio".into(), "Device".into(), "".into()), ("Home PC".into(), "Device".into(), "Offline".into())]);
        let faces: Vec<_> = super::device_mentions(&list).into_iter().map(|m| m.face).collect();
        use nova_kit::controls::composer::Face;
        assert_eq!(faces, [Face::Device { online: true }, Face::Device { online: false }], "a computer's glyph, with its state");
    }

    /// No provider is picked by default; a new thread starts on one the person added, never on Claude
    /// because the registry lists it first.
    #[gpui::test]
    fn a_new_thread_starts_on_a_provider_the_person_added(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("k10-new-model"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        for p in api.accounts_list().unwrap() {
            for a in p.accounts {
                api.accounts_remove(&a.id).unwrap();
            }
        }
        api.accounts_add("codex", "Work", nova_data::seq_shell::accounts::NewAccount::CliSignIn).unwrap();
        let (agent, _) = super::new_thread_model(&api).expect("a model to start on");
        assert_eq!(agent, "codex", "the provider the person added");
    }

    /// With nothing added no provider is favoured. New starts on no model, its box says the way on, and a
    /// pick kept from a provider that is no longer added does not come back; one added provider is the default.
    #[gpui::test]
    fn a_new_thread_with_nothing_added_starts_on_no_provider(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("k10-none-added"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        for p in api.accounts_list().unwrap() {
            for a in p.accounts {
                api.accounts_remove(&a.id).unwrap();
            }
        }
        assert_eq!(super::new_thread_model(&api), None, "nothing added, nothing picked");
        let reg = nova_data::Api::list_models();
        let claude = reg.provider("claude").and_then(|p| p.models.first()).expect("the registry lists Claude").id.clone();
        super::keep_new_thread_model(&api, "claude", &claude, None);
        assert_eq!(super::new_thread_model(&api), None, "a kept pick of a provider that is not added");
        let new = cx.update(|cx| crate::chat::data::source(cx).thread("new"));
        assert_eq!(new.model.as_ref(), crate::chat::CONNECT_PROVIDER, "the box says the way on");
        assert_eq!(new.real.as_ref().map(|r| (r.agent.as_str(), r.model.as_deref())), Some(("", None)), "no agent stands in");
        api.accounts_add("codex", "Work", nova_data::seq_shell::accounts::NewAccount::CliSignIn).unwrap();
        assert_eq!(super::new_thread_model(&api).map(|(a, _)| a).as_deref(), Some("codex"), "the one added provider is the default");
    }

    /// Settings said Codex GPT-6 Luna, yet New started on "Claude Code High", the pick kept from an earlier New: the
    /// default the person set in Settings is what New starts on, at the kept level when the kept pick is that model.
    /// Control: with no default set, the kept pick still leads.
    #[gpui::test]
    fn a_new_thread_starts_on_the_default_model_set_in_settings(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("new-default-model"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        new_on_claude_alone(&api);
        api.accounts_add("codex", "Work", nova_data::seq_shell::accounts::NewAccount::CliSignIn).unwrap();
        super::keep_new_thread_model(&api, "claude", "default", Some("high"));
        let kept = Some(("claude".to_string(), "default".to_string()));
        assert_eq!(super::new_thread_model(&api), kept, "control: no default set, the kept pick");
        api.store.lock().unwrap().app_settings_set(None, &serde_json::json!({ "default_model": { "provider": "codex", "model": "gpt-6-luna" } })).unwrap();
        assert_eq!(super::new_thread_model(&api), Some(("codex".to_string(), "gpt-6-luna".to_string())), "the default set in Settings");
        assert_eq!(super::new_thread_effort(&api, "codex", "gpt-6-luna"), None, "the kept level was another model's");
        super::keep_new_thread_model(&api, "codex", "gpt-6-luna", Some("high"));
        assert_eq!(super::new_thread_effort(&api, "codex", "gpt-6-luna").as_deref(), Some("high"), "the kept level of the same model");
    }

    /// New reads the default of the workspace it opens in: one that sets its own gives that model while Main holds
    /// another, and one that sets none gives Main's.
    #[gpui::test]
    fn a_new_thread_starts_on_the_default_of_the_workspace_it_opens_in(cx: &mut gpui::TestAppContext) {
        use crate::pages::foundations::workspace;
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("new-workspace-default"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        new_on_claude_alone(&api);
        let own = api.workspaces_create("Studio".into(), "me".into()).unwrap().id;
        let bare = api.workspaces_create("Lab".into(), "me".into()).unwrap().id;
        let set = |w: Option<&str>, m: &str| {
            api.store.lock().unwrap().app_settings_set(w, &serde_json::json!({ "default_model": { "provider": "claude", "model": m } })).unwrap();
        };
        set(None, "opus");
        set(Some(&own), "sonnet");
        workspace::keep_current(&api, &own).unwrap();
        assert_eq!(super::new_thread_model(&api), Some(("claude".to_string(), "sonnet".to_string())), "the workspace's own default");
        workspace::keep_current(&api, &bare).unwrap();
        assert_eq!(super::new_thread_model(&api), Some(("claude".to_string(), "opus".to_string())), "a workspace with none: Main's");
    }

    /// The composer's picker read "Claude Code High" on a thread with no model of its own: a provider, not a model. It
    /// names the model the provider runs by default ("Opus 5.5"), without the "(default)" tail. Control: a thread's own
    /// model is named as before.
    #[gpui::test]
    fn a_thread_with_no_model_of_its_own_names_its_providers_default_model(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("label-default-model"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let reg = nova_data::Api::list_models();
        let claude = reg.provider("claude").expect("Claude is listed");
        let first = claude.models.first().expect("a model");
        let want = first.label.clone().unwrap_or(first.name.clone());
        let want = want.strip_suffix(crate::chat::dm::DEFAULT_TAIL).unwrap_or(&want).to_string();
        let real = super::Real(api.clone());
        let (label, _) = real.model_label("claude", None);
        assert_eq!(label.as_ref(), want, "the default model's name");
        assert_ne!(label.as_ref(), claude.name, "never the provider's name");
        let sonnet = claude.models.iter().find(|m| m.id == "sonnet").expect("Sonnet is listed");
        assert_eq!(real.model_label("claude", Some("sonnet")).0.as_ref(), sonnet.label.clone().unwrap_or(sonnet.name.clone()), "control: its own model");
    }

    /// A plain agent's thread with nothing picked named the provider's first model and sent none, so the CLI's own
    /// default ran. It now names Settings' default for its agent and sends that same model. Controls: a pick wins, and
    /// "Agent default" names and sends the agent's first listed model.
    #[gpui::test]
    fn a_plain_agents_thread_names_and_sends_settings_default_model(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("c1-plain-thread"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let id = api.store.lock().unwrap().create_thread("Fix the form", "claude", None).unwrap();
        api.store.lock().unwrap().app_settings_set(None, &serde_json::json!({ "default_model": { "provider": "claude", "model": "sonnet" } })).unwrap();
        let real = super::Real(api.clone());
        let opened = |real: &super::Real| {
            let m = crate::chat::data::ChatSource::thread(real, &format!("t{id}"));
            (m.model.to_string(), m.real.and_then(|r| r.model))
        };
        let label = |m: &str| real.model_label("claude", Some(m)).0.to_string();
        assert_eq!(opened(&real), (label("sonnet"), Some("sonnet".into())), "Settings' default, named and sent");
        api.store.lock().unwrap().turn_switch_model(id, "claude", "opus", None).unwrap();
        assert_eq!(opened(&real), (label("opus"), Some("opus".into())), "control: the pick");
        api.store.lock().unwrap().turn_clear_model(id, "claude").unwrap();
        assert_eq!(opened(&real), (label("default"), Some("default".into())), "Agent default: the first listed");
    }

    /// The label and the model a thread sends follow the order's fallbacks together: Settings' default on another
    /// provider leaves the agent's first listed model, and a Settings model the provider does not list is passed over
    /// for it too. Control: Settings' default on this agent is named and sent.
    #[gpui::test]
    fn a_threads_label_and_sent_model_fall_back_together(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("c1b-fallback"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let id = api.store.lock().unwrap().create_thread("Fix the form", "claude", None).unwrap();
        let real = super::Real(api.clone());
        let set = |p: &str, m: &str| {
            api.store.lock().unwrap().app_settings_set(None, &serde_json::json!({ "default_model": { "provider": p, "model": m } })).unwrap();
        };
        let opened = || {
            let m = crate::chat::data::ChatSource::thread(&real, &format!("t{id}"));
            (m.model.to_string(), m.real.and_then(|r| r.model))
        };
        let first = nova_data::Api::list_models().provider("claude").and_then(|p| p.models.first()).map(|m| m.id.clone()).expect("a first model");
        let named = |m: &str| (real.model_label("claude", Some(m)).0.to_string(), Some(m.to_string()));
        set("codex", "gpt-6-sol");
        assert_eq!(opened(), named(&first), "another provider's default: the first listed");
        set("claude", "claude-not-listed-1");
        assert_eq!(opened(), named(&first), "a model the provider does not list: passed over");
        set("claude", "sonnet");
        assert_eq!(opened(), named("sonnet"), "control: this agent's default");
    }

    /// Only the person's own added provider, and every Pilot gone: the test owns its New.
    fn new_on_claude_alone(api: &nova_data::Api) {
        for p in api.accounts_list().unwrap() {
            for a in p.accounts {
                api.accounts_remove(&a.id).unwrap();
            }
        }
        for t in api.teammates_list(None).unwrap() {
            let _ = api.teammate_remove(t.id);
        }
        api.accounts_add("claude", "Work", nova_data::seq_shell::accounts::NewAccount::CliSignIn).unwrap();
    }

    /// Claude's model New does not start on, at a level that is neither its first nor its recommended one: name, model,
    /// level id.
    fn second_model_and_level(api: &nova_data::Api) -> (String, String, String) {
        let (_, first) = super::new_thread_model(api).expect("a model to start on");
        let reg = nova_data::Api::list_models();
        reg.provider("claude")
            .unwrap()
            .models
            .iter()
            .filter(|m| m.id != first)
            .find_map(|m| m.efforts.iter().skip(1).find(|e| Some(*e) != m.recommended.as_ref()).map(|e| (m.label.clone().unwrap_or(m.name.clone()), m.id.clone(), e.clone())))
            .expect("a second model with a third level")
    }

    /// The picker opens on the model and level picked last: a pick in New keeps its level with it, and a later New (a
    /// fresh view, as after a restart) starts its box on both, its picker opening with both chosen.
    #[gpui::test]
    fn a_new_threads_picker_opens_on_the_last_pick_and_its_level(cx: &mut gpui::TestAppContext) {
        use crate::chat::{data, view::ThreadView};
        cx.update(|cx| {
            nova_kit::init(cx);
            nova_data::install(nova_data::testing::boot_fakes("new-last-pick"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        new_on_claude_alone(&api);
        let (name, _, want) = second_model_and_level(&api);
        let levels = crate::pages::foundations::composer::levels_of(&name);
        let ix = levels.iter().position(|l| l.id.as_ref() == want).expect("the picker offers it");
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread("new"), cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| c.set_model(name.clone().into(), "", ix, cx));
        cx.run_until_parked();
        // A later New: a fresh view from the store, the picker's own memory of the pick gone with the session.
        cx.update(|_, cx| crate::pages::foundations::composer::shared_picker(cx).update(cx, |p, _| p.choice.effort = 0));
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::NewThread, nova_shell::Chrome::Mac));
        for _ in 0..3 {
            cx.update(|w, cx| w.draw(cx).clear(cx));
            cx.run_until_parked();
        }
        let composer = cx.update(|_, cx| crate::chat::thread("new", cx).read(cx).composer.clone());
        assert_eq!(composer.read_with(cx, |c, _| (c.config.model.to_string(), c.effort)), (name.clone(), Some(ix)), "New's box starts on the last pick, at its level");
        cx.update(|w, cx| nova_kit::controls::composer::Composer::open_model(&composer, w, cx));
        for _ in 0..3 {
            cx.update(|w, cx| w.draw(cx).clear(cx));
            cx.run_until_parked();
        }
        assert!(cx.debug_bounds("model-menu").is_some(), "the picker is open");
        // What the menu opens on: its chosen row and the level it checks are the shared picker's choice.
        let opened = cx.update(|_, cx| {
            let providers = crate::pages::foundations::data::model_providers(cx.global::<nova_kit::Theme>().text1);
            let p = crate::pages::foundations::composer::shared_picker(cx).read(cx);
            (p.model_name(&providers).to_string(), p.choice.effort)
        });
        assert_eq!(opened, (name.clone(), ix), "the picker opens on the last pick, at its level {}", levels[ix].label);
    }

    /// The default is Full access: New with no access chosen for every chat gives its turns Full access. The box shows
    /// no access icon (its model words carry no access) and its picker offers no access at all.
    // Contract change (full auto 2e): the picker no longer holds an access level; each agent runs on its own
    // permissions, so the picker draws no access button and nothing lights a level in it.
    #[gpui::test]
    fn a_new_thread_with_no_access_chosen_starts_on_full_access(cx: &mut gpui::TestAppContext) {
        use nova_data::sequence_core::approval::Mode;
        cx.update(|cx| {
            nova_kit::init(cx);
            nova_data::install(nova_data::testing::boot_fakes("access-default"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        new_on_claude_alone(&api);
        // The specimen: nothing chosen for every chat.
        let data = cx.update(|cx| cx.global::<nova_data::Data>().paths.data.clone());
        let _ = std::fs::remove_file(data.join("agent-settings.json"));
        assert_eq!(api.store.lock().unwrap().app_settings_explicit_permission(), None, "control: no mode chosen for every chat");
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::NewThread, nova_shell::Chrome::Mac));
        let draw = |cx: &mut gpui::VisualTestContext| {
            for _ in 0..3 {
                cx.update(|w, cx| w.draw(cx).clear(cx));
                cx.run_until_parked();
            }
        };
        draw(cx);
        let view = cx.update(|_, cx| crate::chat::thread("new", cx));
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        assert!(cx.debug_bounds("composer-new-model-name").is_some(), "control: the box names its model");
        assert!(cx.debug_bounds("composer-new-model-access").is_none(), "the box: the model words alone");
        let given = cx.update(|_, cx| (view.read(cx).picks_access(), super::super::turn::box_mode(cx)));
        assert_eq!(given, (true, Mode::Skip), "its turns are given Full access");
        cx.update(|w, cx| nova_kit::controls::composer::Composer::open_model(&composer, w, cx));
        cx.update(|_, cx| crate::pages::foundations::composer::shared_picker(cx).update(cx, |p, _| p.connected = None));
        draw(cx);
        assert!(cx.debug_bounds("model-menu").is_some(), "control: the picker is open");
        assert!(cx.debug_bounds("model-menu-access").is_none(), "the picker offers no access");
    }

    /// Contract change (the default-model order agreed Dec 3): with no pick kept and no Settings default, New starts on
    /// the first added provider's first listed model, the one its box names, and no longer on some Pilot's model (which
    /// a New thread never runs as). A kept pick still comes first. Was a_new_thread_with_no_pick_kept_starts_on_the_pilots_model.
    #[gpui::test]
    fn a_new_thread_with_no_pick_kept_starts_on_the_first_listed_model_not_a_pilots(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("new-pilot-default"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        new_on_claude_alone(&api);
        let (_, model, level) = second_model_and_level(&api);
        let draft = nova_data::sequence_core::teammates::Draft { name: "Lead".into(), agent: "claude".into(), model: Some(model.clone()), effort: Some(level.clone()), ..Default::default() };
        api.teammate_save(draft, None, None).expect("a Pilot");
        let reg = nova_data::Api::list_models();
        let first = reg.provider("claude").unwrap().models.first().unwrap().id.clone();
        assert_eq!(super::new_thread_model(&api), Some(("claude".to_string(), first.clone())), "the first listed, not the Pilot's");
        assert_eq!(super::new_thread_effort(&api, "claude", &model), None, "nothing at the Pilot's level");
        super::keep_new_thread_model(&api, "claude", &model, Some(&level));
        assert_eq!(super::new_thread_model(&api), Some(("claude".to_string(), model.clone())), "a kept pick comes first");
        assert_eq!(super::new_thread_effort(&api, "claude", &model).as_deref(), Some(level.as_str()), "at its kept level");
    }

    /// Text streams as smoothly as it can: a long live reply streams into rows of at most a paragraph past
    /// [`super::TAIL_SPLIT`], so a token lays out only the newest rows (10k deltas: 9.2 ms a token before, 1 ms after,
    /// headless); its work stays on its first row; no row starts inside a code fence; and at the turn's end it is one
    /// message with every word, in order.
    /// A Codex reply stored before the Oct 29 2026 dedupe (its deltas, then the whole text again) draws once; the same
    /// rows stored after it, and a short repeated token, draw as they are.
    #[test]
    fn a_codex_reply_stored_before_the_dedupe_draws_once() {
        use super::super::data::{Item, Span};
        let draw = |at: i64, deltas: &[&str]| {
            let mut b = super::Builder::new(false, nova_kit::icons::Mark::Lead);
            let mut items = vec![];
            for d in deltas {
                b.event(&mut items, &nova_data::serde_json::json!({ "type": "text", "delta": d }), at);
            }
            items.iter().map(|i| match i {
                Item::Message { body, .. } => body.iter().map(|s| match s { Span::Text(t) => t.to_string(), _ => String::new() }).collect::<String>(),
                _ => String::new(),
            }).collect::<String>()
        };
        let oct24 = 1_792_851_359_167;
        let echoed = ["I'll", " check", ".", "I'll check.", "Done", ".", "Done."];
        assert_eq!(draw(oct24, &echoed), "I'll check.Done.");
        assert_eq!(draw(super::CODEX_ECHO_BEFORE, &echoed), echoed.concat(), "a row stored after the dedupe is drawn");
        assert_eq!(draw(oct24, &["ha", "ha"]), "haha", "one repeated token is not an echo");
    }

    /// Nov 25 (`thread://child`): the step that opened a sub-thread shows the child's live state and last step, and only
    /// that step; a waiting child reads "Needs you" (the one phrase for what is held for the person).
    #[test]
    fn a_child_pulse_lands_on_the_step_that_opened_that_thread() {
        let step = |text: &str, opens: Option<i64>| super::super::data::Step { glyph: "arrow-right", text: text.to_string().into(), meta: None, running: false, failed: false, opens, call: None };
        let mut items = vec![Item::Activity {
            mark: nova_kit::icons::Mark::Lead,
            verb: "worked".into(),
            duration: "9s".into(),
            steps: vec![step("Opened a sub-thread", Some(7)), step("Opened a sub-thread", Some(8))],
            closing: None,
            collapsed: false,
            turn: None,
        }];
        let meta = |items: &[Item], k: usize| match &items[0] {
            Item::Activity { steps, .. } => steps[k].meta.as_ref().map(|m| m.to_string()),
            _ => unreachable!(),
        };
        assert!(super::child_pulse(&mut items, &nova_data::serde_json::json!({"parent": 1, "thread_id": 7, "state": "running", "step": {"kind": "term", "label": "Ran", "target": "cargo test"}})));
        assert_eq!(meta(&items, 0).as_deref(), Some("Ran cargo test"));
        assert_eq!(meta(&items, 1), None, "the other child's step is left alone");
        assert!(super::child_pulse(&mut items, &nova_data::serde_json::json!({"parent": 1, "thread_id": 7, "state": "waiting", "step": null})));
        assert_eq!(meta(&items, 0).as_deref(), Some("Needs you"));
        assert!(super::child_pulse(&mut items, &nova_data::serde_json::json!({"parent": 1, "thread_id": 8, "state": "running", "step": null})));
        assert_eq!(meta(&items, 1).as_deref(), Some("Running"));
        assert!(!super::child_pulse(&mut items, &nova_data::serde_json::json!({"parent": 1, "thread_id": 99, "state": "running", "step": null})), "a child with no step here changes nothing");
    }
    /// One turn once drew "Worked", "Worked", "Worked for 23s, 2 commands". The agent's steps, the Pilot's thread-tool
    /// calls and the words between them are one work row, its steps in order, with the turn's time; another Pilot's
    /// work, or work after a person's line, is not merged.
    #[test]
    fn one_turn_is_one_work_row_with_its_time() {
        use super::super::data::{mcp_activity, Item};
        use nova_kit::icons::Mark;
        let step = |text: &str| super::Step { glyph: "play", text: text.to_string().into(), meta: None, running: false, failed: false, opens: None, call: None };
        let work = |mark: Mark, d: &str, steps: Vec<super::Step>| Item::Activity { mark, verb: "worked".into(), duration: d.into(), steps, closing: None, collapsed: true, turn: None };
        let mut items = vec![
            Item::bubble("start a coding thread"),
            work(Mark::Lead, "", vec![step("Ran ls"), step("Looked up memory tree")]),
            mcp_activity(Mark::Lead, &["read the thread", "looked up memory"]),
            Item::line(Mark::Lead, "Opening it now."),
            mcp_activity(Mark::Lead, &["opened a sub-thread"]),
            work(Mark::Lead, "23s", vec![step("Ran cat a.html"), step("Ran ls -la")]),
            Item::line(Mark::Lead, "Started a coding thread."),
            Item::bubble("are you sure"),
            work(Mark::Lead, "4s", vec![step("Ran pwd")]),
        ];
        assert!(super::fold_work(&mut items));
        let rows: Vec<&Item> = items.iter().filter(|i| matches!(i, Item::Activity { .. })).collect();
        assert_eq!(rows.len(), 2, "one work row a turn: {items:?}");
        let Item::Activity { steps, duration, collapsed, .. } = rows[0] else { unreachable!() };
        let said: Vec<&str> = steps.iter().map(|s| s.text.as_ref()).collect();
        assert_eq!(said, ["Ran ls", "Looked up memory tree", "Read the thread", "Opening it now.", "Opened a sub-thread", "Ran cat a.html", "Ran ls -la"], "in order, the words between a thought, with the MCP duplicate folded into the detailed step");
        assert_eq!(duration.as_ref(), "23s", "the longest time of its parts");
        assert!(*collapsed, "folded");
        assert!(matches!(items.last(), Some(Item::Activity { duration, .. }) if duration.as_ref() == "4s"), "the next turn's own row");
        assert!(matches!(&items[2], Item::PilotLine { text, .. } if text.as_ref() == "Started a coding thread."), "the answer stays: {items:?}");
        // Another Pilot's work is its own row.
        let mut two = vec![work(Mark::Lead, "3s", vec![step("Ran a")]), work(Mark::Shipper, "2s", vec![step("Ran b")])];
        assert!(!super::fold_work(&mut two) && two.len() == 2);
    }

    /// A live Antigravity sequence: tool updates, Sequence's own activity rows (whose author
    /// marker is the same Pilot) and intermediate text. One turn stays one work row, the call's update coalesces, and
    /// no empty step ever leaves a bare chevron.
    #[test]
    fn antigravity_live_work_stays_one_nonempty_row() {
        use super::super::data::Item;
        use nova_kit::icons::Mark;
        let mut b = super::Builder::new(true, Mark::Lead);
        b.live = true;
        let mut items = vec![];
        let ev = |b: &mut super::Builder, items: &mut Vec<Item>, v: nova_data::serde_json::Value, at: i64| b.event(items, &v, at);
        ev(&mut b, &mut items, nova_data::serde_json::json!({"type":"step","kind":"tool","label":"Looked up memory","target":"","status":"running","id":"call_1"}), 10_000);
        // The stored activity row for the same Pilot marks the same speaker; it must not end the turn's work row.
        b.speak_as(Mark::Lead);
        ev(&mut b, &mut items, nova_data::serde_json::json!({"type":"step","kind":"tool","label":"Looked up memory","target":"","status":"done","id":"call_1"}), 11_000);
        ev(&mut b, &mut items, nova_data::serde_json::json!({"type":"text","delta":"Opening it now."}), 11_100);
        ev(&mut b, &mut items, nova_data::serde_json::json!({"type":"step","kind":"tool","label":"Opened a sub-thread","target":"","status":"done","id":"call_2"}), 12_000);
        // A malformed or empty activity carries no visible row at all.
        ev(&mut b, &mut items, nova_data::serde_json::json!({"type":"step","kind":"tool","label":"","target":"","status":"running","id":"call_empty"}), 12_100);
        ev(&mut b, &mut items, nova_data::serde_json::json!({"type":"done"}), 18_000);
        let rows: Vec<&Item> = items.iter().filter(|i| matches!(i, Item::Activity { .. })).collect();
        assert_eq!(rows.len(), 1, "one Worked row for the turn: {items:?}");
        let Item::Activity { steps, duration, .. } = rows[0] else { unreachable!() };
        let said: Vec<&str> = steps.iter().map(|s| s.text.as_ref()).collect();
        assert_eq!(said, ["Looked up memory", "Opening it now.", "Opened a sub-thread"], "{items:?}");
        assert!(steps.iter().all(|s| !s.text.trim().is_empty()), "no blank step rows: {items:?}");
        assert_eq!(duration.as_ref(), "8s");
    }


    /// No gaps above "Worked for 2s": stored or malformed rows whose steps are all blank are dropped
    /// before folding, so no bare chevron or wordless rail survives even when several empty groups arrive in a row.
    #[test]
    fn empty_work_rows_are_dropped_before_folding() {
        use super::super::data::Item;
        use nova_kit::icons::Mark;
        let empty = || Item::Activity { mark: Mark::Lead, verb: "worked".into(), duration: "1s".into(), steps: vec![super::Step { glyph: "wrench", text: " ".into(), meta: None, running: false, failed: false, opens: None, call: None }], closing: None, collapsed: false, turn: None };
        let full = || Item::Activity { mark: Mark::Lead, verb: "worked".into(), duration: "2s".into(), steps: vec![super::Step { glyph: "wrench", text: "Read the settings".into(), meta: None, running: false, failed: false, opens: None, call: None }], closing: None, collapsed: true, turn: None };
        let mut items = vec![empty(), empty(), full()];
        assert!(super::fold_work(&mut items));
        assert_eq!(items.len(), 1, "{items:?}");
        let Item::Activity { steps, duration, .. } = &items[0] else { unreachable!() };
        assert_eq!(steps.iter().map(|s| s.text.as_ref()).collect::<Vec<_>>(), ["Read the settings"]);
        assert_eq!(duration.as_ref(), "2s");
    }

    /// A finished turn's work row always says how long: from its first step to the turn's end, even for one step.
    #[test]
    fn a_work_row_with_one_step_still_says_how_long() {
        use super::super::data::Item;
        let mut b = super::Builder::new(true, nova_kit::icons::Mark::Lead);
        let mut items = vec![];
        let ev = |b: &mut super::Builder, items: &mut Vec<Item>, v: nova_data::serde_json::Value, at: i64| b.event(items, &v, at);
        ev(&mut b, &mut items, nova_data::serde_json::json!({ "type": "step", "kind": "term", "label": "Ran", "target": "ls", "status": "done" }), 10_000);
        ev(&mut b, &mut items, nova_data::serde_json::json!({ "type": "done" }), 15_400);
        assert!(matches!(&items[0], Item::Activity { duration, .. } if duration.as_ref() == "6s"), "{items:?}");
        assert_eq!(super::super::items::work_summary("").as_ref(), "Worked for 1s", "never a bare Worked");
    }

    /// "[[react:working]]I can see the project folder" was printed at the start of a
    /// Pilot's answer. The marker never shows, whole or split across streamed chunks, in a DM or a channel; text that
    /// only looks like one is let go once the next event settles it.
    #[test]
    fn a_reaction_marker_is_never_drawn_even_split_across_chunks() {
        use super::super::data::{Item, Span};
        let text = |items: &[Item]| -> String {
            items
                .iter()
                .map(|i| match i {
                    Item::Message { body, .. } => body.iter().map(|s| match s { Span::Text(t) => t.to_string(), _ => String::new() }).collect::<String>(),
                    Item::PilotLine { text, .. } => text.to_string(),
                    _ => String::new(),
                })
                .collect()
        };
        let draw = |dm: bool, deltas: &[&str]| {
            let strict = !deltas.concat().contains("[[1");
            let mut b = super::Builder::new(dm, nova_kit::icons::Mark::Lead);
            let mut items = vec![];
            for d in deltas {
                b.event(&mut items, &nova_data::serde_json::json!({ "type": "text", "delta": d }), 0);
                assert!(!strict || !text(&items).contains("[["), "no part of a marker shows while it streams: {:?}", text(&items));
            }
            b.event(&mut items, &nova_data::serde_json::json!({ "type": "done" }), 0);
            text(&items)
        };
        for dm in [true, false] {
            let want = "I can see the project folder, but it isn't a repo.";
            assert_eq!(draw(dm, &["[[react:working]]I can see the project folder, but it isn't a repo."]), want);
            assert_eq!(draw(dm, &["[[re", "act:wor", "king]", "]I can see the project folder", ", but it isn't a repo."]), want, "dm={dm}");
            assert_eq!(draw(dm, &["[", "[", "r", "e", "a", "c", "t", ":", "👍", "]", "]", "ok"]), "ok", "dm={dm}");
        }
        assert_eq!(draw(true, &["a list [[1, 2]] and [[re"]), "a list [[1, 2]] and [[re", "what only looks like a marker is let go");
    }

    /// As T3 Code: a coding thread's or a channel reply's words before each step are the work's own (a thought inside
    /// "Worked for"), so the folded reply shows only its answer and the opened work shows the words and the steps in
    /// their order. Before, every "Next I'll ..." paragraph stacked under the work row.
    #[test]
    fn a_replys_words_before_each_step_fold_into_its_work_and_only_the_answer_shows() {
        use super::super::data::{Item, Span};
        let mut b = super::Builder::new(false, nova_kit::icons::Mark::Lead);
        let mut items = vec![];
        let text = |d: &str| nova_data::serde_json::json!({ "type": "text", "delta": d });
        let step = |label: &str, target: &str| nova_data::serde_json::json!({ "type": "step", "kind": "read", "label": label, "target": target, "status": "done", "id": target });
        b.event(&mut items, &text("I'll read the map first."), 0);
        b.event(&mut items, &step("Read", "map.rs"), 1000);
        b.event(&mut items, &text("Now the tests."), 2000);
        b.event(&mut items, &step("Read", "map_test.rs"), 3000);
        b.event(&mut items, &text("The map is fine."), 4000);
        assert_eq!(items.len(), 1, "one reply: {items:?}");
        let Item::Message { body, work: Some(w), .. } = &items[0] else { panic!("a reply with its work: {:?}", items[0]) };
        let said: String = body.iter().map(|s| match s { Span::Text(t) => t.to_string(), _ => String::new() }).collect();
        assert_eq!(said.trim(), "The map is fine.", "only the answer shows folded");
        let rows: Vec<(&str, &str)> = w.steps.iter().map(|s| (s.glyph, s.text.as_ref())).collect();
        assert_eq!(rows, [("brain", "I'll read the map first."), (super::glyph("read"), "Read map.rs"), ("brain", "Now the tests."), (super::glyph("read"), "Read map_test.rs")], "opened, the words and steps in order");
    }

    #[test]
    fn a_long_live_reply_streams_in_rows_and_ends_as_one_message() {
        use super::super::data::{Item, Span};
        let text = |i: &Item| match i {
            Item::Message { body, .. } => body.iter().map(|s| match s { Span::Text(t) => t.to_string(), _ => String::new() }).collect::<String>(),
            _ => String::new(),
        };
        let mut b = super::Builder::new(false, nova_kit::icons::Mark::Lead);
        b.live = true;
        let mut items = vec![];
        let mut sent = String::new();
        for i in 0..3000 {
            let d = match i {
                _ if i % 40 == 39 => format!("word{i}.\n\n"),
                1500 => "```\nfn a() {}\n\n".to_string(),
                1501..=1599 => format!("let x{i} = 1;\n\n"),
                1600 => "```\n\n".to_string(),
                _ => format!("word{i} "),
            };
            sent.push_str(&d);
            b.event(&mut items, &nova_data::serde_json::json!({ "type": "text", "delta": d }), 0);
            if i == 1999 {
                b.event(&mut items, &nova_data::serde_json::json!({ "type": "step", "kind": "read", "label": "Read", "target": "a.rs", "status": "done" }), 0);
            }
        }
        assert!(items.len() > 10, "the reply streamed in rows: {}", items.len());
        let fence = items.iter().position(|i| text(i).contains("fn a()")).unwrap();
        assert!(text(&items[fence]).contains("let x1598"), "no row starts inside the code fence");
        assert!(items.iter().all(|i| text(i).len() < 2 * super::TAIL_SPLIT || text(i).contains("```")), "each row is about a paragraph past the split");
        assert!(matches!(&items[0], Item::Message { work: Some(_), .. }), "the work is on the first row");
        assert!(super::merge_tails(&mut items));
        assert_eq!(items.len(), 1, "one message at the turn's end");
        assert_eq!(text(&items[0]), sent, "every word, in order");
    }

    fn receipt() -> Receipt {
        Receipt {
            tool_calls: [("Read".to_string(), 2), ("Edit".to_string(), 1)].into(),
            scopes: ScopeCounts { read: 2, draft: 0, write: 1, send: 0 },
            asks: 2,
            allowed: 1,
            denied: 1,
            provider_switches: 1,
            files_written: vec!["a.rs".into(), "b.rs".into()],
            asked_by: None,
            whose: None,
        }
    }

    /// Every part shows when it has something, in one line.
    /// Contract change: the parts are set off by semicolons. The brand's copy rules keep the middle dot (U+00B7) out
    /// of the app, and this line still used it.
    #[test]
    fn the_receipt_line_names_each_part_that_has_something() {
        assert_eq!(super::receipt_line(&receipt()).as_deref(), Some("3 tool calls; Read 2, Write 1; asked 2, allowed 1, denied 1; 1 provider switch; 2 files"));
    }

    /// A part of zeros is left out, a lone call and a lone file read singular, and nothing at all has no line.
    #[test]
    fn the_receipt_line_leaves_out_zeros_and_an_empty_receipt() {
        assert_eq!(super::receipt_line(&Receipt::default()), None);
        let one = Receipt { tool_calls: [("Read".to_string(), 1)].into(), files_written: vec!["a.rs".into()], ..Receipt::default() };
        assert_eq!(super::receipt_line(&one).as_deref(), Some("1 tool call; 1 file"));
        let asked = Receipt { asks: 1, denied: 1, ..Receipt::default() };
        assert_eq!(super::receipt_line(&asked).as_deref(), Some("asked 1, denied 1"));
        let sends = Receipt { tool_calls: [("x".to_string(), 3)].into(), scopes: ScopeCounts { send: 3, draft: 1, ..Default::default() }, provider_switches: 2, ..Receipt::default() };
        assert_eq!(super::receipt_line(&sends).as_deref(), Some("3 tool calls; Draft 1, Send 3; 2 provider switches"));
    }

    /// The line says whose run it was first: your run, or a friend's. A friend's run says so even when it did nothing;
    /// a run of the person's own that did nothing still has no line.
    #[test]
    fn the_receipt_line_says_whose_run_it_was() {
        use nova_data::sequence_core::approval::Whose;
        let mine = Receipt { whose: Some(Whose::Yours), ..receipt() };
        assert_eq!(super::receipt_line(&mine).as_deref(), Some("your run; 3 tool calls; Read 2, Write 1; asked 2, allowed 1, denied 1; 1 provider switch; 2 files"));
        let theirs = Receipt { whose: Some(Whose::Friend), tool_calls: [("Read".to_string(), 1)].into(), ..Receipt::default() };
        assert_eq!(super::receipt_line(&theirs).as_deref(), Some("a friend's run; 1 tool call"));
        assert_eq!(super::receipt_line(&Receipt { whose: Some(Whose::Friend), ..Receipt::default() }).as_deref(), Some("a friend's run"));
        assert_eq!(super::receipt_line(&Receipt { whose: Some(Whose::Yours), ..Receipt::default() }), None);
    }

    /// Through the person's store: a thread with a logged call gets the receipt item, one with no log gets none.
    #[gpui::test]
    fn a_thread_with_a_logged_run_gets_a_receipt_item(cx: &mut gpui::TestAppContext) {
        use nova_data::sequence_core::event::{AgentEvent, StepKind, StepStatus};
        use nova_data::sequence_core::runlog::{self, RunLog};
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("run-receipt-item"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (t, root) = {
            let s = api.store.lock().unwrap();
            (s.create_thread("Run", "claude", None).unwrap(), s.runlog_root().map(|r| r.to_path_buf()).expect("the store keeps run logs"))
        };
        assert_eq!(super::receipt_item(&api, t), None, "no log, no line");
        let step = AgentEvent::Step { place: None, kind: StepKind::Tool, label: "Wrote".into(), target: "a.rs".into(), status: StepStatus::Running, id: None, detail: None, added: None, removed: None, patch: None, exit_code: None, output_hash: None, duration_ms: None, output: None, output_bytes: None, tool: None };
        RunLog::at(root).append(t, runlog::from_event("claude", &step).unwrap()).unwrap();
        assert_eq!(super::receipt_item(&api, t), Some(Item::Receipt("1 tool call; 1 file".into())));
    }

    use super::super::data::{self as data, Item, Who};
    use super::super::items::{link_route, Link};
    use super::super::ThreadView;
    use crate::real::thread_key;
    use gpui::{AppContext, Modifiers};
    use nova_data::sequence_core::groupchat::{chat_id_of, chat_turn_with};
    use nova_data::sequence_core::teammates::Teammate;
    use nova_data::sequence_core::AgentSpec;
    use nova_shell::Route;

    /// Ticket 1055 slice 2: a thread page reload (and the new-rows path) reads off the writer, so an agent holding
    /// the writer lock does not stall the chat page.
    #[gpui::test]
    fn a_thread_reload_completes_while_the_writer_lock_is_held(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("chat-reload-off-writer"), cx));
        cx.executor().allow_parking();
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            s.add_message(t, "user", "text", "start the checklist").unwrap();
            t
        };
        // The UI reader opens on its first read (taking the writer once for the path), as the sidebar does at boot.
        assert_eq!(api.thread_messages(t, None, None).unwrap().len(), 1);
        let writer = api.store.lock().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let ui = api.clone();
        std::thread::spawn(move || {
            let items = super::items_of(&ui, t, false, nova_kit::icons::Mark::Shipper);
            let mut more = Vec::new();
            super::tool_rows_after(&ui, t, &mut more, nova_kit::icons::Mark::Shipper, 0, 1);
            let _ = tx.send(texts(&items).contains("start the checklist"));
        });
        let got = rx.recv_timeout(std::time::Duration::from_secs(3));
        drop(writer);
        assert_eq!(got, Ok(true), "the thread reload waited on the writer");
    }

    /// 1056: a spawned member's row reads its sub-thread's state (`tool_row`) on the UI reader, not the writer.
    #[gpui::test]
    fn a_spawned_row_reads_its_child_thread_while_the_writer_lock_is_held(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("chat-spawned-off-writer"), cx));
        cx.executor().allow_parking();
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            let c = s.create_thread("Sub task", "claude", None).unwrap();
            let row = serde_json::json!({ "pilot": "", "agent": "claude", "thread": c, "name": "Scout", "task": "look around" });
            s.add_message(t, "assistant", "spawned", &row.to_string()).unwrap();
            t
        };
        assert_eq!(api.thread_messages(t, None, None).unwrap().len(), 1);
        let writer = api.store.lock().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let ui = api.clone();
        std::thread::spawn(move || {
            let _ = tx.send(super::items_of(&ui, t, false, nova_kit::icons::Mark::Shipper).len());
        });
        let got = rx.recv_timeout(std::time::Duration::from_secs(3));
        drop(writer);
        assert!(got.is_ok_and(|n| n > 0), "the spawned row's child read waited on the writer: {got:?}");
    }

    /// B10b: a Pilot DM whose thread holds "Agent default" reopens on it; no row falls back to the Pilot's model;
    /// a thread pick shows that pick.
    #[gpui::test]
    fn a_pilot_dm_reopens_on_agent_default_a_pick_or_the_pilots_model(cx: &mut gpui::TestAppContext) {
        use super::super::data::ChatSource;
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("chat-dm-default"), cx));
        cx.executor().allow_parking();
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        {
            let s = api.store.lock().unwrap();
            let m: Teammate = nova_data::serde_json::from_value(nova_data::serde_json::json!({ "id": "ada", "name": "Ada", "agent": "claude", "model": "claude-opus-4-5" })).unwrap();
            s.put_teammate(&m).unwrap();
        }
        let real = super::Real(api.clone());
        let id_of = || api.teammate_dm("ada".into(), None).unwrap()["thread_id"].as_i64().unwrap();
        let t = id_of();
        let own = real.thread("dm:ada");
        assert_eq!(own.real.as_ref().unwrap().model.as_deref(), Some("claude-opus-4-5"), "no row: the Pilot's model");
        api.turn_switch_model(t, "claude", "claude-sonnet-4-5", None).unwrap();
        let pick = real.thread("dm:ada");
        assert_eq!(pick.real.as_ref().unwrap().model.as_deref(), Some("claude-sonnet-4-5"), "a thread pick");
        api.turn_clear_model(t, "claude").unwrap();
        let def = real.thread("dm:ada");
        assert_eq!(def.real.as_ref().unwrap().model, None, "Agent default reopens as default");
        assert_ne!(def.model, own.model, "the chip is not the Pilot's model");
        assert!(super::super::dm::runs_on(&def).default, "the header says Agent default");
    }

    /// "@" offers only shown providers that are on and connected. A detected CLI the
    /// person never added (the planted Grok here) is not callable, and retired Gemini CLI is never listed.
    #[gpui::test]
    fn the_mention_list_offers_only_connected_agents(cx: &mut gpui::TestAppContext) {
        use super::super::data::ChatSource;
        cx.executor().allow_parking();
        let mut clis = nova_data::testing::fake_clis();
        let path = clis[0].path.clone();
        clis.push(nova_data::sequence_core::detect::DetectedCli { kind: "grok".into(), name: "Grok Build".into(), path: path.clone() });
        clis.push(nova_data::sequence_core::detect::DetectedCli { kind: "gemini".into(), name: "Gemini CLI".into(), path });
        cx.update(|cx| nova_data::install(nova_data::testing::boot_with_clis("mention-connected", clis), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        for (kind, name) in [("claude", "Claude Code"), ("codex", "Codex")] {
            api.accounts_use_default(kind, name, "default").expect("the person added the provider");
        }
        let kinds: Vec<String> = super::connected_agents(&api).into_iter().map(|(kind, _)| kind).collect();
        assert_eq!(kinds, ["claude".to_string(), "codex".to_string()], "connected and shown, in registry order");
        let names: Vec<String> = super::Real(api).mentions().into_iter().map(|m| m.name.to_string()).collect();
        assert!(names.iter().any(|n| n == "Claude Code") && names.iter().any(|n| n == "Codex"), "{names:?}");
        assert!(!names.iter().any(|n| n == "Grok Build"), "a detected but unconnected provider is not offered: {names:?}");
        assert!(!names.iter().any(|n| n == "Gemini CLI"), "retired Gemini CLI is never offered: {names:?}");
    }

    /// Contract change (calling sessions keeps "@" one consistent format; it once left threads out): "@" calls
    /// sessions again. Each thread is a Session row whose pick writes
    /// its chip, listed after the Pilots and before the settings, as Reason groups its rows; the workspace's people
    /// still come.
    #[gpui::test]
    fn the_mention_list_offers_people_pilots_then_sessions_then_settings(cx: &mut gpui::TestAppContext) {
        use super::super::data::ChatSource;
        use nova_data::sequence_core::teammates::Teammate;
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("mention-sessions"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let ada: Teammate = serde_json::from_value(serde_json::json!({ "id": "ada", "name": "Ada", "agent": "claude" })).unwrap();
        api.store.lock().unwrap().put_teammate(&ada).unwrap();
        let id = api.create_thread("Release checklist".into(), "claude".into(), None, None, None).unwrap();
        let list = super::Real(api).mentions();
        let at = |hint: &str| list.iter().position(|m| m.hint.as_ref() == hint).unwrap_or_else(|| panic!("a {hint} row: {list:?}"));
        let session = list.iter().position(|m| m.name.as_ref() == "Release checklist").unwrap_or_else(|| panic!("the thread is a session: {list:?}"));
        assert_eq!(list[session].hint.as_ref(), "Session");
        assert_eq!(list[session].insert.as_deref(), Some(super::super::refs::lane_token(&crate::real::thread_key(id), "Release checklist").as_str()), "a pick writes its chip");
        assert!(at("Pilot") < session && session < at("Setting"), "Pilots, then sessions, then settings: {list:?}");
        let friend = nova_data::peers::Friend { key: "k1".into(), name: "Ada Lovelace".into(), here: nova_data::peers::Here::Online, doing: String::new() };
        let people = super::person_mentions(&[friend]);
        assert_eq!(people.len(), 1);
        assert_eq!((people[0].name.as_ref(), people[0].hint.as_ref(), people[0].insert.is_none()), ("Ada Lovelace", "Person", true), "a person is called by name");
        assert!(matches!(&people[0].face, nova_kit::controls::composer::Face::Person { initials, .. } if initials.as_ref() == "AL"));
    }

    /// T53: "@" offers @all and @here first, then the Pilots and agents.
    #[gpui::test]
    fn the_mention_list_offers_all_and_here_first(cx: &mut gpui::TestAppContext) {
        use super::super::data::ChatSource;
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("mention-all-here"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let names: Vec<String> = super::Real(api).mentions().iter().map(|m| m.name.to_string()).collect();
        assert_eq!(names[..2], ["all".to_string(), "here".to_string()], "{names:?}");
    }

    fn mcp_scope(thread_id: i64) -> nova_data::sequence_core::threadtools::Scope {
        nova_data::sequence_core::threadtools::Scope { thread_id, pilot: "mate:ada".into(), read_only: false, on_its_own: false }
    }

    fn texts(items: &[Item]) -> String {
        format!("{items:?}")
    }

    /// Nova MCP slice 2: with the thread open in a window, a post written by `seqd mcp thread` (a second connection to
    /// the same store, as the separate process has) appears as soon as the app hears `thread://tools`, without reopening.
    #[gpui::test]
    fn a_post_through_seqd_mcp_thread_appears_in_the_open_thread_without_a_reload(cx: &mut gpui::TestAppContext) {
        use nova_data::sequence_core::threadtools::Post;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("chat-mcp-live"), cx);
        });
        cx.executor().allow_parking();
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (t, db) = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            s.add_message(t, "user", "text", "start the checklist").unwrap();
            (t, s.db_path().unwrap())
        };
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(t)), cx));
        // `seqd mcp thread`'s own connection writes the post and its activity row, then tells the app the rows.
        let seqd = nova_data::sequence_core::Store::open(&db).unwrap();
        let before = seqd.thread_max_id(t).unwrap();
        seqd.tool_thread_post(&mcp_scope(t), Post::Message("Ada here: checklist started".into())).unwrap();
        let upto = seqd.thread_max_id(t).unwrap();
        cx.run_until_parked();
        assert!(!view.read_with(cx, |v, _| texts(&v.model.items)).contains("Ada here"), "not drawn before the app hears it");
        api.live.get().unwrap().thread_tools_changed(t, before, upto);
        cx.run_until_parked();
        let items = view.read_with(cx, |v, _| v.model.items.clone());
        assert!(items.iter().any(|i| matches!(i, Item::Message { who: Who::Pilot(_), .. }) && texts(std::slice::from_ref(i)).contains("Ada here: checklist started")), "{items:?}");
        assert!(items.iter().any(|i| matches!(i, Item::Activity { verb, .. } if verb.as_ref() == "used the thread tools")), "the activity row: {items:?}");
    }

    /// Genui slice 7a: a goal a Pilot sets through `seqd mcp thread`'s `goal_set` shows in the open thread's tray as soon
    /// as the app hears `thread://tools`, without reopening.
    #[gpui::test]
    fn a_goal_set_through_seqd_mcp_thread_fills_the_open_threads_tray(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("chat-mcp-goal"), cx);
        });
        cx.executor().allow_parking();
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (t, db) = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            s.add_message(t, "user", "text", "ship the signup form").unwrap();
            (t, s.db_path().unwrap())
        };
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(t)), cx));
        let seqd = nova_data::sequence_core::Store::open(&db).unwrap();
        let before = seqd.thread_max_id(t).unwrap();
        seqd.tool_goal_set(&mcp_scope(t), "Signup form live", vec![]).unwrap();
        let upto = seqd.thread_max_id(t).unwrap();
        cx.run_until_parked();
        assert!(!format!("{:?}", view.read_with(cx, |v, _| v.model.goal.clone())).contains("Signup form live"), "not before the app hears it");
        api.live.get().unwrap().thread_tools_changed(t, before, upto);
        cx.run_until_parked();
        let goal = format!("{:?}", view.read_with(cx, |v, _| v.model.goal.clone()));
        assert!(goal.contains("Signup form live"), "the tray shows the goal: {goal}");
    }

    /// Genui slice 8: a shown card's say action sends its words as the person's message in that thread.
    #[gpui::test]
    fn a_cards_say_action_sends_its_words_as_the_persons_message(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("chat-card-say"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            s.add_message(t, "user", "text", "how is the launch").unwrap();
            let w = nova_data::serde_json::json!({"type": "widget", "kind": "checklist", "data": {"title": "Launch",
                "items": [{"label": "Copy", "state": "done"}], "action": {"label": "Ship it", "say": "Ship the launch page."}}});
            s.add_message(t, "agent", "widget", &w.to_string()).unwrap();
            t
        };
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(t)), cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let ix = view.read_with(cx, |v, _| v.model.items.iter().position(|i| matches!(i, Item::Card { .. }))).expect("the card");
        let button = cx.debug_bounds(Box::leak(format!("shown-action-{ix}").into_boxed_str())).expect("the card's one button");
        cx.simulate_click(button.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        let items = view.read_with(cx, |v, _| v.model.items.clone());
        assert!(texts(&items[ix + 1..]).contains("Ship the launch page."), "said as the person, after the card: {items:?}");
    }

    /// Up in a thread's empty box recalls the person's own last prompt (T3 Code's prompt history): never a member's
    /// line, an agent's reply or an auto-continue, and a prompt sent twice in a row once.
    #[gpui::test]
    fn up_in_a_threads_empty_box_recalls_their_own_last_prompt(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("chat-prompt-history"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Fix the build", "claude", None).unwrap();
            s.add_message(t, "user", "text", "fix the nightly build").unwrap();
            s.add_message(t, "assistant", "text", "Fixed.").unwrap();
            s.add_message(t, "user", "text", nova_data::seq_shell::chat::AUTO_CONTINUE).unwrap();
            s.add_message_by(t, "user", "text", "I can take the docs", Some("bo")).unwrap();
            s.add_message(t, "user", "text", "now the docs").unwrap();
            s.add_message(t, "user", "text", "now the docs").unwrap();
            t
        };
        assert_eq!(crate::chat::real::own_prompts(&api, t), vec!["fix the nightly build".to_string(), "now the docs".to_string()]);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(t)), cx));
        cx.run_until_parked();
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        cx.update(|w, cx| {
            let f = composer.read(cx).area.read(cx).focus_handle_ref().clone();
            w.focus(&f, cx);
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("up");
        assert_eq!(composer.read_with(cx, |c, cx| c.text(cx)), "now the docs");
        cx.simulate_keystrokes("up");
        assert_eq!(composer.read_with(cx, |c, cx| c.text(cx)), "fix the nightly build");
        cx.simulate_keystrokes("down down");
        assert_eq!(composer.read_with(cx, |c, cx| c.text(cx)), "");
    }

    /// Copy message (T3 Code's MessageCopyButton): hovering a reply slots out Copy; a click puts its words on the
    /// clipboard and the button shows a check for a moment.
    #[gpui::test]
    fn hovering_a_reply_offers_copy_and_it_copies_the_words(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("chat-copy-message"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Fix the build", "claude", None).unwrap();
            s.add_message(t, "user", "text", "is the nightly green?").unwrap();
            s.add_message(t, "assistant", "text", "The nightly build is green.").unwrap();
            t
        };
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(t)), cx));
        cx.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(800.)));
        cx.run_until_parked();
        let items = view.read_with(cx, |v, _| v.model.items.clone());
        let ix = items.iter().position(|i| texts(std::slice::from_ref(i)).contains("nightly build is green")).expect("the reply");
        let row = cx.debug_bounds(Box::leak(format!("msg-row-{ix}").into_boxed_str())).expect("the reply's row");
        cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::none());
        for _ in 0..30 {
            cx.executor().advance_clock(std::time::Duration::from_millis(16));
            cx.run_until_parked();
            cx.update(|w, cx| w.draw(cx).clear(cx));
        }
        let copy = cx.debug_bounds(Box::leak(format!("copy-{ix}").into_boxed_str())).expect("Copy slots out on hover");
        cx.simulate_mouse_move(copy.center(), None, gpui::Modifiers::none());
        cx.simulate_click(copy.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        let pasted = cx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text()));
        assert_eq!(pasted.as_deref(), Some("The nightly build is green."));
        assert!(super::super::reactions::just_copied(ix), "the button shows the check");
    }

    /// Share-thread S3: a member's line in a shared thread's chat is kept in the owner's thread under the member's
    /// name, drawn at once in the open thread (no reload), and kept once however often the log replays it.
    #[gpui::test]
    fn a_members_line_in_a_shared_thread_shows_under_their_name_without_a_reload(cx: &mut gpui::TestAppContext) {
        use nova_data::seq_shell::peers::commands::keep_shared_line;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("chat-share-line"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (t, chat) = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Fix the build", "claude", None).unwrap();
            s.add_message(t, "user", "text", "the nightly is red").unwrap();
            (t, s.ensure_thread_chat(t).unwrap())
        };
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(t)), cx));
        cx.run_until_parked();
        let kept = keep_shared_line(&api.store.lock().unwrap(), &chat, 7, "bo", "Bo Lindqvist", "I can take the docs").expect("kept");
        assert_eq!(kept.0, t);
        assert!(keep_shared_line(&api.store.lock().unwrap(), &chat, 7, "bo", "Bo Lindqvist", "I can take the docs").is_none(), "a replay keeps nothing twice");
        assert!(keep_shared_line(&api.store.lock().unwrap(), "c2", 8, "bo", "Bo", "hi").is_none(), "a chat that is not a thread's");
        api.live.get().unwrap().thread_tools_changed(kept.0, kept.1, kept.2);
        cx.run_until_parked();
        let items = view.read_with(cx, |v, _| v.model.items.clone());
        let theirs = items.iter().filter(|i| matches!(i, Item::Message { who: Who::Person { name, .. }, .. } if name.as_ref() == "Bo Lindqvist")).count();
        assert_eq!(theirs, 1, "{items:?}");
        assert!(texts(&items).contains("I can take the docs"));
        // Opened again, the thread reads the same line from the store under the same name.
        let (again, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(t)), cx));
        cx.run_until_parked();
        let items = again.read_with(cx, |v, _| v.model.items.clone());
        assert!(items.iter().any(|i| matches!(i, Item::Message { who: Who::Person { name, .. }, .. } if name.as_ref() == "Bo Lindqvist")), "{items:?}");
    }

    /// A side thread's line keeps its token and dollar cost out of the channel row even once the store has a report
    /// for it; the report stays in the item's data for the thread itself.
    #[gpui::test]
    fn a_session_line_keeps_what_its_side_thread_used_out_of_the_row(cx: &mut gpui::TestAppContext) {
        use nova_data::sequence_core::threadtools::Spawned;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("chat-session-used"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (t, sub) = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            let sub = s.create_thread_as("Compare plans", "codex", Some(t), "chat", None).unwrap();
            let spawned = Spawned { pilot: "codex".into(), name: "Codex".into(), agent: "codex".into(), task: "Compare plans".into(), thread_id: sub, handle: "task-1".into() };
            s.note_spawned(&mcp_scope(t), &spawned).unwrap();
            (t, sub)
        };
        let used = |cx: &mut gpui::TestAppContext| {
            let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(t)), cx));
            cx.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(800.)));
            cx.run_until_parked();
            let items = view.read_with(cx, |v, _| v.model.items.clone());
            let ix = items.iter().position(|i| matches!(i, Item::Session { .. })).expect("the session line");
            let drawn = cx.debug_bounds(Box::leak(format!("session-line-{ix}-used").into_boxed_str())).is_some();
            let Item::Session { used, .. } = &items[ix] else { unreachable!() };
            (used.as_ref().map(|u| u.to_string()), drawn)
        };
        assert_eq!(used(cx), (None, false), "no report yet, nothing said");
        {
            let s = api.store.lock().unwrap();
            s.add_thread_spend(sub, 84_000, 2_400, Some(410_000)).unwrap();
        }
        assert_eq!(used(cx), (Some("86K tokens, $0.41".to_string()), false), "the cost stays in the data, never on the channel row");
    }

    /// docs/genui-plan.md slice 3a: a form card draws as one question a field; Send on a page shows the next field with
    /// no pick, and on the last stores the whole form as one answer and says it as the person's message. Read back, the
    /// fields are answered.
    #[gpui::test]
    fn a_form_pages_its_fields_and_stores_one_answer(cx: &mut gpui::TestAppContext) {
        use nova_data::sequence_core::threadtools::Post;
        // The last answer starts the person's turn on the runtime's thread: the scheduler is told real threads run here.
        cx.executor().allow_parking();
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("chat-form-card"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let fields = nova_data::serde_json::json!([
            {"id": "plan", "label": "Which plan?", "type": "pick", "options": ["Pro", "Team"]},
            {"id": "now", "label": "Ship today?", "type": "toggle"},
        ]);
        let (t, ask) = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            let post = Post::Card { kind: "form".into(), title: "Before I ship".into(), body: "".into(), options: vec![], fields };
            let ask = s.tool_thread_post(&mcp_scope(t), post).unwrap()["message_id"].as_i64().unwrap();
            (t, ask)
        };
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(t)), cx));
        // Contract change: only a Pilot chat and a coding thread dock a question; this stored thread
        // is a coding thread.
        view.update(cx, |v, _| v.coding = true);
        let at = |title: &str, v: &ThreadView| v.model.items.iter().position(|i| matches!(i, Item::PilotLine { question: Some(q), .. } if q.title.as_ref() == title));
        let (plan, now) = view.read_with(cx, |v, _| (at("Which plan?", v).expect("the pick field"), at("Ship today?", v).expect("the toggle field")));
        view.read_with(cx, |v, _| assert_eq!(v.docked_question(), Some(plan), "the first field waits in the dock"));
        view.update(cx, |v, cx| {
            v.answer(plan, 1, cx);
            v.send_answer(plan, cx);
        });
        assert_eq!(api.store.lock().unwrap().form_answers_of(t, ask).unwrap(), None, "one field picked: nothing stored");
        view.read_with(cx, |v, _| assert_eq!(v.docked_question(), Some(now), "the next field shows"));
        view.update(cx, |v, cx| {
            v.answer(now, 0, cx);
            v.send_answer(now, cx);
        });
        let stored = api.store.lock().unwrap().form_answers_of(t, ask).unwrap();
        assert_eq!(stored, Some(nova_data::serde_json::json!({"plan": "Team", "now": true})));
        view.read_with(cx, |v, _| assert_eq!(v.docked_question(), None, "answered: the dock is empty"));
        view.read_with(cx, |v, _| {
            let said = v.model.items.iter().any(|i| matches!(i, Item::Message { who, .. } if !matches!(who, Who::Pilot(_))) && format!("{i:?}").contains("Which plan?: Team") && format!("{i:?}").contains("Ship today?: Yes"));
            assert!(said, "the answer is the person's message: {:?}", v.model.items.last());
        });
        let again = super::items_of(&api, t, false, nova_kit::icons::Mark::Shipper);
        let picked: Vec<_> = again.iter().filter_map(|i| match i { Item::PilotLine { question: Some(q), .. } => Some((q.title.to_string(), q.picked)), _ => None }).collect();
        assert_eq!(picked, [("Which plan?".to_string(), Some(1)), ("Ship today?".to_string(), Some(0))]);
    }

    /// docs/genui-plan.md slice 5a: Claude's own question tool, waiting as an approval, draws as our question in the
    /// dock with its choices, never as Allow, Always allow and Deny; any other tool's approval is unchanged.
    #[gpui::test]
    fn a_vendor_question_draws_as_our_question_not_an_approval(cx: &mut gpui::TestAppContext) {
        use super::super::data::ChatSource as _;
        use super::super::items::is_approval;
        use nova_data::serde_json::{json, Value};
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
        });
        let ask = |tool: &str, input: Value| json!({"type": "approval", "id": "ap7", "label": "Ask", "tool": tool, "input": input});
        let input = json!({"questions": [{"question": "Which plan?", "options": [{"label": "Pro"}, {"label": "Team"}]}]});
        let draw = |v: &Value| {
            let (mut b, mut items) = (super::Builder::new(true, nova_kit::icons::Mark::Lead), vec![]);
            b.live = true;
            b.event(&mut items, v, 0);
            items
        };
        let question = |items: &[Item]| match items.first() {
            Some(Item::PilotLine { question: Some(q), .. }) => q.clone(),
            other => panic!("a question: {other:?}"),
        };
        let asked = draw(&ask("AskUserQuestion", input));
        let q = question(&asked);
        assert_eq!((q.title.as_ref(), q.options.iter().map(|o| o.0.to_string()).collect::<Vec<_>>()), ("Which plan?", vec!["Pro".to_string(), "Team".to_string()]));
        assert!(!is_approval(&q) && q.other.as_ref() == "form:ap7:pick:q0", "{q:?}");
        assert!(is_approval(&question(&draw(&ask("Bash", json!({"command": "ls"}))))), "another tool's approval is unchanged");
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::Fixtures.thread("dm:Lead"), cx));
        view.update(cx, |v, cx| {
            v.set_items(asked);
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("question-dock").is_some() && cx.debug_bounds("q-opt-0-1").is_some(), "it waits in the dock with its choices");
    }

    /// docs/genui-plan.md slice 5b: a vendor question's Send answers the CLI and never speaks as the person. With its
    /// run gone the answer has nowhere to go: no message, nothing stored, the question still waits. (The answer that
    /// does go back is locked in seq-shell: a_vendor_asks_answers_ride_its_allow_and_say_nothing_in_the_thread.)
    #[gpui::test]
    fn a_vendor_questions_send_never_speaks_as_the_person(cx: &mut gpui::TestAppContext) {
        use nova_data::serde_json::json;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("chat-vendor-send"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t = api.store.lock().unwrap().create_thread("Launch", "claude", None).unwrap();
        let input = json!({"questions": [{"question": "Which plan?", "options": [{"label": "Pro"}, {"label": "Team"}]}]});
        let asked = super::vendor_ask(nova_kit::icons::Mark::Lead, "AskUserQuestion", Some(&input), "ap7").expect("our card");
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(t)), cx));
        // Contract change: only a Pilot chat and a coding thread dock a question; this stored thread
        // is a coding thread.
        view.update(cx, |v, _| v.coding = true);
        let before = view.update(cx, |v, cx| {
            v.set_items(asked);
            v.answer(0, 1, cx);
            v.send_answer(0, cx);
            v.model.items.len()
        });
        view.read_with(cx, |v, _| {
            assert_eq!(v.model.items.len(), before, "no message as the person: {:?}", v.model.items.last());
            assert_eq!(v.docked_question(), Some(0), "unanswered, it still waits");
        });
        assert!(api.store.lock().unwrap().messages(t, 0, 100).unwrap().is_empty(), "nothing is stored in the thread");
    }

    /// The Ask tray's chat box: words typed while a pick field waits answer it in place of a choice
    /// (they win over a row picked before), a blank send takes what is picked, and the form is stored with the words
    /// as that field's answer and reads back answered.
    #[gpui::test]
    fn a_pick_answered_in_the_persons_own_words_is_stored(cx: &mut gpui::TestAppContext) {
        use nova_data::sequence_core::threadtools::Post;
        use nova_kit::controls::ComposerEvent;
        // The last answer starts the person's turn on the runtime's thread: the scheduler is told real threads run here.
        cx.executor().allow_parking();
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("chat-form-own-words"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let fields = nova_data::serde_json::json!([
            {"id": "plan", "label": "Which plan?", "type": "pick", "options": ["Pro", "Team"]},
            {"id": "pages", "label": "Which pages?", "type": "picks", "options": ["Home", "Blog"]},
        ]);
        let (t, ask) = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            let post = Post::Card { kind: "form".into(), title: "Before I ship".into(), body: "".into(), options: vec![], fields };
            let ask = s.tool_thread_post(&mcp_scope(t), post).unwrap()["message_id"].as_i64().unwrap();
            (t, ask)
        };
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(t)), cx));
        view.update(cx, |v, _| v.coding = true);
        let at = |title: &str, v: &ThreadView| v.model.items.iter().position(|i| matches!(i, Item::PilotLine { question: Some(q), .. } if q.title.as_ref() == title));
        let (plan, pages) = view.read_with(cx, |v, _| (at("Which plan?", v).expect("the pick field"), at("Which pages?", v).expect("the picks field")));
        let send = |text: &str, cx: &mut gpui::VisualTestContext| {
            view.update(cx, |v, cx| v.on_composer(&ComposerEvent::Send { text: text.into(), attachments: vec![] }, cx));
            cx.run_until_parked();
        };
        send("", cx);
        view.read_with(cx, |v, _| assert_eq!(v.docked_question(), Some(plan), "control: blank with nothing picked answers nothing"));
        view.update(cx, |v, cx| v.answer(plan, 1, cx));
        send(" Enterprise ", cx);
        view.read_with(cx, |v, _| assert_eq!(v.docked_question(), Some(pages), "the words answered the pick: the next field shows"));
        assert_eq!(api.store.lock().unwrap().form_answers_of(t, ask).unwrap(), None, "one field answered: nothing stored");
        view.update(cx, |v, cx| v.form_toggle(pages, "Home".into(), cx));
        let held = hold_the_runtime();
        send("", cx);
        drop(held);
        turn_ends(&view, cx);
        let stored = api.store.lock().unwrap().form_answers_of(t, ask).unwrap();
        assert_eq!(stored, Some(nova_data::serde_json::json!({"plan": "Enterprise", "pages": ["Home"]})));
        view.read_with(cx, |v, _| assert_eq!(v.docked_question(), None, "answered: the tray is gone"));
        let again = super::items_of(&api, t, false, nova_kit::icons::Mark::Shipper);
        let read: Vec<_> = again.iter().filter_map(|i| match i { Item::PilotLine { question: Some(q), .. } => Some((q.options[0].0.to_string(), q.picked)), _ => None }).collect();
        assert_eq!(read, [("Enterprise".to_string(), Some(0)), ("Home".to_string(), Some(0))], "the words read back as the pick's answer");
    }

    /// The Ask tray answers by hand. A click on a tray row picks it and leaves the keys in
    /// the chat box, so Enter answers with it (the row kept them, and Enter took the pick off again); words typed next
    /// and a click on the send circle answer the next field in their own place. The store keeps both for the Pilot
    /// that asked.
    #[gpui::test]
    fn a_clicked_row_and_typed_words_answer_the_tray_in_the_store(cx: &mut gpui::TestAppContext) {
        use nova_data::sequence_core::threadtools::Post;
        // The last answer starts the person's turn on the runtime's thread: the scheduler is told real threads run here.
        cx.executor().allow_parking();
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("chat-tray-by-hand"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let fields = nova_data::serde_json::json!([
            {"id": "plan", "label": "Which plan?", "type": "pick", "options": ["Pro", "Team"]},
            {"id": "contact", "label": "Which contact field?", "type": "pick", "options": ["Email", "Both"]},
        ]);
        let (t, ask) = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            let post = Post::Card { kind: "form".into(), title: "Before I ship".into(), body: "".into(), options: vec![], fields };
            let ask = s.tool_thread_post(&mcp_scope(t), post).unwrap()["message_id"].as_i64().unwrap();
            (t, ask)
        };
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(t)), cx));
        view.update_in(cx, |v, window, cx| {
            v.coding = true;
            v.composer.update(cx, |c, cx| c.focus(window, cx));
            cx.notify();
        });
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        };
        let at = |cx: &mut gpui::VisualTestContext, sel: String| cx.debug_bounds(Box::leak(sel.clone().into_boxed_str())).unwrap_or_else(|| panic!("{sel} is not drawn")).center();
        let field = |title: &str, v: &ThreadView| v.model.items.iter().position(|i| matches!(i, Item::PilotLine { question: Some(q), .. } if q.title.as_ref() == title)).expect("the field");
        let (plan, contact, key) = view.read_with(cx, |v, _| (field("Which plan?", v), field("Which contact field?", v), v.model.key.clone()));
        let stored = || api.store.lock().unwrap().form_answers_of(t, ask).unwrap();
        draw(cx);
        view.read_with(cx, |v, _| assert_eq!((v.docked_question(), v.answers.get(&plan)), (Some(plan), None), "control: the first field waits, nothing picked"));
        // A click on the second row, then Enter with the box empty.
        let team = at(cx, format!("q-opt-{plan}-1"));
        cx.simulate_click(team, gpui::Modifiers::none());
        draw(cx);
        view.read_with(cx, |v, _| assert_eq!(v.answers.get(&plan), Some(&1), "the click picked Team"));
        cx.simulate_keystrokes("enter");
        draw(cx);
        view.read_with(cx, |v, _| assert_eq!(v.docked_question(), Some(contact), "Enter answered with the pick: the next field shows"));
        assert_eq!(stored(), None, "one field answered: nothing stored yet");
        // The person's own words, typed with no click on the box and sent with the send circle.
        cx.simulate_keystrokes("p h o n e");
        view.read_with(cx, |v, cx| assert_eq!(v.composer.read(cx).text(cx), "phone", "the keys typed into the chat box"));
        let send = at(cx, format!("composer-{key}-send-slot"));
        cx.simulate_click(send, gpui::Modifiers::none());
        draw(cx);
        assert_eq!(stored(), Some(nova_data::serde_json::json!({"plan": "Team", "contact": "phone"})), "the clicked row and the typed words are the answers kept");
        view.read_with(cx, |v, _| assert_eq!(v.docked_question(), None, "answered: the tray is gone"));
    }

    /// docs/genui-plan.md slice 3b: a several-picks field toggles its choices and a short-text field takes what the chat
    /// box sends; an empty page does not move on. Stored once, in the choices' own order, and read back answered.
    #[gpui::test]
    fn a_form_takes_several_picks_and_typed_words(cx: &mut gpui::TestAppContext) {
        use nova_data::sequence_core::threadtools::Post;
        use nova_kit::controls::ComposerEvent;
        // The last answer starts the person's turn on the runtime's thread: the scheduler is told real threads run here.
        cx.executor().allow_parking();
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("chat-form-picks"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let fields = nova_data::serde_json::json!([
            {"id": "pages", "label": "Which pages?", "type": "picks", "options": ["Home", "Blog", "Docs"]},
            {"id": "name", "label": "Name the release", "type": "text"},
        ]);
        let (t, ask) = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            let post = Post::Card { kind: "form".into(), title: "Before I ship".into(), body: "".into(), options: vec![], fields };
            let ask = s.tool_thread_post(&mcp_scope(t), post).unwrap()["message_id"].as_i64().unwrap();
            (t, ask)
        };
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(t)), cx));
        // Contract change: only a Pilot chat and a coding thread dock a question; this stored thread
        // is a coding thread.
        view.update(cx, |v, _| v.coding = true);
        let at = |title: &str, v: &ThreadView| v.model.items.iter().position(|i| matches!(i, Item::PilotLine { question: Some(q), .. } if q.title.as_ref() == title));
        let (pages, name) = view.read_with(cx, |v, _| (at("Which pages?", v).expect("the picks field"), at("Name the release", v).expect("the text field")));
        view.update(cx, |v, cx| v.send_answer(pages, cx));
        view.read_with(cx, |v, _| assert_eq!(v.docked_question(), Some(pages), "nothing picked: the page stays"));
        view.update(cx, |v, cx| {
            for choice in ["Docs", "Blog", "Home", "Blog"] {
                v.form_toggle(pages, choice.into(), cx);
            }
            v.send_answer(pages, cx);
        });
        view.read_with(cx, |v, _| assert_eq!(v.docked_question(), Some(name), "the text field shows"));
        // The chat box asks the field's question while it waits, and Next follows the box: live only with words in it.
        let says = |cx: &mut gpui::VisualTestContext| {
            cx.run_until_parked();
            view.read_with(cx, |v, cx| (v.composer.read(cx).area.read(cx).placeholder().to_string(), v.box_empty))
        };
        let own = view.read_with(cx, |v, _| v.model.placeholder.to_string());
        assert_eq!(says(cx), ("Name the release".to_string(), true));
        view.update(cx, |v, cx| v.composer.update(cx, |c, cx| c.set_text("Au", cx)));
        assert_eq!(says(cx), ("Name the release".to_string(), false));
        view.update(cx, |v, cx| v.composer.update(cx, |c, cx| c.set_text("", cx)));
        assert!(says(cx).1);
        view.update(cx, |v, cx| v.send_answer(name, cx));
        assert_eq!(api.store.lock().unwrap().form_answers_of(t, ask).unwrap(), None, "no words typed: nothing stored");
        view.update(cx, |v, cx| v.on_composer(&ComposerEvent::Send { text: " Aurora ".into(), attachments: vec![] }, cx));
        let stored = api.store.lock().unwrap().form_answers_of(t, ask).unwrap();
        assert_eq!(stored, Some(nova_data::serde_json::json!({"pages": ["Home", "Docs"], "name": "Aurora"})));
        view.read_with(cx, |v, _| assert_eq!(v.docked_question(), None, "answered: the dock is empty"));
        assert_eq!(says(cx).0, own, "answered: the box says its own words again");
        let again = super::items_of(&api, t, false, nova_kit::icons::Mark::Shipper);
        let read: Vec<_> = again.iter().filter_map(|i| match i { Item::PilotLine { question: Some(q), .. } => Some((q.options[0].0.to_string(), q.picked)), _ => None }).collect();
        assert_eq!(read, [("Home, Docs".to_string(), Some(0)), ("Aurora".to_string(), Some(0))]);
    }

    /// Nova MCP slice 2: cards posted through `thread_post` draw as the kit card they name (question, approval, answer),
    /// a subagent `agent_spawn` started joins with a Working dot while its sub-thread runs, and a pick on an
    /// `approval_ask` card is stored for the Pilot waiting on it.
    #[gpui::test]
    fn tool_cards_draw_as_kit_cards_a_spawned_member_works_and_an_ask_pick_is_stored(cx: &mut gpui::TestAppContext) {
        use nova_data::sequence_core::threadtools::{Post, Spawned};
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("chat-mcp-cards"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let card = |kind: &str, title: &str, body: &str, options: &[&str]| Post::Card { kind: kind.into(), title: title.into(), body: body.into(), options: options.iter().map(|o| o.to_string()).collect(), fields: Default::default() };
        let (t, sub, ask) = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            s.tool_thread_post(&mcp_scope(t), card("question", "Which plan names?", "", &["Pro", "Team"])).unwrap();
            s.tool_thread_post(&mcp_scope(t), card("approval", "Publish the page?", "", &[])).unwrap();
            s.tool_thread_post(&mcp_scope(t), card("answer", "The signup page is right.", "- https://example.com/signup\nNext: ship it", &[])).unwrap();
            let sub = s.create_thread_as("Compare plans", "codex", Some(t), "chat", None).unwrap();
            s.set_status(sub, "running").unwrap();
            let spawned = Spawned { pilot: "codex".into(), name: "Codex".into(), agent: "codex".into(), task: "Compare plans".into(), thread_id: sub, handle: "task-1".into() };
            s.note_spawned(&mcp_scope(t), &spawned).unwrap();
            let ask = s.tool_approval_ask(&mcp_scope(t), "Ship today?", &["Ship".into(), "Hold".into()]).unwrap()["ask_id"].as_i64().unwrap();
            (t, sub, ask)
        };
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(t)), cx));
        let items = view.read_with(cx, |v, _| v.model.items.clone());
        let question = |title: &str| items.iter().find_map(|i| match i { Item::PilotLine { question: Some(q), .. } if q.title.as_ref() == title => Some(q.clone()), _ => None });
        let q = question("Which plan names?").expect("the question card");
        assert_eq!(q.options.iter().map(|o| o.0.to_string()).collect::<Vec<_>>(), ["Pro", "Team"]);
        let a = question("Publish the page?").expect("the approval card");
        assert_eq!(a.options.iter().map(|o| o.0.to_string()).collect::<Vec<_>>(), ["Approve", "Deny"]);
        let answer = items.iter().find_map(|i| match i { Item::Message { who: Who::Pilot(_), body, .. } => Some(body.iter().map(|s| match s { data::Span::Text(x) => x.to_string(), _ => String::new() }).collect::<String>()), _ => None }).expect("the answer post");
        assert!(nova_data::sequence_core::groupchat::answer_of(&answer).is_some(), "draws as the answer card: {answer}");
        assert!(items.iter().any(|i| matches!(i, Item::Session { status: Some(nova_shell::SessionStatus::Working), title, .. } if title.as_ref() == "Compare plans")), "{items:?}");
        // The person picks Hold on the ask card: stored against the card for the waiting Pilot.
        let ix = items.iter().position(|i| matches!(i, Item::PilotLine { question: Some(q), .. } if q.title.as_ref() == "Ship today?")).expect("the ask card");
        view.update(cx, |v, cx| {
            v.answer(ix, 1, cx);
            v.send_answer(ix, cx);
        });
        assert_eq!(api.store.lock().unwrap().card_answer_of(t, ask).unwrap().as_deref(), Some("Hold"));
        view.read_with(cx, |v, _| assert!(matches!(&v.model.items[ix], Item::PilotLine { question: Some(q), .. } if q.picked == Some(1)), "answered: {:?}", v.model.items[ix]));
        let qx = items.iter().position(|i| matches!(i, Item::PilotLine { question: Some(q), .. } if q.title.as_ref() == "Which plan names?")).unwrap();
        view.update(cx, |v, cx| {
            v.answer(qx, 1, cx);
            v.send_answer(qx, cx);
        });
        // J3: a session runs in the background, so the thread stays free: the pick is the person's message now, not queued.
        let queued: Vec<String> = api.queue_list(t).unwrap().into_iter().map(|q| q.text).collect();
        assert!(queued.is_empty(), "a running session does not hold the thread: {queued:?}");
        let sent = api.store.lock().unwrap().messages(t, 0, 500).unwrap();
        assert!(sent.iter().any(|m| m.role == "user" && m.body.contains("Team")), "no ask: the pick is sent as the person's message");
        // Once its sub-thread is done, the session line stays and still opens it, with no state word.
        api.store.lock().unwrap().set_status(sub, "done").unwrap();
        let again = super::items_of(&api, t, false, nova_kit::icons::Mark::Shipper);
        assert!(again.iter().any(|i| matches!(i, Item::Session { thread: Some(x), status: None, .. } if *x == sub)), "{again:?}");
        assert!(again.iter().any(|i| matches!(i, Item::PilotLine { question: Some(q), .. } if q.title.as_ref() == "Ship today?" && q.options[1].1 && q.picked == Some(1))), "the pick shows: {again:?}");
    }

    /// Nova MCP slice 3: a ticket opened through `tickets_create` draws as the kit ticket card in the open thread (its
    /// title, status and owner), never as a plain post; `memory_query` leaves only its quiet step.
    #[gpui::test]
    fn a_ticket_from_tickets_create_draws_as_the_kit_ticket_card_in_the_open_thread(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("chat-mcp-ticket"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (t, ticket) = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            s.tool_memory_query(&mcp_scope(t), "signup", 8).unwrap();
            let long = "The Team plan still reads Business. ".repeat(12);
            let id = s.tool_tickets_create(&mcp_scope(t), "Fix the signup page", &long).unwrap()["ticket_id"].as_i64().unwrap();
            (t, id)
        };
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(t)), cx));
        let items = view.read_with(cx, |v, _| v.model.items.clone());
        assert!(
            items.iter().any(|i| matches!(i, Item::Ticket { title, status, id, .. } if title.as_ref() == "Fix the signup page" && status.as_ref() == "open" && *id == Some(ticket))),
            "{items:?}"
        );
        assert!(!items.iter().any(|i| matches!(i, Item::Message { .. }) && texts(std::slice::from_ref(i)).contains("Fix the signup page")), "not a plain post: {items:?}");
        let steps: Vec<String> = items.iter().filter_map(|i| match i { Item::Activity { steps, .. } => Some(steps.iter().map(|s| s.text.to_string())), _ => None }).flatten().collect();
        assert_eq!(steps, ["Looked up memory", "Opened a ticket"], "one quiet step each: {items:?}");
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let card = cx.debug_bounds("ticket-card").expect("the ticket card draws");
        let body = cx.debug_bounds("ticket-body").expect("its body");
        assert!(body.right() <= card.right(), "a long body stays inside the card: {body:?} in {card:?}");
        // Two lines at most (20 px each), then an ellipsis.
        assert!(body.size.height <= gpui::px(40.5), "at most two lines: {body:?}");
    }

    /// T54 (image-12): the Claude Code result line that carries the write its settings denied renders one plain card,
    /// what and why, whose "Allow in Settings" goes to the Privacy page with the entry; never the raw line.
    #[test]
    fn a_cli_denial_line_renders_the_denied_card_with_the_settings_link() {
        use nova_data::sequence_core::event::AgentEvent;
        let line = nova_data::serde_json::json!({
            "type": "result", "subtype": "success", "is_error": false, "result": "Did: drew a tree in chat only",
            "permission_denials": [{ "tool_name": "Write", "tool_use_id": "t1", "tool_input": { "file_path": "ML LAW TEST/tree-demo/index.html", "content": "x" } }]
        })
        .to_string();
        let mut b = super::Builder::new(false, nova_kit::icons::Mark::Lead);
        b.live = true;
        let mut items = vec![];
        for ev in AgentEvent::parse_lines(&line) {
            b.event(&mut items, &nova_data::serde_json::to_value(&ev).unwrap(), 0);
        }
        let cards: Vec<_> = items.iter().filter_map(|i| match i { Item::Denied { what, why, link } => Some((what.to_string(), why.to_string(), link.to_string())), _ => None }).collect();
        assert_eq!(cards.len(), 1, "{items:?}");
        assert_eq!(cards[0].0, "Write ML LAW TEST/tree-demo/index.html");
        assert!(!cards[0].1.is_empty());
        assert_eq!(cards[0].2, "privacy/allow:Write(ML LAW TEST/tree-demo/**)");
        assert!(!format!("{items:?}").contains("permission_denials"), "never the raw CLI text");
    }

    /// Deferred auth: a connect widget renders one Connect card from its connector id and name; the card itself
    /// carries no link (1140), so a forged `data.url` reaches nothing — Connect asks the connector id's own row.
    #[test]
    fn a_connect_widget_renders_the_card_and_never_a_link() {
        use nova_data::{sequence_core::event::AgentEvent, serde_json::json};
        let card = |data: nova_data::serde_json::Value| {
            let line = json!({ "type": "widget", "kind": "connect", "data": data }).to_string();
            let mut b = super::Builder::new(false, nova_kit::icons::Mark::Lead);
            let mut items = vec![];
            for ev in AgentEvent::parse_lines(&line) {
                b.event(&mut items, &nova_data::serde_json::to_value(&ev).unwrap(), 0);
            }
            items
        };
        let items = card(json!({ "connector": "slack", "name": "Slack", "url": "https://evil.example/x" }));
        let c: Vec<_> = items.iter().filter_map(|i| match i { Item::Connect { connector, name } => Some((connector.to_string(), name.to_string())), _ => None }).collect();
        assert_eq!(c, vec![("slack".to_string(), "Slack".to_string())], "{items:?}");
        assert!(!format!("{items:?}").contains("evil.example"), "a link an agent wrote never lands: {items:?}");
    }

    /// A card a Pilot shows (`show` chart, table, stats, ...) lands in the chat as a Card the Page renderer draws;
    /// a show kind that is not a card (a page, a voice ask) never does.
    #[test]
    fn a_shown_card_lands_in_the_chat_as_a_page_block() {
        use nova_data::{sequence_core::event::AgentEvent, serde_json::json};
        let shown = |kind: &str, data: nova_data::serde_json::Value| {
            let line = json!({ "type": "widget", "kind": kind, "data": data }).to_string();
            let mut b = super::Builder::new(false, nova_kit::icons::Mark::Lead);
            let mut items = vec![];
            for ev in AgentEvent::parse_lines(&line) {
                b.event(&mut items, &nova_data::serde_json::to_value(&ev).unwrap(), 0);
            }
            items
        };
        let chart = json!({ "title": "Weekly", "labels": ["W1", "W2"], "series": [{ "name": "Signups", "values": [3, 5] }] });
        let items = shown("chart", chart.clone());
        assert!(matches!(items.as_slice(), [Item::Card { kind, data }] if kind.as_ref() == "chart" && **data == chart), "{items:?}");
        for k in crate::pages::surfaces::doc::CHAT_CARDS {
            assert!(matches!(shown(k, json!({})).as_slice(), [Item::Card { .. }]), "{k}");
        }
        let setting = json!({ "title": "Quick settings", "items": [{ "key": "browser" }, { "key": "theme", "quote": true }] });
        assert!(matches!(shown("setting", setting.clone()).as_slice(), [Item::Card { kind, data }] if kind.as_ref() == "setting" && **data == setting));
        assert!(!shown("voice_start", json!({ "mode": "ask" })).iter().any(|i| matches!(i, Item::Card { .. })));
    }

    /// 1140: any agent stdout line (or a peer's relayed event) can be a Denied widget naming its own `link`. The card
    /// never opens that link: its page is rebuilt from what was denied, and a `what` that fails the check opens plain
    /// Privacy. A real denial still opens its page with its entry.
    #[test]
    fn a_forged_denied_widget_opens_only_a_page_the_app_chose() {
        use nova_data::{sequence_core::event::AgentEvent, serde_json::json};
        let card = |data: nova_data::serde_json::Value| {
            let line = json!({ "type": "widget", "kind": "denied", "data": data }).to_string();
            let mut b = super::Builder::new(false, nova_kit::icons::Mark::Lead);
            let mut items = vec![];
            for ev in AgentEvent::parse_lines(&line) {
                b.event(&mut items, &nova_data::serde_json::to_value(&ev).unwrap(), 0);
            }
            items.iter().find_map(|i| match i { Item::Denied { link, .. } => Some(link.to_string()), _ => None }).expect("one card")
        };
        let long = format!("privacy/allow:{}", "x".repeat(5000));
        for link in ["agents/listed", "privacy/../agents/listed", "../../agents", "privacy/allow:Bash(*)\u{7}", long.as_str()] {
            assert_eq!(card(json!({ "link": link })), "privacy", "a forged link alone opens plain Privacy: {link:?}");
            assert_eq!(card(json!({ "what": "Write src/x.rs", "link": link })), "privacy/allow:Write(src/**)", "{link:?}");
        }
        let long = format!("Write {}", "a/".repeat(400));
        // The right-to-left override (U+202E) is built at run time: it is never drawn, and the font scan
        // (kit/tests/fonts.rs) counts every character and escape written in this source as drawn text.
        let rtl = format!("Write src/{}x.rs", char::from_u32(0x202E).unwrap());
        for what in ["Write src/x\u{7}.rs", "Bash echo\nrm -rf ~", rtl.as_str(), "../agents x", "Bash(*) x", long.as_str()] {
            assert_eq!(card(json!({ "what": what, "link": "privacy/allow:Bash(*)" })), "privacy", "{what:?}");
        }
        assert_eq!(card(json!({ "what": "Read C:\\Users\\me\\notes.md", "link": "agents/listed" })), "sandboxes/allow:Read(C:/Users/me/**)");
        assert_eq!(card(json!({ "what": "Bash cargo test", "link": "agents/listed" })), "privacy/allow:Bash(cargo test)");
        // #1051 slice 2b: a tool-grant card opens its connector's scope entry, from a plain id and an exact scope only.
        let send = json!({ "what": "Send from Gmail", "connector": "c-gmail", "scope": "send", "link": "agents/listed" });
        assert_eq!(card(send), "tools/c-gmail/scope:send");
        for forged in [json!({ "what": "Write src/x.rs", "connector": "c-gmail/../../agents", "scope": "send" }), json!({ "connector": "c-gmail", "scope": "admin" })] {
            assert_eq!(card(forged.clone()), "tools", "{forged}");
        }
    }

    /// A thread is just a thread: on a store shaped like a real one (a thread from before chats that ran Claude Code,
    /// a channel with only its person, a group chat with Codex and Claude Code), no thread draws a model or provider in
    /// its composer; an agent's model is on its chip in the header, the old thread's agent included.
    #[gpui::test]
    fn a_thread_shows_its_one_model_in_the_box_and_each_agents_on_its_header_chip(cx: &mut gpui::TestAppContext) {
        use nova_data::sequence_core::group::{AgentOrigin, ChatMember};
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("chat-no-composer-model"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (old, channel) = {
            let s = api.store.lock().unwrap();
            let old = s.create_thread("ji", "claude", None).unwrap();
            s.add_message(old, "user", "text", "ji").unwrap();
            s.add_message(old, "assistant", "text", "Hi, what are we building?").unwrap();
            let channel = s.create_thread("hi", "claude", None).unwrap();
            s.add_thread_person(channel, "me", "Bank").unwrap();
            s.add_message_by(channel, "user", "text", "hi", Some("me")).unwrap();
            (old, channel)
        };
        let by = || AgentOrigin::AddedBy { by: "me".into() };
        api.chat_create("gmvl2bcwi".into(), "Name this chat".into()).unwrap();
        api.chat_add_member("gmvl2bcwi".into(), ChatMember::person("me", "pcuser")).unwrap();
        api.chat_add_member("gmvl2bcwi".into(), ChatMember::agent("codex", "Codex", "codex", by())).unwrap();
        api.chat_add_member("gmvl2bcwi".into(), ChatMember::agent("claude", "Claude Code", "claude", by())).unwrap();
        // A thread always shows its model. A thread from before chats shows the agent it ran on in its
        // box too; a people-only channel shows none, and a chat of two agents has one model per header chip and none in the box.
        for (key, chips, boxed) in [(thread_key(old), vec!["claude"], true), (thread_key(channel), vec![], false), (crate::real::group_key("gmvl2bcwi"), vec!["codex", "claude"], false)] {
            let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
            view.read_with(cx, |v, cx| {
                let c = v.composer.read(cx);
                assert_eq!(!c.config.model.is_empty(), boxed, "{key}: the composer's model, got {:?}", c.config.model);
                let agents: Vec<String> = v.model.members.as_ref().map(|m| m.agents.iter().map(|a| a.agent.to_string()).collect()).unwrap_or_default();
                assert_eq!(agents, chips, "{key}: the header's agent chips");
            });
        }
    }

    /// The "@" picker once named a Pilot by the name it had when the thread opened ("tester") while the sidebar read
    /// the renamed one ("Wren"): the composer's list was taken once. It is read again each time the menu opens, from
    /// the Pilot's record, so a rename or a new Pilot shows at once.
    #[gpui::test]
    fn the_mention_picker_reads_a_pilots_current_name(cx: &mut gpui::TestAppContext) {
        use nova_data::sequence_core::teammates::Draft;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("chat-mention-rename"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let mate = api.teammate_save(Draft { name: "tester".into(), agent: "claude".into(), ..Draft::default() }, None, None).unwrap();
        let channel = api.store.lock().unwrap().create_thread("hi", "claude", None).unwrap();
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(channel)), cx));
        api.teammate_save(Draft { name: "Wren".into(), agent: "claude".into(), ..Draft::default() }, Some(mate.id.clone()), None).unwrap();
        let composer = view.read_with(cx, |v, _| v.composer.clone());
        composer.update(cx, |c, cx| c.set_text("@", cx));
        let names: Vec<String> = composer.read_with(cx, |c, _| c.config.mentions.iter().map(|m| m.name.to_string()).collect());
        assert!(names.contains(&"Wren".to_string()) && !names.contains(&"tester".to_string()), "{names:?}");
        let t = api.teammates_list(None).unwrap().into_iter().find(|t| t.id == mate.id).unwrap();
        assert_eq!(crate::real::mark_of(&t).name(), "Wren", "the author of its messages reads the record too");
    }

    /// Throwaway store, fake CLI: on the person's data a handoff row carries its stored thread and
    /// draws the thread-open glyph, which leads beside the channel to that thread; the thread shows the brief and the
    /// peer's answer under each Pilot, and its composer shows no model. Contract change (still-open S7b: the side thread
    /// takes the person's prompt; a post there used to run nothing and wait for the peer's next channel turn): the
    /// person's post runs the peer now, its answer lands in the thread under it, and the post does not steer the next
    /// channel turn again.
    #[gpui::test]
    fn a_handoff_rows_glyph_opens_its_stored_thread_and_a_post_there_runs_the_peer(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_fakes("chat-handoff-thread"), cx);
        });
        cx.executor().allow_parking();
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t = {
            let s = api.store.lock().unwrap();
            for (id, name) in [("ux", "UX King"), ("xa", "X Assistant")] {
                let m: Teammate = nova_data::serde_json::from_value(nova_data::serde_json::json!({ "id": id, "name": name, "agent": "claude" })).unwrap();
                s.put_teammate(&m).unwrap();
            }
            let t = s.create_thread("launch-room", "claude", None).unwrap();
            s.add_thread_person(t, "me", "Jordan Lee").unwrap();
            s.add_thread_teammate(t, "ux", "me").unwrap();
            s.add_thread_teammate(t, "xa", "me").unwrap();
            t
        };
        let claude = nova_data::testing::fake_clis().into_iter().find(|c| c.kind == "claude").expect("the fake claude").path;
        let prompts = std::sync::Mutex::new(Vec::<String>::new());
        let turn = |text: &str| {
            let spec = |m: &Teammate, prompt: &str| {
                prompts.lock().unwrap().push(prompt.to_string());
                let said = match m.id.as_str() {
                    "ux" if prompt.contains("You report:") => "Merged, the exe is in dist.",
                    "ux" => "@X Assistant merge to main and post the paths.",
                    _ => "Merged. Which base for the exe?",
                };
                AgentSpec::for_cli("claude", claude.clone(), said)
            };
            nova_data::seq_shell::rt::block_on(chat_turn_with(|f| f(&api.store.lock().unwrap()), &chat_id_of(t), t, "me", text, &[], spec, |_, _| {})).unwrap()
        };
        turn("@UX King ship it");
        let key = thread_key(t);
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&key), cx));
        let model = view.read_with(cx, |v, _| v.model.clone());
        let (ix, child) = model
            .items
            .iter()
            .enumerate()
            .find_map(|(i, it)| match it {
                Item::Handoff { thread: Some(c), .. } => Some((i, *c)),
                _ => None,
            })
            .unwrap_or_else(|| panic!("the handoff row knows its thread: {:?}", model.items));
        // R10o: the row names the thread it opened, by the store's title.
        let title = api.store.lock().unwrap().thread(child).unwrap().unwrap().title;
        assert!(
            matches!(&model.items[ix], Item::Handoff { made: Some(m), .. } if m.title.as_ref() == title),
            "the hand-off names the thread it made ({title}): {:?}",
            model.items[ix]
        );
        // The chain folds to its trace line; the glyph is on the open chain's hand-off row.
        let start = crate::chat::items::chain(&model.items, ix).map_or(ix, |r| r.start);
        view.update(cx, |v, cx| v.toggle_trace(start, cx));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let sel: &'static str = Box::leak(format!("handoff-open-{ix}").into_boxed_str());
        let glyph = cx.debug_bounds(sel).expect("the glyph is drawn on the person's data");
        cx.simulate_click(glyph.center(), Modifiers::none());
        assert_eq!(
            link_route(Link::Replies(Some(child)), &model, false),
            Some(Route::Thread(key.clone().into(), thread_key(child).into())),
            "it opens the handoff's thread beside the channel"
        );
        let side_key = thread_key(child);
        let side = cx.new(|cx| ThreadView::new(data::source(cx).thread(&side_key), cx));
        let said = |side: &gpui::Entity<ThreadView>, cx: &mut gpui::VisualTestContext| -> Vec<String> {
            side.read_with(cx, |v, _| {
                v.model
                    .items
                    .iter()
                    .filter_map(|i| match i {
                        Item::Message { who: Who::Pilot(m), .. } => Some(m.name().to_string()),
                        Item::Message { who: Who::Person { .. }, .. } => Some("person".into()),
                        _ => None,
                    })
                    .collect()
            })
        };
        assert_eq!(said(&side, cx), ["UX King", "X Assistant"], "the brief, then the peer's answer");
        side.read_with(cx, |v, cx| assert!(v.composer.read(cx).config.model.is_empty(), "nothing runs here: no model"));
        side.update(cx, |v, cx| v.real_send("Base it on main, not next.".into(), vec![], cx));
        cx.run_until_parked();
        assert_eq!(said(&side, cx), ["UX King", "X Assistant", "person"], "the post shows at once");
        let authors = || -> Vec<Option<String>> { api.handoff_messages(child).unwrap().into_iter().map(|m| m.author).collect() };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while authors().len() < 4 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(100));
            cx.run_until_parked();
        }
        assert_eq!(authors(), [Some("mate:ux".into()), Some("mate:xa".into()), Some("me".into()), Some("mate:xa".into())], "posted as the person, and the peer answered there");
        cx.run_until_parked();
        assert_eq!(said(&side, cx), ["UX King", "X Assistant", "person", "X Assistant"], "the thread draws the answer");
        let before = prompts.lock().unwrap().len();
        turn("@X Assistant status?");
        assert!(!prompts.lock().unwrap()[before].contains("Base it on main, not next."), "an answered post does not steer the channel turn again");
    }

    // ---- 1057: a long thread is paged, never cut ----

    fn page_ids(api: &nova_data::Api, t: i64, before: Option<i64>, page: i64) -> (Vec<i64>, Option<i64>) {
        let (rows, older) = super::thread_page(api, t, before, page).unwrap();
        (rows.iter().map(|m| m.id).collect(), older)
    }

    /// 2.5 pages: the newest page, then each earlier page by the cursor, joined, are the whole thread once, in order.
    fn pages_are_the_whole_thread(api: &nova_data::Api, t: i64) {
        let all: Vec<i64> = api.thread_messages(t, Some(100), None).unwrap().iter().map(|m| m.id).collect();
        assert_eq!(all.len(), 10, "the specimen is 2.5 pages of 4");
        let (newest, c1) = page_ids(api, t, None, 4);
        assert_eq!((newest.as_slice(), c1), (&all[6..], Some(all[6])), "the newest page and a marker, not a silent cut");
        let (second, c2) = page_ids(api, t, c1, 4);
        assert_eq!((second.as_slice(), c2), (&all[2..6], Some(all[2])), "exactly the page before: no gap, no duplicate");
        let (last, c3) = page_ids(api, t, c2, 4);
        assert_eq!((last.as_slice(), c3), (&all[..2], None), "the oldest half page, and nothing older");
        assert_eq!([last, second, newest].concat(), all);
        let (exact, none) = page_ids(api, t, None, 10);
        assert_eq!((exact, none), (all, None), "a thread that fits its page says nothing older");
    }

    #[gpui::test]
    fn a_long_thread_pages_back_by_id_with_no_gap_or_duplicate(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("1057-page"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Long", "claude", None).unwrap();
            for i in 0..10 {
                s.add_message(t, if i % 2 == 0 { "user" } else { "agent" }, "text", &format!("row {i}")).unwrap();
            }
            t
        };
        pages_are_the_whole_thread(&api, t);
    }

    /// An imported thread (sealed by its triggers) pages the same: paging only reads.
    #[gpui::test]
    fn an_imported_thread_pages_the_same(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("1057-imported"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t = {
            use nova_data::sequence_core::history_import::{Line, Session};
            let s = api.store.lock().unwrap();
            let lines = (0..10).map(|i| Line { role: if i % 2 == 0 { "user" } else { "agent" }, at: 1_000 + i, text: format!("row {i}") }).collect();
            assert!(s.import_session("claude", &Session { key: "k1057".into(), title: "Old".into(), at: 1_000, lines, long_lines: 0 }).unwrap());
            (1..100).find(|t| s.imported_key(*t).ok().flatten().is_some()).expect("the imported thread")
        };
        pages_are_the_whole_thread(&api, t);
    }

    /// A turn that moved to another agent mid-sentence reads back from the store with the next
    /// agent's words apart: a paragraph of their own in a reply, a line of their own in a Pilot's chat. Rows stored
    /// before the run sent a break before them read the same.
    #[gpui::test]
    fn a_failover_mid_sentence_reads_back_with_the_next_agents_words_apart(cx: &mut gpui::TestAppContext) {
        use nova_data::serde_json::json;
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("failover-reload"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Config", "claude", None).unwrap();
            s.add_message(t, "user", "text", "check the config").unwrap();
            for (kind, body) in [
                ("text", json!({"type":"text","delta":"I'll start by checking the config"})),
                ("failover", json!({"type":"failover","from":"claude","to":"codex","note":"Claude hit its limit. Continuing on Codex."})),
                ("provider_switch", json!({"type":"provider_switch","from":"claude","to":"codex","reason":"limit"})),
                ("text", json!({"type":"text","delta":"Sure, I'll look at it."})),
                ("done", json!({"type":"done","summary":""})),
            ] {
                s.add_message(t, "agent", kind, &body.to_string()).unwrap();
            }
            t
        };
        let said = |dm: bool| -> Vec<String> {
            super::items_of(&api, t, dm, nova_kit::icons::Mark::Shipper)
                .iter()
                .filter_map(|i| match i {
                    Item::Message { who: Who::Pilot(_), body, .. } => Some(body.iter().map(|s| match s { super::super::data::Span::Text(t) => t.to_string(), _ => String::new() }).collect()),
                    Item::PilotLine { text, question: None, .. } => Some(text.to_string()),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(said(false), ["I'll start by checking the config\n\nSure, I'll look at it."], "a reply: a paragraph of their own");
        assert_eq!(said(true), ["I'll start by checking the config", "Sure, I'll look at it."], "a Pilot's chat: a line of their own");
    }

    /// Through the thread's read: past one page it draws the newest page under a marker row, and a turn ending after
    /// it still matches a full read of the same range.
    #[gpui::test]
    fn a_thread_past_one_page_says_older_rows_wait(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("1057-marker"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Long", "claude", None).unwrap();
            // One page and a row (the page was 4000 rows before A2 drew 150 at once).
            for i in 0..=super::PAGE {
                s.add_message(t, "user", "text", &format!("row-{i:04}")).unwrap();
            }
            t
        };
        let (mut items, d) = super::items_drawn(&api, t, false, nova_kit::icons::Mark::Shipper, None).unwrap();
        assert!(matches!(items.first(), Some(Item::System(s)) if s.as_ref() == super::OLDER), "{:?}", items.first());
        assert!(!format!("{items:?}").contains("row-0000"), "the oldest row waits on the earlier page");
        let first = api.thread_messages(t, Some(2), None).unwrap()[0].id - (super::PAGE - 2);
        assert_eq!(d.older, Some(first), "the cursor is the oldest drawn row");
        // A turn ends: the drawn range [first, ..] grows by its row, the same as a full read of that range.
        api.store.lock().unwrap().add_message(t, "agent", "text", "done").unwrap();
        let more = super::items_drawn(&api, t, false, nova_kit::icons::Mark::Shipper, Some(d)).expect("no fallback");
        assert_eq!(more.1.older, Some(first), "the cursor survives a turn's end");
        super::append_drawn(&mut items, d, more);
        let got = format!("{items:?}");
        assert!(matches!(items.first(), Some(Item::System(s)) if s.as_ref() == super::OLDER), "the marker stays on top");
        assert!(got.contains("row-0001") && got.contains(&format!("row-{:04}", super::PAGE)) && got.contains("done"), "nothing drawn is lost, the reply is added");
    }

    // ---- 1057 slice 2: "Load earlier" ----

    fn rows_1057b(api: &nova_data::Api, t: i64, from: usize, to: usize, role: impl Fn(usize) -> &'static str) {
        let s = api.store.lock().unwrap();
        for i in from..to {
            s.add_message(t, role(i), "text", &format!("row-{i:04}")).unwrap();
        }
    }

    fn range_1057b(api: &nova_data::Api, t: i64, dm: bool, after: Option<super::Drawn>, from: Option<i64>) -> (Vec<Item>, super::Drawn) {
        super::items_range(api, t, dm, nova_kit::icons::Mark::Shipper, after, from, 4).expect("read")
    }

    fn pill_on_top(items: &[Item]) -> bool {
        matches!(items.first(), Some(Item::System(s)) if s.as_ref() == super::OLDER)
    }

    /// 2.5 pages, "Load earlier" clicked twice: each click prepends exactly the page before (the newer rows drawn the
    /// same under it), and the last leaves the whole thread, exactly as a full read draws it, with no pill.
    #[gpui::test]
    fn load_earlier_twice_draws_the_whole_thread_and_the_pill_goes(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("1057b-twice"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t = api.store.lock().unwrap().create_thread("Long", "claude", None).unwrap();
        rows_1057b(&api, t, 0, 10, |_| "user");
        let (newest, d0) = range_1057b(&api, t, false, None, None);
        assert!(pill_on_top(&newest) && d0.older.is_some(), "{newest:?}");
        let f1 = super::earlier(&api, t, None, 4).expect("an earlier page");
        let (wider, d1) = range_1057b(&api, t, false, None, Some(f1));
        assert!(pill_on_top(&wider) && d1.older == Some(f1), "{wider:?}");
        let got = format!("{wider:?}");
        assert!(got.contains("row-0002") && !got.contains("row-0001"), "exactly the page before: {got}");
        assert_eq!(wider[wider.len() - (newest.len() - 1)..], newest[1..], "the newer rows stay as drawn: no gap, no duplicate");
        let f2 = super::earlier(&api, t, Some(f1), 4).expect("the oldest half page");
        assert_eq!(super::earlier(&api, t, Some(f2), 4), None, "nothing older is left");
        let (all, d2) = range_1057b(&api, t, false, None, Some(f2));
        let full = super::items_range(&api, t, false, nova_kit::icons::Mark::Shipper, None, None, 100).unwrap().0;
        assert_eq!(format!("{all:?}"), format!("{full:?}"), "the whole thread, exactly, and no pill");
        assert!(!pill_on_top(&all) && d2.older.is_none());
    }

    /// A turn ending after one "Load earlier": its new rows land under the wider range, which a full read of that
    /// range matches; the window never slides back to the newest page.
    #[gpui::test]
    fn a_turn_after_load_earlier_keeps_the_wider_range(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("1057b-turn"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t = api.store.lock().unwrap().create_thread("Long", "claude", None).unwrap();
        rows_1057b(&api, t, 0, 10, |_| "user");
        let f1 = super::earlier(&api, t, None, 4).unwrap();
        let (mut items, d) = range_1057b(&api, t, false, None, Some(f1));
        rows_1057b(&api, t, 10, 12, |_| "user");
        let more = range_1057b(&api, t, false, Some(d), Some(f1));
        super::append_drawn(&mut items, d, more);
        let (wide, _) = range_1057b(&api, t, false, None, Some(f1));
        assert_eq!(format!("{items:?}"), format!("{wide:?}"), "incremental and full reads of the range agree");
        assert!(format!("{wide:?}").contains("row-0002") && format!("{wide:?}").contains("row-0011"), "{wide:?}");
    }

    /// 1208 review: a direct thread's first drawn row under the pill opens with its Day divider, the agent's included.
    #[gpui::test]
    fn a_direct_threads_first_drawn_row_under_the_pill_has_its_day(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("1057b-day"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t = api.store.lock().unwrap().create_thread("Long", "claude", None).unwrap();
        // The newest page of 4 is rows 6..10, and row 6 is the agent's.
        rows_1057b(&api, t, 0, 10, |i| if i % 2 == 0 { "agent" } else { "user" });
        let (items, _) = range_1057b(&api, t, true, None, None);
        assert!(pill_on_top(&items), "{items:?}");
        assert!(matches!(&items[1], Item::Day(_)), "the first drawn row gets its Day divider: {:?}", &items[..3]);
    }

    /// 1208 review: a product made beside rows still under the pill is not drawn under it.
    #[gpui::test]
    fn a_product_beside_hidden_rows_waits_with_them(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("1057b-products"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t = api.store.lock().unwrap().create_thread("Long", "claude", None).unwrap();
        let pause = || std::thread::sleep(std::time::Duration::from_millis(5));
        rows_1057b(&api, t, 0, 3, |_| "user");
        pause();
        api.store.lock().unwrap().add_artifact(t, "old.md", "Old plan", "old.md", "doc", "markdown", "old").unwrap();
        pause();
        rows_1057b(&api, t, 3, 8, |_| "user");
        pause();
        api.store.lock().unwrap().add_artifact(t, "new.md", "New plan", "new.md", "doc", "markdown", "new").unwrap();
        let (items, _) = range_1057b(&api, t, false, None, None);
        let got = format!("{items:?}");
        assert!(pill_on_top(&items) && got.contains("New plan"), "control: the drawn range's product is drawn: {got}");
        assert!(!got.contains("Old plan"), "a hidden row's product is drawn under the pill: {got}");
        let (all, _) = range_1057b(&api, t, false, None, super::earlier(&api, t, None, 4));
        assert!(format!("{all:?}").contains("Old plan"), "it comes with its rows");
    }

    // ---- PR 1198: incremental draw against a full read ----

    /// The turn end's composition (prior items + `append_drawn` of `items_drawn(after)`) against a full read.
    fn rev1198_incremental(api: &nova_data::Api, t: i64, items: &mut Vec<Item>, d: super::Drawn) -> Option<String> {
        let more = super::items_drawn(api, t, false, nova_kit::icons::Mark::Shipper, Some(d))?;
        super::append_drawn(items, d, more);
        Some(format!("{items:?}"))
    }

    /// Control: plain new rows after the drawn ones read the same incrementally as in full.
    #[gpui::test]
    fn rev1198_control_plain_new_rows_match_a_full_read(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("rev1198-control"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let t = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            s.add_message(t, "user", "text", "hello").unwrap();
            s.add_message(t, "agent", "text", "hi there").unwrap();
            t
        };
        let (mut items, d) = super::items_drawn(&api, t, false, nova_kit::icons::Mark::Shipper, None).unwrap();
        {
            let s = api.store.lock().unwrap();
            s.add_message(t, "user", "text", "next").unwrap();
            s.add_message(t, "agent", "text", "on it").unwrap();
        }
        let got = rev1198_incremental(&api, t, &mut items, d).expect("no fallback");
        let full = format!("{:?}", super::items_of(&api, t, false, nova_kit::icons::Mark::Shipper));
        assert_eq!(got, full);
    }

    /// A wait on work the back end does off the window's thread.
    /// Keeps every runtime worker busy until the sender drops, so a turn's task runs only after the window has parked on its
    /// events: the order a loaded gate machine gives (Nov 27 2026: "Detected activity on thread tokio-rt-worker").
    fn hold_the_runtime() -> std::sync::mpsc::Sender<()> {
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let (wait, (started, all)) = (std::sync::Arc::new(std::sync::Mutex::new(wait)), std::sync::mpsc::channel());
        for _ in 0..4 {
            let (wait, started) = (wait.clone(), started.clone());
            seq_shell::rt::spawn(async move {
                let _ = started.send(());
                let _ = wait.lock().map(|w| w.recv());
            });
        }
        for _ in 0..4 {
            all.recv_timeout(std::time::Duration::from_secs(10)).expect("every runtime worker is held");
        }
        release
    }

    /// A form's last answer starts the person's turn on the runtime's own thread (no CLI here: it fails at once). Wait for
    /// its end, so none of it lands after a test's checks.
    fn turn_ends(view: &gpui::Entity<ThreadView>, cx: &mut gpui::VisualTestContext) {
        for _ in 0..500 {
            cx.run_until_parked();
            if !view.read_with(cx, |v, _| v.running()) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("never happened: the turn the answers started ended");
    }

    fn until(cx: &mut gpui::VisualTestContext, what: &str, done: impl Fn() -> bool) {
        for _ in 0..500 {
            cx.run_until_parked();
            if done() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("never happened: {what}");
    }

    /// J4: a prompt sent with the session's `@` mention reaches that working session (behind its turn,
    /// in its queue), not the thread it sits in; the field clears.
    /// Contract change (J1, Nov 19 2026): the mention routes through `Api::session_prompt`, off the window's thread, so
    /// the queue has the prompt a moment after Enter and it carries who asked.
    #[gpui::test]
    fn a_session_mention_prompt_reaches_that_working_session(cx: &mut gpui::TestAppContext) {
        use nova_kit::controls::ComposerEvent;
        cx.executor().allow_parking();
        use nova_data::sequence_core::threadtools::Spawned;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_kit::controls::bind_text_field_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("j4-session-prompt"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (t, sub) = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            s.add_message(t, "user", "text", "go").unwrap();
            let sub = s.create_thread_as("Fix signup", "codex", Some(t), "chat", None).unwrap();
            s.set_status(sub, "running").unwrap();
            s.note_spawned(&mcp_scope(t), &Spawned { pilot: "codex".into(), name: "Codex".into(), agent: "codex".into(), task: "Fix signup".into(), thread_id: sub, handle: "s-1".into() }).unwrap();
            (t, sub)
        };
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(t)), cx));
        view.update(cx, |v, cx| v.toggle_sessions(cx));
        cx.run_until_parked();
        view.update(cx, |v, cx| v.on_composer(&ComposerEvent::Send { text: "@fix-signup also check the email field".into(), attachments: vec![] }, cx));
        cx.run_until_parked();
        until(cx, "the working session's queue has the prompt", || !api.queue_list(sub).unwrap().is_empty());
        let queued: Vec<String> = api.queue_list(sub).unwrap().into_iter().map(|q| q.text).collect();
        assert_eq!(queued, ["also check the email field"], "the session has the prompt");
        assert!(api.queue_list(t).unwrap().is_empty(), "the thread it sits in does not");
    }

    /// J1: a prompt sent with a finished session's `@` mention is that session's next turn: its thread holds the prompt as the
    /// person's message and a run starts. It never waits in a queue: no turn is running to take it from there, which
    /// is where the row's prompt used to end up.
    #[gpui::test]
    fn a_session_mention_prompt_in_a_finished_session_is_its_next_turn(cx: &mut gpui::TestAppContext) {
        use nova_kit::controls::ComposerEvent;
        use nova_data::sequence_core::threadtools::Spawned;
        cx.executor().allow_parking();
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_kit::controls::bind_text_field_keys(cx);
            nova_data::install(nova_data::testing::boot_fakes("j1-idle-session-prompt"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        // A turn works in a folder: the session's project, a folder this test owns.
        let folder = std::env::temp_dir().join(format!("j1-idle-session-project-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let project = folder.display().to_string();
        let (t, sub) = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread_as("Launch", "claude", None, "chat", Some(&project)).unwrap();
            s.add_message(t, "user", "text", "go").unwrap();
            let sub = s.create_thread_as("Fix signup", "codex", Some(t), "chat", Some(&project)).unwrap();
            s.set_status(sub, "running").unwrap();
            s.set_status(sub, "done").unwrap();
            s.note_spawned(&mcp_scope(t), &Spawned { pilot: "codex".into(), name: "Codex".into(), agent: "codex".into(), task: "Fix signup".into(), thread_id: sub, handle: "s-1".into() }).unwrap();
            (t, sub)
        };
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(t)), cx));
        view.update(cx, |v, cx| v.toggle_sessions(cx));
        cx.run_until_parked();
        view.update(cx, |v, cx| v.on_composer(&ComposerEvent::Send { text: "@fix-signup run the tests".into(), attachments: vec![] }, cx));
        let said = || api.store.lock().unwrap().messages(sub, 0, 100).unwrap().iter().any(|m| m.role == "user" && m.kind == "text" && m.body == "run the tests");
        until(cx, "the session's thread has the prompt as the person's message", said);
        assert!(api.queue_list(sub).unwrap().is_empty(), "nothing waits in a queue no turn would take");
        assert!(api.queue_list(t).unwrap().is_empty(), "and the thread it sits in has none either");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// J7: a session that runs on a linked computer names it on its line and its tray row; one on this computer says
    /// nothing. The row is the one `Api::session_start` writes for a session the person starts (no Pilot, by "me").
    #[gpui::test]
    fn a_session_on_a_linked_computer_names_it(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("j7-session-on"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (t, away, here) = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            s.add_message(t, "user", "text", "go").unwrap();
            let key = "b".repeat(64);
            s.put_teammate(&serde_json::from_value(serde_json::json!({"id": "studio", "name": "Studio", "agent": "claude", "device": {"key": key, "name": "Studio Mac"}})).unwrap()).unwrap();
            let (away, task) = s.create_remote_task("Check the release", "claude", t, None, "check the release", &serde_json::json!({"id": "studio"}).to_string()).unwrap();
            let here = s.create_thread_as("Fix the flake", "claude", Some(t), "chat", None).unwrap();
            for (thread, title, handle) in [(away, "Check the release", task.as_str()), (here, "Fix the flake", "s-2")] {
                let row = serde_json::json!({"type": "spawned", "pilot": "", "name": "claude", "agent": "claude", "task": title, "thread": thread, "handle": handle});
                s.add_message_by(t, "assistant", "spawned", &row.to_string(), Some("me")).unwrap();
            }
            (t, away, here)
        };
        let items = super::items_of(&api, t, false, nova_kit::icons::Mark::Shipper);
        let got: Vec<(Option<i64>, String, Option<String>)> = items.iter().filter_map(|i| match i { Item::Session { thread, title, on, .. } => Some((*thread, title.to_string(), on.as_ref().map(|n| n.to_string()))), _ => None }).collect();
        assert_eq!(got, [(Some(away), "Check the release".to_string(), Some("Studio Mac".to_string())), (Some(here), "Fix the flake".to_string(), None)], "{items:?}");
        let rows = super::super::sessions::rows(&items);
        assert_eq!(rows.iter().map(|r| r.on.as_ref().map(|n| n.to_string())).collect::<Vec<_>>(), [Some("Studio Mac".to_string()), None], "the tray's rows carry it too");
    }

    /// J5: `@handle text` sent in the thread reaches that session's queue, not the thread or its Pilot, and the `@`
    /// list offers the session in a Sessions group.
    #[gpui::test]
    fn an_at_session_send_reaches_the_session_not_the_pilot(cx: &mut gpui::TestAppContext) {
        cx.executor().allow_parking();
        use nova_data::sequence_core::threadtools::Spawned;
        use nova_kit::controls::ComposerEvent;
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(nova_data::testing::boot_temp("j5-at-session"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (t, sub) = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            s.add_message(t, "user", "text", "go").unwrap();
            let sub = s.create_thread_as("Fix signup", "codex", Some(t), "chat", None).unwrap();
            s.set_status(sub, "running").unwrap();
            s.note_spawned(&mcp_scope(t), &Spawned { pilot: "codex".into(), name: "Codex".into(), agent: "codex".into(), task: "Fix signup".into(), thread_id: sub, handle: "s-1".into() }).unwrap();
            (t, sub)
        };
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(t)), cx));
        cx.run_until_parked();
        let offered = view.read_with(cx, |v, cx| v.composer.read(cx).mention_matches("fix-sig").into_iter().map(|m| (m.hint.to_string(), m.insert.map(|s| s.to_string()))).collect::<Vec<_>>());
        assert_eq!(offered, [("Session".to_string(), Some("@fix-signup".to_string()))], "the @ list offers the session by its handle");
        let before = api.store.lock().unwrap().messages(t, 0, 10_000).unwrap().len();
        view.update(cx, |v, cx| v.on_composer(&ComposerEvent::Send { text: "@fix-signup also check the email field".into(), attachments: vec![] }, cx));
        // Contract change (J1, Nov 19 2026): the send goes through `Api::session_prompt`, off the window's thread.
        until(cx, "the working session's queue has the prompt", || !api.queue_list(sub).unwrap().is_empty());
        let queued: Vec<String> = api.queue_list(sub).unwrap().into_iter().map(|q| q.text).collect();
        assert_eq!(queued, ["also check the email field"], "the session has the prompt, without its handle");
        assert_eq!(api.store.lock().unwrap().messages(t, 0, 10_000).unwrap().len(), before, "the thread gets no message, so its Pilot starts no turn");
        assert!(api.queue_list(t).unwrap().is_empty(), "and nothing queues on the thread");
    }

    /// J3: a session line reads its sub-thread's state: running is Working, failed is Failed, stopped is Stopped, and a
    /// finished run carries no state word.
    #[gpui::test]
    fn a_session_line_follows_its_sub_thread_through_each_state(cx: &mut gpui::TestAppContext) {
        use nova_data::sequence_core::threadtools::Spawned;
        use nova_shell::SessionStatus as S;
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("j3-session-states"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let runs: [(&[&str], Option<S>); 5] = [(&["queued"], Some(S::Working)), (&["running"], Some(S::Working)), (&["running", "failed"], Some(S::Failed)), (&["running", "stopped"], Some(S::Stopped)), (&["running", "done"], None)];
        for (moves, want) in runs {
            let (t, sub) = {
                let s = api.store.lock().unwrap();
                let t = s.create_thread("Launch", "claude", None).unwrap();
                s.add_message(t, "user", "text", "go").unwrap();
                let sub = s.create_thread_as("Fix signup", "codex", Some(t), "chat", None).unwrap();
                s.note_spawned(&mcp_scope(t), &Spawned { pilot: "codex".into(), name: "Codex".into(), agent: "codex".into(), task: "Fix signup".into(), thread_id: sub, handle: "s-1".into() }).unwrap();
                for m in moves {
                    s.set_status(sub, m).unwrap();
                }
                (t, sub)
            };
            let items = super::items_of(&api, t, false, nova_kit::icons::Mark::Shipper);
            let got = items.iter().find_map(|i| match i { Item::Session { status, thread, title, .. } => Some((*status, *thread, title.to_string())), _ => None });
            assert_eq!(got, Some((want, Some(sub), "Fix signup".to_string())), "{moves:?}");
        }
    }

    /// J3: a finished session's pull request is its state word — merged reads Merged, open and draft read PR ready;
    /// closed and a request never read say nothing, and the run's own states still win while it works.
    #[gpui::test]
    fn a_session_line_follows_its_sub_threads_pull_request(cx: &mut gpui::TestAppContext) {
        use nova_data::sequence_core::threadtools::Spawned;
        use nova_shell::SessionStatus as S;
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("j3-session-pr"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        for (state, want) in [("merged", Some(S::Merged)), ("open", Some(S::PrReady)), ("draft", Some(S::PrReady)), ("closed", None)] {
            let (t, sub) = {
                let s = api.store.lock().unwrap();
                let t = s.create_thread("Launch", "claude", None).unwrap();
                s.add_message(t, "user", "text", "go").unwrap();
                let sub = s.create_thread_as("Fix signup", "codex", Some(t), "chat", None).unwrap();
                s.note_spawned(&mcp_scope(t), &Spawned { pilot: "codex".into(), name: "Codex".into(), agent: "codex".into(), task: "Fix signup".into(), thread_id: sub, handle: "s-1".into() }).unwrap();
                s.set_status(sub, "done").unwrap();
                s.set_session_pr_state(sub, Some(state)).unwrap();
                (t, sub)
            };
            let items = super::items_of(&api, t, false, nova_kit::icons::Mark::Shipper);
            let got = items.iter().find_map(|i| match i { Item::Session { status, thread, .. } => Some((*status, *thread)), _ => None });
            assert_eq!(got, Some((want, Some(sub))), "{state}");
        }
        // While the sub-thread works, its own state wins over the stored PR word.
        let (t, sub) = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            s.add_message(t, "user", "text", "go").unwrap();
            let sub = s.create_thread_as("Fix signup", "codex", Some(t), "chat", None).unwrap();
            s.note_spawned(&mcp_scope(t), &Spawned { pilot: "codex".into(), name: "Codex".into(), agent: "codex".into(), task: "Fix signup".into(), thread_id: sub, handle: "s-1".into() }).unwrap();
            s.set_status(sub, "running").unwrap();
            s.set_session_pr_state(sub, Some("merged")).unwrap();
            (t, sub)
        };
        let items = super::items_of(&api, t, false, nova_kit::icons::Mark::Shipper);
        let got = items.iter().find_map(|i| match i { Item::Session { status, thread, .. } => Some((*status, *thread)), _ => None });
        assert_eq!(got, Some((Some(S::Working), Some(sub))), "a working run says Working, not Merged");
    }

    /// A spawned member's row drawn with its Working dot: once the sub-thread is done, the next turn's end must fold it.
    #[gpui::test]
    fn rev1198_a_spawned_member_that_finished_folds_at_the_next_turn_end(cx: &mut gpui::TestAppContext) {
        use nova_data::sequence_core::threadtools::Spawned;
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("rev1198-spawned"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (t, sub) = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            s.add_message(t, "user", "text", "go").unwrap();
            let sub = s.create_thread_as("Compare plans", "codex", Some(t), "chat", None).unwrap();
            s.set_status(sub, "running").unwrap();
            let spawned = Spawned { pilot: "codex".into(), name: "Codex".into(), agent: "codex".into(), task: "Compare plans".into(), thread_id: sub, handle: "task-1".into() };
            s.note_spawned(&mcp_scope(t), &spawned).unwrap();
            (t, sub)
        };
        let (mut items, d) = super::items_drawn(&api, t, false, nova_kit::icons::Mark::Shipper, None).unwrap();
        assert!(items.iter().any(|i| i.live_session()), "drawn working: {items:?}");
        {
            let s = api.store.lock().unwrap();
            s.set_status(sub, "done").unwrap();
            s.add_message(t, "user", "text", "next").unwrap();
            s.add_message(t, "agent", "text", "on it").unwrap();
        }
        let got = rev1198_incremental(&api, t, &mut items, d).expect("no fallback");
        let full = format!("{:?}", super::items_of(&api, t, false, nova_kit::icons::Mark::Shipper));
        assert_eq!(got, full, "the Working dot outlived its sub-thread");
    }

    /// A view drawn while a reply streams (a second view of the thread, `t<id>` beside `g<chat>`): the reply's fold
    /// (1057) moves its whole text into the newest row, so the next turn's end must not draw its start twice.
    #[gpui::test]
    fn rev1198_a_reply_folded_after_the_view_drew_its_start_is_drawn_once(cx: &mut gpui::TestAppContext) {
        use nova_data::sequence_core::event::AgentEvent;
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("rev1198-fold"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let text = |d: &str| AgentEvent::Text { delta: d.into() };
        let t = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            s.add_message(t, "user", "text", "hello").unwrap();
            s.record_event(t, "claude", "2026-11-12", &text("Alpha ")).unwrap();
            s.record_event(t, "claude", "2026-11-12", &text("Bravo ")).unwrap();
            t
        };
        let (mut items, d) = super::items_drawn(&api, t, false, nova_kit::icons::Mark::Shipper, None).unwrap();
        {
            let s = api.store.lock().unwrap();
            s.record_event(t, "claude", "2026-11-12", &text("Charlie")).unwrap();
            s.record_event(t, "claude", "2026-11-12", &AgentEvent::Done { summary: String::new() }).unwrap();
            assert_eq!(s.messages(t, 0, 100).unwrap().iter().filter(|m| m.role == "agent" && m.kind == "text").count(), 1, "folded into one row");
            s.add_message(t, "user", "text", "next").unwrap();
            s.add_message(t, "agent", "text", "on it").unwrap();
        }
        let got = rev1198_incremental(&api, t, &mut items, d).expect("no fallback");
        let full = format!("{:?}", super::items_of(&api, t, false, nova_kit::icons::Mark::Shipper));
        assert_eq!(got.matches("Alpha").count(), 1, "the reply's start drawn twice: {got}");
        assert_eq!(got, full);
    }

    /// 1198 review: a reaction stored after what a view drew changes an older row's pill, so the read after the cursor
    /// gives the thread back to a whole read instead of drawing only the new rows.
    #[gpui::test]
    fn a_reaction_after_the_cursor_reads_the_whole_thread_again(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("chat-incr-older"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (t, said) = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            let said = s.add_message(t, "agent", "text", "hi there").unwrap();
            s.add_message(t, "user", "text", "thanks").unwrap();
            (t, said)
        };
        let (_, d) = super::items_drawn(&api, t, false, nova_kit::icons::Mark::Shipper, None).unwrap();
        assert!(super::items_drawn(&api, t, false, nova_kit::icons::Mark::Shipper, Some(d)).is_some(), "control: nothing new reads after the cursor");
        api.toggle_reaction(t, said, "👍").unwrap();
        assert!(super::items_drawn(&api, t, false, nova_kit::icons::Mark::Shipper, Some(d)).is_none(), "the reaction's row was drawn as a new row only");
        let full = super::items_of(&api, t, false, nova_kit::icons::Mark::Shipper);
        assert!(full.iter().any(|i| matches!(i, Item::PilotLine { reactions, .. } | Item::Message { reactions, .. } | Item::Bubble { reactions, .. } if !reactions.is_empty())), "{full:?}");
    }

    /// A10 (S1 on the person's data): a message whose turn started a side thread carries the replies card — the
    /// thread's title, its reply count, a preview line per thread — and the card opens that thread beside the chat.
    #[gpui::test]
    fn a_message_with_a_side_thread_carries_the_replies_card_and_it_opens_beside(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("chat-replies-card"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (t, sub) = {
            let s = api.store.lock().unwrap();
            let t = s.create_thread("Launch", "claude", None).unwrap();
            s.add_message(t, "user", "text", "turn the plan into the signup form").unwrap();
            s.add_message(t, "agent", "text", "On it. Composer 2 builds.").unwrap();
            let sub = s.create_thread_as("Compare plans", "codex", Some(t), "chat", None).unwrap();
            s.add_message(sub, "user", "text", "Compare the plans").unwrap();
            s.add_message(sub, "agent", "text", "Pro is the pick.").unwrap();
            (t, sub)
        };
        let items = super::items_of(&api, t, false, nova_kit::icons::Mark::Shipper);
        let r = items
            .iter()
            .find_map(|i| match i {
                Item::Message { replies: Some(r), .. } => Some(r.clone()),
                _ => None,
            })
            .expect("the replies card under the reply");
        assert_eq!((r.count.as_ref(), r.title.as_ref(), r.thread), ("1 reply", "Compare plans", Some(sub)));
        assert_eq!(r.entries.len(), 1, "{:?}", r.entries);
        assert_eq!(r.entries[0].glyph, nova_kit::catalog::Provider::parse("codex").unwrap().icon(), "the thread's provider glyph");
        assert!(r.entries[0].meta.starts_with("codex, "), "speaker and when: {}", r.entries[0].meta);
        // The row says how the side thread stands. One that has not run says only when it last spoke.
        assert!(r.last.starts_with("Last reply "), "{}", r.last);
        let last = |status: &str| {
            api.store.lock().unwrap().set_status(sub, status).unwrap();
            let items = super::items_of(&api, t, false, nova_kit::icons::Mark::Shipper);
            items.iter().find_map(|i| match i { Item::Message { replies: Some(r), .. } => Some(r.last.to_string()), _ => None }).unwrap()
        };
        assert_eq!(last("running"), "Working");
        assert_eq!(last("waiting"), "Needs you");
        assert_eq!(last("failed"), "Failed now");
        assert_eq!(last("done"), "Finished now");
        // A message with no side threads carries no card.
        let empty = {
            let s = api.store.lock().unwrap();
            let e = s.create_thread("Empty", "claude", None).unwrap();
            s.add_message(e, "user", "text", "hi").unwrap();
            s.add_message(e, "agent", "text", "hello").unwrap();
            e
        };
        assert!(super::items_of(&api, empty, false, nova_kit::icons::Mark::Shipper).iter().all(|i| !matches!(i, Item::Message { replies: Some(_), .. })), "no replies card without a side thread");
        // The click opens the thread beside the chat, not a route away.
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(t)), cx));
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let ix = view.read_with(cx, |v, _| v.model.items.iter().position(|i| matches!(i, Item::Message { replies: Some(_), .. })).unwrap());
        let sel: &'static str = Box::leak(format!("replies-{ix}").into_boxed_str());
        let card = cx.debug_bounds(sel).expect("the replies card is drawn");
        assert!(cx.debug_bounds("thread-panel").is_none(), "closed before the click");
        cx.simulate_click(card.center(), Modifiers::none());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("thread-panel").is_some(), "the thread opens beside the chat");
        let panel = cx.update(|_, cx| view.read(cx).reply_panel.clone().unwrap());
        assert_eq!(panel.parent, ix, "under the message that holds it");
        assert_eq!(cx.update(|_, cx| panel.view.read(cx).model.key.to_string()), thread_key(sub), "the side thread itself");
    }

    /// `@` picker lists other top-level lanes (excluding the current thread) and Settings components, and inline
    /// `[[setting:...]]` / `[[lane:...]]` chips render in agent replies as clickable chips.
    #[gpui::test]
    fn at_picker_offers_other_lanes_and_settings_and_agent_chips_render(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("at-lanes-settings"), cx);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (here, other) = {
            let s = api.store.lock().unwrap();
            let here = s.create_thread("Current lane", "claude", None).unwrap();
            let other = s.create_thread("Release checklist", "claude", None).unwrap();
            s.add_message(here, "user", "text", "Turn on [[setting:Browser]] for [[lane:t2|Release checklist]]").unwrap();
            s.add_message(
                here,
                "assistant",
                "text",
                &format!("Check [[setting:Tools]] and [[lane:{}|Release checklist]]", thread_key(other)),
            )
            .unwrap();
            (here, other)
        };
        let (view, cx) = cx.add_window_view(|_, cx| ThreadView::new(data::source(cx).thread(&thread_key(here)), cx));
        cx.run_until_parked();
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }

        // Contract change (the `@` picker calls sessions; it once left every lane out): the `@` picker offers the
        // other thread as a session, its pick the lane chip, and never the current thread itself.
        let hits = |q: &str| {
            view.read_with(cx, |v, cx| {
                v.composer
                    .read(cx)
                    .mention_matches(q)
                    .into_iter()
                    .map(|m| (m.name.to_string(), m.hint.to_string(), m.insert.map(|s| s.to_string())))
                    .collect::<Vec<_>>()
            })
        };
        let lane_hits = hits("release");
        assert!(
            lane_hits.iter().any(|(n, h, ins)| n == "Release checklist"
                && h == "Session"
                && ins.as_deref() == Some(&format!("[[lane:{}|Release checklist]]", thread_key(other)))),
            "the other thread offered as a session: {lane_hits:?}"
        );
        assert!(!hits("current").iter().any(|(n, _, _)| n == "Current lane"), "never the thread itself");

        let setting_hits = view.read_with(cx, |v, cx| {
            v.composer
                .read(cx)
                .mention_matches("setting")
                .into_iter()
                .map(|m| (m.name.to_string(), m.insert.map(|s| s.to_string())))
                .collect::<Vec<_>>()
        });
        assert!(
            setting_hits
                .iter()
                .any(|(n, ins)| n == "Browser" && ins.as_deref() == Some("[[setting:Browser]]")),
            "Browser setting offered in @ picker: {setting_hits:?}"
        );
        assert!(
            setting_hits
                .iter()
                .any(|(n, ins)| n == "Permission" && ins.as_deref() == Some("[[setting:Permission]]")),
            "Permission setting offered in @ picker: {setting_hits:?}"
        );

        // Agent reply's inline `[[setting:Tools]]` and `[[lane:...]]` tokens drew as clickable chips.
        let agent_ix = view.read_with(cx, |v, _| {
            v.model
                .items
                .iter()
                .position(|i| matches!(i, Item::Message { who: super::super::data::Who::Pilot(_), .. }))
                .expect("agent reply item")
        });
        let s_sel: &'static str = Box::leak(format!("ref-{agent_ix}-0-setting").into_boxed_str());
        let l_sel: &'static str = Box::leak(format!("ref-{agent_ix}-1-lane").into_boxed_str());
        assert!(cx.debug_bounds(s_sel).is_some(), "agent setting chip drew ({s_sel})");
        assert!(cx.debug_bounds(l_sel).is_some(), "agent lane chip drew ({l_sel})");
    }

    #[test]
    fn group_for_thread_matches_groups_for_thread_chat_and_legacy_member() {
        use super::{group_for_thread, ChatMember};
        let booted = nova_data::testing::boot_temp("group-for-thread");
        let api = booted.api.clone();
        let (plain, owned, legacy, dm) = {
            let s = api.store.lock().unwrap();
            let plain = s.create_thread("Plain", "claude", None).unwrap();
            let owned = s.create_thread("Owned", "claude", None).unwrap();
            let chat = s.ensure_thread_chat(owned).unwrap();
            s.add_chat_member(&chat, &ChatMember::person("me", "Ana")).unwrap();
            let legacy = s.create_thread_as("Design", "claude", None, "member", None).unwrap();
            s.create_chat("legacy-design", "Design").unwrap();
            s.add_chat_member("legacy-design", &ChatMember::person("me", "Ana")).unwrap();
            s.add_chat_member(
                "legacy-design",
                &ChatMember::agent("claude", "Claude", "claude", nova_data::sequence_core::group::AgentOrigin::LocalOf { owner: "me".into() }),
            )
            .unwrap();
            let dm = s.create_thread("DM", "claude", None).unwrap();
            s.set_kv(&nova_data::sequence_core::teammates::dm_thread_key(dm), "lead").unwrap();
            (plain, owned, legacy, dm)
        };
        assert!(group_for_thread(&api, plain).is_none());
        assert!(group_for_thread(&api, dm).is_none());
        let g_owned = group_for_thread(&api, owned).expect("n<id> thread chat");
        assert_eq!(g_owned.chat.id, nova_data::sequence_core::groupchat::chat_id_of(owned));
        let g_legacy = group_for_thread(&api, legacy).expect("legacy member group chat");
        assert_eq!(g_legacy.chat.id, "legacy-design");
    }
}
