import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { register } from "node:module";
import { renderToStaticMarkup } from "react-dom/server";
import type { PrDetail, PrPanelData, PrStatus } from "../src/api";

// Stylesheets are the bundler's: here each is an empty module.
register(
  "data:text/javascript," +
    encodeURIComponent(
      'export async function load(url, context, next) { if (/\\.(css|svg|png)(\\?.*)?$/.test(url)) return { format: "module", source: "export default \'\'", shortCircuit: true }; return next(url, context); }',
    ),
);
const g = globalThis as any;
g.window = g;
g.matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
g.nova = { call: async () => null, listen: () => () => {}, openExternal: async () => {} };

const { nextPoll, PrView, stateWord, POLL_MIN, POLL_MAX } = await import("../src/pr_panel");

const status = (more: Partial<PrStatus> = {}): PrStatus => ({
  state: "open", number: 9, title: "Add the order form", url: "https://github.com/acme/shop/pull/9", author: "ana",
  head: "seq/4", head_sha: "a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2", base: "main", additions: 40, deletions: 3,
  checks: [2, 0, 0], check_rows: [
    { name: "build", state: "pass", url: "https://github.com/acme/shop/actions/runs/7/job/100" },
    { name: "lint", state: "pass", url: "" },
  ],
  mergeable: "MERGEABLE", merge_state: "CLEAN", review: "APPROVED", reviews: [], mergeability: "ready", ...more,
});
const watch = { watching: false, verdict: null, fixes: 0, head: "", tries: 0, limit: 3, log: [] };
const detail: PrDetail = {
  threads: [{ path: "src/form.ts", line: 12, outdated: false, comments: [
    { id: "comment:1", author: "rui", body: "Off by one here.", url: "", association: "MEMBER" }] }],
  reviews: [], participants: ["ana", "rui"], methods: ["merge", "squash"], default_method: "squash",
  delete_branch: false,
};
const draw = (data: PrPanelData) =>
  renderToStaticMarkup(<PrView data={data} thread={4} refresh={() => {}} />);

test("the panel reads again soon after a change, backs off while nothing changes, and stops once it landed", () => {
  assert.equal(nextPoll(POLL_MIN, true, "open"), POLL_MIN);
  assert.equal(nextPoll(POLL_MIN, false, "open"), POLL_MIN * 2);
  assert.equal(nextPoll(POLL_MAX, false, "open"), POLL_MAX);
  assert.equal(nextPoll(POLL_MAX, true, "draft"), POLL_MIN);
  let wait = POLL_MIN;
  for (let i = 0; i < 10; i++) wait = nextPoll(wait, false, "unknown")!;
  assert.equal(wait, POLL_MAX, "an unreachable GitHub is read at most every two minutes");
  for (const state of ["merged", "closed", "none"]) assert.equal(nextPoll(POLL_MIN, true, state), null, state);
});

test("each state leads with its own word, and only a ready request can be merged", () => {
  const cases: [Partial<PrStatus>, string][] = [
    [{}, "Ready to merge"],
    [{ mergeability: "conflicts", mergeable: "CONFLICTING" }, "Conflicts"],
    [{ mergeability: "checks_failing", checks: [2, 1, 0] }, "Checks failing"],
    [{ mergeability: "waiting", checks: [2, 0, 1] }, "Waiting on checks"],
    [{ mergeability: "blocked", review: "CHANGES_REQUESTED" }, "Blocked"],
  ];
  for (const [more, word] of cases) {
    const s = status(more);
    assert.equal(stateWord(s)[0], word);
    const html = draw({ status: s, detail, watch });
    assert.ok(html.includes(`<b>${word}</b>`), word);
    const merge = /<button[^>]*>(?:(?!<\/button>).)*Merge pull request<\/button>/.exec(html)?.[0] ?? "";
    assert.ok(merge, "the Merge button is drawn");
    assert.equal(merge.includes("disabled"), word !== "Ready to merge", word);
  }
});

test("the panel draws the branches, lines, checks, comments, people and the watch", () => {
  const html = draw({
    status: status({ mergeability: "checks_failing", checks: [2, 1, 0], check_rows: [
      { name: "lint", state: "pass", url: "" },
      { name: "build", state: "fail", url: "https://github.com/acme/shop/actions/runs/7/job/100" },
    ] }),
    detail,
    watch: { ...watch, watching: true, head: "a1b2c3d4e5", tries: 1, log: [{ at: 1, text: "Asked the agent to fix the failing check (build)." }] },
  });
  for (const part of ["seq/4", "main", "+40", "−3", "Add the order form", "#9", "1 of 2 passed", "src/form.ts:12",
    "Off by one here.", "1 unresolved comment", "Approved", "ana", "rui", "Watching PR...", "1 of 3 on a1b2c3d",
    "Asked the agent to fix the failing check (build).", "Squash and merge"]) {
    assert.ok(html.includes(part), part);
  }
  assert.ok(html.indexOf("build") < html.indexOf("lint"), "a failing check comes first");
  assert.ok(html.includes("Log"), "a failing Actions job offers its log");
  assert.ok(!html.includes("\u00b7"), "no middle dots");
});

test("no request, an unreachable GitHub and a landed request say so and offer no merge", () => {
  const none = draw({ status: { state: "none" }, detail: null, watch });
  assert.ok(none.includes("No pull request yet") && !none.includes("Merge pull request"));
  const down = draw({ status: { state: "unknown", why: "gh is not signed in" }, detail: null, watch });
  assert.ok(down.includes("GitHub could not be read") && down.includes("gh is not signed in"));
  assert.ok(!down.includes("Merge pull request"), "fail closed: no merge without a read");
  const merged = draw({ status: status({ state: "merged", mergeability: "merged" }), detail, watch });
  assert.ok(merged.includes("<b>Merged</b>") && merged.includes("Merged into main"));
  assert.ok(!merged.includes("Merge pull request") && !merged.includes("Watch this PR"));
});
