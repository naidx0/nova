//! Numbers over time, drawn the same everywhere: one white line on a faint grid, thin ones in their own ink under it, and
//! what one points at in one read-out that glides along. Usage, the processor, the memory and the network share it.

#[cfg(test)]
mod tests;

use std::cell::Cell;
use std::fmt::Write;
use std::rc::Rc;

use stencil_ui::anim::{Keyframe, Timing};
use stencil_ui::css::{Property, TimingFunction};
use stencil_ui::{Document, Event, EventKind, ExitTransition, Key, NodeId, Sheet, sheet, ui};

use crate::start::Icon;

pub const SHEET: Sheet = sheet!("chart.css");

/// The field in units of its own. It is stretched to the room it gets, and its lines stay as thick as they are.
const WIDE: f64 = 1000.0;
const HIGH: f64 = 100.0;
/// So many times larger or smaller one drawing begins in place of another at the most.
const MOST: f64 = 8.0;
/// Milliseconds in which one more sample comes in, and with which curve, as `--unrolls` and `--lands`.
const GOES_ON: f64 = 160.0;
const LANDS: TimingFunction = TimingFunction::CubicBezier(0.23, 1.0, 0.32, 1.0);

/// One value for each sample. Nothing where nobody knows it: the line has a gap there.
#[derive(Clone, Default, PartialEq)]
pub struct Line {
    pub values: Vec<Option<f64>>,
    /// Its own colour, as `color: ..`. The first line has none and is white.
    pub ink: &'static str,
    /// It is a part of the first one, and drawn as a lighter ground in it.
    pub part: bool,
}

/// What stands in the read-out for one sample.
#[derive(Default)]
pub struct Read {
    pub when: String,
    pub says: String,
    pub parts: Vec<Part>,
    /// The same divided in another way, under the parts.
    pub kinds: Vec<Part>,
}

#[derive(Clone)]
pub struct Part {
    pub icon: Option<Icon>,
    pub ink: &'static str,
    pub name: String,
    pub says: String,
}

pub struct Plot {
    pub name: String,
    /// How high the field is.
    pub high: u16,
    /// What it is a drawing of. Another one takes its place in a movement, and more of the same is simply there.
    pub of: String,
    /// How long the time is that it shows. It always ends now.
    pub long: f64,
    /// The moment at its right edge, in the same measure. Later than before: the drawing goes on by so much.
    pub now: f64,
    /// Where each sample stands, from 0 to 1.
    pub at: Vec<f64>,
    pub lines: Vec<Line>,
    /// The value at the upper edge, and those that have a line across.
    pub top: f64,
    pub grid: Vec<(f64, String)>,
    pub names: Vec<(f64, String)>,
    /// None: it is only looked at.
    pub reads: Option<Rc<dyn Fn(usize) -> Read>>,
}

/// Steps of one digit up to the first that holds the largest value, and never more than four.
pub fn steps(peak: u64) -> Vec<u64> {
    let step = peak.max(1).div_ceil(4);
    let base = 10u64.pow(step.ilog10());
    let step = step.div_ceil(base) * base;
    (1..=peak.max(1).div_ceil(step)).map(|n| n * step).collect()
}

/// Samples that lie equally far apart, from edge to edge.
pub fn evenly(many: usize) -> Vec<f64> {
    (0..many).map(|n| n as f64 / (many.max(2) - 1) as f64).collect()
}

/// How steep the curve is at each point, so that between two of them it never leaves the values of the two
/// (Fritsch and Carlson).
fn slopes(points: &[(f64, f64)]) -> Vec<f64> {
    let rises: Vec<f64> = points.windows(2).map(|it| (it[1].1 - it[0].1) / (it[1].0 - it[0].0).max(1e-9)).collect();
    let mut all: Vec<f64> = (0..points.len())
        .map(|n| match (n.checked_sub(1).and_then(|it| rises.get(it)), rises.get(n)) {
            (Some(a), Some(b)) if a * b > 0.0 => (a + b) / 2.0,
            (Some(_), Some(_)) | (None, None) => 0.0,
            (Some(it), None) | (None, Some(it)) => *it,
        })
        .collect();
    for (n, rise) in rises.iter().enumerate() {
        if *rise == 0.0 {
            (all[n], all[n + 1]) = (0.0, 0.0);
            continue;
        }
        let long = (all[n] / rise).hypot(all[n + 1] / rise);
        if long > 3.0 {
            all[n] *= 3.0 / long;
            all[n + 1] *= 3.0 / long;
        }
    }
    all
}

