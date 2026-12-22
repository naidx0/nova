import { createRoot } from "react-dom/client";
import { invalidImages, imageWarning, imageFiles, imagePrompt, pasteImages } from "./images";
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
  Check,
  Ellipsis,
  Pin,
  ChevronDown,
  ChevronRight,
  ArrowUp,
  Square,
  FolderOpen,
  Monitor,
  MachineBadge,
  machineIcon,
  GitBranch,
  Plus,
  WifiSlash,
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
  Reset,
  ProjectMark,
  patterns,
  tones,
  toneName,
  toolIcons,
} from "./icons";
import { setMotion } from "./motion";
import * as places from "./history";
import type { PanelImperativeHandle } from "react-resizable-panels";
import { Menu, Item, currentMode, modeForSend, pointOf, under, type Modes, type Point } from "./menu";
import { Admit, arrived, ConnectContext, copyOwner, destinations, HandoffItem, JoinedNotice, menuSignIn, ownerOffline, seenWords, previewUrl, profileOf, promptLocation, remoteOff, useConnect, useOwnerFolder } from "./connect";
import { ago, rowState, type RowState } from "./row_state";
import mark from "../../docs/design/v2/brand/orbital-aperture.svg?raw";
import {
  call,
  initial,
  rpc,
  reason,
  keptSpeed,
  useQuery,
  useEach,
  useLive,
  queries,
  connect,
  tools,
  olderModels,
  effortLabel,
  localProviders,
  removedProvider,
  visibleProviders,
  said,
  label,
  via,
  type Home,
  type Last,
  type ConnectAuth,
  type Data,
  type Prefs,
  type Panel,
  type Change,
  type Model,
  type Provider,
  type Thread,
  type ThreadMention,
  type Subagent,
  type DesktopRpc,
} from "./api";
import { ChannelTile, PilotModel, assignedProvider, pilotPlaceholder, pilotProviders, pages, center, customize, rank, useScore, loadScore, syncMarks } from "./roster_base";
// The thread also loads the Pilot artwork after the first paint. Reserve its tile for an early workspace switch.
const Bot = lazy(() => import("./roster").then(m => ({ default: m.Bot })));
// The pages and Settings are not drawn at launch: they load after the first paint, before anyone opens one.
const loadPages = () => import("./pages");
const Station = lazy(() => loadPages().then((m) => ({ default: m.Station })));
const Settings = lazy(() => loadPages().then((m) => ({ default: m.Settings })));
const ThreadActions = lazy(loadPages);
const HistorySheet = lazy(() => import("./project_history"));
const ImportedThread = lazy(() => import("./project_history").then(m => ({ default: m.ImportedThread })));
const RoomInvite = lazy(() => import("./room_invite"));
// Each agent's own mark: it loads with the pages, after the first paint.
let Logo: typeof import("./connectors_logos").ProviderLogo | undefined;
export const loadLogo = () => import("./connectors_logos").then((m) => (Logo = m.ProviderLogo));
export const Glyph = ({ id }: { id?: string }) => (Logo && id ? <Logo id={id.split("@")[0]} className="glyph" /> : null);
import {
  duration,
  Follow,
  FileRefresh,
  ProjectFiles,
  type ProjectFileList,
  Host,
  OfflineBanner,
  notice,
  withdraw,
  Toasts,
  loadToasts,
} from "./message_base";
// The open thread's transcript and the questions over its composer draw what the bridge sends after the first paint.
// Their module loads as the window opens (App's first effect), before that data; until it is in, the transcript's place
// holds its empty column, as a thread with nothing in it yet does. Once in, both draw in the same pass as the rest of
// the window (no Suspense), so a question and the column it shortens change together and the column keeps to its end.
let view: typeof import("./thread") | undefined;
const loadThread = () => import("./thread").then((m) => (view = m));
function Transcript({ liveId, ...props }: Omit<React.ComponentProps<typeof import("./thread").Transcript>, "live"> & { liveId: string }) {
  const stream = useLive(liveId, value => value);
  const steps = stream?.finished ? undefined : stream?.steps;
  const messages = useMemo(() => steps ? [...props.messages, ...steps] : props.messages, [props.messages, steps]);
  return view ? <view.Transcript {...props} messages={messages} live={stream?.text || ""} breaks={stream?.breaks} phases={stream?.phases} finished={stream?.finished} /> : <div className="scroll transcript"><div className="measure" /></div>;
}
const Approval = (props: React.ComponentProps<typeof import("./thread").Approval>) =>
  view ? <view.Approval {...props} /> : null;
// The resizable panes are not needed for the first paint: it lays the same panes out with plain CSS widths, and the
// panes library takes them over the moment it loads. What each pane holds is portalled into a host node that never
// changes, so the takeover moves its DOM without remounting anything in it.
let panes: Pick<typeof import("react-resizable-panels"), "Group" | "Panel" | "Separator"> | undefined;
const loadPanes = () =>
  import("react-resizable-panels").then(({ Group, Panel, Separator }) => (panes = { Group, Panel, Separator }));
// During the static render there is no portal target. Slot draws its contents in place.
const host = () => typeof document === "undefined" ? [] as React.ReactNode[] :
  Object.assign(document.createElement("div"), { className: "slot" });
type PaneHost = ReturnType<typeof host>;
function portal(content: React.ReactNode, target: PaneHost) {
  if (!Array.isArray(target)) return createPortal(content, target);
  target.push(content);
  return null;
}
function Slot({ host }: { host: PaneHost }) {
  if (Array.isArray(host)) return <div className="slot">{host}</div>;
  const ref = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => ref.current!.append(host), [host]);
  return <div ref={ref} className="slot" />;
}
// Tools, the Overview and a turn's changed files are not drawn at launch: they load after the first paint.
const loadBench = () => import("./workbench");
const Workbench = lazy(() => loadBench().then((m) => ({ default: m.Workbench })));
const Overview = lazy(() => loadBench().then((m) => ({ default: m.LiveOverview })));
const SideThreads = lazy(() => loadBench().then((m) => ({ default: m.SideThreads })));
// The project's one-click actions load with the first coding thread, not at launch.
const ActionsButton = lazy(() => import("./actions").then((m) => ({ default: m.ActionsButton })));
// The in-app update and secondary popups ride the same after-first-paint load (workbench.tsx re-exports them).
const WatchThreads = lazy(() => loadBench().then(m => ({ default: m.WatchThreads })));
const UpdateHost = lazy(() => loadBench().then((m) => ({ default: m.UpdateHost })));
const Popups = lazy(() => loadBench().then((m) => ({ default: m.Popups })));
import { windowsOf } from "./quota_windows";
const Session = lazy(() => import("./session"));
// The model picker draws only once it is opened: it loads after the first paint, and with it the Run on menu's rows.
let pickerChunk: typeof import("./picker") | undefined;
const loadPicker = () => import("./picker").then((m) => (pickerChunk = m));
const Picker = lazy(() => loadPicker().then((m) => ({ default: m.ModelPicker })));
const ModeSlots = lazy(() => loadPicker().then((m) => ({ default: m.ModeSlots })));
const ModelPicker = (props: React.ComponentProps<typeof import("./picker").ModelPicker>) => (
  <Suspense fallback={null}>
    <Picker {...props} />
  </Suspense>
);
// The Run on menu opens only once the chunk is in, so its rows draw with it, in one frame.
const ComputerRow = (props: React.ComponentProps<typeof import("./picker").ComputerRow>) =>
  pickerChunk && <pickerChunk.ComputerRow {...props} />;
// The computer this window shows: its name in a window onto another one (desktop/computers.cjs).
const thisName = window.nova.computer || "This computer";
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
import type { Launch } from "./boot";

const empty: Home = {
  projects: [],
  workbench: { threads: [] },
  pilots: [],
  spaces: [],
  channels: [],
  pending: [],
};
const PullRequestIcon = toolIcons["Pull request"];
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
export type { RowState };
export { ago, rowState };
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
// other composer uses it for its next send only.
export const pickScope = (thread?: string, newThread?: boolean) =>
  thread ? "thread" : newThread ? "default" : "draft";
// A side thread's links and file chips open the parent's Files only when the engine says it works in the parent's own
// folder here: a child with a worktree of its own, on another computer (named or not) or in another folder has files
// the parent's list does not name.
export const sideFiles = (child: Pick<Subagent, "parent_folder">, files: ProjectFileList | null, own: ProjectFileList | null = null) =>
  child.parent_folder ? files : own;
// A listing helps match short names, but the thread can read an explicit path while it loads or on another computer.
export function threadFiles(list: string[] | undefined, root: string | undefined, scoped: boolean, show: (p: Panel) => void): ProjectFileList | null {
  if (!list && !scoped) return null;
  // A link to a line always opens source. A link to the whole HTML page opens the sandboxed browser.
  const open = (p: Panel & { name: string }) => show(!p.line && /\.html?$/i.test(p.name) ? { ...p, page: true } : p);
  return {
    list: list ?? [], root,
    open: (name: string, line?: number) => open({ tool: "Files", name, line }),
  };
}
// What an open thread's composer shows: the person's pick there, else the seat the thread runs on (`detail.seat`), on
// the app's default model for that agent when the seat names none. Never the app's pick for New thread.
export const threadPick = (seat?: Data, kept?: Data, fallback?: Data | null) =>
  kept || (!seat?.agent || (!seat.model && fallback?.provider === seat.agent)
    ? fallback
    : { provider: seat.agent, model: seat.model, effort: seat.effort });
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
// Whose plan the gauges under an open thread show: the thread's own agent (`detail.limits`), else the chip's.
export const planOf = (bars?: Data[], chip?: string) => bars?.[0]?.provider || chip;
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
export { olderModels };
type Mark = { pattern: string; tone: string };
const projectName = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) || path;
type MarkThread = Pick<Thread, "workspace" | "folder" | "repo" | "copy" | "machine_key" | "thread_uid"> & { id?: string };
export function sidebarKey(t: MarkThread) {
  if (t.repo?.startsWith("git:")) return t.repo;
  // A path hash can be identical on unrelated computers. An unconfirmed copy has no reliable folder here.
  if (t.copy || t.machine_key) {
    return t.machine_key && t.repo ? "host:" + t.machine_key + ":" + t.repo : "thread:" + (t.thread_uid || t.id);
  }
  return t.repo || "folder:" + (t.folder || t.workspace);
}

type Checkouts = DesktopRpc["project_checkouts"][1];
const projectList = (key: string) => ({ key, command: "projects_list", args: {} });

// Each computer answers independently. A slow peer must not hold up the rest of the menu.
function ProjectComputer({ host, origin, selected, choose, live }: {
  host: Data; origin: string; selected?: string; choose: (path: string) => void; live?: boolean;
}) {
  const { data, error } = useQuery<Checkouts>(host.online ? "env_call" : "", projectList(host.key));
  const matches = data?.projects?.filter(p => p.remote === origin && p.path.trim());
  const icon = machineIcon(host.form);
  if (error || !host.online || !matches?.length) return (
    <ComputerRow machine={host} live={live} icon={icon} label={host.name} disabled hint={!host.online ? undefined
      : error ? "Unavailable" : !data ? "Checking…" : "Open this repo there first"} />
  );
  return matches.map(p => <ComputerRow key={p.path} machine={host} live={live} icon={icon} label={host.name}
    hint={matches.length > 1 ? p.path : undefined} title={p.path}
    current={selected === p.path} onClick={() => choose(p.path)} />);
}

// A repository (`host/owner/repo`, the owner possibly `group/subgroup`) by its name. Its owner shows only when
// another project shares that name, never the host or a raw remote URL.
function repoLabel(remote: string, clash: boolean) {
  const owner = remote.split("/").slice(1, -1).join("/");
  return clash && owner ? owner + "/" + projectName(remote) : projectName(remote);
}

type Styles = NonNullable<Prefs["projectStyles"]>;
const byName = (name: string) => "name:" + projectName(name).toLowerCase();
const portable = (key: string) => key.startsWith("git:") || key.startsWith("name:");

