import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { register } from "node:module";
import { renderToStaticMarkup } from "react-dom/server";

// The page imports stylesheets and images, which only the bundler reads: here each is an empty module.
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

const plugins = await import("../src/plugins");

const providers = [
  { id: "claude", name: "Claude" },
  { id: "codex", name: "Codex" },
  { id: "gemini", name: "Gemini" },
] as never[];
const feed = (over: object = {}) =>
  ({
    id: "conn-feed",
    name: "Feed",
    description: "A canned events feed.",
    providers: {},
    teammates: {},
    plugin: { id: "feed", version: "1.0.0" },
    ...over,
  }) as never;
const row = (p: never, over: object = {}) =>
  renderToStaticMarkup(
    <plugins.PluginRow
      p={p}
      providers={providers}
      state={{}}
      toggle={() => {}}
      check={() => {}}
      inspect={() => {}}
      uninstall={() => {}}
      {...over}
    />,
  );

test("a plugin on for no agent says Disabled and names no agent", () => {
  const html = row(feed());
  assert.match(html, /data-on="false"[^>]*>Disabled</);
  assert.doesNotMatch(html, />Enabled</);
  assert.match(html, /role="switch"[^>]*aria-checked="false"/);
  assert.doesNotMatch(html, /\u00b7/);
});

test("a plugin on for some agents says Enabled and names each one", () => {
  const html = row(feed({ providers: { claude: true, codex: false, gemini: true } }));
  assert.match(html, /data-on="true"[^>]*>Enabled</);
  assert.match(html, /<li>Claude<\/li><li>Gemini<\/li>/);
  assert.doesNotMatch(html, /<li>Codex<\/li>/, "an agent switched off is not named");
  assert.match(html, /role="switch"[^>]*aria-checked="true"/);
});

test("a plugin on for every agent says All agents, unless one agent was switched off", () => {
  assert.match(row(feed({ all_agents: true })), /<li>All agents<\/li>/);
  const but = row(feed({ all_agents: true, providers: { claude: true, codex: false, gemini: true } }));
  assert.doesNotMatch(but, /All agents/);
  assert.match(but, /<li>Claude<\/li><li>Gemini<\/li>/);
});

test("scoped to one agent, the badge and switch follow that agent alone", () => {
  const p = feed({ providers: { claude: true } });
  assert.match(row(p, { provider: "claude" }), /data-on="true"[^>]*>Enabled</);
  const codex = row(p, { provider: "codex" });
  assert.match(codex, /data-on="false"[^>]*>Disabled</);
  assert.match(codex, /role="switch"[^>]*aria-label="Feed for Codex"[^>]*aria-checked="false"/);
  assert.match(row(feed({ all_agents: true }), { provider: "codex" }), /data-on="true"/, "every agent covers this one");
});

test("the switch turns one agent on, or every agent at once when no agent is picked, and says what it did", async (t) => {
  const sw = t.mock.method(plugins.plugin, "switch", async () => ({}));
  assert.deepEqual(await plugins.flip(feed(), "claude"), { note: "Enabled Feed for Claude" });
  assert.deepEqual(sw.mock.calls[0].arguments, ["conn-feed", "claude", true]);
  assert.deepEqual(await plugins.flip(feed({ providers: { claude: true } }), "claude"), { note: "Disabled Feed for Claude" });
  assert.deepEqual(sw.mock.calls[1].arguments, ["conn-feed", "claude", false]);
  assert.deepEqual(await plugins.flip(feed()), { note: "Enabled Feed for all agents" });
  assert.deepEqual(sw.mock.calls[2].arguments, ["conn-feed", "agents", true]);
  assert.deepEqual(await plugins.flip(feed({ providers: { codex: true } })), { note: "Disabled Feed" });
  assert.deepEqual(sw.mock.calls[3].arguments, ["conn-feed", "agents", false]);
});

