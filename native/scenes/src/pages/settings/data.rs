//! Settings data: the store with Main inheritance and the fixture view models every page reads.
//!
//! Real data replaces one function each: `Store::fixture` becomes `app_settings_get { workspace? }`
//! (GAPS 2.9, `{ values, source }`), the lists below become the seq-shell `Api` calls named on each
//! (SHELL-API.md; `skills_list`, `rules_files`, `agent_settings_get` have moved, the rest are still
//! Tauri commands). Shapes follow docs/CORE-API.md where a command exists.

use std::collections::BTreeMap;

use gpui::SharedString;
use nova_kit::catalog::{self, Provider as Maker};
use nova_kit::icons::Mark;

use crate::pages::home::platform::{clock, empty_workspace, is_mac, me, this_device, this_device_lower};

/// A setting's value: a choice (the select's label) or a switch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Val {
    Text(SharedString),
    On(bool),
}

impl Val {
    pub fn text(&self) -> SharedString {
        match self {
            Val::Text(s) => s.clone(),
            Val::On(b) => if *b { "On" } else { "Off" }.into(),
        }
    }
    pub fn on(&self) -> bool {
        matches!(self, Val::On(true))
    }
    /// The saved form: the text, or "true"/"false".
    pub fn stored(&self) -> String {
        match self {
            Val::Text(s) => s.to_string(),
            Val::On(b) => b.to_string(),
        }
    }
}

/// Where a workspace's value comes from (604): Main's default or the workspace's own override.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Main,
    Override,
}

pub const MAIN: &str = "main";
/// The workspace the app is in (the sidebar's "Harbor").
pub const CURRENT: &str = "harbor";

/// Main holds the global defaults; every other workspace keeps only its overrides (README
/// "Settings"). Device-level preferences (startup, voice, notifications) live in Main only.
#[derive(Clone, Debug, Default)]
pub struct Store {
    main: BTreeMap<String, Val>,
    overrides: BTreeMap<String, BTreeMap<String, Val>>,
    /// Bumped by every reset so switches redraw from the store (their motion state is keyed by it).
    pub generation: u32,
}

impl Store {
    pub fn get(&self, ws: &str, key: &str) -> Val {
        self.overrides
            .get(ws)
            .and_then(|o| o.get(key))
            .or_else(|| self.main.get(key))
            .cloned()
            .unwrap_or(Val::On(false))
    }
    pub fn source(&self, ws: &str, key: &str) -> Source {
        match self.overrides.get(ws) {
            Some(o) if ws != MAIN && o.contains_key(key) => Source::Override,
            _ => Source::Main,
        }
    }
    /// Sets `key` in `ws`. In Main it changes the default; elsewhere it overrides Main, and a value
    /// equal to Main's drops the override instead of keeping a copy.
    pub fn set(&mut self, ws: &str, key: &str, v: Val) {
        if ws == MAIN {
            self.main.insert(key.to_string(), v);
            return;
        }
        let same_as_main = self.main.get(key) == Some(&v);
        let o = self.overrides.entry(ws.to_string()).or_default();
        if same_as_main {
            o.remove(key);
        } else {
            o.insert(key.to_string(), v);
        }
    }
    /// Sets a device-level value (kept in Main).
    pub fn set_app(&mut self, key: &str, v: Val) {
        self.set(MAIN, key, v);
    }
    pub fn reset(&mut self, ws: &str, key: &str) {
        if let Some(o) = self.overrides.get_mut(ws) {
            o.remove(key);
        }
        self.generation += 1;
    }
    pub fn reset_all(&mut self, ws: &str) {
        self.overrides.remove(ws);
        self.generation += 1;
    }
    /// Drops every workspace's overrides (the person's data brings its own).
    pub fn clear_overrides(&mut self) {
        self.overrides.clear();
    }
    pub fn override_count(&self, ws: &str) -> usize {
        if ws == MAIN {
            0
        } else {
            self.overrides.get(ws).map_or(0, |o| o.len())
        }
    }
    /// Device-level value (kept in Main).
    pub fn app(&self, key: &str) -> Val {
        self.get(MAIN, key)
    }
    /// Every key Main holds.
    pub fn keys(&self) -> Vec<String> {
        self.main.keys().cloned().collect()
    }
    /// Applies saved values over the defaults: `get("settings.<key>")` for Main and
    /// `get("settings.<workspace>.<key>")` for each workspace ("true"/"false" are switches).
    pub fn restore(&mut self, get: impl Fn(&str) -> Option<String>) {
        let val = |v: String| match v.as_str() {
            "true" => Val::On(true),
            "false" => Val::On(false),
            _ => Val::Text(v.into()),
        };
        for key in self.keys() {
            if let Some(v) = get(&format!("settings.{key}")) {
                self.set(MAIN, &key, val(v));
            }
        }
        for w in WORKSPACES {
            for key in self.keys() {
                if let Some(v) = get(&format!("settings.{}.{key}", w.id)) {
                    self.set(w.id, &key, val(v));
                }
            }
        }
    }

