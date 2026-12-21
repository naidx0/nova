import { createContext, isValidElement, memo, useContext, useLayoutEffect, useMemo, useRef, useState } from "react";
import Markdown, { defaultUrlTransform } from "react-markdown";
import gfm from "remark-gfm";
import { Check, Copy } from "./icons";
import { Follow, Pending, ProjectFiles, Visual, visualFence, type ProjectFileList } from "./message";
import { reasons, titleOf } from "./inline_ui";
import { fileUrlOrDrive, linkedFile, resolveFileRef } from "./file_ref";
import { formatOf, linkFace } from "./link_face";
import { marks } from "./file_marks";
// Loaded with the renderer after the first paint, so a remote thread's pictures and artifact opener need no chunk of
// their own in the launch chunk's list.
export { default as HostPicture, openArtifact, PastedPicture } from "./turn_files";
// Code inside a fenced or indented block is code to read, and code inside a link belongs to the link: neither is a
// file chip.
const PlainCode = createContext(false);
function Code({ children }: React.PropsWithChildren) {
  const ref = useRef<HTMLPreElement>(null);
  const [copied, set] = useState(false);
  return (
    <div className="code">
      <button
        title="Copy code"
        onClick={async () => {
          await navigator.clipboard.writeText(ref.current!.innerText);
          set(true);
          setTimeout(() => set(false), 1500);
        }}
      >
        {copied ? <Check /> : <Copy />}
      </button>
      <pre ref={ref}>
        <PlainCode.Provider value>{children}</PlainCode.Provider>
      </pre>
    </div>
  );
}
// A web link opens in the Browser tool, a local dev server included; a link to a file of the thread's folder opens it in
// Files; any other link goes nowhere.
export function openLink(href: string, follow: (url: string) => void, files: ProjectFileList | null) {
  if (/^https?:\/\//i.test(href)) return follow(href);
  const hit = files && linkedFile(href, files.list, files.root);
  if (hit) files.open(hit.path, hit.line);
}
// A destination warning must survive emphasis and code spans without flattening their display.
function textOf(children: React.ReactNode): string {
  if (typeof children === "string") return children;
  if (Array.isArray(children)) return children.map(textOf).join("");
  return isValidElement<React.PropsWithChildren>(children) ? textOf(children.props.children) : "";
}

// Keep the hint outside the transcript's clipped scroller. Only the active target needs layout.
let dismissDestination: (() => void) | undefined;
function destination(anchor: HTMLElement | null) {
  if (!anchor) return;
  const target = anchor;
  let close: (() => void) | undefined;
  function open() {
    const label = target.title;
    if (!label || close) return;
    const doc = target.ownerDocument;
    const view = doc.defaultView;
    if (!view) return;
    dismissDestination?.();
    const tip = doc.createElement("div");
    tip.id = "reply-destination";
    tip.className = "linkDestination";
    tip.setAttribute("role", "tooltip");
    tip.textContent = label;
    target.removeAttribute("title");
    target.setAttribute("aria-describedby", tip.id);
    doc.body.append(tip);
    const box = target.getBoundingClientRect();
    const inset = Number.parseFloat(view.getComputedStyle(tip).paddingInlineStart) || 0;
    const x = (box.left + box.right - tip.offsetWidth) / 2;
    tip.style.left = Math.max(inset, Math.min(x, view.innerWidth - tip.offsetWidth - inset)) + "px";
    const below = box.bottom + inset;
    const top = below + tip.offsetHeight + inset > view.innerHeight ? box.top - tip.offsetHeight - inset : below;
    tip.style.top = Math.max(inset, top) + "px";
    const events = new view.AbortController();
    const { signal } = events;
    close = () => {
      events.abort();
      tip.remove();
      target.removeAttribute("aria-describedby");
      if (!target.hasAttribute("title")) target.title = label;
      dismissDestination = undefined;
      close = undefined;
    };
    dismissDestination = close;
    for (const name of ["mouseleave", "blur", "click"]) target.addEventListener(name, close, { signal });
    view.addEventListener("scroll", close, { signal, capture: true });
    view.addEventListener("resize", close, { signal });
    view.addEventListener("keydown", e => { if (e.key === "Escape") close?.(); }, { signal });
  }
  target.addEventListener("mouseenter", open);
  target.addEventListener("focus", open);
  return () => {
    close?.();
    target.removeEventListener("mouseenter", open);
    target.removeEventListener("focus", open);
  };
}
// A link that names something wears its mark before its words: a GitHub page, a file by its format, a folder. Written
// as its own address it reads as the short name (a pull request's number, `notes.md:12`) and copies as the address
// (copyWritten). Words that hide the host it opens get that host beside them; a file the project cannot open is marked
// unavailable.
function Link({ href = "", children }: React.PropsWithChildren<{ href?: string }>) {
  const follow = useContext(Follow),
    files = useContext(ProjectFiles);
  const text = textOf(children);
  const face = linkFace(href, text, files);
  const plain = typeof children === "string" || (Array.isArray(children) && children.every(c => typeof c === "string"));
  const words = plain ? face?.label ?? text : undefined;
  const folder = face?.mark === "folder";
  const disabled = face?.missing || folder || (!files && !!face?.mark && face.mark !== "github");
  const Mark = face?.mark && marks[face.mark];
  const mark = Mark && <Mark className="linkMark" />;
  // The mark keeps the first letter on its line, so it never ends one alone.
  const first = words && Array.from(words)[0];
  return (
    <a
      href={href}
      ref={destination}
      title={face?.title ?? href}
      className={face ? "mdLink" : undefined}
      data-mark={face?.mark}
      aria-disabled={disabled || undefined}
      data-copy={!plain || face?.label === undefined ? undefined : text}
      tabIndex={disabled ? -1 : undefined}
      onClick={(e) => {
        e.preventDefault();
        if (!disabled) openLink(href, follow, files);
      }}
    >
      {mark && first ? (
        <>
          <span className="mdHead">{mark}{first}</span>
          {words!.slice(first.length)}
        </>
      ) : (
        <>
          {mark}
          <PlainCode.Provider value>{children}</PlainCode.Provider>
        </>
      )}
      {face?.host && <span className="linkHost">{face.host}</span>}
    </a>
  );
}
// A link drawn by a short label copies as the reply wrote it: plain text gets the address back, and rich text keeps
// the label on its link. Any other selection copies as the browser would.
export function copyWritten(e: Pick<React.ClipboardEvent<HTMLElement>, "currentTarget" | "clipboardData" | "preventDefault">) {
  const doc = e.currentTarget.ownerDocument,
    picked = doc.getSelection();
  if (!picked || picked.isCollapsed || !picked.rangeCount) return;
  const part = picked.getRangeAt(0).cloneContents();
  for (const hint of part.querySelectorAll(".linkHost")) hint.remove();
  const short = part.querySelectorAll<HTMLElement>("[data-copy]");
  if (!short.length) return;
  const rich = doc.createElement("div");
  rich.append(part.cloneNode(true));
  for (const svg of rich.querySelectorAll("svg")) svg.remove();
  for (const link of short) link.replaceWith(link.dataset.copy!);
  // Laid out off screen, so its text keeps the line breaks between paragraphs.
  const plain = doc.createElement("div");
  plain.className = "copyText";
  plain.append(part);
  doc.body.append(plain);
  const said = plain.innerText ?? plain.textContent;
  plain.remove();
  e.clipboardData.setData("text/plain", said);
  e.clipboardData.setData("text/html", rich.innerHTML);
  e.preventDefault();
}
// Inline code that names one of the project's files opens it in Files, with its format's mark inside the chip; anything
// else stays plain code.
export function FileCode({ text, files }: { text: string; files: ProjectFileList }) {
  const hit = resolveFileRef(text, files.list);
  if (!hit) return <code>{text}</code>;
  const format = formatOf(hit.path);
  const Mark = marks[format];
  const path = hit.path + (hit.line ? ":" + hit.line : "");
  return (
    <button type="button" className="fileRef" ref={destination} title={path} data-mark={format} onClick={() => files.open(hit.path, hit.line)}>
      <code><Mark className="chipMark" />{text}</code>
    </button>
  );
}
function InlineCode({ className, children }: React.PropsWithChildren<{ className?: string }>) {
  const plain = useContext(PlainCode),
    files = useContext(ProjectFiles);
  if (plain || !files || typeof children !== "string") return <code className={className}>{children}</code>;
  return <FileCode text={children} files={files} />;
}
// A `file:` URL or a drive-letter path names a file for Link to open (the window itself never navigates); every other
// scheme keeps react-markdown's own allow list.
const keepUrl = (url: string) => (fileUrlOrDrive.test(url) ? url : defaultUrlTransform(url));
const plugins = [gfm],
  components = {
    p: Paragraph,
    pre: Code,
    code: InlineCode,
    a: Link,
    img: function Embed({ src, alt }: { src?: string; alt?: string }) {
      // An image inside a link belongs to that link. Never fetch a reply's images on render.
      const nested = useContext(PlainCode);
      return !src || nested ? <span>{alt}</span> : <Link href={src}>{alt || src}</Link>;
    },
  };
// A reply is drawn block by block so that, while it streams, only its last block is parsed again each frame: the
// blocks before it keep their text, so React skips them and their DOM (and any selection in it) is left alone.
// A blank line splits two blocks only where the next line cannot continue the one before (indented text, a list
// marker or a digit that may become one), never inside a fence. Reference definitions and raw HTML can reach across
// blank lines, so a reply with either outside its fences is drawn whole; markup inside a fence is only code.
const whole = /^ {0,3}(?:<|\[[^\]]+\]:)/m;
const fenceMark = (line: string) => /^ {0,3}(`{3,}|~{3,})/.exec(line)?.[1];
const closes = (line: string, fence: string) => {
  const mark = fenceMark(line);
  return !!mark && mark[0] === fence[0] && mark.length >= fence.length && !line.trim().slice(mark.length).trim();
};
function splitBlocks(text: string) {
  const lines = text.split("\n"),
    out: string[] = [],
    prose: string[] = [];
  let start = 0,
    fence = "";
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    const mark = fenceMark(line);
    if (fence) {
      if (closes(line, fence)) fence = "";
      continue;
    }
    if (i > start && !lines[i - 1].trim() && /^[^\s\-*+\d]/.test(line)) {
      out.push(lines.slice(start, i).join("\n"));
      start = i;
    }
    if (mark) fence = mark;
    else prose.push(line);
  }
  out.push(lines.slice(start).join("\n"));
  return whole.test(prose.join("\n")) ? null : out;
}
export function blocks(text: string): string[] {
  return splitBlocks(text) ?? [text];
}

// Only the last block can still change on append. Keep the cache local to one reply. A reference
// label may span blank lines, so never commit a prefix containing the start of one.
export function createBlockParser() {
  let previous = "", offset = 0;
  const done: string[] = [];
  return (text: string) => {
    if (!text.startsWith(previous)) {
      done.length = 0;
      offset = 0;
    }
    previous = text;
    const tail = splitBlocks(text.slice(offset));
    if (!tail) return [text];
    const result = done.concat(tail);
    for (let i = 0; i < tail.length - 1; i++) {
      if (/^ {0,3}\[/m.test(tail[i])) break;
      done.push(tail[i]);
      offset += tail[i].length + 1;
    }
    return result;
  };
}
// A block's visual fences, split out of its prose. A fence is a visual once its closing line is complete: followed by
// more of the reply, or the reply has finished. Until then it is pending; a finished reply that never closed it
// shows it as code. An opener still being written is ordinary text until its line ends.
export type Piece = { text: string } | { ui: string; state: "closed" | "pending" | "unclosed"; fence: string };
export function pieces(block: string, last: boolean, streaming: boolean): Piece[] {
  const lines = block.split("\n"),
    out: Piece[] = [];
  const open = (i: number) => !(last && streaming && i === lines.length - 1);
  let start = 0,
    fence = "",
    ui = -1;
  const prose = (end: number) => {
    const text = lines.slice(start, end).join("\n");
    if (text.trim()) out.push({ text });
  };
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (fence) {
      if (!closes(line, fence)) continue;
      if (ui >= 0) {
        const body = lines.slice(ui + 1, i).join("\n");
        prose(ui);
        if (!open(i)) {
          out.push({ ui: body, state: "pending", fence: lines.slice(ui).join("\n") });
          return out;
        }
        out.push({ ui: body, state: "closed", fence: lines.slice(ui, i + 1).join("\n") });
        start = i + 1;
      }
      fence = "";
      ui = -1;
      continue;
    }
    const mark = fenceMark(line);
    if (!mark) continue;
    fence = mark;
    if (visualFence.test(line) && /^[`~]/.test(line) && open(i)) ui = i;
  }
  if (ui >= 0) {
    prose(ui);
    out.push({ ui: lines.slice(ui + 1).join("\n"), state: streaming ? "pending" : "unclosed", fence: lines.slice(ui).join("\n") });
    return out;
  }
  prose(lines.length);
  return out;
}
const Live = createContext(false);
const Block = memo(function Block({ text, live = false }: { text: string; live?: boolean }) {
  return (
    <Live.Provider value={live}>
      <Markdown skipHtml remarkPlugins={plugins} components={components} urlTransform={keepUrl}>
        {text}
      </Markdown>
    </Live.Provider>
  );
});
// A fence's visual: its source never changes once it closed, so the card keeps its frame and its controls' values.
const Fence = memo(function Fence({ source }: { source: string }) {
  const data = useMemo(() => ({ v: 1 as const, title: titleOf(source), html: source }), [source]);
  return <Visual data={data} />;
});
const InlineBlock = memo(function InlineBlock({ text, streaming }: { text: string; streaming: boolean }) {
  return (
    pieces(text, true, streaming).map((p, j) =>
      "text" in p ? (
        <Block key={j} text={p.text} live={streaming} />
      ) : p.state === "closed" ? (
        <Fence key={j} source={p.ui} />
      ) : p.state === "pending" ? (
        <Pending key={j} />
      ) : (
        <div key={j}>
          <p className="genuiReason" role="status">{reasons.unclosed}</p>
          <Block text={p.fence} />
        </div>
      ),
    )
  );
});
// Short tables under sibling headings are parts of one answer, and read best side by side while the reply has room
// for each at the width it reads well at; narrower, they stack as written (the stylesheet decides, from that width).
// A unit is a heading with its table right under it, in one block or two. Only a run of two or more units at one
// heading level, with nothing between them, shares a row: prose, lone tables and tables of 5 or more columns, more
// than 12 rows or long text keep the column.
const headingLine = /^ {0,3}(#{1,6})[ \t]+\S/;
const ruleRow = /^ {0,3}\|?\s*:?-+:?\s*(?:\|\s*:?-+:?\s*)*\|?\s*$/;
const cells = (row: string) => row.trim().replace(/^\|/, "").replace(/(?<!\\)\|$/, "").split(/(?<!\\)\|/);
const shown = (cell: string) => cell.replace(/\[([^\]]*)\]\([^)]*\)/g, "$1").replace(/[*`~]/g, "").trim();
// A cell past this many characters wraps in its column. A table's character is about 0.72ch of the reply's text and
// the space between its columns 2.5ch; a row holds tables of up to 36ch each, two of them in the widest reply column.
const wrapAt = 22, glyph = 0.72, between = 2.5, roomFor = 36;
function shortTable(rows: string[]) {
  // Lists, headings, quotes and fences can interrupt a GFM table even when they contain pipes.
  if (rows.length < 2 || rows.length > 14 || !ruleRow.test(rows[1])) return null;
  if (rows.some((r, i) => i !== 1 && (!r.includes("|") ||
    /^(?: {4}|\t| {0,3}(?:#{1,6}\s|>|[-+*]\s|\d{1,9}[.)]\s|`{3}|~{3}))/.test(r)))) return null;
  const width = cells(rows[1]).map(() => 0);
  if (width.length > 4 || cells(rows[0]).length !== width.length) return null;
  for (const row of [rows[0], ...rows.slice(2)])
    cells(row).forEach((c, i) => {
      if (i < width.length) width[i] = Math.max(width[i], shown(c).length);
    });
  // Only allow wrapping when sizing a short table. Capping first would admit any two-column table.
  const measure = (columns: number[]) => Math.ceil(columns.reduce((a, b) => a + b, 0) * glyph + (columns.length - 1) * between);
  return measure(width) <= roomFor ? measure(width.map((w) => Math.min(wrapAt, w))) : null;
}
// Blank lines inside a block can separate a table from a list or a paragraph starting with a digit.
const linesOf = (block: string) => block.trimEnd().replace(/^(?:[ \t]*\r?\n)+/, "").split("\n");
function unitAt(list: string[], i: number) {
  // Most blocks open with no heading, and a streaming reply asks again every frame.
  if (!headingLine.test(list[i].trimStart())) return null;
  const first = linesOf(list[i]);
  const level = headingLine.exec(first[0] ?? "")?.[1].length;
  if (!level) return null;
  const size = first.length > 1 ? 1 : 2;
  const rows = size === 1 ? first.slice(1) : linesOf(list[i + 1] ?? "");
  // Reserve the heading before a streaming delimiter arrives. Unrelated prose stays in its own block.
  if (!rows[0]?.includes("|") || !rows[1]?.includes("|") || !ruleRow.test(rows[1])) return { size: 1, level, ch: null };
  return { size, level, ch: shortTable(rows) };
}
// Keep a growing table in its final section so selecting text survives the switch to a grid.
type Part = { at: number; blocks: string[]; ch?: number; growing?: boolean; fullLast?: boolean };
function layout(list: string[], settled: number, startedLive: boolean): Part[] {
  const out: Part[] = [];
  for (let i = 0; i < list.length; ) {
    const run: string[][] = [];
    let j = i, level = 0, ch = 0, fullLast = false;
    while (j < list.length) {
      const unit = unitAt(list, j);
      if (!unit || (run.length && unit.level !== level)) break;
      // A table that grows too long keeps the same parent, but takes a full row and ends this group.
      if (unit.ch === null && !startedLive) break;
      run.push(list.slice(j, j + unit.size));
      level = unit.level;
      j += unit.size;
      if (unit.ch === null || j > settled) {
        fullLast = true;
        break;
      }
      ch = Math.max(ch, unit.ch);
    }
    if (run.length > 1 || (startedLive && run.length === 1)) {
      const grid = run.length > (fullLast ? 2 : 1);
      out.push({ at: i, blocks: run.map((r) => r.join("\n")), ch: grid ? ch : 0, growing: j > settled, fullLast });
      i = j;
    } else out.push({ at: i, blocks: [list[i++]] });
  }
  return out;
}
// Pace only parsed prose. A new delivery pays off the last one, and even a large
// paste catches up within eight frames at 60 Hz. Never split a grapheme.
function proseStops(previous: string, text: string) {
  const added = text.length - previous.length;
  if (added < 5 || !previous || !text.startsWith(previous) ||
      typeof document === "undefined" || document.documentElement.dataset.motion === "low" ||
      matchMedia("(prefers-reduced-motion: reduce)").matches) return [];
  const tail = new Intl.Segmenter().segment(text.slice(previous.length));
  const stride = Math.ceil(added / 9);
  const stops: number[] = [];
  for (let i = stride; i < added; i += stride) {
    const at = tail.containing(i)!.index;
    if (at && previous.length + at !== stops.at(-1)) stops.push(previous.length + at);
  }
  return stops;
}

