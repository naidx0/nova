import { ModelEffortMenu } from "./picker";
import { imagePrompt, imageWarning, invalidImages, pasteImages } from "./images";
import { useContext, useId, useState, useEffect, useLayoutEffect, useCallback, useRef, useMemo, useSyncExternalStore } from "react";
import { Menu, Item, under, type Point } from "./menu";
import { lazy, Suspense } from "react";
import { openPage } from "./turn_files";
import {
  ArrowUp,
  FileCode2,
  ChevronRight,
  X,
  FolderOpen,
  GitCompare,
  Terminal,
  Globe,
  Activity,
  WrapText,
  WholeWord,
  Rows3,
  ArrowLeft,
  Monitor,
  MachineBadge,
  GitBranch,
  PanelRight,
  Search,
  Artifact,
  MessageSquare,
  Square,
  AlertCircle,
  Ring,
  CheckCircle,
  Plus,
  RefreshCw,
  ExternalLink,
  ArrowRight,
  BotIcon,
  Play,
  Phone,
  Tablet,
  ScanSearch,
  toolIcons,
} from "./icons";
import { followRect } from "./follow_rect";
import { SelectPill } from "./select_pill";
import { TeachToggle } from "./teach_toggle";
import { blockPage, BlockView } from "./blocks";
import {
  call,
  queries,
  readHtmlPage,
  sideSend,
  effortLabel,
  type Provider,
  type Subagent,
  reason,
  rpc,
  via,
  useQuery,
  tools,
  type Prefs,
  type SetPref,
  type Panel,
  type Change,
  type Data,
  type Home,
  type KnownComputers,
  type SessionPreview,
  type ActionRun,
  type ProjectScope,
  said,
} from "./api";
import { Figure, contextPercent, PlanWindow, nameOf, reportsLimit, windowsOf } from "./quota";
import { seen, useRuns } from "./actions";
import { offline, watchPreview } from "./session_bench";
import { Approval } from "./thread";
import { Bot } from "./roster";
import type { ReviewProject } from "./review_panel";
import { Host, ProjectFiles, Message, LongList, VIRTUAL_AFTER, traceGroups, duration, glyphs, browserUrl, notice, noticeGap, type Span } from "./message";
import { osNotice } from "./notice";
import { fileKind } from "./file_kind";
const DiffEditor = lazy(() => import("./editor"));
// A file with a view of its own (a picture, a PDF, a table, a notebook...) and the card for one with none: they and
// their stylesheet load the first time one opens.
export const filePreview = () => Promise.all([import("./file_preview"), import("./file_preview.css")]).then(([m]) => m);
const FilePreview = lazy(filePreview);
const FileCard = lazy(() => filePreview().then((m) => ({ default: m.FileCard })));
const TeachPanel = lazy(async () => (await Promise.all([import("./teach_panel"), import("./teach.css")]))[0]);
// The artifact pane's actions load with the first artifact, not at launch (the inline visuals' chunk shares them).
const ArtifactActions = lazy(() => import("./artifact_actions").then((m) => ({ default: m.ArtifactActions })));
// The Review tool and its stylesheet load the first time it opens.
const ReviewPanel = lazy(() =>
  Promise.all([import("./review_panel"), import("./review_panel.css")]).then(([m]) => ({ default: m.ReviewPanel })));
