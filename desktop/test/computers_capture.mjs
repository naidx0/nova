// One computer opens another, for real: two throwaway worlds with fake agents, a persistent engine in each, the built
// app on the first and the encrypted link between them. The debug hosts use loopback and in-memory identities:
//   cargo build -p seq-bridge -p sequence-daemon && npm run build --prefix desktop && node desktop/test/computers_capture.mjs
// Images land in target/proof/computers/. Look at every one, light and dark.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { createInterface } from "node:readline";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import electron from "electron";
import { chromium } from "playwright-core";
// product-copy: begin
import { makeWorld } from "../../.claude/skills/verify-nova/verify-nova.mjs";
// product-copy: end
const root = fileURLToPath(new URL("../../", import.meta.url));
const { attachOrSpawn, stop } = createRequire(import.meta.url)("../host.cjs");
const shots = join(root, "target/proof/computers");
mkdirSync(shots, { recursive: true });
const exe = join(root, "target/debug/seq-bridge" + (process.platform === "win32" ? ".exe" : ""));
const book = realpathSync(mkdtempSync(join(tmpdir(), "computer-ports-")));
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

/** One computer: its world, its engine and a desktop call on it. */
async function computer(name) {
  const world = realpathSync(mkdtempSync(join(tmpdir(), "computers-")));
  const reply = join(world, "reply.md");
  writeFileSync(reply, `Done on ${name}.\n`);
  const env = makeWorld({ world, evidence: join(world, "proof") }, { env: ["FAKE_REPLY_MS=20"], reply }, fileURLToPath(import.meta.url));
  env.COMPUTERNAME = env.HOSTNAME = name;
  env.NOVA_CAPTURE_PORTS = book;
  env.SEQUENCE_ATTACHMENTS = join(world, "pictures");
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
  const project = join(world, "Studio");
  writeFileSync(join(project, "where.txt"), `This file is on ${name}.\n`);
  await desk("account", { provider: "claude", label: "Studio", model: "default" });
  let claude;
  for (let i = 0; i < 100 && !claude; i++) {
    const list = await desk("models");
    if (list.configured.includes("claude")) claude = list.providers.find((p) => p.id === "claude");
    else await wait(200);
  }
  const start = (text) => desk("send", { project, machine: "local", worktree: false, provider: "claude", model: claude.models[0].id, effort: "medium", text });
  return { name, world, env, socket, desk, project, start };
}
const [here, there, third] = [await computer("Aster"), await computer("Birch"), await computer("Cedar")];
const times = {};
const errors = [];
let app;
try {
  // The same thread numbers on both.
  const first = await here.start("Sort the photos on this computer");
  assert.equal(await there.start("Water the garden plan"), first);
  await there.start("Paint the garden shed");

  app = spawn(electron, ["--remote-debugging-address=127.0.0.1", "--remote-debugging-port=0", ".", "--persist"],
    { cwd: join(root, "desktop"), env: here.env, windowsHide: true, stdio: ["ignore", "ignore", "pipe"] });
  const endpoint = await new Promise((ok, no) => {
    setTimeout(() => no(Error("No desktop window")), 20_000).unref();
    createInterface({ input: app.stderr }).on("line", (line) => {
      const m = /DevTools listening on (ws:\/\/\S+)/.exec(line);
      if (m) ok(m[1]);
    });
  });
  const context = (await chromium.connectOverCDP(endpoint)).contexts()[0];
  const win = context.pages()[0] ?? await context.waitForEvent("page");
  const watch = (page) => page.on("pageerror", (e) => errors.push(String(e)));
  watch(win);
  const shoot = async (page, name) => {
    for (const theme of ["light", "dark"]) {
      await page.evaluate((t) => (document.documentElement.dataset.theme = t), theme);
      await wait(300);
      // Neither a displayed nor a pasted pairing code belongs in the evidence.
      const mask = [page.locator('.qrTile, input[name="value"]:not(:placeholder-shown)')];
      await page.screenshot({ mask, maskColor: "gray", path: join(shots, `${name}-${theme}.png`) });
    }
  };
  await win.waitForSelector("textarea");
  const settings = async () => {
    await win.getByTitle("Settings", { exact: true }).click();
    await win.locator(".sheet nav").getByRole("button", { name: "Phone and computers", exact: true }).click();
    await win.getByRole("button", { name: "Connect to a computer" }).waitFor();
  };
  await settings();
  await shoot(win, "1-settings");
  // This computer's own link, as the person on the other one would see it.
  await win.getByRole("button", { name: "Add a device" }).click();
  await win.locator(".qrTile").waitFor({ timeout: 15_000 });
  await shoot(win, "2-link");
  const field = win.getByLabel("Link from your other computer");
  await field.fill((await here.desk("phone.status")).code.link);
  await win.getByRole("button", { name: "Connect to a computer" }).click();
  await win.getByText("That link is for this computer").waitFor();
  await shoot(win, "3-own-link");

  const { code } = await there.desk("phone.code");
  await field.fill(code.link);
  let from = Date.now();
  await win.getByRole("button", { name: "Connect to a computer" }).click();
  await win.getByRole("button", { name: "Digits match" }).waitFor({ timeout: 40_000 });
  const request = (await there.desk("phone.status")).pending[0];
  assert.equal((await here.desk("computers.list")).joining.digits, request.digits);
  await shoot(win, "3-compare");
  await win.getByRole("button", { name: "Digits match" }).click();
  await there.desk("phone.answer", { key: request.key, yes: true });
  await win.getByRole("button", { name: "Open Birch" }).waitFor({ timeout: 40_000 });
  times.pair = Date.now() - from;
  await shoot(win, "4-known");
  const row = (await there.desk("phone.status")).devices[0];
  assert.deepEqual([row.name, row.role], ["Aster", "computer"]);

  // A third computer uses the link still on screen: the card names what else Allow opens. Not mine leaves both lists as they were.
  await third.desk("computers.add", { link: (await here.desk("phone.status")).code.link });
  await win.getByRole("button", { name: "Allow" }).waitFor({ timeout: 15_000 });
  await win.getByText("Allow also links it with your other computers").waitFor();
  await shoot(win, "4-allow");
  await win.getByRole("button", { name: "Not mine" }).click();
  await win.getByRole("button", { name: "Allow" }).waitFor({ state: "detached" });
  assert.equal((await here.desk("phone.status")).devices.length, 1);
  for (let i = 0; i < 50 && (await third.desk("phone.status")).listening; i++) await wait(100);
  const kept = await third.desk("phone.status");
  assert.deepEqual([kept.on, kept.listening, kept.devices.length], [false, false, 0]);

  const opened = context.waitForEvent("page");
  from = Date.now();
  await win.getByRole("button", { name: "Open Birch" }).click();
  let far = await opened;
  watch(far);
  await far.locator(".sidebar").getByText("garden").first().waitFor({ timeout: 40_000 });
  times.clickToThreads = Date.now() - from;
  assert.equal(await far.locator(".sidebar").getByText("photos").count(), 0, "none of this computer's threads");
  await wait(800);
  await shoot(far, "5-other");
  assert.equal(await far.evaluate(() => window.nova.computer), "Birch");
  await far.getByText("Threads on Birch", { exact: true }).waitFor();

  // A thread, a message to it, a terminal and a file there.
  await far.locator(".sidebar").getByText(/plan/i).first().click();
  await far.getByText("Done on Birch.").first().waitFor({ timeout: 20_000 });
  await far.locator("textarea").last().fill("And feed the birds");
  await far.keyboard.press("Enter");
  await far.waitForFunction(() => (document.body.innerText.match(/Done on Birch\./g) ?? []).length > 1, undefined, { timeout: 20_000 });
  await shoot(far, "6-thread");
  const rpc = (method, params) => far.evaluate(([m, p]) => window.nova.call(m, p), [method, params]);
  const seen = await rpc("read", { thread: first, name: "where.txt" });
  assert.match(seen.after, /This file is on Birch/);
  const typed = await far.evaluate(async (thread) => {
    let text = "";
    window.nova.listen(({ topic, payload }) => {
      if (topic === "terminal://data" && payload.id === "walk") {
        text += payload.data;
        if (payload.data.includes("\x1b[6n")) void window.nova.call("terminal.write", { id: "walk", data: "\x1b[1;1R" });
      }
    });
    await window.nova.call("terminal.open", { id: "walk", thread, cols: 80, rows: 24 });
    await new Promise((r) => setTimeout(r, 1500));
    const from = performance.now();
    await window.nova.call("terminal.write", { id: "walk", data: "echo typed-far-away\r" });
    while (!/typed-far-away[\s\S]*typed-far-away/.test(text)) {
      if (performance.now() - from > 10_000) throw Error("No terminal output: " + text);
      await new Promise((r) => setTimeout(r, 5));
    }
    const ms = performance.now() - from;
    await window.nova.call("terminal.close", { id: "walk" });
    return Math.round(ms);
  }, first);
  times.terminalEcho = typed;
  // A picture pasted here is saved there.
  const picture = await far.evaluate(() => {
    const bytes = new Uint8Array(1_500_000);
    bytes.set([137, 80, 78, 71, 13, 10, 26, 10]);
    return window.nova.saveImage(bytes);
  });
  assert.ok(resolve(picture).startsWith(resolve(there.env.SEQUENCE_ATTACHMENTS)) && statSync(picture).size === 1_500_000, picture);
  await far.getByTitle("Open project").click();
  await far.getByText("Open folder").click();
  await far.getByText("The folder picker shows this computer's folders").first().waitFor();
  await shoot(far, "7-folder-off");
  await far.getByTitle("Settings", { exact: true }).click();
  await far.locator(".sheet nav").getByRole("button", { name: "Computers & Mesh" }).waitFor();
  assert.equal(await far.locator(".sheet nav").getByRole("button", { name: "Phone and computers" }).count(), 0);
  await shoot(far, "8-its-settings");
  await far.keyboard.press("Escape");
  if (await far.locator(".sheet").count()) await far.getByTitle("Close settings").click();

  // Access goes off there: this window says so and its calls end. The window here goes on.
  await there.desk("phone.set", { on: false });
  await far.getByText(/not connected right now|lets no device connect|did not answer/).first().waitFor({ timeout: 40_000 });
  await far.locator(".sidebar").getByText("Not connected", { exact: true }).waitFor();
  await shoot(far, "9-away");
  await win.getByText("Not answering").waitFor({ timeout: 40_000 });
  await shoot(win, "10-not-answering");
  await win.getByTitle("Close settings").click();

  // On again, and opened from the palette.
  await there.desk("phone.set", { on: true });
  await win.keyboard.press("Control+k");
  await win.getByPlaceholder("Search threads, files and commands").fill("birch");
  await win.getByText("Open Birch").waitFor();
  await shoot(win, "11-palette");
  const again = far.isClosed() ? undefined : far.waitForEvent("close", { timeout: 3000 }).then(() => true, () => false);
  const next = context.waitForEvent("page", { timeout: 40_000 }).catch(() => undefined);
  await win.keyboard.press("Enter");
  // A refused window is replaced; one that is still trying comes back by itself.
  const reopened = await again;
  if (reopened) far = await next;
  await far.locator(".sidebar").getByText("garden").first().waitFor({ timeout: 40_000 });
  await far.waitForFunction(() => window.nova.call("home").then(() => true, () => false), undefined, { timeout: 40_000 });
  assert.equal(await far.getByText("Not connected", { exact: true }).count(), 0);
  if (!reopened) await far.getByText("Done on Birch.").first().waitFor({ timeout: 20_000 });
  await shoot(far, "11b-back");

  // Removed there: out at once.
  await there.desk("phone.forget", { key: row.key });
  await far.getByText(/does not know this one any more/).first().waitFor({ timeout: 40_000 });
  await shoot(far, "12-removed");
  await far.close();

  // Nothing of the other computer is in this one's files but its name and address.
  const files = [here.env.SEQUENCE_DATA, join(here.world, "electron")];
  let scanned = 0;
  while (files.length) {
    const at = files.pop();
    const s = statSync(at, { throwIfNoEntry: false });
    if (s?.isDirectory()) files.push(...readdirSync(at).map((f) => join(at, f)));
    else if (s) {
      try {
        const bytes = readFileSync(at);
        scanned++;
        for (const text of ["garden", "Done on Birch", "feed the birds"]) assert.ok(!bytes.includes(text), `${text} is in ${at}`);
      } catch (e) {
        if (e.code !== "EBUSY" && e.code !== "ENOENT" && e.code !== "EPERM") throw e;
      }
    }
  }
  assert.ok(scanned > 5);
  assert.deepEqual(errors, []);
  console.log("computers ok", JSON.stringify(times), "files read", scanned);
} catch (e) {
  console.error(errors.join("\n"));
  throw e;
} finally {
  app?.kill();
  for (const c of [here, there, third]) {
    c.socket.terminate();
    await stop(c.env).catch(() => {});
  }
  await wait(500);
  rmSync(book, { recursive: true, force: true });
  for (const c of [here, there, third])
    try {
      rmSync(c.world, { recursive: true, force: true, maxRetries: 5, retryDelay: 300 });
    } catch (e) {
      console.error("left " + resolve(c.world) + ": " + e.code);
    }
}
