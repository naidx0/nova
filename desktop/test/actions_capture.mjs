// The Actions menu in the real app, light and dark: a coding thread in tests/fixtures/actions-project, its menu, a
// project command's first-run approval, a dev server that keeps running, tests that pass and a lint that fails, each
// in the Terminal beside the shell. An isolated world as capture.mjs makes (fake agent CLIs, a throwaway profile); the
// fixture's commands need nothing but Node. Shots land in target/proof/desktop/actions/shots/.
//
//   cargo build --locked -p seq-bridge -p sequence-daemon && npm run build --prefix desktop
//   cd desktop && node test/actions_capture.mjs
import { chromium } from "playwright-core";
import { spawn, execFileSync } from "node:child_process";
import { createInterface } from "node:readline";
import { once } from "node:events";
import { cpSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve, dirname, delimiter } from "node:path";
import { fileURLToPath } from "node:url";
import assert from "node:assert/strict";
import executablePath from "electron";
// product-copy: begin
import { makeWorld } from "../../.claude/skills/verify-nova/verify-nova.mjs";
// product-copy: end

const world = mkdtempSync(join(tmpdir(), "actions-")),
  evidence = resolve("../target/proof/desktop/actions");
const env = makeWorld({ world, evidence }, { env: [] }, fileURLToPath(import.meta.url));
// The fixture's scripts run through npm and Node; git for the project's branch.
const git = execFileSync(process.platform === "win32" ? "where.exe" : "which", ["git"], { encoding: "utf8" }).split(/\r?\n/)[0];
env.PATH += delimiter + dirname(process.execPath) + delimiter + dirname(git);
env.GIT_CONFIG_NOSYSTEM = "1";
env.GIT_CONFIG_GLOBAL = process.platform === "win32" ? "NUL" : "/dev/null";
env.HTTP_PROXY = env.HTTPS_PROXY = "http://127.0.0.1:1";
env.NO_PROXY = "localhost,127.0.0.1";
const project = join(world, "Shop");
cpSync(resolve("../tests/fixtures/actions-project"), project, { recursive: true });
execFileSync("git", ["init", "-q"], { cwd: project, env });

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
  page.setDefaultTimeout(15000);
  page.on("pageerror", (error) => console.error(error.message));
  const call = (method, params) => page.evaluate(([m, p]) => window.nova.call(m, p), [method, params]);
  const click = (t) => page.getByTitle(t, { exact: true }).first().click();
  const shot = (name) => page.screenshot({ path: join(evidence, "shots", name + ".png") });
  const setTheme = async (theme) => {
    await click("Account");
    await page.locator(".profileMenu").getByRole("button", { name: theme[0].toUpperCase() + theme.slice(1), exact: true }).click();
    await page.keyboard.press("Escape");
    await page.mouse.move(0, 0);
  };
  await page.waitForSelector("textarea");
  const { providers } = await call("models");
  const model = providers.find((p) => p.id === "claude").models[0].id;
  await call("project", { path: project, name: "Shop" });
  await call("account", { provider: "claude", label: "Shop", model });
  await call("send", { project, machine: "local", worktree: false, provider: "claude", model, effort: "medium", text: "Make the header stay put on scroll" });
  await click("Refresh");
  await page.locator(".threadRow .threadLink").first().click();
  const button = page.locator("header .actionsButton");
  await button.waitFor();
  const menu = page.locator(".actionsMenu");
  const openMenu = async () => {
    if (!(await menu.isVisible())) await button.click();
    await menu.locator(".item").first().waitFor();
  };
  // A row reads its name, then the command when the two differ.
  const row = (name) => menu.locator(".item").filter({ has: page.locator(".itemText > span:first-child", { hasText: new RegExp("^" + name + "$") }) });
  const runFromMenu = async (name) => {
    await openMenu();
    await row(name).click();
  };
  // What the project offers, its own first in each kind, in the engine's order.
  await openMenu();
  const names = await menu.locator(".item .itemText > span:first-child").allInnerTexts();
  assert.deepEqual(names, ["Prepare", "npm install", "npm run dev", "npm run test", "npm run build", "npm run lint", "Seed sample data"]);
  await page.keyboard.press("Escape");
  // The tests pass, the lint fails, the dev server keeps running: each in its own tab of the Terminal.
  const tab = (name) => page.locator(".runTabs [role=tab]", { hasText: name });
  await runFromMenu("npm run test");
  await page.locator(".runHead[data-state=succeeded]").waitFor({ timeout: 30000 });
  await runFromMenu("npm run lint");
  await page.locator(".runHead[data-state=failed]").waitFor({ timeout: 30000 });
  assert.match(await page.locator(".runHead .runState").innerText(), /Failed, exit 1/);
  await runFromMenu("npm run dev");
  await page.locator(".runHead[data-state=running]").waitFor();
  await page.locator(".runPane .xterm-rows").getByText("localhost:4173").waitFor({ timeout: 30000 });
  assert.equal(await page.locator(".runTabs [role=tab]").count(), 4, "Shell and one tab per action");
  // The project's own command waits for a yes, and shows in full first.
  for (const theme of ["light", "dark"]) {
    await setTheme(theme);
    await openMenu();
    await page.waitForTimeout(300);
    await shot("menu-" + theme);
    await row("Seed sample data").click();
    const approve = page.locator(".actionApprove");
    await approve.waitFor();
    assert.match(await approve.locator(".actionCommand").innerText(), /node tasks\.js seed/);
    await page.waitForTimeout(250);
    await shot("approve-" + theme);
    await approve.getByRole("button", { name: "Cancel", exact: true }).click();
    await tab("npm run dev").click();
    await page.waitForTimeout(250);
    // Nothing but the run's own surface under its output: the terminal fills its pane to the bottom edge.
    const pane = await page.locator(".runPane .terminalHost").boundingBox();
    // A token as the page resolves it: the terminal takes its colours from them (terminal.tsx colors()).
    const token = (name, prop) =>
      page.evaluate(([name, prop]) => {
        const probe = document.body.appendChild(document.createElement("div"));
        probe.style[prop] = "var(" + name + ")";
        const value = getComputedStyle(probe)[prop];
        probe.remove();
        return value;
      }, [name, prop]);
    const under = await page.evaluate(([x, y]) => getComputedStyle(document.elementFromPoint(x, y)).backgroundColor, [
      pane.x + pane.width / 2,
      pane.y + pane.height - 4,
    ]);
    assert.equal(under, await token("--bg", "backgroundColor"), "the bottom of a run's pane wears the terminal's own background");
    await shot("running-" + theme);
    await tab("npm run lint").click();
    await page.waitForTimeout(250);
    // A tool's red reads on either theme: it is the theme's own deletion red, not xterm's stock dark red.
    const red = await page.locator(".runPane .xterm-rows span.xterm-fg-1").first().evaluate((el) => getComputedStyle(el).color);
    assert.equal(red, await token("--del-text", "color"), "a run's red output wears --del-text");
    await shot("failed-" + theme);
    await tab("npm run test").click();
    await page.waitForTimeout(250);
    await shot("passed-" + theme);
  }
  // Approved once, the project's command runs; Stop ends the dev server.
  await runFromMenu("Seed sample data");
  await page.locator(".actionApprove").getByRole("button", { name: "Run", exact: true }).click();
  await page.locator(".runHead[data-state=succeeded]", { hasText: "Seed sample data" }).waitFor({ timeout: 30000 });
  await tab("npm run dev").click();
  await page.locator(".runHead").getByRole("button", { name: "Stop", exact: true }).click();
  await page.locator(".runHead[data-state=stopped]").waitFor();
  console.log("Verified the Actions menu in", evidence);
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
