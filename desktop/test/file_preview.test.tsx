import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { chmodSync, mkdirSync, renameSync, symlinkSync, writeFileSync, readFileSync, readdirSync, mkdtempSync, rmSync, statSync, realpathSync } from "node:fs";
import { createHash } from "node:crypto";
import { createRequire, register } from "node:module";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { renderToStaticMarkup } from "react-dom/server";

// Pages import a stylesheet and logo files, which only the bundler reads: here each is an empty module. Vite's `?raw`
// imports read the file's text.
register(
  "data:text/javascript," +
    encodeURIComponent(
      'import { readFileSync } from "node:fs"; import { fileURLToPath } from "node:url";' +
        'export async function load(url, context, next) { if (/\\.(css|svg|png)(\\?.*)?$/.test(url)) return { format: "module", source: "export default \'\'", shortCircuit: true }; if (url.endsWith("?raw")) { const text = readFileSync(fileURLToPath(url.slice(0, -4)), "utf8"); return { format: "module", source: "export default " + JSON.stringify(text), shortCircuit: true }; } return next(url, context); }',
    ),
);
const g = globalThis as any;
g.window = g;
g.matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
g.nova = { call: async () => null, listen: () => () => {}, preview: async () => {} };

const { fileKind, fileType, binaryKind } = await import("../src/file_kind");
const parse = await import("../src/file_parse");
const view = await import("../src/file_preview");
const host = createRequire(import.meta.url)("../preview.cjs");
const fixtures = new URL("../../tests/fixtures/previews/", import.meta.url);
const fixture = (name: string) => readFileSync(new URL(name, fixtures));
const text = (name: string) => fixture(name).toString("utf8");
const source = (rel: string) => readFileSync(new URL("../" + rel, import.meta.url), "utf8").replace(/\r\n/g, "\n");

test("every file in the previews fixture opens as its own kind, and only its own type is accepted", () => {
  const want: Record<string, [string, string] | null> = {
    png: ["image", "image/png"], jpg: ["image", "image/jpeg"], gif: ["image", "image/gif"], webp: ["image", "image/webp"],
    avif: ["image", "image/avif"], bmp: ["image", "image/bmp"], ico: ["image", "image/x-icon"],
    svg: ["svg", "text/plain"], pdf: ["pdf", "application/pdf"],
    mp4: ["video", "video/mp4"], mov: ["video", "video/quicktime"], webm: ["video", "video/webm"],
    mp3: ["audio", "audio/mpeg"], wav: ["audio", "audio/wav"], ogg: ["audio", "audio/ogg"], m4a: ["audio", "audio/mp4"],
    csv: ["csv", "text/plain"], tsv: ["tsv", "text/plain"], json: ["json", "text/plain"], jsonl: ["jsonl", "text/plain"],
    md: ["markdown", "text/plain"], ipynb: ["notebook", "text/plain"], zip: null,
  };
  const names = readdirSync(fixtures);
  assert.deepEqual(new Set(names.map((n) => n.split(".").at(-1))), new Set(Object.keys(want)), "one fixture a type");
  for (const name of names) {
    const ext = name.split(".").at(-1)!;
    assert.equal(fileKind("src/" + name), want[ext]?.[0] ?? null, name);
    assert.equal(fileType(name), want[ext]?.[1], name);
  }
  assert.equal(fileKind("Docs\\Photo.PNG"), "image");
  assert.equal(fileKind("notes.txt"), null);
  assert.equal(fileKind(".json"), null, "a dotfile has no type");
  assert.equal(fileKind("archive.tar.gz"), null);
  assert.equal(fileKind("Makefile"), null);
  assert.ok(binaryKind("pdf") && binaryKind("image") && binaryKind("video") && binaryKind("audio"));
  assert.ok(!binaryKind("svg") && !binaryKind("csv") && !binaryKind("notebook"));
});

// A fake engine: what each method answers, and what it was asked.
function engine(answers: Record<string, unknown>) {
  const asked: [string, unknown][] = [];
  const ask = async (method: string, params: unknown) => {
    asked.push([method, params]);
    const a = answers[method];
    if (a instanceof Error) throw a;
    if (a === undefined) throw Error("not asked for " + method);
    return a;
  };
  return { ask, asked };
}
const b64 = (bytes: Buffer) => bytes.toString("base64");

test("a preview reads through the engine and draws only the type the file's name says, within the cap", async () => {
  const local = { thread: "7", project: "C:/Studio" };
  const png = fixture("photo.png");
  const found = { path: "C:/Studio/photo.png", size: png.length, opens: true };
  const ok = engine({ file_locate: found, thread_file: { mime: "image/png", data: b64(png) } });
  const got = await view.loadFile(local, "photo.png", false, ok.ask);
  assert.equal(got.state, "ready");
  assert.deepEqual(got.state === "ready" && Buffer.from(got.bytes), png);
  assert.deepEqual(got.local, found);
  assert.deepEqual(ok.asked.map(([m]) => m), ["file_locate", "thread_file"]);
  assert.deepEqual(ok.asked[1][1], { thread: "7", project: "C:/Studio", path: "photo.png" });
  // Bytes the engine calls another type are never drawn as this one.
  const dressed = engine({ file_locate: found, thread_file: { mime: "text/html", data: b64(Buffer.from("<script>")) } });
  const refused = await view.loadFile(local, "photo.png", false, dressed.ask);
  assert.deepEqual(refused.state === "failed" && refused.error, "That file is not the type its name says.");
  // Over the cap the file is not read at all: its size and the system's own app are offered instead.
  const big = engine({ file_locate: { ...found, size: parse.PREVIEW_MAX + 1 } });
  const large = await view.loadFile(local, "photo.png", false, big.ask);
  assert.equal(large.state, "large");
  assert.deepEqual(big.asked.map(([m]) => m), ["file_locate"]);
  // The engine's refusal (outside the folder, a secret) is said as it is, and nothing is read.
  const outside = engine({ file_locate: Error("Error: That file is outside the thread's folder.") });
  const no = await view.loadFile(local, "../x.png", false, outside.ask);
  assert.deepEqual(no.state === "failed" && no.error, "That file is outside the thread's folder.");
  assert.deepEqual(outside.asked.map(([m]) => m), ["file_locate"]);
});

