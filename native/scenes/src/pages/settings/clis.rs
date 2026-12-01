//! The agent programs on this computer, for onboarding (011) and Settings > Agents and Providers: the ones the back
//! end detected (`Live::detected`, the core's `detect`), each one's version (`<cli> --version` through seq-clis,
//! `commands::cli_versions`) and whether it is signed in: Claude Code and Codex by the provider probe
//! (`seq_providers::probe`), Cursor by its own status command (`cursor-agent status`), Gemini CLI by whether its login
//! file exists. Nothing here reads a
//! token or a credentials file. Connect opens the CLI's own sign-in where the person can see it.
//!
//! The checks themselves are the back end's person-asked probes (`Api::provider_status_check_one`): one provider at a
//! time, when it is picked, its Retry is pressed or its row's Check again is pressed. This page reads the rows then;
//! nothing scans at launch, polls at idle or checks every CLI together.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use gpui::{App, AppContext, Entity, Global, SharedString};
use nova_data::sequence_core as core;
use nova_data::Api;

/// Whether an agent program is signed in, as its own status says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignIn {
    SignedIn,
    SignedOut,
    /// No status command (Grok), or it did not answer.
    Unknown,
}

/// One agent program Sequence can run.
#[derive(Clone, Debug, PartialEq)]
pub struct Cli {
    /// The core's id: claude, codex, gemini, grok, cursor.
    pub kind: String,
    pub name: SharedString,
    /// Where it is installed; `None` when it is not on this computer.
    pub path: Option<PathBuf>,
    pub version: Option<String>,
    pub sign_in: SignIn,
    /// Who it is signed in as, from its own status line (an email, an organisation or the plan; never a key).
    pub account: Option<String>,
    /// The environment its runs get (a Sequence account's config home; empty: the CLI's own default home), for the
    /// status check and the sign-in.
    pub env: Vec<(String, String)>,
    /// Where the check and the sign-in run: the person's home folder.
    pub cwd: Option<PathBuf>,
    /// How a missing program goes on this computer (the resolved command); `None` where Sequence
    /// knows no installer for it.
    pub install: Option<Install>,
}

/// How a missing agent program goes on this computer: the platform command, Sequence's verified
/// managed runtime, or the vendor's page where this computer has no supported managed target.
#[derive(Clone, Debug, PartialEq)]
pub enum Install {
    Command { argv: Vec<String>, method: &'static str },
    Managed { provider: String, method: &'static str },
    Page { url: &'static str },
}

impl Install {
    pub fn argv(&self) -> Option<&[String]> {
        match self {
            Install::Command { argv, .. } => Some(argv),
            _ => None,
        }
    }

    pub fn method(&self) -> &'static str {
        match self {
            Install::Command { method, .. } | Install::Managed { method, .. } => method,
            Install::Page { .. } => "the vendor",
        }
    }
}

impl Cli {
    pub fn installed(&self) -> bool {
        self.path.is_some()
    }

    /// The line a row shows under or beside it.
    pub fn status(&self) -> &'static str {
        match (self.installed(), self.sign_in) {
            (false, _) => "Not installed",
            (true, SignIn::SignedIn) => "Signed in",
            (true, SignIn::SignedOut) => "Signed out",
            (true, SignIn::Unknown) => "Installed",
        }
    }
}

/// The variables that name a CLI's config home or credential storage mode; a parent's never reach a check or a sign-in.
const HOME_VARS: [&str; 7] = ["CLAUDE_CONFIG_DIR", "CODEX_HOME", "GEMINI_CLI_HOME", "GEMINI_HOME", "GROK_HOME", "AGY_ACP_FORCE_FILE_STORAGE", "PI_CODING_AGENT_DIR"];

/// The CLI's own status command (the arguments after the program), for a CLI the provider probe does not cover.
fn status_args(kind: &str) -> Option<&'static [&'static str]> {
    match kind {
        "cursor" => Some(&["status"]),
        _ => None,
    }
}

/// The CLI's own sign-in (the arguments after the program), as `seq_providers::login_flow` starts it.
pub fn login_args(kind: &str) -> &'static [&'static str] {
    match kind {
        "claude" | "devin" | "opencode" => &["auth", "login"],
        "codex" | "grok" | "cursor" => &["login"],
        "antigravity" => &["acp", "--login"],
        _ => &[],
    }
}

fn command(program: &Path, args: &[&str], env: &[(String, String)], cwd: Option<&Path>) -> Command {
    let mut c = Command::new(program);
    c.args(args);
    if let Some(d) = cwd.filter(|d| d.is_dir()) {
        c.current_dir(d);
    }
    for v in HOME_VARS {
        c.env_remove(v);
    }
    c.envs(env.iter().map(|(k, v)| (k, v)));
    core::process::hide_console(&mut c);
    c
}

/// Who a CLI's status output says it is signed in as: Claude Code's email or organisation, else its plan; Codex's
/// "Logged in using ChatGPT" says ChatGPT, an API key login says "API key" (the masked key after it is dropped).
pub fn account_of(kind: &str, output: &str) -> Option<String> {
    match kind {
        "claude" => {
            let v: nova_data::serde_json::Value = crate::json_from_str(output.trim()).ok()?;
            let (who, plan) = nova_data::seq_accounts::claude_status_info(&v);
            who.or(plan.map(|p| p.name))
        }
        _ => output.lines().find_map(|l| {
            let rest = l.trim().strip_prefix("Logged in using ")?;
            let who = rest.split(" - ").next()?.trim();
            Some(if who.to_lowercase().contains("api key") { "API key".to_string() } else { who.to_string() })
        }),
    }
}

