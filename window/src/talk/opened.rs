//! What one sees of the work of a turn: a sentence for each thing that it set out to do, what it thought, the services it used, the
//! lines it changed, and one quiet line for all else. Raw commands lie only behind that, in one block.

use nova_desk::{Line, Now, RowId, Uses};
use nova_model::{Changes, ThingId, Tool};
use stencil_ui::{Document, Event, ExitTransition, NodeId, ui};

use super::rows::{lines, unfold};
use super::{sees, thinks};
use crate::nova::Nova;
use crate::start::Icon;

/// So many lines of a change stand there at once.
const LINES: usize = 6;

type At = (ThingId, RowId);

/// How high the newest three lines of work are together, and the one line over them.
pub const LIVE: f32 = 84.0;
pub const QUIET: f32 = 26.0;
const LINE: usize = 28;
/// A line stands for so many milliseconds before the next one comes, or a quick step would only flicker.
const STANDS: f64 = 400.0;

/// The newest things that it does. When the last of them came, and what comes once that stood long enough.
struct Newest(f64, Vec<Now>, Option<Vec<Now>>);

pub fn live(doc: &mut Document, node: NodeId, lines: &[Now]) {
    let last = |all: &[Now]| all.last().map(|it| it.id);
    let now = doc.now;
    let had = doc.state::<Newest>(node).map(|it| (it.0, last(&it.1) == last(lines), it.2.is_some()));
    let left = had.map_or(0.0, |it| it.0 + STANDS - now);
    if let Some((_, false, waits)) = had
        && left > 0.0
    {
        if let Some(it) = doc.state_mut::<Newest>(node) {
            it.2 = Some(lines.to_vec());
        }
        if !waits {
            doc.after_for(node, left, move |doc| {
                if let Some(next) = doc.state_mut::<Newest>(node).and_then(|it| it.2.take()) {
                    doc.set_state(node, Newest(doc.now, next.clone(), None));
                    steps(doc, node, &next);
                }
            });
        }
        return;
    }
    let came = had.filter(|it| it.1).map_or(now, |it| it.0);
    doc.set_state(node, Newest(came, lines.to_vec(), None));
    steps(doc, node, lines);
}

/// One step in a line, as it stands among what the agent thinks.
pub fn one(doc: &mut Document, at: NodeId, it: &Now, newest: bool) -> NodeId {
    ui!(retain doc, at =>
        <div class="thinks-step">
            if it.wrong.is_empty() { <i:{icon(it)}/> } else { <span class="told-cross">{|doc: &mut Document, at| super::crew::over(doc, at, true, false)}</span> }
            if !it.who.is_empty() { <span class="told-who">{&it.who}</span> }
            <span class="fades told-what" class:shone={it.runs && newest}>{&it.says}</span>
        </div>
    )
}

fn icon(it: &Now) -> Icon {
    match it.sign {
        Uses::Service(key) => crate::control::connect::mark_of(key),
        Uses::Read => Icon::FileText,
        Uses::Write => Icon::Pencil,
        Uses::Run => Icon::Terminal,
        Uses::Search => Icon::Search,
        Uses::Web => Icon::Globe,
        Uses::Deed => Icon::Monitor,
    }
}

/// Each at its place. One that comes rises from under the last, and the others go up for it.
fn steps(doc: &mut Document, node: NodeId, lines: &[Now]) {
    let newest = lines.len().saturating_sub(1);
    ui!(retain doc, node =>
        <div class="told-live">
            for (n, it) in lines.iter().enumerate(), key = it.id {
                <div class="told-now" class:newest={n == newest} style:--at={&*format!("{}px", n * LINE)} exit={ExitTransition::class("bye")}>
                    if it.wrong.is_empty() { <i:{icon(it)}/> } else { <span class="told-cross">{|doc: &mut Document, at| super::crew::over(doc, at, true, false)}</span> }
                    if !it.who.is_empty() { <span class="told-who">{&it.who}</span> }
                    <span class="fades told-what" class:shone={it.runs && n == newest}>{&it.says}</span>
                    if !it.wrong.is_empty() { <span class="told-figure told-result told-wrong digits">{&it.wrong}</span> }
                </div>
            }
        </div>
    );
}

