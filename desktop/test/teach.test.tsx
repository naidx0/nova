import assert from "node:assert/strict";
import { test } from "node:test";
import { renderToStaticMarkup } from "react-dom/server";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { EventEmitter } from "node:events";
import { compressSteps, isSkillSlug, projectRuleFromSkill, redactText, safeTeachUrl, synthesizeSkillMarkdown, type TeachStep } from "../src/teach_trace";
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
  for (const label of ["Start recording", "Add assertion", "Counterexample", "Save skill", "Save project rule", "Preview"])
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
