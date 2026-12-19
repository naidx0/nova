// Tables in a reply in the real app, light and dark: two short tables under sibling headings share a row when the
// reply has room for both and stack when it does not (window widths, the Tools pane open and a larger zoom), and a
// long table under its own heading keeps the column. At each size the script measures the row against the width it
// asks for, that no cell breaks a word, that nothing reaches past the reply, and that a selection of the row copies
// both tables in reading order. An isolated world as capture.mjs makes (fake agent CLIs, a throwaway profile). Shots
// land in target/proof/desktop/tables/shots/ (TABLES_SHOTS overrides the folder, so two builds can be shot side by side).
//
//   cargo build --locked -p seq-bridge -p sequence-daemon && npm run build --prefix desktop
//   cd desktop && node test/tables_capture.mjs
import { chromium } from "playwright-core";
import { spawn, execFileSync } from "node:child_process";
import { createInterface } from "node:readline";
import { once } from "node:events";
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve, dirname, delimiter } from "node:path";
import { fileURLToPath } from "node:url";
import executablePath from "electron";
// product-copy: begin
import { makeWorld } from "../../.claude/skills/verify-nova/verify-nova.mjs";
// product-copy: end

const world = realpathSync(mkdtempSync(join(tmpdir(), "tables-"))),
  evidence = resolve("../target/proof/desktop/tables"),
  shots = resolve(process.env.TABLES_SHOTS || join(evidence, "shots"));
