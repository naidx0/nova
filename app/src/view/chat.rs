//! One session's chat. Only the rows near the view exist; the list holds the place of the others.

use std::rc::Rc;

use nova_model::{Block, Call, Changes, FileDiff, Id, Kind as Work, Line, Side, Tool};
use stencil_ui::{Document, Event, ItemSelection, NodeId, ui};

use super::{Shared, dots::css, icons::Icon, md};
use crate::{
    rows::{self, Kind, Row},
    state::{Input, State, Talk, working_on},
};

/// Scrolled up further than this, a chat stays where the person put it.
const NEAR: f32 = 50.0;
/// A change in a chat shows this many lines; the Changes pane has them all.
const LINES: usize = 40;

/// One chat on screen and whether it shows its end.
pub struct Scroll {
    session: Id,
    node: NodeId,
    end: bool,
}

pub fn draw(doc: &mut Document, parent: NodeId, shared: &Rc<Shared>, session: &Id) -> NodeId {
    let state = &*shared.state.borrow();
    let empty = Talk::default();
    let talk = state.talk(session).unwrap_or(&empty);
    let moving = |at: usize| state.moving.contains(&(session.clone(), at));
    let rows: Rc<[Row]> = rows::rows(&talk.blocks, |at| state.is_unfolded(session, at), moving).into();
    let gaps = gaps(&talk.blocks, &rows);
    let stamps: Vec<(u64, u64)> = {
        let reveals = shared.reveals.borrow();
        let stamp = |(r, gap): (&Row, &u8)| {
            let words = reveals.get(session, r.at).map(|w| (w.len(), w.ages(doc.now).count()));
            let open = state.is_unfolded(session, r.at);
            let last = unfinished(state, session, r.at);
            let seen = stencil_hash::hash((talk.stamps[r.at], r.shut, open, moving(r.at), gap, words, last));
            // A row whose block becomes another kind is another row.
            (r.key() << 3 | kind(&talk.blocks[r.at]), seen)
        };
        rows.iter().zip(&gaps).map(stamp).collect()
    };
    let heights: Vec<f32> =
        rows.iter().zip(&gaps).map(|(r, gap)| height(&talk.blocks[r.at], *r) + f32::from(*gap)).collect();
    let mut body = NodeId::default();
    let (of, id, scrolled_in) = (Rc::clone(shared), session.clone(), Rc::clone(shared));
    let node = ui!(retain doc, parent =>
        <div ref={&mut body} class="body sc" tabindex="0" role="log" aria-label="Chat"
            on:scroll={move |doc: &mut Document, ev: &mut Event| scrolled(doc, &scrolled_in, ev.current)}>
            <VirtualList class="col" rows={stamps} selection={ItemSelection::Mount}
                estimate={move |index: usize, _: &u64| heights.get(index).copied().unwrap_or(22.0)}>
                |index, _key| <div class="it" style:padding-top={f32::from(gaps[index])}>
                    {|doc: &mut Document, at| row(doc, at, &of.state.borrow(), &of, &id, rows[index])}
                </div>
            </VirtualList>
        </div>
    );
    keep_end(doc, shared, body, session);
    node
}

/// From now on `node` shows its end while it grows.
pub fn keep_end(doc: &Document, shared: &Shared, node: NodeId, session: &Id) {
    let mut scrolls = shared.scrolls.borrow_mut();
    if !scrolls.iter().any(|s| s.node == node) {
        scrolls.retain(|s| doc.contains(s.node));
        scrolls.push(Scroll { session: session.clone(), node, end: true });
    }
}

pub fn scrolled(doc: &Document, shared: &Shared, node: NodeId) {
    let left = doc.max_scroll(node).y - doc.node(node).scroll.y;
    if let Some(scroll) = shared.scrolls.borrow_mut().iter_mut().find(|s| s.node == node) {
        scroll.end = left < NEAR;
    }
}

/// Chats that showed their end show it again after they grew.
pub fn follow(doc: &mut Document, shared: &Shared) {
    for scroll in shared.scrolls.borrow().iter().filter(|s| s.end) {
        if !doc.contains(scroll.node) {
            continue;
        }
        let end = doc.max_scroll(scroll.node).y;
        if (doc.node(scroll.node).scroll.y - end).abs() >= 0.5 {
            doc.set_scroll(scroll.node, 0.0, end);
        }
    }
}

