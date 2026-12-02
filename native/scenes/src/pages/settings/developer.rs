//! 607 Providers and keys; 608-611 its Models, Coding apps and Rules tabs. The long Developer page (625) that drew the
//! same cards again is gone: its route opens Providers. On the person's data the Coding apps card lists the
//! agent programs on this computer with their versions and sign-in (`clis`), and Connect opens the CLI's own sign-in.

use gpui::prelude::FluentBuilder;
use gpui::{div, AnyElement, App, Div, ElementId, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_data::seq_shell::providers::LocalModels;
use nova_data::Api;
use nova_kit::controls::segmented::{PICK_PAD, PICK_WORD};
use nova_kit::controls::{Button, Segmented};
use nova_kit::icons::icon;
use nova_kit::typeface::{label, mono, Role};
use nova_kit::{u, ActiveTheme};
use nova_kit::units::sp_3;

use super::clis::{self, Cli, SignIn};
use super::data::{self, Val};
use super::state::{set_app, ui, update};
use super::ui::{app_setting, app_switch, brand, choice, choice_of, column, gap, glyph, line, meta, row, open_section, table_head, text_button};
use super::{go, Sub};

/// The agent programs on the person's data (`None`: the sample).
fn real_clis(cx: &mut App) -> Option<(Vec<Cli>, bool)> {
    let e = clis::clis(cx)?;
    let c = e.read(cx);
    // Before the first check ends, every known agent shows as being checked.
    let list = if c.checked { c.list.clone() } else { clis::known() };
    Some((list, !c.checked))
}

/// Each installed CLI's latest release the last check found.
fn latest_list(cx: &mut App) -> Vec<(String, String)> {
    clis::clis(cx).map(|e| e.read(cx).latest.clone()).unwrap_or_default()
}

fn connect_button(i: usize, cli: &Cli) -> Button {
    let cli = cli.clone();
    Button::setting(ElementId::Name(format!("agent-connect-{i}").into()), "Connect", nova_kit::controls::ButtonKind::Secondary).on_click(move |_, _, cx| clis::connect(cli.clone(), cx))
}

/// The local providers the card scans: (id, name).
const LOCAL: [(&str, &str); 2] = [("ollama", "Ollama"), ("lmstudio", "LM Studio")];

/// A scan result as its row says it, and whether it found models (the muted text is for "Not running").
pub fn local_words(l: &LocalModels) -> (String, bool) {
    match (l.reason, l.models.len()) {
        (Some(_), _) | (None, 0) => ("Not running".into(), false),
        (None, 1) => ("1 model installed".into(), true),
        (None, n) => (format!("{n} models installed"), true),
    }
}

/// The scenes' scan: Ollama with three models, LM Studio not running (the sample never asks the network).
fn local_sample(kind: &str) -> LocalModels {
    match kind {
        "ollama" => LocalModels { models: ["llama3.2:3b", "qwen2.5-coder:7b", "gemma3:4b"].map(String::from).to_vec(), reason: None },
        _ => LocalModels { models: vec![], reason: Some("not running") },
    }
}

/// The last scan of each local provider, which rows are unfolded, and whether the first scan has been asked.
#[derive(Default)]
struct Scans {
    found: std::collections::HashMap<&'static str, LocalModels>,
    open: std::collections::HashSet<&'static str>,
    asked: bool,
}
impl gpui::Global for Scans {}

/// Asks each provider's port off the UI thread (2 s at most each), then redraws.
fn scan(kinds: Vec<&'static str>, cx: &mut App) {
    for kind in kinds {
        cx.default_global::<Scans>().found.remove(kind);
        cx.spawn(async move |cx| {
            let got = cx.background_executor().spawn(async move { Api::local_models(kind) }).await;
            cx.update(|cx| {
                cx.default_global::<Scans>().found.insert(kind, got);
                cx.refresh_windows();
            });
        })
        .detach();
    }
    cx.refresh_windows();
}

/// What the card knows of one provider (`None`: the scan is still out). On the person's data the first draw asks.
fn local_state(kind: &'static str, cx: &mut App) -> Option<LocalModels> {
    if crate::pages::home::platform::empty_workspace() {
        return Some(LocalModels { models: vec![], reason: Some("not running") });
    }
    if nova_data::api(cx).is_none() {
        return Some(local_sample(kind));
    }
    if !std::mem::replace(&mut cx.default_global::<Scans>().asked, true) {
        scan(LOCAL.iter().map(|l| l.0).collect(), cx);
    }
    cx.default_global::<Scans>().found.get(kind).cloned()
}

pub(super) fn local_models_card(cx: &mut App) -> Div {
    let chip = glyph("cpu", "laptop");
    let mut card = open_section("Local models", None, cx);
    // The fold slot is kept only while a row has models to unfold: an empty one left Scan a wider gap than any other
    // control on the card's 16 row padding (Nov 27 walk).
    let folds = LOCAL.iter().any(|(kind, _)| local_state(kind, cx).is_some_and(|l| !l.models.is_empty()));
    for (n, (kind, name)) in LOCAL.into_iter().enumerate() {
        let t = cx.theme().clone();
        let found = local_state(kind, cx);
        let (words, installed) = found.as_ref().map_or(("Scanning".to_string(), false), local_words);
        let models = found.map(|l| l.models).unwrap_or_default();
        let unfolded = !models.is_empty() && cx.default_global::<Scans>().open.contains(kind);
        let rescan = Button::setting(ElementId::Name(format!("{kind}-scan").into()), "Scan", nova_kit::controls::ButtonKind::Secondary).on_click(move |_, _, cx| {
            if nova_data::api(cx).is_some() {
                scan(vec![kind], cx);
            }
        });
        let scan_sel = format!("local-{kind}-scan");
        let mut right = div().flex().items_center().gap(u(12.)).child(label(words, Role::SECONDARY, if installed { t.text2 } else { t.text3 })).child(div().debug_selector(move || scan_sel).child(rescan));
        // The shared trailing slot (607): the fold chevron on a row with models, reserved empty where there is
        // nothing to unfold, so LM Studio's Scan and Ollama's share one right edge.
        let fold = (!models.is_empty()).then(|| {
            div()
                .id(ElementId::Name(format!("{kind}-fold").into()))
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    let open = &mut cx.default_global::<Scans>().open;
                    if !open.remove(kind) {
                        open.insert(kind);
                    }
                    cx.refresh_windows();
                })
                .child(icon(if unfolded { "chevron-down" } else { "chevron-right" }, 12., t.text3))
                .into_any_element()
        });
        if folds {
            right = right.child(super::providers::trail(format!("local-{kind}-trail"), fold));
        }
        let last = n + 1 == LOCAL.len() && !unfolded;
        card = card.child(row(format!("local-{kind}"), name).flush().lead(brand(kind, 14., cx), 15., 39.).role(Role::BODY).right(right).last(last));
        if unfolded {
            for (i, m) in models.iter().enumerate() {
                let last = n + 1 == LOCAL.len() && i + 1 == models.len();
                card = card.child(row(format!("local-{kind}-model-{i}"), m.clone()).flush().lead(nova_kit::catalog::model_icon(m).map_or_else(|| div().size(u(12.)).into_any_element(), |i| icon(i, 12., t.text3).into_any_element()), 40., 64.).title_color(t.text2).last(last));
            }
        }
    }
    card
}

