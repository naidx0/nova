//! Agent CLI detection and updates.
//! - Resolve through the user's login shell PATH (GUI apps lack it), canonicalize, classify the
//!   install method from the real path, flag shadowed installs.
//! - Latest version from the npm registry or GitHub releases through a mockable [`Http`].
//! - Update with the original installer only, never sudo, wait for running turns, keep the
//!   previous version, smoke test, roll back and pin on failure.
//! - [`MachineCapabilities`] for device-mesh routing (installed CLIs, free RAM).
pub mod antigravity;
pub mod capabilities;
pub mod codex_managed;
mod job;
pub mod managed;
mod resolve;
pub use capabilities::{
    capabilities_from_detected, clear_capabilities_cache, machine_capabilities, ram_free_mb,
    MachineCapabilities,
};
pub use job::*;
pub use resolve::*;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("db: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("http: {0}")]
    Http(String),
    #[error("{0}")]
    Other(String),
}
pub type Result<T> = std::result::Result<T, Error>;

/// Tracked CLIs. `gh` is tracked (detect, version, update, `gh auth status`), not an agent provider.
pub const TOOLS: &[&str] = &[
    "claude",
    "codex",
    "antigravity",
    "gemini",
    "opencode",
    "cursor-agent",
    "fx",
    "pi",
    "grok",
    "gh",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    Npm,
    Pnpm,
    Bun,
    Volta,
    Brew,
    Native,
    /// Windows Package Manager (`%LOCALAPPDATA%\Microsoft\WinGet\...`).
    Winget,
    /// Scoop (`~\scoop\shims\<tool>.exe`, `~\scoop\apps\<app>\current\...`): `scoop update <app>`.
    Scoop,
    /// The OS package manager (apt, dnf, pacman): `/usr/bin`, `/bin`. Advisory only.
    System,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pin {
    pub version: String,
    pub reason: String,
}

/// Serialized with two derived fields, `package` and `method_label` (CORE-API v2).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct CliInstall {
    pub tool: String,
    pub path: PathBuf,
    pub real_path: PathBuf,
    pub version: Option<String>,
    pub method: Method,
    pub shadowed_by: Option<PathBuf>,
    pub pinned: Option<Pin>,
}

impl Serialize for CliInstall {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Wire<'a> {
            tool: &'a str,
            path: &'a Path,
            real_path: &'a Path,
            version: &'a Option<String>,
            method: Method,
            shadowed_by: &'a Option<PathBuf>,
            pinned: &'a Option<Pin>,
            package: Option<&'static str>,
            method_label: &'static str,
        }
        Wire {
            tool: &self.tool,
            path: &self.path,
            real_path: &self.real_path,
            version: &self.version,
            method: self.method,
            shadowed_by: &self.shadowed_by,
            pinned: &self.pinned,
            package: package_for(self),
            method_label: install_label(self),
        }
        .serialize(s)
    }
}

/// Friendly install method for the UI.
pub fn method_label(m: Method) -> &'static str {
    match m {
        Method::Npm => "npm global",
        Method::Pnpm => "pnpm global",
        Method::Bun => "bun global",
        Method::Volta => "Volta",
        Method::Brew => "Homebrew",
        Method::Native => "native installer",
        Method::Winget => "winget",
        Method::Scoop => "Scoop",
        Method::System => "system package",
        Method::Unknown => "unknown",
    }
}

fn norm(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/").to_lowercase()
}

/// Is this an npm-generated Windows shim (`%APPDATA%\npm\<tool>.cmd` / `.ps1`)?
pub fn is_npm_shim(p: &Path) -> bool {
    let s = norm(p);
    (s.ends_with(".cmd") || s.ends_with(".ps1")) && s.contains("/npm/")
}

/// Label for one install: the method label, with the Windows npm shim spelled out.
pub fn install_label(i: &CliInstall) -> &'static str {
    if i.method == Method::Npm && (is_npm_shim(&i.path) || is_npm_shim(&i.real_path)) {
        "npm global (.cmd shim)"
    } else {
        method_label(i.method)
    }
}

/// winget package id.
pub fn winget_id(tool: &str) -> Option<&'static str> {
    match tool {
        "claude" => Some("Anthropic.ClaudeCode"),
        "codex" => Some("OpenAI.Codex"),
        "gh" => Some("GitHub.cli"),
        _ => None,
    }
}

/// Scoop app name (main bucket).
pub fn scoop_app(tool: &str) -> Option<&'static str> {
    match tool {
        "gh" => Some("gh"),
        _ => None,
    }
}

/// Homebrew formula or cask: (name, is_cask).
pub fn brew_name(tool: &str) -> Option<(&'static str, bool)> {
    match tool {
        "claude" => Some(("claude-code", true)),
        "codex" => Some(("codex", false)),
        "gemini" => Some(("gemini-cli", false)),
        "opencode" => Some(("opencode", false)),
        "fx" => Some(("fx-agent", false)),
        "gh" => Some(("gh", false)),
        _ => None,
    }
}

/// The package name the UI shows: winget id, brew formula, else the npm package (release source).
pub fn package_for(i: &CliInstall) -> Option<&'static str> {
    match i.method {
        Method::Winget => winget_id(&i.tool),
        Method::Scoop => scoop_app(&i.tool),
        Method::Brew => brew_name(&i.tool).map(|b| b.0),
        _ => npm_package(&i.tool).or(if i.tool == "gh" { Some("gh") } else { None }),
    }
}

