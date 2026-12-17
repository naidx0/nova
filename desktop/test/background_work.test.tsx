import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { renderToStaticMarkup } from "react-dom/server";
import { readFileSync } from "node:fs";
import { Steps, WaitingLine, WaitingOn, runningCommand, type Background } from "../src/message";
import { BackgroundWork, escapeCloses } from "../src/background_work";

const css = readFileSync(new URL("../src/theme.css", import.meta.url), "utf8");
const rule = (selector: string) => {
  const at = css.indexOf("\n" + selector + " {");
  assert.ok(at >= 0, selector);
  return css.slice(at, css.indexOf("}", at));
};
// The React element a click would reach: the first node under `node` whose props match.
function find(node: any, match: (props: any) => boolean): any {
  if (!node || typeof node !== "object") return undefined;
  if (Array.isArray(node)) {
    for (const child of node) {
      const hit = find(child, match);
      if (hit) return hit;
    }
    return undefined;
  }
  if (node.props && match(node.props)) return node;
  return find(node.props?.children, match);
}
const named = (text: string) => (props: any) => props.children === text;

const T0 = 1_700_000_000_000;
const user = { id: 0, role: "user", kind: "text", body: "run the tests", created_at: T0 };
const term = (id: number, at: number, event: Record<string, unknown>) =>
  ({ id, role: "assistant", kind: "step", run_id: 1, created_at: at, body: JSON.stringify({ type: "step", kind: "term", label: "Ran", ...event }) });
const COMMAND = "npm test --prefix desktop -- --test-name-pattern=\"waiting line\"";

test("a command the turn still runs is background work, timed from the call's first row", () => {
  const started = term(1, T0 + 1000, { target: COMMAND, status: "running", id: "c1" });
  const update = term(2, T0 + 9000, { target: COMMAND, status: "running", id: "c1", detail: "ok 1 - the waiting line" });
  const work = runningCommand([user, started, update]);
  assert.deepEqual(work, {
    id: "command:c1", kind: "command", title: COMMAND, detail: COMMAND, output: "ok 1 - the waiting line", since: T0 + 1000,
  });
  assert.equal(runningCommand([user, term(3, T0, { target: COMMAND, status: "done", id: "c1" })]), undefined, "finished");
  assert.equal(runningCommand([user, { ...started, body: started.body.replace('"term"', '"read"') }]), undefined, "not a command");
  assert.equal(runningCommand([user, started, { id: 4, role: "assistant", kind: "text", body: "Done." }]), undefined, "moved on");
  assert.equal(runningCommand([user]), undefined);
});

test("the waiting line shows its glyph, Waiting, the command, a tabular clock, Details and Stop, and no middle dots", () => {
  const work = runningCommand([user, term(1, T0, { target: COMMAND, status: "running", id: "c1" })])!;
  const line = renderToStaticMarkup(<WaitingLine work={[work]} now={T0 + 895_000} details={() => {}} stop={() => {}} />);
  assert.match(line, /^<div class="waitingOn" role="status"><svg aria-hidden="true" viewBox="0 0 256 256" fill="currentColor"><path d="M128,128a8/,
    "the terminal glyph leads a command's line");
  assert.match(line, /<span class="verb shimmer">Waiting<\/span>/);
  assert.match(line, /<span class="what truncate cmd" title="npm test --prefix desktop -- --test-name-pattern=&quot;waiting line&quot;">/);
  assert.match(line, /<span class="clock">14m 55s<\/span><button type="button" aria-haspopup="dialog">Details<\/button><button type="button">Stop<\/button><\/div>$/);
  assert.equal(renderToStaticMarkup(<WaitingLine work={[work]} now={T0 + 12_400} details={() => {}} stop={() => {}} />).match(/class="clock">([^<]*)</)?.[1], "12s");
  assert.doesNotMatch(line, /\u00b7/);

  // A side thread's line keeps the working ring and its count, and its clock runs from when the first one started.
  const agents = [{ id: "7", title: "Fix the flaky test", model: "Sonnet", running: true, started_at_ms: Date.now() - 12_000 }];
  const threads = renderToStaticMarkup(<WaitingOn agents={agents} details={() => {}} stop={() => {}} />);
  assert.match(threads, /^<div class="waitingOn" role="status"><span class="spin spn-ring"/);
  assert.match(threads, /<span class="verb shimmer">Waiting on 1 subagent<\/span><span class="model">Sonnet<\/span>/);
  assert.match(threads, /<span class="clock">1[23]s<\/span>/);
  assert.doesNotMatch(threads, /\u00b7/);

  // The line stands where the step happening now would, in place of the command's own live row.
  const steps = renderToStaticMarkup(<Steps rows={["Read  a.ts", "Ran  " + COMMAND]} seconds={3} active
    waiting={<WaitingOn command={work} details={() => {}} stop={() => {}} />} />);
  assert.match(steps, /class="waitingOn"/);
  assert.doesNotMatch(steps, /class="step now"/);

  assert.match(rule(".waitingOn .clock"), /font-variant-numeric: tabular-nums;/);
  assert.match(rule(".waitingOn .cmd"), /font: var\(--f12\) var\(--mono\);/);
});

