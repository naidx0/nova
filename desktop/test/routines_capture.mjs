// The fake Claude ends a turn on a usage limit when its prompt says "USAGE LIMIT" (the run fails) and asks the person a
// question when it says "NARRATE ASK" (the run waits).
//
//   cargo build --locked -p seq-bridge -p sequence-daemon && npm run build --prefix desktop
//   cd desktop && node test/routines_capture.mjs
import { chromium } from "playwright-core";
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { once } from "node:events";
import { mkdirSync, mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import assert from "node:assert/strict";
import executablePath from "electron";
// product-copy: begin
import { makeWorld } from "../../.claude/skills/verify-nova/verify-nova.mjs";
// product-copy: end

const world = realpathSync(mkdtempSync(join(tmpdir(), "routines-"))),
  evidence = resolve("../target/proof/desktop/routines");
const env = makeWorld({ world, evidence }, { env: [] }, fileURLToPath(import.meta.url));
env.HTTP_PROXY = env.HTTPS_PROXY = "http://127.0.0.1:1";
env.NO_PROXY = "localhost,127.0.0.1";
const project = join(world, "Studio");
mkdirSync(project, { recursive: true });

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
  const btn = (scope, name) => scope.getByRole("button", { name, exact: true }).first().click();
  const shot = async (name) => {
    await page.mouse.move(0, 0);
    await page.waitForTimeout(600);
    await page.screenshot({ path: join(evidence, "shots", name + ".png") });
  };
  const setTheme = async (theme) => {
    await click("Account");
    await page.locator(".profileMenu").getByRole("button", { name: theme[0].toUpperCase() + theme.slice(1), exact: true }).click();
    await page.keyboard.press("Escape");
    assert.equal(await page.locator("html").getAttribute("data-theme"), theme);
  };
  await page.setViewportSize({ width: 1280, height: 860 });
  await page.waitForSelector("textarea");
  const { providers } = await call("models");
  const model = providers.find((p) => p.id === "claude").models[0].id;
  await call("project", { path: project, name: "Studio" });
  await call("account", { provider: "claude", label: "Studio", model });
  for (const [name, role] of [["Atlas", "Inbox keeper"], ["Juniper", "Build watcher"], ["Tide", "Release helper"]])
    await call("pilot", { draft: { name, role, agent: "claude", model } });
  await click("Refresh");
  await click("Customize");
  await btn(page.locator(".stationHead"), "Routines");
  const cards = page.locator(".routineStart .templateCard");
  await cards.first().waitFor();
  assert.deepEqual(await page.locator(".routineStart .templateCard b").allInnerTexts(), [
    "Triage my inbox", "Summarise yesterday's pull requests", "Fix failing checks on my pull requests",
    "Update dependencies", "Write standup notes",
  ]);
  for (const theme of ["light", "dark"]) {
    await setTheme(theme);
    await shot("empty-" + theme);
  }
  const editor = page.getByRole("dialog", { name: "New routine" });
  const openTemplate = async (name) => {
    await cards.filter({ hasText: name }).click();
    await editor.waitFor();
  };
  for (const theme of ["light", "dark"]) {
    await setTheme(theme);
    await openTemplate("Triage my inbox");
    assert.equal(await editor.getByLabel("Name").inputValue(), "Triage my inbox");
    assert.match(await editor.getByLabel("Instructions").inputValue(), /^Go through the email/);
    assert.equal(await editor.getByLabel("Time of day").inputValue(), "08:00");
    await editor.getByLabel("Time zone").selectOption("Europe/Lisbon");
    assert.equal(await editor.locator(".sheetStep > small.muted").filter({ hasText: "Every day at 08:00" }).innerText(), "Every day at 08:00, Lisbon time.");
    assert.equal(await editor.locator("[aria-label=Access] [aria-pressed=true]").innerText(), "Only look");
    assert.equal(await editor.locator("[aria-label='Missed runs'] [aria-pressed=true]").innerText(), "Run once when it wakes");
    await shot("editor-template-" + theme);
    await editor.evaluate((form) => form.scrollTo({ top: form.scrollHeight }));
    await shot("editor-schedule-" + theme);
    if (theme === "light") await btn(editor, "Cancel");
  }
  await editor.getByRole("radio", { name: "Atlas" }).click();
  await btn(editor, "Create routine");
  await editor.waitFor({ state: "detached" });
  const row = (title) => page.locator(".routineItem").filter({ has: page.locator(".routineMain b", { hasText: title }) });
  await row("Triage my inbox").waitFor();
  const make = async ({ template, pilot, name, words, access }) => {
    await btn(page.locator(".routines"), "New routine");
    await editor.waitFor();
    await editor.locator("[aria-label=Templates] button").filter({ hasText: template }).click();
    await editor.getByLabel("Name").fill(name);
    await editor.getByLabel("Instructions").fill(words);
    await editor.getByRole("radio", { name: pilot }).click();
    if (access) await btn(editor.locator("[aria-label=Access]"), access);
    await btn(editor, "Create routine");
    await editor.waitFor({ state: "detached" });
    await row(name).waitFor();
  };
  await make({
    template: "Blank", pilot: "Juniper", name: "Nightly build check",
    words: "Read the newest build log and report what failed. USAGE LIMIT",
  });
  await make({
    template: "Fix failing checks", pilot: "Tide", name: "Fix failing checks",
    words: "Find my open pull requests with failing checks and fix them. NARRATE ASK",
  });
  assert.match(await row("Fix failing checks").locator(".routineMeta").innerText(), /When a pull request's checks fail/);
  await btn(row("Nightly build check"), "Run now");
  await btn(row("Fix failing checks"), "Run now");
  await row("Nightly build check").locator(".routineState.Failed").waitFor({ timeout: 60000 });
  await row("Fix failing checks").locator(".routineState.NeedsYou").waitFor({ timeout: 60000 });
  assert.match(await row("Fix failing checks").locator(".routineAsk").innerText(), /Waits for you:\s+Which runtime should the brief assume\?/);
  assert.equal(await row("Triage my inbox").locator(".routineState").innerText(), "Not run yet");
  await row("Nightly build check").locator(".routineOpen").click();
  const history = row("Nightly build check").locator(".routineHistory li");
  await history.first().waitFor();
  assert.match(await history.first().innerText(), /Run now[\s\S]*Failed[\s\S]*This run failed\. Open the thread for details\./);
  // A failed run's explanation must stay readable at the minimum window width.
  await page.setViewportSize({ width: 940, height: 860 });
  const note = history.first().locator(".routineNote");
  assert.equal(await note.getAttribute("title"), null);
  assert.ok(await note.evaluate((el) => el.scrollWidth <= el.clientWidth), "the full failure reason fits");
  await page.setViewportSize({ width: 1280, height: 860 });
  for (const theme of ["light", "dark"]) {
    await setTheme(theme);
    await shot("list-" + theme);
  }
  const { rows } = await call("routines", {});
  const by = Object.fromEntries(rows.map((r) => [r.title, r]));
  assert.equal(by["Nightly build check"].runs[0].status, "failed");
  assert.equal(by["Nightly build check"].runs[0].trigger, "manual");
  assert.equal(by["Fix failing checks"].runs[0].status, "running");
  assert.ok(by["Fix failing checks"].needs_you);
  assert.equal(by["Triage my inbox"].routine.access, "read");
  assert.equal(by["Triage my inbox"].routine.at.tz, "Europe/Lisbon");
  assert.equal(by["Triage my inbox"].runs.length, 0);
  await btn(row("Fix failing checks").locator(".routineAsk"), "Decline");
  await row("Fix failing checks").locator(".routineAsk").waitFor({ state: "detached", timeout: 30000 });
  // A named zone and six days can be wider than the Pilot's details panel.
  const inbox = by["Triage my inbox"];
  await call("routine", {
    id: inbox.id,
    routine: {
      ...inbox.routine,
      at: { time: "08:00", weekdays: [1, 2, 3, 4, 5, 6], tz: "America/Argentina/Buenos_Aires" },
    },
  });
  await click("Refresh");
  await click("Workspace");
  await page.getByText("Atlas", { exact: true }).first().click();
  const details = page.locator(".inspector .toolRow").filter({ hasText: "Buenos Aires" });
  await details.waitFor();
  assert.ok(await details.evaluate((el) => el.scrollWidth <= el.clientWidth), "the schedule fits the inspector");
  console.log("Verified the Routines area in", evidence);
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
