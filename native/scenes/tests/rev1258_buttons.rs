//! Review tests for PR 1258 (#1029): the three clickable divs moved onto kit buttons.
//! Written for the PR 1258 review and adopted into the suite by PR 1264.

use gpui::{point, Modifiers, TestAppContext};
use nova_kit::overlays;
use nova_kit::units::u;
use nova_scenes::pages::foundations::notifications;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn settle(cx: &mut gpui::VisualTestContext) {
    for _ in 0..2 {
        std::thread::sleep(std::time::Duration::from_millis(300));
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
    }
}

/// "Mark all read" in the 008 panel still marks every note read, and the click does not close the panel.
#[gpui::test]
fn mark_all_read_button_marks_every_note_and_keeps_the_panel(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let (_view, cx) = cx.add_window_view(move |_, _| Nova::new(Route::Foundation("008"), Chrome::Mac));
    settle(cx);
    assert_eq!(cx.update(|_, cx| overlays::open_id(cx)).as_deref(), Some(notifications::ID));
    let notes = cx.update(|_, cx| notifications::store(cx));
    let before = cx.update(|_, cx| notes.read(cx).unread());
    assert!(before > 0, "the sample has unread notes");
    let panel = cx.debug_bounds("overlay-surface").expect("the panel");
    // The head is 44 tall; Mark all read sits 15 from its right edge.
    let at = point(panel.right() - u(15.) - u(30.), panel.top() + u(22.));
    cx.simulate_click(at, Modifiers::none());
    settle(cx);
    assert_eq!(cx.update(|_, cx| notes.read(cx).unread()), 0, "Mark all read marks them all");
    assert_eq!(cx.update(|_, cx| overlays::open_id(cx)).as_deref(), Some(notifications::ID), "the panel stays open");
}

/// Contract change (Max, Nov 27 2026 walk): "Shouldn't say the open usage or billing part", so no billing link is
/// drawn. Max, Nov 30 2026: "at the foot, See usage, which opens Home > Usage": the one foot link is See usage.
#[gpui::test]
fn the_usage_popover_draws_no_footer(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let (_view, cx) = cx.add_window_view(move |_, _| Nova::new(Route::NewThread, Chrome::Mac));
    cx.run_until_parked();
    // Contract change: a click on your face opens your picture now, so the usage popover opens from its own pill.
    let mark = cx.debug_bounds("sb-usage-btn").expect("the usage pill");
    cx.simulate_click(mark.center(), Modifiers::none());
    settle(cx);
    assert!(cx.debug_bounds("usage-row-acc_claude_work").is_some(), "control: the popover is open");
    assert!(cx.debug_bounds("usage-open").is_none(), "no billing or open-usage link");
    assert!(cx.debug_bounds("usage-see").is_some(), "See usage at the foot");
}

/// #1029: "Mark all read" is the quiet text button: meta size and ink (12 text-3 in 008), no taller than the panel title.
#[gpui::test]
fn mark_all_read_is_meta_and_no_taller_than_the_title(cx: &mut TestAppContext) {
    cx.update(nova_kit::init);
    let (_view, cx) = cx.add_window_view(move |_, _| Nova::new(Route::Foundation("008"), Chrome::Mac));
    settle(cx);
    let (word, title) = (cx.debug_bounds("notes-mark-all-label").expect("Mark all read"), cx.debug_bounds("notes-title").expect("the title"));
    let px = |v: gpui::Pixels| f32::from(v) / f32::from(u(1.));
    assert!(word.size.height <= title.size.height, "Mark all read {word:?} no taller than the title {title:?}");
    assert!((px(word.size.height) - nova_kit::typeface::line_of(nova_kit::typeface::Role::META)).abs() < 0.5, "meta size on its 16 line: {word:?}");
    let src = include_str!("../src/pages/foundations/notifications.rs");
    assert!(src.contains("Button::quiet_text(\"notes-mark-all\""), "drawn with the quiet (meta ink) text button");
}

/// #1029: the Devices header's add is the same setting pill as Agents' Add agent (they were bare text buttons beside
/// pills on the other settings pages).
/// Contract change (Nov 19 review 5, "T3 Code is just such a nicer experience, putting it all together"): Add sandbox,
/// Link a server and Add device became one Add whose menu names the three. It is still the setting pill. (617: the menu
/// is now a sheet.)
#[test]
fn devices_header_add_is_a_setting_pill_like_add_agent() {
    let devices = include_str!("../src/pages/settings/where_.rs");
    let agents = include_str!("../src/pages/settings/developer.rs");
    // Contract change (walk r6, one thing one name): the button heads the Coding apps section and adds one, so it says
    // "Add coding app"; its id and route stay.
    assert!(agents.contains("Button::setting(\"add-agent\", \"Add coding app\", nova_kit::controls::ButtonKind::Secondary).icon(\"plus\")"));
    let want = "Button::setting(ADD, \"Add\", ButtonKind::Secondary).icon(\"plus\")";
    assert!(devices.contains(want), "Add is the setting pill: {want}");
    // Contract change (617 Add sheet): the menu of three became one sheet with two ways to link.
    let sheet = include_str!("../src/pages/settings/where_add.rs");
    assert!(sheet.contains("pub const ADDS: [(&str, &str, &str); 2]"), "and its sheet names the two ways it links");
}
