//! Automations state and navigation, driven through a real window (TestAppContext): clicks land on
//! the drawn elements by their debug selectors, text goes through the platform input handler.

use gpui::{Entity, Focusable, Modifiers, TestAppContext, VisualTestContext};
use nova_shell::{Chrome, Route};

use super::data::{RunStatus, Trigger, TriggerKind};
use super::store::{store, Store};
use super::View;
use crate::Nova;

#[test]
fn view_paths_round_trip() {
    for v in [
        View::List,
        View::Table,
        View::Templates,
        View::Draft,
        View::Describe,
        View::New { kind: TriggerKind::Git, picker: false },
        View::New { kind: TriggerKind::Schedule, picker: true },
        View::Detail("morning-brief".into()),
        View::Run("site-check".into(), 1),
    ] {
        assert_eq!(View::parse(&v.path()), v);
    }
    assert_eq!(View::parse("new/nope"), View::List);
    assert_eq!(View::parse("run/x/abc"), View::List);
    assert_eq!(View::parse("whatever"), View::List);
    assert_eq!(super::route(""), Route::Automations);
    assert_eq!(super::route("table"), Route::Automation("table".into()));
}

fn open<'a>(cx: &'a mut TestAppContext, path: &str) -> (Entity<Nova>, Entity<Store>, &'a mut VisualTestContext) {
    cx.update(nova_kit::theme::init);
    let route = super::route(path);
    let (nova, cx) = cx.add_window_view(move |_, _| Nova::new(route, Chrome::Mac));
    cx.run_until_parked();
    let s = cx.update(|_, cx| store(cx));
    cx.run_until_parked();
    (nova, s, cx)
}

fn route(nova: &Entity<Nova>, cx: &mut VisualTestContext) -> Route {
    nova.read_with(cx, |n, _| n.route.clone())
}

fn click(cx: &mut VisualTestContext, sel: &'static str) {
    cx.run_until_parked();
    let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is not drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
    cx.run_until_parked();
}

fn drawn(cx: &mut VisualTestContext, sel: &'static str) -> bool {
    cx.run_until_parked();
    cx.debug_bounds(sel).is_some()
}

fn type_into(cx: &mut VisualTestContext, field: Entity<nova_kit::controls::TextField>, text: &str) {
    cx.update(|window, cx| {
        let h = field.read(cx).focus_handle(cx);
        window.focus(&h, cx);
    });
    cx.run_until_parked();
    cx.simulate_input(text);
    cx.run_until_parked();
}

#[gpui::test]
fn a_row_opens_its_detail_and_its_toggle_does_not(cx: &mut TestAppContext) {
    let (nova, s, cx) = open(cx, "");
    assert!(!s.read_with(cx, |s, _| s.item("weekly-traffic-digest").unwrap().enabled));
    click(cx, "auto-list-on-weekly-traffic-digest");
    assert!(s.read_with(cx, |s, _| s.item("weekly-traffic-digest").unwrap().enabled), "the toggle turned it on");
    assert_eq!(route(&nova, cx), Route::Automations, "the toggle did not open the row");
    click(cx, "auto-row-morning-brief");
    assert_eq!(route(&nova, cx), Route::Automation("detail/morning-brief".into()));
}

#[gpui::test]
fn the_table_lists_every_automation_and_opens_them(cx: &mut TestAppContext) {
    let (nova, s, cx) = open(cx, "table");
    let ids: Vec<String> = s.read_with(cx, |s, _| s.items.iter().map(|a| a.id.clone()).collect());
    assert_eq!(ids.len(), 9);
    // The list's rows have room now (owner 00:54Z), so the table opens below the test window's fold: scroll to it as
    // a person would before clicking its row.
    let at = cx.debug_bounds("auto-row-morning-brief").unwrap().center();
    cx.simulate_event(gpui::ScrollEvent { position: at, delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-900.))), modifiers: Modifiers::none(), touch_phase: gpui::TouchPhase::Moved, source: Default::default() });
    click(cx, "auto-trow-uptime-alert");
    assert_eq!(route(&nova, cx), Route::Automation("detail/uptime-alert".into()));
}

/// R10i (review 10): the table sorts by any column (rising, falling, then the person's order) and filters by Pilot.
#[test]
fn the_table_sorts_by_a_column_and_filters_by_pilot() {
    use super::list::{next_sort, table_rows, TableView, COLS};
    use super::data::Source;
    let items: Vec<super::data::Automation> = super::data::Fixtures.automations();
    assert!(items.len() >= 3, "control: the sample has routines to sort");
    let names = |v: &TableView| table_rows(&items, v).into_iter().map(|a| a.name.to_lowercase()).collect::<Vec<_>>();
    let mut want = names(&TableView::default());
    assert_eq!(want.len(), items.len(), "no sort, no filter: every routine in the person's order");
    want.sort();
    let name = COLS.iter().position(|(_, n)| *n == "Name").unwrap();
    assert_eq!(names(&TableView { sort: Some((name, false)), pilot: None }), want, "Name rising");
    want.reverse();
    assert_eq!(names(&TableView { sort: Some((name, true)), pilot: None }), want, "Name falling");
    assert_eq!(next_sort(None, name), Some((name, false)));
    assert_eq!(next_sort(Some((name, false)), name), Some((name, true)));
    assert_eq!(next_sort(Some((name, true)), name), None, "a third press is the person's order again");
    assert_eq!(next_sort(Some((name, true)), 3), Some((3, false)), "another column starts rising");
    let pilot = items[0].runner.name().to_string();
    let only = table_rows(&items, &TableView { sort: None, pilot: Some(pilot.clone()) });
    assert!(!only.is_empty() && only.iter().all(|a| a.runner.name().as_ref() == pilot), "only {pilot}'s");
    assert!(only.len() < items.len(), "control: the filter drops someone's routines");
    // Last sorts by when the newest run started; a routine never run is the oldest.
    let mut ran = items.clone();
    for (i, a) in ran.iter_mut().enumerate() {
        a.runs.truncate(1);
        if let Some(r) = a.runs.first_mut() {
            r.at = i as i64;
        }
    }
    let last = COLS.iter().position(|(_, n)| *n == "Last").unwrap();
    let ats: Vec<i64> = table_rows(&ran, &TableView { sort: Some((last, true)), pilot: None }).iter().map(|a| a.runs.first().map_or(i64::MIN, |r| r.at)).collect();
    assert!(ats.windows(2).all(|w| w[0] >= w[1]), "newest first: {ats:?}");
}

