// Customize > Connectors in the real app, light and dark: the Add server sheet (a command with a variable, an address
// with a header, Test connection's answer for each), the Import sheet over other apps' config files, and each server's
// state on its row (connected, off, an error with Retry, a sign-in). An isolated world as capture.mjs makes (fake agent
// CLIs, a throwaway profile); the MCP servers are the repo's fake (tests/fixtures/fake-mcp/server.mjs) over stdio and
// over HTTP on loopback. Shots land in target/proof/desktop/shots/.
//
//   cargo build --locked -p seq-bridge -p sequence-daemon && npm run build --prefix desktop
//   cd desktop && node test/connectors_capture.mjs
import { chromium } from "playwright-core";
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { once } from "node:events";
import { copyFileSync, realpathSync, mkdtempSync, mkdirSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve, dirname, delimiter } from "node:path";
import { fileURLToPath } from "node:url";
import assert from "node:assert/strict";
import executablePath from "electron";
// product-copy: begin
import { makeWorld } from "../../.claude/skills/verify-nova/verify-nova.mjs";
// product-copy: end

const world = realpathSync(mkdtempSync(join(tmpdir(), "connectors-"))),
  evidence = resolve("../target/proof/desktop");
mkdirSync(join(evidence, "shots"), { recursive: true });
const env = makeWorld({ world, evidence }, { env: [] }, fileURLToPath(import.meta.url));
// The fake servers run on Node.
env.PATH += delimiter + dirname(process.execPath);
const fake = join(world, "server.mjs").replaceAll("\\", "/");
copyFileSync(resolve("../tests/fixtures/fake-mcp/server.mjs"), fake);
const home = env.HOME;
const appdata = env.APPDATA || join(home, "Library", "Application Support");
// Other apps' config files: a token written in Claude Code's (copied into the credential store, never shown), a
// credential on a command line (shown only on Show command), Claude Desktop's servers, and VS Code's copy of a server
// Claude Desktop already lists.
const files = [fake, "--tools", "3"];
const writeTracker = (count) => writeFileSync(join(home, ".claude.json"), JSON.stringify({
  mcpServers: {
    calendar: { command: "calendar-mcp", args: ["--clientsecret", "example"] },
    tracker: { command: "node", args: [fake, "--tools", count], env: { TRACKER_TOKEN: "tok-planted-0000" } },
  },
}));
writeTracker("4");
mkdirSync(join(appdata, "Claude"), { recursive: true });
writeFileSync(join(appdata, "Claude", "claude_desktop_config.json"), JSON.stringify({
  mcpServers: { notes: { command: "node", args: files }, events: { type: "sse", url: "https://example.com/sse" } },
}));
mkdirSync(join(appdata, "Code", "User"), { recursive: true });
writeFileSync(join(appdata, "Code", "User", "mcp.json"), JSON.stringify({ servers: { notes: { type: "stdio", command: "node", args: files } } }));
// An HTTP server that wants a header: 401 without it.
const http = spawn(process.execPath, [fake, "--http", "--tools", "2"], { env: { ...process.env, FAKE_HEADER: "X-Api-Key" }, stdio: ["ignore", "pipe", "ignore"] });
const port = await new Promise((done) => createInterface({ input: http.stdout }).on("line", (l) => l.startsWith("PORT ") && done(l.slice(5))));
const url = `http://127.0.0.1:${port}/mcp`;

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
  const click = (t) => page.getByTitle(t, { exact: true }).first().click();
  // The account menu's Appearance sets the theme, but an open sheet's mask covers it: the shots set the theme the menu
  // would (the root's data-theme, which theme.css reads), so a sheet stays open between its light and dark shot.
  const setTheme = (theme) => page.evaluate((t) => (document.documentElement.dataset.theme = t), theme);
  // Light and dark of what is on screen now.
  const both = async (name) => {
    for (const theme of ["light", "dark"]) {
      await setTheme(theme);
      await page.waitForTimeout(600);
      await page.screenshot({ path: join(evidence, "shots", name + "-" + theme + ".png") });
    }
  };
  await page.waitForSelector("textarea");
  await click("Customize");
  const head = page.locator(".line").filter({ has: page.getByRole("heading", { name: "Connectors" }) });
  await head.waitFor();
  const sheet = page.getByRole("dialog", { name: "Add MCP server" });
  const field = (name) => sheet.locator(`input[name=${name}]`);
  // Check the rendered faces: a class name alone need not have a rule in the built app.
  const font = (element) => element.evaluate((el) => getComputedStyle(el).fontFamily.split(",")[0].replaceAll('"', ""));

  // A command with a variable: Test connection lists its tools before anything is saved.
  await head.getByRole("button", { name: "Add server" }).click();
  await sheet.waitFor();
  assert.deepEqual(
    [await font(field("name")), await font(field("command")), await head.locator("button.sq.row").allTextContents()],
    ["Geist", "Geist Mono", ["Import", "Add server"]],
  );
  await both("add-empty");
  await field("name").fill("Calendar");
  // A credential on the command line is taken as written (it is kept in the credential store); this one names no
  // command on this computer, and the error does not repeat its arguments.
  await field("command").fill("calendar-mcp --clientsecret example");
  await sheet.getByRole("button", { name: "Test connection" }).click();
  await sheet.locator(".connResult.red").waitFor();
  const said = await sheet.locator(".connResult.red").innerText();
  assert.match(said, /did not start/);
  assert.ok(!said.includes("clientsecret"), said);
  assert.equal((await call("tools", {})).installed.length, 0, "a test saves nothing");
  await both("add-inline-taken");
  await field("name").fill("Notes");
  await field("command").fill(`node "${fake}" --tools 3`);
  await sheet.getByRole("button", { name: "Add variable" }).click();
  await sheet.getByLabel("Variable name").fill("FAKE_SECRET");
  await sheet.getByLabel("Variable value").fill("typed-0000");
  await sheet.getByRole("button", { name: "Test connection" }).click();
  await sheet.getByText("Connected, 3 tools").waitFor();
  assert.equal(await font(sheet.locator(".connTools li").first()), "Geist Mono");
  assert.equal((await call("tools", {})).installed.length, 0, "a test saves nothing");
  await both("add-test-ok");
  // A command that does not start says why, on the sheet.
  await field("command").fill("no-such-server-cmd --stdio");
  await sheet.getByRole("button", { name: "Test connection" }).click();
  await sheet.locator(".connResult.red").waitFor();
  assert.match(await sheet.locator(".connResult.red").innerText(), /did not start/);
  await both("add-test-error");
  // Browser sign-in requires HTTPS. A loopback 401 must open the header fields instead.
  await sheet.getByRole("button", { name: "URL", exact: true }).click();
  await field("url").fill(url);
  await sheet.getByRole("button", { name: "Test connection" }).click();
  await sheet.getByText("This server needs a header.", { exact: false }).waitFor();
  await sheet.getByLabel("Header name").waitFor();
  assert.equal(await font(field("url")), "Geist Mono");
  assert.equal(await font(sheet.getByLabel("Header name")), "Geist Mono");
  await both("add-test-header");
  await field("name").fill("Docs");
  await sheet.getByLabel("Header name").fill("X-Api-Key");
  await sheet.getByLabel("Header value").fill("k-0000");
  await sheet.getByRole("button", { name: "Test connection" }).click();
  await sheet.getByText("Connected, 2 tools").waitFor();
  await both("add-http-header-ok");
  await sheet.getByRole("button", { name: "Add server" }).click();
  await sheet.waitFor({ state: "detached" });

  // Two more of the person's own: one that never starts, one that wants a sign-in.
  const add = async (name, fill) => {
    await head.getByRole("button", { name: "Add server" }).click();
    await sheet.waitFor();
    await field("name").fill(name);
    await fill();
    await sheet.getByRole("button", { name: "Add server" }).click();
    await sheet.waitFor({ state: "detached" });
  };
  await add("Broken", () => field("command").fill("no-such-server-cmd"));
  await add("Locked", async () => {
    await sheet.getByRole("button", { name: "URL", exact: true }).click();
    await field("url").fill(url);
  });
  const row = (name) => page.locator("section.group").filter({ has: page.locator("b", { hasText: new RegExp("^" + name + "$") }) });
  await row("Broken").getByText("Could not start.", { exact: false }).waitFor();
  await row("Locked").getByText("Needs a header").waitFor();
  await row("Docs").getByText("Off for every agent").waitFor();
  assert.equal(await font(row("Broken").getByText("no-such-server-cmd", { exact: true })), "Geist Mono");
  const states = (await call("tools", {})).states;
  assert.deepEqual(Object.values(states).map((s) => s.answer).sort(), ["broken", "needs_sign_in", "ok"]);
  await both("rows");
  // Turn on opens who has access; Retry asks again and says so on the row; a server on plain http that wants a sign-in
  // takes the header it wants on its row (sign-in needs https).
  await row("Docs").getByRole("button", { name: "Turn on" }).click();
  await row("Docs").locator(".accessBody").waitFor();
  await row("Docs").locator(".accessBody").getByRole("switch").first().click();
  await row("Docs").getByText("Connected, 2 tools").waitFor();
  await row("Broken").getByRole("button", { name: "Retry" }).click();
  await row("Broken").getByText("Could not start.", { exact: false }).waitFor();
  await row("Locked").getByRole("button", { name: "Add header" }).click();
  const headers = page.getByRole("dialog", { name: "Headers for Locked" });
  await headers.getByLabel("Header name").fill("X-Api-Key");
  await headers.getByLabel("Header value").fill("k-0000");
  assert.equal(await font(headers.getByText("http://127.0.0.1", { exact: true })), "Geist Mono");
  await both("headers-sheet");
  await headers.getByRole("button", { name: "Save headers" }).click();
  await headers.waitFor({ state: "detached" });
  await row("Locked").getByText("Off for every agent").waitFor({ timeout: 30000 });
  await both("rows-acted");

  // A row shows its address's host only; Show command reads the whole address from the credential store when asked.
  assert.equal(await row("Locked").getByText(url, { exact: true }).count(), 0);
  await row("Locked").getByRole("button", { name: "Show command" }).click();
  await row("Locked").getByText(url, { exact: true }).waitFor();
  await both("rows-shown");
  // Hide puts it away again.
  await row("Locked").getByRole("button", { name: "Hide" }).click();
  await row("Locked").getByRole("button", { name: "Show command" }).waitFor();
  assert.equal(await row("Locked").getByText(url, { exact: true }).count(), 0);

  // Import: what each app's file lists by file name or host, a token copied unseen, a duplicate across files marked.
  await head.getByRole("button", { name: "Import" }).click();
  const imports = page.getByRole("dialog", { name: "Import MCP servers" });
  await imports.getByRole("region", { name: "Claude Desktop" }).waitFor();
  assert.equal(await font(imports.getByText("TRACKER_TOKEN", { exact: true })), "Geist Mono");
  assert.equal(await imports.getByRole("checkbox", { name: "calendar" }).isDisabled(), false);
  const trackerBox = imports.getByRole("checkbox", { name: "tracker" });
  assert.equal(await trackerBox.evaluate((el) => getComputedStyle(el).accentColor), await imports.evaluate((el) => getComputedStyle(el.querySelector("h2")).color));
  assert.ok(!(await imports.innerText()).includes("clientsecret"));
  assert.match(await imports.getByRole("region", { name: "VS Code" }).innerText(), /Same server as notes in Claude Desktop\./);
  assert.match(await imports.getByRole("region", { name: "Claude Code" }).innerText(), /TRACKER_TOKEN copied/);
  await both("import-preview");
  const calendar = imports.locator(".connFound").filter({ has: page.getByRole("checkbox", { name: "calendar" }) });
  await calendar.getByRole("button", { name: "Show command" }).click();
  await calendar.getByText("calendar-mcp --clientsecret example", { exact: true }).waitFor();
  await both("import-shown");
  await calendar.getByRole("checkbox", { name: "calendar" }).uncheck();
  writeTracker("5");
  await imports.getByRole("button", { name: /^Import \d/ }).click();
  await imports.getByText(/This server changed since you looked. Review it again./).waitFor();
  const tracker = imports.getByRole("checkbox", { name: "tracker" });
  await imports.getByRole("button", { name: "Import", exact: true }).waitFor();
  assert.equal(await tracker.isChecked(), false);
  await both("import-changed");
  await tracker.check();
  await imports.getByRole("button", { name: /^Import \d/ }).click();
  await imports.waitFor({ state: "detached" });
  await row("tracker").getByText("Connected, 5 tools").waitFor({ timeout: 30000 });
  await row("notes").getByText("Connected, 3 tools").waitFor({ timeout: 30000 });
  await both("imported");
  const kept = JSON.stringify(await call("tools", {}));
  assert.ok(!kept.includes("tok-planted-0000") && !kept.includes("typed-0000"), "no value in what the page reads");
  console.log("connectors capture: ok");
} finally {
  await app?.close().catch(() => {});
  child.kill();
  http.kill();
  await exited;
  rmSync(world, { recursive: true, force: true, maxRetries: 5 });
}