    pub fn fixture() -> Self {
        let mut s = Store::default();
        let t = |v: &str| Val::Text(SharedString::from(v.to_string()));
        for (k, v) in [
            ("default_pilot", t("Lead")),
            ("default_model", t("Grok 4")),
            ("sandbox", t(this_device())),
            ("permission", t("Full access")),
            ("theme", t("System")),
            ("spend_limit", t("$250 a month")),
            ("text_size", t("Default")),
            ("language", t("English")),
            ("main_space", t(this_device())),
            ("new_agent", t("Claude Code")),
            ("new_model", t(AGENT_DEFAULT)),
            ("new_permission", t("Full access")),
            ("new_sandbox", t(this_device())),
            ("new_spend_cap", t("Off")),
            ("builds_to", t("Grok Build")),
            ("reviews_to", t("Claude Code")),
            ("auto_spend_limit", t("$100 a month")),
            ("notify_waiting", t("All computers")),
            ("notify_mentions", t("All computers")),
            ("notify_finished", t(this_device())),
            ("notify_failed", t("All computers")),
            ("notify_digest", t(&format!("Email, {}", clock(8, 0)))),
            ("quiet_from", t(&clock(22, 0))),
            ("quiet_to", t(&clock(7, 0))),
            ("microphone", t("Default microphone")),
            ("voice_language", t("Auto")),
            ("delete_after", t("Never")),
            ("files", t("~/code")),
            ("internet", t("Approved sites only")),
            ("parallel_runs", t("6")),
            ("run_timeout", t("45 min")),
            ("usage_metric", t("Spend")),
            ("memory_pilot", t("All Pilots")),
        ] {
            s.main.insert(k.to_string(), v);
        }
        for (k, on) in [
            ("tool.github", true),
            ("tool.notion", true),
            ("tool.gmail", true),
            ("tool.linear", true),
            ("compact_sidebar", false),
            ("show_marks", true),
            ("pilot_motion", true),
            ("restore_last", true),
            // Confirmations (T3 Code's General: ask before Delete, not before Archive, which has Undo).
            ("confirm_thread_delete", true),
            ("confirm_thread_archive", false),
            ("start_at_login", true),
            ("parallel_agents", true),
            ("prefer_cheaper", true),
            ("escalate", true),
            ("quiet_hours", true),
            ("urgent_through", true),
            ("interrupt", true),
            ("touch_id", true),
            ("crash_reports", true),
            ("usage_stats", false),
            ("telemetry", false),
            ("raw_tool_calls", false),
            ("experimental", false),
            ("keep_awake", true),
            ("builtin.browser", true),
            ("builtin.computer", false),
            ("agents.failover", true),
        ] {
            s.main.insert(k.to_string(), Val::On(on));
        }
        for a in AGENTS {
            s.main.insert(format!("agent.{}", a.name), Val::On(a.on));
        }
        for (role, _, model) in MODE_ROLES {
            s.main.insert(format!("mode.{role}"), t(model));
        }
        for (k, v) in [("gh.read", "Always"), ("gh.comment", "Always"), ("gh.push", "Ask first"), ("gh.merge", "Ask first"), ("gh.delete", "Never")] {
            s.main.insert(k.to_string(), t(v));
        }
        for (k, on) in [("gh.researcher", false), ("gh.scout", true), ("gh.atlas", true)] {
            s.main.insert(k.to_string(), Val::On(on));
        }
        for (k, v) in [("sb.folders", "~/code"), ("sb.internet", "Approved sites only"), ("sb.runs", "3")] {
            s.main.insert(k.to_string(), t(v));
        }
        s.set(CURRENT, "sandbox", t("Mac mini"));
        s.set(CURRENT, "tool.gmail", Val::On(false));
        s
    }
}

/// The places a run can use, in the order every sandbox select offers them.
pub fn sandbox_names() -> Vec<SharedString> {
    let mut v: Vec<SharedString> = vec![this_device().into(), "Mac mini".into(), "Docker".into()];
    if crate::chat::view::cloud_offered() {
        v.insert(2, "Cloud".into());
    }
    v
}

/// The one autonomy vocabulary every surface uses (DECISIONS "Approvals").
pub const FULL_ACCESS_WORD: &str = "Full access";
pub const AUTO_WORD: &str = "Auto";
pub const ASK_FIRST_WORD: &str = "Ask first";
pub const READ_ONLY_WORD: &str = "Read only";
/// Permission levels of the person's defaults, in the same order as `PILOT_PERMISSIONS`.
pub const PERMISSIONS: [&str; 3] = [FULL_ACCESS_WORD, ASK_FIRST_WORD, READ_ONLY_WORD];
/// A Pilot's autonomy: the core `permission` word and its name. Settings, the Pilot form and the DM offer only
/// [`PILOT_ACCESS`]; this list reads the stored words.
pub const PILOT_PERMISSIONS: [(&str, &str); 4] = [
    ("full_autonomy", FULL_ACCESS_WORD),
    ("act_then_tell", AUTO_WORD),
    ("ask_first", ASK_FIRST_WORD),
    ("read_only", READ_ONLY_WORD),
];
/// The one choice a Pilot's permission still makes (full auto): it runs on its agent's own permissions, or it only
/// reads. The stored word and its name.
pub const PILOT_ACCESS: [(&str, &str); 2] = [("full_autonomy", FULL_ACCESS_WORD), ("read_only", READ_ONLY_WORD)];
/// [`PILOT_ACCESS`]'s names, as Home's Permissions select offers them.
pub const PILOT_ACCESS_NAMES: [&str; 2] = [FULL_ACCESS_WORD, READ_ONLY_WORD];
/// The name of a Pilot's stored permission word: Read only, or Full access for every word that once asked (Auto, Ask
/// first); a word the core does not know reads narrowest.
pub fn pilot_permission_name(id: &str) -> &'static str {
    match id {
        "full_autonomy" | "act_then_tell" | "ask_first" => FULL_ACCESS_WORD,
        _ => READ_ONLY_WORD,
    }
}
/// The stored word of a permission name ([`PILOT_ACCESS`]).
pub fn pilot_permission_id(name: &str) -> Option<&'static str> {
    PILOT_ACCESS.iter().find(|(_, n)| *n == name).map(|(w, _)| *w)
}

