//! Settings on the person's data (the running app). Every value a page shows is read from and saved through the core:
//! the app settings with Main inheritance (`settingsapi`: `app_settings_get/set`, `workspace_settings_reset`,
//! `settings_reset`), the notify and privacy documents, the runtime settings and the monthly spend cap (`limits`), and
//! the defaults for new pilots. The lists (workspaces, pilots, models) come from the store. A key with no home in
//! the core (voice, hand-offs, a sandbox's folders) stays a local UI setting (`ui-settings.json`). Scenes and tests
//! without a back end read the sample in `data`.

use std::sync::Arc;

use gpui::SharedString;
use nova_data::sequence_core as core;
use nova_data::Api;
use serde_json::{json, Value};

use super::data::{self, PilotRow, Store, Val, WsRow, MAIN, PERMISSIONS};
use nova_kit::marks::{Family, MarkSpec};
use crate::pages::home::platform::{clock, this_device};

/// A model a pilot or a default can name: the agent it runs on, its id and the label the app shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub agent: String,
    pub id: String,
    pub label: SharedString,
}

/// What the pages list from the person's store.
#[derive(Clone, Debug, Default)]
pub struct Lists {
    pub workspaces: Vec<WsRow>,
    pub pilots: Vec<PilotRow>,
    pub models: Vec<Model>,
    /// Sandbox ids the person has named (a workspace's or a pilot's), beside "local".
    pub sandboxes: Vec<String>,
    /// Each pilot's mark as its profile keeps it (`None`: never chosen).
    pub marks: Vec<(SharedString, Option<MarkSpec>)>,
    /// The person's MCP servers (Settings > Tools).
    pub tools: Vec<ToolRow>,
    /// The connector catalogue with each entry's state (T46, `tools_catalog`).
    pub catalog: Vec<nova_data::seq_shell::connectors::CatalogRow>,
    /// The core's two built-in tool switches (`tool_switches_get`: "browser and computer tools", off by
    /// default). `None` when the back end does not serve them, and the Tools Built-in card stays out.
    pub builtin: Option<nova_data::seq_mcp::ToolSwitches>,
    /// This computer and the ones pilots are linked to.
    pub devices: Vec<data::Device>,
    /// The other people in the first workspace: name and role.
    pub members: Vec<(SharedString, SharedString)>,
    /// Each pilot's page (606), in roster order.
    pub details: Vec<Detail>,
    pub skills: Vec<SkillRow>,
    /// The rules files of the person's projects (Agents > Rules).
    pub rules: Vec<RuleRow>,
    /// The named Pilots New pilot can start from (`pilot_defaults_get().presets`).
    pub presets: Vec<core::teammates::Teammate>,
}

/// One rules file of a project as Agents > Rules draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct RuleRow {
    pub file: SharedString,
    pub repo: SharedString,
    pub loads_in: &'static str,
    pub edited: SharedString,
    pub text: SharedString,
    /// The file on disk (empty in the sample): Open in editor hands it to the system's editor.
    pub path: std::path::PathBuf,
}

/// The rules files that exist in the person's projects.
pub fn rules(api: &Api) -> Vec<RuleRow> {
    let projects = api.store.lock().unwrap().projects().unwrap_or_default();
    let mut out = Vec::new();
    for p in projects {
        let dir = std::path::PathBuf::from(&p.path);
        if !dir.is_dir() {
            continue;
        }
        let repo = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        for f in core::projectfiles::rule_files(&dir).into_iter().filter(|f| f.exists) {
            let loads_in = match f.path.as_str() {
                p if p.ends_with("CLAUDE.md") => "Claude only",
                p if p.starts_with(".cursor") => "Cursor only",
                _ => "Every run",
            };
            out.push(RuleRow {
                file: f.path.clone().into(),
                repo: repo.clone().into(),
                loads_in,
                edited: f.updated_at.map(when).unwrap_or_default().into(),
                text: f.text.lines().take(12).collect::<Vec<_>>().join("\n").into(),
                path: dir.join(&f.path),
            });
        }
    }
    out
}

/// Files handed to the editor, kept instead of opened when a test installs it (the test platform cannot open files).
#[derive(Default)]
pub struct Opened(pub Vec<std::path::PathBuf>);
impl gpui::Global for Opened {}

/// "+ File" on Rules (T73): writes the first rules file a project lacks (AGENTS.md first) through the core's
/// `save_rule_file` (the `rules_save` verb's body), in the first of the person's projects that lacks one.
pub fn add_rule_file(api: &Api) -> Result<std::path::PathBuf, String> {
    let projects = api.store.lock().unwrap().projects().unwrap_or_default();
    let dirs: Vec<std::path::PathBuf> = projects.iter().map(|p| std::path::PathBuf::from(&p.path)).filter(|d| d.is_dir()).collect();
    if dirs.is_empty() {
        return Err("Add a workspace folder first".into());
    }
    for dir in dirs {
        if let Some(rel) = core::projectfiles::RULE_FILES.iter().find(|r| !dir.join(r).exists()) {
            core::projectfiles::save_rule_file(&dir, rel, "# Rules\n")?;
            return Ok(dir.join(rel));
        }
    }
    Err("Every rules file exists already".into())
}

/// One pilot's page (606) on the person's data.
#[derive(Clone, Debug, PartialEq)]
pub struct Detail {
    pub id: String,
    /// The agent program it runs on (claude, codex, ...).
    pub agent: String,
    pub model: SharedString,
    pub effort: SharedString,
    pub permission: SharedString,
    pub ask_before: Vec<String>,
    pub sandbox: SharedString,
    pub spend: SharedString,
    /// What it is for, in its own words (the profile's role and job).
    pub instructions: SharedString,
    pub tools: Vec<String>,
    pub skills: Vec<String>,
    pub paused: bool,
    /// The thread it works in now.
    pub task: Option<String>,
    pub notes: usize,
    /// Its role's name ("Watch"), or empty.
    pub role: SharedString,
    /// Its profile as stored: instructions, done_when, rules, voice, memory and review.
    pub pilot: core::pilots::Pilot,
}

impl Lists {
    /// The models a pilot on `agent` can use, by label.
    pub fn models_of(&self, agent: &str) -> Vec<SharedString> {
        self.models.iter().filter(|m| m.agent == agent).map(|m| m.label.clone()).collect()
    }
}

/// One of the person's MCP servers as Settings > Tools draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolRow {
    pub id: String,
    pub name: SharedString,
    /// The brand logo the kit draws for it ("github"), else a neutral stand-in.
    pub brand: SharedString,
    /// The agents it is switched on for.
    pub agents: Vec<String>,
    /// Pilots it is switched on or off for, over the agent switch.
    pub pilots: Vec<(String, bool)>,
    /// What agents may do through it (#1051 grant row), and when it was added (store ms).
    pub grants: std::collections::BTreeSet<core::connectors::Scope>,
    pub since: i64,
    /// The catalogue entry it came from (`extra["catalog"]`, "drive"); none for a server added by hand. Disconnect's
    /// revoke page is chosen by it, never by the name.
    pub catalog: Option<SharedString>,
    /// The tools each scope covers on its server, from our table (#1051 LOW 5); none for a server with no table.
    pub covers: Vec<(core::connectors::Scope, Vec<&'static str>)>,
    /// Rule 6: sends through it run without asking each time.
    pub never_ask_sends: bool,
    /// Why its server failed when it was last asked; none while it answers, or before it was asked.
    pub broken: Option<SharedString>,
}

impl ToolRow {
    pub fn attached(&self) -> bool {
        !self.agents.is_empty()
    }
}

/// Import everything: every tool the other agents' config files list that the person does not have yet (switched on
/// for every agent program), then the skills other agents keep in the home folder (user scope only: never into
/// whatever folder the app runs in). Returns (tools, skills) added and the name of each skill that could not be read
/// (852: one bad skill never stops the rest, and never goes unsaid). `progress` hears each step as it starts (T79).
pub async fn import_found(api: std::sync::Arc<Api>, progress: impl Fn(String) + Send + Sync) -> Result<(usize, usize, Vec<String>), String> {
    let agents: Vec<String> = core::detect::KNOWN.iter().map(|k| k.0.to_string()).collect();
    let mut tools = 0;
    let scans = api.connectors_import_scan().await?;
    let n = scans.len() + 1;
    for (i, scan) in scans.into_iter().enumerate() {
        progress(reading(scan.label, i + 1, n));
        let names: Vec<String> = scan.servers.iter().filter(|s| s.skip.is_none()).map(|s| s.name.clone()).collect();
        if !names.is_empty() {
            tools += api.connectors_import(scan.source.to_string(), names, agents.clone()).await?.added.len();
        }
    }
    let (mut skills, mut failed) = (0, vec![]);
    progress(reading("skills folders", n, n));
    for s in Api::skills_import_scan(None).await?.into_iter().filter(|s| s.scope == "user") {
        match Api::skills_import(s.source, s.scope, s.dir, None).await {
            Ok(_) => skills += 1,
            Err(_) => failed.push(s.name),
        }
    }
    Ok((tools, skills, failed))
}

/// Import everything's other half (836, import all session history): each agent's past sessions under
/// `home` (or the folder its environment variable names) into the store, each a read-only thread with its own date,
/// never twice. Thousands of transcripts may be read, so each agent's run is off the async threads. Returns what came
/// in and what could not be read; only the store failing is an error.
pub async fn import_sessions(api: Arc<Api>, home: std::path::PathBuf, progress: impl Fn(String) + Send + Sync + Clone + 'static) -> Result<core::history_import::Imported, String> {
    use core::setup_import::apply::{home_var, parse_source, source_root};
    let mut all = core::history_import::Imported::default();
    for s in nova_data::seq_shell::mcp_import::SOURCES.iter() {
        let Some(agent) = parse_source(s.id()) else { continue };
        let root = source_root(agent, &home, std::env::var_os(home_var(agent)).map(std::path::PathBuf::from).as_deref());
        let n = core::history_import::session_count(agent, &root);
        if n == 0 {
            continue;
        }
        let label = s.label();
        progress(session_step(label, 0, n));
        let (api, tell, read) = (api.clone(), progress.clone(), std::sync::atomic::AtomicUsize::new(0));
        // The store is taken for each session's write only (PR 994 review): its files are listed, read, parsed and
        // redacted with the store free, so the window's own store calls never wait for a whole import.
        let put = move |s: &core::history_import::Session| {
            let put = api.store.lock().unwrap().import_session(core::setup_import::apply::source_id(agent), s);
            // How far it is, said every few sessions and at the last.
            let k = read.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            if k % 5 == 0 || k == n {
                tell(session_step(label, k, n));
            }
            put
        };
        let run = move || core::history_import::import_sessions_with(agent, &root, put).map_err(|e| e.to_string());
        let got = nova_data::seq_shell::rt::spawn_blocking(run).await.map_err(|e| e.to_string())??;
        (all.added, all.failed) = (all.added + got.added, all.failed + got.failed);
    }
    Ok(all)
}

/// Import everything's step while an agent's sessions come in: "Importing Claude Code, 120 of 214 sessions".
pub fn session_step(agent: &str, done: usize, of: usize) -> String {
    format!("Importing {agent}, {done} of {of} {}", if of == 1 { "session" } else { "sessions" })
}

/// [`import_result`] with the past sessions (836): "Imported 2 tools, 3 skills and 214 sessions", and the sessions that
/// could not be read as a count beside the skills that could not ("1 skill and 12 sessions could not be read: name").
/// With no session in or out, the skills' own line, unchanged.
pub fn import_said(tools: usize, skills: usize, failed: &[String], sessions: usize, lost: usize) -> String {
    if sessions + lost == 0 {
        return import_result(tools, skills, failed);
    }
    let n = |k: usize, one: &str| if k == 1 { format!("1 {one}") } else { format!("{k} {one}s") };
    let list = |parts: [(usize, &str); 3]| {
        let said: Vec<String> = parts.into_iter().filter(|p| p.0 > 0).map(|(k, one)| n(k, one)).collect();
        match said.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
            _ => said.concat(),
        }
    };
    let came = list([(tools, "tool"), (skills, "skill"), (sessions, "session")]);
    let came = if came.is_empty() { came } else { format!("Imported {came}") };
    if failed.is_empty() && lost == 0 {
        return came;
    }
    let names = if failed.is_empty() { String::new() } else { format!(": {}", failed_names(failed)) };
    let sep = if came.is_empty() { "" } else { "; " };
    format!("{came}{sep}{} could not be read{names}", list([(0, ""), (failed.len(), "skill"), (lost, "session")]))
}

/// The first three names, then how many more.
fn failed_names(failed: &[String]) -> String {
    let mut names = failed.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    if failed.len() > 3 {
        names += &format!(" and {} more", failed.len() - 3);
    }
    names
}

/// What Import everything says it did (852): what came in, then how many skills could not be read and the first three
/// of them by name. With none left out, the counts alone.
pub fn import_result(tools: usize, skills: usize, failed: &[String]) -> String {
    if failed.is_empty() {
        return super::import_words(tools, skills);
    }
    let names = failed_names(failed);
    // "skills" is said once: by what came in, else by what did not.
    let n = match (skills, failed.len()) {
        (1.., k) => k.to_string(),
        (0, 1) => "1 skill".into(),
        (0, k) => format!("{k} skills"),
    };
    let came = if tools + skills == 0 { String::new() } else { format!("{}; ", super::import_words(tools, skills)) };
    format!("{came}{n} could not be read: {names}")
}

/// The progress line while Import runs (T79: it says what is loading).
pub fn reading(what: &str, i: usize, n: usize) -> String {
    format!("Reading {what}: {i} of {n}")
}

/// One place Import reads (T79: it says where it imports from): the agent, the file it looks in
/// under `home`, and whether that file is there.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportSource {
    pub id: &'static str,
    pub label: &'static str,
    pub path: std::path::PathBuf,
    pub found: bool,
}

