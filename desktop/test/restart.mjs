// Restarts the desktop on one throwaway profile: what a person set survives the restart, a second profile starts
// clean, the browser's own files stay in the profile folder, and the engine is gone before the app finishes quitting.
// Usage: node test/restart.mjs
import { chromium } from "playwright-core";
import { spawn, execFileSync } from "node:child_process";
import { createInterface } from "node:readline";
import { once } from "node:events";
import { mkdtempSync, mkdirSync, existsSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import assert from "node:assert/strict";
import executablePath from "electron";
// product-copy: begin
import { makeWorld } from "../../.claude/skills/verify-nova/verify-nova.mjs";
// product-copy: end
import { engines } from "./memory.mjs";

const evidence = resolve("../target/proof/desktop-restart");
mkdirSync(evidence, { recursive: true });

async function session(env, steps) {
  const child = spawn(executablePath, ["--remote-debugging-address=127.0.0.1", "--remote-debugging-port=0", "."], {
    env,
    windowsHide: true,
    stdio: ["ignore", "ignore", "pipe"],
  });
  const exited = once(child, "exit");
  try {
    const url = await new Promise((ok, fail) => {
      const timer = setTimeout(() => fail(Error("No browser endpoint")), 20000);
      createInterface({ input: child.stderr }).on("line", (line) => {
        const m = line.match(/DevTools listening on (ws:\/\/\S+)/);
        if (m) clearTimeout(timer), ok(m[1]);
      });
    });
    const app = await chromium.connectOverCDP(url);
    const context = app.contexts()[0];
    const page = context.pages()[0] || (await context.waitForEvent("page"));
    page.setDefaultTimeout(12000);
    await page.waitForSelector("textarea");
    const [engine, ...more] = engines(child.pid);
    assert.ok(engine && !more.length, "the app runs one engine");
    try {
      await steps(page, engine);
      await page.evaluate(() => setTimeout(() => window.close(), 300));
      await app.close();
      const [code] = await Promise.race([exited, new Promise((_, fail) => setTimeout(() => fail(Error("The app did not quit")), 15000))]);
      // An engine that outlives the app keeps the instance lock on Windows, and the next launch fails.
      assert.equal(alive(engine), false, "the engine exits before the app does");
      assert.equal(code, 0, "the app quits cleanly");
    } finally {
      if (alive(engine)) process.kill(engine);
    }
  } finally {
    if (child.exitCode === null) child.kill();
  }
}
const world = (name) => {
  const dir = mkdtempSync(join(tmpdir(), name + "-"));
  return [dir, makeWorld({ world: dir, evidence }, { env: [] }, fileURLToPath(import.meta.url))];
};
const alive = (pid) => {
  try {
    return process.kill(pid, 0);
  } catch {
    return false;
  }
};
// Suspend a process: it stays alive but does nothing, like an engine stuck in a call.
const freeze = (pid) =>
  process.platform === "win32"
    ? execFileSync("powershell.exe", [
        "-NoProfile",
        "-Command",
        "Add-Type -Name P -Namespace Q -MemberDefinition '[DllImport(\"ntdll.dll\")] public static extern int NtSuspendProcess(IntPtr h); [DllImport(\"kernel32.dll\")] public static extern IntPtr OpenProcess(int a, bool i, int p);'; " +
          "if ([Q.P]::NtSuspendProcess([Q.P]::OpenProcess(0x0800, $false, " + pid + "))) { exit 1 }",
      ])
    : process.kill(pid, "SIGSTOP");
const width = (page) => page.locator(".sidebar").evaluate((el) => el.getBoundingClientRect().width);
const theme = (page) => page.locator("html").getAttribute("data-theme");

const [first, env] = world("restart");
const [second, fresh] = world("fresh");
try {
  await session(env, async (page) => {
    assert.equal(await width(page), 304);
    await page.getByTitle("Account", { exact: true }).click();
    await page.locator(".profileMenu").getByRole("button", { name: "Dark", exact: true }).click();
    await page.keyboard.press("Escape");
    await page.getByRole("separator", { name: "Sidebar width" }).press("ArrowRight");
    assert.equal(await width(page), 360);
    assert.equal(await theme(page), "dark");
    await page.waitForTimeout(500);
  });
  await session(env, async (page) => {
    await page.waitForFunction(() => document.documentElement.dataset.theme === "dark");
    assert.equal(await width(page), 360, "the sidebar keeps its width");
  });
  await session(fresh, async (page) => {
    assert.equal(await width(page), 304, "another profile starts from the defaults");
  });
  // A hung engine at quit: it never reads the closed pipe, so only the fallback kill ends it, and the app waits.
  await session(fresh, async (page, engine) => freeze(engine));
  // The browser's own files live in the profile. Windows ignores a test's APPDATA for them: without the profile's
  // redirect they would land in the person's real per-user folder.
  assert.ok(existsSync(join(first, "electron", "Local Storage")));
  console.log("Verified restart on one profile, a clean second profile and an engine gone before each quit");
} finally {
  for (const dir of [first, second]) rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
}
