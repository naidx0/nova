// A file drawn by its type, from the Files tab, a turn's changed files or an artifact chip: pictures, drawings, PDFs,
// films, sounds, tables, JSON, Markdown and Jupyter notebooks. Loaded the first time one opens, with its stylesheet
// (workbench.tsx). Every read goes through the engine, which keeps a thread's files inside its folder and checks
// their bytes against their names; a thread another computer runs is read from there, never from this disk.
import { OutputCard } from "./output_menu";
import { useContext, useEffect, useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { call, readHtmlPage, reason, type Data, type Panel, type DesktopRpc } from "./api";
import { Host, Message, type PreviewRef } from "./message";
import { FileRefresh } from "./message_base";
import { blockPage, BlockView } from "./blocks";
import { HOST_OFFLINE, openArtifact } from "./turn_files";
import { Browser } from "./workbench";
import { binaryKind, fileKind, fileType, type FileKind } from "./file_kind";
import { Artifact, ExternalLink, FolderOpen, PanelRight } from "./icons";
import {
  columnWidths,
  decodeBase64,
  formatBytes,
  FRAME_TOKENS,
  frameDocument,
  highlight,
  JSON_CHILDREN,
  numericColumns,
  parseDelimited,
  parseJsonl,
  parseNotebook,
  PREVIEW_MAX,
  preview,
  summary,
  svgSource,
  type Cell,
  type CellOutput,
  type Notebook,
} from "./file_parse";

export type Located = DesktopRpc["file_locate"][1];
export type Loaded =
  | { state: "ready"; bytes: Uint8Array<ArrayBuffer>; local?: Located }
  | { state: "large"; local: Located }
  | { state: "failed"; error: string; local?: Located };
type Ask = (method: string, params: Data) => Promise<any>;
const NOT_ITS_TYPE = "That file is not the type its name says.";
const GUEST_TEXT = "Pictures, PDFs, films and sounds open on the computer that hosts this thread.";
const where = (scope: Data) => ({ thread: scope.thread, project: scope.project });

// A file's bytes for its preview. On this computer the engine finds it first (inside the folder, never a secret, its
// size), so a file past the cap is never read; another computer's thread is read from there; a guest of a shared
// thread reads text only, through the host. Bytes the engine calls another type than the name's are not drawn.
// Read again (`last` is what the view shows), a file that has not changed keeps `last`'s bytes, so the view stays as it
// is: on this computer known by its size and time without reading it, elsewhere by its bytes.
export async function loadFile(scope: Data, path: string, elsewhere: boolean, ask: Ask = call, last?: Loaded): Promise<Loaded> {
  const kind = fileKind(path);
  const shown = last?.state === "ready" ? last : undefined;
  const sameFile = (local?: Located) => shown?.local?.path === local?.path && shown?.local?.modified === local?.modified
    && shown?.local?.opens === local?.opens && shown?.local?.probe === local?.probe;
  const kept = (bytes: Uint8Array<ArrayBuffer>, local?: Located): Loaded =>
    !shown || !sameBytes(shown.bytes, bytes) ? { state: "ready", bytes, local }
      : sameFile(local) ? shown : { ...shown, local };
  let local: Located | undefined;
  try {
    if (scope.session) {
      if (kind && binaryKind(kind)) return { state: "failed", error: GUEST_TEXT };
      const read = await ask("session.files.read", { ...scope, name: path });
      return kept(new TextEncoder().encode(String(read.after)));
    }
    if (!elsewhere) local = await ask("file_locate", { ...where(scope), path });
    if (local && local.size > PREVIEW_MAX) return { state: "large", local };
    if (local?.modified != null && sameFile(local) && shown?.local?.size === local.size)
      return shown;
    const file = await ask("thread_file", { ...where(scope), path });
    if (file.mime !== fileType(path)) return { state: "failed", error: NOT_ITS_TYPE, local };
    return kept(decodeBase64(file.data), local);
  } catch (e) {
    return { state: "failed", error: reason(e), local };
  }
}
const sameBytes = (a: Uint8Array, b: Uint8Array) => a.length === b.length && a.every((v, i) => v === b[i]);

const decode = (bytes: Uint8Array) => new TextDecoder().decode(bytes);
const dataUrl = (mime: string, bytes: Uint8Array) => {
  let text = "";
  for (let i = 0; i < bytes.length; i += 0x8000) text += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return "data:" + mime + ";base64," + btoa(text);
};
const extensionOf = (path: string) => (/\.([^./\\]+)$/.exec(path)?.[1] ?? "").toUpperCase();
const nameOf = (path: string) => path.split(/[\\/]/).at(-1) || path;
// Whether the window is dark now, following a theme flip.
function useDark() {
  const read = () => typeof document !== "undefined" && document.documentElement.dataset.theme === "dark";
  const [dark, set] = useState(read);
  useEffect(() => {
    const watch = new MutationObserver(() => set(read()));
    watch.observe(document.documentElement, { attributeFilter: ["data-theme"] });
    return () => watch.disconnect();
  }, []);
  return dark;
}

// Open with the system's own app, and Show in folder: a file on this computer only, and Open only for what the engine
// says may open (never a program or a script). In a file's bar they are icons, so a narrow pane keeps its toggle and
// name; a card says them in words.
export function SystemActions({ scope, path, local, icons }: { scope: Data; path: string; local?: Located; icons?: boolean }) {
  const [error, fail] = useState("");
  if (!local) return null;
  const run = (how: "openFile" | "showFile") =>
    void window.nova[how]({ ...where(scope), path }).then(() => fail(""), (e) => fail(reason(e)));
  const action = (how: "openFile" | "showFile", label: string, Icon: React.ComponentType) =>
    icons ? (
      <button type="button" className="artAct" title={label} aria-label={label} onClick={() => run(how)}><Icon /></button>
    ) : (
      <button type="button" onClick={() => run(how)}>{label}</button>
    );
  return (
    <span className="fileActions">
      {error && <span className="fileActionError" role="status" title={error}>{error}</span>}
      {local.opens && action("openFile", "Open with system app", ExternalLink)}
      {action("showFile", "Show in folder", FolderOpen)}
    </span>
  );
}

// A file there is no preview for, or one past the cap: what it is, how large, and the system's ways to open it.
function Card({ scope, path, local, title, detail }: { scope: Data; path: string; local?: Located; title: string; detail: string }) {
  return (
    <div className="fileCard" role="status">
      <b>{title}</b>
      <p>{detail}</p>
      <SystemActions scope={scope} path={path} local={local} />
    </div>
  );
}

// The editor could not open a file as text: a binary file, or text past the editor's 1 MB. On this computer the card
// says which, with its size, and offers the system's own app; elsewhere it says why as the engine did.
const EDITOR_MAX = 1024 * 1024;
export function FileCard({ scope, path, error }: { scope: Data; path: string; error: string }) {
  const elsewhere = !!useContext(Host) || !!scope.session;
  const [local, find] = useState<Located>();
  useEffect(() => {
    if (elsewhere) return;
    let live = true;
    void call("file_locate", { ...where(scope), path }).then((f: Located) => live && find(f), () => {});
    return () => {
      live = false;
    };
  }, [path, scope.thread, scope.project, elsewhere]);
  if (!local) return <div className="fileCard" role="status"><p>{error}</p></div>;
  const ext = extensionOf(path);
  return local.size > EDITOR_MAX ? (
    <Card scope={scope} path={path} local={local} title="Too large to open as text"
      detail={formatBytes(local.size) + ": the editor opens text files up to 1 MB."} />
  ) : (
    <Card scope={scope} path={path} local={local} title={"No preview for " + (ext ? ext + " files" : "this file")}
      detail={(ext ? ext + " file, " : "") + formatBytes(local.size)} />
  );
}

// A picture, fitted to the pane or at its own size (a click toggles), over a checkerboard so transparency shows.
export function Picture({ src, name }: { src: string; name: string }) {
  const [actual, zoom] = useState(false);
  const [size, measure] = useState<[number, number]>();
  return (
    <div className="picturePane">
      <div className="pictureBar">
        <span className="muted">{size ? size[0] + " × " + size[1] : ""}</span>
        <span className="seg" role="group" aria-label="Zoom">
          <button type="button" aria-pressed={!actual} onClick={() => zoom(false)}>Fit</button>
          <button type="button" aria-pressed={actual} onClick={() => zoom(true)}>100%</button>
        </span>
      </div>
      <div className="pictureStage scroll" data-actual={actual || undefined}>
        <img src={src} alt={name} decoding="async" onClick={() => zoom(!actual)}
          onLoad={(e) => measure([e.currentTarget.naturalWidth, e.currentTarget.naturalHeight])} />
      </div>
    </div>
  );
}

// A film or a sound from its bytes, with the system's own controls.
function Media({ bytes, mime, kind }: { bytes: Uint8Array<ArrayBuffer>; mime: string; kind: "video" | "audio" }) {
  const [src, setSrc] = useState<string>();
  useEffect(() => {
    const url = URL.createObjectURL(new Blob([bytes], { type: mime }));
    setSrc(url);
    return () => URL.revokeObjectURL(url);
  }, [bytes, mime]);
  return (
    <div className="mediaStage">
      {kind === "video" ? <video src={src} controls preload="metadata" /> : <audio src={src} controls preload="metadata" />}
    </div>
  );
}

// A PDF in Chromium's own viewer, drawn over the pane from a private file the host writes (pages, zoom, search).
function Pdf({ bytes, name }: { bytes: Uint8Array<ArrayBuffer>; name: string }) {
  const [doc, open] = useState<string>();
  const [error, fail] = useState("");
  useEffect(() => {
    let live = true;
    void window.nova.previewDocument(bytes, name).then((url) => live && open(url), (e) => live && fail(reason(e)));
    return () => {
      live = false;
    };
  }, [bytes, name]);
  if (error) return <p className="fileNote">{error}</p>;
  return doc ? <div className="pdfStage"><Browser doc={doc} hidden={false} /></div> : <small>Opening PDF...</small>;
}

const ROW = 28;
// A CSV or TSV: the first row as a header that stays, each column as wide as its cells (up to 40 characters), numbers
// right-aligned, and only the rows in view drawn, so a table of a hundred thousand rows scrolls as lightly as ten.
export function Table({ text, sep }: { text: string; sep: "," | "\t" }) {
  const { rows, truncated } = useMemo(() => parseDelimited(text, sep), [text, sep]);
  const widths = useMemo(() => columnWidths(rows), [rows]);
  const numeric = useMemo(() => numericColumns(rows), [rows]);
  const scroller = useRef<HTMLDivElement>(null);
  const header = rows[0];
  const count = Math.max(0, rows.length - 1);
  const lines = useVirtualizer({ count, getScrollElement: () => scroller.current, estimateSize: () => ROW, overscan: 16 });
  if (!header) return <p className="fileNote">Empty table</p>;
  // Every row is its own grid on the same columns, so the header and the rows in view line up.
  const columns = { "--cols": "5ch " + widths.map((w) => w + 3 + "ch").join(" ") } as React.CSSProperties;
  const cells = (row: string[], head: boolean) =>
    widths.map((_, c) => {
      const value = row[c] ?? "";
      const first = value.split(/\r?\n/, 1)[0];
      return (
        <span key={c} className={head ? "th" : "td"} data-num={(!head && numeric[c]) || undefined} title={value || undefined}>
          {first + (first.length < value.length ? " …" : "")}
        </span>
      );
    });
  return (
    <div className="tablePane">
      <div className="tableScroll scroll" ref={scroller}>
        <div className="tableGrid" style={columns}>
          <div className="tableHead" role="row"><span className="rowNo" />{cells(header, true)}</div>
          <div className="tableBody" style={{ "--total": lines.getTotalSize() + "px" } as React.CSSProperties}>
            {lines.getVirtualItems().map((v) => (
              <div key={v.key} className="tableRow" role="row" style={{ transform: "translateY(" + v.start + "px)" }}>
                <span className="rowNo">{v.index + 1}</span>
                {cells(rows[v.index + 1], false)}
              </div>
            ))}
          </div>
        </div>
      </div>
      <p className="tableFoot muted">
        {truncated && "Preview truncated. Showing "}{count === 1 ? "1 row" : count.toLocaleString("en-US") + " rows"}, {widths.length === 1 ? "1 column" : widths.length + " columns"}
      </p>
    </div>
  );
}

// One value of a JSON tree: an object or array folds, showing its first children and the rest a click away.
function Node({ label, value, depth }: { label?: string; value: unknown; depth: number }) {
  const branch = !!value && typeof value === "object";
  const [open, set] = useState(depth < 1);
  const [limit, more] = useState(JSON_CHILDREN);
  const key = label === undefined ? null : <span className="jsonKey">{label}: </span>;
  if (!branch) {
    const kind = value === null ? "null" : typeof value;
    return <div className="jsonLine">{key}<span className="jsonValue" data-kind={kind}>{JSON.stringify(value)}</span></div>;
  }
  const entries = Array.isArray(value) ? value.map((v, i) => [String(i), v] as const) : Object.entries(value as object);
  return (
    <div className="jsonBranch">
      <button type="button" className="jsonLine jsonToggle" aria-expanded={open} onClick={() => set(!open)}>
        <span className="jsonCaret" aria-hidden />{key}<span className="muted">{open ? summary(value) : preview(value)}</span>
      </button>
      {open && (
        <div className="jsonKids">
          {entries.slice(0, limit).map(([k, v]) => <Node key={k} label={k} value={v} depth={depth + 1} />)}
          {entries.length > limit && (
            <button type="button" className="jsonMore" onClick={() => more(limit + JSON_CHILDREN)}>
              Show {Math.min(JSON_CHILDREN, entries.length - limit)} more of {entries.length - limit}
            </button>
          )}
        </div>
      )}
    </div>
  );
}
function Json({ text }: { text: string }) {
  const parsed = useMemo(() => {
    try {
      return { value: JSON.parse(text) as unknown };
    } catch (e) {
      return { error: reason(e) };
    }
  }, [text]);
  if ("error" in parsed) return <p className="fileNote">Not valid JSON: {parsed.error}. Source shows it as it is.</p>;
  return <div className="jsonTree scroll"><Node value={parsed.value} depth={0} /></div>;
}
// JSON Lines: each line folded to a row, only the rows in view drawn; a line that does not parse says why.
function JsonLines({ text }: { text: string }) {
  const { lines, truncated } = useMemo(() => parseJsonl(text), [text]);
  const scroller = useRef<HTMLDivElement>(null);
  const rows = useVirtualizer({ count: lines.length, getScrollElement: () => scroller.current, estimateSize: () => ROW, overscan: 12 });
  return (
    <>
      {truncated && <p className="tableFoot muted">Preview truncated. Showing {lines.length.toLocaleString("en-US")} records.</p>}
      <div className="jsonTree scroll" ref={scroller}>
        <div className="jsonlBody" style={{ "--total": rows.getTotalSize() + "px" } as React.CSSProperties}>
          {rows.getVirtualItems().map((v) => {
            const l = lines[v.index];
            return (
              <div key={v.key} ref={rows.measureElement} data-index={v.index} className="jsonlRow" style={{ transform: "translateY(" + v.start + "px)" }}>
                <span className="rowNo">{l.line}</span>
                {l.error ? <span className="jsonError" title={l.text}>{l.error}</span> : <Node value={l.value} depth={1} />}
              </div>
            );
          })}
        </div>
      </div>
    </>
  );
}

// A notebook's HTML output, in a frame that runs nothing: no allow-scripts, and its own policy loads only inline
// styles and data: pictures. allow-same-origin only lets the window measure its height; with no script in the frame
// nothing in it can reach the window.
function HtmlFrame({ html }: { html: string }) {
  const dark = useDark();
  const [height, size] = useState(120);
  const doc = useMemo(() => {
    const style = typeof getComputedStyle === "function" ? getComputedStyle(document.documentElement) : undefined;
    const tokens = Object.fromEntries(FRAME_TOKENS.map((t) => [t, style?.getPropertyValue(t).trim() ?? ""]));
    return frameDocument(html, tokens, dark);
  }, [html, dark]);
  return (
    <iframe className="nbFrame" title="Output" sandbox="allow-same-origin" srcDoc={doc} style={{ height }}
      onLoad={(e) => size(Math.min(600, Math.max(24, e.currentTarget.contentDocument?.documentElement.scrollHeight ?? 120)))} />
  );
}
function Code({ text, language }: { text: string; language: string }) {
  const tokens = useMemo(() => highlight(text, language), [text, language]);
  return <pre className="nbCode">{tokens.map((t, i) => (t.kind ? <span key={i} className={"tok-" + t.kind}>{t.text}</span> : t.text))}</pre>;
}
function Output({ out }: { out: CellOutput }) {
  switch (out.kind) {
    case "text":
      return <pre className="nbOut" data-stderr={out.stderr || undefined}>{out.text}</pre>;
    case "error":
      return <pre className="nbOut" data-error>{out.text}</pre>;
    case "image":
      return <img className="nbPicture" src={out.src} alt="Output" decoding="async" />;
    case "html":
      return <HtmlFrame html={out.html} />;
    case "markdown":
      return <div className="nbMarkdown"><Message user={false} text={out.text} /></div>;
  }
}
function NotebookCell({ cell, language }: { cell: Cell; language: string }) {
  if (cell.kind === "markdown") return <div className="nbCell nbMarkdown"><Message user={false} text={cell.source} /></div>;
  if (cell.kind === "raw") return <div className="nbCell"><pre className="nbOut">{cell.source}</pre></div>;
  return (
    <div className="nbCell">
      <div className="nbIn">
        <span className="nbCount">[{cell.count ?? " "}]</span>
        <Code text={cell.source} language={language} />
      </div>
      {cell.outputs.map((o, i) => <Output key={i} out={o} />)}
    </div>
  );
}
export function NotebookView({ notebook }: { notebook: Notebook }) {
  return (
    <div className="notebook scroll">
      {notebook.truncated && <p className="tableFoot muted" role="status">Preview truncated. Some cells or outputs are hidden.</p>}
      {notebook.cells.map((c, i) => <NotebookCell key={i} cell={c} language={notebook.language} />)}
    </div>
  );
}
function NotebookText({ text }: { text: string }) {
  const parsed = useMemo(() => {
    try {
      return { notebook: parseNotebook(text) };
    } catch (e) {
      return { error: reason(e) };
    }
  }, [text]);
  return "error" in parsed ? <p className="fileNote">{parsed.error}. Source shows it as it is.</p> : <NotebookView notebook={parsed.notebook} />;
}

function View({ kind, path, bytes, hidden }: { kind: FileKind; path: string; bytes: Uint8Array<ArrayBuffer>; hidden: boolean }) {
  const text = useMemo(() => (binaryKind(kind) ? "" : decode(bytes)), [bytes, kind]);
  const mime = fileType(path)!;
  switch (kind) {
    case "image":
      return <Picture src={dataUrl(mime, bytes)} name={nameOf(path)} />;
    case "svg":
      return <Picture src={svgSource(text)} name={nameOf(path)} />;
    case "pdf":
      // Expand can replace the host's only private PDF while Files stays mounted behind it.
      return hidden ? null : <Pdf bytes={bytes} name={nameOf(path)} />;
    case "video":
    case "audio":
      return <Media bytes={bytes} mime={mime} kind={kind} />;
    case "csv":
    case "tsv":
      return <Table text={text} sep={kind === "csv" ? "," : "\t"} />;
    case "json":
      return <Json text={text} />;
    case "jsonl":
      return <JsonLines text={text} />;
    case "markdown":
      return <div className="scroll artifactPage"><Message user={false} text={text} /></div>;
    case "notebook":
      return <NotebookText text={text} />;
  }
}

// A file by its type. Text kinds (a drawing, a table, JSON, Markdown, a notebook) have Preview and Source: Source is
// the editor when the caller gives one (`source`), else the text as it is. `text` is an artifact's own text, drawn in
// place of the file. `head` is what the bar shows first.
export default function FilePreview({ path, scope, rev = 0, hidden, text, head, source, compact, start = "preview" }: {
  path: string;
  scope: Data;
  rev?: number;
  hidden: boolean;
  text?: string;
  head?: React.ReactNode;
  source?: (bar: React.ReactNode, draft: React.Ref<() => string | undefined>) => React.ReactNode;
  compact?: boolean;
  start?: "preview" | "source";
}) {
  const kind = fileKind(path)!;
  const fileRefresh = useContext(FileRefresh);
  const elsewhere = !!useContext(Host) || !!scope.session;
  const [mode, choose] = useState(start);
  const [visited, visit] = useState(start === "source");
  const draft = useRef<() => string | undefined>(null);
  const [buffer, showBuffer] = useState<Uint8Array<ArrayBuffer>>();
  function previewDraft() {
    const value = draft.current?.();
    showBuffer(value === undefined ? undefined : new TextEncoder().encode(value));
    choose("preview");
  }
  const [loaded, load] = useState<Loaded>();
  const given = useMemo(() => (text === undefined ? undefined : new TextEncoder().encode(text)), [text]);
  const shown = useRef<Loaded>(undefined);
  shown.current = loaded;
  useEffect(() => {
    if (given) return;
    let live = true;
    void loadFile(scope, path, elsewhere, call, shown.current).then((r) => live && load(r));
    return () => {
      live = false;
    };
  }, [given, path, scope.thread, scope.project, scope.session, elsewhere, rev, fileRefresh]);
  const now: Loaded | undefined = given ? { state: "ready", bytes: given } : loaded;
  const local = compact ? undefined : now?.local;
  const toggle = !binaryKind(kind) && (!compact || now?.state === "ready") && (
    <span className="seg fileMode" role="group" aria-label="View">
      <button type="button" aria-pressed={mode === "preview"} onClick={previewDraft}>Preview</button>
      <button type="button" aria-pressed={mode === "source"} onClick={() => { visit(true); choose("source"); }}>Source</button>
    </span>
  );
  const lead = <>{head}{toggle}</>;
  // Keep CodeMirror and its undo history mounted once Source has opened for this file.
  const editor = source && visited && (
    <div className={mode === "source" ? "contents" : "hidden"}>
      {source(mode === "source" ? lead : null, draft)}
    </div>
  );
  if (mode === "source" && source) return <>{editor}</>;
  const bar = (head || toggle || local) && (
    <div className="fileBar">
      {lead}
      {now?.state === "ready" && <SystemActions scope={scope} path={path} local={local} icons />}
    </div>
  );
  let body: React.ReactNode;
  if (buffer && buffer.length > PREVIEW_MAX) body = <p className="fileNote">Draft too large to preview</p>;
  else if (buffer) body = <View kind={kind} path={path} bytes={buffer} hidden={hidden} />;
  else if (!now) body = <small className="fileNote">Opening {nameOf(path)}...</small>;
  else if (now.state === "large")
    body = <Card scope={scope} path={path} local={local} title="Too large to preview" detail={formatBytes(now.local.size) + ": Nova previews files up to " + formatBytes(PREVIEW_MAX) + "."} />;
  else if (now.state === "failed") body = <p className="fileNote">{now.error}</p>;
  else if (mode === "source") body = <pre className="fileSource scroll">{decode(now.bytes)}</pre>;
  else body = <View kind={kind} path={path} bytes={now.bytes} hidden={hidden} />;
  return (
    <>
      {editor}
      <div className="filePreview" data-kind={kind}>
        {bar}
        {body}
      </div>
    </>
  );
}

// The same contents as Expand, without system actions. A PDF's native view belongs beside the transcript.
export function InlineFile({ data, thread, open }: { data: PreviewRef; thread: string; open: (p: Panel) => void }) {
  const host = useContext(Host);
  const offline = !!host && !host.online;
  const id = "path" in data ? undefined : data.artifact_id;
  const pagePath = "pagePath" in data ? data.pagePath : undefined;
  const language = "language" in data ? data.language : undefined;
  const path = "path" in data ? data.path : "";
  const name = data.title || nameOf(path);
  const [doc, setDoc] = useState<Panel>();
  useEffect(() => {
    if (offline) {
      // The chip can stay mounted across a disconnect. Drop its contents before the next read.
      setDoc(undefined);
      return;
    }
    if (!id) return;
    let live = true;
    const content = pagePath ? readHtmlPage(thread, pagePath) : call<string | null>("artifact", { thread, id }).then((text) => {
      if (text == null) throw Error("Document unavailable");
      return text;
    });
    void openArtifact({ id, title: name, language, kind: language || "", path: "", thread, turn_id: null },
      content, (p) => live && setDoc(p));
    return () => { live = false; };
  }, [id, name, language, thread, offline, pagePath]);

  const kind = fileKind(path);
  // For published documents openArtifact returns a note without source when the read fails.
  const panel: Panel | undefined = path
    ? kind ? { tool: "Preview", path, name, thread } : { tool: "Files", name: path }
    : !offline && doc?.source != null ? doc : undefined;
  const page = useMemo(() => blockPage(panel?.markdown), [panel?.markdown]);
  const body = offline ? <p role="status">{HOST_OFFLINE}</p>
    : doc && !panel ? <p role="status">{doc.markdown}</p>
    : !panel ? <small>Opening document...</small>
    : panel.path && fileKind(panel.path) !== "pdf"
      ? <FilePreview compact hidden={false} scope={{ thread }} path={panel.path} text={panel.source} />
    : panel.html != null ? <HtmlFrame html={panel.html} />
    : page ? <BlockView page={page} thread={thread} />
    : panel.markdown != null ? <Message user={false} text={panel.markdown} />
    : null;
  return (
    <OutputCard className="inlineFile genui" name={name}
      file={"message_id" in data ? { thread, message_id: data.message_id } : { thread, artifact_id: data.artifact_id }}
      preview={() => !offline && panel && open(panel)}>
      {(trigger) => <>
        <div className="genuiHead">
          <Artifact />
          <span className="genuiTitle truncate" title={path || name}>{name}</span>
          <button type="button" disabled={!panel || offline} onClick={() => panel && open(panel)}>
            <PanelRight />{panel?.tool === "Files" ? "Open in Files" : "Expand"}
          </button>
          {trigger}
        </div>
        {body && <div className="inlineBody scroll">{body}</div>}
      </>}
    </OutputCard>
  );
}