pub fn import_sources(home: &std::path::Path) -> Vec<ImportSource> {
    use nova_data::seq_shell::mcp_import::SOURCES;
    let codex = std::env::var_os("CODEX_HOME").map(std::path::PathBuf::from);
    SOURCES
        .iter()
        .map(|s| {
            let path = s.path(home, codex.as_deref());
            ImportSource { id: s.id(), label: s.label(), found: path.exists(), path }
        })
        .collect()
}

/// Each agent's past sessions on this computer (836): `(id, label, count)` for the agents with any, the transcripts
/// listed and never opened. Thousands of files can be listed, so it runs off the UI thread.
pub fn session_counts(home: &std::path::Path) -> Vec<(&'static str, &'static str, usize)> {
    session_counts_in(home, |a| std::env::var_os(core::setup_import::apply::home_var(a)).map(std::path::PathBuf::from))
}

/// [`session_counts`] with each agent's moved folder handed in (`set`: what its environment variable names, if any).
pub fn session_counts_in(home: &std::path::Path, set: impl Fn(core::setup_import::Source) -> Option<std::path::PathBuf>) -> Vec<(&'static str, &'static str, usize)> {
    use core::setup_import::apply::{parse_source, source_root};
    use nova_data::seq_shell::mcp_import::SOURCES;
    let count = |a| core::history_import::session_count(a, &source_root(a, home, set(a).as_deref()));
    SOURCES.iter().filter_map(|s| Some((s.id(), s.label(), count(parse_source(s.id())?)))).filter(|s| s.2 > 0).collect()
}

pub fn sessions_words(n: usize) -> String {
    if n == 1 { "1 session".into() } else { format!("{n} sessions") }
}

/// #1051 LOW 5: the tools each scope covers on `c`'s server (its table), scopes with none left out.
pub fn covers_of(c: &core::connectors::Connector) -> Vec<(core::connectors::Scope, Vec<&'static str>)> {
    core::connectors::Scope::ALL.into_iter().map(|s| (s, core::connectors::tools_in(c, s))).filter(|(_, t)| !t.is_empty()).collect()
}

/// The person's MCP servers.
pub fn connectors(api: &Api) -> Vec<ToolRow> {
    let s = api.store.lock().unwrap();
    s.connectors()
        .unwrap_or_default()
        .into_iter()
        .map(|c| (nova_data::seq_shell::connectors::broken_reason(&c), c))
        .map(|(broken, c)| ToolRow {
            broken: broken.map(Into::into),
            catalog: c.extra.get("catalog").and_then(|v| v.as_str()).map(|k| SharedString::from(k.to_string())),
            covers: covers_of(&c),
            brand: c.name.to_lowercase().split_whitespace().next().unwrap_or("").to_string().into(),
            name: c.name.into(),
            agents: c.providers.iter().filter(|(_, on)| **on).map(|(a, _)| a.clone()).collect(),
            pilots: c.teammates.into_iter().collect(),
            grants: c.grants,
            since: c.created_at,
            never_ask_sends: c.never_ask_sends,
            id: c.id,
        })
        .collect()
}

/// The computers the app knows from an already-read roster.
fn devices_of(team: &[core::teammates::Teammate]) -> Vec<data::Device> {
    let mut out = vec![data::this_computer()];
    for t in team {
        let Some(d) = &t.device else { continue };
        let name = if d.name.is_empty() { format!("Computer {}", &d.key[..d.key.len().min(6)]) } else { d.name.clone() };
        if out.iter().any(|x| x.name.as_ref() == name) {
            continue;
        }
        out.push(data::Device { name: name.into(), line: "Linked, not connected".into(), kind: "laptop", online: false });
    }
    out
}

/// The computers the app knows: this one, then each one a pilot is linked to run on (the peer network's own
/// device list arrives with sync).
pub fn devices(api: &Api) -> Vec<data::Device> {
    let team = api.store.lock().unwrap().teammates().unwrap_or_default();
    devices_of(&team)
}

/// The people in a workspace besides the person (`workspace_teammates`).
pub fn members(api: &Api, workspace: Option<&str>) -> Vec<(SharedString, SharedString)> {
    let Some(ws) = workspace else { return Vec::new() };
    api.workspace_teammates(ws.to_string(), ME.to_string())
        .unwrap_or_default()
        .into_iter()
        .filter(|m| m.member_id != ME)
        .map(|m| (SharedString::from(m.name), SharedString::from(capital(&serde_json::to_value(m.role).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()))))
        .collect()
}

/// Attaches a tool to every agent, or detaches it from every agent it is on for (`connector_set` with `agents`).
pub fn attach(api: &Api, id: &str, on: bool) -> Result<(), String> {
    api.connector_set(id.to_string(), "agents".into(), Some(on)).map(drop)
}

/// Lets one pilot use a tool, or not.
pub fn let_pilot(api: &Api, id: &str, pilot: &str, on: bool) -> Result<(), String> {
    api.connector_set(id.to_string(), format!("teammate:{pilot}"), Some(on)).map(drop)
}

/// The settings on the person's data.
pub struct Real {
    pub api: Arc<Api>,
    /// The person's home folder (the app's `Paths::home`), where their own skills live.
    pub home: std::path::PathBuf,
    /// The app's data folder (`usage.db` is read from it, read-only).
    pub data: std::path::PathBuf,
    pub lists: Lists,
}

/// One skill as Settings > Skills draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct SkillRow {
    pub name: SharedString,
    pub line: SharedString,
    /// "user", "project" or "sequence" (one Sequence ships, read-only).
    pub scope: String,
    pub dir: String,
    pub enabled: bool,
}

impl SkillRow {
    /// The scope as the card's tag says it.
    pub fn scope_word(&self) -> &'static str {
        match self.scope.as_str() {
            "sequence" => "Sequence",
            "project" => "Project",
            _ => "Yours",
        }
    }
}

/// The person's skills (theirs and Sequence's own), from the folders the agents read.
pub fn skills(home: &std::path::Path) -> Vec<SkillRow> {
    core::skills::list_with_builtins(None, Some(home))
        .into_iter()
        .map(|s| SkillRow {
            name: SharedString::from(if s.name.is_empty() { s.dir.clone() } else { s.name.clone() }),
            line: s.description.into(),
            scope: s.scope,
            dir: s.dir,
            enabled: s.enabled,
        })
        .collect()
}

/// Switches one of the person's skills on or off (Sequence's own stay on).
pub fn skill_set(home: &std::path::Path, s: &SkillRow, on: bool) -> Result<(), String> {
    core::skills::set_enabled(None, Some(home), &s.scope, &s.dir, on).map(drop)
}