const PrPanel = lazy(() => import("./pr_panel"));
function Editor(props: React.ComponentProps<typeof DiffEditor>) {
  return (
    <Suspense fallback={<small>Opening file...</small>}>
      <DiffEditor {...props} />
    </Suspense>
  );
}
export { UpdateHost } from "./update_sheet";
export function Stats({ add, del }: Pick<Change, "add" | "del">) {
  return (
    <span className="stats">
      {add === null ? (
        "Binary"
      ) : (
        <>
          <span className="green">+{add}</span>{" "}
          <span className="red">−{del}</span>
        </>
      )}
    </span>
  );
}
// A page among the changes opens in the sandboxed preview, a file with a view of its own (a picture, a PDF, a table,
// a notebook...) opens by its type, and any other file opens its diff.
const PAGE = /\.html?$/i;
export function Changed({
  changes,
  open,
  thread,
}: {
  changes: Change[];
  open: (p: Panel) => void;
  // The thread the changes are of: a page is read from where it runs.
  thread?: string;
}) {
  const [more, set] = useState(false);
  // The thread shown now: a page still loading when the person moves on is not opened over the next one.
  const shown = useRef(thread);
  useEffect(() => {
    shown.current = thread;
    return () => {
      shown.current = undefined;
    };
  }, [thread]);
  if (!changes.length) return null;
  return (
    <section className="changed">
      <div className="line">
        <b>
          {changes.length} {changes.length === 1 ? "file" : "files"} changed
        </b>
        <button onClick={() => open({ tool: "Changes" })}>
          Review <ChevronRight />
        </button>
      </div>
      {changes.slice(0, more ? undefined : 4).map((c) => (
        <button
          className="wide"
          key={c.name}
          onClick={() =>
            thread && PAGE.test(c.name)
              ? void openPage(thread, c.name, open, () => shown.current === thread)
              : open(fileKind(c.name)
                ? { tool: "Preview", name: c.name.split("/").at(-1), path: c.name, file: c.name }
                : { tool: "Changes", name: c.name })}
        >
          <FileCode2 />
          <span className="truncate">{c.name.split("/").at(-1)}</span>
          <span className="truncate muted">
            {c.name.split("/").slice(0, -1).join("/")}
          </span>
          <Stats {...c} />
        </button>
      ))}
      {changes.length > 4 && (
        <button onClick={() => set(!more)}>
          {more ? "Show less" : "Show " + (changes.length - 4) + " more"}
        </button>
      )}
    </section>
  );
}
// The page is a native view drawn over the window, so anything that opens over it (a menu, a list, a dialog, the
// palette) would draw behind it. While one is open anywhere in the window the page steps aside.
export const OVERLAYS = '.menu:not(.suggest), .mask, [role="dialog"], [role="listbox"], [cmdk-dialog]';
const watchers = new Set<() => void>();
let overlaid = false;
let watcher: MutationObserver | undefined;
function look() {
  const open = !!document.querySelector(OVERLAYS);
  if (open === overlaid) return;
  overlaid = open;
  watchers.forEach((w) => w());
}
export function watchOverlay(changed: () => void) {
  watchers.add(changed);
  if (!watcher) {
    watcher = new MutationObserver(look);
    watcher.observe(document.body, { childList: true, subtree: true });
    look();
  }
  return () => {
    watchers.delete(changed);
    if (watchers.size) return;
    watcher?.disconnect();
    watcher = undefined;
  };
}
export const overlayOpen = () => overlaid;
export const useOverlay = () => useSyncExternalStore(watchOverlay, overlayOpen, () => false);
type Viewport = "desktop" | "tablet" | "phone";
const VIEWPORTS: [Viewport, string, React.ComponentType][] = [
  ["desktop", "Desktop", Monitor],
  ["tablet", "Tablet, 768 wide", Tablet],
  ["phone", "Phone, 390 wide", Phone],
];
type Counts = { errors: number; warnings: number; total: number };
type LogLine = { level: string; text: string; source?: string; at: number };
type Server = { state: "idle" | "starting" | "ready" | "exited" | "stopped" | "failed"; url?: string; note?: string };
const hostOf = (url: string) => url.replace(/^https?:\/\//, "").replace(/\/$/, "");
// Agents' access as the engine holds it after asking for `on`: its answer (anything but a plain yes is off), or the state
// it had when the ask failed, with why. The switch never shows what was asked for in place of what is.
export async function shareWith(on: boolean, was: boolean, ask: (on: boolean) => Promise<Data>) {
  try {
    const link = await ask(on);
    return { shared: link?.shared === true };
  } catch (err) {
    return { shared: was, error: "Could not change agents' access: " + reason(err) };
  }
}
// The preview could not be read: ask the engine to shut agents out. Until it says it did, they may still be let in,
// so the switch shows on, with why; it never says off for an engine it could not reach.
export const shutAgentsOut = (ask: (on: boolean) => Promise<Data>) => shareWith(false, true, ask);
// Stop, marked stopped only once the engine stopped the dev server; a failed Stop keeps it running and says why.
export async function stopServer(server: Server, ask: () => Promise<unknown>): Promise<{ server: Server; error?: string }> {
  try {
    await ask();
    return { server: { state: "stopped" } };
  } catch (err) {
    return { server, error: "Could not stop the dev server: " + reason(err) };
  }
}
type Failure = { url: string; description: string };
// A page that did not load, drawn where the page would be, with a Retry.
export function LoadFailed({ failure, retry }: { failure: Failure; retry: () => void }) {
  return (
    <div className="previewFailed" aria-live="assertive">
      <b>{(hostOf(failure.url) || "The page") + " did not load"}</b>
      <span className="muted">{failure.description}</span>
      <button type="button" onClick={retry}>
        <RefreshCw />
        <span>Retry</span>
      </button>
    </div>
  );
}
// A sign-in page that wants a passkey: the preview has no passkey prompt, so it says so and offers the person's own
// browser, opened on the page they came from (never the sign-in's address, which carries the login's one-time state).
type SignIn = { url: string; from: string; openFailed?: boolean };
export function SignInNote({ signin, open }: { signin: SignIn; open: (href: string) => void }) {
  const href = signin.from || signin.url;
  return (
    <div className="previewNote" role="status">
      <span>
        {(URL.parse(signin.url)?.hostname || "This page") + " may ask for a passkey, which the preview cannot use. Sign in with your own browser instead."}
        {signin.openFailed && (
          <span role="alert"><br />Couldn’t open your browser. Check your default browser and try again.</span>
        )}
      </span>
      <button type="button" onClick={() => open(href)}>
        <ExternalLink />
        <span>Open in browser</span>
      </button>
    </div>
  );
}
// The build preview's controls under the address bar: the project's dev server, run and stopped here and opened once it
// prints its address; the width the page is shown at; the page's console; and whether agents may inspect the page, with
// a badge and Stop while one does.
export function PreviewBar({ scope, go, viewport, choose, counts, drawer, toggle, teach }: {
  scope?: Data; go: (url: string) => void; viewport: Viewport; choose: (v: Viewport) => void;
  counts: Counts; drawer: boolean; toggle: () => void;
  teach?: React.ReactNode;
}) {
  const [dev, setDev] = useState<Data | null>(null);
  const [server, setServer] = useState<Server>({ state: "idle" });
  // Off until the engine says otherwise: the switch never shows agents allowed while they are refused.
  const [shared, share] = useState(false);
  const [trouble, warn] = useState<string>();
  const [looking, look] = useState<string>();
  const open = useRef(go);
  open.current = go;
  const key = JSON.stringify(scope ?? null);
  useEffect(() => {
    if (!scope) return;
    let live = true;
    call<Data>("preview.detect", scope).then(
      (info) => {
        if (!live) return;
        setDev(info.dev ?? null);
        share(info.link?.shared === true);
        if (info.server) setServer({ state: info.server.url ? "ready" : "starting", url: info.server.url ?? undefined });
      },
      async () => {
        if (!live) return;
        setDev(null);
        const done = await shutAgentsOut((next) => call<Data>("preview.share", { on: next }));
        if (!live) return;
        share(done.shared);
        warn(done.error);
      },
    );
    return () => {
      live = false;
    };
  }, [key]);
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const off = window.nova.listen(({ topic, payload }) => {
      if (topic === "preview.server") {
        const p = (payload ?? {}) as Data;
        const tail = Array.isArray(p.tail) ? (p.tail as string[]) : [];
        setServer({ state: p.state, url: p.url, note: tail.at(-1) });
        if (p.state === "ready" && typeof p.url === "string") open.current(p.url);
      } else if (topic === "preview.inspect") {
        look(String((payload as Data | undefined)?.what ?? "page"));
        clearTimeout(timer);
        timer = setTimeout(() => look(undefined), 2500);
      }
    });
    return () => {
      off();
      clearTimeout(timer);
    };
  }, []);
  async function run() {
    warn(undefined);
    setServer({ state: "starting" });
    try {
      const started = await call<Data>("preview.run", scope);
      if (!started.script) {
        setServer({ state: "idle" });
        if (started.url) go(started.url);
      }
    } catch (err) {
      setServer({ state: "failed", note: reason(err) });
    }
  }
  async function stop() {
    const done = await stopServer(server, () => call("preview.stop"));
    setServer(done.server);
    warn(done.error);
  }
  async function allow(on: boolean) {
    const done = await shareWith(on, shared, (next) => call<Data>("preview.share", { on: next }));
    share(done.shared);
    warn(done.error);
    if (!done.shared) look(undefined);
  }
  const running = server.state === "starting" || server.state === "ready";
  const command = dev?.script ? dev.manager + " run " + dev.script : undefined;
  const status = {
    idle: dev?.framework ? dev.framework + " dev server" : command,
    starting: "Starting " + (command ?? "preview"),
    ready: server.url && hostOf(server.url),
    exited: server.note || "The dev server stopped",
    stopped: command,
    failed: server.note,
  }[server.state];
  return (
    <div className="previewBar">
      {dev && (running ? (
        <button type="button" className="runPreview" title="Stop preview" onClick={stop}>
          <Square />
          <span>Stop</span>
        </button>
      ) : (
        <button type="button" className="runPreview" title={command ? "Run " + command : "Open preview"} onClick={run}>
          <Play />
          <span>Run preview</span>
        </button>
      ))}
      {trouble ? (
        <span className="previewState truncate" data-state="failed" aria-live="assertive" title={trouble}>
          {trouble}
        </span>
      ) : dev && status && (
        <span className="previewState truncate" data-state={server.state} title={status}>
          {status}
        </span>
      )}
      <div className="seg viewports" role="group" aria-label="Viewport">
        {VIEWPORTS.map(([name, label, Icon]) => (
          <button key={name} type="button" title={label} aria-label={label} aria-pressed={viewport === name}
            onClick={() => choose(name)}>
            <Icon />
          </button>
        ))}
      </div>
      <button type="button" className="consolePill" title="Console" aria-expanded={drawer} onClick={toggle}>
        <Terminal />
        <span>Console</span>
        {counts.errors > 0 ? <b className="red">{counts.errors}</b> : counts.warnings > 0 ? <b className="warn">{counts.warnings}</b> : null}
      </button>
      {teach}
      {looking ? (
        <span className="agentBadge" role="status">
          <BotIcon />
          <span className="truncate">Agent inspecting</span>
          <button type="button" title="Stop agents inspecting the preview" onClick={() => allow(false)}>
            Stop
          </button>
        </span>
      ) : (
        <button type="button" className="agentShare" aria-pressed={shared}
          title={shared ? "Agents can inspect this preview" : "Agents cannot inspect this preview"}
          onClick={() => allow(!shared)}>
          <BotIcon />
        </button>
      )}
    </div>
  );
}
// The page's console under it, newest last, read again whenever its counts change.
function ConsoleDrawer({ counts, close }: { counts: Counts; close: () => void }) {
  const [lines, set] = useState<LogLine[]>([]);
  useEffect(() => {
    window.nova.previewConsole?.().then(set, () => set([]));
  }, [counts]);
  const end = useRef<HTMLDivElement>(null);
  useEffect(() => end.current?.scrollIntoView({ block: "end" }), [lines]);
  return (
    <section className="consoleDrawer" aria-label="Console">
      <div className="consoleHead">
        <b>Console</b>
        <button type="button" title="Clear the console" onClick={() => window.nova.previewConsole?.("clear").then(set)}>
          Clear
        </button>
        <button type="button" title="Close the console" onClick={close}>
          <X />
        </button>
      </div>
      <div className="consoleLines" role="log">
        {lines.length ? lines.map((l, i) => (
          <div key={l.at + ":" + i} className="logLine" data-level={l.level}>
            <span className="logText">{l.text}</span>
            {l.source && <span className="logSource truncate" title={l.source}>{l.source.split("/").at(-1)}</span>}
          </div>
        )) : <p className="muted">No console messages</p>}
        <div ref={end} />
      </div>
    </section>
  );
}
// The address bar keeps its own history: Back and Forward step through the pages opened here, Reload loads the page
// again. The page itself draws edge to edge under the bar, with no frame of its own; at a Tablet or Phone width it sits
// centred in the pane.
export function Browser({
  html,
  doc,
  start = "",
  hidden,
  scope,
  teachProject,
}: {
  html?: string;
  // A PDF's private file (window.nova.previewDocument), shown by Chromium's own viewer.
  doc?: string;
  start?: string;
  hidden: boolean;
  scope?: Data;
  teachProject?: string;
}) {
  const host = useRef<HTMLDivElement>(null);
  // A page of its own (an artifact or a PDF) has no address, console or Teach.
  const page = html != null || doc != null;
  const teachView = useId();
  hidden = useOverlay() || hidden;
  const [trail, move] = useState({ pages: [] as string[], at: -1, load: 0 });
  const url = trail.pages[trail.at] || "";
  const [draft, write] = useState(url);
  const [viewport, choose] = useState<Viewport>("desktop");
  const [counts, count] = useState<Counts>({ errors: 0, warnings: 0, total: 0 });
  const [drawer, showDrawer] = useState(false);
  const [teaching, showTeach] = useState<boolean>();
  const [failed, fail] = useState<Failure>();
  // A sign-in page the preview cannot finish (a passkey needs the person's own browser), and the page it began on.
  const [signin, askSignin] = useState<SignIn>();
  async function openBrowser(href: string) {
    if (!signin) return;
    // Each click and navigation replaces the attempt, even when the address stays the same.
    const attempt = { ...signin, openFailed: false };
    askSignin(attempt);
    try {
      await window.nova.openExternal(href);
    } catch {
      askSignin((current) => current === attempt ? { ...attempt, openFailed: true } : current);
    }
  }
  const width = useRef(viewport);
  width.current = viewport;
  const resync = useRef<() => void>(undefined);
  useEffect(() => write(url), [url]);
  function go(next: string) {
    if (!next) return;
    move((t) => t.pages[t.at] === next
      ? { ...t, load: t.load + 1 }
      : { pages: [...t.pages.slice(0, t.at + 1), next], at: t.at + 1, load: t.load });
  }
  useEffect(() => go(start), [start]);
  // Every load starts clear; the host says again if it fails.
  useEffect(() => fail(undefined), [html, url, trail.load]);
  useEffect(() => askSignin(undefined), [html, url, trail.load]);
  useLayoutEffect(() => {
    if (hidden || (!url && !page)) return;
    let visible = true;
    const sync = () => {
      // A resize or a theme flip can arrive after the pane has gone and before this effect is cleaned up.
      if (!visible || !host.current) return;
      const bounds = host.current.getBoundingClientRect();
      const { x, y, width: across } = bounds;
      const height = Math.floor(bounds.height);
      const dark = document.documentElement.dataset.theme === "dark";
      (window.nova.preview as (spec: unknown) => Promise<void>)({
        html,
        doc,
        url,
        thread: scope?.thread,
        dark,
        teachView,
        viewport: page ? "desktop" : width.current,
        rect: {
          x: Math.round(x),
          y: Math.round(y),
          width: Math.floor(across),
          height,
        },
      });
    };
    resync.current = sync;
    const observer = new ResizeObserver(sync);
    observer.observe(host.current!);
    // A theme flip redraws the page on the new surface.
    const theme = new MutationObserver(sync);
    theme.observe(document.documentElement, { attributeFilter: ["data-theme"] });
    window.addEventListener("resize", sync);
    // The slot moving without a new size (the chat column dragged, a panel opening) is no resize.
    const follow = followRect(() => host.current, sync);
    return () => {
      visible = false;
      resync.current = undefined;
      follow();
      observer.disconnect();
      theme.disconnect();
      window.removeEventListener("resize", sync);
      window.nova.preview(null);
    };
  }, [html, doc, url, hidden, trail.load, scope?.thread]);
  // A new width moves the page without loading it again.
  useEffect(() => resync.current?.(), [viewport]);
  // The address follows the page only while this tab shows it; the console counts are this page's whether or not.
  const shown = useRef(!hidden);
  shown.current = !hidden;
  useEffect(() => {
    if (page) return;
    return window.nova.listen((ev) => {
      if (ev.topic === "preview.url" && shown.current && typeof (ev as { url?: unknown }).url === "string") {
        write((ev as { url: string }).url);
      } else if (ev.topic === "preview.console") {
        const { errors = 0, warnings = 0, total = 0 } = ev as Partial<Counts>;
        count({ errors, warnings, total });
      } else if (ev.topic === "preview.signin") {
        const { url: at = "", from = "" } = ev as { url?: string; from?: string };
        askSignin(at ? { url: String(at), from: String(from) } : undefined);
      } else if (ev.topic === "preview.failed") {
        const { url: at = "", description = "" } = ev as Partial<Failure>;
        askSignin(undefined);
        fail({ url: String(at), description: String(description) });
      }
    });
  }, [page]);
  const step = (by: number) => move((t) => ({ ...t, at: t.at + by }));
  return (
    <>
      {!page && (
        <form
          className="addressBar"
          onSubmit={(e) => {
            e.preventDefault();
            go(browserUrl(draft));
          }}
        >
          <button type="button" title="Back" disabled={trail.at < 1} onClick={() => step(-1)}>
            <ArrowLeft />
          </button>
          <button type="button" title="Forward" disabled={trail.at >= trail.pages.length - 1} onClick={() => step(1)}>
            <ChevronRight />
          </button>
          <button type="button" title="Reload" disabled={!url} onClick={() => go(url)}>
            <RefreshCw />
          </button>
          <label className="address">
            <Globe />
            <input
              name="url"
              aria-label="Address"
              placeholder="localhost:3000 or a site"
              spellCheck={false}
              autoComplete="off"
              value={draft}
              onChange={(e) => write(e.target.value)}
              onFocus={(e) => e.target.select()}
            />
          </label>
          <button title="Go" disabled={!draft.trim()}>
            <ArrowRight />
          </button>
        </form>
      )}
      {!page && (
        <PreviewBar scope={scope} go={go} viewport={viewport} choose={choose} counts={counts} drawer={drawer}
          toggle={() => { showDrawer(!drawer); if (!drawer && teaching) showTeach(false); }}
          teach={<TeachToggle open={!!teaching} toggle={() => {
            if (!teaching) showDrawer(false);
            showTeach(!teaching);
          }} />} />
      )}
      {!page && signin && (
        <SignInNote signin={signin} open={openBrowser} />
      )}
      <div className="viewport" ref={host} data-device={!page && viewport !== "desktop" ? viewport : undefined}>
        {!url && !page && <p className="muted">Open a page: type an address, run the preview, or click a link in the chat</p>}
        {failed && html == null && (
          <LoadFailed failure={failed} retry={() => go(failed.url || url)} />
        )}
      </div>
      {!page && drawer && <ConsoleDrawer counts={counts} close={() => showDrawer(false)} />}
      {!page && teaching !== undefined && (
        <Suspense fallback={teaching ? <small>Opening Teach…</small> : null}>
          <TeachPanel key={scope?.thread ?? teachProject} view={teachView} active={teaching && !hidden} project={teachProject} thread={scope?.thread} />
        </Suspense>
      )}
    </>
  );
}
type Folder = { folders: Map<string, Folder>; files: string[] };
function fileTree(paths: string[]) {
  const folder = (): Folder => ({ folders: new Map(), files: [] });
  const root = folder();
  for (const path of paths) {
    let node = root;
    const parts = path.split("/");
    const leaf = parts.pop()!;
    for (const dir of parts) {
      if (!node.folders.has(dir)) node.folders.set(dir, folder());
      node = node.folders.get(dir)!;
    }
    node.files.push(leaf);
  }
  return root;
}
function OwnerDevActions({ thread, owner, folder }: { thread: string; owner: string; folder: string }) {
  const [running, set] = useState<number | null>();
  useEffect(() => {
    let live = true;
    void rpc("owner_dev_actions", { thread, machine_key: owner, folder }).then(
      count => { if (live) set(count); },
      () => { if (live) set(null); },
    );
    return () => { live = false; };
  }, [thread, owner, folder]);
  return (
    <div className="flex items-center gap-2 text-xs text-(--t2)" role="status">
      <Activity className="shrink-0" />
      {running === undefined ? "Checking dev actions..." : running === null ? "Dev actions unavailable"
        : running === 0 ? "No dev actions running" : running === 1 ? "1 dev action running" : running + " dev actions running"}
    </div>
  );
}

