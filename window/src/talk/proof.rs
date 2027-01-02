//! What proves work on code, in the one line at its end: the tests, what was measured before and after, and the lines. A press on
//! one of the three opens it right under the line.

use nova_desk::{Changed, Part, Proof, Proves, RowId, Stand, TestRun, words};
use nova_model::{ItemId, Ms, ThingId, plugs, proof::Measured};
use stencil_ui::{Document, Event, NodeId, ui};

use super::rows::{lines, unfold};
use crate::changes;
use crate::nova::Nova;
use crate::press::press;
use crate::start::Icon;
use crate::unroll::rolls;

/// "214 ms", and "12%" as anybody writes it.
fn with_unit(number: &str, unit: &str) -> String {
    if unit == "%" { format!("{number}%") } else { format!("{number} {unit}") }
}

/// "612 to 214 ms".
fn both(it: &Measured) -> String {
    format!("{} to {}", it.before, with_unit(&it.after, &it.unit))
}

/// What one hears of all numbers: each with its name, and which is which.
fn heard(all: &[Measured]) -> String {
    let one = |it: &Measured| {
        let name = if it.name.is_empty() { &it.command } else { &it.name };
        format!("{name}: {} before, {} after", with_unit(&it.before, &it.unit), with_unit(&it.after, &it.unit))
    };
    format!("Measured. {}", all.iter().map(one).collect::<Vec<_>>().join(". "))
}

fn heard_lines(it: &Proof) -> String {
    let lines = [(it.added, "added"), (it.removed, "removed")].into_iter().filter(|it| it.0 > 0);
    let lines = lines.map(|(n, how)| format!("{} {how}", words::many(n as usize, "line", "lines")));
    let lines = lines.collect::<Vec<_>>().join(", ");
    let files = words::many(it.files, "file", "files");
    if lines.is_empty() { format!("{files} changed") } else { format!("{lines} in {files}") }
}

/// The three as one reads them, for whoever copies the talk.
pub fn says(it: &Proof) -> String {
    let mut all: Vec<_> = it.plan.iter().cloned().chain(it.tests.iter().map(|it| it.says.clone())).collect();
    all.extend(
        it.numbers.iter().map(
            |one| {
                if one.name.is_empty() { both(one) } else { format!("{}: {}", one.name, both(one)) }
            },
        ),
    );
    let lines = words::lines(it.added, it.removed);
    let files = words::many(it.files, "file", "files");
    all.push(if lines.is_empty() { files } else { format!("{lines} in {files}") });
    all.extend((it.unsure > 0).then(|| words::unsure(it.unsure)));
    all.join("\n")
}