function Paragraph({ children }: React.PropsWithChildren) {
  const streaming = useContext(Live);
  const text = typeof children === "string" ? children : "";
  const [batch, setBatch] = useState({ text, stops: [] as number[] });
  const [step, setStep] = useState(0);

  useLayoutEffect(() => {
    if (!streaming || !batch.stops.length) return;
    const start = performance.now();
    const motion = matchMedia("(prefers-reduced-motion: reduce)");
    let frame = requestAnimationFrame(advance);
    function advance(now: number) {
      const next = motion.matches ? batch.stops.length
        : Math.min(batch.stops.length, Math.max(0, Math.round((now - start) * 60 / 1000)));
      setStep(next);
      if (next < batch.stops.length) frame = requestAnimationFrame(advance);
    }
    return () => cancelAnimationFrame(frame);
  }, [batch, streaming]);
  if (batch.text !== text) {
    const stops = streaming ? proseStops(batch.text, text) : [];
    setBatch({ text, stops });
    if (step) setStep(0);
    return <p>{children}</p>;
  }
  if (!batch.stops.length) return <p>{children}</p>;
  // Append sibling text nodes. Replacing the selected prefix clears Chromium's selection.
  const ends = [...batch.stops, text.length];
  return <p>{ends.slice(0, streaming ? step + 1 : ends.length).map((end, i) => text.slice(ends[i - 1] ?? 0, end))}</p>;
}

export default memo(function Reply({ text, inline = false, streaming = false }: { text: string; inline?: boolean; streaming?: boolean }) {
  const parse = useMemo(createBlockParser, []);
  const [startedLive] = useState(streaming);
  const list = streaming ? parse(text) : blocks(text);
  const draw = (b: string, key: number, live: boolean) => inline
    ? <InlineBlock key={key} text={b} streaming={live} />
    : <Block key={key} text={b} live={live} />;
  return layout(list, streaming ? list.length - 1 : list.length, startedLive).map((p) => p.ch === undefined
    ? draw(p.blocks[0], p.at, streaming && p.at === list.length - 1)
    : (
      <div key={"tables" + p.at} className={p.ch ? "mdTables" : undefined}
        style={p.ch ? { "--tables-min": p.ch + "ch" } as React.CSSProperties : undefined}>
        {p.blocks.map((b, k) => {
          const last = k === p.blocks.length - 1;
          return <section key={k} style={last && p.fullLast ? { gridColumn: "1 / -1" } : undefined}>
            {draw(b, 0, last && !!p.growing)}
          </section>;
        })}
      </div>
    ));
});
