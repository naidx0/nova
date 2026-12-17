// What the file previews read out of a file's text: a table's rows and column widths, JSON Lines, a Jupyter
// notebook's cells and outputs, a code cell's tokens. Pure, so the tests read them without a window.
import frameSheet from "./notebook_frame.css?raw";

// Bytes a preview opens at most: what the engine reads whole (envapi::thread::FILE_MAX).
export const PREVIEW_MAX = 8 * 1024 * 1024;
// Children of one JSON object or array drawn before a "Show more".
export const JSON_CHILDREN = 200;

export const formatBytes = (n: number) =>
  n < 1024 ? n + " B" : n < 1024 * 1024 ? (n / 1024).toFixed(n < 10240 ? 1 : 0) + " KB" : (n / 1048576).toFixed(n < 10485760 ? 1 : 0) + " MB";

export function decodeBase64(data: string): Uint8Array<ArrayBuffer> {
  const text = atob(data);
  const bytes = new Uint8Array(text.length);
  for (let i = 0; i < text.length; i++) bytes[i] = text.charCodeAt(i);
  return bytes;
}

// The byte cap alone still admits millions of empty cells or rows.
const TABLE_COLUMNS = 100;
const TABLE_ROWS = 100_001; // including the header
const TABLE_CELLS = 250_000;
const CELL_LENGTH = 4096;

// A CSV (RFC 4180: quoted cells, doubled quotes, line breaks inside quotes, CRLF) or TSV (no quoting: a tab and a line
// break always end a cell). Keep scanning quotes in skipped columns so the next row still starts in the right place.
export function parseDelimited(text: string, sep: "," | "\t") {
  const rows: string[][] = [];
  let row: string[] = [];
  let cells = 0;
  let truncated = false;
  let quoted = false;
  let i = text.charCodeAt(0) === 0xfeff ? 1 : 0;
  let start = i;
  const finishCell = () => {
    if (row.length === TABLE_COLUMNS) {
      truncated = true;
      return;
    }
    const escaped = sep === "," && text[start] === '"';
    const from = start + Number(escaped);
    const end = i - Number(escaped && !quoted && text[i - 1] === '"');
    const value = text.slice(from, Math.min(end, from + CELL_LENGTH));
    if (end - from > CELL_LENGTH) truncated = true;
    row.push(escaped ? value.replaceAll('""', '"') : value);
    cells++;
  };
  for (; i < text.length; i++) {
    const c = text[i];
    if (c === '"' && sep === "," && (quoted || i === start)) {
      if (quoted && text[i + 1] === '"') i++;
      else quoted = !quoted;
    } else if (!quoted && (c === sep || c === "\n" || c === "\r")) {
      finishCell();
      if (c !== sep) {
        if (c === "\r" && text[i + 1] === "\n") i++;
        rows.push(row);
        row = [];
      }
      start = i + 1;
      if (rows.length === TABLE_ROWS || cells === TABLE_CELLS) {
        if (row.length) rows.push(row);
        return { rows, truncated: truncated || start < text.length || c === sep };
      }
    }
  }
  if (i > start || row.length) {
    finishCell();
    rows.push(row);
  }
  return { rows, truncated };
}

// Each column's width in characters, from the header and the first `sample` rows: the longest first line of a cell,
// between 3 and 40.
export function columnWidths(rows: string[][], sample = 500): number[] {
  const seen = rows.slice(0, sample + 1);
  const count = Math.min(TABLE_COLUMNS, rows.reduce((n, r) => Math.max(n, r.length), 0));
  return Array.from({ length: count }, (_, c) =>
    Math.min(40, Math.max(3, ...seen.map((r) => (r[c] ?? "").split(/\r?\n/, 1)[0].length))),
  );
}

// Columns whose every sampled cell below the header is a number (or empty): they read right-aligned.
export function numericColumns(rows: string[][], sample = 500): boolean[] {
  const body = rows.slice(1, sample + 1);
  const count = Math.min(TABLE_COLUMNS, body.reduce((n, r) => Math.max(n, r.length), rows[0]?.length ?? 0));
  const number = /^[-+]?(?:\d[\d,_]*)?(?:\.\d+)?(?:e[-+]?\d+)?%?$/i;
  return Array.from({ length: count }, (_, c) => {
    const cells = body.map((r) => (r[c] ?? "").trim()).filter(Boolean);
    return cells.length > 0 && cells.every((v) => number.test(v) && /\d/.test(v));
  });
}

// Bound both record count and total input to JSON.parse. Never split the unbounded tail into strings.
export type JsonLine = { line: number; text: string; value?: unknown; error?: string };
export function parseJsonl(text: string) {
  const lines: JsonLine[] = [];
  let start = 0;
  for (let line = 1; start < text.length; line++) {
    const newline = text.indexOf("\n", start);
    const end = newline < 0 ? text.length : newline;
    if (end > 512 * 1024) return { lines, truncated: true };
    const raw = text.slice(start, end).replace(/\r$/, "");
    start = end + 1;
    if (!raw.trim()) continue;
    if (lines.length === 2000) return { lines, truncated: true };
    try {
      lines.push({ line, text: raw, value: JSON.parse(raw) });
    } catch (e) {
      lines.push({ line, text: raw, error: e instanceof Error ? e.message : String(e) });
    }
  }
  return { lines, truncated: false };
}

