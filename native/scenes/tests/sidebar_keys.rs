//! #1240: Alt+Up and Alt+Down step through the sidebar's rows in the order it draws them (a collapsed section's rows
//! are skipped), Alt+Shift+Up and Down jump to the next unread row, and a composer with a queued message keeps Alt+Up
//! for editing it.

use gpui::{px, size, Focusable, TestAppContext, VisualTestContext};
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

fn open(cx: &mut TestAppContext, at: Route) -> (gpui::Entity<Nova>, &mut VisualTestContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let (nova, vcx) = cx.add_window_view(move |_, _| Nova::new(at, Chrome::Mac));
    vcx.simulate_resize(size(px(1400.), px(1400.)));
    frames(vcx);
    (nova, vcx)
}

/// Every row's route walked with `key` from where the window is, until it stops moving.
fn walk(key: &str, nova: &gpui::Entity<Nova>, vcx: &mut VisualTestContext) -> Vec<Route> {
    let mut seen = vec![route(nova, vcx)];
    for _ in 0..40 {
        vcx.simulate_keystrokes(key);
        frames(vcx);
        let r = route(nova, vcx);
        if seen.last() == Some(&r) {
            break;
        }
        seen.push(r);
    }
    seen
}

/// The drawn top of the row for `r`, from the sidebar's own debug selectors.
fn row_top(r: &Route, vcx: &mut VisualTestContext) -> Option<f32> {
    let sel = match r {
        Route::Channel(k) | Route::Thread(_, k) => format!("ch-{k}-label"),
        Route::Dm(k) => format!("dm-{k}"),
        _ => return Some(f32::MIN),
    };
    vcx.debug_bounds(Box::leak(sel.into_boxed_str())).map(|b| f32::from(b.origin.y))
}

#[gpui::test]
fn alt_down_steps_through_the_rows_in_drawn_order_and_skips_a_collapsed_section(cx: &mut TestAppContext) {
    let (nova, vcx) = open(cx, Route::NewThread);
    let order = vcx.update(|_, cx| nova.read(cx).row_order(cx));
    let down = walk("alt-down", &nova, vcx);
    assert_eq!(down, order, "Alt+Down walks the sidebar's rows top to bottom, from the first");
    for r in [Route::Channel("site-launch".into()), Route::Channel("launch-film".into()), Route::Channel("factory-rules".into()), Route::Dm("Shipper".into())] {
        assert!(down.contains(&r), "{r:?} is a row");
    }
    // The walk is the drawn order: each thread or Direct row sits below the one before it.
    let tops: Vec<f32> = down.iter().filter_map(|r| row_top(r, vcx)).collect();
    assert!(tops.windows(2).all(|w| w[0] <= w[1]), "drawn top to bottom: {tops:?}");
    let up = walk("alt-up", &nova, vcx);
    assert_eq!(up.iter().rev().cloned().collect::<Vec<_>>(), order, "Alt+Up walks it back");

    // Collapsed, Channels lists no rows to step through (contract change, Nov 19: the sections are Channels and Threads).
    vcx.update(|_, cx| nova.update(cx, |v, cx| {
        v.collapsed[0] = true;
        cx.notify();
    }));
    frames(vcx);
    let down = walk("alt-down", &nova, vcx);
    assert!(!down.contains(&Route::Channel("factory-rules".into())) && !down.contains(&Route::Channel("release-notes".into())), "{down:?}");
    assert!(down.contains(&Route::Thread("site-launch".into(), "signup-form".into())) && down.contains(&Route::Dm("Priya Shah".into())), "the rows after it still step: {down:?}");
}

#[gpui::test]
fn alt_shift_down_jumps_to_the_next_unread_row(cx: &mut TestAppContext) {
    let (nova, vcx) = open(cx, Route::Home);
    vcx.simulate_keystrokes("alt-shift-down");
    frames(vcx);
    assert_eq!(route(&nova, vcx), Route::Channel("launch-film".into()), "the first unread row under Home");
    vcx.simulate_keystrokes("alt-shift-up");
    frames(vcx);
    assert_eq!(route(&nova, vcx), Route::Channel("launch-film".into()), "no unread row above it: it stays");
}

