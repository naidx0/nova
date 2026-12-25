import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { availableParallelism, tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, suite, test as nodeTest, type TestContext } from "node:test";
import { fileURLToPath } from "node:url";
import { _electron } from "playwright-core";
import { build } from "vite";

// product-copy: begin
const productName = "Nova";
const setupTitle = `Set up ${productName}`;
const disconnected = "Engine disconnected. Restart Nova.";
const marks = { script: "nova:script", interactive: "nova:interactive", commit: "nova:commit", ready: "nova:ready" };
// product-copy: end
const desktop = fileURLToPath(new URL("../", import.meta.url));
const world = realpathSync(mkdtempSync(join(tmpdir(), "first-frame-")));
const executablePath = createRequire(import.meta.url)("electron") as string;
// Every test opens a window of its own, so the windows run beside each other: one after another they were nearly all
// of the component tests' time.
const tests: (() => void)[] = [];
const test = (name: string, run: (t: TestContext) => unknown) => { tests.push(() => nodeTest(name, run as any)); };
test("Pilot artwork ships outside the launch module", () => {
  const assets = join(world, "assets");
  const scripts = readdirSync(assets).filter(f => f.endsWith(".js")).map(f => readFileSync(join(assets, f), "utf8"));
  const launch = scripts.find(js => js.includes("What should we build?"));
  assert.ok(launch);
  const { shapes } = JSON.parse(readFileSync(join(desktop, "src/bots.json"), "utf8"));
  assert.ok(shapes.length);
  for (const shape of shapes) {
    assert.ok(scripts.some(js => js.includes(shape.d)), shape.id);
    assert.equal(launch.includes(shape.d), false, shape.id);
  }
});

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
    const theme = process.argv.at(-1);
    localStorage.setItem("appearance", theme === "broken" ? "{" : JSON.stringify({ theme }));
    requestAnimationFrame(() => document.documentElement.dataset.first = document.documentElement.dataset.theme);
  `);
  writeFileSync(join(world, "main.cjs"), `
    const { app, BrowserWindow, ipcMain } = require("electron");
    const { join } = require("node:path");
    const theme = process.argv.at(-1);
    app.setPath("userData", process.argv.at(-2));
    const engine = new Promise(resolve => global.startEngine = resolve);
    const sends = global.sends = [];
    ipcMain.handle("rpc", async (_, op, args) => {
      const threads = await engine;
      global.setupCalls?.push(op);
      if (op === "settings" && global.waitSettings)
        return new Promise(resolve => global.releaseSettings = () => resolve({}));
      if (op === "settings" && global.styles) return { projectStyles: global.styles };
      if (op === "settings.save" && args.patch.projectStyles) global.stylePatch = args.patch.projectStyles;
      if (op === "first_run") return { done: !!global.skipped };
      if (op === "first_run_set_done") { global.skipped = args.done; return null; }
      if (op === "history.batches") return global.batches || [];
      if (op === "history.undo") {
        global.undone = args.batch;
        global.batches = [];
        return {removed: 1, threads: ["12"]};
      }
      if (op === "history.list" && global.aliasPages) return global.aliasPages.shift();
      if (op === "history.import" && global.noneImported) return {added:0, failed:1, thread:null, batch:null};
      if (op === "history.import" && global.aliasPages) {
        global.picked = args.items;
        return {added:args.items.length,failed:0,thread:null,batch:"picked"};
      }
      if (op === "archived_threads" && global.archivedImport) return [{id:"8",title:"Review notes"}];
      if (op === "restore_thread" && global.archivedImport) return true;
      if (op === "watch_threads") {
        global.watches = args.threads;
        return true;
      }
      if (op === "detail" && global.importedMessages) return {
        detail:{thread_id:args.thread}, messages:global.importedMessages, imported:{provider:"claude",model:"test",folder:global.archivedImport?.path || "/studio"}
      };
      if (op === "history.import" && global.failImport) return new Promise((_, reject) => {
        global.completeImport = () => reject(Error("Cannot read transcript"));
      });
      if (global.registry) {
        const r = global.registry;
        if (op === "connect.status") {
          if (r.failed) throw Error("Cannot read account");
          return r.status || { signed_in: false, bound: false, pending: [] };
        }
        if (op === "connect.machines") return r.status?.pending || [];
        if (op === "account_url") return { url: r.url, from: r.url ? "setting" : "none", found: r.url ? undefined : r.found };
        if (op === "account_set_url") {
          r.url = args.url;
          if (r.slow) await new Promise(resolve => r.save = resolve);
          return;
        }
        if (op === "connect.auth") {
          if (r.offline) throw Error("Cannot reach the account server.");
          return { auth: r.url ? r.auth : "unset" };
        }
        if (op === "connect.signin_start") {
          r.starts.push(args.provider);
          if (r.refuse) throw Error("Sign-in refused");
          return { provider: "github", attempt: String(r.starts.length), user_code: "ABCD-1234", interval: r.starts.length === 1 ? r.interval ?? 60 : 60, expires_in: 900 };
        }
        if (op === "connect.signin_poll") {
          r.poll = args.attempt;
          if (r.ready && args.phase === "prepare") return { pending: true, ready: true, interval: 0 };
          r.phase = args.phase;
          return new Promise(resolve => r.finish = (signed_in = true) =>
            resolve({ pending: false, status: r.status || { signed_in, pending: [] } }));
        }
        if (op === "connect.signin_cancel") {
          r.cancel = args.attempt;
          return null;
        }
      }
      if (op === "connect.status" && global.paired) return {bound:true, pending:[]};
      if (op === "connect.machines" && global.paired) return [{key:"peer", name:"Other device", online:true, state:"Active"}];
      if (op === "history.import") return new Promise(resolve => global.completeImport = () => {
        global.batches = [{batch: "abc", count: 1, at: 1700000000000}];
        resolve({added:1, skipped:0, failed:0, thread:null, batch:"abc"});
      });
      if (op === "history.list" && global.holdScan) return new Promise(resolve => global.finishScan = () => {
        global.holdScan = false;
        if (global.emptyScan) return resolve({items:[],more:false,oversized:0});
        resolve({items: [{key:"codex:abc",file:"rollout-abc",path:"/work",resolved:"/work",at:1000},
          {key:"claude:id",file:"id",path:"/",resolved:"/",sensitive:true,at:1000}], more:false, oversized:3});
      });
      if (op === "history.list" && global.emptyScan) return { items: [], more: false };
      if (op === "history.list" && global.longScan) return { items: Array.from({length:30}, (_, i) =>
        ({ key: "claude:"+i, file: String(i), path: "/studio/project-"+i, resolved: "/studio/project-"+i, at: 1000 })), more:false };
      if (op === "history.list") return { items: [{ key: "claude:a", file: "a", path: "/studio", resolved: "/studio", at: 1000 }], more: false };
      if (op === "home") return { projects: global.fresh ? [] : global.localProjects || [{ path: "/studio", name: "Studio" }, global.archivedImport].filter(Boolean), workbench: { threads: threads || [] },
        pilots: global.pilot ? [global.pilot] : [], spaces: [], channels: global.channels || [], pending: [] };
      if (op === "activity") return { status: [], outputs: {}, usage: {}, threads: [] };
      if (op === "dm") return { thread_id: "9", project: global.pilotFolder };
      if (op === "thread_file" && global.guide) {
        global.guideRead = args;
        return { mime: "text/plain", data: Buffer.from("Guide contents").toString("base64") };
      }
      if (global.worker && op === "thread_sessions") return [];
      if (global.worker && op === "detail") return args.thread === "1"
        ? { messages: [{id:1, role:"user", kind:"text", body:"Check the release notes."}],
            detail: { thread_id:"1", subagents:[global.worker] } }
        : { messages:[{id:2, role:"agent", kind:"text", body:global.worker.done ? "All links verified." : "Checking links."}],
            detail:{ thread_id:"2", seat:{ agent:"claude", model:"one", effort:"high" } } };
      if (global.sidePreview) {
        if (op === "thread_sessions") return [];
        if (op === "detail") global.detailReads?.push(args.thread);
        if (op === "detail") return args.thread === "1" ? {
          preview_uid: "local-parent", messages: global.messages || [], detail: { thread_id: "1", subagents: [
            { id: "2", title: "Remote child", machine_name: "Studio Mac" }
          ] }
        } : {
          preview_uid: "remote-child", host: {thread:"2",online:true}, detail: {thread_id: "2"}, messages: global.guide || [
            {id:1, role:"user", kind:"text", body:"Show the site"},
            {id:2, role:"agent", kind:"text", body:"[Preview site](http://localhost:4321/docs)"}
          ]
        };
        if (op === "v2_mesh_threads") {
          global.previewThread = args.preview_thread;
          return {projects:[{threads:[
          {thread_id:"1", preview_uid:"local-parent", this_machine:true},
          {thread_id:"2", preview_uid:"remote-child", this_machine:false, machine_key:"mac"}
          ]}]};
        }
        if (op === "connect.port_forward") {
          global.forwarded = args;
          throw Error("Mac offline");
        }
      }
      if (op === "detail" && global.pilot && args.thread === "9") return { pilot: global.pilot.id, detail: { thread_id: "9" }, messages: global.guide || [] };
      if (op === "models_refresh") {
        global.refreshed = args.providers;
        if (global.slowCatalog) await new Promise((_, reject) => global.failCatalog = () => {
          global.slowCatalog = false;
          reject(Error("CLI timed out"));
        });
        return global.catalog;
      }
      if (op === "provider_status_check_one") return {installed:true, auth:{status:"authenticated"}};
      if (op === "accounts_unfinished") return global.unfinished || [];
      if (op === "accounts_recover") { global.recovered = args.account_id; return null; }
      if (op === "accounts_connect") { global.loginRequest = args; return null; }
      if (op === "accounts_confirm_login") { global.confirmed = args; return null; }
      if (op === "account") {
        if (global.recordAccount) global.catalog.accounts = [{ provider: args.provider, accounts: [
          { id: "work", provider: args.provider, name: args.label, is_default: true, sign_in: "signed_in", connected_as: "cli_sign_in" },
        ] }];
        return "work";
      }
      if (op === "cli_updates") return [];
      if (op === "project_checkouts") {
        if (global.holdCheckouts) await new Promise(resolve => global.finishCheckouts = resolve);
        return { projects: global.localProjects || [{path: "/studio", name: "Studio", remote: global.origin || null}] };
      }
      if (op === "env_call" && args.command === "projects_list") {
        if (args.key !== "birch") return new Promise(() => {});
        return { projects: global.clones || [] };
      }
      if (op === "devices_list") return { devices: [
        { this: false, key: "elsewhere", online: true, folder: "/wrong/studio" },
        { this: false, key: "birch", online: true, folder: global.remoteFolder ?? "/other-project" }, { this: true, key: "local", folder: global.folder },
      ] };
      if (op === "devices_set_folder") {
        global.folders.push(args);
        if (args.folder === "/denied") throw Error("Folder denied");
        global.folder = args.folder;
        return null;
      }
      if (op === "machines" && global.folders) return { machines: [
        { this: true, key: "local", name: "Desk", online: true, running: [], queued: 0 },
        { this: false, key: "birch", name: "Birch", online: true, running: [], queued: 0 },
      ] };
      if (op === "machines" && global.catalog) return { machines: [{ this: true, key: "local", form: global.localForm, providers: global.catalog.providers }, ...(global.hosts || [])] };
      if (op === "default") global.savedDefault = args;
      if (op === "v2_set_model_speed") (global.speedWrites ||= []).push(args);
      if (op === "owner_models") return global.ownerModels?.[args.thread] || null;
      if (op === "machine_models") return global.machineModels?.[args.machine_key] || null;
      if (op === "models" && global.catalogFailed) throw Error("Provider catalog unavailable");
      if (op === "models" && global.catalog) return global.catalog;
      // These start-up fixtures have already chosen a provider. Discovery alone cannot enable Send.
      if (op === "models") return { configured: ["claude"], providers: [{ id: "claude", name: "Test", models: [
        { id: "one", name: "One", efforts: [] },
      ] }], defaults: {} };
      if (op === "chat_members" || op === "chat_invites") return [];
      if (op === "post") {
        global.post = args;
        if (global.holdPost) return new Promise((_, reject) => global.refusePost = () => reject(Error("Test refusal")));
        return null;
      }
      if (op === "send") {
        global.payload = args;
        sends.push(args.text);
        if (global.holdSend || args.text === "first") return new Promise((resolve, reject) => {
          global.finish = (ok = true) => ok ? resolve(args.thread_id || "7") : reject(Error("Test refusal"));
          global.sendStarted?.();
        });
        throw Error("Test refusal");
      }
      if (op === "detail" && args.thread === "1" && global.detailGate) {
        await global.detailGate;
        return { detail: { thread_id: "1", seat: {agent:"claude", model:"two"} }, messages: [] };
      }
      if (op === "detail" && threads) return { detail: { thread_id: args.thread }, messages: global.messages || [] };
      if (op === "detail") return new Promise(() => {});
      if (op === "changes") return [];
      if (op === "room.state") return { rooms: [], invites: [], notice: "Check invitation" };
      if (op === "files") return ["main.ts"];
      if (op === "remote_jobs") return { jobs: [], available: false };
      if (op === "branch") return "main";
      if (op === "access") return global.access?.[args.provider] || null;
      if (op === "mode") { global.access[args.provider].selected = args.mode; return null; }
      if (op === "actions.list") return { runs: [], actions: [], folder: "/studio" };
      // A list, as the engine answers it: the Overview's Output filters the thread's served addresses.
      if (op === "processes") return [];
      // A list, as the engine answers it: the Workspace page's Starter Team maps it, and an empty object crashed the
      // page whenever it arrived before a test moved on.
      if (op === "team_packs")
        return [{ id: "review", name: "Review crew", description: "Reviews each change", team_file: { pilots: [] } }];
      return {};
    });
    ipcMain.handle("update", (_, op) => {
      if (op === "version") return "0.3.9";
      if (op === "refresh" && global.feedOffline) throw Error("Offline");
      return op === "resume" && theme === "dark" ? { page: "Usage" } : null;
    });
    ipcMain.handle("roomLink", () => theme === "dark" ? "sequence://join/abcd-efgh-ijkl-mnop" : undefined);
    ipcMain.handle("connectLink", () => {});
    ipcMain.handle("connectCheck", (_, host) => "https://" + host);
    ipcMain.handle("saveImage", async () => {
      global.savingImage = true;
      global.imageStarted?.();
      global.saves = (global.saves || 0) + 1;
      await global.imageGate;
      return "/studio/image.png";
    });
    global.reads = 0;
    ipcMain.handle("clipboardImage", () => { global.reads++; return null; });
    app.whenReady().then(() => {
      const win = new BrowserWindow({ show: false, width: 1200, height: 800, webPreferences: {
        // On Windows, a hidden window can paint at 1 Hz. Playwright waits for two frames before a click.
        offscreen: ${process.env.OFFSCREEN === "1" || process.platform === "win32"}, backgroundThrottling: false,
        preload: join(__dirname, "preload.cjs"), additionalArguments: [theme] } });
      if (${Number(process.env.FPS) || 0}) win.webContents.setFrameRate(${Number(process.env.FPS) || 60});
      win.loadFile(join(__dirname, "index.html"));
    });
  `);
});
after(() => rmSync(world, { recursive: true, force: true }));

const spent: Record<string, number> = {};
const add = (k: string, from: number) => { spent[k] = (spent[k] || 0) + Date.now() - from; };
after(() => console.log("SPENT " + JSON.stringify(spent)));
async function open(t: TestContext, theme: string) {
  let at = Date.now();
  const app = await _electron.launch({ executablePath, args: [...(process.env.FLAGS || "").split(" ").filter(Boolean), "--disable-background-networking", join(world, "main.cjs"),
    mkdtempSync(join(world, "profile-")), theme] });
  add("launch", at); at = Date.now();
  t.after(async () => { add("body", at); const c = Date.now(); await app.close(); add("close", c); });
  const page = await app.firstWindow();
  add("window", at); at = Date.now();
  page.on("pageerror", e => t.diagnostic(e.stack || e.message));
  page.setDefaultTimeout(10000);
  await page.waitForFunction(() => typeof (window as any).release === "function");
  const box = page.locator(".composer textarea");
  assert.ok(await box.isVisible(), "New thread is usable while React and the engine are blocked");
  await page.waitForFunction(() => !!document.documentElement.dataset.first);
  add("shell", at); at = Date.now();
  if (!spent.frames) spent.frames = await page.evaluate(() => new Promise<number>(r => { const s = performance.now(); let n = 0; const f = () => ++n === 60 ? r(performance.now() - s) : requestAnimationFrame(f); requestAnimationFrame(f); }));
  const expected = theme === "broken" ? await page.evaluate(() =>
    matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light") : theme;
  assert.equal(await page.evaluate(() => document.documentElement.dataset.first), expected);
  assert.equal(await page.evaluate(n => performance.getEntriesByName(n).length, marks.commit), 0);
  const commit = async () => {
    await page.evaluate(() => (window as any).release());
    await page.waitForFunction(n => performance.getEntriesByName(n).length, marks.commit);
    assert.equal(await page.evaluate(() => document.documentElement.dataset.theme), expected);
  };
  return { app, page, box, commit };
}

test("Connect retries a failed read and keeps one GitHub request through setup and a busy save", async t => {
  const { app, page, commit } = await open(t, "light");
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.skipped = true;
    engine.registry = { url: "https://id.example.test", auth: ["github"], offline: true, starts: [] };
    engine.startEngine();
  });
  await commit();
  const account = page.getByTitle("Account", { exact: true });
  const menu = page.locator(".profileMenu");
  const sign = page.locator(".connectSign");
  const starts = () => app.evaluate(() => (globalThis as any).registry.starts);
  await account.click();
  await menu.getByText("Sign in", { exact: true }).click();
  await sign.getByText(/Cannot reach the account server/).waitFor();
  assert.equal(await sign.getByText(/Sign in with/).count(), 0);
  await app.evaluate(() => { (globalThis as any).registry.offline = false; });
  await sign.getByText("Retry").click();
  // The menu's Sign in starts what the panel's own button starts: held through the failed read, it signs in once the
  // server answers, never before.
  await sign.getByText("ABCD-1234").waitFor();
  assert.deepEqual(await starts(), ["github"]);
  await sign.getByText("Cancel").click();
  const github = sign.getByText("Sign in with GitHub");
  await github.waitFor();
  await app.evaluate(() => { (globalThis as any).registry.offline = true; });
  await github.click();
  await sign.getByText(/Cannot reach the account server/).waitFor();
  assert.equal(await github.count(), 0);
  assert.deepEqual(await starts(), ["github"]);
  await app.evaluate(() => { (globalThis as any).registry.offline = false; });
  await sign.getByText("Retry").click();
  await github.waitFor();
  // The address field sits under Other ways to connect now, and with none set the door asks which computer this is.
  await sign.getByText("Other ways to connect").click();
  await sign.locator(".connectServer summary").click();
  await sign.getByText("Clear", { exact: true }).click();
  await sign.getByText("This is my first computer").waitFor();
  await app.evaluate(() => { (globalThis as any).registry.slow = true; });
  await sign.locator('[name="server"]').fill("https://new.example.test");
  await sign.getByText("Save", { exact: true }).click();
  await sign.locator('button:disabled').filter({ hasText: /^Save$/ }).waitFor({ timeout: 3000 });
  assert.ok(await sign.locator('[name="server"]').isDisabled());
  // The profile gets its own fresh answer while the panel is waiting for the save to finish.
  await account.click();
  await menu.getByText("Sign in with GitHub").click();
  assert.equal(await app.evaluate(() => (globalThis as any).registry.url), "https://new.example.test");
  assert.deepEqual(await starts(), ["github"]);
  await app.evaluate(() => {
    const registry = (globalThis as any).registry;
    registry.failed = true;
    registry.save();
  });
  const retry = page.locator(".connectPanel").getByText("Retry");
  await retry.waitFor();
  assert.deepEqual(await starts(), ["github"]);
  await app.evaluate(() => { (globalThis as any).registry.failed = false; });
  await retry.click();
  await sign.getByText("ABCD-1234").waitFor();
  assert.deepEqual(await starts(), ["github", "github"]);
  await account.click();
  await menu.getByText("Sign in with GitHub").click();
  await sign.getByText("Cancel").click();
  await github.waitFor();
  await app.evaluate(() => { (globalThis as any).registry.refuse = true; });
  await github.click();
  await sign.getByText("Sign-in refused").waitFor();
  assert.deepEqual(await starts(), ["github", "github", "github"]);
});

for (const provider of ["email", "google"]) test(`Connect profile opens ${provider} without requesting GitHub`, async t => {
  const { app, page, commit } = await open(t, "light");
  await app.evaluate((_, method) => {
    const engine = globalThis as any;
    engine.skipped = true;
    engine.registry = { url: "https://id.example.test", auth: [method], starts: [] };
    engine.startEngine();
  }, provider);
  await commit();
  await page.getByTitle("Account", { exact: true }).click();
  await page.locator(".profileMenu").getByText("Sign in", { exact: true }).click();
  const sign = page.locator(".connectSign");
  await sign.getByText(new RegExp("Sign in with " + provider, "i")).waitFor();
  assert.doesNotMatch(await sign.innerText(), /GitHub/);
  assert.deepEqual(await app.evaluate(() => (globalThis as any).registry.starts), []);
});

for (const theme of ["light", "dark"]) test(`Connect profile setup leaves the named server for confirmation (${theme})`, async t => {
  const { app, page, commit } = await open(t, "light");
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.skipped = true;
    engine.registry = { url: null, found: "home-connect.example.workers.dev", auth: ["github"], starts: [] };
    engine.startEngine();
  });
  await commit();
  const account = page.getByTitle("Account", { exact: true });
  const menu = page.locator(".profileMenu");
  if (theme === "dark") {
    await account.click();
    await menu.getByRole("button", { name: "Dark", exact: true }).click();
    await page.keyboard.press("Escape");
    await page.waitForFunction(() => document.documentElement.dataset.theme === "dark");
  }
  await account.click();
  await menu.getByText(/Finish \w+ Connect setup/).click();
  const sign = page.locator(".connectSign");
  await sign.getByText("home-connect.example.workers.dev").waitFor();
  await sign.getByText("Not now").click();
  await sign.getByText(/I already use/).click();
  await sign.locator("input[name=connect]").waitFor();
  assert.equal(await sign.getByText("Sign in with GitHub").count(), 0);
  assert.equal(await app.evaluate(() => (globalThis as any).registry.url), null);
  assert.deepEqual(await app.evaluate(() => (globalThis as any).registry.starts), []);
  const shots = fileURLToPath(new URL("../../target/proof/desktop/shots/", import.meta.url));
  await page.waitForTimeout(400);
  await page.screenshot({ path: join(shots, "connect-manual-" + theme + ".png") });
});

// A later computer: another of the person's computers on the same GitHub account uses Connect at HOST. The page
// leads with one door and one primary; one click adopts, signs in and waits for the other's Allow; once let in, the
// computer says so once. Each state is shot in both themes for the proof.
for (const theme of ["light", "dark"]) test(`Connect's one door signs a later computer in and says once that it joined (${theme})`, async t => {
  // A dark launch here resumes to Usage, which this engine does not serve: launch light, then pick Dark as a person does.
  const { app, page, commit } = await open(t, "light");
  const shots = fileURLToPath(new URL("../../target/proof/desktop/shots/", import.meta.url));
  const shoot = async (scene: string) => {
    await page.waitForTimeout(400);
    await page.screenshot({ path: join(shots, scene + "-" + theme + ".png") });
  };
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.skipped = true;
    engine.registry = { url: null, found: "home-connect.example.workers.dev", auth: ["github"], ready: true, interval: 1, starts: [] };
    engine.startEngine();
  });
  await commit();
  if (theme === "dark") {
    await page.getByTitle("Account", { exact: true }).click();
    await page.locator(".profileMenu").getByRole("button", { name: "Dark", exact: true }).click();
    await page.keyboard.press("Escape");
    await page.waitForFunction(() => document.documentElement.dataset.theme === "dark");
  }
  await page.getByTitle("Settings", { exact: true }).click();
  await page.locator(".sheet nav").getByRole("button", { name: "Computers & Mesh", exact: true }).click();
  const sign = page.locator(".connectSign");
  await sign.getByText(/Use \w+ Connect at/).waitFor();
  assert.equal(await sign.locator("button.primary:visible, button.sq.solid:visible").count(), 1, "one primary");
  assert.equal(await page.locator("input[name=code]:visible").count(), 0, "no pairing code until asked for");
  await shoot("connect-found");
  const mine = { key: "ab".repeat(32), name: "This computer", this: true, online: true, transport: null, rtt_ms: null,
    os: null, providers: [], fingerprint: "3f2a 9c01 77de 0b4e 51aa c2f0" };
  await sign.getByRole("button", { name: /Sign in with GitHub/ }).click();
  for (let i = 0; i < 100 && !await app.evaluate(() => !!(globalThis as any).registry.finish); i++)
    await new Promise(resolve => setTimeout(resolve, 50));
  await app.evaluate((_, machine) => {
    const r = (globalThis as any).registry;
    r.status = { signed_in: true, bound: false, person: { id: "p1", email: "you@example.test", created_at: 1 },
      machine: { ...machine, state: "Pending" }, pending: [], online_count: 1 };
    r.finish();
  }, mine);
  assert.equal(await app.evaluate(() => (globalThis as any).registry.url), "https://home-connect.example.workers.dev");
  await page.getByText("Waiting for Allow on your other computer").waitFor();
  await shoot("connect-waiting");
  await app.evaluate((_, machine) => {
    const r = (globalThis as any).registry;
    r.status = { ...r.status, bound: true, machine: { ...machine, state: "Active" } };
  }, mine);
  await page.getByTitle("Close settings").click();
  await page.getByText("This computer is in your account now").waitFor();
  await shoot("connect-joined");
  await page.locator(".connectToast").getByRole("button", { name: "OK" }).click();
  await page.locator(".connectToast").waitFor({ state: "detached" });

  // Once active, this computer can allow another one it already links without typing a code.
  await app.evaluate(({ BrowserWindow }) => {
    const r = (globalThis as any).registry;
    r.status.pending = [{ key: "cd".repeat(32), name: "Studio", this: false, state: "Pending", linked: true }];
    BrowserWindow.getAllWindows()[0].webContents.send("event", { topic: "connect://status", payload: r.status });
  });
  await page.getByTitle("Settings", { exact: true }).click();
  await page.locator(".sheet nav").getByRole("button", { name: "Computers & Mesh", exact: true }).click();
  const row = page.locator(".connectCard").filter({ hasText: "Studio" });
  await row.getByRole("button", { name: "Allow", exact: true }).waitFor();
  await shoot("connect-allow");
  assert.equal(await page.getByRole("button", { name: "Allow", exact: true }).count(), 1);
  assert.equal(await row.locator("input").count(), 0);
  assert.doesNotMatch(await row.innerText(), /type the code/i);
  assert.match(await row.innerText(), /already linked/i);
});

