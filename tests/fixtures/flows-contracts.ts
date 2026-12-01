/**
 * contracts.ts — wire types for the core crates, transcribed 1:1 from
 * /workspace/sequence-next-core/docs/CORE-API.md (v4, commit 23b0b30 on feat/core-crates,
 * crates seq-accounts / seq-usage / seq-clis). snake_case, lowercase enum strings,
 * timestamps in Unix ms (UTC). Nothing else in the UI imports core shapes directly:
 * adapt.ts turns these into view models (view.ts). If CORE-API.md changes, change this
 * file and let `tsc` point at adapt.ts.
 */

export type Ms = number;
export type Pairs = [string, string][];

// ---------------------------------------------------------------- shared
export type TagSource = "server" | "log" | "estimate" | "run";
export type TagFreshness = "live" | "recent" | "stale" | "unknown";
export type Tagged<T> = { value: T; source: TagSource; observed_at: Ms; freshness: TagFreshness };

// ---------------------------------------------------------------- seq-accounts
export type Provider = "claude" | "codex" | "gemini" | "opencode" | "cursor" | "grok";
export type Account = {
  id: string; provider: Provider; label: string; color?: string | null; home: string; imported: boolean; created_at: Ms;
  /** v2: last values the CLI's own status reported; null until then. */
  identity?: string | null; plan?: string | null;
  /** v9: `endpoint` is the person's own proxy (opt-in): the CLI is pointed at `base_url`; the key, if any, is only in
   * the OS credential store (`has_key`). Missing on older rows: `cli`. */
  kind?: AccountKind; base_url?: string | null; has_key?: boolean;
};
export type AccountKind = "cli" | "endpoint";
/** v9: the person's default account for a provider in a scope ("global", "workspace:<id>", "project:<id>"). A thread pin
 * always wins over it; it never comes from usage. */
export type AccountDefault = { scope: string; provider: Provider; account_id: string };
/** v9: `accounts_remove`. The chats pinned to the account lost the pin (each runs on its default next). */
export type Removed = { removed: boolean; unpinned: number[] };
/** v9: "Test connection": one GET of `<base>/v1/models`. `status` null when nothing answered. Never carries the key. */
export type EndpointTest = { ok: boolean; url: string | null; status: number | null; models: number | null; detail: string };
export type PlanInfo = { name: string; raw: string; source: "cli_status" };
export type SignInStatus = {
  account_id: string;
  /** v2 adds expired (stored login exists, CLI says not signed in) and signing_in (< 15 min since accounts_login). */
  state: "signed_in" | "signed_out" | "expired" | "signing_in" | "unknown";
  method: "cli_status" | "file_exists" | "none";
  detail?: string | null;
  checked_at: Ms;
  identity?: string | null;
  plan?: PlanInfo | null;
  /** expired: first seen expired; signing_in: login start. */
  since?: Ms | null;
};
/** v2: existence checks only, never contents. */
export type DetectReport = {
  searched: string[];
  checked_paths: string[];
  found: { provider: Provider; home: string; has_login: boolean }[];
  api_keys: { provider: "anthropic" | "openai"; env_var: string; configured: boolean }[];
};
/** Explicit env for one spawn; the CLI reads its own credentials from `config_dir`. */
export type RunEnv = { account_id: string; provider: Provider; config_dir: string; env: Pairs };
export type LoginFlow = { kind: "pty"; argv: string[]; env: Pairs };
export type ThreadPin = { thread_id: number; account_id: string; pinned_at: Ms };