// A name can bridge a folder and one repository, never two known forks or two folders on one host.
function projectIndex(threads: MarkThread[], styles: Styles) {
  const groups = new Map<string, { repos: Set<string>; folders: Map<string, string>; label: string; clash: boolean }>();
  for (const t of threads) {
    if (!t.repo) continue;
    const git = t.repo.startsWith("git:");
    const label = projectName(git ? t.repo : t.workspace);
    const name = byName(label);
    const g = groups.get(name) || { repos: new Set<string>(), folders: new Map<string, string>(), label, clash: false };
    groups.set(name, g);
    if (git) g.repos.add(t.repo);
    const host = t.machine_key || (t.copy ? t.thread_uid : "") || "";
    if (g.folders.has(host) && g.folders.get(host) !== t.repo) g.clash = true;
    g.folders.set(host, t.repo);
    if (label < g.label) g.label = label;
  }
  return (t: MarkThread) => {
    const exact = sidebarKey(t);
    const git = exact.startsWith("git:");
    const label = projectName(git ? exact : t.workspace);
    const name = byName(label);
    const g = groups.get(name);
    const unique = t.repo && g && g.repos.size <= 1 && !g.clash;
    const key = unique ? g.repos.values().next().value || name : exact;
    const base = unique ? (key === name ? g.label : projectName(key))
      : git ? repoLabel(exact.slice(4), !!g) : label;
    // A folder may have been customized before the first Git checkout joined.
    const alias = unique ? name : key;
    const mark = styles.marks?.[key] || styles.marks?.[alias] || styles.legacy?.[key] || styles.legacy?.[alias];
    return { key, label: styles.names?.[key] || styles.names?.[alias] || base, mark };
  };
}

export function groupLabels(threads: MarkThread[], styles: Styles = {}) {
  const identify = projectIndex(threads, styles);
  return (t: MarkThread) => identify(t).label;
}

export type ProjectChoice = {
  mark?: Mark; styleKey: string; id: string; label: string; hint?: string; path?: string; paths: string[]; origin?: string;
  hosts: { key: string; path: string }[];
};
// One choice per repository across this computer and the linked ones. This computer's checkouts of one repository are
// one choice that starts in the one used most recently (`used`); the computer step offers the others. A repository found
// only elsewhere lists the computers that have it, in order. Folders without a remote stay one choice each.
export function projectChoices(
  local: { name: string; path: string; remote?: string | null; used?: number }[],
  linked: { key: string; name: string; projects?: Checkouts["projects"] }[],
  styles: Styles = {},
): ProjectChoice[] {
  const identity = (p: typeof local[number], machine_key?: string) => ({
    workspace: p.name, repo: p.remote ? "git:" + p.remote : "folder:" + p.path, machine_key,
  });
  const identify = projectIndex([
    ...local.map(p => identity(p)),
    ...linked.flatMap(h => (h.projects || []).map(p => identity(p, h.key))),
  ], styles);
  type Row = ReturnType<typeof identify> & { here: { path: string; used: number }[]; remote?: string; hosts: ProjectChoice["hosts"]; on: string[] };
  const rows: Row[] = [];
  for (const p of local) {
    const remote = p.remote || undefined, here = { path: p.path, used: p.used || 0 };
    const row = remote && rows.find(r => r.remote === remote);
    if (row) row.here.push(here);
    else rows.push({ ...identify(identity(p)), here: [here], remote, hosts: [], on: [] });
  }
  for (const host of linked) for (const p of host.projects || []) {
    if (!p.remote || !p.path.trim()) continue;
    const project = identify(identity(p, host.key));
    let row = rows.find(r => r.key === project.key);
    if (row?.here.length) continue;
    if (!row) rows.push(row = { ...project, here: [], remote: p.remote, hosts: [], on: [] });
    if (!row.hosts.some(h => h.key === host.key)) {
      row.hosts.push({ key: host.key, path: p.path });
      row.on.push(host.name);
    }
  }
  return rows.map(r => {
    const same = rows.filter(q => q !== r && byName(q.label) === byName(r.label));
    const paths = [...r.here].sort((a, b) => b.used - a.used).map(h => h.path);
    return {
      id: r.remote ? "git:" + r.remote : paths[0],
      styleKey: r.key,
      label: r.label,
      mark: r.mark,
      hint: !paths.length ? r.on.join(", ") : !r.remote && same.some(q => !q.remote) ? paths[0] : undefined,
      path: paths[0],
      paths,
      origin: r.remote,
      hosts: r.hosts,
    };
  });
}