/// Runs the CLI's status command: its exit code says signed in, with what it printed (both streams); `None` when it
/// did not finish in 10 s.
fn run_status(program: &Path, args: &[&str], env: &[(String, String)], cwd: Option<&Path>) -> Option<(bool, String)> {
    use std::io::Read;
    let mut child = command(program, args, env, cwd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().ok()?;
    let read = |r: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut s = String::new();
            if let Some(mut r) = r {
                let _ = r.read_to_string(&mut s);
            }
            s
        })
    };
    let out = read(child.stdout.take().map(|r| Box::new(r) as Box<dyn Read + Send>));
    let err = read(child.stderr.take().map(|r| Box::new(r) as Box<dyn Read + Send>));
    let start = Instant::now();
    loop {
        if let Ok(Some(s)) = child.try_wait() {
            let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
            return Some((s.success(), format!("{out}\n{err}")));
        }
        if start.elapsed() > deadline(Duration::from_secs(10)) {
            let _ = child.kill();
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// What a CLI's checks and sign-in get: the environment of the account a new chat runs on (none without a Sequence
/// account: the CLI then reads its own default home, as it does outside Sequence; naming that home explicitly changes
/// where some CLIs look), its config home, and the person's home folder to run in.
pub(crate) fn env_for(live: &nova_data::seq_shell::live::Live, kind: &str) -> (Vec<(String, String)>, PathBuf, Option<PathBuf>) {
    let a = live.account_for(0, kind);
    let home = a.config_dir.parent().map(Path::to_path_buf);
    (a.env.to_vec(), a.config_dir, home)
}

/// How long a check waits on a test back end (the fake CLIs, `nova_data::testing`): a fake answers at once, but a loaded
/// machine can take seconds to start a script, which the product's deadlines would count as no version or no sign-in.
const PATIENT: Duration = Duration::from_secs(120);

/// `product`, the deadline the app gives a CLI check; [`PATIENT`] on a test back end only.
fn deadline(product: Duration) -> Duration {
    if nova_data::testing::fake_installer().is_some() {
        PATIENT
    } else {
        product
    }
}

/// Checks one detected CLI: its version and its sign-in. Claude Code and Codex are asked through the provider probe
/// (`seq_providers::probe`, after T3 Code's, MIT, T3 Tools Inc.): Claude's `initialize` account, Codex's `account/read`.
/// Cursor answers its own status command; Gemini CLI's login file existing is its sign-in.
fn check(d: nova_data::sequence_core::detect::DetectedCli, env: Vec<(String, String)>, config: PathBuf, cwd: Option<PathBuf>) -> (Cli, Option<String>) {
    let version = nova_data::seq_clis::read_version_within(&d.path, &[], deadline(nova_data::seq_clis::VERSION_TIMEOUT));
    let mut account = None;
    let mut auth = None;
    let sign_in = match d.kind.as_str() {
        "claude" | "codex" => {
            let r = probe_one(&d, &env, &config, cwd.as_deref());
            let label = r.auth.label.as_deref().map(short_label);
            account = r.auth.email.clone().or_else(|| label.clone().map(|l| l.strip_suffix(" plan").unwrap_or(&l).to_string()));
            auth = label;
            sign_in_of(&r)
        }
        kind if seq_providers::acp_args(kind).is_some() => {
            let r = probe_one(&d, &env, &config, cwd.as_deref());
            sign_in_of(&r)
        }
        _ => match status_args(&d.kind) {
            Some(args) => match run_status(&d.path, args, &env, cwd.as_deref()) {
                Some((true, out)) => {
                    account = account_of(&d.kind, &out);
                    auth = auth_of(&d.kind, &out);
                    SignIn::SignedIn
                }
                Some((false, _)) => SignIn::SignedOut,
                None => SignIn::Unknown,
            },
            // Gemini CLI has no status command: its login file existing is the sign-in (existence only, never opened).
            None if d.kind == "gemini" => {
                if gemini_signed_in(&config) {
                    SignIn::SignedIn
                } else {
                    SignIn::SignedOut
                }
            }
            None => SignIn::Unknown,
        },
    };
    (Cli { kind: d.kind, name: d.name.into(), path: Some(d.path), version, sign_in, account, env, cwd, install: None }, auth)
}

/// Runs the provider probe for Claude Code, Codex or an ACP agent with the account's environment (blocking: a check thread's).
fn probe_one(d: &nova_data::sequence_core::detect::DetectedCli, env: &[(String, String)], config: &Path, cwd: Option<&Path>) -> seq_providers::probe::ProbeResult {
    let account = seq_providers::AccountEnv { account_id: String::new(), provider: d.kind.clone(), config_dir: config.to_path_buf(), env: env.to_vec().into() };
    let cwd = cwd.filter(|c| c.is_dir()).map(Path::to_path_buf).unwrap_or_else(std::env::temp_dir);
    let (path, kind, name) = (d.path.clone(), d.kind.clone(), d.name.clone());
    let acp = seq_providers::acp_args(&kind).map(|a| a.to_vec());
    nova_data::seq_shell::rt::block_on(async move {
        match (kind.as_str(), acp) {
            ("claude", _) => seq_providers::probe::claude_within(&path, &account, &cwd, deadline(seq_providers::probe::AUTH_TIMEOUT)).await,
            ("codex", _) => seq_providers::probe::codex_within(&path, &account, &cwd, deadline(seq_providers::probe::AUTH_TIMEOUT)).await,
            (_, Some(args)) => seq_providers::probe::acp_within(&name, &path, &args, &account, &cwd, deadline(seq_providers::probe::ACP_AUTH_TIMEOUT)).await,
            _ => seq_providers::probe::ProbeResult::not_installed(&name),
        }
    })
}

/// A row's sign-in from a probe: signed in, signed out, or unknown (its check failed or timed out).
pub fn sign_in_of(r: &seq_providers::probe::ProbeResult) -> SignIn {
    use seq_providers::probe::AuthStatus;
    match r.auth.status {
        AuthStatus::Authenticated => SignIn::SignedIn,
        AuthStatus::Unauthenticated => SignIn::SignedOut,
        AuthStatus::Unknown => SignIn::Unknown,
    }
}

/// A probe's sign-in label as a row says it: an API key is "API key", a subscription is its plan ("Max plan",
/// "ChatGPT Pro 200 plan"), a cloud keeps its name ("Amazon Bedrock").
pub fn short_label(label: &str) -> String {
    if label.to_lowercase().ends_with("api key") {
        return "API key".into();
    }
    match label.strip_suffix(" Subscription") {
        Some(plan) => format!("{} plan", plan.strip_prefix("Claude ").unwrap_or(plan)),
        None => label.to_string(),
    }
}

/// How a signed-in CLI is signed in, from its status output (after T3 Code's provider snapshot, MIT, T3 Tools Inc.):
/// Claude's cloud route (Bedrock, Vertex), an API key, or its plan; Codex's ChatGPT plan or an API key.
pub fn auth_of(kind: &str, output: &str) -> Option<String> {
    match kind {
        "claude" => {
            let v: nova_data::serde_json::Value = crate::json_from_str(output.trim()).ok()?;
            let s = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_lowercase).filter(|x| !x.is_empty() && x != "none");
            match s("apiProvider").as_deref() {
                Some("bedrock") => return Some("Amazon Bedrock".into()),
                Some("vertex") => return Some("Google Vertex AI".into()),
                _ => {}
            }
            let method = s("authMethod").unwrap_or_default().replace(['_', '-', ' '], "");
            if s("apiKeySource").is_some() || matches!(method.as_str(), "apikey" | "anthropicapikey" | "anthropicauthtoken") {
                return Some("API key".into());
            }
            let (_, plan) = nova_data::seq_accounts::claude_status_info(&v);
            plan.map(|p| if p.name == "API key" { p.name } else { format!("{} plan", p.name) })
        }
        "codex" => output.lines().find_map(|l| {
            let how = l.trim().strip_prefix("Logged in using ")?.split(" - ").next()?.trim().to_lowercase();
            Some(if how.contains("api key") { "API key".to_string() } else if how.contains("chatgpt") { "ChatGPT plan".to_string() } else { return None })
        }),
        _ => None,
    }
}

impl Cli {
    /// The command that signs this CLI in, as a person types it ("claude auth login"); `None` without one.
    pub fn fix(&self) -> Option<String> {
        let args = login_args(&self.kind);
        if args.is_empty() && self.kind != "pi" {
            return None;
        }
        let program = self.path.as_deref().and_then(|p| p.file_stem()).and_then(|f| f.to_str()).unwrap_or(&self.kind).to_string();
        Some(if args.is_empty() { program } else { format!("{program} {}", args.join(" ")) })
    }
}

/// Gemini CLI's sign-in is its login file existing (never opened), in the account's login folder: an account home that
/// is not itself `.gemini` keeps it in `<home>/.gemini` (`seq_accounts::login_dir`).
fn gemini_signed_in(config: &Path) -> bool {
    nova_data::seq_accounts::login_dir("gemini", config).join("oauth_creds.json").exists()
}

/// Is `program` runnable on this computer's PATH (the same extended PATH detection uses).
#[cfg(test)]
thread_local! {
    /// Tests: how many times this thread walked the PATH's folders for a program.
    pub static PATH_WALKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn on_path(program: &str) -> bool {
    #[cfg(test)]
    PATH_WALKS.with(|n| n.set(n.get() + 1));
    // The app's PATH (login shell plus install folders): it follows the process PATH an installer extends.
    let path = nova_data::seq_clis::app_path();
    #[cfg(windows)]
    let names = [format!("{program}.exe"), format!("{program}.cmd"), format!("{program}.bat")];
    #[cfg(not(windows))]
    let names = [program.to_string()];
    std::env::split_paths(&path).any(|d| names.iter().any(|n| d.join(n).is_file()))
}

/// The install command for `kind`, given which installer programs are on PATH (`has`): winget
/// first on Windows (no Node needed), then Homebrew on a Mac, then npm anywhere. `None` where
/// Sequence knows no installer for the program.
fn install_spec_with(kind: &str, windows: bool, mac: bool, has: &dyn Fn(&str) -> bool) -> Option<Install> {
    use nova_data::seq_clis::{brew_name, npm_package, winget_id};
    let s = |a: &str| a.to_string();
    let desktop_target = matches!(std::env::consts::ARCH, "x86_64" | "aarch64");
    if kind == "antigravity" {
        return if desktop_target {
            Some(Install::Managed { provider: kind.into(), method: "Sequence" })
        } else {
            Some(Install::Page { url: "https://antigravity.google/" })
        };
    }
    if windows && has("winget") {
        if let Some(id) = winget_id(kind) {
            let argv = ["winget", "install", "--id", id, "-e", "--accept-source-agreements", "--accept-package-agreements"].map(s);
            return Some(Install::Command { argv: argv.into(), method: "winget" });
        }
    }
    if mac && has("brew") {
        if let Some((name, cask)) = brew_name(kind) {
            let mut argv = vec![s("brew"), s("install")];
            if cask {
                argv.push(s("--cask"));
            }
            argv.push(s(name));
            return Some(Install::Command { argv, method: "Homebrew" });
        }
    }
    if has("npm") {
        if let Some(pkg) = npm_package(kind) {
            return Some(Install::Command { argv: [s("npm"), s("install"), s("-g"), s(pkg)].into(), method: "npm" });
        }
    }
    if kind == "codex" && desktop_target && !has("winget") && !has("brew") && !has("npm") {
        return Some(Install::Managed { provider: kind.into(), method: "Sequence" });
    }
    None
}

/// Which installers (winget, Homebrew, npm) are on the app's PATH, by that PATH. Providers draws [`known`] on every
/// frame before the first check, and each kind asked the folders again: a few hundred `stat`s a frame. A person's
/// check forgets them ([`forget_installers`]), so an installer added while the app runs shows on the next check.
static INSTALLERS: std::sync::Mutex<Option<(String, [bool; 3])>> = std::sync::Mutex::new(None);
const INSTALLER_PROGRAMS: [&str; 3] = ["winget", "brew", "npm"];

fn installer_on_path(program: &str) -> bool {
    let Some(i) = INSTALLER_PROGRAMS.iter().position(|p| *p == program) else { return on_path(program) };
    let path = nova_data::seq_clis::app_path();
    let mut slot = INSTALLERS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((basis, has)) = slot.as_ref() {
        if *basis == path {
            return has[i];
        }
    }
    let has = INSTALLER_PROGRAMS.map(on_path);
    *slot = Some((path, has));
    has[i]
}

/// Forgets which installers are on PATH: the next [`install_spec`] looks again.
pub fn forget_installers() {
    *INSTALLERS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The install command for `kind` on this computer (the installers on PATH, looked up once per PATH).
pub fn install_spec(kind: &str) -> Option<Install> {
    install_spec_with(kind, cfg!(windows), cfg!(target_os = "macos"), &installer_on_path)
}

/// The vendor's own install page, for a program Sequence cannot put on this computer itself —
/// one with no known installer, or one whose installers are all missing (264). `None` only for
/// a kind Sequence does not know.
pub fn install_page(kind: &str) -> Option<&'static str> {
    match kind {
        "claude" => Some("https://code.claude.com/docs/en/setup"),
        "codex" => Some("https://github.com/openai/codex"),
        "gemini" => Some("https://github.com/google-gemini/gemini-cli"),
        "grok" => Some("https://docs.x.ai/build/overview"),
        "cursor" => Some("https://cursor.com/docs/cli/installation"),
        "opencode" => Some("https://opencode.ai/docs/"),
        // Devin ships inside its desktop app: the vendor's home page is where it is downloaded.
        "devin" => Some("https://devin.ai/"),
        "kiro" => Some("https://kiro.dev/docs/cli/"),
        "fx" => Some("https://fx.sh/"),
        "pi" => Some("https://pi.dev"),
        "antigravity" => Some("https://antigravity.google/"),
        _ => None,
    }
}

/// What an agent's header shows after its name: its version, the update pill when it is below the version Sequence
/// supports (`seq_clis::MIN_VERSIONS`), or nothing when its version is unknown.
#[derive(Clone, Debug, PartialEq)]
pub enum VersionBadge {
    Version(String),
    Update { label: String, command: String },
    Nothing,
}

pub fn version_badge(c: &Cli) -> VersionBadge {
    use nova_data::seq_clis::{version_status, VersionStatus};
    let v = version_status(&c.kind, c.version.as_deref());
    match v.status {
        VersionStatus::Ok => VersionBadge::Version(format!("v{}", v.version.unwrap_or_default())),
        VersionStatus::BelowMinimum => VersionBadge::Update { label: format!("Update to {}", v.min_version.unwrap_or_default()), command: v.update_hint.unwrap_or_default() },
        VersionStatus::Unknown => VersionBadge::Nothing,
    }
}


/// Whether this detected program is one of Sequence's managed runtimes.
pub fn managed_cli_path(kind: &str, path: Option<&Path>) -> bool {
    let Some(path) = path else { return false };
    let text = path.to_string_lossy().replace('\\', "/");
    match kind {
        "codex" => text.contains("/tools/codex/versions/"),
        "antigravity" => text.contains("/tools/antigravity-acp/"),
        _ => false,
    }
}

/// What a provider card says about one CLI: where its version stands against the floor and the latest release.
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderLine {
    pub version: Option<String>,
    pub latest: Option<String>,
    pub floor: nova_data::seq_clis::VersionStatus,
    pub min: Option<String>,
    pub hint: Option<String>,
    /// "Update to latest" is offered: installed, the CLI has its own update command, and it is below the floor or
    /// behind the latest.
    pub update: bool,
}

pub fn provider_line(c: &Cli, latest: Option<&str>) -> ProviderLine {
    use nova_data::seq_clis::{cmp_versions, version_status, VersionStatus};
    let v = version_status(&c.kind, c.version.as_deref());
    let behind = match (c.version.as_deref(), latest) {
        (Some(have), Some(l)) => cmp_versions(have, l) == std::cmp::Ordering::Less,
        _ => false,
    };
    let managed = c.kind == "antigravity" || managed_cli_path(&c.kind, c.path.as_deref());
    let update = c.installed() && (v.update_hint.is_some() || managed) && (v.status == VersionStatus::BelowMinimum || behind);
    ProviderLine { version: v.version, latest: latest.map(String::from), floor: v.status, min: v.min_version, hint: v.update_hint, update }
}

impl ProviderLine {
    /// The tip on the alert glyph beside the version, only when it is under the floor Sequence supports. Review 10 (Nov
    /// 20 2026, "we're not doing this double UI element ... could be like an alert"): the version column keeps the
    /// version and the glyph says the rest on hover; it read "Below the supported X." in place of the version, beside
    /// the update pill. Review 8: the pill's tooltip names the version it moves to, so nothing repeats "Latest X. Update with Y."
    pub fn unsupported_tip(&self) -> Option<String> {
        use nova_data::seq_clis::VersionStatus;
        (self.update && self.floor == VersionStatus::BelowMinimum).then(|| format!("Below the supported {}", self.min.clone().unwrap_or_default()))
    }
}

/// Every agent program Sequence knows, not checked yet (what the pages show while the first check runs).
pub fn known() -> Vec<Cli> {
    core::detect::KNOWN
        .iter()
        .map(|(kind, name, _)| Cli {
            kind: kind.to_string(),
            name: SharedString::from(*name),
            path: None,
            version: None,
            sign_in: SignIn::Unknown,
            account: None,
            env: Vec::new(),
            cwd: None,
            install: install_spec(kind),
        })
        .collect()
}

/// Every agent program Sequence knows, in the core's order: the detected ones checked side by side, the rest not
/// installed. Blocking: run it off the foreground.
pub fn probe(api: &Api) -> Vec<Cli> {
    probe_auth(api).0
}

/// [`probe`] with how each signed-in CLI is signed in.
pub fn probe_auth(api: &Api) -> (Vec<Cli>, Vec<(String, String)>) {
    let Some(live) = api.live.get().cloned() else { return (Vec::new(), Vec::new()) };
    let found = live.detected();
    let jobs: Vec<_> = found
        .into_iter()
        .map(|d| {
            let (env, config, cwd) = env_for(&live, &d.kind);
            std::thread::spawn(move || check(d, env, config, cwd))
        })
        .collect();
    let (checked, auths): (Vec<Cli>, Vec<Option<String>>) = jobs.into_iter().filter_map(|j| j.join().ok()).unzip();
    let auths: Vec<(String, String)> = checked.iter().zip(auths).filter_map(|(c, a)| a.map(|a| (c.kind.clone(), a))).collect();
    let list = core::detect::KNOWN
        .iter()
        .map(|(kind, name, _)| {
            checked.iter().find(|c| c.kind == *kind).cloned().unwrap_or(Cli {
                kind: kind.to_string(),
                name: SharedString::from(*name),
                path: None,
                version: None,
                sign_in: SignIn::Unknown,
                account: None,
                env: Vec::new(),
                cwd: None,
                install: install_spec(kind),
            })
        })
        .collect();
    (list, auths)
}

/// Opens the CLI's own sign-in where the person can see it (a console window on Windows; the CLI opens the browser)
/// and returns once that window closes. Sequence never sees a password or a token.
pub fn sign_in(cli: &Cli) -> Result<(), String> {
    sign_in_args(cli, login_args(&cli.kind))
}

/// `sign_in` with the login argv given (gh's is `auth login`, or `auth login --hostname <host>` for one host).
pub fn sign_in_args(cli: &Cli, args: &[&str]) -> Result<(), String> {
    let path = cli.path.as_deref().filter(|p| Path::new(p).exists()).ok_or("It is not installed.")?;
    // A test back end runs the fake CLI as a child: never a real Terminal window.
    #[cfg(target_os = "macos")]
    if nova_data::testing::fake_installer().is_none() {
        return terminal_sign_in(cli, path, args);
    }
    child_sign_in(cli, path, args)
}

/// The CLI's login in a console window (Windows) or as a plain child (elsewhere, and every test back end); returns when
/// it exits.
fn child_sign_in(cli: &Cli, path: &Path, args: &[&str]) -> Result<(), String> {
    #[cfg(windows)]
    let mut c = {
        use std::os::windows::process::CommandExt;
        let line: Vec<String> = std::iter::once(path.to_string_lossy().into_owned()).chain(args.iter().map(|a| a.to_string())).map(|a| if a.contains(' ') { format!("\"{a}\"") } else { a }).collect();
        let mut c = command(Path::new("cmd"), &[], &cli.env, cli.cwd.as_deref());
        c.raw_arg(format!("/c start \"Sign in to {}\" /wait cmd /c \"{} || pause\"", cli.name, line.join(" ")));
        c
    };
    #[cfg(not(windows))]
    let mut c = command(path, args, &cli.env, cli.cwd.as_deref());
    let status = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().map_err(|e| format!("could not open the sign-in for {}: {e}", cli.name))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{} sign-in did not finish.", cli.name))
    }
}

/// How long a Terminal sign-in may take before the row gives up on it.
#[cfg(target_os = "macos")]
const SIGN_IN_WAIT: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// `s` as one single-quoted shell word.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn shell_word(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// The script a macOS sign-in runs in a Terminal window: the account's home variables only (the person's own are
/// unset, as [`command`] does), the CLI's login with the window's keyboard, its exit code written to `status_file`,
/// then a pause so the person can read what the CLI said.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn terminal_script(path: &Path, args: &[&str], env: &[(String, String)], cwd: Option<&Path>, status_file: &Path) -> String {
    let mut out = String::from("#!/bin/sh\n");
    for v in HOME_VARS {
        out += &format!("unset {v}\n");
    }
    for (k, v) in env {
        out += &format!("export {k}={}\n", shell_word(v));
    }
    if let Some(d) = cwd.filter(|d| d.is_dir()) {
        out += &format!("cd {}\n", shell_word(&d.to_string_lossy()));
    }
    let line: Vec<String> = std::iter::once(path.to_string_lossy().into_owned()).chain(args.iter().map(|a| a.to_string())).map(|a| shell_word(&a)).collect();
    out += &format!("{}\nstatus=$?\necho \"$status\" > {}\necho\nprintf 'Done. Press return to close this window.'\nread _\n", line.join(" "), shell_word(&status_file.to_string_lossy()));
    out
}

