//! A chart as agents write one unasked: Mermaid's `xychart` or `pie` in a fence. The window draws it itself while it comes:
//! where each value stands across is known before the first one, so nothing that is there moves. A pointer or the arrow keys
//! read it. What cannot be read as a chart stands there as it was written.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use stencil_kit::components::meter::{arcs, nice_ticks, paths, place, span, ticks};
use stencil_markdown_view::{Builder, EmbedFence};
use stencil_math::DVec2;
use stencil_ui::{Document, Event, EventKind, Key, NodeId, Tag, ui};

/// How high the field is and a row of names with their bars, as in the sheet of styles.
const FIELD: f32 = 176.0;
const ROW: f32 = 30.0;
/// A digit and a letter, as wide as they are on the average, what every pane has room for, and what a usual one has.
const DIGIT: usize = 7;
const LETTER: usize = 7;
const NARROW: usize = 300;
const WIDE: usize = 560;
/// More than that has no place on a field, and holds up the window.
const MOST: usize = 1_000;
/// More greys nobody tells apart.
const GREYS: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Kind {
    #[default]
    Up,
    /// Names below each other, each with its bars.
    Across,
    Pie,
}

#[derive(Debug, Default, PartialEq)]
pub struct Chart {
    kind: Kind,
    title: String,
    /// What is counted, as its axis is called, and from where to where that goes.
    what: String,
    reach: Option<(f64, f64)>,
    names: Vec<String>,
    rows: Vec<Row>,
}

#[derive(Debug, Default, PartialEq)]
struct Row {
    name: String,
    line: bool,
    values: Vec<f64>,
}

/// A name, in quotes or not, and what comes behind it: a list or a range.
fn named(text: &str) -> (&str, &str) {
    let text = text.trim();
    if let Some((name, rest)) = text.strip_prefix('"').and_then(|it| it.split_once('"')) {
        return (name.trim(), rest.trim());
    }
    let behind = |c: char| c == '[' || text.contains("-->") && (c.is_ascii_digit() || "+-.".contains(c));
    let at = text.find(behind).unwrap_or(text.len());
    (text[..at].trim(), &text[at..])
}

/// What stands in brackets. While it is written only what is whole.
fn list(text: &str) -> Option<Vec<&str>> {
    let (inside, whole) =
        text.strip_prefix('[')?.rsplit_once(']').map_or_else(|| (&text[1..], false), |it| (it.0, true));
    let mut quoted = false;
    let mut all: Vec<_> = inside
        .split(|c| (quoted ^= c == '"', c == ',' && !quoted).1)
        .map(|it| it.trim().trim_matches('"').trim())
        .collect();
    if !whole {
        all.pop();
    }
    Some(all)
}

/// Larger or smaller than that is no number of a person's, and has no place on an axis.
fn value(text: &str) -> Option<f64> {
    text.trim().parse().ok().filter(|it: &f64| *it == 0.0 || (1e-12..1e15).contains(&it.abs()))
}

fn range(text: &str) -> Option<(f64, f64)> {
    let (from, to) = text.split_once("-->")?;
    Some((value(from)?, value(to)?))
}

