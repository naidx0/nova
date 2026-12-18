// The window's notices in the real app, light and dark: four coding threads that finish at once, one that stops to
// ask, Archive with its Undo, an error in the composer, a narrow window and a folded sidebar; then errors of one line
// and of two at four window sizes, the sidebar open and folded, each checked to cover nothing and move nothing. An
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
  // The notice stands in for the thread's title in the top bar: it stays in the title's box, at a width that reads,
  // and meets nothing else that shows, the sidebar included. Only the title's text steps aside. Every control in the
  // bar and the sidebar's top row stays visible and takes the pointer where it is, and the bar still drags the window
  // around the notice, which alone does not.
  const clear = async (pill, where) => {
    const look = await pill.evaluate((el) => {
      const box = el.getBoundingClientRect();
      const slotEl = el.closest(".noticeSlot"), bar = slotEl.closest("header");
      const slot = slotEl.getBoundingClientRect(), frame = bar.getBoundingClientRect();
      const over = (r) => r.width > 0 && r.height > 0
        && !(r.right <= box.left || r.left >= box.right || r.bottom <= box.top || r.top >= box.bottom);
      const content = [...document.querySelectorAll(".sidebar, main > :not(header), main > header > :not(.noticeSlot)")]
        .filter((n) => getComputedStyle(n).visibility !== "hidden");
      const region = (n) => getComputedStyle(n).getPropertyValue("-webkit-app-region");
      return {
        box: [box.left, box.top, box.right, box.bottom].map(Math.round),
        slot: [slot.left, slot.right].map(Math.round),
        met: content.filter((n) => over(n.getBoundingClientRect())).map((n) => n.tagName + "." + n.className),
        out: box.left < slot.left || box.right > slot.right || box.top < frame.top || box.bottom > frame.bottom,
        hidden: [...slotEl.children].filter((n) => !n.contains(el) && getComputedStyle(n).visibility !== "hidden").map((n) => n.tagName),
        drag: [region(bar), region(slotEl), region(el)],
      };
    });
    if (look.met.length || look.out || look.hidden.length || look.drag.join() !== "drag,none,no-drag")
      throw Error("the notice is out of its place (" + where + "): " + JSON.stringify(look));
    return look;
  };
  // The bar's and the sidebar top row's controls that are visible and take the pointer where they are: a notice
  // changes none of them.
  const reach = () => page.evaluate(() => [...document.querySelectorAll("main > header button, .sidebar > .line button")]
    .filter((b) => !b.closest("[data-sonner-toast]") && getComputedStyle(b).visibility !== "hidden" && (() => {
      const r = b.getBoundingClientRect();
      return r.width > 0 && b.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2));
    })()).map((b) => b.title || b.textContent.trim()));
  // A line cut short opens whole below the bar on focus, and Esc closes it.
  const disclose = async (pill, text, where) => {
    await pill.focus();
    const full = pill.locator(".toastFull");
    await full.waitFor();
    const look = await full.evaluate((el) => ({ text: el.textContent, top: el.getBoundingClientRect().top,
      bar: el.closest("header").getBoundingClientRect().bottom }));
    if (look.text !== text || look.top < look.bar) throw Error("the whole line does not open below the bar (" + where + "): " + JSON.stringify(look));
    return async () => {
      await page.keyboard.press("Escape");
      await full.waitFor({ state: "detached" });
    };
  };
  // Where the composer and the sidebar's list are, to the hundredth of a pixel: a notice must move neither.
  const layout = () => page.evaluate(() => Object.fromEntries([
    ["composer", ".composerArea > .composer"], ["list", ".sidebar .scroll"], ["transcript", ".transcript"],
  ].map(([name, sel]) => {
    const r = document.querySelector(sel)?.getBoundingClientRect();
    return [name, r ? [r.left, r.top, r.width, r.height].map((v) => Math.round(v * 100) / 100) : null];
  })));
  const same = (a, b, where) => {
    if (JSON.stringify(a) !== JSON.stringify(b)) throw Error("a notice moved the page (" + where + "): " + JSON.stringify({ a, b }));
  };
  // Folded, the sidebar's edge reads 0 (main.tsx keepSideWidth).
  const isOpen = () => document.querySelector(".split > .edge")?.getAttribute("aria-valuenow") !== "0";
  const showSidebar = async (want) => {
    if ((await page.evaluate(isOpen)) !== want) await click("Toggle sidebar");
    await page.waitForFunction((w) => (document.querySelector(".split > .edge")?.getAttribute("aria-valuenow") !== "0") === w, want);
    await page.waitForTimeout(500);
  };
  const clearToasts = async () => {
    // A notice with no room to show is dismissed all the same.
    for (const close of await page.locator("[data-sonner-toast] button[aria-label=Dismiss]").all())
      await close.evaluate((b) => b.click()).catch(() => {});
    await toasts.first().waitFor({ state: "detached", timeout: 15000 }).catch(() => {});
    // The pointer leaves the bar, so the next notice is shot at rest, not under it.
    await page.mouse.move(640, 300);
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
    // The narrow window, with the same notice: the title's box has no room, so it is drawn nowhere until the window
    // widens again.
    await page.setViewportSize(narrow);
    await page.waitForTimeout(450);
    await shot("narrow-" + theme);
    await page.setViewportSize(wide);
    await page.getByRole("button", { name: "Undo", exact: true }).click();
    await row.waitFor();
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
    await showSidebar(false);
    const kept = rows.filter({ hasText: "header styles " + theme }).first();
    await showSidebar(true);
    await kept.hover();
    await kept.getByTitle("Archive", { exact: true }).click();
    await showSidebar(false);
    await page.getByRole("button", { name: "Undo", exact: true }).waitFor();
    await page.waitForTimeout(500);
    await clear(toasts.filter({ hasText: "Archived" }).first(), "folded, 1280 px");
    await shot("collapsed-" + theme);
    await page.getByRole("button", { name: "Undo", exact: true }).click();
    await page.waitForTimeout(500);
    await clearToasts();
    // A settled thread, so the Settled shelf is there, open, at the list's foot.
    await showSidebar(true);
    await kept.hover();
    await kept.getByTitle("Settle", { exact: true }).click();
    await clearToasts();
    const shelf = page.locator(".sidebar button.shelf").filter({ hasText: "Settled" });
    if ((await shelf.getAttribute("aria-expanded")) === "false") await shelf.click();
    // Errors of one line and of two, at four window sizes, the sidebar open and folded: each stays in the title's box,
    // meets nothing, moves neither the composer nor the sidebar's list, and reads whole in its title.
    for (const [width, height] of [[760, 800], [1000, 600], [1100, 800], [1440, 900]]) {
      await page.setViewportSize({ width, height });
      for (const open of [true, false]) {
        await showSidebar(open);
        // The list scrolled to its foot, its last Settled row in view.
        await page.evaluate(() => document.querySelectorAll(".sidebar *").forEach((n) => {
          if (n.scrollHeight > n.clientHeight) n.scrollTop = n.scrollHeight;
        }));
        await page.waitForTimeout(200);
        for (const [lines, text] of [["one", "The engine stopped answering."],
          ["two", "Could not open the page: the preview server on port 4321 refused the connection twice."]]) {
          const where = width + "x" + height + ", sidebar " + (open ? "open" : "folded") + ", " + lines + " line";
          await clearToasts();
          const before = await layout(), controls = await reach();
          if (!controls.includes("Settle thread") && !controls.includes("Unsettle thread")) throw Error("no Settle control to check (" + where + ")");
          if (open && !controls.includes("Compose")) throw Error("no Compose to check (" + where + ")");
          const room = await page.evaluate(() => document.querySelector(".noticeSlot").getBoundingClientRect().width);
          await page.evaluate((t) => void Promise.reject(new Error(t)), text);
          const pill = toasts.filter({ hasText: text.slice(0, 16) }).first();
          const name = "slot-" + width + "-" + (open ? "open" : "folded") + "-" + lines + "-" + theme;
          if (room < 160) {
            // No room in the title's box: the notice is drawn nowhere, and nothing moves or hides for it.
            await pill.waitFor({ state: "attached" });
            await page.waitForTimeout(450);
            const seen = await pill.evaluate((el) => getComputedStyle(el).visibility);
            if (seen !== "hidden") throw Error("a notice with no room shows (" + where + ", " + room + " px)");
            same(before, await layout(), where);
            same(controls, await reach(), where + ", controls");
            console.log(where, "no room:", Math.round(room), "px");
            if (lines === "two") await shot(name);
            await clearToasts();
            continue;
          }
          await pill.waitFor();
          await page.waitForTimeout(450);
          const look = await clear(pill, where);
          same(before, await layout(), where);
          same(controls, await reach(), where + ", controls");
          // One line; one too long for its place ends in an ellipsis, and the whole of it is its text and its title.
          const title = await pill.locator(".toastTitle").evaluate((el) => ({
            height: el.getBoundingClientRect().height, line: parseFloat(getComputedStyle(el).lineHeight),
            text: el.textContent, title: el.querySelector("[title]")?.getAttribute("title"),
          }));
          if (title.height > title.line + 1 || title.text !== text || title.title !== text)
            throw Error("the notice is not one whole line (" + where + "): " + JSON.stringify(title));
          console.log(where, JSON.stringify(look));
          const closeFull = lines === "two" ? await disclose(pill, text, where) : null;
          if (lines === "two" || !open) await shot(name);
          if (closeFull) await closeFull();
          await clearToasts();
          same(before, await layout(), where + ", after it left");
        }
      }
    }
    await page.setViewportSize(wide);
    await showSidebar(true);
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