#[gpui::test]
fn a_composer_with_a_queued_message_keeps_alt_up(cx: &mut TestAppContext) {
    // Messages wait in site-launch: Alt+Up in its composer edits the last one.
    // Contract change (Max, Nov 26 walk): a sample channel carries no goal, so the test brings the queue.
    let (nova, vcx) = open(cx, Route::Channel("site-launch".into()));
    let view = vcx.update(|_, cx| nova_scenes::chat::thread("site-launch", cx));
    vcx.update(|_, cx| view.update(cx, |v, _| v.model.goal = Some(nova_scenes::chat::data::launch_goal())));
    assert!(vcx.update(|_, cx| view.read(cx).model.goal.as_ref().is_some_and(|g| !g.queue.is_empty())), "the fixture queues");
    vcx.update(|w, cx| {
        let f = view.read(cx).composer.read(cx).focus_handle(cx);
        w.focus(&f, cx);
    });
    frames(vcx);
    vcx.simulate_keystrokes("alt-up");
    frames(vcx);
    assert_eq!(route(&nova, vcx), Route::Channel("site-launch".into()), "the row does not move");
    assert!(vcx.update(|_, cx| view.read(cx).editing.is_some()), "the last queued message is open to edit");

    // A composer with nothing queued lets Alt+Up step the sidebar.
    let (nova, vcx) = open(cx, Route::Channel("launch-film".into()));
    let view = vcx.update(|_, cx| nova_scenes::chat::thread("launch-film", cx));
    assert!(vcx.update(|_, cx| view.read(cx).model.goal.as_ref().is_none_or(|g| g.queue.is_empty())));
    vcx.update(|w, cx| {
        let f = view.read(cx).composer.read(cx).focus_handle(cx);
        w.focus(&f, cx);
    });
    frames(vcx);
    vcx.simulate_keystrokes("alt-up");
    frames(vcx);
    assert_eq!(route(&nova, vcx), Route::Channel("site-launch".into()), "the row above");
}

/// Review of PR 1266: a focused multi-line field outside the thread composer keeps Alt+Up and Down (the macOS paragraph
/// keys); the sidebar does not move.
#[gpui::test]
fn a_focused_field_outside_the_thread_composer_keeps_alt_arrows(cx: &mut TestAppContext) {
    let (nova, vcx) = open(cx, Route::Factory);
    let field = vcx.debug_bounds("factory-goal-composer-box").expect("the goal composer is drawn");
    vcx.simulate_click(field.center(), gpui::Modifiers::none());
    frames(vcx);
    for k in ["alt-down", "alt-up"] {
        vcx.simulate_keystrokes(k);
        frames(vcx);
        assert_eq!(route(&nova, vcx), Route::Factory, "{k} stays with the field");
    }
}

/// Review of PR 1266: a page with no sidebar row (Settings) does nothing on Alt+Up or Down.
#[gpui::test]
fn alt_arrows_do_nothing_from_a_page_without_a_row(cx: &mut TestAppContext) {
    let at = Route::SettingsPage("pilots".into());
    let (nova, vcx) = open(cx, at.clone());
    for k in ["alt-down", "alt-up", "alt-shift-down"] {
        vcx.simulate_keystrokes(k);
        frames(vcx);
        assert_eq!(route(&nova, vcx), at, "{k} from Settings");
    }
}

/// Contract change (owner, Nov 29: "Threads should be [above] people and people should be at the bottom"; from Nov 28
/// walk r3 People sat above Threads): Alt+Down reaches the threads before the people (DMs and group chats), in the
/// order they are drawn, People last.
#[gpui::test]
fn alt_down_reaches_threads_before_people(cx: &mut TestAppContext) {
    let (nova, vcx) = open(cx, Route::NewThread);
    let down = walk("alt-down", &nova, vcx);
    let at = |r: Route| down.iter().position(|x| *x == r).unwrap_or_else(|| panic!("{r:?} is a row: {down:?}"));
    let (channel, thread, person, group) = (at(Route::Channel("release-notes".into())), at(Route::Channel("launch-email".into())), at(Route::Dm("Priya Shah".into())), at(Route::Dm("group-launch".into())));
    assert!(channel < thread && thread < person && person < group, "Channels, Threads, People: {down:?}");
    let top = |sel: &'static str, vcx: &mut VisualTestContext| f32::from(vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel}")).origin.y);
    assert!(top("section-title-0", vcx) < top("section-title-1", vcx) && top("section-title-1", vcx) < top("direct-title", vcx), "the People head sits last, under Threads");
}