/// The choices a select offers, by setting key.
pub fn options(key: &str) -> Vec<SharedString> {
    let list = |l: &[&str]| l.iter().map(|s| SharedString::from(s.to_string())).collect::<Vec<_>>();
    match key {
        "default_pilot" => list(&["Lead", "Scout", "Shipper"]),
        "default_model" => model_names(),
        "new_agent" => SAMPLE_AGENTS.iter().map(|a| SharedString::from(a.1)).collect(),
        "sandbox" | "new_sandbox" | "main_space" => sandbox_names(),
        "permission" | "new_permission" => list(&PERMISSIONS),
        "theme" => list(&["Light", "Dark", "System"]),
        "spend_limit" | "auto_spend_limit" => list(&["Off", "$100 a month", "$250 a month", "$500 a month"]),
        "new_spend_cap" => list(&["Off", "$50 a month", "$150 a month"]),
        "text_size" => list(&["Small", "Default", "Large"]),
        "language" => list(&["English"]),
        "builds_to" | "reviews_to" => list(&["Grok Build", "Claude Code", "Codex"]),
        n if n.starts_with("notify_") => vec!["All computers".into(), this_device().into(), format!("Email, {}", clock(8, 0)).into(), "Off".into()],
        "quiet_from" | "quiet_to" => [21, 22, 23, 6, 7, 8].iter().map(|h| SharedString::from(clock(*h, 0))).collect(),
        "microphone" => list(&["Default microphone"]),
        "voice_language" => list(&["Auto", "English"]),
        "delete_after" => list(&["Never", "30 days", "90 days", "1 year"]),
        "files" => list(&["~/code", "~/Sequence"]),
        "internet" => list(&["Approved sites only", "Any site", "Off"]),
        "parallel_runs" => list(&["2", "4", "6", "8"]),
        "run_timeout" => list(&["15 min", "30 min", "45 min", "1 hour"]),
        "usage_metric" => list(&["Spend", "Runs"]),
        n if n.starts_with("gh.") => list(&["Always", "Ask first", "Never"]),
        "sb.folders" => list(&["~/code", "~/Sequence"]),
        "sb.internet" => list(&["Approved sites only", "Any site", "Off"]),
        "sb.runs" => list(&["1", "2", "3", "4", "6"]),
        "memory_pilot" => list(&["All Pilots", "Lead", "Scout", "Shipper"]),
        _ => Vec::new(),
    }
}

/// The settings that workspaces inherit from Main (604/604b "Settings" card).
pub const WORKSPACE_KEYS: &[(&str, &str, Option<&str>)] = &[
    ("default_pilot", "Default Pilot", Some("mark:researcher")),
    ("default_model", "Default model", Some("xai")),
    ("sandbox", "Computer", None),
    ("theme", "Theme", None),
    ("spend_limit", "Spend limit", None),
];

/// Connected tools per workspace (604 "Connected tools").
pub const WORKSPACE_TOOLS: &[(&str, &str, &str)] =
    &[("tool.github", "GitHub", "github"), ("tool.notion", "Notion", "notion"), ("tool.gmail", "Gmail", "gmail"), ("tool.linear", "Linear", "linear")];

pub struct Workspace {
    pub id: &'static str,
    pub name: &'static str,
    pub initials: &'static str,
    pub fill: u32,
    pub members: &'static str,
}

/// The workspaces on this device, with the member counts the switcher (009) shows.
pub const WORKSPACES: &[Workspace] = &[
    Workspace { id: "harbor", name: "Harbor", initials: "H", fill: 0x2a2a2e, members: "4 members" },
    Workspace { id: "side-project", name: "Side project", initials: "SP", fill: 0x27408f, members: "2 members" },
    Workspace { id: "personal", name: "Personal", initials: "P", fill: 0xa8693f, members: "Just you" },
];

/// A workspace as the pages draw it: the sample's, or one from the person's store (`real`).
#[derive(Clone, Debug, PartialEq)]
pub struct WsRow {
    pub id: SharedString,
    pub name: SharedString,
    pub initials: SharedString,
    pub fill: u32,
    pub line: SharedString,
}

impl From<&Workspace> for WsRow {
    fn from(w: &Workspace) -> Self {
        WsRow { id: w.id.into(), name: w.name.into(), initials: w.initials.into(), fill: w.fill, line: w.members.into() }
    }
}

/// A pilot as the pages draw it: the sample's, or one from the person's store (`real`).
#[derive(Clone, Debug, PartialEq)]
pub struct PilotRow {
    pub slug: SharedString,
    pub name: SharedString,
    pub status: SharedString,
    /// The agent it runs on, by name ("Claude Code").
    pub agent: SharedString,
    /// The model the person picked for it; empty means the agent's own (CM1).
    pub model: SharedString,
    pub provider: &'static str,
    pub permission: SharedString,
}

