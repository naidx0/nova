import { useCallback, useEffect, useMemo, useRef, useSyncExternalStore } from "react";
import { areaOf, QueryStore, type EventArea, type Identity, type Stream } from "./queries";
export type { EventArea } from "./queries";
import type { Profile } from "./profile";
export type Data = Record<string, any>;
/** The limit error or pause holding a turn (docs/CORE-API.md, "The limit card"). */
export type LimitHold = {
  id: number;
  provider: string;
  resets_at_ms: number;
  armed: boolean;
  waiting: boolean;
  switch_to?: string;
};
// Group, select and save by resolved. Keep the original path for the engine to verify.
export type HistoryItem = { key: string; file: string; path: string; resolved: string; at: number; sensitive?: boolean };
export type Imported = { provider: string; model: string; folder: string | null; truncated?: boolean };
export type ThreadMention = { thread_uid: string };
export type Thread = {
  thread_uid?: string;
  machine_key?: string | null;
  machine_transport?: string;
  imported?: boolean;
  id: string;
  title: string;
  /** The project it is filed under: its repository's name on every computer, else its folder's. */
  workspace: string;
  /** Its folder on this computer; empty for a copy of another computer's thread. */
  folder?: string;
  copy?: boolean;
  /** Its project's identity on every computer: `git:host/owner/repo`, `path:<hash>` for a folder with no remote. */
  repo?: string;
  pinned: boolean;
  settled: boolean;
  status: string;
  branch: string;
  elapsed_secs: number;
  running_subagents: number;
  last_at_ms?: number;
  /** The agent the thread runs on now, for its row's mark. */
  agent?: string;
};
export type Subagent = {
  id: string;
  title: string;
  model: string;
  effort: string;
  worktree: string;
  running: boolean;
  done: boolean;
  stopped: boolean;
  failed: boolean;
  started_at_ms?: number | null;
  elapsed_secs: number;
  /** Omitted when the sub-thread runs here. */
  machine_name?: string;
  /** It works in its lead's folder on this computer: only then do its file links open the lead's Files. */
  parent_folder?: boolean;
};
export type SessionRow = {
  id: number;
  title: string;
  agent: string;
  model: string;
  status: "queued" | "running" | "waiting" | "done" | "failed" | "stopped";
  files: number;
  plus: number;
  minus: number;
  pr: string | null;
  pr_state: string | null;
  latest: string;
  runs_on: string;
  machine_name?: string;
  parent_folder: boolean;
};
export type RelayTrace = {
  id: string;
  from_id: string;
  from_name: string;
  to_id: string;
  to_name: string;
  to_is_pilot: boolean;
  timestamp: string;
  status: "Replied" | "Delivered" | "Waiting";
  message: string;
  reply: [string, string] | null;
  pr_number: number | null;
};
export type Delegation = {
  subagent_counts: Record<"total" | "running" | "done" | "stopped" | "failed", number>;
  relays: RelayTrace[];
  step: { label: string; target: string; started_at_ms: number } | null;
  turn_started_at_ms: number | null;
};
export type Model = {
  id: string;
  name: string;
  efforts: string[];
  recommended?: string;
  label?: string;
  /** Speeds the CLI advertises beyond its own default, by its own ids and names. */
  speeds?: { id: string; name: string; desc: string }[];
};
/** One installed CLI on Settings > Providers: its version against the newest the background check found. */
export type CliUpdate = {
  name: string;
  version?: string | null;
  latest?: string | null;
  available: boolean;
  auto: boolean;
  can_update: boolean;
  update_note?: string | null;
};
export type Provider = {
  id: string;
  name: string;
  models: Model[];
  bin?: string[];
  login?: string[];
  source?: string;
  plan: string;
};
// A provider's older models: those whose version is a major release behind its newest (Opus 4.8 beside Opus 5.5).
// A model whose name carries no version (an alias such as Opus) is never older.
const major = (m: Model) => Number(/\b(\d+)(?:\.\d+)?\b/.exec(m.label || m.name)?.[1]);
export function olderModels(models: Model[]) {
  const top = Math.max(0, ...models.map(major).filter((n) => n > 0));
  return new Set(models.filter((m) => major(m) < top).map((m) => m.id));
}
// The name each model is shown by, distinct within its provider. Claude Code's `default` alias names the model it runs
// ("Opus 5.5"), the same model the `opus` alias names, so the alias says it is the default.
export function modelLabels(models: Model[]) {
  const base = (m: Model) => m.label || m.name;
  const names = new Map<string, string>();
  for (const m of models) {
    const name = base(m);
    const twin = models.some((o) => o !== m && base(o) === name);
    names.set(
      m.id,
      !twin ? name : m.id === "default" ? (/\(default\)$/i.test(name) ? name : name + " (default)")
        : models.find((o) => base(o) === name && o.id !== "default") === m ? name : name + " (" + m.id + ")",
    );
  }
  return names;
}
// Display names only. Keep the provider's exact effort IDs for requests and defaults.
export function effortLabel(effort: string) {
  if (effort === "xhigh") return "X-high";
  return effort.charAt(0).toUpperCase() + effort.slice(1);
}
// A provider's models as Settings lists them: the current ones, then the older ones it folds away.
export function providerModels(models: Model[]) {
  const names = modelLabels(models);
  const old = olderModels(models);
  const row = (m: Model) => ({ id: m.id, label: names.get(m.id) || m.name });
  return { current: models.filter((m) => !old.has(m.id)).map(row), older: models.filter((m) => old.has(m.id)).map(row) };
}
// Whether a picker row is the thread's model: by id, since a provider with a hidden model is a copy (visibleProviders).
export const samePick = (provider: { id: string } | undefined, model: { id: string } | undefined, p: { id: string }, m: { id: string }) =>
  provider?.id === p.id && model?.id === m.id;
// Bare ids hide only picker rows. Removing the card also hides the provider when it is the current pick.
export const removedProvider = (id: string) => "removed:" + id;
// The catalog is for Add. A saved removal wins over both explicit additions and older account records.
export function localProviders(models: DesktopRpc["models"][1] | undefined, prefs: Prefs) {
  const added = new Set([...(models?.configured || []), ...(prefs.added || [])]);
  return (models?.providers || []).filter(p => added.has(p.id) && !prefs.hidden?.includes(removedProvider(p.id)));
}
// The providers the model picker lists: every one the person has not hidden, and the one the thread runs on. A model
// is hidden as "<provider>/<model>" (Settings > Providers), except the one the thread runs on.
export function visibleProviders<P extends { id: string; models?: Model[] }>(
  providers: P[],
  hidden: string[] | undefined,
  current?: string,
  model?: string,
) {
  const off = (p: P, m: Model) => !(p.id === current && m.id === model) && !!hidden?.includes(p.id + "/" + m.id);
  return providers
    .filter((p) => !hidden?.includes(removedProvider(p.id)) && (p.id === current || !hidden?.includes(p.id)))
    .map((p) => (p.models?.some((m) => off(p, m)) ? { ...p, models: p.models.filter((m) => !off(p, m)) } : p));
}
// The newest message of a channel or a Pilot's DM, as `home` gives it.
export type Last = {
  thread_id: number; message_id: number; sender_name: string; preview: string; timestamp: number; unread: number;
};
// A channel's or a Pilot's newest message as one line: "Maya: hi how are you guys".
export const said = (l: Last) => (l.sender_name ? l.sender_name + ": " : "") + l.preview;
export type Pilot = {
  last?: Last | null;
  id: string;
  name: string;
  role: string;
  agent: string;
  model?: string;
  effort?: string;
  routine?: Data;
  /** What the Pilot may do (its profile's flattened `pilot.permission`); `read_only` makes no changes. */
  permission?: string;
};
export type Home = {
  workbench: { threads: Thread[]; machine_by_thread?: Record<string, string>; sessions?: Record<string, "host" | "member"> };
  projects: { name: string; path: string }[];
  pending: Data[];
  spaces: Data[];
  channels: (Data & { last?: Last | null })[];
  pilots: Pilot[];
};
export type Change = { name: string; add: number | null; del: number | null };
// A thread's code review (docs/CORE-API.md "Code review"): findings kept with the thread, P1 first.
export type Severity = "P1" | "P2" | "P3";
export type FindingStatus = "open" | "fixing" | "fixed" | "dismissed";
export type ReviewFinding = {
  id: string;
  severity: Severity;
  title: string;
  why: string;
  file: string;
  start: number;
  end: number;
  fix?: string;
  status: FindingStatus;
  round: number;
};
export type Reviewer = { provider: string; model: string | null; effort?: string };
export type CodeReview = {
  state: "idle" | "running" | "done" | "failed" | "cancelled";
  error?: string;
  reviewer: Reviewer | null;
  scope: string | null;
  round: number;
  next: number;
  findings: ReviewFinding[];
  at_ms: number;
  // Where the thread's folder sits in its repository ("packages/app"); absent at its top.
  within?: string;
  reviewers: string[];
  // The reviewer a new review starts on unless one is picked; null when no agent here can review.
  suggested: Reviewer | null;
};
export type OutputRef = { thread: string } & ({ artifact_id: number } | { message_id: number });
export type OutputAction = "apps" | "open" | "with" | "look" | "show" | "copy" | "path" | "share";
export type OutputApp = { name: string; id: string };
export type TurnArtifact = {
  id: number;
  turn_id: number | null;
  title: string;
  path: string;
  kind: string;
  language?: string;
  /** The thread to ask for its content with: set only when another computer runs the thread. */
  thread?: string;
};
export type Panel = {
  // A diff reached from a turn, including View source from its preview.
  turn?: { id: number; thread?: string; folder?: string };
  tool: string;
  name?: string;
  // The line Files opens its file at.
  line?: number;
  html?: string;
  markdown?: string;
  // An artifact's own content, for Copy and Open in browser; `html` is the page the pane draws from it.
  source?: string;
  // A side thread's Files tab keeps the identity of its own host after the inspector closes.
  fileHost?: { thread: string; online: boolean } | null;
  // Preview a linked HTML document instead of editing it.
  page?: boolean;
  // The thread of another computer the artifact came from: its pictures come from there.
  thread?: string;
  // The changed file a page was opened from: its source opens read-only in the diff.
  file?: string;
  // A file drawn by its type (a picture, a PDF, a film, a sound, a table, JSON, a notebook): read from where the thread
  // runs, or drawn from `source` when it is an artifact's own text (file_preview.tsx).
  path?: string;
  // A published preview can share its display path with a file or another artifact.
  artifactId?: number;
  // The project action run the Terminal shows in front.
  run?: number;
};
export const initial = {
  theme: matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light",
  split: false,
  wrap: true,
  words: true,
  compact: false,
  stars: [] as string[],
  // The permission mode kept for each provider, by provider id: every new thread on it starts there.
  modes: {} as Record<string, string>,
  // Picker exclusions (provider or provider/model) and removed cards (removed:provider).
  hidden: [] as string[],
};
type ProjectMarks = Record<string, { pattern: string; tone: string }>;
export type Prefs = typeof initial & {
  projectStyles?: { marks?: ProjectMarks; legacy?: ProjectMarks; names?: Record<string, string> };
  added?: string[];
  profile?: Profile;
  lowPower?: boolean;
  keybinds?: Record<string, string>;
  // Settings > Usage > Continuity, kept by the engine: turns read them.
  auto_resume_on_reset?: boolean;
  auto_failover?: boolean;
  failover_order?: string[];
};
export type SetPref = (patch: Partial<Prefs>) => void;
declare global {
  interface Window {
    nova: {
      clipboardImage: () => Promise<Uint8Array<ArrayBuffer> | null>;
      // In a window onto another of the person's computers, that computer's name (desktop/computers.cjs).
      computer?: string;
      openComputer?: (key: string) => Promise<void>;
      filePath: (file: File) => string;
      saveImage: (bytes: Uint8Array) => Promise<string>;
      platform: string;
      call: <T = any>(method: string, params?: Data) => Promise<T>;
      roomLink: () => Promise<string | undefined>;
      connectLink?: () => Promise<ConnectLink | undefined>;
      // The address to save for a connect link's host, after its /health answers as Nova Connect (main.cjs).
      connectCheck?: (host: string) => Promise<string>;
      listen: (fn: (msg: Data) => void) => () => void;
      folder: (project: boolean) => Promise<string | undefined>;
      openExternal: (url: string) => Promise<void>;
      openHtml: (html: string) => Promise<void>;
      // A PDF's bytes to a private file the preview view may show; its file: URL (main.cjs).
      previewDocument: (bytes: Uint8Array, name: string) => Promise<string>;
      // A thread's file opened by the system's own app, or shown in its folder; the engine names it (file_locate).
      outputAction: (ref: OutputRef, action: OutputAction, id?: string) => Promise<OutputApp[] | { path: string } | { stored: true } | void>;
      openFile: (file: { thread?: string; project?: string; path: string }) => Promise<void>;
      showFile: (file: { thread?: string; project?: string; path: string }) => Promise<void>;
      update?: UpdateBridge;
      googleSignin: (client: string) => Promise<ConnectResult>;
      cancelGoogle: () => Promise<void>;
      preview: (spec: Data | null) => Promise<void>;
      teachControl: (view: string, id: string, mode: "start" | "stop" | "cancel") => Promise<void>;
      previewConsole?: (op?: "clear") => Promise<{ level: string; text: string; source?: string; at: number }[]>;
      // An OS notification, which the main process raises only while the window is away (notices.cjs).
      notify?: (notice: { title: string; body: string; page: string; thread: string }) => Promise<boolean>;
    };
  }
}
export const { call } = window.nova;
export const queries = new QueryStore(call);
export function useLive<T>(thread: string | undefined, select: (stream?: Stream) => T) {
  const live = useMemo(() => queries.live(thread || ""), [thread]);
  const read = () => select(live.getSnapshot());
  return useSyncExternalStore(live.subscribe, read, read);
}

