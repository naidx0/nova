//! Multiple accounts per provider. Each account owns an isolated config dir that the vendor CLI
//! uses for its own login (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `GEMINI_CLI_HOME`, `GROK_HOME`, or an isolated
//! `HOME`). Switching only changes the env of the next spawn; nothing ever rewrites the CLI's files.
//!
//! Rules enforced here:
//! - A thread is pinned to one account. Changing it is an explicit, user-initiated `switch_thread`.
//! - There is no API that picks an account automatically (no rotation, no load balancing).
//! - Sign-in status comes from the CLI's own status command or from file *existence*. Token file
//!   contents are never opened (see `crates/seq-guards/tests/no_token_reads.rs`).
use rusqlite::{params, Connection, OptionalExtension};
use sequence_core::accounts::{ANTHROPIC_KEY_VAR, ANTHROPIC_TOKEN_VAR, GEMINI_KEY_VAR};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub use seq_providers::{AccountEnv, LoginFlow};
/// What a pasted key is owned as on its way to the credential store: wiped when dropped (#948).
use zeroize::Zeroize as _;
pub use zeroize::Zeroizing;

/// A key on its way to or from the credential store: its buffer is wiped when it drops, and it never prints (#959).
/// Not `Clone`, and no `Display`, `Deref` or `Serialize`: [`Key::expose`] is the one way to read it.
#[derive(PartialEq)]
pub struct Key(Zeroizing<String>);

impl Key {
    /// The key itself, for the few places that must read it: the store, a spawn's environment, a connection test.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl From<String> for Key {
    /// Takes the buffer itself: no copy of the key is made.
    fn from(key: String) -> Self {
        Key(Zeroizing::new(key))
    }
}

impl From<Zeroizing<String>> for Key {
    /// Takes the wiping buffer itself: no copy of the key is made.
    fn from(key: Zeroizing<String>) -> Self {
        Key(key)
    }
}

impl From<&str> for Key {
    fn from(key: &str) -> Self {
        Key::from(key.to_owned())
    }
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<redacted>")
    }
}

pub mod oauth;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("db: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("unknown account {0}")]
    NoAccount(String),
    #[error("Sequence does not know a provider called {0}.")]
    Provider(String),
    #[error("thread {0} is already pinned to {1}; use switch_thread")]
    AlreadyPinned(i64, String),
    #[error("{0}")]
    Invalid(String),
    #[error("credential store: {0}")]
    Vault(String),
    /// A token endpoint answered 200 with neither a token nor an error: the grant is kept, and trying again later may
    /// work (unlike a refusal, which needs a new sign-in).
    #[error("{0}")]
    NotAToken(String),
}
pub type Result<T> = std::result::Result<T, Error>;

/// The built-in providers: each has a vendor CLI. Anything else is a [`Provider::Custom`].
pub const PROVIDERS: &[&str] = &[
    "claude",
    "codex",
    "gemini",
    "antigravity",
    "opencode",
    "cursor",
    "grok",
    "pi",
];

/// A provider Add provider offers: the ones above, and every other CLI in the registry (Devin, Kiro, fx run over ACP and
/// must not be refused here as "unsupported provider").
fn is_builtin(id: &str) -> bool {
    PROVIDERS.contains(&id) || sequence_core::providers::registry().provider(id).is_some()
}

/// The providers whose CLI's default home [`Accounts::detect`] looks in for a saved sign-in. Antigravity's sign-in
/// lives in the OS credential store for its default home, so a default-home `agy` is never detected as signed in here.
/// Gemini CLI is not here: it is hidden (`sequence_core::providers::HIDDEN`), so it is never found or adopted.
pub const DETECTED: &[&str] = &["claude", "codex", "opencode", "pi"];

/// The stand-in `SSH_CONNECTION` an Antigravity account's runs get when none is set (T3 Code's
/// `antigravityEnvironment`): the 1.5 CLI keeps every profile's Google sign-in in one OS credential-store entry unless it
/// believes it runs over SSH, and then writes it to a file in the account's own `GEMINI_HOME` instead.
pub const AGY_SSH_STAND_IN: &str = "127.0.0.1 0 127.0.0.1 0";

/// A provider an account belongs to: a built-in one (its CLI), or a custom OpenAI-compatible API the person names,
/// stored with the account (name and base URL; the key, if any, in the OS credential store).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Provider {
    BuiltIn {
        id: String,
    },
    Custom {
        id: String,
        name: String,
        base_url: String,
    },
}

/// The id every custom provider's id starts with (`custom_<name>`), so it never takes a built-in one's.
pub const CUSTOM_PREFIX: &str = "custom_";

impl Provider {
    /// A custom provider named `name` at `base_url`; its id comes from the name. [`Accounts::add`] checks both.
    pub fn custom(name: &str, base_url: &str) -> Provider {
        let name = name.trim();
        Provider::Custom {
            id: format!("{CUSTOM_PREFIX}{}", slug(name)),
            name: name.to_string(),
            base_url: base_url.trim().to_string(),
        }
    }

    pub fn id(&self) -> &str {
        match self {
            Provider::BuiltIn { id } | Provider::Custom { id, .. } => id,
        }
    }
}

impl From<&str> for Provider {
    fn from(p: &str) -> Self {
        Provider::BuiltIn { id: p.to_string() }
    }
}

impl From<&String> for Provider {
    fn from(p: &String) -> Self {
        Provider::BuiltIn { id: p.clone() }
    }
}

/// A known OpenAI-compatible provider the UI offers with its name and base URL filled in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CustomPreset {
    pub name: &'static str,
    pub base_url: &'static str,
}

/// The presets "Add provider" offers; the person can still enter any name and base URL.
pub const CUSTOM_PRESETS: &[CustomPreset] = &[
    CustomPreset {
        name: "OpenRouter",
        base_url: "https://openrouter.ai/api/v1",
    },
    CustomPreset {
        name: "Ollama",
        base_url: "http://localhost:11434/v1",
    },
    CustomPreset {
        name: "LM Studio",
        base_url: "http://localhost:1234/v1",
    },
];

/// A custom provider's base URL as stored: trimmed, without a trailing `/` (its `/v1` stays: an OpenAI-compatible
/// base URL names it). One line on what is wrong otherwise.
fn custom_base(url: &str) -> Result<String> {
    let t = url.trim();
    let u = t.trim_end_matches('/');
    let host = t
        .strip_prefix("https://")
        .or_else(|| t.strip_prefix("http://"))
        .ok_or_else(|| Error::Invalid("the base URL must start with http:// or https://".into()))?;
    if host.is_empty() || host.starts_with('/') {
        return Err(Error::Invalid("the base URL needs a host".into()));
    }
    if u.len() > 512
        || u.chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '"')
    {
        return Err(Error::Invalid(
            "the base URL has a space or a character a URL cannot hold".into(),
        ));
    }
    Ok(u.to_string())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    pub provider: String,
    pub label: String,
    pub color: String,
    pub home: PathBuf,
    pub imported: bool,
    pub created_at: i64,
    /// Last identity (email or org) the CLI's status reported. `None` until a status check reports it.
    #[serde(default)]
    pub identity: Option<String>,
    /// Last plan name the CLI's status reported (for example "Max 20x", "ChatGPT Pro").
    #[serde(default)]
    pub plan: Option<String>,
    /// `cli`: the vendor CLI's own sign-in in `home`. `endpoint`: the person's own proxy (opt-in, "your own
    /// CLIProxyAPI"): the CLI is pointed at `base_url`; Nova never starts the proxy or reads its credentials.
    #[serde(default)]
    pub kind: AccountKind,
    /// Endpoint accounts: the base URL the person pasted, without a trailing `/` or `/v1`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    /// Endpoint accounts: a key is kept for it in the OS credential store (seq-vault). The key itself is never here.
    #[serde(default)]
    pub has_key: bool,
    /// Custom accounts: the provider's name as the person gave it (its base URL is `base_url`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_name: Option<String>,
    /// Provider endpoint accounts: the model the server listed when the account was added; every spawn sends this
    /// id (a harness's built-in ids do not exist on another API).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Provider endpoint accounts on Codex: the wire API the server speaks (`"chat"` or `"responses"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wire_api: Option<String>,
    /// The MCP servers the account's own session last reported on its init line (Claude `mcp_servers`;
    /// ticket #568), names and statuses only, replaced on each session start. Only `cli` accounts can
    /// hold them: a key, endpoint or custom login loads no claude.ai connectors.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub brought: Vec<sequence_core::connectors::BroughtServer>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountKind {
    #[default]
    Cli,
    Endpoint,
    /// The provider's own API with a key the person pasted (kept in the OS credential store, never here).
    Key,
    /// A custom OpenAI-compatible provider ([`Provider::Custom`]): its name and base URL on the account, its key (if
    /// it wants one) in the OS credential store.
    Custom,
}

impl Account {
    /// How the account was connected, as Settings > Providers says it.
    pub fn connected_as(&self) -> sequence_core::accounts::ConnectedAs {
        use sequence_core::accounts::ConnectedAs;
        match self.kind {
            AccountKind::Cli => ConnectedAs::CliSignIn,
            AccountKind::Key | AccountKind::Custom => ConnectedAs::ApiKey,
            AccountKind::Endpoint => ConnectedAs::Proxy,
        }
    }

    /// The custom provider this account belongs to, with its name and base URL. `None` for a built-in one.
    pub fn custom(&self) -> Option<Provider> {
        (self.kind == AccountKind::Custom).then(|| Provider::Custom {
            id: self.provider.clone(),
            name: self.provider_name.clone().unwrap_or_default(),
            base_url: self.base_url.clone().unwrap_or_default(),
        })
    }

    /// Billed per token (a key or the person's own proxy), not a subscription: never a silent fallback.
    pub fn is_paid(&self) -> bool {
        self.kind != AccountKind::Cli
    }
}

/// A default account the person chose for a provider in a scope: `global`, `workspace:<id>` or `project:<id>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountDefault {
    pub scope: String,
    pub provider: String,
    pub account_id: String,
}

/// What [`Accounts::remove_with_pins`] did: the chats that were pinned to the account run on their default next.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Removed {
    pub removed: bool,
    pub unpinned: Vec<i64>,
}

/// Env variables that carry a secret (named in sequence-core, which also keeps them from connectors' servers). Never
/// printed: [`redacted`] masks them. [`ENDPOINT_KEY_VAR`]: a Codex endpoint account's key.
pub use sequence_core::accounts::{ENDPOINT_KEY_VAR, SECRET_VARS};
/// The base URL a Codex key account's provider override names.
const OPENAI_API: &str = "https://api.openai.com/v1";
/// The key's name inside its seq-vault item.
const VAULT_KEY: &str = "PROXY_KEY";

/// `env` with every [`SECRET_VARS`] value replaced, for output a person or a log can see.
pub fn redacted(mut env: RunEnv) -> RunEnv {
    for (k, v) in env.0.env.iter_mut() {
        if SECRET_VARS.contains(&k.as_str()) {
            // Wiped in place first: assigning over it would free the key's buffer as it is (#959).
            v.zeroize();
            v.push_str("(kept in the credential store)");
        }
    }
    env
}