/// macOS: a CLI without a headless login (Devin) signs in in a Terminal window the person can type into; with no
/// window its login read a closed stdin and quit ("Login canceled"). Returns once the login has exited (its code in the
/// status file; `open -W` would wait for Terminal itself to quit), at most [`SIGN_IN_WAIT`]; the window stays open on
/// its own pause until the person closes it.
#[cfg(target_os = "macos")]
fn terminal_sign_in(cli: &Cli, path: &Path, args: &[&str]) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("sign-in-{}-{}", cli.kind, std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| format!("could not open the sign-in for {}: {e}", cli.name))?;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).ok();
    let (script, status_file) = (dir.join("sign-in.command"), dir.join("status"));
    let run = || -> Result<(), String> {
        std::fs::write(&script, terminal_script(path, args, &cli.env, cli.cwd.as_deref(), &status_file)).map_err(|e| e.to_string())?;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
        let mut c = Command::new("open");
        c.args(["-a", "Terminal"]).arg(&script);
        let st = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().map_err(|e| e.to_string())?;
        st.success().then_some(()).ok_or_else(|| "Terminal did not open".to_string())
    };
    let opened = run();
    let started = std::time::Instant::now();
    let mut code = None;
    while opened.is_ok() && started.elapsed() < SIGN_IN_WAIT {
        // The script writes the code in one echo; a read between its open and its write sees an empty file.
        code = std::fs::read_to_string(&status_file).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        if code.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    let _ = std::fs::remove_dir_all(&dir);
    opened.map_err(|e| format!("could not open the sign-in for {}: {e}", cli.name))?;
    match code.as_deref() {
        Some("0") => Ok(()),
        _ => Err(format!("{} sign-in did not finish.", cli.name)),
    }
}

