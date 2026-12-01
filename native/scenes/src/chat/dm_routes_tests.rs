//! 862: a DM's routes through the real `Nova` root. A kept `t<id>` route of a current Pilot's DM becomes that DM's
//! route once (its Direct row selected, no store reads per redraw), a DM whose Pilot is removed or moves to another
//! computer falls back to its thread with its messages, and moving back draws the DM again.
#![cfg(test)]
use gpui::{Entity, TestAppContext, VisualTestContext};
use nova_data::sequence_core::teammates::{Device, Draft};
use nova_shell::{Chrome, Route};

use super::data::Kind;
use crate::Nova;

fn boot(tag: &str, cx: &mut TestAppContext) -> std::sync::Arc<nova_data::Api> {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_fakes(tag), cx);
    });
    cx.update(|cx| nova_data::api(cx).unwrap())
}

/// Scout, a Pilot on this computer, and its DM with one message in it.
fn mate_and_dm(api: &nova_data::Api) -> (String, i64) {
    let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).unwrap();
    let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
    api.store.lock().unwrap().add_message(dm, "user", "text", "zebrafish note").unwrap();
    (mate.id, dm)
}

/// One frame of the app: the root rebuilt (so its page is built again, not reused as drawn), drawn, and settled.
fn frame(nova: &Entity<Nova>, vcx: &mut VisualTestContext) {
    nova.update(vcx, |_, cx| cx.notify());
    vcx.update(|window, cx| window.draw(cx).clear(cx));
    vcx.run_until_parked();
}