/// Goes to the end, for someone who just said something.
pub fn to_end(shared: &Shared, session: &str) {
    for scroll in shared.scrolls.borrow_mut().iter_mut().filter(|s| s.session == session) {
        scroll.end = true;
    }
}

/// A problem ended the last turn, so the same request can be sent again.
fn unfinished(state: &State, session: &Id, at: usize) -> bool {
    let after = state.talk(session).and_then(|t| t.blocks.get(at..)).unwrap_or_default();
    matches!(after.first(), Some(Block::Problem { .. }))
        && !state.is_working(session)
        && !after[1..].iter().any(|b| matches!(b, Block::You { .. } | Block::Problem { .. }))
}

fn kind(block: &Block) -> u64 {
    match block {
        Block::You { .. } => 0,
        Block::Work { .. } => 1,
        Block::Say { .. } => 2,
        Block::Diff(_) => 3,
        Block::Ended { .. } => 4,
        Block::Problem { .. } => 5,
    }
}

/// The room above each row.
fn gaps(blocks: &[Block], rows: &[Row]) -> Vec<u8> {
    let mut before: Option<&Block> = None;
    rows.iter()
        .map(|row| {
            let block = &blocks[row.at];
            if row.shut {
                return 0;
            }
            match (before.replace(block), block) {
                (None, _) | (Some(Block::Work { .. }), Block::Work { .. }) => 0,
                (Some(Block::You { .. }), _) | (_, Block::You { .. }) => 16,
                _ => 12,
            }
        })
        .collect()
}

/// A guess at a row's height until it is drawn.
fn height(block: &Block, row: Row) -> f32 {
    let lines = |text: &str| text.lines().map(|l| 1 + l.len() / 90).sum::<usize>().max(1) as f32;
    match block {
        _ if row.shut => 0.0,
        Block::You { text, .. } => 14.0 + 22.0 * lines(text),
        Block::Say { text, .. } => 22.0 * lines(text),
        Block::Diff(diff) => 40.0 + 20.0 * diff.lines.len().min(LINES) as f32,
        Block::Work { .. } => 24.0,
        Block::Ended { .. } | Block::Problem { .. } => 20.0,
    }
}

fn row(doc: &mut Document, at: NodeId, state: &State, shared: &Shared, session: &Id, row: Row) -> NodeId {
    let Some(block) = state.talk(session).and_then(|t| t.blocks.get(row.at)) else {
        return ui!(retain doc, at => <div></div>);
    };
    let moving = state.moving.contains(&(session.clone(), row.at));
    let fold = Input::Fold { session: session.clone(), at: row.at };
    let reveals = shared.reveals.borrow();
    let words = reveals.get(session, row.at);
    let ages: Vec<f64> = words.map(|w| w.ages(doc.now).collect()).unwrap_or_default();
    match block {
        Block::You { text, queued } => ui!(retain doc, at =>
            <div class="mine"><div class="me" class:in={moving} class:nxt={*queued}>{text}</div></div>
        ),
        Block::Say { text, .. } => {
            let node = ui!(retain doc, at => <div class="md"></div>);
            md::draw(doc, node, words.map_or(text, |w| w.shown(text)), &ages);
            node
        }
        Block::Work { title, text, calls, done } => {
            let mut thought = NodeId::default();
            let some = !text.is_empty() || !calls.is_empty();
            let open = !done || state.is_unfolded(session, row.at);
            let turn = state.moving.iter().any(|(id, end)| id == session && *end > row.at);
            // While it works the mark says what it does now, afterwards what it was mostly about.
            let kind = match calls.last() {
                _ if *done => calls.iter().map(|c| c.kind).max_by_key(|k| *k as u8),
                Some(call) if call.took_ms.is_none() => Some(call.kind),
                _ => None,
            };
            let node = ui!(retain doc, at =>
                <div class="gr" class:c={row.shut} class:grow={turn && !row.shut && *done}><div>
                    if some && *done {
                        <button class="hd" aria-expanded={open.to_string()} on:click={fold}>
                            {|doc: &mut Document, at| kind_mark(doc, at, kind, false)}<span>{title}</span>
                        </button>
                    } else {
                        <div class="hd">
                            {|doc: &mut Document, at| kind_mark(doc, at, kind, !done)}<span class:sh={!done}>{working_on(title, text, calls)}</span>
                        </div>
                    }
                    <div class="gr" class:c={!open}><div>
                        <p ref={&mut thought} class="th" class:gone={text.is_empty()}></p>
                        if !calls.is_empty() && *done {
                            <div class="tls">
                                for (i, c) in calls.iter().enumerate(), key = i {
                                    <div>{|doc: &mut Document, at| call(doc, at, c, None)}</div>
                                }
                            </div>
                        }
                    </div></div>
                </div></div>
            );
            md::plain(doc, thought, words.map_or(text, |w| w.shown(text)), &ages);
            node
        }
        Block::Ended { took_ms, status } => {
            let open = matches!(row.kind, Kind::Fold { open: true });
            ui!(retain doc, at =>
                <button class="fo" class:op={open} aria-expanded={open.to_string()} on:click={fold}>
                    <span>{rows::fold_title(*took_ms, *status)}</span><i:right/>
                </button>
            )
        }
        Block::Diff(file) => diff(doc, at, file),
        Block::Problem { text } => {
            // The engine's words for a turn it did not live to end.
            let cut = text == "This run ended when the app closed.";
            let words = if cut { "Nova's engine stopped before this was finished." } else { text };
            ui!(retain doc, at =>
                <div class="bad" role="alert"><i class="mk"><i:ask/></i><span>{words}</span>
                    if unfinished(state, session, row.at) {
                        <button class="b" title="Send the same request again" on:click={Input::Again(session.clone())}>"Go on"</button>
                    }
                </div>
            )
        }
    }
}