/// Runs the resolved install command where the person can see it (a console window on Windows; the
/// installer answers its own questions there) and returns once that window closes. A program the
/// spec names that is not on PATH fails closed, the same Err a missing CLI's sign-in gives — never
/// a `|| pause` window nobody can close (1ebdfeafe). On a test back end every offer, however it was made, runs the
/// boot's fake instead (`nova_data::testing::fake_installer`, set in-process only), never brew, npm or winget (1098).
fn run_install_command(cli: &Cli, argv: &[String], method: &str) -> Result<(), String> {
    let program = argv.first().map(String::as_str).unwrap_or_default();
    if program.is_empty() || !on_path(program) {
        return Err(format!("{} is not on this computer: install {} yourself, then come back.", method, cli.name));
    }
    #[cfg(windows)]
    let mut c = {
        use std::os::windows::process::CommandExt;
        let mut c = command(Path::new("cmd"), &[], &cli.env, cli.cwd.as_deref());
        c.raw_arg(format!("/c start \"Install {}\" /wait cmd /c \"{} || pause\"", cli.name, argv.join(" ")));
        c
    };
    #[cfg(not(windows))]
    let mut c = {
        let args: Vec<&str> = argv[1..].iter().map(String::as_str).collect();
        command(Path::new(program), &args, &cli.env, cli.cwd.as_deref())
    };
    let status = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().map_err(|e| format!("could not start the install of {}: {e}", cli.name))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{} did not install.", cli.name))
    }
}