#[gpui::test]
fn a_press_on_a_table_head_sorts_the_rows(cx: &mut TestAppContext) {
    let (_nova, s, cx) = open(cx, "table");
    let mut want: Vec<(String, String)> = s.read_with(cx, |s, _| s.items.iter().map(|a| (a.name.to_lowercase(), a.id.clone())).collect());
    want.sort();
    let at = cx.debug_bounds("auto-row-morning-brief").unwrap().center();
    cx.simulate_event(gpui::ScrollEvent { position: at, delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-900.))), modifiers: Modifiers::none(), touch_phase: gpui::TouchPhase::Moved, source: Default::default() });
    click(cx, "auto-thead-Name");
    assert!(drawn(cx, "auto-thead-Name-asc"), "the head says it sorts, rising");
    let tops: Vec<f32> = want.iter().map(|(_, id)| f32::from(cx.debug_bounds(format!("auto-trow-{id}").leak()).unwrap().top())).collect();
    assert!(tops.windows(2).all(|w| w[0] < w[1]), "the rows stand in name order: {tops:?}");
    click(cx, "auto-thead-Name-asc");
    assert!(drawn(cx, "auto-thead-Name-desc"), "a second press falls");
    assert!(drawn(cx, "auto-table-pilot"), "the Pilot filter stands over the table");
    cx.update(|_, cx| cx.set_global(super::list::TableView::default()));
}

/// One list (owner, Nov 5): no List / Table switch that swaps the page; the table folds open under the list, which
/// stays drawn above it, and folds away again.
#[gpui::test]
fn the_table_folds_under_the_one_list(cx: &mut TestAppContext) {
    let (nova, _s, cx) = open(cx, "");
    assert!(!drawn(cx, "auto-view"), "no List / Table switch in the header");
    assert!(drawn(cx, "auto-row-morning-brief") && !drawn(cx, "auto-trow-morning-brief"), "the list, the table folded");
    let list_row = cx.debug_bounds("auto-row-morning-brief").unwrap();
    click(cx, "auto-table-toggle");
    assert_eq!(route(&nova, cx), Route::Automations, "the same page, not a second one");
    assert!(drawn(cx, "auto-trow-morning-brief"), "the table opens");
    assert_eq!(cx.debug_bounds("auto-row-morning-brief"), Some(list_row), "the list stays where it was");
    let fold = cx.debug_bounds("auto-table-toggle").unwrap();
    assert!(cx.debug_bounds("auto-trow-morning-brief").unwrap().top() > fold.bottom(), "under the list's fold");
    click(cx, "auto-table-toggle");
    assert!(!drawn(cx, "auto-trow-morning-brief"), "and folds away");
}

#[gpui::test]
fn the_more_menu_deletes_a_row(cx: &mut TestAppContext) {
    let (_nova, s, cx) = open(cx, "");
    click(cx, "auto-more-morning-brief");
    let open = |cx: &mut VisualTestContext| cx.update(|_, cx| nova_kit::overlays::is_open("auto-more-morning-brief-menu", cx));
    assert!(open(cx), "the menu opened in the overlay layer");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(!open(cx), "Escape closes it");
    assert!(s.read_with(cx, |s, _| s.item("morning-brief").is_some()));
    click(cx, "auto-more-morning-brief");
    // Up from nothing lands on the last row, Delete; Enter picks it and it asks once.
    cx.simulate_keystrokes("up enter");
    cx.run_until_parked();
    assert!(!open(cx), "the menu closed");
    assert!(cx.update(|_, cx| nova_kit::overlays::is_open(super::list::DELETE, cx)), "Delete asks first");
    assert!(s.read_with(cx, |s, _| s.item("morning-brief").is_some()), "nothing is gone before the yes");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(s.read_with(cx, |s, _| s.item("morning-brief").is_none()));
}