// ---------------------------------------------------------------- seq-usage
export type UsageEvent = {
  provider: Provider; account_id: string; session_id: string; model: string; ts: Ms;
  input: number; output: number; cache_write: number; cache_read: number; reasoning: number;
  cost_usd: number | null; cost_source: "log" | "estimate" | "unpriced"; dedupe_key: string;
  project: string; sidechain: boolean; agent_id: string;
};
export type LimitSource = TagSource;
export type LimitWindowKind = "five_hour" | "weekly";
export type LimitSnapshot = {
  provider: Provider; account_id: string; window: LimitWindowKind; used_pct: number;
  /** null when the log line carried no reset time (never guessed). */
  resets_at: Ms | null; source: LimitSource; observed_at: Ms; freshness: TagFreshness;
  /** v3: which feed it came from; the newest observation per (account, window) wins. null on older rows. */
  via?: LimitVia | null;
  /** v4: which models a Claude window covers; null for five_hour and Codex. Kept per (account, window, note). */
  note?: LimitNote | null;
};
/** v4: seven_day -> all_models, seven_day_opus -> opus_only, seven_day_sonnet -> sonnet_only. */
export type LimitNote = "all_models" | "opus_only" | "sonnet_only";
/** v3 limit feeds: statusline, rate_limit_event and rollout carry source "server"; log is "log". */
export type LimitVia = "statusline" | "rate_limit_event" | "log" | "rollout";
export type Block = {
  start: Ms; end: Ms; active: boolean; tokens: Tagged<number>; cost_usd: Tagged<number>;
  burn_tokens_per_min: Tagged<number>; projected_tokens?: Tagged<number> | null;
};
export type SeriesPoint = { day: string; provider: Provider; tokens: number; cost_usd: number };
export type UsageDays = 7 | 30 | 90;
export type SessionCounts = { total: number; main: number; subagent: number };
export type ProjectRow = { project: string; tokens: number; cost_usd: number; share: number; sessions: number };
export type AgentRow = { provider: Provider; model: string; agent: "main" | "subagent"; tokens: number; cost_usd: number; sessions: number; calls: number; avg_call_tokens: number };
export type PeriodTotals = { days: number; tokens: number; api_equivalent_usd: number; sessions: number };
export type LimitHit = { provider: Provider; account_id: string; window: LimitWindowKind; used_pct: number; resets_at: Ms | null; observed_at: Ms; source: LimitSource; waiting_chats: number; via?: LimitVia | null; note?: LimitNote | null };
export type UsageSummary = {
  days: UsageDays; series: SeriesPoint[]; total_tokens: Tagged<number>; api_equivalent_usd: Tagged<number>;
  cache_hit_ratio: Tagged<number>; burn_rate_tokens_per_min?: Tagged<number> | null; active_block?: Block | null;
  limits: LimitSnapshot[]; unpriced_models: string[]; unpriced_tokens?: number; pricing_snapshot: string;
  sessions: Tagged<SessionCounts>; by_project: ProjectRow[]; by_agent: AgentRow[]; prior: PeriodTotals; limit_hits: LimitHit[];
};

// ---------------------------------------------------------------- seq-clis
/** v3 "gh" is a tracked CLI (detect, version, update, auth status), not an agent provider. */
export type Tool = "claude" | "codex" | "gemini" | "opencode" | "cursor-agent" | "grok" | "gh";
export type InstallMethod = "npm" | "pnpm" | "bun" | "volta" | "brew" | "native" | "winget" | "scoop" | "system" | "unknown";
export type Pin = { version: string; reason: string };
export type MethodLabel = "npm global" | "pnpm global" | "bun global" | "Volta" | "Homebrew" | "native installer" | "unknown" | "winget" | "Scoop" | "system package" | "npm global (.cmd shim)";
export type CliInstall = {
  tool: Tool; path: string; real_path: string; version: string; method: InstallMethod; shadowed_by?: string | null; pinned?: Pin | null;
  package?: string | null; method_label: MethodLabel;
};
export type LatestInfo = { tool: Tool; version: string; source: "npm" | "github"; fetched_at: Ms };
export type StepId = "wait_idle" | "install" | "smoke_test" | "rollback" | "smoke_previous" | "update" | "remove" | "verify";
export type UpdatePlan = {
  tool: Tool; from: string; to: string; argv: string[]; env: Pairs; needs_privilege: boolean; advisory?: string | null; keep_previous: boolean;
  running_chats: number; steps: StepId[]; pinnable?: boolean;
};
export type OutcomeStatus = "updated" | "rolled_back" | "waiting" | "skipped" | "failed";
export type FixId = "retry" | "run_manually" | "keep_pinned" | "unpin" | "npm_user_prefix" | "reinstall_with_brew" | "reinstall_with_winget";
export type UpdateOutcome = { tool: Tool; from: string; to: string; status: OutcomeStatus; smoke: string; log: string[]; at: Ms; command?: string | null; fixes: FixId[]; reason?: string | null };
export type ReleaseInfo = { tool: Tool; version: string; package?: string | null; released_at: Ms; notes: string[]; url?: string | null; source: "npm" | "github"; tested: boolean };
export type PolicyMode = "auto" | "ask" | "never";
export type UpdatePolicy = { tested: PolicyMode; untested: PolicyMode };
export type UpdateCheck = { tool: Tool; current: string; latest: string; tested: boolean; action: "none" | "pinned" | PolicyMode };
export type UpdateProgress = { tool: Tool; to: string; step: StepId; state: "active" | "done" | "failed"; index: number; total: number; pct: number; line?: string | null };
export type HistoryEntry = { at: Ms; tool: Tool; from: string; to: string; method: InstallMethod; status: OutcomeStatus };
export type Platform = "linux" | "macos" | "windows";
/** v8: two or more installs of one tool. Keep one (the recommended, else the one that runs), update it, remove the rest. */
export type ResolvePlan = {
  tool: Tool; summary: string; keep: { path: string; method: InstallMethod; version?: string | null; active: boolean };
  update?: UpdatePlan | null; remove: { path: string; method: InstallMethod; version?: string | null; argv: string[]; command: string }[];
  safe: boolean; action: string; detail: string; commands: string[];
};
/** v3: from `gh auth status` output only, never hosts.yml or a token. */
export type CliAuthState = "signed_in" | "signed_out" | "revoked" | "unknown";
export type CliAuthStatus = { tool: "gh"; state: CliAuthState; identity?: string | null; host?: string | null; scopes: string[]; detail?: string | null; checked_at: Ms };