/// Where each value stands in the field. Nothing where nobody knows it.
fn places(at: &[f64], values: &[Option<f64>], top: f64) -> Vec<Option<(f64, f64)>> {
    at.iter()
        .zip(values)
        .map(|(x, v)| Some((x * WIDE, HIGH - (((*v)? / top.max(1e-9)).clamp(0.0, 1.0)) * HIGH)))
        .collect()
}

/// How high the two points stand that bend the curve after each sample. The upper edge where there is no curve.
fn bends(points: &[Option<(f64, f64)>]) -> Vec<(f64, f64)> {
    let mut all = vec![(0.0, 0.0); points.len()];
    let mut first = 0;
    for run in points.split(Option::is_none) {
        let known: Vec<_> = run.iter().flatten().copied().collect();
        let slopes = slopes(&known);
        for (n, it) in known.windows(2).enumerate() {
            let third = (it[1].0 - it[0].0) / 3.0;
            all[first + n] = (it[0].1 + slopes[n] * third, it[1].1 - slopes[n + 1] * third);
        }
        first += run.len() + 1;
    }
    all
}

/// The line and the ground under it. It stops where nothing is known, and between two samples of nothing there is no line.
/// What is a part of a whole bends no higher than that, so that nowhere it looks like more.
fn paths(at: &[f64], values: &[Option<f64>], top: f64, whole: Option<&[Option<f64>]>) -> (String, String) {
    let (mut line, mut ground) = (String::new(), String::new());
    let all = places(at, values, top);
    let mut bends = bends(&all);
    for (it, most) in bends.iter_mut().zip(whole.map(|it| self::bends(&places(at, it, top))).unwrap_or_default()) {
        *it = (it.0.max(most.0), it.1.max(most.1));
    }
    let mut draws = false;
    for (n, here) in all.iter().enumerate() {
        let Some((x, y)) = *here else { continue };
        let Some((to_x, to_y)) = all.get(n + 1).copied().flatten() else {
            if draws {
                let _ = write!(ground, "L{x:.2} {HIGH}Z");
            } else if n == 0 || all[n - 1].is_none() {
                // One alone is a dot, which the round ends of the line make.
                let _ = write!(line, "M{x:.2} {y:.2}h0.01");
            }
            draws = false;
            continue;
        };
        if y >= HIGH && to_y >= HIGH {
            if draws {
                let _ = write!(ground, "L{x:.2} {HIGH}Z");
            }
            draws = false;
            continue;
        }
        if !draws {
            let _ = write!(line, "M{x:.2} {y:.2}");
            let _ = write!(ground, "M{x:.2} {HIGH}L{x:.2} {y:.2}");
            draws = true;
        }
        let third = (to_x - x) / 3.0;
        let (a, b) = bends[n];
        let curve = format!("C{:.2} {a:.2} {:.2} {b:.2} {to_x:.2} {to_y:.2}", x + third, to_x - third);
        line += &curve;
        ground += &curve;
    }
    (line, ground)
}

/// What stands there.
#[derive(Default)]
struct Stands {
    count: usize,
    of: String,
    long: f64,
    top: f64,
    peak: f64,
    /// How far the newest one began from its place, across and upwards.
    from: (f64, f64),
    /// The moment at its right edge, and by which part of its width that went on.
    until: f64,
    goes: f64,
}

/// How much larger one is than the other, as far as an eye can follow.
fn ratio(a: f64, b: f64) -> f64 {
    if a > 0.0 && b > 0.0 { (a / b).clamp(1.0 / MOST, MOST) } else { 1.0 }
}

impl Stands {
    /// How large the one before it gets on its way out, when another one takes its place.
    fn turns(&mut self, plot: &Plot) -> Option<(f64, f64)> {
        let peak = plot.lines.first().map_or(0.0, |it| it.values.iter().flatten().copied().fold(0.0, f64::max));
        self.goes = if self.of == plot.of { ((plot.now - self.until) / plot.long).clamp(0.0, 1.0) } else { 0.0 };
        self.until = plot.now;
        let mut goes = None;
        if self.count == 0 || self.of != plot.of {
            // Another stretch of time: what both show stays the same thing while it finds its new place. Another line in
            // the same time: the one begins as high as the other was.
            let to = if self.long == plot.long {
                (1.0, ratio(peak * self.top, self.peak * plot.top))
            } else {
                (ratio(self.long, plot.long), ratio(self.top, plot.top))
            };
            goes = (self.count > 0).then_some(to);
            self.from = goes.map_or((1.0, 1.0), |to| (1.0 / to.0, 1.0 / to.1));
            self.count += 1;
        }
        self.of.clone_from(&plot.of);
        (self.long, self.top, self.peak) = (plot.long, plot.top, peak);
        goes
    }
}