#[gpui::test]
fn a_right_click_opens_the_rows_actions_and_rows_drag_into_a_new_order(cx: &mut TestAppContext) {
    use gpui::{point, px, MouseButton};
    let (nova, s, cx) = open(cx, "");
    let ids = |cx: &mut VisualTestContext| {
        let mut items = s.read_with(cx, |s, _| s.items.clone());
        let o = cx.update(|_, cx| cx.try_global::<super::list::Order>().cloned().unwrap_or_default());
        super::list::ordered(&mut items, &o);
        items.into_iter().filter(|a| a.group == items_group(&s, cx)).map(|a| a.id).collect::<Vec<_>>()
    };
    fn items_group(s: &Entity<Store>, cx: &mut VisualTestContext) -> super::data::Group {
        s.read_with(cx, |s, _| s.item("morning-brief").unwrap().group)
    }
    let p = cx.debug_bounds("auto-row-morning-brief").unwrap().center();
    cx.simulate_mouse_move(p, None, Modifiers::none());
    cx.simulate_mouse_down(p, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(p, MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
    assert!(cx.update(|_, cx| nova_kit::overlays::is_open(super::list::ROW_MENU, cx)), "a right-click opens the row's menu");
    click(cx, "auto-row-menu-open");
    assert_eq!(route(&nova, cx), Route::Automation("detail/morning-brief".into()), "Open opens it");

    let (nova, _s2, cx) = (nova, s.clone(), cx);
    nova.update(cx, |v, cx| {
        v.route = Route::Automations;
        cx.notify();
    });
    cx.run_until_parked();
    let before = ids(cx);
    assert!(before.len() >= 2, "the group has rows to reorder: {before:?}");
    let (a, b) = (before[0].clone(), before[1].clone());
    let from = cx.debug_bounds(Box::leak(format!("auto-row-{a}").into_boxed_str())).unwrap().center();
    let to = cx.debug_bounds(Box::leak(format!("auto-row-{b}").into_boxed_str())).unwrap().center();
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(point(from.x, from.y + px(10.)), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    let after = ids(cx);
    assert_eq!((after[0].as_str(), after[1].as_str()), (b.as_str(), a.as_str()), "the first row moved below the second");
    assert_eq!(route(&nova, cx), Route::Automations, "a drag is not a click");
}

#[gpui::test]
fn trigger_chips_switch_the_card_and_keep_the_name(cx: &mut TestAppContext) {
    let (nova, s, cx) = open(cx, "new/schedule");
    assert!(drawn(cx, "auto-day-0"));
    click(cx, "auto-trigger-seg2");
    assert_eq!(route(&nova, cx), Route::Automation("new/git".into()));
    assert!(!drawn(cx, "auto-day-0"), "the schedule card is gone");
    assert!(drawn(cx, "auto-ev-0"), "the git card is drawn");
    assert_eq!(s.read_with(cx, |s, cx| s.form.name.read(cx).text().to_string()), "Site check");
    // Events toggle; with none picked, Create explains in one line and stays.
    click(cx, "auto-ev-0");
    click(cx, "auto-ev-1");
    assert_eq!(s.read_with(cx, |s, _| s.form.git.events), [false; 4]);
    click(cx, "auto-create");
    assert_eq!(route(&nova, cx), Route::Automation("new/git".into()));
    assert_eq!(s.read_with(cx, |s, cx| s.error(TriggerKind::Git, super::data::Field::Events, cx)), Some("Pick an event"));
    click(cx, "auto-ev-2");
    assert_eq!(s.read_with(cx, |s, cx| s.error(TriggerKind::Git, super::data::Field::Events, cx)), None, "errors follow edits");
}

#[gpui::test]
fn create_validates_then_saves_a_schedule(cx: &mut TestAppContext) {
    let (nova, s, cx) = open(cx, "new/schedule");
    let name = s.read_with(cx, |s, _| s.form.name.clone());
    name.update(cx, |f, cx| f.set_text("", cx));
    for sel in ["auto-day-0", "auto-day-1", "auto-day-2", "auto-day-3", "auto-day-4"] {
        click(cx, sel);
    }
    assert_eq!(s.read_with(cx, |s, _| s.form.schedule.days), [false; 7]);
    click(cx, "auto-create");
    assert_eq!(route(&nova, cx), Route::Automation("new/schedule".into()), "invalid forms stay");
    let errs = s.read_with(cx, |s, cx| s.errors(TriggerKind::Schedule, cx));
    assert_eq!(errs.iter().map(|e| e.1).collect::<Vec<_>>(), vec!["Add a name", "Pick at least one day"]);
    type_into(cx, name, "Standup notes");
    click(cx, "auto-day-0");
    click(cx, "auto-create");
    assert_eq!(route(&nova, cx), Route::Automation("detail/standup-notes".into()));
    let a = s.read_with(cx, |s, _| s.item("standup-notes").cloned()).expect("created");
    assert_eq!(a.trigger.summary(), format!("Mondays {}", nova_kit::platform::clock(9, 0)));
    assert!(a.enabled);
}

#[gpui::test]
fn specific_days_is_a_toggle_then_day_pills(cx: &mut TestAppContext) {
    let (_nova, s, cx) = open(cx, "new/schedule");
    assert!(drawn(cx, "auto-day-0"), "the sample runs on weekdays: the pills show");
    click(cx, "auto-some-days");
    assert_eq!(s.read_with(cx, |s, _| s.form.schedule.days), [true; 7], "off is every day");
    assert!(!drawn(cx, "auto-day-0"), "no pills while it runs every day");
    click(cx, "auto-some-days");
    assert_eq!(s.read_with(cx, |s, _| s.form.schedule.days), [true, true, true, true, true, false, false], "on starts from the weekdays");
    assert!(drawn(cx, "auto-day-6"));
    click(cx, "auto-day-6");
    assert!(s.read_with(cx, |s, _| s.form.schedule.days[6]), "a pill picks its day");
}

/// Owner, 19:57Z: the automation editor's font spacing. The time sets its digits in mono and "AM" in Inter, as the
/// reference's clock times do, never one whole mono line; the days sit in a labelled "On" row.
#[gpui::test]
fn the_time_reads_in_the_mixed_face(cx: &mut TestAppContext) {
    let (_nova, _s, cx) = open(cx, "new/schedule");
    assert!(drawn(cx, "auto-at-text-timed"), "the At value is set like the reference's clock times");
    assert!(!drawn(cx, "auto-at-text-mono"), "not one whole mono line");
}

#[gpui::test]
fn the_icon_picker_filters_picks_and_closes(cx: &mut TestAppContext) {
    let (nova, s, cx) = open(cx, "new/schedule/icon");
    assert!(drawn(cx, "auto-icon-sun"));
    let search = s.read_with(cx, |s, _| s.icon_search.clone());
    type_into(cx, search, "git");
    assert!(!drawn(cx, "auto-icon-sun"), "search hides the others");
    assert!(drawn(cx, "auto-icon-git-branch"));
    click(cx, "auto-icon-git-branch");
    assert_eq!(s.read_with(cx, |s, _| s.form.icon), "git-branch");
    assert_eq!(route(&nova, cx), Route::Automation("new/schedule".into()));
    assert_eq!(s.read_with(cx, |s, cx| s.icon_search.read(cx).text().to_string()), "", "the search resets");
}

/// T33: New opens the describe box first; the templates are one link under it.
#[gpui::test]
fn new_opens_the_describe_box_and_templates_are_a_link(cx: &mut TestAppContext) {
    let (nova, _s, cx) = open(cx, "");
    click(cx, "auto-new");
    assert_eq!(route(&nova, cx), Route::Automation("describe".into()), "New routes to the describe box");
    assert!(drawn(cx, "auto-describe-hint"), "the describe pill is on the page");
    click(cx, "auto-from-template");
    assert_eq!(route(&nova, cx), Route::Automation("templates".into()), "Start from a template opens the gallery");
}

/// T34: every text field on the automations pages is a pill input.
#[gpui::test]
fn every_automations_text_field_is_a_pill(cx: &mut TestAppContext) {
    let (_nova, s, cx) = open(cx, "");
    let fields = s.read_with(cx, |s, _| {
        vec![
            s.describe.clone(),
            s.ask.clone(),
            s.refine.clone(),
            s.icon_search.clone(),
            s.form.name.clone(),
            s.form.filter.clone(),
            s.form.branches.clone(),
            s.form.address.clone(),
            s.form.subject.clone(),
            s.form.input_label.clone(),
            s.form.prompt.clone(),
        ]
    });
    for f in fields {
        assert!(f.read_with(cx, |f, _| f.is_pill()), "{} reports the pill style", f.read_with(cx, |f, _| f.placeholder().to_string()));
    }
}

/// T40: a question about an automation renders an answer card under the ask field.
#[gpui::test]
fn asking_about_an_automation_shows_an_answer_card(cx: &mut TestAppContext) {
    let (_nova, s, cx) = open(cx, "detail/site-check");
    assert!(drawn(cx, "auto-ask"), "the direct ask field is on the page");
    // Review 10 (no doubled UI): the placeholder names the field, so nothing sits over it saying the same words.
    let (block, field) = (cx.debug_bounds("auto-ask-block").expect("the ask block"), cx.debug_bounds("auto-ask").expect("the field"));
    assert_eq!(block.top(), field.top(), "the field is the first thing in its block, with no label over it");
    assert!(!drawn(cx, "auto-answer"));
    let ask = s.read_with(cx, |s, _| s.ask.clone());
    assert_eq!(ask.read_with(cx, |f, _| f.placeholder().to_string()), "Ask about this routine");
    type_into(cx, ask.clone(), "Where does it run?");
    assert_eq!(ask.read_with(cx, |f, _| f.text().to_string()), "Where does it run?");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(s.read_with(cx, |s, _| s.answer.is_some()), "the question was answered");
    assert!(drawn(cx, "auto-answer"), "the answer is a card");
}

#[gpui::test]
fn templates_filter_and_fill_the_form(cx: &mut TestAppContext) {
    let (nova, s, cx) = open(cx, "templates");
    assert!(drawn(cx, "auto-tpl-0"));
    click(cx, "auto-tf-2");
    assert_eq!(s.read_with(cx, |s, _| s.template_filter), 2);
    assert!(!drawn(cx, "auto-tpl-0"), "Morning brief is a brief, not coding");
    assert!(drawn(cx, "auto-tpl-2"));
    click(cx, "auto-tpl-2");
    assert_eq!(route(&nova, cx), Route::Automation("new/git".into()));
    assert_eq!(s.read_with(cx, |s, cx| s.form.name.read(cx).text().to_string()), "Review pull requests");
    assert_eq!(s.read_with(cx, |s, _| s.form.icon), "git-pull-request");
}

#[gpui::test]
fn a_sentence_becomes_a_draft_that_turns_on(cx: &mut TestAppContext) {
    let (nova, s, cx) = open(cx, "");
    let describe = s.read_with(cx, |s, _| s.describe.clone());
    type_into(cx, describe, "Review every pull request in website");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(route(&nova, cx), Route::Automation("draft".into()));
    let (n, kind) = s.read_with(cx, |s, _| {
        let d = s.draft.as_ref().expect("draft");
        (d.messages.len(), d.card.trigger.kind())
    });
    assert_eq!((n, kind), (2, TriggerKind::Git));
    let refine = s.read_with(cx, |s, _| s.refine.clone());
    type_into(cx, refine.clone(), "Only on the main branch");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(s.read_with(cx, |s, _| s.draft.as_ref().unwrap().messages.len()), 4);
    assert_eq!(refine.read_with(cx, |f, _| f.text().to_string()), "", "the composer clears");
    click(cx, "auto-draft-on");
    let id = "review-every-pull-request-2";
    assert_eq!(route(&nova, cx), Route::Automation(format!("detail/{id}").into()));
    assert!(s.read_with(cx, |s, _| s.item(id).is_some_and(|a| a.enabled && matches!(a.trigger, Trigger::Git(_)))));
    assert!(s.read_with(cx, |s, _| s.draft.is_none()));
}

#[gpui::test]
fn webhook_secret_rotates_and_the_url_copies(cx: &mut TestAppContext) {
    let (_nova, s, cx) = open(cx, "new/webhook");
    let before = s.read_with(cx, |s, _| s.form.webhook.secret.clone());
    click(cx, "auto-rotate");
    let after = s.read_with(cx, |s, _| s.form.webhook.secret.clone());
    assert_ne!(before, after);
    assert!(after.starts_with("whsec_"));
    click(cx, "auto-copy-url");
    assert_eq!(cx.read_from_clipboard().and_then(|c| c.text()).as_deref(), Some("https://hooks.example.com/harbor/7f2a"));
    assert!(s.read_with(cx, |s, _| s.copied));
    cx.executor().advance_clock(std::time::Duration::from_millis(1600));
    cx.run_until_parked();
    assert!(!s.read_with(cx, |s, _| s.copied), "the check reverts to the copy icon");
}

#[gpui::test]
fn detail_runs_now_and_opens_a_run(cx: &mut TestAppContext) {
    let (nova, s, cx) = open(cx, "detail/site-check");
    click(cx, "auto-run-1");
    assert_eq!(route(&nova, cx), Route::Automation("run/site-check/1".into()));
    nova.update(cx, |n, cx| {
        n.route = Route::Automation("detail/site-check".into());
        cx.notify();
    });
    click(cx, "auto-run-now");
    let (n, first, total) = s.read_with(cx, |s, _| {
        let a = s.item("site-check").unwrap();
        (a.runs.len(), a.runs[0].status, a.runs_total)
    });
    assert_eq!((n, first, total), (6, RunStatus::Running, 32));
}

/// Owner, 00:54Z: the Automations list is bunched (more room in the cards, more than two rows at once) and the
/// Ctrl+K hint in the describe bar is not nice. Rows are 56 tall with the name and its trigger apart, the bar is a
/// touch bigger, the hint is quiet small text with no box, and a 864 window still shows well over two rows.
#[gpui::test]
fn the_list_has_room_and_the_hint_is_quiet(cx: &mut TestAppContext) {
    let (_n, _s, cx) = open(cx, "");
    let row = cx.debug_bounds("auto-row-morning-brief").expect("a row drawn");
    assert!(f32::from(row.size.height) >= 55., "rows have room: {row:?}");
    let hint = cx.debug_bounds("auto-describe-hint").expect("the hint drawn");
    assert!(f32::from(hint.size.height) <= 16., "the hint is small text, not a 20 px key box: {hint:?}");
    assert!(super::widgets::PILL_H >= 50.);
    let window_h = f32::from(cx.update(|w, _| w.viewport_size().height));
    let shown = ["morning-brief", "weekly-traffic-digest", "nightly-factory-run", "site-check", "uptime-alert"]
        .iter()
        .filter_map(|id| cx.debug_bounds(Box::leak(format!("auto-row-{id}").into_boxed_str())))
        .filter(|b| f32::from(b.bottom()) <= window_h)
        .count();
    assert!(shown >= 3, "more than two rows at once: {shown}");
}

#[gpui::test]
fn the_automations_crumb_goes_back_to_the_list(cx: &mut TestAppContext) {
    let (nova, _s, cx) = open(cx, "detail/morning-brief");
    click(cx, "header-crumb-back");
    assert_eq!(route(&nova, cx), Route::Automations, "detail");
    nova.update(cx, |n, cx| {
        n.route = super::route("new/schedule");
        cx.notify();
    });
    click(cx, "header-crumb-back");
    assert_eq!(route(&nova, cx), Route::Automations, "the form");
}

#[gpui::test]
fn check_failed_on_a_git_automation_opens_the_failing_run(cx: &mut TestAppContext) {
    let (nova, s, cx) = open(cx, "");
    let id = s.update(cx, |s, cx| {
        let runs = s.items.iter().find(|a| !a.runs.is_empty()).expect("a sample routine with runs").runs.clone();
        let a = s.items.iter_mut().find(|a| a.id == "morning-brief").expect("the first row");
        a.runs = runs;
        a.trigger = Trigger::Git(super::data::Git { repo: "harbor/website".into(), events: [false, true, false, false], branches: "main".into() });
        a.runs[0].status = RunStatus::Failed;
        cx.notify();
        a.id.clone()
    });
    cx.update(|w, _| w.refresh());
    let sel: &'static str = Box::leak(format!("auto-check-failed-{id}").into_boxed_str());
    click(cx, sel);
    assert_eq!(route(&nova, cx), Route::Automation(format!("run/{id}/0").into()));
}

#[gpui::test]
fn the_repeat_selection_slides(cx: &mut TestAppContext) {
    use std::time::{Duration, Instant};
    let (_nova, _s, cx) = open(cx, "new/schedule");
    let x = |cx: &mut VisualTestContext, sel: &'static str| {
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        f32::from(cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is not drawn")).origin.x)
    };
    let near = |a: f32, b: f32| (a - b).abs() < 1.0;
    let (daily, hourly) = (x(cx, "auto-repeat-seg1"), x(cx, "auto-repeat-seg0"));
    assert!(near(x(cx, "auto-repeat-glide"), daily), "the fill rests on Daily");
    let t0 = Instant::now();
    nova_kit::motion::set_virtual_now(Some(t0));
    click(cx, "auto-repeat-seg0");
    assert!(near(x(cx, "auto-repeat-glide"), daily), "it starts where it was");
    nova_kit::motion::set_virtual_now(Some(t0 + Duration::from_millis(60)));
    let mid = x(cx, "auto-repeat-glide");
    assert!(mid < daily - 1.0 && mid > hourly + 1.0, "and moves through the space between: {mid}");
    nova_kit::motion::set_virtual_now(Some(t0 + Duration::from_millis(600)));
    assert!(near(x(cx, "auto-repeat-glide"), hourly), "to rest on Hourly");
    nova_kit::motion::set_virtual_now(None);
}

/// CM2: one runner pick. The Git card has no Model row, and the Run card's runner list is Pilots
/// first, then installed agents by their own names, with no bare model name anywhere.
#[gpui::test]
fn the_form_has_one_runner_pick(cx: &mut TestAppContext) {
    use super::data::{Model, Runner};
    let (_nova, s, cx) = open(cx, "new/git");
    cx.update(|w, _| w.refresh());
    assert!(drawn(cx, "auto-pilot-text-timed"), "the Run card's runner pick is drawn");
    assert!(!drawn(cx, "auto-agent-text-timed"), "the Git card has no Model row");
    let runners = s.read_with(cx, |s, _| s.runners.clone());
    let first_agent = runners.iter().position(|r| matches!(r, Runner::Model(_))).expect("agents are listed");
    assert!(first_agent > 0, "Pilots come first");
    assert!(runners[..first_agent].iter().all(|r| matches!(r, Runner::Pilot(_) | Runner::Mate(_))));
    assert!(runners[first_agent..].iter().all(|r| matches!(r, Runner::Model(_))), "then agents only");
    let names: Vec<String> = runners[first_agent..].iter().map(|r| r.name().to_string()).collect();
    assert_eq!(names, ["Codex", "Cursor", "Claude Code"]);
    for m in Model::ALL {
        assert!(runners.iter().all(|r| r.name().as_ref() != m.name()), "no bare model name: {}", m.name());
    }
}

/// Review 9 (Nov 20 2026): lists of things are open tables like Plugins and Tools, not a boxed card. The routines'
/// groups and the table under them are drawn by `list` and `table_card`; neither boxes its rows in a card.
#[test]
fn the_routines_list_and_table_are_open_not_boxed() {
    fn body<'a>(src: &'a str, head: &str) -> &'a str {
        let from = src.find(head).unwrap_or_else(|| panic!("{head} is in list.rs"));
        let rest = &src[from..];
        &rest[..rest.find("\n}\n").expect("the function ends")]
    }
    let boxed = |b: &str| b.contains("card(cx)");
    let planted = "pub fn list(x) {\n    let mut c = card(cx);\n}\n";
    assert!(boxed(body(planted, "pub fn list(")), "control: a boxed group is caught");
    let src = include_str!("list.rs");
    for head in ["pub fn list(", "fn table_card("] {
        assert!(!boxed(body(src, head)), "{head} draws its rows in a boxed card");
    }
}

/// The source of `name` in `src`: from its `fn` line to the next top-level item.
fn body<'a>(src: &'a str, name: &str) -> &'a str {
    let at = src.find(&format!("fn {name}")).unwrap_or_else(|| panic!("fn {name} is in the source"));
    let rest = &src[at..];
    let end = ["\nfn ", "\npub fn ", "\n}\n", "\n/// "].iter().filter_map(|m| rest[1..].find(m)).min().map_or(rest.len(), |e| e + 1);
    &rest[..end]
}