test("a preview read again keeps its view while the file is unchanged, and reads it anew once it changes", async () => {
  // The workbench reads again on every engine event while an agent works: a view rebuilt each time would restart a
  // film and reopen a PDF several times a second.
  const local = { thread: "7", project: "C:/Studio" };
  const pdf = fixture("report.pdf");
  const found = { path: "C:/Studio/report.pdf", size: pdf.length, opens: true, modified: 1700000000000 };
  const file = { mime: "application/pdf", data: b64(pdf) };
  const first = await view.loadFile(local, "report.pdf", false, engine({ file_locate: found, thread_file: file }).ask);
  const same = engine({ file_locate: found, thread_file: file });
  assert.equal(await view.loadFile(local, "report.pdf", false, same.ask, first), first);
  assert.deepEqual(same.asked.map(([m]) => m), ["file_locate"], "an unchanged file on this computer is not read again");
  const locked = engine({ file_locate: { ...found, opens: false }, thread_file: file });
  const restricted = await view.loadFile(local, "report.pdf", false, locked.ask, first);
  assert.equal(restricted.local?.opens, false, "permission changes refresh the action even without a new mtime");
  // Touched but the same: read once, its bytes kept (the view's input), and its new time known from then on.
  const touched = engine({ file_locate: { ...found, modified: found.modified + 1 }, thread_file: file });
  const again = await view.loadFile(local, "report.pdf", false, touched.ask, first);
  assert.deepEqual(touched.asked.map(([m]) => m), ["file_locate", "thread_file"]);
  assert.equal(again.state === "ready" && again.bytes, first.state === "ready" && first.bytes);
  const settled = engine({ file_locate: { ...found, modified: found.modified + 1 }, thread_file: file });
  assert.equal(await view.loadFile(local, "report.pdf", false, settled.ask, again), again);
  assert.deepEqual(settled.asked.map(([m]) => m), ["file_locate"]);
  const edited = Buffer.concat([pdf, Buffer.from("\n")]);
  const changed = engine({ file_locate: { ...found, size: edited.length }, thread_file: { ...file, data: b64(edited) } });
  const next = await view.loadFile(local, "report.pdf", false, changed.ask, first);
  assert.notEqual(next, first);
  assert.deepEqual(next.state === "ready" && Buffer.from(next.bytes), edited);
  // Another computer's file has no time to compare: its bytes are.
  const remote = { thread: "9" };
  const there = engine({ thread_file: file });
  const shown = await view.loadFile(remote, "report.pdf", true, there.ask);
  assert.equal(await view.loadFile(remote, "report.pdf", true, there.ask, shown), shown);
});

test("a thread on another computer previews through its host, and a guest's view reads text only", async () => {
  const remote = engine({ thread_file: { mime: "application/pdf", data: b64(fixture("report.pdf")) } });
  const pdf = await view.loadFile({ thread: "9" }, "report.pdf", true, remote.ask);
  assert.equal(pdf.state, "ready");
  assert.deepEqual(remote.asked.map(([m]) => m), ["thread_file"], "nothing is looked for on this computer's disk");
  assert.equal(pdf.local, undefined);
  const guest = engine({ "session.files.read": { before: "", after: "a,b\n1,2\n", read_only: true } });
  const csv = await view.loadFile({ thread: "9", session: "s1" }, "t.csv", true, guest.ask);
  assert.equal(csv.state === "ready" && new TextDecoder().decode(csv.bytes), "a,b\n1,2\n");
  assert.deepEqual(guest.asked, [["session.files.read", { thread: "9", session: "s1", name: "t.csv" }]]);
  const none = engine({});
  const film = await view.loadFile({ thread: "9", session: "s1" }, "clip.mp4", true, none.ask);
  assert.equal(film.state, "failed");
  assert.deepEqual(none.asked, [], "a guest never asks the host for a film");
});

test("a chip opens its file's own view: a written picture by its path, a published table, tree or drawing from its text", async () => {
  const { openArtifact } = await import("../src/turn_files");
  const opened: any[] = [];
  const chip = (a: object, content: string | null) =>
    openArtifact({ id: 1, turn_id: 1, title: "", path: "", kind: "code", ...a } as any, Promise.resolve(content), (p) => opened.push(p));
  const csv = "city,country\nLisbon,Portugal\n";
  const blocks = JSON.stringify({ blocks: [] });
  await chip({ title: "chart", path: "out/chart.png", language: "text", thread: "7" }, null);
  await chip({ title: "Cities", language: "csv" }, csv);
  await chip({ title: "config.json", language: "json" }, '{"a":1}');
  await chip({ title: "Logo", language: "svg", thread: "7" }, "<svg/>");
  await chip({ title: "Notes", language: "json" }, blocks);
  assert.deepEqual(opened, [
    { tool: "Preview", name: "chart", path: "out/chart.png", thread: "7" },
    { tool: "Preview", name: "Cities", path: "Cities.csv", artifactId: 1, source: csv },
    { tool: "Preview", name: "config.json", path: "config.json", artifactId: 1, source: '{"a":1}' },
    { tool: "Preview", name: "Logo", path: "Logo.svg", artifactId: 1, source: "<svg/>", thread: "7" },
    // A page of blocks stays the document blocks.tsx draws.
    { tool: "Preview", name: "Notes", markdown: blocks, source: blocks },
  ]);
});

test("a CSV keeps quoted commas, quotes and line breaks; a TSV never reads a quote as one", () => {
  const rows = parse.parseDelimited(text("cities.csv"), ",").rows;
  assert.equal(rows.length, 6);
  assert.deepEqual(rows[0], ["city", "country", "population", "note"]);
  assert.equal(rows[3][3], 'has a "quoted" word');
  assert.equal(rows[4][3], "port, with a comma");
  assert.equal(rows[5][0], "Krak\u00f3w");
  assert.equal(rows[5][3], "line one\nline two");
  assert.deepEqual(parse.parseDelimited("\ufeffa,b\r\n1,\r\n", ",").rows, [["a", "b"], ["1", ""]]);
  assert.deepEqual(parse.parseDelimited('a\t"b\n1\t"2"\n', "\t").rows, [["a", '"b'], ["1", '"2"']]);
  const tsv = parse.parseDelimited(text("cities.tsv"), "\t").rows;
  assert.equal(tsv.length, 6);
  assert.deepEqual(parse.numericColumns(rows), [false, false, true, false]);
  const widths = parse.columnWidths(rows);
  assert.equal(widths.length, 4);
  assert.ok(widths.every((w) => w >= 3 && w <= 40));
  assert.equal(widths[3], "has a \"quoted\" word".length);
  assert.equal(parse.columnWidths([["x".repeat(500)]])[0], 40);
});