test("Connect removes Cancel before committing GitHub enrollment", async t => {
  const { app, page, commit } = await open(t, "light");
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.skipped = true;
    engine.registry = { url: "https://id.example.test", auth: ["github"], ready: true, interval: 1, starts: [] };
    engine.startEngine();
  });
  await commit();
  await page.getByTitle("Account", { exact: true }).click();
  await page.locator(".profileMenu").getByText("Sign in with GitHub").click();
  const sign = page.locator(".connectSign");
  await sign.getByText("ABCD-1234").waitFor();
  for (let i = 0; i < 100 && !await app.evaluate(() => !!(globalThis as any).registry.finish); i++)
    await new Promise(resolve => setTimeout(resolve, 50));
  assert.equal(await app.evaluate(() => (globalThis as any).registry.phase), "commit");
  assert.equal(await sign.getByText("Cancel").count(), 0);
  await sign.getByText("Finishing sign-in…").waitFor();
  // The final session check can return signed out even after registration succeeded.
  await app.evaluate(() => (globalThis as any).registry.finish(false));
  await sign.getByText("GitHub sign-in didn’t finish. Try again.").waitFor();
  assert.equal(await sign.getByText("Finishing sign-in…").count(), 0);
  await sign.getByText("Sign in with GitHub").click();
  await sign.getByText("ABCD-1234").waitFor();
  assert.deepEqual(await app.evaluate(() => (globalThis as any).registry.starts), ["github", "github"]);
  assert.equal(await sign.getByText("GitHub sign-in didn’t finish. Try again.").count(), 0);
});

test("Connect cancels the exact GitHub poll on Cancel and on leaving Computers", async t => {
  const { app, page, commit } = await open(t, "light");
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.skipped = true;
    engine.registry = { url: "https://id.example.test", auth: ["github"], interval: 1, starts: [] };
    engine.startEngine();
  });
  await commit();
  await page.getByTitle("Account", { exact: true }).click();
  await page.locator(".profileMenu").getByText("Sign in with GitHub").click();
  const sign = page.locator(".connectSign");
  const code = sign.getByText("ABCD-1234");
  await code.waitFor();
  const state = () => app.evaluate(() => {
    const r = (globalThis as any).registry;
    return [r.poll, r.cancel];
  });
  for (let i = 0; i < 100 && !await app.evaluate(() => !!(globalThis as any).registry.finish); i++)
    await new Promise(resolve => setTimeout(resolve, 50));
  await sign.getByText("Cancel").click();
  await sign.getByText("Sign in with GitHub").click();
  await code.waitFor();
  assert.deepEqual(await state(), ["1", "1"]);
  await app.evaluate(() => (globalThis as any).registry.finish());
  await code.waitFor();
  await page.getByTitle("Threads", { exact: true }).click();
  await sign.waitFor({ state: "detached" });
  assert.deepEqual(await state(), ["1", "2"]);
});

test("the first light frame keeps the live input, selection, paste and IME through commit and sends once", async t => {
  const { app, page, box, commit } = await open(t, "light");
  const keyboard = page.keyboard;
  // Only the test driver can send keys during composition, even when another app takes focus.
  assert.equal(await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].isVisible()), false);
  const node = await box.elementHandle();
  const bounds = await box.boundingBox();
  await keyboard.type("ab");
  await keyboard.press("ArrowLeft");
  await keyboard.insertText("🌿");
  assert.equal(await box.inputValue(), "a🌿b");
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Input.imeSetComposition", { text: "に", selectionStart: 1, selectionEnd: 1 });
  await commit();
  assert.ok(await node.evaluate(el => el === document.activeElement));
  assert.deepEqual(await box.boundingBox(), bounds);
  assert.equal(await box.evaluate(el => (el as HTMLTextAreaElement).selectionStart), 4);
  assert.equal(await box.inputValue(), "a🌿にb");
  await cdp.send("Input.insertText", { text: "日" });
  assert.equal(await box.inputValue(), "a🌿日b");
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
  const { app, page, box, commit } = await open(t, "light");
  await page.keyboard.type("keep this");
  await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].webContents.send("offline"));
  await commit();
  await page.getByText(disconnected).waitFor();
  assert.equal(await box.inputValue(), "keep this");
});

test("broken appearance storage falls back to the system before paint and at commit", async t => {
  const { commit } = await open(t, "broken");
  await commit();
});

test("new thread setup keeps the destination and toggles readable in a split chat", async t => {
  const { app, page, commit } = await open(t, "light");
  await commit();
  await page.setViewportSize({ width: 1440, height: 780 });
  await app.evaluate(() => (globalThis as any).startEngine([]));
  const setup = page.getByRole("group", { name: "Where it runs" });
  await setup.getByText("Studio", { exact: true }).waitFor();
  await page.evaluate(() => document.fonts.ready);
  // The same window can give chat very different widths as Tools is resized.
  for (const width of [620, 316, 280, 240]) {
    await page.locator(".chat.new").evaluate((chat, w) => {
      chat.style.boxSizing = "content-box";
      chat.style.maxWidth = w + "px";
    }, width);
    const layout = await setup.evaluate(group => {
      const buttons = [...group.querySelectorAll("button")];
      const labels = [...group.querySelectorAll(".truncate")];
      return {
        width: group.clientWidth,
        rows: new Set(buttons.map(b => b.offsetTop)).size,
        fits: [group, ...buttons, ...labels].every(el =>
          el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight),
      };
    });
    assert.ok(layout.width <= width, `expected at most ${width}px, got ${layout.width}px`);
    assert.ok(layout.fits, `setup overflow at ${width}px`);
    if (width === 620) assert.equal(layout.rows, 1);
    if (width === 316) await setup.getByRole("button", { name: "Private" }).click();
  }
  await setup.getByRole("button", { name: "Multiplayer", pressed: true }).click();
});

test("an early Model click cannot open the picker until models arrive", async t => {
  const { app, page, box, commit } = await open(t, "light");
  const model = page.locator(".composeBar .model");
  await page.keyboard.type("draft");
  await model.evaluate(button => (button as HTMLButtonElement).click());
  await commit();
  assert.ok(await model.isDisabled());
  assert.equal(await box.inputValue(), "draft");
  await app.evaluate(() => (globalThis as any).startEngine());
  await model.click();
  await page.locator(".picker").waitFor();
});

test("a discovered default cannot start a chat until Add succeeds on this computer", async t => {
  const { app, page, box, commit } = await open(t, "light");
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.catalog = {
      providers: [
        { id: "claude", name: "Claude", models: [{ id: "one", name: "One", efforts: [] }] },
        { id: "codex", name: "Codex", models: [{ id: "two", name: "Two", efforts: [] }] },
      ],
      configured: [], accounts: [],
      defaults: { default: { provider: "codex", model: "two" }, efforts: {} },
    };
    engine.startEngine();
  });
  await page.waitForFunction(n => performance.getEntriesByName(n).length, marks.ready);
  await box.fill("Keep this draft");
  const send = page.getByTitle("Send", { exact: true });
  assert.ok(await send.isDisabled());
  await box.press("Enter");
  await page.getByRole("button", { name: "Manage providers" }).click();
  const sheet = page.locator(".sheet");
  const button = (name: string) => sheet.getByRole("button", { name, exact: true });
  assert.equal(await sheet.locator(".providerCard").count(), 0);
  assert.ok(await button("Refresh models").isDisabled());
  await button("Add provider").click();
  const choices = sheet.locator("section").filter({ hasText: "Choose a provider" });
  assert.equal(await choices.locator(".wide").count(), 2);
  assert.equal(await choices.locator(":checked, [aria-checked=true], [aria-selected=true]").count(), 0);
  await button("Claude").click();
  await button("Cancel").click();
  assert.equal(await sheet.locator(".providerCard").count(), 0);
  await button("Add provider").click();
  await button("Claude").click();
  await app.evaluate(() => { (globalThis as any).slowCatalog = true; });
  await button("Use CLI account").click();
  await sheet.locator('.providerCard[data-provider="claude"]').waitFor();
  assert.deepEqual(await app.evaluate(() => (globalThis as any).refreshed), ["claude"]);
  assert.ok(await button("Add provider").isEnabled());
  assert.doesNotMatch(await sheet.innerText(), /New chats start on another provider/);
  await app.evaluate(() => (globalThis as any).failCatalog());
  await sheet.getByText(/Could not refresh models/).waitFor();
  assert.equal(await sheet.locator(".providerCard").count(), 1);
  await button("Refresh models").click();
  await button("Refresh models").waitFor();
  assert.deepEqual(await app.evaluate(() => (globalThis as any).refreshed), ["claude"]);
  assert.equal(await sheet.locator(".providerCard").count(), 1);
  await page.getByTitle("Close settings").click();
  assert.equal(await page.locator(".composeBar .model").innerText(), "One");
  assert.ok(await send.isEnabled());
  assert.equal(await box.inputValue(), "Keep this draft");
  assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), []);
});

test("changing access in an existing thread leaves the provider default alone", async t => {
  const { app, page, box, commit } = await open(t, "light");
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.access = { claude: { provider: "claude", selected: "ask", default: "ask", modes: [
      { id: "ask", kind: "ask", label: "Ask", detail: "Ask first" },
      { id: "plan", kind: "plan", label: "Plan", detail: "Plan first" },
    ] } };
    engine.startEngine([{ id: "9", workspace: "Studio", status: "Idle", title: "Draft", agent: "claude" }]);
  });
  await page.locator(".threadLink").getByText("Draft", { exact: true }).click();
  const defaults = () => page.evaluate(() => JSON.parse(localStorage.getItem("appearance") || "{}").modes?.claude);
  const before = await defaults();
  await box.press("Shift+Tab");
  await page.getByRole("radio", { name: /Plan/ }).click();
  await page.locator(".modeSlots").waitFor({ state: "detached" });
  assert.equal(await app.evaluate(() => (globalThis as any).access.claude.selected), "plan");
  assert.equal(await defaults(), before);
});

test("a CLI-only catalog is discovered after first sign-in and can recover without losing the draft", async t => {
  const { app, page, box, commit } = await open(t, "light");
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.recordAccount = true;
    engine.access = { opencode: { provider: "opencode", default: "ask", selected: "ask", modes: [
      { id: "ask", label: "Ask", detail: "Check before changes" },
      { id: "read", label: "Inspect", detail: "Only read files" },
    ] } };
    engine.catalog = {
      providers: [{ id: "opencode", name: "OpenCode", plan: "OpenCode", bin: ["opencode"], models: [] }],
      accounts: [], configured: [], defaults: {},
    };
    engine.startEngine();
  });
  await page.waitForFunction(n => performance.getEntriesByName(n).length, marks.ready);
  await box.fill("first");
  await page.getByRole("button", { name: "Manage providers" }).click();
  const sheet = page.locator(".sheet");
  const button = (name: string) => sheet.getByRole("button", { name, exact: true });
  await button("Add provider").click();
  await button("OpenCode").click();
  assert.equal(await app.evaluate(() => (globalThis as any).refreshed), undefined);
  await button("Use CLI account").click();
  await sheet.locator('.providerCard[data-provider="opencode"]').waitFor();
  await button("Refresh models").waitFor();
  assert.deepEqual(await app.evaluate(() => (globalThis as any).refreshed), ["opencode"]);
  await sheet.locator(".providerPanel").getByText(/^No models reported/).waitFor();
  await sheet.getByText("1 signed in", { exact: true }).waitFor();
  await sheet.getByLabel("OpenCode access for new threads").waitFor();
  await button("Refresh models").click();
  await sheet.getByText("No models reported by the connected providers.", { exact: true }).waitFor();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.catalog.providers[0].models = [{ id: "remote", name: "Remote", efforts: [] }];
    engine.catalog.providers[0].source = "cli";
  });
  await button("Retry discovery").click();
  await sheet.getByText("As the CLI lists them").waitFor();
  await sheet.getByLabel("OpenCode access for new threads").click();
  await page.getByRole("option", { name: "Inspect" }).click();
  await sheet.getByText("Only read files").waitFor();
  await page.getByTitle("Close settings").click();
  assert.equal(await box.inputValue(), "first");
  await page.getByTitle("Send", { exact: true }).click();
  await page.locator(".composer .send[aria-busy=true]").waitFor();
  assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), ["first"]);
  const payload = await app.evaluate(() => (globalThis as any).payload);
  assert.equal(payload.model, "remote");
  assert.equal(payload.permission_mode, "read");
});

