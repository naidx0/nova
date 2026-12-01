//! Reviewer tests for PR 1266 (#1234 back/forward, #1240 Alt+arrows), written from the issues' done-when before
//! reading the builder's tests.

use gpui::{px, size, Modifiers, TestAppContext, VisualTestContext};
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

fn open(cx: &mut TestAppContext, route: Route) -> (gpui::Entity<Nova>, &mut VisualTestContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_scenes::chat::view::bind_keys(cx);
    });
    let (nova, vcx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    vcx.simulate_resize(size(px(1400.), px(900.)));
    vcx.update(|_, cx| nova_kit::overlays::settle(cx));
    frames(vcx);
    (nova, vcx)
}

fn go(nova: &gpui::Entity<Nova>, vcx: &mut VisualTestContext, r: Route) {
    vcx.update(|_, cx| {
        nova.update(cx, |v, cx| {
            v.route = r;
            cx.notify();
        })
    });
    frames(vcx);
}

fn key(vcx: &mut VisualTestContext, k: &str) {
    vcx.simulate_keystrokes(k);
    frames(vcx);
}

fn route(nova: &gpui::Entity<Nova>, vcx: &mut VisualTestContext) -> Route {
    vcx.update(|_, cx| nova.read(cx).route.clone())
}

fn thread_a() -> Route {
    Route::Channel("site-launch".into())
}
fn pilots() -> Route {
    Route::SettingsPage("pilots".into())
}
fn dm_b() -> Route {
    Route::Dm("Scout".into())
}

/// #1234 done-when: A, Settings > Pilots, DM B; Cmd+[ twice lands on A with its draft and scroll, Cmd+] on Pilots.
#[gpui::test]
fn r1_back_twice_then_forward(cx: &mut TestAppContext) {
    let (nova, vcx) = open(cx, thread_a());
    let view = vcx.update(|_, cx| nova_scenes::chat::thread("site-launch", cx));
    let composer = vcx.update(|_, cx| view.read(cx).composer.clone());
    vcx.update(|_, cx| composer.update(cx, |c, cx| c.set_text("half a thought", cx)));
    vcx.update(|_, cx| view.update(cx, |v, _| v.list.scroll_to(gpui::ListOffset { item_ix: 2, offset_in_item: px(5.) })));
    frames(vcx);
    let scroll = vcx.update(|_, cx| view.read(cx).list.logical_scroll_top());
    go(&nova, vcx, pilots());
    go(&nova, vcx, dm_b());
    key(vcx, "cmd-[");
    assert_eq!(route(&nova, vcx), pilots(), "one back is Pilots");
    key(vcx, "cmd-[");
    assert_eq!(route(&nova, vcx), thread_a(), "two back is thread A");
    let view2 = vcx.update(|_, cx| nova_scenes::chat::thread("site-launch", cx));
    assert_eq!(view2.entity_id(), view.entity_id(), "the same thread view comes back");
    assert_eq!(vcx.update(|_, cx| composer.read(cx).text(cx)), "half a thought", "draft kept");
    assert_eq!(vcx.update(|_, cx| view2.read(cx).list.logical_scroll_top()), scroll, "scroll kept");
    key(vcx, "cmd-]");
    assert_eq!(route(&nova, vcx), pilots(), "forward lands on Pilots");
}

/// Back at the start of the history does nothing, and forward at the end does nothing.
#[gpui::test]
fn r2_ends_are_inert(cx: &mut TestAppContext) {
    let (nova, vcx) = open(cx, thread_a());
    key(vcx, "cmd-[");
    assert_eq!(route(&nova, vcx), thread_a());
    key(vcx, "cmd-]");
    assert_eq!(route(&nova, vcx), thread_a());
    go(&nova, vcx, dm_b());
    key(vcx, "cmd-]");
    assert_eq!(route(&nova, vcx), dm_b(), "forward at the newest entry does nothing");
}

/// Lens 1: Back must not itself push (no A<->B loop): A, B, C; back, back, back stays on A; forward walks to C.
#[gpui::test]
fn r3_back_does_not_push(cx: &mut TestAppContext) {
    let (nova, vcx) = open(cx, thread_a());
    go(&nova, vcx, pilots());
    go(&nova, vcx, dm_b());
    for want in [pilots(), thread_a(), thread_a()] {
        key(vcx, "cmd-[");
        assert_eq!(route(&nova, vcx), want);
    }
    for want in [pilots(), dm_b(), dm_b()] {
        key(vcx, "cmd-]");
        assert_eq!(route(&nova, vcx), want);
    }
}

