// The new thread's pickers in the built renderer, light and dark: the model list with each provider's plan left in its
// heading, and the Run on menu with what runs on each computer and its memory. The engine is a fake in Electron's main
// process (no account, network, CLI or profile of the person's): every answer below is a fixture. Shots land in
// target/proof/desktop/pickers/shots/.
//
//   cd desktop && node test/pickers_capture.mjs
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { _electron } from "playwright-core";
import { build } from "vite";

const desktop = fileURLToPath(new URL("../", import.meta.url));
const world = realpathSync(mkdtempSync(join(tmpdir(), "pickers-capture-")));
const shots = resolve(desktop, "../target/proof/desktop/pickers/shots");
mkdirSync(shots, { recursive: true });
const executablePath = createRequire(import.meta.url)("electron");

await build({ root: desktop, build: { outDir: world, emptyOutDir: false }, logLevel: "error" });
writeFileSync(join(world, "preload.cjs"), readFileSync(join(desktop, "preload.cjs"), "utf8") + `
  const theme = process.argv.at(-1);
  localStorage.setItem("appearance", JSON.stringify({ theme }));
`);
writeFileSync(join(world, "main.cjs"), `
  const { app, BrowserWindow, ipcMain } = require("electron");
  const { join } = require("node:path");
  const theme = process.argv.at(-1);
  app.setPath("userData", join(__dirname, theme));
  const hour = 3600 * 1000, now = Date.now(), GB = 1024;
  const efforts = ["low", "medium", "high", "xhigh", "max"];
  const providers = [
    { id: "claude", name: "Claude Code", models: [
      { id: "opus", name: "Opus 5.5", efforts, recommended: "medium" },
      { id: "sonnet", name: "Sonnet 5.5", efforts, recommended: "medium" },
      { id: "haiku", name: "Haiku 5.5", efforts: [] }] },
    { id: "codex", name: "Codex", models: [
      { id: "gpt", name: "GPT 5.5", efforts: ["low", "medium", "high"], recommended: "medium" },
      { id: "mini", name: "GPT 5.5 mini", efforts: ["low", "medium", "high"], recommended: "medium" }] },
    { id: "gemini", name: "Gemini", models: [{ id: "pro", name: "Gemini 3 Pro", efforts: [] }] },
  ];
  const account = (provider, id, plan) => ({ provider, accounts: [{ id, provider, name: plan, plan, is_default: true }] });
  // Claude and Codex report their plans; Gemini reports none, so its heading shows no bar.
  const window = (id, label, used, mins, left) => ({ id, kind: id === "five_hour" ? "session" : "weekly", label,
    used_pct: used, window_mins: mins, resets_at: now + left, observed_at: now });
  const meters = [
    { provider: "claude", account_id: "work", account_label: "Studio", plan: "Max plan", state: { state: "fresh" },
      session: window("five_hour", "Session", 38, 300, 2 * hour), weekly: window("weekly", "Weekly", 21, 10080, 96 * hour) },
    { provider: "codex", account_id: "review", account_label: "Review", plan: "Plus plan", state: { state: "fresh" },
      session: window("five_hour", "Session", 19, 300, 3 * hour), weekly: null },
  ];
  // Four computers: this one, one running a review, one nearly out of memory running the nightly tests, one offline.
  const caps = (total, free) => ({ installed_providers: ["claude", "codex"], acp_agents: [], known_repos: ["studio"],
    os: "macos", arch: "aarch64", ram_free_mb: Math.round(free * GB), ram_total_mb: total * GB, advertised: true });
  const run = (title, pilot = null) => ({ thread_id: pilot ? null : "12", title, status: "Working", pilot });
  const machines = [
    { key: "here", name: "Desk", this: true, online: true, form: "laptop", transport: "local", seen_at: now,
      running: [], queued: 0, capabilities: caps(16, 6.9) },
    { key: "birch", name: "Birch", this: false, online: true, form: "desktop", transport: "relay", seen_at: now,
      running: [run("Review PR #482")], queued: 0, capabilities: caps(16, 9.8) },
    { key: "elm", name: "Build box", this: false, online: true, form: "server", transport: "relay", seen_at: now,
      running: [run("Nightly tests", "scout")], queued: 0, capabilities: caps(64, 5.6) },
    { key: "pine", name: "Pine", this: false, online: false, form: null, transport: "relay", seen_at: now - 3 * hour,
      running: [], queued: 0, capabilities: caps(32, 30) },
  ];
  const origin = "github.com/team/studio";
  ipcMain.handle("rpc", async (_, op, args) => {
    if (op === "first_run") return { done: true };
    if (op === "connect.status") return { signed_in: false, bound: false, pending: [] };
    if (op === "connect.machines") return [];
    if (op === "machines") return { machines, online: 3 };
    if (op === "models") return { configured: providers.map((p) => p.id), providers,
      accounts: [account("claude", "work", "Max plan"), account("codex", "review", "Plus plan"), account("gemini", "home", "Pro plan")],
      defaults: { default: { provider: "claude", model: "opus", effort: "medium" } } };
    if (op === "usage") return { meters };
    if (op === "home") return { projects: [{ path: "/studio", name: "Studio" }], workbench: { threads: [] }, pilots: [],
      spaces: [], channels: [], pending: [] };
    if (op === "project_checkouts") return { projects: [{ name: "Studio", path: "/studio", remote: origin }] };
    if (op === "env_call" && args.command === "projects_list") return { projects: [{ name: "studio", path: "/work/studio", remote: origin }] };
    if (op === "activity") return { status: [], outputs: {}, usage: {}, threads: [] };
    if (op === "changes" || op === "chat_members" || op === "chat_invites" || op === "cli_updates") return [];
    if (op === "remote_jobs") return { jobs: [], available: false };
    if (op === "room.state") return { rooms: [], invites: [] };
    if (op === "team_packs") return [];
    if (op === "branch") return "main";
    if (op === "access") return null;
    if (op === "files" || op === "accounts_unfinished" || op === "archived_threads") return [];
    if (op === "provider_status_check_one") return { installed: true, auth: { status: "authenticated" } };
    if (op === "actions.list") return { runs: [], actions: [], folder: "/studio" };
    return {};
  });
  for (const name of ["update", "roomLink", "connectLink", "clipboardImage", "saveImage"]) ipcMain.handle(name, () => null);
  app.whenReady().then(() => {
    // A hidden window on Linux (Xvfb) never paints, so a screenshot there waits forever.
    const win = new BrowserWindow({ show: process.platform === "linux", width: 1440, height: 940, webPreferences: {
      offscreen: process.platform === "win32", backgroundThrottling: false,
      preload: join(__dirname, "preload.cjs"), additionalArguments: [theme] } });
    win.loadFile(join(__dirname, "index.html"));
  });
`);

