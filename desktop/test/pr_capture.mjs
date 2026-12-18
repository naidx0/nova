// The Pull request tool in the real app, light and dark: a coding thread whose agent opened a request, read through a
// fake gh (tests/fixtures/fake-bins/fake-gh-pr) the run rewrites between shots. Ready, checks failing with a log open,
// waiting, conflicts, fork, blocked by a review, the details unreadable, a merge confirming (with a choice of method),
// merging, queued, refused and unconfirmed, watched and fixing, GitHub unreachable, merged in the app and no request. An isolated world as capture.mjs makes (fake agent CLIs, a throwaway profile, no network). Shots land
// in target/proof/desktop/pr/shots/.
//
//   cargo build --locked -p seq-bridge -p sequence-daemon && npm run build --prefix desktop
//   cd desktop && node test/pr_capture.mjs
import { chromium } from "playwright-core";
import { spawn, execFileSync } from "node:child_process";
import { createInterface } from "node:readline";
import { once } from "node:events";
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve, dirname, delimiter } from "node:path";
import { fileURLToPath } from "node:url";
import assert from "node:assert/strict";
import executablePath from "electron";
// product-copy: begin
import { makeWorld } from "../../.claude/skills/verify-nova/verify-nova.mjs";
// product-copy: end

const world = realpathSync(mkdtempSync(join(tmpdir(), "pr-"))),
  evidence = resolve("../target/proof/desktop/pr");
const env = makeWorld({ world, evidence }, { env: [] }, fileURLToPath(import.meta.url));
const git = execFileSync(process.platform === "win32" ? "where.exe" : "which", ["git"], { encoding: "utf8" }).split(/\r?\n/)[0];
env.PATH += delimiter + dirname(git);
env.GIT_CONFIG_NOSYSTEM = "1";
env.GIT_CONFIG_GLOBAL = process.platform === "win32" ? "NUL" : "/dev/null";
env.HTTP_PROXY = env.HTTPS_PROXY = "http://127.0.0.1:1";
env.NO_PROXY = "localhost,127.0.0.1";

// The fake gh, first on the app's PATH, reading the world file this run rewrites.
const ghWorld = join(world, "gh-world.json");
const fake = resolve("../tests/fixtures/fake-bins/fake-gh-pr");
if (process.platform === "win32") writeFileSync(join(world, "bin", "gh.cmd"), `@echo off\r\npython "${fake}" "${ghWorld}" %*\r\n`);
else writeFileSync(join(world, "bin", "gh"), `#!/bin/sh\nexec python3 "${fake}" "${ghWorld}" "$@"\n`, { mode: 0o755 });

const URL = "https://github.com/acme/shop/pull/42";
const HEAD = "4f2a9c1e8b7d6a5f4e3d2c1b0a9f8e7d6c5b4a39";
// Another head commit for each merge scene: the engine holds each merge by head.
const sha = (n) => HEAD.slice(0, 38) + String(n).padStart(2, "0");
const job = (n) => `https://github.com/acme/shop/actions/runs/9120/job/${n}`;
const run = (name, conclusion, n) =>
  conclusion === "PENDING"
    ? { name, status: "IN_PROGRESS", conclusion: "", detailsUrl: job(n) }
    : { name, status: "COMPLETED", conclusion, detailsUrl: job(n) };