fn boxed(code: &str) -> Option<&'static str> {
    ["border(", "border_color(", "pill_host", "t.input_bg"].into_iter().find(|b| code.contains(b))
}

/// #39 and #40 (BRAND 6, 16 and 20): a routine form's group is the one hairline, so nothing inside it draws a box (a
/// field, a picker, the name's icon well, a picked icon); the trigger is a kit segment; a template is a grey card.
#[test]
fn routine_forms_put_no_box_in_a_box_and_templates_are_grey_cards() {
    let form = include_str!("form.rs");
    let widgets = include_str!("widgets.rs");
    let list = include_str!("list.rs");
    for (src, name) in [(form, "name_card"), (form, "picker"), (widgets, "render"), (widgets, "value_field"), (widgets, "boxed_field")] {
        assert_eq!(boxed(body(src, name)), None, "{name} draws a box inside its group");
    }
    // Contract change (walk r6 audit gap 11): the kit says which control it is, and the trigger switches a view.
    assert!(body(form, "page").contains("Segmented::view(\"auto-trigger\""), "the trigger is a kit segment");
    let tpl = body(list, "template_card");
    assert_eq!(boxed(tpl), None, "a template card has no line");
    assert!(!tpl.contains("card(cx)"), "a template card is not the hairline group");
    assert!(tpl.contains("t.fill") && tpl.contains("radius::CARD"), "a template card is grey with corners 20");
    assert_eq!(boxed("div().border(u(0.5))"), Some("border("), "the scan finds a planted box");
}

