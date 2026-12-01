//! T7 (owner, build 13: "scrolling is super jagged all across the app"): a mouse wheel notch glides on every page the
//! way it does in the chat (a_wheel_notch_scrolls_smoothly_then_rests): part of the notch on the first frame, the
//! whole notch after the ease, then nothing moves.

use std::time::{Duration, Instant};

use gpui::{
    point, px, size, Modifiers, ScrollDelta, ScrollEvent, TestAppContext, TouchPhase,
    VisualTestContext,
};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn frame(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn at(t0: Instant, ms: u64) {
    nova_kit::motion::set_virtual_now(Some(t0 + Duration::from_millis(ms)));
}

fn notch_glides(
    route: Route,
    high: f32,
    area: &'static str,
    content: &'static str,
    cx: &mut TestAppContext,
) {
    cx.update(nova_kit::theme::init);
    let (_nova, cx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    // Short, so the page runs past the window and has room to scroll.
    cx.simulate_resize(size(px(1280.), px(high)));
    cx.run_until_parked();
    let t0 = Instant::now();
    at(t0, 0);
    frame(cx);
    frame(cx);
    let top = |cx: &mut VisualTestContext| {
        f32::from(cx.debug_bounds(content).expect("the page's content").top())
    };
    let start = top(cx);
    let over = cx.debug_bounds(area).expect("the scroll area").center();
    // One notch down the page (three lines).
    cx.simulate_event(ScrollEvent {
        position: over,
        delta: ScrollDelta::Lines(point(0., -3.)),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
        source: Default::default(),
    });
    frame(cx);
    assert!(
        (top(cx) - start).abs() < 0.5,
        "the notch does not jump the page in the frame it arrives: {}",
        top(cx) - start
    );
    at(t0, 35);
    frame(cx);
    frame(cx);
    let part = start - top(cx);
    assert!(
        part > 1.0 && part < 59.0,
        "a frame moves part of the 60 px notch, not all of it: {part}"
    );
    at(t0, 300);
    frame(cx);
    frame(cx);
    let all = start - top(cx);
    assert!(
        (all - 60.0).abs() < 0.5,
        "it lands a whole notch down: {all}"
    );
    assert!(
        cx.update(|_, cx| !nova_kit::scroll::gliding(cx)),
        "and rests, asking for no more frames"
    );
    frame(cx);
    assert!((start - top(cx) - 60.0).abs() < 0.5, "nothing moves after");
    nova_kit::motion::set_virtual_now(None);
}

#[gpui::test]
fn a_wheel_notch_glides_on_the_settings_page(cx: &mut TestAppContext) {
    notch_glides(
        Route::Settings,
        420.,
        "settings-scroll",
        "settings-column",
        cx,
    );
}

#[gpui::test]
fn a_wheel_notch_glides_on_the_factory_board(cx: &mut TestAppContext) {
    notch_glides(Route::Factory, 240., "factory-board", "factory-lanes", cx);
}
