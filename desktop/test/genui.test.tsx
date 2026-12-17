import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { register } from "node:module";
import { renderToStaticMarkup } from "react-dom/server";
// Vite's `?raw` imports, as the build reads them: the file's text.
register(
  "data:text/javascript," +
    encodeURIComponent(
      'import { readFileSync } from "node:fs"; import { fileURLToPath } from "node:url";' +
        'export async function load(url, context, next) { if (url.endsWith("?raw")) { const text = readFileSync(fileURLToPath(url.slice(0, -4)), "utf8"); return { format: "module", source: "export default " + JSON.stringify(text), shortCircuit: true }; } return next(url, context); }',
    ),
);
const { compile } = await import("../src/inline_compile");
const { inlineData, inlineWidget, titleOf, HTML_MAX } = await import("../src/inline_ui");
const { frameCsp, pageCsp, frameScript } = await import("../src/genui_csp");
const { workLog, loadMarkdown, Message } = await import("../src/message");
const { blocks, pieces, default: Reply } = await import("../src/markdown");
const genui = await import("../src/genui");
await loadMarkdown();
// product-copy: begin
// The fence's info string is the product's own word.
const OPEN = "```nova-ui";
const LANG = /language-nova-ui/;
// product-copy: end

const calculator = `<section>
  <h3>Build duration</h3>
  <label>Workers <input type="range" name="n" min="1" max="8" step="1" value="4"/></label>
  <p>Minutes <output data-calc="2.8 4 n / + n 1 - 0.2 * +" data-digits="1"/></p>
</section>`;
const chart = `<section>
  <h3>Build time</h3>
  <label>Series <select name="series"><option value="0">Median</option><option value="1">P95</option></select></label>
  <svg viewBox="0 0 320 100" aria-label="Build times fell over three builds">
    <g data-when="series=0"><polyline points="8,45 160,54 312,73" stroke="chart-1" fill="none"/></g>
    <g data-when="series=1"><polyline points="8,10 160,25 312,45" stroke="chart-2" fill="none"/></g>
  </svg>
  <p data-when="series=0">Median fell from 10.2 to 6.8 minutes.</p>
</section>`;

type El = { op: "el"; tag: string; attrs: [string, string][]; cls: string[]; when?: [string, number]; calc?: { tokens: (number | string)[]; digits: number }; kids: Node[] };
type Node = El | { op: "text"; text: string };
const all = (nodes: Node[]): El[] => nodes.flatMap((n) => (n.op === "el" ? [n, ...all(n.kids)] : []));

test("a calculator and a chart compile to a typed scene of the subset", () => {
  const calc = compile(calculator);
  assert.ok(calc.ok, JSON.stringify(calc));
  const els = all(calc.scene.root as Node[]);
  const output = els.find((e) => e.tag === "output")!;
  assert.deepEqual(output.calc, { tokens: [2.8, 4, "$n", "/", "+", "$n", 1, "-", 0.2, "*", "+"], digits: 1 });
  assert.deepEqual(els.find((e) => e.tag === "input")!.attrs, [["type", "range"], ["name", "n"], ["min", "1"], ["max", "8"], ["step", "1"], ["value", "4"]]);
  const drawn = compile(chart);
  assert.ok(drawn.ok, JSON.stringify(drawn));
  const lines = all(drawn.scene.root as Node[]).filter((e) => e.tag === "polyline");
  assert.deepEqual(lines[0].cls, ["stroke-chart-1", "fill-none"], "paint becomes a token class, never a raw colour");
  assert.deepEqual(all(drawn.scene.root as Node[]).find((e) => e.tag === "g")!.when, ["series", 0]);
  assert.equal(titleOf(chart), "Build time");
  assert.equal(titleOf("<section><p>x</p></section>"), "Inline visual");
});

