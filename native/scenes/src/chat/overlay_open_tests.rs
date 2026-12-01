//! Walk r6 (Nov 30): a hover card, tooltip or reaction picker the thread had open as a modal overlay opened still
//! drew over it. Opening one (the search palette here) closes the thread's own popovers first, each fading out on its
//! close curve from where it stood, and nothing the thread draws shows over the overlay.
#![cfg(test)]
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{div, px, size, AppContext as _, Bounds, Context, Entity, IntoElement, ParentElement, Pixels, Render, Styled, TestAppContext, VisualTestContext, Window};
use nova_kit::motion;

use super::view::ThreadView;
use crate::pages::foundations::{palette, Actions};

struct Root(Entity<ThreadView>);
impl Render for Root {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().relative().child(self.0.clone()).child(nova_kit::overlays::layer(cx))
    }
}

fn frame(cx: &mut VisualTestContext) {
    cx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    });
}

fn at(t0: Instant, ms: u64) {
    motion::set_virtual_now(Some(t0 + Duration::from_millis(ms)));
}

/// The strongest fill drawn exactly on `b`: a surface's own quad, as painted (its opacity is in the colour).
fn fill_at(cx: &mut VisualTestContext, b: Bounds<Pixels>) -> Option<f32> {
    let (s, quads) = cx.update(|w, _| (w.scale_factor(), w.painted_quads()));
    quads
        .iter()
        .filter(|q| (q.bounds.origin.x.0 - f32::from(b.left()) * s).abs() < 1.0 && (q.bounds.origin.y.0 - f32::from(b.top()) * s).abs() < 1.0)
        .filter(|q| (q.bounds.size.width.0 - f32::from(b.size.width) * s).abs() < 1.0)
        .filter_map(|q| q.background.as_solid())
        .map(|c| c.a)
        .fold(None, |m: Option<f32>, a| Some(m.map_or(a, |m| m.max(a))))
}

/// Every quad painted over the sheet's own fill where it covers the sheet that is not inside the sheet: something
/// the page drew over the overlay.
fn over_the_sheet(cx: &mut VisualTestContext, sheet: Bounds<Pixels>) -> Vec<Bounds<f32>> {
    let (s, quads) = cx.update(|w, _| (w.scale_factor(), w.painted_quads()));
    let r = |x: Pixels| f32::from(x) * s;
    let (l, t, rt, b) = (r(sheet.left()), r(sheet.top()), r(sheet.right()), r(sheet.bottom()));
    let own = quads
        .iter()
        .filter(|q| (q.bounds.origin.x.0 - l).abs() < 1.0 && (q.bounds.origin.y.0 - t).abs() < 1.0 && (q.bounds.size.width.0 - (rt - l)).abs() < 1.0)
        .map(|q| q.order)
        .max()
        .expect("the sheet's own fill is painted");
    quads
        .iter()
        .filter(|q| q.order > own)
        .map(|q| Bounds { origin: gpui::point(q.bounds.origin.x.0, q.bounds.origin.y.0), size: gpui::size(q.bounds.size.width.0, q.bounds.size.height.0) })
        .filter(|q| q.origin.x < rt && q.origin.x + q.size.width > l && q.origin.y < b && q.origin.y + q.size.height > t)
        .filter(|q| q.origin.x < l - 0.5 || q.origin.x + q.size.width > rt + 0.5 || q.origin.y < t - 0.5 || q.origin.y + q.size.height > b + 0.5)
        .collect()
}

/// Opens the thread's popover `sel` with `open`, then search: the popover is closing (`still_open` reads false, its fill
/// fading where it stood, not snapped), it is drawn under the palette, nothing the thread draws covers the palette, and
/// once its fade is done it is gone.
fn closes_under_search(cx: &mut TestAppContext, sel: &'static str, open: impl FnOnce(&mut ThreadView), still_open: impl Fn(&ThreadView) -> bool) {
    cx.update(nova_kit::init);
    let model = super::data::ChatSource::thread(&super::data::Fixtures, "site-launch");
    let (root, cx) = cx.add_window_view(|_, cx| Root(cx.new(|cx| ThreadView::new(model, cx))));
    cx.simulate_resize(size(px(1200.), px(800.)));
    let view = root.read_with(cx, |r, _| r.0.clone());
    // The test owns its specimen: no goal bar, so the first posts and the doc chip are in sight.
    view.update(cx, |v, _| {
        v.model.goal = None;
        open(v);
    });
    let t0 = Instant::now();
    at(t0, 0);
    for _ in 0..8 {
        frame(cx);
        if cx.debug_bounds(sel).is_some() {
            break;
        }
    }
    let Some(card) = cx.debug_bounds(sel) else {
        let drawn: Vec<String> = cx.debug_selectors().into_iter().map(|(n, _)| n).filter(|n| n.starts_with("msg-row") || n.starts_with("react") || n.starts_with("bubble")).collect();
        panic!("the control: {sel} opens; drawn: {drawn:?}");
    };
    let rest = fill_at(cx, card).expect("the control: its fill is read where it is drawn");
    cx.run_until_parked();

    let actions = Actions { mac: true, run: Rc::new(|_, _, _| {}) };
    cx.update(|w, cx| palette::open(palette::Mode::Search, "", &actions, w, cx));
    cx.run_until_parked();
    frame(cx);
    at(t0, 40);
    frame(cx);
    assert!(!view.read_with(cx, |v, _| still_open(v)), "{sel} is closed as search opens");
    let fading = cx.debug_bounds(sel).unwrap_or_else(|| panic!("40 ms in, {sel} is still there, fading: no snap"));
    let a = fill_at(cx, fading).expect("its fill draws");
    assert!(a < rest - 0.02 && a > 0.0, "40 ms in, {sel} is part way out: {a} of {rest}");
    assert_eq!(fading, card, "it fades where it stood");
    let sheet = cx.debug_bounds("overlay-sheet").expect("the palette draws");
    let order: Vec<String> = cx.debug_selectors().into_iter().map(|(n, _)| n).collect();
    let pos = |n: &str| order.iter().position(|s| s == n);
    assert!(pos(sel) < pos("overlay-sheet"), "the closing {sel} is drawn under the palette: {:?}", (pos(sel), pos("overlay-sheet")));
    let over = over_the_sheet(cx, sheet);
    assert!(over.is_empty(), "nothing the thread draws is over the palette {sheet:?}: {over:?}");

    at(t0, 400);
    frame(cx);
    frame(cx);
    assert!(cx.debug_bounds(sel).is_none(), "once its fade is done {sel} is gone");
    assert!(cx.debug_bounds("overlay-sheet").is_some(), "and the palette stays");
    motion::set_virtual_now(None);
}

/// A doc's hover card open as search opens.
#[gpui::test]
fn opening_search_closes_an_open_hover_card_under_it(cx: &mut TestAppContext) {
    closes_under_search(cx, "doc-peek", |v| v.hover_at = Some((0, 0)), |v| v.hover_at.is_some() || v.hover_pop || v.peek_at.is_some() || v.last_at.is_some());
}

/// A reaction picker open as search opens.
#[gpui::test]
fn opening_search_closes_an_open_reaction_picker_under_it(cx: &mut TestAppContext) {
    // The row is held hovered, as a pointer on it would (its add button is what the picker hangs from).
    closes_under_search(
        cx,
        "react-picker-4",
        |v| {
            v.forced.react_hover = Some(4);
            v.reacting = Some(4);
        },
        |v| v.reacting.is_some(),
    );
}
