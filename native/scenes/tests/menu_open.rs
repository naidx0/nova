//! T6 (owner, build 13: "every time click any drop down a flicker's a screen"): opening a dropdown draws the overlay
//! layer, not the whole window. The page column is a cached view; the popover's fade frames reuse it as drawn.

use std::time::{Duration, Instant};

use gpui::{point, px, IntoElement, Modifiers, MouseButton, TestAppContext, VisualTestContext};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn frame(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn at(t0: Instant, ms: u64) {
    nova_kit::motion::set_virtual_now(Some(t0 + Duration::from_millis(ms)));
}

#[gpui::test]
fn opening_a_dropdown_redraws_the_layer_not_the_page(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    // Contract change (walk-r2 lane L, Reason 06): Settings opens on Overview, the first row; General is its own page.
    let (_nova, cx) = cx.add_window_view(move |_, _| Nova::new(Route::SettingsPage("general".into()), Chrome::Mac));
    cx.run_until_parked();
    let t0 = Instant::now();
    at(t0, 0);
    frame(cx);
    frame(cx);
    let page = cx.debug_bounds("settings-scroll").expect("the settings page");
    let quiet = nova_scenes::page_renders();
    frame(cx);
    assert_eq!(nova_scenes::page_renders(), quiet, "a frame nobody asked the page for reuses it");

    // "Language", the third Startup row (Text size is a segmented control now, T41; B19: the Theme row is 48 taller for its preview tiles): its select sits right-aligned in the page column.
    // Aimed from where the row's controls are drawn (the page's inset and column are the page's to choose): 20 in from
    // the select's right end, on the row's centre line.
    let slot = cx.debug_bounds("language-right").expect("the Language row's controls");
    let on = point(slot.right() - px(20.0), slot.center().y);
    assert!(cx.debug_bounds("language").expect("the Language row").contains(&on), "the press is on the Language row");
    // The press draws the page (its pressed look); the release opens the menu.
    cx.simulate_mouse_down(on, MouseButton::Left, Modifiers::none());
    let pressed = nova_scenes::page_renders();
    cx.simulate_mouse_up(on, MouseButton::Left, Modifiers::none());
    let id = cx.update(|_, cx| nova_kit::overlays::open_id(cx)).expect("the menu opened");
    let opened = nova_scenes::page_renders();
    assert!(opened - pressed <= 1, "opening draws the page once at most (its trigger shows it is open): {}", opened - pressed);

    // The popover is placed on the first frame after the click and fades in over the next ones; the page stays put.
    at(t0, 16);
    frame(cx);
    assert!(cx.update(|_, cx| nova_kit::overlays::placed(cx)).is_some(), "placed in one frame");
    let first = format!("{id}-opt0");
    assert!(cx.debug_bounds(Box::leak(first.into_boxed_str())).is_some(), "its rows are drawn");
    for ms in [32, 48, 64, 96, 128, 200, 300] {
        at(t0, ms);
        frame(cx);
        assert_eq!(cx.debug_bounds("settings-scroll"), Some(page), "the page keeps its bounds at {ms} ms");
    }
    assert_eq!(nova_scenes::page_renders(), opened, "the fade's frames draw the layer only, never the page again");
    nova_kit::motion::set_virtual_now(None);
}

/// T6 on the person's data: the Providers page reads the accounts, proxies and custom providers from the core as it
/// draws; a sheet's fade over it reuses the page as drawn, so the fade reads them once at most (the open's frame).
#[gpui::test]
fn a_fade_over_providers_reads_the_core_once_at_most(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp("t6-providers");
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
    });
    let (_nova, cx) = cx.add_window_view(move |_, _| Nova::new(Route::SettingsPage("providers".into()), Chrome::Mac));
    cx.run_until_parked();
    let t0 = Instant::now();
    at(t0, 0);
    frame(cx);
    frame(cx);
    let before = nova_scenes::pages::settings::provider_reads();
    assert!(before > 0, "the page reads the core as it draws");
    cx.update(|window, cx| {
        let sheet = nova_kit::overlays::Overlay::sheet("t6-sheet", 80.0, 320.0, |_, _| gpui::div().into_any_element());
        nova_kit::overlays::open(sheet, window, cx);
    });
    for ms in [16, 32, 48, 64, 96, 128, 200, 300] {
        at(t0, ms);
        frame(cx);
    }
    let reads = nova_scenes::pages::settings::provider_reads() - before;
    assert!(reads <= 1, "the sheet's fade reads the accounts, proxies and custom providers once at most: {reads}");
    nova_kit::motion::set_virtual_now(None);
}