impl From<&Pilot> for PilotRow {
    fn from(c: &Pilot) -> Self {
        PilotRow {
            slug: c.slug.into(),
            name: c.mark.name().into(),
            status: c.status.into(),
            agent: SAMPLE_AGENTS.iter().find(|a| a.2 == c.provider).map_or(if c.provider == "xai" { "Grok Build" } else { "Claude Code" }, |a| a.1).into(),
            model: SharedString::default(),
            provider: c.provider,
            permission: c.permission.into(),
        }
    }
}

pub struct Member {
    pub name: SharedString,
    pub email: SharedString,
    pub initials: SharedString,
    pub fill: u32,
    pub role: &'static str,
}

/// The current workspace's members: the signed-in person (the OS account) owns it.
pub fn members() -> Vec<Member> {
    let (name, initials) = me();
    let you = Member { name, email: "You".into(), initials, fill: crate::people::fill(crate::people::ME), role: "Owner" };
    if empty_workspace() {
        return vec![you];
    }
    let m = |name: &str, email: &str, initials: &str, fill: u32, role| Member { name: name.to_string().into(), email: email.to_string().into(), initials: initials.to_string().into(), fill, role };
    vec![
        you,
        m("Priya Shah", "priya@example.com", "PS", crate::people::fill("Priya Shah"), "Admin"),
        m("Sam Lee", "sam@example.com", "SL", crate::people::fill("Sam Lee"), "Member"),
        m("Alex Kim", "alex@example.com", "AK", crate::people::fill("Alex Kim"), "Member"),
    ]
}

/// Members the Access filter (All / Admins) shows.
pub fn members_for(filter: usize) -> Vec<Member> {
    members()
        .into_iter()
        .filter(|m| filter != 1 || m.role == "Owner" || m.role == "Admin")
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub name: SharedString,
    pub line: SharedString,
    /// "laptop", "server", "phone", "windows", "apple".
    pub kind: &'static str,
    pub online: bool,
}

/// Linked computers (`peer_devices`: name, online; `os`/`seen_at` are GAPS 2.9 additions). This
/// device is always first.
pub fn devices() -> Vec<Device> {
    let this = this_computer();
    if empty_workspace() {
        return vec![this];
    }
    vec![
        this,
        Device { name: "Mac mini".into(), line: "Always on, via Tailscale".into(), kind: "server", online: true },
        Device { name: "studio-pc".into(), line: "Windows 11".into(), kind: "windows", online: false },
        Device { name: "iPhone".into(), line: "iOS".into(), kind: "phone", online: false },
    ]
}

/// This computer, always first in every device list.
pub fn this_computer() -> Device {
    Device { name: this_device().into(), line: "This computer".into(), kind: if is_mac() { "laptop" } else { "windows" }, online: true }
}

pub struct Pilot {
    pub slug: &'static str,
    pub mark: Mark,
    pub status: &'static str,
    pub model: &'static str,
    pub provider: &'static str,
    pub permission: &'static str,
}

/// Pilots (teammates in core; "Pilots" in every visible string).
pub const PILOTS: &[Pilot] = &[
    Pilot { slug: "researcher", mark: Mark::Lead, status: "Working", model: "Grok 4", provider: "xai", permission: "Full access" },
    Pilot { slug: "scout", mark: Mark::Scout, status: "Watching 2", model: "Sonnet 5.5", provider: "anthropic", permission: "Full access" },
    Pilot { slug: "atlas", mark: Mark::Shipper, status: "Idle", model: "GPT-6 Luna", provider: "openai", permission: "Read only" },
];

/// The pilot New pilot makes (the kit's fourth mark), with the defaults for new pilots.
pub const NEW_PILOT: Pilot = Pilot { slug: "iris", mark: Mark::Reviewer, status: "Idle", model: "Sonnet 5.5", provider: "anthropic", permission: "Full access" };

/// The workspace's pilots: the sample three (none when nothing is connected), then the one New
/// pilot made once its mark is saved.
pub fn pilots(hired: bool) -> Vec<&'static Pilot> {
    let base: &'static [Pilot] = if empty_workspace() { &[] } else { PILOTS };
    base.iter().chain(hired.then_some(&NEW_PILOT)).collect()
}

pub fn pilot(slug: &str) -> &'static Pilot {
    if slug == NEW_PILOT.slug {
        return &NEW_PILOT;
    }
    PILOTS.iter().find(|c| c.slug == slug).unwrap_or(&PILOTS[0])
}

pub struct Provider {
    pub brand: &'static str,
    pub name: &'static str,
    pub plan: &'static str,
    pub status: &'static str,
    pub signed_in: bool,
}

/// Accounts per provider (`accounts_list`; the plan label is the CLI's status `plan`); none until
/// a provider is signed in.
pub fn providers() -> &'static [Provider] {
    if empty_workspace() {
        &[]
    } else {
        PROVIDERS
    }
}

const PROVIDERS: &[Provider] = &[
    Provider { brand: "anthropic", name: "Anthropic", plan: "Claude Max", status: "Signed in", signed_in: true },
    Provider { brand: "openai", name: "OpenAI", plan: "ChatGPT Pro", status: "Signed in", signed_in: true },
    Provider { brand: "xai", name: "xAI", plan: "SuperGrok Heavy", status: "Signed in", signed_in: true },
    Provider { brand: "google", name: "Google", plan: "API key", status: "AIza\u{2022}\u{2022}\u{2022}\u{2022}3kq", signed_in: false },
    Provider { brand: "cursor", name: "Cursor", plan: "Pro", status: "Signed in", signed_in: true },
];

