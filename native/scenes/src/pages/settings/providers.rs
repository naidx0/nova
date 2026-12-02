//! 607 Providers and keys: one row per provider with its harness's real logo; a row opens to its accounts (name, plan,
//! how it was connected, the default switch, remove) and Add account (Connect <provider>: the CLI's own login,
//! headless, with one line of progress and, for a device code, the code to copy and its link; or a pasted key). On the
//! person's data the rows come from `Api::accounts_list`; the scenes draw a sample (607c: a device code waiting, 607d:
//! Google with no CLI).

use super::master_detail::{foot_button, foot_primary};
use gpui::prelude::FluentBuilder;
use gpui::{div, App, AppContext, Div, ElementId, Entity, Focusable, Global, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use nova_data::sequence_core::accounts::{AccountRow, ConnectedAs, ProviderAccounts, SignIn};
use nova_data::seq_shell::accounts::{CustomProvider, NewAccount};
use nova_data::seq_shell::providers::{self as shell, Connect};
use std::collections::HashMap;
use nova_kit::controls::{card, Button, ButtonKind, StatusMark, StatusState, TextField, Toggle};
use nova_data::seq_shell::connectors::{AgentServer, Answer};
use nova_kit::overlays::{self, AnchorSlot};
use nova_kit::icons::icon;
use nova_kit::overlays::tooltip::Tooltip;
use nova_kit::typeface::{label, mono, Role};
use nova_kit::{u, ActiveTheme};
use nova_kit::units::{sp_2, sp_4, sp_5, sp_8};

use super::clis;
use super::ui::{brand, column, gap, row};

/// The provider's harness logo: Google's is Antigravity.
pub fn harness(kind: &str) -> &str {
    match kind {
        "gemini" => "antigravity",
        k => k,
    }
}

// A sub-row starts under the row's text, past the icon and switch column.
const SUB_X: f32 = 64.;
/// The provider's one display name on every screen: the kit catalog's `Provider::name()`, the
/// same onboarding's tiles show (621), OpenCode's included (738); custom providers draw their own
/// name through `pname`.
pub fn provider_name(kind: &str) -> &'static str {
    nova_kit::catalog::Provider::parse(kind).map_or("Provider", |p| p.name())
}

fn cli_name(kind: &str) -> &'static str {
    // The registry names each coding app (Grok Build is the `grok` entry): one place for every surface.
    nova_data::sequence_core::providers::registry().provider(kind).map_or("the CLI", |p| p.name.as_str())
}

/// The card's inner inset on this page: the account lines' right edge, the Add card's body and footer.
const INSET: f32 = 14.;
/// The space under each line beneath an account row (Connect's progress, the key form, the key link).
const LINE_UNDER: f32 = 10.;
/// A text field's box in this page's forms: its height and its inner side padding.
const FIELD_H: f32 = 32.;
const FIELD_PAD: f32 = 10.;
/// Every row's trailing slot (607, 607n): the chevron on provider and foldable rows, the "..." menu on
/// account rows, reserved and empty for a local provider that cannot unfold — so LM Studio's Scan and
/// Ollama's line up and every row's last element ends at the same edge.
const TRAIL: f32 = 28.;

/// A row's trailing slot: `e` right-aligned in it, or the slot reserved empty.
pub(super) fn trail(sel: String, e: Option<gpui::AnyElement>) -> Div {
    div().debug_selector(move || sel).w(u(TRAIL)).h_full().flex().items_center().justify_end().children(e)
}

/// One provider as the page draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct Prov {
    pub kind: String,
    pub accounts: Vec<AccountRow>,
    /// Its CLI is on this computer.
    pub cli: bool,
    /// Accounts a project, workspace or Pilot uses instead of the default.
    pub overrides: Vec<String>,
    /// A custom OpenAI-compatible provider (name, base URL, state word): its row has no CLI or Connect.
    pub custom: Option<Custom>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Custom {
    pub name: String,
    pub base_url: String,
    pub state: &'static str,
}

fn acct(id: &str, kind: &str, name: &str, plan: Option<&str>, how: ConnectedAs, default: bool) -> AccountRow {
    AccountRow { id: id.into(), provider: kind.into(), name: name.into(), plan: plan.map(Into::into), identity: None, connected_as: how, is_default: default, created_at: 1, sign_in: SignIn::SignedIn }
}

/// The scenes' providers: two Anthropic accounts (the subscription and a key), one OpenAI, Google, xAI, Cursor and
/// OpenCode with none yet: every provider the core lists (738).
pub fn sample() -> Vec<Prov> {
    let p = |kind: &str, accounts: Vec<AccountRow>| Prov {
        cli: matches!(kind, "claude" | "codex" | "grok" | "cursor" | "pi"),
        overrides: vec![],
        custom: None,
        kind: kind.into(),
        accounts,
    };
    vec![
        p(
            "claude",
            vec![acct("acc_claude_work", "claude", "Work", Some("Max 20x"), ConnectedAs::CliSignIn, true), acct("acc_claude_key", "claude", "Team key", None, ConnectedAs::ApiKey, false)],
        ),
        // Its sign-in expired: the row's dot is amber beside Anthropic's green (1034).
        p("codex", vec![AccountRow { sign_in: SignIn::Expired, ..acct("acc_codex_personal", "codex", "Personal", Some("ChatGPT Pro"), ConnectedAs::CliSignIn, true) }]),
        p("grok", vec![]),
        // Signed in on its own CLI: with Anthropic, what the pickers offer (OpenAI's expired sign-in keeps it out).
        p("cursor", vec![acct("acc_cursor_personal", "cursor", "Personal", Some("Pro"), ConnectedAs::CliSignIn, true)]),
        p("opencode", vec![]),
        p("pi", vec![]),
        p("devin", vec![]),
    ]
}

/// The models a scene's expanded provider lists, three at most, folded under its accounts (the person's own data lists
/// the picker's models instead: [`provider_models`]).
pub fn model_sample(kind: &str) -> &'static [&'static str] {
    match kind {
        "claude" => &["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"],
        "codex" => &["gpt-6.1-sol", "gpt-6-luna"],
        "gemini" => &["gemini-2.5-pro", "gemini-2.5-flash", "gemini-2.5-flash-lite"],
        "grok" => &["grok-4", "grok-4-fast", "grok-3"],
        _ => &[],
    }
}

/// Starred and hidden model ids, one a line, in the local UI settings file (1034 slice 3a). Nothing persisted a
/// model choice before: the picker's favourites live for the session only.
pub const STARRED_KEY: &str = "models.starred";
pub const HIDDEN_KEY: &str = "models.hidden";
/// Where a model row's name starts (its `lead(.., 40., 64.)`): the search pill lines up with the names.
const MODEL_X: f32 = super::master_detail::DETAIL_PAD;

/// The Models lists (an opened provider lists its models right under it): their search fields, and the
/// starred and hidden ids.
#[derive(Default)]
struct ModelPrefs {
    /// The provider opened last: opening another one (or the same one again) reads its models from the cache again.
    entered: Option<String>,
    search: HashMap<String, Entity<TextField>>,
    starred: std::collections::BTreeSet<String>,
    hidden: std::collections::BTreeSet<String>,
    /// The person's order ([`ORDER_KEY`]) and custom models ([`CUSTOM_KEY`]).
    order: Vec<String>,
    custom: Vec<CustomModel>,
    /// Each provider's models (id and name) as the cache read them when its fold-out opened (one read per open).
    listed: HashMap<String, std::rc::Rc<Vec<(String, SharedString)>>>,
    /// The open "Add custom model" form: its provider, then the id, name and effort fields.
    form: Option<(String, [Entity<TextField>; 3])>,
    /// Why the form refused what was typed: a short code (its selector) and the words it shows.
    form_error: Option<(&'static str, String)>,
    /// The providers turned off ([`OFF_KEY`]).
    off: std::collections::BTreeSet<String>,
}
impl Global for ModelPrefs {}

/// Providers the person turned off, kinds one a line (R10n: T3 Code's per-provider "Enabled"). An off
/// provider keeps its accounts and sign-ins; the model pickers leave its models out until it is on again.
pub const OFF_KEY: &str = "providers.off";

/// Turns provider `kind` off (or on) and saves the set.
fn set_off(kind: &str, off: bool, cx: &mut App) {
    let p = prefs(cx);
    if off {
        p.off.insert(kind.to_string());
    } else {
        p.off.remove(kind);
    }
    super::state::persist(OFF_KEY, &ids_text(&p.off));
    cx.refresh_windows();
}

/// A set-up provider's live switch on its own row (T3 Code's Providers page): flips at once, no save step,
/// and never opens or closes the row (`provider-<kind>-on:<on|off>`).
fn on_switch(kind: &str, cx: &mut App) -> gpui::AnyElement {
    let on = !prefs(cx).off.contains(kind);
    let (k, sel) = (kind.to_string(), format!("provider-{kind}-on"));
    let state = format!("{sel}:{}", if on { "on" } else { "off" });
    let sw = nova_kit::controls::Toggle::new(ElementId::Name(sel.clone().into()), on).on_change(move |on, _, cx| set_off(&k, !on, cx));
    div()
        .id(ElementId::Name(format!("{sel}-hit").into()))
        .debug_selector(move || state)
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(div().debug_selector(move || sel).child(sw))
        .into_any_element()
}

/// The program path row's title (still-open S6, T3 Code's per-provider "Binary path").
pub const PROGRAM_TITLE: &str = "Program path";

/// The opened provider's program row (still-open S6): the program its turns run through, from PATH unless the person
/// chose one. Change asks for a full path; seq-shell checks it answers `--version` before it saves.
fn program_row(kind: &str, cx: &mut App) -> Option<Div> {
    let api = nova_data::api(cx);
    let chosen = api.as_ref().and_then(|a| a.provider_program(kind.to_string()).ok().flatten());
    let (cli, _) = cli_of(kind, cx);
    let found = cli.and_then(|c| c.path);
    let sub = program_sub(chosen.as_deref(), found.as_deref(), dirs_home().as_deref());
    let (k, sel) = (kind.to_string(), format!("provider-{kind}-program"));
    let control = api.map(|api| {
        let change = Button::setting(ElementId::Name(sel.clone().into()), "Change", ButtonKind::Secondary).on_click(move |_, window, cx| {
            let (api, k) = (api.clone(), k.clone());
            overlays::context::prompt("provider-program", PROGRAM_TITLE, "Full path, or leave blank to find it automatically", chosen.clone().unwrap_or_default(), "Save", move |text, _, cx| {
                let said = match api.provider_program_set(k.clone(), Some(text.to_string()))? {
                    Some(v) => format!("Runs {text} ({v})"),
                    None => "Using the automatically detected program".into(),
                };
                overlays::toast(overlays::Toast::done(said), cx);
                cx.refresh_windows();
                Ok(())
            }, window, cx);
        });
        div().debug_selector(move || sel).child(change).into_any_element()
    });
    Some(super::master_detail::field_row(format!("provider-{kind}-program-row"), PROGRAM_TITLE, Some(sub.into()), control, false, cx))
}

/// A variable row's second line: a plain value as saved; a secret never shown, only where it is kept.
pub fn env_sub(secret: bool, value: Option<&str>) -> String {
    if secret {
        "Secret, kept in your keychain".into()
    } else {
        value.unwrap_or_default().to_string()
    }
}

/// `NAME=value` as the Add variable prompt takes it: the name trimmed, the value as typed after the first `=`.
pub fn env_entry(text: &str) -> Option<(String, String)> {
    let (name, value) = text.split_once('=')?;
    let name = name.trim();
    (!name.is_empty()).then(|| (name.to_string(), value.to_string()))
}

/// The Add action of the Environment heading: "Add variable", or "Add secret", whose value goes straight to the
/// keychain (T3 Code's "sensitive" row) and is never saved plain first.
fn env_add(api: &std::sync::Arc<nova_data::Api>, kind: &str, secret: bool) -> gpui::AnyElement {
    let (api, k) = (api.clone(), kind.to_string());
    let (slug, title) = if secret { ("add-secret", "Add secret") } else { ("add", "Add variable") };
    div().debug_selector({
        let sel = format!("provider-{k}-env-{slug}");
        move || sel.clone()
    }).child(super::ui::text_button(ElementId::Name(format!("provider-{kind}-env-{slug}").into()), if secret { "lock" } else { "plus" }, title).on_click(move |_, window, cx| {
        let (api, k) = (api.clone(), k.clone());
        overlays::context::prompt("provider-env-add", title, "NAME=value", String::new(), "Save", move |text, _, cx| {
            let (name, value) = env_entry(text).ok_or_else(|| "Write it as NAME=value.".to_string())?;
            api.provider_env_set(k.clone(), name.clone(), Some(value), secret)?;
            overlays::toast(overlays::Toast::done(format!("New sessions get {name}")), cx);
            cx.refresh_windows();
            Ok(())
        }, window, cx);
    })).into_any_element()
}

/// A variable row's Secret switch (T3 Code's "Mark as sensitive"). On: a plain value moves to the keychain. Off: a name
/// holding KEY, TOKEN, SECRET, PASSWORD, CREDENTIAL or AUTH stays a secret; any other takes a new value, so a secret's
/// value never comes back out.
fn env_secret_switch(api: &std::sync::Arc<nova_data::Api>, kind: &str, v: &nova_data::seq_shell::provider_env::Var) -> Toggle {
    let (api, k, name, secret) = (api.clone(), kind.to_string(), v.name.clone(), v.secret);
    Toggle::new(ElementId::Name(format!("provider-{kind}-env-{}-secret", v.name).into()), secret).on_change(move |on, window, cx| {
        if on && !secret {
            match api.provider_env_secure(k.clone(), name.clone()) {
                Ok(()) => overlays::toast(overlays::Toast::done(format!("{name} is kept in your keychain")), cx),
                Err(e) => overlays::toast(overlays::Toast::error("Could not change it").detail(e), cx),
            }
        } else if !on && secret && nova_data::seq_shell::provider_env::is_secret(&name) {
            overlays::toast(overlays::Toast::error(format!("{name} stays a secret")).detail("Its name says it holds one."), cx);
        } else if !on && secret {
            let (api, k, name) = (api.clone(), k.clone(), name.clone());
            overlays::context::prompt("provider-env-plain", format!("Make {name} plain"), "New value", String::new(), "Save", move |text, _, cx| {
                api.provider_env_set(k.clone(), name.clone(), Some(text.to_string()), false)?;
                overlays::toast(overlays::Toast::done(format!("{name} is plain now")), cx);
                cx.refresh_windows();
                Ok(())
            }, window, cx);
        }
        cx.refresh_windows();
    })
}

/// "Environment" (T3 Code's per-provider Variables): each variable with its Secret switch and Remove, then Add variable
/// and Add secret. A secret's value (marked, or KEY, TOKEN, SECRET, PASSWORD, CREDENTIAL or AUTH in its name) goes to
/// the keychain and is never drawn again.
fn env_section(kind: &str, cx: &mut App) -> Option<Div> {
    let api = nova_data::api(cx)?;
    let vars = api.provider_env(kind.to_string()).unwrap_or_default();
    let add = div().flex().items_center().gap(u(sp_2)).child(env_add(&api, kind, false)).child(env_add(&api, kind, true));
    let mut d = div().child(super::master_detail::heading("provider-env", "Environment", Some(add.into_any_element()), cx));
    let n = vars.len();
    for (i, v) in vars.into_iter().enumerate() {
        let switch = env_secret_switch(&api, kind, &v);
        let (api, k, name) = (api.clone(), kind.to_string(), v.name.clone());
        let sel = format!("provider-{kind}-env-{}", v.name);
        let remove = Button::setting(ElementId::Name(format!("{sel}-remove").into()), "Remove", ButtonKind::Secondary).on_click(move |_, _, cx| {
            match api.provider_env_set(k.clone(), name.clone(), None, false) {
                Ok(()) => overlays::toast(overlays::Toast::done(format!("Removed {name}")), cx),
                Err(e) => overlays::toast(overlays::Toast::error("Could not remove it").detail(e), cx),
            }
            cx.refresh_windows();
        });
        let controls = div().flex().items_center().gap(u(sp_2)).child(switch).child(remove);
        d = d.child(super::master_detail::field_row(sel, v.name.clone(), Some(env_sub(v.secret, v.value.as_deref()).into()), Some(controls.into_any_element()), i + 1 == n, cx));
    }
    Some(d)
}

/// A Tools row's state, in Tools' own words.
pub fn tool_state(answer: Answer) -> (StatusState, &'static str) {
    match answer {
        Answer::Ok => (StatusState::Ok, "Connected"),
        Answer::NeedsSignIn => (StatusState::Warn, "Waiting for sign-in"),
        Answer::Broken => (StatusState::Bad, "Not working"),
        Answer::NotAsked => (StatusState::Neutral, "Not asked yet"),
    }
}

/// A Tools row's second line: where the server comes from and how many tools it listed, or why it is not working.
pub fn tool_sub(s: &AgentServer, agent: &str) -> String {
    if let (Answer::Broken, Some(why)) = (s.answer, &s.error) {
        return why.clone();
    }
    let from = match s.from {
        "nova" => "Built into Nova".to_string(),
        "connector" => "Added in Nova".to_string(),
        _ => format!("From {agent}'s own settings"),
    };
    match s.tool_count {
        Some(1) => format!("{from}, 1 tool"),
        Some(n) => format!("{from}, {n} tools"),
        None => from,
    }
}

/// "Tools": what the opened provider's own runs get on this computer, server by server (Nova's own, each connector
/// switched on for it, each server its own CLI brings), with what each last said. A plain read; it asks no server.
fn tools_section(kind: &str, agent: &str, cx: &mut App) -> Option<Div> {
    let servers = nova_data::api(cx)?.agent_tools(kind.to_string()).ok()?;
    let mut d = div().child(super::master_detail::heading("provider-detail", "Tools", None, cx));
    let n = servers.len();
    for (i, s) in servers.iter().enumerate() {
        let id = format!("provider-{kind}-tool-{}", s.server);
        let (state, word) = tool_state(s.answer);
        let sel = format!("{id}-state:{word}");
        let mark = div().debug_selector(move || sel).child(StatusMark::new(format!("{id}-state"), state, word).glyph().build(cx.theme()));
        d = d.child(super::master_detail::field_row(id, s.name.clone(), Some(tool_sub(s, agent).into()), Some(mark.into_any_element()), i + 1 == n, cx));
    }
    Some(d)
}

/// The launch arguments row's title (T3 Code's per-provider "Launch arguments").
pub const ARGS_TITLE: &str = "Launch arguments";

/// The launch arguments row's second line: what is saved, else "None" (a longer line ran under Change: the row's words
/// do not wrap beside a control).
pub fn args_sub(saved: &str) -> String {
    if saved.trim().is_empty() {
        "None".into()
    } else {
        saved.to_string()
    }
}

/// The opened provider's launch arguments (T3 Code's "Additional CLI arguments passed on session start"): Change asks
/// for them; seq-shell refuses any that would switch the provider's approvals or sandbox off, and saves nothing then.
fn args_row(kind: &str, cx: &mut App) -> Div {
    let api = nova_data::api(cx);
    let saved = api.as_ref().and_then(|a| a.provider_launch_args(kind.to_string()).ok()).unwrap_or_default();
    let (k, sel) = (kind.to_string(), format!("provider-{kind}-args"));
    let shown = saved.clone();
    let control = api.map(|api| {
        let change = Button::setting(ElementId::Name(sel.clone().into()), "Change", ButtonKind::Secondary).on_click(move |_, window, cx| {
            let (api, k) = (api.clone(), k.clone());
            overlays::context::prompt("provider-args", ARGS_TITLE, "Such as --profile work, or leave blank for none", saved.clone(), "Save", move |text, _, cx| {
                let args = api.provider_launch_args_set(k.clone(), text.to_string())?;
                let said = if args.is_empty() { "No launch arguments".to_string() } else { format!("New sessions start with {}", args.join(" ")) };
                overlays::toast(overlays::Toast::done(said), cx);
                cx.refresh_windows();
                Ok(())
            }, window, cx);
        });
        div().debug_selector(move || sel).child(change).into_any_element()
    });
    super::master_detail::field_row(format!("provider-{kind}-args-row"), ARGS_TITLE, Some(args_sub(&shown).into()), control, true, cx)
}

/// The program row's second line: the chosen path, else the one found on this computer (marked as found), else that
/// none was found; the home folder reads as `~`.
pub fn program_sub(chosen: Option<&str>, found: Option<&std::path::Path>, home: Option<&std::path::Path>) -> String {
    let short = |p: &std::path::Path| match home.and_then(|h| p.strip_prefix(h).ok()) {
        Some(rest) => format!("~/{}", rest.display()),
        None => p.display().to_string(),
    };
    match (chosen, found) {
        (Some(c), _) => short(std::path::Path::new(c)),
        (None, Some(f)) => format!("{} (found automatically)", short(f)),
        (None, None) => "Not found on this computer".into(),
    }
}

fn dirs_home() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map(std::path::PathBuf::from)
}

/// The person's model order, ids one a line: the fold-out's moves write it, the pickers list each provider's models by
/// it (an id not in it keeps its place after the ordered ones).
pub const ORDER_KEY: &str = "models.order";
/// Custom models, one a line: provider, id, name and effort levels (comma separated), split by tabs.
pub const CUSTOM_KEY: &str = "models.custom";

/// A model the person added to a provider by hand.
#[derive(Clone, Debug, PartialEq)]
pub struct CustomModel {
    pub kind: String,
    pub id: String,
    pub name: String,
    pub efforts: Vec<String>,
}

/// The stored order ([`ORDER_KEY`]).
pub fn stored_order() -> Vec<String> {
    super::state::stored(ORDER_KEY).map(|s| s.lines().filter(|l| !l.is_empty()).map(String::from).collect()).unwrap_or_default()
}

/// Where `id` sorts in `order`: after every ordered id when it is not in it.
pub fn rank(order: &[String], id: &str) -> usize {
    order.iter().position(|o| o == id).unwrap_or(usize::MAX)
}

/// The custom model `id` on provider `kind`.
pub fn custom_model(kind: &str, id: &str) -> Option<CustomModel> {
    custom_models().into_iter().find(|c| c.kind == kind && c.id == id)
}

/// The custom model named `name` (the add form keeps names unique and off every listed model's).
pub fn custom_named(name: &str) -> Option<CustomModel> {
    custom_models().into_iter().find(|c| c.name == name)
}

/// The stored custom models ([`CUSTOM_KEY`]); a line without an id is skipped.
pub fn custom_models() -> Vec<CustomModel> {
    let parse = |l: &str| {
        let mut f = l.split('\t');
        let (kind, id, name) = (f.next()?, f.next()?.trim(), f.next().unwrap_or("").trim());
        let efforts = f.next().unwrap_or("").split(',').map(str::trim).filter(|e| !e.is_empty()).map(String::from).collect();
        (!id.is_empty()).then(|| CustomModel { kind: kind.into(), id: id.into(), name: if name.is_empty() { id } else { name }.into(), efforts })
    };
    super::state::stored(CUSTOM_KEY).map(|s| s.lines().filter_map(parse).collect()).unwrap_or_default()
}

/// The model ids stored under `key` ([`STARRED_KEY`] or [`HIDDEN_KEY`]); the model picker reads them too.
pub fn stored_ids(key: &str) -> std::collections::BTreeSet<String> {
    super::state::stored(key).map(|s| s.lines().filter(|l| !l.is_empty()).map(String::from).collect()).unwrap_or_default()
}

/// Drops every provider's kept model list, so the detail reads the registry again (a models refresh just saved).
pub fn forget_listed(cx: &mut App) {
    prefs(cx).listed.clear();
}

fn prefs(cx: &mut App) -> &mut ModelPrefs {
    if !cx.has_global::<ModelPrefs>() {
        cx.set_global(ModelPrefs { starred: stored_ids(STARRED_KEY), hidden: stored_ids(HIDDEN_KEY), order: stored_order(), custom: custom_models(), off: stored_ids(OFF_KEY), ..Default::default() });
    }
    cx.global_mut::<ModelPrefs>()
}

/// Stars `id` in Settings, or takes the star back (the model picker's hover star).
pub fn toggle_star(id: &str, cx: &mut App) {
    toggle_pref(false, id, cx);
}

/// Stars (or hides) `id`, or takes it back, and saves the whole set.
fn toggle_pref(hide: bool, id: &str, cx: &mut App) {
    if id.contains(['\n', '\r']) {
        return; // one id a line: it would read back as two
    }
    let p = prefs(cx);
    let (set, key) = if hide { (&mut p.hidden, HIDDEN_KEY) } else { (&mut p.starred, STARRED_KEY) };
    if !set.remove(id) {
        set.insert(id.to_string());
    }
    super::state::persist(key, &ids_text(set));
    cx.refresh_windows();
}

/// The stored text of a set of ids, one a line; an id holding a line break is skipped.
fn ids_text(set: &std::collections::BTreeSet<String>) -> String {
    set.iter().filter(|id| !id.contains(['\n', '\r'])).cloned().collect::<Vec<_>>().join("\n")
}

/// A model's exact name ("claude-opus-5-5" is "Opus 5.5", never a bare "Opus"); an id nothing names reads as itself.
pub fn model_display(id: &str) -> SharedString {
    display_with(id, crate::pages::foundations::model_menu::model_label)
}

/// [`model_display`] with the registry lookup given (the fold-out's, read once as it opened).
fn display_with(id: &str, label: impl FnOnce(&str) -> Option<SharedString>) -> SharedString {
    if let Some((family, version)) = id.strip_prefix("claude-").and_then(|r| r.split_once('-')) {
        // A dated id ("claude-sonnet-4-5-20250929") reads as its version only: the trailing 8-digit date is dropped.
        let version = version.rsplit_once('-').filter(|(_, d)| d.len() == 8 && d.bytes().all(|b| b.is_ascii_digit())).map_or(version, |(v, _)| v);
        let mut first = family.chars();
        if let Some(c) = first.next().filter(|_| version.split('-').all(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))) {
            return format!("{}{} {}", c.to_uppercase(), first.as_str(), version.replace('-', ".")).into();
        }
    }
    label(id).unwrap_or_else(|| crate::pages::home::backend::model_name(id))
}

/// Whether a model's id or name holds `query`, any case.
fn model_matches(id: &str, name: &str, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    id.to_lowercase().contains(&q) || name.to_lowercase().contains(&q)
}

/// The ids whose id or name holds `query`, any case, in list order.
#[cfg(test)]
pub fn models_matching<'a>(ids: &[&'a str], query: &str) -> Vec<&'a str> {
    ids.iter().copied().filter(|id| model_matches(id, &model_display(id), query)).collect()
}

fn pref_button(what: &str, id: &str, glyph: &'static str, on: bool, hide: bool) -> Div {
    let sel = format!("model-{what}-{id}:{on}");
    let id = id.to_string();
    let b = Button::icon_only(ElementId::Name(format!("model-{what}-{id}").into()), glyph).on_click(move |_, _, cx| toggle_pref(hide, &id, cx));
    div().debug_selector(move || sel).child(b)
}

/// A model row's right-click menu: Star or Unstar, Move up and Move down (not while a search narrows the list), and a
/// custom model's Remove.
fn model_menu(kind: &str, id: &str, custom: bool, reorder: bool, at: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut App) {
    use nova_kit::overlays::menu::{Lead, MenuEntry, MenuItem};
    let starred = prefs(cx).starred.contains(id);
    let item = |key: &str, glyph: &'static str, text: &'static str, f: Box<dyn Fn(&mut App)>| {
        MenuEntry::Item(MenuItem::new(key.to_string(), Lead::Icon(glyph), text).on_select(move |_, cx| f(cx)))
    };
    let (i1, i2, i3, i4) = (id.to_string(), id.to_string(), id.to_string(), id.to_string());
    let (k2, k3, k4) = (kind.to_string(), kind.to_string(), kind.to_string());
    let mut entries = vec![item("star", "star", if starred { "Unstar" } else { "Star" }, Box::new(move |cx| toggle_pref(false, &i1, cx)))];
    if reorder {
        entries.push(item("up", "chevron-up", "Move up", Box::new(move |cx| move_model(&k2, &i2, true, cx))));
        entries.push(item("down", "chevron-down", "Move down", Box::new(move |cx| move_model(&k3, &i3, false, cx))));
    }
    if custom {
        entries.push(item("remove", "trash", "Remove", Box::new(move |cx| remove_custom(&k4, &i4, cx))));
    }
    overlays::context::open_at("model-menu", at, 200., entries, window, cx);
}

/// Removes the custom model `id` from provider `kind`.
fn remove_custom(kind: &str, id: &str, cx: &mut App) {
    let mut list = prefs(cx).custom.clone();
    list.retain(|c| !(c.kind == kind && c.id == id));
    save_custom(list, cx);
}

/// A model row's icon action, drawn as `model-<what>-<id>`.
fn model_action(what: &str, id: &str, glyph: &'static str, f: impl Fn(&mut App) + 'static) -> Div {
    let sel = format!("model-{what}-{id}");
    let b = Button::icon_only(ElementId::Name(sel.clone().into()), glyph).on_click(move |_, _, cx| f(cx));
    div().debug_selector(move || sel).child(b)
}

/// The model ids and names a provider's fold-out lists: with the back end, the "Runs on" picker's own list for it (the
/// registry as its CLI last reported it, cache only: nothing is spawned or fetched), read once as the fold-out opens and
/// kept until it opens again (review LOW 1, PR 1230); in scenes, the sample.
fn provider_models(kind: &str, cx: &mut App) -> std::rc::Rc<Vec<(String, SharedString)>> {
    if let Some(l) = prefs(cx).listed.get(kind) {
        return l.clone();
    }
    let list: Vec<(String, SharedString)> = if nova_data::api(cx).is_none() {
        model_sample(kind).iter().map(|m| (m.to_string(), model_display(m))).collect()
    } else {
        let reg = crate::pages::foundations::model_menu::list_models();
        let named = |id: &str| display_with(id, |id| crate::pages::foundations::model_menu::label_in(&reg, id));
        reg.provider(kind).map(|p| p.models.iter().map(|m| (m.id.clone(), named(&m.id))).collect()).unwrap_or_default()
    };
    let list = std::rc::Rc::new(list);
    prefs(cx).listed.insert(kind.to_string(), list.clone());
    list
}

/// A provider's fold-out models in the person's order: the listed ones and its custom ones (id, name, custom).
fn ordered_models(kind: &str, cx: &mut App) -> Vec<(String, SharedString, bool)> {
    let listed = provider_models(kind, cx);
    let p = prefs(cx);
    let custom = p.custom.iter().filter(|c| c.kind == kind && !listed.iter().any(|(id, _)| *id == c.id));
    let mut all: Vec<_> = listed.iter().map(|(id, n)| (id.clone(), n.clone(), false)).chain(custom.map(|c| (c.id.clone(), c.name.clone().into(), true))).collect();
    nova_data::sequence_core::sort::by_key(&mut all, |m| rank(&p.order, &m.0));
    all
}

/// Moves `id` one place up or down among its provider's models and saves the order.
fn move_model(kind: &str, id: &str, up: bool, cx: &mut App) {
    let mut ids: Vec<String> = ordered_models(kind, cx).into_iter().map(|m| m.0).collect();
    let Some(i) = ids.iter().position(|m| m == id) else { return };
    let Some(j) = (if up { i.checked_sub(1) } else { Some(i + 1).filter(|&j| j < ids.len()) }) else { return };
    ids.swap(i, j);
    save_order(ids, cx);
}

/// Saves `ids` (one provider's models) ahead of the rest of the person's order.
fn save_order(ids: Vec<String>, cx: &mut App) {
    let p = prefs(cx);
    let rest: Vec<String> = p.order.iter().filter(|o| !ids.contains(o)).cloned().collect();
    p.order = ids.into_iter().chain(rest).filter(|o| !o.contains(['\n', '\r'])).collect();
    super::state::persist(ORDER_KEY, &p.order.join("\n"));
    cx.refresh_windows();
}

/// The Default model Select's width.
const DEFAULT_SELECT_W: f32 = 200.0;

/// A provider's default model is picked from a Select (as easy as the agents page). It is the first
/// shown model in the person's order, the one the model menu offers first; a pick moves that model to the top.
fn default_model_row(kind: &str, cx: &mut App) -> Option<Div> {
    let hidden = prefs(cx).hidden.clone();
    let shown: Vec<(String, SharedString, bool)> = ordered_models(kind, cx).into_iter().filter(|m| !hidden.contains(&m.0)).collect();
    let first = shown.first()?.1.clone();
    let names: Vec<SharedString> = shown.iter().map(|m| m.1.clone()).collect();
    let (k, t) = (kind.to_string(), cx.theme().clone());
    let sel = format!("models-{kind}-default:{first}");
    let pick = super::ui::choice_of(format!("models-{kind}-default"), first, names).lead(icon("crown", 16., t.text1)).width(DEFAULT_SELECT_W).on_pick(move |name, _, cx| make_default(&k, &name, cx));
    let control = div().debug_selector(move || sel).child(pick).into_any_element();
    Some(super::master_detail::field_row(format!("models-{kind}-default-row"), "Default model", None, Some(control), false, cx))
}

/// The Shown Select's value: the shown models' names, as many in full as fit `room` by `width`, then
/// "+N" for the rest; "<shown> of <total>" when not even the first name fits.
fn shown_value(names: &[SharedString], total: usize, room: f32, width: impl Fn(&str) -> f32) -> String {
    let n = names.len();
    (1..=n)
        .rev()
        .map(|k| {
            let words: Vec<&str> = names[..k].iter().map(|s| s.as_ref()).collect();
            if k < n { format!("{} +{}", words.join(", "), n - k) } else { words.join(", ") }
        })
        .find(|v| width(v) <= room)
        .unwrap_or_else(|| format!("{n} of {total}"))
}

/// "Shown in the model menu", a Select of checked rows and the one place a model is shown
/// or hidden: it reads the shown models' names ([`shown_value`]), each row checks (shows) or unchecks (hides) its model,
/// and its star is the list's star.
fn shown_models_row(kind: &str, window: &mut Window, cx: &mut App) -> Option<Div> {
    let (hidden, starred) = { let p = prefs(cx); (p.hidden.clone(), p.starred.clone()) };
    let all = ordered_models(kind, cx);
    if all.is_empty() {
        return None;
    }
    let checked: Vec<bool> = all.iter().map(|m| !hidden.contains(&m.0)).collect();
    let shown: Vec<SharedString> = all.iter().filter(|m| !hidden.contains(&m.0)).map(|m| m.1.clone()).collect();
    let value = shown_value(&shown, all.len(), super::ui::value_room(DEFAULT_SELECT_W), |v| nova_kit::typeface::text_width(v, Role::SECONDARY, window));
    let stars: Vec<bool> = all.iter().map(|m| starred.contains(&m.0)).collect();
    let names: Vec<SharedString> = all.iter().map(|m| m.1.clone()).collect();
    let (k, k2, sel) = (kind.to_string(), kind.to_string(), format!("models-{kind}-shown:{value}"));
    let pick = super::ui::choice_of(format!("models-{kind}-shown"), value, names)
        .width(DEFAULT_SELECT_W)
        .checks(checked, move |i, _, _, cx| flip_nth(&k, i, true, cx))
        .stars(stars, move |i, _, cx| flip_nth(&k2, i, false, cx));
    let control = div().debug_selector(move || sel).child(pick).into_any_element();
    Some(super::master_detail::field_row(format!("models-{kind}-shown-row"), "Shown in the model menu", None, Some(control), false, cx))
}

/// Hides (or shows) or stars (or unstars) `kind`'s `i`th model in the person's order (a row of the Shown Select).
fn flip_nth(kind: &str, i: usize, hide: bool, cx: &mut App) {
    if let Some(m) = ordered_models(kind, cx).get(i) {
        let id = m.0.clone();
        toggle_pref(hide, &id, cx);
    }
}

/// Puts the model named `name` first among `kind`'s models and saves the order.
fn make_default(kind: &str, name: &str, cx: &mut App) {
    let mut ids: Vec<(String, SharedString)> = ordered_models(kind, cx).into_iter().map(|m| (m.0, m.1)).collect();
    let Some(i) = ids.iter().position(|m| m.1.as_ref() == name) else { return };
    let m = ids.remove(i);
    ids.insert(0, m);
    save_order(ids.into_iter().map(|m| m.0).collect(), cx);
}

/// Saves the custom models, one a line.
fn save_custom(list: Vec<CustomModel>, cx: &mut App) {
    let text: Vec<String> = list.iter().map(|c| format!("{}\t{}\t{}\t{}", c.kind, c.id, c.name, c.efforts.join(","))).collect();
    super::state::persist(CUSTOM_KEY, &text.join("\n"));
    prefs(cx).custom = list;
    cx.refresh_windows();
}

/// Opens the "Add custom model" form under `kind`'s models.
fn open_custom_form(kind: &str, cx: &mut App) {
    let mut field = |hint: &str| {
        let hint = hint.to_string();
        cx.new(|cx| {
            let mut f = TextField::new(hint, Role::BODY, cx).pill();
            f.on_change(|_, _, cx| {
                prefs(cx).form_error = None;
                cx.refresh_windows()
            });
            f
        })
    };
    let fields = [field("claude-opus-5-5"), field("Opus 5.5"), field("low, medium, high")];
    prefs(cx).form = Some((kind.to_string(), fields));
    prefs(cx).form_error = None;
    cx.refresh_windows();
}

/// The longest id, name or levels text a custom model takes.
const CUSTOM_MAX: usize = 80;

