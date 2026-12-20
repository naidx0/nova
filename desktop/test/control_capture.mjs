// The Command Center's Control tab in the built renderer, light and dark: a normal day (four computers, a handful of
// coding threads, one waiting on the person, two routines ahead) and a busy one (forty threads across four
// computers). The engine is a fake in Electron's main process (no account, network, CLI or profile of the person's):
// every answer below is a fixture, its times counted back from the launch. Shots land in
// target/proof/desktop/control/shots/ (CONTROL_SHOTS overrides the folder, so two builds can be shot side by side).
//
//   cd desktop && node test/control_capture.mjs
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { _electron } from "playwright-core";
import { build } from "vite";

const desktop = fileURLToPath(new URL("../", import.meta.url));
const world = realpathSync(mkdtempSync(join(tmpdir(), "control-capture-")));
const shots = resolve(desktop, process.env.CONTROL_SHOTS || "../target/proof/desktop/control/shots");
mkdirSync(shots, { recursive: true });
const executablePath = createRequire(import.meta.url)("electron");

const MIN = 60_000;
const now = Date.now();
const ago = (m) => now - m * MIN;
const repos = { Studio: "git:example.test/acme/studio", Harbor: "git:example.test/acme/harbor", Atlas: "git:example.test/acme/atlas" };
const machines = [
  { key: "desk", name: "Desk", this: true, online: true, form: "laptop" },
  { key: "birch", name: "Birch", this: false, online: true, form: "desktop" },
  { key: "forge", name: "Forge", this: false, online: true, form: "server" },
  { key: "elm", name: "Elm", this: false, online: false, form: "laptop", seen_at: ago(200) },
];
let id = 0;
// One coding thread on a computer, with its turns (minutes ago: [start, end or null while it runs, how it ended]).
function thread(machine, project, title, status, turns, extra = {}) {
  const tid = String(++id);
  const here = machine === "desk";
  const m = machines.find((x) => x.key === machine);
  const open = turns.find((t) => t[1] == null);
  return {
    row: {
      id: tid, thread_uid: "uid-" + tid, title, workspace: project, repo: repos[project], folder: here ? "/work/" + project.toLowerCase() : "",
      copy: !here, status, branch: "main", elapsed_secs: open ? open[0] * 60 : 0, started_at_ms: open ? ago(open[0]) : null,
      machine_key: here ? null : machine, machine_name: m.name, machine_transport: here ? "local" : "relay", agent: "claude",
      diff_add: 0, diff_del: 0, pr_number: null, running_subagents: 0, pinned: false, settled: false, unread: false,
      last_at_ms: ago(Math.min(...turns.map((t) => t[1] ?? 0))), imported: true, ...extra,
    },
    runs: turns.map(([start, end, result = "finished", asks = []]) => ({
      thread_id: tid, started_at_ms: ago(start), ended_at_ms: end == null ? null : ago(end),
      result: end == null ? "open" : result, asks: asks.map(ago),
    })),
  };
}
const normal = [
  thread("desk", "Harbor", "Add an empty state to Harbor search", "NeedsYou", [[18, null, "open", [4]]]),
  thread("desk", "Atlas", "Write release notes for Atlas 2.3", "Working", [[190, 166], [12, null]]),
  thread("desk", "Studio", "Update page titles", "Done", [[250, 232, "failed"], [214, 188], [124, 112, "finished", [118]]]),
  thread("birch", "Studio", "Review PR #482", "Done", [[100, 82]]),
  thread("birch", "Harbor", "Fix the login redirect", "Idle", [[320, 296]]),
  thread("forge", "Atlas", "Run the full test suite", "Working", [[150, 104, "failed"], [52, null]]),
  thread("forge", "Atlas", "Index Atlas docs for search", "Working", [[26, null]]),
  thread("elm", "Studio", "Tidy the onboarding copy", "Done", [[560, 530]]),
];
// Forty threads on four computers: most finished earlier, some running, a few waiting on the person or failed.
const titles = ["Add filters to search", "Update packages", "Fix the flaky upload test", "Rename the settings keys",
  "Write the changelog", "Speed up the cold start", "Add a dark logo", "Tidy the error copy", "Move the icons to a sprite",
  "Check the API rate limits"];
