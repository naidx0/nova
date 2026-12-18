import React from "react";
import { test, type TestContext } from "node:test";
import assert from "node:assert/strict";
import { createRequire, register } from "node:module";
import { renderToStaticMarkup } from "react-dom/server";
import type { PrDetail, PrMerge, PrPanelData, PrStatus } from "../src/api";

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
// What the app tells the panel: `tell` hands an event to every listener, as the bridge does.
const listeners = new Set<(e: { topic: string; payload: any }) => void>();
const tell = (topic: string, payload: unknown) => React.act(async () => listeners.forEach((f) => f({ topic, payload })));
g.nova = {
  call: (...args: unknown[]) => g.novaCall(...args),
  listen: (f: (e: { topic: string; payload: any }) => void) => (listeners.add(f), () => void listeners.delete(f)),
  openExternal: async () => {},
};

const { nextPoll, PrPanel, PrView, stateWord, withMerge, POLL_MIN, POLL_MAX } = await import("../src/pr_panel");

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
  reviews: [], participants: ["ana", "rui"], method: "squash", methods: ["squash"], delete_branch: false, queued: false, merge_queue: false,
};
const HEAD = "a1b2c3d4e5f6a1b2c3d4e5f6a1b2c3d4e5f6a1b2";
const HEAD_B = "b".repeat(40);
const merge = (more: Partial<PrMerge> = {}): PrMerge =>
  ({ state: "idle", url: "https://github.com/acme/shop/pull/9", head: HEAD, can_merge: true, method: "squash",
    methods: ["squash"], delete_branch: false, merge_queue: false, boot_id: "first", rev: 1, ...more });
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