function LinkedPage({ thread, path, hidden, children }: React.PropsWithChildren<{ thread: string; path: string; hidden: boolean }>) {
  const [html, show] = useState<string | null>();
  useEffect(() => {
    let live = true;
    void readHtmlPage(thread, path).then(page => live && show(page), () => live && show(null));
    return () => { live = false; };
  }, [thread, path]);
  if (html === undefined) return <small>Opening page...</small>;
  return html === null ? children : <Browser html={html} hidden={hidden} />;
}

export function Files({ scope, prefs, rev, name, line, request, changes, select, hidden }: {
  scope: Data; prefs: Prefs; rev: number; name?: string; line?: number;
  // The panel that named `name`: each click opens a new one, so the same file named again is shown again.
  request?: Panel;
  changes: Change[]; select: (path?: string) => void;
  // The tab is out of sight: a PDF's view, drawn over the window, steps aside.
  hidden: boolean;
}) {
  const host = useContext(Host);
  const copy = host && host.thread === scope.thread && !scope.session;
  const { data, error } = useQuery<string[]>(copy ? "" : via("files", scope), scope, rev);
  const [filter, search] = useState("");
  const [limit, show] = useState(300);
  const [folds, fold] = useState<Record<string, boolean>>({});
  // The file a link or a row names: the folders it sits in unfold, and it stays marked once Back to files clears the
  // name (narrow, the file shows alone).
  const [opened, keep] = useState(name);
  useLayoutEffect(() => {
    if (!name) return;
    keep(name);
    fold((f) => Object.fromEntries(Object.entries(f).filter(([dir]) => !name.startsWith(dir))));
    if (query && !name.toLowerCase().includes(query)) search("");
  }, [name, request]);
  const query = filter.trim().toLowerCase();
  const tree = useMemo(() => fileTree((data || []).filter((p) => p.toLowerCase().includes(query))), [data, query]);
  const changed = new Map(changes.map((c) => [c.name, c]));
  const selected = name || (query ? undefined : opened && data?.includes(opened) ? opened : data?.[0]);
  // A new selection, or the list shown again, brings its row into view.
  const reveal = useCallback((el: HTMLButtonElement | null) => el?.scrollIntoView({ block: "nearest" }), [selected, name, request]);
  const items: React.ReactNode[] = [];
  // The list stops at `limit` rows, past the selected row when it lies further down.
  let at = -1;
  const full = () => (at >= 0 || !selected) && items.length > Math.max(limit, at + 1);
  const row = "wide min-h-6! h-6.5 pl-[calc(var(--spacing)*(2+3.5*var(--depth)))]! gap-1.5! py-0! text-xs font-normal! [&_svg]:size-3.5!";
  function visit(dir: Folder, base: string, depth: number) {
    const style = { "--depth": depth } as React.CSSProperties;
    for (const [label, child] of dir.folders) {
      if (full()) return;
      const path = base + label + "/";
      const expanded = folds[path] ?? (!!query || !!selected?.startsWith(path));
      items.push(
        <button key={path} className={row} style={style} aria-expanded={expanded}
          onClick={() => fold({ ...folds, [path]: !expanded })}>
          <ChevronRight className={expanded ? "rotate-90" : ""} />
          <FolderOpen /><span className="truncate">{label}</span>
        </button>,
      );
      if (expanded) visit(child, path, depth + 1);
    }
    for (const label of dir.files) {
      if (full()) return;
      const path = base + label;
      const diff = changed.get(path);
      if (path === selected) at = items.length;
      items.push(
        <button key={path} className={row + " aria-current:bg-(--s2)!"} title={path} style={style}
          aria-current={selected === path} ref={selected === path ? reveal : undefined} onClick={() => select(path)}>
          <span className="w-3.5 shrink-0" /><FileCode2 />
          <span className="truncate grow">{label}</span>
          {diff && <Stats {...diff} />}
        </button>,
      );
    }
  }
  visit(tree, "", 0);
  const shown = Math.max(limit, at + 1);
  const head = (selected: string) => (
    <>
      <button className="@lg/files:hidden!" title="Back to files" onClick={() => select()}><ArrowLeft /></button>
      <span className="truncate mono" title={selected}>{selected}</span>
    </>
  );
  // A file as text; one the editor cannot open (binary, or too large) says what it is and offers the system's app.
  const edit = (selected: string, bar: React.ReactNode, draft?: React.Ref<() => string | undefined>) => (
    <Editor key={selected} name={selected} line={selected === name ? line : undefined} {...{ scope, prefs, rev, draft }} diff={false} editable={!scope.session}
      fallback={(error) => <Suspense fallback={<p>{error}</p>}><FileCard scope={scope} path={selected} error={error} /></Suspense>}>
      {bar}
    </Editor>
  );
  return (
    <div className="@container/files flex-1 min-h-0">
      <div className="flex h-full">
        <div className={"min-w-0 flex-col gap-2 @lg:flex @lg:w-58 @lg:border-r @lg:border-(--line) @lg:pr-2 " +
          (name ? "hidden" : "flex w-full")}>
          {copy ? <>
            <div className="flex items-start gap-2 text-xs text-(--t2)">
              <FolderOpen className="shrink-0" />
              {host.online && host.folder
                ? <bdi className="font-(family-name:--mono) whitespace-pre-wrap wrap-anywhere">{host.folder}</bdi>
                : "Folder unavailable"}
            </div>
            {!hidden && host.online && host.folder && host.owner && (
              <OwnerDevActions key={JSON.stringify([host.thread, host.owner, host.folder])}
                thread={host.thread} owner={host.owner} folder={host.folder} />
            )}
          </> : <>
            <label className="flex items-center gap-2 rounded-lg bg-(--s1) px-2.5 text-(--t3) focus-within:ring-1 ring-(--line2)">
              <Search />
              <input className="w-full min-w-0 bg-transparent! border-0! py-1.5! px-0! text-xs outline-none!"
                placeholder="Find a file" aria-label="Find a file" value={filter}
                onChange={(e) => { search(e.target.value); show(300); fold({}); }} />
            </label>
            <div className="scroll">
              {error ? <Offline error={error} /> : !data ? <small>Reading files…</small>
                : !items.length ? <p>{query ? "No matching files" : "No files yet"}</p> : items.slice(0, shown)}
              {items.length > shown && <button onClick={() => show(shown + 300)}>Show more</button>}
            </div>
          </>}
        </div>
        {selected && (
          <div className={"min-w-0 flex-1 flex-col @lg:flex @lg:pl-2 " + (name ? "flex" : "hidden")}>
            {request?.page && scope.thread && !scope.session && selected === name ? (
              <LinkedPage key={JSON.stringify([scope.thread, selected])} thread={scope.thread} path={selected} hidden={hidden}>
                {edit(selected, head(selected))}
              </LinkedPage>
            ) : fileKind(selected) ? (
              <Suspense fallback={<small>Opening file...</small>}>
                <FilePreview key={selected} path={selected} scope={scope} rev={rev} hidden={hidden} head={head(selected)}
                  source={(bar, draft) => edit(selected, bar, draft)} start={selected === name && line != null ? "source" : "preview"} />
              </Suspense>
            ) : edit(selected, head(selected))}
          </div>
        )}
      </div>
    </div>
  );
}