/// "linux" | "macos" | "windows" (anything else reports `std::env::consts::OS`).
pub fn platform() -> &'static str {
    std::env::consts::OS
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LatestInfo {
    pub tool: String,
    pub version: String,
    pub source: String,
    pub fetched_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdatePlan {
    pub tool: String,
    pub from: Option<String>,
    pub to: String,
    pub argv: Vec<String>,
    pub env: Vec<(String, String)>,
    pub needs_privilege: bool,
    pub advisory: Option<String>,
    pub keep_previous: bool,
    /// Turns running on this tool when the plan was made (the update waits for 0).
    #[serde(default)]
    pub running_chats: u32,
    /// Step ids this plan goes through (see [`UpdateProgress`]).
    #[serde(default)]
    pub steps: Vec<String>,
    /// Can the installer put back an exact older version? False for Homebrew: a failed smoke
    /// test then neither rolls back nor pins.
    #[serde(default = "default_true")]
    pub pinnable: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateStatus {
    Updated,
    RolledBack,
    Waiting,
    Skipped,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdateOutcome {
    pub tool: String,
    pub from: Option<String>,
    pub to: String,
    pub status: UpdateStatus,
    pub smoke: Option<String>,
    pub log: Vec<String>,
    /// When the outcome was decided (for rolled_back: when the rollback finished).
    #[serde(default)]
    pub at: i64,
    /// The failing command line on failed / rolled_back.
    #[serde(default)]
    pub command: Option<String>,
    /// Offers for the UI on failed / rolled_back: "retry" | "run_manually" | "keep_pinned" | "unpin".
    #[serde(default)]
    pub fixes: Vec<String>,
    /// Plain-language cause when it is known (for example npm EACCES).
    #[serde(default)]
    pub reason: Option<String>,
}

/// npm global folder not writable (EACCES / EPERM): nothing was changed, so no rollback or pin.
pub fn is_npm_permission_error(log: &str) -> bool {
    log.contains("EACCES") || log.contains("EPERM")
}

/// Fix ids for an npm permission failure, in the order the UI lists them.
pub fn npm_permission_fixes(platform: &str) -> Vec<String> {
    let mut v = vec!["npm_user_prefix".to_string()];
    v.push(
        if platform == "windows" {
            "reinstall_with_winget"
        } else {
            "reinstall_with_brew"
        }
        .into(),
    );
    v.push("run_manually".into());
    v
}

/// Percent (0..=100) in an installer line such as "Downloading 45%" or "[####] 45.0 %".
pub fn line_percent(line: &str) -> Option<u32> {
    let i = line.find('%')?;
    let head = line[..i].trim_end();
    let start = head
        .rfind(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map(|j| j + 1)
        .unwrap_or(0);
    head[start..]
        .parse::<f64>()
        .ok()
        .filter(|p| (0.0..=100.0).contains(p))
        .map(|p| p as u32)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthState {
    SignedIn,
    SignedOut,
    /// The CLI reports a stored token that is invalid or revoked.
    Revoked,
    Unknown,
}

/// Auth status of a tracked CLI from its own status command (`gh auth status`). Never a token.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CliAuthStatus {
    pub tool: String,
    pub state: AuthState,
    pub identity: Option<String>,
    pub host: Option<String>,
    pub scopes: Vec<String>,
    pub detail: String,
    pub checked_at: i64,
}

/// Parse `gh auth status` output. Token lines are dropped from `detail`.
pub fn parse_gh_auth(text: &str, ok: bool) -> CliAuthStatus {
    let mut st = CliAuthStatus {
        tool: "gh".into(),
        state: if ok {
            AuthState::SignedIn
        } else {
            AuthState::SignedOut
        },
        identity: None,
        host: None,
        scopes: vec![],
        detail: String::new(),
        checked_at: now_ms(),
    };
    let mut kept = vec![];
    for l in text.lines() {
        let t = l
            .trim()
            .trim_start_matches(['-', '\u{2713}', 'X', '!', ' '])
            .trim();
        if t.to_lowercase().starts_with("token:") {
            continue;
        }
        if !t.is_empty() {
            kept.push(t.to_string());
        }
        let lower = t.to_lowercase();
        if let Some(rest) = t
            .strip_prefix("Logged in to ")
            .or_else(|| t.strip_prefix("Failed to log in to "))
        {
            let mut w = rest.split_whitespace();
            if st.host.is_none() {
                st.host = w.next().map(String::from);
            }
            if let Some(pos) = rest.find(" account ") {
                let acc = rest[pos + 9..].split_whitespace().next().unwrap_or("");
                if st.identity.is_none() && !acc.is_empty() {
                    st.identity = Some(acc.into());
                }
            }
        }
        if let Some(sc) = t.strip_prefix("Token scopes:") {
            st.scopes = sc
                .split(',')
                .map(|x| x.trim().trim_matches(['\'', '"']).to_string())
                .filter(|x| !x.is_empty())
                .collect();
        }
        if lower.contains("token")
            && (lower.contains("invalid") || lower.contains("revoked") || lower.contains("expired"))
        {
            st.state = AuthState::Revoked;
        }
    }
    if !ok && st.state != AuthState::Revoked && st.identity.is_some() {
        st.state = AuthState::Revoked;
    }
    st.detail = format!(
        "gh auth status: {}",
        kept.first().cloned().unwrap_or_default()
    );
    st
}

/// One account `gh auth status` lists: which host, signed in or not, the active one, and where its sign-in lives
/// (`keyring`, a file, or an environment variable). Never the token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GhAccount {
    pub host: String,
    pub account: String,
    pub active: bool,
    pub authenticated: bool,
    /// The name of the environment variable the sign-in comes from, as `gh auth status` prints it, when it does.
    pub env_var: Option<String>,
}

/// Every account in `gh auth status` output (gh 2.40+ lists each with "- Active account: true|false").
pub fn parse_gh_accounts(text: &str) -> Vec<GhAccount> {
    let mut out: Vec<GhAccount> = vec![];
    for l in text.lines() {
        let t = l
            .trim()
            .trim_start_matches(['-', '\u{2713}', 'X', '!', ' '])
            .trim();
        let (rest, ok) = match (
            t.strip_prefix("Logged in to "),
            t.strip_prefix("Failed to log in to "),
        ) {
            (Some(r), _) => (r, true),
            (_, Some(r)) => (r, false),
            _ => {
                if let (Some(v), Some(last)) = (t.strip_prefix("Active account:"), out.last_mut()) {
                    last.active = v.trim() == "true";
                }
                continue;
            }
        };
        let host = rest.split_whitespace().next().unwrap_or("").to_string();
        let Some(pos) = rest.find(" account ") else {
            continue;
        };
        let after = &rest[pos + " account ".len()..];
        let account = after.split_whitespace().next().unwrap_or("").to_string();
        let source = after
            .find('(')
            .and_then(|a| after[a + 1..].split(')').next())
            .unwrap_or("");
        let env_var = (!source.is_empty()
            && source.chars().all(|c| c.is_ascii_uppercase() || c == '_'))
        .then(|| source.to_string());
        if !host.is_empty() && !account.is_empty() {
            out.push(GhAccount {
                host,
                account,
                active: false,
                authenticated: ok,
                env_var,
            });
        }
    }
    out
}

/// One host's accounts as the GitHub page shows them: the active one, the others that can be switched to, the ones
/// whose sign-in failed, and a variable that overrides them all. Ported from T3 Code's `groupHostAccounts`
/// (`apps/web/src/components/settings/SourceControlAccountSettings.logic.ts`, MIT, T3 Tools Inc.).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostAccounts {
    pub host: String,
    pub active: Option<String>,
    pub selectable: Vec<String>,
    pub broken: Vec<String>,
    pub env_var: Option<String>,
    /// gh's active login when its sign-in failed: no account is active until another is switched to (T3 Code's stale
    /// pin; here the pin is gh's own active account).
    pub stale_active: Option<String>,
}

pub fn group_gh_accounts(accounts: &[GhAccount]) -> Vec<HostAccounts> {
    let mut hosts: Vec<&str> = vec![];
    for a in accounts {
        if !hosts.contains(&a.host.as_str()) {
            hosts.push(&a.host);
        }
    }
    hosts
        .into_iter()
        .map(|host| {
            let stored: Vec<&GhAccount> = accounts
                .iter()
                .filter(|a| a.host == host && a.env_var.is_none())
                .collect();
            let selectable: Vec<&GhAccount> =
                stored.iter().copied().filter(|a| a.authenticated).collect();
            HostAccounts {
                host: host.to_string(),
                // gh marks one login active per host; unlike T3's pin, never guess another one as active.
                active: selectable
                    .iter()
                    .find(|a| a.active)
                    .map(|a| a.account.clone()),
                stale_active: stored
                    .iter()
                    .find(|a| a.active && !a.authenticated)
                    .map(|a| a.account.clone()),
                selectable: selectable.iter().map(|a| a.account.clone()).collect(),
                broken: stored
                    .iter()
                    .filter(|a| !a.authenticated)
                    .map(|a| a.account.clone())
                    .collect(),
                env_var: accounts
                    .iter()
                    .filter(|a| a.host == host)
                    .find_map(|a| a.env_var.clone()),
            }
        })
        .collect()
}

/// `gh auth status`'s accounts, read by its own status command (never its token).
pub fn gh_accounts(
    program: &Path,
    env: &[(String, String)],
) -> std::result::Result<Vec<GhAccount>, String> {
    let argv = [
        program.to_string_lossy().to_string(),
        "auth".into(),
        "status".into(),
    ];
    run_capture(&argv, env, Duration::from_secs(10))
        .map(|(_, text)| parse_gh_accounts(&text))
        .map_err(|e| e.to_string())
}

/// Makes `user` the active account on `host` (`gh auth switch`): only gh's own config changes.
pub fn gh_switch(
    program: &Path,
    env: &[(String, String)],
    host: &str,
    user: &str,
) -> std::result::Result<(), String> {
    let argv = [
        program.to_string_lossy().to_string(),
        "auth".into(),
        "switch".into(),
        "--hostname".into(),
        host.into(),
        "--user".into(),
        user.into(),
    ];
    match run_capture(&argv, env, Duration::from_secs(10)).map_err(|e| e.to_string())? {
        (true, _) => Ok(()),
        (false, text) => Err(text
            .lines()
            .find(|l| !l.trim().is_empty() && !l.to_lowercase().contains("token"))
            .unwrap_or("gh auth switch failed")
            .trim()
            .to_string()),
    }
}

/// Run `<program> auth status` for a tracked CLI that has one (`gh`). `None` for other tools.
pub fn auth_status(tool: &str, program: &Path, env: &[(String, String)]) -> Option<CliAuthStatus> {
    if tool != "gh" {
        return None;
    }
    let argv = [
        program.to_string_lossy().to_string(),
        "auth".into(),
        "status".into(),
    ];
    Some(match run_capture(&argv, env, Duration::from_secs(10)) {
        Ok((ok, text)) => parse_gh_auth(&text, ok),
        Err(e) => CliAuthStatus {
            tool: tool.into(),
            state: AuthState::Unknown,
            identity: None,
            host: None,
            scopes: vec![],
            detail: format!("gh auth status: {e}"),
            checked_at: now_ms(),
        },
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReleaseInfo {
    pub tool: String,
    pub version: String,
    pub package: Option<String>,
    pub released_at: Option<i64>,
    pub notes: Vec<String>,
    pub url: Option<String>,
    pub source: String,
    pub tested: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyMode {
    Auto,
    Ask,
    Never,
}

/// Update policy. Default: auto for tested versions, ask for new ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdatePolicy {
    pub tested: PolicyMode,
    pub untested: PolicyMode,
}
impl Default for UpdatePolicy {
    fn default() -> Self {
        UpdatePolicy {
            tested: PolicyMode::Auto,
            untested: PolicyMode::Ask,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckAction {
    None,
    Pinned,
    Auto,
    Ask,
    Never,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdateCheck {
    pub tool: String,
    pub current: Option<String>,
    pub latest: String,
    pub tested: bool,
    pub action: CheckAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    Active,
    Done,
    Failed,
}

/// Payload of `clis://update_progress`. `line` keeps the v1 `{ tool, line }` field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdateProgress {
    pub tool: String,
    pub to: String,
    pub step: String,
    pub state: StepState,
    pub index: u32,
    pub total: u32,
    pub pct: u32,
    pub line: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub at: i64,
    pub tool: String,
    pub from: Option<String>,
    pub to: String,
    pub method: String,
    pub status: String,
}

/// Is `version` in Sequence's embedded tested-versions list?
pub fn is_tested(tool: &str, version: &str) -> bool {
    static TESTED: std::sync::OnceLock<serde_json::Value> = std::sync::OnceLock::new();
    TESTED
        .get_or_init(|| crate::json_from_str(include_str!("tested.json")).unwrap_or_default())
        .get(tool)
        .and_then(|v| v.as_array())
        .is_some_and(|v| v.iter().any(|x| x.as_str() == Some(version)))
}

/// What the policy says to do about `latest` for one install.
pub fn decide(policy: &UpdatePolicy, i: &CliInstall, latest: &str) -> UpdateCheck {
    let tested = is_tested(&i.tool, latest);
    let newer = i
        .version
        .as_deref()
        .is_none_or(|c| cmp_versions(latest, c) == std::cmp::Ordering::Greater);
    let action = if !newer {
        CheckAction::None
    } else if i.pinned.is_some() {
        CheckAction::Pinned
    } else {
        match if tested {
            policy.tested
        } else {
            policy.untested
        } {
            PolicyMode::Auto => CheckAction::Auto,
            PolicyMode::Ask => CheckAction::Ask,
            PolicyMode::Never => CheckAction::Never,
        }
    };
    UpdateCheck {
        tool: i.tool.clone(),
        current: i.version.clone(),
        latest: latest.into(),
        tested,
        action,
    }
}

/// The `cli_scan` cache key beside the path: modification time in unix nanoseconds and length in bytes.
fn stamp(md: &std::fs::Metadata) -> (i64, i64) {
    let mtime = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0);
    (mtime, md.len() as i64)
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// ---------- detection ----------

/// How to get the user's PATH. Unix uses an interactive login shell; Windows uses cmd.exe.
#[derive(Debug, Clone)]
pub struct Shell {
    pub program: PathBuf,
    pub args: Vec<String>,
}

/// A hung profile never stalls a launch longer than this: the shell tree is killed and the PATH
/// read fails (T3 Code's `LOGIN_SHELL_TIMEOUT`, apps/server/src/os-jank.ts).
pub const LOGIN_SHELL_TIMEOUT: Duration = Duration::from_secs(5);

/// The shell is asked to print PATH between these, so an interactive profile's banner, prompt or
/// echo is cut away (T3 Code's `__T3CODE_ENV_PATH_START__`/`_END__`, packages/shared/shell.ts).
const PATH_MARK_START: &str = "__SEQ_PATH_START__";
const PATH_MARK_END: &str = "__SEQ_PATH_END__";

impl Default for Shell {
    fn default() -> Self {
        #[cfg(windows)]
        {
            let program = std::env::var_os("COMSPEC")
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    PathBuf::from(
                        std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()),
                    )
                    .join("System32")
                    .join("cmd.exe")
                });
            Shell {
                program,
                args: vec!["/d".into(), "/c".into()],
            }
        }
        #[cfg(not(windows))]
        Shell {
            program: std::env::var_os("SHELL")
                .map(PathBuf::from)
                .unwrap_or_else(|| "/bin/sh".into()),
            args: vec!["-ilc".into()],
        }
    }
}

impl Shell {
    /// The PATH to scan. A seqd started from a terminal already inherits the profile PATH, so the
    /// login-shell read (a whole profile's startup cost) only runs when the caller's env holds the
    /// sparse set a GUI launcher hands down. Windows adds the profile folders the installers use
    /// (see [`sequence_core::detect::path_with_user_dirs`]), since the app's own PATH is from login.
    pub fn path_var(&self) -> Result<String> {
        self.path_var_with(LOGIN_SHELL_TIMEOUT)
    }

    /// [`path_var`](Self::path_var) with the login-shell read cut off at `timeout`.
    pub fn path_var_with(&self, timeout: Duration) -> Result<String> {
        if let Some(given) = test_profile_path() {
            return Ok(given);
        }
        if let Some(v) = std::env::var_os("PATH") {
            let v = v.to_string_lossy();
            if !launcher_sparse(&v) {
                return Ok(sequence_core::detect::path_with_user_dirs(&v));
            }
        }
        Ok(sequence_core::detect::path_with_user_dirs(
            &self.login_path(timeout)?,
        ))
    }

    /// The PATH this shell prints between [`PATH_MARK_START`] and [`PATH_MARK_END`], read under
    /// `timeout` (T3 Code's login-shell probe): `Err` when the shell cannot start, exits non-zero,
    /// runs past the deadline or prints no markers, so a caller's PATH stays exactly as it was.
    fn login_path(&self, timeout: Duration) -> Result<String> {
        let mut command = Command::new(&self.program);
        sequence_core::process::hide_console(&mut command);
        command.args(&self.args);
        // cmd expands %PATH% before it parses the line, so an unquoted `&` or `|` inside a PATH
        // entry would cut the command short. Quoted, the whole value arrives intact.
        #[cfg(windows)]
        std::os::windows::process::CommandExt::raw_arg(
            &mut command,
            r#"echo __SEQ_PATH_START__& echo "%PATH%"& echo __SEQ_PATH_END__"#,
        );
        #[cfg(not(windows))]
        command.arg(capture_command(&self.program));
        let out = sequence_core::process::run_bounded(command, timeout, 256 * 1024)?;
        if out.timed_out {
            return Err(Error::Other(format!(
                "login shell timed out at {timeout:?}; PATH is unchanged"
            )));
        }
        if !out.success() {
            return Err(Error::Other(format!(
                "login shell exited {:?}; PATH is unchanged",
                out.code
            )));
        }
        marked(&String::from_utf8_lossy(&out.stdout))
    }
}

/// `sh -c` text that prints PATH between the markers: `printenv` first — its PATH is the exported
/// string even inside fish — with the shell variable as the fallback. Interactive bash, zsh, sh
/// and ksh can run a DEBUG trap that echoes each line, marker text included, so it is dropped
/// first (T3 Code's `buildEnvironmentCaptureCommand`).
#[cfg(not(windows))]
fn capture_command(program: &Path) -> String {
    const CMD: &str = "printf '%s\\n' '__SEQ_PATH_START__'; printenv PATH || printf '%s\\n' \"$PATH\"; printf '%s\\n' '__SEQ_PATH_END__'";
    let name = program
        .file_stem()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_lowercase();
    if ["bash", "zsh", "sh", "ksh", "ksh93"].contains(&name.as_str()) {
        format!("(trap - DEBUG) 2>/dev/null && trap - DEBUG; {CMD}")
    } else {
        CMD.to_string()
    }
}

/// The value printed between the markers: one line ending around it goes (T3 Code's
/// `extractEnvironmentValue`) and the rest is the PATH. `Err` when a marker is missing or the
/// value is empty — noise never reads as PATH.
fn marked(out: &str) -> Result<String> {
    let no_mark = || Error::Other("login shell printed no PATH".into());
    let i = out.find(PATH_MARK_START).map(|i| i + PATH_MARK_START.len());
    let j = i.and_then(|i| out[i..].find(PATH_MARK_END).map(|j| i + j));
    let (Some(i), Some(j)) = (i, j) else {
        return Err(no_mark());
    };
    let v = out[i..j]
        .strip_prefix("\r\n")
        .or_else(|| out[i..j].strip_prefix('\n'))
        .unwrap_or(&out[i..j]);
    let v = v
        .strip_suffix("\r\n")
        .or_else(|| v.strip_suffix('\n'))
        .unwrap_or(v);
    // cmd's `echo "%PATH%"` keeps the quotes that guard `&` and `|`.
    let v = if cfg!(windows) {
        v.strip_prefix('"')
            .unwrap_or(v)
            .strip_suffix('"')
            .unwrap_or(v)
    } else {
        v
    };
    if v.is_empty() {
        return Err(no_mark());
    }
    Ok(v.to_string())
}

/// The Unix folders the CLI installers put programs in that a Finder-launched app's PATH lacks, those that exist:
/// Homebrew (Apple silicon and Intel), MacPorts, Linuxbrew, the native installers' `~/.local/bin`, npm's global
/// folders (a custom prefix, `NPM_CONFIG_PREFIX`, every nvm Node), Volta, bun, pnpm and cargo. `root` is `/` outside
/// tests; `npm_prefix` is `NPM_CONFIG_PREFIX`.
pub fn unix_install_dirs(
    home: &Path,
    root: &Path,
    npm_prefix: Option<&Path>,
    is_dir: &dyn Fn(&Path) -> bool,
) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = [
        "opt/homebrew/bin",
        "usr/local/bin",
        "opt/local/bin",
        "home/linuxbrew/.linuxbrew/bin",
    ]
    .iter()
    .map(|d| root.join(d))
    .collect();
    dirs.extend(
        [
            ".local/bin",
            ".npm-global/bin",
            ".npm/bin",
            ".volta/bin",
            ".bun/bin",
            "Library/pnpm",
            ".local/share/pnpm",
            ".cargo/bin",
        ]
        .iter()
        .map(|d| home.join(d)),
    );
    dirs.extend(npm_prefix.map(|p| p.join("bin")));
    if let Ok(nodes) = std::fs::read_dir(home.join(".nvm/versions/node")) {
        let mut v: Vec<PathBuf> = nodes.flatten().map(|e| e.path().join("bin")).collect();
        v.sort();
        v.reverse();
        dirs.extend(v);
    }
    let mut out: Vec<PathBuf> = Vec::new();
    for d in dirs {
        if is_dir(&d) && !out.contains(&d) {
            out.push(d);
        }
    }
    out
}

/// `path_var` with each of `dirs` it lacks added at its end (what the person's PATH names first keeps winning).
pub fn with_install_dirs(path_var: &str, dirs: &[PathBuf]) -> String {
    let mut all: Vec<PathBuf> = std::env::split_paths(path_var)
        .filter(|p| !p.as_os_str().is_empty())
        .collect();
    for d in dirs {
        if !all.contains(d) {
            all.push(d.clone());
        }
    }
    std::env::join_paths(all)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| path_var.to_string())
}

/// A test profile's PATH: the one it was started with, untouched, so fake CLIs first on it stay first and nothing of
/// this computer's own joins it (the login shell would put Homebrew ahead of the fakes and run a real `codex`).
/// `None` outside a test profile.
fn test_profile_path() -> Option<String> {
    sequence_core::fakeguard::test_profile().then(|| std::env::var("PATH").unwrap_or_default())
}

/// The PATH the app finds agent CLIs on, the same whether it started from a terminal or from Finder: the login shell's
/// PATH when the process got a launcher's sparse one ([`Shell::path_var`]), plus the install folders
/// ([`unix_install_dirs`]; Windows adds its own profile folders in `path_var`). Computed once per process PATH, as T3
/// Code reads it at launch: the pages ask for it on every frame, and a [`refresh_path_from_login_shell`] that edited
/// the env recomputes it, so a CLI the first scan missed is found on a re-detect.
pub fn app_path() -> String {
    static PATH: sequence_core::sync::Mutex<Option<(String, String)>> =
        sequence_core::sync::Mutex::new(None);
    if let Some(given) = test_profile_path() {
        return given;
    }
    let env = std::env::var("PATH").unwrap_or_default();
    let mut slot = PATH.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((basis, cached)) = slot.as_ref() {
        if *basis == env {
            return cached.clone();
        }
    }
    let base = Shell::default().path_var().unwrap_or_else(|_| env.clone());
    let computed = if cfg!(windows) {
        base
    } else {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        let npm = std::env::var_os("NPM_CONFIG_PREFIX").map(PathBuf::from);
        with_install_dirs(
            &base,
            &unix_install_dirs(&home, Path::new("/"), npm.as_deref(), &|p| p.is_dir()),
        )
    };
    *slot = Some((env, computed.clone()));
    computed
}

/// T3 Code's `refreshPathFromLoginShell` (os-jank.ts, MIT): the login shell's PATH becomes this
/// process's, so a CLI installed after launch — or missed behind a sparse launcher PATH — is found
/// on a re-detect ([`app_path`] recomputes). The shell's entries lead; directories only this
/// process had keep their tail (T3's `mergePathEntries`). `true` when PATH changed; a failed read
/// (no shell, a non-zero exit, a hang past [`LOGIN_SHELL_TIMEOUT`], no marker) changes nothing.
#[cfg(not(windows))]
pub fn refresh_path_from_login_shell() -> bool {
    refresh_path_from_login_shell_with(LOGIN_SHELL_TIMEOUT)
}

/// [`refresh_path_from_login_shell`] with the login-shell read cut off at `timeout`.
#[cfg(not(windows))]
pub fn refresh_path_from_login_shell_with(timeout: Duration) -> bool {
    if test_profile_path().is_some() {
        return false;
    }
    let Ok(shell_path) = Shell::default().login_path(timeout) else {
        return false;
    };
    let env = std::env::var("PATH").unwrap_or_default();
    let inherited: Vec<PathBuf> = std::env::split_paths(&env)
        .filter(|d| !d.as_os_str().is_empty())
        .collect();
    let merged = with_install_dirs(&shell_path, &inherited);
    if merged == env {
        return false;
    }
    std::env::set_var("PATH", merged);
    true
}

/// The Windows twin (T3's `refreshWindowsPath`): the profile folders the installers use join the
/// process PATH — installers wrote them to the registry after the app's launch read it. `true`
/// when PATH gained a directory.
#[cfg(windows)]
pub fn refresh_path_from_login_shell() -> bool {
    if test_profile_path().is_some() {
        return false;
    }
    let env = std::env::var("PATH").unwrap_or_default();
    let merged = sequence_core::detect::path_with_user_dirs(&env);
    if merged == env {
        return false;
    }
    std::env::set_var("PATH", merged);
    true
}

/// The agent CLIs on this computer, found on [`app_path`]: the one detector the app uses (Settings > Providers, the
/// CLI check and the runs), so a Finder-launched app finds what a terminal-launched one does.
fn chosen_program_runs(kind: &str) -> bool {
    let Some(p) = sequence_core::detect::program(kind) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        p.metadata()
            .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        p.is_file()
    }
}

/// Overlay a valid managed runtime on the registry scan. The person's explicit program still wins;
/// otherwise managed beats a PATH install because it is the exact verified runtime Sequence installed.
pub fn overlay_managed(
    mut detected: Vec<sequence_core::detect::DetectedCli>,
    base_dir: &Path,
) -> Vec<sequence_core::detect::DetectedCli> {
    if !chosen_program_runs("antigravity") {
        if let Some(dir) = antigravity::managed_directory(base_dir) {
            if let Ok(Some(managed)) = antigravity::resolve_managed_antigravity(&dir) {
                detected.retain(|d| d.kind != "antigravity");
                detected.push(sequence_core::detect::DetectedCli {
                    kind: "antigravity".into(),
                    name: "Antigravity".into(),
                    path: managed.executable_path,
                });
            }
        }
    }
    if !chosen_program_runs("codex") && !detected.iter().any(|d| d.kind == "codex") {
        if let Ok(Some(managed)) =
            codex_managed::resolve_managed_codex(&codex_managed::managed_directory(base_dir))
        {
            detected.push(sequence_core::detect::DetectedCli {
                kind: "codex".into(),
                name: "Codex".into(),
                path: managed.executable_path,
            });
        }
    }
    detected
}

pub fn detect() -> Vec<sequence_core::detect::DetectedCli> {
    let d = sequence_core::detect::detect_on(&app_path());
    match sequence_core::providers::data_dir() {
        Some(base) => overlay_managed(d, &base),
        None => d,
    }
}

/// Can this method install an exact older version (needed for rollback and pinning)?
/// Homebrew upgrades to whatever the tap holds, so it cannot.
pub fn method_pinnable(m: Method) -> bool {
    // `scoop update` takes no version; going back would be `scoop reset <app>@<v>`, which is not proven here.
    m != Method::Brew && m != Method::Scoop
}

fn is_shim_file(s: &str) -> bool {
    [".cmd", ".bat", ".ps1", ".shim"]
        .iter()
        .any(|e| s.ends_with(e))
}

fn quoted_tokens(line: &str) -> Vec<&str> {
    line.split('"').skip(1).step_by(2).collect()
}

fn is_abs_win(t: &str) -> bool {
    let b = t.as_bytes();
    (b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
        || t.starts_with("\\\\")
}

/// The program a Windows launcher shim runs, from the shim's own text. Pure string logic so it
/// behaves the same on every platform. Understands npm `.cmd` (`%dp0%\node_modules\...`), npm
/// `.ps1` (`$basedir/node_modules/...`), scoop `.cmd` (`@"C:\...\tool.exe" %*`) and scoop
/// `.shim` (`path = C:\...\tool.exe`). `None` when no target is recognised.
pub fn shim_target(shim: &str, text: &str) -> Option<String> {
    let dir = shim.rfind(['\\', '/']).map(|i| &shim[..i]).unwrap_or("");
    for line in text.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("path") {
            if let Some(v) = rest.trim_start().strip_prefix('=') {
                let v = v.trim().trim_matches('"');
                if is_abs_win(v) {
                    return Some(v.to_string());
                }
            }
        }
        for t in quoted_tokens(l) {
            let lower = t.to_lowercase();
            // npm PowerShell shims pass their Node launcher (`node$exe`) before the
            // actual package entrypoint. Skip it so the wrapper resolves to the same
            // installed CLI as the corresponding `.cmd` shim.
            if lower.ends_with("node.exe")
                || lower.ends_with("/node")
                || lower.ends_with("node$exe")
                || t.contains("%_prog%")
            {
                continue;
            }
            for var in ["%dp0%", "%~dp0", "$basedir"] {
                if let Some(rel) = t.strip_prefix(var) {
                    let rel = rel.trim_start_matches(['\\', '/']);
                    if !rel.is_empty() {
                        return Some(format!("{dir}\\{rel}"));
                    }
                }
            }
            if is_abs_win(t) && !is_shim_file(&lower) {
                return Some(t.to_string());
            }
        }
    }
    None
}

/// Resolve a Windows launcher shim (`.cmd`, `.bat`, `.ps1`, `.shim`) to the program it runs, using
/// `read` for the shim text. Other paths, and shims with no recognised target, come back unchanged.
pub fn unwrap_shim(p: &Path, read: &dyn Fn(&Path) -> Option<String>) -> PathBuf {
    let s = norm(p);
    if !is_shim_file(&s) {
        return p.to_path_buf();
    }
    read(p)
        .and_then(|t| shim_target(&p.to_string_lossy(), &t))
        .map(PathBuf::from)
        .unwrap_or_else(|| p.to_path_buf())
}

/// Classify after unwrapping a Windows shim to its target.
pub fn classify_shimmed(p: &Path, read: &dyn Fn(&Path) -> Option<String>) -> Method {
    classify(&unwrap_shim(p, read))
}

/// Classify the install method from the canonical path (`/` or `\\` separators, any case).
pub fn classify(real: &Path) -> Method {
    let s = norm(real);
    if s.contains("/winget/packages/") || s.contains("/winget/links/") {
        Method::Winget
    } else if s.contains("/scoop/shims/") || s.contains("/scoop/apps/") {
        Method::Scoop
    } else if s.contains("/.volta/") || s.contains("/volta/bin/") || s.contains("/volta/tools/") {
        Method::Volta
    } else if s.contains("/pnpm/") || s.contains("/.pnpm/") {
        Method::Pnpm
    } else if s.contains("/.bun/") {
        Method::Bun
    } else if s.contains("/cellar/") || s.contains("/caskroom/") || s.contains("/linuxbrew/") {
        Method::Brew
    } else if s.contains("/node_modules/") || is_npm_shim(real) {
        Method::Npm
    } else if s.contains("/.local/share/claude/versions/")
        || s.ends_with("/.local/bin/claude.exe")
        || s.contains("/.codex/packages/standalone/")
        || s.contains("/.local/share/cursor-agent/versions/")
        || s.contains("/.opencode/bin/")
    {
        Method::Native
    } else if ["/usr/bin/", "/bin/", "/usr/sbin/"]
        .iter()
        .any(|d| s.starts_with(d))
    {
        Method::System
    } else {
        Method::Unknown
    }
}

/// `text` without ANSI colour sequences (`ESC [ ... letter`), which a CLI run under FORCE_COLOR
/// wraps around its version number.
fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            for n in chars.by_ref() {
                if ('@'..='~').contains(&n) {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// First `\d+.\d+.\d+(-[\w.]+)?` in the text.
pub fn parse_version(s: &str) -> Option<String> {
    let s = &strip_ansi(s);
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit()
            && (i == 0 || !b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'v')
        {
            let start = i;
            let mut dots = 0;
            let mut j = i;
            while j < b.len()
                && (b[j].is_ascii_digit()
                    || (b[j] == b'.' && j + 1 < b.len() && b[j + 1].is_ascii_digit()))
            {
                if b[j] == b'.' {
                    dots += 1;
                }
                j += 1;
            }
            if dots == 2 {
                if j < b.len() && b[j] == b'-' {
                    let mut k = j + 1;
                    while k < b.len() && (b[k].is_ascii_alphanumeric() || b[k] == b'.') {
                        k += 1;
                    }
                    if k > j + 1 {
                        j = k;
                    }
                }
                return Some(s[start..j].to_string());
            }
            i = j.max(i + 1);
        } else {
            i += 1;
        }
    }
    None
}

/// Semver precedence: numeric compare of the dotted core, then the pre-release identifiers (a
/// release sorts after its pre-releases; numbers compare as numbers and sort before text).
/// A leading `v` and `+build` metadata are ignored.
pub fn cmp_versions(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let split = |v: &str| {
        let v = v.trim().trim_start_matches(['v', 'V']);
        let v = v.split('+').next().unwrap_or(v);
        let (core, pre) = match v.split_once('-') {
            Some((c, p)) => (c, Some(p.to_string())),
            None => (v, None),
        };
        (
            core.split('.')
                .map(|x| x.parse::<u64>().unwrap_or(0))
                .collect::<Vec<_>>(),
            pre,
        )
    };
    let pre_order = |x: &str, y: &str| {
        let (xs, ys): (Vec<&str>, Vec<&str>) = (x.split('.').collect(), y.split('.').collect());
        for (p, q) in xs.iter().zip(&ys) {
            let o = match (p.parse::<u64>(), q.parse::<u64>()) {
                (Ok(n), Ok(m)) => n.cmp(&m),
                (Ok(_), Err(_)) => Ordering::Less,
                (Err(_), Ok(_)) => Ordering::Greater,
                (Err(_), Err(_)) => p.cmp(q),
            };
            if o != Ordering::Equal {
                return o;
            }
        }
        xs.len().cmp(&ys.len())
    };
    let (ca, pa) = split(a);
    let (cb, pb) = split(b);
    ca.cmp(&cb).then(match (pa, pb) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(x), Some(y)) => pre_order(&x, &y),
    })
}

/// Windows only runs `.exe` files by bare name; `npm`, `pnpm` and the other tools that ship as
/// `.cmd` / `.bat` shims need their extension. Looks `prog` up in `path_var` (or beside itself
/// when it has a directory) and returns the first `.exe`, `.cmd` or `.bat` that `exists`. `None`
/// when `prog` already has an extension or nothing matches, so the caller spawns it unchanged.
pub fn resolve_windows_program(
    prog: &str,
    path_var: &str,
    exists: &dyn Fn(&Path) -> bool,
) -> Option<PathBuf> {
    resolve_windows_program_ext(prog, path_var, None, exists)
}

pub use sequence_core::detect::pathext_exts;

/// [`resolve_windows_program`] with the extensions taken from `pathext` ([`pathext_exts`]); `None` keeps the old
/// fixed order `.exe`, `.cmd`, `.bat`.
pub fn resolve_windows_program_ext(
    prog: &str,
    path_var: &str,
    pathext: Option<&str>,
    exists: &dyn Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let exts: Vec<String> = match pathext {
        Some(v) => pathext_exts(Some(v)),
        None => vec!["exe".into(), "cmd".into(), "bat".into()],
    };
    let last = prog.rsplit(['\\', '/']).next().unwrap_or(prog);
    if last.contains('.') {
        return None;
    }
    let has_dir = last.len() != prog.len();
    let dirs: Vec<PathBuf> = if has_dir {
        vec![PathBuf::new()]
    } else {
        std::env::split_paths(path_var)
            .filter(|d| !d.as_os_str().is_empty())
            .collect()
    };
    for d in dirs {
        for ext in &exts {
            let cand = d.join(format!("{prog}.{ext}"));
            if exists(&cand) {
                return Some(cand);
            }
        }
    }
    None
}

/// The program to spawn for `prog`: on Windows a bare name is resolved with
/// [`resolve_windows_program`] against the child's `PATH` (`env`) or ours.
fn program_for_spawn(prog: &str, env: &[(String, String)]) -> PathBuf {
    if cfg!(windows) {
        let path = env
            .iter()
            .rev()
            .find(|(k, _)| k.eq_ignore_ascii_case("PATH"))
            .map(|(_, v)| v.clone())
            .or_else(|| std::env::var("PATH").ok())
            .unwrap_or_default();
        let pathext = env
            .iter()
            .rev()
            .find(|(k, _)| k.eq_ignore_ascii_case("PATHEXT"))
            .map(|(_, v)| v.clone())
            .or_else(|| std::env::var("PATHEXT").ok());
        if let Some(p) =
            resolve_windows_program_ext(prog, &path, Some(pathext.as_deref().unwrap_or("")), &|p| {
                p.is_file()
            })
        {
            return p;
        }
    }
    PathBuf::from(prog)
}

/// Spawn `command` as the root of a process tree that dies with its handle: a kill-on-close Job
/// Object on Windows, a process group on Unix. `kill` (or dropping the child) ends the child and
/// everything it started, and the console window stays hidden.
fn spawn_tree(command: Command) -> std::io::Result<Box<dyn process_wrap::std::ChildWrapper>> {
    use process_wrap::std::CommandWrap;
    let mut c = CommandWrap::from(command);
    #[cfg(unix)]
    c.wrap(process_wrap::std::ProcessGroup::leader());
    #[cfg(windows)]
    {
        c.wrap(process_wrap::std::CreationFlags(
            windows::Win32::System::Threading::PROCESS_CREATION_FLAGS(0x0800_0000),
        ));
        c.wrap(process_wrap::std::JobObject);
    }
    c.spawn()
}

/// Run a command with a timeout, calling `on_line` for each stdout/stderr line as it arrives.
/// Returns success and the full text.
pub fn run_streaming(
    argv: &[String],
    env: &[(String, String)],
    timeout: Duration,
    on_line: &mut dyn FnMut(&str),
) -> Result<(bool, String)> {
    use std::io::BufRead;
    let (prog, args) = argv
        .split_first()
        .ok_or_else(|| Error::Other("empty argv".into()))?;
    let mut command = Command::new(program_for_spawn(prog, env));
    command
        .args(args)
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = spawn_tree(command)?;
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let mut readers = vec![];
    if let Some(o) = child.stdout().take() {
        let tx = tx.clone();
        readers.push(std::thread::spawn(move || {
            for l in std::io::BufReader::new(o).lines().map_while(|l| l.ok()) {
                let _ = tx.send(l);
            }
        }));
    }
    if let Some(e) = child.stderr().take() {
        let tx = tx.clone();
        readers.push(std::thread::spawn(move || {
            for l in std::io::BufReader::new(e).lines().map_while(|l| l.ok()) {
                let _ = tx.send(l);
            }
        }));
    }
    drop(tx);
    let start = Instant::now();
    let mut text = String::new();
    loop {
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(l) => {
                on_line(&l);
                text.push_str(&l);
                text.push('\n');
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        }
        if start.elapsed() > timeout {
            // The whole tree: a `.cmd` installer is cmd.exe -> node.exe, and a rollback must not
            // run next to the install it replaces.
            let _ = child.kill();
            let _ = child.wait();
            return Ok((false, "timed out".into()));
        }
    }
    for r in readers {
        let _ = r.join();
    }
    let status = child.wait()?;
    Ok((status.success(), text))
}

/// Run a command with a timeout, returning stdout+stderr text and success.
pub fn run_capture(
    argv: &[String],
    env: &[(String, String)],
    timeout: Duration,
) -> Result<(bool, String)> {
    let (prog, args) = argv
        .split_first()
        .ok_or_else(|| Error::Other("empty argv".into()))?;
    let mut command = Command::new(program_for_spawn(prog, env));
    command
        .args(args)
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = spawn_tree(command)?;
    // Drain both pipes while the child runs: a pipe holds only a few KiB on Windows, so a child
    // that writes more (a release document, a verbose installer) would block until the timeout.
    let (tx, rx) = std::sync::mpsc::channel::<(bool, Vec<u8>)>();
    for (is_err, pipe) in [
        (
            false,
            child
                .stdout()
                .take()
                .map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
        ),
        (
            true,
            child
                .stderr()
                .take()
                .map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
        ),
    ] {
        if let Some(mut pipe) = pipe {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let mut buf = vec![];
                let _ = std::io::Read::read_to_end(&mut pipe, &mut buf);
                let _ = tx.send((is_err, buf));
            });
        }
    }
    drop(tx);
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if start.elapsed() > timeout {
            // The whole tree: a `.cmd` installer is cmd.exe -> node.exe, and a rollback must not
            // run next to the install it replaces.
            let _ = child.kill();
            let _ = child.wait();
            return Ok((false, "timed out".into()));
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    // A grandchild that outlives the child can keep the pipes open: wait a moment, not forever.
    let (mut out, mut err) = (vec![], vec![]);
    let deadline = Instant::now() + Duration::from_secs(2);
    while let Ok((is_err, buf)) =
        rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
    {
        if is_err {
            err = buf;
        } else {
            out = buf;
        }
    }
    let mut s = String::from_utf8_lossy(&out).to_string();
    s.push_str(&String::from_utf8_lossy(&err));
    Ok((status.success(), s))
}

