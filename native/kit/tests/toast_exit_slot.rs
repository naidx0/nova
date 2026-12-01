//! 1031 review: a leaving toast's slot closes from the height it was drawn at, so the stack glides down (spec 4.7).

use std::time::{Duration, Instant};

use gpui::{div, px, size, Context, FocusHandle, InteractiveElement, IntoElement, ParentElement, Render, Styled, TestAppContext, VisualTestContext, Window};
use nova_kit::overlays::toast::HEIGHT;
use nova_kit::overlays::{self, layer, Toast};

struct Root {
    focus: FocusHandle,
}
impl Render for Root {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().track_focus(&self.focus).child(layer(cx))
    }
}

fn frame(cx: &mut VisualTestContext) {
    cx.update(|w, cx| w.draw(cx).clear(cx));
}

/// Shows `t` at rest, starts its exit and returns its height at rest and `ms` into the exit.
fn exit_heights(cx: &mut TestAppContext, t: Toast, ms: u64) -> (f32, f32) {
    cx.update(nova_kit::theme::init);
    let (_root, cx) = cx.add_window_view(|_, cx| Root { focus: cx.focus_handle() });
    cx.simulate_resize(size(px(1000.), px(700.)));
    let t0 = Instant::now();
    nova_kit::motion::set_virtual_now(Some(t0));
    cx.update(|_, cx| overlays::toast(t, cx));
    let rest = t0 + Duration::from_millis(1000);
    nova_kit::motion::set_virtual_now(Some(rest));
    frame(cx);
    frame(cx);
    let before = f32::from(cx.debug_bounds("toast-1").expect("toast").size.height);
    cx.update(|_, cx| overlays::dismiss_toast(1, cx));
    nova_kit::motion::set_virtual_now(Some(rest + Duration::from_millis(ms)));
    frame(cx);
    let mid = f32::from(cx.debug_bounds("toast-1").expect("still leaving").size.height);
    nova_kit::motion::set_virtual_now(None);
    (before, mid)
}

#[gpui::test]
fn a_short_toast_slot_closes_on_its_exit(cx: &mut TestAppContext) {
    let (before, mid) = exit_heights(cx, Toast::done("Saved"), 80);
    assert!((before - HEIGHT).abs() < 1.0, "at rest it is one row: {before}");
    assert!(mid < HEIGHT - 1.0, "mid-exit the slot is closing: {mid}");
}

#[gpui::test]
fn a_wrapped_toast_slot_closes_from_its_own_height(cx: &mut TestAppContext) {
    let long = "No provider is connected. Connect one in Settings to start a turn in this thread, or invite a person instead";
    let (before, mid) = exit_heights(cx, Toast::error(long).action("Connect", None, |_, _| {}), 60);
    assert!(before > HEIGHT + 20.0, "it wraps: {before}");
    assert!(mid > HEIGHT && mid < before - 1.0, "mid-exit it shrinks from {before}, no jump to one row: {mid}");
}
