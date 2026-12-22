//! Agent settings (Settings, Agents and onboarding): how Auto chooses, and the person's changes to Auto's table
//! (`sequence_core::router`). Kept in `<data dir>/agent-settings.json`. Its old `permission` field still reads and
//! changes nothing: every run of the person's own is full auto.
use sequence_core::approval::Mode;
use sequence_core::router::{self, AgentSettings, Route, Table};
use serde::Serialize;
use std::path::PathBuf;

use crate::Api;

type R<T> = Result<T, String>;

pub fn settings_path() -> PathBuf {
    crate::live::data_dir().join("agent-settings.json")
}

/// The settings plus the table Auto reads with them (the defaults with the person's cells first), for the editor.
#[derive(Debug, Serialize)]
pub struct AgentSettingsView {
    #[serde(flatten)]
    pub settings: AgentSettings,
    pub effective: Table,
    /// False on a first run (no settings file yet): the app opens setup.
    pub saved: bool,
}

pub fn view(settings: AgentSettings, saved: bool) -> AgentSettingsView {
    let effective = settings.effective_table();
    AgentSettingsView {
        settings,
        effective,
        saved,
    }
}

impl Api {
    pub async fn agent_settings_get() -> R<AgentSettingsView> {
        crate::blocking(|| {
            let path = settings_path();
            Ok(view(router::load(&path), path.exists()))
        })
        .await
    }

    /// Store the settings (refused with a sentence when a cell is not valid; nothing is written then). Their old
    /// `permission` field still reads, and changes nothing: every run of the person's own is full auto.
    pub fn agent_settings_set(&self, settings: AgentSettings) -> R<AgentSettingsView> {
        // `ui` (the rail width) is kept when the client sends none, and clamped on the way in.
        let settings = settings.keep_ui(&router::load(&settings_path()));
        router::save(&settings_path(), &settings)?;
        if let Some(live) = self.live.get() {
            live.idle_archive_wake.notify_one();
        }
        Ok(view(settings, true))
    }
}

/// The environment pair that names this app to a Claude spawn; none for other agents or when switched off.
pub fn entrypoint_env(agent: &str, settings: &AgentSettings) -> Option<(String, String)> {
    let label = settings.claude_entrypoint().filter(|_| agent == "claude")?;
    Some(("CLAUDE_CODE_ENTRYPOINT".into(), label.into()))
}

impl Api {
    /// What Auto picks for this request: the task class, then the first connected agent of the class's row for the saved
    /// mode. `available` is the connected agents in the app's order. None when nothing is connected.
    pub fn auto_route(
        prompt: String,
        role: Option<String>,
        available: Vec<String>,
    ) -> Option<Route> {
        let avail: Vec<&str> = available.iter().map(String::as_str).collect();
        router::load(&settings_path()).decide(&prompt, role.as_deref(), &avail)
    }
}

/// Settings > Agents, per agent (T69 to T71): the mode its turns run in, the agents it falls over to, a custom command run
/// on its CLI, and a handoff of a thread to the next agent. Kept in the store's key-value table under `agent.mode.<kind>`
/// and `agent.failover.<kind>`.
pub fn mode_key(kind: &str) -> String {
    format!("agent.mode.{kind}")
}

pub fn failover_key(kind: &str) -> String {
    format!("agent.failover.{kind}")
}

/// The modes a person may pick for an agent, T3 Code's three: Full access (`skip`), Auto (`auto`), Accept edits (`edits`).
/// Every agent's levels ([`levels_of`]) keep these under the same names.
pub const MODES: [Mode; 3] = [Mode::Skip, Mode::Auto, Mode::Edits];

pub use seq_providers::{
    run_access, AccessLevel, ACCEPT_EDITS, AUTO, FULL_ACCESS, PLAN, READ_ONLY,
};

/// Every level any agent has ([`seq_providers::access_levels`]).
const LEVELS: [AccessLevel; 5] = [FULL_ACCESS, AUTO, ACCEPT_EDITS, PLAN, READ_ONLY];

/// The level named `id` on any agent.
pub fn level_named(id: &str) -> Option<&'static AccessLevel> {
    LEVELS.iter().find(|l| l.id == id.trim())
}

/// The levels `kind`'s CLI has (T3 Code's `supportedRuntimeModes`; "it has to route properly to that agent's actual
/// permission systems"), widest first: Claude Code adds Plan, Codex has its own three (Read only, no Accept edits), Pi
/// has Full access alone, every ACP agent the three ([`seq_providers::access_levels`]).
pub fn levels_of(kind: &str) -> &'static [AccessLevel] {
    seq_providers::access_levels(kind)
}

/// `want` on `kind`: the same level where the agent has it, else the one whose mode is nearest; a tie goes to the one
/// that lets less run unasked.
pub fn nearest_level(want: &AccessLevel, kind: &str) -> &'static AccessLevel {
    let levels = levels_of(kind);
    let gap = |l: &AccessLevel| (l.mode.rank() as i8 - want.mode.rank() as i8).unsigned_abs();
    levels
        .iter()
        .find(|l| l.id == want.id)
        .or_else(|| levels.iter().min_by_key(|l| (gap(l), l.mode.rank())))
        .unwrap_or(&FULL_ACCESS)
}

/// The level picked for `kind` (its model picker, Settings > Agents), which its chat turns run in; one saved before that
/// the agent no longer has takes its nearest there. `None` follows the chat's own mode.
pub fn saved_level(store: &sequence_core::Store, kind: &str) -> Option<&'static AccessLevel> {
    let kept = level_named(&store.kv(&mode_key(kind)).ok().flatten()?)?;
    Some(nearest_level(kept, kind))
}

/// The mode of the level picked for `kind` ([`saved_level`]); `None` follows the chat's own mode.
pub fn saved_mode(store: &sequence_core::Store, kind: &str) -> Option<Mode> {
    saved_level(store, kind).map(|l| l.mode)
}

/// The agents `kind` falls over to, in order (empty: none chosen).
pub fn failover_chain(store: &sequence_core::Store, kind: &str) -> Vec<String> {
    store
        .kv(&failover_key(kind))
        .ok()
        .flatten()
        .and_then(|v| crate::json_from_str::<Vec<String>>(&v).ok())
        .unwrap_or_default()
}

/// A chain as saved: no blanks, not the agent itself, no repeats. No cap on its length (an old cap
/// limited failovers to four): each agent is in it once, so it is as long as the agents there are.
pub fn clean_chain(kind: &str, chain: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for k in chain.into_iter().map(|k| k.trim().to_string()) {
        if !k.is_empty() && k != kind && !out.contains(&k) {
            out.push(k);
        }
    }
    out
}

/// What a custom command printed.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CustomRun {
    pub ok: bool,
    pub output: String,
}

/// Run `command` on the CLI at `program` (the words after the program name) and capture what it prints.
pub fn custom_command_on(program: &std::path::Path, command: &str) -> R<CustomRun> {
    let args = seq_clis::agent::split_command(command);
    if args.is_empty() {
        return Err("Type a command to run".into());
    }
    let (ok, output) =
        seq_clis::agent::run_capture(program, &args, std::time::Duration::from_secs(120))?;
    Ok(CustomRun { ok, output })
}

/// The PATH a CLI's update and its `--version` run on. An app started from Finder or the Dock inherits only
/// `/usr/bin:/bin:/usr/sbin:/sbin`, where the shell finds no `claude` in `~/.local/bin` and an npm CLI's
/// `#!/usr/bin/env node` finds no node: the CLI's own folder leads, then `app_path`, the PATH the app found it on. No
/// folder twice, and no empty entry, which `sh` reads as the current folder.
pub(crate) fn update_path(program: &std::path::Path, app_path: &str) -> String {
    let mut dirs: Vec<PathBuf> = vec![];
    for d in program
        .parent()
        .map(std::path::Path::to_path_buf)
        .into_iter()
        .chain(std::env::split_paths(app_path))
    {
        if !d.as_os_str().is_empty() && !dirs.contains(&d) {
            dirs.push(d);
        }
    }
    std::env::join_paths(dirs)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| app_path.to_string())
}

/// Emit the terminal event on failure too: a failed install may have replaced or restored the CLI.
fn cli_update_run(
    name: &str,
    program: &std::path::Path,
    command: &[String],
    clis: &seq_clis::Clis,
    version_timeout: std::time::Duration,
    emit: &mut dyn FnMut(serde_json::Value),
) -> R<Option<String>> {
    emit(serde_json::json!({ "name": name, "state": "started" }));
    let result = update_selected(name, program, command, clis, version_timeout);
    match &result {
        Ok(version) => {
            emit(serde_json::json!({ "name": name, "state": "done", "version": version }))
        }
        Err(error) => emit(serde_json::json!({ "name": name, "state": "failed", "error": error })),
    }
    result.map(Some)
}

struct UpdateInstall {
    real_path: PathBuf,
    method: seq_clis::Method,
    exact: bool,
    npm_prefix: Option<String>,
}

