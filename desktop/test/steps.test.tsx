import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { renderToStaticMarkup } from "react-dom/server";
import { readFileSync } from "node:fs";
import { Message, Steps, Log, WaitingOn, Working, liveGlyph, parseStep, tally, artifactsByTurn, turnReply, traceGroups, stepRows, waitingOn, workLog, liveVerb } from "../src/message";
import { Menu, Item, ModePicker, currentMode, modeForSend, type Modes } from "../src/menu";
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

test("long commands leave room for the exit status and timer", () => {
  const css = readFileSync(new URL("../src/theme.css", import.meta.url), "utf8");
  const aside = css.match(/\.steps \.aside \{([^}]*)\}/)?.[1] ?? "";
  assert.match(aside, /flex:\s*none;/);
  const target = css.match(/\.steps \.what \{([^}]*)\}/)?.[1] ?? "";
  assert.match(target, /white-space:\s*nowrap;/);
  assert.match(target, /text-overflow:\s*ellipsis;/);
});

// Failed commands now open below the row. The preview and timer still stay on one line.
test("indented command text stays on one line, never beside the timer", () => {
  const command = "python3 -c 'if ready:\n    print(" + "value".repeat(160) + ")'";
  const row = { id: 2, role: "assistant", kind: "step", body: JSON.stringify({
    type: "step", kind: "term", label: "Ran", target: command, detail: "exit 1", status: "failed",
  }) };
  for (const rows of [stepRows([row]), workLog([row], "", { active: true }).log]) {
    const html = renderToStaticMarkup(<Steps rows={rows} seconds={9} active />);
    const preview = html.match(/<span class="what truncate" title="[^"]*">([^<]*)<\/span>/)?.[1];
    assert.match(html, /<button[^>]*data-failed="true"[^>]*aria-expanded="false"/);
    assert.equal(preview, command.split("\n")[0].replaceAll("'", "&#x27;") + "…");
    const aside = html.slice(html.indexOf('class="aside"'));
    assert.doesNotMatch(aside, /print|value/);
    assert.match(aside, /exit 1/);
    assert.match(aside, /9s/);
  }
});

test("a finished run folds to how long it took and what it did", () => {
  const html = renderToStaticMarkup(<Steps rows={run} seconds={40} />);
  assert.match(html, /Worked for 40s/);
  assert.match(html, /Read 2 files, edited 1 file, ran 1 command/);
  assert.doesNotMatch(html, /shimmer/);
  assert.equal(tally(run.map(parseStep)), "Read 2 files, edited 1 file, ran 1 command");
});

// Changed contract: a live run folded its older steps under a count and showed only the last two, so a person watching
// lost what the agent had just done. While the turn runs every step it took stays in view, in order, with reads in a
// row grouped as one line, and the step happening now under them; only a finished run folds.
test("a live run shows every step it took, in order, and the step happening now, present tense", () => {
  const html = renderToStaticMarkup(<Steps rows={run} seconds={5} active />);
  assert.doesNotMatch(html, /Worked for/);
  assert.doesNotMatch(html, /\d steps?</, "no count folds the older steps away");
  assert.match(html, /class="[^"]*\bnow\b[^"]*"/);
  assert.match(html, /<span class="verb shimmer">Running<\/span>/);
  const at = ["Read 2 files", "crates/live.rs", "cargo test"].map((words) => html.indexOf(words));
  assert.ok(at.every((n) => n >= 0), "every step is in view: " + at);
  assert.deepEqual([...at].sort((a, b) => a - b), at, "in the order it was taken");
  assert.equal((html.match(/shimmer/g) || []).length, 1);
});