const view = (more = {}) => ({
  number: 42, title: "Keep the cart total when a coupon expires", url: URL, state: "OPEN", isDraft: false,
  mergeable: "MERGEABLE", mergeStateStatus: "CLEAN", additions: 128, deletions: 17, createdAt: "2026-12-16T09:12:00Z",
  isCrossRepository: false, headRepositoryOwner: { login: "acme" }, headRepository: { name: "shop" },
  author: { login: "mara-lind" }, headRefName: "seq/cart-total", headRefOid: HEAD, baseRefName: "main",
  reviewDecision: "APPROVED", latestReviews: [], body: "",
  statusCheckRollup: [run("build", "SUCCESS", 1), run("unit tests", "SUCCESS", 2), run("lint", "SUCCESS", 3), run("e2e", "SUCCESS", 4)],
  ...more,
});
const thread = (id, path, line, who, body, more = {}) => ({
  id: `PRRT_${id}`, isResolved: false, isOutdated: false, path, line,
  comments: { nodes: [{ id: `PRRC_${id}`, body, url: `${URL}#discussion_r${id}`, authorAssociation: "MEMBER", author: { login: who } }] },
  ...more,
});
const graphql = (threads = [], reviews = []) => ({ data: { repository: {
  mergeCommitAllowed: true, squashMergeAllowed: true, rebaseMergeAllowed: false,
  viewerDefaultMergeMethod: "SQUASH", deleteBranchOnMerge: false,
  pullRequest: {
    participants: { nodes: [{ login: "mara-lind" }, { login: "tomas-ek" }, { login: "priya-raman" }] },
    reviews: { nodes: reviews }, reviewThreads: { nodes: threads },
  },
} } });
const LOG = [
  "== Run npm test",
  "> shop@1.4.0 test",
  "> vitest run",
  "",
  " FAIL  src/cart/total.test.ts > keeps the total when a coupon expires",
  "AssertionError: expected 84.5 to be 92",
  " - Expected  92",
  " + Received  84.5",
  "",
  " ❯ src/cart/total.test.ts:41:23",
  "",
  " Test Files  1 failed | 18 passed (19)",
  "      Tests  1 failed | 211 passed (212)",
  "Error: Process completed with exit code 1.",
].join("\n");
const setWorld = (over = {}) =>
  writeFileSync(ghWorld, JSON.stringify({ auth: true, view: view(), graphql: graphql(), perms: { "tomas-ek": "write", "priya-raman": "write" }, logs: { 2: LOG }, ...over }));
setWorld({ view: null });

const project = join(world, "Shop");
mkdirSync(project);
const g = (...a) => execFileSync("git", a, { cwd: project, env });
g("init", "-q", "-b", "main");
writeFileSync(join(project, "cart.ts"), "export const total = (items: number[]) => items.reduce((a, b) => a + b, 0)\n");
g("add", "cart.ts");
g("-c", "user.name=Test", "-c", "user.email=test@example.com", "commit", "-qm", "Cart total");

