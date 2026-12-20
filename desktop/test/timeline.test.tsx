import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { register } from "node:module";
import { renderToStaticMarkup } from "react-dom/server";

// The area imports stylesheets, which only the bundler reads: here each is an empty module. The bridge is a stub that
// answers nothing, so Control's own reads (runs, routines, PRs) stay loading.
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

const tl = await import("../src/timeline");
const pages = await import("../src/pages");

const MIN = 60_000;
const HOUR = 60 * MIN;
const NOW = Date.now();
const machines = [
  { key: "kd", name: "Desk", this: true, online: true, form: "laptop" },
  { key: "kb", name: "Birch", this: false, online: true, form: "desktop" },
  { key: "kf", name: "Forge", this: false, online: true, form: "server" },
  { key: "ke", name: "Elm", this: false, online: false, form: "laptop" },
];
const names = ["Studio", "Harbor", "Atlas"];
const order = names.map((n) => "git:example.test/acme/" + n.toLowerCase());
const projectOf = (t: any) => ({ key: t.repo, name: t.workspace, mark: { pattern: "ring", tone: "--mark-slate" } });
const thread = (id: string, over: Record<string, unknown> = {}) => ({
  id, title: "Thread " + id, workspace: "Studio", repo: order[0], status: "Done", machine_key: null, machine_name: "",
  agent: "claude", last_at_ms: NOW - 10 * MIN, ...over,
});
const run = (id: string, from: number, to: number | null, result = to == null ? "open" : "finished", asks: number[] = []) =>
  ({ thread_id: id, started_at_ms: from, ended_at_ms: to, result, asks });
const lanesAt = (items: any[], hours: number, open: string[] = [], ms: any[] = machines) =>
  tl.lanesOf({ items, machines: ms, order, ...tl.windowOf(NOW, hours), open: new Set(open) });
const render = (lanes: any[], hours = 6) =>
  renderToStaticMarkup(<tl.Timeline lanes={lanes} now={NOW} hours={hours} zoom={() => {}} toggle={() => {}} open={() => {}} />);
const count = (html: string, re: RegExp) => html.match(re)?.length || 0;
const shape = (lane: any) => lane.rows.map((r: any) =>
  r.kind === "block" ? "block:" + r.project.name + (r.open ? ":open" : "") : r.kind === "item" ? r.item.project.name : r.open ? "less" : "more:" + r.count);

// A busy day: 40 coding threads across 4 computers and 3 projects, every one run in the last four hours. Lane i % 4,
// project i % 3: each computer holds 10 threads, Studio 4 of them on Desk, Harbor and Atlas 3 each.
const busy = () => {
  const threads: any[] = [];
  const runs: any[] = [];
  for (let i = 0; i < 40; i++) {
    const m = machines[i % 4];
    const id = String(i + 1);
    const status = m.online && i % 5 === 0 ? "Working" : i % 9 === 4 ? "Failed" : "Done";
    const from = NOW - (i * 5 + 20) * MIN;
    threads.push(thread(id, { workspace: names[i % 3], repo: order[i % 3], status, machine_key: m.this ? null : m.key,
      machine_name: m.this ? "" : m.name, last_at_ms: status === "Working" ? NOW : from + 15 * MIN }));
    runs.push(run(id, from, status === "Working" ? null : from + 15 * MIN, status === "Failed" ? "failed" : undefined));
  }
  return tl.itemsOf({ threads, runs, pending: new Set(), now: NOW, projectOf });
};

