//! What one sees of the work of a turn: a sentence for each thing that it set out to do, what it thought, the services it used, the
//! lines it changed, and one quiet line for all else. Raw commands lie only behind that, in one block.

use nova_desk::{Line, Now, Part, RowId, Uses, words};
use nova_model::{Changes, ItemId, ThingId, Tool};
use stencil_ui::{Document, Event, ExitTransition, NodeId, ui};

use super::Vec2;
use super::rows::{lines, unfold};
use super::{sees, thinks};
use crate::clock;
use crate::nova::Nova;
use crate::start::Icon;

/// So many lines of a change stand there at once.
const LINES: usize = 6;

type At = (ThingId, RowId);

/// How high one line of what goes on is.
pub const LINE: f32 = 28.0;
/// A line stands for so many milliseconds before the next one comes, or a quick step would only flicker.
const STANDS: f64 = 400.0;
/// What a step says stands under it by itself once it runs for so many milliseconds, and goes so long after its end. A change
/// stays a little longer, so that one can read it.
const RUNS: f64 = 300.0;
const ENDS: f64 = 150.0;
const READS: f64 = 350.0;
/// What began so long ago came just now.
const LATELY: f64 = 2_000.0;

/// The newest things that it does. When the last of them came, and what comes once that stood long enough.
struct Newest {
    of: ThingId,
    came: f64,
    all: Vec<Now>,
    next: Option<Vec<Now>>,
    /// Of each step what stands under it by itself.
    under: Vec<(ItemId, Under)>,
    /// The next moment at which one of these comes or goes.
    wakes: Option<f64>,
}

#[derive(Clone, Copy, PartialEq)]
enum Under {
    /// It runs, and has said nothing yet.
    Nothing,
    /// It began just now, and comes at that time if the step still runs.
    Comes(f64),
    Stands,
    /// The step is over.
    Goes(f64),
    Gone,
}

pub fn live(doc: &mut Document, node: NodeId, of: ThingId, lines: &[Now]) {
    let last = |all: &[Now]| all.last().map(|it| it.id);
    let now = doc.now;
    let had = doc.take_state::<Newest>(node).filter(|it| it.of == of);
    let fresh = had.is_none();
    let mut it = had.unwrap_or(Newest { of, came: now, all: vec![], next: None, under: vec![], wakes: None });
    let left = it.came + STANDS - now;
    if !fresh && last(&it.all) != last(lines) && left > 0.0 {
        // Those that stand there say at once what became of them, and what somebody pressed opens.
        for line in &mut it.all {
            if let Some(new) = lines.iter().find(|new| new.id == line.id) {
                *line = new.clone();
            }
        }
        if it.next.replace(lines.to_vec()).is_none() {
            doc.after_for(node, left, move |doc| {
                let Some(it) = doc.state_mut::<Newest>(node) else { return };
                if let Some(next) = it.next.take() {
                    it.all = next;
                    it.came = now + left;
                    steps(doc, node);
                }
            });
        }
    } else {
        if last(&it.all) != last(lines) {
            it.came = now;
        }
        (it.all, it.next) = (lines.to_vec(), None);
    }
    doc.set_state(node, it);
    steps(doc, node);
}

