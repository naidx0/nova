//! The provider status probe's common rules, after T3 Code's `snapshotProbe.ts`
//! (`packages/provider-core/src/server/snapshotProbe.ts`, MIT, T3 Tools Inc.): how a background check runs a provider
//! CLI and what it reports. The per-provider probes (Claude, Codex, ACP) run on this.
//!
//! - A check gives up after [`DEFAULT_TIMEOUT`] (4 s), or [`AUTH_TIMEOUT`] (10 s) for a sign-in check.
//! - A check that runs over is sent SIGTERM, then killed [`FORCE_KILL_AFTER`] (1 s) later if it is still there, so a
//!   CLI that ignores SIGTERM cannot hold the caller open. It runs in its own process group, so its children go too.
//! - stdout and stderr are each capped at [`MAX_OUTPUT`] (8 MiB): past that the check fails rather than buffering a
//!   runaway wrapper.
//! - `MISE_OFFLINE=1`: a mise shim for a missing tool would otherwise download it on every refresh and leave a partial
//!   download behind when the check times out.
//! - A version is read only from a `--version` that exited 0: a failed run's output can be a wrapper's (mise's).

use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::io::AsyncReadExt;

#[cfg(unix)]
use process_wrap::tokio::ProcessGroup;
use process_wrap::tokio::{CommandWrap, KillOnDrop};
#[cfg(windows)]
use process_wrap::tokio::{CreationFlags, JobObject};
#[cfg(windows)]
use windows::Win32::System::Threading::PROCESS_CREATION_FLAGS;

/// No console window for a check on Windows (as `proc.rs` asks for its drivers).
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// How long an ordinary check (`--version`, a model list) may run.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(4);
/// How long a sign-in check may run: it may ask a server.
pub const AUTH_TIMEOUT: Duration = Duration::from_secs(10);
/// How long an ACP probe may run: bundled CLIs like Antigravity unpack on first start.
pub const ACP_AUTH_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a check that was sent SIGTERM has before it is killed.
pub const FORCE_KILL_AFTER: Duration = Duration::from_secs(1);
/// The most a check may write to stdout, and to stderr.
pub const MAX_OUTPUT: usize = 8 * 1024 * 1024;

/// What a finished check wrote and how it exited (`None` when a signal ended it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandResult {
    pub stdout: String,
    pub stderr: String,
    pub code: Option<i32>,
}

/// Why a check gave no [`CommandResult`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProbeError {
    #[error("{0} was not found")]
    NotFound(String),
    #[error("the status check ran past {0:?}")]
    Timeout(Duration),
    #[error("the status check produced too much {stream} (limit {max} bytes); check the program or its wrapper in a terminal")]
    OutputLimit { stream: &'static str, max: usize },
    #[error("{0}")]
    Io(String),
}

/// Run `program args` as a background check: `MISE_OFFLINE=1` on top of `env`, no stdin, both outputs read to their
/// end (each capped at [`MAX_OUTPUT`]), and the whole run bounded by `timeout` (SIGTERM, then a kill after
/// [`FORCE_KILL_AFTER`]).
pub async fn run<S: AsRef<OsStr>>(
    program: impl AsRef<OsStr>,
    args: &[S],
    env: &[(&str, &str)],
    timeout: Duration,
) -> Result<CommandResult, ProbeError> {
    let program = program.as_ref();
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(args)
        .envs(env.iter().copied())
        .env("MISE_OFFLINE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    sequence_core::process::hide_console_tokio(&mut cmd);
    let mut wrap = CommandWrap::from(cmd);
    #[cfg(unix)]
    wrap.wrap(ProcessGroup::leader());
    #[cfg(windows)]
    {
        wrap.wrap(CreationFlags(PROCESS_CREATION_FLAGS(CREATE_NO_WINDOW)));
        wrap.wrap(JobObject);
    }
    wrap.wrap(KillOnDrop);
    let mut child = wrap.spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => {
            ProbeError::NotFound(program.to_string_lossy().into_owned())
        }
        _ => ProbeError::Io(e.to_string()),
    })?;
    let out = child.stdout().take().map(|s| tokio::spawn(drain(s)));
    let err = child.stderr().take().map(|s| tokio::spawn(drain(s)));
    let finished = tokio::time::timeout(timeout, async {
        let status = child.wait().await;
        let out = match out {
            Some(t) => t.await.unwrap_or_default(),
            None => Default::default(),
        };
        let err = match err {
            Some(t) => t.await.unwrap_or_default(),
            None => Default::default(),
        };
        (status, out, err)
    })
    .await;
    let (status, (stdout, out_over), (stderr, err_over)) = match finished {
        Ok(done) => done,
        Err(_) => {
            stop(&mut *child).await;
            return Err(ProbeError::Timeout(timeout));
        }
    };
    let status = status.map_err(|e| ProbeError::Io(e.to_string()))?;
    if out_over || err_over {
        return Err(ProbeError::OutputLimit {
            stream: if out_over { "stdout" } else { "stderr" },
            max: MAX_OUTPUT,
        });
    }
    Ok(CommandResult {
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
        code: status.code(),
    })
}