fn open(route: Route, cx: &mut TestAppContext) -> (Entity<Nova>, &mut VisualTestContext) {
    let (nova, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    for _ in 0..3 {
        frame(&nova, vcx);
    }
    (nova, vcx)
}

fn route(nova: &Entity<Nova>, vcx: &mut VisualTestContext) -> Route {
    nova.read_with(vcx, |n, _| n.route.clone())
}

fn view_keys(vcx: &mut VisualTestContext) -> Vec<String> {
    vcx.update(|_, cx| {
        let mut v: Vec<String> = super::store(cx).views.keys().map(|k| k.to_string()).collect();
        v.sort();
        v
    })
}

/// The kind and message count of the view kept under `key`.
fn view_of(vcx: &mut VisualTestContext, key: &str) -> Option<(Kind, usize)> {
    vcx.update(|_, cx| super::store(cx).views.get(key).cloned()).map(|v| v.read_with(vcx, |v, _| (v.model.kind, v.model.items.len())))
}

/// The DM's own header (its name pill, Good Company BRAND.md 10) is drawn, never a channel's.
fn dm_chrome(vcx: &mut VisualTestContext) -> bool {
    vcx.debug_bounds("dm-title").is_some() && vcx.debug_bounds("channel-title").is_none()
}

/// Moves `mate` to another computer (`away`) or back here, as a link does, and tells the app.
fn move_mate(api: &nova_data::Api, mate: &str, away: bool, nova: &Entity<Nova>, vcx: &mut VisualTestContext) {
    let mut t = api.teammates_list(None).unwrap().into_iter().find(|t| t.id == mate).unwrap();
    t.device = away.then(|| Device { key: "a".repeat(64), name: "studio".into() });
    api.store.lock().unwrap().put_teammate(&t).unwrap();
    let bus = vcx.update(|_, cx| nova_data::bus(cx).unwrap());
    bus.update(vcx, |_, cx| cx.emit(nova_data::AppEvent { topic: "teammates://changed".into(), payload: nova_data::serde_json::json!({}) }));
    vcx.run_until_parked();
    for _ in 0..3 {
        frame(nova, vcx);
    }
}

/// Items 3 and 5: a route kept on a current Pilot's DM thread key becomes `Route::Dm` once, so the sidebar selects
/// its Direct row and the route the next launch reopens is the DM's.
#[gpui::test]
fn a_kept_thread_route_of_a_dm_becomes_the_dms_route(cx: &mut TestAppContext) {
    let api = boot("r862-route", cx);
    let (mate, dm) = mate_and_dm(&api);
    let (nova, vcx) = open(Route::Channel(crate::real::thread_key(dm).into()), cx);
    for f in 0..3 {
        assert_eq!(route(&nova, vcx), Route::Dm(mate.clone().into()), "frame {f}: the DM's route, its Direct row selected");
        assert!(dm_chrome(vcx), "frame {f}: the DM's header");
        frame(&nova, vcx);
    }
    // Control: a plain thread's key stays its channel.
    let plain = api.create_thread("Parser".into(), "claude".into(), None, None, None).unwrap();
    let key = crate::real::thread_key(plain);
    nova.update(vcx, |n, cx| {
        n.route = Route::Channel(key.clone().into());
        cx.notify();
    });
    frame(&nova, vcx);
    assert_eq!(route(&nova, vcx), Route::Channel(key.into()), "a plain thread stays a channel");
}

/// Item 3: redraws of a DM, on its kept thread route or on a surface over its thread, read no store for the DM check.
#[gpui::test]
fn redraws_of_a_dm_do_not_read_the_store_each_frame(cx: &mut TestAppContext) {
    // A surface's pane reads its folder on seq-shell's runtime threads.
    cx.executor().allow_parking();
    let api = boot("r862-reads", cx);
    let (_mate, dm) = mate_and_dm(&api);
    let key = crate::real::thread_key(dm);
    let surface = Route::Surface(Box::new(Route::Channel(key.clone().into())), "changes".into());
    for start in [Route::Channel(key.clone().into()), surface] {
        let (nova, vcx) = open(start.clone(), cx);
        crate::real::DM_READS.with(|r| r.set(0));
        for _ in 0..5 {
            frame(&nova, vcx);
        }
        let reads = crate::real::DM_READS.with(|r| r.get());
        assert_eq!(reads, 0, "{start:?}: five redraws read the store {reads} times for the DM check");
    }
}

/// Item 2: a Pilot removed while its DM is open: the page falls back to the thread as a channel with its messages,
/// and stays there frame after frame.
#[gpui::test]
fn a_pilot_removed_while_its_dm_is_open_falls_back_to_its_thread(cx: &mut TestAppContext) {
    let api = boot("r862-removed", cx);
    let (mate, dm) = mate_and_dm(&api);
    let (nova, vcx) = open(Route::Dm(mate.clone().into()), cx);
    assert!(dm_chrome(vcx), "control: the DM draws as a DM first");
    api.teammate_remove(mate.clone()).unwrap();
    vcx.run_until_parked();
    let key = crate::real::thread_key(dm);
    for f in 0..3 {
        frame(&nova, vcx);
        assert_eq!(route(&nova, vcx), Route::Channel(key.clone().into()), "frame {f}: the thread's route");
        let (kind, items) = view_of(vcx, &key).unwrap_or_else(|| panic!("frame {f}: the thread is drawn: {:?}", view_keys(vcx)));
        assert!(kind == Kind::Channel && items > 0, "frame {f}: a channel with its messages, got {kind:?} with {items}");
        assert!(!view_keys(vcx).contains(&format!("dm:{mate}")), "frame {f}: the gone DM's view is dropped");
    }
}

/// Item 2 after a restart: the kept `dm:<mate>` route of a removed Pilot opens its thread with its messages.
#[gpui::test]
fn a_kept_dm_route_of_a_removed_pilot_opens_its_thread_after_a_restart(cx: &mut TestAppContext) {
    let api = boot("r862-restart", cx);
    let (mate, dm) = mate_and_dm(&api);
    api.teammate_remove(mate.clone()).unwrap();
    let kept = crate::nova::decode_route(&format!("dm:{mate}")).unwrap();
    let (nova, vcx) = open(kept, cx);
    let key = crate::real::thread_key(dm);
    assert_eq!(route(&nova, vcx), Route::Channel(key.clone().into()));
    let (kind, items) = view_of(vcx, &key).unwrap_or_else(|| panic!("the thread is drawn: {:?}", view_keys(vcx)));
    assert!(kind == Kind::Channel && items > 0, "a channel with its messages, got {kind:?} with {items}");
}

/// Item 4: a Pilot that moves to another computer and back while its DM is open: its thread while away, the DM's
/// own chrome again once back (never the channel chrome kept from while it was away).
#[gpui::test]
fn a_pilot_that_moves_away_and_back_draws_its_dm_again(cx: &mut TestAppContext) {
    // The surface's pane reads its folder on seq-shell's runtime threads.
    cx.executor().allow_parking();
    let api = boot("r862-device", cx);
    let (mate, dm) = mate_and_dm(&api);
    let key = crate::real::thread_key(dm);
    let (nova, vcx) = open(Route::Channel(key.clone().into()), cx);
    move_mate(&api, &mate, true, &nova, vcx);
    assert_eq!(route(&nova, vcx), Route::Channel(key.clone().into()), "away: its thread");
    assert!(!dm_chrome(vcx), "away: no DM header");
    assert!(view_of(vcx, &key).is_some_and(|(k, n)| k == Kind::Channel && n > 0), "away: the thread with its messages");
    move_mate(&api, &mate, false, &nova, vcx);
    for f in 0..3 {
        assert_eq!(route(&nova, vcx), Route::Dm(mate.clone().into()), "frame {f}: back: the DM's route");
        assert!(dm_chrome(vcx), "frame {f}: back: the DM's header, not stale channel chrome");
        frame(&nova, vcx);
    }
    // A surface over the thread (its Changes pane) draws the chat by the thread key: it must find no channel view kept
    // from while the Pilot was away, so it draws the DM.
    nova.update(vcx, |n, cx| {
        n.route = Route::Surface(Box::new(Route::Channel(key.clone().into())), "changes".into());
        cx.notify();
    });
    for f in 0..3 {
        frame(&nova, vcx);
        assert!(!view_keys(vcx).contains(&key), "frame {f}: a stale channel view of the DM is kept: {:?}", view_keys(vcx));
    }
}

/// Contract change (Good Company BRAND.md 8, 10 and 16, Nov 19 2026; was the owner's Nov 16 and 17 "Runs on" chip and
/// Settings button at the header's right): the top bar holds the Pilot's name pill and, at its right, only the Details toggle (Nov 27 walk). The pill
/// opens Details, where the model and the Pilot's settings are rows of one height, the model led by its logo.
#[gpui::test]
fn the_dm_header_controls_are_one_uniform_row(cx: &mut TestAppContext) {
    let api = boot("dm-head-row", cx);
    let (mate, _) = mate_and_dm(&api);
    let (nova, vcx) = open(Route::Dm(mate.into()), cx);
    let b = |vcx: &mut VisualTestContext, s: &'static str| vcx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is not drawn"));
    let pill = b(vcx, "dm-title");
    assert_eq!(f32::from(pill.size.height), super::dm::PILL_H, "a 36 pill");
    // Max, Nov 27 walk: the bar's right holds the Details toggle, the same on every chat surface, and nothing else.
    let right = b(vcx, "header-right");
    let toggle = b(vcx, "hdr-pane");
    assert!(right.contains(&toggle.center()) && (f32::from(right.size.width) - f32::from(toggle.size.width)).abs() < 0.5, "only the Details toggle at the bar's right: {right:?} {toggle:?}");
    assert!(vcx.debug_bounds("dm-model").is_none() && vcx.debug_bounds("dm-settings").is_none(), "no model or Settings in the bar");
    vcx.simulate_click(pill.center(), gpui::Modifiers::none());
    for _ in 0..3 {
        frame(&nova, vcx);
    }
    let pane = b(vcx, "details-pane");
    let (model, settings) = (b(vcx, "dm-model"), b(vcx, "dm-settings"));
    assert!(pane.contains(&model.center()) && pane.contains(&settings.center()), "both live in Details: {model:?} {settings:?}");
    assert!(model.size.height == settings.size.height && model.left() == settings.left(), "one height, one edge: {model:?} {settings:?}");
    let logo = b(vcx, "dm-model-logo");
    assert!(model.contains(&logo.center()), "the model row leads with its logo");
}