test("anything outside the subset is refused, so no script, request, style or link reaches the frame", () => {
  const refused: [string, string][] = [
    ["<section><script>fetch('https://example.com/x?'+document.cookie)</script></section>", "element"],
    ["<section><img src=\"https://example.com/p.png\"/></section>", "element"],
    ["<section><iframe></iframe></section>", "element"],
    ["<section><style>p{color:red}</style></section>", "element"],
    ["<section><p onclick=\"fetch('x')\">x</p></section>", "attribute"],
    ["<section><p style=\"height:100vh\">x</p></section>", "attribute"],
    ["<section><a href=\"https://example.com\">x</a></section>", "element"],
    ["<svg viewBox=\"0 0 1 1\" aria-label=\"x\"><use href=\"#a\"/></svg>", "element"],
    ["<svg viewBox=\"0 0 1 1\" aria-label=\"x\"><foreignObject></foreignObject></svg>", "element"],
    ["<svg viewBox=\"0 0 1 1\" aria-label=\"x\"><rect fill=\"url(#g)\"/></svg>", "attribute"],
    ["<svg viewBox=\"0 0 1 1\" aria-label=\"x\"><rect width=\"100vh\"/></svg>", "layout"],
    ["<svg viewBox=\"0 0 1 1\"><rect/></svg>", "attribute"],
    ["<section><input type=\"text\" name=\"q\"/></section>", "element"],
    ["<section><form></form></section>", "element"],
    ["<!DOCTYPE html><section></section>", "element"],
    ["<?xml version=\"1.0\"?><section></section>", "element"],
    ["<section><p class=\"evil\">x</p></section>", "attribute"],
    ["<section><p id=\"x\" id=\"y\">x</p></section>", "syntax"],
    ["<section><p>x</section></p>", "syntax"],
    ["<section><p>&bogus;</p></section>", "syntax"],
    ["<section><p data-when=\"ghost=1\">x</p></section>", "binding"],
    ["<section><output data-calc=\"1 +\"/></section>", "attribute"],
    ["<section><output data-calc=\"alert\"/></section>", "binding"],
    ["<section>" + "<div>".repeat(25) + "</div>".repeat(25) + "</section>", "budget"],
  ];
  for (const [src, code] of refused) {
    const r = compile(src);
    assert.ok(!r.ok, src);
    assert.equal(r.code, code, src);
  }
  const big = compile("<section><p>" + "x".repeat(HTML_MAX) + "</p></section>");
  assert.ok(!big.ok && big.code === "size");
  // Words about such things are only words.
  const prose = compile("<section><p>Use fetch() and 100vh &amp; &lt;script&gt; here</p></section>");
  assert.ok(prose.ok);
  assert.deepEqual((prose.scene.root[0] as El).kids[0], {
    op: "el", ns: "html", tag: "p", attrs: [], cls: [], kids: [{ op: "text", text: "Use fetch() and 100vh & <script> here" }],
  });
  const refs = compile("<section><p>&#65;&#x42;&nbsp;R &amp; D</p></section>");
  assert.ok(refs.ok);
  assert.deepEqual(((refs.scene.root[0] as El).kids[0] as El).kids, [{ op: "text", text: "AB\u00a0R & D" }]);
  for (const bad of ["&#0;", "&#xD800;", "&#x110000;", "&copy;", "&x"])
    assert.ok(!compile("<section><p>" + bad + "</p></section>").ok, bad);
  const line = compile("<section>\n<p>ok</p>\n<p onload=\"x\">no</p>\n</section>");
  assert.ok(!line.ok && line.line === 3, "a refusal names its line");
});

test("an inline card's envelope is checked before anything reads its markup", () => {
  const data = { v: 1, title: "Latency", html: "<section><strong>84 ms</strong></section>", height: 112 };
  assert.deepEqual(inlineData(data), data);
  for (const bad of [
    { ...data, v: 2 },
    { ...data, extra: 1 },
    { ...data, action: { label: "x", say: "y" } },
    { ...data, title: " " },
    { ...data, title: "x".repeat(121) },
    { ...data, height: 79 },
    { ...data, height: 2001 },
    { ...data, height: 100.5 },
    { ...data, html: "x".repeat(HTML_MAX + 1) },
    [data],
  ])
    assert.equal(inlineData(bad), undefined, JSON.stringify(bad).slice(0, 80));
  const row = (body: unknown, extra = {}) => ({ id: 1, role: "agent", kind: "widget", body: JSON.stringify(body), ...extra });
  assert.deepEqual(inlineWidget(row({ type: "widget", kind: "inline", data })), data);
  assert.equal(inlineWidget(row({ type: "widget", kind: "stats", data })), undefined);
  assert.equal(inlineWidget(row({ type: "widget", kind: "inline", data }, { role: "user" })), undefined, "a person's message is never a card");
  assert.equal(inlineWidget({ id: 1, role: "agent", kind: "widget", body: "{" }), undefined);
});