// Mission clock: how far into the run a moment is.
const mark = (ms: number) => {
  const n = Math.max(0, Math.round(ms / 1000));
  return "T+" + String(Math.floor(n / 60)).padStart(2, "0") + ":" + String(n % 60).padStart(2, "0");
};
const lasted = (ms: number) => (ms < 10000 ? (ms / 1000).toFixed(1) + "s" : duration(Math.round(ms / 1000)));
type Turn = ReturnType<typeof traceGroups>[number];
// Traces, as telemetry: totals up top, then each turn on the run's clock with its spans on a shared timeline. A span
// opens to its full payload. A long run draws only the lines in view.
export function Traces({ rows }: { rows: Data[] }) {
  const groups = useMemo(() => traceGroups(rows), [rows]);
  const [expanded, expand] = useState<Record<number, boolean>>({});
  const isOpen = (id: number) => expanded[id] ?? id === groups.at(-1)?.id;
  if (!groups.length) return <p className="m-auto muted">No traces yet</p>;
  const start = groups[0].start;
  const spans = groups.flatMap((g) => g.spans);
  const errors = spans.filter((s) => s.error).length;
  const all = groups.every((g) => isOpen(g.id));
  const bar = (s: { at: number; end: number }, g: { start: number; end: number }) => {
    const span = Math.max(1, g.end - g.start);
    return {
      left: Math.min(98, ((s.at - g.start) * 100) / span) + "%",
      width: Math.max(2, ((s.end - s.at) * 100) / span) + "%",
    };
  };
  const lines = groups.flatMap((g) => [{ g }, ...(isOpen(g.id) ? g.spans.map((s) => ({ g, s })) : [])]);
  const draw = ({ g, s }: { g: Turn; s?: Span }) => {
    if (!s)
      return (
        <div key={"t" + g.id} className="traceHead" data-later={g.id !== groups[0].id || undefined}>
          <button className="turnHead" aria-expanded={isOpen(g.id)}
            onClick={() => expand({ ...expanded, [g.id]: !isOpen(g.id) })}>
            <ChevronRight className="caret" />
            <time>{mark(g.start - start)}</time>
            <span className="truncate">{g.title}</span>
            <span className="num">{lasted(g.end - g.start)}</span>
          </button>
          <div className="gantt" aria-hidden>
            {g.spans.map((s) => (
              <i key={s.id} data-kind={s.kind} data-error={s.error || undefined} style={bar(s, g)} />
            ))}
          </div>
        </div>
      );
    const Icon = glyphs[s.kind];
    return (
      <details key={s.id} className="span" data-error={s.error || undefined}>
        <summary>
          <time>{mark(s.at - start)}</time>
          <i className="state" />
          <Icon />
          <b>{s.label}</b>
          <span className="payload">{s.text}</span>
          <span className="track"><i style={bar(s, g)} /></span>
          <span className="num">{lasted(s.end - s.at)}</span>
        </summary>
        <pre>{s.text || s.label}</pre>
      </details>
    );
  };
  return (
    <div className="scroll traces">
      <div className="telemetry">
        <span><small>Turns</small><b><Figure value={groups.length} /></b></span>
        <span><small>Spans</small><b><Figure value={spans.length} /></b></span>
        <span><small>Elapsed</small><b>{lasted(groups.at(-1)!.end - start)}</b></span>
        <span><small>Errors</small><b className={errors ? "red" : undefined}><Figure value={errors} /></b></span>
        <button onClick={() => expand(Object.fromEntries(groups.map((g) => [g.id, !all])))}>
          {all ? "Fold all" : "Open all"}
        </button>
      </div>
      {lines.length > VIRTUAL_AFTER
        ? <LongList items={lines} draw={draw} size={26} className="traceList" />
        : <div className="traceList">{lines.map(draw)}</div>}
    </div>
  );
}
// The shell, with a tab for each project action's latest run beside it.
const TerminalTool = lazy(() => import("./action_runs").then((m) => ({ default: m.TerminalTool })));
export function Offline({ error }: { error: string }) {
  const gone = offline(error);
  if (!gone) return <p>{error}</p>;
  return (
    <div className="m-auto flex flex-col items-center gap-1 p-6 text-center" role="status">
      <b>{gone.title}</b>
      <p className="muted">{gone.body}</p>
    </div>
  );
}
// The preview the host shares, as the pictures it sends: a guest never opens the host's address, or any other.
export function SharedPreview({ thread, hidden }: { thread: string; hidden: boolean }) {
  const [frame, show] = useState<SessionPreview>();
  const [error, fail] = useState("");
  useEffect(() => {
    if (hidden) return;
    return watchPreview(thread, (next) => { show(next); fail(""); }, fail);
  }, [thread, hidden]);
  if (error) return <Offline error={error} />;
  if (!frame) return <small>Opening the host's preview…</small>;
  return (
    <div className="scroll flex flex-col gap-2">
      <div className="line"><Globe /><span className="truncate mono" title={frame.url}>{frame.url}</span><span className="muted">Read only</span></div>
      <img className="w-full" alt={frame.title || "The host's preview"} src={"data:" + frame.image.mime + ";base64," + frame.image.data} />
    </div>
  );
}
export function Workbench({
  scope,
  working,
  teachProject,
  folder,
  turns,
  panel,
  open,
  changes,
  prefs,
  save,
  hidden,
  rev,
  traces,
  children,
  error,
  project,
}: {
  scope: Data;
  working: boolean;
  teachProject?: string;
  folder?: string;
  turns?: { id: number; files: Change[] }[];
  panel: Panel;
  open: (p?: Panel) => void;
  changes: Change[];
  prefs: Prefs;
  save: SetPref;
  hidden: boolean;
  rev: number;
  traces: Data[];
  children?: React.ReactNode;
  error?: string;
  // The thread's project and branch, for the Review tool's map.
  project?: ReviewProject;
}) {
  const { tool, name } = panel;
  const artifact = panel.html != null || panel.markdown != null || tool === "Preview";
  const sideThread = tool === "Side thread";
  // A thread this computer runs can be reviewed; a guest of a shared thread reads the host's and has none here.
  const reviewable = !!scope.thread && !scope.session;
  const kit = tools.includes(tool) && !artifact;
  // The open tool tabs, each with the panel it last showed (a file, a diff, a page). A tab stays mounted while
  // another is in front, so a terminal keeps its session and a page its place.
  const [kept, keep] = useState<Panel[]>([]);
  const tabs = kit && !kept.some((t) => t.tool === tool) ? [...kept, panel] : kept;
  useEffect(() => {
    if (kit) keep((list) => list.some((t) => t.tool === tool) ? list.map((t) => (t.tool === tool ? panel : t)) : [...list, panel]);
  }, [panel]);
  const [adding, add] = useState(false);
  const pane = useRef<HTMLElement>(null);
  function shut(t: string) {
    const rest = tabs.filter((x) => x.tool !== t);
    keep(rest);
    if (t === tool) open(rest.at(-1) ?? { tool: "Tools" });
  }
  const [limit, expand] = useState(12);
  const [folded, fold] = useState<Record<string, boolean>>({});
  function body(p: Panel) {
    const front = p.tool === tool;
    switch (p.tool) {
      case "Changes": {
        const { turn, name } = p;
        let rows = changes;
        if (turn) {
          // A retained tab can outlive its turn. Only open current Git paths in the same thread and folder.
          const files = !error && turn.thread && turn.thread === scope.thread && turn.folder === folder
            ? turns?.find((t) => t.id === turn.id)?.files : undefined;
          const names = new Set(files?.map((c) => c.name));
          rows = changes.filter((c) => names.has(c.name));
        }
        if (name) rows = [...rows].sort((a, b) => Number(b.name === name) - Number(a.name === name));
        const sum = (key: "add" | "del") => rows.reduce((s, c) => s + (c[key] ?? 0), 0);
        return (
          <>
            <div className="line">
              <span>
                {turn ? "This turn" : "Working tree"} <Stats add={sum("add")} del={sum("del")} />
              </span>
              <span className="flex items-center gap-2">
                {reviewable && !turn && (
                  <button className="sq row" title="Review these changes before you merge" onClick={() => open({ tool: "Review" })}>
                    <ScanSearch />
                    Code review
                  </button>
                )}
                <SelectPill
                  label="Diff layout"
                  value={prefs.split ? "Split" : "Unified"}
                  options={["Unified", "Split"]}
                  onChange={(v) => save({ split: v === "Split" })}
                />
              </span>
            </div>
            <div className="seg diffOptions">
              <button title="Wrap long lines" aria-pressed={prefs.wrap} onClick={() => save({ wrap: !prefs.wrap })}>
                <WrapText />
                Wrap
              </button>
              <button title="Mark changed words" aria-pressed={prefs.words} onClick={() => save({ words: !prefs.words })}>
                <WholeWord />
                Words
              </button>
              <button title="Compact rows" aria-pressed={prefs.compact} onClick={() => save({ compact: !prefs.compact })}>
                <Rows3 />
                Compact
              </button>
            </div>
            <div className="scroll" key={p.name}>
              {error ? <Offline error={error} /> : !rows.length && <p>No changes</p>}
              {rows.length > 1 && (
                <nav className="changeIndex" aria-label="Changed files">
                  {rows.map((c) => (
                    <button key={c.name} className="wide" onClick={() => {
                      fold({ ...folded, [c.name]: false });
                      document.getElementById("diff-" + c.name)?.scrollIntoView({ block: "start", behavior: "smooth" });
                    }}>
                      <FileCode2 />
                      <span className="truncate">{c.name.split("/").at(-1)}</span>
                      <span className="truncate muted">{c.name.split("/").slice(0, -1).join("/")}</span>
                      <Stats {...c} />
                    </button>
                  ))}
                </nav>
              )}
              {rows.slice(0, limit).map((c) => (
                <section key={c.name} id={"diff-" + c.name}>
                  <button className="filehead" aria-expanded={!folded[c.name]}
                    onClick={() => fold({ ...folded, [c.name]: !folded[c.name] })}>
                    <ChevronRight className="caret" />
                    <FileCode2 />
                    <span className="truncate">
                      {c.name.includes("/") && <span className="dir">{c.name.split("/").slice(0, -1).join("/")}/</span>}
                      {c.name.split("/").at(-1)}
                    </span>
                    <Stats {...c} />
                  </button>
                  {!folded[c.name] && <Editor name={c.name} scope={scope} prefs={prefs} diff rev={rev} />}
                </section>
              ))}
              {rows.length > limit && (
                <button onClick={() => expand(limit + 12)}>Show more</button>
              )}
            </div>
          </>
        );
      }
      case "Review":
        return reviewable ? (
          <Suspense fallback={<small>Opening review...</small>}>
            <ReviewPanel working={working} thread={scope.thread} open={open} prefs={prefs} changes={changes} project={project} />
          </Suspense>
        ) : (
          <p>Open a thread on this computer to review its changes.</p>
        );
      case "Files":
        if (p.thread) {
          const select = (name?: string, line?: number) => open({ ...p, name, line, page: false });
          return <Host.Provider value={p.fileHost}>
            <ProjectFiles.Provider value={{ list: [], open: select }}>
              <Files key={p.thread} scope={{ thread: p.thread }} prefs={prefs} rev={rev} changes={[]}
                name={p.name} line={p.line} request={p} select={select} hidden={hidden || !front} />
            </ProjectFiles.Provider>
          </Host.Provider>;
        }
        return <Files {...{ scope, prefs, rev, changes }} name={p.name} line={p.line} request={p} select={(n) => open({ tool: "Files", name: n })} hidden={hidden || !front} />;
      case "Terminal":
        return (
          <Suspense fallback={<small>Opening terminal...</small>}>
            <TerminalTool scope={scope} theme={prefs.theme} run={p.run} open={open} />
          </Suspense>
        );
      case "Browser":
        return scope.session
          ? <SharedPreview thread={scope.thread} hidden={hidden || !front} />
          : <Browser start={(p as Data).url} hidden={hidden || !front} scope={scope} teachProject={teachProject} />;
      case "Traces":
        return <Traces rows={traces} />;
      case "Pull request":
        return (
          <Suspense fallback={<small>Opening pull request...</small>}>
            <PrPanel thread={scope.thread} hidden={hidden || !front} />
          </Suspense>
        );
    }
  }
  return (
    <aside className="bench" ref={pane}>
      <div className="benchHead" data-artifact={artifact || undefined}>
        {artifact || sideThread ? (
          <div className="line min-w-0 grow justify-start">
            {artifact ? <Artifact /> : <MessageSquare />}
            <b className="truncate">{artifact ? name || "Preview" : "Side thread"}</b>
          </div>
        ) : (
          <div className="ptabs" role="tablist" aria-label="Tools">
            {tabs.map((t) => {
              const Icon = toolIcons[t.tool];
              return (
                <div key={t.tool} className="ptab" role="tab" aria-selected={t.tool === tool}>
                  <button onClick={() => open(t)}>
                    <Icon />
                    <span>{t.tool}</span>
                  </button>
                  <button className="ptabX" title={"Close " + t.tool} onClick={() => shut(t.tool)}>
                    <X />
                  </button>
                </div>
              );
            })}
            <button className="ptabAdd" title="Open a tool" data-trigger aria-expanded={adding}
              onClick={() => add(!adding)}>
              <Plus />
            </button>
          </div>
        )}
        {artifact && (
          <Suspense>
            <ArtifactActions label="Artifact actions" target={pane}
              copy={panel.source ?? panel.markdown ?? panel.html ?? panel.path ?? ""}
              source={panel.file ? () => open({ tool: "Changes", name: panel.file, turn: panel.turn }) : undefined}
              external={panel.html == null ? undefined : () => void window.nova.openHtml(panel.html!).catch((e) =>
                notice.background("fail", "Could not open the page: " + reason(e)))} />
          </Suspense>
        )}
        <button title={artifact ? "Close preview" : sideThread ? "Close side thread" : "Close tools"}
          className="ptabClose" onClick={() => open()}>
          <X />
        </button>
        {adding && (
          <Menu label="Open a tool" className="toolMenu" close={() => add(false)}>
            {tools.map((t) => (
              <Item key={t} icon={toolIcons[t]} label={t} current={tabs.some((x) => x.tool === t)}
                onClick={() => {
                  add(false);
                  open(tabs.find((x) => x.tool === t && !x.turn) ?? { tool: t });
                }} />
            ))}
          </Menu>
        )}
      </div>
      {children}
      {tool === "Tools" && (
        <div className="scroll launcher flex flex-col items-center justify-center-safe">
          <div className="launchList w-full max-w-64">
            <div className="muted px-2.5 pb-1">Open a tool</div>
            {tools.map((t) => {
              const Icon = toolIcons[t];
              return (
                <button key={t} type="button" className="launchRow min-h-8! py-1!" onClick={() => open({ tool: t })}>
                  <Icon /><span>{t}</span><ChevronRight />
                </button>
              );
            })}
          </div>
        </div>
      )}
      {tabs.map((t) => (
        <div key={t.tool} className="benchPane" data-tool={t.tool} hidden={!kit || t.tool !== tool}>
          {body(tool === "Changes" && t.tool === tool ? panel : t)}
        </div>
      ))}
      {artifact && tool === "Browser" && <Browser html={panel.html} hidden={hidden} />}
      {tool === "Preview" && panel.path != null && (
        <Suspense fallback={<small>Opening file...</small>}>
          <FilePreview key={JSON.stringify([panel.thread ?? scope.thread, scope.project, scope.session, panel.path, panel.artifactId])}
            path={panel.path} scope={panel.thread ? { thread: panel.thread } : scope} rev={rev}
            hidden={hidden} text={panel.source} />
        </Suspense>
      )}
      {tool === "Preview" && panel.path == null && (() => {
        const page = blockPage(panel.markdown);
        return (
          <div className="scroll artifactPage">
            {page ? <BlockView page={page} project={scope.project} thread={panel.thread} /> : <Message user={false} text={panel.markdown || ""} />}
          </div>
        );
      })()}
    </aside>
  );
}

