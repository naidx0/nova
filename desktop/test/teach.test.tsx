import assert from "node:assert/strict";
import { test } from "node:test";
import { renderToStaticMarkup } from "react-dom/server";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { EventEmitter } from "node:events";
import {
  compressSteps,
  isSkillSlug,
  moveStep,
  projectRuleFromSkill,
  redactText,
  removeStep,
  safeTeachUrl,
  setStepAvoid,
  synthesizeSkillMarkdown,
  type TeachStep,
} from "../src/teach_trace";
import TeachPanel, * as panelModule from "../src/teach_panel";
import { TeachToggle } from "../src/teach_toggle";

test("consecutive fills and scrolls collapse without absorbing meaningful actions", () => {
  const steps = [
    { kind: "fill", target: "input", value: "a" },
    { kind: "fill", target: "input", value: "ada" },
    { kind: "scroll" },
    { kind: "scroll" },
    { kind: "press", key: "Enter", target: "input" },
    { kind: "fill", target: "input", value: "bo" },
    { kind: "fill", target: "textarea", value: "note" },
  ] satisfies TeachStep[];
  assert.deepEqual(compressSteps(steps), [steps[1], steps[4], steps[5], steps[6]]);
});

test("secrets are removed from trace data and synthesized text", () => {
  const specimen = "sample-" + "0123456789".repeat(4);
  const steps = [
    { kind: "fill", target: "input", value: "private password specimen", sensitive: true },
    { kind: "fill", target: "textarea", value: "Authorization: Bearer " + specimen },
    { kind: "navigate", url: "https://user:private@example.test/orders?token=" + specimen + "#private" },
    { kind: "click", target: "button", label: "api_key=" + specimen },
  ] as const satisfies readonly TeachStep[];
  const trace = compressSteps(steps);
  assert.deepEqual(trace[0], { kind: "fill", target: "input", value: "[redacted]", sensitive: true });
  assert.equal(safeTeachUrl(steps[2].url), "https://example.test/orders");
  assert.equal(safeTeachUrl("file:///local"), null);
  assert.equal(redactText("Quarterly report"), "Quarterly report");
  for (const output of [JSON.stringify(trace), synthesizeSkillMarkdown({ name: "orders", description: "token=" + specimen, steps })]) {
    assert.doesNotMatch(output, /private|0123456789/);
  }
});

