import { createRoot } from "react-dom/client";
import { imageFiles, imagePrompt, pasteImages } from "./images";
import { createPortal } from "react-dom";
import {
  useState,
  useEffect,
  useRef,
  useLayoutEffect,
  useCallback,
  useMemo,
  lazy,
  Suspense,
} from "react";
import {
  Search,
  Settings2,
  Clock,
  Plug,
  PenLine,
  LayoutGrid,
  PanelLeft,
  Star,
  Check,
  Ellipsis,
  Pin,
  ChevronDown,
  ChevronRight,
  ArrowUp,
  Square,
  FolderOpen,
  Monitor,
  GitBranch,
  Plus,
  AtSign,
  Slash,
  FileCode2,
  Code2,
  ScanSearch,
  GitPullRequest,
  PanelRight,
  AlertCircle,
  Ring,
  Ping,
  Shimmer,
  MessageSquare,
  Archive,
  X,
  RefreshCw,
  Sliders,
  Avatar,
  Artifact,
  ImageGlyph,
  Activity,
  SquarePen,
  Repo,
  Worktree,
  CheckCircle,
  ArrowLeft,
  GitHub,
  Lightning,
  Reset,
  ProjectMark,
  ModeGlyph,
  patterns,
  tones,
  toneName,
  toolIcons,
} from "./icons";
import { ms, setMotion } from "./motion";
import * as places from "./history";
import type { PanelImperativeHandle } from "react-resizable-panels";
import { Menu, Item, currentMode, pointOf, under, type Mode, type Modes, type Point } from "./menu";
import { Admit, ConnectContext, destinations, HandoffItem, previewUrl, profileOf, promptLocation, useConnect } from "./connect";
import mark from "../../docs/design/v2/brand/orbital-aperture.svg?raw";
import {
  call,
  initial,
  rpc,
  reason,
  useQuery,
  tools,
  olderModels,
  modelLabels,
  visibleProviders,
  samePick,
  said,
  label,
  via,
  type Home,
  type Last,
  type Data,
  type Prefs,
  type Panel,
  type Change,
  type Model,
  type Provider,
  type Thread,
  type TurnArtifact,
  type DesktopRpc,
} from "./api";
import { Bot, ChannelTile, PilotModel, pilotPlaceholder, pages, center, customize, rank, useScore, loadScore, syncMarks } from "./roster";
// The pages and Settings are not drawn at launch: they load after the first paint, before anyone opens one.
const loadPages = () => import("./pages");
const Station = lazy(() => loadPages().then((m) => ({ default: m.Station })));
const Settings = lazy(() => loadPages().then((m) => ({ default: m.Settings })));
const ThreadActions = lazy(loadPages);
const RoomInvite = lazy(() => import("./room_invite"));
const Switches = lazy(() => import("./switches"));
// Each agent's own mark: it loads with the pages, after the first paint.
let Logo: typeof import("./connectors_logos").ProviderLogo | undefined;
export const loadLogo = () => import("./connectors_logos").then((m) => (Logo = m.ProviderLogo));
export const Glyph = ({ id }: { id?: string }) => (Logo && id ? <Logo id={id.split("@")[0]} className="glyph" /> : null);
import {
  Message,
  Visual,
  Steps,
  WaitingOn,
  waitingOn,
  runningCommand,
  ArtifactChip,
  artifactGlyph,
  artifactsByTurn,
  chipLabel,
  liveVerb,
  Working,
  PilotLive,
  pilotVerb,
  workLog,
  duration,
  loadMarkdown,
  Follow,
  ProjectFiles,
  Host,
  OfflineBanner,
  notify,
  toastTime,
  errorTime,
  Toasts,
  loadToasts,
  endsStream,
} from "./message";
// The resizable panes are not needed for the first paint: it lays the same panes out with plain CSS widths, and the
// panes library takes them over the moment it loads. What each pane holds is portalled into a host node that never
// changes, so the takeover moves its DOM without remounting anything in it.
let panes: Pick<typeof import("react-resizable-panels"), "Group" | "Panel" | "Separator"> | undefined;
const loadPanes = () =>
  import("react-resizable-panels").then(({ Group, Panel, Separator }) => (panes = { Group, Panel, Separator }));
const host = () => Object.assign(document.createElement("div"), { className: "slot" });
function Slot({ host }: { host: HTMLElement }) {
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => ref.current!.append(host), [host]);
  return <div ref={ref} className="slot" />;
}
// Tools, the Overview and a turn's changed files are not drawn at launch: they load after the first paint.
const loadBench = () => import("./workbench");
const Workbench = lazy(() => loadBench().then((m) => ({ default: m.Workbench })));
const Overview = lazy(() => loadBench().then((m) => ({ default: m.Overview })));
const Changed = lazy(() => loadBench().then((m) => ({ default: m.Changed })));
const SideThreads = lazy(() => loadBench().then((m) => ({ default: m.SideThreads })));
// The in-app update and secondary popups ride the same after-first-paint load (workbench.tsx re-exports them).
const UpdateHost = lazy(() => loadBench().then((m) => ({ default: m.UpdateHost })));
const Popups = lazy(() => loadBench().then((m) => ({ default: m.Popups })));
import { windowsOf } from "./quota_windows";
const Quota = lazy(() => import("./quota").then(m => ({ default: m.Quota })));
const Footer = lazy(() => import("./quota").then(m => ({ default: m.Footer })));
const PlanBreakdown = lazy(() => import("./quota").then(m => ({ default: m.PlanBreakdown })));
const Session = lazy(() => import("./session"));
// The Ctrl+K palette is cmdk's Command, for its keyboard, focus and screen-reader wiring. It is not needed at
// launch, so it loads after the first paint, or the first time the palette opens.
let palette: Pick<typeof import("cmdk"), "Command"> | undefined;
const loadPalette = () => import("cmdk").then(({ Command }) => (palette = { Command }));
// Ranked as cmdk ranks (letters in order, word starts and the other words count) once its scorer is in; before
// then a plain substring match. rank hands back the very list it was given when it cannot score yet.
export function ranked<T>(items: T[], query: string, words: (item: T) => string[]) {
  const q = query.trim();
  const out = rank(items, q, words);
  return q && out === items
    ? items.filter((item) => words(item).some((w) => w.toLowerCase().includes(q.toLowerCase())))
    : out;
}
import "./theme.css";

const empty: Home = {
  projects: [],
  workbench: { threads: [] },
  pilots: [],
  spaces: [],
  channels: [],
  pending: [],
};
const starters = [
  {
    icon: ScanSearch,
    name: "Explore this project",
    note: "Map the code and explain how it works",
    prompt:
      "Explore this project and explain its architecture, entry points and tests.",
  },
  {
    icon: Code2,
    name: "Build a feature",
    note: "Plan a change and implement it",
    prompt: "Help me plan and implement ",
  },
  {
    icon: GitPullRequest,
    name: "Review changes",
    note: "Check the working tree for risks",
    prompt: "Review my working tree for bugs, regressions and missing tests.",
  },
];
// Display names only. Keep the provider's exact effort IDs for requests and defaults.
function effortLabel(effort: string, levels: string[]) {
  if (levels.join() === "low,medium,high,xhigh,max") {
    if (effort === "xhigh") return "Max";
    if (effort === "max") return "Ultracode";
  }
  if (effort === "xhigh") return "X-high";
  return effort.charAt(0).toUpperCase() + effort.slice(1);
}
const commandIcon = (c: string): React.ComponentType =>
  toolIcons[c] ||
  (c === "New thread"
    ? SquarePen
    : c === "Settings"
      ? Settings2
      : c === "Artifacts"
        ? Artifact
        : center.includes(c)
          ? LayoutGrid
          : customize.includes(c)
            ? Sliders
            : MessageSquare);
const themes = ["light", "dark", "system"];
const mac = /Mac/.test(navigator.platform);
// One press of a side button arrives twice on Windows (the mouse event and the app command): it steps once.
const pressed = places.navGate(80);
function useSystemDark() {
  const query = "(prefers-color-scheme: dark)";
  const [dark, set] = useState(() => matchMedia(query).matches);
  useEffect(() => {
    const q = matchMedia(query);
    const on = () => set(q.matches);
    q.addEventListener("change", on);
    return () => q.removeEventListener("change", on);
  }, []);
  return dark;
}
function Elapsed({
  seconds,
  start,
}: {
  seconds: number;
  start?: number | null;
}) {
  const [now, tick] = useState(Date.now);
  useEffect(() => {
    if (!start) return;
    // One wake a second, on the second's boundary: a frame loop here kept the window drawing all turn.
    const wait = () => 1000 - ((Date.now() - start) % 1000);
    let id = window.setTimeout(function next() {
      tick(Date.now());
      id = window.setTimeout(next, wait());
    }, wait());
    return () => clearTimeout(id);
  }, [start]);
  const n = start ? Math.max(0, Math.floor((now - start) / 1000)) : seconds;
  return (
    <span className="num">{duration(n)}</span>
  );
}
// Working and Waiting move, every row of them; the rest hold still.
function Status({ status }: { status: string }) {
  const Icon = (
    {
      NeedsYou: AlertCircle,
      Waiting: Ping,
      Done: CheckCircle,
      Failed: X,
      Stopped: Square,
    } as Data
  )[status];
  return (
    <span
      className={status}
      title={status === "NeedsYou" ? "Needs you" : status}
    >
      {Icon ? <Icon /> : <Ring still={status !== "Working"} />}
    </span>
  );
}
export type RowState = "NeedsYou" | "Working" | "Waiting" | "Failed" | "Stopped" | "Done" | "Idle";
// A thread row's corner state, derived on every draw and never stored: Needs you, then Working or Waiting from the
// live run, then Failed, Stopped or Done while the thread last changed after the person last saw it (the open thread
// is seen), else Idle, which shows only how long ago it last moved. Opened Done threads are not settled for the person.
// When the chat lists files, as the key of one read: a thread's own folder, or the project while Search or an @
// mention picks a file. A thread with no folder has no files to list. The key moves with the folder, a picker
// opening and the count of changed files, so a new file shows up without rereading on every step.
export function fileListing(o: { thread?: string; workspace?: string; project?: string; picking: boolean; changed: number }) {
  if (o.workspace === "" || !(o.workspace || (o.picking && (o.thread || o.project)))) return null;
  return JSON.stringify([o.thread, o.workspace, o.project, o.picking, o.changed]);
}
// A reread that lists the same files keeps the list it had, so what is built from it is built once.
export function steadyList(last: string[] | undefined, next: string[] | undefined) {
  return last && next && last.length === next.length && last.every((f, i) => f === next[i]) ? last : next;
}
export function rowState(t: { status: string; last_at_ms?: number }, needs: boolean, seenAt = 0, open = false): RowState {
  if (needs) return "NeedsYou";
  if (t.status === "Working" || t.status === "Waiting") return t.status;
  const unseen = !open && (t.last_at_ms ?? 0) > seenAt;
  return unseen && (t.status === "Failed" || t.status === "Stopped" || t.status === "Done") ? t.status : "Idle";
}
// A turn waiting on its side threads is still running: Stop shows and Control counts it with the working ones.
export const inTurn = (status?: string) => status === "Working" || status === "Waiting";
// The open thread is in a turn by its row in the list, its live reply, a send still in flight, or its own detail's
// running turn: a Pilot's DM has no row in the list, and its call returns once the run starts.
export function threadRunning(thread: string | undefined, o: { status?: string; streaming?: boolean; asked?: boolean; detail?: Data }) {
  const started = !!thread && o.detail?.thread_id === thread && o.detail.turn_started_at_ms != null;
  return inTurn(o.status) || !!o.streaming || !!o.asked || started;
}
// A send that failed gives its words back to its own thread: the open composer, or that thread's draft for when the
// person comes back. Words typed since are never overwritten.
export function giveBack(said: string, id: string, open: string | undefined, drafts: Map<string, string>,
  type: (next: (now: string) => string) => void) {
  if (open === id) type((now) => now || said);
  else if (!drafts.get(id)) drafts.set(id, said);
}
// How long a DM send stays in flight after its call returns while the run is not yet seen: a run this computer never
// hears about must not leave Stop up for good.
const LAUNCH_GRACE_MS = 15_000;
// Where a model pick lands: an open thread keeps it for itself, New thread also makes it the app's default, and any
// other composer (a task from a channel) uses it for its next send only.
export const pickScope = (thread?: string, task?: boolean, newThread?: boolean) =>
  thread && !task ? "thread" : newThread ? "default" : "draft";
// What an open thread's composer shows: the person's pick there, else the seat the thread runs on (`detail.seat`), on
// the app's default model for that agent when the seat names none. Never the app's pick for New thread.
export const threadPick = (seat?: Data, kept?: Data, fallback?: Data) =>
  kept || (!seat?.agent || (!seat.model && fallback?.provider === seat.agent)
    ? fallback
    : { provider: seat.agent, model: seat.model, effort: seat.effort });
// Why a send on another agent cannot go: a thread on another computer stays with its agent. On this computer the pick
// is the answer, and the send hands the new agent the turns it missed with nothing to confirm.
export function switchNote(from: string | undefined, to: string, computer?: string) {
  if (computer && from && from !== to) return computer + " runs this thread on " + label(from) + ". Pick " + label(from) + " to send.";
}
// The providers a chosen computer offers: all of them on this computer, or when it has not said (`undefined`).
// An explicitly advertised empty list (`[]`) offers none.
export const offered = <P extends { id: string }>(list: P[], there?: { id: string }[]) =>
  there ? list.filter((p) => there.some((o) => o.id === p.id)) : list;
// Why New thread cannot send to the chosen computer: it does not run the picked agent, or none set up here.
export function offerNote(list: { id: string }[], current = "", there?: { id: string }[], name = "That computer") {
  if (!there || there.some((o) => o.id === current)) return;
  return offered(list, there).length
    ? name + " does not run " + label(current) + ". Pick another model."
    : name + " runs none of the agents set up here. Choose another computer.";
}
// A failed handoff that was sent again reads once, as the new send: its divider, the message copy after it and that
// turn's rows are not drawn (docs/CORE-API.md, "Send again"; Store::resent_messages finds the same copy).
export function dropResent(rows: Data[]) {
  const run = (r: Data) => {
    try {
      return JSON.parse(r.body)?.run;
    } catch {}
  };
  const gone = new Set<number>();
  rows.forEach((again, a) => {
    if (again.kind !== "context_handoff_again") return;
    const h = rows.findLastIndex((r, i) => i < a && r.kind === "context_handoff" && run(r) === run(again));
    const c = rows.findIndex((r, i) => i > h && i < a && r.role === "user");
    if (h < 0 || c < 0) return;
    gone.add(rows[h].id);
    for (let i = c; i < a && (i === c || rows[i].role !== "user"); i++) gone.add(rows[i].id);
  });
  return gone.size ? rows.filter((r) => !gone.has(r.id)) : rows;
}
// Whose plan the gauges under an open thread show: the thread's own agent (`detail.limits`), else the chip's.
export const planOf = (bars?: Data[], chip?: string) => bars?.[0]?.provider || chip;
// How long ago a thread last moved, in one unit: now, 9m, 2h, 1d.
export function ago(at?: number, now = Date.now()) {
  const s = Math.max(0, (now - (at || now)) / 1000);
  return s < 60 ? "now" : s < 3600 ? Math.floor(s / 60) + "m" : s < 86400 ? Math.floor(s / 3600) + "h" : Math.floor(s / 86400) + "d";
}
// A channel's or a Pilot's sidebar row: its tile, its name with when it last moved and a dot while unread, and its
// newest message (`quiet` when nothing has been said).
export function Room({ face, name, last, quiet, open, ...rest }: {
  face: React.ReactNode; name: string; last?: Last | null; quiet: string; open: boolean;
} & React.ButtonHTMLAttributes<HTMLButtonElement>) {
  return (
    <button className="wide pilotLink" aria-pressed={open} {...rest}>
      {face}
      <span className="room">
        <b>{name}</b>
        {last && <time>{ago(last.timestamp)}</time>}
        {!open && !!last?.unread && <i className="dot" />}
        <small>{last ? said(last) : quiet}</small>
      </span>
    </button>
  );
}
// When a plan window resets: in 1h 20m within a day, else its weekday and time.
const resets = (at: number, now = Date.now()) =>
  at - now < 86400000
    ? "in " + duration(Math.round((at - now) / 60000) * 60).replace(/ 0s$/, "")
    : new Date(at).toLocaleString([], { weekday: "short", hour: "numeric", minute: "2-digit" });