/// Pairs of accounts of one provider whose CLI reported the same sign-in (identity): the person signed in to the same
/// login twice. Shown, never merged.
pub fn same_sign_in(accounts: &[Account]) -> Vec<(String, String)> {
    let mut out = vec![];
    for (i, a) in accounts.iter().enumerate() {
        for b in &accounts[i + 1..] {
            if a.provider == b.provider
                && a.identity.is_some()
                && a.identity.as_deref().map(str::to_lowercase)
                    == b.identity.as_deref().map(str::to_lowercase)
            {
                out.push((a.id.clone(), b.id.clone()));
            }
        }
    }
    out
}

/// A key's buffer itself, for the environment of the spawn that owns it from here: moved, so no copy is left to wipe
/// (#959).
fn into_env(mut key: Key) -> String {
    std::mem::take(&mut *key.0)
}

/// The base URL as stored: trimmed, without a trailing `/` or `/v1` (the CLIs add their own paths).
fn endpoint_base(url: &str) -> Result<String> {
    let u = url.trim();
    let ok = (u.starts_with("http://") || u.starts_with("https://"))
        && !u
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '"')
        && u.len() > "https://".len()
        && u.len() <= 512;
    if !ok {
        return Err(Error::Invalid(
            "the address must start with http:// or https://".into(),
        ));
    }
    let mut b = u.trim_end_matches('/').to_string();
    if b.ends_with("/v1") {
        b.truncate(b.len() - 3);
    }
    Ok(b.trim_end_matches('/').to_string())
}

/// The OpenAI-style models list of a pasted base URL (CLIProxyAPI serves `/v1/models`): what "Test connection" reads.
pub fn models_url(base: &str) -> String {
    let b = endpoint_base(base).unwrap_or_else(|_| base.trim_end_matches('/').to_string());
    format!("{b}/v1/models")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignInState {
    SignedIn,
    SignedOut,
    /// The CLI says not signed in while a stored login still exists (marker file exists), or the CLI
    /// says the login expired.
    Expired,
    /// `login` was started less than [`LOGIN_WINDOW_MS`] ago and the CLI is not signed in yet.
    SigningIn,
    Unknown,
}

/// How long a started login counts as in progress.
pub const LOGIN_WINDOW_MS: i64 = 15 * 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanSource {
    CliStatus,
}

/// Plan as the CLI's own status reports it. Never derived from token files.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanInfo {
    pub name: String,
    pub raw: String,
    pub source: PlanSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusMethod {
    CliStatus,
    FileExists,
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SignInStatus {
    pub account_id: String,
    pub state: SignInState,
    pub method: StatusMethod,
    pub detail: String,
    pub checked_at: i64,
    #[serde(default)]
    pub identity: Option<String>,
    #[serde(default)]
    pub plan: Option<PlanInfo>,
    /// Expired: first time Sequence saw it expired. SigningIn: login start.
    #[serde(default)]
    pub since: Option<i64>,
}

/// One provider's default home found by [`Accounts::detect`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetectFound {
    pub provider: String,
    pub home: PathBuf,
    pub has_login: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApiKeyOption {
    pub provider: String,
    pub env_var: String,
    pub configured: bool,
}

/// What detection looked at: directories searched and files whose *existence* was checked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetectReport {
    pub searched: Vec<PathBuf>,
    pub checked_paths: Vec<PathBuf>,
    pub found: Vec<DetectFound>,
    pub api_keys: Vec<ApiKeyOption>,
}

/// Friendly Claude plan from `claude auth status --json` (`subscriptionType`, `rateLimitTier`,
/// `authMethod`). Returns `(identity, plan)`.
pub fn claude_status_info(v: &serde_json::Value) -> (Option<String>, Option<PlanInfo>) {
    let str_of = |k: &str| {
        v.get(k)
            .and_then(|x| x.as_str())
            .map(str::to_string)
            .filter(|x| !x.is_empty())
    };
    let identity = str_of("email")
        .or_else(|| str_of("emailAddress"))
        .or_else(|| str_of("orgName"));
    let sub = str_of("subscriptionType").map(|x| x.to_lowercase());
    let tier = str_of("rateLimitTier").unwrap_or_default().to_lowercase();
    let method = str_of("authMethod").unwrap_or_default().to_lowercase();
    let name = match sub.as_deref() {
        Some("pro") => Some("Claude Pro".to_string()),
        Some("max") if tier.contains("20x") => Some("Max 20x".into()),
        Some("max") if tier.contains("5x") => Some("Max 5x".into()),
        Some("max") => Some("Max".into()),
        Some("team") => Some("Claude Team".into()),
        Some("enterprise") => Some("Claude Enterprise".into()),
        Some(other) => Some(other.to_string()),
        None if method.contains("api") || method.contains("console") => Some("API key".into()),
        None => None,
    };
    let raw = [sub.unwrap_or_default(), tier]
        .into_iter()
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join("/");
    let plan = name.map(|name| PlanInfo {
        raw: if raw.is_empty() { method.clone() } else { raw },
        name,
        source: PlanSource::CliStatus,
    });
    (identity, plan)
}

/// Friendly Codex plan from the `account/read` result of `codex app-server`.
pub fn codex_account_info(result: &serde_json::Value) -> (Option<String>, Option<PlanInfo>) {
    let a = &result["account"];
    let identity = a["email"]
        .as_str()
        .filter(|x| !x.is_empty())
        .map(String::from);
    let kind = a["type"].as_str().unwrap_or("");
    let raw = a["planType"].as_str().unwrap_or("").to_lowercase();
    let name = match (kind, raw.as_str()) {
        ("apiKey", _) => Some("API key".to_string()),
        (_, "free") => Some("ChatGPT Free".into()),
        (_, "plus") => Some("ChatGPT Plus".into()),
        (_, "pro") => Some("ChatGPT Pro".into()),
        (_, "team") => Some("ChatGPT Team".into()),
        (_, "business") => Some("ChatGPT Business".into()),
        (_, "enterprise") => Some("ChatGPT Enterprise".into()),
        (_, "edu") => Some("ChatGPT Edu".into()),
        (_, "") => None,
        (_, other) => Some(other.to_string()),
    };
    let plan = name.map(|name| PlanInfo {
        name,
        raw: if raw.is_empty() {
            kind.to_string()
        } else {
            raw.clone()
        },
        source: PlanSource::CliStatus,
    });
    (identity, plan)
}

/// What the next spawn of an account runs with. Reads as the `seq_providers::AccountEnv` it wraps and has the same
/// JSON shape. Every value in `env` is wiped when it drops (#959): the wrapped `env` (`seq_providers::EnvVars`) does
/// it. Not `Clone`; [`RunEnv::into_account`] is the one way a key leaves it.
#[derive(PartialEq, Serialize)]
#[serde(transparent)]
pub struct RunEnv(AccountEnv);

impl RunEnv {
    /// The environment, for the session spec of the spawn that owns the key from here: moved, never copied. Its `env`
    /// still wipes every value when the spec, or a clone of it, drops.
    pub fn into_account(self) -> AccountEnv {
        self.0
    }
}

impl std::ops::Deref for RunEnv {
    type Target = AccountEnv;
    fn deref(&self) -> &AccountEnv {
        &self.0
    }
}

impl std::fmt::Debug for RunEnv {
    /// The names only: a value may be a key.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names: Vec<&str> = self.0.env.iter().map(|(k, _)| k.as_str()).collect();
        f.debug_struct("RunEnv")
            .field("account_id", &self.0.account_id)
            .field("provider", &self.0.provider)
            .field("env", &names)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThreadPin {
    pub thread_id: i64,
    pub account_id: String,
    pub pinned_at: i64,
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// The env var that selects the provider's config home, if it has one.
pub fn home_var(provider: &str) -> Option<&'static str> {
    match provider {
        "claude" => Some("CLAUDE_CONFIG_DIR"),
        "codex" => Some("CODEX_HOME"),
        "gemini" => Some("GEMINI_CLI_HOME"),
        // agy's `GEMINI_HOME` replaces `~/.gemini` itself (T3 Code's private profile), not the home that holds it.
        "antigravity" => Some("GEMINI_HOME"),
        "grok" => Some("GROK_HOME"),
        "pi" => Some("PI_CODING_AGENT_DIR"),
        _ => None,
    }
}

/// Default dir the CLI uses when no override is set, relative to `$HOME`.
pub fn default_home(provider: &str, user_home: &Path) -> PathBuf {
    match provider {
        "claude" => user_home.join(".claude"),
        "codex" => user_home.join(".codex"),
        "gemini" | "antigravity" => user_home.join(".gemini"),
        "grok" => user_home.join(".grok"),
        "opencode" => user_home.join(".local/share/opencode"),
        "pi" => user_home.join(".pi/agent"),
        _ => user_home.join(".cursor"),
    }
}

/// The home the CLI uses when Nova sets nothing: Codex's `CODEX_HOME` when the person set it (as the CLI reads it), else
/// [`default_home`].
pub fn detected_home(provider: &str, user_home: &Path) -> PathBuf {
    match std::env::var_os("CODEX_HOME").filter(|v| provider == "codex" && !v.is_empty()) {
        Some(h) => PathBuf::from(h),
        None => default_home(provider, user_home),
    }
}

/// Where the CLI keeps an account's sign-in. Gemini CLI's `GEMINI_CLI_HOME` stands in for the person's home, so its
/// files live in `<it>/.gemini`: an account home that is not already a `.gemini` folder holds them one level down.
pub fn login_dir(provider: &str, home: &Path) -> PathBuf {
    if provider == "gemini" && home.file_name().is_none_or(|n| n != ".gemini") {
        return home.join(".gemini");
    }
    home.to_path_buf()
}

/// The value of the provider's home variable for an account home: the home itself, except Gemini's adopted
/// `~/.gemini`, which hands the CLI the folder that holds it (else Gemini would read `~/.gemini/.gemini`).
pub fn home_value(provider: &str, home: &Path) -> PathBuf {
    match home.parent() {
        Some(up) if provider == "gemini" && home.file_name().is_some_and(|n| n == ".gemini") => {
            up.to_path_buf()
        }
        _ => home.to_path_buf(),
    }
}

/// Explicit env for one run of `a`. Providers without a home variable get an isolated `HOME`
/// with `GIT_CONFIG_GLOBAL` pointed back at the user's git config.
pub fn env_for(a: &Account, user_home: &Path) -> Vec<(String, String)> {
    let h = a.home.to_string_lossy().to_string();
    match home_var(&a.provider) {
        // An Antigravity account Nova holds is a private profile: the CLI keeps its sign-in in a file there, never in
        // the credential-store entry every profile shares (T3 Code's `antigravityEnvironment`). The CLI's own default home
        // keeps its usual stored sign-in.
        Some(v) if a.provider == "antigravity" && !a.imported => vec![
            (v.into(), h),
            (
                "SSH_CONNECTION".into(),
                std::env::var("SSH_CONNECTION")
                    .ok()
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| AGY_SSH_STAND_IN.into()),
            ),
            ("AGY_ACP_FORCE_FILE_STORAGE".into(), "1".into()),
        ],
        // Claude Code picks its macOS Keychain entry by whether `CLAUDE_CONFIG_DIR` is set at all: its own default home
        // sets no `CLAUDE_CONFIG_DIR`, or the person's sign-in reads as signed out; its home is the person's own (Node's
        // `os.homedir()`: `USERPROFILE` on Windows).
        Some(_)
            if a.provider == "claude"
                && a.imported
                && a.home == default_home("claude", user_home) =>
        {
            let key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
            vec![(key.into(), user_home.to_string_lossy().into())]
        }
        Some(v) => vec![(
            v.into(),
            home_value(&a.provider, &a.home).to_string_lossy().into(),
        )],
        None if a.imported => vec![],
        None => vec![
            ("HOME".into(), h.clone()),
            ("XDG_CONFIG_HOME".into(), format!("{h}/.config")),
            (
                "GIT_CONFIG_GLOBAL".into(),
                user_home.join(".gitconfig").to_string_lossy().into(),
            ),
        ],
    }
}

/// A [`SignInState`] as its stored word (`account_state.last_state`).
fn state_word(s: SignInState) -> String {
    serde_json::to_value(s)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// Files whose *existence* indicates a stored login (never opened).
fn marker_files(provider: &str) -> &'static [&'static str] {
    match provider {
        "claude" => &[".credentials.json"],
        "codex" => &["auth.json"],
        "gemini" => &["oauth_creds.json"],
        "opencode" | "pi" => &["auth.json"],
        _ => &[],
    }
}

/// CLI status command (argv after the program).
fn status_args(provider: &str) -> Option<&'static [&'static str]> {
    match provider {
        "claude" => Some(&["auth", "status", "--json"]),
        "codex" => Some(&["login", "status"]),
        "cursor" => Some(&["status"]),
        _ => None,
    }
}