test("frontmatter, ordered actions and verification preserve a correction", () => {
  const steps: TeachStep[] = [
    { kind: "navigate", url: "https://example.test/orders" },
    { kind: "click", target: "button", label: "Open order" },
    { kind: "assert_text", text: "Order accepted" },
    { kind: "counterexample", actual: "Opened inventory", expected: "Open orders" },
  ];
  const text = synthesizeSkillMarkdown({ name: "check-order", description: "Use for orders: open the overview.", steps });
  assert.match(text, /^---\nname: "check-order"\ndescription: "Use for orders: open the overview\."\n---\n/);
  assert.match(text, /1\. Navigate[^\n]*\n2\. Click[^\n]*Open order/);
  assert.match(text, /## Verification\n\n- Confirm.*Order accepted/);
  assert.match(text, /## Do NOT \/ Counterexample\n\n- Actual:.*Opened inventory.*\n- Expected:.*Open orders/);
  assert.match(projectRuleFromSkill(text), /^## Browser flow: check-order\n[\s\S]*Use for orders[\s\S]*### Verification/);
  assert.match(synthesizeSkillMarkdown({ name: "true", description: "A string", steps: [] }), /name: "true"/);
});

test("filled URLs keep their paths and lose private URL components in every export", () => {
  const steps: TeachStep[] = [{ kind: "fill", target: "textarea",
    value: "Open https://example.test/orders?state=sample-state#sample-fragment or http://demo:sample-pass@example.test/help?token=sample-token" }];
  const expected = "Open https://example.test/orders or http://example.test/help";
  assert.deepEqual(compressSteps(steps), [{ ...steps[0], value: expected }]);
  const skill = synthesizeSkillMarkdown({ name: "orders", description: "Open an order.", steps });
  for (const output of [skill, projectRuleFromSkill(skill)]) {
    assert.ok(output.includes(expected));
    assert.doesNotMatch(output, /sample-|\?state=|\?token=/);
  }
});

test("navigation events send only the display URL, keeping the page generation update", () => {
  const { previewDisplayUrl } = createRequire(import.meta.url)("../preview.cjs");
  assert.equal(previewDisplayUrl("https://demo:sample-pass@example.test/order?state=sample-state#sample-fragment"), "https://example.test/order");
  assert.equal(previewDisplayUrl("file:///private"), null);
  const main = readFileSync(new URL("../main.cjs", import.meta.url), "utf8");
  assert.match(main, /source = nextUrl;\s*tell\(true\);\s*const url = previewDisplayUrl\(nextUrl\);/);
  assert.match(main, /topic: "preview\.url", url \}/);
});

test("a thread export uses its worktree and identifies the thread for server-side resolution", () => {
  const { teachRuleDestination } = panelModule;
  assert.deepEqual(teachRuleDestination("7", "/other", { project: "/project", worktree: { path: "/worktree" } }),
    { path: "/worktree", scope: { thread: "7" } });
  assert.deepEqual(teachRuleDestination("7", "/other", { project: "/project" }),
    { path: "/project", scope: { thread: "7" } });
  assert.equal(teachRuleDestination("7", "/other"), undefined);
  assert.deepEqual(teachRuleDestination(undefined, "/project"), { path: "/project", scope: { project: "/project" } });
});

test("skill slugs reject traversal, whitespace, Windows devices and non-ASCII names", () => {
  for (const value of ["../escape", "a/b", "a\\b", "work\n", "a b", "Résumé", "CON", "com1", "---", "a".repeat(65)])
    assert.equal(isSkillSlug(value), false, value);
  assert.equal(isSkillSlug("check-order-2"), true);
  assert.throws(() => synthesizeSkillMarkdown({ name: "../escape", description: "Invalid", steps: [] }));
});

test("the Browser toolbar opens a lazy Teach panel with trace and export controls", () => {
  const source = readFileSync(new URL("../src/workbench.tsx", import.meta.url), "utf8");
  assert.match(source, /import\("\.\/teach_panel"\)/);
  assert.match(source, /teach=\{<TeachToggle/);
  assert.match(renderToStaticMarkup(<TeachToggle open={false} toggle={() => {}} />), /aria-pressed="false"[^>]*>Teach<\/button>/);
  assert.match(renderToStaticMarkup(<TeachToggle open toggle={() => {}} />), /aria-pressed="true"[^>]*>Teach<\/button>/);
  const panel = renderToStaticMarkup(<TeachPanel view="browser" active project="Studio" />);
  for (const label of ["Start recording", "Add assertion", "Counterexample", "Save skill", "Save project rule", "Copy Markdown", "Preview"])
    assert.ok(panel.includes(label), label);
});

test("Teach accepts data only from the opted-in preview top frame and ends capture on cancellation", () => {
  const { teachCapture } = createRequire(import.meta.url)("../teach_capture.cjs");
  const ipc = new EventEmitter();
  const sent: unknown[][] = [];
  const emitted: unknown[] = [];
  const frame = { url: "https://example.test/", send: (...args: unknown[]) => sent.push(args) };
  const contents = Object.assign(new EventEmitter(), { mainFrame: frame, isDestroyed: () => false });
  const top = { sender: contents, senderFrame: frame };
  const id = "0".repeat(36);
  const capture = teachCapture(ipc, (value: unknown) => emitted.push(value));
  const step = { kind: "click", target: "button" };
  capture.attach(contents, "browser");
  ipc.emit("teach.step", top, id, step);
  assert.equal(emitted.length, 0);
  assert.throws(() => capture.control("other", id, "start"), /busy/i);
  capture.control("browser", id, "start");
  ipc.emit("teach.step", { sender: contents, senderFrame: { ...frame } }, id, step);
  ipc.emit("teach.step", top, "wrong-id", step);
  assert.equal(emitted.length, 0);
  ipc.emit("teach.step", top, id, step);
  assert.deepEqual(emitted, [{ topic: "teach.step", id, step }]);
  capture.control("browser", id, "cancel");
  ipc.emit("teach.step", top, id, step);
  assert.equal(emitted.length, 1);
  assert.deepEqual(sent, [["teach.state", id], ["teach.state", null]]);
});

test("relative and protocol-relative URLs in fills drop query strings and fragments", () => {
  assert.equal(redactText("/orders?state=sample-state#sample-fragment"), "/orders");
  assert.equal(redactText("//example.test/orders?state=sample-state#sample-fragment"), "//example.test/orders");
  assert.equal(redactText("visit /orders?page=2#details now"), "visit /orders now");
  const main = readFileSync(new URL("../main.cjs", import.meta.url), "utf8");
  assert.match(main, /failedTarget = url;/);
  assert.match(main, /url === previewDisplayUrl\(failedTarget\)\s*\?\s*failedTarget\s*:\s*url/);
});

test("moveStep reorders steps without mutating input and stays safe at boundaries", () => {
  const original: TeachStep[] = [
    { kind: "navigate", url: "https://example.test/orders" },
    { kind: "click", target: "button#filter", label: "Filter" },
    { kind: "click", target: "button#open", label: "Open" },
  ];
  const snapshot = structuredClone(original);
  assert.deepEqual(moveStep(original, 1, -1), [original[1], original[0], original[2]]);
  assert.deepEqual(moveStep(original, 1, 1), [original[0], original[2], original[1]]);
  assert.deepEqual(moveStep(original, 0, -1), original);
  assert.deepEqual(moveStep(original, 2, 1), original);
  assert.deepEqual(moveStep(original, -1, 1), original);
  assert.deepEqual(moveStep(original, 5, -1), original);
  assert.deepEqual(original, snapshot);
});

test("removeStep deletes a step and trace edits support one-click undo", () => {
  const { teachTraceReducer } = panelModule;
  const steps: TeachStep[] = [
    { kind: "navigate", url: "https://example.test/orders" },
    { kind: "click", target: "button#wrong", label: "Wrong click" },
    { kind: "click", target: "button#right", label: "Open order" },
  ];
  assert.deepEqual(removeStep(steps, 1), [steps[0], steps[2]]);
  assert.deepEqual(removeStep(steps, -1), steps);
  assert.deepEqual(removeStep(steps, 9), steps);

  let state: panelModule.TeachTraceState = { steps };
  state = teachTraceReducer(state, { type: "remove", index: 1 });
  assert.equal(state.steps.length, 2);
  assert.ok(state.undo, "deleting a step records an undo snapshot");
  state = teachTraceReducer(state, { type: "undo" });
  assert.deepEqual(state.steps, steps);
  assert.equal(state.undo, undefined);

  state = teachTraceReducer(state, { type: "move", index: 2, delta: -1 });
  assert.deepEqual(state.steps, [steps[0], steps[2], steps[1]]);
  assert.ok(state.undo, "moving a step records an undo snapshot");
  // Out-of-bounds move must be a no-op and preserve the pending undo snapshot.
  const same = teachTraceReducer(state, { type: "move", index: 0, delta: -1 });
  assert.deepEqual(same.steps, state.steps);
  assert.deepEqual(same.undo, state.undo);
  state = teachTraceReducer(state, { type: "undo" });
  assert.deepEqual(state.steps, steps);

  state = teachTraceReducer(state, { type: "clear" });
  assert.deepEqual(state.steps, []);
  assert.ok(state.undo);
  state = teachTraceReducer(state, { type: "undo" });
  assert.deepEqual(state.steps, steps);
});

test("inline step counterexamples synthesize cleanly and redact secrets and URL queries", () => {
  const specimen = "sample-" + "0123456789".repeat(4);
  const rawSteps: TeachStep[] = [
    { kind: "navigate", url: "https://example.test/orders?token=" + specimen + "#frag" },
    { kind: "click", target: "button#archive", label: "Archive" },
    { kind: "fill", target: "input#secret", value: "private password specimen", sensitive: true },
    { kind: "click", target: "button#details", label: "Open details" },
    { kind: "assert_text", text: "Order accepted" },
    { kind: "counterexample", actual: "Opened inventory", expected: "Open orders" },
  ];
  let edited = setStepAvoid(rawSteps, 1, {
    instead: "Open https://example.test/orders/42?token=" + specimen + "#private instead",
  });
  edited = setStepAvoid(edited, 2, {
    instead: "Authorization: Bearer " + specimen,
  });

  const skill = synthesizeSkillMarkdown({
    name: "check-order",
    description: "Use when checking an order.",
    steps: edited,
  });
  const rule = projectRuleFromSkill(skill);

  // Avoided steps move out of ordered Steps into Do NOT / Counterexample.
  const stepsSection = skill.slice(skill.indexOf("## Steps"), skill.indexOf("## Verification"));
  assert.doesNotMatch(stepsSection, /Archive|input#secret/);
  assert.match(stepsSection, /1\. Navigate[^\n]*https:\/\/example\.test\/orders/);
  assert.match(stepsSection, /2\. Click[^\n]*Open details/);

  assert.match(skill, /## Do NOT \/ Counterexample[\s\S]*Actual:.*Opened inventory[\s\S]*Expected:.*Open orders/);
  assert.match(skill, /Do not:.*Click Archive \(button#archive\)\./);
  assert.match(skill, /Instead:.*Open https:\/\/example\.test\/orders\/42 instead/);
  assert.match(skill, /Do not:.*Fill input#secret with the required value/);
  assert.match(skill, /Instead:.*\[redacted\]/);

  for (const output of [JSON.stringify(edited[1].avoid), JSON.stringify(edited[2].avoid), JSON.stringify(compressSteps(edited)), skill, rule]) {
    assert.doesNotMatch(output, /private|0123456789|\?token=|#frag/);
  }
  assert.match(rule, /### Do NOT \/ Counterexample[\s\S]*Click Archive/);

  // Bare avoid (without an instead note) omits the Instead line and still moves out of Steps.
  const bareAvoid = setStepAvoid(rawSteps, 1, {});
  const bareSkill = synthesizeSkillMarkdown({ name: "check-order", description: "Check order.", steps: bareAvoid });
  assert.match(bareSkill, /- Do not:.*Click Archive \(button#archive\)\./);
  assert.doesNotMatch(bareSkill, /- Instead:/);

  // Removing avoid restores the step back to ordered Steps.
  const restored = setStepAvoid(edited, 1, undefined);
  const restoredSkill = synthesizeSkillMarkdown({ name: "check-order", description: "Check order.", steps: restored });
  const restoredSteps = restoredSkill.slice(restoredSkill.indexOf("## Steps"), restoredSkill.indexOf("## Verification"));
  assert.match(restoredSteps, /Archive/);
});

test("copyTeachMarkdown copies redacted Markdown and reports clipboard failures gracefully", async () => {
  const { copyTeachMarkdown } = panelModule;
  const specimen = "sample-" + "0123456789".repeat(4);
  const markdown = synthesizeSkillMarkdown({
    name: "check-order",
    description: "Check an order.",
    steps: [
      { kind: "navigate", url: "https://example.test/orders?token=" + specimen },
      { kind: "click", target: "button#open", label: "Open" },
    ],
  });
  let copied = "";
  const ok = await copyTeachMarkdown(markdown, {
    writeText: async (text: string) => { copied = text; },
  });
  assert.deepEqual(ok, { ok: true });
  assert.equal(copied, markdown);
  assert.doesNotMatch(copied, /0123456789|\?token=/);

  const failed = await copyTeachMarkdown(markdown, {
    writeText: async () => { throw new Error("Clipboard permission denied"); },
  });
  assert.deepEqual(failed, { ok: false, error: "Clipboard permission denied" });

  const unavailable = await copyTeachMarkdown(markdown, undefined);
  assert.equal(unavailable.ok, false);

  const empty = await copyTeachMarkdown("", { writeText: async () => {} });
  assert.equal(empty.ok, false);
});

test("TeachTraceList and TeachUndoBar render accessible controls and Brand Book v2 hygiene holds", () => {
  const { TeachTraceList, TeachUndoBar } = panelModule;
  const steps: TeachStep[] = [
    { kind: "navigate", url: "https://example.test/orders" },
    { kind: "click", target: "button#archive", label: "Archive", avoid: { instead: "Click Details" } },
    { kind: "click", target: "button#details", label: "Details" },
  ];
  const html = renderToStaticMarkup(
    <TeachTraceList
      steps={steps}
      onMove={() => {}}
      onRemove={() => {}}
      onEditLabel={() => {}}
      onEditAvoid={() => {}}
    />,
  );
  // Boundary buttons disabled cleanly on first and last step, enabled on middle step.
  assert.match(html, /aria-label="Move step 1 up"[^>]*disabled=""/);
  assert.doesNotMatch(html, /aria-label="Move step 1 down"[^>]*disabled=""/);
  assert.doesNotMatch(html, /aria-label="Move step 2 up"[^>]*disabled=""/);
  assert.doesNotMatch(html, /aria-label="Move step 2 down"[^>]*disabled=""/);
  assert.doesNotMatch(html, /aria-label="Move step 3 up"[^>]*disabled=""/);
  assert.match(html, /aria-label="Move step 3 down"[^>]*disabled=""/);
  assert.match(html, /aria-label="Delete step 2"/);
  assert.match(html, /aria-pressed="true"[^>]*aria-label="Edit avoid note for step 2"/);
  assert.match(html, /Do not do this — instead: Click Details/);
  assert.match(html, /<li[^>]*><span>Navigate to https:\/\/example\.test\/orders\.<\/span>/);

  const undoHtml = renderToStaticMarkup(<TeachUndoBar label="Deleted step 2" onUndo={() => {}} />);
  assert.match(undoHtml, /Deleted step 2/);
  assert.match(undoHtml, />Undo<\/button>/);

  const panelSource = readFileSync(new URL("../src/teach_panel.tsx", import.meta.url), "utf8");
  const cssSource = readFileSync(new URL("../src/teach.css", import.meta.url), "utf8");
  assert.doesNotMatch(panelSource, /\bstyle=/, "teach_panel.tsx must not use inline styles");
  assert.doesNotMatch(panelSource, /\u00b7/, "teach_panel.tsx must not contain U+00B7 middle dots");
  assert.doesNotMatch(cssSource, /#[0-9a-fA-F]{3,8}\b/, "teach.css must use Brand Book v2 tokens, never raw hex colors");
  assert.doesNotMatch(cssSource, /\u00b7/, "teach.css must not contain U+00B7 middle dots");
});

test("label and avoid edits invalidate stale undo snapshots, and append never collapses earlier reordered steps", () => {
  const { teachTraceReducer } = panelModule;
  const initial: TeachStep[] = [
    { kind: "navigate", url: "https://example.test/a" },
    { kind: "click", target: "button#x", label: "X" },
    { kind: "navigate", url: "https://example.test/a" },
  ];

  // Deleting step 3, then labeling step 1 or marking step 2 avoided must clear stale undo so edits are not lost.
  let state = teachTraceReducer({ steps: initial }, { type: "remove", index: 2 });
  assert.ok(state.undo);
  state = teachTraceReducer(state, { type: "label", index: 0, label: "Start" });
  assert.equal(state.undo, undefined);
  state = teachTraceReducer({ steps: initial }, { type: "remove", index: 2 });
  state = teachTraceReducer(state, { type: "avoid", index: 1, avoid: { instead: "Click Y" } });
  assert.equal(state.undo, undefined);
  const afterUndo = teachTraceReducer(state, { type: "undo" });
  assert.deepEqual(afterUndo.steps, state.steps);

  // Moving step 2 down puts two identical navigates next to each other; appending a new click must keep all 4 steps.
  let moved = teachTraceReducer({ steps: initial }, { type: "move", index: 1, delta: 1 });
  assert.equal(moved.steps.length, 3);
  moved = teachTraceReducer(moved, { type: "append", step: { kind: "click", target: "button#z", label: "Z" } });
  assert.equal(moved.steps.length, 4);
  assert.equal(moved.steps[0].kind, "navigate");
  assert.equal(moved.steps[1].kind, "navigate");
  assert.equal(moved.steps[2].kind, "click");
  assert.equal(moved.steps[3].kind, "click");
});
