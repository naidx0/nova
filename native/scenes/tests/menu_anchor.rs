//! #515, 1034: the Add provider dialog opens centred and whole inside the window at the default window and at the
//! narrowest window the settings column still fits whole; every anchored menu in settings goes through the one anchor, `Placement::MENU`.

use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder;
use gpui::{
    div, point, px, size, Context, InteractiveElement, IntoElement, Modifiers, ParentElement,
    Render, ScrollDelta, ScrollEvent, ScrollHandle, StatefulInteractiveElement, Styled,
    TestAppContext, TouchPhase, VisualTestContext, Window,
};
use nova_kit::motion;
use nova_kit::typeface::TextSize;
use nova_kit::units::WINDOW_MIN_W;
use nova_scenes::pages::settings::{
    clis, entry, nav_row_focus, parse, reflows, state, GROUPS, NAV_SHOWS_FROM, NAV_W, PAGE_INSET,
};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

/// The narrowest window the app opens at (`window_min_size`); since #613 the Providers column
/// reflows and the settings nav gives way to a back row there, so the card fits whole down to it.
const NARROWEST_WHOLE: f32 = WINDOW_MIN_W;

/// Frames until nothing moves (the menu's scale-in done), on a virtual clock.
fn settle(cx: &mut VisualTestContext, t: &mut Instant) {
    for _ in 0..40 {
        *t += Duration::from_millis(50);
        motion::set_virtual_now(Some(*t));
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        if cx.update(|window, cx| window.simulate_next_frame(cx)) == 0 {
            return;
        }
    }
    panic!("the page never came to rest");
}

fn b(cx: &mut VisualTestContext, s: &'static str) -> gpui::Bounds<gpui::Pixels> {
    cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} drawn"))
}

/// 1034: Add provider opens a dialog (it was #515's menu hanging from the button): centred over the window and whole
/// inside it, at the default window and at the narrowest one the settings column still fits whole.
fn the_dialog_opens_inside_the_window(cx: &mut TestAppContext, w: f32, h: f32) {
    cx.update(nova_kit::theme::init);
    let mut t = Instant::now();
    motion::set_virtual_now(Some(t));
    let (_nova, cx) = cx.add_window_view(move |_, _| {
        Nova::new(Route::SettingsPage("providers".into()), Chrome::Mac)
    });
    cx.simulate_resize(size(px(w), px(h)));
    cx.update(|window, _| window.activate_window());
    settle(cx, &mut t);
    let button = b(cx, "provider-add");
    assert!(button.right() <= px(w), "{w} wide: the button {button:?} fits the window");
    cx.simulate_click(button.center(), Modifiers::none());
    cx.run_until_parked();
    settle(cx, &mut t);
    let whole = |cx: &mut VisualTestContext, step: &str| {
        let dialog = b(cx, "provider-add-dialog");
        assert!(
            dialog.left() >= px(0.) && dialog.right() <= px(w) && dialog.top() >= px(0.) && dialog.bottom() <= px(h),
            "{w} wide, {step}: the dialog {dialog:?} inside the window"
        );
        let off = f32::from(dialog.left()) - (w - f32::from(dialog.right()));
        assert!(off.abs() <= 0.5, "{w} wide, {step}: the dialog is centred, not {off} off");
        dialog
    };
    whole(cx, "Provider");
    // Config with the API key chosen, its tallest state: whole and centred, its field and pills inside it, and Add
    // instance first with Back after it (contract change, Max, Dec 1 night: "The pop-ups are consistent. They follow our kind of protocols": every pop-up's foot is the
    // one primary first, then the quiet actions).
    for step in ["add-cli-claude", "add-manual", "add-next", "add-signin-key:off"] {
        let at = b(cx, step).center();
        cx.simulate_click(at, Modifiers::none());
        settle(cx, &mut t);
    }
    let dialog = whole(cx, "Config");
    for part in ["add-key-field", "add-back", "add-go"] {
        let p = b(cx, part);
        assert!(
            p.left() >= dialog.left() && p.right() <= dialog.right() && p.top() >= dialog.top() && p.bottom() <= dialog.bottom(),
            "{w} wide: {part} {p:?} inside the dialog {dialog:?}"
        );
    }
    let (back, save) = (b(cx, "add-back"), b(cx, "add-go"));
    assert!(save.right() <= back.left(), "{w} wide: Add instance {save:?} on the left of Back {back:?}");
}

#[gpui::test]
fn the_add_provider_dialog_fits_at_the_default_width(cx: &mut TestAppContext) {
    the_dialog_opens_inside_the_window(cx, nova_kit::units::WINDOW_W, nova_kit::units::WINDOW_H);
}

#[gpui::test]
fn the_add_provider_dialog_fits_at_the_narrowest_whole_width(cx: &mut TestAppContext) {
    the_dialog_opens_inside_the_window(cx, NARROWEST_WHOLE, nova_kit::units::WINDOW_H);
}

/// #613: the window widths the Settings column must fit at, from the app's 720 px minimum
/// (`window_min_size`) to a wide display, on both sides of the nav's breakpoint (960) and of the
/// old 1348 px edge.
const WIDTHS: [f32; 10] = [
    720., 959., 960., 961., 1000., 1280., 1347., 1348., 1404., 1920.,
];

/// The drawn parts whose right edge runs past a window `w` wide, by name.
fn past_the_edge<S: AsRef<str>>(w: f32, parts: &[(S, f32)]) -> Vec<&str> {
    parts
        .iter()
        .filter(|(_, right)| *right > w + 0.5)
        .map(|(n, _)| n.as_ref())
        .collect()
}