pub struct Accounts {
    db: Connection,
    active_login: Option<String>,
    data_dir: PathBuf,
    user_home: PathBuf,
    /// Where endpoint keys are kept: the OS credential store, or a debug profile's test-only store
    /// (`seq_vault::default_store`, the switch); tests give an in-memory one.
    store: Box<dyn seq_vault::Store + Send + Sync>,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS accounts(id TEXT PRIMARY KEY, provider TEXT NOT NULL, label TEXT NOT NULL,
  color TEXT NOT NULL, home TEXT NOT NULL, imported INTEGER NOT NULL, created_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS retired_accounts(id TEXT PRIMARY KEY, imported_home TEXT);
CREATE TRIGGER IF NOT EXISTS reject_retired_account BEFORE INSERT ON accounts
  WHEN EXISTS (SELECT 1 FROM retired_accounts WHERE id=NEW.id) BEGIN
  SELECT RAISE(ABORT, 'account id retired');
END;
CREATE TRIGGER IF NOT EXISTS retire_account AFTER DELETE ON accounts BEGIN
  INSERT INTO retired_accounts VALUES(OLD.id, CASE WHEN OLD.imported THEN OLD.home END);
END;
CREATE TABLE IF NOT EXISTS thread_pins(thread_id INTEGER PRIMARY KEY, account_id TEXT NOT NULL REFERENCES accounts(id),
  pinned_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS account_state(account_id TEXT PRIMARY KEY, expired_since INTEGER, login_started_at INTEGER);
CREATE TABLE IF NOT EXISTS thread_switches(thread_id INTEGER NOT NULL, from_account TEXT, to_account TEXT NOT NULL,
  at INTEGER NOT NULL, by TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS account_defaults(scope TEXT NOT NULL, provider TEXT NOT NULL,
  account_id TEXT NOT NULL REFERENCES accounts(id), PRIMARY KEY(scope, provider));
";
const COLS: &str =
    "id,provider,label,color,home,imported,created_at,identity,plan,kind,base_url,key_ref,provider_name,model,wire_api,brought";

impl Account {
    /// The provider row the account lists under in Settings: its provider's, except a named provider's endpoint
    /// account (OpenRouter run on Codex), which lists under its own name (`custom_<name>`). The default a row shows and
    /// the account a chat on that provider runs on are both chosen within this group.
    pub fn group(&self) -> String {
        match (self.kind, &self.provider_name) {
            (AccountKind::Endpoint, Some(n)) => format!("{CUSTOM_PREFIX}{}", slug(n)),
            _ => self.provider.clone(),
        }
    }
}

/// A name's id-safe form (`OpenRouter` -> `openrouter`): lowercase alnum, the rest `_`.
pub fn slug(s: &str) -> String {
    let s: String = s
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    s.trim_matches('_').to_string()
}

impl Accounts {
    /// `data_dir` holds `accounts.db` and `accounts/<id>/` homes. `user_home` is `$HOME`.
    pub fn open(data_dir: impl Into<PathBuf>, user_home: impl Into<PathBuf>) -> Result<Self> {
        let data_dir = data_dir.into();
        std::fs::create_dir_all(&data_dir)?;
        let mut db = Connection::open(data_dir.join("accounts.db"))?;
        // Several openers can meet on a fresh file (the usage watcher and Settings at boot): each waits its turn, and the
        // schema and its migrations run under one write lock, so a column is never read as missing by two of them.
        db.busy_timeout(Duration::from_secs(10))?;
        // The switch to WAL on a fresh file answers "locked" at once, without the busy wait, while another opener holds
        // it: it is tried again until the same deadline.
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;") {
                Err(rusqlite::Error::SqliteFailure(e, _))
                    if e.code == rusqlite::ErrorCode::DatabaseBusy && Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(10))
                }
                r => break r?,
            }
        }
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute_batch(SCHEMA)?;
        let has_created: bool = tx
            .prepare("SELECT 1 FROM pragma_table_info('accounts') WHERE name='created_at'")?
            .exists([])?;
        if !has_created {
            tx.execute_batch(
                "ALTER TABLE accounts ADD COLUMN created_at INTEGER NOT NULL DEFAULT 0",
            )?;
            tx.execute_batch("UPDATE accounts SET created_at=rowid WHERE created_at=0")?;
        }
        for col in [
            "identity",
            "plan",
            "kind",
            "base_url",
            "key_ref",
            "provider_name",
            "model",
            "wire_api",
            "brought",
            "pending_login",
        ] {
            let has: bool = tx
                .prepare("SELECT 1 FROM pragma_table_info('accounts') WHERE name=?1")?
                .exists([col])?;
            if !has {
                tx.execute_batch(&format!("ALTER TABLE accounts ADD COLUMN {col} TEXT"))?;
            }
        }
        let has: bool = tx
            .prepare("SELECT 1 FROM pragma_table_info('account_state') WHERE name='last_state'")?
            .exists([])?;
        if !has {
            tx.execute_batch("ALTER TABLE account_state ADD COLUMN last_state TEXT")?;
        }
        tx.commit()?;
        Ok(Accounts {
            db,
            active_login: None,
            data_dir,
            user_home: user_home.into(),
            store: seq_vault::default_store(),
        })
    }

    /// The same store with another place for endpoint keys (tests: `seq_vault::MemStore`).
    pub fn with_store(mut self, store: Box<dyn seq_vault::Store + Send + Sync>) -> Self {
        self.store = store;
        self
    }

    /// A new account of `provider`: a built-in one (`"claude"`), or a [`Provider::Custom`] with a non-empty name and
    /// an http(s) base URL, stored with the account.
    pub fn add(
        &self,
        provider: impl Into<Provider>,
        label: &str,
        color: Option<&str>,
        import_default: bool,
    ) -> Result<Account> {
        self.insert(
            self.draft(provider.into(), label, color, import_default)?,
            None,
        )
    }

    /// Reserve a private CLI home without advertising an unfinished sign-in to other readers.
    pub fn begin_login(&self, provider: &str, label: &str) -> Result<Account> {
        self.insert(self.draft(provider.into(), label, None, false)?, Some(""))
    }

    /// The empty marker means the CLI is still working. Only after success can the matching
    /// Add dialog accept the result. Non-interactive callers accept a completed login directly.
    pub fn finish_login(&self, id: &str, request: Option<&str>) -> Result<()> {
        self.advance_login(id, "", request)
    }

    pub fn confirm_login(&self, id: &str, request: &str) -> Result<()> {
        if request.is_empty() {
            return Err(Error::Invalid("Missing sign-in request".into()));
        }
        self.advance_login(id, request, None)
    }

    fn advance_login(&self, id: &str, expected: &str, next: Option<&str>) -> Result<()> {
        if self.db.execute(
            "UPDATE accounts SET pending_login=?3 WHERE id=?1 AND pending_login=?2",
            params![id, expected, next],
        )? != 1
        {
            return Err(Error::Invalid("Sign-in is no longer open".into()));
        }
        Ok(())
    }