// ---------------------------------------------------------------- commands
export const COMMANDS = {
  accountsList: "accounts_list",
  accountsAdd: "accounts_add",
  accountsRemove: "accounts_remove",
  accountsStatus: "accounts_status",
  accountsLogin: "accounts_login",
  accountsLoginCancel: "accounts_login_cancel",
  accountsDetect: "accounts_detect",
  accountsRunEnv: "accounts_run_env",
  accountsPinThread: "accounts_pin_thread",
  /** Manual, user-initiated only. No automatic rotation exists. */
  accountsSwitchThread: "accounts_switch_thread",
  accountsRename: "accounts_rename",
  accountsSignOut: "accounts_sign_out",
  accountsDefaults: "accounts_defaults",
  accountsSetDefault: "accounts_set_default",
  /** Opt-in: the person's own proxy. The key travels on seqd's stdin only. */
  accountsAddEndpoint: "accounts_add_endpoint",
  accountsTestEndpoint: "accounts_test_endpoint",
  accountsPinGet: "accounts_pin_get",
  usageSummary: "usage_summary",
  usageBlocks: "usage_blocks",
  usageLimits: "usage_limits",
  usageRescan: "usage_rescan",
  usageHoldChat: "usage_hold_chat",
  usageReleaseChat: "usage_release_chat",
  clisScan: "clis_scan",
  clisLatest: "clis_latest",
  clisPlanUpdate: "clis_plan_update",
  clisUpdate: "clis_update",
  clisPin: "clis_pin",
  clisUnpin: "clis_unpin",
  clisRelease: "clis_release",
  clisCheck: "clis_check",
  clisHistory: "clis_history",
  clisPolicyGet: "clis_policy_get",
  clisPolicySet: "clis_policy_set",
  clisPlatform: "clis_platform",
  clisAuthStatus: "clis_auth_status",
  clisResolvePlan: "clis_resolve_plan",
  clisResolve: "clis_resolve",
} as const;
export type CommandName = (typeof COMMANDS)[keyof typeof COMMANDS];