pub struct Agent {
    pub brand: &'static str,
    pub name: &'static str,
    pub model: &'static str,
    pub plan: &'static str,
    pub on: bool,
}

/// Agents (`agent_settings_get`, moved to seq-shell).
pub const AGENTS: &[Agent] = &[
    Agent { brand: "anthropic", name: "Claude Code", model: "Sonnet 5.5", plan: "Max", on: true },
    Agent { brand: "openai", name: "Codex", model: "GPT-6 Luna", plan: "Pro", on: true },
    Agent { brand: "google", name: "Antigravity", model: "Gemini 2.5 Pro", plan: "API", on: false },
    Agent { brand: "xai", name: "Grok Build", model: "Grok 4", plan: "Heavy", on: true },
];

/// A provider's brand key for `ui::brand` ("anthropic", "more" for open models).
pub fn brand_of(p: Maker) -> &'static str {
    match p {
        Maker::Anthropic => "anthropic",
        Maker::OpenAI => "openai",
        Maker::Xai => "xai",
        Maker::Google => "google",
        Maker::Cursor => "cursor",
        Maker::Other => "more",
        Maker::OpenCode => "opencode",
        Maker::Devin => "devin",
        Maker::Kiro => "kiro",
        Maker::Fx => "fx",
        Maker::Antigravity => "antigravity",
        Maker::Pi => "pi",
    }
}

/// The models a pilot or mode can use (610): brand, name, provider, context.
/// The kit catalog is the one list for the app.
pub fn models() -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    catalog::MODELS
        .iter()
        .map(|m| {
            let provider = if m.provider == Maker::Other { "Other" } else { m.provider.name() };
            (brand_of(m.provider), m.name, provider, m.context)
        })
        .collect()
}

/// What a Pilot's or the defaults' Model says while it has no pick of its own: the agent's model applies.
pub const AGENT_DEFAULT: &str = "Agent default";

/// The agents the sample offers, as (id, name, brand, the provider its models come from).
pub const SAMPLE_AGENTS: [(&str, &str, &str, Maker); 3] =
    [("claude", "Claude Code", "anthropic", Maker::Anthropic), ("codex", "Codex", "openai", Maker::OpenAI), ("antigravity", "Antigravity", "google", Maker::Google)];

/// The sample agent named `word`: its brand and the models it can run.
pub fn model_names_of(word: &str) -> Vec<SharedString> {
    let Some(a) = SAMPLE_AGENTS.iter().find(|a| a.1 == word) else { return Vec::new() };
    catalog::MODELS.iter().filter(|m| m.provider == a.3).map(|m| SharedString::from(m.name)).collect()
}

/// Every model name, in the catalog's order (the model selects).
pub fn model_names() -> Vec<SharedString> {
    catalog::MODELS.iter().map(|m| SharedString::from(m.name)).collect()
}

/// The brand key of a model by its name, id or label (the kit's one model-to-provider map).
pub fn model_brand(name: &str) -> &'static str {
    if name.trim().to_ascii_lowercase().starts_with("hermes") {
        return "hermes";
    }
    catalog::provider_of(name).map(brand_of).unwrap_or("more")
}

/// Modes (609): the role, its model's brand and name.
pub const MODE_ROLES: &[(&str, &str, &str)] =
    &[("Plan", "xai", "Grok 4"), ("Build", "cursor", "Composer 2"), ("Review", "anthropic", "Sonnet 5.5"), ("Quick asks", "openai", "GPT-6 Luna")];

pub struct RuleFile {
    pub file: &'static str,
    pub repo: &'static str,
    pub loads_in: &'static str,
    pub edited: &'static str,
}

/// Rules files (`rules_files`, moved to seq-shell; `loads_in` is a GAPS 2.9 addition).
pub const RULES: &[RuleFile] = &[
    RuleFile { file: "AGENTS.md", repo: "website", loads_in: "Every run", edited: "2d ago" },
    RuleFile { file: "CLAUDE.md", repo: "website", loads_in: "Claude only", edited: "5d ago" },
    RuleFile { file: ".cursor/rules", repo: "mobile-app", loads_in: "Cursor only", edited: "Nov 1" },
    RuleFile { file: "AGENTS.md", repo: "mobile-app", loads_in: "Every run", edited: "Oct 28" },
];

pub const RULE_PREVIEW: &[&str] =
    &["# website", "Use pnpm. Run pnpm test before any PR.", "Copy lives in src/content, never in components.", "Ask before touching auth or the signup flow."];

pub struct Skill {
    pub icon: &'static str,
    pub name: &'static str,
    pub line: &'static str,
    pub category: &'static str,
    pub users: &'static str,
}

