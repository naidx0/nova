import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { register } from "node:module";
import { renderToStaticMarkup } from "react-dom/server";
import { prerenderToNodeStream } from "react-dom/static";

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
g.nova = { call: async () => null, listen: () => () => {}, folder: async () => undefined, preview: async () => {} };

const api = await import("../src/api");
const app = await import("../src/main");
const bench = await import("../src/workbench");
const pages = await import("../src/pages");
const genui = await import("../src/genui");
const { EditorState } = await import("@codemirror/state");
const { jumpTo } = await import("../src/editor");
const actions = await import("../src/artifact_actions");
const source = (rel: string) => readFileSync(new URL("../" + rel, import.meta.url), "utf8").replace(/\r\n/g, "\n");
const none = () => {};

test("opening a file at a line puts the cursor at that line's start and scrolls it into view", () => {
  const state = EditorState.create({ doc: "one\ntwo\nthree\nfour" });
  const at = state.update(jumpTo(state, 3));
  assert.equal(at.state.selection.main.head, "one\ntwo\n".length);
  assert.ok(at.effects.length > 0, "the jump scrolls the line into view");
  // A line past the end lands on the last line; one before the start on the first.
  assert.equal(state.update(jumpTo(state, 99)).state.selection.main.head, "one\ntwo\nthree\n".length);
  assert.equal(state.update(jumpTo(state, 0)).state.selection.main.head, 0);
});