test("JSON Lines keep each line's number, and a line that does not parse says why", () => {
  const lines = parse.parseJsonl(text("events.jsonl")).lines;
  assert.deepEqual(lines.map((l) => (l.value as { kind: string }).kind), ["start", "step", "step", "done"]);
  const mixed = parse.parseJsonl('{"a":1}\n\n{oops\n[1,2]\n').lines;
  assert.deepEqual(mixed.map((l) => l.line), [1, 3, 4]);
  assert.ok(mixed[1].error && mixed[1].value === undefined);
  assert.equal(parse.summary([1, 2]), "[2 items]");
  assert.equal(parse.summary({ a: 1 }), "{1 key}");
  assert.equal(parse.summary("x"), '"x"');
});

test("a folded JSON value shows its first keys and values in its line, so a log reads without opening each event", () => {
  const event = { type: "start", at: 0, user: { id: 1 }, tags: ["a"], ok: true, none: null, empty: [] };
  assert.equal(parse.preview(event, 200), '{type: "start", at: 0, user: {\u2026}, tags: [\u2026], ok: true, none: null, empty: []}');
  assert.equal(parse.preview(["a", 2, {}]), '["a", 2, {}]');
  assert.equal(parse.preview({ note: "x".repeat(40) }), '{note: "' + "x".repeat(23) + '\u2026"}');
  assert.equal(parse.preview({ a: 1, b: 2, c: 3 }, 14), "{a: 1, b: 2, \u2026}");
  const first = parse.parseJsonl(text("events.jsonl")).lines[0].value;
  assert.equal(parse.preview(first), '{at: "2026-12-01T09:00:00Z", kind: "start", thread: 12}');
  // In a narrow pane a folded line ends in an ellipsis inside the pane, never cut at its edge.
  const css = source("src/file_preview.css");
  const fold = css.indexOf("\n.jsonToggle .muted {");
  assert.match(css.slice(fold, css.indexOf("}", fold)), /text-overflow: ellipsis;/);
  assert.match(css, /\n\.jsonlRow > \.jsonBranch \{\n  flex: 1;\n  min-width: 0;/);
  // A film fills its stage's width, however small it was made.
  const at = css.indexOf("\n.mediaStage video {");
  assert.match(css.slice(at, css.indexOf("}", at)), /width: 100%;/);
});

test("a notebook's cells and outputs are read, terminal colours dropped, and nothing else is a notebook", () => {
  const nb = parse.parseNotebook(text("analysis.ipynb"));
  assert.equal(nb.language, "python");
  assert.deepEqual(nb.cells.map((c) => c.kind), ["markdown", "code", "code", "code", "code"]);
  assert.match(nb.cells[0].source, /^# Population check/);
  assert.deepEqual(nb.cells[1].outputs, [{ kind: "text", text: "5 cities\n", stderr: undefined }]);
  assert.equal(nb.cells[2].count, 2);
  assert.deepEqual(nb.cells[2].outputs, [{ kind: "text", text: "2383125" }]);
  const [picture, html] = nb.cells[3].outputs;
  assert.equal(picture.kind, "image");
  assert.match(picture.kind === "image" ? picture.src : "", /^data:image\/png;base64,iVBOR/);
  assert.equal(html.kind, "html");
  const error = nb.cells[4].outputs[0];
  assert.equal(error.kind, "error");
  assert.doesNotMatch(error.kind === "error" ? error.text : "", new RegExp(String.fromCharCode(27)));
  assert.match(error.kind === "error" ? error.text : "", /IndexError: list index out of range/);
  // A picture whose data is not base64 is not drawn as one.
  const odd = parse.parseNotebook(JSON.stringify({ cells: [{ cell_type: "code", source: "x", outputs: [
    { output_type: "display_data", data: { "image/png": '"><script>', "text/plain": "fallback" } }] }] }));
  assert.deepEqual(odd.cells[0].outputs, [{ kind: "text", text: "fallback" }]);
  assert.throws(() => parse.parseNotebook('{"worksheets": []}'), /Not a Jupyter notebook/);
  assert.throws(() => parse.parseNotebook("not json"));
});

const notebook = (cells: unknown[]) => parse.parseNotebook(JSON.stringify({ cells }));
const notebookPage = (nb: ReturnType<typeof parse.parseNotebook>) => renderToStaticMarkup(<view.NotebookView notebook={nb} />);

test("a small notebook with 100,000 cells previews only the first 200", () => {
  const nb = notebook(Array(100_000).fill({ cell_type: "code", source: "x" }));
  assert.equal(nb.cells.length, 200);
  const page = notebookPage(nb);
  assert.equal((page.match(/class="nbCell"/g) ?? []).length, 200);
  assert.match(page, /Preview truncated/);
});

test("a notebook only reads the first 16 outputs of each cell", () => {
  const stream = { output_type: "stream", text: "line" };
  const nb = notebook([{ outputs: Array(20_000).fill(stream) }, { outputs: [stream] }]);
  assert.deepEqual(nb.cells.map((c) => c.outputs.length), [16, 1]);
  assert.match(notebookPage(nb), /Preview truncated/);
});

test("a notebook has at most 64 HTML frames across cells and keeps later plain output", () => {
  const html = { output_type: "display_data", data: { "text/html": "<b>result</b>" } };
  const cells = Array(4).fill({ outputs: Array(16).fill(html) });
  const exact = notebookPage(notebook([...cells, ...Array(196).fill({ cell_type: "raw" })]));
  assert.equal((exact.match(/<iframe /g) ?? []).length, 64);
  assert.doesNotMatch(exact, /Preview truncated/);
  const nb = notebook([...cells, { outputs: [html, { output_type: "stream", text: "finished" }] }]);
  assert.deepEqual(nb.cells.at(-1)?.outputs.map((o) => o.kind), ["text"]);
  const page = notebookPage(nb);
  assert.equal((page.match(/<iframe /g) ?? []).length, 64);
  assert.match(page, /finished/);
  assert.match(page, /Preview truncated/);
});

test("a drawing and a notebook's HTML never run their scripts or load anything", () => {
  // The drawing is a picture: an <img> of its text, never its markup in the page.
  const svg = renderToStaticMarkup(<view.Picture src={parse.svgSource(text("drawing.svg"))} name="drawing.svg" />);
  assert.match(svg, /<img [^>]*src="data:image\/svg\+xml;charset=utf-8,/);
  assert.doesNotMatch(svg, /<script|<svg/);
  // A notebook's HTML is a frame that runs nothing: sandboxed with no allow-scripts, its own policy loading nothing.
  const nb = parse.parseNotebook(text("analysis.ipynb"));
  const page = renderToStaticMarkup(<view.NotebookView notebook={nb} />);
  const frames = [...page.matchAll(/<iframe[^>]*>/g)].map((m) => m[0]);
  assert.equal(frames.length, 1);
  assert.match(frames[0], /sandbox="allow-same-origin"/);
  assert.doesNotMatch(frames[0], /allow-scripts|allow-forms|allow-popups|allow-top-navigation/);
  const doc = parse.frameDocument("<script>x()</script>", { "--t1": "currentColor", "--sans": "system-ui" }, false);
  assert.match(doc, /^<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:">/);
  // The frame cannot read the app's styles: the host's own values come in as the tokens its sheet reads.
  assert.match(doc, /<style>:root\{color-scheme:light;--t1:currentColor;--line:;--sans:system-ui;--f13:\}/);
  const sheet = source("src/notebook_frame.css");
  const read = new Set([...sheet.matchAll(/var\((--[\w-]+)\)/g)].map((m) => m[1]));
  assert.deepEqual([...read].sort(), [...parse.FRAME_TOKENS].sort(), "the sheet reads exactly the tokens the host writes");
  assert.match(source("src/file_parse.ts"), /import frameSheet from "\.\/notebook_frame\.css\?raw";/);
  assert.doesNotMatch(parse.FRAME_POLICY, /script-src|connect-src|https?:/);
  // Code is drawn as text, highlighted, never as markup.
  assert.match(page, /<span class="tok-keyword">import<\/span>/);
  assert.doesNotMatch(page.replace(/<iframe[^>]*>/g, ""), /<script/);
});

test("a code cell is coloured by its language: keywords, strings, comments and numbers", () => {
  const tokens = parse.highlight('def f(x):  # twice\n    return "a" * 2', "python");
  const kinds = tokens.filter((t) => t.kind).map((t) => [t.kind, t.text]);
  assert.deepEqual(kinds, [["keyword", "def"], ["comment", "# twice"], ["keyword", "return"], ["string", '"a"'], ["number", "2"]]);
  assert.equal(tokens.map((t) => t.text).join(""), 'def f(x):  # twice\n    return "a" * 2', "no text is lost");
  assert.deepEqual(parse.highlight("x = 1 // c", "javascript").filter((t) => t.kind).map((t) => t.kind), ["number", "comment"]);
  assert.equal(parse.formatBytes(512), "512 B");
  assert.equal(parse.formatBytes(1536), "1.5 KB");
  assert.equal(parse.formatBytes(parse.PREVIEW_MAX), "8.0 MB");
});

test("a narrow pane keeps the bar whole: the view toggle never shrinks, the system's ways are icons named for what they do", () => {
  const local = { path: "C:/Studio/report.pdf", size: 9, opens: true, modified: null, probe: null };
  const scope = { thread: "7" };
  const bar = renderToStaticMarkup(<view.SystemActions scope={scope} path="report.pdf" local={local} icons />);
  assert.match(bar, /<button type="button" class="artAct" title="Open with system app" aria-label="Open with system app"><svg/);
  assert.match(bar, /<button type="button" class="artAct" title="Show in folder" aria-label="Show in folder"><svg/);
  // A card has the room to say it in words.
  const card = renderToStaticMarkup(<view.SystemActions scope={scope} path="report.pdf" local={{ ...local, opens: false }} />);
  assert.match(card, /<button type="button">Show in folder<\/button>/);
  assert.doesNotMatch(card, /Open with system app/, "only what the engine says may open is offered to open");
  const css = source("src/file_preview.css");
  const rule = (selector: string) => css.slice(css.indexOf("\n" + selector + " {"), css.indexOf("}", css.indexOf("\n" + selector + " {")));
  assert.match(rule(".fileBar .fileMode"), /flex: none;/);
  assert.match(rule(".fileBar .fileMode button"), /white-space: nowrap;/);
});

test("the preview view loads after the first paint, never in the launch chunk", () => {
  const bench = source("src/workbench.tsx");
  assert.match(bench, /import\("\.\/file_preview"\)/);
  for (const launch of ["src/workbench.tsx", "src/main.tsx", "src/thread.tsx", "src/message.tsx", "src/turn_files.tsx"])
    assert.doesNotMatch(source(launch), /from "\.\/file_(?:preview|parse)"/, launch);
});

test("a PDF opens in the locked preview view: only its own file, the built-in viewer and its resources load", () => {
  const target = "file:///C:/Users/a/AppData/Local/Temp/doc-1/report.pdf";
  const viewer = "chrome-extension://mhjfbmdgcfjbbpaeojofohoefgiehjai/index.html";
  assert.ok(host.admits(target, target, true));
  assert.ok(host.admits(viewer, target, true));
  assert.ok(host.admits("chrome://resources/js/assert.js", target, true));
  // Following a link must never give another page the PDF viewer's plugin privileges.
  for (const url of ["https://example.com/", "http://localhost/", "blob:null/id", "data:text/html,x"]) {
    assert.equal(host.admits(url, target, true), false, url);
    assert.equal(host.admits(url, "https://example.org/", false), true, "ordinary preview: " + url);
  }
  // A page never gets the viewer's resources, and no document reaches another file or extension.
  assert.ok(!host.admits(viewer, "data:text/html,x", false));
  assert.ok(!host.admits("chrome://resources/js/assert.js", "data:text/html,x", false));
  assert.ok(!host.admits("file:///C:/Users/a/.ssh/id_ed25519", target, true));
  assert.ok(!host.admits("chrome-extension://aaaabbbbccccddddeeeeffffgggghhhh/x.js", target, true));
  assert.ok(!host.admits("chrome://settings/", target, true));
  const main = source("main.cjs");
  assert.match(main, /admits\(d\.url, target, !!doc\)/);
  assert.match(main, /plugins: !!doc/);
});

test("a PDF's bytes go to a private file of their own, and a file opens with the system only as the engine says", async () => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), "doc-test-")));
  try {
    const bytes = fixture("report.pdf");
    const a = await host.writeDocument(bytes, root);
    const b = await host.writeDocument(bytes, root);
    assert.notEqual(dirname(a), dirname(b));
    assert.equal(dirname(dirname(a)), root);
    assert.deepEqual(readFileSync(a), bytes);
    if (process.platform !== "win32") assert.equal(statSync(a).mode & 0o777, 0o600);
    await assert.rejects(host.writeDocument("%PDF-1.7", root), /Not a PDF/);
    await assert.rejects(host.writeDocument(Buffer.from("<html>"), root), /Not a PDF/);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
  const calls: string[][] = [];
  const shell = {
    openPath: async (p: string) => (calls.push(["open", p]), ""),
    showItemInFolder: (p: string) => void calls.push(["show", p]),
  };
  const asked: unknown[] = [];
  const request = async (_: string, params: unknown) => (asked.push(params), { path: "C:/Studio/setup.exe", size: 4, opens: false });
  await host.systemOpen({ thread: "7", path: "setup.exe", extra: "C:/Windows/evil.exe" }, true, request, shell);
  await assert.rejects(host.systemOpen({ thread: "7", path: "setup.exe" }, false, request, shell), /shows it in its folder/);
  assert.deepEqual(calls, [["show", "C:/Studio/setup.exe"]], "a program is shown in its folder, never opened");
  assert.deepEqual(asked[0], { thread: "7", project: undefined, path: "setup.exe" }, "only the engine names the file");
  await assert.rejects(host.systemOpen({ thread: "7" }, true, request, shell), /Missing path/);
  // Rust canonicalizes to long names. The JS realpath fallback can keep an 8.3 Windows temp alias.
  const project = realpathSync.native(mkdtempSync(join(tmpdir(), "open-test-")));
  try {
    const path = join(project, "r.pdf");
    const bytes = fixture("report.pdf");
    writeFileSync(path, bytes);
    const doc = async () => ({ path, size: bytes.length, modified: Number(statSync(path, { bigint: true }).mtimeMs),
      probe: createHash("sha256").update(bytes).digest("hex"), opens: true });
    await host.systemOpen({ project, path: "r.pdf" }, false, doc, shell);
    assert.deepEqual(calls.at(-1), ["open", path]);
  } finally {
    rmSync(project, { recursive: true, force: true });
  }
});