test("an unfinished sign-in stays outside the provider list until explicit recovery", async t => {
  const { app, page, commit } = await open(t, "light");
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.catalog = { configured: [], accounts: [], defaults: {}, providers: [
      { id: "codex", name: "Codex", models: [{ id: "two", name: "Two", efforts: [] }] },
    ] };
    engine.unfinished = [{ id: "old", provider: "codex", name: "Studio" }];
    engine.startEngine();
  });
  await page.getByRole("button", { name: "Manage providers" }).click();
  const sheet = page.locator(".sheet");
  assert.equal(await sheet.locator(".providerCard").count(), 0);
  await sheet.getByRole("button", { name: "Add provider" }).click();
  await sheet.getByRole("button", { name: "Recover Codex Studio" }).click({ timeout: 3000 });
  await sheet.locator('.providerCard[data-provider="codex"]').waitFor();
  assert.equal(await app.evaluate(() => (globalThis as any).recovered), "old");
});

test("a cancelled provider login cannot complete a later Add for the same CLI", async t => {
  const view = await open(t, "light");
  const { app, page, commit } = view;
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.catalog = { configured: [], accounts: [], defaults: {}, providers: [
      { id: "codex", name: "Codex", login: ["login"], models: [{ id: "two", name: "Two", efforts: [] }] },
    ] };
    engine.startEngine();
  });
  await page.getByRole("button", { name: "Manage providers" }).click();
  const sheet = page.locator(".sheet");
  const button = (name: string) => sheet.getByRole("button", { name, exact: true });
  const progress = (request: string, step: string, account_id?: string) => deliver(view, [{
    topic: "accounts://connect", payload: { id: "codex", request, progress: { step, account_id } },
  }]);
  async function start() {
    await button("Add provider").click();
    await button("Codex").click();
    await button("Use CLI account").click();
    const request = await app.evaluate(() => (globalThis as any).loginRequest.request);
    await progress(request, "starting");
    await sheet.getByText("Starting sign-in…", { exact: true }).waitFor();
    return request;
  }
  const first = await start();
  await button("Cancel").click();
  const second = await start();
  await progress(first, "connected", "cancelled");
  assert.equal(await app.evaluate(() => (globalThis as any).confirmed), undefined);
  assert.equal(await sheet.locator(".providerCard").count(), 0);
  assert.ok(await sheet.getByText("Starting sign-in…", { exact: true }).isVisible());
  assert.ok(second && second !== first);
  await progress(second, "connected", "work");
  await sheet.locator('.providerCard[data-provider="codex"]').waitFor();
  assert.deepEqual(await app.evaluate(() => (globalThis as any).confirmed), { account_id: "work", request: second });
});

async function hideDefault(t: TestContext) {
  const { app, page, commit } = await open(t, "light");
  await page.setViewportSize({ width: 1440, height: 850 });
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.pilot = { id: "scout", name: "Scout", role: "Reviews changes", agent: "codex", model: "two" };
    engine.catalog = {
      configured: ["claude", "codex"],
      providers: [
        { id: "claude", name: "Claude", models: [{ id: "one", name: "One", efforts: [] }] },
        { id: "codex", name: "Codex", models: [{ id: "two", name: "Two", efforts: ["low", "high"] }] },
      ],
      defaults: { default: { provider: "codex", model: "two", effort: "high" }, efforts: {} },
    };
    engine.startEngine();
  });
  const model = page.locator(".composeBar .model");
  await model.filter({ hasText: "Two" }).waitFor();
  const settings = async () => {
    await page.getByTitle("Settings", { exact: true }).click();
    await page.locator(".sheet nav").getByText("Providers", { exact: true }).click();
  };
  await settings();
  await page.getByRole("button", { name: "Hide Codex from list" }).click();
  await page.getByTitle("Close settings").click();
  return { app, page, model, settings };
}

test("Pilot DM drafts match the thread composer and grow below an attached image", async t => {
  const { app, page, box, commit } = await open(t, "light");
  await page.setViewportSize({ width: 1600, height: 680 });
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.pilot = { id: "scout", name: "Scout", role: "Reviews changes", agent: "claude", model: "one" };
    engine.startEngine([{ id: "1", title: "Review", workspace: "Studio", status: "Idle" }]);
  });
  // A short Pilot draft now shares the thread's one-line pill, including its responsive control row.
  const measure = async (width: number) => {
    await page.locator(".chat:not(.new)").evaluate((chat, w) => {
      chat.style.boxSizing = "content-box";
      chat.style.maxWidth = w + "px";
    }, width);
    await box.fill("Review this");
    const short = await box.evaluate(el => {
      const composer = el.closest(".composer")!;
      const frame = composer.getBoundingClientRect();
      const style = getComputedStyle(composer);
      const controls = [...composer.querySelectorAll("textarea, .add, .model, .send")].map(item => {
        const rect = item.getBoundingClientRect();
        return [rect.top - frame.top, rect.height];
      });
      return { height: frame.height, controls, radius: style.borderRadius, fill: style.backgroundColor };
    });
    await box.fill("Review this\nCheck spacing\nSuggest edits");
    const draft = (await box.boundingBox())!;
    assert.ok(draft.height > short.controls[0][1]);
    assert.equal(await box.evaluate(el => el.scrollHeight), draft.height);
    return { short, height: draft.height };
  };
  await page.locator(".threadLink").getByText("Review", { exact: true }).click();
  const narrow = await measure(500);
  const wide = await measure(620);
  assert.equal(wide.short.height, 44);
  assert.ok(narrow.short.height > wide.short.height);
  await page.getByTitle("Workspace", { exact: true }).click();
  // The model button occupies its space from the first DM render, even on the first visit to a Pilot.
  await page.evaluate(() => {
    const observer = new MutationObserver(() => {
      if (!document.querySelector(".profile")) return;
      observer.disconnect();
      (window as any).modelAtOpen = !!document.querySelector(".composer .model");
    });
    observer.observe(document.body, { childList: true, subtree: true });
  });
  await page.locator(".sidebar").getByText("Scout", { exact: true }).click();
  await page.locator(".profile").waitFor();
  assert.equal(await page.evaluate(() => (window as any).modelAtOpen), true);
  await attachPicture({ page, box });
  for (const [width, thread] of [[500, narrow], [620, wide]] as const) {
    assert.deepEqual(await measure(width), thread);
    const draft = (await box.boundingBox())!;
    const strip = (await page.locator(".draftImages").boundingBox())!;
    assert.ok(strip.y + strip.height <= draft.y);
  }
});

test("Pilot Details, DM and editor offer only visible alternatives to a hidden provider", async t => {
  const { app, page, settings } = await hideDefault(t);
  await page.getByTitle("Workspace", { exact: true }).click();
  // The Workspace page's Starter Team asks for its packs. Its pack drawn is that answer landed and taken, as it lands
  // first on a slower computer: an answer that was no list crashed the page there.
  await page.getByText("Review crew", { exact: true }).waitFor({ timeout: 10_000 });
  await page.locator(".sidebar").getByText("Scout", { exact: true }).click();
  await page.locator(".profile").waitFor();
  const details = page.getByRole("button", { name: "Details", exact: true });
  await details.click();
  await details.click();
  await page.locator(".profile").waitFor();
  const effort = page.getByRole("button", { name: "Model and effort" });
  const picker = page.locator(".menu.picker");
  async function checkAlternatives() {
    await picker.waitFor();
    assert.deepEqual(await picker.locator(".pickProvider h4").allTextContents(), ["Claude"]);
    assert.deepEqual(await picker.locator(".modelRow button").allTextContents(), ["One"]);
    assert.equal(await picker.locator(".effortTrack").count(), 0);
    await page.keyboard.press("Escape");
    await picker.waitFor({ state: "hidden" });
  }
  await effort.click();
  await checkAlternatives();
  await page.locator(".composeBar .model").click();
  await checkAlternatives();
  await page.locator(".profile").getByRole("button", { name: "Edit", exact: true }).click();
  await page.locator(".pilotSheet .modelEffort").click();
  await checkAlternatives();
  await page.keyboard.press("Escape");
  await page.locator(".pilotSheet").waitFor({ state: "hidden" });
  await settings();
  await page.getByText("Add provider", { exact: true }).click();
  await page.getByRole("button", { name: "Restore Codex" }).click();
  await page.getByTitle("Close settings").click();
  await effort.click();
  await picker.locator(".effortTrack").waitFor();
  await picker.locator(".pickModel").click();
  assert.deepEqual(await picker.locator(".pickProvider h4").allTextContents(), ["Claude", "Codex"]);
  assert.equal(await picker.locator("[data-current]").innerText(), "Two");
});

test("new chats skip a hidden default and guide restoration when every provider is hidden", async t => {
  const { page, model, settings } = await hideDefault(t);
  assert.equal(await model.innerText(), "One");
  await settings();
  await page.getByRole("button", { name: "Hide Claude from list" }).click();
  await page.getByTitle("Close settings").click();
  await page.locator(".composer textarea").fill("Keep this draft");
  assert.ok(await page.getByTitle("Send", { exact: true }).isDisabled());
  assert.match(await page.locator(".welcome").innerText(), /Settings.*Providers.*Add provider.*Restore/);
  await page.getByRole("button", { name: "Manage providers" }).click();
  await page.getByText("Add provider", { exact: true }).click();
  await page.getByRole("button", { name: "Restore Codex" }).click();
  await page.getByTitle("Close settings").click();
  assert.match(await model.innerText(), /Two/);
  assert.ok(await page.getByTitle("Send", { exact: true }).isEnabled());
  assert.equal(await page.locator(".composer textarea").inputValue(), "Keep this draft");
});

test("only a selected thread chip sends its uid, including after a failed send", async t => {
  const { app, page, box, commit } = await open(t, "light");
  await commit();
  await app.evaluate(() => (globalThis as any).startEngine([{
    id: "2", thread_uid: "stable", title: "Review @thread:7", workspace: "Studio", branch: "main", status: "Idle",
  }]));
  await page.waitForFunction(n => performance.getEntriesByName(n).length, marks.ready);
  await box.fill("settle @rev");
  await page.locator(".suggest").getByText("Review @thread:7", { exact: true }).click();
  const chip = page.getByRole("button", { name: "Remove thread Review @thread:7" });
  assert.equal(await chip.count(), 1);
  const send = async (n: number) => {
    await page.getByTitle("Send", { exact: true }).click();
    await page.waitForFunction(() => !document.querySelector<HTMLButtonElement>(".composer .send")?.disabled);
    assert.equal(await app.evaluate(() => (globalThis as any).sends.length), n);
    return app.evaluate(() => (globalThis as any).payload);
  };
  const picked = await send(1);
  assert.deepEqual(picked.mentions, [{ thread_uid: "stable" }]);
  assert.match(picked.text, /@thread:2/);
  await chip.click();
  await box.fill(picked.text);
  assert.deepEqual((await send(2)).mentions ?? [], []);
});

test("moving the caret into an earlier mention after handoff completes it in place", async t => {
  const { app, page, box, commit } = await open(t, "light");
  await page.keyboard.type("@ma rest");
  await commit();
  await app.evaluate(() => (globalThis as any).startEngine());
  await page.waitForFunction(n => performance.getEntriesByName(n).length, marks.ready);
  const suggestion = page.getByText("main.ts", { exact: true });
  assert.equal(await suggestion.count(), 0);
  for (let i = 0; i < 5; i++) await page.keyboard.press("ArrowLeft");
  await suggestion.waitFor();
  await page.keyboard.press("Tab");
  assert.equal(await box.inputValue(), "@main.ts  rest");
});

for (const when of ["before commit", "after commit", "removed"]) {
  test("changing an image after Enter cancels the queued send: " + when, async t => {
    const { app, page, box, commit } = await open(t, "light");
    if (when !== "before commit") await commit();
    await page.keyboard.type("check");
    if (when !== "removed") await page.keyboard.press("Enter");
    await box.evaluate(el => {
      const data = new DataTransfer();
      data.items.add(new File(["image"], "image.png", { type: "image/png" }));
      el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true }));
    });
    if (when === "before commit") await commit();
    await page.locator(".draftImages img").waitFor();
    if (when === "removed") {
      await page.keyboard.press("Enter");
      await page.getByRole("button", { name: "Remove image.png" }).click();
    }
    await app.evaluate(() => (globalThis as any).startEngine());
    await page.waitForFunction(n => performance.getEntriesByName(n).length, marks.ready);
    await page.evaluate(() => new Promise<void>(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))));
    assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), []);
    assert.equal(await box.inputValue(), "check");
    await box.press("Enter");
    await page.getByText("Test refusal").waitFor();
    assert.deepEqual(await app.evaluate(() => (globalThis as any).sends),
      [when === "removed" ? "check" : "check\n@/studio/image.png"]);
  });
}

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

test("a replacement draft keeps even a shared prefix when dispatch succeeds", async t => {
  const { app, page, box, commit } = await open(t, "light");
  await page.keyboard.type("first");
  await page.keyboard.press("Enter");
  await commit();
  await app.evaluate(() => (globalThis as any).startEngine());
  await page.waitForFunction(n => performance.getEntriesByName(n).length, marks.ready);
  await box.selectText();
  await page.keyboard.type("first draft");
  await app.evaluate(() => (globalThis as any).finish());
  await page.getByPlaceholder("Send a follow-up…").waitFor();
  assert.equal(await box.inputValue(), "first draft");
  assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), ["first"]);
});

test("a human channel post needs no provider while a new coding thread still does", async t => {
  const { app, page, box, commit } = await open(t, "light");
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.channels = [{ id: "n4", title: "Design" }];
    engine.catalog = { configured: [], providers: [], defaults: {} };
    engine.startEngine([]);
  });
  await page.getByText("Add a provider to start", { exact: true }).waitFor();
  await box.fill("Keep this draft");
  assert.ok(await page.locator(".composer .send").isDisabled());
  await page.getByTitle("Workspace", { exact: true }).click();
  await page.getByText("Design", { exact: true }).first().click();
  await page.locator("header").getByText("Design", { exact: true }).waitFor();
  await box.fill("Hi everyone");
  await page.locator(".composer .send:enabled").click({ timeout: 2000 });
  await page.waitForFunction(() => !document.querySelector<HTMLTextAreaElement>(".composer textarea")?.value);
  const post = await app.evaluate(() => (globalThis as any).post);
  assert.equal(post.thread, "4");
  assert.equal(post.text, "Hi everyone");
  assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), []);
});

async function threadPair(t: TestContext, delayDetail = false, working = false) {
  const { app, page, box, commit } = await open(t, "light");
  // A small CI display can clamp the native window until the 440px sidebar leaves no room for the title.
  await page.setViewportSize({ width: 1440, height: 800 });
  await commit();
  await app.evaluate((_, { delay, working }) => {
    const engine = globalThis as any;
    if (delay) {
      engine.catalog = { configured: ["claude"], providers: [{ id: "claude", name: "Test", models: [
        { id: "one", name: "One", efforts: [] }, { id: "two", name: "Two", efforts: [] },
      ] }], defaults: {} };
      engine.detailGate = new Promise((resolve, reject) => {
        engine.releaseDetail = resolve;
        engine.failDetail = () => reject(Error("Detail unavailable"));
      });
    }
    engine.startEngine(["1", "2"].map(id => ({
      id, thread_uid: "uid-" + id, machine_transport: "local", title: "Thread " + id, workspace: "Studio", branch: "main", status: working ? "Working" : "Idle",
    })));
  }, { delay: delayDetail, working });
  const visit = async (id: string) => {
    const title = "Thread " + id;
    await page.locator(".threadLink").getByText(title, { exact: true }).click();
    await page.locator("header").getByText(title, { exact: true }).waitFor();
  };
  return { app, page, box, visit };
}

test("words after a live step stay in their own paragraph while the store catches up", async t => {
  const { app, page, visit } = await threadPair(t, false, true);
  await app.evaluate(() => {
    (globalThis as any).messages = [{ id: 1, role: "user", kind: "text", body: "Check the result" }];
  });
  await visit("1");
  await page.locator(".transcript .prompt").waitFor();
  const answer = page.locator(".transcript article.streaming");
  await app.evaluate(({ BrowserWindow }) => {
    const win = BrowserWindow.getAllWindows()[0];
    for (const event of [
      { type: "text", delta: "Checking now." },
      { type: "step", label: "Read", target: "result.txt" },
      { type: "text", delta: "The result is ready." },
    ]) win.webContents.send("event", { topic: "thread://event", payload: { thread_id: "1", event } });
  });
  await answer.filter({ hasText: "The result is ready." }).waitFor();
  assert.equal(await answer.textContent(), "The result is ready.");
  const live = await answer.elementHandle();
  await app.evaluate(({ BrowserWindow }) => {
    const { messages } = globalThis as any;
    messages.push({ id: 2, role: "agent", kind: "text", body: "Checking now." },
      { id: 3, role: "agent", kind: "step", body: JSON.stringify({ type: "step", label: "Read", target: "result.txt" }) });
    BrowserWindow.getAllWindows()[0].webContents.send("event", { topic: "thread://messages", payload: { thread_id: "1" } });
  });
  await page.locator(".steps.live").getByText("Checking now.").waitFor();
  assert.ok(await answer.evaluate((el, before) => el === before, live));
  assert.equal(await answer.textContent(), "The result is ready.");
});

async function loadingThread(t: TestContext, steer = false) {
  const pair = await threadPair(t, true, steer);
  const { app, page, box, visit } = pair;
  await visit("1");
  await page.locator(".composeBar .model").filter({ hasText: "One" }).waitFor();
  await box.fill("first");
  if (steer) await page.getByTitle("Send", { exact: true }).click();
  else await box.press("Enter");
  const release = async () => {
    assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), []);
    await app.evaluate(() => (globalThis as any).releaseDetail());
    await page.locator(".composeBar .model").filter({ hasText: "Two" }).waitFor();
    // Let the effect that consumes the newly loaded detail commit before checking the bridge.
    await page.evaluate(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))));
  };
  return { ...pair, release };
}