// A row settled or archived from the sidebar slides out on a spring (motion/mini) before it moves. If the action
// fails, or the row is still there once the list has caught up, it comes back.
function leave(row: Element | null, then: () => Promise<unknown>) {
  const el = row as HTMLElement | null;
  if (!el || matchMedia("(prefers-reduced-motion: reduce)").matches) return void then();
  el.dataset.leaving = "";
  const back = () => {
    delete el.dataset.leaving;
    el.getAnimations().forEach((a) => a.cancel());
    el.style.removeProperty("opacity");
    el.style.removeProperty("transform");
  };
  void Promise.all([import("motion/mini").then(({ animate }) => animate), import("motion").then(({ spring }) => spring)])
    .then(([animate, spring]) =>
      animate(el, { opacity: [1, 0], transform: ["translateX(0)", "translateX(-12px)"] },
        { type: spring, visualDuration: 0.22, bounce: 0 }))
    .catch(() => {})
    .then(then)
    .then(() => setTimeout(() => el.isConnected && back(), 4000), back);
}
// A tool call to approve, or an agent's questions: those pop up over the composer one at a time, each answer a tile,
// and go back together.
export function Approval({
  question,
  refresh,
}: {
  question: Data;
  refresh: () => void;
}) {
  const { item: q, fields, vendor } = question;
  const [at, go] = useState(0);
  const count: number = fields?.length ?? 0;
  const last = count <= 1 || at === count - 1;
  // The next question opens only once this one is answered; the browser says what is missing.
  const next = (form: HTMLFormElement) => {
    const set = form.querySelectorAll("fieldset")[at];
    const missing = [...(set?.elements ?? [])].find((el) => !(el as HTMLInputElement).checkValidity());
    if (missing) (missing as HTMLInputElement).reportValidity();
    else go(at + 1);
  };
  const answer = async (decision: string, answers?: Data) => {
    await call("answer", {
      decision,
      id: q.id,
      thread: String(q.thread_id),
      answers,
    });
    refresh();
  };
  return (
    <form
      className={fields ? "approval ask enter" : "approval"}
      onSubmit={(e) => {
        e.preventDefault();
        const f = new FormData(e.currentTarget);
        answer(
          vendor ? "reply" : "allow",
          Object.fromEntries(
            (fields || []).map((v: Data) => [
              v.id,
              v.type === "picks" ? f.getAll(v.id) : f.get(v.id),
            ]),
          ),
        );
      }}
    >
      {fields ? (
        <div className="askHead">
          <b>{vendor ? "Question" : q.label}</b>
          {count > 1 && <span className="askStep num">{at + 1 + " of " + count}</span>}
        </div>
      ) : (
        <b>{/exitplanmode/i.test(q.tool) ? "Leave plan mode" : q.label}</b>
      )}
      {!vendor && question.once && <p>{question.once}</p>}
      {fields ? (
        fields.map((v: Data, i: number) => (
          <fieldset key={v.id} hidden={i !== at}>
            <legend>{v.label}</legend>
            {v.options ? (
              v.options.map((o: string) => (
                <label key={o} className="askOption">
                  <input
                    required={v.type === "pick"}
                    type={v.type === "pick" ? "radio" : "checkbox"}
                    name={v.id}
                    value={o}
                  />
                  <span>{o}</span>
                </label>
              ))
            ) : (
              <input required name={v.id} />
            )}
          </fieldset>
        ))
      ) : !vendor ? (
        <pre>{JSON.stringify(q.input, null, 2)}</pre>
      ) : (
        <p>Private answers cannot be entered here.</p>
      )}
      <div className="flex justify-end gap-2">
        <button type="button" onClick={() => answer("deny")}>
          Decline
        </button>
        {!vendor && question.once === null && (
          <button type="button" onClick={() => answer("always")}>Always allow</button>
        )}
        {at > 0 && <button type="button" onClick={() => go(at - 1)}>Back</button>}
        {last ? (
          <button disabled={vendor && !fields} className="primary">
            {vendor ? "Send answers" : "Approve"}
          </button>
        ) : (
          <button type="button" className="primary" onClick={(e) => next(e.currentTarget.form!)}>Next</button>
        )}
      </div>
    </form>
  );
}
// The effort picker's head: effort's bolt with the permission mode in force beside it as one glyph, the level over
// the model's name (which opens the full list), and Reset to the recommended level. The glyph opens the provider's
// own modes in the picker's body.
export function PickHead({ level, model, mode, modes, showModes, list, reset, trigger }: {
  level: string;
  model: string;
  mode?: Mode;
  modes: boolean;
  showModes: (on: boolean) => void;
  list: () => void;
  reset?: () => void;
  trigger?: React.Ref<HTMLButtonElement>;
}) {
  return (
    <div className="pickHead">
      <span className="pickLead">
        <span className="pickIcon" aria-hidden>
          <Lightning />
        </span>
        {mode && (
          <button
            ref={trigger}
            type="button"
            className="pickMode"
            data-kind={mode.kind}
            aria-label={"Permissions: " + mode.label}
            aria-pressed={modes}
            title={mode.label + " (Shift+Tab)"}
            onClick={() => showModes(!modes)}
          >
            <ModeGlyph kind={mode.kind} />
          </button>
        )}
      </span>
      <div className="pickTitle">
        <b>{level}</b>
        <button className="pickModel" onClick={list}>
          <span className="truncate">{model}</span>
          <ChevronRight />
        </button>
      </div>
      <button className="pickReset" title="Back to the recommended effort" disabled={!reset} onClick={reset}>
        <Reset />
      </button>
    </div>
  );
}
// A provider's permission modes by their own names, one slot each, in place of the effort slider. A pick is kept for
// the provider, so it is set once; Shift+Tab steps to the next mode, as it does in the CLIs.
export function ModeSlots({ access, current, pick, step }: {
  access: Modes;
  current: Mode;
  pick: (id: string) => void;
  step: (id: string) => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    ref.current?.querySelector<HTMLElement>("[aria-checked=true]")?.focus({ preventScroll: true });
  }, []);
  return (
    <div
      ref={ref}
      className="modeSlots"
      role="radiogroup"
      aria-label="Permissions"
      onKeyDown={(e) => {
        if (e.key !== "Tab" || !e.shiftKey) return;
        e.preventDefault();
        e.stopPropagation();
        step(access.modes[(access.modes.findIndex((m) => m.id === current.id) + 1) % access.modes.length].id);
      }}
    >
      {access.modes.map((m) => (
        <button
          key={m.id}
          type="button"
          className="item"
          role="radio"
          data-kind={m.kind}
          aria-checked={m.id === current.id}
          data-current={m.id === current.id || undefined}
          title={m.detail}
          onClick={() => pick(m.id)}
        >
          <ModeGlyph kind={m.kind} />
          <span className="itemText">
            <span className="truncate">{m.label}</span>
            <small className="truncate">{m.detail}</small>
          </span>
          {m.id === current.id && <Check className="itemCheck" />}
        </button>
      ))}
    </div>
  );
}
export { olderModels };
// The composer and Pilot editor share the picker. Only the composer changes account defaults.
export function ModelPicker({
  provider, providers, model, effort, selectModel, close, at, stars = [], save, sub,
  mode, moding = false, showModes = () => {}, modeTrigger, children,
}: {
  provider: Provider;
  providers: Provider[];
  model: Model;
  effort: string;
  selectModel: (p: Provider, m: Model, effort?: string) => void;
  close: () => void;
  at?: Point;
  stars?: string[];
  save?: (patch: Partial<Prefs>) => void;
  sub?: (id: string) => Data | undefined;
  mode?: Mode;
  moding?: boolean;
  showModes?: (on: boolean) => void;
  modeTrigger?: React.Ref<HTMLButtonElement>;
  children?: React.ReactNode;
}) {
  const [listing, list] = useState(false);
  const [olderOpen, openOlder] = useState<string[]>([]);
  function modelRow(p: Provider, m: Model) {
    const key = p.id + "/" + m.id,
      star = stars.includes(key);
    return (
      <div className="flex modelRow" key={key}>
        <button
          className="grow"
          data-current={samePick(provider, model, p, m) || undefined}
          onClick={() => {
            selectModel(p, m);
            list(false);
          }}
        >
          <span className="truncate">{modelLabels(p.models).get(m.id) || m.name}</span>
          {samePick(provider, model, p, m) && <Check />}
        </button>
        {save && <button
          aria-pressed={star}
          title="Favorite model"
          onClick={() =>
            save({
              stars: star
                ? stars.filter((k) => k !== key)
                : [...stars, key],
            })
          }
        >
          <Star />
        </button>}
      </div>
    );
  }
  return (
    <Menu label="Model" keepOpenOnPick className="picker" at={at} close={close}>
      <div className="pickBody">
        {listing ? (
          <>
            <div className="pickBar">
              <button title="Back to effort" onClick={() => list(false)}>
                <ArrowLeft />
              </button>
              <b>Select model</b>
            </div>
            <div className="scroll pickList">
              {stars.length > 0 && <h4>Favorites</h4>}
              {providers.flatMap((p) =>
                p.models
                  .filter((m) => stars.includes(p.id + "/" + m.id))
                  .map((m) => modelRow(p, m)),
              )}
              {providers.filter((p) => p.models.length).map((p) => {
                const old = olderModels(p.models);
                const rest = p.models.filter((m) => !stars.includes(p.id + "/" + m.id));
                const shown = olderOpen.includes(p.id) || (provider.id === p.id && old.has(model?.id));
                return (
                  <section key={p.id} className="pickProvider">
                    <h4>
                      {p.name}
                      <small>{sub?.(p.id)?.plan || sub?.(p.id)?.name || p.plan}</small>
                    </h4>
                    {rest.filter((m) => !old.has(m.id)).map((m) => modelRow(p, m))}
                    {rest.some((m) => old.has(m.id)) && (
                      <>
                        <button type="button" className="olderToggle" aria-expanded={shown}
                          onClick={() => openOlder(shown ? olderOpen.filter((id) => id !== p.id) : [...olderOpen, p.id])}>
                          <ChevronRight className="caret" />
                          Older models
                        </button>
                        {shown && rest.filter((m) => old.has(m.id)).map((m) => modelRow(p, m))}
                      </>
                    )}
                  </section>
                );
              })}
            </div>
          </>
        ) : (
          <>
            <PickHead
              level={effort ? effortLabel(effort, model.efforts) : "Model"}
              model={(model.label || model.name || model.id).replace(/ \(default\)$/i, "")}
              mode={mode}
              modes={moding}
              showModes={showModes}
              list={() => list(true)}
              reset={!model?.recommended || effort === model.recommended
                ? undefined
                : () => selectModel(provider, model, model.recommended)}
              trigger={modeTrigger}
            />
            {children ? children : (model?.efforts.length ?? 0) > 1 && (
              <Effort levels={model.efforts} value={effort} pick={(e) => selectModel(provider, model, e)} />
            )}
          </>
        )}
      </div>
    </Menu>
  );
}
// Where a press at `x` falls on an effort track (`left`, `width`) of `n` stops, as a fractional stop: the knob's centre
// rests half a knob (theme.css --knob-size) in from each end, so the stops are read from there.
export function effortStop(x: number, left: number, width: number, knob: number, n: number) {
  const edge = knob / 2;
  return Math.min(1, Math.max(0, (x - left - edge) / (width - 2 * edge))) * (n - 1);
}
type EffortTrack = {
  getBoundingClientRect(): { left: number; width: number };
  style: { setProperty(name: string, value: string): void };
  toggleAttribute(name: string, on: boolean): unknown;
};
// How far past the midpoint between two stops the pointer goes before the lit stop changes, in stops.
const EFFORT_HYSTERESIS = 0.1;
// The knob's lag behind the pointer while dragged (an exponential ease's time constant, in ms).
const EFFORT_FOLLOW = 50;
// A drag of the effort knob, kept off layout and off React: the track is measured once when pressed, a move only aims,
// and once a frame the knob eases toward the pointer by --i on the track (the knob and fill slide on the compositor,
// with data-drag turning their CSS glide off meanwhile). `near` hears the lit stop when it changes. Let go, the knob
// glides onto that stop.
export function effortDrag(
  near: (stop: number | undefined) => void,
  frame: (f: (t: number) => void) => unknown = (f) => requestAnimationFrame(f),
) {
  type Held = {
    el: EffortTrack; left: number; width: number; knob: number; n: number;
    to: number; i: number; stop: number; still: boolean; last?: number; queued?: boolean;
  };
  let held: Held | undefined;
  const step = (h: Held) => (t: number) => {
    h.queued = false;
    if (held !== h) return;
    const dt = h.last === undefined ? 1000 / 60 : Math.max(0, t - h.last);
    h.last = t;
    h.i = h.still || Math.abs(h.to - h.i) < 0.002 ? h.to : h.to + (h.i - h.to) * Math.exp(-dt / EFFORT_FOLLOW);
    h.el.style.setProperty("--i", String(h.i));
    if (h.i !== h.to) queue(h);
  };
  const queue = (h: Held) => {
    if (h.queued) return;
    h.queued = true;
    frame(step(h));
  };
  const aim = (h: Held, x: number) => {
    h.to = effortStop(x, h.left, h.width, h.knob, h.n);
    if (Math.abs(h.to - h.stop) > 0.5 + EFFORT_HYSTERESIS) near((h.stop = Math.round(h.to)));
    if (!h.queued && h.i === h.to) return;
    if (!h.queued) h.last = undefined;
    queue(h);
  };
  const end = (h: Held, i: number) => {
    held = undefined;
    h.el.style.setProperty("--i", String(i));
    h.el.toggleAttribute("data-drag", false);
    near(undefined);
  };
  return {
    // `from` is the level the knob rests on; `still` (reduced motion) puts the knob on the pointer with no ease.
    down(el: EffortTrack, x: number, n: number, knob: number, from: number, still = false) {
      const r = el.getBoundingClientRect();
      held = { el, left: r.left, width: r.width, knob, n, to: from, i: from, stop: from, still };
      el.toggleAttribute("data-drag", true);
      aim(held, x);
    },
    move(x: number) {
      if (held) aim(held, x);
    },
    up() {
      if (!held) return;
      const stop = held.stop;
      end(held, stop);
      return stop;
    },
    cancel(at: number) {
      if (held) end(held, at);
    },
  };
}
// The stop a key moves the effort slider to from `at`, of `n`; undefined for any other key.
export function effortKey(key: string, at: number, n: number): number | undefined {
  return ({
    ArrowRight: Math.min(n - 1, at + 1),
    ArrowUp: Math.min(n - 1, at + 1),
    ArrowLeft: Math.max(0, at - 1),
    ArrowDown: Math.max(0, at - 1),
    Home: 0,
    End: n - 1,
  } as Record<string, number>)[key];
}
// Effort as a slider: one stop per level, a knob that drags between them, arrows and Home/End from the keyboard.
// Each stop is a radio, so the level is said and picked the same way a row of buttons was.
export function Effort({ levels, value, pick }: { levels: string[]; value: string; pick: (e: string) => void }) {
  const at = Math.max(0, levels.indexOf(value));
  // While dragged the knob eases after the pointer between stops (effortDrag sets --i and data-drag itself, so React's
  // --i stays the level's) and `held` is the lit stop; let go, it glides onto that stop.
  const [held, hold] = useState<number>();
  const drag = useRef<ReturnType<typeof effortDrag>>(undefined);
  drag.current ??= effortDrag(hold);
  const near = held ?? at;
  return (
    <div
      className="effortTrack"
      role="radiogroup"
      aria-label="Effort"
      style={{ "--i": at, "--n": levels.length } as React.CSSProperties}
      onPointerDown={(e) => {
        if (e.button) return;
        const el = e.currentTarget;
        el.setPointerCapture(e.pointerId);
        const knob = parseFloat(getComputedStyle(el).getPropertyValue("--knob-size")) || 0;
        drag.current!.down(el, e.clientX, levels.length, knob, at, matchMedia("(prefers-reduced-motion: reduce)").matches);
      }}
      onPointerMove={(e) => drag.current!.move(e.clientX)}
      onPointerUp={() => {
        const stop = drag.current!.up();
        if (stop !== undefined && levels[stop] !== value) pick(levels[stop]);
      }}
      onPointerCancel={() => drag.current!.cancel(at)}
      onKeyDown={(e) => {
        const next = effortKey(e.key, at, levels.length);
        if (next === undefined) return;
        e.preventDefault();
        e.stopPropagation();
        e.currentTarget.querySelectorAll("button")[next].focus();
        if (next !== at) pick(levels[next]);
      }}
    >
      <span className="fill" aria-hidden><i /></span>
      {levels.map((l, i) => (
        <button
          key={l}
          type="button"
          role="radio"
          aria-checked={l === value}
          aria-label={effortLabel(l, levels)}
          tabIndex={l === value ? 0 : -1}
          data-on={i <= near || undefined}
        />
      ))}
      <span className="knob" aria-hidden />
    </div>
  );
}
function UsageList({ limits, providers, open }: { limits: Data[]; providers: Provider[]; open: () => void }) {
  return (
    <Suspense fallback={null}>
      <PlanBreakdown limits={limits} providers={providers} />
      <button className="wide usageOpen" onClick={open}>
        <Activity />
        Open Usage
        <ChevronRight className="ml-auto" />
      </button>
    </Suspense>
  );
}
type Mark = { pattern: string; tone: string };
// A project is known by its folder's name, so its threads and the new-thread line, on any computer, share one mark.
const projectName = (path: string) => path.split(/[\\/]/).at(-1) || path;
// The folder a thread's file links open against: its own here, else (a copy of another computer's) this computer's
// folder of the same repository, matched by `repo`, never by a name another repository may share.
export function rootOf(thread: Thread | undefined, rows: Thread[]) {
  return thread?.folder || (thread?.repo && rows.find((r) => r.folder && r.repo === thread.repo)?.folder) || undefined;
}
// Every project has a mark before anyone picks one: its path chooses a tone and a pattern.
function autoMark(path: string): Mark {
  let h = 0;
  for (const c of path) h = (h * 31 + c.charCodeAt(0)) | 0;
  h = Math.abs(h);
  return { tone: tones[h % tones.length], pattern: patterns[(h >> 3) % patterns.length] };
}
// The slash commands a coding thread offers. /model and /diff are Nova's own and work on every provider; the rest are
// commands the Claude and Codex CLIs also know.
const SLASH: [command: string, hint: string, everyProvider: boolean][] = [
  ["/plan", "Plan a change", false],
  ["/compact", "Summarize the session", false],
  ["/review", "Review the working tree", false],
  ["/clear", "Start a fresh thread", false],
  ["/model", "Choose model and effort", true],
  ["/status", "Show context and plan usage", false],
  ["/diff", "Open working tree changes", true],
];
export const slashCommands = (provider: string) =>
  SLASH.filter(([, , every]) => every || provider === "claude" || provider === "codex").map(([c, hint]) => [c, hint] as const);