    fn insert(&self, a: Account, pending: Option<&str>) -> Result<Account> {
        self.db.execute(
            "INSERT INTO accounts(id,provider,label,color,home,imported,created_at,kind,base_url,provider_name,pending_login) \
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![
                a.id,
                a.provider,
                a.label,
                a.color,
                a.home.to_string_lossy(),
                a.imported,
                a.created_at,
                (a.kind == AccountKind::Custom).then_some("custom"),
                a.base_url,
                a.provider_name,
                pending
            ],
        )?;
        Ok(a)
    }

    // Defer the one-time ledger read until allocation. Opening existing accounts must
    // still work when usage.db is unavailable.
    fn reserve_legacy_ids(&self) -> Result<()> {
        let tx = rusqlite::Transaction::new_unchecked(
            &self.db,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        if tx.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? != 0 {
            return Ok(());
        }
        // Older removals left no record in accounts.db. Reserve their ids once without
        // guessing which login owned the rows or changing the usage ledger.
        let usage = self.data_dir.join("usage.db");
        if usage.try_exists()? {
            let old =
                Connection::open_with_flags(usage, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            if old.table_exists(None, "usage_events")? {
                let mut ids = old.prepare("SELECT DISTINCT account_id FROM usage_events")?;
                let mut reserve = tx.prepare(
                    "INSERT OR IGNORE INTO retired_accounts(id) SELECT ?1 WHERE NOT EXISTS (SELECT 1 FROM accounts WHERE id=?1)",
                )?;
                for id in ids.query_map([], |r| r.get::<_, String>(0))? {
                    reserve.execute([id?])?;
                }
            }
        }
        tx.execute_batch("PRAGMA user_version=1")?;
        tx.commit()?;
        Ok(())
    }

    /// The account [`add`](Self::add) would store, its home ready, but not stored.
    fn draft(
        &self,
        provider: Provider,
        label: &str,
        color: Option<&str>,
        import_default: bool,
    ) -> Result<Account> {
        let custom = match &provider {
            Provider::BuiltIn { id } if is_builtin(id) => None,
            Provider::BuiltIn { id } => return Err(Error::Provider(id.clone())),
            Provider::Custom { id, name, base_url } => {
                let name = name.trim();
                if name.is_empty() || slug(name).is_empty() {
                    return Err(Error::Invalid("the provider needs a name".into()));
                }
                if import_default {
                    return Err(Error::Invalid(
                        "a custom provider has no CLI login to import".into(),
                    ));
                }
                if id != &format!("{CUSTOM_PREFIX}{}", slug(name)) {
                    return Err(Error::Invalid(format!("{id} is not the id of {name}")));
                }
                Some((name.to_string(), custom_base(base_url)?))
            }
        };
        let provider = provider.id();
        self.reserve_legacy_ids()?;
        let mut id = format!("acc_{provider}_{}", slug(label));
        let mut n = 1;
        let mut taken = self.db.prepare(
            "SELECT 1 FROM accounts WHERE id=?1 UNION ALL SELECT 1 FROM retired_accounts WHERE id=?1",
        )?;
        while taken.exists([&id])? {
            n += 1;
            id = format!("acc_{provider}_{}_{n}", slug(label));
        }
        let home = if import_default {
            detected_home(provider, &self.user_home)
        } else {
            let h = self.data_dir.join("accounts").join(&id);
            std::fs::create_dir_all(&h)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&h, std::fs::Permissions::from_mode(0o700))?;
            }
            h
        };
        let color = color.unwrap_or(match provider {
            "claude" => "#D97757",
            "codex" => "#10A37F",
            "gemini" | "antigravity" => "#4285F4",
            _ => "#8A8F98",
        });
        let a = Account {
            id,
            provider: provider.into(),
            label: label.into(),
            color: color.into(),
            home,
            imported: import_default,
            created_at: now_ms(),
            identity: None,
            plan: None,
            kind: if custom.is_some() {
                AccountKind::Custom
            } else {
                AccountKind::Cli
            },
            base_url: custom.as_ref().map(|c| c.1.clone()),
            has_key: false,
            provider_name: custom.map(|c| c.0),
            model: None,
            wire_api: None,
            brought: vec![],
        };
        Ok(a)
    }

    fn row(r: &rusqlite::Row) -> rusqlite::Result<Account> {
        Ok(Account {
            id: r.get(0)?,
            provider: r.get(1)?,
            label: r.get(2)?,
            color: r.get(3)?,
            home: PathBuf::from(r.get::<_, String>(4)?),
            imported: r.get(5)?,
            created_at: r.get(6)?,
            identity: r.get(7)?,
            plan: r.get(8)?,
            kind: match r.get::<_, Option<String>>(9)?.as_deref() {
                Some("endpoint") => AccountKind::Endpoint,
                Some("key") => AccountKind::Key,
                Some("custom") => AccountKind::Custom,
                _ => AccountKind::Cli,
            },
            base_url: r.get(10)?,
            has_key: r.get::<_, Option<String>>(11)?.is_some(),
            provider_name: r.get(12)?,
            model: r.get(13)?,
            wire_api: r.get(14)?,
            brought: r
                .get::<_, Option<String>>(15)?
                .and_then(|j| crate::json_from_str(&j).ok())
                .unwrap_or_default(),
        })
    }

    /// The MCP servers the account's own session reported on its init line (ticket #568), kept whole:
    /// a new session start replaces the record, it never merges. Written only for `cli` accounts
    /// (`kind IS NULL`); a key, endpoint or custom login loads no claude.ai connectors, so nothing is
    /// ever recorded on one. `id` names the account; unknown ids are a no-op.
    pub fn set_brought(
        &self,
        id: &str,
        servers: &[sequence_core::connectors::BroughtServer],
    ) -> Result<()> {
        let json = crate::json_to_string(servers).map_err(|e| Error::Invalid(e.to_string()))?;
        self.db.execute(
            "UPDATE accounts SET brought=?2 WHERE id=?1 AND kind IS NULL",
            params![id, json],
        )?;
        Ok(())
    }

    pub fn list(&self) -> Result<Vec<Account>> {
        let mut st = self.db.prepare(&format!(
            "SELECT {COLS} FROM accounts WHERE pending_login IS NULL ORDER BY created_at, rowid"
        ))?;
        let v = st
            .query_map([], Self::row)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    /// Only the worker holding the account it just reserved can use that home during login.
    pub fn for_login(mut self, account: &Account) -> Self {
        self.active_login = Some(account.id.clone());
        self
    }

    /// Add can offer to recover an interrupted attempt without making it a selectable account.
    pub fn unfinished(&self) -> Result<Vec<(String, String, String)>> {
        let mut rows = self.db.prepare(
            "SELECT id,provider,label FROM accounts WHERE pending_login IS NOT NULL ORDER BY created_at, rowid",
        )?;
        let found = rows
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(found)
    }

    pub fn recover_login(&self, id: &str) -> Result<()> {
        if self.db.execute(
            "UPDATE accounts SET pending_login=NULL WHERE id=?1 AND pending_login IS NOT NULL",
            [id],
        )? != 1
        {
            return Err(Error::Invalid("Sign-in is no longer open".into()));
        }
        Ok(())
    }

    pub fn get(&self, id: &str) -> Result<Account> {
        self.db
            .query_row(
                &format!(
                    "SELECT {COLS} FROM accounts WHERE id=?1 AND (pending_login IS NULL OR id=?2)"
                ),
                params![id, self.active_login],
                Self::row,
            )
            .optional()?
            .ok_or_else(|| Error::NoAccount(id.into()))
    }

    /// Only a CLI's own home can pass its existing logs on to a later import.
    pub fn previous_imports(&self) -> Result<Vec<(String, PathBuf)>> {
        let mut stmt = self.db.prepare(
            "SELECT id, imported_home FROM retired_accounts WHERE imported_home IS NOT NULL",
        )?;
        let ids = stmt
            .query_map([], |r| {
                Ok((r.get(0)?, PathBuf::from(r.get::<_, String>(1)?)))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(ids)
    }

    /// Retires the id and removes the private home. An imported home stays with its CLI.
    pub fn remove(&self, id: &str) -> Result<bool> {
        Ok(self.remove_with_pins(id)?.removed)
    }

    /// [`remove`](Self::remove), saying which chats were pinned to the account: they lose the pin (each runs on its
    /// default next time, never on an account Nova picks), and every default naming the account goes with it. An
    /// endpoint account's key leaves the credential store.
    pub fn remove_with_pins(&self, id: &str) -> Result<Removed> {
        if self.active_login.as_deref() != Some(id)
            && self
                .db
                .prepare("SELECT 1 FROM accounts WHERE id=?1 AND pending_login IS NOT NULL")?
                .exists([id])?
        {
            return Err(Error::NoAccount(id.into()));
        }
        let key_ref: Option<String> = self
            .db
            .query_row("SELECT key_ref FROM accounts WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .optional()?
            .flatten();
        // The key leaves the credential store first: a store that refuses (a locked keychain) leaves the account
        // listed, so Remove can be tried again, never an orphaned key with no row to remove it by (1034).
        if let Some(k) = &key_ref {
            seq_vault::connector_delete_in(&*self.store, k, VAULT_KEY)
                .map_err(|e| Error::Vault(e.to_string()))?;
        }
        let unpinned = {
            let mut st = self.db.prepare(
                "SELECT thread_id FROM thread_pins WHERE account_id=?1 ORDER BY thread_id",
            )?;
            let v = st
                .query_map([id], |r| r.get::<_, i64>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            v
        };
        self.db
            .execute("DELETE FROM thread_pins WHERE account_id=?1", [id])?;
        self.db
            .execute("DELETE FROM account_defaults WHERE account_id=?1", [id])?;
        self.db
            .execute("DELETE FROM account_state WHERE account_id=?1", [id])?;
        let account = self.get(id).ok();
        // Resolve the imported home while it is still known. A link can move before the next import.
        let imported = account
            .as_ref()
            .filter(|a| a.imported)
            .and_then(|a| a.home.canonicalize().ok());
        let home = account.filter(|a| !a.imported).map(|a| a.home);
        let tx = self.db.unchecked_transaction()?;
        let removed = tx.execute("DELETE FROM accounts WHERE id=?1", [id])? > 0;
        if let Some(path) = imported.filter(|_| removed) {
            tx.execute(
                "UPDATE retired_accounts SET imported_home=?2 WHERE id=?1",
                params![id, path.to_string_lossy()],
            )?;
        }
        tx.commit()?;
        if let Some(h) = home.filter(|h| h.starts_with(self.data_dir.join("accounts"))) {
            let _ = std::fs::remove_dir_all(h);
        }
        Ok(Removed { removed, unpinned })
    }

    /// A new name for an account. Its id, home, sign-in and pins stay as they are.
    pub fn rename(&self, id: &str, label: &str) -> Result<Account> {
        let label = label.trim();
        if label.is_empty() || label.chars().count() > 80 {
            return Err(Error::Invalid("a name is 1 to 80 characters".into()));
        }
        self.get(id)?;
        self.db.execute(
            "UPDATE accounts SET label=?2 WHERE id=?1",
            params![id, label],
        )?;
        self.get(id)
    }

    /// The account is signed in as of now: Add provider's passing test run ran on it. Kept until a status check says
    /// otherwise (a default home's login may live in the OS keychain, where no file shows it).
    pub fn set_signed_in(&self, id: &str) -> Result<()> {
        self.get(id)?;
        self.db.execute(
            "INSERT INTO account_state(account_id, last_state) VALUES(?1,?2)
             ON CONFLICT(account_id) DO UPDATE SET expired_since=NULL, login_started_at=NULL, last_state=?2",
            params![id, state_word(SignInState::SignedIn)],
        )?;
        Ok(())
    }

    /// The account's default model, chosen in Add provider's setup and passed on every later spawn (`cli_args`).
    pub fn set_model(&self, id: &str, model: &str) -> Result<Account> {
        let model = model.trim();
        if model.is_empty() || model.chars().count() > 128 || model.chars().any(char::is_control) {
            return Err(Error::Invalid(
                "a model id is 1 to 128 plain characters".into(),
            ));
        }
        self.get(id)?;
        self.db.execute(
            "UPDATE accounts SET model=?2 WHERE id=?1",
            params![id, model],
        )?;
        self.get(id)
    }

    /// Signs the account out with the CLI's own command (`claude auth logout`, `codex logout`) in that account's home,
    /// then reads its status again. The CLI removes its own login; Nova opens nothing.
    pub fn sign_out(&self, id: &str, program: &Path) -> Result<SignInStatus> {
        let a = self.get(id)?;
        let args: &[&str] = match (a.kind, a.provider.as_str()) {
            (AccountKind::Cli, "claude") => &["auth", "logout"],
            (AccountKind::Cli, "codex") => &["logout"],
            _ => {
                return Err(Error::Invalid(format!(
                    "{} has no sign-out command here",
                    a.provider
                )))
            }
        };
        let env = env_for(&a, &self.user_home);
        match run_status(program, args, &env, STATUS_CAP) {
            Some((true, _)) => {}
            Some((false, text)) => {
                return Err(Error::Invalid(format!(
                    "{} {} failed: {}",
                    a.provider,
                    args.join(" "),
                    text.trim()
                )))
            }
            None => {
                return Err(Error::Invalid(format!(
                    "could not run {} {}",
                    a.provider,
                    args.join(" ")
                )))
            }
        }
        self.db
            .execute("DELETE FROM account_state WHERE account_id=?1", [id])?;
        // The login that named the identity and the plan is gone: so are they.
        self.db.execute(
            "UPDATE accounts SET identity=NULL, plan=NULL WHERE id=?1",
            [id],
        )?;
        self.status(id, Some(program))
    }

    /// The person's default account for `provider` in `scope` (`global`, `workspace:<id>`, `project:<id>`). It is
    /// kept for the row the account lists under ([`Account::group`]): a named provider's account (OpenRouter run on
    /// Codex) becomes that provider's default, never the Codex default a Codex chat runs on.
    pub fn set_default(
        &self,
        scope: &str,
        provider: &str,
        account_id: &str,
    ) -> Result<AccountDefault> {
        valid_scope(scope)?;
        self.normalize_legacy_defaults()?;
        let a = self.get(account_id)?;
        let group = a.group();
        if a.provider != provider && group != provider {
            return Err(Error::Invalid(format!(
                "{} is a {} account, not {provider}",
                a.label, a.provider
            )));
        }
        let provider = group.as_str();
        self.db.execute(
            "INSERT INTO account_defaults VALUES(?1,?2,?3) ON CONFLICT(scope, provider) DO UPDATE SET account_id=?3",
            params![scope, provider, account_id],
        )?;
        Ok(AccountDefault {
            scope: scope.into(),
            provider: provider.into(),
            account_id: account_id.into(),
        })
    }

    pub fn clear_default(&self, scope: &str, provider: &str) -> Result<bool> {
        valid_scope(scope)?;
        self.normalize_legacy_defaults()?;
        // A pilot scope also clears its pre-rename `captain:` twin, or the old row would come back as the default.
        let twin = legacy_twin(scope).unwrap_or_else(|| scope.to_string());
        Ok(self.db.execute(
            "DELETE FROM account_defaults WHERE scope IN (?1, ?3) AND provider=?2",
            params![scope, provider, twin],
        )? > 0)
    }

    pub fn defaults(&self) -> Result<Vec<AccountDefault>> {
        let mut st = self.db.prepare(
            "SELECT scope, provider, account_id FROM account_defaults ORDER BY scope, provider",
        )?;
        let v = st
            .query_map([], |r| {
                Ok(AccountDefault {
                    scope: r.get(0)?,
                    provider: r.get(1)?,
                    account_id: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    /// The default the person set for `provider` in the first of `scopes` that has one (nearest first: project,
    /// workspace, global). A thread's pin always comes before this; this never looks at usage. A row an older build
    /// kept under the harness for a named provider's account is not that harness's default ([`Self::set_default`]).
    pub fn default_for(&self, scopes: &[String], provider: &str) -> Result<Option<String>> {
        let rows = self.effective_defaults()?;
        for scope in scopes {
            // Rows written before the Captain -> Pilot rename carry `captain:<id>`: read them, never write them.
            for scope in std::iter::once(scope.clone()).chain(legacy_twin(scope)) {
                if let Some((.., id)) = rows.iter().find(|(s, g, _)| *s == scope && g == provider) {
                    return Ok(Some(id.clone()));
                }
            }
        }
        Ok(None)
    }

    /// Rewrite any legacy harness-keyed default row under its account's actual group before mutating
    /// `account_defaults`. Keeps an existing explicit row if both exist, and drops the stale legacy row so setting
    /// a harness default never overwrites it and clearing the explicit row never resurrects it.
    fn normalize_legacy_defaults(&self) -> Result<()> {
        let all = self.list()?;
        for d in self.defaults()? {
            let Some(acc) = all.iter().find(|a| a.id == d.account_id) else {
                continue;
            };
            let group = acc.group();
            if group == d.provider {
                continue;
            }
            self.db.execute(
                "INSERT OR IGNORE INTO account_defaults(scope, provider, account_id) VALUES(?1, ?2, ?3)",
                params![d.scope, group, d.account_id],
            )?;
            self.db.execute(
                "DELETE FROM account_defaults WHERE scope=?1 AND provider=?2 AND account_id=?3",
                params![d.scope, d.provider, d.account_id],
            )?;
        }
        Ok(())
    }

    /// Every default as (scope, row, account), the row being the one its account lists under ([`Account::group`]), so
    /// Settings and a run read the same one. A row an older build kept under the harness for a named provider's
    /// account counts for that provider, and loses to one kept under the provider itself. A default whose account
    /// cannot be read keeps its stored provider: running it fails, never a fall to the next account.
    fn effective_defaults(&self) -> Result<Vec<(String, String, String)>> {
        let all = self.list()?;
        let mut out: Vec<(String, String, String, bool)> = vec![];
        for d in self.defaults()? {
            let group = all
                .iter()
                .find(|a| a.id == d.account_id)
                .map_or_else(|| d.provider.clone(), Account::group);
            let own = group == d.provider;
            match out
                .iter_mut()
                .find(|(s, g, ..)| *s == d.scope && *g == group)
            {
                Some(row) if own && !row.3 => *row = (d.scope, group, d.account_id, own),
                Some(_) => {}
                None => out.push((d.scope, group, d.account_id, own)),
            }
        }
        Ok(out.into_iter().map(|(s, g, a, _)| (s, g, a)).collect())
    }

    /// The first-added account that lists under `provider` ([`Account::group`]): the one a chat on it runs on when the
    /// person set no default, as Settings marks it.
    pub fn first_for(&self, provider: &str) -> Result<Option<Account>> {
        Ok(self.list()?.into_iter().find(|a| a.group() == provider))
    }

    /// Opt-in custom endpoint ("your own CLIProxyAPI"): an account whose CLI talks to the person's proxy at `base_url`,
    /// with `key` (if the proxy wants one) kept in the OS credential store. Its own isolated home, so the person's own
    /// sign-in is never touched. Claude and Codex only: they are the CLIs with a documented base-URL setting. The key
    /// is owned here, so its buffer is wiped when this returns, kept or refused (#959).
    pub fn add_endpoint(
        &self,
        provider: &str,
        label: &str,
        base_url: &str,
        key: Option<Key>,
    ) -> Result<Account> {
        if !matches!(provider, "claude" | "codex") {
            return Err(Error::Invalid(format!(
                "{provider} has no documented base-URL setting"
            )));
        }
        let base = endpoint_base(base_url)?;
        let key = key.as_ref().map(|k| k.expose().trim());
        let key = key.filter(|k| !k.is_empty());
        let a = self.add(provider, label, None, false)?;
        let key_ref = match key {
            Some(k) => Some(self.keep_key(&a.id, k)?),
            None => None,
        };
        self.db.execute(
            "UPDATE accounts SET kind='endpoint', base_url=?2, key_ref=?3 WHERE id=?1",
            params![a.id, base, key_ref],
        )?;
        self.get(&a.id)
    }

    /// An account on a named OpenAI-compatible provider (`name` as the person gave it: the row shows it, and Codex's
    /// provider override takes it), run on the harness CLI `provider` pointed at `base_url` and asking for `model`
    /// (one the server listed when it was added: a harness's built-in ids do not exist on another API). `wire_api`
    /// is Codex's ("chat" or "responses"); Claude ignores it. The key, if any, is kept as [`add_endpoint`] keeps it.
    pub fn add_provider_endpoint(
        &self,
        provider: &str,
        name: &str,
        base_url: &str,
        key: Option<Key>,
        model: &str,
        wire_api: &str,
    ) -> Result<Account> {
        let a = self.add_endpoint(provider, name, base_url, key)?;
        self.db.execute(
            "UPDATE accounts SET provider_name=?2, model=?3, wire_api=?4 WHERE id=?1",
            params![a.id, name.trim(), model.trim(), wire_api],
        )?;
        self.get(&a.id)
    }

    /// An account on the provider's own API with the key the person pasted, kept in the OS credential store. Its own
    /// isolated home; the key reaches only the spawn's environment (`ANTHROPIC_API_KEY`, `GEMINI_API_KEY`, or Codex's
    /// documented provider override with `env_key`). The key is owned here, so its buffer is wiped when this returns,
    /// kept or refused (#948).
    pub fn add_key(&self, provider: &str, label: &str, key: Key) -> Result<Account> {
        if !matches!(provider, "claude" | "codex" | "gemini") {
            return Err(Error::Invalid(format!("{provider} takes no API key here")));
        }
        let key = key.expose().trim();
        if key.is_empty() {
            return Err(Error::Invalid("paste the key".into()));
        }
        let a = self.add(provider, label, None, false)?;
        let key_ref = self.keep_key(&a.id, key)?;
        self.db.execute(
            "UPDATE accounts SET kind='key', key_ref=?2 WHERE id=?1",
            params![a.id, key_ref],
        )?;
        self.get(&a.id)
    }

    /// An account on a custom OpenAI-compatible provider (`name` at `base_url`), with `key` (if it wants one: a local
    /// Ollama does not) kept in the OS credential store. The key is owned here and wiped as [`add_endpoint`]'s is.
    pub fn add_custom(
        &self,
        name: &str,
        base_url: &str,
        label: &str,
        key: Option<Key>,
    ) -> Result<Account> {
        let a = self.add(Provider::custom(name, base_url), label, None, false)?;
        let key = key.as_ref().map(|k| k.expose().trim());
        if let Some(k) = key.filter(|k| !k.is_empty()) {
            let key_ref = self.keep_key(&a.id, k)?;
            self.db.execute(
                "UPDATE accounts SET key_ref=?2 WHERE id=?1",
                params![a.id, key_ref],
            )?;
        }
        self.get(&a.id)
    }

    /// Stores `key` for account `id` in the credential store; a failure removes the half-made account.
    fn keep_key(&self, id: &str, key: &str) -> Result<String> {
        let n: i64 = self
            .db
            .query_row("SELECT rowid FROM accounts WHERE id=?1", [id], |r| r.get(0))?;
        let r = format!("endpoint-{n}");
        if let Err(e) = seq_vault::connector_store_in(&*self.store, &r, VAULT_KEY, key) {
            self.remove(id)?;
            return Err(Error::Vault(e.to_string()));
        }
        Ok(r)
    }

    /// Every account per provider with its default and the narrower overrides the store holds (Settings > Providers).
    /// A named provider's endpoint account is a row of its own (`custom_<name>`), not one of the harness CLI's.
    pub fn by_provider(&self) -> Result<Vec<sequence_core::accounts::ProviderAccounts>> {
        let all = self.list()?;
        let rows = all
            .iter()
            .map(|a| -> Result<_> {
                Ok(sequence_core::accounts::AccountRow {
                    sign_in: self.sign_in(a)?,
                    connected_as: a.connected_as(),
                    id: a.id.clone(),
                    provider: a.group(),
                    name: a.label.clone(),
                    plan: a.plan.clone(),
                    identity: a.identity.clone(),
                    is_default: false,
                    created_at: a.created_at,
                })
            })
            .collect::<Result<_>>()?;
        Ok(sequence_core::accounts::by_provider(
            rows,
            &self.effective_defaults()?,
        ))
    }

    /// The sign-in Settings > Providers draws for `a`: what the CLI's status last reported (the daemon checks every
    /// account on a timer). Not checked yet: a stored login exists or not (existence only, never read). A key or proxy
    /// account has no sign-in and is ready.
    fn sign_in(&self, a: &Account) -> Result<sequence_core::accounts::SignIn> {
        use sequence_core::accounts::SignIn;
        if a.kind != AccountKind::Cli {
            return Ok(SignIn::SignedIn);
        }
        // A row with no `last_state` but an `expired_since` was expired before the upgrade that added the column.
        let (last, expired_since): (Option<String>, Option<i64>) = self
            .db
            .query_row(
                "SELECT last_state, expired_since FROM account_state WHERE account_id=?1",
                [&a.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .unwrap_or((None, None));
        Ok(match last.as_deref() {
            None if expired_since.is_some() => SignIn::Expired,
            Some("signed_in") => SignIn::SignedIn,
            Some("expired") => SignIn::Expired,
            Some("signed_out") => SignIn::SignedOut,
            _ => {
                let markers = marker_files(&a.provider);
                if markers.is_empty()
                    || markers
                        .iter()
                        .any(|m| login_dir(&a.provider, &a.home).join(m).exists())
                {
                    SignIn::SignedIn
                } else {
                    SignIn::SignedOut
                }
            }
        })
    }

    /// An endpoint account's key, from the credential store, in a buffer that is wiped when it drops and never prints
    /// (#959). Only the spawn and the connection test ask for it.
    pub fn endpoint_key(&self, id: &str) -> Option<Key> {
        let key_ref: String = self
            .db
            .query_row("SELECT key_ref FROM accounts WHERE id=?1", [id], |r| {
                r.get(0)
            })
            .optional()
            .ok()
            .flatten()
            .flatten()?;
        seq_vault::connector_load_from(&*self.store, &key_ref, VAULT_KEY)
            .ok()
            .flatten()
            .map(Key::from)
    }

    /// Extra CLI arguments an account needs on every spawn. A Codex endpoint or key account takes its provider from
    /// config, and Nova never writes the CLI's config files, so the documented `-c` overrides carry it
    /// (`model_provider`, `model_providers.<id>.base_url`, `wire_api`, `env_key`), named after the provider the
    /// person added, with the model its server listed when the account has one. A Claude endpoint takes `--model`.
    pub fn cli_args(&self, id: &str) -> Result<Vec<String>> {
        self.cli_args_for_model(id, false)
    }

    /// A model selected for this run replaces the account default, keeping its provider and endpoint.
    pub fn cli_args_for_model(&self, id: &str, model_selected: bool) -> Result<Vec<String>> {
        let mut a = self.get(id)?;
        if model_selected {
            a.model = None;
        }
        if a.kind == AccountKind::Cli {
            let model = a
                .model
                .as_deref()
                .filter(|m| !m.is_empty() && *m != "default");
            return Ok(match model {
                Some(m) => sequence_core::providers::registry()
                    .provider(&a.provider)
                    .map(|p| p.args(m, None))
                    .unwrap_or_default(),
                None => vec![],
            });
        }
        if a.provider == "claude" {
            return Ok(match (a.kind, a.model.as_deref()) {
                (AccountKind::Endpoint, Some(m)) => vec!["--model".into(), m.into()],
                _ => vec![],
            });
        }
        let (pid, name, url) = match (a.kind, a.provider.as_str(), &a.base_url) {
            (AccountKind::Endpoint, "codex", Some(base)) => {
                let shown = a.provider_name.clone().unwrap_or_else(|| a.label.clone());
                let slugged = slug(&shown);
                let pid = if slugged.is_empty() {
                    "proxy".to_string()
                } else {
                    slugged
                };
                let name = if shown.trim().is_empty() {
                    pid.clone()
                } else {
                    shown
                };
                (pid, name, format!("{base}/v1"))
            }
            (AccountKind::Key, "codex", _) => (
                "openai_key".to_string(),
                "OpenAI".to_string(),
                OPENAI_API.to_string(),
            ),
            _ => return Ok(vec![]),
        };
        let p = format!("model_providers.{pid}");
        let mut sets = vec![
            format!("model_provider={pid}"),
            format!("{p}.name={name}"),
            format!("{p}.base_url={url}"),
            format!(
                "{p}.wire_api={}",
                a.wire_api.as_deref().unwrap_or("responses")
            ),
        ];
        if let Some(m) = a.model.as_deref().filter(|m| !m.is_empty()) {
            sets.push(format!("model={m}"));
        }
        if a.has_key {
            sets.push(format!("{p}.env_key={ENDPOINT_KEY_VAR}"));
        }
        Ok(sets
            .into_iter()
            .flat_map(|s| ["-c".to_string(), s])
            .collect())
    }

    pub fn run_env(&self, id: &str) -> Result<RunEnv> {
        let a = self.get(id)?;
        // A wiping list from the start: a key pushed below is never held by a plain one.
        let mut env: seq_providers::EnvVars = env_for(&a, &self.user_home).into();
        if a.kind == AccountKind::Key {
            let var = match a.provider.as_str() {
                "claude" => ANTHROPIC_KEY_VAR,
                "gemini" => GEMINI_KEY_VAR,
                _ => ENDPOINT_KEY_VAR,
            };
            if let Some(k) = self.endpoint_key(id) {
                env.push((var.into(), into_env(k)));
            }
        }
        if let (AccountKind::Endpoint, Some(base)) = (a.kind, &a.base_url) {
            let key = if a.has_key {
                self.endpoint_key(id)
            } else {
                None
            };
            match a.provider.as_str() {
                "claude" => {
                    env.push(("ANTHROPIC_BASE_URL".into(), base.clone()));
                    if let Some(k) = key {
                        env.push((ANTHROPIC_TOKEN_VAR.into(), into_env(k)));
                    }
                }
                _ => {
                    if let Some(k) = key {
                        env.push((ENDPOINT_KEY_VAR.into(), into_env(k)));
                    }
                }
            }
        }
        Ok(RunEnv(AccountEnv {
            env,
            account_id: a.id,
            provider: a.provider,
            config_dir: a.home,
        }))
    }

    /// The CLI's own login command, run by the UI in a PTY. Marks the account `signing_in`.
    pub fn login(&self, id: &str, program: &str) -> Result<LoginFlow> {
        let env = self.run_env(id)?;
        let flow = seq_providers::login_flow(program, &env);
        self.db.execute(
            "INSERT INTO account_state(account_id, login_started_at) VALUES(?1,?2)
             ON CONFLICT(account_id) DO UPDATE SET login_started_at=?2",
            params![id, now_ms()],
        )?;
        Ok(flow)
    }

    /// The account a sign-in or a forget is for. The UI lists an installed CLI that has no account yet under the
    /// stand-in id `<provider>-detected`; signing in to it adopts the CLI's own default home (so the CLI works
    /// outside Sequence too) instead of failing with an unknown account.
    pub fn resolve_for_login(&self, id: &str) -> Result<Account> {
        match self.get(id) {
            Err(Error::NoAccount(_)) => {
                let provider = detected_provider(id).ok_or_else(|| Error::NoAccount(id.into()))?;
                match self.list()?.into_iter().find(|a| a.provider == provider) {
                    Some(a) => Ok(a),
                    None => self.add(provider, "Default", None, true),
                }
            }
            other => other,
        }
    }

    /// Clears an in-progress login (the user closed the PTY) and re-checks status.
    pub fn login_cancel(&self, id: &str, program: Option<&Path>) -> Result<SignInStatus> {
        self.get(id)?;
        self.db.execute(
            "UPDATE account_state SET login_started_at=NULL WHERE account_id=?1",
            [id],
        )?;
        self.status(id, program)
    }

    fn state_row(&self, id: &str) -> Result<(Option<i64>, Option<i64>)> {
        Ok(self
            .db
            .query_row(
                "SELECT expired_since, login_started_at FROM account_state WHERE account_id=?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
            .unwrap_or((None, None)))
    }

    /// Default homes of the providers with a stored-login marker, and which API key env vars are set.
    /// Existence checks only; nothing is opened.
    pub fn detect(&self) -> DetectReport {
        let mut r = DetectReport {
            searched: vec![],
            checked_paths: vec![],
            found: vec![],
            api_keys: vec![],
        };
        for &p in DETECTED {
            let home = detected_home(p, &self.user_home);
            r.searched.push(home.clone());
            let mut has_login = false;
            for m in marker_files(p) {
                let f = home.join(m);
                has_login |= f.exists();
                r.checked_paths.push(f);
            }
            if home.is_dir() {
                r.found.push(DetectFound {
                    provider: p.into(),
                    home,
                    has_login,
                });
            }
        }
        for (provider, var) in [
            ("anthropic", "ANTHROPIC_API_KEY"),
            ("openai", "OPENAI_API_KEY"),
        ] {
            r.api_keys.push(ApiKeyOption {
                provider: provider.into(),
                env_var: var.into(),
                configured: std::env::var_os(var).is_some_and(|v| !v.is_empty()),
            });
        }
        r
    }

    /// Adopt detected default-home logins without copying or opening their credentials.
    /// Existing provider accounts are left untouched; this is safe to call on every launch.
    pub fn adopt_detected_defaults(&self) -> Result<Vec<Account>> {
        let existing = self.list()?;
        let mut adopted = Vec::new();
        for found in self.detect().found.into_iter().filter(|f| f.has_login) {
            if existing.iter().any(|a| a.provider == found.provider) {
                continue;
            }
            adopted.push(self.add(&found.provider, "Default", None, true)?);
        }
        Ok(adopted)
    }

    /// Sign-in status: the CLI status command first (exit code decides; identity and plan from its
    /// output), then marker-file existence. Adds `expired` and `signing_in` from Sequence's own state.
    pub fn status(&self, id: &str, program: Option<&Path>) -> Result<SignInStatus> {
        self.status_with(id, program, STATUS_CAP)
    }

    /// [`status`](Self::status) with the CLI's status command cut off at `cap`.
    pub fn status_with(
        &self,
        id: &str,
        program: Option<&Path>,
        cap: Duration,
    ) -> Result<SignInStatus> {
        let a = self.get(id)?;
        if a.kind != AccountKind::Cli {
            return Ok(self.check(&a, program, cap, (None, None)));
        }
        let st = self.check(&a, program, cap, self.state_row(id)?);
        match st.state {
            SignInState::SignedIn | SignInState::SignedOut => {
                // The state is kept (Settings > Providers draws it); the expiry and a started login are cleared.
                self.db.execute(
                    "INSERT INTO account_state(account_id, last_state) VALUES(?1,?2)
                     ON CONFLICT(account_id) DO UPDATE SET expired_since=NULL, login_started_at=NULL, last_state=?2",
                    params![id, state_word(st.state)],
                )?;
            }
            SignInState::Expired => {
                self.db.execute(
                    "INSERT INTO account_state(account_id, expired_since, last_state) VALUES(?1,?2,?3)
                     ON CONFLICT(account_id) DO UPDATE SET expired_since=COALESCE(expired_since, ?2), last_state=?3",
                    params![id, st.since, state_word(st.state)],
                )?;
            }
            _ => {}
        }
        let plan = st.plan.as_ref().map(|p| p.name.clone());
        if st.state == SignInState::SignedOut {
            // Signed out, here or by the CLI's own logout: no login names an identity or a plan any more.
            self.db.execute(
                "UPDATE accounts SET identity=NULL, plan=NULL WHERE id=?1",
                [id],
            )?;
        } else if st.identity.is_some() && st.identity != a.identity {
            // Someone else's login: the plan is the one it reported, never the last login's.
            self.db.execute(
                "UPDATE accounts SET identity=?2, plan=?3 WHERE id=?1",
                params![id, st.identity, plan],
            )?;
        } else if st.identity.is_some() || plan.is_some() {
            // The same login: a status that did not name the plan keeps the one read before.
            self.db.execute(
                "UPDATE accounts SET identity=COALESCE(?2, identity), plan=COALESCE(?3, plan) WHERE id=?1",
                params![id, st.identity, plan],
            )?;
        }
        Ok(st)
    }

    /// The sign-in status of the CLI account [`add`](Self::add) would make, with nothing stored: no account, no state.
    /// Looking for a login the CLI already holds runs this, so a reader that lists the accounts meanwhile sees none, and
    /// a fresh home made for the check is taken away again.
    pub fn probe(
        &self,
        provider: &str,
        label: &str,
        import_default: bool,
        program: Option<&Path>,
    ) -> Result<(Account, SignInStatus)> {
        let a = self.draft(provider.into(), label, None, import_default)?;
        let st = self.check(&a, program, STATUS_CAP, (None, None));
        // A probe never reserves its id. Only its temporary home goes.
        if !a.imported && a.home.starts_with(self.data_dir.join("accounts")) {
            let _ = std::fs::remove_dir_all(&a.home);
        }
        Ok((a, st))
    }

    /// [`status`](Self::status) for `a`, given its expiry and started login, without writing anything.
    fn check(
        &self,
        a: &Account,
        program: Option<&Path>,
        cap: Duration,
        (expired_since, login_started): (Option<i64>, Option<i64>),
    ) -> SignInStatus {
        let a = a.clone();
        let env = env_for(&a, &self.user_home);
        let now = now_ms();
        if a.kind != AccountKind::Cli {
            // No sign-in: the person's proxy holds its own logins, a key is ready once added. "Test connection" checks
            // a proxy.
            let detail = match a.kind {
                AccountKind::Key => "API key".to_string(),
                _ => format!("custom endpoint {}", a.base_url.unwrap_or_default()),
            };
            return SignInStatus {
                account_id: a.id,
                state: SignInState::SignedIn,
                method: StatusMethod::None,
                detail,
                checked_at: now,
                identity: None,
                plan: None,
                since: None,
            };
        }
        let markers = marker_files(&a.provider);
        let has_marker = markers
            .iter()
            .any(|m| login_dir(&a.provider, &a.home).join(m).exists());
        let mut st = SignInStatus {
            account_id: a.id.clone(),
            state: SignInState::Unknown,
            method: StatusMethod::None,
            detail: "no status command or marker".into(),
            checked_at: now,
            identity: None,
            plan: None,
            since: None,
        };
        let mut signed_in = None;
        let mut says_expired = false;
        if let (Some(p), Some(args)) = (program, status_args(&a.provider)) {
            if let Some((ok, text)) = run_status(p, args, &env, cap) {
                let cmd = format!("{} {}", a.provider, args.join(" "));
                st.method = StatusMethod::CliStatus;
                st.detail = format!("{cmd}: {}", if ok { "signed in" } else { "not signed in" });
                says_expired = text.to_lowercase().contains("expired");
                if a.provider == "claude" {
                    if let Some(v) = first_json(&text) {
                        (st.identity, st.plan) = claude_status_info(&v);
                    }
                } else if a.provider == "codex" && ok {
                    if let Some(v) = codex_account_read(p, &env) {
                        (st.identity, st.plan) = codex_account_info(&v);
                    }
                }
                signed_in = Some(ok);
            }
        }
        if signed_in.is_none() && !markers.is_empty() {
            st.method = StatusMethod::FileExists;
            st.detail = if has_marker {
                markers
                    .iter()
                    .find(|m| login_dir(&a.provider, &a.home).join(m).exists())
                    .map(|m| format!("{m} exists"))
                    .unwrap_or_default()
            } else {
                format!("no {}", markers.join(", "))
            };
            signed_in = Some(has_marker);
        }
        let login_active = login_started.filter(|t| now - t < LOGIN_WINDOW_MS);
        st.state = match signed_in {
            Some(true) => SignInState::SignedIn,
            _ if login_active.is_some() => {
                st.since = login_active;
                SignInState::SigningIn
            }
            Some(false) if says_expired || (has_marker && st.method == StatusMethod::CliStatus) => {
                st.since = Some(expired_since.unwrap_or(now));
                SignInState::Expired
            }
            Some(false) => SignInState::SignedOut,
            None => SignInState::Unknown,
        };
        st
    }

    pub fn pin_thread(&self, thread_id: i64, account_id: &str) -> Result<ThreadPin> {
        self.get(account_id)?;
        if let Some(p) = self.pin(thread_id)? {
            if p.account_id != account_id {
                return Err(Error::AlreadyPinned(thread_id, p.account_id));
            }
            return Ok(p);
        }
        let p = ThreadPin {
            thread_id,
            account_id: account_id.into(),
            pinned_at: now_ms(),
        };
        self.db.execute(
            "INSERT INTO thread_pins VALUES(?1,?2,?3)",
            params![p.thread_id, p.account_id, p.pinned_at],
        )?;
        self.db.execute(
            "INSERT INTO thread_switches VALUES(?1,NULL,?2,?3,'pin')",
            params![thread_id, account_id, p.pinned_at],
        )?;
        Ok(p)
    }

    /// Manual, user-initiated move of a thread to another account. The caller starts a new
    /// provider session and hands off context; this only records the choice.
    pub fn switch_thread(&self, thread_id: i64, account_id: &str) -> Result<ThreadPin> {
        self.get(account_id)?;
        let from = self.pin(thread_id)?.map(|p| p.account_id);
        let p = ThreadPin {
            thread_id,
            account_id: account_id.into(),
            pinned_at: now_ms(),
        };
        self.db.execute(
            "INSERT INTO thread_pins VALUES(?1,?2,?3) ON CONFLICT(thread_id) DO UPDATE SET account_id=?2, pinned_at=?3",
            params![p.thread_id, p.account_id, p.pinned_at],
        )?;
        self.db.execute(
            "INSERT INTO thread_switches VALUES(?1,?2,?3,?4,'user')",
            params![thread_id, from, account_id, p.pinned_at],
        )?;
        Ok(p)
    }

    pub fn pin(&self, thread_id: i64) -> Result<Option<ThreadPin>> {
        Ok(self
            .db
            .query_row(
                "SELECT * FROM thread_pins WHERE thread_id=?1",
                [thread_id],
                |r| {
                    Ok(ThreadPin {
                        thread_id: r.get(0)?,
                        account_id: r.get(1)?,
                        pinned_at: r.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    /// Env for the next run of a thread: always its pinned account.
    pub fn env_for_thread(&self, thread_id: i64) -> Result<Option<RunEnv>> {
        match self.pin(thread_id)? {
            Some(p) => self.run_env(&p.account_id).map(Some),
            None => Ok(None),
        }
    }
}

/// The pre-rename spelling of a `pilot:<id>` scope (`captain:<id>`), for reads of rows an older build wrote.
fn legacy_twin(scope: &str) -> Option<String> {
    scope
        .strip_prefix("pilot:")
        .map(|id| format!("captain:{id}"))
}

/// `global`, `workspace:<id>`, `project:<id>` or `pilot:<id>` (`captain:<id>` is still read).
fn valid_scope(scope: &str) -> Result<()> {
    let ok = scope == "global"
        || ["workspace:", "project:", "pilot:", "captain:"]
            .iter()
            .any(|p| {
                scope
                    .strip_prefix(p)
                    .is_some_and(|rest| !rest.is_empty() && rest.len() <= 200)
            });
    if ok {
        Ok(())
    } else {
        Err(Error::Invalid(format!(
            "a default's scope is global, workspace:<id>, project:<id> or pilot:<id>, not {scope}"
        )))
    }
}

/// The provider of a `<provider>-detected` stand-in id (an installed CLI with no account yet).
pub fn detected_provider(id: &str) -> Option<&str> {
    id.strip_suffix("-detected")
        .filter(|p| PROVIDERS.contains(p))
}

/// The command line that opens a visible console window running the CLI's own sign-in, and keeps the window open
/// when it fails so the reason can be read. The CLI opens the browser; Sequence never sees a password or a token.
#[cfg(windows)]
fn windows_login_line(argv: &[String]) -> String {
    let quoted: Vec<String> = argv
        .iter()
        .map(|a| {
            if a.contains(' ') {
                format!("\"{a}\"")
            } else {
                a.clone()
            }
        })
        .collect();
    format!("{} || pause", quoted.join(" "))
}

/// One shell word quoted for the sign-in line: bare when it is all filename characters, single-quoted else.
#[cfg(target_os = "macos")]
fn login_word(a: &str) -> String {
    if a.chars()
        .all(|c| c.is_ascii_alphanumeric() || "-._/:@=+%".contains(c))
    {
        a.to_string()
    } else {
        format!("'{}'", a.replace('\'', "'\\''"))
    }
}

/// The sign-in's environment: the account's, less every [`SECRET_VARS`] value. A sign-in is the CLI's own login and
/// needs no key, and on macOS this line is `osascript`'s argv and lands in the person's shell history (1034).
fn sign_in_env(env: &[(String, String)]) -> impl Iterator<Item = &(String, String)> {
    env.iter()
        .filter(|(k, _)| !SECRET_VARS.contains(&k.as_str()))
}

/// The line Terminal.app runs for the CLI's own sign-in: the window's shell is the person's own, so the providers'
/// home vars are cleared, then the account's env, secrets left out, prefixes the quoted argv (a spawned child could
/// never show the sign-in or take a pasted code — the "authentication errors" the owner hit, Nov 7 2026).
#[cfg(target_os = "macos")]
fn macos_login_line(argv: &[String], env: &[(String, String)]) -> String {
    let unsets = seq_providers::HOME_VARS
        .iter()
        .map(|v| format!("unset {v}"))
        .collect::<Vec<_>>()
        .join("; ");
    let assigns = sign_in_env(env)
        .map(|(k, v)| format!("{k}={}", login_word(v)))
        .collect::<Vec<_>>()
        .join(" ");
    let command = argv
        .iter()
        .map(|a| login_word(a))
        .collect::<Vec<_>>()
        .join(" ");
    format!("{unsets}; {assigns} {command}")
}

/// Starts the CLI's own sign-in (`flow`) where the person can see it, with the account's environment. Returns once it
/// is started (the sign-in itself finishes in the browser); the caller polls status.
pub fn launch_login(flow: &LoginFlow, title: &str) -> Result<()> {
    let LoginFlow::Pty { argv, env } = flow;
    let Some(program) = argv.first() else {
        return Err(Error::Io(std::io::Error::other("no sign-in command")));
    };
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        // `start` opens the new console window; the cmd that runs it stays hidden.
        let mut c = Command::new("cmd");
        sequence_core::process::hide_console(&mut c);
        c.raw_arg(format!(
            "/c start \"{title}\" cmd /c \"{}\"",
            windows_login_line(argv)
        ));
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let _ = title;
        let mut c = Command::new("osascript");
        c.args([
            "-e",
            &format!(
                "tell application \"Terminal\" to do script \"{}\"",
                macos_login_line(argv, env)
                    .replace('\\', "\\\\")
                    .replace('"', "\\\"")
            ),
        ]);
        c
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = {
        let _ = title;
        let mut c = Command::new(program);
        sequence_core::process::hide_console(&mut c);
        c.args(&argv[1..]);
        c
    };
    #[cfg(windows)]
    let _ = program;
    #[cfg(windows)]
    keep_std_handles_private();
    for v in seq_providers::HOME_VARS {
        cmd.env_remove(v);
    }
    cmd.envs(sign_in_env(env).map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            Error::Io(std::io::Error::new(
                e.kind(),
                format!("could not open the sign-in for {program}: {e}"),
            ))
        })?;
    Ok(())
}

/// The sign-in window must not inherit this process's own stdin, stdout and stderr. Windows hands every inheritable
/// handle to a child, and `start` passes them on to the window, so the window held the pipe the app reads `seqd`'s
/// answer from: the app waited until the person finished signing in, past the UI's 15 s deadline ("accounts_login
/// timed out after 15 seconds"). Clearing the inherit flag keeps them here; a child given a handle explicitly still
/// gets its own inheritable copy.
#[cfg(windows)]
fn keep_std_handles_private() {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetStdHandle(which: u32) -> *mut std::ffi::c_void;
        fn SetHandleInformation(handle: *mut std::ffi::c_void, mask: u32, flags: u32) -> i32;
    }
    const HANDLE_FLAG_INHERIT: u32 = 1;
    // STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE: (DWORD)-10, -11, -12.
    for which in [-10i32, -11, -12] {
        // SAFETY: plain Win32 calls on this process's own standard handles; a missing or invalid handle is skipped.
        unsafe {
            let h = GetStdHandle(which as u32);
            if !h.is_null() && h as isize != -1 {
                SetHandleInformation(h, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
}

/// Finds `prog` in `path_var`, directory by directory, trying each extension in order (the way cmd.exe
/// does). A name with an extension or a directory part is returned as it is.
pub fn resolve_in(prog: &Path, path_var: &std::ffi::OsStr, exts: &[&str]) -> PathBuf {
    let name = prog.to_string_lossy();
    if prog.components().count() != 1 || name.contains('.') {
        return prog.to_path_buf();
    }
    for dir in std::env::split_paths(path_var).filter(|d| !d.as_os_str().is_empty()) {
        for ext in exts {
            let cand = dir.join(format!("{name}.{ext}"));
            if cand.is_file() {
                return cand;
            }
        }
    }
    prog.to_path_buf()
}

/// On Windows a bare `codex` only finds `codex.exe`, but npm installs `codex.cmd`: the status command
/// then never ran and the plan stayed unknown. Resolve against the child's PATH (else ours).
fn resolve_program(program: &Path, env: &[(String, String)]) -> PathBuf {
    if !cfg!(windows) {
        return program.to_path_buf();
    }
    let path = env
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("PATH"))
        .map(|(_, v)| std::ffi::OsString::from(v))
        .or_else(|| std::env::var_os("PATH"))
        .unwrap_or_default();
    let pathext = env
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("PATHEXT"))
        .map(|(_, v)| v.clone())
        .or_else(|| std::env::var("PATHEXT").ok());
    let exts = sequence_core::detect::pathext_exts(pathext.as_deref());
    let exts: Vec<&str> = exts.iter().map(String::as_str).collect();
    resolve_in(program, &path, &exts)
}

fn command(program: &Path, args: &[&str], env: &[(String, String)]) -> Command {
    let mut c = Command::new(resolve_program(program, env));
    sequence_core::process::hide_console(&mut c);
    c.args(args);
    for v in seq_providers::HOME_VARS {
        c.env_remove(v);
    }
    c.envs(env.iter().map(|(k, v)| (k, v)));
    c
}

/// Collect a child pipe on a thread so the caller can enforce a timeout.
fn drain(p: Option<impl std::io::Read + Send + 'static>) -> std::sync::mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = vec![];
        if let Some(mut p) = p {
            let _ = std::io::Read::read_to_end(&mut p, &mut buf);
        }
        let _ = tx.send(buf);
    });
    rx
}

/// How long a CLI's own status command may take: a cold start on Windows (the CLI's runtime read through the virus
/// scan) takes seconds, and a read cut short falls back to the login file, which some sign-ins never write.
pub const STATUS_CAP: Duration = Duration::from_secs(15);

/// Run a status command with a `cap`: (success, stdout + stderr). `None` when it cannot be run or runs past `cap`.
fn run_status(
    program: &Path,
    args: &[&str],
    env: &[(String, String)],
    cap: Duration,
) -> Option<(bool, String)> {
    let mut cmd = command(program, args, env);
    sequence_core::process::hide_console(&mut cmd);
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let (out, err) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let start = Instant::now();
    loop {
        if let Ok(Some(s)) = child.try_wait() {
            let t = Duration::from_secs(1);
            let mut text =
                String::from_utf8_lossy(&out.recv_timeout(t).unwrap_or_default()).to_string();
            text.push_str(&String::from_utf8_lossy(
                &err.recv_timeout(t).unwrap_or_default(),
            ));
            return Some((s.success(), text));
        }
        if start.elapsed() > cap {
            let _ = child.kill();
            let _ = child.wait(); // reap it: a killed child nobody waits for stays a zombie
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// First JSON object in a CLI's output.
fn first_json(text: &str) -> Option<serde_json::Value> {
    let i = text.find('{')?;
    let j = text.rfind('}')?;
    crate::json_from_str(text.get(i..=j)?).ok()
}

/// The Codex CLI's own account status: `codex app-server` JSON-RPC `account/read` (5 s cap).
/// Returns the `result` object.
fn codex_account_read(program: &Path, env: &[(String, String)]) -> Option<serde_json::Value> {
    use std::io::{BufRead, Write};
    let mut cmd = command(program, &["app-server"], env);
    sequence_core::process::hide_console(&mut cmd);
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    let stdout = child.stdout.take()?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(stdout)
            .lines()
            .map_while(|l| l.ok())
        {
            if let Ok(v) = crate::json_from_str::<serde_json::Value>(&line) {
                if v["id"] == 2 {
                    let _ = tx.send(v);
                    return;
                }
            }
        }
    });
    let msgs = [
        serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientInfo":{"name":"sequence","version":env!("CARGO_PKG_VERSION")}}}),
        serde_json::json!({"jsonrpc":"2.0","method":"initialized"}),
        serde_json::json!({"jsonrpc":"2.0","id":2,"method":"account/read","params":{"refreshToken":false}}),
    ];
    for m in msgs {
        let _ = writeln!(stdin, "{m}");
    }
    let _ = stdin.flush();
    let r = rx.recv_timeout(Duration::from_secs(5)).ok();
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    r.and_then(|v| v.get("result").cloned())
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    /// The Terminal.app sign-in line: the person's own shell drops the providers' home vars, the
    /// account's env prefixes the command, and a path or value with a space is quoted once.
    #[test]
    fn the_macos_login_line_unsets_homes_and_quotes() {
        use super::{login_word, macos_login_line};
        assert_eq!(login_word("claude"), "claude");
        assert_eq!(
            login_word("/Applications/Claude Code.app/claude"),
            "'/Applications/Claude Code.app/claude'"
        );
        assert_eq!(login_word("it's"), "'it'\\''s'");
        let line = macos_login_line(
            &[
                "/Applications/Claude Code.app/claude".into(),
                "auth".into(),
                "login".into(),
            ],
            &[("CLAUDE_CONFIG_DIR".into(), "/tmp/a home".into())],
        );
        assert!(
            line.starts_with("unset CLAUDE_CONFIG_DIR; unset CODEX_HOME;"),
            "{line}"
        );
        assert!(
            line.contains(
                "CLAUDE_CONFIG_DIR='/tmp/a home' '/Applications/Claude Code.app/claude' auth login"
            ),
            "{line}"
        );
    }
}

// Reviewer test for PR 1254 (#1034), C11: a key account's sign-in must not put the key on a process's argv.
// Appended to crates/seq-accounts/src/lib.rs in the throwaway review checkout (macos_login_line is private).
// In-memory store only; nothing is spawned (Accounts::login only builds the flow).
#[cfg(all(test, target_os = "macos"))]
mod rev1254 {
    use super::*;

    const KEY: &str = "placeholder-not-a-key-1254-argv";

    #[test]
    fn a_key_accounts_sign_in_line_never_carries_the_key() {
        let d = std::env::temp_dir().join(format!("rev1254-argv-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::env::set_var("SEQUENCE_DEBUG_PROFILE", d.join("profile"));
        let s = Accounts::open(d.join("data"), d.join("home"))
            .unwrap()
            .with_store(Box::new(seq_vault::MemStore::default()));
        let a = s.add_key("claude", "Key", Key::from(KEY)).unwrap();
        let flow = s.login(&a.id, "/x/claude").unwrap();
        let LoginFlow::Pty { argv, env } = &flow;
        assert!(
            argv.iter().all(|x| !x.contains(KEY)),
            "control: the CLI's own argv is clean"
        );
        // What launch_login hands osascript as its `-e` argument (and Terminal types into the person's shell).
        let line = macos_login_line(argv, env);
        let _ = std::fs::remove_dir_all(&d);
        assert!(
            !line.contains(KEY),
            "the key is on osascript's argv and typed into Terminal"
        );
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
pub(crate) fn json_from_str<T: serde::de::DeserializeOwned>(s: &str) -> serde_json::Result<T> {
    serde_json::from_value(serde_json::from_slice(s.as_bytes())?)
}
