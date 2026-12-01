//! #772, 1037: Settings > Profile (route "account") is about the person (name and avatar only: Nova keeps no account of
//! its own and signs in to nothing), and the lists other pages own are drawn on those pages only: the history card on
//! Import, the places work can run on Devices, the workspace tiles on Workspaces. Every Settings page is rendered, on
//! the sample and on a throwaway store.

use gpui::{px, size, TestAppContext, VisualTestContext};
use nova_scenes::pages::settings::{GROUPS, OFF_RAIL};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

/// Each kind of repeated block, by the selector prefix its rows draw: the history card's rows, the places work can run
/// and the workspace tiles.
const BLOCKS: [(&str, &str); 3] = [("history-", "history card"), ("place-", "places work can run"), ("ws-card-", "workspace tiles")];

/// The pages that draw any row of `prefix`, with every Settings page visited once (the set comes from the nav).
fn pages_drawing(cx: &mut VisualTestContext, nova: &gpui::Entity<Nova>, prefix: &str) -> Vec<String> {
    let mut out = Vec::new();
    let slugs = GROUPS.iter().flat_map(|(_, pages)| pages.iter().map(|p| p.0)).chain(OFF_RAIL.iter().copied());
    {
        for slug in slugs {
            cx.update(|_, cx| {
                nova.update(cx, |v, cx| {
                    v.route = Route::SettingsPage(slug.into());
                    cx.notify();
                })
            });
            cx.run_until_parked();
            // Two more frames: the page is stable, not drawn once in passing.
            for _ in 0..2 {
                cx.update(|w, _| w.refresh());
                cx.run_until_parked();
            }
            if cx.debug_selectors().iter().any(|(n, _)| n.starts_with(prefix)) {
                out.push(slug.to_string());
            }
        }
    }
    out
}

fn each_block_on_its_own_page(cx: &mut VisualTestContext, nova: &gpui::Entity<Nova>) {
    for (prefix, what) in BLOCKS {
        let on = pages_drawing(cx, nova, prefix);
        let own: &[&str] = match prefix {
            "history-" => &["import"],
            "place-" => &["devices"],
            _ => &["workspaces"],
        };
        assert!(on.iter().all(|p| own.contains(&p.as_str())), "the {what} drawn on {on:?}, only {own:?} may");
        assert!(!on.contains(&"account".to_string()), "Account repeats the {what}");
    }
}

/// The Profile card's parts the page must draw: the name and avatar, nothing else (1037).
const PARTS: [&str; 1] = ["account-me"];

/// What Profile used to carry and no longer draws: sign-ins live on Providers, Export on Privacy, the data folder on
/// Advanced, Start at login on General, the default sandbox on Devices.
const GONE: [&str; 5] = ["account-providers", "account-export", "data-folder", "start-login", "account-sandbox"];

fn draws_the_account(cx: &mut VisualTestContext) {
    for p in PARTS {
        assert!(cx.debug_bounds(p).is_some(), "Profile draws {p}");
    }
    for p in GONE {
        assert!(cx.debug_bounds(p).is_none(), "Profile no longer draws {p}");
    }
    assert!(cx.debug_bounds("account-me-lead").is_some(), "Profile draws the avatar");
    // Max, Nov 23: Settings carry too much explaining. The row's title is the person's name, so it needs no grey line.
    assert!(cx.debug_bounds("account-me-detail").is_none(), "the name row has no second line");
}

/// Start at login stays on General's Startup card (1037). Where Pilots run moved to Devices' first card, "Where
/// agents run", above this computer's switch (Max, Nov 23 review): one place says where agents run, and the switch
/// carries no grey line.
fn general_keeps_the_startup_rows(cx: &mut VisualTestContext, nova: &gpui::Entity<Nova>) {
    let go = |cx: &mut VisualTestContext, page: &'static str| {
        cx.update(|_, cx| nova.update(cx, |v, cx| (v.route = Route::SettingsPage(page.into()), cx.notify()).1));
        cx.run_until_parked();
    };
    go(cx, "general");
    assert!(cx.debug_bounds("start-login").is_some(), "General draws start-login");
    assert!(cx.debug_bounds("account-sandbox").is_none(), "General no longer draws where Pilots run");
    go(cx, "devices");
    let head = cx.debug_bounds("section-head-Where Pilots run").expect("Devices opens on Where Pilots run");
    let start = cx.debug_bounds("account-sandbox").expect("Devices draws Pilots run on");
    let local = cx.debug_bounds("device-local").expect("Devices draws this computer's switch");
    assert!(head.origin.y < start.origin.y && start.origin.y < local.origin.y, "the head, then Pilots run on, then this computer");
    assert!(cx.debug_bounds("account-sandbox-detail").is_none() && cx.debug_bounds("device-local-detail").is_none(), "no grey second lines");
    assert!(cx.debug_bounds("section-head-This computer").is_none(), "one card, not two");
}

