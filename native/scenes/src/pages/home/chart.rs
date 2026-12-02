//! Usage's chart: a line graph whose 90 days show up and whose models are told apart. Areas stacked by model or program, each
//! topped by its line, over a y axis of three values and a thinned x axis, with no gridlines. A column over each
//! point answers a hover with its values; a legend chip hides or shows its series. 7 and 30 days go by day, 90 by week.

use gpui::{canvas, div, point, px, AnyElement, App, AppContext, Div, ElementId, Hsla, InteractiveElement, IntoElement, ParentElement, PathBuilder, RenderOnce, SharedString, StatefulInteractiveElement, Styled};
use nova_kit::typeface::{label, Role};
use nova_kit::units::{sp_4, sp_5};
use nova_kit::{u, ActiveTheme};
use nova_data::jiff::civil::Date;

use super::data::Range;

/// The y axis's column at its narrowest, its values right-aligned in it; wider values widen it ([`gutter`]).
pub const AXIS_W: f32 = 48.;
/// Between the y axis's widest value and the plot.
const AXIS_GAP: f32 = 10.;
/// Each series fades in over this share of the plot's width at the left and out over it at the right (the lines
/// fade at their ends).
pub const EDGE_FADE: f32 = 0.06;
/// The x axis's words under the plot.
pub const X_LABEL_H: f32 = 14.;
const X_LABEL_GAP: f32 = 8.;
/// A y value's box: an x word's height, centred on the value's line.
const Y_LABEL_H: f32 = X_LABEL_H;
/// The hover guide's line, centred on its point.
const GUIDE_W: f32 = 1.;
/// Most words on the x axis: 30 day numbers side by side read as one smear (21).
pub const X_LABELS_MAX: usize = 7;
/// Between two x words, at least ([`labelled_in`]).
const X_WORD_GAP: f32 = 8.;

thread_local! {
    /// Each chart's plot width as last laid out, by id: how many x words fit side by side on the next frame.
    static PLOT_W: std::cell::RefCell<std::collections::HashMap<&'static str, f32>> = Default::default();
}
const LINE_W: f32 = 1.5;
/// An area's fill under its line: soft enough that the lines carry the reading.
const FILL: f32 = 0.24;

/// The y axis's column for these values (spaced for
/// however big the numbers get): the widest as drawn, the gap, never under [`AXIS_W`].
pub fn gutter(ticks: &[String], role: Role, cx: &App) -> f32 {
    ticks.iter().map(|w| label_w(w, role, cx)).fold(0.0, f32::max).ceil().max(0.) + AXIS_GAP + 2.
}

/// `text`'s width in `role`, from the app's text system (the plot is built before a window is at hand).
fn label_w(text: &str, role: Role, cx: &App) -> f32 {
    use nova_kit::typeface::{scaled, ui_features, UI};
    let ts = cx.text_system();
    let font = gpui::Font { family: UI.into(), features: ui_features(), fallbacks: None, weight: role.weight, style: gpui::FontStyle::Normal };
    let id = ts.resolve_font(&font);
    let size = scaled(role.size);
    text.chars().map(|ch| ts.advance(id, px(size), ch).map(|a| f32::from(a.width)).unwrap_or(size * 0.62)).sum()
}

#[cfg(test)]
thread_local! {
    /// Tests: each chart's ramped paints (a fill and a line per half per series), as drawn.
    static FADED: std::cell::RefCell<Vec<&'static str>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// A series' paint at the plot's two ends: rising from clear over the first [`EDGE_FADE`] of its width, falling to clear
/// over the last; whole between.
pub fn edge_ramps(colour: Hsla) -> (gpui::Background, gpui::Background) {
    use gpui::{linear_color_stop, linear_gradient};
    let clear = colour.opacity(0.);
    (
        linear_gradient(90., linear_color_stop(clear, 0.), linear_color_stop(colour, EDGE_FADE)),
        linear_gradient(90., linear_color_stop(colour, 1. - EDGE_FADE), linear_color_stop(clear, 1.)),
    )
}

/// One series: its legend key, its name, its colour and its value on each day of the range, oldest first.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub key: String,
    pub name: SharedString,
    pub colour: Hsla,
    pub days: Vec<f64>,
}

/// One point of the x axis: the days it adds up, first and last included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bucket {
    pub first: Date,
    pub last: Date,
}