/// Why a custom model cannot be added, as a code and its words: a tab or line break (one model is one line), a field
/// too long, an id the provider lists, or a name a listed model or another custom one reads as (a twin name would take
/// that model's row and effort levels, PR 1245 review).
fn custom_problem(listed: &[(String, SharedString)], customs: &[CustomModel], kind: &str, id: &str, name: &str, efforts: &str) -> Option<(&'static str, String)> {
    let fields = [kind, id, name, efforts];
    if fields.iter().any(|s| s.contains(['\t', '\n', '\r'])) {
        return Some(("one-line", "Keep the id, name and levels on one line, without tabs.".into()));
    }
    if fields.iter().any(|s| s.chars().count() > CUSTOM_MAX) {
        return Some(("too-long", format!("Keep the id, name and levels to {CUSTOM_MAX} characters each.")));
    }
    if listed.iter().any(|(i, _)| i == id) {
        return Some(("id-taken", format!("{id} is already listed.")));
    }
    let name = if name.is_empty() { id } else { name };
    if listed.iter().any(|(_, n)| n.as_ref() == name) || customs.iter().any(|c| c.name == name && !(c.kind == kind && c.id == id)) {
        return Some(("name-taken", format!("{name} is already listed: give it a name of its own.")));
    }
    None
}

/// Adds the form's model to its provider (the same id again replaces it), or says in the form why it cannot.
fn add_custom(cx: &mut App) {
    let Some((kind, fields)) = prefs(cx).form.clone() else { return };
    let [id, name, efforts] = fields.map(|f| f.read(cx).text().trim().to_string());
    if id.is_empty() {
        return;
    }
    let listed = provider_models(&kind, cx);
    let problem = custom_problem(&listed, &prefs(cx).custom, &kind, &id, &name, &efforts);
    if let Some(p) = problem {
        prefs(cx).form_error = Some(p);
        return cx.refresh_windows();
    }
    let efforts = efforts.split(',').map(str::trim).filter(|e| !e.is_empty()).map(String::from).collect();
    let mut list = prefs(cx).custom.clone();
    list.retain(|c| !(c.kind == kind && c.id == id));
    list.push(CustomModel { kind, name: if name.is_empty() { id.clone() } else { name }, id, efforts });
    prefs(cx).form = None;
    save_custom(list, cx);
}

/// "Copy from" fills the form with a model's effort levels; with no name typed yet it asks for one.
fn copy_from(id: &str, name: &SharedString, cx: &mut App) {
    let Some((_, [_, n, e])) = prefs(cx).form.clone() else { return };
    let efforts: Vec<String> = match prefs(cx).custom.iter().find(|c| c.id == id) {
        Some(c) => c.efforts.clone(),
        None => crate::pages::foundations::composer::levels_of(name).into_iter().map(|l| l.id.to_string()).collect(),
    };
    e.update(cx, |f, cx| f.set_text(efforts.join(", "), cx));
    // The source's own name is taken: the new model needs one of its own.
    if n.read(cx).is_empty() {
        prefs(cx).form_error = Some(("name-taken", format!("{name} is already listed: give it a name of its own.")));
    }
    cx.refresh_windows();
}

/// The form's "Copy from": a kit menu of the provider's models.
fn copy_menu(kind: &str, models: Vec<(String, SharedString, bool)>) -> gpui::AnyElement {
    use nova_kit::overlays::menu::{self, Lead, Menu, MenuEntry, MenuItem};
    let slot = AnchorSlot::new();
    let (probe, at) = (slot.probe(), slot);
    let b = Button::setting(ElementId::Name(format!("models-{kind}-copy").into()), "Copy from", ButtonKind::Secondary).on_click(move |_, window, cx| {
        let Some(anchor) = at.rect(cx) else { return };
        let entries = models
            .iter()
            .map(|(id, name, _)| {
                let (id, name) = (id.clone(), name.clone());
                MenuEntry::Item(MenuItem::new(id.clone(), Lead::None, name.clone()).on_select(move |_, cx| copy_from(&id, &name, cx)))
            })
            .collect();
        let m = cx.new(|_| Menu::new("models-copy", 220.0, entries));
        let (draw, keys) = (m.clone(), m);
        let o = overlays::Overlay::popover("models-copy", anchor, overlays::Placement::MENU, move |window, cx| menu::render(&draw, window, cx).into_any_element())
            .on_key(move |ev, window, cx| menu::handle_key(&keys, ev, window, cx));
        overlays::open(o, window, cx);
    });
    let sel = format!("models-{kind}-copy");
    div().relative().debug_selector(move || sel).child(b).child(probe).into_any_element()
}

/// The "Add custom model" form: the id, name and effort fields, then Copy from, Cancel and Add model.
fn custom_form(kind: &str, fields: [Entity<TextField>; 3], models: Vec<(String, SharedString, bool)>, cx: &App) -> Div {
    let t = cx.theme();
    let named = |what: &str, title: &'static str, f: &Entity<TextField>| {
        let sel = format!("models-{kind}-new-{what}");
        let field = div().flex_1().debug_selector(move || sel).child(nova_kit::controls::pill_host_h(f, None, 28., false, cx));
        div().flex().items_center().gap(u(sp_5)).child(div().w(u(72.)).child(label(title, Role::SECONDARY, t.text2))).child(field)
    };
    let ready = !fields[0].read(cx).text().trim().is_empty();
    let add = Button::primary(ElementId::Name(format!("models-{kind}-save").into()), "Add model");
    let add = if ready { add.on_click(|_, _, cx| add_custom(cx)) } else { add.disabled() };
    let cancel = Button::new(ElementId::Name(format!("models-{kind}-cancel").into()), ButtonKind::Text).label("Cancel").on_click(|_, _, cx| {
        prefs(cx).form = None;
        cx.refresh_windows();
    });
    let save_sel = format!("models-{kind}-save");
    let footer = div().flex().items_center().gap(u(sp_4)).child(copy_menu(kind, models)).child(div().flex_1()).child(cancel).child(div().debug_selector(move || save_sel).child(add));
    let sel = format!("models-{kind}-form");
    let [id, name, efforts] = &fields;
    let error = cx.try_global::<ModelPrefs>().and_then(|p| p.form_error.clone()).map(|(code, words)| {
        let sel = format!("models-{kind}-error:{code}");
        div().debug_selector(move || sel).child(label(words, Role::SECONDARY, t.bad_text))
    });
    div().debug_selector(move || sel).pl(u(MODEL_X)).pr(u(sp_8)).py(u(sp_4)).flex().flex_col().gap(u(sp_4)).child(named("id", "Model id", id)).child(named("name", "Name", name)).child(named("efforts", "Effort", efforts)).children(error).child(footer)
}

/// A connected provider's models, right under its accounts (no "Models 3" row, no repeated logo): a
/// search pill, then one row a model in the person's order, its name ending in its star (no switch, the
/// Shown Select hides a model; a hidden one stays here, dimmed). Move appears on the row under the pointer (a starred
/// one keeps its star) and in its right-click menu, with remove for a custom one; then "Add custom model".
fn models_fold(mut card: Div, kind: &str, window: &mut Window, cx: &mut App) -> Div {
    let all = ordered_models(kind, cx);
    if all.is_empty() {
        return card;
    }
    let t = cx.theme().clone();
    let field = match prefs(cx).search.get(kind) {
        Some(f) => f.clone(),
        None => {
            let f = cx.new(|cx| {
                let mut f = TextField::new("Search models", Role::BODY, cx).pill();
                f.on_change(|_, _, cx| cx.refresh_windows());
                f
            });
            prefs(cx).search.insert(kind.to_string(), f.clone());
            f
        }
    };
    let sel = format!("models-{kind}-search");
    card = card.child(div().debug_selector(move || sel).pl(u(super::master_detail::DETAIL_PAD)).pr(u(super::master_detail::DETAIL_PAD)).py(u(nova_kit::units::sp_2)).child(nova_kit::controls::pill_host_h(&field, None, 28., false, cx)));
    let q = field.read(cx).text().to_string();
    let (starred, hidden) = { let p = prefs(cx); (p.starred.clone(), p.hidden.clone()) };
    let shown: Vec<_> = all.iter().filter(|(id, name, _)| model_matches(id, name, &q)).collect();
    if shown.is_empty() {
        let sel = format!("models-{kind}-none");
        let none = row(ElementId::Name(sel.clone().into()), "No models match").lead(div(), MODEL_X, MODEL_X).title_color(t.text3);
        card = card.child(div().debug_selector(move || sel).child(none));
    }
    let reorder = q.trim().is_empty();
    for (m, name, custom) in shown {
        let (star, hid) = (starred.contains(m), hidden.contains(m));
        // Move, star and remove fade in with the row's hover (ease::HOVER) instead of popping (motion pass).
        let hs = nova_kit::controls::hover_state(ElementId::Name(format!("model-row-{kind}-{m}-hover").into()), window, cx);
        let k = nova_kit::controls::hover_mix(&hs, window, cx);
        let quiet = |e: Div, keep: bool| if keep { e } else { e.opacity(k) };
        let mut r = row(ElementId::Name(format!("model-{kind}-{m}").into()), name.clone()).lead(div(), MODEL_X, MODEL_X).title_color(if hid { t.text3 } else { t.text2 });
        // A custom model's remove comes first, so every row's move, star and switch line up.
        if *custom {
            let (k, m2) = (kind.to_string(), m.clone());
            r = r.right(quiet(model_action("remove", m, "trash", move |cx| remove_custom(&k, &m2, cx)), false));
        }
        if reorder {
            let (k1, k2, m1, m2) = (kind.to_string(), kind.to_string(), m.clone(), m.clone());
            r = r.right(quiet(model_action("up", m, "chevron-up", move |cx| move_model(&k1, &m1, true, cx)), false)).right(quiet(model_action("down", m, "chevron-down", move |cx| move_model(&k2, &m2, false, cx)), false));
        }
        r = r.right(quiet(pref_button("star", m, if star { "star-filled" } else { "star" }, star, false), star));
        let (k, m2, c) = (kind.to_string(), m.clone(), *custom);
        let menu = move |at: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut App| model_menu(&k, &m2, c, reorder, at, window, cx);
        use nova_kit::overlays::context::ContextMenuExt;
        let rsel = format!("model-row-{kind}-{m}");
        card = card.child(div().id(ElementId::Name(rsel.clone().into())).debug_selector(move || rsel).on_hover(nova_kit::controls::fade_listener(hs)).on_context_menu(menu).child(r));
    }
    match prefs(cx).form.clone().filter(|(k, _)| k == kind) {
        Some((_, fields)) => card.child(custom_form(kind, fields, all, cx)),
        None => {
            let k = kind.to_string();
            let sel = format!("models-{kind}-add");
            let add = row(ElementId::Name(sel.clone().into()), "Add custom model").lead(icon("plus", 12., t.text3), MODEL_X, MODEL_X + 20.).title_color(t.text2).on_click(move |_, _, cx| open_custom_form(&k, cx));
            card.child(div().debug_selector(move || sel).child(add))
        }
    }
}

/// The person's providers: every one with an account, then every installed CLI without one, in the CLI order.
pub fn merge(accounts: Vec<ProviderAccounts>, installed: &[String]) -> Vec<Prov> {
    let mut out: Vec<Prov> = accounts
        .into_iter()
        .filter(|p| !retired(&p.provider))
        .map(|p| Prov { cli: false, overrides: p.overrides.into_iter().map(|o| o.account_id).collect(), kind: p.provider, accounts: p.accounts, custom: None })
        .collect();
    for k in installed.iter().filter(|k| !retired(k)) {
        if !out.iter().any(|p| &p.kind == k) {
            out.push(Prov { kind: k.clone(), accounts: vec![], cli: false, overrides: vec![], custom: None });
        }
    }
    for p in &mut out {
        p.cli = installed.contains(&p.kind);
    }
    out
}

/// The id of a CLI's own sign-in in its default home when no account row holds it (the run engine's and the limits
/// probe's id): `default-claude`.
pub fn default_id(kind: &str) -> String {
    format!("default-{kind}")
}

/// A CLI signed in on its own default home (Claude Code's keychain, a terminal login) with no account row is the
/// person's own setup, not a found CLI: it shows as a connected instance, as T3 Code shows the CLI's own sign-in, under
/// [`default_id`], with the email and plan its check read. `signed_in` is (kind, identity, plan) for each CLI whose last
/// check found it signed in.
pub fn with_default_sign_ins(mut list: Vec<Prov>, signed_in: &[(String, Option<String>, Option<String>)]) -> Vec<Prov> {
    for p in list.iter_mut().filter(|p| p.cli && p.accounts.is_empty() && p.custom.is_none()) {
        let Some((_, who, plan)) = signed_in.iter().find(|(k, _, _)| *k == p.kind) else { continue };
        p.accounts.push(AccountRow {
            id: default_id(&p.kind),
            provider: p.kind.clone(),
            name: who.clone().unwrap_or_else(|| "CLI sign-in".into()),
            plan: plan.clone(),
            identity: who.clone(),
            connected_as: ConnectedAs::CliSignIn,
            is_default: true,
            created_at: 1,
            sign_in: SignIn::SignedIn,
        });
    }
    list
}

/// Each signed-in CLI's (kind, identity, plan), from the last check.
fn signed_in_clis(cx: &mut App) -> Vec<(String, Option<String>, Option<String>)> {
    let Some(e) = clis::clis(cx) else { return Vec::new() };
    let c = e.read(cx);
    c.list
        .iter()
        .filter(|cli| cli.installed() && cli.sign_in == clis::SignIn::SignedIn)
        .map(|cli| {
            let plan = c.auths.iter().find(|(k, _)| *k == cli.kind).map(|(_, a)| a.strip_suffix(" plan").unwrap_or(a).to_string());
            let who = cli.account.clone().filter(|w| plan.as_deref() != Some(w.as_str()) && w != "API key");
            (cli.kind.clone(), who, plan)
        })
        .collect()
}

/// Marks the providers that are custom ones with their name, base URL and state word.
pub fn with_custom(mut list: Vec<Prov>, customs: &[CustomProvider]) -> Vec<Prov> {
    for p in &mut list {
        p.custom = customs.iter().find(|c| c.id == p.kind).map(|c| Custom { name: c.name.clone(), base_url: c.base_url.clone(), state: c.state });
    }
    list
}

/// The provider's name on the page: a custom one's own, else its company.
pub fn pname(p: &Prov) -> String {
    p.custom.as_ref().map_or_else(|| provider_name(&p.kind).to_string(), |c| c.name.clone())
}

/// The logo name of a provider's rows.
fn logo_of(p: &Prov) -> String {
    p.custom.as_ref().map_or_else(|| harness(&p.kind).to_string(), |c| c.name.clone())
}

/// The Name and Base URL "Add provider" starts with: a preset's, or empty for Custom.
pub fn seed(preset: Option<&str>) -> (String, String) {
    nova_data::seq_accounts::CUSTOM_PRESETS
        .iter()
        .find(|p| Some(p.name) == preset)
        .map_or_else(Default::default, |p| (p.name.to_string(), p.base_url.to_string()))
}

/// The Base URL a typed Name fills in: a preset's, when the URL field is still empty.
pub fn url_for_name(name: &str, url: &str) -> Option<String> {
    if !url.trim().is_empty() {
        return None;
    }
    nova_data::seq_accounts::CUSTOM_PRESETS.iter().find(|p| p.name.eq_ignore_ascii_case(name.trim())).map(|p| p.base_url.to_string())
}

thread_local! {
    static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many times the page has read the accounts and custom providers from the core on this thread (tests count
/// them: the page reads them as it draws, so a frame that reuses it as drawn reads nothing, T6).
pub fn reads() -> usize {
    READS.with(std::cell::Cell::get)
}

/// Whether provider `p` can start a turn now: a custom provider (it has its key) or one the person added with an
/// account signed in. A CLI found on this computer but never added is not connected (T3 Code: the person adds it),
/// and a CLI sign-in follows the CLI's last check (`cli`) when there is one, signed in or out, over the stored state.
pub fn connected(p: &Prov, cli: Option<&clis::SignIn>) -> bool {
    p.custom.is_some()
        || p.accounts.iter().any(|a| match (a.connected_as == ConnectedAs::CliSignIn, cli) {
            (true, Some(clis::SignIn::SignedIn)) => true,
            (true, Some(clis::SignIn::SignedOut)) => false,
            _ => a.sign_in == SignIn::SignedIn,
        })
}

/// The kinds of the providers that are [`connected`]: what the pickers offer.
pub fn connected_kinds(cx: &mut App) -> std::collections::BTreeSet<String> {
    let signs: HashMap<String, clis::SignIn> = clis::clis(cx).map(|e| e.read(cx).list.iter().filter(|c| c.installed()).map(|c| (c.kind.clone(), c.sign_in)).collect()).unwrap_or_default();
    accounts(cx).into_iter().filter(|p| connected(p, signs.get(&p.kind))).map(|p| p.kind).collect()
}

/// The providers with their accounts: the person's, or the scenes' sample.
pub(crate) fn accounts(cx: &mut App) -> Vec<Prov> {
    real(cx).unwrap_or_else(sample)
}

fn real(cx: &mut App) -> Option<Vec<Prov>> {
    let api = nova_data::api(cx)?;
    READS.with(|r| r.set(r.get() + 1));
    // Only providers the person added appear here. An installed CLI or an old default-home sign-in they never added
    // stays off this page and is never probed for it.
    let accounts = api.accounts_list().unwrap_or_default();
    let rows = api.provider_status();
    let mut installed: Vec<String> = rows
        .iter()
        .filter(|r| r.result.installed)
        .map(|r| r.provider.clone())
        .collect();
    // An added provider was installed when the person saved it. With no person-asked missing row since then the page
    // does not guess it is gone; only its Check again (or opening its detail) checks it.
    for p in &accounts {
        let missing = rows
            .iter()
            .any(|r| r.provider == p.provider && !r.result.installed);
        if !missing && !installed.contains(&p.provider) {
            installed.push(p.provider.clone());
        }
    }
    let list = with_custom(
        merge(accounts, &installed),
        &api.custom_providers().unwrap_or_default(),
    );
    read_plans(&list, &api, cx);
    Some(list)
}

/// The plan read back from each CLI's own status has started (once per run).
#[derive(Default)]
struct PlansRead(bool);
impl Global for PlansRead {}

/// A CLI account with no plan yet (one signed in outside Connect) gets it from its CLI's own status, off the UI
/// thread, once; the page redraws when one came back.
fn read_plans(list: &[Prov], api: &nova_data::Api, cx: &mut App) {
    let missing = list.iter().any(|p| p.cli && p.accounts.iter().any(|a| a.connected_as == ConnectedAs::CliSignIn && a.plan.is_none()));
    if !missing || cx.default_global::<PlansRead>().0 {
        return;
    }
    cx.default_global::<PlansRead>().0 = true;
    let Ok(rx) = api.accounts_read_plans() else { return };
    cx.spawn(async move |cx| {
        if rx.recv().await.is_ok_and(|n| n > 0) {
            let _ = cx.update(|cx| cx.refresh_windows());
        }
    })
    .detach();
}

/// The open Add key field: which provider, and its text.
struct KeyForm(Option<(String, Entity<TextField>)>);
impl Global for KeyForm {}

fn key_form(cx: &App) -> Option<(String, Entity<TextField>)> {
    cx.try_global::<KeyForm>().and_then(|f| f.0.clone())
}

pub(crate) fn failed(what: &str, e: String, cx: &mut App) {
    // The toast line says why in a sentence the person can read ("Could not save the provider. Sequence cannot set up
    // Foo yet."); a raw cause (SQL, an OS error, a path) stays in the hover detail and the line says to try again.
    let t = match nova_data::plain_error(&e) {
        (line, None) => nova_kit::overlays::Toast::error(format!("{what}. {line}")).detail(e),
        (_, Some(raw)) => nova_kit::overlays::Toast::error(format!("{what}. Try again.")).detail(raw),
    };
    #[cfg(test)]
    RAISED.with(|r| r.borrow_mut().push(format!("{}\n{}", t.text, t.detail.as_deref().unwrap_or_default())));
    nova_kit::overlays::toast(t, cx);
}

#[cfg(test)]
thread_local! {
    /// The error toasts raised on this thread, title and detail: the kit's `toast_texts` reads titles only, and the
    /// cause rides in the detail (#854).
    static RAISED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The error toasts raised on this thread, each its title and detail (tests: no toast carries a key, #854).
#[cfg(test)]
pub(crate) fn raised() -> Vec<String> {
    RAISED.with(|r| r.borrow().clone())
}

/// Runs one accounts write on the person's data, then redraws.
fn write(cx: &mut App, what: &str, f: impl FnOnce(&nova_data::Api) -> Result<(), String>) {
    wrote(cx, what, f);
}

/// [`write`], saying whether the write went through (an error is toasted; no data writes nothing).
fn wrote(cx: &mut App, what: &str, f: impl FnOnce(&nova_data::Api) -> Result<(), String>) -> bool {
    let Some(api) = nova_data::api(cx) else { return false };
    let ok = match f(&api) {
        Ok(()) => true,
        Err(e) => {
            failed(what, e, cx);
            false
        }
    };
    // Every write here is to the person's providers or accounts (an add, a remove, a default): open chats re-read theirs.
    if ok {
        crate::chat::providers_changed(cx);
    }
    cx.refresh_windows();
    ok
}

/// Each provider's Connect, as its one line under Add account shows it.
#[derive(Default)]
struct Connecting(HashMap<String, Connect>);
impl Global for Connecting {}

fn connecting(kind: &str, cx: &App) -> Option<Connect> {
    cx.try_global::<Connecting>().and_then(|c| c.0.get(kind).cloned())
}

/// A Connect step staged for a test of another page that follows it.
#[cfg(test)]
pub(crate) fn stage_connecting(kind: &str, c: Connect, cx: &mut App) {
    set_connecting(kind, c, cx);
}

fn set_connecting(kind: &str, c: Connect, cx: &mut App) {
    cx.default_global::<Connecting>().0.insert(kind.to_string(), c);
    cx.refresh_windows();
}

/// The code field of each provider's sign-in that asked for a pasted code (Claude Code). The code is a secret in
/// transit: the field is secure, and it is wiped when the sign-in moves on.
#[derive(Default)]
struct CodeFields(HashMap<String, Entity<TextField>>);
impl Global for CodeFields {}

/// Which account a running Connect is for: `Some(id)` for "Sign in again" on that account, `None` for a new one (the
/// provider's newest account). Only that row says Checking while it runs.
#[derive(Default)]
struct ConnectTarget(HashMap<String, Option<String>>);
impl Global for ConnectTarget {}

/// Is `kind`'s sign-in waiting for the code the browser showed? (First run's answer bar reads this to take a paste.)
pub(crate) fn awaiting_code(kind: &str, cx: &App) -> bool {
    matches!(connecting(kind, cx), Some(Connect::AwaitingCode { .. }))
}

/// Gives the code the person pasted to `kind`'s waiting sign-in. The code goes to the CLI once; it is never logged,
/// stored or sent in an event.
pub(crate) fn submit_sign_in_code(kind: &str, pasted: &str, cx: &App) -> Result<(), String> {
    let api = nova_data::api(cx).ok_or("Sequence is not open on your data.")?;
    api.accounts_submit_code(kind, pasted)
}

/// The sign-in row's Submit: sends what the code field holds, then wipes it.
fn submit_code(kind: &str, cx: &mut App) {
    let Some(field) = cx.try_global::<CodeFields>().and_then(|f| f.0.get(kind).cloned()) else { return };
    let pasted = field.read(cx).text().to_string();
    match submit_sign_in_code(kind, &pasted, cx) {
        Ok(()) => field.update(cx, |f, cx| f.set_text("", cx)),
        Err(why) => failed("Could not send the code", why, cx),
    }
    cx.refresh_windows();
}

/// The code field for `kind`, made when its sign-in first asks; Return submits, as Submit does.
fn code_field(kind: &str, cx: &mut App) -> Entity<TextField> {
    if let Some(f) = cx.default_global::<CodeFields>().0.get(kind) {
        return f.clone();
    }
    let k = kind.to_string();
    let field = cx.new(|cx| {
        let mut f = TextField::new("Paste the code", Role::BODY, cx).secure();
        f.on_submit(move |_, _, cx| submit_code(&k, cx));
        f
    });
    cx.default_global::<CodeFields>().0.insert(kind.to_string(), field.clone());
    field
}

/// The scenes' Connect: OpenAI's device code waiting for the person (607c).
fn sample_connecting(kind: &str) -> Option<Connect> {
    (kind == "codex").then(|| Connect::Code { url: "https://auth.openai.com/codex/device".into(), code: "ABCD-12345".into() })
}

/// The scenes' Claude sign-in waiting for the pasted code (`providers/claude/code`): the field the app shows.
#[derive(Default)]
struct SampleCode(Option<String>);
impl Global for SampleCode {}

fn sample_awaiting_code(kind: &str, cx: &mut App) -> Option<Connect> {
    if cx.default_global::<SampleCode>().0.as_deref() != Some(kind) {
        return None;
    }
    code_field(kind, cx);
    Some(Connect::AwaitingCode { url: "https://claude.ai/oauth/authorize".into() })
}

/// "Sign in with browser" (T46): the line a provider shows while the browser is out, then the new account.
#[derive(Clone, Debug, PartialEq)]
pub enum BrowserSignIn {
    Waiting { state: String },
    Done { account_id: String, name: String },
    Failed { reason: String },
}

impl BrowserSignIn {
    pub fn words(&self) -> String {
        match self {
            BrowserSignIn::Waiting { .. } => "Waiting for the browser\u{2026}".into(),
            BrowserSignIn::Done { name, .. } => format!("Connected: {name}"),
            BrowserSignIn::Failed { reason } => format!("Did not finish: {reason}"),
        }
    }

    /// What `oauth://done` says: the new account, or the one-line reason. `None` for a cancelled wait.
    pub fn from_done(payload: &serde_json::Value) -> Option<BrowserSignIn> {
        if let Some(a) = payload.get("account") {
            let s = |k: &str| a.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
            return Some(BrowserSignIn::Done { account_id: s("id"), name: s("label") });
        }
        let reason = payload.get("error").and_then(|v| v.as_str()).unwrap_or("no answer").to_string();
        (reason != "sign-in cancelled").then_some(BrowserSignIn::Failed { reason })
    }
}

/// Each provider's browser sign-in, by provider id.
#[derive(Default)]
struct Browsing(HashMap<String, BrowserSignIn>);
impl Global for Browsing {}

fn browsing(kind: &str, cx: &App) -> Option<BrowserSignIn> {
    cx.try_global::<Browsing>().and_then(|b| b.0.get(kind).cloned())
}

fn set_browsing(kind: &str, b: Option<BrowserSignIn>, cx: &mut App) {
    let all = &mut cx.default_global::<Browsing>().0;
    match b {
        Some(b) => all.insert(kind.to_string(), b),
        None => all.remove(kind),
    };
    cx.refresh_windows();
}

/// Starts the sign-in, opens its page with the platform's opener, and waits off the UI thread for `oauth://done`'s
/// answer; the account row follows (the list is read again on redraw).
fn sign_in_with_browser(kind: String, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    let s = match api.oauth_start(&kind) {
        Ok(s) => s,
        Err(reason) => return set_browsing(&kind, Some(BrowserSignIn::Failed { reason }), cx),
    };
    if let Err(reason) = nova_data::seq_shell::oauth::open_in_browser(&s.auth_url) {
        let _ = api.oauth_cancel(&s.state);
        return set_browsing(&kind, Some(BrowserSignIn::Failed { reason }), cx);
    }
    set_browsing(&kind, Some(BrowserSignIn::Waiting { state: s.state.clone() }), cx);
    let state = s.state;
    let task = cx.background_executor().spawn(async move {
        let got = api.oauth_finish(&state);
        got.map(|a| serde_json::json!({ "account": a })).unwrap_or_else(|e| serde_json::json!({ "error": e }))
    });
    cx.spawn(async move |cx| {
        let done = task.await;
        let _ = cx.update(|cx| {
            let next = BrowserSignIn::from_done(&done);
            if matches!(next, Some(BrowserSignIn::Done { .. })) && kind.starts_with(nova_data::seq_accounts::CUSTOM_PREFIX) {
                close_add_form(cx);
            }
            set_browsing(&kind, next, cx);
        });
    })
    .detach();
}

/// The browser sign-in's one line: what is happening and, while it waits, a spinner and Cancel on the same
/// row (607g).
fn browser_line(kind: &str, b: &BrowserSignIn, window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let mut d = div().flex().items_center().gap(u(sp_5)).pl(u(SUB_X)).pr(u(INSET)).pb(u(LINE_UNDER));
    match b {
        BrowserSignIn::Waiting { state } => {
            let ssel = format!("oauth-spin-{kind}");
            d = d
                .child(div().debug_selector(move || ssel).child(nova_kit::controls::spinner(12., t.text2, window, cx)))
                .child(ink_clip(label(b.words(), Role::SECONDARY, t.text2), &format!("oauth-words-{kind}")));
            let (k, st, csel) = (kind.to_string(), state.clone(), format!("oauth-cancel-{kind}"));
            let cancel = Button::setting(ElementId::Name(csel.clone().into()), "Cancel", ButtonKind::Secondary).on_click(move |_, _, cx| {
                if let Some(api) = nova_data::api(cx) {
                    let _ = api.oauth_cancel(&st);
                }
                set_browsing(&k, None, cx);
            });
            d = d.child(div().debug_selector(move || csel).child(cancel));
        }
        _ => {
            let (glyph, color) = if matches!(b, BrowserSignIn::Done { .. }) { ("check", t.ok) } else { ("x", t.bad_text) };
            d = d.child(icon(glyph, 12., color)).child(label(b.words(), Role::SECONDARY, color));
        }
    }
    d
}


/// Connect <provider>: the CLI's own login, headless, on a new account; each step redraws the line. A device code
/// opens its link in the browser where there is a graphical one.
fn connect(kind: String, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    let rx = match api.accounts_connect(&kind) {
        Ok(rx) => rx,
        Err(reason) => return set_connecting(&kind, Connect::Failed { reason }, cx),
    };
    cx.default_global::<ConnectTarget>().0.insert(kind.clone(), None);
    follow(kind, rx, cx);
}

/// First run's Sign in: the same Connect as this page's row, so its steps show on both.
pub(crate) fn connect_for_first_run(kind: &str, cx: &mut App) {
    connect(kind.to_string(), cx);
}

/// What Save does instead of opening the provider's Settings page.
#[derive(Default)]
struct AfterSave(Option<std::rc::Rc<dyn Fn(&str, &mut App)>>);
impl Global for AfterSave {}

/// The providers the add dialog or inline onboarding has checked (tests: a pick checks only itself).
pub fn checked_picks(cx: &App) -> Vec<String> {
    cx.try_global::<PickChecks>().map(|p| p.0.keys().cloned().collect()).unwrap_or_default()
}

/// The line of a Connect running for `kind`, as the first run's sign-in row draws it: its buttons at the talk's one
/// title size (not three or four different fonts and sizes).
pub(crate) fn connect_line_for(kind: &str, cx: &App) -> Option<Div> {
    connecting(kind, cx).map(|c| connect_line_at(kind, &c, true, cx))
}

/// Shows each step of a Connect on the provider's line; a finished one opens the name field.
fn follow(kind: String, rx: nova_data::async_channel::Receiver<Connect>, cx: &mut App) {
    set_connecting(&kind, Connect::Starting, cx);
    cx.spawn(async move |cx| {
        while let Ok(step) = rx.recv().await {
            let _ = cx.update(|cx| {
                // A login the CLI already holds is used, never asked about: the person need not sign in again.
                if matches!(step, Connect::Already { .. }) {
                    cx.default_global::<Adopted>().0.push(kind.clone());
                    return adopt_login(kind.clone(), cx);
                }
                if let Connect::AwaitingCode { url } = &step {
                    code_field(&kind, cx);
                    // The first run's chat box takes the code too; this row's field serves Settings.
                    let k = kind.clone();
                    crate::pages::foundations::first_run::ask_for_code(&kind, Some(url.clone()).filter(|u| !u.is_empty()), move |code, cx| submit_sign_in_code(&k, code, cx), cx);
                } else if let Some(f) = cx.default_global::<CodeFields>().0.remove(&kind) {
                    f.update(cx, |f, cx| f.set_text("", cx));
                }
                if let Connect::Code { url, .. } = &step {
                    if shell::has_browser() {
                        cx.open_url(url);
                    }
                }
                if let Connect::Connected { account_id, .. } = &step {
                    named_after_connect(&kind, account_id, cx);
                }
                if step.done() {
                    crate::pages::foundations::first_run::done_with_code(&kind, cx);
                }
                set_connecting(&kind, step, cx);
            });
        }
    })
    .detach();
}

/// A connected account gets the name typed at the Name step, else the name field opens with what the CLI reports.
fn named_after_connect(kind: &str, account_id: &str, cx: &mut App) {
    match cx.default_global::<PendingNames>().0.remove(kind) {
        Some(name) => {
            let id = account_id.to_string();
            write(cx, "Could not name the account", move |api| api.accounts_rename(&id, &name).map(|_| ()));
        }
        None => open_naming(account_id, cx),
    }
}

/// "Add" on a login the CLI already holds on this computer: the person's yes. Only now does the account exist.
/// Providers whose found login was just adopted: Add provider finishes by itself once it is connected.
#[derive(Default)]
struct Adopted(Vec<String>);
impl Global for Adopted {}

fn adopt_login(kind: String, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    set_connecting(&kind, Connect::Starting, cx);
    cx.default_global::<ConnectTarget>().0.insert(kind.clone(), None);
    let k = kind.clone();
    // The CLI's own status command runs: off the foreground.
    let task = cx.background_executor().spawn(async move { api.accounts_adopt_login(&k) });
    cx.spawn(async move |cx| {
        let got = task.await;
        let _ = cx.update(|cx| match got {
            Ok(a) => {
                named_after_connect(&kind, &a.id, cx);
                set_connecting(&kind, Connect::Connected { account_id: a.id, plan: a.plan }, cx);
            }
            Err(reason) => set_connecting(&kind, Connect::Failed { reason }, cx),
        });
    })
    .detach();
}

/// "Sign in as someone else" on a login the CLI already holds: a new account with a home of its own and the CLI's login.
fn connect_own(kind: String, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    match api.accounts_connect_own(&kind) {
        Ok(rx) => {
            cx.default_global::<ConnectTarget>().0.insert(kind.clone(), None);
            follow(kind, rx, cx)
        }
        Err(reason) => set_connecting(&kind, Connect::Failed { reason }, cx),
    }
}

/// "Sign in as someone else": the CLI signs out of the account's home, then runs its login again.
fn sign_in_again(kind: String, account_id: String, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    match api.accounts_sign_in_again(&account_id) {
        Ok(rx) => {
            cx.default_global::<ConnectTarget>().0.insert(kind.clone(), Some(account_id));
            follow(kind, rx, cx)
        }
        Err(reason) => set_connecting(&kind, Connect::Failed { reason }, cx),
    }
}

/// The open name field: which account, and its text (Connect ends with it, the pencil opens it).
struct Naming(Option<(String, Entity<TextField>)>);
impl Global for Naming {}

fn naming(cx: &App) -> Option<(String, Entity<TextField>)> {
    cx.try_global::<Naming>().and_then(|n| n.0.clone())
}

/// The name field for an account, prefilled with its name (Connect named it from what the CLI reports).
fn open_naming(account_id: &str, cx: &mut App) {
    let name = real(cx).and_then(|l| l.into_iter().flat_map(|p| p.accounts).find(|a| a.id == account_id)).map(|a| a.name).unwrap_or_default();
    let field = cx.new(|cx| TextField::new("Name this account", Role::BODY, cx).with_text(name));
    cx.set_global(Naming(Some((account_id.to_string(), field))));
    cx.refresh_windows();
}

fn name_line(id: String, field: Entity<TextField>, cx: &App) -> Div {
    let t = cx.theme().clone();
    let f2 = field.clone();
    let i2 = id.clone();
    let save = Button::primary(ElementId::Name(format!("acct-name-save-{id}").into()), "Save").on_click(move |_, _, cx| {
        let (id, name) = (i2.clone(), f2.read(cx).text().to_string());
        write(cx, "Could not rename the account", move |api| api.accounts_rename(&id, &name).map(|_| ()));
        cx.set_global(Naming(None));
    });
    let boxed = nova_kit::controls::field_well(&t).flex_1().h(u(FIELD_H)).px(u(FIELD_PAD)).child(field);
    div().flex().items_center().gap(u(sp_5)).pl(u(SUB_X)).pr(u(INSET)).pb(u(LINE_UNDER)).child(boxed).child(save)
}

/// A one-line status that fills the row and ends in an ellipsis: the clip reaches INK_OVERHANG past the label's
/// line box, which is only its font size tall, so descenders (g, p) are not cut off.
fn ink_clip(text: Div, sel: &str) -> Div {
    let o = nova_kit::typeface::INK_OVERHANG;
    let (clip, words) = (format!("{sel}-clip"), sel.to_string());
    div()
        .min_w_0()
        .flex_1()
        .flex()
        .items_center()
        .py(u(o))
        .my(u(-o))
        .overflow_hidden()
        .debug_selector(move || clip)
        .child(text.min_w_0().text_ellipsis().debug_selector(move || words))
}

/// The one spot a Connect reports: what is happening; a device code is two lines — the words, the big code
/// and Copy, then "Open sign-in page" on its own line, the URL itself never drawn (607c).
pub(super) fn connect_line(kind: &str, c: &Connect, cx: &App) -> Div {
    connect_line_at(kind, c, false, cx)
}

/// [`connect_line`] with its buttons at the pop-up size when `big`.
fn connect_line_at(kind: &str, c: &Connect, big: bool, cx: &App) -> Div {
    let sized = move |b: Button| if big { b.large() } else { b };
    let t = cx.theme().clone();
    let (glyph, color) = match c {
        Connect::Connected { .. } => ("check", t.ok),
        Connect::Already { .. } => ("link", t.text1),
        Connect::Failed { .. } => ("x", t.bad_text),
        _ => ("link", t.text2),
    };
    let sel = format!("connect-line-{kind}");
    let head = || {
        div()
            .flex()
            .items_center()
            .gap(u(sp_5))
            .child(icon(glyph, 12., color))
            .child(ink_clip(label(c.words(), Role::SECONDARY, color), &format!("connect-words-{kind}")))
    };
    let osel = format!("connect-open-{kind}");
    let open = |url: &str| {
        let (url, osel) = (url.to_string(), osel.clone());
        div().debug_selector(move || osel).child(
            sized(Button::new(ElementId::Name(format!("connect-open-{kind}").into()), ButtonKind::Text).label("Open sign-in page")).on_click(move |_, _, cx| cx.open_url(&url)),
        )
    };
    let mut d = div().debug_selector(move || sel).flex().flex_col().pb(u(LINE_UNDER));
    match c {
        Connect::Code { url, code } => {
            let (csel, cpysel, copy_code) = (format!("connect-code-{kind}"), format!("connect-copy-{kind}"), code.clone());
            let copy = sized(Button::setting(ElementId::Name(cpysel.clone().into()), "Copy", ButtonKind::Secondary)).icon("copy").on_click(move |_, _, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_code.clone()));
                nova_kit::overlays::toast(nova_kit::overlays::Toast::info("Code copied"), cx);
            });
            d = d
                .child(div().flex().items_center().gap(u(sp_5)).child(div().debug_selector(move || csel).child(mono(code.clone(), 15., t.text1))).child(div().flex_1()).child(div().debug_selector(move || cpysel).child(copy)))
                .child(div().pt(u(sp_2)).flex().child(open(url)));
        }
        Connect::Browser { url, .. } => {
            d = d.child(head().child(open(url)));
        }
        Connect::AwaitingCode { url } => {
            d = d.child(head().when(!url.is_empty(), |h| h.child(open(url))));
            if let Some(field) = cx.try_global::<CodeFields>().and_then(|f| f.0.get(kind).cloned()) {
                let (k_sub, k_cancel) = (kind.to_string(), kind.to_string());
                let submit = sized(Button::primary(ElementId::Name(format!("connect-code-submit-{kind}").into()), "Submit")).on_click(move |_, _, cx| submit_code(&k_sub, cx));
                let cancel = sized(Button::new(ElementId::Name(format!("connect-code-cancel-{kind}").into()), ButtonKind::Text).label("Cancel")).on_click(move |_, _, _| shell::cancel_sign_in(&k_cancel));
                let (fsel, ssel) = (format!("connect-code-field-{kind}"), format!("connect-code-submit-{kind}"));
                let boxed = nova_kit::controls::field_well(&t).debug_selector(move || fsel).flex_1().min_w_0().h(u(FIELD_H)).px(u(FIELD_PAD)).child(field);
                d = d.child(div().pt(u(nova_kit::units::sp_2)).flex().items_center().gap(u(sp_5)).child(boxed).child(div().debug_selector(move || ssel).child(submit)).child(cancel));
            }
        }
        Connect::Already { .. } => {
            let (k1, k2) = (kind.to_string(), kind.to_string());
            let yes = sized(Button::primary(ElementId::Name(format!("connect-yes-{kind}").into()), "Add")).on_click(move |_, _, cx| adopt_login(k1.clone(), cx));
            let other = sized(Button::secondary(ElementId::Name(format!("connect-other-{kind}").into()), "Sign in as someone else")).on_click(move |_, _, cx| connect_own(k2.clone(), cx));
            let (wsel, ysel, osel2) = (format!("connect-words-{kind}"), format!("connect-yes-{kind}"), format!("connect-other-{kind}"));
            let words = div().min_w_0().flex_1().debug_selector(move || wsel).child(label(c.words(), Role::SECONDARY, color));
            d = d
                .child(div().flex().items_start().gap(u(sp_5)).child(icon(glyph, 12., color)).child(words))
                .child(div().pt(u(nova_kit::units::sp_3)).flex().flex_wrap().items_center().gap(u(sp_5)).child(div().debug_selector(move || ysel).child(yes)).child(div().debug_selector(move || osel2).child(other)));
        }
        _ => {
            d = d.child(head());
        }
    }
    d
}

/// What the one Connect button of a provider does: the CLI's own login (headless), the CLI's sign-in window where it has
/// no headless login, or the key field when the CLI is not on this computer. `None`: nothing to connect with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ConnectBy {
    Login,
    Window,
    Key,
}