test("while the reply streams, a live run keeps its steps open and draws no line for a step happening now", () => {
  const html = renderToStaticMarkup(<Steps rows={run} seconds={5} active writing />);
  assert.doesNotMatch(html, /Worked for/, "the run does not fold while the turn is still going");
  assert.match(html, /cargo test/);
  assert.match(html, /crates\/live\.rs/);
  assert.doesNotMatch(html, /shimmer|class="step now"/, "the line under the reply carries the clock");
  assert.equal(renderToStaticMarkup(<Steps rows={[]} seconds={0} active writing />), "", "a reply with no steps draws no run");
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
    /<span class="verb shimmer">Thinking<\/span>/,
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

test("partial snapshots and repeated steps never join or duplicate adjacent live answers", () => {
  const text = (body: string) => ({ role: "agent", kind: "text", body });
  const rows = [text("one"), { kind: "step" }, text("two"), { kind: "widget" }, text("three")];
  for (let i = 0; i <= rows.length; i++) {
    assert.deepEqual(turnReply(rows.slice(0, i), "onetwothree", [3, 6]), ["one", "two", "three"]);
  }
  assert.deepEqual(turnReply([text("o")], "onetwo", [3, 6]), ["one", "two"]);
  assert.deepEqual(turnReply([], "one", [3]), ["one"]);
  assert.deepEqual(turnReply([text("one")], "onetwo"), ["onetwo"]);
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

test("discovering the current ACP mode is not a pick, but choosing that same mode is", () => {
  const acp: Modes = {
    provider: "gemini", selected: "code", default: "code",
    modes: ["code", "ask"].map(id => ({ id, label: id, detail: "", kind: "other" })),
  };
  for (const access of [undefined, acp]) {
    const send = (kept: Record<string, string>) =>
      modeForSend(currentMode(access, kept, undefined, "gemini"), kept.gemini);
    assert.equal(send({}), undefined);
    assert.equal(send({ gemini: "code" }), "code");
    assert.equal(send({ gemini: "ask" }), "ask");
  }
  assert.equal(modeForSend(currentMode(acp, { gemini: "gone" }), "gone"), undefined);
});

// Grok's Auto model is `auto`, a name the engine once resolved to another agent: a prompt to Grok then went out in
// Claude's `bypassPermissions` and was refused. The composer asks for its provider's modes and uses only those.
test("the composer reads and keeps modes for its own provider, never another's", () => {
  assert.equal(currentMode(claude, { claude: "plan" }, undefined, "grok"), undefined, "Claude's modes are not Grok's");
  assert.equal(currentMode(claude, { claude: "plan" }, undefined, "claude")?.id, "plan");
  assert.equal(currentMode(claude, { claude: "plan" })?.id, "plan", "no provider named: as before");
  for (const file of ["main.tsx", "pages.tsx"]) {
    const text = readFileSync(new URL("../src/" + file, import.meta.url), "utf8");
    const uses = [
      ...text.matchAll(/"access" : "",\s*\{[^}]*\}/g),
      ...text.matchAll(/call\("mode", \{[^}]*\}/g),
      ...text.matchAll(/currentMode\([^)]*\)/g),
    ].map((m) => m[0]);
    // Provider settings also read the modes and resolve the default without changing a thread.
    assert.equal(uses.length, file === "pages.tsx" ? 5 : 3, `${file}: all mode reads, writes and selections`);
    for (const use of uses) assert.match(use, /\bprovider\b/, `${file}: ${use}`);
  }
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

// Workstream 10: the work log, the live turn and its subagents.
const css = readFileSync(new URL("../src/theme.css", import.meta.url), "utf8").replace(/\r\n/g, "\n");
const block = (selector: string) => {
  const at = css.indexOf("\n" + selector + " {\n");
  assert.ok(at >= 0, selector);
  return css.slice(at, css.indexOf("\n}", at));
};
const stepRow = (id: number, event: Record<string, unknown>) =>
  ({ id, role: "assistant", kind: "step", body: JSON.stringify({ type: "step", ...event }) });

test("failed thread messages report attempts without claiming delivery", () => {
  const attempts = (...statuses: string[]) => stepRows(statuses.map((status, i) => stepRow(i, {
    kind: "tool", label: "Messaged a thread", target: "Review the changes", status,
    detail: status === "failed" ? "Thread is still working" : "",
  })));
  const log = (...statuses: string[]) => renderToStaticMarkup(<Log rows={attempts(...statuses)} />);
  assert.match(log("completed"), />Messaged a thread</);
  assert.match(log("failed"), />Message not sent</);
  const failed = log("failed", "failed");
  assert.match(failed, />Message not sent<.*Review the changes.*2 times.*2 failed.*Thread is still working/);
  for (const mixed of [log("completed", "failed"), log("failed", "completed")])
    assert.match(mixed, />Tried to message a thread<.*2 times.*1 failed.*Thread is still working/);
  const live = (status: string) => renderToStaticMarkup(<Steps rows={attempts(status)} seconds={3} active />);
  assert.match(live("running"), />Messaging a thread</);
  assert.match(live("failed"), />Message not sent</);
});

test("a harness wait is a step, and the same wait over and over is one row with a count", () => {
  assert.equal(parseStep("Waited for a thread").kind, "wait");
  assert.equal(parseStep("Waited for a thread").now, "Waiting for a thread");
  assert.equal(parseStep("Waited for a subagent").kind, "wait");
  assert.equal(parseStep("Started a thread  Fix the flaky test").kind, "agent");
  assert.equal(parseStep("Started a thread  Fix the flaky test").what, "Fix the flaky test");
  assert.equal(parseStep("Delegated to reviewer  Check the diff").kind, "agent");
  const html = renderToStaticMarkup(<Log rows={["Waited for a thread", "Waited for a thread", "Waited for a thread"]} />);
  assert.equal(html.match(/Waited for a thread/g)?.length, 1);
  assert.match(html, /<em>3 times<\/em>/);
  assert.doesNotMatch(html, /Thought/);
});

test("a step event is never read as prose, whatever its label says", () => {
  const rows = stepRows([stepRow(1, { kind: "tool", label: "Remembered", target: "style notes" })]);
  const html = renderToStaticMarkup(<Log rows={rows} />);
  assert.match(html, /<span class="verb">Remembered<\/span>/);
  assert.match(html, /style notes/);
  assert.doesNotMatch(html, /Thought/);
  const live = workLog([{ id: 0, role: "user", kind: "text", body: "go" }, stepRow(2, { kind: "term", label: "Took a screenshot" })], "");
  assert.equal(renderToStaticMarkup(<Log rows={live.log} />).includes("Thought"), false);
});

test("the log keeps one rhythm: prose and thoughts carry no stray margins of their own", () => {
  assert.match(block(".steps .stepList"), /\n\s*gap: 2px;/);
  assert.match(block(".steps .said article > *"), /\n\s*margin-block: 0;/);
  assert.match(block(".steps .said"), /\n\s*padding: 4px 8px 4px 23px;/, "prose lines up with the verbs, past the icon column");
  assert.match(block(".steps .thought p"), /\n\s*margin: 0 0 0 18px;\n\s*padding: 2px 0 4px 12px;/, "a closed thought adds no height");
  assert.match(renderToStaticMarkup(<Log rows={["Weighing the two stores."]} />),
    /<div class="fold" data-open="false" inert=""><div><p>Weighing the two stores\.<\/p><\/div><\/div>/, "the paragraph's box is not the fold's row");
  assert.doesNotMatch(css, /\n\.steps \.thought p \{\n\s*margin: 4px 0 10px 18px;/, "no second, looser thought margin");
  assert.match(block(".steps .aside em"), /tabular-nums/);
});

test("the waiting line names the computer only for a remote subagent", () => {
  const agent = { id: "7", title: "Check the build", model: "Sonnet", running: true };
  const line = (machine?: string) => renderToStaticMarkup(
    <WaitingOn agents={[{ ...agent, machine_name: machine }]} details={() => {}} />,
  );
  assert.match(line("Studio"), /class="machineBadge".*?>Studio</);
  assert.doesNotMatch(line(), /machineBadge/);
});

test("a turn waiting on its subagents says so, never Thinking", () => {
  const agents = [
    { id: "7", title: "Fix the flaky test", running: true },
    { id: "8", title: "Draft the notes", model: "Sonnet", running: true },
    { id: "9", title: "Old work", running: false, done: true },
  ];
  const user = { id: 0, role: "user", kind: "text", body: "go" };
  const wait = stepRow(3, { kind: "tool", label: "Waited for a thread", status: "running" });
  assert.deepEqual(waitingOn([user, wait], agents).map((a) => a.id), ["7", "8"]);
  assert.deepEqual(waitingOn([user, stepRow(4, { kind: "tool", label: "Started a thread", target: "Draft" })], agents).map((a) => a.id), ["7", "8"]);
  assert.deepEqual(waitingOn([user, wait, stepRow(5, { kind: "read", label: "Read", target: "a.ts" })], agents), [], "working again");
  assert.deepEqual(waitingOn([user, wait], agents.slice(2)), [], "nothing left running");
  assert.deepEqual(waitingOn([user], agents), []);
  assert.equal(liveVerb([user, wait]), "Waiting");

  const bar = renderToStaticMarkup(<WaitingOn agents={agents.slice(0, 2)} details={() => {}} stop={() => {}} />);
  assert.match(bar, /^<div class="waitingOn" role="status">/);
  assert.match(bar, /Waiting on 2 subagents/);
  assert.match(bar, /Draft the notes/, "the newest running subagent");
  assert.match(bar, /<span class="model">Sonnet<\/span><span class="what truncate" title="Draft the notes">Draft the notes<\/span>/,
    "the model working is named first");
  assert.match(bar, />Details<\/button>/);
  assert.match(bar, />Stop<\/button>/);
  assert.match(renderToStaticMarkup(<WaitingOn agents={agents.slice(0, 1)} details={() => {}} stop={() => {}} />), /Waiting on 1 subagent</);

  const steps = renderToStaticMarkup(
    <Steps rows={["Read  a.ts", "Waited for a thread"]} seconds={3} active
      waiting={<WaitingOn agents={agents.slice(0, 2)} details={() => {}} stop={() => {}} />} />,
  );
  assert.match(steps, /Waiting on 2 subagents/);
  assert.doesNotMatch(steps, /Thinking/);
  assert.match(steps, /Read/);
});

test("a long prompt keeps all its words under a fade instead of a hard cut", () => {
  const body = Array.from({ length: 20 }, (_, i) => "line " + i).join("\n");
  const html = renderToStaticMarkup(<Message text={body} user />);
  assert.match(html, /^<div class="prompt" data-fold="closed">/);
  assert.match(html, /line 19/);
  assert.doesNotMatch(html, /\u2026/);
  assert.match(html, /Show more/);
  assert.match(block('.prompt[data-fold="closed"]'), /\n\s*--fade: 2lh;/, "the last two lines fade");
  assert.match(block(".prompt[data-fold] > .promptText"), /mask-image: linear-gradient\(black calc\(100% - var\(--fade\)\), transparent\)/);
  assert.match(html, /<div class="promptText">line 0\n/, "the button sits outside the fade");
  assert.match(block(".prompt[data-fold]"), /transition:[^;]*--fade var\(--t-fold\) var\(--soft\)/);
  assert.match(css, /@property --fade \{/);
  assert.doesNotMatch(renderToStaticMarkup(<Message text="short" user />), /data-fold/);
});

test("a long command never runs past the column, and agent control lines never show", () => {
  // The fold is a grid: its row and its column both shrink below their content, so a step's ellipsis can work.
  assert.match(block(".steps .fold"), /\n\s*grid-template-columns: minmax\(0, 1fr\);/);
  assert.match(block(".steps .fold > *"), /\n\s*min-width: 0;/);
  assert.match(block(".steps .what"), /\n\s*text-overflow: ellipsis;/);
  const turn = [
    { id: 0, role: "user", kind: "text", body: "go" },
    { id: 1, role: "assistant", kind: "text", body: '::browser-complete{title="Launch notes"}' },
    stepRow(2, { kind: "term", label: "Ran", target: "/bin/bash -lc \"" + "x".repeat(400) + "\"" }),
    { id: 3, role: "assistant", kind: "text", body: 'All set.\n::browser-complete{title="Launch notes"}\n' },
  ];
  const { log, reply } = workLog(turn, "");
  assert.equal(log.length, 1, "a said line that is only a control line is dropped");
  assert.deepEqual(reply.map((r) => r.trim()), ["All set."]);
  assert.doesNotMatch(renderToStaticMarkup(<Log rows={[{ text: 'Checked it.\n::browser-complete{title="x"}', said: true }]} />), /browser-complete/);
});

test("each live state has its own glyph: thinking waves, searching scans, working orbits, waiting pings", () => {
  const kind = (node: React.ReactNode) => renderToStaticMarkup(<>{node}</>).match(/class="spin ([\w-]+)"/)?.[1];
  const glyphs = ["Thinking", "Searching", "Running", "Writing", "Waiting"].map((verb) => kind(liveGlyph(verb)));
  assert.deepEqual(glyphs, ["wave", "dots", "spn-ring", "spn-ring", "ping"]);
  assert.match(renderToStaticMarkup(<Working verb="Waiting" />), /class="spin ping"/);
  assert.match(renderToStaticMarkup(<Working verb="Thinking" />), /class="spin wave"/);
  // Changed expectation: the line waiting on subagents pinged in place with still words, and read as stuck. Its
  // subagents are working, so it wears the working ring and its words shimmer.
  const bar = renderToStaticMarkup(<WaitingOn agents={[{ id: "1", title: "Docs", running: true }]} details={() => {}} stop={() => {}} />);
  assert.match(bar, /^<div class="waitingOn" role="status"><span class="spin spn-ring"/, "the ring leads the line");
  assert.match(bar, /<span class="verb shimmer">Waiting on 1 subagent<\/span>/);
  assert.match(renderToStaticMarkup(<Steps rows={["Waited for a thread"]} seconds={1} active />), /class="spin ping"/);
  assert.match(renderToStaticMarkup(<Steps rows={["Ran  ls"]} seconds={1} active />), /class="spin spn-ring"/);
});

test("a stored event is decoded once across steps, live commands and repeated work logs", async (t) => {
  const { workLog, runningCommand, storedText } = await import("../src/message");
  const step = { kind: "step", body: JSON.stringify({ type: "step", kind: "term", id: "c", status: "running", target: "pwd" }) };
  const widget = { kind: "widget", body: JSON.stringify({ type: "widget", kind: "inline", data: { v: 1, title: "A", html: "<p>A</p>" } }) };
  const legacy = { kind: "step", body: "old step" };
  const parse = t.mock.method(JSON, "parse");
  for (const live of ["a", "ab"]) {
    assert.equal(workLog([step, widget, legacy], live).visuals[0].data.title, "A");
    assert.equal(runningCommand([step])?.title, "pwd");
    assert.equal(storedText(legacy), "old step");
  }
  for (const row of [step, widget, legacy])
    assert.equal(parse.mock.calls.filter((call) => call.arguments[0] === row.body).length, 1);
  step.body = JSON.stringify({ type: "text", delta: "edited" });
  assert.equal(storedText(step), "edited");
});

test("a finished turn with previews folds its commentary into the log, and shows each preview and the reply once", () => {
  // A long Codex turn: progress notes between commands, two file previews, then the answer with a table.
  let id = 0;
  const said = (delta: string) => ({ id: ++id, role: "assistant", kind: "text", body: JSON.stringify({ type: "text", delta }) });
  const ran = (target: string) => stepRow(++id, { kind: "term", label: "Ran", target, id: "c" + id });
  const preview = (path: string) => [
    stepRow(++id, { kind: "tool", label: "Previewed", target: path, id: "p" + id }),
    { id: ++id, role: "assistant", kind: "widget", body: JSON.stringify({ type: "widget", kind: "file", data: { path, title: path } }) },
  ];
  const notes = Array.from({ length: 9 }, (_, i) => `I will check part ${i + 1} next.`);
  const answer = "Done.\n\n| Area | State |\n| --- | --- |\n| Build | clean |";
  const turn = [
    { id: ++id, role: "user", kind: "text", body: "Audit the repo" },
    ...notes.flatMap((note, i) => [said(note), ran(`step ${i + 1}`)]),
    ...preview("report.md"),
    ...preview("plan.md"),
    said(answer),
  ];
  const { log, reply, visuals } = workLog(turn, "");
  assert.deepEqual(reply, [answer], "only the answer stands in the transcript");
  assert.deepEqual(visuals.map((v) => [v.at, "path" in v.data && v.data.path]), [[0, "report.md"], [0, "plan.md"]],
    "both previews sit before the answer");
  const closed = renderToStaticMarkup(<Steps rows={log} seconds={1062} />);
  assert.match(closed, /Worked for 17m 42s/);
  for (const note of notes) assert.ok(!closed.includes(note), "folded away: " + note);
  const opened = renderToStaticMarkup(<Log rows={log} />);
  const at = notes.map((note) => opened.indexOf(note));
  assert.ok(at.every((n) => n >= 0), "every note opens out of the fold: " + at);
  assert.deepEqual([...at].sort((a, b) => a - b), at, "in the order it was said");
  assert.ok(!opened.includes("| Build |"), "the answer is not repeated in the log");
  // While it runs, every note so far and every step stay in view, in order.
  const running = workLog(turn.slice(0, -1), "", { active: true });
  assert.deepEqual(running.reply, []);
  const live = renderToStaticMarkup(<Steps rows={running.log} seconds={9} active />);
  const spoken = notes.map((note) => live.indexOf(note));
  assert.ok(spoken.every((n) => n >= 0), "every note so far is in view: " + spoken);
  assert.deepEqual([...spoken].sort((a, b) => a - b), spoken);
  // An answer in parts after the last step keeps every part, around its preview.
  const parts = workLog([...turn.slice(0, -5), said("Part one."), ...preview("a.md"), said("Part two.")], "");
  assert.deepEqual(parts.reply, ["Part one.", "Part two."]);
  assert.deepEqual(parts.visuals.map((v) => v.at), [1]);
  // A visual the agent drew in its own words stays in the open, even with steps after it.
  const fence = "```html-live\n<p>chart</p>\n```";
  const drawn = workLog([turn[0], said("Looking."), ran("ls"), said(fence), ran("pwd"), said("Done.")], "");
  assert.deepEqual(drawn.reply, [fence, "Done."]);
  const trailing = [turn[0], said(fence), ran("pwd"), said("Done."), ran("cleanup")];
  const finished = workLog(trailing, "");
  assert.deepEqual(finished.reply, [fence, "Done."], "an earlier visual cannot hide the last answer behind cleanup");
  assert.ok(!finished.log.some((r) => typeof r !== "string" && r.text === "Done."));
  // During a run the log sits above the visual, so moving later words into it would reverse their order.
  assert.deepEqual(workLog(trailing, "", { active: true }).reply, [fence, "Done."]);
  assert.ok(!drawn.log.some((r) => typeof r !== "string" && r.text === fence));
  assert.ok(drawn.log.some((r) => typeof r !== "string" && r.text === "Looking."));
});

test("cleanup keeps every part of the final reply around a preview", () => {
  const turn = [
    { id: 1, role: "assistant", kind: "text", body: "Looking." },
    stepRow(2, { kind: "term", label: "Ran", target: "ls", id: "a" }),
    { id: 3, role: "assistant", kind: "text", body: "Part one." },
    stepRow(4, { kind: "tool", label: "Previewed", target: "a.md", id: "b" }),
    { id: 5, role: "assistant", kind: "widget", body: JSON.stringify({ type: "widget", kind: "file", data: { path: "a.md" } }) },
    { id: 6, role: "assistant", kind: "text", body: "Part two." },
    stepRow(7, { kind: "term", label: "Ran", target: "cleanup", id: "c" }),
  ];
  const done = workLog(turn, "");
  assert.deepEqual(done.reply, ["Part one.", "Part two."]);
  assert.deepEqual(done.visuals.map((v) => v.at), [1]);
  assert.ok(done.log.some((r) => typeof r !== "string" && r.text === "Looking."));
  const live = workLog(turn.slice(4), "", { active: true });
  assert.deepEqual(live.reply, ["Part two."]);
  assert.deepEqual(live.visuals.map((v) => v.at), [0]);
});

// Changed contract: the transcript guessed an answer from a reply's shape (over 700 characters, a heading, a fence, a
// table or two list items), which hid a short plain summary and showed a bulleted progress plan as the answer. The split
// now comes from the phase the agent declares (Codex's `agentMessage.phase`, Claude's response shape), so a report before
// checks stays an answer when it is declared one. With none declared, T3 Code's rule decides: the last reply stands, and
// one long answer a thin sign-off follows across a single call stands with it.
test("a report before a later check stays an answer when declared one, while prose about the next step folds", () => {
  const text = (body: string, phase?: string) =>
    ({ role: "assistant", kind: "text", body: JSON.stringify(phase ? { type: "text", delta: body, phase } : { type: "text", delta: body }) });
  const ran = (id: number) => stepRow(id, { kind: "term", label: "Ran", target: "check " + id });
  const progress = "I checked the **first** draft. I’ll run the tests next.";
  const lines = (log: ReturnType<typeof workLog>["log"]) => log.map(row => typeof row === "string" ? row : row.text);
  const long = "A complete paragraph. ".repeat(40);
  for (const report of ["## Result\n\nUpdated the plan.", "| Part | Cost |\n|---|---|\n| Ink | 2 |",
    "1. Order pencils.\n2. Order ink.", long, "```js\nreturn total;\n```"]) {
    const declared = [text(progress, "commentary"), ran(2), text(report, "partial_answer"), ran(4), text("Checks passed.", "final_answer")];
    const undeclared = [text(progress), ran(2), text(report), ran(4), text("Checks passed.")];
    for (const active of [true, false]) {
      const { log, reply } = workLog(declared, "", { active });
      assert.deepEqual(reply, [report, "Checks passed."]);
      assert.deepEqual(lines(log), [progress, "Ran  check 2", "Ran  check 4"]);
      const kept = !active && report === long;
      const guessed = workLog(undeclared, "", { active });
      assert.deepEqual(guessed.reply, kept ? [report, "Checks passed."] : ["Checks passed."]);
      assert.deepEqual(lines(guessed.log),
        kept ? [progress, "Ran  check 2", "Ran  check 4"] : [progress, "Ran  check 2", report, "Ran  check 4"]);
    }
  }
});

const phased = (id: number, delta: string, phase?: string) =>
  ({ id, role: "assistant", kind: "text", body: JSON.stringify(phase ? { type: "text", delta, phase } : { type: "text", delta }) });
const checked = (id: number) => stepRow(id, { kind: "term", label: "Ran", target: "check " + id, id: "c" + id });
const asked = { id: 1, role: "user", kind: "text", body: "Fix the parser" };
const logText = (log: ReturnType<typeof workLog>["log"]) => log.map((row) => typeof row === "string" ? row : row.text);

test("a declared phase decides narration from the answer, live and settled, whatever either looks like", () => {
  const plan = "- Read the parser\n- Run the tests";
  const fixed = "The parser is fixed.";
  const turn = [asked, phased(2, plan, "commentary"), checked(3), phased(4, fixed, "partial_answer"), checked(5),
    phased(6, "Checks passed.", "final_answer")];
  for (const active of [true, false]) {
    const { log, reply } = workLog(turn, "", { active });
    assert.deepEqual(reply, [fixed, "Checks passed."], "active: " + active);
    assert.deepEqual(logText(log), [plan, "Ran  check 3", "Ran  check 5"], "active: " + active);
  }
  const report = "## Plan\n\n| Step | State |\n|---|---|\n| Read | next |";
  assert.deepEqual(workLog([asked, phased(2, report, "commentary"), checked(3), phased(4, "Done.", "final_answer")], "").reply,
    ["Done."], "narration with headings and a table folds");
});

test("declared narration folds even when it draws a visual", () => {
  const drawn = "Sketching it first.\n\n```html-live\n<p>draft</p>\n```";
  const turn = [asked, phased(2, drawn, "commentary"), checked(3), phased(4, "Done.", "final_answer")];
  for (const active of [true, false]) {
    const { reply, log } = workLog(turn, "", { active });
    assert.deepEqual(reply, ["Done."], "active: " + active);
    assert.deepEqual(logText(log), [drawn, "Ran  check 3"], "active: " + active);
  }
});

test("live, each streamed reply goes where its phase says from its first word", () => {
  const codex = workLog([asked], "Reading.\n\nFixed.", { active: true, breaks: [8], phases: ["commentary", "final_answer"] });
  assert.deepEqual(codex.reply, ["\n\nFixed."]);
  assert.deepEqual(logText(codex.log), ["Reading."]);
  // Claude's words stream in the open until their response calls a tool; its mark then folds them, under the same run.
  const said = workLog([asked], "Let me look.", { active: true });
  assert.deepEqual([said.reply, said.replyKeys], [["Let me look."], [0]]);
  const marked = workLog([asked], "Let me look.", { active: true, phases: ["commentary"] });
  assert.deepEqual(marked.reply, []);
  assert.deepEqual(logText(marked.log), ["Let me look."]);
  const answer = workLog([asked, phased(2, "Let me look.", "commentary"), checked(3)], "Let me look.Found it.",
    { active: true, breaks: [12], phases: ["commentary"] });
  assert.deepEqual([answer.reply, answer.replyKeys], [["Found it."], [1]]);
});

test("a page that joins mid-turn splits the words it streams by phase, and keeps the answer's key as they are stored", () => {
  // Joined after the first narration and its check were stored: the stream holds only what came since.
  const before = [asked, phased(2, "Looking.", "commentary"), checked(3)];
  const live = "Plan: check.\n\nIt works.";
  const stream = { active: true, breaks: [12], phases: ["commentary", "final_answer"] as ("commentary" | "final_answer")[] };
  for (const [rows, when] of [
    [before, "nothing of the stream stored yet"],
    [[...before, phased(4, "Plan: check.", "commentary")], "its narration stored"],
    [[...before, phased(4, "Plan: check.", "commentary"), phased(5, "\n\nIt works.", "final_answer")], "all of it stored"],
  ] as const) {
    const { reply, replyKeys, log } = workLog([...rows], live, stream);
    assert.deepEqual([reply, replyKeys], [["\n\nIt works."], [2]], when);
    assert.deepEqual(logText(log), ["Looking.", "Ran  check 3", "Plan: check."], when);
  }
  // Control: stored words that end as the stream begins are no part of it, so none of the stream is dropped.
  const tests = workLog([asked, phased(2, "Running the tests", "commentary"), checked(3)], "so the parser is fixed.",
    { active: true, phases: ["final_answer"] });
  assert.deepEqual(tests.reply, ["so the parser is fixed."]);
});

test("reconnecting inside an answer keeps its stored suffix once and preserves repeated words", () => {
  const answer = phased(2, "The parser is fixed.", "final_answer");
  const stream = { active: true, phases: ["final_answer" as const] };
  assert.deepEqual(workLog([asked, answer], "is fixed.", stream).reply, ["The parser is fixed."]);
  assert.deepEqual(workLog([asked, phased(2, "The parser is fixed."), phased(3, "", "final_answer")],
    "is fixed.", stream).reply, ["The parser is fixed."]);
  assert.deepEqual(workLog([asked, phased(2, "Good job", "final_answer")], "object ready", stream).reply,
    ["Good job", "object ready"]);
  assert.deepEqual(workLog([asked, answer], "is fixed. Again.", stream).reply, ["The parser is fixed. Again."]);
  assert.deepEqual(workLog([asked, answer, checked(3)], "is fixed.", stream).reply,
    ["The parser is fixed.", "is fixed."]);
  assert.deepEqual(workLog([asked, answer], "The parser is fixed.The parser is fixed.", stream).reply,
    ["The parser is fixed.The parser is fixed."]);
});

test("a reconnect in narration keeps a single answer as the stored turn catches up", () => {
  const plan = "Looking at the parser.", suffix = "at the parser.", answer = "\n\nIt is fixed.";
  const stream = { active: true, breaks: [suffix.length], phases: ["commentary" as const, "final_answer" as const] };
  const rows = [asked, phased(2, plan), phased(3, "", "commentary"),
    phased(4, "\n\nIt is "), phased(5, "fixed."), phased(6, "", "final_answer")];
  for (const turn of [rows.slice(0, 3), rows.slice(0, 4), rows.slice(0, 5), rows,
    [asked, phased(2, plan, "commentary"), phased(4, answer, "final_answer")]]) {
    const { reply, replyKeys, log } = workLog(turn, suffix + answer, stream);
    assert.deepEqual([reply, replyKeys, logText(log)], [[answer], [1], [plan]]);
  }
  const other = [asked, phased(2, plan, "commentary"), phased(3, "A different answer.", "final_answer")];
  assert.deepEqual(workLog(other, suffix + answer, stream).reply, ["A different answer.", answer]);
});

test("a reconnect at a word boundary retains the rest of a growing reply", () => {
  const rows = [asked, phased(2, "The parser is fixed.", "final_answer")];
  assert.deepEqual(workLog(rows, " fixed. Again.", { active: true, phases: ["final_answer"] }).reply,
    ["The parser is fixed. Again."]);
});

test("a history page starting with the previous reply's marker still shows its own answer", () => {
  assert.deepEqual(workLog([phased(2, "", "commentary"), phased(3, "Done.", "final_answer")], "").reply, ["Done."]);
});

test("adjacent completion marks end only their own reply, including while the store catches up", () => {
  const turn = [asked, phased(2, "Reading."), phased(3, "", "commentary"), phased(4, "It is "), phased(5, "fixed."),
    phased(6, "", "final_answer")];
  for (let i = 1; i <= turn.length; i++) {
    const result = workLog(turn.slice(0, i), "Reading.It is fixed.",
      { active: true, breaks: [8], phases: ["commentary", "final_answer"] });
    assert.deepEqual([result.reply, logText(result.log)], [["It is fixed."], ["Reading."]], String(i));
  }
  assert.deepEqual(workLog(turn, "").reply, ["It is fixed."]);
});

test("a reloaded turn splits as it did live, before and after its pieces fold", () => {
  // Claude: undeclared pieces, then the mark that names them, as the store keeps them until the reply's end.
  const claude = [
    [asked, phased(2, "Let me "), phased(3, "look."), phased(4, "", "commentary"), checked(5),
      phased(6, "The folder "), phased(7, "is empty."), phased(8, "", "final_answer")],
    [asked, phased(2, "Let me look.", "commentary"), checked(5), phased(6, "The folder is empty.", "final_answer")],
  ];
  // Codex: its narration and its answer one after the other, with nothing between them.
  const codex = [
    [asked, phased(2, "Hi ", "commentary"), phased(3, "there.", "commentary"), phased(4, "\n\nWhat next?", "final_answer")],
    [asked, phased(2, "Hi there.", "commentary"), phased(4, "\n\nWhat next?", "final_answer")],
  ];
  for (const [turns, reply, log] of [[claude, ["The folder is empty."], ["Let me look.", "Ran  check 5"]],
    [codex, ["\n\nWhat next?"], ["Hi there."]]] as const) {
    for (const turn of turns) for (const active of [true, false]) {
      const parts = workLog(turn, "", { active });
      assert.deepEqual([parts.reply, logText(parts.log)], [reply, log], JSON.stringify({ turn, active }));
    }
  }
});

test("with no declared phase the last reply stands, and a thin sign-off keeps the one longer answer before it", () => {
  const summary = "The parser now accepts empty input and reports the line of a bad token. ".repeat(6).trim();
  const turn = [asked, phased(2, "Let me look at the parser."), checked(3), phased(4, summary), checked(5), phased(6, "Done.")];
  const settled = workLog(turn, "");
  assert.deepEqual(settled.reply, [summary, "Done."]);
  assert.deepEqual(logText(settled.log), ["Let me look at the parser.", "Ran  check 3", "Ran  check 5"]);
  assert.deepEqual(workLog(turn, "", { active: true }).reply, ["Done."], "while it runs, only the newest words stand");
  // Housekeeping calls do not count as work, so a shorter answer before them stays.
  const brief = "The parser now accepts empty input, reports the line and column of a bad token, keeps the old error text " +
    "for callers that match on it, and every case has a test, including the empty file and a file that ends inside a string.";
  const watched = stepRow(5, { kind: "tool", label: "Called", target: "watch", id: "w5", tool: { server: "t3-code", tool: "watch_pull_request" } });
  assert.deepEqual(workLog([asked, phased(2, brief), watched, phased(6, "Done.")], "").reply, [brief, "Done."]);
  // Bounded: a short answer across real work, two calls between, a sign-off that is no thin line, interim narration and
  // a declared phase all leave only the last reply standing.
  for (const [before, between, last] of [
    [brief, [checked(3)], "Done."],
    [summary, [checked(3), checked(5)], "Done."],
    [summary, [checked(3)], "## Result\n\n- Parser fixed\n- Tests added"],
    ["Let me check the tests next, then I will run the build to make sure the parser change holds up everywhere it is " +
      "used, including the import path, the command line tool, and the two services that call it on every request.", [watched], "Done."],
  ] as const) {
    assert.deepEqual(workLog([asked, phased(2, before), ...between, phased(6, last)], "").reply, [last], before);
  }
  assert.deepEqual(workLog([asked, phased(2, summary, "commentary"), checked(3), phased(6, "Done.", "final_answer")], "").reply, ["Done."]);
});

test("the last command joins its group as soon as it finishes, including repeat runs", () => {
  const run = (id: number, status: string) => stepRow(id, { kind: "term", label: "Ran", target: "test", id: String(id), status });
  const draw = (status: string) => renderToStaticMarkup(
    <Steps rows={stepRows([run(1, "done"), run(2, "done"), run(3, status)])} seconds={6} active />);
  const running = draw("running");
  assert.match(running, />Ran 2 commands</);
  assert.match(running, />Running</);
  const done = draw("done");
  assert.match(done, />Ran 3 commands</);
  assert.doesNotMatch(done, />Running</);
  assert.match(done, />Thinking</);
});

test("a live run can fold its history and keep the current step visible", () => {
  const draw = (open?: boolean) => renderToStaticMarkup(<Steps rows={run} seconds={5} active
    shared={{ first: true, all: run, open, set() {} }} />);
  assert.match(draw(), /aria-expanded="true"/);
  assert.match(draw(false), /aria-expanded="false"/);
  assert.doesNotMatch(draw(false), /crates\/live.rs/);
  assert.match(draw(false), /cargo test/);
});

const acpTool = (label: string, status = "done") => ({
  role: "assistant", kind: "step", body: JSON.stringify({ type: "step", kind: "tool", label, status }),
});

test("ACP File titles batch as reads and keep the original path on compact previews", () => {
  const path = "../../../../tmp/foo.png";
  const files = [acpTool("File ../../dev/tests/chart_test.py"), acpTool("File " + path)];
  const html = renderToStaticMarkup(<Log rows={stepRows(files)} />);
  assert.match(html, /aria-expanded="false"[^]*Read 2 files/);
  assert.match(html, /title="\.\.\/\.\.\/\.\.\/\.\.\/tmp\/foo.png">\/tmp\/foo.png</);
  const single = renderToStaticMarkup(<Log rows={stepRows([files[0], acpTool("File broken.py", "failed")])} />);
  assert.match(single, /title="\.\.\/\.\.\/dev\/tests\/chart_test.py">dev\/tests\/chart_test.py</);
  assert.match(single, /data-failed="true"/);
  assert.doesNotMatch(single, /Read 2 files/);
  assert.equal(parseStep("File a report tomorrow.").kind, "think");
});

test("ACP MCP titles use the ordinary tool verb and target", () => {
  const rows = stepRows([acpTool("MCP Tool memory_query")]);
  assert.match(renderToStaticMarkup(<Log rows={rows} />), /class="verb">Used<[^]*>memory_query</);
  assert.match(renderToStaticMarkup(<Steps rows={rows} seconds={1} active />), />Using</);
});

test("long command and tool rows fit the column and ellipsize their labels", () => {
  const css = readFileSync(new URL("../src/theme.css", import.meta.url), "utf8");
  const rule = (selector: string) => css.split(selector + " {")[1].split("}")[0];
  for (const property of ["min-width: 0;", "max-width: 100%;", "overflow: hidden;"])
    assert.ok(rule(".steps .step").includes(property), property);
  for (const selector of [".steps .verb", ".steps .what"])
    for (const property of ["overflow: hidden;", "white-space: nowrap;", "text-overflow: ellipsis;"])
      assert.ok(rule(selector).includes(property), selector + property);
  const cmd = "cd ~/dev && git log --stat -8 && cat " + "a".repeat(500);
  const html = renderToStaticMarkup(<Log rows={["Ran  " + cmd, ...stepRows([acpTool(cmd)])]} />);
  assert.match(html, /class="what truncate" title="cd /);
  assert.match(html, /class="verb">cd /);
});

test("live Thinking trims the edges and keeps just one paragraph break across updates", () => {
  const rows = ["\n\n\nFirst\nline.\r\n \r\n", "\n\nSecond.\n\n\n\nThird.\n\n"];
  const html = renderToStaticMarkup(<Steps rows={rows} seconds={1} active />);
  assert.match(html, /class="liveThought">First\nline\.\n\nSecond\.\n\nThird\.</);
  const css = readFileSync(new URL("../src/theme.css", import.meta.url), "utf8");
  assert.match(css, /\.steps \.liveThought \{[^}]*margin: 0 0 var\(--space-4\) var\(--space-6\);/);
});