/// Agent rows are one line each, the kit's list-row height, as every Settings list's rows are.
pub const AGENT_ROW: f32 = nova_kit::controls::ITEM_H;
/// An agent's logo at the kit's row icon size, centred in its lead column, and where its name starts: the kit row's.
pub const AGENT_LOGO: f32 = nova_kit::controls::LEAD_ICON;
pub const AGENT_LOGO_X: f32 = nova_kit::controls::item::ITEM_PAD + (nova_kit::controls::LEAD - AGENT_LOGO) / 2.0;
pub const AGENT_TITLE_X: f32 = nova_kit::controls::ITEM_TEXT_X;
/// Where an agent's version starts: the column every Settings list shares.
pub const AGENT_VERSION_X: f32 = super::ui::DETAIL_X;

/// Add coding app: any ACP agent of the person's own, by its program and arguments (T3 Code's "Local ACP command").
/// The agents Sequence knows are already on the list, each one click to install, get, sign in or update (review 8).
/// It heads the Coding apps section, so it names what it adds by that section's word (walk r6: one thing, one name).
fn add_agent_button() -> Button {
    Button::setting("add-agent", "Add coding app", nova_kit::controls::ButtonKind::Secondary).icon("plus").on_click(go("agents/new"))
}

/// Where an agent's update stands: running in the background, or failed with the last line it printed.
#[derive(Clone, Debug, PartialEq)]
pub enum UpdateRun {
    Updating,
    Failed(String),
}

#[derive(Default)]
struct UpdateRuns(Vec<(String, UpdateRun)>);

impl gpui::Global for UpdateRuns {}

pub fn update_run(kind: &str, cx: &App) -> Option<UpdateRun> {
    cx.try_global::<UpdateRuns>().and_then(|g| g.0.iter().find(|(k, _)| k == kind).map(|(_, r)| r.clone()))
}

pub fn set_update_run(kind: &str, run: Option<UpdateRun>, cx: &mut App) {
    let mut all = cx.try_global::<UpdateRuns>().map(|g| g.0.clone()).unwrap_or_default();
    all.retain(|(k, _)| k != kind);
    all.extend(run.map(|r| (kind.to_string(), r)));
    cx.set_global(UpdateRuns(all));
    cx.refresh_windows();
}


/// Record the end of a managed update on the same state its pill reads.
pub fn finish_update(kind: &str, done: &Result<(), String>, cx: &mut App) {
    match done {
        Ok(()) => set_update_run(kind, None, cx),
        Err(e) => set_update_run(kind, Some(UpdateRun::Failed(e.clone())), cx),
    }
}

/// "Update": the CLI's own update command runs in the background (`cli_update`); the version is read again when it
/// is done, and a failure keeps its one-line reason for the Retry pill.
pub fn start_update(kind: String, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    if update_run(&kind, cx) == Some(UpdateRun::Updating) {
        return;
    }
    set_update_run(&kind, Some(UpdateRun::Updating), cx);
    let managed = kind == "antigravity"
        || clis::clis(cx).is_some_and(|e| {
            e.read(cx).list.iter().any(|c| c.kind == kind && clis::managed_cli_path(&c.kind, c.path.as_deref()))
        });
    if managed {
        if let Some(mut cli) = clis::clis(cx).and_then(|e| e.read(cx).list.iter().find(|c| c.kind == kind).cloned()) {
            cli.install = Some(clis::Install::Managed { provider: kind.clone(), method: "Sequence" });
            clis::install_update(cli, cx);
        } else {
            set_update_run(&kind, Some(UpdateRun::Failed("the agent is not listed".into())), cx);
        }
        return;
    }
    let k = kind.clone();
    let task = cx.background_executor().spawn(async move { nova_data::seq_shell::rt::block_on(api.cli_update(k)) });
    cx.spawn(async move |cx| {
        let done = task.await;
        cx.update(|cx| match done {
            Ok(_) => {
                set_update_run(&kind, None, cx);
                clis::refresh_one(&kind, cx);
            }
            Err(e) => set_update_run(&kind, Some(UpdateRun::Failed(e)), cx),
        });
    })
    .detach();
}

