//! Provider sessions for agent CLIs. Sequence never handles plan credentials: every driver spawns the
//! vendor CLI as a child process with an account's config dir in its env, and the CLI reads its own
//! login. No function in this crate returns, reads or stores a credential (see `crates/seq-guards/tests/tos_lint.rs`).
//!
//! Three transports implement [`Session`]: Claude Code bidirectional stream-json ([`claude`]),
//! Codex app-server JSON-RPC ([`codex`]) and the Agent Client Protocol ([`acp`]).
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tokio::sync::mpsc;
use zeroize::Zeroize as _;

pub use local::{local_models, LocalModels};
pub use sequence_core::approval::Decision;
pub use sequence_core::{AgentEvent, ExitTermination};

/// What a session's reader sends when its process closed its output: no `done` will follow. Only the failover driver
/// reads it (an app or a test that does not drive the turn through it sees one extra event after the last).
pub(crate) fn exited() -> AgentEvent {
    AgentEvent::Exit {
        code: None,
        duration_ms: 0,
        stderr_tail: String::new(),
        termination: Some(ExitTermination::Unexpected),
    }
}

pub mod acp;
pub mod brief;
pub mod claude;
pub mod codex;
pub mod embed_ollama;
pub mod embed_setup;
pub mod failover;
pub mod local;
pub mod models;
pub mod modes;
pub mod ollama_summary;
pub mod pi;
pub mod probe;
mod proc;
pub mod registry;
pub mod status;
#[cfg(feature = "test-support")]
pub mod test_support;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("spawn failed: {0}")]
    Spawn(#[from] std::io::Error),
    #[error("protocol: {0}")]
    Protocol(String),
    #[error("timed out waiting for {0}")]
    Timeout(&'static str),
    #[error("session closed")]
    Closed,
    #[error("unknown request id {0}")]
    UnknownRequest(String),
    /// The run's folder holds Sequence's own settings ([`sequence_core::runfolder`]): nothing was started.
    #[error("{0}")]
    Refused(String),
    /// The agent is not signed in: an ACP `session/new` answered with the protocol's auth-required error (-32000).
    /// Holds the agent's own words. The app offers the agent's sign-in for this error and no other.
    #[error("sign-in needed: {0}")]
    AuthRequired(String),
}
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    /// Whether the agent asked to be signed in before it can start (see [`Error::AuthRequired`]).
    pub fn is_auth_required(&self) -> bool {
        matches!(self, Error::AuthRequired(_))
    }
}

/// A run's environment variables, `(name, value)` pairs in order. A value may be an API key: every value is wiped
/// when this drops, and a clone is its own wiping copy (#959). Reads as the slice of pairs and has the plain list's
/// JSON shape. The wipe lives here, not on [`AccountEnv`], so `..AccountEnv::default()` literals keep compiling.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EnvVars(Vec<(String, String)>);

impl EnvVars {
    pub fn push(&mut self, var: (String, String)) {
        self.0.push(var);
    }

    /// Whether a variable called `name` is set.
    pub fn has(&self, name: &str) -> bool {
        self.0.iter().any(|(n, _)| n == name)
    }
}

impl Drop for EnvVars {
    fn drop(&mut self) {
        for (_, value) in self.0.iter_mut() {
            value.zeroize();
        }
    }
}

impl std::fmt::Debug for EnvVars {
    /// The names only: a value may be a key.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.0.iter().map(|(name, _)| name))
            .finish()
    }
}

impl std::ops::Deref for EnvVars {
    type Target = [(String, String)];
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for EnvVars {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl From<Vec<(String, String)>> for EnvVars {
    fn from(vars: Vec<(String, String)>) -> Self {
        EnvVars(vars)
    }
}

impl PartialEq<Vec<(String, String)>> for EnvVars {
    fn eq(&self, other: &Vec<(String, String)>) -> bool {
        &self.0 == other
    }
}

impl FromIterator<(String, String)> for EnvVars {
    fn from_iter<I: IntoIterator<Item = (String, String)>>(vars: I) -> Self {
        EnvVars(vars.into_iter().collect())
    }
}

impl Extend<(String, String)> for EnvVars {
    fn extend<I: IntoIterator<Item = (String, String)>>(&mut self, vars: I) {
        self.0.extend(vars);
    }
}

impl<'a> IntoIterator for &'a EnvVars {
    type Item = &'a (String, String);
    type IntoIter = std::slice::Iter<'a, (String, String)>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

/// An account's run environment. Same JSON shape as `seq_accounts::RunEnv` (docs/CORE-API.md),
/// so the accounts crate plugs straight in. `env` is applied verbatim; inherited copies of the
/// config-dir variables are removed first so the parent's login can never leak into a run.
#[derive(Clone, Default, PartialEq, Deserialize)]
pub struct AccountEnv {
    pub account_id: String,
    pub provider: String,
    pub config_dir: PathBuf,
    pub env: EnvVars,
}

impl std::fmt::Debug for AccountEnv {
    /// The variables' names only ([`EnvVars`]): a value may be a key.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountEnv")
            .field("account_id", &self.account_id)
            .field("provider", &self.provider)
            .field("config_dir", &self.config_dir)
            .field("env", &self.env)
            .finish()
    }
}

impl Serialize for AccountEnv {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Safe<'a> {
            account_id: &'a str,
            provider: &'a str,
            config_dir: &'a std::path::Path,
            env: Vec<(&'a str, &'a str)>,
        }
        Safe {
            account_id: &self.account_id,
            provider: &self.provider,
            config_dir: &self.config_dir,
            env: self
                .env
                .iter()
                .filter(|(k, _)| !is_run_token_key(k))
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect(),
        }
        .serialize(serializer)
    }
}

fn redacted_env(env: &[(String, String)]) -> Vec<(&str, &str)> {
    env.iter()
        .map(|(key, value)| {
            (
                key.as_str(),
                if is_run_token_key(key) {
                    "[REDACTED]"
                } else {
                    value.as_str()
                },
            )
        })
        .collect()
}

pub(crate) fn is_run_token_key(key: &str) -> bool {
    key.eq_ignore_ascii_case("SEQ_RUN_TOKEN")
}

/// Variables that select a CLI's config home or credential storage mode. Always cleared before `AccountEnv::env` is applied.
pub const HOME_VARS: &[&str] = &[
    "CLAUDE_CONFIG_DIR",
    "CODEX_HOME",
    "GEMINI_CLI_HOME",
    "GEMINI_HOME",
    "GROK_HOME",
    "AGY_ACP_FORCE_FILE_STORAGE",
    "PI_CODING_AGENT_DIR",
];

/// Receives each raw Claude stream-json `rate_limit_event` line (for seq-usage's
/// `ingest_claude_live`). Kept as a callback so this crate stays free of storage.
#[derive(Clone)]
pub struct LimitSink(pub std::sync::Arc<dyn Fn(&str) + Send + Sync>);
impl std::fmt::Debug for LimitSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LimitSink")
    }
}

/// Receives the MCP servers the session's own init line says it loaded, once per session start
/// (Claude's `system/init` `mcp_servers`): names and states only, for the account's record (ticket
/// #568). Kept as a callback so this crate stays free of storage, as [`LimitSink`].
#[derive(Clone)]
pub struct BroughtSink(
    pub std::sync::Arc<dyn Fn(Vec<sequence_core::connectors::BroughtServer>) + Send + Sync>,
);
impl std::fmt::Debug for BroughtSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BroughtSink")
    }
}

/// The where-you-are block of the run's thread (the workspace contract, `whereami::where_you_are`),
/// read fresh at each prompt so a card that changed reaches the agent. Kept as a callback so this
/// crate stays free of storage, as [`LimitSink`].
pub type WhereBlock = std::sync::Arc<dyn Fn() -> Option<String> + Send + Sync>;

/// A stdio MCP server handed to the agent at session start (ACP `NewSessionRequest.mcpServers`),
/// e.g. `seqd mcp --socket S --run R` so the agent gets the delegate and memory tools.
#[derive(Clone, PartialEq)]
pub struct McpServerSpec {
    pub name: String,
    pub command: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

impl std::fmt::Debug for McpServerSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpServerSpec")
            .field("name", &self.name)
            .field("command", &self.command)
            .field("args", &self.args)
            .field("env", &redacted_env(&self.env))
            .finish()
    }
}