/// A new navigation from the middle drops what was ahead.
#[gpui::test]
fn r4_new_move_truncates_forward(cx: &mut TestAppContext) {
    let (nova, vcx) = open(cx, thread_a());
    go(&nova, vcx, pilots());
    go(&nova, vcx, dm_b());
    key(vcx, "cmd-[");
    go(&nova, vcx, Route::Home);
    key(vcx, "cmd-]");
    assert_eq!(route(&nova, vcx), Route::Home, "DM B is no longer ahead");
    key(vcx, "cmd-[");
    assert_eq!(route(&nova, vcx), pilots());
    key(vcx, "cmd-[");
    assert_eq!(route(&nova, vcx), thread_a());
}

/// Cap 50: 60 alternating visits; exactly 49 steps back reach the oldest kept entry, and one more does nothing.
#[gpui::test]
fn r5_cap_is_fifty(cx: &mut TestAppContext) {
    let (nova, vcx) = open(cx, thread_a());
    let (a, b) = (thread_a(), Route::Home);
    for i in 1..60 {
        go(&nova, vcx, if i % 2 == 0 { a.clone() } else { b.clone() });
    }
    // visits 0..59: even = A; kept = visits 10..59 (50 entries), oldest = visit 10 = A.
    for _ in 0..50 {
        vcx.simulate_keystrokes("cmd-[");
        frames(vcx);
    }
    assert_eq!(route(&nova, vcx), a, "the oldest kept entry is visit 10 (A); a cap of 51 would land on B");
    key(vcx, "cmd-]");
    assert_eq!(route(&nova, vcx), b);
}

/// The sidebar chevrons: back runs Back; at the start it is inert.
#[gpui::test]
fn r6_chevrons_click(cx: &mut TestAppContext) {
    let (nova, vcx) = open(cx, thread_a());
    let back = vcx.debug_bounds("sb-back").expect("back chevron drawn");
    assert!(f32::from(back.size.width) >= 22.0 && f32::from(back.size.height) >= 22.0, "hit box {back:?}");
    vcx.simulate_click(back.center(), Modifiers::none());
    frames(vcx);
    assert_eq!(route(&nova, vcx), thread_a(), "dimmed back is inert");
    go(&nova, vcx, dm_b());
    let back = vcx.debug_bounds("sb-back").unwrap();
    vcx.simulate_click(back.center(), Modifiers::none());
    frames(vcx);
    assert_eq!(route(&nova, vcx), thread_a());
    let fwd = vcx.debug_bounds("sb-forward").unwrap();
    vcx.simulate_click(fwd.center(), Modifiers::none());
    frames(vcx);
    assert_eq!(route(&nova, vcx), dm_b());
}

/// Cmd+[ from a focused composer still goes back and leaves the text alone.
#[gpui::test]
fn r7_back_from_focused_composer(cx: &mut TestAppContext) {
    let (nova, vcx) = open(cx, Route::Home);
    go(&nova, vcx, thread_a());
    let view = vcx.update(|_, cx| nova_scenes::chat::thread("site-launch", cx));
    let composer = vcx.update(|_, cx| view.read(cx).composer.clone());
    vcx.update(|w, cx| {
        let h = gpui::Focusable::focus_handle(composer.read(cx), cx);
        w.focus(&h, cx);
    });
    vcx.simulate_keystrokes("a b");
    frames(vcx);
    key(vcx, "cmd-[");
    assert_eq!(route(&nova, vcx), Route::Home);
    assert_eq!(vcx.update(|_, cx| composer.read(cx).text(cx)), "ab");
}