/// The update tooltip's words (review 8, T3 Code names the version): the version it moves to, the latest when it is
/// known, else the floor Sequence needs, else "Update to latest".
/// A version under the floor Sequence supports: the version, then an alert glyph that names the floor on hover.
fn unsupported(i: usize, version: String, tip: String, cx: &App) -> Div {
    use nova_kit::overlays::KitTooltip;
    let t = cx.theme().clone();
    let sel = format!("agent-unsupported-{i}");
    div().flex().items_center().gap(u(sp_3)).child(label(version, Role::META, t.text3)).child(
        div().id(ElementId::Name(sel.clone().into())).debug_selector(move || sel).flex_none().kit_tooltip(tip).child(icon("alert-triangle", 12., t.warn)),
    )
}

pub fn update_words(line: &clis::ProviderLine) -> String {
    match line.latest.as_deref().or(line.min.as_deref()) {
        Some(v) => format!("Update to {v}"),
        None => "Update to latest".into(),
    }
}

/// "Update": the quiet secondary pill, its target version on hover, running the CLI's own update command in the
/// background; then the spinner with "Updating\u{2026}"; then the new version, or "Update failed" with the reason and
/// a Retry pill.
fn update_pill(i: usize, kind: &str, tip: String, window: &mut Window, cx: &App) -> gpui::AnyElement {
    use nova_kit::overlays::KitTooltip;
    let t = cx.theme().clone();
    let kind = kind.to_string();
    let pill = move |label_: SharedString, kind: String| {
        div()
            .id(ElementId::Name(format!("agent-update-tip-{i}").into()))
            .kit_tooltip(tip.clone())
            .debug_selector(move || format!("agent-update-{i}"))
            .child(Button::setting(ElementId::Name(format!("agent-update-{i}").into()), label_, nova_kit::controls::ButtonKind::Secondary).on_click(move |_, _, cx| start_update(kind.clone(), cx)))
    };
    match update_run(&kind, cx) {
        None => pill("Update".into(), kind).into_any_element(),
        Some(UpdateRun::Updating) => div().debug_selector(move || format!("agent-updating-{i}")).flex().items_center().gap(u(sp_3)).child(nova_kit::controls::spinner(10., t.text3, window, cx)).child(meta("Updating\u{2026}", cx)).into_any_element(),
        Some(UpdateRun::Failed(reason)) => div()
            .flex()
            .items_center()
            .gap(u(8.))
            .child(meta(reason, cx).max_w(u(260.)).truncate())
            .child(
                div()
                    .debug_selector(move || format!("agent-update-failed-{i}"))
                    .flex()
                    .items_center()
                    .gap(u(sp_3))
                    .child(icon("alert-triangle", 12., t.bad_text))
                    .child(label("Update failed", Role::META, t.bad_text)),
            )
            .child(pill("Retry".into(), kind))
            .into_any_element(),
    }
}

/// A missing agent's right side (1038): Install, the settings-row pill running the command `clis::install_spec`
/// resolved for this computer; "Installing" while it runs; "Not installed" where Sequence knows no installer here.
fn not_installed(i: usize, a: &Cli, loading: bool, cx: &mut App) -> gpui::AnyElement {
    let installing = clis::clis(cx).is_some_and(|e| e.read(cx).installing.contains(&a.kind));
    match (&a.install, loading, installing) {
        (_, true, _) => meta("Checking", cx).into_any_element(),
        (_, _, true) => {
            let kind = a.kind.clone();
            let managed = matches!(a.install, Some(clis::Install::Managed { .. }));
            div().debug_selector(move || format!("agent-installing-{i}")).flex().items_center().gap(u(sp_3)).child(meta("Installing\u{2026}", cx)).when(managed, |d| {
                d.child(div().debug_selector(move || format!("agent-install-cancel-{i}")).flex_none().child(Button::setting(ElementId::Name(format!("agent-install-cancel-{i}").into()), "Cancel", nova_kit::controls::ButtonKind::Secondary).on_click(move |_, _, cx| {
                    if let Some(api) = nova_data::api(cx) {
                        let state = api.provider_install_state(&kind);
                        if let Some(operation) = state.operation_id {
                            let _ = api.provider_install_cancel(&operation);
                        }
                    }
                })))
            }).into_any_element()
        }
        (Some(clis::Install::Page { url }), ..) => {
            let url = *url;
            div()
                .debug_selector(move || format!("agent-get-{i}"))
                .child(Button::setting(ElementId::Name(format!("agent-get-{i}").into()), GET_IT, nova_kit::controls::ButtonKind::Secondary).arrow().on_click(move |_, _, cx| cx.open_url(url)))
                .into_any_element()
        }
        (Some(_), ..) => {
            let cli = a.clone();
            div()
                .debug_selector(move || format!("agent-install-{i}"))
                .child(Button::setting(ElementId::Name(format!("agent-install-{i}").into()), "Install", nova_kit::controls::ButtonKind::Secondary).on_click(move |_, _, cx| clis::install_and_check(cli.clone(), cx)))
                .into_any_element()
        }
        // Review 8 ("one click"): with no installer here, Get it opens the vendor's own install page.
        (None, ..) => match clis::install_page(&a.kind) {
            Some(url) => div()
                .debug_selector(move || format!("agent-get-{i}"))
                .child(Button::setting(ElementId::Name(format!("agent-get-{i}").into()), GET_IT, nova_kit::controls::ButtonKind::Secondary).arrow().on_click(move |_, _, cx| cx.open_url(url)))
                .into_any_element(),
            None => meta("Not installed", cx).into_any_element(),
        },
    }
}