#[derive(Clone)]
pub struct SessionSpec {
    pub program: PathBuf,
    /// Extra arguments (model, effort). Transport flags are added by the driver.
    pub args: Vec<String>,
    /// The person's own arguments for this provider (Settings, Providers, "Launch arguments"; T3 Code's), added after
    /// every other argument on each spawn of a session, except a friend's run's ([`SessionSpec::asks`]). Checked by
    /// [`launch_args`] when saved.
    pub launch_args: Vec<String>,
    /// The folder the agent works in. Empty only for a friend's run ([`Self::asks`]) with no folder of its own, which
    /// then works in an empty one of its own ([`claude::FriendHome::work`]).
    pub cwd: PathBuf,
    pub account: AccountEnv,
    /// Resume this provider session instead of starting a new one.
    pub resume: Option<String>,
    /// Claude only: `--settings` JSON passed on every spawn (seq-usage `statusline_settings`), so the
    /// statusline reports `rate_limits` to `seqd statusline`. The CLI's settings files are untouched.
    pub settings: Option<String>,
    /// Claude only: where `rate_limit_event` lines go.
    pub limit_sink: Option<LimitSink>,
    /// Claude only: where the session's own server list goes when its init line is read (#568).
    pub brought_sink: Option<BroughtSink>,
    /// MCP servers the agent gets at session start: ACP `session/new` `mcpServers`, Codex `thread/start`
    /// `config` (`mcp_servers.<name>`). Claude takes its own through `args` (`--mcp-config`).
    pub mcp_servers: Vec<McpServerSpec>,
    /// Load only `mcp_servers` (Settings > Connectors, "Use only Nova's list"): Codex gets the whole `mcp_servers`
    /// table replaced instead of keys added next to the person's own; Claude takes `--strict-mcp-config` in `args`.
    /// ACP agents have no such switch: their own servers still load.
    pub mcp_strict: bool,
    /// A friend's run (a peer's prompt on this person's agent): the agent starts in its own asking mode and each ask
    /// reaches the person. Off, the run is full auto: Nova adds no permission layer, and the agent runs on its own
    /// settings with nothing left to ask.
    pub asks: bool,
    /// The tools the run's setup (profile or teammate) allows. Claude denies the built-in tools outside it at the CLI
    /// ([`claude::setup_disallowed`]); Codex runs read-only when it names no write or shell tool. `None`: no limit.
    pub setup_tools: Option<Vec<String>>,
    /// The run is not a coding thread (`groupchat::routes_code`): it reads and never changes code. Claude is denied its
    /// shell and edit tools at the CLI ([`claude::CODE_TOOLS`]); Codex runs in its read-only sandbox.
    pub codes_elsewhere: bool,
    /// A one-shot that only answers in text (a title, a summary, facts): Claude starts with no tool at all and no MCP
    /// server (`--tools=`, `--strict-mcp-config`). Other agents keep what [`Self::codes_elsewhere`] gives them.
    pub text_only: bool,
    /// One-shot review. Ask the provider to leave no resumable transcript.
    pub ephemeral: bool,
    /// Opaque resources that must remain alive for the provider session (for example a private
    /// MCP config file used again by Claude when it forks).
    pub keepalive: Vec<std::sync::Arc<dyn std::any::Any + Send + Sync>>,
    /// ACP only (W6): the run's where-you-are block, read again at each prompt — the session gets the
    /// stable rules and the card once, then the card alone when a fresh read changed it. `None` and
    /// the other transports add nothing to their prompts.
    pub where_block: Option<WhereBlock>,
    /// What the agent is told about Nova, where it is and which tools it has (`seq_mcp::run_instructions`), for the
    /// drivers with no MCP-instructions channel: Codex sends the whole text as `developerInstructions` on `thread/start`
    /// and `thread/resume`; an ACP agent sends the stable part in the first prompt of a session it did not resume, with
    /// the rules and card in `where_block`. Claude reads the same text from the `seq` server and ignores this.
    pub instructions: Option<String>,
    /// Explicit permission mode for this run (`AccessLevel::id`, or a provider word such as "Full access" / "Bypass").
    /// `None` / omitted keeps legacy behaviour driven by [`Self::asks`] and [`Self::codes_elsewhere`], so every caller
    /// that does not set this field stays unchanged. No-ask modes (Full access / Bypass and equivalents) are refused
    /// outside an isolated git worktree ([`refusal_for`], [`is_isolated_worktree`]).
    pub permission_mode: Option<String>,
}

impl std::fmt::Debug for SessionSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionSpec")
            .field("program", &self.program)
            .field("args", &self.args)
            .field("launch_args", &self.launch_args)
            .field("cwd", &self.cwd)
            .field("account", &self.account)
            .field("resume", &self.resume)
            .field("settings", &self.settings)
            .field("limit_sink", &self.limit_sink)
            .field("brought_sink", &self.brought_sink.is_some())
            .field("mcp_servers", &self.mcp_servers)
            .field("mcp_strict", &self.mcp_strict)
            .field("asks", &self.asks)
            .field("codes_elsewhere", &self.codes_elsewhere)
            .field("text_only", &self.text_only)
            .field(
                "keepalive",
                &format_args!("{} retained resources", self.keepalive.len()),
            )
            .field("where_block", &self.where_block.is_some())
            .field("instructions", &self.instructions.as_ref().map(String::len))
            .field("permission_mode", &self.permission_mode)
            .finish()
    }
}

/// The most launch arguments a provider takes, and the longest one.
pub const LAUNCH_ARGS_MAX: usize = 16;
pub const LAUNCH_ARG_LEN: usize = 256;

/// `text` as a provider's launch arguments: split on whitespace (no shell, no quoting), at most [`LAUNCH_ARGS_MAX`]
/// of at most [`LAUNCH_ARG_LEN`] characters each, with no control characters. Blank is none.
pub fn launch_args(text: &str) -> std::result::Result<Vec<String>, String> {
    let args: Vec<String> = text.split_whitespace().map(str::to_string).collect();
    if args.len() > LAUNCH_ARGS_MAX {
        return Err(format!("At most {LAUNCH_ARGS_MAX} arguments."));
    }
    for a in &args {
        if a.chars().count() > LAUNCH_ARG_LEN || a.chars().any(char::is_control) {
            return Err(format!("{a} is not an argument Sequence can pass on."));
        }
    }
    Ok(args)
}

impl SessionSpec {
    pub fn new(program: impl Into<PathBuf>, account: AccountEnv) -> Self {
        SessionSpec {
            program: program.into(),
            args: vec![],
            launch_args: vec![],
            cwd: std::env::current_dir().unwrap_or_else(|_| "/".into()),
            account,
            resume: None,
            settings: None,
            limit_sink: None,
            brought_sink: None,
            mcp_servers: vec![],
            mcp_strict: false,
            asks: false,
            setup_tools: None,
            codes_elsewhere: false,
            text_only: false,
            ephemeral: false,
            keepalive: vec![],
            where_block: None,
            instructions: None,
            permission_mode: None,
        }
    }
}

/// Parsed [`SessionSpec::permission_mode`]. Unknown strings parse to `None` so callers fail closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionMode {
    /// Full access / Bypass (worktree-only when opted in).
    FullAccess,
    /// Auto mode (enforced by Claude Code).
    Auto,
    /// Accept edits (enforced by Claude Code).
    AcceptEdits,
    /// Plan mode (enforced by Claude Code).
    Plan,
    /// Read-only sandbox (enforced by Codex).
    ReadOnly,
    /// Ask / default prompting mode (enforced by Claude Code).
    Ask,
}

impl PermissionMode {
    /// Parse a permission mode id or provider label. Returns `None` for any unknown string.
    pub fn parse(mode: &str) -> Option<Self> {
        let m = mode.trim();
        if m.eq_ignore_ascii_case(FULL_ACCESS.id)
            || m.eq_ignore_ascii_case(FULL_ACCESS.word)
            || m.eq_ignore_ascii_case("bypass")
            || m.eq_ignore_ascii_case("bypassPermissions")
        {
            Some(Self::FullAccess)
        } else if m.eq_ignore_ascii_case(AUTO.id) || m.eq_ignore_ascii_case(AUTO.word) {
            Some(Self::Auto)
        } else if m.eq_ignore_ascii_case(ACCEPT_EDITS.id)
            || m.eq_ignore_ascii_case(ACCEPT_EDITS.word)
            || m.eq_ignore_ascii_case("acceptEdits")
        {
            Some(Self::AcceptEdits)
        } else if m.eq_ignore_ascii_case(PLAN.id) || m.eq_ignore_ascii_case(PLAN.word) {
            Some(Self::Plan)
        } else if m.eq_ignore_ascii_case(READ_ONLY.id)
            || m.eq_ignore_ascii_case(READ_ONLY.word)
            || m.eq_ignore_ascii_case("readonly")
        {
            Some(Self::ReadOnly)
        } else if m.eq_ignore_ascii_case("ask") || m.eq_ignore_ascii_case("default") {
            Some(Self::Ask)
        } else {
            None
        }
    }
}