// Settings and execution must agree on which installation the command would replace.
fn update_install(name: &str, program: &std::path::Path) -> R<UpdateInstall> {
    use seq_clis::Method;
    let tool = check_tool(name);
    let title = seq_clis::tool_name(tool);
    let real = program
        .canonicalize()
        .map_err(|e| format!("Cannot find {title}: {e}"))?;
    let real_path = seq_clis::unwrap_shim(&seq_clis::strip_verbatim(&real), &|p| {
        std::fs::read_to_string(p).ok()
    });
    let method = seq_clis::classify(&real_path);
    let mut npm_prefix = None;
    let manual = || {
        format!(
            "Use the original installer to update {title} at {}.",
            program.display()
        )
    };
    // A manager name in the path says nothing about which global installation its
    // default command would replace. Only npm can be scoped here for both install and rollback.
    let exact = match method {
        Method::Npm => {
            let package = seq_clis::npm_package(tool).ok_or_else(manual)?;
            let bin = program
                .parent()
                .ok_or_else(manual)?
                .canonicalize()
                .map_err(|_| manual())?;
            let bin = seq_clis::strip_verbatim(&bin);
            let (prefix, modules) = if cfg!(windows) {
                (bin.as_path(), "node_modules")
            } else {
                (
                    bin.parent()
                        .filter(|_| bin.ends_with("bin"))
                        .ok_or_else(manual)?,
                    "lib/node_modules",
                )
            };
            let entry = real_path.canonicalize().map_err(|_| manual())?;
            let launcher = if cfg!(windows) {
                program.file_stem()
            } else {
                program.file_name()
            };
            let entry = seq_clis::strip_verbatim(&entry);
            let relative = entry
                .strip_prefix(prefix.join(modules).join(package))
                .map_err(|_| manual())?;
            if launcher.and_then(|s| s.to_str()) != Some(tool)
                || relative
                    .iter()
                    .chain(prefix.iter())
                    .any(|part| part == "node_modules")
            {
                return Err(manual());
            }
            let prefix = prefix.to_str().ok_or_else(manual)?;
            npm_prefix = Some(prefix.into());
            true
        }
        Method::Native | Method::Unknown if !matches!(tool, "codex" | "gemini") => {
            method == Method::Native && matches!(tool, "claude" | "opencode")
        }
        _ => return Err(manual()),
    };
    Ok(UpdateInstall {
        real_path,
        method,
        exact,
        npm_prefix,
    })
}

fn exact_target<'a>(old: &str, latest: Option<&'a str>) -> Option<&'a str> {
    latest.filter(|to| {
        seq_clis::cmp_versions(to, old).is_gt()
            && seq_clis::parse_version(to).as_deref() == Some(*to)
    })
}

fn update_selected(
    name: &str,
    program: &std::path::Path,
    command: &[String],
    clis: &seq_clis::Clis,
    timeout: std::time::Duration,
) -> R<String> {
    use seq_clis::UpdateStatus;
    let tool = check_tool(name);
    let title = seq_clis::tool_name(tool);
    let UpdateInstall {
        real_path,
        method,
        exact,
        npm_prefix,
    } = update_install(name, program)?;
    let mut env = vec![("PATH".into(), update_path(program, &seq_clis::app_path()))];
    if let Some(prefix) = npm_prefix {
        env.push(("NPM_CONFIG_PREFIX".into(), prefix.clone()));
        env.push(("npm_config_prefix".into(), prefix));
    }
    let old = seq_clis::read_version_within(program, &env, timeout).ok_or_else(|| {
        format!(
            "Cannot verify the current {title} version. Check {} --version before updating.",
            program.display()
        )
    })?;
    let latest = clis.latest_known(tool).map_err(|e| e.to_string())?;
    let target = latest
        .as_deref()
        .filter(|new| seq_clis::cmp_versions(new, &old).is_gt());
    if let Some(pin) = clis.pinned(tool).map_err(|e| e.to_string())? {
        return Err(format!(
            "{title} is pinned to {}. Run seqd clis unpin {tool} before updating.",
            pin.version
        ));
    }
    crate::flows::when_idle(name, &*crate::live::ACTIVE)?;
    if exact {
        let to = exact_target(&old, latest.as_deref()).ok_or_else(|| {
            format!("No verified newer {title} version. Try again after the next check.")
        })?;
        let install = seq_clis::CliInstall {
            tool: tool.into(),
            path: program.into(),
            real_path,
            method,
            version: Some(old.clone()),
            shadowed_by: None,
            pinned: None,
        };
        let plan = seq_clis::plan(&install, to, vec![]);
        if plan.needs_privilege || !plan.pinnable || plan.argv.is_empty() {
            return Err(format!(
                "Use the original installer to update {title} at {}.",
                program.display()
            ));
        }
        let outcome = clis
            .update(
                &install,
                &plan,
                &*crate::live::ACTIVE,
                &env,
                &seq_clis::UpdateOptions::default(),
            )
            .map_err(|e| e.to_string())?;
        return match outcome.status {
            UpdateStatus::Updated => Ok(to.into()),
            UpdateStatus::RolledBack => Err(format!(
                "{title} {to} failed. Nova restored and pinned {old}. Run seqd clis unpin {tool} before retrying."
            )),
            UpdateStatus::Failed if clis.pinned(tool).map_err(|e| e.to_string())?.is_some() =>
                Err(format!("Nova could not restore {title} {old}. Repair it with the original installer, then run seqd clis unpin {tool}.")),
            _ => Err(outcome.reason.unwrap_or_else(|| format!(
                "Could not verify {title} {to}. Check {} --version and retry with the original installer.", program.display()
            ))),
        };
    }

    // Self-updaters may install a newer release than the cached one.
    let (ok, output) = seq_clis::run_capture(command, &env, std::time::Duration::from_secs(600))
        .map_err(|e| format!("Could not start {}: {e}", command[0]))?;
    if !ok {
        return Err(output
            .lines()
            .rev()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or("Update failed. Retry with the original installer.")
            .into());
    }
    let version = seq_clis::read_version_within(program, &env, timeout).ok_or_else(|| {
        format!(
            "Cannot verify {title}. Check {} --version and retry with the original installer.",
            program.display()
        )
    })?;
    if !seq_clis::cmp_versions(&version, &old).is_gt()
        || target.is_some_and(|to| seq_clis::cmp_versions(&version, to).is_lt())
    {
        return Err(format!("{title} reports {version}. No update confirmed. Check the original installer for a newer version."));
    }
    Ok(version)
}

impl Api {
    /// Settings > Providers uses the detected installation, including a custom program path.
    pub async fn cli_update(&self, name: String) -> R<Option<String>> {
        let hint =
            seq_clis::update_hint(&name).ok_or_else(|| format!("{name} has no update command"))?;
        let program = self.program(&name)?;
        let mut command = seq_clis::agent::split_command(hint);
        command[0] = program.to_string_lossy().into_owned();
        crate::flows::when_idle(&name, &*crate::live::ACTIVE)?;
        if let Some(live) = self.live.get() {
            live.close_agent_sessions(&name).await;
        }
        let clis = self.clis()?;
        let events = self.events.clone();
        crate::rt::spawn_blocking(move || {
            cli_update_run(
                &name,
                &program,
                &command,
                &clis,
                seq_clis::VERSION_TIMEOUT,
                &mut |v| events.emit("cli://update", v),
            )
        })
        .await
        .map_err(|e| e.to_string())?
    }
}

/// One installed CLI on Settings > Providers: its version, the newest the background check found, and whether it
/// updates by itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct V2CliUpdate {
    pub name: String,
    pub version: Option<String>,
    /// The newest version the background check found (`None` before its first look, or when it found none).
    pub latest: Option<String>,
    /// `latest` is newer than `version`.
    pub available: bool,
    /// Updates by itself once no turn runs on it (`auto_when_idle`); otherwise the person is told and decides.
    pub auto: bool,
    /// The selected installation has a usable update action. Execution rechecks it.
    pub can_update: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub update_note: Option<String>,
}

impl V2CliUpdate {
    fn check_install(&mut self, path: &std::path::Path, clis: &seq_clis::Clis) -> R<()> {
        if !self.can_update {
            return Ok(());
        }
        let tool = check_tool(&self.name);
        if let Some(pin) = clis.pinned(tool).map_err(|e| e.to_string())? {
            self.update_note = Some(format!(
                "Pinned to {}. Run seqd clis unpin {tool} before updating.",
                pin.version
            ));
        } else if let Some(old) = &self.version {
            match update_install(&self.name, path) {
                Ok(install)
                    if !install.exact || exact_target(old, self.latest.as_deref()).is_some() =>
                {
                    return Ok(())
                }
                Ok(_) if self.available => {
                    self.update_note = Some("Wait for a verified version before updating.".into())
                }
                Ok(_) => (),
                Err(_) => {
                    self.update_note =
                        Some("Use the original installer to update this copy.".into())
                }
            }
        } else {
            self.update_note = Some("Check the installed version before updating.".into());
        }
        self.can_update = false;
        Ok(())
    }
}