/// #1240: Alt+Down from Home steps through the drawn rows in order; Alt+Up steps back.
#[gpui::test]
fn r8_alt_down_steps_rows(cx: &mut TestAppContext) {
    let (nova, vcx) = open(cx, Route::Home);
    let order = vcx.update(|_, cx| nova.read(cx).row_order(cx));
    // Independent spot checks of the order against the fixture sidebar.
    let ix = |r: &Route| order.iter().position(|x| x == r).unwrap_or_else(|| panic!("{r:?} in {order:?}"));
    // Contract change (docs/sidebar-clean-plan.md slice 3): the nav is New and Home; Mission Control has no row.
    assert!(ix(&Route::NewThread) < ix(&Route::Home) && !order.contains(&Route::Factory));
    assert!(ix(&Route::Home) < ix(&thread_a()) && ix(&thread_a()) < ix(&Route::Channel("launch-film".into())));
    let start = ix(&Route::Home);
    for want in &order[start + 1..] {
        key(vcx, "alt-down");
        assert_eq!(&route(&nova, vcx), want);
    }
    let last = route(&nova, vcx);
    key(vcx, "alt-down");
    assert_eq!(route(&nova, vcx), last, "past the end nothing moves");
    key(vcx, "alt-up");
    assert_eq!(route(&nova, vcx), order[order.len() - 2]);
}

/// A collapsed section's rows are skipped.
#[gpui::test]
fn r9_collapsed_section_skipped(cx: &mut TestAppContext) {
    // Contract change (Nov 19, BRAND 10): the sections are Channels then Threads; from the last channel, a collapsed
    // Threads is stepped over.
    let (nova, vcx) = open(cx, Route::Channel("release-notes".into()));
    let si = 1; // fixtures.rs: Channels, then Threads
    vcx.update(|_, cx| nova.update(cx, |v, cx| { v.collapsed[si] = true; cx.notify(); }));
    frames(vcx);
    key(vcx, "alt-down");
    let r = route(&nova, vcx);
    assert_ne!(r, Route::Thread("site-launch".into(), "signup-form".into()), "collapsed Threads row skipped");
    assert!(!matches!(r, Route::Channel(ref k) if ["launch-email", "release-checklist"].contains(&k.as_ref())), "{r:?}");
    assert_ne!(r, Route::Channel("release-notes".into()), "it moved");
}

/// Alt+Shift+Down from the top lands on launch-film, the unread row.
#[gpui::test]
fn r10_alt_shift_down_next_unread(cx: &mut TestAppContext) {
    let (nova, vcx) = open(cx, Route::Home);
    key(vcx, "alt-shift-down");
    assert_eq!(route(&nova, vcx), Route::Channel("launch-film".into()));
}

/// Alt+Up in a composer with a queued message edits it and does not move; with nothing queued it steps the rows.
#[gpui::test]
fn r11_alt_up_in_queued_composer(cx: &mut TestAppContext) {
    let (nova, vcx) = open(cx, Route::Channel("launch-film".into()));
    let view = vcx.update(|_, cx| nova_scenes::chat::thread("launch-film", cx));
    vcx.update(|_, cx| {
        // Contract change (Max, Nov 26 walk): a sample channel carries no goal, so the test brings its own.
        view.update(cx, |v, _| v.model.goal.get_or_insert_with(nova_scenes::chat::data::launch_goal).queue.push("queued one".into()))
    });
    assert!(vcx.update(|_, cx| view.read(cx).model.goal.as_ref().is_some_and(|g| !g.queue.is_empty())), "fixture has a goal");
    let composer = vcx.update(|_, cx| view.read(cx).composer.clone());
    vcx.update(|w, cx| {
        let h = gpui::Focusable::focus_handle(composer.read(cx), cx);
        w.focus(&h, cx);
    });
    frames(vcx);
    key(vcx, "alt-up");
    assert_eq!(route(&nova, vcx), Route::Channel("launch-film".into()), "stays");
    assert!(vcx.update(|_, cx| view.read(cx).editing.is_some()), "the queued message is being edited");
    // Empty the queue: the same key steps the sidebar up a row.
    vcx.update(|_, cx| view.update(cx, |v, _| { v.editing = None; v.model.goal.as_mut().unwrap().queue.clear(); }));
    vcx.update(|w, cx| {
        let h = gpui::Focusable::focus_handle(composer.read(cx), cx);
        w.focus(&h, cx);
    });
    frames(vcx);
    key(vcx, "alt-up");
    assert_eq!(route(&nova, vcx), thread_a(), "one row up from launch-film");
}

