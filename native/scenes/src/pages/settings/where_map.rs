//! 617's Map: this computer and a line to each linked one. It is a star because this computer only sees its own links
//! (`DeviceList` is this computer's view, and a device code joins the whole circle). Each line says its state in a word
//! as well as a colour: Direct, Relay, Offline or Off. An arrow into this computer means that peer may read here
//! (`Api::remote_access`). The geometry here is pure and unit-tested; the frame is drawn from it each frame, and
//! nothing ticks at rest.

use gpui::{canvas, div, point, prelude::FluentBuilder, px, AnyElement, App, Div, ElementId, Global, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement, PathBuilder, Pixels, Point, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::{search_input, search_matches, search_query, signal_dot, Button, ButtonKind};
use nova_kit::overlays::Tooltip;
use nova_kit::typeface::{label, Role, SEP};
use nova_kit::units::{hair, sp_1, sp_4, sp_6, sp_7, sp_8};
use nova_kit::{u, ActiveTheme};

use super::ui::device_icon;

/// The map's search field, kept by this name (`search-devices-map`).
pub(super) const SEARCH: &str = "devices-map";
pub(super) const SEARCH_HINT: &str = "Find a computer";
/// The region the computers are drawn in.
pub(super) const MAP_H: f32 = 320.;
/// The search bar above the region, the foot below it, and a line's label pill.
const SEARCH_H: f32 = 52.;
const FOOT_H: f32 = 44.;
const PILL_H: f32 = 22.;
/// A linked computer's box, and this computer's pill (its one line needs less room).
pub(super) const NODE_W: f32 = 208.;
pub(super) const NODE_H: f32 = 56.;
pub(super) const THIS_W: f32 = 160.;
pub(super) const THIS_H: f32 = 44.;
/// One linked computer under the next (an 8 grid), and the column they stand in: far enough over for a line's pill to
/// sit clear of both boxes.
const ROW_PITCH: f32 = 88.;
const COL_X: f32 = 424.;
/// Zoom moves the computers, never resamples their words: at the smallest the boxes still clear each other
/// (`ROW_PITCH * ZOOM_MIN` is over `NODE_H`).
pub(super) const ZOOM_MIN: f32 = 0.75;
pub(super) const ZOOM_MAX: f32 = 1.5;
/// The frame's two hairlines, between the column and the region.
const FRAME: f32 = 2.;
/// The room a fitted map keeps between this computer and the column for a line's pill ("Direct | Reads sessions" at
/// Large text is 222, with 8 clear each side, on the 8 grid).
const LINE_ROOM: f32 = 240.;
/// The narrowest column the map is drawn in: the star fitted with [`LINE_ROOM`] for its pills, [`FIT_PAD`] clear each
/// side, in its frame. A narrower column (the minimum window and the nav breakpoint give 359) draws the List.
pub(super) const MAP_MIN_W: f32 = THIS_W + LINE_ROOM + NODE_W + 2. * FIT_PAD + FRAME;
/// Fit never blows a small circle up past this (T3 Code's fleet fit stops at 1.15 too).
pub(super) const FIT_MAX: f32 = 1.15;
pub(super) const FIT_PAD: f32 = 24.;
const ZOOM_STEP: f32 = 1.2;

/// How a linked computer's line to this one is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Line {
    Direct,
    Relay,
    Offline,
    /// Switched off in Settings: Devices sends it nothing.
    Off,
}

impl Line {
    /// The word on the line's pill: the state never rests on the colour alone (BRAND 15).
    pub(super) fn word(self) -> &'static str {
        match self {
            Line::Direct => "Direct",
            Line::Relay => "Relay",
            Line::Offline => "Offline",
            Line::Off => "Off",
        }
    }
}

/// A linked computer's line from its presence (`DeviceRow.online`, `.path`) and its switch.
pub(super) fn line_of(online: bool, path: Option<&str>, on: bool) -> Line {
    match (on, online, path) {
        (false, ..) => Line::Off,
        (_, false, _) => Line::Offline,
        (_, true, Some("relay")) => Line::Relay,
        _ => Line::Direct,
    }
}