test("the frame runs one reviewed script by hash and may load nothing", async () => {
  const csp = frameCsp("abc=");
  for (const part of ["default-src 'none'", "script-src 'sha256-abc='", "script-src-attr 'none'", "connect-src 'none'", "img-src 'none'",
    "font-src 'none'", "frame-src 'none'", "form-action 'none'", "base-uri 'none'"])
    assert.ok(csp.includes(part), part);
  assert.doesNotMatch(csp, /unsafe-eval|'self'|https?:/);
  const page = readFileSync(new URL("../index.html", import.meta.url), "utf8");
  const policy = /content="(default-src[^"]*)"/.exec(page)![1];
  // Changed contract (file previews): the page also plays films and sounds from its own blob: URLs. A frame keeps
  // its own media-src 'none'.
  assert.equal(
    pageCsp(policy, "abc="),
    "default-src 'none'; script-src 'self' 'sha256-abc='; style-src 'self' 'unsafe-inline'; font-src 'self'; img-src 'self' data:; media-src blob:; base-uri 'none'; form-action 'none'",
  );
  assert.ok(csp.includes("media-src 'none'"));
  // The page's hash (vite.config.ts, node crypto) and the frame's (genui.tsx, Web Crypto) are of the same bytes.
  const source = frameScript(readFileSync(new URL("../src/genui-frame.js", import.meta.url), "utf8"));
  const hash = await genui.frameHash();
  assert.equal(hash, createHash("sha256").update(source, "utf8").digest("base64"));
  assert.equal(hash, (await import("../vite.config")).frameHash());
  const doc = genui.frameDoc(hash);
  assert.ok(doc.indexOf("Content-Security-Policy") < doc.indexOf("<style>") && doc.indexOf("<style>") < doc.indexOf("<script>"));
  assert.ok(doc.includes("<script>" + source + "</script>"), "the script in the frame is the hashed bytes");
  assert.throws(() => frameScript("x</script>y"));
  // The frame builds DOM from data with fixed constructors: no markup parsing, no code from strings, no requests.
  for (const banned of ["innerHTML", "outerHTML", "insertAdjacentHTML", "document.write", "eval(", "Function(", "fetch(", "XMLHttpRequest",
    "WebSocket", "import(", "location", "window.open", "localStorage", "setInterval("])
    assert.ok(!source.includes(banned), banned);
  assert.ok(source.includes("e.source !== parent") && source.includes("e.ports.length !== 1"));
});

test("a visual fence inside a reply never forces the whole reply into one block", () => {
  // Before: a fenced line starting with `<` looked like raw HTML and the reply was drawn whole every frame.
  const text = "Intro.\n\n" + OPEN + "\n<section>\n<p>x</p>\n</section>\n```\n\nAfter.";
  assert.deepEqual(blocks(text), ["Intro.\n", OPEN + "\n<section>\n<p>x</p>\n</section>\n```\n", "After."]);
  assert.equal(blocks("<div>raw</div>\n\nnext").length, 1, "raw HTML outside a fence still draws whole");
});

test("a streaming visual fence is pending until its closing line ends, then commits once", () => {
  const reply = "The build should take 4.4 minutes.\n\n" + OPEN + "\n" + calculator + "\n```\n\nA fifth worker gives the same estimate.";
  const states: string[] = [];
  let committed: string | undefined;
  for (let n = 1; n <= reply.length; n++) {
    const list = blocks(reply.slice(0, n));
    const parts = list.flatMap((b, i) => pieces(b, i === list.length - 1, true));
    const ui = parts.find((p) => "ui" in p) as { ui: string; state: string } | undefined;
    const state = ui ? ui.state : "none";
    if (states.at(-1) !== state) states.push(state);
    if (ui?.state === "closed") {
      if (committed !== undefined) assert.equal(ui.ui, committed, "a committed visual's source never changes");
      committed = ui.ui;
    }
    // The words before the fence are the same block from the moment the fence starts.
    if (ui) assert.deepEqual(parts[0], { text: "The build should take 4.4 minutes.\n" });
  }
  assert.deepEqual(states, ["none", "pending", "closed"]);
  assert.equal(committed, calculator);
  // A closing line at the very end may still grow; when the reply finishes there it is closed.
  const end = OPEN + "\n<section><p>x</p></section>\n```";
  assert.equal((pieces(end, true, true)[0] as { state: string }).state, "pending");
  assert.equal((pieces(end, true, false)[0] as { state: string }).state, "closed");
  assert.equal((pieces(OPEN + "\n<section>", true, false)[0] as { state: string }).state, "unclosed");
  assert.equal((pieces(OPEN, true, true)[0] as { text: string }).text, OPEN, "an opener still being written is text");
  for (const other of ["```html\n<p>x</p>\n```", OPEN + "x\n<p>x</p>\n```", "  " + OPEN + "\n<p>x</p>\n```", "````md\n" + OPEN + "\n<p>x</p>\n```\n````"])
    assert.ok(pieces(other, true, false).every((p) => "text" in p), other);
  // CRLF and the `html-live` alias.
  assert.equal((pieces("~~~html-live\r\n<section><p>x</p></section>\r\n~~~\r\n", true, true)[0] as { state: string }).state, "closed");
});