test("one Git project spans computers in a flat list while each thread keeps its own computer", async t => {
  const { app, page, commit } = await open(t, "light");
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.skipped = true;
    engine.catalog = { providers: [], configured: [], defaults: {} };
    engine.localForm = "laptop";
    engine.hosts = [{ key: "pc", name: "Desk", form: "desktop", online: true }];
    const mac = { workspace: "atlas", repo: "git:github.com/team/atlas", status: "Idle",
      machine_name: "Studio Mac", machine_transport: "local", folder: "/Users/test/code/checkout" };
    const pc = { ...mac, folder: "", copy: true, machine_key: "pc", machine_name: "Desk", machine_transport: "direct" };
    engine.startEngine([
      { ...pc, id: "1", title: "Windows build" },
      { ...mac, id: "2", title: "Mac review" },
      { ...mac, id: "3", title: "Fork work", folder: "/work/fork", repo: "git:github.com/other/atlas" },
    ]);
  });
  const titles = page.locator(".threadLink .rowTitle");
  await titles.last().waitFor();
  const headers = page.locator(".projectGroup");
  // Sharing a repository does not opt the person into visual grouping.
  assert.equal(await headers.count(), 0);
  assert.deepEqual(await page.locator(".threadLink .rowMeta:first-child .grow").allTextContents(), ["atlas", "atlas", "atlas"]);
  await titles.first().click();
  await page.locator("header").getByText("Windows build", { exact: true }).waitFor({ timeout: 3000 });
  assert.equal(await page.locator(".threadLink .rowMeta:first-child .grow").first().innerText(), "atlas");
  await page.getByTitle("Thread options").click();
  await page.getByText("Group by project", { exact: true }).click();
  assert.deepEqual(await headers.allTextContents(), ["team/atlas", "other/atlas"]);
  const group = page.locator("details").filter({ has: page.getByText("team/atlas", { exact: true }) });
  assert.deepEqual(await group.locator(".rowTitle").allTextContents(), ["Windows build", "Mac review"]);
  const hosts = group.locator(".threadLink .rowMeta:last-child");
  assert.deepEqual(await hosts.allInnerTexts(), ["Desk", "Studio Mac"]);
  await hosts.last().locator('svg path[d^="M232,168h-8V72"]').waitFor();
  assert.match(await hosts.first().locator("svg path").first().getAttribute("d") || "", /^M208,40H48A24/);
  await headers.first().click();
  assert.deepEqual(await page.locator(".threadLink:visible .rowTitle").allTextContents(), ["Fork work"]);
  await headers.first().click();
  await page.getByTitle("Thread options").click();
  await page.getByText("Group by project", { exact: true }).click();
  assert.equal(await headers.count(), 0);
  assert.equal(await page.evaluate(() => localStorage.getItem("groupByProject")), "off");
  assert.deepEqual(await titles.allTextContents(), ["Windows build", "Mac review", "Fork work"]);
});

test("linked sidebar rows show computer names, forms and offline state without outlines or folders", async t => {
  const { app, page, commit } = await open(t, "light");
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.catalog = { providers: [], configured: [], defaults: {} };
    engine.hosts = [
      { key: "oak", name: "Studio", form: "monitor", online: true },
      { key: "ash", name: "Studio", form: "laptop", online: false },
      { key: "elm", name: "Studio", form: null, online: true },
    ];
    const copy = { workspace: "Studio", copy: true, status: "Idle", machine_name: "Studio", machine_transport: "relay" };
    engine.startEngine([
      { ...copy, id: "1", title: "Build", machine_key: "ash" },
      { ...copy, id: "2", title: "Review", machine_key: "oak" },
      { ...copy, id: "3", title: "Plan", machine_key: "elm" },
      { ...copy, id: "4", title: "Unresolved", machine_key: null },
      { id: "5", title: "Local", workspace: "Studio", status: "Idle" },
      { ...copy, id: "6", title: "Unnamed", machine_name: null, machine_key: null },
    ]);
  });
  await page.getByTitle("Account", { exact: true }).click();
  await page.getByText("2 of 4 computers online").waitFor();
  await page.keyboard.press("Escape");
  const row = (title: string) => page.locator(".threadRow").filter({ has: page.getByText(title, { exact: true }) });
  const host = (title: string) => row(title).locator(".rowMeta").last();
  const icon = (title: string) => host(title).locator("svg path").first().getAttribute("d");
  for (const title of ["Build", "Review", "Plan", "Unresolved", "Local", "Unnamed"]) {
    assert.deepEqual(await row(title).evaluate(r => {
      const s = getComputedStyle(r);
      return [s.boxShadow, s.animationName, s.borderWidth];
    }), ["none", "none", "0px"], title);
    // Only the offline computer adds a second glyph beside its hardware icon.
    assert.equal(await host(title).locator("svg").count(), title === "Build" ? 2 : 1, title);
  }
  assert.match(await icon("Build") || "", /^M232,168h-8V72/, "offline laptop");
  assert.match(await icon("Review") || "", /^M208,40H48A24/, "monitor");
  assert.match(await icon("Plan") || "", /^M224,72H208V64/, "generic computer");
  assert.equal(await icon("Unresolved"), await icon("Plan"));
  assert.equal(await icon("Local"), await icon("Review"));
  assert.equal(await host("Build").innerText(), "Studio");
  const offline = host("Build").getByRole("img", { name: "Computer is offline" });
  assert.equal(await offline.getAttribute("title"), "Computer is offline");
  assert.equal(await offline.locator("svg").count(), 1);
  for (const title of ["Review", "Plan", "Unresolved"])
    assert.equal(await host(title).innerText(), "Studio", title);
  assert.equal(await host("Local").innerText(), "This computer");
  assert.equal(await host("Unnamed").innerText(), "Another computer");
  assert.equal(await page.locator('.threadRow svg path[d^="M216,72H130"]').count(), 0, "no folder glyph");
  assert.equal(await page.locator(".threadRow .rowMeta .grow[title]").count(), 0, "no folder tooltip");
  for (const title of ["Build", "Unresolved"])
    assert.match(await row(title).locator(".threadLink").ariaSnapshot(), /Studio.*Studio/);
  assert.equal(await row("Local").locator(".sr-only").count(), 0);
});

async function remoteComposer(t: TestContext, fresh = false, git = false) {
  const view = await open(t, "light");
  const { app, page, commit } = view;
  await page.setViewportSize({ width: 1440, height: 800 });
  await commit();
  await app.evaluate((_, { fresh, git }) => {
    const engine = globalThis as any;
    engine.fresh = fresh;
    if (git) {
      engine.origin = "github.com/team/atlas";
      engine.clones = [
        { name: "atlas", remote: "github.com/fork/atlas", path: "/wrong/atlas" },
        { name: "checkout", remote: engine.origin, path: "D:/Work/checkout" },
      ];
    }
    engine.hosts = [
      { key: "pine", name: "Pine", online: false, providers: [{ id: "claude" }] },
      { key: "unreported", name: "Studio", online: true },
      { key: "birch", name: "Birch", online: true, providers: [{ id: "claude" }] },
    ];
    const speeds = [{ id: "fast", name: "Fast", desc: "Higher rate" }];
    engine.catalog = { configured: ["codex"], providers: [
      { id: "codex", name: "Codex", models: [{ id: "other", name: "Other", efforts: ["high"], speeds }] },
    ], defaults: { efforts: {} } };
    const host = { providers: [
      { id: "claude", name: "Claude", models: [{ id: "two", name: "Two", efforts: ["high"], speeds }, { id: "three", name: "Three", efforts: ["high"], speeds }] },
    ] };
    engine.machineModels = { birch: host, pine: host };
    engine.detailGate = Promise.resolve();
    engine.startEngine([
      { id: "3", title: "Offline", workspace: "Studio", status: "Idle", machine_transport: "relay", machine_key: "pine", machine_name: "Pine" },
      { id: "1", title: "Remote", workspace: "Studio", status: "Idle", machine_transport: "direct", machine_key: "birch", machine_name: "Birch" },
      { id: "2", title: "Unlisted", workspace: "Studio", status: "Idle", machine_transport: "relay", machine_key: "gone", machine_name: "Birch" },
    ]);
  }, { fresh, git });
  const model = page.locator(".composeBar .model");
  await model.filter({ hasText: "Other" }).waitFor();
  const target = async (name: string) => {
    await page.getByRole("group", { name: "Where it runs" }).locator("button").nth(1).click();
    await page.getByText(name, { exact: true }).filter({ visible: true }).last().click();
  };
  return { ...view, model, target };
}

test("a pinned thread reads the successful model after its child finishes", async t => {
  const view = await remoteComposer(t);
  const { app, page, model } = view;
  await page.locator(".threadLink").getByText("Remote", { exact: true }).click();
  await model.filter({ hasText: "Two" }).waitFor({ timeout: 3000 });
  await app.evaluate(() => {
    (globalThis as any).machineModels.birch.current = { agent: "claude", model: "three", effort: "high" };
  });
  await deliver(view, [{ topic: "peers://device_done", payload: {
    thread_id: 9, task_id: "child", peer_key: "birch", ok: true,
  } }]);
  await model.filter({ hasText: "Three" }).waitFor({ timeout: 3000 });
});

test("one project uses the selected computer's matching checkout even with a slow peer and a fork", async t => {
  const { app, page, box, target } = await remoteComposer(t, false, true);
  const setup = page.getByRole("group", { name: "Where it runs" });
  await page.getByText("What should we build in atlas?", { exact: true }).waitFor({ timeout: 3000 });
  await target("Birch");
  await setup.getByText("atlas", { exact: true }).waitFor({ timeout: 3000 });
  assert.doesNotMatch(await setup.innerText(), /studio|checkout|other-project/i);
  // The fixture holds the first send so the in-flight state can be observed.
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.nextSend = new Promise(resolve => engine.sendStarted = resolve);
  });
  await box.fill("first");
  await box.press("Enter");
  await page.locator(".composer .send[aria-busy=true]").waitFor({ timeout: 3000 });
  await app.evaluate(() => (globalThis as any).nextSend);
  const sent = await app.evaluate(() => (globalThis as any).payload);
  assert.equal(sent.machine, "birch");
  assert.equal(sent.project, "D:/Work/checkout");
  assert.equal(sent.project_remote, "github.com/team/atlas");
});

test("a repository only on a linked computer is offered once and starts in that computer's checkout", async t => {
  const { app, page, box } = await remoteComposer(t);
  await app.evaluate(() => {
    const comet = { name: "comet", remote: "github.com/team/comet" };
    (globalThis as any).clones = [{ ...comet, path: "D:/Work/comet" }, { ...comet, path: "D:/Work/comet-2" },
      { name: "loose", remote: null, path: "D:/loose" }];
  });
  const setup = page.getByRole("group", { name: "Where it runs" });
  await setup.locator("button").first().click();
  const choices = page.locator('.menu[aria-label="Repository"] .item');
  await choices.filter({ hasText: "comet" }).waitFor({ timeout: 3000 });
  assert.deepEqual(await choices.filter({ hasText: /comet|loose|Studio/ }).allTextContents(), ["Studio", "cometBirch"]);
  await choices.filter({ hasText: "comet" }).click();
  await page.getByText("What should we build in comet?", { exact: true }).waitFor({ timeout: 3000 });
  assert.equal(await setup.locator("button").nth(1).innerText(), "Birch");
  await setup.locator("button").nth(1).click();
  const here = page.locator('.menu[aria-label="Computer"] .item').filter({ hasText: "This computer" });
  // textContent, as the other menu rows here: innerText puts the hint on its own line.
  assert.equal(await here.textContent(), "This computerOpen this repo there first");
  assert.equal(await here.isDisabled(), true);
  await page.keyboard.press("Escape");
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.nextSend = new Promise(resolve => engine.sendStarted = resolve);
  });
  await box.fill("first");
  await box.press("Enter");
  await page.locator(".composer .send[aria-busy=true]").waitFor({ timeout: 3000 });
  await app.evaluate(() => (globalThis as any).nextSend);
  const sent = await app.evaluate(() => (globalThis as any).payload);
  assert.deepEqual([sent.machine, sent.project, sent.project_remote], ["birch", "D:/Work/comet", "github.com/team/comet"]);
});

test("a repository on both computers is one choice, and a fork elsewhere is named by its owner", async t => {
  const { page } = await remoteComposer(t, false, true);
  const setup = page.getByRole("group", { name: "Where it runs" });
  await setup.getByText("atlas", { exact: true }).click({ timeout: 3000 });
  const choices = page.locator('.menu[aria-label="Repository"] .item').filter({ hasText: "atlas" });
  await choices.nth(1).waitFor({ timeout: 3000 });
  assert.deepEqual(await choices.allTextContents(), ["team/atlas", "fork/atlasBirch"]);
});

test("one project refuses a stale checkout when only a fork remains and keeps the draft", async t => {
  const { app, page, box, target } = await remoteComposer(t, false, true);
  await page.getByText("What should we build in atlas?", { exact: true }).waitFor({ timeout: 3000 });
  await target("Birch");
  await box.fill("keep this draft");
  await page.locator(".composer .send:enabled").waitFor({ timeout: 3000 });
  await app.evaluate(() => (globalThis as any).clones.pop());
  await box.press("Enter");
  await page.getByText(/choose.*computer again/i).waitFor({ timeout: 3000 });
  assert.equal(await app.evaluate(() => (globalThis as any).payload), undefined);
  assert.equal(await box.inputValue(), "keep this draft");
});

test("one project offers each matching checkout and never offers an unrelated work folder", async t => {
  const { app, page, box } = await remoteComposer(t, false, true);
  const setup = page.getByRole("group", { name: "Where it runs" });
  await setup.getByText("atlas", { exact: true }).waitFor({ timeout: 3000 });
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.clones.push({ name: "second", path: "/work/second", remote: engine.origin });
  });
  await setup.locator("button").nth(1).click();
  const row = page.getByRole("button", { name: "Birch", exact: true });
  await row.nth(1).waitFor({ timeout: 3000 });
  assert.deepEqual(await row.allTextContents(), ["BirchD:/Work/checkout", "Birch/work/second"]);
  const menu = page.locator('.menu[aria-label="Computer"]');
  await page.waitForFunction(() => document.querySelector('.menu[aria-label="Computer"]')?.getAnimations().length === 0);
  const bottom = await setup.evaluate(el => el.getBoundingClientRect().bottom);
  assert.ok(await menu.evaluate(el => el.getBoundingClientRect().top) >= bottom, "the menu leaves the heading and setup visible");
  await row.nth(1).click();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.nextSend = new Promise(resolve => engine.sendStarted = resolve);
  });
  await box.fill("first");
  await box.press("Enter");
  await page.locator(".composer .send[aria-busy=true]").waitFor({ timeout: 3000 });
  await app.evaluate(() => (globalThis as any).nextSend);
  assert.equal(await app.evaluate(() => (globalThis as any).payload.project), "/work/second");
});

for (const change of ["computer", "project"]) {
  test("a queued local draft requires a fresh Enter after changing " + change, async t => {
    const { app, page, box, commit } = await open(t, "light");
    await commit();
    await app.evaluate(() => {
      const engine = globalThis as any;
      engine.waitSettings = true;
      engine.skipped = true;
      engine.localProjects = [
        { name: "Studio", path: "/studio", remote: "github.com/team/atlas" },
        { name: "Fork", path: "/fork", remote: "github.com/fork/atlas" },
        { name: "Other", path: "/other", remote: "github.com/team/other" },
      ];
      engine.hosts = [{ key: "birch", name: "Birch", online: true, providers: [{ id: "claude" }] }];
      engine.machineModels = { birch: { providers: [
        { id: "claude", name: "Claude", models: [{ id: "host-only", name: "Host", efforts: [] }] },
      ], effort_labels: {}, current: null } };
      engine.clones = [{ name: "work", remote: "github.com/team/atlas", path: "/work" }];
      engine.catalog = { configured: ["claude"], providers: [
        { id: "claude", name: "Claude", models: [{ id: "one", name: "One", efforts: [] }] },
      ], defaults: {} };
      engine.startEngine([]);
    });
    const setup = page.getByRole("group", { name: "Where it runs" });
    await setup.getByText("atlas", { exact: true }).waitFor({ timeout: 3000 });
    await app.evaluate(() => {
      const engine = globalThis as any;
      engine.nextSend = new Promise(resolve => engine.sendStarted = resolve);
    });
    await box.fill("first");
    await box.press("Enter");
    await setup.locator("button").nth(change === "computer" ? 1 : 0).click();
    const target = change === "computer" ? "Birch" : "other";
    await page.getByRole("button", { name: target, exact: true }).click({timeout: 3000});
    await setup.getByText(target, { exact: true }).waitFor({ timeout: 3000 });
    await app.evaluate(() => (globalThis as any).releaseSettings());
    await page.waitForFunction(n => performance.getEntriesByName(n).length, marks.ready);
    assert.equal(await box.inputValue(), "first");
    assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), []);
    await box.press("Enter");
    await page.locator(".composer .send[aria-busy=true]").waitFor({ timeout: 3000 });
    await app.evaluate(() => (globalThis as any).nextSend);
    const payload = await app.evaluate(() => (globalThis as any).payload);
    assert.equal(payload.project, change === "computer" ? "/work" : "/other");
    assert.equal(payload.model, change === "computer" ? "host-only" : "one");
  });
}

async function localClones(t: TestContext, hold = false) {
  const view = await open(t, "light");
  const { app, commit } = view;
  await commit();
  await app.evaluate((_, hold) => {
    const engine = globalThis as any;
    engine.skipped = true;
    engine.holdCheckouts = hold;
    engine.localProjects = [
      { name: "Studio", path: "/studio", remote: "github.com/team/atlas" },
      { name: "Fork", path: "/fork", remote: "github.com/fork/atlas" },
      { name: "Work", path: "/work", remote: "github.com/team/atlas" },
    ];
    engine.startEngine([{ id: "1", title: "Recent", workspace: "atlas", repo: "git:github.com/team/atlas", folder: "/work",
      status: "Idle", machine_name: "Desk", machine_transport: "local", last_at_ms: Date.now() }]);
  }, hold);
  return view;
}

test("Enter during checkout lookup waits for the most recent local clone", async t => {
  const { app, page, box } = await localClones(t, true);
  await page.getByTitle("/studio", { exact: true }).waitFor();
  await box.fill("first");
  await box.press("Enter");
  await app.evaluate(() => (globalThis as any).finishCheckouts());
  await page.locator(".composer .send[aria-busy=true]").waitFor();
  const payload = await app.evaluate(() => (globalThis as any).payload);
  assert.equal(payload.project, "/work");
  assert.equal(payload.project_remote, "github.com/team/atlas");
});

test("Refresh cannot retarget a picked repository to a same-name fork", async t => {
  const { app, page, box } = await localClones(t);
  const setup = page.getByRole("group", { name: "Where it runs" });
  await setup.getByTitle("/work", { exact: true }).click();
  await page.locator('.menu[aria-label="Repository"] .item').first().click();
  await box.fill("keep this draft");
  await app.evaluate(() => {
    (globalThis as any).localProjects[2].remote = "github.com/fork/atlas";
  });
  await page.getByTitle("Refresh", { exact: true }).click();
  await page.getByText("The checkout changed. Choose the project again.", { exact: true }).waitFor({ timeout: 3000 });
  await box.press("Enter");
  assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), []);
  assert.equal(await box.inputValue(), "keep this draft");
  await setup.locator("button").first().click();
  await page.locator('.menu[aria-label="Repository"] .item').first().click();
  await setup.getByTitle("/studio", { exact: true }).waitFor();
  await page.locator(".composer .send:enabled").waitFor();
});

