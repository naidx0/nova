//! #1234: back and forward through where the person has been. Every route change is kept (capped), Cmd/Ctrl+[ goes
//! back and Cmd/Ctrl+] forward, a thread keeps its draft and scroll, and back at the start does nothing.

use gpui::{px, size, ListOffset, TestAppContext, VisualTestContext};
use nova_scenes::pages::foundations::{actions, data::Act};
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

#[gpui::test]
fn back_and_forward_walk_the_routes_and_a_thread_keeps_its_draft_and_scroll(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let thread_a = Route::Channel("site-launch".into());
    let (nova, vcx) = cx.add_window_view({
        let a = thread_a.clone();
        move |_, _| Nova::new(a, Chrome::Mac)
    });
    vcx.simulate_resize(size(px(1400.), px(900.)));
    frames(vcx);

    // Back at the start of the history does nothing.
    vcx.simulate_keystrokes("cmd-[");
    frames(vcx);
    assert_eq!(route(&nova, vcx), thread_a, "nothing before the first page");

    // Thread A holds a draft and is scrolled up from its tail.
    let view = vcx.update(|_, cx| nova_scenes::chat::thread("site-launch", cx));
    vcx.update(|_, cx| view.update(cx, |v, cx| v.composer.update(cx, |c, cx| c.set_text("half a thought", cx))));
    vcx.update(|_, cx| view.read(cx).list.scroll_to(ListOffset { item_ix: 1, offset_in_item: px(0.) }));
    frames(vcx);
    let scrolled = vcx.update(|_, cx| view.read(cx).list.logical_scroll_top());

    let go = |r: Route, nova: &gpui::Entity<Nova>, vcx: &mut VisualTestContext| {
        let acts = vcx.update(|_, cx| actions(nova.downgrade(), nova.read(cx).chrome));
        vcx.update(|w, cx| (acts.run)(Act::Go(r), w, cx));
        frames(vcx);
    };
    // The middle hop must be a page route: a Settings page opens as a sheet over the app now (A9b), never
    // touching the route or the history.
    let pilots = Route::Automations;
    go(pilots.clone(), &nova, vcx);
    go(Route::Dm("Shipper".into()), &nova, vcx);
    assert_eq!(route(&nova, vcx), Route::Dm("Shipper".into()));

    vcx.simulate_keystrokes("cmd-[");
    frames(vcx);
    assert_eq!(route(&nova, vcx), pilots, "one back: Routines");
    vcx.simulate_keystrokes("cmd-[");
    frames(vcx);
    assert_eq!(route(&nova, vcx), thread_a, "two back: Thread A");
    let back = vcx.update(|_, cx| nova_scenes::chat::thread("site-launch", cx));
    assert_eq!(back.entity_id(), view.entity_id(), "the same thread view");
    assert_eq!(vcx.update(|_, cx| back.read(cx).composer.read(cx).text(cx)), "half a thought", "the draft is kept");
    assert_eq!(vcx.update(|_, cx| back.read(cx).list.logical_scroll_top()), scrolled, "the scroll is kept");

    vcx.simulate_keystrokes("cmd-]");
    frames(vcx);
    assert_eq!(route(&nova, vcx), pilots, "forward: Routines");

    // A new move from the middle drops what was ahead: forward then does nothing.
    go(Route::Home, &nova, vcx);
    vcx.simulate_keystrokes("cmd-]");
    frames(vcx);
    assert_eq!(route(&nova, vcx), Route::Home, "nothing ahead after a new move");
    vcx.simulate_keystrokes("cmd-[");
    frames(vcx);
    assert_eq!(route(&nova, vcx), pilots, "back from Home is where it was opened from");
}

/// The issue's cap (#1234: "about 50").
const CAP: usize = 50;