/// True when `path` holds only the directories a GUI launcher sets, so a login shell is needed to
/// recover the profile PATH. macOS hands apps `/usr/bin:/bin:/usr/sbin:/sbin` (plus the occasional
/// `/usr/local` entry); a terminal-spawned seqd always has more, so this errs toward sparse — a
/// false positive costs one shell read, a false negative silently misses installs.
#[cfg(unix)]
fn launcher_sparse(path: &str) -> bool {
    const SYSTEM: [&str; 6] = [
        "/usr/bin",
        "/bin",
        "/usr/sbin",
        "/sbin",
        "/usr/local/bin",
        "/usr/local/sbin",
    ];
    path.split(':')
        .filter(|d| !d.is_empty())
        .all(|d| SYSTEM.contains(&d))
}

/// Never sparse on Windows: a process env already merges the machine and user PATH, so the
/// `cmd /c echo` fallback would only read the same value back.
#[cfg(windows)]
fn launcher_sparse(_: &str) -> bool {
    false
}

fn is_exec(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        p.metadata()
            .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        p.is_file()
    }
}

/// `canonicalize` answers `\\?\C:\dir\file` on Windows, where `/` is no separator and the UI
/// would show the prefix. Drops the verbatim prefix (`\\?\UNC\srv\share` becomes `\\srv\share`).
pub fn strip_verbatim(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        if is_abs_win(rest) {
            PathBuf::from(rest)
        } else {
            p.to_path_buf()
        }
    } else {
        p.to_path_buf()
    }
}

