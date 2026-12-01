//! Reviewer cases for 1040 (PR 1108): roomy Pilots rows, and Remove on a Pilot's page. The New Pilot stepper's cases
//! (Back on every step, a line per template) left with the stepper (ui-r4 finding 17): the one flow's Back is
//! `describe::tests::back_and_escape_keep_the_answers`.
//! Written from the done-when before reading the builder's tests.

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_data::sequence_core::teammates::Draft;
use nova_data::Api;
use nova_scenes::pages::settings::pilots::LIST_ROW_HEIGHT;
use nova_scenes::pages::settings::state::{self, Ui};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};
use std::sync::Arc;

fn boot(cx: &mut TestAppContext, tag: &str) -> Arc<Api> {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp(tag);
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
        state::ensure(cx);
        cx.global_mut::<Ui>().reload();
    });
    cx.update(|cx| nova_data::api(cx).unwrap())
}

fn count(api: &Api) -> usize {
    api.store.lock().unwrap().teammates().unwrap().len()
}

fn click(cx: &mut VisualTestContext, sel: &'static str) {
    let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn list_rows_are_64_with_a_hairline_between_and_long_names_fit(cx: &mut TestAppContext) {
    let api = boot(cx, "rev1108-list");
    let long = "WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW";
    for n in ["Ada", "Bo", long] {
        api.pilot_create(&Draft { name: n.into(), agent: "claude".into(), ..Default::default() }).unwrap();
    }
    cx.update(|cx| cx.global_mut::<Ui>().reload());
    let (_nova, cx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("pilots".into()), Chrome::Mac));
    cx.run_until_parked();
    // Contract change: every Settings list shares the kit's row height (was 64 here).
    assert_eq!(LIST_ROW_HEIGHT, nova_kit::controls::ITEM_H);
    let slugs: Vec<String> = cx.update(|_, cx| cx.global::<Ui>().real.as_ref().unwrap().lists.details.iter().map(|d| d.id.clone()).collect());
    let mut rows = vec![];
    for s in &slugs {
        let sel: &'static str = Box::leak(format!("pilot-{s}").into_boxed_str());
        if let Some(b) = cx.debug_bounds(sel) {
            rows.push((s.clone(), b));
        }
    }
    assert!(rows.len() >= 3, "rows drawn: {:?}", slugs);
    rows.sort_by(|a, b| a.1.top().partial_cmp(&b.1.top()).unwrap());
    let n = rows.len();
    for (i, (s, b)) in rows.iter().enumerate() {
        let h = f32::from(b.size.height);
        let rule = cx.debug_bounds(Box::leak(format!("pilot-{s}-rule").into_boxed_str()));
        // Contract change (Max, Nov 27 walk: "look at their settings, look how clean it is... match it thing for
        // thing"; reason-ref/09-settings): the list is one group card, every row a full 64 and no line between them.
        assert_eq!(h, 64.0, "row {s}");
        assert!(rule.is_none(), "no hairline under {s} inside the group card");
        if i + 1 < n {
            assert_eq!(rows[i + 1].1.top(), b.bottom(), "no gap under {s}");
        }
        // The title ends before the agent column.
        let title = cx.debug_bounds(Box::leak(format!("pilot-{s}-text").into_boxed_str())).unwrap();
        let col = cx.debug_bounds(Box::leak(format!("pilot-{s}-col-0").into_boxed_str())).unwrap();
        assert!(title.right() <= col.left(), "{s}: title {:?} runs into the column {:?}", title, col);
        assert!(title.top() >= b.top() && title.bottom() <= b.bottom(), "{s}: title inside the row");
    }
}

/// W9: a Pilot's page ends with Remove; it asks once, then the Pilot is gone from the store and the page returns
/// to the list. Cancelling (Escape) leaves it.
#[gpui::test]
fn the_pilot_page_removes_the_pilot_after_a_confirm(cx: &mut TestAppContext) {
    let api = boot(cx, "w9-remove");
    let mate = api.teammate_save(Draft { name: "Scout".into(), agent: "claude".into(), ..Draft::default() }, None, None).unwrap();
    cx.update(|cx| cx.global_mut::<Ui>().reload());
    let before = count(&api);
    let page = format!("pilots/{}", mate.id);
    // The Pilot page shows one part at a time (owner, Nov 19): Remove is under "Memory and tools". Contract change (Nov 25
    // walk): the page opens on How it runs, so the part is picked after arriving, as a person picks it.
    let (nova, cx) = cx.add_window_view(move |_, _| Nova::new(Route::SettingsPage(page.into()), Chrome::Mac));
    cx.run_until_parked();
    cx.update(|w, cx| {
        nova_scenes::pages::settings::pilots::show_detail_tab(1, cx);
        w.refresh();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("remove-pilot").is_some(), "the page offers Remove");
    scroll_to(cx, "remove-pilot");
    click(cx, "remove-pilot");
    assert!(cx.debug_bounds("remove-pilot-confirm-ok").is_some(), "Remove asks first");
    assert_eq!(count(&api), before, "asking removes nothing");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(count(&api), before, "Escape keeps the Pilot");
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
    let route = cx.update(|_, cx| nova.read(cx).route.clone());
    assert!(cx.debug_bounds("remove-pilot").is_some(), "the page is still drawn after Escape: {route:?}");
    scroll_to(cx, "remove-pilot");
    click(cx, "remove-pilot");
    click(cx, "remove-pilot-confirm-ok");
    assert_eq!(count(&api), before - 1, "the confirm removes the Pilot");
    assert_eq!(cx.update(|_, cx| nova.read(cx).route.clone()), Route::SettingsPage("pilots".into()));
}

/// Makes the window tall enough that `sel` sits inside it (a Pilot's page is longer than the test window).
fn scroll_to(cx: &mut VisualTestContext, sel: &'static str) {
    cx.simulate_resize(gpui::size(gpui::px(1920.), gpui::px(2400.)));
    cx.run_until_parked();
    let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} drawn"));
    assert!(f32::from(b.bottom()) < 2400.0, "{sel} in the tall window: {b:?}");
}