/// Skills (`skills_list`, moved to seq-shell; category and users are GAPS 2.9 "skills meta").
pub const SKILLS: &[Skill] = &[
    Skill { icon: "globe", name: "Web research", line: "Search, read and cite sources", category: "Research", users: "Lead, Scout" },
    Skill { icon: "eye", name: "Page watch", line: "Check a page and flag changes", category: "Research", users: "Scout" },
    Skill { icon: "file-text", name: "Summaries", line: "Turn long threads into notes", category: "Writing", users: "Everyone" },
    Skill { icon: "table", name: "Spreadsheet cleanup", line: "Fix columns, dedupe, format", category: "Data", users: "Shipper" },
    Skill { icon: "monitor", name: "Deck from doc", line: "Draft slides from a page", category: "Writing", users: "Lead" },
    Skill { icon: "git-pull-request", name: "PR review", line: "Read a diff and comment", category: "Code", users: "Shipper" },
    Skill { icon: "mail", name: "Inbox triage", line: "Sort and draft replies", category: "Writing", users: "Scout" },
    Skill { icon: "bar-chart", name: "Weekly metrics", line: "Pull numbers into a chart", category: "Data", users: "Shipper" },
    Skill { icon: "terminal", name: "Release notes", line: "From merged PRs", category: "Code", users: "Shipper" },
];

pub const SKILL_FILTERS: &[&str] = &["All", "Research", "Writing", "Data", "Code"];

/// Skills a filter chip shows, as indexes into `SKILLS`.
pub fn skills_for(filter: usize) -> Vec<usize> {
    let cat = SKILL_FILTERS.get(filter).copied().unwrap_or("All");
    (0..SKILLS.len()).filter(|&i| cat == "All" || SKILLS[i].category == cat).collect()
}

pub struct Tool {
    pub brand: &'static str,
    pub name: &'static str,
    /// The account it is attached as, or None when not attached.
    pub account: Option<&'static str>,
    pub kind: &'static str,
}

/// Whether a tool starts attached (none when nothing is connected).
pub fn attached_at_start(t: &Tool) -> bool {
    t.account.is_some() && !empty_workspace()
}

/// Tools (`connectors_list` today; `tools_catalog` in GAPS 2.9).
pub const TOOLS: &[Tool] = &[
    Tool { brand: "github", name: "GitHub", account: Some("harbor"), kind: "mcp" },
    Tool { brand: "notion", name: "Notion", account: Some("Harbor"), kind: "mcp" },
    Tool { brand: "gmail", name: "Gmail", account: Some("hello@example.com"), kind: "mcp" },
    Tool { brand: "calendar", name: "Calendar", account: Some("hello@example.com"), kind: "mcp" },
    Tool { brand: "slack", name: "Slack", account: None, kind: "mcp" },
    Tool { brand: "linear", name: "Linear", account: None, kind: "mcp" },
    Tool { brand: "figma", name: "Figma", account: None, kind: "mcp" },
    Tool { brand: "vercel", name: "Vercel", account: None, kind: "mcp" },
    Tool { brand: "drive", name: "Drive", account: None, kind: "mcp" },
    Tool { brand: "x", name: "X", account: Some("@harbor"), kind: "mcp" },
    Tool { brand: "discord", name: "Discord", account: None, kind: "mcp" },
    Tool { brand: "postgres", name: "Postgres", account: None, kind: "mcp" },
];

pub const TOOL_FILTERS: &[&str] = &["All", "Connected", "MCP", "Built in"];

pub fn tools_for(filter: usize) -> Vec<usize> {
    (0..TOOLS.len())
        .filter(|&i| match filter {
            1 => TOOLS[i].account.is_some(),
            3 => false,
            _ => true,
        })
        .collect()
}

pub const PLUGINS: &[(&str, &str, &str, bool)] = &[
    ("linear", "Linear sync", "Issues to threads", true),
    ("vercel", "Vercel previews", "Preview links in PRs", true),
    ("sentry", "Sentry", "Errors become tasks", false),
    ("notion", "Notion sync", "Pages as context", false),
    ("figma", "Figma", "Frames as context", false),
    ("supabase", "Supabase", "Database tools", false),
];

pub struct Sandbox {
    pub kind: &'static str,
    pub name: SharedString,
    pub line: SharedString,
    pub pilots: SharedString,
    pub action: &'static str,
}

/// The sandboxes (`sandboxes_list`, GAPS 2.9): this device first, always there.
pub fn sandboxes() -> Vec<Sandbox> {
    let sb = |kind, name: &str, line: &str, pilots: &str, action| Sandbox { kind, name: name.to_string().into(), line: line.to_string().into(), pilots: pilots.to_string().into(), action };
    let this = sb("laptop", this_device(), "Local, ready", "Everyone", "Open");
    if empty_workspace() {
        return vec![this];
    }
    let mut v = vec![
        this,
        sb("server", "Mac mini", "Tailscale", "Lead, Scout", "Open"),
        sb("docker", "Docker", &format!("On {}", this_device_lower()), "Shipper", "Start"),
        sb("windows", "studio-pc", "Not connected", "None", "Connect"),
    ];
    // Cloud is listed only once the core offers it (ticket 1044).
    if crate::chat::view::cloud_offered() {
        v.insert(2, sb("cloud", "Cloud, 4 vCPU", "Sequence Cloud", "Any", "Open"));
    }
    v
}

/// History import sources (`history_sources_scan`, GAPS 2.9).
pub const HISTORY: &[(&str, &str, &str, bool)] = &[
    ("anthropic", "Claude Code", "214 sessions", false),
    ("openai", "Codex", "96 sessions", false),
    ("hermes", "Hermes Agent", "41 sessions", false),
    ("xai", "Grok Bot", "1,208 messages", true),
    ("cursor", "Cursor", "58 chats", false),
];

pub const VOICES: &[(&str, &str)] = &[("Ember", "Warm, calm"), ("Sol", "Bright, quick"), ("Juniper", "Soft, low"), ("Shipper", "Clear, even")];