/// Every install of every tool on `path_var`, first match active, later ones shadowed. Each `--version` gets
/// [`VERSION_TIMEOUT`].
pub fn scan_path(path_var: &str, tools: &[&str]) -> Vec<CliInstall> {
    scan_path_within(path_var, tools, VERSION_TIMEOUT)
}

/// [`scan_path`] with its own `--version` deadline (tests on a loaded machine pass a generous one).
pub fn scan_path_within(path_var: &str, tools: &[&str], timeout: Duration) -> Vec<CliInstall> {
    scan_path_caching(path_var, tools, timeout, None)
}

/// [`scan_path_within`] with a `--version` result cache: an install whose canonical path, mtime and size match a
/// remembered row answers from the store instead of re-spawning. A replaced binary misses and is probed again.
fn scan_path_caching(
    path_var: &str,
    tools: &[&str],
    timeout: Duration,
    cache: Option<&Clis>,
) -> Vec<CliInstall> {
    let mut out = vec![];
    for t in tools {
        let mut first: Option<PathBuf> = None;
        let mut seen: Vec<String> = vec![];
        let names: Vec<String> = if cfg!(windows) {
            ["exe", "cmd", "ps1"]
                .iter()
                .map(|e| format!("{t}.{e}"))
                .collect()
        } else {
            vec![t.to_string()]
        };
        let dirs: Vec<PathBuf> = std::env::split_paths(path_var).collect();
        for p in dirs
            .iter()
            .filter(|d| !d.as_os_str().is_empty())
            .flat_map(|d| names.iter().map(move |n| d.join(n)))
        {
            if !is_exec(&p) {
                continue;
            }
            let real = std::fs::canonicalize(&p)
                .map(|r| strip_verbatim(&r))
                .unwrap_or_else(|_| p.clone());
            let real = unwrap_shim(&real, &|f| std::fs::read_to_string(f).ok());
            // Windows paths compare without case, and `.cmd` / `.ps1` shims spell one target
            // with different separators.
            let key = if cfg!(windows) {
                norm(&real)
            } else {
                real.to_string_lossy().into_owned()
            };
            if seen.contains(&key) {
                continue;
            }
            seen.push(key);
            out.push(CliInstall {
                tool: t.to_string(),
                method: classify(&real),
                path: p.clone(),
                real_path: real,
                version: None,
                shadowed_by: first.clone(),
                pinned: None,
            });
            if first.is_none() {
                first = Some(p);
            }
        }
    }
    // Each `--version` is its own process (Node CLIs take a few hundred ms to start): run them side by side, so the
    // scan takes as long as the slowest CLI instead of the sum of all of them. The order of `out` is unchanged.
    let env = vec![("PATH".to_string(), path_var.to_string())];
    let mut versions: Vec<Option<String>> = match cache {
        Some(c) => out.iter().map(|i| c.scan_cached(&i.real_path)).collect(),
        None => vec![None; out.len()],
    };
    let spawned: Vec<(usize, Option<String>)> = std::thread::scope(|sc| {
        let jobs: Vec<_> = out
            .iter()
            .enumerate()
            .filter(|(i, _)| versions[*i].is_none())
            .map(|(i, inst)| {
                let (p, env) = (inst.path.clone(), &env);
                sc.spawn(move || (i, read_version_within(&p, env, timeout)))
            })
            .collect();
        jobs.into_iter().filter_map(|j| j.join().ok()).collect()
    });
    for (i, v) in &spawned {
        if let (Some(c), Some(v)) = (cache, v) {
            let _ = c.scan_store(&out[*i].real_path, v);
        }
        versions[*i] = v.clone();
    }
    for (i, v) in out.iter_mut().zip(versions) {
        i.version = v;
    }
    out
}

