import assert from "node:assert/strict";
import { mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test, type TestContext } from "node:test";
import { fileURLToPath } from "node:url";
import { _electron, type ElectronApplication, type Page } from "playwright-core";
import react from "@vitejs/plugin-react";
import { build } from "vite";
import type { LimitHold } from "../src/api";
import type { LimitTest } from "./limit_hold_fixture";

declare global {
  interface Window {
    limitTest: LimitTest;
  }
}

const world = realpathSync(mkdtempSync(join(tmpdir(), "thread-limit-test-")));
const executablePath = createRequire(import.meta.url)("electron") as string;
const armed = { id: 30, provider: "claude", resets_at_ms: Date.now() + 3_600_000, armed: true, waiting: false };
const disarmed = { ...armed, armed: false };
const live = { ...armed, waiting: true };

before(async () => {
  await build({
    configFile: false,
    plugins: [react()],
    define: { "process.env.NODE_ENV": JSON.stringify("production") },
    logLevel: "error",
    build: {
      outDir: world,
      emptyOutDir: false,
      target: "esnext",
      lib: {
        entry: fileURLToPath(new URL("./limit_hold_fixture.tsx", import.meta.url)),
        name: "LimitFixture",
        formats: ["iife"],
        fileName: () => "fixture.js",
      },
    },
  });
  writeFileSync(join(world, "index.html"), '<div id="root"></div><script src="./fixture.js"></script>');
  writeFileSync(join(world, "main.cjs"), `
    const { app, BrowserWindow } = require("electron");
    const { join } = require("node:path");
    app.setPath("userData", join(__dirname, "profile"));
    app.whenReady().then(() => {
      const window = new BrowserWindow({ show: false });
      return window.loadFile(join(__dirname, "index.html"));
    });
  `);
});
after(() => rmSync(world, { recursive: true, force: true }));

async function openLimit(t: TestContext) {
  const app: ElectronApplication = await _electron.launch({
    executablePath,
    args: ["--disable-background-networking", "--no-proxy-server", join(world, "main.cjs")],
  });
  t.after(() => app.close());
  const page: Page = await app.firstWindow();
  page.on("pageerror", (error) => t.diagnostic(error.message));
  // A cold window keeps Playwright's default bound, as launch and firstWindow do. Its first locator compiles
  // Playwright's script in a second world, which took a loaded Windows runner past 3 s (#454, #457).
  await page.waitForFunction(() => !!window.limitTest);
  await page.locator("#root").waitFor({ state: "attached" });
  page.setDefaultTimeout(3_000);
  return {
    page,
    show: (thread: string, hold?: LimitHold) => page.evaluate(({ thread, hold }) => window.limitTest.show(thread, hold), { thread, hold }),
    async acknowledge(hold: LimitHold | null, refreshes = 1) {
      await page.evaluate((hold) => window.limitTest.acknowledge(hold), hold);
      await page.waitForFunction((count) => window.limitTest.refreshes() === count, refreshes);
    },
    auto: page.getByRole("button", { name: "Auto-resume on reset" }),
    card: page.getByRole("status"),
  };
}

test("disarming a scheduled resume renders the acknowledged hold while detail is still stale", async (t) => {
  const { show, acknowledge, auto, page } = await openLimit(t);
  await show("11", armed);
  assert.equal(await auto.getAttribute("aria-pressed"), "true");
  await auto.click();
  assert.deepEqual(await page.evaluate(() => window.limitTest.submitted()), [
    { method: "thread_auto_resume", params: { thread_id: 11, on: false } },
  ]);

  await acknowledge(disarmed);
  await page.getByText("Paused at limit").waitFor();
  await show("11", armed);
  assert.equal(await auto.getAttribute("aria-pressed"), "false");

  await show("11", disarmed);
  assert.equal(await auto.getAttribute("aria-pressed"), "false");
  await show("11", armed);
  assert.equal(await auto.getAttribute("aria-pressed"), "true", "a later detail update is authoritative");
});

test("cancelling a live pause removes the card on a null acknowledgement and keeps it gone on a stale read", async (t) => {
  const { show, acknowledge, auto, card, page } = await openLimit(t);
  await show("11", live);
  await page.getByRole("button", { name: "Dismiss" }).click();
  assert.equal(await card.getAttribute("aria-label"), "Claude auto-resume");
  await page.getByRole("button", { name: "Cancel" }).click();
  await acknowledge(null);
  await card.waitFor({ state: "detached" });
  await show("11", live);
  assert.equal(await card.count(), 0);

  await show("11");
  await show("11", live);
  assert.equal(await auto.getAttribute("aria-pressed"), "true", "a new pause can appear after detail clears the old one");
});

test("an acknowledged hold belongs to one visit to one thread and limit", async (t) => {
  const { show, acknowledge, auto, card } = await openLimit(t);
  await show("11", live);
  await auto.click();
  await acknowledge(null);
  await card.waitFor({ state: "detached" });

  await show("12", live);
  assert.equal(await auto.getAttribute("aria-pressed"), "true", "the same limit on another thread is visible");
  await show("11", live);
  assert.equal(await auto.getAttribute("aria-pressed"), "true", "returning starts from the current detail");
  await auto.click();
  const next = { ...live, id: 31, resets_at_ms: live.resets_at_ms + 60_000 };
  await show("11", next);
  assert.equal(await auto.isEnabled(), true, "the new limit can be acted on while the old action is in flight");
  await acknowledge(null, 2);
  assert.equal(await auto.getAttribute("aria-pressed"), "true", "the late reply belongs to the previous limit");
});

test("a new pause can use the same provider and reset without an empty detail snapshot", async (t) => {
  const { show, acknowledge, auto, card } = await openLimit(t);
  await show("11", live);
  await auto.click();
  await acknowledge(null);
  await card.waitFor({ state: "detached" });
  await show("11", live);
  assert.equal(await card.count(), 0, "a stale read of the cancelled pause stays hidden");

  const next = { ...live, id: 31 };
  await show("11", next);
  assert.equal(await card.count(), 1, "the new occurrence is visible immediately");
  assert.equal(await auto.getAttribute("aria-pressed"), "true");
});

test("a rejected hold action reports only on the visit that submitted it", async (t) => {
  const { show, auto, page } = await openLimit(t);
  await show("11", armed);
  await auto.click();
  await show("12", armed);
  await show("11", armed);
  assert.deepEqual(await page.evaluate(() => window.limitTest.reject("Earlier request failed")), []);

  await auto.click();
  assert.deepEqual(await page.evaluate(() => window.limitTest.reject("Current request failed")), ["Current request failed"]);
});