pub fn chapter(
    doc: &mut Document,
    node: NodeId,
    (thing, id): At,
    ([name, figure], services): ([&str; 2], &[&str]),
    changes: Option<Changes>,
    wrong: bool,
    open: bool,
) -> NodeId {
    // What stands under it says the rest.
    let (figure, changes) = if open && !wrong { ("", None) } else { (figure, changes) };
    ui!(retain doc, node =>
        <button class="told-head" class:wrong={wrong} class:open={open} aria-expanded={open.to_string()} on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, thing, id)}>
            <span class="fades">{name}</span><span class="arrow"><i:{Icon::ChevronRight12} class="small"/></span>
            <span class="told-figure digits">if !services.is_empty() { <span class="told-signs">for (n, key) in services.iter().enumerate(), key = n { <i:{crate::control::connect::mark_of(key)}/> }</span> } if let Some(c) = changes { {|doc: &mut Document, at| lines(doc, at, c.added, c.removed)} } if !figure.is_empty() { <span class="told-result">{figure}</span> }</span>
        </button>
    )
}

/// Two lines of it, and a press shows all.
pub fn thinks(doc: &mut Document, node: NodeId, nova: &Nova, (thing, id): At, text: &str, open: bool) -> NodeId {
    let plain = if open { String::new() } else { nova_model::plain_line(text) };
    ui!(retain doc, node =>
        <div class="told-thought" class:thought={open} role="button" aria-expanded={open.to_string()} aria-label="All of the thought" on:click={move |doc: &mut Document, ev: &mut Event| {
            if stencil_ui::input::selection_text(doc).is_empty() {
                unfold(doc, ev, thing, id);
            }
        }}>if open { {|doc: &mut Document, at| thinks::says(doc, at, nova, thing, text, None)} } else { <p>{&plain}</p> }</div>
    )
}

pub fn service(
    doc: &mut Document,
    node: NodeId,
    (thing, id): At,
    key: &str,
    [name, says, figure]: [&str; 3],
    open: bool,
) -> NodeId {
    let sign = crate::control::connect::mark_of(key);
    ui!(retain doc, node =>
        <button class="told-service" aria-expanded={open.to_string()} on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, thing, id)}>
            <i:{sign}/><span class="told-who">{name}</span><span class="fades told-what">{says}</span><span class="told-figure digits"><span class="told-result">{figure}</span></span>
        </button>
    )
}

/// A line of a change without its sign, and whether it came or went.
fn part(line: &str) -> (&'static str, &str) {
    match line.as_bytes().first() {
        Some(b'+') => ("told-more", &line[1..]),
        Some(b'-') => ("told-less", &line[1..]),
        Some(b'@') => ("told-where", line[1..].trim_start_matches('@').trim()),
        Some(b' ') => ("told-same", &line[1..]),
        _ => ("told-same", line),
    }
}

pub fn change(
    doc: &mut Document,
    node: NodeId,
    nova: &Nova,
    (thing, id): At,
    (path, out): (&str, &str),
    changes: Changes,
    open: bool,
) -> NodeId {
    let mut all: Vec<_> = out.lines().map(part).collect();
    let whole = all.len();
    if !open {
        let new = |it: &(&str, &str)| matches!(it.0, "told-more" | "told-less");
        let from = all.iter().position(|it| new(it)).unwrap_or(0);
        all = all.into_iter().skip(from).filter(|it| it.0 != "told-where").take(LINES).collect();
        all.truncate(all.iter().rposition(|it| new(it)).map_or(0, |it| it + 1));
    }
    // It begins at the left edge, however deep it stands in its file.
    let depth = |it: &str| it.len() - it.trim_start_matches(' ').len();
    let said = all.iter().filter(|it| it.0 != "told-where" && !it.1.trim().is_empty());
    let deep = said.map(|it| depth(it.1)).min().unwrap_or(0);
    let all =
        all.into_iter().map(|(is, line)| (is, if is == "told-where" { line } else { line.get(deep..).unwrap_or("") }));
    ui!(retain doc, node =>
        <div class="told-change" data-tab-file={path}>
            <button class="told-file" disabled={whole <= 1} title={path} aria-expanded={open.to_string()} on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, thing, id)}>
                <span class="fades">{nova.desk.file_called(path)}</span><span class="told-figure digits">{|doc: &mut Document, at| lines(doc, at, changes.added, changes.removed)}</span>
            </button>
            if whole > 0 { <div class="told-code scrolls" class:open={open}>for (n, (is, line)) in all.enumerate(), key = n { <pre class={is}>{if line.is_empty() { " " } else { line }}</pre> }</div> }
        </div>
    )
}