/// What the pointer and the keys read.
struct Reads {
    at: Vec<f64>,
    high: Vec<Option<f64>>,
    says: Rc<dyn Fn(usize) -> Read>,
    /// The sample one is at, and where across that was.
    now: Cell<Option<(usize, f64)>>,
    /// The read-out stands at the left of the line.
    left: Cell<bool>,
}

/// The drawing that stays, and not one on its way out.
const NOW: &str = ".plot-ink:not(.was)";

fn first(doc: &Document, at: NodeId, what: &str) -> Option<NodeId> {
    doc.query_all_in(at, what).ok()?.first().copied()
}

pub fn draw(doc: &mut Document, at: NodeId, plot: &Plot) -> NodeId {
    let whole = plot.lines.first().map(|it| &it.values[..]);
    let (mut lines, mut below) = (vec![], String::new());
    for (n, it) in plot.lines.iter().enumerate() {
        let (line, ground) = paths(&plot.at, &it.values, plot.top, whole.filter(|_| n > 0));
        lines.push((if it.part { ground.clone() } else { line }, it.ink, it.part));
        if n == 0 {
            below = ground;
        }
    }
    let mut field = NodeId::default();
    let part = |v: f64| format!("bottom: {:.3}%", v / plot.top.max(1e-9) * 100.0);
    let last = plot.at.len().saturating_sub(1);
    let mut stands = first(doc, at, ".plot-field").and_then(|it| doc.take_state::<Stands>(it)).unwrap_or_default();
    if let Some(((across, up), old)) = stands.turns(plot).zip(first(doc, at, NOW)) {
        doc.style(old).var("--across", across).var("--up", up);
    }
    let root = ui!(retain doc, at =>
        <div class="plot" class:plot-reads={plot.reads.is_some()} class:plot-sides={!plot.grid.is_empty()} style={format!("--high: {}px", plot.high)}>
            <div ref={&mut field} class="plot-field" aria-label={&plot.name}>
                <i class="plot-floor"></i>
                for (n, (v, says)) in plot.grid.iter().enumerate(), key = n {
                    <div class="plot-across" style={part(*v)}><span class="digits">{says}</span></div>
                }
                <div class="plot-inks" aria-hidden="true">
                    for n in [stands.count], key = n {
                        <svg class="plot-ink" exit={ExitTransition::class("was")} style={format!("--across: {:.4}; --up: {:.4}", stands.from.0, stands.from.1)} viewBox="0 0 1000 100" preserveAspectRatio="none">
                            <g class="plot-moves">
                                <path class="plot-ground" d={&below}/>
                                for (i, (line, ink, part)) in lines.iter().enumerate().rev(), key = i {
                                    <path class="plot-line" class:own={i > 0 && !part} class:part={*part} style={*ink} d={line}/>
                                }
                            </g>
                        </svg>
                    }
                </div>
                if plot.reads.is_some() {
                    <div class="plot-at" aria-hidden="true">
                        <i class="plot-hair"></i>
                        <div class="plot-rises"><i class="plot-dot"></i></div>
                        <div class="plot-read glass"></div>
                    </div>
                }
            </div>
            if !plot.names.is_empty() {
                <div class="plot-names" aria-hidden="true">
                    for (n, (x, says)) in plot.names.iter().enumerate(), key = n {
                        <span class="digits" style={format!("left: {:.3}%; --back: {:.3}", x * 100.0, -x)}>{says}</span>
                    }
                </div>
            }
        </div>
    );
    // Nobody looks at one that rests, and a movement is ten pictures.
    if stands.goes > 0.0
        && !crate::pace::rests(doc)
        && let Some(ink) = first(doc, field, NOW)
    {
        let frame = |x: f64| Keyframe::new().text(Property::Transform, &format!("translateX({:.3}%)", x * 100.0));
        let timing = Timing { duration: GOES_ON, easing: LANDS, ..Timing::default() };
        doc.animate(ink, vec![frame(stands.goes), frame(0.0)], timing);
    }
    doc.set_state(field, stands);
    let Some(says) = plot.reads.clone() else {
        doc.set_attr(field, "role", "img");
        return root;
    };
    let before = doc.take_state::<Rc<Reads>>(field);
    let high = plot.lines.first().map_or(vec![], |it| {
        it.values.iter().map(|v| Some(1.0 - ((*v)? / plot.top.max(1e-9)).clamp(0.0, 1.0))).collect()
    });
    let (was, left) = before.as_ref().map_or((None, false), |it| (it.now.get(), it.left.get()));
    let now = Rc::new(Reads { at: plot.at.clone(), high, says, now: Cell::default(), left: Cell::new(left) });
    doc.set_state(field, now);
    doc.set_attr(field, "role", "slider");
    doc.set_attr(field, "tabindex", "0");
    doc.set_attr(field, "aria-valuemin", "0");
    doc.set_attr(field, "aria-valuemax", last.to_string());
    if before.is_none() {
        listen(doc, field);
    } else if let Some((_, x)) = was {
        // Other numbers came under a pointer that rests there.
        points(doc, field, Some(x));
    }
    root
}

