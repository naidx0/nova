import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { renderToStaticMarkup } from "react-dom/server";
import { Message, Steps, parseStep, tally, artifactsByTurn, turnReply, traceGroups } from "../src/message";
import { Menu, Item, ModePicker, currentMode, type Modes } from "../src/menu";
import { ModeGlyph, ProjectMark, patterns } from "../src/icons";

const run = [
  "Read  src/a.rs",
  "Read  src/b.rs",
  "Edited  crates/live.rs  +12 -3",
  "Ran  cargo test",
];

test("a step row reads as a verb, a target and a glyph kind", () => {
  assert.deepEqual(
    { ...parseStep("Edited  crates/live.rs  +12 -3"), text: undefined },
    { kind: "edit", verb: "Edited", now: "Editing", what: "crates/live.rs", more: "+12 -3", text: undefined },
  );
  assert.equal(parseStep("Searched the web for  tauri").kind, "web");
  assert.equal(parseStep("Searched the web for  tauri").now, "Searching the web for");
  assert.equal(parseStep("Ran  cargo test").now, "Running");
  assert.equal(parseStep("I should look at the store first.").kind, "think");
  assert.equal(parseStep("Reading").kind, "think");
});

test("a finished run folds to how long it took and what it did", () => {
  const html = renderToStaticMarkup(<Steps rows={run} seconds={40} />);
  assert.match(html, /Worked for 40s/);
  assert.match(html, /Read 2 files, edited 1 file, ran 1 command/);
  assert.doesNotMatch(html, /shimmer/);
  assert.equal(tally(run.map(parseStep)), "Read 2 files, edited 1 file, ran 1 command");
});

test("a live run shows the step happening now, present tense, with older steps folded", () => {
  const html = renderToStaticMarkup(<Steps rows={run} seconds={5} active />);
  assert.doesNotMatch(html, /Worked for/);
  assert.match(html, /class="[^"]*\bnow\b[^"]*"/);
  assert.match(html, /<span class="verb shimmer">Running<span class="glint" aria-hidden="true"><i data-text="Running"><\/i><i data-text="Running"><\/i><\/span><\/span>/);
  assert.match(html, /cargo test/);
  assert.match(html, /Edited/);
  assert.match(html, /2 steps/);
  assert.equal((html.match(/shimmer/g) || []).length, 1);
});

test("the same step twice is one row with a count", () => {
  const html = renderToStaticMarkup(
    <Steps rows={["Read  src/a.rs", "Read  src/a.rs", "Ran  ls"]} seconds={1} active />,
  );
  assert.match(html, /2 times/);
});

test("a live thought says Thinking, and no rows still shows the live line", () => {
  assert.match(
    renderToStaticMarkup(<Steps rows={["Weighing the two stores."]} seconds={1} active />),
    /<span class="verb shimmer">Thinking<span class="glint" aria-hidden="true"><i data-text="Thinking"><\/i><i data-text="Thinking"><\/i><\/span><\/span>/,
  );
  assert.match(renderToStaticMarkup(<Steps rows={[]} seconds={0} active />), /Thinking/);
  assert.equal(renderToStaticMarkup(<Steps rows={[]} seconds={0} />), "");
});

test("Pilots and channels never show a thinking stream", () => {
  for (const active of [true, false])
    assert.equal(renderToStaticMarkup(<Steps rows={run} seconds={3} active={active} hideThinking />), "");
});

test("a workspace reply names who wrote it", () => {
  const html = renderToStaticMarkup(
    <Message user={false} text="On it." author="Scout" face={<i className="face" />} />,
  );
  assert.match(html, /Scout/);
  assert.match(html, /class="face"/);
  assert.doesNotMatch(renderToStaticMarkup(<Message user={false} text="On it." />), /class="author"/);
});

test("a menu that keeps open on pick says so to the theme", () => {
  const keep = renderToStaticMarkup(
    <Menu label="Model" close={() => {}} keepOpenOnPick>
      <Item label="Opus" />
    </Menu>,
  );
  assert.match(keep, /data-keep-open/);
  assert.doesNotMatch(
    renderToStaticMarkup(<Menu label="Model" close={() => {}}><Item label="Opus" /></Menu>),
    /data-keep-open/,
  );
});

test("a later prompt cannot take an earlier turn's artifacts", () => {
  const artifact = { id: 4, turn_id: 11, title: "Report", path: "report.html", kind: "html" };
  const revision = { ...artifact, id: 5, turn_id: 16 };
  const grouped = artifactsByTurn([artifact, revision, { ...artifact, id: 6, turn_id: null }]);
  assert.deepEqual(grouped.get(11), [artifact]);
  assert.deepEqual(grouped.get(16), [revision]);
  assert.equal(grouped.has(19), false);
  assert.equal(grouped.size, 2);
});

test("only the active step uses the brand motion mark for its activity", () => {
  for (const [row, mark] of [["Thinking it through", "wave"], ["Searched  src", "dots"], ["Read  src", "ring"]]) {
    const html = renderToStaticMarkup(<Steps rows={["Searched  docs", row]} seconds={1} active />);
    assert.match(html, new RegExp('class="[^"]*' + mark + '[^"]*"'));
    assert.equal((html.match(/shimmer/g) || []).length, 1);
  }
});