/// The name the background check keeps `cli` under (`seq_clis::TOOLS`): Cursor's card is `cursor`, its tool
/// `cursor-agent`.
fn check_tool(cli: &str) -> &str {
    match cli {
        "cursor" => "cursor-agent",
        other => other,
    }
}

/// [`V2CliUpdate`] rows for `rows` (each CLI's version, as `cli_versions` reads it), from what `clis` holds.
pub fn cli_update_rows(rows: &[seq_clis::CliVersion], clis: &seq_clis::Clis) -> Vec<V2CliUpdate> {
    rows.iter()
        .map(|r| {
            let tool = check_tool(&r.name);
            let latest = clis.latest_known(tool).ok().flatten();
            let available = match (&r.version, &latest) {
                (Some(have), Some(new)) => {
                    seq_clis::cmp_versions(new, have) == std::cmp::Ordering::Greater
                }
                _ => false,
            };
            V2CliUpdate {
                name: r.name.clone(),
                version: r.version.clone(),
                latest,
                available,
                auto: clis.tool_policy(tool).ok() == Some(seq_clis::ToolPolicy::AutoWhenIdle),
                can_update: seq_clis::update_hint(&r.name).is_some(),
                update_note: None,
            }
        })
        .collect()
}

impl Api {
    /// The CLI update store the background check writes (`clis.db` in the app's data folder).
    fn clis(&self) -> R<seq_clis::Clis> {
        let dir = self
            .live
            .get()
            .map(|l| l.data.clone())
            .unwrap_or_else(crate::live::data_dir);
        seq_clis::Clis::open(dir.join("clis.db")).map_err(|e| e.to_string())
    }

    /// Settings > Providers: each installed CLI's version against the newest the background check found (no network
    /// here), and whether it updates by itself.
    pub async fn cli_updates(&self) -> R<Vec<V2CliUpdate>> {
        let found = match self.live.get() {
            Some(l) => l.detected(),
            None => seq_clis::detect(),
        };
        let clis = self.clis()?;
        crate::rt::spawn_blocking(move || {
            let versions = crate::commands::cli_version_rows(&found, seq_clis::VERSION_TIMEOUT);
            let mut rows = cli_update_rows(&versions, &clis);
            for (row, cli) in rows.iter_mut().zip(&found) {
                row.check_install(&cli.path, &clis)?;
            }
            Ok(rows)
        })
        .await
        .map_err(|e| e.to_string())?
    }

    /// "Update automatically": on, the CLI updates by itself once no turn runs on it; off, the person is told about a
    /// new version and decides.
    pub fn cli_auto_update(&self, name: String, on: bool) -> R<()> {
        set_auto_update(&self.clis()?, &name, on)
    }
}

/// [`Api::cli_auto_update`] on `clis`: on is `auto_when_idle`, off is `notify` (never `off`, which hides the update).
pub fn set_auto_update(clis: &seq_clis::Clis, name: &str, on: bool) -> R<()> {
    let policy = if on {
        seq_clis::ToolPolicy::AutoWhenIdle
    } else {
        seq_clis::ToolPolicy::Notify
    };
    clis.set_tool_policy(check_tool(name), policy)
        .map_err(|e| e.to_string())
}

/// The agent the thread's next turn runs on: the one a handoff named (taken once, so the turn after goes back to what
/// the chat asks for), else `agent`.
pub fn handed_to(store: &sequence_core::Store, thread_id: i64, agent: String) -> String {
    let key = format!("thread.handoff.{thread_id}");
    match store
        .kv(&key)
        .ok()
        .flatten()
        .filter(|t| !t.trim().is_empty())
    {
        Some(to) => {
            let _ = store.set_kv(&key, "");
            to
        }
        None => agent,
    }
}

/// The row a handoff posts in the thread.
pub fn handoff_row(to: &str) -> String {
    format!("Handed off to {}", sequence_core::failover::agent_label(to))
}

fn installed(kind: &str) -> R<std::path::PathBuf> {
    program_in(seq_clis::detect(), kind)
}

/// `path` as one word of a command line: cmd.exe's on Windows, else any Unix shell's. A path either could read as more
/// than a path is refused.
fn shell_word(path: &str, cmd: bool) -> R<String> {
    let plain = |c: char| c.is_alphanumeric() || "/._-+".contains(c) || (cmd && "\\:".contains(c));
    let unsafe_in = if cmd { "\"%!^&|<>" } else { "'\\" };
    if path.chars().all(plain) {
        Ok(path.into())
    } else if path
        .chars()
        .any(|c| c.is_control() || unsafe_in.contains(c))
    {
        Err("That program is in a folder whose name a terminal cannot take.".into())
    } else if cmd {
        Ok(format!("\"{path}\""))
    } else {
        Ok(format!("'{path}'"))
    }
}

fn program_in(found: Vec<sequence_core::detect::DetectedCli>, kind: &str) -> R<std::path::PathBuf> {
    found
        .into_iter()
        .find(|d| d.kind == kind)
        .map(|d| d.path)
        .ok_or_else(|| format!("{kind} is not installed"))
}

impl Api {
    /// Where `kind`'s CLI is: the running app's detected list (fakes in tests), else this computer's PATH.
    fn program(&self, kind: &str) -> R<std::path::PathBuf> {
        match self.live.get() {
            Some(l) => program_in(l.detected(), kind),
            None => installed(kind),
        }
    }

    /// What a person types to start `kind`'s own program in the shell a terminal opens: the program alone, which runs as
    /// they set it up, on their own sign-in.
    pub fn agent_command(&self, kind: &str) -> R<String> {
        shell_word(&self.program(kind)?.to_string_lossy(), cfg!(windows))
    }

    pub fn agent_failover_get(&self, kind: String) -> R<Vec<String>> {
        Ok(failover_chain(&self.store.lock().unwrap(), &kind))
    }

    /// Save the agents `kind` falls over to when its usage runs out or its CLI is down (cleaned by [`clean_chain`]).
    pub fn agent_failover_set(&self, kind: String, chain: Vec<String>) -> R<Vec<String>> {
        let chain = clean_chain(&kind, chain);
        let body = crate::json_to_string(&chain).map_err(|e| e.to_string())?;
        self.store
            .lock()
            .unwrap()
            .set_kv(&failover_key(&kind), &body)
            .map_err(|e| e.to_string())?;
        Ok(chain)
    }

    /// Custom command: run `command` on the agent's own CLI and return what it printed, for the output card.
    pub async fn agent_custom_command(&self, kind: String, command: String) -> R<CustomRun> {
        let program = self.program(&kind)?;
        crate::rt::spawn_blocking(move || custom_command_on(&program, &command))
            .await
            .map_err(|e| e.to_string())?
    }

    /// Check an agent before it is added (OpenBot's Check, Nov 20): start `command args` in an empty folder, `initialize`
    /// and one session with no MCP servers, then stop it. Err is why it is not an ACP agent, with what it printed (a CLI
    /// started without its ACP switch asks a question and quits); Ok names it and its models, none when it needs a
    /// sign-in first.
    pub async fn agent_check_local(
        command: String,
        args: Vec<String>,
    ) -> R<seq_providers::models::AcpCheck> {
        let dir = std::env::temp_dir().join(format!(
            "seq-agent-check-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default()
        ));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let r = seq_providers::models::check_acp(
            std::path::Path::new(command.trim()),
            &args,
            &dir,
            &[],
        )
        .await
        .map_err(|e| e.to_string());
        let _ = std::fs::remove_dir_all(&dir);
        r
    }

    /// The ACP registry's agents (Nov 20, OpenBot's install list): each entry that passes every rule, each id once
    /// (`seq_providers::registry`). Err says the registry could not be read, in words.
    pub async fn agent_registry() -> R<Vec<seq_providers::registry::RegistryAgent>> {
        seq_providers::registry::parse(&registry_bytes().await?)
    }

    /// Add one agent from the ACP registry by its id: started through its npx or uvx runner on PATH, else the program
    /// it ships for this computer, downloaded (at most 512 MB, https only), checked against the registry's sha256 when
    /// it lists one, and unpacked under `<data>/agents/<id>/<version>`. Either way it is checked as an ACP agent first
    /// (`agent_check_local`'s check: Err keeps what it printed, and nothing is saved or left behind), then saved as a
    /// local agent under the registry's name. Returns its provider id and how its download was checked.
    pub async fn agent_add_registry(id: String) -> R<RegistryAdded> {
        let path = seq_clis::app_path();
        let dirs: Vec<PathBuf> = std::env::split_paths(&path)
            .filter(|d| !d.as_os_str().is_empty())
            .collect();
        let data = crate::live::data_dir();
        let platform = seq_providers::registry::platform();
        let fetch = async |url: String| {
            seq_http_bridge::get_capped(&url, DOWNLOAD_MAX, std::time::Duration::from_secs(600))
                .await
                .map_err(|e| format!("Could not download the agent: {e}"))
        };
        let added = registry_add(
            &registry_bytes().await?,
            &id,
            &dirs,
            &data,
            &platform,
            fetch,
        )
        .await?;
        sequence_core::providers::set_data_dir(&data);
        Ok(added)
    }

