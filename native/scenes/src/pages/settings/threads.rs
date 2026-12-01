//! Settings > Chats: what a new chat starts with, and when finished sub-threads tidy themselves away (Max's walk,
//! Nov 22: "the Threads defaults T3 Code has"). Ported from T3 Code's Threads settings (`apps/web/src/components/
//! settings/ProjectDefaultsSettings.tsx` "New threads": model and permissions, and `ArchivedThreadsPanel.tsx`; MIT,
//! T3 Tools Inc.). The logic is theirs, the look is ours (BRAND.md): open rows on hairlines, no boxed cards.
//!
//! Every row is a setting the engine already honours: `default_model` and `permission` in the app settings (new chats
//! start on them, `groupchat::default_member_model`, `turn::mode`), `archive_idle_minutes` in `agent-settings.json`
//! (`routines::start_idle_archive`), and each thread's `archived` flag (`Api::thread_set_archived`).

use gpui::prelude::FluentBuilder;
use gpui::{div, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_kit::controls::Button;
use nova_kit::icons::icon;
use nova_kit::typeface::Role;
use nova_kit::{u, ActiveTheme};

use super::real;
use super::state::update;
use super::ui::{app_setting, brand, choice_of, column, row, table};

/// The idle-archive choices T3 Code offers, as minutes (0 is never).
pub const ARCHIVE_AFTER: [(&str, u32); 5] = [("Never", 0), ("After 1 hour", 60), ("After 12 hours", 720), ("After 1 day", 1440), ("After 1 week", 10080)];

/// The most archived chats the page lists; the rest stay reachable from search.
pub const ARCHIVED_SHOWN: usize = 20;

/// The model button's height and side padding, the same as a Pilot's Model row.
const MODEL_H: f32 = 28.;
const MODEL_PAD: f32 = 10.;

/// What the page shows: read from the person's data, or the sample in a shot.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    /// The default model as (agent, model id); `None` lets each agent start on its own default.
    pub model: Option<(String, String)>,
    pub archive_minutes: u32,
    /// Archived chats, newest first: (thread id, title).
    pub archived: Vec<(i64, SharedString)>,
}

fn sample() -> Shown {
    Shown {
        model: None,
        archive_minutes: 720,
        archived: vec![(9001, "Pricing editor review".into()), (9002, "Fix the login redirect".into())],
    }
}

/// The engine's `agent-settings.json`, the one `Api::agent_settings_set` writes in the app.
fn agent_settings_path(api: &nova_data::Api) -> std::path::PathBuf {
    api.live.get().map(|l| l.data.join("agent-settings.json")).unwrap_or_else(nova_data::seq_shell::agents::settings_path)
}

/// The page's values from the person's data.
pub fn read(api: &nova_data::Api) -> Shown {
    let values = real::settings(api, "app_settings_get", serde_json::json!({})).unwrap_or_default();
    let d = &values["values"]["default_model"];
    let model = match (d["provider"].as_str(), d["model"].as_str()) {
        (Some(p), Some(m)) => Some((p.to_string(), m.to_string())),
        _ => None,
    };
    let archive_minutes = nova_data::sequence_core::router::load(&agent_settings_path(api)).archive_idle_minutes;
    let archived = api
        .store
        .lock()
        .unwrap()
        .threads()
        .unwrap_or_default()
        .into_iter()
        .filter(|t| t.archived)
        .take(ARCHIVED_SHOWN)
        .map(|t| (t.id, SharedString::from(t.title)))
        .collect();
    Shown { model, archive_minutes, archived }
}

/// The word for an idle-archive setting; a value the list does not hold reads as its own minutes.
pub fn archive_word(minutes: u32) -> SharedString {
    ARCHIVE_AFTER.iter().find(|(_, m)| *m == minutes).map(|(w, _)| SharedString::from(*w)).unwrap_or_else(|| format!("After {minutes} min").into())
}