/// What a peer may read here (`Api::remote_access`: sessions, brain), as the arrow's pill says it.
pub(super) fn reads_word(sessions: Option<bool>, brain: Option<bool>) -> Option<&'static str> {
    match (sessions == Some(true), brain == Some(true)) {
        (true, true) => Some("Reads sessions and brain"),
        (true, false) => Some("Reads sessions"),
        (false, true) => Some("Reads brain"),
        _ => None,
    }
}

/// A computer on the map: this one first, then each linked one.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Node {
    /// What the map keeps as chosen: the device key, or the name on the sample's computers.
    pub id: String,
    pub name: SharedString,
    pub kind: &'static str,
    pub this: bool,
    pub line: Line,
    /// Its state beside its name as the list's dot: connected (green) or not (grey), and the words for its tip
    /// ("Connected", "Offline, last seen 1h ago"); none on this computer, a waiting one or one turned off.
    pub dot: Option<(bool, String)>,
    /// The box's line, only when it says something: its Pilots, "Waiting..." or "Turned off".
    pub sub: String,
    pub reads: Option<&'static str>,
}

/// A box in map units, before the view's pan and zoom.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Where each node stands (same order as the nodes) and the whole drawing's size.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Layout {
    pub boxes: Vec<Rect>,
    pub w: f32,
    pub h: f32,
}

/// This computer on the left, centred on the column of linked computers to its right.
pub(super) fn layout(n: usize) -> Layout {
    let others = n.saturating_sub(1);
    if others == 0 {
        return Layout { boxes: vec![Rect { x: 0., y: 0., w: THIS_W, h: THIS_H }; n.min(1)], w: THIS_W, h: THIS_H };
    }
    let h = (others - 1) as f32 * ROW_PITCH + NODE_H;
    let mut boxes = vec![Rect { x: 0., y: (h - THIS_H) / 2., w: THIS_W, h: THIS_H }];
    boxes.extend((0..others).map(|i| Rect { x: COL_X, y: i as f32 * ROW_PITCH, w: NODE_W, h: NODE_H }));
    Layout { boxes, w: COL_X + NODE_W, h }
}

/// The nodes a query keeps at full ink: every word of it in the name, whatever the case (the kit's search rule); no
/// words keep them all.
pub(super) fn search(nodes: &[Node], q: &str) -> Vec<usize> {
    let q = q.trim().to_lowercase();
    nodes.iter().enumerate().filter(|(_, n)| search_matches(&q, &[n.name.as_ref()])).map(|(i, _)| i).collect()
}

/// The person's pan and zoom: a map point `p` is drawn at `pan + p * scale`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct View {
    pub scale: f32,
    pub pan: (f32, f32),
}

/// Where `r`'s corner is drawn in `v`. Its size is not scaled: zoom spreads or gathers the computers, and their words
/// stay at their real size.
pub(super) fn place(r: &Rect, v: View) -> (f32, f32) {
    (v.pan.0 + r.x * v.scale, v.pan.1 + r.y * v.scale)
}

/// `v` zoomed by `factor` about `anchor` (in the region's own coordinates), within [`ZOOM_MIN`]..=[`ZOOM_MAX`]: the
/// map point under the anchor stays under it.
pub(super) fn zoom(v: View, factor: f32, anchor: (f32, f32)) -> View {
    let scale = (v.scale * factor).clamp(ZOOM_MIN, ZOOM_MAX);
    let k = scale / v.scale;
    View { scale, pan: (anchor.0 - (anchor.0 - v.pan.0) * k, anchor.1 - (anchor.1 - v.pan.1) * k) }
}

/// The view that shows the whole drawing in a `vw` by `vh` region, [`FIT_PAD`] clear of its edges where it can, never
/// past [`FIT_MAX`] or under [`ZOOM_MIN`], and centred.
pub(super) fn fit(l: &Layout, vw: f32, vh: f32) -> View {
    let (rw, rh) = (vw - 2. * FIT_PAD, vh - 2. * FIT_PAD);
    let mut s = FIT_MAX;
    for b in &l.boxes {
        if b.x > 0. {
            s = s.min((rw - b.w) / b.x);
        }
        if b.y > 0. {
            s = s.min((rh - b.h) / b.y);
        }
    }
    let s = s.clamp(ZOOM_MIN, FIT_MAX);
    let ew = l.boxes.iter().map(|b| b.x * s + b.w).fold(0., f32::max);
    let eh = l.boxes.iter().map(|b| b.y * s + b.h).fold(0., f32::max);
    View { scale: s, pan: ((vw - ew) / 2., (vh - eh) / 2.) }
}

