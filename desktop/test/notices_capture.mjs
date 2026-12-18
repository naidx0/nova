// The window's notices in the real app, light and dark, at one window size: four coding threads that finish at once,
// one that stops to ask, Archive with its Undo, an error in the composer, a narrow window and a folded sidebar. An
// isolated world as capture.mjs makes (fake agent CLIs, a throwaway profile). Shots land in
// target/proof/desktop/notices/shots/ (NOTICES_SHOTS overrides the folder, so two builds can be shot side by side).
//
//   cargo build --locked -p seq-bridge -p sequence-daemon && npm run build --prefix desktop
//   cd desktop && node test/notices_capture.mjs
import { chromium } from "playwright-core";
import { spawn, execFileSync } from "node:child_process";
import { createInterface } from "node:readline";
import { once } from "node:events";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve, dirname, delimiter } from "node:path";
import { fileURLToPath } from "node:url";
import executablePath from "electron";
// product-copy: begin
import { makeWorld } from "../../.claude/skills/verify-nova/verify-nova.mjs";
// product-copy: end

const world = mkdtempSync(join(tmpdir(), "notices-")),
  evidence = resolve("../target/proof/desktop/notices"),
  shots = resolve(process.env.NOTICES_SHOTS || join(evidence, "shots"));
mkdirSync(shots, { recursive: true });
// Long enough that a thread is read running before it ends, short enough that three end together.
const env = makeWorld({ world, evidence }, { env: ["FAKE_REPLY_MS=2500"] }, fileURLToPath(import.meta.url));
// What the fake agent asks a yes for in each turn: nothing, until the scene of the thread that stops to ask.
const asks = join(world, "asks.json");
writeFileSync(asks, "[]");
env.FAKE_ASKS_FILE = asks;
const git = execFileSync(process.platform === "win32" ? "where.exe" : "which", ["git"], { encoding: "utf8" }).split(/\r?\n/)[0];
env.PATH += delimiter + dirname(git);
env.GIT_CONFIG_NOSYSTEM = "1";
env.GIT_CONFIG_GLOBAL = process.platform === "win32" ? "NUL" : "/dev/null";
env.HTTP_PROXY = env.HTTPS_PROXY = "http://127.0.0.1:1";
env.NO_PROXY = "localhost,127.0.0.1";
const project = join(world, "Studio");
mkdirSync(project, { recursive: true });
writeFileSync(join(project, "README.md"), "# Studio\n");
execFileSync("git", ["init", "-q"], { cwd: project, env });

