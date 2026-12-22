// The phone page against the real host: a throwaway world with fake agents, the persistent engine, the built page in a
// phone-sized Chrome and the public relay between them. It needs the network, so it is run by hand, not in CI:
//   node scripts/remote-web.mjs && cargo build -p seq-bridge && node desktop/test/go_capture.mjs
// Images land in target/proof/go/. Look at every one, light and dark.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { createInterface } from "node:readline";
import { tmpdir } from "node:os";
import { delimiter, dirname, extname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import electron from "electron";
import { chromium } from "playwright-core";
// product-copy: begin
import { makeWorld } from "../../.claude/skills/verify-nova/verify-nova.mjs";
// product-copy: end
const root = fileURLToPath(new URL("../../", import.meta.url));
const { attachOrSpawn, stop } = createRequire(import.meta.url)("../host.cjs");
const world = realpathSync(mkdtempSync(join(tmpdir(), "go-")));
const shots = join(root, "target/proof/go");
mkdirSync(shots, { recursive: true });
const reply = join(world, "reply.md");
writeFileSync(reply, "The header now stays put when the page scrolls.\n\n- `site/header.css` pins it and keeps its height\n- The tests cover a short page and a long one\n\n```css\n.header { position: sticky; top: 0; }\n```\n");
const env = makeWorld({ world, evidence: join(world, "proof") }, { env: ["FAKE_REPLY_MS=40"], reply }, fileURLToPath(import.meta.url));
const git = execFileSync(process.platform === "win32" ? "where.exe" : "which", ["git"], { encoding: "utf8" }).split(/\r?\n/)[0];
env.PATH += delimiter + dirname(git);
env.GIT_CONFIG_NOSYSTEM = "1";
env.GIT_CONFIG_GLOBAL = process.platform === "win32" ? "NUL" : "/dev/null";
const project = join(world, "Studio");
const g = (...a) => execFileSync(git, ["-C", project, "-c", "user.name=Studio", "-c", "user.email=studio@example.invalid", ...a]);
writeFileSync(join(project, "header.css"), ".header { height: 64px; }\n");
g("init", "-q", "-b", "main");
g("add", "header.css");
g("commit", "-qm", "Start");
// What the agents changed since, for the diff.
writeFileSync(join(project, "header.css"), ".header {\n  position: sticky;\n  top: 0;\n  height: 64px;\n}\n");
writeFileSync(join(project, "header.test.js"), "test(\"a short page keeps its header\", async () => {\n  await open(\"/short\");\n  expect(header().top).toBe(0);\n});\n");

const exe = join(root, "target/debug/seq-bridge" + (process.platform === "win32" ? ".exe" : ""));
const socket = await attachOrSpawn(exe, env);
let ids = 0;
const open = new Map();
socket.on("message", (bytes) => {
  const m = JSON.parse(bytes);
  const c = open.get(m.id);
  if (!c) return;
  open.delete(m.id);
  m.error ? c[1](new Error(m.error.message)) : c[0](m.result);
});
const desk = (method, params = {}) => new Promise((ok, no) => {
  open.set(++ids, [ok, no]);
  socket.send(JSON.stringify({ jsonrpc: "2.0", id: ids, method, params }));
});
const type = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm", ".svg": "image/svg+xml", ".woff2": "font/woff2", ".webmanifest": "application/manifest+json" };
const server = createServer((req, res) => {
  const path = new URL(req.url, "http://x").pathname.replace(/\/$/, "/index.html");
  try {
    res.setHeader("content-type", type[extname(path)] ?? "application/octet-stream");
    res.end(readFileSync(join(root, "target/phone-page", path)));
  } catch {
    res.writeHead(404).end();
  }
}).listen(0, "127.0.0.1");
await new Promise((up) => server.once("listening", up));
const at = "http://127.0.0.1:" + server.address().port + "/";
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
let browser;
let desktop;
const errors = [];
const times = {};
try {
  await desk("account", { provider: "claude", label: "Studio", model: "default" });
  let list;
  for (let i = 0; i < 100 && !list?.configured.includes("claude"); i++) {
    list = await desk("models");
    await wait(200);
  }
  const claude = list.providers.find((p) => p.id === "claude");
  const pick = { provider: "claude", model: claude.models[0].id };
  const start = (text, extra = {}) => desk("send", { project, machine: "local", worktree: false, provider: pick.provider, model: pick.model, effort: "medium", text, ...extra });
  await start("Keep the header in place while the page scrolls", { permission_mode: "default" });
  for (const text of ["Write the release notes for this week", "Find why the search is slow", "Tidy the settings page",
    "Add a dark theme to the docs", "Check the checkout form on a small screen"]) await start(text);
  await desk("project", { name: "Studio", path: project }).catch(() => {});
  assert.equal((await desk("phone.status")).on, false, "phone access starts off");

  // The desktop window on the same host: Settings > Phone and computers, whose own link the phone opens.
  const app = spawn(electron, ["--remote-debugging-address=127.0.0.1", "--remote-debugging-port=0", ".", "--persist"],
    { cwd: join(root, "desktop"), env, windowsHide: true, stdio: ["ignore", "ignore", "pipe"] });
  desktop = app;
  const endpoint = await new Promise((ok, no) => {
    setTimeout(() => no(Error("No desktop window")), 20_000).unref();
    createInterface({ input: app.stderr }).on("line", (line) => {
      const m = /DevTools listening on (ws:\/\/\S+)/.exec(line);
      if (m) ok(m[1]);
    });
  });
  const context = (await chromium.connectOverCDP(endpoint)).contexts()[0];
  const win = context.pages()[0] ?? await context.waitForEvent("page");
  await win.waitForSelector("textarea");
  await win.getByTitle("Settings", { exact: true }).click();
  await win.locator(".sheet nav").getByRole("button", { name: "Phone and computers", exact: true }).click();
  const shootWin = async (name) => {
    for (const theme of ["light", "dark"]) {
      await win.evaluate((t) => (document.documentElement.dataset.theme = t), theme);
      await wait(300);
      await win.screenshot({ path: join(shots, `${name}-${theme}.png`) });
    }
  };
  await win.getByRole("button", { name: "Add a device" }).waitFor();
  await shootWin("0-settings");
  await win.getByRole("button", { name: "Add a device" }).click();
  await win.locator(".qrTile").waitFor({ timeout: 15_000 });
  await shootWin("0-settings-code");
  const url = (await desk("phone.status")).code.link;
  assert.match(url, /^https:\/\/[^#]+#\S+$/);

  browser = await chromium.launch({ executablePath: process.env.CHROME || chromium.executablePath(), headless: true });
  const phone = await browser.newContext({ viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true, colorScheme: "light",
    userAgent: "Mozilla/5.0 (iPhone; CPU iPhone OS 19_0 like Mac OS X) AppleWebKit/605.1.15 Mobile/15E148" });
  const page = await phone.newPage();
  page.on("pageerror", (e) => errors.push(String(e)));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  const shoot = async (name) => {
    for (const colorScheme of ["light", "dark"]) {
      await page.emulateMedia({ colorScheme });
      await wait(250);
      await page.screenshot({ path: join(shots, `${name}-${colorScheme}.png`) });
    }
    await page.emulateMedia({ colorScheme: "light" });
  };
  await page.goto(at);
  await page.getByRole("heading", { name: "Your threads, in your hand" }).waitFor();
  await shoot("1-welcome");

  const scan = async (link) => {
    await page.goto("about:blank");
    await page.goto(at + "#" + link.split("#")[1]);
    await page.getByRole("button", { name: "Digits match" }).waitFor({ timeout: 25_000 });
    let asked;
    for (let i = 0; i < 100 && !asked; i++) (([asked] = (await desk("phone.status")).pending), await wait(50));
    assert.equal((await page.locator(".hello b").innerText()).replace(" ", ""), asked.digits);
  };
  const paired = async (many) => {
    for (let i = 0; i < 100 && (await desk("phone.status")).devices.length !== many; i++) await wait(100);
    assert.equal((await desk("phone.status")).devices.length, many);
  };
  // Allowed there, then cancelled here: the computer keeps nothing.
  await scan(url);
  await shoot("1-digits");
  await shootWin("0-settings-allow");
  await win.getByRole("button", { name: "Allow" }).click();
  await paired(1);
  await page.getByRole("button", { name: "Cancel" }).click();
  await paired(0);
  await page.getByRole("heading", { name: "Your threads, in your hand" }).waitFor();

  await win.getByRole("button", { name: "Add a device" }).click();
  await win.locator(".qrTile").waitFor({ timeout: 15_000 });
  await scan((await desk("phone.status")).code.link);
  await win.getByRole("button", { name: "Allow" }).click();
  let from = Date.now();
  await page.getByRole("button", { name: "Digits match" }).click();
  await page.getByText("Keep header place").first().waitFor({ timeout: 25_000 });
  times.matchToThreads = Date.now() - from;
  assert.equal(new URL(page.url()).hash, "", "the code leaves the address");
  assert.equal((await desk("phone.status")).devices[0].name, "iPhone");
  await win.getByText("Connected now").waitFor();
  assert.equal(await win.locator(".qrTile").count(), 0, "a used code leaves the screen");
  await shootWin("0-settings-paired");
  await wait(800);
  await shoot("2-threads");

  from = Date.now();
  await page.getByText("Keep header place").first().click();
  await page.getByText("stays put when the page scrolls").first().waitFor({ timeout: 20_000 });
  times.openThread = Date.now() - from;
  await wait(600);
  await shoot("3-thread");
  await page.getByLabel("Message").fill("Add a test for a short page too");
  from = Date.now();
  await page.getByRole("button", { name: "Send" }).click();
  await page.getByText("Add a test for a short page too").first().waitFor();
  times.sendShown = Date.now() - from;
  await page.waitForFunction(() => (document.body.innerText.match(/stays put when the page scrolls/g) ?? []).length > 1, undefined, { timeout: 12_000 });
  times.replyStarted = Date.now() - from;
  await wait(1500);
  await shoot("4-replied");
  // A question the agent asks is answered from the phone.
  await page.getByLabel("Message").fill("approve the change and run it");
  await page.getByRole("button", { name: "Send" }).click();
  const allow = page.locator(".approval").getByRole("button", { name: "Approve" }).first();
  if (await allow.waitFor({ timeout: 8000 }).then(() => true, () => false)) {
    await wait(400);
    await shoot("5-question");
    await page.getByRole("button", { name: "Back" }).click();
    await page.getByRole("heading", { name: "1 needs you", level: 1 }).waitFor();
    await wait(500);
    await shoot("5-needs-you");
    // The moon that waits is a button of its own.
    await page.locator('.goRow[data-state="NeedsYou"]').click();
    await allow.click();
    await page.locator(".approval").waitFor({ state: "detached", timeout: 15_000 });
  } else assert.fail("the agent's question never reached the phone");
  await page.locator(".diffPill").click({ timeout: 15_000 });
  await page.getByText("header.test.js").waitFor();
  await wait(400);
  await shoot("5-changes");
  await page.getByRole("button", { name: "header.css" }).click();
  await page.locator('.hunks [data-kind="add"]').first().waitFor();
  await shoot("5-diff");
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Thread actions" }).click();
  await wait(500);
  await shoot("5-actions");
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Back" }).click();
  await page.getByRole("button", { name: "What should we build?" }).click();
  await page.getByLabel("What to do").fill("Make the empty state friendlier");
  await page.getByRole("button", { name: "Start" }).waitFor();
  await wait(800);
  await shoot("6-new");
  await page.getByRole("button", { name: "Start" }).click();
  await page.getByText("Make the empty state friendlier").first().waitFor({ timeout: 20_000 });
  await page.getByLabel("Message").waitFor();
  await page.getByRole("button", { name: "Back" }).click();
  await page.getByRole("button", { name: "Usage" }).click();
  await wait(1200);
  await shoot("7-usage");

  // Its key alone lets it back in, and a phone the person forgets is out at once.
  from = Date.now();
  await page.reload();
  await page.getByRole("button", { name: "Usage" }).or(page.getByRole("button", { name: "Back" })).first().waitFor({ timeout: 40_000 });
  times.comeBack = Date.now() - from;
  const { devices } = await desk("phone.status");
  await desk("phone.forget", { key: devices[0].key });
  await page.getByRole("heading", { name: "Not connected" }).waitFor({ timeout: 40_000 });
  await shoot("8-forgotten");
  assert.deepEqual(errors, []);
  console.log("phone page ok", JSON.stringify(times));
} catch (e) {
  const page = browser?.contexts()[0]?.pages()[0];
  await page?.screenshot({ path: join(shots, "failed.png") });
  console.error(errors.slice(0, 8).join("\n"), "\n", await page?.locator("body").innerText().catch(() => ""));
  console.error(await page?.evaluate(() => [innerHeight, visualViewport.height, document.documentElement.scrollHeight,
    ...[...document.querySelectorAll("html,body,#root,.go,.go > *")].map((e) => e.tagName + "." + e.className + " " + JSON.stringify(e.getBoundingClientRect()))].join("\n")));
  const { workbench } = await desk("home");
  for (const t of workbench.threads) {
    const d = await desk("detail", { thread: t.id });
    console.error(t.id, t.status, JSON.stringify(d.detail.seat), d.messages.map((m) => m.role + " " + m.kind + " " + String(m.body).slice(0, 160)).join("\n"));
  }
  throw e;
} finally {
  await browser?.close();
  desktop?.kill();
  server.close();
  await desk("phone.set", { on: false }).catch(() => {});
  socket.terminate();
  await stop(env).catch(() => {});
  await wait(500);
  try {
    rmSync(world, { recursive: true, force: true, maxRetries: 5, retryDelay: 300 });
  } catch (e) {
    console.error("left " + resolve(world) + ": " + e.code);
  }
}