/// [`latest`] for several tools at once, side by side (each is an HTTP request through `curl`), in the order given.
pub fn latest_many(
    http: &(dyn Http + Sync),
    tools: &[&str],
    registry: &str,
    github: &str,
) -> Vec<(String, Result<LatestInfo>)> {
    std::thread::scope(|sc| {
        let jobs: Vec<_> = tools
            .iter()
            .map(|t| {
                (
                    t.to_string(),
                    sc.spawn(move || latest(http, t, registry, github)),
                )
            })
            .collect();
        jobs.into_iter()
            .map(|(t, j)| {
                (
                    t,
                    j.join()
                        .unwrap_or_else(|_| Err(Error::Other("latest check panicked".into()))),
                )
            })
            .collect()
    })
}

// ---------- latest ----------

pub trait Http {
    fn get(&self, url: &str) -> Result<String>;
}

/// Binary downloads, kept separate so the many small text-only HTTP fakes need no file API.
pub trait BinaryHttp: Http {
    fn download(
        &self,
        url: &str,
        destination: &Path,
        max_bytes: u64,
        timeout: Duration,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(u64),
    ) -> Result<()>;
}

/// Real HTTP via the system `curl` (keeps TLS out of our binary). Tests use a fake.
pub struct CurlHttp;

/// A test profile (`SEQUENCE_DEBUG_PROFILE`) asks only this machine: a request to any other host is refused before
/// `curl` starts, so a walk on fakes never reaches npm, GitHub or a provider.
pub fn remote_refused(url: &str) -> bool {
    if !sequence_core::fakeguard::test_profile() {
        return false;
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        return true;
    };
    if scheme == "file" {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    let host = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => host.split(':').next().unwrap_or_default(),
    };
    !(host == "localhost" || host == "::1" || host.starts_with("127."))
}

fn refuse_remote(url: &str) -> Result<()> {
    if remote_refused(url) {
        return Err(Error::Http(format!(
            "{url}: a test profile asks no other machine"
        )));
    }
    Ok(())
}

impl Http for CurlHttp {
    fn get(&self, url: &str) -> Result<String> {
        refuse_remote(url)?;
        let (ok, s) = run_capture(
            &[
                "curl".into(),
                "-fsSL".into(),
                "--max-time".into(),
                "10".into(),
                "-H".into(),
                "User-Agent: sequence-next".into(),
                url.into(),
            ],
            &[],
            Duration::from_secs(15),
        )?;
        if ok {
            Ok(s)
        } else {
            Err(Error::Http(format!("{url}: {s}")))
        }
    }
}

