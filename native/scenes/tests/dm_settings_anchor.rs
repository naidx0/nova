//! #687: the Pilot's card in a direct chat hangs from what opens it and stays inside the window, at the default window,
//! at 1000 px wide and at the app's least window (720 x 480, `native/app/src/main.rs`). Contract change (Max's
//! walkthrough, Nov 21 2026: "no second panel repeating Model and Autonomy over Details"): the card is the Pilot's
//! status, opened from its live face, so it hangs from the face (`dm::STATUS_PLACE`: over it, left edges together, or
//! on the other side when the window has no room) and its settings rows and their lists are gone.

use std::time::{Duration, Instant};

use gpui::{div, px, size, Bounds, IntoElement, Pixels, Styled, TestAppContext, VisualTestContext};
use nova_kit::motion;
use nova_kit::overlays::{self, Align, Overlay, Placement, Rect, Side};
use nova_scenes::Nova;
use nova_shell::Chrome;

fn settle(cx: &mut VisualTestContext, t: &mut Instant) {
    for _ in 0..40 {
        *t += Duration::from_millis(50);
        motion::set_virtual_now(Some(*t));
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        if cx.update(|window, cx| window.simulate_next_frame(cx)) == 0 {
            return;
        }
    }
    panic!("the card never came to rest");
}

fn b(cx: &mut VisualTestContext, s: &str) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(Box::leak(s.to_string().into_boxed_str()))
}

/// Scene `id` (107 or 107m: the card open) at `w` x `h`; the live face and the card's surface, in window px.
fn opened<'a>(cx: &'a mut TestAppContext, id: &str, w: f32, h: f32, t: &mut Instant) -> (&'a mut VisualTestContext, Bounds<Pixels>, Bounds<Pixels>) {
    cx.update(nova_kit::theme::init);
    motion::set_virtual_now(Some(*t));
    let s = nova_scenes::find(id).expect("the scene");
    let route = (s.route)();
    let (_nova, cx) = cx.add_window_view(move |_, _| Nova::new(route.clone(), Chrome::Mac));
    cx.simulate_resize(size(px(w), px(h)));
    cx.update(|window, _| window.activate_window());
    settle(cx, t);
    assert!(b(cx, "dm-panel").is_some(), "{w} x {h}: {id} opens the card");
    let face = (0..16).find_map(|ix| b(cx, &format!("dm-thinking-face-{ix}"))).expect("the live face");
    let card = b(cx, "overlay-surface").expect("the card's surface");
    (cx, face, card)
}

/// The card hangs from the face: `STATUS_PLACE.gap` over it (or under it when the window has no room over it), left
/// edges together unless the window's margin holds it in, and inside the window.
fn hangs(face: Bounds<Pixels>, card: Bounds<Pixels>, w: f32, h: f32) -> Result<(), String> {
    let p = nova_scenes::chat::dm::STATUS_PLACE;
    let over = f32::from(face.top() - card.bottom());
    let under = f32::from(card.top() - face.bottom());
    let left = f32::from(card.left() - face.left());
    eprintln!("{w} x {h}: face {face:?}, card {card:?}: {over} px over, {under} px under, left edge {left} px off the face's");
    if (over - p.gap).abs() > 0.5 && (under - p.gap).abs() > 0.5 {
        return Err(format!("{w} x {h}: the card is {over} px over the face and {under} px under it, want {}", p.gap));
    }
    let pinned = (f32::from(card.right()) - (w - p.margin)).abs() <= 0.5 || (f32::from(card.left()) - p.margin).abs() <= 0.5;
    if left.abs() > 0.5 && !pinned {
        return Err(format!("{w} x {h}: the card's left edge is {left} px off the face's"));
    }
    if f32::from(card.left()) < 0. || f32::from(card.top()) < 0. || f32::from(card.right()) > w || f32::from(card.bottom()) > h {
        return Err(format!("{w} x {h}: the card {card:?} runs past the window"));
    }
    Ok(())
}

fn check(cx: &mut TestAppContext, id: &str, w: f32, h: f32) {
    let mut t = Instant::now();
    let (_, face, card) = opened(cx, id, w, h, &mut t);
    if let Err(e) = hangs(face, card, w, h) {
        panic!("{e}");
    }
}

#[gpui::test]
fn the_pilots_card_hangs_from_its_face_at_the_default_window(cx: &mut TestAppContext) {
    check(cx, "107", nova_kit::units::WINDOW_W, nova_kit::units::WINDOW_H);
}

#[gpui::test]
fn the_pilots_card_hangs_from_its_face_at_1000_wide(cx: &mut TestAppContext) {
    check(cx, "107", 1000., nova_kit::units::WINDOW_H);
}

#[gpui::test]
fn the_pilots_card_hangs_from_its_face_at_the_least_window(cx: &mut TestAppContext) {
    check(cx, "107m", 720., 480.);
}

/// Control: a real popover anchored to the window's top left, judged against the live face, fails the check; so do
/// shapes off the face by a margin's width.
#[gpui::test]
fn the_check_fails_a_card_away_from_the_face(cx: &mut TestAppContext) {
    let mut t = Instant::now();
    let (cx, face, card) = opened(cx, "107", nova_kit::units::WINDOW_W, nova_kit::units::WINDOW_H, &mut t);
    let (w, h) = (nova_kit::units::WINDOW_W, nova_kit::units::WINDOW_H);
    assert!(hangs(face, card, w, h).is_ok(), "the real card passes");
    let moved = |dx: f32, dy: f32| Bounds::new(gpui::point(card.left() + px(dx), card.top() + px(dy)), card.size);
    assert!(hangs(face, moved(16., 0.), w, h).is_err(), "16 px right of the face's left edge");
    assert!(hangs(face, moved(0., -16.), w, h).is_err(), "16 px further up");
    cx.update(|window, cx| overlays::close(window, cx));
    assert!(!cx.update(|_, cx| overlays::is_open(nova_scenes::chat::dm::ID, cx)), "the card closed");
    settle(cx, &mut t);
    cx.update(|window, cx| {
        let o = Overlay::popover("planted", Rect::new(0., 0., 0., 0.), Placement::new(Side::Bottom, Align::Start), |_, _| {
            div().w(px(200.)).h(px(140.)).into_any_element()
        });
        overlays::open(o, window, cx);
    });
    settle(cx, &mut t);
    let planted = b(cx, "overlay-surface").expect("the planted popover");
    assert!(hangs(face, planted, w, h).is_err(), "the check passed a popover at the top left {planted:?}");
}
