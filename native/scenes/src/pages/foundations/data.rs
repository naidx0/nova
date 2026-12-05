//! Fixture view models for the foundations overlays (SCREENS 002 to 013). Each list comes from one
//! function so switching to the seq-shell API is one change per list (GAPS.md: `palette_query`,
//! `search`, `notifications_list`, `workspaces_list`, `detect_agents`, `sandboxes_list`, `list_models`).

use gpui::{Hsla, SharedString};
use nova_kit::icons::Mark;
use nova_kit::overlays::Lead;
use nova_shell::Route;

/// A shortcut label for the platform: "⌘N" on macOS, "Ctrl+N" elsewhere (the kit's one helper).
pub fn shortcut(key: &str, mac: bool) -> SharedString {
    nova_kit::keys::format(&format!("cmd-{}", key.to_lowercase()), mac).into()
}

/// What picking a palette or search row does.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Go(Route),
    Notifications,
    Workspaces,
    Onboarding,
    ToggleTheme,
    /// Switch to the workspace at this index of `workspaces()`.
    Switch(usize),
    /// The New workspace sheet.
    NewWorkspace,
    FinishOnboarding,
    /// Mission Control's Needs you (1048: what waits with no thread to open).
    Needs,
    /// Mission Control with its New ticket sheet open.
    NewTicket,
    /// Back and forward through where the person has been (#1234).
    Back,
    Forward,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub group: &'static str,
    pub lead: Lead,
    pub text: SharedString,
    pub meta: Option<SharedString>,
    pub act: Act,
    /// Shown with an empty query (006); the rest appear only when the query matches.
    pub pinned: bool,
}

fn cmd(group: &'static str, lead: Lead, text: &str, meta: Option<SharedString>, act: Act, pinned: bool) -> Command {
    Command { group, lead, text: text.to_string().into(), meta, act, pinned }
}

/// The palette's commands (006 shows the pinned ones in this order).
pub fn commands(mac: bool) -> Vec<Command> {
    use Act::*;
    vec![
        cmd("Actions", Lead::Icon("plus"), "New chat", Some(shortcut("N", mac)), Go(Route::NewThread), true),
        cmd("Actions", Lead::Icon("automation"), "New routine", None, Go(Route::Automation("templates".into())), true),
        cmd("Actions", Lead::Icon("grid-2x2"), "New ticket", None, NewTicket, true),
        cmd("Actions", Lead::Icon("bell"), "Notifications", None, Notifications, false),
        cmd("Actions", Lead::Icon("users"), "Switch workspace", None, Workspaces, false),
        cmd("Actions", Lead::Icon("spark"), "Onboarding", None, Onboarding, false),
        cmd("Actions", Lead::Icon("moon"), "Switch light or dark", None, ToggleTheme, false),
        cmd("Chats", Lead::Hash, "site-launch", None, Go(Route::Channel("site-launch".into())), true),
        cmd("Chats", Lead::Mark(Mark::Lead), "Lead", Some("DM".into()), Go(Route::Dm("Lead".into())), true),
        cmd("Chats", Lead::Hash, "launch-film", None, Go(Route::Channel("launch-film".into())), false),
        cmd("Chats", Lead::Hash, "factory-rules", None, Go(Route::Channel("factory-rules".into())), false),
        cmd("Chats", Lead::Hash, "release-notes", None, Go(Route::Channel("release-notes".into())), false),
        cmd("Chats", Lead::Mark(Mark::Scout), "Scout", Some("DM".into()), Go(Route::Dm("Scout".into())), false),
        cmd("Chats", Lead::Mark(Mark::Shipper), "Shipper", Some("DM".into()), Go(Route::Dm("Shipper".into())), false),
        cmd("Chats", Lead::Avatar("PS".into(), crate::people::fill("Priya Shah")), "Priya Shah", Some("DM".into()), Go(Route::Dm("Priya Shah".into())), false),
        cmd("Settings", Lead::Icon("sliders"), "Computers", None, Go(Route::SettingsPage("sandboxes".into())), true),
        cmd("Settings", Lead::Icon("key"), "Providers", None, Go(Route::SettingsPage("providers".into())), true),
        cmd("Settings", Lead::Icon("gear"), "Settings", None, Go(Route::Settings), false),
        cmd("Pages", Lead::Icon(nova_shell::sidebar::HOME_ICON), "Home", None, Go(Route::Home), false),
        cmd("Pages", Lead::Icon("brain"), "Memory", None, Go(nova_shell::sidebar::memory()), false),
        cmd("Pages", Lead::Icon("automation"), "Routines", None, Go(Route::Automations), false),
        cmd("Pages", Lead::Icon("mission-control"), "Mission Control", None, Go(Route::Factory), false),
    ]
    .into_iter()
    // The spec sheets are for people building the app: debug builds or SEQUENCE_DEV=1 only.
    .chain(developer().then(|| {
        vec![
            cmd("Pages", Lead::Icon("layers"), "Design tokens", None, Go(Route::Tokens), false),
            cmd("Pages", Lead::Icon("inbox"), "Empty states", None, Go(Route::Foundation("005")), false),
        ]
    }).into_iter().flatten())
    .collect()
}

