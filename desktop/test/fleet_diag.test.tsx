import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { renderToStaticMarkup } from "react-dom/server";
import type { ConnectPing } from "../src/api";
import { register } from "node:module";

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

const diag = await import("../src/fleet_diag");
const { connect } = await import("../src/api");

const KEY = "ab".repeat(32);
const reachable: ConnectPing = {
  reachable: true, transport: "lan", rtt_ms: 12, os: "windows", version: "1.2.3",
  providers: ["claude", "codex"], problem: null, hint: null,
};

test("Test connection asks the engine about that one computer by its key", async (t) => {
  const ping = t.mock.method(connect, "ping", async () => reachable);
  assert.deepEqual(await diag.testConnection(KEY), reachable);
  assert.deepEqual(ping.mock.calls[0].arguments, [KEY]);
});

test("a reachable computer shows its path, round trip and agent CLIs", () => {
  const html = renderToStaticMarkup(<diag.PingReport report={reachable} />);
  assert.match(html, /role="status"/);
  assert.match(html, /Reachable/);
  assert.match(html, /Local network/);
  assert.match(html, /12 ms/);
  assert.match(html, /Claude, Codex/);
  assert.match(html, /class="machineState green"/);
  assert.doesNotMatch(html, /class="[^"]*red/);
  const relay = renderToStaticMarkup(<diag.PingReport report={{ ...reachable, transport: "relay" }} />);
  assert.match(relay, /Relay/);
});

test("an unreachable computer says why and what to do, and never shows a latency", () => {
  const html = renderToStaticMarkup(<diag.PingReport report={{
    ...reachable, reachable: false, transport: "mailbox", rtt_ms: null, providers: [],
    problem: "Studio is offline.", hint: "Open the app on Studio and check it is connected to the internet.",
  }} />);
  assert.match(html, /Unreachable/);
  assert.match(html, /No live link/);
  assert.match(html, /class="machineState red"/);
  assert.match(html, /<p><span class="red">Studio is offline\.<\/span><\/p>/);
  assert.match(html, /Open the app on Studio/);
  assert.doesNotMatch(html, / ms</);
});

test("a failed call is still a report the person can read, never a silent nothing", async (t) => {
  t.mock.method(connect, "ping", async () => { throw Error("Error: Sign in on another active computer"); });
  const report = await diag.testConnection(KEY);
  assert.equal(report.reachable, false);
  assert.equal(report.problem, "Sign in on another active computer");
  assert.ok(report.hint);
});

test("the Machines card loads Test connection lazily, so the launch chunk does not grow", () => {
  const pages = readFileSync(new URL("../src/pages.tsx", import.meta.url), "utf8");
  assert.match(pages, /lazy\(\(\) => import\("\.\/fleet_diag"\)/);
  assert.doesNotMatch(pages, /from "\.\/fleet_diag"/);
  const main = readFileSync(new URL("../src/main.tsx", import.meta.url), "utf8");
  assert.doesNotMatch(main, /fleet_diag/);
});
