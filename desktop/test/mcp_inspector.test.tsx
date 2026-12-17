import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { register } from "node:module";
import { renderToStaticMarkup } from "react-dom/server";

// The pages import stylesheets and images, which only the bundler reads: here each is an empty module.
register(
  "data:text/javascript," +
    encodeURIComponent(
      'export async function load(url, context, next) { if (/\\.(css|svg|png)(\\?.*)?$/.test(url)) return { format: "module", source: "export default \'\'", shortCircuit: true }; return next(url, context); }',
    ),
);
const g = globalThis as any;
g.window = g;
g.matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
g.nova = { call: async () => null, listen: () => () => {}, folder: async () => undefined, preview: async () => {} };

const inspector = await import("../src/mcp_inspector");
const pages = await import("../src/pages");

const search = {
  name: "search",
  description: "Find issues by words.",
  inputSchema: {
    type: "object",
    properties: { q: { type: "string" }, limit: { type: "integer" }, open: { type: "boolean" }, tag: { type: "string" } },
    required: ["q", "limit", "open"],
  },
};

test("the arguments start from the schema's required properties", () => {
  assert.deepEqual(JSON.parse(inspector.skeleton(search.inputSchema)), { q: "", limit: 0, open: false });
  assert.equal(inspector.skeleton({ type: "object" }), "{}");
});

test("arguments must be a JSON object", () => {
  assert.deepEqual(inspector.parseArguments(" "), { value: {} });
  assert.deepEqual(inspector.parseArguments('{"q":"x"}'), { value: { q: "x" } });
  assert.deepEqual(inspector.parseArguments("{q:"), { error: "Arguments are not valid JSON." });
  assert.deepEqual(inspector.parseArguments("[1]"), { error: "Arguments must be a JSON object." });
  assert.deepEqual(inspector.parseArguments("null"), { error: "Arguments must be a JSON object." });
});

test("Run sends the parsed arguments to the configured connector, and bad JSON never leaves the page", async (t) => {
  const run = t.mock.method(inspector.mcp, "run", async () => ({ ok: true, output: "{}", truncated: false, ms: 4 }));
  assert.deepEqual(await inspector.runTool("gh", "search", "{q:"), { error: "Arguments are not valid JSON." });
  assert.equal(run.mock.callCount(), 0);
  const got = await inspector.runTool("gh", "search", '{"q":"bug"}');
  assert.deepEqual(run.mock.calls[0].arguments, ["gh", "search", { q: "bug" }]);
  assert.equal((got as { ok: boolean }).ok, true);
  run.mock.mockImplementation(async () => {
    throw new Error("That connector is gone.");
  });
  assert.deepEqual(await inspector.runTool("gh", "search", "{}"), { error: "That connector is gone." });
});

test("a run still pending when the person picks another tool never shows under it", async (t) => {
  let land!: (r: object) => void;
  t.mock.method(inspector.mcp, "run", () => new Promise((resolve) => (land = resolve)));
  const done = { ok: true, output: "{}", truncated: false, ms: 3 };
  const guard = inspector.runGuard();
  const shown: unknown[] = [];
  guard.pick("search");
  const stale = inspector.runCurrent(guard, "gh", "search", "{}", (r) => shown.push(r));
  guard.pick("ping");
  land(done);
  assert.equal(await stale, false);
  assert.equal(shown.length, 0, "search's result never shows under ping");
  // Control: a run that is still current shows, and a second run of the same tool makes the first stale.
  guard.pick("search");
  const first = inspector.runCurrent(guard, "gh", "search", "{}", (r) => shown.push(r));
  const landFirst = land;
  const second = inspector.runCurrent(guard, "gh", "search", "{}", (r) => shown.push(r));
  land(done);
  landFirst(done);
  assert.equal(await second, true);
  assert.equal(await first, false);
  assert.deepEqual(shown, [done]);
});