/// Read `r` to its end, keeping at most [`MAX_OUTPUT`] bytes and saying whether there was more. It keeps reading past
/// the cap so the program never blocks on a full pipe.
async fn drain(mut r: impl tokio::io::AsyncRead + Unpin) -> (Vec<u8>, bool) {
    let (mut kept, mut over, mut chunk) = (Vec::new(), false, vec![0u8; 64 * 1024]);
    while let Ok(n @ 1..) = r.read(&mut chunk).await {
        let room = MAX_OUTPUT.saturating_sub(kept.len());
        kept.extend_from_slice(&chunk[..n.min(room)]);
        over |= n > room;
    }
    (kept, over)
}

/// End a check that ran over: SIGTERM to its group, then a kill if it is still there [`FORCE_KILL_AFTER`] later.
async fn stop(child: &mut dyn process_wrap::tokio::ChildWrapper) {
    #[cfg(unix)]
    {
        const SIGTERM: i32 = 15;
        if child.signal(SIGTERM).is_ok()
            && tokio::time::timeout(FORCE_KILL_AFTER, child.wait())
                .await
                .is_ok()
        {
            return;
        }
    }
    let _ = child.start_kill();
    let _ = child.wait().await;
}

/// The first `x.y.z` in `output`, a leading `v` allowed (T3's `parseGenericCliVersion`, `\bv?(\d+\.\d+\.\d+)\b`).
pub fn parse_version(output: &str) -> Option<String> {
    let b = output.as_bytes();
    let word = |i: usize| {
        b.get(i)
            .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
    };
    let digits = |mut i: usize| {
        let s = i;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        (i > s).then_some(i)
    };
    for start in 0..b.len() {
        if !b[start].is_ascii_digit() {
            continue;
        }
        // A word boundary before the digits, or before a `v` just ahead of them.
        let bounded = start == 0
            || !word(start - 1)
            || (b[start - 1] == b'v' && (start == 1 || !word(start - 2)));
        if !bounded {
            continue;
        }
        let Some(a) = digits(start) else { continue };
        if b.get(a) != Some(&b'.') {
            continue;
        }
        let Some(m) = digits(a + 1) else { continue };
        if b.get(m) != Some(&b'.') {
            continue;
        }
        let Some(p) = digits(m + 1) else { continue };
        if !word(p) {
            return Some(output[start..p].to_string());
        }
    }
    None
}

/// The version a `--version` run reports: only from one that exited 0 (T3's `parseCliVersionResult`).
pub fn version_of(r: &CommandResult) -> Option<String> {
    (r.code == Some(0))
        .then(|| parse_version(&format!("{}\n{}", r.stdout, r.stderr)))
        .flatten()
}

/// A provider's state after a check (T3's `ServerProviderState` less `disabled`, which the person sets, not a probe).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Ready,
    Warning,
    Error,
}

/// Whether the CLI is signed in (T3's `ServerProviderAuthStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum AuthStatus {
    Authenticated,
    Unauthenticated,
    #[default]
    Unknown,
}

/// How the CLI is signed in (T3's `ServerProviderAuth`, the fields a row shows).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
pub struct Auth {
    pub status: AuthStatus,
    /// The kind of sign-in: `chatgpt`, `apiKey`, a subscription, a cloud.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// What a row says: "Max plan", "API key", "Amazon Bedrock".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
}

/// One provider check's result (T3's `ProviderProbeResult`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    pub installed: bool,
    pub version: Option<String>,
    pub status: Status,
    pub auth: Auth,
    /// What the row says when the status is not ready: the fix ("Run `claude auth login`") or why the check failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The plan's usage windows. This runner never fills them: they are lane 78f6c515's (`account/rateLimits/read`
    /// and the like) and plug in here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage_limits: Option<serde_json::Value>,
    /// The models the CLI offers, read in the same check (Claude's `initialize`, Codex's `model/list`, an ACP agent's
    /// test `session/new`); empty when the check could not ask.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<sequence_core::providers::Model>,
}