test("the local checkout displayed before any pick is the one sent with its repository", async t => {
  const { app, page, box } = await localClones(t);
  await page.getByRole("group", { name: "Where it runs" }).getByTitle("/work", { exact: true }).waitFor();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.nextSend = new Promise(resolve => engine.sendStarted = resolve);
  });
  await box.fill("first");
  await box.press("Enter");
  await app.evaluate(() => (globalThis as any).nextSend);
  const payload = await app.evaluate(() => (globalThis as any).payload);
  assert.equal(payload.project, "/work");
  assert.equal(payload.project_remote, "github.com/team/atlas");
});

test("placement controls cannot lose the draft when a pending send fails", async t => {
  const { page, box, finish } = await pendingSend(t, "new");
  const worktree = page.getByTitle("Run in a new git worktree");
  if (await worktree.isEnabled()) await worktree.click();
  await finish(false);
  assert.equal(await box.inputValue(), "first");
  assert.ok(await worktree.isEnabled());
});

// Contract change: the picker lists one row per repository, so two local checkouts of team/atlas are one choice
// (earlier this test expected a row per checkout). The checkout is picked in the computer step, most recent first.
test("the project picker shows one row per repository and the computer step picks this computer's checkout", async t => {
  const { page } = await localClones(t);
  const setup = page.getByRole("group", { name: "Where it runs" });
  // Before any pick, the first repository starts in its most recent checkout too.
  await setup.getByTitle("/work", { exact: true }).waitFor({ timeout: 3000 });
  await setup.getByText("atlas", { exact: true }).click({ timeout: 3000 });
  const choices = page.locator('.menu[aria-label="Repository"] .item');
  assert.deepEqual((await choices.allTextContents()).slice(0, 2), ["team/atlas", "fork/atlas"]);
  await choices.nth(1).click();
  await setup.getByTitle("/fork", { exact: true }).waitFor({ timeout: 3000 });
  await setup.locator("button").first().click();
  await choices.first().click();
  await setup.getByTitle("/work", { exact: true }).waitFor({ timeout: 3000 });
  await setup.locator("button").nth(1).click();
  const here = page.locator('.menu[aria-label="Computer"] .item').filter({ hasText: "This computer" });
  // Most recent first, as the choice itself starts there.
  assert.deepEqual(await here.allTextContents(), ["This computer/work", "This computer/studio"]);
  await here.last().click();
  await setup.getByTitle("/studio", { exact: true }).waitFor({ timeout: 3000 });
});

test("only a local picker can write a speed, including when a remote thread is offline", async t => {
  const { app, page, model, target } = await remoteComposer(t);
  const speed = page.getByRole("radiogroup", { name: "Speed" });
  const writes = () => app.evaluate(() => (globalThis as any).speedWrites);
  await model.click();
  // A hidden Windows window can deliver its first stable frame well after the picker opens.
  await page.waitForFunction(() => document.querySelector(".picker")?.getAnimations().length === 0);
  await speed.getByRole("radio", { name: /Fast/ }).click({ timeout: 3000 });
  await page.keyboard.press("Escape");
  const local = [{ provider: "codex", model: "other", speed: "fast", machine: "local", thread_id: undefined }];
  assert.deepEqual(await writes(), local);
  for (const name of ["Birch", "Remote", "Offline"]) {
    if (name === "Birch") await target(name);
    else {
      await page.locator(".threadLink").getByText(name, { exact: true }).click();
      await page.locator("header").getByText(name, { exact: true }).waitFor();
    }
    if (name === "Offline") {
      // No live catalog means no model or speed controls for a remote thread.
      await model.waitFor({ state: "hidden", timeout: 3000 });
      assert.equal(await speed.count(), 0);
      assert.deepEqual(await writes(), local);
      continue;
    }
    await model.filter({ hasText: "Two" }).click({ timeout: 3000 });
    await page.locator(".picker .pickModel").waitFor({ timeout: 3000 });
    assert.equal(await speed.count(), 0, name);
    await page.keyboard.press("Escape");
    assert.deepEqual(await writes(), local);
  }
});

test("new remote sends use only the host offers and leave local choices alone", async t => {
  const { app, page, box, model, target } = await remoteComposer(t);
  await target("Birch");
  await model.filter({ hasText: "Two" }).waitFor({ timeout: 3000 });
  await model.click();
  // The current pick opens effort first. Change models to exercise the default write guard.
  await page.locator(".picker .pickModel").click();
  const rows = page.locator(".picker .modelRow button.grow");
  await rows.first().waitFor();
  assert.deepEqual(await page.locator(".pickProvider h4").allTextContents(), ["Claude"]);
  assert.deepEqual(await rows.allTextContents(), ["Two", "Three"]);
  await rows.filter({ hasText: "Three" }).click();
  await page.keyboard.press("Escape");
  assert.equal(await app.evaluate(() => (globalThis as any).savedDefault), undefined);
  await target("This computer");
  await model.filter({ hasText: "Other" }).waitFor();
  await target("Birch");
  await box.fill("first");
  await box.press("Enter");
  await page.locator(".composer .send[aria-busy=true]").waitFor();
  const payload = await app.evaluate(() => (globalThis as any).payload);
  assert.equal(payload.machine, "birch");
  assert.equal(payload.project, "/other-project");
  assert.equal(payload.worktree, false);
  assert.equal(payload.model, "three");
  assert.equal(payload.provider, "claude");
});

test("a new remote thread waits for the selected host's work folder without a local checkout", async t => {
  const view = await remoteComposer(t, true);
  const { app, page, box, target } = view;
  await app.evaluate(({ ipcMain }) => {
    const engine = globalThis as any;
    engine.remoteFolder = " ";
    ipcMain.handle("folder", () => { engine.picked = true; return "/local"; });
  });
  await target("Birch");
  await box.fill("first");
  await page.getByText(/choose a work folder.*Birch/i).waitFor({ timeout: 3000 });
  await box.press("Enter");
  assert.equal(await page.locator(".composer .send").isDisabled(), true);
  assert.equal(await box.inputValue(), "first");
  const folder = "D:\\Work Files\\studio";
  await app.evaluate((_, path) => { (globalThis as any).remoteFolder = path; }, folder);
  await deliver(view, [{ topic: "devices://changed", payload: {} }]);
  const setup = page.getByRole("group", { name: "Where it runs" });
  // Keep the exact destination inspectable without putting a full path on the button.
  await setup.getByTitle(folder, { exact: true }).waitFor({ timeout: 3000 });
  assert.equal(await setup.locator("button").first().innerText(), "studio");
  await box.press("Enter");
  await page.locator(".composer .send[aria-busy=true]").waitFor({ timeout: 3000 });
  assert.deepEqual(await app.evaluate(() => {
    const engine = globalThis as any;
    return [!!engine.picked, engine.sends, engine.payload.project, engine.payload.machine];
  }), [false, ["first"], folder, "birch"]);
});

for (const theme of ["light", "dark"]) test("a synced reply leaves the model to its owner in " + theme, async t => {
  const { app, page, box, commit } = await open(t, "light");
  await page.setViewportSize({ width: 1150, height: 800 });
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.hosts = [
      { key: "desk", name: "Desk", online: true, providers: [{ id: "codex" }] },
      { key: "away", name: "Laptop", online: false, providers: [{ id: "codex" }] },
    ];
    engine.catalog = { configured: [], providers: [], defaults: {} };
    const copy = { workspace: "Studio", status: "Idle", copy: true, agent: "codex", machine_transport: "direct" };
    engine.startEngine([
      { ...copy, id: "4", title: "Trace", machine_name: "Desk", machine_key: "desk" },
      { ...copy, id: "5", title: "Resting", machine_name: "Laptop", machine_key: "away" },
    ]);
  });
  await page.locator(".threadLink").getByText("Resting", { exact: true }).click();
  await page.getByText("Laptop is offline.", { exact: true }).waitFor();
  await box.fill("wait");
  await box.press("Enter");
  assert.equal(await page.locator(".composer .send").isEnabled(), false);
  assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), []);
  await page.locator(".threadLink").getByText("Trace", { exact: true }).click();
  // The harness reserves a dark launch for the update-resume test.
  if (theme === "dark") {
    await page.getByTitle("Account", { exact: true }).click();
    await page.locator(".profileMenu").getByRole("button", { name: "Dark", exact: true }).click();
    await page.keyboard.press("Escape");
    await page.waitForFunction(() => document.documentElement.dataset.theme === "dark");
  }
  await box.fill("first");
  const send = page.locator(".composer .send");
  await page.waitForTimeout(500);
  const shots = fileURLToPath(new URL("../../target/proof/desktop/shots/", import.meta.url));
  await page.screenshot({ path: join(shots, "owner-reply-" + theme + ".png") });
  assert.equal(await send.isEnabled(), true);
  assert.equal(await page.locator(".composeBar .model").count(), 0);
  await box.press("Enter");
  await page.locator(".composer .send[aria-busy=true]").waitFor({ timeout: 3000 });
  const payload = await app.evaluate(() => (globalThis as any).payload);
  assert.deepEqual([payload.thread_id, payload.text, payload.model, payload.effort], ["4", "first", "", ""]);
  assert.equal(payload.provider, undefined);
  assert.equal(payload.project, undefined);
  assert.equal(payload.machine, undefined);
});

for (const theme of ["light", "dark"]) test("a synced picker changes only the owner's selected thread in " + theme, async t => {
  const { app, page, box, commit } = await open(t, "light");
  await page.setViewportSize({ width: 1150, height: 800 });
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.hosts = [{ key: "desk", name: "Desk", online: true, providers: [{ id: "codex" }] }];
    engine.catalog = { configured: ["codex"], providers: [
      { id: "codex", name: "Codex", models: [{ id: "local", name: "Local only", efforts: [] }] },
    ], defaults: { efforts: { "codex/gpt-6.2-sol": "low" } } };
    const models = [
      { id: "old", name: "Original", efforts: ["low"] },
      { id: "gpt-6.2-sol", name: "GPT-6.2 Sol", efforts: ["low", "high"], recommended: "high" },
    ];
    engine.ownerModels = { "4": {
      current: { agent: "codex", model: "old", effort: "low" },
      providers: [{ id: "codex", name: "Codex", models },
        { id: "claude", name: "Claude", models: [{ id: "else", name: "Other provider", efforts: [] }] }],
    } };
    const copy = { workspace: "Studio", status: "Idle", copy: true, agent: "codex", machine_transport: "direct", machine_name: "Desk", machine_key: "desk" };
    engine.startEngine([
      { ...copy, repo: "path:pc", id: "4", title: "Trace" },
      { ...copy, repo: "path:pc", id: "5", title: "Another" },
      { workspace: "studio", repo: "path:mac", folder: "/work/studio", status: "Idle", id: "6", title: "Mac work", machine_transport: "local" },
    ]);
  });
  if (theme === "dark") {
    await page.getByTitle("Account", { exact: true }).click();
    await page.getByRole("button", { name: "Dark", exact: true }).click();
    await page.keyboard.press("Escape");
    await page.waitForFunction(() => document.documentElement.dataset.theme === "dark");
  }
  await page.getByTitle("Thread options").click();
  await page.getByText("Group by project", { exact: true }).click();
  assert.deepEqual(await page.locator(".projectGroup").allTextContents(), ["Studio"]);
  assert.deepEqual(await page.locator("details .rowTitle").allTextContents(), ["Trace", "Another", "Mac work"]);
  await app.evaluate(() => {
    (globalThis as any).styles = {
      names: { "name:studio": "Studio Shared" },
      marks: { "name:studio": { pattern: "cube", tone: "--mark-azure" } },
    };
  });
  await deliver({ app, page }, [{ topic: "settings://changed", payload: { kind: "settings" } }]);
  await page.locator(".projectGroup").getByText("Studio Shared", { exact: true }).waitFor();
  assert.equal(await page.locator("details .projectMark[data-kind=cube]").count(), 4);
  await page.getByTitle("Thread options").click();
  await page.getByText("Group by project", { exact: true }).click();
  await page.locator(".markPick").first().click();
  const name = page.getByLabel("Project display name");
  assert.equal(await name.inputValue(), "Studio Shared");
  await page.waitForFunction(() => document.querySelector(".markMenu")?.getAnimations().length === 0);
  await page.screenshot({ path: fileURLToPath(new URL("../../target/proof/desktop/shots/project-name-" + theme + ".png", import.meta.url)) });
  await name.fill("Shared Studio");
  await name.press("Enter");
  await page.keyboard.press("Escape");
  assert.deepEqual(await app.evaluate(() => (globalThis as any).stylePatch), { names: { "name:studio": "Shared Studio" } });
  await page.locator(".threadLink").getByText("Trace", { exact: true }).click();
  const button = page.locator(".composeBar .model");
  await button.filter({ hasText: "Original" }).click({ timeout: 4000 });
  await page.locator(".picker .pickModel").click();
  const rows = page.locator(".picker .modelRow button.grow");
  // A host can offer another provider absent from the controller.
  assert.deepEqual(await rows.allTextContents(), ["Original", "GPT-6.2 Sol", "Other provider"]);
  const shots = fileURLToPath(new URL("../../target/proof/desktop/shots/", import.meta.url));
  await page.waitForFunction(() => document.querySelector(".picker")?.getAnimations().length === 0);
  await page.screenshot({ path: join(shots, "owner-picker-" + theme + ".png") });
  await rows.filter({ hasText: "GPT-6.2 Sol" }).click();
  await page.keyboard.press("Escape");
  await box.fill("first");
  await box.press("Enter");
  await page.locator(".composer .send[aria-busy=true]").waitFor();
  const payload = await app.evaluate(() => (globalThis as any).payload);
  assert.deepEqual([payload.thread_id, payload.provider, payload.model, payload.effort], ["4", "codex", "gpt-6.2-sol", "high"]);
  assert.equal(payload.permission_mode, undefined);
  assert.equal(await app.evaluate(() => (globalThis as any).savedDefault), undefined);
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.finish();
  });
  await page.locator(".composer .send[aria-busy=true]").waitFor({ state: "detached" });
  await button.filter({ hasText: "Original" }).waitFor({ timeout: 3000 });
  await app.evaluate(() => {
    const host = (globalThis as any).ownerModels["4"].current;
    host.model = "gpt-6.2-sol";
    host.effort = "high";
  });
  await deliver({ app, page }, [{ topic: "peers://device_done", payload: { thread_id: 4, ok: true } }]);
  await button.filter({ hasText: "GPT-6.2 Sol" }).click({ timeout: 3000 });
  await page.locator(".picker .pickModel").click();
  await rows.filter({ hasText: "Other provider" }).click();
  await page.keyboard.press("Escape");
  await box.fill("first");
  await box.press("Enter");
  await page.locator(".composer .send[aria-busy=true]").waitFor({ timeout: 3000 });
  const next = await app.evaluate(() => (globalThis as any).payload);
  assert.deepEqual([next.thread_id, next.provider, next.model], ["4", "claude", "else"]);
  await app.evaluate(() => (globalThis as any).finish());
  await page.locator(".composer .send[aria-busy=true]").waitFor({ state: "detached" });
  await app.evaluate(() => {
    (globalThis as any).ownerModels["4"].current = { agent: "claude", model: "else" };
  });
  await deliver({ app, page }, [{ topic: "peers://device_done", payload: { thread_id: 4, ok: true } }]);
  await button.filter({ hasText: "Other provider" }).waitFor({ timeout: 3000 });
  await page.locator(".threadLink").getByText("Another", { exact: true }).click();
  await button.waitFor({ state: "hidden", timeout: 3000 });
});

test("remote follow-ups use the thread host key even if the controller lacks that provider", async t => {
  const { app, page, box, model } = await remoteComposer(t);
  await page.locator(".threadLink").getByText("Remote", { exact: true }).click();
  await model.filter({ hasText: "Two" }).waitFor({ timeout: 3000 });
  await box.fill("first");
  await box.press("Enter");
  await page.locator(".composer .send[aria-busy=true]").waitFor();
  const payload = await app.evaluate(() => (globalThis as any).payload);
  assert.equal(payload.thread_id, "1");
  assert.equal(payload.provider, "claude");
  assert.equal(payload.model, "two");
});

test("a linked refusal after send succeeds stays with the sending thread", async t => {
  const view = await remoteComposer(t);
  const { app, page, box, model } = view;
  const visit = (title: string) => page.locator(".threadLink").getByText(title, { exact: true }).click();
  await visit("Remote");
  await model.filter({ hasText: "Two" }).waitFor();
  await box.fill("first");
  await box.press("Enter");
  await page.locator(".composer .send[aria-busy=true]").waitFor();
  await app.evaluate(() => (globalThis as any).finish());
  await page.locator(".composer .send[aria-busy=true]").waitFor({ state: "detached" });
  const topic = "peers://device_done";
  const payload = { thread_id: 1, task_id: null, ok: false, text: "Birch has no work folder yet." };
  await deliver(view, [{ topic, payload: { ...payload, ok: true } }, { topic, payload: { ...payload, task_id: "child" } }]);
  const alert = page.locator(".composerAlert");
  assert.equal(await alert.count(), 0);
  await visit("Offline");
  await deliver(view, [{ topic, payload }]);
  assert.equal(await alert.count(), 0);
  await visit("Remote");
  await alert.filter({ hasText: payload.text }).waitFor({ timeout: 3000 });
  // A synced reply uses its owner's own project. Even an older host's refusal needs no global setup advice.
  assert.doesNotMatch(await alert.innerText(), /Machines|choose the original project/i);
  await box.fill("first");
  await box.press("Enter");
  await page.locator(".composer .send[aria-busy=true]").waitFor();
  assert.equal(await alert.count(), 0);
  await deliver(view, [{ topic, payload: { ...payload, text: "Outside the work folder." } }]);
  await app.evaluate(() => (globalThis as any).finish());
  await page.locator(".composer .send[aria-busy=true]").waitFor({ state: "detached" });
  assert.match(await alert.innerText(), /Outside the work folder/);
  assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), ["first", "first"]);
});

test("Machines changes only this computer's work folder after an explicit choice", async t => {
  const { app, page, commit } = await open(t, "light");
  await page.setViewportSize({ width: 1440, height: 800 });
  await commit();
  await app.evaluate(({ ipcMain }) => {
    const engine = globalThis as any;
    engine.folders = [];
    engine.startEngine([]);
    const picks = [undefined, "/denied", "/studio"];
    ipcMain.handle("folder", (_, project) => project === false ? picks.shift() : "/unexpected");
  });
  await page.getByTitle("Command Center", { exact: true }).click();
  await page.getByRole("button", { name: "Machines", exact: true }).click();
  const choose = page.getByRole("button", { name: "Choose work folder" });
  await page.locator(".connectCard").first().waitFor();
  await choose.waitFor({ timeout: 3000 });
  assert.equal(await choose.count(), 1);
  const local = page.locator(".connectCard").filter({ hasText: "This computer" });
  assert.equal(await local.getByRole("button", { name: "Choose work folder" }).count(), 1);
  assert.doesNotMatch(await local.innerText(), /other-project/);
  assert.match(await local.innerText(), /Replies use the thread’s own project folder/);
  await choose.click();
  await choose.click();
  await local.getByRole("alert").filter({ hasText: "Folder denied" }).waitFor();
  await choose.click();
  await local.getByText("/studio", { exact: true }).waitFor();
  assert.equal(await local.getByRole("alert").count(), 0);
  assert.deepEqual(await app.evaluate(() => (globalThis as any).folders), [{ folder: "/denied" }, { folder: "/studio" }]);
});