function Row({
  icon: Icon,
  label,
  value,
  onClick,
}: {
  icon: React.ComponentType;
  label: React.ReactNode;
  value?: React.ReactNode;
  onClick?: () => void;
}) {
  const body = (
    <>
      <span className="ovIcon">
        <Icon />
      </span>
      <span className="ovLabel">{label}</span>
      <span className="ovValue">{value}</span>
    </>
  );
  return onClick ? (
    <button type="button" className="ovRow" onClick={onClick}>
      {body}
    </button>
  ) : (
    <div className="ovRow">{body}</div>
  );
}
function Section({
  title,
  count,
  children,
}: React.PropsWithChildren<{ title: string; count?: React.ReactNode }>) {
  return (
    <section className="ovSection">
      <h4>
        <span>{title}</span>
        {count != null && <span className="ovCount">{count}</span>}
      </h4>
      {children}
    </section>
  );
}
const agentState = (a: Data, pending: Data[]) =>
  pending.some((q) => String(q.item.thread_id) === a.id)
    ? "Needs you"
    : a.stopped
      ? "Stopped"
      : a.running
      ? "Running"
      : a.failed
        ? "Failed"
        : "Done";
const stateIcon: Record<string, React.ComponentType> = {
  "Needs you": AlertCircle,
  Running: Ring,
  Failed: X,
  Done: CheckCircle,
  Stopped: Square,
};
// One hold per visible copy. A side panel change keeps the primary watch and its stream cursor.
export function WatchThreads({ thread, side, online, retry }: {
  thread: string; side?: string; online: boolean; retry: number;
}) {
  useEffect(() => () => { void rpc("watch_threads", { threads: [] }).catch(() => {}); }, []);
  useEffect(() => {
    const threads = side ? [thread, side] : [thread];
    let attempt = 0, timer: ReturnType<typeof setTimeout>;
    const watch = async () => {
      clearTimeout(timer);
      const current = ++attempt;
      const ready = await rpc("watch_threads", { threads }).catch(() => false);
      if (current !== attempt) return;
      if (!ready) timer = setTimeout(watch, 3000);
      else for (const id of threads) queries.refresh(["detail", "owner_models"], id);
    };
    void watch();
    const off = window.nova.listen(({ topic }) => { if (topic === "online") void watch(); });
    return () => {
      attempt++;
      clearTimeout(timer);
      off();
    };
  }, [thread, side, online, retry]);
  return null;
}