test("a busy day folds: 40 threads on 4 computers show at most four rows a computer, the rest behind N more", () => {
  const lanes = lanesAt(busy(), 6);
  assert.deepEqual(lanes.map((l) => l.name), ["Desk", "Birch", "Forge", "Elm"], "this computer first, then Devices order");
  for (const lane of lanes) {
    const shown = lane.rows.filter((r) => r.kind !== "more");
    assert.ok(shown.length <= tl.LANE_ROWS, lane.name + " shows " + shown.length + " rows");
    const held = shown.reduce((n, r) => n + (r.kind === "item" ? 1 : r.kind === "block" ? r.items.length : 0), 0);
    const more = lane.rows.find((r) => r.kind === "more");
    assert.equal(held + (more?.kind === "more" ? more.count : 0), 10, lane.name + " accounts for every thread once");
  }
  // A project with more threads than a block holds folds to one row; the next projects follow in the sidebar's order.
  assert.deepEqual(shape(lanes[0]), ["block:Studio", "Harbor", "Harbor", "Harbor", "more:3"]);
  const html = render(lanes);
  assert.ok(count(html, /class="tlRow[ "]/g) <= 4 * (tl.LANE_ROWS + 1), "the card stays short");
  assert.match(html, />4 threads</);
  assert.match(html, />3 more</);
  assert.doesNotMatch(html, /\u00b7/);
});

test("N more unfolds a computer and a folded project unfolds in place", () => {
  const items = busy();
  assert.deepEqual(shape(lanesAt(items, 6, ["this"])[0]),
    ["block:Studio", "Harbor", "Harbor", "Harbor", "Atlas", "Atlas", "Atlas", "less"]);
  const block = lanesAt(items, 6, ["this/" + order[0]])[0];
  assert.deepEqual(shape(block), ["block:Studio:open", "Studio", "Studio", "Studio", "more:7"]);
  assert.match(render([block]), /aria-expanded="true"[^>]*><span>4 threads/);
});

test("only three running bars drift at once, whatever runs", () => {
  const lanes = lanesAt(busy(), 6, ["this", "kb", "kf", "ke", ...["this", "kb", "kf", "ke"].flatMap((l) => order.map((p) => l + "/" + p))]);
  const html = render(lanes);
  assert.ok(count(html, /class="tlBar" data-s="running"/g) >= 6, "every running turn is drawn");
  assert.equal(count(html, /data-drift="true"/g), 3);
  assert.doesNotMatch(html, /data-s="done" data-drift/, "finished work is still");
});

test("an idle computer is one line; finished work outside the window drops off and a wider zoom brings it back", () => {
  const items = tl.itemsOf({
    threads: [thread("1", { machine_key: "kb", machine_name: "Birch", last_at_ms: NOW - 10 * HOUR })],
    runs: [run("1", NOW - 11 * HOUR, NOW - 10 * HOUR)],
    pending: new Set(), now: NOW, projectOf,
  });
  const six = lanesAt(items, 6);
  assert.deepEqual(six.map((l) => l.rows.length), [0, 0, 0, 0], "ten hours ago is outside six hours");
  const html = render(six);
  assert.equal(count(html, /data-idle="true"/g), 4);
  assert.match(html, /<b>Desk<\/b><small>Nothing ran here<\/small>/);
  assert.match(html, /<b>Birch<\/b><small>Idle since /);
  assert.match(html, /<b>Elm<\/b><small>Offline<\/small>/);
  const day = lanesAt(items, 24);
  assert.deepEqual(shape(day[1]), ["Studio"]);
  assert.match(render(day, 24), /class="tlBar" data-s="done"/);
  assert.deepEqual(tl.ZOOMS, [1, 6, 24]);
  assert.match(render(day, 24), /aria-pressed="true">24 h</);
});

test("nothing is drawn that the store did not record: a finished thread with no turns has no row", () => {
  const items = tl.itemsOf({ threads: [thread("1")], runs: [], pending: new Set(), now: NOW, projectOf });
  assert.deepEqual(items[0].spans, []);
  assert.deepEqual(lanesAt(items, 24)[0].rows, []);
  // A thread running now is drawn from when it started, even before the runs station has read it.
  const live = tl.itemsOf({ threads: [thread("2", { status: "Working", started_at_ms: NOW - 30 * MIN })], pending: new Set(),
    now: NOW, projectOf });
  assert.deepEqual(live[0].spans, [{ from: NOW - 30 * MIN, to: NOW, state: "running", asks: [] }]);
});

