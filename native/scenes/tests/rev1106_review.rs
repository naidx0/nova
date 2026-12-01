//! Reviewer tests for PR 1106 (1037): written from the done-when before reading the builder's tests.

use gpui::{TestAppContext, VisualTestContext};
use nova_scenes::pages::settings::data::MAIN;
use nova_scenes::pages::settings::{real, state, GROUPS, SYNC_NOTE};
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};
use serde_json::json;

fn open(cx: &mut VisualTestContext, nova: &gpui::Entity<Nova>, slug: &str) {
    cx.update(|_, cx| {
        nova.update(cx, |v, cx| {
            v.route = Route::SettingsPage(slug.into());
            cx.notify();
        })
    });
    cx.run_until_parked();
    for _ in 0..2 {
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
    }
}

fn has(cx: &mut VisualTestContext, sel: &'static str) -> bool {
    cx.debug_bounds(sel).is_some()
}

/// Every row that left Profile is drawn on the page the builder says it moved to.
fn nothing_lost(cx: &mut VisualTestContext, nova: &gpui::Entity<Nova>, real: bool) {
    open(cx, nova, "account");
    assert!(has(cx, "account-me"), "Profile draws the person");
    for gone in ["account-providers", "account-sandbox", "data-folder", "account-export", "start-login"] {
        assert!(!has(cx, gone), "Profile no longer draws {gone}");
    }
    open(cx, nova, "general");
    assert!(has(cx, "start-login"), "General draws Start at login");
    assert!(!has(cx, "account-sandbox"), "General no longer draws Default sandbox");
    open(cx, nova, "devices");
    assert!(has(cx, "account-sandbox"), "Devices draws Pilots run on");
    open(cx, nova, "privacy");
    assert!(has(cx, "p-export"), "Privacy keeps Export everything");
    let right = cx.debug_bounds("p-sync-right").map_or(gpui::px(0.), |b| b.size.width);
    assert!(has(cx, "p-sync") && right == gpui::px(0.), "Privacy keeps the sync row, with no switch (adapted: the switch never did anything)");
    assert!(has(cx, "p-sync-detail"), "the sync row explains itself in visible text");
    assert!(!has(cx, "p-train"), "the training switch is gone");
    open(cx, nova, "advanced");
    assert!(has(cx, "a-logs"), "Advanced keeps the folder row");
    let _ = real;
    open(cx, nova, "providers");
    // Providers page itself renders (the Providers row's link target).
    assert!(cx.update(|_, cx| nova.read(cx).route.clone()) == Route::SettingsPage("providers".into()));
}

#[gpui::test]
fn sample_no_row_lost_and_general_switch_is_the_real_key(cx: &mut TestAppContext) {
    cx.update(nova_kit::theme::init);
    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("general".into()), Chrome::Mac));
    vcx.run_until_parked();
    nothing_lost(vcx, &nova, false);
    open(vcx, &nova, "general");
    let before = vcx.update(|_, cx| state::ui(cx).store.app("start_at_login").on());
    let r = vcx.debug_bounds("start-login-right").expect("the switch");
    vcx.simulate_click(gpui::point(r.center().x, r.center().y), gpui::Modifiers::none());
    vcx.run_until_parked();
    let after = vcx.update(|_, cx| state::ui(cx).store.app("start_at_login").on());
    assert_ne!(before, after, "General's Start at login switch flips the start_at_login setting");
}

#[gpui::test]
fn real_store_no_row_lost_and_login_reads_the_machine(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp("rev1106-real");
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
        state::ensure(cx);
    });
    let (nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("general".into()), Chrome::Mac));
    vcx.run_until_parked();
    assert!(vcx.update(|_, cx| state::ui(cx).real.is_some()));
    nothing_lost(vcx, &nova, true);
    // The General row's switch is the machine's state (read only here: clicking would write the OS login items).
    let api = vcx.update(|_, cx| nova_data::api(cx).unwrap());
    let on = vcx.update(|_, cx| state::ui(cx).store.app("start_at_login").on());
    assert_eq!(on, api.start_at_login());
    // Pilots run on (Devices) saves the `sandbox` key the core's pilot_place reads (new-thread plan slice 5).
    let opts = vcx.update(|_, cx| state::ui(cx).options("sandbox"));
    assert!(!opts.is_empty(), "Pilots run on has choices");
    let pick = opts.last().unwrap().to_string();
    let refused = vcx.update(|_, cx| state::save(MAIN, "sandbox", nova_scenes::pages::settings::data::Val::Text(pick.clone().into()), cx));
    assert_eq!(refused, None);
    assert_eq!(vcx.update(|_, cx| state::ui(cx).store.app("sandbox").text().to_string()), pick);
    let kept = api.store.lock().unwrap().app_settings(None).unwrap().values["sandbox"].as_str().map(String::from);
    assert!(kept.is_some(), "the core keeps it where pilot_place reads it");
}

#[gpui::test]
fn an_old_privacy_doc_with_provider_training_loads_and_saves(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp("rev1106-old");
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
        state::ensure(cx);
    });
    let api = cx.update(|cx| nova_data::api(cx).unwrap());
    real::settings(&api, "privacy_set", json!({ "provider_training": true, "sync_chats": true, "delete_after_days": 30 })).unwrap();
    // Raw old doc too: write the kv directly as an old build would have.
    {
        let st = api.store.lock().unwrap();
        st.set_kv("settings.privacy", r#"{"sync_chats":true,"provider_training":true,"delete_after_days":30,"require_touch_id":true,"crash_reports":false,"usage_stats":false}"#).unwrap();
    }
    cx.update(|cx| cx.global_mut::<state::Ui>().reload());
    assert!(!cx.update(|cx| state::ui(cx).store.keys().iter().any(|k| k == "sync_chats")), "the old doc loads; the page keeps no sync switch (adapted)");
    assert_eq!(cx.update(|cx| state::ui(cx).store.app("delete_after").text().to_string()), "30 days");
    // Saving another privacy value: no crash, no refusal, the old key not rewritten by the page.
    let refused = cx.update(|cx| state::save(MAIN, "touch_id", nova_scenes::pages::settings::data::Val::On(false), cx));
    assert_eq!(refused, None);
    let p = real::settings(&api, "privacy_get", json!({})).unwrap();
    assert_eq!(p["require_touch_id"], false);
    // 1107: the core drops both old keys on load; the old document's real values are kept.
    assert_eq!(p["delete_after_days"], 30, "the old doc's real values survive the migration");
    assert!(p.get("sync_chats").is_none(), "the old sync key loads and is dropped (1107)");
    assert!(p.get("provider_training").is_none(), "the old training key loads and is dropped (1107)");
    assert!(real::home("train").is_none(), "no page key maps to provider_training");
}

#[test]
fn no_account_or_login_words_and_pilot_capitalised() {
    for (_, pages) in GROUPS {
        for (slug, _, _, label) in *pages {
            assert_ne!(*label, "Account", "{slug} is labelled Account");
        }
    }
    for s in [SYNC_NOTE] {
        let l = s.to_lowercase();
        for w in ["account", "sign in", "sign-in", "log in", "login", "signed"] {
            assert!(!l.contains(w), "{s:?} says {w}");
        }
        assert!(!s.contains("pilot"), "Pilot is capitalised");
    }
}
