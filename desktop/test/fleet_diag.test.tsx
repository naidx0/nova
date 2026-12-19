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

test("before admission is confirmed the report shows no path at all", async (t) => {
  const html = renderToStaticMarkup(<diag.PingReport report={{
    ...reachable, reachable: false, transport: null, rtt_ms: null, providers: [],
    problem: "Studio is not admitted on this computer.", hint: "Admit Studio under Machines.",
  }} />);
  assert.doesNotMatch(html, /Path/);
  assert.match(html, /Unreachable/);
  t.mock.method(connect, "ping", async () => { throw Error("Error: offline"); });
  assert.equal((await diag.testConnection(KEY)).transport, null);
});

/** A ping whose answer the test releases when it chooses. */
function held(t: any) {
  const pending: ((r: ConnectPing) => void)[] = [];
  t.mock.method(connect, "ping", () => new Promise<ConnectPing>((done) => pending.push(done)));
  return pending;
}

test("a computer revoked or changed while its test runs never shows that test's late answer", async (t) => {
  const answers = held(t);
  const shown: (ConnectPing | undefined)[] = [];
  const busy: boolean[] = [];
  const card = diag.tester((r) => shown.push(r), (b) => busy.push(b));
  const late = card.run(KEY);
  card.drop();
  answers[0](reachable);
  await late;
  // Both starting a test and dropping clear any previous report; the late answer is discarded.
  assert.deepEqual(shown, [undefined, undefined], "the dropped card shows nothing, and the late answer is not shown");
  assert.deepEqual(busy, [true, false]);
});

test("a newer test on the same card clears the prior report and wins over an older one that answers last", async (t) => {
  const answers = held(t);
  const shown: (ConnectPing | undefined)[] = [];
  const card = diag.tester((r) => shown.push(r), () => {});
  const first = card.run(KEY);
  const second = card.run(KEY);
  const fresh = { ...reachable, rtt_ms: 7 };
  answers[1](fresh);
  await second;
  answers[0](reachable);
  await first;
  assert.deepEqual(shown, [undefined, undefined, fresh]);
});

test("only an admitted computer's card offers Test connection", () => {
  const pages = readFileSync(new URL("../src/pages.tsx", import.meta.url), "utf8");
  assert.match(pages, /!m\.this && peer\?\.state === "Active" && <Suspense fallback=\{null\}><TestConnection key=\{m\.key\}/);
});

test("the Machines card loads Test connection lazily, so the launch chunk does not grow", () => {
  const pages = readFileSync(new URL("../src/pages.tsx", import.meta.url), "utf8");
  assert.match(pages, /lazy\(\(\) => import\("\.\/fleet_diag"\)/);
  assert.doesNotMatch(pages, /from "\.\/fleet_diag"/);
  const main = readFileSync(new URL("../src/main.tsx", import.meta.url), "utf8");
  assert.doesNotMatch(main, /fleet_diag/);
});

const { machineWord } = await import("../src/connect");
const row = (over: Partial<import("../src/api").ConnectMachine>): import("../src/api").ConnectMachine => ({
  key: KEY, name: "Studio", this: false, state: "Active", online: false, transport: null, rtt_ms: null, os: null,
  providers: [], status: "offline", reason: "Studio is asleep.", seen_at: null, ...over,
});

test("each computer state reads as one plain word with its own tone", () => {
  const now = new Date(2026, 11, 18, 15, 0).getTime();
  const words = {
    this: ["This computer", "green"], online: ["Online", "green"], connecting: ["Connecting", "muted"],
    allow: ["Waiting for you to allow it", "NeedsYou"], waiting: ["Waiting to be allowed", "NeedsYou"],
    offline: ["Offline", "muted"], update: ["Needs an update (0.9.0)", "NeedsYou"], removed: ["Access removed", "red"],
  } as const;
  for (const [status, [word, tone]] of Object.entries(words)) {
    const m = row({ status: status as any, version: "0.9.0", online: status === "online" || status === "update" });
    assert.deepEqual(machineWord(m, now), { word, tone }, status);
  }
  // Last seen today is a time, earlier a date.
  const today = new Date(2026, 11, 18, 9, 5).getTime();
  assert.equal(machineWord(row({ seen_at: today }), now).word, "Offline since 9:05 AM");
  assert.equal(machineWord(row({ seen_at: new Date(2026, 11, 2, 9, 5).getTime() }), now).word, "Offline since Dec 2");
  // A row with no state from the bridge, or one it does not know, is never online unless the link says so.
  assert.deepEqual(machineWord(row({ status: undefined, online: true }), now), { word: "Online", tone: "green" });
  assert.deepEqual(machineWord(row({ status: undefined, online: false }), now), { word: "Offline", tone: "muted" });
  assert.deepEqual(machineWord(row({ status: "later" as any, online: true }), now), { word: "Offline", tone: "muted" });
});

test("Copy diagnostics puts the computer, its state, its reason and the test result on the clipboard", async () => {
  const report = { ...reachable, reachable: false, transport: "mailbox" as const, rtt_ms: null, providers: [],
    problem: "Studio is offline.", hint: "Open the app on Studio." };
  const text = diag.diagnostics({ name: "Studio", word: "Offline", reason: "Studio is asleep." }, report);
  for (const part of ["Studio", "State: Offline", "Studio is asleep.", "Reachable: no", "Path: No live link",
    "Version: 1.2.3", "OS: windows"])
    assert.ok(text.includes(part), part);
  // A refusal or an exception can contain private connection details. Only show those in the app.
  assert.doesNotMatch(text, /Problem:|Hint:|Studio is offline|Open the app on Studio/);
  const unsafe = diag.diagnostics({ name: "Studio", word: "Online", reason: "" }, {
    ...reachable, problem: "private error", hint: "private hint", version: "private version",
    os: "private platform", providers: ["private provider"],
  });
  assert.doesNotMatch(unsafe, /private/);
  assert.match(unsafe, /Reachable: yes/);
  const html = renderToStaticMarkup(<diag.PingReport report={report} about={{ name: "Studio", word: "Offline", reason: "" }} />);
  assert.match(html, /Copy diagnostics/);
  assert.doesNotMatch(renderToStaticMarkup(<diag.PingReport report={report} />), /Copy diagnostics/);
});