/// Remove a Sequence-managed runtime, then read the provider row again. Package-manager installs are never touched here.
fn remove_managed_install(kind: String, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    match api.provider_install_remove(&kind) {
        Ok(()) => clis::refresh_one(&kind, cx),
        Err(e) => nova_kit::overlays::toast(nova_kit::overlays::Toast::error("The managed runtime was not removed").detail(e), cx),
    }
}

/// The pill on an agent that has no installer on this computer: it opens the vendor's install page.
pub const GET_IT: &str = "Get it";

/// The Coding apps list: Cursor's own agent only where it is installed, as Cursor Agent (Grok Build is the `grok` entry).
pub(crate) fn coding_apps(list: Vec<Cli>) -> Vec<Cli> {
    list.iter().filter_map(coding_app).collect()
}

/// One entry as Coding apps lists it, or `None` where it is not listed (see [`coding_apps`]).
fn coding_app(c: &Cli) -> Option<Cli> {
    match c.kind.as_str() {
        "cursor" if !c.installed() => None,
        "cursor" => Some(Cli { name: "Cursor Agent".into(), ..c.clone() }),
        _ => Some(c.clone()),
    }
}

/// The controls that set a coding app up, as its Coding apps row ends: Install or Get it while it is not on this
/// computer, its own Sign in (or the wait for it) where it handles one, `upkeep` (Update or Remove), then Connect while
/// it is signed out. The first run's Other ends its rows with the same, by the same index.
pub(crate) fn setup_ends(i: usize, a: &Cli, loading: bool, upkeep: Vec<AnyElement>, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let mut ends = Vec::new();
    if !a.installed() {
        ends.push(not_installed(i, a, loading, cx));
    }
    let signing = super::acp_auth::run_of(&a.kind, cx);
    if a.installed() && super::acp_auth::needs_sign_in(a, cx) {
        if signing == Some(super::acp_auth::Run::Waiting) {
            let t = cx.theme().clone();
            ends.push(div().debug_selector(move || format!("agent-signin-waiting-{i}")).flex().items_center().gap(u(sp_3)).child(nova_kit::controls::spinner(10., t.text3, window, cx)).child(meta("Waiting for the browser\u{2026}", cx)).into_any_element());
        } else if let Some((method, text)) = super::acp_auth::pill_for(&a.kind, cx) {
            let cli = a.clone();
            ends.push(div().debug_selector(move || format!("agent-signin-{i}")).child(Button::setting(ElementId::Name(format!("agent-signin-{i}").into()), text, nova_kit::controls::ButtonKind::Secondary).on_click(move |_, _, cx| super::acp_auth::sign_in(cli.clone(), method.clone(), cx))).into_any_element());
        }
    }
    ends.extend(upkeep);
    // No on/off switch here: it saved `agent.<name>` where nothing read it. A provider is turned off on Providers.
    if a.installed() && a.sign_in == SignIn::SignedOut {
        ends.push(div().debug_selector(move || format!("agent-connect-{i}")).child(connect_button(i, a)).into_any_element());
    }
    ends
}

fn real_agents_card(list: Vec<Cli>, latest: &[(String, String)], loading: bool, window: &mut Window, cx: &mut App) -> Div {
    let mut card = open_section("Coding apps", Some(div().debug_selector(|| "add-agent".into()).child(add_agent_button()).into_any_element()), cx);
    // Each row keeps its place in the whole list as its index, so a row left out moves no other row's selectors.
    for (i, a) in list.iter().enumerate() {
        let Some(a) = coding_app(a) else { continue };
        let a = &a;
        let mut r = row(ElementId::Name(format!("agent-{i}").into()), a.name.clone()).flush().lead(brand(&a.kind, AGENT_LOGO, cx), AGENT_LOGO_X, AGENT_TITLE_X).role(nova_kit::controls::item::ITEM_TITLE).height(AGENT_ROW);
        let line = clis::provider_line(a, latest.iter().find(|(k, _)| *k == a.kind).map(|(_, v)| v.as_str()));
        let signing = super::acp_auth::run_of(&a.kind, cx);
        let failed = match &signing {
            Some(super::acp_auth::Run::Failed(e)) => Some(e.clone()),
            _ => None,
        };
        // One line in the column every Settings list shares (Plugins' "what it does"), cut before the controls: a failed
        // sign-in's words, else the version. A version under the floor keeps its place and gains an alert glyph whose tip
        // names the floor (review 10: an alert, not a sentence beside the update pill).
        let version = line.version.as_ref().map(|v| format!("v{v}"));
        match (failed, line.unsupported_tip(), version) {
            (Some(e), _, _) => r = r.detail_at(AGENT_VERSION_X, e),
            (None, Some(tip), Some(v)) => r = r.detail_el_at(AGENT_VERSION_X, unsupported(i, v, tip, cx)),
            (None, _, Some(v)) => r = r.detail_at(AGENT_VERSION_X, v),
            (None, _, None) => {}
        }
        let mut upkeep = Vec::new();
        if line.update {
            upkeep.push(update_pill(i, &a.kind, update_words(&line), window, cx).into_any_element());
        } else if clis::managed_cli_path(&a.kind, a.path.as_deref()) {
            let kind = a.kind.clone();
            upkeep.push(div().debug_selector(move || format!("agent-remove-managed-{i}")).child(Button::setting(ElementId::Name(format!("agent-remove-managed-{i}").into()), "Remove", nova_kit::controls::ButtonKind::Secondary).on_click(move |_, _, cx| remove_managed_install(kind.clone(), cx))).into_any_element());
        }
        for e in setup_ends(i, a, loading, upkeep, window, cx) {
            r = r.right(e);
        }
        card = card.child(div().debug_selector(move || format!("agent-row-{i}")).child(r));
    }
    card
}