/// Review 14: the draft card's Test run and Turn on split its decision row equally, 8 apart, instead of two short pills
/// at its right end.
#[gpui::test]
fn the_draft_cards_decisions_split_its_row(cx: &mut TestAppContext) {
    let (_nova, _s, cx) = open(cx, "draft");
    let test = cx.debug_bounds("auto-draft-test").expect("Test run");
    let on = cx.debug_bounds("auto-draft-on").expect("Turn on");
    assert_eq!(test.size.width, on.size.width, "equal halves: {test:?} vs {on:?}");
    assert!((f32::from(on.left() - test.right()) - 8.).abs() < 0.5, "8 apart: {test:?} vs {on:?}");
    assert!(f32::from(test.size.width) > 200., "each takes half the card: {test:?}");
}

/// Audit r4 (review 15, bloat): the draft card carries the one Draft tag; the header's right end is the close alone.
#[gpui::test]
fn the_draft_says_draft_once(cx: &mut TestAppContext) {
    let (_nova, _s, cx) = open(cx, "draft");
    let right = cx.debug_bounds("header-right").expect("the header's right end");
    let close = cx.debug_bounds("auto-draft-close").expect("the close button");
    assert!((f32::from(right.size.width) - f32::from(close.size.width)).abs() < 0.5, "only the close in the header: {right:?} vs {close:?}");
}