/// The icon of a kind of work, in its colour while it is live.
fn kind_mark(doc: &mut Document, at: NodeId, kind: Option<Work>, live: bool) -> NodeId {
    let kind = kind.unwrap_or(Work::Think);
    let colour = live.then(|| css(kind));
    ui!(retain doc, at => <i class="mk" style:color={colour.as_deref()}><i:{Icon::from(kind)}/></i>)
}

/// One call: its kind, what it was made on, what came of it and how long it took.
pub fn call(doc: &mut Document, at: NodeId, call: &Call, at_ms: Option<u64>) -> NodeId {
    let took =
        call.took_ms.map(|ms| if ms > 999 { format!("{:.1} s", ms as f64 / 1000.0) } else { format!("{ms} ms") });
    ui!(retain doc, at =>
        <div class="tw" class:timed={at_ms.is_some()} class:now={call.took_ms.is_none()}>
            if let Some(ms) = at_ms { <span class="sm">{rows::minutes(ms / 1000)}</span> }
            <i class="mk" style:color={css(call.kind).as_str()}><i:{Icon::from(call.kind)}/></i>
            <span>{&call.target}</span><em>{if call.failed && call.result.is_empty() { "Failed" } else { &call.result }}</em><span class="sm end">{took}</span>
        </div>
    )
}

fn diff(doc: &mut Document, at: NodeId, file: &FileDiff) -> NodeId {
    let more = file.lines.len().saturating_sub(LINES);
    ui!(retain doc, at =>
        <div class="code">
            <div class="f"><span>{&file.path}</span><span>{counts(file.added, file.removed)}</span></div>
            for (i, l) in file.lines.iter().take(LINES).enumerate(), key = i {
                <div>{|doc: &mut Document, at| line(doc, at, l)}</div>
            }
            if more > 0 {
                <button class="more" on:click={Input::Side(Tool::Changes)}>{format!("{more} more lines")}</button>
            }
        </div>
    )
}

pub fn line(doc: &mut Document, at: NodeId, line: &Line) -> NodeId {
    ui!(retain doc, at =>
        <div class="ln" class:pl={line.side == Side::Added} class:mi={line.side == Side::Removed}>
            <i>{line.number.map(|n| n.to_string())}</i>{&line.text}
        </div>
    )
}

/// The lines a session changed, when they were counted.
pub fn changed(changes: Changes) -> Option<String> {
    (changes.added + changes.removed > 0).then(|| counts(changes.added, changes.removed))
}

pub fn counts(added: u32, removed: u32) -> String {
    format!("+{added} \u{2212}{removed}")
}

/// A session that was asked for and is not there yet.
pub fn starting(doc: &mut Document, parent: NodeId, text: &str) -> NodeId {
    ui!(retain doc, parent =>
        <div class="body sc"><div class="col">
            <div class="mine"><div class="me">{text}</div></div>
            <div class="hd g16">
                {|doc: &mut Document, at| kind_mark(doc, at, None, true)}<span class="sh">"Starting"</span>
            </div>
        </div></div>
    )
}