export function useQuery<T = Data>(
  method: string,
  params: Data = {},
  revision = 0,
  identity?: Identity,
) {
  const query = useMemo(() => queries.query(method, params, identity),
    [method, JSON.stringify(params), identity?.workspace, identity?.session]);
  const snapshot = useSyncExternalStore(query.subscribe, query.getSnapshot, query.getSnapshot);
  const last = useRef({ query, revision });
  useEffect(() => {
    if (last.current.query === query && last.current.revision !== revision) query.refresh();
    last.current = { query, revision };
  }, [query, revision]);
  return { key: query.key, revision: snapshot ? revision : -1, data: snapshot?.data as T | undefined,
    error: snapshot?.error, position: snapshot?.position };
}
// One query per target, each its own subscription, so a slow target holds up none of the others.
export function useEach<T = Data>(method: string, targets: Data[]) {
  const handles = useMemo(() => targets.map(p => queries.query(method, p)), [method, JSON.stringify(targets)]);
  const last = useRef<({ data?: T; error?: string } | undefined)[]>([]);
  const subscribe = useCallback((fn: () => void) => {
    const offs = handles.map(h => h.subscribe(fn));
    return () => offs.forEach(off => off());
  }, [handles]);
  const read = useCallback(() => {
    const now = handles.map(h => h.getSnapshot());
    if (now.length !== last.current.length || now.some((s, i) => s !== last.current[i])) last.current = now;
    return last.current;
  }, [handles]);
  const answers = useSyncExternalStore(subscribe, read, read);
  return { answers, refresh: () => handles.forEach(h => h.refresh()) };
}
export const reason = (err: unknown) => String(err).split("Error: ").at(-1)!;
const names: Record<string, string> = {
  opencode: "OpenCode",
  lmstudio: "LM Studio",
  ollama: "Ollama",
  openai: "OpenAI",
  openrouter: "OpenRouter",
  xai: "xAI",
  deepseek: "DeepSeek",
  monitor: "Desktop",
};
export const label = (s: string) => names[s] || s.charAt(0).toUpperCase() + s.slice(1);
export const tools = ["Files", "Changes", "Review", "Terminal", "Browser", "Traces", "Pull request"];

// A thread's pull request as the PR panel reads it (`thread_pr_panel`, docs/CORE-API.md, "The PR panel").
export type Mergeability = "ready" | "conflicts" | "checks_failing" | "waiting" | "blocked" | "draft" | "merged" | "closed";
export type PrCheck = { name: string; state: "pass" | "fail" | "pending"; url: string };
export type PrStatus = {
  state: "open" | "draft" | "merged" | "closed";
  number: number;
  title: string;
  url: string;
  author?: string;
  cross_repo: boolean;
  head_repo?: string;
  head: string;
  head_sha: string;
  base: string;
  additions: number | null;
  deletions: number | null;
  /** All, failed and pending; the rest passed. */
  checks: [number, number, number];
  check_rows: PrCheck[];
  mergeable: string;
  merge_state: string;
  review: string;
  reviews: { author: string; state: string; body: string }[];
  mergeability: Mergeability;
};
export type PrComment = { id: string; author: string; body: string; url: string; state?: string; association: string };
export type MergeMethod = "merge" | "squash" | "rebase";
export type PrDetail = {
  threads: { path: string; line: number | null; outdated: boolean; comments: PrComment[] }[];
  reviews: PrComment[];
  participants: string[];
  /** The repository's method, or null when GitHub did not report one: nothing is merged on a guess. */
  method: MergeMethod | null;
  /** Every method the repository allows, as GitHub reported them. */
  methods: MergeMethod[];
  delete_branch: boolean;
  queued: boolean;
  merge_queue: boolean;
};
/** The engine's merge of the shown head (`crate::pr_merge`): the panel only draws it. */
export type PrMerge = {
  state: "idle" | "merging" | "queued" | "merged" | "refused" | "unknown";
  reason?: string;
  url: string;
  head: string;
  can_merge: boolean;
  /** The repository default; null when GitHub did not say how it merges, and then no merge is offered. */
  method: MergeMethod | null;
  /** Every method the repository allows, as GitHub reported them: the person may confirm any of them. */
  methods: MergeMethod[];
  /** Revisions are comparable only within one engine boot, request and head. */
  boot_id: string;
  rev: number;
  /** The repository deletes merged branches itself. */
  delete_branch: boolean;
  /** The base requires a merge queue: gh is never asked to delete the branch. */
  merge_queue: boolean;
};
export type PrWatch = {
  watching: boolean;
  verdict: string | null;
  fixes: number;
  head: string;
  tries: number;
  limit: number;
  log: { at: number; text: string }[];
};
export type PrPanelData = {
  status: PrStatus | { state: "none" } | { state: "unknown"; why: string };
  detail: PrDetail | { error: string } | null;
  watch: PrWatch;
  /** Absent from a read made before the engine held merges. */
  merge?: PrMerge | null;
};

export type ProjectScope = { thread?: string; project?: string };
// A project's one-click action and a run of one (`actions.*`, docs/CORE-API.md).
export type ActionKind = "setup" | "dev" | "test" | "build" | "lint" | "other";
export type ProjectAction = {
  name: string;
  command: string;
  kind: ActionKind;
  icon: string | null;
  source: string;
  trusted: boolean;
  runOnWorktreeCreate: boolean;
};
export type ActionRun = {
  id: number;
  folder: string;
  name: string;
  command: string;
  kind: ActionKind;
  state: "running" | "succeeded" | "failed" | "stopped";
  code: number | null;
  started: number;
  ended: number | null;
};
export type ActionList = {
  folder: string;
  actions: ProjectAction[];
  primary: string | null;
  error: string | null;
  runs: ActionRun[];
};
// A guest of a shared coding thread (scope.session) reads the host's workspace through the session, never this disk.
const viaSession = { files: "session.files.list", changes: "session.changes", read: "session.files.read" } as const;
export const via = (method: keyof typeof viaSession, scope: Data) => (scope.session ? viaSession[method] : method);
export type SessionTerminal = { handle?: string; data: string; cursor: number; open: boolean; reset: boolean };
export type SessionPreview = { handle: string; url: string; title: string; image: { mime: string; data: string } };
export type TerminalSession = {
  write(data: string): Promise<void>;
  resize(cols: number, rows: number): Promise<void>;
  close(): Promise<void>;
};