impl Chart {
    /// None: this is none. `whole`: nothing more of it comes.
    pub fn read(text: &str, whole: bool) -> Option<Self> {
        let mut it = Self::default();
        let mut across = None;
        let mut lines = text.split_inclusive('\n').filter(|it| !it.trim().is_empty() && !it.trim().starts_with("%%"));
        let head = lines.next()?.trim();
        if let Some(rest) = head.strip_prefix("pie") {
            it.kind = Kind::Pie;
            it.rows.push(Row::default());
            it.title = rest.trim().trim_start_matches("showData").trim().trim_start_matches("title").trim().into();
        } else {
            let way = head.strip_prefix("xychart")?.trim_start_matches("-beta").trim();
            it.kind = if way == "horizontal" { Kind::Across } else { Kind::Up };
        }
        for line in lines {
            // The last one may be written still. Of an axis nobody knows then where anything stands.
            let done = whole || line.ends_with('\n');
            let (word, rest) = line.trim().split_once(char::is_whitespace).unwrap_or((line.trim(), ""));
            let (name, behind) = named(rest);
            let mut read = || {
                match word {
                    "title" => it.title = name.into(),
                    "showData" | "accTitle:" | "accDescr:" => (),
                    "x-axis" | "y-axis" if !done => (),
                    "x-axis" if behind.starts_with('[') => {
                        it.names = list(behind)?.into_iter().map(String::from).collect()
                    }
                    "x-axis" => across = range(behind),
                    "y-axis" => (it.what, it.reach) = (name.into(), range(behind)),
                    "bar" | "line" => {
                        let values = list(behind)?.into_iter().map(value).collect::<Option<_>>()?;
                        it.rows.push(Row { name: name.into(), line: word == "line", values });
                    }
                    _ if it.kind == Kind::Pie && done => {
                        let (name, part) = line.rsplit_once(':')?;
                        it.rows[0].values.push(value(part).filter(|it| *it >= 0.0)?);
                        it.names.push(name.trim().trim_matches('"').into());
                    }
                    _ => return None,
                }
                Some(())
            };
            let read = read();
            if done {
                read?
            }
        }
        it.rows.retain(|row| !row.values.is_empty());
        let most = it.rows.iter().map(|row| row.values.len()).max()?;
        if it.names.len() > MOST || it.rows.iter().map(|row| row.values.len()).sum::<usize>() > 4 * MOST {
            return None;
        }
        if it.names.is_empty() {
            let step = across.map(|(from, to)| (from, (to - from) / (most - 1).max(1) as f64));
            it.names = (0..most)
                .map(|n| {
                    step.map_or(String::new(), |(from, by)| {
                        (((from + by * n as f64) * 100.0).round() / 100.0).to_string()
                    })
                })
                .collect();
        }
        // Names too long to stand beside each other stand below each other.
        if it.kind == Kind::Up
            && it.names.len() < 24
            && it.names.len() > label_capacity(&it.names)
            && it.rows.iter().all(|row| !row.line)
        {
            it.kind = Kind::Across;
        }
        (most <= it.names.len()).then_some(it)
    }

    /// Its words, as a table: for who copies it, looks for it or hears it.
    pub fn words(&self) -> String {
        let line = |first: &str, rest: &mut dyn Iterator<Item = String>| {
            std::iter::once(first.to_owned()).chain(rest).collect::<Vec<_>>().join("\t")
        };
        let heads = if self.rows.iter().any(|row| !row.name.is_empty()) {
            line("", &mut self.rows.iter().map(|row| row.name.clone()))
        } else {
            self.what.clone()
        };
        let all =
            self.names.iter().enumerate().map(|(n, name)| line(name, &mut self.rows.iter().map(|row| row.says(n))));
        [self.title.clone(), heads].into_iter().filter(|it| !it.is_empty()).chain(all).collect::<Vec<_>>().join("\n")
    }

    /// How many signs its longest value has.
    fn long(&self) -> usize {
        self.rows.iter().flat_map(|row| &row.values).map(|it| number(*it).chars().count()).max().unwrap_or(0)
    }

    /// Each bar says its value where that fits, also in a small pane, and else a few numbers stand at the side.
    fn caps(&self) -> bool {
        matches!(&self.rows[..], [row] if !row.line) && self.names.len() * (self.long() * DIGIT + 6) <= NARROW
    }

    fn reach(&self) -> (f64, f64) {
        let values = self.rows.iter().flat_map(|row| row.values.iter().copied());
        let given = span(self.reach.map(|it| it.0), self.reach.map(|it| it.1), values.clone()).unwrap_or((0.0, 1.0));
        // A range its agent gave leaves nothing out, and a bar begins at nothing.
        let ground = self.rows.iter().any(|row| !row.line).then_some(0.0);
        let (low, high) = values.clone().chain(ground).fold(given, |(low, high), it| (low.min(it), high.max(it)));
        // Room for what stands at the end of each bar.
        let room = if self.caps() { (high - low) * 0.16 } else { 0.0 };
        values.fold(
            (low, high),
            |(low, high), it| if it < 0.0 { (low.min(it - room), high) } else { (low, high.max(it + room)) },
        )
    }
}

impl Row {
    fn says(&self, n: usize) -> String {
        self.values.get(n).map_or(String::new(), |it| number(*it))
    }
}

fn label_capacity(all: &[String]) -> usize {
    WIDE / (all.iter().map(|it| it.chars().count()).max().unwrap_or(0) * LETTER + 16)
}