const busy = Array.from({ length: 40 }, (_, i) => {
  const lane = machines[i % 4].key;
  const project = ["Studio", "Harbor", "Atlas"][Math.floor(i / 4) % 3];
  const at = 20 + ((i * 37) % 300);
  const kind = i % 10;
  const status = lane === "elm" ? "Done" : kind < 2 ? "Working" : kind === 2 ? "NeedsYou" : kind === 3 ? "Failed" : "Done";
  const turns = status === "Working" ? [[at + 40, at + 20], [Math.min(at, 90), null]]
    : status === "NeedsYou" ? [[at, null, "open", [Math.max(1, at - 15)]]]
      : status === "Failed" ? [[at + 30, at, "failed"]]
        : [[at + 25, at], ...(i % 3 ? [] : [[at + 400, at + 380]])];
  return thread(lane, project, titles[i % titles.length] + (i >= 10 ? " " + (Math.floor(i / 10) + 1) : ""), status, turns);
});
const routines = (rows) => ({
  pilots: [], state: {}, approvals: [], runs: [], templates: [],
  rows: [
    { id: "scout", pilot: "scout", agent: "claude", title: "Summarise pull requests", tz: "UTC", next_at: now + 35 * MIN,
      waiting_for: null, needs_you: null, looks: true, pilot_reads_only: true, pilot_local: true,
      routine: { enabled: true, prompt: "Summarise the open pull requests", trigger: { kind: "daily" } },
      runs: [{ id: 1, teammate: "scout", trigger: "schedule", status: "done", thread_id: null, note: "", started_at: ago(1440 - 35), ended_at: ago(1440 - 41) }] },
    { id: "builder", pilot: "builder", agent: "claude", title: "Update packages", tz: "UTC", next_at: now + 58 * MIN,
      waiting_for: null, needs_you: null, looks: false, pilot_reads_only: false, pilot_local: true,
      routine: { enabled: true, prompt: "Update the packages", trigger: { kind: "weekly" } }, runs: [] },
  ].slice(0, rows),
});
const scenes = {
  control: { threads: normal, pending: [{ item: { id: "q1", run_id: "r1", thread_id: 1, label: "Run npm install @harbor/icons", tool: "Bash", input: { command: "npm install @harbor/icons" } }, fields: null, vendor: false, once: null }], routines: routines(2) },
  "control-busy": { threads: busy, pending: busy.filter((t) => t.row.status === "NeedsYou").map((t, i) => ({
    item: { id: "b" + i, run_id: "r" + i, thread_id: Number(t.row.id), label: "Run the migration", tool: "Bash", input: {} }, fields: null, vendor: false, once: null })), routines: routines(2) },
};
const pilots = [
  { id: "scout", name: "Scout", agent: "claude", model: "", effort: "", shape: "pentagon", color: 7, routine: null },
  { id: "builder", name: "Builder", agent: "claude", model: "", effort: "", shape: "hexagon", color: 0, routine: null },
];
const prs = [482, 486, 488, 490].map((number) => ({ repo: "acme/studio", number, title: "Change " + number, url: "https://example.test/pr/" + number,
  author: "sam", state: "open", head: "b" + number, base: "main", additions: 4, deletions: 2, checks_total: 3, checks_failed: 0,
  checks_pending: 0, failing: [], review: "", mergeable: "MERGEABLE", updated_at: new Date(ago(30)).toISOString(), thread_id: null }));
const meters = [{ account_id: "a1", account_label: "Work", provider: "claude", plan: "Max", state: { state: "ok" },
  session: { id: "five_hour", kind: "session", label: "Session", used_pct: 38, resets_at: now + 140 * MIN, window_mins: 300 },
  weekly: { id: "weekly", kind: "weekly", label: "Weekly", used_pct: 22, resets_at: now + 4 * 1440 * MIN, window_mins: 10080 } }];
writeFileSync(join(world, "fixtures.json"), JSON.stringify({ scenes, machines, pilots, prs, meters }));

