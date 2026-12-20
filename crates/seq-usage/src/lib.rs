//! Usage and limits from the CLIs' own logs. Incremental: each file keeps a byte offset (and inode)
//! in `ingest_cursors`, only complete lines are consumed, and rows are deduped on insert.
//! Every number the UI shows is a [`Tagged`] value with its source and freshness.
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub mod antigravity;
pub mod check;
pub mod habits;
pub mod pricing;
pub mod run;
pub mod sources;
pub mod watch;

pub use run::{run_tokens, same_folder, RunFilter, RunTokens};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("db: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}
pub type Result<T> = std::result::Result<T, Error>;

pub const HOUR: i64 = 3_600_000;
pub const BLOCK: i64 = 5 * HOUR;
pub const WEEK: i64 = 7 * 24 * HOUR;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Server,
    Log,
    Estimate,
    Run,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Freshness {
    Live,
    Recent,
    Stale,
    Unknown,
}

impl Freshness {
    pub fn of(observed_at: i64, now: i64) -> Freshness {
        match now - observed_at {
            d if d < 0 => Freshness::Unknown,
            d if d < 5 * 60_000 => Freshness::Live,
            d if d < HOUR => Freshness::Recent,
            _ => Freshness::Stale,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tagged<T> {
    pub value: T,
    pub source: Source,
    pub observed_at: i64,
    pub freshness: Freshness,
}

impl<T> Tagged<T> {
    pub fn new(value: T, source: Source, observed_at: i64, now: i64) -> Self {
        Tagged {
            value,
            source,
            observed_at,
            freshness: Freshness::of(observed_at, now),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CostSource {
    Log,
    Estimate,
    Unpriced,
}

/// What kind of work a run was, recorded with its usage so the cost matrix (docs/research/nightly/2026-10-30/cost.md,
/// proposal 3) fills itself. A closed set: [`RunClass::ALL`] is the matrix's row order and the only place a class is listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunClass {
    /// A turn the person (or a peer, or a teammate DM) started in a chat.
    ChatTurn,
    /// A walk-away run (`seqd brief`).
    Brief,
    /// A side thread the lead started with `delegate`.
    Child,
    /// The one chat a bot's approved proposal opens.
    Bot,
    /// An unattended scheduled run (an automation, the weekly habit review).
    Automation,
    /// A factory ticket's builder. Nova does not start these itself yet; the class is here so the row exists, empty,
    /// until a builder is run through it.
    Factory,
    /// A chat or side thread whose topic is research.
    Research,
    /// Rows written before this column existed, and every row ingested from a CLI's own log.
    #[default]
    Unknown,
}

impl RunClass {
    /// The matrix's rows, in order. `Unknown` is last.
    pub const ALL: [RunClass; 8] = [
        RunClass::ChatTurn,
        RunClass::Brief,
        RunClass::Child,
        RunClass::Bot,
        RunClass::Automation,
        RunClass::Factory,
        RunClass::Research,
        RunClass::Unknown,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            RunClass::ChatTurn => "chat_turn",
            RunClass::Brief => "brief",
            RunClass::Child => "child",
            RunClass::Bot => "bot",
            RunClass::Automation => "automation",
            RunClass::Factory => "factory",
            RunClass::Research => "research",
            RunClass::Unknown => "unknown",
        }
    }

    /// How the matrix names the class.
    pub fn label(self) -> &'static str {
        match self {
            RunClass::ChatTurn => "Chat turn",
            RunClass::Brief => "Walk-away brief",
            RunClass::Child => "Sub-agent",
            RunClass::Bot => "Bot action",
            RunClass::Automation => "Automation",
            RunClass::Factory => "Mission Control builder",
            RunClass::Research => "Research",
            RunClass::Unknown => "Unknown",
        }
    }

    /// The class named `s`; anything else (a class a newer build wrote) is `Unknown`, never an error.
    pub fn parse(s: &str) -> RunClass {
        RunClass::ALL
            .into_iter()
            .find(|c| c.as_str() == s)
            .unwrap_or(RunClass::Unknown)
    }

    /// A chat turn or side thread on a research-topic thread is research; every other class keeps its own.
    pub fn with_topic(self, topic: &str) -> RunClass {
        match (self, topic) {
            (RunClass::ChatTurn | RunClass::Child, "research") => RunClass::Research,
            _ => self,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageEvent {
    pub provider: String,
    pub account_id: String,
    pub session_id: String,
    #[serde(default)]
    pub project: String,
    pub model: String,
    pub ts: i64,
    pub input: u64,
    pub output: u64,
    pub cache_write: u64,
    pub cache_read: u64,
    pub reasoning: u64,
    pub cost_usd: Option<f64>,
    pub cost_source: CostSource,
    pub dedupe_key: String,
    /// Sub-agent call (Claude `isSidechain`).
    #[serde(default)]
    pub sidechain: bool,
    /// Claude `agentId` of the sub-agent, "" for the main agent.
    #[serde(default)]
    pub agent_id: String,
    /// `log` for rows ingested from a CLI's own logs, `run` for rows from our own run's `AgentEvent::Usage`.
    #[serde(default = "log_source")]
    pub source: Source,
    /// Provider request/message id when known (Claude `message.id`), "" otherwise. Drives run/log dedupe.
    #[serde(default)]
    pub request_id: String,
    /// The kind of run that wrote the row; `unknown` for rows from a CLI's log and for rows older than the column.
    #[serde(default)]
    pub task_class: RunClass,
}

fn log_source() -> Source {
    Source::Log
}

/// The columns `summary`'s aggregations read. [`UsageEvent`] answers it, and so does the slim
/// [`AggEv`] row `events_agg` returns, which skips the strings no aggregation touches.
pub trait EvFields {
    fn provider(&self) -> &str;
    fn session_id(&self) -> &str;
    fn project(&self) -> &str;
    fn model(&self) -> &str;
    fn agent_id(&self) -> &str;
    fn sidechain(&self) -> bool;
    fn ts(&self) -> i64;
    fn input(&self) -> u64;
    fn output(&self) -> u64;
    fn cache_write(&self) -> u64;
    fn cache_read(&self) -> u64;
    fn tokens(&self) -> u64 {
        self.input() + self.output() + self.cache_write() + self.cache_read()
    }
    fn cost_usd(&self) -> Option<f64>;
    fn cost_source(&self) -> CostSource;
    /// Events a row stands for; pre-aggregated rows carry their `COUNT(*)`.
    fn calls(&self) -> u64 {
        1
    }
    /// `input + cache_read + cache_write`; pre-aggregated rows carry the sum.
    fn cache_denom(&self) -> u64 {
        self.input() + self.cache_read() + self.cache_write()
    }
}

impl EvFields for UsageEvent {
    fn provider(&self) -> &str {
        &self.provider
    }
    fn session_id(&self) -> &str {
        &self.session_id
    }
    fn project(&self) -> &str {
        &self.project
    }
    fn model(&self) -> &str {
        &self.model
    }
    fn agent_id(&self) -> &str {
        &self.agent_id
    }
    fn sidechain(&self) -> bool {
        self.sidechain
    }
    fn ts(&self) -> i64 {
        self.ts
    }
    fn input(&self) -> u64 {
        self.input
    }
    fn output(&self) -> u64 {
        self.output
    }
    fn cache_write(&self) -> u64 {
        self.cache_write
    }
    fn cache_read(&self) -> u64 {
        self.cache_read
    }
    fn cost_usd(&self) -> Option<f64> {
        self.cost_usd
    }
    fn cost_source(&self) -> CostSource {
        self.cost_source
    }
}

/// The columns `summary`'s aggregations read, priced on read like [`UsageEvent`] but without the
/// strings (account id, dedupe key, request id, class) no aggregation touches.
struct AggEv {
    provider: String,
    session_id: String,
    project: String,
    model: String,
    agent_id: String,
    sidechain: bool,
    /// The bucket's newest event time; session parents resolve to the last event's project.
    ts: i64,
    tokens: u64,
    cache_read: u64,
    cache_denom: u64,
    cost_usd: Option<f64>,
    cost_source: CostSource,
}

impl EvFields for AggEv {
    fn provider(&self) -> &str {
        &self.provider
    }
    fn session_id(&self) -> &str {
        &self.session_id
    }
    fn project(&self) -> &str {
        &self.project
    }
    fn model(&self) -> &str {
        &self.model
    }
    fn agent_id(&self) -> &str {
        &self.agent_id
    }
    fn sidechain(&self) -> bool {
        self.sidechain
    }
    fn ts(&self) -> i64 {
        self.ts
    }
    fn input(&self) -> u64 {
        0
    }
    fn output(&self) -> u64 {
        0
    }
    fn cache_write(&self) -> u64 {
        0
    }
    fn cache_read(&self) -> u64 {
        self.cache_read
    }
    fn tokens(&self) -> u64 {
        self.tokens
    }
    fn cost_usd(&self) -> Option<f64> {
        self.cost_usd
    }
    fn cost_source(&self) -> CostSource {
        self.cost_source
    }
    fn cache_denom(&self) -> u64 {
        self.cache_denom
    }
}

/// Maximum gap for matching identical call counters when a feed lacks a request id.
pub const RUN_LOG_WINDOW_MS: i64 = 10_000;

/// One person's usage on one account ([`Usage::by_speaker`]): `speaker` is who asked (`None`: the device's owner), the
/// account is whose plan it ran on.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SpeakerUsage {
    pub speaker: Option<String>,
    pub provider: String,
    pub account_id: String,
    pub events: u64,
    pub input: u64,
    pub output: u64,
    pub cache_write: u64,
    pub cache_read: u64,
    pub cost_usd: f64,
}

/// Usage reported by one of our own runs (`AgentEvent::Usage`).
#[derive(Debug, Clone, PartialEq)]
pub struct RunUsage {
    pub provider: String,
    pub account_id: String,
    pub session_id: String,
    pub project: String,
    pub model: String,
    pub ts: i64,
    pub input: u64,
    pub output: u64,
    /// Tokens written to the prompt cache (Claude `cache_creation_input_tokens`), priced at the cache-write rate.
    pub cache_write: u64,
    pub cache_read: u64,
    /// Provider-reported reasoning tokens inside `output` (already counted there, never added again).
    pub reasoning: u64,
    /// Provider request/message id when the run knows it.
    pub request_id: Option<String>,
    /// What kind of run reported this.
    pub task_class: RunClass,
}

impl RunUsage {
    pub fn into_event(self) -> UsageEvent {
        let cost = pricing::cost(
            &self.model,
            self.input,
            self.output,
            self.cache_write,
            self.cache_read,
        );
        let dedupe_key = match self.request_id.as_deref() {
            Some(r) if !r.is_empty() => format!("run:{}:{}:{r}", self.provider, self.account_id),
            _ => format!(
                "run:{}:{}:{}:{}",
                self.provider, self.account_id, self.session_id, self.ts
            ),
        };
        UsageEvent {
            provider: self.provider,
            account_id: self.account_id,
            session_id: self.session_id,
            project: self.project,
            model: self.model,
            ts: self.ts,
            input: self.input,
            output: self.output,
            cache_write: self.cache_write,
            cache_read: self.cache_read,
            reasoning: self.reasoning,
            cost_source: if cost.is_some() {
                CostSource::Estimate
            } else {
                CostSource::Unpriced
            },
            cost_usd: cost,
            dedupe_key,
            sidechain: false,
            agent_id: String::new(),
            source: Source::Run,
            request_id: self.request_id.unwrap_or_default(),
            task_class: self.task_class,
        }
    }
}

impl UsageEvent {
    pub fn tokens(&self) -> u64 {
        self.input + self.output + self.cache_write + self.cache_read
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowKind {
    FiveHour,
    Weekly,
    /// A 30-day window (a free Codex plan's only one).
    Monthly,
    /// A quota whose length the provider does not give (an Antigravity bucket with no window, Gemini CLI's per-model
    /// request quota): it resets when the server says; no reset cadence or pace tick is invented for it.
    Other,
}

impl WindowKind {
    /// The kind a CLI's own window length names (`window_minutes`/`windowDurationMins`); `slot` when it gives none.
    pub fn from_minutes(minutes: Option<u64>, slot: WindowKind) -> WindowKind {
        match minutes {
            Some(m) if m <= 300 => WindowKind::FiveHour,
            Some(m) if m <= 10080 => WindowKind::Weekly,
            Some(_) => WindowKind::Monthly,
            None => slot,
        }
    }

    /// How long one window lasts, in ms. `None`: the provider does not say.
    pub fn period(self) -> Option<i64> {
        match self {
            WindowKind::FiveHour => Some(5 * HOUR),
            WindowKind::Weekly => Some(WEEK),
            WindowKind::Monthly => Some(30 * 24 * HOUR),
            WindowKind::Other => None,
        }
    }
}

/// Which feed a limit came from (shown next to `source`/`freshness`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitVia {
    /// Claude Code statusline input (`rate_limits.five_hour`), live from the server.
    Statusline,
    /// Claude stream-json `rate_limit_event` seen by our own run.
    RateLimitEvent,
    /// Derived from the CLI's JSONL log (Claude "usage limit reached|<reset>" lines).
    Log,
    /// Codex rollout `token_count.rate_limits`.
    Rollout,
    /// Codex app-server `account/rateLimits/read` result or `account/rateLimits/updated` notification.
    AppServer,
    /// Asked for on its own (`limits_probe`): Claude's `get_usage` control request, Codex's `account/rateLimits/read`
    /// at app launch and when Usage opens, the way T3 Code's provider snapshot reads them.
    Probe,
}

/// What the last limits probe of an account found (T3 Code's `unavailable.reason`, MIT, T3 Tools Inc.), so a page with no
/// limit can say why instead of a bare "No limit data".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProbeReason {
    /// Limits came back.
    Ok,
    /// The CLI is not signed in.
    SignedOut,
    /// Signed in with an API key (or Bedrock, Vertex): plan limits do not apply.
    NoPlanLimits,
    /// Codex sends its requests to a custom endpoint, not OpenAI's: the plan's quota is not spent.
    CustomEndpoint,
    /// The saved sign-in expired; the CLI renews it on its next turn (Antigravity).
    Expired,
    /// Antigravity's sign-in is in the keychain, which Nova reads only once the person asks it to.
    NeedsKeychain,
    /// The CLI did not answer, or answered something unreadable.
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LimitSnapshot {
    pub provider: String,
    pub account_id: String,
    pub window: WindowKind,
    pub used_pct: f64,
    pub resets_at: Option<i64>,
    pub source: Source,
    pub observed_at: i64,
    pub freshness: Freshness,
    #[serde(default)]
    pub via: Option<LimitVia>,
    /// Which models a window covers, when the CLI says (Claude weekly windows).
    #[serde(default)]
    pub note: Option<LimitNote>,
    /// The name a window is reported under when no [`LimitNote`] names it: a Claude `model_scoped` model ("Fable"), an
    /// Antigravity family metered on its own ("Gemini Argon"), or Codex's credit cap (`individual`).
    #[serde(default)]
    pub scope: Option<String>,
}

/// The scope of Codex's monthly credit cap (`individualLimit`).
pub const CREDIT_SCOPE: &str = "individual";

/// A window's length, as T3 Code's usage contract names it (`session | weekly | monthly | other`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitKind {
    Session,
    Weekly,
    Monthly,
    Other,
}

/// One reported window as a usage surface shows it (T3 Code's `ServerProviderUsageWindow`, MIT, T3 Tools Inc.): a
/// stable id per account, its kind, the label it is shown under, and its length (`None` when the provider gives none).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub id: String,
    pub kind: LimitKind,
    pub label: String,
    pub used_pct: f64,
    pub resets_at: Option<i64>,
    pub window_mins: Option<u32>,
    pub observed_at: i64,
}

impl LimitSnapshot {
    /// A window that counts only some models (Opus, Sonnet, a `model_scoped` one, a family metered on its own), not the
    /// account's whole allowance. Codex's credit cap counts every model.
    pub fn model_scoped(&self) -> bool {
        matches!(self.note, Some(LimitNote::OpusOnly | LimitNote::SonnetOnly))
            || self.scope.as_deref().is_some_and(|s| s != CREDIT_SCOPE)
    }

    /// The label this window is shown under: "Session", "Weekly", "Weekly \u{b7} Fable", "Gemini Argon \u{b7} Weekly", "Monthly
    /// credit limit" (T3 Code's labels).
    pub fn label(&self) -> String {
        let span = match self.window {
            WindowKind::FiveHour if self.provider == "antigravity" => "5-hour",
            WindowKind::FiveHour => "Session",
            WindowKind::Weekly => "Weekly",
            WindowKind::Monthly => "Monthly",
            WindowKind::Other => "Quota",
        };
        if self.provider == "antigravity" {
            let family = self.scope.as_deref().unwrap_or(match self.note {
                Some(LimitNote::ClaudeGpt) => "Claude & GPT (shared)",
                _ => "Gemini",
            });
            return format!("{family} \u{b7} {span}");
        }
        if self.scope.as_deref() == Some(CREDIT_SCOPE) {
            return "Monthly credit limit".into();
        }
        let model = self.scope.as_deref().or(match self.note {
            Some(LimitNote::OpusOnly) => Some("Opus"),
            Some(LimitNote::SonnetOnly) => Some("Sonnet"),
            _ => None,
        });
        match model {
            Some(m) => format!("{span} \u{b7} {m}"),
            None => span.into(),
        }
    }

    /// This snapshot in the usage contract: its id is unique per account (window, note and scope are the stored key).
    pub fn to_window(&self) -> Window {
        let id = [
            enum_str(&self.window),
            self.note.as_ref().map(enum_str).unwrap_or_default(),
            self.scope.clone().unwrap_or_default(),
        ]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(":");
        Window {
            id,
            kind: match self.window {
                WindowKind::FiveHour => LimitKind::Session,
                WindowKind::Weekly => LimitKind::Weekly,
                WindowKind::Monthly => LimitKind::Monthly,
                WindowKind::Other => LimitKind::Other,
            },
            label: self.label(),
            used_pct: self.used_pct,
            resets_at: self.resets_at,
            window_mins: self.window.period().map(|p| (p / 60_000) as u32),
            observed_at: self.observed_at,
        }
    }
}

/// Model scope of a Claude window, from claude 2.1.296 key / `rateLimitType` names:
/// `seven_day` -> all_models, `seven_day_opus` -> opus_only, `seven_day_sonnet` -> sonnet_only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitNote {
    AllModels,
    OpusOnly,
    SonnetOnly,
    /// Antigravity's Gemini quota.
    Gemini,
    /// Antigravity's quota Claude and GPT share.
    ClaudeGpt,
}

/// The worst (highest) current window of `provider`, in percent, from the snapshots a CLI gave. A snapshot that is stale
/// or unknown counts for nothing; a window whose reset time has passed has reset, so it reads 0. `None` when no fresh
/// snapshot of the provider is left: no guess. The input to plan-aware start (`sequence_core::failover::pick_start`).
pub fn worst_used(snapshots: &[LimitSnapshot], provider: &str, now: i64) -> Option<f64> {
    // Seat-based Codex plans spend credits only past their plan windows: the credit cap blocks only a plan without them
    // (T3 Code's `exhaustedUsageWindow`).
    let has_plan_windows = snapshots
        .iter()
        .any(|s| s.provider == provider && s.scope.as_deref() != Some(CREDIT_SCOPE));
    snapshots
        .iter()
        .filter(|s| s.provider == provider)
        .filter(|s| !(has_plan_windows && s.scope.as_deref() == Some(CREDIT_SCOPE)))
        .filter(|s| {
            matches!(
                Freshness::of(s.observed_at, now),
                Freshness::Live | Freshness::Recent
            )
        })
        .map(|s| match s.resets_at {
            Some(r) if r <= now => 0.0,
            _ => s.used_pct,
        })
        .max_by(|a, b| a.total_cmp(b))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Block {
    pub start: i64,
    pub end: i64,
    pub active: bool,
    pub tokens: Tagged<u64>,
    pub cost_usd: Tagged<f64>,
    pub burn_tokens_per_min: Tagged<f64>,
    pub projected_tokens: Option<Tagged<u64>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeriesPoint {
    pub day: String,
    pub provider: String,
    pub tokens: u64,
    pub cost_usd: f64,
}

/// What was spent today and this month (local days), priced as the summary prices it; tokens of models with no price are
/// beside the sums, never in them as $0.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Spend {
    pub today_usd: f64,
    pub month_usd: f64,
    pub unpriced_tokens: u64,
    /// This month's priced spend of each Pilot, from the sessions stamped with it ([`Usage::set_session_pilot`]).
    #[serde(default)]
    #[serde(alias = "captains")]
    pub pilots: std::collections::BTreeMap<String, f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageSummary {
    pub days: u32,
    pub series: Vec<SeriesPoint>,
    pub total_tokens: Tagged<u64>,
    pub api_equivalent_usd: Tagged<f64>,
    pub cache_hit_ratio: Tagged<f64>,
    pub burn_rate_tokens_per_min: Option<Tagged<f64>>,
    pub active_block: Option<Block>,
    pub limits: Vec<LimitSnapshot>,
    pub unpriced_models: Vec<String>,
    /// Tokens from requests whose model has no known API price.
    #[serde(default)]
    pub unpriced_tokens: u64,
    pub pricing_snapshot: String,
    pub sessions: Tagged<SessionCounts>,
    pub by_project: Vec<ProjectRow>,
    pub by_agent: Vec<AgentRow>,
    pub prior: PeriodTotals,
    pub limit_hits: Vec<LimitHit>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SchedulerInput {
    pub enabled: bool,
    pub usage: SchedulerUsage,
    pub explicit_model: String,
    pub eligible_models: Vec<SchedulerModel>,
    pub manual_override: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SchedulerUsage {
    Known {
        remaining_pct: f64,
        reset_in_secs: i64,
    },
    Stale,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchedulerModel {
    pub id: String,
    pub tier: SchedulerTier,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulerTier {
    Conservative,
    Stronger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulerReason {
    ManualOverride,
    Disabled,
    StaleUsage,
    UnknownUsage,
    InvalidUsage,
    LowRemaining,
    NearReset,
    ExplicitSelection,
    EligibleModelUnavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchedulerDecision {
    pub model: String,
    pub reason: SchedulerReason,
}

pub fn usage_scheduler_decide(input: &SchedulerInput) -> SchedulerDecision {
    let choose = |model: &str, reason| SchedulerDecision {
        model: model.to_owned(),
        reason,
    };
    if let Some(model) = &input.manual_override {
        return choose(model, SchedulerReason::ManualOverride);
    }
    if !input.enabled {
        return choose(&input.explicit_model, SchedulerReason::Disabled);
    }
    let (remaining_pct, reset_in_secs) = match input.usage {
        SchedulerUsage::Known {
            remaining_pct,
            reset_in_secs,
        } if remaining_pct.is_finite()
            && (0.0..=100.0).contains(&remaining_pct)
            && reset_in_secs >= 0 =>
        {
            (remaining_pct, reset_in_secs)
        }
        SchedulerUsage::Known { .. } => {
            return choose(&input.explicit_model, SchedulerReason::InvalidUsage)
        }
        SchedulerUsage::Stale => return choose(&input.explicit_model, SchedulerReason::StaleUsage),
        SchedulerUsage::Unknown => {
            return choose(&input.explicit_model, SchedulerReason::UnknownUsage)
        }
    };
    let tier = if remaining_pct <= 20.0 {
        Some((SchedulerTier::Conservative, SchedulerReason::LowRemaining))
    } else if reset_in_secs <= 15 * 60 {
        Some((SchedulerTier::Stronger, SchedulerReason::NearReset))
    } else {
        None
    };
    match tier.and_then(|(tier, reason)| {
        input
            .eligible_models
            .iter()
            .find(|model| model.tier == tier)
            .map(|model| (&model.id, reason))
    }) {
        Some((model, reason)) => choose(model, reason),
        None if tier.is_some() => choose(
            &input.explicit_model,
            SchedulerReason::EligibleModelUnavailable,
        ),
        None => choose(&input.explicit_model, SchedulerReason::ExplicitSelection),
    }
}

#[cfg(test)]
mod usage_scheduler_tests {
    use super::*;

    fn input(usage: SchedulerUsage) -> SchedulerInput {
        SchedulerInput {
            enabled: true,
            usage,
            explicit_model: "balanced".into(),
            eligible_models: vec![
                SchedulerModel {
                    id: "economy".into(),
                    tier: SchedulerTier::Conservative,
                },
                SchedulerModel {
                    id: "expert".into(),
                    tier: SchedulerTier::Stronger,
                },
            ],
            manual_override: None,
        }
    }

    #[test]
    fn usage_scheduler_disabled_keeps_explicit_selection() {
        let mut input = input(SchedulerUsage::Known {
            remaining_pct: 80.0,
            reset_in_secs: 60,
        });
        input.enabled = false;
        let decision = usage_scheduler_decide(&input);
        assert_eq!(decision.model, "balanced");
        assert_eq!(decision.reason, SchedulerReason::Disabled);
    }

    #[test]
    fn usage_scheduler_near_reset_with_spare_usage_selects_stronger_model() {
        let decision = usage_scheduler_decide(&input(SchedulerUsage::Known {
            remaining_pct: 80.0,
            reset_in_secs: 600,
        }));
        assert_eq!(decision.model, "expert");
        assert_eq!(decision.reason, SchedulerReason::NearReset);
    }

    #[test]
    fn usage_scheduler_low_remaining_selects_conservative_model() {
        let decision = usage_scheduler_decide(&input(SchedulerUsage::Known {
            remaining_pct: 10.0,
            reset_in_secs: 3600,
        }));
        assert_eq!(decision.model, "economy");
        assert_eq!(decision.reason, SchedulerReason::LowRemaining);
    }

    #[test]
    fn usage_scheduler_stale_usage_keeps_explicit_selection() {
        let decision = usage_scheduler_decide(&input(SchedulerUsage::Stale));
        assert_eq!(decision.model, "balanced");
        assert_eq!(decision.reason, SchedulerReason::StaleUsage);
    }

    #[test]
    fn usage_scheduler_unknown_usage_keeps_explicit_selection() {
        let decision = usage_scheduler_decide(&input(SchedulerUsage::Unknown));
        assert_eq!(decision.model, "balanced");
        assert_eq!(decision.reason, SchedulerReason::UnknownUsage);
    }

    #[test]
    fn usage_scheduler_manual_override_always_wins() {
        let mut input = input(SchedulerUsage::Known {
            remaining_pct: 1.0,
            reset_in_secs: 60,
        });
        input.manual_override = Some("hand-picked".into());
        let decision = usage_scheduler_decide(&input);
        assert_eq!(decision.model, "hand-picked");
        assert_eq!(decision.reason, SchedulerReason::ManualOverride);
    }
    #[test]
    fn usage_scheduler_invalid_usage_keeps_explicit_selection() {
        for (remaining_pct, reset_in_secs) in [
            (f64::NAN, 0),
            (f64::INFINITY, 0),
            (f64::NEG_INFINITY, 0),
            (-0.1, 0),
            (100.1, 0),
            (50.0, -1),
        ] {
            let decision = usage_scheduler_decide(&input(SchedulerUsage::Known {
                remaining_pct,
                reset_in_secs,
            }));
            assert_eq!(decision.model, "balanced");
            assert_eq!(decision.reason, SchedulerReason::InvalidUsage);
        }
    }

    #[test]
    fn usage_scheduler_threshold_boundaries() {
        for (remaining_pct, reset_in_secs, model, reason) in [
            (20.0, 900, "economy", SchedulerReason::LowRemaining),
            (20.1, 900, "expert", SchedulerReason::NearReset),
            (20.1, 901, "balanced", SchedulerReason::ExplicitSelection),
        ] {
            let decision = usage_scheduler_decide(&input(SchedulerUsage::Known {
                remaining_pct,
                reset_in_secs,
            }));
            assert_eq!(decision.model, model);
            assert_eq!(decision.reason, reason);
        }
    }

    #[test]
    fn usage_scheduler_manual_override_wins_in_all_states() {
        let mut i = input(SchedulerUsage::Known {
            remaining_pct: 1.0,
            reset_in_secs: 60,
        });
        i.enabled = false;
        i.manual_override = Some("hand-picked".into());
        assert_eq!(usage_scheduler_decide(&i).model, "hand-picked");
        i.enabled = true;
        assert_eq!(usage_scheduler_decide(&i).model, "hand-picked");
        i.usage = SchedulerUsage::Stale;
        assert_eq!(usage_scheduler_decide(&i).model, "hand-picked");
    }

    #[test]
    fn usage_scheduler_boundaries_and_invalid_inputs_fail_closed() {
        for (remaining_pct, reset_in_secs, expected) in [
            (20.0, 900, "economy"),
            (20.01, 900, "expert"),
            (80.0, 901, "balanced"),
            (0.0, 0, "economy"),
            (100.0, 0, "expert"),
            (-1.0, 0, "balanced"),
            (101.0, 0, "balanced"),
            (f64::NAN, 0, "balanced"),
            (f64::INFINITY, 0, "balanced"),
            (10.0, -1, "balanced"),
        ] {
            let i = input(SchedulerUsage::Known {
                remaining_pct,
                reset_in_secs,
            });
            assert_eq!(usage_scheduler_decide(&i).model, expected);
        }
    }

    #[test]
    fn usage_scheduler_missing_eligible_tier_keeps_explicit_selection() {
        for usage in [
            SchedulerUsage::Known {
                remaining_pct: 20.0,
                reset_in_secs: 900,
            },
            SchedulerUsage::Known {
                remaining_pct: 80.0,
                reset_in_secs: 900,
            },
        ] {
            let mut input = input(usage);
            input.eligible_models.clear();
            let decision = usage_scheduler_decide(&input);
            assert_eq!(decision.model, "balanced");
            assert_eq!(decision.reason, SchedulerReason::EligibleModelUnavailable);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionCounts {
    pub total: u64,
    pub main: u64,
    pub subagent: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectRow {
    pub project: String,
    /// Original log project key(s), retained for a full-path tooltip. Claude's encoded project
    /// keys are lossy: hyphens can mean either a path separator or a literal hyphen.
    #[serde(default)]
    pub project_path: String,
    pub tokens: u64,
    pub cost_usd: f64,
    pub share: f64,
    pub sessions: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    Main,
    Subagent,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentRow {
    pub provider: String,
    pub model: String,
    pub agent: AgentKind,
    pub tokens: u64,
    pub cost_usd: f64,
    pub sessions: u64,
    pub calls: u64,
    pub avg_call_tokens: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PeriodTotals {
    pub days: u32,
    pub tokens: u64,
    pub api_equivalent_usd: f64,
    pub sessions: u64,
}

/// A window at or over 100 % whose reset is still ahead. `waiting_chats` are threads held on it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LimitHit {
    pub provider: String,
    pub account_id: String,
    pub window: WindowKind,
    pub used_pct: f64,
    pub resets_at: Option<i64>,
    pub observed_at: i64,
    pub source: Source,
    pub waiting_chats: u64,
    #[serde(default)]
    pub via: Option<LimitVia>,
    #[serde(default)]
    pub note: Option<LimitNote>,
}

/// `--settings` JSON for a Claude spawn that reports the statusline to `seqd statusline`. Passed per
/// run; the CLI's own settings files are never rewritten.
pub fn statusline_settings(seqd: &Path, account_id: &str, data: Option<&Path>) -> String {
    // cmd.exe does not understand single quotes; double quotes work in cmd and in bash.
    let q = if cfg!(windows) { '"' } else { '\'' };
    let mut cmd = format!(
        "{q}{}{q} statusline --account {q}{account_id}{q}",
        seqd.display()
    );
    if let Some(d) = data {
        cmd.push_str(&format!(" --data {q}{}{q}", d.display()));
    }
    serde_json::json!({"statusLine": {"type": "command", "command": cmd}}).to_string()
}

/// A callback for seq-providers' `LimitSink`: stores each Claude `rate_limit_event` line and each
/// Codex `{"rateLimits": ...}` payload (app-server read or update) for `account_id`. `with_usage` lends the store to
/// the callback under the caller's own lock, so the lock type stays the caller's.
pub fn live_sink(
    with_usage: impl Fn(&mut dyn FnMut(&Usage)) + Send + Sync + 'static,
    account_id: &str,
) -> std::sync::Arc<dyn Fn(&str) + Send + Sync> {
    let account = account_id.to_string();
    std::sync::Arc::new(move |line: &str| {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        with_usage(&mut |u| {
            let _ = u.ingest_claude_live(line, &account, now);
            let _ = u.ingest_codex_live(line, &account, now);
        });
    })
}

/// Highest of 80 / 95 / 100 that `cur` reached and `prev` had not (for `usage://threshold`).
pub fn crossed_threshold(prev: Option<f64>, cur: f64) -> Option<u8> {
    let p = prev.unwrap_or(0.0);
    [100u8, 95, 80]
        .into_iter()
        .find(|t| cur >= *t as f64 && p < *t as f64)
}

fn session_counts<E: EvFields>(evs: &[E]) -> SessionCounts {
    use std::collections::HashSet;
    let main: HashSet<(&str, &str)> = evs.iter().map(|e| (e.provider(), e.session_id())).collect();
    let sub: HashSet<(&str, &str)> = evs
        .iter()
        .filter(|e| e.sidechain())
        .map(|e| (e.session_id(), e.agent_id()))
        .collect();
    SessionCounts {
        total: (main.len() + sub.len()) as u64,
        main: main.len() as u64,
        subagent: sub.len() as u64,
    }
}

/// Tokens, cost and sessions per project, largest first.
pub fn by_project<E: EvFields>(evs: &[E]) -> Vec<ProjectRow> {
    use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
    type ProjectAcc<'a> = (u64, f64, HashSet<(&'a str, &'a str)>, BTreeSet<String>);
    let total: u64 = evs.iter().map(|e| e.tokens()).sum();
    let parents: HashMap<(&str, &str), &str> = evs
        .iter()
        .filter(|e| !e.sidechain() && !is_subagents_project(e.project()))
        .map(|e| ((e.provider(), e.session_id()), e.project()))
        .collect();
    // Codex stores real working directories, while Claude stores a lossy encoded directory key.
    // When both logs identify the same path, use the real path's basename and merge their rows.
    let mut claude_paths = HashMap::<String, &str>::new();
    let mut ambiguous_claude_paths = HashSet::new();
    for e in evs
        .iter()
        .filter(|e| e.project().contains('/') || e.project().contains('\\'))
    {
        let key = claude_project_key(e.project());
        if let Some(existing) = claude_paths.get(&key) {
            if *existing != e.project() {
                ambiguous_claude_paths.insert(key);
            }
        } else {
            claude_paths.insert(key, e.project());
        }
    }
    for key in ambiguous_claude_paths {
        claude_paths.remove(&key);
    }
    let mut m: BTreeMap<String, ProjectAcc<'_>> = BTreeMap::new();
    for e in evs {
        let raw = if is_subagents_project(e.project()) {
            parents
                .get(&(e.provider(), e.session_id()))
                .copied()
                .unwrap_or_else(|| e.project())
        } else {
            e.project()
        };
        let canonical = claude_paths.get(raw).copied().unwrap_or(raw);
        let name = friendly_project_name(canonical);
        let r = m.entry(name).or_default();
        r.0 += e.tokens();
        r.1 += e.cost_usd().unwrap_or(0.0);
        r.2.insert((e.provider(), e.session_id()));
        r.3.insert(e.project().to_string());
        r.3.insert(raw.to_string());
        r.3.insert(canonical.to_string());
    }
    let mut v: Vec<ProjectRow> = m
        .into_iter()
        .map(|(p, (t, c, s, paths))| ProjectRow {
            project: p,
            project_path: paths.into_iter().collect::<Vec<_>>().join("\n"),
            tokens: t,
            cost_usd: c,
            share: if total == 0 {
                0.0
            } else {
                t as f64 / total as f64
            },
            sessions: s.len() as u64,
        })
        .collect();
    v.sort_by(|a, b| b.tokens.cmp(&a.tokens).then(a.project.cmp(&b.project)));
    v
}

fn is_subagents_project(project: &str) -> bool {
    project.eq_ignore_ascii_case("subagents")
}

fn claude_project_key(path: &str) -> String {
    path.chars()
        .map(|c| {
            if matches!(c, ':' | '/' | '\\' | '_') {
                '-'
            } else {
                c
            }
        })
        .collect()
}

/// Use the final filesystem component where available. Claude's project directory key replaces
/// separators and colons with `-` (underscores also appear as `-` in observed Windows logs); since
/// literal hyphens are preserved, its original path is
/// ambiguous. For those keys we expose the final encoded component as the best available name and
/// retain the full key for the UI tooltip.
pub fn friendly_project_name(project: &str) -> String {
    if is_subagents_project(project) {
        return "Sub-agents".into();
    }
    let trimmed = project.trim_end_matches(&['/', '\\'][..]);
    if trimmed.contains('/') || trimmed.contains('\\') {
        if let Some(name) = Path::new(trimmed).file_name().and_then(|x| x.to_str()) {
            if !name.is_empty() {
                return name.to_string();
            }
        }
    }
    let tail = trimmed
        .rsplit('-')
        .find(|part| !part.is_empty())
        .unwrap_or(trimmed);
    if tail.is_empty() {
        "Unknown project".into()
    } else {
        tail.into()
    }
}

/// Tokens per provider, model and main/sub-agent, largest first.
pub fn by_agent<E: EvFields>(evs: &[E]) -> Vec<AgentRow> {
    use std::collections::{BTreeMap, HashSet};
    type Acc<'a> = (u64, f64, HashSet<(&'a str, &'a str)>, u64);
    let mut m: BTreeMap<(&str, &str, bool), Acc> = BTreeMap::new();
    for e in evs {
        let r = m
            .entry((e.provider(), e.model(), e.sidechain()))
            .or_default();
        r.0 += e.tokens();
        r.1 += e.cost_usd().unwrap_or(0.0);
        r.2.insert((e.session_id(), e.agent_id()));
        r.3 += e.calls();
    }
    let mut v: Vec<AgentRow> = m
        .into_iter()
        .map(|((p, model, side), (t, c, s, n))| AgentRow {
            provider: p.into(),
            model: model.into(),
            agent: if side {
                AgentKind::Subagent
            } else {
                AgentKind::Main
            },
            tokens: t,
            cost_usd: c,
            sessions: s.len() as u64,
            calls: n,
            avg_call_tokens: t.checked_div(n).unwrap_or(0),
        })
        .collect();
    v.sort_by(|a, b| b.tokens.cmp(&a.tokens).then(a.model.cmp(&b.model)));
    v
}

/// One usage row as [`Usage::each_event`] reads it: what a summary counts, borrowed from the database.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EventRef<'a> {
    pub ts: i64,
    pub provider: &'a str,
    pub account_id: &'a str,
    pub model: &'a str,
    /// [`UsageEvent::tokens`].
    pub tokens: u64,
    /// Priced on read when the row was not, as [`Usage::events`] does.
    pub cost_usd: Option<f64>,
}

/// One provider's share of a [`CostRollup`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderCost {
    pub provider: String,
    pub tokens: u64,
    /// API-equivalent dollars of its priced rows; `None` when none is priced (never $0 for the unknown).
    pub usd: Option<f64>,
    pub unpriced_tokens: u64,
}

/// One period's tokens and API-equivalent dollars, the Command Center's Usage and cost station. Rows whose model has
/// no price are counted beside the dollars (`unpriced_*`), never in them as $0.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CostRollup {
    /// The period's start, epoch ms.
    pub since: i64,
    pub tokens: u64,
    /// `None` when no row of the period is priced.
    pub usd: Option<f64>,
    pub unpriced_rows: usize,
    pub unpriced_tokens: u64,
    /// The models with no price, sorted.
    pub unpriced_models: Vec<String>,
    /// Largest by tokens first.
    pub providers: Vec<ProviderCost>,
}

/// [`CostRollup`] of the rows at or after `since`.
pub fn cost_rollup(evs: &[UsageEvent], since: i64) -> CostRollup {
    let mut tally = CostTally::new(since);
    for e in evs.iter().filter(|e| e.ts >= since) {
        tally.add(&e.provider, &e.model, e.tokens(), e.cost_usd);
    }
    tally.finish()
}

/// A [`CostRollup`] taken a row at a time, in the rows' order, from rows that need not be held.
#[derive(Debug, Default)]
pub struct CostTally {
    r: CostRollup,
    models: std::collections::BTreeSet<String>,
}

impl CostTally {
    pub fn new(since: i64) -> Self {
        CostTally {
            r: CostRollup {
                since,
                ..CostRollup::default()
            },
            models: Default::default(),
        }
    }

    /// The period's start: the caller adds only rows at or after it.
    pub fn since(&self) -> i64 {
        self.r.since
    }

    pub fn add(&mut self, provider: &str, model: &str, tokens: u64, cost_usd: Option<f64>) {
        let r = &mut self.r;
        let add = |usd: &mut Option<f64>, c: f64| *usd = Some(usd.unwrap_or(0.0) + c);
        r.tokens += tokens;
        let at = match r.providers.iter().position(|p| p.provider == provider) {
            Some(i) => i,
            None => {
                r.providers.push(ProviderCost {
                    provider: provider.to_owned(),
                    tokens: 0,
                    usd: None,
                    unpriced_tokens: 0,
                });
                r.providers.len() - 1
            }
        };
        let p = &mut r.providers[at];
        p.tokens += tokens;
        match cost_usd {
            Some(c) => {
                add(&mut r.usd, c);
                add(&mut p.usd, c);
            }
            None => {
                r.unpriced_rows += 1;
                r.unpriced_tokens += tokens;
                p.unpriced_tokens += tokens;
                if !self.models.contains(model) {
                    self.models.insert(model.to_owned());
                }
            }
        }
    }

    pub fn finish(self) -> CostRollup {
        let mut r = self.r;
        r.unpriced_models = self.models.into_iter().collect();
        r.providers
            .sort_by(|a, b| b.tokens.cmp(&a.tokens).then(a.provider.cmp(&b.provider)));
        r
    }
}

/// Whether a class of the matrix has been measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClassStatus {
    /// Rows of Nova's own runs carry this class.
    Measured,
    /// No row carries it yet: the cell is still a bench figure or an estimate.
    Empty,
    /// The `unknown` class with rows in it: usage no run claimed (CLI logs, rows older than the class column).
    Unattributed,
}

/// One row of the cost matrix: everything recorded under one [`RunClass`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClassRow {
    pub class: RunClass,
    /// Rows written by Nova's own runs (`source: run`); a run reports its usage once per turn.
    pub runs: usize,
    /// Rows from a CLI's own log (`source: log`) that carry the class (a run's request the log scan counted first).
    pub log_rows: usize,
    pub input: u64,
    pub output: u64,
    pub cache_write: u64,
    pub cache_read: u64,
    /// Input, output and both cache kinds.
    pub tokens: u64,
    /// API-equivalent dollars of the priced rows; `None` when no row of the class is priced.
    pub usd: Option<f64>,
    /// Rows whose model the price list does not know (left out of `usd`, never counted as $0).
    pub unpriced: usize,
    /// Cache reads as a share of the context tokens sent (input + cache read + cache write); `None` without rows.
    pub cache_hit: Option<f64>,
    pub status: ClassStatus,
}

/// The cost matrix: one row per [`RunClass`] in [`RunClass::ALL`] order, empty ones included, so a reader sees which
/// cells are measured and which are not. Sums are exactly the rows': a row lands in exactly one class.
pub fn by_class(evs: &[UsageEvent]) -> Vec<ClassRow> {
    RunClass::ALL
        .into_iter()
        .map(|class| {
            let mut r = ClassRow {
                class,
                runs: 0,
                log_rows: 0,
                input: 0,
                output: 0,
                cache_write: 0,
                cache_read: 0,
                tokens: 0,
                usd: None,
                unpriced: 0,
                cache_hit: None,
                status: ClassStatus::Empty,
            };
            let mut usd = 0.0;
            let mut priced = 0;
            for e in evs.iter().filter(|e| e.task_class == class) {
                match e.source {
                    Source::Run => r.runs += 1,
                    _ => r.log_rows += 1,
                }
                r.input += e.input;
                r.output += e.output;
                r.cache_write += e.cache_write;
                r.cache_read += e.cache_read;
                r.tokens += e.tokens();
                match e.cost_usd {
                    Some(c) => {
                        usd += c;
                        priced += 1;
                    }
                    None => r.unpriced += 1,
                }
            }
            r.usd = (priced > 0).then_some(usd);
            let context = r.input + r.cache_read + r.cache_write;
            r.cache_hit = (context > 0).then(|| r.cache_read as f64 / context as f64);
            r.status = match (class, r.runs + r.log_rows) {
                (_, 0) => ClassStatus::Empty,
                (RunClass::Unknown, _) => ClassStatus::Unattributed,
                _ => ClassStatus::Measured,
            };
            r
        })
        .collect()
}

/// `ts BETWEEN` (not `ABS(ts-?6)<=?7`, which no index can seek) lets the `(session_id, ts)` index answer the session
/// branch with a range seek, so an insert does not walk every earlier row of its session.
/// Check both feed keys before matching by time. Only an unpaired row can accept a new key.
/// Check the exact timestamp and counters for zero-total logs too. Old keys omitted the delta,
/// and moving history to another account leaves its previous account id in the key.
const OTHER_FEED_SQL: &str = "SELECT id FROM usage_events WHERE provider=?1 AND account_id=?2 AND (
    dedupe_key=?16 OR paired_key=?16 OR
    (?4<>'' AND request_id=?4 AND (source<>?3 OR paired_key IS NOT NULL)) OR
    (?1='codex' AND ?4<>'' AND dedupe_key=?4) OR
    (?5<>'' AND session_id=?5 AND ts BETWEEN ?6-?7 AND ?6+?7
        AND model=?8 AND input=?9 AND output=?10 AND cache_write=?11 AND cache_read=?12 AND reasoning=?13
        AND sidechain=?14 AND agent_id=?15
        AND NOT EXISTS (SELECT 1 FROM claude_turn_messages WHERE event_id=usage_events.id)
        AND ((source<>?3 AND paired_key IS NULL AND
            (?4='' OR (request_id='' AND (provider<>'codex' OR source<>'log'
                OR dedupe_key='codex:'||session_id||':0' OR dedupe_key GLOB 'codex-delta:*'))))
          OR (?1='codex' AND source='log' AND ?3='log' AND ?4='' AND ts=?6
              AND (dedupe_key='codex:'||session_id||':0' OR dedupe_key GLOB 'codex-delta:*')))))
    ORDER BY (dedupe_key=?16 OR paired_key IS ?16) DESC,
        ((request_id=?4 OR dedupe_key=?4) AND ?4<>'') DESC, (source=?3) DESC, id LIMIT 1";

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS usage_events(id INTEGER PRIMARY KEY, provider TEXT NOT NULL, account_id TEXT NOT NULL,
  session_id TEXT, project TEXT, model TEXT NOT NULL, ts INTEGER NOT NULL, day TEXT NOT NULL,
  input INTEGER NOT NULL, output INTEGER NOT NULL, cache_write INTEGER NOT NULL, cache_read INTEGER NOT NULL,
  reasoning INTEGER NOT NULL, cost_usd REAL, cost_source TEXT NOT NULL, dedupe_key TEXT NOT NULL UNIQUE);
-- Every column `Usage::each_event` reads, after `ts`: the Usage view's 90 days are read from this index alone (200k rows,
-- 119 ms through a plain `ts` index and a row lookup each). It serves every `ts` range the plain index served.
CREATE INDEX IF NOT EXISTS usage_events_ts_cover ON usage_events(ts, provider, account_id, model, input, output,
  cache_write, cache_read, cost_usd);
CREATE TABLE IF NOT EXISTS claude_turn_messages(message_id TEXT NOT NULL, event_id INTEGER NOT NULL,
  PRIMARY KEY(message_id, event_id));
CREATE INDEX IF NOT EXISTS claude_turn_event ON claude_turn_messages(event_id);
CREATE TABLE IF NOT EXISTS limit_snapshots(provider TEXT NOT NULL, account_id TEXT NOT NULL, window_kind TEXT NOT NULL,
  used_pct REAL NOT NULL, resets_at INTEGER, source TEXT NOT NULL, observed_at INTEGER NOT NULL,
  via TEXT, note TEXT NOT NULL DEFAULT '', scope TEXT NOT NULL DEFAULT '',
  PRIMARY KEY(provider, account_id, window_kind, note, scope, observed_at));
CREATE TABLE IF NOT EXISTS limit_probes(provider TEXT NOT NULL, account_id TEXT NOT NULL, reason TEXT NOT NULL,
  checked_at INTEGER NOT NULL, PRIMARY KEY(provider, account_id));
CREATE TABLE IF NOT EXISTS ingest_cursors(path TEXT PRIMARY KEY, inode INTEGER NOT NULL, offset INTEGER NOT NULL,
  mtime INTEGER NOT NULL, state TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS daily_rollup(day TEXT NOT NULL, provider TEXT NOT NULL, account_id TEXT NOT NULL,
  model TEXT NOT NULL, project TEXT NOT NULL, events INTEGER NOT NULL, input INTEGER NOT NULL, output INTEGER NOT NULL,
  cache_write INTEGER NOT NULL, cache_read INTEGER NOT NULL, cost_usd REAL NOT NULL, unpriced INTEGER NOT NULL,
  PRIMARY KEY(day, provider, account_id, model, project));
CREATE TABLE IF NOT EXISTS limit_waiting(thread_id INTEGER PRIMARY KEY, account_id TEXT NOT NULL, since INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS session_captains(session_id TEXT PRIMARY KEY, captain TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS session_speakers(session_id TEXT NOT NULL, since INTEGER NOT NULL, speaker TEXT,
  PRIMARY KEY(session_id, since));
";

fn migrate(db: &Connection) -> rusqlite::Result<()> {
    let has_via = db
        .prepare("SELECT 1 FROM pragma_table_info('limit_snapshots') WHERE name='via'")?
        .exists([])?;
    if !has_via {
        db.execute_batch("ALTER TABLE limit_snapshots ADD COLUMN via TEXT")?;
    }
    let has_note = db
        .prepare("SELECT 1 FROM pragma_table_info('limit_snapshots') WHERE name='note'")?
        .exists([])?;
    if !has_note {
        // `note` joins the primary key (an Opus-only weekly window must not replace the all-models one).
        db.execute_batch(
            "CREATE TABLE limit_snapshots_v4(provider TEXT NOT NULL, account_id TEXT NOT NULL, window_kind TEXT NOT NULL,
               used_pct REAL NOT NULL, resets_at INTEGER, source TEXT NOT NULL, observed_at INTEGER NOT NULL,
               via TEXT, note TEXT NOT NULL DEFAULT '',
               PRIMARY KEY(provider, account_id, window_kind, note, observed_at));
             INSERT INTO limit_snapshots_v4(provider,account_id,window_kind,used_pct,resets_at,source,observed_at,via)
               SELECT provider,account_id,window_kind,used_pct,resets_at,source,observed_at,via FROM limit_snapshots;
             DROP TABLE limit_snapshots;
             ALTER TABLE limit_snapshots_v4 RENAME TO limit_snapshots;",
        )?;
    }
    let has_scope = db
        .prepare("SELECT 1 FROM pragma_table_info('limit_snapshots') WHERE name='scope'")?
        .exists([])?;
    if !has_scope {
        // `scope` joins the primary key ("Weekly \u{b7} Fable" must not replace the all-models weekly window).
        db.execute_batch(
            "CREATE TABLE limit_snapshots_v5(provider TEXT NOT NULL, account_id TEXT NOT NULL, window_kind TEXT NOT NULL,
               used_pct REAL NOT NULL, resets_at INTEGER, source TEXT NOT NULL, observed_at INTEGER NOT NULL,
               via TEXT, note TEXT NOT NULL DEFAULT '', scope TEXT NOT NULL DEFAULT '',
               PRIMARY KEY(provider, account_id, window_kind, note, scope, observed_at));
             INSERT INTO limit_snapshots_v5(provider,account_id,window_kind,used_pct,resets_at,source,observed_at,via,note)
               SELECT provider,account_id,window_kind,used_pct,resets_at,source,observed_at,via,note FROM limit_snapshots;
             DROP TABLE limit_snapshots;
             ALTER TABLE limit_snapshots_v5 RENAME TO limit_snapshots;",
        )?;
    }
    // `tail`: hex of the last bytes before the offset (they end in a newline), so a file replaced
    // under the same name (and, on Windows, the same zero "inode") is told apart from one that only
    // grew. `head` (the first bytes) is what earlier builds stored; it cannot tell Claude logs
    // apart (they all start with the same queue-operation line), so it is only read for rows that
    // have no `tail` yet, and every ingest rewrites the row with a `tail` and an empty `head`.
    for col in ["head", "tail"] {
        let has = db
            .prepare("SELECT 1 FROM pragma_table_info('ingest_cursors') WHERE name=?1")?
            .exists([col])?;
        if !has {
            db.execute_batch(&format!(
                "ALTER TABLE ingest_cursors ADD COLUMN {col} TEXT NOT NULL DEFAULT ''"
            ))?;
        }
    }
    for (col, ddl) in [
        ("sidechain", "sidechain INTEGER NOT NULL DEFAULT 0"),
        ("agent_id", "agent_id TEXT NOT NULL DEFAULT ''"),
        ("source", "source TEXT NOT NULL DEFAULT 'log'"),
        ("request_id", "request_id TEXT NOT NULL DEFAULT ''"),
        ("paired_key", "paired_key TEXT"),
        // user_version 2: the kind of run that wrote the row. Every older row reads as `unknown`.
        ("task_class", "task_class TEXT NOT NULL DEFAULT 'unknown'"),
    ] {
        let has = db
            .prepare("SELECT 1 FROM pragma_table_info('usage_events') WHERE name=?1")?
            .exists([col])?;
        if !has {
            db.execute_batch(&format!("ALTER TABLE usage_events ADD COLUMN {ddl}"))?;
        }
    }
    // `usage_events_ts_cover` (SCHEMA) replaces the plain `ts` index an older build made, and makes again if it opens the file.
    let plain_ts = db
        .prepare("SELECT 1 FROM sqlite_master WHERE type='index' AND name='usage_events_ts'")?
        .exists([])?;
    if plain_ts {
        db.execute_batch("DROP INDEX usage_events_ts")?;
    }
    // The cross-feed duplicate check looks rows up by request id or by session and time.
    db.execute_batch(
        "CREATE INDEX IF NOT EXISTS usage_events_request ON usage_events(request_id);
         CREATE INDEX IF NOT EXISTS usage_events_session ON usage_events(session_id, ts);
         CREATE INDEX IF NOT EXISTS usage_events_paired ON usage_events(paired_key) WHERE paired_key IS NOT NULL;",
    )?;
    // user_version 1: earlier builds turned any log text containing "limit reached" into a 100 %
    // window with no reset. Real error lines carry a reset, so reset-less log windows are dropped once.
    let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version < 1 {
        db.execute_batch(
            "DELETE FROM limit_snapshots WHERE via='log' AND resets_at IS NULL;
             PRAGMA user_version = 1;",
        )?;
    }
    // user_version 2: `usage_events.task_class` (added above, idempotently, for a database of any age).
    if version < 2 {
        db.execute_batch("PRAGMA user_version = 2;")?;
    }
    Ok(())
}

fn enum_str<T: Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_default()
}
fn enum_from<T: for<'a> Deserialize<'a>>(s: &str) -> Option<T> {
    serde_json::from_value(serde_json::Value::String(s.into())).ok()
}

/// What a log root is: which parser and which account it belongs to.
#[derive(Debug, Clone)]
pub struct LogRoot {
    pub provider: String,
    pub account_id: String,
    /// `<CLAUDE_CONFIG_DIR>/projects` or `<CODEX_HOME>/sessions`.
    pub dir: PathBuf,
}

impl LogRoot {
    pub fn claude(account_id: &str, config_dir: &Path) -> Self {
        LogRoot {
            provider: "claude".into(),
            account_id: account_id.into(),
            dir: config_dir.join("projects"),
        }
    }
    pub fn codex(account_id: &str, codex_home: &Path) -> Self {
        LogRoot {
            provider: "codex".into(),
            account_id: account_id.into(),
            dir: codex_home.join("sessions"),
        }
    }
    /// Active logs, newest write first. Only discovery: the transcript reader validates the layout and opens the file.
    pub fn transcripts(&self) -> impl Iterator<Item = PathBuf> {
        Self::newest(std::iter::once(self.dir.clone()).filter(|dir| !dir.is_symlink()))
    }

    fn newest(dirs: impl Iterator<Item = PathBuf>) -> impl Iterator<Item = PathBuf> {
        use std::cmp::Reverse;
        use std::collections::BinaryHeap;
        let mut files = vec![];
        for dir in dirs {
            jsonl_files(&dir, &mut files);
        }
        // A page or a budgeted usage scan usually consumes only a small part of this walk.
        let mut heap: BinaryHeap<_> = files
            .into_iter()
            .map(|p| {
                let at = p.symlink_metadata().and_then(|m| m.modified()).ok();
                (at, Reverse(p))
            })
            .collect();
        std::iter::from_fn(move || heap.pop().map(|(_, Reverse(path))| path))
    }

    /// The folders its logs sit in: for Codex also the flat `archived_sessions` beside `sessions`, where the app moves
    /// a thread it archives (else 90 days of Codex read as none).
    pub fn dirs(&self) -> Vec<PathBuf> {
        let archived = (self.provider == "codex")
            .then(|| self.dir.parent().map(|h| h.join("archived_sessions")))
            .flatten();
        std::iter::once(self.dir.clone()).chain(archived).collect()
    }
}

pub struct Usage {
    db: Connection,
    tz: jiff::tz::TimeZone,
    data_dir: Option<PathBuf>,
}

/// `usage.db` held open for reading across calls: the Usage view reads its 90 days (some 200k rows for a heavy account)
/// on every open, and a fresh connection starts with no pages cached. Each read checks the file is still the one
/// open, and reopens it when it was removed or replaced.
pub struct Reader {
    path: PathBuf,
    tz: jiff::tz::TimeZone,
    open: Option<((Option<std::time::SystemTime>, i64), Usage)>,
}

impl Reader {
    pub fn new(path: impl Into<PathBuf>, tz: jiff::tz::TimeZone) -> Self {
        Reader {
            path: path.into(),
            tz,
            open: None,
        }
    }

    /// The database at `path`, `None` while there is no file there or it cannot be opened (the next read tries again).
    pub fn get(&mut self) -> Option<&Usage> {
        let Ok(m) = std::fs::metadata(&self.path) else {
            self.open = None;
            return None;
        };
        let id = (m.created().ok(), inode(&m));
        if self.open.as_ref().is_none_or(|(held, _)| *held != id) {
            self.open = Usage::open_reader(&self.path, self.tz.clone())
                .ok()
                .map(|u| (id, u));
        }
        self.open.as_ref().map(|(_, u)| u)
    }
}

#[cfg(unix)]
fn inode(m: &std::fs::Metadata) -> i64 {
    use std::os::unix::fs::MetadataExt;
    m.ino() as i64
}
#[cfg(not(unix))]
fn inode(_: &std::fs::Metadata) -> i64 {
    0
}

/// Bytes before the offset remembered to recognise a file again.
const TAIL_BYTES: u64 = 128;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Hex of the last `min(offset, TAIL_BYTES)` bytes before `offset`; empty at offset 0.
fn tail_hex(f: &mut std::fs::File, offset: u64) -> Result<String> {
    let n = offset.min(TAIL_BYTES);
    let mut b = vec![0; n as usize];
    f.seek(SeekFrom::Start(offset - n))?;
    f.read_exact(&mut b)?;
    Ok(hex(&b))
}

/// What a cursor remembers of the bytes it consumed.
enum Memory<'a> {
    /// The bytes just before the offset; the last one is a newline.
    Tail(&'a str),
    /// A row from before `tail`: the first bytes of the file.
    Head(&'a str),
    /// A row from before `head`: nothing to compare, trust the offset.
    None,
}

impl<'a> Memory<'a> {
    fn of(head: &'a str, tail: &'a str) -> Self {
        if !tail.is_empty() {
            Memory::Tail(tail)
        } else if !head.is_empty() {
            Memory::Head(head)
        } else {
            Memory::None
        }
    }
}

/// Does `f` still hold the remembered bytes where they were read?
fn memory_matches(f: &mut std::fs::File, m: Memory, offset: u64) -> bool {
    match m {
        Memory::None => true,
        Memory::Head(h) => {
            let mut b = vec![0; h.len() / 2];
            f.seek(SeekFrom::Start(0)).is_ok() && f.read_exact(&mut b).is_ok() && hex(&b) == h
        }
        Memory::Tail(t) => {
            // Consumed bytes end at a line end; anything else is not a cursor we wrote.
            t.ends_with("0a") && tail_hex(f, offset).is_ok_and(|now| now == t)
        }
    }
}

fn cursor_path(path: &Path) -> String {
    // Windows may return an extended-length path from `read_dir`, while callers
    // commonly pass the equivalent regular path. Use the filesystem's canonical
    // spelling for both cursor reads and writes so SQLite sees the same key.
    #[cfg(windows)]
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    path.to_string_lossy().into_owned()
}

/// Most bytes of a log read at once.
const CHUNK: u64 = 8 * 1024 * 1024;

/// Length of the line that starts at `from` (newline included), counted in small reads; `None` when the file ends first.
fn skip_line(f: &mut std::fs::File, from: u64) -> std::io::Result<Option<usize>> {
    f.seek(SeekFrom::Start(from))?;
    let mut total = 0usize;
    let mut block = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut block)?;
        if n == 0 {
            return Ok(None);
        }
        if let Some(i) = block[..n].iter().position(|b| *b == b'\n') {
            return Ok(Some(total + i + 1));
        }
        total += n;
    }
}

/// Deepest folder a log walk goes into, and most files it collects: the real layouts are two or three levels.
const WALK_DEPTH: usize = 6;
const WALK_FILES: usize = 100_000;

/// Collect `.jsonl` files. Links to folders are not followed (a `..` link would never end), and the walk is bounded.
fn jsonl_files(dir: &Path, out: &mut Vec<PathBuf>) {
    jsonl_files_at(dir, 0, out);
}

fn jsonl_files_at(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        if out.len() >= WALK_FILES {
            return;
        }
        let Ok(ft) = e.file_type() else { continue };
        let p = e.path();
        if ft.is_dir() {
            if depth < WALK_DEPTH {
                jsonl_files_at(&p, depth + 1, out);
            }
        } else if ft.is_file() && p.extension().is_some_and(|x| x == "jsonl") {
            out.push(p);
        }
    }
}

/// The inclusive start of the range of `days` local days ending with `now`'s day in `tz`.
pub fn range_start_in(tz: &jiff::tz::TimeZone, days: u32, now: i64) -> i64 {
    jiff::Timestamp::from_millisecond(now)
        .ok()
        .and_then(|t| {
            let z = t.to_zoned(tz.clone());
            z.date()
                .checked_sub(jiff::Span::new().days(days.max(1) as i64 - 1))
                .ok()
                .and_then(|d| d.to_zoned(tz.clone()).ok())
                .map(|z| z.timestamp().as_millisecond())
        })
        .unwrap_or(now - (days.max(1) as i64 - 1) * 24 * HOUR)
}

impl Usage {
    pub fn open(path: impl AsRef<Path>, tz: jiff::tz::TimeZone) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let db = Connection::open(&path)?;
        // Another connection (the app and `seqd watch` share this file) may hold a short write lock: wait, do not fail.
        db.busy_timeout(Duration::from_secs(5))?;
        db.execute_batch("PRAGMA journal_mode=WAL;")?;
        db.execute_batch(SCHEMA)?;
        migrate(&db)?;
        Ok(Usage {
            db,
            tz,
            data_dir: path.parent().map(Path::to_path_buf),
        })
    }
    /// Open an existing database for reading only: no schema, no migration, no journal change, nothing written (the
    /// weekly habit review reads Nova's database this way). A WAL database nobody has open (no `-wal` file beside it)
    /// is opened `immutable`, so the read leaves no `-wal` or `-shm` file behind; one in use is read through its journal.
    pub fn open_read_only(path: impl AsRef<Path>, tz: jiff::tz::TimeZone) -> Result<Self> {
        let path = path.as_ref();
        let flags = rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
            | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX
            | rusqlite::OpenFlags::SQLITE_OPEN_URI;
        let mut wal = path.as_os_str().to_owned();
        wal.push("-wal");
        let mut uri = String::from("file:");
        let p = path.to_string_lossy().replace('\\', "/");
        if !p.starts_with('/') {
            uri.push_str("///");
        }
        for c in p.chars() {
            match c {
                '%' => uri.push_str("%25"),
                '?' => uri.push_str("%3f"),
                '#' => uri.push_str("%23"),
                ' ' => uri.push_str("%20"),
                c => uri.push(c),
            }
        }
        if !Path::new(&wal).exists() {
            uri.push_str("?immutable=1");
        }
        let db = Connection::open_with_flags(uri, flags)?;
        db.busy_timeout(Duration::from_secs(5))?;
        Ok(Usage {
            db,
            tz,
            data_dir: path.parent().map(Path::to_path_buf),
        })
    }
    /// A read-only connection to keep open beside a live writer: never `immutable`, so every later commit is read.
    /// Its reads come through the OS's file cache (mmap) and a page cache big enough for 90 days of a heavy account's
    /// rows, so a repeated read copies no page it already has.
    fn open_reader(path: &Path, tz: jiff::tz::TimeZone) -> Result<Self> {
        let flags =
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let db = Connection::open_with_flags(path, flags)?;
        db.busy_timeout(Duration::from_secs(5))?;
        db.execute_batch("PRAGMA mmap_size=268435456; PRAGMA cache_size=-32768;")?;
        Ok(Usage {
            db,
            tz,
            data_dir: path.parent().map(Path::to_path_buf),
        })
    }
    pub fn memory(tz: jiff::tz::TimeZone) -> Result<Self> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(SCHEMA)?;
        migrate(&db)?;
        Ok(Usage {
            db,
            tz,
            data_dir: None,
        })
    }

    /// The local midnight `back` whole days before `ts`'s day, across daylight-saving changes.
    fn day_start_back(&self, ts: i64, back: u32) -> i64 {
        jiff::Timestamp::from_millisecond(ts)
            .ok()
            .and_then(|t| {
                let z = t.to_zoned(self.tz.clone());
                z.date()
                    .checked_sub(jiff::Span::new().days(back as i64))
                    .ok()
                    .and_then(|d| d.to_zoned(self.tz.clone()).ok())
                    .map(|z| z.timestamp().as_millisecond())
            })
            .unwrap_or(ts - back as i64 * 24 * HOUR)
    }

    /// The inclusive start of the range of `days` local days ending with `now`'s day.
    pub fn range_start(&self, days: u32, now: i64) -> i64 {
        self.day_start_back(now, days.max(1) - 1)
    }

    fn day(&self, ts: i64) -> String {
        jiff::Timestamp::from_millisecond(ts)
            .map(|t| t.to_zoned(self.tz.clone()).date().to_string())
            .unwrap_or_default()
    }

    /// Stamp a run's session with the Pilot it ran as, so its usage counts toward that Pilot's own limit.
    pub fn set_session_pilot(&self, session_id: &str, pilot: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO session_captains(session_id,captain) VALUES(?1,?2)
             ON CONFLICT(session_id) DO UPDATE SET captain=excluded.captain",
            params![session_id, pilot],
        )?;
        Ok(())
    }

    /// Stamp who asked a session's prompts from `since` on (multiplayer: a guest's prompt in the owner's shared thread
    /// runs on the owner's account). `None` is the device's owner. Every usage event of the session at or after
    /// `since`, until the next stamp, is that person's, whether it came from the run or from the CLI's own log.
    pub fn set_session_speaker(
        &self,
        session_id: &str,
        since: i64,
        speaker: Option<&str>,
    ) -> Result<()> {
        self.db.execute(
            "INSERT OR IGNORE INTO session_speakers(session_id,since,speaker) VALUES(?1,?2,?3)",
            params![session_id, since, speaker],
        )?;
        Ok(())
    }

    /// Who ran what on whose plan between `from` and `to` (ms): one row per person, provider and account, the most
    /// spent first. A session nobody stamped is the owner's (`speaker: None`).
    pub fn by_speaker(&self, from: i64, to: i64) -> Result<Vec<SpeakerUsage>> {
        // An older usage.db opened read-only has no stamp table: every row is the owner's.
        let stamped = self
            .db
            .prepare_cached(
                "SELECT 1 FROM sqlite_master WHERE type='table' AND name='session_speakers'",
            )?
            .exists([])?;
        let who = if stamped {
            "(SELECT s.speaker FROM session_speakers s WHERE s.session_id=e.session_id AND s.since<=e.ts
              ORDER BY s.since DESC LIMIT 1)"
        } else {
            "NULL"
        };
        let sql = format!(
            "SELECT {who} AS who, e.provider, e.account_id, COUNT(*), SUM(e.input), SUM(e.output), SUM(e.cache_write),
               SUM(e.cache_read), SUM(COALESCE(e.cost_usd,0)) FROM usage_events e WHERE e.ts>=?1 AND e.ts<=?2
             GROUP BY who, e.provider, e.account_id ORDER BY 9 DESC, 4 DESC"
        );
        let mut st = self.db.prepare(&sql)?;
        let rows = st
            .query_map(params![from, to], |r| {
                let n = |k: usize| r.get::<_, i64>(k).map(|v| v as u64);
                Ok(SpeakerUsage {
                    speaker: r.get(0)?,
                    provider: r.get(1)?,
                    account_id: r.get(2)?,
                    events: n(3)?,
                    input: n(4)?,
                    output: n(5)?,
                    cache_write: n(6)?,
                    cache_read: n(7)?,
                    cost_usd: r.get(8)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Historical Nova runs, including requests where the log arrived first and adopted the run's class.
    pub fn nova_sessions(&self) -> Result<Vec<String>> {
        let mut stmt = self.db.prepare(
            "SELECT DISTINCT provider || ':' || session_id FROM usage_events
            WHERE session_id <> '' AND (source='run' OR task_class<>'unknown')",
        )?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Insert one event of our own run (`AgentEvent::Usage`) with `source: run`. Returns false when
    /// it was a duplicate or the same request is already counted from the CLI's log.
    pub fn insert_run(&self, r: RunUsage) -> Result<bool> {
        self.insert(&r.into_event())
    }

    /// Split a turn only when the identified calls account for every counter, including reasoning.
    /// Each call can then meet its own log row, even when only part of the transcript arrived first.
    pub fn insert_turn(
        &self,
        run: RunUsage,
        calls: &std::collections::BTreeMap<String, [u64; 5]>,
    ) -> Result<()> {
        let expected = [
            run.input,
            run.output,
            run.cache_write,
            run.cache_read,
            run.reasoning,
        ];
        let mut totals = [0u128; 5];
        for counts in calls.values() {
            for (sum, count) in totals.iter_mut().zip(counts) {
                *sum += u128::from(*count);
            }
        }
        // Reserve the writer before reading. A deferred WAL snapshot cannot be upgraded
        // after the scanner commits, and a match outside the transaction can go stale.
        let tx = rusqlite::Transaction::new_unchecked(
            &self.db,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        if calls.is_empty() || calls.contains_key("") || totals != expected.map(u128::from) {
            if run.provider == "claude" && calls.keys().any(|id| !id.is_empty()) {
                self.insert_partial_turn(run, calls)?;
            } else {
                self.insert_run(run)?;
            }
            tx.commit()?;
            return Ok(());
        }
        for (id, &[input, output, cache_write, cache_read, reasoning]) in calls {
            self.insert_run(RunUsage {
                request_id: Some(id.clone()),
                input,
                output,
                cache_write,
                cache_read,
                reasoning,
                ..run.clone()
            })?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Claude's per-block counters can be provisional. Keep the result authoritative,
    /// subtract only identified logs already charged, and remember the ids independently
    /// of the residual so a different message cannot match it by time and size.
    fn insert_partial_turn(
        &self,
        mut run: RunUsage,
        calls: &std::collections::BTreeMap<String, [u64; 5]>,
    ) -> Result<()> {
        let ids = calls.keys().filter(|id| !id.is_empty());
        let mut matched = Vec::new();
        for id in ids.clone() {
            if self.in_partial_turn(&run.account_id, id)? {
                return Ok(());
            }
            let mut stmt = self.db.prepare_cached(
                "SELECT id,input,output,cache_write,cache_read,reasoning FROM usage_events
                 WHERE provider='claude' AND account_id=?1 AND request_id=?2 AND source='log'",
            )?;
            let mut rows = stmt.query(params![run.account_id, id])?;
            while let Some(row) = rows.next()? {
                let output: u64 = row.get(2)?;
                let reasoning: u64 = row.get(5)?;
                run.input = run.input.saturating_sub(row.get(1)?);
                run.output = run.output.saturating_sub(output);
                run.cache_write = run.cache_write.saturating_sub(row.get(3)?);
                run.cache_read = run.cache_read.saturating_sub(row.get(4)?);
                run.reasoning = run.reasoning.saturating_sub(reasoning);
                matched.push((row.get::<_, i64>(0)?, output.saturating_sub(reasoning)));
            }
        }
        // Reasoning is part of output. Only attribute it to logged output when
        // there is too little output left in the result to hold it.
        for &(id, available) in &matched {
            let reasoning = run.reasoning.saturating_sub(run.output).min(available);
            run.reasoning -= reasoning;
            self.db.execute(
                "UPDATE usage_events SET task_class=CASE WHEN task_class='unknown' THEN ?2 ELSE task_class END,
                 reasoning=reasoning+?3 WHERE id=?1",
                params![id, run.task_class.as_str(), reasoning],
            )?;
        }
        let mut residual = run.into_event();
        let event_id = if residual.tokens() == 0 && !matched.is_empty() {
            matched[0].0
        } else {
            if !self.insert_new(&residual)? {
                // Brief results can share a millisecond. The message check above
                // already ruled out a replay of this turn.
                if let Some(first) = ids.clone().next() {
                    residual.dedupe_key = format!("partial:{}:{first}", residual.account_id);
                    self.insert_new(&residual)?;
                }
            }
            self.db.query_row(
                "SELECT id FROM usage_events WHERE dedupe_key=?1",
                [&residual.dedupe_key],
                |r| r.get(0),
            )?
        };
        for id in ids {
            self.db.execute(
                "INSERT INTO claude_turn_messages VALUES(?1,?2)",
                params![id, event_id],
            )?;
        }
        Ok(())
    }

    fn in_partial_turn(&self, account: &str, message: &str) -> Result<bool> {
        Ok(self
            .db
            .prepare_cached(
                "SELECT 1 FROM claude_turn_messages m JOIN usage_events e ON e.id=m.event_id
                 WHERE m.message_id=?1 AND e.account_id=?2",
            )?
            .exists(params![message, account])?)
    }

    /// A shared id wins at any distance. Without one, require matching counters and model in the
    /// same session and window. Conflicting ids always mean different calls.
    fn counted_by_other_feed(&self, e: &UsageEvent) -> Result<Option<i64>> {
        Ok(self
            .db
            .prepare_cached(OTHER_FEED_SQL)?
            .query_row(
                params![
                    e.provider,
                    e.account_id,
                    enum_str(&e.source),
                    e.request_id,
                    e.session_id,
                    e.ts,
                    RUN_LOG_WINDOW_MS,
                    e.model,
                    e.input,
                    e.output,
                    e.cache_write,
                    e.cache_read,
                    e.reasoning,
                    e.sidechain,
                    e.agent_id,
                    e.dedupe_key
                ],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// The query plan of the cross-feed duplicate check (a test asserts it never scans the table: on the
    /// owner's 1.7 GB of Claude logs a full scan per inserted row made the first scan run for hours).
    #[doc(hidden)]
    pub fn explain_other_feed(&self) -> Result<Vec<String>> {
        let mut st = self
            .db
            .prepare(&format!("EXPLAIN QUERY PLAN {OTHER_FEED_SQL}"))?;
        let rows = st
            .query_map(
                params![
                    "claude",
                    "a",
                    "log",
                    "r",
                    "s",
                    0i64,
                    RUN_LOG_WINDOW_MS,
                    "m",
                    1,
                    2,
                    3,
                    4,
                    5,
                    false,
                    "",
                    "claude:r:req"
                ],
                |r| r.get::<_, String>(3),
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// The rows of `provider` read under any id of `from` become `to`'s, with their daily rollup: their folder is `to`'s
    /// home now (Nov 24, "Claude usage shows one chat": `~/.claude` was read as `default`, then adopted as an account of
    /// its own). Ingest cursors are kept by file, so that history is never read again under the new id; this is how it
    /// follows. Returns the rows moved.
    pub fn claim(&self, provider: &str, from: &[&str], to: &str) -> Result<usize> {
        let tx = self.db.unchecked_transaction()?;
        let mut moved = 0;
        for f in from.iter().filter(|f| **f != to) {
            // A run can own the row while its paired key holds the log's original timestamp.
            // Keep that key usable when a rotated file is scanned under the new account.
            moved += tx.execute(
                "UPDATE usage_events SET account_id=?3,
                 paired_key=CASE WHEN provider='codex' AND instr(paired_key,?4)=1
                    THEN ?5 || substr(paired_key,length(?4)+1) ELSE paired_key END
                 WHERE provider=?1 AND account_id=?2",
                params![
                    provider,
                    f,
                    to,
                    sources::codex_delta_prefix(f),
                    sources::codex_delta_prefix(to)
                ],
            )?;
            tx.execute(
                "DELETE FROM daily_rollup WHERE provider=?1 AND account_id=?2",
                params![provider, f],
            )?;
        }
        if moved > 0 {
            tx.execute(
                "DELETE FROM daily_rollup WHERE provider=?1 AND account_id=?2",
                params![provider, to],
            )?;
            tx.execute(
                "INSERT INTO daily_rollup SELECT day, provider, account_id, model, COALESCE(project,''), COUNT(*), SUM(input),
                 SUM(output), SUM(cache_write), SUM(cache_read), SUM(COALESCE(cost_usd,0)), SUM(cost_usd IS NULL)
                 FROM usage_events WHERE provider=?1 AND account_id=?2 GROUP BY day, model, COALESCE(project,'')",
                params![provider, to],
            )?;
        }
        tx.commit()?;
        Ok(moved)
    }

    /// Moves every row of `provider` whose `account_id` is not in `keep` (and not `to`) onto `to`, rebuilding
    /// `daily_rollup`: covers old `default` / `default-<provider>` rows and removed accounts whose files are already
    /// past EOF in `ingest_cursors` so a re-added default-home account never sees only its newest chat.
    pub fn claim_unowned(&self, provider: &str, keep: &[&str], to: &str) -> Result<usize> {
        let mut st = self
            .db
            .prepare("SELECT DISTINCT account_id FROM usage_events WHERE provider=?1")?;
        let stale: Vec<String> = st
            .query_map([provider], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .filter(|id| id != to && !keep.contains(&id.as_str()))
            .collect();
        if stale.is_empty() {
            return Ok(0);
        }
        let refs: Vec<&str> = stale.iter().map(String::as_str).collect();
        self.claim(provider, &refs, to)
    }

    /// Insert one event (live runs use this too). Returns false when it was a duplicate.
    pub fn insert(&self, e: &UsageEvent) -> Result<bool> {
        if e.provider == "claude"
            && !e.request_id.is_empty()
            && self.in_partial_turn(&e.account_id, &e.request_id)?
        {
            return Ok(false);
        }
        if let Some(id) = self.counted_by_other_feed(e)? {
            // Counter-based matches already agree. An identified stream may still grow.
            self.grow_duplicate(e, Some(id))?;
            self.db.execute(
                "UPDATE usage_events SET task_class=CASE WHEN task_class='unknown' THEN ?2 ELSE task_class END,
                 request_id=CASE WHEN request_id='' THEN ?3 ELSE request_id END,
                 paired_key=CASE WHEN source<>?4 THEN COALESCE(paired_key,?5) ELSE paired_key END
                 WHERE id=?1 AND ((task_class='unknown' AND ?2<>'unknown') OR (request_id='' AND ?3<>'')
                    OR (source<>?4 AND paired_key IS NULL))",
                params![id, e.task_class.as_str(), e.request_id, enum_str(&e.source), e.dedupe_key],
            )?;
            return Ok(false);
        }
        self.insert_new(e)
    }

    fn insert_new(&self, e: &UsageEvent) -> Result<bool> {
        let day = self.day(e.ts);
        let n = self.db.execute(
            "INSERT OR IGNORE INTO usage_events(provider,account_id,session_id,project,model,ts,day,input,output,
             cache_write,cache_read,reasoning,cost_usd,cost_source,dedupe_key,sidechain,agent_id,source,request_id,task_class) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20)",
            params![e.provider, e.account_id, e.session_id, e.project, e.model, e.ts, day, e.input as i64, e.output as i64,
                e.cache_write as i64, e.cache_read as i64, e.reasoning as i64, e.cost_usd, enum_str(&e.cost_source), e.dedupe_key,
                e.sidechain, e.agent_id, enum_str(&e.source), e.request_id, e.task_class.as_str()],
        )?;
        if n > 0 {
            self.db.execute(
                "INSERT INTO daily_rollup VALUES(?1,?2,?3,?4,?5,1,?6,?7,?8,?9,?10,?11)
                 ON CONFLICT(day,provider,account_id,model,project) DO UPDATE SET events=events+1, input=input+?6,
                 output=output+?7, cache_write=cache_write+?8, cache_read=cache_read+?9, cost_usd=cost_usd+?10, unpriced=unpriced+?11",
                params![day, e.provider, e.account_id, e.model, e.project, e.input as i64, e.output as i64,
                    e.cache_write as i64, e.cache_read as i64, e.cost_usd.unwrap_or(0.0), e.cost_usd.is_none() as i64],
            )?;
        } else if e.source == Source::Log {
            self.grow_duplicate(e, None)?;
        }
        Ok(n > 0)
    }

    /// Claude writes multiple streaming lines with the same `(message.id, requestId)` whose `output_tokens` grows to
    /// the final count: when a later log line carries higher counts, update the row and adjust `daily_rollup` by delta.
    fn grow_duplicate(&self, e: &UsageEvent, matched: Option<i64>) -> Result<()> {
        type Row = (
            i64,
            String,
            String,
            String,
            String,
            String,
            i64,
            i64,
            i64,
            i64,
            i64,
            Option<f64>,
            String,
        );
        let row: Option<Row> = self
            .db
            .query_row(
                "SELECT id,day,provider,account_id,model,COALESCE(project,''),input,output,cache_write,cache_read,reasoning,cost_usd,cost_source
                 FROM usage_events WHERE id=COALESCE(?1,(SELECT id FROM usage_events WHERE dedupe_key=?2))",
                params![matched, e.dedupe_key],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                        r.get(7)?,
                        r.get(8)?,
                        r.get(9)?,
                        r.get(10)?,
                        r.get(11)?,
                        r.get(12)?,
                    ))
                },
            )
            .optional()?;
        let Some((id, day, prov, acct, model, proj, oi, oo, ocw, ocr, or, old_cost, old_src)) = row
        else {
            return Ok(());
        };
        if prov != e.provider {
            return Ok(());
        }
        let (ni, no, ncw, ncr, nr) = (
            (oi as u64).max(e.input),
            (oo as u64).max(e.output),
            (ocw as u64).max(e.cache_write),
            (ocr as u64).max(e.cache_read),
            (or as u64).max(e.reasoning),
        );
        if (ni, no, ncw, ncr, nr) == (oi as u64, oo as u64, ocw as u64, ocr as u64, or as u64) {
            return Ok(());
        }
        let (new_cost, new_src) = if e.cost_source == CostSource::Log && e.cost_usd.is_some() {
            (e.cost_usd, CostSource::Log)
        } else if old_src == "log" && old_cost.is_some() {
            (old_cost, CostSource::Log)
        } else {
            match pricing::cost(&model, ni, no, ncw, ncr) {
                Some(c) => (Some(c), CostSource::Estimate),
                None => (None, CostSource::Unpriced),
            }
        };
        self.db.execute(
            "UPDATE usage_events SET input=?2,output=?3,cache_write=?4,cache_read=?5,reasoning=?6,cost_usd=?7,cost_source=?8 WHERE id=?1",
            params![id, ni as i64, no as i64, ncw as i64, ncr as i64, nr as i64, new_cost, enum_str(&new_src)],
        )?;
        let d_cost = new_cost.unwrap_or(0.0) - old_cost.unwrap_or(0.0);
        let d_unpriced = new_cost.is_none() as i64 - old_cost.is_none() as i64;
        self.db.execute(
            "UPDATE daily_rollup SET input=input+?6,output=output+?7,cache_write=cache_write+?8,
             cache_read=cache_read+?9,cost_usd=cost_usd+?10,unpriced=unpriced+?11
             WHERE day=?1 AND provider=?2 AND account_id=?3 AND model=?4 AND project=?5",
            params![
                day,
                prov,
                acct,
                model,
                proj,
                (ni as i64) - oi,
                (no as i64) - oo,
                (ncw as i64) - ocw,
                (ncr as i64) - ocr,
                d_cost,
                d_unpriced
            ],
        )?;
        Ok(())
    }

    /// Ingest one Claude JSON object from a live feed: the statusline input or a stream-json
    /// `rate_limit_event`. Returns the snapshots stored.
    pub fn ingest_claude_live(
        &self,
        json: &str,
        account_id: &str,
        now: i64,
    ) -> Result<Vec<LimitSnapshot>> {
        let Ok(v) = crate::json_from_str::<serde_json::Value>(json) else {
            return Ok(vec![]);
        };
        let mut out = sources::claude_statusline(&v, account_id, now);
        out.extend(sources::claude_rate_limit_event(&v, account_id, now));
        for l in &out {
            self.insert_limit(l)?;
        }
        Ok(out)
    }

    /// Ingest a Codex app-server rate-limit payload (`{"rateLimits": {primary, secondary}}`, the
    /// body of `account/rateLimits/read` or the params of `account/rateLimits/updated`).
    /// Stored with `source: server`, `via: app_server`. Returns the snapshots stored.
    pub fn ingest_codex_live(
        &self,
        json: &str,
        account_id: &str,
        now: i64,
    ) -> Result<Vec<LimitSnapshot>> {
        let Ok(v) = crate::json_from_str::<serde_json::Value>(json) else {
            return Ok(vec![]);
        };
        let out = sources::codex_rate_limits(&v, account_id, now);
        for l in &out {
            self.insert_limit(l)?;
        }
        Ok(out)
    }

    /// Ingest Claude's `get_usage` control response (`{rate_limits_available, rate_limits}`), stored with
    /// `source: server`, `via: probe`. The answer replaces the account's earlier
    /// windows ([`Usage::replace_limits`]). Returns the snapshots stored.
    pub fn ingest_claude_usage(
        &self,
        v: &serde_json::Value,
        account_id: &str,
        now: i64,
    ) -> Result<Vec<LimitSnapshot>> {
        let out = sources::claude_get_usage(v, account_id, now);
        self.replace_limits("claude", account_id, &out)?;
        Ok(out)
    }

    /// Ingest Antigravity's quota answers (the summary from each endpoint, else the models answer), stored with
    /// `via: probe`; the first reading of a window wins, as T3 Code merges endpoints. The answer replaces the account's earlier
    /// windows ([`Usage::replace_limits`]). Returns the snapshots stored.
    pub fn ingest_antigravity(
        &self,
        summaries: &[serde_json::Value],
        models: &[serde_json::Value],
        account_id: &str,
        now: i64,
    ) -> Result<Vec<LimitSnapshot>> {
        fn add(out: &mut Vec<LimitSnapshot>, got: Vec<LimitSnapshot>) {
            for l in got {
                if !out
                    .iter()
                    .any(|o| o.window == l.window && o.note == l.note && o.scope == l.scope)
                {
                    out.push(l);
                }
            }
        }
        let mut out: Vec<LimitSnapshot> = vec![];
        for v in summaries {
            add(&mut out, sources::antigravity_summary(v, account_id, now));
        }
        if out.is_empty() {
            for v in models {
                add(&mut out, sources::antigravity_models(v, account_id, now));
            }
        }
        self.replace_limits("antigravity", account_id, &out)?;
        Ok(out)
    }

    /// Ingest Gemini CLI's Code Assist `retrieveUserQuota` answers, stored with `via: probe`; the answer replaces the
    /// account's earlier windows ([`Usage::replace_limits`]). Returns the snapshots stored.
    pub fn ingest_gemini_quota(
        &self,
        quotas: &[serde_json::Value],
        account_id: &str,
        now: i64,
    ) -> Result<Vec<LimitSnapshot>> {
        let mut out: Vec<LimitSnapshot> = vec![];
        for s in quotas
            .iter()
            .flat_map(|v| sources::gemini_quota(v, account_id, now))
        {
            match out.iter_mut().find(|o| o.window == s.window) {
                Some(o) if s.used_pct > o.used_pct => *o = s,
                Some(_) => {}
                None => out.push(s),
            }
        }
        self.replace_limits("gemini", account_id, &out)?;
        Ok(out)
    }

    /// Ingest Codex's `account/rateLimits/read` result, stored with `via: probe`. The answer replaces the account's earlier
    /// windows ([`Usage::replace_limits`]). Returns the snapshots stored.
    pub fn ingest_codex_probe(
        &self,
        v: &serde_json::Value,
        account_id: &str,
        now: i64,
    ) -> Result<Vec<LimitSnapshot>> {
        let mut out = sources::codex_rate_limits(v, account_id, now);
        for l in &mut out {
            l.via = Some(LimitVia::Probe);
        }
        self.replace_limits("codex", account_id, &out)?;
        Ok(out)
    }

    /// Keeps what the last limits probe of `account_id` found.
    pub fn record_probe(
        &self,
        provider: &str,
        account_id: &str,
        reason: ProbeReason,
        now: i64,
    ) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO limit_probes(provider,account_id,reason,checked_at) VALUES(?1,?2,?3,?4)",
            params![provider, account_id, enum_str(&reason), now],
        )?;
        Ok(())
    }

    /// What the last limits probe of `account_id` found, and when. `None` when it was never probed (or the file was
    /// made before probes, opened read only).
    pub fn probe_reason(&self, account_id: &str) -> Option<(ProbeReason, i64)> {
        self.db
            .query_row(
                "SELECT reason, checked_at FROM limit_probes WHERE account_id=?1 ORDER BY checked_at DESC LIMIT 1",
                [account_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
            )
            .ok()
            .and_then(|(reason, at)| serde_json::from_value(serde_json::Value::String(reason)).ok().map(|r| (r, at)))
    }

    pub fn insert_limit(&self, l: &LimitSnapshot) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO limit_snapshots(provider,account_id,window_kind,used_pct,resets_at,source,observed_at,via,note,scope)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![
                l.provider,
                l.account_id,
                enum_str(&l.window),
                l.used_pct,
                l.resets_at,
                enum_str(&l.source),
                l.observed_at,
                l.via.as_ref().map(enum_str),
                l.note.as_ref().map(enum_str).unwrap_or_default(),
                l.scope.as_deref().unwrap_or_default()
            ],
        )?;
        Ok(())
    }

    /// Stores a probe's answer as the account's whole window set: what the provider no longer reports for it (a window
    /// only an earlier sign-in had) is dropped. An answer with no window changes nothing.
    fn replace_limits(
        &self,
        provider: &str,
        account_id: &str,
        set: &[LimitSnapshot],
    ) -> Result<()> {
        if set.is_empty() {
            return Ok(());
        }
        let tx = self.db.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM limit_snapshots WHERE provider=?1 AND account_id=?2",
            params![provider, account_id],
        )?;
        for l in set {
            self.insert_limit(l)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Scan every JSONL under a root, consuming only bytes past each file's cursor. The newest files go first, so a
    /// scan cut short ([`Usage::scan_budget`]) has read the most recent days. The result does not depend on the order:
    /// events are deduplicated by message and request id, and a limit reading is kept per `observed_at`.
    pub fn scan(&self, root: &LogRoot) -> Result<usize> {
        self.scan_budget(root, None)
    }

    /// [`Usage::scan`] that stops taking in new files once `budget` has passed (the file being read is finished, and at
    /// least one file is always read). The rest is left to the next scan: its cursors say where each file stands.
    pub fn scan_budget(&self, root: &LogRoot, budget: Option<Duration>) -> Result<usize> {
        Ok(self.scan_slice(root, budget)?.0)
    }

    /// Like [`Usage::scan_budget`], also returning `true` once every file under `root` has been visited.
    pub fn scan_slice(&self, root: &LogRoot, budget: Option<Duration>) -> Result<(usize, bool)> {
        let files = LogRoot::newest(root.dirs().into_iter());
        let start = std::time::Instant::now();
        let mut n = 0;
        for (i, f) in files.enumerate() {
            if i > 0 && budget.is_some_and(|b| start.elapsed() >= b) {
                return Ok((n, false));
            }
            // One file that cannot be read (removed, locked, no permission) must not stop the others.
            n += self.ingest_file(root, &f).unwrap_or(0);
        }
        Ok((n, true))
    }

    /// Has any log been read into this database yet (a cold database has nothing to show)?
    pub fn has_scanned(&self) -> Result<bool> {
        Ok(self
            .db
            .query_row("SELECT EXISTS(SELECT 1 FROM ingest_cursors)", [], |r| {
                r.get(0)
            })?)
    }

    /// Ingest new complete lines of one file. A changed inode, a shrunk file or a changed start of
    /// file (rotated or truncated, then regrown past the old offset) restarts at 0.
    /// Antigravity's conversation stores under `dirs` into usage rows for `account_id` (`antigravity::events`), when
    /// any store changed since the last read (size and modified time of the store and its WAL, kept per folder in
    /// `ingest_cursors`). Rows already stored stay as they are (`dedupe_key`). Returns the rows added.
    pub fn ingest_antigravity_stores(
        &self,
        account_id: &str,
        dirs: &[PathBuf],
        since: i64,
    ) -> Result<usize> {
        let mut added = 0;
        let mut dirs = dirs.to_vec();
        // A Nova-held Antigravity account is a private Gemini profile in the data folder beside usage.db; its stores
        // are not under the person's default ~/.gemini roots the watcher passes.
        if account_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            if let Some(profile) = self
                .data_dir
                .as_ref()
                .map(|d| d.join("accounts").join(account_id))
                .filter(|p| p.is_dir())
            {
                for dir in antigravity::profile_roots(&profile) {
                    if !dirs.contains(&dir) {
                        dirs.push(dir);
                    }
                }
            }
        }
        for dir in &dirs {
            let files = antigravity::stores_in(dir);
            let print: String = files
                .iter()
                .map(|f| {
                    let part = |p: &Path| {
                        std::fs::metadata(p)
                            .map(|m| {
                                let t = m
                                    .modified()
                                    .ok()
                                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                                    .map_or(0, |d| d.as_millis());
                                format!("{}:{t}", m.len())
                            })
                            .unwrap_or_else(|_| "-".into())
                    };
                    let wal = PathBuf::from(format!("{}-wal", f.display()));
                    format!("{}={}/{}", f.display(), part(f), part(&wal))
                })
                .collect::<Vec<_>>()
                .join("\n");
            let digest = format!("{:016x}", {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                print.hash(&mut h);
                h.finish()
            });
            let key = format!("antigravity:{}", dir.display());
            let seen: Option<String> = self
                .db
                .query_row(
                    "SELECT state FROM ingest_cursors WHERE path=?1",
                    [&key],
                    |r| r.get(0),
                )
                .optional()?;
            if seen.as_deref() == Some(digest.as_str()) {
                continue;
            }
            let stores: Vec<antigravity::Store> = files
                .iter()
                .filter_map(|f| antigravity::read_store(f).ok().flatten())
                .collect();
            for e in antigravity::events(stores, account_id, since) {
                if self.insert(&e)? {
                    added += 1;
                }
            }
            self.db.execute(
                "INSERT OR REPLACE INTO ingest_cursors(path, inode, offset, mtime, state, head, tail) VALUES(?1,0,0,0,?2,'','')",
                params![key, digest],
            )?;
        }
        Ok(added)
    }

    pub fn ingest_file(&self, root: &LogRoot, path: &Path) -> Result<usize> {
        let meta = std::fs::metadata(path)?;
        let key = cursor_path(path);
        let cur: Option<(i64, i64, i64, String, String, String)> = self
            .db
            .query_row(
                "SELECT inode, offset, mtime, state, head, tail FROM ingest_cursors WHERE path=?1",
                [&key],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                    ))
                },
            )
            .optional()?;
        let ino = inode(&meta);
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        // Unchanged since the last scan (same file, fully consumed, same mtime): nothing to open.
        if let Some((i, o, m, ..)) = &cur {
            if *i == ino && *o as u64 == meta.len() && *m == mtime {
                return Ok(0);
            }
        }
        let mut f = std::fs::File::open(path)?;
        let (mut offset, state) = match cur {
            Some((i, o, _, s, h, t))
                if i == ino
                    && (o as u64) <= meta.len()
                    && memory_matches(&mut f, Memory::of(&h, &t), o as u64) =>
            {
                (o as u64, s)
            }
            _ => (0, String::new()),
        };
        if offset == meta.len() {
            return Ok(0);
        }
        let mut st = {
            let mut p = state.splitn(3, '\t');
            sources::CodexState {
                session: p.next().unwrap_or("").into(),
                model: p.next().unwrap_or("").into(),
                cwd: p.next().unwrap_or("").into(),
            }
        };
        let project = path
            .parent()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let mut added = 0;
        // Read in chunks so a huge log is never held whole; each chunk is one transaction with its own cursor.
        let mut buf = Vec::with_capacity(CHUNK as usize + 1); // one allocation: growing by doubling would peak at twice
        loop {
            f.seek(SeekFrom::Start(offset))?;
            buf.clear();
            (&mut f).take(CHUNK).read_to_end(&mut buf)?;
            if buf.is_empty() {
                break;
            }
            let mut complete = buf
                .iter()
                .rposition(|b| *b == b'\n')
                .map(|i| i + 1)
                .unwrap_or(0);
            let mut skipped = false;
            if complete == 0 {
                if (buf.len() as u64) < CHUNK {
                    break; // a line still being written: wait for its end
                }
                // One line longer than a chunk is no usage line: step over it without holding it.
                match skip_line(&mut f, offset)? {
                    Some(n) => {
                        complete = n;
                        skipped = true;
                    }
                    None => break,
                }
            }
            let text = if skipped {
                std::borrow::Cow::Borrowed("")
            } else {
                String::from_utf8_lossy(&buf[..complete])
            };
            // Immediate: take the write lock now, where the busy timeout waits for it, not on the first insert.
            let tx = rusqlite::Transaction::new_unchecked(
                &self.db,
                rusqlite::TransactionBehavior::Immediate,
            )?;
            for line in text.lines().filter(|l| !l.trim().is_empty()) {
                match root.provider.as_str() {
                    "claude" => {
                        if let Some(e) = sources::claude_line(line, &root.account_id, &project) {
                            added += self.insert(&e)? as usize;
                        }
                        for l in sources::claude_limit_line(line, &root.account_id) {
                            self.insert_limit(&l)?;
                        }
                    }
                    "codex" => {
                        for o in sources::codex_line(line, &mut st, &root.account_id) {
                            match o {
                                sources::CodexOut::Usage(e) => added += self.insert(&e)? as usize,
                                sources::CodexOut::Limit(l) => self.insert_limit(&l)?,
                            }
                        }
                    }
                    _ => {}
                }
            }
            offset += complete as u64;
            let tail = tail_hex(&mut f, offset)?;
            self.db.execute(
                "INSERT OR REPLACE INTO ingest_cursors(path, inode, offset, mtime, state, head, tail) VALUES(?1,?2,?3,?4,?5,'',?6)",
                params![
                    key,
                    ino,
                    offset as i64,
                    mtime,
                    format!("{}\t{}\t{}", st.session, st.model, st.cwd),
                    tail
                ],
            )?;
            tx.commit()?;
        }
        Ok(added)
    }

    pub fn cursor(&self, path: &Path) -> Result<Option<u64>> {
        Ok(self
            .db
            .query_row(
                "SELECT offset FROM ingest_cursors WHERE path=?1",
                [cursor_path(path)],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .map(|o| o as u64))
    }

    /// `events` cut to the columns `summary` reads, priced on read the same way. Fewer strings a
    /// row is the difference between a page that waits and one that does not. A `GROUP BY` version
    /// measured slower: grouping 80k text keys costs what the slim scan does, and `blocks` still
    /// needs the per-event stream on top.
    fn events_agg(&self, since: i64, account: Option<&str>) -> Result<Vec<AggEv>> {
        let mut st = self.db.prepare(
            "SELECT provider,session_id,project,model,agent_id,sidechain,ts,input,output,cache_write,
             cache_read,cost_usd,cost_source FROM usage_events
             WHERE ts>=?1 AND (?2 IS NULL OR account_id=?2) ORDER BY ts",
        )?;
        let v = st
            .query_map(params![since, account], |r| {
                let (i, o, w, c) = (
                    r.get::<_, i64>(7)? as u64,
                    r.get::<_, i64>(8)? as u64,
                    r.get::<_, i64>(9)? as u64,
                    r.get::<_, i64>(10)? as u64,
                );
                let model: String = r.get(3)?;
                let (mut cost, mut src) = (
                    r.get::<_, Option<f64>>(11)?,
                    enum_from(&r.get::<_, String>(12)?).unwrap_or(CostSource::Unpriced),
                );
                if cost.is_none() {
                    if let Some(p) = pricing::cost(&model, i, o, w, c) {
                        cost = Some(p);
                        src = CostSource::Estimate;
                    }
                }
                Ok(AggEv {
                    provider: r.get(0)?,
                    session_id: r.get(1)?,
                    project: r.get(2)?,
                    model,
                    agent_id: r.get(4)?,
                    sidechain: r.get(5)?,
                    ts: r.get(6)?,
                    tokens: i + o + w + c,
                    cache_read: c,
                    cache_denom: i + c + w,
                    cost_usd: cost,
                    cost_source: src,
                })
            })?
            .collect::<rusqlite::Result<Vec<AggEv>>>()?;
        Ok(v)
    }

    pub fn events(&self, since: i64, account: Option<&str>) -> Result<Vec<UsageEvent>> {
        // A database opened read-only before its first migration has no class column: every row of it is `unknown`.
        let class_col = if self
            .db
            .prepare("SELECT 1 FROM pragma_table_info('usage_events') WHERE name='task_class'")?
            .exists([])?
        {
            "task_class"
        } else {
            "'unknown'"
        };
        let mut st = self.db.prepare(&format!(
            "SELECT provider,account_id,session_id,project,model,ts,input,output,cache_write,cache_read,reasoning,cost_usd,
             cost_source,dedupe_key,sidechain,agent_id,source,request_id,{class_col} FROM usage_events WHERE ts>=?1 AND (?2 IS NULL OR account_id=?2) ORDER BY ts"
        ))?;
        let v = st
            .query_map(params![since, account], |r| {
                Ok(UsageEvent {
                    provider: r.get(0)?,
                    account_id: r.get(1)?,
                    session_id: r.get(2)?,
                    project: r.get(3)?,
                    model: r.get(4)?,
                    ts: r.get(5)?,
                    input: r.get::<_, i64>(6)? as u64,
                    output: r.get::<_, i64>(7)? as u64,
                    cache_write: r.get::<_, i64>(8)? as u64,
                    cache_read: r.get::<_, i64>(9)? as u64,
                    reasoning: r.get::<_, i64>(10)? as u64,
                    cost_usd: r.get(11)?,
                    cost_source: enum_from(&r.get::<_, String>(12)?)
                        .unwrap_or(CostSource::Unpriced),
                    dedupe_key: r.get(13)?,
                    sidechain: r.get(14)?,
                    agent_id: r.get(15)?,
                    source: enum_from(&r.get::<_, String>(16)?).unwrap_or(Source::Log),
                    request_id: r.get(17)?,
                    task_class: RunClass::parse(&r.get::<_, String>(18)?),
                })
            })?
            .collect::<rusqlite::Result<Vec<UsageEvent>>>()?;
        // A price added after a row was ingested applies to it: an unpriced row is priced on read
        // once the snapshot knows its model, with the same formula ingest uses (the stored row is
        // left as it was). A model the snapshot still does not know stays unpriced, never $0.
        Ok(v.into_iter().map(price_on_read).collect())
    }

    /// Each row since `since`, oldest first, as [`Usage::events`] reads and prices it, borrowed instead of copied out:
    /// the Usage view's 90 days of a heavy account are some 200k rows, read again on every open.
    pub fn each_event(&self, since: i64, mut f: impl FnMut(EventRef<'_>)) -> Result<()> {
        let mut st = self.db.prepare_cached(
            "SELECT ts,provider,account_id,model,input,output,cache_write,cache_read,cost_usd FROM usage_events
             WHERE ts>=?1 ORDER BY ts",
        )?;
        let mut rows = st.query(params![since])?;
        while let Some(r) = rows.next()? {
            let text = |i| {
                let v = r.get_ref(i)?;
                v.as_str().map_err(|e| {
                    rusqlite::Error::FromSqlConversionFailure(i, v.data_type(), Box::new(e))
                })
            };
            let count = |i| r.get::<_, i64>(i).map(|n| n as u64);
            let (input, output, cache_write, cache_read) =
                (count(4)?, count(5)?, count(6)?, count(7)?);
            let model = text(3)?;
            let cost_usd = r
                .get::<_, Option<f64>>(8)?
                .or_else(|| pricing::cost(model, input, output, cache_write, cache_read));
            f(EventRef {
                ts: r.get(0)?,
                provider: text(1)?,
                account_id: text(2)?,
                model,
                tokens: input + output + cache_write + cache_read,
                cost_usd,
            });
        }
        Ok(())
    }

    /// Newest snapshot per (provider, account, window). A snapshot whose `resets_at` is at or before
    /// `now` is reported as `used_pct: 0` with `source: estimate` and its reset advanced.
    pub fn limits(&self, account: Option<&str>, now: i64) -> Result<Vec<LimitSnapshot>> {
        // A file opened read only is not migrated: one an older build wrote has no `scope` yet, and every window is
        // unscoped.
        let scope = if self
            .db
            .prepare("SELECT 1 FROM pragma_table_info('limit_snapshots') WHERE name='scope'")?
            .exists([])?
        {
            "scope"
        } else {
            "''"
        };
        let mut st = self.db.prepare(&format!(
            "SELECT provider,account_id,window_kind,used_pct,resets_at,source,MAX(observed_at),via,note,{scope} AS scope
             FROM limit_snapshots WHERE (?1 IS NULL OR account_id=?1) GROUP BY provider,account_id,window_kind,note,scope
             ORDER BY provider,account_id,window_kind,note,scope"
        ))?;
        let v = st
            .query_map(params![account], |r| {
                let observed_at: i64 = r.get(6)?;
                let mut resets_at: Option<i64> = r.get(4)?;
                let mut used_pct: f64 = r.get(3)?;
                let mut source = enum_from(&r.get::<_, String>(5)?).unwrap_or(Source::Log);
                // The window has rolled over since the snapshot: nothing is used in the new one yet.
                // An error line with no parsable reset is trusted for one window length only.
                // A quota with no length (`Other`) lapses only at a reset it gave, and gets no next reset invented.
                let window = enum_from(&r.get::<_, String>(2)?).unwrap_or(WindowKind::FiveHour);
                let period = window.period();
                let lapsed = match (resets_at, period) {
                    (Some(t), _) => Some(t).filter(|t| *t <= now),
                    (None, Some(p)) => Some(observed_at.saturating_add(p)).filter(|t| *t <= now),
                    (None, None) => None,
                };
                if let Some(reset) = lapsed {
                    used_pct = 0.0;
                    source = Source::Estimate;
                    resets_at = period.map(|period| {
                        if reset <= 0 {
                            now.saturating_add(period)
                        } else {
                            let periods = now.saturating_sub(reset).div_euclid(period) + 1;
                            periods
                                .checked_mul(period)
                                .and_then(|advance| reset.checked_add(advance))
                                .unwrap_or(i64::MAX)
                        }
                    });
                }
                Ok(LimitSnapshot {
                    provider: r.get(0)?,
                    account_id: r.get(1)?,
                    window: enum_from(&r.get::<_, String>(2)?).unwrap_or(WindowKind::FiveHour),
                    used_pct,
                    resets_at,
                    source,
                    observed_at,
                    freshness: Freshness::of(observed_at, now),
                    via: r.get::<_, Option<String>>(7)?.and_then(|v| enum_from(&v)),
                    note: enum_from(&r.get::<_, String>(8)?),
                    scope: Some(r.get::<_, String>(9)?).filter(|s| !s.is_empty()),
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    /// Daily series from `daily_rollup` for the last `days` local days, including today.
    pub fn series(&self, days: u32, now: i64, account: Option<&str>) -> Result<Vec<SeriesPoint>> {
        let from = self.day(self.range_start(days, now));
        let mut st = self.db.prepare(
            "SELECT day, provider, SUM(input+output+cache_write+cache_read), SUM(cost_usd) FROM daily_rollup
             WHERE day>=?1 AND (?2 IS NULL OR account_id=?2) GROUP BY day, provider ORDER BY day, provider",
        )?;
        let v = st
            .query_map(params![from, account], |r| {
                Ok(SeriesPoint {
                    day: r.get(0)?,
                    provider: r.get(1)?,
                    tokens: r.get::<_, i64>(2)? as u64,
                    cost_usd: r.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    /// Record that a thread on `account_id` is waiting because of a limit. Never moves it elsewhere.
    pub fn hold_chat(&self, account_id: &str, thread_id: i64, now: i64) -> Result<()> {
        self.db.execute(
            "INSERT INTO limit_waiting VALUES(?1,?2,?3) ON CONFLICT(thread_id) DO UPDATE SET account_id=?2",
            params![thread_id, account_id, now],
        )?;
        Ok(())
    }
    pub fn release_chat(&self, thread_id: i64) -> Result<bool> {
        Ok(self
            .db
            .execute("DELETE FROM limit_waiting WHERE thread_id=?1", [thread_id])?
            > 0)
    }
    pub fn waiting_chats(&self, account_id: &str) -> Result<u64> {
        Ok(self.db.query_row(
            "SELECT COUNT(*) FROM limit_waiting WHERE account_id=?1",
            [account_id],
            |r| r.get::<_, i64>(0),
        )? as u64)
    }

    /// Windows at >= 100 % with a reset still ahead (unknown reset counts as ahead).
    pub fn limit_hits(&self, account: Option<&str>, now: i64) -> Result<Vec<LimitHit>> {
        self.limits(account, now)?
            .into_iter()
            .filter(|l| l.used_pct >= 100.0 && l.resets_at.is_none_or(|r| r > now))
            .map(|l| {
                Ok(LimitHit {
                    waiting_chats: self.waiting_chats(&l.account_id)?,
                    provider: l.provider,
                    account_id: l.account_id,
                    window: l.window,
                    used_pct: l.used_pct,
                    resets_at: l.resets_at,
                    observed_at: l.observed_at,
                    source: l.source,
                    via: l.via,
                    note: l.note,
                })
            })
            .collect()
    }

    pub fn blocks(&self, account: Option<&str>, now: i64) -> Result<Vec<Block>> {
        Ok(blocks(&self.events(0, account)?, now))
    }

    /// Today's and this month's spend for the spend cap and Home, every account together. Home reads it on every
    /// reload, so only this month's rows (from local midnight on the 1st) and only the columns the sums need are read,
    /// in time order, priced on read as `events` prices them.
    pub fn spend(&self, now: i64) -> Result<Spend> {
        let zoned =
            |t: i64| jiff::Timestamp::from_millisecond(t).map(|t| t.to_zoned(self.tz.clone()));
        let start = |d: jiff::civil::Date| {
            d.to_zoned(self.tz.clone())
                .map(|z| z.timestamp().as_millisecond())
        };
        let (today, month) = match zoned(now).map(|z| z.date()) {
            Ok(d) => (
                start(d).unwrap_or(now),
                start(d.first_of_month()).unwrap_or(now),
            ),
            Err(_) => return Ok(Spend::default()),
        };
        // An older usage.db opened read-only has no stamp table: its rows are no Pilot's.
        let stamped = self
            .db
            .prepare_cached(
                "SELECT 1 FROM sqlite_master WHERE type='table' AND name='session_captains'",
            )?
            .exists([])?;
        let mut st = self.db.prepare_cached(if stamped {
            "SELECT ts,model,input,output,cache_write,cache_read,cost_usd,c.captain FROM usage_events e
             LEFT JOIN session_captains c ON c.session_id=e.session_id WHERE ts>=?1 AND ts<=?2 ORDER BY ts"
        } else {
            "SELECT ts,model,input,output,cache_write,cache_read,cost_usd,NULL FROM usage_events WHERE ts>=?1 AND ts<=?2 ORDER BY ts"
        })?;
        let mut rows = st.query(params![month, now])?;
        let mut s = Spend::default();
        while let Some(r) = rows.next()? {
            let ts: i64 = r.get(0)?;
            let n = |k: usize| r.get::<_, i64>(k).map(|v| v as u64);
            let (i, o, w, c) = (n(2)?, n(3)?, n(4)?, n(5)?);
            let cost = match r.get::<_, Option<f64>>(6)? {
                Some(usd) => Some(usd),
                None => pricing::cost(&r.get::<_, String>(1)?, i, o, w, c),
            };
            match cost {
                Some(usd) => {
                    s.month_usd += usd;
                    if let Some(c) = r.get::<_, Option<String>>(7)? {
                        *s.pilots.entry(c).or_default() += usd;
                    }
                    if ts >= today {
                        s.today_usd += usd;
                    }
                }
                None => s.unpriced_tokens += i + o + w + c,
            }
        }
        Ok(s)
    }

    pub fn summary(&self, days: u32, now: i64, account: Option<&str>) -> Result<UsageSummary> {
        let since = self.range_start(days, now);
        let evs = self.events_agg(since, account)?;
        let last = evs.last().map(|e| e.ts()).unwrap_or(0);
        let total: u64 = evs.iter().map(|e| e.tokens()).sum();
        // fold from +0: an empty f64 sum is -0.0, which prints as "$-0" on a fresh machine.
        let cost: f64 = evs
            .iter()
            .filter_map(|e| e.cost_usd())
            .fold(0.0, |a, c| a + c);
        let (cr, denom) = evs.iter().fold((0u64, 0u64), |(a, b), e| {
            (a + e.cache_read(), b + e.cache_denom())
        });
        let unpriced =
            |e: &&AggEv| e.cost_source() == CostSource::Unpriced || e.cost_usd().is_none();
        let mut unpriced_models: Vec<String> = evs
            .iter()
            .filter(unpriced)
            .map(|e| e.model().to_string())
            .collect();
        unpriced_models.sort();
        unpriced_models.dedup();
        let unpriced_tokens = evs.iter().filter(unpriced).map(|e| e.tokens()).sum();
        let active = blocks(&evs, now).into_iter().find(|b| b.active);
        Ok(UsageSummary {
            days,
            series: self.series(days, now, account)?,
            total_tokens: Tagged::new(total, Source::Log, last, now),
            api_equivalent_usd: Tagged::new(cost, Source::Estimate, last, now),
            cache_hit_ratio: Tagged::new(
                if denom == 0 {
                    0.0
                } else {
                    cr as f64 / denom as f64
                },
                Source::Log,
                last,
                now,
            ),
            burn_rate_tokens_per_min: active.as_ref().map(|b| b.burn_tokens_per_min.clone()),
            active_block: active,
            limits: self.limits(account, now)?,
            unpriced_models,
            unpriced_tokens,
            pricing_snapshot: pricing::snapshot().snapshot.clone(),
            sessions: Tagged::new(session_counts(&evs), Source::Log, last, now),
            by_project: by_project(&evs),
            by_agent: by_agent(&evs),
            prior: self.prior_totals(self.day_start_back(since, days), since, days, account)?,
            limit_hits: self.limit_hits(account, now)?,
        })
    }

    /// `prior` totals without materializing the window's rows: priced rows sum in SQL, and the few
    /// rows with no stored price are priced here with the same snapshot `price_on_read` uses.
    fn prior_totals(
        &self,
        from: i64,
        until: i64,
        days: u32,
        account: Option<&str>,
    ) -> Result<PeriodTotals> {
        let (tokens, cost, main): (i64, f64, i64) = self.db.query_row(
            "SELECT COALESCE(SUM(input+output+cache_write+cache_read),0), COALESCE(SUM(cost_usd),0),
             (SELECT COUNT(*) FROM (SELECT 1 FROM usage_events
               WHERE ts>=?1 AND ts<?2 AND (?3 IS NULL OR account_id=?3) GROUP BY provider, session_id))
             FROM usage_events WHERE ts>=?1 AND ts<?2 AND (?3 IS NULL OR account_id=?3)",
            params![from, until, account],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let sub: i64 = self.db.query_row(
            "SELECT COUNT(*) FROM (SELECT 1 FROM usage_events
              WHERE ts>=?1 AND ts<?2 AND (?3 IS NULL OR account_id=?3) AND sidechain<>0
              GROUP BY session_id, agent_id)",
            params![from, until, account],
            |r| r.get(0),
        )?;
        let mut st = self.db.prepare(
            "SELECT model,input,output,cache_write,cache_read FROM usage_events
             WHERE ts>=?1 AND ts<?2 AND (?3 IS NULL OR account_id=?3) AND cost_usd IS NULL",
        )?;
        let est: f64 = st
            .query_map(params![from, until, account], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)? as u64,
                    r.get::<_, i64>(2)? as u64,
                    r.get::<_, i64>(3)? as u64,
                    r.get::<_, i64>(4)? as u64,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .filter_map(|(m, i, o, cw, cr)| pricing::cost(&m, i, o, cw, cr))
            .sum();
        Ok(PeriodTotals {
            days,
            tokens: tokens as u64,
            api_equivalent_usd: cost + est,
            sessions: (main + sub) as u64,
        })
    }
}

/// ccusage 5-hour blocks: a block starts at the first event floored to the hour and holds events
/// with `ts < start + 5h`; the next event after that opens a new block.
fn price_on_read(mut e: UsageEvent) -> UsageEvent {
    if e.cost_usd.is_none() {
        if let Some(c) = pricing::cost(&e.model, e.input, e.output, e.cache_write, e.cache_read) {
            e.cost_usd = Some(c);
            e.cost_source = CostSource::Estimate;
        }
    }
    e
}

pub fn blocks<E: EvFields>(evs: &[E], now: i64) -> Vec<Block> {
    let mut sorted: Vec<&E> = evs.iter().collect();
    sorted.sort_by_key(|e| e.ts());
    let mut groups: Vec<(i64, Vec<&E>)> = vec![];
    for e in sorted {
        match groups.last_mut() {
            Some((start, g)) if e.ts() < *start + BLOCK => g.push(e),
            _ => groups.push((e.ts() - e.ts().rem_euclid(HOUR), vec![e])),
        }
    }
    groups
        .into_iter()
        .map(|(start, g)| {
            let end = start + BLOCK;
            let last = g.last().map(|e| e.ts()).unwrap_or(start);
            let tokens: u64 = g.iter().map(|e| e.tokens()).sum();
            let cost: f64 = g
                .iter()
                .filter_map(|e| e.cost_usd())
                .fold(0.0, |a, c| a + c);
            let active = now >= start && now < end;
            let mins = ((if active { now } else { last }) - start).max(60_000) as f64 / 60_000.0;
            let burn = tokens as f64 / mins;
            let projected = active.then(|| {
                Tagged::new(
                    tokens + (burn * ((end - now) as f64 / 60_000.0)) as u64,
                    Source::Estimate,
                    last,
                    now,
                )
            });
            Block {
                start,
                end,
                active,
                tokens: Tagged::new(tokens, Source::Log, last, now),
                cost_usd: Tagged::new(cost, Source::Estimate, last, now),
                burn_tokens_per_min: Tagged::new(burn, Source::Estimate, last, now),
                projected_tokens: projected,
            }
        })
        .collect()
}

/// Rolling 7x24 h token total from logs (used when no server weekly snapshot exists).
pub fn rolling_week(evs: &[UsageEvent], now: i64) -> Tagged<u64> {
    let w: Vec<&UsageEvent> = evs
        .iter()
        .filter(|e| e.ts > now - WEEK && e.ts <= now)
        .collect();
    let last = w.iter().map(|e| e.ts).max().unwrap_or(0);
    Tagged::new(
        w.iter().map(|e| e.tokens()).sum(),
        Source::Estimate,
        last,
        now,
    )
}

// serde_json instantiates each `Deserialize` impl once per deserializer type. Parsing every
// input through `serde_json::Value` keeps one copy per type: the same impl the many `from_value`
// callsites already link (the app binary's 17 MiB cap).
#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_to_string_pretty<T: serde::Serialize + ?Sized>(
    t: &T,
) -> serde_json::Result<String> {
    serde_json::to_string_pretty(&serde_json::to_value(t)?)
}

#[allow(dead_code)] // some crates only call it under a feature or a test
pub(crate) fn json_from_str<T: serde::de::DeserializeOwned>(s: &str) -> serde_json::Result<T> {
    serde_json::from_value(serde_json::from_slice(s.as_bytes())?)
}