pub fn connect_by(kind: &str, cli: bool) -> Option<ConnectBy> {
    match (cli, shell::login_args(kind).is_some()) {
        (true, true) => Some(ConnectBy::Login),
        (true, false) => Some(ConnectBy::Window),
        (false, _) if takes_key(kind) => Some(ConnectBy::Key),
        _ => None,
    }
}

pub(crate) fn takes_key(kind: &str) -> bool {
    matches!(kind, "claude" | "codex" | "gemini")
}

/// "Use an API key instead" under Connect: a key is always reachable, so it shows wherever Connect is not already the
/// key path (the CLI being installed must not hide the key).
pub fn key_link(kind: &str, cli: bool) -> bool {
    takes_key(kind) && connect_by(kind, cli) != Some(ConnectBy::Key)
}

/// An account's state in one word, and what it means for the tooltip.
pub fn state_word(p: &Prov, a: &AccountRow) -> (&'static str, String) {
    let name = pname(p);
    if a.is_default {
        ("Default", format!("New chats with {name} run on this account"))
    } else if p.overrides.contains(&a.id) {
        ("Override", "A project, workspace or Pilot runs on this account instead of the default".into())
    } else {
        match a.connected_as {
            ConnectedAs::ApiKey => ("Key", "Connected with an API key, billed per use".into()),
            ConnectedAs::Proxy => ("Proxy", "Connected through your own proxy".into()),
            ConnectedAs::CliSignIn => ("Connected", format!("Signed in through {}", cli_name(&p.kind))),
        }
    }
}

/// Opens the key form for `kind` with its field focused for the paste; Return saves, as Save key does (#769).
pub(crate) fn open_key_field(kind: &str, window: &mut Window, cx: &mut App) {
    let k = kind.to_string();
    let field = cx.new(|cx| {
        let mut f = TextField::new("Paste the API key", Role::BODY, cx).secure();
        f.on_submit(move |_, w, cx| save_key(&k, w, cx));
        f
    });
    window.focus(&field.focus_handle(cx), cx);
    set_key_form(Some((kind.to_string(), field)), cx);
    cx.refresh_windows();
}

/// Puts `form` in the open form's place. The field it replaces is wiped now (a secure field zeroes its buffer as it
/// clears), not when the last handle to it drops (#854).
fn set_key_form(form: Option<(String, Entity<TextField>)>, cx: &mut App) {
    if let Some((_, old)) = key_form(cx) {
        old.update(cx, |f, cx| f.set_text("", cx));
    }
    cx.set_global(KeyForm(form));
}

/// Closes the key form, and the typed key goes with its field: onboarding leaving its provider step (#769).
pub(crate) fn close_key_form(cx: &mut App) {
    if key_form(cx).is_some() {
        set_key_form(None, cx);
        cx.refresh_windows();
    }
}

/// The key typed in the open form for `kind` (tests: whether a half-typed key outlived the form).
#[cfg(test)]
pub(crate) fn typed_key(kind: &str, cx: &App) -> Option<String> {
    key_form(cx).filter(|(k, _)| k == kind).map(|(_, f)| f.read(cx).text().to_string())
}

/// The open form's field for `kind` (the first run draws it; tests: that it is secure, and that it goes when the form
/// closes).
pub(crate) fn key_field(kind: &str, cx: &App) -> Option<Entity<TextField>> {
    key_form(cx).filter(|(k, _)| k == kind).map(|(_, f)| f)
}

/// Scenes: a fake key typed in the open form, to show it drawn as bullets (#846).
pub(crate) fn type_fake_key(cx: &mut App) {
    if let Some((_, f)) = key_form(cx) {
        f.update(cx, |f, cx| f.set_text("sk-test-FAKE", cx));
    }
}

/// Scenes: `<kind>-key` opens that provider with its key form open and a fake key typed, once per scene; the rest of
/// the page reads the kind.
fn stage_key<'a>(open: &'a str, window: &mut Window, cx: &mut App) -> &'a str {
    let Some(kind) = open.strip_suffix("-key") else { return open };
    if cx.default_global::<AddUi>().staged.as_deref() != Some(open) {
        cx.default_global::<AddUi>().staged = Some(open.to_string());
        open_key_field(kind, window, cx);
        type_fake_key(cx);
    }
    kind
}

/// Keys saved through the form, so a reader of which providers hold a key reads again only after one (#769).
#[derive(Default)]
struct KeysSaved(u64);
impl Global for KeysSaved {}

pub(crate) fn keys_saved(cx: &App) -> u64 {
    cx.try_global::<KeysSaved>().map_or(0, |k| k.0)
}

/// Save key (or Return in the field): the open form's key becomes a new key account. Only a kept key closes the form;
/// a refused one leaves it open with the error toasted and the caret back in the field, to fix and try again (rule 5).
/// An empty key is refused here, before the store is asked. A kept key closes the Add provider dialog on its row.
pub(crate) fn save_key(kind: &str, window: &mut Window, cx: &mut App) {
    let Some((k, field)) = key_form(cx).filter(|(k, _)| k == kind) else { return };
    if field.read(cx).text().trim().is_empty() {
        failed("Could not add the key", "Paste the API key first.".into(), cx);
        window.focus(&field.focus_handle(cx), cx);
        return;
    }
    let key = field.read(cx).text().to_string();
    let in_dialog = cx.default_global::<AddDialog>().cli.as_deref() == Some(kind);
    let name = in_dialog.then(|| chosen_label(kind, cx)).flatten().unwrap_or_else(|| "API key".into());
    if wrote(cx, "Could not add the key", move |api| api.accounts_add(&k, &name, NewAccount::ApiKey(key.into())).map(|_| ())) {
        cx.default_global::<KeysSaved>().0 += 1;
        set_key_form(None, cx);
        if cx.default_global::<AddDialog>().cli.as_deref() == Some(kind) {
            overlays::close(window, cx);
            super::navigate(nova_shell::Route::SettingsPage(format!("providers/{kind}").into()), window, cx);
        }
    } else {
        window.focus(&field.focus_handle(cx), cx);
    }
}

/// "Use an API key instead": opens the key form. A quiet link inside a row's Add account here (607b), on
/// onboarding's provider step (#769).
pub(crate) fn api_key_link(kind: &str, cx: &App) -> gpui::Stateful<Div> {
    let (k, sel) = (kind.to_string(), format!("acct-key-link-{kind}"));
    div()
        .id(ElementId::Name(format!("acct-key-link-{kind}").into()))
        .debug_selector(move || sel)
        .cursor_pointer()
        .on_click(move |_, w, cx| open_key_field(&k, w, cx))
        .child(label("Use an API key instead", Role::SECONDARY, cx.theme().text3))
}

/// The key form while it is open for `kind`: the pasted key and Save key, which keeps it as a new key account.
pub(crate) fn api_key_form(kind: &str, cx: &App) -> Option<Div> {
    let (_, field) = key_form(cx).filter(|(k, _)| k == kind)?;
    let t = cx.theme().clone();
    let k4 = kind.to_string();
    let save = Button::primary(ElementId::Name(format!("acct-key-save-{kind}").into()), "Save key").on_click(move |_, w, cx| save_key(&k4, w, cx));
    let (field_sel, save_sel) = (format!("acct-key-field-{kind}"), format!("acct-key-save-{kind}"));
    let boxed = nova_kit::controls::field_well(&t).debug_selector(move || field_sel).flex_1().h(u(FIELD_H)).px(u(FIELD_PAD)).child(field);
    Some(div().flex().items_center().gap(u(sp_5)).child(boxed).child(div().debug_selector(move || save_sel).child(save)))
}

/// Add account through the CLI: a new account with its own home, then the CLI's own sign-in in it.
fn sign_in(kind: String, name: Option<String>, cx: &mut App) {
    let n = real(cx).and_then(|l| l.into_iter().find(|p| p.kind == kind)).map_or(0, |p| p.accounts.len()) + 1;
    let name = name.unwrap_or_else(|| format!("Account {n}"));
    write(cx, "Could not add the account", |api| {
        let a = api.accounts_add(&kind, &name, NewAccount::CliSignIn)?;
        api.accounts_login(&a.id)
    });
}

/// An account row's mark and title in the detail: in line with the detail's field rows.
const ACCT_X: f32 = super::master_detail::DETAIL_PAD;

fn account_row(p: &Prov, a: &AccountRow, window: &mut Window, cx: &App) -> super::ui::Row {
    let t = cx.theme().clone();
    let (_, tip) = state_word(p, a);
    // Only the account being signed in is "Checking"; every other row keeps its own state (both sat at Checking).
    let target = cx.try_global::<ConnectTarget>().and_then(|c| c.0.get(&p.kind).cloned()).flatten();
    let is_target = match target {
        Some(id) => id == a.id,
        None => p.accounts.last().is_some_and(|l| l.id == a.id),
    };
    let checking = is_target
        && matches!(connecting(&p.kind, cx), Some(Connect::Starting | Connect::Browser { .. } | Connect::Code { .. } | Connect::AwaitingCode { .. } | Connect::CodeSent));
    let state = row_state(a, checking);
    let (sel, said) = (format!("acct-state-{}", a.id), format!("acct-state-{}:{state:?}", a.id));
    let one = div().id(ElementId::Name(sel.clone().into())).debug_selector(move || sel).min_w_0().flex_shrink(1.).flex().items_center().child(div().debug_selector(move || said));
    let one = match &state {
        RowState::Plan(_) => one.child(plan_quiet(a, cx)),
        RowState::Checking => one.child(super::ui::busy(&format!("acct-{}", a.id), "Checking", window, cx)),
        RowState::SignIn | RowState::SignInAgain => {
            let (kind, id) = (p.kind.clone(), a.id.clone());
            let words = if state == RowState::SignIn { "Sign in" } else { "Sign in again" };
            let bsel = format!("acct-signin-{}", a.id);
            let b = Button::setting(ElementId::Name(bsel.clone().into()), words, ButtonKind::Secondary).on_click(move |_, _, cx| sign_in_again(kind.clone(), id.clone(), cx));
            one.child(div().debug_selector(move || bsel).child(b))
        }
    };
    let tsel = format!("acct-{}-trail", a.id);
    // T3's default marker sits right after the name (its badge); ours is the crown, on the default alone.
    // `fill`: the plan and email take the room the name leaves, and the email is what cuts (the name had been cut to
    // "Co...").
    let mut r = row(ElementId::Name(format!("acct-{}", a.id).into()), account_name(p, a)).flush().edge().fill().lead(div(), ACCT_X, ACCT_X);
    if a.is_default {
        let csel = format!("acct-crown-{}", a.id);
        let crown = div().id(ElementId::Name(csel.clone().into())).debug_selector(move || csel).ml(u(nova_kit::units::sp_3)).tooltip(Tooltip::text(tip)).child(icon("crown", 16., t.text1));
        r = r.after(crown);
    }
    // The CLI's own sign-in with no account row: nothing to rename or remove here (it is the CLI's).
    r.right(one).right(trail(tsel, (a.id != default_id(&p.kind)).then(|| more_menu(a))))
}

/// An account row's one state, drawn at the right of the row: its plan (or how it is connected) while
/// signed in, a Sign in or Sign in again button when it cannot run, and Checking while a sign-in is under way.
#[derive(Debug, Clone, PartialEq)]
pub enum RowState {
    Plan(String),
    SignIn,
    SignInAgain,
    Checking,
}

/// The row's one state: the core's [`AccountRow::state`] while signed in, else what the person can do about it.
pub fn row_state(a: &AccountRow, checking: bool) -> RowState {
    match a.sign_in {
        _ if checking && a.sign_in != SignIn::SignedIn => RowState::Checking,
        SignIn::SignedIn => RowState::Plan(a.state()),
        SignIn::SignedOut => RowState::SignIn,
        SignIn::Expired => RowState::SignInAgain,
    }
}

/// An account's name: the one it was given; a CLI sign-in adopted as "Default" (or unnamed) reads
/// "<Provider> account", never "Default".
pub fn account_name(p: &Prov, a: &AccountRow) -> String {
    match a.name.trim() {
        n if n.is_empty() || n.eq_ignore_ascii_case("default") => format!("{} account", pname(p)),
        n => n.to_string(),
    }
}

/// The account row's one "..." menu: Set as default (on any other account), Rename, then Remove (607).
fn more_menu(a: &AccountRow) -> gpui::AnyElement {
    use nova_kit::overlays::menu::{self, Lead, Menu, MenuEntry, MenuItem};
    let slot = AnchorSlot::new();
    let (probe, at) = (slot.probe(), slot);
    let sel = format!("acct-menu-{}", a.id);
    let (rename_id, remove_id, menu_id) = (a.id.clone(), a.id.clone(), format!("acct-{}", a.id));
    // T3's "Set as default" lives in the row's menu, so making a default is never hover-only.
    let (is_default, default_to) = (a.is_default, a.id.clone());
    let b = Button::icon_only(ElementId::Name(format!("acct-menu-{}", a.id).into()), "dots").on_click(move |_, window, cx| {
        let Some(anchor) = at.rect(cx) else { return };
        let (rid, xid) = (rename_id.clone(), remove_id.clone());
        let mut entries = Vec::new();
        if !is_default {
            let did = default_to.clone();
            entries.push(MenuEntry::Item(MenuItem::new("default", Lead::Icon("crown"), "Set as default").on_select(move |_, cx| {
                let did = did.clone();
                write(cx, "Could not make it the default", move |api| api.accounts_set_default(&did).map(|_| ()));
            })));
        }
        entries.extend([
            MenuEntry::Item(MenuItem::new("rename", Lead::Icon("pencil"), "Rename").on_select(move |_, cx| open_naming(&rid, cx))),
            MenuEntry::Item(MenuItem::new("remove", Lead::Icon("trash"), "Remove").on_select(move |_, cx| {
                let xid = xid.clone();
                write(cx, "Could not remove the account", move |api| api.accounts_remove(&xid).map(|_| ()));
            })),
        ]);
        let m = cx.new(|_| Menu::new(menu_id.clone(), 160.0, entries));
        let (draw, keys) = (m.clone(), m);
        let o = overlays::Overlay::popover("acct-menu", anchor, overlays::Placement::MENU, move |window, cx| menu::render(&draw, window, cx).into_any_element())
            .on_key(move |ev, window, cx| menu::handle_key(&keys, ev, window, cx));
        overlays::open(o, window, cx);
    });
    div().relative().debug_selector(move || sel).child(b).child(probe).into_any_element()
}


/// The account's plan as quiet text (607: once, no pill), then the email the CLI's status reported.
fn plan_quiet(a: &AccountRow, cx: &App) -> Div {
    let t = cx.theme().clone();
    // The ranks: a known plan ("Max") at 13/600 in text; "Signed in" or "API key" in the state rank.
    let known = a.plan.as_ref().is_some_and(|p| !p.is_empty());
    // Tests read the plan the row shows (the CLI's own status read it back) from this selector.
    let psel = format!("acct-plan-{}:{}", a.id, a.plan.clone().unwrap_or_default());
    let plan = label(a.state(), if known { Role::PLAN } else { Role::CAPTION }, if known { t.text1 } else { t.text2 });
    let mut line = div().debug_selector(move || psel).min_w_0().flex_shrink(1.).flex().items_center().gap(u(nova_kit::units::sp_4)).child(plan.flex_none());
    if let Some(e) = a.identity.clone().filter(|e| !e.is_empty()) {
        let esel = format!("acct-email-{}", a.id);
        line = line.child(div().max_w(u(EMAIL_MAX_W)).min_w_0().flex_shrink(1.).overflow_hidden().debug_selector(move || esel).child(label(e, Role::SECONDARY, t.text3).whitespace_nowrap().text_ellipsis()));
    }
    line
}

/// The widest an account row's email runs before it cuts.
const EMAIL_MAX_W: f32 = 260.;


/// The open "Add provider" card: Name, Base URL and Key fields.
struct AddForm {
    name: Entity<TextField>,
    url: Entity<TextField>,
    key: Entity<TextField>,
}

/// The card, and which scene arg has already staged it (scenes only).
#[derive(Default)]
struct AddUi {
    form: Option<AddForm>,
    staged: Option<String>,
}
impl Global for AddUi {}

type Fields = (Entity<TextField>, Entity<TextField>, Entity<TextField>);

fn add_form(cx: &App) -> Option<Fields> {
    cx.try_global::<AddUi>().and_then(|a| a.form.as_ref().map(|f| (f.name.clone(), f.url.clone(), f.key.clone())))
}

/// Opens the card with a preset's name and base URL (or empty for Custom).
fn open_add_form(preset: Option<&str>, cx: &mut App) {
    let (name, url) = seed(preset);
    let url = cx.new(|cx| TextField::new("https://host/v1", Role::BODY, cx).with_text(url));
    let name = cx.new(|cx| TextField::new("Name", Role::BODY, cx).with_text(name));
    let link = url.clone();
    name.update(cx, |f, _| {
        f.on_change(move |typed, _, cx| {
            if let Some(fill) = url_for_name(typed, link.read(cx).text()) {
                link.update(cx, |f, cx| f.set_text(fill, cx));
            }
        })
    });
    let key = cx.new(|cx| TextField::new("Optional for a local server", Role::BODY, cx).secure());
    name.update(cx, |f, _| f.on_submit(|_, w, cx| go_step(2, w, cx)));
    url.update(cx, |f, _| {
        f.on_submit(|_, w, cx| {
            if let Some(f) = add_form(cx) {
                w.focus(&f.2.focus_handle(cx), cx);
            }
        })
    });
    key.update(cx, |f, _| {
        f.on_submit(|_, w, cx| {
            if let Some(f) = add_form(cx) {
                finish_add(&f, w, cx);
            }
        })
    });
    cx.default_global::<AddUi>().form = Some(AddForm { name, url, key });
    cx.refresh_windows();
}

fn close_add_form(cx: &mut App) {
    cx.default_global::<AddUi>().form = None;
    cx.refresh_windows();
}

/// Scenes: `add-<preset>` opens that preset's steps in the dialog (607f), `add-<preset>-waiting` with its browser
/// sign-in out (607g), `add-custom` the first question.
fn stage_form(what: &str, window: &mut Window, cx: &mut App) {
    let what = match what.strip_suffix("-waiting") {
        Some(w) => {
            set_browsing(&format!("{}{w}", nova_data::seq_accounts::CUSTOM_PREFIX), Some(BrowserSignIn::Waiting { state: "scene".into() }), cx);
            w
        }
        None => what,
    };
    let preset = nova_data::seq_accounts::CUSTOM_PRESETS.iter().find(|p| p.name.to_ascii_lowercase().replace(' ', "") == what).map(|p| p.name);
    pick_tile(AddPick::Card(preset), cx);
    go_step(if preset.is_some() { 2 } else { 1 }, window, cx);
}














/// The last step's Add: adds the provider and, when it took, closes the dialog.
fn finish_add(f: &Fields, window: &mut Window, cx: &mut App) {
    if submit_add(&f.0, &f.1, &f.2, cx) {
        overlays::close(window, cx);
    }
}












/// Adds the provider: `add_custom_provider(name, base_url, key)`, then the card closes and the list shows it.
fn submit_add(name: &Entity<TextField>, url: &Entity<TextField>, key: &Entity<TextField>, cx: &mut App) -> bool {
    let (n, link, k) = (name.read(cx).text().to_string(), url.read(cx).text().to_string(), key.read(cx).text().trim().to_string());
    let Some(api) = nova_data::api(cx) else { return false };
    match api.add_custom_provider(&n, &link, (!k.is_empty()).then_some(k.as_str())) {
        Ok(_) => {
            close_add_form(cx);
            crate::chat::providers_changed(cx);
            true
        }
        Err(e) => {
            failed("Could not add the provider", e, cx);
            false
        }
    }
}

/// The Add-provider card footer's live controls: "Sign in with browser" (a quiet link, not a third button),
/// quiet Cancel and the one primary Add. While the browser is out the waiting line's spinner and Cancel stand
/// alone, so the footer hides (607f/607g).
pub fn footer_controls(browser: bool, signing_in: Option<&BrowserSignIn>) -> Vec<&'static str> {
    if matches!(signing_in, Some(BrowserSignIn::Waiting { .. })) {
        return vec![];
    }
    let mut v = if browser { vec!["Sign in with browser"] } else { vec![] };
    v.extend(["Cancel", "Add"]);
    v
}

/// What a provider's head row says about its accounts: signed in if any account is, else expired if any is, else not
/// signed in (1034).
fn head_sign_in(p: &Prov) -> SignIn {
    let any = |s: SignIn| p.accounts.iter().any(|a| a.sign_in == s);
    if any(SignIn::SignedIn) {
        SignIn::SignedIn
    } else if any(SignIn::Expired) {
        SignIn::Expired
    } else {
        SignIn::SignedOut
    }
}

/// What a provider's row says beside its name, as the reference does: the default account's plan (or how it is
/// connected), and its sign-in: "Signed in" (or "2 accounts" when there are several), "Sign-in expired", "Not signed
/// in", "Not connected" when none — or "Gemini CLI not found" when the program itself is missing (607d).
pub fn summary(p: &Prov) -> (String, String) {
    let Some(a) = p.accounts.iter().find(|a| a.is_default).or(p.accounts.first()) else {
        return (String::new(), if p.cli { "Not connected".into() } else { format!("{} not found", cli_name(&p.kind)) });
    };
    let how = match a.connected_as {
        ConnectedAs::ApiKey => "API key".to_string(),
        ConnectedAs::Proxy => "Proxy".to_string(),
        ConnectedAs::CliSignIn => String::new(),
    };
    let plan = a.plan.clone().filter(|s| !s.is_empty()).unwrap_or(how);
    let status = match head_sign_in(p) {
        SignIn::SignedIn if p.accounts.len() > 1 => format!("{} accounts", p.accounts.len()),
        SignIn::SignedIn => "Signed in".into(),
        SignIn::Expired => "Sign-in expired".into(),
        SignIn::SignedOut => "Not signed in".into(),
    };
    (plan, status)
}

/// The providers most people use: listed first with any provider set up; "Show more" lists the rest.
pub const POPULAR: [&str; 4] = ["claude", "codex", "antigravity", "cursor"];

/// Antigravity is Google's entry, so Gemini CLI is listed nowhere: not in Providers, its add tiles, the
/// model menu (it reads [`connected_kinds`]) or usage.
pub const RETIRED: [&str; 1] = ["gemini"];

pub fn retired(kind: &str) -> bool {
    RETIRED.contains(&kind)
}







/// Scenes: `<kind>/models-custom` stages one custom model and the add form filled in, once (the stage's evidence shot).
fn stage_custom(kind: &str, cx: &mut App) {
    if prefs(cx).form.is_some() || prefs(cx).custom.iter().any(|c| c.kind == kind) {
        return;
    }
    let efforts = ["low", "medium", "high"].map(String::from).to_vec();
    prefs(cx).custom.push(CustomModel { kind: kind.into(), id: "opus-research".into(), name: "Opus Research".into(), efforts });
    open_custom_form(kind, cx);
    if let Some((_, fields)) = prefs(cx).form.clone() {
        for (f, text) in fields.iter().zip(["opus-nightly", "Opus Nightly", "low, high, max"]) {
            f.update(cx, |f, cx| f.set_text(text, cx));
        }
    }
}

/// The Add provider dialog (T3 Code's `AddProviderInstanceDialog`, MIT, in the Pilots flow's 1-2-3
/// cadence): Provider, Name and Connect. Step 0 picks a tile (`pick`); Continue takes the quick path (the CLI's own
/// sign-in, a preset's key), More options walks Name (the label) and Connect (sign-in method, key, program path or
/// base URL), and Connect does it. A provider may have any number of instances (accounts): each add is one more.
#[derive(Clone, Default, PartialEq)]
enum SetupTest {
    #[default]
    NotRun,
    Running,
    Passed,
    Failed(String),
}

#[derive(Default)]
struct AddDialog {
    /// The CLI picked, whose Connect signs in (its own login or, chosen instead, `by_key`, an API key).
    cli: Option<String>,
    by_key: bool,
    /// 0 Provider, 1 Name, 2 Connect.
    step: usize,
    pick: Option<AddPick>,
    /// This add came through the picker: Connect is T3's simple setup (sign-in state, default model, one test run),
    /// not the manual multi-account form.
    setup: bool,
    /// The model the setup test runs and the saved account takes. `None`: the probe's first.
    model: Option<String>,
    test: SetupTest,
    /// Show more: every provider, not the first [`ADD_FEATURED`].
    more: bool,
    /// The Name step's label and Connect's program path for a CLI (a custom provider's label is its form's name).
    label: Option<Entity<TextField>>,
    program: Option<Entity<TextField>>,
    /// Connect started the CLI's own login: step 2 shows its line until it is done.
    connecting: bool,
}
impl Global for AddDialog {}

/// The stepper's steps (T3's `ADD_PROVIDER_WIZARD_STEPS`).
pub const ADD_STEPS: [&str; 3] = ["Provider", "Name", "Connect"];
/// Tiles shown before Show more.
const ADD_FEATURED: usize = 8;

/// The CLIs whose Connect offers an API key beside their own login.
fn key_option(kind: &str) -> bool {
    matches!(kind, "claude" | "codex")
}

/// A tile: an agent CLI, a preset endpoint, or Custom (any OpenAI-compatible endpoint).
#[derive(Clone, PartialEq)]
enum AddPick {
    Cli(String),
    Card(Option<&'static str>),
}

/// The add wizard's check of the one CLI the person picked. No row or timer touches another provider.
enum PickProbe {
    Checking,
    Row(seq_providers::status::ProviderStatus),
}

#[derive(Default)]
struct PickChecks(HashMap<String, PickProbe>);
impl Global for PickChecks {}

/// Starts the one-provider probe for the tile picked. `again` is the Retry after the person installed it.
fn probe_pick(kind: &str, cx: &mut App, again: bool) {
    let Some(api) = nova_data::api(cx) else {
        return;
    };
    if !again
        && matches!(
            cx.try_global::<PickChecks>().and_then(|p| p.0.get(kind)),
            Some(PickProbe::Checking)
        )
    {
        return;
    }
    let kind0 = kind.to_string();
    let kind1 = kind.to_string();
    cx.default_global::<PickChecks>()
        .0
        .insert(kind.to_string(), PickProbe::Checking);
    cx.refresh_windows();
    let task = cx
        .background_executor()
        .spawn(async move { api.provider_status_check_one(&kind0) });
    cx.spawn(async move |cx| {
        let row = task.await;
        cx.update(|cx| {
            cx.default_global::<PickChecks>()
                .0
                .insert(kind1, PickProbe::Row(row));
            cx.refresh_windows();
        });
    })
    .detach();
}

fn probe_row<'a>(kind: &str, cx: &'a App) -> Option<&'a seq_providers::status::ProviderStatus> {
    match cx.try_global::<PickChecks>().and_then(|p| p.0.get(kind)) {
        Some(PickProbe::Row(row)) => Some(row),
        _ => None,
    }
}

fn probe_checking(kind: &str, cx: &App) -> bool {
    matches!(
        cx.try_global::<PickChecks>().and_then(|p| p.0.get(kind)),
        Some(PickProbe::Checking)
    )
}

/// Opens Add provider at step 0. However it closes, a half-typed key goes with its field (#854). No floating Close
/// pill (607e/607v): the head carries the x; Escape and the scrim still close it.
fn open_add_dialog(window: &mut Window, cx: &mut App) {
    cx.set_global(PickChecks::default());
    add_step(None, cx);
    open_dialog_overlay(window, cx);
}

/// Opens Add provider directly on `pick` from the empty Providers page: presets jump to Connect, Custom to Name,
/// and CLIs start probing immediately on Provider so install commands or Continue appear with zero extra clicks.
fn open_add_for_pick(pick: AddPick, window: &mut Window, cx: &mut App) {
    cx.set_global(PickChecks::default());
    add_step(None, cx);
    pick_tile(pick.clone(), cx);
    open_dialog_overlay(window, cx);
    match pick {
        AddPick::Card(Some(_)) => go_step(2, window, cx),
        AddPick::Card(None) => go_step(1, window, cx),
        AddPick::Cli(_) => {}
    }
}

fn open_dialog_overlay(window: &mut Window, cx: &mut App) {
    cx.set_global(AfterSave(None));
    let o = crate::pages::modal::overlay_plain(super::master_detail::DIALOG_W, false, |window, cx| add_dialog(window, cx).into_any_element()).on_close(|_, cx| {
        let unreachable = dialog_sign_in(cx).filter(|k| awaiting_code(k, cx) && !accounts(cx).iter().any(|p| &p.kind == k && added(p)));
        if let Some(k) = unreachable.filter(|_| cx.try_global::<AfterSave>().is_none_or(|a| a.0.is_none())) {
            shell::cancel_sign_in(&k);
        }
        add_step(None, cx);
        close_add_form(cx);
        cx.set_global(AfterSave(None));
    });
    // Over the Settings sheet, not in its place: closing the dialog returns to the same page.
    overlays::open_over(o, window, cx);
}

/// Add account on a provider's detail: the dialog straight at that CLI's Connect, a new instance beside the others.
fn open_add_for(kind: &str, window: &mut Window, cx: &mut App) {
    add_step(Some(kind.to_string()), cx);
    open_dialog_overlay(window, cx);
}

/// Puts the dialog on `cli`'s Connect with the CLI's own login chosen (`None`: step 0, nothing picked); the key field
/// goes.
fn add_step(cli: Option<String>, cx: &mut App) {
    close_key_form(cx);
    let pick = cli.clone().map(AddPick::Cli);
    let step = if cli.is_some() { 2 } else { 0 };
    let (label, program) = match &cli {
        Some(k) => (Some(label_field(k, cx)), Some(program_field(k, cx))),
        None => (None, None),
    };
    cx.set_global(AddDialog {
        cli,
        by_key: false,
        step,
        pick,
        setup: false,
        model: None,
        test: SetupTest::NotRun,
        more: false,
        label,
        program,
        connecting: false,
    });
    cx.refresh_windows();
}

/// The Name step's label for CLI `kind`, prefilled with what its list row would say (T3 derives the next instance's name).
fn label_field(kind: &str, cx: &mut App) -> Entity<TextField> {
    let n = accounts(cx).into_iter().find(|p| p.kind == kind).map_or(0, |p| p.accounts.len());
    let name = if n == 0 { cli_name(kind).to_string() } else { format!("{} {}", cli_name(kind), n + 1) };
    cx.new(|cx| TextField::new("Shown in the provider list", Role::BODY, cx).with_text(name))
}

/// Connect's program path for CLI `kind`: the one chosen before, else empty (found automatically).
fn program_field(kind: &str, cx: &mut App) -> Entity<TextField> {
    let chosen = nova_data::api(cx).and_then(|api| api.provider_program(kind.to_string()).ok().flatten()).unwrap_or_default();
    cx.new(|cx| TextField::new("Automatic", Role::BODY, cx).with_text(chosen))
}

/// Step 0's click: that tile is picked (the dialog stays on step 0, as T3's does).
fn pick_tile(to: AddPick, cx: &mut App) {
    close_key_form(cx);
    close_add_form(cx);
    let cli = match &to {
        AddPick::Cli(k) => Some(k.clone()),
        AddPick::Card(_) => None,
    };
    let (label, program) = match &cli {
        Some(k) => (Some(label_field(k, cx)), Some(program_field(k, cx))),
        None => (None, None),
    };
    let more = cx.default_global::<AddDialog>().more;
    cx.set_global(AddDialog {
        cli,
        by_key: false,
        step: 0,
        pick: Some(to.clone()),
        setup: true,
        model: None,
        test: SetupTest::NotRun,
        more,
        label,
        program,
        connecting: false,
    });
    if let AddPick::Cli(k) = &to {
        probe_pick(k, cx, false);
    }
    cx.refresh_windows();
}

/// Moves to `step`, opening the custom form a preset or Custom fills, and puts the cursor in the step's first field.
fn go_step(step: usize, window: &mut Window, cx: &mut App) {
    let pick = cx.default_global::<AddDialog>().pick.clone();
    if let Some(AddPick::Card(preset)) = &pick {
        if add_form(cx).is_none() {
            open_add_form(*preset, cx);
        }
    }
    if step < 2 {
        close_key_form(cx);
        cx.default_global::<AddDialog>().by_key = false;
        cx.default_global::<AddDialog>().connecting = false;
    }
    cx.default_global::<AddDialog>().step = step;
    let field = match (&pick, step) {
        (Some(AddPick::Card(_)), 1) => add_form(cx).map(|f| f.0),
        (Some(AddPick::Card(Some(_))), 2) => add_form(cx).map(|f| f.2),
        (Some(AddPick::Card(None)), 2) => add_form(cx).map(|f| f.1),
        (Some(AddPick::Cli(_)), 1) => cx.default_global::<AddDialog>().label.clone(),
        _ => None,
    };
    if let Some(f) = field {
        window.focus(&f.focus_handle(cx), cx);
    }
    cx.refresh_windows();
}