/// The page body's left and right at window width `w`: right of the sidebar and its hairline, the window's right edge.
fn body_edges(w: f32) -> (f32, f32) {
    let side = nova_kit::units::sidebar_w();
    (if side > 0. { side + 1. } else { 0. }, w)
}

fn resize(cx: &mut VisualTestContext, w: f32) {
    cx.simulate_resize(gpui::size(gpui::px(w), gpui::px(864.)));
    cx.run_until_parked();
}

/// `sel` sits inside the page body with the 24 gutters either side, nothing cut and nothing off its left.
fn fits(cx: &mut VisualTestContext, sel: &'static str, w: f32) -> gpui::Bounds<gpui::Pixels> {
    let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{w}: {sel} is drawn"));
    let (l, r) = body_edges(w);
    assert!(f32::from(b.left()) >= l + 24. - 0.5 && f32::from(b.right()) <= r - 24. + 0.5, "{w}: {sel} fits the body ({l}..{r}) with its gutters: {b:?}");
    b
}

/// Audit r3 finding 6: the draft was a fixed 720 column centred in a narrower body, cut on both sides at 720 with its
/// left out of reach, and its composer placed its parts at fixed x (its send at 682, past the 680 column's edge). Both
/// are fluid; at the wide default they keep the chat column's width.
#[gpui::test]
fn the_draft_and_its_composer_fit_at_720_and_keep_their_place_wide(cx: &mut TestAppContext) {
    let (_nova, _s, cx) = open(cx, "draft");
    for w in [1404., 720.] {
        resize(cx, w);
        let col = fits(cx, "auto-draft-col", w);
        let refine = fits(cx, "auto-refine", w);
        let send = cx.debug_bounds("auto-refine-send").expect("send");
        assert!(send.right() <= refine.right(), "{w}: the send sits in the composer: {send:?} in {refine:?}");
        if w > 1400. {
            assert_eq!(f32::from(col.size.width), nova_kit::units::CHAT_COLUMN, "the column keeps its reference width");
            assert_eq!(f32::from(refine.size.width), nova_kit::units::CHAT_COLUMN, "the composer keeps its reference width");
            // The New thread's send (Max, Nov 24): centred in the box, as far from its right edge as from its top.
            let (right, top) = (f32::from(refine.right() - send.right()), f32::from(send.top() - refine.top()));
            assert!((right - top).abs() <= 0.5 + 0.01, "the send is centred (within the border) in the composer: {send:?} in {refine:?}");
        }
    }
}