impl ProbeResult {
    /// A CLI that is not on this computer.
    pub fn not_installed(name: &str) -> Self {
        Self {
            installed: false,
            version: None,
            status: Status::Error,
            auth: Auth::default(),
            message: Some(format!("{name} is not installed on this computer")),
            usage_limits: None,
            models: Vec::new(),
        }
    }

    /// A CLI whose check failed: installed (with its version, if `--version` worked), its sign-in unknown.
    pub fn failed(version: Option<String>, e: &ProbeError) -> Self {
        Self {
            installed: true,
            version,
            status: Status::Warning,
            auth: Auth::default(),
            message: Some(e.to_string()),
            usage_limits: None,
            models: Vec::new(),
        }
    }
}

/// `program --version` as a check: whether it is installed, and its version when that run exited 0.
pub async fn installed_version(program: impl AsRef<OsStr>) -> Result<Option<String>, ProbeError> {
    run(program, &["--version"], &[], DEFAULT_TIMEOUT)
        .await
        .map(|r| version_of(&r))
}

// ---- Claude Code (T3's `ClaudeProvider.ts`: the capabilities probe and `claudeAuthStatus`) ----

/// What a signed-out Claude row says: T3's words, with the fix.
pub const CLAUDE_SIGNED_OUT: &str =
    "Claude Code is not authenticated. Run `claude auth login` and try again.";

/// The account fields Claude Code's `initialize` reports.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClaudeAccount {
    pub email: Option<String>,
    pub subscription_type: Option<String>,
    pub token_source: Option<String>,
    pub api_key_source: Option<String>,
    pub api_provider: Option<String>,
}

impl ClaudeAccount {
    /// The fields from an `initialize` response's `account` (absent or empty strings read as none).
    pub fn from_init(init: &serde_json::Value) -> Self {
        let f = |k: &str| {
            init["account"][k]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
        };
        Self {
            email: f("email"),
            subscription_type: f("subscriptionType"),
            token_source: f("tokenSource"),
            api_key_source: f("apiKeySource"),
            api_provider: f("apiProvider"),
        }
    }

    fn has_api_key(&self) -> bool {
        self.api_key_source.as_deref().is_some_and(|s| s != "none")
    }

    /// T3's `claudeAuthStatus`: finishing initialize only proves Claude started. A cloud provider is signed in; only
    /// `tokenSource: "none"` disproves a sign-in, and even then an API key, an email or a plan proves one.
    pub fn status(&self) -> AuthStatus {
        if self
            .api_provider
            .as_deref()
            .is_some_and(|p| p != "firstParty")
        {
            return AuthStatus::Authenticated;
        }
        if self.token_source.as_deref() != Some("none")
            || self.has_api_key()
            || self.email.is_some()
            || self.subscription_type.is_some()
        {
            return AuthStatus::Authenticated;
        }
        AuthStatus::Unauthenticated
    }

    /// The kind of sign-in and what a row calls it (T3's `apiProviderAuthMetadata` then `claudeAuthMetadata`; Vertex
    /// is ours, beside T3's Bedrock).
    pub fn kind_and_label(&self) -> Option<(String, String)> {
        match self.api_provider.as_deref() {
            Some("bedrock") => return Some(("bedrock".into(), "Amazon Bedrock".into())),
            Some("vertex") => return Some(("vertex".into(), "Google Vertex AI".into())),
            _ => {}
        }
        let method = self
            .token_source
            .as_deref()
            .map(|m| m.to_lowercase().replace([' ', '_', '-'], ""));
        if matches!(
            method.as_deref(),
            Some("apikey" | "anthropicapikey" | "anthropicauthtoken")
        ) || self.has_api_key()
        {
            return Some(("apiKey".into(), "Claude API Key".into()));
        }
        self.subscription_type
            .as_ref()
            .map(|t| (t.clone(), claude_plan_label(t)))
    }
}