#[gpui::test]
fn the_settings_column_and_its_cards_fit_every_window_width(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let mut t = Instant::now();
    motion::set_virtual_now(Some(t));
    let (_nova, cx) = cx.add_window_view(move |_, _| {
        Nova::new(Route::SettingsPage("providers".into()), Chrome::Mac)
    });
    for w in WIDTHS {
        cx.simulate_resize(size(px(w), px(480.)));
        settle(cx, &mut t);
        let parts: Vec<(&'static str, f32)> = [
            "settings-column",
            "settings-title",
            "providers-card",
            "provider-add",
            "local-models-card",
        ]
        .into_iter()
        .map(|s| (s, f32::from(b(cx, s).right())))
        .collect();
        assert_eq!(
            past_the_edge(w, &parts),
            Vec::<&str>::new(),
            "{w} wide: {parts:?}"
        );
        // The list's switch stays inside the list, and the detail is never narrower than its field rows need: under
        // the split's minimum the list stacks over it.
        let (list, detail, switch) = (b(cx, "providers-card-list"), b(cx, "providers-card-detail"), b(cx, "provider-claude-on"));
        assert!(switch.right() <= list.right() && switch.left() >= list.left(), "{w} wide: the switch {switch:?} inside the list {list:?}");
        let card = b(cx, "providers-card");
        assert!(
            f32::from(detail.size.width) >= f32::from(card.size.width).min(360.) - 2.5,
            "{w} wide: the detail {detail:?} keeps its room in the card {card:?}"
        );
        let nav = cx.debug_bounds("settings-nav");
        assert_eq!(
            nav.is_some(),
            w >= NAV_SHOWS_FROM,
            "{w} wide: the nav shows only where the column beside it is the minimum window's"
        );
        assert_eq!(
            cx.debug_bounds("header-crumb-back").is_some(),
            nav.is_none(),
            "{w} wide: a back row exactly where the nav is hidden"
        );
        if let Some(nav) = nav {
            // As on main: the labelled nav, each row 10..229 inside it (inset 10 each side of the 239
            // inside its hairline), the label ending 10 inside the row.
            let label = b(cx, "settings-nav-providers-label");
            assert_eq!(f32::from(nav.size.width), NAV_W, "{w} wide");
            assert_eq!(f32::from(label.right() - nav.left()), NAV_W - 21., "{w} wide");
        }
    }
}

/// #613, SPEC UI-2: below the breakpoint Settings opens on the nav list, a row opens its page under
/// a back row, and the back row returns to the list; at the breakpoint Settings is the page beside
/// the nav again.
#[gpui::test]
fn below_the_breakpoint_settings_is_a_nav_list_and_each_page_has_a_back_row(
    cx: &mut TestAppContext,
) {
    cx.update(nova_kit::theme::init);
    let mut t = Instant::now();
    motion::set_virtual_now(Some(t));
    let (nova, cx) = cx.add_window_view(move |_, _| Nova::new(Route::Settings, Chrome::Mac));
    let route = |cx: &mut VisualTestContext| cx.update(|_, cx| nova.read(cx).route.clone());
    cx.simulate_resize(size(px(NAV_SHOWS_FROM - 1.), px(480.)));
    settle(cx, &mut t);
    // The window opened wide, on the page beside the nav (named by the route): Settings again, now narrow.
    nova.update(cx, |v, cx| {
        v.route = Route::Settings;
        cx.notify();
    });
    settle(cx, &mut t);
    let list = b(cx, "settings-nav");
    assert_eq!(
        list.right(),
        px(NAV_SHOWS_FROM - 1.),
        "the list fills the body: {list:?}"
    );
    assert!(cx.debug_bounds("settings-column").is_none(), "no page beside the list");
    // Contract change (owner, Nov 29: "I didn't really see it in play anywhere"): Memory is a rail row beside Pilots,
    // so at 480 tall Providers sits under the fold; the list scrolls to it as a person's wheel would.
    cx.simulate_event(gpui::ScrollWheelEvent {
        position: list.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-120.))),
        ..Default::default()
    });
    settle(cx, &mut t);
    let row = b(cx, "settings-nav-providers-label");
    assert!(row.bottom() <= px(480.), "Providers in view once scrolled: {row:?}");
    cx.simulate_click(row.center(), Modifiers::none());
    settle(cx, &mut t);
    assert_eq!(route(cx), Route::SettingsPage("providers".into()));
    assert!(cx.debug_bounds("settings-nav").is_none(), "the page alone");
    let back = b(cx, "header-crumb-back");
    cx.simulate_click(back.center(), Modifiers::none());
    settle(cx, &mut t);
    assert_eq!(route(cx), Route::Settings, "the back row returns to the list");
    assert!(cx.debug_bounds("settings-nav").is_some());
    cx.simulate_resize(size(px(NAV_SHOWS_FROM), px(480.)));
    settle(cx, &mut t);
    assert_eq!(f32::from(b(cx, "settings-nav").size.width), NAV_W);
    assert!(
        cx.debug_bounds("settings-column").is_some() && cx.debug_bounds("header-crumb-back").is_none(),
        "at the breakpoint the page used last shows beside the nav"
    );
}

/// Every settings page: the nav's pages and every sub-page a scene opens (the registry's routes).
fn settings_pages() -> Vec<String> {
    let mut slugs: Vec<String> = GROUPS
        .iter()
        .flat_map(|(_, rows)| rows.iter().map(|r| r.0.to_string()))
        .collect();
    for scene in nova_scenes::SCENES {
        if let Route::SettingsPage(slug) = (scene.route)() {
            if !slugs.contains(&slug.to_string()) {
                slugs.push(slug.to_string());
            }
        }
    }
    slugs
}

/// The named elements a window `w` wide leaves out of reach: drawn past its right edge even with
/// the page body (`body`) scrolled as far right as it goes.
fn out_of_reach(
    cx: &mut VisualTestContext,
    t: &mut Instant,
    body: &ScrollHandle,
    w: f32,
) -> Vec<String> {
    body.set_offset(point(-body.max_offset().x, px(0.)));
    cx.update(|window, _| window.refresh());
    settle(cx, t);
    let parts: Vec<(String, f32)> = cx
        .debug_selectors()
        .into_iter()
        .map(|(s, b)| (s, f32::from(b.right())))
        .collect();
    body.set_offset(point(px(0.), px(0.)));
    past_the_edge(w, &parts).into_iter().map(String::from).collect()
}