/// The line, with what is told of the answer at its right edge, and under it the one of the three that is open.
pub fn draw(
    doc: &mut Document,
    node: NodeId,
    nova: &Nova,
    (thing, id): (ThingId, RowId),
    it: &Proof,
    told: impl FnOnce(&mut Document, NodeId) -> NodeId,
) -> NodeId {
    let of = move |part| RowId { part, ..id };
    let lacks = |part| nova.desk.lacks_lines(thing, of(part)).filter(|it| !it.1).map(|it| it.0);
    let (ran, bars, changed) = match &it.open {
        Some(Proves::Tests(it)) => (Some(it), false, None),
        Some(Proves::Numbers) => (None, true, None),
        Some(Proves::Lines(all, more)) => (None, false, Some((all, *more))),
        None => (None, false, None),
    };
    ui!(retain doc, node =>
        <div class="proof">
            <div class="proof-line digits" role="group" aria-label="Checks for this work">
                <div class="proof-three">
                    if let Some(says) = &it.plan { <span class="proof-one proof-plan">{says}</span> }
                    match &it.tests {
                        Some(it) if it.opens() => <button class="proof-one proof-tests" class:open={ran.is_some()} class:quiet={!matches!(it.is, Stand::Passed | Stand::Failed)} class:wrong={it.is == Stand::Failed}
                            aria-expanded={ran.is_some().to_string()} on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, thing, of(Part::Tests))}>
                            {|doc: &mut Document, at| sign(doc, at, it.is)}<span>{&it.says}</span>{|doc: &mut Document, at| arrow(doc, at)}
                        </button>,
                        // There is nothing to open.
                        Some(it) => <span class="proof-one proof-never quiet">{|doc: &mut Document, at| sign(doc, at, it.is)}<span>{&it.says}</span></span>,
                        None => {}
                    }
                    if let Some(first) = it.numbers.first() {
                        <button class="proof-one proof-numbers" class:open={bars} aria-expanded={bars.to_string()} aria-label={heard(&it.numbers)} on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, thing, of(Part::Numbers))}>
                            <span class="proof-sign proof-two"><i></i><i></i></span><span>{both(first)}</span>{|doc: &mut Document, at| arrow(doc, at)}
                        </button>
                    }
                    <button class="proof-one proof-lines" class:open={changed.is_some()} aria-expanded={changed.is_some().to_string()} aria-label={heard_lines(it)} on:click={move |doc: &mut Document, ev: &mut Event| unfold(doc, ev, thing, of(Part::Lines))}>
                        if it.added + it.removed > 0 { {|doc: &mut Document, at| lines(doc, at, it.added, it.removed)} }
                        <span>{if it.added + it.removed > 0 { "in " } else { "" }}{words::many(it.files, "file", "files")}</span>{|doc: &mut Document, at| arrow(doc, at)}
                    </button>
                    if it.unsure > 0 { <span class="proof-one proof-unsure quiet">{words::unsure(it.unsure)}</span> }
                </div>
                {|doc: &mut Document, at| told(doc, at)}
            </div>
            <div>{|doc: &mut Document, at| rolls(doc, at, ran.is_some(), |doc, at| match ran {
                Some(it) => ran_so(doc, at, it, lacks(Part::Tests)),
                None => at,
            })}</div>
            <div>{|doc: &mut Document, at| rolls(doc, at, bars, |doc, at| measured(doc, at, &it.numbers))}</div>
            <div>{|doc: &mut Document, at| rolls(doc, at, changed.is_some(), |doc, at| match changed {
                Some((all, more)) => files_of(doc, at, nova, (thing, id.item), all, more, lacks(Part::Lines), it.plan.is_some()),
                None => at,
            })}</div>
        </div>
    )
}

/// How far what this one of the three opened goes down under it once it is open, with a little air.
pub fn opened(doc: &mut Document, one: NodeId) -> Option<f32> {
    let proof = doc.closest(one, ".proof")?;
    let mut first = |what| doc.query_all_in(proof, what).ok()?.first().copied().map(|it| doc.rect(it).raw());
    let (line, it) = (first(".proof-line")?, first(".rolls.opens > .rolled")?);
    let one = doc.rect(one).raw();
    // Its three lie in one line or two, and all are as high as the buttons in them.
    Some(line.y + line.h - one.y - one.h + it.h + one.h / 2.0)
}

fn arrow(doc: &mut Document, at: NodeId) -> NodeId {
    ui!(retain doc, at => <span class="arrow"><i:{Icon::ChevronRight12} class="small"/></span>)
}

/// A tick, a cross, or a short line where nobody can say either.
fn sign(doc: &mut Document, at: NodeId, is: Stand) -> NodeId {
    ui!(retain doc, at =>
        <span class="proof-sign">match is {
            Stand::Passed => <i:check class="proof-good"/>,
            Stand::Failed => <i:x class="proof-bad"/>,
            _ => <i class="proof-dash"></i>,
        }</span>
    )
}

/// "3.2 s": of a short run also the tenth says something.
fn took(ms: Ms) -> String {
    if ms < 10_000 { format!("{:.1} s", ms as f64 / 1_000.0) } else { words::counts(ms) }
}

fn ran_so(doc: &mut Document, at: NodeId, it: &TestRun, lacks: Option<String>) -> NodeId {
    let names = it.failed.iter().map(|it| (it, false)).chain(it.mended.iter().map(|it| (it, true)));
    ui!(retain doc, at =>
        <div class="proof-box">
            {|doc: &mut Document, at| command(doc, at, &it.command, &it.took.map_or_else(String::new, took))}
            for (name, mended) in names, key = name.clone() {
                <p class="proof-test">{|doc: &mut Document, at| sign(doc, at, if mended { Stand::Passed } else { Stand::Failed })}<span class="proof-name">{name}</span>if mended { <span class="proof-was">"failed before"</span> }</p>
            }
            if !it.rest.is_empty() { <p class="proof-rest" class:beside={!it.failed.is_empty() || !it.mended.is_empty()}>{&it.rest}</p> }
            if let Some(lacks) = lacks { <p class="proof-rest proof-lacks">{lacks}</p> }
        </div>
    )
}