/// T3's `formatClaudeSubscriptionAuthLabel`: "Claude Max Subscription" for `max`, `claude_max_subscription` and the like.
pub fn claude_plan_label(subscription_type: &str) -> String {
    let words = |s: &str| {
        s.split([' ', '_', '-'])
            .filter(|w| !w.is_empty())
            .map(|w| w[..1].to_uppercase() + &w[1..].to_lowercase())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let squash = |s: &str| s.to_lowercase().replace([' ', '_', '-'], "");
    let plan = match squash(subscription_type).as_str() {
        "claudemaxsubscription" | "claudemax5xsubscription" | "max" | "maxplan" | "max5" => {
            "Max".to_string()
        }
        "claudemax20xsubscription" | "max20" => "Ultra".to_string(),
        "claudeenterprisesubscription" | "enterprise" => "Enterprise".to_string(),
        "claudeteamsubscription" | "team" => "Team".to_string(),
        "claudeprosubscription" | "pro" => "Pro".to_string(),
        "claudefreesubscription" | "free" => "Free".to_string(),
        _ => words(subscription_type),
    };
    let n = squash(&plan);
    match (n.starts_with("claude"), n.ends_with("subscription")) {
        (true, true) => plan,
        (true, false) => format!("{plan} Subscription"),
        (false, true) => format!("Claude {plan}"),
        (false, false) => format!("Claude {plan} Subscription"),
    }
}

/// The probe result for a Claude Code whose `initialize` answered with `init` (T3's assembly in `checkClaudeProvider`).
pub fn claude_result(version: Option<String>, init: &serde_json::Value) -> ProbeResult {
    let a = ClaudeAccount::from_init(init);
    if a.status() == AuthStatus::Unauthenticated {
        return ProbeResult {
            installed: true,
            version,
            status: Status::Error,
            auth: Auth {
                status: AuthStatus::Unauthenticated,
                ..Auth::default()
            },
            message: Some(CLAUDE_SIGNED_OUT.into()),
            usage_limits: None,
            models: Vec::new(),
        };
    }
    let (kind, label) = a.kind_and_label().unzip();
    ProbeResult {
        installed: true,
        version,
        status: Status::Ready,
        auth: Auth {
            status: AuthStatus::Authenticated,
            kind,
            label,
            email: a.email,
        },
        message: None,
        usage_limits: None,
        models: crate::models::parse_claude_models(&init["models"]),
    }
}

/// Probe Claude Code at `program` for `account`: its `--version`, then its `initialize` account within
/// [`AUTH_TIMEOUT`]. A Claude that is not there is not installed; one whose initialize fails is a warning with its
/// sign-in unknown.
pub async fn claude(
    program: &std::path::Path,
    account: &crate::AccountEnv,
    cwd: &std::path::Path,
) -> ProbeResult {
    claude_within(program, account, cwd, AUTH_TIMEOUT).await
}

/// [`claude`] with the account check bounded by `timeout` (a test's shorter one).
pub async fn claude_within(
    program: &std::path::Path,
    account: &crate::AccountEnv,
    cwd: &std::path::Path,
    timeout: Duration,
) -> ProbeResult {
    let version = match installed_version(program).await {
        Ok(v) => v,
        Err(ProbeError::NotFound(_)) => return ProbeResult::not_installed("Claude Code"),
        Err(_) => None,
    };
    match tokio::time::timeout(
        timeout,
        crate::models::claude_initialize(program, account, cwd),
    )
    .await
    {
        Ok(Ok(init)) => claude_result(version, &init),
        Ok(Err(_)) => ProbeResult {
            message: Some("Claude Code failed while checking account status.".into()),
            ..ProbeResult::failed(version, &ProbeError::Io(String::new()))
        },
        Err(_) => ProbeResult {
            message: Some(format!(
                "Timed out after {}s while checking Claude account status.",
                timeout.as_secs_f32()
            )),
            ..ProbeResult::failed(version, &ProbeError::Timeout(timeout))
        },
    }
}

// ---- Codex (T3's `CodexProvider.ts`: `account/read` over `codex app-server`, `accountProbeStatus`) ----

/// What a signed-out Codex row says: T3's words, with the fix (and the account's `CODEX_HOME` when it has its own).
pub fn codex_signed_out(codex_home: Option<&str>) -> String {
    match codex_home {
        Some(h) => format!(
            "Codex CLI is not authenticated. Run `codex login` with CODEX_HOME set to \"{h}\" and try again."
        ),
        None => "Codex CLI is not authenticated. Run `codex login` and try again.".into(),
    }
}

/// T3's `codexPlanLabel`: what a ChatGPT plan is called on a row.
pub fn codex_plan_label(plan: &str) -> &'static str {
    match plan {
        "free" => "ChatGPT Free Subscription",
        "go" => "ChatGPT Go Subscription",
        "plus" => "ChatGPT Plus Subscription",
        "pro" => "ChatGPT Pro 200 Subscription",
        "prolite" => "ChatGPT Pro 100 Subscription",
        "promax" => "ChatGPT Pro 500 Subscription",
        "self_serve_business_prolite" => "ChatGPT Business Premium Subscription",
        "team" | "self_serve_business_usage_based" | "business" => "ChatGPT Business Subscription",
        "ent26" | "enterprise_cbp_automation" | "enterprise_cbp_usage_based" | "enterprise" => {
            "ChatGPT Enterprise Subscription"
        }
        "edu" | "edu_plus" | "edu_pro" => "ChatGPT Edu Subscription",
        _ => "ChatGPT Subscription",
    }
}