/// Developer pages show in debug builds or with `SEQUENCE_DEV=1`.
pub fn developer() -> bool {
    cfg!(debug_assertions) || std::env::var("SEQUENCE_DEV").is_ok_and(|v| v == "1")
}

/// One search hit (007): messages show author and place, docs when they changed, tickets status.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub group: &'static str,
    pub lead: Lead,
    pub text: SharedString,
    pub meta: SharedString,
    pub act: Act,
}

fn hit(group: &'static str, lead: Lead, text: &str, meta: &str, act: Act) -> Hit {
    Hit { group, lead, text: text.to_string().into(), meta: meta.to_string().into(), act }
}

/// The search corpus, in the order results show.
pub fn corpus() -> Vec<Hit> {
    use Act::Go;
    let ch = |n: &str| Go(Route::Channel(n.to_string().into()));
    let dm = |n: &str| Go(Route::Dm(n.to_string().into()));
    vec![
        hit("Messages", Lead::Mark(Mark::Lead), "The signup form goes live Friday", "#site-launch", ch("site-launch")),
        hit("Messages", Lead::Avatar(nova_kit::platform::me().initials.into(), crate::people::fill(crate::people::ME)), "Shorten the signup copy", "DM, Shipper", dm("Shipper")),
        hit("Messages", Lead::Avatar("PS".into(), crate::people::fill("Priya Shah")), "Rough cut of the launch film is up", "#launch-film", ch("launch-film")),
        hit("Docs", Lead::Icon("layout"), "Signup page brief", "2m ago", Go(Route::Home)),
        hit("Docs", Lead::Icon("table"), "Signup checklist", "1h ago", Go(Route::Home)),
        hit("Docs", Lead::Icon("file-text"), "Mission Control rules", "Yesterday", Go(Route::Home)),
        hit("Tickets", Lead::Icon("grid-2x2"), "Signup form", "Running", Go(Route::Factory)),
        hit("Tickets", Lead::Icon("grid-2x2"), "Launch film captions", "Queued", Go(Route::Factory)),
    ]
}

/// A notification (008).
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub pilot: Mark,
    pub title: SharedString,
    pub meta: SharedString,
    pub unread: bool,
    pub act: Act,
}

pub fn notifications() -> Vec<Note> {
    let n = |pilot, title: &str, meta: &str, unread, act| Note { pilot, title: title.to_string().into(), meta: meta.to_string().into(), unread, act };
    vec![
        n(Mark::Lead, "Review the welcome email draft", "Lead, 12m ago", true, Act::Go(Route::Home)),
        n(Mark::Shipper, "Merge signup-form to main", "Shipper, 20m ago", true, Act::Go(Route::Factory)),
        n(Mark::Scout, "Two links broke on the signup page", "Scout, 1h ago", false, Act::Go(Route::Channel("site-launch".into()))),
        n(Mark::Lead, "Launch brief updated", "Lead, 3h ago", false, Act::Go(Route::Home)),
    ]
}