test("unreported offers and a missing host never borrow local or namesake providers", async t => {
  const { app, page, box, target } = await remoteComposer(t);
  await target("Studio");
  await box.fill("Keep me");
  assert.ok(await page.locator(".composer .send").isDisabled());
  await page.locator(".threadLink").getByText("Unlisted", { exact: true }).click();
  await page.locator("header").getByText("Unlisted", { exact: true }).waitFor();
  await box.fill("Still here");
  await page.getByText("Birch is unavailable.", { exact: true }).waitFor({ timeout: 3000 });
  await box.press("Enter");
  assert.ok(await page.locator(".composer .send").isDisabled());
  assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), []);
});

test("a thread cannot silently switch from a missing provider to a configured default", async t => {
  const { app, page, box, visit } = await threadPair(t, true);
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.catalog.providers.push({ id: "codex", name: "Codex", models: [{ id: "other", name: "Other", efforts: [] }] });
    engine.catalog.configured = ["codex"];
    engine.catalog.defaults.efforts = {};
  });
  await page.getByTitle("Refresh", { exact: true }).click();
  await page.locator(".composeBar .model").filter({ hasText: "Other" }).waitFor();
  await visit("1");
  await box.fill("Keep this draft");
  await box.press("Enter");
  await app.evaluate(() => (globalThis as any).releaseDetail());
  await page.locator(".composeBar .model").filter({ hasText: "Select model" }).waitFor();
  assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), []);
  assert.ok(await page.locator(".composer .send").isDisabled());
  await page.locator(".composeBar .model").click();
  await page.locator(".picker .modelRow button.grow").click();
  assert.ok(await page.locator(".composer .send").isEnabled());
});

test("a loading thread sends once on its own model and accepts an intentional repeat", async t => {
  const { app, page, box, release } = await loadingThread(t);
  await box.press("Enter");
  await release();
  assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), ["first"]);
  await page.locator(".composer .send[aria-busy=true]").waitFor();
  assert.equal(await box.inputValue(), "");
  await box.fill("first");
  await box.press("Enter");
  await box.press("Enter");
  assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), ["first"]);
  const payload = await app.evaluate(() => (globalThis as any).payload);
  assert.equal(payload.thread_id, "1");
  assert.equal(payload.model, "two");
  await app.evaluate(() => (globalThis as any).finish());
  await box.fill("first");
  await page.locator(".composer .send:enabled").click();
  await page.locator(".composer .send[aria-busy=true]").waitFor();
  assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), ["first", "first"]);
  await app.evaluate(() => (globalThis as any).finish(false));
  await page.locator(".composerAlert").getByText("Test refusal").waitFor();
  assert.equal(await box.inputValue(), "first");
});

test("a loading thread keeps the Send button's steer on the running thread", async t => {
  const { app, page, release } = await loadingThread(t, true);
  await release();
  await page.getByTitle("Stop", { exact: true }).waitFor();
  assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), ["first"]);
  assert.equal(await app.evaluate(() => (globalThis as any).payload.thread_id), "1");
  await app.evaluate(() => (globalThis as any).finish());
});

// A main-process RPC can overtake webContents.send. Release the blocked read only after delivery.
async function deliver(pair: Pick<Awaited<ReturnType<typeof open>>, "app" | "page">, events: object[]) {
  await pair.page.evaluate(() => {
    const unlisten = window.nova.listen(({ topic }) => {
      if (topic !== "test://delivered") return;
      unlisten();
      document.documentElement.dataset.delivered = "yes";
    });
  });
  await pair.app.evaluate(({ BrowserWindow }, events) => {
    const win = BrowserWindow.getAllWindows()[0].webContents;
    for (const event of events) win.send("event", event);
    win.send("event", { topic: "test://delivered" });
  }, events);
  await pair.page.waitForFunction(() => document.documentElement.dataset.delivered === "yes");
}

const switched = ["a", "b"].map(id => ({ topic: "account://changed", payload: { signed_in: true, person: { id } } }));
const archivedThread = (archived: boolean) => ({ topic: "thread://archived", payload: { thread_id: 1, archived } });

for (const cancel of ["edit", "escape", "leave", "error", "offline", "retry while offline", "account switch", "archive and restore", "ancestor deletion"]) {
  test("a loading thread drops the pending send after " + cancel, async t => {
    const pair = await loadingThread(t);
    const { app, page, box, visit, release } = pair;
    if (cancel === "edit") {
      await box.fill("changed");
      await box.fill("first");
    } else if (cancel === "escape") await box.press("Escape");
    else if (cancel === "leave") {
      await visit("2");
      await visit("1");
    } else if (["account switch", "archive and restore", "ancestor deletion"].includes(cancel)) {
      await deliver(pair, cancel === "account switch" ? switched :
        cancel === "archive and restore" ? [true, false].map(archivedThread) :
          [{ topic: "thread://deleted", payload: { thread_id: 2 } }]);
    } else {
      if (cancel === "error") {
        await app.evaluate(() => (globalThis as any).failDetail());
        await page.getByText("Detail unavailable").waitFor();
        await app.evaluate(() => (globalThis as any).detailGate = Promise.resolve());
      } else {
        await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].webContents.send("offline"));
        await page.getByText(disconnected).waitFor();
        if (cancel === "retry while offline") await box.press("Enter");
      }
      await app.evaluate(({ BrowserWindow }, topic) =>
        BrowserWindow.getAllWindows()[0].webContents.send("event", { topic }), cancel === "error" ? "threads://live" : "online");
    }
    await release();
    assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), []);
    assert.ok(await page.locator(".composer .send").isEnabled());
    assert.equal(await box.inputValue(), "first");
  });
}

for (const change of ["initial status", "unrelated archive"]) {
  test("a loading thread keeps the pending send after " + change, async t => {
    const pair = await loadingThread(t);
    await deliver(pair, change === "initial status" ? [{ ...switched[0], topic: "connect://status" }] :
      [{ topic: "thread://archived", payload: { thread_id: 2, archived: true } }]);
    await pair.release();
    assert.deepEqual(await pair.app.evaluate(() => (globalThis as any).sends), ["first"]);
    await pair.app.evaluate(() => (globalThis as any).finish());
  });
}

test("an archive while saving an image cancels dispatch", async t => {
  const pair = await threadPair(t);
  const { app, page, visit, box } = pair;
  await visit("1");
  await box.fill("first");
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.imageGate = new Promise(resolve => engine.releaseImage = resolve);
  });
  await box.evaluate(el => {
    const data = new DataTransfer();
    data.items.add(new File(["image"], "image.png", { type: "image/png" }));
    el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true }));
  });
  await page.getByRole("button", { name: "Remove image.png" }).waitFor();
  await box.press("Enter");
  await page.locator(".composer .send[aria-busy=true]").waitFor();
  await deliver(pair, [true, false].map(archivedThread));
  assert.equal(await app.evaluate(() => (globalThis as any).savingImage), true);
  await app.evaluate(() => (globalThis as any).releaseImage());
  await page.locator(".composer .send:enabled").waitFor();
  assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), []);
  assert.equal(await box.inputValue(), "first");
});

async function pendingSend(t: TestContext, from: "1" | "new") {
  const { app, page, box, visit } = await threadPair(t);
  // A failed send says so under the composer of the visit that sent, and only while that visit is in front.
  const finish = async (ok: boolean, inView = true) => {
    await app.evaluate((_, success) => (globalThis as any).finish(success), ok);
    if (!ok && inView) await page.locator(".composerAlert").getByText("Test refusal").waitFor();
    assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), ["first"]);
  };
  const alerts = () => page.locator(".composerAlert").count();
  if (from === "1") await visit(from);
  await box.fill("first");
  await page.getByTitle("Send", { exact: true }).click();
  await page.waitForFunction(() => document.querySelector<HTMLTextAreaElement>(".composer textarea")?.value === "");
  return { app, page, box, visit, finish, alerts };
}

async function attachPicture({ page, box }: Pick<Awaited<ReturnType<typeof open>>, "page" | "box">, name = "image.png") {
  await box.evaluate((el, filename) => {
    const data = new DataTransfer();
    data.items.add(new File(["image"], filename, { type: "image/png" }));
    el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true }));
  }, name);
  await page.getByRole("button", { name: "Remove " + name }).waitFor();
}

async function sendingAttachments(t: TestContext, uploading = false) {
  const pair = await threadPair(t);
  const { app, page, box } = pair;
  await app.evaluate((_, hold) => {
    const engine = globalThis as any;
    engine.holdSend = true;
    if (hold) {
      engine.upload = new Promise(resolve => engine.imageStarted = resolve);
      engine.imageGate = new Promise(resolve => engine.releaseImage = resolve);
    }
  }, uploading);
  await box.fill("first @thr");
  await page.locator(".suggest").getByText("Thread 2", { exact: true }).click();
  await attachPicture(pair);
  if (uploading) await attachPicture(pair, "second.png");
  await box.press("Enter");
  await page.locator(".composer .send[aria-busy=true]").waitFor();
  if (uploading) {
    await app.evaluate(() => (globalThis as any).upload);
    assert.equal(await app.evaluate(() => (globalThis as any).savingImage), true);
  } else {
    await page.waitForFunction(() => document.querySelector<HTMLTextAreaElement>(".composer textarea")?.value === "");
    assert.deepEqual(await app.evaluate(() => (globalThis as any).payload.mentions), [{ thread_uid: "uid-2" }]);
    assert.match(await app.evaluate(() => (globalThis as any).payload.text), /@thread:2 .*\n@\/studio\/image.png$/);
  }
  return pair;
}

for (const boundary of ["account switch", "disconnect"]) for (const stage of ["success", "rejection", "upload"]) {
  test(`Compose isolates attachments after ${boundary} during ${stage}`, async t => {
    const uploading = stage === "upload";
    const pair = await sendingAttachments(t, uploading);
    const { app, page, box } = pair;
    if (boundary === "account switch") await deliver(pair, switched);
    else {
      await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].webContents.send("offline"));
      await page.getByText(disconnected).waitFor();
      await deliver(pair, [{ topic: "online" }]);
    }
    if (uploading) assert.equal(await box.inputValue(), "first ");
    await box.fill("unrelated");
    if (uploading) await app.evaluate(() => (globalThis as any).releaseImage());
    else await app.evaluate((_, ok) => (globalThis as any).finish(ok), stage === "success");
    await page.locator(".composer .send:enabled").waitFor();
    assert.equal(await box.inputValue(), "unrelated");
    assert.equal(await page.locator(".composerAlert").count(), 0);
    assert.equal(await app.evaluate(() => (globalThis as any).sends.length), uploading ? 0 : 1);
    await box.press("Enter");
    await page.locator(".composer .send[aria-busy=true]").waitFor();
    await page.waitForFunction(() => document.querySelector<HTMLTextAreaElement>(".composer textarea")?.value === "");
    assert.deepEqual(await app.evaluate(() => {
      const { payload, saves, sends } = globalThis as any;
      return [payload.text, payload.mentions, saves, sends.length];
    }), ["unrelated", [], 1, uploading ? 1 : 2]);
    await app.evaluate(() => (globalThis as any).finish());
  });
}

for (const topic of ["account://changed", "connect://status"]) {
  test("Compose keeps follow-up attachments out of the next account during " + topic, async t => {
    const pair = await pendingSend(t, "new");
    const { app, box, page } = pair;
    await box.fill("next @thr");
    await page.locator(".suggest").getByText("Thread 2", { exact: true }).click();
    await page.getByRole("button", { name: "Remove thread Thread 2" }).waitFor();
    await attachPicture(pair, "next.png");
    await deliver(pair, switched.map(event => ({ ...event, topic })));
    await box.fill("unrelated");
    await pair.finish(true);
    await page.locator(".composer .send:enabled").waitFor();
    await box.press("Enter");
    await page.locator(".composerAlert").getByText("Test refusal").waitFor();
    assert.deepEqual(await app.evaluate(() => {
      const { payload, saves } = globalThis as any;
      return [payload.text, payload.mentions, saves || 0];
    }), ["unrelated", [], 0]);
  });
}

test("Compose drops a queued image when the account changes before readiness", async t => {
  const pair = await open(t, "light");
  const { app, box, page } = pair;
  await pair.commit();
  await box.fill("first");
  await attachPicture(pair);
  await box.press("Enter");
  await deliver(pair, switched);
  await app.evaluate(() => (globalThis as any).startEngine());
  await page.waitForFunction(n => performance.getEntriesByName(n).length, marks.ready);
  await box.fill("unrelated");
  await box.press("Enter");
  await page.locator(".composerAlert").getByText("Test refusal").waitFor();
  assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), ["unrelated"]);
});

test("Compose does not resend submitted words with an image pasted during upload", async t => {
  const pair = await sendingAttachments(t, true);
  const { app, box, page } = pair;
  await attachPicture(pair, "follow-up.png");
  await app.evaluate(async () => {
    const engine = globalThis as any;
    const dispatched = new Promise(resolve => engine.sendStarted = resolve);
    engine.releaseImage();
    await dispatched;
    engine.finish();
    // The busy indicator starts before saveImage returns. Wait for the next RPC before reading its payload.
    engine.nextSend = new Promise(resolve => engine.sendStarted = resolve);
  });
  await page.locator(".composer .send:enabled").waitFor();
  await page.getByRole("button", { name: "Remove follow-up.png" }).waitFor();
  assert.equal(await box.inputValue(), "");
  await box.press("Enter");
  await page.locator(".composer .send[aria-busy=true]").waitFor();
  await app.evaluate(() => (globalThis as any).nextSend);
  assert.equal(await app.evaluate(() => (globalThis as any).payload.text), "@/studio/image.png");
  await app.evaluate(() => (globalThis as any).finish());
});

test("Compose releases submitted attachments at account switch before the reply", async t => {
  const pair = await sendingAttachments(t);
  const { app, page, box } = pair;
  await deliver(pair, switched);
  await box.fill("other draft");
  assert.equal(await page.locator(".threadChips button, .draftImages button").count(), 0);
  await attachPicture(pair, "other.png");
  await app.evaluate(() => (globalThis as any).finish(false));
  await page.locator(".composer .send:enabled").waitFor();
  assert.equal(await box.inputValue(), "other draft");
  assert.equal(await page.getByRole("button", { name: "Remove other.png" }).count(), 1);
});

test("Compose retries refused attachments and consumes only the submitted files", async t => {
  const pair = await sendingAttachments(t);
  const { app, page, box } = pair;
  await app.evaluate(() => (globalThis as any).finish(false));
  await page.locator(".composerAlert").getByText("Test refusal").waitFor();
  assert.equal(await box.inputValue(), "first ");
  assert.equal(await page.locator(".threadChips button").count(), 1);
  assert.equal(await page.locator(".draftImages button").count(), 1);
  await box.press("Enter");
  await page.waitForFunction(() => document.querySelector<HTMLTextAreaElement>(".composer textarea")?.value === "");
  assert.deepEqual(await app.evaluate(() => (globalThis as any).payload.mentions), [{ thread_uid: "uid-2" }]);
  await box.fill("next");
  await attachPicture(pair, "follow-up.png");
  await app.evaluate(() => (globalThis as any).finish());
  await page.locator(".composer .send:enabled").waitFor();
  assert.equal(await box.inputValue(), "next");
  assert.equal(await page.locator(".threadChips button").count(), 0);
  assert.equal(await page.locator(".draftImages button").count(), 1);
  assert.equal(await page.getByRole("button", { name: "Remove follow-up.png" }).count(), 1);
  await box.press("Enter");
  await page.waitForFunction(() => document.querySelector<HTMLTextAreaElement>(".composer textarea")?.value === "");
  const sends = await app.evaluate(() => (globalThis as any).sends);
  assert.deepEqual(sends, [sends[0], sends[0], "next\n@/studio/image.png"]);
  await app.evaluate(() => (globalThis as any).finish());
});

for (const ok of [true, false]) {
  test("archiving another open thread preserves the pending " + (ok ? "success" : "rejection"), async t => {
    const pair = await threadPair(t);
    const { app, page, box, visit } = pair;
    await visit("1");
    await app.evaluate(() => { (globalThis as any).holdSend = true; });
    await box.fill("first @thr");
    await page.locator(".suggest").getByText("Thread 2", { exact: true }).click();
    await attachPicture(pair);
    await box.press("Enter");
    await page.waitForFunction(() => document.querySelector<HTMLTextAreaElement>(".composer textarea")?.value === "");
    await visit("2");
    await deliver(pair, [{ topic: "thread://archived", payload: { thread_id: 2, archived: true } }]);
    await page.getByTitle("Compose", { exact: true }).click();
    await box.fill("other draft");
    await app.evaluate((_, success) => (globalThis as any).finish(success), ok);
    await page.locator(".composer .send:enabled").waitFor();
    assert.equal(await box.inputValue(), "other draft");
    await visit("1");
    assert.equal(await box.inputValue(), ok ? "" : "first ");
    assert.equal(await page.locator(".threadChips button").count(), ok ? 0 : 1);
    assert.equal(await page.locator(".draftImages button").count(), ok ? 0 : 1);
  });

  test("a follow-up with a chip stays together after first send " + (ok ? "success" : "rejection"), async t => {
    const { app, page, box, finish } = await pendingSend(t, "new");
    await box.fill("next draft @thr");
    await page.locator(".suggest").getByText("Thread 2", { exact: true }).click();
    const chip = page.getByRole("button", { name: "Remove thread Thread 2" });
    await chip.waitFor();
    await finish(ok);
    await page.locator(".composer .send:enabled").waitFor();
    assert.equal(await box.inputValue(), "next draft ");
    assert.equal(await chip.count(), 1);
    await app.evaluate(() => { (globalThis as any).holdSend = true; });
    await box.press("Enter");
    await page.locator(".composer .send[aria-busy=true]").waitFor();
    assert.deepEqual(await app.evaluate(() => (globalThis as any).payload.mentions), [{ thread_uid: "uid-2" }]);
    await app.evaluate(() => (globalThis as any).finish());
    await page.getByPlaceholder("Send a follow-up…").waitFor();
    await page.getByTitle("Compose", { exact: true }).click();
    assert.equal(await chip.count(), 0);
    assert.equal(await box.inputValue(), "");
    await box.fill("unrelated");
    await box.press("Enter");
    await page.locator(".composer .send[aria-busy=true]").waitFor();
    assert.deepEqual(await app.evaluate(() => (globalThis as any).payload.mentions), []);
    await app.evaluate(() => (globalThis as any).finish());
  });
}

test("a picture pasted during the first send stays with the follow-up", async t => {
  const pair = await pendingSend(t, "new");
  await pair.box.fill("next draft");
  await attachPicture(pair);
  await pair.finish(true);
  await pair.page.locator(".composer .send:enabled").waitFor();
  assert.equal(await pair.box.inputValue(), "next draft");
  assert.equal(await pair.page.locator(".draftImages button").count(), 1);
});

