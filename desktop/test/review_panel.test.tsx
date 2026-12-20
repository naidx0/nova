import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { register } from "node:module";
import { renderToStaticMarkup } from "react-dom/server";
import type { Panel, ReviewFinding } from "../src/api";

// The panel imports a stylesheet, which only the bundler reads: here it is an empty module.
register(
  "data:text/javascript," +
    encodeURIComponent(
      'export async function load(url, context, next) { if (/\\.(css|svg|png)(\\?.*)?$/.test(url)) return { format: "module", source: "export default \'\'", shortCircuit: true }; return next(url, context); }',
    ),
);
const g = globalThis as any;
g.window = g;
g.matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
g.nova = { call: async () => null, listen: () => () => {} };

const review = await import("../src/review_panel");

const finding = (id: string, over: Partial<ReviewFinding> = {}): ReviewFinding => ({
  id,
  severity: "P2",
  title: "Title " + id,
  why: "Why " + id,
  file: "src/cart.js",
  start: 4,
  end: 4,
  status: "open",
  round: 1,
  ...over,
});

// The React elements a row draws, depth first.
function* walk(node: any): Generator<any> {
  if (!node || typeof node !== "object") return;
  if (Array.isArray(node)) {
    for (const n of node) yield* walk(n);
    return;
  }
  yield node;
  yield* walk(node.props?.children);
}

test("what is left comes P1 first, and what is fixed or dismissed after it", () => {
  const { left, settled } = review.arrange([
    finding("f1", { severity: "P3" }),
    finding("f2", { severity: "P1", status: "fixed" }),
    finding("f3", { severity: "P2", status: "fixing" }),
    finding("f4", { severity: "P1" }),
    finding("f5", { severity: "P1", status: "dismissed" }),
  ]);
  assert.deepEqual(left.map((f) => f.id), ["f4", "f3", "f1"]);
  assert.deepEqual(settled.map((f) => f.id), ["f2", "f5"]);
});

test("a row says its severity, title, why, place and fix, and where it stands", () => {
  const row = (f: ReviewFinding, chosen = false) =>
    renderToStaticMarkup(<review.Row f={f} chosen={chosen} toggle={() => {}} open={() => {}} />);
  const open = row(finding("f1", { severity: "P1", start: 2, end: 3, fix: "Apply it once." }), true);
  // Changed expectation: severity reads as a word in its colour (Must fix, Worth a look, Note), never a P1 chip, as the
  // Review tool's approved design asks; the review's own P1 to P3 stay its data.
  assert.match(open, /data-sev="P1"[^>]*>Must fix</);
  assert.match(open, /<b>Title f1<\/b>/);
  assert.match(open, /<p>Why f1<\/p>/);
  assert.match(open, />src\/cart.js:2-3</);
  // The suggested fix leads with a quiet label, so it never reads as a second why.
  assert.match(open, /class="findingFix"><b>Fix<\/b> Apply it once.</);
  assert.match(open, /type="checkbox"[^>]*checked=""/);
  assert.doesNotMatch(open, /findingStatus/, "an open finding needs no word");
  assert.match(row(finding("f2", { status: "fixing" })), /class="findingStatus">Fix sent</);
  const fixed = row(finding("f3", { status: "fixed" }));
  assert.match(fixed, /class="findingStatus">Fixed</);
  assert.match(fixed, /type="checkbox"[^>]*disabled=""/, "a fixed finding cannot be chosen");
  assert.match(row(finding("f4", { status: "dismissed" })), /class="findingStatus">Dismissed</);
  assert.equal(review.place(finding("f5")), "src/cart.js:4", "one line reads as one number");
  for (const html of [open, fixed]) assert.doesNotMatch(html, /\u00b7/);
});

test("a finding's place opens its file at its first line in Files", () => {
  const opened: Panel[] = [];
  const chose: string[] = [];
  const el = review.Row({
    f: finding("f1", { file: "src/a.ts", start: 12, end: 18 }),
    chosen: false,
    toggle: (id) => chose.push(id),
    open: (p) => opened.push(p),
  });
  const nodes = [...walk(el)];
  nodes.find((n) => n.props?.className === "findingPlace").props.onClick();
  assert.deepEqual(opened, [{ tool: "Files", name: "src/a.ts", line: 12 }]);
  nodes.find((n) => n.type === "input").props.onChange();
  assert.deepEqual(chose, ["f1"]);
});

// Finding paths are from the repository root; Files opens names from the thread's own folder. A thread working in
// packages/app opens packages/app/src/a.ts as src/a.ts, and a file outside its folder is not offered at all.
test("in a nested project a finding opens from the thread's own folder", () => {
  const opened: Panel[] = [];
  const row = (file: string) =>
    review.Row({
      f: finding("f1", { file, start: 3, end: 3 }),
      chosen: false,
      toggle: () => {},
      open: (p) => opened.push(p),
      within: "packages/app",
    });
  const place = (el: any) => [...walk(el)].find((n) => n.props?.className === "findingPlace");
  place(row("packages/app/src/a.ts")).props.onClick();
  assert.deepEqual(opened, [{ tool: "Files", name: "src/a.ts", line: 3 }]);
  const outside = place(row("packages/lib/b.ts"));
  assert.equal(outside.type, "span", "a file outside the folder is shown, not opened");
  assert.equal(outside.props.children, "packages/lib/b.ts:3");
  assert.equal(review.inFolder("", "src/a.ts"), "src/a.ts", "a top-level project opens paths as they are");
});