/// Whether what a step says stands under it now.
fn under(it: &Now, was: Option<Under>, now: f64, still: bool) -> Under {
    let change = it.changes.is_some();
    let ago = (crate::nova::now() - it.since).max(0) as f64;
    match was {
        _ if it.open.is_some() => Under::Gone,
        _ if it.last.is_empty() => {
            if it.runs {
                Under::Nothing
            } else {
                Under::Gone
            }
        }
        // What went wrong stays until the same goes well.
        _ if !it.wrong.is_empty() => Under::Stands,
        Some(Under::Comes(at)) if it.runs => {
            if now < at {
                Under::Comes(at)
            } else {
                Under::Stands
            }
        }
        Some(Under::Stands) if it.runs => Under::Stands,
        _ if it.runs => {
            if ago < RUNS {
                Under::Comes(now + RUNS - ago)
            } else {
                Under::Stands
            }
        }
        // Nothing opens for a change that stood there when one came to this talk.
        None if change && !still && ago < LATELY => Under::Goes(now + READS),
        Some(Under::Nothing | Under::Comes(_)) if change && !still => Under::Goes(now + READS),
        Some(Under::Stands) => Under::Goes(now + if change { READS } else { ENDS }),
        Some(Under::Goes(at)) if now < at => Under::Goes(at),
        _ => Under::Gone,
    }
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

/// Each under the one before it, with what came of it at its end. A press opens it, also while it runs.
fn steps(doc: &mut Document, node: NodeId) {
    let (now, still) = (doc.now, doc.reduced_motion);
    let Some(it) = doc.state_mut::<Newest>(node) else { return };
    let of = it.of;
    let was = |id| it.under.iter().find(|it| it.0 == id).map(|it| it.1);
    let all: Vec<_> = it.all.iter().map(|line| (line.id, under(line, was(line.id), now, still))).collect();
    let next = all.iter().filter_map(|it| if let Under::Comes(at) | Under::Goes(at) = it.1 { Some(at) } else { None });
    let next = next.reduce(f64::min);
    let wakes = next.filter(|at| it.wakes.is_none_or(|was| was <= now || *at < was));
    it.wakes = wakes.or(it.wakes);
    it.under.clone_from(&all);
    let lines = it.all.clone();
    if let Some(at) = wakes {
        doc.after_for(node, (at - now).max(1.0), move |doc| steps(doc, node));
    }
    let newest = lines.len().saturating_sub(1);
    // Each of the two that roll has a node around it: beside each other the kit takes the second one for the first.
    ui!(retain doc, node =>
        <div class="told-live">
            for (n, (it, under)) in lines.iter().zip(&all).enumerate(), key = it.id {
                <div class="told-now" class:newest={n == newest} class:opened={it.open.is_some()} exit={ExitTransition::class("bye")}>
                    {|doc: &mut Document, at| line(doc, at, (of, it), n == newest)}
                    <div>{|doc: &mut Document, at| crate::unroll::rolls(doc, at, matches!(under.1, Under::Stands | Under::Goes(_)), |doc, at| says(doc, at, it))}</div>
                    <div>{|doc: &mut Document, at| crate::unroll::rolls(doc, at, it.open.is_some(), |doc, at| whole(doc, at, it))}</div>
                </div>
            }
        </div>
    );
}

fn line(doc: &mut Document, at: NodeId, (of, it): (ThingId, &Now), newest: bool) -> NodeId {
    let id = RowId { item: it.id, part: Part::Live };
    let changes = it.changes.filter(|_| !it.runs && it.wrong.is_empty());
    let came = if it.wrong.is_empty() && changes.is_none() { &*it.came } else { "" };
    let mut lit = None;
    let node = ui!(retain doc, at =>
        <button class="told-does" aria-expanded={it.open.is_some().to_string()} on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, of, id)}>
            if it.wrong.is_empty() { <i:{icon(it)}/> } else { <span class="told-cross">{|doc: &mut Document, at| super::crew::over(doc, at, true, false)}</span> }
            if !it.who.is_empty() { <span class="told-who">{&it.who}</span> }
            if it.runs && newest { <span ref={&mut lit} class="fades told-what step-lit told-lit">{it.words()}</span> } else { <span class="fades told-what">{it.words()}</span> }<span class="arrow"><i:{Icon::ChevronRight12} class="small"/></span>
            <span class="told-figure digits">
                if it.times > 1 && !it.runs { <span class="times">{format!("{} times", it.times)}</span> }
                if it.runs { <span class="told-long">{|doc: &mut Document, at| clock::short(doc, at, it.since)}</span> }
                if let Some(c) = changes { {|doc: &mut Document, at| lines(doc, at, c.added, c.removed)} }
                if !it.wrong.is_empty() { <span class="told-result told-wrong">{&it.wrong}</span> } else if !came.is_empty() { <span class="told-result">{came}</span> }
            </span>
        </button>
    );
    clock::shine(doc, lit, clock::Light::Words);
    node
}

/// The last lines of what it says, as they come: with the picture that its clock needs, however much it says. Of a change the
/// lines that it changes.
fn says(doc: &mut Document, at: NodeId, it: &Now) -> NodeId {
    let change = it.changes.is_some();
    let of = |n: usize| if change { part(&it.last[n]) } else { ("", &*it.last[n]) };
    let now = !it.runs;
    let more = if it.more > 0 { words::many(it.more, "more line", "more lines") } else { String::new() };
    ui!(retain doc, at =>
        <div class="told-says" class:told-code={change} class:wrong={!it.wrong.is_empty()}>
            for n in 0..it.last.len(), key = n {
                <div class={of(n).0}>{|doc: &mut Document, at| clock::holds(doc, at, of(n).1, now)}</div>
            }
            if !more.is_empty() { <p class="digits">{&more}</p> }
        </div>
    )
}