// A JSON value's one-line summary, as a collapsed tree row shows it.
export function summary(value: unknown): string {
  if (Array.isArray(value)) return value.length === 1 ? "[1 item]" : "[" + value.length + " items]";
  if (value && typeof value === "object") {
    const n = Object.keys(value).length;
    return n === 1 ? "{1 key}" : "{" + n + " keys}";
  }
  return JSON.stringify(value) ?? String(value);
}

// A folded object or array in one line, as a console shows it: its first keys and values, a nested one as {…} or
// […], a long string cut, all within about `room` characters.
const ELLIPSIS = "…";
export function preview(value: unknown, room = 80): string {
  const inner = (v: unknown) =>
    Array.isArray(v) ? (v.length ? "[" + ELLIPSIS + "]" : "[]")
      : v && typeof v === "object" ? (Object.keys(v).length ? "{" + ELLIPSIS + "}" : "{}")
      : typeof v === "string" ? JSON.stringify(v.length > 24 ? v.slice(0, 23) + ELLIPSIS : v)
      : String(JSON.stringify(v) ?? v);
  const list = Array.isArray(value);
  const parts = list ? value.map(inner) : Object.entries(value as object).map(([k, v]) => k + ": " + inner(v));
  const [open, close] = list ? ["[", "]"] : ["{", "}"];
  let out = "";
  for (const [i, part] of parts.entries()) {
    const next = (i ? ", " : "") + part;
    if (open.length + out.length + next.length + close.length > room) return open + out + (i ? ", " : "") + ELLIPSIS + close;
    out += next;
  }
  return open + out + close;
}

// The escape sequences a terminal colours text with (a traceback is full of them): never drawn.
const ANSI = new RegExp(String.fromCharCode(27) + "\\[[0-9;?]*[A-Za-z]", "g");
export const stripAnsi = (text: string) => text.replace(ANSI, "");

// A notebook's output, as the preview draws it. A picture is a data: URL of a PNG, JPEG or GIF (or an SVG drawn as
// a picture, so its scripts never run); HTML is drawn in a frame that runs nothing (`frameDocument`).
export type CellOutput =
  | { kind: "text"; text: string; stderr?: boolean }
  | { kind: "image"; src: string }
  | { kind: "html"; html: string }
  | { kind: "markdown"; text: string }
  | { kind: "error"; text: string };
export type Cell = { kind: "markdown" | "code" | "raw"; source: string; count: number | null; outputs: CellOutput[] };
export type Notebook = { language: string; cells: Cell[]; truncated: boolean };
const NOTEBOOK_CELLS = 200;
const CELL_OUTPUTS = 16;
const NOTEBOOK_FRAMES = 64;
type Json = Record<string, unknown>;
const joined = (s: unknown) => (Array.isArray(s) ? s.filter((x) => typeof x === "string").join("") : typeof s === "string" ? s : "");
const BASE64 = /^[A-Za-z0-9+/=\s]+$/;
export const svgSource = (svg: string) => "data:image/svg+xml;charset=utf-8," + encodeURIComponent(svg);

function output(o: Json): CellOutput | null {
  if (o.output_type === "stream") return { kind: "text", text: stripAnsi(joined(o.text)), stderr: o.name === "stderr" || undefined };
  if (o.output_type === "error") {
    const trace = Array.isArray(o.traceback) ? joined((o.traceback as unknown[]).map((l) => String(l) + "\n")) : "";
    return { kind: "error", text: stripAnsi(trace || String(o.ename ?? "Error") + ": " + String(o.evalue ?? "")) };
  }
  if (o.output_type !== "execute_result" && o.output_type !== "display_data") return null;
  const data = (o.data && typeof o.data === "object" ? o.data : {}) as Json;
  for (const mime of ["image/png", "image/jpeg", "image/gif"]) {
    const raw = joined(data[mime]);
    if (raw && BASE64.test(raw)) return { kind: "image", src: "data:" + mime + ";base64," + raw.replace(/\s/g, "") };
  }
  if (data["image/svg+xml"]) return { kind: "image", src: svgSource(joined(data["image/svg+xml"])) };
  if (data["text/html"]) return { kind: "html", html: joined(data["text/html"]) };
  if (data["text/markdown"]) return { kind: "markdown", text: joined(data["text/markdown"]) };
  if (data["text/plain"]) return { kind: "text", text: stripAnsi(joined(data["text/plain"])) };
  return null;
}