/// Continue with X (step 0's primary): a CLI's own sign-in at once (no plan credentials are stored), a preset's key,
/// or Custom's Name.
fn continue_with(window: &mut Window, cx: &mut App) {
    match cx.default_global::<AddDialog>().pick.clone() {
        Some(AddPick::Cli(_)) => go_step(2, window, cx),
        Some(AddPick::Card(Some(_))) => go_step(2, window, cx),
        Some(AddPick::Card(None)) => go_step(1, window, cx),
        None => {}
    }
}

/// Whether CLI `kind` is on this computer (the scenes: the sample's).
fn installed(kind: &str, cx: &mut App) -> bool {
    if let Some(row) = probe_row(kind, cx) {
        return row.result.installed;
    }
    if nova_data::api(cx).is_none() {
        return sample().iter().any(|p| p.kind == kind && p.cli);
    }
    clis::clis(cx).is_some_and(|e| e.read(cx).list.iter().any(|c| c.kind == kind && c.installed()))
}

/// Puts CLI `kind` on this computer: the installer resolved here, else the vendor's install page.
fn install_cli(kind: &str, cx: &mut App) {
    match clis::clis(cx).and_then(|e| e.read(cx).list.iter().find(|c| c.kind == kind && c.install.is_some()).cloned()) {
        Some(c) => clis::install_and_check(c, cx),
        None => {
            if let Some(url) = clis::install_page(kind) {
                cx.open_url(url);
            }
        }
    }
}

/// Connect (the last step's primary): the key saved as a new account, the CLI's own sign-in on a new account named by
/// the label, or the custom provider added. A program path typed is saved first, checked by seq-shell.
fn add_instance(window: &mut Window, cx: &mut App) {
    let d = cx.default_global::<AddDialog>();
    let (pick, by_key, program) = (d.pick.clone(), d.by_key, d.program.clone());
    match pick {
        Some(AddPick::Cli(k)) => {
            let path = program.map(|f| f.read(cx).text().trim().to_string()).unwrap_or_default();
            if let (false, Some(api)) = (path.is_empty(), nova_data::api(cx)) {
                if let Err(e) = api.provider_program_set(k.clone(), Some(path)) {
                    return failed("Could not use that program", e, cx);
                }
            }
            if by_key {
                save_key(&k, window, cx)
            } else if shell::login_args(&k).is_some() {
                connect_in_dialog(&k, cx)
            } else {
                sign_in_cli(&k, window, cx)
            }
        }
        Some(AddPick::Card(_)) => {
            if let Some(f) = add_form(cx) {
                finish_add(&f, window, cx);
            }
        }
        None => {}
    }
}

/// The CLI's own login with its progress in the dialog: a provider with no account yet has no detail to show it on.
fn connect_in_dialog(kind: &str, cx: &mut App) {
    let name = chosen_label(kind, cx);
    let pending = &mut cx.default_global::<PendingNames>().0;
    match name {
        Some(name) => pending.insert(kind.to_string(), name),
        None => pending.remove(kind),
    };
    cx.default_global::<AddDialog>().connecting = true;
    connect(kind.to_string(), cx);
}

/// The kind whose sign-in the open dialog is showing.
fn dialog_sign_in(cx: &App) -> Option<String> {
    cx.try_global::<AddDialog>().filter(|d| d.connecting).and_then(|d| d.cli.clone().or(match &d.pick {
        Some(AddPick::Cli(k)) => Some(k.clone()),
        _ => None,
    }))
}

/// Closes the dialog on its saved or connected provider and opens it (or does what the opener asked instead).
fn finish_add_cli(kind: &str, window: &mut Window, cx: &mut App) {
    let after = cx.try_global::<AfterSave>().and_then(|a| a.0.clone());
    overlays::close(window, cx);
    clis::refresh_one(kind, cx);
    if let Some(f) = after {
        return f(kind, cx);
    }
    super::navigate(nova_shell::Route::SettingsPage(format!("providers/{kind}").into()), window, cx);
}

/// The label typed at the Name step when it differs from the one offered: the name the new account takes.
fn chosen_label(kind: &str, cx: &mut App) -> Option<String> {
    let field = cx.default_global::<AddDialog>().label.clone()?;
    let typed = field.read(cx).text().trim().to_string();
    let offered = label_field(kind, cx).read(cx).text().to_string();
    (!typed.is_empty() && typed != offered).then_some(typed)
}

/// Connect's choice: the CLI's own login, or the API key with its masked field focused for the paste. Escape in the
/// field closes the dialog, as it does for every modal, and the dialog's close wipes the typed key.
fn choose_key(kind: &str, by_key: bool, window: &mut Window, cx: &mut App) {
    cx.default_global::<AddDialog>().by_key = by_key;
    if by_key {
        open_key_field(kind, window, cx);
        if let Some((_, f)) = key_form(cx) {
            f.update(cx, |f, _| f.on_cancel(overlays::close));
        }
    } else {
        close_key_form(cx);
    }
    cx.refresh_windows();
}

fn add_dialog(window: &mut Window, cx: &mut App) -> Div {
    let d = cx.default_global::<AddDialog>();
    let step = d.step.min(2);
    let stepper = super::master_detail::stepper("provider-add", &ADD_STEPS, step, window, cx);
    let (body, foot) = match step {
        0 => provider_step(window, cx),
        1 => identity_step(window, cx),
        _ => config_step(window, cx),
    };
    // The root's size, not the viewport's: a shot draws a small scene in a full window.
    let tallest = u(overlays::root_size().1 - nova_kit::units::sp_8);
    super::master_detail::dialog("provider-add-dialog", "Add provider", Some(step_question(step, cx).into()), "provider-add-dialog-close", stepper, body, foot, cx).max_h(tallest)
}

/// The one question each step asks, as the Pilots flow does (`steps.rs`): the dialog's line under its title.
fn step_question(step: usize, cx: &App) -> String {
    let pick = cx.try_global::<AddDialog>().and_then(|d| d.pick.clone());
    match (step, pick) {
        (0, _) => "Which agent or endpoint should Nova use?".into(),
        (1, _) => "What should the list call it?".into(),
        (_, Some(AddPick::Cli(k))) => format!("Connect {} on this computer.", cli_name(&k)),
        (_, Some(AddPick::Card(Some(n)))) => format!("Point Nova at {n}."),
        _ => "Point Nova at your endpoint.".into(),
    }
}

/// The tiles step 0 offers, in order: the agent CLIs (most used first), the preset endpoints, then Custom.
fn add_tiles(cx: &mut App) -> Vec<(AddPick, String, String)> {
    let kinds: Vec<(String, String)> = match clis::clis(cx) {
        Some(e) if !e.read(cx).list.is_empty() => e
            .read(cx)
            .list
            .iter()
            .map(|c| (c.kind.clone(), c.name.to_string()))
            .collect(),
        _ => clis::known()
            .into_iter()
            .map(|c| (c.kind, c.name.to_string()))
            .collect(),
    };
    let mut kinds: Vec<(String, String)> = kinds.into_iter().filter(|(k, _)| !retired(k)).collect();
    nova_data::sequence_core::sort::by_key(&mut kinds, |(k, _)| POPULAR.iter().position(|p| p == k).unwrap_or(POPULAR.len()));
    let mut out: Vec<(AddPick, String, String)> = kinds.into_iter().map(|(k, name)| (AddPick::Cli(k.clone()), harness(&k).to_string(), name)).collect();
    let at = out.len().min(ADD_FEATURED - nova_data::seq_accounts::CUSTOM_PRESETS.len().min(2));
    for (i, p) in nova_data::seq_accounts::CUSTOM_PRESETS.iter().enumerate() {
        out.insert((at + i).min(out.len()), (AddPick::Card(Some(p.name)), p.name.to_string(), p.name.to_string()));
    }
    out.push((AddPick::Card(None), String::new(), "Custom endpoint".into()));
    out
}

/// A tile's selector: `add-cli-<kind>`, `add-preset-<name>`, `add-custom`.
fn tile_id(p: &AddPick) -> String {
    match p {
        AddPick::Cli(k) => format!("add-cli-{k}"),
        AddPick::Card(Some(n)) => format!("add-preset-{n}"),
        AddPick::Card(None) => "add-custom".into(),
    }
}

/// Step 0: the provider grid, Show more, a note for the one picked; Cancel, More options, Continue with X.
fn provider_step(window: &mut Window, cx: &mut App) -> (Div, Div) {
    let t = cx.theme().clone();
    let (picked, more) = { let d = cx.default_global::<AddDialog>(); (d.pick.clone(), d.more) };
    let all = add_tiles(cx);
    let hidden = all.len().saturating_sub(ADD_FEATURED);
    let mut tiles = Vec::new();
    for (i, (p, logo, name)) in all.into_iter().enumerate() {
        let on = picked.as_ref() == Some(&p);
        if i >= ADD_FEATURED && !more && !on {
            continue;
        }
        let lead = if logo.is_empty() { icon("plus", 14., t.text2).into_any_element() } else { brand(&logo, 18., cx) };
        let to = p.clone();
        tiles.push(super::master_detail::tile(tile_id(&p), lead, name, on, move |_, cx| pick_tile(to.clone(), cx), window, cx));
    }
    let pad = super::master_detail::DETAIL_PAD;
    let mut body = div().flex().flex_col().gap(u(nova_kit::units::sp_6)).child(super::master_detail::grid(tiles));
    if hidden > 0 {
        let (sel, words) = if more { ("add-less".to_string(), "Show fewer".to_string()) } else { (format!("add-more:{hidden}"), "Show more".to_string()) };
        let b = Button::new("add-more", ButtonKind::Text).label(words).icon(if more { "chevron-up" } else { "chevron-down" }).on_click(move |_, _, cx| {
            cx.default_global::<AddDialog>().more = !more;
            cx.refresh_windows();
        });
        body = body.child(div().px(u(pad)).flex().items_center().child(div().debug_selector(move || sel).child(b)));
    }
    if let Some(note) = picked.as_ref().map(|p| pick_note(p, cx)) {
        let nsel = format!("add-note:{note}");
        body = body.child(div().px(u(pad)).debug_selector(move || nsel).child(label(
            note,
            Role::SECONDARY,
            t.text3,
        )));
    }
    if let Some(AddPick::Cli(k)) = &picked {
        if probe_row(k, cx).is_some_and(|r| !r.result.installed) {
            if let Some(command) = clis::install_command(k) {
                let copy = command.clone();
                let b = Button::setting(
                    ElementId::Name("add-copy-install-button".into()),
                    "Copy",
                    ButtonKind::Secondary,
                )
                .icon("copy")
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()));
                    nova_kit::overlays::toast(
                        nova_kit::overlays::Toast::info("Install command copied"),
                        cx,
                    );
                });
                let k_retry = k.clone();
                let checking = probe_checking(k, cx);
                let retry_words = if checking { "Checking" } else { "Retry" };
                let retry = Button::setting(
                    ElementId::Name("add-retry-check".into()),
                    retry_words,
                    ButtonKind::Secondary,
                );
                let retry = if checking {
                    retry.disabled()
                } else {
                    retry.on_click(move |_, _, cx| probe_pick(&k_retry, cx, true))
                };
                let command_line = command.clone();
                body = body.child(
                    div()
                        .px(u(pad))
                        .flex()
                        .items_center()
                        .gap(u(sp_5))
                        .debug_selector(move || format!("add-install-command:{command_line}"))
                        .child(mono(command.clone(), 12., t.text1))
                        .child(div().flex_1())
                        .child(div().debug_selector(|| "add-copy-install".into()).child(b))
                        .child(
                            div()
                                .debug_selector(move || format!("add-retry-check:{retry_words}"))
                                .child(retry),
                        ),
                );
            }
        }
    }
    let mut acts = vec![foot_button(
        "add-cancel",
        "Cancel",
        ButtonKind::Quiet,
        |w, cx| overlays::close(w, cx),
    )];
    if let Some(p) = &picked {
        acts.push(foot_button(
            "add-manual",
            "More options",
            ButtonKind::Quiet,
            |w, cx| {
                // Manual means the full sign-in method and program form, not the one-click setup.
                cx.default_global::<AddDialog>().setup = false;
                go_step(1, w, cx);
            },
        ));
        // The pick's own check has not answered yet: its primary holds its place, disabled, instead of the footer showing
        // one control and then swapping to another (Devin showed "Configure manually" and then loaded the "Configure
        // Devin" button).
        let waiting = matches!(p, AddPick::Cli(k) if nova_data::api(cx).is_some() && probe_row(k, cx).is_none());
        let ready = match p {
            AddPick::Cli(k) => !waiting && installed(k, cx),
            AddPick::Card(_) => true,
        };
        let words = match p {
            AddPick::Cli(k) => format!("Continue with {}", plan_owner(k)),
            AddPick::Card(Some(n)) => format!("Continue with {n}"),
            AddPick::Card(None) => "Continue".into(),
        };
        if waiting {
            acts.push(foot_primary("add-continue-checking", words, false, |_, _| {}));
        } else if ready {
            acts.push(foot_primary("add-continue", words, true, continue_with));
        }
    }
    (body, super::master_detail::dialog_foot(acts, cx))
}

/// The line under the grid for the tile picked: what its quick path does.
fn pick_note(p: &AddPick, cx: &mut App) -> String {
    match p {
        AddPick::Cli(k) if probe_checking(k, cx) => format!("Checking {}.", cli_name(k)),
        AddPick::Cli(k) if probe_row(k, cx).is_some_and(|r| !r.result.installed) => format!(
            "{} is not installed. Run its install command, then Retry.",
            cli_name(k)
        ),
        AddPick::Cli(k) if probe_row(k, cx).is_some() => {
            format!("{} is installed and runnable.", cli_name(k))
        }
        AddPick::Cli(k) if !installed(k, cx) => {
            format!("{} is not on this computer yet.", cli_name(k))
        }
        AddPick::Cli(k) => format!("{} is installed and runnable.", cli_name(k)),
        AddPick::Card(Some(n)) => match preset_line(n) {
            "" => format!("{n} with your API key."),
            s => format!("{s}. Add its key, or sign in with the browser where it offers one."),
        },
        AddPick::Card(None) => "Any OpenAI-compatible endpoint: a name, a base URL and its key.".into(),
    }
}

/// A preset's plain words (607e): never the raw URL.
fn preset_line(name: &str) -> &'static str {
    match name {
        "OpenRouter" => "Many models, one key",
        "Ollama" | "LM Studio" => "Local, running",
        _ => "",
    }
}

/// Step 1: the label the list shows (T3's Identity; Sequence keeps no instance id or accent colour, so neither is
/// drawn). Back, Next.
fn identity_step(window: &mut Window, cx: &mut App) -> (Div, Div) {
    let _ = window;
    let field = match cx.default_global::<AddDialog>().pick.clone() {
        Some(AddPick::Card(_)) => add_form(cx).map(|f| f.0),
        _ => cx.default_global::<AddDialog>().label.clone(),
    };
    let control = field.map(|f| div().debug_selector(|| "add-label-field".into()).child(super::master_detail::field_box(f, cx)).into_any_element());
    let body = div().children(picked_head(cx)).child(super::master_detail::field_row("add-label", "Name", None, control, true, cx));
    let acts = vec![foot_button("add-back", "Back", ButtonKind::Quiet, |w, cx| go_step(0, w, cx)), foot_primary("add-next", "Next", true, |w, cx| go_step(2, w, cx))];
    (body, super::master_detail::dialog_foot(acts, cx))
}

/// The picked provider leading Name and Connect: its logo 24, then 12, then its name (BRAND, Provider row). A pick
/// without a logo of its own draws none.
fn picked_head(cx: &mut App) -> Option<Div> {
    let (mark, name) = match cx.default_global::<AddDialog>().pick.clone()? {
        AddPick::Cli(k) => (harness(&k).to_string(), cli_name(harness(&k))),
        AddPick::Card(Some(n)) => (n.to_string(), n),
        AddPick::Card(None) => return None,
    };
    let sel = format!("add-picked-logo:{}", nova_kit::logos::key(&mark)?);
    let t = cx.theme().clone();
    let logo = div().debug_selector(move || sel).flex_none().size(u(24.)).child(brand(&mark, 24., cx));
    Some(div()
        .px(u(super::master_detail::DETAIL_PAD))
        .flex()
        .items_center()
        .gap(u(nova_kit::units::sp_6))
        .child(logo)
        .child(div().debug_selector(|| "add-picked-name".into()).child(label(name, Role::NAME, t.text1))))
}

/// The picked CLI as a visible sign-in runs it: its own default home (T3's setup), never another provider's scan.
fn setup_cli(kind: &str, cx: &mut App) -> Option<clis::Cli> {
    let api = nova_data::api(cx)?;
    let live = api.live.get()?;
    let d = live.detected().into_iter().find(|d| d.kind == kind)?;
    Some(clis::Cli {
        kind: d.kind,
        name: d.name.into(),
        path: Some(d.path),
        version: None,
        sign_in: clis::SignIn::Unknown,
        account: None,
        // The environment its check uses: the home is named, never inherited from whatever started the app.
        env: clis::env_for(live, kind).0,
        cwd: Some(live.home.clone()),
        install: None,
    })
}

/// Interactive code-paste sign-in state (Antigravity's `agy acp --login`), shared by Add provider and onboarding chat.
enum CodeLoginState {
    Starting,
    Waiting {
        url: String,
        handle: shell::CodeLoginHandle,
        field: Entity<TextField>,
        submitting: bool,
        error: Option<String>,
    },
    Failed(String),
}

#[derive(Default)]
struct CodeLogins(HashMap<String, CodeLoginState>);
impl Global for CodeLogins {}

/// A Connect on `kind` whose steps are still to come (the first run reads the accounts afresh until it ends).
pub(crate) fn connect_running(kind: &str, cx: &App) -> bool {
    connecting(kind, cx).is_some_and(|c| !c.done())
}

pub(crate) fn code_login_active(kind: &str, cx: &App) -> bool {
    cx.try_global::<CodeLogins>()
        .and_then(|m| m.0.get(kind))
        .is_some_and(|s| !matches!(s, CodeLoginState::Failed(_)))
}

pub(crate) fn start_code_login(kind: &str, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    if code_login_active(kind, cx) {
        return;
    }
    let (handle, rx) = match api.provider_code_login(kind) {
        Ok(pair) => pair,
        Err(reason) => {
            cx.default_global::<CodeLogins>().0.insert(kind.to_string(), CodeLoginState::Failed(reason));
            cx.refresh_windows();
            return;
        }
    };
    cx.default_global::<CodeLogins>().0.insert(kind.to_string(), CodeLoginState::Starting);
    cx.refresh_windows();
    let k = kind.to_string();
    cx.spawn(async move |cx| {
        while let Ok(ev) = rx.recv().await {
            let k2 = k.clone();
            let h2 = handle.clone();
            let _ = cx.update(|cx| {
                match ev {
                    shell::CodeLoginEvent::Starting => {
                        cx.default_global::<CodeLogins>().0.insert(k2, CodeLoginState::Starting);
                    }
                    shell::CodeLoginEvent::Url(url) => {
                        if shell::has_browser() {
                            cx.open_url(&url);
                        }
                        let field = cx.new(|cx| TextField::new("Paste authorization code or callback URL", Role::BODY, cx));
                        // The first run's chat box takes the code; this panel's field serves Add provider.
                        let (kind, sent, open) = (k2.clone(), h2.clone(), url.clone());
                        crate::pages::foundations::first_run::ask_for_code(&k2, Some(open), move |code, cx| {
                            sent.submit(code)?;
                            if let Some(CodeLoginState::Waiting { submitting, error, .. }) = cx.default_global::<CodeLogins>().0.get_mut(&kind) {
                                *submitting = true;
                                *error = None;
                            }
                            Ok(())
                        }, cx);
                        cx.default_global::<CodeLogins>().0.insert(
                            k2,
                            CodeLoginState::Waiting { url, handle: h2, field, submitting: false, error: None },
                        );
                    }
                    shell::CodeLoginEvent::Done => {
                        crate::pages::foundations::first_run::done_with_code(&k2, cx);
                        cx.default_global::<CodeLogins>().0.remove(&k2);
                        probe_pick(&k2, cx, true);
                    }
                    shell::CodeLoginEvent::Failed(reason) => {
                        crate::pages::foundations::first_run::done_with_code(&k2, cx);
                        cx.default_global::<CodeLogins>().0.insert(k2, CodeLoginState::Failed(reason));
                    }
                }
                cx.refresh_windows();
            });
        }
    })
    .detach();
}

/// Inline code-paste panel for Antigravity sign-in: opens Google sign-in and submits the pasted code right in place.
pub(crate) fn code_login_panel(kind: &str, cx: &App) -> Option<Div> {
    let state = cx.try_global::<CodeLogins>()?.0.get(kind)?;
    let t = cx.theme().clone();
    let k_str = kind.to_string();
    match state {
        CodeLoginState::Starting => Some(
            div()
                .debug_selector(move || format!("code-login-starting-{k_str}"))
                .flex()
                .items_center()
                .gap(u(sp_4))
                .child(label("Opening Google sign-in...", Role::SECONDARY, t.text2)),
        ),
        CodeLoginState::Failed(why) => {
            let msg = why.clone();
            Some(
                div()
                    .debug_selector(move || format!("code-login-failed-{k_str}"))
                    .child(label(msg, Role::SECONDARY, t.bad_text)),
            )
        }
        CodeLoginState::Waiting { url, handle, field, submitting, error } => {
            let open_url = url.clone();
            let k_open = kind.to_string();
            let open_btn = Button::setting(ElementId::Name(format!("code-login-open-{k_open}").into()), "Open Google sign-in", ButtonKind::Secondary)
                .on_click(move |_, _, cx| cx.open_url(&open_url));
            let h_sub = handle.clone();
            let f_sub = field.clone();
            let k_sub = kind.to_string();
            let submit = Button::setting(
                ElementId::Name(format!("code-login-submit-{k_sub}").into()),
                if *submitting { "Signing in" } else { "Submit code" },
                ButtonKind::Primary,
            );
            let submit = if *submitting {
                submit.disabled()
            } else {
                submit.on_click(move |_, _, cx| {
                    let pasted = f_sub.read(cx).text().to_string();
                    match h_sub.submit(&pasted) {
                        Ok(()) => {
                            if let Some(CodeLoginState::Waiting { submitting, error, .. }) = cx.default_global::<CodeLogins>().0.get_mut(&k_sub) {
                                *submitting = true;
                                *error = None;
                            }
                        }
                        Err(why) => {
                            if let Some(CodeLoginState::Waiting { error, .. }) = cx.default_global::<CodeLogins>().0.get_mut(&k_sub) {
                                *error = Some(why);
                            }
                        }
                    }
                    cx.refresh_windows();
                })
            };
            let h_cancel = handle.clone();
            let k_cancel = kind.to_string();
            let cancel = Button::setting(ElementId::Name(format!("code-login-cancel-{k_cancel}").into()), "Cancel", ButtonKind::Text)
                .on_click(move |_, _, cx| {
                    h_cancel.cancel();
                    crate::pages::foundations::first_run::done_with_code(&k_cancel, cx);
                    cx.default_global::<CodeLogins>().0.remove(&k_cancel);
                    cx.refresh_windows();
                });
            let boxed = nova_kit::controls::field_well(&t).flex_1().min_w_0().h(u(FIELD_H)).px(u(FIELD_PAD)).child(field.clone());
            let k_sel = kind.to_string();
            Some(
                div()
                    .debug_selector(move || format!("code-login-panel-{k_sel}"))
                    .flex()
                    .flex_col()
                    .gap(u(sp_4))
                    .child(div().flex().items_center().gap(u(sp_4)).child(open_btn).child(cancel))
                    .child(div().flex().items_center().gap(u(sp_4)).child(boxed).child(submit))
                    .children(error.as_ref().map(|e| label(e.clone(), Role::SECONDARY, t.bad_text))),
            )
        }
    }
}

/// Human-readable sign-in status for a probed provider: shows plan and email together (using `" | "`, never middle dot).
pub(crate) fn auth_summary(row: &seq_providers::status::ProviderStatus) -> String {
    use seq_providers::probe::AuthStatus;
    if !row.result.installed {
        return "Not installed".into();
    }
    match row.result.auth.status {
        AuthStatus::Authenticated => match (row.result.auth.label.as_deref(), row.result.auth.email.as_deref()) {
            (Some(plan), Some(email)) => format!("{plan} | {email}"),
            (Some(plan), None) => plan.to_string(),
            (None, Some(email)) => email.to_string(),
            (None, None) => "Signed in".into(),
        },
        AuthStatus::Unauthenticated => "Signed out".into(),
        AuthStatus::Unknown => row.result.message.clone().unwrap_or_else(|| "Sign-in unknown".into()),
    }
}

pub(crate) fn probe_pick_inline(kind: &str, cx: &mut App, again: bool) {
    probe_pick(kind, cx, again);
}

pub(crate) fn probe_row_inline<'a>(kind: &str, cx: &'a App) -> Option<&'a seq_providers::status::ProviderStatus> {
    probe_row(kind, cx)
}

pub(crate) fn probe_checking_inline(kind: &str, cx: &App) -> bool {
    probe_checking(kind, cx)
}

pub(crate) fn setup_sign_in_inline(kind: &str, cx: &mut App) {
    setup_sign_in(kind, cx);
}

/// Saves a probed, signed-in provider as a default-home account if no account exists for it yet.
pub(crate) fn save_probed_default(kind: &str, cx: &mut App) -> bool {
    let Some(api) = nova_data::api(cx) else { return false };
    let already = api.accounts_list().ok().is_some_and(|list| list.iter().any(|p| p.provider == kind && !p.accounts.is_empty()));
    if already {
        return true;
    }
    let model = probe_row(kind, cx)
        .and_then(|r| r.result.models.first().map(|m| m.id.clone()))
        .unwrap_or_else(|| "default".into());
    let ok = api.accounts_use_default(kind, cli_name(kind), &model).is_ok();
    if ok {
        clis::refresh_one(kind, cx);
        crate::chat::providers_changed(cx);
    }
    ok
}

/// The setup sign-in is the picked CLI's own login in its own default home. When it closes, only this provider is
/// probed again. Antigravity uses its interactive code-paste login (`agy acp --login`) right inline.
fn setup_sign_in(kind: &str, cx: &mut App) {
    if shell::code_login_args(kind).is_some() {
        start_code_login(kind, cx);
        return;
    }
    let Some(cli) = setup_cli(kind, cx) else {
        return failed("Could not sign in", format!("{} was not found on this computer.", cli_name(kind)), cx);
    };
    let Some(e) = clis::clis(cx) else { return };
    if e.read(cx).signing.iter().any(|k| k == kind) {
        return;
    }
    let kind0 = kind.to_string();
    let kind1 = kind.to_string();
    e.update(cx, |c, _| c.signing.push(kind.to_string()));
    cx.refresh_windows();
    let task = cx
        .background_executor()
        .spawn(async move { clis::sign_in(&cli) });
    cx.spawn(async move |cx| {
        let done = task.await;
        cx.update(|cx| {
            if let Some(e) = clis::clis(cx) {
                e.update(cx, |c, _| c.signing.retain(|k| k != &kind0));
            }
            if let Err(why) = done {
                failed("Could not sign in", why, cx);
            }
            probe_pick(&kind1, cx, true);
        });
    })
    .detach();
}

/// The model the setup test runs: the one picked in Connect, else the first model the provider's free probe listed.
fn setup_model(kind: &str, cx: &mut App) -> String {
    if let Some(m) = cx.default_global::<AddDialog>().model.clone() {
        return m;
    }
    probe_row(kind, cx)
        .and_then(|r| r.result.models.first().map(|m| m.id.clone()))
        .unwrap_or_else(|| "default".into())
}

/// One real test run of the picked provider and model. It is the only run setup makes, and it waits for Save.
fn run_setup_test(kind: &str, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else {
        return;
    };
    if cx.default_global::<AddDialog>().test == SetupTest::Running {
        return;
    }
    let model = setup_model(kind, cx);
    let kind0 = kind.to_string();
    cx.default_global::<AddDialog>().test = SetupTest::Running;
    cx.refresh_windows();
    let task = cx.background_executor().spawn(async move {
        api.provider_test_run_kind(&kind0, Some(&model))
            .map_err(|e| e.to_string())
    });
    cx.spawn(async move |cx| {
        let got = task.await;
        cx.update(|cx| {
            cx.default_global::<AddDialog>().test = match got {
                Ok(()) => SetupTest::Passed,
                Err(e) => SetupTest::Failed(e),
            };
            cx.refresh_windows();
        });
    })
    .detach();
}

/// Save the provider once it is signed in and a model is chosen (the test run is optional): the picked CLI's signed-in
/// default home becomes its account.
fn save_setup(kind: String, window: &mut Window, cx: &mut App) {
    let field = cx.default_global::<AddDialog>().label.clone();
    let label = field
        .as_ref()
        .map(|f| f.read(cx).text().trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| cli_name(&kind).to_string());
    let model = setup_model(&kind, cx);
    let k = kind.clone();
    if wrote(cx, "Could not save the provider", move |api| {
        api.accounts_use_default(&k, &label, &model).map(|_| ())
    }) {
        finish_add_cli(&kind, window, cx);
    }
}

/// Step 2: a CLI's sign-in method (its own login, or an API key), the key, its program path; a custom provider's base
/// URL and key (and the browser sign-in an endpoint offers). Back, Connect.
fn config_step(window: &mut Window, cx: &mut App) -> (Div, Div) {
    let md = super::master_detail::field_row;
    let pick = cx.default_global::<AddDialog>().pick.clone();
    let t = cx.theme().clone();
    let mut body = div().flex().flex_col().children(picked_head(cx));
    let mut ready = true;
    let mut setup_save: Option<(String, bool)> = None;
    let login = dialog_sign_in(cx).and_then(|k| connecting(&k, cx).map(|c| (k, c)));
    match &pick {
        Some(AddPick::Cli(_)) if login.is_some() => {
            if let Some((kind, c)) = &login {
                body = body.child(div().px(u(super::master_detail::DETAIL_PAD)).py(u(nova_kit::units::sp_4)).child(connect_line(kind, c, cx)));
            }
        }
        Some(AddPick::Cli(kind)) => {
            if cx.default_global::<AddDialog>().setup {
                if probe_row(kind, cx).is_none() && !probe_checking(kind, cx) {
                    probe_pick(kind, cx, false);
                }
                let row = probe_row(kind, cx).cloned();
                use seq_providers::probe::AuthStatus;
                let installed_probe = row.as_ref().is_some_and(|r| r.result.installed);
                let auth_status = row.as_ref().map(|r| r.result.auth.status.clone());
                let models: Vec<String> = row
                    .as_ref()
                    .map(|r| r.result.models.iter().map(|m| m.id.clone()).collect())
                    .unwrap_or_default();
                let state = match row.as_ref() {
                    None => "Checking".to_string(),
                    Some(r) => auth_summary(r),
                };
                let signing = clis::clis(cx).is_some_and(|e| e.read(cx).signing.iter().any(|k| k == kind))
                    || code_login_active(kind, cx);
                let signed_out = auth_status == Some(AuthStatus::Unauthenticated);
                let can_sign_in = installed_probe && row.is_some();
                let sign_words = if signing {
                    "Signing in"
                } else if auth_status == Some(AuthStatus::Authenticated) {
                    "Sign in again"
                } else {
                    "Sign in"
                };
                let k_sign = kind.clone();
                let sign = Button::setting(
                    ElementId::Name("add-setup-signin".into()),
                    sign_words,
                    if auth_status == Some(AuthStatus::Authenticated) { ButtonKind::Text } else { ButtonKind::Secondary },
                );
                let sign = if signing {
                    sign.disabled()
                } else {
                    sign.on_click(move |_, _, cx| setup_sign_in(&k_sign, cx))
                };
                let control = can_sign_in.then(|| {
                    div()
                        .debug_selector(move || format!("add-setup-signin:{sign_words}"))
                        .child(sign)
                        .into_any_element()
                });
                body = body.child(md(
                    "add-signin-state",
                    "Sign-in",
                    Some(state.into()),
                    control,
                    false,
                    cx,
                ));
                if let Some(panel) = code_login_panel(kind, cx) {
                    body = body.child(div().px(u(super::master_detail::DETAIL_PAD)).pb(u(LINE_UNDER)).child(panel));
                }

                let models = if models.is_empty() {
                    vec!["default".to_string()]
                } else {
                    models
                };
                let chosen = setup_model(kind, cx);
                let names: Vec<SharedString> = models
                    .iter()
                    .map(|m| SharedString::from(m.clone()))
                    .collect();
                let pick_model = super::ui::choice_of("add-setup-model", chosen.clone(), names)
                    .width(super::master_detail::CONTROL_W)
                    .on_pick(move |name, _, cx| {
                        cx.default_global::<AddDialog>().model = Some(name.to_string());
                        cx.default_global::<AddDialog>().test = SetupTest::NotRun;
                        cx.refresh_windows();
                    });
                let msel = format!("add-setup-model:{chosen}");
                body = body.child(md(
                    "add-default-model",
                    "Default model",
                    None,
                    Some(
                        div()
                            .debug_selector(move || msel)
                            .child(pick_model)
                            .into_any_element(),
                    ),
                    false,
                    cx,
                ));

                let test = cx.default_global::<AddDialog>().test.clone();
                let can_test = installed_probe && !signed_out;
                let (words, enabled) = match &test {
                    SetupTest::Running => ("Running".to_string(), false),
                    SetupTest::Passed => ("Test again".to_string(), true),
                    SetupTest::Failed(_) => ("Run test again".to_string(), can_test),
                    SetupTest::NotRun => ("Run test".to_string(), can_test),
                };
                let k_test = kind.clone();
                let run = Button::setting(
                    ElementId::Name("add-run-test".into()),
                    words.clone(),
                    ButtonKind::Secondary,
                );
                let run = if enabled {
                    run.on_click(move |_, _, cx| run_setup_test(&k_test, cx))
                } else {
                    run.disabled()
                };
                let tsel = format!("add-run-test:{words}");
                body = body.child(md(
                    "add-test-run",
                    "Test run",
                    None,
                    Some(
                        div()
                            .debug_selector(move || tsel)
                            .child(run)
                            .into_any_element(),
                    ),
                    false,
                    cx,
                ));
                match &test {
                    SetupTest::Passed => {
                        body = body.child(
                            div()
                                .px(u(super::master_detail::DETAIL_PAD))
                                .debug_selector(|| "add-test-passed".into())
                                .child(label("Test run passed.", Role::SECONDARY, t.ok)),
                        );
                    }
                    SetupTest::Failed(why) => {
                        let fsel = format!("add-test-failed:{why}");
                        let words = format!("Test run failed: {why}");
                        body = body.child(
                            div()
                                .px(u(super::master_detail::DETAIL_PAD))
                                .debug_selector(move || fsel)
                                .child(label(words, Role::SECONDARY, t.bad_text)),
                        );
                    }
                    _ => {}
                }
                // Save waits for a signed-in provider and a model, never for the test run.
                setup_save = Some((kind.clone(), installed_probe && auth_status == Some(AuthStatus::Authenticated)));
                ready = false;
            } else {
                let by_key = cx.default_global::<AddDialog>().by_key && key_option(kind);
                let mut options = div()
                    .w(u(SIGN_IN_W))
                    .flex()
                    .flex_col()
                    .gap(u(nova_kit::units::sp_2))
                    .child(sign_in_option(kind, false, !by_key, window, cx));
                if key_option(kind) {
                    options = options.child(sign_in_option(kind, true, by_key, window, cx));
                }
                // Each option says what it bills ("Your plan", "Billed per use"), so the row needs no line of its own.
                body = body.child(md(
                    "add-method",
                    "Sign-in method",
                    None,
                    Some(options.into_any_element()),
                    false,
                    cx,
                ));
                if let Some((_, f)) = key_form(cx).filter(|(k, _)| by_key && k == kind) {
                    let field = div()
                        .debug_selector(|| "add-key-field".into())
                        .child(super::master_detail::field_box(f, cx))
                        .into_any_element();
                    body = body.child(md("add-key", "API key", None, Some(field), false, cx));
                }
                if let Some(f) = cx.default_global::<AddDialog>().program.clone() {
                    let field = div()
                        .debug_selector(|| "add-program-field".into())
                        .child(super::master_detail::field_box(f, cx))
                        .into_any_element();
                    body = body.child(md(
                        "add-program",
                        PROGRAM_TITLE,
                        Some("Leave empty to find it automatically.".into()),
                        Some(field),
                        true,
                        cx,
                    ));
                }
            }
        }
        Some(AddPick::Card(_)) => {
            if let Some((_, url, key)) = add_form(cx) {
                let named = add_form(cx).map(|f| f.0.read(cx).text().trim().to_string()).unwrap_or_default();
                let kind = nova_data::seq_accounts::Provider::custom(&named, "").id().to_string();
                let boxed = |sel: &'static str, f: Entity<TextField>, cx: &App| div().debug_selector(move || sel.into()).child(super::master_detail::field_box(f, cx)).into_any_element();
                // Minimal friction: the placeholders say what each field takes.
                body = body.child(md("add-url", "Base URL", None, Some(boxed("add-url-field", url, cx)), false, cx));
                body = body.child(md("add-key", "API key", None, Some(boxed("add-key-field", key, cx)), true, cx));
                let b = browsing(&kind, cx);
                let shown = footer_controls(nova_data::seq_shell::oauth::supported(&kind), b.as_ref());
                if shown.contains(&"Sign in with browser") {
                    let k = kind.clone();
                    let oauth = Button::new("provider-add-oauth", ButtonKind::Text).label("Sign in with browser").on_click(move |_, _, cx| sign_in_with_browser(k.clone(), cx));
                    body = body.child(div().px(u(super::master_detail::DETAIL_PAD)).debug_selector(|| "provider-add-oauth".into()).child(oauth));
                }
                if let Some(b) = &b {
                    body = body.child(div().px(u(super::master_detail::DETAIL_PAD)).child(browser_line(&kind, b, window, cx)));
                }
                ready = shown.contains(&"Add");
            }
        }
        None => {}
    }
    let one_click = matches!(pick, Some(AddPick::Cli(_))) && cx.default_global::<AddDialog>().setup;
    let back_to = if one_click || matches!(pick, Some(AddPick::Card(Some(_)))) { 0 } else { 1 };
    let mut acts = vec![foot_button(
        "add-back",
        "Back",
        ButtonKind::Quiet,
        move |w, cx| go_step(back_to, w, cx),
    )];
    if let Some((kind, c)) = login {
        match c {
            Connect::Connected { .. } => {
                let adopted = &mut cx.default_global::<Adopted>().0;
                if let Some(i) = adopted.iter().position(|k| *k == kind) {
                    adopted.remove(i);
                    let k = kind.clone();
                    window.defer(cx, move |w, cx| finish_add_cli(&k, w, cx));
                }
                acts.push(foot_primary("add-go", "Done", true, move |w, cx| finish_add_cli(&kind, w, cx)))
            }
            Connect::Already { .. } => {}
            Connect::Failed { .. } => acts.push(foot_primary("add-go", "Connect", true, add_instance)),
            _ => acts.push(foot_primary("add-go", "Connect", false, |_, _| {})),
        }
    } else if let Some((kind, passed)) = setup_save {
        acts.push(foot_primary("add-go", "Save", passed, move |w, cx| {
            save_setup(kind.clone(), w, cx)
        }));
    } else if ready {
        let words = if matches!(pick, Some(AddPick::Cli(_))) { "Connect" } else { "Add" };
        acts.push(foot_primary("add-go", words, true, add_instance));
    }
    (body, super::master_detail::dialog_foot(acts, cx))
}

