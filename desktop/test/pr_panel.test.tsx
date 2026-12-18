import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire, register } from "node:module";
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
g.nova = { call: (...args: unknown[]) => g.novaCall(...args), listen: () => () => {}, openExternal: async () => {} };

const { nextPoll, PrPanel, PrView, stateWord, POLL_MIN, POLL_MAX } = await import("../src/pr_panel");

const status = (more: Partial<PrStatus> = {}): PrStatus => ({
  state: "open", number: 9, title: "Add the order form", url: "https://github.com/acme/shop/pull/9", author: "ana",
  cross_repo: false, head_repo: "acme/shop", head: "seq/4", head_sha: "a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2", base: "main", additions: 40, deletions: 3,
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
  reviews: [], participants: ["ana", "rui"],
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

// The panel hands off to GitHub. It still shows readiness for every open request.
test("each state leads with its own word and only ready requests enable Merge on GitHub", () => {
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
    const merge = /<button[^>]*>(?:(?!<\/button>).)*Merge on GitHub<\/button>/.exec(html)?.[0] ?? "";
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
  // Only code uses the mono face, and the live watch label no longer ends in dots.
  for (const part of ["seq/4", "main", "+40", "−3", "Add the order form", "#9", "1 of 2 passed", "src/form.ts:12",
    "Off by one here.", "1 unresolved comment", "Approved", "ana", "rui", 'Watching PR</span>', '1 of 3 on <span class="mono">a1b2c3d</span>',
    "Asked the agent to fix the failing check (build).", "Merge on GitHub"]) {
    assert.ok(html.includes(part), part);
  }
  assert.ok(html.indexOf("build") < html.indexOf("lint"), "a failing check comes first");
  assert.ok(html.includes("Log"), "a failing Actions job offers its log");
  assert.ok(!html.includes("\u00b7"), "no middle dots");
});

test("no request, an unreachable GitHub and a landed request say so and offer no merge", () => {
  const none = draw({ status: { state: "none" }, detail: null, watch });
  assert.ok(none.includes("No pull request yet") && !none.includes("Merge on GitHub"));
  const down = draw({ status: { state: "unknown", why: "gh is not signed in" }, detail: null, watch });
  assert.ok(down.includes("GitHub could not be read") && down.includes("GitHub CLI isn&#x27;t signed in."));
  assert.ok(!down.includes("Merge on GitHub"), "fail closed: no merge without a read");
  const merged = draw({ status: status({ state: "merged", mergeability: "merged" }), detail, watch });
  assert.ok(merged.includes("<b>Merged</b>") && merged.includes('Merged into <span class="mono">main</span>'));
  assert.ok(!merged.includes("Merge on GitHub") && !merged.includes("Watch this PR"));
});

/** `PrView` drawn live in a DOM, so its effects run: `show` draws a new read, `click` presses a button by its text. */
async function mount(first: PrPanelData) {
  const { JSDOM } = createRequire(import.meta.url)("jsdom");
  const dom = new JSDOM("<main></main>", { pretendToBeVisual: true, url: "https://example.test" });
  // JSDOM has no Web Animations or scrolling for the Ring and inline listbox.
  dom.window.Element.prototype.animate = () => ({ startTime: 0, cancel() {} });
  dom.window.Element.prototype.scrollIntoView = () => {};
  const host = dom.window.document.querySelector("main")!;
  const previous = { window: g.window, document: g.document };
  g.window = Object.assign(dom.window, { nova: g.nova });
  g.document = dom.window.document;
  g.IS_REACT_ACT_ENVIRONMENT = true;
  const { createRoot } = await import("react-dom/client");
  const root = createRoot(host);
  const show = (data: PrPanelData) => React.act(async () => root.render(<PrView data={data} thread={4} refresh={() => {}} />));
  const panel = (thread: string, hidden = false) =>
    React.act(async () => root.render(<PrPanel thread={thread} hidden={hidden} />));
  await show(first);
  return {
    host,
    show,
    panel,
    button: (text: string) => [...host.querySelectorAll("button")].find((b) => b.textContent === text),
    click: (text: string) => React.act(async () => [...host.querySelectorAll("button")].find((b) => b.textContent === text)!.click()),
    async done() {
      await React.act(async () => root.unmount());
      delete g.novaCall;
      dom.window.close();
      g.window = previous.window;
      g.document = previous.document;
    },
  };
}

test("a fork is visible but cannot be watched", () => {
  for (const fork of [true, false]) {
    const html = draw({ status: status({ cross_repo: fork, head_repo: fork ? "team/shop" : "acme/shop" }), detail, watch });
    assert.ok(html.includes("Add the order form"));
    const toggle = html.match(/<button[^>]*aria-label="Watch this PR and fix"[^>]*>/)?.[0];
    assert.ok(toggle);
    assert.equal(toggle.includes("disabled"), fork);
    assert.equal(html.includes("Auto-fix is unavailable for forks."), fork);
  }
});

test("a hidden or replaced panel ignores late reads and schedules no stale poll", async (t) => {
  const data = { status: status(), detail, watch };
  const view = await mount(data);
  const reads: number[] = [];
  const finish: ((data: PrPanelData) => void)[] = [];
  g.novaCall = (_: string, args: {thread_id: number}) => {
    reads.push(args.thread_id);
    return new Promise<PrPanelData>((resolve) => finish.push(resolve));
  };
  t.mock.timers.enable({ apis: ["setTimeout"] });
  try {
    await view.panel("1");
    await view.panel("1", true);
    await React.act(async () => finish[0](data));
    assert.ok(!view.host.textContent.includes(data.status.title));
    await React.act(async () => t.mock.timers.tick(POLL_MAX));
    assert.deepEqual(reads, [1]);
    await view.panel("1");
    await view.panel("2");
    assert.deepEqual(reads, [1, 1, 2]);
    await React.act(async () => finish[2]({ ...data, status: status({ title: "Second request" }) }));
    await React.act(async () => finish[1](data));
    assert.ok(view.host.textContent.includes("Second request"));
    await React.act(async () => t.mock.timers.tick(POLL_MIN));
    assert.deepEqual(reads, [1, 1, 2, 2]);
  } finally {
    await view.done();
  }
});

test("same-name jobs and new heads never share an open log", async () => {
  const jobs = [10, 20].map((id) => ({
    name: "test", state: "fail" as const, url: `https://github.com/acme/shop/actions/runs/7/job/${id}`,
  }));
  const data = { status: status({ check_rows: jobs, checks: [2, 2, 0] }), detail, watch };
  const view = await mount(data);
  g.novaCall = async (_: string, { url }: { url: string }) => ({ log: url });
  try {
    await view.click("Log");
    assert.equal(view.host.querySelectorAll(".prLog").length, 1);
    assert.equal(view.host.querySelector(".prLog")?.textContent, jobs[0].url);
    await view.show({ ...data, status: { ...data.status, head_sha: "other" } });
    assert.ok(!view.host.querySelector(".prLog"));
  } finally {
    await view.done();
  }
});

test("a running fork watch can be switched off", () => {
  const html = draw({ status: status({ cross_repo: true }), detail, watch: { ...watch, watching: true } });
  assert.match(html, /<button(?![^>]*disabled)[^>]*aria-label="Watch this PR and fix"/);
});

test("GitHub errors end in a single period", () => {
  const html = draw({ status: { state: "unknown", why: "Offline." }, detail: null, watch });
  assert.ok(html.includes("Offline. The watch sends nothing"));
});

test("polling sees a new entry even when the watch log is full", async () => {
  const { print } = await import("../src/pr_panel");
  const read = (start: number) => print({
    status: status(), detail,
    watch: { ...watch, log: Array.from({ length: 10 }, (_, i) => ({ at: start + i, text: "event" })) },
  });
  assert.notEqual(read(1), read(2));
});

test("GitHub and retry actions use full size", async () => {
  const view = await mount({ status: status(), detail, watch });
  try {
    assert.ok(view.button("Merge on GitHub")?.matches(".sq.solid:not(.row)"));
    await view.show({ status: { state: "unknown", why: "offline" }, detail: null, watch });
    assert.ok(view.button("Try again")?.matches(".sq:not(.row)"));
  } finally {
    await view.done();
  }
});

test("pending jobs and active watches have motion and blocked controls are muted", () => {
  const pending = draw({ status: status({ mergeability: "waiting", check_rows: [{ name: "build", state: "pending", url: "" }] }),
    detail, watch: { ...watch, watching: true } });
  assert.equal(pending.match(/spn-ring/g)?.length, 2);
  assert.match(pending, /class="shimmer">Watching PR/);
  assert.doesNotMatch(pending, /aria-label="Merge method"/);
  assert.doesNotMatch(pending, /aria-label="Delete the branch on GitHub"/);
  const ready = draw({ status: status(), detail, watch });
  assert.doesNotMatch(ready, /All 2 checks passed|spn-ring/);
  assert.match(ready, /avatar initial/);
});

test("log highlights preserve the exact diff", async () => {
  const text = "diff\n - Expected 92\n + Received 84.5\n";
  const view = await mount({ status: status({ check_rows: [
    { name: "unit", state: "fail", url: "https://github.com/acme/shop/actions/runs/7/job/1" },
  ] }), detail, watch });
  g.novaCall = async () => ({ log: text });
  try {
    await view.click("Log");
    assert.equal(view.host.querySelector(".prLog")?.textContent, text);
    assert.equal(view.host.querySelector(".prLog .prDel")?.textContent.trim(), "- Expected 92");
    assert.equal(view.host.querySelector(".prLog .prAdd")?.textContent.trim(), "+ Received 84.5");
  } finally {
    await view.done();
  }
});

test("aligned empty states and disabled switches follow the panel tokens", async () => {
  const { readFileSync } = await import("node:fs");
  const css = readFileSync(new URL("../src/pr_panel.css", import.meta.url), "utf8");
  const rule = (name: string) => css.split(name + " {")[1]?.split("}")[0] ?? "";
  assert.doesNotMatch(rule(".prEmpty"), /margin: auto/);
  assert.match(rule(".prSwitch > button:disabled"), /cursor: not-allowed/);
  assert.match(rule(".prKind"), /var\(--sans\)/);
  assert.match(rule(".prMeta .prBase"), /white-space: nowrap/);
  assert.match(rule(".prMeta .prBase"), /flex-shrink: 0/);
  assert.match(rule(".prLog"), /inset 0 0 0 .*var\(--line\)/);
});

test("the PR tool uses a joining branch, distinct from the opposing Changes arrows", async () => {
  const { toolIcons, Worktree } = await import("../src/icons");
  assert.equal(toolIcons["Pull request"], Worktree);
  assert.notEqual(toolIcons.Changes, Worktree);
});

test("the head can shrink while the base and both counts stay together", async () => {
  const head = "seq/" + "checkout-".repeat(20);
  const view = await mount({ status: status({ head }), detail, watch });
  try {
    const source = view.host.querySelector(".prMeta > .truncate");
    assert.equal(source?.title, head);
    const destination = view.host.querySelector(".prBase");
    assert.ok(destination?.textContent.includes("main"));
    assert.equal(destination.querySelector(".green")?.textContent, "+40");
    assert.equal(destination.querySelector(".red")?.textContent, "−3");
  } finally {
    await view.done();
  }
});

test("expanded auto-fix instructions have a visible boundary before the reply", async () => {
  const { readFileSync } = await import("node:fs");
  const css = readFileSync(new URL("../src/theme.css", import.meta.url), "utf8");
  const prompt = css.split(".autoFix pre {")[1]?.split("}")[0] ?? "";
  assert.match(prompt, /background: var\(--s1\)/);
  assert.match(prompt, /box-shadow: inset 0 0 0 var\(--hairline\) var\(--line\)/);
});

test("Merge on GitHub opens the displayed request once with no merge RPC or local confirmation", async () => {
  const data = { status: status(), detail, watch };
  const view = await mount(data);
  const urls: string[] = [];
  const calls: string[] = [];
  const open = g.nova.openExternal;
  g.nova.openExternal = async (url: string) => { urls.push(url); };
  g.novaCall = async (method: string) => { calls.push(method); };
  try {
    for (const url of [data.status.url, "https://github.com/acme/shop/pull/22"]) {
      await view.show({ ...data, status: status({ url }) });
      assert.ok(view.button("Merge on GitHub")?.matches(".sq.solid:enabled"));
      await view.click("Merge on GitHub");
      assert.ok(!view.host.querySelector('.prConfirm, [aria-label="Merge method"], [aria-label="Delete the branch on GitHub"]'));
    }
    assert.deepEqual(urls, [data.status.url, "https://github.com/acme/shop/pull/22"]);
    assert.deepEqual(calls, []);
    for (const state of ["merged", "closed"] as const) {
      await view.show({ ...data, status: status({ state, mergeability: state }) });
      assert.ok(!view.button("Merge on GitHub"));
    }
  } finally {
    g.nova.openExternal = open;
    await view.done();
  }
});

test("a watch change that finishes after closing the tab cannot restart polling", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const data = { status: status(), detail, watch };
  const view = await mount(data);
  const reads: number[] = [];
  let finish!: () => void;
  g.novaCall = (method: string, args: { thread_id: number }) => {
    if (method === "thread_pr_watch") return new Promise<void>(resolve => { finish = resolve; });
    reads.push(args.thread_id);
    return Promise.resolve(data);
  };
  try {
    await view.panel("1");
    await React.act(async () => view.host.querySelector('[role="switch"]').click());
    await view.panel("2");
    await React.act(async () => finish());
    assert.deepEqual(reads, [1, 2]);
  } finally {
    await view.done();
  }
});