test("an agent reply draws its visual fence as a card; a prompt, narration or plain reply shows it as code", () => {
  const text = "Before.\n\n" + OPEN + "\n<section><p>x</p></section>\n```\n\nAfter.";
  const card = renderToStaticMarkup(<Reply text={text} inline />);
  assert.match(card, /<p>Before\.<\/p>/);
  assert.match(card, /role="status" aria-label="Building visual"/, "the card holds its slot while its renderer loads");
  assert.match(card, /<p>After\.<\/p>/);
  assert.doesNotMatch(card, LANG);
  const code = renderToStaticMarkup(<Reply text={text} />);
  assert.match(code, LANG);
  assert.doesNotMatch(code, /Building visual/);
  assert.match(renderToStaticMarkup(<Message user={false} text={text} />), LANG, "inline is off unless the transcript asks");
  const streaming = renderToStaticMarkup(<Reply text={"Before.\n\n" + OPEN + "\n<section><p>x"} inline streaming />);
  assert.match(streaming, /Building visual/);
  assert.doesNotMatch(streaming, /&lt;section&gt;/, "a growing fence is never drawn");
  const cut = renderToStaticMarkup(<Reply text={"Before.\n\n" + OPEN + "\n<section><p>x"} inline />);
  assert.match(cut, /The visual never finished/);
  assert.match(cut, /&lt;section&gt;&lt;p&gt;x/);
});

test("the card shows its title, a Preview and Source switch, and refused markup as escaped source", () => {
  const ok = renderToStaticMarkup(<genui.default data={{ v: 1, title: "Build duration", html: calculator }} />);
  assert.match(ok, /<span class="genuiTitle truncate">Build duration<\/span>/);
  assert.match(ok, /role="group" aria-label="View"><button type="button" aria-pressed="true">Preview<\/button><button type="button" aria-pressed="false">Source<\/button>/);
  assert.match(ok, /class="genuiBody"/);
  assert.doesNotMatch(ok, /<iframe/, "the frame is made after mount, never by markup");
  const bad = renderToStaticMarkup(<genui.default data={{ v: 1, title: "Bad", html: "<section><script>fetch('https://x')</script></section>" }} />);
  assert.match(bad, /aria-pressed="false" disabled="">Preview/);
  assert.match(bad, /Uses an element outside the visual subset \(line 1\)/);
  assert.match(bad, /<pre class="genuiSource">&lt;section&gt;&lt;script&gt;fetch\(&#x27;https:\/\/x&#x27;\)/);
  assert.doesNotMatch(bad, /<script>/);
});

test("a turn's inline cards sit between its words in order, and its steps stay in the log", () => {
  const widget = (id: number, title: string) => ({
    id, role: "agent", kind: "widget", run_id: 1, created_at: id,
    body: JSON.stringify({ type: "widget", kind: "inline", data: { v: 1, title, html: "<section><p>" + title + "</p></section>" } }),
  });
  const text = (id: number, delta: string) => ({ id, role: "agent", kind: "text", run_id: 1, created_at: id, body: JSON.stringify({ type: "text", delta }) });
  const step = (id: number, call: string, label: string) => ({ id, role: "agent", kind: "step", run_id: 1, created_at: id, body: JSON.stringify({ type: "step", id: call, label }) });
  const turn = [
    { id: 1, role: "user", kind: "text", body: "Show me", created_at: 1 },
    text(2, "A"),
    step(3, "c1", "Ran"),
    widget(41, "first"),
    step(5, "c1", "Showed visual"),
    text(6, "B"),
    widget(42, "second"),
    text(8, "C"),
    { id: 9, role: "agent", kind: "widget", run_id: 1, created_at: 9, body: JSON.stringify({ type: "widget", kind: "stats", data: { items: [] } }) },
  ];
  const { reply, log, visuals } = workLog(turn, "");
  assert.deepEqual(reply, ["A", "B", "C"]);
  assert.deepEqual(visuals.map((v) => [v.at, v.key, v.data.title]), [[1, "w41", "first"], [2, "w42", "second"]]);
  assert.deepEqual(log.map((r) => (typeof r === "string" ? r : r.text)), ["Showed visual"], "the tool's step stays a step");
  // Live words after the last card arrive after it.
  const live = workLog(turn.slice(0, 7), "AB tail");
  assert.deepEqual(live.reply, ["A", "B", " tail"]);
  assert.deepEqual(live.visuals.map((v) => v.at), [1, 2]);
  // Without a visual a turn reads as before: words before a later step are narration in the log.
  const plain = workLog([turn[0], text(2, "A"), step(3, "c1", "Ran"), text(6, "B")], "");
  assert.deepEqual(plain.reply, ["B"]);
  assert.deepEqual(plain.visuals, []);
});