/// A workspace (009).
#[derive(Clone, Debug, PartialEq)]
pub struct Workspace {
    /// The store's id (the sample's: its name). The current workspace is kept by it: names may repeat.
    pub id: SharedString,
    pub name: SharedString,
    pub initial: SharedString,
    pub fill: u32,
    pub role: SharedString,
    /// The sample's people in it; on the person's data Team counts them (`team::members_now`).
    pub members: Option<usize>,
}

pub fn workspaces() -> Vec<Workspace> {
    // The app on real data lists the person's workspaces.
    if let Some(api) = nova_data::current() {
        return api
            .workspaces_list(None)
            .unwrap_or_default()
            .into_iter()
            .map(|w| Workspace {
                id: w.id.into(),
                initial: w.name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default().into(),
                name: w.name.into(),
                fill: 0x141416,
                role: match w.projects.len() {
                    1 => "1 project".into(),
                    n => format!("{n} projects").into(),
                },
                members: None,
            })
            .collect();
    }
    let w = |name: &str, initial: &str, fill, role: &str, n| Workspace { id: name.to_string().into(), name: name.to_string().into(), initial: initial.to_string().into(), fill, role: role.to_string().into(), members: Some(n) };
    let mut list = vec![
        w("Harbor", "H", 0x141416, "Owner, 4 members", 4),
        w("Side project", "S", 0x27408f, "Member, 2 members", 2),
        w("Personal", "P", 0xa8693f, "Just you", 1),
    ];
    list.extend(super::workspace::made());
    list
}

/// The account line under the switcher's header: the signed-in person.
pub fn account_line() -> SharedString {
    nova_kit::platform::me().name.into()
}

/// A model provider (011, 013).
#[derive(Clone, Debug, PartialEq)]
pub struct Provider {
    pub name: SharedString,
    pub lead: Lead,
}

/// Onboarding's tiles (011): one per provider Sequence can start a chat on, the same answer the
/// turn's refusal gives (556). TODO(seq-shell): `detect_agents` from `crates/seq-clis` marks the
/// installed ones once the shell API lands.
pub fn onboarding_providers(t: &nova_kit::Theme) -> Vec<Provider> {
    // One provider list and one set of marks (kit catalog); Google's models are offered through Antigravity.
    use nova_kit::catalog::Provider as P;
    [P::Cursor, P::Anthropic, P::OpenAI, P::Antigravity, P::Xai]
        .into_iter()
        .filter(|p| nova_data::seq_shell::chat_runnable(crate::pages::settings::clis::kind_of(*p)))
        .map(|p| Provider { name: p.name().into(), lead: Lead::Tinted(p.icon(), p.tint(t)) })
        .collect()
}

/// Where work can run (012).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceState {
    Ready,
    NeedsTailscale,
    Pair,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub glyph: &'static str,
    pub name: SharedString,
    pub state: DeviceState,
}

/// The places work can run that the app actually knows: this computer. Paired devices join the
/// list from the shell's `sandboxes_list` once it lands; nothing here is a device the person may
/// not own.
pub fn devices(mac: bool) -> Vec<Device> {
    vec![Device { glyph: "laptop", name: nova_kit::platform::this_device_on(mac).into(), state: DeviceState::Ready }]
}

/// The model selector's providers (013), with their models: name and context window.
pub struct ModelProvider {
    pub name: SharedString,
    pub lead: Lead,
    pub models: Vec<(SharedString, SharedString)>,
    /// The registry's provider id ("claude") and each listed model's id, row for row (1102: a pick stores the row's
    /// own id, never a lookup of its text); empty on sample data.
    pub agent: SharedString,
    pub ids: Vec<SharedString>,
}

impl ModelProvider {
    /// Row `i`'s agent and model id, when this list came from the registry.
    pub fn ids_of(&self, i: usize) -> super::composer::Ids {
        self.ids.get(i).filter(|_| !self.agent.is_empty()).map(|m| (self.agent.to_string(), m.to_string()))
    }
}