/// The points of `range` ending `today`, oldest first: a day each over 7 and 30 days, a week each over 90 (the oldest
/// week holds what is left, so the points add up to exactly the range).
pub fn buckets(range: Range, today: Date) -> Vec<Bucket> {
    let step = if range == Range::Quarter { 7 } else { 1 };
    let back = |n: i64| today.checked_sub(nova_data::jiff::Span::new().days(n)).unwrap_or(today);
    let mut out = Vec::new();
    let mut end = 0;
    while end < range.days() {
        let start = (end + step - 1).min(range.days() - 1);
        out.push(Bucket { first: back(start), last: back(end) });
        end += step;
    }
    out.reverse();
    out
}

/// `days` (one value a day, today last) added up into `range`'s points; a short list counts as the days before today.
pub fn bucketed(days: &[f64], range: Range) -> Vec<f64> {
    let step = if range == Range::Quarter { 7 } else { 1 };
    let n = range.days() as usize;
    let on = |back: usize| days.len().checked_sub(back + 1).map_or(0.0, |i| days[i]);
    let mut out = Vec::new();
    let mut end = 0;
    while end < n {
        let start = (end + step - 1).min(n - 1);
        out.push((end..=start).map(on).sum());
        end += step;
    }
    out.reverse();
    out
}

/// The axis's top: the smallest of 1, 2, 2.5 and 5 times a power of ten at or over `v` (1 when nothing was used).
pub fn nice_max(v: f64) -> f64 {
    if v <= 0.0 || !v.is_finite() {
        return 1.0;
    }
    let p = 10f64.powf(v.log10().floor());
    [1.0, 2.0, 2.5, 5.0, 10.0].into_iter().map(|m| m * p).find(|m| *m >= v * (1.0 - 1e-9)).unwrap_or(10.0 * p)
}

/// The y axis's ticks for a plot whose highest point is `max`, each its value and its word: zero, the middle and the
/// top ([`nice_max`]). A chart with nothing in it says only its zero (the free plan's axis once read "1, 1, 0"). A tick
/// whose word reads as another value is left out, as is one that repeats its neighbour's: a count's axis at a top of 1
/// read "1, 1, 0", the middle 0.5 rounded up.
pub fn y_axis(max: f64, fmt: fn(f64) -> String) -> Vec<(f64, String)> {
    let top = nice_max(max);
    let said = if max <= 0.0 { 1 } else { 3 };
    let mut out: Vec<(f64, String)> = Vec::new();
    for v in [0.0, top / 2.0, top].into_iter().take(said) {
        let word = fmt(v);
        let rounded = v.fract() != 0.0 && word == fmt(v.round());
        if !rounded && out.last().is_none_or(|(_, w)| *w != word) {
            out.push((v, word));
        }
    }
    out
}

/// The points that carry a word on the x axis: every one up to [`X_LABELS_MAX`], else an even step back from today, so
/// today is always named.
#[cfg(test)]
pub fn labelled(n: usize) -> Vec<usize> {
    labelled_in(n, None, 0.)
}