/// Where a settings key lives in the core.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Home {
    /// `app_settings` (Main and each workspace's overrides): the core key.
    App(&'static str),
    /// One tool's switch in `tools_enabled`.
    Tool,
    /// `notify_settings`: (section, key).
    Notify(&'static str, &'static str),
    /// `privacy`: the key.
    Privacy(&'static str),
    /// The runtime settings (`limits`): the key.
    Runtime(&'static str),
    /// The monthly spend cap (`limits`).
    Cap,
    /// The defaults for new pilots: the key.
    Defaults(&'static str),
    /// `agent-settings.json`'s `permission`: the mode runs start with. The one source the hub, new chats and Auto read
    /// (`Api::agent_settings_set`); nothing reads the app-settings key the row used to write.
    Permission,
}

/// The core home of a settings key, or `None` for a local UI setting.
pub fn home(key: &str) -> Option<Home> {
    use Home::*;
    Some(match key {
        "theme" => App("theme"),
        "text_size" => App("text_size"),
        "compact_sidebar" => App("compact_sidebar"),
        "show_marks" => App("show_marks"),
        "restore_last" => App("restore_last"),
        "confirm_thread_delete" => App("confirm_thread_delete"),
        "confirm_thread_archive" => App("confirm_thread_archive"),
        "language" => App("language"),
        "default_pilot" => App("default_pilot"),
        "default_model" => App("default_model"),
        "sandbox" => App("sandbox"),
        "permission" => Permission,
        k if k.starts_with("tool.") => Tool,
        "notify_waiting" => Notify("routes", "waiting"),
        "notify_mentions" => Notify("routes", "mentions"),
        "notify_finished" => Notify("routes", "run_finished"),
        "notify_failed" => Notify("routes", "run_failed"),
        "notify_digest" => Notify("digest", ""),
        "quiet_hours" => Notify("quiet", "on"),
        "quiet_from" => Notify("quiet", "from"),
        "quiet_to" => Notify("quiet", "to"),
        "urgent_through" => Notify("quiet", "urgent"),
        "delete_after" => Privacy("delete_after_days"),
        "touch_id" => Privacy("require_touch_id"),
        "crash_reports" => Privacy("crash_reports"),
        "usage_stats" => Privacy("usage_stats"),
        "parallel_runs" => Runtime("parallel_runs"),
        "run_timeout" => Runtime("run_timeout_min"),
        "internet" => Runtime("internet"),
        "spend_limit" => Cap,
        "new_agent" => Defaults("agent"),
        "new_model" => Defaults("model"),
        "new_permission" => Defaults("permission"),
        "new_sandbox" => Defaults("sandbox"),
        "new_spend_cap" => Defaults("spend_cap_month_usd"),
        _ => return None,
    })
}

/// The person's defaults: Full access is full autonomy (B15, named Full access). A Pilot's own
/// permission has the four words of `data::PILOT_PERMISSIONS`.
const PERMISSION_IDS: [&str; 3] = ["full_autonomy", "ask_first", "read_only"];
const INTERNET: [(&str, &str); 3] = [("approved", "Approved sites only"), ("all", "Any site"), ("none", "Off")];

fn text(s: impl Into<String>) -> Val {
    Val::Text(SharedString::from(s.into()))
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// "22:00" as the person's clock writes it.
fn hhmm_to_clock(s: &str) -> Option<String> {
    let (h, m) = s.split_once(':')?;
    Some(clock(h.parse().ok()?, m.parse().ok()?))
}

/// A clock label back to "HH:MM".
fn clock_to_hhmm(s: &str) -> Option<String> {
    (0..24u32).flat_map(|h| (0..60u32).map(move |m| (h, m))).find(|(h, m)| clock(*h, *m) == s).map(|(h, m)| format!("{h:02}:{m:02}"))
}

fn dollars_a_month(v: &Value) -> Val {
    match v.as_f64() {
        Some(usd) if usd.fract() == 0.0 => text(format!("${usd:.0} a month")),
        Some(usd) => text(format!("${usd:.2} a month")),
        None => text("Off"),
    }
}

/// A Custom spend limit typed on a Pilot (#1042): a positive dollar amount, saved like the presets; anything else is
/// refused in plain words and nothing is written (an unreadable amount must never clear the limit).
pub fn custom_spend(api: &Api, lists: &Lists, id: &str, typed: &str) -> Result<(), String> {
    match typed.trim().trim_start_matches('$').replace(',', "").parse::<f64>() {
        Ok(n) if n > 0.0 && n.is_finite() => pilot_write(api, lists, id, "spend", &format!("${n} a month")),
        _ => Err("Type the limit in dollars, like 75.".into()),
    }
}

fn parse_dollars(s: &str) -> Value {
    s.trim_start_matches('$').split_whitespace().next().and_then(|n| n.replace(',', "").parse::<f64>().ok()).map_or(Value::Null, |n| json!(n))
}

fn route_word(v: &Value) -> Val {
    text(match v.as_str() {
        Some("all_devices") => "All computers",
        Some("this_device") => this_device(),
        _ => "Off",
    })
}

fn sandbox_word(id: &str) -> String {
    if id == "local" {
        this_device().to_string()
    } else {
        id.to_string()
    }
}

impl Lists {
    fn pilot_name(&self, id: &str) -> Option<SharedString> {
        self.pilots.iter().find(|c| c.slug.as_ref() == id).map(|c| c.name.clone())
    }
    fn model_label(&self, agent: &str, id: &str) -> SharedString {
        self.models.iter().find(|m| m.agent == agent && m.id == id).map(|m| m.label.clone()).unwrap_or_else(|| SharedString::from(id.to_string()))
    }

    /// A core value as the page's word.
    pub fn to_ui(&self, key: &str, v: &Value) -> Val {
        match home(key) {
            Some(Home::App(k)) => match k {
                "theme" => text(capital(v.as_str().unwrap_or("default"))),
                // The core keeps Medium as "default".
                "text_size" => text(nova_kit::typeface::TextSize::parse(v.as_str().unwrap_or("default")).unwrap_or_default().word().to_string()),
                "compact_sidebar" | "show_marks" | "restore_last" | "confirm_thread_delete" | "confirm_thread_archive" => Val::On(v.as_bool().unwrap_or(false)),
                "language" => text(match v.as_str() {
                    Some("en") | None => "English".to_string(),
                    Some(tag) => tag.to_string(),
                }),
                "default_pilot" => match v.as_str() {
                    Some(id) => Val::Text(self.pilot_name(id).unwrap_or_else(|| SharedString::from(id.to_string()))),
                    None => text("None"),
                },
                "default_model" => match (v["provider"].as_str(), v["model"].as_str()) {
                    (Some(p), Some(m)) => Val::Text(self.model_label(p, m)),
                    _ => text("None"),
                },
                "sandbox" => text(sandbox_word(v.as_str().unwrap_or("local"))),
                _ => text(v.as_str().unwrap_or_default()),
            },
            Some(Home::Permission) => permission_word(v),
            Some(Home::Tool) => Val::On(v.as_bool().unwrap_or(false)),
            Some(Home::Notify("routes", _)) => route_word(v),
            Some(Home::Notify("digest", _)) => {
                let at = v["time"].as_str().and_then(hhmm_to_clock).unwrap_or_default();
                text(match v["channel"].as_str() {
                    Some("email") => format!("Email, {at}"),
                    Some("app") => format!("In the app, {at}"),
                    _ => "Off".to_string(),
                })
            }
            Some(Home::Notify(_, "on" | "urgent")) => Val::On(v.as_bool().unwrap_or(false)),
            Some(Home::Notify(..)) => text(v.as_str().and_then(hhmm_to_clock).unwrap_or_default()),
            Some(Home::Privacy("delete_after_days")) => text(match v.as_i64() {
                None => "Never".to_string(),
                Some(365) => "1 year".to_string(),
                Some(n) => format!("{n} days"),
            }),
            Some(Home::Privacy(_)) => Val::On(v.as_bool().unwrap_or(false)),
            Some(Home::Runtime("parallel_runs")) => text(v.as_i64().unwrap_or(3).to_string()),
            Some(Home::Runtime("run_timeout_min")) => text(match v.as_i64().unwrap_or(45) {
                60 => "1 hour".to_string(),
                n => format!("{n} min"),
            }),
            Some(Home::Runtime(_)) => text(INTERNET.iter().find(|(id, _)| v.as_str() == Some(id)).map_or("Approved sites only", |(_, w)| w)),
            Some(Home::Cap) => dollars_a_month(v),
            Some(Home::Defaults("agent")) => v["agent"].as_str().map_or_else(|| text("None"), |a| text(agent_name(a))),
            Some(Home::Defaults("model")) => match (v["agent"].as_str(), v["model"].as_str()) {
                (Some(a), Some(m)) => Val::Text(self.model_label(a, m)),
                _ => text(data::AGENT_DEFAULT),
            },
            Some(Home::Defaults("permission")) => match v.get("permission").filter(|p| !p.is_null()) {
                Some(p) => permission_word(p),
                None => text(PERMISSIONS[0]),
            },
            Some(Home::Defaults("sandbox")) => text(sandbox_word(v["sandbox"].as_str().unwrap_or("local"))),
            Some(Home::Defaults(_)) => dollars_a_month(&v["spend_cap_month_usd"]),
            None => text(""),
        }
    }

    /// A page's word as the core value; `None` when the word means nothing to the core.
    pub fn to_core(&self, key: &str, v: &Val) -> Option<Value> {
        let w = v.text();
        let w = w.as_ref();
        Some(match home(key)? {
            Home::App(k) => match k {
                "theme" => json!(w.to_lowercase()),
                "text_size" => json!(match nova_kit::typeface::TextSize::parse(w) {
                    Some(nova_kit::typeface::TextSize::Default) | None => "default".to_string(),
                    Some(s) => s.word().to_lowercase(),
                }),
                "compact_sidebar" | "show_marks" | "restore_last" | "confirm_thread_delete" | "confirm_thread_archive" => json!(v.on()),
                "language" => json!(if w == "English" { "en" } else { w }),
                "default_pilot" => match self.pilots.iter().find(|c| c.name.as_ref() == w) {
                    Some(c) => json!(c.slug.as_ref()),
                    None if w == "None" => Value::Null,
                    None => return None,
                },
                "default_model" => match self.models.iter().find(|m| m.label.as_ref() == w) {
                    Some(m) => json!({ "provider": m.agent, "model": m.id }),
                    None if w == "None" => Value::Null,
                    None => return None,
                },
                "sandbox" => json!(if w == this_device() { "local" } else { w }),
                _ => json!(w),
            },
            Home::Permission => json!(PERMISSION_IDS[PERMISSIONS.iter().position(|p| *p == w)?]),
            Home::Tool => json!(v.on()),
            Home::Notify("routes", _) => json!(match w {
                "All computers" => "all_devices",
                "Off" => "off",
                _ => "this_device",
            }),
            Home::Notify("digest", _) => {
                let (channel, at) = match w.split_once(", ") {
                    Some(("Email", at)) => ("email", at),
                    Some(("In the app", at)) => ("app", at),
                    _ => ("off", ""),
                };
                match clock_to_hhmm(at) {
                    Some(t) => json!({ "channel": channel, "time": t }),
                    None => json!({ "channel": channel }),
                }
            }
            Home::Notify(_, "on" | "urgent") => json!(v.on()),
            Home::Notify(..) => json!(clock_to_hhmm(w)?),
            Home::Privacy("delete_after_days") => match w {
                "Never" => Value::Null,
                "1 year" => json!(365),
                _ => json!(w.split_whitespace().next()?.parse::<i64>().ok()?),
            },
            Home::Privacy(_) => json!(v.on()),
            Home::Runtime("parallel_runs") => json!(w.parse::<i64>().ok()?),
            Home::Runtime("run_timeout_min") => json!(if w == "1 hour" { 60 } else { w.split_whitespace().next()?.parse::<i64>().ok()? }),
            Home::Runtime(_) => json!(INTERNET.iter().find(|(_, word)| *word == w)?.0),
            Home::Cap => parse_dollars(w),
            // The agent sets the model; picking one is the Pilot-level override, "Agent default" drops it (CM1).
            Home::Defaults("agent") => json!({ "agent": if w == "None" { Value::Null } else { json!(agent_kind(w)) }, "model": Value::Null }),
            Home::Defaults("model") => match self.models.iter().find(|m| m.label.as_ref() == w) {
                Some(m) => json!({ "agent": m.agent, "model": m.id }),
                None => json!({ "model": Value::Null }),
            },
            Home::Defaults("permission") => json!({ "permission": PERMISSION_IDS[PERMISSIONS.iter().position(|p| *p == w)?] }),
            Home::Defaults("sandbox") => json!({ "sandbox": if w == this_device() { "local" } else { w } }),
            Home::Defaults(_) => json!({ "spend_cap_month_usd": parse_dollars(w) }),
        })
    }

    /// The choices a select offers on the person's data, where they differ from the sample's.
    pub fn options(&self, key: &str) -> Option<Vec<SharedString>> {
        let mut sandboxes = vec![SharedString::from(this_device())];
        sandboxes.extend(self.sandboxes.iter().map(|s| SharedString::from(s.clone())));
        Some(match key {
            "default_pilot" => std::iter::once(SharedString::from("None")).chain(self.pilots.iter().map(|c| c.name.clone())).collect(),
            "default_model" => std::iter::once(SharedString::from("None")).chain(self.models.iter().map(|m| m.label.clone())).collect(),
            "new_agent" => {
                let known = core::detect::KNOWN.iter().filter(|(k, ..)| self.models.iter().any(|m| m.agent == *k));
                std::iter::once(SharedString::from("None")).chain(known.map(|(_, n, _)| SharedString::from(*n))).collect()
            }
            "sandbox" | "new_sandbox" | "main_space" => sandboxes,
            "memory_pilot" => std::iter::once(SharedString::from("All Pilots")).chain(self.pilots.iter().map(|c| c.name.clone())).collect(),
            "notify_waiting" | "notify_mentions" | "notify_finished" | "notify_failed" => vec!["All computers".into(), this_device().into(), "Off".into()],
            "notify_digest" => vec![format!("Email, {}", clock(8, 0)).into(), format!("In the app, {}", clock(8, 0)).into(), "Off".into()],
            _ => return None,
        })
    }
}

fn permission_word(v: &Value) -> Val {
    let v = if v.as_str() == Some("act_then_tell") { "full_autonomy" } else { v.as_str().unwrap_or_default() };
    text(PERMISSION_IDS.iter().position(|p| v == *p).map_or(PERMISSIONS[2], |i| PERMISSIONS[i]))
}

/// The engine's `agent-settings.json`: the live data folder's file the hub seeds from at boot, `turn::mode` reads
/// for new chats and Auto routes by; `Api::agent_settings_set`'s own path is the same file in the app.
fn agent_settings_path(api: &Api) -> std::path::PathBuf {
    api.live.get().map(|l| l.data.join("agent-settings.json")).unwrap_or_else(nova_data::seq_shell::agents::settings_path)
}

/// The saved agent settings, loaded before a set so everything but `permission` stays as it was.
pub(crate) fn agent_settings(api: &Api) -> core::router::AgentSettings {
    core::router::load(&agent_settings_path(api))
}

/// The first run's last answer (`skip`, `auto`, `edits`): the one mode every new chat starts in, kept where the
/// Permissions row keeps it.
pub fn set_mode(api: &Api, word: &str) -> Result<(), String> {
    let mut s = agent_settings(api);
    s.permission = serde_json::from_value(json!(word)).map_err(|e| e.to_string())?;
    // The live folder's file (the one the app's own setter writes), then the hub, so runs pick it up now.
    core::router::save(&agent_settings_path(api), &s).map_err(|e| e.to_string())?;
    api.hub.set_mode(s.permission);
    Ok(())
}

/// The row's permission id for the mode runs start with (`pilots::Permission`'s ids are the row's values).
fn mode_permission_id(m: core::approval::Mode) -> &'static str {
    use core::approval::Mode;
    match m {
        Mode::Skip => "full_autonomy",
        Mode::Auto => "act_then_tell",
        Mode::Ask => "ask_first",
        // Edits is not offered here: a mode the row does not know reads narrowest, as `permission_word` does.
        Mode::Edits => "read_only",
    }
}

/// One settings command on the Api's store.
pub fn settings(api: &Api, cmd: &str, args: Value) -> Result<Value, String> {
    core::settingsapi::call(&api.store.lock().unwrap(), cmd, &args).map_err(|e| e.message)
}

fn brand_of_agent(agent: &str) -> &'static str {
    if agent == "hermes" {
        return "hermes";
    }
    nova_kit::catalog::Provider::parse(agent).map(data::brand_of).unwrap_or("more")
}

/// The pilot's status line from its live state.
pub fn status_line(s: Option<&core::pilots::PilotStatus>) -> String {
    use core::pilots::PilotState as S;
    let Some(s) = s else { return "Idle".into() };
    match s.state {
        S::Idle => "Idle".into(),
        S::Thinking => "Thinking".into(),
        S::Searching => "Searching".into(),
        S::Reading => "Reading".into(),
        S::Writing => "Writing".into(),
        S::Working => "Working".into(),
        S::Waiting => "Needs you".into(),
        S::Error => "Stopped on an error".into(),
        S::Done => "Done".into(),
        S::Watching => format!("Watching {}", s.watching),
        S::Paused => "Paused".into(),
        S::HandingOff => s.task.as_deref().map_or_else(|| "Handing off".into(), |t| format!("Handed on {t}")),
    }
}

/// The models of the core's registry (the static list merged with what each installed CLI last reported).
pub fn models() -> Vec<Model> {
    let reg = nova_data::seq_shell::Api::list_models();
    reg.providers
        .iter()
        .flat_map(|p| {
            p.models.iter().map(move |m| Model {
                agent: p.id.clone(),
                id: m.id.clone(),
                label: SharedString::from(m.label.clone().unwrap_or_else(|| m.name.clone())),
            })
        })
        .collect()
}

/// The pilots' rows, pages and marks again (a pilot's status changes often while it works; the rest of the lists
/// stay).
pub fn pilots_again(api: &Api, l: &mut Lists) {
    let fresh = lists_of_pilots(api, &l.models);
    l.pilots = fresh.0;
    l.details = fresh.1;
    l.marks = fresh.2;
}

type PilotLists = (Vec<PilotRow>, Vec<Detail>, Vec<(SharedString, Option<MarkSpec>)>);

/// The fast store-only lists needed on first Settings paint (no `gh` subprocess or skill/rules disk scans).
pub fn lists_fast(api: &Api) -> Lists {
    if let Some(live) = api.live.get() {
        warm_usage(&live.data);
    }
    let models = models();
    let workspaces: Vec<WsRow> = api
        .workspaces_list(None)
        .unwrap_or_default()
        .into_iter()
        .map(|w| {
            let initials: String = w.name.split_whitespace().filter_map(|p| p.chars().next()).take(2).collect::<String>().to_uppercase();
            let n = w.projects.len();
            WsRow {
                fill: nova_kit::marks::palette::swatch((nova_kit::marks::palette::hash(&w.id) % 10) as usize).fill,
                id: w.id.into(),
                name: w.name.into(),
                initials: initials.into(),
                line: match n {
                    0 => "No projects".into(),
                    1 => "1 project".into(),
                    n => format!("{n} projects").into(),
                },
            }
        })
        .collect();
    let (team, status) = {
        let s = api.store.lock().unwrap();
        (s.teammates().unwrap_or_default(), s.pilots_status().unwrap_or_default())
    };
    let (pilots, details, marks) = lists_of_pilots_from(api, &models, &team, &status);
    let mut sandboxes: Vec<String> = team.iter().filter_map(|t| t.pilot.sandbox.clone()).filter(|s| s != "local").collect();
    sandboxes.sort();
    sandboxes.dedup();
    let devices = devices_of(&team);
    let members = members(api, workspaces.first().map(|w: &WsRow| w.id.as_ref()));
    let presets = api.pilot_defaults_get().map(|d| d.presets).unwrap_or_default();
    Lists {
        workspaces,
        pilots,
        models,
        sandboxes,
        marks,
        tools: connectors(api),
        catalog: Vec::new(),
        builtin: api.tool_switches_get().ok(),
        devices,
        members,
        details,
        skills: Vec::new(),
        rules: Vec::new(),
        presets,
    }
}

/// The lists the pages read, from the person's store.
pub fn lists(api: &Api, home: &std::path::Path) -> Lists {
    let mut out = lists_fast(api);
    out.catalog = api.tools_catalog().unwrap_or_default();
    out.skills = skills(home);
    out.rules = rules(api);
    out
}

/// A profile's mark as the generator draws it.
fn mark_spec(m: &core::pilots::Mark) -> Option<MarkSpec> {
    let family = *Family::ALL.iter().find(|f| f.name() == m.family)?;
    Some(MarkSpec {
        family,
        lines: m.lines.clamp(2, 8) as u8,
        angle: m.angle.clamp(-90, 90) as f32,
        seed: m.seed as u64,
        pattern: None,
        weight: None,
        colour: m.colour.map(|c| c as usize),
        look: None,
        rest: None,
        clock: None,
        phase: None,
    })
}

/// The pilots' rows, pages and marks from the store.
/// A Pilot with no model (deliberate: it runs its agent's default) is shown by that default's name.
pub fn default_model(agent: &str) -> SharedString {
    crate::chat::dm::default_model_word(agent).unwrap_or_else(|| SharedString::from(data::AGENT_DEFAULT))
}

fn lists_of_pilots(api: &Api, models: &[Model]) -> PilotLists {
    let (team, status) = {
        let s = api.store.lock().unwrap();
        (s.teammates().unwrap_or_default(), s.pilots_status().unwrap_or_default())
    };
    lists_of_pilots_from(api, models, &team, &status)
}

fn lists_of_pilots_from(api: &Api, models: &[Model], team: &[core::teammates::Teammate], status: &[core::pilots::PilotStatus]) -> PilotLists {
    // The first run's setup guide is seeded on Claude only because a Pilot needs an agent; it is not
    // the person's Pilot, so the list does not show it as one. Nor is a linked computer's teammate: it is the computer.
    let guide = crate::pages::foundations::first_run::guide(api);
    let pilots = team
        .iter()
        .filter(|t| guide.as_deref() != Some(t.id.as_str()) && t.device.is_none())
        .map(|t| {
            let st = status.iter().find(|s| s.id == t.id);
            let model = t.model.as_deref().map(|m| {
                models.iter().find(|x| x.agent == t.agent && x.id == m).map(|x| x.label.clone()).unwrap_or_else(|| SharedString::from(m.to_string()))
            });
            let permission = match t.pilot.permission {
                Some(p) => text(data::pilot_permission_name(serde_json::to_value(p).unwrap_or_default().as_str().unwrap_or_default())),
                None => text(PERMISSIONS[0]),
            };
            PilotRow {
                slug: t.id.clone().into(),
                name: t.name.clone().into(),
                status: status_line(st).into(),
                agent: agent_name(&t.agent).into(),
                model: model.unwrap_or_else(|| default_model(&t.agent)),
                provider: brand_of_agent(&t.agent),
                permission: permission.text(),
            }
        })
        .collect();
    let marks = team.iter().map(|t| (SharedString::from(t.id.clone()), t.pilot.mark.as_ref().and_then(mark_spec))).collect();
    let notes = mem(api, "memory_notes", json!({ "by": ME })).unwrap_or_default();
    let written = |id: &str| notes.as_array().map_or(0, |a| a.iter().filter(|n| n["pilot"].as_str() == Some(id)).count());
    let details = team
        .iter()
        .map(|t| {
            let st = status.iter().find(|s| s.id == t.id);
            let model = t.model.as_deref().map(|m| models.iter().find(|x| x.agent == t.agent && x.id == m).map(|x| x.label.clone()).unwrap_or_else(|| SharedString::from(m.to_string())));
            let permission = match t.pilot.permission {
                Some(p) => text(data::pilot_permission_name(serde_json::to_value(p).unwrap_or_default().as_str().unwrap_or_default())),
                None => text(PERMISSIONS[0]),
            };
            let instructions = [t.role.as_str(), t.job.as_str()].iter().filter(|x| !x.trim().is_empty()).cloned().collect::<Vec<_>>().join(" ");
            Detail {
                id: t.id.clone(),
                agent: t.agent.clone(),
                model: model.unwrap_or_else(|| default_model(&t.agent)),
                effort: t.effort.as_deref().map(capital).unwrap_or_else(|| "Default".into()).into(),
                permission: permission.text(),
                ask_before: t.pilot.ask_before.clone(),
                sandbox: sandbox_word(t.pilot.sandbox.as_deref().unwrap_or("local")).into(),
                spend: dollars_a_month(&t.pilot.spend_cap_month_usd.map_or(Value::Null, |v| json!(v))).text(),
                instructions: instructions.into(),
                tools: t.tools.clone().unwrap_or_default(),
                skills: t.pilot.skills.clone(),
                paused: t.pilot.paused,
                task: st.and_then(|s| s.task.clone()),
                notes: written(&t.id),
                role: core::group::role_id(&t.role).and_then(|id| core::group::ROLES.iter().find(|r| r.0 == id)).map_or("", |r| r.1).into(),
                pilot: t.pilot.clone(),
            }
        })
        .collect();
    (pilots, details, marks)
}

/// The agent program's name ("Claude Code").
pub fn agent_name(agent: &str) -> String {
    core::detect::KNOWN.iter().find(|(k, ..)| *k == agent).map(|(_, n, _)| n.to_string()).unwrap_or_else(|| capital(agent))
}

/// The settings store on the person's data: the sample's local-only defaults, then every value the core keeps, with
/// each workspace's overrides — read under one `ui_store` lock.
pub fn store(api: &Api, lists: &Lists, base: Store) -> Store {
    let mut s = base;
    let ui_store = api.ui_store();
    let (main, notify, privacy, runtime, cap, defaults, explicit_perm, ws_docs) = {
        let st = ui_store.lock().unwrap();
        let main = core::settingsapi::call(&st, "app_settings_get", &json!({})).unwrap_or_default();
        let notify = core::settingsapi::call(&st, "notify_settings_get", &json!({})).unwrap_or_default();
        let privacy = core::settingsapi::call(&st, "privacy_get", &json!({})).unwrap_or_default();
        let runtime = st.runtime_settings().ok().and_then(|r| serde_json::to_value(r).ok()).unwrap_or_default();
        let cap = st.spend_cap(&Err(String::new())).ok().and_then(|c| serde_json::to_value(c).ok()).unwrap_or_default();
        let defaults = st.pilot_defaults().ok().and_then(|d| serde_json::to_value(d).ok()).unwrap_or_default();
        let explicit_perm = st.app_settings_explicit_permission(None);
        let mut ws_docs = Vec::with_capacity(lists.workspaces.len());
        for w in &lists.workspaces {
            if let Ok(ws) = core::settingsapi::call(&st, "app_settings_get", &json!({ "workspace": w.id.as_ref() })) {
                ws_docs.push((w.id.clone(), ws));
            }
        }
        (main, notify, privacy, runtime, cap, defaults, explicit_perm, ws_docs)
    };
    for key in s.keys() {
        let v = match home(&key) {
            Some(Home::App(k)) => main["values"][k].clone(),
            Some(Home::Permission) => {
                let mode = explicit_perm.unwrap_or_else(|| agent_settings(api).permission);
                json!(mode_permission_id(mode))
            }
            Some(Home::Tool) => main["values"]["tools_enabled"][&key["tool.".len()..]].clone(),
            Some(Home::Notify(sec, "")) => notify[sec].clone(),
            Some(Home::Notify(sec, k)) => notify[sec][k].clone(),
            Some(Home::Privacy(k)) => privacy[k].clone(),
            Some(Home::Runtime(k)) => runtime[k].clone(),
            Some(Home::Cap) => cap["usd"].clone(),
            Some(Home::Defaults(_)) => defaults.clone(),
            None => continue,
        };
        // A tool the person never switched follows the default (on).
        let v = if matches!(home(&key), Some(Home::Tool)) && v.is_null() { json!(true) } else { v };
        s.set(MAIN, &key, lists.to_ui(&key, &v));
    }
    // The computer's own two switches read the machine's state, not a settings document (543).
    s.set(MAIN, "start_at_login", Val::On(api.start_at_login()));
    s.set(MAIN, "keep_awake", Val::On(api.keep_awake()));
    // The person's tools: on until switched off.
    for t in &lists.tools {
        let v = &main["values"]["tools_enabled"][&t.id];
        s.set(MAIN, &format!("tool.{}", t.id), Val::On(v.as_bool().unwrap_or(true)));
    }
    // Tools the core knows that the page does not list yet.
    if let Some(map) = main["values"]["tools_enabled"].as_object() {
        for (id, on) in map {
            s.set(MAIN, &format!("tool.{id}"), Val::On(on.as_bool().unwrap_or(true)));
        }
    }
    for (ws_id, ws) in ws_docs {
        if let Some(src) = ws["source"].as_object() {
            for (k, from) in src {
                if k == "tools_enabled" {
                    for (tool, from) in from.as_object().into_iter().flatten() {
                        if from == "workspace" {
                            let key = format!("tool.{tool}");
                            s.set(&ws_id, &key, lists.to_ui(&key, &ws["values"]["tools_enabled"][tool]));
                        }
                    }
                } else if from == "workspace" {
                    if let Some(key) = ui_key(k) {
                        s.set(&ws_id, key, lists.to_ui(key, &ws["values"][k]));
                    }
                }
            }
        }
    }
    s
}

/// The page key of a core app-settings key.
fn ui_key(core_key: &str) -> Option<&'static str> {
    ["theme", "text_size", "compact_sidebar", "show_marks", "restore_last", "language", "default_pilot", "default_model", "sandbox", "permission", "confirm_thread_delete", "confirm_thread_archive"]
        .into_iter()
        .find(|k| *k == core_key)
}

/// Saves `key` = `v` in workspace `ws` (Main for device-level keys). A workspace value equal to Main's drops the
/// override, as the page's store does. Returns the core's refusal in plain words.
pub fn write(api: &Api, lists: &Lists, main: &Store, ws: &str, key: &str, v: &Val) -> Result<(), String> {
    // The computer's own two switches act on the machine, not on a settings document (543).
    if ws == MAIN {
        match key {
            "start_at_login" => return api.start_at_login_set(v.on()),
            "keep_awake" => return api.keep_awake_set(v.on()),
            _ => {}
        }
    }
    let Some(h) = home(key) else { return Ok(()) };
    let core_v = lists.to_core(key, v).ok_or_else(|| format!("{} is not a value Sequence keeps for this setting.", v.text()))?;
    let workspace = (ws != MAIN).then_some(ws);
    // A workspace picking Main's value inherits again.
    let inherit = workspace.is_some() && main.get(MAIN, key) == *v;
    match h {
        Home::App(k) => {
            let val = if inherit { Value::Null } else { core_v };
            settings(api, "app_settings_set", json!({ "workspace": workspace, "patch": { k: val } })).map(drop)
        }
        // One mode for the whole app (agent-settings.json, the hub): a workspace never changes it (round-3 council).
        Home::Permission if workspace.is_some() => Err("Permissions apply to every workspace. Change them in Main.".into()),
        Home::Permission => {
            let mut s = agent_settings(api);
            s.permission = serde_json::from_value::<core::pilots::Permission>(core_v.clone()).map_err(|e| e.to_string())?.mode();
            api.agent_settings_set(s)?;
            settings(api, "app_settings_set", json!({ "workspace": Value::Null, "patch": { "permission": core_v } })).map(drop)
        }
        Home::Tool => {
            let tool = &key["tool.".len()..];
            let val = if inherit { Value::Null } else { core_v };
            settings(api, "app_settings_set", json!({ "workspace": workspace, "patch": { "tools_enabled": { tool: val } } })).map(drop)
        }
        Home::Notify(sec, "") => settings(api, "notify_settings_set", json!({ sec: core_v })).map(drop),
        Home::Notify(sec, k) => settings(api, "notify_settings_set", json!({ sec: { k: core_v } })).map(drop),
        Home::Privacy(k) => settings(api, "privacy_set", json!({ k: core_v })).map(drop),
        Home::Runtime(k) => api.store.lock().unwrap().set_runtime_settings(&json!({ k: core_v })).map(drop).map_err(|e| e.message),
        Home::Cap => api
            .store
            .lock()
            .unwrap()
            .set_spend_cap(core_v.as_f64(), Some(core::limits::CapPeriod::Month))
            .map(drop)
            .map_err(|e| e.message),
        Home::Defaults(_) => {
            let st = api.store.lock().unwrap();
            let mut d = serde_json::to_value(st.pilot_defaults().map_err(|e| e.message)?).unwrap_or_default();
            if let (Some(d), Some(patch)) = (d.as_object_mut(), core_v.as_object()) {
                for (k, v) in patch {
                    d.insert(k.clone(), v.clone());
                }
            }
            let d = serde_json::from_value(d).map_err(|e| e.to_string())?;
            st.set_pilot_defaults(&d).map(drop).map_err(|e| e.message)
        }
    }
}

/// Drops one override of `ws` (the source tag's x).
pub fn reset(api: &Api, ws: &str, key: &str) -> Result<(), String> {
    match home(key) {
        Some(Home::App(k)) => settings(api, "app_settings_set", json!({ "workspace": ws, "patch": { k: Value::Null } })).map(drop),
        Some(Home::Permission) => {
            // A workspace can only hold a stale app-settings override; resetting Main puts the mode itself back.
            settings(api, "app_settings_set", json!({ "workspace": ws, "patch": { "permission": Value::Null } }))?;
            if ws == MAIN {
                let mut s = agent_settings(api);
                s.permission = core::router::AgentSettings::default().permission;
                api.agent_settings_set(s).map(drop)?;
            }
            Ok(())
        }
        Some(Home::Tool) => settings(api, "app_settings_set", json!({ "workspace": ws, "patch": { "tools_enabled": { &key["tool.".len()..]: Value::Null } } })).map(drop),
        _ => Ok(()),
    }
}

/// Drops every override of `ws` ("Reset to Main").
pub fn reset_workspace(api: &Api, ws: &str) -> Result<(), String> {
    settings(api, "workspace_settings_reset", json!({ "workspace": ws })).map(drop)
}

/// Every settings document back to its default ("Reset all settings"); setup progress stays.
pub fn reset_all(api: &Api) -> Result<(), String> {
    settings(api, "settings_reset", json!({}))?;
    let mut s = agent_settings(api);
    s.permission = core::router::AgentSettings::default().permission;
    api.agent_settings_set(s).map(drop)
}

/// A store time as the app writes times: relative under a day ("2m ago"), then "Yesterday 9:05 AM", then "12 Oct".
pub fn when(ms: i64) -> String {
    use crate::pages::home::platform::{ago, stamp, Day};
    let now = nova_data::now_ms();
    let minutes = ((now - ms).max(0) / 60_000) as u32;
    if minutes < 1440 {
        return ago(minutes);
    }
    let Some((_, mo, d, h, m)) = nova_data::local_time(ms) else { return ago(minutes) };
    let yesterday = nova_data::local_time(now - 86_400_000).is_some_and(|(_, ymo, yd, ..)| (ymo, yd) == (mo, d));
    if yesterday {
        return stamp(Day::Yesterday, h, m);
    }
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{d} {}", MONTHS[(mo.clamp(1, 12) - 1) as usize])
}

/// The role menu: every role preset by its name (`group::ROLES`, Watch among them).
pub fn role_names() -> Vec<SharedString> {
    core::group::ROLES.iter().map(|r| SharedString::from(r.1)).collect()
}

/// A profile choice's words (each select's options, its first the role's default) and the value each word sends.
pub const REPLY_WORDS: [(&str, Option<u32>); 5] = [("Default", None), ("40 words", Some(40)), ("80 words", Some(80)), ("120 words", Some(120)), ("200 words", Some(200))];
pub const ASKS: [(&str, &str); 2] = [("Decide and note", "decide_and_note"), ("Ask when unclear", "ask_when_unclear")];
pub const CITES: [(&str, Option<bool>); 3] = [("Default", None), ("Cite sources", Some(true)), ("No citations", Some(false))];
pub const MEMORY_READS: [(&str, &[&str]); 3] = [("Own", &["own"]), ("Own and workspace", &["own", "workspace"]), ("Own, workspace and yours", &["own", "workspace", "person_by_grant"])];
pub const MEMORY_WRITES: [(&str, Option<&str>); 3] = [("Default", None), ("Unreviewed", Some("unreviewed")), ("Off", Some("off"))];

/// What each profile choice shows now for `c`: reply length, when unclear, citations, memory reads, memory writes.
pub fn profile_words(c: &core::pilots::Pilot) -> [SharedString; 5] {
    let v = c.voice.clone().unwrap_or_default();
    let m = c.memory.clone().unwrap_or_default();
    let pick = |w: &str| SharedString::from(w.to_string());
    [
        pick(REPLY_WORDS.iter().find(|r| r.1 == v.reply_words).map_or("Default", |r| r.0)),
        pick(ASKS.iter().find(|a| Some(a.1) == v.asks.as_deref()).map_or(ASKS[0].0, |a| a.0)),
        pick(CITES.iter().find(|r| r.1 == v.cite).map_or("Default", |r| r.0)),
        pick(MEMORY_READS.iter().find(|r| r.1.iter().map(|x| x.to_string()).collect::<Vec<_>>() == m.read).map_or("Own", |r| r.0)),
        pick(MEMORY_WRITES.iter().find(|r| r.1 == m.write.as_deref()).map_or("Default", |r| r.0)),
    ]
}

/// Who reviews the pilot's work, as the Reviewer select shows it: None, Auto, or another pilot by name.
pub fn reviewer_word(lists: &Lists, c: &core::pilots::Pilot) -> SharedString {
    match c.review.as_ref().and_then(|r| r.reviewer.as_deref()) {
        None => "None".into(),
        Some("auto") => "Auto".into(),
        Some(id) => lists.pilots.iter().find(|x| x.slug.as_ref() == id).map_or_else(|| id.to_string().into(), |x| x.name.clone()),
    }
}

/// A pilot's text fields (instructions, done_when, rules: one per line) through `pilot_set`; empty clears.
pub fn profile_text(api: &Api, id: &str, field: &str, text: &str) -> Result<(), String> {
    let text = text.trim();
    let v = match field {
        "rules" => serde_json::to_value(text.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>()).unwrap_or_default(),
        _ if text.is_empty() => Value::Null,
        _ => json!(text),
    };
    let patch: serde_json::Map<String, Value> = [(field.to_string(), v)].into_iter().collect();
    api.pilot_set(id, &Value::Object(patch)).map(drop).map_err(|e| e.message)
}

/// Writes the pilot as `<home>/.claude/agents/<id>.md`; the file's path.
pub fn export(api: &Api, id: &str, home: &std::path::Path) -> Result<String, String> {
    api.pilot_export(id, home).map(|e| e.path).map_err(|e| e.message)
}

/// A pilot field the page edits: model, effort, role, permission, sandbox, spend, and the profile's voice, memory and
/// reviewer choices.
pub fn pilot_write(api: &Api, lists: &Lists, id: &str, field: &str, word: &str) -> Result<(), String> {
    let c = || lists.details.iter().find(|d| d.id == id).map(|d| d.pilot.clone()).ok_or("That Pilot is gone.");
    let set = |patch: Value| api.pilot_set(id, &patch).map(drop).map_err(|e| e.message);
    let pick = |words: &[&str]| words.iter().position(|w| *w == word).ok_or_else(|| format!("{word} is not offered."));
    match field {
        "reply" | "asks" | "cite" => {
            let mut v = c()?.voice.unwrap_or_default();
            match field {
                "reply" => v.reply_words = REPLY_WORDS[pick(&REPLY_WORDS.map(|r| r.0))?].1,
                "asks" => v.asks = Some(ASKS[pick(&ASKS.map(|r| r.0))?].1.to_string()),
                _ => v.cite = CITES[pick(&CITES.map(|r| r.0))?].1,
            }
            set(json!({ "voice": v }))
        }
        "memory_read" | "memory_write" => {
            let mut m = c()?.memory.unwrap_or_default();
            match field {
                "memory_read" => m.read = MEMORY_READS[pick(&MEMORY_READS.map(|r| r.0))?].1.iter().map(|x| x.to_string()).collect(),
                _ => m.write = MEMORY_WRITES[pick(&MEMORY_WRITES.map(|r| r.0))?].1.map(String::from),
            }
            set(json!({ "memory": m }))
        }
        "reviewer" => {
            let mut r = c()?.review.unwrap_or_default();
            r.reviewer = match word {
                "None" => None,
                "Auto" => Some("auto".into()),
                name => Some(lists.pilots.iter().find(|x| x.name.as_ref() == name).ok_or("That Pilot is gone.")?.slug.to_string()),
            };
            set(json!({ "review": r }))
        }
        "model" | "effort" | "role" | "provider" | "agent" => {
            let t = api.store.lock().unwrap().teammates().map_err(|e| e.to_string())?.into_iter().find(|t| t.id == id).ok_or("That Pilot is gone.")?;
            let mut draft = core::teammates::Draft {
                name: t.name.clone(),
                role: t.role.clone(),
                color: t.color.clone(),
                head: t.head,
                agent: t.agent.clone(),
                model: t.model.clone(),
                effort: t.effort.clone(),
                routing: t.routing.clone(),
                tools: t.tools.clone(),
            };
            match field {
                // A new provider starts on its default model; its own models are offered next.
                "provider" => {
                    draft.agent = runs_on(word, None).ok_or("That provider is not offered.")?.0;
                    draft.model = None;
                }
                // The agent a Pilot runs on (CM1): its model is the agent's own until one is picked.
                "agent" => {
                    draft.agent = agent_kind(word);
                    draft.model = None;
                }
                "model" if word == data::AGENT_DEFAULT || word == default_model(&t.agent).as_ref() => draft.model = None,
                "model" => draft.model = Some(lists.models.iter().find(|m| m.agent == t.agent && m.label.as_ref() == word).ok_or("That model is not offered for this agent.")?.id.clone()),
                "role" => draft.role = core::group::role_id(word).ok_or("That role is not offered.")?.to_string(),
                _ => draft.effort = Some(word.to_lowercase()),
            }
            api.teammate_save(draft, Some(id.to_string()), None).map(drop)
        }
        "permission" => {
            let p = data::pilot_permission_id(word).ok_or("Not a permission.")?;
            api.pilot_set(id, &json!({ "permission": p })).map(drop).map_err(|e| e.message)
        }
        "sandbox" => api.pilot_set(id, &json!({ "sandbox": if word == this_device() { "local" } else { word } })).map(drop).map_err(|e| e.message),
        "spend" => api.pilot_set(id, &json!({ "spend_cap_month_usd": parse_dollars(word) })).map(drop).map_err(|e| e.message),
        _ => Ok(()),
    }
}

/// Names a new pilot takes, in order, until the person renames it.
const NEW_NAMES: [&str; 8] = ["Reviewer", "Wren", "Juniper", "Quill", "Sable", "Linden", "Marlow", "Vesper"];

/// Makes a new pilot with the defaults for new pilots and the mark the editor chose; its id.
pub fn hire(api: &Api, mark: &MarkSpec) -> Result<String, String> {
    let name = next_name(api)?;
    // The defaults' agent, else the first agent program on this computer.
    let has_default = api.pilot_defaults_get().ok().and_then(|d| d.agent).is_some();
    let agent = if has_default { String::new() } else { api.live.get().and_then(|l| l.detected().into_iter().next()).map(|d| d.kind).ok_or("Install an agent first (Settings, Agents).")? };
    let draft = core::teammates::Draft { name, agent, ..Default::default() };
    let t = api.pilot_create(&draft).map_err(|e| e.message)?;
    let mark = allocate_mark(api, mark, Some(&t.id));
    api.pilot_set(&t.id, &json!({ "mark": mark_json(&mark) })).map_err(|e| undo(api, &t.id, e.message))?;
    Ok(t.id)
}

/// Removes a pilot a hire just made when a later step of that hire fails, so a refusal leaves nothing behind (1062);
/// the step's reason.
fn undo(api: &Api, id: &str, why: String) -> String {
    let _ = api.teammate_remove(id.to_string());
    why
}

/// The next name a new pilot takes until the person names it.
fn next_name(api: &Api) -> Result<String, String> {
    let taken = taken_handles(api)?;
    Ok(NEW_NAMES.iter().find(|n| !taken.contains(&n.to_lowercase())).map(|n| n.to_string()).unwrap_or_else(|| {
        // The first free PilotN: a count of the taken handles repeats one once a pilot is gone.
        (1..).map(|n| format!("Pilot{n}")).find(|n| !taken.contains(&core::teammates::handle_of(n))).unwrap()
    }))
}

/// The @handles the store's teammates hold (a name's first word, and each id), which a new pilot may not take.
fn taken_handles(api: &Api) -> Result<Vec<String>, String> {
    let all = api.store.lock().unwrap().teammates().map_err(|e| e.to_string())?;
    Ok(all.into_iter().flat_map(|t| [core::teammates::handle_of(&t.name), t.id]).collect())
}

/// A preset's name, or the next free name when a pilot already holds its handle (1033: onboarding's Lead and
/// the first New Pilot's Reviewer made the same preset refuse on the next try).
fn preset_name(api: &Api, name: &str) -> Result<String, String> {
    if taken_handles(api)?.contains(&core::teammates::handle_of(name)) {
        next_name(api)
    } else {
        Ok(name.to_string())
    }
}

fn mark_json(mark: &MarkSpec) -> Value {
    json!({ "family": mark.family.name(), "lines": mark.lines, "angle": mark.angle.round() as i32, "seed": mark.seed & 0xffff_ffff, "colour": mark.colour })
}

/// The mark a new Pilot stores: its chosen (shape, swatch) look while it is still free in the workspace, else the
/// allocation (not a look in use, the newest Pilot's swatch avoided). The look rides the seed the profile keeps, so
/// every reader draws it.
fn allocate_mark(api: &Api, mark: &MarkSpec, skip: Option<&str>) -> MarkSpec {
    use nova_kit::marks::{allocate_look, look_of, seed_with, swatch_of_colour, PILOT_COLOURS};
    let mates = api.store.lock().map(|s| s.teammates().unwrap_or_default()).unwrap_or_default();
    let spec = crate::pages::home::backend::spec_of;
    let taken: Vec<(nova_kit::marks::Shape, usize)> =
        mates.iter().filter(|t| Some(t.id.as_str()) != skip).map(|t| look_of(&spec(t))).collect();
    let previous = mates.iter().rev().find(|t| Some(t.id.as_str()) != skip).map(|t| look_of(&spec(t)).1);
    let (d, mut s) = look_of(mark);
    if let Some(sw) = mark.colour.and_then(swatch_of_colour) {
        s = sw;
    }
    let (d, s) = if taken.contains(&(d, s)) { allocate_look(&taken, previous) } else { (d, s) };
    // A colour outside the seed's eight (the vivid row) is kept as picked; the look still names one of the eight.
    let colour = mark.colour.filter(|c| swatch_of_colour(*c).is_none()).unwrap_or(PILOT_COLOURS[s]);
    MarkSpec { seed: seed_with(d, s), colour: Some(colour), ..*mark }
}

/// Makes a new pilot from a named preset (`pilot_defaults_get().presets`): its name, role, agent, model and job, and
/// its profile, with the mark the editor chose; no preset is [`hire`]. Its id.
pub fn hire_from(api: &Api, preset: Option<&core::teammates::Teammate>, mark: &MarkSpec) -> Result<String, String> {
    let Some(p) = preset else { return hire(api, mark) };
    let draft = core::teammates::Draft {
        name: preset_name(api, &p.name)?,
        role: p.role.clone(),
        agent: p.agent.clone(),
        model: p.model.clone(),
        effort: p.effort.clone(),
        routing: p.routing.clone(),
        tools: p.tools.clone(),
        ..Default::default()
    };
    let t = api.pilot_create(&draft).map_err(|e| e.message)?;
    let mut profile = serde_json::to_value(&p.pilot).unwrap_or_else(|_| json!({}));
    let id = t.id;
    profile["mark"] = mark_json(&allocate_mark(api, mark, Some(&id)));
    // The access chosen for new Pilots, not the preset's own, none when that is a stored `null` (as a blank Pilot); a
    // preset whose job is to read stays read only.
    let chosen = api.pilot_defaults_get().map_err(|e| undo(api, &id, e.message))?.permission;
    if p.pilot.permission != Some(core::pilots::Permission::ReadOnly) {
        profile["permission"] = json!(chosen);
    }
    let mut t = api.pilot_set(&id, &profile).map_err(|e| undo(api, &id, e.message))?;
    t.job = p.job.clone();
    let put = api.store.lock().unwrap().put_teammate(&t).map_err(|e| e.to_string());
    put.map_err(|e| undo(api, &id, e))?;
    Ok(id)
}

/// The agent id an agent's name stands for ("Claude Code" is claude); an id stands for itself.
pub fn agent_kind(word: &str) -> String {
    core::detect::KNOWN.iter().find(|(k, n, _)| *n == word || *k == word).map(|(k, ..)| k.to_string()).unwrap_or_else(|| word.to_lowercase())
}

/// An agent's failover chain as the Failover row reads it: the agent, then the agents it falls over to ("Claude Code,
/// Codex"); "None" when it has no chain.
pub fn failover_words(agent: &str, chain: &[String]) -> String {
    if chain.is_empty() {
        return "None".into();
    }
    std::iter::once(agent).chain(chain.iter().map(String::as_str)).map(agent_name).collect::<Vec<_>>().join(" → ")
}

/// A provider's name in the registry the DM's Runs on picker reads ("Codex"), for an agent id ("codex").
pub fn provider_word(agent: &str) -> SharedString {
    let reg = nova_data::seq_shell::Api::list_models();
    reg.providers.iter().find(|p| p.id == agent).map(|p| SharedString::from(p.name.clone())).unwrap_or_else(|| agent_name(agent).into())
}

/// The agent id and model id for a provider and model as the Runs on picker words them ("Codex", "GPT-6 Luna").
pub fn runs_on(provider: &str, model: Option<&str>) -> Option<(String, Option<String>)> {
    let reg = nova_data::seq_shell::Api::list_models();
    let p = reg.providers.iter().find(|p| p.name == provider || p.id == provider)?;
    let m = model.and_then(|w| p.models.iter().find(|m| m.label.as_deref().unwrap_or(&m.name) == w || m.id == w)).map(|m| m.id.clone());
    Some((p.id.clone(), m))
}

/// New pilot as the flow chose it: from a preset or blank, with the mark, then its name and what it runs on.
pub fn hire_as(api: &Api, preset: Option<&core::teammates::Teammate>, mark: &MarkSpec, name: &str, provider: Option<&str>, model: Option<&str>, effort: Option<&str>) -> Result<String, String> {
    let runs = provider.and_then(|p| runs_on(p, model));
    // 1062: refuse a taken name or an effort the agent does not take before anything is made.
    let typed = name.trim();
    if !typed.is_empty() {
        let handle = core::teammates::handle_of(typed);
        if taken_handles(api)?.contains(&handle) {
            return Err(format!("A teammate is already called @{handle}."));
        }
    }
    if let Some(e) = effort {
        let agent = runs.as_ref().map(|(a, _)| a.clone()).or_else(|| preset.map(|p| p.agent.clone())).filter(|a| !a.is_empty());
        if let Some(agent) = agent {
            core::providers::delegate_args(&agent, None, Some(&e.to_lowercase()))?;
        }
    }
    let id = match (&runs, preset) {
        (Some((agent, _)), None) => {
            let draft = core::teammates::Draft { name: next_name(api)?, agent: agent.clone(), ..Default::default() };
            let t = api.pilot_create(&draft).map_err(|e| e.message)?;
            let mark = allocate_mark(api, mark, Some(&t.id));
            api.pilot_set(&t.id, &json!({ "mark": mark_json(&mark) })).map_err(|e| undo(api, &t.id, e.message))?;
            t.id
        }
        _ => hire_from(api, preset, mark)?,
    };
    finish_hire(api, &id, runs, name, effort).map_err(|e| undo(api, &id, e))?;
    Ok(id)
}

/// The rest of [`hire_as`] once the pilot exists: its typed name, agent, model and effort.
fn finish_hire(api: &Api, id: &str, runs: Option<(String, Option<String>)>, name: &str, effort: Option<&str>) -> Result<(), String> {
    let t = api.store.lock().unwrap().teammates().map_err(|e| e.to_string())?.into_iter().find(|t| t.id == id).ok_or("That Pilot is gone.")?;
    let mut draft = core::teammates::Draft { name: t.name.clone(), role: t.role.clone(), color: t.color.clone(), head: t.head, agent: t.agent.clone(), model: t.model.clone(), effort: t.effort.clone(), routing: t.routing.clone(), tools: t.tools.clone() };
    if !name.trim().is_empty() {
        draft.name = name.trim().to_string();
    }
    if let Some((agent, model)) = runs {
        // A preset's effort stays only when the agent it now runs on takes it (1033: Gemini CLI takes none).
        if core::providers::delegate_args(&agent, None, draft.effort.as_deref()).is_err() {
            draft.effort = None;
        }
        let same_agent = draft.agent == agent;
        draft.agent = agent;
        draft.model = model.or_else(|| {
            if same_agent {
                draft.model.clone()
            } else {
                core::providers::registry().provider(&draft.agent).and_then(|p| p.models.iter().find(|m| m.id != "default")).map(|m| m.id.clone())
            }
        });
        if let Some(model) = draft.model.clone() {
            if core::providers::delegate_args(&draft.agent, Some(&model), draft.effort.as_deref()).is_err() {
                draft.effort = core::providers::registry().provider(&draft.agent).and_then(|p| p.model(&model)).and_then(|m| m.recommended.clone());
            }
        }
    }
    if let Some(e) = effort {
        draft.effort = Some(e.to_lowercase());
    }
    api.teammate_save(draft, Some(id.to_string()), None)?;
    Ok(())
}

/// Settings > Usage on the person's data: four numbers over the last 30 days, the daily series and the top agents by
/// tokens.
#[derive(Clone, Debug, PartialEq)]
pub struct UsageView {
    /// (label, value, line).
    pub stats: Vec<(SharedString, SharedString, SharedString)>,
    /// (brand, name, tokens, share of the largest).
    pub top: Vec<(&'static str, SharedString, SharedString, f32)>,
    /// R10j: what each model, agent and project used, by range.
    pub breakdown: Breakdown,
}

/// R10j (usage like T3 Code's: tokens, sorted by dates and times): the ranges Usage's
/// breakdown offers, in days, and what it groups by.
pub const RANGES: [(u32, &str); 3] = [(7, "7 days"), (30, "30 days"), (90, "90 days")];
pub const DIMS: [&str; 3] = ["Model", "Agent", "Project"];

/// One row of the breakdown: a model, an agent or a project, its tokens over the range, and when it was last used (ms).
/// No cost: it is not relevant to the person or the users.
#[derive(Clone, Debug, PartialEq)]
pub struct UseRow {
    pub name: SharedString,
    pub tokens: u64,
    pub last: i64,
}

/// The breakdown's rows: `rows[range][dim]`, each list newest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Breakdown {
    pub rows: Vec<Vec<Vec<UseRow>>>,
}

impl Breakdown {
    /// One usage event as (model, agent, project, ts, tokens), folded into every local-day range it falls in.
    pub fn of(events: &[(String, String, String, i64, u64)], now: i64) -> Breakdown {
        Self::of_in(events, now, &nova_data::jiff::tz::TimeZone::system())
    }

    /// [`Breakdown::of`] in a named zone (a test proves the boundary independent of the machine's zone).
    pub fn of_in(events: &[(String, String, String, i64, u64)], now: i64, tz: &nova_data::jiff::tz::TimeZone) -> Breakdown {
        let mut rows = Vec::new();
        for (days, _) in RANGES {
            let since = nova_data::seq_usage::range_start_in(tz, days, now);
            let mut dims: Vec<Vec<UseRow>> = vec![Vec::new(), Vec::new(), Vec::new()];
            for (model, agent, project, ts, tokens) in events.iter().filter(|e| e.3 >= since) {
                for (d, name) in [model, agent, project].into_iter().enumerate() {
                    let name = if name.is_empty() { "Other" } else { name.as_str() };
                    match dims[d].iter_mut().find(|r| r.name.as_ref() == name) {
                        Some(r) => {
                            r.tokens += tokens;
                            r.last = r.last.max(*ts);
                        }
                        None => dims[d].push(UseRow { name: name.to_string().into(), tokens: *tokens, last: *ts }),
                    }
                }
            }
            for d in &mut dims {
                nova_data::sequence_core::sort::by(d, &|a, b| b.last.cmp(&a.last));
            }
            rows.push(dims);
        }
        Breakdown { rows }
    }

    /// The rows of a range and a grouping, sorted by column `col` of Name, Tokens, Last used (falling when `desc`).
    pub fn sorted(&self, range: usize, dim: usize, col: usize, desc: bool) -> Vec<UseRow> {
        let mut out = self.rows.get(range).and_then(|r| r.get(dim)).cloned().unwrap_or_default();
        nova_data::sequence_core::sort::by(&mut out, &|a, b| {
            let o = match col {
                0 => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                1 => a.tokens.cmp(&b.tokens),
                _ => a.last.cmp(&b.last),
            };
            if desc { o.reverse() } else { o }
        });
        out
    }
}

/// The token count a usage event already carries. Provider reasoning counts are a breakdown of output tokens, not an
/// extra output on top (Codex's own `total_tokens` is input plus output while `reasoning_output_tokens` is inside output).
fn usage_event_tokens(e: &nova_data::seq_usage::UsageEvent) -> u64 {
    e.input + e.output + e.cache_write + e.cache_read
}

fn change(now: f64, before: f64) -> String {
    if before <= 0.0 {
        return String::new();
    }
    let pct = ((now - before) / before * 100.0).round() as i64;
    match pct {
        0 => "Same as the 30 days before".into(),
        p if p > 0 => format!("Up {p}% on the 30 days before"),
        p => format!("Down {}%", -p),
    }
}

pub(crate) fn tokens_word(n: u64) -> String {
    match n {
        n if n >= 1_000_000_000 => format!("{:.1}B", n as f64 / 1e9),
        n if n >= 1_000_000 => format!("{:.1}M", n as f64 / 1e6),
        n if n >= 1_000 => format!("{}K", n / 1000),
        n => n.to_string(),
    }
}

/// Settings > Usage as read last: by `usage.db`'s stamp and the local day.
static USAGE: nova_data::Kept<(nova_data::Stamp, nova_data::jiff::civil::Date), Option<UsageView>> = nova_data::Kept::new();

fn usage_version(data: &std::path::Path) -> (nova_data::Stamp, nova_data::jiff::civil::Date) {
    (nova_data::usage_stamp(data), nova_data::jiff::Zoned::now().date())
}

/// The last 30 days from `usage.db`, `None` when there is none yet. Two months of a busy person's events take a few
/// hundred ms to sum, so the view is kept by the file's stamp (and read ahead, [`warm_usage`]); after new usage a view
/// read in the last minute shows while the new one is read in the background.
pub fn usage(data: &std::path::Path) -> Option<UsageView> {
    let ver = usage_version(data);
    match USAGE.kept(data, &ver) {
        Some((v, true, _)) => v,
        Some((v, false, age)) if age < std::time::Duration::from_secs(60) => {
            warm_usage(data);
            v
        }
        _ => USAGE.get(data, ver, || read_usage(data)),
    }
}

/// Reads Settings > Usage ahead, in the background.
pub fn warm_usage(data: &std::path::Path) {
    let d = data.to_path_buf();
    USAGE.warm(data, usage_version(data), move || read_usage(&d))
}

/// The last 30 days from `usage.db` (opened read-only).
fn read_usage(data: &std::path::Path) -> Option<UsageView> {
    let u = nova_data::seq_usage::Usage::open_read_only(data.join("usage.db"), nova_data::jiff::tz::TimeZone::system()).ok()?;
    let s = u.summary(30, nova_data::now_ms(), None).ok()?;
    let spend = s.api_equivalent_usd.value;
    let sessions = s.sessions.value.total;
    let stats = vec![
        ("Spend".into(), format!("${spend:.0}").into(), change(spend, s.prior.api_equivalent_usd).into()),
        ("Sessions".into(), sessions.to_string().into(), change(sessions as f64, s.prior.sessions as f64).into()),
        ("Tokens".into(), tokens_word(s.total_tokens.value).into(), change(s.total_tokens.value as f64, s.prior.tokens as f64).into()),
        ("Cache hits".into(), format!("{:.0}%", s.cache_hit_ratio.value * 100.0).into(), SharedString::from("")),
    ];
    // The top agents by tokens, never by cost (cost is not relevant to the person or the users).
    let mut rows: Vec<(String, u64)> = Vec::new();
    for a in &s.by_agent {
        match rows.iter_mut().find(|(p, _)| *p == a.provider) {
            Some(slot) => slot.1 += a.tokens,
            None => rows.push((a.provider.clone(), a.tokens)),
        }
    }
    nova_data::sequence_core::sort::by(&mut rows, &|a, b| b.1.cmp(&a.1));
    let top_max = rows.first().map_or(0, |r| r.1);
    let top = rows
        .into_iter()
        .take(3)
        .map(|(p, n)| (brand_of_agent(&p), SharedString::from(agent_name(&p)), SharedString::from(tokens_word(n)), if top_max > 0 { (n as f64 / top_max as f64) as f32 } else { 0.0 }))
        .collect();
    // R10j: the last 90 days' events, as model, agent and project, for the breakdown.
    let now = nova_data::now_ms();
    let events: Vec<(String, String, String, i64, u64)> = u
        .events(now - 90 * 86_400_000, None)
        .unwrap_or_default()
        .into_iter()
        .map(|e| {
            let tokens = usage_event_tokens(&e);
            let project = e.project.replace('\\', "/").trim_end_matches('/').rsplit('/').next().unwrap_or_default().to_string();
            (crate::pages::home::backend::model_name(&e.model).to_string(), agent_name(&e.provider).to_string(), project, e.ts, tokens)
        })
        .collect();
    let breakdown = Breakdown::of(&events, now);
    Some(UsageView { stats, top, breakdown })
}

/// The person at this computer, as the memory store names them (the harness writes their notes as "me").
pub const ME: &str = "me";

/// One memory note as the Memory page draws it.
#[derive(Clone, Debug, PartialEq)]
pub struct NoteRow {
    pub uid: String,
    /// The entry's own id: `memory_pin`'s key.
    pub id: i64,
    pub text: SharedString,
    pub topic: SharedString,
    /// Pinned: every recall that sees it gives it first (the row's mark and Pin button).
    pub pinned: bool,
    /// Where it came from ("#site-launch", "DM"); "Memory" for a note typed in, whose author says who added it.
    pub place: SharedString,
    pub when: SharedString,
    pub pilot: Option<String>,
    /// The layer it sits in ("person", "workspace", "project", "chat", "bot").
    pub layer: SharedString,
    /// How many recalls it has been picked into.
    pub uses: i64,
    /// A run wrote it and no person has accepted it yet: turns are told it is unverified (the row's mark and Accept).
    pub unverified: bool,
    /// An entry that replaced an older one, or was itself replaced (the supersede view opens a chain).
    pub chained: bool,
    /// The team workspace whose members' Pilots share it; `None` for a Personal note (only the person's Pilots read it).
    pub workspace: Option<String>,
    /// Who added it, a person or a Pilot: (kind, id), kind "person", "teammate" or "bot".
    pub added_by: (String, String),
    /// Who keeps it now, as [`NoteRow::added_by`]: a person moves only their own notes and their Pilots'.
    pub owner: (String, String),
    /// The chat it came from, when known: the thread's id.
    pub thread: Option<i64>,
    /// A fact a conversation left: its type (`user`, `feedback`, `project` or `reference`); `None` for any other note.
    pub fact: Option<SharedString>,
    /// The Pilot of the exchange a fact came from.
    pub from_pilot: Option<String>,
    /// The chat line a fact came from: opening its chat lands there.
    pub from_turn: Option<i64>,
}

/// Whether message `id` is a line of chat `thread` in this store. A fact synced from another of the person's computers
/// names a line of that computer's store, which is none here.
pub fn is_line_of(api: &Api, thread: i64, id: i64) -> bool {
    let store = api.ui_store();
    let Ok(s) = store.lock() else {
        return false;
    };
    // `messages` reads the newest rows when it starts after 0, so the store's very first line is read from the start.
    let first = if id > 1 { s.messages(thread, id - 1, 1) } else { s.messages(thread, 0, i64::MAX) };
    first.ok().and_then(|m| m.into_iter().next()).is_some_and(|m| m.id == id)
}

/// A fact's type in the page's words: who the person is, how they want the work done, the work, where things are.
pub fn fact_word(kind: &str) -> Option<&'static str> {
    use core::memfacts::FactKind;
    Some(match FactKind::parse(kind)? {
        FactKind::User => "About you",
        FactKind::Feedback => "Feedback",
        FactKind::Project => "Project",
        FactKind::Reference => "Reference",
    })
}