/// The sign-in options' column: wider than a field's, so the marks never cut "Claude Code login".
const SIGN_IN_W: f32 = super::master_detail::CONTROL_W + 64.;

/// A Connect option, its selector saying whether it is chosen (`add-signin-cli:on`).
fn sign_in_option(kind: &str, by_key: bool, on: bool, window: &mut Window, cx: &mut App) -> Div {
    let (id, text, hint) = if by_key { ("add-signin-key", "API key".to_string(), "Billed per use") } else { ("add-signin-cli", format!("{} login", cli_name(kind)), "Your plan") };
    let sel = format!("{id}:{}", if on { "on" } else { "off" });
    let k = kind.to_string();
    let (lead_sel, mark) = if by_key {
        ("add-signin-key-icon", icon("key", 16., cx.theme().text2).into_any_element())
    } else {
        ("add-signin-cli-logo", brand(harness(kind), 16., cx))
    };
    let lead = div().debug_selector(move || lead_sel.into()).flex_none().size(u(16.)).child(mark).into_any_element();
    let row = card::option_row_lead(id, card::Pick::Radio, on, Some(lead), text, Some(hint.into()), window, cx).on_click(move |_, w, cx| choose_key(&k, by_key, w, cx));
    div().debug_selector(move || sel).child(row)
}

/// The plan a CLI's own sign-in spends: Anthropic's is Claude, OpenAI's ChatGPT.
fn plan_owner(kind: &str) -> &'static str {
    match kind {
        "claude" => "Claude",
        "codex" => "ChatGPT",
        "gemini" => "Google",
        "grok" => "Grok",
        "cursor" => "Cursor",
        "opencode" => "OpenCode",
        "devin" => "Devin",
        k => provider_name(k),
    }
}

/// The CLI's own sign-in on a new account (Continue, or Connect with its login chosen); the dialog closes and the
/// provider's detail shows the login's line. A label typed at the Name step names the account once it is connected.
fn sign_in_cli(kind: &str, window: &mut Window, cx: &mut App) {
    let name = chosen_label(kind, cx);
    overlays::close(window, cx);
    if shell::login_args(kind).is_some() {
        if let Some(name) = name {
            cx.default_global::<PendingNames>().0.insert(kind.to_string(), name);
        }
        connect(kind.to_string(), cx);
    } else {
        sign_in(kind.to_string(), name, cx);
    }
    super::navigate(nova_shell::Route::SettingsPage(format!("providers/{kind}").into()), window, cx);
}

/// Labels typed at the Name step, by CLI, waiting for its sign-in to make the account they name.
#[derive(Default)]
struct PendingNames(HashMap<String, String>);
impl Global for PendingNames {}

/// Scenes: `add-menu` opens the dialog at step 0, `add-pick-<kind>` with that CLI's tile picked,
/// `add-identity-<kind>` on its Name, `add-signin-<kind>` on its Connect, `add-signin-<kind>-apikey` with the key
/// chosen and a fake key typed; `add-<preset>` a preset's Connect, `add-custom` Custom's Name.
fn stage_dialog(open: &str, window: &mut Window, cx: &mut App) {
    open_add_dialog(window, cx);
    if let Some(kind) = open.strip_prefix("add-pick-") {
        return pick_tile(AddPick::Cli(kind.to_string()), cx);
    }
    if let Some(kind) = open.strip_prefix("add-identity-") {
        pick_tile(AddPick::Cli(kind.to_string()), cx);
        return go_step(1, window, cx);
    }
    if let Some(what) = open.strip_prefix("add-").filter(|w| *w != "menu" && !w.starts_with("signin-")) {
        stage_form(what, window, cx);
        return;
    }
    let Some(rest) = open.strip_prefix("add-signin-") else { return };
    let (kind, key) = rest.strip_suffix("-apikey").map_or((rest, false), |k| (k, true));
    add_step(Some(kind.to_string()), cx);
    if key {
        choose_key(kind, true, window, cx);
        type_fake_key(cx);
    }
}

/// The "+" beside the Providers heading (T3's "Providers +"): opens Add provider.
fn add_provider_button(open: &str, window: &mut Window, cx: &mut App) -> gpui::AnyElement {
    if open.starts_with("add-") && cx.default_global::<AddUi>().staged.as_deref() != Some(open) {
        cx.default_global::<AddUi>().staged = Some(open.to_string());
        let open = open.to_string();
        window.defer(cx, move |window, cx| stage_dialog(&open, window, cx));
    }
    let b = Button::icon_only("provider-add", "plus").on_click(|_, window, cx| open_add_dialog(window, cx));
    div().id("provider-add-tip").tooltip(Tooltip::text("Add provider")).debug_selector(|| "provider-add".into()).child(b).into_any_element()
}

/// The providers the list shows (T3 Code's master–detail): every one set up (an account, or a custom
/// one) or with its CLI on this computer, the set-up ones first. The rest wait in Add provider's grid.
pub fn listed(list: Vec<Prov>) -> Vec<Prov> {
    list.into_iter().filter(added).collect()
}

/// Whether the person added provider `p`: an account or a custom endpoint.
fn added(p: &Prov) -> bool {
    !p.accounts.is_empty() || p.custom.is_some()
}

/// The CLIs found on this computer that the person has not added: offered with an Add, never switched on for them.
pub fn available(list: &[Prov]) -> Vec<String> {
    list.iter().filter(|p| p.cli && !added(p)).map(|p| p.kind.clone()).collect()
}

/// Adds a CLI found on this computer through its own Connect: its status command is asked again, and a CLI already
/// signed in (Claude Code's keychain included) becomes an account on its own home; a signed-out one logs in.
fn add_detected(kind: &str, window: &mut Window, cx: &mut App) {
    sign_in_cli(kind, window, cx);
}

/// An ACP agent's `initialize` handshake, as a found row reads it: a CLI that is not an ACP agent has none.
#[derive(Clone, Debug, PartialEq)]
pub enum Acp {
    NotAcp,
    Pending,
    Ready,
    Failed(String),
}

/// What a found CLI's row says (T3 Code's provider snapshot): an ACP agent that has not answered its handshake, or
/// failed it; signed out with the command that fixes it; else how it is signed in (plan, API key, Bedrock) when its
/// check could tell. And whether that needs the person.
pub fn available_words(cli: Option<&clis::Cli>, auth: Option<&str>, acp: &Acp) -> (String, bool) {
    match acp {
        Acp::Pending => return ("Checking it answers over ACP\u{2026}".into(), false),
        Acp::Failed(why) => return (format!("Did not answer ACP initialize: {why}"), true),
        Acp::NotAcp | Acp::Ready => {}
    }
    match cli {
        Some(c) if c.sign_in == clis::SignIn::SignedOut => match c.fix() {
            Some(fix) => (format!("Signed out{}run `{fix}`", nova_kit::typeface::SEP), true),
            None => ("Signed out".into(), true),
        },
        _ => match auth.or(cli.and_then(|c| c.account.as_deref())) {
            Some(a) => (format!("Found here{}{a}", nova_kit::typeface::SEP), false),
            None => ("Found here".into(), false),
        },
    }
}

/// How CLI `kind` is signed in, from the last check.
fn auth_for(kind: &str, cx: &mut App) -> Option<String> {
    clis::clis(cx).and_then(|e| e.read(cx).auths.iter().find(|(k, _)| k == kind).map(|(_, a)| a.clone()))
}

/// A found CLI's row under "Available to add": its logo, name, version and sign-in, and Add (Sign in when signed out).
fn available_item(kind: &str, last: bool, window: &mut Window, cx: &mut App) -> gpui::Stateful<Div> {
    let (cli, _) = cli_of(kind, cx);
    let version = cli.as_ref().and_then(|c| c.version.clone()).map(|v| SharedString::from(format!("v{v}")));
    let acp = match (seq_providers::acp_args(kind).is_some(), super::acp_auth::handshake(kind, cx)) {
        (false, _) => Acp::NotAcp,
        // The sample has no back end to run the handshake, so it shows the agent as answered.
        (true, None) if nova_data::api(cx).is_none() => Acp::Ready,
        (true, None) => Acp::Pending,
        (true, Some(Ok(_))) => Acp::Ready,
        (true, Some(Err(e))) => Acp::Failed(e),
    };
    let (status, warn) = available_words(cli.as_ref(), auth_for(kind, cx).as_deref(), &acp);
    let k = kind.to_string();
    // Not ready until an ACP agent answered: no Add while it is checked or after it failed.
    let ready = matches!(acp, Acp::NotAcp | Acp::Ready);
    let word = if !ready { "Add" } else if warn { "Sign in" } else { "Add" };
    let add = Button::new(ElementId::Name(format!("available-{kind}-add").into()), ButtonKind::Secondary).label(word).on_click(move |_, w, cx| add_detected(&k, w, cx));
    let add = if ready { add } else { add.disabled() };
    let sel = format!("available-{kind}-add:{word}:{status}");
    let right = div().debug_selector(move || sel).child(add).into_any_element();
    let it = super::master_detail::Item {
        id: format!("available-{kind}"),
        lead: brand(harness(kind), nova_kit::controls::LEAD_ICON, cx),
        name: provider_name(kind).into(),
        version,
        status: Some(status.into()),
        warn,
        right: Some(right),
        selected: false,
    };
    super::master_detail::item(it, |_, _| {}, last, window, cx)
}

/// The CLI behind provider `kind` as the last check saw it (the scenes: the sample's agents) and its latest release.
fn cli_of(kind: &str, cx: &mut App) -> (Option<clis::Cli>, Option<String>) {
    let (list, latest) = match clis::clis(cx) {
        Some(e) => {
            let c = e.read(cx);
            (c.list.clone(), c.latest.clone())
        }
        None => super::developer::sample_agents(),
    };
    let latest = latest.into_iter().find(|(k, _)| k == kind).map(|(_, v)| v);
    (list.into_iter().find(|c| c.kind == kind), latest)
}

/// What a provider's list row and its detail's Status say, and whether it needs the person (T3's red "Unavailable").
pub fn status_words(p: &Prov, cli: Option<&clis::Cli>) -> (String, bool) {
    if let Some(c) = &p.custom {
        return (if c.state == "Key" { "Connected with an API key".into() } else { c.state.to_string() }, false);
    }
    if !p.accounts.is_empty() && !p.cli {
        return (format!("{} not found", cli_name(&p.kind)), true);
    }
    if p.accounts.is_empty() {
        return match cli.map(|c| c.sign_in) {
            Some(clis::SignIn::SignedIn) => ("Signed in".into(), false),
            Some(clis::SignIn::SignedOut) => ("Not signed in".into(), true),
            _ => ("Installed".into(), false),
        };
    }
    let (plan, status) = summary(p);
    match head_sign_in(p) {
        SignIn::SignedIn if plan.is_empty() => (status, false),
        SignIn::SignedIn => (format!("{status}{}{plan}", nova_kit::typeface::SEP), false),
        _ => (status, true),
    }
}

/// One provider in the list: logo, name, its CLI's version, its status, and its switch. A click selects it.
fn list_item(p: &Prov, selected: bool, last: bool, window: &mut Window, cx: &mut App) -> Div {
    let (cli, _) = cli_of(&p.kind, cx);
    let (status, warn) = status_words(p, cli.as_ref());
    let version = cli.as_ref().filter(|_| p.custom.is_none()).and_then(|c| c.version.clone()).map(|v| SharedString::from(format!("v{}", short_version(&v))));
    let kind = p.kind.clone();
    // "says:" names the plan the row shows (tests: a row never says an email in its place).
    let (plan, _) = summary(p);
    let said = format!("provider-{kind}-says:{plan}");
    let it = super::master_detail::Item { id: format!("provider-{kind}"), lead: brand(&logo_of(p), nova_kit::controls::LEAD_ICON, cx), name: pname(p).into(), version, status: Some(status.into()), warn, right: Some(on_switch(&p.kind, cx)), selected };
    let go = move |w: &mut Window, cx: &mut App| super::navigate(nova_shell::Route::SettingsPage(format!("providers/{kind}").into()), w, cx);
    div().debug_selector(move || said).child(super::master_detail::item(it, go, last, window, cx))
}

/// A version as the list draws it: cut at its first hyphen or plus, `2026.07.23-e383d2b` reads
/// `2026.07.23`; the detail's head keeps the whole string.
pub fn short_version(v: &str) -> &str {
    v.split(['-', '+']).next().unwrap_or(v)
}

/// Settings > Providers' heading: "Providers +" on the left; Update all, a header's small grey pill (tokens
/// `button.rule`: no bare text link), on the right when a CLI is behind.
fn providers_head(open: &str, list: &[Prov], window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let add = add_provider_button(open, window, cx);
    let behind: Vec<String> = list
        .iter()
        .filter(|p| {
            let (cli, latest) = cli_of(&p.kind, cx);
            cli.is_some_and(|c| clis::provider_line(&c, latest.as_deref()).update)
        })
        .map(|p| p.kind.clone())
        .collect();
    let mut right = div().flex().items_center().gap(u(nova_kit::units::sp_8));
    if !behind.is_empty() {
        let n = behind.len();
        let b = Button::setting("providers-update-all", "Update all", ButtonKind::Quiet).on_click(move |_, _, cx| {
            for k in &behind {
                super::developer::start_update(k.clone(), cx);
            }
        });
        right = right.child(div().debug_selector(move || format!("providers-update-all:{n}")).child(b));
    }
    div()
        .debug_selector(|| "providers-head".into())
        .h(u(super::ui::SECTION_HEAD_H_CONTROLS))
        .mb(u(super::ui::SECTION_HEAD_GAP))
        .flex()
        .items_center()
        .justify_between()
        .child(div().flex().items_center().gap(u(nova_kit::units::sp_2)).child(label("Providers", Role::SECTION_HEAD, t.text1)).child(add))
        .child(right)
}

/// The provider picked in the list, its detail on the right: master–detail (T3's), never a row that expands.
/// When nothing is set up yet, skip the empty 2-column split and show the provider tiles directly.
fn providers_split(open: &str, all: Vec<Prov>, window: &mut Window, cx: &mut App) -> Div {
    let list = listed(all);
    if list.is_empty() {
        return providers_empty(window, cx);
    }
    let kind = open.split(['/', '@']).next().unwrap_or_default();
    let at = list.iter().position(|p| p.kind == kind).unwrap_or(0);
    let mut items = div().flex().flex_col();
    let n = list.len();
    for (i, p) in list.iter().enumerate() {
        items = items.child(list_item(p, i == at, i + 1 == n, window, cx));
    }
    let items = items.child(super::master_detail::add_item(
        "providers-add-item",
        "Add provider",
        open_add_dialog,
        window,
        cx,
    ));
    let key = list.get(at).map(|p| p.kind.clone()).unwrap_or_default();
    let detail = detail(&list[at], window, cx);
    let detail = super::master_detail::detail_in("providers-card", &key, detail, window, cx);
    super::master_detail::measured_split("providers-card", super::column_w(), items, detail, cx)
}

/// Empty Providers state: a single clear setup card with direct provider tiles instead of an empty split pane.
fn providers_empty(window: &mut Window, cx: &mut App) -> Div {
    let t = cx.theme().clone();
    let more_state = window.use_keyed_state("providers-empty-more", cx, |_, _| false);
    let more = *more_state.read(cx);
    let all = add_tiles(cx);
    let hidden = all.len().saturating_sub(ADD_FEATURED);
    let mut tiles = Vec::new();
    for (i, (p, logo, name)) in all.into_iter().enumerate() {
        if i >= ADD_FEATURED && !more {
            continue;
        }
        let lead = if logo.is_empty() {
            icon("plus", 14., t.text2).into_any_element()
        } else {
            brand(&logo, 18., cx)
        };
        let to = p.clone();
        tiles.push(super::master_detail::tile(
            format!("empty-{}", tile_id(&p)),
            lead,
            name,
            false,
            move |w, cx| open_add_for_pick(to.clone(), w, cx),
            window,
            cx,
        ));
    }
    let pad = super::master_detail::DETAIL_PAD;
    let head = nova_kit::controls::card::title_detail(label("Connect a provider", Role::SECTION_HEAD, t.text1), Some(label("Pick a provider to set it up.", Role::SECONDARY, t.text3))).px(u(pad));
    let mut inner = div()
        .debug_selector(|| "providers-empty".into())
        .w_full()
        .flex()
        .flex_col()
        .py(u(pad))
        .gap(u(nova_kit::units::sp_6))
        .child(head)
        .child(super::master_detail::grid(tiles));
    if hidden > 0 {
        let state = more_state.clone();
        let (sel, words) = if more {
            ("providers-empty-less".to_string(), "Show fewer".to_string())
        } else {
            (format!("providers-empty-more:{hidden}"), "Show more".to_string())
        };
        let b = Button::new("providers-empty-more", ButtonKind::Text)
            .label(words)
            .icon(if more { "chevron-up" } else { "chevron-down" })
            .on_click(move |_, _, cx| {
                state.update(cx, |m, _| *m = !*m);
                cx.refresh_windows();
            });
        inner = inner.child(div().px(u(pad)).flex().items_center().child(div().debug_selector(move || sel).child(b)));
    }
    nova_kit::controls::card(cx).debug_selector(|| "providers-card".into()).w_full().child(inner)
}

/// The selected provider's detail (T3's `ProviderInstanceCard` opened): its head with the version and update, Status,
/// its accounts (each an instance, any number), Runtime (the program it runs) and its Models.
fn detail(p: &Prov, window: &mut Window, cx: &mut App) -> Div {
    use super::master_detail as md;
    let kind = p.kind.clone();
    let (cli, latest) = cli_of(&kind, cx);
    let mut right = div().flex().items_center().gap(u(nova_kit::units::sp_4));
    if let Some(v) = cli.as_ref().filter(|_| p.custom.is_none()).and_then(|c| c.version.clone()) {
        let vsel = format!("provider-{kind}-version:v{v}");
        right = right.child(md::version(format!("v{v}"), cx).debug_selector(move || vsel));
    }
    if let Some(line) = cli
        .as_ref()
        .map(|c| clis::provider_line(c, latest.as_deref()))
        .filter(|l| l.update)
    {
        right = right.child(update_button(
            &kind,
            super::developer::update_words(&line),
            window,
            cx,
        ));
    }
    if p.custom.is_none() {
        let checking =
            clis::clis(cx).is_some_and(|e| e.read(cx).checking_one.iter().any(|k| k == &kind));
        let k_check = kind.clone();
        let b = Button::setting(
            ElementId::Name(format!("provider-{kind}-check").into()),
            if checking { "Checking" } else { "Check again" },
            ButtonKind::Secondary,
        );
        let b = if checking {
            b.disabled()
        } else {
            b.on_click(move |_, _, cx| super::clis::refresh_one(&k_check, cx))
        };
        let sel = format!(
            "provider-{kind}-check:{}",
            if checking { "Checking" } else { "Check again" }
        );
        // While it runs, the working mark and "Checking" stand in the button's place (a loading
        // animation while it shows Checking).
        right = if checking {
            right.child(div().debug_selector(move || sel).child(super::ui::busy(&format!("provider-{kind}-check"), "Checking", window, cx)))
        } else {
            right.child(div().debug_selector(move || sel).child(b))
        };
    }
    let mut d = div()
        .debug_selector(move || format!("provider-detail-{}", p.kind))
        .flex()
        .flex_col()
        .pb(u(md::DETAIL_PAD))
        .child(md::detail_head(
            "provider-detail",
            brand(&logo_of(p), 20., cx),
            pname(p),
            Some(right.into_any_element()),
            cx,
        ));
    let (status, _) = status_words(p, cli.as_ref());
    let fix = status_fix(p, cli.as_ref(), cx);
    d = d.child(md::field_row(format!("provider-{kind}-status-row"), "Status", Some(status.into()), fix, false, cx));
    if let Some(c) = &p.custom {
        d = d.child(md::field_row(format!("provider-{kind}-url-row"), "Base URL", Some(c.base_url.clone().into()), None, false, cx));
        let ids: Vec<String> = p.accounts.iter().map(|a| a.id.clone()).collect();
        let remove = Button::setting(ElementId::Name(format!("provider-remove-{kind}").into()), "Remove", ButtonKind::Destructive).on_click(move |_, _, cx| {
            let ids = ids.clone();
            write(cx, "Could not remove the provider", move |api| ids.iter().try_for_each(|id| api.accounts_remove(id).map(|_| ())));
        });
        let rsel = format!("provider-remove-{kind}");
        return d.child(md::field_row(format!("provider-{kind}-remove-row"), "Remove provider", Some("Its key leaves the keychain.".into()), Some(div().debug_selector(move || rsel).child(remove).into_any_element()), true, cx));
    }
    // Accounts: each one an instance with its own sign-in or key; the default runs new chats.
    let k = kind.clone();
    let add = Button::new(ElementId::Name(format!("acct-add-{kind}").into()), ButtonKind::Text).icon("plus").label("Add account").on_click(move |_, w, cx| open_add_for(&k, w, cx));
    let asel = format!("acct-add-{kind}");
    d = d.child(md::heading("provider-detail", "Accounts", Some(div().debug_selector(move || asel).child(add).into_any_element()), cx));
    for a in &p.accounts {
        let named = naming(cx).filter(|(id, _)| *id == a.id);
        // Spacing pass (BRAND 6, one left edge per column): an account's row and its hairline keep the field rows'
        // inset instead of running to the pane's edges.
        let asel = format!("acct-{}-inset", a.id);
        d = d.child(div().debug_selector(move || asel).mx(u(md::DETAIL_PAD)).child(account_row(p, a, window, cx)));
        if let Some((id, field)) = named {
            d = d.child(name_line(id, field, cx));
        }
    }
    d = d.child(sign_in_lines(&kind, window, cx));
    // Runtime: the program its turns run through.
    d = d.child(md::heading("provider-detail", "Runtime", None, cx)).children(program_row(&kind, cx)).child(args_row(&kind, cx)).children(env_section(&kind, cx));
    // Tools: what its runs get, server by server, with what each last said.
    d = d.children(tools_section(&kind, &pname(p), cx));
    // Models: the default, the Shown Select (the one place a model is hidden), then the list: star and order on hover
    // or right-click.
    d = d.child(md::heading("provider-detail", "Models", None, cx)).children(default_model_row(&kind, cx)).children(shown_models_row(&kind, window, cx));
    models_fold(d, &kind, window, cx)
}

/// One small grey "Update" (the agents page's control) while a newer version exists; pressed, its word
/// shimmers "Updating" until the new version is read and the button leaves (`provider-<kind>-update:<Update|Updating>`).
fn update_button(kind: &str, tip: String, window: &mut Window, cx: &mut App) -> gpui::AnyElement {
    let t = cx.theme().clone();
    let running = super::developer::update_run(kind, cx) == Some(super::developer::UpdateRun::Updating);
    let sel = format!("provider-{kind}-update:{}", if running { "Updating" } else { "Update" });
    let d = div().id(ElementId::Name(format!("provider-{kind}-update-tip").into())).tooltip(Tooltip::text(tip)).debug_selector(move || sel);
    if running {
        return d.child(nova_kit::controls::shimmer_text("Updating", Role::CONTROL, t.text3, t.text1, true, window, cx)).into_any_element();
    }
    let k = kind.to_string();
    d.child(Button::setting(ElementId::Name(format!("provider-{kind}-update").into()), "Update", ButtonKind::Secondary).on_click(move |_, _, cx| super::developer::start_update(k.clone(), cx))).into_any_element()
}

/// The Status row's one action: Sign in again on an expired account, or the CLI's own sign-in when it has none.
fn status_fix(p: &Prov, cli: Option<&clis::Cli>, cx: &App) -> Option<gpui::AnyElement> {
    let kind = p.kind.clone();
    let sel = format!("provider-{kind}-signin");
    let b = if let Some(a) = p.accounts.iter().find(|a| a.sign_in == SignIn::Expired).filter(|_| head_sign_in(p) != SignIn::SignedIn) {
        let id = a.id.clone();
        Button::setting(ElementId::Name(sel.clone().into()), "Sign in again", ButtonKind::Secondary).on_click(move |_, _, cx| sign_in_again(kind.clone(), id.clone(), cx))
    } else if !p.accounts.is_empty() && !p.cli {
        Button::setting(ElementId::Name(sel.clone().into()), "Install", ButtonKind::Secondary).on_click(move |_, _, cx| install_cli(&kind, cx))
    } else if p.accounts.is_empty() && cli.is_some_and(|c| c.sign_in == clis::SignIn::SignedOut) && shell::login_args(&kind).is_some() {
        Button::setting(ElementId::Name(sel.clone().into()), "Sign in", ButtonKind::Secondary).on_click(move |_, _, cx| connect(kind.clone(), cx))
    } else {
        return None;
    };
    let _ = cx;
    Some(div().debug_selector(move || sel).child(b).into_any_element())
}

/// A provider's sign-in in progress under its accounts: the CLI login's line, the browser wait, the key form.
fn sign_in_lines(kind: &str, window: &mut Window, cx: &mut App) -> Div {
    let pad = super::master_detail::DETAIL_PAD;
    let mut d = div().px(u(pad)).flex().flex_col().gap(u(nova_kit::units::sp_4));
    let line = if nova_data::api(cx).is_some() { connecting(kind, cx) } else { sample_connecting(kind).or_else(|| sample_awaiting_code(kind, cx)) };
    if let Some(c) = line.filter(|_| dialog_sign_in(cx).as_deref() != Some(kind)) {
        d = d.child(connect_line(kind, &c, cx));
    }
    if let Some(b) = browsing(kind, cx) {
        d = d.child(browser_line(kind, &b, window, cx));
    }
    let in_dialog = cx.default_global::<AddDialog>().by_key && cx.default_global::<AddDialog>().cli.is_some();
    if let Some(form) = api_key_form(kind, cx).filter(|_| !in_dialog) {
        d = d.child(form);
    }
    d
}

pub fn page(open: &str, window: &mut Window, cx: &mut App) -> Div {
    let staged;
    let open = match open.strip_suffix("/models-custom") {
        Some(kind) => {
            stage_custom(kind, cx);
            staged = format!("{kind}/models");
            staged.as_str()
        }
        None => open,
    };
    // "providers/<kind>/models" selects that provider (its Models are in its detail: the 607m scene).
    let open = open.strip_suffix("/models").unwrap_or(open);
    let open = match open.strip_suffix("/code") {
        Some(kind) => {
            cx.set_global(SampleCode(Some(kind.to_string())));
            kind
        }
        None => open,
    };
    let mut opened = None;
    {
        let p = prefs(cx);
        if p.entered.as_deref() != Some(open) {
            p.entered = Some(open.to_string());
            p.listed.remove(open);
            opened = Some(open.to_string());
        }
    }
    let open = stage_key(open, window, cx);
    let all = if open == "empty" && real(cx).is_none() { vec![] } else { real(cx).unwrap_or_else(sample) };
    if let Some(kind) = opened.filter(|k| {
        !k.is_empty()
            && all
                .iter()
                .any(|p| p.kind == *k && added(p) && p.custom.is_none())
            && nova_data::sequence_core::providers::shown(k)
    }) {
        window.defer(cx, move |_, cx| clis::refresh_one(&kind, cx));
    }
    let head = providers_head(open, &listed(all.clone()), window, cx);
    let split = providers_split(open, all, window, cx);
    column("Providers", None, cx)
        .child(super::ui::lead(super::developer::tabs(0, window, cx)))
        .child(gap(super::ui::CARD_GAP, div().flex().flex_col().child(head).child(split)))
        .child(gap(super::ui::CARD_GAP, super::developer::local_models_card(cx).debug_selector(|| "local-models-card".into())))
}

#[cfg(test)]
mod tests {
    /// Devin showed "Configure manually" and then loaded the "Configure Devin" button, a jarring swap.
    /// While the pick's own check has not answered, the footer's primary holds its place, disabled; it is
    /// never absent and never two at once.
    #[gpui::test]
    fn the_continue_button_holds_its_place_while_the_pick_is_checked(cx: &mut gpui::TestAppContext) {
        let (_api, cx) = rev_window(cx, "hold-place", "providers");
        click(cx, "provider-add");
        click(cx, "add-cli-claude");
        let primaries = |cx: &mut gpui::VisualTestContext| ["add-continue-checking:Continue with Claude", "add-continue:Continue with Claude"].map(|s| drawn(cx, s).is_some());
        assert_eq!(primaries(cx)[0], false, "control: a settled pick holds no waiting primary");
        cx.update(|_, cx| {
            cx.default_global::<PickChecks>().0.insert("claude".into(), PickProbe::Checking);
            cx.refresh_windows();
        });
        redraw(cx);
        assert_eq!(primaries(cx), [true, false], "checking: the held primary, and no other");
    }

    /// "Checking" wants a loading animation, like a spinning
    /// circle. While a provider is checked its head shows the working mark beside "Checking", and drops it after.
    #[gpui::test]
    fn checking_a_provider_shows_the_working_mark(cx: &mut gpui::TestAppContext) {
        let (api, cx) = rev_window(cx, "p3-check-busy", "providers/claude");
        // A found CLI has no detail until it is added.
        api.accounts_add("claude", "Work", NewAccount::CliSignIn).unwrap();
        cx.update(|_, cx| cx.refresh_windows());
        redraw(cx);
        assert!(drawn(cx, "provider-claude-check:Check again").is_some(), "control: a settled provider offers Check again");
        assert!(drawn(cx, "provider-claude-check-busy").is_none(), "control: no working mark at rest");
        let set = |cx: &mut gpui::VisualTestContext, on: bool| {
            cx.update(|_, cx| {
                let e = clis::clis(cx).expect("the agent programs' entity");
                e.update(cx, |c, _| if on { c.checking_one.push("claude".into()) } else { c.checking_one.retain(|k| k != "claude") });
                cx.refresh_windows();
            });
            redraw(cx);
        };
        set(cx, true);
        assert!(drawn(cx, "provider-claude-check-busy").is_some(), "checking: the working mark");
        set(cx, false);
        assert!(drawn(cx, "provider-claude-check-busy").is_none(), "done: the mark goes");
    }