test("a person needed is a still violet tick at that minute with a wash to now; answered, the tick goes quiet", () => {
  const asks = [NOW - 50 * MIN, NOW - 20 * MIN];
  const waiting = tl.itemsOf({
    threads: [thread("1", { status: "NeedsYou", last_at_ms: asks[1] })],
    runs: [run("1", NOW - HOUR, null, "open", asks)],
    pending: new Set(["1"]), now: NOW, projectOf,
  });
  assert.equal(waiting[0].state, "Needs you");
  const html = render(lanesAt(waiting, 6));
  assert.equal(count(html, /class="tlTick"/g), 2);
  assert.equal(count(html, /class="tlTick" data-open="true"/g), 1, "only the open ask is violet");
  assert.equal(count(html, /class="tlWash"/g), 1);
  assert.doesNotMatch(html, /data-drift/, "work that waits on the person does not move");
  assert.match(html, /<span class="needs">1 needs you<\/span>/);
  const answered = tl.itemsOf({
    threads: [thread("1", { status: "Working" })],
    runs: [run("1", NOW - HOUR, null, "open", asks)],
    pending: new Set(), now: NOW, projectOf,
  });
  const after = render(lanesAt(answered, 6));
  assert.equal(count(after, /class="tlTick"/g), 2);
  assert.doesNotMatch(after, /data-open|tlWash/);
});

test("a thread keeps its own row: its project mark and title over the bar, later turns on the same row", () => {
  const items = tl.itemsOf({
    threads: [thread("1", { title: "Fix the login" })],
    runs: [run("1", NOW - 3 * HOUR, NOW - 2 * HOUR, "failed"), run("1", NOW - HOUR, NOW - 40 * MIN)],
    pending: new Set(), now: NOW, projectOf,
  });
  const lanes = lanesAt(items, 6);
  assert.deepEqual(shape(lanes[0]), ["Studio"]);
  const html = render(lanes);
  assert.equal(count(html, /class="tlRow"/g), 1);
  assert.match(html, /class="tlLabel" data-state="Done"[^>]*><svg class="projectMark[^"]*"[^>]*>.*?<span>Fix the login<\/span>/);
  assert.match(html, /class="tlBar" data-s="failed"/);
  assert.match(html, /class="tlBar" data-s="done"/);
  // The hover panel names the project, the computer and the provider; the row itself does not.
  assert.match(html, /class="tlPanel" role="tooltip"><b>Fix the login<\/b><small>Studio on Desk<\/small>/);
  assert.match(html, /<small>Claude<\/small>/);
});