fn agents_card(window: &mut Window, cx: &mut App) -> Div {
    if let Some((list, loading)) = real_clis(cx) {
        return real_agents_card(list, &latest_list(cx), loading, window, cx);
    }
    let (list, latest) = sample_agents();
    real_agents_card(list, &latest, false, window, cx)
}

/// The sample's Agents list (608; review 8, "adding an agent is one click"): every agent program Sequence knows, in the
/// registry's order, drawn by the same card as the person's own. Most are signed in; one waits to sign in, one is
/// behind its latest, two install in a click and the rest open their install page, so the scene shows each one-click
/// state. No Hermes: it is not an agent program Sequence runs (it read as a model provider).
pub fn sample_agents() -> (Vec<Cli>, Vec<(String, String)>) {
    let at = |kind: &str| std::path::PathBuf::from(kind);
    let list = clis::known()
        .into_iter()
        .map(|c| match c.kind.as_str() {
            "claude" => Cli { path: Some(at("claude")), version: Some("2.1.300".into()), sign_in: SignIn::SignedIn, ..c },
            "codex" => Cli { path: Some(at("codex")), version: Some("0.71.0".into()), sign_in: SignIn::SignedIn, ..c },
            "grok" => Cli { path: Some(at("grok")), version: Some("0.4.1".into()), sign_in: SignIn::SignedIn, ..c },
            "cursor" => Cli { path: Some(at("cursor-agent")), version: Some("2025.11.18".into()), sign_in: SignIn::SignedOut, ..c },
            "opencode" => Cli { install: Some(clis::Install::Command { argv: vec!["sequence-scene-installer".into()], method: "npm" }), ..c },
            "antigravity" => c,
            _ => Cli { install: None, ..c },
        })
        .collect();
    let latest = [("claude", "2.1.300"), ("codex", "0.71.0"), ("grok", "0.5.0")].map(|(k, v)| (k.to_string(), v.to_string())).to_vec();
    (list, latest)
}

/// Hand-offs: the one row that acts (`handoff_row`, which agent a hand-off goes to). "Builds go to", "Reviews go to"
/// and "Run agents in parallel" went (Nov 23): they saved `builds_to`, `reviews_to` and `parallel_agents` to this
/// device's UI store, which nothing in the core reads. They come back with role routing in the core
/// (not built yet).
fn handoffs_card(cx: &mut App) -> Option<Div> {
    let handoff = super::agent_page::handoff_row(cx)?;
    Some(open_section("Hand-offs", None, cx).child(handoff.last(true)))
}

/// Off the page (Nov 23): Normal/Auto/Expensive and a model per role saved `mode` and `mode.<role>` to this device's UI
/// store, which nothing in the core reads. Kept for role routing in the core (not built yet).
#[allow(dead_code)]
fn modes_card(cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let mode = ui(cx).mode;
    let picker = Segmented::view("modes", ["Normal", "Auto", "Expensive"], mode).on_change(|i, w, cx| update(w, cx, |s| s.mode = i));
    let limit = ui(cx).store.app("auto_spend_limit").text();
    let mut card = open_section("Modes", None, cx).child(
        div()
            .h(u(52.))
            .px(u(14.))
            .flex()
            .items_center()
            .justify_between()
            .border_b(u(1.))
            .border_color(t.hairline)
            .child(picker)
            .child(meta(if limit.as_ref() == "Off" { "No spend limit".to_string() } else { format!("Up to {limit}") }, cx)),
    );
    let n = data::MODE_ROLES.len();
    for (i, (role, b, model)) in data::MODE_ROLES.iter().enumerate() {
        let key = SharedString::from(format!("mode.{role}"));
        let current = ui(cx).store.app(&key).text();
        let brand_name = if nova_kit::catalog::model(&current).is_some() { data::model_brand(&current) } else { b };
        let _ = model;
        let value = div().flex().items_center().gap(u(10.)).child(brand(brand_name, 14., cx)).child(label(current.clone(), Role::BODY, t.text1));
        card = card.child(
            row(ElementId::Name(format!("mode-{i}").into()), *role).flush()
                .title_color(t.text2)
                .col(106., value)
                .right(choice_of(format!("mode-change-{i}"), "Change", data::model_names()).on_pick(move |v, w, cx| set_app(&key, Val::Text(v), w, cx)))
                .last(i + 1 == n),
        );
    }
    card
}

/// Off the page (Nov 23): "Prefer cheaper", "Escalate" and a "Spend limit" that capped nothing (`prefer_cheaper`,
/// `escalate`, `auto_spend_limit` in this device's UI store only). Kept for role routing in the core (not built yet);
/// its limit should then be the core's `spend_limit` (Home::Cap).
#[allow(dead_code)]
fn auto_picks_card(cx: &mut App) -> Div {
    open_section("Auto picks", None, cx)
        .child(line("prefer-cheaper", "Prefer cheaper models for small tasks", app_switch("prefer_cheaper", cx), false).flush())
        .child(line("escalate", "Escalate to Expensive after two failed runs", app_switch("escalate", cx), false).flush())
        .child(line("spend-limit", "Spend limit", app_setting("auto_spend_limit", cx), true).flush())
}

/// Where the Models table's Context column starts; its Provider column is at 492.
pub(super) const CONTEXT_X: f32 = 614.;

/// The Models card, the sample's and the person's (#613): the reference's Provider and Context columns under their head
/// when `wide`, else no head (the one column left needs none) and each model's provider and context under its name.
pub(super) fn models_card(wide: bool, cx: &mut App) -> Div {
    nova_kit::controls::card(cx).when(wide, |c| c.child(table_head(&[(46., "Model"), (492., "Provider"), (CONTEXT_X, "Context")], cx)))
}

