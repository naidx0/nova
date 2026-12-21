// The Usage page's Tokens view in the built renderer, light and dark: seven models on two plans, one of them with no
// published score, wide, at 700 px and in a narrow window, with one mark's details open, then with no usage. The engine is a fake in Electron's main
// process (no account, network, CLI or profile of the person's). Shots land in target/proof/desktop/usage/shots/.
//
//   cd desktop && node test/usage_capture.mjs
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { _electron } from "playwright-core";
import { build } from "vite";

const desktop = fileURLToPath(new URL("../", import.meta.url));
const world = realpathSync(mkdtempSync(join(tmpdir(), "usage-capture-")));
const shots = resolve(desktop, "../target/proof/desktop/usage/shots");
mkdirSync(shots, { recursive: true });
const executablePath = createRequire(import.meta.url)("electron");

const DAY = 86_400_000;
const mix = { "claude-opus-5-5": 41e6, "gpt-6.1-sol": 23e6, "claude-sonnet-5-5": 12e6, "gpt-6-astra": 6e6,
  "claude-haiku-5-5": 4e6, "gpt-6-luna": 2.5e6, "gpt-5.3-codex": 1e6 };
const daily_models = Array.from({ length: 90 }, (_, i) =>
  Object.fromEntries(Object.entries(mix).map(([id, n], j) => [id, Math.round(n * (0.6 + ((i * 7 + j * 3) % 9) / 10))])));
const roll = (days) => {
  const sum = (keep) => daily_models.slice(-days).reduce((s, d) => s + Object.entries(d).reduce((t, [id, n]) => t + (keep(id) ? n : 0), 0), 0);
  const claude = sum((id) => id.startsWith("claude")), codex = sum((id) => id.startsWith("gpt"));
  return { since: Date.now() - days * DAY, tokens: claude + codex, usd: null, unpriced_tokens: claude + codex, models: [],
    providers: [{ provider: "claude", tokens: claude, usd: null }, { provider: "codex", tokens: codex, usd: null }] };
};
const summary = { daily_models, accounts: [], d7: roll(7), d30: roll(30), d90: roll(90) };

await build({ root: desktop, build: { outDir: world, emptyOutDir: false }, logLevel: "error" });
writeFileSync(join(world, "preload.cjs"), readFileSync(join(desktop, "preload.cjs"), "utf8") + `
  localStorage.setItem("appearance", JSON.stringify({ theme: process.argv.at(-1) }));
`);
writeFileSync(join(world, "main.cjs"), `
  const { app, BrowserWindow, ipcMain } = require("electron");
  const { join } = require("node:path");
  const theme = process.argv.at(-1);
  app.setPath("userData", join(__dirname, "profile-" + theme));
  const summary = () => JSON.parse(require("node:fs").readFileSync(join(__dirname, "summary.json"), "utf8"));
  ipcMain.handle("rpc", async (_, op) => {
    if (op === "first_run") return { done: true };
    if (op === "home") return { projects: [{ path: "/work/studio", name: "Studio" }], workbench: { threads: [] }, pilots: [],
      spaces: [{ id: "me", name: "Personal" }], channels: [], pending: [] };
    if (op === "machines") return { machines: [], online: 0 };
    if (op === "connect.status") return { signed_in: false, bound: false };
    if (op === "runs") return { runs: [] };
    if (op === "routines") return { pilots: [], state: {}, approvals: [], runs: [], templates: [], rows: [] };
    if (op === "prs") return { prs: [], notes: [], folders: 1 };
    if (op === "usage") return { meters: [], limits: [], summary: summary() };
    if (op === "activity") return { status: [], outputs: {}, usage: {}, threads: [] };
    if (op === "models") return { configured: ["claude"], providers: [{ id: "claude", name: "Claude", models: [
      { id: "one", name: "Sonnet", efforts: [] }] }], defaults: {} };
    if (op === "remote_jobs") return { jobs: [], available: false };
    if (op === "room.state") return { rooms: [], invites: [] };
    if (op === "account") return "work";
    if (op === "branch") return "main";
    if (op === "access") return null;
    if (op === "devices_list") return { devices: [] };
    if (op === "actions.list") return { runs: [], actions: [], folder: "/work/studio" };
    if (["changes", "chat_members", "chat_invites", "cli_updates", "team_packs", "files", "accounts_unfinished",
      "archived_threads", "connect.machines"].includes(op)) return [];
    return {};
  });
  for (const name of ["update", "roomLink", "connectLink", "clipboardImage", "saveImage"]) ipcMain.handle(name, () => null);
  app.whenReady().then(() => {
    const win = new BrowserWindow({ show: false, width: 1440, height: 940, webPreferences: {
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
      const chart = page.locator(".frontier");
      const open = async () => {
        await page.getByTitle("Command Center", { exact: true }).first().click();
        await page.getByRole("button", { name: "Usage", exact: true }).last().click();
        await chart.waitFor();
      };
      writeFileSync(join(world, "summary.json"), JSON.stringify(summary));
      await open();
      const shoot = async (name, width, height) => {
        await page.setViewportSize({ width, height });
        await page.mouse.move(0, 0);
        await page.waitForTimeout(700);
        const over = await page.evaluate(() => {
          const names = [...document.querySelectorAll(".frontName")].map((n) => {
            const r = document.createRange();
            r.selectNodeContents(n);
            return [n.textContent, r.getBoundingClientRect(), n.getBoundingClientRect()];
          });
          const plot = document.querySelector(".frontier").getBoundingClientRect();
          return names.flatMap(([a, x, box], i) => [
            ...(x.width > box.width + 0.5 || x.left < plot.left || x.right > plot.right + 0.5 ? [a + " is clipped"] : []),
            ...names.slice(i + 1).filter(([, y]) => x.left < y.right && y.left < x.right && x.top < y.bottom && y.top < x.bottom).map(([b]) => a + " over " + b),
          ]);
        });
        assert.deepEqual(over, [], name + " " + theme);
        await page.screenshot({ path: join(shots, `${name}-${theme}.png`) });
        await chart.screenshot({ path: join(shots, `${name}-chart-${theme}.png`) });
      };
      await shoot("usage", 1440, 1500);
      await page.locator('.frontMark[aria-label^="GPT-6.1 Sol"]').hover();
      await page.waitForTimeout(200);
      await chart.screenshot({ path: join(shots, `usage-hover-${theme}.png`) });
      await shoot("usage-700", 700, 1700);
      await page.locator('.frontMark[aria-label^="Claude Opus 5.5"]').hover();
      await page.waitForTimeout(200);
      await chart.screenshot({ path: join(shots, `usage-700-hover-${theme}.png`) });
      await shoot("usage-narrow", 440, 1700);
      await page.locator('.frontMark[aria-label^="GPT-6.1 Sol"]').focus();
      await page.waitForTimeout(200);
      await chart.screenshot({ path: join(shots, `usage-narrow-focus-${theme}.png`) });
      const none = { ...roll(0), tokens: 0, providers: [] };
      writeFileSync(join(world, "summary.json"), JSON.stringify({ daily_models: Array(90).fill({}), accounts: [], d7: none, d30: none, d90: none }));
      await page.reload();
      await open();
      await shoot("usage-empty", 1440, 940);
    } finally {
      await app.close();
    }
  }
  console.log("Shots in " + shots);
} finally {
  rmSync(world, { recursive: true, force: true });
}
