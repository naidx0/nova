import { Component, Suspense, lazy, memo, useContext, useMemo, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { Data, TurnArtifact } from "./api";
import { inlineData, WIDGET_MAX, reasons, type InlineV1 } from "./inline_ui";
import {
  Artifact,
  Brain,
  CheckCircle,
  ModeGlyph,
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
  MachineBadge,
  ImageGlyph,
  Search,
  Sliders,
  SquarePen,
  Terminal,
} from "./icons";
import { duration, Host, parsedBody, phaseOf, storedText, type Phase } from "./message_base";
export {
  duration,
  endsStream,
  parsedBody,
  storedText,
  errorTime,
  Follow,
  Host,
  loadToasts,
  notice,
  noticeGap,
  OfflineBanner,
  ProjectFiles,
  toastTime,
  Toasts,
  type ProjectFileList,
  type ThreadHost,
  withdraw,
} from "./message_base";
const compactCount = new Intl.NumberFormat("en-US", { notation: "compact", maximumFractionDigits: 1 });
export const shortCount = (n: number) => compactCount.format(n);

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
export class VisualBoundary extends Component<{ fallback: React.ReactNode; children: React.ReactNode }, { failed: boolean }> {
  state = { failed: false };
  static getDerivedStateFromError() {
    return { failed: true };
  }
  render() {
    return this.state.failed ? this.props.fallback : this.props.children;
  }
}
export function Visual({ data }: { data: InlineV1 }) {
  return (
    <VisualBoundary fallback={<Unshown data={data} reason={reasons.frame} />}>
      <Suspense fallback={<Pending />}>
        <GenUi data={data} />
      </Suspense>
    </VisualBoundary>
  );
}
// The watch quotes GitHub in variable-length fences. Read only the headings outside those fences.
function fixSummary(text: string) {
  const pieces: string[] = [];
  let comments = 0, reviewing = false, fence = "", check = false;
  for (const line of text.split("\n")) {
    if (fence) {
      if (line === fence) fence = "";
      else if (check) {
        pieces.push(line.slice(0, 80));
        check = false;
      }
    } else if (/^`{3,}text$/.test(line)) {
      fence = line.slice(0, -4);
      if (reviewing) comments++;
    } else if (line === "These checks failed, each with its page:") check = true;
    else if (line === "Address these review comments:" || line.startsWith("Review comments to address,")) reviewing = true;
    else if (line.startsWith("It conflicts with its base branch:")) pieces.push("merge conflict");
  }
  if (comments) pieces.push(comments + (comments === 1 ? " comment" : " comments"));
  return pieces.join(" + ");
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
  rise = false,
}: {
  text: string;
  user: boolean;
  streaming?: boolean;
  inline?: boolean;
  author?: string;
  face?: React.ReactNode;
  // A prompt's thread: its pasted pictures are read from where that thread runs.
  thread?: string;
  // It arrived while its conversation was open, so it rises in (theme.css [data-rise]). Read once: a later redraw never
  // starts it again or cuts it short.
  rise?: boolean;
}) {
  const [risen] = useState(rise || undefined);
  const [more, set] = useState(false);
  const [, loaded] = useState(!!markdown);
  const fix = user && author === "PR watch";
  const pasted = useMemo(() => (user && !fix && thread ? pastedPictures(text) : { text, paths: [] }), [user, fix, thread, text]);
  useEffect(() => {
    if ((!user || pasted.paths.length) && !markdown) void loadMarkdown().then(() => loaded(true));
  }, [user, pasted.paths.length]);
  if (fix) {
    return (
      <div className="autoFix">
        <button type="button" aria-expanded={more} onClick={() => set(!more)}>
          <span>Auto-fix sent</span>
          <span className="truncate">{fixSummary(text)}</span>
          <span>Show {more ? "less" : "more"}</span>
        </button>
        {more && <pre>{text}</pre>}
      </div>
    );
  }
  if (user) {
    text = pasted.text;
    const Pasted = markdown?.PastedPicture;
    // A long prompt keeps every word: closed, it stops at six lines and its last two fade out (theme.css).
    const long = text.length > 700 || text.split("\n").length > 10;
    return (
      <div className="prompt" data-rise={risen && ""} data-fold={long ? (more ? "open" : "closed") : undefined}>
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
        <div className="author" data-rise={risen && ""}>
          {face}
          <span className="truncate">{author}</span>
        </div>
      )}
      <article className={streaming ? "streaming" : undefined} data-rise={risen && ""} onCopy={markdown?.copyWritten}>
        {markdown ? (
          <markdown.default text={text} inline={inline} streaming={streaming} />
        ) : (
          <p className="whitespace-pre-wrap">{text}</p>
        )}
      </article>
    </>
  );
});
type PlanItem = { text: string; status: "pending" | "active" | "done" };
export type StepKind = "plan" | "read" | "search" | "edit" | "run" | "web" | "tool" | "agent" | "wait" | "think";
export type Step = {
  plan?: PlanItem[];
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
  commandStatus?: string;
  // Words the agent said between its steps, read in the log as written.
  said?: boolean;
};
// A step as the transcript hands it over: its stored text, whether the agent reported it failed, and whether it is
// words the agent said on the way.
// `kind` is the step event's own kind: a row the agent ran as a step is a step, never prose, whatever its label says.
export type StepInput = string | { plan?: PlanItem[]; text: string; failed?: boolean; said?: boolean; commandStatus?: string; kind?: string; command?: string; detail?: string };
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
  plan: () => <ModeGlyph kind="plan" />,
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
  // ACP can put the action and target together in a free-form tool title.
  if (kind === "tool" || kind === "read") {
    const title = /^(File|MCP Tool) +(?=\S)/.exec(text);
    if (title) return { ...parseStep((title[1] === "File" ? "Read" : "Used") + "  " + text.slice(title[0].length)), text };
  }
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
  if (row.plan) return { kind: "plan", verb: row.text, now: row.text, what: "", more: "", text: row.text, plan: row.plan };
  if (row.said)
    return { kind: "think", verb: "Said", now: "Writing", what: "", more: "", text: withoutDirectives(row.text), said: true };
  const step = asStep(row.text, row.kind);
  if (row.command !== undefined) {
    step.commandStatus = row.commandStatus;
    step.what = row.command;
    step.more = row.detail ?? "";
  }
  return row.failed ? { ...step, failed: true, failures: 1 } : step;
};
const eventKind = (row: Data): string | undefined => {
  const kind = row.kind === "step" && parsedBody(row)?.kind;
  return typeof kind === "string" ? kind : undefined;
};
const rowStep = (row: Data) => asStep(storedText(row), eventKind(row));
// A failed tool call, an error, or a call the person declined: the row a transcript must never fold away.
const failedRow = (row: Data) => row.kind === "error" || parsedBody(row)?.status === "failed";
const work = (m: Data) => m.role !== "user" && ["step", "plan", "thinking", "error"].includes(m.kind);
// Two spaces separate display fields but can also indent a command. Keep its original boundaries.
function stepInput(row: Data, text: string) {
  if (row.kind === "plan") {
    const items = parsedBody(row)?.items;
    const plan = Array.isArray(items) ? items.filter(i => typeof i?.text === "string" && i.text.trim()) : [];
    return { text: plan.length ? "Updated the plan" : "", plan };
  }
  const kind = eventKind(row);
  const base = { text, failed: failedRow(row), kind };
  const event = kind === "term" && parsedBody(row);
  return event && typeof event.target === "string"
    ? { ...base, command: event.target, commandStatus: event.status,
        detail: typeof event.detail === "string" ? event.detail : "" }
    : base;
}
// The steps of one turn, as Steps takes them: each tool call once, at its latest state.
export const stepRows = (turn: Data[]): StepInput[] =>
  mergeSteps(turn.filter(work))
    .map((m) => stepInput(m, storedText(m)))
    .filter((r) => r.text);
// The same step over and over is one row with a count, and says how many of its runs failed; thoughts in a row read
// as one.
export function group(steps: Step[]) {
  const out: Step[] = [];
  for (const s of steps) {
    const p = out.at(-1);
    if (p && s.kind === "think" && p.kind === "think" && !s.failed && !p.failed && !s.said && !p.said)
      p.text += "\n\n" + s.text;
    else if (p && !s.plan && s.kind !== "think" && p.kind === s.kind && p.verb === s.verb && p.what === s.what &&
        p.commandStatus !== "running" && s.commandStatus !== "running") {
      p.n = (p.n ?? 1) + 1;
      p.more = s.more || p.more;
      p.failures = (p.failures ?? 0) + (s.failed ? 1 : 0) || undefined;
      p.failed = p.failed || s.failed;
    } else out.push({ ...s });
  }
  return out;
}
// A failed or unfinished command breaks the batch so it keeps its own line.
const completedCommand = (s: Step) => s.kind === "run" && !s.failed && s.commandStatus !== "running";
const looks = (s: Step) => !s.failed && (s.kind === "read" || s.kind === "search" || s.kind === "web");
type Batch = { kind: StepKind; steps: Step[] };
type Item = Step | Batch;
export function batch(steps: Step[]): Item[] {
  const out: Item[] = [];
  for (let i = 0; i < steps.length; ) {
    let j = i;
    const commands = completedCommand(steps[i]);
    const matches = commands ? completedCommand : looks;
    while (j < steps.length && matches(steps[j])) j++;
    if (j - i >= 2 || (commands && (steps[i].n ?? 1) > 1)) {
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
// What a group of steps did, every count printed: "Read 4 files and searched 2 times".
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
    <div className="thought" onClick={(e) => {
      if ((e.target as Element).closest("button") || window.getSelection()?.isCollapsed === false) return;
      e.stopPropagation();
      set(!open);
    }}>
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
// Display only. Keep the original invocation for inspection and grouping.
export function stripShellWrapper(command: string) {
  const inner = command.trim().replace(
    /^(?:\S*[\\/])?(?:(?:ba|z)?sh(?:\.exe)?\s+-(?:l?c|cl)|(?:powershell|pwsh)(?:\.exe)?\s+(?:-NoProfile\s+)?-Command)\s+/i, "");
  return (inner === command.trim() ? inner : inner.replace(/^(['"])([\s\S]*)\1$/, "$2")).trim();
}
function stepPreview(step: Step, raw: string) {
  if (step.kind === "run") return stripShellWrapper(raw);
  if (step.kind === "read" && raw.startsWith("../")) {
    const path = raw.replace(/^(?:\.\.\/)+/, "");
    return path.startsWith("tmp/") ? "/" + path : path || raw;
  }
  return raw;
}
function Row({ step, clock, root }: { step: Step; clock?: number; root?: string }) {
  const [open, setOpen] = useState(false);
  const host = useContext(Host);
  const now = clock !== undefined;
  if (step.plan) return (
    <div className="agentPlan">
      <div className="step">
        <ModeGlyph kind="plan" />{step.verb}
        <span className="tally">{step.plan.filter(i => i.status === "done").length} of {step.plan.length} done</span>
      </div>
      <ul>{step.plan.map(({ text, status }, i) => (
        <li key={i} data-status={status}>
          {status === "done" ? <CheckCircle role="img" aria-hidden={false} aria-label="Done" /> : (
            <svg viewBox="0 0 16 16" role="img" aria-label={status === "active" ? "Active" : "Pending"}>
              <circle cx="8" cy="8" r="6" fill="none" stroke="currentColor" />
              {status === "active" && <path d="M8 2a6 6 0 0 1 0 12Z" fill="currentColor" />}
            </svg>
          )}
          {text}
        </li>
      ))}</ul>
    </div>
  );
  if (step.said) return <div className="said"><Message user={false} text={step.text} /></div>;
  if (step.kind === "think" && !now && !step.failed) return <Thought text={step.text} />;
  const Glyph = !now ? glyphs[step.kind]
    : step.kind === "think" ? Wave
    : step.kind === "search" || step.now.startsWith("Searching") ? Dots
    : step.kind === "wait" ? Ping
    : Ring;
  // A live thought streams under its line instead of repeating its first words beside it.
  const raw = step.kind === "think" ? (now ? "" : step.text) : step.what;
  const preview = stepPreview(step, raw);
  const what = preview.split(/\r?\n/, 1)[0] + (preview.includes("\n") ? "…" : "");
  const long = step.more.length > 36 || step.more.includes("\n");
  const expandable = step.failed || long || preview !== raw || what !== preview;
  const Line = expandable ? "button" : "div";
  const shot = step.kind === "read" && picture.test(step.what) && step.what;
  const src = shot && !host && fileUrl(shot, root);
  const failedMessage = step.failed && step.verb === "Messaged a thread";
  const verb = failedMessage
    ? step.failures === (step.n ?? 1) ? "Message not sent" : "Tried to message a thread"
    : step.failed && step.kind === "think" ? "Failed" : step.verb;
  return (
    <>
      <Line className={now ? "step now" : "step"} data-kind={step.kind} data-failed={step.failed || undefined}
        {...(expandable && { type: "button" as const, "aria-expanded": open, onClick: () => setOpen(!open) })}>
        <Glyph />
        {now && !failedMessage ? <Shimmer className="verb" text={step.now} />
          : <span className="verb">{verb}</span>}
        {what && (
          <span className="what truncate" title={raw}>
            {what}
          </span>
        )}
        <span className="aside">
          {(step.n ?? 1) > 1 && <em>{step.n} times</em>}
          {(step.n ?? 1) > 1 && !!step.failures && <em className="bad">{step.failures} failed</em>}
          {step.more && !long && <Diff more={step.more} />}
          {clock !== undefined && <span className="num">{duration(clock)}</span>}
        </span>
        {expandable && <ChevronRight className="caret" />}
      </Line>
      {expandable && open && <pre className="stepDetail">{[raw, step.more].filter(Boolean).join("\n")}</pre>}
      {now && step.kind === "think" && step.text && (
        <p className="liveThought">{step.text.slice(-2400).trim().replace(/\r?\n(?:[ \t]*\r?\n){2,}/g, "\n\n")}</p>
      )}
      {src && <Picture key={src} src={src} />}
      {/* Read from the computer that runs the thread; it comes with the Markdown renderer, loaded after first paint. */}
      {shot && host && markdown && <markdown.HostPicture host={host} path={shot} />}
    </>
  );
}
function Stack({ item, root }: { item: Batch; root?: string }) {
  const [open, set] = useState(false);
  const last = item.steps.at(-1)!;
  const Glyph = glyphs[item.steps.every((s) => s.kind === item.kind) ? item.kind : "search"];
  return (
    <div className="stack">
      <button type="button" className="step" data-kind={item.kind} aria-expanded={open} onClick={() => set(!open)}>
        <Glyph />
        <span className="verb">{looked(item.steps)}</span>
        {item.kind !== "run" && <span className="what truncate" title={last.what}>{stepPreview(last, last.what)}</span>}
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
// Live: every step and word so far stays in view, in order (reads in a row group as one line), then the one line
// happening now. Done: one line, how long and what it did; it opens to every step. Folds stay mounted
// once opened so closing animates instead of vanishing.
export const Steps = memo(function Steps({ rows, seconds, active, writing, hideThinking, root, waiting, shared }: {
  // A report can split a turn's work. One disclosure controls the steps on both sides.
  shared?: { open?: boolean; set: (open: boolean) => void; first: boolean; all: StepInput[] };
  rows: StepInput[];
  seconds: number;
  active?: boolean;
  // The live turn's words are streaming under the run: its steps are all done, and the line under the reply ticks.
  writing?: boolean;
  hideThinking?: boolean;
  // While the turn waits on its subagents, this line stands where the step happening now would.
  waiting?: React.ReactNode;
  // The project folder a step's relative path is in.
  root?: string;
}) {
  const [local, set] = useState<boolean>();
  const state = shared ? shared.open : local;
  const open = state ?? !!active;
  const foldFromRow = (e: React.MouseEvent<HTMLDivElement>) => {
    if (!e.currentTarget.contains(e.target as Node) || (e.target as Element).closest("button, a, input, textarea, pre, [role=button]")) return;
    if (window.getSelection()?.isCollapsed === false) return;
    (shared?.set ?? set)(!open);
  };
  const clock = useClock(!!active && !writing && !hideThinking, seconds);
  if (hideThinking || (!rows.length && (!active || writing))) return null;
  if (!active && shared && !shared.first && !open) return null;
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
      onClick={() => (shared?.set ?? set)(!open)}
    >
      <ChevronRight className="caret" />
      <span>{label}</span>
      {aside && <span className="tally truncate">{aside}</span>}
    </button>
  );
  const fold = (list: Step[]) => (
    <div className="fold" data-open={open} inert={!open}>
      {state !== undefined ? <List steps={list} root={root} /> : <div className="stepList" />}
    </div>
  );
  if (active) {
    const last = parsed.at(-1);
    const current = last?.plan || last?.commandStatus === "done" || last?.failed ? undefined : steps.at(-1);
    const done = writing || !current ? steps : steps.slice(0, -1);
    const thought = current?.kind === "think" && current.text;
    return (
      <div className="steps live" aria-live="polite" onClick={foldFromRow}>
        {(!!done.length || !!thought) && (!shared || shared.first) && toggle("Steps", tally(shared ? shared.all.map(toStep) : parsed))}
        {open && !!done.length && <List steps={done} root={root} />}
        {waiting ?? (!writing && <Row key="now" step={thought && !open ? thinking : current ?? thinking} clock={clock} root={root} />)}
      </div>
    );
  }
  return (
    <div className="steps" onClick={foldFromRow}>
      {(!shared || shared.first) && toggle(seconds > 0 ? "Worked for " + duration(seconds) : "Steps",
        tally(shared && shared.all.length !== rows.length ? shared.all.map(toStep) : parsed))}
      {fold(steps)}
    </div>
  );
});

// One chip per page or doc a turn made: a file it wrote again is its newest version, in the place of its first. A
// code file it edited makes none: Files changed lists it. A published SVG, CSV or JSON (a page of blocks) is stored
// as code with no path, and a drawn .svg file as code with its path: each still makes one. The Artifacts library
// leaves out the same files (`Store::outputs`, crates/core/src/store.rs): keep the two lists alike.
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
  // The lead moved on while this side thread kept running.
  independent?: boolean;
  title: string;
  // The whole command, or the side thread's task.
  detail: string;
  // What the command has printed so far.
  output?: string;
  model?: string;
  machine?: string;
  // When it began (ms since the epoch).
  since?: number;
};
const sideWork = (a: Data, independent: boolean): Background => ({
  independent,
  id: a.id, kind: "thread", title: a.title || a.model || "Side thread", detail: a.title || "", model: a.model || undefined,
  machine: a.machine_name, since: a.started_at_ms ?? undefined,
});
const callId = (row: Data): string | undefined => parsedBody(row)?.id;
// The command a live turn is still running: its newest step runs a command that has not finished. It counts from the
// first row of that call, not its latest update.
export function runningCommand(turn: Data[]): Background | undefined {
  const row = mergeSteps(turn).findLast((r) => r.role !== "user");
  if (row?.kind !== "step") return undefined;
  const event = parsedBody(row);
  if (event?.kind !== "term" || event.status !== "running") return undefined;
  const command = String(event.target || event.label || "");
  const first = event.id ? turn.find((r) => r.kind === "step" && r.run_id === row.run_id && callId(r) === event.id) : row;
  return {
    id: "command:" + (event.id ?? row.id), kind: "command", title: stripShellWrapper(command), detail: command,
    output: event.detail || undefined, since: (first ?? row).created_at,
  };
}
// Details loads the first time it opens: the launch chunk never carries it.
const Details = lazy(() => import("./background_work"));
export const elapsed = (since: number, now: number) => duration(Math.max(0, Math.floor((now - since) / 1000)));
// The line a turn shows while it waits on work it handed off, with the working ring and shimmering words: what it
// waits on, the newest one, how long, and a way to the details or to stop it.
export function WaitingLine({ work, now, details, stop }: {
  work: Background[];
  now: number;
  details: () => void;
  // Left out when nothing can stop it: no Stop that does nothing.
  stop?: () => void;
}) {
  const newest = work.at(-1)!;
  const command = newest.kind === "command";
  const since = Math.min(...work.map((w) => w.since ?? Infinity));
  const count = work.length + (work.length === 1 ? " subagent" : " subagents");
  const verb = command ? "Waiting" : newest.independent ? count + " running" : "Waiting on " + count;
  return (
    <div className="waitingOn" role="status">
      {command ? <Terminal /> : <Ring />}
      <Shimmer className="verb" text={verb} />
      {newest.model && <span className="model">{newest.model}</span>}
      <span className={command ? "what truncate cmd" : "what truncate"} title={newest.detail || newest.title}>{newest.title}</span>
      <MachineBadge name={newest.machine} />
      {Number.isFinite(since) && <span className="clock">{elapsed(since, now)}</span>}
      <button type="button" aria-haspopup="dialog" onClick={details}>Details</button>
      {stop && <button type="button" onClick={stop}>Stop</button>}
    </div>
  );
}
// The time now, a tick a second while `on`. It moves a clock's digits, never an animation.
export function useNow(on: boolean) {
  const [now, set] = useState(() => Date.now());
  useEffect(() => {
    if (!on) return;
    let id = setTimeout(function tick() {
      set(Date.now());
      id = setTimeout(tick, 1000);
    }, 1000);
    return () => clearTimeout(id);
  }, [on]);
  return now;
}
// The waiting line and its Details: the side threads a turn waits on, or the command it still runs. `details` goes to
// a side thread; `stop` stops all of it, `stopThread` one side thread.
export function WaitingOn({ agents = [], independent = false, command, details, stop, stopThread }: {
  agents?: Data[];
  independent?: boolean;
  command?: Background;
  details: (id: string) => void;
  stop?: () => void;
  stopThread?: (id: string) => void;
}) {
  const work = command ? [command] : agents.map(a => sideWork(a, independent));
  const [shown, show] = useState(false);
  const now = useNow(!!work.length);
  // Work that ends closes its Details, so new work never opens on a stale one.
  useEffect(() => {
    if (!work.length) show(false);
  }, [work.length]);
  if (!work.length) return null;
  const stopOne = command ? stop : stopThread ?? stop;
  return (
    <>
      <WaitingLine work={work} now={now} details={() => show(true)} stop={stop} />
      {shown && createPortal(
        <Suspense fallback={null}>
          <Details work={work} now={now} close={() => show(false)}
            stop={stopOne && ((w) => (w.kind === "thread" && stopThread ? stopThread(w.id) : stop?.()))}
            open={(w) => {
              show(false);
              details(w.id);
            }} />
        </Suspense>,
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
  if (verb.startsWith("Waiting")) return <Ping />;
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
// shimmers beside the clock, and the last few steps it took this turn show under it as they land. Once the reply
// streams in, its bubble's byline carries the mark, so the line under it takes the working ring instead.
export const PilotLive = memo(function PilotLive({ face, turn, since, writing = false, leaving = false, stop }: {
  face: React.ReactNode;
  turn: Data[];
  since?: number;
  // Words of the reply are streaming in now.
  writing?: boolean;
  // The turn is over: the block folds away (theme.css .pilotLive[data-leaving]) and is not read again.
  leaving?: boolean;
  // Stops the turn, from the waiting line of a command it still runs.
  stop?: () => void;
}) {
  const newest = mergeSteps(turn).findLast((r) => r.role !== "user");
  const steps = group(stepRows(turn).map(toStep)).filter((s) => s.kind !== "think");
  // A command it still runs is the waiting line, where the one happening now would be, until the block is gone.
  const command = runningCommand(turn);
  // A tool step happening now is the shimmering line or the waiting line, so it leaves the list of done ones. A
  // thought is not in that list, and once words stream in the newest step is done unless it is a running command.
  const onStep = (!!command || !writing) && newest?.kind === "step" && rowStep(newest).kind !== "think";
  const done = onStep ? steps.slice(0, -1) : steps;
  const from = Math.max(0, done.length - 3);
  return (
    <div className="pilotLive" data-leaving={leaving ? "" : undefined} aria-hidden={leaving || undefined}>
      {command ? (
        // A command has no side thread for Details to open.
        <WaitingOn command={command} details={() => {}} stop={leaving ? undefined : stop} />
      ) : (
        <Working since={since} verb={pilotVerb(turn, writing)} face={writing ? undefined : face} />
      )}
      {!!done.length && (
        <div className="steps" aria-live="polite">
          <div className="stepList">
            {done.slice(from).map((s, i) => <Row key={from + i} step={s} />)}
          </div>
        </div>
      )}
    </div>
  );
});
// The line under a live turn: what it is doing, shimmering, and how long the turn has run, a tick a second. A Pilot's
// DM shows the Pilot's own moving mark in place of the glyph.
export const Working = memo(function Working({ since, verb, face }: { since?: number; verb: string; face?: React.ReactNode }) {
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
});

// One reply of a turn: its words, the phase its agent declared, and the row it starts at (none for words the store has
// not caught up with). A reply is one author's text rows in a row, and a row that declares another phase than the reply
// starts one of its own, as the store folds them.
type Run = { text: string; phase?: Phase; row?: number };
const joins = (a?: Phase, b?: Phase) => !a || !b || a === b;

// Partial events have already been written when a refresh overlaps a live stream.
// Keep one React text tree per reply, including while the final snapshot catches up.
function replyRuns(rows: Record<string, any>[], live: string, breaks: number[] = [], phases: (Phase | undefined)[] = []) {
  const runs: Run[] = [];
  let open: Run | undefined;
  let lastAuthor: string | undefined;
  rows.forEach((row, i) => {
    if (row.kind !== "text" || row.role === "user") {
      open = undefined;
      return;
    }
    const author = row.author ?? row.role;
    const event = parsedBody(row);
    const phase = phaseOf(event?.phase);
    if (event?.delta === "" && (phase || event.phase === "end")) {
      if (open && author === lastAuthor) open.phase ??= phase;
      open = undefined;
      return;
    }
    if (open && author === lastAuthor && joins(open.phase, phase)) {
      open.text += storedText(row);
      open.phase ??= phase;
    } else runs.push(open = { text: storedText(row), phase, row: i });
    if (event?.reply_end) open = undefined;
    lastAuthor = author;
  });
  if (live) {
    const snapshot = runs.map((r) => r.text).join("");
    if (snapshot.startsWith(live) && !live.startsWith(snapshot)) return runs;
    // Where the words the store has not caught up with start: after the whole turn the stream holds, else (a page that
    // joined mid-turn) after the replies the store already holds of it. Nothing stored of it yet starts a reply of its own.
    let start = live.startsWith(snapshot) ? snapshot.length : stored(runs, live);
    if (!start && rows.at(-1)?.kind === "text") {
      start = replayed(runs, live, breaks, phases, open);
    }
    if (!start) open = undefined;
    // The live reply knows a phase before its mark is stored.
    const at = breaks.filter((b) => b < start).length;
    if (open && joins(open.phase, phases[at])) open.phase ??= phases[at];
    // Stored rows already account for earlier boundaries. Split only the live suffix.
    [...breaks, live.length].forEach((end, part) => {
      if (end < start) return;
      if (end > start) {
        const chunk = live.slice(start, end);
        if (open && joins(open.phase, phases[part])) {
          open.text += chunk;
          open.phase ??= phases[part];
        } else runs.push({ text: chunk, phase: phases[part] });
      }
      open = undefined;
      start = end;
    });
  }
  return runs;
}

// A reconnect can begin inside narration. Match its suffix and each later reply in order,
// allowing only the newest stored reply to be incomplete.
function replayed(runs: Run[], live: string, breaks: number[], phases: (Phase | undefined)[], open?: Run) {
  const first = live.slice(0, breaks[0]);
  for (let i = Math.max(0, runs.length - breaks.length - 1); i < runs.length; i++) {
    const run = runs[i];
    if (!joins(run.phase, phases[0])) continue;
    if (!run.text.endsWith(first)) {
      // A single shared letter isn't evidence of replay. Require a word with a space before it.
      if (run !== open) continue;
      const words = first.match(/^\S*\s+\S+/)?.[0];
      const offset = words ? run.text.indexOf(words, Math.max(1, run.text.length - first.length)) : -1;
      if (offset > 0 && first.startsWith(run.text.slice(offset))) return run.text.length - offset;
      continue;
    }
    let held = first.length;
    for (let j = i + 1; j < runs.length; j++) {
      const part = j - i;
      const end = breaks[part] ?? live.length;
      const next = runs[j];
      if (!joins(next.phase, phases[part]) || !live.startsWith(next.text, held) ||
          (next === open ? held + next.text.length > end : held + next.text.length !== end)) {
        held = 0;
        break;
      }
      held += next.text.length;
    }
    if (held) return held;
  }
  return 0;
}

// How much of the start of `live` the newest stored replies already hold, whole: the longest run of them, back from the
// last, whose words begin the stream. A reply the stream began inside holds none of it.
function stored(runs: Run[], live: string) {
  let held = 0;
  for (let j = runs.length - 1, text = ""; j >= 0; j--) {
    text = runs[j].text + text;
    if (text.length > live.length) break;
    if (live.startsWith(text)) held = text.length;
  }
  return held;
}

export const turnReply = (rows: Record<string, any>[], live: string, breaks: number[] = [], phases: (Phase | undefined)[] = []) =>
  replyRuns(rows, live, breaks, phases).map((r) => r.text);

// T3 Code's rule for replies whose agent declared no phase (its packages/shared/src/turnFoldReplies.ts): a thin sign-off
// keeps the one longer answer before it in the open, across reasoning, up to four housekeeping calls and one real call.
const RICH = /(?:^#{1,6}\s+\S|^```|^\|.+\|\s*$)/m;
const LISTED = /^\s*(?:[-*+]|\d+\.)\s+\S/gm;
const INTERIM = /^(?:now )?(?:let me|i(?:['’]ll| will| am|['’]m) (?:now |going to )?(?:check|read|look|inspect|run|search|edit|update|fix|test|verify|start|open|create|write|build|investigate|fetch|pull|push|commit|wait|watch|review|compare|trace|find|grep|scan|query|continue|proceed|try|clean|kill|stop)|i(?:['’]m| am) (?:now |still |currently )?(?:checking|reading|looking|inspecting|running|searching|editing|updating|fixing|testing|verifying|starting|opening|creating|writing|building|investigating|fetching|pulling|pushing|committing|waiting|watching|reviewing|comparing|tracing|finding|grepping|scanning|querying|continuing|proceeding|trying|cleaning|killing|stopping))\b/i;
const OPENER = /^(?:now )?let me\s+(?:just |briefly )?(?:take a (?:moment|second) to )?(?:know|be (?:clear|honest|direct|upfront|explicit)|summari[sz]e|explain|clarify|recap|answer|restate|reiterate)\b/i;
const HOUSEKEEPING = /(?:^|[._:/-])(?:watch_pull_request|unwatch_pull_request|link_pull_requests?|link_issue|t3_background_wait|taskstop|manage_task|t3_preview_close|preview_close|device_close|t3_thread_organize)$/i;
const thin = (text: string) => text.length <= 260 && !RICH.test(text) && (text.match(LISTED)?.length ?? 0) < 2;
const interim = (text: string) => text.length < 320 && !text.includes("\n\n") && !RICH.test(text) &&
  !text.match(LISTED) && INTERIM.test(text) && !OPENER.test(text);

// The reply before a thin last one that stays in the open with it, or -1.
function signedOff(rows: Data[], runs: Run[], words: string[], starts: number[], last: number) {
  const terminal = words[last]?.trim();
  if (!terminal || !thin(terminal)) return -1;
  let housekeeping = 0, calls = 0, at = last;
  for (let i = (starts[last] ?? rows.length) - 1; i >= 0; i--) {
    const m = rows[i];
    if (m.role === "user" || m.kind === "approval" || m.kind === "approval_resolved") return -1;
    if (m.kind === "thinking") continue;
    if (m.kind === "text") {
      while (at > 0 && !(starts[at - 1] <= i)) at--;
      if (!at) return -1; // The page can start with a completion mark for words outside it.
      at--;
      const text = words[at].trim();
      if (text.length < 180) {
        i = starts[at];
        continue;
      }
      if (runs[at].phase || (calls && text.length < 400)) return -1;
      return text.length >= terminal.length * 1.5 && !interim(text) ? at : -1;
    }
    const event = m.kind === "step" ? parsedBody(m) : undefined;
    if (HOUSEKEEPING.test(event?.tool?.tool ?? event?.label ?? "")) {
      if (++housekeeping > 4) return -1;
    } else if (++calls > 1) return -1;
  }
  return -1;
}

// A visual fence as an agent writes one: the opener alone on its line, at the start of the line.
export const visualFence = /^(`{3,}|~{3,})(nova-ui|html-live)[ \t]*\r?$/m;
// An inline visual in a turn: drawn before reply run `at` (after the last run when `at` is the run count).
export type PreviewRef = ({ path: string; title?: string } & ({ message_id: number } | { artifact_id: number }))
  | { artifact_id: number; title: string; language: string; pagePath?: string };
export type TurnVisual = { at: number; key: string; data: InlineV1 | PreviewRef };

// Read only the reference. Scope always comes from the open thread, never from a stored widget.
function previewRef(message_id: number, kind: string, data?: Data): PreviewRef | undefined {
  if (!data || typeof data !== "object") return;
  const { path, title, artifact_id, language } = data;
  if (kind === "file" && typeof path === "string" && path.trim() === path && !/[\\:\x00-\x1f]/.test(path) &&
      path.split("/").every((part) => part && part !== "." && part !== "..") &&
      (title === undefined || typeof title === "string")) return { path, title, message_id };
  if (kind === "artifact" && Number.isSafeInteger(artifact_id) && artifact_id > 0 &&
      typeof title === "string" && typeof language === "string") return { artifact_id, title, language };
}
export function workLog(turn: Data[], live: string, { active = false, channel = false, breaks = [], phases = [] }:
  { active?: boolean; channel?: boolean; breaks?: number[]; phases?: (Phase | undefined)[] } = {}) {
  const rows = mergeSteps(turn);
  const runs = replyRuns(rows, live, breaks, phases);
  const starts = runs.flatMap((r) => r.row === undefined ? [] : [r.row]);
  // Each visual keeps its place among the runs. The call that drew one is how the reply shows it, not later work, so
  // the words around it stay in the open.
  const visuals: TurnVisual[] = [];
  const drawn = new Map<number, TurnVisual>();
  let begun = 0;
  for (const [i, m] of rows.entries()) {
    while (starts[begun] <= i) begun++;
    if (m.kind !== "widget" || m.role === "user" || typeof m.body !== "string" || m.body.length > WIDGET_MAX) continue;
    const event = parsedBody(m);
    if (event?.type !== "widget") continue;
    const data = event.kind === "inline" ? inlineData(event.data) : previewRef(m.id, event.kind, event.data);
    if (!data) continue;
    drawn.set(i, { at: begun, key: "w" + m.id, data });
  }
  // Ignore cleanup after the last spoken run. Its answer may span several parts around previews.
  const words = runs.map((r) => withoutDirectives(r.text));
  const last = words.findLastIndex((r) => r.trim());
  const answer = active ? rows.length : starts[last] ?? rows.length;
  let end = -1;
  if (!channel) rows.forEach((m, i) => {
    if (i < answer && work(m) && !drawn.has(i + 1)) end = i;
  });
  const kept = active || channel ? -1 : signedOff(rows, runs, words, starts, last);
  // A declared answer stays in the open and declared narration folds, whatever either looks like. A reply with no phase
  // stands when nothing but cleanup follows it, or when a thin sign-off keeps it (T3 Code's rule).
  const stands = (at: number) => runs[at].phase ? runs[at].phase !== "commentary"
    : !(starts[at] <= end) || at === kept || (active && afterVisual);
  const log: StepInput[] = [];
  // Numbers index replies so a selected report stays mounted as work settles. Step ranges index the
  // same log the duration line counts, so two command groups never join across a report.
  type Boundary = { boundary: number; before?: number; after?: number };
  let boundary: Boundary | undefined;
  let compacting = false;
  const flow: (number | TurnVisual | Boundary | { from: number; to: number })[] = [];
  const reply: string[] = [], replyKeys: number[] = [], replyRows: (Data | undefined)[] = [];
  // Keep the final answer, including previews, together after cleanup and the files changed.
  const final: (number | TurnVisual | Boundary)[] = [];
  const show = (at: number) => {
    const target = !active && starts[at] > end ? final : flow;
    target.push(reply.length);
    reply.push(words[at]);
    replyKeys.push(at);
    replyRows.push(rows[starts[at]]);
  };
  const note = (step: StepInput) => {
    const previous = flow.at(-1);
    if (typeof previous === "object" && "from" in previous) previous.to++;
    else flow.push({ from: log.length, to: log.length + 1 });
    log.push(step);
  };
  const sort = (at: number) => {
    const text = words[at];
    // A visual is how the reply shows its answer, unless its agent declared the reply narration.
    if (visualFence.test(text) && runs[at].phase !== "commentary") {
      afterVisual = true;
      return show(at);
    }
    if (stands(at)) return show(at);
    if (text.trim()) note({ text, said: true });
  };
  let run = 0;
  let afterVisual = false;
  rows.forEach((m, i) => {
    if (m.kind === "compaction") {
      const event = parsedBody(m);
      compacting = event?.running === true;
      if (event?.running === false) {
        boundary = { boundary: m.id, before: event.before, after: event.after };
        (!active && i > end ? final : flow).push(boundary);
      }
      return;
    }
    if (m.kind === "compaction_reading" && boundary) {
      boundary.after = parsedBody(m)?.tokens;
      return;
    }
    const visual = drawn.get(i);
    if (visual) {
      afterVisual = true;
      visual.at = reply.length;
      visuals.push(visual);
      const target = !active && i > end ? final : flow;
      target.push(visual);
      return;
    }
    if (i === starts[run]) return sort(run++);
    if (!work(m)) return;
    const text = storedText(m);
    const step = stepInput(m, text);
    if (step.text) note(step);
  });
  flow.push(...final);
  while (run < words.length) sort(run++);
  const writing = typeof flow.at(-1) === "number";
  return { rows, log, reply, replyKeys, replyRows, visuals, flow, writing, compacting: active && compacting };
}

// Tool starts and results share a call id, even when other calls finish in between.
export function mergeSteps(rows: Data[]) {
  const calls = new Map<string, number>();
  const merged: Data[] = [];
  for (const row of rows) {
    if (row.role === "user") calls.clear();
    const plan = row.kind === "plan";
    const id = row.kind === "step" && callId(row);
    if (plan || id) {
      const key = JSON.stringify([row.run_id, plan ? null : id]);
      const prior = calls.get(key);
      if (prior !== undefined) {
        // A plan replaces the whole list at its first position, even across intervening tools.
        merged[prior] = plan ? { ...merged[prior], body: row.body } : row;
        continue;
      }
      calls.set(key, merged.length);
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