/// Whether `mode` is a no-ask bypass / full-access level that may run only in an isolated git worktree.
pub fn is_worktree_only_mode(mode: &str) -> bool {
    PermissionMode::parse(mode) == Some(PermissionMode::FullAccess)
}

/// Whether `dir` is (or sits under) a linked git worktree: the nearest `.git` entry is a `gitdir:` file
/// pointing into a `worktrees/<name>` directory. A main checkout (`.git` directory) or a git submodule
/// (`gitdir: .../.git/modules/<name>`) is never treated as isolated, so no-ask modes fail closed there.
pub fn is_isolated_worktree(dir: &std::path::Path) -> bool {
    let Some(root) = dir.ancestors().find(|d| d.join(".git").exists()) else {
        return false;
    };
    let Ok(text) = std::fs::read_to_string(root.join(".git")) else {
        return false;
    };
    let Some(rest) = text.trim_start().strip_prefix("gitdir:") else {
        return false;
    };
    let target = rest.lines().next().unwrap_or("").trim();
    let parts: Vec<&str> = target.split(['/', '\\']).collect();
    parts
        .windows(2)
        .any(|w| w[0] == "worktrees" && !w[1].is_empty())
}

#[cfg(test)]
mod secret_debug_tests {
    use super::*;

    /// Changed contract (Dec 4, full auto: each agent runs on its own permissions). Launch arguments split on whitespace
    /// with no shell; too many, too long and control characters are refused. A provider's own approval or sandbox flags
    /// pass: they are the person's setting for their agent. Was launch_args_take_plain_flags_and_refuse_approval_bypasses.
    #[test]
    fn launch_args_take_plain_flags_and_refuse_control_characters() {
        assert_eq!(
            launch_args("  --profile  work ").unwrap(),
            vec!["--profile", "work"]
        );
        assert!(launch_args("").unwrap().is_empty() && launch_args("   ").unwrap().is_empty());
        for own in [
            "--dangerously-skip-permissions",
            "--yolo",
            "--sandbox danger-full-access",
        ] {
            assert!(launch_args(own).is_ok(), "{own:?} passes");
        }
        assert!(launch_args("a\u{7}b").is_err());
        assert!(launch_args(&"-x ".repeat(LAUNCH_ARGS_MAX + 1)).is_err());
        assert!(launch_args(&"x".repeat(LAUNCH_ARG_LEN + 1)).is_err());
    }

    #[test]
    fn run_token_is_redacted_from_debug_and_account_serialization() {
        let mut spec = SessionSpec::new("provider", AccountEnv::default());
        spec.account
            .env
            .push(("SEQ_RUN_TOKEN".into(), "do-not-leak".into()));
        spec.mcp_servers.push(McpServerSpec {
            name: "seq".into(),
            command: "seqd".into(),
            args: vec![],
            env: vec![("SEQ_RUN_TOKEN".into(), "do-not-leak".into())],
        });
        let debug = format!("{spec:?}");
        assert!(!debug.contains("do-not-leak"));
        assert!(debug.contains("[REDACTED]"));
        let json = crate::json_to_string(&spec.account).unwrap();
        assert!(!json.contains("do-not-leak"));
        assert!(!json.contains("SEQ_RUN_TOKEN"));
    }

    #[test]
    fn every_provider_launcher_filters_case_insensitive_run_token_names() {
        assert!(is_run_token_key("SEQ_RUN_TOKEN"));
        assert!(is_run_token_key("seq_run_token"));
        assert!(is_run_token_key("Seq_Run_Token"));
        assert!(!is_run_token_key("OTHER_TOKEN"));
    }
}

/// One live conversation with an agent CLI.
#[async_trait]
pub trait Session: Send {
    /// Provider session or thread id, once known.
    fn id(&self) -> Option<String>;
    /// Normalized events (text, steps, approvals, usage, done). Approvals arrive as
    /// `AgentEvent::Approval { id, .. }`; answer them with [`Session::respond`].
    fn events(&mut self) -> &mut mpsc::Receiver<AgentEvent>;
    /// Start a turn.
    async fn prompt(&mut self, text: &str) -> Result<()>;
    /// Start a turn with `text` exactly as written: the agent's own command (`/review`), which it runs only when its
    /// prompt starts with it. Whatever the driver puts in front of a prompt stays owed to the next one.
    async fn prompt_as_written(&mut self, text: &str) -> Result<()> {
        self.prompt(text).await
    }
    /// Add guidance to the running turn (Codex `turn/steer`; Claude queues a user line;
    /// ACP has no steer, so it cancels and re-prompts).
    async fn steer(&mut self, text: &str) -> Result<()>;
    /// Stop the running turn, keep the session.
    async fn interrupt(&mut self) -> Result<()>;
    /// Answer a pending approval.
    async fn respond(&mut self, approval_id: &str, decision: Decision) -> Result<()>;
    /// [`respond`](Self::respond), with what the agent is told when the call is denied (`message`, instead of the
    /// driver's own "rejected"): how to carry on when nobody could answer. A protocol with no room for it ignores it.
    async fn respond_with(
        &mut self,
        approval_id: &str,
        decision: Decision,
        message: Option<&str>,
    ) -> Result<()> {
        let _ = message;
        self.respond(approval_id, decision).await
    }
    /// Branch the conversation. The session continues on the new branch and returns its id;
    /// the original stays resumable by its old id.
    async fn fork(&mut self) -> Result<String>;
    /// Kill the child process tree.
    async fn close(&mut self);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    ClaudeStreamJson,
    CodexAppServer,
    PiRpc,
    Acp,
}

/// How to sign in: always the CLI's own flow, run by the UI in a PTY pane.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LoginFlow {
    Pty { argv: Vec<String>, env: EnvVars },
}

/// The login command for a provider. Delegates to the vendor CLI; returns no secret.
pub fn login_flow(program: &str, account: &AccountEnv) -> LoginFlow {
    let argv = match account.provider.as_str() {
        // `claude auth login` (claude 2.1.296: `claude auth --help` lists `login`); not `claude /login`.
        "claude" => vec![program.into(), "auth".into(), "login".into()],
        "codex" => vec![program.into(), "login".into()],
        // xAI CLI reference (docs.x.ai/build/cli/reference): `grok login`; no status command is documented.
        "grok" => vec![program.into(), "login".into()],
        "cursor" => vec![program.into(), "login".into()],
        "opencode" => vec![program.into(), "auth".into(), "login".into()],
        // agy 1.5: `agy acp --login` prints a Google link and reads the code the page shows (T3 Code's
        // `AntigravityAuth`), saving the sign-in where that account's ACP runs read it.
        "antigravity" => vec![program.into(), "acp".into(), "--login".into()],
        _ => {
            let mut argv = vec![program.into()];
            if let Some(args) = sequence_core::providers::registry()
                .provider(&account.provider)
                .and_then(|p| p.login_args())
            {
                argv.extend(args.iter().cloned());
            }
            argv
        }
    };
    LoginFlow::Pty {
        argv,
        env: account.env.clone(),
    }
}

/// The sign-in flow a "Sign in" launches for an account: the first method an ACP agent advertised
/// at `initialize` (a `terminal` method's own argv and env; an `agent` method is the provider's
/// default login command), else the provider's default. A provider with no ACP args spawns nothing;
/// an agent that cannot answer `initialize` fails like the sign-in it would have led to.
pub async fn preferred_login_flow(
    program: &std::path::Path,
    account: &AccountEnv,
    cwd: &std::path::Path,
) -> Result<LoginFlow> {
    let default = login_flow(&program.to_string_lossy(), account);
    let Some(args) = acp_args(&account.provider) else {
        return Ok(default);
    };
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    Ok(models::discover_acp_auth(program, &args, account, cwd)
        .await?
        .into_iter()
        .next()
        .map(|m| m.flow)
        .unwrap_or(default))
}

/// One access level an agent's CLI has, as the model picker offers it: the id Sequence keeps for the agent, its words,
/// and the approval mode the hub judges the run's calls by. No level reaches the CLI: every run is full auto
/// ([`SessionSpec::asks`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccessLevel {
    pub id: &'static str,
    pub word: &'static str,
    pub mode: sequence_core::approval::Mode,
}