/// "1,250.5", as one reads it, and "0.004": what is small is not nothing.
fn number(it: f64) -> String {
    let after = if it == 0.0 { 2.0 } else { (1.0 - it.abs().log10().floor()).clamp(2.0, 9.0) };
    let all = format!("{:.*}", after as usize, it.abs());
    let (whole, part) = all.trim_end_matches('0').split_once('.').unwrap_or((&all, ""));
    let digits = whole
        .char_indices()
        .map(|(n, digit)| if n > 0 && (whole.len() - n) % 3 == 0 { format!(",{digit}") } else { digit.into() });
    format!(
        "{}{}{}{part}",
        if it < 0.0 { "\u{2212}" } else { "" },
        digits.collect::<String>(),
        if part.is_empty() { "" } else { "." }
    )
}

/// How far the field of each reached before a larger value came, how far now, and since when, by its place among the
/// figures. The kit draws it anew with each word, so what gets lower goes on from where it was.
#[derive(Default)]
struct Reached(HashMap<usize, ([(f64, f64); 2], f64)>);

/// The chart that stands there, and where one points.
struct Drawn(Chart, Cell<Option<usize>>);

pub fn draw(builder: &mut Builder<'_>, parent: NodeId, fence: &EmbedFence<'_>) -> Option<NodeId> {
    let chart = Chart::read(fence.source, !fence.partial);
    if chart.is_none() && !fence.partial {
        return None;
    }
    let root = builder.doc().closest(parent, ".md").unwrap_or(parent);
    let at = builder.next_figure();
    let figure = builder.el(parent, Tag::Figure, &["graph"]);
    // While it comes there is nothing until its first value is there.
    let Some(chart) = chart else { return Some(figure) };
    let doc = builder.doc();
    let (now, clock) = (chart.reach(), doc.now);
    let mut all = doc.state_mut::<Reached>(root).map(std::mem::take).unwrap_or_default();
    let reached = all.0.entry(at).or_insert(([now; 2], f64::MIN));
    if reached.0[1] != now {
        *reached = ([reached.0[1], now], clock);
    }
    let was = (reached.0[0], (reached.1 - clock).max(-9999.0));
    doc.set_state(root, all);
    doc.set_attr(figure, "role", "group");
    doc.set_attr(figure, "aria-label", chart.words());
    doc.set_attr(figure, "tabindex", "0");
    ui!(retain doc, figure =>
        <div>
            <div class="graph-head">
                <p class="graph-title">{if chart.title.is_empty() { &chart.what } else { &chart.title }}</p>
                {|doc: &mut Document, at| says(doc, at, &chart)}
            </div>
            {|doc: &mut Document, at| match chart.kind {
                Kind::Up => up(doc, at, &chart, now, was),
                Kind::Across => across(doc, at, &chart, now),
                Kind::Pie => pie(doc, at, &chart),
            }}
        </div>
    );
    doc.set_state(figure, Rc::new(Drawn(chart, Cell::default())));
    listen(doc, figure);
    Some(figure)
}

/// So high it stands in for before it is drawn: what is out of sight costs nothing.
pub fn height(fence: &EmbedFence<'_>) -> Option<f32> {
    let it = Chart::read(fence.source, !fence.partial)?;
    let rows = it.names.len() as f32 * ROW;
    Some(match it.kind {
        Kind::Up => FIELD + 48.0,
        Kind::Across => rows,
        Kind::Pie => rows.max(132.0),
    })
}

fn listen(doc: &mut Document, figure: NodeId) {
    let points = |doc: &mut Document, ev: &mut Event| {
        let to = doc.closest(ev.target, "[data-n]").and_then(|it| number_of(doc, it));
        lights(doc, ev.current, to);
    };
    doc.on_event(figure, EventKind::PointerMove, points);
    doc.on_event(figure, EventKind::PointerDown, points);
    doc.on_event(figure, EventKind::PointerLeave, |doc, ev| lights(doc, ev.current, None));
    doc.on_event(figure, EventKind::Blur, |doc, ev| lights(doc, ev.current, None));
    doc.on_event(figure, EventKind::KeyDown, |doc, ev| {
        let Some(it) = doc.state::<Rc<Drawn>>(ev.current).cloned() else { return };
        let last = it.0.names.len() - 1;
        let to = match ev.key {
            Some(Key::Right | Key::Down) => it.1.get().map_or(0, |now| (now + 1).min(last)),
            Some(Key::Left | Key::Up) => it.1.get().map_or(last, |now| now.saturating_sub(1)),
            _ => return,
        };
        ev.prevent();
        lights(doc, ev.current, Some(to));
    });
}

