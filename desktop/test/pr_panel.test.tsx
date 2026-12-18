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
  reviews: [], participants: ["ana", "rui"], methods: ["merge", "squash"], default_method: "squash",
  queued: false, delete_branch: false,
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
  // Only code uses the mono face, and the live watch label no longer ends in dots.
  for (const part of ["seq/4", "main", "+40", "−3", "Add the order form", "#9", "1 of 2 passed", "src/form.ts:12",
    "Off by one here.", "1 unresolved comment", "Approved", "ana", "rui", 'Watching PR</span>', '1 of 3 on <span class="mono">a1b2c3d</span>',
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
  assert.ok(down.includes("GitHub could not be read") && down.includes("GitHub CLI isn&#x27;t signed in."));
  assert.ok(!down.includes("Merge pull request"), "fail closed: no merge without a read");
  const merged = draw({ status: status({ state: "merged", mergeability: "merged" }), detail, watch });
  assert.ok(merged.includes("<b>Merged</b>") && merged.includes('Merged into <span class="mono">main</span>'));
  assert.ok(!merged.includes("Merge pull request") && !merged.includes("Watch this PR"));
});

/** `PrView` drawn live in a DOM, so its effects run: `show` draws a new read, `click` presses a button by its text. */
async function mount(first: PrPanelData, refresh: (note?: string) => void = () => {}) {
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
  const show = (data: PrPanelData) => React.act(async () => root.render(<PrView data={data} thread={4} refresh={refresh} />));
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

test("the merge's confirmation goes away when the request stops being ready", async () => {
  const ready = { status: status(), detail, watch };
  const view = await mount(ready);
  try {
    await view.click("Merge pull request");
    assert.ok(view.host.querySelector('[aria-label="Confirm merge"]'), "Merge asks first");
    await view.show({ status: status({ mergeability: "checks_failing", checks: [2, 1, 0] }), detail, watch });
    assert.ok(!view.host.querySelector('[aria-label="Confirm merge"]'), "a check failed: the question is gone");
    assert.ok(view.button("Merge pull request")?.disabled, "and Merge is off");
  } finally {
    await view.done();
  }
});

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

// A command can request a refresh, but only a successful details read can say Queued.
test("a successful merge command requests a read and waits for GitHub to say Queued", async () => {
  const data = { status: status(), detail, watch };
  const notices: (string | undefined)[] = [];
  const view = await mount(data, (note) => notices.push(note));
  g.novaCall = async () => data.status;
  try {
    await view.click("Merge pull request");
    await view.click("Merge");
    assert.deepEqual(notices, [undefined]);
    assert.ok(view.button("Merging...")?.disabled);
    assert.doesNotMatch(view.host.textContent, /Queued/);
    await view.show({ ...data, detail: { ...detail, queued: true } });
    assert.equal(view.host.querySelector(".prState b")?.textContent, "Queued");
  } finally {
    await view.done();
  }
});

test("a running fork watch can be switched off", () => {
  const html = draw({ status: status({ cross_repo: true }), detail, watch: { ...watch, watching: true } });
  assert.match(html, /<button(?![^>]*disabled)[^>]*aria-label="Watch this PR and fix"/);
});

// Deletion is a choice for one confirmation. No switch is active before the person opens it.
test("an unavailable repository setting never opts into branch deletion", async () => {
  const view = await mount({ status: status(), detail: { error: "offline" }, watch });
  try {
    assert.ok(!view.host.querySelector('[aria-label="Delete the branch on GitHub"]'));
    await view.click("Merge pull request");
    assert.match(view.host.innerHTML, /aria-checked="false" aria-label="Delete the branch on GitHub"/);
  } finally {
    await view.done();
  }
});

test("GitHub errors end in a single period", () => {
  const html = draw({ status: { state: "unknown", why: "Offline." }, detail: null, watch });
  assert.ok(html.includes("Offline. Nothing merges"));
});

test("polling sees a new entry even when the watch log is full", async () => {
  const { print } = await import("../src/pr_panel");
  const read = (start: number) => print({
    status: status(), detail,
    watch: { ...watch, log: Array.from({ length: 10 }, (_, i) => ({ at: start + i, text: "event" })) },
  });
  assert.notEqual(read(1), read(2));
});

test("queue membership survives reopening and a fresh read clears an ejection", () => {
  const data = { status: status(), detail: { ...detail, queued: true }, watch };
  assert.ok(draw(data).includes("<b>Queued</b>"));
  for (const update of [{}, { head_sha: "next" }, { mergeability: "blocked" as const }]) {
    const html = draw({ status: status(update), detail, watch });
    assert.ok(!html.includes("<b>Queued</b>") && html.includes("Merge pull request"));
  }
});

test("a failed settings refresh clears an earlier delete-branch default", async () => {
  const view = await mount({ status: status(), detail: { ...detail, delete_branch: true }, watch });
  const checked = () => view.host.querySelector('[aria-label="Delete the branch on GitHub"]')?.getAttribute("aria-checked");
  try {
    await view.click("Merge pull request");
    assert.equal(checked(), "true");
    await view.click("Cancel");
    await view.show({ status: status(), detail: { error: "offline" }, watch });
    await view.click("Merge pull request");
    assert.equal(checked(), "false");
  } finally {
    await view.done();
  }
});

test("merge refusal replaces readiness and closes the question until retry", async () => {
  const view = await mount({ status: status(), detail, watch });
  g.novaCall = async () => { throw Error("Write access required"); };
  try {
    await view.click("Merge pull request");
    await view.click("Merge");
    assert.ok(!view.host.querySelector(".prConfirm"));
    assert.equal(view.host.querySelector(".prState b")?.textContent, "Merge refused");
    assert.match(view.host.textContent, /Write access required/);
    await view.show({ status: status({ head_sha: "changed" }), detail, watch });
    assert.equal(view.host.querySelector(".prState b")?.textContent, "Ready to merge");
  } finally {
    await view.done();
  }
});

test("standalone actions use full size and the method list pushes actions down", async () => {
  const view = await mount({ status: status(), detail, watch });
  try {
    assert.ok(view.button("Merge pull request")?.matches(".sq.solid:not(.row)"));
    await React.act(async () => view.host.querySelector('[role="combobox"]').click());
    assert.ok(view.host.querySelector('.prMergeOptions [role="listbox"]'));
    await view.click("Squash and merge");
    await view.click("Merge pull request");
    assert.ok(view.button("Merge")?.matches(".sq.solid:not(.row)"));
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
  assert.match(pending, /aria-label="Merge method"[^>]*disabled/);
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

test("flat confirmation, aligned empty states and disabled switches follow the panel tokens", async () => {
  const { readFileSync } = await import("node:fs");
  const css = readFileSync(new URL("../src/pr_panel.css", import.meta.url), "utf8");
  const rule = (name: string) => css.split(name + " {")[1]?.split("}")[0] ?? "";
  assert.match(rule(".prConfirm"), /margin: var\(--space-8\)/);
  assert.doesNotMatch(rule(".prConfirm"), /background|border-radius/);
  assert.doesNotMatch(rule(".prEmpty"), /margin: auto/);
  assert.match(rule(".prSwitch > button:disabled"), /cursor: not-allowed/);
  assert.match(rule(".prKind"), /var\(--sans\)/);
  assert.match(rule(".prMeta .prBase"), /white-space: nowrap/);
  assert.match(rule(".prMeta .prBase"), /flex-shrink: 0/);
  assert.match(rule(".prMergeOptions .menu"), /grid-area: 2 \/ 1/);
  assert.match(rule(".prLog"), /inset 0 0 0 .*var\(--line\)/);
});

test("the PR tool uses a joining branch, distinct from the opposing Changes arrows", async () => {
  const { toolIcons, Worktree } = await import("../src/icons");
  assert.equal(toolIcons["Pull request"], Worktree);
  assert.notEqual(toolIcons.Changes, Worktree);
});

test("a delete-branch choice and open question survive a settings error and recovery", async () => {
  const good = { status: status(), detail: { ...detail, delete_branch: true }, watch };
  const view = await mount(good);
  const toggle = () => view.host.querySelector('[aria-label="Delete the branch on GitHub"]')!;
  try {
    await view.click("Merge pull request");
    await React.act(async () => toggle().click());
    assert.equal(toggle().getAttribute("aria-checked"), "false");
    for (const data of [{ ...good, detail: { error: "offline" } }, good]) {
      await view.show(data);
      assert.equal(toggle().getAttribute("aria-checked"), "false");
      assert.ok(view.host.querySelector(".prConfirm"));
      assert.match(view.host.querySelector(".prMergeOptions")!.textContent, /Squash and merge/);
    }
  } finally {
    await view.done();
  }
});

// Readiness can change independently of GitHub queue membership.
test("a details error retains queue membership only for the same request, head and base", async () => {
  const good = { status: status(), detail: { ...detail, queued: true }, watch };
  const view = await mount(good);
  try {
    const offline = { ...good, detail: { error: "offline" } };
    await view.show(offline);
    assert.equal(view.host.querySelector(".prState b")?.textContent, "Queued");
    assert.ok(!view.button("Merge pull request"));
    await view.show({ ...offline, status: status({ mergeability: "blocked" }) });
    assert.equal(view.host.querySelector(".prState b")?.textContent, "Queued");
    assert.ok(!view.button("Merge pull request"));
    for (const update of [{ head_sha: "next" }, { base: "release" }, { url: "https://github.com/acme/shop/pull/77" }]) {
      await view.show(good);
      await view.show({ ...offline, status: status(update) });
      assert.ok(view.button("Merge pull request"));
    }
    await view.show(good);
    await view.show({ ...good, detail });
    await view.show(offline);
    assert.ok(view.button("Merge pull request"));
  } finally {
    await view.done();
  }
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

test("a changed repository default invalidates even an explicitly restored delete choice", async () => {
  const data = { status: status(), detail: { ...detail, delete_branch: true }, watch };
  const view = await mount(data);
  const toggle = () => view.host.querySelector('[aria-label="Delete the branch on GitHub"]')!;
  const requests: boolean[] = [];
  g.novaCall = async (_: string, args: { delete_branch: boolean }) => {
    requests.push(args.delete_branch);
    return data.status;
  };
  try {
    await view.click("Merge pull request");
    assert.equal(toggle().getAttribute("aria-checked"), "true");
    for (const value of ["false", "true"]) {
      await React.act(async () => toggle().click());
      assert.equal(toggle().getAttribute("aria-checked"), value);
    }
    await view.show({ ...data, detail: { error: "offline" } });
    assert.ok(view.button("Merge"));
    await view.show({ ...data, detail });
    assert.ok(!view.button("Merge"), "the changed default requires a new confirmation");
    assert.deepEqual(requests, []);
    await view.click("Merge pull request");
    assert.equal(toggle().getAttribute("aria-checked"), "false");
    await view.click("Merge");
    assert.deepEqual(requests, [false]);
  } finally {
    await view.done();
  }
});

test("cancel discards the delete choice and merging sends only the open choice", async () => {
  const data = { status: status(), detail, watch };
  const view = await mount(data);
  const toggle = () => view.host.querySelector('[aria-label="Delete the branch on GitHub"]')!;
  const sent: boolean[] = [];
  g.novaCall = async (_: string, args: { delete_branch: boolean }) => {
    sent.push(args.delete_branch);
    return data.status;
  };
  try {
    await view.click("Merge pull request");
    await React.act(async () => toggle().click());
    await view.click("Cancel");
    await view.click("Merge pull request");
    assert.equal(toggle().getAttribute("aria-checked"), "false");
    await React.act(async () => toggle().click());
    await view.click("Merge");
    assert.deepEqual(sent, [true]);
  } finally {
    await view.done();
  }
});

test("a queued merge survives failed details until GitHub reports an ejection", async () => {
  const data = { status: status(), detail, watch };
  const view = await mount(data);
  g.novaCall = async () => data.status;
  try {
    await view.click("Merge pull request");
    await view.click("Merge");
    await view.show({ ...data, detail: { error: "offline" } });
    assert.ok(view.button("Merging...")?.disabled);
    await view.show({ ...data, detail: { ...detail, queued: true } });
    await view.show({ ...data, detail: { error: "offline" } });
    assert.equal(view.host.querySelector(".prState b")?.textContent, "Queued");
    assert.ok(!view.button("Merge pull request"));
    await view.show({ ...data, detail: { ...detail, queued: false } });
    assert.ok(view.button("Merge pull request"));
  } finally {
    await view.done();
  }
});

test("an older poll cannot eject a just queued merge before a fresh details read", async () => {
  const data = { status: status(), detail, watch };
  const view = await mount(data);
  let reads = 0;
  let complete!: (value: PrPanelData) => void;
  g.novaCall = async (method: string) => {
    if (method === "pr_merge") return data.status;
    if (++reads === 2) return new Promise<PrPanelData>(resolve => { complete = resolve; });
    return reads === 3 ? { ...data, detail: { error: "offline" } } : data;
  };
  const poll = () => React.act(async () => { g.document.dispatchEvent(new g.window.Event("visibilitychange")); });
  try {
    await view.panel("4");
    await view.click("Merge pull request");
    await poll();
    await view.click("Merge");
    assert.ok(view.button("Merging...")?.disabled);
    await React.act(async () => complete(data));
    assert.ok(view.button("Merging...")?.disabled);
    assert.equal(reads, 3);
    assert.ok(!view.button("Merge pull request"));
    await poll();
    assert.ok(view.button("Merge pull request"));
  } finally {
    await view.done();
  }
});

test("a readiness flip during a details outage cannot eject a queued head", async () => {
  const data = { status: status(), detail: { ...detail, queued: true }, watch };
  const view = await mount(data);
  try {
    for (const mergeability of ["waiting", "ready"] as const) {
      await view.show({ status: status({ mergeability }), detail: { error: "offline" }, watch });
      assert.equal(view.host.querySelector(".prState b")?.textContent, "Queued");
      assert.ok(!view.button("Merge pull request"));
    }
    await view.show({ ...data, detail });
    assert.ok(view.button("Merge pull request"));
  } finally {
    await view.done();
  }
});

test("a late command for A only refreshes and cannot undo the queue read for B", async () => {
  const a = { status: status(), detail, watch };
  const b = { ...a, status: status({ head_sha: "b" }) };
  let current: PrPanelData = a;
  let finish!: (value: PrStatus) => void;
  let reads = 0;
  const commands: string[] = [];
  const view = await mount(a);
  g.novaCall = async (method: string, args: { head: string }) => {
    if (method === "thread_pr_panel") {
      reads++;
      return current;
    }
    assert.equal(method, "pr_merge");
    commands.push(args.head);
    if (args.head === a.status.head_sha) return new Promise<PrStatus>(resolve => { finish = resolve; });
    current = { ...b, detail: { ...detail, queued: true } };
    return b.status;
  };
  const poll = () => React.act(async () => { g.document.dispatchEvent(new g.window.Event("visibilitychange")); });
  try {
    await view.panel("4");
    await view.click("Merge pull request");
    await view.click("Merge");
    current = b;
    await poll();
    await view.click("Merge pull request");
    await view.click("Merge");
    assert.deepEqual(commands, [a.status.head_sha, "b"]);
    assert.equal(view.host.querySelector(".prState b")?.textContent, "Queued");
    current = { ...b, detail: { error: "offline" } };
    await poll();
    const before = reads;
    await React.act(async () => finish(a.status));
    assert.equal(reads, before + 1);
    assert.equal(view.host.querySelector(".prState b")?.textContent, "Queued");
    assert.ok(!view.button("Merge pull request"));
  } finally {
    await view.done();
  }
});

test("only a post-command read for the same head and base can unlock Merge", async () => {
  const data = { status: status(), detail, watch };
  const view = await mount(data);
  let finish!: (value: PrStatus) => void;
  g.novaCall = () => new Promise<PrStatus>(resolve => { finish = resolve; });
  try {
    await view.click("Merge pull request");
    await view.click("Merge");
    await view.show({ ...data });
    assert.ok(view.button("Merging...")?.disabled);
    await React.act(async () => finish(data.status));
    await view.show({ ...data, status: status({ base: "release" }) });
    assert.ok(view.button("Merge pull request"));
    await view.show({ ...data, status: status({ head_sha: "other" }) });
    assert.ok(view.button("Merge pull request"));
    for (const mergeability of ["waiting", "ready"] as const) {
      await view.show({ status: status({ mergeability }), detail: { error: "offline" }, watch });
      assert.ok(view.button("Merging...")?.disabled);
      assert.ok(!view.button("Merge pull request"));
    }
    await view.show({ ...data });
    assert.ok(view.button("Merge pull request")?.matches(":enabled"));
  } finally {
    await view.done();
  }
});

test("a failed details read cannot promote a waiting snapshot to ready or show ready during a merge", async () => {
  const data = { status: status(), detail, watch };
  const view = await mount({ ...data, status: status({ mergeability: "waiting" }) });
  g.novaCall = async () => data.status;
  try {
    await view.show({ ...data, detail: { error: "offline" } });
    assert.ok(view.button("Merge pull request")?.disabled);
    assert.equal(view.host.querySelector(".prState b")?.textContent, "Waiting on GitHub");
    await view.show(data);
    await view.click("Merge pull request");
    await view.click("Merge");
    await view.show({ ...data, detail: { error: "offline" } });
    assert.equal(view.host.querySelector(".prState b")?.textContent, "Waiting on GitHub");
    assert.ok(view.button("Merging...")?.disabled);
  } finally {
    await view.done();
  }
});

test("a late refusal for A cannot replace B's refusal", async () => {
  const data = { status: status(), detail, watch };
  const view = await mount(data);
  let refuse!: (error: Error) => void;
  g.novaCall = async (_: string, args: { head: string }) => {
    if (args.head === "b") throw Error("B refused");
    return new Promise((_, reject) => { refuse = reject; });
  };
  try {
    await view.click("Merge pull request");
    await view.click("Merge");
    await view.show({ ...data, status: status({ head_sha: "b" }) });
    await view.click("Merge pull request");
    await view.click("Merge");
    assert.match(view.host.textContent, /B refused/);
    await React.act(async () => refuse(Error("A refused")));
    assert.match(view.host.textContent, /B refused/);
    assert.doesNotMatch(view.host.textContent, /A refused/);
  } finally {
    await view.done();
  }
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