/// The history keeps the last 50 routes: older ones fall off, so back stops at the oldest kept.
#[gpui::test]
fn the_history_is_capped(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::Home, Chrome::Mac));
    frames(vcx);
    for i in 0..60 {
        vcx.update(|_, cx| nova.update(cx, |v, cx| {
            v.route = Route::Channel(format!("t{i}").into());
            cx.notify();
        }));
        vcx.update(|w, cx| w.draw(cx).clear(cx));
    }
    for _ in 0..80 {
        vcx.simulate_keystrokes("cmd-[");
        vcx.update(|w, cx| w.draw(cx).clear(cx));
    }
    assert_eq!(route(&nova, vcx), Route::Channel(format!("t{}", 60 - CAP).into()), "the oldest kept");
}

/// The head's chevrons go back and forward, sit right of the sidebar button on its row, and the Windows switcher ends
/// before them. Contract change (owner, Nov 27: Search is a nav row under New): the button, not search, is their neighbour.
#[gpui::test]
fn the_sidebar_chevrons_step_and_fit_the_head(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    for chrome in [Chrome::Mac, Chrome::Win] {
        let (nova, vcx) = cx.add_window_view(move |_, _| Nova::new(Route::Home, chrome));
        vcx.simulate_resize(size(px(1400.), px(900.)));
        frames(vcx);
        vcx.update(|_, cx| nova.update(cx, |v, cx| {
            v.route = Route::Automations;
            cx.notify();
        }));
        frames(vcx);
        let (back, fwd, toggle) = (vcx.debug_bounds("sb-back").unwrap(), vcx.debug_bounds("sb-forward").unwrap(), vcx.debug_bounds("sb-toggle").unwrap());
        assert!(toggle.right() <= back.left() && back.right() <= fwd.left(), "{chrome:?}: the button, back, then forward: {toggle:?} {back:?} {fwd:?}");
        assert_eq!(back.center().y, toggle.center().y, "{chrome:?}: on the button's row");
        assert_eq!((f32::from(back.size.width), f32::from(back.size.height)), (24.0, 24.0), "{chrome:?}: the 24 px hit box");
        if chrome == Chrome::Win {
            let ws = vcx.debug_bounds("sb-workspace").unwrap();
            assert!(ws.right() <= back.left(), "{chrome:?}: the switcher ends before the chevrons: {ws:?} {back:?}");
        }
        vcx.simulate_click(back.center(), gpui::Modifiers::none());
        frames(vcx);
        assert_eq!(route(&nova, vcx), Route::Home, "{chrome:?}: back");
        let fwd = vcx.debug_bounds("sb-forward").unwrap();
        vcx.simulate_click(fwd.center(), gpui::Modifiers::none());
        frames(vcx);
        assert_eq!(route(&nova, vcx), Route::Automations, "{chrome:?}: forward");
    }
}

/// Review of PR 1266: a thread deleted while it sits ahead in the history is skipped by Forward, as Back skips one behind.
#[gpui::test]
fn forward_skips_a_deleted_thread(cx: &mut TestAppContext) {
    // The real back end wakes this test from its runtime threads (real_backend_parking).
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_fakes("route-history-fwd-deleted"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let id = api.store.lock().unwrap().create_thread("doomed", "claude", None).unwrap();
    let tk = nova_scenes::real::thread_key(id);
    let (nova, vcx) = cx.add_window_view(move |_, _| Nova::new(Route::Home, Chrome::Mac));
    frames(vcx);
    for r in [Route::Channel(tk.clone().into()), Route::NewThread] {
        vcx.update(|_, cx| nova.update(cx, |v, cx| {
            v.route = r;
            cx.notify();
        }));
        frames(vcx);
    }
    for _ in 0..2 {
        vcx.simulate_keystrokes("cmd-[");
        frames(vcx);
    }
    assert_eq!(route(&nova, vcx), Route::Home, "back at the start");
    assert!(api.thread_delete(id).unwrap(), "deleted");
    frames(vcx);
    vcx.simulate_keystrokes("cmd-]");
    frames(vcx);
    assert_eq!(route(&nova, vcx), Route::NewThread, "Forward steps over the deleted thread");
}