test("a snapshot catching up with streaming keeps the same reply boundaries", () => {
  const text = (body: string) => ({ role: "agent", kind: "text", body });
  const rows = [text("Opening"), { kind: "step" }, text("Part")];
  assert.deepEqual(turnReply(rows, "OpeningPartial"), ["Opening", "Partial"]);
  assert.deepEqual(turnReply(rows, "OpeningPart"), turnReply(rows, ""));
});

test("traces fold text deltas and leave the transport envelopes out", () => {
  const groups = traceGroups([
    { id: 7, role: "user", kind: "text", body: "Check it" },
    { id: 8, role: "agent", kind: "step", body: '{"type":"step","label":"Read","target":"main.ts"}' },
    { id: 9, role: "agent", kind: "text", body: '{"type":"text","delta":"All "}' },
    { id: 10, role: "agent", kind: "text", body: '{"type":"text","delta":"clear."}' },
    { id: 11, role: "agent", kind: "done", body: '{"type":"done"}' },
  ]);
  assert.equal(groups[0].title, "Check it");
  assert.deepEqual(groups[0].spans.map((s) => s.text), ["main.ts", "All clear."]);
});

test("one trace span per tool invocation, including interleaved calls", () => {
  const rows = ["first", "second", "first", "second"].map((id, i) => ({
    id: i + 1, role: "agent", kind: "step",
    body: JSON.stringify({ type: "step", id, label: "Published artifact", target: id,
      status: i < 2 ? "started" : "done", detail: i < 2 ? "" : "ready" }),
  }));
  const spans = traceGroups(rows)[0].spans;
  assert.deepEqual(spans.map((s) => [s.label, s.text]), [
    ["Published artifact", "first  ready"], ["Published artifact", "second  ready"],
  ]);
});

const claude: Modes = {
  provider: "claude",
  selected: "bypassPermissions",
  default: "bypassPermissions",
  modes: [
    { id: "default", label: "Ask", detail: "Asks before it edits or runs anything", kind: "ask" },
    { id: "plan", label: "Plan", detail: "Reads and plans, changes nothing", kind: "plan" },
    { id: "bypassPermissions", label: "Bypass", detail: "Never asks", kind: "full" },
  ],
};

test("a permission mode is kept per provider and a new thread starts in it", () => {
  assert.equal(currentMode(claude, {})?.id, "bypassPermissions", "nothing kept: the provider's default");
  assert.equal(currentMode(claude, { claude: "plan" })?.id, "plan");
  assert.equal(currentMode(claude, { codex: "read-only" })?.id, "bypassPermissions", "another provider's pick stays its own");
  assert.equal(currentMode(claude, { claude: "gone" })?.id, "bypassPermissions", "a mode the CLI dropped falls back");
  assert.equal(currentMode({ ...claude, selected: "default" }, { claude: "plan" }, "7")?.id, "default", "a thread keeps its own");
  assert.equal(currentMode(null, { claude: "plan" }), undefined, "a CLI without modes shows none");
});

test("the composer's corner shows the mode in force as one glyph, and opens the provider's own modes", () => {
  const none = () => {};
  const closed = renderToStaticMarkup(
    <ModePicker access={claude} current={claude.modes[1]} open={false} show={none} pick={none} />,
  );
  assert.match(closed, /<button[^>]*class="modePick"[^>]*data-kind="plan"[^>]*aria-label="Permissions: Plan"/);
  assert.match(closed, /class="modeGlyph" data-kind="plan"/);
  assert.doesNotMatch(closed, /role="radio"/);
  const open = renderToStaticMarkup(
    <ModePicker access={claude} current={claude.modes[1]} open show={none} pick={none} />,
  );
  assert.match(open, /role="radiogroup" aria-label="Permissions"/);
  assert.deepEqual([...open.matchAll(/role="radio" aria-checked="(\w+)"/g)].map((m) => m[1]), ["false", "true", "false"]);
  assert.deepEqual([...open.matchAll(/<span class="truncate">([^<]+)<\/span>/g)].map((m) => m[1]), ["Ask", "Plan", "Bypass"]);
  assert.match(open, /Shift\+Tab/);
});

test("each permission kind draws its own glyph, and an agent's own mode a neutral one", () => {
  const kinds = ["ask", "edits", "plan", "auto", "read_only", "full", "other"];
  const drawn = kinds.map((kind) => renderToStaticMarkup(<ModeGlyph kind={kind} />).replace(/ data-kind="\w+"/, ""));
  assert.equal(new Set(drawn).size, kinds.length);
  assert.equal(
    renderToStaticMarkup(<ModeGlyph kind="architect" />),
    renderToStaticMarkup(<ModeGlyph kind="other" />),
  );
});

test("project marks are thin vector strokes, one distinct mark per pattern", () => {
  assert.ok(patterns.length >= 8);
  const drawn = patterns.map((pattern) => renderToStaticMarkup(<ProjectMark pattern={pattern} tone="--u2" />));
  for (const svg of drawn) {
    assert.match(svg, /viewBox="0 0 16 16" fill="none" stroke="currentColor"/);
    assert.doesNotMatch(svg, /<rect|crispEdges/);
  }
  assert.equal(new Set(drawn.map((svg) => svg.replace(/ data-kind="\w+"/, ""))).size, patterns.length);
  // A mark saved under a pattern that no longer exists still draws one.
  assert.match(renderToStaticMarkup(<ProjectMark pattern="dither" tone="--u2" />), /data-kind="ring"/);
});
