//! Reviewer tests for PR 1184 (ticket 1048). Written from the done-when, not from the builder's tests.

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_shell::{Chrome, Route};

use crate::pages::factory::{self, View};
use crate::pages::home::{self, HomeState, Preset};

fn click(cx: &mut VisualTestContext, sel: &'static str) {
    let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
    cx.run_until_parked();
}

/// R1: the board's "N need you" alert with no ticket in the Needs column (the person's waiting items are chats, not
/// tickets) must land on Mission Control's Needs you, not on Home's empty start page.
#[gpui::test]
fn board_alert_without_a_ticket_opens_needs_you(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(factory::scene(factory::Preset::Board), Chrome::Mac));
    cx.run_until_parked();
    cx.update(|w, cx| {
        factory::update(w, cx, |s| {
            s.tickets.retain(|t| t.column() != Some(factory::data::Column::Needs));
            s.waiting = Some(2);
        })
    });
    cx.run_until_parked();
    click(cx, "factory-waiting-open");
    let route = cx.update(|_, cx| nova.read(cx).route.clone());
    let view = cx.update(|_, cx| factory::state(cx).view);
    assert_eq!((route, view), (Route::Factory, View::Needs), "the alert opens what waits");
}

/// R2: the sidebar's waiting count sits where Needs you is. Contract change (docs/sidebar-clean-plan.md slice 1, owner
/// Nov 20 2026): Needs you moved from Mission Control to Home, so the count (drawn as the one light) is Home's.
#[gpui::test]
fn the_sidebar_count_is_on_home(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(Route::Home, Chrome::Mac));
    cx.run_until_parked();
    let meta = |r: Route, cx: &mut VisualTestContext| nova.read_with(cx, |n, _| n.model.nav.iter().find(|i| i.route == r).and_then(|i| i.meta.clone()).map(|m| m.to_string()));
    assert!(meta(Route::Home, cx).is_some(), "Home carries the count");
    assert_eq!(meta(Route::Factory, cx), None, "Mission Control lists nothing waiting");
}

/// R3 (529, deleted by the PR): Needs you and Running now share Mission Control's one column; the waiting rows' last
/// actions end where Running's Stop buttons end.
#[gpui::test]
fn needs_you_actions_end_where_running_stops_end(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let route = home::scene(Preset::Control);
    let (_v, cx) = cx.add_window_view(move |_, _| crate::Nova::new(route, Chrome::Mac));
    cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(1600.)));
    cx.run_until_parked();
    let s = cx.update(|_, cx| cx.global::<HomeState>().clone());
    let stops: Vec<f32> = (0..s.pilots.len()).filter_map(|i| cx.debug_bounds(Box::leak(format!("run-stop-{i}").into_boxed_str())).map(|b| f32::from(b.right()))).collect();
    assert!(!stops.is_empty(), "a Stop");
    let edge = stops[0];
    let mut rows = 0;
    for w in &s.waiting {
        let r = w
            .actions
            .iter()
            .filter(|a| !matches!(a.id.as_ref(), "decline" | "dismiss" | "deny"))
            .filter_map(|a| cx.debug_bounds(Box::leak(format!("wait-{}-{}", w.id, a.id).into_boxed_str())).map(|b| f32::from(b.right())))
            .reduce(f32::max);
        if let Some(r) = r {
            rows += 1;
            assert!((r - edge).abs() <= 1.0, "{} ends at {r}, Stop at {edge}", w.id);
        }
    }
    assert!(rows >= 2, "rows drawn: {rows}");
}

/// R4: a send from Home's composer makes a thread and opens it; a draft typed on Home survives a trip to Mission
/// Control and back.
#[gpui::test]
fn homes_composer_keeps_a_draft_and_a_send_opens_the_thread(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
        // A send from Home starts an agent thread (Max, Nov 22 walk): the repo's fake CLIs answer.
        nova_data::install(nova_data::testing::boot_fakes("rev1184-send"), cx);
            crate::chat::real::add_test_provider(cx);
        crate::pages::settings::clis::set(
            cx,
            vec![crate::pages::settings::clis::Cli {
                kind: "codex".into(),
                name: "Codex".into(),
                path: Some(std::path::PathBuf::from("/x/codex")),
                version: None,
                sign_in: crate::pages::settings::clis::SignIn::SignedOut,
                account: None,
                env: vec![],
                cwd: None,
                install: None,
            }],
        );
    });
    cx.executor().allow_parking();
    let (nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(Route::Home, Chrome::Mac));
    vcx.run_until_parked();
    let view = vcx.update(|_, cx| crate::chat::thread("new", cx));
    let composer = vcx.update(|_, cx| view.read(cx).composer.clone());
    vcx.update(|_, cx| composer.update(cx, |c, cx| c.set_text("half a thought", cx)));
    vcx.update(|w, cx| nova_shell::navigate(Route::Factory, w, cx));
    vcx.run_until_parked();
    vcx.update(|w, cx| nova_shell::navigate(Route::Home, w, cx));
    vcx.run_until_parked();
    assert_eq!(vcx.update(|_, cx| nova.read(cx).route.clone()), Route::Home);
    let shown = vcx.update(|_, cx| crate::chat::thread("new", cx).read(cx).composer.read(cx).text(cx));
    assert_eq!(shown, "half a thought", "the draft is kept");
    vcx.update(|_, cx| {
        composer.update(cx, |c, cx| {
            c.set_text("Draft a plan for the next release", cx);
            c.send(cx);
        })
    });
    vcx.run_until_parked();
    let route = vcx.update(|_, cx| nova.read(cx).route.clone());
    assert!(matches!(route, Route::Channel(_)), "the send opens the new thread: {route:?}");
}

/// R5 (review item 3): a note with no thread or peer (a held notice, a routine question with no thread) opens Mission
/// Control's Needs you, not Home's empty start page.
#[test]
fn a_note_with_no_thread_opens_needs_you() {
    let n = serde_json::json!({ "title": "Routine question", "at": 0, "read": false, "target": {} });
    let (note, _) = crate::pages::foundations::notifications::note_of(&n, &[], None);
    assert_eq!(format!("{:?}", note.act), "Needs");
}