// A Jupyter notebook (nbformat 4). Anything else is refused with why.
export function parseNotebook(text: string): Notebook {
  const nb = JSON.parse(text) as Json;
  if (!nb || typeof nb !== "object" || !Array.isArray(nb.cells)) throw new Error("Not a Jupyter notebook (format 4)");
  const meta = (nb.metadata ?? {}) as Json;
  const info = (meta.language_info ?? {}) as Json;
  const spec = (meta.kernelspec ?? {}) as Json;
  const language = String(info.name ?? spec.language ?? "python").toLowerCase();
  // Limit input slots before converting any cells or outputs. Frames share a budget across the notebook.
  let truncated = nb.cells.length > NOTEBOOK_CELLS;
  let frames = 0;
  const cells: Cell[] = [];
  for (const c of nb.cells.slice(0, NOTEBOOK_CELLS)) {
    if (!c || typeof c !== "object") continue;
    const kind = c.cell_type === "markdown" || c.cell_type === "raw" ? c.cell_type : "code";
    const outputs: CellOutput[] = [];
    if (kind === "code" && Array.isArray(c.outputs)) {
      if (c.outputs.length > CELL_OUTPUTS) truncated = true;
      for (const item of c.outputs.slice(0, CELL_OUTPUTS)) {
        if (!item || typeof item !== "object") continue;
        const out = output(item);
        if (!out) continue;
        if (out.kind === "html") {
          if (frames === NOTEBOOK_FRAMES) {
            truncated = true;
            continue;
          }
          frames++;
        }
        outputs.push(out);
      }
    }
    cells.push({ kind, source: joined(c.source), count: typeof c.execution_count === "number" ? c.execution_count : null, outputs });
  }
  return { language, cells, truncated };
}

// The document a notebook's HTML output is drawn as, inside a frame with `sandbox` and no allow-scripts: its own policy
// loads nothing but inline styles and data: pictures, so no script runs and nothing is fetched. Its sheet reads the
// app's tokens, which the caller reads from the window (`FRAME_TOKENS`) and this writes into the frame's :root.
export const FRAME_POLICY = "default-src 'none'; style-src 'unsafe-inline'; img-src data:";
export const FRAME_TOKENS = ["--t1", "--line", "--sans", "--f13"];
export const frameDocument = (html: string, tokens: Record<string, string>, dark: boolean) =>
  '<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="' +
  FRAME_POLICY +
  '"><style>:root{color-scheme:' + (dark ? "dark" : "light") +
  FRAME_TOKENS.map((t) => ";" + t + ":" + (tokens[t] ?? "")).join("") + "}" +
  frameSheet + "</style></head><body>" +
  html +
  "</body></html>";

// A code cell's text as tokens to colour: keywords, strings, comments and numbers, by the notebook's language. Any
// language gets strings, numbers and its comments; Python, R, Julia and JavaScript also get their keywords.
export type Token = { text: string; kind?: "keyword" | "string" | "comment" | "number" };
const KEYWORDS: Record<string, string[]> = {
  python: ("False None True and as assert async await break class continue def del elif else except finally for from " +
    "global if import in is lambda nonlocal not or pass raise return try while with yield").split(" "),
  r: "if else repeat while function for in next break TRUE FALSE NULL Inf NaN NA library return".split(" "),
  julia: "begin while if for try return break continue function macro quote let local global const do struct module using import export end else elseif catch finally true false nothing".split(" "),
  javascript: "async await break case catch class const continue default delete do else export extends false finally for function if import in instanceof let new null return switch this throw true try typeof var void while yield".split(" "),
};
export function highlight(code: string, language: string): Token[] {
  const words = new Set(KEYWORDS[language] ?? KEYWORDS[language === "typescript" ? "javascript" : ""] ?? []);
  const comment = language === "javascript" || language === "typescript" ? "//[^\\n]*" : "[#][^\\n]*";
  const lexer = new RegExp(
    "(" + comment + ")|(\"\"\"[\\s\\S]*?\"\"\"|'''[\\s\\S]*?'''|\"(?:\\\\.|[^\"\\\\\\n])*\"|'(?:\\\\.|[^'\\\\\\n])*')|" +
      "(\\b\\d[\\d_]*(?:\\.\\d+)?(?:e[-+]?\\d+)?\\b)|([A-Za-z_][A-Za-z0-9_]*)",
    "g",
  );
  const out: Token[] = [];
  let at = 0;
  const plain = (text: string) => {
    if (!text) return;
    const last = out.at(-1);
    if (last && !last.kind) last.text += text;
    else out.push({ text });
  };
  for (const m of code.matchAll(lexer)) {
    plain(code.slice(at, m.index));
    at = m.index + m[0].length;
    if (m[1]) out.push({ text: m[0], kind: "comment" });
    else if (m[2]) out.push({ text: m[0], kind: "string" });
    else if (m[3]) out.push({ text: m[0], kind: "number" });
    else if (words.has(m[0])) out.push({ text: m[0], kind: "keyword" });
    else plain(m[0]);
  }
  plain(code.slice(at));
  return out;
}
