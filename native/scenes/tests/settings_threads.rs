//! Settings > Chats (B4, after T3 Code's Threads settings): every row is a setting the engine honours, read from and
//! written to the person's data, and an archived chat comes back with Restore.

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use nova_data::Api;
use nova_scenes::pages::settings::threads;
use nova_scenes::Nova;
use nova_shell::{Chrome, Route};
use std::sync::Arc;

fn boot(cx: &mut TestAppContext, tag: &str) -> Arc<Api> {
    cx.executor().allow_parking();
    let booted = nova_data::testing::boot_temp(tag);
    cx.update(|cx| {
        nova_kit::theme::init(cx);
        nova_data::install(booted, cx);
    });
    cx.update(|cx| nova_data::api(cx).unwrap())
}

fn open(cx: &mut TestAppContext) -> &mut VisualTestContext {
    let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage("threads".into()), Chrome::Win));
    vcx.run_until_parked();
    vcx
}

#[gpui::test]
fn the_rows_save_to_the_settings_the_engine_reads(cx: &mut TestAppContext) {
    let api = boot(cx, "settings-threads-save");
    // Idle archive: agent-settings.json, the file the minute ticker loads.
    threads::save_archive(&api, 60).unwrap();
    assert_eq!(threads::read(&api).archive_minutes, 60);
    threads::save_archive(&api, 0).unwrap();
    assert_eq!(threads::read(&api).archive_minutes, 0, "Never");
    // The default model: the app setting new chats start on.
    threads::save_model(&api, Some(("codex".into(), "gpt-5".into()))).unwrap();
    assert_eq!(threads::read(&api).model, Some(("codex".to_string(), "gpt-5".to_string())));
    let app = api.store.lock().unwrap().app_settings(None).unwrap();
    assert_eq!(app.values["default_model"]["provider"], "codex");
    threads::save_model(&api, None).unwrap();
    assert_eq!(threads::read(&api).model, None, "Automatic again");
}

#[gpui::test]
fn the_page_draws_its_rows_and_restore_brings_a_chat_back(cx: &mut TestAppContext) {
    let api = boot(cx, "settings-threads-restore");
    let id = {
        let s = api.store.lock().unwrap();
        let id = s.create_thread("Pricing editor review", "claude", None).unwrap();
        s.set_archived(id, true, nova_data::sequence_core::store::ArchiveSource::Menu).unwrap();
        id
    };
    let vcx = open(cx);
    for sel in ["threads-row-model", "threads-model", "threads-row-archive", "threads-archived-0"] {
        assert!(vcx.debug_bounds(sel).is_some(), "{sel} is drawn");
    }
    // Contract change (full auto 2e): every chat runs on its agent's own permissions, so New chats has no Permissions row.
    assert!(vcx.debug_bounds("threads-row-permission").is_none(), "no Permissions row");
    assert!(vcx.debug_bounds("threads-none-archived").is_none(), "one chat is archived");
    let restore = vcx.debug_bounds("threads-restore-0").expect("its Restore");
    vcx.simulate_click(restore.center(), Modifiers::none());
    vcx.run_until_parked();
    assert!(!api.store.lock().unwrap().thread(id).unwrap().unwrap().archived, "back in the list");
    // Contract change (people can interpret things, so minimal friction in
    // their interfaces; was a "None yet" line): with none archived, the Archived chats table goes.
    assert!(vcx.debug_bounds("table-Archived chats-top").is_none() && vcx.debug_bounds("threads-archived-0").is_none(), "and the table with it");
}

/// Chats is a plain-row page: its column caps where Notifications' does, so the two share a left edge, and
/// Needs you and Let urgent through keep the line that says what the title cannot.
#[gpui::test]
fn chats_lines_up_with_the_other_row_pages(cx: &mut TestAppContext) {
    boot(cx, "settings-threads-edge");
    let left = |cx: &mut TestAppContext, slug: &str| {
        let (_nova, vcx) = cx.add_window_view(|_, _| Nova::new(Route::SettingsPage(slug.to_string().into()), Chrome::Win));
        vcx.run_until_parked();
        let b = vcx.debug_bounds("settings-column").expect("the column");
        if slug == "notifications" {
            for sel in ["n-waiting-detail", "q-urgent-detail"] {
                assert!(vcx.debug_bounds(sel).is_some(), "{sel} is drawn");
            }
        }
        (b.left(), b.size.width)
    };
    let (chats, notes) = (left(cx, "threads"), left(cx, "notifications"));
    assert_eq!(chats, notes, "same left edge and width");
}

/// With nothing archived, Archived chats drew its group card empty, a grey bar, with "None yet" under it
/// on the page. Contract change (people can interpret things, so minimal
/// friction in their interfaces; was the "None yet" line inside the card): with nothing archived there is no card
/// and no line; the rows above it stay.
#[gpui::test]
fn none_archived_draws_no_archived_card(cx: &mut TestAppContext) {
    boot(cx, "settings-threads-none");
    let vcx = open(cx);
    assert!(vcx.debug_bounds("threads-row-archive").is_some(), "control: the page is drawn");
    assert!(vcx.debug_bounds("table-Archived chats-top").is_none(), "no Archived chats card");
    assert!(vcx.debug_bounds("threads-none-archived").is_none(), "no None yet");
}