/// A settings row's parts that run into each other: its title, its cells and its controls (named
/// `X-title`, `X-col-K`, `X-right` after the row `X`) follow each other left to right on its line, so a
/// cell under the next one or under the controls ("Edited" under the pencil) is named here.
fn overprints(cx: &mut VisualTestContext) -> Vec<String> {
    let drawn = cx.debug_selectors();
    let on_line = |name: &str, y: gpui::Pixels| {
        drawn
            .iter()
            .find(|(n, b)| n == name && (b.center().y - y).abs() < px(1.))
            .map(|(_, b)| *b)
    };
    let mut bad = Vec::new();
    for (name, right) in &drawn {
        let Some(row) = name.strip_suffix("-right") else { continue };
        let y = right.center().y;
        let mut parts: Vec<(String, gpui::Bounds<gpui::Pixels>)> = Vec::new();
        parts.extend(on_line(&format!("{row}-title"), y).map(|b| (format!("{row}-title"), b)));
        for k in 0.. {
            let cell = format!("{row}-col-{k}");
            match on_line(&cell, y) {
                Some(b) => parts.push((cell, b)),
                None => break,
            }
        }
        parts.push((name.clone(), *right));
        for pair in parts.windows(2) {
            let ((a, ab), (b, bb)) = (&pair[0], &pair[1]);
            if ab.right() > bb.left() + px(0.5) {
                bad.push(format!("{a} (to {}) over {b} (from {})", f32::from(ab.right()), f32::from(bb.left())));
            }
        }
    }
    bad
}

/// Pages still out of reach, each with its follow-up; the test fails once one is fixed, so the
/// entry goes with the fix.
const KNOWN: &[(&str, &str)] = &[];

/// The settings pages split this many ways: each shard is its own test, so nextest runs them side by side (Nov 23
/// 2026: the whole sweep was one 19 to 27 s test, at the tail of every scenes run). Every page is in exactly one shard.
const SHARDS: usize = 4;

/// #613 (review of PR 792): at the two narrowest columns, the minimum window (back row) and the
/// breakpoint (nav beside the column), every named element of every settings page is inside the
/// window or the page body scrolls sideways to it. One shard of the pages (`SHARDS`).
fn settings_pages_reach_their_named_elements(cx: &mut TestAppContext, shard: usize) {
    cx.update(nova_kit::theme::init);
    let mut t = Instant::now();
    motion::set_virtual_now(Some(t));
    let (nova, cx) = cx.add_window_view(move |_, _| Nova::new(Route::Settings, Chrome::Mac));
    let body = cx.update(|_, cx| nova_scenes::pages::settings::scroll(cx));
    let pages = settings_pages();
    assert!(pages.len() > GROUPS.len() + 10, "the sub-pages are in: {pages:?}");
    let mine: Vec<&String> = pages.iter().enumerate().filter(|(i, _)| i % SHARDS == shard).map(|(_, p)| p).collect();
    assert!(!mine.is_empty(), "shard {shard} of {} pages", pages.len());
    let (mut lost, mut fixed) = (Vec::new(), Vec::new());
    for slug in mine {
        nova.update(cx, |v, cx| {
            v.route = Route::SettingsPage(slug.clone().into());
            cx.notify();
        });
        let mut out = Vec::new();
        for w in [WINDOW_MIN_W, NAV_SHOWS_FROM] {
            cx.simulate_resize(size(px(w), px(480.)));
            settle(cx, &mut t);
            out.extend(out_of_reach(cx, &mut t, &body, w).into_iter().map(|n| format!("{w} {n}")));
            out.extend(overprints(cx).into_iter().map(|n| format!("{w} {n}")));
        }
        match (out.is_empty(), KNOWN.iter().any(|k| k.0 == slug)) {
            (false, false) => lost.push(format!("{slug}: {out:?}")),
            (true, true) => fixed.push(slug.clone()),
            _ => {}
        }
    }
    assert!(lost.is_empty(), "out of reach: {lost:#?}");
    assert!(fixed.is_empty(), "reachable now, drop from KNOWN: {fixed:?}");
}

#[gpui::test]
fn every_settings_page_reaches_its_named_elements_1(cx: &mut TestAppContext) {
    settings_pages_reach_their_named_elements(cx, 0);
}
#[gpui::test]
fn every_settings_page_reaches_its_named_elements_2(cx: &mut TestAppContext) {
    settings_pages_reach_their_named_elements(cx, 1);
}
#[gpui::test]
fn every_settings_page_reaches_its_named_elements_3(cx: &mut TestAppContext) {
    settings_pages_reach_their_named_elements(cx, 2);
}
#[gpui::test]
fn every_settings_page_reaches_its_named_elements_4(cx: &mut TestAppContext) {
    settings_pages_reach_their_named_elements(cx, 3);
}

/// The planted control: an element wider than the window inside a scroll whose direct child is the
/// window's width (the blind spot of a check on the scroll's own extent) is out of reach, also when a
/// later element of the same name fits; the same element with the child as wide as it is reached.
struct Planted {
    reach: bool,
    body: ScrollHandle,
}

impl Render for Planted {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            div()
                .id("planted-body")
                .track_scroll(&self.body)
                .size_full()
                .overflow_scroll()
                // Two elements share the name, the wide one first: a check that keeps one bounds per name
                // (the last drawn) sees only the short one and misses the wide one.
                .child(
                    div()
                        .w_full()
                        .when(self.reach, |d| d.min_w(px(900.)))
                        .child(
                            div()
                                .debug_selector(|| "planted".into())
                                .w(px(900.))
                                .h(px(20.)),
                        )
                        .child(
                            div()
                                .debug_selector(|| "planted".into())
                                .w(px(100.))
                                .h(px(20.)),
                        ),
                ),
        )
    }
}

#[gpui::test]
fn the_reach_check_flags_a_planted_unreachable_element(cx: &mut TestAppContext) {
    let mut t = Instant::now();
    motion::set_virtual_now(Some(t));
    for reach in [false, true] {
        let body = ScrollHandle::new();
        let held = body.clone();
        let (_v, cx) = cx.add_window_view(move |_, _| Planted { reach, body: held });
        cx.simulate_resize(size(px(720.), px(480.)));
        settle(cx, &mut t);
        let out = out_of_reach(cx, &mut t, &body, 720.);
        assert_eq!(out.is_empty(), reach, "reach {reach}: {out:?}");
    }
}

#[test]
fn the_edge_check_flags_a_planted_overflow() {
    let parts = [("fits", 720.), ("planted", 721.), ("short", 400.)];
    assert_eq!(past_the_edge(720., &parts), vec!["planted"]);
    assert_eq!(past_the_edge(1920., &parts), Vec::<&str>::new());
}