test("films and sounds play only from the window's own blob: URLs; pictures stay data: or the app's own", () => {
  const csp = /content="(default-src[^"]*)"/.exec(source("index.html"))![1];
  assert.match(csp, /(?:^|; )media-src blob:(?:;|$)/);
  assert.match(csp, /(?:^|; )img-src 'self' data:(?:;|$)/);
  assert.doesNotMatch(csp, /frame-src|object-src|connect-src|https?:/);
});

test("a render without a mounted media element allocates no object URL", (t) => {
  const create = t.mock.method(URL, "createObjectURL", () => "blob:test");
  const FilePreview = view.default;
  const markup = renderToStaticMarkup(<FilePreview path="clip.mp4" scope={{}} hidden={false} text="clip" />);
  assert.match(markup, /<video/);
  assert.equal(create.mock.callCount(), 0);
});

test("a wide table bounds parsed, sampled and rendered columns and reports truncation", () => {
  const wide = ",".repeat(100_000) + "\n" + "x\n".repeat(500);
  const start = performance.now();
  const rows = parse.parseDelimited(wide, ",").rows;
  assert.ok(rows[0].length <= 100, "parsed columns: " + rows[0].length);
  assert.equal(rows.length, 501);
  assert.ok(parse.columnWidths(rows).length <= 100);
  assert.ok(parse.numericColumns(rows).length <= 100);
  const markup = renderToStaticMarkup(<view.Table text={wide} sep="," />);
  assert.equal((markup.match(/class="th"/g) ?? []).length, 100);
  assert.match(markup, /truncated/i);
  assert.ok(performance.now() - start < 2000);
});