/// While the palette is open, Alt+Down belongs to it (no route move).
#[gpui::test]
fn r12_alt_down_with_palette_open(cx: &mut TestAppContext) {
    let (nova, vcx) = open(cx, Route::Home);
    key(vcx, "cmd-k");
    assert!(vcx.update(|_, cx| nova_kit::overlays::open_id(cx)).is_some(), "palette open");
    key(vcx, "alt-down");
    assert_eq!(route(&nova, vcx), Route::Home);
}

/// Lens 1, stale entry: a Pilot's DM visited, then the Pilot removed. Back lands on the DM entry, which opens as its
/// thread (862's canonical rewrite); a second Back must reach the page before it, not loop on the rewritten entry.
#[gpui::test]
fn r13_back_past_a_removed_pilots_dm(cx: &mut TestAppContext) {
    // The real back end wakes this test from its runtime threads (real_backend_parking).
    cx.executor().allow_parking();
    use nova_data::sequence_core::teammates::Draft;
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_fakes("rev1266-gone"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).unwrap();
    let dm = api.teammate_dm(mate.id.clone(), None).unwrap()["thread_id"].as_i64().unwrap();
    api.store.lock().unwrap().add_message(dm, "user", "text", "zebrafish note").unwrap();
    let (nova, vcx) = cx.add_window_view(move |_, _| Nova::new(Route::Home, Chrome::Mac));
    frames(vcx);
    go(&nova, vcx, Route::Dm(mate.id.clone().into()));
    go(&nova, vcx, Route::NewThread);
    api.teammate_remove(mate.id.clone()).unwrap();
    vcx.run_until_parked();
    frames(vcx);
    key(vcx, "cmd-[");
    assert_eq!(route(&nova, vcx), Route::Channel(nova_scenes::real::thread_key(dm).into()), "the gone DM opens as its thread");
    key(vcx, "cmd-[");
    assert_eq!(route(&nova, vcx), Route::Home, "a second Back reaches Home");
}

/// Lens 1, deleted entry: a thread visited, then deleted. Back should not open the deleted thread as a live page.
#[gpui::test]
fn r14_back_skips_a_deleted_thread(cx: &mut TestAppContext) {
    // The real back end wakes this test from its runtime threads (real_backend_parking).
    cx.executor().allow_parking();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        nova_data::install(nova_data::testing::boot_fakes("rev1266-deleted"), cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let id = api.store.lock().unwrap().create_thread("doomed", "claude", None).unwrap();
    api.store.lock().unwrap().add_message(id, "user", "text", "doomed note").unwrap();
    let tk = nova_scenes::real::thread_key(id);
    let (nova, vcx) = cx.add_window_view(move |_, _| Nova::new(Route::Home, Chrome::Mac));
    frames(vcx);
    go(&nova, vcx, Route::Channel(tk.clone().into()));
    go(&nova, vcx, Route::NewThread);
    assert!(api.thread_delete(id).unwrap(), "deleted");
    vcx.run_until_parked();
    frames(vcx);
    key(vcx, "cmd-[");
    let r = route(&nova, vcx);
    let items = vcx.update(|_, cx| nova_scenes::chat::thread(&tk, cx).read(cx).model.items.len());
    assert_ne!(r, Route::Channel(tk.clone().into()), "Back opened the deleted thread (it draws {items} items)");
}

/// The council's shortcut list (walkthrough W5): Cmd+N opens a new thread from anywhere, Cmd+Shift+K opens Search, and a
/// second press closes it. Cmd+K and Cmd+[ / Cmd+] are driven above.
#[gpui::test]
fn r14_cmd_n_opens_a_new_thread_and_cmd_shift_k_opens_search(cx: &mut TestAppContext) {
    let (nova, vcx) = open(cx, thread_a());
    key(vcx, "cmd-n");
    assert_eq!(route(&nova, vcx), Route::NewThread, "Cmd+N: a new thread");
    key(vcx, "cmd-shift-k");
    assert_eq!(vcx.update(|_, cx| nova_kit::overlays::open_id(cx)).as_deref(), Some(nova_scenes::pages::foundations::palette::ID), "Cmd+Shift+K: Search");
    key(vcx, "cmd-shift-k");
    assert!(vcx.update(|_, cx| nova_kit::overlays::open_id(cx)).is_none(), "a second press closes it");
    assert_eq!(route(&nova, vcx), Route::NewThread, "and leaves the page where it was");
}
