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

test("each severity is its word, in the order a review lists them", () => {
  assert.deepEqual(review.SEVERITY, { P1: "Must fix", P2: "Worth a look", P3: "Note" });
  const html = (severity: ReviewFinding["severity"]) =>
    renderToStaticMarkup(<review.Row f={finding("f1", { severity })} chosen={false} toggle={() => {}} open={() => {}} />);
  assert.match(html("P2"), /class="sev" data-sev="P2">Worth a look</);
  assert.match(html("P3"), /class="sev" data-sev="P3">Note</);
});

// The review opens on a brief, reads, may stop or send a fix, and is done; a stop says so even with a fix out.
test("a review's phase is the brief, reading, a stop, a fix sent, or done", () => {
  const sent = [finding("f1", { status: "fixing" })];
  assert.equal(review.phaseOf("idle", []), "brief");
  assert.equal(review.phaseOf("idle", [], true), "reading", "starting reads before the engine says so");
  assert.equal(review.phaseOf("running", sent), "reading");
  assert.equal(review.phaseOf("failed", sent), "stopped");
  assert.equal(review.phaseOf("cancelled", []), "stopped");
  assert.equal(review.phaseOf("done", sent), "fixing");
  assert.equal(review.phaseOf("done", [finding("f1")]), "done");
});

// The review streams no tool calls to the app, so the map never claims a file it cannot know is being read: the whole
// change ripples while it runs, all of it is read once it is done, and a stop leaves it unread.
test("grain is progress: unread, reading while it runs, read once done", () => {
  assert.equal(review.grainOf("brief", false), "unread");
  assert.equal(review.grainOf("reading", false), "reading");
  assert.equal(review.grainOf("stopped", true), "unread");
  assert.equal(review.grainOf("done", false), "read");
  assert.equal(review.grainOf("fixing", true, true), "reading", "a file a running fix was sent for ripples");
  assert.equal(review.grainOf("fixing", false, true), "read");
  assert.equal(review.grainOf("fixing", true, false), "read", "once the thread's turn ends nothing moves");
});

test("the map is the diff's shape: a tile per file, by folder, as wide as its changed lines", () => {
  const changes = [
    { name: "src/a.ts", add: 30, del: 10 },
    { name: "README.md", add: 2, del: 0 },
    { name: "src/b.ts", add: 0, del: 4 },
    { name: "logo.png", add: null, del: null },
  ];
  assert.deepEqual(review.folders(changes), [
    { dir: "src/", add: 30, del: 14, tiles: [
      { name: "src/a.ts", base: "a.ts", add: 30, del: 10, lines: 40 },
      { name: "src/b.ts", base: "b.ts", add: 0, del: 4, lines: 4 },
    ] },
    { dir: "", add: 2, del: 0, tiles: [
      { name: "README.md", base: "README.md", add: 2, del: 0, lines: 2 },
      { name: "logo.png", base: "logo.png", add: 0, del: 0, lines: 1 },
    ] },
  ]);
  const html = renderToStaticMarkup(
    <review.ReviewMap
      changes={changes}
      findings={[finding("f1", { severity: "P1", file: "app/src/a.ts" }), finding("f2", { file: "app/src/a.ts" }), finding("f3", { file: "lib/x.ts" })]}
      within="app"
      phase="done"
      pick={() => {}}
    />,
  );
  // Width is a share of every changed line on one scale; the added share is the tile's upper tint.
  assert.match(html, /class="reviewMap" style="--total:47;--rows:1"/);
  assert.match(html, /aria-label="src\/a.ts  \+30 \u221210, 2 findings"[^>]*style="--n:40;--a:0.750"/);
  assert.match(html, /aria-label="src\/b.ts  \+0 \u22124"[^>]*style="--n:4;--a:0.000"/);
  assert.match(html, /aria-label="logo.png  \+0 \u22120"[^>]*style="--n:1;--a:0.500"/, "a binary file is an even tile");
  // Each finding left in a file is a mark on its tile, in its severity's colour; one outside the folder has no tile.
  assert.deepEqual(html.match(/class="tileMark" data-sev="P\d"/g), ['class="tileMark" data-sev="P1"', 'class="tileMark" data-sev="P2"']);
  assert.equal((html.match(/data-grain="read"/g) || []).length, 4);
  assert.match(html, /class="dirName mono">src\/<\/span><span class="dirNum mono"><span class="green">\+30<\/span> <span class="red">\u221214</);
  assert.doesNotMatch(html, /\u00b7/);
});

test("a tile is a button that shows its file's findings, and stays still offline", () => {
  const picked: string[] = [];
  const map = (offline = false) =>
    review.ReviewMap({
      changes: [{ name: "src/a.ts", add: 1, del: 1 }],
      findings: [],
      within: "",
      phase: "reading",
      focus: "src/a.ts",
      pick: (name) => picked.push(name),
      offline,
    });
  const tile = [...walk(map())].find((n) => n.props?.className === "mapTile");
  assert.equal(tile.type, "button", "a tile takes keyboard focus");
  assert.equal(tile.props["aria-pressed"], true, "the file being shown is pressed");
  assert.equal(tile.props["data-grain"], "reading");
  tile.props.onClick();
  assert.deepEqual(picked, ["src/a.ts"]);
  assert.equal([...walk(map(true))].find((n) => n.props?.className === "mapTile").props.disabled, true);
});

test("a long change draws its first tiles and counts the rest", () => {
  const changes = Array.from({ length: review.MAP_MAX + 3 }, (_, i) => ({ name: "f" + i + ".ts", add: 1, del: 0 }));
  const html = renderToStaticMarkup(<review.ReviewMap changes={changes} findings={[]} within="" phase="brief" pick={() => {}} />);
  assert.equal((html.match(/class="mapTile"/g) || []).length, review.MAP_MAX);
  assert.match(html, /--rows:3/);
  assert.match(html, />And 3 more files</);
});

test("done is one sentence: what is left by severity", () => {
  assert.equal(review.verdict([]), "Nothing left to fix.");
  assert.equal(
    review.verdict([finding("f1", { severity: "P1" }), finding("f2", { severity: "P1" }), finding("f3"), finding("f4", { severity: "P3" })]),
    "2 must fix, 1 worth a look, 1 note.",
  );
  assert.equal(review.verdict([finding("f1", { severity: "P3" }), finding("f2", { severity: "P3" })]), "2 notes.");
});

test("a finding names its tile while it is under the pointer or in focus", () => {
  const hot: (string | undefined)[] = [];
  const el = review.Row({ f: finding("f1", { file: "app/src/a.ts" }), chosen: false, toggle: () => {}, open: () => {}, within: "app", hot: (n) => hot.push(n) });
  el.props.onMouseEnter();
  el.props.onMouseLeave();
  el.props.onFocus();
  assert.deepEqual(hot, ["src/a.ts", undefined, "src/a.ts"]);
});
