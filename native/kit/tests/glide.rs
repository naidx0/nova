//! Every Segmented glides its selected fill, over unequal widths too (walkthrough T9).

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{div, Context, IntoElement, Modifiers, ParentElement, Render, Styled, TestAppContext, Window};
use nova_kit::controls::Segmented;
use nova_kit::motion::set_virtual_now;

struct Host {
    at: Rc<Cell<usize>>,
    card: bool,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let at = self.at.clone();
        let seg = Segmented::view("plain", ["A", "A much longer label", "Mid"], at.get()).on_change(move |i, w, _| {
            at.set(i);
            w.refresh();
        });
        #[allow(deprecated)]
        let seg = if self.card { seg.in_card() } else { seg };
        div().flex().flex_col().items_start().child(seg)
    }
}

fn left(cx: &mut gpui::VisualTestContext, name: &'static str) -> f32 {
    f32::from(cx.debug_bounds(name).unwrap_or_else(|| panic!("{name} not drawn")).origin.x)
}

#[gpui::test]
fn a_default_segmented_glides_its_fill_between_unequal_segments(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let at = Rc::new(Cell::new(0));
    let a = at.clone();
    let t0 = Instant::now();
    set_virtual_now(Some(t0));
    let (_, cx) = cx.add_window_view(move |_, _| Host { at: a, card: false });
    cx.run_until_parked();
    let (first, long) = (left(cx, "plain-seg0"), left(cx, "plain-seg1"));
    assert!(long > first, "the segments are laid side by side");
    assert!((left(cx, "plain-glide") - (first)).abs() < 0.6, "the fill rests on the first segment");
    let w0 = f32::from(cx.debug_bounds("plain-glide").unwrap().size.width);
    let to = cx.debug_bounds("plain-seg1").unwrap().center();
    cx.simulate_click(to, Modifiers::none());
    cx.run_until_parked();
    set_virtual_now(Some(t0 + Duration::from_millis(60)));
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
    // Contract change (walk r3, the fill morphs like the sidebar's selection): its centre travels while its old width
    // is held, so mid-move its left edge can pass the picked segment's; the centre is what lies between the two.
    let centre = |cx: &mut gpui::VisualTestContext, name: &'static str| f32::from(cx.debug_bounds(name).unwrap().center().x);
    let (c0, c1, mid) = (centre(cx, "plain-seg0"), centre(cx, "plain-seg1"), centre(cx, "plain-glide"));
    assert!(mid > c0 + 0.5 && mid < c1 - 0.5, "part way between the segments at 60 ms: {c0} < {mid} < {c1}");
    let w_mid = f32::from(cx.debug_bounds("plain-glide").unwrap().size.width);
    let w1 = f32::from(cx.debug_bounds("plain-seg1").unwrap().size.width);
    assert!(w_mid > w0 && w_mid < w1, "and it grows to the longer segment: {w0} < {w_mid} < {w1}");
    set_virtual_now(Some(t0 + Duration::from_millis(400)));
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
    assert!((left(cx, "plain-glide") - long).abs() < 0.6, "it rests on the picked segment");
    set_virtual_now(None);
}

/// Walk r3 (owner, Nov 28: the sidebar's morph on every selection): the fill keeps the segment it leaves for the first
/// part of the move (its width held while its centre travels), then resolves into the picked one as it lands.
#[gpui::test]
fn the_segmented_fill_morphs_holding_its_width_then_landing_in_the_new(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let at = Rc::new(Cell::new(0));
    let a = at.clone();
    let t0 = Instant::now();
    set_virtual_now(Some(t0));
    let (_, cx) = cx.add_window_view(move |_, _| Host { at: a, card: false });
    cx.run_until_parked();
    let b0 = cx.debug_bounds("plain-glide").unwrap();
    let to = cx.debug_bounds("plain-seg1").unwrap();
    cx.simulate_click(to.center(), Modifiers::none());
    cx.run_until_parked();
    set_virtual_now(Some(t0 + nova_kit::motion::ease::SELECT.dur.mul_f32(0.4)));
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
    let b = cx.debug_bounds("plain-glide").unwrap();
    let (w0, w) = (f32::from(b0.size.width), f32::from(b.size.width));
    assert!((w - w0).abs() < 0.5, "early in the move it holds the old segment's width: {w0} vs {w}");
    assert!(f32::from(b.center().x - b0.center().x) > 1.0, "while its centre travels: {b0:?} -> {b:?}");
    set_virtual_now(Some(t0 + Duration::from_millis(400)));
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
    let end = cx.debug_bounds("plain-glide").unwrap();
    assert!((f32::from(end.size.width) - f32::from(to.size.width)).abs() < 0.6, "it lands in the picked segment's size: {end:?} vs {to:?}");
    set_virtual_now(None);
}