/// [`labelled`], in a plot `w` wide once it has been laid out: the step widens until words `word` wide, centred on
/// their points, keep [`X_WORD_GAP`] apart. Today is still named.
pub fn labelled_in(n: usize, w: Option<f32>, word: f32) -> Vec<usize> {
    let mut step = if n <= X_LABELS_MAX { 1 } else { n.div_ceil(X_LABELS_MAX - 1).max(1) };
    if let (Some(w), true) = (w, n > 1) {
        let apart = w / (n - 1) as f32;
        while step < n - 1 && apart * (step as f32) < word + X_WORD_GAP {
            step += 1;
        }
    }
    let mut v: Vec<usize> = (0..n).rev().step_by(step).collect();
    v.reverse();
    v
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// "Nov 3".
pub fn day_word(d: Date) -> String {
    format!("{} {}", MONTHS[(d.month() - 1) as usize], d.day())
}

/// A point's word on the axis: the weekday over 7 days, else the date its days end, so the axis ends on today.
pub fn x_word(range: Range, b: Bucket) -> String {
    match range {
        Range::Week => WEEKDAYS[b.last.weekday().to_monday_zero_offset() as usize].into(),
        _ => day_word(b.last),
    }
}

/// A point's name in its hover: the day, or the week's first and last days.
pub fn span_word(b: Bucket) -> String {
    if b.first == b.last {
        day_word(b.first)
    } else {
        format!("{} to {}", day_word(b.first), day_word(b.last))
    }
}

/// The series a person hid with its legend chip, per chart.
#[derive(Default)]
pub struct Hidden(pub Vec<(&'static str, String)>);
impl gpui::Global for Hidden {}

pub fn hidden(id: &'static str, cx: &App) -> Vec<String> {
    cx.try_global::<Hidden>().map(|h| h.0.iter().filter(|(c, _)| *c == id).map(|(_, k)| k.clone()).collect()).unwrap_or_default()
}

/// A chip's press: its series leaves the chart, or comes back.
pub fn toggle(id: &'static str, key: &str, cx: &mut App) {
    let h = cx.default_global::<Hidden>();
    match h.0.iter().position(|(c, k)| *c == id && k == key) {
        Some(i) => {
            h.0.remove(i);
        }
        None => h.0.push((id, key.to_string())),
    }
    cx.refresh_windows();
}

/// A point's hover readout (shadcn's chart tooltip, on the kit's ink surface, UI-RULES 5): the day or week, its total,
/// then each series with its swatch and value, values right-aligned in figures.
#[derive(Clone)]
pub struct Readout {
    id: SharedString,
    head: SharedString,
    total: SharedString,
    rows: Vec<(Hsla, SharedString, SharedString)>,
}

impl gpui::Render for Readout {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let (fill, ink) = nova_kit::overlays::tooltip::colours(cx.theme());
        let id = self.id.clone();
        let line = |l: AnyElement, r: SharedString, strong: bool| {
            div().flex().items_center().justify_between().gap(u(16.)).child(l).child(nova_kit::typeface::figures(r, Role::META, if strong { ink } else { ink.opacity(0.8) }))
        };
        let mut card = div()
            .debug_selector(move || format!("{id}-readout"))
            .min_w(u(148.))
            .px(u(sp_5))
            .py(u(sp_4))
            .flex()
            .flex_col()
            .gap(u(4.))
            .rounded(u(nova_kit::units::radius::TOOLTIP))
            .bg(fill)
            .child(line(label(self.head.clone(), Role::META, ink).into_any_element(), self.total.clone(), true));
        for (colour, name, value) in &self.rows {
            let lead = div().flex().items_center().gap(u(6.)).child(div().size(u(8.)).rounded_full().bg(*colour)).child(label(name.clone(), Role::META, ink.opacity(0.8)));
            card = card.child(line(lead.into_any_element(), value.clone(), false));
        }
        card
    }
}

/// One point's hover column: a guide at the point and its readout. The guide fades in and out with the kit's hover
/// tween (`ease::HOVER`); a `group_hover` opacity swapped it in one frame (motion pass).
#[derive(IntoElement)]
struct Point {
    /// `{id}-point-{i}`: the column's element id and debug name.
    name: SharedString,
    /// The column's left edge and width, as shares of the plot's width.
    left: f32,
    width: f32,
    /// The guide's place, as a share of the column's width.
    at: f32,
    height: f32,
    ink: Hsla,
    readout: Readout,
}

impl RenderOnce for Point {
    fn render(self, window: &mut gpui::Window, cx: &mut App) -> impl IntoElement {
        let hover = nova_kit::controls::hover_state(ElementId::Name(format!("{}-hover", self.name).into()), window, cx);
        let k = nova_kit::controls::hover_mix(&hover, window, cx);
        let (name, readout) = (self.name.clone(), self.readout);
        let guide = div().absolute().left(gpui::relative(self.at)).ml(u(-GUIDE_W / 2.)).top_0().w(u(GUIDE_W)).h_full().bg(self.ink).opacity(k);
        div()
            .id(ElementId::Name(self.name))
            .debug_selector(move || name.to_string())
            .absolute()
            .left(gpui::relative(self.left))
            .top_0()
            .w(gpui::relative(self.width))
            .h(u(self.height))
            .on_hover(nova_kit::controls::fade_listener(hover))
            .child(guide)
            .tooltip(move |_, cx| cx.new(|_| readout.clone()).into())
            .tooltip_show_delay(std::time::Duration::ZERO)
    }
}

/// How the chart opens: its areas rise from the axis on the kit's
/// soft curve, at once under reduced motion.
pub const GROW: nova_kit::motion::Ease = nova_kit::motion::ease::DEEPER;

/// When each chart last started rising, and on what: a new range or new numbers rise again.
#[derive(Default)]
pub struct Grow(Vec<(&'static str, (Range, u64), std::time::Instant)>);
impl gpui::Global for Grow {}

/// A shot's still of the rise (`SEQUENCE_SHOT_CHART_RISE`): every chart drawn at this share of its way up.
pub struct Frozen(pub f32);
impl gpui::Global for Frozen {}

/// Holds every chart at `share` of its rise (shots of the animation's frames).
pub fn freeze_rise(share: f32, cx: &mut App) {
    cx.set_global(Frozen(share.clamp(0., 1.)));
}

/// The chart named `id` rises again when next drawn (its page opened).
pub fn reopen(cx: &mut App) {
    cx.default_global::<Grow>().0.clear();
}

/// Is the chart `id` still rising (tests)?
#[cfg(test)]
pub fn rising(id: &'static str, cx: &App) -> bool {
    !cx.reduce_motion()
        && cx.try_global::<Grow>().and_then(|g| g.0.iter().find(|e| e.0 == id)).is_some_and(|e| nova_kit::motion::Transition::start_at(GROW, e.2).active())
}

fn grow_start(id: &'static str, key: (Range, u64), cx: &mut App) -> std::time::Instant {
    let g = cx.default_global::<Grow>();
    match g.0.iter_mut().find(|e| e.0 == id) {
        Some(e) if e.1 == key => e.2,
        Some(e) => {
            *e = (id, key, nova_kit::motion::now());
            e.2
        }
        None => {
            g.0.push((id, key, nova_kit::motion::now()));
            nova_kit::motion::now()
        }
    }
}

/// One chart: `layers` over `range` ending `today`, bottom layer first, as wide as its parent and `height` tall (the x
/// axis's words included). `fmt` writes a value; `id` names the parts (`{id}-plot`, `{id}-point-{i}`, `{id}-x-{i}`,
/// `{id}-y-{k}`).
pub struct Chart {
    pub id: &'static str,
    pub range: Range,
    pub today: Date,
    pub layers: Vec<Layer>,
    pub fmt: fn(f64) -> String,
    pub height: f32,
}

pub fn plot(c: Chart, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let id = c.id;
    let off = hidden(id, cx);
    let spans = buckets(c.range, c.today);
    let n = spans.len();
    let shown: Vec<(Hsla, Vec<f64>, SharedString)> =
        c.layers.iter().filter(|l| !off.contains(&l.key)).map(|l| (l.colour, bucketed(&l.days, c.range), l.name.clone())).collect();
    let totals: Vec<f64> = (0..n).map(|i| shown.iter().map(|l| l.1[i]).sum()).collect();
    let top = nice_max(totals.iter().copied().fold(0.0, f64::max));
    let started = grow_start(id, (c.range, totals.iter().sum::<f64>().to_bits()), cx);
    // What the plot draws, summed (tests: the page's total says the same).
    let drawn = totals.iter().sum::<f64>();
    let frozen = cx.try_global::<Frozen>().map(|f| GROW.curve.apply(f.0) as f64);
    let ph = (c.height - X_LABEL_H - X_LABEL_GAP).max(1.);
    // Across the plot as a share of its width, so the chart fills whatever column holds it.
    let x = move |i: usize| if n < 2 { 0.5 } else { i as f32 / (n - 1) as f32 };
    // The axis reads at the meta size, the smallest on the product's scale (BRAND 5); it drew at an off-scale 11.
    let small = Role::META;
    let axis = y_axis(totals.iter().copied().fold(0.0, f64::max), c.fmt);
    let ticks: Vec<String> = axis.iter().map(|(_, w)| w.clone()).collect();
    let axis_w = gutter(&ticks, small, cx).max(AXIS_W);
    let mut out = div().relative().w_full().h(u(c.height)).debug_selector(move || format!("{id}-chart")).child(div().absolute().debug_selector(move || format!("{id}-sum:{drawn:.2}")));
    // The y axis, right-aligned against the plot; no gridlines across it.
    for (k, (v, word)) in axis.into_iter().enumerate() {
        let y = ph * (1.0 - (v / top) as f32);
        out = out.child(
            div()
                .debug_selector(move || format!("{id}-y-{k}"))
                .absolute()
                .left_0()
                .w(u(axis_w - AXIS_GAP))
                .top(u(y - Y_LABEL_H / 2.))
                .h(u(Y_LABEL_H))
                .flex()
                .items_center()
                .justify_end()
                .child(label(word, small, t.text3).whitespace_nowrap()),
        );
    }
    let (layers, base) = (shown.clone(), t.hairline);
    let painted = canvas(
        |_, _, _| {},
        move |b, _, window, cx| {
            let (ox, oy, w, h) = (b.origin.x, b.origin.y, b.size.width, b.size.height);
            let rise = frozen.unwrap_or_else(|| nova_kit::motion::Transition::start_at(GROW, started).tick(window, cx) as f64);
            let at = |i: usize, v: f64| {
                let fx = if n < 2 { 0.5 } else { i as f32 / (n - 1) as f32 };
                point(ox + w * fx, oy + h * (1.0 - (v * rise / top) as f32))
            };
            let mut under = vec![0.0f64; n];
            for (colour, vals, _) in &layers {
                let over: Vec<f64> = under.iter().zip(vals).map(|(a, v)| a + v).collect();
                let mut area = PathBuilder::fill();
                area.move_to(at(0, over[0]));
                for (i, v) in over.iter().enumerate().skip(1) {
                    area.line_to(at(i, *v));
                }
                for i in (0..n).rev() {
                    area.line_to(at(i, under[i]));
                }
                area.close();
                let mut line = PathBuilder::stroke(px(LINE_W));
                line.move_to(at(0, over[0]));
                for (i, v) in over.iter().enumerate().skip(1) {
                    line.line_to(at(i, *v));
                }
                // Each half under its own mask, so each end's ramp is drawn whole (a gradient has two stops).
                let halves = [
                    gpui::Bounds::new(point(ox - px(4.), oy - px(4.)), gpui::size(w / 2. + px(4.), h + px(8.))),
                    gpui::Bounds::new(point(ox + w / 2., oy - px(4.)), gpui::size(w / 2. + px(4.), h + px(8.))),
                ];
                let (area, line) = (area.build().ok(), line.build().ok());
                for (half, bounds) in halves.into_iter().enumerate() {
                    let (fa, fb) = edge_ramps(colour.opacity(FILL));
                    let (la, lb) = edge_ramps(*colour);
                    let (fill, ink) = if half == 0 { (fa, la) } else { (fb, lb) };
                    window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                        if let Some(p) = area.clone() {
                            window.paint_path(p, fill);
                            #[cfg(test)]
                            FADED.with(|f| f.borrow_mut().push(id));
                        }
                        if let Some(p) = line.clone() {
                            window.paint_path(p, ink);
                            #[cfg(test)]
                            FADED.with(|f| f.borrow_mut().push(id));
                        }
                    });
                }
                under = over;
            }
            // The axis's one rule, under the areas' foot.
            let mut rule = PathBuilder::stroke(px(1.));
            rule.move_to(point(ox, oy + h));
            rule.line_to(point(ox + w, oy + h));
            if let Ok(p) = rule.build() {
                window.paint_path(p, base);
            }
        },
    )
    .size_full();
    let mut area = div().absolute().left(u(axis_w)).right_0().top_0().h(u(c.height));
    area = area.child(div().debug_selector(move || format!("{id}-plot")).absolute().left_0().top_0().w_full().h(u(ph)).child(painted));
    // Each point's column answers a hover: a guide at the point and its values by series.
    let col = if n < 2 { 1.0 } else { 1.0 / (n - 1) as f32 };
    for (i, span) in spans.iter().enumerate() {
        let rows: Vec<(Hsla, SharedString, SharedString)> =
            if shown.len() > 1 { shown.iter().rev().map(|(colour, vals, name)| (*colour, name.clone(), (c.fmt)(vals[i]).into())).collect() } else { Vec::new() };
        let (head, total): (SharedString, SharedString) = (span_word(*span).into(), (c.fmt)(totals[i]).into());
        let left = (x(i) - col / 2.).clamp(0., 1. - col.min(1.));
        let readout = Readout { id: id.into(), head, total, rows };
        let (at, width) = ((x(i) - left) / col.min(1.), col.min(1.));
        area = area.child(Point { name: format!("{id}-point-{i}").into(), left, width, at, height: ph, ink: t.text3, readout });
    }
    let last = n.saturating_sub(1);
    // Today and every step back, spaced for the widest word at the plot's width as last laid out; a frame whose width
    // changes the pick asks for one more (Settings' 343 column at Large fits five of thirty days' words, not six).
    let words: Vec<String> = (0..n).map(|i| x_word(c.range, spans[i]).to_string()).collect();
    let widest = words.iter().map(|w| label_w(w, small, cx)).fold(0.0, f32::max).ceil();
    let picked = labelled_in(n, PLOT_W.with(|m| m.borrow().get(id).copied()), widest);
    let drawn_pick = picked.clone();
    let probe = canvas(
        move |b, window, _| {
            let w = f32::from(b.size.width) / nova_kit::units::zoom();
            PLOT_W.with(|m| m.borrow_mut().insert(id, w));
            if labelled_in(n, Some(w), widest) != drawn_pick {
                window.on_next_frame(|window, _| window.refresh());
            }
        },
        |_, _, _, _| (),
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();
    area = area.child(probe);
    for i in picked {
        let word = words[i].clone();
        // The word's own width, centred on its point (a fixed 64 hung today's past the card's edge at 720).
        let ww = label_w(&word, small, cx).ceil();
        area = area.child(
            div()
                .debug_selector(move || format!("{id}-x-{i}"))
                .absolute()
                .left(gpui::relative(x(i)))
                .ml(u(-ww / 2.))
                .w(u(ww))
                .top(u(ph + X_LABEL_GAP))
                .h(u(X_LABEL_H))
                .flex()
                .justify_center()
                .child(label(word, small, if i == last { t.text2 } else { t.text3 }).whitespace_nowrap()),
        );
    }
    out = out.child(area);
    out
}

/// A token count on the axis and in the hover ("0", "14.1M", "20M": a round value says no ".0").
pub fn tokens_axis(v: f64) -> String {
    super::data::tokens(v.max(0.0).round() as u64).replace(".0", "")
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_data::jiff::civil::date;

    /// 21: 90 days go by week and still add up to exactly 90 days ending today; 7 and 30 go by day.
    #[test]
    fn ninety_days_are_thirteen_weeks_and_thirty_are_days() {
        let today = date(2026, 11, 29);
        let q = buckets(Range::Quarter, today);
        assert_eq!(q.len(), 13);
        assert_eq!(q.last().unwrap(), &Bucket { first: date(2026, 11, 23), last: today }, "the last week ends today");
        assert_eq!(q[0].first, date(2026, 9, 1), "the 90 days start 89 days back");
        for w in q.windows(2) {
            assert_eq!(w[0].last.tomorrow().unwrap(), w[1].first, "no day missed or counted twice");
        }
        let m = buckets(Range::Month, today);
        assert_eq!(m.len(), 30);
        assert!(m.iter().all(|b| b.first == b.last));
        assert_eq!(buckets(Range::Week, today).len(), 7);
        let days: Vec<f64> = (0..90).map(|i| i as f64).collect();
        let weeks = bucketed(&days, Range::Quarter);
        assert_eq!(weeks.iter().sum::<f64>(), days.iter().sum::<f64>(), "weeks keep the total");
        assert_eq!(weeks[12], (83..90).map(|i| i as f64).sum::<f64>(), "the last week is the last seven days");
        assert_eq!(bucketed(&[5.0], Range::Week), vec![0., 0., 0., 0., 0., 0., 5.0], "a short list ends today");
    }

    #[test]
    fn the_axis_tops_out_at_a_round_value_and_names_at_most_seven_points() {
        assert!(labelled(30).len() > 5, "control: the count rule names six of thirty days");
        assert_eq!(nice_max(0.0), 1.0);
        assert_eq!(nice_max(38.0), 50.0);
        assert_eq!(nice_max(19.9), 20.0);
        assert_eq!(nice_max(2_100.0), 2_500.0);
        assert_eq!(nice_max(14_100_000.0), 20_000_000.0);
        for n in [7, 13, 30, 90] {
            let l = labelled(n);
            assert!(l.len() <= X_LABELS_MAX && l.last() == Some(&(n - 1)), "{n}: {l:?}");
        }
        assert_eq!((tokens_axis(0.0).as_str(), tokens_axis(14_100_000.0).as_str()), ("0", "14.1M"));
        assert_eq!((tokens_axis(20_000_000.0).as_str(), tokens_axis(100_000_000.0).as_str(), tokens_axis(2_500_000.0).as_str()), ("20M", "100M", "2.5M"));
        assert_eq!(x_word(Range::Week, buckets(Range::Week, date(2026, 11, 29))[6]), "Sun");
        assert_eq!(span_word(buckets(Range::Quarter, date(2026, 11, 29))[12]), "Nov 23 to Nov 29");
        // 402q's 90-day axis ended "Nov 23" on Nov 29: a week is named by its last day.
        assert_eq!(x_word(Range::Quarter, buckets(Range::Quarter, date(2026, 11, 29))[12]), "Nov 29");
    }

    /// A count's axis says distinct whole numbers, each where it stands: with a highest point of 1 the middle tick
    /// (0.5) would read 1 again, and with 3 (a top of 5) it would read 3 at 2.5, so it is left out. Money keeps its
    /// middle, which it writes exactly.
    #[test]
    fn a_counts_axis_says_distinct_whole_numbers() {
        fn count(v: f64) -> String {
            format!("{}", v.round() as i64)
        }
        let words = |max: f64| y_axis(max, count).into_iter().map(|(_, w)| w).collect::<Vec<_>>();
        assert_eq!(words(0.), ["0"], "nothing: only the zero");
        assert_eq!(words(1.), ["0", "1"]);
        assert_eq!(words(2.), ["0", "1", "2"]);
        assert_eq!(words(3.), ["0", "5"]);
        assert_eq!(words(38.), ["0", "25", "50"]);
        assert_eq!(words(14_100_000.), ["0", "10000000", "20000000"]);
        for max in [1., 2., 3., 7., 19., 38., 210., 2_100., 14_100_000.] {
            let axis = y_axis(max, count);
            assert!(axis.iter().all(|(v, w)| *w == count(*v) && v.fract() == 0.), "{max}: every tick is a whole number at its place: {axis:?}");
            assert!(axis.windows(2).all(|p| p[0].1 != p[1].1), "{max}: no word twice: {axis:?}");
        }
        assert_eq!(y_axis(1., cents).into_iter().map(|(_, w)| w).collect::<Vec<_>>(), ["$0.00", "$0.50", "$1.00"], "money keeps its middle");
    }

    struct Probe(f64, &'static str, usize);
    impl gpui::Render for Probe {
        fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            let layers = (0..self.2).map(|k| Layer { key: format!("k{k}"), name: format!("K{k}").into(), colour: gpui::black(), days: vec![self.0; 30] }).collect();
            let c = Chart { id: self.1, range: Range::Month, today: date(2026, 11, 29), layers, fmt: cents, height: 160. };
            div().w(u(600.)).child(plot(c, cx))
        }
    }
    fn cents(v: f64) -> String {
        format!("${v:.2}")
    }

    /// Text size pass: in Settings' 343 column at Large (a 269 plot, today's "Nov 29" 50 wide), six of thirty days'
    /// words touched; the step widens until the widest word and a gap fit, today still named. A wide plot, or one not
    /// yet laid out, keeps the count rule, and a week's short words all fit.
    #[test]
    fn x_words_thin_out_until_they_fit_the_plot() {
        assert_eq!(labelled_in(30, None, 50.), labelled(30), "before its first layout, the count rule");
        assert_eq!(labelled_in(30, Some(1100.), 50.), labelled(30), "a wide plot keeps the count rule");
        let narrow = labelled_in(30, Some(269.), 50.);
        let apart = 269. / 29.;
        assert!(narrow.windows(2).all(|w| (w[1] - w[0]) as f32 * apart >= 50. + X_WORD_GAP), "{narrow:?}");
        assert_eq!(narrow.last(), Some(&29), "today is named");
        assert!(narrow.len() < labelled(30).len(), "fewer words than the count rule: {narrow:?}");
        assert_eq!(labelled_in(7, Some(269.), 30.), (0..7).collect::<Vec<_>>(), "a week's short words all fit");
    }

    /// Motion pass: a point's guide fades in with the kit's hover tween (`ease::HOVER`), where a `group_hover` opacity
    /// swapped it in one frame. A chart at rest asks for no frames; hovered, it asks for them until the fade is done.
    #[gpui::test]
    fn a_points_guide_fades_in_on_hover(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let mut t = std::time::Instant::now();
        nova_kit::motion::set_virtual_now(Some(t));
        let (_, vcx) = cx.add_window_view(|_, _| Probe(0.9, "fade", 1));
        let settle = |vcx: &mut gpui::VisualTestContext, t: &mut std::time::Instant| {
            for _ in 0..40 {
                *t += std::time::Duration::from_millis(50);
                nova_kit::motion::set_virtual_now(Some(*t));
                vcx.run_until_parked();
                vcx.update(|w, cx| w.draw(cx).clear(cx));
                if vcx.update(|w, cx| w.simulate_next_frame(cx)) == 0 {
                    return;
                }
            }
            panic!("the chart never came to rest");
        };
        settle(vcx, &mut t);
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        assert_eq!(vcx.update(|w, cx| w.simulate_next_frame(cx)), 0, "control: at rest the chart asks for no frames");
        let p = vcx.debug_bounds("fade-point-10").expect("a point's column");
        vcx.simulate_mouse_move(p.center(), None, gpui::Modifiers::none());
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(vcx.update(|w, cx| w.simulate_next_frame(cx)) > 0, "hovered, the guide fades in over frames");
        nova_kit::motion::set_virtual_now(Some(t + nova_kit::motion::ease::HOVER.dur / 2));
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        assert!(vcx.update(|w, cx| w.simulate_next_frame(cx)) > 0, "still fading in halfway");
        t += nova_kit::motion::ease::HOVER.dur;
        settle(vcx, &mut t);
    }

    /// Spaced for however big the numbers get: the
    /// y axis keeps its 48 for short values and widens to fit its widest value as drawn, never cutting it.
    #[gpui::test]
    fn the_y_axis_widens_to_fit_its_widest_value(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let small = Role::META;
        let mut gutters = Vec::new();
        for (v, id) in [(0.9, "narrow"), (900.0, "wide")] {
            let (_, vcx) = cx.add_window_view(|_, _| Probe(v, id, 1));
            vcx.run_until_parked();
            let (chart, plot) = (vcx.debug_bounds(Box::leak(format!("{id}-chart").into_boxed_str())).unwrap(), vcx.debug_bounds(Box::leak(format!("{id}-plot").into_boxed_str())).unwrap());
            let g = f32::from(plot.left() - chart.left());
            let widest = cents(nice_max(v));
            let need = vcx.update(|w, _| nova_kit::typeface::text_width(&widest, small, w));
            assert!(g >= need + AXIS_GAP - 0.5, "{id}: the axis {g} fits {widest} ({need}) and its gap");
            gutters.push(g);
        }
        assert!((gutters[0] - AXIS_W).abs() < 0.5, "short values keep the 48: {gutters:?}");
        assert!(gutters[1] > AXIS_W + 0.5, "$1000.00 widens it: {gutters:?}");
    }

    /// The free plan's zeroed chart read "1, 1, 0" up its axis: a chart with nothing in it labels only its
    /// zero; one with values keeps its zero, middle and top.
    #[gpui::test]
    fn an_empty_chart_says_only_its_zero(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        for (v, id, said) in [(0.0, "empty", 1usize), (0.9, "some", 3)] {
            let (_, vcx) = cx.add_window_view(|_, _| Probe(v, id, 1));
            vcx.run_until_parked();
            let n = (0..3).filter(|k| vcx.debug_bounds(Box::leak(format!("{id}-y-{k}").into_boxed_str())).is_some()).count();
            assert_eq!(n, said, "{id}: {n} labels on the y axis");
        }
    }

    /// The lines fade at their ends: every series' fill and line
    /// are drawn as two ramped halves, clear at the plot's edges.
    #[gpui::test]
    fn every_series_fades_at_both_ends(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        FADED.with(|f| f.borrow_mut().clear());
        let (_, vcx) = cx.add_window_view(|_, _| Probe(10.0, "fade", 3));
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        let n = FADED.with(|f| f.borrow().iter().filter(|i| **i == "fade").count());
        assert!(n >= 3 * 2 * 2, "3 series, a fill and a line, two ramped halves each: {n}");
        const { assert!(EDGE_FADE > 0.03 && EDGE_FADE < 0.1, "about 6% of the width at each end") };
    }
}
