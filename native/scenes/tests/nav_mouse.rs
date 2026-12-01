//! W8b: the mouse's side buttons (4 and 5) and a sideways two-finger swipe go back and forward through the history,
//! as Cmd+[ and Cmd+] do.

use gpui::{point, px, size, Modifiers, MouseButton, MouseUpEvent, NavigationDirection, ScrollDelta, ScrollEvent, TestAppContext, TouchPhase, VisualTestContext};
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

fn route(nova: &gpui::Entity<Nova>, vcx: &mut VisualTestContext) -> Route {
    vcx.update(|_, cx| nova.read(cx).route.clone())
}

fn go(nova: &gpui::Entity<Nova>, to: Route, vcx: &mut VisualTestContext) {
    vcx.update(|_, cx| {
        nova.update(cx, |v, cx| {
            v.route = to;
            cx.notify();
        })
    });
    frames(vcx);
}

fn open(cx: &mut TestAppContext) -> (gpui::Entity<Nova>, &mut VisualTestContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
    vcx.simulate_resize(size(px(1400.), px(900.)));
    frames(vcx);
    go(&nova, Route::Factory, vcx);
    go(&nova, Route::Automations, vcx);
    (nova, vcx)
}

fn side_button(vcx: &mut VisualTestContext, dir: NavigationDirection) {
    vcx.simulate_event(MouseUpEvent { button: MouseButton::Navigate(dir), position: point(px(700.), px(400.)), modifiers: Modifiers::none(), click_count: 1 });
    frames(vcx);
}

fn swipe(vcx: &mut VisualTestContext, dx: f32) {
    for phase in [TouchPhase::Started, TouchPhase::Moved, TouchPhase::Moved, TouchPhase::Ended] {
        let d = if phase == TouchPhase::Ended { 0. } else { dx / 3. };
        vcx.simulate_event(ScrollEvent { position: point(px(700.), px(400.)), delta: ScrollDelta::Pixels(point(px(d), px(1.))), modifiers: Modifiers::none(), touch_phase: phase, ..Default::default() });
    }
    frames(vcx);
}

#[gpui::test]
fn the_mouse_side_buttons_go_back_and_forward(cx: &mut TestAppContext) {
    let (nova, vcx) = open(cx);
    assert_eq!(route(&nova, vcx), Route::Automations);
    side_button(vcx, NavigationDirection::Back);
    assert_eq!(route(&nova, vcx), Route::Factory, "Back goes one route back");
    side_button(vcx, NavigationDirection::Back);
    assert_eq!(route(&nova, vcx), Route::Home);
    side_button(vcx, NavigationDirection::Forward);
    assert_eq!(route(&nova, vcx), Route::Factory, "Forward goes one route on");
}

#[gpui::test]
fn a_sideways_two_finger_swipe_goes_back_and_forward(cx: &mut TestAppContext) {
    let (nova, vcx) = open(cx);
    swipe(vcx, 150.);
    assert_eq!(route(&nova, vcx), Route::Factory, "fingers moving right: Back, once");
    swipe(vcx, -150.);
    assert_eq!(route(&nova, vcx), Route::Automations, "fingers moving left: Forward");
    swipe(vcx, 20.);
    assert_eq!(route(&nova, vcx), Route::Automations, "a short swipe does nothing");
}
