//! The Memory page's Graph: every note a dot, gathered into clusters by what the notes share (their topic, else the
//! chat they came from, else their side), each dot as big as the note is used. A note sits at its own depth: a far
//! one is smaller and paler, a near one larger and shaded, and a drag moves the near ones more than the far ones
//! (parallax), easing back on release. Soft lines join notes from one chat, or on one topic, or by one author inside a
//! cluster. Hovered, a dot shows its note; pressed, it opens it. Painted on one canvas, so a page of 200 notes costs
//! one element, not 200. Reduced motion: no parallax and no easing.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{canvas, div, point, px, App, Bounds, Div, Hsla, InteractiveElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, PathBuilder, Pixels, Point, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::motion::{ease, Tween};
use nova_kit::typeface::{label, Role};
use nova_kit::units::{sp_2, sp_3, sp_4};
use nova_kit::{u, ActiveTheme};

use super::{links, Link, NoteRow, TeamRow};

/// The graph's height.
pub const GRAPH_H: f32 = 520.0;
/// The most notes it draws (the newest).
pub const GRAPH_MAX: usize = 400;
/// A dot's radius: a note never used, and the most any note grows to.
pub const DOT_MIN: f32 = 4.0;
pub const DOT_MAX: f32 = 13.0;
/// Between two dots in a cluster, and between two clusters, before the whole is fitted to the canvas.
const STEP: f32 = 15.0;
const CLUSTER_GAP: f32 = 34.0;
/// The canvas's inner margin, so a cluster's name and its outer dots stay inside.
const INSET: f32 = 36.0;
/// How far a drag moves the nearest dots (the farthest move a fifth of it).
const PARALLAX: f32 = 0.12;
/// A press that moves less than this is a click, not a drag.
const CLICK_SLOP: f32 = 4.0;
/// The hovered note's card.
const TIP_W: f32 = 280.0;
/// The anchor on the most used dot: a 2px square centred on it.
const ANCHOR: f32 = 2.0;
/// A cluster's name box, centred on the cluster.
const NAME_W: f32 = 160.0;
const GOLDEN: f32 = 2.399_963;

/// What gathers a note into a cluster: its topic, else the chat it came from, else its side.
pub fn cluster_of(n: &NoteRow, team: Option<&TeamRow>) -> String {
    if !n.topic.trim().is_empty() {
        return capital(n.topic.trim());
    }
    if !matches!(n.place.as_ref(), "Memory" | "") {
        return n.place.to_string();
    }
    match (&n.workspace, team) {
        (Some(_), Some(t)) => t.name.to_string(),
        (Some(w), None) => w.clone(),
        _ => super::SIDES[0].to_string(),
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// One dot, laid out in the graph's own units (0..1 of its width and height): where, how near (0 far, 1 near), how
/// big at depth 0.5, and its cluster.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub r: f32,
    pub cluster: usize,
}

/// The clusters' names, and where each stands (its name sits above it).
#[derive(Clone, Debug, PartialEq)]
pub struct Cluster {
    pub name: String,
    pub x: f32,
    pub y: f32,
    /// Its top edge, as a part of the height: the name stands just above.
    pub top: f32,
    pub size: usize,
}

/// A note's depth, from its uid alone so it stays where it is from frame to frame and run to run.
pub fn depth(uid: &str) -> f32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in uid.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    (h % 1000) as f32 / 999.0
}

/// A dot's radius from how often its note was used (recalled into a turn, or opened): a log scale, so a note used a
/// hundred times is not a hundred times bigger.
pub fn dot_size(uses: i64) -> f32 {
    (DOT_MIN + 2.2 * (1.0 + uses.max(0) as f32).ln()).min(DOT_MAX)
}