export async function openTerminal(
  scope: ProjectScope & { cols: number; rows: number },
  onData: (text: string) => void,
  onExit: () => void,
): Promise<TerminalSession> {
  // Listen before opening. A shell can print its first prompt before the RPC resolves.
  let id: string = crypto.randomUUID();
  let closed = false;
  const off = window.nova.listen(({ topic, payload }) => {
    if (
      topic === "offline" ||
      (topic === "terminal://exit" && payload.id === id)
    ) {
      if (closed) return;
      closed = true;
      off();
      onExit();
    } else if (topic === "terminal://data" && payload.id === id)
      onData(payload.data);
  });
  try {
    id = await rpc("terminal.open", { ...scope, id, resume: true }) ?? id;
  } catch (error) {
    off();
    throw error;
  }
  return {
    write: async (data) => {
      if (closed) throw Error("Terminal closed");
      // Keep large pastes under the input bound without cutting surrogate pairs.
      for (let i = 0; i < data.length;) {
        let end = Math.min(data.length, i + 65536);
        if (end < data.length && /[\uD800-\uDBFF]/.test(data[end - 1])) end--;
        await rpc("terminal.write", { id, data: data.slice(i, end) });
        i = end;
      }
    },
    resize: async (cols, rows) => {
      if (!closed) await rpc("terminal.resize", { id, cols, rows });
    },
    close: async () => {
      if (closed) return;
      await rpc("terminal.close", { id });
      closed = true;
      off();
    },
  };
}

export type QuotaWindow = {
  id: string;
  kind: "session" | "weekly" | "monthly" | "other";
  label: string;
  used_pct: number;
  resets_at: number | null;
  window_mins: number | null;
  observed_at: number;
};
type Plan = {
  provider: string;
  account_id: string;
  account_label: string;
  plan: string | null;
  state:
    | { state: "fresh" }
    | { state: "as_of"; observed_at: number }
    | { state: "unknown"; why: unknown };
};
export type PlanMeter = Plan & {
  session: QuotaWindow | null;
  weekly: QuotaWindow | null;
};
export type CostRollup = {
  since: number;
  tokens: number;
  usd: number | null;
  unpriced_rows: number;
  unpriced_tokens: number;
  unpriced_models: string[];
  providers: Data[];
};
export type AccountUsage = {
  provider: string;
  account_id: string;
  account_label: string;
} & Record<"d1" | "d7" | "d30" | "d90", Pick<CostRollup, "tokens" | "usd" | "unpriced_tokens">>;
export type UsageSnapshot = {
  summary: {
    daily: number[];
    daily_models: Record<string, number>[];
    accounts: AccountUsage[];
    d7: CostRollup;
    d30: CostRollup;
    d90: CostRollup;
  };
  limits: (Plan & { windows: QuotaWindow[] })[];
  meters: PlanMeter[];
};
export type Account = {
  id: string;
  provider: string;
  label: string;
  plan: string | null;
};
export type ProviderStatus = {
  provider: string;
  name: string;
  checkedAt: number;
} & Data;
export type PairCode = {
  code: string;
  link: string;
  expires_at: number;
  qr: boolean[][];
};
/** One turn of a coding thread, as the `runs` station reads it (docs/CORE-API.md "Command Center stations"). */
/** Phone access on this computer: the switch, the paired devices, and the code on screen while one is open. */
export type PhoneStatus = {
  untold?: string[];
  on: boolean;
  listening: boolean;
  error: string | null;
  pending?: { key: string; role: "phone" | "computer"; digits: string; name: string; until_ms: number }[];
  devices: { by?: string; chain?: string[]; unsaved?: boolean; key: string; name: string; role: "phone" | "computer"; added_ms: number; seen_ms: number; online: boolean }[];
  code: { link: string; until_ms: number; role: "phone" | "computer" } | null;
};
/** The person's other computers, as this one can open them. `version` is this computer's own. */
export type KnownComputers = {
  joining?: { key: string; digits: string; name: string; confirmed: boolean } | null;
  error?: string | null;
  computers: { key: string; name: string; added_ms: number; online: boolean | null; version: string | null }[];
  version: string;
};
export type Run = { thread_id: string; started_at_ms: number; ended_at_ms: number | null; result: string; asks: number[] };

export type Machine = {
  key: string;
  name: string;
  this: boolean;
  form: string | null;
  form_label: string;
  providers: { id: string; name: string }[];
  online: boolean;
  transport: string;
  running: Data[];
  queued: number;
};
export type MemoryNote = {
  id: number;
  scope: string;
  key: string;
  body: string;
  source_agent: string;
  updated_at: number;
  pinned: boolean;
  project?: string;
};
/** A note tied to a file: stale once the file no longer matches what the note was written against. */
export type AnchoredNote = { id: number; text: string; path: string; stale: boolean };
/** A thread whose context has passed the idle compaction mark, or whose compacted history is ready. */
export type CompactRow = {
  thread_id: string;
  title: string;
  ready: boolean;
  context_percent: number;
  threshold_percent: number;
};
export type MemorySnapshot = {
  notes: MemoryNote[];
  docs: Data[];
  by_scope: [string, number][];
  anchors: AnchoredNote[];
  compact: CompactRow[];
};
export type AnchorCount = { checked: number; stale: number };
export type JobState =
  | "queued"
  | "dispatched"
  | "running"
  | "verifying"
  | "completed"
  | "blocked"
  | "cancelled"
  | "failed";
