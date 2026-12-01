//! #507: the Pilot's card's lines. Every row sits on the 4 px grid with its state glyph centred, and the card draws no
//! border on a row. Contract change (Max's walkthrough, Nov 21 2026: no second panel repeating Model and
//! Autonomy over Details): the card is the Pilot's status (its head and the run's newest steps), so its settings cards
//! and their dividers are gone; the grid holds for what it shows.

use std::time::{Duration, Instant};

use gpui::{px, size, Bounds, Pixels, TestAppContext, VisualTestContext};
use nova_kit::motion;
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

/// 107: the card open from the Pilot's live face, the run's newest steps under its head.
fn card(cx: &mut TestAppContext) -> &mut VisualTestContext {
    cx.update(nova_kit::theme::init);
    let mut t = Instant::now();
    motion::set_virtual_now(Some(t));
    let s = nova_scenes::find("107").expect("107");
    let route = (s.route)();
    let (_nova, cx) = cx.add_window_view(move |_, _| Nova::new(route.clone(), Chrome::Mac));
    cx.simulate_resize(size(px(s.width), px(s.height)));
    cx.update(|window, _| window.activate_window());
    settle(cx, &mut t);
    assert!(cx.debug_bounds("dm-panel").is_some(), "107 opens the card");
    cx
}

fn at(cx: &mut VisualTestContext, sel: &str) -> Bounds<Pixels> {
    let name: &'static str = Box::leak(sel.to_string().into_boxed_str());
    cx.debug_bounds(name).unwrap_or_else(|| panic!("{sel} is drawn"))
}

fn on_grid(v: Pixels, what: &str) {
    let v = f32::from(v);
    assert!((v / 4.0 - (v / 4.0).round()).abs() < 0.01, "{what}: {v} is off the 4 px grid");
}

#[gpui::test]
fn every_row_sits_on_the_4px_grid(cx: &mut TestAppContext) {
    let cx = card(cx);
    let top = at(cx, "dm-panel").top();
    let mut rows = vec!["dm-panel-head".to_string(), "dm-now-head".to_string()];
    rows.extend((0..nova_scenes::chat::dm::NOW_STEPS).map(|i| format!("dm-now-step-{i}")));
    for row in &rows {
        let r = at(cx, row);
        on_grid(r.top() - top, &format!("{row} top"));
        on_grid(r.size.height, &format!("{row} height"));
    }
}

/// A border on a row or a section shifts its contents and cannot span past its padding.
#[test]
fn no_card_line_is_a_border_on_a_row() {
    let src = include_str!("../src/chat/dm.rs");
    let from = src.find("fn now_card(").expect("now_card");
    let to = src.find("#[cfg(test)]").expect("tests");
    for bad in ["border_b(", "border_t(", ".h(nova_kit::units::hair("] {
        assert!(!src[from..to].contains(bad), "{bad} in the card");
    }
}