/// The probe result for a Codex whose `account/read` answered `read` (T3's `accountProbeStatus` with
/// `codexAccountAuthLabel`): an account is signed in; no account where OpenAI sign-in is required is signed out;
/// otherwise (a custom provider) it is ready with the sign-in unknown.
pub fn codex_result(
    version: Option<String>,
    read: &serde_json::Value,
    codex_home: Option<&str>,
) -> ProbeResult {
    let a = &read["account"];
    let s = |k: &str| {
        a[k].as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
    };
    if a.is_object() {
        let kind = s("type");
        let label = match kind.as_deref() {
            Some("apiKey") => Some("OpenAI API Key".to_string()),
            Some("amazonBedrock") => Some("Amazon Bedrock".to_string()),
            Some("chatgpt") => {
                Some(codex_plan_label(s("planType").as_deref().unwrap_or("")).to_string())
            }
            _ => None,
        };
        return ProbeResult {
            installed: true,
            version,
            status: Status::Ready,
            auth: Auth {
                status: AuthStatus::Authenticated,
                kind,
                label,
                email: s("email"),
            },
            message: None,
            usage_limits: None,
            models: Vec::new(),
        };
    }
    if read["requiresOpenaiAuth"] == true {
        return ProbeResult {
            installed: true,
            version,
            status: Status::Error,
            auth: Auth {
                status: AuthStatus::Unauthenticated,
                ..Auth::default()
            },
            message: Some(codex_signed_out(codex_home)),
            usage_limits: None,
            models: Vec::new(),
        };
    }
    ProbeResult {
        installed: true,
        version,
        status: Status::Ready,
        auth: Auth::default(),
        message: None,
        usage_limits: None,
        models: Vec::new(),
    }
}

/// Probe Codex at `program` for `account`: its `--version`, then its `account/read` within [`AUTH_TIMEOUT`].
pub async fn codex(
    program: &std::path::Path,
    account: &crate::AccountEnv,
    cwd: &std::path::Path,
) -> ProbeResult {
    codex_within(program, account, cwd, AUTH_TIMEOUT).await
}

/// [`codex`] with the account check bounded by `timeout` (a test's shorter one).
pub async fn codex_within(
    program: &std::path::Path,
    account: &crate::AccountEnv,
    cwd: &std::path::Path,
    timeout: Duration,
) -> ProbeResult {
    let version = match installed_version(program).await {
        Ok(v) => v,
        Err(ProbeError::NotFound(_)) => return ProbeResult::not_installed("Codex CLI"),
        Err(_) => None,
    };
    let home = account
        .env
        .iter()
        .find(|(k, _)| k == "CODEX_HOME")
        .map(|(_, v)| v.clone());
    match tokio::time::timeout(timeout, crate::models::codex_account(program, account, cwd)).await {
        Ok(Ok((read, models))) => ProbeResult {
            models,
            ..codex_result(version, &read, home.as_deref())
        },
        Ok(Err(_)) => ProbeResult {
            message: Some("Codex CLI failed while checking account status.".into()),
            ..ProbeResult::failed(version, &ProbeError::Io(String::new()))
        },
        Err(_) => ProbeResult {
            message: Some(format!(
                "Timed out after {}s while checking Codex account status.",
                timeout.as_secs_f32()
            )),
            ..ProbeResult::failed(version, &ProbeError::Timeout(timeout))
        },
    }
}

// ---- Pi (`pi --mode rpc`, after T3 Code's provider-pi status probe, MIT, T3 Tools Inc.) ----

/// What a signed-out Pi row says. Pi's sign-in is interactive, so the fix is its own terminal UI.
pub const PI_SIGNED_OUT: &str =
    "Pi has no usable models. Run `pi` in a terminal and use /login, or configure an API key in its agent home.";