test("the inspector lists the tools beside the chosen tool's schema, arguments and Run", () => {
  const html = renderToStaticMarkup(
    <inspector.InspectorView
      name="GitHub"
      listing={{ tools: [search, { name: "ping", description: "", inputSchema: { type: "object" } }] }}
      tool={search}
      args={'{\n  "q": ""\n}'}
      running={false}
      edit={() => {}}
      pick={() => {}}
      run={() => {}}
      retry={() => {}}
      close={() => {}}
    />,
  );
  assert.match(html, /role="dialog"/);
  assert.match(html, /aria-label="GitHub tools"/);
  assert.match(html, /<button[^>]*aria-pressed="true"[^>]*>search<\/button>/);
  assert.match(html, /<button[^>]*aria-pressed="false"[^>]*>ping<\/button>/);
  assert.match(html, /Find issues by words\./);
  assert.match(html, /&quot;required&quot;/, "the schema is shown");
  assert.match(html, /<textarea[^>]*aria-label="Arguments"/);
  assert.match(html, /<button[^>]*class="sq solid"[^>]*>.*Run<\/button>/);
  assert.doesNotMatch(html, /style="/, "no inline styles");
  assert.doesNotMatch(html, /\u00b7/);
});

test("a run's output and a failure each show, with their time", () => {
  const view = (run: object) =>
    renderToStaticMarkup(
      <inspector.InspectorView
        name="GitHub"
        listing={{ tools: [search] }}
        tool={search}
        args="{}"
        running={false}
        result={run as never}
        edit={() => {}}
        pick={() => {}}
        run={() => {}}
        retry={() => {}}
        close={() => {}}
      />,
    );
  const ok = view({ ok: true, output: '{\n  "n": 3\n}', truncated: true, ms: 12 });
  assert.match(ok, /<pre[^>]*aria-label="Output"[^>]*>\{\n  &quot;n&quot;: 3\n\}<\/pre>/);
  assert.match(ok, /Done in 12 ms/);
  assert.match(ok, /Output cut short/);
  assert.doesNotMatch(ok, /role="alert"/);
  const bad = view({ ok: false, output: "", truncated: false, error: "q is required", ms: 7 });
  assert.match(bad, /role="alert"[^>]*>q is required</);
  assert.match(bad, /Failed in 7 ms/);
  const local = view({ error: "Arguments are not valid JSON." });
  assert.match(local, /role="alert"[^>]*>Arguments are not valid JSON\.</);
});

test("reading, an empty list and a failed read each say so", () => {
  const view = (listing: object) =>
    renderToStaticMarkup(
      <inspector.InspectorView
        name="GitHub"
        listing={listing}
        args="{}"
        running={false}
        edit={() => {}}
        pick={() => {}}
        run={() => {}}
        retry={() => {}}
        close={() => {}}
      />,
    );
  assert.match(view({}), /Reading tools/);
  assert.match(view({ tools: [] }), /This server lists no tools\./);
  const failed = view({ error: "The server did not answer within 10 seconds." });
  assert.match(failed, /role="alert"[^>]*>The server did not answer within 10 seconds\.</);
  assert.match(failed, />Try again<\/button>/);
});

test("each installed connector offers Inspect, and the inspector loads only when opened", () => {
  const html = renderToStaticMarkup(
    <pages.Connectors
      tools={{ catalog: [], installed: [{ id: "gh", name: "GitHub", kind: "stdio", providers: {}, teammates: {} }] }}
      pilots={[]}
      refresh={() => {}}
    />,
  );
  assert.match(html, /<button[^>]*aria-label="Inspect GitHub"[^>]*>Inspect<\/button>/);
  const source = readFileSync(new URL("../src/pages.tsx", import.meta.url), "utf8");
  assert.doesNotMatch(source, /^import[^;]*from "\.\/mcp_inspector"/m, "never a static import");
  assert.match(source, /import\("\.\/mcp_inspector"\)/);
});

test("the inspector's stylesheet styles only its own dialog, never the Details pane", () => {
  // The Details pane is a .scroll.inspector (pages.tsx). A bare .inspector rule here made that pane an 880 px grid,
  // 600 px tall with its scroll cut off, once this lazy sheet loaded; and theme.css's .inspector rules reached the dialog.
  const html = renderToStaticMarkup(
    <inspector.InspectorView
      name="GitHub"
      listing={{ tools: [search] }}
      tool={search}
      args="{}"
      running={false}
      edit={() => {}}
      pick={() => {}}
      run={() => {}}
      retry={() => {}}
      close={() => {}}
    />,
  );
  const classes = html.match(/^<div class="([^"]*)"/)?.[1].split(" ") ?? [];
  assert.ok(classes.includes("mcpInspector"), `the dialog wears its own class: ${classes}`);
  assert.ok(!classes.includes("inspector"), "the dialog never wears the Details pane's class");
  const sheet = readFileSync(new URL("../src/mcp_inspector.css", import.meta.url), "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
  assert.doesNotMatch(sheet, /@/, "no at-rule: every rule is a plain selector list this test reads");
  const selectors = [...sheet.matchAll(/([^{}]+)\{[^{}]*\}/g)].flatMap((m) => m[1].split(",").map((s) => s.trim()));
  assert.ok(selectors.length >= 10, `control: the sheet's selectors are read (${selectors.length})`);
  for (const s of selectors) {
    assert.match(s, /^\.mcpInspector(?![\w-])/, `${s} starts at the inspector dialog`);
    assert.doesNotMatch(s, /\.inspector(?![\w-])/, `${s} never names the Details pane's .inspector`);
  }
  // The tool's heading took its margin from theme.css's .inspector h3; without it the page-wide h3 margin pushed the
  // output out of the dialog. The column's gap spaces it, as every other row there.
  assert.match(sheet, /\n\.mcpInspector \.tool h3 \{\n  margin: 0;\n/);
});
