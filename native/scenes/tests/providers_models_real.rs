//! #1034: with the real back end, a connected provider's Models fold-out lists the models the "Runs on" picker offers
//! for it (the registry as its CLI last reported it, cache only: nothing is spawned or fetched), not scene samples.
//! The repo's fake CLIs and a throwaway data folder; its own test binary, as the boot isolates the data folder for
//! the whole process.

use std::time::{Duration, Instant};

use gpui::{TestAppContext, VisualTestContext};
use nova_data::seq_shell::accounts::NewAccount;
use nova_kit::motion;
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

fn sel(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

#[gpui::test]
fn a_connected_providers_fold_out_lists_the_pickers_models_for_it(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_fakes("1034-real-models");
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    api.accounts_add("claude", "Work", NewAccount::CliSignIn).unwrap();
    // The subject set is the picker's own list for the provider, derived, never hand-listed.
    let ids: Vec<String> = nova_data::Api::list_models()
        .provider("claude")
        .expect("the claude agent")
        .models
        .iter()
        .map(|m| m.id.clone())
        .collect();
    assert!(ids.len() > 3, "more than the scene sample: {ids:?}");
    let (_nova, cx) = cx.add_window_view(move |_, _| {
        Nova::new(Route::SettingsPage("providers/claude".into()), Chrome::Mac)
    });
    // Max Nov 22: an opened provider lists its models right under it, no click.
    settle(cx, |cx| cx.debug_bounds("models-claude-search").is_some());
    for id in &ids {
        assert!(
            cx.debug_bounds(sel(format!("model-star-{id}:false"))).is_some(),
            "{id} is listed in the fold-out"
        );
    }
    assert!(
        cx.debug_bounds("model-star-claude-sonnet-5-5:false").is_none(),
        "no scene sample under the real back end"
    );
}