test("Details opens Background work with the whole command and its output, and Stop stops it", () => {
  const work = runningCommand([user, term(1, T0, { target: COMMAND, status: "running", id: "c1", detail: "ok 1 - the waiting line" })])!;
  const asked: string[] = [];
  const line = WaitingLine({ work: [work], now: T0 + 65_000, details: () => asked.push("details"), stop: () => asked.push("stop") });
  find(line, named("Details")).props.onClick();
  find(line, named("Stop")).props.onClick();
  assert.deepEqual(asked, ["details", "stop"]);

  const stopped: string[] = [];
  let closed = 0;
  const close = () => closed++;
  const dialog = BackgroundWork({ work: [work], now: T0 + 65_000, close, stop: (w) => stopped.push(w.id), open: () => assert.fail("a command has no thread to open") });
  const html = renderToStaticMarkup(dialog);
  assert.match(html, /<div class="dialog backgroundWork enter" role="dialog" aria-modal="true" aria-label="Background work" tabindex="-1">/);
  assert.match(html, /<h2>Background work<\/h2><button type="button" class="close" title="Close" aria-label="Close"/);
  assert.match(html, /<span class="bgState">Running<\/span><span class="clock">1m 5s<\/span>/);
  assert.match(html, /<pre class="bgDetail">npm test --prefix desktop -- --test-name-pattern=&quot;waiting line&quot;\n\nok 1 - the waiting line<\/pre>/,
    "the whole command, then what it printed");
  assert.doesNotMatch(html, />Open</, "only a side thread can be opened");
  assert.doesNotMatch(html, /\u00b7/);

  find(dialog, named("Stop")).props.onClick();
  assert.deepEqual(stopped, ["command:c1"]);
  // Escape, the backdrop and the close button each shut it; a press inside the panel does not.
  const panel = find(dialog, (p) => p.role === "dialog");
  // Escape is heard on the window before anything under the dialog, wherever focus is, and goes no further.
  const key = escapeCloses(close);
  const heard: string[] = [];
  const press = (k: string) => ({ key: k, preventDefault: () => heard.push(k + " default"), stopImmediatePropagation: () => heard.push(k + " stopped") });
  key(press("Escape") as any);
  key(press("Enter") as any);
  assert.deepEqual(heard, ["Escape default", "Escape stopped"]);
  const lazy = readFileSync(new URL("../src/background_work.tsx", import.meta.url), "utf8");
  assert.match(lazy, /window\.addEventListener\("keydown", key, true\)/, "in the capture phase");
  const mask = dialog;
  mask.props.onMouseDown({ target: mask, currentTarget: mask });
  mask.props.onMouseDown({ target: panel, currentTarget: mask });
  find(dialog, (p) => p["aria-label"] === "Close").props.onClick();
  assert.equal(closed, 3);

  // Nothing to stop it with: no Stop at all, on the line or in Details.
  assert.doesNotMatch(renderToStaticMarkup(BackgroundWork({ work: [work], now: T0, close })), />Stop</);
  assert.doesNotMatch(renderToStaticMarkup(<WaitingLine work={[work]} now={T0} details={() => {}} />), />Stop</);
  // Details is its own chunk, loaded the first time it opens.
  const message = readFileSync(new URL("../src/message.tsx", import.meta.url), "utf8");
  assert.match(message, /const Details = lazy\(\(\) => import\("\.\/background_work"\)\);/);
  assert.doesNotMatch(message, /^import [^;]*"\.\/background_work"/m);

  assert.match(rule(".backgroundWork .bgDetail"), /background: var\(--s1\);/);
  assert.match(rule(".backgroundWork .bgDetail"), /overflow: auto;/);
});

test("a side thread in Background work says Waiting, shows its task, and can be opened or stopped on its own", () => {
  const work: Background[] = [
    { id: "7", kind: "thread", title: "Fix the flaky test", detail: "Fix the flaky test", model: "Sonnet", since: T0 },
    { id: "8", kind: "thread", title: "Draft the notes", detail: "Draft the notes", machine: "Studio", since: T0 + 30_000 },
  ];
  const opened: string[] = [];
  const stopped: string[] = [];
  const dialog = BackgroundWork({ work, now: T0 + 60_000, close() {}, stop: (w) => stopped.push(w.id), open: (w) => opened.push(w.id) });
  const html = renderToStaticMarkup(dialog);
  assert.equal(html.match(/<section class="bgItem">/g)?.length, 2);
  assert.match(html, /<span class="bgTitle truncate" title="Fix the flaky test">Fix the flaky test<\/span><span class="bgState">Waiting<\/span><span class="clock">1m 0s<\/span>/);
  assert.match(html, /<pre class="bgDetail">Fix the flaky test\n\nModel  Sonnet<\/pre>/);
  assert.equal(html.match(/class="machineBadge"/g)?.length, 1);
  assert.match(html, />Studio</);
  assert.match(html, /<span class="clock">30s<\/span>/);
  const first = find(dialog, (p) => p.className === "bgItem");
  find(first, named("Open")).props.onClick();
  find(first, named("Stop")).props.onClick();
  assert.deepEqual(opened, ["7"]);
  assert.deepEqual(stopped, ["7"]);
});
