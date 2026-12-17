import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test, type TestContext } from "node:test";
import { fileURLToPath } from "node:url";
import { _electron } from "playwright-core";
import { build } from "vite";

// product-copy: begin
const disconnected = "Engine disconnected. Restart Nova.";
const marks = { script: "nova:script", interactive: "nova:interactive", commit: "nova:commit", ready: "nova:ready" };
// product-copy: end
const desktop = fileURLToPath(new URL("../", import.meta.url));
const world = realpathSync(mkdtempSync(join(tmpdir(), "first-frame-")));
const executablePath = createRequire(import.meta.url)("electron") as string;
before(async () => {
  await build({ root: desktop, build: { outDir: world, emptyOutDir: false }, logLevel: "error" });
  // Hold the actual app module, independently of the engine replies. Only the built shell can respond.
  const assets = join(world, "assets");
  const entry = readdirSync(assets).find(f => f.endsWith(".js") &&
    readFileSync(join(assets, f), "utf8").includes("What should we build?"));
  assert.ok(entry);
  const path = join(assets, entry);
  writeFileSync(path, 'await new Promise(resolve => window.release = resolve);\n' + readFileSync(path, "utf8"));
  writeFileSync(join(world, "preload.cjs"), readFileSync(join(desktop, "preload.cjs"), "utf8") + `
    localStorage.setItem("sidebarWidth", "440");
    localStorage.setItem("appearance", JSON.stringify({ theme: process.argv.at(-1) }));
    requestAnimationFrame(() => document.documentElement.dataset.first = document.documentElement.dataset.theme);
  `);
  writeFileSync(join(world, "main.cjs"), `
    const { app, BrowserWindow, ipcMain } = require("electron");
    const { join } = require("node:path");
    const theme = process.argv.at(-1);
    app.setPath("userData", join(__dirname, theme));
    const engine = new Promise(resolve => global.startEngine = resolve);
    const sends = global.sends = [];
    ipcMain.handle("rpc", async (_, op, args) => {
      await engine;
      if (op === "home") return { projects: [{ path: "/studio", name: "Studio" }], workbench: { threads: [] },
        pilots: [], spaces: [], channels: [], pending: [] };
      if (op === "models") return { providers: [{ id: "claude", models: [{ id: "one", efforts: [] }] }], defaults: {} };
      if (op === "send") {
        sends.push(args.text);
        if (args.text === "first") return new Promise(resolve => global.finish = () => resolve("7"));
        throw Error("Test refusal");
      }
      if (op === "detail") return new Promise(() => {});
      if (op === "room.state") return { rooms: [], invites: [], notice: "Check invitation" };
      if (op === "files" || op === "remote_jobs") return [];
      if (op === "branch") return "main";
      if (op === "access") return null;
      if (op === "actions.list") return { runs: [], actions: [], folder: "/studio" };
      return {};
    });
    ipcMain.handle("update", (_, op) => op === "resume" && theme === "dark" ? { page: "Usage" } : null);
    ipcMain.handle("roomLink", () => theme === "dark" ? "sequence://join/abcd-efgh-ijkl-mnop" : undefined);
    ipcMain.handle("connectLink", () => {});
    ipcMain.handle("setBadge", () => {});
    ipcMain.handle("saveImage", () => "/studio/image.png");
    global.reads = 0;
    ipcMain.handle("clipboardImage", () => { global.reads++; return null; });
    app.whenReady().then(() => {
      const win = new BrowserWindow({ show: false, width: 1200, height: 800, webPreferences: {
        preload: join(__dirname, "preload.cjs"), additionalArguments: [theme] } });
      win.loadFile(join(__dirname, "index.html"));
      win.once("ready-to-show", () => win.show());
    });
  `);
});
after(() => rmSync(world, { recursive: true, force: true }));

async function open(t: TestContext, theme: string) {
  const app = await _electron.launch({ executablePath, args: ["--disable-background-networking", join(world, "main.cjs"), theme] });
  t.after(() => app.close());
  const page = await app.firstWindow();
  page.on("pageerror", e => t.diagnostic(e.stack || e.message));
  page.setDefaultTimeout(10000);
  await page.waitForFunction(() => typeof (window as any).release === "function");
  const box = page.locator(".composer textarea");
  assert.ok(await box.isVisible(), "New thread is usable while React and the engine are blocked");
  await page.waitForFunction(() => !!document.documentElement.dataset.first);
  assert.equal(await page.evaluate(() => document.documentElement.dataset.first), theme);
  assert.equal(await page.evaluate(n => performance.getEntriesByName(n).length, marks.commit), 0);
  const commit = async () => {
    await page.evaluate(() => (window as any).release());
    await page.waitForFunction(n => performance.getEntriesByName(n).length, marks.commit);
    assert.equal(await page.evaluate(() => document.documentElement.dataset.theme), theme);
  };
  return { app, page, box, commit };
}