export type JobCheck = { exit: number } | "timed_out" | "output_limit" | "interrupted" | "start_failed";
export type RemoteJob = {
  id: string;
  peer: string;
  peer_name: string | null;
  sent: boolean;
  state: JobState;
  check: JobCheck | null;
  revision: string;
};
export type JobReview = {
  what_changed: string;
  what_passed: string;
  needs_decision: boolean;
  next_action: string;
};
export type CapabilityCard = {
  device_id: string;
  os: string;
  installed_clis: string[];
  shared_repos: string[];
  online_state: string;
  transport_rung: "lan" | "direct" | "relay" | "mailbox";
};
export type AuditRow = {
  thread_id: number;
  thread: string;
  agent: string;
  label: string;
  decision: string | null;
  at: number;
};
export type Skill = {
  scope: string;
  dir: string;
  name: string;
  description: string;
  enabled: boolean;
};
export type ControlItem = {
  id: string;
  name: string;
  kind: string;
  agent: string;
  detail: string;
  enabled: boolean;
  data: unknown;
};
export type Artifact = {
  id: number;
  thread_id: number;
  key: string;
  title: string;
  version: number;
  kind: string;
  language: string;
  path?: string;
};
/** What a connector's server last answered (`connectors_list` `states`). */
export type ServerState = { answer: "ok" | "needs_sign_in" | "broken" | "not_asked"; error?: string };
/** How a connector's server starts (`connector_launch`, Show command): read from the credential store when asked. */
export type Spec = { command?: string; args?: string[]; url?: string };
export type Connector = {
  instance?: string;
  /** The command's file name, or the address's scheme and host: all the list keeps of how it starts. */
  program?: string;
  host?: string;
  /** Which save of how it starts the row names (the wrapper's `--rev`). */
  launch_rev?: string;
  /** Why it cannot start: the credential store did not give how it starts. */
  keychain?: string;
  id: string;
  name: string;
  providers: Record<string, boolean>;
  teammates: Record<string, boolean>;
  /** On for every agent; an agent's own entry in `providers` still wins. */
  all_agents?: boolean;
};
export type Plugin = Connector & { description?: string; plugin: { id: string; version?: string; kind?: string } };
/** One tool as its MCP server lists it (`mcp_inspect_tools`). */
export type McpTool = { name: string; description: string; inputSchema: Data };
/** One run of a tool by hand (`mcp_test_tool`): the whole result as JSON text, or why it failed. */
export type McpToolRun = { ok: boolean; output: string; truncated: boolean; error?: string | null; ms: number };
export type Routine = {
  enabled: boolean;
  prompt: string;
  project?: string;
  every_minutes?: number;
  on?: string;
  /** `tz`: the IANA zone the time is in; absent follows this computer's. */
  at?: { time: string; weekdays?: number[]; tz?: string };
  name?: string;
  /** What a run may do with nobody watching: only look (default), or use the Pilot's own access. */
  access?: "read" | "work";
  /** A slot missed while the computer slept: one late run (absent), or skipped. */
  missed?: "run" | "skip";
  /** A one-time note on a change the store made on its own; the routine's next save clears it. */
  notice?: string;
};
/** One run of a routine (`routine_runs`). */
export type RoutineRun = {
  id: number;
  teammate: string;
  trigger: string;
  status: "running" | "done" | "failed" | "skipped" | "missed" | string;
  thread_id: number | null;
  note: string;
  started_at: number;
  ended_at: number | null;
};
/** A routine's question waiting for the person (`routine_approval_page` item). */
export type RoutineAsk = {
  id: number;
  thread_id: number | null;
  label: string;
  deadline: number;
  live: boolean;
  can_allow: boolean;
  answer_in_thread: boolean;
  allow_unavailable_reason?: string | null;
};
/** One routine as the Routines list shows it (`routines_overview`). */
export type RoutineRow = {
  id: string;
  pilot: string;
  agent: string;
  title: string;
  routine: Routine;
  tz: string;
  next_at: number | null;
  waiting_for: "answer" | "run" | "activity" | null;
  runs: RoutineRun[];
  needs_you: RoutineAsk | null;
  /** What a run may really do: true when the routine only looks or its Pilot is Read only. */
  looks: boolean;
  /** Its Pilot is Read only, so the routine cannot make changes. */
  pilot_reads_only: boolean;
  pilot_local: boolean | null;
};
export type RoutineTemplate = { id: string; name: string; blurb: string; routine: Routine };
export type TurnChanges = {
  id: number;
  files: (Change & { source: "worktree" | "step" })[];
};
type Answer = { thread: string; id: string } & (
  | { decision: "deny" | "allow" | "always" }
  | { decision: "reply"; answers: Data }
  | { decision: "decline"; reason: string }
);
type ModelPick = { provider: string; model: string; effort: string };
export type Defaults = {
  default: (Omit<ModelPick, "effort"> & { effort: string | null }) | null;
  efforts: Record<string, string>;
  /** The speed picked per `provider/model`, only one the model advertises now. */
  speeds?: Record<string, string>;
};
/** The speed picked for `m` on this computer, while its CLI still advertises it; "" is the CLI's own default. */
export function keptSpeed(defaults: Defaults | undefined, p: Provider, m: Model): string {
  const id = defaults?.speeds?.[p.id + "/" + m.id] || "";
  return m.speeds?.some((s) => s.id === id) ? id : "";
}
type SearchResult = {
  threads: Thread[];
  pilots: Pilot[];
  commands: string[];
  files: string[];
  meters: PlanMeter[];
  defaults: Defaults;
  hits: { items: Data[]; total: number; indexing: boolean } | null;
};
type Pin = { thread_id: number; account_id: string; pinned_at: number };
export type ChatMember = {
  id: string;
  kind: "person" | "agent";
  name: string;
  agent: string | null;
  origin:
    { how: "added_by"; by: string } | { how: "local_of"; owner: string } | null;
  account?: string;
  role?: string;
  grant?: { scope: "owner" | "chat" } | { scope: "team"; team: string };
  pilot?: { id: string; role?: string; color?: string };
};
export type ChatInvite = {
  chat_id: string;
  title: string;
  member_id: string;
  name: string;
  invited_by: string;
  state: "pending" | "accepted" | "declined" | "cancelled";
  created_at: number;
  sent_at: number;
  sends: number;
  decided_at: number | null;
};
export type PullRequest = {
  repo: string;
  number: number;
  title: string;
  url: string;
  author: string;
  state: "open" | "draft";
  head: string;
  base: string;
  additions: number | null;
  deletions: number | null;
  checks_total: number;
  checks_failed: number;
  checks_pending: number;
  failing: string[];
  review: string;
  mergeable: string;
  updated_at: string;
  thread_id: string | null;
};
type NoArgs = Record<string, never>;
// The code Nova's GitHub sign-in asks the person to enter on GitHub, and where.
export type GitHubCode = { user_code: string; verification_uri: string; expires_at_ms: number };
export type ConnectMachine = {
  key: string;
  name: string;
  this: boolean;
  /** 96-bit code, six groups of four. Absent on another computer's pending row: it is read off that computer. */
  fingerprint?: string;
  /** Another computer's pending row: true when this computer already links it (by GitHub account or pairing code),
   *  so one Allow admits it (`connect.allow`). */
  linked?: boolean;
  state: "Active" | "Pending" | "Revoked";
  online: boolean;
  /** The one state the row shows, derived in the bridge (docs/CORE-API.md); absent on a row from before Connect. */
  status?: "this" | "online" | "connecting" | "allow" | "waiting" | "offline" | "update" | "removed";
  /** Why it is in that state and what to do, one plain sentence. */
  reason?: string;
  /** When the device link last heard from it (ms), when known. */
  seen_at?: number | null;
  transport: "Direct P2P" | "Relay" | null;
  rtt_ms: number | null;
  os: string | null;
  providers: string[];
  /** The Nova release it runs, when known: this computer's, and an online one's as it answered. */
  version?: string | null;
};
/** What Test connection found for one computer (`connect.ping`): an unreachable computer is a report, never an error. */
export type ConnectPing = {
  reachable: boolean;
  /** The path a message takes now; `mailbox` when there is no live link; null until admission is confirmed. */
  transport: CapabilityCard["transport_rung"] | null;
  rtt_ms: number | null;
  os: string | null;
  version: string | null;
  /** The agent CLIs that computer runs, as it answered. */
  providers: string[];
  /** Why it cannot take work now, and what the person can do about it; null when it can. */
  problem: string | null;
  hint: string | null;
};
export type ConnectStatus = {
  signed_in: boolean;
  bound: boolean;
  person: { id: string; email: string; created_at: number } | null;
  machine: ConnectMachine | null;
  pending: ConnectMachine[];
  online_count: number;
};
/** Add a device on a computer already in the account (`connect.invite_start`, `connect://invite`): one single-use link,
 *  open ten minutes. `key` and `name` are the waiting computer whose proof held, once one has. */
export type ConnectInvite = {
  state: "waiting" | "pending_allow" | "done" | "expired" | "cancelled";
  host: string;
  key: string | null;
  name: string | null;
  expires_at_ms: number;
};
/** What the host's update check found: every release since this one, newest first (desktop/updater.cjs). */
export type UpdateOffer = {
  current: string;
  latest: string;
  url: string;
  releases: { version: string; notes: string[] }[];
};
export type UpdateResume = { thread?: string; page?: string };
export type UpdateBridge = {
  (op: "version"): Promise<string>;
  (op: "check" | "refresh"): Promise<UpdateOffer | null>;
  (op: "install", resume: UpdateResume): Promise<{ version: string }>;
  (op: "resume"): Promise<UpdateResume | null>;
};
// sequence://connect/<host>: a Nova Connect Worker's page offering itself (room_links.cjs).
export type ConnectLink = { host: string; fragment?: string };
export type ConnectStart =
  | { provider: "github" | "google" }
  | { provider: "email"; email: string };
export type ConnectChallenge =
  | { provider: "github"; attempt: string; verification_uri: string; user_code: string; interval: number; expires_in: number }
  | { provider: "email" }
  | { provider: "google"; client_id: string };
export type ConnectPoll = { attempt: string; phase: "prepare" | "commit" } | { code: string } | { credential: string };
/** Only a successful legacy health check returns null. A failed check rejects. */
export type SignInMethod = ConnectStart["provider"];
export type ConnectAuth = { auth: SignInMethod[] | "unset" | null };
export type ConnectResult =
  | { pending: true; interval: number; ready?: true }
  | { pending: false; status: ConnectStatus };

type Fields = Record<string, string>;
type Snapshot = { argv: string[]; files?: Fields; env?: Fields; config?: Fields };
type Regression = { spec: Snapshot; expected_code: number };
type Capture = { code: number | null; stdout: string; stderr: string; elapsed_ms: number };
type LineChange = { first: number; working_lines: number; broken_lines: number };
type Delta = "Command" | { Env: string } | { Config: string } | { File: string };
type Verdict = "ConfirmedCause" | "ObservedDifference" | "Inconclusive";
type ResearchBrief = {
  working: Capture; broken: Capture; stdout_change: LineChange | null; stderr_change: LineChange | null;
  findings: [Delta, Verdict][]; verdict: Verdict; cause: Delta[];
  repair: Snapshot | null; probe: Regression; runs: number;
};
type Witness = { given: unknown; left: unknown; right: unknown };
type Probe = { given: unknown; when: string; expect: unknown; preserve: string[]; within_ms: number };

export type PreviewLink = { shared: boolean; url: string | null; viewport: string; opened: boolean };