/// The curve from this computer's right side to a linked computer's left: start, two controls, end.
pub(super) fn edge(from: (f32, f32), to: (f32, f32)) -> [(f32, f32); 4] {
    let dx = ((to.0 - from.0) / 2.).max(24.);
    [from, (from.0 + dx, from.1), (to.0 - dx, to.1), to]
}

/// The curve's middle (t = 0.5), where its pill sits.
pub(super) fn mid(e: &[(f32, f32); 4]) -> (f32, f32) {
    ((e[0].0 + 3. * e[1].0 + 3. * e[2].0 + e[3].0) / 8., (e[0].1 + 3. * e[1].1 + 3. * e[2].1 + e[3].1) / 8.)
}

/// The line under the map: how many computers and how many are online or relayed, the parts apart with [`SEP`].
pub(super) fn summary(nodes: &[Node]) -> String {
    let n = nodes.len();
    let mut parts = vec![format!("{n} {}", if n == 1 { "computer" } else { "computers" })];
    let online = nodes.iter().filter(|n| !n.this && matches!(n.line, Line::Direct | Line::Relay)).count();
    let relayed = nodes.iter().filter(|n| n.line == Line::Relay).count();
    if online > 0 {
        parts.push(format!("{online} online"));
    }
    if relayed > 0 {
        parts.push(format!("{relayed} relayed"));
    }
    parts.join(SEP)
}

/// The map's session state: the person's view (`None` follows the fit), the chosen computer, a drag in progress and
/// where the region was last laid out (for the wheel's anchor).
#[derive(Default)]
pub(super) struct MapState {
    pub view: Option<View>,
    pub chosen: Option<String>,
    shown: Option<View>,
    drag: Option<(Point<Pixels>, View)>,
    origin: Point<Pixels>,
    /// The Devices card's width as last drawn, which decides whether it holds the map.
    column: Option<f32>,
}

impl Global for MapState {}

pub(super) fn state(cx: &mut App) -> &mut MapState {
    cx.default_global::<MapState>()
}