/// A table's head cells that do not sit over their column: the first (`table-head-model`) over each
/// row's title, the k-th over each row's cell `X-col-(k-1)`, for the rows down to the next head;
/// and a head of one column, which names nothing the row does not (#613, review of PR 792).
fn heads_off_their_columns(cx: &mut VisualTestContext) -> Vec<String> {
    let drawn = cx.debug_selectors();
    let mut heads: Vec<&(String, gpui::Bounds<gpui::Pixels>)> =
        drawn.iter().filter(|(n, _)| n.starts_with("table-head-")).collect();
    heads.sort_by(|a, b| (a.1.top(), a.1.left()).partial_cmp(&(b.1.top(), b.1.left())).unwrap());
    let mut lines: Vec<gpui::Pixels> = heads.iter().map(|h| h.1.top()).collect();
    lines.dedup();
    let mut bad = Vec::new();
    for (li, top) in lines.iter().enumerate() {
        let next = lines.get(li + 1).copied().unwrap_or(px(f32::MAX));
        let these: Vec<_> = heads.iter().filter(|h| h.1.top() == *top).collect();
        if these.len() == 1 {
            bad.push(format!("{} heads a table of one column", these[0].0));
        }
        let under = |b: &gpui::Bounds<gpui::Pixels>| b.top() > *top && b.top() < next;
        for (k, (name, head)) in these.iter().map(|h| (&h.0, h.1)).enumerate() {
            let cells: Vec<_> = drawn
                .iter()
                .filter(|(n, b)| under(b) && n.contains("-col-"))
                .filter_map(|(n, b)| {
                    let (row, col) = n.rsplit_once("-col-")?;
                    match k {
                        0 if col == "0" => drawn.iter().find(|(t, tb)| *t == format!("{row}-title") && under(tb)).map(|(t, tb)| (t.clone(), *tb)),
                        _ if k > 0 && col == (k - 1).to_string() => Some((n.clone(), *b)),
                        _ => None,
                    }
                })
                .collect();
            if cells.is_empty() {
                bad.push(format!("{name} over no column"));
            }
            for (cell, at) in cells {
                if (at.left() - head.left()).abs() > px(0.5) {
                    bad.push(format!("{name} at {} over {cell} at {}", f32::from(head.left()), f32::from(at.left())));
                }
            }
        }
    }
    bad
}

/// What a table at this width does wrong: a cell over the next or under the controls, a head past the
/// card edge, a head off its column.
fn table_faults(cx: &mut VisualTestContext, at: &str) -> Vec<String> {
    let mut bad: Vec<String> = overprints(cx).into_iter().chain(heads_off_their_columns(cx)).collect();
    let card_right = f32::from(b(cx, "settings-scroll").right()) - PAGE_INSET;
    for (name, bounds) in cx.debug_selectors() {
        if name.starts_with("table-head-") && f32::from(bounds.right()) > card_right + 0.5 {
            bad.push(format!("{name} past the card edge {card_right}"));
        }
    }
    bad.into_iter().map(|n| format!("{at}: {n}")).collect()
}

