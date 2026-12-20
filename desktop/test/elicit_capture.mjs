// A connector's server asks a question in the middle of a tool call (MCP elicitation), in the real app, light and dark:
// the fake Claude calls the connector's `ask` tool through `seqd connector-run`, the server asks "Which project?", and
// the thread shows the question card naming the connector; the answer goes back and the tool finishes with it. An
// isolated world as capture.mjs makes (fake agent CLIs, a throwaway profile); the server is the repo's fake
// (tests/fixtures/fake-mcp/server.mjs) over stdio. Shots land in target/proof/desktop/elicit/shots/.
//
//   cargo build --locked -p seq-bridge -p sequence-daemon && npm run build --prefix desktop
//   cd desktop && node test/elicit_capture.mjs
import { chromium } from "playwright-core";
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { once } from "node:events";
import { mkdtempSync, mkdirSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve, dirname, delimiter } from "node:path";
import { fileURLToPath } from "node:url";
import assert from "node:assert/strict";
import executablePath from "electron";
// product-copy: begin
import { makeWorld } from "../../.claude/skills/verify-nova/verify-nova.mjs";
// product-copy: end

const world = realpathSync(mkdtempSync(join(tmpdir(), "elicit-"))),
  evidence = resolve("../target/proof/desktop/elicit");
mkdirSync(join(evidence, "shots"), { recursive: true });
const env = makeWorld({ world, evidence }, { env: [] }, fileURLToPath(import.meta.url));
// The fake server runs on Node.
env.PATH += delimiter + dirname(process.execPath);
const fake = resolve("../tests/fixtures/fake-mcp/server.mjs");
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
  const ws = await new Promise((done, fail) => {
    const timer = setTimeout(() => fail(Error("No browser endpoint")), 20000);
    createInterface({ input: child.stderr }).on("line", (line) => {
      const match = line.match(/DevTools listening on (ws:\/\/127\.0\.0\.1:\d+\/\S+)/);
      if (match) {
        clearTimeout(timer);
        done(match[1]);
      }
    });
  });
  app = await chromium.connectOverCDP(ws);
  const context = app.contexts()[0];
  page = context.pages()[0] || (await context.waitForEvent("page", { timeout: 15000 }));
  page.setDefaultTimeout(20000);
  page.on("pageerror", (error) => console.error(error.message));
  const call = (method, params) => page.evaluate(([m, p]) => window.nova.call(m, p), [method, params]);
  const setTheme = (theme) => page.evaluate((t) => (document.documentElement.dataset.theme = t), theme);
  const both = async (name) => {
    for (const theme of ["light", "dark"]) {
      await setTheme(theme);
      await page.waitForTimeout(600);
      await page.screenshot({ path: join(evidence, "shots", name + "-" + theme + ".png") });
    }
  };
  await page.waitForSelector("textarea");
  const { providers } = await call("models");
  const model = providers.find((p) => p.id === "claude").models[0].id;
  await call("project", { path: project, name: "Studio" });
  await call("settings.save", { patch: { added: ["claude"] } });
  // The person's server, on for Claude, its tools allowed to write (the fake's `ask` has no read-only hint).
  const signal = join(world, "finish");
  const row = await call("mcp", { name: "Tracker", kind: "stdio", command: "node", args: [fake, "--capture", world] });
  await call("switch", { id: row.id, provider: "claude", enabled: true });
  await call("connector_set_scope", { id: row.id, scope: "write", on: true });
  await call("send", {
    project, machine: "local", worktree: false, provider: "claude", model, effort: "medium",
    text: "File the bug in the tracker\nMCPS " + row.server + " ask {}\nMCPS " + row.server + " ask {}",
  });
  await page.locator(".threadRow .threadLink").first().click();
  const card = page.locator(".approval");
  await card.getByText("Tracker: Which project?").waitFor({ timeout: 30000 });
  assert.equal(await card.locator("legend").innerText(), "Project");
  const pending = async () => (await call("home", {})).pending.map((q) => q.item.id);
  const [old] = await pending();
  assert.ok(old);
  await both("elicit-card");
  writeFileSync(signal, "");
  await card.waitFor({ state: "detached" });
  await page.getByText("Project no longer needed", { exact: false }).first().waitFor();
  assert.deepEqual(await pending(), []);
  await both("elicit-withdrawn");
  writeFileSync(signal + ".retry", "");
  await card.getByText("Tracker: Which project?").waitFor();
  const next = await pending();
  assert.equal(next.length, 1);
  assert.notEqual(next[0], old);
  await card.getByRole("textbox").fill("Atlas");
  await both("elicit-filled");
  await card.getByRole("button", { name: "Send answers" }).click();
  await card.waitFor({ state: "detached" });
  await page.getByText('elicited accept {"project":"Atlas"}', { exact: false }).first().waitFor({ timeout: 30000 });
  await page.locator(".working").waitFor({ state: "detached" });
  await both("elicit-answered");
  console.log("elicit capture: ok");
} finally {
  await app?.close().catch(() => {});
  child.kill();
  await exited;
  rmSync(world, { recursive: true, force: true, maxRetries: 5 });
}