async function pendingPost(t: TestContext) {
  const pair = await open(t, "light");
  const { app, page, box, commit } = pair;
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.channels = [{ id: "n4", title: "Design" }];
    engine.holdPost = true;
    engine.startEngine([]);
  });
  await page.getByTitle("Workspace", { exact: true }).click();
  await page.getByText("Design", { exact: true }).first().click();
  await page.locator("header").getByText("Design", { exact: true }).waitFor();
  await box.fill("first");
  await attachPicture(pair);
  await box.press("Enter");
  await page.getByTitle("Stop", { exact: true }).waitFor();
  return pair;
}

test("a refused channel post keeps its draft and image in the same session", async t => {
  const { app, page, box } = await pendingPost(t);
  await app.evaluate(() => (globalThis as any).refusePost());
  await page.locator(".composerAlert").getByText("Test refusal").waitFor();
  assert.equal(await box.inputValue(), "first");
  assert.equal(await page.locator(".draftImages button").count(), 1);
});

test("a late channel rejection cannot restore text in another account", async t => {
  const pair = await pendingPost(t);
  const { app, page, box } = pair;
  await deliver(pair, switched);
  await app.evaluate(() => (globalThis as any).refusePost());
  await page.getByTitle("Send", { exact: true }).waitFor();
  assert.equal(await page.locator(".draftImages button").count(), 0);
  assert.equal(await box.inputValue(), "");
  assert.equal(await page.locator(".composerAlert").count(), 0);
});

test("a late success keeps the thread selected on a return visit", async t => {
  const { page, box, visit, finish } = await pendingSend(t, "1");
  await visit("2");
  await visit("1");
  await box.fill("next draft @thr");
  await page.locator(".suggest").getByText("Thread 2", { exact: true }).click();
  const chip = page.getByRole("button", { name: "Remove thread Thread 2" });
  await chip.waitFor();
  await finish(true);
  await page.locator(".composer .send:enabled").waitFor();
  assert.equal(await box.inputValue(), "next draft ");
  assert.equal(await chip.count(), 1);
});

for (const change of ["account switch", "disconnect", "ancestor deletion"]) {
  test("a late rejection cannot restore a sent draft after " + change, async t => {
    const pair = await pendingSend(t, "1");
    const { app, page, box, finish, alerts } = pair;
    if (change === "account switch") await deliver(pair, switched);
    else if (change === "ancestor deletion") await deliver(pair, [{ topic: "thread://deleted", payload: { thread_id: 2 } }]);
    else {
      await app.evaluate(({ BrowserWindow }) => BrowserWindow.getAllWindows()[0].webContents.send("offline"));
      await page.getByText(disconnected).waitFor();
    }
    await finish(false, false);
    await page.locator(".composer .send[aria-busy=false]").waitFor();
    assert.equal(await box.inputValue(), "");
    assert.equal(await alerts(), 0);
  });
}

test("a late success cannot open the previous account's new thread", async t => {
  const pair = await pendingSend(t, "new");
  const { page, box, finish } = pair;
  const placeholder = await box.getAttribute("placeholder");
  await deliver(pair, switched);
  await box.fill("new account draft");
  await finish(true);
  await page.locator(".composer .send[aria-busy=false]").waitFor();
  assert.equal(await box.inputValue(), "new account draft");
  assert.equal(await box.getAttribute("placeholder"), placeholder);
});

for (const ok of [true, false]) for (const replacement of ["next draft", ""]) {
  const outcome = ok ? "successful" : "failed";
  test(`switching threads during a ${outcome} send ${replacement ? "keeps the replacement" : "leaves only unsent text"}`, async t => {
    const { page, box, visit, finish, alerts } = await pendingSend(t, "1");
    if (replacement) await box.fill(replacement);
    await visit("2");
    assert.equal(await box.inputValue(), "");
    await box.fill("second thread");
    assert.ok(await page.locator(".composer .send").isDisabled());
    await finish(ok, false);
    await page.locator(".composer .send:enabled").waitFor();
    assert.equal(await box.inputValue(), "second thread");
    assert.equal(await alerts(), 0, "thread 1's failure is not said under thread 2's draft");
    await visit("1");
    assert.equal(await box.inputValue(), replacement || (ok ? "" : "first"));
    assert.equal(await alerts(), 0, "the visit that sent has ended");
    await visit("2");
    assert.equal(await box.inputValue(), "second thread");
  });
}

test("switching threads and back before rejection restores the original composer", async t => {
  const { page, box, visit, finish, alerts } = await pendingSend(t, "1");
  await visit("2");
  await visit("1");
  assert.equal(await box.inputValue(), "");
  await finish(false, false);
  await page.waitForFunction(() => document.querySelector<HTMLTextAreaElement>(".composer textarea")?.value === "first");
  assert.equal(await alerts(), 0, "a later visit to the same thread is not the visit that sent");
});

test("a failed send in the visit still in front says so under its composer", async t => {
  const { box, finish } = await pendingSend(t, "1");
  await finish(false);
  assert.equal(await box.inputValue(), "first");
});

test("switching threads while creating a thread leaves the destination open", async t => {
  const { page, box, visit, finish } = await pendingSend(t, "new");
  await box.fill("next draft");
  await visit("2");
  await box.fill("second thread");
  await finish(true);
  await page.locator(".composer .send:enabled").waitFor();
  assert.deepEqual(await page.locator(".threadRow[data-current=true] .rowTitle").allTextContents(), ["Thread 2"]);
  assert.equal(await box.inputValue(), "second thread");
  await page.getByTitle("Compose", { exact: true }).click();
  assert.equal(await box.inputValue(), "next draft");
});

for (const empty of [true, false]) test(`first run connects to an existing workspace without importing or adding a provider (empty=${empty})`, async t => {
  const { app, page, commit } = await open(t, "light");
  await commit();
  await app.evaluate((_, noHistory) => {
    const engine = globalThis as any;
    engine.registry = { url: null, auth: ["github"], starts: [] };
    engine.fresh = true;
    engine.emptyScan = noHistory;
    engine.setupCalls = [];
    engine.catalog = { providers: [], configured: [], accounts: [], defaults: {} };
    engine.startEngine();
  }, empty);
  const dialog = page.locator(".historySheet");
  await dialog.getByRole("button", { name: "Connect computer", exact: true }).click();
  await dialog.waitFor({ state: "detached" });
  const sheet = page.locator(".sheet");
  await sheet.getByLabel(`Link from Add a device, or your ${productName} Connect address`, { exact: true }).waitFor();
  assert.equal(await sheet.getByRole("button", { name: `I already use ${productName} on another computer`, exact: true }).getAttribute("aria-pressed"), "true");
  const state = await app.evaluate(() => {
    const engine = globalThis as any;
    return { done: engine.skipped, starts: engine.registry.starts, calls: engine.setupCalls };
  });
  assert.equal(state.done, true);
  assert.deepEqual(state.starts, []);
  assert.deepEqual(state.calls.filter((op: string) => ["account_set_url", "history.import", "accounts_connect", "provider_status_check_one"].includes(op)), []);
});

test("a catalog failure leaves first provider setup available after Refresh with no history", async t => {
  // The dark fixture opens a room invitation instead of starting at New thread.
  const { app, page, commit } = await open(t, "light");
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.fresh = engine.emptyScan = engine.catalogFailed = true;
    engine.setupCalls = [];
    engine.catalog = { providers: [{ id: "claude", name: "Claude", models: [] }], configured: [], accounts: [], defaults: {} };
    engine.startEngine();
  });
  await page.getByText(/Provider catalog unavailable/).first().waitFor();
  await app.evaluate(() => { (globalThis as any).catalogFailed = false; });
  await page.getByTitle("Refresh", { exact: true }).click();
  // A new computer can join the existing workspace without a local provider.
  const dialog = page.getByRole("dialog", { name: setupTitle });
  await dialog.getByRole("button", { name: "Add provider" }).waitFor();
  const calls: string[] = await app.evaluate(() => (globalThis as any).setupCalls);
  assert.ok(calls.includes("history.list"));
  assert.ok(!calls.includes("first_run_set_done"));
  await dialog.getByRole("button", { name: "Skip" }).click();
  await dialog.waitFor({ state: "detached" });
  assert.equal(await app.evaluate(() => (globalThis as any).skipped), true);
});

for (const empty of [true, false]) {
  test(`first provider setup with ${empty ? "no" : "available"} history waits for a choice`, async t => {
    const { app, page, commit } = await open(t, "light");
    await commit();
    await app.evaluate((_, noHistory) => {
      const engine = globalThis as any;
      engine.fresh = true;
      engine.emptyScan = noHistory;
      engine.setupCalls = [];
      engine.catalog = {
        providers: ["Claude", "Codex"].map(name => ({ id: name.toLowerCase(), name, models: [] })),
        configured: [], accounts: [], defaults: {},
      };
      engine.startEngine();
    }, empty);
    const dialog = page.locator(".historySheet");
    const button = (name: string) => page.getByRole("button", { name, exact: true });
    await dialog.waitFor({ timeout: 3000 });
    assert.equal(await app.evaluate(() => (globalThis as any).skipped), undefined);
    assert.equal(await dialog.getByRole("checkbox").count(), empty ? 0 : 1);
    assert.ok(await button("Add provider").isVisible());
    await button(empty ? "Skip" : "Add provider").click();
    await dialog.waitFor({ state: "detached" });
    assert.equal(await app.evaluate(() => (globalThis as any).skipped), true);
    if (empty) {
      assert.equal(await page.locator(".sheet").count(), 0);
      await page.getByTitle("Settings", { exact: true }).click();
      await button("Providers").click();
      await button("Add provider").click();
    }
    await page.getByText("Choose a provider", { exact: true }).waitFor();
    const calls: string[] = await app.evaluate(() => (globalThis as any).setupCalls);
    assert.ok(calls.includes("history.list"));
    assert.deepEqual(calls.filter(op => ["history.import", "provider_status_check_one", "accounts_connect", "models_refresh"].includes(op)), []);
    await button("Claude").click();
    await button("Cancel").click();
    assert.equal(await page.locator(".providerCard").count(), 0);
    for (const name of ["Claude", "Codex"]) {
      await button("Add provider").click();
      await button(name).click();
      await button("Use CLI account").click();
      await page.locator(`.providerCard[data-provider="${name.toLowerCase()}"]`).waitFor();
    }
    assert.equal(await page.locator(".providerCard").count(), 2);
  });
}

test("an empty first frame offers local work once and Skip leaves the composer empty", async t => {
  const { app, page, box, commit } = await open(t, "light");
  await commit();
  await app.evaluate(() => {
    (globalThis as any).fresh = true;
    (globalThis as any).startEngine();
  });
  const sheet = page.getByRole("dialog", { name: "Bring in your work from Claude Code and Codex" });
  await sheet.waitFor();
  assert.ok(await sheet.getByRole("checkbox").isChecked());
  await sheet.getByRole("button", { name: "Skip" }).click();
  await sheet.waitFor({ state: "detached" });
  assert.equal(await app.evaluate(() => (globalThis as any).skipped), true);
  assert.equal(await box.inputValue(), "");
  assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), []);
});

test("Run setup again preserves existing work and opens provider and permission settings", async t => {
  const { app, page, box, commit } = await open(t, "light");
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.skipped = true;
    engine.setupCalls = [];
    engine.startEngine([{ id: "2", title: "Existing thread", workspace: "Studio", branch: "main", status: "Idle" }]);
  });
  await page.waitForFunction(n => performance.getEntriesByName(n).length, marks.ready);
  await box.fill("keep this draft");
  await page.getByTitle("Settings", { exact: true }).click();
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  const general = () => button("General").click();
  await general();
  await button("Import projects").waitFor();
  const rerun = button("Run setup again");
  assert.ok(await rerun.isVisible());
  await rerun.click();
  const dialog = page.getByRole("dialog", { name: setupTitle, exact: true });
  await dialog.getByText("Import 1 project").waitFor();
  await page.keyboard.press("Escape");
  await rerun.waitFor();
  await app.evaluate(() => (globalThis as any).emptyScan = true);
  await rerun.click();
  await dialog.getByText("No local threads found.").waitFor();
  await button("Skip").click();
  await rerun.click();
  await dialog.getByText("Manage providers").click();
  await page.locator('.providerCard[data-provider="claude"]').waitFor();
  await general();
  await rerun.click();
  await dialog.getByText("Review permissions").click();
  // The row also contains its note. Match the permission control itself.
  await page.getByLabel("Thread access", { exact: true }).waitFor();
  await page.getByTitle("Close settings").click();
  assert.equal(await box.inputValue(), "keep this draft");
  const calls: string[] = await app.evaluate(() => (globalThis as any).setupCalls);
  assert.deepEqual(calls.filter(op => ["first_run_set_done", "history.import", "history.undo", "mode", "accounts_connect"].includes(op)), []);
});

test("Run setup again can add a provider before discovery finishes", async t => {
  const { app, page, commit } = await open(t, "light");
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.skipped = engine.holdScan = true;
    engine.setupCalls = [];
    engine.catalog = { providers: [{ id: "claude", name: "Claude", models: [] }], configured: [], accounts: [], defaults: {} };
    engine.startEngine();
  });
  await page.waitForFunction(n => performance.getEntriesByName(n).length, marks.ready);
  await page.getByTitle("Settings", { exact: true }).click();
  await page.getByRole("button", { name: "General" }).click();
  await page.getByText("Run setup again").click();
  await page.getByText("Finding threads…").waitFor();
  await page.locator(".historySheet").getByText("Add provider").click();
  await app.evaluate(() => (globalThis as any).finishScan());
  await page.getByText("Choose a provider", { exact: true }).waitFor();
  const calls: string[] = await app.evaluate(() => (globalThis as any).setupCalls);
  assert.deepEqual(calls.filter(op => ["first_run_set_done", "history.import", "accounts_connect"].includes(op)), []);
});

test("a late history scan leaves typing alone and the offer reopens the same import", async t => {
  const { app, page, box, commit } = await open(t, "light");
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.fresh = engine.holdScan = true;
    engine.startEngine();
  });
  await app.evaluate(async () => {
    while (!(globalThis as any).finishScan) await new Promise(r=>setTimeout(r,20));
  });
  await box.fill("keep this draft");
  await app.evaluate(() => (globalThis as any).finishScan());
  await page.getByRole("button", {name:"Import your Claude Code and Codex threads"}).click();
  const dialog = page.getByRole("dialog");
  assert.equal(await dialog.getByRole("checkbox",{checked:true}).count(),1);
  assert.equal(await dialog.getByRole("checkbox",{checked:false}).count(),1);
  assert.match(await dialog.innerText(), /3 .*32 MB/);
  assert.match(await dialog.innerText(), /check|choose|select/i);
  await dialog.getByText("Import 1 project").click();
  const background = dialog.getByText("Run in background");
  await background.click();
  const settings = async () => {
    await page.getByTitle("Settings", {exact:true}).click();
    await page.locator(".sheet nav button").filter({hasText:"General"}).click();
  };
  await settings();
  assert.ok(await page.getByText("Run setup again").isDisabled());
  await page.getByText("Import projects",{exact:true}).click();
  await background.waitFor();
  await background.click();
  await app.evaluate(() => (globalThis as any).completeImport());
  await page.getByText("Undo",{exact:true}).waitFor();
  await settings();
  await page.locator(".sheet").getByRole("button",{name:/Undo/}).click();
  await page.locator(".sheet").getByRole("button",{name:/Undo/}).waitFor({state:"detached"});
  assert.equal(await app.evaluate(() => (globalThis as any).undone),"abc");
  assert.equal(await box.inputValue(),"keep this draft");
});

test("Settings takes over a pending first scan and keeps its empty result visible",async t => {
  const {app,page,commit} = await open(t,"light");
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.fresh = engine.holdScan = engine.emptyScan = true;
    engine.startEngine();
  });
  await page.getByTitle("Settings",{exact:true}).click();
  await page.locator(".sheet nav button").filter({hasText:"General"}).click();
  await page.getByText("Import projects",{exact:true}).click();
  await page.getByText("Finding threads…").waitFor();
  await app.evaluate(() => (globalThis as any).finishScan());
  await page.getByText("No local threads found.").waitFor();
  await page.locator(".historySheet").getByText("Close").click();
});

test("a long history list scrolls without hiding the title or import actions", async t => {
  const { app, page, commit } = await open(t, "light");
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.fresh = engine.longScan = true;
    engine.startEngine();
  });
  const list = page.locator(".historyList");
  await list.waitFor();
  assert.ok(await list.evaluate(el => {
    const sheet = el.closest("dialog")!;
    return el.scrollHeight > el.clientHeight && sheet.scrollHeight <= sheet.clientHeight + 1;
  }));
});

test("the handoff menu is available only for local non-imported rows", async t => {
  const { app, page, commit } = await open(t, "light");
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.paired = true;
    engine.startEngine(["1","2"].map(id => ({
      id, title:"Thread "+id, workspace:"Studio", branch:"main", status:"Idle", imported:id==="2",
    })));
  });
  const handoff = page.locator(".menu-h").filter({hasText:"Continue on"});
  const click = (id:string) => page.locator(".threadRow").filter({hasText:"Thread "+id}).click({button:"right"});
  await click("1");
  await handoff.waitFor();
  await page.keyboard.press("Escape");
  await handoff.waitFor({state:"hidden"});
  await click("2");
  assert.equal(await handoff.count(), 0);
});

test("a background failure stays in Settings without interrupting typing", async t => {
  const { app, page, box, commit } = await open(t, "light");
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.fresh = engine.failImport = true;
    engine.startEngine();
  });
  await page.getByText("Import 1 project").click();
  await page.getByText("Run in background").click();
  await box.fill("still writing");
  await app.evaluate(() => (globalThis as any).completeImport());
  await page.evaluate(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))));
  assert.equal(await page.getByRole("dialog").count(),0);
  assert.equal(await box.inputValue(),"still writing");
  assert.equal(await page.locator("[data-sonner-toast]").count(), 0);
  assert.ok(await box.evaluate(el => el === document.activeElement));
  await page.getByTitle("Settings",{exact:true}).click();
  await page.locator(".sheet nav button").filter({hasText:"General"}).click();
  await page.locator(".sheet").getByText(/Import failed/).waitFor();
  assert.equal(await page.locator("[data-sonner-toast]").count(), 0);
  await page.getByText("Import projects",{exact:true}).click();
  await page.getByText("Import 1 project").waitFor();
});

test("when an alias changes between pages, its new sensitive target starts unchecked", async t => {
  const { app, page, commit } = await open(t, "light");
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.fresh = true;
    engine.aliasPages = [
      {items:[{key:"claude:one", file:"one", path:"/alias", resolved:"/studio", at:3000}], more:true},
      {items:[
        {key:"codex:two", file:"two", path:"/alias", resolved:"/home/.codex", sensitive:true, at:2000},
        {key:"codex:three", file:"three", path:"/other", resolved:"/studio", at:1000},
      ], more:false},
    ];
    engine.startEngine();
  });
  await page.getByText("Load older threads").click();
  const dialog = page.getByRole("dialog");
  await dialog.getByText("Load older threads").waitFor({state:"detached"});
  await dialog.getByText(/2 threads/).waitFor();
  assert.equal(await dialog.getByRole("checkbox", {checked:false}).count(),1);
  assert.equal(await dialog.getByRole("checkbox", {checked:true}).count(),1);
  assert.match(await dialog.innerText(), /2 threads/);
  assert.equal(await dialog.locator("label:has(input:not(:checked)) code").innerText(), "/home/.codex");
  assert.match(await dialog.innerText(), /Root or home folder/);
  await dialog.getByText("Import 1 project").click();
  await dialog.waitFor({state:"detached"});
  assert.deepEqual(await app.evaluate(() => (globalThis as any).picked.map((i:any) => i.key)),["claude:one","codex:three"]);
});