impl AccessLevel {
    const fn new(
        id: &'static str,
        word: &'static str,
        mode: sequence_core::approval::Mode,
    ) -> Self {
        AccessLevel { id, word, mode }
    }
}

/// The three levels every agent's runs are judged in, kept under the approval modes' own names.
pub const FULL_ACCESS: AccessLevel =
    AccessLevel::new("skip", "Full access", sequence_core::approval::Mode::Skip);
pub const AUTO: AccessLevel = AccessLevel::new("auto", "Auto", sequence_core::approval::Mode::Auto);
pub const ACCEPT_EDITS: AccessLevel = AccessLevel::new(
    "edits",
    "Accept edits",
    sequence_core::approval::Mode::Edits,
);
/// What compacts a thread's context: Claude Code's own slash command, which a Codex session sends as the app-server's
/// `thread/compact/start` ([`compacts`]).
pub const COMPACT: &str = "/compact";

/// Whether `provider`'s CLI compacts the session it holds: Claude Code (`/compact`) and Codex (`thread/compact/start`).
pub fn compacts(provider: &str) -> bool {
    matches!(provider, "claude" | "codex")
}

/// Claude Code's own names for where it compacts by itself (code.claude.com/docs/en/env-vars): the share of its
/// auto-compact window, that window when it is not the model's, and the switch that turns it off.
pub const CLAUDE_COMPACT_PCT: &str = "CLAUDE_AUTOCOMPACT_PCT_OVERRIDE";
pub const CLAUDE_COMPACT_WINDOW: &str = "CLAUDE_CODE_AUTO_COMPACT_WINDOW";
pub const CLAUDE_COMPACT_OFF: &str = "DISABLE_AUTO_COMPACT";
/// What Claude Code keeps free under its window before it compacts: its docs' two examples (a 400K window compacts at
/// about 367K, a 1M window at about 967K) both stand this far under the window.
pub const CLAUDE_COMPACT_RESERVE: u64 = 33_000;
/// Codex's own name, in its config.toml, for the tokens it compacts at (its config reference; unset, its source
/// takes nine tenths of the window, and never lets a set limit pass that).
pub const CODEX_COMPACT_LIMIT: &str = "model_auto_compact_token_limit";

/// The tokens at which `provider`'s CLI compacts a session by itself, in the `window` it reported. `None`: a CLI that
/// does not ([`compacts`]), one with it turned off, or a window too small to say. `set` reads one of the CLI's own
/// settings by its name (the constants above), as the person set it; nothing set is the CLI's default.
pub fn compact_at(
    provider: &str,
    window: u64,
    set: &dyn Fn(&str) -> Option<String>,
) -> Option<u64> {
    let number = |key: &str| {
        set(key)
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|n| *n > 0)
    };
    let at = match provider {
        "claude" => {
            if set(CLAUDE_COMPACT_OFF).is_some_and(|v| matches!(v.trim(), "1" | "true")) {
                return None;
            }
            let room = number(CLAUDE_COMPACT_WINDOW).map_or(window, |w| w.min(window));
            let default = room.checked_sub(CLAUDE_COMPACT_RESERVE)?;
            // A share past the default stops at the default, as the CLI's docs say.
            number(CLAUDE_COMPACT_PCT)
                .filter(|p| *p <= 100)
                .map_or(default, |p| (room * p / 100).min(default))
        }
        "codex" => {
            let default = window * 9 / 10;
            number(CODEX_COMPACT_LIMIT).map_or(default, |n| n.min(default))
        }
        _ => return None,
    };
    (at > 0).then_some(at)
}

/// Claude Code's plan mode: it reads and plans, and asks before it leaves the plan.
pub const PLAN: AccessLevel = AccessLevel::new("plan", "Plan", sequence_core::approval::Mode::Ask);
/// Codex's read-only sandbox: it reads, and asks before each edit or command.
pub const READ_ONLY: AccessLevel =
    AccessLevel::new("read-only", "Read only", sequence_core::approval::Mode::Ask);

/// The levels agent `provider`'s CLI has, widest first: Claude Code's add its plan mode; Codex's are its own three
/// presets (no Accept edits); Pi has no permission system, so Full access alone; an ACP agent's runs are judged by the
/// hub through the agent's permission requests, in the three.
pub fn access_levels(provider: &str) -> &'static [AccessLevel] {
    match transport_for(provider) {
        Transport::ClaudeStreamJson => &[FULL_ACCESS, AUTO, ACCEPT_EDITS, PLAN],
        Transport::CodexAppServer => &[FULL_ACCESS, AUTO, READ_ONLY],
        Transport::PiRpc => &[FULL_ACCESS],
        Transport::Acp => &[FULL_ACCESS, AUTO, ACCEPT_EDITS],
    }
}

/// The level a run of `provider` in `mode` takes: the `kept` one while it is the mode's, else the mode's own of the
/// three. `None`: the agent has no level for the mode (Ask, the floor a setting or a Pilot holds).
pub fn run_access(
    provider: &str,
    mode: sequence_core::approval::Mode,
    kept: Option<&str>,
) -> Option<&'static AccessLevel> {
    let levels = access_levels(provider);
    levels
        .iter()
        .find(|l| Some(l.id) == kept && l.mode == mode)
        .or_else(|| {
            levels
                .iter()
                .find(|l| l.mode == mode && [FULL_ACCESS, AUTO, ACCEPT_EDITS].contains(l))
        })
}

/// Which transport each provider uses by default.
pub fn transport_for(provider: &str) -> Transport {
    match provider {
        "claude" => Transport::ClaudeStreamJson,
        "codex" => Transport::CodexAppServer,
        "pi" => Transport::PiRpc,
        _ => Transport::Acp,
    }
}

/// The arguments that start an agent CLI as an ACP server, from its `providers.json` row (Gemini CLI
/// `--experimental-acp`, OpenCode `acp`). `None` for an agent whose row carries none.
pub fn acp_args(provider: &str) -> Option<&'static [String]> {
    acp_args_in(sequence_core::providers::registry(), provider)
}

/// A run's speed ask travels in [`SessionSpec::args`] as `seq-speed=<id>`, one of the ids the model advertises
/// ([`sequence_core::providers::Model::speeds`]). The Claude driver turns it into `fastMode` in its `--settings`, the
/// Codex driver into `serviceTier` on `thread/start`; no CLI ever sees it as an argument (`proc::spawn_with`).
// '=' is not allowed by safe_model_id, so a model can never opt a turn into a paid tier.
pub const SPEED_MARK: &str = "seq-speed=";

/// The argument that asks a run for speed `id`.
pub fn speed_arg(id: &str) -> String {
    format!("{SPEED_MARK}{id}")
}

/// The speed `args` ask for, if any.
pub fn speed_ask(args: &[String]) -> Option<&str> {
    args.iter()
        .find_map(|a| a.strip_prefix(SPEED_MARK))
        .filter(|s| !s.is_empty())
}

/// The arguments an agent's session starts with: an ACP agent's own ACP switch ([`acp_args`], Gemini CLI
/// `--experimental-acp`, `devin acp`) first, then `extra` (model and effort flags). Every path that starts a session
/// (the app, `seqd brief` and its helpers) uses this, so none starts an ACP agent as its terminal UI.
pub fn start_args(agent: &str, extra: Vec<String>) -> Vec<String> {
    let mut args: Vec<String> = acp_args(agent).unwrap_or_default().to_vec();
    args.extend(extra);
    args
}

/// [`acp_args`] over a given registry: a test adds a row and asks again, nothing else changes.
pub fn acp_args_in<'a>(
    reg: &'a sequence_core::providers::Registry,
    provider: &str,
) -> Option<&'a [String]> {
    reg.provider(provider).and_then(|p| p.acp_args())
}

/// Whether Sequence can run this agent in a chat: Claude and Codex over their own protocols, and the ACP agents it knows
/// how to start ([`acp_args`]). Anything else is refused, never run as something it is not.
pub fn chat_runnable(provider: &str) -> bool {
    chat_runnable_in(sequence_core::providers::registry(), provider)
}

/// [`chat_runnable`] over a given registry.
pub fn chat_runnable_in(reg: &sequence_core::providers::Registry, provider: &str) -> bool {
    transport_for(provider) != Transport::Acp || acp_args_in(reg, provider).is_some()
}

