// Single integration test binary so Cargo links one GPUI executable instead of one per file.
// New test files in this folder must be added here (or as [[test]] in Cargo.toml); the guard test below enforces it.

#[path = "agent_page.rs"]
mod agent_page;
#[path = "appearance_defaults.rs"]
mod appearance_defaults;
#[path = "browser_controls.rs"]
mod browser_controls;
#[path = "decision_buttons.rs"]
mod decision_buttons;
#[path = "details_header.rs"]
mod details_header;
#[path = "pilot_details.rs"]
mod pilot_details;
#[path = "live_focus.rs"]
mod live_focus;
#[path = "pilot_look_and_focus.rs"]
mod pilot_look_and_focus;
#[path = "describe_real.rs"]
mod describe_real;
#[path = "dm_panel_lines.rs"]
mod dm_panel_lines;
#[path = "dm_settings_anchor.rs"]
mod dm_settings_anchor;
#[path = "fresh_profile_save.rs"]
mod fresh_profile_save;
#[path = "home_factory.rs"]
mod home_factory;
#[path = "interaction_budget.rs"]
mod interaction_budget;
#[path = "import_failures.rs"]
mod import_failures;
#[path = "import_offer.rs"]
mod import_offer;
#[path = "import_report.rs"]
mod import_report;
#[path = "import_sessions.rs"]
mod import_sessions;
#[path = "local_agent_card.rs"]
mod local_agent_card;
#[path = "box_model.rs"]
mod box_model;
#[path = "card_corners.rs"]
mod card_corners;
#[path = "menu_anchor.rs"]
mod menu_anchor;
#[path = "menu_first_frame.rs"]
mod menu_first_frame;
#[path = "menu_open.rs"]
mod menu_open;
#[path = "memory_notes.rs"]
mod memory_notes;
#[path = "memory_page.rs"]
mod memory_page;
#[path = "modal_cards.rs"]
mod modal_cards;
#[path = "motion_pass.rs"]
mod motion_pass;
#[path = "model_picker_prefs.rs"]
mod model_picker_prefs;
#[path = "motion_real.rs"]
mod motion_real;
#[path = "nav_mouse.rs"]
mod nav_mouse;
#[path = "no_check_on_foreground.rs"]
mod no_check_on_foreground;
#[path = "no_ellipsis.rs"]
mod no_ellipsis;
#[path = "old_stores.rs"]
mod old_stores;
#[path = "overlay_route.rs"]
mod overlay_route;
#[path = "pages_menu.rs"]
mod pages_menu;
#[path = "pane_split.rs"]
mod pane_split;
#[path = "perf_ui.rs"]
mod perf_ui;
#[path = "picture_formats.rs"]
mod picture_formats;
#[path = "settings_fps.rs"]
mod settings_fps;
#[path = "team_file.rs"]
mod team_file;
#[path = "text_size_safe.rs"]
mod text_size_safe;
#[path = "targeted_redraws.rs"]
mod targeted_redraws;
#[path = "toggle_speed.rs"]
mod toggle_speed;
#[path = "pilot_agent.rs"]
mod pilot_agent;
#[path = "pilot_pages.rs"]
mod pilot_pages;
#[path = "privacy_unreadable_note.rs"]
mod privacy_unreadable_note;
#[path = "profile_usage.rs"]
mod profile_usage;
#[path = "providers_models.rs"]
mod providers_models;
#[path = "model_picker_t3.rs"]
mod model_picker_t3;
#[path = "providers_models_cache.rs"]
mod providers_models_cache;
#[path = "providers_models_edit.rs"]
mod providers_models_edit;
#[path = "models_refresh.rs"]
mod models_refresh;
#[path = "providers_models_real.rs"]
mod providers_models_real;
#[path = "providers_models_review.rs"]
mod providers_models_review;
#[path = "providers_page.rs"]
mod providers_page;
#[path = "providers_plans.rs"]
mod providers_plans;
#[path = "provider_tools.rs"]
mod provider_tools;
#[path = "quiet_text_hits.rs"]
mod quiet_text_hits;
#[path = "quit_while_woken.rs"]
mod quit_while_woken;
#[path = "real_glue.rs"]
mod real_glue;
#[path = "registry_card.rs"]
mod registry_card;
#[path = "rest_pose.rs"]
mod rest_pose;
#[path = "first_pilot_save.rs"]
mod first_pilot_save;
#[path = "memory_stored_rows.rs"]
mod memory_stored_rows;
#[path = "settings_rows_kept.rs"]
mod settings_rows_kept;
#[path = "pilot_rows_remove.rs"]
mod pilot_rows_remove;
#[path = "model_menu_opens_on_ids.rs"]
mod model_menu_opens_on_ids;
#[path = "real_backend_parking.rs"]
mod real_backend_parking;
#[path = "surface_buttons.rs"]
mod surface_buttons;
#[path = "one_composer.rs"]
mod one_composer;
#[path = "channel_said.rs"]
mod channel_said;
#[path = "chat_box.rs"]
mod chat_box;
#[path = "notes_and_devices_buttons.rs"]
mod notes_and_devices_buttons;
#[path = "back_forward.rs"]
mod back_forward;
#[path = "route_history.rs"]
mod route_history;
#[path = "row_hover.rs"]
mod row_hover;
#[path = "search_fields.rs"]
mod search_fields;
#[path = "web_search_row.rs"]
mod web_search_row;
#[path = "settings_account.rs"]
mod settings_account;
#[path = "settings_memory_stored.rs"]
mod settings_memory_stored;
#[path = "settings_nav.rs"]
mod settings_nav;
#[path = "settings_threads.rs"]
mod settings_threads;
#[path = "settings_real.rs"]
mod settings_real;
#[path = "settings_rows.rs"]
mod settings_rows;
#[path = "shortcut_reset.rs"]
mod shortcut_reset;
#[path = "shell_rings.rs"]
mod shell_rings;
#[path = "sidebar_direct_add.rs"]
mod sidebar_direct_add;
#[path = "sidebar_keys.rs"]
mod sidebar_keys;
#[path = "sidebar_recent.rs"]
mod sidebar_recent;
#[path = "sidebar_resize.rs"]
mod sidebar_resize;
#[path = "skills_real.rs"]
mod skills_real;
#[path = "preview_media.rs"]
mod preview_media;
#[path = "smooth_scroll.rs"]
mod smooth_scroll;
#[path = "surfaces.rs"]
mod surfaces;
#[path = "two_line_cards.rs"]
mod two_line_cards;
#[path = "chat_core.rs"]
mod chat_core;
#[path = "sub_thread_reports.rs"]
mod sub_thread_reports;