/// The minutes for a picked word.
pub fn archive_minutes(word: &str) -> Option<u32> {
    ARCHIVE_AFTER.iter().find(|(w, _)| *w == word).map(|(_, m)| *m)
}

/// Saves the idle-archive minutes, keeping every other agent setting as it is.
pub fn save_archive(api: &nova_data::Api, minutes: u32) -> Result<(), String> {
    let mut s = nova_data::sequence_core::router::load(&agent_settings_path(api));
    s.archive_idle_minutes = minutes;
    // The file `read` loads and the minute ticker reads in the app (`Api::agent_settings_set` writes the same path
    // there); saved directly so the approval mode in force is not re-applied for a change that is not its.
    nova_data::sequence_core::router::save(&agent_settings_path(api), &s).map_err(|e| e.to_string())
}

/// Saves the default model for new chats (`None`: each agent's own default).
pub fn save_model(api: &nova_data::Api, model: Option<(String, String)>) -> Result<(), String> {
    let v = model.map_or(serde_json::Value::Null, |(p, m)| serde_json::json!({ "provider": p, "model": m }));
    real::settings(api, "app_settings_set", serde_json::json!({ "workspace": serde_json::Value::Null, "patch": { "default_model": v } })).map(drop)
}

/// The model's name in the registry the picker reads ("GPT-6 Luna"), or its id.
fn model_word(agent: &str, model: &str) -> String {
    let reg = nova_data::seq_shell::Api::list_models();
    reg.providers
        .iter()
        .find(|p| p.id == agent)
        .and_then(|p| p.models.iter().find(|m| m.id == model))
        .map(|m| m.label.clone().unwrap_or_else(|| m.name.clone()))
        .unwrap_or_else(|| model.to_string())
}

fn toast_error(e: Option<String>, cx: &mut App) {
    if let Some(e) = e {
        nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Could not save that").detail(e), cx);
    }
}

/// What a model button says beside its logo: the model alone, as the chat box's button does (Max, Nov 25: the logo
/// already names the provider, "Claude Code Opus 5.5" said it twice).
pub(crate) fn button_word(model: &str) -> String {
    model.strip_suffix(crate::chat::dm::DEFAULT_TAIL).unwrap_or(model).to_string()
}

/// The default model's button: the agent's logo and the model, or Automatic; it opens the chat box's picker.
fn model_button(model: &Option<(String, String)>, cx: &mut App) -> impl IntoElement {
    use crate::pages::foundations::{composer::OnPick, model_menu};
    let t = cx.theme().clone();
    let (lead, word, current) = match model {
        Some((agent, id)) => {
            let kind = nova_kit::catalog::Provider::parse(agent).map(super::data::brand_of).unwrap_or("more");
            let word = model_word(agent, id);
            (Some(brand(kind, crate::chat::strip::ROW_LOGO, cx)), button_word(&word), word)
        }
        None => (None, "Automatic".to_string(), String::new()),
    };
    div()
        .id("threads-model")
        .debug_selector(|| "threads-model".into())
        .flex()
        .items_center()
        .gap(u(crate::chat::strip::ROW_LOGO_GAP))
        .h(u(MODEL_H))
        .px(u(MODEL_PAD))
        .rounded_full()
        .border(nova_kit::units::hair(0.5))
        .border_color(t.border_control)
        .cursor_pointer()
        .hover(|s| s.bg(t.hover))
        .children(lead)
        .child(nova_kit::typeface::parted(word, Role::CONTROL, t.text1))
        .child(icon("chevron-down", crate::chat::strip::ROW_CHEVRON, t.text3))
        .on_click(move |e, w, cx| {
            let on_pick: OnPick = std::rc::Rc::new(move |_, _, _, ids, w, cx| {
                let err = nova_data::api(cx).and_then(|api| save_model(&api, ids).err());
                update(w, cx, |s| s.reload());
                toast_error(err, cx);
            });
            let anchor = nova_kit::overlays::context::anchor_at(e.position(), cx);
            model_menu::open(anchor, nova_kit::overlays::Placement::MENU, &current, on_pick, None, w, cx);
        })
}