test("an import that adds nothing and fails on some says so in a notice", async t => {
  const { app, page, commit } = await open(t, "light");
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.fresh = engine.noneImported = true;
    engine.aliasPages = [{items:[{key:"claude:one", file:"one", path:"/studio", resolved:"/studio", at:3000}], more:false}];
    engine.startEngine();
  });
  const dialog = page.getByRole("dialog");
  await dialog.getByText("Import 1 project").click();
  await dialog.waitFor({state:"detached"});
  await page.locator("[data-sonner-toast]").filter({hasText:"Couldn’t import 1"}).waitFor();
});

test("an inline comparison follows the width of its frame and keeps the active control", async t => {
  const { app, page, commit } = await open(t, "light");
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    const html = '<section class="grid2"><div><h4>Direct lookup</h4><p class="metric">276/276</p>' +
      '<label>Examples <input type="range" name="n" min="1" max="10" step="1" value="4"/></label></div>' +
      '<div><h4>Ranked lookup</h4><p class="metric">272/276</p><p>Four places needed a second choice.</p></div>' +
      '<div><h4>Manual review</h4><p>All examples checked.</p></div></section>';
    engine.messages = [
      { id: 1, role: "user", kind: "text", body: "Compare the two runs" },
      { id: 2, role: "agent", kind: "widget", body: JSON.stringify({ type: "widget", kind: "inline",
        data: { v: 1, title: "First-choice accuracy", html } }) },
    ];
    engine.startEngine([{ id: "1", title: "Lookup", workspace: "Studio", folder: "/studio", status: "Idle" }]);
  });
  await page.locator(".threadLink").getByText("Lookup", { exact: true }).click();
  const host = page.locator(".genui");
  const frame = host.frameLocator("iframe");
  const slider = frame.getByRole("slider");
  await slider.press("ArrowRight");
  const inner = await (await host.locator("iframe").elementHandle())?.contentFrame();
  assert.ok(inner);
  for (const width of [680, 330, 680, 1200]) {
    await host.evaluate((el, w) => { el.style.width = w + "px"; }, width);
    // On macOS the sandbox can still have the previous viewport after its host resizes.
    await inner.waitForFunction(w => window.innerWidth === w, width, { polling: 25 });
    const layout = await frame.locator(".grid2").evaluate(el => {
      const [a, b, third] = Array.from(el.children, c => c.getBoundingClientRect());
      return { across: a.top === b.top && a.right < b.left, stacked: a.bottom < b.top && a.left === b.left,
        fits: el.scrollWidth <= el.clientWidth, nextRow: third.top > b.bottom && third.left === a.left };
    });
    assert.deepEqual(layout, { across: width !== 330, stacked: width === 330, fits: true, nextRow: true });
    assert.equal(await slider.inputValue(), "5");
  }
});

test("Continue in a new thread quotes the last completed exchange and sends nothing", async t => {
  const { app, page, box, commit } = await open(t, "light");
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.importedMessages = [
      {id:1, role:"user", body:"Which branch?"},
      {id:2, role:"agent", body:"Use the preview branch."},
      {id:3, role:"user", body:"Unanswered follow-up"},
    ];
    engine.startEngine([{id:"1",title:"Preview",workspace:"Studio",folder:"/studio",status:"Idle",imported:true}]);
  });
  await page.locator(".threadLink").getByText("Preview",{exact:true}).click();
  await page.getByRole("button",{name:"Continue in a new thread"}).click();
  await box.waitFor();
  assert.match(await box.inputValue(), /Which branch\?[\s\S]*Use the preview branch/);
  assert.doesNotMatch(await box.inputValue(), /Unanswered/);
  assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), []);
});

test("an archived import continues in its saved folder before the workbench row returns", async t => {
  const { app, page, box, commit } = await open(t, "light");
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.archivedImport = { path: "/library", name: "Library" };
    engine.importedMessages = [{id:1, role:"user", body:"Question"}, {id:2, role:"agent", body:"Reply"}];
    engine.startEngine([]);
  });
  const destination = page.getByRole("group", {name:"Where it runs"}).locator("button").first();
  await destination.getByText("Studio", {exact:true}).waitFor();
  await page.getByTitle("Thread options").click();
  await page.getByText("Archived threads", {exact:true}).click();
  await page.getByText("Review notes", {exact:true}).waitFor();
  await page.getByRole("button", {name:"Restore", exact:true}).click();
  await page.getByRole("button", {name:"Continue in a new thread"}).click();
  await box.waitFor();
  assert.equal(await destination.innerText(), "Library");
  assert.match(await box.inputValue(), /Question[\s\S]*Reply/);
  assert.deepEqual(await app.evaluate(() => (globalThis as any).sends), []);
});

test("side buttons and Mac swipes walk the same thread history as Back and Forward", async t => {
  const { app, page, commit } = await open(t, "light");
  await page.setViewportSize({ width: 1440, height: 800 });
  await commit();
  await app.evaluate(() => (globalThis as any).startEngine(["1", "2", "3"].map(id => ({
    id, title: "Thread " + id, workspace: "Studio", branch: "main", status: "Idle",
  }))));
  const at = (id: string) => page.locator("header").getByText("Thread " + id, { exact: true }).waitFor();
  for (const id of ["1", "2", "3"]) {
    await page.locator(".threadLink").getByText("Thread " + id, { exact: true }).click();
    await at(id);
  }
  const pane = page.locator(".transcript");
  await pane.dispatchEvent("mouseup", { button: 3 });
  await at("2");
  await pane.dispatchEvent("mouseup", { button: 4 });
  await at("3");
  await page.getByRole("button", { name: "Back", exact: true }).click();
  await at("2");
  await page.getByRole("button", { name: "Forward", exact: true }).click();
  await at("3");
  await page.locator(".composer textarea").hover();
  await page.mouse.wheel(-120, 0);
  await page.waitForTimeout(350);
  await at("3");
  await pane.hover();
  await page.mouse.wheel(-50, 2);
  await page.mouse.wheel(-60, 1);
  if (process.platform === "darwin") {
    await at("2");
    await page.waitForTimeout(110);
    await app.evaluate(({ BrowserWindow }) =>
      BrowserWindow.getAllWindows()[0].webContents.send("event", { topic: "nav", payload: { by: -1 } }));
    await page.mouse.wheel(-150, 0);
    await page.waitForTimeout(400);
    await at("2");
    await page.mouse.wheel(120, 0);
    await at("3");
  } else {
    await page.waitForTimeout(200);
    await at("3");
  }
});

test("Swarm reads a worker only on selection and preserves the parent scroll, draft and selection", async t => {
  const { app, page, visit, box } = await threadPair(t);
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.sidePreview = true;
    engine.detailReads = [];
    engine.messages = Array.from({ length: 40 }, (_, id) => ({
      id: id + 1, role: id % 2 ? "agent" : "user", kind: "text", body: "Line " + id,
    }));
  });
  await visit("1");
  await page.getByTitle("Swarm").waitFor();
  await box.fill("Keep this draft");
  await box.evaluate(e => (e as HTMLTextAreaElement).setSelectionRange(2, 8));
  const pane = page.locator(".chat .transcript");
  await pane.evaluate(e => { e.scrollTop = 120; });
  await page.waitForFunction(() => document.querySelector(".chat .transcript")?.scrollTop === 120);
  await page.getByTitle("Swarm").click();
  await page.locator(".swarmTree").getByText("Remote child").waitFor();
  const readChild = () => app.evaluate(() => (globalThis as any).detailReads.includes("2"));
  assert.equal(await readChild(), false);
  await page.locator(".swarmTree").getByText("Remote child").click();
  await page.locator(".swarmInspector").getByText("Preview site").waitFor();
  assert.equal(await readChild(), true);
  await page.getByRole("button", { name: "Back to thread" }).click();
  assert.equal(await pane.evaluate(e => e.scrollTop), 120);
  assert.deepEqual(await box.evaluate(e => {
    const input = e as HTMLTextAreaElement;
    return [input.value, input.selectionStart, input.selectionEnd];
  }), ["Keep this draft", 2, 8]);
});

test("a side thread stays readable through completion and idle archive, reopens and sends attachments", async t => {
  const { app, page, commit } = await open(t, "light");
  await commit();
  await app.evaluate(({ BrowserWindow }) => {
    BrowserWindow.getAllWindows()[0].setSize(1520, 820);
    const engine = globalThis as any;
    engine.worker = { id:"2", title:"Check links", model:"one", running:true, done:false };
    engine.catalog = { configured:["claude"], providers:[{ id:"claude", name:"Test", models:[
      { id:"one", name:"One", efforts:["low", "high"] }, { id:"two", name:"Two", efforts:[] },
    ] }], defaults:{} };
    engine.startEngine([{ id:"1", title:"Release notes", workspace:"Studio", folder:"/studio", status:"Idle" }]);
  });
  await page.locator(".threadLink").getByText("Release notes", { exact:true }).click();
  const show = async () => {
    await page.getByTitle("1 side thread", { exact:true }).click();
    await page.locator(".menu").getByText("Check links", { exact:true }).click();
  };
  await show();
  const drawer = page.locator(".bench");
  const box = drawer.locator("textarea");
  await drawer.getByText("Checking links.").waitFor();
  const capture = async (state: string) => {
    for (const theme of ["light", "dark"]) {
      await page.evaluate(theme => document.documentElement.dataset.theme = theme, theme);
      await page.evaluate(async () => {
        await document.fonts.ready;
        await Promise.allSettled(document.getAnimations().filter(a => a.effect?.getTiming().iterations !== Infinity).map(a => a.finished));
      });
      await page.screenshot({ path: join(desktop, "../target/proof/desktop/shots/side-" + state + "-" + theme + ".png") });
    }
  };
  await capture("running");
  assert.equal(await drawer.locator('.sideComposer .send[title="Stop"]').count(), 1);
  assert.match(await drawer.locator(".model").innerText(), /One\s*High/i);
  const heights = await page.locator(".composer").evaluateAll(nodes => nodes.map(n => n.clientHeight));
  assert.equal(heights.length, 2);
  assert.equal(heights[0], heights[1]);
  await box.fill("Check once more");
  await app.evaluate(({ BrowserWindow }) => {
    Object.assign((globalThis as any).worker, { running:false, done:true });
    BrowserWindow.getAllWindows()[0].webContents.send("event", { topic:"thread://done", payload:{thread_id:2} });
  });
  await drawer.getByText("All links verified.").waitFor();
  await drawer.getByPlaceholder("Send a follow-up...").waitFor();
  await capture("finished");
  await app.evaluate(({ BrowserWindow }) => {
    BrowserWindow.getAllWindows()[0].webContents.send("event", {
      topic:"thread://archived", payload:{thread_id:2, archived:true, source:"sweep"},
    });
  });
  await drawer.getByTitle("Close side thread").hover();
  assert.equal(await drawer.getByText("All links verified.").count(), 1);
  assert.equal(await box.inputValue(), "Check once more");
  await drawer.getByTitle("Close side thread").click();
  await page.getByTitle("Swarm", { exact:true }).click();
  await page.locator(".swarmTree .Done").waitFor();
  await page.locator(".swarmTree").getByText("Check links").click();
  await page.locator(".swarmInspector").getByText("All links verified.").waitFor();
  await capture("swarm");
  await page.getByRole("button", { name:"Back to thread" }).click();
  await show();
  await drawer.getByText("All links verified.").waitFor();
  assert.equal(await box.getAttribute("placeholder"), "Send a follow-up...");
  await drawer.locator(".model").click();
  await page.getByText("Two", {exact:true}).click();
  const chooser = page.waitForEvent("filechooser");
  await drawer.getByTitle("Attach files").click();
  await (await chooser).setFiles(join(desktop, "package.json"));
  await box.evaluate(input => {
    const data = new DataTransfer();
    data.items.add(new File(["image"], "links.png", { type:"image/png" }));
    input.dispatchEvent(new ClipboardEvent("paste", { clipboardData:data, bubbles:true, cancelable:true }));
  });
  await drawer.getByLabel("Remove links.png").waitFor();
  await box.fill("first");
  await box.press("Enter");
  await drawer.getByRole("alert").filter({ hasText:"Test refusal" }).waitFor();
  assert.equal(await box.inputValue(), "first");
  assert.equal(await drawer.getByLabel("Remove links.png").count(), 1);
  const payload = await app.evaluate(() => (globalThis as any).payload);
  assert.equal(payload.thread_id, "2");
  assert.equal(payload.model, "two");
  const path = join(desktop, "package.json");
  assert.equal(payload.text, "first\n@" + (/\s/.test(path) ? JSON.stringify(path) : path) + "\n@/studio/image.png");
});

test("a side thread opens its own preview even with a local parent", async t => {
  const { app, page, commit } = await open(t, "light");
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.sidePreview = true;
    engine.startEngine([{ id:"1", title:"Parent", workspace:"Studio", folder:"/studio", status:"Idle" }]);
  });
  await page.locator(".threadLink").getByText("Parent", { exact:true }).click();
  await page.getByTitle("1 side thread", { exact:true }).click();
  await page.getByText("Remote child", { exact:true }).first().click();
  await page.getByText("Preview site", { exact:true }).click();
  await page.getByText("Mac offline", { exact:true }).first().waitFor();
  assert.equal(await app.evaluate(() => (globalThis as any).previewThread), "2");
  assert.deepEqual(await app.evaluate(() => (globalThis as any).forwarded),
    { key:"mac", port:4321, thread:"2", preview_uid:"remote-child" });
});

test("a hosted command streams before sync, folds by row, and leaves on tab switch", async t => {
  const { app, page, commit } = await open(t, "light");
  await commit();
  await app.evaluate(() => {
    const engine = globalThis as any;
    engine.skipped = true;
    engine.catalog = { providers: [], configured: [], defaults: {} };
    engine.hosts = [{ key: "pc", name: "Desk", form: "desktop", online: true }];
    engine.messages = [{ id: 1, role: "user", kind: "text", body: "Check build", created_at: Date.now() }];
    engine.startEngine([
      { id: "1", title: "Desk build", workspace: "Studio", machine_name: "Desk", machine_transport: "direct", folder: "", copy: true, status: "Idle", machine_key: "pc" },
      { id: "2", title: "Other work", workspace: "Studio", machine_transport: "local", folder: "/studio", status: "Idle" },
    ]);
  });
  await page.setViewportSize({ width: 1440, height: 800 });
  await page.locator(".threadLink").getByText("Desk build").click();
  await page.locator(".transcript .prompt").waitFor();
  const watches = (length: number) => app.evaluate(async (_, n) => {
    const engine = globalThis as any;
    for (let i = 0; i < 100 && engine.watches?.length !== n; i++) await new Promise(r => setTimeout(r, 20));
    return engine.watches;
  }, length);
  assert.deepEqual(await watches(1), ["1"]);
  await app.evaluate(({ BrowserWindow }) => {
    const win = BrowserWindow.getAllWindows()[0];
    for (const event of [
      { type: "step", id: "read", kind: "read", label: "Read", target: "result.txt", status: "done" },
      { type: "step", id: "build", kind: "term", label: "Run", target: "cargo test", status: "running" },
    ]) win.webContents.send("event", { topic: "thread://event", payload: { thread_id: "1", watched: true, event } });
  });
  const live = page.locator(".steps.live");
  await live.locator(".waitingOn .shimmer").waitFor({ timeout: 3000 });
  await live.getByText("result.txt").click({ timeout: 3000 });
  assert.equal(await live.locator(".head").getAttribute("aria-expanded"), "false");
  await live.getByText("cargo test").click();
  await live.getByText("result.txt").waitFor();
  await page.locator(".threadLink").getByText("Other work").click();
  await page.locator("header").getByText("Other work").waitFor();
  assert.deepEqual(await watches(0), []);
});

test("Settings finds Motion, shows this installation and distinguishes an offline check from up to date", async t => {
  const { app, page } = await threadPair(t);
  await page.getByTitle("Settings", { exact: true }).click();
  const search = page.getByPlaceholder("Search settings");
  await search.fill("motion");
  await page.locator(".sheet nav").getByText("Appearance").click();
  await page.getByLabel("Low power motion").click();
  assert.equal(await page.locator("html").getAttribute("data-motion"), "low");
  await search.fill("version");
  await page.locator(".sheet nav").getByText("General").click();
  // Use the same product name as the rest of the first-frame checks.
  await page.getByText(productName + " 0.3.9", { exact: false }).first().waitFor();
  const check = page.getByRole("button", { name: "Check for updates" });
  await app.evaluate(() => { (globalThis as any).feedOffline = true; });
  await check.click();
  await page.getByText(/check for updates. Try again/).waitFor();
  await app.evaluate(() => { (globalThis as any).feedOffline = false; });
  await check.click();
  await page.getByText(/up to date/).first().waitFor();
});

for (const view of ["Pilot", "remote", "drawer", "Swarm"]) test("inline guide opens on its own thread in " + view, async t => {
  const { app, page, commit } = await open(t, "light");
  await page.setViewportSize({ width: 1440, height: 800 });
  await commit();
  await app.evaluate((_, view) => {
    const engine = globalThis as any;
    engine.guide = [
      { id: 1, role: "user", kind: "text", body: "Which tool?" },
      { id: 2, role: "agent", kind: "text", body: "([when to use which](docs/when-to-use-which.md))" },
    ];
    if (view === "Pilot") {
      engine.pilot = { id: "scout", name: "Scout", role: "Reviewer", agent: "claude", model: "one" };
      engine.pilotFolder = "/pilot";
    } else if (view === "remote") engine.messages = engine.guide;
    else engine.sidePreview = true;
    engine.startEngine([{ id: "1", title: "Parent", workspace: "Studio", status: "Idle", copy: view === "remote" }]);
  }, view);
  await page.locator(".threadLink").getByText("Parent", { exact: true }).click();
  if (view === "Pilot") {
    await page.getByTitle("Workspace", { exact: true }).click();
    await page.locator(".sidebar").getByText("Scout", { exact: true }).click();
  } else if (view === "Swarm" || view === "drawer") {
    await page.getByTitle(view === "Swarm" ? "Swarm" : "1 side thread", { exact: true }).click();
    await page.getByText("Remote child", { exact: true }).first().click();
  }
  const guide = page.getByRole("link", { name: "when to use which" });
  await guide.press("Enter");
  await page.locator(".benchPane").getByText("Guide contents").waitFor({ timeout: 3000 });
  assert.deepEqual(await app.evaluate(() => (globalThis as any).guideRead),
    { thread: view === "Pilot" ? "9" : view === "remote" ? "1" : "2",
      project: view === "Pilot" ? "/pilot" : undefined, path: "docs/when-to-use-which.md" });
});

suite("the window", { concurrency: Number(process.env.AT_ONCE) || availableParallelism() }, () => { for (const add of tests) add(); });