await build({ root: desktop, build: { outDir: world, emptyOutDir: false }, logLevel: "error" });
writeFileSync(join(world, "preload.cjs"), readFileSync(join(desktop, "preload.cjs"), "utf8") + `
  const theme = process.argv.at(-1);
  localStorage.setItem("appearance", JSON.stringify({ theme }));
`);
writeFileSync(join(world, "main.cjs"), `
  const { app, BrowserWindow, ipcMain } = require("electron");
  const { join } = require("node:path");
  const { readFileSync } = require("node:fs");
  const [scene, theme] = process.argv.slice(-2);
  app.setPath("userData", join(__dirname, scene + "-" + theme));
  const f = JSON.parse(readFileSync(join(__dirname, "fixtures.json"), "utf8"));
  const s = f.scenes[scene];
  const threads = s.threads.map((t) => t.row);
  const fleet = f.machines.map((m) => ({ ...m, transport: m.this ? "local" : "relay", seen_at: m.seen_at || null,
    capabilities: null, queued: 0, form_label: "Computer", providers: [{ id: "claude", name: "Claude" }],
    running: threads.filter((t) => (t.machine_key || "desk") === m.key && ["Working", "Waiting", "NeedsYou"].includes(t.status))
      .map((t) => ({ thread_id: t.id, title: t.title, status: t.status, pilot: null })) }));
  ipcMain.handle("rpc", async (_, op, args) => {
    if (op === "first_run") return { done: true };
    if (op === "home") return { projects: [{ path: "/work/studio", name: "Studio" }, { path: "/work/harbor", name: "Harbor" },
      { path: "/work/atlas", name: "Atlas" }], workbench: { threads }, pilots: f.pilots, spaces: [{ id: "me", name: "Personal" }],
      channels: [], pending: s.pending };
    if (op === "machines") return { machines: fleet, online: fleet.filter((m) => m.online).length };
    if (op === "connect.status") return { signed_in: false, bound: false };
    if (op === "connect.machines") return [];
    if (op === "runs") return { runs: s.threads.flatMap((t) => t.runs) };
    if (op === "routines") return { ...s.routines, pilots: f.pilots };
    if (op === "prs") return { prs: f.prs, notes: [], folders: 1 };
    if (op === "usage") return { meters: f.meters, limits: [], summary: null };
    if (op === "activity") return { status: [], outputs: {}, usage: {}, threads: [] };
    if (op === "models") return { configured: ["claude"], providers: [{ id: "claude", name: "Claude", models: [
      { id: "one", name: "Sonnet", efforts: [] }] }], defaults: {} };
    if (op === "remote_jobs") return { jobs: [], available: false };
    if (op === "room.state") return { rooms: [], invites: [] };
    if (op === "account") return "work";
    if (op === "branch") return "main";
    if (op === "access") return null;
    if (op === "devices_list") return { devices: [{ this: true, key: "desk", folder: "/work/studio" }] };
    if (op === "provider_status_check_one") return { installed: true, auth: { status: "authenticated" } };
    if (op === "actions.list") return { runs: [], actions: [], folder: "/work/studio" };
    if (["changes", "chat_members", "chat_invites", "cli_updates", "team_packs", "files", "accounts_unfinished",
      "archived_threads"].includes(op)) return [];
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
  for (const scene of Object.keys(scenes)) {
    for (const theme of ["light", "dark"]) {
      const app = await _electron.launch({ executablePath, args: ["--disable-background-networking", join(world, "main.cjs"), scene, theme] });
      try {
        const page = await app.firstWindow();
        page.setDefaultTimeout(15000);
        page.on("pageerror", (e) => console.error(scene, theme, e.message));
        await page.locator(".threadLink").first().waitFor();
        await page.getByTitle("Command Center", { exact: true }).first().click();
        await page.locator(".station").waitFor();
        await page.mouse.move(0, 0);
        await page.waitForTimeout(800);
        await page.screenshot({ path: join(shots, scene + "-" + theme + ".png") });
        // A thread's hover panel: its project, computer, state, times and provider.
        const label = page.locator('.tlLabel[data-state="Needs you"]').first();
        if (await label.count()) {
          await label.hover();
          await page.waitForTimeout(300);
          await page.locator(".tl").screenshot({ path: join(shots, scene + "-hover-" + theme + ".png") });
          await page.mouse.move(0, 0);
        }
        // The whole tab at once: rows below the window are not painted, so the window grows to hold them.
        const tall = await page.locator(".station").evaluate((el) => Math.ceil(el.scrollHeight) + 120);
        await page.setViewportSize({ width: 1440, height: Math.max(940, tall) });
        await page.waitForTimeout(400);
        await page.locator(".station").screenshot({ path: join(shots, scene + "-full-" + theme + ".png") });
      } finally {
        await app.close();
      }
    }
  }
  console.log("Shots in " + shots);
} finally {
  rmSync(world, { recursive: true, force: true });
}