pub fn page(_window: &mut Window, cx: &mut App) -> Div {
    let shown = nova_data::api(cx).map(|api| read(&api)).unwrap_or_else(sample);

    let new_chats = table("New chats", cx)
        .child(
            row("threads-row-model", "Model")
                .flush()
                .sub("What a new chat runs on until you pick another")
                .right(model_button(&shown.model, cx)),
        )
        .child(
            row("threads-row-permission", "Permissions")
                .flush()
                .sub("How much a new chat may do before it asks")
                .right(app_setting("permission", cx))
                .last(true),
        );

    let options: Vec<SharedString> = ARCHIVE_AFTER.iter().map(|(w, _)| SharedString::from(*w)).collect();
    let after = choice_of("threads-archive-after", archive_word(shown.archive_minutes), options).on_pick(|word, w, cx| {
        let Some(m) = archive_minutes(&word) else { return };
        let err = nova_data::api(cx).and_then(|api| save_archive(&api, m).err());
        update(w, cx, |s| s.reload());
        toast_error(err, cx);
    });
    let archive = table("Archive", cx).child(
        row("threads-row-archive", "Archive finished sub-threads")
            .flush()
            .sub("Once a sub-thread is done and idle this long")
            .right(after)
            .last(true),
    );
    // The archived chats are a list, not a setting: their own table under the timer.
    let mut archived = table("Archived chats", cx);
    let n = shown.archived.len();
    for (i, (id, title)) in shown.archived.iter().enumerate() {
        let (id, sel) = (*id, format!("threads-restore-{i}"));
        let restore = Button::quiet_text(ElementId::Name(sel.clone().into()), "Restore").on_click(move |_, w, cx| {
            let err = nova_data::api(cx).and_then(|api| api.thread_set_archived(id, false).err().map(|e| e.to_string()));
            update(w, cx, |s| s.reload());
            toast_error(err, cx);
        });
        archived = archived.child(
            row(ElementId::Name(format!("threads-archived-{i}").into()), title.clone())
                .flush()
                .role(Role::BODY)
                .right(div().debug_selector(move || sel).child(restore))
                .last(i + 1 == n),
        );
    }
    // None archived: no table (walk r6: no empty-state filler).
    column("Chats", None, cx)
        .child(super::ui::lead(new_chats))
        .child(div().mt(u(super::ui::SECTION_GAP)).child(archive))
        .when(!shown.archived.is_empty(), |c| c.child(div().mt(u(super::ui::SECTION_GAP)).child(archived)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_archive_word_reads_back_as_its_minutes() {
        for (w, m) in ARCHIVE_AFTER {
            assert_eq!(archive_minutes(w), Some(m));
            assert_eq!(archive_word(m).as_ref(), w);
        }
        assert_eq!(archive_word(45).as_ref(), "After 45 min", "a value set elsewhere still reads");
        assert_eq!(archive_minutes("Sometimes"), None);
    }

    /// The engine's default (720) is one of the choices, so a first run shows a word, not minutes.
    #[test]
    fn the_engine_default_is_a_choice() {
        let d = nova_data::sequence_core::router::AgentSettings::default().archive_idle_minutes;
        assert!(archive_minutes(&archive_word(d)).is_some(), "{d}");
    }

    /// Max (Nov 25): beside the Claude Code logo the button said "Claude Code Opus 5.5". It says the model only.
    #[test]
    fn a_model_button_names_the_model_not_the_provider_again() {
        let word = model_word("claude", "default");
        let shown = button_word(&word);
        assert!(!shown.is_empty() && !shown.contains(real::provider_word("claude").as_ref()), "{shown}");
        assert!(!shown.ends_with(crate::chat::dm::DEFAULT_TAIL), "{shown}");
    }
}