pub fn quiet(
    doc: &mut Document,
    node: NodeId,
    (thing, id): At,
    [says, figure]: [&str; 2],
    wrong: bool,
    open: bool,
) -> NodeId {
    ui!(retain doc, node =>
        <button class="told-quiet" class:wrong={wrong} aria-expanded={open.to_string()} on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, thing, id)}>
            <span class="digits fades">{|doc: &mut Document, at| crate::count::bare(doc, at, says)}</span><span class="arrow"><i:{Icon::ChevronRight12} class="small"/></span>
            <span class="told-figure digits"><span class="told-result">{figure}</span></span>
        </button>
    )
}

/// One of those in a block: the command as it was, or what was done with which file. A press shows what came out of it, or the
/// picture that it read.
pub fn step(
    doc: &mut Document,
    node: NodeId,
    nova: &Nova,
    (thing, id): At,
    it: &Line,
    [first, last]: [bool; 2],
) -> NodeId {
    let of = it.whole.trim();
    let runs = it.tool == Some(&Tool::Run) && !of.is_empty();
    let says = match () {
        () if runs && it.open => of.to_owned(),
        () if runs => of.lines().next().unwrap_or_default().to_owned(),
        () => format!("{} {}", it.verb, it.thing).trim().to_owned(),
    };
    let result = it.came().unwrap_or_default();
    let out = it.out.trim_end();
    let none = out.is_empty() && !it.thought && it.wrong.is_none() && !it.live;
    let shot = it.reads.last().filter(|it| !it.path.is_empty() && sees::is_there(nova, thing, it));
    let shot = shot.map(|it| it.kept.to_owned());
    // Under a thought that is only its headline there is nothing.
    let opens = shot.is_none() && !(it.thought && out.is_empty());
    ui!(retain doc, node =>
        <div class="told-step" class:first={first} class:last={last} class:wrong={it.wrong.is_some()}>
            <button class="told-line" disabled={!opens && shot.is_none()} aria-expanded={opens.then(|| it.open.to_string())} on:click={move |doc: &mut Document, ev: &mut Event| match shot.clone() {
                Some(kept) => crate::press::open(doc, move |n| crate::files::looks_at(n, thing, &kept)),
                None => unfold(doc, ev, thing, id),
            }}>
                if it.wrong.is_some() { <span class="told-cross">{|doc: &mut Document, at| super::crew::over(doc, at, true, false)}</span> }
                <pre class:fades={!it.open} class:told-plain={!runs}>{&says}</pre><span class="told-figure told-result digits">if it.times > 1 { <span class="times">{format!("{} times", it.times)}</span> } {result}</span>
            </button>
            if !it.last.is_empty() {
                <div class="gave-last">for (i, line) in it.last.iter().enumerate(), key = i { <pre class:fades={i > 0}>{*line}</pre> }</div>
            }
            {|doc: &mut Document, at| crate::unroll::rolls(doc, at, it.open, |doc, at| ui!(retain doc, at =>
                <div class="told-came" class:thought={it.thought}>
                    if it.thought { {|doc: &mut Document, at| thinks::says(doc, at, nova, thing, out, None)} } else if none { <p>"Nothing came out of it"</p> } else { <pre class="scrolls">{out}</pre> }
                </div>
            ))}
        </div>
    )
}
