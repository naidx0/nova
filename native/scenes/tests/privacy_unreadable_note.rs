//! 1137: while the stored privacy document cannot be read, Privacy says in one quiet line that the values shown are
//! the defaults; a readable document, or the Advanced reset, takes the line away. A throwaway back end only.

use gpui::{TestAppContext, VisualTestContext};
use nova_scenes::pages::settings::state;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};

const KEY: &str = "settings.privacy";

fn redraw(cx: &mut VisualTestContext) {
    for _ in 0..2 {
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
    }
}

#[gpui::test]
fn the_privacy_page_says_its_values_are_defaults_only_while_unreadable(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp("privnote1137");
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    api.store.lock().unwrap().set_kv(KEY, r#"{"usage_stats":true}"#).unwrap();
    cx.update(state::ensure);
    cx.update(|cx| cx.global_mut::<state::Ui>().reload());
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("privacy".into()), Chrome::Mac));
    vcx.run_until_parked();
    redraw(vcx);
    assert!(vcx.update(|_, cx| state::ui(cx).real.is_some()), "on the person's (temp) data");
    assert!(vcx.debug_bounds("p-sync").is_some(), "the Privacy page is drawn");
    assert!(vcx.debug_bounds("p-unreadable").is_none(), "a readable document has no note");

    api.store.lock().unwrap().set_kv(KEY, r#"{"usage_stats":true,"from_a_newer_build":1}"#).unwrap();
    redraw(vcx);
    assert!(vcx.debug_bounds("p-unreadable").is_some(), "an unreadable document shows the note");

    vcx.update(state::reset_everything);
    redraw(vcx);
    assert!(vcx.debug_bounds("p-unreadable").is_none(), "the Advanced reset takes the note away");
}