impl BinaryHttp for CurlHttp {
    fn download(
        &self,
        url: &str,
        destination: &Path,
        max_bytes: u64,
        timeout: Duration,
        cancel: &AtomicBool,
        progress: &mut dyn FnMut(u64),
    ) -> Result<()> {
        use std::io::{Read, Write};
        refuse_remote(url)?;
        let mut out = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(destination)?;
        let cleanup = |err: Error| -> Error {
            let _ = std::fs::remove_file(destination);
            err
        };
        let mut command = Command::new("curl");
        command
            .args([
                "-fsSL",
                "--max-time",
                &timeout.as_secs().max(1).to_string(),
                "-H",
                "User-Agent: sequence-next",
                url,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = spawn_tree(command).map_err(|e| cleanup(Error::Io(e)))?;
        let mut stdout = child
            .stdout()
            .take()
            .ok_or_else(|| cleanup(Error::Other("curl stdout did not open".into())))?;
        let mut stderr = child
            .stderr()
            .take()
            .ok_or_else(|| cleanup(Error::Other("curl stderr did not open".into())))?;
        let err_thread = std::thread::spawn(move || {
            let mut s = String::new();
            let _ = stderr.read_to_string(&mut s);
            s
        });
        let (tx, rx) = std::sync::mpsc::channel::<std::io::Result<Vec<u8>>>();
        std::thread::spawn(move || {
            let mut buf = [0u8; 64 * 1024];
            loop {
                match stdout.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if tx.send(Ok(buf[..n].to_vec())).is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        break;
                    }
                }
            }
        });
        let start = Instant::now();
        let mut written = 0u64;
        let mut last_progress = Instant::now() - Duration::from_millis(250);
        let mut failed: Option<Error> = None;
        loop {
            if cancel.load(Ordering::Relaxed) {
                failed = Some(Error::Other("cancelled".into()));
            } else if start.elapsed() > timeout + Duration::from_secs(5) {
                failed = Some(Error::Http("the download timed out".into()));
            }
            if failed.is_some() {
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(Ok(chunk)) => {
                    written += chunk.len() as u64;
                    if written > max_bytes {
                        failed = Some(Error::Http("the download exceeded its allowed size".into()));
                        continue;
                    }
                    if let Err(e) = out.write_all(&chunk) {
                        failed = Some(Error::Io(e));
                        continue;
                    }
                    if last_progress.elapsed() >= Duration::from_millis(250) {
                        progress(written);
                        last_progress = Instant::now();
                    }
                }
                Ok(Err(e)) => failed = Some(Error::Io(e)),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        drop(out);
        let stderr = err_thread.join().unwrap_or_default();
        if let Some(e) = failed {
            return Err(cleanup(e));
        }
        progress(written);
        let status = child.wait()?;
        if !status.success() {
            return Err(cleanup(Error::Http(format!("{url}: {}", stderr.trim()))));
        }
        Ok(())
    }
}

pub fn npm_package(tool: &str) -> Option<&'static str> {
    match tool {
        "claude" => Some("@anthropic-ai/claude-code"),
        "codex" => Some("@openai/codex"),
        "gemini" => Some("@google/gemini-cli"),
        "opencode" => Some("opencode-ai"),
        "grok" => Some("@xai-official/grok"),
        "pi" => Some("@earendil-works/pi-coding-agent"),
        _ => None,
    }
}

/// The oldest version Sequence supports, per CLI. A CLI not listed has no minimum.
pub const MIN_VERSIONS: &[(&str, &str)] = &[
    ("claude", "2.1.0"),
    ("codex", "0.60.0"),
    ("gemini", "0.9.0"),
    // `opencode acp` exists since v0.15.10, but v0.15.14 is the first whose ACP sessions manage models,
    // which the model picker needs.
    ("opencode", "0.15.14"),
    // Cursor's ACP support is only supported from the first release whose changelog documents it.
    ("cursor", "2026.09.15"),
    ("cursor-agent", "2026.09.15"),
    // fx speaks the session-cancel contract Sequence relies on from 0.0.13.
    ("fx", "0.0.13"),
    // Pi's RPC interface is supported from the version T3 Code first supported.
    ("pi", "0.84.3"),
];

/// How long `<cli> --version` may take before its version counts as unknown.
pub const VERSION_TIMEOUT: Duration = Duration::from_secs(3);

pub fn min_version(tool: &str) -> Option<&'static str> {
    MIN_VERSIONS
        .iter()
        .find(|(t, _)| *t == tool)
        .map(|(_, v)| *v)
}

/// The CLI's own update command, by the registry's id (what the Agents page and `cli_update` pass) or the binary's
/// name. Cursor's id is `cursor` and its binary `cursor-agent`: keyed only by the binary, its update was never offered.
pub fn update_hint(tool: &str) -> Option<&'static str> {
    match tool {
        "claude" => Some("claude update"),
        "codex" => Some("npm i -g @openai/codex@latest"),
        "gemini" => Some("npm i -g @google/gemini-cli@latest"),
        "opencode" => Some("opencode upgrade"),
        "grok" => Some("grok update"),
        "cursor" | "cursor-agent" => Some("agent update"),
        "fx" => Some("fx upgrade"),
        "pi" => Some("pi update --self"),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VersionStatus {
    Ok,
    BelowMinimum,
    Unknown,
}

/// One row of the `cli_versions` verb.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CliVersion {
    pub name: String,
    pub version: Option<String>,
    pub min_version: Option<String>,
    pub status: VersionStatus,
    pub update_hint: Option<String>,
}

/// `version` (as `<cli> --version` printed it) against the CLI's minimum.
pub fn version_status(tool: &str, version: Option<&str>) -> CliVersion {
    let min = min_version(tool);
    let status = match (version, min) {
        (None, _) => VersionStatus::Unknown,
        (Some(v), Some(m)) if cmp_versions(v, m) == std::cmp::Ordering::Less => {
            VersionStatus::BelowMinimum
        }
        _ => VersionStatus::Ok,
    };
    CliVersion {
        name: tool.to_string(),
        version: version.map(String::from),
        min_version: min.map(String::from),
        status,
        update_hint: update_hint(tool).map(String::from),
    }
}

/// The one activity line a run on a CLI below its minimum starts with.
pub fn below_minimum_line(tool: &str, version: Option<&str>) -> Option<String> {
    let v = version_status(tool, version);
    if v.status != VersionStatus::BelowMinimum {
        return None;
    }
    let name = match tool {
        "claude" => "Claude CLI",
        "codex" => "Codex CLI",
        t => resolve::tool_name(t),
    };
    let hint = v
        .update_hint
        .map(|h| format!("; update with `{h}`"))
        .unwrap_or_default();
    Some(format!(
        "{name} {} is below the supported {}{hint}",
        v.version.unwrap_or_default(),
        v.min_version.unwrap_or_default()
    ))
}

/// `<program> --version`: the first semver-looking token, `None` when it fails or takes longer than
/// [`VERSION_TIMEOUT`].
pub fn read_version(program: &Path, env: &[(String, String)]) -> Option<String> {
    read_version_within(program, env, VERSION_TIMEOUT)
}

/// [`read_version`] with its own deadline (tests on a loaded machine pass a generous one).
pub fn read_version_within(
    program: &Path,
    env: &[(String, String)],
    timeout: Duration,
) -> Option<String> {
    run_capture(
        &[program.to_string_lossy().into(), "--version".into()],
        env,
        timeout,
    )
    .ok()
    // A crashing CLI prints its runtime's version (`Node.js v22.1.0`) and exits non-zero.
    .filter(|(ok, _)| *ok)
    .and_then(|(_, s)| parse_version(&s))
}
fn github_repo(tool: &str) -> Option<&'static str> {
    match tool {
        "gh" => Some("cli/cli"),
        "claude" => Some("anthropics/claude-code"),
        "codex" => Some("openai/codex"),
        "opencode" => Some("sst/opencode"),
        "gemini" => Some("google-gemini/gemini-cli"),
        _ => None,
    }
}

/// The date version Cursor's installer embeds, without its build hash. The install script is
/// Cursor's own release index: every download URL and final install path carries the same build.
pub fn cursor_install_version(script: &str) -> Option<String> {
    for token in script.split(|c: char| c.is_whitespace() || "\"'".contains(c)) {
        let parts = ["cursor-agent/versions/", "/lab/"]
            .into_iter()
            .flat_map(|marker| token.split(marker).skip(1));
        for part in parts {
            let build = part
                .split(['/', '$', '\n'])
                .next()
                .unwrap_or("")
                .trim_start_matches(".tmp-");
            let Some((version, hash)) = build.split_once('-') else {
                continue;
            };
            let nums: Vec<&str> = version.split('.').collect();
            if nums.len() == 3
                && nums
                    .iter()
                    .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
                && !hash.is_empty()
                && hash.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Some(version.to_string());
            }
        }
    }
    None
}

/// fx's exact release file: one optional `v`, then a strict three-part version and nothing else.
pub fn fx_release_version(body: &str) -> Option<String> {
    let v = body.trim().strip_prefix('v').unwrap_or(body.trim());
    let nums: Vec<&str> = v.split('.').collect();
    (nums.len() == 3
        && nums
            .iter()
            .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())))
    .then(|| v.to_string())
}

/// npm registry first, each vendor's release index where npm does not publish the CLI, GitHub
/// releases as fallback. `registry` and `github` are base URLs.
pub fn latest(http: &dyn Http, tool: &str, registry: &str, github: &str) -> Result<LatestInfo> {
    if tool == "antigravity" {
        return antigravity::latest_info(http, tool);
    }
    if matches!(tool, "cursor" | "cursor-agent") {
        let body = http.get("https://cursor.com/install")?;
        if let Some(v) = cursor_install_version(&body) {
            return Ok(LatestInfo {
                tool: tool.into(),
                version: v,
                source: "cursor".into(),
                fetched_at: now_ms(),
            });
        }
    }
    if tool == "fx" {
        let body = http.get("https://releases.fx.sh/latest.txt")?;
        if let Some(v) = fx_release_version(&body) {
            return Ok(LatestInfo {
                tool: tool.into(),
                version: v,
                source: "fx".into(),
                fetched_at: now_ms(),
            });
        }
    }
    if let Some(pkg) = npm_package(tool) {
        if let Ok(body) = http.get(&format!("{registry}/{pkg}/latest")) {
            if let Some(v) = crate::json_from_str::<serde_json::Value>(&body)
                .ok()
                .and_then(|v| v["version"].as_str().map(String::from))
            {
                return Ok(LatestInfo {
                    tool: tool.into(),
                    version: v,
                    source: "npm".into(),
                    fetched_at: now_ms(),
                });
            }
        }
    }
    if let Some(repo) = github_repo(tool) {
        let body = http.get(&format!("{github}/repos/{repo}/releases/latest"))?;
        let v: serde_json::Value =
            crate::json_from_str(&body).map_err(|e| Error::Http(e.to_string()))?;
        if let Some(v) = v["tag_name"].as_str().and_then(parse_version) {
            return Ok(LatestInfo {
                tool: tool.into(),
                version: v,
                source: "github".into(),
                fetched_at: now_ms(),
            });
        }
    }
    Err(Error::Http(format!("no latest version source for {tool}")))
}

/// Bullet lines of a release body ("- x", "* x"), at most 20; plain lines when there are no bullets.
pub fn release_notes(body: &str) -> Vec<String> {
    let lines: Vec<&str> = body
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let bullets: Vec<String> = lines
        .iter()
        .filter_map(|l| l.strip_prefix("- ").or_else(|| l.strip_prefix("* ")))
        .map(|l| l.trim().to_string())
        .collect();
    let v = if bullets.is_empty() {
        lines
            .iter()
            .filter(|l| !l.starts_with('#'))
            .map(|l| l.to_string())
            .collect()
    } else {
        bullets
    };
    v.into_iter().take(20).collect()
}

/// Release notes and date for `version`: GitHub release (tags v<ver>, rust-v<ver>, <ver>) first,
/// then the npm registry `time` map for the date only.
pub fn release(
    http: &dyn Http,
    tool: &str,
    version: &str,
    registry: &str,
    github: &str,
) -> Result<ReleaseInfo> {
    let mut r = ReleaseInfo {
        tool: tool.into(),
        version: version.into(),
        package: npm_package(tool).map(String::from),
        released_at: None,
        notes: vec![],
        url: None,
        source: "npm".into(),
        tested: is_tested(tool, version),
    };
    if let Some(repo) = github_repo(tool) {
        for tag in [
            format!("v{version}"),
            format!("rust-v{version}"),
            version.to_string(),
        ] {
            let Ok(body) = http.get(&format!("{github}/repos/{repo}/releases/tags/{tag}")) else {
                continue;
            };
            let Ok(v) = crate::json_from_str::<serde_json::Value>(&body) else {
                continue;
            };
            r.source = "github".into();
            r.notes = release_notes(v["body"].as_str().unwrap_or(""));
            r.url = v["html_url"].as_str().map(String::from);
            r.released_at = v["published_at"]
                .as_str()
                .and_then(|t| t.parse::<jiff::Timestamp>().ok())
                .map(|t| t.as_millisecond());
            return Ok(r);
        }
    }
    if let Some(pkg) = npm_package(tool) {
        if let Ok(body) = http.get(&format!("{registry}/{pkg}")) {
            if let Ok(v) = crate::json_from_str::<serde_json::Value>(&body) {
                r.released_at = v["time"][version]
                    .as_str()
                    .and_then(|t| t.parse::<jiff::Timestamp>().ok())
                    .map(|t| t.as_millisecond());
                return Ok(r);
            }
        }
    }
    Err(Error::Http(format!("no release info for {tool} {version}")))
}