/// Why an agent cannot keep this run inside its limits itself, so it is refused before it starts (fail closed). Pi has
/// no permission prompts, so it can run neither a friend's prompt (every call must ask the person) nor a run that only
/// reads. Codex cannot run a friend's prompt: it loads the person's exec-policy allow rules, hooks and approvals
/// reviewer from their config home, which would answer a friend's calls unasked, and a clean home would need its
/// sign-in copied, which Nova never does (AGENTS.md "Vendor terms"). An ACP agent runs on its own settings, which may approve or
/// read anywhere, so it is refused a friend's prompt too. A friend's runs are Claude's, which drops every setting of the
/// person's ([`claude::transport_args_for`]).
pub fn refusal_for(spec: &SessionSpec) -> Option<&'static str> {
    let transport = transport_for(&spec.account.provider);
    // An ACP agent's mode is one of its own advertised ids (`modes::provider_modes`), which the agent enforces itself.
    let acp_mode = transport == Transport::Acp
        && spec
            .permission_mode
            .as_deref()
            .is_some_and(|m| !m.trim().is_empty());
    if let Some(raw) = spec.permission_mode.as_deref().filter(|_| !acp_mode) {
        let Some(mode) = PermissionMode::parse(raw) else {
            return Some(
                "Unknown permission mode. Pick a supported permission mode for this agent.",
            );
        };
        if mode == PermissionMode::FullAccess {
            if !is_isolated_worktree(&spec.cwd) {
                return Some(
                    "Full access and Bypass run only in an isolated git worktree. Open the thread in a worktree, or pick \
another permission mode.",
                );
            }
        } else {
            let enforced = match transport {
                Transport::ClaudeStreamJson => matches!(
                    mode,
                    PermissionMode::Auto
                        | PermissionMode::AcceptEdits
                        | PermissionMode::Plan
                        | PermissionMode::Ask
                ),
                Transport::CodexAppServer => {
                    matches!(mode, PermissionMode::ReadOnly | PermissionMode::Auto)
                }
                Transport::PiRpc | Transport::Acp => false,
            };
            if !enforced {
                return Some(
                    "This agent does not enforce the requested permission mode, so the run did not start.",
                );
            }
        }
    }
    match transport {
        Transport::PiRpc if spec.asks => Some(
            "Pi has no permission prompts, so it cannot run a friend's prompt: every call of one must ask you. Pick \
Claude for this chat.",
        ),
        Transport::PiRpc if spec.codes_elsewhere => Some(
            "Pi has no permission prompts, so it cannot run a chat that only reads. Pick another agent, or run it in a \
coding thread.",
        ),
        Transport::CodexAppServer if spec.asks => Some(
            "Codex would run a friend's prompt under your own Codex rules and hooks, so it did not start. Pick Claude for \
this chat.",
        ),
        Transport::Acp if spec.asks => Some(
            "This agent runs on its own settings, which may approve a call without asking you, so a friend's prompt did \
not start on it. Pick Claude for this chat.",
        ),
        _ => None,
    }
}

/// Open a session with the provider's default transport.
/// Every agent CLI starts here and holds a machine-wide slot (ticket 1054, [`sequence_core::agent_slots`]) for as long
/// as its session lives: the one the caller put in `spec.keepalive` (with its thread and depth), else one taken here
/// at the deepest level, waiting for it when the machine is full. A run its agent cannot hold is refused first
/// ([`refusal_for`]).
pub async fn open(spec: SessionSpec) -> Result<Box<dyn Session>> {
    use sequence_core::agent_slots::{global, Slot};
    // Issue 1169: no agent of any provider starts in a folder that holds Sequence's own settings.
    // A friend's run with no folder (an empty `cwd`) gets an empty one of its own when its Claude session starts.
    if !(spec.asks && spec.cwd.as_os_str().is_empty()) {
        sequence_core::runfolder::check(&spec.cwd).map_err(Error::Refused)?;
    }
    if let Some(why) = refusal_for(&spec) {
        return Err(Error::Refused(why.into()));
    }
    let slot = match spec.keepalive.iter().find(|k| (**k).is::<Slot>()) {
        Some(slot) => slot.clone(),
        None => std::sync::Arc::new(global().acquire_unthreaded().await),
    };
    let inner: Box<dyn Session> = match transport_for(&spec.account.provider) {
        Transport::ClaudeStreamJson => Box::new(claude::ClaudeSession::start(spec).await?),
        Transport::CodexAppServer => Box::new(codex::CodexSession::start(spec).await?),
        Transport::PiRpc => Box::new(pi::PiSession::start(spec).await?),
        Transport::Acp => Box::new(acp::AcpSession::start(spec).await?),
    };
    Ok(Box::new(Slotted::new(inner, slot)))
}

/// A session and the slot its CLI holds. Its events pass through a task that frees the slot at the CLI's `Exit`
/// (ticket 1091): a handle kept after its CLI died no longer keeps the next turn waiting. The task reads the CLI's
/// events as they come into its own queue, so it sees the `Exit` though the caller reads nothing or dropped its
/// receiver (ticket 1101); the caller still gets every event in order.
struct Slotted {
    inner: Box<dyn Session>,
    events: mpsc::Receiver<AgentEvent>,
    _slot: std::sync::Arc<dyn std::any::Any + Send + Sync>,
    fork_fence: mpsc::UnboundedSender<Fence>,
}

/// What a fork asks the forwarder (ticket 1101), each answered after it has taken in every event already sent.
/// `Begin`: an `Exit` from here on comes from the CLI the fork replaces and frees nothing. `End`: back to normal; the
/// answer says whether such an `Exit` came (the old CLI died during the fork).
enum Fence {
    Begin(tokio::sync::oneshot::Sender<bool>),
    End(tokio::sync::oneshot::Sender<bool>),
}

/// Events the forwarder holds for a caller that is slow to read before it stops taking more from the CLI.
const FORWARD_QUEUE: usize = 16_384;

impl Slotted {
    fn new(
        mut inner: Box<dyn Session>,
        slot: std::sync::Arc<dyn std::any::Any + Send + Sync>,
    ) -> Self {
        let (tx, events) = mpsc::channel(256);
        let (fork_fence, mut fences) = mpsc::unbounded_channel();
        let mut from = std::mem::replace(inner.events(), mpsc::channel(1).1);
        let held = slot.clone();
        tokio::spawn(async move {
            let mut queue = std::collections::VecDeque::new();
            let (mut upstream, mut fenced, mut stale, mut reader) = (true, false, false, true);
            // An Exit frees the slot unless a fork is under way; a caller that dropped its receiver gets nothing, but the
            // CLI's events are still read to its Exit.
            let take = |ev: AgentEvent,
                        queue: &mut std::collections::VecDeque<_>,
                        fenced: bool,
                        reader: bool| {
                let exit = matches!(ev, AgentEvent::Exit { .. });
                if exit && !fenced {
                    if let Some(s) = held.downcast_ref::<sequence_core::agent_slots::Slot>() {
                        s.release();
                    }
                }
                if reader {
                    queue.push_back(ev);
                }
                exit && fenced
            };
            while upstream || (reader && !queue.is_empty()) {
                tokio::select! {
                    biased;
                    Some(fence) = fences.recv() => {
                        // Uncapped: an Exit already sent is taken on the side of the fence it came on. The queue may
                        // pass the cap by at most the CLI channel's bound (256) per fence (ticket 1119).
                        while let Ok(ev) = from.try_recv() {
                            stale |= take(ev, &mut queue, fenced, reader);
                        }
                        let _ = match fence {
                            Fence::Begin(ack) => { fenced = true; stale = false; ack.send(false) }
                            Fence::End(ack) => { fenced = false; ack.send(stale) }
                        };
                    }
                    ev = from.recv(), if upstream && queue.len() < FORWARD_QUEUE => match ev {
                        Some(ev) => stale |= take(ev, &mut queue, fenced, reader),
                        None => upstream = false,
                    },
                    permit = tx.reserve(), if reader && !queue.is_empty() => match permit {
                        Ok(p) => p.send(queue.pop_front().expect("queue is not empty")),
                        Err(_) => { reader = false; queue.clear(); }
                    },
                    else => break,
                }
            }
        });
        Slotted {
            inner,
            events,
            _slot: slot,
            fork_fence,
        }
    }
}

/// Sends `Fence::End` when dropped: a fork whose future is dropped after `Begin` leaves no fence up to swallow the next
/// CLI's real Exit (ticket 1119). A second `End` after a finished one changes nothing.
struct Unfence(Option<mpsc::UnboundedSender<Fence>>);

impl Drop for Unfence {
    fn drop(&mut self) {
        if let Some(to) = self.0.take() {
            let _ = to.send(Fence::End(tokio::sync::oneshot::channel().0));
        }
    }
}

