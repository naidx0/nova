// Connect's computer states in the built renderer, light and dark: the Computers list with one computer in each state,
// the sidebar with a thread whose computer is offline beside one whose computer is online, and that thread's banner.
// The engine is a fake in Electron's main process (no account, network, CLI or profile of the person's): every answer
// below is a fixture. Shots land in target/proof/desktop/connect/shots/.
//
//   cd desktop && node test/connect_capture.mjs
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { _electron } from "playwright-core";
import { build } from "vite";

const desktop = fileURLToPath(new URL("../", import.meta.url));
const world = realpathSync(mkdtempSync(join(tmpdir(), "connect-capture-")));
const shots = resolve(desktop, "../target/proof/desktop/connect/shots");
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
  const hour = 3600 * 1000, now = Date.now();
  const row = (key, name, status, state, online, extra = {}) => ({ key, name, this: status === "this" || status === "waiting",
    state, online, status, transport: online && status !== "this" ? "Relay" : null, rtt_ms: online && status !== "this" ? 38 : null,
    os: online ? "macos" : null, providers: online ? ["claude"] : [], seen_at: null, version: online ? "0.4.0" : null,
    fingerprint: state === "Pending" && status !== "waiting" ? undefined : "3f2a 9c01 77de 0b4e 51aa c2f0", ...extra });
  const rows = [
    row("here", "Desk", "this", "Active", true, { reason: "You are using this computer." }),
    row("birch", "Birch", "online", "Active", true, { reason: "Birch is linked to this computer." }),
    row("elm", "Elm", "connecting", "Active", false, { reason: "Elm is allowed in your account. The link starts once the app is open on it." }),
    row("fir", "Fir", "allow", "Pending", false, { reason: "Fir needs your approval to join your account." }),
    row("pine", "Pine", "offline", "Active", false, { seen_at: now - 2 * hour,
      reason: "You can read Pine’s threads here. Keep your draft and press Send when Pine is online." }),
    row("oak", "Oak", "update", "Active", true, { version: "0.3.2",
      reason: "Oak runs release 0.3.2, this computer runs 0.4.0. Update it so threads and previews keep working." }),
    row("ash", "Ash", "removed", "Revoked", false, { reason: "Ash was removed from your account and can no longer reach your threads." }),
  ];
  const threads = [
    { id: "1", title: "Fix the login redirect", workspace: "Studio", repo: "git:example.test/studio", status: "Idle", copy: true,
      machine_key: "pine", machine_name: "Pine", machine_transport: "relay", last_at_ms: now - 3 * hour },
    { id: "2", title: "Tidy the release notes", workspace: "Studio", status: "Idle", copy: true,
      machine_key: "birch", machine_name: "Birch", machine_transport: "relay", last_at_ms: now - hour },
    { id: "3", title: "Write the onboarding copy", workspace: "Studio", status: "Idle", last_at_ms: now - 5 * 60000 },
  ];
  const status = () => ({ signed_in: true, bound: true, person: { id: "p", email: "sam@example.test", created_at: 1 },
    machine: rows[0], pending: [rows[3]], online_count: rows.filter(m => m.online).length });
  ipcMain.once("close-peer", () => {
    rows[5] = row("oak", "Oak", "offline", "Active", false, { reason: "Oak is offline." });
    BrowserWindow.getAllWindows()[0].webContents.send("event", { topic: "connect://status", payload: status() });
  });
  ipcMain.handle("rpc", async (_, op, args) => {
    if (op === "first_run") return { done: true };
    if (op === "account_url") return { url: "https://id.example.test", from: "setting" };
    if (op === "connect.status") return status();
    if (op === "connect.ping") return { reachable: true, transport: "relay", rtt_ms: 38, providers: ["claude"] };
    if (op === "connect.machines") return rows;
    if (op === "machines") return { machines: rows.map(m => ({ key: m.key, name: m.name, this: m.this, online: m.online,
      running: [], queued: 0, form: m.key === "pine" ? "laptop" : "monitor" })) };
    if (op === "devices_list") return { devices: [{ this: true, key: "here", folder: "/studio" }] };
    if (op === "home") return { projects: [{ path: "/studio", name: "Studio" }], workbench: { threads }, pilots: [], spaces: [],
      channels: [], pending: [] };
    if (op === "activity") return { status: [], outputs: {}, usage: {}, threads: [] };
    if (op === "models") return { configured: ["claude"], providers: [{ id: "claude", name: "Claude", models: [
      { id: "one", name: "Sonnet", efforts: [] }] }], defaults: {} };
    if (op === "detail") return { detail: { thread_id: args.thread }, host: { thread: args.thread, online: args.thread !== "1" },
      messages: [{ id: 1, role: "user", kind: "text", body: "The login page sends people back to the start." },
        { id: 2, role: "agent", kind: "text", body: "The redirect drops the return path. I am fixing the callback." }] };
    if (op === "changes" || op === "chat_members" || op === "chat_invites" || op === "cli_updates") return [];
    if (op === "remote_jobs") return { jobs: [], available: false };
    if (op === "room.state") return { rooms: [], invites: [] };
    if (op === "team_packs") return [];
    if (op === "account") return "work";
    if (op === "branch") return "main";
    if (op === "access") return null;
    if (op === "files" || op === "accounts_unfinished" || op === "archived_threads" || op === "processes") return [];
    if (op === "provider_status_check_one") return { installed: true, auth: { status: "authenticated" } };
    if (op === "actions.list") return { runs: [], actions: [], folder: "/studio" };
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
      await page.locator(".threadLink").first().waitFor();
      await page.getByTitle("Command Center", { exact: true }).first().click();
      await page.getByRole("button", { name: "Machines", exact: true }).first().click();
      await page.locator(".connectCard").nth(6).waitFor();
      await page.waitForTimeout(400);
      // Tall enough for every row at once: rows below the window are not painted.
      await page.setViewportSize({ width: 1440, height: 2600 });
      await page.waitForTimeout(400);
      await page.locator(".connectPanel").screenshot({ path: join(shots, "computers-" + theme + ".png") });
      await page.setViewportSize({ width: 1440, height: 940 });
      const peer = page.locator(".connectCard").filter({ hasText: "Oak" });
      await peer.getByText("Test connection").click();
      await peer.getByText("Copy diagnostics").waitFor();
      await peer.screenshot({ path: join(shots, "diagnostics-" + theme + ".png") });
      await app.evaluate(({ ipcMain }) => ipcMain.emit("close-peer"));
      await peer.getByText("Offline", { exact: true }).waitFor();
      assert.equal(await peer.getByText("Copy diagnostics").isVisible(), false, "drop the earlier online report");
      await page.getByTitle("Threads", { exact: true }).first().click();
      await page.locator(".threadLink").filter({ hasText: "Fix the login redirect" }).click();
      await page.locator(".hostOffline").waitFor();
      await page.waitForTimeout(400);
      const draft = page.locator(".composer textarea");
      await draft.fill("Check the redirect");
      assert.ok(await page.locator(".composeBar .send").isDisabled());
      await draft.press("Enter");
      assert.equal(await draft.inputValue(), "Check the redirect");
      const toast = page.locator(".connectToast");
      await toast.waitFor();
      assert.equal(await toast.locator("p").innerText(), "Type the code Fir shows");
      assert.ok(await toast.getByLabel("Code shown on Fir").isVisible());
      for (const [width, height] of [[1024, 680], [1440, 940]]) {
        await page.setViewportSize({ width, height });
        await page.screenshot({ path: join(shots, "thread-offline-" + width + "-" + theme + ".png") });
        const lines = await toast.locator("button").evaluateAll(buttons => buttons.map(button => {
          const range = document.createRange();
          range.selectNodeContents(button);
          return [button.textContent, range.getClientRects().length];
        }));
        assert.deepEqual(lines, [["Dismiss", 1], ["Admit", 1]], String(width));
        assert.ok(await toast.evaluate(el => el.scrollWidth <= el.clientWidth));
        // The notice never covers the draft, Send or the meters under them: it sits above the composer area.
        const [card, area] = await Promise.all([toast.boundingBox(), page.locator(".composerArea").boundingBox()]);
        assert.ok(card.y + card.height <= area.y, width + ": notice ends at " + (card.y + card.height) + ", composer area starts at " + area.y);
        assert.ok(card.y >= 48, width + ": below the bar");
        // Its actions read as buttons on the offline banner, not as words on its fill.
        const fills = await page.locator(".hostOffline").evaluate(banner => [getComputedStyle(banner).backgroundColor,
          ...[...banner.querySelectorAll("button")].map(button => getComputedStyle(button).backgroundColor)]);
        assert.ok(fills.slice(1).every(fill => fill !== fills[0]), width + ": " + fills.join(" / "));
        assert.ok(await toast.locator("input").evaluate(input => {
          const style = getComputedStyle(input);
          const ctx = document.createElement("canvas").getContext("2d");
          ctx.font = style.fontSize + " " + style.fontFamily;
          return ctx.measureText(input.placeholder).width <=
            input.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
        }), "the full code prompt fits");
      }
    } finally {
      await app.close();
    }
  }
  console.log("Shots in " + shots);
} finally {
  rmSync(world, { recursive: true, force: true });
}
