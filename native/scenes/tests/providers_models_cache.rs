//! #1034 review LOW 1 (PR 1230): the Models fold-out reads the models cache once as it opens, not on every redraw (a
//! search keystroke redraws the page). The repo's fake CLIs and a throwaway data folder; its own test binary, as the
//! boot isolates the data folder for the whole process.

use std::time::{Duration, Instant};

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_data::seq_shell::accounts::NewAccount;
use nova_kit::motion;
use nova_scenes::pages::foundations::model_menu::registry_reads;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

fn settle(cx: &mut VisualTestContext, done: impl Fn(&mut VisualTestContext) -> bool) {
    let mut t = Instant::now();
    for _ in 0..250 {
        t += Duration::from_millis(50);
        motion::set_virtual_now(Some(t));
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        if done(cx) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn frames(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.refresh();
            window.draw(cx).clear(cx)
        });
    }
}

fn click(cx: &mut VisualTestContext, sel: &'static str) {
    let b = cx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel} is drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
    frames(cx);
}

#[gpui::test]
fn the_fold_out_reads_the_models_cache_once_per_open_not_per_keystroke(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_fakes("1034v-cache-reads");
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    api.accounts_add("claude", "Work", NewAccount::CliSignIn).unwrap();
    // A second provider to select away to (the list is master–detail: nothing folds).
    api.accounts_add("codex", "Work", NewAccount::CliSignIn).unwrap();
    let (_nova, cx) = cx.add_window_view(move |_, _| Nova::new(Route::SettingsPage("providers/claude/models".into()), Chrome::Mac));
    settle(cx, |cx| cx.debug_bounds("models-claude-search").is_some());
    frames(cx);

    let before = registry_reads();
    click(cx, "models-claude-search");
    cx.simulate_input("o");
    frames(cx);
    cx.simulate_input("p");
    frames(cx);
    assert_eq!(registry_reads(), before, "a search keystroke redraws the fold-out without reading the cache again");

    // Selecting another provider and coming back reads the cache again, once.
    let other = cx.debug_bounds("provider-codex").expect("another provider's row");
    cx.simulate_click(other.center(), Modifiers::none());
    frames(cx);
    assert!(cx.debug_bounds("models-claude-search").is_none(), "another provider selected");
    let head = cx.debug_bounds("provider-claude").expect("the provider row");
    cx.simulate_click(head.center(), Modifiers::none());
    frames(cx);
    assert!(cx.debug_bounds("models-claude-search").is_some(), "open again");
    assert_eq!(registry_reads(), before + 2, "one read for Codex's models, one for Claude's on the way back");
}