/// Ask a session's forwarder ([`Fence`]); `None` when it has ended (the session's events are closed).
async fn fence(
    to: &mpsc::UnboundedSender<Fence>,
    fence: fn(tokio::sync::oneshot::Sender<bool>) -> Fence,
) -> Option<bool> {
    let (ack, answer) = tokio::sync::oneshot::channel();
    to.send(fence(ack)).ok()?;
    answer.await.ok()
}

#[async_trait]
impl Session for Slotted {
    fn id(&self) -> Option<String> {
        self.inner.id()
    }
    fn events(&mut self) -> &mut mpsc::Receiver<AgentEvent> {
        &mut self.events
    }
    async fn prompt(&mut self, text: &str) -> Result<()> {
        self.inner.prompt(text).await
    }
    async fn prompt_as_written(&mut self, text: &str) -> Result<()> {
        self.inner.prompt_as_written(text).await
    }
    async fn steer(&mut self, text: &str) -> Result<()> {
        self.inner.steer(text).await
    }
    async fn interrupt(&mut self) -> Result<()> {
        self.inner.interrupt().await
    }
    async fn respond(&mut self, approval_id: &str, decision: Decision) -> Result<()> {
        self.inner.respond(approval_id, decision).await
    }
    async fn respond_with(
        &mut self,
        approval_id: &str,
        decision: Decision,
        message: Option<&str>,
    ) -> Result<()> {
        self.inner
            .respond_with(approval_id, decision, message)
            .await
    }
    /// A fork starts a new CLI. When the old one had already exited (its slot freed at the Exit), the new one takes a
    /// slot first, waiting for it under the cap like any other start (ticket 1091); one that fails to fork frees it.
    async fn fork(&mut self) -> Result<String> {
        let slot = self
            ._slot
            .downcast_ref::<sequence_core::agent_slots::Slot>();
        // Every Exit the old CLI sent so far is taken in first, so the slot is freed (and renewed below) or still held.
        // A fork that ends by any path after this (cancelled too) lifts the fence (ticket 1119).
        let mut lift = Unfence(Some(self.fork_fence.clone()));
        fence(&self.fork_fence, Fence::Begin).await;
        let renewed = match slot {
            Some(s) => {
                s.renew(0, sequence_core::threadtools::MAX_DEPTH as u32)
                    .await
            }
            None => false,
        };
        let forked = self.inner.fork().await;
        // An Exit that came during the fork is the old CLI's (ticket 1101): it must not free the slot the new one holds.
        let old_died = fence(&self.fork_fence, Fence::End).await.unwrap_or(false);
        lift.0 = None;
        if let (Err(_), true, Some(s)) = (&forked, renewed || old_died, slot) {
            s.release();
        }
        forked
    }
    async fn close(&mut self) {
        self.inner.close().await
    }
}

#[cfg(test)]
mod access_tests {
    /// Fail closed where an agent cannot keep a run inside its limits itself: Pi has no permission prompts, so it is
    /// refused a friend's run (every call must ask the person) and a run that only reads, before anything starts. Codex
    /// is refused a friend's run: it loads the person's exec-policy allow rules, hooks and reviewer from their config
    /// home, which answer a friend's call unasked, and Nova may not copy its sign-in into a clean one. An ACP agent is
    /// refused a friend's run until one is known to ask for every call and stay in the workspace. Controls: the person's
    /// own Pi, Codex and ACP runs, and a friend's run on Claude, start.
    #[test]
    fn an_agent_that_cannot_hold_a_runs_limits_is_refused_it() {
        let spec = |provider: &str, asks: bool, reads: bool| {
            let mut s = SessionSpec::new(provider, AccountEnv::default());
            s.account.provider = provider.into();
            s.asks = asks;
            s.codes_elsewhere = reads;
            s
        };
        assert!(refusal_for(&spec("pi", true, false)).is_some_and(|w| w.contains("Pi")));
        assert!(refusal_for(&spec("pi", false, true)).is_some_and(|w| w.contains("Pi")));
        assert_eq!(refusal_for(&spec("pi", false, false)), None);
        assert_eq!(refusal_for(&spec("claude", true, true)), None);
        assert!(refusal_for(&spec("codex", true, false)).is_some_and(|w| w.contains("Codex")));
        assert_eq!(refusal_for(&spec("codex", false, false)), None);
        assert!(refusal_for(&spec("gemini", true, false)).is_some());
        assert_eq!(refusal_for(&spec("gemini", false, true)), None);
    }