mkdirSync(shots, { recursive: true });
const reply = join(world, "reply.md");
writeFileSync(reply, [
  "I compared the two layouts on the same reply column.",
  "## Design decisions\n\n| Area | Choice |\n|---|---|\n| Layout | Side by side when there is room |\n| Tables | Hairline rows, no grid |\n| Copy | Same text as before |",
  "## Measurements\n\n| Metric | Before | After |\n|---|--:|--:|\n| Column | 744 px | 744 px |\n| Grid lines | 14 | 4 |\n| Height | 412 px | 236 px |",
  "Both tables read in the same order when they stack. The notes in `src/app.ts` explain the cut-off.",
  "## Options compared\n\n| Option | What it does | Why we did not pick it |\n|---|---|---|\n| Fixed two columns | Always splits the reply into two columns at any width | Cramps both tables in a narrow pane and at a large zoom |\n| Model hint | Lets the reply ask for a layout with a marker | Needs every agent to learn a new marker, see [the notes](https://example.com/notes) |",
  "That is all.",
].join("\n\n") + "\n");
const env = makeWorld({ world, evidence }, { env: ["FAKE_REPLY_MS=5"], reply }, fileURLToPath(import.meta.url));
env.HTTP_PROXY = env.HTTPS_PROXY = "http://127.0.0.1:1";
env.NO_PROXY = "localhost,127.0.0.1";
const project = join(world, "Studio");
writeFileSync(join(project, "README.md"), "# Studio\n");
const git = execFileSync(process.platform === "win32" ? "where.exe" : "which", ["git"], { encoding: "utf8" }).split(/\r?\n/)[0];
env.PATH += delimiter + dirname(git);
env.GIT_CONFIG_NOSYSTEM = "1";
env.GIT_CONFIG_GLOBAL = process.platform === "win32" ? "NUL" : "/dev/null";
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
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.bringToFront();
  await page.evaluate(() => (Document.prototype.hasFocus = () => true));
  const call = (method, params) => page.evaluate(([m, p]) => window.nova.call(m, p), [method, params]);
  const click = (t) => page.getByTitle(t, { exact: true }).first().click();
  const setTheme = async (theme) => {
    await click("Account");
    await page.locator(".profileMenu").getByRole("button", { name: theme[0].toUpperCase() + theme.slice(1), exact: true }).click();
    await page.keyboard.press("Escape");
    await page.mouse.move(5, 400);
  };
  await page.waitForSelector("textarea");
  const { providers } = await call("models");
  const model = providers.find((p) => p.id === "claude").models[0].id;
  await call("project", { path: project, name: "Studio" });
  await call("account", { provider: "claude", label: "Studio", model });
  await call("send", { project, machine: "local", worktree: false, provider: "claude", model, effort: "medium",
    text: "Compare the two table layouts and measure them." });
  await click("Refresh");
  await page.locator(".threadRow").first().click();
  await page.locator("article .mdTables").waitFor();
  await page.waitForFunction(() => !document.querySelector("article.streaming") && /That is all/.test(document.querySelector("article")?.innerText ?? ""));

  // A trailing full-width heading in a live reply must not create extra tracks between tiny tables.
  await page.locator("article .mdTables").evaluate((row) => {
    const probe = row.cloneNode(true);
    probe.style.setProperty("--tables-min", "4ch");
    const notes = document.createElement("section");
    notes.style.gridColumn = "1 / -1";
    notes.textContent = "Notes";
    probe.replaceChildren(probe.children[0], probe.children[1], notes);
    row.after(probe);
    const [a, b, full] = [...probe.children].map((s) => s.getBoundingClientRect());
    probe.remove();
    if (a.top !== b.top || Math.abs(b.right - full.right) > 1)
      throw Error("a trailing heading squeezed the two tables into " + (b.right - a.left) + " of " + full.width);
  });

  // What the reply's tables look like at the size the window is now.
  const measure = () => page.evaluate(() => {
    const article = [...document.querySelectorAll(".transcript article")].find((a) => a.querySelector(".mdTables"));
    const row = article.querySelector(".mdTables");
    const [a, b] = [...row.children].map((s) => s.getBoundingClientRect());
    const probe = document.createElement("div");
    probe.style.width = "var(--tables-min)";
    row.append(probe);
    const min = probe.getBoundingClientRect().width;
    probe.remove();
    // Boxes under a CSS zoom come back zoomed; a computed length does not.
    const gap = parseFloat(getComputedStyle(row).columnGap) * (Number(document.documentElement.style.zoom) || 1);
    const box = article.getBoundingClientRect();
    // A word of a cell's own text that the browser split over two lines.
    const broken = [];
    for (const cell of article.querySelectorAll("td, th"))
      for (const node of [...cell.childNodes].filter((n) => n.nodeType === 3)) {
        for (const m of node.textContent.matchAll(/\S+/g)) {
          const r = document.createRange();
          r.setStart(node, m.index);
          r.setEnd(node, m.index + m[0].length);
          if (new Set([...r.getClientRects()].map((q) => Math.round(q.top))).size > 1) broken.push(m[0]);
        }
      }
    const past = [...article.querySelectorAll("table, h2, p")]
      .filter((n) => n.getBoundingClientRect().right > box.right + 0.5).map((n) => n.tagName + " " + n.textContent.slice(0, 20));
    const sel = getSelection();
    sel.selectAllChildren(row);
    const copied = sel.toString();
    sel.removeAllRanges();
    // A streamed standalone table keeps a section to preserve selection. Require the actual option table to
    // remain outside the grid and its containing block to span the full column, regardless of that wrapper.
    const standalone = [...article.querySelectorAll("table")].filter((table) => !table.closest(".mdTables"));
    const lone = standalone.length;
    if (lone === 1) {
      const table = standalone[0], parent = table.parentElement.getBoundingClientRect();
      if (!table.textContent.includes("Fixed two columns") || Math.abs(parent.width - box.width) > 1 ||
          Math.abs(parent.left - box.left) > 1) throw Error("the long table lost its full-width column");
    }
    const grid = [...article.querySelectorAll("td")][0];
    return {
      reply: Math.round(box.width), row: Math.round(row.getBoundingClientRect().width), min: Math.round(min), gap,
      side: Math.abs(a.top - b.top) < 0.5 && b.left >= a.right, stacked: b.top >= a.bottom,
      fits: row.getBoundingClientRect().width >= 2 * min + gap - 0.5,
      broken, past, lone, overflow: article.scrollWidth - article.clientWidth,
      order: ["Design decisions", "Side by side", "Measurements", "412 px"].map((w) => copied.indexOf(w)),
      line: getComputedStyle(grid).borderLeftWidth + " " + getComputedStyle(grid).borderBottomStyle,
    };
  });
  const scenes = [
    { name: "1280", width: 1280, expect: "side" },
    { name: "1000", width: 1000, expect: "side" },
    { name: "760", width: 760 },
    { name: "620", width: 620, expect: "stacked", long: true },
    { name: "1280-tools", width: 1280, tools: true },
    { name: "1280-zoom125", width: 1280, zoom: 1.25, expect: "side" },
    { name: "1280-zoom150", width: 1280, zoom: 1.5 },
    { name: "1280-zoom200", width: 1280, zoom: 2, expect: "stacked" },
  ];
  const report = [];
  for (const theme of ["light", "dark"]) {
    await page.setViewportSize({ width: 1280, height: 800 });
    await setTheme(theme);
    for (const s of scenes) {
      await page.setViewportSize({ width: s.width, height: 800 });
      if (s.tools) await click("Tools");
      // A larger zoom in CSS pixels: the reply's column holds fewer of them, as with the browser's own zoom.
      if (s.zoom) await page.evaluate((z) => (document.documentElement.style.zoom = String(z)), s.zoom);
      await page.waitForTimeout(450);
      // The row's headings clear the transcript's faded top edge.
      const scrollTo = (sel) => page.evaluate((sel) => {
        const t = document.querySelector(".transcript"), el = document.querySelector(sel);
        t.scrollTop += el.getBoundingClientRect().top - t.getBoundingClientRect().top - 96 * (Number(document.documentElement.style.zoom) || 1);
      }, sel);
      await scrollTo("article .mdTables");
      const m = await measure();
      const where = theme + " " + s.name + ": " + JSON.stringify(m);
      if (m.side === m.stacked) throw Error("the two tables neither share a row nor stack: " + where);
      if (m.side !== m.fits) throw Error("the row does not follow the width its tables ask for: " + where);
      if (s.expect && !m[s.expect]) throw Error("expected " + s.expect + ": " + where);
      if (m.broken.length) throw Error("a cell broke a word: " + where);
      if (m.past.length || m.overflow > 0) throw Error("something reaches past the reply: " + where);
      if (m.lone !== 1) throw Error("the long table left the column: " + where);
      if (m.order.some((i, k) => i < 0 || (k && i < m.order[k - 1]))) throw Error("a selection of the row copies out of order: " + where);
      if (m.line !== "0px solid") throw Error("a cell still draws a grid line: " + where);
      report.push(theme + " " + s.name + ": reply " + m.reply + " px, row " + m.row + " px, each needs " + m.min + " px, " + (m.side ? "side by side" : "stacked"));
      await page.screenshot({ path: join(shots, "tables-" + s.name + "-" + theme + ".png") });
      if (s.long) {
        await scrollTo("article table:not(.mdTables table)");
        await page.screenshot({ path: join(shots, "tables-" + s.name + "-long-" + theme + ".png") });
      }
      if (s.zoom) await page.evaluate(() => (document.documentElement.style.zoom = ""));
      if (s.tools) await click("Tools");
    }
  }
  writeFileSync(join(evidence, "tables.txt"), report.join("\n") + "\n");
  console.log(report.join("\n"));
  console.log("Shot the tables in", shots);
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