// Overview docks beside the chat where the full 744px column, its 28px gutters and the 264px Overview fit; the column
// moves left of it (theme.css .chat[data-beside]) and never narrows.
export const overviewFits = (width: number) => width >= 744 + 2 * 28 + 264;
type Drawer = "" | "peek" | "open";
// The Overview drawer's moves: a rest on its button peeks, a press opens or shuts it at once. A press cancels a pending
// hover, so a peek timed before the press never lands after it.
export function drawerMoves(slide: (next: (d: Drawer) => Drawer) => void, timer: { current: number }) {
  return {
    peek(on: boolean) {
      clearTimeout(timer.current);
      timer.current = window.setTimeout(
        () => slide((d) => (on ? d || "peek" : d === "peek" ? "" : d)),
        on ? 300 : 240,
      );
    },
    press(open: boolean) {
      clearTimeout(timer.current);
      slide(() => (open ? "open" : ""));
    },
  };
}
// A follow-up to a side thread goes to that thread: an empty model and effort keep the ones it runs on, and a running
// side thread takes it as a steer (the bridge's send).
export const sideSend = (id: string, text: string) => ({ thread_id: id, worktree: false, model: "", effort: "", text: text.trim() });
// The prompt box under a side thread: Enter sends, Shift+Enter breaks the line.
export function SideComposer({ title, running, send }: {
  title: string;
  running: boolean;
  send: (text: string) => Promise<unknown>;
}) {
  const [say, type] = useState("");
  const [busy, setBusy] = useState(false);
  const submit = () => {
    if (!say.trim() || busy) return;
    setBusy(true);
    // A send that fails keeps the words; the caller says why.
    send(say).then(() => type(""), () => {}).finally(() => setBusy(false));
  };
  return (
    <form className="composer sideComposer" onSubmit={(e) => {
      e.preventDefault();
      submit();
    }}>
      <textarea rows={1} value={say} aria-label={"Message " + title}
        placeholder={running ? "Steer this side thread" : "Follow up on this side thread"}
        onChange={(e) => type(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
            e.preventDefault();
            submit();
          }
        }} />
      <button type="submit" className="primary send" aria-label="Send" disabled={!say.trim() || busy}>
        <ArrowUp />
      </button>
    </form>
  );
}
export function Transcript({
  messages,
  live,
  working,
  sent,
  changes,
  turns = [],
  conversation,
  artifacts,
  open,
  root,
  agents = [],
  stopAgents,
  stopAgent,
  stopTurn,
  thread,
}: {
  root?: string;
  // The thread shown: its pasted pictures and changed pages are read from where it runs.
  thread?: string;
  // The thread's subagents, and how to stop the running ones: a turn waiting on them says so in its run.
  agents?: Data[];
  stopAgents?: () => void;
  stopAgent?: (id: string) => void;
  // Stops the running turn: a command it still runs goes with it.
  stopTurn?: () => void;
  messages: Data[];
  live: string;
  working: boolean;
  // When a message to this DM or channel was sent, while its run is still in flight.
  sent?: number;
  changes: Change[];
  turns?: { id: number; files: Change[] }[];
  conversation?: { pilot?: Data; members: Data[]; pilots: Data[]; speaker?: string };
  artifacts: TurnArtifact[];
  open: (p: Panel) => void;
}) {
  const el = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  const still = useRef(0);
  // The column keeps to its end from its first paint and whenever it or its pane changes size (a streamed word, the
  // live block coming or folding, a picture loading, the composer growing), in the frame it changes, so the bubble
  // being written never drops out of view and jumps back. Scrolled up, it stays where the person put it.
  useLayoutEffect(() => {
    const pane = el.current;
    const column = pane?.firstElementChild;
    if (!pane || !column) return;
    const keep = () => {
      if (follow.current && window.getSelection()?.isCollapsed) pane.scrollTop = pane.scrollHeight;
    };
    keep();
    const sizes = new ResizeObserver(keep);
    sizes.observe(pane);
    sizes.observe(column);
    return () => sizes.disconnect();
  }, []);
  // A bubble rises in when it arrives while the conversation is open; what was there when it opened stays still.
  const [opened] = useState(Date.now);
  const arrived = (row?: Data) => !!conversation && !!row && row.created_at >= opened - SENT_SLACK_MS;
  const leaving = useLeaving(working && !!conversation?.pilot);
  function byline(id?: string) {
    if (!conversation) return {};
    const member = conversation.members.find((m) => m.id === id);
    const pilot = conversation.pilot || conversation.pilots.find(
      (p) => p.id === member?.pilot?.id || p.id === id,
    );
    const author = pilot?.name || member?.name || id;
    return {
      author,
      face: member?.kind === "person" ? <Avatar /> : author && <Bot id={pilot?.id || id || author} />,
    };
  }
  const chips = artifactsByTurn(artifacts);
  const edits = new Map(turns.map((t) => [t.id, t.files]));
  const shown = useMemo(() => dropResent(messages), [messages]);
  const groups: Data[][] = [];
  for (const msg of shown) {
    if (!groups.length || msg.role === "user") groups.push([]);
    groups.at(-1)!.push(msg);
  }
  const parts = groups.map((turn, index) => workLog(turn, index === groups.length - 1 ? live : "", {
    active: working && index === groups.length - 1,
    channel: !!conversation,
  }));
  // While the turn is still on its steps, the live block carries the clock; once it is writing, the line below does.
  const writing = !!parts.at(-1)?.reply.length;
  // A Pilot's turn in flight: the last turn once the store has its message, nothing of it before then.
  const last = groups.at(-1);
  const ours = sent === undefined || (last?.[0]?.role === "user" && last[0].created_at >= sent - SENT_SLACK_MS);
  const now = ours ? last ?? [] : [];
  const verb = pilotVerb(now, !!live);
  // This turn's reply has begun (streamed or stored): its byline carries the Pilot's mark, so the live line does not.
  const replied = ours && writing;
  return (
    <div
      className="scroll transcript"
      ref={el}
      onScroll={(e) => {
        const t = e.currentTarget;
        follow.current = t.scrollHeight - t.scrollTop - t.clientHeight < 64;
        // The thumb shows only while the column moves.
        t.dataset.scrolling = "";
        clearTimeout(still.current);
        still.current = window.setTimeout(() => delete t.dataset.scrolling, 900);
      }}
    >
      <div className="measure">
        {parts.map(({ rows, log, reply, visuals }, index) => {
          const turn = groups[index];
          const first = turn[0],
            last = turn.at(-1)!;
          const active = working && index === groups.length - 1;
          const waiting = active && !conversation ? waitingOn(turn, agents) : [];
          const command = active && !conversation && !waiting.length ? runningCommand(turn) : undefined;
          const authors = conversation ? rows.filter((m, i) =>
            m.kind === "text" && m.role !== "user" &&
            (rows[i - 1]?.kind !== "text" || rows[i - 1]?.role === "user" ||
              (rows[i - 1].author ?? rows[i - 1].role) !== (m.author ?? m.role))
          ) : [];
          const bylines = reply.map((_, i) => byline(authors[i]?.author || conversation?.speaker));
          return (
            <section key={first.id}>
              {first.role === "user" && (
                <Message user text={first.body} author={first.author} thread={thread} rise={arrived(first)} />
              )}
              <Steps
                rows={log}
                hideThinking={!!conversation}
                root={root}
                active={active && !reply.length}
                waiting={waiting.length || command ? (
                  <WaitingOn agents={waiting} command={command} details={(id) => open({ tool: "Side thread", name: id })}
                    stop={command ? stopTurn : stopAgents} stopThread={stopAgent} />
                ) : undefined}
                seconds={Math.max(
                  0,
                  Math.round((last.created_at - first.created_at) / 1000),
                )}
              />
              {edits.has(first.id) && (
                <Suspense fallback={null}>
                  <Changed changes={edits.get(first.id)!} open={open} thread={thread} />
                </Suspense>
              )}
              <Suspense fallback={null}>
                <Switches turn={turn} all={shown} />
              </Suspense>
              {/* One keyed list: a visual keeps its frame when words arrive after it. Bubbles in a row from one
                  sender stack under its first byline. */}
              {reply.flatMap((text, i) => [
                ...visuals.filter((v) => v.at === i).map((v) => <Visual key={v.key} data={v.data} />),
                <Message
                  key={i}
                  {...(i && bylines[i].author === bylines[i - 1].author ? {} : bylines[i])}
                  user={false}
                  inline={!conversation}
                  text={text}
                  streaming={active && !!live && i === reply.length - 1}
                  rise={arrived(authors[i]) || (!!conversation && !authors[i] && active)}
                />,
              ])}
              {visuals.filter((v) => v.at >= reply.length).map((v) => <Visual key={v.key} data={v.data} />)}
              {chips.get(first.id)?.map((a, _, turnChips) => (
                <ArtifactChip
                  key={a.id}
                  artifact={a}
                  label={chipLabel(a, turnChips)}
                  // Read where the thread runs, this computer or the one that runs it. The opener comes with the
                  // Markdown renderer, loaded after the first paint.
                  onOpen={() =>
                    void loadMarkdown().then((m) => m.openArtifact(a, call("artifact", { id: a.id, thread: a.thread }), open))
                  }
                />
              ))}
              <Suspense fallback={null}>
                <Switches turn={turn} all={shown} late />
              </Suspense>
            </section>
          );
        })}
        {!groups.length && live && (
          <Message {...byline(conversation?.speaker)} text={live} user={false} inline={!conversation} streaming={working}
            rise={!!conversation} />
        )}
        {(working || leaving) && conversation?.pilot ? (
          <PilotLive
            turn={now}
            writing={!!live || (leaving && replied)}
            since={now[0]?.created_at ?? sent}
            leaving={leaving}
            stop={stopTurn}
            face={replied || live ? undefined : <Bot id={conversation.pilot.id} state={verb === "Thinking…" ? "thinking" : "working"} />}
          />
        ) : working && (writing || conversation || !groups.length) && (
          <Working since={groups.at(-1)?.[0]?.created_at} verb={conversation ? "Working" : liveVerb(groups.at(-1) ?? [])} />
        )}
        {!working && !edits.has(groups.at(-1)?.[0]?.id) && (
          <Suspense fallback={null}>
            <Changed changes={changes} open={open} thread={thread} />
          </Suspense>
        )}
      </div>
    </div>
  );
}
// A stored message's time and the moment it was sent are read from two clocks of one computer.
const SENT_SLACK_MS = 2000;
// The live block of a Pilot's DM stays a moment after its turn ends, folding away (theme.css .pilotLive[data-leaving]),
// so the reply above it settles instead of dropping by the block's height. Under reduced motion it goes at once.
function useLeaving(on: boolean) {
  const [held, hold] = useState(on);
  useEffect(() => {
    if (on) return void hold(true);
    if (!held) return;
    const fold = matchMedia("(prefers-reduced-motion: reduce)").matches
      ? 0
      : ms(getComputedStyle(document.documentElement).getPropertyValue("--t-fold"));
    const timer = window.setTimeout(() => hold(false), fold);
    return () => clearTimeout(timer);
  }, [on, held]);
  return held && !on;
}
function Thumbnail({ file }: { file: File }) {
  const img = useRef<HTMLImageElement>(null);
  useEffect(() => {
    const reader = new FileReader();
    reader.onload = () => { if (img.current) img.current.src = String(reader.result); };
    reader.readAsDataURL(file);
    return () => reader.abort();
  }, [file]);
  return <img ref={img} alt={file.name} />;
}
function App() {
  const [edit, setEdit] = useState("");
  const [roomLink, setRoomLink] = useState("");
  const roomDialog = ["Join room", "Share room", "Share", "Invite person"].includes(edit);
  const reviewingRoom = useRef(roomDialog);
  reviewingRoom.current = roomDialog;
  const [rosterTarget, targetPilot] = useState<string>();
  function form(action: string, id?: string) {
    setRoomLink("");
    targetPilot(id);
    setEdit(action);
  }
  const [task, setTask] = useState(false);
  const [details, showDetails] = useState(true);
  const [shelvesClosed, collapse] = useState<string[]>(["Settled"]);
  // The sidebar's width: it follows the pointer 1:1 while its edge is dragged, and on release settles on the nearest
  // of 232, 304 and 440px on a spring (theme.css, .split[data-snapping]); let go under 58px and it folds away.
  const [hosts] = useState(() => ({ side: host(), main: host(), center: host() }));
  const [, arrive] = useState(!!panes);
  useEffect(() => void Promise.all([loadPanes(), loadLogo().catch(() => {})]).then(() => arrive(true)), []);
  const P = panes;
  const sidePanel = useRef<PanelImperativeHandle>(null);
  const split = useRef<HTMLDivElement>(null);
  const sideWidth = useRef(Math.min(440, Math.max(232, Number(localStorage.getItem("sidebarWidth")) || 304)));
  // The spring runs only for a drag's release, a key or the toggle: never while the edge follows the pointer, and
  // never while the window itself resizes. A release switches it on before the panes apply their snap.
  const settling = useRef(0);
  const snapping = (when: "now" | "on release") => {
    const el = split.current;
    if (!el) return;
    const snap = () => {
      el.dataset.snapping = "";
      clearTimeout(settling.current);
      settling.current = window.setTimeout(() => delete el.dataset.snapping, 420);
    };
    if (when === "now") snap();
    else window.addEventListener("pointerup", snap, { once: true, capture: true });
  };
  // The width it settles on is kept for next time; a fold to the rail keeps the width it had.
  const saving = useRef(0);
  const keepSideWidth = ({ inPixels }: { inPixels: number }) => {
    if (inPixels < 1) return;
    sideWidth.current = Math.round(inPixels);
    clearTimeout(saving.current);
    saving.current = window.setTimeout(() => localStorage.setItem("sidebarWidth", String(sideWidth.current)), 200);
  };
  function toggleSidebar() {
    const side = sidePanel.current;
    if (!side) return;
    snapping("now");
    if (side.isCollapsed()) side.expand();
    else side.collapse();
  }
  const [groupByProject, group] = useState(() => localStorage.getItem("groupByProject") === "on");
  // When the person last saw each thread: a watermark, never a state flag. Opening a thread moves it to now, and so
  // does any change to the open thread while the window is in front.
  const [visits, visit] = useState<Record<string, number>>(() =>
    JSON.parse(localStorage.getItem("visits") || localStorage.getItem("seenDone") || "{}"),
  );
  const look = (t?: Data) =>
    t && visit((last) => {
      const at = Math.max(Date.now(), t.last_at_ms || 0);
      if ((last[t.id] ?? 0) >= at) return last;
      const next = { ...last, [t.id]: at };
      localStorage.setItem("visits", JSON.stringify(next));
      return next;
    });
  const [marks, setMarks] = useState<Record<string, Mark>>(() =>
    JSON.parse(localStorage.getItem("projectMarks") || "{}"),
  );
  const markOf = (path: string) => marks[projectName(path)] || autoMark(projectName(path));
  function setMark(path: string, mark: Mark) {
    const next = { ...marks, [projectName(path)]: mark };
    setMarks(next);
    localStorage.setItem("projectMarks", JSON.stringify(next));
  }
  const [marking, setMarking] = useState<string>();
  // The model picker opens on effort; the model name opens the full list, and the permission glyph the modes.
  const [moding, showModes] = useState(false);
  const modeTrigger = useRef<HTMLButtonElement>(null);
  const peekTimer = useRef(0);
  const [peeking, peek] = useState(false);
  const hover = (on: boolean) => {
    clearTimeout(peekTimer.current);
    peekTimer.current = window.setTimeout(() => peek(on), on ? 300 : 160);
  };
  // Overview docks beside the chat where the full column, its gutters and Overview fit (overviewFits): the column and
  // the composer move left of it and never narrow. Elsewhere Overview is a drawer over a veiled chat.
  // Measured on whichever element draws the workspace: a plain one at launch, the panes' group once it loads.
  const room = useCallback((el: HTMLDivElement | null) => {
    if (!el) return;
    const observer = new ResizeObserver(() => fit(overviewFits(el.clientWidth)));
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  const [roomy, fit] = useState(true);
  // The drawer opens from the Overview button, or peeks while the pointer rests on the button or the drawer.
  const [drawer, slide] = useState<Drawer>("");
  const slideTimer = useRef(0);
  const { peek: peekOverview, press: pressOverview } = drawerMoves(slide, slideTimer);
  useEffect(() => slide(""), [roomy]);
  const [rename, setRename] = useState<Thread>();
  const [creating, setCreating] = useState(false);
  const [speakers, setSpeakers] = useState<Record<string, string>>({});
  const [page, setPage] = useState("New thread"),
    [thread, setThread] = useState<string>();
  // Back and Forward over the screens and threads this window has shown.
  const [trail, setTrail] = useState<places.History>(() => places.start({ page: "New thread" }));
  useEffect(() => setTrail((t) => places.visit(t, { page, thread })), [page, thread]);
  const [panel, open] = useState<Panel>(),
    [popup, menu] = useState(""),
    [text, type] = useState(""),
    [query, search] = useState("");
  // Settings opens on Appearance, or on the tab asked for (Edit profile asks for General).
  const [settingsAt, settingsTab] = useState("Appearance");
  function openSettings(tab = "Appearance") {
    settingsTab(tab);
    menu("Settings");
  }
  const [prefs, setPrefs] = useState<Prefs>(() => ({
    ...initial,
    ...JSON.parse(localStorage.getItem("appearance") || "{}"),
  }));
  function save(patch: Partial<Prefs>) {
    const next = { ...prefs, ...patch };
    setPrefs(next);
    localStorage.setItem("appearance", JSON.stringify(next));
    void call("settings.save", { patch });
  }
  useEffect(() => {
    let current = true;
    call<Partial<Prefs>>("settings").then(
      (p) => {
        if (current) setPrefs((last) => ({ ...last, ...p }));
      },
      () => {},
    );
    return () => {
      current = false;
    };
  }, []);
  const systemDark = useSystemDark();
  const theme =
    prefs.theme === "system" ? (systemDark ? "dark" : "light") : prefs.theme;
  const [overview, showOverview] = useState(
    () => localStorage.getItem("overview") === "on",
  );
  function pinOverview(on: boolean) {
    showOverview(on);
    localStorage.setItem("overview", on ? "on" : "off");
  }
  const [pickAt, point] = useState(0),
    [quiet, hush] = useState("");
  const [project, repo] = useState<string>(),
    [machine, computer] = useState("local"),
    [worktree, branch] = useState(false);
  const [pick, choose] = useState<Data>(),
    [rev, bump] = useState(0),
    [config, settings] = useState(0),
    [error, report] = useState("");
  const revision = useRef(0);
  type Stream = { text: string; finished?: number };
  const [streams, stream] = useState<Record<string, Stream>>({}),
    [busy, working] = useState(false),
    [stopping, setStopping] = useState<string>();
  // A message to a Pilot's DM or a channel is in flight from its send, by when it was sent, until its run shows in the
  // thread's detail, ends, fails or is stopped: the call returns as soon as the run starts, before any of that is read.
  const [asking, ask] = useState<Record<string, number>>({});
  const settle = (id: string, at?: number) =>
    ask((a) => {
      if (!(id in a) || (at !== undefined && a[id] !== at)) return a;
      const { [id]: _, ...rest } = a;
      return rest;
    });
  // The thread open now, for a send that finishes after the person has moved on.
  const opened = useRef<string>(undefined);
  const refresh = useCallback(() => bump(++revision.current), []);
  const input = useRef<HTMLTextAreaElement>(null);
  const archived = useQuery<Pick<Thread, "id" | "title">[]>(
    popup === "Archive" ? "archived_threads" : "", {}, rev,
  );
  const snapshots = useQuery<Home>("home", {}, rev);
  const home = snapshots.data || empty;
  const [spaceId, selectSpace] = useState<string>();
  const space = home.spaces.find((s) => s.id === spaceId) || home.spaces[0];
  const [multi, multiplayer] = useState(false);
  const shared = thread && home.workbench.sessions?.[thread];
  const channels = new Map(home.channels.map((c) => [c.id, c]));
  const rows = home.workbench.threads.filter((t) => !channels.has("n" + t.id));
  const models = useQuery("models", {}, config);
  const providers: Provider[] = models.data?.providers || [];
  const accounts: Data[] = models.data?.accounts || [];
  const detail = useQuery(thread ? "detail" : "", { thread }, rev);
  const seat: Data | undefined = detail.data?.detail.seat;
  const [kept, pin] = useState<{ thread?: string; pick: Data }>();
  const lands = pickScope(thread, task, page === "New thread");
  const defaults =
    (lands === "thread" ? threadPick(seat, kept?.thread === thread ? kept?.pick : undefined, models.data?.defaults.default) : pick) ||
    models.data?.defaults.default;
  // Where the person is, for a Continue that awaits: a monotonic visit stops A -> B -> A from acting on a stale answer.
  const place = useRef({ key: "", visit: 0 });
  const here = page + "/" + thread;
  if (place.current.key !== here) place.current = { key: here, visit: place.current.visit + 1 };
  const provider =
    providers.find((p) => p.id === defaults?.provider) ||
    providers.find((p) => p.id === "claude") ||
    providers[0];
  const model =
    provider?.models.find((m) => m.id === defaults?.model) ||
    provider?.models[0];
  const modelName = (model?.label || model?.name || "Model").replace(/ \(default\)$/i, "");
  const effort = model?.efforts.includes(defaults?.effort)
    ? defaults.effort
    : model?.recommended || model?.efforts[0] || "";
  const sub = (id?: string) =>
    accounts
      .find((a) => a.provider === id)
      ?.accounts.find((a: Data) => a.is_default);
  const active = sub(provider?.id);
  const usage = useQuery("usage", {}, config);
  const fleet = useQuery("machines", {}, config);
  const jobs = useQuery<DesktopRpc["remote_jobs"][1]>("remote_jobs", {}, rev + config);
  const link = useConnect();
  useEffect(() => {
    if (link.offered) go("Machines");
  }, [link.offered]);
  const legacy: Data[] = fleet.data?.machines || [];
  const machines: Data[] = link.rows.length ? link.rows.map((m) => {
    const stats = legacy.find((r) => r.key === m.key || (m.this && r.this));
    return {
      running: [], queued: 0, ...stats, ...m, connection: m,
      providers: Array.isArray(m.providers)
        ? m.providers.map((id) => ({ id }))
        : stats?.providers,
    };
  }) : legacy;
  const targets = link.status?.bound ? destinations(link.rows) : [];
  const [handoff, offer] = useState<{ thread: string; at: Point }>();
  const [sending, transfer] = useState(false);
  const [dismissed, dismiss] = useState<string[]>([]);
  const pending = link.status?.bound && link.status.pending.find((m) =>
    !m.this && m.state === "Pending" && !dismissed.includes(m.key));
  function continueOn(id: string, at: Point) {
    offer({ thread: id, at });
    menu("Continue on");
  }
  // A guest of a shared coding thread has no folder here: its workbench reads the host's through the session.
  const guest = shared === "member";
  const scope = { thread, project: guest ? undefined : project || home.projects[0]?.path, session: guest || undefined };
  const head = useQuery<string | null>(
    !guest && (scope.project || thread) ? "branch" : "",
    scope,
    rev,
  );
  const children: Data[] = detail.data?.detail.subagents || [];
  const child =
    panel?.tool === "Side thread"
      ? children.find((a) => a.id === panel.name)
      : undefined;
  const sideData = useQuery(child ? "detail" : "", { thread: child?.id }, rev);
  const sideQuestions = home.pending.filter(
    (q) => child && String(q.item.thread_id) === child.id,
  );
  const current = home.workbench.threads.find((t) => t.id === thread);
  const branchName = current?.branch || head.data || "Working tree";
  // The channel or Pilot in front of the person is read too: on each newer row of it (a reply streams in as several),
  // it is marked seen up to the row this read of home showed, never past it.
  const reading = [...home.channels, ...home.pilots].find((r) => r.last?.thread_id === +thread!)?.last;
  useEffect(() => {
    const front = () => {
      if (document.hidden || !document.hasFocus()) return;
      look(current);
      if (reading?.unread) void rpc("thread_mark_seen", reading);
    };
    front();
    window.addEventListener("focus", front);
    return () => window.removeEventListener("focus", front);
  }, [current?.id, current?.status, current?.last_at_ms, reading?.message_id]);
  const channel = channels.get("n" + thread);
  const changes = useQuery<Change[]>(
    current || panel?.tool === "Changes" ? via("changes", scope) : "",
    scope,
    rev,
  );
  const [caret, setCaret] = useState<number>();
  const before = text.slice(0, caret ?? text.length);
  const after = text.slice(caret ?? text.length);
  const mention = before.match(/(?:^|\s)([@/])([^\s]*)$/);
  const slash = mention?.[1] === "/";
  // An open thread keeps its folder's files listed, so a file a message names opens in Files. The list is read again
  // when its key moves, never on the global revision, which ticks on every event of a live run.
  const listing = fileListing({
    thread, workspace: current?.workspace, project: scope.project,
    picking: popup === "Search" || mention?.[1] === "@", changed: changes.data?.length ?? 0,
  });
  const listed = useRef({ key: "", n: 0 });
  if (listing && listed.current.key !== listing) listed.current = { key: listing, n: listed.current.n + 1 };
  const files = useQuery<string[]>(listing ? via("files", scope) : "", scope, listed.current.n);
  const fileList = useRef<string[]>(undefined);
  fileList.current = steadyList(fileList.current, files.data);
  const projectFiles = useMemo(
    () => (fileList.current ? { list: fileList.current, open: (name: string, line?: number) => open({ tool: "Files", name, line }) } : null),
    [fileList.current],
  );
  const messages: Data[] = detail.data?.messages || [];
  const edits = useQuery<{ id: number; files: Change[] }[]>(
    current && messages.some((m) => m.kind === "step") ? "turnChanges" : "",
    { thread },
    rev,
  );
  const questions = home.pending.filter(
    (q) => String(q.item.thread_id) === thread,
  );
  opened.current = thread;
  const running = threadRunning(thread, {
    status: current?.status,
    streaming: !!streams[thread || ""],
    asked: !!asking[thread || ""],
    detail: detail.data?.detail,
  });
  // Once the detail shows the run, it carries the thread from there.
  const launched = !!thread && detail.data?.detail.thread_id === thread && detail.data.detail.turn_started_at_ms != null;
  useEffect(() => {
    if (launched) settle(thread!);
  }, [launched, thread]);
  useEffect(() => {
    if (!running) setStopping(undefined);
  }, [running]);
  // Stop: the button turns to a spinner until the turn has ended. Once Stop is taken the live reply ends here too, so
  // the thread unlocks even if its last event never arrives; a refused Stop is said and the button comes back.
  function stop() {
    const id = thread!;
    setStopping(id);
    call("stop", { thread: id })
      .then(() => settle(id))
      .then(() =>
        stream((last) =>
          last[id] ? { ...last, [id]: { ...last[id], finished: revision.current + 1 } } : last,
        ),
      )
      .catch((e) => {
        setStopping(undefined);
        report(reason(e));
      })
      .finally(refresh);
  }
  const newThread = page === "New thread";
  const starter = newThread || !!thread;
  const pilot = home.pilots.find((p) => p.id === detail.data?.pilot);
  const pilotFolder = useQuery(pilot ? "dm" : "", { id: pilot?.id || "" }, rev).data?.project as string | undefined;
  const pilotProvider = pilot && providers.find((p) => p.id === pilot.agent);
  const work = page === "Activity" || page === "Pilots" || !!channel || !!pilot;
  const coding = starter && !work;
  const sidebar = work || coding;
  // The width the sidebar opens at, read only when it appears: a default that moved under a drag would re-snap it.
  const sideStart = useMemo(() => sideWidth.current, [sidebar]);
  const beside = coding && current && overview && !panel && roomy;
  const drawn = coding && current && !panel && !roomy;
  const reveal = (on: boolean) => (roomy ? pinOverview(on) : pressOverview(on));
  // An open drawer shuts on a press anywhere outside it and its button.
  useEffect(() => {
    if (drawer !== "open") return;
    const away = (e: PointerEvent) =>
      !(e.target as Element).closest?.(".overview, [data-overview]") && slide("");
    document.addEventListener("pointerdown", away, true);
    return () => document.removeEventListener("pointerdown", away, true);
  }, [drawer]);
  const access = useQuery<Modes | null>(
    coding && model ? "access" : "",
    { thread, model: model?.id || "" },
    rev,
  );
  const mode = currentMode(access.data, prefs.modes, thread);
  // A pick is kept for the provider, so every new thread on it starts in that mode; in a thread it is also that
  // thread's mode from its next run.
  async function setMode(id: string) {
    if (access.data) save({ modes: { ...prefs.modes, [access.data.provider]: id } });
    if (thread) {
      await call("mode", { thread, model: model.id, mode: id });
      refresh();
    }
  }
  const limits: Data[] = usage.data?.meters || usage.data?.limits || [];
  // A plan window that runs out says so once, with when it resets.
  const announced = useRef(new Set<string>());
  useEffect(() => {
    for (const a of limits)
      for (const w of windowsOf(a)) {
        const key = [a.provider, a.account_id, w.label, w.resets_at].join("/");
        if (!(w.used_pct >= 100) || announced.current.has(key)) continue;
        announced.current.add(key);
        const said = "Limit reached";
        const note = (providers.find((p) => p.id === a.provider)?.name || a.provider) + " " +
          String(w.label).toLowerCase() + " limit" + (w.resets_at ? ", resets " + resets(w.resets_at) : "");
        notify((toast) => toast.warning(said, {
          description: note,
          duration: toastTime(said, note),
          action: { label: "Usage", onClick: () => go("Usage") },
        }));
      }
  }, [limits]);
  const section = center.includes(page)
    ? "Command Center"
    : customize.includes(page)
      ? "Customize"
      : work
        ? "Workspace"
        : page;
  const machineName =
    (current as Data)?.machine_name ||
    machines.find((m) => m.key === machine || (machine === "local" && m.this))
      ?.name ||
    "This computer";
  const activity = useQuery(work ? "activity" : "", {}, rev);
  async function messagePilot(id: string) {
    const dm = await call("dm", { id });
    go("Pilots", String(dm.thread_id));
    showDetails(true);
  }
  // A Pilot's mark is drawn in the sidebar before the roster is ever opened.
  useEffect(() => syncMarks(home.pilots), [home.pilots]);
  // A sidebar Pilot's right-click menu: the roster's own actions, each on that Pilot's conversation.
  const [pilotMenu, aimPilot] = useState<{ id: string; at: Point }>();
  async function pilotAct(id: string, action: string) {
    aimPilot(undefined);
    if (action === "Connectors") return go("Connectors");
    // Removing a local profile does not require a DM with its computer.
    if (action === "Delete Pilot") return form(action, id);
    await messagePilot(id);
    if (action !== "Message") form(action);
  }
  const station = {
    page,
    go,
    rev,
    project: scope.project,
    home,
    providers,
    hidden: prefs.hidden,
    spaceId,
    selectSpace,
    refresh,
    usage: usage.data,
    machines,
    jobs: jobs.data,
    provider: provider?.id,
    model: model?.id,
    pilot,
    channel,
    // The Pilot in front is in a turn: its details say so before the activity read catches up.
    live: !!pilot && running,
    activity: activity.data,
    edit: roomDialog ? "" : edit,
    rosterTarget,
    form,
    messagePilot,
    open,
  };

  // The listener is set up once; what it reads about the open screen comes through here.
  const now = useRef({ go, travel });
  now.current = { go, travel };
  // What moved out of the person's sight since the last read of home says so, one toast each with a way straight to
  // it: a coding thread that asks, finishes or fails, and a channel or Pilot with a new message.
  const read = useRef<Home>(undefined);
  useEffect(() => {
    const was = read.current, is = (read.current = snapshots.data), open = document.hasFocus() && thread;
    if (is && was) void loadBench().then((b) => b.tell(was, is, open, speakers, now.current.go));
  }, [snapshots.data]);

  const [drafts] = useState(new Map<string, string>());
  const [photos, setPhotos] = useState(new Map<string, File[]>());
  const draftKey = thread || "new";
  const pictures = photos.get(draftKey) || [];
  function updatePictures(change: (files: File[]) => File[]) {
    setPhotos((prev) => {
      const next = new Map(prev);
      const files = change(prev.get(draftKey) || []);
      if (files.length) next.set(draftKey, files);
      else next.delete(draftKey);
      return next;
    });
  }
  function attach(files: File[]) {
    if (!files.length) return;
    if (files.some((file) => file.size > 25 * 1024 * 1024 || !/^image\/(png|jpeg|webp|gif)$/.test(file.type))) {
      report("Choose PNG, JPEG, WebP or GIF images up to 25 MB each.");
      return;
    }
    updatePictures((prev) => [...prev, ...files]);
  }
  function travel(by: -1 | 0 | 1) {
    if (!pressed(by, performance.now())) return;
    const next = places.step(trail, by as -1 | 1);
    if (next === trail) return;
    setTrail(next);
    go(places.here(next).page, places.here(next).thread);
  }
  function go(page: string, id?: string) {
    // A pick made in one thread never follows the person to another, or back.
    pin(undefined);
    look(home.workbench.threads.find((t) => t.id === id));
    setCaret(undefined);
    drafts.set(thread || "new", text);
    form("");
    setTask(false);
    setThread(id);
    setPage(page);
    type(drafts.get(id || "new") || "");
    menu("");
    search("");
    open(undefined);
    report("");
    refresh();
    if (page === "Machines") void link.refreshStatus();
    if (page === "Usage" || page === "Machines") settings((n) => n + 1);
  }
  useLayoutEffect(() => {
    document.documentElement.dataset.theme = theme;
    setMotion(!!(prefs as Data).lowPower);
  }, [prefs, theme]);
  useEffect(() => {
    let frame = 0,
      timer = 0;
    let batch: Record<string, Stream> = {};
    const update = () => {
      if (!timer)
        timer = window.setTimeout(() => {
          timer = 0;
          refresh();
        }, 140);
    };
    const takeLink = () => window.nova.roomLink?.().then((url) => {
      if (url) {
        form("Join room");
        setRoomLink(url);
      }
    });
    // A Nova Connect Worker's page offered itself: Nova Connect asks before it uses it.
    const takeConnect = () => window.nova.connectLink?.().then((offer) => {
      if (offer) link.offer(offer);
    });
    queueMicrotask(takeLink);
    queueMicrotask(takeConnect);
    const unlisten = window.nova.listen(({ topic, payload }) => {
      if (topic === "room-link") return void takeLink();
      if (topic === "connect-link") return void takeConnect();
      if (topic === "peers://join_request" && !reviewingRoom.current && payload?.target?.into === "chat") {
        notify((toast) => toast.info("Someone wants to join " + payload.target.title, {
          action: { label: "Review", onClick: () => form("Join room") },
        }));
      }
      // A click on an OS notification (notices.cjs): the window came forward, now open what it is about.
      if (topic === "notice" && typeof payload?.thread === "string")
        return now.current.go(payload.page === "Pilots" ? "Pilots" : "Thread", payload.thread);
      if (topic.startsWith("terminal://")) return;
      // A mouse's side buttons, a keyboard's browser keys or a trackpad swipe, as the window heard them.
      if (topic === "nav") return now.current.travel(payload?.by === -1 ? -1 : payload?.by === 1 ? 1 : 0);
      if (topic === "offline") {
        report("Engine disconnected. Restart Nova.");
        return;
      }
      if (topic.startsWith("usage://") || topic.startsWith("accounts://"))
        settings((n) => n + 1);
      const event = payload?.event,
        id = payload?.thread_id;
      if (topic === "thread://event" && event?.type === "text") {
        if (payload.author)
          setSpeakers((prev) => prev[id] === payload.author ? prev : { ...prev, [id]: payload.author });
        const pending = batch[id] ??= { text: "" };
        pending.text += event.delta;
      } else {
        if (topic === "thread://event" && event?.type === "done") settings((n) => n + 1);
        if (id && endsStream(event)) {
          (batch[id] ??= { text: "" }).finished = revision.current + 1;
          settle(String(id));
        }
        update();
      }
      if (!frame)
        frame = requestAnimationFrame(() => {
          frame = 0;
          const pending = batch;
          batch = {};
          if (Object.keys(pending).length)
            stream((last) => {
              const next = { ...last };
              for (const [id, delta] of Object.entries(pending)) {
                const prior = last[id];
                const text = (prior?.finished ? "" : prior?.text || "") + delta.text;
                if (text) next[id] = { text, finished: delta.finished };
              }
              return next;
            });
        });
    });
    const onError = (e: PromiseRejectionEvent) => {
      e.preventDefault();
      report(reason(e.reason));
    };
    const key = (e: KeyboardEvent) => {
      const by = places.navKey(e, mac);
      if (by) {
        e.preventDefault();
        now.current.travel(by);
        return;
      }
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        menu("Search");
        search("");
      }
      if (e.key === "Escape") {
        menu("");
        form("");
        slide("");
      }
    };
    const mouse = (e: MouseEvent) => {
      const by = places.navButton(e.button);
      if (!by) return;
      e.preventDefault();
      now.current.travel(by);
    };
    window.addEventListener("unhandledrejection", onError);
    window.addEventListener("keydown", key);
    window.addEventListener("mouseup", mouse);
    return () => {
      unlisten();
      clearTimeout(timer);
      cancelAnimationFrame(frame);
      window.removeEventListener("unhandledrejection", onError);
      window.removeEventListener("keydown", key);
      window.removeEventListener("mouseup", mouse);
    };
  }, [refresh]);
  // A terminal event can arrive before the final detail response, even in the last text frame.
  useLayoutEffect(() => {
    const complete = Object.keys(streams).filter((id) => {
      const end = streams[id].finished;
      if (end === undefined) return false;
      if (id === thread) return detail.revision >= end;
      if (id === child?.id) return sideData.revision >= end;
      return true;
    });
    if (complete.length) stream((last) => {
      const next = { ...last };
      for (const id of complete) if (next[id] === streams[id]) delete next[id];
      return next;
    });
  }, [streams, thread, detail.revision, child?.id, sideData.revision]);
  function command(t: string) {
    if (tools.includes(t)) {
      open({ tool: t });
      menu("");
    } else if (t === "Settings") openSettings();
    else go(t);
  }
  const commands = ["New thread", ...pages, ...tools, "Settings"];
  const slashes = coding && provider ? slashCommands(provider.id) : [];
  const reported = useQuery<{ name: string; description: string }[]>(
    slash && coding && provider ? "agent_commands" : "", { ...scope, provider: provider?.id }, rev,
  );
  const matchesToken = (s: string) => s.toLowerCase().includes(mention![2].toLowerCase());
  type Suggestion = { label: string; hint?: string; icon: React.ComponentType; insert?: string };
  const groups = new Map<string, Suggestion[]>();
  const cli = new Map<string, string>();
  if (slash) {
    for (const [c, hint] of slashes) cli.set(c, hint);
    for (const c of reported.data || []) cli.set("/" + c.name, c.description);
    if (cli.size) groups.set(provider.name, [...cli]
      .filter(([c]) => matchesToken(c))
      .map(([label, hint]) => ({ label, hint, icon: Slash })));
    const appGroup = (name: string, commands: string[]) =>
      groups.set(name, commands.filter(matchesToken).map((label) => ({ label, icon: commandIcon(label) })));
    appGroup("Thread", ["New thread", "Settings"]);
    appGroup("Tools", tools);
    appGroup("Workspace", pages.filter((p) => !center.includes(p) && !customize.includes(p)));
    appGroup("Command Center", center);
    appGroup("Customize", customize);
  } else if (mention) {
    const typed = mention[2];
    if (channel) groups.set("Pilots", ranked(home.pilots, typed, (p) => [p.name, p.role || ""])
      .map((p) => ({ label: p.name, hint: p.role, icon: AtSign, insert: p.name })));
    const docs: Suggestion[] = [], images: Suggestion[] = [];
    for (const path of ranked(files.data || [], typed, (path) => [path.split("/").at(-1)!, path])) {
      const image = /\.(?:png|jpe?g|gif|webp|svg|avif|bmp|ico|tiff?)$/i.test(path);
      const list = image ? images : docs;
      if (list.length < 20) list.push({
        label: path.split("/").at(-1)!, hint: path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : undefined,
        icon: image ? Artifact : FileCode2, insert: /\s/.test(path) ? JSON.stringify(path) : path,
      });
      if (docs.length === 20 && images.length === 20) break;
    }
    groups.set("Files", docs);
    groups.set("Threads", ranked(rows.filter((t) => t.id !== thread), typed, (t) => [t.title, t.workspace])
      .slice(0, 12)
      .map((t) => ({
        label: t.title, hint: t.workspace, icon: MessageSquare, insert: "thread:" + t.id + " " + JSON.stringify(t.title),
      })));
    groups.set("Images", images);
  }
  useScore(popup === "Search" || mention?.[1] === "@");
  const [, paletteIn] = useState(!!palette);
  useEffect(() => {
    if (popup === "Search" && !palette) void loadPalette().then(() => paletteIn(true));
  }, [popup]);
  const suggestions = [...groups.values()].flat();
  const suggesting = !!suggestions.length && !popup && text !== quiet;
  const token = mention ? mention[1] + mention[2] : "";
  useLayoutEffect(() => point(0), [token]);
  useLayoutEffect(() => {
    if (suggesting)
      document.getElementById("suggestion-" + pickAt)?.scrollIntoView({ block: "nearest" });
  }, [pickAt, suggesting]);
  function localSlash(t: string) {
    if (!slashes.some(([c]) => c === t)) return false;
    if (t === "/model") {
      showModes(false);
      menu("Models");
    }
    else if (t === "/diff") open({ tool: "Changes" });
    else if (t === "/status") {
      if (current) {
        open(undefined);
        reveal(true);
      } else menu("Plan");
    } else if (t === "/clear") {
      updatePictures(() => []);
      go("New thread");
      drafts.delete(thread || "new");
    } else return false;
    return true;
  }
  function complete({ label, insert }: Suggestion) {
    const start = before.slice(0, -token.length);
    let next = start;
    if (insert) next += "@" + insert + " ";
    else if (label.startsWith("/")) {
      if (!localSlash(label)) next += label + " ";
    } else command(label);
    type(next + after);
    setCaret(next.length);
    input.current?.focus();
    requestAnimationFrame(() => input.current?.setSelectionRange(next.length, next.length));
  }
  const chosen = lands === "default" ? machines.find((m) => !m.this && m.key === machine) : undefined;
  const unoffered = offerNote(providers, provider?.id, chosen?.providers, chosen?.name);
  const canSend = (text.trim() || pictures.length) && !busy && model && (!thread || detail.data) && !unoffered;
  async function send() {
    if (!canSend || !model) return;
    if (!pictures.length && localSlash(text.trim())) {
      type("");
      setCaret(undefined);
      return;
    }
    working(true);
    try {
      let path: string | undefined = scope.project;
      if ((!thread || task) && !path) {
        path = await window.nova.folder(true);
        if (!path) return;
        repo(path);
      }
      const location = thread ? (current as Data)?.machine_transport : machine;
      if (pictures.length && !task && location && location !== "local") {
        report("Choose this computer to send local images.");
        return;
      }
      const away = lands === "thread" && coding && location && location !== "local"
        ? (current as Data)?.machine_name || "Another computer"
        : undefined;
      const blocked = away && switchNote(seat?.agent, provider.id, away);
      if (blocked) return report(blocked);
      const prompt = await imagePrompt(text, pictures, window.nova.saveImage);
      if (task && pilot) {
        const id = await call<number>("start_pilot_task", {
          pilot: pilot.id, project: path, draft: prompt,
        });
        go("Thread", String(id));
        updatePictures(() => []);
        drafts.delete(thread!);
        return;
      }
      if (!task && (channel || detail.data?.pilot)) {
        const id = thread!;
        const said = text;
        // Sent: the box clears and the thread shows its run at once; the words come back if the send fails.
        type("");
        updatePictures(() => []);
        const at = Date.now();
        ask((a) => ({ ...a, [id]: at }));
        try {
          await call(channel ? "post" : "message", {
            thread,
            // A Pilot's DM works in its own folder (pilotPlaceholder), never in whichever project was picked last.
            project: channel ? scope.project : undefined,
            text: prompt,
            pilot: detail.data?.pilot,
          });
        } catch (err) {
          settle(id, at);
          giveBack(said, id, opened.current, drafts, type);
          throw err;
        } finally {
          refresh();
        }
        window.setTimeout(() => settle(id, at), LAUNCH_GRACE_MS);
        return;
      }
      const tid = await call<string>("send", {
        ...promptLocation(task ? undefined : thread, path, task ? "local" : machine, !task && worktree),
        provider: provider.id,
        model: model.id,
        effort,
        text: prompt,
        permission_mode: thread && !task ? undefined : mode?.id || prefs.modes[provider.id],
      });
      updatePictures(() => []);
      // Sent: from here the thread reads what it runs on from the store, never this pick.
      pin(undefined);
      if (!thread || task) {
        setTask(false);
        setThread(tid);
        if (multi && !task && machine === "local") form("Share");
        multiplayer(false);
        setPage("Thread");
      }
      drafts.delete(thread || "new");
      type("");
      refresh();
    } finally {
      setCaret(undefined);
      working(false);
    }
  }
  const shelves = ["Pinned", "Active", "Settled"];
  function act(t: Thread, action: string | { Rename: string }) {
    return call("action", { thread: t.id, action }).then(() => {
      if (action === "Archive" && thread === t.id) go("New thread");
      else refresh();
      if (action !== "Settle" && action !== "Archive") return;
      const said = action === "Settle" ? "Settled" : "Archived";
      notify((toast) => toast.success(said, {
        description: t.title,
        duration: toastTime(said, t.title),
        action: {
          label: "Undo",
          onClick: () => void (action === "Settle"
            ? call("action", { thread: t.id, action: "Unsettle" })
            : call("restore_thread", { thread: t.id })).then(refresh),
        },
      }));
    });
  }
  function shelf(s: string, i: number) {
    const items = rows.filter((t) => (t.pinned ? 0 : t.settled ? 2 : 1) === i);
    if (!items.length) return null;
    const closed = shelvesClosed.includes(s);
    const projects = new Map<string, Thread[]>();
    if (groupByProject) {
      // One group per repository (`repo`), so two that share a name stay apart; it is shown by its name.
      for (const t of items) {
        const key = t.repo || t.workspace;
        if (!projects.has(key)) projects.set(key, []);
        projects.get(key)!.push(t);
      }
    }
    function row(t: Thread & Data) {
      const state = rowState(t, home.pending.some((q) => String(q.item.thread_id) === t.id), visits[t.id], thread === t.id);
      const live = state === "Working" || state === "Waiting";
      const diff =
        thread === t.id && changes.data?.length
          ? changes.data.reduce(
              (v, c) => [v[0] + (c.add || 0), v[1] + (c.del || 0)],
              [0, 0],
            )
          : [t.diff_add, t.diff_del];
      return (
        <div
          key={t.id}
          className="threadRow"
          onContextMenu={(e) => {
            if (targets.length && !sending) {
              e.preventDefault();
              continueOn(t.id, pointOf(e));
            }
          }}
          data-current={thread === t.id}
        >
          <button
            className="markPick"
            title="Project mark"
            data-trigger
            aria-expanded={popup === "Mark" && marking === t.id}
            onClick={() => {
              setMarking(t.id);
              menu(popup === "Mark" && marking === t.id ? "" : "Mark");
            }}
          >
            <ProjectMark {...markOf(t.workspace)} />
          </button>
          {popup === "Mark" && marking === t.id && (
            <Menu label="Project mark" keepOpenOnPick className="markMenu" close={() => menu("")}>
              <div className="menu-h truncate">{t.workspace.split(/[\\/]/).at(-1)}</div>
              <div className="markGrid" role="radiogroup" aria-label="Tone">
                {tones.map((tone) => (
                  <button key={tone} type="button" role="radio" aria-label={toneName(tone)} title={toneName(tone)}
                    aria-checked={markOf(t.workspace).tone === tone}
                    onClick={() => setMark(t.workspace, { ...markOf(t.workspace), tone })}>
                    <i style={{ background: "var(" + tone + ")" }} />
                  </button>
                ))}
              </div>
              <div className="markGrid" role="radiogroup" aria-label="Pattern">
                {patterns.map((pattern) => (
                  <button key={pattern} type="button" role="radio" aria-label={pattern}
                    aria-checked={markOf(t.workspace).pattern === pattern}
                    onClick={() => setMark(t.workspace, { ...markOf(t.workspace), pattern })}>
                    <ProjectMark pattern={pattern} tone={markOf(t.workspace).tone} />
                  </button>
                ))}
              </div>
            </Menu>
          )}
          <button
            className="threadLink"
            onClick={() => go("Thread", t.id)}
          >
            <span className="rowMeta">
              <span className="truncate grow">
                {t.workspace.split(/[\/]/).at(-1)}
              </span>
              {state !== "Idle" && <span className={"status " + state}>
                <Status status={state} />
                {live ? <Shimmer text={state} /> : state === "NeedsYou" ? "Needs you" : state}
              </span>}
              {state === "Working" ? (
                <Elapsed seconds={t.elapsed_secs} start={t.started_at_ms} />
              ) : (
                <span className="num" title={t.last_at_ms ? new Date(t.last_at_ms).toLocaleString() : undefined}>
                  {ago(t.last_at_ms)}
                </span>
              )}
            </span>
            <span className="truncate rowTitle">{t.title}</span>
            <span className="rowMeta">
              <Monitor />
              <span className="truncate">
                {t.machine_name || "This computer"}
              </span>
              {!!t.running_subagents && (
                <span>{t.running_subagents} running</span>
              )}
              {!!(diff[0] || diff[1]) && (
                <>
                  <span className="green">+{diff[0]}</span>
                  <span className="red">−{diff[1]}</span>
                </>
              )}
              {t.pr_number && (
                <>
                  <GitPullRequest />#{t.pr_number}
                </>
              )}
              <Glyph id={t.agent} />
            </span>
          </button>
          <div className="pin">
            <button title={t.pinned ? "Unpin" : "Pin"}
              onClick={() => act(t, t.pinned ? "Unpin" : "Pin")}>
              <Pin />
            </button>
            <button title="Rename" onClick={() => { setRename(t); menu("Rename"); }}>
              <SquarePen />
            </button>
            <button title={t.settled ? "Unsettle" : "Settle"}
              onClick={(e) => t.settled || t.pinned
                ? act(t, t.settled ? "Unsettle" : "Settle")
                : leave(e.currentTarget.closest(".threadRow"), () => act(t, "Settle"))}>
              <Check />
            </button>
            <button title="Archive" onClick={(e) => leave(e.currentTarget.closest(".threadRow"), () => act(t, "Archive"))}>
              <Archive />
            </button>
          </div>
        </div>
      );
    }
    return (
      <section key={s} className={i === 2 ? "settled" : ""}>
        <button
          className="shelf"
          aria-expanded={!closed}
          onClick={() =>
            collapse(
              closed
                ? shelvesClosed.filter((k) => k !== s)
                : [...shelvesClosed, s],
            )
          }
        >
          {s}
          <i />
          {items.length}
          <ChevronDown />
        </button>
        {!closed && (groupByProject ? [...projects].map(([key, threads]) => (
          <details key={key} open>
            <summary className="projectGroup cursor-pointer truncate p-2 text-(--t2)">
              <ProjectMark {...markOf(threads[0].workspace)} />
              {threads[0].workspace.split(/[\\/]/).at(-1)}
            </summary>
            {threads.map(row)}
          </details>
        )) : items.map(row))}
      </section>
    );
  }
  const selectModel = (p: Provider, m: Model, e?: string) => {
    const effort =
      e ||
      models.data?.defaults.efforts[p.id + "/" + m.id] ||
      m.recommended ||
      m.efforts[0] ||
      "";
    const next = { provider: p.id, model: m.id, effort };
    if (lands === "thread") return pin({ thread, pick: next });
    choose(next);
    if (effort && lands === "default")
      call("default", { provider: p.id, model: m.id, effort }).then(() =>
        settings((n) => n + 1),
      );
  };
  function useProject(path: string) {
    repo(path);
    computer("local");
    branch(false);
    go("New thread");
  }
  const addProject = (
    <>
      <Item icon={GitHub} label="Clone repo" onClick={() => menu("Clone")} />
      <Item icon={FolderOpen} label="Open folder" onClick={async () => {
        menu("");
        const path = await window.nova.folder(true);
        if (path) useProject(path);
      }} />
      <Item icon={Plus} label="New local" onClick={() => menu("New local")} />
    </>
  );
  // Localhost links open beside the chat in the Browser tool; external links open in the system browser.
  const navigation = useRef(0);
  useEffect(() => { navigation.current++; }, [thread, page]);
  const followLink = useCallback(async (url: string) => {
    const id = ++navigation.current;
    try {
      const parsed = new URL(url);
      if (!["localhost", "127.0.0.1", "[::1]"].includes(parsed.hostname))
        return await window.nova.openExternal(url);
      const target = thread && coding
        ? await previewUrl(url, thread, await rpc("v2_mesh_threads"))
        : url;
      if (id === navigation.current) open({ tool: "Browser", url: target } as Panel);
    } catch (e) {
      if (id === navigation.current) report(reason(e));
    }
  }, [thread, coding]);
  const planner = planOf(thread ? detail.data?.detail.limits : undefined, provider?.id);
  const account = sub(planner)?.id;
  const plans = limits.filter((a) => a.provider === planner && (!account || a.account_id === account));
  const overviewPanel = (beside || drawn) && (
    <Suspense fallback={null}>
    <Overview
      thread={current}
      machine={machineName}
      branch={branchName}
      changes={changes.data || []}
      agents={children}
      pending={home.pending}
      plans={plans}
      detail={detail.data?.detail}
      open={open}
      close={() => reveal(false)}
      drawer={drawn ? { open: !!drawer, hover: peekOverview } : undefined}
    />
    </Suspense>
  );
  const planMenu = popup === "Plan" && (
    <Menu label="Plan usage" className="right-0 usageMenu" close={() => menu("")}>
      <UsageList limits={plans} providers={providers} open={() => go("Usage")} />
    </Menu>
  );
  const bench = panel && (
            <Suspense fallback={null}>
            <Workbench
              {...{
                panel,
                scope,
                teachProject: project,
                open,
                save,
                prefs: { ...prefs, theme },
                rev,
                changes: changes.data || [],
                error: changes.error,
                hidden: !!popup,
                traces: messages,
              }}
            >
              {child && (
                <>
                  <div className="line">
                    <div className="min-w-0">
                      <b className="block truncate">{child.title}</b>
                      <small className="block truncate">{[child.model, child.effort, child.worktree].filter(Boolean).join(" / ")}</small>
                    </div>
                    <button className="shrink-0" onClick={() => go("Thread", child.id)}>
                      Open thread
                    </button>
                  </div>
                  {sideData.error}
                  <Transcript
                    key={child.id}
                    messages={sideData.data?.messages || []}
                    live={streams[child.id]?.text || ""}
                    working={child.running && !sideQuestions.length}
                    changes={[]}
                    artifacts={sideData.data?.artifacts || []}
                    open={open}
                    stopTurn={() => void call("stopChild", { thread, id: child.id }).then(refresh, (e) => report(reason(e)))}
                  />
                  {sideQuestions.map((q) => (
                    <Approval key={q.item.id} question={q} refresh={refresh} />
                  ))}
                  {child.running && (
                    <button
                      onClick={() =>
                        call("stopChild", { thread, id: child.id }).then(
                          refresh,
                        )
                      }
                    >
                      Stop side thread
                    </button>
                  )}
                  <SideComposer key={"say" + child.id} title={child.title || child.model} running={child.running}
                    send={(say) => call("send", sideSend(child.id, say)).then(refresh, (e) => {
                      report(reason(e));
                      throw e;
                    })} />
                </>
              )}
            </Workbench>
            </Suspense>
  );
  const fail =
    error ||
    snapshots.error ||
    models.error ||
    detail.error ||
    usage.error ||
    fleet.error;
  // An error is the toaster's error notice, under the eyebrow Error: held twice a notice's time and under the pointer,
  // and gone once dismissed or when the person moves on (go clears it). A read that keeps failing says so once.
  useEffect(() => {
    if (!fail) return notify((toast) => toast.dismiss("fail"));
    notify((toast) => toast.error("Error", {
      id: "fail",
      description: fail,
      duration: errorTime(fail),
      onDismiss: () => report((cur) => (cur === fail ? "" : cur)),
      onAutoClose: () => report((cur) => (cur === fail ? "" : cur)),
    }));
  }, [fail]);
  return (
    <ConnectContext.Provider value={link}>
    <Follow.Provider value={followLink}>
    <ProjectFiles.Provider value={projectFiles}>
    {/* A thread another computer runs: its pictures come from there. */}
    <Host.Provider value={detail.data?.host}>
    <div
      className="shell"
      onPointerDown={(e) => {
        if (suggesting && !(e.target as Element).closest(".suggest, .composer textarea")) hush(text);
        if (
          popup &&
          !["Settings", "Search", "Archive", "Rename", "Clone", "New local"].includes(popup) &&
          !(e.target as Element).closest(".menu,[data-trigger],.usageDock")
        )
          menu("");
      }}
    >
      <aside className="rail">
        <button
          className="identity"
          title="Switch workspace"
          aria-label="Switch workspace"
          aria-expanded={popup === "Workspaces"}
          data-trigger
          onClick={() => menu(popup === "Workspaces" ? "" : "Workspaces")}
        >
          {Array.from(String(space?.name || "Personal"))[0]}
        </button>
        {popup === "Workspaces" && (
          <Menu label="Switch workspace" className="left-full! ml-1 top-2! bottom-auto! origin-top-left!" close={() => menu("")}>
            <div className="menu-h">Workspaces</div>
            {home.spaces.map((s) => (
              <Item key={s.id} icon={LayoutGrid} label={s.name} current={s.id === space?.id}
                onClick={() => { selectSpace(s.id); go("Activity"); }} />
            ))}
            <i className="menu-sep" />
            <Item icon={Plus} label="New workspace" onClick={() => { go("Activity"); form("New workspace"); }} />
          </Menu>
        )}
        <button
          title="Threads"
          aria-pressed={coding}
          onClick={() => go("New thread")}
        >
          <Code2 />
        </button>
        <button
          title="Workspace"
          aria-pressed={work}
          onClick={() => go("Activity")}
        >
          <MessageSquare />
        </button>
        <div className="rail-sep" aria-hidden="true" />
        <button
          title="Command Center"
          aria-pressed={center.includes(page)}
          onClick={() => go("Control")}
        >
          <LayoutGrid />
          {home.pending.length > 0 && (
            <span className="count">{home.pending.length}</span>
          )}
        </button>
        <button
          title="Artifacts"
          aria-pressed={page === "Artifacts"}
          onClick={() => go("Artifacts")}
        >
          <Artifact />
        </button>
        <button
          title="Customize"
          aria-pressed={customize.includes(page)}
          onClick={() => go("Connectors")}
        >
          <Sliders />
        </button>
        <div className="grow" />
        <Suspense fallback={null}>
          <UpdateHost thread={thread} page={page} go={go} />
        </Suspense>
        <div className="usageDock" onMouseEnter={() => hover(true)} onMouseLeave={() => hover(false)}>
          <Suspense fallback={null}><Quota limits={limits} open={() => menu(popup === "Usage" ? "" : "Usage")} /></Suspense>
          {(peeking || popup === "Usage") && (
            <div className="menu usagePop" role="dialog" aria-label="Plan usage"
              onKeyDown={(e) => e.key === "Escape" && menu("")}>
              <div className="menu-h">Plan usage</div>
              <UsageList limits={limits} providers={providers} open={() => go("Usage")} />
            </div>
          )}
        </div>
        <button
          title="Looking Glass"
          onClick={() => {
            menu("Search");
            search("");
          }}
        >
          <Search />
        </button>
        <button title="Settings" onClick={() => openSettings()}>
          <Settings2 />
        </button>
        <button
          title="Account"
          className="me"
          data-trigger
          aria-haspopup="true"
          aria-expanded={popup === "Profile"}
          onClick={() => menu(popup === "Profile" ? "" : "Profile")}
        >
          <Avatar profile={prefs.profile} />
        </button>
        {popup === "Profile" && (
          <Menu label="Account" className="profileMenu" close={() => menu("")}>
            {(() => {
              const me = profileOf(link.status, machines.find((m) => m.this)?.name || "");
              // A display name leads; the account or computer it stood for moves to the line under it.
              const named = prefs.profile?.name;
              return (
                <>
                  <div className="who">
                    <Avatar profile={prefs.profile} />
                    <span className="itemText">
                      <b className="truncate">{named || me.name}</b>
                      <small className="truncate">{named && me.signedIn ? me.name : me.detail}</small>
                    </span>
                  </div>
                  <Item icon={PenLine} label="Edit profile" onClick={() => openSettings("General")} />
                  {!me.signedIn && !link.error && (
                    <Item icon={GitHub} label="Sign in with GitHub" hint="Nova Connect"
                      onClick={() => {
                        link.ask("github");
                        go("Machines");
                      }} />
                  )}
                </>
              );
            })()}
            <Item
              icon={Monitor}
              label={machines.find((m) => m.this)?.name || "This computer"}
              hint={
                machines.filter((m) => m.online).length +
                " of " +
                Math.max(1, machines.length) +
                " computers online"
              }
              onClick={() => go("Machines")}
            />
            <div className="menu-h">Appearance</div>
            <div className="seg menuSeg" aria-label="Theme">
              {themes.map((t) => (
                <button
                  key={t}
                  type="button"
                  aria-pressed={prefs.theme === t}
                  onClick={() => save({ theme: t })}
                >
                  {t[0].toUpperCase() + t.slice(1)}
                </button>
              ))}
            </div>
            <i className="menu-sep" />
            <Item
              icon={Activity}
              label="Usage"
              onClick={() => go("Usage")}
            />
            <Item
              icon={Settings2}
              label="Settings"
              onClick={() => openSettings()}
            />
          </Menu>
        )}
      </aside>
      {P ? (
        <P.Group className="split" elementRef={split} snapBehavior="on-release">
          {sidebar && (
            <P.Panel key="side" id="side" className="pane" panelRef={sidePanel} style={{ overflow: "hidden" }}
              defaultSize={sideStart} minSize={232} maxSize={440} snapSizes={[232, 304, 440]}
              collapsible collapsedSize={0} collapsedThreshold={174} groupResizeBehavior="preserve-pixel-size"
              onResize={keepSideWidth}>
              <Slot host={hosts.side} />
            </P.Panel>
          )}
          {sidebar && (
            <P.Separator key="edge" className="edge" aria-label="Sidebar width"
              onPointerDown={() => snapping("on release")} onKeyDown={() => snapping("now")} />
          )}
          <P.Panel key="main" id="main" className="pane" style={{ overflow: "hidden" }} minSize={360}>
            <Slot host={hosts.main} />
          </P.Panel>
        </P.Group>
      ) : (
        <div className="split" data-plain style={{ "--side": sideStart + "px" } as React.CSSProperties}>
          {sidebar && <div className="pane side"><Slot host={hosts.side} /></div>}
          {sidebar && <div className="edge" />}
          <div className="pane grow"><Slot host={hosts.main} /></div>
        </div>
      )}
      {sidebar && createPortal(
        <aside className="sidebar">
          {work ? (
            <>
              <div className="line">
                <b className="truncate">{space?.name || "Workspace"}</b>
                <button
                  title="New"
                  onClick={() => form("New")}
                >
                  <SquarePen />
                </button>
              </div>
              <div className="scroll workspaceList">
                <button
                  className="wide"
                  aria-pressed={page === "Activity"}
                  onClick={() => go("Activity")}
                >
                  <Activity />
                  Activity
                </button>
                <div className="line">
                  <h4>Channels</h4>
                  <button
                    title="New channel"
                    onClick={() => form("New channel")}
                  >
                    <Plus />
                  </button>
                </div>
                <button className="wide" onClick={() => form("Join room")}>
                  <MessageSquare />Join room
                </button>
                {!home.channels.length && <p>No channels yet</p>}
                {home.channels.map((c) => (
                  <Room
                    key={c.id}
                    face={<ChannelTile />}
                    name={c.title}
                    last={c.last}
                    quiet="No messages yet"
                    open={c === channel}
                    onClick={() => go("Thread", c.id.slice(1))}
                  />
                ))}
                <div className="line">
                  <h4>Pilots</h4>
                  <button
                    title="Add Pilot"
                    onClick={() => form("Create Pilot")}
                  >
                    <Plus />
                  </button>
                </div>
                {home.pilots.map((p) => (
                  <Room
                    key={p.id}
                    face={<Bot id={p.id} />}
                    name={p.name}
                    last={p.last}
                    quiet={activity.data?.status.find((r: Data) => r.id === p.id)?.task || p.role}
                    open={p === pilot}
                    onClick={() => messagePilot(p.id)}
                    onContextMenu={(e) => {
                      e.preventDefault();
                      aimPilot({ id: p.id, at: pointOf(e) });
                    }}
                  />
                ))}
              </div>
            </>
          ) : (
            <>
              <div className="line">
                <b className="grow">Threads</b>
                <button title="Search threads" onClick={() => menu("Search")}>
                  <Search />
                </button>
                <button title="Thread options" data-trigger aria-expanded={popup === "Thread options"}
                  onClick={() => menu(popup === "Thread options" ? "" : "Thread options")}>
                  <Ellipsis />
                </button>
                <button title="Open project" data-trigger aria-expanded={popup === "Add project"}
                  onClick={() => menu(popup === "Add project" ? "" : "Add project")}>
                  <FolderOpen />
                </button>
                <button title="Compose" onClick={() => go("New thread")}>
                  <Plus />
                </button>
              </div>
              {(popup === "Add project" || popup === "Thread options") && (
                <Menu label={popup} className="top-11! right-2 bottom-auto! origin-top-right!" close={() => menu("")}>
                  {popup === "Add project" ? addProject : (
                    <>
                      <Item icon={FolderOpen} label="Group by project" current={groupByProject}
                        aria-pressed={groupByProject} onClick={() => {
                          group(!groupByProject);
                          localStorage.setItem("groupByProject", groupByProject ? "off" : "on");
                          menu("");
                        }} />
                      <Item icon={Archive} label="Archived threads" onClick={() => menu("Archive")} />
                    </>
                  )}
                </Menu>
              )}
              {!rows.length && (
                <div className="empty">
                  <b>No threads yet</b>
                  <p>Start one with New thread</p>
                </div>
              )}
              <div className="scroll shelves">
                {shelves.slice(0, 2).map(shelf)}
              </div>
              {shelf("Settled", 2)}
            </>
          )}
        </aside>,
        hosts.side,
      )}
      {createPortal(
      <main>
        <header>
          {(work || coding) && (
            <button title="Toggle sidebar" onClick={toggleSidebar}>
              <PanelLeft />
            </button>
          )}
          <div className="navArrows">
            <button title={mac ? "Back (\u2318[)" : "Back (Alt+Left)"} aria-label="Back" disabled={!places.canBack(trail)}
              onClick={() => travel(-1)}>
              <ArrowLeft />
            </button>
            <button title={mac ? "Forward (\u2318])" : "Forward (Alt+Right)"} aria-label="Forward"
              disabled={!places.canForward(trail)} onClick={() => travel(1)}>
              <ChevronRight />
            </button>
          </div>
          {channel && <ChannelTile />}
          <b className="truncate">
            {pilot?.name || channel?.title || current?.title || section}
          </b>
          {coding && current && (
            <button
              title={current.settled ? "Unsettle thread" : "Settle thread"}
              onClick={() => act(current, current.settled ? "Unsettle" : "Settle")}
            >
              <Archive />
            </button>
          )}
          <div className="grow" />
          {!!children.length && (
            <Suspense fallback={null}>
              <SideThreads agents={children} pending={home.pending} open={open} />
            </Suspense>
          )}
          {(channel || (coding && current && shared !== "member")) && (
            <button className="tb" onClick={() => form(channel ? "Share room" : "Share")}>{channel ? "Share room" : "Share"}</button>
          )}
          {coding && current && targets.length > 0 && (
            <button className="tb" disabled={sending} data-trigger aria-expanded={popup === "Continue on"}
              onClick={(e) => popup === "Continue on" ? menu("") : continueOn(current.id, under(e.currentTarget))}>
              <Monitor />Continue on…
            </button>
          )}
          <button
            title="Refresh"
            onClick={() => {
              void link.refreshStatus();
              refresh();
              settings((n) => n + 1);
            }}
          >
            <RefreshCw />
          </button>
          {(pilot || channel) && (
            <button
              className="tb"
              aria-pressed={details && !panel}
              onClick={() => {
                if (panel) open(undefined);
                showDetails(!!panel || !details);
              }}
            >
              Details
            </button>
          )}
          {coding && current && (
            <button
              className="tb"
              title="Overview"
              data-overview
              aria-pressed={!panel && (roomy ? overview : !!drawer)}
              onMouseEnter={() => !roomy && !panel && peekOverview(true)}
              onMouseLeave={() => !roomy && peekOverview(false)}
              onClick={() => {
                if (panel) open(undefined);
                reveal(!!panel || !(roomy ? overview : drawer === "open"));
              }}
            >
              <PanelRight />
              Overview
            </button>
          )}
          {starter && (
            <button
              className="tb"
              aria-pressed={!!panel}
              onClick={() => open(panel ? undefined : { tool: "Tools" })}
            >
              <Sliders />
              Tools
            </button>
          )}
        </header>
        {P ? (
          <P.Group className="workspace" elementRef={room}>
            <P.Panel key="center" id="center" className="pane center" style={{ overflow: "hidden" }} minSize={360}>
              <Slot host={hosts.center} />
            </P.Panel>
            {panel && <P.Separator key="tools" className="edge" aria-label="Tools width" />}
            {panel && (
              <P.Panel key="bench" id="bench" className="pane" style={{ overflow: "hidden" }}
                defaultSize="50%" minSize="25%" maxSize="75%">
                {bench}
              </P.Panel>
            )}
          </P.Group>
        ) : (
          <div className="workspace" data-plain ref={room}>
            <div className="pane center grow"><Slot host={hosts.center} /></div>
            {panel && <div className="pane half">{bench}</div>}
          </div>
        )}
      </main>,
        hosts.main,
      )}
      {createPortal(
        <>
          {starter ? (
            <div className={"chat " + (newThread ? "new [scrollbar-gutter:stable_both-edges]" : work ? "conversation" : "")}
              data-beside={beside || undefined}>
              {shared && <Suspense fallback={null}><Session key={thread} thread={thread!} guest={shared === "member"} typing={text.length} /></Suspense>}
              {shared !== "member" && <>
              {newThread ? (
                <div className="welcome measure">
                  <div
                    className="mark"
                    dangerouslySetInnerHTML={{ __html: mark }}
                  />
                  <h1>What should we build?</h1>
                  <p>Pick a repo and computer, or just describe the change.</p>
                </div>
              ) : (
                <>
                  <OfflineBanner host={detail.data?.host} />
                  <Transcript
                    key={thread}
                    thread={thread}
                    messages={messages}
                    conversation={pilot || channel ? {
                      pilot, members: detail.data?.members || [], pilots: home.pilots,
                      speaker: speakers[thread!],
                    } : undefined}
                    live={streams[thread!]?.text || ""}
                    working={running && !questions.length}
                    sent={asking[thread!]}
                    changes={coding ? changes.data || [] : []}
                    turns={coding ? edits.data : undefined}
                    artifacts={detail.data?.artifacts || []}
                    open={open}
                    agents={children}
                    stopAgents={() => void Promise.all(children.filter((a) => a.running)
                      .map((a) => call("stopChild", { thread, id: a.id }))).then(refresh, (e) => report(reason(e)))}
                    stopAgent={(id) => void call("stopChild", { thread, id }).then(refresh, (e) => report(reason(e)))}
                    stopTurn={stop}
                    root={current ? rootOf(current, rows) : scope.project}
                  />
                </>
              )}
              <div className="measure composerArea">
                {newThread && (
                  <div className="setup" role="group" aria-label="Where it runs">
                    <button data-trigger aria-expanded={popup === "Project"} onClick={() => menu("Project")}>
                      {scope.project ? <ProjectMark {...markOf(scope.project)} /> : <Repo />}
                      <span className="truncate">
                        {home.projects.find((p) => p.path === scope.project)?.name || "Choose repo"}
                      </span>
                      <ChevronDown />
                    </button>
                    <i aria-hidden />
                    <button data-trigger aria-expanded={popup === "Machine"} onClick={() => menu("Machine")}>
                      <Monitor />
                      <span className="truncate">
                        {machines.find((m) => m.key === machine)?.name || "This computer"}
                      </span>
                      <ChevronDown />
                    </button>
                    <i aria-hidden />
                    <button aria-pressed={worktree} disabled={machine !== "local"} title="Run in a new git worktree" onClick={() => branch(!worktree)}>
                      <Worktree />
                      New worktree
                      <span className="toggle" aria-hidden />
                    </button>
                    <i aria-hidden />
                    <button aria-pressed={multi && machine === "local"} disabled={machine !== "local"} onClick={() => multiplayer(!multi)}>
                      {machine === "local" && multi ? "Multiplayer" : "Private"}<span className="toggle" aria-hidden />
                    </button>
                  </div>
                )}
                {questions.map((q) => (
                  <Approval key={q.item.id} question={q} refresh={refresh} />
                ))}
                {popup === "Project" && (
                  <Menu label="Repository" close={() => menu("")}>
                    <div className="menu-h">Repository</div>
                    {home.projects.map((p) => (
                      <Item
                        key={p.path}
                        icon={Repo}
                        label={p.name}
                        current={p.path === scope.project}
                        onClick={() => {
                          repo(p.path);
                          menu("");
                        }}
                      />
                    ))}
                    <i className="menu-sep" />
                    {addProject}
                  </Menu>
                )}
                {popup === "Machine" && (
                  <Menu label="Computer" close={() => menu("")}>
                    <div className="menu-h">Run on</div>
                    <Item
                      icon={Monitor}
                      label="This computer"
                      current={machine === "local"}
                      onClick={() => {
                        computer("local");
                        menu("");
                      }}
                    />
                    {machines
                      .filter((m) => !m.this && (!m.connection || m.state === "Active"))
                      .map((m) => (
                        <Item
                          key={m.key}
                          icon={Monitor}
                          label={m.name}
                          hint={m.online ? undefined : "Offline"}
                          disabled={!m.online}
                          current={machine === m.key}
                          onClick={() => {
                            branch(false);
                            computer(m.key);
                            // A model that computer does not offer moves to one it does, before the send can fail.
                            const there = offered(providers, m.providers);
                            if (there[0] && !there.includes(provider)) choose({ provider: there[0].id });
                            menu("");
                          }}
                        />
                      ))}
                  </Menu>
                )}
                {popup === "Models" && (
                  <ModelPicker
                    provider={provider} providers={offered(visibleProviders(providers, prefs.hidden, provider.id, model?.id), chosen?.providers)} model={model} effort={effort}
                    selectModel={selectModel} stars={prefs.stars} save={save} sub={sub}
                    mode={coding ? mode : undefined} moding={moding} showModes={showModes} modeTrigger={modeTrigger}
                    close={() => {
                      menu("");
                      showModes(false);
                    }}
                  >
                    {moding && coding && access.data && mode && (
                      <ModeSlots
                        access={access.data}
                        current={mode}
                        step={setMode}
                        pick={(id) => {
                          void setMode(id);
                          showModes(false);
                          modeTrigger.current?.focus();
                        }}
                      />
                    )}
                  </ModelPicker>
                )}
                {suggesting && (
                  <div
                    className="menu suggest"
                    role="listbox"
                    id="suggestions"
                    aria-label={slash ? "Commands" : "Mentions"}
                  >
                    {[...groups].map(([label, items]) => !!items.length && (
                      <div key={label} role="group" aria-label={label}>
                        <div className="menu-h truncate" title={label}>{label}</div>
                        {items.map((t) => {
                          const i = suggestions.indexOf(t);
                          const Icon = t.icon;
                          return (
                            <button
                              key={t.insert || t.label}
                              type="button"
                              role="option"
                              id={"suggestion-" + i}
                              className="item"
                              tabIndex={-1}
                              aria-selected={i === pickAt}
                              onPointerMove={() => point(i)}
                              onMouseDown={(e) => e.preventDefault()}
                              onClick={() => complete(t)}
                            >
                              <Icon />
                              <span className="itemText">
                                <span className="truncate">{t.label}</span>
                                {t.hint && <small className="truncate">{t.hint}</small>}
                              </span>
                              {i === pickAt && <kbd>Enter</kbd>}
                            </button>
                          );
                        })}
                      </div>
                    ))}
                  </div>
                )}
                {!!pictures.length && (
                  <div className="draftImages">
                    {pictures.map((file, i) => (
                      <button key={i} disabled={busy} aria-label={"Remove " + file.name}
                        onClick={() => {
                          updatePictures((files) => files.filter((_, index) => index !== i));
                          input.current?.focus();
                        }}>
                        <Thumbnail file={file} />
                        <X />
                      </button>
                    ))}
                  </div>
                )}
                {(unoffered || detail.data?.checkpoint || detail.data?.detail.limit) && (
                  <Suspense fallback={null}>
                    <ThreadActions thread={thread || ""} hold={detail.data?.detail.limit} refresh={refresh} report={report}
                      unavailable={unoffered}
                      run={coding && !task && thread && model && detail.data?.checkpoint && !running
                        ? { checkpoint: detail.data.checkpoint, provider: provider.id, model: model.id,
                            name: modelName, effort, place, clear: () => pin((current) => current === kept ? undefined : current) }
                        : undefined} />
                  </Suspense>
                )}
                <div className="composer"
                  onDragOver={(e) => {
                    if (e.dataTransfer.types.includes("Files")) e.preventDefault();
                  }}
                  onDrop={(e) => {
                    if (!e.dataTransfer.types.includes("Files")) return;
                    e.preventDefault();
                    if (!busy) attach(imageFiles(e.dataTransfer));
                    input.current?.focus();
                  }}
                >
                  <textarea
                    onPaste={(e) => {
                      if (busy) {
                        if (e.clipboardData.types.includes("Files")) e.preventDefault();
                        return;
                      }
                      const result = pasteImages(e.clipboardData, window.nova.clipboardImage);
                      if (Array.isArray(result) || !e.clipboardData.getData("text/plain")) e.preventDefault();
                      if (Array.isArray(result)) attach(result);
                      else void result.then(attach).catch((err) => report(reason(err)));
                    }}
                    ref={input}
                    rows={1}
                    aria-label="Message"
                    aria-controls={suggesting ? "suggestions" : undefined}
                    aria-activedescendant={suggesting ? "suggestion-" + pickAt : undefined}
                    value={text}
                    placeholder={
                      newThread
                        ? "Describe a task or ask a question…"
                        : task
                          ? "Task in " + (home.projects.find((p) => p.path === scope.project)?.name || "a project") + "…"
                          : pilot
                            ? pilotPlaceholder(pilot.name, pilotFolder)
                            : channel
                              ? "Message #" + channel.title
                              : "Send a follow-up…"
                    }
                    onFocus={() => hush("")}
                    onSelect={(e) => setCaret(e.currentTarget.selectionStart)}
                    onChange={(e) => {
                      setCaret(e.currentTarget.selectionStart);
                      hush("");
                      type(e.target.value);
                    }}
                    onKeyDown={(e) => {
                      const enter =
                        e.key === "Enter" &&
                        !e.shiftKey &&
                        !e.nativeEvent.isComposing;
                      if (suggesting) {
                        const n = suggestions.length;
                        if (e.key === "ArrowDown" || e.key === "ArrowUp") {
                          e.preventDefault();
                          point((pickAt + (e.key === "ArrowDown" ? 1 : n - 1)) % n);
                          return;
                        }
                        if (enter || e.key === "Tab") {
                          e.preventDefault();
                          complete(suggestions[pickAt] ?? suggestions[0]);
                          return;
                        }
                        if (e.key === "Escape") {
                          e.stopPropagation();
                          hush(text);
                          return;
                        }
                      }
                      // Shift+Tab opens the permission modes in the effort picker; there it steps through them.
                      if (e.key === "Tab" && e.shiftKey && coding && mode) {
                        e.preventDefault();
                        showModes(true);
                        menu("Models");
                        return;
                      }
                      if (enter) {
                        e.preventDefault();
                        send();
                      }
                    }}
                  />
                  <div className="composeBar">
                    <button
                      className="add"
                      title="Add"
                      data-trigger
                      aria-expanded={popup === "Add"}
                      onClick={() => menu(popup === "Add" ? "" : "Add")}
                    >
                      <Plus />
                    </button>
                    {popup === "Add" && (
                      <Menu label="Add" className="addMenu" close={() => menu("")}>
                        <Item
                          icon={AtSign}
                          label="Mention a file"
                          hint="Find files, threads and images"
                          onClick={() => {
                            menu("");
                            setCaret(undefined);
                            hush("");
                            type(text + (text && !/\s$/.test(text) ? " @" : "@"));
                            input.current?.focus();
                          }}
                        />
                        <Item
                          icon={Slash}
                          label="Commands"
                          hint="Agent commands, tools and pages"
                          onClick={() => {
                            menu("");
                            setCaret(undefined);
                            hush("");
                            type(text + (text && !/\s$/.test(text) ? " /" : "/"));
                            input.current?.focus();
                          }}
                        />
                      </Menu>
                    )}
                    <div className="grow" />
                    {(pilot || channel) && (
                      <button
                        className="task"
                        title="Start a separate coding thread"
                        aria-pressed={task}
                        disabled={busy}
                        onClick={() => {
                          setTask(!task);
                          input.current?.focus();
                        }}
                      >
                        <SquarePen /> Task
                      </button>
                    )}
                    {pilot && pilotProvider && (
                      <PilotModel
                        key={pilot.id}
                        pilot={pilot}
                        provider={pilotProvider}
                        refresh={refresh}
                        open={popup === "Pilot model"}
                        show={(on) => menu(on ? "Pilot model" : "")}
                      />
                    )}
                    {(coding || (channel && task)) && (
                      <button
                        className="model"
                        data-trigger
                        aria-expanded={popup === "Models"}
                        onClick={() => {
                          showModes(false);
                          menu(popup ? "" : "Models");
                        }}
                      >
                        {modelName}{" "}
                        {effort && <span>{effortLabel(effort, model.efforts)}</span>}
                      </button>
                    )}
                    {running && !text ? (
                      <button
                        className="primary send"
                        title={stopping === thread ? "Stopping" : "Stop"}
                        aria-busy={stopping === thread}
                        onClick={stop}
                      >
                        {stopping === thread ? <Ring /> : <Square />}
                      </button>
                    ) : (
                      <button
                        className="primary send"
                        disabled={!canSend}
                        title={task ? "Start task" : "Send"}
                        onClick={send}
                      >
                        <ArrowUp />
                      </button>
                    )}
                  </div>
                </div>
                {coding && !beside && (
                  <Suspense fallback={null}><Footer
                    covered={!!drawn && !!drawer}
                    expanded={popup === "Plan"}
                    provider={planner}
                    account={account}
                    limits={limits}
                    detail={thread ? detail.data?.detail : undefined}
                    open={() => menu(popup === "Plan" ? "" : "Plan")}
                  >
                    <button className="branch" title={"Branch " + branchName} disabled={newThread}
                      onClick={() => open({ tool: "Changes" })}>
                      <GitBranch />
                      <span className="truncate">{branchName}</span>
                    </button>
                    {planMenu}
                  </Footer></Suspense>
                )}
                {newThread && (
                  <div className="starters">
                    {starters.map(({ icon: Icon, name, note, prompt }) => (
                      <button
                        className="wide"
                        key={name}
                        onClick={() => {
                          type(prompt);
                          input.current?.focus();
                        }}
                      >
                        <Icon />
                        {name}
                        <span className="truncate">{note}</span>
                        <ChevronRight className="ml-auto" />
                      </button>
                    ))}
                  </div>
                )}
              </div>
              </>}
            </div>
          ) : (
            <Suspense fallback={null}>
              <Station {...station} />
            </Suspense>
          )}
          {overviewPanel}
          {starter && work && (
            <Suspense fallback={null}>
              <Station
                {...station}
                compact
                visible={(!!pilot || !!channel) && details && !panel}
              />
            </Suspense>
          )}
        </>,
        hosts.center,
      )}
      {(["Archive", "Rename", "Clone", "New local"].includes(popup) || (popup === "Search" && palette)) && (
        <Suspense fallback={null}>
          <Popups
            {...{
              popup, creating, setCreating, rename, archived, act, useProject, report, go, menu,
              palette, query, search, provider, active, home, rows, commands, files, ranked, messagePilot, command, open,
            }}
          />
        </Suspense>
      )}
      {popup === "Continue on" && handoff && targets.length > 0 && (
        <Menu label="Continue on" at={handoff.at} close={() => menu("")}>
          <div className="menu-h">Continue on…</div>
          {targets.map((m) => <HandoffItem key={m.key} machine={m} thread={handoff.thread}
            begin={() => {
              menu("");
              transfer(true);
              notify((toast) => toast.loading("Copying thread to " + m.name + "…", { id: "handoff" }));
            }}
            done={(message) => {
              transfer(false);
              notify((toast) => toast.success(message, { id: "handoff", duration: toastTime(message) }));
            }}
            fail={(message) => {
              transfer(false);
              notify((toast) => toast.dismiss("handoff"));
              report(message);
            }} />)}
        </Menu>
      )}
      {pilotMenu && (() => {
        const p = home.pilots.find((x) => x.id === pilotMenu.id);
        if (!p) return null;
        const act = (action: string) => () => void pilotAct(p.id, action);
        return (
          <Menu label={p.name + " options"} at={pilotMenu.at} close={() => aimPilot(undefined)}>
            <div className="menu-h">{p.name}</div>
            <Item icon={MessageSquare} label="Message" onClick={act("Message")} />
            <Item icon={PenLine} label="Rename" onClick={act("Rename Pilot")} />
            <Item icon={Settings2} label="Edit" hint="Job, model and effort" onClick={act("Edit Pilot")} />
            <Item icon={Clock} label={p.routine ? "Edit routine" : "Add routine"} onClick={act(p.routine ? "Edit routine" : "Add routine")} />
            <Item icon={Plug} label="Connectors" hint="What it may use" onClick={act("Connectors")} />
            <i className="menu-sep" />
            <Item icon={Reset} label="Clear memory" hint="Starts fresh, keeps the Pilot" onClick={act("Reset Pilot")} />
            <Item icon={X} label="Delete Pilot" tone="danger" onClick={act("Delete Pilot")} />
          </Menu>
        );
      })()}
      {createPortal(<Toasts theme={theme === "dark" ? "dark" : "light"} />, hosts.center)}
      {pending && !sending && page !== "Machines" && popup !== "Settings" && (
        <section className="connectToast" role="status">
          <div className="flex items-center gap-2"><Monitor /><b>{pending.name} wants to connect</b></div>
          <p>Type the code {pending.name} shows</p>
          <div className="flex items-center gap-2">
            <button onClick={() => dismiss([...dismissed, pending.key])}>Dismiss</button>
            <Admit machine={pending} busy={link.busy} update={link.update} />
          </div>
        </section>
      )}
      {roomDialog && (
        <Suspense fallback={null}>
          <RoomInvite key={edit + roomLink} action={edit} initial={roomLink} channels={home.channels}
            thread={thread} close={() => { form(""); refresh(); }} open={(id) => { form(""); refresh(); go("Thread", id); }} />
        </Suspense>
      )}
      {popup === "Settings" && (
        <Suspense fallback={null}>
          <Settings
            {...{
              prefs,
              save,
              thread,
              model: model?.id || "",
              providers,
              accounts,
              defaults: models.data?.defaults,
              home,
              machines,
              start: settingsAt,
              close: () => menu(""),
              refresh: () => settings((n) => n + 1),
            }}
          />
        </Suspense>
      )}
    </div>
    </Host.Provider>
    </ProjectFiles.Provider>
    </Follow.Provider>
    </ConnectContext.Provider>
  );
}
// The size of a dither dot (theme.css --cell): a whole number of device pixels, about one CSS pixel, so the dots
// stay crisp at 125% or 150% scaling.
export const ditherCell = (dpr: number) => +(Math.max(1, Math.round(dpr)) / dpr).toFixed(4) + "px";
// The platform the window draws its chrome for (theme.css :root[data-platform]): macOS keeps a strip for its lights.
export const platformName = (p: string) => (p === "darwin" ? "macos" : p === "win32" ? "windows" : p);
// The window mounts the app; a test that renders one of its parts has no document.
if (typeof document !== "undefined") {
  document.documentElement.dataset.platform = platformName(window.nova.platform);
  const cell = () => document.documentElement.style.setProperty("--cell", ditherCell(devicePixelRatio));
  cell();
  addEventListener("resize", cell);
  createRoot(document.getElementById("root")!).render(<App />);
  requestIdleCallback(() => void Promise.all([loadPages(), loadMarkdown(), loadBench(), loadToasts(), loadPalette(), loadScore()]), { timeout: 1500 });
}