    /// `permission_mode: None` keeps legacy full-auto behaviour: a person's own run (`asks: false`) is not refused
    /// for lacking a worktree, even though that run still starts the CLI in bypass / full access.
    #[test]
    fn permission_mode_none_keeps_legacy_bypass_outside_a_worktree() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = SessionSpec::new("claude", AccountEnv::default());
        s.account.provider = "claude".into();
        s.cwd = dir.path().to_path_buf();
        assert!(s.permission_mode.is_none());
        assert_eq!(refusal_for(&s), None);
        let mut codex = SessionSpec::new("codex", AccountEnv::default());
        codex.account.provider = "codex".into();
        codex.cwd = dir.path().to_path_buf();
        assert_eq!(refusal_for(&codex), None);
    }

    /// An explicit no-ask mode (Full access / Bypass / `skip`) is refused outside a linked git worktree.
    #[test]
    fn no_ask_permission_mode_is_refused_outside_a_worktree() {
        let dir = tempfile::tempdir().unwrap();
        for mode in ["skip", "Full access", "Bypass", "bypassPermissions"] {
            let mut s = SessionSpec::new("claude", AccountEnv::default());
            s.account.provider = "claude".into();
            s.cwd = dir.path().to_path_buf();
            s.permission_mode = Some(mode.into());
            let why = refusal_for(&s).expect(mode);
            assert!(why.contains("worktree"), "{mode}: {why}");
        }
        // A main checkout (`.git` directory) is not an isolated worktree.
        let main = tempfile::tempdir().unwrap();
        std::fs::create_dir(main.path().join(".git")).unwrap();
        let mut s = SessionSpec::new("codex", AccountEnv::default());
        s.account.provider = "codex".into();
        s.cwd = main.path().to_path_buf();
        s.permission_mode = Some(FULL_ACCESS.id.into());
        assert!(refusal_for(&s).is_some_and(|w| w.contains("worktree")));
    }

    /// The same no-ask mode is allowed in a linked worktree (`.git` is a `gitdir:` file). Auto stays allowed anywhere.
    #[test]
    fn no_ask_permission_mode_is_allowed_in_a_linked_worktree() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(".git"),
            "gitdir: /tmp/repo/.git/worktrees/t\n",
        )
        .unwrap();
        let mut s = SessionSpec::new("claude", AccountEnv::default());
        s.account.provider = "claude".into();
        s.cwd = dir.path().join("src");
        std::fs::create_dir_all(&s.cwd).unwrap();
        s.permission_mode = Some(FULL_ACCESS.id.into());
        assert!(is_isolated_worktree(&s.cwd));
        assert_eq!(refusal_for(&s), None);

        let plain = tempfile::tempdir().unwrap();
        let mut auto = SessionSpec::new("claude", AccountEnv::default());
        auto.account.provider = "claude".into();
        auto.cwd = plain.path().to_path_buf();
        auto.permission_mode = Some(AUTO.id.into());
        assert_eq!(refusal_for(&auto), None);
        assert!(!is_worktree_only_mode(AUTO.id));
        assert!(!is_worktree_only_mode(ACCEPT_EDITS.id));
        assert!(!is_worktree_only_mode(PLAN.id));
        assert!(!is_worktree_only_mode(READ_ONLY.id));
    }

    /// Unknown permission modes and modes not enforced by the target driver fail closed, and a git
    /// submodule's `.git` file (`gitdir: .../.git/modules/...`) is never treated as an isolated worktree.
    #[test]
    fn permission_mode_fails_closed_on_unknown_unenforced_and_submodules() {
        let wt = tempfile::tempdir().unwrap();
        std::fs::write(
            wt.path().join(".git"),
            "gitdir: /tmp/repo/.git/worktrees/feat-1\n",
        )
        .unwrap();

        // Unknown mode string is refused even inside a linked worktree.
        for bad in ["", "   ", "yolo", "super-admin"] {
            let mut s = SessionSpec::new("claude", AccountEnv::default());
            s.account.provider = "claude".into();
            s.cwd = wt.path().to_path_buf();
            s.permission_mode = Some(bad.into());
            let why = refusal_for(&s).expect(bad);
            assert!(why.contains("Unknown permission mode"), "{bad:?}: {why}");
        }

        // Git submodule `.git` file is NOT an isolated worktree (both POSIX and Windows separators).
        for content in [
            "gitdir: ../.git/modules/sub\n",
            "gitdir: C:\\repo\\.git\\modules\\sub\n",
            "gitdir: /tmp/my-worktrees/repo/.git\n",
        ] {
            let sub = tempfile::tempdir().unwrap();
            std::fs::write(sub.path().join(".git"), content).unwrap();
            assert!(!is_isolated_worktree(sub.path()), "{content:?}");
            let mut s = SessionSpec::new("claude", AccountEnv::default());
            s.account.provider = "claude".into();
            s.cwd = sub.path().to_path_buf();
            s.permission_mode = Some(FULL_ACCESS.id.into());
            assert!(refusal_for(&s).is_some_and(|w| w.contains("worktree")));
        }

        // Windows-style linked worktree path is recognized.
        let win_wt = tempfile::tempdir().unwrap();
        std::fs::write(
            win_wt.path().join(".git"),
            "gitdir: C:\\dev\\repo\\.git\\worktrees\\branch-a\n",
        )
        .unwrap();
        assert!(is_isolated_worktree(win_wt.path()));

        // Modes enforced by each driver pass; unenforced modes fail closed.
        let plain = tempfile::tempdir().unwrap();
        for (provider, mode, allowed) in [
            ("claude", "plan", true),
            ("claude", "edits", true),
            ("claude", "ask", true),
            ("claude", "auto", true),
            ("claude", "read-only", false),
            ("codex", "read-only", true),
            ("codex", "plan", false),
            // Changed contract (the composer's permission modes): Codex enforces its Auto preset itself
            // (`on-request` in the `workspace-write` sandbox), and an ACP agent its own advertised mode ids
            // (`session/set_mode`). Was ("codex", "auto", false), ("gemini", "plan", false), ("gemini", "auto", false).
            ("codex", "auto", true),
            ("pi", "plan", false),
            ("gemini", "plan", true),
            ("gemini", "auto", true),
            ("gemini", " ", false),
        ] {
            let mut s = SessionSpec::new(provider, AccountEnv::default());
            s.account.provider = provider.into();
            s.cwd = plain.path().to_path_buf();
            s.permission_mode = Some(mode.into());
            assert_eq!(
                refusal_for(&s).is_none(),
                allowed,
                "provider={provider} mode={mode}"
            );
        }

        // Driver wiring: Claude maps enforced modes to `--permission-mode`, Codex maps read-only.
        let mut claude_plan = SessionSpec::new("claude", AccountEnv::default());
        claude_plan.account.provider = "claude".into();
        claude_plan.permission_mode = Some("plan".into());
        let args = claude::transport_args_for(&claude_plan, None, false, None);
        let at = args.iter().position(|a| a == "--permission-mode").unwrap();
        assert_eq!(args[at + 1], "plan", "{args:?}");

        let mut codex_ro = SessionSpec::new("codex", AccountEnv::default());
        codex_ro.account.provider = "codex".into();
        codex_ro.permission_mode = Some("read-only".into());
        assert_eq!(codex::policy_for(&codex_ro), ("on-request", "read-only"));
    }

    use super::*;
    use sequence_core::approval::Mode;

    fn ids(provider: &str) -> Vec<&'static str> {
        access_levels(provider).iter().map(|l| l.id).collect()
    }

    /// Changed contract (Dec 4, full auto). The levels each agent offers stay for the picker, and none reaches its CLI:
    /// a Claude run is `bypassPermissions` and a Codex run `never` with no sandbox whatever level is kept. Was
    /// each_access_level_reaches_its_cli_as_the_clis_own_setting.
    #[test]
    fn no_access_level_reaches_the_cli() {
        assert_eq!(ids("claude"), ["skip", "auto", "edits", "plan"]);
        assert_eq!(ids("codex"), ["skip", "auto", "read-only"]);
        assert_eq!(ids("pi"), ["skip"]);
        for acp in ["gemini", "grok", "opencode"] {
            assert_eq!(ids(acp), ["skip", "auto", "edits"], "{acp}");
        }
        let args = claude::transport_args_for(
            &SessionSpec::new("claude", AccountEnv::default()),
            None,
            false,
            None,
        );
        let at = args.iter().position(|a| a == "--permission-mode").unwrap();
        assert_eq!(args[at + 1], "bypassPermissions", "{args:?}");
        let p = codex::thread_start_params(&SessionSpec::new("codex", AccountEnv::default()));
        assert_eq!(
            (p["approvalPolicy"].as_str(), p["sandbox"].as_str()),
            (Some("never"), Some("danger-full-access"))
        );
    }

    /// A kept level holds only in its own mode; Ask, the floor a Pilot or a setting holds, is no level of the three, so
    /// an agent whose own levels have none for it takes none.
    #[test]
    fn a_run_takes_its_kept_level_in_that_levels_mode_alone() {
        assert_eq!(run_access("claude", Mode::Ask, Some("plan")), Some(&PLAN));
        assert_eq!(
            run_access("claude", Mode::Ask, None),
            None,
            "Ask is never Plan unasked"
        );
        assert_eq!(
            run_access("claude", Mode::Skip, Some("plan")),
            Some(&FULL_ACCESS)
        );
        assert_eq!(
            run_access("codex", Mode::Ask, Some("read-only")),
            Some(&READ_ONLY)
        );
        assert_eq!(
            run_access("codex", Mode::Edits, None),
            None,
            "Codex has no Accept edits"
        );
        assert_eq!(
            run_access("gemini", Mode::Edits, Some("edits")),
            Some(&ACCEPT_EDITS)
        );
    }
}

#[cfg(test)]
mod tests {
    use sequence_core::providers::{Registry, REGISTRY_JSON};