const child = spawn(
  executablePath,
  ["--disable-background-networking", "--no-proxy-server", "--remote-debugging-address=127.0.0.1", "--remote-debugging-port=0", "."],
  { env, windowsHide: true, stdio: ["ignore", "ignore", "pipe"] },
);
const exited = once(child, "exit");
let app, page;
try {
  const url = await new Promise((done, fail) => {
    const timer = setTimeout(() => fail(Error("No browser endpoint")), 20000);
    createInterface({ input: child.stderr }).on("line", (line) => {
      const match = line.match(/DevTools listening on (ws:\/\/127\.0\.0\.1:\d+\/\S+)/);
      if (match) {
        clearTimeout(timer);
        done(match[1]);
      }
    });
  });
  app = await chromium.connectOverCDP(url);
  const context = app.contexts()[0];
  page = context.pages()[0] || (await context.waitForEvent("page", { timeout: 15000 }));
  page.setDefaultTimeout(20000);
  page.on("pageerror", (error) => console.error(error.message));
  const wide = { width: 1280, height: 800 }, narrow = { width: 760, height: 800 };
  await page.setViewportSize(wide);
  await page.bringToFront();
  // The person is at the window throughout: the app reads it so, whatever the desktop's focus is while this runs.
  await page.evaluate(() => (Document.prototype.hasFocus = () => true));
  const call = (method, params) => page.evaluate(([m, p]) => window.nova.call(m, p), [method, params]);
  const click = (t) => page.getByTitle(t, { exact: true }).first().click();
  const shot = (name) => page.screenshot({ path: join(shots, name + ".png") });
  const setTheme = async (theme) => {
    await click("Account");
    await page.locator(".profileMenu").getByRole("button", { name: theme[0].toUpperCase() + theme.slice(1), exact: true }).click();
    await page.keyboard.press("Escape");
    await page.mouse.move(640, 300);
  };
  const toasts = page.locator("[data-sonner-toast]");
  // The notice covers neither the composer nor the transcript, and stays in the window: their rects do not meet.
  const clear = async (pill, where) => {
    const look = await pill.evaluate((el) => {
      const box = el.getBoundingClientRect();
      const rect = (sel) => document.querySelector(sel)?.getBoundingClientRect();
      const over = (r) => !!r && !(r.right <= box.left || r.left >= box.right || r.bottom <= box.top || r.top >= box.bottom);
      const at = (r) => r && [r.left, r.top, r.right, r.bottom].map(Math.round);
      const composer = rect(".composerArea > .composer"), transcript = rect(".transcript");
      return {
        box: at(box), composer: at(composer), transcript: at(transcript),
        clash: [over(composer) && "composer", over(transcript) && "transcript",
          (box.left < 0 || box.top < 0 || box.right > innerWidth || box.bottom > innerHeight) && "window"].filter(Boolean),
      };
    });
    if (look.clash.length) throw Error("the notice covers the " + look.clash.join(" and ") + " (" + where + "): " + JSON.stringify(look));
  };
  const clearToasts = async () => {
    for (const close of await page.getByRole("button", { name: "Dismiss", exact: true }).all()) await close.click().catch(() => {});
    await toasts.first().waitFor({ state: "detached", timeout: 15000 }).catch(() => {});
  };
  await page.waitForSelector("textarea");
  const { providers } = await call("models");
  const model = providers.find((p) => p.id === "claude").models[0].id;
  await call("project", { path: project, name: "Studio" });
  await call("account", { provider: "claude", label: "Studio", model });
  // In Ask mode Claude asks before it runs a tool, so the thread that wants a yes stops for it.
  const send = (text, permission_mode) =>
    call("send", { project, machine: "local", worktree: false, provider: "claude", model, effort: "medium", text, permission_mode });
  const rows = page.locator(".threadRow");
  let made = 0;
  for (const theme of ["light", "dark"]) {
    await page.setViewportSize(wide);
    await setTheme(theme);
    await clearToasts();
    // Four threads that end together, none of them open: the burst. The last runs in Ask mode, so its next turn can
    // stop to ask.
    const names = ["Fix the login redirect", "Tidy the header styles", "Add a test for empty sections"];
    for (const n of names) await send(n + " " + theme);
    const planning = await send("Plan the database migration " + theme, "default");
    made += names.length + 1;
    await click("Refresh");
    await rows.nth(made - 1).waitFor();
    // Running first, then done: the window reads home on each change.
    await page.waitForFunction((n) => document.querySelectorAll(".threadRow").length >= n, made);
    await page.waitForTimeout(3600);
    await shot("burst-" + theme);
    await clearToasts();
    // One stops to ask.
    writeFileSync(asks, JSON.stringify([["AskUserQuestion", { questions: [{ question: "Which database should the migration target?",
      header: "Database", multiSelect: false, options: [{ label: "Postgres", description: "The production database" },
        { label: "SQLite", description: "The local test database" }] }] }]]));
    // A thread the window has already read stops to ask: news only says what moved since the last read.
    await call("send", { thread_id: planning, worktree: false, provider: "claude", model, effort: "medium",
      text: "Which database should it target? " + theme });
    // The row says Needs you from the same read of home that raises its notice (if the build raises one).
    await click("Refresh");
    await rows.filter({ hasText: "database migration " + theme }).getByText("Needs you").waitFor();
    await page.waitForTimeout(450);
    await shot("needs-you-" + theme);
    writeFileSync(asks, "[]");
    await clearToasts();
    // Archive, with its Undo, from inside another thread: the transcript stays in view.
    await rows.filter({ hasText: "test empty sections" }).first().locator(".threadLink").click();
    await page.locator(".transcript").first().waitFor();
    const row = rows.filter({ hasText: "login redirect " + theme }).first();
    await row.hover();
    await row.getByTitle("Archive", { exact: true }).click();
    await page.getByRole("button", { name: "Undo", exact: true }).waitFor();
    await page.waitForTimeout(450);
    await shot("archive-" + theme);
    // The narrow window, with the same notice.
    await page.setViewportSize(narrow);
    await page.waitForTimeout(450);
    await shot("narrow-" + theme);
    await page.getByRole("button", { name: "Undo", exact: true }).click();
    await row.waitFor();
    await page.setViewportSize(wide);
    await clearToasts();
    // An error in the composer: a picture it cannot send.
    await page.locator(".composer").evaluate((el) => {
      const data = new DataTransfer();
      data.items.add(new File(["x"], "scan.bmp", { type: "image/bmp" }));
      el.dispatchEvent(new DragEvent("drop", { dataTransfer: data, bubbles: true, cancelable: true }));
    });
    await page.getByText("Choose PNG, JPEG, WebP or GIF images up to 25 MB each.").first().waitFor();
    await page.waitForTimeout(450);
    await shot("composer-error-" + theme);
    // The next edit clears it.
    await page.locator("textarea").fill("x");
    await page.locator("textarea").fill("");
    await page.locator(".composerAlert").waitFor({ state: "detached" });
    await clearToasts();
    // The sidebar folded, and a notice.
    await click("Toggle sidebar");
    await page.waitForTimeout(500);
    const kept = rows.filter({ hasText: "header styles " + theme }).first();
    await click("Toggle sidebar");
    await page.waitForTimeout(500);
    await kept.hover();
    await kept.getByTitle("Archive", { exact: true }).click();
    await click("Toggle sidebar");
    await page.getByRole("button", { name: "Undo", exact: true }).waitFor();
    await page.waitForTimeout(500);
    await clear(toasts.filter({ hasText: "Archived" }).first(), "folded, 1280 px");
    await shot("collapsed-" + theme);
    await page.getByRole("button", { name: "Undo", exact: true }).click();
    await page.waitForTimeout(500);
    await clearToasts();
    // Folded and narrow together, at two widths, with a one-line and a two-line error: the notice covers neither the
    // composer nor the transcript, and stays in the window.
    for (const width of [760, 1100]) {
      await page.setViewportSize({ width, height: 800 });
      for (const [lines, text] of [["one", "The engine stopped answering."],
        ["two", "Could not open the page: the preview server on port 4321 refused the connection twice."]]) {
        await clearToasts();
        await page.evaluate((t) => void Promise.reject(new Error(t)), text);
        const pill = toasts.filter({ hasText: text.slice(0, 16) }).first();
        await pill.waitFor();
        await page.waitForTimeout(450);
        await clear(pill, width + " px, " + lines + " line");
        // At most two lines show: the title's box is no taller than two of them.
        const title = await pill.locator(".toastTitle").evaluate((el) => [el.getBoundingClientRect().height, parseFloat(getComputedStyle(el).lineHeight)]);
        if (title[0] > 2 * title[1] + 1) throw Error("the notice shows more than two lines: " + JSON.stringify(title));
        await shot("folded-" + width + "-" + lines + "-" + theme);
      }
    }
    await clearToasts();
    await page.setViewportSize(wide);
    await click("Toggle sidebar");
    await page.waitForTimeout(500);
  }
  console.log("Shot the notices in", shots);
} catch (err) {
  console.error(String(err));
  if (page && !page.isClosed()) await page.screenshot({ path: join(evidence, "failure.png") });
  throw err;
} finally {
  try {
    if (page && !page.isClosed()) await page.evaluate(() => setTimeout(() => window.close(), 350));
    await app?.close();
    await Promise.race([exited, new Promise((r) => setTimeout(r, 10000))]);
  } finally {
    child.stderr.destroy();
    if (child.exitCode === null) child.kill();
    rmSync(world, { recursive: true, force: true, maxRetries: 5, retryDelay: 400 });
  }
}
