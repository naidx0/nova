//! Dragging a file pane's divider is fluid and locks at 33, 40, 50, 66 and 75% of the
//! screen: the divider between a coding thread's chat and its pane follows the pointer, locks onto those shares of the
//! page within a few px, stays where it is let go, and a double-click puts it back.

use gpui::{point, px, size, Modifiers, MouseButton, MouseDownEvent, TestAppContext, VisualTestContext};
use nova_kit::units::sidebar_w;
use nova_scenes::pages::surfaces::{pane_rest, SNAP_PULL};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

const WIN_W: f32 = 1400.;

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

/// The chat column at rest beside the pane. Contract change (the pane usually takes up about
/// 60 of the page): it is what the pane's first-open 40% leaves, where it was the chat's fixed 429.
fn rest_w() -> f32 {
    let page_w = WIN_W - (sidebar_w() + 1.);
    page_w - pane_rest(page_w)
}

fn chat_w(vcx: &mut VisualTestContext) -> f32 {
    f32::from(vcx.debug_bounds("pane-chat").expect("the chat column beside the pane").size.width)
}

#[gpui::test]
fn the_pane_divider_follows_the_pointer_locks_onto_its_shares_and_stays_where_let_go(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::Thread("site-launch".into(), "signup-form".into()), Chrome::Mac));
    vcx.simulate_resize(size(px(WIN_W), px(900.)));
    frames(vcx);
    let left = sidebar_w() + 1.;
    let page_w = WIN_W - left;
    let x = |share: f32| left + share * page_w;
    let near = |a: f32, b: f32| (a - b).abs() <= 1.0;
    assert!(near(chat_w(vcx), rest_w()), "at rest the chat is what the pane leaves: {}", chat_w(vcx));
    let divider = vcx.debug_bounds("pane-divider").expect("the divider is drawn");
    assert!(near(f32::from(divider.center().x), left + rest_w()), "on the pane's hairline: {divider:?}");

    let y = px(400.);
    let from = divider.center().x;
    // Drag and move, M1: the divider says it moves. At rest it is the hairline; pointed at, the line shows.
    assert!(vcx.debug_bounds("pane-divider-line").is_none(), "at rest: no line");
    vcx.simulate_mouse_move(point(from, y), None, Modifiers::none());
    frames(vcx);
    assert!(vcx.debug_bounds("pane-divider-line").is_some(), "pointed at: the line");
    vcx.simulate_mouse_down(point(from, y), MouseButton::Left, Modifiers::none());
    // Within the pull of 50%: it locks there while held.
    vcx.simulate_mouse_move(point(px(x(0.5) + SNAP_PULL - 4.), y), Some(MouseButton::Left), Modifiers::none());
    frames(vcx);
    assert!(near(chat_w(vcx), 0.5 * page_w), "locked on half: {}", chat_w(vcx));
    // Away from every share: it follows the pointer.
    vcx.simulate_mouse_move(point(px(x(0.45)), y), Some(MouseButton::Left), Modifiers::none());
    frames(vcx);
    assert!(near(chat_w(vcx), 0.45 * page_w), "under the pointer: {}", chat_w(vcx));
    assert!(vcx.debug_bounds("pane-divider-line").is_some(), "held: the line stays with the divider");
    // Contract change (the pane "can scale but it's stuck to that size"): let go at 43%, it stays at 43%; it no longer
    // jumps to the nearest share. Shares still lock within the pull while held (above).
    vcx.simulate_mouse_move(point(px(x(0.43)), y), Some(MouseButton::Left), Modifiers::none());
    frames(vcx);
    let mut t = std::time::Instant::now();
    nova_kit::motion::set_virtual_now(Some(t));
    vcx.simulate_mouse_up(point(px(x(0.43)), y), MouseButton::Left, Modifiers::none());
    frames(vcx);
    t += std::time::Duration::from_millis(300);
    nova_kit::motion::set_virtual_now(Some(t));
    frames(vcx);
    assert!(near(chat_w(vcx), 0.43 * page_w), "stays where it was let go: {}", chat_w(vcx));
    // A move after letting go moves nothing.
    vcx.simulate_mouse_move(point(px(x(0.6)), y), None, Modifiers::none());
    frames(vcx);
    assert!(near(chat_w(vcx), 0.43 * page_w), "held no more: {}", chat_w(vcx));

    let divider = vcx.debug_bounds("pane-divider").expect("the divider moved with the split");
    assert!(near(f32::from(divider.center().x), x(0.43)), "{divider:?}");
    let at = point(divider.center().x, y);
    vcx.simulate_mouse_move(at, None, Modifiers::none());
    vcx.simulate_event(MouseDownEvent { button: MouseButton::Left, position: at, modifiers: Modifiers::none(), click_count: 2, first_mouse: false });
    vcx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    frames(vcx);
    assert!(!near(chat_w(vcx), rest_w()), "a double-click glides back, not a jump: {}", chat_w(vcx));
    t += std::time::Duration::from_millis(300);
    nova_kit::motion::set_virtual_now(Some(t));
    frames(vcx);
    assert!(near(chat_w(vcx), rest_w()), "a double-click puts it back: {}", chat_w(vcx));
    nova_kit::motion::set_virtual_now(None);
}

