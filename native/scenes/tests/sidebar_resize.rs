//! W8: the sidebar's right edge is a strip the person drags (220 to 420, a double-click puts it back to 267).

use gpui::{point, px, size, Modifiers, MouseButton, MouseDownEvent, TestAppContext, VisualTestContext};
use nova_kit::units::{sidebar_w, SIDEBAR_MAX_W, SIDEBAR_MIN_W, SIDEBAR_W};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn frames(vcx: &mut VisualTestContext) {
    for _ in 0..3 {
        vcx.run_until_parked();
        vcx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
    }
    vcx.run_until_parked();
}

fn drag_to(vcx: &mut VisualTestContext, from: f32, to: f32) {
    let y = px(400.);
    vcx.simulate_mouse_move(point(px(from), y), None, Modifiers::none());
    vcx.simulate_mouse_down(point(px(from), y), MouseButton::Left, Modifiers::none());
    vcx.simulate_mouse_move(point(px(to), y), Some(MouseButton::Left), Modifiers::none());
    vcx.simulate_mouse_up(point(px(to), y), MouseButton::Left, Modifiers::none());
    frames(vcx);
}

#[gpui::test]
fn dragging_the_sidebar_edge_resizes_within_the_clamp_and_a_double_click_resets(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
    vcx.simulate_resize(size(px(1400.), px(900.)));
    frames(vcx);
    assert_eq!(sidebar_w(), SIDEBAR_W, "at rest the sidebar is its default width");
    let strip = vcx.debug_bounds("sb-resize").expect("the resize strip is drawn");
    let edge = f32::from(strip.center().x);
    assert!((edge - (SIDEBAR_W + 1.)).abs() <= 1., "the strip straddles the sidebar's hairline: {edge}");
    // Drag and move, M1: the edge says it moves. At rest it is the hairline; pointed at, the kit's line shows.
    assert!(vcx.debug_bounds("sb-resize-line").is_none(), "at rest: no line");
    vcx.simulate_mouse_move(point(strip.center().x, px(400.)), None, Modifiers::none());
    frames(vcx);
    assert!(vcx.debug_bounds("sb-resize-line").is_some(), "pointed at: the line");

    drag_to(vcx, edge, 340.);
    assert_eq!(sidebar_w(), 339., "the edge follows the pointer (less the 1 px hairline)");
    let nav = vcx.debug_bounds("sb-head").expect("the head is drawn");
    assert!(f32::from(nav.size.width) >= 339., "the sidebar is drawn at the new width: {nav:?}");

    let strip = vcx.debug_bounds("sb-resize").expect("the strip moved with the edge");
    drag_to(vcx, f32::from(strip.center().x), 900.);
    assert_eq!(sidebar_w(), SIDEBAR_MAX_W, "clamped at the widest");
    let strip = vcx.debug_bounds("sb-resize").unwrap();
    drag_to(vcx, f32::from(strip.center().x), 20.);
    assert_eq!(sidebar_w(), SIDEBAR_MIN_W, "clamped at the narrowest");

    let strip = vcx.debug_bounds("sb-resize").unwrap();
    let at = point(strip.center().x, px(400.));
    vcx.simulate_mouse_move(at, None, Modifiers::none());
    vcx.simulate_event(MouseDownEvent { button: MouseButton::Left, position: at, modifiers: Modifiers::none(), click_count: 2, first_mouse: false });
    frames(vcx);
    assert_eq!(sidebar_w(), SIDEBAR_W, "a double-click on the edge resets it");
}