test("a switch that fails says why, and never reads as done", async (t) => {
  t.mock.method(plugins.plugin, "switch", async () => {
    throw new Error("That connector is gone.");
  });
  assert.deepEqual(await plugins.flip(feed(), "claude"), { error: "Couldn't enable Feed: That connector is gone." });
  const html = row(feed(), { state: { error: "Couldn't enable Feed: That connector is gone." } });
  assert.match(html, /role="alert"[^>]*>Couldn&#x27;t enable Feed: That connector is gone\.</);
  assert.doesNotMatch(html, /role="status"/);
});

test("while a switch is on its way the row is busy, and once done it says so", () => {
  const busy = row(feed(), { state: { busy: true } });
  assert.match(busy, /role="switch"[^>]*aria-busy="true"[^>]*disabled=""/);
  const done = row(feed({ providers: { claude: true } }), { state: { note: "Enabled Feed for Claude" } });
  assert.match(done, /role="status"[^>]*>Enabled Feed for Claude</);
});

test("Check reads the plugin's live tools, and says how many or why it failed", async (t) => {
  const tools = t.mock.method(plugins.plugin, "tools", async () => ({
    id: "conn-feed",
    name: "Feed",
    tools: [{ name: "pull" }, { name: "ping" }],
  }));
  const ok = await plugins.check("conn-feed");
  assert.deepEqual(tools.mock.calls[0].arguments, ["conn-feed"]);
  assert.deepEqual(ok, { tools: ["pull", "ping"] });
  assert.equal(plugins.checkLine(ok), "OK: 2 tools");
  assert.equal(plugins.checkLine({ tools: ["pull"] }), "OK: 1 tool");
  assert.equal(plugins.checkLine({ tools: [] }), "OK: no tools");
  tools.mock.mockImplementation(async () => {
    throw new Error("The server did not start within 10 seconds.");
  });
  const bad = await plugins.check("conn-feed");
  assert.deepEqual(bad, { error: "The server did not start within 10 seconds." });

  const shown = row(feed(), { state: { check: ok } });
  assert.match(shown, /role="status"[^>]*>OK: 2 tools<\/p>/);
  assert.match(shown, /<li>pull<\/li><li>ping<\/li>/);
  const failed = row(feed(), { state: { check: bad } });
  assert.match(failed, /role="alert"[^>]*>The server did not start within 10 seconds\.</);
  const checking = row(feed(), { state: { check: { checking: true } } });
  assert.match(checking, /<button[^>]*disabled=""[^>]*>.*Checking<\/button>/);
});

test("each plugin offers Check, Inspect and Uninstall, and the inspector loads only when opened", () => {
  const html = row(feed());
  assert.match(html, /<button[^>]*aria-label="Check Feed"[^>]*>.*Check<\/button>/);
  assert.match(html, /<button[^>]*aria-label="Inspect Feed tools"[^>]*>Inspect<\/button>/);
  assert.match(html, /<button[^>]*>Uninstall<\/button>/);
  const source = readFileSync(new URL("../src/plugins.tsx", import.meta.url), "utf8");
  assert.doesNotMatch(source, /^import[^;]*from "\.\/mcp_inspector"/m, "never a static import");
  assert.match(source, /import\("\.\/mcp_inspector"\)/);
  assert.doesNotMatch(source, /\u00b7/);
  assert.doesNotMatch(source, /#[0-9a-f]{3,8}\b/i, "no raw colours");
});

test("the catalog lists each shipped plugin with Preview, and one already installed says so", () => {
  const entries = [
    { id: "feed", name: "Feed", url: "https://example.invalid/feed.git", note: "A canned events feed." },
    { id: "notes", name: "Notes", url: "https://example.invalid/notes.git", note: "Notes as a source." },
  ];
  const html = renderToStaticMarkup(
    <plugins.CatalogList entries={entries} installed={[feed()]} preview={() => {}} busy="" />,
  );
  assert.match(html, /<h3>Available from catalog<\/h3>/);
  assert.match(html, /Feed.*Installed/);
  assert.match(html, /Notes as a source\./);
  assert.match(html, /<button[^>]*aria-label="Preview Notes"[^>]*>Preview<\/button>/);
  assert.doesNotMatch(html, /aria-label="Preview Feed"/);
  assert.equal(renderToStaticMarkup(<plugins.CatalogList entries={[]} installed={[]} preview={() => {}} busy="" />), "");
});
