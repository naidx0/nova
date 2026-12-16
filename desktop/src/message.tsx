import { Component, Suspense, createContext, lazy, memo, useContext, useMemo, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { Data, TurnArtifact } from "./api";
import { inlineWidget, reasons, type InlineV1 } from "./inline_ui";
import {
  AlertCircle,
  Artifact,
  Brain,
  CheckCircle,
  Clock,
  Dots,
  Wave,
  Ring,
  Ping,
  Shimmer,
  ChevronRight,
  FileCode2,
  FolderOpen,
  Globe,
  MessageSquare,
  ImageGlyph,
  Search,
  Sliders,
  SquarePen,
  Terminal,
  X,
} from "./icons";
export const shortCount = (n: number) =>
  new Intl.NumberFormat("en-US", {
    notation: "compact",
    maximumFractionDigits: 1,
  }).format(n);
export function title(input: string) {
  const head = input
    .trim()
    .replace(/^(?:please |can you |could you )+/i, "")
    .split(/[.!?\n]/)[0]
    .replace(/[*#`]/g, "")
    .trim();
  const words = head.slice(0, 55).split(/\s+/);
  if (head.length > 55 && words.length > 1) words.pop();
  const t =
    words
      .slice(0, 9)
      .join(" ")
      .replace(/ (and|the|a|or|with|to|for|in)$/i, "") || "New thread";
  return t[0].toUpperCase() + t.slice(1);
}
// The window's one toaster (sonner): Settle and Archive with Undo, copies, limit hits and a Pilot that finished. It
// loads after the first paint; a notice raised before it is up waits for it, so none is lost.
let sonner: Pick<typeof import("sonner"), "Toaster" | "toast"> | undefined;
let up = () => {};
const mounted = new Promise<void>((resolve) => (up = resolve));
export const loadToasts = () => import("sonner").then(({ Toaster, toast }) => (sonner = { Toaster, toast }));
export type Toast = typeof import("sonner").toast;
export function notify(show: (toast: Toast) => void) {
  void Promise.all([loadToasts(), mounted]).then(() => show(sonner!.toast));
}
// How long a notice stays: two seconds and a quarter-second a word, at most fifteen.
export const toastTime = (...text: (string | undefined)[]) =>
  Math.min(15000, 2000 + 240 * text.join(" ").trim().split(/\s+/).filter(Boolean).length);
// At most three notices stack, the newest in front; one under the pointer holds the whole stack.
export function Toasts({ theme }: { theme: "light" | "dark" }) {
  const [ready, set] = useState(!!sonner);
  useEffect(() => {
    if (!ready) void loadToasts().then(() => set(true));
    else up();
  }, [ready]);
  if (!sonner) return null;
  return (
    <sonner.Toaster theme={theme} position="bottom-right" visibleToasts={3} gap={14} offset={{ right: 20, bottom: 124 }}
      icons={{ success: <CheckCircle />, info: <AlertCircle />, warning: <AlertCircle />, error: <AlertCircle />, loading: <Ring /> }}
      toastOptions={{
        unstyled: true,
        classNames: {
          toast: "toast", content: "toastBody", title: "toastTitle", description: "toastNote",
          actionButton: "toastAction", cancelButton: "toastAction", icon: "toastIcon",
        },
      }} />
  );
}
// A web link in a reply opens in the app's Browser tool: the window itself never navigates.
export const Follow = createContext<(url: string) => void>(() => {});
// The open project's files, so inline code in a message that names one of them opens it in Files.
export type ProjectFileList = { list: string[]; open: (path: string, line?: number) => void };
export const ProjectFiles = createContext<ProjectFileList | null>(null);
const nearby = /^(?:localhost|127(?:\.\d{1,3}){3}|0\.0\.0\.0|\[::1\]|(?:\d{1,3}\.){3}\d{1,3}|[\w-]+\.(?:local|localhost))(?::\d+)?(?:[/?#]|$)/i;
// What a person types in the address bar, as the page to load: a bare port or a machine on this network is plain
// HTTP, anything else HTTPS. A typed scheme is kept.
export function browserUrl(input: string) {
  const text = input.trim();
  if (!text || /^https?:\/\//i.test(text)) return text;
  if (/^:?\d{2,5}(?:[/?#]|$)/.test(text)) return "http://localhost" + (text[0] === ":" ? "" : ":") + text;
  return (nearby.test(text) ? "http://" : "https://") + text;
}
// The file a step read, as a URL the window may show. A network share is never fetched.
export function fileUrl(path: string, root?: string) {
  const own = (p: string) => p.replace(/\\/g, "/");
  const p = own(path.trim());
  const full = /^[a-z]:\//i.test(p) || /^\/(?!\/)/.test(p) ? p
    : root && !p.startsWith("//") ? own(root).replace(/\/$/, "") + "/" + p : "";
  if (!full || full.startsWith("//")) return;
  return "file://" + (full.startsWith("/") ? "" : "/") + encodeURI(full).replace(/[?#]/g, encodeURIComponent);
}
const picture = /\.(?:png|jpe?g|webp|gif)$/i;
// The open thread when another computer runs it: what its turns made comes from there (`thread_file`), never from a
// file of the same name on this computer. `online`: that computer is linked now.
export type ThreadHost = { thread: string; online: boolean };
export const Host = createContext<ThreadHost | null | undefined>(null);
// At the top of a thread another computer runs while that computer cannot be reached: what it shows may be behind.
export function OfflineBanner({ host }: { host?: ThreadHost | null }) {
  if (!host || host.online) return null;
  return (
    <div className="hostOffline" role="status">
      <b>Host computer offline</b>
      <span>This thread runs on another computer. It shows here again once that computer is back.</span>
    </div>
  );
}
// A picture pasted into a prompt as the composer writes it (`images.ts`): `@path`, or `@"path"` when the path has a
// space, the file named `<time>-<id>.<type>` in the attachments folder, its path absolute (`/`, `C:\` or `\\server`) as
// the engine requires. Any other mention stays in the words.
const pastedRef = /(^|\s)@("(?:[^"\\]|\\.)*"|\S+)/g;
const pastedName = /^(?:\/|[A-Za-z]:[\\/]|\\\\)(?:.*[\\/])?\d{13}-[a-f0-9]{24}\.(?:png|jpg|gif|webp)$/;
export function pastedPictures(text: string) {
  const paths: string[] = [];
  const rest = text.replace(pastedRef, (all, lead: string, token: string) => {
    let path = token;
    if (token.startsWith('"')) {
      try {
        path = JSON.parse(token);
      } catch {
        return all;
      }
    }
    if (!pastedName.test(path)) return all;
    paths.push(path);
    return lead;
  });
  return { text: paths.length ? rest.trim() : text, paths };
}
// The Markdown renderer is the largest part of a reply and no reply is drawn at launch, so it loads after the first
// paint. A reply that arrives before it has loaded shows as plain text for that frame.
let markdown: typeof import("./markdown") | undefined;
export const loadMarkdown = () => import("./markdown").then((m) => (markdown = m));
// An inline visual's renderer, its frame and its fonts load the first time a reply has one.
const GenUi = lazy(() => import("./genui"));
// The reserved slot a visual stands in while its fence is still arriving or its renderer is loading.
export function Pending() {
  return (
    <div className="genui pending" role="status" aria-label="Building visual">
      <div className="genuiHead">
        <Shimmer text="Building visual" className="genuiTitle" />
      </div>
      <div className="genuiSkeleton" aria-hidden>
        <i />
        <i />
        <i />
      </div>
    </div>
  );
}
// What a visual is when it cannot be drawn: its title, why, and its source as text.
export function Unshown({ data, reason }: { data: InlineV1; reason: string }) {
  return (
    <div className="genui" data-state="failed">
      <div className="genuiHead">
        <span className="genuiTitle truncate">{data.title}</span>
      </div>
      <p className="genuiReason" role="status">{reason}</p>
      <pre className="genuiSource">{data.html}</pre>
    </div>
  );
}
class Boundary extends Component<{ data: InlineV1; children: React.ReactNode }, { failed: boolean }> {
  state = { failed: false };
  static getDerivedStateFromError() {
    return { failed: true };
  }
  render() {
    return this.state.failed ? <Unshown data={this.props.data} reason={reasons.frame} /> : this.props.children;
  }
}
export function Visual({ data }: { data: InlineV1 }) {
  return (
    <Boundary data={data}>
      <Suspense fallback={<Pending />}>
        <GenUi data={data} />
      </Suspense>
    </Boundary>
  );
}
// A Pilot or channel reply carries who wrote it; the caller supplies the face. Only an agent's own reply in the
// transcript draws its visuals (`inline`); a prompt, a step's narration or a preview shows a visual fence as code.
export const Message = memo(function Message({
  text,
  user,
  streaming = false,
  inline = false,
  author,
  face,
  thread,
}: {
  text: string;
  user: boolean;
  streaming?: boolean;
  inline?: boolean;
  author?: string;
  face?: React.ReactNode;
  // A prompt's thread: its pasted pictures are read from where that thread runs.
  thread?: string;
}) {
  const [more, set] = useState(false);
  const [, loaded] = useState(!!markdown);
  const pasted = useMemo(() => (user && thread ? pastedPictures(text) : { text, paths: [] }), [user, thread, text]);
  useEffect(() => {
    if ((!user || pasted.paths.length) && !markdown) void loadMarkdown().then(() => loaded(true));
  }, [user, pasted.paths.length]);
  if (user) {
    text = pasted.text;
    const Pasted = markdown?.PastedPicture;
    // A long prompt keeps every word: closed, it stops at six lines and its last two fade out (theme.css).
    const long = text.length > 700 || text.split("\n").length > 10;
    return (
      <div className="prompt" data-fold={long ? (more ? "open" : "closed") : undefined}>
        {text && <div className="promptText">{text}</div>}
        {/* Read from where the thread runs; it comes with the Markdown renderer, loaded after first paint. */}
        {thread && Pasted && pasted.paths.map((path) => <Pasted key={path} thread={thread} path={path} />)}
        {long && (
          <button onClick={() => set(!more)}>
            Show {more ? "less" : "more"}
          </button>
        )}
      </div>
    );
  }
  return (
    <>
      {author && (
        <div className="author">
          {face}
          <span className="truncate">{author}</span>
        </div>
      )}
      <article className={streaming ? "streaming" : undefined}>
        {markdown ? (
          <markdown.default text={text} inline={inline} streaming={streaming} />
        ) : (
          <p className="whitespace-pre-wrap">{text}</p>
        )}
      </article>
    </>
  );
});
export const duration = (n: number) =>
  n >= 3600
    ? Math.floor(n / 3600) + "h " + Math.floor((n % 3600) / 60) + "m"
    : n >= 60
      ? Math.floor(n / 60) + "m " + (n % 60) + "s"
      : n + "s";
export type StepKind = "read" | "search" | "edit" | "run" | "web" | "tool" | "agent" | "wait" | "think";
export type Step = {
  kind: StepKind;
  verb: string;
  now: string;
  what: string;
  more: string;
  text: string;
  n?: number;
  // The step failed, or was declined or stopped: it never folds, and says so.
  failed?: boolean;
  // Of a repeated step's runs, how many failed.
  failures?: number;
  // Words the agent said between its steps, read in the log as written.
  said?: boolean;
};
// A step as the transcript hands it over: its stored text, whether the agent reported it failed, and whether it is
// words the agent said on the way.
// `kind` is the step event's own kind: a row the agent ran as a step is a step, never prose, whatever its label says.
export type StepInput = string | { text: string; failed?: boolean; said?: boolean; kind?: string };
// Drivers write a step as "Label  target  detail" with a past-tense label; the
// first word names the glyph and the present tense the live line says.
const verbs: Record<string, [StepKind, string]> = {
  Read: ["read", "Reading"],
  Opened: ["read", "Opening"],
  Viewed: ["read", "Viewing"],
  Looked: ["read", "Looking"],
  Listed: ["read", "Listing"],
  Checked: ["read", "Checking"],
  Searched: ["search", "Searching"],
  Found: ["search", "Finding"],
  Explored: ["search", "Exploring"],
  Edited: ["edit", "Editing"],
  Wrote: ["edit", "Writing"],
  Created: ["edit", "Creating"],
  Deleted: ["edit", "Deleting"],
  Renamed: ["edit", "Renaming"],
  Moved: ["edit", "Moving"],
  Drew: ["edit", "Drawing"],
  Ran: ["run", "Running"],
  Run: ["run", "Running"],
  Stopped: ["run", "Stopping"],
  Fetched: ["web", "Fetching"],
  Browsed: ["web", "Browsing"],
  Used: ["tool", "Using"],
  Called: ["tool", "Calling"],
  Updated: ["tool", "Updating"],
  Sent: ["tool", "Sending"],
  Published: ["tool", "Publishing"],
  Showed: ["tool", "Showing"],
  Replied: ["tool", "Replying"],
  Proposed: ["tool", "Proposing"],
  Entered: ["tool", "Entering"],
  Left: ["tool", "Leaving"],
  Watched: ["tool", "Watching"],
  Waited: ["wait", "Waiting"],
  Started: ["tool", "Starting"],
  Delegated: ["agent", "Delegating"],
  Messaged: ["tool", "Messaging"],
  Posted: ["tool", "Posting"],
  Asked: ["tool", "Asking"],
  Remembered: ["tool", "Remembering"],
  Changed: ["tool", "Changing"],
  Set: ["tool", "Setting"],
  Archived: ["tool", "Archiving"],
  Took: ["tool", "Taking"],
  Clicked: ["tool", "Clicking"],
  Typed: ["tool", "Typing"],
  Pressed: ["tool", "Pressing"],
  Scrolled: ["tool", "Scrolling"],
};
// Steps that hand work to another thread or subagent, in the words the drivers write them (crates/core/src/event.rs).
const handoff = /^(Delegated\b|Started a (thread|subagent)\b|Opened a sub-thread\b|Messaged a thread\b)/;
export const glyphs: Record<StepKind, React.ComponentType> = {
  read: FileCode2,
  search: Search,
  edit: SquarePen,
  run: Terminal,
  web: Globe,
  tool: Sliders,
  agent: MessageSquare,
  wait: Clock,
  think: Brain,
};
// Prose that happens to open with a verb is a thought: labels are short and unpunctuated.
export function parseStep(row: string): Step {
  const parts = row.split(/ {2,}/);
  const label = parts[0].trim();
  const word = label.split(" ")[0];
  const hit = verbs[word];
  if (!hit || label.length > 48 || /[.:;!?,]$/.test(label))
    return { kind: "think", verb: "Thought", now: "Thinking", what: "", more: "", text: row };
  return {
    kind: /\bweb\b/.test(label) ? "web" : handoff.test(label) ? "agent" : hit[0],
    verb: label,
    now: hit[1] + label.slice(word.length),
    what: parts[1]?.trim() ?? "",
    more: parts.slice(2).join("  ").trim(),
    text: row,
  };
}
// The event kinds the drivers send, as the log draws them.
const eventKinds: Record<string, StepKind> = {
  read: "read", search: "search", edit: "edit", term: "run", web: "web", tool: "tool", computer: "tool",
};
// A step event whose label no verb above knows still reads as a step of its kind: label, target and detail.
function asStep(text: string, kind?: string): Step {
  const step = parseStep(text);
  if (step.kind !== "think" || !kind || kind === "think") return step;
  const [label, what = "", ...more] = text.split(/ {2,}/);
  return { kind: eventKinds[kind] ?? "tool", verb: label.trim(), now: label.trim(), what: what.trim(), more: more.join("  ").trim(), text };
}
// Control lines an agent writes for its host app, such as `::browser-complete{title="..."}`: never words for the person.
const directive = /^[ \t]*::[a-z][\w-]*\{[^}\n]*\}[ \t]*(?:\r?\n|$)/gm;
export const withoutDirectives = (text: string) => text.replace(directive, "");
const toStep = (row: StepInput): Step => {
  if (typeof row === "string") return parseStep(row);
  if (row.said)
    return { kind: "think", verb: "Said", now: "Writing", what: "", more: "", text: withoutDirectives(row.text), said: true };
  const step = asStep(row.text, row.kind);
  return row.failed ? { ...step, failed: true, failures: 1 } : step;
};
// The kind a stored step event says it is.
const eventKind = (row: Data): string | undefined => {
  if (row.kind !== "step") return undefined;
  try {
    const kind = JSON.parse(row.body)?.kind;
    return typeof kind === "string" ? kind : undefined;
  } catch {
    return undefined;
  }
};
const rowStep = (row: Data) => asStep(storedText(row), eventKind(row));
// A failed tool call, an error, or a call the person declined: the row a transcript must never fold away.
const failedRow = (row: Data) => {
  if (row.kind === "error") return true;
  try {
    return JSON.parse(row.body)?.status === "failed";
  } catch {
    return false;
  }
};
const work = (m: Data) => m.role !== "user" && ["step", "thinking", "error"].includes(m.kind);
// The steps of one turn, as Steps takes them: each tool call once, at its latest state.
export const stepRows = (turn: Data[]): StepInput[] =>
  mergeSteps(turn.filter(work))
    .map((m) => ({ text: storedText(m), failed: failedRow(m), kind: eventKind(m) }))
    .filter((r) => r.text);
// The same step over and over is one row with a count, and says how many of its runs failed; thoughts in a row read
// as one.
export function group(steps: Step[]) {
  const out: Step[] = [];
  for (const s of steps) {
    const p = out.at(-1);
    if (p && s.kind === "think" && p.kind === "think" && !s.failed && !p.failed && !s.said && !p.said)
      p.text += "\n\n" + s.text;
    else if (p && s.kind !== "think" && p.kind === s.kind && p.verb === s.verb && p.what === s.what) {
      p.n = (p.n ?? 1) + 1;
      p.more = s.more || p.more;
      p.failures = (p.failures ?? 0) + (s.failed ? 1 : 0) || undefined;
      p.failed = p.failed || s.failed;
    } else out.push({ ...s });
  }
  return out;
}
// Only looking folds: reads, searches and fetches change nothing, so two or more in a row read as one line that
// opens to them. Edits, commands, tool calls, thoughts and anything that failed always keep a line of their own.
const looks = (s: Step) => !s.failed && (s.kind === "read" || s.kind === "search" || s.kind === "web");
type Batch = { kind: StepKind; steps: Step[] };
type Item = Step | Batch;
export function batch(steps: Step[]): Item[] {
  const out: Item[] = [];
  for (let i = 0; i < steps.length; ) {
    let j = i;
    while (j < steps.length && looks(steps[j])) j++;
    if (j - i >= 2) {
      out.push({ kind: steps[i].kind, steps: steps.slice(i, j) });
      i = j;
    } else out.push(steps[i++]);
  }
  return out;
}
const counts: [StepKind, (n: number) => string][] = [
  ["read", (n) => `read ${n} ${n === 1 ? "file" : "files"}`],
  ["search", (n) => (n === 1 ? "searched once" : `searched ${n} times`)],
  ["edit", (n) => `edited ${n} ${n === 1 ? "file" : "files"}`],
  ["run", (n) => `ran ${n} ${n === 1 ? "command" : "commands"}`],
  ["web", (n) => `browsed ${n} ${n === 1 ? "page" : "pages"}`],
  ["tool", (n) => `used ${n} ${n === 1 ? "tool" : "tools"}`],
];
// What a folded run of looking did, every count printed: "Read 4 files and searched 2 times".
export function looked(steps: Step[]) {
  const said = counts
    .map(([kind, say]) => [steps.filter((s) => s.kind === kind).reduce((n, s) => n + (s.n ?? 1), 0), say] as const)
    .filter(([n]) => n > 0)
    .map(([n, say]) => say(n));
  const line = said.length > 1 ? said.slice(0, -1).join(", ") + " and " + said.at(-1) : said[0] ?? "";
  return line && line[0].toUpperCase() + line.slice(1);
}
export function tally(steps: Step[]) {
  const said = counts
    .map(([kind, say]) => [steps.filter((s) => s.kind === kind).length, say] as const)
    .filter(([n]) => n > 0)
    .slice(0, 3)
    .map(([n, say]) => say(n))
    .join(", ");
  return said && said[0].toUpperCase() + said.slice(1);
}
// One timer per live line, a tick a second; the base resets when a new row lands.
function useClock(on: boolean, base: number) {
  const [extra, set] = useState(0);
  useEffect(() => {
    set(0);
    if (!on) return;
    let id = setTimeout(function tick() {
      set((n) => n + 1);
      id = setTimeout(tick, 1000);
    }, 1000);
    return () => clearTimeout(id);
  }, [on, base]);
  return base + extra;
}
function Diff({ more }: { more: string }) {
  const m = /^\+(\d+) -(\d+)$/.exec(more);
  if (!m) return <span className="truncate">{more}</span>;
  return (
    <span className="num">
      <span className="green">+{m[1]}</span> <span className="red">−{m[2]}</span>
    </span>
  );
}
function Thought({ text }: { text: string }) {
  const [open, set] = useState(false);
  return (
    <div className="thought">
      <button type="button" className="step" data-kind="think" aria-expanded={open} onClick={() => set(!open)}>
        <Brain />
        <span className="verb">Thought</span>
        {!open && <span className="what truncate">{text.split("\n")[0]}</span>}
        <ChevronRight className="caret" />
      </button>
      {/* The paragraph sits in a bare box: a closed fold's row would count its padding. */}
      <div className="fold" data-open={open} inert={!open}>
        <div>
          <p>{text.trim()}</p>
        </div>
      </div>
    </div>
  );
}
// A picture a step read shows under it. One that will not load (moved, or not allowed) shows nothing.
function Picture({ src }: { src: string }) {
  const [failed, fail] = useState(false);
  if (failed) return null;
  return <img className="stepPicture" src={src} alt="" loading="lazy" decoding="async" onError={() => fail(true)} />;
}
function Row({ step, clock, root }: { step: Step; clock?: number; root?: string }) {
  const host = useContext(Host);
  const now = clock !== undefined;
  if (step.said) return <div className="said"><Message user={false} text={step.text} /></div>;
  if (step.kind === "think" && !now && !step.failed) return <Thought text={step.text} />;
  const Glyph = !now ? glyphs[step.kind]
    : step.kind === "think" ? Wave
    : step.kind === "search" || step.now.startsWith("Searching") ? Dots
    : step.kind === "wait" ? Ping
    : Ring;
  // A live thought streams under its line instead of repeating its first words beside it.
  const what = step.kind === "think" ? (now ? "" : step.text.split("\n")[0]) : step.what;
  const shot = step.kind === "read" && picture.test(step.what) && step.what;
  const src = shot && !host && fileUrl(shot, root);
  return (
    <>
      <div className={now ? "step now" : "step"} data-kind={step.kind} data-failed={step.failed || undefined}>
        <Glyph />
        {now ? <Shimmer className="verb" text={step.now} />
          : <span className="verb">{step.failed && step.kind === "think" ? "Failed" : step.verb}</span>}
        {what && (
          <span className="what truncate" title={what}>
            {what}
          </span>
        )}
        <span className="aside">
          {(step.n ?? 1) > 1 && <em>{step.n} times</em>}
          {(step.n ?? 1) > 1 && !!step.failures && <em className="bad">{step.failures} failed</em>}
          {step.more && <Diff more={step.more} />}
          {clock !== undefined && <span className="num">{duration(clock)}</span>}
        </span>
      </div>
      {now && step.kind === "think" && step.text && (
        <p className="liveThought">{step.text.slice(-2400)}</p>
      )}
      {src && <Picture key={src} src={src} />}
      {/* Read from the computer that runs the thread; it comes with the Markdown renderer, loaded after first paint. */}
      {shot && host && markdown && <markdown.HostPicture host={host} path={shot} />}
    </>
  );
}
function Stack({ item, root }: { item: Batch; root?: string }) {
  const [open, set] = useState(false);
  const Glyph = glyphs[item.steps.every((s) => s.kind === item.kind) ? item.kind : "search"];
  return (
    <div className="stack">
      <button type="button" className="step" data-kind={item.kind} aria-expanded={open} onClick={() => set(!open)}>
        <Glyph />
        <span className="verb">{looked(item.steps)}</span>
        <span className="what truncate">{item.steps.at(-1)!.what}</span>
        <ChevronRight className="caret" />
      </button>
      <div className="fold" data-open={open} inert={!open}>
        <div className="stepList">
          {open && item.steps.map((s, i) => <Row key={i} step={s} root={root} />)}
        </div>
      </div>
    </div>
  );
}
const item = (s: Item, i: number, root?: string) =>
  "steps" in s ? <Stack key={i} item={s} root={root} /> : <Row key={i} step={s} root={root} />;
// Past this many lines a list draws only the ones in view (a turn's steps, the Traces timeline), so thousands of
// lines scroll as lightly as a few. The virtualizer is not needed at launch, so it loads the first time a long list
// shows; until then the first lines draw plainly.
export const VIRTUAL_AFTER = 80;
let virtual: Pick<typeof import("@tanstack/react-virtual"), "useVirtualizer"> | undefined;
export const loadVirtual = () => import("@tanstack/react-virtual").then(({ useVirtualizer }) => (virtual = { useVirtualizer }));
type Long<T> = { items: T[]; draw: (item: T, i: number) => React.ReactNode; size: number; className: string };
export function LongList<T>(props: Long<T>) {
  const [ready, set] = useState(!!virtual);
  useEffect(() => {
    if (!ready) void loadVirtual().then(() => set(true));
  }, [ready]);
  return ready ? <InView {...props} />
    : <div className={props.className}>{props.items.slice(0, VIRTUAL_AFTER).map(props.draw)}</div>;
}
// The lines in view of the pane that scrolls them, and a few either side. The list keeps its full height, so the
// scrollbar and everything below it stay where they would be.
function InView<T>({ items, draw, size, className }: Long<T>) {
  const host = useRef<HTMLDivElement>(null);
  const [scroller, find] = useState<HTMLElement | null>(null);
  const [offset, place] = useState(0);
  useLayoutEffect(() => {
    const list = host.current!;
    const pane = list.closest<HTMLElement>(".scroll");
    find(pane);
    if (!pane) return;
    const measure = () => place(list.getBoundingClientRect().top - pane.getBoundingClientRect().top + pane.scrollTop);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(pane.firstElementChild ?? pane);
    return () => observer.disconnect();
  }, []);
  const rows = virtual!.useVirtualizer({
    count: items.length,
    getScrollElement: () => scroller,
    estimateSize: () => size,
    overscan: 12,
    scrollMargin: offset,
  });
  return (
    <div ref={host} className={className + " longList"} style={{ "--total": rows.getTotalSize() + "px" } as React.CSSProperties}>
      {rows.getVirtualItems().map((row) => (
        <div key={row.key} ref={rows.measureElement} data-index={row.index} className="longRow"
          style={{ "--at": row.start - offset + "px" } as React.CSSProperties}>
          {draw(items[row.index], row.index)}
        </div>
      ))}
    </div>
  );
}
function List({ steps, root }: { steps: Step[]; root?: string }) {
  const items = batch(steps);
  return items.length > VIRTUAL_AFTER
    ? <LongList items={items} draw={(s, i) => item(s, i, root)} size={26} className="stepList" />
    : <div className="stepList">{items.map((s, i) => item(s, i, root))}</div>;
}
// What a finished turn's log opens to: every step, thought and word said on the way, in order.
export const Log = ({ rows, root }: { rows: StepInput[]; root?: string }) => (
  <List steps={group(rows.map(toStep))} root={root} />
);
const thinking: Step = { kind: "think", verb: "Thought", now: "Thinking", what: "", more: "", text: "" };
// Live: earlier steps fold under a count, the last one stays, then the one line happening now.
// Done: one line, how long and what it did; it opens to every step. Folds stay mounted
// once opened so closing animates instead of vanishing.
export function Steps({ rows, seconds, active, hideThinking, root, waiting }: {
  rows: StepInput[];
  seconds: number;
  active?: boolean;
  hideThinking?: boolean;
  // While the turn waits on its subagents, this line stands where the step happening now would.
  waiting?: React.ReactNode;
  // The project folder a step's relative path is in.
  root?: string;
}) {
  const [open, set] = useState(false);
  const [seen, see] = useState(false);
  const clock = useClock(!!active && !hideThinking, seconds);
  if (hideThinking || (!rows.length && !active)) return null;
  const parsed = rows.map(toStep);
  const steps = group(parsed);
  const toggle = (
    label: React.ReactNode,
    aside?: string,
  ) => (
    <button
      type="button"
      className="head"
      aria-expanded={open}
      onClick={() => {
        see(true);
        set(!open);
      }}
    >
      <ChevronRight className="caret" />
      <span>{label}</span>
      {aside && <span className="tally truncate">{aside}</span>}
    </button>
  );
  const fold = (list: Step[]) => (
    <div className="fold" data-open={open} inert={!open}>
      {seen ? <List steps={list} root={root} /> : <div className="stepList" />}
    </div>
  );
  if (active) {
    const live = steps.at(-1) ?? thinking;
    const done = steps.slice(0, -1);
    const older = done.slice(0, -1);
    return (
      <div className="steps live" aria-live="polite">
        {!!older.length && (
          <>
            {toggle(`${older.length} ${older.length === 1 ? "step" : "steps"}`)}
            {fold(older)}
          </>
        )}
        {done.slice(-1).map((s) => <Row key={older.length} step={s} root={root} />)}
        {waiting ?? <Row key="now" step={live} clock={clock} root={root} />}
      </div>
    );
  }
  return (
    <div className="steps">
      {toggle(seconds > 0 ? "Worked for " + duration(seconds) : "Steps", tally(parsed))}
      {fold(steps)}
    </div>
  );
}

// One chip per page or doc a turn made: a file it wrote again is its newest version, in the place of its first. A
// code file it edited makes none: Files changed lists it. A published SVG, CSV or JSON (a page of blocks) is stored
// as code with no path, and a drawn .svg file as code with its path: each still makes one.
const PICTURE = /\.(svg|png|jpe?g|gif|webp|avif)$/i;
const editedCode = (a: TurnArtifact) => a.kind === "code" && !!a.path && !PICTURE.test(a.path);
const artifactKey = (a: TurnArtifact) => (a.path || a.title).trim().toLowerCase();
export function artifactsByTurn(items: TurnArtifact[]) {
  const turns = new Map<number, TurnArtifact[]>();
  for (const item of items) {
    if (item.turn_id == null || editedCode(item)) continue;
    const group = turns.get(item.turn_id) ?? [];
    const at = group.findIndex((a) => artifactKey(a) === artifactKey(item));
    if (at < 0) group.push(item);
    else if (item.id > group[at].id) group[at] = item;
    turns.set(item.turn_id, group);
  }
  return turns;
}
// A chip says its file's type. A written file is titled by its stem, so it shows its file name; a published one (no
// path) with a bare name takes its kind's suffix once. A title in words, a page of blocks and a folder stay as they are.
const SUFFIX: Record<string, string> = { html: ".html", markdown: ".md", svg: ".svg", csv: ".csv", json: ".json" };
const HAS_SUFFIX = /\.[a-z][a-z0-9]{0,7}$/i;
const fileName = (a: TurnArtifact) => a.path.split(/[\\/]/).filter(Boolean).at(-1) ?? "";
function launcherTitle(a: TurnArtifact) {
  const title = a.title.trim();
  const file = fileName(a);
  if (artifactGlyph(a) === FolderOpen || !file) {
    const suffix = a.path ? "" : (SUFFIX[a.language || ""] ?? SUFFIX[a.kind] ?? "");
    return !title || !suffix || /\s/.test(title) || HAS_SUFFIX.test(title) ? title || file : title + suffix;
  }
  const stem = file.replace(HAS_SUFFIX, "");
  return !title || title.toLowerCase() === stem.toLowerCase() ? file : title;
}
// Two files of one turn that share a title say their file names instead.
export function chipLabel(a: TurnArtifact, turn: TurnArtifact[]) {
  const label = launcherTitle(a);
  const shared = turn.some((b) => b !== a && launcherTitle(b) === label);
  return shared && a.path ? fileName(a) : label;
}
// A launcher's glyph says what opening it shows: a folder, a web page, a picture or drawing, code, else a document.
const CODE = /\.(m?[jt]sx?|rs|py|json|css|go|rb|java|kt|swift|c|h|cpp|sh|toml|ya?ml|diff|patch)$/i;
export function artifactGlyph(a: TurnArtifact) {
  const kinds = [a.kind, a.language].map((k) => (k || "").toLowerCase());
  const is = (...names: string[]) => names.some((n) => kinds.includes(n));
  const path = a.path || "";
  if (is("folder", "dir", "directory") || /[\\/]$/.test(path)) return FolderOpen;
  if (is("html", "htm", "page") || /\.html?$/i.test(path)) return Globe;
  if (is("svg", "image", "drawing", "diagram", "canvas") || PICTURE.test(path)) return ImageGlyph;
  // Published data (no path): JSON is a page of blocks, CSV a table, both read as a document.
  if (a.kind === "code" && !path && is("json", "csv")) return Artifact;
  // A language names code by its extension (json, ts, rs) or its name.
  if (is("code", "diff", "patch", "javascript", "typescript", "rust", "python") || CODE.test(path) || CODE.test("." + kinds[1]))
    return FileCode2;
  return Artifact;
}
export function ArtifactChip({ artifact, label, onOpen }: { artifact: TurnArtifact; label: string; onOpen: () => void }) {
  const Glyph = artifactGlyph(artifact);
  return (
    <button className="artifactChip" onClick={onOpen}>
      <Glyph />
      {label}
    </button>
  );
}
// What the turn is doing now, from its newest row: writing its reply, thinking, or the step it is on.
export function liveVerb(turn: Data[]) {
  for (let i = turn.length - 1; i >= 0; i--) {
    const row = turn[i];
    if (row.role === "user") break;
    if (row.kind === "text") return "Writing";
    if (row.kind === "thinking") return "Thinking";
    if (row.kind === "step") {
      const step = rowStep(row);
      return step.kind === "think" ? "Thinking" : step.now.split(" ")[0];
    }
  }
  return "Thinking";
}
// The subagents a live turn is waiting on: its newest step hands work off or waits, and some still run. A turn that
// moved on to anything else is working, not waiting.
export function waitingOn(turn: Data[], agents: Data[]): Data[] {
  const running = agents.filter((a) => a.running);
  if (!running.length) return [];
  const rows = mergeSteps(turn);
  for (let i = rows.length - 1; i >= 0; i--) {
    const row = rows[i];
    if (row.role === "user" || ["text", "thinking", "error"].includes(row.kind)) return [];
    if (row.kind === "step") {
      const kind = rowStep(row).kind;
      return kind === "wait" || kind === "agent" ? running : [];
    }
  }
  return [];
}
// One piece of work a live turn hands off and waits on: a side thread it started, or a command still running.
export type Background = {
  id: string;
  kind: "thread" | "command";
  title: string;
  // The whole command, or the side thread's task.
  detail: string;
  // What the command has printed so far.
  output?: string;
  model?: string;
  // When it began (ms since the epoch).
  since?: number;
};
const sideWork = (a: Data): Background => ({
  id: a.id, kind: "thread", title: a.title || a.model || "Side thread", detail: a.title || "", model: a.model || undefined,
  since: a.started_at_ms ?? undefined,
});
const callId = (row: Data): string | undefined => {
  try {
    return JSON.parse(row.body)?.id;
  } catch {
    return undefined;
  }
};
// The command a live turn is still running: its newest step runs a command that has not finished. It counts from the
// first row of that call, not its latest update.
export function runningCommand(turn: Data[]): Background | undefined {
  const row = mergeSteps(turn).findLast((r) => r.role !== "user");
  if (row?.kind !== "step") return undefined;
  let event: Data;
  try {
    event = JSON.parse(row.body);
  } catch {
    return undefined;
  }
  if (event?.kind !== "term" || event.status !== "running") return undefined;
  const command = String(event.target || event.label || "");
  const first = event.id ? turn.find((r) => r.kind === "step" && r.run_id === row.run_id && callId(r) === event.id) : row;
  return {
    id: "command:" + (event.id ?? row.id), kind: "command", title: command, detail: command,
    output: event.detail || undefined, since: (first ?? row).created_at,
  };
}
const elapsed = (since: number, now: number) => duration(Math.max(0, Math.floor((now - since) / 1000)));
// The line a turn shows while it waits on work it handed off, with the working ring and shimmering words: what it
// waits on, the newest one, how long, and a way to the details or to stop it.
export function WaitingLine({ work, now, details, stop }: {
  work: Background[];
  now: number;
  details: () => void;
  stop: () => void;
}) {
  const newest = work.at(-1)!;
  const command = newest.kind === "command";
  const since = Math.min(...work.map((w) => w.since ?? Infinity));
  const verb = command ? "Waiting" : "Waiting on " + work.length + (work.length === 1 ? " subagent" : " subagents");
  return (
    <div className="waitingOn" role="status">
      {command ? <Terminal /> : <Ring />}
      <Shimmer className="verb" text={verb} />
      {newest.model && <span className="model">{newest.model}</span>}
      <span className={command ? "what truncate cmd" : "what truncate"} title={newest.detail || newest.title}>{newest.title}</span>
      {Number.isFinite(since) && <span className="clock">{elapsed(since, now)}</span>}
      <button type="button" aria-haspopup="dialog" onClick={details}>Details</button>
      <button type="button" onClick={stop}>Stop</button>
    </div>
  );
}
// Details: each piece of work the turn waits on, what it runs in full, and a way to stop it or, for a side thread, to
// go to it. Escape, the backdrop and the close button shut it.
export function BackgroundWork({ work, now, close, stop, open }: {
  work: Background[];
  now: number;
  close: () => void;
  stop: (w: Background) => void;
  open?: (w: Background) => void;
}) {
  return (
    <div className="mask" onMouseDown={(e) => {
      if (e.target === e.currentTarget) close();
    }}>
      <div className="dialog backgroundWork enter" role="dialog" aria-modal="true" aria-label="Background work" tabIndex={-1}
        onKeyDown={(e) => {
          if (e.key !== "Escape") return;
          e.stopPropagation();
          close();
        }}>
        <div className="bgHead">
          <h2>Background work</h2>
          <button type="button" className="close" title="Close" aria-label="Close" autoFocus onClick={close}>
            <X />
          </button>
        </div>
        {work.map((w) => {
          const text = w.kind === "command"
            ? [w.detail, w.output].filter(Boolean).join("\n\n")
            : [w.detail, w.model && "Model  " + w.model].filter(Boolean).join("\n\n");
          return (
            <section key={w.id} className="bgItem">
              <div className="bgLine">
                {w.kind === "command" ? <Terminal /> : <MessageSquare />}
                <span className="bgTitle truncate" title={w.title}>{w.title}</span>
                <span className="bgState">{w.kind === "command" ? "Running" : "Waiting"}</span>
                {w.since !== undefined && <span className="clock">{elapsed(w.since, now)}</span>}
              </div>
              {text && <pre className="bgDetail">{text}</pre>}
              <div className="bgActions">
                {w.kind === "thread" && open && <button type="button" className="sq" onClick={() => open(w)}>Open</button>}
                {text && (
                  <button type="button" className="sq" onClick={() => void navigator.clipboard?.writeText(text).catch(() => {})}>
                    Copy
                  </button>
                )}
                <button type="button" className="sq" onClick={() => stop(w)}>Stop</button>
              </div>
            </section>
          );
        })}
      </div>
    </div>
  );
}
// The time now, a tick a second while `on`. It moves a clock's digits, never an animation.
function useNow(on: boolean) {
  const [now, set] = useState(() => Date.now());
  useEffect(() => {
    if (!on) return;
    const id = setInterval(() => set(Date.now()), 1000);
    return () => clearInterval(id);
  }, [on]);
  return now;
}
// The waiting line and its Details: the side threads a turn waits on, or the command it still runs. `details` goes to
// a side thread; `stop` stops all of it, `stopThread` one side thread.
export function WaitingOn({ agents = [], command, details, stop, stopThread }: {
  agents?: Data[];
  command?: Background;
  details: (id: string) => void;
  stop: () => void;
  stopThread?: (id: string) => void;
}) {
  const work = command ? [command] : agents.map(sideWork);
  const [shown, show] = useState(false);
  const now = useNow(!!work.length);
  if (!work.length) return null;
  return (
    <>
      <WaitingLine work={work} now={now} details={() => show(true)} stop={stop} />
      {shown && createPortal(
        <BackgroundWork work={work} now={now} close={() => show(false)}
          stop={(w) => (w.kind === "thread" && stopThread ? stopThread(w.id) : stop())}
          open={(w) => {
            show(false);
            details(w.id);
          }} />,
        document.body,
      )}
    </>
  );
}
// One glyph per live state, never shared: thinking waves, searching scans, working (running, writing) orbits, and
// waiting on another thread pings.
export function liveGlyph(verb: string) {
  if (verb === "Thinking") return <Wave />;
  if (verb === "Searching") return <Dots />;
  if (verb === "Waiting") return <Ping />;
  return <Ring />;
}
// What a Pilot does now in its DM, from the newest row of its turn: thinking, the step it is on and what that step
// works on, or writing its reply. A tool no verb names is running. Words streaming in are writing, whatever row the
// store has last.
export function pilotVerb(turn: Data[], writing = false) {
  if (writing) return "Writing…";
  const rows = mergeSteps(turn);
  for (let i = rows.length - 1; i >= 0; i--) {
    const row = rows[i];
    if (row.role === "user") break;
    if (row.kind === "text") return "Writing…";
    if (row.kind === "thinking") return "Thinking…";
    if (row.kind === "error") return "Working…";
    if (row.kind === "step") {
      const step = rowStep(row);
      if (step.kind === "think") return "Thinking…";
      const now = step.now === step.verb ? "Running " + step.verb : step.now;
      return [now, step.what].filter(Boolean).join(" ") + "…";
    }
  }
  return "Thinking…";
}
// A Pilot's DM while its turn is in flight, from the moment it is sent: the Pilot's mark moves, what it does now
// shimmers beside the clock, and the last few steps it took this turn show under it as they land.
export function PilotLive({ face, turn, since, writing = false }: {
  face: React.ReactNode;
  turn: Data[];
  since?: number;
  // Words of the reply are streaming in now.
  writing?: boolean;
}) {
  const newest = mergeSteps(turn).findLast((r) => r.role !== "user");
  const steps = group(stepRows(turn).map(toStep)).filter((s) => s.kind !== "think");
  // A tool step happening now is the shimmering line, so it leaves the list of done ones. A thought is not in that
  // list, and once words stream in the newest step is done.
  const onStep = !writing && newest?.kind === "step" && rowStep(newest).kind !== "think";
  const done = onStep ? steps.slice(0, -1) : steps;
  const from = Math.max(0, done.length - 3);
  return (
    <div className="pilotLive">
      <Working since={since} verb={pilotVerb(turn, writing)} face={face} />
      {!!done.length && (
        <div className="steps" aria-live="polite">
          <div className="stepList">
            {done.slice(from).map((s, i) => <Row key={from + i} step={s} />)}
          </div>
        </div>
      )}
    </div>
  );
}
// The line under a live turn: what it is doing, shimmering, and how long the turn has run, a tick a second. A Pilot's
// DM shows the Pilot's own moving mark in place of the glyph.
export function Working({ since, verb, face }: { since?: number; verb: string; face?: React.ReactNode }) {
  const [opened] = useState(Date.now);
  const start = since ?? opened;
  const [now, tick] = useState(Date.now);
  useEffect(() => {
    let id = 0;
    const next = () => {
      id = window.setTimeout(() => {
        tick(Date.now());
        next();
      }, 1000 - ((Date.now() - start) % 1000));
    };
    next();
    return () => clearTimeout(id);
  }, [start]);
  return (
    <div className="working">
      {face ?? liveGlyph(verb)}
      <Shimmer key={verb} text={verb} />
      <span className="elapsed num">{duration(Math.max(0, Math.floor((now - start) / 1000)))}</span>
    </div>
  );
}

// The events a turn's live reply ends on. A stopped turn ends on its `exit` alone: it sends no `done`.
export const endsStream = (event?: Record<string, any>) =>
  ["done", "error", "exit"].includes(event?.type ?? "");

// Only agent events are encoded. A user's example can itself be valid JSON.
export function storedText(row: Record<string, any>) {
  if (row.role === "user") return row.body;
  try {
    const event = JSON.parse(row.body);
    if (event?.type === "text" && typeof event.delta === "string")
      return event.delta;
    if (event?.type === "thinking") return event.text;
    if (event?.type === "step")
      return [event.label, event.target, event.detail]
        .filter(Boolean)
        .join("  ");
    if (event?.type === "error")
      return event.message || event.error || row.body;
    if (["done", "session", "usage", "result"].includes(event?.type)) return "";
  } catch {
    /* Plain messages from older stores. */
  }
  return row.body;
}

// Partial events have already been written when a refresh overlaps a live stream.
// Keep one React text tree per reply, including while the final snapshot catches up.
export function turnReply(rows: Record<string, any>[], live: string): string[] {
  const items: string[] = [];
  let lastAuthor: string | undefined;
  for (const row of rows) {
    if (row.kind !== "text" || row.role === "user") {
      lastAuthor = undefined;
      continue;
    }
    const author = row.author ?? row.role;
    const text = storedText(row);
    if (items.length && author === lastAuthor) items[items.length - 1] += text;
    else items.push(text);
    lastAuthor = author;
  }
  if (live) {
    const snapshot = items.join("");
    if (!snapshot) return [live];
    if (live.startsWith(snapshot)) {
      const rest = live.slice(snapshot.length);
      // Words after a step start a new reply; they never join the words said before the step.
      if (lastAuthor !== undefined) items[items.length - 1] += rest;
      else if (rest) items.push(rest);
      return items;
    }
    if (!snapshot.startsWith(live) && !snapshot.endsWith(live)) {
      const tail = items.at(-1)!;
      if (live.startsWith(tail)) items[items.length - 1] = live;
      else items.push(live);
    }
  }
  return items;
}

// A turn as its log and its reply. What the agent said before a later step is narration: it reads inside the log, in
// its place among the steps, and only the words after the last step stand as the reply. A finished turn that ended on
// a step keeps its last words as the reply. A channel's turns keep every reply in the open.
// A visual fence as an agent writes one: the opener alone on its line, at the start of the line.
export const visualFence = /^(`{3,}|~{3,})(nova-ui|html-live)[ \t]*\r?$/m;
// An inline visual in a turn: drawn before reply run `at` (after the last run when `at` is the run count).
export type TurnVisual = { at: number; key: string; data: InlineV1 };
export function workLog(turn: Data[], live: string, { active = false, channel = false } = {}) {
  const rows = mergeSteps(turn);
  const runs = turnReply(rows, live);
  // A turn that shows a visual keeps all its words in the open, in order around its visuals; its steps stay in the log.
  const visuals: TurnVisual[] = [];
  let runsSoFar = 0,
    lastAuthor: string | undefined;
  for (const m of rows) {
    if (m.kind === "text" && m.role !== "user") {
      const author = m.author ?? m.role;
      if (!(runsSoFar && author === lastAuthor)) runsSoFar++;
      lastAuthor = author;
      continue;
    }
    lastAuthor = undefined;
    const data = inlineWidget(m);
    if (data) visuals.push({ at: runsSoFar, key: "w" + m.id, data });
  }
  const shown = visuals.length > 0 || runs.some((r) => visualFence.test(r));
  let end = -1;
  if (!channel && !shown) rows.forEach((m, i) => work(m) && (end = i));
  const log: StepInput[] = [];
  let run = 0;
  rows.forEach((m, i) => {
    const prior = rows[i - 1];
    if (m.kind === "text" && m.role !== "user") {
      if (prior?.kind === "text" && prior.role !== "user" && (prior.author ?? prior.role) === (m.author ?? m.role)) return;
      const said = withoutDirectives(runs[run] ?? "");
      if (i < end && said.trim()) log.push({ text: said, said: true });
      if (i < end) run++;
    } else if (work(m)) {
      const text = storedText(m);
      if (text) log.push({ text, failed: failedRow(m), kind: eventKind(m) });
    }
  });
  let reply = runs.slice(run).map(withoutDirectives);
  const last = log.findLastIndex((r) => typeof r !== "string" && r.said);
  if (!active && !reply.length && last >= 0) reply = [(log.splice(last, 1)[0] as { text: string }).text];
  return { rows, log, reply, visuals };
}

// Tool starts and results share a call id, even when other calls finish in between.
export function mergeSteps(rows: Data[]) {
  const calls = new Map<string, number>();
  const merged: Data[] = [];
  for (const row of rows) {
    if (row.role === "user") calls.clear();
    if (row.kind === "step") {
      let id: string | undefined;
      try { id = JSON.parse(row.body)?.id; } catch { /* Older steps are plain text. */ }
      if (id) {
        const key = JSON.stringify([row.run_id, id]);
        const prior = calls.get(key);
        if (prior !== undefined) {
          merged[prior] = row;
          continue;
        }
        calls.set(key, merged.length);
      }
    }
    merged.push(row);
  }
  return merged;
}

// A span runs from its own row to the next one in its turn; the last runs to the turn's end.
export type Span = { id: number; kind: StepKind; label: string; text: string; at: number; end: number; error?: boolean };
export function traceGroups(rows: Data[]) {
  const groups: { id: number; title: string; start: number; end: number; spans: Span[] }[] = [];
  let previous: Data | undefined;
  for (const row of mergeSteps(rows)) {
    const { id, created_at: at } = row;
    if (!groups.length || row.role === "user")
      groups.push({ id, title: row.role === "user" ? row.body : "Run", start: at, end: at, spans: [] });
    const group = groups.at(-1)!;
    group.end = Math.max(group.end, at);
    const last = group.spans.at(-1);
    const text = storedText(row);
    if (row.kind === "text" && row.role !== "user") {
      if (last && previous?.kind === "text" && previous.author === row.author)
        last.text += text;
      else group.spans.push({ id, kind: "tool", label: "Reply", text, at, end: at });
    } else if (row.kind === "step" || row.kind === "thinking") {
      const step = parseStep(text);
      group.spans.push({
        id, kind: step.kind, label: step.verb, at, end: at,
        text: step.kind === "think" ? text : [step.what, step.more].filter(Boolean).join("  "),
      });
    } else if (row.kind === "error") group.spans.push({ id, kind: "run", label: "Error", text, at, end: at, error: true });
    previous = row;
  }
  for (const g of groups)
    g.spans.forEach((s, i) => (s.end = Math.max(s.at, g.spans[i + 1]?.at ?? g.end)));
  return groups;
}