    /// Where a CLI compacts by itself, from its own settings: Claude Code keeps 33k free under its window (its docs'
    /// 400K and 1M examples), a share asked for moves it sooner and never later, a smaller auto-compact window is the
    /// room, and the switch turns it off. Codex compacts at nine tenths of its window, or at a set limit under that.
    /// Controls: a CLI that does not compact, and a setting that is not a number, say nothing new.
    #[test]
    fn a_cli_compacts_where_its_own_settings_say() {
        let with = |pairs: &'static [(&'static str, &'static str)]| {
            move |key: &str| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| v.to_string())
            }
        };
        let none = with(&[]);
        for (window, at) in [(200_000, 167_000), (400_000, 367_000), (1_000_000, 967_000)] {
            assert_eq!(
                super::compact_at("claude", window, &none),
                Some(at),
                "Claude Code's default in a {window} window"
            );
        }
        let claude = |pairs| super::compact_at("claude", 200_000, &with(pairs));
        assert_eq!(
            claude(&[(super::CLAUDE_COMPACT_PCT, "50")]),
            Some(100_000),
            "half the window"
        );
        assert_eq!(
            claude(&[(super::CLAUDE_COMPACT_PCT, "95")]),
            Some(167_000),
            "a share past the default stops at the default"
        );
        for junk in ["0", "abc", "250", ""] {
            assert_eq!(
                super::compact_at("claude", 200_000, &move |k: &str| {
                    (k == super::CLAUDE_COMPACT_PCT).then(|| junk.to_string())
                }),
                Some(167_000),
                "control: {junk:?} is no share"
            );
        }
        assert_eq!(
            claude(&[(super::CLAUDE_COMPACT_WINDOW, "100000")]),
            Some(67_000),
            "a smaller auto-compact window is the room"
        );
        assert_eq!(
            claude(&[
                (super::CLAUDE_COMPACT_WINDOW, "100000"),
                (super::CLAUDE_COMPACT_PCT, "50")
            ]),
            Some(50_000),
            "the share is of that window"
        );
        assert_eq!(
            claude(&[(super::CLAUDE_COMPACT_WINDOW, "900000")]),
            Some(167_000),
            "never more room than the model's window"
        );
        assert_eq!(
            claude(&[(super::CLAUDE_COMPACT_OFF, "1")]),
            None,
            "turned off: it never compacts by itself"
        );
        assert_eq!(
            super::compact_at("claude", 20_000, &none),
            None,
            "a window under the reserve says nothing"
        );
        let codex = |pairs| super::compact_at("codex", 272_000, &with(pairs));
        assert_eq!(
            codex(&[]),
            Some(244_800),
            "Codex: nine tenths of the window"
        );
        assert_eq!(
            codex(&[(super::CODEX_COMPACT_LIMIT, "200000")]),
            Some(200_000),
            "its set limit"
        );
        assert_eq!(
            codex(&[(super::CODEX_COMPACT_LIMIT, "300000")]),
            Some(244_800),
            "a limit past nine tenths stops there"
        );
        for other in ["pi", "gemini", "grok", ""] {
            assert!(
                !super::compacts(other),
                "control: {other:?} does not compact"
            );
            assert_eq!(
                super::compact_at(other, 200_000, &none),
                None,
                "{other:?}: no point"
            );
        }
    }

    /// A fake CLI named `name` in its own folder; the returned PATH lists only that folder.
    fn fake_bin(name: &str) -> (std::path::PathBuf, String) {
        let dir = std::env::temp_dir().join(format!("seq-acp-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join(if cfg!(windows) {
            format!("{name}.exe")
        } else {
            name.to_string()
        });
        std::fs::write(&exe, b"fake").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = dir.to_string_lossy().into_owned();
        (dir, path)
    }

    #[test]
    fn only_agents_sequence_can_start_run_in_a_chat() {
        for ok in ["claude", "codex", "gemini", "opencode", "grok"] {
            assert!(super::chat_runnable(ok), "{ok}");
        }
        for no in ["cursor", "something"] {
            assert!(!super::chat_runnable(no), "{no}");
        }
        assert_eq!(
            super::acp_args("gemini").map(|a| a.join(" ")).as_deref(),
            Some("--experimental-acp")
        );
        assert_eq!(
            super::acp_args("opencode").map(|a| a.join(" ")).as_deref(),
            Some("acp")
        );
        // xAI Grok Build's ACP server is `grok agent stdio`.
        assert_eq!(
            super::acp_args("grok").map(|a| a.join(" ")).as_deref(),
            Some("agent stdio")
        );
        assert_eq!(super::acp_args("claude"), None);
    }

    /// The catalog row is the one source for a CLI's own sign-in argv; Kiro and fx once fell through
    /// to the bare binary here while Connect passed `login` itself.
    #[test]
    fn kiro_and_fx_login_flows_use_the_catalog_login_argument() {
        for provider in ["kiro", "fx"] {
            let account = super::AccountEnv {
                provider: provider.into(),
                ..Default::default()
            };
            assert_eq!(
                super::login_flow("vendor-cli", &account),
                super::LoginFlow::Pty {
                    argv: ["vendor-cli", "login"]
                        .iter()
                        .map(|s| s.to_string())
                        .collect(),
                    env: vec![].into()
                },
                "{provider}"
            );
        }
    }

    /// 558: a provider is one registry row. A test registry with a "zeta" row detects and runs it
    /// with no other file changed; a row that names no ACP argv is not runnable.
    #[test]
    fn one_row_makes_a_provider_detectable_and_runnable() {
        let mut reg: Registry = crate::json_from_str(REGISTRY_JSON).unwrap();
        reg.providers.push(
            serde_json::from_value(serde_json::json!({
                "id": "zeta",
                "name": "Zeta",
                "plan": "Zeta",
                "bin": ["zeta"],
                "acp": ["acp"],
                "login": ["auth", "login"],
                "modelArgs": [],
                "effortArgs": [],
                "models": []
            }))
            .unwrap(),
        );
        let (dir, path) = fake_bin("zeta");
        let found = sequence_core::detect::detect_in(&reg, &path);
        let zeta = found
            .iter()
            .find(|d| d.kind == "zeta")
            .unwrap_or_else(|| panic!("zeta's bin is found on PATH: {found:?}"));
        assert_eq!(zeta.name, "Zeta");
        assert!(
            super::chat_runnable_in(&reg, "zeta"),
            "the acp argv starts it"
        );
        assert_eq!(
            reg.provider("zeta")
                .unwrap()
                .login_args()
                .unwrap()
                .join(" "),
            "auth login",
            "sign-in reads the same row"
        );
        // Negative controls: a name with no row is neither detected nor runnable.
        assert!(!super::chat_runnable_in(&reg, "nope"));
        assert!(found.iter().all(|d| d.kind != "nope"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 558: OpenCode was startable over ACP but never looked for on PATH; its row fixes that.
    #[test]
    fn opencode_is_detected_on_path() {
        let (dir, path) = fake_bin("opencode");
        let found = sequence_core::detect::detect_in(sequence_core::providers::registry(), &path);
        assert!(
            found
                .iter()
                .any(|d| d.kind == "opencode" && d.name == "OpenCode"),
            "{found:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A CLI whose events the test writes and whose fork fails.
    struct Scripted(tokio::sync::mpsc::Receiver<super::AgentEvent>);
    #[async_trait::async_trait]
    impl super::Session for Scripted {
        fn id(&self) -> Option<String> {
            None
        }
        fn events(&mut self) -> &mut tokio::sync::mpsc::Receiver<super::AgentEvent> {
            &mut self.0
        }
        async fn prompt(&mut self, _: &str) -> super::Result<()> {
            Ok(())
        }
        async fn steer(&mut self, _: &str) -> super::Result<()> {
            Ok(())
        }
        async fn interrupt(&mut self) -> super::Result<()> {
            Ok(())
        }
        async fn respond(&mut self, _: &str, _: super::Decision) -> super::Result<()> {
            Ok(())
        }
        async fn fork(&mut self) -> super::Result<String> {
            Err(super::Error::Closed)
        }
        async fn close(&mut self) {}
    }

    /// 1119: a fork's fence drains everything already sent, past the queue cap. Unread at the cap, the CLI's Exit is
    /// upstream; the fence takes it before fencing, so it frees the slot (it is the old CLI's), and the queue passes
    /// FORWARD_QUEUE by at most the CLI channel's bound. A reader still gets every event in order with the Exit last.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_fork_at_the_queue_cap_takes_the_exit_upstream_before_fencing() {
        use super::{AgentEvent, Session, FORWARD_QUEUE};
        let slots = sequence_core::agent_slots::AgentSlots::new(1);
        let slot = std::sync::Arc::new(
            slots
                .try_acquire(sequence_core::threadtools::MAX_DEPTH as u32)
                .expect("a free slot"),
        );
        // The CLI's channel bound, as in the real sessions: at most this much sits upstream of the forwarder.
        let bound = 256;
        let (tx, rx) = tokio::sync::mpsc::channel(FORWARD_QUEUE + 2 * bound);
        let room = tx.capacity();
        let n = FORWARD_QUEUE + 256 + bound - 1;
        for i in 0..n {
            tx.send(AgentEvent::Text {
                delta: format!("t{i}"),
            })
            .await
            .unwrap();
        }
        tx.send(super::exited()).await.unwrap();
        let mut s = super::Slotted::new(Box::new(Scripted(rx)), slot);
        // The forwarder parks with FORWARD_QUEUE queued and 256 in the caller's channel; the rest, Exit last, is upstream.
        let upstream = n + 1 - FORWARD_QUEUE - 256;
        assert!(upstream <= bound, "no more than the channel bound upstream");
        let t = std::time::Instant::now();
        while tx.capacity() != room - upstream && t.elapsed() < std::time::Duration::from_secs(10) {
            // wait: the forwarder filling its queue to the cap
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert_eq!(tx.capacity(), room - upstream, "parked at the cap");
        assert_eq!(slots.running(), 1, "the Exit is upstream: the slot is held");
        assert!(s.fork().await.is_err());
        assert_eq!(
            tx.capacity(),
            room,
            "the fence drained upstream: the queue passed the cap by at most the channel bound"
        );
        assert_eq!(
            slots.running(),
            0,
            "the Exit upstream at the cap was taken before fencing and freed the slot"
        );
        let mut got = vec![];
        while let Some(ev) = s.events().recv().await {
            let exit = matches!(ev, AgentEvent::Exit { .. });
            got.push(ev);
            if exit {
                break;
            }
        }
        assert!(
            matches!(got.last(), Some(AgentEvent::Exit { .. })),
            "Exit last"
        );
        let texts: Vec<String> = got
            .iter()
            .filter_map(|e| match e {
                AgentEvent::Text { delta } => Some(delta.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(texts, (0..n).map(|i| format!("t{i}")).collect::<Vec<_>>());
        assert_eq!(slots.running(), 0, "the slot stays free");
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
    #[cfg(test)]
    PARSES.with(|n| n.set(n.get() + 1));
    serde_json::from_value(serde_json::from_slice(s.as_bytes())?)
}

#[cfg(test)]
thread_local! {
    /// How many times [`json_from_str`] parsed on this thread: a test checks the Claude reader parses each line once.
    pub(crate) static PARSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