/// #613 (review of PR 792): the tables and rows of the pages that reflow keep their cells clear of
/// each other and of the row's controls at every window width (at 1280 the Rules pencil sat over
/// "Edited" and the Models switch over Context), each head over its column.
/// Contract change (walk r6: "The Developer page repeats Providers"; the coordinator's call: drop the long
/// page): the Developer page and its 760 Rules card are gone; its route opens Providers, checked here as the others.
#[gpui::test]
fn the_reflowing_tables_keep_their_cells_apart_at_every_width(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let mut t = Instant::now();
    motion::set_virtual_now(Some(t));
    let (nova, cx) = cx.add_window_view(move |_, _| Nova::new(Route::Settings, Chrome::Mac));
    let mut bad = Vec::new();
    for slug in ["providers", "agents/modes", "agents/models", "agents/rules", "developer"] {
        nova.update(cx, |v, cx| {
            v.route = Route::SettingsPage(slug.into());
            cx.notify();
        });
        for w in WIDTHS {
            cx.simulate_resize(size(px(w), px(864.)));
            settle(cx, &mut t);
            bad.extend(table_faults(cx, &format!("{slug} {w}")));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Runs the app until `done` (the fake back end answers from its own threads), at most 10 s.
fn settle_until(cx: &mut TestAppContext, done: impl Fn(&mut gpui::App) -> bool) {
    for _ in 0..1000 {
        cx.run_until_parked();
        if cx.update(|cx| done(cx)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("it never happened");
}

/// #613 (review of PR 792): the Models and Rules tables on the person's data (the fake CLIs: claude
/// signed out, its three models flagged "Sign in to use"; a project with two rules files) keep their
/// cells apart and their heads over their columns at every width (at 720 and 1000 the real Models
/// table drew Provider and Context past the card, at 1280 and 1347 the flag over both).
#[gpui::test]
fn the_tables_on_real_data_keep_their_cells_apart_at_every_width(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_fakes("menu-anchor-real-tables");
    let model = |id: &str, name: &str| serde_json::json!({ "id": id, "name": name, "desc": "", "context": 200000, "efforts": [], "recommended": null });
    let models = [model("fake-one", "Fake One"), model("fake-two", "Fake Two"), model("fake-three", "Fake Three")];
    let cache = serde_json::json!({ "providers": { "claude": { "at_ms": 1, "version": null, "models": models } } });
    // The data folder is shared by the whole test binary: write a file of our own, then rename it over the cache, so a
    // concurrent reader never sees it truncated (ticket 1163).
    let dir = nova_data::seq_shell::live::data_dir();
    let tmp = dir.join("models-cache.menu-anchor-real-tables.tmp");
    std::fs::write(&tmp, cache.to_string()).unwrap();
    std::fs::rename(&tmp, dir.join("models-cache.json")).unwrap();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
        // As the app does at launch (app/src/main.rs): no page starts the check of the agent programs.
        nova_scenes::pages::settings::clis::at_launch(cx);
    });
    // Contract change (provider add flow, Nov 24): nothing checks the CLIs at launch; each is checked when asked.
    let check = cx.update(|cx| {
        let check = clis::clis(cx);
        for kind in ["claude", "codex"] {
            clis::refresh_one(kind, cx);
        }
        check
    }).expect("the CLI view");
    settle_until(cx, |cx| check.read(cx).checked && check.read(cx).checking_one.is_empty());
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    let home = cx.update(|cx| cx.global::<nova_data::Data>().paths.home.clone());
    let dir = home.join("sequence-site");
    std::fs::create_dir_all(&dir).unwrap();
    for f in ["AGENTS.md", "CLAUDE.md"] {
        std::fs::write(dir.join(f), "# Rules\n").unwrap();
    }
    api.store.lock().unwrap().add_project("sequence-site", "sequence-site", &dir.to_string_lossy()).unwrap();
    cx.update(|cx| {
        state::ensure(cx);
        cx.global_mut::<state::Ui>().reload()
    });
    let mut t = Instant::now();
    motion::set_virtual_now(Some(t));
    let (nova, cx) = cx.add_window_view(move |_, _| Nova::new(Route::Settings, Chrome::Mac));
    let mut bad = Vec::new();
    for (slug, rows) in [("agents/models", "model-2-right"), ("agents/rules", "rule-1")] {
        nova.update(cx, |v, cx| {
            v.route = Route::SettingsPage(slug.into());
            cx.notify();
        });
        for w in WIDTHS {
            cx.simulate_resize(size(px(w), px(864.)));
            settle(cx, &mut t);
            assert!(cx.debug_bounds(rows).is_some(), "{slug} {w}: the person's rows ({rows})");
            bad.extend(table_faults(cx, &format!("{slug} {w}")));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// The planted control for `overprints`: a cell drawn under the row's controls is named.
struct Overprinted {
    over: bool,
}

impl Render for Overprinted {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let at = |name: &'static str, x: f32, w: f32| {
            div()
                .debug_selector(move || name.into())
                .absolute()
                .left(px(x))
                .top_0()
                .w(px(w))
                .h(px(44.))
        };
        div()
            .relative()
            .w(px(700.))
            .h(px(44.))
            .child(at("r-title", 14., 100.))
            .child(at("r-col-0", 300., 100.))
            .child(at("r-right", 600., 80.))
            .when(self.over, |d| d.child(at("r-col-1", 560., 60.)))
    }
}

#[gpui::test]
fn the_overprint_check_flags_a_planted_cell_under_the_controls(cx: &mut TestAppContext) {
    for over in [false, true] {
        let (_v, cx) = cx.add_window_view(move |_, _| Overprinted { over });
        cx.run_until_parked();
        let found = overprints(cx);
        assert_eq!(!found.is_empty(), over, "over {over}: {found:?}");
    }
}

/// The planted control for `heads_off_their_columns`: a head over its cells, a head 84 left of them
/// (Loads in at 420 over the cells at 504), and a lone head.
struct Headed(u8);

impl Render for Headed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let at = |name: &'static str, x: f32, y: f32| {
            div().debug_selector(move || name.into()).absolute().left(px(x)).top(px(y)).w(px(60.)).h(px(20.))
        };
        let loads = if self.0 == 1 { 420. } else { 504. };
        div()
            .relative()
            .size_full()
            .child(at("table-head-file", 14., 0.))
            .when(self.0 != 2, |d| d.child(at("table-head-loads-in", loads, 0.)))
            .child(at("r-title", 14., 40.))
            .when(self.0 != 2, |d| d.child(at("r-col-0", 504., 40.)))
    }
}

#[gpui::test]
fn the_head_check_flags_a_planted_head_off_its_column_and_a_lone_head(cx: &mut TestAppContext) {
    for plant in [0, 1, 2] {
        let (_v, cx) = cx.add_window_view(move |_, _| Headed(plant));
        cx.run_until_parked();
        let found = heads_off_their_columns(cx);
        assert_eq!(found.is_empty(), plant == 0, "plant {plant}: {found:?}");
    }
}

/// #613 (review of PR 792): a settings row clips its text only sideways: every clip around a row's
/// title and detail (the line's own and the text area's) reaches the ink's overhang past the line box
/// above and below, so descenders draw whole (the round-3 clip at the 14 px line box cut "Open at
/// login" flat at p and g, on every page).
#[gpui::test]
fn row_text_clips_reach_past_the_ink(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let mut t = Instant::now();
    motion::set_virtual_now(Some(t));
    let (nova, cx) = cx.add_window_view(move |_, _| Nova::new(Route::Settings, Chrome::Mac));
    let o = px(nova_kit::typeface::INK_OVERHANG - 0.01);
    let mut bad = Vec::new();
    let mut seen = 0;
    for slug in ["general", "agents/models", "providers/claude"] {
        nova.update(cx, |v, cx| {
            v.route = Route::SettingsPage(slug.into());
            cx.notify();
        });
        for w in [WINDOW_MIN_W, nova_kit::units::WINDOW_W] {
            cx.simulate_resize(size(px(w), px(864.)));
            settle(cx, &mut t);
            let drawn = cx.debug_selectors();
            let find = |n: &str| drawn.iter().find(|(m, _)| m == n).map(|(_, b)| *b);
            for (name, text) in drawn.iter().filter(|(n, _)| n.ends_with("-text")) {
                let row = name.strip_suffix("-text").unwrap();
                for (line, clip) in [("title-label", "title-clip"), ("detail", "detail-clip")] {
                    let Some(l) = find(&format!("{row}-{line}")) else { continue };
                    seen += 1;
                    for (c, cb) in [(clip.to_string(), find(&format!("{row}-{clip}"))), ("text".into(), Some(*text))] {
                        let cb = cb.unwrap_or_else(|| panic!("{row}-{c} drawn"));
                        if cb.top() > l.top() - o || cb.bottom() < l.bottom() + o {
                            bad.push(format!("{slug} {w}: {row}-{c} {:?} cuts {row}-{line}'s ink {:?}", (f32::from(cb.top()), f32::from(cb.bottom())), (f32::from(l.top()), f32::from(l.bottom()))));
                        }
                    }
                }
            }
        }
    }
    assert!(seen > 20, "row lines checked: {seen}");
    assert!(bad.is_empty(), "{bad:#?}");
}

/// #613 (review of PR 792): in a 480 px tall window, Tab to a nav row below the fold scrolls it into
/// view, as the nav list and beside a page; opening it from the list and going back gives that row
/// the keyboard again.
#[gpui::test]
fn tab_scrolls_a_nav_row_into_view_and_back_gives_it_focus_again(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let mut t = Instant::now();
    motion::set_virtual_now(Some(t));
    for (w, start) in [
        (WINDOW_MIN_W, Route::Settings),
        (NAV_SHOWS_FROM, Route::SettingsPage("general".into())),
    ] {
        let open = start.clone();
        let (nova, cx) = cx.add_window_view(move |_, _| Nova::new(open, Chrome::Mac));
        cx.update(|window, _| window.activate_window());
        cx.simulate_resize(size(px(w), px(480.)));
        settle(cx, &mut t);
        nova.update(cx, |v, cx| {
            v.route = start.clone();
            cx.notify();
        });
        settle(cx, &mut t);
        let last_row = cx.update(|_, cx| nav_row_focus("devices", cx));
        let mut tabs = 0;
        while cx.update(|window, cx| window.focused(cx)) != Some(last_row.clone()) && tabs < 300 {
            cx.simulate_keystrokes("tab");
            settle(cx, &mut t);
            tabs += 1;
        }
        assert!(tabs < 300, "{w}: Tab reaches the Devices row (the last row)");
        let in_view = |cx: &mut VisualTestContext| {
            let (nav, row) = (b(cx, "settings-nav"), b(cx, "settings-nav-devices-label"));
            row.top() >= nav.top() && row.bottom() <= px(480.)
        };
        assert!(in_view(cx), "{w}: the focused row scrolled into view");
        if w >= NAV_SHOWS_FROM {
            continue;
        }
        cx.simulate_keystrokes("enter");
        cx.update(|window, cx| {
            let enter = gpui::Keystroke::parse("enter").unwrap();
            window.dispatch_event(gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke: enter }), cx);
        });
        settle(cx, &mut t);
        assert_eq!(cx.update(|_, cx| nova.read(cx).route.clone()), Route::SettingsPage("devices".into()));
        nav_scroll_home(cx, &mut t);
        cx.simulate_keystrokes("escape");
        settle(cx, &mut t);
        assert_eq!(cx.update(|_, cx| nova.read(cx).route.clone()), Route::Settings, "{w}: back to the list");
        assert_eq!(cx.update(|window, cx| window.focused(cx)), Some(last_row.clone()), "{w}: the row it opened has the keyboard");
        assert!(in_view(cx), "{w}: and is in view");
    }
}