/// Audit r3 finding 7: the routines pages were a fixed 720 with a min width, scrolling sideways at 720. They fit the
/// body with 24 gutters, and keep 720 when there is room.
#[gpui::test]
fn the_routines_pages_fit_at_720_and_keep_720_wide(cx: &mut TestAppContext) {
    for (path, sel) in [("", "auto-list-col"), ("detail/site-check", "auto-detail-col"), ("run/site-check/1", "auto-run-col"), ("new/schedule", "auto-form-col"), ("templates", "auto-templates-col")] {
        let (_nova, _s, vcx) = open(cx, path);
        for w in [1404., 720.] {
            resize(vcx, w);
            let col = fits(vcx, sel, w);
            if path.starts_with("run/") {
                let r = vcx.debug_bounds("auto-run-result").expect("the run's result card");
                assert!(r.right() <= col.right() + gpui::px(0.5), "{w}: the result wraps inside the column: {r:?} in {col:?}");
            }
            if path.starts_with("detail/") {
                assert_eq!(vcx.debug_bounds("auto-runs-time").is_some(), w > 1400., "{w}: the runs table keeps Time and Cost only when it has the room");
            }
            if w > 1400. {
                assert_eq!(f32::from(col.size.width), 720., "{path}: the column keeps 720 wide");
            }
        }
    }
}

/// A shot draws a wide canvas through a smaller window: the width a page lays out by is the canvas's, not the window's
/// (the PC's wide shots stacked the narrow layout while the window read 702).
#[gpui::test]
fn a_wide_canvas_in_a_small_window_lays_out_wide(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let route = super::route("detail/site-check");
    let (_nova, cx) = cx.add_window_view(move |_, _| {
        let mut n = Nova::new(route, Chrome::Mac);
        n.canvas = Some(gpui::size(gpui::px(1404.), gpui::px(864.)));
        n
    });
    resize(cx, 700.);
    assert!(cx.debug_bounds("auto-runs-time").is_some(), "the 1404 canvas keeps the runs table's Time");
}

