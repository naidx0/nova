import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { register } from "node:module";
import { renderToStaticMarkup } from "react-dom/server";
import type { Scan } from "../src/connector_sheets";

// The sheets import a stylesheet, which only the bundler reads: here it is an empty module.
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

const sheets = await import("../src/connector_sheets");
const pages = await import("../src/pages");

const draft = (over: object = {}) => ({
  name: "Files",
  kind: "stdio" as const,
  command: "npx -y @modelcontextprotocol/server-filesystem",
  url: "",
  env: [],
  headers: [],
  ...over,
});

test("a pasted command line splits into the command and its arguments, quotes kept together", () => {
  assert.deepEqual(sheets.splitCommand("  npx -y   @scope/server  "), ["npx", "-y", "@scope/server"]);
  assert.deepEqual(sheets.splitCommand('"C:\\Program Files\\nodejs\\node.exe" "C:\\My Servers\\a.js" --x'), [
    "C:\\Program Files\\nodejs\\node.exe",
    "C:\\My Servers\\a.js",
    "--x",
  ]);
  assert.deepEqual(sheets.splitCommand("uvx mcp 'two words' \"\""), ["uvx", "mcp", "two words", ""]);
  assert.deepEqual(sheets.splitCommand("   "), []);
});

test("the sheet's checks match the app's: name, command or address, and each variable or header", () => {
  const taken = ["GitHub"];
  assert.equal(sheets.checkDraft(draft(), taken), null);
  assert.equal(sheets.checkDraft(draft({ name: " " }), taken), "Give the server a name of 1 to 40 characters.");
  assert.equal(sheets.checkDraft(draft({ name: "github" }), taken), "A server with that name is already in your connectors.");
  assert.equal(sheets.checkDraft(draft({ command: "  " }), taken), "Enter the command that starts the server.");
  const http = (url: string) => draft({ kind: "http", url });
  assert.equal(sheets.checkDraft(http("https://mcp.example.test/mcp"), taken), null);
  assert.equal(sheets.checkDraft(http("http://127.0.0.1:3000/mcp"), taken), null);
  assert.equal(
    sheets.checkDraft(http("http://mcp.example.test/mcp"), taken),
    "The address must start with https:// (or http://localhost for a server on this computer).",
  );
  const env = (pairs: { key: string; value: string }[]) => draft({ env: pairs });
  assert.equal(sheets.checkDraft(env([{ key: "", value: "" }]), taken), null, "an empty row is left out");
  assert.equal(sheets.checkDraft(env([{ key: "A B", value: "1" }]), taken), "\"A B\" is not a variable name (letters, digits, - and _).");
  assert.equal(sheets.checkDraft(env([{ key: "TOKEN", value: "" }]), taken), "Enter a value for TOKEN.");
  assert.equal(
    sheets.checkDraft(env([{ key: "TOKEN", value: "1" }, { key: "token", value: "2" }]), taken),
    "TOKEN is listed twice.",
  );
  assert.equal(
    sheets.checkDraft(draft({ kind: "http", url: "https://a.test/mcp", headers: [{ key: "Authorization-refresh", value: "x" }] }), taken),
    "Authorization-refresh is where the app keeps a sign-in's refresh token; give the header another name.",
  );
});

test("what the sheet sends: the command split, and only the rows of its own kind as secrets", () => {
  const got = sheets.toRequest(
    draft({
      command: "node \"C:\\My Servers\\a.js\"",
      env: [{ key: "TOKEN", value: "t" }, { key: "", value: "" }],
      headers: [{ key: "X-Api-Key", value: "k" }],
    }),
  );
  assert.deepEqual(got, {
    draft: { name: "Files", kind: "stdio", command: "node", args: ["C:\\My Servers\\a.js"], url: "" },
    secrets: [{ key: "TOKEN", place: "env", value: "t" }],
  });
  const http = sheets.toRequest(
    draft({ kind: "http", url: " https://a.test/mcp ", env: [{ key: "TOKEN", value: "t" }], headers: [{ key: "X-Api-Key", value: "k" }] }),
  );
  assert.deepEqual(http, {
    draft: { name: "Files", kind: "http", command: "", args: [], url: "https://a.test/mcp" },
    secrets: [{ key: "X-Api-Key", place: "header", value: "k" }],
  });
});

test("Test connection runs the checks first and never reaches the app with a bad draft", async (t) => {
  const tried = t.mock.method(sheets.mcp, "test", async () => ({ tools: ["read_file"], error: null, sign_in: false }));
  assert.deepEqual(await sheets.testDraft(draft({ command: "" }), []), { error: "Enter the command that starts the server." });
  assert.equal(tried.mock.callCount(), 0);
  assert.deepEqual(await sheets.testDraft(draft(), []), { tools: ["read_file"], error: null, sign_in: false });
  assert.equal(tried.mock.callCount(), 1);
  tried.mock.mockImplementation(async () => {
    throw new Error("A connector with that name already exists.");
  });
  assert.deepEqual(await sheets.testDraft(draft(), []), { error: "A connector with that name already exists." });
  const refusal = "Its command line holds a credential. Pass it in an environment variable instead.";
  tried.mock.mockImplementation(async () => {
    throw new Error("Error invoking remote method 'rpc': Error: " + refusal);
  });
  assert.deepEqual(await sheets.testDraft(draft(), []), { error: refusal });
});