// In-app merge is the one solid action; Merge on GitHub stays beside it as the washed second (BRAND.md, buttons).
test("GitHub and retry actions use full size", async () => {
  const view = await mount({ status: status(), detail, watch, merge: merge() });
  try {
    assert.ok(view.button("Merge")?.matches(".sq.solid:not(.row)"));
    assert.ok(view.button("Merge on GitHub")?.matches(".sq:not(.solid):not(.row)"));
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

// Merge on GitHub stays the second action: it opens the browser, with no merge RPC and no confirmation.
test("Merge on GitHub opens the displayed request once with no merge RPC or local confirmation", async () => {
  const data = { status: status(), detail, watch, merge: merge() };
  const view = await mount(data);
  const urls: string[] = [];
  const calls: string[] = [];
  const open = g.nova.openExternal;
  g.nova.openExternal = async (url: string) => { urls.push(url); };
  g.novaCall = async (method: string) => { calls.push(method); };
  try {
    for (const url of [data.status.url, "https://github.com/acme/shop/pull/22"]) {
      await view.show({ ...data, status: status({ url }) });
      assert.ok(view.button("Merge on GitHub")?.matches(".sq:not(.solid):enabled"));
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

test("the panel leads with the engine's merge state for the shown head and offers Merge only when the engine does", () => {
  const cases: [Partial<PrMerge>, string, string][] = [
    [{ state: "merging", can_merge: false }, "Merging", "Waiting for GitHub to answer"],
    [{ state: "queued", can_merge: false }, "Queued", "when GitHub&#x27;s queue reaches it"],
    [{ state: "refused", can_merge: false, reason: "GitHub refused the merge: Required status check is expected." },
      "Merge refused", "GitHub refused the merge: Required status check is expected<"],
    [{ state: "unknown", can_merge: false }, "Merge status unknown", "GitHub did not answer. Refresh to check."],
  ];
  for (const [more, word, note] of cases) {
    const html = draw({ status: status(), detail, watch, merge: merge(more) });
    assert.ok(html.includes(word) && html.includes(note), word);
    assert.doesNotMatch(html, /Ready to merge/);
    assert.doesNotMatch(html, />Merge<\/button>/, `${word}: no Merge`);
    assert.equal(html.includes("Refresh"), more.state === "refused" || more.state === "unknown", word);
  }
  const offered = (m: PrMerge | null) => /<button[^>]*class="sq solid"[^>]*>(?:(?!<\/button>).)*Merge<\/button>/.exec(
    draw({ status: status(), detail, watch, merge: m }))?.[0] ?? "";
  assert.ok(offered(merge()) && !offered(merge()).includes("disabled"));
  assert.ok(offered(merge({ can_merge: false })).includes("disabled"), "the engine did not offer it");
  assert.ok(offered(null).includes("disabled"), "no engine state, no merge");
  assert.ok(offered(merge({ url: status().url + "0" })).includes("disabled"), "another request offers nothing here");
  assert.ok(offered(merge({ head: HEAD_B })).includes("disabled"), "another head's state offers nothing here");
});

test("a reopened panel draws the engine's running merge and sends no merge of its own", async () => {
  const view = await mount({ status: status(), detail, watch, merge: merge() });
  const calls: string[] = [];
  g.novaCall = async (method: string) => {
    calls.push(method);
    return { status: status(), detail, watch, merge: merge({ state: "merging", can_merge: false }) };
  };
  try {
    for (const thread of ["4", "2", "4"]) {
      await view.panel(thread);
      assert.ok(view.host.textContent.includes("Merging"), thread);
    }
    await view.panel("4", true);
    await view.panel("4");
    assert.ok(calls.length >= 3 && calls.every((m) => m === "thread_pr_panel"), calls.join());
    assert.ok(!view.button("Merge"));
  } finally {
    await view.done();
  }
});

// The switch shows only where the person decides; a repository that deletes merged branches states its policy.
test("Merge confirms against the repository default, closes when it changes, and sends that choice once", async () => {
  const view = await mount({ status: status(), detail, watch, merge: merge() });
  const sent: any[] = [];
  g.novaCall = async (method: string, args: any) => {
    sent.push([method, args]);
    return merge({ state: "merging", can_merge: false, delete_branch: true });
  };
  const toggle = () => view.host.querySelector('[aria-label="Delete the branch on GitHub"]');
  try {
    await view.click("Merge");
    assert.ok(view.host.querySelector('.prConfirm[aria-label="Confirm merge"]'));
    assert.ok(view.host.textContent.includes("Merge #9 into main as one squashed commit, at a1b2c3d?"));
    assert.equal(toggle()?.getAttribute("aria-checked"), "false", "seeded from the repository default");
    await React.act(async () => toggle().click());
    assert.equal(toggle()?.getAttribute("aria-checked"), "true");
    // A refresh says the repository now deletes merged branches: the old question closes, and the new one states that
    // policy instead of offering a switch that could not stop it.
    await view.show({ status: status(), detail: { ...detail, delete_branch: true }, watch, merge: merge({ delete_branch: true }) });
    assert.ok(!view.host.querySelector(".prConfirm"));
    await view.click("Merge");
    assert.ok(!toggle(), "no switch under the repository's own deletion");
    assert.ok(view.host.querySelector(".prConfirm")?.textContent.includes("This repository deletes the branch after merge."));
    const confirm = [...view.host.querySelectorAll(".prConfirm button")].find((b) => b.textContent === "Merge")!;
    await React.act(async () => confirm.click());
    assert.deepEqual(sent, [["pr_merge", {
      thread_id: 4, url: status().url, head: HEAD, base: "main", method: "squash", delete_branch: false,
      delete_branch_default: true,
    }]]);
    assert.ok(!view.host.querySelector(".prConfirm"));
    // A head that moves or a read that no longer offers Merge closes an open question too.
    await view.show({ status: status(), detail, watch, merge: merge() });
    await view.click("Merge");
    await view.show({ status: status({ head_sha: HEAD_B }), detail, watch, merge: merge({ head: HEAD_B }) });
    assert.ok(!view.host.querySelector(".prConfirm"));
    await view.click("Merge");
    await view.show({ status: status({ head_sha: HEAD_B }), detail, watch, merge: merge({ head: HEAD_B, can_merge: false }) });
    assert.ok(!view.host.querySelector(".prConfirm"));
  } finally {
    await view.done();
  }
});

test("a queued merge offers no Merge through a failed details read and a readiness flip", () => {
  const html = draw({
    status: status({ mergeability: "waiting", checks: [2, 0, 1] }), detail: { error: "HTTP 502: Bad Gateway." }, watch,
    merge: merge({ state: "queued", can_merge: false }),
  });
  assert.ok(html.includes("<b>Queued</b>"));
  assert.doesNotMatch(html, />Merge<\/button>/);
  assert.match(html, /role="alert"><svg[^>]*>.*<\/svg><div><b>Details could not be read<\/b><span>HTTP 502: Bad Gateway\. Merge waits/);
  assert.match(html, /prNotice.*Refresh<\/button>/);
});

test("a details read that failed is a visible error with Refresh, and Merge waits for a good read", async () => {
  const view = await mount({ status: status(), detail: { error: "GitHub returned incomplete review data." }, watch,
    merge: merge({ can_merge: false }) });
  let reads = 0;
  try {
    await view.show({ status: status(), detail: { error: "GitHub returned incomplete review data." }, watch,
      merge: merge({ can_merge: false }) });
    assert.ok(view.host.querySelector(".prNotice")?.textContent.includes("Details could not be read"));
    assert.ok(view.button("Merge")?.disabled);
    const refresh = view.host.querySelector(".prNotice button") as HTMLButtonElement;
    assert.equal(refresh.textContent, "Refresh");
  } finally {
    await view.done();
  }
  const panel = await mount({ status: status(), detail, watch, merge: merge() });
  g.novaCall = async () => (reads++, { status: status(), detail: { error: "HTTP 502" }, watch, merge: merge({ can_merge: false }) });
  try {
    await panel.panel("4");
    const before = reads;
    await React.act(async () => (panel.host.querySelector(".prNotice button") as HTMLButtonElement).click());
    assert.equal(reads, before + 1, "Refresh reads again");
  } finally {
    await panel.done();
  }
});

test("an outage never leaves Merging spinning: the engine's unknown says to refresh", () => {
  const down = draw({ status: { state: "unknown", why: "HTTP 502" }, detail: null, watch, merge: merge({ state: "unknown", can_merge: false }) });
  assert.ok(down.includes("GitHub did not answer the merge. Refresh to check."));
  assert.ok(!down.includes("Merging") && !down.includes("spn-ring"));
  const merging = draw({ status: { state: "unknown", why: "HTTP 502" }, detail: null, watch, merge: merge({ state: "merging", can_merge: false }) });
  assert.ok(merging.includes("A merge is waiting on GitHub."));
});

test("a refusal shows until the engine clears it and never comes back from the panel", async () => {
  const refused = merge({ state: "refused", can_merge: false, reason: "GitHub refused the merge: Head branch was modified." });
  const view = await mount({ status: status(), detail, watch, merge: refused });
  try {
    assert.ok(view.host.textContent.includes("Merge refused"));
    assert.ok(view.host.textContent.includes("Head branch was modified"));
    await view.show({ status: status(), detail, watch, merge: merge() });
    assert.ok(!view.host.textContent.includes("Merge refused"));
    await view.show({ status: status({ head_sha: HEAD_B }), detail, watch, merge: merge({ head: HEAD_B }) });
    await view.show({ status: status(), detail, watch, merge: merge() });
    assert.ok(!view.host.textContent.includes("Merge refused"), "an old head's refusal does not return");
    assert.ok(view.button("Merge")?.matches(":enabled"));
  } finally {
    await view.done();
  }
});

test("a late answer for an old head never overwrites the head the panel shows", async () => {
  const data = (head: string, m: Partial<PrMerge> = {}): PrPanelData =>
    ({ status: status({ head_sha: head }), detail, watch, merge: merge({ head, ...m }) });
  const late = merge({ state: "refused", can_merge: false, reason: "Head branch was modified." });
  const onB = data(HEAD_B);
  assert.equal(withMerge(onB, status().url, late), onB, "nothing changes");
  assert.equal(withMerge(data(HEAD_B), status().url, late)?.merge?.state, "idle");
  assert.equal(withMerge(data(HEAD), "https://github.com/acme/shop/pull/22", late)?.merge?.state, "idle", "another request");
  assert.equal(withMerge(data(HEAD), status().url, late)?.merge?.state, "refused");
  // In the live panel: the merge for head A answers after a push showed head B, then an event for A arrives.
  const view = await mount(data(HEAD));
  let reply!: (m: PrMerge) => void;
  let shown = data(HEAD);
  g.novaCall = (method: string) =>
    method === "pr_merge" ? new Promise<PrMerge>((r) => { reply = r; }) : Promise.resolve(shown);
  try {
    await view.panel("4");
    await view.click("Merge");
    const confirm = [...view.host.querySelectorAll(".prConfirm button")].find((b) => b.textContent === "Merge")!;
    await React.act(async () => confirm.click());
    shown = data(HEAD_B);
    await tell("thread://pr_watch", { thread_id: 4 });
    assert.equal(pressed(view.host, "Merge")?.disabled, false, "the pending call belongs to the old head");
    await React.act(async () => reply(late));
    await tell("thread://pr_merge", { thread_id: 4, url: status().url, merge: late });
    assert.ok(!view.host.textContent.includes("Merge refused"), view.host.textContent);
    assert.ok(view.button("Merge")?.matches(":enabled"));
    // The engine's word for the shown head is drawn at once, with no read.
    await tell("thread://pr_merge", { thread_id: 4, url: status().url, merge: merge({ head: HEAD_B, state: "merging", can_merge: false }) });
    assert.ok(view.host.textContent.includes("Merging"));
    await tell("thread://pr_merge", { thread_id: 7, url: status().url, merge: merge({ head: HEAD_B, state: "refused", reason: "other thread" }) });
    assert.ok(!view.host.textContent.includes("other thread"));
  } finally {
    await view.done();
  }
});

test("the confirmation belongs to one request, head, base and method: the same commit elsewhere closes it", async () => {
  const other = "https://github.com/acme/shop/pull/22";
  const view = await mount({ status: status(), detail, watch, merge: merge() });
  const sent: any[] = [];
  g.novaCall = async (method: string, args: any) => (sent.push([method, args]), merge({ state: "merging", can_merge: false }));
  const toggle = () => view.host.querySelector('[aria-label="Delete the branch on GitHub"]');
  try {
    await view.click("Merge");
    await React.act(async () => toggle().click());
    assert.equal(toggle()?.getAttribute("aria-checked"), "true");
    // The same SHA, shown as #22 into release: #9's question must not carry over.
    await view.show({ status: status({ url: other, number: 22, base: "release" }), detail, watch, merge: merge({ url: other }) });
    assert.ok(!view.host.querySelector(".prConfirm"), "another request");
    await view.show({ status: status(), detail, watch, merge: merge() });
    await view.click("Merge");
    await view.show({ status: status({ base: "release" }), detail, watch, merge: merge() });
    assert.ok(!view.host.querySelector(".prConfirm"), "another base");
    await view.show({ status: status(), detail, watch, merge: merge() });
    await view.click("Merge");
    await view.show({ status: status(), detail, watch, merge: merge({ method: "rebase" }) });
    assert.ok(!view.host.querySelector(".prConfirm"), "another method");
    assert.deepEqual(sent, []);
  } finally {
    await view.done();
  }
});

/** The live panel for thread 4, with each read and merge answered when the test says. */
async function live(t: TestContext, first: PrPanelData) {
  const view = await mount(first);
  const reads: ((d: PrPanelData) => void)[] = [];
  const merges: ((m: PrMerge) => void)[] = [];
  const sent: any[] = [];
  g.novaCall = (method: string, args: any) => {
    if (method === "pr_merge") return (sent.push(args), new Promise<PrMerge>((r) => merges.push(r)));
    return new Promise<PrPanelData>((r) => reads.push(r));
  };
  t.mock.timers.enable({ apis: ["setTimeout"] });
  await view.panel("4");
  return { view, reads, merges, sent };
}
const pressed = (host: Element, text: string) =>
  [...host.querySelectorAll("button")].find((b) => b.textContent === text) as HTMLButtonElement | undefined;

test("a poll for a new head offers Merge even after a higher revision for the old head", async (t) => {
  const { view, reads } = await live(t, { status: status(), detail, watch });
  try {
    await React.act(async () => reads[0]({ status: status(), detail, watch, merge: merge({ rev: 10 }) }));
    await tell("thread://pr_watch", { thread_id: 4 });
    const late = merge({ state: "merging", can_merge: false, rev: 12 });
    await tell("thread://pr_merge", { thread_id: 4, url: status().url, merge: late });
    await React.act(async () => reads[1]({ status: status({ head_sha: HEAD_B }), detail, watch,
      merge: merge({ head: HEAD_B, rev: 11 }) }));
    assert.equal(pressed(view.host, "Merge")?.disabled, false);
    await tell("thread://pr_merge", { thread_id: 4, url: status().url, merge: { ...late, rev: 13 } });
    assert.equal(pressed(view.host, "Merge")?.disabled, false);
  } finally {
    await view.done();
  }
});

test("a fresh engine's lower counter clears Merging and a delayed old reply cannot restore it", async (t) => {
  const { view, reads, merges } = await live(t, { status: status(), detail, watch });
  try {
    await React.act(async () => reads[0]({ status: status(), detail, watch, merge: merge({ rev: 10 }) }));
    await view.click("Merge");
    await React.act(async () => pressed(view.host.querySelector(".prConfirm")!, "Merge")!.click());
    const late = merge({ state: "merging", can_merge: false, rev: 12 });
    await tell("thread://pr_merge", { thread_id: 4, url: status().url, merge: late });
    assert.match(view.host.textContent, /Merging/);
    await tell("thread://pr_watch", { thread_id: 4 });
    await React.act(async () => reads[1]({ status: status(), detail, watch, merge: merge({ boot_id: "second" }) }));
    assert.doesNotMatch(view.host.textContent, /Merging/);
    assert.equal(pressed(view.host, "Merge")?.disabled, false);
    await React.act(async () => merges[0](late));
    assert.equal(pressed(view.host, "Merge")?.disabled, false);
    await tell("thread://pr_merge", { thread_id: 4, url: status().url, merge: late });
    assert.equal(reads.length, 3, "an event from another boot prompts a read instead of switching boots");
    assert.equal(pressed(view.host, "Merge")?.disabled, false);
  } finally {
    await view.done();
  }
});

test("a poll's idle that lands after the engine said merging never offers Merge again", async (t) => {
  const { view, reads } = await live(t, { status: status(), detail, watch });
  try {
    await React.act(async () => reads[0]({ status: status(), detail, watch, merge: merge({ rev: 10 }) }));
    assert.equal(pressed(view.host, "Merge")?.disabled, false);
    // A poll goes out and the engine reads idle for it; the merge starts and its event lands before that poll does.
    await tell("thread://pr_watch", { thread_id: 4 });
    await tell("thread://pr_merge", { thread_id: 4, url: status().url, merge: merge({ state: "merging", can_merge: false, rev: 12 }) });
    await React.act(async () => reads[1]({ status: status(), detail, watch, merge: merge({ rev: 11 }) }));
    assert.ok(view.host.textContent.includes("Waiting for GitHub to answer"), "still merging");
    assert.ok(!pressed(view.host, "Merge"), "no Merge to confirm again");
  } finally {
    await view.done();
  }
});

test("a merge reply that lands after the engine's refusal never hides the reason, and Merging waits for the engine", async (t) => {
  const { view, reads, merges, sent } = await live(t, { status: status(), detail, watch });
  try {
    await React.act(async () => reads[0]({ status: status(), detail, watch, merge: merge({ rev: 10 }) }));
    await view.click("Merge");
    const confirm = [...view.host.querySelectorAll(".prConfirm button")].find((b) => b.textContent === "Merge")!;
    await React.act(async () => (confirm as HTMLButtonElement).click());
    assert.equal(sent.length, 1);
    // The call is out and the engine has said nothing: Merge is held, and nothing claims a merge is running.
    assert.equal(pressed(view.host, "Merge")?.disabled, true);
    assert.ok(!view.host.textContent.includes("Merging"));
    const refused = merge({ state: "refused", can_merge: false, reason: "Required status check is expected.", rev: 13 });
    await tell("thread://pr_merge", { thread_id: 4, url: status().url, merge: refused });
    await React.act(async () => merges[0](merge({ state: "merging", can_merge: false, rev: 12 })));
    assert.ok(view.host.textContent.includes("Merge refused"));
    assert.ok(view.host.textContent.includes("Required status check is expected"));
  } finally {
    await view.done();
  }
});

test("the confirmation offers every method the repository allows, starting at its default, and sends the choice", async () => {
  const both = { ...detail, methods: ["squash", "rebase"] as PrDetail["methods"] };
  const view = await mount({ status: status(), detail: both, watch, merge: merge({ methods: ["squash", "rebase"] }) });
  const sent: any[] = [];
  g.novaCall = async (method: string, args: any) => (sent.push([method, args]), merge({ state: "merging", can_merge: false, rev: 2 }));
  try {
    await view.click("Merge");
    const group = view.host.querySelector('.prConfirm [role="radiogroup"][aria-label="Merge method"]')!;
    const radios = [...group.querySelectorAll('[role="radio"]')];
    assert.deepEqual(radios.map((b) => [b.textContent, b.getAttribute("aria-checked")]), [["Squash", "true"], ["Rebase", "false"]]);
    await React.act(async () => (radios[1] as HTMLButtonElement).click());
    assert.ok(view.host.textContent.includes("Merge #9 into main rebased onto it, at a1b2c3d?"));
    const confirm = [...view.host.querySelectorAll(".prConfirm button")].find((b) => b.textContent === "Merge")!;
    await React.act(async () => (confirm as HTMLButtonElement).click());
    assert.equal(sent[0][1].method, "rebase");
    // One allowed method needs no choice.
    await view.show({ status: status(), detail, watch, merge: merge({ rev: 3 }) });
    await view.click("Merge");
    assert.ok(!view.host.querySelector('[aria-label="Merge method"]'));
  } finally {
    await view.done();
  }
});

test("the merge methods are one radio group: arrows move the choice and focus, wrapping, and Tab stops once", async () => {
  const three = { ...detail, methods: ["merge", "squash", "rebase"] as PrDetail["methods"] };
  const view = await mount({ status: status(), detail: three, watch, merge: merge({ methods: ["merge", "squash", "rebase"] }) });
  try {
    await view.click("Merge");
    const radios = () => [...view.host.querySelectorAll('[aria-label="Merge method"] [role="radio"]')] as HTMLButtonElement[];
    const state = () => radios().map((b) => [b.textContent, b.getAttribute("aria-checked"), b.tabIndex]);
    assert.deepEqual(state(), [["Merge commit", "false", -1], ["Squash", "true", 0], ["Rebase", "false", -1]],
      "only the chosen method is a Tab stop");
    const press = (key: string) => React.act(async () => {
      const at = view.host.ownerDocument.activeElement as HTMLElement;
      at.dispatchEvent(new (view.host.ownerDocument.defaultView as any).KeyboardEvent("keydown", { key, bubbles: true }));
    });
    await React.act(async () => radios()[1].focus());
    const steps: [string, string][] = [["ArrowRight", "Rebase"], ["ArrowDown", "Merge commit"], ["ArrowLeft", "Rebase"],
      ["ArrowUp", "Squash"], ["Home", "Merge commit"], ["End", "Rebase"]];
    for (const [key, want] of steps) {
      await press(key);
      const chosen = radios().find((b) => b.getAttribute("aria-checked") === "true")!;
      assert.equal(chosen.textContent, want, key);
      assert.ok(view.host.ownerDocument.activeElement === chosen, key + " moves focus with the choice");
      assert.equal(chosen.tabIndex, 0, key);
    }
    assert.ok(view.host.textContent.includes("rebased onto it"), "the question names the method the keys chose");
    await press("a");
    assert.equal(radios().find((b) => b.getAttribute("aria-checked") === "true")!.textContent, "Rebase", "other keys change nothing");
  } finally {
    await view.done();
  }
});

test("a merge the panel cannot confirm offers one Refresh, even when the details read failed too", () => {
  for (const state of ["unknown", "refused"] as const) {
    const html = draw({ status: status(), detail: { error: "HTTP 502: Bad Gateway." }, watch,
      merge: merge({ state, can_merge: false, reason: "GitHub refused the merge." }) });
    assert.ok(html.includes("Details could not be read"), state);
    assert.equal(html.match(/Refresh<\/button>/g)?.length, 1, state);
  }
  // Positive control: with the merge row quiet, the details notice keeps its own Refresh.
  const idle = draw({ status: status(), detail: { error: "HTTP 502: Bad Gateway." }, watch, merge: merge({ can_merge: false }) });
  assert.match(idle, /prNotice.*Refresh<\/button>/);
});

test("a repository whose merge method GitHub did not report offers no Merge and says why", () => {
  const unknown: PrDetail = { ...detail, method: null, methods: [] };
  // The engine refuses with no method known; even a stale can_merge never enables Merge here.
  for (const can_merge of [false, true]) {
    const html = draw({ status: status(), detail: unknown, watch, merge: merge({ method: null, can_merge }) });
    const button = /<button[^>]*class="sq solid"[^>]*>(?:(?!<\/button>).)*Merge<\/button>/.exec(html)?.[0] ?? "";
    assert.ok(button.includes("disabled"), `can_merge ${can_merge}: Merge is disabled`);
    assert.ok(html.includes("GitHub did not say how this repository merges"), `can_merge ${can_merge}: the reason`);
    assert.match(html, /Merge on GitHub/);
  }
  assert.doesNotMatch(draw({ status: status(), detail, watch, merge: merge() }), /did not say how/);
});

test("a repository that deletes merged branches says so, and a required queue offers no switch", () => {
  const ask = async (m: PrMerge) => {
    const view = await mount({ status: status(), detail, watch, merge: m });
    try {
      await view.click("Merge");
      return view.host.querySelector(".prConfirm")?.innerHTML ?? "";
    } finally {
      await view.done();
    }
  };
  return (async () => {
    const auto = await ask(merge({ delete_branch: true }));
    assert.ok(auto.includes("This repository deletes the branch after merge"));
    assert.ok(!auto.includes('role="switch"'));
    const queue = await ask(merge({ merge_queue: true }));
    assert.ok(!queue.includes('role="switch"') && !queue.includes("deletes the branch"));
    const both = await ask(merge({ merge_queue: true, delete_branch: true }));
    assert.ok(both.includes("This repository deletes the branch after merge") && !both.includes('role="switch"'));
    const own = await ask(merge());
    assert.ok(own.includes('aria-label="Delete the branch on GitHub"'));
  })();
});

test("during an outage, an event for another request's same head changes nothing", () => {
  const down: PrPanelData = { status: { state: "unknown", why: "HTTP 502" }, detail: null, watch, merge: merge({ state: "merging", can_merge: false }) };
  const other = "https://github.com/acme/shop/pull/22";
  assert.equal(withMerge(down, other, merge({ url: other, state: "refused", reason: "other" })), down);
  assert.equal(withMerge(down, status().url, merge({ state: "unknown", can_merge: false }))?.merge?.state, "unknown");
});

test("a merge the engine saw land reads Merged before the next read, never Ready", () => {
  const html = draw({ status: status(), detail, watch, merge: merge({ state: "merged", can_merge: false }) });
  assert.ok(html.includes("<b>Merged</b>"));
  assert.ok(!html.includes("Ready to merge") && !html.includes(">Merge</button>"));
});

test("the confirmation and the details notice are flat, with no edge", async () => {
  const { readFileSync } = await import("node:fs");
  const css = readFileSync(new URL("../src/pr_panel.css", import.meta.url), "utf8");
  const rule = css.split(".prConfirm, .prNotice {")[1]?.split("}")[0] ?? "";
  assert.ok(rule, "one rule for both cards");
  assert.doesNotMatch(rule, /box-shadow|border:/);
  assert.match(rule, /background: var\(--s1\)/);
});

test("the merge request carries the method its confirmation named", async () => {
  // The engine's default is always one of the methods it allows.
  const view = await mount({ status: status(), detail, watch, merge: merge({ method: "rebase", methods: ["rebase"] }) });
  const sent: any[] = [];
  g.novaCall = async (_: string, args: any) => (sent.push(args), merge({ state: "merging", can_merge: false }));
  try {
    await view.click("Merge");
    assert.ok(view.host.textContent.includes("rebased onto it"));
    const confirm = [...view.host.querySelectorAll(".prConfirm button")].find((b) => b.textContent === "Merge")!;
    await React.act(async () => confirm.click());
    assert.equal(sent[0]?.method, "rebase");
  } finally {
    await view.done();
  }
});