/// Shortcut groups (620): (group, [(action, keys)]). Keys are specs ("cmd-shift-k"); the page
/// draws them as Ctrl words on Windows and the glyphs on macOS (`platform::caps`).
pub const SHORTCUTS: &[(&str, &[(&str, &str)])] = &[
    // Only keys the app runs are listed (`foundations::SHORTCUT_ACTIONS`); a rebind is saved as "shortcuts.<action>".
    ("General", &[("New chat", "cmd-n"), ("Command menu", "cmd-k"), ("Search", "cmd-shift-k"), ("Settings", "cmd-,")]),
    ("Navigation", &[("Back", "cmd-["), ("Forward", "cmd-]"), ("Next row", "alt-down"), ("Previous row", "alt-up"), ("Focus mode", "cmd-."), ("Toggle sidebar", "cmd-b")]),
];

/// The word a Shortcuts row shows for `action`: the sidebar's own for the same keys (the sidebar says
/// "New"). The action's name stays its saved key ("shortcuts.<action>") and what `foundations::SHORTCUT_ACTIONS` runs.
pub fn shortcut_word(action: &str) -> &str {
    match action {
        "New chat" => "New",
        a => a,
    }
}

/// Usage over the last 30 days (`usage_overview`, GAPS 2.9): label, value, line.
/// The sample's last 30 days, named as the person's own are (`real::usage`): spend, sessions, tokens and cache hits.
/// Runs and how they finished are the workspace's, under it (Metrics was folded into this page; "Runs" and
/// "Success" here repeated them with other numbers).
pub const USAGE_STATS: &[(&str, &str, &str)] = &[("Spend", "$54", "Up 18%"), ("Sessions", "31", "Up 9%"), ("Tokens", "4.2M", "Up 12%"), ("Cache hits", "64%", "")];

pub const SUGGESTIONS: &[(&str, &str, &str, &str)] = &[
    ("cpu", "Scout checks pages with Opus 5.5", "Haiku 5.5 does it in a third of the tokens", "Switch"),
    ("clock", "Shipper runs tests twice a night", "One run a night is enough", "Merge runs"),
    ("bar-chart", "Claude Max resets in 3 hours at 62%", "Move big runs there first", "Prefer it"),
];

/// A sample note (613): its words, the Pilot that owns it (the person's when `None`), its side, where it came from,
/// when, whether it sits in a chain (the row draws the corrected mark), and for a fact a chat left, its type.
pub type MemoryNote = (&'static str, Option<&'static str>, &'static str, &'static str, &'static str, bool, Option<&'static str>);
pub const MEMORY_NOTES: &[MemoryNote] = &[
    ("Wants the code first, then a short why", None, "Personal", "#site-launch", "Today", false, Some("feedback")),
    ("The launch checklist lives in docs/launch.md", None, "Project", "#site-launch", "Yesterday", false, Some("reference")),
    ("Open the waitlist before launch", Some("researcher"), "Project", "#site-launch", "Sep 12", false, None),
    ("Prefers short answers", None, "Personal", "DM", "Aug 30", false, None),
    ("The hero copy is final", Some("scout"), "Workspace", "#site-launch", "Today", true, None),
    ("Launch film due Nov 20", Some("atlas"), "Project", "#launch-film", "Oct 2", false, None),
];
/// Where the sample's notes that are not facts start in [`MEMORY_NOTES`].
pub const MEMORY_NOTES_TYPED: usize = 2;