/// Probe Pi: `--version`, then a short-lived offline RPC process. Pi lists only models of providers it holds
/// credentials for, so a model beyond the synthetic `default` entry proves a sign-in without opening Pi auth storage.
pub async fn pi(
    program: &std::path::Path,
    account: &crate::AccountEnv,
    cwd: &std::path::Path,
) -> ProbeResult {
    let version = match installed_version(program).await {
        Ok(v) => v,
        Err(ProbeError::NotFound(_)) => return ProbeResult::not_installed("Pi"),
        Err(_) => None,
    };
    match crate::models::discover_pi(program, account, cwd).await {
        Ok(models) => {
            let authenticated = models.len() > 1;
            ProbeResult {
                installed: true,
                version,
                status: if authenticated { Status::Ready } else { Status::Warning },
                auth: Auth {
                    status: if authenticated {
                        AuthStatus::Authenticated
                    } else {
                        AuthStatus::Unauthenticated
                    },
                    kind: Some("pi".into()),
                    ..Auth::default()
                },
                message: (!authenticated).then(|| PI_SIGNED_OUT.into()),
                usage_limits: None,
                models,
            }
        }
        Err(crate::Error::Spawn(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            ProbeResult::not_installed("Pi")
        }
        Err(_) => ProbeResult {
            installed: true,
            version,
            status: Status::Ready,
            auth: Auth::default(),
            message: Some(
                "Pi is available, but its models could not be checked. The session will retry startup."
                    .into(),
            ),
            usage_limits: None,
            models: Vec::new(),
        },
    }
}

// ---- ACP agents (T3's `provider-acp-registry` probe: `initialize`, then a test `session/new`, then stop) ----

/// What a row says when an ACP agent's test session asked for a sign-in (T3's `acpRegistryProbeFailure`).
pub const ACP_SIGNED_OUT: &str = "The ACP agent could not complete authentication.";
/// What a row says when an ACP agent could not open a test session for another reason.
pub const ACP_NO_SESSION: &str = "The ACP agent could not create a test session.";

/// Whether a failed `session/new` was a sign-in failure: JSON-RPC code -32000, Antigravity's
/// "No browser is available here" (-32603, T3's `isAntigravitySignInRequiredError`), or an error
/// that talks about signing in (T3's `authenticationFailed`).
fn acp_auth_failed(error: &str) -> bool {
    let v: serde_json::Value = serde_json::from_str(error).unwrap_or_default();
    if v["code"].as_i64() == Some(-32000) {
        return true;
    }
    let text = v["message"].as_str().unwrap_or(error).to_lowercase();
    if text.contains("no browser is available") {
        return true;
    }
    let words: Vec<&str> = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    words.iter().enumerate().any(|(i, w)| {
        matches!(
            *w,
            "authenticate"
                | "authenticated"
                | "authenticates"
                | "authenticating"
                | "authentication"
                | "credential"
                | "credentials"
                | "login"
                | "unauthorized"
        ) || (matches!(*w, "log" | "sign") && words.get(i + 1) == Some(&"in"))
            || (*w == "signed" && words.get(i + 1) == Some(&"out"))
    })
}

/// The probe result for an ACP agent that answered `initialize` with `init` and `session/new` with `session` (T3's
/// `acpRegistryProbeResult` and `acpRegistryProbeFailure`). A session that opened proves the agent works, and signed in
/// when it lists sign-in methods; a session refused for a sign-in is signed out.
pub fn acp_result(
    init: &serde_json::Value,
    session: &Result<serde_json::Value, String>,
) -> ProbeResult {
    let version = init["agentInfo"]["version"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let lists_sign_in = init["authMethods"]
        .as_array()
        .is_some_and(|m| !m.is_empty());
    let (status, auth, message) = match session {
        Ok(_) if lists_sign_in => (Status::Ready, AuthStatus::Authenticated, None),
        Ok(_) => (Status::Ready, AuthStatus::Unknown, None),
        Err(e) if acp_auth_failed(e) => (
            Status::Error,
            AuthStatus::Unauthenticated,
            Some(ACP_SIGNED_OUT),
        ),
        Err(_) => (Status::Error, AuthStatus::Unknown, Some(ACP_NO_SESSION)),
    };
    ProbeResult {
        installed: true,
        version,
        status,
        auth: Auth {
            status: auth,
            ..Auth::default()
        },
        message: message.map(String::from),
        usage_limits: None,
        models: session
            .as_ref()
            .map(crate::models::parse_acp_session)
            .unwrap_or_default(),
    }
}

/// Probe the ACP agent `program args` for `account` within [`ACP_AUTH_TIMEOUT`]. Its version is the one it gives at
/// `initialize`: an agent run through a launcher (`npx`) has no `--version` of its own.
pub async fn acp(
    name: &str,
    program: &std::path::Path,
    args: &[String],
    account: &crate::AccountEnv,
    cwd: &std::path::Path,
) -> ProbeResult {
    acp_within(name, program, args, account, cwd, ACP_AUTH_TIMEOUT).await
}

/// [`acp`] bounded by `timeout` (a test's shorter one).
pub async fn acp_within(
    name: &str,
    program: &std::path::Path,
    args: &[String],
    account: &crate::AccountEnv,
    cwd: &std::path::Path,
    timeout: Duration,
) -> ProbeResult {
    match tokio::time::timeout(
        timeout,
        crate::models::acp_probe(program, args, account, cwd),
    )
    .await
    {
        Ok(Ok((init, session))) => acp_result(&init, &session),
        Ok(Err(crate::Error::Spawn(e))) if e.kind() == std::io::ErrorKind::NotFound => {
            ProbeResult::not_installed(name)
        }
        Ok(Err(_)) => ProbeResult {
            status: Status::Error,
            message: Some(ACP_NO_SESSION.into()),
            ..ProbeResult::failed(None, &ProbeError::Io(String::new()))
        },
        Err(_) => ProbeResult {
            message: Some(format!(
                "Timed out after {}s while checking {name}.",
                timeout.as_secs_f32()
            )),
            ..ProbeResult::failed(None, &ProbeError::Timeout(timeout))
        },
    }
}

// ---- Any provider: the probe its CLI answers ----

/// Checks the CLI of provider `kind` at `program` with the probe it answers: Claude Code's `initialize`, Codex's
/// `account/read`, an ACP agent's handshake (`acp_args` is its launch arguments, `None` for a CLI that is not one), or for
/// any other CLI its `--version` alone, which proves it installed and says nothing of its sign-in.
pub async fn check(
    kind: &str,
    name: &str,
    program: &std::path::Path,
    acp_args: Option<&[String]>,
    account: &crate::AccountEnv,
    cwd: &std::path::Path,
) -> ProbeResult {
    check_within(
        kind,
        name,
        program,
        acp_args,
        account,
        cwd,
        ACP_AUTH_TIMEOUT,
    )
    .await
}

/// [`check`] with the ACP handshake bounded by `acp_timeout` (a test's shorter one); every other probe keeps its own bound.
pub async fn check_within(
    kind: &str,
    name: &str,
    program: &std::path::Path,
    acp_args: Option<&[String]>,
    account: &crate::AccountEnv,
    cwd: &std::path::Path,
    acp_timeout: Duration,
) -> ProbeResult {
    match (kind, acp_args) {
        ("claude", _) => claude(program, account, cwd).await,
        ("codex", _) => codex(program, account, cwd).await,
        ("pi", _) => pi(program, account, cwd).await,
        (_, Some(args)) => acp_within(name, program, args, account, cwd, acp_timeout).await,
        _ => match installed_version(program).await {
            Ok(version) => ProbeResult {
                installed: true,
                status: if version.is_some() {
                    Status::Ready
                } else {
                    Status::Warning
                },
                message: version
                    .is_none()
                    .then(|| format!("{name} did not answer --version.")),
                version,
                auth: Auth::default(),
                usage_limits: None,
                models: Vec::new(),
            },
            Err(ProbeError::NotFound(_)) => ProbeResult::not_installed(name),
            Err(e) => ProbeResult::failed(None, &e),
        },
    }
}

// ---- Machine capabilities (mesh presence; CK4 publishes these) ---------------------------------

/// How long [`cached_machine_capabilities`] reuses a snapshot.
const CAPABILITIES_TTL: Duration = Duration::from_secs(30);

/// What this computer can run for mesh routing. Prefer assembling via [`MachineCapabilities::from_parts`]
/// in tests (no real CLIs). The shell's detect pass feeds `installed_providers` / `acp_agents`;
/// `seq_clis::machine_capabilities` is the detect-backed entry point.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineCapabilities {
    pub installed_providers: Vec<String>,
    pub acp_agents: Vec<String>,
    pub known_repos: Vec<String>,
    pub os: String,
    pub arch: String,
    pub ram_free_mb: u64,
}

impl MachineCapabilities {
    /// Build from already-known lists. Does not touch PATH; uses the supplied free-RAM value.
    pub fn from_parts(
        installed_providers: impl IntoIterator<Item = impl Into<String>>,
        acp_agents: impl IntoIterator<Item = impl Into<String>>,
        known_repos: impl IntoIterator<Item = impl Into<String>>,
        ram_free_mb: u64,
    ) -> Self {
        Self {
            installed_providers: installed_providers.into_iter().map(Into::into).collect(),
            acp_agents: acp_agents.into_iter().map(Into::into).collect(),
            known_repos: known_repos.into_iter().map(Into::into).collect(),
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            ram_free_mb,
        }
    }
}

/// Free physical RAM in mebibytes (0 when the OS probe is unavailable).
pub fn ram_free_mb() -> u64 {
    ram_free_bytes().map(|b| b / (1024 * 1024)).unwrap_or(0)
}

#[cfg(windows)]
fn ram_free_bytes() -> Option<u64> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: `status` is a live MEMORYSTATUSEX whose dwLength is its own size, as the call requires.
    unsafe { GlobalMemoryStatusEx(&mut status) }
        .ok()
        .map(|()| status.ullAvailPhys)
}