/// The providers and their models, from the kit's one catalogue (Favourites first, its models are
/// the person's stars).
pub fn model_providers(text1: Hsla) -> Vec<ModelProvider> {
    use nova_kit::catalog::{models_of, Provider as P};
    // The app on real data offers the person's model registry (the installed CLIs' models).
    if nova_data::current().is_some() {
        let mut out = vec![ModelProvider { name: "Favourites".into(), lead: Lead::Tinted("star", text1), models: vec![], agent: "".into(), ids: vec![] }];
        for p in nova_data::Api::list_models().providers {
            let kit = P::parse(&p.id);
            let size = |c: u64| if c >= 1_000_000 { format!("{}M", c / 1_000_000) } else if c >= 1000 { format!("{}K", c / 1000) } else { String::new() };
            let shown = |m: &nova_data::sequence_core::providers::Model| SharedString::from(m.label.clone().unwrap_or(m.name.clone()));
            let models = unique(p.models.iter().map(|m| (shown(m), SharedString::from(size(m.context)))));
            // A name listed twice keeps its first row (`unique`), so that row's id.
            let ids = models.iter().map(|(n, _)| p.models.iter().find(|m| shown(m) == *n).map_or_else(SharedString::default, |m| m.id.clone().into())).collect();
            out.push(ModelProvider {
                name: p.name.clone().into(),
                lead: kit.map(|k| Lead::Tinted(k.icon(), text1)).unwrap_or_else(|| Lead::Avatar(nova_kit::marks::initials(&p.name).into(), nova_kit::theme::avatar::UNKNOWN)),
                models,
                agent: p.id.clone().into(),
                ids,
            });
        }
        // One row per provider: a CLI that answers under two ids for one product is one provider.
        let mut seen: Vec<SharedString> = Vec::new();
        out.retain(|p| {
            let fresh = !seen.contains(&p.name);
            seen.push(p.name.clone());
            fresh
        });
        return with_custom_models(out);
    }
    let mut out = vec![ModelProvider { name: "Favourites".into(), lead: Lead::Tinted("star", text1), models: vec![], agent: "".into(), ids: vec![] }];
    for p in P::ALL {
        out.push(ModelProvider {
            name: p.name().into(),
            lead: Lead::Tinted(p.icon(), text1),
            models: models_of(p).map(|m| (SharedString::from(m.name), SharedString::from(m.context))).collect(),
            agent: "".into(),
            ids: vec![],
        });
    }
    with_custom_models(out)
}

/// Adds the person's custom models (Settings > Providers, 1034) under their provider: by its registry id, or by its
/// name on sample data. A custom model never takes a listed model's row: its id (its name on sample data) lists once.
fn with_custom_models(mut out: Vec<ModelProvider>) -> Vec<ModelProvider> {
    use crate::pages::settings::providers::{custom_models, provider_name};
    for c in custom_models() {
        let Some(p) = out.iter_mut().skip(1).find(|p| p.agent.as_ref() == c.kind || p.name.as_ref() == provider_name(&c.kind)) else { continue };
        let listed = if p.ids.is_empty() { p.models.iter().any(|m| m.0.as_ref() == c.name) } else { p.ids.iter().any(|i| i.as_ref() == c.id) };
        if listed {
            continue;
        }
        if !p.agent.is_empty() && p.ids.len() == p.models.len() {
            p.ids.push(c.id.into());
        }
        p.models.push((c.name.into(), SharedString::default()));
    }
    out
}

/// A model name's family and version, read from the name itself: "Opus 4.6 1M" is (`opus`, [4, 6]) and "GPT-6.1 Sol"
/// is (`gpt sol`, [6, 1]). A context window ("1M") or a note in brackets ("(default)") names no family. `None` for a
/// name with no version ("Opus Plan", "Cursor Auto").
fn generation(name: &str) -> Option<(String, Vec<u32>)> {
    let window = |w: &str| w.len() > 1 && (w.ends_with('k') || w.ends_with('m')) && w[..w.len() - 1].chars().all(|c| c.is_ascii_digit());
    let version = |w: &str| -> Option<Vec<u32>> {
        let w = w.strip_prefix('v').unwrap_or(w);
        w.starts_with(|c: char| c.is_ascii_digit()).then(|| w.split('.').map(|p| p.parse().ok()).collect::<Option<Vec<u32>>>()).flatten()
    };
    let (mut family, mut ver) = (Vec::new(), None);
    for w in name.split(|c: char| c.is_whitespace() || c == '-').filter(|w| !w.is_empty()).map(str::to_lowercase) {
        if w.starts_with('(') || window(&w) {
            continue;
        }
        match version(&w).filter(|_| ver.is_none()) {
            Some(v) => ver = Some(v),
            None => family.push(w),
        }
    }
    Some((family.join(" "), ver?))
}