/// The setup steps (627) and which one the pilot is on.
pub const SETUP_STEPS: &[&str] = &["Workspace", "Models", "Tools", "Pilots", "Voice"];
pub const SETUP_TOOLS: &[(&str, &str)] =
    &[("github", "GitHub"), ("notion", "Notion"), ("linear", "Linear"), ("slack", "Slack"), ("figma", "Figma"), ("vercel", "Vercel"), ("gmail", "Gmail")];

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> Val {
        Val::Text(s.to_string().into())
    }

    #[test]
    fn workspaces_inherit_main_until_they_override() {
        let mut s = Store::fixture();
        assert_eq!(s.get(CURRENT, "default_model"), t("Grok 4"));
        assert_eq!(s.source(CURRENT, "default_model"), Source::Main);
        assert_eq!(s.get(CURRENT, "sandbox"), t("Mac mini"));
        assert_eq!(s.source(CURRENT, "sandbox"), Source::Override);
        // Contract change (full auto): a workspace overrides no permission now; was 3 with permissions.
        assert_eq!(s.override_count(CURRENT), 2, "sandbox and Gmail");
        assert_eq!(s.override_count(MAIN), 0);

        // Main changes reach every workspace that does not override.
        s.set(MAIN, "default_model", t("Sonnet 5.5"));
        assert_eq!(s.get("personal", "default_model"), t("Sonnet 5.5"));
        assert_eq!(s.get(CURRENT, "default_model"), t("Sonnet 5.5"));
        // ... and never through an override.
        s.set(MAIN, "sandbox", t("Cloud"));
        assert_eq!(s.get(CURRENT, "sandbox"), t("Mac mini"));
    }

    #[test]
    fn saved_values_come_back_over_the_defaults() {
        let mut s = Store::fixture();
        let saved = |k: &str| match k {
            "settings.text_size" => Some("Large".to_string()),
            "settings.compact_sidebar" => Some("true".to_string()),
            "settings.harbor.theme" => Some("Dark".to_string()),
            "settings.personal.sandbox" => Some(this_device().to_string()),
            _ => None,
        };
        s.restore(saved);
        assert_eq!(s.app("text_size"), t("Large"));
        assert!(s.app("compact_sidebar").on());
        assert_eq!(s.get(CURRENT, "theme"), t("Dark"));
        assert_eq!(s.source("personal", "sandbox"), Source::Main, "a saved value equal to Main is not an override");
    }

    #[test]
    fn choosing_mains_value_drops_the_override_and_reset_clears_it() {
        let mut s = Store::fixture();
        // Contract change (full auto): the sample workspace overrides no permission, so Main's sandbox stands in.
        s.set(CURRENT, "sandbox", t(this_device()));
        assert_eq!(s.source(CURRENT, "sandbox"), Source::Main, "same as Main is not an override");
        assert_eq!(s.override_count(CURRENT), 1);
        let g = s.generation;
        s.reset(CURRENT, "tool.gmail");
        assert!(s.get(CURRENT, "tool.gmail").on());
        assert!(s.generation > g, "a reset redraws the switches");
        s.reset_all(CURRENT);
        assert_eq!(s.override_count(CURRENT), 0);
        assert_eq!(s.get(CURRENT, "sandbox"), t(this_device()));
    }

    #[test]
    fn filters_select_their_subjects() {
        assert_eq!(members_for(0).len(), members().len());
        assert!(members_for(1).iter().all(|m| m.role != "Member"));
        let all = skills_for(0);
        assert_eq!(all.len(), SKILLS.len());
        // Every skill is in exactly one category chip.
        let per_chip: usize = (1..SKILL_FILTERS.len()).map(|f| skills_for(f).len()).sum();
        assert_eq!(per_chip, SKILLS.len());
        assert!(tools_for(1).iter().all(|&i| TOOLS[i].account.is_some()));
        for key in WORKSPACE_KEYS.iter().map(|k| k.0) {
            let v = Store::fixture().get(MAIN, key).text();
            assert!(options(key).contains(&v), "{key}: {v} is one of its options");
        }
    }

    #[test]
    fn every_select_value_is_one_of_its_options_and_the_words_are_shared() {
        let s = Store::fixture();
        for (k, v) in &s.main {
            if let Val::Text(v) = v {
                let opts = options(k);
                if !opts.is_empty() {
                    assert!(opts.contains(v), "{k}: {v} is one of {opts:?}");
                }
            }
        }
        assert_eq!(options("permission"), PERMISSIONS.map(SharedString::from).to_vec());
        for c in PILOTS.iter().chain([&NEW_PILOT]) {
            assert!(PILOT_ACCESS.iter().any(|(_, n)| *n == c.permission), "{}", c.permission);
            assert!(catalog::model(c.model).is_some(), "{} is in the one model list", c.model);
        }
        for (_, _, model) in MODE_ROLES {
            assert!(catalog::model(model).is_some(), "{model}");
        }
        assert!(models().iter().all(|m| !m.1.starts_with("Claude ")), "short model names");
        assert!(WORKSPACE_KEYS.iter().any(|k| k.1 == "Spend limit"));
    }

    #[test]
    fn sample_content_is_neutral() {
        let mut words: Vec<String> = Vec::new();
        words.extend(WORKSPACES.iter().map(|w| w.name.to_string()));
        // The first member is the signed-in person, the OS account's own name ("You"): neutral means
        // the invented rows name nobody real, so the check starts after it (the check itself ran on
        // the owner's Mac and failed on "Sam Doe").
        words.extend(members().iter().skip(1).flat_map(|m| [m.name.to_string(), m.email.to_string()]));
        words.extend(TOOLS.iter().filter_map(|t| t.account.map(str::to_string)));
        words.extend(RULES.iter().map(|r| r.repo.to_string()));
        words.extend(RULE_PREVIEW.iter().map(|s| s.to_string()));
        words.extend(PLUGINS.iter().flat_map(|p| [p.1.to_string(), p.2.to_string()]));
        words.extend(MEMORY_NOTES.iter().flat_map(|n| [n.0.to_string(), n.2.to_string(), n.3.to_string()]));
        words.extend(sandboxes().iter().flat_map(|s| [s.name.to_string(), s.line.to_string()]));
        words.extend(devices().iter().map(|d| d.name.to_string()));
        // Figma is a design tool the plugins list connects, not a money action here.
        for w in &words {
            for banned in crate::pages::home::platform::BANNED.iter().filter(|b| **b != "Figma") {
                assert!(!w.contains(banned), "{w} has {banned}");
            }
        }
        assert_eq!(WORKSPACES[0].members, "4 members", "the switcher's count");
        assert_eq!(members().len(), 4, "Harbor has four members");
    }

    #[test]
    fn shortcut_keys_are_specs_drawn_per_platform() {
        for (_, items) in SHORTCUTS {
            for (_, spec) in *items {
                assert!(!spec.contains('\u{2318}') && !spec.contains('\u{21e7}') && !spec.contains('\u{2325}'), "{spec} is a spec, not glyphs");
                let pc = crate::pages::home::platform::caps_on(spec, false);
                assert!(pc.iter().all(|c| !c.contains('\u{2318}') && !c.contains('\u{2325}') && !c.contains('\u{21e7}')), "{spec}: {pc:?}");
            }
        }
    }
}