#[gpui::test]
fn on_the_sample_each_list_is_on_its_own_page_and_profile_is_about_you(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("account".into()), Chrome::Mac));
    vcx.run_until_parked();
    draws_the_account(vcx);
    general_keeps_the_startup_rows(vcx, &nova);
    each_block_on_its_own_page(vcx, &nova);
    // The history card is still drawn somewhere: on Import (a check that finds it nowhere proves nothing).
    assert_eq!(pages_drawing(vcx, &nova, "history-"), vec!["import".to_string()]);
}

#[gpui::test]
fn on_a_temp_store_each_list_is_on_its_own_page_and_profile_is_name_and_avatar(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp("settings-account");
    // One past session in the temp home: with nothing found Import draws no history card (Max's rule, walk r6), and
    // a check that finds the card nowhere proves nothing.
    let session = booted.paths.home.join(".claude/projects/-Users-sam-app/0b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f.jsonl");
    std::fs::create_dir_all(session.parent().unwrap()).unwrap();
    std::fs::copy(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/sessions/claude-session.jsonl"), &session).unwrap();
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
        nova_scenes::pages::settings::state::ensure(cx);
    });
    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("account".into()), Chrome::Win));
    vcx.run_until_parked();
    draws_the_account(vcx);
    general_keeps_the_startup_rows(vcx, &nova);
    // Export runs through the core on the person's data, from Privacy (Profile no longer repeats it).
    vcx.update(|_, cx| nova.update(cx, |v, cx| (v.route = Route::SettingsPage("privacy".into()), cx.notify()).1));
    vcx.run_until_parked();
    let export = vcx.debug_bounds("p-export-right").expect("Export everything is on Privacy");
    let to = vcx.update(|_, cx| cx.global::<nova_data::Data>().paths.data.join("account-export.zip"));
    let pick = to.clone();
    vcx.simulate_click(gpui::point(export.right() - px(30.), export.center().y), gpui::Modifiers::none());
    vcx.run_until_parked();
    assert!(vcx.did_prompt_for_new_path(), "Export asks where to save");
    vcx.simulate_new_path_selection(move |_| Some(pick));
    for _ in 0..500 {
        vcx.run_until_parked();
        if to.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(to.exists(), "Export asked where to save and the core wrote the file there");
    each_block_on_its_own_page(vcx, &nova);
    assert_eq!(pages_drawing(vcx, &nova, "history-"), vec!["import".to_string()]);
}

/// Frames until nothing moves (the nav folds below 960 with a transition), as menu_anchor's settle does.
fn settle(cx: &mut VisualTestContext, t: &mut std::time::Instant) {
    for _ in 0..40 {
        *t += std::time::Duration::from_millis(50);
        nova_kit::motion::set_virtual_now(Some(*t));
        cx.executor().advance_clock(std::time::Duration::from_millis(50));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        if cx.update(|window, cx| window.simulate_next_frame(cx)) == 0 {
            return;
        }
    }
    panic!("the page never came to rest");
}

/// The Profile card fits the app's least window (720) and the widths around the nav's breakpoint, and ends above the
/// 864 fold: nothing past the window's right edge, no title running under its control.
#[gpui::test]
fn the_profile_card_fits_720_and_ends_above_the_fold(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let mut t = std::time::Instant::now();
    nova_kit::motion::set_virtual_now(Some(t));
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("account".into()), Chrome::Mac));
    for w in [720., 959., 1280.] {
        vcx.simulate_resize(size(px(w), px(nova_kit::units::WINDOW_H)));
        settle(vcx, &mut t);
        let card = vcx.debug_bounds("account-card").expect("the one account card");
        assert!(f32::from(card.right()) <= w + 0.5, "{w}: the card ends at {:?}", card.right());
        assert!(f32::from(card.bottom()) <= nova_kit::units::WINDOW_H, "{w}: the card ends below the fold at {:?}", card.bottom());
        for p in PARTS {
            let right = vcx.debug_bounds(Box::leak(format!("{p}-right").into_boxed_str())).expect("the row's controls");
            let title = vcx.debug_bounds(Box::leak(format!("{p}-title-clip").into_boxed_str())).expect("the row's title");
            assert!(right.right() <= card.right() + px(0.5), "{w}: {p}'s controls past the card");
            assert!(title.right() <= right.left() + px(0.5), "{w}: {p}'s title runs under its controls");
        }
    }
}