test("a chip's line reaches the editor: the transcript opens Files at it, and Files hands it to the file it shows", () => {
  const main = source("src/main.tsx");
  assert.match(main, /open: \(name: string, line\?: number\) => open\(\{ tool: "Files", name, line \}\)/);
  const wb = source("src/workbench.tsx");
  assert.match(wb, /<Files \{\.\.\.\{ scope, prefs, rev, changes \}\} name=\{p\.name\} line=\{p\.line\}/);
  assert.match(wb, /<Editor key=\{selected\} name=\{selected\} line=\{selected === name \? line : undefined\}/);
  assert.match(source("src/editor.tsx"), /jumpTo\(/);
});

test("an artifact opened from the Artifacts page keeps its title and its source", () => {
  const html = "<!doctype html><html><body><p>Hi</p></body></html>";
  const page = pages.artifactPanel({ id: 1, title: "Q3 report", key: "q3", kind: "html" }, html);
  assert.equal(page.tool, "Browser");
  assert.equal(page.name, "Q3 report");
  assert.equal(page.source, html);
  assert.ok(page.html?.includes("<p>Hi</p>"));
  const note = pages.artifactPanel({ id: 2, title: "", key: "notes.md", kind: "markdown" }, "# Notes");
  assert.equal(note.tool, "Preview");
  assert.equal(note.name, "notes.md", "an untitled artifact goes by its key");
  assert.equal(note.markdown, "# Notes");
});

// The pane's actions load with the first artifact: a prerender waits for them.
const pane = async (panel: Record<string, unknown>) => {
  const { prelude } = await prerenderToNodeStream(
    <bench.Workbench working={false} scope={{}} panel={panel as any} open={none} changes={[]} prefs={api.initial as any} save={none}
      hidden rev={0} traces={[]} />,
  );
  let html = "";
  for await (const chunk of prelude) html += chunk;
  return html;
};

test("the artifact pane names its artifact and carries Copy, Open in browser and Expand", async () => {
  const page = await pane({ tool: "Browser", name: "Q3 report", html: "<p>x</p>", source: "<p>x</p>" });
  assert.match(page, /<b class="truncate">Q3 report<\/b>/);
  assert.doesNotMatch(page, />Preview</);
  assert.match(page, /class="artActions" role="group" aria-label="Artifact actions"/);
  assert.match(page, /<button type="button" class="artAct" title="Copy"/);
  assert.match(page, /<button type="button" class="artAct" title="Open in browser"/);
  assert.match(page, /<button type="button" class="artAct" title="Expand" aria-pressed="false"/);
  // A document has no page to open elsewhere.
  const doc = await pane({ tool: "Preview", name: "Notes", markdown: "# Notes" });
  assert.match(doc, /<b class="truncate">Notes<\/b>/);
  assert.match(doc, /title="Copy"/);
  assert.doesNotMatch(doc, /title="Open in browser"/);
  assert.match(doc, /title="Expand"/);
  // A tool tab is no artifact: no action row.
  assert.doesNotMatch(await pane({ tool: "Tools" }), /artActions/);
});

test("an inline visual carries Copy and Expand beside its Preview and Source switch", () => {
  const html = renderToStaticMarkup(<genui.default data={{ v: 1, title: "Build", html: "<section><p>x</p></section>" }} />);
  assert.match(html, /class="artActions" role="group" aria-label="Visual actions"/);
  assert.match(html, /title="Copy"/);
  assert.match(html, /title="Expand"/);
  assert.doesNotMatch(html, /title="Open in browser"/, "a visual is a scene, not a page");
});

test("the action row is flat square buttons on tokens: no raw colour and no inline style", () => {
  const css = source("src/theme.css");
  const block = css.slice(css.indexOf("\n.artAct {"), css.indexOf("\n}", css.indexOf("\n.artAct {")));
  assert.match(block, /border-radius: var\(--r-xs\)/);
  const rules = [...css.matchAll(/\n\.(?:artAct|artActions)[^{]*\{[^}]*\}/g)].map((m) => m[0]).join("\n");
  assert.ok(rules.length > 0);
  assert.doesNotMatch(rules, /#[0-9a-f]{3,8}\b|rgba?\(/i);
  assert.doesNotMatch(source("src/artifact_actions.tsx"), /style=/);
  // The row is not in the launch bundle: the pane loads it with its first artifact.
  assert.match(source("src/workbench.tsx"), /const ArtifactActions = lazy\(\(\) => import\("\.\/artifact_actions"\)/);
});

test("the app's own slash commands, /model and /diff, show for every provider; CLI ones only for Claude and Codex", () => {
  const names = (p: string) => app.slashCommands(p).map(([c]) => c);
  for (const p of ["lmstudio", "ollama", "opencode", "gemini", "cursor"]) {
    assert.ok(names(p).includes("/model"), p);
    assert.ok(names(p).includes("/diff"), p);
    assert.ok(!names(p).includes("/compact"), p);
  }
  for (const p of ["claude", "codex"])
    assert.deepEqual(names(p), ["/plan", "/compact", "/review", "/clear", "/model", "/status", "/diff"]);
});

test("known providers read as their own names", () => {
  assert.equal(api.label("lmstudio"), "LM Studio");
  assert.equal(api.label("opencode"), "OpenCode");
  assert.equal(api.label("ollama"), "Ollama");
  assert.equal(api.label("openrouter"), "OpenRouter");
  assert.equal(api.label("openai"), "OpenAI");
  assert.equal(api.label("claude"), "Claude");
  assert.equal(api.label("working"), "Working");
});

test("every provider's quota wears a token colour, known ones their own and the rest a shared fallback", () => {
  const css = source("src/theme.css");
  const colour = (p: string) =>
    new RegExp('\\.quotaBar\\[data-provider="' + p + '"\\][^{]*\\{\\s*--quota: var\\(--[a-z0-9-]+\\);').test(css);
  for (const p of ["claude", "codex", "gemini", "antigravity", "cursor", "opencode", "ollama", "lmstudio", "grok"])
    assert.ok(colour(p), p);
  // Changed expectation: the plan meter is a bar now (.quotaBar), no longer a grid of squares (.quotaGrid).
  assert.match(css, /\.footMeters\[data-provider\],\n\.quotaBar\[data-provider\] \{\n\s*--quota: var\(--mark-slate\);/);
});

test("Expand and Collapse never throw where the screen cannot be taken, and still ask when it can", async () => {
  await actions.toggleFullscreen(false, {} as HTMLElement, {} as Document);
  await actions.toggleFullscreen(true, null, {} as Document);
  const throws = { requestFullscreen() { throw new TypeError("not allowed"); } } as unknown as HTMLElement;
  await actions.toggleFullscreen(false, throws, {} as Document);
  const refuses = { requestFullscreen: () => Promise.reject(new Error("denied")) } as unknown as HTMLElement;
  await actions.toggleFullscreen(false, refuses, {} as Document);
  const asked: string[] = [];
  await actions.toggleFullscreen(false, { requestFullscreen: async () => void asked.push("in") } as unknown as HTMLElement, {} as Document);
  await actions.toggleFullscreen(true, null, { exitFullscreen: async () => void asked.push("out") } as unknown as Document);
  assert.deepEqual(asked, ["in", "out"]);
});

test("Copy says whether the text reached the clipboard, and a refused or missing clipboard is no error", async () => {
  const wrote: string[] = [];
  assert.equal(await actions.copyText("x", { writeText: async (t: string) => void wrote.push(t) }), true);
  assert.deepEqual(wrote, ["x"]);
  assert.equal(await actions.copyText("x", { writeText: () => Promise.reject(new Error("denied")) }), false);
  assert.equal(await actions.copyText("x", { writeText() { throw new Error("no focus"); } }), false);
  assert.equal(await actions.copyText("x", undefined), false);
});