type SideModel = { model: string; effort?: string };

export function SideControls({ thread, child, questions, report, swarm, seat, providers }: {
  thread: string;
  child: Subagent;
  questions: Data[];
  report: (message: string) => void;
  swarm: boolean;
  seat?: Data;
  providers?: Provider[];
}) {
  const refresh = () => {
    queries.refresh(["home", "detail", "activity"], child.id);
    queries.refresh(["detail", "thread_sessions"], thread);
  };
  const provider = providers?.find(p => p.id === seat?.agent);
  return <>
    {questions.map(q => <Approval key={q.item.id} question={q} refresh={refresh} />)}
    <SideComposer title={child.title || child.model} running={child.running}
      provider={provider} model={seat?.model || child.model} effort={seat?.effort || child.effort}
      stop={() => rpc("stopChild", { thread, id: child.id }).then(refresh, e => report(reason(e)))}
      send={async (text, pick) => {
        // A session prompt preserves the worker's seat but cannot carry a model change.
        if (swarm && !child.running && !pick) await rpc("session_prompt", { session_id: Number(child.id), text: text.trim(), who: "me" });
        else await call("send", { ...sideSend(child.id, text), ...(pick && { provider: provider?.id, model: pick.model, effort: pick.effort || "" }) });
        refresh();
      }} />
  </>;
}

export function SideComposer({ title, running, send, stop, provider, model, effort }: {
  title: string;
  running: boolean;
  send: (text: string, pick?: SideModel) => Promise<unknown>;
  stop?: () => void;
  provider?: Provider;
  model?: string;
  effort?: string;
}) {
  const [say, type] = useState("");
  const [busy, setBusy] = useState(false);
  const [files, setFiles] = useState<File[]>([]);
  const [error, report] = useState("");
  const [pasting, count] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  const [at, show] = useState<Point>();
  const [pick, choose] = useState<SideModel>();
  const current = provider?.models.find(m => m.id === (pick?.model ?? model));
  const level = pick ? pick.effort : effort;
  const ready = !!say.trim() || !!files.length;
  function attach(next: File[]) {
    if (!next.length || busy) return;
    const images = next.filter(f => f.type.startsWith("image/"));
    if (invalidImages(images)) return report(imageWarning);
    if (next.some(f => !f.type.startsWith("image/") && !window.nova.filePath(f)))
      return report(window.nova.computer
        ? "That file is on the computer in front of you. Copy it to " + window.nova.computer + " first."
        : "Choose a file on this computer.");
    report("");
    setFiles(prev => [...prev, ...next]);
  }
  async function submit() {
    if (!ready || busy || pasting) return;
    setBusy(true);
    report("");
    try {
      const session = queries.submissionSession;
      const paths = files.filter(f => !f.type.startsWith("image/")).map(f => {
        const path = window.nova.filePath(f);
        return "@" + (/\s/.test(path) ? JSON.stringify(path) : path);
      });
      const text = await imagePrompt([say.trim(), ...paths].filter(Boolean).join("\n"),
        files.filter(f => f.type.startsWith("image/")), bytes => {
          session.throwIfAborted();
          return window.nova.saveImage(bytes);
        });
      if (session.aborted) return;
      await send(text, running ? undefined : pick);
      type("");
      setFiles([]);
    } catch (e) {
      report(reason(e));
    } finally {
      setBusy(false);
    }
  }
  return <>
    {!!files.length && <div className="threadChips">
      {files.map((file, i) => <button key={i} disabled={busy} aria-label={"Remove " + file.name}
        onClick={() => setFiles(prev => prev.filter((_, index) => index !== i))}>
        <span className="truncate">{file.name}</span><X />
      </button>)}
    </div>}
    <form className="composer sideComposer" onSubmit={e => { e.preventDefault(); void submit(); }}
      onDragOver={e => e.preventDefault()} onDrop={e => { e.preventDefault(); attach(Array.from(e.dataTransfer.files)); }}>
      <input hidden type="file" multiple ref={input} onChange={e => {
        attach(Array.from(e.target.files || []));
        e.target.value = "";
      }} />
      <div className="composeBar">
        <button type="button" className="add" title="Attach files" disabled={busy} onClick={() => input.current?.click()}><Plus /></button>
        <textarea rows={1} value={say} aria-label={"Message " + title} readOnly={busy}
          placeholder={running ? "Message side thread..." : "Send a follow-up..."}
          onChange={e => type(e.target.value)}
          onPaste={e => {
            if (busy) return;
            const data = e.clipboardData;
            const result = data.files.length ? Array.from(data.files) : pasteImages(data, window.nova.clipboardImage);
            if (Array.isArray(result) || !data.getData("text/plain")) e.preventDefault();
            if (Array.isArray(result)) attach(result);
            else {
              count(n => n + 1);
              void result.then(attach).catch(e => report(reason(e))).finally(() => count(n => n - 1));
            }
          }}
          onKeyDown={e => {
            if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
              e.preventDefault();
              void submit();
            }
          }} />
        {model && <button type="button" className="model" disabled={running || busy || !current}
          data-trigger aria-expanded={!!at} onClick={e => show(at ? undefined : under(e.currentTarget))}>
          <b className="truncate">{current?.label || current?.name || model}</b>
          {level && <span>{effortLabel(level)}</span>}
        </button>}
        {running && !ready ? <button type="button" className="primary send" title="Stop" onClick={stop}><Square /></button>
          : <button type="submit" className="primary send" aria-label="Send" disabled={!ready || busy || !!pasting}>
            {busy ? <Ring /> : <ArrowUp />}
          </button>}
      </div>
    </form>
    {at && provider && !running && <ModelEffortMenu provider={provider} model={current} effort={level}
      at={at} className="modelEffortMenu" close={() => show(undefined)}
      change={(choice, done) => { choose(choice); if (done) show(undefined); }} />}
    {error && <p role="alert">{error}</p>}
  </>;
}

// A thread's side threads, from a button in its header: their list floats under it, so nothing sits over the chat.
export function SideThreads({ agents, pending, open }: { agents: Data[]; pending: Data[]; open: (p: Panel) => void }) {
  const [at, aim] = useState<Point>();
  if (!agents.length) return null;
  const label = agents.length + " side " + (agents.length === 1 ? "thread" : "threads");
  return (
    <>
      <button className="tb" title={label} data-trigger aria-expanded={!!at}
        onClick={(e) => aim(at ? undefined : under(e.currentTarget))}>
        <MessageSquare />
        {label}
      </button>
      {at && (
        <Menu label="Side threads" at={at} close={() => aim(undefined)}>
          <div className="menu-h">Side threads</div>
          {agents.map((a) => {
            const state = agentState(a, pending);
            return (
              <Item key={a.id} icon={stateIcon[state]} label={a.title || a.model || "Side thread"}
                hint={[a.machine_name, state, a.title && a.model].filter(Boolean).join(" / ")}
                onClick={() => {
                  aim(undefined);
                  open({ tool: "Side thread", name: a.id });
                }} />
            );
          })}
        </Menu>
      )}
    </>
  );
}
function UsageRow({ label, percent }: { label: string; percent?: number }) {
  return (
    <div className="usageRow">
      <span className="truncate">{label}</span>
      <span className="quotaBar contextBar" aria-hidden style={{ "--fill": (percent ?? 0) / 100 } as React.CSSProperties}>
        <i />
      </span>
      <span>{percent === undefined ? "—" : <Figure value={percent} suffix="%" />}</span>
    </div>
  );
}