test("a Pilot's mark shows only where a Pilot ran the work; a scheduled routine is a ghost on its own row", () => {
  const items = tl.itemsOf({
    threads: [thread("1", { title: "Update packages" }), thread("2", { title: "By hand" })],
    runs: [run("1", NOW - HOUR, NOW - 50 * MIN), run("2", NOW - HOUR, NOW - 30 * MIN)],
    routines: [
      { id: "builder", pilot: "builder", title: "Update packages", next_at: NOW + 3 * HOUR, pilot_local: true,
        routine: { enabled: true }, runs: [{ status: "done", thread_id: 1, started_at: NOW - HOUR, ended_at: NOW - 50 * MIN }] },
      { id: "scout", pilot: "scout", title: "Summarise pull requests", next_at: NOW + 30 * MIN, pilot_local: true,
        routine: { enabled: true }, runs: [] },
    ],
    pending: new Set(), now: NOW, projectOf,
  });
  assert.deepEqual(items.map((i) => [i.title, i.pilot || ""]),
    [["Update packages", "builder"], ["By hand", ""], ["Summarise pull requests", "scout"]]);
  const html = render(lanesAt(items, 6));
  assert.equal(count(html, /class="bot /g), 2, "a mark beside each routine's title, none beside the hand-run thread");
  assert.match(html, /class="tlBar" data-s="scheduled"/);
  assert.match(html, /<span>Routines<\/span>/);
});

test("Control opens on one summary line and a timeline, then lists that lead with the thread", () => {
  const threads = [
    thread("1", { title: "Fix the login", status: "Working", started_at_ms: NOW - 20 * MIN }),
    thread("2", { title: "Ship the icons", status: "NeedsYou", machine_key: "kb", machine_name: "Birch" }),
    thread("3", { title: "Tidy docs", status: "Waiting" }),
    thread("4", { title: "Old work" }),
  ];
  const meters = [{ account_id: "a1", provider: "claude", state: { state: "ok" },
    session: { label: "Session", used_pct: 38, resets_at: NOW + HOUR, window_mins: 300 } }];
  const html = renderToStaticMarkup(
    <pages.Station
      {...({ page: "Control", providers: [], machines, go: () => {}, rev: 0, refresh: () => {}, usage: { meters }, projectOf,
        home: { workbench: { threads }, projects: [], spaces: [], channels: [], pilots: [],
          pending: [{ item: { id: "q", thread_id: 2, tool: "Bash", label: "Run npm install" }, vendor: false }] } } as any)}
    />,
  );
  const line = html.match(/<div class="tlSum" role="group" aria-label="Summary">(.*?)<\/div>/)?.[1] || "";
  assert.match(line, /<b>2<\/b> running/);
  assert.match(line, /<b>1<\/b> needs you/);
  assert.match(line, /Plan <b>62%<\/b> left/);
  assert.doesNotMatch(html, /text-2xl|Machines online/, "no tiles");
  assert.ok(html.indexOf('class="tlSum"') < html.indexOf('aria-label="What runs where"'), "the line is the timeline's legend");
  // Needs you keeps its shield, Review, Approve and Deny, and leads with the thread and the computer.
  const needs = html.slice(html.indexOf('aria-label="Needs you"'), html.indexOf('aria-label="Running now"'));
  assert.match(needs, /<b class="block truncate">Run npm install<\/b><small class="tlWhere muted"><svg class="projectMark[^"]*"[^>]*>.*?<span>Ship the icons<\/span><span>Birch<\/span>/);
  for (const word of [">Review", ">Approve<", ">Deny<"]) assert.ok(needs.includes(word), word);
  const running = html.slice(html.indexOf('aria-label="Running now"'));
  assert.match(running, /<b class="block truncate">Fix the login<\/b><small class="tlWhere muted"><span>Running<\/span><span>Desk<\/span>/);
  assert.match(running, /<b class="block truncate">Tidy docs<\/b><small class="tlWhere muted"><span>Waiting<\/span>/);
  assert.doesNotMatch(running, /Old work/);
});

test("the hours beside now leave room for now's own label", () => {
  const at = new Date(2026, 11, 20, 19, 33).getTime();
  const html = renderToStaticMarkup(<tl.Timeline lanes={[]} now={at} hours={6} zoom={() => {}} toggle={() => {}} open={() => {}} />);
  const hour = (h: number) => ">" + tl.clock(new Date(2026, 11, 20, h).getTime()) + "<";
  assert.ok(html.includes(hour(19)), "33 minutes before now has room");
  assert.ok(!html.includes(hour(20)), "27 minutes after now would touch now's label");
  assert.ok(html.includes('class="tlNowLabel"'));
});

test("the drift runs on a theme token, never a raw duration", async () => {
  const { readFileSync } = await import("node:fs");
  const css = readFileSync(new URL("../src/pages_v2.css", import.meta.url), "utf8");
  const theme = readFileSync(new URL("../src/theme.css", import.meta.url), "utf8");
  const drift = css.match(/animation:\s*tlDrift\s+([^;]+);/);
  assert.ok(drift, "the timeline's drift animation is declared");
  const timing = drift[1];
  assert.doesNotMatch(timing, /\d+(\.\d+)?m?s\b/, "no raw duration, fallback included: " + timing);
  const token = timing.match(/var\((--[a-z0-9-]+)\)/)?.[1];
  assert.ok(token, "the duration is a var(): " + timing);
  const root = theme.slice(theme.indexOf(":root {"), theme.indexOf("}", theme.indexOf(":root {")));
  assert.match(root, new RegExp("\\n\\s*" + token + ":\\s*\\d"), token + " is a :root token in theme.css");
});
