import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { register } from "node:module";
import { renderToStaticMarkup } from "react-dom/server";
import type { ActionList, ActionRun, ProjectAction } from "../src/api";

// Stylesheets are the bundler's, and the terminal draws in a real window: here each is an empty module.
register(
  "data:text/javascript," +
    encodeURIComponent(
      'export async function load(url, context, next) { if (/\\.(css|svg|png)(\\?.*)?$/.test(url)) return { format: "module", source: "export default \'\'", shortCircuit: true }; if (/@xterm\\//.test(url)) return { format: "module", source: "export class Terminal {} export class FitAddon {}", shortCircuit: true }; return next(url, context); }',
    ),
);

const g = globalThis as any;
g.window = g;
g.matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
g.nova = { call: async () => null, listen: () => () => {}, folder: async () => undefined, preview: async () => {} };

const actions = await import("../src/actions");
const { RunPane } = await import("../src/action_runs");
const source = (name: string) => readFileSync(new URL("../src/" + name, import.meta.url), "utf8");

const run = (id: number, name: string, state: ActionRun["state"], folder = "/p", code: number | null = null): ActionRun => ({
  id, folder, name, command: name, kind: "other", state, code, started: id, ended: state === "running" ? null : id + 1,
});
const action = (name: string, more: Partial<ProjectAction> = {}): ProjectAction => ({
  name, command: name, kind: "other", icon: null, source: "package.json", trusted: true, runOnWorktreeCreate: false, ...more,
});

test("every kind and every icon a project may name has its glyph, the engine's list and the window's alike", () => {
  for (const kind of ["setup", "dev", "test", "build", "lint", "other"] as const) assert.ok(actions.kindIcons[kind], kind);
  const engine = readFileSync(new URL("../../crates/seq-bridge/src/actions.rs", import.meta.url), "utf8");
  const list = engine.match(/pub const ICONS: \[&str; \d+\] = \[([^\]]*)\]/)?.[1] ?? "";
  const names = [...list.matchAll(/"([a-z]+)"/g)].map((m) => m[1]);
  assert.ok(names.length > 0, "read the engine's ICONS");
  assert.deepEqual(Object.keys(actions.namedIcons).sort(), [...names].sort());
});

test("the Terminal shows one tab per action, its latest run, newest first, and only this folder's", () => {
  const all = [run(1, "npm run test", "failed"), run(2, "npm run dev", "running"), run(3, "npm run test", "succeeded"), run(4, "x", "running", "/other")];
  assert.deepEqual(actions.latest(all, "/p").map((r) => r.id), [3, 2]);
  assert.deepEqual(actions.latest(all, "/other").map((r) => r.id), [4]);
  assert.deepEqual(actions.latest(all, undefined), []);
});

test("the shortcut runs the last action run here while the project still offers it, else the project's primary", () => {
  const list: ActionList = { folder: "/p", actions: [action("npm install"), action("npm run dev"), action("npm run test")], primary: "npm run dev", error: null, runs: [] };
  assert.equal(actions.pickShortcut(list, "npm run test")?.name, "npm run test");
  assert.equal(actions.pickShortcut(list, null)?.name, "npm run dev");
  assert.equal(actions.pickShortcut(list, "gone")?.name, "npm run dev");
  assert.equal(actions.pickShortcut({ ...list, primary: null }, null), undefined);
  assert.equal(actions.pickShortcut(null, "npm run test"), undefined);
});

test("the shortcut is Ctrl+Shift+B, or Cmd+Shift+B on a Mac, and nothing near it", () => {
  const key = (k: Partial<KeyboardEvent>) => ({ key: "b", shiftKey: false, ctrlKey: false, metaKey: false, altKey: false, ...k });
  assert.ok(actions.isShortcut(key({ ctrlKey: true, shiftKey: true }), false));
  assert.ok(actions.isShortcut(key({ key: "B", ctrlKey: true, shiftKey: true }), false));
  assert.ok(actions.isShortcut(key({ metaKey: true, shiftKey: true }), true));
  assert.ok(!actions.isShortcut(key({ ctrlKey: true }), false), "Ctrl+B");
  assert.ok(!actions.isShortcut(key({ ctrlKey: true, shiftKey: true, altKey: true }), false));
  assert.ok(!actions.isShortcut(key({ metaKey: true, shiftKey: true }), false), "Cmd on Windows");
  assert.ok(!actions.isShortcut(key({ ctrlKey: true, shiftKey: true }), true), "Ctrl on a Mac");
  assert.ok(!actions.isShortcut(key({ key: "r", ctrlKey: true, shiftKey: true }), false), "reload stays the window's");
});

test("a run says how it stands: running with Stop, failed with its exit code and Run again, in its colour", () => {
  assert.equal(actions.stateText(run(1, "t", "failed", "/p", 2)), "Failed, exit 2");
  assert.equal(actions.stateText(run(1, "t", "failed")), "Failed");
  assert.equal(actions.stateText(run(1, "t", "succeeded")), "Succeeded");
  const pane = (r: ActionRun) => renderToStaticMarkup(<RunPane run={r} theme="light" again={() => {}} />);
  const failed = pane({ ...run(1, "Tests", "failed", "/p", 2), command: "npm test" });
  assert.match(failed, /data-state="failed"/);
  assert.match(failed, /Failed, exit 2/);
  assert.match(failed, /Run again/);
  assert.match(failed, /<code[^>]*>npm test<\/code>/);
  assert.doesNotMatch(failed, />Stop</);
  const running = pane(run(2, "npm run dev", "running"));
  assert.match(running, />Stop</);
  assert.match(running, /spn-ring/);
  assert.doesNotMatch(running, /<code/, "a found action is named by its command: it shows once");
});

test("a project's own command shows in full before its first run, with Run and Cancel", () => {
  const command = "docker compose up --build && ./scripts/seed.sh";
  const html = renderToStaticMarkup(
    <actions.Approve action={action("Up", { command, source: ".nova/actions.json", trusted: false })} run={() => {}} close={() => {}} />,
  );
  assert.match(html, /role="dialog"/);
  assert.ok(html.includes(command.replace(/&/g, "&amp;")), html);
  assert.match(html, /\.nova\/actions\.json/);
  assert.match(html, />Run</);
  assert.match(html, />Cancel</);
});

test("the actions load with the first coding thread and the runs with the Terminal, never in the launch chunk", () => {
  const main = source("main.tsx");
  assert.match(main, /lazy\(\(\) => import\("\.\/actions"\)/);
  assert.doesNotMatch(main, /from "\.\/actions"/);
  assert.match(main, /coding && !guest && scope\.project && \(\s*<Suspense fallback=\{null\}>\s*<ActionsButton/);
  assert.match(main, /topic\.startsWith\("terminal:\/\/"\) \|\| topic\.startsWith\("actions\."\)\) return;/);
  // The menu never pulls in the terminal: a run's output draws in action_runs.tsx, which loads with the Terminal.
  assert.doesNotMatch(source("actions.tsx"), /@xterm|from "\.\/terminal"|from "\.\/action_runs"/);
  const bench = source("workbench.tsx");
  assert.match(bench, /lazy\(\(\) => import\("\.\/action_runs"\)/);
  assert.doesNotMatch(bench, /from "\.\/action_runs"/);
  assert.match(bench, /<TerminalTool scope=\{scope\} theme=\{prefs\.theme\} run=\{p\.run\} open=\{open\} \/>/);
});