fn number_of(doc: &Document, node: NodeId) -> Option<usize> {
    doc.attr(node, "data-n")?.text()?.parse().ok()
}

/// What one points at is lighter, and the line under the names says the values there.
fn lights(doc: &mut Document, figure: NodeId, to: Option<usize>) {
    let Some(it) = doc.state::<Rc<Drawn>>(figure).cloned().filter(|it| it.1.replace(to) != to) else { return };
    let all = |doc: &Document, what| doc.query_all_in(figure, what).unwrap_or_default();
    doc.toggle_class(figure, "over", to.is_some());
    for node in all(doc, "[data-n]") {
        let is = to.is_some() && number_of(doc, node) == to;
        doc.toggle_class(node, "lit", is);
    }
    let name = to.map_or("", |n| &it.0.names[n]).to_owned();
    let values = it.0.rows.iter().map(|row| to.map_or(String::new(), |n| row.says(n)));
    all(doc, ".graph-says.graph-value b")
        .into_iter()
        .zip(values.chain(std::iter::once(name)))
        .for_each(|(node, says)| doc.set_text(node, &says));
}

/// A line is thin and lies on top, so it has the brightest that is left.
fn grey(chart: &Chart, n: usize) -> String {
    let lines = |all: &[Row]| all.iter().filter(|it| it.line).count();
    let at = if chart.kind == Kind::Pie {
        n
    } else if chart.rows[n].line {
        lines(&chart.rows[..n])
    } else {
        n + lines(&chart.rows[n..])
    };
    if chart.rows.len() == 1 && chart.kind != Kind::Pie {
        "graph-alone".into()
    } else {
        format!("grey-{}", at.min(GREYS - 1))
    }
}

/// Which grey is what, and the values where one points. They have their room before: that of one alone beside its title, that
/// of several on a line below.
fn says(doc: &mut Document, at: NodeId, chart: &Chart) -> NodeId {
    let (keys, reads) = (chart.rows.len() > 1, chart.kind == Kind::Up && !chart.caps());
    ui!(retain doc, at =>
        <p class="graph-says" class:keys={keys} class:graph-value={reads} style={format!("--long: {}px", chart.long() * DIGIT)}>
            for (i, row) in chart.rows.iter().enumerate().filter(|_| keys || reads), key = i {
                <span>
                    if keys { <i class={format!("graph-key {}", grey(chart, i))} class:graph-dash={row.line}></i> }
                    {&row.name}<b class="digits"></b>
                </span>
            }
            <b class="fades"></b>
        </p>
    )
}

