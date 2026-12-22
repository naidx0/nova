import { fileKind } from "./file_kind";
import { preventRepeat, useAnswer } from "./answer";
import { OutputCard } from "./output_menu";
import { adoptConnect, Admit, ConnectContext, inviteFor, linkUse, machineWord, offeredSignIns, type ConnectServer } from "./connect";
import { Plugins } from "./plugins";
import { createPortal } from "react-dom";
import { Fragment, lazy, Suspense, useContext, useEffect, useRef, useState } from "react";
import {
  Activity,
  Hash,
  GitBranch,
  MessageSquare,
  Pin,
  Ring,
  Shimmer,
  BotIcon,
  Keyboard,
  Search,
  Artifact,
  Code2,
  RefreshCw,
  Check,
  ChevronRight,
  ChevronDown,
  Computer,
  Copy,
  GitHub,
  Ellipsis,
  GitPullRequest,
  PenLine,
  Phone,
  Plug,
  Plus,
  Settings2,
  X,
  Trash,
  Package,
  Shield,
  Palette,
  Clock,
  Reset,
  Avatar,
  FolderOpen,
  ProjectMark,
} from "./icons";
import { colors, isArt, isPhoto, isPortrait, profileArt, styles, type Profile } from "./profile";
import {
  call,
  connect,
  type AccountUsage,
  type ConnectAuth,
  type ConnectChallenge,
  type ConnectLink,
  type ConnectMachine,
  type ConnectStart,
  type ConnectStatus,
  type GitHubCode,
  type SignInMethod,
  queries,
  reason,
  uninstall_plugin,
  type Plugin,
  type Skill,
  label,
  useQuery,
  type Home,
  type ChatMember,
  type ChatInvite,
  rpc,
  type Data,
  type DesktopRpc,
  type PairCode,
  type Prefs,
  type SetPref,
  type Model,
  type Pilot,
  type Provider,
  type CliUpdate,
  type Defaults,
  providerModels,
  removedProvider,
  type AnchorCount,
  type CapabilityCard,
  type JobCheck,
  type JobReview,
  type JobState,
  type MemorySnapshot,
  type RemoteJob,
  type Run,
} from "./api";
import { ModelEffortMenu, ModelPicker } from "./picker";
import { shortCount } from "./message";
import {
  Bot,
  ChannelTile,
  center,
  customize,
  pages,
  modelChoice,
  PilotLook,
  profilePatch,
  modelOf,
  modelLabel,
  effortName,
  handleOf,
  rank,
  roles,
  SEARCH_FROM,
  syncPilots,
  useScore,
  pilotFolderName,
  assignedProvider,
  pilotProviders,
  usePilotChoice,
} from "./roster";

import { ProviderLogo, ServiceLogo } from "./connectors_logos";
import { SelectPill } from "./select_pill";
import { Item, Menu, currentMode, pointOf, under, useFloating, type Modes, type Point } from "./menu";
import { asTokens, asUsd, DailyBars, Figure, lowestLeft, PlanWindow, reportsLimit, windowsOf, type Format } from "./quota";
import { Frontier } from "./frontier";
import { itemsOf, lanesOf, lasted, Timeline, useMinute, windowOf, type Project } from "./timeline";
import "./pages_v2.css";
import previewFrame from "./preview_frame.json";
export { ThreadActions as default } from "./limit_card";
// Its own chunk: only the Machines card needs it.
const TestConnection = lazy(() => import("./fleet_diag").then((m) => ({ default: m.TestConnection })));
const PhoneSettings = lazy(() => import("./phone"));
const AddDevice = lazy(() => import("./add_device"));
const JoinDevice = lazy(() => import("./add_device").then((m) => ({ default: m.JoinDevice })));
function modelName(id: string) {
  return id
    .replace(/ \(default\)$/i, "")
    .replace(/^claude-/i, "")
    .replace(/-\d{8}$/, "")
    .replace(/^(opus|sonnet|haiku)-(\d+)-(\d+)/i, "$1 $2.$3")
    .replace(/^gpt-(\d+(?:\.\d+)?)/i, "GPT $1")
    .replace(/[-_]/g, " ")
    .replace(/\b\w/g, (c) => c.toUpperCase());
}

export function Segments({
  name,
  options,
  value,
  onChange,
}: {
  name: string;
  options: string[];
  value: string;
  onChange: (value: string) => void;
}) {
  return (
    <div
      className="seg flex-wrap rounded-(--pill) bg-[var(--s1)] p-1 gap-1!"
      role="group"
      aria-label={name}
    >
      {options.map((o) => (
        <button
          type="button"
          key={o}
          aria-pressed={o === value}
          onClick={() => onChange(o)}
        >
          {o}
        </button>
      ))}
    </div>
  );
}

function Control({
  home,
  machines,
  jobs,
  activity,
  go,
  refresh,
  rev,
  usage,
  projectOf,
  menuOn,
  moreFor,
}: Pick<PageProps, "home" | "machines" | "jobs" | "activity" | "go" | "refresh" | "rev" | "usage" | "projectOf"> & {
  menuOn: (target: Target) => { onContextMenu: React.MouseEventHandler };
  moreFor: (target: Target, name: string) => React.ReactNode;
}) {
  const now = useMinute();
  const [hours, zoom] = useState(6);
  const [open, setOpen] = useState<Set<string>>(() => new Set());
  const toggle = (key: string) => setOpen((was) => {
    const next = new Set(was);
    if (!next.delete(key)) next.add(key);
    return next;
  });
  const threads = home.workbench.threads;
  const pending = new Set(home.pending.map((q) => String(q.item.thread_id)));
  const state = (t: Data) =>
    pending.has(t.id) || t.status === "NeedsYou"
      ? "Needs you"
      : t.status === "Working" || t.status === "Waiting"
        ? "Running"
        : t.status;
  const working = (activity?.status || []).filter((s: Data) => !QUIET.includes(s.state));
  const channels = new Map(home.channels.map(c => [c.id.slice(1), c]));
  const coding: Data[] = threads.filter(t => !channels.has(t.id));
  const byId = new Map(threads.map(t => [t.id, t]));
  const tone = (name: string) =>
    name === "Failed"
      ? "red"
      : name === "Needs you"
        ? "text-(color:--plan)"
        : name === "Done"
          ? "green"
          : "";
  const project = (t: Data) => projectOf?.(t) || {
    key: t.repo || t.workspace || "", name: t.workspace || "No project", mark: { pattern: "ring", tone: "--mark-slate" },
  };
  // The runs station is read again whenever a thread starts, ends or comes to need the person.
  const moved = coding.map((t) => t.id + ":" + t.status).join();
  const shift = useRef({ moved, n: 0 });
  if (shift.current.moved !== moved) shift.current = { moved, n: shift.current.n + 1 };
  const runs = useQuery<{ runs: Run[] }>("runs", {}, rev + shift.current.n);
  const routines = useQuery<Data>("routines", {}, rev);
  const prs = useQuery<Data>("prs", {}, rev);
  const items = itemsOf({ threads: coding, runs: runs.data?.runs, routines: routines.data?.rows, pending, now, projectOf: project });
  const order = [...new Set(coding.map((t) => project(t).key))];
  const { start, end } = windowOf(now, hours);
  const lanes = lanesOf({ items, machines, order, start, end, open });
  const machineName = (t: Data) => machines.find((m) => t.machine_key ? m.key === t.machine_key : m.this)?.name
    || t.machine_name || "This computer";
  const running = items.filter((i) => i.state === "Running");
  const needs = new Set([...pending, ...threads.filter((t) => state(t) === "Needs you").map((t) => t.id)]).size;
  const scheduled = (routines.data?.rows || []).filter((r: Data) =>
    r.routine?.enabled !== false && r.next_at > now && r.next_at <= now + 24 * 3600_000).length;
  const left = lowestLeft(usage?.meters || usage?.limits || []);
  return (
    <>
      <div className="tlSum" role="group" aria-label="Summary">
        <span><i className="tlSwatch" data-s="running" />{running.length ? <><b>{running.length}</b> running</> : "Nothing running"}</span>
        <span className={needs ? "needs" : undefined}><Shield />{needs ? <><b>{needs}</b> needs you</> : "Nothing needs you"}</span>
        {routines.data && <span><i className="tlSwatch" data-s="scheduled" /><b>{scheduled}</b> scheduled</span>}
        {Array.isArray(prs.data?.prs) && (
          <button type="button" onClick={() => go("PRs")}><GitPullRequest /><b>{prs.data.prs.length}</b> PRs open</button>
        )}
        {left && (
          <button type="button" onClick={() => go("Usage")}>
            <span className="quotaBar" data-provider={left.provider} style={{ "--fill": left.left / 100 } as React.CSSProperties}><i /></span>
            Plan <b>{left.text}%</b> left
          </button>
        )}
      </div>
      <Timeline lanes={lanes} now={now} hours={hours} zoom={zoom} toggle={toggle}
        open={(item) => go(item.thread ? "Thread" : "Routines", item.thread)} />
      <div className="tlLists">
        <section aria-label="Needs you">
          <h3>Needs you <span className={home.pending.length ? "needs" : undefined}>{home.pending.length}</span></h3>
          <div className="group">
            {!home.pending.length && (
              <div className="line">
                <span className="muted">
                  <Check className="green" />
                  Nothing waiting for you.
                </span>
              </div>
            )}
            {home.pending.map(({ item: q, vendor }) => {
              const t = byId.get(String(q.thread_id)) as Data | undefined;
              return (
                <div key={q.id} className="approvalRow">
                  <button
                    className="wide text-left"
                    disabled={!q.thread_id}
                    onClick={() => go("Thread", String(q.thread_id))}
                  >
                    <Shield className="text-(color:--plan)" />
                    <span className="min-w-0 grow">
                      <b className="block truncate">{q.label || q.tool}</b>
                      {t && (
                        <small className="tlWhere muted">
                          <ProjectMark {...project(t).mark} />
                          <span>{t.title}</span>
                          <span>{machineName(t)}</span>
                        </small>
                      )}
                    </span>
                    Review <ChevronRight />
                  </button>
                  {!vendor && q.thread_id != null && (
                    <Decide thread={String(q.thread_id)} id={q.id} done={refresh} />
                  )}
                </div>
              );
            })}
          </div>
        </section>
        <section aria-label="Running now">
          <h3>Running now <span>{running.length}</span></h3>
          <div className="group">
            {!running.length && <div className="line"><span className="muted">Nothing running.</span></div>}
            {running.map((i) => {
              const t = i.thread ? byId.get(i.thread) as Data | undefined : undefined;
              const since = i.spans.find((s) => s.state === "running")?.from;
              return (
                <button key={i.id} className="wide text-left tlLive" onClick={() => go(i.thread ? "Thread" : "Routines", i.thread)}>
                  {i.pilot ? <Bot id={i.pilot} size={16} state="idle" /> : <ProjectMark {...i.project.mark} />}
                  <span className="min-w-0 grow">
                    <b className="block truncate">{i.title}</b>
                    <small className="tlWhere muted">
                      <span>{t?.status === "Waiting" ? "Waiting" : "Running"}</span>
                      <span>{t ? machineName(t) : machines.find((m) => m.this)?.name || "This computer"}</span>
                    </small>
                  </span>
                  {since && <span className="muted text-xs">{lasted(now - since)}</span>}
                  <ChevronRight />
                </button>
              );
            })}
          </div>
        </section>
      </div>
      {!!working.length && (
        <>
          <h2 className="mt-5">Pilots at work</h2>
          <section className="group">
            {working.map((s: Data) => {
              const p = home.pilots.find((p) => p.id === s.id);
              return (
                <button
                  key={s.id}
                  className="wide text-left"
                  disabled={s.thread_id == null}
                  onClick={() => go("Thread", String(s.thread_id))}
                >
                  <Bot id={s.id} />
                  <span className="min-w-0 grow">
                    <b className="block truncate">{p?.name || s.id}</b>
                    <small className="block truncate muted">{s.task || label(p?.agent || "")}</small>
                  </span>
                  <PilotState state={s.state} />
                  <ChevronRight />
                </button>
              );
            })}
          </section>
        </>
      )}
      {jobs?.jobs.some(live) && (
        <>
          <h2 className="mt-5">Remote jobs</h2>
          <RemoteJobs available={jobs.available} jobs={jobs.jobs.filter(live)} />
        </>
      )}
      {!!channels.size && <h2 className="channelHeading">Channels</h2>}
      {[...channels].map(([id, c]) => {
        const t = byId.get(id) as Data | undefined;
        const ref = { channel: c.id };
        return <div className="chRow" key={id} {...menuOn(ref)}>
          <button className="chOpen" onClick={() => go("Thread", id)}>
            <ChannelTile />
            <span className="min-w-0 grow">
              <b className="block truncate">#{c.title}</b>
              <small className="block truncate">{c.topic}</small>
            </span>
            <Stamp at={t?.last_at_ms || c.last_at_ms} />
            {t && <span className={tone(state(t))}>{state(t)}</span>}
          </button>
          {moreFor(ref, `#${c.title}`)}
        </div>;
      })}
    </>
  );
}

// A Pilot in one of these states is not at work.
const QUIET = ["idle", "done", "watching", "paused"];
const live = (j: RemoteJob) => !["completed", "blocked", "cancelled", "failed"].includes(j.state);

function Decide({ thread, id, done }: { thread: string; id: string; done: () => void }) {
  const { answer, busy, error } = useAnswer(thread, id, done);
  return (
    <span className="decide" onKeyDown={preventRepeat}>
      {error && <small className="red" role="alert">{error}</small>}
      <button className="pill" disabled={busy} onClick={() => answer({ decision: "deny" })}>Deny</button>
      <button className="pill primary" disabled={busy} onClick={() => answer({ decision: "allow" })}>Approve</button>
    </span>
  );
}

export function jobCheck(check: JobCheck | null) {
  if (!check) return "";
  if (typeof check === "object") return check.exit === 0 ? "Check passed" : "Check failed (exit " + check.exit + ")";
  return "Check " + check.replaceAll("_", " ");
}

const jobTone = (state: JobState) =>
  state === "completed" ? "green" : state === "failed" || state === "blocked" ? "red" : "muted";

export function JobDetail({ review, events }: { review?: JobReview; events?: JobState[] }) {
  return (
    <div className="jobDetail">
      {review?.what_changed && <p>{review.what_changed}</p>}
      {review?.what_passed && <p className="muted">Passed: {review.what_passed}</p>}
      {review && (
        <p>
          {review.needs_decision && <Badge><span className="NeedsYou">Needs you</span></Badge>} {review.next_action}
        </p>
      )}
      {events && (
        <ol className="jobEvents" aria-label="Job events">
          {events.map((e, i) => <li key={i} className={jobTone(e)}>{label(e)}</li>)}
        </ol>
      )}
    </div>
  );
}

function JobRow({ job }: { job: RemoteJob }) {
  const [open, setOpen] = useState(false);
  const review = useQuery<JobReview>(open ? "job_review" : "", { id: job.id });
  const events = useQuery<JobState[]>(open ? "job_events" : "", { id: job.id });
  return (
    <details className="jobRow" onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary className="flex items-center gap-3">
        {live(job) ? <Ring /> : <Computer />}
        <span className="min-w-0 grow">
          <b className="block truncate">
            Checkout at <code>{job.revision.slice(0, 8)}</code>
          </b>
          <small className="block truncate muted">
            {(job.sent ? "Sent to " : "From ") + (job.peer_name || "a linked computer")}
          </small>
        </span>
        {job.check && <span className={jobCheck(job.check) === "Check passed" ? "green" : "red"}>{jobCheck(job.check)}</span>}
        <span className={jobTone(job.state)}>{label(job.state)}</span>
        <ChevronRight />
      </summary>
      {open && (review.error || events.error ? <p className="red">{review.error || events.error}</p>
        : <JobDetail review={review.data} events={events.data} />)}
    </details>
  );
}

export function RemoteJobs({ available, jobs }: { available: boolean; jobs: RemoteJob[] }) {
  if (!available) return <p className="muted">Remote jobs appear once this computer is linked to your others.</p>;
  if (!jobs.length) return <p>No remote jobs yet.</p>;
  return <section className="group">{jobs.map((j) => <JobRow key={j.id} job={j} />)}</section>;
}

export function recheckLine({ checked, stale }: AnchorCount) {
  if (!checked) return "No anchored notes to check";
  return "Checked " + checked + (checked === 1 ? " anchor: " : " anchors: ") + (stale ? stale + " stale" : "all current");
}