/// The nav scrolled back to its top, so a row given focus has to scroll into view again.
fn nav_scroll_home(cx: &mut VisualTestContext, t: &mut Instant) {
    let scroll = cx.update(|_, cx| nova_scenes::pages::settings::nav_scroll(cx));
    scroll.set_offset(point(px(0.), px(0.)));
    settle(cx, t);
}

/// #613 (review of PR 792): Escape on the mark editor, opened from its pilot, cancels back to the
/// pilot at every width; at 720 it went on to the nav list (the app's focus kept the key from the
/// editor, so the back key took it).
#[gpui::test]
fn escape_on_the_mark_editor_returns_to_its_pilot(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let mut t = Instant::now();
    motion::set_virtual_now(Some(t));
    let (nova, cx) = cx.add_window_view(move |_, _| Nova::new(Route::Settings, Chrome::Mac));
    cx.update(|window, _| window.activate_window());
    for w in [WINDOW_MIN_W, nova_kit::units::WINDOW_W] {
        cx.simulate_resize(size(px(w), px(864.)));
        for slug in ["pilots/researcher", "pilots/researcher/mark"] {
            nova.update(cx, |v, cx| {
                v.route = Route::SettingsPage(slug.into());
                cx.notify();
            });
            settle(cx, &mut t);
        }
        cx.simulate_keystrokes("escape");
        settle(cx, &mut t);
        assert_eq!(cx.update(|_, cx| nova.read(cx).route.clone()), Route::SettingsPage("pilots/researcher".into()), "{w}");
    }
}