/// Walk r4 (f1 shot app-02): a covered window draws no frames, so the frame that first shows a new pick may be the only
/// one; its fill lands on the pick instead of drawing the first frame of a glide on the old segment.
#[gpui::test]
fn a_covered_windows_fill_lands_on_the_pick(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let at = Rc::new(Cell::new(0));
    let a = at.clone();
    set_virtual_now(Some(Instant::now()));
    let (_, cx) = cx.add_window_view(move |_, _| Host { at: a, card: false });
    cx.run_until_parked();
    cx.simulate_visibility_change(gpui::WindowVisibility::Hidden);
    cx.run_until_parked();
    let to = cx.debug_bounds("plain-seg1").unwrap();
    cx.simulate_click(to.center(), Modifiers::none());
    cx.run_until_parked();
    cx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    });
    assert!((left(cx, "plain-glide") - f32::from(to.origin.x)).abs() < 0.6, "the fill is on the picked segment");
    set_virtual_now(None);
}

/// At rest the fill is its segment's own box, whichever is picked. It sat half a pixel left of it: the track's inset
/// over the thumb's height was used across too, where the segments start at the track's padding, so the thumb hung off
/// its word's centre (and at the narrowest window, Large text, the sweep met the two as crossing leaves).
#[gpui::test]
fn at_rest_the_fill_is_its_segments_own_box(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    for (at, seg) in ["plain-seg0", "plain-seg1", "plain-seg2"].into_iter().enumerate() {
        let (_, cx) = cx.add_window_view(move |_, _| Host { at: Rc::new(Cell::new(at)), card: false });
        cx.run_until_parked();
        let (fill, box_) = (cx.debug_bounds("plain-glide").expect("the fill"), cx.debug_bounds(seg).expect("the segment"));
        let off = [fill.left() - box_.left(), fill.top() - box_.top(), fill.right() - box_.right(), fill.bottom() - box_.bottom()];
        assert!(off.iter().all(|d| f32::from(*d).abs() < 0.01), "picked {at}: the fill {fill:?} is the segment {box_:?}");
    }
}

#[gpui::test]
fn the_card_segmented_has_a_glide_fill_too(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (_, cx) = cx.add_window_view(move |_, _| Host { at: Rc::new(Cell::new(1)), card: true });
    cx.run_until_parked();
    assert!(cx.debug_bounds("plain-glide").is_some(), "in_card draws the sliding fill");
}

/// Walk r4 (owner, Nov 28, shot 05: "Coding thread | Chat channel ... once again square"): the track and the thumb
/// are pills, each rounded by half its own height.
#[gpui::test]
fn the_segmented_track_and_thumb_are_pills(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (_, cx) = cx.add_window_view(move |_, _| Host { at: Rc::new(Cell::new(0)), card: false });
    cx.run_until_parked();
    let thumb_h = f32::from(cx.debug_bounds("plain-glide").unwrap().size.height);
    let seg = cx.debug_bounds("plain-seg0").unwrap();
    let track_h = f32::from(seg.size.height) + 2.0 * 1.5;
    let (track, thumb) = nova_kit::controls::segmented_corners();
    assert_eq!(thumb, thumb_h / 2.0, "the thumb is a pill ({thumb_h} tall)");
    assert_eq!(track, track_h / 2.0, "the track is a pill ({track_h} tall)");
    // Contract change (walk r6 audit gap 11, "one choice, three looks"): the tint pill tabs are gone; a view switch is
    // the track, so there is no second pair of corners to check (tests/segments.rs draws every switch as the track).
}

/// The segmented look is drawn by one component: no scene paints the track or selected-fill tokens by hand,
/// so every Segmented in the scenes is the gliding kind.
#[test]
fn no_scene_paints_a_segmented_by_hand() {
    fn walk(dir: &std::path::Path, hits: &mut Vec<String>, sites: &mut usize) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, hits, sites);
            } else if p.extension().is_some_and(|x| x == "rs") {
                let src = std::fs::read_to_string(&p).unwrap();
                *sites += src.matches("Segmented::").count();
                // A test that reads the painted quads names the tokens without painting with them.
                let painted = src.split("#[cfg(test)]").next().unwrap_or(&src);
                if painted.contains("segmented_track") || painted.contains("segment_selected") {
                    hits.push(p.display().to_string());
                }
            }
        }
    }
    let scenes = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../scenes/src");
    let (mut hits, mut sites) = (Vec::new(), 0);
    walk(&scenes, &mut hits, &mut sites);
    assert!(sites >= 20, "the scan reads the scenes: {sites} Segmented sites");
    assert!(hits.is_empty(), "hand-painted segmented controls: {hits:?}");
}