    /// Add local agent (#1238): any ACP agent on this computer, started as `command` with `args` as its argv (no
    /// shell). Saved in `<data dir>/agents.json` once [`sequence_core::providers::LocalAgent::check`] passes, and in the
    /// agent list at once; returns its id. The error is the words the form shows.
    pub fn agent_add_local(name: String, command: String, args: Vec<String>) -> R<String> {
        use sequence_core::providers as p;
        let agent = p::LocalAgent {
            name,
            command,
            args,
        };
        let data = crate::live::data_dir();
        let row = p::add_local_agent(p::builtin_registry(), &data, agent)?;
        p::set_data_dir(&data);
        Ok(row.id)
    }

    /// Handoff: the thread goes on with agent `to`; posts the handoff row and returns it.
    pub fn thread_handoff(&self, thread_id: i64, to: String) -> R<String> {
        let row = handoff_row(&to);
        let s = self.store.lock().unwrap();
        s.add_message(thread_id, "system", "handoff", &row)
            .map_err(|e| e.to_string())?;
        s.set_kv(&format!("thread.handoff.{thread_id}"), &to)
            .map_err(|e| e.to_string())?;
        Ok(row)
    }
}

#[cfg(test)]
mod agent_page_tests {
    use super::*;
    use sequence_core::approval::ApprovalHub;
    use sequence_core::sync::Mutex;
    use sequence_core::Store;
    use std::sync::Arc;

    fn api() -> Api {
        Api {
            store: Arc::new(Mutex::new(Store::memory_db().unwrap())),
            trace_db_path: None,
            hub: ApprovalHub::new(sequence_core::approval::Mode::Ask).0,
            socket: PathBuf::new(),
            runs: Arc::default(),
            events: Arc::new(crate::NoEvents),
            live: Default::default(),
        }
    }

    /// A fake CLI that prints its arguments, a script on this platform.
    fn fake_cli(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("seq-agent-page-{tag}-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        if cfg!(windows) {
            let p = dir.join("fake.cmd");
            std::fs::write(&p, "@echo off\r\necho ran %*\r\n").unwrap();
            p
        } else {
            let p = dir.join("fake");
            std::fs::write(&p, "#!/bin/sh\necho ran \"$@\"\n").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            p
        }
    }

    #[test]
    fn a_custom_command_runs_on_the_cli_and_returns_its_output() {
        let run = custom_command_on(&fake_cli("custom"), "mcp list").unwrap();
        assert!(run.ok, "{run:?}");
        assert_eq!(run.output.trim(), "ran mcp list");
        assert!(
            custom_command_on(&fake_cli("blank"), "  ").is_err(),
            "a blank command runs nothing"
        );
    }

    #[test]
    fn the_api_runs_a_custom_command_on_the_cli_it_finds() {
        let a = api();
        // No running back end here: the agent is looked up on PATH, and an agent that is not installed says so.
        let r =
            crate::rt::block_on(a.agent_custom_command("nosuchagent".into(), "mcp list".into()));
        assert_eq!(r.unwrap_err(), "nosuchagent is not installed");
        let found = vec![sequence_core::detect::DetectedCli {
            kind: "claude".into(),
            name: "Claude Code".into(),
            path: fake_cli("found"),
        }];
        let path = program_in(found, "claude").unwrap();
        assert_eq!(
            custom_command_on(&path, "doctor").unwrap().output.trim(),
            "ran doctor"
        );
    }

    #[test]
    fn a_handoff_posts_its_row_in_the_thread() {
        let a = api();
        let id = a
            .store
            .lock()
            .unwrap()
            .create_thread("t", "claude", None)
            .unwrap();
        let row = a.thread_handoff(id, "codex".into()).unwrap();
        assert_eq!(row, "Handed off to Codex");
        let msgs = a.store.lock().unwrap().messages(id, 0, 100).unwrap();
        assert!(
            msgs.iter().any(|m| m.body == row && m.kind == "handoff"),
            "{msgs:?}"
        );
    }

    #[test]
    fn the_next_turn_after_a_handoff_runs_on_the_agent_it_named_once() {
        let a = api();
        let id = a
            .store
            .lock()
            .unwrap()
            .create_thread("t", "claude", None)
            .unwrap();
        let s = a.store.lock().unwrap();
        assert_eq!(
            handed_to(&s, id, "claude".into()),
            "claude",
            "no handoff, no change"
        );
        drop(s);
        a.thread_handoff(id, "codex".into()).unwrap();
        let s = a.store.lock().unwrap();
        assert_eq!(handed_to(&s, id, "claude".into()), "codex");
        assert_eq!(handed_to(&s, id, "claude".into()), "claude", "taken once");
    }

    #[test]
    fn the_failover_chain_saves_cleaned_and_reads_back() {
        let a = api();
        let saved = a
            .agent_failover_set(
                "claude".into(),
                ["codex", "claude", "codex", "", "gemini", "grok", "cursor"]
                    .map(String::from)
                    .to_vec(),
            )
            .unwrap();
        // Cleaned (no blanks, not itself, once each) and never cut short: Cursor is the fourth after Claude (the old
        // cap kept three).
        assert_eq!(saved, ["codex", "gemini", "grok", "cursor"]);
        assert_eq!(a.agent_failover_get("claude".into()).unwrap(), saved);
        assert!(a.agent_failover_get("codex".into()).unwrap().is_empty());
    }