fn install_with_api(cli: &Cli, api: Option<std::sync::Arc<Api>>) -> Result<(), String> {
    let Some(inst) = &cli.install else {
        return Err(format!("{} cannot be installed from here.", cli.name));
    };
    match inst {
        Install::Managed { provider, .. } => {
            if let Some(fake) = nova_data::testing::fake_installer() {
                let argv = vec![fake.to_string_lossy().into_owned()];
                return run_install_command(cli, &argv, "the test installer");
            }
            let api = api.ok_or_else(|| format!("{} cannot be installed before the app finishes starting.", cli.name))?;
            let operation = api.provider_install_start(provider)?;
            let started = Instant::now();
            loop {
                let state = api.provider_install_state(provider);
                if state.operation_id.as_deref() == Some(operation.as_str()) {
                    match state.phase {
                        nova_data::seq_shell::provider_install::InstallPhase::Succeeded => return Ok(()),
                        nova_data::seq_shell::provider_install::InstallPhase::Failed => {
                            return Err(state.message.unwrap_or_else(|| format!("{} did not install.", cli.name)));
                        }
                        nova_data::seq_shell::provider_install::InstallPhase::Cancelled => return Ok(()),
                        _ => {}
                    }
                }
                if started.elapsed() > Duration::from_secs(45 * 60 + 30) {
                    let _ = api.provider_install_cancel(&operation);
                    return Err(format!("The {} install did not finish in time.", cli.name));
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        Install::Page { url } => return Err(format!("Install {} from {}.", cli.name, url)),
        Install::Command { argv: spec_argv, method } => {
            let fake = nova_data::testing::fake_installer().map(|p| vec![p.to_string_lossy().into_owned()]);
            let argv = fake.as_ref().unwrap_or(spec_argv);
            run_install_command(cli, argv, method)
        }
    }
}

pub fn install(cli: &Cli) -> Result<(), String> {
    install_with_api(cli, nova_data::current())
}

/// The app's view of the agent programs: read at launch and after each back end check, again on Find
/// installed CLIs and after a sign-in.
#[derive(Default)]
pub struct Clis {
    pub list: Vec<Cli>,
    pub checking: bool,
    pub checked: bool,
    /// A check was asked for while one ran (a sign-in that ended mid-check): it runs again once that one ends.
    pub again: bool,
    /// Checks finished.
    pub runs: usize,
    /// The CLIs whose sign-in window is open (their Connect waits).
    pub signing: Vec<String>,
    /// The CLIs whose installer is running (their Install waits).
    pub installing: Vec<String>,
    /// The CLIs a one-provider check is running for (the provider row's Check again and the add wizard's Retry).
    pub checking_one: Vec<String>,
    /// Each installed CLI's latest release (`seq_clis::latest`), where the check found one.
    pub latest: Vec<(String, String)>,
    /// When the last check finished (Settings > Providers: "Checked just now").
    pub at: Option<Instant>,
    /// How each signed-in CLI is signed in (plan, API key, Bedrock), from its status output: [`auth_of`].
    pub auths: Vec<(String, String)>,
}

struct Global_(Entity<Clis>);

impl Global for Global_ {}

/// Whether `kind`'s own sign-in is running now; a read only, it never starts the registry.
pub(crate) fn signing_now(kind: &str, cx: &App) -> bool {
    cx.try_global::<Global_>().is_some_and(|g| g.0.read(cx).signing.iter().any(|k| k == kind))
}

/// The agent programs as last checked (`None` in scenes and tests without a back end, which read the sample). Reading
/// never starts a check (orchestrator, Nov 22: a test that drew Home ran the person's real CLIs and the npm and GitHub
/// registry fetches through the composer's model picker). A person picking, adding or checking one provider starts
/// that provider's check ([`refresh_one`]).
pub fn clis(cx: &mut App) -> Option<Entity<Clis>> {
    if let Some(g) = cx.try_global::<Global_>() {
        return Some(g.0.clone());
    }
    nova_data::api(cx)?;
    let e = cx.new(|_| Clis::default());
    cx.set_global(Global_(e.clone()));
    Some(e)
}

/// The back end says a person-asked provider check finished.
pub const STATUS_TOPIC: &str = "providers://status";

/// Follows the back end's person-asked checks from launch, whatever page is open. Only the app calls it
/// (app/src/main.rs): a view never starts a check, so tests stay off the person's CLIs.
pub fn at_launch(cx: &mut App) {
    if let Some(bus) = nova_data::bus(cx) {
        cx.subscribe(&bus, |_, ev: &nova_data::AppEvent, cx| {
            if ev.topic == STATUS_TOPIC {
                refresh(cx);
            }
            if ev.topic == "clis://install_progress" {
                cx.refresh_windows();
            }
        })
        .detach();
    }
}

/// What the page reads: the back end's person-asked provider rows, each CLI's place and environment from detection,
/// and when the newest row was checked. `None` before the first check (an empty book): the page keeps waiting rather
/// than say nothing is installed.
fn read_status(api: &Api) -> Option<(Vec<Cli>, Vec<(String, String)>, Option<i64>)> {
    let rows = api.provider_status();
    if rows.is_empty() {
        return None;
    }
    let live = api.live.get().cloned()?;
    Some(from_status(&rows, &live.detected(), &|kind| env_for(&live, kind)))
}

/// The back end's rows as the page's list, in the core's order: a found, installed CLI with its version, sign-in, who it
/// is signed in as and how (its plan, an API key, a cloud); the rest not installed, with their installer. The third
/// value is when the newest row was checked: a check that failed keeps its last good row, so the page's "Checked …"
/// says how old the reading is.
#[allow(clippy::type_complexity)]
pub fn from_status(
    rows: &[seq_providers::status::ProviderStatus],
    found: &[core::detect::DetectedCli],
    env_of: &dyn Fn(&str) -> (Vec<(String, String)>, PathBuf, Option<PathBuf>),
) -> (Vec<Cli>, Vec<(String, String)>, Option<i64>) {
    let mut auths = Vec::new();
    let list = core::detect::KNOWN
        .iter()
        .map(|(kind, name, _)| {
            let row = rows.iter().find(|r| r.provider == *kind && r.result.installed);
            match (row, found.iter().find(|d| d.kind == *kind)) {
                (Some(r), Some(d)) => {
                    let label = r.result.auth.label.as_deref().map(short_label);
                    let account = r.result.auth.email.clone().or_else(|| label.clone().map(|l| l.strip_suffix(" plan").unwrap_or(&l).to_string()));
                    if let Some(l) = label {
                        auths.push((kind.to_string(), l));
                    }
                    let (env, _, cwd) = env_of(kind);
                    Cli {
                        kind: kind.to_string(),
                        name: SharedString::from(r.name.clone()),
                        path: Some(d.path.clone()),
                        version: r.result.version.clone(),
                        sign_in: sign_in_of(&r.result),
                        account,
                        env,
                        cwd,
                        install: None,
                    }
                }
                _ => Cli { kind: kind.to_string(), name: SharedString::from(*name), path: None, version: None, sign_in: SignIn::Unknown, account: None, env: Vec::new(), cwd: None, install: install_spec(kind) },
            }
        })
        .collect();
    (list, auths, rows.iter().map(|r| r.checked_at).max())
}

/// What the pages draw, in place of the real check (scenes and tests, where there is no back end).
pub fn set(cx: &mut App, list: Vec<Cli>) -> Entity<Clis> {
    set_with_auth(cx, list, Vec::new())
}

/// [`set`] with how each signed-in CLI is signed in.
pub fn set_with_auth(cx: &mut App, list: Vec<Cli>, auths: Vec<(String, String)>) -> Entity<Clis> {
    let e = cx.new(|_| Clis { list, auths, checked: true, at: Some(Instant::now()), ..Default::default() });
    cx.set_global(Global_(e.clone()));
    e
}

/// Whether any agent program on this computer can answer a chat send: installed, whatever its
/// sign-in says (an installed signed-out one's turn names that itself). `None` while the first
/// check runs — a send then goes ahead and the back end names anything missing — and where the
/// list was never set (samples without a stage).
pub fn any_ready(cx: &mut App) -> Option<bool> {
    let c = clis(cx)?.read(cx);
    c.checked.then(|| c.list.iter().any(|c| c.installed()))
}

/// The latest release of each installed CLI, over the network (`seq_clis::latest`: npm, then GitHub). Empty on a test
/// back end, which never reaches out.
fn fetch_latest(list: &[Cli]) -> Vec<(String, String)> {
    if nova_data::testing::fake_installer().is_some() {
        return Vec::new();
    }
    let kinds: Vec<&str> = list.iter().filter(|c| c.installed()).map(|c| c.kind.as_str()).collect();
    nova_data::seq_clis::latest_many(&nova_data::seq_clis::CurlHttp, &kinds, "https://registry.npmjs.org", "https://api.github.com")
        .into_iter()
        .filter_map(|(tool, r)| r.ok().map(|l| (tool, l.version)))
        .collect()
}

/// What a probe's answer does to a provider's row: a clean one — signed in or signed out — replaces it. A failed
/// one (an error or a timeout, both `Unknown` on an installed CLI) keeps the last signed-in result instead of the
/// row dropping its sign-in for a flake. The program itself gone is not a failed probe: "Not installed" still shows.
fn merge(cached: Option<&Cli>, fresh: Cli) -> Cli {
    match cached {
        Some(c) if c.installed() && c.sign_in == SignIn::SignedIn && fresh.installed() && fresh.sign_in == SignIn::Unknown => c.clone(),
        _ => fresh,
    }
}

/// Check only `kind` and file its row in the CLI view: the add wizard's Retry and an added provider's Check again.
/// Never a scan of the other providers.
pub fn refresh_one(kind: &str, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else {
        return;
    };
    forget_installers();
    let Some(e) = cx.try_global::<Global_>().map(|g| g.0.clone()) else {
        return;
    };
    let kind0 = kind.to_string();
    let kind1 = kind.to_string();
    let kind2 = kind.to_string();
    e.update(cx, |c, _| {
        if c.list.is_empty() {
            c.list = known();
        }
        if !c.checking_one.iter().any(|k| k == kind) {
            c.checking_one.push(kind.to_string());
        }
    });
    cx.refresh_windows();
    // The check runs the CLI; on the foreground it froze the window (Max, Nov 25: Continue after sign-in stalled).
    let task = cx.background_executor().spawn(async move {
        let row = api.provider_status_check_one(&kind0);
        let fresh = api.live.get().and_then(|live| {
            let d = live.detected().into_iter().find(|d| d.kind == kind1)?;
            let installed = row.result.installed && Path::new(&d.path).is_file();
            let label = row.result.auth.label.as_deref().map(short_label);
            let account = row.result.auth.email.clone().or_else(|| {
                label
                    .clone()
                    .map(|l| l.strip_suffix(" plan").unwrap_or(&l).to_string())
            });
            let (env, _, cwd) = env_for(&live, &kind1);
            Some(Cli {
                kind: d.kind,
                name: d.name.into(),
                path: installed.then_some(d.path),
                sign_in: if installed {
                    sign_in_of(&row.result)
                } else {
                    SignIn::SignedOut
                },
                version: if installed {
                    row.result.version.clone()
                } else {
                    None
                },
                account,
                install: if installed {
                    None
                } else {
                    install_spec(&kind1)
                },
                env,
                cwd,
            })
        });
        (row, fresh)
    });
    cx.spawn(async move |cx| {
        let (row, fresh) = task.await;
        cx.update(move |cx| {
            if let Some(e) = cx.try_global::<Global_>().map(|g| g.0.clone()) {
                let kind3 = kind2.clone();
                e.update(cx, |c, _| {
                    if c.list.is_empty() {
                        c.list = known();
                    }
                    if let Some(fresh) = fresh {
                        match c.list.iter_mut().find(|x| x.kind == kind3) {
                            Some(x) => *x = fresh,
                            None => c.list.push(fresh),
                        }
                    }
                    c.auths.retain(|(k, _)| k != &kind3);
                    if let Some(auth) = row.result.auth.label.as_deref() {
                        c.auths.push((kind3.clone(), short_label(auth)));
                    }
                    c.checking_one.retain(|k| k != &kind3);
                    c.checked = true;
                    c.at = Some(Instant::now());
                });
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

/// Reads the person-asked provider rows again on a background thread; the windows redraw when it is done. Reading
/// starts no probe.
pub fn refresh(cx: &mut App) {
    let (Some(api), Some(e)) = (nova_data::api(cx), cx.try_global::<Global_>().map(|g| g.0.clone())) else { return };
    forget_installers();
    if e.read(cx).checking {
        // The check under way may have read the status before a sign-in ended: check again after it (owner 22:51Z:
        // "Codex connect took tries").
        e.update(cx, |c, _| c.again = true);
        return;
    }
    e.update(cx, |c, _| c.checking = true);
    let task = cx.background_executor().spawn(async move {
        read_status(&api).map(|(list, auths, at)| {
            let latest = fetch_latest(&list);
            (list, auths, at, latest)
        })
    });
    cx.spawn(async move |cx| {
        let Some((list, mut auths, checked_at, latest)) = task.await else {
            // Before the back end's first check: nothing to read yet; its event brings the rows.
            cx.update(|cx| e.update(cx, |c, cx| {
                c.checking = false;
                cx.notify();
            }));
            return;
        };
        cx.update(|cx| {
            super::acp_auth::load(&list, cx);
            let again = e.update(cx, |c, cx| {
                let prev = std::mem::take(&mut c.list);
                let prev_auths = std::mem::take(&mut c.auths);
                let mut kept = Vec::new();
                c.list = list
                    .into_iter()
                    .map(|f| {
                        let p = prev.iter().find(|p| p.kind == f.kind);
                        let m = merge(p, f);
                        if p.is_some_and(|p| *p == m) {
                            kept.push(m.kind.clone());
                        }
                        m
                    })
                    .collect();
                // A row a failed probe kept keeps its auth label too: the probe gave none.
                for (k, a) in prev_auths {
                    if kept.contains(&k) && auths.iter().all(|(f, _)| *f != k) {
                        auths.push((k, a));
                    }
                }
                c.auths = auths;
                c.latest = latest;
                c.checking = false;
                c.checked = true;
                // How old the reading is, from the newest row's check (a failed check keeps the last good row).
                let now = nova_data::jiff::Timestamp::now().as_millisecond();
                c.at = checked_at.and_then(|t| Instant::now().checked_sub(Duration::from_millis((now - t).max(0) as u64))).or(Some(Instant::now()));
                c.runs += 1;
                cx.notify();
                std::mem::take(&mut c.again)
            });
            if again {
                refresh(cx);
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

/// Connect: the CLI's own sign-in in its window, then a fresh check when that window closes.
pub fn connect(cli: Cli, cx: &mut App) {
    let kind = cli.kind.clone();
    if let Some(e) = cx.try_global::<Global_>().map(|g| g.0.clone()) {
        if e.read(cx).signing.contains(&kind) {
            return;
        }
        e.update(cx, |c, _| c.signing.push(kind.clone()));
    }
    let task = cx.background_executor().spawn(async move { sign_in(&cli) });
    cx.spawn(async move |cx| {
        let done = task.await;
        cx.update(|cx| {
            if let Some(e) = cx.try_global::<Global_>().map(|g| g.0.clone()) {
                e.update(cx, |c, _| c.signing.retain(|k| *k != kind));
            }
            if let Err(e) = done {
                nova_kit::overlays::toast(nova_kit::overlays::Toast::error("The sign-in did not finish").detail(e), cx);
            }
            refresh_one(&kind, cx);
            // The account's models show without a restart (T72).
            super::agent_page::refresh_models(cx);
        });
    })
    .detach();
}

/// The install command the add wizard shows for `kind`, resolved for this OS (winget on Windows, Homebrew on a Mac,
/// npm elsewhere). Shown as words to copy; never run automatically, whether or not its installer is on PATH yet.
pub fn install_command(kind: &str) -> Option<String> {
    install_spec_with(kind, cfg!(windows), cfg!(target_os = "macos"), &|_| true)
        .and_then(|i| i.argv().map(|argv| argv.join(" ")))
}

/// Install: the platform's own installer where the person can see it, then a fresh check when it
/// finishes (the tile then offers the sign-in).
pub fn install_and_check(cli: Cli, cx: &mut App) {
    install_and_check_inner(cli, cx, false);
}

/// Run a managed install as an update, keeping the update pill's state in step with it.
pub fn install_update(cli: Cli, cx: &mut App) {
    install_and_check_inner(cli, cx, true);
}

fn install_and_check_inner(cli: Cli, cx: &mut App, update: bool) {
    if let Some(Install::Page { url }) = &cli.install {
        cx.open_url(url);
        return;
    }
    let kind = cli.kind.clone();
    if let Some(e) = cx.try_global::<Global_>().map(|g| g.0.clone()) {
        if e.read(cx).installing.contains(&kind) {
            return;
        }
        e.update(cx, |c, _| c.installing.push(kind.clone()));
        // The Agents page does not observe this entity: redraw the windows so "Installing" shows now (1098).
        cx.refresh_windows();
    }
    let api = nova_data::api(cx);
    let task = cx.background_executor().spawn(async move { install_with_api(&cli, api) });
    cx.spawn(async move |cx| {
        let done = task.await;
        cx.update(|cx| {
            if let Some(e) = cx.try_global::<Global_>().map(|g| g.0.clone()) {
                e.update(cx, |c, _| c.installing.retain(|k| *k != kind));
                cx.refresh_windows();
            }
            if update {
                super::developer::finish_update(&kind, &done, cx);
            } else if let Err(e) = done {
                nova_kit::overlays::toast(nova_kit::overlays::Toast::error("The install did not finish").detail(e), cx);
            }
            refresh_one(&kind, cx);
            // The program's models show without a restart (T72).
            super::agent_page::refresh_models(cx);
        });
    })
    .detach();
}

/// The agent program behind a provider tile or row (Anthropic is Claude Code, OpenAI is Codex).
pub fn kind_of(provider: nova_kit::catalog::Provider) -> &'static str {
    use nova_kit::catalog::Provider as P;
    match provider {
        P::Anthropic => "claude",
        P::OpenAI => "codex",
        // Review 12: Antigravity is Google's entry; Gemini CLI is listed nowhere.
        P::Google => "antigravity",
        P::Xai => "grok",
        P::Cursor => "cursor",
        P::Other => "",
        P::OpenCode => "opencode",
        P::Devin => "devin",
        P::Kiro => "kiro",
        P::Fx => "fx",
        P::Antigravity => "antigravity",
        P::Pi => "pi",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test back end waits on a slow CLI: a `--version` that takes 4 s (a loaded machine starting a script) is still
    /// read, where the product's 3 s deadline would show no version and fail the Settings tests at random.
    #[cfg(unix)]
    #[test]
    fn a_test_back_end_waits_for_a_slow_version() {
        use std::os::unix::fs::PermissionsExt;
        nova_data::testing::isolate();
        let dir = std::env::temp_dir().join(format!("nova-slow-cli-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("gemini");
        std::fs::write(&path, "#!/bin/sh\nsleep 4\necho 9.9.9\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        let d = core::detect::DetectedCli { kind: "gemini".into(), name: "Gemini CLI".into(), path };
        let (cli, _) = check(d, Vec::new(), dir.join("config"), None);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(cli.version.as_deref(), Some("9.9.9"));
        assert_eq!(deadline(Duration::from_secs(3)), PATIENT);
    }

    #[test]
    fn a_probes_sign_in_label_reads_as_the_rows_short_one() {
        for (label, want) in [
            ("Claude Max Subscription", "Max plan"),
            ("Claude Pro Subscription", "Pro plan"),
            ("ChatGPT Pro 200 Subscription", "ChatGPT Pro 200 plan"),
            ("Claude API Key", "API key"),
            ("OpenAI API Key", "API key"),
            ("Amazon Bedrock", "Amazon Bedrock"),
        ] {
            assert_eq!(short_label(label), want, "{label}");
        }
    }

    /// Orchestrator, Nov 22: drawing Home under a temp back end ran the person's real CLIs and the npm and GitHub
    /// registry fetches (the composer's model picker read `connected_kinds`, which started the check). Home draws, the
    /// picker's providers are read, and no check starts: only the app's launch starts one.
    #[gpui::test]
    fn drawing_home_starts_no_cli_check(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            nova_kit::theme::init(cx);
            nova_kit::controls::text_area::bind_keys(cx);
            nova_data::install(nova_data::testing::boot_temp("clis-no-check"), cx);
        });
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(nova_shell::Route::Home, nova_shell::Chrome::Mac));
        vcx.run_until_parked();
        assert!(vcx.debug_bounds("home-composer").is_some(), "Home drew its composer");
        let kinds = vcx.update(|_, cx| crate::pages::settings::providers::connected_kinds(cx));
        let e = vcx.update(|_, cx| clis(cx)).expect("the list, unchecked");
        let (checking, checked, runs) = vcx.update(|_, cx| {
            let c = e.read(cx);
            (c.checking, c.checked, c.runs)
        });
        assert!(!checking && !checked && runs == 0, "no CLI check started: checking {checking}, checked {checked}, runs {runs}");
        assert!(kinds.iter().all(|k| !k.is_empty()), "the picker read what is known without asking a CLI");
    }

    fn cli(kind: &str, version: Option<&str>, installed: bool) -> Cli {
        Cli { kind: kind.into(), name: kind.into(), path: installed.then(|| "/x".into()), version: version.map(String::from), sign_in: SignIn::SignedIn, account: None, env: vec![], cwd: None, install: None }
    }

    #[test]
    fn the_provider_line_offers_update_to_latest_only_where_it_is_behind_or_under_the_floor() {
        use nova_data::seq_clis::VersionStatus;
        // Contract change (review 8, Nov 20 2026, fewer grey second lines): behind the latest, above the floor, the pill
        // alone ("Update", whose tooltip is "Update to 2.1.300" and which runs `claude update`); no line under the name.
        // It said "Latest 2.1.300. Update with claude update."
        let l = provider_line(&cli("claude", Some("2.1.200"), true), Some("2.1.300"));
        assert!(l.update && l.floor == VersionStatus::Ok);
        assert_eq!((l.latest.as_deref(), l.hint.as_deref(), l.unsupported_tip()), (Some("2.1.300"), Some("claude update"), None));
        // Under the floor: the alert's tip says so, and only that. Contract change (review 10, Nov 20 2026): a tip on a
        // glyph beside the version, so no full stop; it was the line "Below the supported 2.1.0." in the version's place.
        let l = provider_line(&cli("claude", Some("2.0.3"), true), None);
        assert_eq!(l.unsupported_tip().as_deref(), Some("Below the supported 2.1.0"));
        // Current: no pill, no line. Unknown version, not installed, and a CLI with no update command: none either.
        assert!(!provider_line(&cli("claude", Some("2.1.300"), true), Some("2.1.300")).update);
        assert!(!provider_line(&cli("claude", None, true), Some("2.1.300")).update);
        assert!(!provider_line(&cli("claude", Some("2.0.3"), false), Some("2.1.300")).update);
        // Contract change (review 8, Nov 20 2026): Cursor's update was never offered, its hint keyed by the binary
        // (`cursor-agent`) while the page asks by the registry's id; Devin is the agent with no update command.
        assert!(provider_line(&cli("cursor", Some("1.0.0"), true), Some("9.0.0")).update, "Cursor updates by its id");
        assert!(!provider_line(&cli("devin", Some("1.0.0"), true), Some("9.0.0")).update);
        // Grok has no rollback: nothing here ever names one.
        let l = provider_line(&cli("grok", Some("0.1.0"), true), Some("0.2.0"));
        assert!(l.update && !l.unsupported_tip().unwrap_or_default().to_lowercase().contains("roll"));
    }

    /// Review 8 ("update it" in one click): every agent program Sequence knows, read from the registry, has its own
    /// update command by its id, except the ones that update themselves. A new agent fails here until it says which.
    #[test]
    fn every_known_agent_updates_by_its_id_or_updates_itself() {
        // Devin ships inside its desktop app and Kiro updates itself; Antigravity is Sequence-managed.
        const SELF_UPDATING: [&str; 2] = ["devin", "kiro"];
        let known = known();
        assert!(known.len() >= 8, "control: the registry is read: {}", known.len());
        for c in &known {
            let hint = nova_data::seq_clis::update_hint(&c.kind);
            assert_eq!(hint.is_none(), SELF_UPDATING.contains(&c.kind.as_str()) || c.kind == "antigravity", "{}: {hint:?}", c.kind);
        }
    }

    #[test]
    fn install_prefers_the_platform_installer_then_npm() {
        let none = |_: &str| false;
        let all = |_: &str| true;
        // Windows: the winget id wins over npm (no Node needed); a CLI with no winget id falls
        // to npm; one with neither has no offer.
        let i = install_spec_with("claude", true, false, &all).expect("claude installs on Windows");
        assert_eq!(i.method(), "winget");
        assert!(i.argv().unwrap().iter().any(|a| a == "Anthropic.ClaudeCode"), "{:?}", i.argv());
        let i = install_spec_with("gemini", true, false, &all).expect("gemini has no winget id: npm");
        assert_eq!(i.argv().unwrap().last().map(String::as_str), Some("@google/gemini-cli"));
        assert_eq!(install_spec_with("claude", true, false, &none), None, "no installer on PATH, no offer");
        // Grok has an npm package since the update-command slice (PR 1331: `npm_package("grok")`), so it now falls to
        // npm like gemini does. The contract changed, so this pins the new offer; a CLI with no package still has none.
        let i = install_spec_with("grok", true, false, &all).expect("grok has an npm package: npm");
        assert_eq!(i.method(), "npm");
        assert_eq!(i.argv().unwrap().join(" "), "npm install -g @xai-official/grok");
        assert_eq!(install_spec_with("cursor-agent", true, false, &all), None, "no known package for cursor-agent");
        assert_eq!(install_spec_with("nope", true, false, &all), None, "an unknown CLI has no offer");
        // A Mac goes through Homebrew, Linux through npm.
        let i = install_spec_with("claude", false, true, &all).expect("claude installs on a Mac");
        assert_eq!(i.method(), "Homebrew");
        assert_eq!(i.argv().unwrap().join(" "), "brew install --cask claude-code");
        let i = install_spec_with("codex", false, false, &|p| p == "npm").expect("npm on Linux");
        assert_eq!(i.argv().unwrap().join(" "), "npm install -g @openai/codex");
    }

    #[test]
    fn every_known_cli_names_its_install_page() {
        // 264: a CLI Sequence cannot put on this computer still has the vendor's own path on.
        for (kind, _, _) in core::detect::KNOWN.iter() {
            let page = install_page(kind).unwrap_or_else(|| panic!("{kind} has no install page"));
            assert!(page.starts_with("https://"), "{kind}: {page}");
        }
        assert_eq!(install_page("nope"), None);
    }

    /// Devin signs in with its own `auth login` (it had no login arguments, so Connect ran the bare program).
    #[test]
    fn devin_signs_in_with_auth_login() {
        assert_eq!(login_args("devin"), ["auth", "login"]);
    }

    /// The macOS sign-in script: the account's homes only, every word quoted, the exit code kept, a pause at the end.
    #[test]
    fn the_terminal_sign_in_script_quotes_every_word_and_keeps_the_exit_code() {
        let env = vec![("CLAUDE_CONFIG_DIR".to_string(), "/Users/jo/it's here".to_string())];
        let s = terminal_script(Path::new("/Applications/Devin.app/bin/devin"), &["auth", "login"], &env, None, Path::new("/tmp/x/status"));
        assert!(s.starts_with("#!/bin/sh\n"));
        for v in HOME_VARS {
            assert!(s.contains(&format!("unset {v}\n")), "the person's own {v} is not carried in");
        }
        assert!(s.contains("export CLAUDE_CONFIG_DIR='/Users/jo/it'\\''s here'\n"), "a quote inside a value stays one word: {s}");
        assert!(s.contains("'/Applications/Devin.app/bin/devin' 'auth' 'login'\nstatus=$?\n"), "{s}");
        assert!(s.contains("echo \"$status\" > '/tmp/x/status'"), "{s}");
        assert!(s.find("export").unwrap() > s.rfind("unset").unwrap(), "the account's homes are set after the person's are cleared");
        assert!(s.trim_end().ends_with("read _"), "the window waits for the person");
    }

    /// The script runs as written: the login's own exit code lands in the status file, the account's home is what the
    /// program sees, and the pause takes a return from the window's keyboard (here, stdin).
    #[cfg(unix)]
    #[test]
    fn the_terminal_sign_in_script_runs_and_records_the_logins_exit_code() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("terminal-script-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let prog = dir.join("login");
        std::fs::write(&prog, "#!/bin/sh\necho \"$CODEX_HOME|$1\" > \"$CODEX_HOME/seen\"\nexit 3\n").unwrap();
        std::fs::set_permissions(&prog, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
        let home = dir.join("it's home");
        std::fs::create_dir_all(&home).unwrap();
        let status = dir.join("status");
        let script = terminal_script(&prog, &["log in"], &[("CODEX_HOME".into(), home.to_string_lossy().into_owned())], Some(&dir), &status);
        let mut child = Command::new("/bin/sh").arg("-c").arg(&script).stdin(Stdio::piped()).stdout(Stdio::null()).env("CODEX_HOME", "/elsewhere").spawn().unwrap();
        child.stdin.take().unwrap().write_all(b"\n").unwrap();
        child.wait().unwrap();
        assert_eq!(std::fs::read_to_string(&status).unwrap().trim(), "3", "the login's code, not the pause's");
        assert_eq!(std::fs::read_to_string(home.join("seen")).unwrap().trim(), format!("{}|log in", home.display()), "the account's home and one argument");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A Gemini account made or adopted by the app keeps its login one level down, in `<home>/.gemini`; the person's
    /// own `~/.gemini` holds it directly. Both read as signed in; an empty home does not.
    #[test]
    fn a_gemini_account_home_reads_its_login_inside_dot_gemini() {
        let root = std::env::temp_dir().join(format!("gemini-signed-in-{}", std::process::id()));
        let (account, own) = (root.join("account-7"), root.join("home").join(".gemini"));
        std::fs::create_dir_all(account.join(".gemini")).unwrap();
        std::fs::create_dir_all(&own).unwrap();
        assert!(!gemini_signed_in(&account), "control: no login file yet");
        std::fs::write(account.join(".gemini").join("oauth_creds.json"), "{}").unwrap();
        assert!(gemini_signed_in(&account), "an account home's login sits in its .gemini");
        std::fs::write(own.join("oauth_creds.json"), "{}").unwrap();
        assert!(gemini_signed_in(&own), "the person's own ~/.gemini holds it directly");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// What a probe's answer does to a row: a clean one replaces it (signed in or signed out), a
    /// failed one keeps the last signed-in one, and with none kept the failed one shows as it is.
    #[test]
    fn a_failed_probe_keeps_the_rows_last_signed_in_result() {
        let good = cli("claude", Some("2.1.200"), true);
        // An error and a timeout both read as Unknown (`sign_in_of`): the cached row stands.
        let failed = Cli { sign_in: SignIn::Unknown, ..good.clone() };
        assert_eq!(merge(Some(&good), failed.clone()), good);
        // A clean signed-out answer replaces it, and so does a fresh signed-in one.
        let out = Cli { sign_in: SignIn::SignedOut, ..good.clone() };
        assert_eq!(merge(Some(&good), out.clone()), out);
        let again = cli("claude", Some("2.1.300"), true);
        assert_eq!(merge(Some(&good), again.clone()), again);
        // No cache — or one that was not signed in — shows the failed result as it is.
        assert_eq!(merge(None, failed.clone()), failed);
        let was_out = Cli { sign_in: SignIn::SignedOut, ..good.clone() };
        assert_eq!(merge(Some(&was_out), failed.clone()), failed);
        // And the program itself gone is not a failed probe: "Not installed" still shows.
        let gone = Cli { path: None, sign_in: SignIn::Unknown, ..good.clone() };
        assert_eq!(merge(Some(&good), gone.clone()), gone);
    }

    /// The person-driven provider doctor: launch starts no read and no timer. Fifteen minutes of clock later nothing
    /// has run; only the back end's `providers://status` (a person-asked check finished) brings a read.
    #[gpui::test]
    fn the_page_starts_no_timer_and_reads_on_the_back_ends_word(cx: &mut gpui::TestAppContext) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            nova_data::install(nova_data::testing::boot_fakes("clis-launch"), cx);
            at_launch(cx);
        });
        let e = cx.update(|cx| clis(cx)).expect("the list after launch");
        let settle = |cx: &mut gpui::TestAppContext, runs: usize| {
            for _ in 0..100 {
                cx.run_until_parked();
                if cx.update(|cx| e.read(cx).runs) >= runs && !cx.update(|cx| e.read(cx).checking) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        cx.run_until_parked();
        assert_eq!(
            cx.update(|cx| (e.read(cx).checked, e.read(cx).runs)),
            (false, 0),
            "launch starts no scan"
        );
        // Fifteen minutes, three of the old intervals: a timer of the page's own would have run three times.
        for _ in 0..3 {
            cx.executor().advance_clock(Duration::from_secs(300));
            cx.run_until_parked();
        }
        assert_eq!(
            cx.update(|cx| e.read(cx).runs),
            0,
            "no timer of the page's own"
        );
        let api = cx.update(|cx| nova_data::api(cx)).expect("the back end");
        let row = api.provider_status_check_one("claude");
        assert_eq!(row.provider, "claude");
        settle(cx, 1);
        assert_eq!(
            cx.update(|cx| e.read(cx).runs),
            1,
            "the back end's word reads it"
        );
        let bus = cx.update(|cx| nova_data::bus(cx)).expect("the bus");
        cx.update(|cx| {
            bus.update(cx, |_, cx| {
                cx.emit(nova_data::AppEvent {
                    topic: "settings://changed".into(),
                    payload: nova_data::serde_json::json!({}),
                })
            })
        });
        settle(cx, 2);
        assert_eq!(
            cx.update(|cx| e.read(cx).runs),
            1,
            "control: another topic reads nothing"
        );
    }

    /// The back end's rows become the page's list: a found, installed CLI with its version, sign-in and plan; a row the
    /// computer no longer has, or no row at all, is not installed; and the reading is as old as its newest row.
    #[test]
    fn the_back_ends_rows_become_the_list_as_old_as_the_newest_row() {
        use seq_providers::probe::{Auth, AuthStatus, ProbeResult, Status};
        use seq_providers::status::ProviderStatus;
        let row = |provider: &str, installed: bool, at: i64| ProviderStatus {
            provider: provider.into(),
            name: format!("{provider} cli"),
            checked_at: at,
            result: ProbeResult {
                installed,
                version: Some("2.1.0".into()),
                status: Status::Ready,
                auth: Auth { status: AuthStatus::Authenticated, kind: None, label: Some("Claude Max Subscription".into()), email: None },
                message: None,
                usage_limits: None,
                models: Vec::new(),
            },
        };
        let found = vec![core::detect::DetectedCli { kind: "claude".into(), name: "Claude Code".into(), path: "/bin/claude".into() }];
        let env = |_: &str| (vec![("A".to_string(), "1".to_string())], PathBuf::from("/c"), Some(PathBuf::from("/home")));
        let (list, auths, at) = from_status(&[row("claude", true, 1_000), row("codex", true, 5_000)], &found, &env);
        assert_eq!(list.len(), core::detect::KNOWN.len(), "every CLI the core knows has a row");
        let claude = list.iter().find(|c| c.kind == "claude").unwrap();
        assert_eq!((claude.path.as_deref(), claude.version.as_deref(), claude.sign_in), (Some(Path::new("/bin/claude")), Some("2.1.0"), SignIn::SignedIn));
        assert_eq!((claude.account.as_deref(), claude.cwd.as_deref()), (Some("Max"), Some(Path::new("/home"))));
        assert_eq!(auths, [("claude".to_string(), "Max plan".to_string())]);
        let codex = list.iter().find(|c| c.kind == "codex").unwrap();
        assert!(!codex.installed(), "a row this computer's detection no longer finds is not installed");
        assert_eq!(at, Some(5_000), "the reading is as old as its newest row");
        let (list, _, at) = from_status(&[row("claude", false, 1_000)], &found, &env);
        assert!(!list.iter().find(|c| c.kind == "claude").unwrap().installed(), "a row that says not installed");
        assert_eq!(from_status(&[], &found, &env).2, None, "no rows, no reading");
        let _ = at;
    }

    /// Settings > Models draws every known agent program before the first check, and each one asked the PATH's folders
    /// whether Homebrew and npm are there, on every frame: 112 PATH walks a frame, each a `stat` per folder, file
    /// system work the test text system's free frames never showed. The installers are looked up once per PATH.
    #[gpui::test]
    fn providers_frames_do_not_walk_the_path(cx: &mut gpui::TestAppContext) {
        forget_installers();
        cx.update(nova_kit::theme::init);
        let route = nova_shell::Route::SettingsPage("providers".into());
        let (_nova, vcx) = cx.add_window_view(|_, _| crate::Nova::new(route, nova_shell::Chrome::Mac));
        vcx.simulate_resize(gpui::size(gpui::px(1404.), gpui::px(864.)));
        vcx.run_until_parked();
        let walks = || PATH_WALKS.with(|n| n.get());
        let before = walks();
        for _ in 0..5 {
            vcx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx)
            });
        }
        let per_five = walks() - before;
        assert_eq!(per_five, 0, "five frames of Settings > Models walked the PATH {per_five} times");
    }
}