test("the import picks: each importable server, and what must be entered before it goes", () => {
  const scans: Scan[] = [
    {
      source: "claude",
      label: "Claude Code",
      found: true,
      servers: [
        { name: "github", digest: "g1", secrets: [{ key: "GITHUB_TOKEN", place: "env", keep: "enter" }] },
        { name: "old", digest: "o1", secrets: [], skip: "An SSE server." },
      ],
    },
    { source: "vscode", label: "VS Code", found: true, servers: [{ name: "fetch", digest: "f1", secrets: [] }] },
  ];
  const picked = sheets.importable(scans);
  assert.deepEqual([...picked].sort(), ["claude/g1", "vscode/f1"]);
  // A rescan can remove a server, skip it or change its digest. Keep only the surviving picks.
  const earlier = new Set(["claude/g0", "claude/o1", "vscode/f1", "cursor/gone"]);
  assert.deepEqual([...sheets.importable(scans, earlier)], ["vscode/f1"]);
  assert.equal(
    sheets.missingValue(scans, picked, {}),
    "Enter GITHUB_TOKEN for github, or leave github out.",
  );
  assert.equal(sheets.missingValue(scans, picked, { "claude/g1": { GITHUB_TOKEN: "t" } }), null);
  assert.equal(sheets.missingValue(scans, new Set(["vscode/f1"]), {}), null);
});

test("the connector status dot follows the spacing scale in both dimensions", () => {
  const css = readFileSync(new URL("../src/pages_v2.css", import.meta.url), "utf8");
  const dot = css.match(/\.serverStatus::before\s*\{([^}]+)\}/)?.[1] ?? "";
  assert.match(dot, /width:\s*var\(--space-6\)/);
  assert.match(dot, /height:\s*var\(--space-6\)/);
});

test("each installed server says what its server last answered, with the one thing to do about it", () => {
  const row = (over: object = {}) => ({ kind: "stdio", tool_count: 4, providers: {}, teammates: {}, ...over });
  const on = { providers: { claude: true } };
  assert.deepEqual(pages.serverStatus(row(on), { answer: "ok" }), { tone: "ok", text: "Connected, 4 tools" });
  assert.deepEqual(pages.serverStatus(row({ all_agents: true }), { answer: "ok" }), { tone: "ok", text: "Connected, 4 tools" });
  assert.deepEqual(pages.serverStatus(row(), { answer: "ok" }), { tone: "off", text: "Off for every agent", act: "turn_on" });
  assert.deepEqual(pages.serverStatus(row(on), { answer: "broken", error: "Files did not start." }), {
    tone: "err",
    text: "Files did not start.",
    act: "retry",
  });
  assert.deepEqual(pages.serverStatus(row({ kind: "http" }), { answer: "needs_sign_in" }), {
    tone: "ask",
    text: "Needs sign-in",
    act: "sign_in",
  });
  assert.deepEqual(pages.serverStatus(row(), { answer: "needs_sign_in" }), {
    tone: "ask",
    text: "A value it needs is not in the credential store. Remove it and add it again.",
  });
  assert.deepEqual(pages.serverStatus(row(on), { answer: "not_asked" }), { tone: "idle", text: "Not checked yet", act: "retry" });
  assert.deepEqual(pages.serverStatus(row(on), undefined), { tone: "idle", text: "Not checked yet", act: "retry" });
});

// Changed contract (#453 review): a saved row's headers are not edited in place any more (that comes back with the
// credentials keyed by save), so a server on plain http that wants one is removed and added again with it.
test("a server on plain http that wants a sign-in is told to add it again with a header, not offered a sign-in", () => {
  const row = (host: string) => ({ kind: "http", host, providers: {}, teammates: {} });
  assert.deepEqual(pages.serverStatus(row("http://127.0.0.1"), { answer: "needs_sign_in" }), {
    tone: "ask",
    text: "Needs a header. Remove it and add it again with the header it wants.",
  });
  assert.deepEqual(pages.serverStatus(row("https://mcp.example.test"), { answer: "needs_sign_in" }), {
    tone: "ask",
    text: "Needs sign-in",
    act: "sign_in",
  });
});

test("the add sheet draws its two ways in, the values' fields and both actions", () => {
  const html = renderToStaticMarkup(<sheets.AddServer taken={[]} close={() => {}} added={() => {}} />);
  for (const want of ['aria-label="Add MCP server"', ">Command<", ">URL<", "Environment variables", "Test connection", "Add server"]) {
    assert.ok(html.includes(want), want);
  }
});

test("a row whose launch spec the credential store did not give says so, whatever its server last answered", () => {
  const keychain = "Needs the keychain: the keychain is locked";
  const row = { kind: "stdio", program: "npx", keychain, providers: { claude: true }, teammates: {} };
  assert.deepEqual(pages.serverStatus(row, { answer: "ok" }), { tone: "err", text: keychain });
  assert.deepEqual(pages.serverStatus({ ...row, keychain: undefined }, { answer: "ok" }).tone, "ok");
});