/// #613 (review of PR 792): on a page that reflows, at the two narrowest columns and with Large
/// text too, every named element inside the page body ends at the card edge (the column less its
/// inset): a row title 4.5 px past it at 720 was missed by a check against the window. One text size and width per
/// test (the four ran as one 28 to 45 s test).
fn reflowing_pages_keep_every_named_element_inside_the_card_edge(cx: &mut TestAppContext, text: TextSize, w: f32) {
    cx.update(nova_kit::theme::init);
    let mut t = Instant::now();
    motion::set_virtual_now(Some(t));
    let (nova, cx) = cx.add_window_view(move |_, _| Nova::new(Route::Settings, Chrome::Mac));
    let pages: Vec<String> = settings_pages().into_iter().filter(|s| reflows(parse(s).0)).collect();
    assert!(pages.len() >= 6, "the reflowing pages: {pages:?}");
    let mut bad = Vec::new();
    {
        cx.update(|_, cx| nova_kit::theme::set_text_size(text, cx));
        // The width first, then the page: a page that stages a menu as it opens (providers/add-menu) places it at
        // this width.
        {
            cx.simulate_resize(size(px(w), px(480.)));
            for slug in &pages {
                nova.update(cx, |v, cx| {
                    v.route = Route::SettingsPage(slug.clone().into());
                    cx.notify();
                });
                settle(cx, &mut t);
                let body = b(cx, "settings-scroll");
                let edge = f32::from(body.right()) - PAGE_INSET;
                for (name, bounds) in cx.debug_selectors() {
                    let inside = bounds.left() >= body.left() && bounds.top() >= body.top();
                    let frame = name == "settings-scroll" || name == "settings-column" || name == "page-veil";
                    if inside && !frame && f32::from(bounds.right()) > edge + 0.5 {
                        bad.push(format!("{text:?} {slug} {w}: {name} to {} past {edge}", f32::from(bounds.right())));
                    }
                }
            }
        }
    }
    cx.update(|_, cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
    assert!(bad.is_empty(), "{bad:#?}");
}

#[gpui::test]
fn reflowing_pages_stay_inside_the_card_edge_medium_at_the_minimum_window(cx: &mut TestAppContext) {
    reflowing_pages_keep_every_named_element_inside_the_card_edge(cx, TextSize::Default, WINDOW_MIN_W);
}
#[gpui::test]
fn reflowing_pages_stay_inside_the_card_edge_medium_at_the_nav_breakpoint(cx: &mut TestAppContext) {
    reflowing_pages_keep_every_named_element_inside_the_card_edge(cx, TextSize::Default, NAV_SHOWS_FROM);
}
#[gpui::test]
fn reflowing_pages_stay_inside_the_card_edge_large_at_the_minimum_window(cx: &mut TestAppContext) {
    reflowing_pages_keep_every_named_element_inside_the_card_edge(cx, TextSize::Large, WINDOW_MIN_W);
}
#[gpui::test]
fn reflowing_pages_stay_inside_the_card_edge_large_at_the_nav_breakpoint(cx: &mut TestAppContext) {
    reflowing_pages_keep_every_named_element_inside_the_card_edge(cx, TextSize::Large, NAV_SHOWS_FROM);
}

/// #863: at the minimum window, Settings > Devices staged with each row kind (a held yes, a computer waiting on this
/// one's yes, a linked device, a device asked, the joining, ended and pairing rows, and the sandbox detail card) keeps
/// every named element inside the card edge; nothing runs past it or needs the page scrolled sideways.
#[gpui::test]
fn devices_rows_keep_every_named_element_inside_the_card_edge(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let mut t = Instant::now();
    motion::set_virtual_now(Some(t));
    let (nova, cx) = cx.add_window_view(move |_, _| Nova::new(Route::Settings, Chrome::Mac));
    // Each stage, and a named element of the row kind it stages that must be drawn.
    let stages = [
        ("devices", "device-1"),
        ("devices/confirm", "device-held-0"),
        ("devices/wait", "device-wait-0"),
        ("devices/asked", "device-asked-1"),
        ("devices/joining", "device-joining"),
        ("devices/ended", "device-ended-dismiss"),
        ("devices/pairing", "pairing-cancel"),
    ];
    let mut bad = Vec::new();
    // A computer's settings are closed until its row is pressed (owner, Nov 19); this test measures them open.
    cx.update(|w, cx| state::update(w, cx, |st| st.sandbox_open = true));
    for text in [TextSize::Default, TextSize::Large] {
        cx.update(|_, cx| nova_kit::theme::set_text_size(text, cx));
        for w in [WINDOW_MIN_W, NAV_SHOWS_FROM] {
            cx.simulate_resize(size(px(w), px(1800.)));
            for (slug, kind) in stages {
                nova.update(cx, |v, cx| {
                    v.route = Route::SettingsPage(slug.into());
                    cx.notify();
                });
                settle(cx, &mut t);
                for must in [kind, "sb-folders", "sb-script", "open-terminal"] {
                    if cx.debug_bounds(must).is_none() {
                        bad.push(format!("{text:?} {slug} {w}: {must} not drawn"));
                    }
                }
                let body = b(cx, "settings-scroll");
                let edge = f32::from(body.right()) - PAGE_INSET;
                for (name, bounds) in cx.debug_selectors() {
                    let inside = bounds.left() >= body.left() && bounds.top() >= body.top();
                    let frame = name == "settings-scroll" || name == "settings-column" || name == "page-veil";
                    if inside && !frame && f32::from(bounds.right()) > edge + 0.5 {
                        bad.push(format!("{text:?} {slug} {w}: {name} to {} past {edge}", f32::from(bounds.right())));
                    }
                }
            }
        }
    }
    cx.update(|_, cx| nova_kit::theme::set_text_size(TextSize::Default, cx));
    assert!(bad.is_empty(), "{bad:#?}");
}

fn wheel(cx: &mut VisualTestContext, at: gpui::Point<gpui::Pixels>, dy: f32) {
    cx.simulate_event(ScrollEvent {
        position: at,
        delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
        ..Default::default()
    });
}

/// #801 (and #613, review of PR 792): in a 480 px tall window the nav, beside a page and as the nav
/// list, scrolls to its last row, Advanced, and a click there opens it.
#[gpui::test]
fn the_nav_scrolls_to_its_last_row_in_a_short_window(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let mut t = Instant::now();
    motion::set_virtual_now(Some(t));
    for (w, start) in [
        (WINDOW_MIN_W, Route::Settings),
        (NAV_SHOWS_FROM, Route::SettingsPage("general".into())),
    ] {
        let open = start.clone();
        let (nova, cx) = cx.add_window_view(move |_, _| Nova::new(open, Chrome::Mac));
        cx.simulate_resize(size(px(w), px(480.)));
        settle(cx, &mut t);
        // Opened in this window (it first drew wide, on a page).
        nova.update(cx, |v, cx| {
            v.route = start.clone();
            cx.notify();
        });
        settle(cx, &mut t);
        let nav = b(cx, "settings-nav");
        let last = b(cx, "settings-nav-devices-label");
        assert!(last.top() > px(480.), "{w}: Devices (the last row) starts below the window: {last:?}");
        for _ in 0..12 {
            wheel(cx, nav.center(), -120.);
            settle(cx, &mut t);
        }
        let last = b(cx, "settings-nav-devices-label");
        assert!(
            last.top() >= nav.top() && last.bottom() <= px(480.),
            "{w}: scrolled into the window: {last:?} in {nav:?}"
        );
        cx.simulate_click(last.center(), Modifiers::none());
        settle(cx, &mut t);
        assert_eq!(
            cx.update(|_, cx| nova.read(cx).route.clone()),
            Route::SettingsPage("devices".into()),
            "{w}: the scrolled row opens its page"
        );
    }
}

/// #613 (review of PR 792), SPEC UI-2: a page shown alone goes back to the nav list from the
/// keyboard: its back link is a tab stop that Enter follows, and Escape or Cmd+[ go back too; with
/// the nav beside the page there is no list to go back to, and the shortcut recorder keeps Escape.
#[gpui::test]
fn the_back_link_is_a_tab_stop_and_escape_or_cmd_bracket_go_back(cx: &mut TestAppContext) {
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_kit::controls::text_area::bind_keys(cx);
    });
    let mut t = Instant::now();
    motion::set_virtual_now(Some(t));
    let (nova, cx) = cx.add_window_view(move |_, _| {
        Nova::new(Route::SettingsPage("agents".into()), Chrome::Mac)
    });
    cx.update(|window, _| window.activate_window());
    cx.simulate_resize(size(px(WINDOW_MIN_W), px(864.)));
    settle(cx, &mut t);
    let route = |cx: &mut VisualTestContext| cx.update(|_, cx| nova.read(cx).route.clone());
    let open = |cx: &mut VisualTestContext, t: &mut Instant, slug: &str| {
        nova.update(cx, |v, cx| {
            v.route = Route::SettingsPage(slug.to_string().into());
            cx.notify();
        });
        settle(cx, t);
    };
    let link = cx.update(|_, cx| nova_shell::back_link(cx));
    let mut tabs = 0;
    while cx.update(|window, cx| window.focused(cx)) != Some(link.clone()) && tabs < 200 {
        cx.simulate_keystrokes("tab");
        settle(cx, &mut t);
        tabs += 1;
    }
    assert!(tabs < 200, "Tab reaches the back link");
    // A focused control's click is the key's release (GPUI pairs the press and the release).
    cx.simulate_keystrokes("enter");
    cx.update(|window, cx| {
        let enter = gpui::Keystroke::parse("enter").unwrap();
        window.dispatch_event(gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke: enter }), cx);
    });
    settle(cx, &mut t);
    assert_eq!(route(cx), Route::Settings, "Enter on the back link opens the list");
    for k in ["escape", "secondary-["] {
        open(cx, &mut t, "agents");
        cx.simulate_keystrokes(k);
        settle(cx, &mut t);
        assert_eq!(route(cx), Route::Settings, "{k} on a page alone opens the list");
    }
    cx.simulate_resize(size(px(nova_kit::units::WINDOW_W), px(864.)));
    open(cx, &mut t, "agents");
    cx.simulate_keystrokes("escape");
    settle(cx, &mut t);
    // Contract change (#1036): beside the nav Escape closes Settings, as its X does (opened first here, so to Home).
    assert_eq!(route(cx), Route::Home, "beside the nav Escape closes Settings");
    cx.simulate_resize(size(px(WINDOW_MIN_W), px(864.)));
    open(cx, &mut t, "shortcuts");
    let row = b(cx, "shortcut-0");
    cx.simulate_click(row.center(), Modifiers::none());
    settle(cx, &mut t);
    cx.simulate_keystrokes("escape");
    settle(cx, &mut t);
    assert_eq!(route(cx), Route::SettingsPage("shortcuts".into()), "Escape ends a recording only");
}