/// All of it: what it ran or which file, and what came out until now.
fn whole(doc: &mut Document, at: NodeId, it: &Now) -> NodeId {
    let Some(open) = &it.open else { return ui!(retain doc, at => <div class="told-came"></div>) };
    let change = it.changes.is_some();
    let none = open.out.is_empty();
    ui!(retain doc, at =>
        <div class="told-came">
            if !open.whole.is_empty() { <pre class="told-ran scrolls">{&open.whole}</pre> }
            if change && !none {
                <div class="told-code scrolls open">for (n, (is, line)) in open.out.lines().map(part).enumerate(), key = n { <pre class={is}>{if line.is_empty() { " " } else { line }}</pre> }</div>
            } else if !none {
                <div class="told-out" class:goes-on={it.runs}>{|doc: &mut Document, at| {
                    let node = clock::holds(doc, at, &open.out, !it.runs);
                    doc.add_class(node, "scrolls");
                    node
                }}</div>
            } else if !it.runs {
                <p>"Nothing came out of it"</p>
            }
        </div>
    )
}

/// Steps that run said more, and nothing else is another: it stands there with the next second, and costs no picture of its own.
pub fn says_more(doc: &mut Document, live: NodeId, lines: &[Now]) {
    let Some(node) = doc.parent(live) else { return };
    let Some(newest) = doc.state_mut::<Newest>(node) else { return };
    let new = |id: ItemId| lines.iter().find(|it| it.id == id);
    for line in newest.all.iter_mut().chain(newest.next.iter_mut().flatten()) {
        new(line.id).into_iter().for_each(|it| line.clone_from(it));
    }
    let all: Vec<_> = newest.all.iter().map(|it| it.id).collect();
    let nodes = doc.query_all_in(live, ".told-now:not(.bye)").unwrap_or_default();
    for (node, line) in nodes.into_iter().zip(all).filter_map(|(node, id)| Some((node, new(id)?))) {
        let last = doc.query_all_in(node, ".told-says pre").unwrap_or_default();
        last.iter().zip(&line.last).for_each(|(node, says)| clock::held(doc, *node, says));
        if let Some(open) = &line.open {
            let out = doc.query_all_in(node, ".told-out pre").unwrap_or_default();
            out.iter().for_each(|node| clock::held(doc, *node, &open.out));
        }
    }
}

/// How far down one could go in what a step says.
struct Ends(f32);

/// What a step says goes on at its end, unless somebody went up in it. That of one that is over is read from its beginning.
fn follows(doc: &mut Document, out: NodeId) {
    if doc.closest(out, ".goes-on").is_none() {
        return;
    }
    let most = doc.max_scroll(out).y;
    let was = doc.state::<Ends>(out).map(|it| it.0);
    if was.is_none_or(|was| (was - most).abs() > 0.5 && doc.node(out).scroll.y >= was - 1.0) {
        doc.set_scroll(out, 0.0, most);
    }
    if was != Some(most) {
        doc.set_state(out, Ends(most));
    }
}

/// Where each line stood.
struct Stood(Vec<(NodeId, f32)>);

/// Once all is laid out: a line that stands elsewhere now goes there from where it stood.
pub fn moves(doc: &mut Document, live: NodeId) {
    for out in doc.query_all_in(live, ".told-out pre").unwrap_or_default() {
        follows(doc, out);
    }
    let lines = doc.query_all_in(live, ".told-now:not(.bye)").unwrap_or_default();
    let now: Vec<_> = lines.iter().map(|it| (*it, doc.offset_in(*it, live).y)).collect();
    let was = doc.take_state::<Stood>(live).map(|it| it.0).unwrap_or_default();
    if !doc.reduced_motion {
        for (node, y) in &now {
            let from = was.iter().find(|it| it.0 == *node).map(|it| it.1 - y);
            // What unrolls over it takes it along by itself.
            if let Some(by) = from.filter(|by| *by > LINE / 2.0) {
                crate::glide::goes(doc, *node, Vec2::new(0.0, by), crate::glide::SLIDES);
            }
        }
    }
    doc.set_state(live, Stood(now));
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