export function projectMarks(threads: MarkThread[], projects: { path: string }[], marks: Record<string, Mark>, styles: Styles = {}) {
  const identify = projectIndex(threads, styles);
  const local = new Map<string, MarkThread>();
  const migrated: Record<string, Mark> = {};
  const names = new Map<string, string | null>();
  function remember(name: string, key: string) {
    names.set(name, names.has(name) && names.get(name) !== key ? null : key);
  }
  for (const t of threads) {
    if (!t.copy && !t.machine_key && t.folder) local.set(t.folder, t);
    remember(byName(t.workspace), identify(t).key);
  }
  for (const { path } of projects) {
    if (!local.has(path)) remember(byName(path), "folder:" + path);
  }
  for (const t of threads) {
    const { key, mark: shared } = identify(t);
    const name = projectName(t.workspace);
    const mark = marks[sidebarKey(t)] || (names.get(byName(name)) === key && Object.hasOwn(marks, name) && marks[name]);
    if (portable(key) && !shared && mark &&
        patterns.includes(mark.pattern) && tones.includes(mark.tone)) migrated[key] = mark;
  }
  function resolve(project: MarkThread | string) {
    const t = typeof project === "string" ? local.get(project) || { workspace: project } : project;
    const { key, mark: shared } = identify(t);
    const name = projectName(t.workspace);
    const legacy = names.get(byName(name)) === key && Object.hasOwn(marks, name) && marks[name];
    return { key, mark: shared || migrated[key] || marks[key] || legacy || autoMark(key) };
  }
  return Object.assign(resolve, { migrated });
}
// Repository identity groups rows. Only this thread's own local folder can resolve links.
export function rootOf(thread: Thread | undefined) {
  return thread?.copy ? undefined : thread?.folder || undefined;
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
// Overview docks beside the chat where the full 744px column stays centred on the pane with its 28px gutters and the
// 264px Overview on each side (theme.css .chat[data-beside]); the column never narrows or moves off centre.
export const overviewFits = (width: number) => width >= 744 + 2 * (28 + 264);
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
export { sideSend } from "./api";
const SideControls = lazy(() => loadBench().then(m => ({ default: m.SideControls })));
const Swarm = lazy(() => import("./swarm"));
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
function stored(value: string | null) {
  try {
    return JSON.parse(value || "{}") ?? {};
  } catch {
    return {};
  }
}
export function App({ launch, meters: { Quota, Footer, UsageList } }: { launch?: Launch; meters: typeof import("./quota") }) {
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
  const [details, showDetails] = useState(true);
  const [shelvesClosed, collapse] = useState<string[]>(["Settled"]);
  // The sidebar keeps the dragged width. Pull it under 58px to fold it away.
  const [hosts] = useState(() => ({ side: host(), main: host(), center: host() }));
  const [, arrive] = useState(false);
  useEffect(() => { void loadLogo().then(() => arrive(true), () => {}); }, []);
  const P = panes;
  const sidePanel = useRef<PanelImperativeHandle>(null);
  const split = useRef<HTMLDivElement>(null);
  const sideWidth = useRef(launch?.width ?? 304);
  // The spring runs only for a drag's release, a key or the toggle: never while the edge follows the pointer, and
  // never while the window itself resizes. A release switches it on before the sidebar folds.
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
    stored(localStorage.getItem("visits") || localStorage.getItem("seenDone")),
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
    stored(localStorage.getItem("projectMarks")),
  );
  function setMark(key: string, mark: Mark) {
    if (portable(key)) {
      setPrefs(last => ({ ...last, projectStyles: { ...last.projectStyles, marks: { ...last.projectStyles?.marks, [key]: mark } } }));
      saveStyles({ marks: { [key]: mark } });
    }
    const next = { ...marks, [key]: mark };
    setMarks(next);
    localStorage.setItem("projectMarks", JSON.stringify(next));
  }
  const [marking, setMarking] = useState<string>();
  // The model picker opens on effort; the model name opens the full list, and the permission glyph the modes.
  const [moding, showModes] = useState(false);
  const modeTrigger = useRef<HTMLButtonElement>(null);
  // Overview docks beside the chat where the centred column, its gutters and Overview fit (overviewFits): the column and
  // the composer keep the pane's centre and never narrow. Elsewhere Overview is a drawer over a veiled chat.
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
  const [page, setPage] = useState("New thread"),
    [thread, setThread] = useState<string>();
  // Back and Forward over the screens and threads this window has shown.
  const [trail, setTrail] = useState<places.History>(() => places.start({ page: "New thread" }));
  useEffect(() => setTrail((t) => places.visit(t, { page, thread })), [page, thread]);
  const [panel, open] = useState<Panel>(),
    [popup, menu] = useState(""),
    [text, setText] = useState(() => launch?.box.value || ""),
    [query, search] = useState("");
  // Settings opens on Appearance, or on the tab asked for (Edit profile asks for General).
  const [settingsAt, settingsTab] = useState("Appearance");
  function openSettings(tab = "Appearance") {
    settingsTab(tab);
    menu("Settings");
  }
  // Enter confirms one revision, including any clipboard reads already started.
  const draftVersion = useRef(0);
  const attachmentVersion = useRef(0);
  const archiveVersion = useRef(0);
  const queued = useRef<AbortSignal | undefined>(undefined);
  function editDraft() {
    draftVersion.current++;
    queued.current = undefined;
    sayInComposer("");
  }
  function type(next: React.SetStateAction<string>) {
    editDraft();
    setText(next);
  }
  const [configured, configure] = useState(false);
  const [prefs, setPrefs] = useState<Prefs>(() => ({
    ...initial,
    ...stored(localStorage.getItem("appearance")),
    // Only this machine's settings can enable a provider.
    added: undefined,
  }));
  const profileRevision = useRef(0);
  function saveStyles(projectStyles: Styles) {
    void call("settings.save", { patch: { projectStyles } }).catch(e => notice.background("fail", reason(e)));
  }
  useEffect(() => {
    localStorage.setItem("appearance", JSON.stringify(prefs));
  }, [prefs]);
  function save(patch: Partial<Prefs>) {
    if (patch.profile) profileRevision.current++;
    setPrefs((last) => ({ ...last, ...patch }));
    void call("settings.save", { patch });
  }
  useEffect(() => {
    let current = true;
    const revision = profileRevision.current;
    call<Partial<Prefs>>("settings").then(
      (p) => {
        if (current) {
          const fresh = revision === profileRevision.current;
          setPrefs((last) => ({ ...last, ...p, profile: fresh ? p.profile : last.profile, projectStyles: fresh ? p.projectStyles : last.projectStyles }));
          configure(true);
        }
      },
      () => {
        queued.current = undefined;
        if (current) configure(true);
      },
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
  const [setupAt, anchorSetup] = useState<Point>();
  const [checkout, pickCheckout] = useState<{ path: string; remote?: string }>();
  const project = checkout?.path;
  function repo(path?: string, remote?: string) {
    pickCheckout(path ? { path, remote } : undefined);
  }
  const
    [machine, computer] = useState("local"),
    [worktree, branch] = useState(false);
  const [localPick, choose] = useState<Data>(),
    [remotePick, chooseRemote] = useState<{ machine: string; pick: Data }>(),
    [rev, bump] = useState(0),
    [fileRefresh, refreshFiles] = useState(0),
    [error, report] = useState("");
  // Why a window onto another computer has nothing to show: its link is away or refused.
  const [lost, lose] = useState("");
  // What the composer could not do with the draft: a line under it, in place, until the next edit.
  const [draftError, sayInComposer] = useState("");
  // A linked send can return before the owner refuses it, even after a switch to another thread.
  const [refusals, setRefusals] = useState<Record<string, string>>({});
  const composerError = draftError || (thread && refusals[thread]);
  // The transcript's module loads as the window opens. One that cannot load says so, not an empty thread forever.
  const [, viewIn] = useState(!!view);
  useEffect(() => {
    if (!view) void loadThread().then(() => viewIn(true), () => report("Conversations did not load. Restart Nova."));
  }, []);
  const [sendingVisit, working] = useState<number>(),
    [stopping, setStopping] = useState<string>();
  const busy = sendingVisit !== undefined;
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
  const refreshThread = (id?: string) => queries.refresh(["home", "detail", "activity"], id);
  // Secondary pages still pass a revision to their own queries after a local edit.
  const refresh = useCallback(() => {
    bump((n) => n + 1);
    queries.refresh(["home", "detail", "activity", "usage", "machines", "remote_jobs"], thread);
  }, [thread]);
  const input = useRef<HTMLTextAreaElement | null>(null);
  const slot = useRef<HTMLDivElement>(null);
  const [pendingPastes, countPastes] = useState(launch?.pastes.length ? 1 : 0);
  const archived = useQuery<Pick<Thread, "id" | "title">[]>(
    popup === "Archive" ? "archived_threads" : "",
  );
  const snapshots = useQuery<Home>("home");
  const home = snapshots.data || empty;
  const markOf = useMemo(() => projectMarks(home.workbench.threads, home.projects, marks, prefs.projectStyles),
    [home.workbench.threads, home.projects, marks, prefs.projectStyles]);
  const migrating = useRef(new Set<string>());
  useEffect(() => {
    if (!prefs.projectStyles) return;
    const legacy = Object.fromEntries(Object.entries(markOf.migrated).filter(([key]) => !migrating.current.has(key)));
    if (!Object.keys(legacy).length) return;
    for (const key of Object.keys(legacy)) migrating.current.add(key);
    saveStyles({ legacy });
  }, [markOf, prefs.projectStyles]);
  const [historyFailure, setHistoryFailure] = useState("");
  const [historySheet, showHistory] = useState<"scan" | "quiet" | "first" | "setup" | "visible" | "background">();
  const popupOpen = useRef(false);
  popupOpen.current = !!popup;
  useEffect(() => {
    if (!snapshots.data || home.projects.length || home.workbench.threads.length || text || popup || thread || page !== "New thread") return;
    let active = true;
    const version = draftVersion.current, visit = place.current.visit;
    void rpc("first_run").then(({ done }) => {
      if (!active || done) return;
      showHistory(h => h || "scan");
      // A visit changes even when the person navigates away and back before discovery finishes.
      offerHistory.current = () => {
        const quiet = popupOpen.current || version !== draftVersion.current || visit !== place.current.visit;
        showHistory(h => h === "scan" ? quiet ? "quiet" : "first" : h);
      };
    }, () => {});
    return () => { active = false; };
  }, [!!snapshots.data]);
  const offerHistory = useRef(() => {});
  // The import whose Undo the notice holds: undoing another one from Settings leaves it be.
  const importNoticed = useRef("");
  function undoImport(batch: string) {
    void rpc("history.undo", { batch }).then(({ threads }) => {
      if (threads.includes(opened.current || "")) now.current.go("New thread");
      for (const id of threads) queries.forget(id);
      queries.refresh(["history.batches", "home", "activity", "archived_threads"]);
      if (importNoticed.current === batch) withdraw("import-undo");
    }, e => report(reason(e)));
  }
  const [spaceId, selectSpace] = useState<string>();
  const space = home.spaces.find((s) => s.id === spaceId) || home.spaces[0];
  const [multi, multiplayer] = useState(false);
  const shared = thread && home.workbench.sessions?.[thread];
  const channels = useMemo(() => new Map(home.channels.map((c) => [c.id, c])), [home.channels]);
  const { rows, groupLabel, byShelf } = useMemo(() => {
    const rows = home.workbench.threads.filter((t) => !channels.has("n" + t.id));
    const byShelf: Thread[][] = [[], [], []];
    for (const t of rows) byShelf[t.pinned ? 0 : t.settled ? 2 : 1].push(t);
    return { rows, groupLabel: groupLabels(rows, prefs.projectStyles), byShelf };
  }, [home.workbench.threads, channels, prefs.projectStyles]);
  const displayName = (t: MarkThread) => projectName(groupLabel(t));
  const models = useQuery<DesktopRpc["models"][1]>("models");
  const catalog = models.data?.providers || [];
  const providers = useMemo(() => configured ? localProviders(models.data, prefs) : [], [configured, models.data, prefs]);
  const needsProvider = configured && catalog.length > 0 && !providers.length;
  const accounts: Data[] = models.data?.accounts || [];
  const workspace = JSON.stringify([space?.id, project || home.projects[0]?.path]);
  useEffect(() => queries.forget(), [workspace]);
  const identity = { workspace, session: shared || undefined };
  const detail = useQuery(thread ? "detail" : "", { thread }, 0, identity);
  const streaming = useLive(thread, stream => !stream?.finished && !!(stream?.text || stream?.steps?.length));
  const seat: Data | undefined = detail.data?.detail.seat;
  const [kept, pin] = useState<{ thread?: string; pick: Data }>();
  const newThread = page === "New thread";
  const lands = pickScope(thread, newThread);
  const fleet = useQuery<DesktopRpc["machines"][1]>("machines");
  const localForm = fleet.data?.machines?.find(m => m.this)?.form;
  const jobs = useQuery<DesktopRpc["remote_jobs"][1]>("remote_jobs");
  const link = useConnect();
  // The profile menu offers GitHub's sign-in only where the account server set it up.
  const signIns = useQuery<ConnectAuth>(popup === "Profile" && !link.status?.signed_in ? "connect.auth" : "");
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
  // A thread's computer reads offline only once a fleet has been read: before that nothing is known either way.
  const fleetRead = link.rows.length > 0 || !!fleet.data;
  // The Run on menu: this computer's own row, and at most three Rings moving, the first computers with a run working.
  const thisComputer: Data = machines.find((m) => m.this) || { this: true };
  const moving = machines.filter((m) => (m.this || m.online) && m.running?.[0]?.status === "Working")
    .slice(0, 3).map((m) => m.key);
  const current = home.workbench.threads.find((t) => t.id === thread);
  const [watchRetry, retryWatch] = useState(0);
  const hostState = detail.data?.host;
  const copied = !!current?.copy && !shared;
  const targets = link.status?.bound ? destinations(link.rows) : [];
  const owner = copied ? targets.find(m => m.key === current.machine_key) : undefined;
  const ownerFolder = useOwnerFolder(copied ? thread : undefined, owner,
    !!hostState?.online && hostState.thread === thread && !detail.error);
  const threadHost = useMemo(() => copied && thread
    ? { thread, online: !!hostState?.online && hostState.thread === thread, folder: ownerFolder, owner: owner?.key }
    : hostState, [copied, thread, hostState, ownerFolder, owner?.key]);
  const remoteKey = thread ? current?.machine_key : machine === "local" ? undefined : machine;
  const remote = copied || !!remoteKey || !!(thread && current?.machine_transport && current.machine_transport !== "local");
  const chosen = copied && remoteKey && thread
    ? copyOwner(machines, remoteKey, thread, !detail.error && link.status?.bound ? hostState : undefined)
    : remoteKey ? machines.find(m => !m.this && m.key === remoteKey && (!m.connection || m.state === "Active")) : undefined;
  const remoteStart = newThread && remote;
  // A repository chosen from another computer's projects, with no checkout here.
  const [elsewhere, away] = useState<string>();
  const checkouts = useQuery<Checkouts>(newThread && home.projects.length ? "project_checkouts" : "", {}, rev,
    { workspace: JSON.stringify(home.projects.map(p => p.path)) });
  const checkoutByPath = useMemo(() => new Map(checkouts.data?.projects?.map(p => [p.path, p])), [checkouts.data]);
  // Each linked computer's projects, read once per visit and again when a picker opens.
  const linkedHosts = machines.filter(m => !m.this && m.online && (!m.connection || m.state === "Active"));
  const linked = useEach<Checkouts>(newThread ? "env_call" : "", linkedHosts.map(m => projectList(m.key)));
  // A checkout here is used when a thread of this computer last ran in it.
  const used = useMemo(() => {
    const at = new Map<string, number>();
    for (const t of home.workbench.threads)
      if (!t.copy && !t.machine_key && t.folder) at.set(t.folder, Math.max(at.get(t.folder) || 0, t.last_at_ms || 0));
    return at;
  }, [home.workbench.threads]);
  const projectOptions = useMemo(() => projectChoices(
    home.projects.map(p => ({ ...p, remote: checkoutByPath.get(p.path)?.remote, used: used.get(p.path) })),
    linkedHosts.map((m, i) => ({ key: m.key, name: m.name, projects: linked.answers[i]?.data?.projects })),
    prefs.projectStyles,
  ), [home.projects, prefs.projectStyles, checkoutByPath, used, linked.answers, JSON.stringify(linkedHosts.map(m => [m.key, m.name]))]);
  // Before any pick, the first repository here, in its most recent checkout.
  const localPath = elsewhere ? undefined : project || projectOptions.find(p => p.path)?.path || home.projects[0]?.path;
  const localCheckout = localPath ? checkoutByPath.get(localPath) : undefined;
  const origin = elsewhere || checkout?.remote || localCheckout?.remote;
  const needsCheckout = newThread && !elsewhere && home.projects.length > 0;
  const replaced = newThread && !elsewhere && checkout?.remote && checkouts.data && checkout.remote !== localCheckout?.remote;
  // Once a draft has a destination, refreshing the list must not redirect it to another clone or fork.
  useEffect(() => {
    if (newThread && !elsewhere && text && localPath && !checkout?.remote && localCheckout?.remote) {
      repo(localPath, localCheckout.remote);
    }
  }, [newThread, elsewhere, text, localPath, checkout?.remote, localCheckout?.remote]);
  const selectedProject = projectOptions.find(p => localPath ? p.paths.includes(localPath) : origin && p.origin === origin);
  const projectTitle = origin ? projectName(selectedProject?.label || origin) : "";
  function choiceMark(p: ProjectChoice) {
    const key = p.styleKey;
    return p.mark || marks[key] || (!portable(key) && p.path ? markOf(p.path).mark : autoMark(key));
  }
  // This computer's checkouts of the chosen repository, offered in the computer step when there are several.
  const localCheckouts = (localPath && projectOptions.find(p => p.paths.includes(localPath))?.paths) || [];
  const [destination, locate] = useState<{ key: string; origin: string; path: string }>();
  function changeDestination(key: string, selected?: typeof destination) {
    // Enter applies to the project and computer the person saw at that moment.
    editDraft();
    locate(selected);
    computer(key);
    menu("");
  }
  function chooseProject(p: ProjectChoice) {
    const host = p.hosts[0];
    if (p.path || !p.origin || !host) {
      changeDestination("local");
      away(undefined);
      if (p.path) repo(p.path, p.origin);
      return;
    }
    // Only another computer has it: start there, in its checkout.
    branch(false);
    away(p.origin);
    changeDestination(host.key, { key: host.key, origin: p.origin, path: host.path });
  }
  const MachineIcon = machineIcon(machine === "local" ? localForm || "monitor" : chosen?.form);
  // Host paths are opaque here. Only the send RPC gets one, never local project tools.
  const devices = useQuery<DesktopRpc["devices_list"][1]>(newThread && !origin && (remote || popup === "Machine") ? "devices_list" : "");
  function workFolder(key: string): string | undefined {
    const folder = devices.data?.devices.find(d => !d.this && d.key === key && d.pair_number == null && d.online)?.folder;
    return folder?.trim() ? folder : undefined;
  }
  const hostFolder = !remoteStart || !chosen ? undefined : destination
    ? destination.key === chosen.key && destination.origin === origin ? destination.path : undefined
    : origin ? undefined : workFolder(chosen.key);
  const placement = useRef("");
  placement.current = JSON.stringify([machine, localPath, origin, hostFolder, chosen?.online]);
  const pick = remote ? remotePick?.machine === machine ? remotePick.pick : undefined : localPick;
  // The owner can offer a model this installation has never seen. A failed read still
  // permits an ordinary reply, which resolves on the owner without a model override.
  const ownerModels = useQuery<DesktopRpc["owner_models"][1]>(
    remote && chosen?.online ? copied ? "owner_models" : "machine_models" : "",
    { thread, machine_key: remoteKey },
    Number(popup === "Models"), identity,
  );
  const hostModels = remote && chosen?.online && !ownerModels.error ? ownerModels.data : undefined;
  const threadChoice = kept?.thread === thread ? kept?.pick : undefined;
  const defaults = copied ? threadPick(hostModels?.current ?? undefined, threadChoice) :
    remote ? thread ? threadPick(hostModels?.current ?? seat, threadChoice) : pick :
    (lands === "thread" ? threadPick(seat, threadChoice, models.data?.defaults.default) : pick) ||
    models.data?.defaults.default;
  // Where the person is, for a Continue that awaits: a monotonic visit stops A -> B -> A from acting on a stale answer.
  const place = useRef({ key: "", visit: 0 });
  const here = page + "/" + thread;
  if (place.current.key !== here) place.current = { key: here, visit: place.current.visit + 1 };
  // Only the computer running the turn knows which models its CLIs currently offer.
  const choices = useMemo(() => {
    if (remote) return (hostModels?.providers || []).filter(p => p.models.length).map(p => ({ ...p, plan: "" }));
    return visibleProviders(providers, prefs.hidden, seat?.agent, seat?.model).filter(p => p.models.length);
  }, [remote, hostModels, providers, prefs.hidden, seat?.agent, seat?.model]);
  const preferred = choices.find((p) => p.id === defaults?.provider);
  // A follow-up may not silently send an existing conversation to a different provider.
  const provider = preferred || choices.find((p) => p.id === "claude") || choices[0];
  const preferredModel = preferred?.models.find((m) => m.id === defaults?.model);
  const needsPick = choices.length > 0 && (copied ? !preferredModel : !!seat?.agent && !preferred);
  const model = needsPick ? undefined : preferredModel || provider?.models[0];
  const allHidden = configured && !!models.data && !choices.length;
  const modelName = needsPick ? "Select model" : allHidden ? remote ? "No models" : "Manage providers" : (model?.label || model?.name || "Model").replace(/ \(default\)$/i, "");
  const effort = preferredModel?.efforts.includes(defaults?.effort)
    ? defaults?.effort
    : model?.recommended || model?.efforts[0] || "";
  const sub = (id?: string) => remote ? undefined : accounts
      .find((a) => a.provider === id)
      ?.accounts.find((a: Data) => a.is_default);
  const active = sub(provider?.id);
  const usage = useQuery("usage");
  const [handoff, offer] = useState<{ thread: string; at: Point }>();
  const [sending, transfer] = useState(false);
  const [dismissed, dismiss] = useState<string[]>([]);
  const signIn = () => {
    const auth = signIns.error ? undefined : signIns.data?.auth;
    link.ask(auth === undefined ? "open" : menuSignIn(auth) === "github" ? "github" : undefined);
    go("Machines");
  };
  const pending = link.status?.bound && link.status.pending.find((m) =>
    !m.this && m.state === "Pending" && !dismissed.includes(m.key));
  function continueOn(id: string, at: Point) {
    offer({ thread: id, at });
    menu("Continue on");
  }
  // A guest of a shared coding thread has no folder here: its workbench reads the host's through the session.
  const guest = shared === "member";
  const activeProject = newThread ? localPath : project || home.projects[0]?.path;
  const scope = remoteStart ? {} : { thread, project: guest || copied ? undefined : activeProject, session: guest || undefined };
  const head = useQuery<string | null>(
    !guest && (scope.project || thread) ? "branch" : "",
    scope,
    0, identity,
  );
  const children: Subagent[] = detail.data?.detail.subagents || [];
  // An empty selection shows the tree. Keep the thread mounted beneath it, including its scroll and editor.
  const [swarm, selectWorker] = useState<string>();
  const inspecting = swarm !== undefined && !!current && !!children.length;
  const openSwarm = () => {
    open(undefined);
    slide("");
    selectWorker("");
  };
  useLayoutEffect(() => selectWorker(undefined), [thread, page]);
  const side = inspecting ? swarm : panel?.tool === "Side thread" ? panel.name : undefined;
  const child = children.find(a => a.id === side);
  const sideData = useQuery(child ? "detail" : "", { thread: child?.id }, 0, identity);
  const sideQuestions = home.pending.filter(
    (q) => child && String(q.item.thread_id) === child.id,
  );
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
    0, identity,
  );
  const [caret, setCaret] = useState(() => launch?.box.selectionStart);
  useLayoutEffect(() => {
    const box = launch?.box;
    if (!box) return;
    // Focus can predate React, so listen on the live textarea itself.
    const moved = () => setCaret(box.selectionStart);
    box.addEventListener("selectionchange", moved);
    return () => box.removeEventListener("selectionchange", moved);
  }, [launch]);
  const before = text.slice(0, caret ?? text.length);
  const after = text.slice(caret ?? text.length);
  const mention = before.match(/(?:^|\s)([@/])([^\s]*)$/);
  const slash = mention?.[1] === "/";
  // An open thread keeps its folder's files listed, so a file a message names opens in Files. The list is read again
  // when its key moves.
  const pilot = home.pilots.find((p) => p.id === detail.data?.pilot);
  const pilotFolder = useQuery(pilot ? "dm" : "", { id: pilot?.id || "" }).data?.project as string | undefined;
  const listing = fileListing({
    thread, workspace: copied ? "" : pilotFolder || current?.workspace, project: scope.project,
    picking: popup === "Search" || mention?.[1] === "@", changed: changes.data?.length ?? 0,
  });
  const listed = useRef({ key: "", n: 0 });
  if (listing && listed.current.key !== listing) listed.current = { key: listing, n: listed.current.n + 1 };
  const files = useQuery<string[]>(listing ? via("files", scope) : "", scope, listed.current.n);
  const fileList = useRef<string[]>(undefined);
  fileList.current = steadyList(fileList.current, files.data);
  const fileRoot = copied ? ownerFolder : pilotFolder || rootOf(current) || (!thread ? scope.project : undefined);
  const scoped = !!thread && !!(fileRoot || copied || guest || current?.workspace);
  const projectFiles = useMemo(
    () => threadFiles(fileList.current, fileRoot, scoped, open),
    [fileList.current, fileRoot, scoped],
  );
  const childHost = sideData.data?.host;
  const childList = useQuery<string[]>(child && !child.parent_folder && !guest && sideData.data && !childHost ? "files" : "", { thread: child?.id });
  const childRoot = child && rootOf(home.workbench.threads.find(t => t.id === child.id));
  const childFiles = child && !guest && sideData.data ? threadFiles(childList.data, childRoot, true,
    p => open({ ...p, thread: child.id, fileHost: childHost })) : null;
  const messages: Data[] = detail.data?.messages || [];
  const edits = useQuery<{ id: number; files: Change[] }[]>(
    current && messages.some((m) => m.kind === "step") ? "turnChanges" : "",
    { thread },
    0, identity,
  );
  const questions = home.pending.filter(
    (q) => String(q.item.thread_id) === thread,
  );
  opened.current = thread;
  const disconnected = copied && detail.data?.live_status === "off";
  const running = threadRunning(thread, {
    status: current?.status,
    streaming: streaming && !disconnected,
    asked: !!asking[thread || ""],
    detail: disconnected ? undefined : detail.data?.detail,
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
    queued.current = undefined;
    const id = thread!;
    setStopping(id);
    const turn = queries.turn(id);
    call("stop", { thread: id })
      .then(() => {
        if (queries.finish(id, turn)) settle(id);
      })
      .catch((e) => {
        setStopping(undefined);
        report(reason(e));
      });
  }
  const starter = newThread || !!thread;
  const pilotProvider = pilot && assignedProvider(providers, pilot.agent, prefs.hidden);
  const work = page === "Activity" || page === "Pilots" || !!channel || !!pilot;
  const coding = starter && !work;
  const speedModel = coding && !guest && !remote && (!thread || current?.machine_transport === "local")
    ? model : undefined;
  const sidebar = work || coding;
  const notices = <Toasts theme={theme === "dark" ? "dark" : "light"} />;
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
    coding && !copied && model ? "access" : "",
    { thread, model: model?.id || "", provider: provider?.id },
    0, identity,
  );
  const mode = copied ? undefined : currentMode(access.data, prefs.modes, thread, provider?.id);
  // Only a pick before the first send changes the provider default.
  async function setMode(id: string) {
    if (!thread && access.data) save({ modes: { ...prefs.modes, [access.data.provider]: id } });
    if (thread && model) {
      await call("mode", { thread, model: model.id, provider: provider.id, mode: id });
      queries.refresh(["access"], thread);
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
        notice.background("fail", (providers.find((p) => p.id === a.provider)?.name || a.provider) + " " +
          String(w.label).toLowerCase() + " limit reached" + (w.resets_at ? ", resets " + resets(w.resets_at) : ""));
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
    (thread && home.workbench.machine_by_thread?.[thread]) ||
    machines.find((m) => m.key === machine || (machine === "local" && m.this))
      ?.name ||
    thisName;
  const activity = useQuery(work ? "activity" : "");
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
  const selection = {
    added: [...(models.data?.configured || []), ...(prefs.added || [])],
    hidden: prefs.hidden,
    include: (id: string) => save({
      added: [...new Set([...(prefs.added || []), id])],
      hidden: prefs.hidden.filter(key => key !== removedProvider(id)),
    }),
  };
  const station = {
    selection,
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
    projectOf: (t: Data) => ({ ...markOf(t as Thread), name: groupLabel(t as Thread) }),
    provider: provider?.id,
    model: model?.id || "",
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
    if (is && was) void loadBench().then((b) => b.tell(was, is, open, queries.speakers, now.current.go));
  }, [snapshots.data]);

  const [drafts] = useState(new Map<string, string>());
  const session = queries.submissionSession;
  const [photos, setPhotos] = useState(new Map<string, File[]>());
  const draftKey = thread || "new";
  type Chip = ThreadMention & { id: string; title: string };
  const [chips, setChips] = useState(new Map<string, Chip[]>());
  // A Connect refresh can change the account without a window event.
  useEffect(() => queries.onSessionReset(() => {
    setRefusals({});
    setChips(new Map());
    setPhotos(new Map());
  }), []);
  const chipKey = current?.thread_uid || draftKey;
  const selected = chips.get(chipKey) || [];
  function updateThreads(change: (chips: Chip[]) => Chip[]) {
    setChips(prev => {
      const map = new Map(prev);
      const next = change(prev.get(chipKey) || []);
      if (next.length) map.set(chipKey, next);
      else map.delete(chipKey);
      return map;
    });
  }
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
    if (session.aborted || !files.length) return;
    if (invalidImages(files)) {
      queued.current = undefined;
      sayInComposer(imageWarning);
      return;
    }
    attachmentVersion.current++;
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
    selectWorker(undefined);
    queued.current = undefined;
    // A pick made in one thread never follows the person to another, or back.
    pin(undefined);
    look(home.workbench.threads.find((t) => t.id === id));
    setCaret(undefined);
    drafts.set(thread || "new", text);
    form("");
    setThread(id);
    setPage(page);
    type(drafts.get(id || "new") || "");
    menu("");
    search("");
    open(undefined);
    report("");
    if (page !== "Machines") link.ask(undefined);
    if (page === "Machines") {
      void link.refreshStatus();
      queries.refresh(["machines", "remote_jobs"]);
    }
    if (page === "Usage") queries.refresh(["usage"]);
  }
  useLayoutEffect(() => {
    document.documentElement.dataset.theme = theme;
  }, [theme]);
  useLayoutEffect(() => setMotion(!!prefs.lowPower), [prefs.lowPower]);
  useEffect(() => {
    let frame = 0;
    const schedule = (flush: () => void) => { frame = requestAnimationFrame(flush); };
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
    // Restoring the page closes dialogs. Consume pending links only once that navigation is over.
    const restored = Promise.resolve(window.nova.update?.("resume")).then((s) => {
      if (s?.thread) now.current.go("Thread", s.thread);
      else if (s?.page) now.current.go(s.page);
    }, () => {});
    void restored.then(() => {
      void takeLink();
      void takeConnect();
    });
    const swipe = places.swipeGate();
    const wheel = (e: WheelEvent) => {
      const by = swipe(performance.now(), e, e.target instanceof Element ? e.target : null);
      if (by) now.current.travel(by);
    };
    // On Mac the window sends native swipes without a target. Elsewhere it sends app commands.
    const nativeNav = (by: unknown) => {
      if (by !== -1 && by !== 1) return 0;
      if (!mac) return by;
      const hovered = document.querySelectorAll(":hover");
      return swipe(performance.now(), by, hovered[hovered.length - 1] ?? document.activeElement);
    };
    const introduced = () => {
      if (window.nova.computer) return;
      void rpc("phone.status").then(async ({ devices }) => {
        if (!devices?.some(d => d.by)) return;
        const { introductions } = await import("./phone");
        const shown = new Set<string>(JSON.parse(localStorage.getItem("known-introductions") || "[]"));
        const messages = introductions(devices, shown);
        if (!messages.length) return;
        localStorage.setItem("known-introductions", JSON.stringify([...shown].slice(-64)));
        notice.background("introduced", messages.join(" "));
      }).catch(() => {});
    };
    introduced();
    const unlisten = window.nova.listen(({ topic, payload }) => {
      if (topic === "phone://changed") introduced();
      if (topic === "settings://changed") {
        // Refresh only portable fields. A later edit or read supersedes this reply.
        const revision = ++profileRevision.current;
        void call<Partial<Prefs>>("settings").then(({ profile, projectStyles }) => {
          if (revision === profileRevision.current) setPrefs((last) => ({ ...last, profile, projectStyles }));
        });
      }
      if (topic === "room-link") return void restored.then(takeLink);
      if (topic === "connect-link") return void restored.then(takeConnect);
      if (topic === "peers://join_request" && !reviewingRoom.current && payload?.target?.into === "chat") {
        const said = "Someone wants to join " + payload.target.title;
        notice.needsYou("join-request", said, () => form("Join room"));
        // Away from the window it is an OS notification, whose click opens the same review.
        window.nova.notify?.({ title: "Join request", body: said, page: "Join room", thread: "join:" + String(payload.request ?? payload.name ?? "") })
          .catch(() => {});
      }
      // A click on an OS notification (notices.cjs): the window came forward, now open what it is about.
      if (topic === "notice" && payload?.page === "Join room") return form("Join room");
      if (topic === "notice" && typeof payload?.thread === "string")
        return now.current.go(payload.page === "Pilots" ? "Pilots" : "Thread", payload.thread);
      // A new worktree's project asks for its setup: the actions chunk loads to ask the person.
      if (topic === "actions.setup") return void import("./actions").then((m) => m.askSetup(payload ?? {}));
      // A run's output and state are the Actions menu's and the Terminal's alone.
      if (topic.startsWith("terminal://") || topic.startsWith("actions.")) return;
      // A mouse's side buttons, a keyboard's browser keys or a trackpad swipe, as the window heard them.
      if (topic === "nav") return now.current.travel(nativeNav(payload?.by));
      if (topic === "offline") {
        queued.current = undefined;
        report(payload?.why || "Engine disconnected. Restart Nova.");
      }
      if (window.nova.computer && (topic === "offline" || topic === "online")) lose(payload?.why || "");
      if (topic === "online") report("");
      if (topic === "thread://archived" && payload?.archived !== false &&
        String(payload?.thread_id) === opened.current) {
        // Archive cancels preparation here. A dispatched request still owns its reply.
        queued.current = undefined;
        archiveVersion.current++;
      }
      if (topic === "thread://deleted") setRefusals({});
      // A machine task reports its child ID, while the picker belongs to the parent.
      if (topic === "peers://device_done" && payload?.task_id != null && payload.ok)
        queries.refresh(["machine_models"]);
      if (topic === "peers://device_done" && payload?.thread_id != null && payload.task_id == null) {
        const id = String(payload.thread_id);
        if (payload.ok === false) {
          const why = payload.text || "The other computer could not finish this request.";
          setRefusals(prev => ({ ...prev, [id]: why }));
        }
        queries.refresh(["home", "detail", "owner_models"], id);
      }
      const ended = queries.dispatch(topic, payload, schedule);
      if (ended) settle(ended);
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
        queued.current = undefined;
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
    if (mac) window.addEventListener("wheel", wheel, { passive: true });
    return () => {
      unlisten();
      cancelAnimationFrame(frame);
      queries.flush();
      window.removeEventListener("unhandledrejection", onError);
      window.removeEventListener("keydown", key);
      window.removeEventListener("mouseup", mouse);
      if (mac) window.removeEventListener("wheel", wheel);
    };
  }, []);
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
    slash && coding && provider ? "agent_commands" : "", { ...scope, provider: provider?.id },
  );
  const matchesToken = (s: string) => s.toLowerCase().includes(mention![2].toLowerCase());
  type Suggestion = { label: string; hint?: string; icon: React.ComponentType; insert?: string; chip?: Chip };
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
    if (!/^thread:/i.test(typed)) groups.set("Threads", ranked(rows.filter((t) => t.id !== thread && t.thread_uid &&
      !selected.some(c => c.thread_uid === t.thread_uid)), typed, (t) => [t.title, t.workspace, displayName(t)])
      .slice(0, 12)
      .map((t) => ({
        label: t.title, hint: "Thread " + t.id + (t.workspace ? " in " + displayName(t) : ""), icon: MessageSquare,
        ...(coding && !guest && (thread ? current?.machine_transport : machine) === "local"
          ? { chip: { id: t.id, title: t.title, thread_uid: t.thread_uid! } }
          : { insert: "thread:" + t.id + " " + JSON.stringify(t.title) }),
      })));
    groups.set("Images", images);
  }
  useScore(popup === "Search" || mention?.[1] === "@");
  const [, paletteIn] = useState(!!palette);
  const [, pickerIn] = useState(!!pickerChunk);
  useEffect(() => {
    if (popup === "Search" && !palette) void loadPalette().then(() => paletteIn(true));
    if (popup === "Machine" && !pickerChunk) void loadPicker().then(() => pickerIn(true));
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
      if (!provider || !model) return false;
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
      updateThreads(() => []);
      go("New thread");
      drafts.delete(thread || "new");
    } else return false;
    return true;
  }
  function complete({ label, insert, chip }: Suggestion) {
    const start = before.slice(0, -token.length);
    let next = start;
    if (chip) {
      attachmentVersion.current++;
      updateThreads(items => [...items, chip]);
    } else if (insert) next += "@" + insert + " ";
    else if (label.startsWith("/")) {
      if (!localSlash(label)) next += label + " ";
    } else command(label);
    type(next + after);
    setCaret(next.length);
    input.current?.focus();
    requestAnimationFrame(() => input.current?.setSelectionRange(next.length, next.length));
  }
  const hostName = chosen?.name || (current as Data)?.machine_name || "The other computer";
  const unoffered = replaced ? "The checkout changed. Choose the project again."
    : needsCheckout && checkouts.error ? "Could not check this project. Refresh to try again."
    : !remote ? newThread && elsewhere ? "Choose a computer that has this project." : undefined
    : !chosen && (!fleetRead || (copied && !detail.data && !detail.error)) ? "Checking connection…"
    : !chosen ? hostName + " is unavailable."
    : !chosen.online ? hostName + " is offline."
    : copied ? undefined
    : !choices.length && !hostModels ? ownerModels.error || ownerModels.data === null
      ? "Could not read models from " + hostName + ". Check its connection and Nova version."
      : "Checking models on " + hostName + "…"
    : !choices.length ? "Add a provider on " + hostName + " or choose another computer."
    : remoteStart && localPath && (checkouts.error || !localCheckout) ? "Check the project on this computer."
    : remoteStart && (origin || destination) && !hostFolder ? "Choose the computer again for this project."
    : remoteStart && !origin && devices.error ? "Could not read the work folder on " + hostName + "."
    : remoteStart && !origin && !devices.data ? "Checking the work folder on " + hostName + "…"
    : remoteStart && !hostFolder ? "Choose a work folder in Machines on " + hostName + "."
    : offerNote(choices, provider?.id, chosen.providers, hostName);
  const ready = (!needsCheckout || !!checkouts.data) && !!snapshots.data && !snapshots.error && (!!channel || remote || (!!models.data && configured)) && !pendingPastes && (!thread || !!detail.data);
  const failed = (needsCheckout && checkouts.error) || snapshots.error || (!channel && !remote && models.error) || detail.error;
  const hasDraft = !!(text.trim() || selected.length || pictures.length);
  const writable = starter && !guest && (!detail.data?.pilot || !!pilotProvider) && !detail.data?.imported && !busy && !(thread && queries.paused);
  const submitting = sendingVisit === place.current.visit;
  const canQueue = writable && !remoteStart && !ready && !failed && (hasDraft || !!pendingPastes);
  const canSend = writable && ready && hasDraft && (!!channel || ((copied || !!model) && !unoffered)) &&
    (!thread || detail.data?.detail.thread_id === thread);
  useEffect(() => {
    if (failed || !writable) queued.current = undefined;
    if (!ready) return;
    if (!performance.getEntriesByName("nova:ready").length) performance.mark("nova:ready");
    if (!remoteStart && queued.current === queries.submissionSession && canSend) void send();
    queued.current = undefined;
  }, [ready, failed, writable]);
  async function send() {
    if (session.aborted) return;
    if (canQueue) {
      queued.current = session;
      return;
    }
    if (!canSend) return;
    queued.current = undefined;
    sayInComposer("");
    if (!selected.length && !pictures.length && localSlash(text.trim())) {
      type("");
      setCaret(undefined);
      return;
    }
    const archive = archiveVersion.current;
    const attachments = attachmentVersion.current;
    // A reply may never arrive. Retire only this send's attachments when its session ends.
    const consume = () => {
      if (selected.length) updateThreads(items => items.filter(item => !selected.includes(item)));
      if (pictures.length) updatePictures(files => files.filter(file => !pictures.includes(file)));
    };
    session.addEventListener("abort", consume);
    const version = draftVersion.current;
    const visit = place.current.visit;
    // What went wrong belongs under the composer of the visit that sent, and only while that visit is in front.
    const say = (what: string) => void (!session.aborted && place.current.visit === visit && sayInComposer(what));
    if (popup === "Project" || popup === "Machine") menu("");
    working(visit);
    try {
      let path = remoteStart ? hostFolder : scope.project;
      if (remoteStart && destination) {
        const selection = placement.current;
        const [local, host] = await Promise.all([
          call<Checkouts>("project_checkouts"),
          call<Checkouts>("env_call", projectList(machine)),
        ]);
        if (session.aborted || place.current.visit !== visit || selection !== placement.current || draftVersion.current !== version) return;
        if ((!elsewhere && !local.projects.some(p => p.path === localPath && p.remote === destination.origin)) ||
            !host.projects.some(p => p.path === path && p.remote === destination.origin)) {
          queries.refresh(["project_checkouts"]);
          throw Error("The checkout changed. Choose the computer again.");
        }
      }
      if (!thread && !remoteStart && !path) {
        path = await window.nova.folder(true);
        if (!path || session.aborted) return;
        repo(path);
      }
      const location = thread ? (current as Data)?.machine_transport : machine;
      if (pictures.length && location && location !== "local") {
        say("Choose this computer to send local images.");
        return;
      }
      // Labels tell the agent what was picked. Only the separate uid list carries authority.
      const labels = selected.map(c => "@thread:" + c.id + " " + JSON.stringify(c.title));
      const prompt = await imagePrompt([text, ...labels].filter(Boolean).join("\n"), pictures, bytes => {
        session.throwIfAborted();
        return window.nova.saveImage(bytes);
      });
      if (session.aborted || archiveVersion.current !== archive || place.current.visit !== visit) return;
      if (channel || detail.data?.pilot) {
        const id = thread!;
        const said = text;
        // Sent: the box clears and the thread shows its run at once; the words come back if the send fails.
        type("");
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
          if (!session.aborted) consume();
        } catch (err) {
          settle(id, at);
          if (!session.aborted) giveBack(said, id, opened.current, drafts, type);
          throw err;
        } finally {
          if (!session.aborted) refreshThread(id);
        }
        window.setTimeout(() => settle(id, at), LAUNCH_GRACE_MS);
        return;
      }
      if (!copied && !model) return;
      // Clear at dispatch. Navigation can save a replacement under this key before the reply.
      if (draftVersion.current === version) {
        drafts.delete(draftKey);
        setText("");
      }
      if (thread && refusals[thread]) setRefusals(prev => {
        const next = { ...prev };
        delete next[thread];
        return next;
      });
      const tid = await call<string>("send", {
        ...promptLocation(thread, path, machine, worktree),
        project_remote: newThread ? origin || undefined : undefined,
        provider: copied ? threadChoice?.provider : provider.id,
        model: copied ? threadChoice?.model || "" : model?.id || "",
        effort: copied ? threadChoice?.effort || "" : effort,
        text: prompt,
        mentions: selected.map(({ thread_uid }) => ({ thread_uid })),
        permission_mode: thread ? undefined : modeForSend(mode, prefs.modes[provider.id]),
      }).catch(err => {
        if (session.aborted) throw err;
        if (place.current.visit !== visit) giveBack(text, draftKey, opened.current || "new", drafts, setText);
        else if (draftVersion.current === version) setText(text);
        throw err;
      });
      if (session.aborted) return;
      consume();
      // The new thread's stable UID may not be known yet. Keep an attached draft together in Compose.
      if (place.current.visit !== visit || (!thread && attachmentVersion.current !== attachments))
        return refreshThread(tid);
      // Sent: from here the thread reads what it runs on from the store, never this pick.
      pin(undefined);
      if (!thread) {
        open(undefined);
        setThread(tid);
        if (multi && machine === "local") form("Share");
        multiplayer(false);
        setPage("Thread");
      }
      refreshThread(tid);
    } catch (err) {
      say(reason(err));
    } finally {
      session.removeEventListener("abort", consume);
      if (!session.aborted && draftVersion.current === version) setCaret(undefined);
      working(undefined);
    }
  }
  const shelves = ["Pinned", "Active", "Settled"];
  function act(t: Thread, action: string | { Rename: string }) {
    return call("action", { thread: t.id, action }).then(() => {
      if (action === "Archive" && thread === t.id) go("New thread");
      if (action === "Archive") queries.forget(t.id);
      queries.refresh(action === "Settle" || action === "Unsettle"
        ? ["home", "detail", "changes", "usage"] : ["home", "archived_threads"], t.id);
      if (action !== "Settle" && action !== "Archive") return;
      notice.undo("thread-undo", action === "Settle" ? "Settled" : "Archived", () => void (action === "Settle"
        ? call("action", { thread: t.id, action: "Unsettle" })
        : call("restore_thread", { thread: t.id })).then(() => queries.refresh(["home", "archived_threads"], t.id)));
    });
  }
  function shelf(s: string, i: number) {
    const items = byShelf[i];
    if (!items.length) return null;
    const closed = shelvesClosed.includes(s);
    const projects = new Map<string, Thread[]>();
    if (groupByProject) {
      // One group per repository (`repo`), so two that share a name stay apart; it is shown by its name.
      for (const t of items) {
        const key = t.repo || t.folder ? markOf(t).key : "unfiled:" + t.id;
        if (!projects.has(key)) projects.set(key, []);
        projects.get(key)!.push(t);
      }
    }
    function row(t: Thread & Data) {
      const { key, mark } = markOf(t);
      const hosted = !!(t.machine_key || t.copy);
      const host = t.machine_key ? machines.find(m => m.key === t.machine_key) : undefined;
      const OwnerIcon = machineIcon(hosted ? host?.form : localForm || "monitor");
      const offline = ownerOffline(machines, t.machine_key, fleetRead);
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
            if (!t.imported && targets.length && !sending) {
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
            <ProjectMark {...mark} />
          </button>
          {popup === "Mark" && marking === t.id && (
            <Menu label="Project mark" keepOpenOnPick className="markMenu" close={() => menu("")}>
              {portable(key) ? <input className="w-full rounded-(--r-xs) bg-(--s1) px-2 py-1 text-(--t1)" aria-label="Project display name" title="Rename project" maxLength={64}
                key={displayName(t)} defaultValue={displayName(t)}
                onKeyDown={e => {
                  if (e.key === "Escape") e.currentTarget.value = displayName(t);
                  if (e.key === "Enter") e.currentTarget.blur();
                }}
                onBlur={e => {
                  const name = e.currentTarget.value.trim();
                  if (name && name !== displayName(t)) saveStyles({ names: { [key]: name } });
                  e.currentTarget.value = displayName(t);
                }} /> : <div className="menu-h truncate">{displayName(t)}</div>}
              <div className="markGrid" role="radiogroup" aria-label="Tone">
                {tones.map((tone) => (
                  <button key={tone} type="button" role="radio" aria-label={toneName(tone)} title={toneName(tone)}
                    aria-checked={mark.tone === tone}
                    onClick={() => setMark(key, { ...mark, tone })}>
                    <i style={{ background: "var(" + tone + ")" }} />
                  </button>
                ))}
              </div>
              <div className="markGrid" role="radiogroup" aria-label="Pattern">
                {patterns.map((pattern) => (
                  <button key={pattern} type="button" role="radio" aria-label={pattern}
                    aria-checked={mark.pattern === pattern}
                    onClick={() => setMark(key, { ...mark, pattern })}>
                    <ProjectMark pattern={pattern} tone={mark.tone} />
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
              <span className="truncate grow">{displayName(t)}</span>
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
              <OwnerIcon />
              <span className="truncate">{t.machine_name || host?.name || (hosted ? "Another computer" : thisName)}</span>
              {offline && <span className="ownerOffline" role="img" title="Computer is offline" aria-label="Computer is offline"><WifiSlash /></span>}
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
                  <PullRequestIcon />#{t.pr_number}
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
          key.startsWith("unfiled:") ? row(threads[0]) : <details key={key} open>
            <summary className="projectGroup cursor-pointer truncate p-2 font-medium text-(--t1)">
              <ProjectMark {...markOf(threads[0]).mark} />
              <span className="truncate grow">{groupLabel(threads[0])}</span>
              <ChevronDown className="size-3.5 shrink-0" />
            </summary>
            <div className="pl-2">{threads.map(row)}</div>
          </details>
        )) : items.map(row))}
      </section>
    );
  }
  const selectModel = (p: Provider, m: Model, e?: string) => {
    const effort =
      e ||
      (!remote && models.data?.defaults.efforts[p.id + "/" + m.id]) ||
      m.recommended ||
      m.efforts[0] ||
      "";
    const next = { provider: p.id, model: m.id, effort };
    if (lands === "thread") return pin({ thread, pick: next });
    if (remote) return chooseRemote({ machine, pick: next });
    choose(next);
    if (effort && lands === "default")
      call("default", { provider: p.id, model: m.id, effort }).then(() =>
        queries.refresh(["models"]),
      );
  };
  function useProject(path: string) {
    editDraft();
    away(undefined);
    repo(path);
    queries.refresh(["home"]);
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
  const previewUid = detail.data?.preview_uid;
  const sidePreviewUid = sideData.data?.preview_uid;
  const navigation = useRef(0);
  useLayoutEffect(() => { navigation.current++; }, [thread, page, previewUid, child?.id, sidePreviewUid]);
  const followLink = useCallback(async (url: string, side?: { id: string; uid?: string | null }) => {
    const id = ++navigation.current;
    try {
      const parsed = new URL(url);
      if (!["localhost", "127.0.0.1", "[::1]"].includes(parsed.hostname))
        return await window.nova.openExternal(url);
      const source = side?.id ?? (coding ? thread : undefined);
      const target = source
        ? await previewUrl(url, source, await rpc("v2_mesh_threads", { preview_thread: source }), side ? side.uid : previewUid)
        : url;
      if (id === navigation.current) open({ tool: "Browser", url: target } as Panel);
    } catch (e) {
      if (id === navigation.current) report(reason(e));
    }
  }, [thread, coding, previewUid]);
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
      openSwarm={openSwarm}
      pending={home.pending}
      limits={limits}
      accounts={remote ? [] : accounts}
      provider={planner}
      scope={!detail.data?.imported && !guest && scope.project ? { thread, project: scope.project } : undefined}
      browse={(url) => void followLink(url)}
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
  const inspector = child && thread && <>
    <div className="line">
      <div className="min-w-0">
        <b className="block truncate">{child.title}</b>
        <MachineBadge name={child.machine_name} />
        <small className="block truncate">{[child.model, child.effort, child.worktree].filter(Boolean).join(" / ")}</small>
      </div>
      <button className="shrink-0" onClick={() => go("Thread", child.id)}>
        Open thread
      </button>
    </div>
    {sideData.error}
    <Follow.Provider value={url => followLink(url, { id: child.id, uid: sidePreviewUid })}>
    <ProjectFiles.Provider value={sideFiles(child, projectFiles, childFiles)}>
    <Transcript
      key={child.id}
      messages={sideData.data?.messages || []}
      liveId={child.id}
      thread={child.id}
      position={sideData.position}
      working={child.running && !sideQuestions.length}
      artifacts={sideData.data?.artifacts || []}
      open={open}
      stopTurn={() => void call("stopChild", { thread, id: child.id }).then(() => refreshThread(thread), (e) => report(reason(e)))}
    />
    </ProjectFiles.Provider>
    </Follow.Provider>
    <SideControls key={child.id} thread={thread} child={child} questions={sideQuestions} report={report} swarm={inspecting}
      seat={sideData.data?.detail.seat} providers={child.machine_name || remote ? [] : choices} />
  </>;
  const bench = panel && (
            <Suspense fallback={null}>
            <Workbench
              {...{
                panel,
                scope: pilot ? { thread, project: pilotFolder } : scope,
                teachProject: project,
                working: running,
                open,
                save,
                prefs: { ...prefs, theme },
                rev,
                changes: changes.data || [],
                folder: rootOf(current),
                turns: coding && !edits.error ? edits.data : undefined,
                error: changes.error,
                hidden: !!popup,
                traces: messages,
                project: current && { name: displayName(current), branch: branchName, mark: markOf(current).mark },
              }}
            >
              {!inspecting && inspector}
            </Workbench>
            </Suspense>
  );
  const placeholder = newThread
    ? "Describe a task or ask a question…"
    : pilot
      ? pilotPlaceholder(pilot.name, pilotFolder)
      : channel
        ? "Message #" + channel.title
        : "Send a follow-up…";
  // Keep the browser's live editing session (including composition and undo) as the panes take over.
  useLayoutEffect(() => {
    if (!launch || !slot.current) {
      input.current = null;
      return;
    }
    const box = launch.box;
    input.current = box;
    if (box.parentNode !== slot.current) {
      if (box.isConnected) slot.current.moveBefore(box, null);
      else slot.current.append(box);
    }
    if (box.placeholder !== placeholder) box.placeholder = placeholder;
    if (suggesting) {
      box.setAttribute("aria-controls", "suggestions");
      box.setAttribute("aria-activedescendant", "suggestion-" + pickAt);
    } else {
      box.removeAttribute("aria-controls");
      box.removeAttribute("aria-activedescendant");
    }
    if (!launch.events.signal.aborted) {
      launch.events.abort();
      type(box.value);
      if (launch.send) queued.current = queries.submissionSession;
      setCaret(box.selectionStart);
      if (launch.pastes.length) {
        countPastes(1);
        void Promise.all(launch.pastes.splice(0)).then(results => {
          for (const result of results) {
            if (session.aborted) break;
            if (result.status === "fulfilled") attach(result.value);
            else {
              queued.current = undefined;
              sayInComposer(reason(result.reason));
            }
          }
          countPastes(n => n - 1);
        });
      }
      document.getElementById("first")!.remove();
      performance.mark("nova:commit");
      if (launch.search) menu("Search");
      if (launch.click) Array.from(document.getElementById("root")!.querySelectorAll("button")).find(
        b => (b.title || b.textContent) === launch.click,
      )?.click();
    } else if (box.value !== text) box.value = text;
  }, [starter, shared, !!detail.data?.imported, placeholder, suggesting, pickAt, text]);
  const fail =
    error ||
    snapshots.error ||
    models.error ||
    detail.error ||
    usage.error ||
    fleet.error;
  // An error out of its place is the background notice: one line, held an error's time, and gone once dismissed or when
  // the person moves on (go clears it). A read that keeps failing says so once. The composer's own errors stay in it.
  useEffect(() => {
    if (!fail) return withdraw("fail");
    notice.background("fail", fail, () => report((cur) => (cur === fail ? "" : cur)));
  }, [fail]);
  return (
    <ConnectContext.Provider value={link}>
    <Follow.Provider value={followLink}>
    <ProjectFiles.Provider value={projectFiles}>
    <FileRefresh.Provider value={fileRefresh}>
    {/* A thread another computer runs: its pictures come from there. */}
    <Host.Provider value={threadHost}>
    <div
      className="shell"
      onPointerDown={(e) => {
        if (suggesting && !(e.target as Element).closest(".suggest, .composer textarea")) hush(text);
        if (
          popup &&
          !["Settings", "Search", "Archive", "Rename", "Clone", "New local"].includes(popup) &&
          !(e.target as Element).closest(".menu,[data-trigger]")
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
          <Menu label="Switch workspace" className="workspaceMenu" close={() => menu("")}>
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
          {launch && <UpdateHost thread={thread} page={page} />}
          {copied && thread && <WatchThreads thread={thread} side={child?.id} online={!!chosen?.online} retry={watchRetry} />}
        </Suspense>
        <Quota limits={limits} providers={providers} open={() => go("Usage")} />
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
                    <button title="Change icon" onClick={() => openSettings("General")}>
                      <Avatar profile={prefs.profile} />
                    </button>
                    <span className="itemText">
                      <b className="truncate">{named || me.name}</b>
                      <small className="truncate">{named && me.signedIn ? me.name : me.detail}</small>
                    </span>
                  </div>
                  <Item icon={PenLine} label="Edit profile" onClick={() => openSettings("General")} />
                  {/* Only request a provider the account server offers. */}
                  {!me.signedIn && !link.error && {
                    github: <Item icon={GitHub} label="Sign in with GitHub" hint="Nova Connect" onClick={signIn} />,
                    open: <Item icon={Monitor} label="Sign in" hint="Nova Connect" onClick={signIn} />,
                    setup: <Item icon={Monitor} label="Finish Nova Connect setup" onClick={signIn} />,
                  }[menuSignIn(signIns.error ? undefined : signIns.data?.auth)]}
                </>
              );
            })()}
            <Item
              icon={Monitor}
              label={machines.find((m) => m.this)?.name || thisName}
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
              defaultSize={sideStart} minSize={232} maxSize={440}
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
      {sidebar && portal(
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
                    face={<Suspense fallback={<svg className="bot" aria-hidden />}><Bot id={p.id} /></Suspense>}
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
                <b className="grow truncate">{window.nova.computer ? "Threads on " + thisName : "Threads"}</b>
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
                  <b>{lost ? "Not connected" : "No threads yet"}</b>
                  <p>{lost || "Start one with New thread"}</p>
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
      {portal(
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
          {/* The notice's one place: it stands in for the title's text while it shows (theme.css .noticeSlot). */}
          <div className="grow noticeSlot">
            <b className="truncate">
              {pilot?.name || channel?.title || current?.title || section}
            </b>
            {notices}
          </div>
          {coding && current && (
            <button
              title={current.settled ? "Unsettle thread" : "Settle thread"}
              onClick={() => act(current, current.settled ? "Unsettle" : "Settle")}
            >
              <Check />
            </button>
          )}
          {historySheet === "quiet" && <button className="tb" onClick={() => showHistory("first")}>
            {needsProvider ? "Set up Nova" : "Import your Claude Code and Codex threads"}
          </button>}
          {!!children.length && (
            <Suspense fallback={null}>
              <SideThreads agents={children} pending={home.pending} open={p => { selectWorker(undefined); open(p); }} />
              {current && <button className="tb" title="Swarm" aria-pressed={inspecting}
                onClick={inspecting ? () => selectWorker(undefined) : openSwarm}><GitBranch />Swarm</button>}
            </Suspense>
          )}
          {!detail.data?.imported && coding && !guest && scope.project && (
            <Suspense fallback={null}>
              <ActionsButton scope={{ thread, project: scope.project }} open={open} mac={mac} />
            </Suspense>
          )}
          {(channel || (coding && current && !current.imported && !detail.data?.imported && shared !== "member")) && (
            <button className="tb" onClick={() => form(channel ? "Share room" : "Share")}>{channel ? "Share room" : "Share"}</button>
          )}
          {coding && current && !current.imported && !detail.data?.imported && targets.length > 0 && (
            <button className="tb" title="Continue on…" disabled={sending} data-trigger aria-expanded={popup === "Continue on"}
              onClick={(e) => popup === "Continue on" ? menu("") : continueOn(current.id, under(e.currentTarget))}>
              <Monitor />Continue on…
            </button>
          )}
          <button
            title="Refresh"
            onClick={() => {
              void link.refreshStatus();
              queries.refresh();
              refreshFiles((n) => n + 1);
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
              aria-pressed={!inspecting && !panel && (roomy ? overview : !!drawer)}
              onMouseEnter={() => !roomy && !panel && peekOverview(true)}
              onMouseLeave={() => !roomy && peekOverview(false)}
              onClick={() => {
                selectWorker(undefined);
                if (panel) open(undefined);
                reveal(inspecting || !!panel || !(roomy ? overview : drawer === "open"));
              }}
            >
              <PanelRight />
              Overview
            </button>
          )}
          {starter && (
            <button
              className="tb"
              title="Tools"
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
      {portal(
        <>
          {starter ? (
            <div inert={inspecting} className={"chat " + (newThread ? "new [scrollbar-gutter:stable_both-edges]" : work ? "conversation" : "")}
              data-beside={beside || undefined}>
              {shared && <Suspense fallback={null}><Session key={thread} thread={thread!} guest={shared === "member"} typing={text.length} /></Suspense>}
              {detail.data?.imported ? (
                <Suspense fallback={null}>
                  <ImportedThread source={detail.data.imported} messages={messages} start={draft => {
                    away(undefined);
                    repo(detail.data?.imported?.folder ?? current?.folder);
                    computer("local");
                    branch(false);
                    multiplayer(false);
                    go("New thread");
                    type(draft + (drafts.get("new") || ""));
                    requestAnimationFrame(() => input.current?.focus());
                  }} />
                </Suspense>
              ) : shared !== "member" && <>
              {newThread ? (
                <div className="welcome measure">
                  <div
                    className="mark"
                    dangerouslySetInnerHTML={{ __html: mark }}
                  />
                  <h1>{allHidden && remote ? "No models available" : allHidden ? providers.length ? "All models are hidden" : "Add a provider to start" : projectTitle ? <>What should we build in {projectTitle}?</> : "What should we build?"}</h1>
                  {allHidden && remote ? <p>{unoffered}</p> : allHidden ? (
                    <p>{catalog.some((p) => prefs.hidden.includes(removedProvider(p.id)))
                      ? "Go to Settings > Providers > Add provider and choose Restore."
                      : providers.length ? "Turn on a provider or model in Settings > Providers."
                      : "Go to Settings > Providers > Add provider."}</p>
                  ) : (
                    <p>{projectTitle ? "Run on " + (remote ? hostName : "this computer") + "." : remote ? "This thread runs in the work folder on " + hostName + "." : "Pick a repo and computer, or just describe the change."}</p>
                  )}
                </div>
              ) : (
                <>
                  <OfflineBanner host={detail.data?.host} name={chosen?.name || (current as Data)?.machine_name}
                    seen={seenWords(link.rows.find((m) => m.key === current?.machine_key)?.seen_at)}
                    key={thread}
                    check={async () => {
                      try {
                        if (remoteKey) await connect.ping(remoteKey);
                      } catch (e) {
                        report(reason(e));
                      }
                      await link.refreshStatus();
                      retryWatch(n => n + 1);
                      queries.refresh(["home", "machines", "detail"], thread);
                    }}
                    computers={() => go("Machines")} />
                  <Transcript
                    key={thread}
                    thread={thread}
                    messages={messages}
                    conversation={pilot || channel ? {
                      pilot, members: detail.data?.members || [], pilots: home.pilots,
                      speaker: queries.speakers[thread!],
                    } : undefined}
                    liveId={thread!}
                    position={detail.position}
                    working={running && !questions.length}
                    sent={asking[thread!]}
                    turns={coding ? edits.data : undefined}
                    artifacts={detail.data?.artifacts || []}
                    open={open}
                    slotWaiting={coding && !remote && !guest && detail.data?.detail.waiting_for_agent_slot}
                    agents={children}
                    stopAgents={() => void Promise.all(children.filter((a) => a.running)
                      .map((a) => call("stopChild", { thread, id: a.id }))).then(() => refreshThread(thread), (e) => report(reason(e)))}
                    stopAgent={(id) => void call("stopChild", { thread, id }).then(() => refreshThread(thread), (e) => report(reason(e)))}
                    stopTurn={stop}
                    root={current ? rootOf(current) : scope.project}
                  />
                </>
              )}
              <div className="measure composerArea">
                {newThread && (
                  <div className="setup" role="group" aria-label="Where it runs">
                    {remoteStart && !origin ? (
                      <button disabled title={hostFolder}>
                        <FolderOpen />
                        <span className="truncate">{hostFolder ? projectName(hostFolder) : "Work folder"}</span>
                      </button>
                    ) : (
                      <button disabled={submitting} data-trigger title={remoteStart ? hostFolder : localPath} aria-expanded={popup === "Project"} onClick={e => {
                        anchorSetup(under(e.currentTarget));
                        linked.refresh();
                        menu("Project");
                      }}>
                        {selectedProject ? <ProjectMark {...choiceMark(selectedProject)} /> : <Repo />}
                        <span className="truncate">
                          {projectTitle || selectedProject?.label || home.projects.find((p) => p.path === localPath)?.name || "Choose repo"}
                        </span>
                        <ChevronDown />
                      </button>
                    )}
                    <i aria-hidden />
                    <button disabled={submitting} data-trigger aria-expanded={popup === "Machine"} onClick={e => {
                        anchorSetup(under(e.currentTarget));
                        linked.refresh();
                        menu("Machine");
                      }}>
                      <MachineIcon />
                      <span className="truncate">
                        {machines.find((m) => m.key === machine)?.name || (machine === "local" ? thisName : "Another computer")}
                      </span>
                      <ChevronDown />
                    </button>
                    <i aria-hidden />
                    <button aria-pressed={worktree} disabled={submitting || machine !== "local"}
                      title={machine === "local" ? "Run in a new git worktree" : remoteOff.worktree} onClick={() => { editDraft(); branch(!worktree); }}>
                      <Worktree />
                      New worktree
                      <span className="toggle" aria-hidden />
                    </button>
                    <i aria-hidden />
                    <button aria-pressed={multi && machine === "local"} disabled={submitting || machine !== "local"}
                      title={machine === "local" ? undefined : remoteOff.multiplayer} onClick={() => { editDraft(); multiplayer(!multi); }}>
                      {machine === "local" && multi ? "Multiplayer" : "Private"}<span className="toggle" aria-hidden />
                    </button>
                  </div>
                )}
                {questions.map((q) => (
                  <Approval key={q.item.id} question={q} refresh={() => refreshThread(String(q.item.thread_id))} />
                ))}
                {popup === "Project" && (
                  <Menu label="Repository" at={setupAt} close={() => menu("")}>
                    <div className="menu-h">Repository</div>
                    {projectOptions.map((p) => (
                      <Item
                        key={p.id}
                        icon={() => <ProjectMark {...choiceMark(p)} />}
                        label={p.label}
                        hint={p.hint}
                        title={p.path}
                        current={p.paths.length ? !!localPath && p.paths.includes(localPath) : p.origin === elsewhere}
                        onClick={() => chooseProject(p)}
                      />
                    ))}
                    <i className="menu-sep" />
                    {addProject}
                  </Menu>
                )}
                {popup === "Machine" && pickerChunk && (
                  <Menu label="Computer" className="computers" at={setupAt} close={() => menu("")}>
                    <div className="menu-h">Run on</div>
                    {localCheckouts.length > 1 ? localCheckouts.map(path => (
                      <ComputerRow
                        key={path}
                        machine={thisComputer}
                        live={moving.includes(thisComputer.key)}
                        icon={machineIcon(localForm || "monitor")}
                        label={thisName}
                        hint={path}
                        title={path}
                        current={machine === "local" && path === localPath}
                        onClick={() => {
                          changeDestination("local");
                          repo(path, origin || undefined);
                        }}
                      />
                    )) : (
                      <ComputerRow
                        machine={thisComputer}
                        live={moving.includes(thisComputer.key)}
                        icon={machineIcon(localForm || "monitor")}
                        label={thisName}
                        current={machine === "local"}
                        disabled={!!elsewhere}
                        hint={elsewhere ? "Open this repo there first" : undefined}
                        onClick={() => changeDestination("local")}
                      />
                    )}
                    {machines
                      .filter((m) => !m.this && (!m.connection || m.state === "Active"))
                      .map((m) => origin ? (
                        <ProjectComputer key={m.key} host={m} origin={origin} live={moving.includes(m.key)}
                          selected={machine === m.key ? hostFolder : undefined} choose={path => {
                            branch(false);
                            changeDestination(m.key, { key: m.key, origin, path });
                          }} />
                      ) : (
                        <ComputerRow
                          key={m.key}
                          machine={m}
                          live={moving.includes(m.key)}
                          icon={machineIcon(m.form)}
                          label={m.name}
                          hint={!m.online ? undefined : checkouts.error ? "Project unavailable"
                            : localPath && !localCheckout ? "Checking project…" : undefined}
                          title={m.online ? workFolder(m.key) : undefined}
                          disabled={!m.online || (!!localPath && (!localCheckout || !!checkouts.error))}
                          current={machine === m.key}
                          onClick={() => {
                            branch(false);
                            changeDestination(m.key);
                          }}
                        />
                      ))}
                  </Menu>
                )}
                {popup === "Models" && provider && (model || needsPick) && (
                  <ModelPicker
                    provider={needsPick ? undefined : provider} providers={choices} model={model} effort={effort}
                    selectModel={selectModel} stars={prefs.stars} save={save} sub={sub}
                    limits={remote ? undefined : limits}
                    mode={coding ? mode : undefined} moding={moding} showModes={showModes} modeTrigger={modeTrigger}
                    speed={speedModel ? keptSpeed(models.data?.defaults, provider, speedModel) : ""}
                    pickSpeed={speedModel && ((speed) =>
                      rpc("v2_set_model_speed", {
                        provider: provider.id, model: speedModel.id, speed,
                        machine: thread ? current?.machine_transport : machine, thread_id: thread,
                      }).then(
                        () => queries.refresh(["models"]),
                        (e) => notice.background("fail", reason(e)),
                      )
                    )}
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
                              key={t.chip?.thread_uid || t.insert || t.label}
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
                {!!selected.length && (
                  <div className="threadChips">
                    {selected.map(c => (
                      <button key={c.thread_uid} disabled={busy} aria-label={"Remove thread " + c.title}
                        title={"Remove thread " + c.title} onClick={() => {
                          editDraft();
                          updateThreads(items => items.filter(item => item !== c));
                          input.current?.focus();
                        }}>
                        <MessageSquare /><span>{c.title}</span><X />
                      </button>
                    ))}
                  </div>
                )}
                {!!pictures.length && (
                  <div className="draftImages">
                    {pictures.map((file, i) => (
                      <button key={i} disabled={busy} aria-label={"Remove " + file.name}
                        onClick={() => {
                          editDraft();
                          updatePictures((files) => files.filter((_, index) => index !== i));
                          input.current?.focus();
                        }}>
                        <Thumbnail file={file} />
                        <X />
                      </button>
                    ))}
                  </div>
                )}
                {((unoffered && !(newThread && allHidden)) || detail.data?.checkpoint || detail.data?.detail.limit) && (
                  <Suspense fallback={null}>
                    <ThreadActions thread={thread || ""} hold={detail.data?.detail.limit} refresh={() => refreshThread(thread)} report={report}
                      unavailable={unoffered}
                      run={coding && thread && model && detail.data?.checkpoint && !running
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
                    if (!busy) editDraft();
                    if (!busy || newThread) attach(imageFiles(e.dataTransfer));
                    input.current?.focus();
                  }}
                >
                  <div className="slot" ref={slot}
                    onPaste={(e) => {
                      if (busy) {
                        if (e.clipboardData.types.includes("Files")) {
                          e.preventDefault();
                          // A follow-up image changes the attachments, not the text being sent.
                          if (newThread) attach(imageFiles(e.clipboardData));
                        }
                        return;
                      }
                      editDraft();
                      const result = pasteImages(e.clipboardData, window.nova.clipboardImage);
                      if (Array.isArray(result) || !e.clipboardData.getData("text/plain")) e.preventDefault();
                      if (Array.isArray(result)) attach(result);
                      else {
                        countPastes(n => n + 1);
                        void result.then(attach).catch(err => {
                          if (session.aborted) return;
                          queued.current = undefined;
                          sayInComposer(reason(err));
                        }).finally(() => countPastes(n => n - 1));
                      }
                    }}
                    onFocus={() => hush("")}
                    onInput={(e) => {
                      setCaret(input.current!.selectionStart);
                      hush((e.nativeEvent as InputEvent).inputType === "insertFromPaste" ? input.current!.value : "");
                      type(input.current!.value);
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
                      if (e.key === "Tab" && e.shiftKey && coding && mode && provider && model) {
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
                  >
                    {!launch && <textarea aria-label="Message" rows={1} placeholder={placeholder} />}
                  </div>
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
                    {pilot && (
                      <PilotModel
                        key={pilot.id}
                        pilot={pilot}
                        provider={pilotProvider}
                        providers={pilotProviders(providers, machines, prefs.hidden)}
                        refresh={() => refreshThread(thread)}
                        open={popup === "Pilot model"}
                        show={(on) => menu(on ? "Pilot model" : "")}
                      />
                    )}
                    {coding && (!remote || choices.length > 0) && (
                      <button
                        className="model"
                        disabled={(!allHidden || remote) && !model && !needsPick}
                        data-trigger
                        aria-expanded={allHidden ? undefined : popup === "Models"}
                        onClick={() => {
                          if (allHidden) return openSettings("Providers");
                          showModes(false);
                          menu(popup ? "" : "Models");
                        }}
                      >
                        {modelName}{" "}
                        {effort && model && <span>{effortLabel(effort)}</span>}
                      </button>
                    )}
                    {running && !text && !selected.length ? (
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
                        disabled={!canSend && !canQueue}
                        aria-busy={submitting}
                        title={submitting ? "Sending" : "Send"}
                        onClick={send}
                      >
                        {submitting ? <Ring /> : <ArrowUp />}
                      </button>
                    )}
                  </div>
                </div>
                {composerError && <p className="composerAlert" role="alert">{composerError}</p>}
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
                    {!remoteStart && <button className="branch" title={"Branch " + branchName} disabled={newThread}
                      onClick={() => open({ tool: "Changes" })}>
                      <GitBranch />
                      <span className="truncate">{branchName}</span>
                    </button>}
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
          {!inspecting && overviewPanel}
          {inspecting && <Suspense fallback={null}>
            <Swarm key={thread} lead={current} agents={children} pending={home.pending} detail={detail.data!.detail}
              selected={swarm} select={selectWorker} running={running} stopLead={stop}>
              {inspector}
            </Swarm>
          </Suspense>}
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
            }}
            done={() => transfer(false)}
            fail={(message) => {
              transfer(false);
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
      {pending && !sending && page !== "Machines" && popup !== "Settings" && (
        <section className="connectToast" role="status">
          <div className="flex items-center gap-2">
            <Monitor /><b>{pending.name} wants to connect</b>
            <button className="ml-auto" onClick={() => dismiss([...dismissed, pending.key])}>Dismiss</button>
          </div>
          <p>{pending.linked ? "It is already linked to this computer." : "Type the code " + pending.name + " shows"}</p>
          <Admit machine={pending} busy={link.busy} update={link.update} />
        </section>
      )}
      {link.joined && <JoinedNotice threads={arrived(home.workbench.threads)} close={link.seenJoined} />}
      {roomDialog && (
        <Suspense fallback={null}>
          <RoomInvite key={edit + roomLink} action={edit} initial={roomLink} channels={home.channels}
            thread={thread} close={() => { form(""); refresh(); }} open={(id) => { form(""); refresh(); go("Thread", id); }} />
        </Suspense>
      )}
      {historySheet && (historySheet !== "scan" || (configured && models.data)) && (
        <Suspense fallback={null}>
          <HistorySheet first={historySheet === "scan" || historySheet === "first"} visible={historySheet === "visible" || historySheet === "first" || historySheet === "setup"}
            setup={historySheet === "setup" ? {
              needsProvider,
              open: tab => { showHistory(undefined); openSettings(tab); },
            } : undefined}
            addProvider={needsProvider && (historySheet === "scan" || historySheet === "first") ? () => openSettings("Add provider") : undefined}
            connectComputer={historySheet === "setup" || (!providers.length && (historySheet === "scan" || historySheet === "first"))
              ? () => openSettings("Connect computer") : undefined}
            ready={() => offerHistory.current()} background={() => showHistory("background")}
            backgroundFailure={message => {
              showHistory(undefined);
              setHistoryFailure(message);
              queries.refresh(["history.batches", "home"]);
            }}
            close={() => showHistory(undefined)}
            finish={(id, note, batch) => {
              refreshThread(id || undefined);
              queries.refresh(["history.batches"]);
              if (id) now.current.go("Thread", id);
              // The imported threads show on their rows; the notice is only for the Undo.
              if (batch) {
                importNoticed.current = batch;
                notice.undo("import-undo", note, () => undoImport(batch));
              }
            }} />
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
              provider: provider?.id,
              providers: catalog,
              selection,
              accounts,
              defaults: models.data?.defaults,
              home,
              machines,
              workspaceName: space?.name,
              start: settingsAt,
              historyFailure,
              runSetup: historySheet === "background" ? undefined : () => { menu(""); showHistory("setup"); },
              importProjects: () => { menu(""); setHistoryFailure(""); showHistory("visible"); },
              undoImport,
              close: () => menu(""),
              refresh: () => queries.refresh(["models", "usage", "access"]),
            }}
          />
        </Suspense>
      )}
    </div>
    </Host.Provider>
    </FileRefresh.Provider>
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
export async function mount(launch: Launch) {
  const [meters] = await Promise.all([import("./quota"), loadPanes()]);
  const cell = () => document.documentElement.style.setProperty("--cell", ditherCell(devicePixelRatio));
  cell();
  addEventListener("resize", cell);
  createRoot(document.getElementById("root")!).render(<App launch={launch} meters={meters} />);
  requestAnimationFrame(() => requestAnimationFrame(() => {
    requestIdleCallback(() => void Promise.allSettled([
      loadPages(), import("./message").then((m) => m.loadMarkdown()), loadBench(), loadToasts(), loadPalette(), loadScore(), loadPicker(),
    ]), { timeout: 1500 });
  }));
}