/// #613 (review of PR 792): a page shown beside the nav is named by the route, so narrowing the
/// window keeps that page (under its back row) instead of swapping it for the list; the nav list,
/// where nothing is open, marks no row.
#[gpui::test]
fn a_page_beside_the_nav_is_named_by_the_route_and_the_list_marks_no_row(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let mut t = Instant::now();
    motion::set_virtual_now(Some(t));
    let (nova, cx) = cx.add_window_view(move |_, _| Nova::new(Route::Settings, Chrome::Mac));
    let route = |cx: &mut VisualTestContext| cx.update(|_, cx| nova.read(cx).route.clone());
    let last = cx.update(|_, cx| entry(cx));
    let page = Route::SettingsPage(last.clone());
    cx.simulate_resize(size(px(nova_kit::units::WINDOW_W), px(864.)));
    settle(cx, &mut t);
    assert_eq!(route(cx), page, "Settings beside the nav is the page used last, by name");
    let marked = b(cx, "settings-nav-selected");
    let label: &'static str = Box::leak(format!("settings-nav-{last}-label").into_boxed_str());
    assert!(marked.contains(&b(cx, label).center()), "the nav marks the page shown");
    cx.simulate_resize(size(px(900.), px(864.)));
    settle(cx, &mut t);
    assert_eq!(route(cx), page, "narrowing keeps the page");
    assert!(
        cx.debug_bounds("settings-column").is_some() && cx.debug_bounds("header-crumb-back").is_some(),
        "the page alone under its back row"
    );
    let back = b(cx, "header-crumb-back");
    cx.simulate_click(back.center(), Modifiers::none());
    settle(cx, &mut t);
    assert_eq!(route(cx), Route::Settings);
    assert!(cx.debug_bounds("settings-nav").is_some(), "the list");
    assert!(cx.debug_bounds("settings-nav-selected").is_none(), "the list marks no row");
    cx.simulate_resize(size(px(nova_kit::units::WINDOW_W), px(864.)));
    settle(cx, &mut t);
    assert_eq!(route(cx), page, "widening shows the page again, by name");
}

/// The settings menus anchored by hand: a `Placement::new(` in a settings page's source, outside
/// its test module. The selects go through `open_options` and the header menus through
/// `Placement::MENU`, so there are none.
fn hand_anchored(src: &str) -> usize {
    let code = src.split("#[cfg(test)]").next().unwrap_or(src);
    code.matches("Placement::new(").count()
}

#[test]
fn every_settings_menu_uses_the_one_anchor() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/pages/settings");
    let mut bad = Vec::new();
    let mut read = 0;
    for e in std::fs::read_dir(&dir).expect("settings source").flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "rs") {
            read += 1;
            if hand_anchored(&std::fs::read_to_string(&p).expect("readable")) > 0 {
                bad.push(p.file_name().unwrap().to_string_lossy().to_string());
            }
        }
    }
    assert!(read > 10, "the scan read the settings pages");
    assert_eq!(
        bad,
        Vec::<String>::new(),
        "settings menus anchored by hand, not with Placement::MENU"
    );
}

#[test]
fn the_scan_finds_a_planted_hand_anchor() {
    assert_eq!(
        hand_anchored("let p = overlays::Placement::new(Side::Bottom, Align::Start).gap(4.);"),
        1
    );
    assert_eq!(
        hand_anchored("Overlay::popover(id, anchor, overlays::Placement::MENU, f)"),
        0
    );
    assert_eq!(
        hand_anchored(
            "fn a() {}\n#[cfg(test)]\nmod tests { Placement::new(Side::Top, Align::End); }"
        ),
        0
    );
}