export function MemoryHealth({ memory, refresh }: { memory: MemorySnapshot; refresh: () => void }) {
  const [busy, setBusy] = useState(false);
  const [result, show] = useState("");
  const stale = memory.anchors.filter((a) => a.stale);
  const ready = memory.compact.filter((c) => c.ready).length;
  const due = memory.compact.length - ready;
  const compaction = memory.compact.length
    ? [ready && ready + " ready", due && due + " due"].filter(Boolean).join(", ")
    : "all under the mark";
  async function recheck() {
    setBusy(true);
    try {
      show(recheckLine(await rpc("memory_recheck")));
      refresh();
    } catch (e) {
      show(reason(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <section className="group memoryHealth">
      <div className="line flex-wrap">
        <b>Code anchors</b>
        <Badge>
          <span className={stale.length ? "red" : "green"}>{stale.length ? stale.length + " stale" : "All current"}</span>
        </Badge>
        <span className="muted">
          {memory.anchors.length} anchored {memory.anchors.length === 1 ? "note" : "notes"}
        </span>
        <span className="grow" />
        <Badge>Idle compaction: {compaction}</Badge>
        <button className="pill" disabled={busy} onClick={recheck}>
          <RefreshCw />
          Recheck anchors
        </button>
      </div>
      {result && <p role="status">{result}</p>}
      {stale.map((a) => (
        <div key={a.id} className="line anchorRow">
          <span className="red shrink-0">Stale</span>
          <code className="truncate shrink-0">{a.path}</code>
          <span className="truncate grow muted">{a.text}</span>
        </div>
      ))}
    </section>
  );
}

export const rungName = (rung: CapabilityCard["transport_rung"]) =>
  ({ lan: "Local network", direct: "Direct P2P", relay: "Relay", mailbox: "Mailbox" })[rung];

const DAY = 86400000;
export const usageRanges = [
  { days: 1, label: "24h", long: "the past 24 hours" },
  { days: 7, label: "7d", long: "the past 7 days" },
  { days: 30, label: "30d", long: "the past 30 days" },
  { days: 90, label: "90d", long: "the past 90 days" },
] as const;
type UsageDays = (typeof usageRanges)[number]["days"];
// Tokens, and the plan limits they run against. Cost has no tab of its own: an
// estimate rides with the tokens wherever a model is priced, and an unpriced
// one says so, never $0.
export const usageTabs = ["Tokens", "Limits"] as const;
export type UsageTab = (typeof usageTabs)[number];
const money = (n: number) =>
  n.toLocaleString("en-US", { style: "currency", currency: "USD" });
const percent = (n: number) => (100 * n).toFixed(1) + "%";
const num = (v: unknown) => (typeof v === "number" && Number.isFinite(v) ? v : undefined);

// What the Usage page shows for one range, from the engine's 90 rolling days.
// Only what the engine reports: a figure it does not send stays unknown (the
// page draws a dash), and an unpriced model is never $0.
export function usageModel(summary: Data, days: UsageDays) {
  const buckets: Record<string, number>[] = (summary.daily_models || []).slice(-days);
  const roll: Data | undefined = days > 1 ? summary["d" + days] : undefined;
  const period = `d${days}` as const;
  const accounts = ((summary.accounts ?? []) as AccountUsage[])
    .map(a => ({ account_id: a.account_id, account_label: a.account_label, provider: a.provider, ...a[period] }))
    .filter(a => a.tokens > 0)
    .sort((a, b) => b.tokens - a.tokens || a.account_label.localeCompare(b.account_label));
  const sums = new Map<string, number>();
  for (const day of buckets)
    for (const [id, n] of Object.entries(day)) sums.set(id, (sums.get(id) || 0) + n);
  const ranked = [...sums].sort((a, b) => b[1] - a[1]);
  const all = ranked.reduce((s, [, n]) => s + n, 0);
  const priced: Data[] = Array.isArray(roll?.models) ? roll!.models : [];
  const models = ranked.map(([id, tokens]) => ({
    id,
    tokens,
    share: all ? tokens / all : 0,
    usd: num(priced.find((m) => m.model === id)?.usd),
  }));
  const top = ranked.slice(0, 3).map(([id]) => id);
  const since = roll?.since ?? Date.now() - days * DAY;
  const series = buckets.map((day, i) => {
    const total = Object.values(day).reduce((a, b) => a + b, 0);
    const values = top.map((k) => day[k] || 0);
    values.push(total - values.reduce((a, b) => a + b, 0));
    return { total, values, models: day, date: new Date(since + (i + 1) * DAY) };
  });
  const tokens = roll ? roll.tokens : series.at(-1)?.total || 0;
  const usd: number | null = roll ? num(roll.usd) ?? null : null;
  const providers = roll
    ? (roll.providers as Data[]).map((p) => ({
        id: String(p.provider),
        tokens: p.tokens as number,
        usd: num(p.usd) ?? null,
        tokenShare: p.tokens / Math.max(1, roll.tokens),
        costShare: usd && num(p.usd) !== undefined ? p.usd / usd : null,
      }))
    : null;
  const totals = {
    processed: tokens,
    cached: num(roll?.cache_read),
    uncached: num(roll?.input),
    output: num(roll?.output),
    savings: num(roll?.cache_savings_usd),
  };
  return {
    days,
    tokens,
    usd,
    unpricedTokens: num(roll?.unpriced_tokens) || 0,
    providers,
    accounts,
    models,
    top,
    series,
    peak: Math.max(0, ...series.map((d) => d.total)),
    totals,
  };
}
type UsageView = ReturnType<typeof usageModel>;

// The 24 hours as one bar, split by model in the colours the breakdown uses.
function DayShare({ view }: { view: UsageView }) {
  const day = view.series.at(-1);
  return (
    <div
      className="dayShare"
      role="img"
      aria-label={day?.total ? shortCount(day.total) + " tokens in the past 24 hours" : "No tokens in the past 24 hours"}
    >
      {day?.total
        ? day.values.map((n, i) => (n > 0 ? <i key={i} className={"paint" + i} style={{ flexGrow: n }} /> : null))
        : null}
    </div>
  );
}

export function Daily({ view }: { view: UsageView }) {
  return (
    <section className="daily">
      <div className="line">
        <b>{view.days === 1 ? "Tokens by model, past 24 hours" : "Daily tokens"}</b>
        <span className="today">{shortCount(view.series.at(-1)?.total || 0)} today</span>
      </div>
      <div className="legend">
        {[...view.top, ...(view.models.length > 3 ? ["Other models"] : [])].map((m, i) => (
          <span key={m}>
            <i className={"paint" + i} />
            {modelName(m)}
          </span>
        ))}
      </div>
      {view.days === 1 ? (
        <DayShare view={view} />
      ) : (
        <DailyBars key={view.days} days={view.series} models={view.top} peak={view.peak} />
      )}
    </section>
  );
}

function UsageTop({ view }: { view: UsageView }) {
  const range = usageRanges.find((r) => r.days === view.days)!;
  return (
    <div className="usageTop">
      <div className="usageHero">
        <strong>
          <Figure value={view.tokens} format={asTokens} />
        </strong>
        <small>Processed tokens</small>
        <p className={view.usd === null ? "usageCost muted" : "usageCost"}>
          {view.days > 1 && (view.usd === null ? (
            "Unpriced"
          ) : (
            <>
              <b>
                <Figure value={view.usd} format={asUsd} />
              </b>
              API estimate
              {view.unpricedTokens ? ", " + shortCount(view.unpricedTokens) + " tokens unpriced" : ""}
            </>
          ))}
        </p>
        {view.providers && (
          <div className="shares">
            {view.providers.map((p) => (
              <div key={p.id} className="share">
                <span className="shareName">
                  <b>{label(p.id)}</b>
                  <small>
                    {percent(p.tokenShare) + " / " + (p.usd === null ? "unpriced" : money(p.usd))}
                  </small>
                </span>
                <b className="shareValue">
                  <Figure value={p.tokens} format={asTokens} />
                </b>
                <span className="shareBar">
                  <i style={{ width: 100 * p.tokenShare + "%" }} />
                </span>
              </div>
            ))}
            {!view.providers.length && <p>No usage in {range.long}.</p>}
          </div>
        )}
      </div>
      <Daily view={view} />
    </div>
  );
}

function UsageTotals({ view }: { view: UsageView }) {
  const t = view.totals;
  if ([t.cached, t.uncached, t.output, t.savings].every(value => value === undefined)) return null;
  const cells: [string, number | undefined, Format][] = [
    ["Processed tokens", t.processed, asTokens],
    ["Cached input", t.cached, asTokens],
    ["Uncached input", t.uncached, asTokens],
    ["Output", t.output, asTokens],
    ["Cache savings", t.savings, asUsd],
  ];
  return (
    <>
      <h3>Totals</h3>
      <div className="totals">
        {cells.map(([name, value, format]) => (
          <div key={name}>
            <span>{name}</span>
            {value === undefined ? (
              <b className="muted" title="Not reported yet">—</b>
            ) : (
              <b>
                <Figure value={value} format={format} />
              </b>
            )}
          </div>
        ))}
      </div>
    </>
  );
}

function Breakdown({ view }: { view: UsageView }) {
  const [by, pick] = useState("Model");
  const cost = view.models.some((m) => m.usd !== undefined);
  const lead = view.models[0]?.tokens || 1;
  const days = [...view.series].reverse();
  return (
    <>
      <div className="line mt-6 flex-wrap">
        <div className="flex items-baseline gap-2">
          <h3 className="m-0!">Breakdown</h3>
          <span className="muted">This computer</span>
        </div>
        <Segments name="Breakdown by" options={["Model", "Account", "Day"]} value={by} onChange={pick} />
      </div>
      <table className="breakdown">
        <thead>
          <tr>
            <th className="rank">#</th>
            <th>{by}</th>
            {by === "Day" && <th>Top model</th>}
            {by === "Account" && <><th>Provider</th><th className="num">API estimate</th></>}
            {cost && by === "Model" && <th className="num">Cost</th>}
            <th className="num">Share</th>
            <th className="num">Tokens</th>
          </tr>
        </thead>
        <tbody>
          {by === "Model"
            ? view.models.map((m, i) => (
                <tr key={m.id}>
                  <td className="rank">{i + 1}</td>
                  <td>
                    <span className="modelCell" title={m.id}>
                      {modelName(m.id)}
                      <i
                        className={"paint" + Math.min(3, i)}
                        style={{ width: Math.max(2, (100 * m.tokens) / lead) + "%" }}
                      />
                    </span>
                  </td>
                  {cost && (
                    <td className={m.usd === undefined ? "num muted" : "num"}>
                      {m.usd === undefined ? "Unpriced" : money(m.usd)}
                    </td>
                  )}
                  <td className="num muted">{percent(m.share)}</td>
                  <td className="num">{shortCount(m.tokens)}</td>
                </tr>
              ))
            : by === "Account" ? view.accounts.map((a, i) => (
                <tr key={a.account_id}>
                  <td className="rank">{i + 1}</td>
                  <td>
                    <span className="modelCell" title={a.account_label}>
                      <span className="truncate">{a.account_label}</span>
                      <i className="bg-(--t3)" style={{ width: (100 * a.tokens) / view.accounts[0].tokens + "%" }} />
                    </span>
                  </td>
                  <td className="muted">{label(a.provider)}</td>
                  <td className={a.usd === null ? "num muted" : "num"}>
                    {a.usd === null ? "Unpriced" : money(a.usd)}
                    {a.usd !== null && a.unpriced_tokens > 0 && (
                      <small className="block muted">{shortCount(a.unpriced_tokens)} tokens unpriced</small>
                    )}
                  </td>
                  <td className="num muted">{percent(a.tokens / Math.max(1, view.tokens))}</td>
                  <td className="num">{shortCount(a.tokens)}</td>
                </tr>
              ))
            : days.map((d, i) => {
                const top = Object.entries(d.models).sort((a, b) => b[1] - a[1])[0];
                return (
                  <tr key={d.date.valueOf()}>
                    <td className="rank">{i + 1}</td>
                    <td>
                      {i === 0
                        ? "Today"
                        : d.date.toLocaleDateString("en-US", { weekday: "short", month: "short", day: "numeric" })}
                    </td>
                    <td className="muted">{top ? modelName(top[0]) : "None"}</td>
                    <td className="num muted">{percent(d.total / Math.max(1, view.tokens))}</td>
                    <td className="num">{shortCount(d.total)}</td>
                  </tr>
                );
              })}
        </tbody>
      </table>
      {by === "Account"
        ? !view.accounts.length && <p className="mt-3">No account usage in this range.</p>
        : !view.models.length && <p className="mt-3">No model usage in this range.</p>}
    </>
  );
}

export function Limits({ limits, refresh = () => {}, selection }: { limits: Data[]; refresh?: () => void; selection?: ProviderSelection }) {
  const [adding, add] = useState(false);
  const models = useQuery(adding ? "models" : "");
  const account = (
    <div className="limitActions">
      <button className="primary" aria-expanded={adding} onClick={() => add(!adding)}>
        <Plus />{adding ? "Close" : "Add account"}
      </button>
      {adding && (models.data ? (
        <ProviderSettings providers={models.data.providers} accounts={models.data.accounts}
          startAdding refresh={refresh} added={models.data.configured} {...selection} />
      ) : <p>{models.error || "Loading providers…"}</p>)}
    </div>
  );
  const now = Date.now();
  const [all, expand] = useState("");
  const shown = limits.filter(reportsLimit);
  if (!shown.length)
    return (
      <section className="group limitEmpty">
        <div className="line">
          <span>
            <Activity />
            No plan limits reported
          </span>
        </div>
        {account}
      </section>
    );
  return (
    <>
      {account}
      <div className="limitGrid">
        {shown.map((a) => {
          const key = a.provider + "/" + a.account_id;
          const windows = windowsOf(a).sort((x, y) => y.used_pct - x.used_pct);
          // Keep comparable windows in the same column even when a different one is closest to its limit.
          const slots = ["Session", "Weekly"].map((name) => windows.find((w) => w.label === name));
          const aligned = shown.length > 1 && slots.some(Boolean);
          const ordered = aligned ? [...slots, ...windows.filter((w) => !slots.includes(w))] : windows;
          const rows = all === key ? ordered : ordered.slice(0, 4);
          return (
            <section className="limitCard" key={key}>
              <div className="limitHead">
                <b className="truncate">{label(a.provider)}</b>
                <span className="muted truncate">{a.account_label}</span>
                {a.plan && <Badge>{a.plan}</Badge>}
              </div>
              {rows.map((w, i) => w ? (
                <PlanWindow key={w.id || w.label} provider={a.provider} w={w} now={now} />
              ) : (
                <div key={i} className="um limitMuted"><span>{i ? "Weekly" : "Session"}</span>Not reported</div>
              ))}
              {ordered.length > 4 && (
                <button className="more" aria-expanded={all === key} onClick={() => expand(all === key ? "" : key)}>
                  {all === key ? "Show fewer" : "Show " + (ordered.length - 4) + " more"}
                  <ChevronDown />
                </button>
              )}
              {!windows.length && (
                <p className="limitMuted">Reset since the last reading. The next one shows here.</p>
              )}
              {a.state?.observed_at && (
                <small className="limitStamp">
                  As of <Stamp at={a.state.observed_at} />
                </small>
              )}
            </section>
          );
        })}
      </div>
    </>
  );
}

type ContinuityPrefs = Pick<Prefs, "auto_resume_on_reset" | "auto_failover" | "failover_order">;
/** Continuity, in Settings > Providers: what happens when a provider's plan runs out mid-turn. Failover is opt-in and goes
 * only to another provider the person signed in to, never to a second account of the same one. */
export function ContinuityView({
  prefs,
  providers,
  save,
}: {
  prefs: ContinuityPrefs;
  providers: string[];
  save: (patch: ContinuityPrefs) => void;
}) {
  const resume = prefs.auto_resume_on_reset !== false;
  const failover = prefs.auto_failover === true;
  const first = prefs.failover_order?.find((p) => providers.includes(p)) || "";
  return (
    <section className="group continuity mt-3 [&>.line]:py-3" aria-label="Continuity">
      <div className="line continuityHead">
        <b>Continuity</b>
        <span className="muted">When a plan runs out mid-turn</span>
      </div>
      <Row title="Auto-resume paused turns after usage resets"
        note="A turn stopped by a usage limit starts again by itself when that limit resets.">
        <Toggle name="Auto-resume paused turns after usage resets" checked={resume}
          change={() => save({ auto_resume_on_reset: !resume })} />
      </Row>
      <Row title="Auto-failover to another signed-in provider at 100%"
        note="Continues the turn on a different provider you are signed in to. Never rotates between accounts of the same provider.">
        <Toggle name="Auto-failover to another signed-in provider at 100%" checked={failover}
          change={() => save({ auto_failover: !failover })} />
      </Row>
      {failover && providers.length > 1 && (
        <Row title="Backup provider" note="Tried first when another provider runs out.">
          <SelectPill label="Backup provider" value={first}
            options={[{ value: "", label: "Any signed in" }, ...providers.map((p) => ({ value: p, label: label(p) }))]}
            onChange={(v) => save({ failover_order: v ? [v] : [] })} />
        </Row>
      )}
    </section>
  );
}

export function Usage({ usage, refresh, selection }: { usage?: Data; refresh?: () => void; selection?: ProviderSelection }) {
  const [days, pick] = useState<UsageDays>(7);
  const [chosen, show] = useState<UsageTab>();
  if (!usage) return null;
  const limits: Data[] = usage.limits || [];
  // Limits first when a plan reports any: "will I be cut off" comes first.
  const tab = chosen ?? (limits.some((a) => windowsOf(a).length) ? "Limits" : "Tokens");
  const view = usageModel(usage.summary, days);
  return (
    <div className="usage">
      <div className="usageBar">
        <h2>Usage</h2>
        <div className="usageControls">
          {tab !== "Limits" && (
            <div className="segs" role="group" aria-label="Range">
              {usageRanges.map((r) => (
                <button key={r.days} type="button" aria-pressed={r.days === days} onClick={() => pick(r.days)}>
                  {r.label}
                </button>
              ))}
            </div>
          )}
          <div className="segs" role="group" aria-label="Usage view">
            {usageTabs.map((t) => (
              <button key={t} type="button" aria-pressed={t === tab} onClick={() => show(t)}>
                {t}
              </button>
            ))}
          </div>
        </div>
      </div>
      {tab === "Limits" ? (
        <Limits limits={limits} refresh={refresh} selection={selection} />
      ) : (
        <>
          <UsageTop view={view} />
          <UsageTotals view={view} />
          <Frontier models={view.models} period={usageRanges.find((r) => r.days === days)!.long} />
          <Breakdown view={view} />
        </>
      )}
    </div>
  );
}
type PageProps = {
  selection?: ProviderSelection;
  home: Home;
  providers: Provider[];
  hidden?: string[];
  spaceId?: string;
  selectSpace: (id: string) => void;
  go: (page: string, id?: string) => void;
  rev: number;
  refresh: () => void;
  project?: string;
  model: string;
  provider: string;
  usage?: Data;
  machines: Data[];
  jobs?: { available: boolean; jobs: RemoteJob[] };
  /** A thread's project as the sidebar files it: its key, its name and its mark. */
  projectOf?: (t: Data) => Project;
  page: string;
  pilot?: Pilot;
  channel?: Data;
  compact?: boolean;
  visible?: boolean;
  // The Pilot in front is in a turn now.
  live?: boolean;
  activity?: Data;
  edit: string;
  rosterTarget?: string;
  form: (s: string) => void;
  messagePilot: (id: string) => Promise<void>;
  open: (p: import("./api").Panel) => void;
};
function Stamp({ at }: { at?: number | string }) {
  if (!at) return null;
  const d = new Date(at);
  if (!Number.isFinite(d.valueOf())) return null;
  return (
    <time
      className="muted shrink-0 text-xs"
      dateTime={d.toISOString()}
      title={d.toLocaleString()}
    >
      {d.toLocaleString("en-US", {
        month: "short",
        day: "numeric",
        hour: "numeric",
        minute: "2-digit",
      })}
    </time>
  );
}

function Badge({ children }: { children: React.ReactNode }) {
  return (
    <span className="inline-flex shrink-0 items-center gap-1 rounded-(--r-sm) bg-[var(--s1)] px-2 py-1 text-xs font-medium">
      {children}
    </span>
  );
}

function Filter({
  value,
  set,
  placeholder,
}: {
  value: string;
  set: (s: string) => void;
  placeholder: string;
}) {
  return (
    <input
      type="search"
      className="min-w-0 grow"
      placeholder={placeholder}
      aria-label={placeholder}
      value={value}
      onChange={(e) => set(e.target.value)}
    />
  );
}

const IMAGE = /\.(png|jpe?g|gif|webp|avif|bmp|ico)$/i;
export function artifactType(a: Data) {
  const kind = String(a.language || a.kind || "file").toLowerCase();
  const name = String(a.path || a.key || a.title || "");
  if (kind === "html" || kind === "htm" || a.kind === "html" || /\.html?$/i.test(name)) return "HTML";
  if (kind === "svg" || /\.svg$/i.test(name)) return "SVG";
  if (kind === "image" || IMAGE.test(name)) return "Image";
  if (["diff", "patch"].includes(kind) || /\.(patch|diff)$/i.test(a.title))
    return "Diff";
  if (kind === "page" || a.kind === "report") return "Report";
  if (kind === "md" || kind === "markdown") return "Markdown";
  return kind.length < 5 ? kind.toUpperCase() : label(kind);
}

// The page an HTML artifact opens as, so the preview pane never shows a blank
// or bordered frame: a fragment becomes a whole document, the browser's 8px
// body margin goes (the page's own CSS still wins, it comes later), and a page
// that only draws itself from its project's scripts says so instead of staying
// blank, since a preview has no folder to load them from.
export function framedHtml(html: string) {
  const base = "<style>" + previewFrame.base + "</style>";
  let doc = /<head[^>]*>/i.test(html)
    ? html.replace(/<head[^>]*>/i, (m) => m + base)
    : /<html[^>]*>/i.test(html)
      ? html.replace(/<html[^>]*>/i, (m) => m + "<head>" + base + "</head>")
      : '<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">' +
        base + "</head><body>" + html + "</body></html>";
  const body = (doc.match(/<body[^>]*>([\s\S]*?)(?:<\/body>|$)/i)?.[1] ?? doc)
    .replace(/<(script|style|template|noscript)\b[^>]*>[\s\S]*?<\/\1>/gi, "")
    .replace(/<[^>]+>/g, "")
    .trim();
  const local = [...doc.matchAll(/<script\b[^>]*\bsrc\s*=\s*["']?(?!https?:|data:|blob:)([^"'\s>]+)/gi)].map((m) => m[1]);
  if (!body && local.length) {
    const note =
      "<style>" + previewFrame.note + "</style>" +
      '<div class="nova-preview-note">' +
      "<b>This page builds itself from its project</b>" +
      "It loads " + local[0].replace(/[<>&"]/g, "") + (local.length > 1 ? " and " + (local.length - 1) + " more" : "") +
      " from its folder, which a preview cannot reach. Run the project and open its address in Browser.</div>";
    doc = /<\/body>/i.test(doc) ? doc.replace(/<\/body>/i, note + "</body>") : doc + note;
  }
  return doc;
}

// The pane an artifact opens in: its page or document under its own title, with its content kept for Copy and Open in
// browser.
export function artifactPanel(a: Data, content: string): import("./api").Panel {
  const shown = previewOf(a, content);
  const name = String(a.title || a.key || "");
  return "html" in shown
    ? { tool: "Browser", name, html: shown.html, source: content }
    : { tool: "Preview", name, markdown: shown.markdown, source: content };
}
// What the preview pane gets for an artifact's content: a page to draw, or
// Markdown for everything that is text. A document of blocks goes as it is:
// the pane draws its blocks (blocks.tsx). Content that is HTML or SVG renders
// live whatever its stored kind says.
export function previewOf(a: Data, content: string): { html: string } | { markdown: string } {
  const head = content.trimStart().slice(0, 200).toLowerCase();
  const type =
    head.startsWith("<!doctype html") || head.startsWith("<html") ? "HTML"
      : head.startsWith("<svg") || (head.startsWith("<?xml") && head.includes("<svg")) ? "SVG"
        : head.startsWith("data:image/") ? "Image"
          : artifactType(a);
  if (type === "HTML") return { html: framedHtml(content) };
  const title = String(a.title || a.key || "").replace(/[<>&"]/g, "");
  const stage = (inner: string) =>
    framedHtml(
      '<style>' + previewFrame.stage + '</style><div class="nova-stage">' + inner + "</div>",
    ).replace("<head>", "<head><title>" + title + "</title>");
  if (type === "SVG" && head.includes("<svg"))
    return { html: stage('<div class="nova-fit">' + content.replace(/<\?xml[^>]*>/i, "") + "</div>") };
  if (type === "Image" && /^data:image\/[\w.+-]+;base64,[\w+/=\s]+$/i.test(content.trim()))
    return { html: stage('<img alt="' + title + '" class="nova-fit" src="' + content.trim() + '">') };
  if (type === "Image") return { markdown: "**" + title + "**\n\n" + codeBlock(content.slice(0, 2000), "") };
  return {
    markdown:
      type === "Markdown"
        ? content
        : type === "Report" || /^\s*\{[\s\S]*"blocks"\s*:\s*\[/.test(content)
          ? content
          : codeBlock(content, type === "Diff" ? "diff" : a.language || ""),
  };
}

function codeBlock(content: string, language: string) {
  const length = Array.from(content.matchAll(/~+/g)).reduce(
    (max, m) => Math.max(max, m[0].length + 1),
    3,
  );
  const fence = "~".repeat(length);
  return (
    fence +
    language.replace(/[^a-z0-9+-]/gi, "") +
    "\n" +
    content +
    "\n" +
    fence
  );
}

function ArtifactThumbnail({ item }: { item: Data }) {
  const kind = artifactType(item);
  const peek: string = item.peek || "";
  if (kind === "SVG" || kind === "Image")
    return (
      <span className="artThumb">
        <Artifact />
        {kind === "SVG" ? "Vector image" : "Image"}
      </span>
    );
  if (kind === "HTML" || kind === "Markdown" || kind === "Report") {
    // The library has a bounded prefix. Never mount a document or load its resources here.
    const text = kind === "HTML"
      ? peek
          .replace(/<(script|style|head)\b[^>]*>[\s\S]*?(?:<\/\1>|$)/gi, "")
          .replace(/<\/(?:h\d|p|div|li|tr)>|<br\s*\/?>/gi, "\n")
          .replace(/<[^>]*(?:>|$)/g, " ")
      : kind === "Report"
        ? Array.from(peek.matchAll(/"(?:title|text)"\s*:\s*"([^"]+)"/g), (m) => m[1]).join("\n")
        : peek.replace(/^#+\s*/gm, "").replace(/\*\*/g, "");
    const [heading, ...lines] = text.split("\n").map((s) => s.trim()).filter(Boolean);
    return (
      <span className="block min-h-28 rounded-(--r-sm) bg-[var(--bg)] p-3">
        <b className="block truncate text-(color:--t1)">{heading || item.title}</b>
        <span className="block whitespace-pre-line mt-1 text-xs leading-relaxed">
          {lines.join("\n") || item.by}
        </span>
      </span>
    );
  }
  return (
    <code className="block leading-relaxed whitespace-pre-wrap break-all">
      {(peek || item.title).split("\n").slice(0, 9).map((line: string, i: number) => (
        <span className="flex gap-3" key={i}>
          <span className="muted select-none">{i + 1}</span>
          <span className={line.startsWith("+") ? "green" : line.startsWith("-") ? "red" : ""}>
            {line}
          </span>
        </span>
      ))}
    </code>
  );
}

function Artifacts({
  items,
  open,
  go,
}: {
  items: Data[];
  open: PageProps["open"];
  go: PageProps["go"];
}) {
  const [query, search] = useState("");
  const [kind, filter] = useState("All types");
  const [missing, mark] = useState<number>();
  const rows = items.filter(
    (a) =>
      (kind === "All types" || artifactType(a) === kind) &&
      [a.title, a.thread_title, a.by, a.key]
        .join(" ")
        .toLowerCase()
        .includes(query.trim().toLowerCase()),
  );
  async function preview(a: Data) {
    mark(undefined);
    const content = await call("artifact", { id: a.id }).catch(() => null);
    if (content == null || !String(content).trim()) {
      mark(a.id);
      return;
    }
    open(artifactPanel(a, String(content)));
  }
  return (
    <>
      <div className="line">
        <h1>Artifacts</h1>
        <span className="muted">
          {rows.length} of {items.length}
        </span>
      </div>
      <div className="line mb-4">
        <Filter
          value={query}
          set={search}
          placeholder="Search titles, authors and threads"
        />
        <SelectPill
          label="Artifact type"
          options={["All types", ...new Set(items.map(artifactType))]}
          value={kind}
          onChange={filter}
        />
      </div>
      {!rows.length && (
        <section className="group">
          <div className="line">
            <span>
              <Artifact />
              {items.length ? "No matching artifacts" : "No artifacts yet"}
            </span>
          </div>
          <p>
            {items.length
              ? "Try a different title or type."
              : "Pages, reports and pictures from your threads appear here."}
          </p>
        </section>
      )}
      <div
        className="grid gap-3"
        style={{
          gridTemplateColumns: "repeat(auto-fill,minmax(min(100%, 17rem),1fr))",
        }}
      >
        {rows.map((a) => (
          <OutputCard as="section" name={a.title || a.key} file={{ thread: String(a.thread_id), artifact_id: a.id }}
            preview={(path) => path && fileKind(path)
              ? open({ tool: "Preview", thread: String(a.thread_id), name: a.title || a.key, path })
              : preview(a)} key={a.id}
            className="min-w-0 rounded-(--r-card) border border-[var(--line)] overflow-hidden bg-[var(--card18)] hover:border-[var(--line2)]"
          >
            {(trigger) => <>
              <button
                className="w-full flex-col items-stretch! gap-0! text-left p-0! rounded-none!"
                onClick={() => preview(a)}
                aria-label={"Preview " + (a.title || a.key)}
              >
                <span
                  aria-hidden
                  className="block h-24 overflow-hidden bg-[var(--s1)] px-4 pt-3 font-normal"
                  style={{ maskImage: "linear-gradient(currentColor 45%, transparent)" }}
                >
                  <span className="block origin-top-left scale-75 w-4/3">
                    <ArtifactThumbnail item={a} />
                  </span>
                </span>
                <span className="flex items-center gap-2 px-4 py-1">
                  <b className="truncate text-(color:--t1)" title={a.title || a.key}>
                    {a.title || a.key}
                  </b>
                  <span className="ml-auto" />
                  <Badge>{artifactType(a)}</Badge>
                </span>
              </button>
              {missing === a.id && <p role="status" className="px-4 text-xs">Preview unavailable</p>}
              <div className="flex items-center gap-2 pl-2 pr-4 pb-3 text-xs">
                <button
                  className="min-w-0 font-normal! text-(color:--quiet)!"
                  title={a.thread_title || "Source thread"}
                  onClick={() => go("Thread", String(a.thread_id))}
                >
                  <MessageSquare />
                  <span className="truncate">{a.thread_title || "Source thread"}</span>
                </button>
                <span className="muted ml-auto">v{a.version}</span>
                <Stamp at={a.at} />
                {trigger}
              </div>
            </>}
          </OutputCard>
        ))}
      </div>
    </>
  );
}

function History({
  memory,
  audit,
  go,
}: {
  memory: Data;
  audit: Data[];
  go: PageProps["go"];
}) {
  const [query, search] = useState("");
  const [kind, filter] = useState("All");
  const matches = (...parts: string[]) =>
    parts.join(" ").toLowerCase().includes(query.trim().toLowerCase());
  const notes = memory.notes.filter((n: Data) =>
    matches(n.key, n.body, n.scope, n.source_agent, n.kind),
  );
  const docs = memory.docs.filter((d: Data) =>
    matches(d.title, d.who, d.preview, d.kind),
  );
  const approvals = audit.filter((a) =>
    matches(a.label, a.thread, a.agent, a.decision || "Pending"),
  );
  const groups = ["Notes", "Documents", "Approvals"];
  return (
    <>
      <div className="heroes">
        {groups.map((name, i) => (
          <div key={name}>
            {name}
            <strong>{[notes, docs, approvals][i].length}</strong>
          </div>
        ))}
      </div>
      <div className="line mb-3 flex-wrap">
        <Filter
          value={query}
          set={search}
          placeholder="Search notes, documents and approvals"
        />
        <Segments
          name="History type"
          value={kind}
          options={["All", ...groups]}
          onChange={filter}
        />
      </div>
      {groups.map((title, i) => {
        if (kind !== "All" && kind !== title) return null;
        const count = [notes, docs, approvals][i].length;
        return (
          <section key={title} className="group">
            <div className="line">
              <b>{title}</b>
              <span className="muted">{count}</span>
            </div>
            {!count && (
              <p>
                {query
                  ? "No matching " + title.toLowerCase() + "."
                  : [
                      "Notes saved by your Pilots appear here.",
                      "Published documents appear here.",
                      "Requests and your decisions appear here.",
                    ][i]}
              </p>
            )}
            {i === 0 &&
              notes.map((n: Data) => (
                <details key={n.id} className="border-t border-[var(--line)]">
                  <summary className="flex items-center gap-3">
                    <Badge>
                      {n.pinned && <Pin />}
                      {label(n.kind || n.scope.split(":")[0])}
                    </Badge>
                    <span className="truncate grow">{n.key}</span>
                    <span className="muted text-xs">
                      {label(n.source_agent)}
                    </span>
                    <Stamp at={n.updated_at} />
                    <ChevronRight />
                  </summary>
                  <p className="mt-2 whitespace-pre-wrap break-words">
                    {n.body}
                  </p>
                </details>
              ))}
            {i === 1 &&
              docs.map((d: Data) => (
                <button
                  key={d.id}
                  className="wide"
                  disabled={!d.thread_id}
                  onClick={() => go("Thread", String(d.thread_id))}
                >
                  <Badge>{artifactType(d)}</Badge>
                  <span className="grow min-w-0">
                    <span className="block truncate">{d.title}</span>
                    <small className="muted block truncate">
                      {d.who} {d.preview}
                    </small>
                  </span>
                  <Stamp at={d.edited_at} />
                </button>
              ))}
            {i === 2 &&
              approvals.map((a, j) => (
                <button
                  className="wide"
                  key={a.thread_id + "-" + j}
                  onClick={() => go("Thread", String(a.thread_id))}
                >
                  <Badge>
                    <span
                      className={
                        !a.decision
                          ? "NeedsYou"
                          : a.decision === "deny"
                            ? "red"
                            : "green"
                      }
                    >
                      {label((a.decision || "Pending").replaceAll("_", " "))}
                    </span>
                  </Badge>
                  <span className="min-w-0 grow">
                    <span className="block truncate">{a.label}</span>
                    <small className="block muted truncate">
                      {a.thread} / {label(a.agent)}
                    </small>
                  </span>
                  <Stamp at={a.at} />
                  <ChevronRight />
                </button>
              ))}
          </section>
        );
      })}
    </>
  );
}

type Grant = { id: string; name: string; on: boolean; flip: () => void };
// Who may use a connector, one step at a time: a summary line, then Agents
// open first and Pilots folded under their own heading.
export function WhoHasAccess({
  name,
  open,
  toggle,
  agents,
  pilots,
  error,
  ready,
}: {
  name: string;
  open: boolean;
  toggle: () => void;
  agents: Grant[];
  pilots: Grant[];
  error?: string;
  ready: boolean;
}) {
  const [folded, fold] = useState<Record<string, boolean>>({ Pilots: true });
  const count = (rows: Grant[]) => rows.filter((r) => r.on).length + " of " + rows.length;
  const groups: [string, Grant[]][] = [["Agents", agents], ...(pilots.length ? [["Pilots", pilots] as [string, Grant[]]] : [])];
  return (
    <div className="access">
      <button type="button" className="accessSummary" aria-expanded={open} onClick={toggle}>
        <span>Who has access</span>
        <span className="muted truncate">
          {agents.length ? count(agents) + " agents" : "Agents"}
          {pilots.length ? ", " + count(pilots) + " Pilots" : ""}
        </span>
        <ChevronDown className="ml-auto" />
      </button>
      {open && (
        <div className="accessBody">
          {error && <p role="alert">{error}</p>}
          {groups.map(([title, rows]) => {
            const shut = !!folded[title];
            return (
              <div key={title} className="accessGroup">
                <button
                  type="button"
                  className="accessHead"
                  aria-expanded={!shut}
                  onClick={() => fold({ ...folded, [title]: !shut })}
                >
                  <ChevronRight />
                  <b>{title}</b>
                  <span className="muted">{count(rows)}</span>
                </button>
                {!shut && (
                  <div className="accessRows">
                    {rows.map((r) => (
                      <div className="line" key={r.id}>
                        <span className="truncate">
                          {title === "Pilots" && <Bot id={r.id} size={20} />}
                          {r.name}
                        </span>
                        <Toggle name={name + " for " + r.name} checked={r.on} change={r.flip} />
                      </div>
                    ))}
                    {!rows.length && !error && <p>{ready ? "No agents installed" : "Loading agents"}</p>}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

// A service an agent brings (Gmail, Drive, Calendar, Slack): Nova saves which agent it comes through and opens that
// agent's connectors, where the person adds it. With no agent, an MCP server of their own is the way.
type Through = { agent: string; url: string };
export function throughButton({ loading, current, through }: { loading: boolean; current?: string; through?: Through }) {
  if (through) return { label: "Done", disabled: false };
  if (loading) return { label: "Finding your agents…", disabled: true };
  return current ? { label: "Continue with " + label(current), disabled: false } : { label: "Continue", disabled: true };
}
export function ThroughAgent({ name, providers, loading, failed, current, pick, through, instead }: {
  name: string;
  providers: string[];
  loading: boolean;
  failed: boolean;
  current?: string;
  pick: (agent: string) => void;
  through?: Through;
  instead: () => void;
}) {
  if (through) {
    const agent = label(through.agent);
    return (
      <>
        <p className="my-3">
          Add {name} in {agent}’s connectors, on the page that just opened. It shows here as connected once {agent} has
          it.
        </p>
        <button type="button" className="pill justify-self-start" onClick={() => window.nova.openExternal(through.url)}>
          Open {agent}’s connectors
        </button>
      </>
    );
  }
  return (
    <>
      <p className="my-3">
        {name} reaches your Pilots through an agent you already use. Pick it, then add {name} in its connectors.
      </p>
      {providers.length > 0 && (
        <div className="line">
          Provider
          <SelectPill label="Provider" value={current || ""}
            options={providers.map((value) => ({ value, label: label(value) }))} onChange={pick} />
        </div>
      )}
      {!loading && !providers.length && (
        <p>{failed ? "Couldn’t list your agents." : "Install Claude Code, Codex or Antigravity to bring " + name + "."}</p>
      )}
      <button type="button" className="justify-self-start" onClick={instead}>
        Set up an MCP server instead
      </button>
    </>
  );
}

// GitHub connects on Nova's own GitHub sign-in (GitHub's device flow), so nobody has to make or paste a token. A token
// of one's own stays one disclosure away.
type Code = Pick<GitHubCode, "user_code" | "verification_uri">;
export function githubButton({ signedIn, typed }: { signedIn?: boolean; typed?: boolean }) {
  if (typed) return "Connect";
  return signedIn ? "Connect with GitHub" : "Sign in with GitHub";
}
export function GitHubSetup({ signedIn, code, credential, type }: {
  signedIn?: boolean;
  code?: Code;
  credential?: React.Ref<HTMLInputElement>;
  type?: (typed: boolean) => void;
}) {
  if (code) {
    return (
      <>
        <p className="my-3">Paste this code on GitHub. Nova connects once you approve.</p>
        <div className="connectActions">
          <code className="connectCode">{code.user_code}</code>
          <button type="button" className="sq solid" onClick={async () => {
            await navigator.clipboard.writeText(code.user_code).catch(() => {});
            await window.nova.openExternal(code.verification_uri);
          }}><Copy />Copy code and open GitHub</button>
        </div>
      </>
    );
  }
  return (
    <>
      <p className="my-3">
        {signedIn
          ? "Connects with your GitHub sign-in."
          : "Sign in to GitHub in your browser. No token to create or paste."}
      </p>
      <details className="tokenInstead">
        <summary>Use an access token instead</summary>
        <label>
          Access token
          <input type="password" ref={credential} autoComplete="off"
            onInput={(e) => type?.(!!e.currentTarget.value.trim())} />
        </label>
        <p>Nova stores access tokens in the OS credential store.</p>
      </details>
    </>
  );
}
// One GitHub sign-in from its start. Stopping it (Cancel, closing the drawer, leaving the page) closes its code at
// once, and nothing connects after.
export type GitHubRun = { stopped: boolean; stop: () => void };
export function githubRun(ask = rpc): GitHubRun {
  const run = {
    stopped: false,
    stop() {
      if (run.stopped) return;
      run.stopped = true;
      void ask("github_sign_in_cancel").catch(() => {});
    },
  };
  return run;
}
// The drawer closes when idle, and while it waits on GitHub (closing stops that sign-in); not mid-call otherwise.
export const canClose = (busy: boolean, waiting: boolean) => !busy || waiting;
// A typed token connects as it is; otherwise sign in first when there is no GitHub sign-in yet, showing its code.
// `null` when the run was stopped: a code that came back after the stop is closed, never shown.
export async function connectGitHub(
  token: string | undefined,
  show: (code: GitHubCode) => void,
  run: GitHubRun,
  ask = rpc,
) {
  if (!token) {
    const code = await ask("github_sign_in_start");
    if (code && run.stopped) {
      await ask("github_sign_in_cancel").catch(() => false);
      return null;
    }
    if (code) {
      show(code);
      await ask("github_sign_in_wait");
    }
  }
  if (run.stopped) return null;
  return ask("connect", { id: "github", token });
}

const McpInspector = lazy(() => import("./mcp_inspector").then((m) => ({ default: m.McpInspector })));
const loadRoutines = () => import("./routines");
const RoutinesPage = lazy(() => loadRoutines().then((m) => ({ default: m.RoutinesPage })));
const RoutineEditor = lazy(() => loadRoutines().then((m) => ({ default: m.RoutineEditor })));
const PilotRoutine = lazy(() => loadRoutines().then((m) => ({ default: m.PilotRoutine })));
const AddServer = lazy(() => import("./connector_sheets").then((m) => ({ default: m.AddServer })));
const ImportServers = lazy(() => import("./connector_sheets").then((m) => ({ default: m.ImportServers })));
const ShowCommand = lazy(() => import("./connector_sheets").then((m) => ({ default: m.ShowCommand })));

type Status = { tone: "ok" | "ask" | "err" | "off" | "idle"; text: string; act?: "retry" | "sign_in" | "turn_on" };

/** What an installed server's row says, from what its server last answered, and the one thing to do about it. A
 * server that works but no agent has is off; one that never answered can be checked. */
export function serverStatus(c: Data, state?: { answer: string; error?: string | null }): Status {
  // How it starts is kept in the credential store; without it nothing starts.
  if (c.keychain) return { tone: "err", text: c.keychain };
  switch (state?.answer) {
    case "broken":
      return { tone: "err", text: state.error || "Its server did not answer.", act: "retry" };
    case "needs_sign_in":
      if (c.kind !== "http")
        return { tone: "ask", text: "A value it needs is not in the credential store. Remove it and add it again." };
      // Sign-in needs https: a server on plain http is added again with the header it wants.
      return /^http:\/\//i.test(c.host || "")
        ? { tone: "ask", text: "Needs a header. Remove it and add it again with the header it wants." }
        : { tone: "ask", text: "Needs sign-in", act: "sign_in" };
    case "ok": {
      const on = !!c.all_agents || [c.providers, c.teammates].some((m) => Object.values(m || {}).some(Boolean));
      if (!on) return { tone: "off", text: "Off for every agent", act: "turn_on" };
      const n = c.tool_count ?? 0;
      return { tone: "ok", text: "Connected, " + n + (n === 1 ? " tool" : " tools") };
    }
    default:
      return { tone: "idle", text: "Not checked yet", act: "retry" };
  }
}

export function Connectors({
  tools,
  pilots,
  refresh,
}: {
  tools: Data;
  pilots: Pilot[];
  refresh: () => void;
}) {
  const [row, select] = useState<Data>();
  const [busy, working] = useState(false);
  const [error, report] = useState("");
  const [sheet, openSheet] = useState<{ add?: string; import?: true }>();
  const [checking, check] = useState("");
  const [waiting, wait] = useState("");
  const [said, say] = useState<Record<string, string>>({});
  const [agent, pick] = useState("");
  const [signing, sign] = useState("");
  const [through, went] = useState<Through>();
  const [inspecting, inspect] = useState<{ id: string; name: string }>();
  const [code, show] = useState<GitHubCode>();
  const [typed, type] = useState(false);
  const signIn = useRef<GitHubRun>(undefined);
  const credential = useRef<HTMLInputElement>(null);
  const known = row?.known;
  const via = ["gmail", "drive", "calendar", "slack"].includes(known?.id);
  const github = known?.id === "github";
  const agents = useQuery<string[]>(via ? "tools_agents" : "");
  const signedIn = useQuery<boolean>(github ? "github_signed_in" : "");
  const installed: Data[] = tools.installed.filter((c: Data) => !c.plugin);
  const catalog: Data[] = tools.catalog;
  const models = useQuery<{ providers: Provider[] }>(
    installed.length ? "models" : "",
  );
  const [expanded, expand] = useState("");
  const installedIds = new Set(installed.map((c) => c.id));
  const services = catalog.filter(
    (c) => !installedIds.has(c.connector) && c.state !== "connected",
  );
  const external = catalog.filter(
    (c) => !installedIds.has(c.connector) && c.state === "connected",
  );
  const providers = agents.data || [];
  const current = agent || providers[0];
  async function checkLocal(entry: Data) {
    if (busy) return;
    working(true);
    report("");
    try {
      const id = entry.connector || (await rpc("connect", { id: entry.known.id })).id;
      await rpc("connector_test", { id });
    } catch {
      report("Couldn’t check Local Firecrawl. Start the local MCP server and try again.");
    } finally {
      working(false);
      refresh();
    }
  }
  // A row's own Retry or Sign in: its answer lands on the row (a failure in words under its state), never a toast.
  async function rowDo(id: string, act: "retry" | "sign_in") {
    say((s) => ({ ...s, [id]: "" }));
    (act === "retry" ? check : wait)(id);
    try {
      if (act === "retry") await rpc("connector_test", { id });
      else await rpc("connector_sign_in", { id });
    } catch (e) {
      say((s) => ({ ...s, [id]: (act === "sign_in" ? "Sign-in did not start: " : "") + reason(e) }));
    } finally {
      (act === "retry" ? check : wait)("");
      refresh();
    }
  }
  function setup(item?: Data) {
    if (busy) return;
    // A server of the person's own (no catalogue entry) is added on its own sheet.
    if (item && !item.known) return openSheet({ add: item.name || "" });
    select(item);
    pick("");
    went(undefined);
    type(false);
    report("");
  }
  function close() {
    if (!canClose(busy, !!code)) return;
    signIn.current?.stop();
    show(undefined);
    select(undefined);
  }
  // Leaving the page ends a GitHub sign-in still waiting on GitHub.
  useEffect(() => () => signIn.current?.stop(), []);
  useEffect(() => {
    if (!row) return;
    const escape = (e: KeyboardEvent) => {
      if (e.key === "Escape") close();
    };
    window.addEventListener("keydown", escape);
    return () => window.removeEventListener("keydown", escape);
  }, [row, busy, code]);
  async function submit(e: React.FormEvent<HTMLFormElement>) {
    e.preventDefault();
    if (busy) return;
    working(true);
    report("");
    let run: GitHubRun | undefined;
    try {
      if (!known) return;
      if (via) {
        if (through) return select(undefined);
        const { url } = await call("tools_through_pick", { service: known.id, agent: current });
        went({ agent: current, url });
        void window.nova.openExternal(url);
        return;
      } else if (github) {
        run = signIn.current = githubRun();
        if (!(await connectGitHub(credential.current?.value.trim() || undefined, show, run))) return;
      } else if (row?.connector && known.auth !== "token" && !credential.current?.value) {
        sign(row.connector);
        await rpc("connector_sign_in", { id: row.connector });
      } else {
        const c = await call("connect", {
          id: known.id,
          token: credential.current?.value || undefined,
        });
        if (known.auth !== "token") {
          sign(c.id);
          await call("connector_sign_in", { id: c.id });
        }
      }
      // Its row says it is connected: no notice.
      select(undefined);
    } catch (err) {
      report(
        via
            ? "Couldn’t save this provider."
            : github
              ? run?.stopped ? "" : "Couldn’t connect GitHub. " + reason(err)
              : "Connection failed. Check your sign-in and try again.",
      );
    } finally {
      if (signIn.current === run) signIn.current = undefined;
      show(undefined);
      sign("");
      if (credential.current) credential.current.value = "";
      working(false);
      refresh();
    }
  }
  return (
    <>
      <div className="line">
        <h1>Connectors</h1>
        <span className="flex gap-2">
          <button className="sq row" onClick={() => openSheet({ import: true })}>
            Import
          </button>
          <button className="sq row" onClick={() => setup({})}>
            <Plus />
            Add server
          </button>
        </span>
      </div>
      {!row && error && <p role="alert">{error}</p>}
      {(installed.length > 0 || external.length > 0) && <h3>Installed</h3>}
      {installed.map((c) => {
        const entry = catalog.find((row) => row.connector === c.id);
        const local = entry?.known.auth === "local";
        const enabled = (id: string) =>
          c.providers[id] ?? c.all_agents ?? false;
        const access = (id: string, on: boolean) =>
          rpc("switch", { id: c.id, provider: id, enabled: !on }).then(refresh);
        const open = expanded === c.id;
        // A server of the person's own says what it last answered, with the one thing to do about it.
        const status = entry ? undefined : serverStatus(c, tools.states?.[c.id]);
        const act = status?.act;
        const where = c.kind === "http" ? c.host : c.program;
        return (
          <section key={c.id} className="group">
            <div className="line flex-wrap">
              <span className="grow min-w-0">
                <ServiceLogo name={entry?.known.logo || c.name} />
                <span className="min-w-0">
                  <b>{c.name}</b>
                  {status ? (
                    <>
                      <p className="serverAddress truncate">{where}</p>
                      {!c.keychain && (
                        <Suspense fallback={null}>
                          <ShowCommand lineClass="serverAddress" ask={() => rpc("connector_launch", { id: c.id })} />
                        </Suspense>
                      )}
                      <p>
                        {checking === c.id ? (
                          <span className="serverStatus" data-tone="busy"><Ring /> Checking</span>
                        ) : waiting === c.id ? (
                          <span className="serverStatus" data-tone="ask">Waiting for sign-in in your browser</span>
                        ) : (
                          <span className="serverStatus" data-tone={status.tone}>{status.text}</span>
                        )}
                      </p>
                      {said[c.id] && (
                        <p role="alert">
                          <span className="red">{said[c.id]}</span>
                        </p>
                      )}
                    </>
                  ) : (
                    <p>
                      {local ? entry.known.url : c.kind === "http" ? "HTTP" : "Local command"}
                      {c.tool_count != null && " / " + c.tool_count + " tools"}
                      {local ? (entry.state === "connected" && c.tool_count > 0
                        ? " / Ready"
                        : " / Start the local MCP server and check again") : entry?.why && " / " + entry.why}
                    </p>
                  )}
                </span>
              </span>
              {local ? (
                <button disabled={busy} onClick={() => checkLocal(entry)}>Check again</button>
              ) : entry && entry.state !== "connected" ? (
                <button onClick={() => setup(entry)}>
                  {entry.state === "broken" ? "Reconnect" : "Sign in"}
                </button>
              ) : waiting === c.id ? (
                <button onClick={() => rpc("connector_sign_in_cancel", { id: c.id })}>Cancel sign-in</button>
              ) : act && (
                <button
                  disabled={!!checking || !!waiting}
                  onClick={() =>
                    act === "turn_on" ? expand(c.id) : rowDo(c.id, act)
                  }
                >
                  {act === "turn_on"
                    ? "Turn on"
                    : act === "sign_in"
                      ? "Sign in"
                      : status.tone === "idle"
                          ? "Check"
                          : "Retry"}
                </button>
              )}
              <button aria-label={"Inspect " + c.name} onClick={() => inspect({ id: c.id, name: c.name })}>
                Inspect
              </button>
              <button onClick={() => rpc("remove", { id: c.id }).then(refresh)}>
                Remove
              </button>
            </div>
            <WhoHasAccess
              name={c.name}
              open={open}
              toggle={() => expand(open ? "" : c.id)}
              agents={(models.data?.providers || []).map((p) => ({
                id: p.id,
                name: p.name,
                on: enabled(p.id),
                flip: () => access(p.id, enabled(p.id)),
              }))}
              pilots={pilots.map((p) => {
                const on = c.teammates[p.id] ?? enabled(p.agent);
                return { id: p.id, name: p.name, on, flip: () => access("teammate:" + p.id, on) };
              })}
              error={models.error}
              ready={!!models.data}
            />
          </section>
        );
      })}
      {external.map((c) => (
        <div key={c.known.id} className="line toolRow">
          <span>
            <ServiceLogo name={c.known.logo || c.known.id} />
            {c.known.name}
          </span>
          <Badge>
            <Check />
            {c.brought_by ? "Via " + label(c.brought_by) : "Connected"}
          </Badge>
        </div>
      ))}
      <h3>Services</h3>
      {services.map((c) => (
        <div key={c.known.id} className="line toolRow">
          <span>
            <ServiceLogo name={c.known.logo || c.known.id} />
            <span>
              <b>{c.known.name}</b>
              <p>{c.known.does}</p>
              {c.known.auth === "local" && <p>Run firecrawl-mcp at {c.known.url} with your self-hosted API. No key needed.</p>}
            </span>
          </span>
          <button
            className="pill justify-center min-w-24"
            disabled={busy}
            onClick={() => c.known.auth === "local" ? checkLocal(c) : setup(c)}
          >
            {c.state === "needs_sign_in"
              ? "Sign in"
              : c.state === "broken"
                ? "Reconnect"
                : "Connect"}
          </button>
        </div>
      ))}
      {["Figma", "Sentry"]
        .filter(
          (name) =>
            ![...installed, ...catalog.map((c) => c.known)].some(
              (c) => c.name.toLowerCase() === name.toLowerCase(),
            ),
        )
        .map((name) => (
          <div className="line toolRow" key={name}>
            <span>
              <ServiceLogo name={name} />
              <span>
                <b>{name}</b>
                <p>
                  {name === "Figma"
                    ? "Use frames and components as design context."
                    : "Investigate issues and stack traces."}
                </p>
              </span>
            </span>
            <button
              className="pill justify-center min-w-24"
              onClick={() => setup({ name })}
            >
              Set up MCP
            </button>
          </div>
        ))}
      {inspecting && (
        <Suspense fallback={null}>
          <McpInspector connector={inspecting} close={() => inspect(undefined)} />
        </Suspense>
      )}
      {sheet && (
        <Suspense fallback={null}>
          {sheet.import ? (
            <ImportServers
              close={() => openSheet(undefined)}
              // What came in shows as rows in the list: no notice.
              imported={() => {
                openSheet(undefined);
                refresh();
              }}
            />
          ) : (
            <AddServer
              name={sheet.add || ""}
              taken={tools.installed.map((c: Data) => c.name)}
              close={() => openSheet(undefined)}
              // The new server shows as a row in the list: no notice.
              added={() => {
                openSheet(undefined);
                refresh();
              }}
            />
          )}
        </Suspense>
      )}
      {row?.known && (
        <div
          className="mask"
          style={{ justifyItems: "end" }}
          onMouseDown={(e) => {
            if (e.target === e.currentTarget) close();
          }}
        >
          <form
            className="dialog enter h-full! max-h-full! rounded-none!"
            onSubmit={submit}
            aria-label="Connector setup"
            role="dialog"
            aria-modal="true"
          >
            <div className="line">
              <span>
                <ServiceLogo name={known?.logo || row.name || ""} />
                <h2>{"Connect " + known.name}</h2>
              </span>
              <button
                type="button"
                disabled={!canClose(busy, !!code)}
                title="Close setup"
                onClick={close}
              >
                <X />
              </button>
            </div>
            <p className="mt-4">{known.does}</p>
            {via ? (
              <ThroughAgent name={known.name} providers={providers} loading={!agents.data && !agents.error}
                failed={!!agents.error} current={current} pick={pick} through={through}
                instead={() => setup({ name: known.name })} />
            ) : github ? (
              <GitHubSetup signedIn={signedIn.data} code={code} credential={credential} type={type} />
            ) : known.auth === "token" ? (
              <>
                <label>
                  Access token
                  <input
                    type="password"
                    ref={credential}
                    autoComplete="off"
                    autoFocus
                    required
                  />
                </label>
                <p>Nova stores access tokens in the OS credential store.</p>
              </>
            ) : (
              <p className="my-3">
                Continue in your browser to authorize {known.name}.
              </p>
            )}
            {error && (
              <p className="red" role="status">
                {error}
              </p>
            )}
            <div className="flex items-center gap-3 mt-6">
              {!code && (() => {
                const next = via
                  ? throughButton({ loading: !agents.data && !agents.error, current, through })
                  : github
                    ? { label: githubButton({ signedIn: signedIn.data, typed }), disabled: false }
                    : { label: "Connect", disabled: false };
                return (
                  <button className="primary" disabled={busy || next.disabled}>
                    {busy ? "Working…" : next.label}
                  </button>
                );
              })()}
              {code && (
                <button
                  type="button"
                  onClick={() => {
                    signIn.current?.stop();
                    show(undefined);
                  }}
                >
                  Cancel sign-in
                </button>
              )}
              {signing && (
                <button
                  type="button"
                  onClick={() =>
                    call("connector_sign_in_cancel", { id: signing })
                  }
                >
                  Cancel sign-in
                </button>
              )}
            </div>
          </form>
        </div>
      )}
    </>
  );
}

function MessageButton() {
  return (
    <button
      className="primary"
      onClick={() =>
        document
          .querySelector<HTMLTextAreaElement>(".composer textarea")
          ?.focus()
      }
    >
      <MessageSquare /> Message
    </button>
  );
}

function ChannelDetails({
  channel,
  project,
  edit,
  home,
  refresh,
  rev,
  form,
  more,
  onContextMenu,
}: PageProps & { onContextMenu: React.MouseEventHandler; channel: Data; more?: React.ReactNode }) {
  const chat_id: string = channel.id;
  const members = useQuery<ChatMember[]>("chat_members", { chat_id }, rev);
  const invites = useQuery<ChatInvite[]>("chat_invites", { chat_id }, rev);
  const roster = members.data || [];
  const available = home.pilots.filter(
    (p) => !roster.some((m) => m.id === "mate:" + p.id || m.pilot?.id === p.id),
  );
  const [assigned, assign] = useState("");
  const [running, run] = useState("");
  const [error, fail] = useState("");
  const target = home.pilots.find((p) => p.id === assigned) ||
    home.pilots.find((p) => !available.includes(p)) || home.pilots[0];
  const roles = [
    "lead",
    "coding",
    "review",
    "research",
    "watch",
    "design",
    "image",
  ].map((value) => ({ value, label: label(value) }));
  return (
    <>
      <div className="profile" onContextMenu={onContextMenu}>
        <ChannelTile />
        <div className="min-w-0 grow">
          <h1 className="break-words">{channel.title}</h1>
          <p>Channel / {channel.topic || "General"}</p>
        </div>
        <div className="actions">
          <MessageButton />
          <button className="pill" onClick={() => form("Rename channel")}>
            Rename
          </button>
        </div>
        {more}
      </div>
      {target && (
        <button
          className="pill mb-3"
          disabled={!!running}
          onClick={() => form("Delegate task")}
        >
          {running ? <Ring /> : <BotIcon />}
          {running ? running + " is working" : "Delegate task"}
        </button>
      )}
      {error && <p role="alert">{error}</p>}
      {edit === "Delegate task" && target && (
        <ActionDialog
          title="Delegate task"
          confirm="Delegate"
          close={() => form("")}
          submit={async ({ task }) => {
            if (!task.trim()) throw Error("Enter a task.");
            fail("");
            run(target.name);
            // Close the dialog on dispatch so the channel can show the live reply.
            void rpc("post", {
              thread: chat_id.slice(1),
              project,
              text: "@" + target.name + " " + task.trim(),
            })
              .catch((err) => fail(reason(err)))
              .finally(() => {
                run("");
                refresh();
              });
          }}
        >
          <label>
            Pilot
            <SelectPill
              label="Pilot"
              options={home.pilots.map((p) => ({ value: p.id, label: p.name }))}
              value={target.id}
              onChange={assign}
            />
          </label>
          <label>
            Task for #{channel.title}
            <textarea autoFocus name="task" required />
          </label>
          {available.includes(target) && <p>{target.name} will join this channel.</p>}
        </ActionDialog>
      )}
      <div className="line">
        <b>Members ({roster.length})</b>
        <button className="pill" onClick={() => form("Invite person")}>
          <Plus />
          Invite
        </button>
      </div>
      {members.error && <p>Couldn’t load channel members.</p>}
      {roster.map((m) => (
        <div key={m.id} className="line border-b border-[var(--line)] py-2">
          <span className="min-w-0">
            {m.kind === "agent" ? (
              <Bot id={m.pilot?.id || m.id.replace(/^mate:/, "")} />
            ) : (
              <MessageSquare />
            )}
            <span className="truncate">
              {m.name}
              {m.agent && (
                <small className="block muted">{label(m.agent)}</small>
              )}
            </span>
          </span>
          {m.kind === "agent" && (
            <SelectPill
              label={m.name + " role"}
              value={m.role || ""}
              options={[{ value: "", label: "Auto" }, ...roles]}
              onChange={(role) =>
                rpc("chat_set_role", {
                  chat_id,
                  member_id: m.id,
                  role: role || null,
                }).then(refresh)
              }
            />
          )}
        </div>
      ))}
      {invites.data?.map((i) => (
        <div key={i.member_id} className="line">
          <span>
            {i.name}
            <small className="muted">Invited</small>
          </span>
          <button
            onClick={() =>
              rpc("chat_invite_cancel", {
                chat_id,
                member_id: i.member_id,
              }).then(refresh)
            }
          >
            Cancel
          </button>
        </div>
      ))}
      <h3>Add Pilots</h3>
      {members.data &&
        available.map((p) => (
          <button
            className="wide pilotLink"
            key={p.id}
            onClick={async () => {
              await rpc("chat_add_teammate", { chat_id, teammate_id: p.id });
              refresh();
            }}
          >
            <Bot id={p.id} />
            <span className="min-w-0 truncate">
              {p.name}
              <small className="truncate">{p.role || label(p.agent)}</small>
            </span>
            <Plus className="ml-auto" />
          </button>
        ))}
      {members.data && !available.length && (
        <p>
          {home.pilots.length
            ? "All workspace Pilots are here."
            : "No workspace Pilots yet."}
        </p>
      )}
      <button className="pill mt-4" onClick={() => form("Create Pilot")}>
        <Plus />
        Create Pilot
      </button>
    </>
  );
}

function PilotState({ state = "idle" }: { state?: string }) {
  const running = [
    "thinking",
    "working",
    "reading",
    "writing",
    "searching",
    "handing_off",
  ].includes(state);
  return (
    <span
      className={
        "inline-flex items-center gap-2 text-xs " +
        (state === "waiting"
          ? "NeedsYou"
          : state === "error"
            ? "red"
            : running || state === "paused"
              ? "muted"
              : "green")
      }
    >
      {running ? (
        <Ring />
      ) : (
        <i className="dot" style={{ background: "currentColor" }} />
      )}
      {running ? <Shimmer text="Working" /> : state === "waiting" ? "Needs you" : label(state)}
    </span>
  );
}

function StarterTeam({
  refresh,
  go,
  home,
}: Pick<PageProps, "refresh" | "go" | "home">) {
  const packs = useQuery<Data[]>("team_packs");
  const [busy, setBusy] = useState("");
  const [report, setReport] = useState<Data>();
  const [error, fail] = useState("");
  async function install(pack_id: string) {
    setBusy(pack_id);
    fail("");
    try {
      setReport(await rpc("team_pack_install", { pack_id, person: "me" }));
      refresh();
    } catch (err) {
      fail(reason(err));
    } finally {
      setBusy("");
    }
  }
  return (
    <>
      <div className="line mt-6">
        <h2>Starter Team</h2>
        <span className="muted">Pilot packs</span>
      </div>
      {(error || packs.error) && <p role="alert">{error || packs.error}</p>}
      <div className="grid lg:grid-cols-2 gap-3 mt-2">
        {packs.data?.map((pack) => {
          const installed = pack.team_file.pilots.every((p: Data) =>
            home.pilots.some((a) => a.name === p.name),
          );
          return (
            <section key={pack.id} className="group my-0! flex flex-col">
              <div className="line">
                <span>
                  <Package />
                  {pack.name}
                </span>
                <button
                  className="pill shrink-0"
                  disabled={!!busy || installed}
                  onClick={() => install(pack.id)}
                >
                  {busy === pack.id
                    ? "Adding…"
                    : installed
                      ? "Added"
                      : "Add pack"}
                </button>
              </div>
              <p>{pack.description}</p>
              <div className="flex flex-wrap gap-2 mt-3">
                {pack.team_file.pilots.map((p: Data) => (
                  <span
                    key={p.name}
                    className="flex items-center gap-1 text-xs"
                    title={p.role}
                  >
                    <Bot id={p.name.toLowerCase()} />
                    {p.name}
                  </span>
                ))}
              </div>
              <small className="muted mt-3">Routines start paused</small>
            </section>
          );
        })}
      </div>
      {report && (
        <div className="line" role="status">
          {report.imported_pilots.length} Pilots added
          {Object.keys(report.missing_connectors).length > 0 && (
            <button className="pill" onClick={() => go("Connectors")}>
              Set up missing connectors <ChevronRight />
            </button>
          )}
        </div>
      )}
    </>
  );
}

// One pill for a Pilot's model and effort, in its details and its editor.
function ModelEffort({
  provider,
  providers,
  model,
  effort,
  change,
  disabled,
}: {
  provider?: Provider;
  providers?: Provider[];
  model?: string;
  effort?: string;
  change: (choice: { model: string; effort?: string }, provider: Provider) => void;
  disabled?: boolean;
}) {
  const trigger = useRef<HTMLButtonElement>(null);
  const [at, show] = useState<Point>();
  const current = modelOf(provider, model);
  const levels = current?.efforts || [];
  const level = effort && levels.includes(effort) ? effort : current?.recommended || levels[0];
  return (
    <>
      <button
        ref={trigger}
        type="button"
        className="pill modelEffort"
        aria-label="Model and effort"
        aria-expanded={!!at}
        data-trigger
        disabled={disabled || !(providers?.length ?? provider?.models.length)}
        onClick={() => show(at ? undefined : under(trigger.current!))}
      >
        <b className="truncate">{provider ? modelLabel(current) || model || "Default model" : "Select model"}</b>
        {level && <span className="meLevel">{effortName(levels, level)}</span>}
        <ChevronDown className="muted size-3!" />
      </button>
      {at && (providers ? (
        <ModelPicker
          provider={provider} providers={providers} model={current} effort={level || ""}
          at={at} close={() => show(undefined)}
          selectModel={(p, m, e) => change(modelChoice(m, e), p)}
        />
      ) : provider && (
        <ModelEffortMenu
          provider={provider}
          model={current}
          effort={level}
          at={at}
          className="modelEffortMenu"
          close={() => show(undefined)}
          change={(choice, done) => {
            change(choice, provider);
            if (done) show(undefined);
          }}
        />
      ))}
    </>
  );
}

function PilotSettings({ pilot, provider, providers, refresh }: {
  pilot: Pilot;
  provider?: Provider;
  providers: Provider[];
  refresh: () => void;
}) {
  const pick = usePilotChoice(pilot, provider, refresh);
  const [error, fail] = useState("");
  return (
    <div className="min-w-0 flex flex-col items-end">
      <ModelEffort
        provider={pick.provider}
        providers={providers}
        model={pick.model}
        effort={pick.effort}
        disabled={pick.saving}
        change={(choice, p) => {
          fail("");
          void pick.change(choice, p).catch(err => fail(reason(err)));
        }}
      />
      {error && <small role="alert">{error}</small>}
    </div>
  );
}

// The folder a Pilot's DM works in, as one row: its name, its whole path on hover, Change, and Clear back to the default.
// Only a DM that cannot be read asks to choose one.
export function PilotFolder({ pilot, draft, change, refresh, rev }: {
  pilot: Pilot;
  draft?: string | null;
  change?: (path: string | null) => void;
  refresh?: () => void;
  rev?: number;
}) {
  const dm = useQuery("dm", { id: pilot.id }, rev);
  // Undefined until the DM is read; null is the default folder.
  const path: string | null | undefined = draft === undefined ? (dm.data ? dm.data.project ?? null : undefined) : draft;
  const [saving, setSaving] = useState(false);
  const [error, fail] = useState("");
  async function pick(clear: boolean) {
    setSaving(true);
    fail("");
    try {
      const project = clear ? null : await window.nova.folder(false);
      if (project === undefined) return;
      if (change) change(project);
      else {
        await rpc("pilot", { id: pilot.id, draft: pilot, project });
        refresh?.();
      }
    } catch (err) {
      fail(reason(err));
    } finally {
      setSaving(false);
    }
  }
  return (
    <div className="pilotFolder">
      <span>Project folder</span>
      {path === undefined && dm.error ? (
        <button type="button" className="pill" disabled={saving} onClick={() => pick(false)}>
          Choose project folder
        </button>
      ) : (
        <div className="folderRow" aria-busy={path === undefined || undefined}>
          <FolderOpen />
          {path === undefined ? <span className="folderName" /> : (
            <span className="folderName" title={path ?? pilotFolderName(null)}>
              <b className="truncate">{pilotFolderName(path)}</b>
              <small className={path ? "truncate path" : "truncate"}>{path ?? "Default"}</small>
            </span>
          )}
          {path !== undefined && (
            <button type="button" aria-label="Change project folder" disabled={saving} onClick={() => pick(false)}>
              Change
            </button>
          )}
          {path && (
            <button type="button" aria-label="Clear project folder" title="Back to the default folder" disabled={saving} onClick={() => pick(true)}>
              Clear
            </button>
          )}
        </div>
      )}
      {(error || dm.error) && <small role="alert">{error || dm.error}</small>}
    </div>
  );
}

const accessOptions = [
  { value: "", label: "Default" },
  { value: "read_only", label: "Read-only" },
  { value: "ask_first", label: "Supervised" },
  { value: "act_then_tell", label: "Act then tell" },
  { value: "full_autonomy", label: "Full autonomy" },
];

// Make or change a Pilot on one sheet with a live card beside it. A new Pilot
// takes three short steps (a name, a job, a model); editing shows all three.
function PilotSheet({
  pilot,
  hidden,
  machines,
  providers,
  provider,
  model,
  space,
  page,
  refresh,
  form,
  messagePilot,
}: Pick<PageProps, "providers" | "hidden" | "machines" | "provider" | "model" | "page" | "refresh" | "form" | "messagePilot"> & {
  pilot?: Pilot;
  space?: Data;
}) {
  const editing = !!pilot;
  const [permission, allow] = useState<string>((pilot as Data)?.permission || "");
  const [mark, customizeMark] = useState<Data | undefined>((pilot as Data)?.mark);
  const [step, next] = useState(0);
  const [name, setName] = useState(pilot?.name || "");
  const [role, setRole] = useState(pilot?.role || "");
  const available = pilotProviders(providers, machines, hidden);
  const [choice, choose] = useState<{ agent: string; model?: string; effort?: string }>();
  const selected = choice || pilot || { agent: provider, model, effort: undefined };
  const seat = available.find(p => p.id === selected.agent)
    || (editing ? assignedProvider(providers, selected.agent, hidden) : available[0]);
  const agent = seat?.id || "";
  const [folder, bind] = useState<string | null>();
  const [busy, working] = useState(false);
  const [error, fail] = useState("");
  const handle = pilot?.id || handleOf(name);
  const steps = ["Name", "Identity", "Model"];
  const last = editing || step === steps.length - 1;
  const ready = editing ? !!name.trim() && !!seat : [!!name.trim(), true, !!seat][step];
  const current = editing ? modelOf(seat, selected.model)
    : modelOf(seat, agent === selected.agent ? selected.model : undefined) || modelOf(seat);
  const levels = current?.efforts || [];
  const level = selected.effort && levels.includes(selected.effort) ? selected.effort : current?.recommended || levels[0];
  const shows = (i: number) => editing || step === i;
  async function submit(e: React.FormEvent) {
    e.preventDefault();
    if (busy || !ready) return;
    if (!last) {
      next(step + 1);
      return;
    }
    working(true);
    fail("");
    try {
      const saved = await rpc("pilot", {
        id: pilot?.id,
        space: pilot ? undefined : space?.id,
        project: folder,
        draft: {
          ...pilot,
          agent: pilot && !choice ? pilot.agent : agent,
          model: pilot && !choice ? pilot.model : current?.id,
          effort: pilot && !choice ? pilot.effort : level,
          name: name.trim(), role: role.trim(), mark,
        },
      });
      if (pilot) {
        const patch = profilePatch(pilot, permission);
        if (Object.keys(patch).length) await rpc("pilot_set", { id: pilot.id, pilot: patch });
      }
      form("");
      refresh();
      if (!editing && page !== "Routines") await messagePilot(saved.id);
    } catch (err) {
      fail(reason(err));
    } finally {
      working(false);
    }
  }
  return (
    <div
      className="mask"
      onMouseDown={(e) => {
        if (!busy && e.target === e.currentTarget) form("");
      }}
    >
      <form
        className="dialog enter pilotSheet"
        role="dialog"
        aria-label={editing ? "Edit Pilot" : "New Pilot"}
        aria-modal="true"
        onSubmit={submit}
      >
        <div className="pilotEditor">
          <div className="sheetMain" key={step}>
            <div className="line">
              <h2>{editing ? "Edit " + pilot!.name : "New Pilot"}</h2>
              <button type="button" title="Close" disabled={busy} onClick={() => form("")}>
                <X />
              </button>
            </div>
            {!editing && (
              <ol className="stepper" aria-label={"Step " + (step + 1) + " of 3"}>
                {steps.map((t, i) => (
                  <li key={t} aria-current={i === step ? "step" : undefined} data-done={i < step || undefined}>
                    {t}
                  </li>
                ))}
              </ol>
            )}
            {shows(0) && (
              <fieldset className="sheetStep">
                <legend>Name it</legend>
                <input
                  autoFocus
                  required
                  maxLength={32}
                  aria-label="Pilot name"
                  placeholder="Scout"
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                />
                <small className="muted">
                  {handle
                    ? "People call it @" + handle + " in any channel."
                    : "One word reads best: people call a Pilot by its first word."}
                </small>
                <PilotLook id={handle || "pilot"} mark={mark} change={customizeMark} />
              </fieldset>
            )}
            {shows(1) && (
              <fieldset className="sheetStep">
                <legend>Give it a job</legend>
                <small className="muted">Describe its identity, scope and when to ask for help.</small>
                <div className="chips" role="group" aria-label="Role presets">
                  {roles.map((r) => (
                    <button
                      type="button"
                      key={r.name}
                      aria-pressed={role === r.role}
                      title={r.role}
                      onClick={() => {
                        setRole(r.role);
                        if (!name.trim()) setName(r.name);
                      }}
                    >
                      {r.name}
                    </button>
                  ))}
                </div>
                <textarea
                  autoFocus={!editing}
                  rows={editing ? 4 : 6}
                  maxLength={2000}
                  aria-label="Identity and scope"
                  placeholder="Reviews diffs and flags real bugs to fix"
                  value={role}
                  onChange={(e) => setRole(e.target.value)}
                />
                {role.length >= 1800 && <small className="muted roleCount">{role.length} of 2000</small>}
              </fieldset>
            )}
            {shows(2) && (
              <fieldset className="sheetStep">
                <legend>Pick its model</legend>
                <div className="flex items-center gap-2 flex-wrap">
                  {seat || available.length ? (
                    <ModelEffort provider={seat} providers={available} model={current?.id || selected.model} effort={level}
                      change={(pick, p) => choose({ ...pick, agent: p.id })} disabled={busy} />
                  ) : <small>Connect a provider on this computer to choose a model.</small>}
                </div>
                {pilot && <>
                  <label className="pilotAccess">Pilot access
                    <SelectPill label="Pilot access" value={permission} onChange={allow}
                      options={accessOptions.filter(o => o.value || !(pilot as Data).permission)} />
                  </label>
                  {permission === "full_autonomy" && permission !== (pilot as Data).permission &&
                    <small>Runs without asking and removes tool limits.</small>}
                  {!(pilot as Data).device && (
                    <PilotFolder pilot={pilot} draft={folder} change={bind} />
                  )}
                </>}
              </fieldset>
            )}
            {error && (
              <p role="alert" className="red">
                {error}
              </p>
            )}
          </div>
          <div className="dialogFoot">
            <button type="button" disabled={busy} onClick={() => (step && !editing ? next(step - 1) : form(""))}>
              {step && !editing ? "Back" : "Cancel"}
            </button>
            <button className="primary" disabled={busy || !ready}>
              {busy ? "Saving…" : !last ? "Continue" : editing ? "Save" : "Create Pilot"}
            </button>
          </div>
        </div>
        <aside className="pilotPreview" aria-label="Preview">
          <Bot id={handle || "pilot"} mark={mark} state="idle" size={88} />
          <b className="truncate">{name.trim() || "New Pilot"}</b>
          <span>{role.trim() || "Its job shows here"}</span>
          <dl>
            <dt>Runs on</dt>
            <dd>{seat?.name || (editing && selected.agent) || "Pick a provider"}</dd>
            <dt>Model</dt>
            <dd>{modelLabel(current) || (editing && selected.model) || "Default"}</dd>
            <dt>Effort</dt>
            <dd>{level ? effortName(levels, level) : "Default"}</dd>
          </dl>
        </aside>
      </form>
    </div>
  );
}

// Rename, clear or delete a Pilot, and rename or retopic a channel: one short
// question each, for the right-click and "..." menus.
function RosterDialog({
  edit,
  pilot,
  channel,
  close,
  refresh,
  go,
  open,
}: {
  edit: string;
  pilot?: Pilot;
  channel?: Data;
  close: () => void;
  refresh: () => void;
  go: PageProps["go"];
  open?: string;
}) {
  if (pilot && edit === "Rename Pilot")
    return (
      <ActionDialog
        title="Rename Pilot"
        confirm="Rename"
        close={close}
        submit={async ({ name }) => {
          if (!String(name).trim()) throw Error("Enter a name.");
          await rpc("pilot", { id: pilot.id, draft: { ...pilot, name: String(name).trim() } });
          refresh();
        }}
      >
        <label>
          Name
          <input name="name" autoFocus required maxLength={32} defaultValue={pilot.name} />
        </label>
        <small className="muted">It keeps its handle, @{pilot.id}.</small>
      </ActionDialog>
    );
  if (pilot && edit === "Reset Pilot")
    return (
      <ActionDialog
        title="Clear memory"
        confirm="Clear memory"
        tone="danger"
        close={close}
        submit={async () => {
          await rpc("teammate_memory_clear", { id: pilot.id });
          refresh();
        }}
      >
        <p>{pilot.name} forgets what it has learned and starts fresh. Its name, job, model and routine stay.</p>
      </ActionDialog>
    );
  if (pilot && edit === "Delete Pilot")
    return (
      <ActionDialog
        title="Delete Pilot"
        confirm="Delete Pilot"
        tone="danger"
        close={close}
        submit={async () => {
          if (!(await rpc("teammate_remove", { id: pilot.id }))) throw Error(pilot.name + " is already gone.");
          if (open === pilot.id) go("Activity");
          refresh();
        }}
      >
        <p>Delete {pilot.name}? Its memory and routine go with it. Threads it worked in stay.</p>
      </ActionDialog>
    );
  if (channel && (edit === "Rename channel" || edit === "Edit channel")) {
    const topic = edit === "Edit channel";
    return (
      <ActionDialog
        title={topic ? "Edit topic" : "Rename channel"}
        confirm="Save"
        close={close}
        submit={async ({ value }) => {
          const text = String(value).trim();
          if (topic) await rpc("chat_set_topic", { chat_id: channel.id, topic: text });
          else {
            if (!text) throw Error("Enter a name.");
            await rpc("chat_rename", { chat_id: channel.id, title: text });
          }
          refresh();
        }}
      >
        <label>
          {topic ? "What #" + channel.title + " is for" : "Channel name"}
          <input name="value" autoFocus required={!topic} defaultValue={topic ? channel.topic : channel.title} />
        </label>
      </ActionDialog>
    );
  }
  return null;
}

function WorkspaceFlow({
  edit,
  form,
  home,
  pilot,
  space,
  project,
  go,
  refresh,
  selectSpace,
}: PageProps & { space?: Data }) {
  const [step, next] = useState(0);
  const [name, setName] = useState<string>(edit === "Rename workspace" ? space?.name || "" : "");
  const [selected, pick] = useState(pilot?.id || "");
  const [busy, working] = useState(false);
  const [error, fail] = useState("");
  const newChannel = edit === "New channel";
  const newWorkspace = edit === "New workspace";
  const choices = [
    ["New Pilot", "Set up a private assistant", BotIcon],
    ["New channel", "Bring people and Pilots together", Hash],
    ["New workspace", "Create a named workspace", Plus],
    ["Invite person", "Invite someone to a channel", MessageSquare],
  ] as const;
  const fields = [
    <label key="name">
      {newChannel ? "Channel name" : "Workspace name"}
      <input
        autoFocus
        required
        pattern=".*\S.*"
        value={name || ""}
        onChange={(e) => setName(e.target.value)}
      />
    </label>,
    ...(newChannel && home.pilots.length
      ? [
          <label key="pilot">
            Add a Pilot
            <SelectPill
              label="Pilot"
              value={selected}
              onChange={pick}
              options={[
                { value: "", label: "No Pilot" },
                ...home.pilots.map((p) => ({ value: p.id, label: p.name })),
              ]}
            />
          </label>,
        ]
      : []),
    ...(newWorkspace || newChannel
      ? [
          <section key="review" className="group my-4! p-4!">
            <b className="break-words">{name}</b>
            <p className="break-words">
              {newWorkspace
                  ? "You’ll own this workspace."
                  : home.pilots.find((p) => p.id === selected)?.name ||
                    "No Pilot"}
            </p>
          </section>,
        ]
      : []),
  ];
  const last = step === fields.length - 1;
  async function submit(e: React.FormEvent) {
    e.preventDefault();
    if (busy) return;
    if (!last) {
      next(step + 1);
      return;
    }
    working(true);
    fail("");
    try {
      if (newChannel) {
        const tid = await rpc("channel", {
          name: name.trim(),
          project,
          pilot: selected || undefined,
        });
        go("Thread", tid);
      } else {
        const saved = await rpc("workspace", {
          id: newWorkspace ? undefined : space?.id,
          name: name.trim(),
        });
        selectSpace(saved.id);
        if (newWorkspace) go("Activity");
      }
      refresh();
      form("");
    } catch (err) {
      fail(reason(err));
    } finally {
      working(false);
    }
  }
  return (
    <div
      className="mask"
      onMouseDown={(e) => {
        if (!busy && e.target === e.currentTarget) form("");
      }}
    >
      <form
        className="dialog enter"
        role="dialog"
        aria-label={edit}
        aria-modal="true"
        onSubmit={submit}
      >
        <div className="line mb-4">
          <h2>{edit === "New" ? "New in Workspace" : edit}</h2>
          <button
            type="button"
            title="Close"
            disabled={busy}
            onClick={() => form("")}
          >
            <X />
          </button>
        </div>
        {edit === "New" ? (
          choices.map(([key, detail, Icon]) => (
            <button
              type="button"
              key={key}
              className="wide py-3! text-left"
              onClick={() => form(key)}
            >
              <Icon />
              <span className="grow">
                <b>{key.replace(/ (\w)/, (m) => m.toUpperCase())}</b>
                <small className="block muted">{detail}</small>
              </span>
              <ChevronRight />
            </button>
          ))
        ) : (
          <>
            {fields.length > 1 && (
              <small className="muted">
                Step {step + 1} of {fields.length}
              </small>
            )}
            {fields[step]}
            {error && (
              <p role="alert" className="red">
                {error}
              </p>
            )}
            <div className="dialogFoot">
              <button
                type="button"
                disabled={busy}
                onClick={() => (step ? next(step - 1) : form(""))}
              >
                {step ? "Back" : "Cancel"}
              </button>
              <button key={step} autoFocus={last && newWorkspace} className="primary" disabled={busy}>
                {busy
                  ? "Saving…"
                  : !last
                    ? "Continue"
                    : newChannel || newWorkspace
                      ? "Create"
                      : "Save"}
              </button>
            </div>
          </>
        )}
      </form>
    </div>
  );
}

export function ActionDialog({
  title,
  children,
  close,
  confirm,
  solid = false,
  submit,
  disabled,
  tone,
  className = "",
}: {
  title: string;
  children: React.ReactNode;
  close: () => void;
  confirm: string;
  solid?: boolean;
  submit: (data: Data) => Promise<void>;
  disabled?: boolean;
  tone?: "danger";
  className?: string;
}) {
  const [busy, working] = useState(false);
  const [error, fail] = useState("");
  const cancel = (
    <button type="button" disabled={busy} onClick={close}>
      Cancel
    </button>
  );
  return (
    <div
      className="mask"
      onMouseDown={(e) => {
        if (!busy && e.target === e.currentTarget) close();
      }}
    >
      <form
        className={"dialog enter " + className}
        role="dialog"
        aria-label={title}
        aria-modal="true"
        onSubmit={async (e) => {
          e.preventDefault();
          if (busy || disabled) return;
          working(true);
          fail("");
          try {
            await submit(Object.fromEntries(new FormData(e.currentTarget)));
            close();
          } catch (err) {
            fail(reason(err));
          } finally {
            working(false);
          }
        }}
      >
        <div className="line mb-4">
          <h2>{title}</h2>
          <button type="button" disabled={busy} onClick={close} title="Close">
            <X />
          </button>
        </div>
        {children}
        {error && (
          <p role="alert" className="red">
            {error}
          </p>
        )}
        <div className="dialogFoot">
          {!solid && cancel}
          <button className={(solid ? "sq solid" : "primary") + (tone ? " " + tone : "")} disabled={busy || disabled}>
            {busy ? "Saving…" : confirm}
          </button>
          {solid && cancel}
        </div>
      </form>
    </div>
  );
}

export function Skills({
  items,
  project,
  refresh,
  edit,
  form,
}: Pick<PageProps, "project" | "refresh" | "edit" | "form"> & {
  items: Skill[];
}) {
  const [filter, set] = useState("All");
  const [query, search] = useState("");
  const [skill, select] = useState<Skill>();
  const [installing, install] = useState("");
  const [problem, report] = useState("");
  async function installBuiltin(dir: string) {
    install(dir);
    report("");
    try {
      await rpc("skills_import", { source: "sequence", scope: "user", dir, project });
      refresh();
    } catch {
      report("Couldn’t install " + dir + " in your personal skills.");
    } finally {
      install("");
    }
  }
  const [scope, pick] = useState(project ? "project" : "user");
  const spec = { scope: skill?.scope || "", dir: skill?.dir || "", project };
  const content = useQuery<string>(
    edit === "Edit skill" ? "skill_text" : "",
    spec,
  );
  const shown = items.filter(
    (a) =>
      (filter === "All" ||
        (filter === "Built in"
          ? a.scope === "sequence"
          : a.scope !== "sequence" && a.enabled === (filter === "Enabled"))) &&
      (a.name + " " + a.description)
        .toLowerCase()
        .includes(query.trim().toLowerCase()),
  );
  function show(action: string, a?: Skill) {
    select(a);
    form(action);
  }
  return (
    <>
      <div className="line">
        <h2>Skills</h2>
        <button className="primary" onClick={() => show("New skill")}>
          <Plus />
          New skill
        </button>
      </div>
      <div className="line flex-wrap">
        <Filter value={query} set={search} placeholder="Search skills" />
        <Segments
          name="Skills"
          options={["All", "Enabled", "Disabled", "Built in"]}
          value={filter}
          onChange={set}
        />
      </div>
      {problem && <p role="alert">{problem}</p>}
      {!shown.length && <p>No matching skills.</p>}
      {shown.map((a) => (
        <div key={a.scope + "/" + a.dir} className="line toolRow min-h-13!">
          <span className="min-w-0">
            <Code2 />
            <span className="min-w-0">
              <span className="flex items-center gap-2">
                <b className="truncate font-medium!" title={a.name}>{a.name}</b>
                <small className="muted">
                  {a.scope === "sequence"
                    ? "Built in"
                    : a.scope === "user"
                      ? "Personal"
                      : "Project"}
                </small>
              </span>
              <p className="truncate" title={a.description}>{a.description}</p>
            </span>
          </span>
          {a.scope === "sequence" && !items.some((s) => s.scope === "user" && s.dir === a.dir) && (
            <button disabled={!!installing} onClick={() => installBuiltin(a.dir)}>
              {installing === a.dir ? "Installing..." : "Install"}
            </button>
          )}
          {a.scope !== "sequence" && (
            <div className="flex gap-2 items-center shrink-0">
              <button onClick={() => show("Edit skill", a)}>Edit</button>
              <button onClick={() => show("Remove skill", a)}>Remove</button>
              <Toggle
                name={a.name}
                checked={a.enabled}
                change={() =>
                  rpc("skill_set_enabled", {
                    scope: a.scope,
                    dir: a.dir,
                    project,
                    enabled: !a.enabled,
                  }).then(refresh)
                }
              />
            </div>
          )}
        </div>
      ))}
      {edit && (
        <ActionDialog
          key={edit}
          title={edit}
          close={() => form("")}
          disabled={edit === "Edit skill" && content.data === undefined}
          confirm={
            edit === "Remove skill"
              ? "Remove"
              : edit === "New skill"
                ? "Create"
                : "Save"
          }
          submit={async (data) => {
            if (edit === "New skill")
              await rpc("skill_create", {
                name: data.name,
                description: data.description,
                scope,
                project,
              });
            else if (edit === "Remove skill") await rpc("skill_remove", spec);
            else
              await rpc("skill_save", {
                ...spec,
                previous: content.data!,
                text: data.text,
              });
            refresh();
          }}
        >
          {edit === "New skill" ? (
            <>
              <label>
                Name
                <input autoFocus name="name" required />
              </label>
              <label>
                When should agents use it?
                <textarea name="description" required />
              </label>
              <label>
                Location
                <SelectPill
                  label="Location"
                  value={scope}
                  onChange={pick}
                  options={[
                    ...(project
                      ? [{ value: "project", label: "Project" }]
                      : []),
                    { value: "user", label: "Personal" },
                  ]}
                />
              </label>
            </>
          ) : edit === "Remove skill" ? (
            <p>Delete {skill?.name} and all files in its skill folder?</p>
          ) : content.error ? (
            <p role="alert">{content.error}</p>
          ) : content.data === undefined ? (
            <p>Loading…</p>
          ) : (
            <label>
              {skill?.name} / SKILL.md
              <textarea
                autoFocus
                className="min-h-64 font-mono!"
                name="text"
                required
                defaultValue={content.data}
              />
            </label>
          )}
        </ActionDialog>
      )}
    </>
  );
}

type Target = { pilot?: string; channel?: string };
// What a Pilot's or a channel's menu offers, right-click and "..." alike.
function RosterItems({ target, home, act }: { target: Target; home: Home; act: (action: string, ref: Target) => void }) {
  const p = home.pilots.find((x) => x.id === target.pilot);
  const c = home.channels.find((x) => x.id === target.channel);
  if (p)
    return (
      <>
        <div className="menu-h">{p.name}</div>
        <Item icon={MessageSquare} label="Message" onClick={() => act("Message", target)} />
        <Item icon={PenLine} label="Rename" onClick={() => act("Rename Pilot", target)} />
        <Item icon={Settings2} label="Edit" hint="Job, model and effort" onClick={() => act("Edit Pilot", target)} />
        <Item icon={Clock} label={p.routine ? "Edit routine" : "Add routine"} onClick={() => act(p.routine ? "Edit routine" : "Add routine", target)} />
        <Item icon={Plug} label="Connectors" hint="What it may use" onClick={() => act("Connectors", target)} />
        <i className="menu-sep" />
        <Item icon={Reset} label="Clear memory" hint="Starts fresh, keeps the Pilot" onClick={() => act("Reset Pilot", target)} />
        <Item icon={X} label="Delete Pilot" tone="danger" onClick={() => act("Delete Pilot", target)} />
      </>
    );
  if (c)
    return (
      <>
        <div className="menu-h">#{c.title}</div>
        <Item icon={Hash} label="Open" onClick={() => act("Open", target)} />
        <Item icon={PenLine} label="Rename" onClick={() => act("Rename channel", target)} />
        <Item icon={Settings2} label="Edit topic" onClick={() => act("Edit channel", target)} />
      </>
    );
  return <div className="menu-h">Gone</div>;
}

export function Station(props: PageProps) {
  const {
    page,
    home,
    rev,
    go,
    project,
    refresh,
    provider,
    model,
    usage,
    machines,
  } = props;
  const { compact, visible, edit, form, messagePilot, activity, open } = props;
  const { spaceId, selectSpace } = props;
  const { channel } = props;
  // Every mark of a Pilot, in any list, moves while it works.
  useEffect(() => syncPilots(activity?.status), [activity]);
  // One right-click and "..." menu for every Pilot and channel row, and the
  // row its dialog acts on.
  const menus = useFloating<Target>();
  const [target, aim] = useState<Target>({});
  // A long roster gets a search field, ranked by cmdk's command score.
  const [who, findPilot] = useState("");
  const searchable = home.pilots.length >= SEARCH_FROM;
  useScore(searchable);
  const pilots = rank(home.pilots, searchable ? who : "", (p) => [p.name, p.id, p.role || "", label(p.agent)]);
  useEffect(() => {
    menus.close();
    if (!edit) aim({});
  }, [edit, channel?.id, props.pilot?.id]);
  const aimed = {
    pilot: home.pilots.find((p) => p.id === (props.rosterTarget || target.pilot)),
    channel: home.channels.find((c) => c.id === target.channel),
  };
  function act(action: string, ref: Target) {
    menus.close();
    if (action === "Message") return void messagePilot(ref.pilot!);
    if (action === "Open") return go("Thread", ref.channel!.slice(1));
    if (action === "Connectors") return go("Connectors");
    aim(ref);
    if (action.endsWith("routine")) setRoutineId(ref.pilot || "");
    form(action);
  }
  const menuOn = (ref: Target) => ({
    onContextMenu: (e: React.MouseEvent<HTMLElement>) => {
      e.preventDefault();
      e.stopPropagation();
      menus.show(ref, pointOf(e));
    },
  });
  const moreFor = (ref: Target, name: string) => (
    <button
      type="button"
      className="rowMore"
      title={name + " options"}
      aria-label={name + " options"}
      aria-haspopup="menu"
      aria-expanded={!!menus.open && menus.open.item.pilot === ref.pilot && menus.open.item.channel === ref.channel}
      data-trigger
      onClick={(e) =>
        menus.open?.item.pilot === ref.pilot && menus.open?.item.channel === ref.channel
          ? menus.close()
          : menus.show(ref, under(e.currentTarget))
      }
    >
      <Ellipsis />
    </button>
  );
  const [routineId, setRoutineId] = useState("");
  const [pluginNote, setPluginNote] = useState("");
  const [review, inspect] = useState<Data>();
  const pilot = props.pilot || home.pilots[0];
  const memory = useQuery<MemorySnapshot>(page === "Memory & Audit" ? "memory" : "", {}, rev);
  const audit = useQuery<Data[]>(
    page === "Memory & Audit" ? "audit" : "",
    {},
    rev,
  );
  const skills = useQuery<Skill[]>(
    page === "Skills" ? "skills" : "",
    { project },
    rev,
  );
  const artifacts = useQuery<Data[]>(
    page === "Artifacts" ? "artifacts" : "",
    {},
    rev,
  );
  const plugins = useQuery<Plugin[]>(
    page === "Plugins" ? "plugins" : "",
    {},
    rev,
  );
  const tools = useQuery(page === "Connectors" ? "tools" : "", {}, rev);
  const prs = useQuery(page === "PRs" ? "prs" : "", {}, rev);
  const space = home.spaces.find((s) => s.id === spaceId) || home.spaces[0];
  const outputs: Data[] = activity?.outputs[pilot?.id] || [];
  const status = activity?.status.find((r: Data) => r.id === pilot?.id);
  function active(r: Data) {
    return (
      <button
        className="wide"
        key={r.id || r.thread_id + "-" + r.title}
        disabled={!r.thread_id}
        onClick={() => go("Thread", String(r.thread_id))}
      >
        <Activity />
        <span className="min-w-0 truncate">
          {r.title || r.note || r.task || label(r.status || "Working")}
        </span>
        {r.status && <small className="muted ml-auto">{label(r.status)}</small>}
        <ChevronRight className="ml-auto" />
      </button>
    );
  }
  function editRoutine(action: string, p?: Pilot) {
    setRoutineId(p?.id || "");
    form(action);
  }
  return (
    <>
      {(!compact || visible) && (
        <div
          className={compact ? "scroll inspector" : "scroll"}
          style={compact ? { flexBasis: "clamp(16rem,36%,24rem)" } : undefined}
        >
          <div className="station enter">
            {(center.includes(page) || customize.includes(page)) && (
              <div className="stationHead">
                <h1>
                  {center.includes(page) ? "Command Center" : "Customize"}
                </h1>
                <div className="tabs">
                  {(center.includes(page) ? center : customize).map((t) => (
                    <button
                      key={t}
                      aria-pressed={t === page}
                      onClick={() => go(t)}
                    >
                      {t}
                    </button>
                  ))}
                </div>
              </div>
            )}
            {tools.error ||
              (prs.error &&
                "Couldn’t load pull requests. Check your GitHub CLI connection.") ||
              memory.error ||
              audit.error ||
              skills.error ||
              artifacts.error ||
              plugins.error}
            {page === "Control" && (
              <Control home={home} machines={machines} jobs={props.jobs} activity={activity} go={go}
                refresh={refresh} rev={rev} usage={usage} projectOf={props.projectOf} menuOn={menuOn} moreFor={moreFor} />
            )}
            {page === "Artifacts" && artifacts.data && (
              <Artifacts items={artifacts.data} go={go} open={open} />
            )}
            {page === "Memory & Audit" && memory.data && audit.data && (
              <>
                <MemoryHealth memory={memory.data} refresh={refresh} />
                <History memory={memory.data} audit={audit.data} go={go} />
              </>
            )}
            {page === "Skills" && skills.data && (
              <Skills {...props} items={skills.data} />
            )}
            {page === "Usage" && <Usage usage={usage} refresh={refresh} selection={props.selection} />}
            {!compact && ["Activity", "Pilots"].includes(page) && (
              <div className="roster">
                <div className="rosterHead">
                  {home.spaces.length > 1 ? (
                    <SelectPill
                      label="Workspace"
                      value={space.id}
                      options={home.spaces.map((s) => ({
                        value: s.id,
                        label: s.name,
                      }))}
                      onChange={selectSpace}
                    />
                  ) : (
                    <h1>{space?.name || "Workspace"}</h1>
                  )}
                  <span className="grow" />
                  <button onClick={() => form("Rename workspace")}>
                    <PenLine />
                    Rename
                  </button>
                  <button className="primary" onClick={() => form("New")}>
                    <Plus />
                    New
                  </button>
                </div>
                <section className="rosterGroup">
                  <div className="grpH">
                    <b>Pilots</b>
                    <span className="grpN">{home.pilots.length}</span>
                    {searchable && <Filter value={who} set={findPilot} placeholder="Search Pilots" />}
                    <button className="grpAdd" onClick={() => form("Create Pilot")}>
                      <Plus />
                      New Pilot
                    </button>
                  </div>
                  {!home.pilots.length && (
                    <p className="rosterEmpty">A Pilot is an agent with a mark, a job and a model. Make one to start a private conversation.</p>
                  )}
                  {searchable && who.trim() && !pilots.length && (
                    <p className="rosterEmpty">No Pilot matches “{who.trim()}”.</p>
                  )}
                  <div className="pilotGrid">
                    {pilots.map((p) => {
                      const info = activity?.status.find((s: Data) => s.id === p.id);
                      const runs = activity?.usage[p.id]?.runs || 0;
                      return (
                        <div className="pilotTile" key={p.id} {...menuOn({ pilot: p.id })}>
                          <button className="pilotOpen" onClick={() => messagePilot(p.id)}>
                            <Bot id={p.id} size={40} />
                            <span className="min-w-0 grow">
                              <b className="block truncate">{p.name}</b>
                              <small className="block truncate">{info?.task || p.role || label(p.agent)}</small>
                            </span>
                          </button>
                          {moreFor({ pilot: p.id }, p.name)}
                          <div className="pilotMeta">
                            <PilotState state={info?.state} />
                            <span className="truncate">
                              {p.model && p.model !== "default" ? modelName(p.model) : label(p.agent)}
                              {p.effort ? " / " + label(p.effort) : ""}
                            </span>
                            <span className="ml-auto shrink-0">{runs === 1 ? "1 run" : runs + " runs"} this week</span>
                          </div>
                        </div>
                      );
                    })}
                  </div>
                </section>
                <section className="rosterGroup">
                  <div className="grpH">
                    <b>Channels</b>
                    <span className="grpN">{home.channels.length}</span>
                    <button className="grpAdd" onClick={() => form("New channel")}>
                      <Plus />
                      New channel
                    </button>
                  </div>
                  {!home.channels.length && (
                    <p className="rosterEmpty">A channel brings people and Pilots together around one topic.</p>
                  )}
                  {home.channels.map((c) => (
                    <div className="chRow" key={c.id} {...menuOn({ channel: c.id })}>
                      <button className="chOpen" onClick={() => go("Thread", c.id.slice(1))}>
                        <ChannelTile />
                        <span className="min-w-0 grow">
                          <b className="block truncate">{c.title}</b>
                          <small className="block truncate">{c.topic ? label(c.topic) : "General"}</small>
                        </span>
                      </button>
                      {moreFor({ channel: c.id }, `#${c.title}`)}
                    </div>
                  ))}
                </section>
                <StarterTeam refresh={refresh} go={go} home={home} />
              </div>
            )}
            {compact && channel && (
              <ChannelDetails
                {...props}
                channel={channel}
                key={channel.id}
                {...menuOn({ channel: channel.id })}
                more={moreFor({ channel: channel.id }, `#${channel.title}`)}
              />
            )}
            {compact && !channel && props.pilot && (
              <>
                <div className="profile" {...menuOn({ pilot: pilot.id })}>
                  <Bot id={pilot.id} size={40} state={props.live ? "working" : undefined} />
                  <div className="min-w-0 flex-1">
                    <h1 className="break-words">{pilot.name}</h1>
                    <p className="pilotSummary">{pilot.role}</p>
                  </div>
                  {/* These details sit beside the Pilot's own DM, so there is no Message to go to. */}
                  <div className="actions">
                    <button className="pill" onClick={() => act("Edit Pilot", { pilot: pilot.id })}>
                      Edit
                    </button>
                  </div>
                  {moreFor({ pilot: pilot.id }, pilot.name)}
                </div>
                <div className="metrics" style={{ gridTemplateColumns: "auto minmax(0,1fr)" }}>
                  <PilotState state={props.live && status?.state !== "waiting" ? "working" : status?.state} />
                  <PilotSettings
                    key={pilot.id}
                    pilot={pilot}
                    provider={assignedProvider(props.providers, pilot.agent, props.hidden)}
                    providers={pilotProviders(props.providers, machines, props.hidden)}
                    refresh={refresh}
                  />
                </div>
                {!(pilot as Data).device && <PilotFolder key={pilot.id} pilot={pilot} rev={rev} refresh={refresh} />}
                {(pilot as Data).permission && (
                  <p>
                    Pilot access /{" "}
                    {accessOptions.find(o => o.value === (pilot as Data).permission)?.label || (pilot as Data).permission}
                  </p>
                )}
                <h3>Recent outputs ({outputs.length})</h3>
                {outputs.length ? outputs.map(active) : <p>No outputs yet.</p>}
                <h3>Routines</h3>
                <Suspense fallback={null}>
                  <PilotRoutine pilot={pilot} edit={(action) => editRoutine(action, pilot)} refresh={refresh} />
                </Suspense>
              </>
            )}
            {page === "Routines" && (
              <Suspense fallback={null}>
                <RoutinesPage home={home} rev={rev} refresh={refresh} go={go} form={form} project={project} />
              </Suspense>
            )}
            {page === "Machines" && (
              <>
                <div className="line">
                  <h1>Machines</h1>
                  <span className="muted">
                    {machines.filter((m) => m.online).length} of{" "}
                    {machines.length} online
                  </span>
                </div>
                <div className="heroes">
                  <div>
                    Online
                    <strong>
                      {machines.filter((m) => m.online).length} /{" "}
                      {machines.length}
                    </strong>
                  </div>
                  <div>
                    Active threads
                    <strong>
                      {machines.reduce((n, m) => n + m.running.length, 0)}
                    </strong>
                  </div>
                  <div>
                    Queued
                    <strong>
                      {machines.reduce((n, m) => n + m.queued, 0)}
                    </strong>
                  </div>
                </div>
                <ConnectPanel machines={machines} active={active} />
                {!!props.jobs?.jobs.length && <>
                  <h2 className="mt-5">Remote jobs</h2>
                  <RemoteJobs available={!!props.jobs.available} jobs={props.jobs.jobs} />
                </>}
              </>
            )}
            {page === "PRs" && (
              <>
                <div className="line">
                  <h1>Pull requests</h1>
                  <button onClick={refresh}>
                    <RefreshCw />
                    Refresh
                  </button>
                </div>
                {prs.data?.prs.map((r: Data) => {
                  const url =
                    typeof r.url === "string" && /^https:\/\//i.test(r.url)
                      ? r.url
                      : undefined;
                  const panel = { tool: "Browser", url };
                  return (
                    <section className="group flex items-center gap-3" key={r.url}>
                      <GitPullRequest className={r.state === "open" ? "green" : "muted"} />
                      <div className="min-w-0 grow">
                        <div className="flex items-center gap-2 text-xs muted">
                          <span className="truncate">{r.repo}</span>
                          <span>#{r.number}</span>
                          <Badge>
                            <span className={r.state === "open" ? "green" : "muted"}>
                              {label(r.state)}
                            </span>
                          </Badge>
                          {r.additions != null && <span className="green">+{r.additions}</span>}
                          {r.deletions != null && <span className="red">−{r.deletions}</span>}
                        </div>
                        <b className="block truncate my-1" title={r.title}>{r.title}</b>
                        <div className="flex items-center gap-2 text-xs muted">
                          <GitBranch />
                          <code className="truncate" title={r.head + " → " + r.base}>
                            {r.head} → {r.base}
                          </code>
                          {!!r.checks_total && (
                            <span className={r.checks_failed ? "red shrink-0" : "shrink-0"}>
                              {r.checks_failed
                                ? r.checks_failed + " failed"
                                : r.checks_pending
                                  ? r.checks_pending + " pending"
                                  : "Checks passed"}
                            </span>
                          )}
                          <Stamp at={r.updated_at} />
                        </div>
                      </div>
                      <div className="flex shrink-0 flex-col items-end">
                        {url && (
                          <button className="pill" onClick={() => open(panel)}>
                            Open PR <ChevronRight />
                          </button>
                        )}
                        {r.thread_id && (
                          <button className="text-xs" onClick={() => go("Thread", r.thread_id)}>
                            Review thread
                          </button>
                        )}
                      </div>
                    </section>
                  );
                })}
                {prs.data && !prs.data.prs.length && (
                  <section className="group">
                    <div className="line">
                      <span>
                        <GitPullRequest />
                        {!prs.data.folders
                          ? "No projects yet"
                          : prs.data.notes.length === prs.data.folders
                            ? "No repositories available"
                            : "No open pull requests"}
                      </span>
                    </div>
                    {!prs.data.folders && (
                      <p>
                        Add a project with a GitHub remote to see its pull
                        requests.
                      </p>
                    )}
                  </section>
                )}
                {!!prs.data?.notes.length && (
                  <details>
                    <summary className="muted">
                      {prs.data.notes.length}{" "}
                      {prs.data.notes.length === 1 ? "folder" : "folders"}{" "}
                      skipped
                    </summary>
                    {prs.data.notes.map((r: Data) => (
                      <div key={r.folder} className="line text-xs">
                        <span className="truncate">
                          {r.folder.split(/[\\/]/).filter(Boolean).at(-1)}
                        </span>
                        <span className="muted">
                          {/not a git|not a repo|no .*remote/i.test(r.error)
                            ? "No GitHub repository"
                            : /not installed|not found/i.test(r.error)
                              ? "GitHub CLI unavailable"
                              : /sign|auth/i.test(r.error)
                                ? "Sign in to GitHub CLI"
                                : "Couldn’t load pull requests"}
                        </span>
                      </div>
                    ))}
                  </details>
                )}
              </>
            )}
            {page === "Connectors" && tools.data && (
              <Connectors
                tools={tools.data}
                pilots={home.pilots}
                refresh={refresh}
              />
            )}
            {page === "Plugins" && (
              <Plugins
                plugins={plugins.data}
                providers={props.providers}
                provider={provider}
                note={pluginNote}
                refresh={refresh}
                open={(name, p) => {
                  inspect(p);
                  form(name);
                }}
              />
            )}
          </div>
        </div>
      )}
      {menus.open && (
        <Menu label="Options" at={menus.open.at} close={menus.close}>
          <RosterItems target={menus.open.item} home={home} act={act} />
        </Menu>
      )}
      {edit &&
        edit !== "Delegate task" &&
        page !== "Skills" &&
        (edit.endsWith("routine") ? (
          <Suspense fallback={null}>
            <RoutineEditor
              key={edit}
              edit={edit}
              home={home}
              project={project}
              refresh={refresh}
              form={form}
              pilot={home.pilots.find((p) => p.id === routineId)}
            />
          </Suspense>
        ) : edit.endsWith("plugin") && review ? (
          <ActionDialog
            title={edit}
            close={() => form("")}
            confirm={edit === "Review plugin" ? "Install" : "Uninstall"}
            submit={async () => {
              setPluginNote("");
              if (edit === "Review plugin")
                await rpc("install", review.catalog ? { catalog: review.catalog } : { path: review.path });
              else {
                const result = await uninstall_plugin(review.plugin.id);
                if (!result.removed) throw Error("Plugin was not removed.");
                if (result.unremoved_secrets.length)
                  setPluginNote(
                    "Plugin removed. Some credentials could not be cleared.",
                  );
              }
              refresh();
            }}
          >
            {edit === "Review plugin" ? (
              <pre>{JSON.stringify(review, null, 2)}</pre>
            ) : (
              <p>
                Uninstall {review.name || review.id} and remove its access for
                all agents and Pilots?
              </p>
            )}
          </ActionDialog>
        ) : ["Create Pilot", "New Pilot", "Edit Pilot"].includes(edit) ? (
          (edit !== "Edit Pilot" || aimed.pilot || props.pilot) && (
            <PilotSheet
              key={edit + (aimed.pilot?.id || "")}
              {...props}
              space={space}
              pilot={edit === "Edit Pilot" ? aimed.pilot || props.pilot : undefined}
            />
          )
        ) : ["Rename Pilot", "Reset Pilot", "Delete Pilot", "Rename channel", "Edit channel"].includes(edit) ? (
          <RosterDialog
            key={edit}
            edit={edit}
            pilot={aimed.pilot || props.pilot}
            channel={aimed.channel || channel}
            close={() => form("")}
            refresh={refresh}
            go={go}
            open={props.pilot?.id}
          />
        ) : (
          <WorkspaceFlow
            key={edit}
            {...props}
            space={space}
          />
        ))}
    </>
  );
}
export function Toggle({
  checked,
  change,
  name,
}: {
  checked: boolean;
  change: () => void;
  name: string;
}) {
  return (
    <button
      type="button"
      role="switch"
      className="shrink-0 w-9! p-0.5!"
      aria-label={name}
      aria-checked={checked}
      onClick={change}
    >
      <i className="size-4!" style={{ transform: checked ? "translateX(100%)" : undefined }} />
    </button>
  );
}
export function Row({
  title,
  note,
  children,
}: {
  title: string;
  note?: string;
  children: React.ReactNode;
}) {
  return (
    <div className="line">
      <div className="min-w-0 grow break-words">
        {title}
        {note && <p>{note}</p>}
      </div>
      <div className="flex shrink-0 justify-end max-w-1/2 [&>span]:flex [&>span]:items-center [&>span]:gap-2 [&>code]:text-(length:--f11)! [&>code]:text-(color:--t2)">
        {children}
      </div>
    </div>
  );
}
export const NAME_MAX = 64;
// What a name never keeps: control, zero-width and direction-override characters (seq-shell's peers::views::hidden).
const HIDDEN = /[\p{Cc}\u200b-\u200f\u202a-\u202e\u2066-\u2069\ufeff]/gu;
// One line: runs of space become one, the ends are trimmed, and it is cut at NAME_MAX characters. "" clears it.
export const profileName = (raw: string) =>
  Array.from(raw.replace(/\s+/g, " ").replace(HIDDEN, "").trim()).slice(0, NAME_MAX).join("").trim();

const PHOTO_SIZE = 128;
const PHOTO_TYPES = ["image/png", "image/jpeg", "image/webp"];
// Decoding holds the whole picture in memory, so a larger file is refused before it is read.
const PHOTO_FILE_MAX = 16 * 1024 * 1024;
// The chosen file, cropped to its centre square and drawn at 128 px on a canvas that is never shown, then kept at the
// best quality that fits under the cap: WebP first, JPEG where WebP does not fit.
export async function shrinkPhoto(file: Blob): Promise<string> {
  if (!PHOTO_TYPES.includes(file.type)) throw new Error("Choose a PNG, JPEG or WebP picture");
  if (file.size > PHOTO_FILE_MAX) throw new Error("Choose a picture under 16 MB");
  const image = await createImageBitmap(file).catch(() => {
    throw new Error("That picture could not be read");
  });
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = PHOTO_SIZE;
  try {
    const pen = canvas.getContext("2d");
    if (!pen) throw new Error("That picture could not be read");
    const side = Math.min(image.width, image.height);
    pen.imageSmoothingQuality = "high";
    pen.drawImage(image, (image.width - side) / 2, (image.height - side) / 2, side, side, 0, 0, PHOTO_SIZE, PHOTO_SIZE);
  } finally {
    image.close();
  }
  for (const type of ["image/webp", "image/jpeg"])
    for (const quality of [0.86, 0.7, 0.5]) {
      const url = canvas.toDataURL(type, quality);
      if (isPhoto(url)) return url;
    }
  throw new Error("That picture is too large");
}
// A profile as it is saved: a field left empty is left out, so Remove photo and a cleared name both drop their key,
// and a photo is kept only if it is one.
export const savedProfile = ({ name, photo, portrait, art }: Profile): Profile => ({
  ...(name && { name }),
  ...(isPhoto(photo) && { photo }),
  ...(isArt(art) && { art }),
  ...(isPortrait(portrait) && { portrait }),
});
type LiveProfile = { current: { profile: Profile; save: (profile: Profile) => void } };
// Shrinking takes a moment: the photo joins the profile as it is once the photo is ready, so a name saved meanwhile
// stays.
export async function choosePhoto(file: Blob, live: LiveProfile) {
  const photo = await shrinkPhoto(file);
  live.current.save(savedProfile({ ...live.current.profile, photo }));
}
// Settings > General > Profile: the photo and display name the rail and the profile menu show.
export function ProfileFields({ profile = {}, save }: { profile?: Profile; save: (profile: Profile) => void }) {
  const art = profileArt(profile);
  const labels = {
    planet: "Planet", triple: "Triple planets", galaxy: "Galaxy",
    ringed: "Ringed", crescent: "Crescent", comet: "Comet",
    eclipse: "Eclipse", nebula: "Nebula", initial: "Initial",
  };
  const color = isPortrait(profile.portrait) ? profile.portrait : "purple";
  const colorName = (name: string) => name[0].toUpperCase() + name.slice(1);
  const [draft, rename] = useState<string>();
  const [problem, warn] = useState("");
  const pick = useRef<HTMLInputElement>(null);
  const live = useRef({ profile, save });
  useEffect(() => {
    live.current = { profile, save };
  });
  function commit() {
    if (draft === undefined) return;
    const clean = profileName(draft);
    rename(undefined);
    if (clean !== (profile.name || "")) save(savedProfile({ ...profile, name: clean }));
  }
  return (
    <>
      <Row title="Photo" note={problem || "A PNG, JPEG or WebP picture, shown on this computer only"}>
        <span className="profilePhoto">
          <Avatar profile={profile} />
          <input
            ref={pick}
            type="file"
            accept="image/png,image/jpeg,image/webp"
            hidden
            onChange={async (e) => {
              const file = e.currentTarget.files?.[0];
              e.currentTarget.value = "";
              if (!file) return;
              try {
                await choosePhoto(file, live);
                warn("");
              } catch (err) {
                warn(reason(err));
              }
            }}
          />
          <button className="pill" onClick={() => pick.current?.click()}>
            {profile.photo ? "Change photo" : "Upload photo"}
          </button>
          {profile.photo && (
            <button className="pill" onClick={() => save(savedProfile({ ...profile, photo: undefined }))}>
              Remove photo
            </button>
          )}
        </span>
      </Row>
      <Row title="Art style" note={profile.photo ? "Remove the photo or choose an art style to replace it" : "Shown on all your computers"}>
        <div className="segs profileArt" role="group" aria-label="Art style">
          {styles.map((style) => (
            <button
              type="button"
              key={style}
              aria-pressed={!profile.photo && style === art}
              onClick={() => save(savedProfile({ ...profile, photo: undefined, art: style }))}
            >
              <Avatar profile={{ name: profile.name, art: style, portrait: color }} />
              {labels[style]}
            </button>
          ))}
        </div>
      </Row>
      <Row title="Color">
        <div className="segs profileColors" role="group" aria-label="Pixel portrait">
          {colors.map((portrait) => (
            <button
              type="button"
              key={portrait}
              data-portrait={portrait}
              aria-pressed={!profile.photo && portrait === color}
              onClick={() => save(savedProfile({ ...profile, photo: undefined, art, portrait }))}
            >
              {colorName(portrait)}
            </button>
          ))}
        </div>
      </Row>
      <Row title="Display name" note="Shown in the rail, and to friends, rooms and your other computers">
        <input
          className="profileName"
          aria-label="Display name"
          placeholder="Your name"
          value={draft ?? profile.name ?? ""}
          maxLength={NAME_MAX}
          spellCheck={false}
          onChange={(e) => rename(e.target.value)}
          onBlur={commit}
          onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
        />
      </Row>
    </>
  );
}
const sections = {
  General: Settings2,
  Appearance: Palette,
  Providers: Plug,
  "Computers & Mesh": Computer,
  "Phone and computers": Phone,
  Approvals: Shield,
  Pilots: BotIcon,
  Keybinds: Keyboard,
};
// One step of adding a provider: its logo, the name the account will go by, whether its CLI is here and signed in,
// and the way on (sign in, or use the CLI's own account), back to the list or out.
export function ProviderSetup({
  provider,
  probe,
  name,
  rename,
  busy,
  back,
  cancel,
  check,
  connect,
}: {
  provider: Provider;
  probe?: Data;
  name: string;
  rename: (name: string) => void;
  busy: string;
  back: () => void;
  cancel: () => void;
  check: () => void;
  connect: () => void;
}) {
  const canSignIn = !!provider.login?.length;
  const program = provider.bin?.find(bin => !/[\\/]/.test(bin));
  const preview = provider.models.slice(0, 3).map(m => m.label || m.name);
  const signedIn = probe?.auth?.status === "authenticated";
  const who = probe?.auth?.email || probe?.auth?.label;
  const status = !probe
    ? busy ? "Checking " + provider.name + "…" : ""
    : !probe.installed
      ? provider.name + " is not installed on this computer. Install it, then check again."
      : [
          "Installed",
          probe.version,
          signedIn && (who ? "CLI signed in as " + who : "CLI signed in"),
        ].filter(Boolean).join(", ");
  return (
    <>
      <div className="line">
        <span>
          <ProviderLogo id={provider.id} className="size-5" />
          <b>{provider.name}</b>
        </span>
      </div>
      <p className="accountMeta">
        {provider.plan && provider.plan !== provider.name && <span>Provider plan: {provider.plan}</span>}
        {program && <span>CLI: <code>{program}</code></span>}
      </p>
      <p className="py-3">
        {preview.length
          ? (provider.source === "cli" ? "Reported models: " : "Built-in models: ") + preview.join(", ") +
            (provider.models.length > preview.length ? " and " + (provider.models.length - preview.length) + " more" : "")
          : "Nova checks for models after you connect."}
      </p>
      <label className="line">
        Account name
        <input
          aria-label="Account name"
          placeholder={who || provider.name}
          value={name}
          disabled={!!busy}
          onChange={(e) => rename(e.target.value)}
        />
      </label>
      {status && <p role="status" className="py-3">{status}</p>}
      {probe?.message && <p>{probe.message}</p>}
      {probe?.installed && !canSignIn && !signedIn && (
        <p>Sign in with {provider.name} on this computer, then check again.</p>
      )}
      <div className="line mt-4">
        <button disabled={!!busy} onClick={back}>
          Back
        </button>
        <span>
          <button disabled={!!busy} onClick={cancel}>
            Cancel
          </button>
          <button disabled={!!busy} onClick={check}>
            Check again
          </button>
          {probe?.installed && (canSignIn || signedIn) && (
            <button className="sq solid" disabled={!!busy} onClick={connect}>
              {signedIn ? "Use CLI account" : "Sign in"}
            </button>
          )}
        </span>
      </div>
    </>
  );
}

/** Where a provider stands in the list: an account of it can run now, it has accounts but none can, or it has none. */
export function providerState(accounts: Data[]) {
  if (accounts.some((a) => a.sign_in === "signed_in")) return "ready";
  return accounts.length ? "attention" : "none";
}

export const toggleProvider = (open: string, id: string) => (open === id ? "" : id);

export function ProviderCard({
  id,
  name,
  accounts,
  hidden,
  open,
  toggle,
  cli,
  ref,
}: {
  id: string;
  name: string;
  accounts: Data[];
  hidden: boolean;
  open: boolean;
  toggle: () => void;
  cli?: CliUpdate;
  ref?: React.Ref<HTMLButtonElement>;
}) {
  const state = providerState(accounts);
  return (
    <button
      ref={ref}
      type="button"
      className="providerCard"
      aria-expanded={open}
      aria-controls={open ? "provider-panel" : undefined}
      data-provider={id}
      onClick={toggle}
    >
      <ProviderLogo id={id} className="size-5" />
      <b className="truncate">{name}</b>
      <span className="providerStatus">
        {hidden && <span>Hidden</span>}
        {cli?.available && <span>Update available</span>}
        {accounts.length > 1 && <span>{accounts.length + " accounts"}</span>}
        <i className="providerDot" data-state={state} />
        <span>{state === "ready" ? "Signed in" : state === "attention" ? "Needs sign-in" : "No account"}</span>
      </span>
      <ChevronDown className="providerChevron" />
    </button>
  );
}

function ProviderDetail({
  id,
  provider,
  accounts,
  hidden,
  hide,
  close,
  busy,
  run,
  signIn,
  addAccount,
  refresh,
  cli,
  updateCli,
  autoUpdate,
  defaults,
  setDefault,
  accessDefaults,
  discovery,
  retry,
}: {
  accessDefaults?: ProviderAccess;
  discovery?: string;
  retry: () => void;
  id: string;
  provider?: Provider;
  accounts: Data[];
  hidden?: string[];
  hide?: (hidden: string[]) => void;
  close: () => void;
  busy: string;
  run: (label: string, action: () => Promise<void>) => void;
  signIn: (account_id: string) => void;
  addAccount: () => void;
  refresh: () => void;
  cli?: CliUpdate;
  updateCli?: (name: string) => void;
  autoUpdate?: (on: boolean) => void;
  defaults?: Defaults;
  setDefault: (model: string, effort?: string) => void;
}) {
  const [editing, edit] = useState("");
  const [draft, write] = useState("");
  const [removing, confirm] = useState("");
  const [older, showOlder] = useState(false);
  const name = provider?.name || label(id);
  const models = provider?.models || [];
  const list = providerModels(models);
  const access = useQuery<Modes | null>(accessDefaults && provider ? "access" : "", {
    provider: id, model: models[0]?.id || "",
  });
  const mode = currentMode(access.data, accessDefaults?.modes || {}, undefined, provider?.id);
  const shown = !hidden?.includes(id);
  const flip = (key: string) =>
    hide?.(hidden?.includes(key) ? hidden.filter((h) => h !== key) : [...(hidden || []), key]);
  const pick = defaults?.default?.provider === id ? defaults.default : undefined;
  const count = accounts.length === 1 ? "account" : accounts.length + " accounts";
  return (
    <section className="providerPanel" id="provider-panel" data-provider={id} aria-label={name}>
      <div className="line">
        {!models.length && <h3>Provider settings</h3>}
        {hide && !!models.length && (
          <span>
            <span className="muted">In the model picker</span>
            <Toggle name={"Show " + name + " in the model picker"} checked={shown} change={() => flip(id)} />
          </span>
        )}
        <button type="button" className="sq ghost" title="Close" aria-label={"Close " + name} onClick={close}>
          <X />
        </button>
      </div>
      {cli && (
        <section className="group">
          <CliUpdateRows cli={cli} name={name} busy={busy} update={() => updateCli?.(name)} auto={autoUpdate} />
        </section>
      )}
      {removing === "*" && !!accounts.length ? (
        <div className="line flex-wrap">
          <p className="grow min-w-0">
            {provider
              ? "Remove " + name + "'s " + count + " from Nova? Its CLI and own sign-in on this computer stay as they are."
              : "Remove " + name + " and its " + count + " from Nova?"}
          </p>
          <span>
            <button className="sq row" disabled={!!busy} onClick={() => confirm("")}>
              Cancel
            </button>
            <button
              className="sq row solid danger"
              disabled={!!busy}
              onClick={() =>
                run("Removing " + name, async () => {
                  try {
                    for (const a of accounts) await rpc("accounts_remove", { account_id: a.id });
                    confirm("");
                  } finally {
                    refresh();
                  }
                })
              }
            >
              Remove
            </button>
          </span>
        </div>
      ) : (
        <div className="line">
          <div>
            <h3>Accounts on this computer</h3>
            <p>New chats run on the default.</p>
          </div>
          <span className="shrink-0">
            <button className="sq row" disabled={!!busy} onClick={addAccount}>
              <Plus />
              Add account
            </button>
            {!!accounts.length && (
              <button
                className="sq row danger"
                disabled={!!busy}
                onClick={() => {
                  edit("");
                  confirm("*");
                }}
              >
                <Trash />
                {"Remove " + name}
              </button>
            )}
          </span>
        </div>
      )}
      <section className="group">
        {!accounts.length && (
          <div className="line">
            <p>No account yet. Add one to run {name} on this computer.</p>
          </div>
        )}
        {accounts.map((a) => {
          const ready = a.sign_in === "signed_in";
          const title = a.name || a.identity || name;
          if (editing === a.id)
            return (
              <form
                className="line"
                key={a.id}
                onSubmit={(e) => {
                  e.preventDefault();
                  const next = draft.trim();
                  if (!next) return;
                  run("Renaming", async () => {
                    await rpc("accounts_rename", { account_id: a.id, name: next });
                    edit("");
                    refresh();
                  });
                }}
              >
                <input
                  className="grow"
                  aria-label="Account name"
                  value={draft}
                  autoFocus
                  onChange={(e) => write(e.target.value)}
                />
                <span>
                  <button type="button" className="sq row" disabled={!!busy} onClick={() => edit("")}>
                    Cancel
                  </button>
                  <button className="sq row solid" disabled={!!busy || !draft.trim()}>
                    Save
                  </button>
                </span>
              </form>
            );
          if (removing === a.id)
            return (
              <div className="line flex-wrap" key={a.id}>
                <p className="grow min-w-0">
                  Remove {title} from Nova? {name}'s own sign-in on this computer stays as it is.
                </p>
                <span>
                  <button className="sq row" disabled={!!busy} onClick={() => confirm("")}>
                    Cancel
                  </button>
                  <button
                    className="sq row solid danger"
                    disabled={!!busy}
                    onClick={() =>
                      run("Removing", async () => {
                        await rpc("accounts_remove", { account_id: a.id });
                        confirm("");
                        refresh();
                      })
                    }
                  >
                    Remove
                  </button>
                </span>
              </div>
            );
          return (
            <div className="line" key={a.id}>
              <div className="grow min-w-0">
                <span className="accountMeta">
                  <b className="break-words">{title}</b>
                  {a.is_default && <Badge>Default</Badge>}
                  {a.plan && <Badge>{a.plan}</Badge>}
                </span>
                <p className="accountMeta">
                  <span className={ready ? "green" : a.sign_in === "expired" ? "red" : undefined}>
                    {ready ? "Signed in" : a.sign_in === "expired" ? "Expired" : "Signed out"}
                  </span>
                  {a.identity && a.identity !== title && <span>{a.identity}</span>}
                  <span>
                    {a.connected_as === "api_key" ? "API key" : a.connected_as === "proxy" ? "Proxy" : "CLI sign-in"}
                  </span>
                </p>
              </div>
              <span className="shrink-0">
                {!ready && (
                  <button className="sq row" disabled={!!busy} onClick={() => signIn(a.id)}>
                    Sign in again
                  </button>
                )}
                {ready && !a.is_default && (
                  <button
                    className="sq row"
                    disabled={!!busy}
                    onClick={() =>
                      run("Saving", async () => {
                        await rpc("accounts_set_default", { account_id: a.id });
                        refresh();
                      })
                    }
                  >
                    Make default
                  </button>
                )}
                <button
                  className="sq row icon"
                  title="Refresh sign-in, plan and limits"
                  aria-label={"Refresh " + title}
                  disabled={!!busy}
                  onClick={() =>
                    run("Refreshing " + title, async () => {
                      await rpc("accounts_refresh", { account_id: a.id });
                      refresh();
                    })
                  }
                >
                  <RefreshCw />
                </button>
                <button
                  className="sq row icon"
                  title="Rename"
                  aria-label={"Rename " + title}
                  disabled={!!busy}
                  onClick={() => {
                    confirm("");
                    write(a.name || "");
                    edit(a.id);
                  }}
                >
                  <PenLine />
                </button>
                <button
                  className="sq row danger"
                  aria-label={"Remove " + title}
                  disabled={!!busy}
                  onClick={() => {
                    edit("");
                    confirm(a.id);
                  }}
                >
                  <Trash />
                  Remove
                </button>
              </span>
            </div>
          );
        })}
      </section>
      {discovery && <p role="status" className="py-3">{discovery}</p>}
      {provider && !models.length && discovery !== "Checking models…" && (
        <Row title="No models reported" note={"Check the " + name + " sign-in on this computer, then try again."}>
          <button className="sq row" disabled={!!busy} onClick={retry}>Retry discovery</button>
        </Row>
      )}
      {mode && accessDefaults && access.data && (
        <section className="group">
          <Row title="Access for new threads" note={mode.detail}>
            <SelectPill label={name + " access for new threads"} value={mode.id}
              options={access.data.modes.map(m => ({ value: m.id, label: m.label }))}
              onChange={value => accessDefaults.set(id, value)} />
          </Row>
        </section>
      )}
      {access.error && <p role="status">{access.error}</p>}
      {!!models.length && (
        <>
          <div className="line">
            <div>
              <h3>Models</h3>
              <p>{provider?.source === "cli" ? "As the CLI lists them" : "Built in"}</p>
            </div>
          </div>
          <section className="group">
            <Row
              title="Default for new chats"
            >
              {pick ? (
                <ModelEffort
                  provider={provider}
                  model={pick.model}
                  effort={pick.effort || undefined}
                  disabled={!!busy}
                  change={(choice) => setDefault(choice.model, choice.effort)}
                />
              ) : (
                <button className="sq row" disabled={!!busy} onClick={() => setDefault(models[0].id)}>
                  Use for new chats
                </button>
              )}
            </Row>
            {[...list.current, ...(older ? list.older : [])].map((m) => (
              <div className="line" key={m.id}>
                <span className="modelName truncate">{m.label}</span>
                <span>
                  {pick?.model === m.id && <Badge>Default</Badge>}
                  {hide && (
                    <Toggle
                      name={"Show " + m.label + " in the model picker"}
                      checked={!hidden?.includes(id + "/" + m.id)}
                      change={() => flip(id + "/" + m.id)}
                    />
                  )}
                </span>
              </div>
            ))}
            {!!list.older.length && (
              <div className="line">
                <button aria-expanded={older} onClick={() => showOlder(!older)}>
                  {older ? "Hide older models" : "Show older models (" + list.older.length + ")"}
                </button>
              </div>
            )}
          </section>
        </>
      )}
    </section>
  );
}

/** A provider's CLI in its detail: the version it runs against the newest Nova found, "Update", and whether it updates
 * by itself once no chat is using it. */
export function CliUpdateRows({
  cli,
  name,
  busy,
  update,
  auto,
}: {
  cli: CliUpdate;
  name: string;
  busy: string;
  update: () => void;
  auto?: (on: boolean) => void;
}) {
  const updating = busy === "Updating " + name;
  const status = cli.available
    ? "Version " + cli.latest + " is available."
    : !cli.latest
      ? "Checked for a new version at launch and every 6 hours."
      : cli.version
        ? "Up to date."
        : "Latest is " + cli.latest + ".";
  return (
    <>
      <Row
        title={cli.version ? "Version " + cli.version : "Version unknown"}
        note={cli.update_note ? status + " " + cli.update_note : status}
      >
        {cli.can_update && (
          <button className={cli.available ? "sq row solid" : "sq row"} disabled={!!busy} onClick={update}>
            {updating ? "Updating…" : cli.available ? "Update to " + cli.latest : "Update now"}
          </button>
        )}
      </Row>
      {auto && cli.can_update && (
        <Row title="Update automatically" note={"Installs a new version of " + name + " once no chat is using it."}>
          <Toggle name={"Update " + name + " automatically"} checked={cli.auto} change={() => auto(!cli.auto)} />
        </Row>
      )}
    </>
  );
}

type ProviderAccess = {
  modes: Record<string, string>;
  set: (provider: string, mode: string) => void;
};

type ProviderSelection = {
  added: string[];
  include?: (id: string) => void;
  hidden?: string[];
};

export function ProviderSettings({
  added,
  include,
  startAdding = false,
  startOpen = "",
  providers,
  accounts,
  refresh,
  hidden = [],
  hide,
  defaults,
  accessDefaults,
}: ProviderSelection & {
  accessDefaults?: ProviderAccess;
  providers: Provider[];
  accounts: Data[];
  startAdding?: boolean;
  startOpen?: string;
  refresh: () => void;
  hide?: (hidden: string[]) => void;
  defaults?: Defaults;
}) {
  const [adding, add] = useState(startAdding);
  const [selected, pick] = useState("");
  const disclosure = useRef<HTMLButtonElement>(null);
  const [opened, openProvider] = useState(startOpen);
  const [probe, checked] = useState<Data>();
  const [progress, update] = useState<Data>();
  const [busy, working] = useState("");
  const [notice, show] = useState("");
  const [error, fail] = useState("");
  const [name, rename] = useState("");
  const login = useRef<{ request: string; id: string; adding: boolean } | undefined>(undefined);
  // The name the person gave the account being added, applied once it is connected.
  const naming = useRef("");
  naming.current = name.trim();
  const active = providers.find((p) => p.id === selected);
  const canSignIn = !!active?.login?.length;
  const unfinished = useQuery<DesktopRpc["accounts_unfinished"][1]>(adding && !active ? "accounts_unfinished" : "");
  const saved = accounts.flatMap((group) => group.accounts);
  const removed = (id: string) => hidden.includes(removedProvider(id));
  const cards = [...new Set([...providers.map(p => p.id), ...accounts.map(g => g.provider as string)])];
  const listed = cards.filter(id => added.includes(id) && !removed(id));
  const accountCount = saved.filter(a => listed.includes(a.provider) && a.sign_in === "signed_in" && a.connected_as === "cli_sign_in").length;
  const clear = () => {
    add(false);
    pick("");
    rename("");
    update(undefined);
    checked(undefined);
    login.current = undefined;
    fail("");
  };
  async function run(label: string, action: () => Promise<void>) {
    working(label);
    fail("");
    show("");
    try {
      await action();
    } catch (err) {
      fail(reason(err));
    } finally {
      working("");
    }
  }
  const [discovery, report] = useState<Record<string, string>>({});
  async function discover(id: string) {
    const status = (message: string) => report(prev => ({ ...prev, [id]: message }));
    status("Checking models…");
    try {
      await rpc("models_refresh", { force: true, providers: [id] });
      status("");
      refresh();
    } catch (err) {
      status("Could not refresh models. " + reason(err));
    }
  }
  async function connected(account_id?: string) {
    const label = naming.current;
    if (account_id && label) {
      try {
        await rpc("accounts_rename", { account_id, name: label });
      } catch (err) {
        fail(reason(err));
      }
    }
    include?.(selected);
    clear();
    show("Account connected");
    refresh();
    if (active) void discover(active.id);
  }
  useEffect(
    () =>
      window.nova.listen(({ topic, payload }) => {
        if (
          topic !== "accounts://connect" ||
          !login.current ||
          payload.id !== login.current.id ||
          payload.request !== login.current.request
        )
          return;
        const step = payload.progress;
        if (step.step === "connected") {
          const { request, adding } = login.current;
          login.current = undefined;
          void run("Connecting", async () => {
            if (adding) await rpc("accounts_confirm_login", { account_id: step.account_id, request });
            await connected(step.account_id);
          });
        } else if (step.step === "failed") {
          fail(step.reason || "Sign-in failed.");
          login.current = undefined;
          update(undefined);
        } else update(step);
      }),
    [refresh, selected, include],
  );
  function connect(provider: string, account_id?: string, own = false) {
    pick(provider);
    openProvider(provider);
    add(true);
    const request = crypto.randomUUID();
    login.current = { request, id: account_id || provider, adding: !account_id };
    run("Starting sign-in", async () => {
      update(undefined);
      if (account_id) await rpc("accounts_sign_in_again", { account_id, request });
      else if (own) await rpc("accounts_connect_own", { provider, request });
      else await rpc("accounts_connect", { provider, request });
    });
  }
  function check(kind: string) {
    pick(kind);
    openProvider(kind);
    add(true);
    checked(undefined);
    update(undefined);
    run("Checking provider", async () => {
      checked(await rpc("provider_status_check_one", { kind }));
      refresh();
    });
  }
  // Each CLI's version against the newest the background check found; read again after an update or a new finding.
  const [cliRev, recheck] = useState(0);
  const clis = useQuery<CliUpdate[]>("cli_updates", {}, cliRev);
  useEffect(
    () =>
      window.nova.listen(({ topic }) => {
        if (topic.startsWith("clis://") || topic === "cli://update") recheck((n) => n + 1);
      }),
    [],
  );
  function updateCli(id: string, title: string) {
    run("Updating " + title, async () => {
      const version = await rpc("cli_update", { name: id });
      show(title + (version ? " updated to " + version : " updated"));
      recheck((n) => n + 1);
    });
  }
  // A previous sign-in can be chosen without duplicating its account or probing the CLI again.
  const retained = cards.filter(id => removed(id) || (!added.includes(id) && saved.some(a => a.provider === id)));
  const open = listed.includes(opened) ? opened : "";
  const accountsOf = (id: string): Data[] => accounts.find((g) => g.provider === id)?.accounts || [];
  const nameOf = (id: string) => providers.find((p) => p.id === id)?.name || label(id);
  function setDefault(provider: string, model: string, effort?: string) {
    const m = providers.find((p) => p.id === provider)?.models.find((x) => x.id === model);
    const level =
      (effort && m?.efforts.includes(effort) ? effort : "") ||
      defaults?.efforts[provider + "/" + model] ||
      m?.recommended ||
      m?.efforts[0] ||
      "";
    run("Saving", async () => {
      await rpc("default", { provider, model, effort: level });
      refresh();
    });
  }
  return (
    <>
      <div className="line my-4 flex-wrap">
        <b className="grow">{accountCount} signed in</b>
        <button
          className="sq row"
          disabled={!!busy || adding || !listed.length || listed.some(id => discovery[id] === "Checking models…")}
          onClick={() =>
            run("Refreshing", async () => {
              const result = await rpc("models_refresh", { force: true, providers: listed });
              refresh();
              report({});
              const available = result.providers.filter(p => listed.includes(p.id) && p.models.length);
              const live = available.filter(p => p.source === "cli");
              show(
                live.length
                  ? live.reduce((n, p) => n + p.models.length, 0) +
                      " models from " +
                      live.length +
                      (live.length === 1 ? " CLI" : " CLIs")
                  : available.length
                    ? "No CLI models reported. Showing built-in models."
                    : "No models reported by the connected providers.",
              );
            })
          }
        >
          <RefreshCw />
          {busy === "Refreshing" ? "Refreshing…" : "Refresh models"}
        </button>
        {!adding && (
          <button
            className="sq row"
            disabled={!!busy}
            onClick={() => {
              add(true);
              show("");
              fail("");
            }}
          >
            <Plus />
            Add provider
          </button>
        )}
      </div>
      {error && (
        <p role="alert" className="red mb-3">
          {error}
        </p>
      )}
      {(notice || busy) && (
        <p role="status" className="mb-3">
          {busy ? busy + "…" : notice}
        </p>
      )}
      {adding ? (
        <section className="group pb-4!">
          {!active ? (
            <>
              <div className="line">
                <b>Choose a provider</b>
                <button disabled={!!busy} onClick={clear}>
                  Close
                </button>
              </div>
              {!!unfinished.data?.length && (
                <>
                  <b>Unfinished sign-ins</b>
                  {unfinished.data.map(({ id, provider, name }) => (
                    <button className="wide py-3!" key={id} disabled={!!busy}
                      aria-label={"Recover " + nameOf(provider) + " " + name}
                      onClick={() => run("Recovering account", async () => {
                        await rpc("accounts_recover", { account_id: id });
                        include?.(provider);
                        clear();
                        openProvider(provider);
                        refresh();
                      })}>
                      <ProviderLogo id={provider} />
                      {nameOf(provider)} <span className="truncate">{name}</span>
                      <span className="ml-auto">Recover</span>
                    </button>
                  ))}
                </>
              )}
              {retained.map((id) => (
                <button
                  className="wide py-3!"
                  key={id}
                  aria-label={(removed(id) ? "Restore " : "Add ") + nameOf(id)}
                  onClick={() => {
                    if (include) include(id);
                    else hide?.(hidden.filter((key) => key !== removedProvider(id)));
                    clear();
                  }}
                >
                  <ProviderLogo id={id} />
                  {nameOf(id)}
                  <span className="ml-auto">{removed(id) ? "Restore" : "Add"}</span>
                </button>
              ))}
              {providers.filter((p) => !retained.includes(p.id)).map((p) => (
                <button
                  className="wide py-3!"
                  key={p.id}
                  onClick={() => check(p.id)}
                >
                  <ProviderLogo id={p.id} />
                  {p.name}
                  <ChevronRight className="ml-auto" />
                </button>
              ))}
            </>
          ) : progress ? (
            <>
              <div className="line">
                <span>
                  <ProviderLogo id={active.id} className="size-5" />
                  <b>{active.name}</b>
                </span>
                <button disabled={!!busy} onClick={clear}>
                  Cancel
                </button>
              </div>
              {progress.step === "already" ? (
                <>
                  <p>Use the CLI account signed in as {progress.name}?</p>
                  <div className="line mt-4">
                    <button
                      disabled={!!busy}
                      onClick={() => connect(selected, undefined, true)}
                    >
                      Sign in as someone else
                    </button>
                    <button
                      disabled={!!busy}
                      className="sq solid"
                      onClick={() =>
                        run("Connecting", async () => {
                          const account = await rpc("accounts_adopt_login", {
                            provider: selected,
                          });
                          await connected(account?.id);
                        })
                      }
                    >
                      Add this account
                    </button>
                  </div>
                </>
              ) : (
                <>
                  <p role="status">
                    {progress.step === "starting"
                      ? "Starting sign-in…"
                      : progress.step === "code_sent"
                        ? "Checking code…"
                        : "Complete sign-in in your browser."}
                  </p>
                  {progress.url && (
                    <input
                      className="w-full my-2"
                      aria-label="Sign-in link"
                      readOnly
                      value={progress.url}
                      onFocus={(e) => e.target.select()}
                    />
                  )}
                  {progress.code && <code>{progress.code}</code>}
                  {progress.step === "awaiting_code" && (
                    <form
                      className="line"
                      onSubmit={(e) => {
                        e.preventDefault();
                        const input = e.currentTarget.elements.namedItem(
                          "code",
                        ) as HTMLInputElement;
                        const code = input.value.trim();
                        input.value = "";
                        run("Submitting", async () => {
                          await rpc("accounts_submit_code", {
                            provider: selected,
                            code,
                          });
                        });
                      }}
                    >
                      <input
                        required
                        autoComplete="off"
                        name="code"
                        aria-label="Sign-in code"
                      />
                      <button className="sq solid" disabled={!!busy}>
                        Submit code
                      </button>
                    </form>
                  )}
                </>
              )}
            </>
          ) : (
            <ProviderSetup
              provider={active}
              probe={probe}
              name={name}
              rename={rename}
              busy={busy}
              back={() => {
                pick("");
                checked(undefined);
                fail("");
              }}
              cancel={clear}
              check={() => check(selected)}
              connect={() =>
                canSignIn
                  ? connect(selected)
                  : run("Connecting", async () => {
                      const id = await rpc("account", {
                        provider: selected,
                        label: naming.current || probe?.auth?.email || active.name,
                        model: active.models[0]?.id || "",
                      });
                      await connected(id);
                    })
              }
            />
          )}
        </section>
      ) : !listed.length ? (
        <p>No providers yet. Add one to start.</p>
      ) : (
        <div className="group providerList">
          {listed.map((item) => (
            <Fragment key={item}>
              <div className="line">
                <ProviderCard
                  ref={item === open ? disclosure : undefined}
                  id={item}
                  name={nameOf(item)}
                  accounts={accountsOf(item)}
                  hidden={hidden.includes(item)}
                  open={item === open}
                  toggle={() => openProvider(toggleProvider(open, item))}
                  cli={clis.data?.find((c) => c.name === item)}
                />
                {hide && (
                  <button
                    className="text-(--quiet)"
                    aria-label={"Hide " + nameOf(item) + " from list"}
                    title="Hide from Providers and model pickers. Keep accounts and restore with Add provider."
                    disabled={!!busy}
                    onClick={() => {
                      if (open === item) openProvider("");
                      hide([...hidden, removedProvider(item)]);
                    }}
                  >
                    Hide
                  </button>
                )}
              </div>
              {open === item && (
                <ProviderDetail
                  id={open}
                  accessDefaults={accessDefaults}
                  discovery={discovery[open]}
                  retry={() => void discover(open)}
                  provider={providers.find((p) => p.id === open)}
                  accounts={accountsOf(open)}
                  hidden={hidden}
                  hide={hide}
                  close={() => {
                    disclosure.current?.focus();
                    openProvider("");
                  }}
                  busy={busy}
                  run={run}
                  signIn={(account_id) => connect(open, account_id)}
                  addAccount={() => {
                    show("");
                    check(open);
                  }}
                  refresh={refresh}
                  cli={clis.data?.find((c) => c.name === open)}
                  updateCli={(title) => updateCli(open, title)}
                  autoUpdate={(on) =>
                    run("Saving", async () => {
                      await rpc("cli_auto_update", { name: open, on });
                      recheck((n) => n + 1);
                    })
                  }
                  defaults={defaults}
                  setDefault={(model, effort) => setDefault(open, model, effort)}
                />
              )}
            </Fragment>
          ))}
        </div>
      )}
    </>
  );
}

function VersionRow() {
  const update = window.nova.update;
  const [version, setVersion] = useState("");
  const [checking, setChecking] = useState(false);
  const [note, setNote] = useState("");
  useEffect(() => {
    update?.("version").then(setVersion, () => setNote("Version unavailable"));
  }, [update]);
  if (!update) return null;
  async function check() {
    setChecking(true);
    try {
      const offer = await update!("refresh");
      setNote(offer ? "Nova " + offer.latest + " is available in the sidebar" : "You’re up to date");
    } catch {
      setNote("Couldn’t check for updates. Try again.");
    } finally {
      setChecking(false);
    }
  }
  return <section className="group">
    <Row title={version ? "Nova " + version : "Nova"} note={note || "Installed on this computer"}>
      <button className="sq row" disabled={checking} onClick={check} aria-live="polite">
        {checking ? "Checking…" : "Check for updates"}
      </button>
    </Row>
  </section>;
}

export function Settings({
  prefs,
  save,
  close,
  thread,
  model,
  provider,
  providers,
  selection,
  accounts,
  defaults,
  refresh,
  home,
  machines,
  runSetup,
  importProjects,
  historyFailure,
  undoImport,
  workspaceName,
  start = "Appearance",
}: {
  prefs: Prefs;
  selection: ProviderSelection;
  save: SetPref;
  close: () => void;
  thread?: string;
  model: string;
  provider?: string;
  providers: Provider[];
  accounts: Data[];
  defaults?: Defaults;
  refresh: () => void;
  home: Home;
  machines: Data[];
  runSetup?: () => void;
  importProjects?: () => void;
  historyFailure?: string;
  undoImport?: (batch: string) => void;
  workspaceName?: string;
  // The tab it opens on: Edit profile in the profile menu opens General.
  start?: string;
}) {
  const [destination, set] = useState(start);
  const joining = destination === "Connect computer";
  const tab = joining ? "Computers & Mesh" : destination === "Add provider" ? "Providers" : destination;
  const batches = useQuery<DesktopRpc["history.batches"][1]>(tab === "General" && undoImport ? "history.batches" : "");
  const [filter, find] = useState("");
  const modes = useQuery<Modes | null>(tab === "Approvals" ? "access" : "", {
    thread,
    model,
    provider,
  });
  const [selected, choose] = useState("");
  const current = modes.data?.modes.find((m) => m.id === selected) || currentMode(modes.data, prefs.modes, thread, provider);
  const [saving, busy] = useState(false);
  const motion = !!prefs.lowPower;
  const diff = [
    ["wrap", "Wrap long lines", "Keep long lines in view"],
    ["words", "Mark changed words", "Highlight edits within a line"],
    ["compact", "Compact rows", "Fit more lines on screen"],
  ] as const;
  return (
    <div
      className="mask"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) close();
      }}
    >
      <div
        className="sheet enter"
        role="dialog"
        aria-modal="true"
        aria-label="Settings"
      >
        <nav>
          <h2>Settings</h2>
          <label className="settingsSearch">
            <Search />
            <input
              placeholder="Search settings"
              value={filter}
              onChange={(e) => find(e.target.value)}
            />
          </label>
          {Object.entries(sections)
            .filter(([name]) =>
              (name + (name === "General" ? " version updates profile icon avatar photo portrait display name" : name === "Appearance" ? " motion low power theme"
                : name === "Computers & Mesh" ? " devices sync connection" : name === "Phone and computers" ? " mobile tablet browser qr remote link" : "")).toLowerCase().includes(filter.trim().toLowerCase()) &&
              // Who may open a computer is set on that computer.
              !(window.nova.computer && name === "Phone and computers"),
            )
            .map(([name, Icon]) => (
              <button
                key={name}
                className="wide"
                aria-pressed={tab === name}
                onClick={() => set(name)}
              >
                <Icon />
                {name}
              </button>
            ))}
        </nav>
        <button className="close" title="Close settings" onClick={close}>
          <X />
        </button>
        <div className="scroll [&>.group+h3]:mt-6!" key={tab}>
          <h2>{tab}</h2>
          {tab === "General" && (
            <>
              <VersionRow />
              <h3>Profile</h3>
              <section className="group">
                <ProfileFields profile={prefs.profile} save={(profile) => save({ profile })} />
              </section>
              <h3>Workspace</h3>
              <section className="group">
                <Row
                  title={workspaceName || "Personal"}
                  note="Current workspace"
                >
                  <code>
                    {home.projects.length}{" "}
                    {home.projects.length === 1 ? "project" : "projects"}
                  </code>
                </Row>
                {importProjects && <Row title="Nova setup" note={runSetup ? "Review providers and permissions" : "Import in progress"}>
                  <button className="sq row" disabled={!runSetup} onClick={runSetup}>Run setup again</button>
                </Row>}
                {importProjects && <Row title="Project history" note={historyFailure || "Bring in conversations from Claude Code and Codex"}>
                  <button className="sq row" onClick={importProjects}>Import projects</button>
                </Row>}
                {undoImport && batches.data?.map(({batch, count, at}) =>
                  <Row key={batch} title={`Imported ${count} ${count === 1 ? "thread" : "threads"}`}
                    note={new Date(at).toLocaleString()}>
                    <button className="sq row" onClick={() => undoImport(batch)}>Undo import</button>
                  </Row>
                )}
                <Row
                  title="Favorite models"
                  note="Star a model in the picker to keep it at the top"
                >
                  <button
                    className="pill"
                    disabled={!prefs.stars.length}
                    onClick={() => save({ stars: [] })}
                  >
                    Clear favorites ({prefs.stars.length})
                  </button>
                </Row>
              </section>
            </>
          )}
          {tab === "Appearance" && (
            <>
              <h3>Look</h3>
              <section className="group">
                <Row
                  title="Theme"
                  note="Follows the system unless you pick one"
                >
                  <SelectPill
                    label="Theme"
                    options={["system", "light", "dark"].map((value) => ({
                      value,
                      label: label(value),
                    }))}
                    value={prefs.theme}
                    onChange={(theme) => save({ theme })}
                  />
                </Row>
              </section>
              <h3>Motion</h3>
              <section className="group">
                <Row
                  title="Low power motion"
                  note="Limit animations to 20 frames a second to save power"
                >
                  <Toggle
                    name="Low power motion"
                    checked={motion}
                    change={() => save({ lowPower: !motion })}
                  />
                </Row>
              </section>
              <h3>Diffs</h3>
              <section className="group">
                <Row
                  title="Layout"
                  note="Read edits in one column or side by side"
                >
                  <SelectPill
                    label="Layout"
                    options={["Unified", "Split"]}
                    value={prefs.split ? "Split" : "Unified"}
                    onChange={(value) => save({ split: value === "Split" })}
                  />
                </Row>
                {diff.map(([k, name, note]) => (
                  <Row key={k} title={name} note={note}>
                    <Toggle
                      name={name}
                      checked={prefs[k]}
                      change={() => save({ [k]: !prefs[k] })}
                    />
                  </Row>
                ))}
              </section>
            </>
          )}
          {tab === "Approvals" && (
            <>
              <h3>{thread ? "Current thread" : "New threads"}</h3>
              <section className="group">
                <Row
                  title="Thread access"
                  note="Choose how the agent can work on the next turn"
                >
                  <SelectPill
                    label="Thread access"
                    options={(modes.data?.modes || []).map((m) => ({
                      value: m.id,
                      label: m.label,
                    }))}
                    disabled={!modes.data || saving}
                    value={current?.id || ""}
                    onChange={async (mode) => {
                      busy(true);
                      try {
                        if (!thread && modes.data) save({ modes: { ...prefs.modes, [modes.data.provider]: mode } });
                        if (thread) await call("mode", { thread, model, provider, mode });
                        choose(mode);
                      } finally {
                        busy(false);
                      }
                    }}
                  />
                </Row>
                {modes.error && <p>{modes.error}</p>}
                {current && (
                  <Row
                    title="Sending"
                    note={current.kind === "full"
                      ? "Full access allows email, posts and messages without asking"
                      : current.detail}
                  >
                    <code>{current.kind === "full" ? "Never asks" : current.label}</code>
                  </Row>
                )}
              </section>
              <h3>When Nova asks</h3>
              <section className="group">
                <Row
                  title="A friend’s run"
                  note="A friend needs your permission to run work here"
                >
                  <code>Asks you</code>
                </Row>
                <Row
                  title="Decisions"
                  note="Nova pauses for agent questions, leaving plan mode and Ask person steps"
                >
                  <code>Pauses</code>
                </Row>
                <Row
                  title="If you’re unreachable"
                  note="A request that needs approval is denied"
                >
                  <code>Denied</code>
                </Row>
              </section>
            </>
          )}
          {tab === "Providers" && (
            <ProviderSettings
              startAdding={destination === "Add provider"}
              providers={providers}
              accounts={accounts}
              refresh={refresh}
              {...selection}
              accessDefaults={{ modes: prefs.modes, set: (id, mode) => save({ modes: { ...prefs.modes, [id]: mode } }) }}
              hide={(hidden) => save({ hidden })}
              defaults={defaults}
            />
          )}
          {/* Failover is between providers, so it is set where they are. */}
          {tab === "Providers" && (
            <ContinuityView prefs={prefs} providers={providers.filter(p => selection.added.includes(p.id) && !prefs.hidden.includes(removedProvider(p.id))).map(p => p.id)} save={save} />
          )}
          {tab === "Computers & Mesh" && <ConnectPanel machines={machines} pairing={<Pairing />} joining={joining} />}
          {tab === "Phone and computers" && <Suspense fallback={null}><PhoneSettings /></Suspense>}
          {tab === "Pilots" && (
            <>
              <h3>Workspace Pilots</h3>
              {!home.pilots.length && <p>Create a Pilot in Workspace.</p>}
              <section className="group">
                {home.pilots.map((p) => (
                  <Row key={p.id} title={p.name} note={p.role}>
                    <span>
                      <Bot id={p.id} />
                      {label(p.agent)}
                    </span>
                  </Row>
                ))}
              </section>
            </>
          )}
          {tab === "Keybinds" && (
            <>
              <h3>Keyboard shortcuts</h3>
              <section className="group">
                {[
                  ["Looking Glass", "Ctrl / Cmd + K"],
                  ["Send", "Enter"],
                  ["New line", "Shift + Enter"],
                  ["Dismiss", "Esc"],
                ].map(([name, key]) => (
                  <Row key={key} title={name}>
                    <kbd>{key}</kbd>
                  </Row>
                ))}
              </section>
            </>
          )}
        </div>
      </div>
    </div>
  );
}

function CopyValue({ value, name }: { value: string; name: string }) {
  const [copied, mark] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => mark(false), 1800);
    return () => clearTimeout(timer);
  }, [copied]);
  return <button className="connectCopy" title={"Copy " + name} onClick={async () => {
    await navigator.clipboard.writeText(value);
    mark(true);
  }}><code>{value}</code>{copied ? <Check /> : <Copy />}</button>;
}

type DeviceAsk = { request: string; name: string; pair_number: string | null };
type DeviceOffer = {
  maker: { name: string };
  target?: { into?: string; name?: string } | null;
  pair_number?: string | null;
};

const refusedBecause = (why: unknown) =>
  why === "declined" ? "The other computer said no." : "This code no longer works. Make a new one on the other computer.";

// Linking two of the person's own computers: one makes a code (`devices_pair`); the other previews it (`devices_link`,
// Check) and asks with it (`devices_link` with `submit`, Link); the first says yes (`devices_answer`); and the second
// says yes once both screens show one number (`devices_confirm`). The engine refuses a room or friend code at Check.
export const pairing = {
  make: () => rpc("devices_pair"),
  async check(code: string): Promise<DeviceOffer> {
    const r = await rpc("devices_link", { code: code.trim(), submit: false });
    if (!r.offer) throw Error(refusedBecause(r.why));
    return r.offer;
  },
  /** The request this computer now waits on (none when the answer came at once). */
  async link(code: string): Promise<string | undefined> {
    const r = await rpc("devices_link", { code: code.trim(), submit: true });
    if (r.reply !== "pending" && r.reply !== "accepted") throw Error(refusedBecause(r.why));
    return r.request;
  },
  /** Why the link this computer waits on ended, from the event that said so (the other computer's Decline). Matched
   * by its request: the preview cuts a long computer name, the event does not. */
  refusal(topic: string, payload: any, request?: string): string | undefined {
    const ours = !!request && payload?.request === request && payload?.target?.into === "device";
    return topic === "peers://redeemed" && payload.reply === "refused" && ours ? refusedBecause(payload.why) : undefined;
  },
  answer: (request: string, yes: boolean) => rpc("devices_answer", { request, yes }),
  confirm: (key: string, yes: boolean) => rpc("devices_confirm", { key, yes }),
};

type PairingOn = {
  make: () => void;
  type: (code: string) => void;
  check: () => void;
  join: () => void;
  back: () => void;
  answer: (request: string, yes: boolean) => void;
  confirm: (key: string, yes: boolean) => void;
};

export function PairingView({ pair, waiting, confirm, code, offer, joining, busy, error, on }: {
  pair?: PairCode;
  waiting: DeviceAsk[];
  confirm: DeviceAsk[];
  code: string;
  offer?: DeviceOffer;
  joining: boolean;
  busy: boolean;
  error: string;
  on: PairingOn;
}) {
  const ask = (a: DeviceAsk, title: string, note: string, words: [string, string], say: (yes: boolean) => void) => (
    <Row key={a.request} title={title} note={note}>
      <span className="pairAnswer">
        <button type="button" className="sq" disabled={busy} onClick={() => say(false)}>{words[0]}</button>
        <button type="button" className="sq solid" disabled={busy} onClick={() => say(true)}>{words[1]}</button>
      </span>
    </Row>
  );
  const other = offer?.target?.name || "the other computer";
  return (
    <>
      <div className="line">
        <p>Link a computer with a one-time code, no account needed.</p>
        <button className="pill" disabled={busy} onClick={on.make}>
          <Plus />
          Link computer
        </button>
      </div>
      {pair && (
        <section className="group mt-3">
          <Row title="Pairing code" note={"Paste it on your other computer, under Computers here. It works once, until " +
            new Date(pair.expires_at).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}>
            <CopyValue value={pair.code} name="pairing code" />
          </Row>
        </section>
      )}
      {waiting.length + confirm.length > 0 && (
        <section className="group mt-3">
          {waiting.map((a) => ask(a, a.name + " wants to link", "Allow only if it shows " + a.pair_number,
            ["Decline", "Allow"], (yes) => on.answer(a.request, yes)))}
          {confirm.map((a) => ask(a, a.name + " said yes", "Confirm only if both screens show " + a.pair_number,
            ["Not mine", "Confirm"], (yes) => on.confirm(a.request, yes)))}
        </section>
      )}
      {/* Once the other computer said yes, its Confirm row above takes the place of the wait. */}
      {!(joining && confirm.length) && <form className="pairForm" onSubmit={(e) => {
        e.preventDefault();
        if (offer) on.join();
        else on.check();
      }}>
        {offer ? (
          <section className="group">
            <Row title={"Link to " + other} note={joining
              ? "Waiting for " + other + " to say yes. Both screens show " + offer.pair_number + "."
              : "Both computers show " + offer.pair_number + " while they link."}>
              {null}
            </Row>
          </section>
        ) : (
          <label htmlFor="pair-code">Code from your other computer</label>
        )}
        <div className="pairRow">
          {!offer && <input id="pair-code" name="code" required maxLength={256} value={code} disabled={busy || joining}
            placeholder="sequence://join/…" onChange={(e) => on.type(e.target.value)} />}
          {offer && <button type="button" className="sq" disabled={busy} onClick={on.back}>Back</button>}
          <button className="sq solid" disabled={busy || joining || !code.trim()}>
            {joining ? "Waiting" : busy ? "Checking…" : offer ? "Link" : "Check"}
          </button>
        </div>
      </form>}
      {error && <p role="status" className="red">{error}</p>}
    </>
  );
}

// Settings, Computers: link this computer and another of the person's, from either side.
export function Pairing() {
  const [revision, refresh] = useState(0);
  const lists = useQuery<DesktopRpc["devices_list"][1]>("devices_list", {}, revision);
  const [pair, show] = useState<PairCode>();
  const [code, type] = useState("");
  const [offer, setOffer] = useState<DeviceOffer>();
  // The request a Link waits on ("" when its answer came at once); undefined while nothing waits.
  const [joining, join] = useState<string>();
  const [busy, work] = useState(false);
  const [error, fail] = useState("");
  async function run(fn: () => Promise<unknown>) {
    work(true);
    fail("");
    try {
      await fn();
      refresh((n) => n + 1);
    } catch (err) {
      fail(reason(err));
    } finally {
      work(false);
    }
  }
  const back = () => {
    setOffer(undefined);
    join(undefined);
  };
  // A wait the other computer ends (its Decline, the code running out) ends here with its reason.
  useEffect(() => window.nova.listen(({ topic, payload }) => {
    const why = pairing.refusal(topic, payload, joining);
    if (why) {
      back();
      fail(why);
    }
  }), [joining]);
  return <PairingView pair={pair} waiting={(lists.data?.waiting || []) as DeviceAsk[]}
    confirm={(lists.data?.confirm || []) as DeviceAsk[]} code={code} offer={offer} joining={joining !== undefined} busy={busy}
    error={error} on={{
      make: () => void run(async () => show(await pairing.make())),
      type,
      check: () => void run(async () => setOffer(await pairing.check(code))),
      join: () => void run(async () => {
        join(await pairing.link(code) ?? "");
      }),
      back,
      answer: (request, yes) => void run(() => pairing.answer(request, yes)),
      confirm: (key, yes) => void run(async () => {
        await pairing.confirm(key, yes);
        back();
        type("");
      }),
    }} />;
}

// Closed until asked for, like Another account server: most people never run one.
export function Headless() {
  return <details className="connectHeadless">
    <summary>Headless server</summary>
    <p>Set <code>SEQUENCE_ID_URL</code> to your account server. Run this on the host and keep it running.</p>
    <CopyValue value="seq-bridge connect" name="command" />
    <p>By default the host offers all supported CLIs it detects. To limit this session, list the provider IDs you want.</p>
    <CopyValue value="seq-bridge connect --providers codex,claude" name="limited command" />
  </details>;
}

// One click copies the code and opens GitHub's page for it, where the person pastes it.
export function DeviceCode({ challenge }: { challenge: Code }) {
  return <>
    <p>Paste this code on GitHub. Nova will check automatically.</p>
    <div className="connectActions">
      <code className="connectCode">{challenge.user_code}</code>
      <button className="primary" onClick={async () => {
        await navigator.clipboard.writeText(challenge.user_code).catch(() => {});
        await window.nova.openExternal(challenge.verification_uri);
      }}><Copy />Copy code and open GitHub</button>
    </div>
  </>;
}

// Nova Connect signs in through the account server the person runs (seq-idd): there is no default one. With none set
// yet, a sign-in opens its setup instead of asking the bridge, which could only answer with the setting's name.
export const needsServer = (server?: ConnectServer) => !!server && !server.url;

// Cloudflare's one-click deploy of deploy/nova-connect: the Worker's own page then hands Nova its address.
export const DEPLOY_CONNECT =
  "https://deploy.workers.cloudflare.com/?url=https://github.com/naidx0/nova/tree/main/deploy/nova-connect";

// The Worker Deploy to Cloudflare makes, on the workers.dev subdomain Cloudflare gave the account.
export const CONNECT_SHAPE = "https://nova-connect.<your-subdomain>.workers.dev";
const LABEL = /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/;
// An Add a device invite, as the Worker's /add page reads it (deploy/nova-connect/src/landing.js).
const INVITE = /^[A-Za-z0-9_-]{16,64}$/;

/** What ConnectFirst's field connects to: the link Add a device copied (its invite comes along), that link's
 *  sequence://connect form, an address, or the bare workers.dev subdomain. Throws the reason for anything else.
 *  main.cjs still checks the host answers as Nova Connect before anything is saved (adoptConnect). */
export function connectAddress(typed: string): ConnectLink {
  const text = typed.trim();
  const deep = /^sequence:\/\/connect\//i.test(text);
  const refused = Error("That is not a Nova Connect address. It looks like " + CONNECT_SHAPE + ".");
  let url: URL;
  try {
    url = new URL(deep ? "https://" + text.slice(19) : /^[a-z][a-z0-9+.-]*:\/\//i.test(text) ? text : "https://" + text);
  } catch {
    throw refused;
  }
  const name = url.hostname;
  const labels = name.split(".");
  if (!/^https?:$/.test(url.protocol) || url.username || url.password || !labels.every((l) => LABEL.test(l))
    || (name === "localhost" && !url.port)) throw refused;
  // Compare the original input because URL strips explicit default ports.
  const bare = text.toLowerCase() === name;
  const host = bare && labels.length === 1 ? `nova-connect.${name}.workers.dev`
    : bare && labels.length === 3 && name.endsWith(".workers.dev") ? "nova-connect." + name
    : url.host;
  const hasInvite = url.pathname === "/add" || (deep && /#/.test(text));
  if (!hasInvite) return { host };
  const invite = url.hash.slice(1);
  if (!INVITE.test(invite)) throw Error("This link is incomplete. Copy it again from Add a device.");
  return { host, fragment: invite };
}

// No server here and none found: Nova Connect may well run already, for another computer of the person's, so
// connecting to it comes first. Deploying again only makes Cloudflare refuse the name, or, renamed, a second Worker
// the other computers never see. `connect` checks the host before saving it (SignIn's useOffered); `error`, why the
// last try was refused, is said under the field.
export function ConnectFirst({ busy, connect, fail, error }: {
  busy: boolean; connect: (link: ConnectLink) => void; fail: (why: string) => void; error?: string;
}) {
  return <>
    {ConnectElsewhere({ busy, connect, fail, error })}
    <FirstComputer />
  </>;
}

// A fresh install has no discovery worker. Use the link from the computer that already runs Connect.
export function ConnectElsewhere({ busy, connect, fail, error, chosen = false }: {
  busy: boolean; connect: (link: ConnectLink) => void; fail: (why: string) => void; error?: string; chosen?: boolean;
}) {
  return <div className="connectFirst" role="group" aria-label="Connect to it">
      <p className="connectAsk">{chosen ? "Paste the link from Add a device" : "Already set up Nova Connect on another computer?"}</p>
      <p>On that computer, open Settings / Computers &amp; Mesh, click Add a device, then Copy link. Paste the link
        here, or enter your Nova Connect address.</p>
      <form className="connectActions" onSubmit={(e) => {
        e.preventDefault();
        const typed = (e.currentTarget.elements.namedItem("connect") as HTMLInputElement | null)?.value ?? "";
        let link: ConnectLink;
        try {
          link = connectAddress(typed);
        } catch (err) {
          return fail(reason(err));
        }
        connect(link);
      }}>
        <input name="connect" required autoComplete="off" spellCheck={false} maxLength={300}
          placeholder="Link, address or subdomain" aria-label="Link from Add a device, or your Nova Connect address" />
        <button className="sq solid" disabled={busy}>{busy ? "Checking…" : "Connect"}</button>
      </form>
      {error && <span className="red" role="status">{error}</span>}
      <p>Your address looks like <code>{CONNECT_SHAPE}</code> and the subdomain alone is enough. Or skip typing: in
        Cloudflare, open Workers &amp; Pages, then nova-connect, click Visit, then Open in Nova.</p>
    </div>;
}

// The first computer deploys Nova Connect once, on the person's own Cloudflare account. `chosen` when the person said
// so (TwoDoors): the question is already answered.
export function FirstComputer({ chosen = false }: { chosen?: boolean }) {
  const [error, fail] = useState("");
  const attempt = useRef(0);
  async function setup() {
    const id = ++attempt.current;
    fail("");
    try {
      await window.nova.openExternal(DEPLOY_CONNECT);
    } catch (e) {
      if (id === attempt.current) fail(reason(e));
    }
  }
  return <div className="connectFirst" role="group" aria-label="First computer">
      {!chosen && <p className="connectAsk">First computer?</p>}
      <p>Nova Connect runs on your own free Cloudflare account. Set it up once, then connect each computer to it.</p>
      <div className="connectActions">
        <button type="button" className="sq" onClick={setup}>
          Set up Nova Connect
        </button>
      </div>
      {error && <span className="red" role="status">{error}</span>}
      <p>When Cloudflare finishes, click Visit (top right), then click Open in Nova. If Cloudflare says the name already
        exists, it is already set up: do not rename it. Connect to it above.</p>
    </div>;
}

// Only a direct request to connect an existing workspace starts on the link form.
export function TwoDoors({ busy, connect, fail, error, joining }: {
  joining?: boolean;
  busy: boolean; connect: (link: ConnectLink) => void; fail: (why: string) => void; error?: string;
}) {
  const [door, choose] = useState<"first" | "other" | undefined>(joining ? "other" : undefined);
  return <>
    <div className="connectChoices" role="group" aria-label="Which computer is this">
      <button type="button" className="sq" aria-pressed={door === "first"} onClick={() => choose("first")}>
        This is my first computer
      </button>
      <button type="button" className="sq" aria-pressed={door === "other"} onClick={() => choose("other")}>
        I already use Nova on another computer
      </button>
    </div>
    {door === "first" && <FirstComputer chosen />}
    {door === "other" && <ConnectElsewhere chosen busy={busy} connect={connect} fail={fail} error={error} />}
  </>;
}

// The other doors: a pairing code with no account, an account server of one's own, a headless server. Closed until
// asked for, except while another computer's pairing ask waits for this person (`watch`).
export function OtherWays({ open = false, watch = false, children }: {
  open?: boolean; watch?: boolean; children: React.ReactNode;
}) {
  const lists = useQuery<DesktopRpc["devices_list"][1]>(watch ? "devices_list" : "");
  const asked = (lists.data?.waiting?.length || 0) + (lists.data?.confirm?.length || 0) > 0;
  const [shown, show] = useState(false);
  return <details className="connectOther" open={shown || open || asked} onToggle={(e) => show(e.currentTarget.open)}>
    <summary>Other ways to connect</summary>
    {children}
  </details>;
}

// An account server's address. Set, Save changes it and Clear removes it ("" to the bridge), so a mistyped one never
// has to be typed over. Unset, ConnectFirst leads and this closed field, unchecked, is for a server of one's own.
export function ServerSetup({ server, open, busy = false, toggle, beginSave, saved, fail }: {
  server: ConnectServer; open: boolean; busy?: boolean;
  toggle: (open: boolean) => void; beginSave?: () => () => boolean;
  saved: (url: string, current: () => boolean) => Promise<void>; fail: (why: string) => void;
}) {
  async function save(url: string) {
    if (busy) return;
    const current = beginSave?.() ?? (() => true);
    try {
      await rpc("account_set_url", { url });
      if (current()) await saved(url, current);
    } catch (e) { if (current()) fail(reason(e)); }
  }
  return <div className="connectServer">
    <details open={open} onToggle={(e) => toggle(e.currentTarget.open)}>
      <summary>{server.url ? "Address / " + server.url : "Another account server"}</summary>
      {server.from !== "env" && <form className="connectActions" key={server.url || ""} onSubmit={(e) => {
        e.preventDefault();
        void save(String(new FormData(e.currentTarget).get("server")).trim());
      }}>
        <input type="url" required disabled={busy} name="server" placeholder="https://nova-connect.example.workers.dev"
          defaultValue={server.url || ""} />
        <button className="pill" disabled={busy}>Save</button>
        {server.url && <button type="button" disabled={busy} onClick={() => save("")}>Clear</button>}
      </form>}
    </details>
  </div>;
}

// sequence://connect/<host> asks first: nothing is saved until the person says yes and the Worker answers as Nova
// Connect. Signed in, it is never asked (ConnectPanel): the change would cut that account off.
// `note` says what comes after yes: the invite it carries, or the computer it was found on.
export function ConnectOffer({ host, current, note, busy, use, dismiss, yes = "Use it" }: {
  host: string; current?: string | null; note?: string; busy: boolean; use: () => void; dismiss: () => void;
  yes?: React.ReactNode;
}) {
  return <div className="connectOffer" role="group" aria-label="Use Nova Connect">
    <p className="connectAsk">Use Nova Connect at <b>{host}</b>?</p>
    {note && <p>{note}</p>}
    {current && <p>It replaces {current}.</p>}
    <div className="connectActions">
      <button className="primary" disabled={busy} onClick={use}>{yes}</button>
      <button className="pill" disabled={busy} onClick={dismiss}>Not now</button>
    </div>
  </div>;
}

export const INVITE_NOTE = "After you sign in, allow this computer on your other one.";
// The joining computer, signed in and waiting: what lets it in.
export const WAITING_ALLOW = "Waiting for Allow on your other computer";
export const FOUND_NOTE = "Your other computer uses it. Sign in here, then allow this computer there.";
// What Nova Connect is for, said once above every way in.
export const CONNECT_LEAD = "Sign in once to connect to all your computers.";

// Signed in and waiting on that very server: yes sends the invite the link carried (JoinDevice), and nothing else.
export function JoinOffer({ host, join, dismiss }: { host: string; join: () => void; dismiss: () => void }) {
  return <div className="connectOffer" role="group" aria-label="Join with this invite">
    <p className="connectAsk">Join <b>{host}</b> with this invite?</p>
    <div className="connectActions">
      <button className="primary" onClick={join}>Join</button>
      <button className="pill" onClick={dismiss}>Not now</button>
    </div>
  </div>;
}

// A connect link that was not used, and why; OK lets it go.
export function NotUsed({ host, why, dismiss }: { host: string; why: string; dismiss: () => void }) {
  return <div className="connectOffer" role="status">
    <p>{why}, so <b>{host}</b> was not used.</p>
    <button className="pill" onClick={dismiss}>OK</button>
  </div>;
}

// The sign-in buttons, the first offered one leading.
const SIGN_IN: Record<SignInMethod, [string, string]> = {
  github: ["Sign in with GitHub", "GitHub"],
  google: ["Sign in with Google", "Google"],
  email: ["Sign in with email", "Email"],
};

// A fresh Worker offers no sign-in until its GitHub client id is set: the one step, where the buttons would be.
export function SetupStep({ check }: { check: () => Promise<unknown> }) {
  const [checking, wait] = useState(false);
  return <div className="connectStep" role="status">
    <p className="connectAsk">One step left: turn on GitHub sign-in</p>
    <p>On GitHub, open Settings, Developer settings, OAuth Apps, and make an app with <b>Enable Device Flow</b> on.
      In Cloudflare, open this Worker&rsquo;s Settings, then Variables and Secrets, and add <code>GITHUB_CLIENT_ID</code> with
      that app&rsquo;s Client ID. The device flow needs no client secret.</p>
    <div className="connectActions">
      <button className="pill" disabled={checking} onClick={async () => {
        wait(true);
        try { await check(); } finally { wait(false); }
      }}><RefreshCw />{checking ? "Checking…" : "Check again"}</button>
    </div>
  </div>;
}

// `failed`: Connect's status could not be read (a mistyped server, say), so only the server setup is offered, open.
// `server`: the account server in effect (account_url), undefined until read; `reload` reads it again.
// `other`: the pairing door Settings adds to Other ways to connect.
export function SignIn({ failed = false, server, auth, readError, reload = () => {}, other, joining }: {
  joining?: boolean;
  failed?: boolean; server?: ConnectServer; auth?: ConnectAuth["auth"]; readError?: string; reload?: () => void;
  other?: React.ReactNode;
}) {
  const link = useContext(ConnectContext);
  const [setup, showSetup] = useState(failed);
  const [checkError, failCheck] = useState("");
  const unavailable = checkError || readError;
  const [challenge, set] = useState<ConnectChallenge>();
  const [finishing, finish] = useState(false);
  const [email, enter] = useState(false);
  const [busy, wait] = useState(false);
  const [error, fail] = useState("");
  // A Nova Connect another of the person's computers uses (account_url's found), until the person says Not now.
  const [passed, pass] = useState<string>();
  const generation = useRef(0);
  const github = useRef<string | undefined>(undefined);
  function abandon() {
    generation.current++;
    const attempt = github.current;
    github.current = undefined;
    if (attempt) void connect.signin_cancel(attempt).catch(() => {});
  }
  useEffect(() => abandon, []);
  function chooseServer() {
    const id = ++generation.current;
    return () => id === generation.current;
  }
  function cancel() {
    abandon();
    finish(false);
    set(undefined);
    wait(false);
    enter(false);
    fail("");
    link?.ask(undefined);
    link?.hold(undefined);
  }
  useEffect(() => {
    if (!challenge) return;
    const id = generation.current;
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    function stop(e: unknown) {
      if (!active || id !== generation.current) return;
      cancel();
      fail(reason(e));
    }
    if (challenge.provider === "google") {
      window.nova.googleSignin(challenge.client_id).then((result) => {
        if (active && !result.pending) link?.changed(result.status);
      }, stop);
      return () => { active = false; void window.nova.cancelGoogle(); };
    }
    if (challenge.provider !== "github") return;
    const { attempt } = challenge;
    const expires = Date.now() + challenge.expires_in * 1000;
    function schedule(seconds: number) {
      timer = setTimeout(async () => {
        if (Date.now() >= expires) return stop("Code expired. Sign in again.");
        try {
          const result = await connect.signin_poll({ attempt, phase: finishing ? "commit" : "prepare" });
          if (!active || id !== generation.current) return;
          if (result.pending && result.ready) finish(true);
          else if (result.pending) schedule(result.interval);
          else {
            github.current = undefined;
            link?.changed(result.status);
            if (!result.status.signed_in) stop("GitHub sign-in didn’t finish. Try again.");
          }
        } catch (e) { stop(e); }
      }, Math.min(seconds * 1000, expires - Date.now()));
    }
    // Commit only from the effect after Cancel has left the screen.
    schedule(finishing ? 0 : challenge.interval);
    return () => { active = false; clearTimeout(timer); };
  }, [challenge, finishing, link?.changed]);

  // The Nova Connect a linked computer of the person's uses, offered while none is set here, until Not now.
  const found = !failed && !challenge && !email && (needsServer(server) || auth === "unset") && server?.from === "none"
    && server.found !== passed ? server.found : undefined;
  // A profile request can retry a configured server. Only the button naming a discovered host can adopt it.
  useEffect(() => {
    if (!link?.asked || busy || failed || unavailable || link.offered || !server) return;
    if (!server.url || auth === "unset") return link.ask(undefined);
    if (auth === undefined) return;
    if (link.asked === "open" && !offeredSignIns(auth).includes("github")) return link.ask(undefined);
    if (challenge) return link.ask(undefined);
    if (auth?.length === 0) return;
    link.ask(undefined);
    enter(false);
    if (!offeredSignIns(auth).includes("github")) return fail("This server does not offer GitHub sign-in.");
    void submit({ provider: "github" });
  }, [link?.asked, link?.offered, busy, failed, unavailable, server, auth, challenge]);
  async function submit(start?: ConnectStart, code?: string) {
    if (busy) return;
    const id = ++generation.current;
    wait(true);
    fail("");
    try {
      if (start) {
        // Started for the person (the profile menu, a connect link, a held one): only a sign-in the server set up,
        // never one it would refuse. Otherwise the panel reads the server again and says the step left.
        let named;
        try {
          named = (await connect.auth()).auth;
        } catch (e) {
          if (id === generation.current) failCheck(reason(e));
          return;
        }
        if (id !== generation.current) return;
        if (!offeredSignIns(named).includes(start.provider)) {
          enter(false);
          return reload();
        }
        const next = await connect.signin_start(start);
        if (id !== generation.current) {
          if (next.provider === "github") void connect.signin_cancel(next.attempt).catch(() => {});
          return;
        }
        if (next.provider === "github") github.current = next.attempt;
        set(next);
      } else if (code !== undefined) {
        const result = await connect.signin_poll({ code });
        if (id === generation.current && !result.pending) link?.changed(result.status);
      }
    } catch (e) {
      if (id !== generation.current) return;
      fail(reason(e));
      link?.hold(undefined);
    } finally {
      if (id === generation.current) {
        if (start?.provider === "github") link?.ask(undefined);
        wait(false);
      }
    }
  }
  // Yes to an offered Nova Connect, or one typed in ConnectFirst: main.cjs checks its /health and gives the address to
  // save, then GitHub sign-in starts as if the person had pressed it. An invite the link carried waits in memory for
  // that sign-in.
  async function useOffered(offer: ConnectLink) {
    if (busy) return;
    const current = chooseServer();
    wait(true);
    fail("");
    // The offer replaced whatever sign-in was open: GitHub's starts next, never a leftover email form.
    enter(false);
    try {
      await adoptConnect(offer.host, window.nova.connectCheck, current);
      if (!current()) return;
      link?.hold(offer.fragment ? offer : undefined);
      link?.offer(undefined);
      failCheck("");
      showSetup(false);
      reload();
      link?.ask("github");
      const ready = await link?.refreshStatus();
      if (!current()) return;
      wait(false);
      if (ready !== false) await submit({ provider: "github" });
    } catch (e) {
      if (!current()) return;
      fail(reason(e));
      wait(false);
    }
  }
  const offered = challenge ? undefined : link?.offered;
  const dismiss = () => link?.offer(undefined);
  const use = offered && linkUse(offered, link?.status, failed, server);
  const refused = typeof use === "object" ? use.refused : "";
  if (offered && !refused && !(use === "wait" && unavailable)) return <section className="connectSign">
    <b>Nova Connect</b>
    {use === "adopt" && <ConnectOffer host={offered.host} current={server?.url} busy={busy}
      note={offered.fragment ? INVITE_NOTE : undefined} use={() => void useOffered(offered)} dismiss={dismiss} />}
    {error && <span className="red" role="status">{error}</span>}
  </section>;
  const unset = needsServer(server) || auth === "unset";
  // ConnectFirst says its own refusals, under its field.
  const first = unset && !failed && !challenge && !email && !found;
  return <section className="connectSign">
    <b>Nova Connect</b>
    {!failed && !challenge && <p>{CONNECT_LEAD}</p>}
    {offered && refused && <NotUsed host={offered.host} why={refused} dismiss={dismiss} />}
    {failed ? null : finishing ? <p role="status">Finishing sign-in…</p>
      : challenge?.provider === "github" ? <DeviceCode challenge={challenge} />
      : challenge?.provider === "google" ? <p>Finish signing in with Google in your browser.</p>
      : unavailable ? <div className="connectActions">
        <span role="alert">{unavailable}</span>
        <button className="sq row" disabled={busy} onClick={() => {
          failCheck("");
          enter(false);
          reload();
        }}>Retry</button>
      </div>
      : email ? <form className="connectActions" key={challenge ? "code" : "email"}
        onSubmit={(e) => {
          e.preventDefault();
          const value = String(new FormData(e.currentTarget).get("value")).trim();
          if (challenge) void submit(undefined, value);
          else void submit({ provider: "email", email: value });
        }}>
        <input autoFocus required name="value" type={challenge ? "text" : "email"}
          autoComplete={challenge ? "one-time-code" : "email"}
          placeholder={challenge ? "Code from email" : "Email address"} />
        <button disabled={busy} className="primary">{challenge ? "Verify code" : "Send code"}</button>
      </form> : found ? <ConnectOffer host={found} note={FOUND_NOTE} busy={busy}
        yes={<><GitHub />Sign in with GitHub</>} dismiss={() => pass(found)}
        use={() => void useOffered({ host: found })} />
      : unset ? <TwoDoors joining={joining} busy={busy} fail={fail} error={error} connect={(offer) => void useOffered(offer)} />
      : !server || auth === undefined ? <p>Checking sign-in…</p>
      : auth && !auth.length ? <SetupStep check={async () => reload()} />
      : <>
        <div className="connectActions">
          {offeredSignIns(auth).map((method, i) => <button key={method} className={i ? "pill" : "primary"} disabled={busy}
            onClick={() => method === "email" ? enter(true) : submit({ provider: method })}>
            {method === "github" && <GitHub />}{SIGN_IN[method][i ? 1 : 0]}
          </button>)}
        </div>
      </>}
    {!finishing && (email || challenge) && <button className="justify-self-start" onClick={cancel}>Cancel</button>}
    {error && !first && <span className="red" role="status">{error}</span>}
    <OtherWays open={setup} watch={!!other}>
    {other}
    {!challenge && !found && server && <ServerSetup server={server} open={setup} busy={busy}
      toggle={showSetup} fail={(why) => { wait(false); fail(why); }} beginSave={() => {
        wait(true);
        enter(false);
        failCheck("");
        return chooseServer();
      }} saved={async (url, current) => {
        // A server saved by hand replaces the one a held invite was for.
        link?.hold(undefined);
        reload();
        await link?.refreshStatus();
        if (!current()) return;
        wait(false);
        fail("");
        if (url) showSetup(false);
      }} />}
    <Headless />
    </OtherWays>
  </section>;
}

export function MachineIdentity({ machine: m }: { machine: ConnectMachine }) {
  return <div className="connectIdentity">
    <span className={"connectState " + m.state}>{m.state}</span>
    {m.fingerprint && <span>{m.this && m.state === "Pending" ? "Verification code" : "Fingerprint"} <code>{m.fingerprint}</code></span>}
    {m.state === "Pending" && <span>{m.this ? "Type this code on a computer this account already trusts if prompted."
      : m.linked ? "Already linked to this computer." : "Type the code " + m.name + " shows"}</span>}
  </div>;
}

export function RevokeDialog({ machine, changed, close }: {
  machine: ConnectMachine; changed: (s: ConnectStatus) => void; close: () => void;
}) {
  return <ActionDialog title={"Revoke access for " + machine.name + "?"} tone="danger"
    confirm="Revoke access" close={close} submit={async () => changed(await connect.revoke(machine.key))}>
    <p>This computer will lose access to shared threads and remote previews.</p>
    <code>{machine.fingerprint}</code>
  </ActionDialog>;
}

function WorkFolder() {
  const [revision, refresh] = useState(0);
  const list = useQuery<DesktopRpc["devices_list"][1]>("devices_list", {}, revision);
  const local = list.data?.devices.find(d => d.this);
  const [busy, saving] = useState(false);
  const [error, fail] = useState("");
  async function choose() {
    saving(true);
    fail("");
    try {
      const session = queries.submissionSession;
      const folder = await window.nova.folder(false);
      if (!folder || session.aborted) return;
      await rpc("devices_set_folder", { folder });
      refresh(n => n + 1);
    } catch (e) {
      fail(reason(e));
    } finally {
      saving(false);
    }
  }
  if (list.error) return <small className="red" role="alert">{list.error}</small>;
  if (!local?.key) return null;
  return <div className="connectActions col-span-full">
    <div className="min-w-0 flex-1">
      <b className="block truncate" title={local.folder}>{local.folder || "No work folder"}</b>
      <p>Linked computers can see this path and request work here. Replies use the thread’s own project folder.</p>
    </div>
    <button className="pill" disabled={busy} onClick={choose}>
      {local.folder ? "Change work folder" : "Choose work folder"}
    </button>
    {error && <small role="alert" className="red">{error}</small>}
  </div>;
}

// `pairing`: Settings' pairing-code door, kept under Other ways to connect.
export function ConnectPanel({ machines, active, pairing, joining }: {
  joining?: boolean;
  machines: Data[]; active?: (run: Data) => React.ReactNode; pairing?: React.ReactNode;
}) {
  const link = useContext(ConnectContext)!;
  const [saved, savedServer] = useState(0);
  // A new address or retry must not offer the previous check's methods while the new read is pending.
  const server = useQuery<ConnectServer>("account_url", {}, 0, { session: String(saved) });
  const signIns = useQuery<ConnectAuth>(server.data?.url && !link.status?.signed_in ? "connect.auth" : "",
    {}, 0, { workspace: server.data?.url ?? undefined, session: String(saved) });
  const [filter, select] = useState("All");
  const [revoking, confirm] = useState<ConnectMachine>();
  const [checking, check] = useState(false);
  const refreshComputers = async () => {
    check(true);
    queries.refresh(["machines", "remote_jobs", "detail", "owner_models"]);
    try {
      await link.refreshStatus();
      keep({});
    } finally { check(false); }
  };
  const [adding, add] = useState(false);
  const [cards, keep] = useState<Record<string, CapabilityCard | string>>({});
  const probe = (key: string) =>
    rpc("machine_capabilities", { device: key }).then(
      (card) => keep((all) => ({ ...all, [key]: card })),
      (e) => keep((all) => ({ ...all, [key]: reason(e) })),
    );
  const visible = machines.filter((m) => filter === "All" || m.online === (filter === "Online"));
  // Signed in, a connect link may only join, with its invite, the server this computer waits on (SignIn asks the rest).
  const offer = link.status?.signed_in ? link.offered : undefined;
  const use = offer && linkUse(offer, link.status, false, server.data);
  return <div className="connectPanel">
    {link.error && <div className="connectActions red">{link.error}
      <button className="pill" onClick={link.refreshStatus}>Retry</button>
    </div>}
    {link.status?.signed_in ? <div className="connectActions">
      <b>Nova Connect</b><span className="muted">{link.status.person?.email}</span>
      {!link.status.bound && <span>{link.status.machine?.state === "Revoked"
        ? "Access revoked" : WAITING_ALLOW}</span>}
      {link.status.bound && <>
        <button className="pill ml-auto" disabled={checking} onClick={refreshComputers}>
          <RefreshCw />{checking ? "Checking…" : "Refresh computers"}
        </button>
        <button className="pill" onClick={() => add(true)}>Add a device</button>
      </>}
    </div> : link.status || link.error ? <SignIn joining={joining} failed={!link.status} server={server.data} other={pairing}
      readError={server.error || signIns.error} auth={signIns.data?.auth} reload={() => savedServer((n) => n + 1)} />
      : <p>Checking computers…</p>}
    {(link.status?.signed_in || !(link.status || link.error)) &&
      <OtherWays watch={!!pairing}>{pairing}<Headless /></OtherWays>}
    {offer && use === "join" && <JoinOffer host={offer.host} dismiss={() => link.offer(undefined)} join={() => {
      link.hold(offer);
      link.offer(undefined);
    }} />}
    {offer && typeof use === "object" && <NotUsed host={offer.host} why={use.refused}
      dismiss={() => link.offer(undefined)} />}
    {link.status?.signed_in && !link.status.bound && link.status.machine?.state === "Pending" &&
      <Suspense fallback={null}><JoinDevice invite={inviteFor(link.invite, server.data)}
        took={() => link.hold(undefined)} /></Suspense>}
    {active && <div className="flex">
      <Segments name="Connection" options={["All", "Online", "Offline"]} value={filter} onChange={select} />
    </div>}
    {!visible.length && <p>No matching computers.</p>}
    {visible.map((m) => {
      const peer: ConnectMachine | undefined = m.connection;
      const card = typeof cards[m.key] === "object" ? (cards[m.key] as CapabilityCard) : undefined;
      const failed = typeof cards[m.key] === "string" ? (cards[m.key] as string) : "";
      const os = card?.os || peer?.os || m.capabilities?.os;
      const providers: Data[] = card ? card.installed_clis.map((id) => ({ id })) : m.providers || [];
      const ram = m.capabilities?.ram_free_mb;
      const shown = machineWord(peer ?? { online: !!m.online, seen_at: m.seen_at });
      return <section className="connectCard" key={m.key}>
        <div className="connectActions">
          <span className="connectIcon"><Computer /></span>
          <div className="min-w-0 grow">
            <b className="block truncate" title={m.name}>{m.name}</b>
            <p>{[m.this && !peer ? "This computer" : m.form_label, os === "macos" ? "macOS" : os && label(os), m.capabilities?.arch,
              peer?.version && peer.status !== "update" && "Nova " + peer.version]
              .filter(Boolean).join(" / ")}</p>
          </div>
          {card && !m.this ? <Badge>{rungName(card.transport_rung)}</Badge>
            : (peer?.transport || m.transport) && !m.this && <Badge>{peer?.transport || label(m.transport)}</Badge>}
          {peer?.rtt_ms != null && <code>{peer.rtt_ms} ms</code>}
          <span className={"machineState " + shown.tone}>{shown.word}</span>
        </div>
        {peer?.reason && <p className="connectReason">{peer.reason}</p>}
        {peer && <div className="connectActions">
          {peer.state === "Pending" ? <MachineIdentity machine={peer} />
            : <details className="connectDetail"><summary>Details</summary><MachineIdentity machine={peer} /></details>}
          {link.status?.bound && !peer.this && (peer.state === "Active"
            ? <button className="pill" onClick={() => confirm(peer)}>Revoke</button>
            : <Admit machine={peer} busy={link.busy} update={link.update} />)}
        </div>}
        <div className="connectActions connectProviders">
          <span>Provider CLIs</span>
          {providers.length ? providers.map((v: Data) => <Badge key={v.id}>{label(v.name || v.id)}</Badge>)
            : <span className="muted">{card || m.capabilities ? "None installed" : "Unavailable"}</span>}
          {!m.this && <button className="pill ml-auto" onClick={() => probe(m.key)}>
            <RefreshCw />
            Refresh card
          </button>}
          {failed && <small className="red" role="alert">{failed}</small>}
        </div>
        {active && m.this && <WorkFolder />}
        {!m.this && peer?.state === "Active" && <Suspense fallback={null}><TestConnection key={m.key} machine={m.key}
          about={{ name: m.name, word: shown.word, reason: peer.reason || "" }} /></Suspense>}
        {active && <>
          <div className="connectStats">
            <span>Active runs <b>{m.running.length}</b></span>
            <span>Queued <b>{m.queued}</b></span>
            {m.online && ram > 0 && <span>Free RAM <b>{(ram / 1024).toFixed(1)} GB</b></span>}
            {!m.this && !!m.seen_at && <span className="ml-auto">Last seen <Stamp at={m.seen_at} /></span>}
          </div>
          {m.running.map(active)}
        </>}
      </section>;
    })}
    {revoking && link.status?.bound && createPortal(<RevokeDialog machine={revoking} changed={link.changed}
      close={() => confirm(undefined)} />, document.body)}
    {adding && createPortal(<Suspense fallback={null}><AddDevice close={() => add(false)} changed={link.changed} />
    </Suspense>, document.body)}
  </div>;
}
