//! Guardrails in Settings (the workspace controls; docs/sidebar-clean-plan.md had them as an edge): Main's
//! "Ask before" card, the actions a Pilot that is not on Full access asks before once turned on; while Pilots decide
//! (every Pilot on Full access, which never asks) the card is not drawn and the saved set is kept. Permissions, the spend limit
//! and parallel runs were already in Settings; the guardrails were only on Needs you. They are one global set
//! (`guardrails_get` and `guardrails_set`), so only Main draws them, as it draws Permissions; Needs you's Controls card
//! edits the same set.

use gpui::{div, App, ElementId, Global, InteractiveElement, ParentElement};
use nova_kit::controls::Toggle;
use nova_kit::typeface::Role;
use serde_json::{json, Value};

use super::ui::{row, open_section};
use crate::pages::home::real::GUARD_WORDS;
use crate::pages::home::GUARDRAILS;

/// The card's title.
pub const TITLE: &str = "Ask before";

/// The sample's set when there is no store: the scenes draw it, a switch flips it here.
#[derive(Default)]
struct Sample([bool; 5]);
impl Global for Sample {}

/// Which guardrails are on, in [`GUARDRAILS`] order: the store's set, else the sample's.
pub fn read(cx: &mut App) -> [bool; 5] {
    match nova_data::api(cx) {
        Some(api) => {
            let g = api.home_call("guardrails_get", json!({})).unwrap_or_default();
            let on: Vec<&str> = g["ask_before"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
            GUARD_WORDS.map(|w| on.contains(&w))
        }
        None => cx.default_global::<Sample>().0,
    }
}

/// Turns guardrail `i` on or off and saves the whole set.
fn set(i: usize, on: bool, cx: &mut App) {
    let mut now = read(cx);
    now[i] = on;
    match nova_data::api(cx) {
        Some(api) => {
            let words: Vec<&str> = GUARD_WORDS.iter().zip(now).filter(|(_, on)| *on).map(|(w, _)| *w).collect();
            if let Err(e) = api.home_call("guardrails_set", json!({ "ask_before": words })) {
                nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Could not save the guardrails").detail(e.to_string()), cx);
            }
        }
        None => cx.default_global::<Sample>().0 = now,
    }
    cx.refresh_windows();
}

/// Whether the guardrails can apply: not while every Pilot's default is Full access (Home's "Pilots decide"). Without a
/// store the sample starts on Full access, as Home's does.
pub fn shown(cx: &mut App) -> bool {
    use nova_data::sequence_core::pilots::Permission;
    nova_data::api(cx).is_some_and(|api| api.pilot_defaults_get().map_or(true, |d| d.permission != Some(Permission::FullAutonomy)))
}

/// Main's "Ask before" card: a row and a switch for each guardrail (`ws-guardrail-<i>`).
pub fn card(cx: &mut App) -> gpui::Div {
    let on = read(cx);
    let mut c = open_section(TITLE, None, cx).debug_selector(|| "ws-guardrails".into());
    for (i, (text, _)) in GUARDRAILS.iter().enumerate() {
        let sel = format!("ws-guardrail-{i}");
        let sw = Toggle::new(ElementId::Name(sel.clone().into()), on[i]).on_change(move |v, _, cx| set(i, v, cx));
        let r = row(ElementId::Name(format!("ws-guardrail-row-{i}").into()), *text).flush().role(Role::BODY).last(i + 1 == GUARDRAILS.len());
        c = c.child(r.right(div().debug_selector(move || sel).child(sw)));
    }
    c
}