/// Which of one agent's models are an older generation (older models wait behind one row,
/// so the list shows the new ones): a model is older when the same list holds a model of its
/// family at a higher version (Opus 4.8 under Opus 5.5, GPT-6 Sol under GPT-6.1 Sol). Read from the names the CLI
/// lists, never from a list of our own; a model with no version is current.
pub fn older_flags<S: AsRef<str>>(names: &[S]) -> Vec<bool> {
    let gens: Vec<_> = names.iter().map(|n| generation(n.as_ref())).collect();
    let newer = |a: &[u32], b: &[u32]| {
        let at = |v: &[u32], i: usize| v.get(i).copied().unwrap_or(0);
        (0..a.len().max(b.len())).map(|i| at(a, i).cmp(&at(b, i))).find(|o| o.is_ne()) == Some(std::cmp::Ordering::Greater)
    };
    gens.iter()
        .map(|g| g.as_ref().is_some_and(|(fam, ver)| gens.iter().flatten().any(|(f, v)| f == fam && newer(v, ver))))
        .collect()
}

/// A model's one line under the picker's list: the registry's own `desc` (the CLI's description), less a leading copy
/// of the name it would restate ("Opus 5.5, complex reasoning" under Opus 5.5). Empty when the CLI gives none.
pub fn note_text(desc: &str, name: &str) -> SharedString {
    // A CLI's middle-dot separators ("Opus 5.5, then the dot, Best for everyday") read as commas: no middle dot in
    // our type.
    const DOT: char = '\u{b7}';
    let commas = desc.trim().replace(&format!(" {DOT} "), ", ");
    let d = commas.as_str();
    let rest = d.strip_prefix(name).map(|r| r.trim_start_matches([',', ':', ' ', DOT]).trim()).filter(|r| !r.is_empty() && r.len() < d.len());
    match rest {
        Some(r) => {
            let mut c = r.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default().into()
        }
        None => d.to_string().into(),
    }
}

/// Every listed model's line ([`note_text`]), provider by provider and row for row, from one read of the registry: a
/// registry row by its agent and id, else (sample data) the registry model whose shown name is the row's.
pub fn model_notes(providers: &[ModelProvider]) -> Vec<Vec<SharedString>> {
    use nova_data::sequence_core::providers::{registry, Registry};
    let merged;
    let reg: &Registry = if nova_data::current().is_some() {
        merged = nova_data::Api::list_models();
        &merged
    } else {
        registry()
    };
    let shown = |m: &nova_data::sequence_core::providers::Model| m.label.clone().unwrap_or_else(|| m.name.clone());
    providers
        .iter()
        .map(|p| {
            (0..p.models.len())
                .map(|mi| {
                    let name = p.models[mi].0.as_ref();
                    let by_id = p.ids_of(mi).and_then(|(agent, id)| reg.providers.iter().find(|r| r.id == agent)?.models.iter().find(|m| m.id == id));
                    let found = by_id.or_else(|| reg.providers.iter().flat_map(|r| r.models.iter()).find(|m| shown(m) == name));
                    found.map(|m| note_text(&m.desc, name)).unwrap_or_default()
                })
                .collect()
        })
        .collect()
}

/// Models in their order with each name once (the registry merges the CLI's own list over the static
/// one, so an alias and its full id can both carry the same label).
pub fn unique(models: impl IntoIterator<Item = (SharedString, SharedString)>) -> Vec<(SharedString, SharedString)> {
    let mut out: Vec<(SharedString, SharedString)> = Vec::new();
    for (name, ctx) in models {
        match out.iter_mut().find(|(n, _)| *n == name) {
            // Keep the first row; take a context size the first one lacked.
            Some(row) if row.1.is_empty() => row.1 = ctx,
            Some(_) => {}
            None => out.push((name, ctx)),
        }
    }
    out
}

pub use nova_kit::catalog::EFFORTS;