fn who(v: &Value) -> (String, String) {
    (v["kind"].as_str().unwrap_or_default().to_string(), v["id"].as_str().unwrap_or_default().to_string())
}

/// A memory graph node: a note, a topic or a pilot.
#[derive(Clone, Debug, PartialEq)]
pub struct GraphNode {
    pub id: String,
    pub kind: String,
    pub label: SharedString,
    pub pilots: usize,
}

/// Settings > Memory on the person's notes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Memory {
    pub notes: Vec<NoteRow>,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<(String, String)>,
    /// The timeline: what changed, and when.
    pub timeline: Vec<(SharedString, SharedString)>,
}

fn mem(api: &Api, cmd: &str, args: Value) -> Result<Value, String> {
    core::memapi::call(&api.store.lock().unwrap(), cmd, &args).map_err(|e| e.message)
}

/// The notes the person sees (theirs, their workspaces' and the pilots'), narrowed to one pilot.
pub fn memory(api: &Api, pilot: Option<&str>) -> Memory {
    let args = json!({ "by": ME, "pilot": pilot });
    let ui_store = api.ui_store();
    let (notes, graph, timeline) = {
        let st = ui_store.lock().unwrap();
        (
            core::memapi::call(&st, "memory_notes", &args).unwrap_or_default(),
            core::memapi::call(&st, "memory_graph", &args).unwrap_or_default(),
            core::memapi::call(&st, "memory_timeline", &json!({ "by": ME, "limit": 50 })).unwrap_or_default(),
        )
    };
    let notes = notes
        .as_array()
        .into_iter()
        .flatten()
        .map(|n| NoteRow {
            uid: n["uid"].as_str().unwrap_or_default().to_string(),
            id: n["id"].as_i64().unwrap_or_default(),
            text: n["text"].as_str().unwrap_or_default().to_string().into(),
            topic: n["topic"].as_str().unwrap_or_default().to_string().into(),
            pinned: n["pinned"].as_bool().unwrap_or(false),
            place: n["source_label"]
                .as_str()
                .filter(|s| !s.is_empty() && n["origin"]["kind"] != "manual")
                .unwrap_or("Memory")
                .to_string()
                .into(),
            when: when(n["updated_at"].as_i64().unwrap_or_default()).into(),
            pilot: n["pilot"].as_str().map(str::to_string),
            layer: layer_label(n["layer"].as_str().unwrap_or_default()),
            uses: n["uses"].as_i64().unwrap_or_default(),
            unverified: n["reviewed"].as_bool() == Some(false),
            chained: n["source"]
                .as_str()
                .is_some_and(|s| s.starts_with("correction of ")),
            workspace: n["workspace"].as_str().map(str::to_string),
            added_by: who(&n["added_by"]),
            owner: who(&n["owner"]),
            thread: (n["origin"]["kind"] == "chat").then(|| n["origin"]["ref"].as_str().and_then(|r| r.parse().ok())).flatten(),
            fact: n["from_turn"].as_i64().and(n["kind"].as_str()).filter(|k| fact_word(k).is_some()).map(|k| k.to_string().into()),
            from_pilot: n["from_pilot"].as_str().map(str::to_string),
            from_turn: n["from_turn"].as_i64(),
        })
        .collect();
    let nodes = graph["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|n| GraphNode {
            id: n["id"].as_str().unwrap_or_default().to_string(),
            kind: n["kind"].as_str().unwrap_or_default().to_string(),
            label: n["label"].as_str().unwrap_or_default().to_string().into(),
            pilots: n["pilots"].as_u64().unwrap_or(0) as usize,
        })
        .collect();
    let edges = graph["edges"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|e| {
            (
                e["from"].as_str().unwrap_or_default().to_string(),
                e["to"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    let timeline = timeline["items"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| {
            let what = match m["op"].as_str() {
                Some("delete") => "Forgot",
                Some("edit") => "Edited",
                Some("restore") => "Restored",
                Some("move") => "Moved",
                Some("supersede") => "Replaced",
                _ => "Added",
            };
            let text = m["text"].as_str().unwrap_or_default();
            (
                SharedString::from(format!("{what}: {text}")),
                SharedString::from(when(m["at"].as_i64().unwrap_or_default())),
            )
        })
        .collect();
    Memory {
        notes,
        nodes,
        edges,
        timeline,
    }
}

/// A layer as a person reads it in a row: its name alone.
pub fn layer_label(layer: &str) -> SharedString {
    SharedString::from(match layer {
        "person" => "Personal",
        "workspace" | "team" => "Workspace",
        "project" => "Project",
        "chat" => "Chat",
        "bot" => "Pilot",
        _ => "Memory",
    })
}

/// One grant as the explainer draws it: the reader's id, its layer and the place key.
#[derive(Clone, Debug, PartialEq)]
pub struct GrantRow {
    pub bot: SharedString,
    pub layer: SharedString,
    /// The grant's layer key (the workspace or person it names), for Revoke.
    pub layer_key: String,
    pub by: SharedString,
}

/// The grants a person gave (Settings > Memory governs them).
pub fn grants(api: &Api) -> Vec<GrantRow> {
    let ui_store = api.ui_store();
    let val = core::memapi::call(&ui_store.lock().unwrap(), "memory_grants", &json!({ "by": ME })).unwrap_or_default();
    grants_from_value(val)
}

pub fn grants_from_value(val: Value) -> Vec<GrantRow> {
    val.as_array()
        .into_iter()
        .flatten()
        .map(|g| GrantRow {
            bot: g["bot"].as_str().unwrap_or_default().into(),
            layer: g["layer"].as_str().unwrap_or_default().into(),
            layer_key: g["layer_key"].as_str().unwrap_or_default().to_string(),
            by: g["granted_by"].as_str().unwrap_or_default().into(),
        })
        .collect()
}

/// Give `bot` the person's own notes (`on`) or take that grant back, then tell the app.
pub fn set_grant(api: &Api, bot: &str, on: bool) -> Result<(), String> {
    let (cmd, out_key) = if on {
        ("memory_grant", "granted")
    } else {
        ("memory_revoke", "revoked")
    };
    let v = mem(api, cmd, json!({ "by": ME, "bot": bot, "layer": "person" }))?;
    if on || v[out_key].as_bool().unwrap_or(false) {
        api.events.emit(core::memapi::EVENT, json!({ "bot": bot }));
        return Ok(());
    }
    Err("That grant was not there.".into())
}

/// Turn the dreams that run by themselves on or off, then tell the app.
pub fn set_dreaming(api: &Api, on: bool) -> Result<(), String> {
    mem(api, "memory_dream_set", json!({ "by": ME, "enabled": on }))?;
    api.events.emit(core::memapi::EVENT, json!({}));
    Ok(())
}

/// Bring back every note dream `id` forgot, then tell the app.
pub fn undo_dream(api: &Api, id: i64) -> Result<(), String> {
    mem(api, "memory_dream_undo", json!({ "by": ME, "id": id }))?;
    api.events.emit(core::memapi::EVENT, json!({ "dream": id }));
    Ok(())
}

/// Take back the grant row `g` exactly (bot, layer and its key).
pub fn revoke_grant(api: &Api, g: &GrantRow) -> Result<(), String> {
    let v = mem(
        api,
        "memory_revoke",
        json!({ "by": ME, "bot": g.bot, "layer": g.layer, "layer_key": g.layer_key }),
    )?;
    if v["revoked"].as_bool().unwrap_or(false) {
        api.events
            .emit(core::memapi::EVENT, json!({ "bot": g.bot }));
        return Ok(());
    }
    Err("That grant was not there.".into())
}

/// The supersede chain `uid` sits in, oldest first: `(text, when, is the note the page lists)`.
pub fn chain(api: &Api, uid: &str) -> Vec<(SharedString, SharedString, bool)> {
    let all = mem(api, "memory_chain", json!({ "by": ME, "uid": uid })).unwrap_or_default();
    let all = all.as_array().map(Vec::as_slice).unwrap_or_default();
    let last = all.len().saturating_sub(1);
    all.iter()
        .enumerate()
        .map(|(i, e)| {
            (
                SharedString::from(e["text"].as_str().unwrap_or_default().to_string()),
                SharedString::from(when(e["updated_at"].as_i64().unwrap_or_default())),
                i == last && e["superseded_by"].is_null(),
            )
        })
        .collect()
}

/// The whole memory store as pretty JSON written next to it; the file's path.
pub fn export_memory(api: &Api, folder: &std::path::Path) -> Result<String, String> {
    let x = mem(api, "memory_export", json!({ "by": ME }))?;
    let path = folder.join("memory-export.json");
    std::fs::write(
        &path,
        crate::json_to_string_pretty(&x).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

/// Forgets one note (restorable for 30 days) and tells the app, as the shell does after a memory write.
pub fn forget(api: &Api, uid: &str) -> Result<(), String> {
    mem(api, "memory_forget", json!({ "by": ME, "uid": uid }))?;
    api.events.emit(core::memapi::EVENT, json!({ "uid": uid }));
    Ok(())
}

/// Brings a forgotten note back (the store keeps it 30 days): the Forget toast's Undo.
pub fn restore(api: &Api, uid: &str) -> Result<(), String> {
    mem(api, "memory_restore", json!({ "by": ME, "uid": uid }))?;
    api.events.emit(core::memapi::EVENT, json!({ "uid": uid }));
    Ok(())
}

/// Moves a note into team workspace `to`'s shared memory, or back to the person's own (`None`), then tells the app.
pub fn move_note(api: &Api, uid: &str, to: Option<&str>) -> Result<(), String> {
    let args = match to {
        Some(ws) => json!({ "by": ME, "uid": uid, "to": "workspace", "workspace": ws }),
        None => json!({ "by": ME, "uid": uid, "to": "personal" }),
    };
    mem(api, "memory_move", args)?;
    api.events.emit(core::memapi::EVENT, json!({ "uid": uid }));
    Ok(())
}

/// One person in a team workspace, as the Memory page lists them.
#[derive(Clone, Debug, PartialEq)]
pub struct PersonRow {
    pub id: String,
    pub name: SharedString,
    /// A guest: their Pilots read the workspace's memory and they cannot add to it.
    pub guest: bool,
}

/// The team workspace the Memory page's Workspace side shows, and its people, the person first.
#[derive(Clone, Debug, PartialEq)]
pub struct TeamRow {
    pub id: String,
    pub name: SharedString,
    pub people: Vec<PersonRow>,
}

/// The team workspace the sidebar shows, else the person's first team workspace; `None` with only Personal.
pub fn team(api: &Api) -> Option<TeamRow> {
    let all: Vec<_> = api.workspaces_list(Some(ME.into())).unwrap_or_default().into_iter().filter(|w| !w.personal).collect();
    let kept = crate::pages::foundations::workspace::current_in(api);
    let w = kept.and_then(|k| all.iter().find(|w| w.id == k)).or(all.first())?;
    let members = api.store.lock().unwrap().workspace_members(&w.id).unwrap_or_default();
    let mut people: Vec<PersonRow> = members
        .into_iter()
        .map(|m| PersonRow { name: if m.member_id == ME { "You".into() } else { m.name.into() }, guest: !m.role.may_run(), id: m.member_id })
        .collect();
    if !people.iter().any(|p| p.id == ME) {
        people.push(PersonRow { id: ME.into(), name: "You".into(), guest: false });
    }
    nova_data::sequence_core::sort::by_key(&mut people, |p| p.id != ME);
    Some(TeamRow { id: w.id.clone(), name: w.name.clone().into(), people })
}

/// A note the person writes straight into team workspace `ws`'s shared memory (the Memory page's New note on its
/// Workspace side), then tells the app.
pub fn remember_in(api: &Api, ws: &str, topic: &str, body: &str) -> Result<(), String> {
    mem(api, "memory_remember", json!({ "by": ME, "layer": "workspace", "place": { "workspace": ws }, "topic": topic, "text": body }))?;
    api.events.emit(core::memapi::EVENT, json!({}));
    Ok(())
}

/// The places a new note can live on the Memory page: "Personal" (the person's own layer) first, then each project
/// by name, its folder what `memory_remember`'s `project` names.
pub fn note_scopes(api: &Api) -> Vec<(SharedString, Option<String>)> {
    let mut out = vec![(SharedString::from("Personal"), None)];
    for p in api.store.lock().unwrap().projects().unwrap_or_default() {
        let name = if p.name.is_empty() {
            p.path.rsplit(std::path::MAIN_SEPARATOR).next().unwrap_or(&p.path).to_string()
        } else {
            p.name
        };
        out.push((name.into(), Some(p.path)));
    }
    out
}

/// A note the person writes on the Memory page ("New note"): `global` keeps it on the person's own layer,
/// which every agent's turn gets; else `project` files it in that folder's own layer. Tells the app it changed.
pub fn remember(api: &Api, key: &str, body: &str, project: Option<String>, global: bool) -> Result<(), String> {
    api.memory_remember(
        if global { "personal" } else { "project" }.to_string(),
        key.to_string(),
        body.to_string(),
        None,
        project,
        None,
        None,
        global.then_some(true),
    )?;
    api.events.emit(core::memapi::EVENT, json!({}));
    Ok(())
}

/// A typed change to a note's own text (`memory_edit`): its place, topic and pin stay; the history keeps
/// every earlier text.
pub fn edit(api: &Api, uid: &str, text: &str) -> Result<(), String> {
    mem(api, "memory_edit", json!({ "by": ME, "uid": uid, "text": text }))?;
    api.events.emit(core::memapi::EVENT, json!({ "uid": uid }));
    Ok(())
}

/// Accept a note a run wrote, so turns are given it as trusted (`memory_review`), then tell the app.
pub fn accept(api: &Api, uid: &str) -> Result<(), String> {
    mem(api, "memory_review", json!({ "by": ME, "uid": uid, "accept": true }))?;
    api.events.emit(core::memapi::EVENT, json!({ "uid": uid }));
    Ok(())
}

/// What each Pilot may do on each side of the memory, where the person set it (`memory_access`); a Pilot not listed
/// is Auto, reading and writing.
pub fn access(api: &Api) -> Vec<core::memlayers::AccessRow> {
    mem(api, "memory_access", json!({ "by": ME })).ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
}

/// Sets what `pilot` may do on a side (`workspace` `None`: Personal), then tells the app. The core holds the Pilot's
/// turns, tools and writes to it.
pub fn set_access(api: &Api, workspace: Option<&str>, pilot: &str, a: core::memlayers::Access) -> Result<(), String> {
    mem(api, "memory_access_set", json!({ "by": ME, "workspace": workspace, "pilot": pilot, "read": a.read, "write": a.write }))?;
    api.events.emit(core::memapi::EVENT, json!({ "pilot": pilot }));
    Ok(())
}

/// The newest `limit` memory requests, newest first (`memory_requests`): a turn's recall or a Pilot's search, who
/// asked, their words, how many notes came back and what found them.
pub fn requests(api: &Api, limit: usize) -> Vec<core::memlayers::Request> {
    mem(api, "memory_requests", json!({ "by": ME, "limit": limit })).ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
}

/// The notes request `id` read or wrote, as they stand now (`memory_request_notes`): a change with the words it
/// replaced.
pub fn request_notes(api: &Api, id: i64) -> Vec<core::memlayers::RequestNote> {
    mem(api, "memory_request_notes", json!({ "by": ME, "id": id })).ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
}

/// Whether memory searches by meaning as well as by words (`memory_status`: an embedder is set).
pub fn vectors_on(api: &Api) -> bool {
    mem(api, "memory_status", json!({ "by": ME })).ok().and_then(|v| v["vectors"].as_bool()).unwrap_or(false)
}

/// The memory sources installed and switched on beyond the local store (`memory_sources`): each one's name.
pub fn memory_sources(api: &Api) -> Vec<SharedString> {
    mem(api, "memory_sources", json!({ "by": ME })).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default().iter().map(|s| SharedString::from(s["name"].as_str().unwrap_or_default().to_string())).collect()
}

/// The person's notes the words `q` find, best first, each with what found it (`memory_notes` with `query`): the same
/// ranking a Pilot's search and a turn's recall use.
pub fn search(api: &Api, q: &str) -> Vec<(String, core::memlayers::MatchKind)> {
    search_in(api, q).into_iter().map(|h| (h.uid, h.kind)).collect()
}

/// A note the page search found: its uid, what found it, and where its words were (`text`, `topic` or `aliases`;
/// empty when meaning alone found it).
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub uid: String,
    pub kind: core::memlayers::MatchKind,
    pub words_in: String,
}

/// [`search`] with where each hit's words were.
pub fn search_in(api: &Api, q: &str) -> Vec<Hit> {
    let found = mem(api, "memory_notes", json!({ "by": ME, "query": q })).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
    found
        .iter()
        .map(|n| Hit {
            uid: n["uid"].as_str().unwrap_or_default().to_string(),
            kind: serde_json::from_value(n["found"].clone()).unwrap_or(core::memlayers::MatchKind::Keyword),
            words_in: n["found_in"].as_str().unwrap_or_default().to_string(),
        })
        .collect()
}

/// The person opened note `uid`: it counts as used once more (`memory_opened`), as a recall into a turn does.
pub fn opened(api: &Api, uid: &str) -> Result<i64, String> {
    mem(api, "memory_opened", json!({ "by": ME, "uid": uid })).map(|v| v["uses"].as_i64().unwrap_or_default())
}

/// Pin `id` so every recall that sees it gives it first, or unpin it (`memory_pin`); its `false` is the
/// refusal a missing note gets.
pub fn pin(api: &Api, id: i64, pinned: bool) -> Result<(), String> {
    if api.memory_pin(id, pinned)? {
        api.events.emit(core::memapi::EVENT, json!({}));
        return Ok(());
    }
    Err("That note was not there.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lists() -> Lists {
        Lists {
            pilots: vec![PilotRow {
                slug: "ada".into(),
                name: "Ada".into(),
                status: "Idle".into(),
                agent: "Claude Code".into(),
                model: "".into(),
                provider: "anthropic",
                permission: PERMISSIONS[1].into(),
            }],
            models: vec![Model { agent: "claude".into(), id: "sonnet".into(), label: "Sonnet 5.5".into() }],
            ..Default::default()
        }
    }

    #[test]
    fn every_backed_word_round_trips_through_the_core_value() {
        let l = lists();
        for (key, word) in [
            ("theme", "Dark"),
            ("text_size", "Large"),
            ("language", "English"),
            ("default_pilot", "Ada"),
            ("default_pilot", "None"),
            ("default_model", "Sonnet 5.5"),
            ("sandbox", this_device()),
            ("sandbox", "mac-mini"),
            ("permission", "Ask first"),
            ("notify_waiting", "All computers"),
            ("notify_finished", this_device()),
            ("notify_failed", "Off"),
            ("delete_after", "Never"),
            ("delete_after", "90 days"),
            ("delete_after", "1 year"),
            ("parallel_runs", "6"),
            ("run_timeout", "1 hour"),
            ("run_timeout", "30 min"),
            ("internet", "Any site"),
            ("spend_limit", "$250 a month"),
            ("spend_limit", "Off"),
        ] {
            let v = text(word);
            let core_v = l.to_core(key, &v).unwrap_or_else(|| panic!("{key}: {word}"));
            assert_eq!(l.to_ui(key, &core_v), v, "{key}: {word} -> {core_v}");
        }
        let q = clock(22, 0);
        assert_eq!(l.to_core("quiet_from", &text(q.clone())), Some(json!("22:00")));
        assert_eq!(l.to_ui("quiet_from", &json!("22:00")), text(q));
        let digest = format!("Email, {}", clock(8, 0));
        assert_eq!(l.to_core("notify_digest", &text(digest.clone())), Some(json!({ "channel": "email", "time": "08:00" })));
        assert_eq!(l.to_ui("notify_digest", &json!({ "channel": "email", "time": "08:00" })), text(digest));
        assert_eq!(l.to_core("compact_sidebar", &Val::On(true)), Some(json!(true)));
        assert_eq!(l.to_core("voice_language", &text("Auto")), None, "a local setting has no core value");
        assert_eq!(l.to_core("default_pilot", &text("Nobody")), None, "a pilot that is gone is refused, not guessed");
    }

    /// A Pilot's model None is deliberate, its agent's default. The Pilots list and the
    /// Pilot's details name that default ("Opus 5.5 (default)"); never blank, never "Agent default". Picking the
    /// named default word saves None again.
    #[gpui::test]
    fn a_pilot_without_a_model_shows_its_agents_default_by_name(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("settings-default-model"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let first = Api::list_models().provider("claude").and_then(|p| p.models.first().cloned()).expect("a claude model");
        let name = first.label.clone().unwrap_or(first.name.clone());
        let tail = crate::chat::dm::DEFAULT_TAIL;
        let want = if name.ends_with(tail) { name } else { format!("{name}{tail}") };
        let mate = api.teammate_save(core::teammates::Draft { name: "Scout".into(), agent: "claude".into(), ..Default::default() }, None, None).expect("a pilot");
        assert!(api.teammates_list(None).unwrap().iter().any(|t| t.id == mate.id && t.model.is_none()), "control: no model saved");
        let (pilots, details, _) = lists_of_pilots(&api, &[]);
        let row = pilots.iter().find(|r| r.slug.as_ref() == mate.id).expect("the row");
        assert_eq!(row.model.as_ref(), want, "the list row names the default");
        let d = details.iter().find(|d| d.id == mate.id).expect("the details");
        assert_eq!(d.model.as_ref(), want, "the details name the default");
        assert!(want.len() > crate::chat::dm::DEFAULT_TAIL.len(), "a name before the tail");
        assert_eq!(default_model("claude").matches(crate::chat::dm::DEFAULT_TAIL).count(), 1, "one tail, even on the shipped default row");
    }

    /// K10: with nothing added Settings > Pilots read "Claude Code Opus 5.5 (default)": the first
    /// run's setup guide, which the run seeds on Claude only because a Pilot needs an agent. The guide is not the
    /// person's Pilot (the run lets it go when it ends), so the page does not list it; a Pilot the person made is listed.
    #[gpui::test]
    fn the_setup_guide_is_not_listed_as_a_claude_pilot(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("settings-guide-hidden"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let (guide, _) = crate::pages::foundations::first_run::open(&api, vec![]).expect("the run opens");
        assert!(api.teammates_list(None).unwrap().iter().any(|t| t.id == guide && t.agent == "claude"), "control: the guide is seeded on Claude");
        let mate = api.teammate_save(core::teammates::Draft { name: "Scout".into(), agent: "codex".into(), ..Default::default() }, None, None).expect("a pilot");
        let (pilots, _, _) = lists_of_pilots(&api, &[]);
        assert!(pilots.iter().all(|r| r.slug.as_ref() != guide), "the setup guide is not listed: {:?}", pilots.iter().map(|r| (&r.name, &r.agent, &r.model)).collect::<Vec<_>>());
        assert!(pilots.iter().any(|r| r.slug.as_ref() == mate.id), "the person's own Pilot is");
    }

    /// Pilots listed "Naid MacBook Pro, Claude Code Opus 5.5 (default)", and a computer's Agents allowed named it: the
    /// teammate a linked computer gets (its runs go there) is that computer, not a Pilot the person made. Control: the
    /// person's own Pilot is listed.
    #[gpui::test]
    fn a_linked_computer_is_not_listed_as_a_pilot(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| nova_data::install(nova_data::testing::boot_fakes("settings-device-not-pilot"), cx));
        let api = cx.update(|cx| nova_data::api(cx).unwrap());
        let mate = api.teammate_save(core::teammates::Draft { name: "Donny".into(), agent: "codex".into(), ..Default::default() }, None, None).expect("a pilot");
        nova_data::seq_shell::peers::commands::device_teammate(&api.store.lock().unwrap(), &"a".repeat(64), "Naid MacBook Pro").expect("the computer's teammate");
        assert!(api.teammates_list(None).unwrap().iter().any(|t| t.device.is_some()), "control: the computer has its teammate");
        let (pilots, _, _) = lists_of_pilots(&api, &[]);
        let names: Vec<_> = pilots.iter().map(|r| r.name.to_string()).collect();
        assert_eq!(names, ["Donny"], "the person's own Pilot alone, never the computer");
        assert!(pilots.iter().any(|r| r.slug.as_ref() == mate.id));
    }

    /// Codex fixture semantics (`rollout-2026-10-21T10-00-00-abc.jsonl`): output 700 already contains the 300 reasoning
    /// tokens, because total is input 9000 + output 700 = 9700. Tokens must not count those 300 again.
    #[test]
    fn provider_reasoning_tokens_are_not_counted_twice() {
        let mut e = nova_data::seq_usage::UsageEvent {
            provider: "codex".into(),
            account_id: "acc".into(),
            session_id: "s".into(),
            project: String::new(),
            model: "gpt-5-codex".into(),
            ts: 1,
            input: 3_000,
            output: 700,
            cache_write: 0,
            cache_read: 6_000,
            reasoning: 300,
            cost_usd: None,
            cost_source: nova_data::seq_usage::CostSource::Unpriced,
            dedupe_key: "d".into(),
            sidechain: false,
            agent_id: String::new(),
            source: nova_data::seq_usage::Source::Log,
            request_id: String::new(),
            task_class: nova_data::seq_usage::RunClass::Unknown,
        };
        assert_eq!(usage_event_tokens(&e), 9_700);
        e.reasoning = 0;
        assert_eq!(usage_event_tokens(&e), 9_700, "the visible token total is unchanged by the breakdown field");
    }
}