pub(super) fn model_row(i: usize, kind: &str, name: SharedString, provider: SharedString, context: SharedString, wide: bool, cx: &mut App) -> super::ui::Row {
    let t = cx.theme().clone();
    let r = row(ElementId::Name(format!("model-{i}").into()), name).lead(brand(kind, 14., cx), 14., 46.).role(Role::BODY);
    if wide {
        r.col(492., meta(provider, cx)).col(CONTEXT_X, label(context, Role::MONO_META, t.text3))
    } else {
        r.sub(format!("{provider}, {context}"))
    }
}

/// The sample's Models tab: the same rows as the person's, with no switch (a "model.<name>" switch saved where nothing
/// read it).
fn models_table(cx: &mut App) -> Div {
    // The columns are laid out for the reference's 760 card.
    let wide = super::reference_columns(Sub::Models);
    let mut card = models_card(wide, cx);
    let models = data::models();
    let n = models.len();
    for (i, (b, name, provider, context)) in models.into_iter().enumerate() {
        card = card.child(model_row(i, b, name.into(), provider.into(), context.into(), wide, cx).last(i + 1 == n));
    }
    card
}

/// The rules files the page lists: the person's projects', or the sample.
fn rule_rows(cx: &mut App) -> Vec<super::real::RuleRow> {
    match ui(cx).real.as_ref() {
        Some(r) => r.lists.rules.clone(),
        None => data::RULES
            .iter()
            .map(|r| super::real::RuleRow {
                file: r.file.into(),
                repo: r.repo.into(),
                loads_in: r.loads_in,
                edited: r.edited.into(),
                text: data::RULE_PREVIEW.join("
").into(),
                path: Default::default(),
            })
            .collect(),
    }
}

/// The Rules files card: a row opens its preview.
fn rules_card(cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let rows = rule_rows(cx);
    let selected = ui(cx).rule;
    let add = match ui(cx).real.as_ref().map(|r| r.api.clone()) {
        Some(api) => text_button("add-rule-file", "plus", "File").on_click(move |_, w, cx| {
            let made = super::real::add_rule_file(&api);
            update(w, cx, |s| s.reload());
            if let Err(e) = made {
                nova_kit::overlays::toast(nova_kit::overlays::Toast::error("Could not add a rules file").detail(e), cx);
            }
        }),
        None => text_button("add-rule-file", "plus", "File"),
    };
    // The Repo, Loads in and Edited columns are laid out for the reference's 760 card; in a narrower one the repo and
    // the edit go under the file's name, Loads in joins the edit button on the right, and the one column left has no
    // head (#613).
    let wide = super::reference_columns(Sub::Rules);
    let mut card = open_section("Rules files", Some(div().debug_selector(|| "add-rule-file".into()).child(add).into_any_element()), cx)
        // The head keeps the group card's row inset, as the rows' titles and columns do.
        .when(wide, |c| c.child(table_head(&[(0.0, "File"), (402., "Repo"), (504., "Loads in"), (636., "Edited")], cx).ml(u(super::ui::ROW_PAD)).mr(u(super::ui::ROW_PAD))));
    let n = rows.len();
    for (i, r) in rows.iter().enumerate() {
        let loads = choice(format!("rule-loads-{i}"), r.loads_in, &["Every run", "Claude only", "Cursor only", "Codex only"]);
        let el = row(ElementId::Name(format!("rule-{i}").into()), r.file.clone()).flush().role(Role::BODY);
        let el = if wide {
            let repo = nova_kit::typeface::clip_line(label(r.repo.clone(), Role::BODY, t.text1), 0.).w_auto().flex_shrink(1.).min_w_0();
            el.col(402., repo).col(504., loads).col(636., meta(r.edited.clone(), cx))
        } else {
            el.sub(format!("{}, edited {}", r.repo, r.edited)).right(loads)
        };
        let el = el
            .right(Button::icon_only(ElementId::Name(format!("rule-edit-{i}").into()), "pencil"))
            .tinted(i == selected)
            .last(i + 1 == n)
            .on_click(move |_, w, cx| update(w, cx, |s| s.rule = i));
        card = card.child(el);
    }
    card
}

/// Hands a rules file to the system's default editor (T73).
pub fn open_rule(path: std::path::PathBuf, cx: &mut App) {
    match cx.try_global::<super::real::Opened>().is_some() {
        true => cx.global_mut::<super::real::Opened>().0.push(path),
        false => cx.open_with_system(&path),
    }
}

fn rule_preview(cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let rows = rule_rows(cx);
    let Some(r) = rows.get(ui(cx).rule.min(rows.len().saturating_sub(1))).cloned() else { return div() };
    let open = Button::setting("open-in-editor", "Open in editor", nova_kit::controls::ButtonKind::Secondary).icon("external-link");
    let open = if r.path.as_os_str().is_empty() { open } else { open.on_click(move |_, _, cx| open_rule(r.path.clone(), cx)) };
    let mut body = div().px(u(16.)).py(u(14.)).flex().flex_col().gap(u(8.));
    for l in r.text.lines() {
        body = body.child(label(l.to_string(), Role::MONO, t.text2));
    }
    nova_kit::controls::card(cx)
        .child(
            div()
                .h(u(46.))
                .px(u(14.))
                .flex()
                .items_center()
                .justify_between()
                .border_b(u(1.))
                .border_color(t.hairline)
                .gap(u(12.))
                .child(div().min_w_0().flex_shrink(1.).overflow_hidden().child(mono(format!("{} / {}", r.repo, r.file), 14., t.text1)))
                .child(div().flex_none().debug_selector(|| "open-in-editor".into()).child(open)),
        )
        .child(body)
}

/// The tabs of Providers (607-611): Accounts, Model menu, Coding apps and Rules, the kit's view switch (walk r6, gap
/// 11: one look to switch a view, the track; they were underline tabs). Modes went (Nov 23): its controls saved where
/// nothing in the core reads them; it returns as ("Modes", "agents/modes") once the role routing, escalation and spend
/// cap exist in the core. Walk r6 (610's model list sat under a lit Providers tab, and "Agents" named both the Pilots
/// and the coding CLIs): the model list is its own tab and the CLIs' tab is "Coding apps". The model list sets which
/// models the model menu shows, so "Model menu" (the owner: "I feel like it shouldn't be called Models"); the first
/// tab lists each provider's sign-ins under the page's own title, so "Accounts".
pub const MODELS_TABS: [(&str, &str); 4] = [("Accounts", "providers"), ("Model menu", "agents/models"), ("Coding apps", "agents"), ("Rules", "agents/rules")];

pub fn tabs(current: usize, window: &mut Window, _cx: &mut App) -> Div {
    let names = MODELS_TABS.map(|(n, _)| n);
    // Four tabs in the narrowest column at Large text: the segments' padding gives way, to a third of the kit's, so the
    // track ends inside the card.
    let words: f32 = names.iter().map(|n| nova_kit::typeface::text_width(n, PICK_WORD, window)).sum();
    let room = super::card_w(Sub::Agents) - 2. * nova_kit::units::sp_1;
    let pad = ((room - words) / (2. * names.len() as f32)).floor().clamp(PICK_PAD / 3., PICK_PAD);
    let switch = Segmented::view("models-tabs", names, current).padding(pad).on_change(|i, w, cx| {
        super::navigate(nova_shell::Route::SettingsPage(MODELS_TABS[i].1.into()), w, cx);
    });
    div().flex().child(switch)
}

pub fn agents_page(sub: Sub, window: &mut Window, cx: &mut App) -> Div {
    let current = match sub {
        Sub::Models => 1,
        Sub::Rules => 3,
        _ => 2,
    };
    let col = column("Providers", None, cx).child(super::ui::lead(tabs(current, window, cx)));
    match sub {
        Sub::Models => col.child(super::ui::lead(super::agent_page::models_table(window, cx).unwrap_or_else(|| models_table(cx)))).child(gap(super::ui::CARD_GAP, add_model_link())),
        Sub::Rules => col.child(super::ui::lead(rules_card(cx))).child(gap(super::ui::CARD_GAP, rule_preview(cx))),
        _ => {
            // Local models are set up on the Accounts tab; an agent of the person's own is added from Add coding app.
            let mut col = col.child(super::ui::lead(agents_card(window, cx)));
            if let Some(custom) = super::agent_page::custom_card(window, cx) {
                col = col.child(gap(super::ui::CARD_GAP, custom));
            }
            if let Some(failover) = super::agent_page::failover_card(window, cx) {
                col = col.child(gap(super::ui::CARD_GAP, failover));
            }
            if let Some(modes) = super::agent_page::cli_modes_card(cx) {
                col = col.child(gap(super::ui::CARD_GAP, modes));
            }
            col = col.child(gap(super::ui::CARD_GAP, super::agent_page::naming_card(cx)));
            match handoffs_card(cx) {
                Some(h) => col.child(gap(super::ui::CARD_GAP, h)),
                None => col,
            }
        }
    }
}

/// Under the Models table: where a model or an endpoint of the person's own is added (Settings, Models has the form).
/// It was a drawn field that took no keys.
fn add_model_link() -> Div {
    let add = Button::setting("agents-add-model", "Add a model", nova_kit::controls::ButtonKind::Secondary).icon("plus").on_click(go("providers"));
    div().flex().child(div().debug_selector(|| "agents-add-model".into()).child(add))
}

/// 610f: Agents > Models through the person's-data table on a fixed listing, the fake claude's (signed out, three models
/// it cannot run until it signs in), so a scene shows that table's layout without a back end.
#[cfg(any(test, feature = "catalog"))]
pub fn listed_models_page(window: &mut Window, cx: &mut App) -> Div {
    let fake = |n: &str| ("claude".to_string(), format!("Fake {n}"), SharedString::from("Claude Code"), 200_000, Some("Sign in to use"), None);
    let acp = |name: &str, provider: &str, efforts: &str| ("grok".to_string(), name.to_string(), SharedString::from(provider.to_string()), 256_000, None, Some(efforts.to_string()));
    let rows = vec![fake("One"), fake("Two"), fake("Three"), acp("Grok 4", "Grok Build", "Effort low, medium, high. Recommended medium."), acp("Devin Max", "Devin", "Effort low, high. Recommended high.")];
    column("Providers", None, cx).child(super::ui::lead(tabs(1, window, cx))).child(super::ui::lead(super::agent_page::listed_models(rows, window, cx)))
}

/// 608v: the Agents page on a fixed listing of agent programs, one per version state (v<version>, Update to latest, not installed, and Install), so the scene shows the update and Install pills without a back end.
#[cfg(any(test, feature = "catalog"))]
pub fn versions_page(updating: bool, window: &mut Window, cx: &mut App) -> Div {
    let cli = |kind: &str, name: &'static str, version: Option<&str>, installed: bool| Cli {
        kind: kind.into(),
        name: name.into(),
        path: installed.then(|| std::path::PathBuf::from(kind)),
        version: version.map(String::from),
        sign_in: SignIn::SignedIn,
        account: None,
        env: Vec::new(),
        cwd: None,
        install: None,
    };
    let list = vec![
        cli("claude", "Claude Code", Some("2.0.3"), true),
        cli("codex", "Codex", Some("0.50.0"), true),
        cli("grok", "Grok Build", Some("0.4.1"), true),
        Cli { install: Some(clis::Install::Command { argv: vec!["sequence-scene-installer".into()], method: "npm" }), ..cli("opencode", "OpenCode", None, false) },
        cli("pi", "Pi", None, false),
        Cli { sign_in: SignIn::Unknown, ..cli("devin", "Devin", Some("1.4.0"), true) },
    ];
    let method = seq_providers::acp::AuthMethodInfo { id: "devin-browser".into(), name: "Browser".into(), description: None, flow: seq_providers::LoginFlow::Pty { argv: vec![], env: Default::default() }, via_acp: true };
    super::acp_auth::set_methods(cx, vec![("devin".into(), vec![method])]);
    let latest = [("claude", "2.1.300"), ("codex", "0.71.0"), ("grok", "0.5.0")].map(|(k, v)| (k.to_string(), v.to_string()));
    if updating && update_run("claude", cx).is_none() {
        set_update_run("claude", Some(UpdateRun::Updating), cx);
    }
    let chains = vec![vec!["codex".to_string(), "grok".to_string()], vec!["claude".to_string()], vec![], vec![], vec![], vec![]];
    let installed: Vec<Cli> = list.iter().filter(|c| c.installed()).cloned().collect();
    let chains: Vec<Vec<String>> = list.iter().zip(chains).filter(|(c, _)| c.installed()).map(|(_, ch)| ch).collect();
    let on = ui(cx).store.get(data::MAIN, "agents.failover").on();
    let failover = super::agent_page::failover_chart(installed, chains, on, super::ui::app_switch("agents.failover", cx), std::rc::Rc::new(|_, _, _, _| {}), window, cx);
    let col = column("Providers", None, cx).child(super::ui::lead(tabs(2, window, cx)));
    let col = col.child(super::ui::lead(real_agents_card(list, &latest, false, window, cx)));
    let col = match failover {
        Some(f) => col.child(gap(super::ui::CARD_GAP, f)),
        None => col,
    };
    match handoffs_card(cx) {
        Some(h) => col.child(gap(super::ui::CARD_GAP, h)),
        None => col,
    }
}