fn command(doc: &mut Document, at: NodeId, command: &str, says: &str) -> NodeId {
    ui!(retain doc, at => <p class="proof-ran"><code>{command}</code>if !says.is_empty() { <span class="proof-was digits">{says}</span> }</p>)
}

/// Two bars for each number, which begin at zero. Whether more or less is better, nobody says here.
fn measured(doc: &mut Document, at: NodeId, all: &[Measured]) -> NodeId {
    let mut commands: Vec<&str> = vec![];
    for it in all {
        if !commands.contains(&&*it.command) {
            commands.push(&it.command);
        }
    }
    ui!(retain doc, at =>
        <div class="proof-box">
            for of in commands, key = of.to_owned() {
                <div class="proof-by">
                    {|doc: &mut Document, at| command(doc, at, &nova_model::shown_command(of), "run before and after the change")}
                    for (n, it) in all.iter().filter(|it| it.command == of).enumerate(), key = n { <div class="proof-each">{|doc: &mut Document, at| number(doc, at, it)}</div> }
                </div>
            }
        </div>
    )
}

fn number(doc: &mut Document, at: NodeId, it: &Measured) -> NodeId {
    let values = it.values();
    let most = values[0].max(values[1]);
    let wide = |n: usize| format!("{:.1}%", if most > 0.0 { values[n] / most * 100.0 } else { 0.0 });
    ui!(retain doc, at =>
        <div class="proof-number digits">
            <span class="proof-name">{&it.name}</span>
            <div class="proof-bars">
                for (n, (when, says)) in [("Before", &it.before), ("After", &it.after)].into_iter().enumerate(), key = n {
                    <p class="proof-bar" class:now={n == 1}><span>{when}</span><span class="proof-room"><i style:width={&wide(n)}></i></span><span class="proof-value">{with_unit(says, &it.unit)}</span></p>
                }
            </div>
        </div>
    )
}

/// Each file with its first change. A press on one opens the page of changes there.
fn files_of(
    doc: &mut Document,
    at: NodeId,
    nova: &Nova,
    (thing, item): (ThingId, ItemId),
    all: &[Changed],
    more: usize,
    lacks: Option<String>,
    plan: bool,
) -> NodeId {
    // They begin at the left edge, however deep they stand in their file, and air stands behind their sign.
    let lines_of = |first: &[String]| {
        let all: Vec<_> = first.iter().map(|it| (&it[..it.len().min(1)], super::opened::part(it))).collect();
        let deep = all
            .iter()
            .map(|it| it.1.1)
            .filter(|it| !it.trim().is_empty())
            .map(|it| it.len() - it.trim_start_matches(' ').len());
        let deep = deep.min().unwrap_or(0);
        all.into_iter()
            .map(|(sign, (is, line))| (is, format!("{sign} {}", line.get(deep..).unwrap_or(""))))
            .collect::<Vec<_>>()
    };
    let goes = |path: &str| {
        let path = path.to_owned();
        move |n: &mut Nova| changes::open(n, thing, item, Some(&path))
    };
    ui!(retain doc, at =>
        <div class="proof-box">
            for it in all, key = it.path.clone() {
                <div class="proof-of" data-tab-file={it.path.clone()}>
                    <button class="proof-file" title={it.path.clone()} on:click={press(goes(&it.path))}>
                        <span class="proof-sign"><i:{crate::files::icon_of(&it.path)}/></span><span class="fades">{nova.desk.file_called(&it.path)}</span>
                        if plugs::of(&it.path).is_none() { {|doc: &mut Document, at| lines(doc, at, it.added, it.removed)} }
                    </button>
                    if !it.first.is_empty() { <div class="proof-code">for (n, (is, line)) in lines_of(&it.first).into_iter().enumerate(), key = n { <pre class={is}>{line}</pre> }</div> }
                </div>
            }
            if more > 0 { <p class="proof-rest beside">{words::many(more, "more file", "more files")}</p> }
            if plan { <button class="act pill proof-read" on:click={press(move |n| changes::open_plan(n, thing, item))}>"Review and commit"</button> }
            if let Some(lacks) = lacks { <p class="proof-rest proof-lacks">{lacks}</p> }
        </div>
    )
}