#[test]
fn every_test_file_is_registered() {
    // Derived, not hand-listed (a second list here once missed registry_card.rs): a file is registered by its
    // `#[path]` line above or by a `[[test]]` path in Cargo.toml.
    fn quoted(text: &str, key: &str) -> Vec<String> {
        text.lines().filter_map(|l| l.trim().strip_prefix(key)).filter_map(|rest| rest.split('"').nth(1)).map(str::to_string).collect()
    }
    let mut registered: std::collections::BTreeSet<String> = quoted(include_str!("integration.rs"), "#[path = ").into_iter().collect();
    registered.extend(quoted(include_str!("../Cargo.toml"), "path = ").into_iter().filter_map(|p| p.strip_prefix("tests/").map(str::to_string)));
    registered.insert("integration.rs".into());
    assert!(registered.contains("two_line_cards.rs") && registered.contains("model_menu_ids.rs"), "control: both ways of registering are read: {registered:?}");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut names: Vec<String> = std::fs::read_dir(&dir).expect("read tests/").map(|e| e.expect("dir entry").file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".rs")).collect();
    let unregistered = |names: &[String]| names.iter().filter(|n| !registered.contains(n.as_str())).cloned().collect::<Vec<_>>();
    names.push("planted_unregistered.rs".into());
    assert_eq!(unregistered(&names), ["planted_unregistered.rs"], "unregistered test file(s) in tests/ (add a #[path] line to tests/integration.rs or a [[test]] to Cargo.toml); the planted name must be the only one");
}