try {
  for (const theme of ["light", "dark"]) {
    const app = await _electron.launch({ executablePath, args: ["--disable-background-networking", join(world, "main.cjs"), theme] });
    try {
      const page = await app.firstWindow();
      page.setDefaultTimeout(15000);
      page.on("pageerror", (e) => console.error(theme, e.message));
      const setup = page.getByRole("group", { name: "Where it runs" });
      await setup.getByText("studio", { exact: true }).waitFor();
      // The model list: each provider's heading, then its models.
      await page.locator(".composeBar .model").click();
      await page.locator(".picker .pickModel").click();
      await page.locator(".picker .pickProvider").nth(2).waitFor();
      await page.mouse.move(0, 0);
      await page.waitForTimeout(500);
      await page.screenshot({ path: join(shots, "models-" + theme + ".png") });
      await page.keyboard.press("Escape");
      await page.locator(".picker").waitFor({ state: "detached" });
      // Run on: every computer, what it runs now and how much of its memory is in use.
      await setup.locator("button").nth(1).click();
      const menu = page.locator('.menu[aria-label="Computer"]');
      await menu.getByText("Pine", { exact: true }).waitFor();
      await page.mouse.move(0, 0);
      await page.waitForTimeout(500);
      await page.screenshot({ path: join(shots, "run-on-" + theme + ".png") });
      // The arrows move between the computers that can be chosen and never stop on the offline one.
      const focused = () => page.evaluate(() => document.activeElement?.getAttribute("aria-label"));
      const seen = [];
      for (let i = 0; i < 4; i++) {
        await page.keyboard.press("ArrowDown");
        seen.push(await focused());
      }
      assert.ok(!seen.includes("Pine"), seen.join(", "));
      await page.keyboard.press("Escape");
    } finally {
      await app.close();
    }
  }
  console.log("Shots in " + shots);
} finally {
  rmSync(world, { recursive: true, force: true });
}