/// Values stand upwards, side by side. `was`: how far the field reached, and since when it reaches further.
fn up(doc: &mut Document, at: NodeId, chart: &Chart, reach: (f64, f64), (was, since): ((f64, f64), f64)) -> NodeId {
    let many = chart.names.len();
    let part = |v: f64, reach| place(v, Some(reach)) * 100.0;
    let caps = chart.caps();
    let side = if caps { vec![] } else { nice_ticks(reach.0, reach.1, 4) };
    let wide = side.iter().map(|it| number(*it).len() * DIGIT + 10).max().unwrap_or(0);
    let slot = 100.0 / many as f64;
    let names: Vec<_> = chart.names.iter().map(|it| &**it).collect();
    let shown = ticks(&names, label_capacity(&chart.names));
    let bar = |v: f64, line: bool| {
        let from = if line { v } else { 0.0 };
        let [(at, high), (at_was, high_was)] =
            [reach, was].map(|it| (part(v, it).min(part(from, it)), (part(v, it) - part(from, it)).abs()));
        format!(
            "--at: {at:.2}%; --high: {high:.2}%; --at-was: {at_was:.2}%; --high-was: {high_was:.2}%; animation-delay: {since:.0}ms"
        )
    };
    let line = |row: &Row| {
        let points = row
            .values
            .iter()
            .enumerate()
            .map(|(n, v)| Some(DVec2::new((n as f64 + 0.5) / many as f64, part(*v, reach) / 100.0)));
        paths(&points.collect::<Vec<_>>(), 100.0, 100.0, 100.0).0
    };
    ui!(retain doc, at =>
        <div class="graph-up" style={format!("--side: {wide}px")}>
            <div class="graph-field">
                for (n, it) in side.iter().enumerate(), key = n { <span class="graph-side digits" style={format!("bottom: {:.2}%", part(*it, reach))}>{number(*it)}</span> }
                for n in 0..many, key = n {
                    <div class="graph-slot" data-n={n.to_string()} style={format!("--slot: {slot:.3}%; left: {:.3}%", n as f64 * slot)}>
                        for (i, line, v) in chart.rows.iter().enumerate().filter_map(|(i, row)| Some((i, row.line, *row.values.get(n)?))), key = i {
                            <i class={grey(chart, i)} class:graph-dot={line} class:lone={chart.rows[i].values.len() == 1} class:graph-bar={!line} class:below={v < 0.0} style={bar(v, line)}>
                                if caps { <span class="digits">{number(v)}</span> }
                            </i>
                        }
                    </div>
                }
                for (i, row) in chart.rows.iter().enumerate().filter(|it| it.1.line), key = i {
                    <svg class={grey(chart, i)} viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true"><path d={line(row)}/></svg>
                }
            </div>
            <div class="graph-names">
                for n in shown, key = n { <span style={format!("left: {:.3}%", (n as f64 + 0.5) * slot)}>{&chart.names[n]}</span> }
            </div>
        </div>
    )
}

/// Names below each other, each with its bars and what they stand for.
fn across(doc: &mut Document, at: NodeId, chart: &Chart, reach: (f64, f64)) -> NodeId {
    let long = |v: f64| (place(v, Some(reach)) - place(0.0, Some(reach))).abs() * 100.0;
    let there = chart.rows.iter().map(|row| row.values.len()).max().unwrap_or(0);
    ui!(retain doc, at =>
        <div class="graph-across" style={format!("--room: {}px", chart.long() * DIGIT + 8)}>
            for (n, name) in chart.names.iter().take(there).enumerate(), key = n {
                <div class="graph-row" data-n={n.to_string()}>
                    <span class="fades">{name}</span>
                    <span class="graph-bars">
                        for (i, v) in chart.rows.iter().enumerate().filter_map(|(i, row)| Some((i, *row.values.get(n)?))), key = i {
                            <span><i class={grey(chart, i)} class:naught={v == 0.0} style:--long={long(v)}></i><b class="digits">{number(v)}</b></span>
                        }
                    </span>
                </div>
            }
        </div>
    )
}

fn share(it: f64) -> String {
    match (it * 100.0).round() {
        0.0 if it > 0.0 => "<1%".into(),
        100.0 if it < 1.0 => ">99%".into(),
        all => format!("{all}%"),
    }
}

/// Parts of a whole: a ring, and beside it each part with its value and its share.
fn pie(doc: &mut Document, at: NodeId, chart: &Chart) -> NodeId {
    let values = &chart.rows[0].values;
    let all = values.iter().sum::<f64>().max(f64::MIN_POSITIVE);
    // A ring with this radius is 100 long. Its parts end straight.
    let parts = arcs(values, 0.0, 15.9155, 1.0).0;
    ui!(retain doc, at =>
        <div class="graph-pie">
            <svg viewBox="0 0 38 38" aria-hidden="true">
                for (n, (long, from)) in parts.iter().enumerate().filter_map(|(n, it)| Some((n, (*it)?))), key = n {
                    <circle data-n={n.to_string()} class={grey(chart, n)} cx="19" cy="19" r="15.9155" stroke-dasharray={format!("{long:.2} {:.2}", 100.0 - long)} stroke-dashoffset={format!("{:.2}", 25.0 - from)}/>
                }
            </svg>
            <div class="graph-parts">
                for (n, v) in values.iter().enumerate(), key = n {
                    <div class="graph-row" data-n={n.to_string()}>
                        <i class={format!("graph-key {}", grey(chart, n))}></i><span class="fades">{&chart.names[n]}</span>
                        <b class="digits">{number(*v)}</b><span class="digits">{share(v / all)}</span>
                    </div>
                }
            </div>
        </div>
    )
}