export type CommandArgs = {
  // `fresh` (reads only): skip the shell's read cache and refresh it. Only setup's poll asks (CORE-API "Fresh reads").
  accounts_list: { fresh?: boolean };
  accounts_add: { provider: Provider; label: string; color?: string; import_default?: boolean };
  accounts_remove: { id: string };
  accounts_status: { id?: string; fresh?: boolean };
  accounts_login: { id: string };
  accounts_login_cancel: { id: string };
  accounts_detect: { fresh?: boolean };
  accounts_run_env: { id: string };
  accounts_pin_thread: { thread_id: number; account_id: string };
  accounts_switch_thread: { thread_id: number; account_id: string };
  accounts_rename: { id: string; label: string };
  accounts_sign_out: { id: string };
  accounts_defaults: Record<string, never>;
  // No account_id clears the scope's default (the answer is then whether one was set).
  accounts_set_default: { scope: string; provider: Provider; account_id?: string };
  accounts_add_endpoint: { provider: "claude" | "codex"; label: string; base_url: string; key?: string };
  accounts_test_endpoint: { id: string };
  accounts_pin_get: { thread_id: number };
  // The shell's commands take no account filter (CORE-API "Usage"): the answer covers every account, and the pages pick one.
  usage_summary: { days: UsageDays };
  usage_blocks: Record<string, never>;
  usage_limits: Record<string, never>;
  usage_rescan: Record<string, never>;
  usage_hold_chat: { account_id: string; thread_id: number };
  usage_release_chat: { thread_id: number };
  clis_scan: { fresh?: boolean };
  clis_latest: { tool?: Tool };
  clis_plan_update: { tool: Tool; to?: string };
  clis_update: { tool: Tool; to?: string };
  clis_pin: { tool: Tool; version: string; reason: string };
  clis_unpin: { tool: Tool };
  clis_release: { tool: Tool; version?: string };
  clis_check: Record<string, never>;
  clis_history: { tool?: Tool; limit?: number };
  clis_policy_get: Record<string, never>;
  clis_policy_set: { tested?: PolicyMode; untested?: PolicyMode };
  clis_platform: Record<string, never>;
  clis_auth_status: { tool: "gh" };
  clis_resolve_plan: { tool: Tool; to?: string };
  clis_resolve: { tool: Tool; to?: string };
};
export type CommandResult = {
  accounts_list: Account[];
  accounts_add: Account;
  accounts_remove: Removed;
  accounts_status: SignInStatus[];
  accounts_login: LoginFlow;
  accounts_login_cancel: SignInStatus;
  accounts_detect: DetectReport;
  accounts_run_env: RunEnv;
  accounts_pin_thread: ThreadPin;
  accounts_switch_thread: ThreadPin;
  accounts_rename: Account;
  accounts_sign_out: SignInStatus;
  accounts_defaults: AccountDefault[];
  accounts_set_default: AccountDefault | boolean;
  accounts_add_endpoint: Account;
  accounts_test_endpoint: EndpointTest;
  accounts_pin_get: ThreadPin | null;
  usage_summary: UsageSummary;
  usage_blocks: Block[];
  usage_limits: LimitSnapshot[];
  usage_rescan: { ingested: number };
  usage_hold_chat: LimitHit[];
  usage_release_chat: boolean;
  clis_scan: CliInstall[];
  clis_latest: LatestInfo[];
  clis_plan_update: UpdatePlan;
  clis_update: UpdateOutcome;
  clis_pin: CliInstall;
  clis_unpin: CliInstall;
  clis_release: ReleaseInfo;
  clis_check: UpdateCheck[];
  clis_history: HistoryEntry[];
  clis_policy_get: UpdatePolicy;
  clis_policy_set: UpdatePolicy;
  clis_platform: Platform;
  clis_auth_status: CliAuthStatus;
  clis_resolve_plan: ResolvePlan | null;
  clis_resolve: UpdateOutcome;
};

export const EVENTS = {
  accountsStatus: "accounts://status",
  accountsChanged: "accounts://changed",
  usageIngested: "usage://ingested",
  usageLimits: "usage://limits",
  usageThreshold: "usage://threshold",
  usageLimitHit: "usage://limit_hit",
  clisUpdateAvailable: "clis://update_available",
  clisUpdateProgress: "clis://update_progress",
  clisUpdated: "clis://updated",
  clisUpdateFailed: "clis://update_failed",
  clisUpdateSkipped: "clis://update_skipped",
} as const;

export type EventName = (typeof EVENTS)[keyof typeof EVENTS];
/** Payload per event (v2 table "Live events"). seqd watch lines are { event, at, payload }. */
export type EventPayload = {
  "accounts://status": SignInStatus;
  "accounts://changed": Account[];
  "usage://ingested": { count: number };
  "usage://limits": LimitSnapshot;
  "usage://threshold": { account_id: string; window: LimitWindowKind; pct: 80 | 95 | 100 };
  "usage://limit_hit": LimitHit;
  "clis://update_available": UpdateCheck;
  "clis://update_progress": UpdateProgress;
  "clis://updated": UpdateOutcome;
  "clis://update_failed": UpdateOutcome;
  "clis://update_skipped": UpdateOutcome;
};
export type WatchLine<E extends EventName = EventName> = { event: E; at: Ms; payload: EventPayload[E] };