type RoomLink = { id: string; link: string; code: string; expires_at: number };
type RoomTarget = { title: string; chat_id: string };
export interface DesktopRpc {
  "session.share": [{ thread: string; consent: boolean }, RoomLink];
  "session.snapshot": [{ thread: string }, Data];
  "session.presence": [{ thread: string; state: string }, Data];
  "session.send": [{ thread: string; text: string; client_id: string }, boolean];
  "session.cancel": [{ thread: string; id: string }, boolean];
  "session.stop": [{ thread: string; run_id: string }, boolean];
  "session.answer": [{ thread: string; run_id: string; approval_id: string; decision: "allow" | "deny" }, boolean];
  "session.member.set_access": [{ thread: string; member: string; access: string }, boolean];
  "session.member.remove": [{ thread: string; member: string }, boolean];
  "session.workspace.set": [{ thread: string; preview?: boolean; terminal?: boolean }, { preview: boolean; terminal: boolean }];
  "session.files.list": [{ thread: string }, string[]];
  "session.files.read": [{ thread: string; name: string }, { before: string; after: string; read_only: true }];
  "session.changes": [{ thread: string }, Change[]];
  "session.terminal.open": [{ thread: string }, SessionTerminal];
  "session.terminal.read": [{ thread: string; handle: string; cursor: number }, SessionTerminal];
  "session.terminal.close": [{ thread: string; handle: string }, boolean];
  "session.preview.open": [{ thread: string }, SessionPreview];
  "session.preview.read": [{ thread: string; handle: string }, SessionPreview];
  "session.preview.close": [{ thread: string; handle: string }, boolean];
  "session.unshare": [{ thread: string }, boolean];
  "room.state": [{}, {
    notice: string | null;
    rooms: { thread: string; chat_id: string; role: string; link: string }[];
    pending: { request: string; name: string; fingerprint: string; target: RoomTarget }[];
    invites: { id: string; target: RoomTarget }[];
  }];
  "room.invite.create": [{ thread: string; consent: boolean }, RoomLink];
  "room.invite.preview": [{ code: string; consent: boolean }, { maker: { name: string; fingerprint: string }; target: RoomTarget }];
  "room.invite.redeem": [{ code: string }, { reply: string }];
  "room.invite.revoke": [{ id: string }, boolean];
  "room.join.answer": [{ request: string; yes: boolean }, { ok: boolean }];
  parallax_investigate: [{ working: Snapshot; broken: Snapshot; budget: number }, ResearchBrief];
  parallax_investigate_git: [
    { repo: string; working_rev: string; broken_rev: string; check_argv: string[]; budget: number },
    ResearchBrief,
  ];
  parallax_replay: [Regression, boolean];
  witness_distinguish: [{ cases: [number, unknown, unknown, unknown][] }, Witness | null];
  witness_choose: [
    { witness: Witness; choice: "left" | "right"; when: string; preserve: string[]; within_ms: number },
    Probe,
  ];
  witness_verify: [{ probe: Probe; out: unknown; before: Fields; after: Fields; elapsed_ms: number }, boolean];
  "connect.status": [NoArgs, ConnectStatus];
  "connect.auth": [NoArgs, ConnectAuth];
  "connect.signin_start": [ConnectStart, ConnectChallenge];
  "connect.signin_cancel": [{ attempt: string }, null];
  "connect.signin_poll": [ConnectPoll, ConnectResult];
  "connect.machines": [NoArgs, ConnectMachine[]];
  "connect.admit": [{ key: string; code: string }, ConnectStatus];
  "connect.allow": [{ key: string }, ConnectStatus];
  "connect.revoke": [{ key: string }, ConnectStatus];
  "connect.port_forward": [{ key: string; port: number; thread?: string; preview_uid?: string }, { url: string }];
  "connect.handoff": [{ key: string; thread: string }, { thread: string }];
  "connect.update": [{ key: string; version: string }, { queued: boolean }];
  "connect.ping": [{ key: string }, ConnectPing];
  "connect.invite_start": [NoArgs, ConnectInvite & { link: string }];
  "connect.invite_cancel": [NoArgs, null];
  "connect.invite_allow": [{ key: string }, ConnectStatus];
  "connect.invite_join": [{ link: string }, { state: "sent"; host: string }];
  agent_commands: [ProjectScope & { provider: string }, { name: string; description: string; hint?: string }[]];
  archived_threads: [NoArgs, { id: string; title: string }[]];
  restore_thread: [{ thread: string }, boolean];
  always_allow: [{ thread: string; id: string }, boolean];
  uninstall_plugin: [{ id: string }, DesktopRpc["uninstall"][1]];
  clone_repo: [{ source: string; parent: string }, { path: string; note: string | null }];
  new_local_project: [{ name: string; parent: string }, { path: string; note: string | null }];
  skill_text: [Pick<Skill, "dir" | "scope"> & { project?: string }, string];
  skill_save: [
    (DesktopRpc["skill_text"][0] & { previous: string; text: string })
      | { dir: string; scope: "user"; text: string; create: true },
    null,
  ];
  action: [
    {
      thread: string;
      action:
        | "Pin"
        | "Unpin"
        | "Settle"
        | "Unsettle"
        | "Archive"
        | { Rename: string };
    },
    null,
  ];
  activity: [
    NoArgs,
    {
      status: Data[];
      threads: Data[];
      usage: Record<string, Data>;
      outputs: Record<string, Data[]>;
    },
  ];
  channel: [{ name: string; pilot?: string; project?: string }, string];
  detail: [
    { thread: string },
    {
      live_status?: string | null;
      preview_uid?: string | null;
      imported?: Imported | null;
      checkpoint?: { prompt: number; agent: string; model: string; effort?: string };
      detail: Data & Delegation & { subagents: Subagent[]; limit: LimitHold | null };
      messages: Data[];
      members: ChatMember[];
      artifacts: Artifact[];
      pilot: string | null;
      /** Null for a thread this computer runs; else whether the computer that runs it is linked now. Such a thread's
       * `artifacts` are that computer's, with `turn_id` the prompt's id here. */
      host?: { thread: string; online: boolean } | null;
    },
  ];
  device_question_answer: [
    { chat_id: string; run: string; id: string; allow: boolean },
    null,
  ];
  device_questions: [NoArgs, Data[]];
  devices_list: [
    NoArgs,
    { devices: Data[]; waiting: Data[]; confirm: Data[]; ended: string[] },
  ];
  dm: [{ id: string; project?: string }, Data];
  message: [
    { thread: string; pilot: string; text: string; project?: string },
    null,
  ];
  post: [{ thread: string; text: string; project?: string }, unknown];
  processes: [{ thread: string }, Data[]];
  project: [{ name: string; path: string }, Home["projects"]];
  project_checkouts: [NoArgs, { projects: { name: string; path: string; remote: string | null }[] }];
  provider_code_login: [{ provider: string }, null];
  provider_code_cancel: [{ provider: string }, null];
  provider_code_submit: [{ provider: string; code: string }, null];
  send: [
    ModelPick & {
      thread_id?: string;
      project?: string;
      project_remote?: string;
      machine?: string;
      worktree?: boolean;
      permission_mode?: string;
      mentions?: ThreadMention[];
      text: string;
    },
    string,
  ];
  thread_hotswap: [{ thread_id: number; prompt: number; provider: string; model: string; effort: string }, null];
  stop: [{ thread: string }, null];
  stopChild: [{ thread: string; id: string }, null];
  "terminal.open": [
    ProjectScope & { id: string; rows: number; cols: number; resume?: boolean },
    string | null,
  ];
  "terminal.write": [{ id: string; data: string }, null];
  "terminal.resize": [{ id: string; rows: number; cols: number }, null];
  "terminal.close": [{ id: string }, null];
  "preview.detect": [
    ProjectScope,
    {
      dev: { manager: string; script: string | null; framework: string | null; url: string | null } | null;
      server: { script: string; url: string | null } | null;
      link: PreviewLink;
    },
  ];
  "preview.run": [ProjectScope, { script: string | null; url: string | null }];
  "preview.stop": [NoArgs, null];
  "preview.state": [{ gen: number; url: string | null; viewport?: string; opened?: boolean; thread?: string | null }, null];
  "preview.share": [{ on: boolean }, PreviewLink];
  "preview.inspect": [{ what: "state" | "console" | "screenshot" | "dom" }, Data];
  "preview.answer": [{ id: number; gen: number; result?: Data; error?: string }, null];
  "actions.list": [ProjectScope, ActionList];
  "actions.run": [ProjectScope & { name: string; approve?: boolean; command?: string }, ActionRun | { approve: ProjectAction }];
  "actions.stop": [{ run: number }, boolean];
  "actions.output": [{ run: number }, { run: ActionRun; at: number; end: number; data: string }];
  thread: [{ thread: string }, { row: Data | null }];
  workspace: [{ id?: string; name: string }, Data];
  "history.list": [{ seen?: string[] }, { items: HistoryItem[]; more: boolean; oversized: number }];
  "history.batches": [NoArgs, { batch: string; count: number; at: number }[]];
  "history.undo": [{ batch: string }, { removed: number; threads: string[] }];
  "history.import": [
    { items: HistoryItem[] },
    { added: number; skipped: number; failed: number; thread: string | null; batch: string | null },
  ];
  home: [NoArgs, Home];
  models: [
    NoArgs,
    {
      providers: Provider[];
      configured: string[];
      defaults: Defaults;
      accounts: { provider: string; accounts: Data[] }[];
    },
  ];
  default: [ModelPick, Defaults];
  account: [{ provider: string; label: string; model: string }, string];
  "settings.save": [{ patch: Partial<Prefs> }, Partial<Prefs>];
  settings: [NoArgs, Partial<Prefs>];
  access: [
    { thread?: string; model: string; provider?: string },
    {
      provider: string;
      selected: string;
      default: string;
      modes: { id: string; label: string; detail: string; kind: string }[];
    },
  ];
  mode: [{ thread: string; model: string; mode: string; provider?: string }, null];
  answer: [Answer, boolean];
  usage: [NoArgs, UsageSnapshot];
  machines: [NoArgs, { machines: Machine[]; online: number }];
  runs: [NoArgs, { runs: Run[] }];
  devices_link: [{ code: string; submit?: boolean }, Data];
  accounts_add: [
    { provider: string; label: string } & (
      | { kind: "cli" }
      | { kind: "api_key"; key: string }
      | { kind: "proxy"; url: string; key?: string }
    ),
    Account,
  ];
  accounts_connect: [{ provider: string; request: string }, null];
  accounts_connect_own: [{ provider: string; request: string }, null];
  accounts_unfinished: [{}, { id: string; provider: string; name: string }[]];
  accounts_recover: [{ account_id: string }, null];
  accounts_confirm_login: [{ account_id: string; request: string }, null];
  accounts_sign_in_again: [{ account_id: string; request: string }, null];
  accounts_read_plans: [NoArgs, number];
  accounts_pin: [{ thread: string; account_id: string }, Pin];
  accounts_pinned: [{ thread: string }, Pin | null];
  branch: [ProjectScope, string | null];
  branches: [ProjectScope, string[]];
  files: [ProjectScope, string[]];
  changes: [ProjectScope, Change[]];
  /** One changed file's hunks with three lines of context; `cut` when the end is missing. */
  patch: [ProjectScope & { name: string }, { add: number | null; del: number | null; text: string; cut: boolean }];
  // `before` is null for a thread another computer runs: its file comes from there, its git is not asked.
  read: [ProjectScope & { name: string }, { before: string | null; after: string }];
  owner_folder: [{ thread: string; machine_key: string }, string | null];
  machine_models: [{ thread?: string; machine_key: string }, DesktopRpc["owner_models"][1]];
  watch_threads: [{ threads: string[] }, boolean];
  owner_models: [{ thread: string; machine_key: string }, {
    providers: Pick<Provider, "id" | "name" | "source" | "models">[];
    current: { agent: string; model?: string; effort?: string } | null;
    effort_labels: Record<string, string>;
  } | null];
  owner_dev_actions: [{ thread: string; machine_key: string; folder: string }, number | null];
  thread_file: [{ thread: string; path: string }, { mime: string; data: string }];
  output_handler_roots: [NoArgs, string[]];
  output_file: [OutputRef, DesktopRpc["file_locate"][1] & { root: string; stored?: boolean }];
  file_locate: [ProjectScope & { path: string }, { path: string; size: number; opens: boolean; modified: number | null; probe: string | null }];
  pasted_picture: [{ thread: string; path: string }, { mime: string; data: string }];
  turnChanges: [{ thread: string }, TurnChanges[]];
  search: [ProjectScope & { query: string; commands?: string[] }, SearchResult];
  memory: [NoArgs, MemorySnapshot];
  memory_recheck: [{ project?: string }, AnchorCount & { projects: (AnchorCount & { project: string })[] }];
  idle_compact_status: [{ thread: string }, Omit<CompactRow, "thread_id" | "title">];
  remote_jobs: [NoArgs, { available: boolean; jobs: RemoteJob[] }];
  machine_capabilities: [{ device: string }, CapabilityCard];
  job_review: [{ id: string }, JobReview];
  code_review: [{ thread: string }, CodeReview];
  "code_review.start": [{ thread: string; provider?: string; model?: string; effort?: string }, CodeReview];
  "code_review.cancel": [{ thread: string }, CodeReview];
  "code_review.fix": [{ thread: string; ids: string[] }, CodeReview];
  "code_review.dismiss": [{ thread: string; ids: string[] }, CodeReview];
  job_events: [{ id: string; after?: number }, JobState[]];
  audit: [{ limit?: number }, AuditRow[]];
  skills: [{ project?: string }, Skill[]];
  artifacts: [{ thread?: string; before?: number }, Artifact[]];
  artifact: [{ id: number; thread?: string }, string | null];
  plugins: [NoArgs, Plugin[]];
  review: [{ path: string } | { catalog: string }, Data];
  install: [({ path: string } | { catalog: string }) & { secrets?: Data[] }, Connector];
  plugin_catalog: [NoArgs, { id: string; name: string; url: string; note: string }[]];
  uninstall: [
    { id: string },
    { removed: boolean; unremoved_secrets: string[] },
  ];
  pilot: [
    {
      draft: { name: string; agent: string } & Data;
      id?: string;
      space?: string;
      project?: string | null;
    },
    Pilot,
  ];
  "pilot.export": [ProjectScope & { id: string }, Data];
  "pilot.missing": [{ id: string }, Data[]];
  routine: [{ id: string; routine: Routine | null }, Pilot];
  "routine.toggle": [{ id: string; enabled: boolean }, Pilot];
  routines: [
    { space?: string },
    {
      pilots: Pilot[];
      state: Data;
      approvals: Data[];
      runs: Data[];
      rows: RoutineRow[];
      templates: RoutineTemplate[];
    },
  ];
  prs: [
    NoArgs,
    {
      folders: number;
      notes: { folder: string; error: string }[];
      prs: PullRequest[];
    },
  ];
  tools: [NoArgs, { catalog: Data[]; installed: Connector[]; states: Record<string, ServerState> }];
  connect: [{ id: string; token?: string }, Connector];
  mcp: [
    {
      name: string;
      kind: string;
      command?: string;
      args?: string[];
      url?: string;
      secrets?: Data[];
    },
    Connector,
  ];
  switch: [{ id: string; provider: string; enabled: boolean }, Connector];
  remove: [{ id: string }, boolean];
  connector_sign_in: [{ id: string }, null];
  connector_set_scope: [
    { id: string; scope: "read" | "draft" | "write" | "send"; on: boolean },
    Connector,
  ];
  account_status: [NoArgs, Data];
  auto_route: [
    { prompt: string; role?: string; available: string[] },
    Data | null,
  ];
  cli_versions: [NoArgs, Data[]];
  gate_hook_helper: [NoArgs, boolean];
  limits_probe_wait: [NoArgs, [string, string][] | null];
  control_put: [
    {
      item: Partial<ControlItem> & { name: string; kind: string };
      project?: string;
    },
    ControlItem,
  ];
  control_delete: [{ id: string; project?: string }, boolean];
  env_call: [{ key: string; command: string; args: Data }, unknown];
  browser_use: [{ choice: string }, string];
  update_download: [{ release: Data }, string];
  update_unpack: [{ path: string; version: string }, string];
  handoff_send: [{ thread_id: number; text: string }, Data];
  ticket_follow_up: [{ id: number; text: string; project?: string }, number];
  pilot_set: [{ id: string; pilot: Data }, Pilot];
  pilot_pause: [{ id: string; paused: boolean }, Data];
  send_held: [{ thread_id: number; text: string }, string | null];
  queue_list: [{ thread_id: number }, Data[]];
  queue_add: [{ thread_id: number; text: string }, Data];
  queue_edit: [{ id: number; text: string }, Data];
  queue_remove: [{ id: number }, boolean];
  queue_send_unattended: [
    {
      thread_id: number;
      agent: string;
      mode: string;
      model?: string;
      effort?: string;
      project?: string;
      teammate?: string;
    },
    number,
  ];
  thread_stage: [{ thread: number }, Data[]];
  save_thread_stage: [{ thread: number; rows: Data[] }, null];
  account_admit: [{ key: string; code: string }, Data];
  account_revoke: [{ key: string }, Data];
  account_set_url: [{ url: string }, null];
  account_signin_finish: [{ email: string; code: string }, Data];
  account_signin_start: [{ email: string }, null];
  account_signout: [NoArgs, null];
  account_url: [NoArgs, unknown];
  accounts_adopt_login: [{ provider: string }, Data];
  accounts_login: [{ account_id: string }, null];
  accounts_remove: [
    { account_id: string },
    { removed: boolean; unpinned: number[] },
  ];
  accounts_refresh: [{ account_id: string }, Account];
  accounts_rename: [{ account_id: string; name: string }, Account];
  accounts_set_default: [
    { account_id: string },
    { account_id: string; provider: string; scope: string },
  ];
  accounts_submit_code: [{ provider: string; code: string }, null];
  agent_add_local: [
    { name: string; command: string; args: Array<string> },
    string,
  ];
  agent_add_registry: [{ id: string }, Data];
  agent_custom_command: [{ kind: string; command: string }, Data];
  agent_failover_get: [{ kind: string }, Array<string>];
  agent_failover_set: [{ kind: string; chain: Array<string> }, Array<string>];
  agent_registry: [NoArgs, Array<Data>];
  agent_settings_get: [NoArgs, Data];
  agent_settings_set: [{ settings: Data }, Data];
  ask_trend: [{ thread: number }, unknown | null];
  asks: [NoArgs, Array<Data>];
  audit_log: [{ limit?: number | null }, Array<AuditRow>];
  automation_repos: [NoArgs, Array<string>];
  automation_run_now: [{ id: string; project?: string | null }, Data];
  automation_scheduler_status: [NoArgs, unknown];
  board_ask: [{ question: string; snapshot: string }, string];
  browser_choice_get: [NoArgs, string];
  browser_choice_set: [{ choice: string }, string];
  browser_status: [NoArgs, unknown];
  browser_stop: [{ thread_id: number }, null];
  chat_add_member: [{ chat_id: string; member: Data }, null];
  chat_members: [{ chat_id: string }, ChatMember[]];
  chat_invites: [{ chat_id?: string | null }, ChatInvite[]];
  chat_add_teammate: [
    { chat_id: string; teammate_id: string },
    ChatMember | null,
  ];
  chat_create: [{ id: string; title: string }, null];
  chat_invite_answer: [
    { chat_id: string; member_id: string; accept: boolean },
    Data | null,
  ];
  chat_invite_cancel: [{ chat_id: string; member_id: string }, boolean];
  chat_invite_person: [
    { chat_id: string; member: Data; by?: string | null } | { chat_id: string; consent: boolean },
    Data,
  ];
  chat_invite_resend: [{ chat_id: string; member_id: string }, Data | null];
  chat_rename: [{ chat_id: string; title: string }, boolean];
  chat_set_role: [
    { chat_id: string; member_id: string; role?: string | null },
    boolean,
  ];
  chat_set_topic: [{ chat_id: string; topic: string }, boolean];
  cli_auto_update: [{ name: string; on: boolean }, null];
  cli_update: [{ name: string }, string | null];
  cli_updates: [NoArgs, CliUpdate[]];
  compact_chat: [{ thread_id: number }, number];
  computer_frame: [{ who: string }, Data];
  computer_pause: [{ paused: boolean }, unknown];
  computer_state: [NoArgs, unknown];
  connector_sign_in_cancel: [{ id: string }, boolean];
  connector_test: [{ id: string }, Data];
  connector_try: [
    {
      draft: { name: string; kind: "stdio" | "http"; command: string; args: string[]; url: string };
      secrets: Array<{ key: string; place: "env" | "header"; value: string }>;
    },
    { tools: string[]; error?: string | null; sign_in: boolean },
  ];
  connector_launch: [{ id: string }, Spec];
  mcp_inspect_tools: [{ id: string }, { id: string; name: string; tools: McpTool[] }];
  mcp_test_tool: [{ id: string; tool: string; arguments?: Data }, McpToolRun];
  connectors_import: [
    {
      source: string;
      names: Array<string>;
      digests: Record<string, string>;
      values?: Record<string, Record<string, string>>;
      agents: Array<string>;
    },
    Data,
  ];
  connectors_import_scan: [NoArgs, Array<Data>];
  connectors_import_show: [{ source: string; name: string; digest: string }, Spec];
  connectors_strict_set: [{ on: boolean }, boolean];
  control_list: [{ kind: string; project?: string | null }, Array<ControlItem>];
  control_run_mate: [{ project: string; item_id: string; by: string }, unknown];
  control_toggle: [
    { id: string; enabled: boolean; project?: string | null },
    boolean,
  ];
  custom_presets: [NoArgs, Array<Data>];
  custom_providers: [NoArgs, Array<Data>];
  decline_pending: [
    { thread_id: number; question_id: string; text: string },
    string | null,
  ];
  default_project: [{ workspace: string }, string | null];
  device_route: [{ thread_id: number }, Data | null];
  device_run_turn: [{ device: string; thread_id: number }, unknown];
  devices_account_start: [NoArgs, boolean];
  devices_account_start_seen: [NoArgs, null];
  devices_answer: [{ request: string; yes: boolean }, null];
  devices_confirm: [{ key: string; yes: boolean }, null];
  devices_from_host: [NoArgs, boolean];
  devices_host: [NoArgs, string | null];
  devices_joined: [NoArgs, Array<Data>];
  devices_joined_seen: [{ key: string }, null];
  devices_link_again: [NoArgs, boolean];
  devices_link_over_ssh: [{ host: string }, null];
  devices_pair: [NoArgs, PairCode];
  "phone.status": [NoArgs, PhoneStatus];
  "phone.set": [{ on: boolean }, PhoneStatus];
  "phone.code": [{ role?: "phone" | "computer" }, PhoneStatus];
  "phone.code_close": [NoArgs, PhoneStatus];
  "phone.answer": [{ key: string; yes: boolean }, PhoneStatus];
  "phone.forget": [{ key: string }, PhoneStatus];
  "computers.devices": [{ check?: boolean }, { devices: { key: string | null; name: string; kind: "phone" | "computer"; state: "This computer" | "Connecting" | "Offline" | "Online" | "Needs update" | "Removed this one"; reason: string | null; seen_ms: number | null; waiting: boolean; by?: string | null }[] }];
  "computers.list": [{ check?: boolean }, KnownComputers];
  "computers.add": [{ link: string }, KnownComputers];
  "computers.confirm": [{ key: string; digits: string }, KnownComputers];
  "computers.cancel": [NoArgs, KnownComputers];
  "computers.forget": [{ key: string }, KnownComputers];
  "computers.rename": [{ key: string; name: string }, KnownComputers];
  picture_save: [{ name?: string; at: number; data: string; done: boolean }, string];
  devices_rejoin: [NoArgs, Data | null];
  devices_remove: [{ key: string }, boolean];
  devices_rename: [{ key: string; name: string }, null];
  devices_set_folder: [{ folder: string }, null];
  devices_set_host: [{ key?: string | null }, null];
  devices_ssh_hosts: [NoArgs, Array<string>];
  doc_comment: [
    {
      uid: string;
      from: number;
      to: number;
      text: string;
      reply_to?: string | null;
    },
    string,
  ];
  doc_comment_resolve: [{ uid: string; id: string; resolved: boolean }, null];
  doc_comments: [{ uid: string }, Array<Data>];
  doc_create: [{ chat: string; title: string; text: string }, string];
  doc_edit: [{ uid: string; at: number; delete: number; insert: string }, null];
  draft_get: [{ route: string }, string | null];
  drafts_list: [NoArgs, Array<string>];
  failover_default_get: [NoArgs, boolean];
  failover_default_set: [{ enabled: boolean }, boolean];
  file_image: [{ path: string; project?: string | null }, { mime: string; data: string }];
  file_preview: [{ path: string; project?: string | null }, Data];
  first_run: [NoArgs, Data];
  first_run_set_done: [{ done: boolean }, null];
  gate_hook_install: [{ confirm: boolean; project?: string | null }, Data];
  gate_hook_remove: [{ project?: string | null }, Data];
  gate_hook_status: [{ project?: string | null }, Data];
  gate_run_now: [
    { id: string; branch?: string | null; project?: string | null },
    Data,
  ];
  gates_list: [{ project?: string | null }, Array<Data>];
  github_import_note: [{ repo: Data; folder: string }, null];
  // Nova's own GitHub sign-in (device flow): start answers null when already signed in, else the code to enter.
  github_signed_in: [NoArgs, boolean];
  github_sign_in_start: [NoArgs, GitHubCode | null];
  github_sign_in_wait: [NoArgs, null];
  github_sign_in_cancel: [NoArgs, boolean];
  gmail_import_count: [{ pick: Data }, Data];
  gmail_import_labels: [NoArgs, Array<string>];
  gmail_import_run: [{ pick: Data }, Data];
  gmail_import_source: [NoArgs, Data | null];
  group_add_teammate: [
    { thread_id: number; teammate_id: string; by: string },
    Data | null,
  ];
  handoff_messages: [{ thread_id: number }, Array<Data>];
  handoff_preview: [
    {
      thread_id: number;
      agent: string;
      model?: string | null;
      effort?: string | null;
    },
    Data,
  ];
  history_sources: [NoArgs, Array<Data>];
  keep_awake: [NoArgs, boolean];
  keep_awake_set: [{ on: boolean }, null];
  leave_go: [{ thread_id: number }, null];
  leave_this: [
    {
      text: string;
      project?: string | null;
      agent?: string | null;
      plan_first?: boolean | null;
    },
    number,
  ];
  members_accept: [
    {
      code: string;
      me: string;
      name?: string | null;
      share?: Array<string> | null;
    },
    unknown,
  ];
  members_accept_relay: [
    {
      code: string;
      me: string;
      name?: string | null;
      share?: Array<string> | null;
    },
    unknown,
  ];
  members_invite: [
    { project: string; by: string; invitee: string; role?: string | null },
    Data,
  ];
  members_list: [{ project: string }, Array<Data>];
  members_remove: [{ project: string; by: string; member_id: string }, Data];
  memory_forget: [{ id: number }, boolean];
  memory_pin: [{ id: number; pinned: boolean }, boolean];
  memory_recalled: [{ thread_id: number }, Array<Data>];
  memory_restore: [{ id: number }, MemoryNote | null];
  memory_scan_secrets: [{ body: string }, Data];
  models_refresh: [{ force?: boolean | null; providers?: string[] }, { providers: Provider[] }];
  name_thread: [
    { thread_id: number; prompt: string; reply: string },
    { title: string | null; topic: string },
  ];
  oauth_cancel: [{ state: string }, null];
  oauth_finish: [{ state: string }, Account];
  oauth_start: [{ provider: string }, Data];
  peer_sas_code: [{ peer_key: string }, string];
  peer_wake_redial: [NoArgs, boolean];
  pilot_body_describe: [
    { description: string; repair?: [string, string[]] },
    string,
  ];
  pilot_defaults_get: [NoArgs, Data];
  pilot_defaults_set: [{ defaults: Data }, Data];
  pilot_grant_connector: [
    { pilot_id: string; connector_id: string; scopes: Array<string> },
    Connector,
  ];
  project_clone: [{ source: string; parent: string }, Data];
  project_create: [{ name: string; parent: string }, Data];
  project_failover_get: [{ project?: string | null }, boolean];
  project_failover_order_get: [
    { project?: string | null },
    Array<string> | null,
  ];
  project_failover_order_set: [
    { order?: Array<string> | null; project?: string | null },
    Array<string> | null,
  ];
  project_failover_set: [
    { enabled: boolean; project?: string | null },
    boolean,
  ];
  project_remove: [{ id: string }, Array<Data>];
  project_set_look: [
    { id: string; icon?: string | null; color?: string | null },
    Array<Data>,
  ];
  project_set_style: [{ id: string; plain: boolean }, Array<Data>];
  proof_for_doc: [{ thread_id: number; doc: string }, Data | null];
  proof_output: [{ thread_id: number; step: string }, Data | null];
  provider_env: [{ kind: string }, Array<Data>];
  provider_env_secure: [{ kind: string; name: string }, null];
  provider_env_set: [
    { kind: string; name: string; value?: string | null; secret: boolean },
    null,
  ];
  provider_install_cancel: [{ operation_id: string }, null];
  provider_install_remove: [{ provider: string }, null];
  provider_install_start: [{ provider: string }, string];
  provider_launch_args: [{ kind: string }, string];
  provider_launch_args_set: [{ kind: string; text: string }, Array<string>];
  provider_program: [{ kind: string }, string | null];
  provider_program_set: [{ kind: string; path?: string | null }, string | null];
  provider_status: [NoArgs, Array<ProviderStatus>];
  provider_status_check_one: [{ kind: string }, ProviderStatus];
  provider_test_run_kind: [{ kind: string; model?: string | null }, null];
  queue_send: [
    { thread_id: number; text: string; verb: "steer" | "queue" | "auto" },
    Data,
  ];
  queue_send_queued: [
    { thread_id: number; id: number; verb: "steer" | "queue" | "auto" },
    null,
  ];
  recall_memory: [
    {
      query: string;
      project?: string | null;
      chat?: number | null;
      thread?: number | null;
    },
    Array<MemoryNote>,
  ];
  relay_add_contact: [{ card: unknown }, Data];
  relay_card: [NoArgs, unknown];
  relay_poll: [NoArgs, number];
  relay_set_url: [{ url?: string | null }, null];
  remote_reads_held: [NoArgs, Array<Data>];
  repo_branches: [{ folder: string }, Array<string>];
  routine_approval_answer: [{ id: number; allow: boolean }, string];
  routine_approval_page: [
    { after_id?: number | null; limit?: number | null },
    Data,
  ];
  routine_approvals: [NoArgs, Array<Data>];
  routine_run_now: [{ id: string }, null];
  routine_trigger: [{ event_name: string }, null];
  routines_seen: [NoArgs, null];
  thread_mark_seen: [{ thread_id: number; message_id?: number }, Data];
  routines_set_brake: [{ hours: number }, unknown];
  routines_set_hold: [{ hours: number }, unknown];
  routines_state: [NoArgs, unknown];
  rules_files: [{ project?: string | null }, Array<Data>];
  rules_save: [{ path: string; text: string; project?: string | null; thread?: string; append?: true }, Data];
  run_receipt: [{ thread_id: number }, Data];
  sandbox_restart: [{ id: string }, Data];
  sandbox_setup: [{ id: string; allow: boolean }, Data];
  session_prompt: [{ session_id: number; text: string; who: string }, Data];
  session_start: [
    {
      lead: number;
      agent: string;
      prompt: string;
      device?: string | null;
      mode: string;
    },
    unknown,
  ];
  set_thread_namer: [{ agent?: string | null }, null];
  sheet_create: [
    { chat: string; title: string; rows: number; cols: number },
    string,
  ];
  sheet_delete: [
    { uid: string; axis: string; at: number; count: number },
    null,
  ];
  sheet_insert: [
    { uid: string; axis: string; at: number; count: number },
    null,
  ];
  sheet_read: [{ uid: string }, Array<Array<string>>];
  sheet_set: [{ uid: string; row: number; col: number; value: string }, null];
  sidebar_layout_get: [{ workspace?: string | null; person: string }, Data];
  skill_create: [
    {
      name: string;
      description: string;
      scope: string;
      project?: string | null;
    },
    Skill,
  ];
  skill_remove: [{ scope: string; dir: string; project?: string | null }, null];
  skill_set_enabled: [
    { scope: string; dir: string; enabled: boolean; project?: string | null },
    Skill,
  ];
  skills_import: [
    { source: string; scope: string; dir: string; project?: string | null },
    Skill,
  ];
  skills_import_scan: [{ project?: string | null }, Array<Data>];
  skills_list: [{ project?: string | null }, Array<Skill>];
  slash_commands: [NoArgs, { name: string; args: string; summary: string }[]];
  slash_parse: [{ text: string }, Data | null];
  slides_comment: [
    {
      uid: string;
      page: number;
      x: number;
      y: number;
      text: string;
      reply_to?: string | null;
    },
    string,
  ];
  slides_create: [{ chat: string; title: string; path: string }, string];
  slides_read: [{ uid: string }, unknown];
  start_at_login: [NoArgs, boolean];
  start_at_login_set: [{ on: boolean }, null];
  stop_agent: [{ thread_id: number; run_id?: string | null }, null];
  subscription_connect: [{ id: string }, string];
  subscription_connectors: [NoArgs, Data];
  subscription_import_status: [{ task: string }, Data];
  team_invite: [{ role: string }, unknown];
  team_pack_install: [{ pack_id: string; person: string }, Data];
  team_packs: [NoArgs, Array<Data>];
  team_remove: [{ member_key: string }, unknown];
  team_set_role: [{ member_key: string; role: string }, unknown];
  team_start: [{ name: string }, unknown];
  teammate_ask: [
    { thread_id: number; teammate: string; prompt: string; mode: string },
    unknown,
  ];
  teammate_memory_clear: [{ id: string }, number];
  teammate_memory_list: [{ id: string }, Array<Data>];
  teammate_memory_remove: [{ id: string; entry: number }, boolean];
  teammate_remove: [{ id: string }, boolean];
  teammates_agents_list: [{ project: string }, Array<Data>];
  thread_computers: [NoArgs, Data];
  thread_delete: [{ thread_id: number }, boolean];
  thread_fork: [{ thread_id: number }, number];
  thread_handoff: [{ thread_id: number; to: string }, string];
  thread_namer: [NoArgs, string | null];
  thread_namers: [NoArgs, Array<string>];
  thread_pr_panel: [{ thread_id: number }, PrPanelData];
  pr_merge: [
    {
      thread_id: number; url: string; head: string; base: string; method: MergeMethod; delete_branch: boolean;
      delete_branch_default: boolean;
    },
    PrMerge,
  ];
  pr_check_log: [{ thread_id: number; url: string }, { log: string }];
  thread_pr_watch: [{ thread_id: number; on: boolean }, PrWatch];
  thread_pr_watch_state: [{ thread_id: number }, PrWatch];
  thread_rename: [{ thread_id: number; title: string }, boolean];
  thread_sessions: [{ thread_id: number }, SessionRow[]];
  thread_set_archived: [{ thread_id: number; archived: boolean }, boolean];
  thread_set_color: [{ thread_id: number; color?: string | null }, boolean];
  thread_set_pinned: [{ thread_id: number; pinned: boolean }, boolean];
  thread_set_topic: [{ thread_id: number; topic: string }, boolean];
  thread_set_worktree_base: [{ thread_id: number; base?: string | null }, null];
  thread_settle: [{ thread_id: number; settled: boolean }, boolean];
  thread_settle_summary: [{ thread_id: number }, Data | null];
  thread_switch_now: [{ thread_id: number }, null];
  thread_limit_targets: [{ thread_id: number }, Array<string>];
  thread_limit_switch: [{ thread_id: number; to: string }, null];
  thread_auto_resume: [{ thread_id: number; on: boolean }, LimitHold | null];
  tickets_file: [{ thread_id: number; rows: Array<Data> }, Array<Data>];
  tickets_propose: [{ thread_id: number; pilot?: string | null }, Array<Data>];
  tool_switches_get: [NoArgs, Data];
  tool_switches_set: [
    { browser?: boolean | null; computer?: boolean | null },
    Data,
  ];
  tools_agents: [NoArgs, Array<string>];
  tools_remove: [{ id: string }, boolean];
  tools_through: [NoArgs, [string, string][]];
  tools_through_pick: [{ service: string; agent: string }, { url: string }];
  tools_through_remove: [
    { service: string; agent: string },
    { removed: boolean; url?: string },
  ];
  update_check: [{ current: string }, Data];
  usage_by_person: [{ from: number; to: number }, Array<Data>];
  v2_memory_snapshot: [NoArgs, MemorySnapshot];
  v2_mesh_threads: [{ preview_thread?: string }, Data];
  v2_set_model_effort: [
    { provider: string; model: string; effort: string },
    null,
  ];
  v2_set_model_speed: [
    { provider: string; model: string; speed: string; machine?: string; thread_id?: string },
    null,
  ];
  workspace_link_project: [
    { workspace: string; by: string; project: string },
    Data,
  ];
  workspace_link_repo: [{ workspace: string; by: string; repo: string }, Data];
  workspace_policy_get: [{ workspace: string; person: string }, Data | null];
  workspace_policy_set: [{ workspace: string; by: string; policy: Data }, Data];
  worktree_diff: [{ thread_id: number }, unknown];
  worktree_discard: [{ thread_id: number; force?: boolean | null }, unknown];
  worktree_list: [{ project: string }, Array<Data>];
  worktree_merge: [{ thread_id: number }, unknown];
  ws_people: [{ workspace: string }, unknown];
}