const child = spawn(
  executablePath,
  ["--disable-background-networking", "--no-proxy-server", "--remote-debugging-address=127.0.0.1", "--remote-debugging-port=0", "."],
  { env, windowsHide: true, stdio: ["ignore", "ignore", "pipe"] },
);
const exited = once(child, "exit");
let app, page;
try {
  const url = await new Promise((done, fail) => {
    const timer = setTimeout(() => fail(Error("No browser endpoint")), 20000);
    createInterface({ input: child.stderr }).on("line", (line) => {
      const match = line.match(/DevTools listening on (ws:\/\/127\.0\.0\.1:\d+\/\S+)/);
      if (match) {
        clearTimeout(timer);
        done(match[1]);
      }
    });
  });
  app = await chromium.connectOverCDP(url);
  const context = app.contexts()[0];
  page = context.pages()[0] || (await context.waitForEvent("page", { timeout: 15000 }));
  page.setDefaultTimeout(20000);
  page.on("pageerror", (error) => console.error(error.message));
  const call = (method, params) => page.evaluate(([m, p]) => window.nova.call(m, p), [method, params]);
  const click = (t) => page.getByTitle(t, { exact: true }).first().click();
  const shot = async (name) => {
    for (const toggle of await panel.getByRole("switch").all()) {
      const fits = await toggle.evaluate((el) => {
        const track = el.getBoundingClientRect();
        const thumb = el.querySelector("i").getBoundingClientRect();
        return thumb.left > track.left && thumb.right < track.right;
      });
      assert.ok(fits, `Switch thumb outside its track in ${name}`);
    }
    await page.screenshot({ path: join(evidence, "shots", name + ".png") });
  };
  const setTheme = async (theme) => {
    await click("Account");
    await page.locator(".profileMenu").getByRole("button", { name: theme[0].toUpperCase() + theme.slice(1), exact: true }).click();
    await page.keyboard.press("Escape");
    await page.mouse.move(0, 0);
  };
  const panel = page.locator(".prPanel");
  // The panel reads at once when the window comes back: the same as a person returning to it.
  const reread = () => page.evaluate(() => document.dispatchEvent(new Event("visibilitychange")));
  const showing = async (text) => {
    await reread();
    await panel.getByText(text, { exact: true }).first().waitFor();
    await page.waitForTimeout(300);
  };

  await page.setViewportSize({ width: 1440, height: 960 }).catch(() => {});
  await page.waitForSelector("textarea");
  const { providers } = await call("models");
  const model = providers.find((p) => p.id === "claude").models[0].id;
  await call("project", { path: project, name: "Shop" });
  await call("account", { provider: "claude", label: "Shop", model });
  await call("send", { project, machine: "local", worktree: false, provider: "claude", model, effort: "medium", text: "Keep the cart total when a coupon expires" });
  await click("Refresh");
  await page.locator(".threadRow .threadLink").first().click();
  await page.getByRole("button", { name: "Tools", exact: true }).click();
  const entry = page.locator(".launchRow", { hasText: "Pull request" });
  const glyph = await entry.locator("svg path").first().getAttribute("d");
  await entry.click();
  await panel.getByText("No pull request yet").waitFor();

  for (const theme of ["light", "dark"]) {
    await setTheme(theme);
    setWorld({ view: null });
    await showing("No pull request yet");
    await shot(`none-${theme}`);

    setWorld({ graphql: graphql([], []) });
    await showing("Ready to merge");
    for (const name of ["Merge", "Merge on GitHub"]) {
      const action = panel.getByRole("button", { name, exact: true });
      assert.ok(await action.isEnabled(), name);
      const box = await action.boundingBox();
      assert.ok(box && box.width >= 150 && box.height >= 44, name);
    }
    await shot(`ready-${theme}`);

    setWorld({ view: view({ isCrossRepository: true, headRepositoryOwner: { login: "team" }, headRepository: { name: "shop" } }) });
    await showing("Auto-fix is unavailable for forks.");
    assert.ok(await panel.getByRole("switch", { name: "Watch this PR and fix" }).isDisabled());
    await shot(`fork-${theme}`);

    setWorld({
      view: view({ reviewDecision: "", statusCheckRollup: [run("build", "SUCCESS", 1), run("unit tests", "FAILURE", 2), run("lint", "SUCCESS", 3), run("e2e", "SUCCESS", 4)] }),
      graphql: graphql([thread(901, "src/cart/total.ts", 58, "tomas-ek", "This drops the coupon before the total is read, so an expired coupon still lowers it. Read the total first.")]),
    });
    await showing("Checks failing");
    await panel.locator(".prCheck[data-state=fail] .prLink").click();
    await panel.locator(".prLog").waitFor();
    await page.waitForTimeout(250);
    await shot(`failing-${theme}`);
    await panel.locator(".prCheck[data-state=fail] .prLink").click();

    setWorld({ view: view({ reviewDecision: "", statusCheckRollup: [run("build", "SUCCESS", 1), run("unit tests", "PENDING", 2), run("lint", "SUCCESS", 3), run("e2e", "PENDING", 4)] }) });
    await showing("Waiting on checks");
    await shot(`waiting-${theme}`);

    setWorld({ view: view({ mergeable: "CONFLICTING", mergeStateStatus: "DIRTY" }) });
    await showing("Conflicts");
    await shot(`conflicts-${theme}`);

    setWorld({
      view: view({ reviewDecision: "CHANGES_REQUESTED", mergeStateStatus: "BLOCKED" }),
      graphql: graphql(
        [thread(902, "src/cart/coupon.ts", 22, "priya-raman", "Name this expiresAt so it reads as a time.")],
        [{ id: "PRR_77", state: "CHANGES_REQUESTED", body: "The expiry check needs a test for a coupon that expires mid-checkout.", url: `${URL}#pullrequestreview-77`, authorAssociation: "MEMBER", author: { login: "priya-raman" } }],
      ),
    });
    await showing("Blocked");
    await shot(`blocked-${theme}`);
  }

  const reviewers = ["core-shop", "tests-shop", "tax-shop", "web-shop"];
  const notes = ["Handle expiry at midnight.", "Check the total before rounding.", "Preserve the tax calculation.", "Test the empty cart."];
  const discussion = graphql(reviewers.map((who, i) => thread(300 + i, "src/cart/total.ts", 10 + i * 4, who, notes[i])));
  discussion.data.repository.pullRequest.participants.nodes = [view().author, ...reviewers.map((login) => ({ login }))];
  const checks = ["Types", "Unit tests", "Integration", "Lint", "Formatting", "Desktop build", "End-to-end tests",
    "Package audit", "Documentation", "Accessibility", "Database migration", "Performance"];
  const headRefName = "seq/checkout/preserve-original-cart-total-when-the-discount-expires-during-address-and-delivery-changes";
  setWorld({
    view: view({ headRefName, reviewDecision: "CHANGES_REQUESTED", mergeStateStatus: "BLOCKED",
      statusCheckRollup: checks.map((name, i) => run(name, i < 3 ? "PENDING" : "SUCCESS", i + 1)) }),
    graphql: discussion,
  });
  await showing("9 of 12 passed");
  const row = page.locator(".threadRow .rowMeta").filter({ hasText: "#42" }).first();
  await row.waitFor();
  assert.ok(await row.locator("svg path").evaluateAll((paths, d) => paths.some((p) => p.getAttribute("d") === d), glyph));
  const people = await panel.locator(".prPeople").innerText();
  for (const reviewer of reviewers) assert.ok(people.includes(reviewer));
  for (const theme of ["light", "dark"]) {
    await setTheme(theme);
    await panel.evaluate((el) => el.scrollTop = 0);
    assert.ok(await panel.locator(".prMeta").evaluate((meta) => {
      const head = meta.querySelector(".truncate");
      const base = meta.querySelector(".prBase .mono");
      const counts = meta.querySelector(".stats");
      return head.scrollWidth > head.clientWidth && getComputedStyle(head).textOverflow === "ellipsis" &&
        base.scrollWidth <= base.clientWidth && base.offsetTop === counts.offsetTop && meta.scrollWidth <= meta.clientWidth;
    }));
    await shot(`long-checks-${theme}`);
    await panel.evaluate((el) => el.scrollTop = el.scrollHeight);
    await shot(`long-reviews-bottom-${theme}`);
  }
  await panel.evaluate((el) => el.scrollTop = 0);

  // Merging in the app: the engine holds each merge; the panel draws what it says.
  const word = (text) => panel.locator(".prState b", { hasText: text }).waitFor({ timeout: 20000 });
  const confirm = async () => {
    await panel.getByRole("button", { name: "Merge", exact: true }).click();
    await panel.getByRole("group", { name: "Confirm merge" }).waitFor();
  };
  const merge = () => panel.getByRole("group", { name: "Confirm merge" }).getByRole("button", { name: "Merge", exact: true }).click();
  for (const theme of ["light", "dark"]) {
    const i = theme === "light" ? 0 : 1;
    await setTheme(theme);
    await panel.evaluate((el) => el.scrollTop = 0);
    setWorld({ view: view({ headRefOid: sha(10 + i) }), graphql: null });
    await showing("Details could not be read");
    assert.ok(await panel.getByRole("button", { name: "Merge", exact: true }).isDisabled());
    await shot(`details-error-${theme}`);

    // A repository that deletes merged branches: the question states that policy, with no switch.
    setWorld({ view: view({ headRefOid: sha(50 + i) }), graphql: { data: { repository: {
      ...graphql().data.repository, deleteBranchOnMerge: true } } } });
    await showing("Ready to merge");
    await confirm();
    await panel.getByText("This repository deletes the branch after merge.").waitFor();
    assert.equal(await panel.getByRole("switch", { name: "Delete the branch on GitHub" }).count(), 0);
    await page.waitForTimeout(250);
    await shot(`confirming-policy-${theme}`);
    await panel.getByRole("button", { name: "Cancel", exact: true }).click();

    // A required merge queue: gh would refuse --delete-branch, so the question offers no switch.
    // Both pushes say Ready to merge. Wait for the new diff count before confirming this head.
    setWorld({ view: view({ headRefOid: sha(20 + i), additions: 129 }), merge_queue: true, merge_wait: 4 });
    await showing("+129");
    await word("Ready to merge");
    await confirm();
    assert.equal(await panel.getByRole("switch", { name: "Delete the branch on GitHub" }).count(), 0);
    await merge();
    await word("Merging");
    await page.waitForTimeout(300);
    await shot(`merging-${theme}`);
    await word("Queued");
    await page.waitForTimeout(300);
    await shot(`queued-${theme}`);

    // The repository leaves the branch to the person: the switch starts off, and this one turns it on.
    setWorld({ view: view({ headRefOid: sha(30 + i) }), merge: 'GraphQL: Required status check "e2e" is expected. (mergePullRequest)' });
    await showing("Ready to merge");
    await confirm();
    const drop = panel.getByRole("switch", { name: "Delete the branch on GitHub" });
    assert.equal(await drop.getAttribute("aria-checked"), "false");
    await page.waitForTimeout(250);
    await shot(`confirming-${theme}`);
    await drop.click();
    await merge();
    await word("Merge refused");
    await page.waitForTimeout(300);
    await shot(`refused-${theme}`);

    // A repository that allows squash and rebase: the question offers both, starting at its default.
    setWorld({ view: view({ headRefOid: sha(60 + i) }), graphql: { data: { repository: {
      ...graphql().data.repository, rebaseMergeAllowed: true } } } });
    await showing("Ready to merge");
    await confirm();
    const methods = panel.getByRole("radiogroup", { name: "Merge method" });
    assert.equal(await methods.getByRole("radio", { name: "Squash" }).getAttribute("aria-checked"), "true");
    await methods.getByRole("radio", { name: "Rebase" }).click();
    await panel.getByText("rebased onto it", { exact: false }).waitFor();
    await page.waitForTimeout(250);
    await shot(`methods-${theme}`);
    await panel.getByRole("button", { name: "Cancel", exact: true }).click();

    // GitHub took a merge but could not be read to confirm it, and then only its status comes back: neither is a good
    // read, so the merge stays unconfirmed, with Refresh.
    const held = view({ headRefOid: sha(70 + i), additions: 130 });
    setWorld({ view: held, merge_queue: true, merge_wait: 4 });
    await showing("+130");
    await word("Ready to merge");
    await confirm();
    await merge();
    await word("Merging");
    setWorld({ view: held, merge_queue: true, auth: false });
    await panel.getByText("GitHub did not answer the merge. Refresh to check.").or(
      panel.locator(".prState b", { hasText: "Merge status unknown" })).first().waitFor({ timeout: 20000 });
    setWorld({ view: held, merge_queue: true, graphql: null });
    await reread();
    await word("Merge status unknown");
    await panel.getByText("Details could not be read").waitFor();
    await page.waitForTimeout(300);
    await shot(`unconfirmed-${theme}`);
  }

  // Watched: a failing check and a review comment go to the agent in one follow-up, and the panel says so.
  setWorld({
    view: view({ reviewDecision: "", statusCheckRollup: [run("build", "SUCCESS", 1), run("unit tests", "FAILURE", 2), run("lint", "SUCCESS", 3), run("e2e", "SUCCESS", 4)] }),
    graphql: graphql([thread(903, "src/cart/total.ts", 58, "tomas-ek", "Read the total before the coupon is dropped.")]),
  });
  await showing("Checks failing");
  await panel.getByRole("switch", { name: "Watch this PR and fix" }).click();
  await panel.getByText("Watching PR").waitFor();
  await panel.getByText(/^Asked the agent to fix .*and 1 review comment/).waitFor();
  for (const theme of ["light", "dark"]) {
    await setTheme(theme);
    await showing("Watching PR");
    await panel.locator(".prWatching").scrollIntoViewIfNeeded();
    await page.waitForTimeout(250);
    await shot(`watching-${theme}`);
  }

  // GitHub unreachable: nothing to merge, and the watch sends nothing.
  for (const theme of ["light", "dark"]) {
    await setTheme(theme);
    setWorld({ auth: false });
    await showing("GitHub could not be read");
    await shot(`unreachable-${theme}`);
  }
  await panel.getByRole("switch", { name: "Watch this PR and fix" }).click();

  // A merge made in the app lands.
  setWorld({ view: view({ headRefOid: sha(40) }) });
  await showing("Ready to merge");
  await confirm();
  await merge();
  await word("Merged");
  assert.equal(await panel.getByRole("button", { name: "Merge on GitHub" }).count(), 0);
  for (const theme of ["light", "dark"]) {
    await setTheme(theme);
    await page.waitForTimeout(300);
    await shot(`merged-${theme}`);
  }
  const { readFileSync } = await import("node:fs");
  const calls = readFileSync(ghWorld + ".log", "utf8").split(/\r?\n/);
  const merges = calls.filter((l) => l.startsWith("pr merge"));
  const branch = " --delete-branch --repo github.com/acme/shop";
  assert.deepEqual(merges, [[20, ""], [30, branch], [70, ""], [21, ""], [31, branch], [71, ""], [40, ""]]
    .map(([n, more]) => `pr merge ${URL} --squash --match-head-commit ${sha(n)}${more}`));
  writeFileSync(join(evidence, "gh-calls.txt"), calls.join("\n"));
  console.log("Verified the Pull request tool in", evidence);
} catch (err) {
  console.error(String(err));
  if (page && !page.isClosed()) await page.screenshot({ path: join(evidence, "failure.png") });
  throw err;
} finally {
  try {
    if (page && !page.isClosed()) await page.evaluate(() => setTimeout(() => window.close(), 350));
    await app?.close();
    await Promise.race([exited, new Promise((r) => setTimeout(r, 10000))]);
  } finally {
    child.stderr.destroy();
    if (child.exitCode === null) child.kill();
    rmSync(world, { recursive: true, force: true, maxRetries: 5, retryDelay: 400 });
  }
}