// One plain sentence on the thread for the top of Overview: what changed where, then its pull request or else the side
// threads still running.
export function sumUp({ thread, machine, changes, agents }: { thread: Data; machine: string; changes: Change[]; agents: Data[] }) {
  const n = changes.length, live = agents.filter((a) => a.running).length;
  const files = (n ? n + (n === 1 ? " file" : " files") : "No files") + " changed on " + machine;
  const then = thread.pr_number ? "PR #" + thread.pr_number + " is " + String(thread.pr_state || "open").toLowerCase()
    : live ? live + (live === 1 ? " side thread" : " side threads") + " running" : "";
  return [files, then].filter(Boolean).join("; ") + ".";
}
// What a thread keeps running, for Output: the local addresses it serves, which open in the Browser, then the project
// actions still running in its folder, which open in the Terminal with the newest line each printed.
export type Running = { id: string; name: string; line?: string; server: boolean; go: () => void };
export function outputOf(servers: Data[], runs: ActionRun[], lines: Record<number, string>,
  open: (p: Panel) => void, browse: (url: string) => void): Running[] {
  return [
    ...servers.filter((s) => s.is_server).map((s) => ({ id: String(s.id), name: String(s.label), server: true, go: () => browse(s.address) })),
    ...runs.filter((r) => r.state === "running").map((r) => ({
      id: "run-" + r.id, name: r.command, line: lines[r.id], server: false, go: () => open({ tool: "Terminal", run: r.id }),
    })),
  ];
}
// Colour and cursor codes, and a terminal title, as a command prints them.
const ESCAPES = /\x1b(?:\[[0-?]*[ -\/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[@-Z\\-_])/g;
// The newest line a command printed, as a terminal shows it: without its colours, the last of the redraws a carriage
// return makes, blank lines skipped.
export function lastLine(text: string) {
  for (const line of text.replace(ESCAPES, "").split(/\r?\n/).reverse()) {
    const shown = line.split("\r").map((s) => s.trim()).filter(Boolean).at(-1);
    if (shown) return shown;
  }
  return "";
}
// The newest line of each running command: from what the engine kept of its output, then from what it prints while
// Overview is open.
function useLastLines(ids: number[]) {
  const [lines, set] = useState<Record<number, string>>({});
  const key = ids.join();
  useEffect(() => {
    if (!ids.length) return;
    let live = true;
    const tails: Record<number, string> = {};
    const show = (id: number, text: string) => {
      tails[id] = text.slice(-4096);
      const line = lastLine(tails[id]);
      if (live && line) set((l) => (l[id] === line ? l : { ...l, [id]: line }));
    };
    const off = window.nova.listen(({ topic, payload }) => {
      if (topic === "actions.output" && ids.includes(payload?.id)) show(payload.id, (tails[payload.id] ?? "") + payload.data);
    });
    for (const id of ids)
      rpc("actions.output", { run: id }).then((kept) => !(id in tails) && show(id, kept.data), () => {});
    return () => {
      live = false;
      off();
    };
  }, [key]);
  return lines;
}
// The plan a thread draws on: its provider's limit on the account it runs on, the one it is pinned to when that is one of
// the provider's accounts here, else the provider's default. With no account known here (another computer runs the
// thread) there is none: never another plan in its place.
export function threadPlans(limits: Data[], accounts: Data[], provider?: string, pinned?: string) {
  const own: Data[] = accounts.find((p) => p.provider === provider)?.accounts ?? [];
  const id = (own.find((a) => a.id === pinned) ?? own.find((a) => a.is_default))?.id;
  return id ? limits.filter((a) => a.provider === provider && a.account_id === id) : [];
}
type OverviewProps = Parameters<typeof Overview>[0];
// Overview as a thread shows it, with what it reads for itself: the account the thread is pinned to, for its one plan
// (`accounts` empty where none is known here), its served addresses (`processes`), and the project actions running in
// its folder (`scope`, absent where actions do not run here).
export function LiveOverview({ scope, browse, limits, accounts, provider, ...props }: Omit<OverviewProps, "running" | "plans"> & {
  scope?: ProjectScope;
  browse: (url: string) => void;
  limits: Data[];
  accounts: Data[];
  provider?: string;
}) {
  const pin = useQuery<{ account_id: string } | null>(accounts.length ? "accounts_pinned" : "", { thread: props.thread.id }).data;
  const servers = useQuery<Data[]>("processes", { thread: props.thread.id }, Number(props.thread.last_at_ms) || 0).data;
  const [folder, setFolder] = useState<string>();
  useEffect(() => {
    setFolder(undefined);
    if (!scope) return;
    let live = true;
    rpc("actions.list", scope).then((l) => {
      if (!live) return;
      seen(l.runs);
      setFolder(l.folder);
    }, () => {});
    return () => {
      live = false;
    };
  }, [JSON.stringify(scope)]);
  const runs = useRuns(folder).filter((r) => r.state === "running");
  const lines = useLastLines(runs.map((r) => r.id));
  return <Overview {...props} plans={threadPlans(limits, accounts, provider, pin?.account_id)}
    running={outputOf(servers ?? [], runs, lines, props.open, browse)} />;
}

export function Overview({
  openSwarm,
  thread,
  machine,
  branch,
  changes,
  agents,
  pending,
  plans,
  running = [],
  detail,
  open,
  close,
  drawer,
}: {
  thread: Data;
  machine: string;
  branch: string;
  changes: Change[];
  agents: Data[];
  pending: Data[];
  openSwarm?: () => void;
  // The plan the thread draws on (threadPlans, from LiveOverview); none, and Plan Usage is left out.
  plans: Data[];
  running?: Running[];
  detail?: Data;
  open: (p: Panel) => void;
  close: () => void;
  // Where the chat has no room beside it, Overview floats over the chat's right edge and slides away when shut.
  drawer?: { open: boolean; hover: (on: boolean) => void };
}) {
  const [all, more] = useState(false);
  const add = changes.reduce((n, c) => n + (c.add ?? 0), 0),
    del = changes.reduce((n, c) => n + (c.del ?? 0), 0);
  const order = [...agents].sort(
    (a, b) => Number(!!b.running) - Number(!!a.running),
  );
  const live = agents.filter((a) => a.running).length;
  const shown = plans.filter(reportsLimit);
  return (
    <aside className={drawer ? "overview" : "overview enter"} aria-label="Overview"
      data-drawer={drawer ? (drawer.open ? "open" : "shut") : undefined} inert={drawer && !drawer.open}
      onMouseEnter={drawer && (() => drawer.hover(true))} onMouseLeave={drawer && (() => drawer.hover(false))}>
      {/* The pressed Overview button above names the panel; its head holds only the control that shuts it. */}
      <div className="ovHead">
        <button title={drawer ? "Close overview" : "Minimize overview"} onClick={close}>
          <PanelRight />
        </button>
      </div>
      <div className="scroll">
        <p className="ovSay">{sumUp({ thread, machine, changes, agents })}</p>
        {/* The branch with its whole change opens Changes; its first files sit under it, the rest behind Review all. */}
        <Section title="Environment">
          <Row
            icon={GitBranch}
            label={<span className="mono">{branch}</span>}
            value={
              add || del ? (
                <Stats add={add} del={del} />
              ) : (
                "Clean"
              )
            }
            onClick={() => open({ tool: "Changes" })}
          />
          {changes.slice(0, 3).map((c) => (
            <Row
              key={c.name}
              icon={FileCode2}
              label={c.name.split("/").at(-1)}
              value={<Stats {...c} />}
              onClick={() => open({ tool: "Changes", name: c.name })}
            />
          ))}
          {changes.length > 3 && (
            <Row
              icon={ChevronRight}
              label={"Review all " + changes.length}
              onClick={() => open({ tool: "Changes" })}
            />
          )}
          <Row icon={Monitor} label={machine} />
          {thread.pr_number && (
            <Row
              icon={toolIcons["Pull request"]}
              label={`#${thread.pr_number}`}
              value={thread.pr_state || "Open"}
              onClick={() => open({ tool: "Pull request" })}
            />
          )}
        </Section>
        {!!running.length && (
          <Section title="Output" count={running.length}>
            {running.map((r) => (
              <Row
                key={r.id}
                icon={r.server ? Globe : Terminal}
                label={<><span className="mono">{r.name}</span>{r.line && <span className="ovLast">{r.line}</span>}</>}
                onClick={r.go}
              />
            ))}
          </Section>
        )}
        {!!agents.length && (
          <Section title="Agents" count={live ? <><Figure value={live} /> running</> : <Figure value={agents.length} />}>
            {openSwarm && <Row icon={GitBranch} label="Open swarm" onClick={openSwarm} />}
            {(all ? order : order.slice(0, 4)).map((a) => {
              const state = agentState(a, pending);
              const Icon = stateIcon[state];
              return (
                <Row
                  key={a.id}
                  icon={Icon}
                  label={<>
                    {a.title && a.model ? <><span className="ovModel">{a.model}</span>{a.title}</> : a.title || a.model}
                    <MachineBadge name={a.machine_name} />
                  </>}
                  value={<span className={state.replace(" ", "")}>{state}</span>}
                  onClick={() => open({ tool: "Side thread", name: a.id })}
                />
              );
            })}
            {order.length > 4 && (
              <Row
                icon={ChevronRight}
                label={all ? "Show less" : "Show all " + order.length}
                onClick={() => more(!all)}
              />
            )}
          </Section>
        )}
        <Section title="Context">
          <UsageRow label="Window" percent={contextPercent(detail)} />
        </Section>
        {!!shown.length && (
          <Section title="Plan Usage" count={[nameOf(shown[0].provider), shown[0].account_label].filter(Boolean).join(" ")}>
            {shown.map((a) => (
              <div key={a.provider + "/" + a.account_id} className="usageAccount">
                {windowsOf(a).map((w) => <PlanWindow key={w.id || w.label} provider={a.provider} w={w} compact />)}
                {!windowsOf(a).length && <p className="muted">Reset since the last reading</p>}
              </div>
            ))}
          </Section>
        )}
      </div>
    </aside>
  );
}
export type News = { title: string; note: string; page: string; thread: string; kind: "ask" | "done" | "failed" | "message" };
// What moved between two reads of home out of the person's sight (`open`: the thread in front of them): a coding
// thread that stopped to ask, finished or failed, and a channel or Pilot with a message not yet seen.
// A thread asks when its status says so or a question waits on it, as its row reads it (main.tsx rowState).
const asking = (h: Home, t: { id: string; status: string }) =>
  t.status === "NeedsYou" || !!h.pending?.some((q) => String(q.item?.thread_id) === t.id);
export function news(was: Home, now: Home, open?: string | false, who: Record<string, string> = {}) {
  const out: News[] = [];
  for (const t of now.workbench.threads) {
    const b = was.workbench.threads.find((r) => r.id === t.id);
    const ask = asking(now, t), end = !ask && (t.status === "Done" || t.status === "Failed");
    if (b && t.id !== open && ((ask && !asking(was, b)) || (end && (b.status !== t.status || t.last_at_ms! > b.last_at_ms!))))
      out.push({
        title: ask ? "Needs you" : (who[t.id] || "Agent") + (t.status === "Done" ? " finished" : " failed"),
        note: t.title, page: "Thread", thread: t.id, kind: ask ? "ask" : t.status === "Done" ? "done" : "failed",
      });
  }
  const rooms = (h: Home) => [
    ...h.channels.map((c) => [`#${c.title}`, "Thread", c.id, c.last] as const),
    ...h.pilots.map((p) => [p.name, "Pilots", p.id, p.last] as const),
  ];
  // A message is new when it started later than the last one read: a reply's streamed rows and its fold keep its start.
  const before = new Map(rooms(was).map(([, , id, l]) => [id, l?.timestamp || 0]));
  for (const [title, page, id, l] of rooms(now))
    if (l?.unread && String(l.thread_id) !== open && l.timestamp > (before.get(id) ?? 0))
      out.push({ title, note: said(l), page, thread: String(l.thread_id), kind: "message" });
  return out;
}
// Asks that land within the notice gap of the last are one burst, counted by thread.
export type Burst = { at: number; threads: Set<string> };
export function gather(burst: Burst | undefined, thread: string, at: number): Burst {
  const threads = new Set(burst && at - burst.at < noticeGap ? burst.threads : []);
  threads.add(thread);
  return { at, threads };
}
export const askLine = (burst: Burst, title: string) =>
  burst.threads.size > 1 ? burst.threads.size + " threads need you" : "Needs you: " + title;
let asks: Burst | undefined;
// Each move `news` finds is an OS notification the main process raises only while the window is away. In the window
// only a person needed is a notice, with Open going straight to it: a finished or failed thread and a new message show
// on their own rows.
export function tell(was: Home, now: Home, open: string | false | undefined, who: Record<string, string>,
  go: (page: string, thread: string) => void) {
  for (const n of news(was, now, open, who)) {
    window.nova.notify?.(osNotice(n)).catch(() => {});
    if (n.kind !== "ask") continue;
    asks = gather(asks, n.thread, Date.now());
    notice.needsYou("needs-you", askLine(asks, n.note), () => go(n.page, n.thread));
  }
}
/** "Open <name>" for each of the person's other computers, in this computer's own window. */
function Computers({ Command, query, ranked, close }: {
  Command: typeof import("cmdk")["Command"];
  query: string;
  ranked: <T>(items: T[], query: string, words: (item: T) => string[]) => T[];
  close: () => void;
}) {
  const [known, set] = useState<KnownComputers["computers"]>([]);
  useEffect(() => {
    if (!window.nova.computer) rpc("computers.list", {}).then((r) => set(r.computers), () => {});
  }, []);
  const items = ranked(known, query, (c) => ["Open " + c.name]);
  if (!items.length) return null;
  return <Command.Group heading="Computers">
    {items.map((c) => (
      <Command.Item key={c.key} value={"computer " + c.key} onSelect={() => {
        close();
        void window.nova.openComputer?.(c.key);
      }}>
        <Monitor />
        <span className="truncate">Open {c.name}</span>
      </Command.Item>
    ))}
  </Command.Group>;
}
// Secondary dialogs and the command palette are never drawn at launch, so they ride the after-first-paint bench chunk.
export function Popups({
  popup, creating, setCreating, rename, archived, act, useProject, report, go, menu,
  palette, query, search, provider, active, home, rows, commands, files, ranked, messagePilot, command, open,
}: {
  popup: string;
  creating: boolean;
  setCreating: (v: boolean) => void;
  rename?: Home["workbench"]["threads"][number];
  archived: { data?: Array<{ id: number | string; title: string }>; error?: string };
  act: (t: Home["workbench"]["threads"][number], action: { Rename: string }) => Promise<void>;
  useProject: (path: string) => void;
  report: (msg: string) => void;
  go: (page: string, thread?: string) => void;
  menu: (next: string) => void;
  palette?: Pick<typeof import("cmdk"), "Command">;
  query: string;
  search: (q: string) => void;
  provider?: { name: string };
  active?: { plan?: string; name?: string };
  home: Home;
  rows: Home["workbench"]["threads"];
  commands: string[];
  files: { data?: string[] };
  ranked: <T>(items: T[], query: string, words: (item: T) => string[]) => T[];
  messagePilot: (id: string) => void;
  command: (name: string) => void;
  open: (p: { tool: Panel["tool"]; name?: string }) => void;
}) {
  if (["Archive", "Rename", "Clone", "New local"].includes(popup)) {
    return (
      <div className="mask" onMouseDown={(e) => {
        if (!creating && e.target === e.currentTarget) menu("");
      }}>
        <form className="dialog enter" role="dialog" aria-label={popup}
          onSubmit={async (e) => {
            e.preventDefault();
            const value = String(new FormData(e.currentTarget).get("value") || "").trim();
            if (!value || creating) return;
            if (popup === "Rename" && rename) {
              await act(rename, { Rename: value });
              menu("");
              return;
            }
            setCreating(true);
            try {
              const parent = await window.nova.folder(false);
              if (!parent) return;
              const result = popup === "Clone"
                ? await call("project_clone", { source: value, parent })
                : await call("project_create", { name: value, parent });
              const path: string = result.path;
              await call("project", { path, name: path.split(/[\\/]/).at(-1) });
              useProject(path);
              if (result.note) report(result.note);
            } finally {
              setCreating(false);
            }
          }}>
          <div className="line">
            <h2>{popup === "Archive" ? "Archived threads" : popup}</h2>
            <button type="button" title="Close" disabled={creating} onClick={() => menu("")}><X /></button>
          </div>
          {popup === "Archive" ? (
            <>
              {archived.error || (archived.data?.length === 0 && <p>No archived threads</p>)}
              {archived.data?.map((t) => (
                <div key={t.id} className="line">
                  <span className="truncate">{t.title}</span>
                  <button type="button" onClick={async () => {
                    await call("restore_thread", { thread: t.id });
                    go("Thread", String(t.id));
                  }}>Restore</button>
                </div>
              ))}
            </>
          ) : (
            <>
              <label>
                {popup === "Clone" ? "Repository URL" : popup === "Rename" ? "Thread name" : "Project name"}
                <input name="value" required autoFocus pattern={".*\\S.*"} disabled={creating}
                  defaultValue={popup === "Rename" ? rename?.title : ""}
                  onFocus={(e) => e.target.select()} />
              </label>
              <button className="primary ml-auto" disabled={creating}>
                {popup === "Rename" ? "Save" : creating ? "Creating…" : "Choose parent folder…"}
              </button>
            </>
          )}
        </form>
      </div>
    );
  }
  if (popup === "Search" && palette) {
    const { Command } = palette;
    const group = (heading: string, items: React.ReactNode[]) =>
      items.length > 0 && <Command.Group heading={heading}>{items}</Command.Group>;
    return (
      <div className="mask" onMouseDown={(e) => {
        if (e.target === e.currentTarget) menu("");
      }}>
        <Command className="dialog search enter" label="Looking Glass" shouldFilter={false} loop>
          <Command.Input placeholder="Search threads, files and commands" autoFocus value={query} onValueChange={search} />
          <p>
            {provider?.name} / {active?.plan || active?.name || "CLI account"}
          </p>
          <Command.List>
            <Command.Empty>Nothing matches</Command.Empty>
            {group("Pilots", ranked(home.pilots, query, (p) => [p.name, p.role || ""]).map((p) => (
              <Command.Item key={p.id} value={"pilot " + p.id} onSelect={() => messagePilot(p.id)}>
                <Bot id={p.id} />
                {p.name}
              </Command.Item>
            )))}
            {group("Threads", ranked(rows, query, (t) => [t.title, t.workspace]).slice(0, 50).map((t) => (
              <Command.Item key={t.id} value={"thread " + t.id} onSelect={() => go("Thread", t.id)}>
                <MessageSquare />
                <span className="truncate">{t.title}</span>
              </Command.Item>
            )))}
            <Computers Command={Command} query={query} ranked={ranked} close={() => menu("")} />
            {group("Commands", ranked(commands, query, (c) => [c]).map((t) => (
              <Command.Item key={t} value={"command " + t} onSelect={() => command(t)}>
                <ChevronRight />
                {t}
              </Command.Item>
            )))}
            {group("Files", ranked(files.data || [], query, (f) => [f.split("/").at(-1)!, f]).slice(0, 40).map((name) => (
              <Command.Item key={name} value={"file " + name} onSelect={() => {
                open({ tool: "Files", name });
                menu("");
              }}>
                <FileCode2 />
                <span className="truncate">{name}</span>
              </Command.Item>
            )))}
          </Command.List>
        </Command>
      </div>
    );
  }
  return null;
}