test("the first light frame keeps the live input, selection, paste and IME through commit and sends once", async t => {
  const { app, page, box, commit } = await open(t, "light");
  const keyboard = page.keyboard;
  const node = await box.elementHandle();
  const bounds = await box.boundingBox();
  await keyboard.type("ab");
  await keyboard.press("ArrowLeft");
  await keyboard.insertText("🌿");
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Input.imeSetComposition", { text: "に", selectionStart: 1, selectionEnd: 1 });
  await commit();
  assert.ok(await node.evaluate(el => el === document.activeElement));
  assert.deepEqual(await box.boundingBox(), bounds);
  assert.equal(await box.evaluate(el => (el as HTMLTextAreaElement).selectionStart), 4);
  await cdp.send("Input.insertText", { text: "日" });
  await keyboard.type("c");
  assert.equal(await box.inputValue(), "a🌿日cb");
  await keyboard.press("Enter");
  await keyboard.press("Enter");
  await app.evaluate(() => (globalThis as any).startEngine());
  await page.getByText("Test refusal").waitFor();
  assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), ["a🌿日cb"]);
  assert.equal(await box.inputValue(), "a🌿日cb");
  for (const name of Object.values(marks))
    assert.equal(await page.evaluate(n => performance.getEntriesByName(n).length, name), 1);
});

test("dark first paint still consumes cold room links, resumes after update and reports loss", async t => {
  const { app, page, commit } = await open(t, "dark");
  await commit();
  await page.getByRole("dialog", { name: "Join room" }).waitFor();
  await page.locator("header").getByText("Command Center").waitFor();
  await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].webContents.send("offline"));
  await page.getByText(disconnected).waitFor();
});

test("paste before React retains attachments, refuses untrusted native reads and queues only one send", async t => {
  const { app, page, box, commit } = await open(t, "light");
  await box.evaluate(el => {
    const data = new DataTransfer();
    data.setData("text/plain", "test");
    el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true }));
    data.items.add(new File(["image"], "image.png", { type: "image/png" }));
    el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true }));
  });
  await page.keyboard.type("check");
  await page.keyboard.press("Enter");
  await page.keyboard.press("Enter");
  await commit();
  await page.locator(".draftImages img").waitFor();
  await app.evaluate(() => (globalThis as any).startEngine());
  await page.getByText("Test refusal").waitFor();
  assert.equal(await app.evaluate(() => (globalThis as any).reads), 0);
  assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), ["check\n@/studio/image.png"]);
});

test("an offline signal between first paint and commit reaches the toaster", async t => {
  const { app, page, commit } = await open(t, "light");
  await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].webContents.send("offline"));
  await commit();
  await page.getByText(disconnected).waitFor();
});

test("editing a queued draft cancels send and the first shortcut opens the palette", async t => {
  const { app, page, box, commit } = await open(t, "light");
  await page.keyboard.type("one");
  await page.keyboard.press("Enter");
  await page.keyboard.type(" more");
  await page.keyboard.press("Control+k");
  await commit();
  await page.locator("[cmdk-input]").waitFor();
  await page.keyboard.press("Escape");
  await app.evaluate(() => (globalThis as any).startEngine());
  await page.waitForFunction(n => performance.getEntriesByName(n).length, marks.ready);
  assert.equal(await box.inputValue(), "one more");
  assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), []);
});

test("a successful queued send leaves keystrokes typed while it was in flight", async t => {
  const { app, page, box, commit } = await open(t, "light");
  await page.keyboard.type("first");
  await page.getByTitle("Send", { exact: true }).click();
  await commit();
  await app.evaluate(() => (globalThis as any).startEngine());
  await page.waitForFunction(n => performance.getEntriesByName(n).length, marks.ready);
  await box.pressSequentially("next");
  await app.evaluate(() => (globalThis as any).finish());
  await page.getByPlaceholder("Send a follow-up…").waitFor();
  assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), ["first"]);
  assert.equal(await box.inputValue(), "next");
});
