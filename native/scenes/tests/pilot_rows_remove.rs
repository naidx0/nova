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
fn list_rows_are_the_kit_row_with_no_hairline_between_and_long_names_fit(cx: &mut TestAppContext) {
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
        // The list is one group card, no line between its rows. Contract change: every row is the kit's list-row
        // height (was 64), as every Settings list's rows are.
        assert_eq!(h, nova_kit::controls::ITEM_H, "row {s}");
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
    // The Pilot page shows one part at a time: Remove is under "Memory and tools". Contract change: the page opens
    // on How it runs, so the part is picked after arriving, as a person picks it.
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

/// At the narrowest window the agent column (agent and model) ends before the access words on the right, for every
/// access a Pilot can have; at the default width (the control) it is drawn whole.
#[gpui::test]
fn the_agent_column_ends_before_the_access_words_at_720(cx: &mut TestAppContext) {
    let api = boot(cx, "pilot-rows-720");
    for (n, p) in [("Ada", "full_autonomy"), ("Bo", "ask_first"), ("Cy", "read_only")] {
        let id = api.pilot_create(&Draft { name: n.into(), agent: "claude".into(), ..Default::default() }).unwrap().id;
        api.pilot_set(&id, &nova_data::serde_json::json!({ "permission": p })).unwrap();
    }
    cx.update(|cx| cx.global_mut::<Ui>().reload());
    let slugs: Vec<String> = cx.update(|cx| cx.global::<Ui>().real.as_ref().unwrap().lists.details.iter().map(|d| d.id.clone()).collect());
    let check = |cx: &mut TestAppContext, w: f32| {
        let (_nova, vcx) = cx.add_window_view(|_, _| {
            let mut n = Nova::new(Route::SettingsPage("pilots".into()), Chrome::Mac);
            n.settings_sheet = true;
            n
        });
        vcx.simulate_resize(gpui::size(gpui::px(w), gpui::px(nova_kit::units::WINDOW_H)));
        for _ in 0..3 {
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx)
            });
            vcx.run_until_parked();
        }
        let mut rows = 0;
        for s in &slugs {
            let leak = |x: String| -> &'static str { Box::leak(x.into_boxed_str()) };
            let (Some(agent), Some(right)) = (vcx.debug_bounds(leak(format!("pilot-agent-{s}"))), vcx.debug_bounds(leak(format!("pilot-{s}-right")))) else { continue };
            rows += 1;
            // Where the agent has its column, the column ends before the access words; where it has none (the logo
            // alone, among the controls on the right), it is inside those controls, before the words.
            match vcx.debug_bounds(leak(format!("pilot-{s}-col-0"))) {
                Some(cell) => {
                    let seen = f32::from(agent.right().min(cell.right()));
                    assert!(seen <= f32::from(right.left()), "{w}: {s}'s agent column ends at {seen}, past the access words at {:?}", right.left());
                }
                None => assert!(agent.left() >= right.left() && agent.right() <= right.right(), "{w}: {s}'s logo among the controls: {agent:?} in {right:?}"),
            }
        }
        assert!(rows >= 3, "{w}: the rows are drawn");
    };
    check(cx, 720.);
    check(cx, nova_kit::units::WINDOW_W);
}

/// Every row says which agent its Pilot runs on at every width and text size: at the narrowest window the agent's logo
/// is drawn whole (12 wide) inside its row, apart from the access words; at the default width (the control) the name
/// and the model are drawn whole beside it.
#[gpui::test]
fn every_row_shows_its_agent_whole_at_720_at_every_text_size(cx: &mut TestAppContext) {
    use nova_kit::typeface::TextSize;
    let api = boot(cx, "pilot-rows-logo");
    for (n, p) in [("Ada", "full_autonomy"), ("Bo", "ask_first"), ("Cy", "read_only")] {
        let id = api.pilot_create(&Draft { name: n.into(), agent: "claude".into(), ..Default::default() }).unwrap().id;
        api.pilot_set(&id, &nova_data::serde_json::json!({ "permission": p })).unwrap();
    }
    cx.update(|cx| cx.global_mut::<Ui>().reload());
    let slugs: Vec<String> = cx.update(|cx| cx.global::<Ui>().real.as_ref().unwrap().lists.details.iter().map(|d| d.id.clone()).collect());
    let leak = |x: String| -> &'static str { Box::leak(x.into_boxed_str()) };
    let open = |cx: &mut TestAppContext, w: f32| -> VisualTestContext {
        let (_nova, vcx) = cx.add_window_view(|_, _| {
            let mut n = Nova::new(Route::SettingsPage("pilots".into()), Chrome::Mac);
            n.settings_sheet = true;
            n
        });
        vcx.simulate_resize(gpui::size(gpui::px(w), gpui::px(nova_kit::units::WINDOW_H)));
        for _ in 0..3 {
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx)
            });
            vcx.run_until_parked();
        }
        VisualTestContext::from_window(vcx.update(|w, _| w.window_handle()), cx)
    };
    for size in [TextSize::Small, TextSize::Default, TextSize::Large] {
        cx.update(|cx| nova_kit::theme::set_text_size(size, cx));
        let mut vcx = open(cx, 720.);
        let mut rows = 0;
        for s in &slugs {
            let Some(row) = vcx.debug_bounds(leak(format!("pilot-{s}"))) else { continue };
            rows += 1;
            let logo = vcx.debug_bounds(leak(format!("pilot-{s}-logo"))).unwrap_or_else(|| panic!("{size:?}: {s}'s agent logo drawn"));
            assert!((f32::from(logo.size.width) - 12.).abs() < 0.5, "{size:?}: {s}'s logo whole: {logo:?}");
            assert!(logo.left() >= row.left() && logo.right() <= row.right(), "{size:?}: {s}'s logo inside its row: {logo:?} in {row:?}");
            // A box that cuts what overflows it still reports what it holds at full size: the logo must sit inside the
            // cell that holds it (the agent column, or the controls on the right), or it is cut away.
            let within = |b: Option<gpui::Bounds<gpui::Pixels>>| b.is_some_and(|c| logo.left() >= c.left() - gpui::px(0.5) && logo.right() <= c.right() + gpui::px(0.5));
            let cell = vcx.debug_bounds(leak(format!("pilot-{s}-col-0")));
            let right = vcx.debug_bounds(leak(format!("pilot-{s}-right")));
            assert!(within(cell) || within(right), "{size:?}: {s}'s logo shows whole in its cell: {logo:?}, column {cell:?}, controls {right:?}");
            let title = vcx.debug_bounds(leak(format!("pilot-{s}-text"))).expect("the title");
            assert!(logo.left() >= title.right(), "{size:?}: {s}'s logo clear of its name: {logo:?} after {title:?}");
        }
        assert!(rows >= 3, "{size:?}: the rows are drawn");
    }
    cx.update(|cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
    let mut vcx = open(cx, nova_kit::units::WINDOW_W);
    let words = {
        let ((), w) = nova_kit::typeface::words_in(|| vcx.update(|w, cx| { w.refresh(); w.draw(cx).clear(cx) }));
        w.into_iter().map(|s| s.to_string()).collect::<Vec<_>>()
    };
    assert!(words.iter().filter(|w| *w == "Claude Code").count() >= 3, "control: the agent's name whole at the default width: {words:?}");
}