/// Lays the notes out on a `w` by `h` canvas: clusters by [`cluster_of`], the biggest in the middle and the rest on a
/// spiral around it pushed apart until no two overlap, each cluster's dots on a sunflower spiral inside it, then the
/// whole scaled to fit. Pure: the same notes on the same canvas lay out the same.
pub fn layout(notes: &[NoteRow], team: Option<&TeamRow>, w: f32, h: f32) -> (Vec<Dot>, Vec<Cluster>) {
    #[cfg(test)]
    RUNS.with(|c| c.set((c.get().0 + 1, c.get().1)));
    if notes.is_empty() || w <= 0. || h <= 0. {
        return (vec![], vec![]);
    }
    // Clusters by first appearance, then biggest first (ties keep the order the notes came in: newest first).
    let mut names: Vec<String> = Vec::new();
    let mut members: Vec<Vec<usize>> = Vec::new();
    for (i, n) in notes.iter().enumerate() {
        let k = cluster_of(n, team);
        match names.iter().position(|x| *x == k) {
            Some(c) => members[c].push(i),
            None => {
                names.push(k);
                members.push(vec![i]);
            }
        }
    }
    let mut order: Vec<usize> = (0..names.len()).collect();
    nova_data::sequence_core::sort::by(&mut order, &|a, b| members[*b].len().cmp(&members[*a].len()).then(a.cmp(b)));
    let radius_of = |c: usize| STEP * ((members[c].len() as f32).sqrt() + 0.6);
    // Centres in abstract units: a spiral, then pushed apart.
    let mut at: Vec<(f32, f32)> = order
        .iter()
        .enumerate()
        .map(|(k, _)| {
            let a = k as f32 * GOLDEN;
            let d = if k == 0 { 0. } else { (radius_of(order[0]) + CLUSTER_GAP) * (k as f32).sqrt() };
            (d * a.cos(), d * a.sin() * 0.8)
        })
        .collect();
    for _ in 0..60 {
        let mut moved = false;
        for i in 0..at.len() {
            for j in (i + 1)..at.len() {
                let need = radius_of(order[i]) + radius_of(order[j]) + CLUSTER_GAP;
                let (dx, dy) = (at[j].0 - at[i].0, at[j].1 - at[i].1);
                let d = (dx * dx + dy * dy).sqrt().max(0.01);
                if d < need {
                    let push = (need - d) / 2.;
                    let (ux, uy) = if d <= 0.01 { (1., 0.) } else { (dx / d, dy / d) };
                    // The middle cluster holds still; the others give way.
                    let (wi, wj) = if i == 0 { (0., 2.) } else { (1., 1.) };
                    at[i].0 -= ux * push * wi;
                    at[i].1 -= uy * push * wi;
                    at[j].0 += ux * push * wj;
                    at[j].1 += uy * push * wj;
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
    }
    // Every dot in abstract units.
    let mut raw = vec![(0f32, 0f32, 0usize); notes.len()];
    for (k, c) in order.iter().enumerate() {
        for (m, i) in members[*c].iter().enumerate() {
            let rr = STEP * 0.92 * (m as f32 + 0.5).sqrt();
            let a = m as f32 * GOLDEN;
            raw[*i] = (at[k].0 + rr * a.cos(), at[k].1 + rr * a.sin(), k);
        }
    }
    // Fit: the bounding box of every cluster's circle, scaled into the canvas less its inset, never larger than 1:1
    // past a comfortable size (a few notes stay small and centred).
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (k, c) in order.iter().enumerate() {
        let r = radius_of(*c);
        x0 = x0.min(at[k].0 - r);
        x1 = x1.max(at[k].0 + r);
        y0 = y0.min(at[k].1 - r);
        y1 = y1.max(at[k].1 + r);
    }
    let (iw, ih) = ((w - 2. * INSET).max(1.), (h - 2. * INSET).max(1.));
    let s = (iw / (x1 - x0).max(1.)).min(ih / (y1 - y0).max(1.)).min(2.2);
    let (cx, cy) = ((x0 + x1) / 2., (y0 + y1) / 2.);
    let fx = |x: f32| (w / 2. + (x - cx) * s) / w;
    let fy = |y: f32| (h / 2. + (y - cy) * s) / h;
    let dots = notes
        .iter()
        .zip(raw)
        .map(|(n, (x, y, k))| Dot { x: fx(x), y: fy(y), z: depth(&n.uid), r: dot_size(n.uses), cluster: k })
        .collect();
    let clusters = order
        .iter()
        .enumerate()
        .map(|(k, c)| Cluster { name: names[*c].clone(), x: fx(at[k].0), y: fy(at[k].1), top: fy(at[k].1 - radius_of(*c)), size: members[*c].len() })
        .collect();
    (dots, clusters)
}

/// The lines the graph draws: one chat or one topic anywhere, one author only inside a cluster (across clusters it
/// would join nearly everything).
pub fn soft_links(notes: &[NoteRow], dots: &[Dot]) -> Vec<(usize, usize)> {
    #[cfg(test)]
    RUNS.with(|c| c.set((c.get().0, c.get().1 + 1)));
    links(notes).into_iter().filter(|(a, b, k)| *k != Link::Author || dots[*a].cluster == dots[*b].cluster).map(|(a, b, _)| (a, b)).collect()
}

/// A cluster's colour: the kit's accents in turn.
fn tint(k: usize, t: &nova_kit::Theme) -> Hsla {
    [t.primary, t.researcher, t.scout, t.atlas, t.iris, t.ok, t.warn, t.signal][k % 8]
}

/// What the graph keeps between frames: where the canvas was, where each dot was painted, the hovered dot, a drag in
/// progress and the parallax easing back.
struct State {
    bounds: Option<Bounds<Pixels>>,
    painted: Vec<(f32, f32, f32)>,
    hover: Option<usize>,
    press: Option<Point<Pixels>>,
    dragged: bool,
    off: (Tween, Tween),
    key: u64,
    /// The layout last drawn, and the key of what it was laid out from ([`layout_key`]).
    laid: Option<(u64, Rc<Laid>)>,
}
impl gpui::Global for State {}

impl Default for State {
    fn default() -> Self {
        State { bounds: None, painted: vec![], hover: None, press: None, dragged: false, off: (Tween::new(0.), Tween::new(0.)), key: 0, laid: None }
    }
}

/// The parallax offset now: the drag's, or easing back to rest.
fn offset(s: &State) -> (f32, f32) {
    (s.off.0.value(), s.off.1.value())
}

/// The dot under `p`, nearest first, within its painted radius and a little more.
fn hit(s: &State, p: Point<Pixels>) -> Option<usize> {
    let (px_, py_) = (f32::from(p.x), f32::from(p.y));
    s.painted
        .iter()
        .enumerate()
        .filter_map(|(i, (x, y, r))| {
            let d = ((x - px_).powi(2) + (y - py_).powi(2)).sqrt();
            (d <= r + 3.).then_some((i, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Where dot `d` paints in `b`, moved by the parallax `off` by its depth.
fn place(d: &Dot, b: Bounds<Pixels>, off: (f32, f32)) -> (f32, f32, f32) {
    let k = PARALLAX * (0.2 + 0.8 * d.z);
    let x = f32::from(b.origin.x) + f32::from(b.size.width) * d.x + off.0 * k;
    let y = f32::from(b.origin.y) + f32::from(b.size.height) * d.y + off.1 * k;
    // Perspective: near dots larger.
    (x, y, d.r * (0.7 + 0.6 * d.z))
}

fn fingerprint(notes: &[&NoteRow]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for n in notes {
        n.uid.hash(&mut h);
        n.uses.hash(&mut h);
    }
    h.finish()
}

/// What [`layout`] and [`soft_links`] read: each note's uid, use count, topic, place, side, chat and author, the
/// team's name and the canvas width.
fn layout_key(notes: &[&NoteRow], team: Option<&TeamRow>, w: f32) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for n in notes {
        (&n.uid, n.uses, &n.topic, &n.place, &n.workspace, n.thread, &n.added_by).hash(&mut h);
    }
    team.map(|t| &t.name).hash(&mut h);
    w.to_bits().hash(&mut h);
    h.finish()
}

/// The graph laid out for one set of notes on one width: its dots and clusters, its soft lines, the order the dots
/// paint in (far first), the most used dot, and each dot's note.
struct Laid {
    dots: Vec<Dot>,
    clusters: Vec<Cluster>,
    joins: Vec<(usize, usize)>,
    back: Vec<usize>,
    top: Option<Dot>,
    uids: Vec<String>,
}

/// `notes` laid out on a `w` wide canvas: the last frame's while the notes and width are the same, so a hover, a drag
/// or a parallax frame only moves and paints the dots.
fn laid_out(notes: &[&NoteRow], team: Option<&TeamRow>, w: f32, cx: &mut App) -> Rc<Laid> {
    let key = layout_key(notes, team, w);
    if let Some((k, l)) = &cx.default_global::<State>().laid {
        if *k == key {
            return l.clone();
        }
    }
    let owned: Vec<NoteRow> = notes.iter().map(|n| (*n).clone()).collect();
    let (dots, clusters) = layout(&owned, team, w, GRAPH_H);
    let joins = soft_links(&owned, &dots);
    let mut back: Vec<usize> = (0..dots.len()).collect();
    nova_data::sequence_core::sort::by(&mut back, &|a, b| dots[*a].z.total_cmp(&dots[*b].z));
    let top = dots.iter().enumerate().max_by_key(|(i, _)| (owned[*i].uses, std::cmp::Reverse(*i))).map(|(_, d)| *d);
    let uids = owned.into_iter().map(|n| n.uid).collect();
    let l = Rc::new(Laid { dots, clusters, joins, back, top, uids });
    cx.default_global::<State>().laid = Some((key, l.clone()));
    l
}

/// The graph tilted as a drag of (`dx`, `dy`) leaves it, then easing back to rest as a release does (the bench's
/// tilt step; reduced motion lands at once).
pub fn tilt(dx: f32, dy: f32, window: &mut Window, cx: &mut App) {
    let back = nova_kit::motion::dur(ease::DEEPER.dur, cx.reduce_motion());
    let s = cx.default_global::<State>();
    s.off.0.set(dx);
    s.off.1.set(dy);
    s.off.0.to(0., back, ease::DEEPER.curve);
    s.off.1.to(0., back, ease::DEEPER.curve);
    window.refresh();
}

/// The graph of `notes` (the newest [`GRAPH_MAX`]): the canvas, the clusters' names, the hovered note's card.
pub fn graph(notes: &[&NoteRow], team: Option<&TeamRow>, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let reduce = cx.reduce_motion();
    let notes: Vec<&NoteRow> = notes.iter().take(GRAPH_MAX).copied().collect();
    let key = fingerprint(&notes);
    {
        let s = cx.default_global::<State>();
        if s.key != key {
            s.key = key;
            s.hover = None;
            s.painted.clear();
        }
    }
    let bounds = cx.default_global::<State>().bounds;
    let w = bounds.map_or(super::COLUMN_W, |b| f32::from(b.size.width));
    let laid = laid_out(&notes, team, w, cx);
    let hover = cx.default_global::<State>().hover.filter(|h| *h < laid.dots.len());
    let moving = cx.default_global::<State>().off.0.active() || cx.default_global::<State>().off.1.active();
    if moving {
        window.request_animation_frame();
    }
    let ground = t.bg;
    let paint = laid.clone();
    let pt = t.clone();
    let lines = canvas(
        |_, _, _| {},
        move |b, _, window, cx: &mut App| {
            let off = offset(cx.default_global::<State>());
            let (paint_dots, joins) = (&paint.dots, &paint.joins);
            let at: Vec<(f32, f32, f32)> = paint_dots.iter().map(|d| place(d, b, off)).collect();
            // Lines first, under every dot, fainter the farther their ends.
            for (i, j) in joins {
                let (a, c) = (at[*i], at[*j]);
                let near = (paint_dots[*i].z + paint_dots[*j].z) / 2.;
                let lit = hover.is_some_and(|h| h == *i || h == *j);
                let ink = pt.text3.opacity(if lit { 0.55 } else { 0.10 + 0.16 * near });
                // A slight bow, so a line reads soft rather than ruled.
                let (mx, my) = ((a.0 + c.0) / 2., (a.1 + c.1) / 2.);
                let (dx, dy) = (c.0 - a.0, c.1 - a.1);
                let ctrl = point(px(mx - dy * 0.12), px(my + dx * 0.12));
                let mut p = PathBuilder::stroke(px(if lit { 1.25 } else { 1. }));
                p.move_to(point(px(a.0), px(a.1)));
                p.curve_to(point(px(c.0), px(c.1)), ctrl);
                if let Ok(p) = p.build() {
                    window.paint_path(p, ink);
                }
            }
            // Far dots first, so a near one covers a far one.
            for &i in &paint.back {
                let d = &paint_dots[i];
                let (x, y, r) = at[i];
                let base = tint(d.cluster, &pt);
                // Depth: a far dot fades toward the ground, a near one keeps its colour, lit from above.
                let body = base.opacity(0.42 + 0.58 * d.z);
                let lit = gpui::Hsla { l: (base.l + 0.16).min(0.95), ..base }.opacity(0.42 + 0.58 * d.z);
                let disc = Bounds::new(point(px(x - r), px(y - r)), gpui::size(px(2. * r), px(2. * r)));
                if hover == Some(i) {
                    let ring = Bounds::new(point(px(x - r - 3.), px(y - r - 3.)), gpui::size(px(2. * r + 6.), px(2. * r + 6.)));
                    window.paint_quad(gpui::fill(ring, base.opacity(0.22)).corner_radii(px(r + 3.)));
                }
                window.paint_quad(gpui::fill(disc, gpui::linear_gradient(180., gpui::linear_color_stop(lit, 0.), gpui::linear_color_stop(body, 1.))).corner_radii(px(r)));
                // A rim against the ground keeps overlapping dots apart.
                window.paint_quad(gpui::outline(disc, ground.opacity(0.55 * d.z), gpui::BorderStyle::Solid).corner_radii(px(r)));
            }
            let s = cx.default_global::<State>();
            s.bounds = Some(b);
            s.painted = at;
        },
    )
    .absolute()
    .size_full();
    let mut g = div()
        .id("memory-graph-canvas")
        .debug_selector(|| "memory-graph".into())
        .relative()
        .w_full()
        .h(u(GRAPH_H))
        .overflow_hidden()
        .when(hover.is_some(), |d| d.cursor_pointer())
        .child(lines)
        .on_mouse_down(MouseButton::Left, |e: &MouseDownEvent, _, cx| {
            let s = cx.default_global::<State>();
            s.press = Some(e.position);
            s.dragged = false;
        })
        .on_mouse_move(move |e: &MouseMoveEvent, w, cx| {
            let s = cx.default_global::<State>();
            match (s.press, e.pressed_button) {
                (Some(p), Some(MouseButton::Left)) => {
                    let (dx, dy) = (f32::from(e.position.x - p.x), f32::from(e.position.y - p.y));
                    if dx.abs() > CLICK_SLOP || dy.abs() > CLICK_SLOP {
                        s.dragged = true;
                    }
                    // Reduced motion: no parallax at all.
                    if !reduce {
                        s.off.0.set(dx);
                        s.off.1.set(dy);
                    }
                }
                _ => {
                    let h = hit(s, e.position);
                    if h == s.hover {
                        return;
                    }
                    s.hover = h;
                }
            }
            w.refresh();
        })
        .on_mouse_up(MouseButton::Left, {
            let laid = laid.clone();
            move |e: &MouseUpEvent, w, cx| {
                let s = cx.default_global::<State>();
                let (dragged, pressed) = (s.dragged, s.press.take());
                s.dragged = false;
                // Back to rest: eased, or at once under reduced motion.
                let back = nova_kit::motion::dur(ease::DEEPER.dur, reduce);
                s.off.0.to(0., back, ease::DEEPER.curve);
                s.off.1.to(0., back, ease::DEEPER.curve);
                if pressed.is_some() && !dragged {
                    if let Some(i) = hit(s, e.position) {
                        if let Some(uid) = laid.uids.get(i).cloned() {
                            super::open_item(&uid, w, cx);
                        }
                    }
                }
                w.refresh();
            }
        })
        .on_hover(|on, w, cx| {
            if !*on {
                cx.default_global::<State>().hover = None;
                w.refresh();
            }
        });
    // An anchor on the most used note's dot, at rest, for a script or a test to point at (`hover memory-graph-top`).
    if let Some(d) = laid.top {
        g = g.child(div().debug_selector(|| "memory-graph-top".into()).absolute().left(gpui::relative(d.x)).top(u(d.y * GRAPH_H - ANCHOR / 2.)).size(u(ANCHOR)).ml(u(-ANCHOR / 2.)));
    }
    // The clusters' names, above each, the biggest in full ink; a cluster of one has none (its dot says it).
    for (k, c) in laid.clusters.iter().enumerate().filter(|(_, c)| c.size > 1) {
        let sel = format!("memory-cluster-{k}");
        let ink = if k == 0 { t.text2 } else { t.text3 };
        g = g.child(
            div()
                .debug_selector(move || sel)
                .absolute()
                .left(gpui::relative(c.x))
                .top(u(c.top * GRAPH_H - 18.))
                .w(u(NAME_W))
                .ml(u(-NAME_W / 2.))
                .flex()
                .justify_center()
                .child(nova_kit::typeface::clip_fill(label(SharedString::from(c.name.clone()), Role::META, ink)).justify_center()),
        );
    }
    // The hovered note: its words, who and when, beside its dot.
    if let (Some(i), Some(b)) = (hover, bounds) {
        let n = notes[i];
        let (x, y, r) = place(&laid.dots[i], b, offset(cx.default_global::<State>()));
        let (lx, ly) = (x - f32::from(b.origin.x), y - f32::from(b.origin.y));
        let right = lx + r + sp_3 + TIP_W < f32::from(b.size.width);
        let left = if right { lx + r + sp_3 } else { (lx - r - sp_3 - TIP_W).max(0.) };
        let sel = format!("memory-node-{}", n.uid);
        let tip = nova_kit::controls::card(cx)
            .bg(t.card)
            .debug_selector(|| "memory-graph-tip".into())
            .absolute()
            .left(u(left))
            .top(u((ly - 20.).max(0.)))
            .w(u(TIP_W))
            .px(u(sp_4))
            .py(u(sp_3))
            .flex()
            .flex_col()
            .gap(u(sp_2))
            .child(div().debug_selector(move || sel).child(label(n.text.clone(), Role::SECONDARY, t.text1).whitespace_normal().line_clamp(4)))
            .child(label(format!("{}, {}", n.when, super::uses_word(n.uses)), Role::META, t.text3));
        g = g.child(tip);
    }
    div().w_full().child(g)
}

#[cfg(test)]
thread_local! {
    /// Tests: how many times [`layout`] and [`soft_links`] ran.
    static RUNS: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(uid: &str, topic: &str, uses: i64) -> NoteRow {
        NoteRow {
            uid: uid.into(),
            id: 1,
            text: "t".into(),
            topic: topic.into(),
            pinned: false,
            place: "Memory".into(),
            when: "Now".into(),
            pilot: None,
            layer: "Personal".into(),
            uses,
            unverified: false,
            chained: false,
            workspace: None,
            added_by: ("person".into(), "me".into()),
            owner: ("person".into(), "me".into()),
            thread: None,
            fact: None,
            from_pilot: None,
            from_turn: None,
        }
    }

    /// Clusters gather notes by topic (any case), else by the chat they came from, else by side; the biggest stands in
    /// the middle; nothing leaves the canvas; dots of one cluster sit closer to its centre than to another's.
    #[test]
    fn the_graph_gathers_notes_by_what_they_share_and_fits_the_canvas() {
        let mut notes: Vec<NoteRow> = (0..12).map(|i| note(&format!("d{i}"), if i % 3 == 0 { "Deploys" } else { "deploys" }, 0)).collect();
        notes.extend((0..5).map(|i| note(&format!("s{i}"), "style", 0)));
        let mut chat = note("c0", "", 0);
        chat.place = "# launch".into();
        notes.push(chat);
        notes.push(note("p0", "", 0));
        assert_eq!(cluster_of(&notes[0], None), "Deploys");
        assert_eq!(cluster_of(&notes[17], None), "# launch");
        assert_eq!(cluster_of(&notes[18], None), "Personal");
        let (dots, clusters) = layout(&notes, None, 800., GRAPH_H);
        assert_eq!(clusters.iter().map(|c| (c.name.as_str(), c.size)).collect::<Vec<_>>(), vec![("Deploys", 12), ("Style", 5), ("# launch", 1), ("Personal", 1)]);
        assert!((clusters[0].x - 0.5).abs() < 0.2 && (clusters[0].y - 0.5).abs() < 0.2, "the biggest in the middle: {:?}", clusters[0]);
        for d in &dots {
            assert!((0.0..=1.0).contains(&d.x) && (0.0..=1.0).contains(&d.y), "inside: {d:?}");
        }
        let dist = |d: &Dot, c: &Cluster| ((d.x - c.x) * 800.).hypot((d.y - c.y) * GRAPH_H);
        for d in &dots {
            let own = dist(d, &clusters[d.cluster]);
            assert!(clusters.iter().enumerate().all(|(k, c)| k == d.cluster || own < dist(d, c)), "a dot is nearest its own cluster: {d:?}");
        }
        assert_eq!(layout(&notes, None, 800., GRAPH_H), (dots, clusters), "the same notes lay out the same");
    }

    /// A dot grows with use on a log scale, up to a cap; its depth comes from its uid, stays put and spreads over 0..1.
    #[test]
    fn a_dot_grows_with_use_and_keeps_its_depth() {
        assert_eq!(dot_size(0), DOT_MIN);
        assert!(dot_size(1) > dot_size(0) && dot_size(10) > dot_size(1));
        assert_eq!(dot_size(10_000), DOT_MAX);
        assert_eq!(depth("abc"), depth("abc"));
        let zs: Vec<f32> = (0..200).map(|i| depth(&format!("{i:032x}"))).collect();
        assert!(zs.iter().all(|z| (0.0..=1.0).contains(z)));
        assert!(zs.iter().any(|z| *z < 0.2) && zs.iter().any(|z| *z > 0.8), "near and far both");
    }

    /// The lines: one chat and one topic join anywhere; one author only inside a cluster.
    #[test]
    fn soft_lines_join_by_chat_and_topic_and_by_author_only_within_a_cluster() {
        let mut a = note("a", "deploys", 0);
        a.thread = Some(7);
        let mut b = note("b", "style", 0);
        b.thread = Some(7);
        let c = note("c", "style", 0);
        let d = note("d", "other", 0);
        let notes = vec![a, b, c, d];
        let (dots, _) = layout(&notes, None, 800., GRAPH_H);
        let got = soft_links(&notes, &dots);
        assert!(got.contains(&(0, 1)), "one chat across clusters");
        assert!(got.contains(&(1, 2)), "one topic");
        assert!(!got.iter().any(|(x, y)| (*x, *y) == (2, 3) || (*x, *y) == (0, 3)), "one author across clusters: no line: {got:?}");
    }

    struct Graph(Vec<NoteRow>);
    impl gpui::Render for Graph {
        fn render(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
            let notes: Vec<&NoteRow> = self.0.iter().collect();
            div().size_full().child(graph(&notes, None, window, cx))
        }
    }

    /// Every hover, drag and parallax frame over a 400-note graph re-ran the cluster layout (its repulsion passes)
    /// and the soft lines. The notes and the canvas did not change, so neither runs again: a frame only moves and
    /// paints the dots where they already are.
    #[gpui::test]
    fn hover_drag_and_tilt_reuse_the_laid_out_graph(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let notes: Vec<NoteRow> = (0..GRAPH_MAX)
            .map(|i| {
                let mut n = note(&format!("{i:032x}"), ["deploys", "style", "tests", "", "release"][i % 5], (i % 9) as i64);
                n.thread = Some((i % 23) as i64);
                n
            })
            .collect();
        let (_v, vcx) = cx.add_window_view(move |_, _| Graph(notes));
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        let canvas = vcx.debug_bounds("memory-graph").expect("the canvas");
        assert!(RUNS.with(|c| c.get()).0 > 0, "control: the first frame lays the graph out");
        RUNS.with(|c| c.set((0, 0)));
        let at = |fx: f32, fy: f32| gpui::point(canvas.origin.x + canvas.size.width * fx, canvas.origin.y + canvas.size.height * fy);
        // Hover across it, drag it (parallax), let go, and tilt it as the bench does.
        for k in 0..30 {
            vcx.simulate_mouse_move(at(0.1 + k as f32 / 40., 0.5), None, gpui::Modifiers::none());
        }
        vcx.simulate_mouse_down(at(0.5, 0.5), MouseButton::Left, gpui::Modifiers::none());
        for k in 0..20 {
            vcx.simulate_mouse_move(at(0.5 + k as f32 / 100., 0.5), Some(MouseButton::Left), gpui::Modifiers::none());
        }
        vcx.simulate_mouse_up(at(0.7, 0.5), MouseButton::Left, gpui::Modifiers::none());
        vcx.update(|w, cx| tilt(40., -20., w, cx));
        for _ in 0..10 {
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx)
            });
        }
        assert_eq!(RUNS.with(|c| c.get()), (0, 0), "no layout and no soft lines while the notes and canvas stay the same");
        assert!(vcx.debug_bounds("memory-graph").is_some(), "the graph still draws");
    }

    /// The cache keys on what the layout reads: another note, a note moved to another topic, or another width lays
    /// the graph out again.
    #[gpui::test]
    fn the_graph_lays_out_again_when_its_notes_or_width_change(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let (view, vcx) = cx.add_window_view(|_, _| Graph((0..20).map(|i| note(&format!("n{i}"), "deploys", 0)).collect()));
        vcx.run_until_parked();
        vcx.update(|w, cx| w.draw(cx).clear(cx));
        let redraw = |vcx: &mut gpui::VisualTestContext| {
            RUNS.with(|c| c.set((0, 0)));
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx)
            });
            RUNS.with(|c| c.get()).0
        };
        assert_eq!(redraw(vcx), 0, "control: the same notes reuse the layout");
        vcx.update(|_, cx| view.update(cx, |g, _| g.0[3].topic = "style".into()));
        assert!(redraw(vcx) > 0, "a note on another topic lays out again");
        vcx.update(|_, cx| view.update(cx, |g, _| g.0.push(note("n99", "deploys", 0))));
        assert!(redraw(vcx) > 0, "another note lays out again");
        vcx.simulate_resize(gpui::size(gpui::px(700.), gpui::px(900.)));
        assert!(redraw(vcx) > 0 || redraw(vcx) > 0, "another width lays out again");
        assert_eq!(redraw(vcx), 0, "and then holds");
    }
}