export function rpc<K extends keyof DesktopRpc>(
  method: K,
  ...args: {} extends DesktopRpc[K][0]
    ? [params?: DesktopRpc[K][0]]
    : [params: DesktopRpc[K][0]]
): Promise<DesktopRpc[K][1]> {
  const result = call(method, args[0]);
  // Unlike archive, discard_thread emits no event.
  if (method === "thread_delete") return result.then((deleted) => {
    if (deleted) queries.dispatch("thread://deleted", args[0]);
    return deleted;
  });
  return result;
}

export const connect = {
  status: () => rpc("connect.status"),
  auth: () => rpc("connect.auth"),
  signin_start: (params: ConnectStart) => rpc("connect.signin_start", params),
  signin_cancel: (attempt: string) => rpc("connect.signin_cancel", { attempt }),
  signin_poll: (params: ConnectPoll) => rpc("connect.signin_poll", params),
  machines: () => rpc("connect.machines"),
  admit: (key: string, code: string) => rpc("connect.admit", { key, code }),
  allow: (key: string) => rpc("connect.allow", { key }),
  revoke: (key: string) => rpc("connect.revoke", { key }),
  port_forward: (key: string, port: number, thread?: string, preview_uid?: string) => rpc("connect.port_forward", { key, port, thread, preview_uid }),
  handoff: (key: string, thread: string) => rpc("connect.handoff", { key, thread }),
  ping: (key: string) => rpc("connect.ping", { key }),
  invite_start: () => rpc("connect.invite_start"),
  invite_cancel: () => rpc("connect.invite_cancel"),
  invite_allow: (key: string) => rpc("connect.invite_allow", { key }),
  invite_join: (link: string) => rpc("connect.invite_join", { link }),
};