fn listen(doc: &mut Document, field: NodeId) {
    let under = |doc: &mut Document, ev: &mut Event| {
        let r = doc.rect_now(ev.current).raw();
        points(doc, ev.current, Some(f64::from((ev.x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0)));
    };
    doc.on_event(field, EventKind::PointerMove, under);
    doc.on_event(field, EventKind::PointerDown, under);
    doc.on_event(field, EventKind::PointerLeave, |doc, ev| points(doc, ev.current, None));
    doc.on_event(field, EventKind::Blur, |doc, ev| points(doc, ev.current, None));
    doc.on_event(field, EventKind::KeyDown, |doc, ev| {
        let Some(it) = doc.state::<Rc<Reads>>(ev.current).cloned().filter(|it| !it.at.is_empty()) else { return };
        let (last, now) = (it.at.len() - 1, it.now.get().map(|it| it.0));
        let to = match ev.key {
            Some(Key::Right) => now.map_or(0, |now| (now + 1).min(last)),
            Some(Key::Left) => now.map_or(last, |now| now.saturating_sub(1)),
            Some(Key::Home) => 0,
            Some(Key::End) => last,
            _ => return,
        };
        ev.prevent();
        points(doc, ev.current, Some(it.at[to]));
    });
}

/// The sample that is nearest to there has the line, and the read-out says it.
fn points(doc: &mut Document, field: NodeId, x: Option<f64>) {
    let Some(it) = doc.state::<Rc<Reads>>(field).cloned() else { return };
    let near = |x: f64| {
        let far = |n: usize| (it.at[n] - x).abs();
        (0..it.at.len()).filter(|n| it.high[*n].is_some()).min_by(|a, b| far(*a).total_cmp(&far(*b)))
    };
    let to = x.and_then(|x| Some((near(x)?, x)));
    let was = it.now.replace(to);
    if was.map(|it| it.0) == to.map(|it| it.0) {
        return;
    }
    doc.toggle_class(field, "plot-over", to.is_some());
    let Some((n, _)) = to else {
        doc.remove_attr(field, "aria-valuenow");
        return;
    };
    let place = it.at[n];
    // It changes sides only well past the middle, so that a pointer resting there does not throw it about.
    it.left.set(if was.is_none() { place > 0.5 } else { place > if it.left.get() { 0.45 } else { 0.55 } });
    let Some((at, card)) = first(doc, field, ".plot-at").zip(first(doc, field, ".plot-read")) else { return };
    // It comes where it is wanted, and glides as long as one sees it.
    let seen = doc.node(card).style().computed.number(Property::Opacity).unwrap_or(0.0) > 0.0;
    doc.toggle_class(field, "plot-glides", seen);
    doc.style(at).var("--x", place).var("--y", it.high[n].unwrap_or(1.0));
    doc.toggle_class(card, "at-left", it.left.get());
    let says = (it.says)(n);
    let heard = [format!("{}, {}", says.when, says.says)]
        .into_iter()
        .chain(says.parts.iter().chain(&says.kinds).map(|it| format!("{} {}", it.name, it.says)))
        .collect::<Vec<_>>()
        .join(", ");
    doc.set_attr(field, "aria-valuenow", n.to_string());
    doc.set_attr(field, "aria-valuetext", heard);
    let signs = says.parts.iter().any(|it| it.icon.is_some() || !it.ink.is_empty());
    ui!(retain doc, card =>
        <div>
            <p class="plot-when">{&says.when}</p>
            <p class="plot-says digits">{&says.says}</p>
            for (n, it) in says.parts.iter().enumerate(), key = n {
                <p class="plot-part">if signs { <span class="plot-sign" style={it.ink}>if let Some(icon) = it.icon { <i:{icon}/> } else if !it.ink.is_empty() { <b class="plot-key"></b> }</span> }<span class="fades">{&it.name}</span><b class="digits">{&it.says}</b></p>
            }
            if !says.kinds.is_empty() {
                <div class="plot-kinds">for (n, it) in says.kinds.iter().enumerate(), key = n { <p class="plot-part"><span class="fades">{&it.name}</span><b class="digits">{&it.says}</b></p> }</div>
            }
        </div>
    );
}