/// ui-r4 #4: the routine header's Edit beside the filled Run now is the grey Quiet pill, not the outline. Narrow it
/// keeps its pencil only.
#[test]
fn the_routine_headers_edit_is_the_quiet_pill() {
    use nova_kit::controls::ButtonKind;
    assert_eq!(super::detail::header_edit(false).kind(), ButtonKind::Quiet);
    assert_eq!(super::detail::header_edit(true).kind(), ButtonKind::Icon);
}

/// ui-r4 #6: at 720 the run page's Open thread is its icon, so the breadcrumb is not cut mid-time ("Run, Yesterday 9:(");
/// wide it keeps its words.
#[gpui::test]
fn the_run_pages_open_thread_goes_to_its_icon_at_720(cx: &mut TestAppContext) {
    let (_nova, _s, cx) = open(cx, "run/site-check/1");
    for (w, icon) in [(1404., false), (720., true)] {
        resize(cx, w);
        let b = cx.debug_bounds("auto-open-thread").expect("Open thread is drawn");
        assert_eq!(f32::from(b.size.width) <= 32., icon, "{w}: Open thread is {}: {b:?}", if icon { "its icon" } else { "its words" });
    }
}

/// At 720 the routine form's Trigger switch ends inside the column ("Manual" ran past its edge): its labels go without
/// their icons there; wide they keep them.
#[gpui::test]
fn the_trigger_switch_fits_the_column_at_720(cx: &mut TestAppContext) {
    let (_nova, _s, cx) = open(cx, "new/schedule");
    let mut last = Vec::new();
    for w in [1404., 720.] {
        resize(cx, w);
        let col = cx.debug_bounds("auto-form-col").expect("the form column");
        let seg = cx.debug_bounds("auto-trigger-seg4").expect("the Manual segment");
        assert!(seg.right() <= col.right() + gpui::px(0.5), "{w}: Manual ends inside the column: {seg:?} in {col:?}");
        last.push(f32::from(seg.size.width));
    }
    assert!(last[0] > last[1], "wide the segments keep their icons: {last:?}");
}

/// ui-r4 #7: the routine form has one "selected" look, the kit's tint: the Start from and Event choices and the day pills
/// all draw through `pick_pill` (a soft fill, no outline), not the outlined chip beside the segmented control.
#[test]
fn the_routine_form_has_one_selected_style() {
    let form = include_str!("form.rs");
    assert_eq!(boxed(body(form, "pick_pill")), None, "the picked look draws no outline");
    for name in ["small_chip", "inert_chip", "day_chip"] {
        assert!(body(form, name).contains("pick_pill("), "{name} draws the one picked look");
    }
    let planted = "fn small_chip(x) {\n    chip(id, text).selected(on)\n}\n";
    assert!(!body(planted, "small_chip").contains("pick_pill("), "control: a chip with its own selected style is caught");
    assert!(!form.contains(".selected(on)"), "no form choice keeps the outlined chip's selected style");
}

/// A routine's prompt is prose: it reads from the left, while the short values (filter, branches, address) sit at the
/// right edge like a setting's value.
#[gpui::test]
fn the_prompt_reads_from_the_left(cx: &mut TestAppContext) {
    let (_nova, s, cx) = open(cx, "new/schedule");
    let (prompt, filter) = s.read_with(cx, |s, _| (s.form.prompt.clone(), s.form.filter.clone()));
    assert!(filter.read_with(cx, |f, _| f.is_right_aligned()), "control: a short value sits at the right");
    assert!(!prompt.read_with(cx, |f, _| f.is_right_aligned()), "the prompt reads from the left");
}

/// Owner, Nov 28 2026 (Routines, new routine): "You can't copy anything, can't select any text". The draft's
/// messages and the card's prompt are selectable runs: a drag across a message picks its words for Copy.
#[gpui::test]
fn a_drafts_words_select_for_copy(cx: &mut TestAppContext) {
    let (_nova, _s, cx) = open(cx, "draft");
    cx.update(|w, cx| w.draw(cx).clear(cx));
    assert!(cx.debug_bounds("sel:auto-draft:prompt").is_some(), "the card's prompt is a selectable run");
    let run = (0..8)
        .find_map(|i| cx.debug_bounds(Box::leak(format!("sel:auto-draft:msg-{i}").into_boxed_str())))
        .expect("a draft message is a selectable run");
    let y = run.top() + gpui::px(8.);
    let (from, to) = (gpui::point(run.left() + gpui::px(1.), y), gpui::point(run.left() + gpui::px(60.), y));
    cx.simulate_mouse_down(from, gpui::MouseButton::Left, Modifiers::none());
    cx.update(|w, cx| w.draw(cx).clear(cx));
    cx.simulate_mouse_move(to, Some(gpui::MouseButton::Left), Modifiers::none());
    cx.update(|w, cx| w.draw(cx).clear(cx));
    cx.simulate_mouse_up(to, gpui::MouseButton::Left, Modifiers::none());
    cx.update(|w, cx| w.draw(cx).clear(cx));
    let picked = cx.update(|_, cx| nova_kit::selectable::selected_text(cx)).expect("the drag selected words");
    assert!(!picked.trim().is_empty(), "words picked: {picked:?}");
}

/// Owner, Nov 28 2026 (Routines): "new routine ... text box doesn't match the UI". The describe box is the kit's
/// input box at the bar's height (its edge comes from `input_edge`), not a composer pill of its own.
#[gpui::test]
fn the_describe_box_is_the_kits_input(cx: &mut TestAppContext) {
    let (_nova, _s, cx) = open(cx, "describe");
    let b = cx.debug_bounds("auto-describe-box").expect("the describe box is the kit input box");
    assert!((f32::from(b.size.height) - super::widgets::PILL_H).abs() < 0.5, "{b:?}");
}