    /// Claude's sign-in ends on a code pasted back and nothing took it. When the login prints its
    /// prompt the account row says it needs the code and the first run's bar is the paste target; the code goes to the
    /// login, which ends signed in, and the bar is a plain one again.
    #[gpui::test]
    fn claude_asking_for_its_code_reaches_the_row_and_the_first_run_bar(cx: &mut gpui::TestAppContext) {
        cx.executor().allow_parking();
        let dir = nova_data::testing::TestDir::new(format!("{}-code-{}", module_path!(), std::process::id()));
        // The fake is the script; on Windows its `.cmd` wrapper is what runs, and it calls the script beside it, so both go.
        let bins = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins");
        std::fs::copy(bins.join("fake-claude"), dir.path().join("fake-claude")).expect("install the fake Claude");
        let program = dir.path().join(if cfg!(windows) { "fake-claude.cmd" } else { "fake-claude" });
        if cfg!(windows) {
            std::fs::copy(bins.join("fake-claude.cmd"), &program).expect("and its Windows wrapper");
        }
        let detected = vec![nova_data::sequence_core::detect::DetectedCli { kind: "claude".into(), name: "Claude Code".into(), path: program.clone() }];
        let booted = nova_data::testing::boot_with_clis("providers-claude-code", detected);
        std::env::set_var("FAKE_LOGIN_CODE", "pasted-code-1");
        cx.update(|cx| {
            nova_kit::init(cx);
            nova_data::install(booted, cx);
        });
        let wait = |cx: &mut gpui::TestAppContext, what: &str, ok: &dyn Fn(&mut gpui::App) -> bool| {
            for _ in 0..500 {
                cx.run_until_parked();
                if cx.update(|cx| ok(cx)) {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            panic!("never reached: {what}");
        };
        assert!(!cx.update(|cx| crate::pages::foundations::first_run::asking_for_code("claude", cx)), "control: no code is asked for");
        cx.update(|cx| connect("claude".into(), cx));
        wait(cx, "the login asks for the code", &|cx| matches!(connecting("claude", cx), Some(Connect::AwaitingCode { .. })));
        assert!(cx.update(|cx| crate::pages::foundations::first_run::asking_for_code("claude", cx)), "the first run's bar is the paste target");
        let words = cx.update(|cx| connecting("claude", cx).map(|c| c.words()));
        assert_eq!(words.as_deref(), Some("Needs your code"), "the row says it too");
        cx.update(|cx| submit_sign_in_code("claude", "pasted-code-1", cx)).expect("the code goes to the login");
        wait(cx, "the login ends", &|cx| matches!(connecting("claude", cx), Some(Connect::Connected { .. })));
        assert!(!cx.update(|cx| crate::pages::foundations::first_run::asking_for_code("claude", cx)), "the bar is a plain one again");
    }

    use super::*;

    /// The entry offered as Cursor was really Grok Build, so it is renamed.
    /// The entry that runs the `grok` CLI over ACP is Grok Build, with the xAI mark;
    /// Cursor's own agent (`cursor`, `cursor-agent`) keeps its name and is listed on Coding apps as Cursor Agent only
    /// where it is installed.
    #[test]
    fn grok_is_grok_build_and_cursor_shows_only_where_installed() {
        let reg = nova_data::sequence_core::providers::registry();
        assert_eq!((reg.provider("grok").map(|p| p.name.as_str()), reg.provider("cursor").map(|p| p.name.as_str())), (Some("Grok Build"), Some("Cursor")));
        assert_eq!(cli_name("grok"), "Grok Build");
        assert_eq!(nova_kit::logos::key("Grok Build"), Some("grok"), "the xAI mark, by its name");
        assert_eq!(nova_kit::catalog::Provider::parse("cursor"), Some(nova_kit::catalog::Provider::Cursor), "a saved cursor still resolves");
        let known = crate::pages::settings::clis::known();
        let shown = |list: Vec<crate::pages::settings::clis::Cli>| crate::pages::settings::developer::coding_apps(list).into_iter().map(|c| (c.kind, c.name.to_string())).collect::<Vec<_>>();
        let off = shown(known.clone());
        assert!(!off.iter().any(|(k, _)| k == "cursor"), "not installed: not listed: {off:?}");
        assert!(off.iter().any(|(k, n)| k == "grok" && n == "Grok Build"), "{off:?}");
        let on: Vec<crate::pages::settings::clis::Cli> = known.into_iter().map(|c| if c.kind == "cursor" { crate::pages::settings::clis::Cli { path: Some("cursor-agent".into()), ..c } } else { c }).collect();
        assert!(shown(on).iter().any(|(k, n)| k == "cursor" && n == "Cursor Agent"), "installed: listed as Cursor Agent");
    }

    #[test]
    fn a_browser_sign_in_waits_with_cancel_then_shows_the_account_row_after_done() {
        // A fake pending: what the page holds between oauth_start and oauth://done.
        let waiting = BrowserSignIn::Waiting { state: "st-1".into() };
        assert_eq!(waiting.words(), "Waiting for the browser\u{2026}");
        // While waiting, the line's Cancel is the only cancel: the footer hides (607g).
        let cancels = footer_controls(true, Some(&waiting)).iter().filter(|c| **c == "Cancel").count() + 1;
        assert_eq!(cancels, 1, "one Cancel during waiting");
        assert!(!footer_controls(true, Some(&waiting)).contains(&"Add"), "no Add while the browser is out");
        // 607f: the browser link is quiet text ("Sign in with browser"), not a third button.
        assert_eq!(footer_controls(true, None), ["Sign in with browser", "Cancel", "Add"]);
        assert_eq!(footer_controls(false, None), ["Cancel", "Add"]);
        assert!(nova_data::seq_shell::oauth::supported("custom_openrouter"), "OpenRouter's card offers the menu");
        assert!(!nova_data::seq_shell::oauth::supported("claude"), "Anthropic keeps Connect and the key");
        // A fake done: the account the shell kept, as oauth://done carries it.
        let done = serde_json::json!({ "state": "st-1", "account": { "id": "acc_or_1", "provider": "custom_openrouter", "label": "Browser sign-in" } });
        let got = BrowserSignIn::from_done(&done).unwrap();
        assert_eq!(got, BrowserSignIn::Done { account_id: "acc_or_1".into(), name: "Browser sign-in".into() });
        assert_eq!(got.words(), "Connected: Browser sign-in");
        // The list read after done draws OpenRouter's row with that account.
        let rows = vec![ProviderAccounts { provider: "custom_openrouter".into(), accounts: vec![acct("acc_or_1", "custom_openrouter", "Browser sign-in", None, ConnectedAs::ApiKey, true)], overrides: vec![] }];
        let customs = [CustomProvider { id: "custom_openrouter".into(), name: "OpenRouter".into(), base_url: "https://openrouter.ai/api/v1".into(), state: "Key", account_ids: vec!["acc_or_1".into()] }];
        let list = with_custom(merge(rows, &[]), &customs);
        let or = list.iter().find(|p| p.kind == "custom_openrouter").expect("OpenRouter's row");
        assert_eq!(or.accounts[0].id, "acc_or_1");
        // A refusal shows its one line; a cancel clears the line.
        let failed = BrowserSignIn::from_done(&serde_json::json!({ "state": "st-1", "error": "the browser came back with a different state; sign-in refused" })).unwrap();
        assert_eq!(failed.words(), "Did not finish: the browser came back with a different state; sign-in refused");
        assert_eq!(BrowserSignIn::from_done(&serde_json::json!({ "error": "sign-in cancelled" })), None);
    }

    #[test]
    fn the_page_lists_every_provider_with_accounts_then_every_installed_cli() {
        let accounts = vec![ProviderAccounts {
            provider: "claude".into(),
            accounts: vec![acct("a", "claude", "Work", Some("Max 20x"), ConnectedAs::CliSignIn, true), acct("b", "claude", "Key", None, ConnectedAs::ApiKey, false)],
            overrides: vec![],
        }];
        let got = merge(accounts, &["codex".into(), "claude".into()]);
        assert_eq!(got.iter().map(|p| p.kind.as_str()).collect::<Vec<_>>(), ["claude", "codex"]);
        assert_eq!(got[0].accounts.len(), 2);
        assert!(got[1].accounts.is_empty());
        assert!(got.iter().all(|p| p.cli), "both CLIs are installed");
        let gone = merge(
            vec![ProviderAccounts { provider: "grok".into(), accounts: vec![acct("g", "grok", "Key", None, ConnectedAs::ApiKey, true)], overrides: vec![] }],
            &[],
        );
        assert!(!gone[0].cli, "an account without its CLI");
        // Gemini CLI is listed nowhere, whether it holds an account or is installed (Antigravity is Google's).
        let gemini = vec![ProviderAccounts { provider: "gemini".into(), accounts: vec![acct("g", "gemini", "Key", None, ConnectedAs::ApiKey, true)], overrides: vec![] }];
        assert!(merge(gemini, &["gemini".into(), "antigravity".into()]).iter().all(|p| p.kind != "gemini"), "Gemini CLI is dropped");
        assert_eq!(merge(vec![], &["antigravity".into()])[0].kind, "antigravity", "control: Antigravity stays");
        // The scene stages a device code for OpenAI only.
        assert!(matches!(sample_connecting("codex"), Some(Connect::Code { .. })) && sample_connecting("claude").is_none());
    }

    fn shell_list(db: &nova_data::seq_accounts::Accounts) -> Vec<ProviderAccounts> {
        nova_data::seq_shell::accounts::list(db).unwrap()
    }

    #[gpui::test]
    fn lm_studio_draws_as_tall_as_ollama(cx: &mut gpui::TestAppContext) {
        struct Both;
        impl gpui::Render for Both {
            fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                use gpui::{InteractiveElement as _, ParentElement as _};
                gpui::div()
                    .child(gpui::div().debug_selector(|| "ollama-logo".into()).child(brand("ollama", 14., cx)))
                    .child(gpui::div().debug_selector(|| "lmstudio-logo".into()).child(brand("lmstudio", 14., cx)))
                    .child(gpui::div().debug_selector(|| "lm-studio-logo".into()).child(brand("LM Studio", 14., cx)))
            }
        }
        cx.update(nova_kit::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| Both);
        cx.run_until_parked();
        let size = |cx: &mut gpui::VisualTestContext, s: &str| cx.debug_bounds(Box::leak(s.to_string().into_boxed_str())).map(|b| (f32::from(b.size.width), f32::from(b.size.height))).unwrap();
        let ollama = size(cx, "ollama-logo");
        // LM Studio has no mark: its "LS" monogram fills the same slot (T346, never a default glyph).
        assert_eq!(size(cx, "lmstudio-logo"), ollama);
        assert_eq!(size(cx, "lm-studio-logo"), ollama);
    }

    #[test]
    fn add_provider_prefills_a_presets_base_url_and_an_added_one_lists_as_a_provider_row_with_state_key() {
        // Picking OpenRouter prefills Name and Base URL; Custom starts empty.
        assert_eq!(seed(Some("OpenRouter")), ("OpenRouter".to_string(), "https://openrouter.ai/api/v1".to_string()));
        assert_eq!(seed(Some("Ollama")).1, "http://localhost:11434/v1");
        assert_eq!(seed(None), (String::new(), String::new()));
        assert_eq!(url_for_name("OpenRouter", "").as_deref(), Some("https://openrouter.ai/api/v1"), "typing OpenRouter fills an empty Base URL");
        assert_eq!(url_for_name(" openrouter ", "").as_deref(), Some("https://openrouter.ai/api/v1"));
        assert_eq!(url_for_name("OpenRouter", "http://mine/v1"), None, "a URL already typed is kept");
        assert_eq!(url_for_name("Open", ""), None);
        // Add -> the seq-shell API against a test store -> the page's list.
        let d = std::env::temp_dir().join(format!("seqn-providers-add-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let db = nova_data::seq_accounts::Accounts::open(d.join("data"), d.join("home")).unwrap();
        let (name, url) = seed(Some("OpenRouter"));
        assert!(merge(shell_list(&db), &[]).iter().all(|p| p.custom.is_none()), "no custom provider before");
        // #557: the added provider is an endpoint account on the installed harness (Codex here), under its own name.
        nova_data::seq_shell::accounts::add_custom_provider(&db, &name, &url, None, &|p| p == "codex", &|_| Ok(nova_data::seq_shell::accounts::EndpointModels { models: vec!["openai/gpt-oss-20b".into()], anthropic: false })).unwrap();
        let customs = nova_data::seq_shell::accounts::custom_providers(&db).unwrap();
        let rows = with_custom(merge(shell_list(&db), &[]), &customs);
        let added = rows.iter().find(|p| p.custom.is_some()).expect("the added provider is a row");
        let c = added.custom.as_ref().unwrap();
        assert_eq!((c.name.as_str(), c.state, c.base_url.as_str()), ("OpenRouter", "Endpoint", "https://openrouter.ai/api"));
        assert_eq!(pname(added), "OpenRouter");
        assert!(nova_kit::logos::key(&logo_of(added)).is_some(), "its row draws the OpenRouter logo");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_provider_row_says_its_plan_and_signed_in_as_the_reference_does() {
        let list = sample();
        assert_eq!(summary(&list[0]), ("Max 20x".to_string(), "2 accounts".to_string()));
        assert_eq!(summary(&list[1]), ("ChatGPT Pro".to_string(), "Sign-in expired".to_string()), "its only account is expired");
        let mut any = list[1].clone();
        any.accounts.push(AccountRow { sign_in: SignIn::SignedIn, ..acct("b", "codex", "Other", None, ConnectedAs::CliSignIn, false) });
        assert_eq!(summary(&any).1, "2 accounts", "one signed-in account makes the head signed in");
        any.accounts[1].sign_in = SignIn::SignedOut;
        assert_eq!(summary(&any).1, "Sign-in expired", "expired beats not signed in");
        any.accounts[0].sign_in = SignIn::SignedOut;
        assert_eq!(summary(&any).1, "Not signed in");
        // 607d: a missing CLI says so now ("Not connected" is for an installed one), its row offers Install.
        let opencode = list.iter().find(|p| p.kind == "opencode").unwrap();
        assert_eq!(summary(opencode), (String::new(), "OpenCode not found".to_string()));
        let mut key = list[0].clone();
        key.accounts = vec![acct("k", "claude", "Team key", None, ConnectedAs::ApiKey, true)];
        assert_eq!(summary(&key), ("API key".to_string(), "Signed in".to_string()));
    }

    #[test]
    fn a_provider_row_never_says_an_email_in_place_of_a_plan() {
        let mut p = sample()[0].clone();
        let mut a = acct("e", "claude", "Work", None, ConnectedAs::CliSignIn, true);
        a.identity = Some("ana@example.com".into());
        p.accounts = vec![a];
        assert_eq!(summary(&p), (String::new(), "Signed in".to_string()), "1034: no plan, an email: the head says neither");
        // Control: the plan still leads when there is one.
        p.accounts[0].plan = Some("Max 20x".into());
        assert_eq!(summary(&p).0, "Max 20x");
    }

    #[test]
    fn one_connect_button_per_provider_picks_the_path_and_each_account_state_is_one_word() {
        // The one click: the CLI's login where it has a headless one, its window where not, else the key field.
        assert_eq!(connect_by("codex", true), Some(ConnectBy::Login));
        assert_eq!(connect_by("claude", true), Some(ConnectBy::Login));
        assert_eq!(connect_by("cursor", true), Some(ConnectBy::Window));
        assert_eq!(connect_by("gemini", false), Some(ConnectBy::Key));
        assert_eq!(connect_by("cursor", false), None);
        // A key is always reachable: CLI present, Connect plus the link; CLI missing, Connect is the key path, no link.
        assert!(key_link("claude", true) && key_link("codex", true) && key_link("gemini", true));
        assert!(!key_link("claude", false) && !key_link("gemini", false));
        assert!(!key_link("cursor", true) && !key_link("cursor", false), "no key path for cursor");
        // Before: no account. After the login's Connected step the list has it, one word: Default (the first).
        let before = merge(vec![], &["codex".into()]);
        assert!(before[0].accounts.is_empty());
        let after = merge(
            vec![ProviderAccounts { provider: "codex".into(), accounts: vec![acct("n", "codex", "Account 1", Some("ChatGPT Pro"), ConnectedAs::CliSignIn, true)], overrides: vec![] }],
            &["codex".into()],
        );
        assert_eq!(state_word(&after[0], &after[0].accounts[0]).0, "Default");
        let mut claude = sample().remove(0);
        assert_eq!(state_word(&claude, &claude.accounts[1]).0, "Key");
        claude.overrides = vec!["acc_claude_key".into()];
        let (word, tip) = state_word(&claude, &claude.accounts[1]);
        assert_eq!(word, "Override");
        assert!(tip.contains("Pilot"));
        let mut cli = claude.accounts[0].clone();
        cli.is_default = false;
        assert_eq!(state_word(&claude, &cli).0, "Connected");
        // Google's harness draws Antigravity; every harness has its real logo file.
        assert_eq!(harness("gemini"), "antigravity");
        for k in ["claude", "codex", "gemini", "cursor", "hermes", "opencode"] {
            assert!(nova_kit::logos::key(harness(k)).is_some(), "{k} has no real logo");
        }
        assert_eq!(sample().iter().filter(|p| p.accounts.iter().any(|a| a.is_default)).count(), 3, "Anthropic, OpenAI and Cursor");
    }

    #[test]
    fn model_names_are_exact_and_the_search_matches_an_id_or_a_name() {
        assert_eq!(model_display("claude-opus-5-5"), "Opus 5.5", "never a bare Opus");
        assert_eq!(model_display("claude-haiku-5-5"), "Haiku 5.5");
        let ids = model_sample("claude");
        assert_eq!(models_matching(ids, ""), ids, "an empty search keeps every model");
        assert_eq!(models_matching(ids, "SONNET 5"), ["claude-sonnet-5-5"], "by name, any case");
        assert_eq!(models_matching(ids, "haiku-5"), ["claude-haiku-5-5"], "by id");
        assert!(models_matching(ids, "grok").is_empty());
    }

    /// The Shown value is names while they fit, then "+N", and the count when not even one fits; never a
    /// name cut short (one character a unit here).
    #[test]
    fn the_shown_value_is_names_then_plus_the_rest_then_a_count() {
        let names: Vec<SharedString> = ["Opus 5.5", "Sonnet 5.5", "Haiku 5.5"].map(SharedString::from).to_vec();
        let w = |v: &str| v.chars().count() as f32;
        assert_eq!(shown_value(&names, 3, 40., w), "Opus 5.5, Sonnet 5.5, Haiku 5.5", "all fit");
        assert_eq!(shown_value(&names, 3, 30., w), "Opus 5.5, Sonnet 5.5 +1", "the third gives way to +1");
        assert_eq!(shown_value(&names, 3, 11., w), "Opus 5.5 +2", "one name, then +2");
        assert_eq!(shown_value(&names, 4, 10., w), "3 of 4", "not one name fits: the count");
        assert_eq!(shown_value(&[], 4, 40., w), "0 of 4", "none shown: the count");
    }

    #[test]
    /// PR 1245 review LOWs: a tab or line break, or a field past the cap, is refused with words to show.
    fn custom_problem_refuses_tabs_breaks_and_long_fields() {
        let listed = vec![("claude-opus-5-5".to_string(), SharedString::from("Opus 5.5"))];
        let ok = |id: &str, name: &str, levels: &str| custom_problem(&listed, &[], "claude", id, name, levels).map(|p| p.0);
        assert_eq!(ok("mine", "Mine", "low, high"), None, "a new id and name pass");
        assert_eq!(ok("a\tb", "Mine", ""), Some("one-line"));
        assert_eq!(ok("mine", "Mi\nne", ""), Some("one-line"));
        assert_eq!(ok("mine", "Mine", &"x".repeat(CUSTOM_MAX + 1)), Some("too-long"));
        assert_eq!(ok(&"x".repeat(CUSTOM_MAX), "Mine", ""), None, "the cap itself is allowed");
        assert_eq!(ok("claude-opus-5-5", "Mine", ""), Some("id-taken"));
        assert_eq!(ok("mine", "Opus 5.5", ""), Some("name-taken"));
        let other = [CustomModel { kind: "codex".into(), id: "x".into(), name: "Mine".into(), efforts: vec![] }];
        assert_eq!(custom_problem(&listed, &other, "claude", "mine", "Mine", "").map(|p| p.0), Some("name-taken"), "another provider's custom name");
    }

    #[test]
    fn model_display_slices_by_char_and_drops_a_trailing_date() {
        assert_eq!(model_display("claude-sonnet-4-5-20250929"), "Sonnet 4.5", "the date is not part of the version");
        assert_eq!(model_display("claude-opus-4-20250514"), "Opus 4");
        assert_eq!(model_display("claude-\u{e9}mile-2"), "\u{c9}mile 2", "a multibyte family does not panic");
        assert_eq!(model_display("claude-opus-5-5"), "Opus 5.5", "an undated id is unchanged");
    }

    #[test]
    fn an_id_holding_a_line_break_is_never_stored() {
        let set: std::collections::BTreeSet<String> = ["a", "b\nc", "d\re", "f"].map(String::from).into();
        assert_eq!(ids_text(&set), "a\nf", "one id a line: an id with a break would read back as two");
    }

    #[test]
    fn xai_and_google_rows_have_openais_shape_with_their_three_sample_models() {
        let list = sample();
        let kinds: Vec<&str> = list.iter().map(|p| p.kind.as_str()).collect();
        // Gemini CLI left the list (Google's entry is Antigravity); xAI follows OpenAI.
        assert_eq!(kinds, ["claude", "codex", "grok", "cursor", "opencode", "pi", "devin"], "xAI joins the list after OpenAI, same order as the others");
        let xai = &list[2];
        assert_eq!(pname(xai), "xAI");
        assert_eq!(model_sample("grok"), ["grok-4", "grok-4-fast", "grok-3"]);
        assert_eq!(model_sample("gemini"), ["gemini-2.5-pro", "gemini-2.5-flash", "gemini-2.5-flash-lite"]);
        assert_eq!(model_sample("codex").len(), 2);
        assert!(model_sample("cursor").is_empty());
        // The same row: the real logo (Antigravity for Google, Grok for xAI), a Connect, a state word.
        assert!(nova_kit::logos::key(harness("grok")).is_some() && nova_kit::logos::key(harness("gemini")).is_some());
        assert_eq!(connect_by("grok", xai.cli), Some(ConnectBy::Login), "xAI has its Connect like OpenAI");
        assert_eq!(summary(xai), (String::new(), "Not connected".to_string()));
    }

    /// 621: onboarding's provider tiles and this page's rows give a provider one display name —
    /// both come from the kit catalog's `Provider::name()`. The set is derived from the catalog
    /// (every provider that maps to an agent kind onboarding offers), not a hand list.
    #[test]
    fn onboarding_tiles_and_provider_rows_share_one_display_name() {
        let tiles = crate::pages::foundations::data::onboarding_providers(&nova_kit::Theme::light());
        // Derived by kind: two catalog names that run on one program (Google and Antigravity) are one tile.
        let mut kinds = std::collections::BTreeSet::new();
        for p in nova_kit::catalog::Provider::ALL {
            let kind = clis::kind_of(p);
            if kind.is_empty() || !nova_data::seq_shell::chat_runnable(kind) || !kinds.insert(kind) {
                continue; // "More" groups models; 556 offers only providers that can start a chat
            }
            let tile = tiles
                .iter()
                .find(|tile| nova_kit::catalog::Provider::parse(tile.name.as_ref()).map(clis::kind_of) == Some(kind))
                .unwrap_or_else(|| panic!("onboarding offers no tile for {kind}"));
            assert_eq!(tile.name.as_ref(), provider_name(kind), "{kind} has two display names");
        }
        assert_eq!(kinds.len(), tiles.len(), "every onboarding tile is one catalog provider's kind");
        // Control: the product names onboarding showed before are the planted second names —
        // the same comparison rejects them.
        for (kind, product) in [("claude", "Claude"), ("gemini", "Gemini")] {
            assert_ne!(provider_name(kind), product, "{kind} goes by its provider name, not its product's");
        }
    }

    /// An account row draws exactly one state, derived over all four cases (signed in with its plan or
    /// without, signed out, expired, checking): the row never holds two state words, and a row that cannot run offers
    /// its one Sign in button. Rewrites 1034's dot test (the dot became words, the words became one state).
    #[gpui::test]
    fn an_account_row_draws_exactly_one_state(cx: &mut gpui::TestAppContext) {
        struct Rows(Vec<(Prov, AccountRow)>);
        impl gpui::Render for Rows {
            fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                div().w(u(720.)).children(self.0.iter().map(|(p, a)| account_row(p, a, window, cx)))
            }
        }
        cx.update(nova_kit::theme::init);
        let p = sample().remove(0);
        let mk = |id: &str, s: SignIn, plan: Option<&str>| (p.clone(), AccountRow { sign_in: s, ..acct(id, "claude", id, plan, ConnectedAs::CliSignIn, false) });
        let rows = vec![mk("max", SignIn::SignedIn, Some("Max")), mk("in", SignIn::SignedIn, None), mk("old", SignIn::Expired, Some("Max")), mk("out", SignIn::SignedOut, Some("Max"))];
        let want = [("max", RowState::Plan("Max".into())), ("in", RowState::Plan("Signed in".into())), ("old", RowState::SignInAgain), ("out", RowState::SignIn)];
        let (_, cx) = cx.add_window_view(|_, _| Rows(rows.clone()));
        cx.run_until_parked();
        let every = |id: &str| [RowState::Plan("Max".into()), RowState::Plan("Signed in".into()), RowState::SignIn, RowState::SignInAgain, RowState::Checking].map(|s| format!("acct-state-{id}:{s:?}"));
        for (id, state) in &want {
            let drawn: Vec<String> = every(id).into_iter().filter(|sel| cx.debug_bounds(Box::leak(sel.clone().into_boxed_str())).is_some()).collect();
            assert_eq!(drawn, [format!("acct-state-{id}:{state:?}")], "{id}: one state, the right one");
            let button = cx.debug_bounds(Box::leak(format!("acct-signin-{id}").into_boxed_str())).is_some();
            assert_eq!(button, matches!(state, RowState::SignIn | RowState::SignInAgain), "{id}: a Sign in button only when it cannot run");
        }
        // Checking wins over a row that cannot run, never over one that is signed in.
        assert_eq!(row_state(&rows[3].1, true), RowState::Checking);
        assert_eq!(row_state(&rows[0].1, true), RowState::Plan("Max".into()));
        assert_eq!(row_state(&acct("k", "claude", "Key", None, ConnectedAs::ApiKey, false), false), RowState::Plan("API key".into()));
        let src = include_str!("providers.rs").split("#[cfg(test)]").next().unwrap().to_string();
        assert!(!src.contains(&["controls::", "dot("].concat()), "no status dot is drawn on this page");
        // The list rows say their state in words (T3's status line); only a sign-in that needs the person is marked.
        struct Heads;
        impl gpui::Render for Heads {
            fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                div().w(u(720.)).child(providers_split("", listed(sample()), window, cx))
            }
        }
        let (_, cx) = cx.add_window_view(|_, _| Heads);
        cx.run_until_parked();
        for sel in ["provider-claude-status:2 accounts | Max 20x", "provider-codex-status:Sign-in expired", "provider-cursor-status:Signed in | Pro"] {
            assert!(cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str())).is_some(), "{sel} drawn");
        }
        let list = listed(sample());
        let warn = |k: &str| status_words(list.iter().find(|p| p.kind == k).unwrap(), None).1;
        assert!(warn("codex") && !warn("claude") && !warn("cursor"), "only the expired one is marked");
        // The scene's OpenAI account is expired beside Anthropic's signed-in one.
        let scene = sample();
        assert_eq!((scene[0].accounts[0].sign_in, scene[1].accounts[0].sign_in), (SignIn::SignedIn, SignIn::Expired));
    }

    /// #846: the provider key form (Settings > Providers and onboarding's "Use an API key instead" both open it) and
    /// the Add provider card's Key take the key in a secure field. Control: the card's Name and Base URL stay plain.
    #[gpui::test]
    fn every_key_form_takes_its_key_in_a_secure_field(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let cx = cx.add_empty_window();
        cx.update(|window, cx| open_key_field("claude", window, cx));
        cx.update(|_, cx| open_add_form(None, cx));
        let (key, (name, url, custom_key)) = cx.update(|_, cx| (key_field("claude", cx).expect("the key form"), add_form(cx).expect("the card")));
        let secure = |f: &Entity<TextField>, cx: &mut gpui::VisualTestContext| f.read_with(cx, |f, _| f.is_secure());
        assert!(secure(&key, cx) && secure(&custom_key, cx), "the key fields are secure");
        assert!(!secure(&name, cx) && !secure(&url, cx), "control: Name and Base URL are plain");
    }

    /// #854 item 4: closing the form lets its field go, so its buffer is zeroed as it drops (the kit's
    /// `secure_field_zeroes` locks the zeroing).
    #[gpui::test]
    fn closing_the_key_form_lets_its_field_and_key_go(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let cx = cx.add_empty_window();
        cx.update(|window, cx| open_key_field("claude", window, cx));
        let field = cx.update(|_, cx| key_field("claude", cx)).expect("the key form");
        field.update(cx, |f, cx| f.set_text("sk-test-FAKE", cx));
        let weak = field.downgrade();
        drop(field);
        cx.update(|_, cx| close_key_form(cx));
        cx.run_until_parked();
        assert!(weak.upgrade().is_none(), "the field and its key went with the form");
    }