#[cfg(target_os = "linux")]
fn ram_free_bytes() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("MemAvailable:") else {
            continue;
        };
        let kb: u64 = rest
            .trim()
            .strip_suffix("kB")
            .unwrap_or(rest)
            .trim()
            .parse()
            .ok()?;
        return Some(kb.saturating_mul(1024));
    }
    None
}

#[cfg(all(unix, not(target_os = "linux")))]
fn ram_free_bytes() -> Option<u64> {
    // SAFETY: sysconf only reads system configuration.
    let (free, size) = unsafe {
        (
            libc::sysconf(libc::_SC_AVPHYS_PAGES),
            libc::sysconf(libc::_SC_PAGESIZE),
        )
    };
    (free > 0 && size > 0).then(|| free as u64 * size as u64)
}

#[cfg(not(any(unix, windows)))]
fn ram_free_bytes() -> Option<u64> {
    None
}

struct CapabilitiesCache {
    at: Instant,
    repos: Vec<String>,
    value: MachineCapabilities,
}

static CAPABILITIES_CACHE: Mutex<Option<CapabilitiesCache>> = Mutex::new(None);

/// Cached capabilities from caller-supplied install lists (shell / `seq_clis` detect). Tests use
/// [`MachineCapabilities::from_parts`] directly.
pub fn cached_machine_capabilities(
    installed_providers: impl IntoIterator<Item = impl Into<String>>,
    acp_agents: impl IntoIterator<Item = impl Into<String>>,
    known_repos: impl IntoIterator<Item = impl Into<String>>,
) -> MachineCapabilities {
    let repos: Vec<String> = known_repos.into_iter().map(Into::into).collect();
    let installed: Vec<String> = installed_providers.into_iter().map(Into::into).collect();
    let acp: Vec<String> = acp_agents.into_iter().map(Into::into).collect();
    {
        let guard = CAPABILITIES_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(c) = guard.as_ref() {
            if c.at.elapsed() < CAPABILITIES_TTL
                && c.repos == repos
                && c.value.installed_providers == installed
                && c.value.acp_agents == acp
            {
                return c.value.clone();
            }
        }
    }
    let value =
        MachineCapabilities::from_parts(installed, acp, repos.iter().cloned(), ram_free_mb());
    let mut guard = CAPABILITIES_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(CapabilitiesCache {
        at: Instant::now(),
        repos,
        value: value.clone(),
    });
    value
}

/// Drop the capabilities cache (tests).
pub fn clear_capabilities_cache() {
    *CAPABILITIES_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

#[cfg(test)]
mod capabilities_tests {
    use super::*;

    #[test]
    fn machine_capabilities_serde_and_from_parts_need_no_real_cli() {
        let caps = MachineCapabilities::from_parts(["claude"], ["opencode"], ["/r"], 512);
        assert_eq!(caps.ram_free_mb, 512);
        assert_eq!(caps.os, std::env::consts::OS);
        let json = serde_json::to_value(&caps).unwrap();
        assert_eq!(json["installed_providers"][0], "claude");
        assert_eq!(json["ram_free_mb"], 512);
        let back: MachineCapabilities = serde_json::from_value(json).unwrap();
        assert_eq!(back, caps);
    }

    #[test]
    fn ram_free_mb_is_finite() {
        let _ = ram_free_mb();
    }
}