    /// Switching to an agent that lacks the level moves to its nearest, a tie to the one that lets less run unasked; a
    /// level saved before that the agent no longer has is read as that nearest.
    #[test]
    fn a_switch_maps_the_mode_to_the_agents_nearest() {
        for l in levels_of("claude") {
            assert_eq!(
                nearest_level(l, "claude"),
                l,
                "an agent that has it keeps it"
            );
            assert_eq!(
                nearest_level(l, "pi"),
                &FULL_ACCESS,
                "Pi has Full access alone"
            );
        }
        assert_eq!(
            nearest_level(&PLAN, "codex"),
            &READ_ONLY,
            "Plan and Read only both ask"
        );
        assert_eq!(nearest_level(&READ_ONLY, "claude"), &PLAN);
        assert_eq!(
            nearest_level(&ACCEPT_EDITS, "codex"),
            &READ_ONLY,
            "a tie goes down"
        );
        assert_eq!(nearest_level(&PLAN, "gemini"), &ACCEPT_EDITS);
        let a = api();
        let s = a.store.lock().unwrap();
        s.set_kv(&mode_key("codex"), "edits").unwrap();
        assert_eq!(
            saved_level(&s, "codex"),
            Some(&READ_ONLY),
            "Codex's Accept edits from before"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_one_word_in_the_shell_it_is_typed_in() {
        let (cmd, unix) = (|p| shell_word(p, true), |p| shell_word(p, false));
        assert_eq!(cmd(r"C:\npm\claude.cmd").unwrap(), r"C:\npm\claude.cmd");
        assert_eq!(
            cmd(r"C:\My Apps (2)\x.exe").unwrap(),
            r#""C:\My Apps (2)\x.exe""#
        );
        assert_eq!(unix("/opt/bin/claude").unwrap(), "/opt/bin/claude");
        assert_eq!(unix("/My Apps/$x").unwrap(), "'/My Apps/$x'");
        for path in [r"C:\%PATH%\x", r"C:\a&b\x", "C:\\a\r\nb"] {
            assert!(cmd(path).is_err(), "{path:?}");
        }
        for path in ["/it's/x", "/a\nb"] {
            assert!(unix(path).is_err(), "{path:?}");
        }
    }

    /// Settings > Providers shows each CLI's version against the newest the background check found: newer is an
    /// update, the same or older is not, an unknown version or no check yet is neither. "Update automatically" is the
    /// tool's own policy and comes back as it was set.
    #[test]
    fn each_cli_shows_its_update_and_whether_it_updates_by_itself() {
        let clis = seq_clis::Clis::memory().unwrap();
        let http = FoundHttp;
        let src = seq_clis::Sources {
            http: &http,
            registry: "http://npm",
            github: "http://gh",
        };
        clis.latest_cached(&src, "claude", 1).unwrap();
        clis.latest_cached(&src, "codex", 1).unwrap();
        clis.set_tool_policy("codex", seq_clis::ToolPolicy::AutoWhenIdle)
            .unwrap();
        let rows = [
            seq_clis::version_status("claude", Some("2.1.4")),
            seq_clis::version_status("codex", Some("0.200.0")),
            seq_clis::version_status("gemini", None),
        ];
        let got = cli_update_rows(&rows, &clis);
        let view: Vec<_> = got
            .iter()
            .map(|r| {
                (
                    r.name.as_str(),
                    r.latest.as_deref(),
                    r.available,
                    r.auto,
                    r.can_update,
                )
            })
            .collect();
        assert_eq!(
            view,
            [
                ("claude", Some("2.1.9"), true, false, true),
                ("codex", Some("0.200.0"), false, true, true),
                ("gemini", None, false, false, true),
            ]
        );
    }

    /// Cursor's card is `cursor`, but the background check keeps it as `cursor-agent` (`seq_clis::TOOLS`): the card
    /// reads what the check found and saved under that name, and its switch writes the policy the check reads.
    #[test]
    fn cursor_reads_and_sets_what_the_check_keeps_as_cursor_agent() {
        let clis = seq_clis::Clis::memory().unwrap();
        clis.latest_cached(
            &seq_clis::Sources {
                http: &CursorHttp,
                registry: "http://npm",
                github: "http://gh",
            },
            "cursor-agent",
            1,
        )
        .unwrap();
        set_auto_update(&clis, "cursor", true).unwrap();
        assert_eq!(
            clis.tool_policy("cursor-agent").unwrap(),
            seq_clis::ToolPolicy::AutoWhenIdle,
            "the policy the check reads"
        );
        let row = &cli_update_rows(
            &[seq_clis::version_status(
                "cursor",
                Some("2026.01.01-aaaaaaa"),
            )],
            &clis,
        )[0];
        assert_eq!(row.name, "cursor");
        assert_eq!(row.latest.as_deref(), Some("2026.10.01"));
        assert!(row.available && row.auto);
    }

    struct CursorHttp;
    impl seq_clis::Http for CursorHttp {
        fn get(&self, url: &str) -> seq_clis::Result<String> {
            match url {
                "https://cursor.com/install" => Ok(
                    "DOWNLOAD_URL=\"https://downloads.cursor.com/lab/2026.10.01-bbbbbbb/linux/x64/agent-cli-package.tar.gz\"".into(),
                ),
                _ => Err(seq_clis::Error::Http(format!("404 {url}"))),
            }
        }
    }

    struct FoundHttp;
    impl seq_clis::Http for FoundHttp {
        fn get(&self, url: &str) -> seq_clis::Result<String> {
            match url {
                "http://npm/@anthropic-ai/claude-code/latest" => {
                    Ok(r#"{"version":"2.1.9"}"#.into())
                }
                "http://npm/@openai/codex/latest" => Ok(r#"{"version":"0.200.0"}"#.into()),
                _ => Err(seq_clis::Error::Http(format!("404 {url}"))),
            }
        }
    }

    /// The switch writes the tool's policy where the background check reads it: on updates by itself when idle, off
    /// goes back to telling the person (never to not looking at all).
    #[test]
    fn update_automatically_sets_the_policy_the_check_reads() {
        let clis = seq_clis::Clis::memory().unwrap();
        set_auto_update(&clis, "claude", true).unwrap();
        assert_eq!(
            clis.tool_policy("claude").unwrap(),
            seq_clis::ToolPolicy::AutoWhenIdle
        );
        assert_eq!(
            clis.tool_policy("codex").unwrap(),
            seq_clis::ToolPolicy::Notify,
            "per CLI"
        );
        set_auto_update(&clis, "claude", false).unwrap();
        assert_eq!(
            clis.tool_policy("claude").unwrap(),
            seq_clis::ToolPolicy::Notify
        );
    }

    #[test]
    fn the_view_carries_the_settings_flat_and_the_effective_table() {
        let mut s = AgentSettings::default();
        s.table.entry(router::AutoMode::Saves).or_default().insert(
            router::TaskClass::Basic,
            router::Target {
                provider: "codex".into(),
                model: "gpt-6-luna".into(),
                effort: Some("low".into()),
            },
        );
        let v = serde_json::to_value(view(s, false)).unwrap();
        assert_eq!(v["saved"], false);
        // Changed contract (one starting mode): settings never saved start on Full access, was Auto.
        assert_eq!(v["permission"], "skip");
        assert_eq!(v["auto_mode"], "saves");
        assert_eq!(v["table"]["saves"]["basic"]["provider"], "codex");
        assert_eq!(v["effective"]["saves"]["basic"][0]["provider"], "codex");
        assert_eq!(v["effective"]["smart"]["3d"][0]["model"], "gpt-6-astra");
    }

    #[test]
    fn only_a_claude_spawn_gets_the_entrypoint_and_off_removes_it() {
        let on = AgentSettings::default();
        let pair = (
            "CLAUDE_CODE_ENTRYPOINT".to_string(),
            "Sequence Nova".to_string(),
        );
        assert_eq!(entrypoint_env("claude", &on), Some(pair));
        assert_eq!(entrypoint_env("codex", &on), None);
        assert_eq!(entrypoint_env("gemini", &on), None);
        let off = AgentSettings {
            claude_entrypoint_label: Some(String::new()),
            ..Default::default()
        };
        assert_eq!(entrypoint_env("claude", &off), None);
    }

    #[test]
    fn claude_entrypoint_label_rejects_vendor_client_names() {
        let dir = std::env::temp_dir().join(format!("seq-agents-label-{}", std::process::id()));
        let path = dir.join("agent-settings.json");
        let saved = AgentSettings {
            claude_entrypoint_label: Some("Sequence Nova".into()),
            ..Default::default()
        };
        router::save(&path, &saved).unwrap();
        for label in [
            "claude-vscode",
            "claude-desktop",
            "cli",
            "sdk-cli",
            "sdk-ts",
            " CLAUDE-VSCODE ",
        ] {
            let rejected = AgentSettings {
                claude_entrypoint_label: Some(label.into()),
                ..saved.clone()
            };
            let error = router::save(&path, &rejected).unwrap_err();
            assert!(error.contains("another Claude client"), "{error}");
            assert_eq!(router::load(&path), saved);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    // The fake commands use shell built-ins to change their version marker.
    fn fake_update(
        name: &str,
        program: &std::path::Path,
        command: &str,
        timeout: std::time::Duration,
        emit: &mut dyn FnMut(serde_json::Value),
    ) -> R<Option<String>> {
        let (shell, flag) = if cfg!(windows) {
            ("cmd", "/c")
        } else {
            ("sh", "-c")
        };
        cli_update_run(
            name,
            program,
            &[shell.into(), flag.into(), command.into()],
            &seq_clis::Clis::memory().unwrap(),
            timeout,
            emit,
        )
    }

    #[cfg(unix)]
    async fn settings_update(mode: &str) -> (R<Option<String>>, V2CliUpdate, String) {
        use std::fs;
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let api = crate::tests::file_api(&root);
        let bin = root.join("bin");
        let package = root.join(match mode {
            "local" => "project/node_modules/@openai/codex",
            "pnpm" => "project/node_modules/.pnpm/codex/node_modules/@openai/codex",
            "bun" => "project/.bun/node_modules/@openai/codex",
            "volta" => "project/.volta/bin",
            "brew" => "project/Caskroom/codex",
            "scoop" => "project/scoop/apps/codex",
            "winget" => "project/WinGet/Packages/codex",
            "other-prefix" => "project/lib/node_modules/@openai/codex",
            _ => "lib/node_modules/@openai/codex",
        });
        fs::create_dir_all(&package).unwrap();
        fs::create_dir(&bin).unwrap();
        let script = |path: PathBuf, body: &str| {
            fs::write(
                &path,
                format!("#!/bin/sh\ncd '{}' || exit 1\n{body}\n", root.display()),
            )
            .unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        };
        let old = match mode {
            "prerelease" => "0.201.0-beta.1",
            "current" => "0.200.0",
            _ => "0.190.0",
        };
        fs::write(root.join("version"), old).unwrap();
        for manager in ["pnpm", "bun", "volta", "brew", "scoop", "winget"] {
            script(bin.join(manager), r#"echo "$*" >> calls"#);
        }
        script(bin.join("seq-test-runtime"), "cat version");
        script(
            package.join("cli"),
            "if [ \"$(cat version)\" = 0.200.0 ]; then exec seq-test-runtime; fi; cat version",
        );
        let program = bin.join("codex");
        if mode == "standalone" {
            script(program.clone(), "cat version");
        } else {
            std::os::unix::fs::symlink(package.join("cli"), &program).unwrap();
        }
        script(
            bin.join("npm"),
            &format!(
                r#"
echo "$*" >> calls
[ "$NPM_CONFIG_PREFIX" = "$PWD" ] || exit 2
case "$*" in
  *@latest) echo 0.200.0 > version ;;
  *@0.190.0) [ "{mode}" != "unrestorable" ] || exit 1; echo 0.190.0 > version ;;
  *) echo {mode} > version ;;
esac"#
            ),
        );
        let live = crate::live::Live::new_in(
            api.store.clone(),
            api.hub.clone(),
            api.runs.clone(),
            root.join("socket"),
            root.join("seqd"),
            api.events.clone(),
            root.clone(),
            root.join("home"),
            Box::new(move || {
                vec![sequence_core::detect::DetectedCli {
                    kind: "codex".into(),
                    name: "Codex".into(),
                    path: program.clone(),
                }]
            }),
        );
        assert!(api.live.set(live).is_ok());
        if mode != "uncached" {
            api.clis()
                .unwrap()
                .latest_cached(
                    &seq_clis::Sources {
                        http: &FoundHttp,
                        registry: "http://npm",
                        github: "http://gh",
                    },
                    "codex",
                    1,
                )
                .unwrap();
        }
        assert_eq!(
            api.cli_updates().await.unwrap()[0].available,
            old == "0.190.0" && mode != "uncached"
        );
        let result = api.cli_update("codex".into()).await;
        if !matches!(mode, "broken" | "unrestorable") {
            assert!(
                api.clis().unwrap().pinned("codex").unwrap().is_none(),
                "{mode}: {result:?}"
            );
        }
        let row = api.cli_updates().await.unwrap().remove(0);
        (
            result,
            row,
            fs::read_to_string(root.join("calls")).unwrap_or_default(),
        )
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn settings_updates_the_selected_package_and_reloads_it() {
        let (result, row, calls) = settings_update("0.200.0").await;
        assert_eq!(result.unwrap().as_deref(), Some("0.200.0"));
        assert_eq!(row.version.as_deref(), Some("0.200.0"));
        assert!(!row.available);
        assert_eq!(calls.trim(), "install -g @openai/codex@0.200.0");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn settings_update_restores_a_broken_package_and_reports_the_result() {
        let (result, row, calls) = settings_update("broken").await;
        let error = result.unwrap_err();
        assert!(
            error.contains("0.190.0") && error.contains("restored"),
            "{error}"
        );
        assert_eq!(row.version.as_deref(), Some("0.190.0"));
        assert!(row.available);
        assert_eq!(calls.lines().count(), 2);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn settings_update_reports_a_failed_rollback() {
        let (result, row, calls) = settings_update("unrestorable").await;
        let error = result.unwrap_err();
        assert!(
            error.contains("restore") && error.contains("installer"),
            "{error}"
        );
        assert_eq!(row.version, None);
        assert_eq!(calls.lines().count(), 2);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn settings_update_does_not_replace_a_project_dependency_with_a_global_install() {
        let (result, row, calls) = settings_update("local").await;
        assert!(calls.is_empty(), "{calls}");
        assert!(result.unwrap_err().contains("installer"));
        assert_eq!(row.version.as_deref(), Some("0.190.0"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn settings_update_never_installs_npm_over_a_standalone_codex() {
        let (result, row, calls) = settings_update("standalone").await;
        assert!(calls.is_empty(), "{calls}");
        assert!(result.unwrap_err().contains("installer"));
        assert_eq!(row.version.as_deref(), Some("0.190.0"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn settings_update_rejects_local_pnpm_before_install_or_rollback() {
        let (result, row, calls) = settings_update("pnpm").await;
        assert!(calls.is_empty(), "{calls}");
        assert!(result.unwrap_err().contains("installer"));
        assert_eq!(row.version.as_deref(), Some("0.190.0"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn settings_update_rejects_ambiguous_manager_paths() {
        for mode in ["other-prefix", "bun", "volta", "brew", "scoop", "winget"] {
            let (result, row, calls) = settings_update(mode).await;
            assert!(calls.is_empty(), "{mode}: {calls}");
            assert!(result.unwrap_err().contains("installer"), "{mode}");
            assert_eq!(row.version.as_deref(), Some("0.190.0"));
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn settings_update_never_falls_back_to_latest() {
        for (mode, old) in [
            ("prerelease", "0.201.0-beta.1"),
            ("uncached", "0.190.0"),
            ("current", "0.200.0"),
        ] {
            let (result, row, calls) = settings_update(mode).await;
            assert!(calls.is_empty(), "{mode}: {calls}");
            assert!(result.is_err());
            assert_eq!(row.version.as_deref(), Some(old));
        }
    }

    #[cfg(unix)]
    #[test]
    fn settings_update_stops_when_the_first_version_probe_times_out() {
        let (program, marker) = versioned_cli("timeout");
        std::fs::write(
            &program,
            format!(
                "#!/bin/sh\nif [ ! -e '{}' ]; then exec sleep 10; fi\necho 1.0.0\n",
                marker.display()
            ),
        )
        .unwrap();
        let clis = seq_clis::Clis::memory().unwrap();
        clis.latest_cached(
            &seq_clis::Sources {
                http: &FoundHttp,
                registry: "http://npm",
                github: "http://gh",
            },
            "claude",
            1,
        )
        .unwrap();
        assert_eq!(
            clis.latest_known("claude").unwrap().as_deref(),
            Some("2.1.9")
        );
        let mut events = vec![];
        let result = cli_update_run(
            "claude",
            &program,
            &["touch".into(), marker.to_string_lossy().into_owned()],
            &clis,
            std::time::Duration::from_millis(500),
            &mut |event| events.push(event),
        );
        assert!(result.is_err(), "{result:?}");
        assert!(!marker.exists());
        assert_eq!(events[1]["state"], "failed");
    }

    #[test]
    fn settings_update_does_not_claim_success_on_an_unchanged_version() {
        let (program, _) = versioned_cli("noop");
        let mut seen = vec![];
        let err = fake_update("claude", &program, "echo ok", PATIENT, &mut |e| {
            seen.push(e)
        })
        .unwrap_err();
        assert!(err.contains("1.0.0"), "{err}");
        assert_eq!(seen[1]["state"], "failed");
    }

    #[tokio::test]
    async fn settings_offers_only_updates_the_selected_install_can_start() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let api = crate::tests::file_api(&root);
        // A quoted marker path in a .cmd looks like a shim pointing outside this install.
        let fake = root.join(if cfg!(windows) { "fake.cmd" } else { "fake" });
        #[cfg(windows)]
        std::fs::write(&fake, "@echo off\r\necho 1.0.0\r\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::write(&fake, "#!/bin/sh\necho 1.0.0\n").unwrap();
            std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let install = |kind: &str, folder: &str| {
            let path = root.join(folder).join(fake.file_name().unwrap());
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::copy(&fake, &path).unwrap();
            sequence_core::detect::DetectedCli {
                kind: kind.into(),
                name: kind.into(),
                path,
            }
        };
        let found = vec![
            install("claude", ".local/share/claude/versions/1.0.0"),
            install("codex", "pnpm/bin"),
            install("cursor", "custom"),
        ];
        let live = crate::live::Live::new_in(
            api.store.clone(),
            api.hub.clone(),
            api.runs.clone(),
            root.join("socket"),
            root.join("seqd"),
            api.events.clone(),
            root.clone(),
            root.join("home"),
            Box::new(move || found.clone()),
        );
        assert!(api.live.set(live).is_ok());
        let rows = api.cli_updates().await.unwrap();
        assert_eq!(rows[0].version.as_deref(), Some("1.0.0"));
        assert!(rows[2].can_update, "a self-updater can check for itself");
        assert!(!rows[0].can_update, "native install needs a target");
        assert!(!rows[1].can_update, "pnpm must be updated manually");
        assert!(rows[1]
            .update_note
            .as_deref()
            .unwrap()
            .contains("original installer"));

        let clis = api.clis().unwrap();
        clis.latest_cached(
            &seq_clis::Sources {
                http: &FoundHttp,
                registry: "http://npm",
                github: "http://gh",
            },
            "claude",
            1,
        )
        .unwrap();
        let row = api.cli_updates().await.unwrap().remove(0);
        assert!(row.available && row.can_update);
        clis.pin("claude", "1.0.0", "rollback").unwrap();
        let row = api.cli_updates().await.unwrap().remove(0);
        assert!(row.available && !row.can_update, "a pin blocks the action");
        assert!(row.update_note.unwrap().contains("unpin claude"));
    }

    /// A fake CLI whose `--version` reports 2.0.0 once its marker file exists (else 1.0.0).
    fn versioned_cli(tag: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("seq-cli-update-{tag}-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let marker = dir.join("updated");
        let _ = std::fs::remove_file(&marker);
        let m = marker.to_string_lossy().into_owned();
        let p = if cfg!(windows) {
            let p = dir.join("fake.cmd");
            std::fs::write(
                &p,
                format!("@echo off\r\nif exist \"{m}\" (echo 2.0.0) else (echo 1.0.0)\r\n"),
            )
            .unwrap();
            p
        } else {
            let p = dir.join("fake");
            std::fs::write(
                &p,
                format!("#!/bin/sh\nif [ -e '{m}' ]; then echo 2.0.0; else echo 1.0.0; fi\n"),
            )
            .unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            p
        };
        (p, marker)
    }

    /// The `--version` deadline these tests give the fake: it answers at once, but a loaded machine can take seconds
    /// to start a freshly written script, which the product's 3 s `VERSION_TIMEOUT` would count as no version.
    const PATIENT: std::time::Duration = std::time::Duration::from_secs(120);

    #[test]
    fn an_update_emits_started_then_done_with_the_new_version() {
        let (program, marker) = versioned_cli("ok");
        assert_eq!(
            seq_clis::read_version_within(&program, &[], PATIENT).as_deref(),
            Some("1.0.0")
        );
        let cmd = if cfg!(windows) {
            // cmd /c receives escaped quotes literally when the redirection is in a single argument.
            let script = "seq-test-mark-updated.cmd";
            std::fs::write(
                program.with_file_name(script),
                "@echo off\r\necho x> \"%~dp0updated\"\r\n",
            )
            .unwrap();
            script.to_string()
        } else {
            format!("touch '{}'", marker.display())
        };
        let mut seen = vec![];
        let v = fake_update("claude", &program, &cmd, PATIENT, &mut |e| seen.push(e)).unwrap();
        assert_eq!(v.as_deref(), Some("2.0.0"));
        assert_eq!(seen.len(), 2, "{seen:?}");
        assert_eq!(
            seen[0],
            serde_json::json!({ "name": "claude", "state": "started" })
        );
        assert_eq!(
            seen[1],
            serde_json::json!({ "name": "claude", "state": "done", "version": "2.0.0" })
        );
    }

    /// An app started from Finder or the Dock gets PATH `/usr/bin:/bin:/usr/sbin:/sbin`, so `claude update` failed
    /// with `sh: claude: command not found` for a `claude` the app had found in `~/.local/bin`. The CLI's own command
    /// must reach the CLI the app found, wherever its folder is: this one sits in a folder no PATH names. Its
    /// `--version` then runs a program beside it by name, as an npm CLI's `#!/usr/bin/env node` finds node: the new
    /// version is read on the same PATH, or the update reads as one with no version.
    #[test]
    fn an_update_runs_the_cli_found_outside_the_launch_path() {
        let dir = std::env::temp_dir().join(format!("seq-cli-update-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let marker = dir.join("updated");
        let m = marker.to_string_lossy().into_owned();
        let name = "seq-fake-own-update-cli";
        let script = |file: &str, unix: String, windows: String| {
            if cfg!(windows) {
                let p = dir.join(format!("{file}.cmd"));
                std::fs::write(&p, format!("@echo off\r\n{windows}")).unwrap();
                return p;
            }
            let p = dir.join(file);
            std::fs::write(&p, format!("#!/bin/sh\n{unix}")).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            p
        };
        let program = script(
            name,
            format!("if [ \"$1\" = update ]; then touch '{m}'; exit 0; fi\nexec {name}-node\n"),
            format!("if \"%1\"==\"update\" (echo x> \"{m}\" & exit /b 0)\r\n{name}-node\r\n"),
        );
        script(
            &format!("{name}-node"),
            format!("if [ -e '{m}' ]; then echo 2.0.0; else echo 1.0.0; fi\n"),
            format!("if exist \"{m}\" (echo 2.0.0) else (echo 1.0.0)\r\n"),
        );
        let launch_path = std::env::var_os("PATH").unwrap_or_default();
        assert!(
            !std::env::split_paths(&launch_path).any(|d| d == dir),
            "the fake's folder must not be on this process's PATH"
        );
        let mut seen = vec![];
        let v = fake_update(
            "claude",
            &program,
            &format!("{name} update"),
            PATIENT,
            &mut |e| seen.push(e),
        );
        assert_eq!(v, Ok(Some(String::from("2.0.0"))), "{seen:?}");
        assert!(marker.exists(), "the update never ran the found CLI");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// An empty PATH entry is the current folder to `sh`, so an update could run a `claude` from wherever the app
    /// started; and the CLI's own folder, already first, is not named twice.
    #[test]
    fn an_updates_path_leads_with_the_clis_folder_and_has_no_empty_entry() {
        let bin = std::env::temp_dir().join("seq-update-path-bin");
        let other = std::env::temp_dir().join("seq-update-path-other");
        let empty = PathBuf::new();
        let app = std::env::join_paths([&other, &empty, &bin, &empty]).unwrap();
        let got = update_path(&bin.join("claude"), &app.to_string_lossy());
        assert_eq!(
            std::env::split_paths(&got).collect::<Vec<_>>(),
            [bin.clone(), other.clone()]
        );
    }

    #[test]
    fn a_failing_update_emits_failed_with_the_last_stderr_line() {
        let (program, _) = versioned_cli("bad");
        let cmd = if cfg!(windows) {
            "(echo first 1>&2) & (echo network is down 1>&2) & exit /b 3"
        } else {
            "echo first >&2; echo network is down >&2; exit 3"
        };
        let mut seen = vec![];
        let r = fake_update("claude", &program, cmd, PATIENT, &mut |e| seen.push(e));
        assert_eq!(r.unwrap_err(), "network is down");
        assert_eq!(seen[0]["state"], "started");
        assert_eq!(
            seen[1],
            serde_json::json!({ "name": "claude", "state": "failed", "error": "network is down" })
        );
    }
}

async fn registry_bytes() -> R<Vec<u8>> {
    use seq_providers::registry::{REGISTRY_MAX, REGISTRY_URL};
    seq_http_bridge::get_capped(
        REGISTRY_URL,
        REGISTRY_MAX,
        std::time::Duration::from_secs(60),
    )
    .await
    .map_err(|e| format!("Could not get the list of coding apps: {e}"))
}

/// The most bytes an agent's download is read to.
const DOWNLOAD_MAX: usize = 512 * 1024 * 1024;

/// What [`Api::agent_add_registry`] added.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RegistryAdded {
    /// Its provider id (`local-<name>`).
    pub id: String,
    /// `run`: it starts through npx or uvx; `checked`: downloaded and its sha256 matched; `unchecked`: downloaded,
    /// and the registry lists no checksum for it.
    pub source: &'static str,
}

/// [`Api::agent_add_registry`] on registry `bytes`: runners found on `dirs`, downloads for `platform` read with
/// `fetch`, unpacked and saved under `data`.
pub(crate) async fn registry_add(
    bytes: &[u8],
    id: &str,
    dirs: &[PathBuf],
    data: &std::path::Path,
    platform: &str,
    fetch: impl AsyncFn(String) -> R<Vec<u8>>,
) -> R<RegistryAdded> {
    use seq_providers::registry::{self as reg, Launch};
    use sequence_core::providers as p;
    let all = reg::parse(bytes)?;
    let entry = all
        .iter()
        .find(|a| a.id == id)
        .ok_or_else(|| format!("The ACP registry has no agent {id}."))?;
    let (program, args, source, home) = match entry.launch(dirs, platform)? {
        Launch::Run(program, args) => (program, args, "run", None),
        Launch::Download(b) => {
            let bytes = fetch(b.archive.clone()).await?;
            let source = match reg::checksum_matches(&bytes, &b) {
                Some(true) => "checked",
                Some(false) => {
                    return Err(
                        "The download does not match the checksum the registry lists.".into(),
                    )
                }
                None => "unchecked",
            };
            // The version names a folder: only letters, digits, `.`, `_`, `+` and `-`, never `.` or `..` alone.
            let mut version: String = entry
                .version
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || "._+-".contains(c) {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            if version.chars().all(|c| c == '.') {
                version = "v".into();
            }
            let place = data.join("agents").join(&entry.id);
            let home = place.join(&version);
            let staging = place.join(format!("{version}.staging"));
            let _ = std::fs::remove_dir_all(&staging);
            std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
            let unpacked = reg::unpack(&bytes, &b, &staging);
            let program = match unpacked {
                Ok(p) => p,
                Err(e) => {
                    let _ = std::fs::remove_dir_all(&staging);
                    return Err(e);
                }
            };
            let rel = program
                .strip_prefix(&staging)
                .map(PathBuf::from)
                .unwrap_or_default();
            (program, b.args.clone(), source, Some((staging, home, rel)))
        }
    };
    let checked =
        Api::agent_check_local(program.to_string_lossy().into_owned(), args.clone()).await;
    let program = match (&home, checked) {
        (Some((staging, _, _)), Err(e)) => {
            let _ = std::fs::remove_dir_all(staging);
            return Err(e);
        }
        (None, Err(e)) => return Err(e),
        (Some((staging, home, rel)), Ok(_)) => {
            let _ = std::fs::remove_dir_all(home);
            std::fs::rename(staging, home).map_err(|e| e.to_string())?;
            home.join(rel)
        }
        (None, Ok(_)) => program,
    };
    let agent = p::LocalAgent {
        name: entry.name.clone(),
        command: program.to_string_lossy().into_owned(),
        args,
    };
    let saved = p::add_local_agent(p::builtin_registry(), data, agent);
    let saved = match (saved, &home) {
        (Ok(row), _) => row,
        (Err(e), Some((_, home, _))) => {
            let _ = std::fs::remove_dir_all(home);
            return Err(e);
        }
        (Err(e), None) => return Err(e),
    };
    Ok(RegistryAdded {
        id: saved.id,
        source,
    })
}

#[cfg(all(test, unix))]
mod registry_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn fake(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/fake-bins")
            .join(name)
    }

    /// A program that starts the fake-bins agent `fake` with `env`, whatever it is asked for.
    fn starter(fake_name: &str, env: &str) -> String {
        format!(
            "#!/bin/sh\n{env} exec python3 '{}'\n",
            fake(fake_name).display()
        )
    }

    /// A folder holding an `npx` that is [`starter`].
    fn runner(root: &std::path::Path, tag: &str, fake_name: &str, env: &str) -> PathBuf {
        let dir = root.join(tag);
        std::fs::create_dir_all(&dir).unwrap();
        let npx = dir.join("npx");
        std::fs::write(&npx, starter(fake_name, env)).unwrap();
        std::fs::set_permissions(&npx, std::fs::Permissions::from_mode(0o755)).unwrap();
        dir
    }

    /// A tar.gz holding `bin/agent`, a [`starter`], made with the system's tar.
    fn archive(root: &std::path::Path, tag: &str, fake_name: &str, env: &str) -> Vec<u8> {
        let src = root.join(format!("{tag}-src"));
        std::fs::create_dir_all(src.join("bin")).unwrap();
        let agent = src.join("bin/agent");
        std::fs::write(&agent, starter(fake_name, env)).unwrap();
        std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
        let out = root.join(format!("{tag}.tar.gz"));
        let mut tar = std::process::Command::new("tar");
        sequence_core::process::hide_console(&mut tar);
        let ok = tar
            .arg("-czf")
            .arg(&out)
            .arg("-C")
            .arg(&src)
            .arg("bin")
            .status()
            .unwrap();
        assert!(ok.success());
        std::fs::read(out).unwrap()
    }

    fn sha(bytes: &[u8]) -> String {
        use sha2::{Digest, Sha256};
        Sha256::digest(bytes)
            .iter()
            .map(|x| format!("{x:02x}"))
            .collect()
    }

    fn registry(entries: serde_json::Value) -> Vec<u8> {
        crate::json_to_vec(&serde_json::json!({ "agents": entries })).unwrap()
    }

    fn saved(data: &std::path::Path) -> serde_json::Value {
        crate::json_from_slice(&std::fs::read(data.join("agents.json")).unwrap()).unwrap()
    }

    async fn no_fetch(url: String) -> R<Vec<u8>> {
        Err(format!("nothing fetched: {url}"))
    }

    /// Nov 20: an agent from the ACP registry is checked before it is saved. One that answers is saved under the
    /// registry's name, started through npx with its pinned package; one that asks a question and quits keeps its own
    /// words and saves nothing; an id the registry does not list says so.
    #[tokio::test]
    async fn a_registry_agent_is_checked_before_it_is_saved() {
        let root = std::env::temp_dir().join(format!("seq-registry-add-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("data");
        let bytes = registry(serde_json::json!([{
            "id": "good", "name": "Good Agent", "version": "1.0.0", "description": "",
            "distribution": { "npx": { "package": "@example/good@1.0.0" } }
        }]));
        let asks = runner(&root, "asks", "fake-acp-dies", "FAKE_END=ask");
        let e = registry_add(&bytes, "good", &[asks], &data, "test-os", no_fetch)
            .await
            .unwrap_err();
        assert!(e.contains("Trust /work/project?"), "{e}");
        assert!(!data.join("agents.json").exists(), "nothing saved");
        let e = registry_add(&bytes, "other", &[], &data, "test-os", no_fetch)
            .await
            .unwrap_err();
        assert!(e.contains("has no agent other"), "{e}");
        let answers = runner(&root, "answers", "fake-acp", "");
        let added = registry_add(
            &bytes,
            "good",
            std::slice::from_ref(&answers),
            &data,
            "test-os",
            no_fetch,
        )
        .await
        .unwrap();
        assert_eq!(
            added,
            RegistryAdded {
                id: "local-good-agent".into(),
                source: "run"
            }
        );
        let saved = saved(&data);
        assert_eq!(saved[0]["name"], "Good Agent");
        assert_eq!(
            saved[0]["command"],
            answers.join("npx").to_string_lossy().as_ref()
        );
        assert_eq!(
            saved[0]["args"],
            serde_json::json!(["-y", "@example/good@1.0.0"])
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A downloaded agent (Devin, Goose, OpenCode ship one): with no runner on PATH the program for this computer is
    /// fetched, checked against the registry's sha256 when it lists one, unpacked, checked as an ACP agent and saved
    /// from its own folder. A wrong checksum, or a program that is no ACP agent, saves nothing and leaves no folder; a
    /// download the registry lists no checksum for is installed and says so.
    #[tokio::test]
    async fn a_downloaded_agent_is_checksummed_unpacked_checked_and_saved() {
        let root = std::env::temp_dir().join(format!("seq-registry-bin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("data");
        let good = archive(&root, "good", "fake-acp", "");
        let asks = archive(&root, "asks", "fake-acp-dies", "FAKE_END=ask");
        let entry = |id: &str, sum: Option<String>| {
            let mut bin = serde_json::json!({ "archive": format!("https://agents.example/{id}.tar.gz"), "cmd": "./bin/agent", "args": ["acp"] });
            if let Some(sum) = sum {
                bin["sha256"] = serde_json::json!(sum);
            }
            serde_json::json!({ "id": id, "name": format!("Agent {id}"), "version": "2.0.1", "description": "",
                "distribution": { "binary": { "test-os": bin } } })
        };
        let bytes = registry(serde_json::json!([
            entry("good", Some(sha(&good))),
            entry("wrong", Some(sha(b"something else"))),
            entry("asks", Some(sha(&asks))),
            entry("plain", None),
        ]));
        let serve = |body: Vec<u8>| async move |_url: String| -> R<Vec<u8>> { Ok(body.clone()) };
        let no_runner: [PathBuf; 0] = [];

        let e = registry_add(
            &bytes,
            "wrong",
            &no_runner,
            &data,
            "test-os",
            serve(good.clone()),
        )
        .await
        .unwrap_err();
        assert!(e.contains("does not match the checksum"), "{e}");
        let e = registry_add(
            &bytes,
            "asks",
            &no_runner,
            &data,
            "test-os",
            serve(asks.clone()),
        )
        .await
        .unwrap_err();
        assert!(e.contains("Trust /work/project?"), "{e}");
        assert!(!data.join("agents.json").exists(), "nothing saved");
        for id in ["wrong", "asks"] {
            let left = std::fs::read_dir(data.join("agents").join(id))
                .map(|d| d.count())
                .unwrap_or(0);
            assert_eq!(left, 0, "{id} left a folder behind");
        }
        let e = registry_add(
            &bytes,
            "good",
            &no_runner,
            &data,
            "other-os",
            serve(good.clone()),
        )
        .await
        .unwrap_err();
        assert!(
            e.contains("no download for this computer (other-os)"),
            "{e}"
        );

        let added = registry_add(
            &bytes,
            "good",
            &no_runner,
            &data,
            "test-os",
            serve(good.clone()),
        )
        .await
        .unwrap();
        assert_eq!(
            added,
            RegistryAdded {
                id: "local-agent-good".into(),
                source: "checked"
            }
        );
        let program = data.join("agents/good/2.0.1/bin/agent");
        assert!(program.is_file());
        assert!(!data.join("agents/good/2.0.1.staging").exists());
        let saved = saved(&data);
        assert_eq!(saved[0]["command"], program.to_string_lossy().as_ref());
        assert_eq!(saved[0]["args"], serde_json::json!(["acp"]));

        let added = registry_add(
            &bytes,
            "plain",
            &no_runner,
            &data,
            "test-os",
            serve(good.clone()),
        )
        .await
        .unwrap();
        assert_eq!(added.source, "unchecked");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The saved mode a profile that never chose starts on (`saved_mode` in `peers/commands.rs` hands it to the host's own
    /// agents) reaches only the owner's own prompts: a friend's prompt on those agents, alone or in a chain with the
    /// owner, runs at the mode the owner gave that friend (`ask` when none), whatever the saved mode is.
    #[test]
    fn the_saved_mode_never_reaches_a_friends_prompt_on_the_owners_agents() {
        use seq_peer::id::Identity;
        use seq_peer::roster::{invite_hash, MemberOp, Roster, FALLBACK_MODE};
        let saved = router::AgentSettings::default().permission;
        let owner = Identity::from_seed(&[1; 32]).key();
        let friend = Identity::from_seed(&[2; 32]).key();
        let mut r = Roster::new("c1", "Studio", "ana", "Ana Ruiz", owner, 1);
        r.apply(
            &owner,
            &MemberOp::Invite {
                code_hash: invite_hash("s"),
                expires_at: 100,
                auto_accept: false,
            },
            2,
        )
        .unwrap();
        r.apply(
            &friend,
            &MemberOp::Join {
                id: "bo".into(),
                name: "Bo Chen".into(),
                code: "s".into(),
            },
            3,
        )
        .unwrap();
        let people = |p: &[&str]| p.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let run = |p: &[&str]| seq_peer::prompt::chain_mode(&r, "ana", &people(p), false, saved);
        assert_eq!(run(&["bo"]), FALLBACK_MODE, "a friend's prompt");
        assert_eq!(
            run(&["ana", "bo"]),
            FALLBACK_MODE,
            "a chain with the owner and a friend"
        );
        assert_eq!(
            run(&["ana"]),
            saved,
            "control: the owner's own prompt runs at the saved mode"
        );
        // A routine of a plain agent, which nobody is at, keeps Ask whatever the saved mode is.
        let routine = crate::turn::automation_turn(1, "tidy".into(), "claude".into(), None, None);
        assert_eq!(
            (routine.mode, routine.unattended),
            (sequence_core::approval::Mode::Ask, true)
        );
    }
}