/// Add agent (608b; contract change, review 8): any ACP agent of the person's own, by its name, program and arguments,
/// started without a shell (T3 Code's Add provider > Local ACP command). The agents Sequence knows need no adding: they
/// are on the Agents list, one click each. It was a provider, model and effort picked into a preset row.
/// Walk r6 (a page titled "Add agent" under the lit Providers row): headed Providers > Add coding app (the button
/// that opens it), whose Providers goes back to the Coding apps tab it was opened from.
pub fn add_agent_page(window: &mut Window, cx: &mut App) -> Div {
    let foot = div().flex().items_center().gap(u(10.)).child(div().debug_selector(|| "agent-new-done".into()).child(Button::secondary("agent-new-done", "Done").large().on_click(go("agents"))));
    super::ui::crumb_column("Providers", "agents", "Add coding app", "agent-new-back", window, cx)
        .child(super::ui::lead(super::agent_page::local_agent_card(cx).debug_selector(|| "agent-new-local".into())))
        .child(gap(super::ui::CARD_GAP, super::ui::lead(super::registry_card::registry_card(cx).debug_selector(|| "agent-new-registry".into()))))
        .child(gap(24., foot))
}

#[cfg(test)]
mod local_tests {
    use super::*;

    struct LocalProbe;
    impl gpui::Render for LocalProbe {
        fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
            div().w(gpui::px(720.)).child(local_models_card(cx))
        }
    }

    /// Nov 27 walk (reason-ref/09-settings: every row's control sits on the card's 16 row padding): with nothing found
    /// to unfold, the empty fold slot left Scan a wider gap than any other control. Each Scan ends 16 from the edge.
    #[gpui::test]
    fn scan_keeps_the_row_padding_when_nothing_unfolds(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_data::install(nova_data::testing::boot_temp("local-scan-edge"), cx);
            let s = cx.default_global::<Scans>();
            s.asked = true;
            for (kind, _) in LOCAL {
                s.found.insert(kind, LocalModels { models: vec![], reason: Some("not running") });
            }
        });
        let (_v, vcx) = cx.add_window_view(|_, _| LocalProbe);
        vcx.run_until_parked();
        for (kind, _) in LOCAL {
            let (r, s): (&'static str, &'static str) = (Box::leak(format!("local-{kind}").into_boxed_str()), Box::leak(format!("local-{kind}-scan").into_boxed_str()));
            let (row, scan) = (vcx.debug_bounds(r).expect("the row"), vcx.debug_bounds(s).expect("its Scan"));
            let gap = f32::from(row.right() - scan.right());
            assert!((gap - super::super::ui::ROW_PAD).abs() <= 1., "{kind}: Scan ends {gap} from the card's edge, not 16");
        }
    }

    #[test]
    fn the_local_rows_say_how_many_models_are_installed_or_not_running_in_muted_text() {
        let three = local_sample("ollama");
        assert_eq!(local_words(&three), ("3 models installed".to_string(), true));
        assert_eq!(local_words(&LocalModels { models: vec!["qwen3-8b".into()], reason: None }), ("1 model installed".to_string(), true));
        let off = local_sample("lmstudio");
        assert_eq!(off.reason, Some("not running"));
        assert_eq!(local_words(&off), ("Not running".to_string(), false), "the muted row");
        assert_eq!(LOCAL.map(|l| l.0), ["ollama", "lmstudio"]);
        assert!(nova_kit::logos::key("ollama").is_some(), "the Ollama row draws its real logo");
    }
}