/// A line as wide as the Devices card and no taller, which records the card's drawn width; a change draws the page
/// again. The drawn width decides: the column's estimate runs narrow inside the Settings sheet.
pub(super) fn measure() -> impl IntoElement {
    canvas(
        |b, _, cx| {
            let (w, s) = (units(b.size.width), state(cx));
            if s.column.is_none_or(|old| (old - w).abs() > 0.5) {
                s.column = Some(w);
                // Asked of the app: a window refresh while it draws is dropped.
                cx.refresh_windows();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .w_full()
    .h(px(0.))
}

/// Whether the Devices card holds the map at [`MAP_MIN_W`]: its drawn width, and before its first frame it is taken
/// to (the first frame measures it, so the map is right on the second).
pub(super) fn roomy(cx: &mut App) -> bool {
    state(cx).column.is_none_or(|w| w >= MAP_MIN_W)
}

/// A length in our units (what `u` scales), from window pixels.
fn units(p: Pixels) -> f32 {
    f32::from(p) / f32::from(u(1.))
}

/// The view as drawn now, changed by `f`, kept as the person's.
fn change(f: impl FnOnce(View) -> View, cx: &mut App) {
    let s = state(cx);
    if let Some(v) = s.view.or(s.shown) {
        s.view = Some(f(v));
    }
    cx.refresh_windows();
}

fn ink(line: Line, chosen: bool, cx: &App) -> Hsla {
    let t = cx.theme();
    match (chosen, line) {
        (true, _) => t.signal,
        (_, Line::Direct) => t.ok,
        (_, Line::Relay) => t.text2,
        _ => t.text3,
    }
}

/// A grey pill with a word (Mark style), centred on `at`; its handle carries the word, so a test reads what is drawn.
fn pill(sel: String, word: &str, at: (f32, f32), cx: &App) -> Div {
    let t = cx.theme();
    let p = div().flex_none().h(u(PILL_H)).px(u(sp_4)).rounded_full().bg(t.fill).flex().items_center().child(label(word.to_string(), Role::CONTROL, t.text2).whitespace_nowrap());
    div().absolute().left(u(at.0 - 120.)).top(u(at.1 - PILL_H / 2.)).w(u(240.)).flex().justify_center().child(div().debug_selector(move || sel).child(p))
}

/// The map's frame: the search, the region of computers and lines, and the legend with the zoom controls. `width` is
/// the region's width until the card has been measured once; `on_choose` gets a node's id when its
/// box is pressed.
pub(super) fn map(nodes: &[Node], width: f32, on_choose: impl Fn(String, &mut Window, &mut App) + Clone + 'static, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    // The region is the card less its frame, measured a frame ahead of the map ([`measure`]).
    let width = state(cx).column.map_or(width, |c| c - FRAME);
    let lay = layout(nodes.len());
    let fitted = fit(&lay, width, MAP_H);
    let view = state(cx).view.unwrap_or(fitted);
    state(cx).shown = Some(view);
    let chosen = state(cx).chosen.clone();
    let lit = search(nodes, &search_query(SEARCH, cx));
    let focus = window.use_keyed_state("devices-map-focus", cx, |_, cx| cx.focus_handle()).read(cx).clone();

    let at: Vec<(f32, f32)> = lay.boxes.iter().map(|b| place(b, view)).collect();
    let mut edges = Vec::new();
    let mut pills = Vec::new();
    if let (Some(this), Some(tb)) = (at.first(), lay.boxes.first()) {
        let from = (this.0 + tb.w, this.1 + tb.h / 2.);
        for (i, n) in nodes.iter().enumerate().skip(1) {
            let b = &lay.boxes[i];
            let e = edge(from, (at[i].0, at[i].1 + b.h / 2.));
            let picked = chosen.as_deref() == Some(n.id.as_str());
            edges.push((e, n.line, ink(n.line, picked, cx), n.reads.is_some()));
            let m = mid(&e);
            let word = n.reads.map_or_else(|| n.line.word().to_string(), |r| format!("{}{SEP}{r}", n.line.word()));
            pills.push(pill(format!("map-edge-label-{i}:{word}"), &word, m, cx));
        }
    }
    let arrow = t.text2;
    let lines = canvas(
        |b, _, cx| state(cx).origin = b.origin,
        move |b, _, window, _| {
            let to = |p: (f32, f32)| point(b.origin.x + u(p.0), b.origin.y + u(p.1));
            for (e, line, colour, reads) in &edges {
                let mut path = PathBuilder::stroke(u(1.5));
                if matches!(line, Line::Offline | Line::Off) {
                    path = path.dash_array(&[u(4.), u(4.)]);
                }
                path.move_to(to(e[0]));
                path.cubic_bezier_to(to(e[3]), to(e[1]), to(e[2]));
                if let Ok(p) = path.build() {
                    window.paint_path(p, *colour);
                }
                // The peer reads here: an arrowhead into this computer.
                if *reads {
                    let (x, y) = e[0];
                    let mut head = PathBuilder::fill();
                    head.add_polygon(&[to((x + 1., y)), to((x + 9., y - 5.)), to((x + 9., y + 5.))], true);
                    if let Ok(p) = head.build() {
                        window.paint_path(p, arrow);
                    }
                }
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();

    let boxes = nodes.iter().enumerate().map(|(i, n)| {
        let b = &lay.boxes[i];
        let picked = chosen.as_deref() == Some(n.id.as_str());
        let (id, choose) = (n.id.clone(), on_choose.clone());
        let name = label(n.name.clone(), Role::ROW, t.text1).whitespace_nowrap().overflow_hidden().text_ellipsis();
        let mut title = div().flex().items_center().min_w_0().gap(u(6.)).child(name);
        if let Some((on, word)) = n.dot.clone().filter(|_| !n.this) {
            let (said, ink) = (format!("map-status-{i}:{word}"), format!("map-dot-{i}:{}", if on { "green" } else { "grey" }));
            let dot = signal_dot(if on { t.ok } else { t.text3 }).debug_selector(move || ink);
            title = title.child(div().id(ElementId::Name(format!("map-status-{i}").into())).flex_none().debug_selector(move || said).tooltip(Tooltip::text(word)).child(dot));
        }
        let words = div().flex().flex_col().min_w_0().child(title);
        let words = words.when(!n.this && !n.sub.is_empty(), |d| d.child(label(n.sub.clone(), Role::META, t.text3).whitespace_nowrap().overflow_hidden().text_ellipsis()));
        let mut node = div()
            .id(ElementId::Name(format!("map-node-{i}").into()))
            .debug_selector(move || format!("map-node-{i}"))
            .absolute()
            .left(u(at[i].0))
            .top(u(at[i].1))
            .w(u(b.w))
            .h(u(b.h))
            .px(u(if n.this { sp_8 } else { sp_7 }))
            .flex()
            .items_center()
            .gap(u(10.))
            .bg(if picked { t.selected } else { t.fill })
            .border(hair(1.))
            .border_color(if picked { t.signal } else { gpui::transparent_black() })
            .cursor_pointer()
            .hover(|d| d.bg(t.hover))
            .child(device_icon(n.kind, 16., cx))
            .child(words)
            .on_click(move |_, w, cx| choose(id.clone(), w, cx));
        node = if n.this { node.rounded_full() } else { node.rounded(u(nova_kit::units::radius::CARD)) };
        node.when(!lit.contains(&i), |d| d.opacity(0.4)).into_any_element()
    });
    let boxes: Vec<AnyElement> = boxes.collect();

    let k1 = focus.clone();
    let region = div()
        .id("devices-map-region")
        .debug_selector(|| "devices-map-region".into())
        .relative()
        .w_full()
        .h(u(MAP_H))
        .overflow_hidden()
        .track_focus(&focus)
        .on_mouse_down(MouseButton::Left, move |e, w, cx| {
            w.focus(&k1, cx);
            let s = state(cx);
            if let Some(v) = s.view.or(s.shown) {
                s.drag = Some((e.position, v));
            }
        })
        .on_mouse_move(|e, _, cx| {
            let Some((start, v)) = state(cx).drag else { return };
            if e.pressed_button != Some(MouseButton::Left) {
                state(cx).drag = None;
                return;
            }
            let d = e.position - start;
            state(cx).view = Some(View { scale: v.scale, pan: (v.pan.0 + units(d.x), v.pan.1 + units(d.y)) });
            cx.refresh_windows();
        })
        .on_mouse_up(MouseButton::Left, |_, _, cx| state(cx).drag = None)
        // Plain scrolling stays the page's; with the command key (or a pinch, which arrives the same way) it zooms.
        .on_scroll(|e, _, cx| {
            if !e.modifiers.platform {
                return;
            }
            let dy = units(e.delta.pixel_delta(px(16.)).y);
            let o = state(cx).origin;
            let anchor = (units(e.position.x - o.x), units(e.position.y - o.y));
            change(|v| zoom(v, (1. + dy * 0.005).clamp(0.5, 2.), anchor), cx);
            cx.stop_propagation();
        })
        .on_key_down(move |e: &gpui::KeyDownEvent, _, cx| {
            let centre = (width / 2., MAP_H / 2.);
            match e.keystroke.key.as_str() {
                "+" | "=" => change(|v| zoom(v, ZOOM_STEP, centre), cx),
                "-" => change(|v| zoom(v, 1. / ZOOM_STEP, centre), cx),
                "0" => {
                    state(cx).view = None;
                    cx.refresh_windows();
                }
                _ => return,
            }
            cx.stop_propagation();
        })
        .child(lines)
        .children(pills)
        .children(boxes);

    let swatch = |word: &'static str, colour: Hsla| div().flex().items_center().gap(u(6.)).child(div().w(u(14.)).h(u(sp_1)).rounded_full().bg(colour)).child(label(word, Role::META, t.text2));
    let legend = div().flex().items_center().gap(u(16.)).child(swatch("Direct", t.ok)).child(swatch("Relay", t.text2)).child(swatch("Offline", t.text3));
    let centre = (width / 2., MAP_H / 2.);
    let controls = div()
        .flex()
        .items_center()
        .gap(u(4.))
        .child(div().debug_selector(|| "devices-map-out".into()).child(Button::icon_only("devices-map-out", "minus").on_click(move |_, _, cx| change(|v| zoom(v, 1. / ZOOM_STEP, centre), cx))))
        .child(div().debug_selector(|| "devices-map-in".into()).child(Button::icon_only("devices-map-in", "plus").on_click(move |_, _, cx| change(|v| zoom(v, ZOOM_STEP, centre), cx))))
        .child(div().debug_selector(|| "devices-map-fit".into()).child(Button::setting("devices-map-fit", "Fit", ButtonKind::Secondary).on_click(|_, _, cx| {
            state(cx).view = None;
            cx.refresh_windows();
        })));
    let bar = |d: Div| d.flex_none().w_full().px(u(sp_6)).flex().items_center();
    div()
        .debug_selector(|| "devices-map".into())
        .w_full()
        .flex()
        .flex_col()
        .rounded(u(nova_kit::units::radius::CARD))
        .border(hair(1.))
        .border_color(t.hairline)
        .overflow_hidden()
        .child(bar(div()).h(u(SEARCH_H)).child(div().w(u(260.)).child(search_input(SEARCH, SEARCH_HINT, cx))))
        .child(region)
        .child(bar(div()).h(u(FOOT_H)).justify_between().child(legend).child(controls))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clears(a: &Rect, o: &Rect) -> bool {
        a.x + a.w <= o.x || o.x + o.w <= a.x || a.y + a.h <= o.y || o.y + o.h <= a.y
    }

    fn node(name: &str, this: bool, line: Line) -> Node {
        Node { id: name.into(), name: name.to_string().into(), kind: "laptop", this, line, dot: None, sub: String::new(), reads: None }
    }

    #[test]
    fn a_line_says_how_the_computer_is_reached() {
        assert_eq!(line_of(true, Some("direct"), true), Line::Direct);
        assert_eq!(line_of(true, None, true), Line::Direct);
        assert_eq!(line_of(true, Some("relay"), true), Line::Relay);
        assert_eq!(line_of(false, Some("relay"), true), Line::Offline);
        assert_eq!(line_of(true, Some("direct"), false), Line::Off, "switched off wins over online");
        assert_eq!([Line::Direct, Line::Relay, Line::Offline, Line::Off].map(Line::word), ["Direct", "Relay", "Offline", "Off"]);
    }

    #[test]
    fn the_arrow_names_what_the_peer_reads() {
        assert_eq!(reads_word(Some(true), Some(true)), Some("Reads sessions and brain"));
        assert_eq!(reads_word(Some(true), Some(false)), Some("Reads sessions"));
        assert_eq!(reads_word(None, Some(true)), Some("Reads brain"));
        assert_eq!(reads_word(Some(false), None), None, "a deny draws no arrow");
    }

    #[test]
    fn no_two_computers_overlap_at_any_zoom() {
        for n in [1, 2, 6, 12] {
            let l = layout(n);
            assert_eq!(l.boxes.len(), n);
            for s in [ZOOM_MIN, 1., FIT_MAX, ZOOM_MAX] {
                let v = View { scale: s, pan: (0., 0.) };
                let drawn: Vec<Rect> = l.boxes.iter().map(|b| {
                    let (x, y) = place(b, v);
                    Rect { x, y, ..*b }
                }).collect();
                for (i, a) in drawn.iter().enumerate() {
                    for b in &drawn[i + 1..] {
                        assert!(clears(a, b), "{n} computers at {s}: {a:?} and {b:?} overlap");
                    }
                }
            }
        }
    }

    #[test]
    fn this_computer_stands_left_of_the_column_and_centred_on_it() {
        let l = layout(4);
        let this = l.boxes[0];
        assert!(l.boxes[1..].iter().all(|b| b.x >= this.x + this.w), "{l:?}");
        assert!(((this.y + this.h / 2.) - l.h / 2.).abs() < 0.01, "centred: {l:?}");
    }

    #[test]
    fn search_keeps_the_names_that_match_and_no_words_keep_all() {
        let nodes = [node("This Mac", true, Line::Direct), node("Mac mini", false, Line::Direct), node("Studio", false, Line::Offline)];
        assert_eq!(search(&nodes, "stu"), [2], "stu is Studio only");
        assert_eq!(search(&nodes, "STU"), [2], "whatever the case");
        assert_eq!(search(&nodes, ""), [0, 1, 2]);
        assert_eq!(search(&nodes, "mac"), [0, 1]);
    }

    #[test]
    fn zoom_clamps_and_keeps_the_point_under_the_anchor() {
        let v = View { scale: 1., pan: (40., 30.) };
        let anchor = (200., 100.);
        let under = |v: View| ((anchor.0 - v.pan.0) / v.scale, (anchor.1 - v.pan.1) / v.scale);
        let z = zoom(v, 1.2, anchor);
        assert!((z.scale - 1.2).abs() < 1e-5);
        let (a, b) = (under(v), under(z));
        assert!((a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3, "{a:?} {b:?}");
        assert_eq!(zoom(v, 100., anchor).scale, ZOOM_MAX);
        assert_eq!(zoom(v, 0.01, anchor).scale, ZOOM_MIN);
    }

    #[test]
    fn fit_shows_the_whole_circle_inside_the_region() {
        for n in [1, 2, 4] {
            let l = layout(n);
            let (vw, vh) = (736., MAP_H);
            let v = fit(&l, vw, vh);
            assert!(v.scale <= FIT_MAX && v.scale >= ZOOM_MIN, "{v:?}");
            for b in &l.boxes {
                let (x, y) = place(b, v);
                assert!(x >= 0. && y >= 0. && x + b.w <= vw && y + b.h <= vh, "{n}: {b:?} at ({x}, {y}) in {vw}x{vh}");
            }
        }
        // Too many for the region: the smallest zoom, centred, and the rest is a drag away.
        let v = fit(&layout(12), 736., MAP_H);
        assert_eq!(v.scale, ZOOM_MIN);
    }

    /// [`MAP_MIN_W`] is the narrowest column whose region holds the star with [`FIT_PAD`] clear each side and
    /// [`LINE_ROOM`] between this computer and the column; a region one unit narrower loses that room. (A circle too
    /// tall for the region is fitted by its height, smaller, and the rest is a drag away.)
    #[test]
    fn the_narrowest_map_column_still_holds_the_star_and_its_pills() {
        let across = |l: &Layout, vw: f32| {
            let v = fit(l, vw, MAP_H);
            l.boxes.iter().all(|b| place(b, v).0 >= FIT_PAD && place(b, v).0 + b.w <= vw - FIT_PAD)
        };
        let room = |l: &Layout, vw: f32| {
            let v = fit(l, vw, MAP_H);
            place(&l.boxes[1], v).0 - place(&l.boxes[0], v).0 - l.boxes[0].w
        };
        let vw = MAP_MIN_W - FRAME;
        for n in [2, 4, 12] {
            assert!(across(&layout(n), vw), "{n} computers across a {vw} region");
        }
        for n in [2, 4] {
            assert!(room(&layout(n), vw) >= LINE_ROOM - 0.01, "{n}: {} for the pills", room(&layout(n), vw));
        }
        assert!(room(&layout(2), vw - 1.) < LINE_ROOM, "one narrower and the room is gone");
        const { assert!(MAP_MIN_W <= 679., "a 1280 window's 679 column keeps the map") };
    }

    #[test]
    fn the_pill_sits_on_the_curve() {
        let e = edge((0., 0.), (200., 100.));
        let (x, y) = mid(&e);
        assert!((x - 100.).abs() < 1e-3 && (y - 50.).abs() < 1e-3, "({x}, {y})");
    }

    /// Separators are " | " (AGENTS rule 6): a planted middle dot is caught, and the summary has none.
    #[test]
    fn the_summary_uses_the_separator_and_never_a_middle_dot() {
        let dot = '\u{00B7}';
        let has_dot = |s: &str| s.contains(dot);
        assert!(has_dot(&format!("Online {dot} Direct")), "the check finds a planted dot");
        let nodes = [node("This Mac", true, Line::Direct), node("Mac mini", false, Line::Relay), node("Studio", false, Line::Offline)];
        let s = summary(&nodes);
        assert_eq!(s, format!("3 computers{SEP}1 online{SEP}1 relayed"));
        assert!(!has_dot(&s));
        assert_eq!(summary(&nodes[..1]), "1 computer");
        for src in [include_str!("where_map.rs"), include_str!("where_add.rs")] {
            assert!(!src.contains(dot), "no middle dot in the map or the Add sheet");
        }
    }
}