test("dense TSV and tall single-column tables stop allocating rows and cells", () => {
  const dense = parse.parseDelimited(("a\t".repeat(99) + "b\n").repeat(5000), "\t").rows;
  assert.ok(dense.reduce((n, row) => n + row.length, 0) <= 250_000);
  assert.ok(parse.parseDelimited("\n".repeat(200_000), ",").rows.length <= 100_001);
});

test("a large JSON Lines preview bounds parsing before rendering", (t) => {
  const input = '{"ok":true}\n'.repeat(100_000);
  const start = performance.now();
  const decode = t.mock.method(JSON, "parse");
  const FilePreview = view.default;
  const markup = renderToStaticMarkup(<FilePreview path="events.jsonl" scope={{}} hidden={false} text={input} />);
  assert.ok(decode.mock.callCount() <= 2000, "decoded lines: " + decode.mock.callCount());
  assert.match(markup, /truncated/i);
  assert.ok(performance.now() - start < 2000);
});

test("a file changed after lookup cannot reach the system app", async () => {
  const root = realpathSync.native(mkdtempSync(join(tmpdir(), "changed-file-")));
  const project = join(root, "Studio");
  const path = join(project, "report.pdf");
  const bytes = fixture("report.pdf");
  const calls: string[] = [];
  const shell = { openPath: async (name: string) => (calls.push(name), "") };
  const open = () => host.systemOpen({ project, path: "report.pdf" }, false, async () => ({
    path, opens: true, size: bytes.length, modified: Number(statSync(path, { bigint: true }).mtimeMs),
    probe: createHash("sha256").update(bytes).digest("hex"),
  }), shell);
  try {
    mkdirSync(project);
    writeFileSync(path, Buffer.alloc(bytes.length, 65));
    assert.equal(path, realpathSync.native(path), "the mock must start with a canonical path before any swap");
    await assert.rejects(open(), /changed/i, "same length and time, different header");
    writeFileSync(path, bytes);
    if (process.platform !== "win32") {
      chmodSync(path, 0o601);
      await assert.rejects(open(), /changed/i, "executable bit set after lookup");
      chmodSync(path, 0o600);
    }
    const outside = join(root, "outside");
    renameSync(project, outside);
    symlinkSync(outside, project, "junction");
    await assert.rejects(open(), /changed/i, "a parent directory became a link");
    assert.deepEqual(calls, []);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("inline references keep their place, discard untrusted fields and load the viewer on demand", async () => {
  const { workLog } = await import("../src/message");
  const widget = (id: number, kind: string, data: unknown, role = "agent") =>
    ({ id, role, kind: "widget", body: JSON.stringify({ type: "widget", kind, data }) });
  const text = (delta: string) => ({ kind: "text", role: "agent", body: JSON.stringify({ type: "text", delta }) });
  const { visuals, reply } = workLog([
    text("Start"),
    widget(1, "file", { path: "plan.md", title: "Plan", thread: "9", text: "injected" }),
    text("End"),
    widget(2, "artifact", { id: "doc", artifact_id: 17, language: "json", title: "Data" }),
    widget(3, "file", { path: "../outside.md" }),
    widget(4, "file", { path: "other.csv" }, "user"),
    widget(5, "artifact", { id: "doc" }),
  ], "");
  assert.deepEqual(reply, ["Start", "End"]);
  assert.deepEqual(visuals, [
    { at: 1, key: "w1", data: { path: "plan.md", title: "Plan", message_id: 1 } },
    { at: 2, key: "w2", data: { artifact_id: 17, language: "json", title: "Data" } },
  ]);
  // Chat shares the pane's loader so both the code and stylesheet stay behind one dynamic import.
  assert.match(source("src/thread.tsx"), /lazy\(\(\) => import\("\.\/workbench"\).*m\.filePreview\(\).*m\.InlineFile/);
  assert.match(source("src/workbench.tsx"), /filePreview = .*import\("\.\/file_preview"\).*import\("\.\/file_preview\.css"\)/);
});

test("a malformed block item or URL cannot take down its siblings", async () => {
  const { blockPage, BlockView } = await import("../src/blocks");
  const items = [null, false, [], "bad"];
  const blocks = [
    { kind: "links", data: { items: [...items, { href: "https://[" }, { href: "https://example.test/ok" }] } },
    { kind: "stats", data: { items: [...items, { k: "Count", v: 42 }] } },
    { kind: "checklist", data: { items: [...items, { label: "Done" }] } },
  ];
  const render = (input: unknown[]) => renderToStaticMarkup(<BlockView page={blockPage(JSON.stringify({ blocks: input }))!} />);
  const html = render(blocks);
  assert.equal((html.match(/class="blockLink"/g) ?? []).length, 1);
  assert.match(html, /example\.test\/ok/);
  assert.match(html, /<dt>Count<\/dt><dd>42<\/dd>/);
  assert.match(html, /<li[^>]*>Done<\/li>/);
  assert.equal(render([null, 42, ...blocks]), html);
});

test("JSON pages bound the number of blocks and automatically loaded pictures", async () => {
  const { blockPage, BlockView } = await import("../src/blocks");
  const blocks = Array.from({ length: 51 }, (_, i) => ({ kind: "image", data: { path: "figure-" + i + ".png" } }));
  const page = blockPage(JSON.stringify({ blocks }))!;
  assert.equal(page.blocks.length, 50);
  const html = renderToStaticMarkup(<BlockView page={page} thread="7" />);
  assert.equal((html.match(/Loading image/g) ?? []).length, 8);
  assert.equal((html.match(/Load image/g) ?? []).length, 42);
  assert.match(html, /first 50 blocks/);
  const full = blockPage(JSON.stringify({ blocks: blocks.slice(0, 50) }))!;
  assert.doesNotMatch(renderToStaticMarkup(<BlockView page={full} />), /first 50 blocks/);
});

test("each artifact and its own preview toggle stay together in one row", async () => {
  const { Transcript } = await import("../src/thread");
  const artifacts = ["Notes", "Summary"].map((title, id) => ({ id: id + 1, title, path: "", kind: "markdown", turn_id: 1 }));
  const messages = [{ id: 1, role: "user", body: "Draft both", created_at: 0 }];
  const html = renderToStaticMarkup(
    <Transcript messages={messages} artifacts={artifacts} changes={[]} open={() => {}} live="" working thread="7" />,
  );
  const row = html.match(/<div class="artifactChipRow">((?:<div class="artifactChipGroup"[^>]*>.*?<\/div>)+)<\/div>/)?.[1];
  assert.ok(row, html);
  const groups = [...row.matchAll(/<div class="artifactChipGroup"[^>]*>(.*?)<\/div>/g)];
  assert.equal(groups.length, artifacts.length);
  groups.forEach(([, group], i) => {
    const label = artifacts[i].title + ".md";
    assert.ok(group.includes('aria-label="File actions for ' + label + '"'));
    assert.ok(group.includes(label + '</button><button class="artAct"'));
    assert.ok(group.includes('aria-label="Preview in chat: ' + label + '" aria-expanded="false"'));
  });
});

test("a reference only replaces its chip when this transcript can show it", async () => {
  const { Transcript } = await import("../src/thread");
  const artifacts = [{ id: 4, title: "Notes", path: "", kind: "markdown", turn_id: 1 }];
  const messages = [
    { id: 1, role: "user", body: "Read this", created_at: 0 },
    { id: 2, role: "agent", kind: "widget", created_at: 1, body: JSON.stringify({
      type: "widget", kind: "artifact", data: { artifact_id: 4, title: "Notes", language: "markdown" },
    }) },
  ];
  const render = (thread?: string) => renderToStaticMarkup(
    <Transcript messages={messages} artifacts={artifacts} changes={[]} open={() => {}} live="" working thread={thread} />,
  );
  assert.match(render(), /class="artifactChip"[^>]*>.*Notes\.md/);
  assert.doesNotMatch(render(), /class="artAct"/);
  assert.doesNotMatch(render("7"), /class="artifactChip"/);
  assert.doesNotMatch(render("7"), /class="artifactChipRow"/);
});

test("inline preview dimensions and spacing use theme tokens", () => {
  const rules = (css: string) => css.match(/\.inline(?:File|Body)\b[^{]*\{[^}]*\}/g)?.join("\n") ?? "";
  const css = rules(source("src/file_preview.css"));
  assert.match(css, /max-height: var\(--/);
  const raw = /\d(?:px|vh)\b/;
  assert.doesNotMatch(css, raw);
  assert.match(rules(".inlineFile button { gap: 6px; }"), raw);
});

test("output actions recheck the engine path for every handoff and never open scripts", async (t) => {
  // Match the engine's long Windows paths even when TEMP uses an 8.3 alias.
  const root = realpathSync.native(mkdtempSync(join(tmpdir(), "output-")));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const path = join(root, "notes.md");
  writeFileSync(path, "Draft");
  const ref = { thread: "1", artifact_id: 2 };
  const file = { root, path, opens: true, size: 5, modified: null, probe: createHash("sha256").update("Draft").digest("hex") };
  const calls: unknown[] = [];
  const record = (name: string) => (...args: unknown[]) => { calls.push([name, ...args]); };
  const os = {
    platform: "darwin", shell: { openPath: record("open"), showItemInFolder: record("show") },
    clipboard: { writeText: record("text"), writeBuffer: record("buffer") },
    win: { previewFile: record("look") }, share: record("share"),
    roots: async () => [], policy: () => (id: string) => ["reader", "chosen"].includes(id),
    copyFile: record("file"), choose: async () => "chosen",
    apps: async () => [{ name: "Reader", id: "reader" }], openWith: record("with"),
  };
  const act = (action: string, found = file, app?: string) =>
    host.outputAction(ref, action, app, async (method: string, spec: unknown) => {
      assert.equal(method, "output_file");
      assert.deepEqual(spec, ref);
      return found;
    }, os);
  assert.deepEqual(await act("apps"), [{ name: "Reader", id: "reader" }]);
  await act("open");
  await act("with", file, "reader");
  await assert.rejects(act("with", file, "/unlisted"));
  await act("show");
  await act("path");
  await act("look");
  await act("share");
  await act("copy");
  assert.deepEqual(calls, [["open", path], ["with", path, "reader"], ["show", path], ["text", path],
    ["look", path], ["share", path], ["buffer", "public.file-url", Buffer.from((await import("node:url")).pathToFileURL(path).href)]]);
  calls.length = 0;
  os.platform = "win32";
  assert.deepEqual(await act("look"), { path });
  assert.deepEqual(await act("look", { ...file, stored: true } as typeof file), { stored: true });
  await act("copy");
  await act("with");
  assert.deepEqual(calls.splice(0), [["file", path], ["with", path, "chosen"]]);
  await assert.rejects(act("share"));
  for (const action of ["open", "apps", "with", "show", "look", "share", "copy", "path"]) {
    await assert.rejects(act(action, { ...file, root: join(root, "elsewhere") }));
    await assert.rejects(act(action, { ...file, path: root + "/sub/../notes.md" }));
  }
  await assert.rejects(act("unknown"));
  assert.deepEqual(calls, []);
  for (const ext of ["app", "exe", "bat", "cmd", "sh", "command", "ps1", "js", "jar", "lnk"]) {
    const script = join(root, "file." + ext);
    writeFileSync(script, "Draft");
    const unsafe = { ...file, path: script, opens: false };
    await act("open", unsafe);
    assert.deepEqual(await act("apps", unsafe), []);
    await assert.rejects(act("with", unsafe, "reader"));
    assert.deepEqual(calls.splice(0), [["show", script]]);
  }
  if (process.platform === "darwin") {
    const bundle = join(root, "Editor.app");
    mkdirSync(bundle);
    await act("open", { ...file, opens: false, path: bundle, size: statSync(bundle).size });
    assert.deepEqual(calls.splice(0), [["show", bundle]]);
  }
  renameSync(path, join(root, "old.md"));
  if (process.platform !== "win32") symlinkSync(join(root, "old.md"), path);
  await assert.rejects(act("copy"));
  assert.deepEqual(calls, []);
});

const output = createRequire(import.meta.url)("../output.cjs");

test("only canonical installed applications may receive an output, including chooser picks", async (t) => {
  const home = realpathSync.native(mkdtempSync(join(tmpdir(), "handlers-")));
  t.after(() => rmSync(home, { recursive: true, force: true }));
  const root = join(home, "project");
  const bundle = (dir: string, name = "TextEdit") => {
    const id = join(home, dir, name + ".app");
    mkdirSync(id, { recursive: true });
    return { name, id };
  };
  const planted = bundle("project"), cache = bundle(".cache"), legit = bundle("Applications");
  const twin = bundle("Applications/Other");
  const link = join(home, "Applications", "Alias.app");
  symlinkSync(cache.id, link, "junction");
  const path = join(root, "memo.md");
  writeFileSync(path, "memo");
  const file = { path, root, opens: true, size: 4, modified: null, probe: createHash("sha256").update("memo").digest("hex") };
  const calls: unknown[] = [];
  const run = async (exe: string, args: string[]) => {
    if (exe === "/usr/bin/osascript") return { stdout: JSON.stringify([planted, cache, legit, twin, { ...legit, id: link }]) };
    calls.push([exe, args]);
  };
  let choice = cache.id;
  const os = { ...output.native("darwin", run, home), platform: "darwin", roots: async () => [], choose: async () => choice };
  const action = (how: string, id?: string, lookup = async () => file) =>
    host.outputAction({ thread: "1", artifact_id: 2 }, how, id, lookup, os);
  const apps = await action("apps");
  assert.deepEqual(apps.map((a: any) => a.id).sort(), [legit.id, twin.id].sort());
  for (const app of apps) assert.ok(app.name.includes(app.id));
  for (const blocked of [planted.id, cache.id, link]) {
    choice = blocked;
    await assert.rejects(action("with", blocked));
    await assert.rejects(action("with"));
  }
  choice = legit.id;
  let reads = 0;
  const other = join(root, "other.md");
  writeFileSync(other, "memo");
  await assert.rejects(action("with", undefined, async () => ++reads === 1 ? file : { ...file, path: other }), /changed/);
  assert.deepEqual(calls, []);
  await action("with", legit.id);
  await action("with");
  assert.deepEqual(calls, Array(2).fill(["/usr/bin/open", ["-a", legit.id, "--", path]]));
});

test("Windows handlers must be installed, including the target of a Store alias", () => {
  const env = { ProgramFiles: "C:\\Program Files", "ProgramFiles(x86)": "C:\\Program Files (x86)",
    SystemRoot: "C:\\Windows", LOCALAPPDATA: "C:\\Users\\Test\\AppData\\Local" };
  const programs = env.LOCALAPPDATA + "\\Programs";
  const alias = env.LOCALAPPDATA + "\\Microsoft\\WindowsApps\\Reader.exe";
  const temp = env.LOCALAPPDATA + "\\Temp\\x.exe";
  const store = env.ProgramFiles + "\\WindowsApps\\Reader\\Reader.exe";
  const excluded = ["Work", "Other", "Tree", "Nova"].map(dir => programs + "\\" + dir);
  const policy = (target: string) => output.handlerPolicy("win32", excluded, "", (path: string) =>
    path === alias || path === programs + "\\Alias.exe" ? target : path, env);
  const allowed = policy(store);
  assert.equal(allowed(temp), false);
  for (const dir of excluded) assert.equal(allowed(dir.toLowerCase() + "\\evil.exe"), false);
  for (const path of ["C:\\Worker\\reader.exe", programs + "\\reader.cmd", "\\\\host\\share\\reader.exe", "NotAnExecutable"])
    assert.equal(allowed(path), false);
  for (const dir of [env.ProgramFiles, env["ProgramFiles(x86)"], env.SystemRoot, programs, programs + "\\Worker"])
    assert.equal(allowed(dir + "\\reader.exe"), true);
  assert.equal(allowed(alias), true);
  for (const target of [alias, temp, programs + "\\Reader.exe", env.ProgramFiles + "\\WindowsApps2\\x.exe"])
    assert.equal(policy(target)(alias), false);
  assert.equal(policy(temp)(programs + "\\Alias.exe"), false);
});

test("Safari's link and its sealed bundle are both installed locations", () => {
  const link = "/Applications/Safari.app";
  const sealed = "/System/Volumes/Preboot/Cryptexes/App/System/Applications/Safari.app";
  const allowed = output.handlerPolicy("darwin", [], "/home", () => sealed);
  assert.equal(allowed(link), true);
  assert.equal(allowed(sealed), true);
  assert.equal(allowed("/tmp/Safari.app"), false);
  if (process.platform === "darwin") assert.equal(output.native("darwin").policy([])(link), true);
});

test("the file check is a menu header and loading labels use an ellipsis", () => {
  const menu = source("src/output_menu.tsx");
  assert.match(menu, /className="menu-h"[^>]*>\{state === "checking" \? "Checking file…" : state\}/);
  assert.ok(menu.includes("Loading apps…"));
});

if (process.platform === "win32") test("failed Windows handler metadata never removes later valid entries", async () => {
  const { execFileSync } = await import("node:child_process");
  // Run the real enumeration loop against a denied path, a missing name and a working association.
  const script = source("output.cjs");
  const loop = script.slice(script.indexOf("    var apps = new System.Collections"), script.indexOf("    return apps.ToArray();"));
  assert.ok(loop.includes("items.Next("));
  const exe = join(process.env.SystemRoot!, "System32", "WindowsPowerShell", "v1.0", "powershell.exe");
  const result = execFileSync(exe, ["-NoProfile", "-NonInteractive", "-Command", `
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
class Handler {
  public int index;
  public int GetName(out string id) { id = "app" + index; return index == 1 ? unchecked((int)0x80070005) : 0; }
  public int GetUIName(out string name) { name = "Editor"; return index == 2 ? -1 : 0; }
}
public class Handlers {
  int index;
  int Next(uint n, out Handler item, out uint count) {
    item = new Handler { index = ++index };
    count = 1;
    return index <= 3 ? 0 : 1;
  }
  public static object[] Run() {
    var items = new Handlers();
${loop}
    return apps.ToArray();
  }
}
'@
ConvertTo-Json -Compress -InputObject ([Handlers]::Run())
`], { encoding: "utf8", windowsHide: true });
  assert.deepEqual(JSON.parse(result), [{ id: "app3", name: "Editor" }]);
  for (const method of ["GetName", "GetUIName"]) assert.ok(script.includes("[PreserveSig] int " + method + "("));
});

if (process.platform === "win32") test("the Windows Shell lists an allowed text handler without invoking it", async (t) => {
  const root = realpathSync.native(mkdtempSync(join(tmpdir(), "win-handlers-")));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const path = join(root, "Notes.txt");
  writeFileSync(path, "test");
  const file = { root, path, opens: true, size: 4, modified: null, probe: createHash("sha256").update("test").digest("hex") };
  const apps = await host.outputAction({ thread: "1", artifact_id: 2 }, "apps", undefined, async () => file,
    { ...output.native("win32"), roots: async () => [] });
  assert.ok(apps.length > 0);
  for (const app of apps) assert.ok(app.id && app.name);
});

test("output paths accept Windows drive spelling and verified short names, never a sibling or redirect", () => {
  const root = "C:\\Users\\Runner Admin\\Temp";
  const path = root + "\\Notes.md";
  const short = "C:\\Users\\RUNNER~1\\Temp";
  const real = (p: string) => p.replace(short, root).replace(/^c:\\users/i, "C:\\Users").replace("notes.md", "Notes.md");
  const identity = () => ({ dev: 1n, ino: 42n, isSymbolicLink: () => false });
  const resolve = (dir: string, name: string, read = real, stat = identity) =>
    host.outputPaths({ root: dir, path: name }, "win32", read, stat);
  assert.deepEqual(resolve("\\\\?\\" + root.replace("C:\\Users", "c:\\users"), path.replace("Notes", "notes")), { root, path });
  assert.deepEqual(resolve(short, short + "\\Notes.md"), { root, path });
  assert.throws(() => resolve(short, path, real, () => ({ ...identity(), isSymbolicLink: () => true })));
  assert.throws(() => resolve(short, path, real, (p?: string) => ({ ...identity(), ino: p?.includes("~") ? 4n : 7n })));
  for (const bad of [root + "2\\Notes.md", root + "\\..\\Notes.md", "D:\\Notes.md", "\\\\?\\UNC\\host\\share\\notes.md"])
    assert.throws(() => resolve(root, bad), /Outside the output folder/);
  assert.throws(() => resolve(root, path, p => p === path ? root + "\\Different.md" : p));
  const local = { root: "/tmp/work", path: "/tmp/work/notes.md" };
  assert.deepEqual(host.outputPaths(local, "darwin", (p: string) => p), local);
  assert.throws(() => host.outputPaths(local, "darwin", (p: string) => p.toUpperCase()));
  assert.throws(() => host.outputPaths({ ...local, path: "/tmp/work2/notes.md" }, "darwin", (p: string) => p));
});
