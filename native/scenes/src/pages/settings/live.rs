//! The settings pages follow the core's change events: a settings write anywhere (`settings://changed`, the
//! control documents' `control://changed`), a pilot's change (`pilots://status`) and a note's
//! (`memory://changed`) read the person's data again and redraw. No timer: nothing runs while nothing changes.

use gpui::{App, AppContext, Entity, Global};
use nova_data::AppEvent;

use super::state::Ui;

/// What each topic reads again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reread {
    Settings,
    Pilots,
    Memory,
}

/// The part of the settings state an event changes, or `None` for a topic the pages do not show.
pub fn reread(topic: &str) -> Option<Reread> {
    match topic {
        "settings://changed" | "control://changed" | "connectors://changed" => Some(Reread::Settings),
        "pilots://status" | "teammates://changed" => Some(Reread::Pilots),
        "memory://changed" => Some(Reread::Memory),
        _ => None,
    }
}

struct Follower;

struct Following(#[allow(dead_code)] Entity<Follower>);

impl Global for Following {}

/// Applies visual settings (`theme`, `accent`, `text_size`, `compact_sidebar`, `show_marks`, `restore_last`) from the
/// core's Main settings to the live GPUI app and `ui-settings.json`, so a bot's `settings_change` takes effect at once.
pub fn sync_visuals(cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    let Ok(main) = api.ui_store().lock().unwrap().app_settings(None) else { return };
    let v = &main.values;
    if let Some(choice) = v["theme"].as_str().and_then(crate::pages::foundations::settings::ThemeChoice::parse) {
        if crate::pages::foundations::settings::theme_choice(cx) != choice {
            crate::pages::foundations::settings::apply_theme(choice, cx);
        }
    }
    if let Some(size) = v["text_size"].as_str().and_then(nova_kit::typeface::TextSize::parse) {
        nova_kit::theme::set_text_size(size, cx);
        super::state::persist("settings.text_size", size.word());
    }
    if let Some(accent) = v["accent"].as_str().and_then(super::state::accent_index) {
        if cx.has_global::<Ui>() {
            cx.global_mut::<Ui>().accent = accent;
        }
        super::state::persist("settings.accent", &super::state::accent_hex(accent));
    }
    for key in ["compact_sidebar", "show_marks", "restore_last"] {
        if let Some(on) = v[key].as_bool() {
            super::state::persist(&format!("settings.{key}"), if on { "true" } else { "false" });
        }
    }
}

/// Starts following the bus once (the running app).
pub fn follow(cx: &mut App) {
    let Some(bus) = nova_data::bus(cx) else { return };
    if cx.has_global::<Following>() {
        return;
    }
    super::state::note_live_follower(cx);
    let f = cx.new(|cx| {
        cx.subscribe(&bus, |_, _, ev: &AppEvent, cx| {
            let Some(what) = reread(&ev.topic) else { return };
            if ev.topic == "settings://changed" && super::state::take_local_live_echo(cx) {
                return;
            }
            if what == Reread::Settings {
                sync_visuals(cx);
            }
            if cx.has_global::<Ui>() {
                if what == Reread::Settings {
                    // W1: the values now; only control/connector events change the lists.
                    cx.global_mut::<Ui>().reload_values();
                    if ev.topic != "settings://changed" {
                        super::state::refresh_lists_later(cx);
                    }
                }
                let ui = cx.global_mut::<Ui>();
                match what {
                    Reread::Settings => {}
                    Reread::Pilots => ui.reload_pilots(),
                    Reread::Memory => ui.memory_stale(),
                }
            }
            cx.refresh_windows();
        })
        .detach();
        Follower
    });
    cx.set_global(Following(f));
}