/// Round 3 motion polish: closing the pane and opening it again slides it in from the right edge over ease::DRAWER
/// (200 ms): the chat column starts wide and eases to its split instead of jumping there.
#[gpui::test]
fn reopening_the_pane_slides_it_in(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::Thread("site-launch".into(), "signup-form".into()), Chrome::Mac));
    vcx.simulate_resize(size(px(WIN_W), px(900.)));
    frames(vcx);
    let near = |a: f32, b: f32| (a - b).abs() <= 1.0;
    assert!(near(chat_w(vcx), rest_w()), "opens at its split with no slide: {}", chat_w(vcx));
    let close = vcx.debug_bounds("pane-close").expect("the pane's close");
    vcx.simulate_click(close.center(), Modifiers::none());
    frames(vcx);
    // Contract change (B1 fluid motion): closing slides the pane out on the drawer token, where it was cut in one
    // frame; the slide runs out before the shut page is read.
    nova_kit::motion::run_out();
    frames(vcx);
    assert!(vcx.debug_bounds("pane-chat").is_none(), "shut");
    // Contract change (the </> header button is dropped, Code is in the + menu): the pane opens again from the + menu's pick.
    let plus = vcx.debug_bounds("hdr-panels").expect("the +");
    vcx.simulate_click(plus.center(), Modifiers::none());
    frames(vcx);
    let mut t = std::time::Instant::now();
    nova_kit::motion::set_virtual_now(Some(t));
    let pick = vcx.debug_bounds("panels-changes").expect("the + lists Changes");
    vcx.simulate_click(pick.center(), Modifiers::none());
    frames(vcx);
    let first = chat_w(vcx);
    assert!(first > rest_w() + 100., "the pane starts at the right edge: the chat is still wide ({first})");
    t += std::time::Duration::from_millis(100);
    nova_kit::motion::set_virtual_now(Some(t));
    frames(vcx);
    let mid = chat_w(vcx);
    assert!(mid < first && mid > rest_w(), "mid-slide: {mid}");
    t += std::time::Duration::from_millis(200);
    nova_kit::motion::set_virtual_now(Some(t));
    frames(vcx);
    assert!(near(chat_w(vcx), rest_w()), "in place: {}", chat_w(vcx));
    nova_kit::motion::set_virtual_now(None);
}

/// Files opened at 75% of the screen. On a full-screen window the pane opens at its reading
/// width (room for its tabs) and the chat takes the rest; it never takes three quarters of the page.
#[gpui::test]
fn on_a_wide_window_the_pane_opens_at_its_reading_width(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::Thread("site-launch".into(), "signup-form".into()), Chrome::Mac));
    vcx.simulate_resize(size(px(1920.), px(1080.)));
    frames(vcx);
    let page_w = 1920. - (sidebar_w() + 1.);
    let pane = page_w - chat_w(vcx);
    assert!(pane <= nova_scenes::pages::surfaces::PANE_REST + 1., "the pane fits its reading width: {pane} of {page_w}");
    assert!(pane / page_w < 0.6, "never three quarters: {pane} of {page_w}");
}