    /// Settings > Providers on a throwaway back end, with Claude Code and Codex installed (no real program runs).
    fn providers_window<'a>(cx: &'a mut gpui::TestAppContext, tag: &str) -> (std::sync::Arc<nova_data::Api>, &'a mut gpui::VisualTestContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_with_clis(tag, nova_data::testing::fake_clis());
        let cli = |kind: &str, name: &str| clis::Cli { kind: kind.into(), name: name.to_string().into(), path: Some(format!("/x/{kind}").into()), version: None, sign_in: clis::SignIn::SignedIn, account: None, env: Vec::new(), cwd: None, install: None };
        cx.update(|cx| {
            nova_kit::init(cx);
            nova_data::install(booted, cx);
            clis::set(cx, vec![cli("claude", "Claude Code"), cli("codex", "Codex")]);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        nova_kit::motion::set_virtual_now(Some(std::time::Instant::now() + std::time::Duration::from_secs(5)));
        let (_nova, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("providers".into()), nova_shell::Chrome::Win));
        redraw(cx);
        (api, cx)
    }

    fn redraw(cx: &mut gpui::VisualTestContext) {
        cx.run_until_parked();
        // A dialog fades out and a pane slides (round 2, lane M): wait out the motion before reading the frame.
        nova_kit::motion::run_out();
        for _ in 0..3 {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
    }

    fn drawn(cx: &mut gpui::VisualTestContext, sel: &str) -> Option<gpui::Bounds<gpui::Pixels>> {
        cx.debug_bounds(Box::leak(sel.to_string().into_boxed_str()))
    }

    fn click(cx: &mut gpui::VisualTestContext, sel: &str) {
        let b = drawn(cx, sel).unwrap_or_else(|| panic!("{sel} drawn"));
        cx.simulate_click(b.center(), gpui::Modifiers::none());
        redraw(cx);
    }

    /// Opens Add provider, picks Claude Code and chooses the API key: the dialog's key field, focused.
    /// Add provider to CLI `kind`'s Config: its tile, Configure manually, Next past Identity.
    fn to_config(cx: &mut gpui::VisualTestContext, kind: &str) {
        click(cx, "provider-add");
        click(cx, &format!("add-cli-{kind}"));
        click(cx, "add-manual");
        click(cx, "add-next");
    }

    fn to_the_key_field(cx: &mut gpui::VisualTestContext) -> Entity<TextField> {
        to_config(cx, "claude");
        click(cx, "add-signin-key:off");
        cx.update(|_, cx| key_field("claude", cx)).expect("the key field is open")
    }

    /// Every file under `dir` whose bytes hold `needle`.
    fn files_holding(dir: &std::path::Path, needle: &str) -> Vec<std::path::PathBuf> {
        let mut found = vec![];
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                found.extend(files_holding(&p, needle));
            } else if std::fs::read(&p).is_ok_and(|b| b.windows(needle.len()).any(|w| w == needle.as_bytes())) {
                found.push(p);
            }
        }
        found
    }

    /// T3 Code's `AddProviderInstanceDialog`: Add provider is one dialog with a stepper over Provider,
    /// Identity and Config. A tile picks (the dialog stays on Provider); Configure manually walks Identity's label and
    /// Config's sign-in method, where the CLI's own login is the default and an API key the second way in; Back walks
    /// back; Continue with X is the one-click path.
    #[gpui::test]
    fn add_provider_is_a_three_step_dialog_whose_default_is_the_clis_own_login(cx: &mut gpui::TestAppContext) {
        let (_api, cx) = providers_window(cx, "prov-1034w-steps");
        click(cx, "provider-add");
        assert!(drawn(cx, "provider-add-dialog").is_some() && drawn(cx, "provider-add-stepper:1of3").is_some(), "Add provider opens on Provider");
        for s in ["add-cli-claude", "add-cli-codex", "add-preset-OpenRouter"] {
            assert!(drawn(cx, s).is_some(), "{s} is a tile");
        }
        assert!(drawn(cx, "add-continue").is_none() && drawn(cx, "add-manual").is_none(), "nothing picked: only Cancel");
        click(cx, "add-cli-claude");
        assert!(drawn(cx, "add-cli-claude:on").is_some() && drawn(cx, "add-cli-codex:off").is_some(), "the tile is picked, one at a time");
        assert!(drawn(cx, "provider-add-stepper:1of3").is_some(), "picking stays on Provider");
        assert!(drawn(cx, "add-continue:Continue with Claude").is_some() && drawn(cx, "add-manual").is_some(), "Continue with its plan, or More options");
        click(cx, "add-manual");
        assert!(drawn(cx, "provider-add-stepper:2of3").is_some() && drawn(cx, "add-label-field").is_some(), "Name asks the label");
        click(cx, "add-next");
        assert!(drawn(cx, "provider-add-stepper:3of3").is_some(), "Next goes to Connect");
        assert!(drawn(cx, "add-signin-cli:on").is_some(), "the CLI's own login is the default");
        assert!(drawn(cx, "add-signin-key:off").is_some(), "an API key is the second option");
        assert!(drawn(cx, "add-key-field").is_none(), "no key field until the key is chosen");
        assert!(drawn(cx, "add-program-field").is_some(), "the program path, empty for automatic");
        assert!(drawn(cx, "add-go:Connect").is_some(), "the primary adds the instance");
        click(cx, "add-signin-key:off");
        assert!(drawn(cx, "add-signin-key:on").is_some() && drawn(cx, "add-key-field").is_some(), "the key option shows its field");
        let field = cx.update(|_, cx| key_field("claude", cx)).expect("the key field");
        assert!(field.read_with(cx, |f, _| f.is_secure()), "the key is masked");
        click(cx, "add-back");
        assert!(drawn(cx, "provider-add-stepper:2of3").is_some(), "Back returns to Name");
        assert!(cx.update(|_, cx| key_form(cx)).is_none(), "the key field goes with Connect");
        click(cx, "add-back");
        assert!(drawn(cx, "add-cli-claude:on").is_some(), "and to Provider, the pick kept");
        // Codex offers the key too.
        click(cx, "add-cli-codex");
        click(cx, "add-manual");
        click(cx, "add-next");
        assert!(drawn(cx, "add-signin-cli:on").is_some() && drawn(cx, "add-signin-key:off").is_some(), "Codex: the same two ways in");
        nova_kit::motion::set_virtual_now(None);
    }

    /// 1034: a key saved through the dialog is kept in the test vault only (never on disk under the data folder),
    /// reaches only its own account's spawn environment, shows as a row with the "API key" chip, and removing the
    /// account deletes the vault item.
    #[gpui::test]
    fn a_key_saved_through_the_dialog_lives_in_the_vault_and_reaches_only_its_accounts_env(cx: &mut gpui::TestAppContext) {
        let (profile, _keys) = crate::pages::foundations::onboarding::tests::keys_in_a_test_profile();
        const KEY: &str = "sk-test-FAKE-1034w-saved";
        let held = |p: &std::path::Path| crate::pages::foundations::onboarding::tests::holding(p, KEY);
        let (api, cx) = providers_window(cx, "prov-1034w-key");
        let cli = api.accounts_add("claude", "Work", NewAccount::CliSignIn).unwrap();
        let codex = api.accounts_add("codex", "Work", NewAccount::CliSignIn).unwrap();
        let field = to_the_key_field(cx);
        field.update(cx, |f, cx| f.set_text(KEY, cx));
        click(cx, "add-go:Connect");
        assert!(drawn(cx, "provider-add-dialog").is_none(), "a kept key closes the dialog");
        let rows = api.accounts_list().unwrap().into_iter().flat_map(|p| p.accounts).collect::<Vec<_>>();
        let row = rows.iter().find(|a| a.connected_as == ConnectedAs::ApiKey).expect("a key account");
        assert_eq!((row.provider.as_str(), row.state().as_str()), ("claude", "API key"));
        assert!(drawn(cx, &format!("acct-plan-{}:", row.id)).is_some(), "its row is drawn with its chip");
        assert_eq!(held(&profile), 1, "the key is in the test vault");
        let data = cx.update(|_, cx| nova_data::data_dir(cx)).expect("the data folder");
        assert_eq!(files_holding(&data, KEY), Vec::<std::path::PathBuf>::new(), "no file under the data folder holds the key");
        // Only its own account's spawn gets the key, in ANTHROPIC_API_KEY; the CLI accounts' spawns never see it.
        let db = nova_data::seq_accounts::Accounts::open(&data, data.join("no-home")).unwrap();
        let env = db.run_env(&row.id).unwrap();
        let carrying: Vec<&str> = env.env.iter().filter(|(_, v)| v.as_str() == KEY).map(|(k, _)| k.as_str()).collect();
        assert_eq!(carrying, ["ANTHROPIC_API_KEY"]);
        assert!(!format!("{env:?}").contains(KEY), "Debug of the spawn env names the variables only");
        for other in [&cli.id, &codex.id] {
            assert!(db.run_env(other).unwrap().env.iter().all(|(_, v)| !v.contains(KEY)), "{other} never gets the key");
        }
        // 607: Remove lives in the row's "..." menu now.
        click(cx, &format!("acct-menu-{}", row.id));
        click(cx, &format!("acct-{}-remove", row.id));
        assert!(api.accounts_list().unwrap().iter().flat_map(|p| &p.accounts).all(|a| a.id != row.id), "the account is gone");
        assert_eq!(held(&profile), 0, "removing the account deletes the vault item");
        nova_kit::motion::set_virtual_now(None);
    }

    /// "Could not save the provider" gave no reason why (the reason hid in a hover
    /// tooltip). The toast line now carries the cause as a sentence; a raw cause stays in the hover and the line says
    /// to try again.
    #[gpui::test]
    fn a_failed_save_says_why_in_its_toast_line(cx: &mut gpui::TestAppContext) {
        let (_api, cx) = providers_window(cx, "prov-failed-why");
        let before = raised().len();
        cx.update(|_, cx| {
            failed("Could not save the provider", "Sequence does not know a provider called devin.".into(), cx);
            failed("Could not save the provider", "db: database is locked".into(), cx);
        });
        let said = raised()[before..].to_vec();
        assert!(said[0].starts_with("Could not save the provider. Sequence does not know a provider called devin."), "{said:?}");
        let (line, detail) = said[1].split_once('\n').unwrap();
        assert_eq!(line, "Could not save the provider. Try again.", "a raw cause is not in the line");
        assert_eq!(detail, "db: database is locked", "and it is the hover detail");
        nova_kit::motion::set_virtual_now(None);
    }

    /// 1034: an empty key is refused with a message and keeps nothing; a key the vault refuses leaves the dialog open,
    /// and neither the toast nor any Debug output carries the key.
    #[gpui::test]
    fn an_empty_key_is_refused_and_no_toast_or_debug_carries_a_key(cx: &mut gpui::TestAppContext) {
        let (profile, _keys) = crate::pages::foundations::onboarding::tests::keys_in_a_test_profile();
        const KEY: &str = "sk-test-FAKE-1034w-scrub";
        let (api, cx) = providers_window(cx, "prov-1034w-scrub");
        let field = to_the_key_field(cx);
        field.update(cx, |f, cx| f.set_text("   ", cx));
        let before = raised().len();
        click(cx, "add-go:Connect");
        let said = raised()[before..].join("\n");
        assert!(said.contains("Paste the API key first"), "an empty key is refused with a message: {said:?}");
        assert!(api.accounts_list().unwrap().is_empty(), "and nothing is kept");
        assert!(drawn(cx, "add-key-field").is_some(), "the dialog stays on the key");
        // The vault refuses the key (its folder read-only): the dialog stays, the toast says why, never the key.
        let vault = profile.join("test-only-vault");
        std::fs::create_dir_all(&vault).unwrap();
        let mode = |m: u32| {
            #[cfg(unix)]
            std::fs::set_permissions(&vault, std::os::unix::fs::PermissionsExt::from_mode(m)).unwrap();
            // Windows has no read-only folder: a file where the vault's folder goes refuses its write the same way.
            #[cfg(not(unix))]
            if m == 0o500 {
                std::fs::remove_dir_all(&vault).unwrap();
                std::fs::write(&vault, "not a folder").unwrap();
            } else {
                std::fs::remove_file(&vault).unwrap();
                std::fs::create_dir_all(&vault).unwrap();
            }
        };
        mode(0o500);
        field.update(cx, |f, cx| f.set_text(KEY, cx));
        let before = raised().len();
        click(cx, "add-go:Connect");
        mode(0o700);
        let said = raised()[before..].to_vec();
        assert!(!said.is_empty(), "the refusal is toasted");
        assert!(said.iter().all(|t| !t.contains(KEY)), "no toast carries the key: {said:?}");
        assert!(drawn(cx, "add-key-field").is_some(), "the dialog stays open to try again");
        let listed = api.accounts_list().unwrap();
        assert!(!format!("{listed:?}").contains(KEY), "no account's Debug carries the key");
        nova_kit::motion::set_virtual_now(None);
    }

    // ---- Reviewer tests for PR 1254 (#1034), inserted into providers.rs's test module in the throwaway checkout. ----
    // Test vault only (keys_in_a_test_profile); every key is an obvious placeholder.

    fn found(kind: &str, sign_in: clis::SignIn) -> clis::Cli {
        clis::Cli { kind: kind.into(), name: kind.to_string().into(), path: Some(format!("/usr/local/bin/{kind}").into()), version: Some("2.1.0".into()), sign_in, account: None, env: Vec::new(), cwd: None, install: None }
    }

    /// B7 (T3 Code): a CLI found on this computer is offered to add, never switched on for the
    /// person. Until it is added it is not connected, so no picker offers it; added, its signed-in account counts; a
    /// CLI sign-in stops counting once the CLI says it is signed out, an API key does not.
    #[test]
    fn a_found_cli_is_offered_to_add_and_connects_only_once_added() {
        let list = sample();
        let grok = list.iter().find(|p| p.kind == "grok").unwrap().clone();
        assert!(grok.cli && grok.accounts.is_empty(), "control: the sample's xAI is a found CLI with nothing added");
        assert_eq!(available(&list), ["grok", "pi"], "the found CLIs with nothing added are offered, and only them");
        assert!(!listed(list.clone()).iter().any(|p| p.kind == "grok"), "it is not in the providers list");
        for sign in [None, Some(clis::SignIn::SignedIn), Some(clis::SignIn::Unknown)] {
            assert!(!connected(&grok, sign.as_ref()), "found, not added ({sign:?}): not connected");
        }
        let added = Prov { accounts: vec![acct("acc_grok", "grok", "xAI", None, ConnectedAs::CliSignIn, true)], ..grok };
        assert!(connected(&added, Some(&clis::SignIn::SignedIn)), "added and signed in: connected");
        assert!(available(&[added.clone()]).is_empty(), "added: no longer offered");
        assert!(!connected(&added, Some(&clis::SignIn::SignedOut)), "the CLI says signed out: its CLI sign-in does not count");
        assert!(connected(&added, None), "an added account counts before the check answers (a default-home row needs the check)");
        let keyed = Prov { accounts: vec![acct("acc_grok_key", "grok", "Key", None, ConnectedAs::ApiKey, true)], ..added };
        assert!(connected(&keyed, Some(&clis::SignIn::SignedOut)), "an API key does not need the CLI's sign-in");
    }

    /// An added CLI account stored as signed out (a plan read before the login) counts once the person's check finds it
    /// signed in, and stops counting when a check finds it signed out; with no check, the stored state decides.
    #[test]
    fn the_last_check_decides_an_added_cli_sign_in_over_its_stored_state() {
        let mut a = acct("acc_claude", "claude", "Claude Code", None, ConnectedAs::CliSignIn, true);
        a.sign_in = SignIn::SignedOut;
        let p = Prov { kind: "claude".into(), accounts: vec![a], cli: true, overrides: vec![], custom: None };
        assert!(!connected(&p, None), "control: stored signed out, no check");
        assert!(connected(&p, Some(&clis::SignIn::SignedIn)), "the check found it signed in");
        assert!(!connected(&p, Some(&clis::SignIn::SignedOut)), "the check found it signed out");
        assert!(!connected(&p, Some(&clis::SignIn::Unknown)), "an unknown check leaves the stored state");
    }

    /// A Mac where Claude Code signed in on its own (the keychain), accounts.db holding no Claude row. It is
    /// the person's own setup: one connected Claude row under `default-claude` with its email and plan, offered by the
    /// pickers, not "available to add". A found CLI that is signed out stays available to add.
    #[test]
    fn a_cli_signed_in_on_its_default_home_is_one_connected_row() {
        let found = |kind: &str| Prov { kind: kind.into(), accounts: vec![], cli: true, overrides: vec![], custom: None };
        let list = vec![found("claude"), found("codex")];
        let signed_in = vec![("claude".to_string(), Some("ana@example.com".to_string()), Some("Max 20x".to_string()))];
        let list = with_default_sign_ins(list, &signed_in);
        let claude = list.iter().find(|p| p.kind == "claude").unwrap();
        assert_eq!(claude.accounts.len(), 1, "one row for the CLI's own sign-in");
        let a = &claude.accounts[0];
        assert_eq!((a.id.as_str(), a.identity.as_deref(), a.plan.as_deref()), ("default-claude", Some("ana@example.com"), Some("Max 20x")));
        assert!(a.is_default && a.sign_in == SignIn::SignedIn && a.connected_as == ConnectedAs::CliSignIn);
        assert!(connected(claude, Some(&clis::SignIn::SignedIn)), "connected: the pickers offer it");
        assert_eq!(listed(list.clone()).iter().map(|p| p.kind.as_str()).collect::<Vec<_>>(), ["claude"], "in the providers list");
        assert_eq!(available(&list), ["codex"], "Codex, found but not signed in, is still available to add");
        let with_row = vec![Prov { accounts: vec![acct("acc_claude_work", "claude", "Work", None, ConnectedAs::CliSignIn, true)], ..found("claude") }];
        assert_eq!(with_default_sign_ins(with_row, &signed_in)[0].accounts.len(), 1, "an account row already there: no second row");
    }

    /// T3 Code's snapshot: a found CLI that is signed out says so with the command that fixes it; signed in, how.
    #[test]
    fn a_found_cli_says_signed_out_with_its_fix_or_how_it_is_signed_in() {
        let out = found("claude", clis::SignIn::SignedOut);
        assert_eq!(available_words(Some(&out), None, &Acp::NotAcp), ("Signed out | run `claude auth login`".to_string(), true));
        assert_eq!(available_words(Some(&found("codex", clis::SignIn::SignedOut)), None, &Acp::NotAcp).0, "Signed out | run `codex login`");
        let inn = found("claude", clis::SignIn::SignedIn);
        assert_eq!(available_words(Some(&inn), Some("Max 20x plan"), &Acp::NotAcp), ("Found here | Max 20x plan".to_string(), false));
        assert_eq!(available_words(Some(&found("grok", clis::SignIn::Unknown)), None, &Acp::NotAcp), ("Found here".to_string(), false));
        // An ACP agent is ready only once it answered `initialize`: found is not enough.
        let devin = found("devin", clis::SignIn::Unknown);
        assert_eq!(available_words(Some(&devin), None, &Acp::Pending), ("Checking it answers over ACP\u{2026}".to_string(), false));
        assert_eq!(available_words(Some(&devin), None, &Acp::Failed("acp initialize timed out".into())), ("Did not answer ACP initialize: acp initialize timed out".to_string(), true));
        assert_eq!(available_words(Some(&devin), None, &Acp::Ready), ("Found here".to_string(), false));
    }

    /// How a signed-in CLI is signed in, read from its own status output (no CLI runs here).
    #[test]
    fn the_status_output_tells_plan_api_key_or_cloud() {
        let claude = |j: &str| clis::auth_of("claude", j);
        assert_eq!(claude(r#"{"loggedIn":true,"subscriptionType":"max","rateLimitTier":"default_claude_max_20x"}"#).as_deref(), Some("Max 20x plan"));
        assert_eq!(claude(r#"{"loggedIn":true,"apiKeySource":"ANTHROPIC_API_KEY"}"#).as_deref(), Some("API key"));
        assert_eq!(claude(r#"{"loggedIn":true,"apiKeySource":"none","subscriptionType":"pro"}"#).as_deref(), Some("Claude Pro plan"));
        assert_eq!(claude(r#"{"loggedIn":true,"apiProvider":"bedrock"}"#).as_deref(), Some("Amazon Bedrock"));
        assert_eq!(claude("not json"), None);
        assert_eq!(clis::auth_of("codex", "Logged in using ChatGPT\n").as_deref(), Some("ChatGPT plan"));
        assert_eq!(clis::auth_of("codex", "Logged in using an API key - sk-***\n").as_deref(), Some("API key"));
        assert_eq!(clis::auth_of("cursor", "anything"), None);
    }

    /// That Mac through the page: Claude Code and Codex signed in on their own, accounts.db empty. Contract change
    /// (provider add flow, Nov 24): a sign-in Nova never added stays off. No row, no picker offers it, nothing is
    /// offered to add, and Add provider is the way in; once added it is a connected row the pickers offer.
    #[gpui::test]
    fn a_keychain_sign_in_with_an_empty_accounts_db_stays_off_until_added(cx: &mut gpui::TestAppContext) {
        let (api, cx) = rev_window(cx, "b7-default-home", "providers");
        assert!(api.accounts_list().unwrap().iter().all(|p| p.accounts.is_empty()), "control: accounts.db holds no account");
        let kinds = cx.update(|_, cx| connected_kinds(cx));
        assert!(!kinds.contains("claude") && !kinds.contains("codex"), "the pickers offer neither: {kinds:?}");
        assert!(drawn(cx, "provider-claude").is_none() && drawn(cx, "acct-default-claude").is_none(), "no Claude row in the list");
        assert!(drawn(cx, "available-claude").is_none(), "nothing auto-found is offered");
        assert!(drawn(cx, "provider-add").is_some(), "Add provider is the way in");
        api.accounts_use_default("claude", "Claude Code", "default").expect("the person added Claude");
        cx.update(|_, cx| cx.refresh_windows());
        redraw(cx);
        let kinds = cx.update(|_, cx| connected_kinds(cx));
        assert!(kinds.contains("claude") && !kinds.contains("codex"), "added: the pickers offer Claude, and only it: {kinds:?}");
        assert!(drawn(cx, "provider-claude").is_some(), "one Claude row in the list");
    }

    /// A CLI found whose sign-in is not known yet (or that has no status command) and no account: not in the pickers,
    /// not listed. Contract change (provider add flow, Nov 24): nothing is offered under Available to add; its tile in
    /// Add provider checks only it and starts no Connect until the person sets it up.
    #[gpui::test]
    fn a_found_cli_is_not_in_the_pickers_and_its_tile_checks_only_it(cx: &mut gpui::TestAppContext) {
        let (_api, cx) = rev_window(cx, "b7-found-add", "providers");
        let unknown = |kind: &str, name: &str| clis::Cli { kind: kind.into(), name: name.to_string().into(), path: Some(format!("/x/{kind}").into()), version: None, sign_in: clis::SignIn::Unknown, account: None, env: Vec::new(), cwd: None, install: None };
        cx.update(|_, cx| {
            clis::set(cx, vec![unknown("claude", "Claude Code"), unknown("codex", "Codex")]);
            cx.refresh_windows();
        });
        redraw(cx);
        let kinds = cx.update(|_, cx| connected_kinds(cx));
        assert!(!kinds.contains("claude") && !kinds.contains("codex"), "found, not added: no picker offers them: {kinds:?}");
        assert!(drawn(cx, "provider-claude").is_none(), "not in the providers list");
        assert!(drawn(cx, "providers-available-subhead:Available to add").is_none(), "no Available to add group");
        assert!(cx.debug_selectors().into_iter().all(|(n, _)| !n.starts_with("available-")), "no found CLI is offered on the page");
        click(cx, "provider-add");
        click(cx, "add-cli-claude");
        assert!(drawn(cx, "add-cli-claude:on").is_some(), "the tile is picked");
        assert_eq!(cx.update(|_, cx| checked_picks(cx)), ["claude"], "only the picked provider is checked");
        assert!(cx.update(|_, cx| cx.default_global::<Connecting>().0.is_empty()), "no Connect starts on a pick");
    }

    fn rev_window<'a>(cx: &'a mut gpui::TestAppContext, tag: &str, route: &str) -> (std::sync::Arc<nova_data::Api>, &'a mut gpui::VisualTestContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp(tag);
        let cli = |kind: &str, name: &str| clis::Cli { kind: kind.into(), name: name.to_string().into(), path: Some(format!("/x/{kind}").into()), version: None, sign_in: clis::SignIn::SignedIn, account: None, env: Vec::new(), cwd: None, install: None };
        cx.update(|cx| {
            nova_kit::init(cx);
            nova_data::install(booted, cx);
            clis::set(cx, vec![cli("claude", "Claude Code"), cli("codex", "Codex")]);
        });
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        nova_kit::motion::set_virtual_now(Some(std::time::Instant::now() + std::time::Duration::from_secs(5)));
        let r = route.to_string();
        let (_nova, cx) = cx.add_window_view(move |_, _| crate::Nova::new(nova_shell::Route::SettingsPage(r.into()), nova_shell::Chrome::Win));
        redraw(cx);
        (api, cx)
    }

    fn dialog_cli(cx: &mut gpui::VisualTestContext) -> Option<String> {
        cx.update(|_, cx| cx.default_global::<AddDialog>().cli.clone())
    }

    /// C5a: one Escape closes the dialog and wipes the half-typed key, as it does for every modal (the layer's Escape).
    #[gpui::test]
    fn rev1254_one_escape_in_the_key_field_closes_the_dialog(cx: &mut gpui::TestAppContext) {
        let _ = crate::pages::foundations::onboarding::tests::keys_in_a_test_profile();
        const KEY: &str = "placeholder-not-a-key-1254-escape";
        let (_api, cx) = rev_window(cx, "rev1254-escape", "providers");
        // Control: at step 1 (no field focused) one Escape closes the dialog.
        click(cx, "provider-add");
        cx.simulate_keystrokes("escape");
        redraw(cx);
        assert!(drawn(cx, "provider-add-dialog").is_none(), "control: Escape closes the dialog at step 0");
        let field = to_the_key_field(cx);
        assert!(cx.update(|w, cx| field.focus_handle(cx).is_focused(w)), "control: the key field has focus");
        field.update(cx, |f, cx| f.set_text(KEY, cx));
        cx.simulate_keystrokes("escape");
        redraw(cx);
        let after_one = drawn(cx, "provider-add-dialog").is_some();
        cx.simulate_keystrokes("escape");
        redraw(cx);
        let after_two = drawn(cx, "provider-add-dialog").is_some();
        let kept = !field.read_with(cx, |f, _| f.text().is_empty());
        assert!(!after_one, "one Escape in the key field leaves the dialog open (after two: open={after_two}, key still typed={kept})");
        nova_kit::motion::set_virtual_now(None);
    }

    /// C5b: the dialog's header x (607v took the Close pill's place) and choosing the CLI's own login each wipe
    /// the half-typed key in the dialog's field.
    #[gpui::test]
    fn rev1254_close_and_the_cli_option_wipe_the_typed_key(cx: &mut gpui::TestAppContext) {
        let _ = crate::pages::foundations::onboarding::tests::keys_in_a_test_profile();
        const KEY: &str = "placeholder-not-a-key-1254-close";
        let (_api, cx) = rev_window(cx, "rev1254-close", "providers");
        let field = to_the_key_field(cx);
        field.update(cx, |f, cx| f.set_text(KEY, cx));
        click(cx, "provider-add-dialog-close");
        assert!(drawn(cx, "provider-add-dialog").is_none(), "the header x closes the dialog");
        assert!(field.read_with(cx, |f, _| f.text().is_empty()), "closing wipes the field's buffer");
        assert!(cx.update(|_, cx| key_form(cx)).is_none() && dialog_cli(cx).is_none(), "closing resets the dialog");
        let field = to_the_key_field(cx);
        field.update(cx, |f, cx| f.set_text(KEY, cx));
        click(cx, "add-signin-cli:off");
        assert!(field.read_with(cx, |f, _| f.text().is_empty()), "the CLI option wipes the key field");
        assert!(drawn(cx, "add-key-field").is_none(), "and the field goes");
        nova_kit::motion::set_virtual_now(None);
    }

    /// C4: tab, newline and empty keys are refused, by Save key and by Return in the field; nothing is kept.
    #[gpui::test]
    fn rev1254_blank_keys_are_refused_by_save_and_by_return(cx: &mut gpui::TestAppContext) {
        let _ = crate::pages::foundations::onboarding::tests::keys_in_a_test_profile();
        let (api, cx) = rev_window(cx, "rev1254-blank", "providers");
        let field = to_the_key_field(cx);
        for blank in ["", "\t", " \t ", "\u{3000}"] {
            for by_return in [false, true] {
                field.update(cx, |f, cx| f.set_text(blank, cx));
                let before = raised().len();
                if by_return {
                    cx.update(|w, cx| w.focus(&field.focus_handle(cx), cx));
                    cx.simulate_keystrokes("enter");
                    redraw(cx);
                } else {
                    click(cx, "add-go:Connect");
                }
                let said = raised()[before..].join("\n");
                assert!(said.contains("Paste the API key first"), "{blank:?} (return {by_return}) refused with a message: {said:?}");
                assert!(api.accounts_list().unwrap().is_empty(), "{blank:?}: nothing kept");
                assert!(drawn(cx, "add-key-field").is_some(), "{blank:?}: the dialog stays on the key");
            }
        }
        nova_kit::motion::set_virtual_now(None);
    }

    /// C3, C9: a Codex key saved through the dialog reaches only its own account's spawn, in NOVA_PROXY_KEY; no
    /// account's argv carries it (the override names the variable); the dialog's state is reset; remove deletes it.
    #[gpui::test]
    fn rev1254_a_codex_key_reaches_only_its_env_and_never_argv(cx: &mut gpui::TestAppContext) {
        let (profile, _keys) = crate::pages::foundations::onboarding::tests::keys_in_a_test_profile();
        const KEY: &str = "placeholder-not-a-key-1254-codex";
        let held = |p: &std::path::Path| crate::pages::foundations::onboarding::tests::holding(p, KEY);
        let (api, cx) = rev_window(cx, "rev1254-codex", "providers");
        let claude = api.accounts_add("claude", "Work", NewAccount::CliSignIn).unwrap();
        let codex = api.accounts_add("codex", "Work", NewAccount::CliSignIn).unwrap();
        to_config(cx, "codex");
        click(cx, "add-signin-key:off");
        let field = cx.update(|_, cx| key_field("codex", cx)).expect("the Codex key field");
        field.update(cx, |f, cx| f.set_text(KEY, cx));
        click(cx, "add-go:Connect");
        assert!(drawn(cx, "provider-add-dialog").is_none(), "a kept key closes the dialog");
        assert!(dialog_cli(cx).is_none(), "the dialog's state is reset after the save");
        let rows = api.accounts_list().unwrap().into_iter().flat_map(|p| p.accounts).collect::<Vec<_>>();
        let row = rows.iter().find(|a| a.connected_as == ConnectedAs::ApiKey).expect("a key account");
        assert_eq!(row.provider, "codex");
        assert_eq!(held(&profile), 1, "the key is in the test vault");
        let data = cx.update(|_, cx| nova_data::data_dir(cx)).expect("the data folder");
        let db = nova_data::seq_accounts::Accounts::open(&data, data.join("no-home")).unwrap();
        let env = db.run_env(&row.id).unwrap();
        let carrying: Vec<&str> = env.env.iter().filter(|(_, v)| v.as_str() == KEY).map(|(k, _)| k.as_str()).collect();
        assert_eq!(carrying, ["NOVA_PROXY_KEY"]);
        for other in [&claude.id, &codex.id] {
            assert!(db.run_env(other).unwrap().env.iter().all(|(_, v)| !v.contains(KEY)), "{other} never gets the key");
        }
        for id in [&claude.id, &codex.id, &row.id] {
            let args = db.cli_args(id).unwrap();
            assert!(args.iter().all(|a| !a.contains(KEY)), "{id}'s argv never carries the key: {args:?}");
        }
        assert!(db.cli_args(&row.id).unwrap().iter().any(|a| a == "model_providers.openai_key.env_key=NOVA_PROXY_KEY"), "Codex is told the variable's name");
        // 607: Remove lives in the row's "..." menu now.
        click(cx, &format!("acct-menu-{}", row.id));
        click(cx, &format!("acct-{}-remove", row.id));
        assert_eq!(held(&profile), 0, "removing the account deletes the vault item");
        nova_kit::motion::set_virtual_now(None);
    }

    /// C10: with Anthropic's row open under the dialog, the dialog's key field is the only one drawn (the row's own
    /// key form is the same global, so the same field and a second Save key would draw behind the scrim).
    #[gpui::test]
    fn rev1254_the_key_field_is_drawn_once_with_the_row_open_beneath(cx: &mut gpui::TestAppContext) {
        let _ = crate::pages::foundations::onboarding::tests::keys_in_a_test_profile();
        let (_api, cx) = rev_window(cx, "rev1254-once", "providers/claude");
        assert!(drawn(cx, "acct-key-field-claude").is_none(), "control: no row key form before the dialog");
        let _field = to_the_key_field(cx);
        assert!(drawn(cx, "add-key-field").is_some(), "control: the dialog's field is drawn");
        assert!(drawn(cx, "acct-key-field-claude").is_none(), "the row beneath draws the dialog's field a second time, with its own Save key");
        nova_kit::motion::set_virtual_now(None);
    }

    /// R10n: T3 Code's per-provider switch sits on each set-up provider's own row. Off keeps the
    /// provider's accounts but marks its kind off for the pickers; on again takes the mark back.
    #[gpui::test]
    fn a_providers_row_switches_off_and_on_for_the_pickers(cx: &mut gpui::TestAppContext) {
        struct Card;
        impl gpui::Render for Card {
            fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                div().w(u(720.)).child(providers_split("codex", listed(sample()), window, cx))
            }
        }
        cx.update(nova_kit::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| Card);
        redraw(cx);
        let off = |cx: &mut gpui::VisualTestContext| cx.update(|_, cx| prefs(cx).off.contains("codex"));
        assert!(drawn(cx, "provider-claude-on").is_some(), "a closed provider's row draws its switch too");
        assert!(drawn(cx, "provider-gemini-on").is_none(), "control: nothing set up, no switch");
        assert!(drawn(cx, "provider-codex-on").is_some(), "the opened provider's switch");
        assert!(!off(cx), "control: on before the press");
        click(cx, "provider-codex-on");
        assert!(off(cx), "the press turns Codex off for the pickers");
        assert!(drawn(cx, "acct-state-acc_codex_personal").is_some(), "its account stays");
        click(cx, "provider-codex-on");
        assert!(!off(cx), "a second press turns it on again");
    }

    /// Still-open S6: on the person's data an opened provider has a Program path row with Change; the sample draws none
    /// (it has no programs to run).
    #[gpui::test]
    fn an_opened_provider_offers_a_program_path_on_the_persons_data(cx: &mut gpui::TestAppContext) {
        struct Card;
        impl gpui::Render for Card {
            fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                div().w(u(720.)).child(providers_split("codex", listed(sample()), window, cx))
            }
        }
        cx.update(nova_kit::theme::init);
        let (_v, vcx) = cx.add_window_view(|_, _| Card);
        redraw(vcx);
        assert!(drawn(vcx, "provider-codex-program").is_none(), "control: the sample has no program row");
        cx.executor().allow_parking();
        cx.update(|cx| nova_data::install(nova_data::testing::boot_temp("providers-program"), cx));
        let (_v, vcx) = cx.add_window_view(|_, _| Card);
        redraw(vcx);
        assert!(drawn(vcx, "provider-codex-program").is_some(), "the opened provider's Change");
        assert!(drawn(vcx, "provider-claude-program").is_none(), "a closed provider draws none");
    }

    /// A provider's name is never cut. In a narrow list a long build string ("v2026.07.23-e383d2b", Cursor's)
    /// gives way first: the name keeps the width it has with no version, and the version draws narrower than its text.
    #[gpui::test]
    fn a_long_version_gives_way_before_the_providers_name(cx: &mut gpui::TestAppContext) {
        struct List(f32);
        impl gpui::Render for List {
            fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                let it = |id: &str, version: Option<&str>| super::super::master_detail::Item {
                    id: id.into(),
                    lead: div().into_any_element(),
                    name: "Cursor Agent".into(),
                    version: version.map(|v| SharedString::from(v.to_string())),
                    status: None,
                    warn: false,
                    right: Some(div().w(u(36.)).h(u(20.)).into_any_element()),
                    selected: false,
                };
                let (bare, long) = (it("bare", None), it("long", Some("v2026.07.23-e383d2b")));
                div().w(u(self.0)).flex().flex_col().child(super::super::master_detail::item(bare, |_, _| {}, false, window, cx)).child(super::super::master_detail::item(long, |_, _| {}, true, window, cx))
            }
        }
        cx.update(nova_kit::theme::init);
        let (_wide, wcx) = cx.add_window_view(|_, _| List(900.));
        redraw(wcx);
        let full = drawn(wcx, "long-version:v2026.07.23-e383d2b").expect("the version is drawn").size.width;
        // Line two holds the version alone since it left the name's line (audit r1 607): 200 leaves it 88 of its 137.
        let (_narrow, ncx) = cx.add_window_view(|_, _| List(200.));
        redraw(ncx);
        let (bare, long) = (drawn(ncx, "bare-name").unwrap(), drawn(ncx, "long-name").unwrap());
        assert_eq!(long.size.width, bare.size.width, "the name keeps its whole width beside a long version");
        let cut = drawn(ncx, "long-version:v2026.07.23-e383d2b").expect("the version is drawn").size.width;
        assert!(cut < full, "the version gives way: {cut:?} drawn of {full:?}");
    }

    /// A provider list is the app's one list row: each item is the kit's row height whether it has one line or two, its
    /// logo floats in the kit's lead column, its name starts where every list row's title starts, and a state that needs
    /// the person reads as a glyph and its words.
    #[gpui::test]
    fn a_provider_item_is_the_kit_row(cx: &mut gpui::TestAppContext) {
        struct List;
        impl gpui::Render for List {
            fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                let it = |id: &str, status: Option<&str>| super::super::master_detail::Item {
                    id: id.into(),
                    lead: div().size(u(18.)).into_any_element(),
                    name: "Codex".into(),
                    version: status.map(|_| SharedString::from("v0.71.0")),
                    status: status.map(|s| SharedString::from(s.to_string())),
                    warn: status.is_some(),
                    right: Some(div().w(u(36.)).h(u(20.)).into_any_element()),
                    selected: false,
                };
                let (one, two) = (it("one", None), it("two", Some("Sign-in expired")));
                div().w(u(272.)).flex().flex_col().child(super::super::master_detail::item(one, |_, _| {}, false, window, cx)).child(super::super::master_detail::item(two, |_, _| {}, true, window, cx))
            }
        }
        cx.update(nova_kit::theme::init);
        let (_v, vcx) = cx.add_window_view(|_, _| List);
        redraw(vcx);
        let css = |p: gpui::Pixels| f32::from(p) / f32::from(u(1.));
        for id in ["one", "two"] {
            let row = drawn(vcx, Box::leak(id.to_string().into_boxed_str())).expect("the item");
            // The rule under a row that is not the last is drawn inside its height.
            assert_eq!(css(row.size.height), nova_kit::controls::ITEM_H, "{id}: the kit's row height");
            let lead = drawn(vcx, Box::leak(format!("{id}-lead").into_boxed_str())).expect("the lead");
            assert_eq!(css(lead.size.width), nova_kit::controls::LEAD, "{id}: the logo in the kit's lead column");
            let name = drawn(vcx, Box::leak(format!("{id}-name").into_boxed_str())).expect("the name");
            assert_eq!(css(name.origin.x - row.origin.x), nova_kit::controls::ITEM_TEXT_X, "{id}: the name where every row's title starts");
        }
        assert!(drawn(vcx, "two-status-glyph").is_some(), "a state that needs the person is a glyph and its words");
        assert!(drawn(vcx, "one-status-glyph").is_none(), "control: no state, no glyph");
    }

    /// An account shows its plan ("Max 20x") in the plan rank and never the word "Default": a CLI sign-in
    /// adopted as "Default" reads "<Provider> account", and the row's code draws no Default word (planted control).
    #[gpui::test]
    fn an_account_shows_its_plan_and_never_the_word_default(cx: &mut gpui::TestAppContext) {
        let p = sample().remove(0);
        assert_eq!(account_name(&p, &acct("default-claude", "claude", "Default", None, ConnectedAs::CliSignIn, true)), "Anthropic account");
        assert_eq!(account_name(&p, &acct("n", "claude", " ", None, ConnectedAs::CliSignIn, false)), "Anthropic account");
        assert_eq!(account_name(&p, &p.accounts[0]), "Work", "control: a given name stays");
        let says_default = |src: &str| src.contains("\"Default\"");
        let row = include_str!("providers.rs").split("fn account_row(").nth(1).unwrap().split("\n}\n").next().unwrap();
        assert!(!says_default(row), "the account row draws no Default word");
        assert!(says_default("label(\"Default\", Role::CAPTION, t.text3)"), "control: the scan finds a planted one");
        struct Card;
        impl gpui::Render for Card {
            fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                div().w(u(720.)).child(providers_split("claude", listed(sample()), window, cx))
            }
        }
        cx.update(nova_kit::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| Card);
        redraw(cx);
        let work = "acc_claude_work";
        assert!(drawn(cx, &format!("acct-plan-{work}:Max 20x")).is_some(), "the plan is the row's state");
        assert!(drawn(cx, &format!("acct-state-{work}:Plan(\"Max 20x\")")).is_some(), "and its one state");
    }

    /// The default account wears the crown where T3 marks its default (right after the
    /// name), and only one account of a provider does. A property of the set: every sample provider, every account.
    #[gpui::test]
    fn the_default_account_wears_the_crown_and_only_one_does(cx: &mut gpui::TestAppContext) {
        struct Card(String);
        impl gpui::Render for Card {
            fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                div().w(u(720.)).child(providers_split(&self.0, listed(sample()), window, cx))
            }
        }
        cx.update(nova_kit::theme::init);
        let mut seen = 0;
        for p in listed(sample()) {
            let (_v, vcx) = cx.add_window_view(|_, _| Card(p.kind.clone()));
            redraw(vcx);
            let crowned: Vec<&AccountRow> = p.accounts.iter().filter(|a| drawn(vcx, &format!("acct-crown-{}", a.id)).is_some()).collect();
            let defaults: Vec<&AccountRow> = p.accounts.iter().filter(|a| a.is_default).collect();
            assert_eq!(crowned.len(), defaults.len().min(1), "{}: one crown", p.kind);
            assert_eq!(crowned.first().map(|a| &a.id), defaults.first().map(|a| &a.id), "{}: on the default", p.kind);
            for a in crowned {
                let (crown, state) = (drawn(vcx, &format!("acct-crown-{}", a.id)).unwrap(), drawn(vcx, &format!("acct-state-{}", a.id)).unwrap());
                assert!(crown.right() < state.left(), "{}: the crown sits by the name, not with the state", a.id);
                seen += 1;
            }
        }
        assert!(seen >= 2, "control: the sample has defaults to crown ({seen})");
    }

    /// No radio or check marks a default any more (the crown does). A source scan of the page's code,
    /// with a planted control.
    #[test]
    fn no_radio_or_check_marks_a_default() {
        let marks = |src: &str| ["Pick::Radio", "Pick::Check", "pick_mark("].iter().any(|m| src.contains(m));
        let src = include_str!("providers.rs").split("#[cfg(test)]").next().unwrap();
        assert!(!marks(src), "a radio or check still marks a default on Providers");
        assert!(marks("card::pick_mark(card::Pick::Radio, a.is_default, cx)"), "control: the scan finds a planted radio");
    }

    /// 607: an account row is its name, the crown on the default, the plan as its state and one "..." menu
    /// holding Set as default (T3's place for it), Rename and Remove — no pill, toggle, pencil or trash on the row. The menu's items only
    /// draw in the full window (the popover is a window overlay), so the menu part boots one.
    #[gpui::test]
    fn an_account_row_has_one_default_control_and_one_more_menu(cx: &mut gpui::TestAppContext) {
        struct Card;
        impl gpui::Render for Card {
            fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                div().w(u(720.)).child(providers_split("claude", listed(sample()), window, cx))
            }
        }
        cx.update(nova_kit::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| Card);
        redraw(cx);
        let work = "acc_claude_work";
        for sel in [format!("acct-state-{work}"), format!("acct-menu-{work}"), format!("acct-plan-{work}:Max 20x")] {
            assert!(drawn(cx, &sel).is_some(), "{sel} drawn");
        }
        for sel in [
            format!("acct-default-{work}"),
            format!("acct-rename-{work}"),
            format!("acct-remove-{work}"),
            format!("acct-chip-{work}"),
        ] {
            assert!(drawn(cx, &sel).is_none(), "{sel}: the row's controls fold into the one menu");
        }
        let _ = _v;
        let (api, cx) = providers_window(&mut *cx, "prov-onemenu");
        let id = api.accounts_add("claude", "Work", NewAccount::CliSignIn).unwrap().id;
        cx.update(|_, cx| cx.refresh_windows());
        redraw(cx);
        // Accounts open under their provider: open Claude first.
        click(cx, "provider-claude");
        let second = api.accounts_add("claude", "Home", NewAccount::CliSignIn).unwrap().id;
        cx.update(|_, cx| cx.refresh_windows());
        redraw(cx);
        click(cx, &format!("acct-menu-{second}"));
        for sel in [format!("acct-{second}-default"), format!("acct-{second}-rename"), format!("acct-{second}-remove")] {
            assert!(drawn(cx, &sel).is_some(), "{sel} inside the one menu");
        }
        click(cx, &format!("acct-{second}-default"));
        let default = |cx: &mut gpui::VisualTestContext| api.accounts_list().unwrap().into_iter().flat_map(|p| p.accounts).find(|a| a.is_default).map(|a| a.id);
        assert_eq!(default(cx), Some(second.clone()), "Set as default makes it the default");
        redraw(cx);
        assert!(drawn(cx, &format!("acct-crown-{second}")).is_some() && drawn(cx, &format!("acct-crown-{id}")).is_none(), "the crown moves with it");
    }

    /// T3 Code's master–detail (contract change from Nov 17's fold-out): a row selects its provider and the
    /// detail beside the list shows that provider's accounts alone. Selecting another swaps the detail; selecting the
    /// same one again keeps it (nothing folds). The expired one's detail offers Sign in again.
    #[gpui::test]
    fn selecting_a_provider_shows_its_detail_alone(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::init);
        let (_v, cx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::SettingsPage("providers".into()), nova_shell::Chrome::Win));
        redraw(cx);
        assert!(drawn(cx, "provider-claude:selected").is_some(), "the first provider is selected on arrival");
        assert!(drawn(cx, "acct-acc_claude_work-trail").is_some() && drawn(cx, "acct-acc_claude_key-trail").is_some(), "its accounts are in the detail");
        assert!(drawn(cx, "acct-acc_codex_personal-trail").is_none(), "control: no other provider's");
        click(cx, "provider-codex");
        assert!(drawn(cx, "provider-codex:selected").is_some() && drawn(cx, "provider-claude:rest").is_some(), "the click moves the selection");
        assert!(drawn(cx, "acct-acc_claude_work-trail").is_none() && drawn(cx, "acct-acc_codex_personal-trail").is_some(), "the detail swaps");
        click(cx, "provider-codex");
        assert!(drawn(cx, "acct-acc_codex_personal-trail").is_some(), "a second click keeps it: nothing folds");
        assert!(drawn(cx, "provider-codex-signin").is_some(), "the expired account's Status offers Sign in again");
    }

    /// The detail is the selected provider's only: its head names it, and the list keeps every provider beside it.
    #[gpui::test]
    fn the_detail_names_the_selected_provider_beside_the_whole_list(cx: &mut gpui::TestAppContext) {
        struct Card(&'static str);
        impl gpui::Render for Card {
            fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                div().w(u(760.)).child(providers_split(self.0, listed(sample()), window, cx))
            }
        }
        cx.update(nova_kit::theme::init);
        let (_v, vcx) = cx.add_window_view(|_, _| Card(""));
        redraw(vcx);
        assert!(drawn(vcx, "provider-detail-head:Anthropic").is_some(), "no route: the first provider's detail");
        let (_v, vcx) = cx.add_window_view(|_, _| Card("cursor"));
        redraw(vcx);
        assert!(drawn(vcx, "provider-detail-head:Cursor").is_some(), "the route's provider");
        assert!(drawn(vcx, "acct-acc_cursor_personal-trail").is_some() && drawn(vcx, "acct-acc_claude_work-trail").is_none(), "its accounts only");
        for k in ["claude", "codex", "cursor"] {
            assert!(drawn(vcx, &format!("provider-{k}")).is_some(), "{k} stays in the list");
        }
        let (list, detail) = (drawn(vcx, "providers-card-list").unwrap(), drawn(vcx, "providers-card-detail").unwrap());
        if super::super::master_detail::stacks("providers-card", 0.) {
            assert!(list.bottom() <= detail.top() + gpui::px(1.), "a narrow column: the list over the detail");
        } else {
            assert!(list.right() <= detail.left() + gpui::px(1.), "master on the left, detail on the right");
            assert!(f32::from(detail.size.width) > f32::from(list.size.width), "the detail takes the room");
        }
    }

    /// The list holds what the person added (an account, a custom provider); a CLI found on this computer but not added
    /// (xAI in the sample) and a provider with nothing here (Gemini, OpenCode, Devin) are tiles in Add provider only.
    #[gpui::test]
    fn the_list_holds_what_is_set_up_and_add_provider_the_rest(cx: &mut gpui::TestAppContext) {
        struct Page;
        impl gpui::Render for Page {
            fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                div().w(u(760.)).child(providers_split("", sample(), window, cx))
            }
        }
        cx.update(nova_kit::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| Page);
        redraw(cx);
        let add_top = drawn(cx, "providers-add-item").expect("Add provider").top();
        for used in ["claude", "codex", "cursor"] {
            assert!(drawn(cx, &format!("provider-{used}")).is_some_and(|b| b.top() < add_top), "{used} (added) is listed above Add provider");
        }
        assert!(drawn(cx, "provider-grok").is_none(), "xAI (its CLI only, not added) is not in the list");
        // Contract change (provider add flow, Nov 24): nothing found on this computer is offered on the page; xAI is
        // only a tile in Add provider (asserted below), picked and checked by the person.
        assert!(drawn(cx, "available-grok").is_none(), "xAI is not offered under an Available to add group");
        for k in ["gemini", "opencode", "devin"] {
            assert!(drawn(cx, &format!("provider-{k}")).is_none(), "{k}: nothing set up, not listed");
        }
        assert!(drawn(cx, "available-gemini").is_none(), "Gemini CLI is not offered either");
        assert!(drawn(cx, "providers-add-item").is_some(), "Add provider closes the list");
        let tiles: Vec<String> = cx.update(|_, cx| add_tiles(cx).iter().map(|(p, _, _)| tile_id(p)).collect());
        for k in ["antigravity", "opencode", "devin", "grok"] {
            assert!(tiles.contains(&format!("add-cli-{k}")), "{k} is a tile in Add provider: {tiles:?}");
        }
        assert!(!tiles.contains(&"add-cli-gemini".to_string()), "Gemini CLI is no tile: {tiles:?}");
        assert!(tiles.contains(&"add-preset-OpenRouter".to_string()) && tiles.last().map(String::as_str) == Some("add-custom"), "the presets, then Custom last: {tiles:?}");
    }

    /// BRAND 6, one left edge per column (spacing pass, Nov 23): in a provider's detail the account rows and their
    /// hairlines keep the field rows' inset at both ends; they ran to the pane's edges.
    #[gpui::test]
    fn account_rows_keep_the_detail_field_rows_inset(cx: &mut gpui::TestAppContext) {
        struct Page;
        impl gpui::Render for Page {
            fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                div().w_full().child(providers_split("claude", listed(sample()), window, cx))
            }
        }
        cx.update(nova_kit::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| Page);
        cx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(900.)));
        redraw(cx);
        let field = drawn(cx, "provider-claude-status-row").expect("the Status field row");
        let ids: Vec<String> = sample().into_iter().find(|p| p.kind == "claude").expect("claude in the sample").accounts.iter().map(|a| a.id.clone()).collect();
        assert!(!ids.is_empty(), "control: the sample's claude has accounts");
        for id in ids {
            let row = drawn(cx, &format!("acct-{id}")).unwrap_or_else(|| panic!("account {id} drawn"));
            assert_eq!((row.left(), row.right()), (field.left(), field.right()), "account {id} keeps the field rows' inset");
            let (lead, title) = (drawn(cx, &format!("acct-{id}-lead")).expect("its mark"), drawn(cx, &format!("acct-{id}-text")).expect("its title"));
            assert_eq!(lead.left(), field.left(), "account {id}: the mark on the inset");
            assert!(title.left() >= lead.right(), "account {id}: the title clears its mark: {lead:?} {title:?}");
        }
    }

    /// Every list row's switch ends at one edge, a custom provider's too, at both widths.
    #[gpui::test]
    fn provider_rows_share_one_trailing_edge(cx: &mut gpui::TestAppContext) {
        struct Page;
        impl gpui::Render for Page {
            fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                let mut list = sample();
                list.push(Prov {
                    kind: "custom_or".into(),
                    accounts: vec![],
                    cli: false,
                    overrides: vec![],
                    custom: Some(Custom { name: "OpenRouter".into(), base_url: "https://openrouter.ai/api/v1".into(), state: "Key" }),
                });
                div().w_full().child(providers_split("claude", listed(list), window, cx))
            }
        }
        cx.update(nova_kit::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| Page);
        let switches = ["provider-claude-on", "provider-codex-on", "provider-cursor-on", "provider-custom_or-on"];
        for w in [1404., 1000.] {
            cx.simulate_resize(gpui::size(gpui::px(w), gpui::px(900.)));
            redraw(cx);
            let edges: Vec<f32> = switches.iter().map(|s| f32::from(drawn(cx, s).unwrap_or_else(|| panic!("{s} drawn at {w}px")).right())).collect();
            let (min, max) = edges.iter().fold((f32::MAX, f32::MIN), |(lo, hi), e| (lo.min(*e), hi.max(*e)));
            assert!(max - min <= 0.5, "{w}px: every switch ends at one edge: {edges:?}");
        }
    }

    /// Add account on a provider's detail opens Add provider at that provider's Config, a new instance beside its
    /// others: the stepper on 3 of 3, its own login chosen.
    #[gpui::test]
    fn add_account_opens_add_provider_at_that_providers_config(cx: &mut gpui::TestAppContext) {
        let (api, cx) = rev_window(cx, "prov-md-addacct", "providers/claude");
        // Claude Code added (B7: a found CLI has no detail until it is).
        api.accounts_add("claude", "Work", NewAccount::CliSignIn).unwrap();
        cx.update(|_, cx| cx.refresh_windows());
        redraw(cx);
        click(cx, "acct-add-claude");
        assert!(drawn(cx, "provider-add-dialog").is_some(), "the dialog opens");
        assert!(drawn(cx, "provider-add-stepper:3of3").is_some(), "on Connect");
        assert!(drawn(cx, "provider-add-step-0:done").is_some() && drawn(cx, "provider-add-step-1:done").is_some(), "Provider and Name are done");
        assert!(drawn(cx, "add-signin-cli:on").is_some(), "Claude Code's own login is chosen");
        assert_eq!(dialog_cli(cx).as_deref(), Some("claude"));
        nova_kit::motion::set_virtual_now(None);
    }

    /// A pasted-code sign-in continues on the account rows' left edge, not indented under them.
    #[gpui::test]
    fn the_pasted_code_row_starts_on_the_account_rows_left_edge(cx: &mut gpui::TestAppContext) {
        struct Page;
        impl gpui::Render for Page {
            fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                div().w_full().child(providers_split("claude", listed(sample()), window, cx))
            }
        }
        cx.update(nova_kit::theme::init);
        cx.update(|cx| cx.set_global(SampleCode(Some("claude".into()))));
        let (_v, cx) = cx.add_window_view(|_, _| Page);
        redraw(cx);
        let row = drawn(cx, "acct-acc_claude_work").expect("the account row");
        let field = drawn(cx, "connect-code-field-claude").expect("the pasted-code field");
        assert!((f32::from(field.left()) - f32::from(row.left())).abs() <= 0.5, "the field starts on the account row's left edge: {field:?} vs {row:?}");
    }

    /// 607c: a device code is two lines — the big code and Copy, then "Open sign-in page"; the URL never draws.
    #[gpui::test]
    fn the_connect_code_is_two_lines_with_the_url_hidden(cx: &mut gpui::TestAppContext) {
        struct Line(Connect);
        impl gpui::Render for Line {
            fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                div().w(u(720.)).child(connect_line("codex", &self.0, cx))
            }
        }
        cx.update(nova_kit::theme::init);
        let c = Connect::Code { url: "https://auth.openai.com/codex/device".into(), code: "ABCD-12345".into() };
        let (_v, cx) = cx.add_window_view(|_, _| Line(c));
        redraw(cx);
        let (code, copy, open) = (
            drawn(cx, "connect-code-codex").expect("the code"),
            drawn(cx, "connect-copy-codex").expect("Copy"),
            drawn(cx, "connect-open-codex").expect("the sign-in link"),
        );
        assert!(copy.bottom() <= open.top(), "Copy's line ends above the link's: two lines");
        assert!(open.top() >= code.top(), "the link sits under the code");
        assert!(f32::from(open.left()) <= f32::from(code.left()) + 1., "the link aligns under the code's left edge: {open:?} vs {code:?}");
    }

    /// 607f/607g: the add card keeps one primary (Add) and a quiet Cancel; while the browser sign-in waits
    /// the whole footer goes — the wait line carries a spinner and the only Cancel.
    #[test]
    fn the_add_card_keeps_one_primary_add_and_a_quiet_cancel() {
        assert_eq!(footer_controls(false, None), ["Cancel", "Add"]);
        assert_eq!(footer_controls(true, None), ["Sign in with browser", "Cancel", "Add"], "the browser link is a quiet line, not a third button");
        let waiting = BrowserSignIn::Waiting { state: "s".into() };
        assert!(footer_controls(true, Some(&waiting)).is_empty(), "no footer buttons while the browser is out");
    }

    /// 607g: the waiting row draws the spinner and Cancel on one line, and the footer hides Add.
    #[gpui::test]
    fn the_browser_wait_draws_a_spinner_and_cancel_on_one_row(cx: &mut gpui::TestAppContext) {
        struct Card;
        impl gpui::Render for Card {
            fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                div().w(u(720.)).child(providers_split("claude", listed(sample()), window, cx))
            }
        }
        cx.update(nova_kit::theme::init);
        cx.update(|cx| set_browsing("claude", Some(BrowserSignIn::Waiting { state: "st".into() }), cx));
        let (_v, cx) = cx.add_window_view(|_, _| Card);
        redraw(cx);
        for sel in ["oauth-spin-claude", "oauth-cancel-claude"] {
            assert!(drawn(cx, sel).is_some(), "{sel} drawn on the one waiting row");
        }
    }

    /// 607d: a provider with an account whose CLI is not on this computer says so in its row and offers Install in its
    /// Status, not an ordinary "Not connected".
    #[gpui::test]
    fn a_provider_without_its_cli_says_not_found_with_an_install(cx: &mut gpui::TestAppContext) {
        struct Card;
        impl gpui::Render for Card {
            fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                let mut list = sample();
                let o = list.iter_mut().find(|p| p.kind == "opencode").unwrap();
                o.accounts = vec![acct("acc_opencode", "opencode", "Personal", None, ConnectedAs::CliSignIn, true)];
                div().w(u(760.)).child(providers_split("opencode", listed(list), window, cx))
            }
        }
        cx.update(nova_kit::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| Card);
        redraw(cx);
        let list = sample();
        let find = |k: &str| list.iter().find(|p| p.kind == k).unwrap();
        assert_eq!(summary(find("opencode")).1, "OpenCode not found");
        assert!(summary(find("devin")).1.ends_with(" not found"), "Devin: {}", summary(find("devin")).1);
        assert_eq!(summary(find("grok")).1, "Not connected", "xAI's CLI is installed: 'not found' is a missing program only");
        assert!(drawn(cx, "provider-opencode-status:OpenCode not found").is_some(), "the row says the program is missing");
        assert!(drawn(cx, "provider-opencode-signin").is_some(), "its Status offers Install");
    }

    /// r2: an expired sign-in's Status offers Sign in again, the way a missing CLI's offers Install; a signed-in one's
    /// offers nothing.
    #[gpui::test]
    fn an_expired_providers_row_offers_sign_in(cx: &mut gpui::TestAppContext) {
        struct Card(&'static str);
        impl gpui::Render for Card {
            fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                div().w(u(760.)).child(providers_split(self.0, listed(sample()), window, cx))
            }
        }
        cx.update(nova_kit::theme::init);
        let (_v, vcx) = cx.add_window_view(|_, _| Card("codex"));
        redraw(vcx);
        assert!(drawn(vcx, "provider-codex-signin").is_some(), "OpenAI's only account is expired: its Status offers Sign in again");
        let (_v, vcx) = cx.add_window_view(|_, _| Card("claude"));
        redraw(vcx);
        assert!(drawn(vcx, "provider-claude-status-row").is_some() && drawn(vcx, "provider-claude-signin").is_none(), "signed-in Anthropic's offers none");
    }

    /// 607e: a preset's note under the grid reads as plain words, never the raw URL.
    #[gpui::test]
    fn a_preset_row_says_plain_words_not_a_url(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let notes: Vec<String> = cx.update(|cx| ["OpenRouter", "Ollama", "LM Studio"].iter().map(|n| pick_note(&AddPick::Card(Some(n)), cx)).collect());
        assert!(notes[0].starts_with("Many models, one key") && notes[1].starts_with("Local, running") && notes[2].starts_with("Local, running"), "{notes:?}");
        assert!(notes.iter().all(|n| !n.contains("http") && !n.contains("localhost")), "no URL: {notes:?}");
    }

    /// 607v/607e: the provider dialog closes on its header x; no floating Close pill anywhere on it. Contract change:
    /// no password sentence under the sign-in options; each option already says what it bills.
    #[gpui::test]
    fn the_provider_dialog_closes_on_a_header_x_not_a_close_pill(cx: &mut gpui::TestAppContext) {
        let (_api, cx) = providers_window(cx, "ui6a-dialog");
        to_config(cx, "claude");
        assert!(drawn(cx, "provider-add-dialog").is_some(), "the dialog is open at Config");
        assert!(drawn(cx, "provider-add-dialog-close").is_some(), "a header x closes it");
        assert!(drawn(cx, crate::pages::modal::CLOSE).is_none(), "no floating Close pill");
        assert!(drawn(cx, "add-signin-cli:on").is_some(), "control: the sign-in options are drawn");
        assert!(
            drawn(cx, "add-signin-note:Uses your Claude plan. Nova never sees your password.").is_none(),
            "no password sentence under them"
        );
        click(cx, "provider-add-dialog-close");
        assert!(drawn(cx, "provider-add-dialog").is_none(), "the x closes the dialog");
        nova_kit::motion::set_virtual_now(None);
    }

    /// The picked provider leads Name and Connect (one-click setup and manual) with its own logo, 24 square;
    /// an endpoint without a logo of its own (LM Studio, Custom) draws none.
    #[gpui::test]
    fn the_picked_providers_logo_leads_name_and_connect(cx: &mut gpui::TestAppContext) {
        let (_api, cx) = providers_window(cx, "picked-logo");
        click(cx, "provider-add");
        let go = |cx: &mut gpui::VisualTestContext, pick: AddPick, step: usize, setup: bool| {
            cx.update(|window, cx| {
                pick_tile(pick, cx);
                cx.default_global::<AddDialog>().setup = setup;
                go_step(step, window, cx);
            });
            redraw(cx);
        };
        let cli = |k: &str| AddPick::Cli(k.to_string());
        let cases = [("claude", cli("claude")), ("codex", cli("codex")), ("antigravity", cli("antigravity")), ("openrouter", AddPick::Card(Some("OpenRouter"))), ("ollama", AddPick::Card(Some("Ollama")))];
        for (logo, pick) in cases {
            for (step, setup) in [(1, true), (2, true), (2, false)] {
                go(cx, pick.clone(), step, setup);
                let sel = format!("add-picked-logo:{logo}");
                let mark = drawn(cx, &sel).unwrap_or_else(|| panic!("{sel} at step {step}, setup {setup}"));
                assert_eq!((mark.size.width, mark.size.height), (gpui::px(24.), gpui::px(24.)), "{logo}: the 24 mark");
                let name = drawn(cx, "add-picked-name").expect("the name beside it");
                assert!((f32::from(name.left() - mark.right()) - 12.).abs() < 0.5, "{logo}: 12 from the mark to the name");
                assert!((f32::from(name.center().y - mark.center().y)).abs() <= 1., "{logo}: one line");
            }
        }
        for pick in [AddPick::Card(Some("LM Studio")), AddPick::Card(None)] {
            go(cx, pick, 2, true);
            assert!(drawn(cx, "add-picked-name").is_none(), "no logo, no identity block");
        }
        go(cx, cli("claude"), 0, true);
        assert!(drawn(cx, "add-picked-name").is_none(), "step 0's tiles already carry the logos");
    }

    /// The two ways in lead with a 16 mark each (the CLI's logo, a key), on one edge, and neither label
    /// is cut.
    #[gpui::test]
    fn the_sign_in_options_lead_with_a_logo_and_a_key(cx: &mut gpui::TestAppContext) {
        // The hint's size in `card::option_row_lead`.
        const HINT: f32 = 13.0;
        let (_api, cx) = providers_window(cx, "signin-leads");
        for kind in ["claude", "codex"] {
            to_config(cx, kind);
            let (logo, key) = (drawn(cx, "add-signin-cli-logo").expect("the CLI's logo"), drawn(cx, "add-signin-key-icon").expect("the key"));
            let sixteen = gpui::size(gpui::px(16.), gpui::px(16.));
            assert_eq!((logo.size, key.size), (sixteen, sixteen), "{kind}");
            assert_eq!(logo.left(), key.left(), "{kind}: the two rows align");
            for (row, text, hint) in [("add-signin-cli:on", format!("{} login", cli_name(kind)), "Your plan"), ("add-signin-key:off", "API key".to_string(), "Billed per use")] {
                let row = drawn(cx, row).expect("the option row");
                // Padding 10 each side, the radio 16, the mark 16 and three 12 gaps around them and the label.
                let need = cx.update(|w, _| 20. + 16. + 16. + 36. + nova_kit::typeface::text_width(&text, Role::BODY, w) + nova_kit::typeface::text_width(hint, Role { size: HINT, ..Role::SECONDARY }, w));
                assert!(f32::from(row.size.width) >= need, "{kind}: {text} is whole: {:?} for {need}", row.size.width);
            }
            click(cx, "provider-add-dialog-close");
        }
    }

    /// The Add provider feet are the decision row (60:40 for two, 40:40:60 for three, quiet ones equal),
    /// and a long primary stays whole beside two quiet actions, in a narrower dialog too.
    #[gpui::test]
    fn the_add_dialog_foot_splits_sixty_forty_without_clipping(cx: &mut gpui::TestAppContext) {
        use super::super::master_detail::{dialog_foot, DETAIL_PAD, DIALOG_W};
        struct Foot(f32, usize, &'static str);
        impl gpui::Render for Foot {
            fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                let cancel = foot_button("add-cancel", "Cancel", ButtonKind::Quiet, |_, _| {});
                let manual = foot_button("add-manual", "More options", ButtonKind::Quiet, |_, _| {});
                let go = foot_primary("add-continue", self.2, true, |_, _| {});
                let acts = match self.1 {
                    2 => vec![cancel, go],
                    3 => vec![cancel, manual, go],
                    _ => vec![cancel, manual],
                };
                div().w(u(self.0)).child(dialog_foot(acts, cx))
            }
        }
        cx.update(nova_kit::theme::init);
        // The test font is wider than Inter, so the long label is read for clipping and a shorter one for the split.
        for (width, label) in [(DIALOG_W, "Continue with Claude"), (DIALOG_W, "Continue with Antigravity"), (580., "Continue with Antigravity")] {
            for count in [1, 2, 3] {
                let (_v, vcx) = cx.add_window_view(|_, _| Foot(width, count, label));
                redraw(vcx);
                let cells: Vec<(&str, &str)> = match count {
                    2 => vec![("add-cancel", "Cancel"), ("add-continue", label)],
                    3 => vec![("add-cancel", "Cancel"), ("add-manual", "More options"), ("add-continue", label)],
                    _ => vec![("add-cancel", "Cancel"), ("add-manual", "More options")],
                };
                let got: Vec<f32> = cells.iter().map(|(sel, _)| f32::from(drawn(vcx, sel).expect(sel).size.width)).collect();
                for ((sel, text), w) in cells.iter().zip(&got) {
                    let need = vcx.update(|win, _| nova_kit::typeface::text_width(text, Role { size: nova_kit::controls::PillSize::Medium.text(), ..Role::CONTROL }, win)) + 2. * nova_kit::controls::PillSize::Medium.padding();
                    assert!(*w >= need - 0.5, "{width}, {count}: {sel} is clipped: {w} for {need}");
                    assert!(drawn(vcx, sel).unwrap().right() <= gpui::px(width - DETAIL_PAD + 0.5), "{width}, {count}: {sel} stays in the foot");
                }
                let filled: f32 = got.iter().sum::<f32>() + nova_kit::controls::card::PILL_GAP * (got.len() - 1) as f32;
                assert!((filled - (width - 2. * DETAIL_PAD)).abs() < 1., "{width}, {count}: the cells fill the row: {got:?}");
                if label == "Continue with Claude" {
                    match count {
                        2 => assert!((got[1] / got[0] - 1.5).abs() < 0.02, "60:40: {got:?}"),
                        3 => assert!((got[0] - got[1]).abs() < 1. && (got[2] / got[0] - 1.5).abs() < 0.02, "40:40:60: {got:?}"),
                        _ => assert!((got[0] - got[1]).abs() < 1., "no primary, equal: {got:?}"),
                    }
                }
            }
        }
    }

    /// The tallest step (Connect with the API key) fits the 720 x 480 minimum window: the body gives way and scrolls,
    /// the head and the foot stay whole.
    #[gpui::test]
    fn the_add_dialog_fits_the_minimum_window(cx: &mut gpui::TestAppContext) {
        let (_api, cx) = providers_window(cx, "min-window");
        cx.simulate_resize(gpui::size(gpui::px(720.), gpui::px(480.)));
        redraw(cx);
        to_the_key_field(cx);
        let dialog = drawn(cx, "provider-add-dialog").expect("the dialog");
        assert!(dialog.top() >= gpui::px(0.) && dialog.bottom() <= gpui::px(480.), "inside the window: {dialog:?}");
        for part in ["provider-add-dialog-close", "add-back", "add-go"] {
            let p = drawn(cx, part).unwrap_or_else(|| panic!("{part} drawn"));
            assert!(p.top() >= dialog.top() && p.bottom() <= dialog.bottom(), "{part} {p:?} whole in {dialog:?}");
        }
        assert_eq!(drawn(cx, "add-go").unwrap().size.height, gpui::px(nova_kit::controls::card::PILL_H), "the foot never squeezes");
    }

    /// The program row says which program runs, in words: never "From PATH".
    #[test]
    fn the_program_row_names_the_found_program_or_says_none_was_found() {
        use std::path::Path;
        let home = Some(Path::new("/Users/jo"));
        assert_eq!(program_sub(None, Some(Path::new("/Users/jo/.local/bin/claude")), home), "~/.local/bin/claude (found automatically)");
        assert_eq!(program_sub(None, Some(Path::new("/opt/homebrew/bin/codex")), home), "/opt/homebrew/bin/codex (found automatically)");
        assert_eq!(program_sub(Some("/Users/jo/bin/claude"), Some(Path::new("/x/claude")), home), "~/bin/claude", "a chosen path wins");
        assert_eq!(program_sub(None, None, home), "Not found on this computer");
        assert_eq!(program_sub(None, Some(Path::new("/Users/joe/claude")), home), "/Users/joe/claude (found automatically)", "only the home folder itself shortens");
    }

    /// "Starting the sign-in" lost the bottom of its g. The status clip reaches past the
    /// label's line box by INK_OVERHANG on both sides, on the connect line and the browser-wait line.
    #[gpui::test]
    fn the_connect_status_words_keep_their_descenders(cx: &mut gpui::TestAppContext) {
        struct Both(Connect);
        impl gpui::Render for Both {
            fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                div().w(u(720.)).child(connect_line("codex", &self.0, cx)).child(providers_split("claude", listed(sample()), window, cx))
            }
        }
        cx.update(nova_kit::theme::init);
        cx.update(|cx| set_browsing("claude", Some(BrowserSignIn::Waiting { state: "st".into() }), cx));
        let (_v, cx) = cx.add_window_view(|_, _| Both(Connect::Starting));
        redraw(cx);
        let o = nova_kit::typeface::INK_OVERHANG - 0.5;
        for sel in ["connect-words-codex", "oauth-words-claude"] {
            let text = drawn(cx, sel).unwrap_or_else(|| panic!("{sel} drawn"));
            let clip = drawn(cx, &format!("{sel}-clip")).unwrap_or_else(|| panic!("{sel}-clip drawn"));
            assert!(f32::from(clip.top()) <= f32::from(text.top()) - o, "{sel}: room above the ink: {clip:?} vs {text:?}");
            assert!(f32::from(clip.bottom()) >= f32::from(text.bottom()) + o, "{sel}: room for descenders: {clip:?} vs {text:?}");
        }
    }

    /// Add provider never leaves Settings. Opened from the Settings sheet, the dialog stacks over the
    /// sheet; closing it (the x, or Escape) returns to the same sheet on the same page, and the screen under the
    /// sheet never changes.
    #[gpui::test]
    fn add_provider_never_leaves_the_settings_sheet(cx: &mut gpui::TestAppContext) {
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("provb-stay");
        cx.update(|cx| {
            nova_kit::init(cx);
            nova_data::install(booted, cx);
        });
        nova_kit::motion::set_virtual_now(Some(std::time::Instant::now() + std::time::Duration::from_secs(5)));
        let (nova, cx) = cx.add_window_view(|_, _| {
            let mut v = crate::Nova::new(nova_shell::Route::SettingsPage("providers".into()), nova_shell::Chrome::Win);
            v.settings_sheet = true;
            v
        });
        redraw(cx);
        let route = |cx: &mut gpui::VisualTestContext| nova.read_with(cx, |n, _| n.route.clone());
        let under = route(cx);
        assert!(drawn(cx, "settings-sheet").is_some(), "control: the sheet is open on Providers");
        for close in ["x", "escape"] {
            click(cx, "provider-add");
            assert!(drawn(cx, "provider-add-dialog").is_some(), "{close}: Add provider opens its dialog");
            assert!(drawn(cx, "settings-sheet").is_some(), "{close}: the sheet stays under the dialog");
            assert_eq!(route(cx), under, "{close}: the screen under the sheet is unchanged");
            if close == "x" {
                click(cx, "provider-add-dialog-close");
            } else {
                cx.simulate_keystrokes("escape");
                redraw(cx);
            }
            assert!(drawn(cx, "provider-add-dialog").is_none(), "{close}: the dialog closes");
            assert!(drawn(cx, "settings-sheet").is_some(), "{close}: back on the sheet, not the app");
            assert_eq!(cx.update(|_, cx| super::super::sheet::shown(cx)).as_deref(), Some("providers"), "{close}: on the same page");
            assert!(drawn(cx, "provider-add").is_some(), "{close}: Providers is drawn again");
            assert_eq!(route(cx), under, "{close}: the screen under the sheet is unchanged");
        }
        nova_kit::motion::set_virtual_now(None);
    }

    /// The list's lines hold five distinct ranks: no two of name, state, version, section name and row
    /// action share size, weight, face and ink, in light and in dark (derived from the ranks the list draws with).
    #[test]
    fn provider_lines_hold_five_distinct_ranks() {
        use super::super::master_detail::{Rank, ACTION_RANK, NAME_RANK, SECTION_RANK, STATE_RANK, VERSION_RANK};
        let ranks: [(&str, &Rank); 5] = [("name", &NAME_RANK), ("state", &STATE_RANK), ("version", &VERSION_RANK), ("section", &SECTION_RANK), ("action", &ACTION_RANK)];
        for t in [nova_kit::Theme::light(), nova_kit::Theme::dark()] {
            let key = |r: &Rank| (r.0.size.to_bits(), r.0.weight.0.to_bits(), r.0.mono, format!("{:?}", (r.1)(&t)));
            for (i, (a, ra)) in ranks.iter().enumerate() {
                for (b, rb) in &ranks[i + 1..] {
                    assert_ne!(key(ra), key(rb), "{a} and {b} share one rank");
                }
            }
        }
        // Control: the same comparison catches a planted duplicate (the name drawn as the action was).
        let t = nova_kit::Theme::light();
        let planted = Rank(Role::NAME, |t| t.text1);
        assert_eq!((planted.0.size, planted.0.weight, (planted.1)(&t)), (ACTION_RANK.0.size, ACTION_RANK.0.weight, (ACTION_RANK.1)(&t)));
    }

    /// Gemini CLI is listed nowhere: not in Providers (listed or available), its add tiles, the model
    /// menu's providers (what `connected_kinds` reads) or the usage series. Derived over every list the page draws from.
    #[gpui::test]
    fn gemini_cli_is_listed_nowhere(cx: &mut gpui::TestAppContext) {
        cx.update(nova_kit::theme::init);
        let gemini = || vec![ProviderAccounts { provider: "gemini".into(), accounts: vec![acct("g", "gemini", "Me", None, ConnectedAs::CliSignIn, true)], overrides: vec![] }];
        let all = merge(gemini(), &["gemini".into(), "claude".into()]);
        assert!(!all.iter().any(|p| p.kind == "gemini"), "merge");
        assert!(!sample().iter().any(|p| p.kind == "gemini"), "the sample");
        assert!(!available(&all).contains(&"gemini".to_string()) && !listed(all.clone()).iter().any(|p| p.kind == "gemini"), "listed and available");
        assert!(!POPULAR.contains(&"gemini"), "featured");
        let (tiles, kinds) = cx.update(|cx| (add_tiles(cx).iter().map(|(p, _, _)| tile_id(p)).collect::<Vec<_>>(), connected_kinds(cx)));
        assert!(!tiles.contains(&"add-cli-gemini".to_string()), "add tiles: {tiles:?}");
        assert!(!kinds.contains("gemini"), "the model menu's providers: {kinds:?}");
        let now = 1_000_000_000;
        let read = |p: &str| crate::pages::home::limits::AccountLimits { provider: p.into(), ..crate::pages::home::limits::sample(now)[0].clone() };
        let usage = crate::pages::home::limits::accounts(true, &[read("gemini"), read("claude")], now);
        assert_eq!(usage.iter().map(|a| a.provider.as_str()).collect::<Vec<_>>(), ["claude"], "usage drops Gemini CLI, keeps the rest");
        assert!(!crate::pages::home::limits::sample(now).iter().any(|a| a.provider == "gemini"), "the usage sample");
        // The Agents and Pilots samples (Backend sweep, Nov 24): Antigravity is the Google agent there too.
        use super::super::data::{AGENTS, SAMPLE_AGENTS};
        assert!(!AGENTS.iter().any(|a| a.name.contains("Gemini CLI")) && !SAMPLE_AGENTS.iter().any(|a| a.0 == "gemini"), "the agent samples");
        assert!(AGENTS.iter().any(|a| a.name == "Antigravity") && SAMPLE_AGENTS.iter().any(|a| a.0 == "antigravity"), "control: Google's agent is there");
        // Control: the filter is what drops it (an unretired kind with the same shape stays).
        assert!(retired("gemini") && !retired("antigravity"));
    }

    /// A provider's update is one small "Update" button (not an icon), shimmering "Updating" while it runs,
    /// and gone once the new version is read.
    #[gpui::test]
    fn update_is_one_button_and_leaves_when_the_version_lands(cx: &mut gpui::TestAppContext) {
        struct Card;
        impl gpui::Render for Card {
            fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                div().w(u(760.)).child(providers_split("claude", listed(sample()), window, cx))
            }
        }
        cx.update(nova_kit::theme::init);
        // Claude at 2.0.3 with 2.1.300 out, then at 2.1.300 (the sample's latest releases).
        let stage = |v: &'static str, cx: &mut App| {
            let (mut list, latest) = super::super::developer::sample_agents();
            list.iter_mut().filter(|c| c.kind == "claude").for_each(|c| c.version = Some(v.into()));
            clis::set(cx, list).update(cx, |c, _| c.latest = latest);
        };
        cx.update(|cx| stage("2.0.3", cx));
        let (_v, cx) = cx.add_window_view(|_, _| Card);
        redraw(cx);
        let states = |cx: &mut gpui::VisualTestContext| ["Update", "Updating"].into_iter().filter(|w| drawn(cx, &format!("provider-claude-update:{w}")).is_some()).collect::<Vec<_>>();
        assert_eq!(states(cx), ["Update"], "Claude is behind: one Update");
        cx.update(|_, cx| super::super::developer::set_update_run("claude", Some(super::super::developer::UpdateRun::Updating), cx));
        redraw(cx);
        assert_eq!(states(cx), ["Updating"], "pressed, the word shimmers Updating");
        cx.update(|_, cx| {
            super::super::developer::set_update_run("claude", None, cx);
            stage("2.1.300", cx);
        });
        redraw(cx);
        assert!(states(cx).is_empty(), "the new version landed: the button leaves");
        assert!(drawn(cx, "provider-claude-version:v2.1.300").is_some(), "and the head names the new version");
    }

    /// Models are a dropdown: a provider's default model is chosen from a Select; a pick
    /// makes that model the first the model menu offers (the person's order).
    #[gpui::test]
    fn models_are_chosen_from_a_select(cx: &mut gpui::TestAppContext) {
        struct Card;
        impl gpui::Render for Card {
            fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                div().w(u(760.)).child(providers_split("claude", listed(sample()), window, cx))
            }
        }
        cx.update(nova_kit::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| Card);
        redraw(cx);
        let [first, second, ..] = model_sample("claude") else { panic!("the sample has two models") };
        let (a, b) = (model_display(first), model_display(second));
        assert!(drawn(cx, &format!("models-claude-default:{a}")).is_some(), "the Select shows the first model");
        cx.update(|_, cx| make_default("claude", &b, cx));
        redraw(cx);
        assert!(drawn(cx, &format!("models-claude-default:{b}")).is_some(), "a pick shows in the Select");
        assert_eq!(cx.update(|_, cx| prefs(cx).order.first().cloned()), Some(second.to_string()), "and leads the order the menu ranks by");
    }

    /// "Shown in the model menu" is a Select of checked rows under Default model. It reads the
    /// shown models' names (was: how many); a row's pick unchecks (hides) or checks (shows) that model, and the menu
    /// stays open.
    #[gpui::test]
    fn the_models_the_menu_shows_are_the_checked_rows_of_a_select(cx: &mut gpui::TestAppContext) {
        struct Card;
        impl gpui::Render for Card {
            fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                div().w(u(760.)).child(providers_split("claude", listed(sample()), window, cx))
            }
        }
        cx.update(nova_kit::theme::init);
        let (_v, cx) = cx.add_window_view(|_, _| Card);
        redraw(cx);
        let n = cx.update(|_, cx| ordered_models("claude", cx).len());
        assert!(n >= 2, "the sample lists two models or more");
        assert!(drawn(cx, "models-claude-shown-row").is_some(), "the row sits under Default model");
        let value = |cx: &mut gpui::VisualTestContext, hidden: Option<usize>| {
            let names: Vec<SharedString> = cx.update(|_, cx| ordered_models("claude", cx)).into_iter().enumerate().filter(|(i, _)| Some(*i) != hidden).map(|(_, m)| m.1).collect();
            cx.update(|window, _| shown_value(&names, n, super::super::ui::value_room(DEFAULT_SELECT_W), |v| nova_kit::typeface::text_width(v, Role::SECONDARY, window)))
        };
        let all = value(cx, None);
        assert!(!all.contains(" of ") && drawn(cx, &format!("models-claude-shown:{all}")).is_some(), "every model is shown at first, by name: {all}");
        let second = cx.update(|_, cx| ordered_models("claude", cx)[1].0.clone());
        cx.update(|_, cx| flip_nth("claude", 1, true, cx));
        redraw(cx);
        assert!(cx.update(|_, cx| prefs(cx).hidden.contains(&second)), "an unchecked row hides its model");
        let less = value(cx, Some(1));
        assert!(less != all && drawn(cx, &format!("models-claude-shown:{less}")).is_some(), "the Select leaves it out: {less}");
        cx.update(|_, cx| flip_nth("claude", 1, true, cx));
        redraw(cx);
        assert!(!cx.update(|_, cx| prefs(cx).hidden.contains(&second)), "checked again, it shows");
        // The menu's rows: a check on the shown ones, and a pick flips that row's check in place.
        let mut rows = crate::pages::home::ui::checklist_entries(&[("A".into(), true), ("B".into(), false)]);
        assert_eq!(crate::pages::home::ui::flip_check(&mut rows, 1), Some(true), "B is checked");
        assert_eq!(crate::pages::home::ui::flip_check(&mut rows, 0), Some(false), "A is unchecked");
        let leads: Vec<bool> = rows.iter().map(|e| matches!(e, nova_kit::overlays::MenuEntry::Item(i) if i.lead != nova_kit::overlays::Lead::None)).collect();
        assert_eq!(leads, [false, true]);
    }

    /// A provider's name never clips and its version gives way first, at 320, 480 and 736 with the longest
    /// real version (Cursor's build string), and the state beside the version stays whole; the list cuts the version at its
    /// first hyphen, the detail keeps it whole.
    #[gpui::test]
    fn a_provider_name_never_clips_and_the_version_clips_first(cx: &mut gpui::TestAppContext) {
        struct Card(f32);
        impl gpui::Render for Card {
            fn render(&mut self, window: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
                div().w(u(self.0)).child(providers_split("cursor", listed(sample()), window, cx))
            }
        }
        assert_eq!(short_version("2026.07.23-e383d2b"), "2026.07.23");
        assert_eq!(short_version("1.4.0+build.7"), "1.4.0");
        assert_eq!(short_version("0.50.0"), "0.50.0", "control: a plain version stays");
        cx.update(nova_kit::theme::init);
        let (mut names, mut states) = (Vec::new(), Vec::new());
        for w in [320., 480., 736.] {
            cx.update(|cx| {
                let (mut list, _) = super::super::developer::sample_agents();
                list.iter_mut().filter(|c| c.kind == "cursor").for_each(|c| c.version = Some("2026.07.23-e383d2b".into()));
                clis::set(cx, list);
            });
            let (_v, vcx) = cx.add_window_view(|_, _| Card(w));
            redraw(vcx);
            let name = drawn(vcx, "provider-cursor-name").expect("the name");
            let version = drawn(vcx, "provider-cursor-version:v2026.07.23").expect("the list's cut version");
            assert!(version.top() > name.top(), "{w}: the version sits on line two, not the name's line");
            names.push(name.size.width);
            states.push(drawn(vcx, "provider-cursor-status:Signed in | Pro").expect("the state").size.width);
            assert!(drawn(vcx, "provider-cursor-version:v2026.07.23-e383d2b").is_some(), "{w}: the detail's head keeps it whole");
        }
        assert!(names.windows(2).all(|p| p[0] == p[1]), "the name keeps one width at every width: {names:?}");
        // The state stays whole too (607-p1 read "Max 2" and "Prc"): only the version gives way.
        assert!(states.windows(2).all(|p| p[0] == p[1]), "the state keeps one width at every width: {states:?}");
    }
}

#[cfg(test)]
mod env_tests {
    /// Add variable reads `NAME=value` (the value may hold `=`); a secret row never draws its value.
    #[test]
    fn the_env_rows_read_name_equals_value_and_never_draw_a_secret() {
        assert_eq!(super::env_entry(" API_BASE = https://x/?a=b"), Some(("API_BASE".into(), " https://x/?a=b".into())));
        assert_eq!(super::env_entry("no equals"), None);
        assert_eq!(super::env_entry("=v"), None);
        assert_eq!(super::env_sub(true, Some("sk-x")), "Secret, kept in your keychain");
        assert_eq!(super::env_sub(false, Some("https://x")), "https://x");
    }
}