export const restore_thread = (thread: string) => rpc("restore_thread", { thread });
export const always_allow = (thread: string, id: string) => rpc("always_allow", { thread, id });
export const uninstall_plugin = (id: string) => rpc("uninstall_plugin", { id });
export const clone_repo = (source: string, parent: string) => rpc("clone_repo", { source, parent });
export const new_local_project = (name: string, parent: string) => rpc("new_local_project", { name, parent });
export const branch = (scope: ProjectScope) => rpc("branch", scope);
export const memory = () => rpc("memory");
export const skills = (project?: string) => rpc("skills", { project });
export const artifacts = (thread?: string, before?: number) =>
  rpc("artifacts", { thread, before });
export async function readHtmlPage(thread: string, path: string) {
  const file = await rpc("thread_file", { thread, path });
  if (file.mime !== "text/html") throw Error("This file is not an HTML page.");
  return new TextDecoder().decode(Uint8Array.from(atob(file.data), (c) => c.charCodeAt(0)));
}
export const plugins = () => rpc("plugins");
export const turnChanges = (thread: string) => rpc("turnChanges", { thread });
export const search = (
  query: string,
  scope: ProjectScope = {},
  commands: string[] = [],
) => rpc("search", { query, ...scope, commands });

type Progress = {
  id: string;
  progress: {
    step:
      | "starting"
      | "browser"
      | "code"
      | "awaiting_code"
      | "code_sent"
      | "connected"
      | "already"
      | "failed";
    url?: string;
    code?: string;
    reason?: string;
    name?: string;
    account_id?: string;
    plan?: string | null;
  };
};
export interface EventPayload {
  "connect://status": ConnectStatus;
  "terminal://data": { id: string; data: string };
  "terminal://exit": { id: string };
  "thread://event": { watched?: boolean; thread_id: number; author?: string; event: Data };
  "thread://renamed": { thread_id: number; title: string };
  "thread://settled": { thread_id: number; settled: boolean };
  "chats://members": { chat_id: string };
  "chats://invites": { chat_id: string };
  "accounts://connect": Progress;
  "connectors://sign_in": Progress;
  "history://progress": { done: number; total: number };
  "usage://limits": { probed: number };
  "update://progress": { version: string; done: number; total: number };
  "update://available": UpdateOffer | null;
  "connect://update": { version: string };
  "connect://invite": ConnectInvite;
}

export function subscribe<T extends string>(
  topic: T,
  fn: (
    payload: T extends keyof EventPayload ? EventPayload[T] : unknown,
  ) => void,
) {
  return window.nova.listen((msg) => {
    if (msg.topic === topic) fn(msg.payload);
  });
}

export function onArea(
  area: EventArea,
  fn: (topic: string, payload: unknown) => void,
) {
  return window.nova.listen(({ topic, payload }) => {
    if (areaOf(topic) === area) fn(topic, payload);
  });
}

export const sideSend = (id: string, text: string) => ({ thread_id: id, worktree: false, model: "", effort: "", text: text.trim() });