// ---------- plan ----------

fn writable(p: &Path) -> bool {
    let probe = p.join(format!(".seq-write-probe-{}", std::process::id()));
    match std::fs::File::create(&probe) {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// npm prefix dir: the parent of `lib/node_modules`.
fn npm_prefix(real: &Path) -> Option<PathBuf> {
    let s = real.to_string_lossy();
    s.find("/lib/node_modules/").map(|i| PathBuf::from(&s[..i]))
}

/// Go back to `prev` after a failed update (decision D3). winget refuses to `upgrade` to an older version, so a
/// winget rollback is `winget install --id <id> --exact --version <prev> --force --silent`; every other method rolls
/// back with its own update command at the older version ([`plan`]).
pub fn rollback_plan(i: &CliInstall, prev: &str, env: Vec<(String, String)>) -> UpdatePlan {
    let mut p = plan(i, prev, env);
    if i.method == Method::Winget {
        if let Some(id) = winget_id(&i.tool) {
            p.argv = [
                "winget",
                "install",
                "--id",
                id,
                "--exact",
                "--version",
                prev,
                "--force",
                "--silent",
            ]
            .iter()
            .map(|x| x.to_string())
            .collect();
        }
    }
    p
}

/// Update with the installer that put the binary there. `env` is passed through (CODEX_HOME etc.).
pub fn plan(i: &CliInstall, to: &str, env: Vec<(String, String)>) -> UpdatePlan {
    let pkg = npm_package(&i.tool).unwrap_or(&i.tool);
    let spec = format!("{pkg}@{to}");
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let (argv, keep_previous): (Vec<String>, bool) = match (i.method, i.tool.as_str()) {
        (Method::Npm, _) => (s(&["npm", "install", "-g", &spec]), false),
        (Method::Pnpm, _) => (s(&["pnpm", "add", "-g", &spec]), false),
        (Method::Bun, _) => (s(&["bun", "add", "-g", &spec]), false),
        (Method::Volta, _) => (s(&["volta", "install", &spec]), false),
        (Method::Brew, t) => match brew_name(t) {
            Some((name, true)) => (s(&["brew", "upgrade", "--cask", name]), false),
            Some((name, false)) => (s(&["brew", "upgrade", name]), false),
            None => (vec![], false),
        },
        (Method::Winget, t) => match winget_id(t) {
            Some(id) => (
                s(&[
                    "winget",
                    "upgrade",
                    "--id",
                    id,
                    "--exact",
                    "--version",
                    to,
                    "--silent",
                ]),
                false,
            ),
            None => (vec![], false),
        },
        (Method::Scoop, t) => match scoop_app(t) {
            Some(app) => (s(&["scoop", "update", app]), false),
            None => (vec![], false),
        },
        (Method::Native, "claude") => (
            vec![i.path.to_string_lossy().into(), "install".into(), to.into()],
            true,
        ),
        (Method::Native, "cursor-agent") => {
            (vec![i.path.to_string_lossy().into(), "update".into()], true)
        }
        (Method::Native, "opencode") => (
            vec![i.path.to_string_lossy().into(), "upgrade".into(), to.into()],
            true,
        ),
        // fx keeps no older copy beside the updated binary, like grok.
        (Method::Native, "fx") => (
            vec![i.path.to_string_lossy().into(), "upgrade".into()],
            false,
        ),
        // `grok update` goes to latest only; it keeps no previous version to roll back to.
        (Method::Native, "grok") => (
            vec![i.path.to_string_lossy().into(), "update".into()],
            false,
        ),
        _ => (vec![], false),
    };
    let mut needs_privilege = false;
    let mut advisory = None;
    if argv.is_empty() && i.method == Method::System {
        advisory = Some(format!(
            "{} at {} comes from the system package manager. Sequence never uses sudo; update it with apt, dnf or pacman.",
            i.tool,
            i.real_path.display()
        ));
    } else if argv.is_empty() {
        advisory = Some(format!(
            "No proven update command for {} installed at {}. Update it the way you installed it.",
            i.tool,
            i.real_path.display()
        ));
    } else if i.method == Method::Npm {
        if let Some(prefix) = npm_prefix(&i.real_path) {
            if !writable(&prefix.join("lib/node_modules")) {
                needs_privilege = true;
                advisory = Some(format!(
                    "npm prefix {} is not writable. Sequence never uses sudo; run: {}",
                    prefix.display(),
                    argv.join(" ")
                ));
            }
        }
    }
    UpdatePlan {
        tool: i.tool.clone(),
        from: i.version.clone(),
        to: to.into(),
        argv,
        env,
        needs_privilege,
        advisory,
        keep_previous,
        running_chats: 0,
        steps: ["wait_idle", "install", "smoke_test"]
            .map(String::from)
            .to_vec(),
        pinnable: method_pinnable(i.method),
    }
}

fn tag<T: Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_default()
}

// ---------- update ----------

/// Tells the updater whether a turn is running on a tool (npm replaces files in place).
pub trait TurnGate {
    fn busy(&self, tool: &str) -> bool;
    /// Number of turns running on `tool` (shown before an update).
    fn running(&self, tool: &str) -> u32 {
        self.busy(tool) as u32
    }
}
pub struct Idle;
impl TurnGate for Idle {
    fn busy(&self, _: &str) -> bool {
        false
    }
}

pub struct Clis {
    db: Connection,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS cli_pins(tool TEXT PRIMARY KEY, version TEXT NOT NULL, reason TEXT NOT NULL, at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS cli_history(id INTEGER PRIMARY KEY, tool TEXT NOT NULL, from_version TEXT, to_version TEXT NOT NULL,
  method TEXT NOT NULL, at INTEGER NOT NULL, status TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS cli_settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS cli_latest(tool TEXT PRIMARY KEY, version TEXT NOT NULL, source TEXT NOT NULL, fetched_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS cli_scan(path TEXT PRIMARY KEY, version TEXT NOT NULL, mtime INTEGER NOT NULL, size INTEGER NOT NULL);
";

pub struct UpdateOptions {
    pub wait: Duration,
    pub poll: Duration,
}
impl Default for UpdateOptions {
    fn default() -> Self {
        UpdateOptions {
            wait: Duration::from_secs(600),
            poll: Duration::from_secs(2),
        }
    }
}

impl Clis {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let db = Connection::open(path)?;
        db.execute_batch(SCHEMA)?;
        Ok(Clis { db })
    }
    pub fn memory() -> Result<Self> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(SCHEMA)?;
        Ok(Clis { db })
    }

    pub fn pin(&self, tool: &str, version: &str, reason: &str) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO cli_pins VALUES(?1,?2,?3,?4)",
            params![tool, version, reason, now_ms()],
        )?;
        Ok(())
    }
    pub fn unpin(&self, tool: &str) -> Result<()> {
        self.db
            .execute("DELETE FROM cli_pins WHERE tool=?1", [tool])?;
        Ok(())
    }
    pub fn pinned(&self, tool: &str) -> Result<Option<Pin>> {
        Ok(self
            .db
            .query_row(
                "SELECT version, reason FROM cli_pins WHERE tool=?1",
                [tool],
                |r| {
                    Ok(Pin {
                        version: r.get(0)?,
                        reason: r.get(1)?,
                    })
                },
            )
            .optional()?)
    }
    /// [`scan_path_within`] that remembers each `--version` answer against the binary's path, mtime and size, so a
    /// repeat scan costs a stat instead of a process spawn (Node CLIs start in hundreds of ms).
    pub fn scan(
        &self,
        path_var: &str,
        tools: &[&str],
        timeout: Duration,
    ) -> Result<Vec<CliInstall>> {
        Ok(scan_path_caching(path_var, tools, timeout, Some(self)))
    }
    fn scan_cached(&self, real: &Path) -> Option<String> {
        let md = std::fs::metadata(real).ok()?;
        let (mtime, size) = stamp(&md);
        self.db
            .query_row(
                "SELECT version FROM cli_scan WHERE path=?1 AND mtime=?2 AND size=?3",
                params![real.to_string_lossy().as_ref(), mtime, size],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten()
    }
    fn scan_store(&self, real: &Path, version: &str) -> Result<()> {
        let md = std::fs::metadata(real)?;
        let (mtime, size) = stamp(&md);
        self.db.execute(
            "INSERT OR REPLACE INTO cli_scan VALUES(?1,?2,?3,?4)",
            params![real.to_string_lossy().as_ref(), version, mtime, size],
        )?;
        Ok(())
    }
    /// Attach pins to scan results.
    pub fn annotate(&self, mut v: Vec<CliInstall>) -> Result<Vec<CliInstall>> {
        for i in &mut v {
            i.pinned = self.pinned(&i.tool)?;
        }
        Ok(v)
    }
    pub fn history(&self, tool: &str) -> Result<Vec<(Option<String>, String, String)>> {
        let mut st = self.db.prepare(
            "SELECT from_version, to_version, status FROM cli_history WHERE tool=?1 ORDER BY id",
        )?;
        let v = st
            .query_map([tool], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }
    /// Newest first; all tools when `tool` is `None`.
    pub fn history_entries(&self, tool: Option<&str>, limit: u32) -> Result<Vec<HistoryEntry>> {
        let mut st = self.db.prepare(
            "SELECT at, tool, from_version, to_version, method, status FROM cli_history
             WHERE (?1 IS NULL OR tool=?1) ORDER BY at DESC, id DESC LIMIT ?2",
        )?;
        let v = st
            .query_map(params![tool, limit], |r| {
                Ok(HistoryEntry {
                    at: r.get(0)?,
                    tool: r.get(1)?,
                    from: r.get(2)?,
                    to: r.get(3)?,
                    method: r.get(4)?,
                    status: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    pub fn policy(&self) -> Result<UpdatePolicy> {
        let v: Option<String> = self
            .db
            .query_row(
                "SELECT value FROM cli_settings WHERE key='update_policy'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        Ok(v.and_then(|v| crate::json_from_str(&v).ok())
            .unwrap_or_default())
    }

    pub fn set_policy(
        &self,
        tested: Option<PolicyMode>,
        untested: Option<PolicyMode>,
    ) -> Result<UpdatePolicy> {
        let mut p = self.policy()?;
        if let Some(t) = tested {
            p.tested = t;
        }
        if let Some(u) = untested {
            p.untested = u;
        }
        self.db.execute(
            "INSERT OR REPLACE INTO cli_settings VALUES('update_policy', ?1)",
            [crate::json_to_string(&p).unwrap_or_default()],
        )?;
        Ok(p)
    }

    /// Policy decision for each active (not shadowed) install that has a latest version.
    pub fn check(
        &self,
        installs: &[CliInstall],
        latest: &[LatestInfo],
    ) -> Result<Vec<UpdateCheck>> {
        let p = self.policy()?;
        let mut out = vec![];
        for i in installs.iter().filter(|i| i.shadowed_by.is_none()) {
            let mut i = i.clone();
            i.pinned = self.pinned(&i.tool)?;
            if let Some(l) = latest.iter().find(|l| l.tool == i.tool) {
                out.push(decide(&p, &i, &l.version));
            }
        }
        Ok(out)
    }

    fn record(&self, i: &CliInstall, to: &str, status: UpdateStatus) -> Result<()> {
        self.db.execute(
            "INSERT INTO cli_history(tool,from_version,to_version,method,at,status) VALUES(?1,?2,?3,?4,?5,?6)",
            params![i.tool, i.version, to, tag(&i.method), now_ms(), tag(&status)],
        )?;
        Ok(())
    }

    /// Run a plan: wait for idle, install, smoke test, roll back and pin on failure.
    /// `run_env` is the env for installer and smoke test (PATH from the login shell).
    pub fn update(
        &self,
        i: &CliInstall,
        plan: &UpdatePlan,
        gate: &dyn TurnGate,
        run_env: &[(String, String)],
        opt: &UpdateOptions,
    ) -> Result<UpdateOutcome> {
        self.update_with_progress(i, plan, gate, run_env, opt, &mut |_| {})
    }

    /// [`Clis::update`] with a [`UpdateProgress`] callback for each step change and installer line.
    pub fn update_with_progress(
        &self,
        i: &CliInstall,
        plan: &UpdatePlan,
        gate: &dyn TurnGate,
        run_env: &[(String, String)],
        opt: &UpdateOptions,
        on: &mut dyn FnMut(UpdateProgress),
    ) -> Result<UpdateOutcome> {
        let mut total = 3u32;
        let mut done = 0u32;
        let partial = std::cell::Cell::new(0u32);
        let mut emit = |step: &str,
                        index: u32,
                        total: u32,
                        done: u32,
                        state: StepState,
                        line: Option<&str>| {
            on(UpdateProgress {
                tool: i.tool.clone(),
                to: plan.to.clone(),
                step: step.into(),
                state,
                index,
                total,
                pct: (done * 100 + partial.get()).min(total * 100) / total.max(1),
                line: line.map(String::from),
            })
        };
        let mut out = UpdateOutcome {
            tool: i.tool.clone(),
            from: i.version.clone(),
            to: plan.to.clone(),
            status: UpdateStatus::Skipped,
            smoke: None,
            log: vec![],
            at: now_ms(),
            command: None,
            fixes: vec![],
            reason: None,
        };
        if let Some(p) = self.pinned(&i.tool)? {
            out.log
                .push(format!("pinned to {} ({}); skipping", p.version, p.reason));
            return Ok(out);
        }
        if plan.argv.is_empty() || plan.needs_privilege {
            out.log.push(
                plan.advisory
                    .clone()
                    .unwrap_or_else(|| "no update command".into()),
            );
            return Ok(out);
        }
        if plan.argv.iter().any(|a| a == "sudo" || a == "doas") {
            return Err(Error::Other("refusing to run a privileged update".into()));
        }
        if i.version.as_deref() == Some(plan.to.as_str()) {
            out.log.push("already on target version".into());
            return Ok(out);
        }
        let start = Instant::now();
        emit("wait_idle", 0, total, done, StepState::Active, None);
        while gate.busy(&i.tool) {
            if start.elapsed() >= opt.wait {
                out.status = UpdateStatus::Waiting;
                out.log
                    .push("a turn is still running; will retry when idle".into());
                out.at = now_ms();
                return Ok(out);
            }
            std::thread::sleep(opt.poll);
        }
        done += 1;
        emit("wait_idle", 0, total, done, StepState::Done, None);
        let mut env: Vec<(String, String)> = run_env.to_vec();
        env.extend(plan.env.iter().cloned());
        out.log.push(format!("$ {}", plan.argv.join(" ")));
        emit("install", 1, total, done, StepState::Active, None);
        let started = run_streaming(&plan.argv, &env, Duration::from_secs(600), &mut |l| {
            if let Some(p) = line_percent(l) {
                partial.set(partial.get().max(p.min(99)));
            }
            emit("install", 1, total, done, StepState::Active, Some(l))
        });
        partial.set(0);
        // An installer that cannot even start (not on PATH, bad argument) changed nothing: report
        // it as a failed update, with no rollback and no pin, instead of aborting the caller.
        let (ok, text) = match started {
            Ok(r) => r,
            Err(e) => {
                emit("install", 1, total, done, StepState::Failed, None);
                out.status = UpdateStatus::Failed;
                out.smoke = Some("installer failed".into());
                out.command = Some(plan.argv.join(" "));
                out.reason = Some(format!("cannot start {}: {e}", plan.argv[0]));
                out.fixes = vec!["retry".into(), "run_manually".into()];
                out.log.push(e.to_string());
                out.at = now_ms();
                self.record(i, &plan.to, out.status)?;
                return Ok(out);
            }
        };
        out.log.extend(text.lines().map(String::from));
        if ok {
            done += 1;
        }
        emit(
            "install",
            1,
            total,
            done,
            if ok {
                StepState::Done
            } else {
                StepState::Failed
            },
            None,
        );
        if !ok && i.method == Method::Npm && is_npm_permission_error(&text) {
            out.status = UpdateStatus::Failed;
            out.smoke = Some("installer failed".into());
            out.command = Some(plan.argv.join(" "));
            out.reason = Some(format!(
                "npm cannot write its global folder (EACCES); {} was probably installed with sudo npm.",
                i.tool
            ));
            out.fixes = npm_permission_fixes(platform());
            out.at = now_ms();
            self.record(i, &plan.to, out.status)?;
            return Ok(out);
        }
        let smoke = |want: &str| -> (bool, String) {
            match run_capture(
                &[i.path.to_string_lossy().into(), "--version".into()],
                &env,
                Duration::from_secs(10),
            ) {
                Ok((true, s)) => (
                    parse_version(&s).as_deref() == Some(want),
                    s.trim().to_string(),
                ),
                Ok((false, s)) => (false, s.trim().to_string()),
                Err(e) => (false, e.to_string()),
            }
        };
        let (good, seen) = if ok {
            emit("smoke_test", 2, total, done, StepState::Active, None);
            smoke(&plan.to)
        } else {
            (false, "installer failed".into())
        };
        out.smoke = Some(if good {
            "ok".into()
        } else {
            format!("failed: {seen}")
        });
        if good {
            done += 1;
            emit("smoke_test", 2, total, done, StepState::Done, None);
            out.status = UpdateStatus::Updated;
            out.at = now_ms();
            self.record(i, &plan.to, out.status)?;
            return Ok(out);
        }
        if ok {
            emit("smoke_test", 2, total, done, StepState::Failed, None);
        }
        out.command = Some(if ok {
            format!("{} --version", i.path.display())
        } else {
            plan.argv.join(" ")
        });
        // Roll back to the exact previous version with the same installer, then pin it.
        // Homebrew cannot install an exact older version: report the failure, change nothing more.
        if !plan.pinnable {
            out.status = UpdateStatus::Failed;
            out.fixes = vec!["run_manually".into(), "retry".into()];
            out.log.push(format!(
                "{} cannot reinstall {}; not rolled back and not pinned",
                method_label(i.method),
                i.version.as_deref().unwrap_or("the previous version")
            ));
            out.at = now_ms();
            self.record(i, &plan.to, out.status)?;
            return Ok(out);
        }
        let Some(prev) = i.version.clone() else {
            out.status = UpdateStatus::Failed;
            out.fixes = vec!["retry".into(), "run_manually".into()];
            out.at = now_ms();
            self.record(i, &plan.to, out.status)?;
            return Ok(out);
        };
        total += 2;
        let back = rollback_plan(i, &prev, plan.env.clone());
        out.log.push(format!("$ {}", back.argv.join(" ")));
        emit("rollback", 3, total, done, StepState::Active, None);
        let (rok, rtext) = run_streaming(&back.argv, &env, Duration::from_secs(600), &mut |l| {
            emit("rollback", 3, total, done, StepState::Active, Some(l))
        })
        .unwrap_or_else(|e| (false, e.to_string()));
        out.log.extend(rtext.lines().map(String::from));
        if rok {
            done += 1;
        }
        emit(
            "rollback",
            3,
            total,
            done,
            if rok {
                StepState::Done
            } else {
                StepState::Failed
            },
            None,
        );
        let restored = rok && {
            emit("smoke_previous", 4, total, done, StepState::Active, None);
            smoke(&prev).0
        };
        if restored {
            done += 1;
            emit("smoke_previous", 4, total, done, StepState::Done, None);
        }
        out.status = if restored {
            UpdateStatus::RolledBack
        } else {
            UpdateStatus::Failed
        };
        out.fixes = if restored {
            vec!["keep_pinned".into(), "unpin".into(), "retry".into()]
        } else {
            vec!["run_manually".into(), "retry".into()]
        };
        out.at = now_ms();
        self.pin(
            &i.tool,
            &prev,
            &format!("smoke test failed for {}", plan.to),
        )?;
        out.log.push(format!("pinned {} to {prev}", i.tool));
        self.record(i, &plan.to, out.status)?;
        Ok(out)
    }
}

/// What an agent CLI offers on Settings > Agents, read from the CLI itself (T69, T71): its own run modes (the choices
/// of its mode flag in `--help`), the flags a picked mode starts a run with, and a custom command run once.
pub mod agent {
    use std::path::Path;
    use std::time::Duration;

    /// Run `program` with `args`: whether it exited 0 and its output (stdout then stderr), or an error after `timeout`.
    pub fn run_capture(
        program: &Path,
        args: &[String],
        timeout: Duration,
    ) -> Result<(bool, String), String> {
        let mut cmd = std::process::Command::new(program);
        cmd.args(args).stdin(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let name = program.display().to_string();
        std::thread::spawn(move || {
            let _ = tx.send(cmd.output());
        });
        match rx.recv_timeout(timeout) {
            Ok(Ok(o)) => {
                let mut text = String::from_utf8_lossy(&o.stdout).into_owned();
                let err = String::from_utf8_lossy(&o.stderr);
                if !err.trim().is_empty() {
                    if !text.is_empty() && !text.ends_with('\n') {
                        text.push('\n');
                    }
                    text.push_str(&err);
                }
                Ok((o.status.success(), text))
            }
            Ok(Err(e)) => Err(format!("{name} could not start: {e}")),
            Err(_) => Err(format!("{name} did not finish in {} s", timeout.as_secs())),
        }
    }

    /// A custom command's words: split on whitespace, with double quotes keeping a phrase together.
    pub fn split_command(command: &str) -> Vec<String> {
        let mut out = vec![];
        let mut cur = String::new();
        let mut quoted = false;
        let mut any = false;
        for c in command.chars() {
            if c == '"' {
                quoted = !quoted;
                any = true;
            } else if c.is_whitespace() && !quoted {
                if any {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            } else {
                cur.push(c);
                any = true;
            }
        }
        if any {
            out.push(cur);
        }
        out
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn custom_commands_split_on_spaces_and_keep_quoted_phrases() {
            assert_eq!(split_command("mcp list"), ["mcp", "list"]);
            assert_eq!(
                split_command(" -p \"say hi\"  --x "),
                ["-p", "say hi", "--x"]
            );
            assert!(split_command("   ").is_empty());
        }
    }
}

// serde_json instantiates each `Deserialize` impl once per deserializer type. Parsing every
// input through `serde_json::Value` keeps one copy per type: the same impl the many `from_value`
// callsites already link (the app binary's 17 MiB cap).
#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_string<T: serde::Serialize + ?Sized>(t: &T) -> serde_json::Result<String> {
    serde_json::to_string(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_vec<T: serde::Serialize + ?Sized>(t: &T) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_vec_pretty<T: serde::Serialize + ?Sized>(
    t: &T,
) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec_pretty(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_string_pretty<T: serde::Serialize + ?Sized>(
    t: &T,
) -> serde_json::Result<String> {
    serde_json::to_string_pretty(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_from_slice<T: serde::de::DeserializeOwned>(b: &[u8]) -> serde_json::Result<T> {
    serde_json::from_value(serde_json::from_slice(b)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_from_str<T: serde::de::DeserializeOwned>(s: &str) -> serde_json::Result<T> {
    serde_json::from_value(serde_json::from_slice(s.as_bytes())?)
}
