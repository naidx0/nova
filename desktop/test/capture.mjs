import { chromium } from "playwright-core";
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { once } from "node:events";
// product-copy: begin
import { makeWorld } from "../../.claude/skills/verify-nova/verify-nova.mjs";
// product-copy: end
import {
  mkdtempSync,
  realpathSync,
  mkdirSync,
  readFileSync,
  writeFileSync,
  rmSync,
  existsSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { execFileSync } from "node:child_process";
import { crc32, deflateSync } from "node:zlib";
import { join, resolve, dirname, delimiter } from "node:path";
import { fileURLToPath } from "node:url";
import assert from "node:assert/strict";
import executablePath from "electron";
import { memory } from "./memory.mjs";
import { verifyTeach } from "./teach_live.mjs";
const world = realpathSync(mkdtempSync(join(tmpdir(), "client-"))),
  evidence = resolve("../target/proof/desktop");
mkdirSync(evidence, { recursive: true });
const project = join(world, "Studio");
// A small grey picture, for a step that reads one.
function png(width, height) {
  const chunk = (type, data) => {
    const head = Buffer.alloc(8);
    head.writeUInt32BE(data.length);
    head.write(type, 4);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(Buffer.concat([head.subarray(4), data])));
    return Buffer.concat([head, data, crc]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width);
  ihdr.writeUInt32BE(height, 4);
  ihdr.set([8, 2, 0, 0, 0], 8);
  const row = Buffer.concat([Buffer.from([0]), Buffer.alloc(width * 3, 0x80)]);
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk("IHDR", ihdr),
    chunk("IDAT", deflateSync(Buffer.concat(Array(height).fill(row)))),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}
const reply = join(world, "reply.md");
// What the reviewer finds in the coding thread's change below: one finding of each severity on its two files.
const reviewReply = join(world, "review.md");
writeFileSync(reviewReply, "I read the diff and both files it touches.\n\n```json\n" + JSON.stringify({
  findings: [
    { severity: "P1", title: "A missing section throws before it is checked",
      why: "pageTitle() calls section.trim() first, so a caller that passes no section crashes instead of getting Studio.",
      file: "navigation.ts", start: 2, end: 2, fix: "Trim section ?? '' so a missing section falls back to Studio." },
    { severity: "P2", title: "The workspace name is fixed to Studio",
      why: "Every title ends in Studio, so pages in any other workspace show the wrong name.",
      file: "navigation.ts", start: 3, end: 3, fix: "Take the workspace name as a second argument." },
    { severity: "P3", title: "The test covers only the empty title",
      why: "navigation.test.ts checks the fallback but not a named section, so a broken separator would still pass.",
      file: "navigation.test.ts", start: 3, end: 3 },
  ],
}) + "\n```\n");
const env = makeWorld(
  { world, evidence },
  { env: ["FAKE_REPLY_MS=50", "FAKE_REVIEW_FILE=" + reviewReply], reply },
  fileURLToPath(import.meta.url),
);
env.PATH +=
  delimiter +
  dirname(
    execFileSync(
      process.platform === "win32" ? "where.exe" : "which",
      ["git"],
      { encoding: "utf8" },
    ).split(/\r?\n/)[0],
  );
env.GIT_CONFIG_NOSYSTEM = "1";
env.GIT_CONFIG_GLOBAL = process.platform === "win32" ? "NUL" : "/dev/null";
// A recorded update check, three releases past this one, read from a local file: the rail's update button and its
// sheet are shot without a feed (makeWorld keeps NOVA_DISABLE_UPDATE_CHECK set, so nothing is read from the network).
const running = /^version\s*=\s*"(\d+)\.(\d+)\.(\d+)"/m.exec(readFileSync(resolve("../Cargo.toml"), "utf8")).slice(1).map(Number);
const ahead = (n) => [running[0], running[1], running[2] + n].join(".");
const updateFixture = join(world, "update-check.json");
writeFileSync(updateFixture, JSON.stringify({
  refused: null,
  releases: [
    { version: ahead(3), notes: "- **Update every computer at once.** From one sheet.\n- **Resume after restart.** The open thread comes back.", url: "file:///none", sha256: "0".repeat(64), size: 1 },
    { version: ahead(2), notes: "Faster start on a cold cache. Quieter rail.", url: "file:///none", sha256: "0".repeat(64), size: 1 },
    { version: ahead(1), notes: "- Fixes a crash when a computer goes offline mid handoff", url: "file:///none", sha256: "0".repeat(64), size: 1 },
  ],
}));
env.NOVA_UPDATE_FIXTURE = updateFixture;
env.HTTP_PROXY = env.HTTPS_PROXY = "http://127.0.0.1:1";
env.NO_PROXY = "localhost,127.0.0.1";
const git = (...a) => execFileSync("git", a, { env, cwd: project });
git("init", "-q");
// The Overview shots run a dev server in this folder (actions.json in the app's own folder, written then): git leaves
// that folder out of the change.
// product-copy: begin (the app's own folder in a project)
const own = ".nova";
// product-copy: end
writeFileSync(join(project, ".git", "info", "exclude"), own + "/\n");
// That server is the actions fixture's, under a fake `vite` on the app's PATH, run by this node.
const serve = resolve("../tests/fixtures/actions-project/tasks.js");
writeFileSync(join(world, "bin", process.platform === "win32" ? "vite.cmd" : "vite"), process.platform === "win32"
  ? `@echo off\r\n"${process.execPath}" "${serve}" serve\r\n` : `#!/bin/sh\nexec "${process.execPath}" "${serve}" serve\n`, { mode: 0o755 });
// The fake reports Edit and Write before streaming its reply, so both files belong to this turn.
const edits = join(world, "edits.txt");
env.FAKE_SCRIPT_FILE = edits;
writeFileSync(edits, [
  "CODER WRITE navigation.ts",
  "CODER export function pageTitle(section: string) {",
  "CODER   const name = section.trim()",
  "CODER   return name ? name + ' / Studio' : 'Studio'",
  "CODER }",
  "CODER END",
  "CODER WRITE navigation.test.ts",
  "CODER import { pageTitle } from './navigation'",
  "CODER",
  "CODER console.assert(pageTitle('') === 'Studio')",
  "CODER END",
].join("\n"));
writeFileSync(
  join(project, "navigation.ts"),
  "export function pageTitle(section: string) {\n  return section\n}\n",
);
git("add", "--", "navigation.ts");
git(
  "-c",
  "user.name=Test",
  "-c",
  "user.email=test@example.com",
  "commit",
  "-qm",
  "Initial navigation",
);
writeFileSync(
  reply,
  "Updated **page titles** to include the workspace name. Empty sections now fall back to `Studio`.\n\n- Kept the section name first for quick scanning.\n- Added a test for the empty state.\n\n```ts\nconst name = section.trim()\nreturn name ? name + ' / Studio' : 'Studio'\n```\n\nThe preview runs at http://localhost:4321.",
);
const logs = join(world, "home", ".claude", "projects", "studio");
mkdirSync(logs, { recursive: true });
writeFileSync(
  join(logs, "history.jsonl"),
  Array.from({ length: 30 }, (_, i) =>
    ["claude-sonnet-4-5", "claude-opus-4-5", "claude-haiku-4-5"]
      .map((model, series) =>
        JSON.stringify({
          type: "assistant",
          sessionId: "studio",
          timestamp: new Date(Date.now() - 86400000 * i).toISOString(),
          message: {
            id: "msg_" + i + "_" + series,
            role: "assistant",
            model,
            usage: {
              input_tokens: Math.round(
                (8000 + ((i * 6521) % 22000)) / (1 + series),
              ),
              output_tokens: 3000 + i * 34,
            },
          },
        }),
      )
      .join("\n"),
  ).join("\n") + "\n",
);
const exe = process.argv[2] ? resolve(process.argv[2]) : executablePath;
const child = spawn(
  exe,
  [
    "--disable-background-networking",
    "--no-proxy-server",
    "--remote-debugging-address=127.0.0.1",
    "--remote-debugging-port=0",
    ...(process.argv[2] ? [] : ["test/capture_host.cjs"]),
  ],
  { env, windowsHide: true, stdio: ["ignore", "ignore", "pipe"] },
);
const exited = once(child, "exit");
let app, page;
try {
  const lines = createInterface({ input: child.stderr });
  const url = await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(Error("No browser endpoint")), 20000);
    lines.on("line", (line) => {
      const match = line.match(
        /DevTools listening on (ws:\/\/127\.0\.0\.1:\d+\/\S+)/,
      );
      if (match) {
        clearTimeout(timer);
        resolve(match[1]);
      }
    });
  });
  app = await chromium.connectOverCDP(url);
  const context = app.contexts()[0];
  page =
    context.pages()[0] ||
    (await context.waitForEvent("page", { timeout: 15000 }));
  page.setDefaultTimeout(12000);
  // Keep animation checks independent of the host accessibility setting.
  await page.emulateMedia({ reducedMotion: "no-preference" });
  page.on("pageerror", (error) => console.error(error.message));
  const call = (method, params) =>
    page.evaluate(
      ([method, p]) => window.nova.call(method, p),
      [method, params],
    );
  const click = (t) => page.getByTitle(t, { exact: true }).first().click();
  const btn = (t) =>
    page.getByRole("button", { name: t, exact: true }).first().click();
  // The avatar opens the account popover; its Appearance segment sets the theme.
  const setTheme = async (theme) => {
    await click("Account");
    await page
      .locator(".profileMenu")
      .getByRole("button", { name: theme[0].toUpperCase() + theme.slice(1), exact: true })
      .click();
    await page.keyboard.press("Escape");
  };
  // Each plan window is one line: its name, a solid bar filled in the provider's colour to what is left, "N% left"
  // and the reset, every part centred on the bar's line and none wrapping.
  const checkBars = async (scope) => {
    const bars = page.locator(scope + " .quotaBar[role=meter]");
    await bars.first().waitFor();
    assert.ok(await bars.evaluateAll((meters) => meters.length > 0 && meters.every((m) => {
      const left = Number(m.getAttribute("aria-valuenow"));
      const token = { claude: "--u0", codex: "--add-text", gemini: "--mark-azure", antigravity: "--mark-cyan" };
      const probe = document.body.appendChild(document.createElement("i"));
      probe.style.background = "var(" + (token[m.dataset.provider] ?? "--u1") + ")";
      const ink = getComputedStyle(probe).backgroundColor;
      probe.remove();
      const box = m.getBoundingClientRect(), fill = m.querySelector("i"), row = m.closest(".um");
      const mid = (r) => r.top + r.height / 2;
      const figure = row.querySelector(".um-f .fig");
      const reading = figure.getAttribute("aria-label") || figure.textContent;
      return m.dataset.provider && m.getAttribute("aria-valuetext") === left + "% left" &&
        new RegExp("^" + left + "% left$").test(reading) &&
        box.width >= 48 && box.height > 0 && getComputedStyle(fill).backgroundColor === ink &&
        Math.abs(fill.getBoundingClientRect().width - box.width * left / 100) < 1.5 &&
        [...row.children].every((c) => Math.abs(mid(c.getBoundingClientRect()) - mid(box)) <= 2 &&
          (c === m || c.offsetHeight <= Math.ceil(parseFloat(getComputedStyle(c).lineHeight)) + 1));
    })), scope + " shows each plan window on one line: a provider-coloured bar of what is left and its percent left");
  };
  // A measure once the layout has settled: after a resize the panes and the column move for a few frames, so wait
  // until two measures, each two animation frames apart, agree.
  const steady = async (measure) => {
    let last = "";
    for (let i = 0; i < 60; i++) {
      await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
      const now = JSON.stringify(await measure());
      if (now === last) return JSON.parse(now);
      last = now;
    }
    throw Error("the layout never settled: " + last);
  };
  const t0 = Date.now();
  const snap = async (name) => {
    console.log("SNAP", name, Date.now() - t0);
    for (const theme of ["light", "dark"]) {
      // The modal blocks the account menu. Use its theme attribute for this scene.
      if (name === "import-projects")
        await page.evaluate(t => document.documentElement.dataset.theme = t, theme);
      else if ((await page.locator("html").getAttribute("data-theme")) !== theme)
        await setTheme(theme);
      await page.waitForTimeout(600);
      assert.equal(
        await page.locator("html").getAttribute("data-theme"),
        theme,
      );
      if (name === "permissions" && !(await page.locator(".modeSlots").isVisible())) {
        if (!(await page.locator(".picker").isVisible())) await page.locator(".model").click();
        await page.locator(".picker .pickMode").click();
        await page.locator(".modeSlots").waitFor();
        await page.waitForTimeout(550);
      }
      if (name === "overview-drawer" && !(await page.locator('.overview[data-drawer="open"]').count())) {
        await btn("Overview");
        await page.locator('.overview[data-drawer="open"]').waitFor();
        await page.waitForTimeout(550);
      }
      if ((name === "picker" || name === "picker-speed" || name === "models") && !(await page.locator(".picker").isVisible())) {
        await page.locator(".model").click();
        await page.locator(".effortTrack").waitFor();
        if (name === "models") {
          await page.locator(".pickModel").click();
          await page.getByText("Favorites", { exact: true }).waitFor();
        }
        await page.waitForTimeout(550);
      }
      if (name === "footer-usage") {
        await page.locator(".footMeters.context").hover();
        await page.waitForTimeout(300);
      } else if (name === "quota-tooltip") {
        await page.locator(".usageMeter").hover();
        await checkBars(".usagePop:popover-open");
        assert.equal(await page.locator(".usageMeter").innerText(), "");
        assert.ok(await page.locator(".railRings g").evaluateAll((rings) => rings.length > 0 && rings.every((g) => {
          const fill = document.querySelector('.usagePop .quotaBar[data-provider="' + g.dataset.provider + '"] > i');
          return fill && getComputedStyle(g.lastElementChild).stroke === getComputedStyle(fill).backgroundColor;
        })));
        await page.waitForTimeout(500);
      } else {
        await page.mouse.move(0, 0);
      }
      if (name.startsWith("overview")) await checkBars(".overview");
      if (name === "usage") await checkBars(".limitCard");
      console.log("  ready", theme, Date.now() - t0);
      await page.screenshot({
        path: join(evidence, "shots", name + "-" + theme + ".png"),
      });
    }
  };
  const shootMenu = async (card, scene) => {
    console.log("MENU", scene, Date.now() - t0);
    const trigger = card.getByRole("button", { name: /^File actions for / }).first();
    const menu = page.getByRole("menu", { name: /^File actions for / });
    for (const theme of ["light", "dark"]) {
      await setTheme(theme);
      // A right-click can scroll a partly visible card even when its trigger is visible.
      // Let that scroll finish first, since scrolling outside a menu dismisses it.
      const target = theme === "light" ? trigger : card;
      await target.scrollIntoViewIfNeeded();
      await steady(() => target.boundingBox());
      await target.click({ button: theme === "light" ? "left" : "right" });
      await menu.waitFor();
      const header = menu.locator(".menu-h");
      await header.filter({ hasText: "Checking file…" }).waitFor({ state: "hidden" });
      assert.ok(await menu.isVisible(), `${scene} (${theme}): menu closed before the file check finished`);
      const status = await header.allTextContents();
      if (scene === "missing-file-menu") {
        assert.deepEqual(status, ["File not found"]);
        assert.equal(await menu.locator("button:enabled").count(), 0);
      } else {
        // The forecast, notes and library cards here are published documents.
        assert.deepEqual(status, ["Saved copy"], `${scene} (${theme}): ${status.join(", ")}`);
        await menu.getByRole("menuitem", { name: "Copy file", disabled: false }).waitFor();
        if (scene === "open-with-menu") {
          await menu.getByRole("menuitem", { name: "Open With" }).click();
          const apps = page.getByRole("menu", { name: "Open With", exact: true });
          await apps.getByRole("menuitem", { name: "Choose another app" }).waitFor();
          assert.ok(await apps.getByRole("menuitem").count() > 2);
          if (!process.argv[2]) assert.deepEqual(await apps.getByRole("menuitem").allTextContents(), [
            "Grid (/Applications/Grid.app)", "Grid (/Applications/Tools/Grid.app)", "Text Editor", "Choose another app", "Back",
          ]);
        } else await menu.getByRole("menuitem", { name: "Quick Look" }).hover({ trial: true });
      }
      await page.screenshot({ path: join(evidence, "shots", scene + "-" + theme + ".png") });
      await page.keyboard.press("Escape");
      await page.locator(".outputMenu").waitFor({ state: "detached" });
    }
  };
  await page.waitForSelector("textarea");
  const { providers } = await call("models");
  const claude = providers.find((p) => p.id === "claude");
  const model = claude.models[0].id;
  await call("project", { path: project, name: "Studio" });
  await call("account", { provider: "claude", label: "Studio", model });
  // The review and Pilot pickers exercise a second provider, which now requires a choice on this computer.
  await call("account", { provider: "codex", label: "Review", model: providers.find(p => p.id === "codex").models[0].id });
  await call("pilot", {
    draft: { name: "Pico", role: "Design engineer", agent: "claude", model },
  });
  await call("pilot", {
    draft: { name: "Ember", role: "Code review", agent: "claude", model },
  });
  await click("Refresh");
  // Pilots belong in Workspace. Threads must never show them or empty shelves.
  await page.locator(".setup").getByText("Studio").waitFor();
  assert.doesNotMatch(
    await page.locator(".sidebar").innerText(),
    /Pico|Ember|Pilots|Pinned|Active|Settled/,
  );
  assert.doesNotMatch(
    await page.locator(".usageMeter").innerText(),
    /[KMB]|tokens/,
  );
  // New Thread hides the Context meter until an active thread exists.
  assert.equal(await page.locator(".footMeters.context").count(), 0);
  assert.equal(
    await page.locator("textarea").getAttribute("placeholder"),
    "Describe a task or ask a question\u2026",
  );
  // Release keeps the exact width, including between the old presets. Reload reads it back.
  const edge = page.locator('[role=separator][aria-label="Sidebar width"]');
  const sideWidth = () => page.locator(".sidebar").evaluate((el) => Math.round(el.getBoundingClientRect().width));
  const dragEdge = async (by) => {
    const b = await edge.boundingBox();
    await page.mouse.move(b.x + b.width / 2, b.y + 240);
    await page.mouse.down();
    await page.mouse.move(b.x + b.width / 2 + by, b.y + 240, { steps: 8 });
    assert.equal(await sideWidth(), Math.round(b.x - 52 + by), "the edge follows the pointer 1:1 while dragged");
    await page.mouse.up();
    await page.waitForTimeout(700);
  };
  assert.equal(await sideWidth(), 304);
  for (const width of [264, 232, 382, 440, 310, 287]) {
    await dragEdge(width - await sideWidth());
    assert.equal(await sideWidth(), width);
    assert.equal(await page.evaluate(() => localStorage.getItem("sidebarWidth")), String(width));
  }
  await page.reload();
  await page.locator(".setup").getByText("Studio").waitFor();
  await edge.waitFor();
  assert.equal(await sideWidth(), 287, "the sidebar keeps its released width across reload");
  await click("Toggle sidebar");
  await page.locator('.edge[aria-valuenow="0"]').waitFor();
  await click("Toggle sidebar");
  await page.waitForTimeout(700);
  assert.equal(await sideWidth(), 287, "opening the folded sidebar restores its width");
  await dragEdge(17);
  assert.equal(await sideWidth(), 304);
  await snap("new");
  assert.equal(await page.locator(".model i").count(), 0);
  await click("Add");
  await btn("Mention a file");
  assert.match(await page.locator("textarea").inputValue(), /@$/);
  await page.locator(".suggest [role=group]").first().waitFor();
  await snap("mentions");
  // Theme switches move focus to the account trigger.
  await page.locator("textarea").press("Tab");
  assert.match(await page.locator("textarea").inputValue(), /@.+ /);
  await page.locator("textarea").fill("");
  // The picker opens on effort; the model's name opens the full list, and a pick there comes back to effort.
  await page.locator(".model").click();
  await page.locator(".pickModel").click();
  await click("Favorite model");
  await page.getByText("Favorites", { exact: true }).waitFor();
  await snap("models");
  await page.keyboard.press("Escape");
  await page.locator(".model").click();
  await page.locator(".effortTrack").waitFor();
  const effortGroup = page.getByRole("radiogroup", { name: "Effort" });
  const tiers = effortGroup.getByRole("radio");
  assert.deepEqual(
    await tiers.evaluateAll((radios) => radios.map((r) => r.getAttribute("aria-label"))),
    // Ultracode is a workflow toggle. Each stop must name the effort it sends.
    ["Low", "Medium", "High", "X-high", "Max"],
  );
  await tiers.last().click();
  assert.equal(await tiers.last().getAttribute("aria-checked"), "true");
  await page.keyboard.press("ArrowLeft");
  assert.equal(await effortGroup.locator(":focus").getAttribute("aria-label"), "X-high");
  assert.equal(await tiers.nth(3).getAttribute("aria-checked"), "true");
  assert.equal((await call("models")).defaults.default.effort, "xhigh");
  // The knob drags: from the first stop across to the last.
  const track = await page.locator(".effortTrack").boundingBox();
  await page.mouse.move(track.x + 17, track.y + track.height / 2);
  await page.mouse.down();
  await page.mouse.move(track.x + track.width - 6, track.y + track.height / 2, { steps: 6 });
  await page.mouse.up();
  await page.waitForFunction(async () => (await window.nova.call("models")).defaults.default.effort === "max");
  await tiers.nth(1).click();
  // A substantial slider: a 26 to 28px pill track under a round 32 to 34px knob that overhangs it above and below,
  // resting on the checked stop. A pressed knob swells a little, so it is measured once it has settled.
  await page.waitForFunction(() => !document.querySelector(".effortTrack[data-drag]") &&
    !document.querySelector(".effortTrack .knob").getAnimations().length);
  const [knob, rail, dot] = [
    await page.locator(".effortTrack .knob").boundingBox(),
    await page.locator(".effortTrack").boundingBox(),
    await tiers.nth(1).boundingBox(),
  ];
  assert.ok(rail.height >= 26 && rail.height <= 28, "track " + rail.height);
  assert.ok(knob.height >= 32 && knob.height <= 34 && knob.width === knob.height, "knob " + knob.width + "x" + knob.height);
  assert.ok(knob.y < rail.y && knob.y + knob.height > rail.y + rail.height, "the knob overhangs both edges");
  assert.ok(Math.abs(knob.x + knob.width / 2 - (dot.x + dot.width / 2)) <= 1, "the knob rests on its stop");
  // The permission mode is a glyph beside effort's bolt in the picker, never on the chat box.
  const trigger = page.locator(".picker .pickHead .pickLead .pickMode");
  const resting = await trigger.getAttribute("aria-label");
  assert.match(resting, /^Permissions: /);
  assert.equal(await page.locator(".composeBar [aria-label^=Permissions], .composeBar .modePick").count(), 0);
  await snap("picker");
  // Speeds come from the CLI: until its models are refreshed the picker offers none. After Settings, Providers,
  // Refresh models, the model's CLI advertises fast mode, so Speed lists Default (its own) and Fast under the slider;
  // a pick is kept for that model on this computer, and Default takes it back.
  assert.equal(await page.getByRole("radiogroup", { name: "Speed" }).count(), 0, "no speeds before discovery");
  await page.keyboard.press("Escape");
  await page.locator(".picker").waitFor({ state: "detached" });
  await click("Settings");
  await page.locator(".sheet nav").getByRole("button", { name: "Providers", exact: true }).click();
  await page.getByRole("button", { name: "Refresh models" }).click();
  await page.getByText(/models from \d+ CLIs?/).waitFor();
  await click("Close settings");
  await page.locator(".model").click();
  await page.locator(".effortTrack").waitFor();
  const speedGroup = page.getByRole("radiogroup", { name: "Speed" });
  const speeds = speedGroup.getByRole("radio");
  assert.deepEqual(
    await speeds.evaluateAll((radios) => radios.map((r) => r.querySelector(".truncate").textContent)),
    ["Default", "Fast"],
  );
  assert.equal(await speeds.first().getAttribute("aria-checked"), "true");
  const pick = (await call("models")).defaults.default;
  await speeds.last().click();
  await page.waitForFunction(
    async (key) => (await window.nova.call("models")).defaults.speeds?.[key] === "fast",
    pick.provider + "/" + pick.model,
  );
  await page.locator('.speedSlots [aria-checked="true"]', { hasText: "Fast" }).waitFor();
  await snap("picker-speed");
  if (!(await page.locator(".picker").isVisible())) await page.locator(".model").click();
  await speeds.first().click();
  await page.waitForFunction(
    async (key) => !(await window.nova.call("models")).defaults.speeds?.[key],
    pick.provider + "/" + pick.model,
  );
  await page.keyboard.press("Escape");
  await page.locator(".picker").waitFor({ state: "detached" });
  // The grain, the app's one material (theme.css "The grain"), on a plate of made-up readings over the main column:
  // the mark at 0, Bayer order to half, closing to solid at 1, both pitches, a running and a finished meter, two strips.
  await page.evaluate(() => {
    const plate = document.body.appendChild(document.createElement("div"));
    plate.id = "grainPlate";
    plate.style.cssText = "position:fixed;top:72px;left:400px;z-index:90;display:grid;gap:18px;padding:20px;" +
      "background:var(--bg);color:var(--t3);font-size:var(--f12);pointer-events:none";
    const row = () => {
      const r = plate.appendChild(document.createElement("div"));
      r.style.cssText = "display:flex;gap:16px;align-items:end";
      return r;
    };
    const item = (parent, label, build) => {
      const figure = parent.appendChild(document.createElement("figure"));
      figure.style.cssText = "margin:0;display:grid;gap:6px";
      build(figure);
      figure.appendChild(document.createElement("figcaption")).textContent = label;
    };
    const grain = (parent, style, flag) => {
      const g = parent.appendChild(document.createElement("span"));
      g.className = "grain";
      g.style.cssText = "display:block;" + style;
      if (flag) g.setAttribute("data-" + flag, "");
    };
    const pct = (amount) => Math.round(amount * 100) + "%";
    const fields = row();
    for (const amount of [0, 0.25, 0.5, 0.75, 0.9, 1])
      item(fields, pct(amount), (f) => grain(f, "width:96px;height:96px;--amount:" + amount));
    const display = row();
    for (const amount of [0, 0.25, 0.6])
      item(display, pct(amount) + " at 6 px", (f) => grain(f, "width:96px;height:96px;--pitch:6;--amount:" + amount));
    item(display, "Running at 3 px", (f) => grain(f, "width:96px;height:96px;--pitch:3;--amount:0.8", "running"));
    const meters = row();
    for (const [label, width, flag] of [["Uploading 55%", "132px", "running"], ["Pushed, done", "240px", "done"]])
      item(meters, label, (f) => {
        const track = f.appendChild(document.createElement("span"));
        track.style.cssText =
          "position:relative;display:block;width:240px;height:8px;border-radius:2px;background:var(--s3);overflow:hidden";
        grain(track, "position:absolute;inset:0 auto 0 0;border-radius:inherit;--pitch:3;--amount:0.8;width:" + width, flag);
      });
    for (const amount of [0, 0.3])
      item(meters, "Strip at " + pct(amount), (f) => grain(f, "width:64px;height:12px;--amount:" + amount, "running"));
  });
  // Only running work ripples; done closes into solid and holds still.
  const rippling = () => page.evaluate(() => [...document.querySelectorAll("#grainPlate .grain")].map((g) =>
    g.getAnimations().some((a) => a.animationName === "ripple" && a.playState === "running")));
  const activeGrain = await rippling();
  assert.deepEqual(activeGrain, [false, false, false, false, false, false, false, false, false, true, true, false, true, true]);
  await page.waitForFunction(() => getComputedStyle(document.querySelector("#grainPlate .grain[data-done]"), "::before").opacity === "1");
  await snap("grain");
  // Reduced motion holds a still frame: no grain moves.
  await page.emulateMedia({ reducedMotion: "reduce" });
  assert.ok((await rippling()).every((on) => !on), "reduced motion stops the ripple");
  await page.emulateMedia({ reducedMotion: "no-preference" });
  assert.deepEqual(await rippling(), activeGrain, "the running ripples resume");
  await page.evaluate(() => document.getElementById("grainPlate").remove());
  // Shift+Tab in the chat box opens the picker on the provider's own modes, one slot each; there it steps.
  await page.locator("textarea").press("Shift+Tab");
  const modes = page.getByRole("radiogroup", { name: "Permissions" }).getByRole("radio");
  await modes.first().waitFor();
  assert.ok(await page.locator(".picker .modeSlots").isVisible());
  assert.equal(await page.locator(".picker .effortTrack").count(), 0, "the modes take the slider's place");
  assert.deepEqual(
    await modes.evaluateAll((r) => r.map((m) => m.querySelector(".itemText span").textContent)),
    ["Ask", "Accept edits", "Plan", "Auto", "Bypass"],
  );
  const was = await modes.evaluateAll((r) => r.findIndex((m) => m.getAttribute("aria-checked") === "true"));
  assert.equal(await page.evaluate(() => document.activeElement?.getAttribute("aria-checked")), "true");
  await page.keyboard.press("Shift+Tab");
  await page.waitForFunction((at) =>
    [...document.querySelectorAll(".modeSlots [role=radio]")].findIndex((m) => m.getAttribute("aria-checked") === "true") !== at, was);
  assert.notEqual(await trigger.getAttribute("aria-label"), resting);
  // The pick is kept for Claude in the engine's settings and this window's, so a new thread on Claude starts there.
  const kept = (await call("settings")).modes?.claude;
  assert.ok(kept, "the mode is kept for the provider");
  assert.equal(JSON.parse(await page.evaluate(() => localStorage.getItem("appearance"))).modes.claude, kept);
  await snap("permissions");
  // Put the resting mode back for the sends below: a pick folds the modes away and hands focus to the glyph.
  await modes.nth(was).click();
  await page.locator(".modeSlots").waitFor({ state: "detached" });
  await page.locator(".picker .effortTrack").waitFor();
  assert.equal(await trigger.getAttribute("aria-label"), resting);
  assert.equal(await page.evaluate(() => document.activeElement?.classList.contains("pickMode")), true);
  await page.keyboard.press("Escape");
  await page.locator(".picker").waitFor({ state: "detached" });
  await page
    .locator("textarea")
    .fill(
      "Update page titles to include the workspace name and add an empty state test.",
    );
  if (process.env.NOVA_FRAME_PROBE) {
    await page.evaluate(() => {
      window.probe = [];
      const frame = (t) => {
        window.probe.push(t);
        window.frame = requestAnimationFrame(frame);
      };
      window.frame = requestAnimationFrame(frame);
    });
  }
  await click("Send");
  await page.waitForFunction(
    () => document.querySelectorAll("article li").length >= 2,
  );
  await page.locator(".streaming").waitFor();
  writeFileSync(edits, ""); // Follow-ups must leave the files alone.
  await page.screenshot({ path: join(evidence, "shots", "live.png") });
  // The shimmer sweeps: its one band runs.
  assert.equal(await page.locator(".working .shimmer").evaluate((el) =>
    el.getAnimations().filter((a) => a.playState === "running").length), 1);
  // Every loader in view moves, however many show one: no cap on rows.
  const loaders = await page.evaluate(() =>
    [...document.querySelectorAll(".spin:not(.rest)")].filter((s) => s.offsetWidth).map((s) =>
      s.getAnimations({ subtree: true }).some((a) => a.playState === "running")));
  assert.ok(loaders.length > 0 && loaders.every(Boolean), "every visible loader runs: " + loaders);
  const selectionDuringStream = await page.evaluate(async () => {
    if (document.querySelectorAll("article").length !== 1)
      throw Error("Duplicate live reply");
    const article = document.querySelector("article");
    const range = document.createRange();
    range.setStartBefore(article.querySelector("p"));
    // Select through the beginning of an in-progress list, leaving the tail free to grow.
    range.setEnd(article.querySelector("li").firstChild, 4);
    const selection = window.getSelection();
    selection.removeAllRanges();
    selection.addRange(range);
    const start = selection.toString(),
      length = article.innerText.length;
    const limit = performance.now() + 2000;
    while (article.innerText.length === length && performance.now() < limit)
      await new Promise((resolve) => requestAnimationFrame(resolve));
    const end = selection.toString();
    selection.removeAllRanges();
    return { start, end, grew: article.innerText.length > length };
  });
  assert.equal(
    await page.locator("article strong").first().innerText(),
    "page titles",
  );
  assert.match(selectionDuringStream.start, /Updated page titles[\s\S]+Kept/);
  assert.equal(selectionDuringStream.end, selectionDuringStream.start);
  assert.ok(selectionDuringStream.grew);
  await click("Refresh");
  // The turn above made this an active thread, so its Context meter shows (only New Thread hides it).
  await page.locator(".footMeters.context").waitFor();
  await btn("Review");
  if (process.env.NOVA_FRAME_PROBE) {
    const times = await page.evaluate(() => {
      cancelAnimationFrame(window.frame);
      return window.probe;
    });
    assert.ok(times.length > 2);
    const ms = times.at(-1) - times[0];
    const gaps = times
      .slice(1)
      .map((v, i) => v - times[i])
      .sort((a, b) => a - b);
    console.log(
      "Visible coding turn",
      JSON.stringify({
        frames: times.length,
        ms,
        fps: Math.round((1000 * gaps.length) / ms),
        p95Ms: gaps[Math.floor(gaps.length * 0.95)],
      }),
    );
  }
  await page.locator(".cm-editor").first().waitFor();
  await page.getByTitle("Copy code").waitFor();
  assert.doesNotMatch(
    await page.locator(".transcript").innerText(),
    /"delta":/,
  );
  await page.locator(".working").waitFor({ state: "detached" });
  assert.equal(await page.locator(".streaming, .shimmer").count(), 0);
  const row = page.locator(".threadLink").first();
  assert.equal(await row.evaluate((el) => el.offsetHeight), 80);
  // The open thread never says Done: a turn that ends while it is open is already seen. (Done is a check in a ring,
  // on a thread that finished while another was open; checked below.)
  assert.equal(await page.locator(".threadRow[data-current=true] .Done").count(), 0);
  assert.equal(await page.getByTitle("Review these changes before you merge").count(), 0);
  await snap("coding");
  // Settle slides the row out and says so in one quiet line in place of the thread's title in the top bar, the update
  // sheet's glass, covering no control and nothing in the sidebar; Undo puts it back. The person clicked: the window is theirs, whatever the
  // desktop's focus is while this runs (in-app notices wait for a window in front).
  await page.evaluate(() => (Document.prototype.hasFocus = () => true));
  for (const theme of ["light", "dark"]) {
    await setTheme(theme);
    const mine = page.locator(".threadRow[data-current=true]");
    await mine.hover();
    await mine.getByTitle("Settle", { exact: true }).click();
    const toast = page.locator(".toast").filter({ hasText: "Settled" });
    await toast.waitFor();
    // A pointer on it holds it.
    await toast.hover();
    // The Settled shelf starts shut, so the row leaves the list.
    await mine.waitFor({ state: "detached" });
    const look = await toast.evaluate((el) => {
      const probe = document.body.appendChild(document.createElement("i"));
      probe.style.background = "color-mix(in srgb, var(--pop) 52%, transparent)";
      const glass = getComputedStyle(probe).backgroundColor;
      probe.remove();
      const card = getComputedStyle(el);
      const title = el.querySelector(".toastTitle");
      const box = el.getBoundingClientRect();
      const slotEl = el.closest(".noticeSlot");
      const bar = el.closest("header")?.getBoundingClientRect();
      const slot = slotEl?.getBoundingClientRect();
      const reachable = [...document.querySelectorAll("main > header button, .sidebar > .line button")].filter((b) => !el.contains(b))
        .every((b) => {
          const r = b.getBoundingClientRect();
          return b.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2));
        });
      const clear = (sel) => [...document.querySelectorAll(sel)].every((n) => {
        const r = n.getBoundingClientRect();
        return r.right <= box.left || r.left >= box.right || r.bottom <= box.top || r.top >= box.bottom;
      });
      return {
        glass: card.backgroundColor === glass && card.backdropFilter.includes("blur(40px)"),
        line: !!title && getComputedStyle(title).whiteSpace === "nowrap" && box.height <= 30,
        // Undo is the plain line: no glyph of its kind (its action wears the undo shape only as a glyph).
        icon: [...el.querySelectorAll(".toastIcon")].some((n) => getComputedStyle(n).display !== "none"),
        // The close button is the kit's ghost action: no fill at rest, in either theme.
        close: getComputedStyle(el.querySelector(".toastClose")).backgroundColor,
        // In the title's box, where the title starts, level with the bar's middle; the title's text alone hidden.
        bar: !!bar && !!slot && box.left >= slot.left && box.right <= slot.right && box.top >= bar.top && box.bottom <= bar.bottom
          && Math.abs(box.left - slot.left) <= 1
          && Math.abs(box.top + box.height / 2 - (bar.top + bar.height / 2)) <= 1
          && getComputedStyle(slotEl.querySelector(":scope > b")).visibility === "hidden",
        clear: clear(".transcript") && clear(".composer") && clear(".sidebar") && reachable,
        count: document.querySelectorAll("[data-sonner-toast]").length,
      };
    });
    assert.ok(look.glass, "the notice wears the update sheet's glass");
    assert.ok(look.line, "it is one line");
    assert.ok(!look.icon, "Undo is the plain line: no glyph");
    assert.equal(look.close, "rgba(0, 0, 0, 0)", "its close button has no fill at rest in " + theme);
    assert.ok(look.bar, "it stands in for the thread's title in the top bar");
    assert.ok(look.clear, "it covers no control, nothing in the sidebar, the transcript nor the composer");
    assert.equal(look.count, 1, "one notice at a time");
    assert.ok(await toast.getByRole("button", { name: "Dismiss", exact: true }).isVisible(), "it has a close button");
    await page.waitForTimeout(450);
    await page.screenshot({ path: join(evidence, "shots", "toast-" + theme + ".png") });
    await toast.getByRole("button", { name: "Undo", exact: true }).click();
    await mine.waitFor();
    await toast.waitFor({ state: "detached" });

    const header = page.locator("main > header");
    const settle = header.getByRole("button", { name: "Settle thread", exact: true });
    const glyph = (button) => button.locator("svg path").getAttribute("d");
    const check = await glyph(mine.getByTitle("Settle", { exact: true }));
    assert.notEqual(check, await glyph(mine.getByTitle("Archive", { exact: true })));
    assert.equal(await glyph(settle), check, "Settle uses the sidebar checkmark");
    await settle.click();
    await mine.waitFor({ state: "detached" });
    assert.equal(await glyph(header.getByRole("button", { name: "Unsettle thread", exact: true })), check);
    await toast.getByRole("button", { name: "Undo", exact: true }).click();
    await mine.waitFor();
    await settle.waitFor();
  }
  // A click pins the card. Open Usage is a choice inside it.
  await snap("quota-tooltip");
  const session = page.locator(".usagePop .um").filter({ hasText: "Session" }).first();
  assert.match(await session.locator(".um-f .fig").getAttribute("aria-label"), /^\d+(\.\d+)?% left$/);
  await page.locator(".usageMeter").click();
  await page.mouse.move(700, 400);
  await page.waitForTimeout(450);
  assert.ok(await page.locator(".usagePop").isVisible(), "a click pins the usage card");
  await page.locator(".usagePop .usageWho").first().click();
  assert.ok(await page.locator(".usagePop").isVisible(), "inspecting a plan keeps the card pinned");
  assert.equal(await page.locator("textarea").getAttribute("placeholder"), "Send a follow-up\u2026");
  await page.locator(".usageMeter").click();
  await page.mouse.move(700, 400);
  await page.locator(".usagePop").waitFor({ state: "detached" });
  const meter = page.locator(".usageMeter");
  await page.keyboard.press("Tab");
  await page.keyboard.press("Shift+Tab");
  await page.locator(".usagePop:popover-open").waitFor();
  await page.keyboard.press("Escape");
  await page.locator(".usagePop").waitFor({ state: "detached" });
  await meter.click();
  await page.locator("textarea").click();
  await page.locator(".usagePop").waitFor({ state: "detached" });
  // A project's mark opens a picker of ten tones and sixteen marks, kept for next time.
  await page.locator(".threadRow .markPick").first().click();
  const markMenu = page.locator(".markMenu");
  assert.equal(await markMenu.getByRole("radiogroup", { name: "Tone" }).getByRole("radio").count(), 10);
  assert.equal(await markMenu.getByRole("radiogroup", { name: "Pattern" }).getByRole("radio").count(), 16);
  await markMenu.getByRole("radio", { name: "Azure", exact: true }).click();
  await markMenu.getByRole("radio", { name: "cube", exact: true }).click();
  assert.deepEqual(
    await page.evaluate(() => Object.values(JSON.parse(localStorage.getItem("projectMarks")))[0]),
    { tone: "--mark-azure", pattern: "cube" },
  );
  // Marks are thin vector strokes, never a grid of pixel blocks, and each tone is a real ink in this theme.
  await page.locator(".threadRow .markPick .projectMark[data-kind=cube] path.face").waitFor();
  assert.equal(await page.locator(".projectMark rect").count(), 0);
  const inks = await markMenu.locator("[aria-label=Tone] i").evaluateAll((swatches) =>
    swatches.map((i) => getComputedStyle(i).backgroundColor));
  assert.equal(new Set(inks).size, 10, "ten distinct tones: " + inks.join(" "));
  await page.waitForTimeout(300);
  await page.screenshot({ path: join(evidence, "shots", "marks.png") });
  await page.keyboard.press("Escape");
  // A project status message can follow the streamed answer. Select the answer itself.
  const selected = await page
    .locator("article", { hasText: "Kept the section name first for quick scanning." })
    .evaluate((article) => {
      const range = document.createRange();
      range.setStartBefore(article.querySelector("p"));
      range.setEndAfter(article.querySelector("li"));
      const selection = window.getSelection();
      selection.removeAllRanges();
      selection.addRange(range);
      return selection.toString();
    });
  assert.match(selected, /Updated page titles[\s\S]+Kept the section/);
  const preview = (spec) =>
    page.evaluate((preview) => window.nova.preview(preview), spec);
  const rect = { x: 20, y: 50, width: 300, height: 250 };
  await assert.rejects(
    preview({ url: "file:///untrusted", rect }),
    /Only HTTP/,
  );
  await preview({ html: "<h1>Preview</h1>", rect });
  const cdp = await app.newBrowserCDPSession();
  const { targetInfos } = await cdp.send("Target.getTargets");
  const previewInfo = targetInfos.find((t) =>
    t.url.startsWith("data:text/html"),
  );
  const main = targetInfos.find((t) => t.url.startsWith("file:"));
  assert.ok(previewInfo && main);
  assert.notEqual(previewInfo.browserContextId, main.browserContextId);
  // A sandboxed WebContentsView has its own browser context outside Playwright's pages.
  const { sessionId } = await cdp.send("Target.attachToTarget", {
    targetId: previewInfo.targetId,
    flatten: false,
  });
  const answer = new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(Error("No preview DOM")), 5000);
    cdp.on("Target.receivedMessageFromTarget", (event) => {
      if (event.sessionId !== sessionId) return;
      const msg = JSON.parse(event.message);
      if (msg.id === 1) {
        clearTimeout(timer);
        resolve(msg.result.result.value);
      }
    });
  });
  // product-copy: begin
  const expression =
    "new Promise(resolve=>{const read=()=>resolve([document.body.innerText,typeof window.nova,typeof window.require,typeof window.process]);if(document.readyState==='complete') read();else window.addEventListener('load',read,{once:true})})";
  // product-copy: end
  await cdp.send("Target.sendMessageToTarget", {
    sessionId,
    message: JSON.stringify({
      id: 1,
      method: "Runtime.evaluate",
      params: { expression, awaitPromise: true, returnByValue: true },
    }),
  });
  assert.deepEqual(await answer, [
    "Preview",
    "undefined",
    "undefined",
    "undefined",
  ]);
  await cdp.send("Target.detachFromTarget", { sessionId });
  await cdp.detach();
  await preview(null);
  // Pages shown one after another share one session, wiped between them: a session per page was never freed.
  const before = memory(child.pid).types.browser;
  for (let n = 0; n < 40; n++) await preview({ html: "<p>" + n + "</p>", rect });
  await preview(null);
  const growth = memory(child.pid).types.browser - before;
  assert.ok(growth < 12, "40 previews kept " + growth.toFixed(1) + " MB");
  const layout = async (name) => {
    await page.getByRole("combobox", { name: "Diff layout" }).click();
    await page.getByRole("option", { name, exact: true }).click();
  };
  await layout("Split");
  await page.locator(".cm-mergeView").first().waitFor();
  await layout("Unified");
  assert.equal(await page.locator(".changeIndex button").count(), 2);
  // A localhost link in a reply opens beside the chat in the Browser tab, next to the tab already open.
  const address = (url) =>
    page.waitForFunction((url) => document.querySelector("[aria-label=Address]")?.value === url, url);
  await page.locator("article a", { hasText: "http://localhost:4321" }).click();
  await page.getByRole("tab", { name: /Browser/ }).waitFor();
  // The tab mounts before the Browser effect writes its initial address.
  await address("http://localhost:4321");
  assert.equal(await page.getByLabel("Address").inputValue(), "http://localhost:4321");
  assert.equal(await page.getByRole("tab").count(), 2);
  await page.getByLabel("Address").fill("127.0.0.1:5173/docs");
  await page.getByLabel("Address").press("Enter");
  await address("http://127.0.0.1:5173/docs");
  await click("Back");
  await address("http://localhost:4321");
  await snap("browser");
  await verifyTeach({ app, page, project, home: env.HOME, snap });
  // + opens another tool as a tab.
  await click("Open a tool");
  await page.locator(".toolMenu").getByRole("button", { name: "Traces" }).click();
  await page.locator(".telemetry").waitFor();
  await snap("traces");
  await click("Open a tool");
  await page.locator(".toolMenu").getByRole("button", { name: "Files" }).click();
  await page.locator(".benchPane[data-tool=Files]").getByTitle("navigation.ts", { exact: true }).click();
  const source = page.locator(".benchPane[data-tool=Files] .cm-content");
  await source.click();
  await page.keyboard.type("// note\n");
  assert.equal(await page.locator(".saveState").innerText(), "Edited");
  // CodeMirror's Mod-s is Command+S on macOS and Ctrl+S elsewhere.
  await page.keyboard.press("ControlOrMeta+s");
  await page.locator(".saveState[data-state=failed], .saveState[data-state=saved]").waitFor();
  await snap("files");
  assert.equal(await page.getByRole("tab").count(), 4);
  await click("Close tools");
  await btn("Tools");
  await btn("Terminal");
  await page.waitForFunction(() =>
    document.activeElement?.classList.contains("xterm-helper-textarea"),
  );
  await page.keyboard.type("echo terminal-ready-check");
  await page.keyboard.press("Enter");
  await page.waitForFunction(
    () =>
      document
        .querySelector(".xterm-rows")
        ?.textContent.split("terminal-ready-check").length >= 3,
  );
  await page.keyboard.press("ControlOrMeta+f");
  const terminalFind = page.getByRole("textbox", { name: "Find in terminal" });
  await terminalFind.fill("terminal-ready-check");
  await page.locator(".terminalFind [role=status]").filter({ hasText: /\d+ \/ \d+/ }).waitFor();
  await snap("terminal-find-pty");
  await terminalFind.press("Escape");
  assert.equal(await terminalFind.count(), 0);
  await page.waitForFunction(() =>
    document.activeElement?.classList.contains("xterm-helper-textarea"),
  );
  await click("Close tools");
  // Code review: the reviewer the person picks reads the thread's changes and lists findings, P1 first; Fix selected
  // sends the chosen ones to the thread's own agent as one message.
  await btn("Tools");
  await btn("Changes");
  await click("Review these changes before you merge");
  const review = page.locator(".benchPane[data-tool=Review] .review");
  // Changed expectation: the tool opens on its brief, whose one solid action is Start review (was Review changes).
  await review.getByRole("button", { name: "Start review" }).waitFor();
  // The suggested reviewer is another agent than the writer's (Claude here); this review picks Claude's own model.
  assert.notEqual(await review.locator(".model").innerText(), "No reviewer");
  await snap("review-idle");
  // With no available reviewer the panel cannot send a request, even with a saved suggestion.
  const toggleReviewers = async () => {
    await click("Settings");
    await page.locator(".sheet nav").getByRole("button", { name: "Providers", exact: true }).click();
    for (const id of ["claude", "codex"]) {
      await page.locator(`.sheet .providerCard[data-provider="${id}"]`).click();
      await page.locator(`.sheet .providerPanel[data-provider="${id}"]`).getByLabel(/ in the model picker$/).first().click();
    }
    await click("Close settings");
  };
  await toggleReviewers();
  await review.getByText("No reviewer", { exact: true }).waitFor();
  assert.ok(await review.getByRole("button", { name: "Start review" }).isDisabled());
  await snap("review-offline");
  await toggleReviewers();
  await review.locator(".model").click();
  if (await page.locator(".picker .pickModel").count()) await page.locator(".picker .pickModel").click();
  await page.locator(".picker .pickProvider").filter({ has: page.locator("h4", { hasText: "Claude" }) })
    .locator(".modelRow button.grow").first().click();
  // The picker stays open for the effort; its trigger closes it.
  await review.locator(".model").click();
  await page.locator(".picker").waitFor({ state: "detached" });
  const findingsReply = readFileSync(reviewReply, "utf8");
  const again = review.getByRole("button", { name: "Review again" });
  writeFileSync(reviewReply, "I could not finish the review.");
  writeFileSync(reviewReply + ".hold", "");
  await review.getByRole("button", { name: "Start review" }).click();
  await review.locator(".reviewState").waitFor();
  // While it reads, nothing can start another review: the Cancel on the live line is its one action.
  assert.equal(await review.locator(".reviewBar").count(), 0);
  await snap("review-running");
  rmSync(reviewReply + ".hold");
  await review.locator(".reviewError").waitFor();
  await snap("review-failed");
  writeFileSync(reviewReply, JSON.stringify({ findings: [] }));
  // Changed expectation: a stop offers Retry (was Review again), as the approved design asks.
  await review.getByRole("button", { name: "Retry" }).click();
  await review.locator(".reviewClean").waitFor();
  await snap("review-nothing-left");
  writeFileSync(reviewReply, findingsReply);
  await again.click();
  await review.locator(".finding").nth(2).waitFor();
  // Changed expectation: severity reads as its word in its colour, never a P1 to P3 chip.
  assert.deepEqual(await review.locator(".finding > .sev").allInnerTexts(), ["Must fix", "Worth a look", "Note"]);
  // The scope is the folder's uncommitted change against HEAD, the files the earlier steps left included.
  assert.match(await review.locator(".reviewScope").innerText(), /^\d+ files changed, \+\d+ -\d+, \d+ uncommitted on \S+$/);
  await review.getByRole("checkbox", { name: "Choose A missing section throws before it is checked" }).check();
  await review.getByRole("checkbox", { name: "Choose The workspace name is fixed to Studio" }).check();
  await review.getByRole("button", { name: "Fix selected (2)" }).waitFor();
  await snap("review");
  // The map is the change: pressing a file's tile shows only that file's findings, pressing it again all of them.
  const tile = review.locator('.mapTile[aria-label^="navigation.ts  "]');
  await tile.click();
  assert.equal(await review.locator(".finding").count(), 2);
  await snap("review-file");
  await tile.click();
  assert.equal(await review.locator(".finding").count(), 3);
  const answered = await page.locator(".transcript article").count();
  await review.getByRole("button", { name: "Fix selected (2)" }).click();
  await review.locator(".finding[data-status=fixing]").nth(1).waitFor();
  assert.equal(await review.locator(".finding[data-status=open]").count(), 1);
  await page.locator(".transcript").getByText("Fix these findings", { exact: false }).first().waitFor();
  // The thread's agent answers the fix message, then settles.
  await page.locator(".transcript article").nth(answered).waitFor();
  await page.locator(".working").waitFor({ state: "detached" });
  await snap("review-fixing");
  const longPath = "src/navigation/" + "workspace-navigation-section-with-an-optional-title-".repeat(3) + "fallback.ts";
  writeFileSync(reviewReply, JSON.stringify({
    findings: [{
      severity: "P2", title: "A section with no title drops the workspace name from the navigation bar after a refresh",
      why: "The fallback runs when the section is empty, but a section made of spaces reaches the title formatter first. The next refresh then replaces the workspace name with a blank label.",
      file: longPath, start: 108, end: 114, fix: "Trim the section before choosing the fallback and cover a title made of spaces in the navigation test.",
    }],
    resolved: ["f1", "f2", "f3"],
  }));
  await again.click();
  const longPlace = review.getByRole("button", { name: longPath + ":108-114" });
  await longPlace.waitFor();
  assert.ok(await longPlace.evaluate(el => getComputedStyle(el).overflowWrap === "anywhere" && el.scrollWidth <= el.clientWidth));
  assert.ok(await review.evaluate(el => el.scrollWidth <= el.clientWidth));
  await snap("review-long-text");
  // A finding's place opens its file at that line in Files.
  await review.getByRole("button", { name: "navigation.test.ts:3" }).click();
  await page.locator(".benchPane[data-tool=Files] .cm-content").waitFor();
  await click("Close tools");
  // The footer line shows the branch, never the computer.
  const foot = page.locator(".composerArea footer");
  assert.match(await foot.locator(".branch").innerText(), /^[\w./-]+$/, "the footer leads with the branch");
  assert.doesNotMatch(await foot.innerText(), /This computer/, "and never the computer");
  assert.equal(await foot.locator(".meter, .quotaBar").count(), 0);
  const gauges = foot.locator(".footMeters");
  assert.equal(await gauges.count(), 2);
  assert.equal(await foot.locator(".usageRing").count(), 0);
  // Changed expectation: the strip reads at 12px, the size of every other quiet line, no longer 11px.
  assert.ok(await gauges.evaluateAll((buttons) => buttons.every((b) => {
    const fill = b.querySelector(".gaugeFill");
    const box = b.getBoundingClientRect();
    const composer = b.closest(".composerArea").querySelector(".composer").getBoundingClientRect();
    const reading = b.querySelector(".gaugeReading").getBoundingClientRect();
    const branch = b.closest("footer").querySelector(".branch .truncate");
    const style = getComputedStyle(branch);
    const label = getComputedStyle(b.querySelector(".gaugeReading"));
    if (label.fontSize !== "12px" || label.font !== style.font || label.color !== style.color ||
        Math.abs(reading.top - branch.getBoundingClientRect().top) > 1) return false;
    return box.left >= composer.left && box.right <= composer.right && box.width === buttons[0].offsetWidth &&
      Math.abs((reading.left + reading.right - box.left - box.right) / 2) < 1 &&
      b.offsetHeight === 22 && getComputedStyle(b).borderWidth === "0px" &&
      (fill ? fill.offsetHeight === 1 && fill.getBoundingClientRect().top >= reading.bottom &&
        Math.abs(fill.getBoundingClientRect().width - b.clientWidth * parseFloat(b.style.getPropertyValue("--fill")) / 100) < 1
        : b.innerText.includes("—"));
  })));
  await foot.evaluate((el) => { el.style.width = "280px"; });
  assert.ok(await foot.evaluate((el) => el.scrollWidth <= el.clientWidth), "narrow footer stays inside the chat");
  assert.ok(await foot.evaluate((el) => {
    const sample = el.cloneNode(true);
    const reading = sample.querySelector(".gaugeReading");
    // The plan shows what is left, "N% left". Context still has a label.
    if (!/^(\d+% left|—)$/.test(reading.textContent)) return false;
    reading.textContent = "100% left";
    const context = sample.querySelector(".context .gaugeReading");
    context.lastChild.textContent = "100%";
    el.after(sample);
    const fits = [reading, context, context.querySelector("span"), sample].every((node) => node.scrollWidth <= node.clientWidth) &&
      context.getBoundingClientRect().right <= sample.getBoundingClientRect().right;
    sample.remove();
    return fits;
  }), "the plan's percent left and labelled context reading fit even at 280px");
  await foot.evaluate((el) => el.style.removeProperty("width"));
  await snap("footer-usage");
  for (const gauge of await gauges.all()) {
    await gauge.focus();
    const alt = gauge.locator(".gaugeAlt");
    if (await alt.count()) await page.waitForFunction((el) => getComputedStyle(el).opacity === "1", await alt.elementHandle());
    await gauge.click();
    await checkBars(".usageMenu");
    assert.equal(await gauge.getAttribute("aria-expanded"), "true");
    await page.keyboard.press("Escape");
    await page.locator(".usageMenu").waitFor({ state: "detached" });
  }
  await page.mouse.move(0, 0);
  // Overview docks only where the column stays centred on the chat pane with Overview beside it (main.tsx
  // overviewFits); narrower, it is a drawer over the chat that moves nothing. At every width the transcript's column and
  // the composer share the pane's centre and width, and the transcript's scrollbar sits at the chat's outer edge (the
  // pane's, or Overview's when docked), outside the text.
  const wide = await page.context().newCDPSession(page);
  const height = await page.evaluate(() => innerHeight);
  const paneAt = async (pane) => {
    for (let i = 0; i < 4; i++) {
      const [inner, now] = await page.evaluate(() => [innerWidth, document.querySelector(".center").getBoundingClientRect().width]);
      if (Math.abs(now - pane) < 0.5) return;
      await wide.send("Emulation.setDeviceMetricsOverride", { width: Math.round(inner + pane - now), height, deviceScaleFactor: 0, mobile: false });
      await steady(() => page.evaluate(() => document.querySelector(".center").getBoundingClientRect().width));
    }
    assert.fail("the chat pane never reached " + pane + "px");
  };
  const geometry = () =>
    page.evaluate(() => {
      const p = document.querySelector(".center").getBoundingClientRect(),
        c = document.querySelector(".composer").getBoundingClientRect(),
        t = document.querySelector(".chat .transcript"),
        s = t.getBoundingClientRect(),
        m = t.querySelector(".measure").getBoundingClientRect(),
        o = document.querySelector(".center .overview:not([data-drawer])")?.getBoundingClientRect();
      return {
        pane: p.left + p.width / 2, composer: c.left + c.width / 2, column: m.left + m.width / 2,
        width: c.width, measure: m.width, text: m.right, composerRight: c.right,
        // Both gutters are reserved, so the right scrollbar is the right half of what clientWidth leaves out.
        bar: s.right - (t.offsetWidth - t.clientWidth) / 2, edge: s.right, room: o ? o.left : p.right, docked: !!o,
      };
    });
  const checkGeometry = (g, at) => {
    assert.ok(Math.abs(g.column - g.pane) <= 1, at + ": the transcript is centred on the pane: " + g.column + " " + g.pane);
    assert.ok(Math.abs(g.composer - g.pane) <= 1, at + ": the composer is centred on the pane: " + g.composer + " " + g.pane);
    assert.ok(Math.abs(g.width - g.measure) <= 1, at + ": the composer is the column's width: " + g.width + " " + g.measure);
    assert.ok(g.bar >= g.text, at + ": the scrollbar is outside the text: " + g.bar + " " + g.text);
    assert.ok(Math.abs(g.edge - g.room) <= 1, at + ": the scrollbar is at the chat's outer edge: " + g.edge + " " + g.room);
    assert.ok(g.room >= g.composerRight && g.room >= g.text, at + ": nothing is under Overview");
  };
  // The chat inset responds to window width. Pane-only tests can miss both breakpoints with the sidebar open.
  for (const width of [1151, 1150, 1001, 1000, 940]) {
    await wide.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 0, mobile: false });
    assert.equal(await page.evaluate(() => innerWidth), width);
    checkGeometry(await steady(geometry), width + "px window");
    if (width === 940) await snap("chat-narrow");
  }
  // Overview's Output: a dev server the thread keeps running, opened from its own project command, with its newest line.
  mkdirSync(join(project, own));
  writeFileSync(join(project, own, "actions.json"), JSON.stringify({ actions: [{ name: "Preview", command: "vite", kind: "dev" }] }));
  const server = await call("actions.run", { project, name: "Preview", approve: true, command: "vite" });
  assert.equal(server.state, "running");
  for (const pane of [1024, 1134, 1304, 1600]) {
    const docks = pane >= 1328;
    await paneAt(pane);
    if (docks) await page.locator(".overview").waitFor({ state: "detached" });
    else await page.locator('.overview[data-drawer="shut"]').waitFor({ state: "attached" });
    const before = await steady(geometry);
    checkGeometry(before, pane + "px");
    await btn("Overview");
    if (!docks) {
      await page.locator('.overview[data-drawer="open"]').waitFor();
      await page.waitForTimeout(550);
      const drawn = await page.evaluate(() => {
        const o = document.querySelector(".overview").getBoundingClientRect(),
          c = document.querySelector(".center").getBoundingClientRect();
        return { right: Math.round(c.right - o.right), top: Math.round(o.top - c.top), width: Math.round(o.width) };
      });
      assert.deepEqual(drawn, { right: 8, top: 8, width: 264 }, "the drawer rests 8px inside the chat's right edge");
      assert.deepEqual(await steady(geometry), before, pane + "px: the drawer moves nothing under it");
      assert.ok(await foot.isHidden(), "the open drawer replaces the footer");
      assert.equal(await foot.getAttribute("inert"), "", "the covered footer takes no focus");
      if (pane === 1024) await snap("overview-drawer");
      await page.keyboard.press("Escape");
      await page.locator('.overview[data-drawer="shut"]').waitFor({ state: "attached" });
      await foot.waitFor();
      if (pane === 1134) {
        await page.mouse.move(400, 500);
        await page.locator(".tb[data-overview]").hover();
        await page.locator('.overview[data-drawer="open"]').waitFor();
        await page.mouse.move(400, 500);
        await page.locator('.overview[data-drawer="shut"]').waitFor({ state: "attached" });
      }
      continue;
    }
    await page.locator(".center .overview:not([data-drawer])").waitFor();
    const docked = await steady(geometry);
    assert.ok(docked.docked, pane + "px: Overview docks");
    checkGeometry(docked, pane + "px docked");
    assert.ok(Math.abs(docked.width - before.width) <= 1, "the column keeps its full width beside Overview");
  }
  assert.equal(await foot.count(), 0);
  assert.doesNotMatch(await page.locator(".overview").innerText(), /Tools/);
  assert.match(await page.locator(".overview").innerText(), /Plan Usage/);
  // Lighter: the changed files sit under the branch in Environment, the one plan the thread draws on, what it keeps
  // running with its newest line, and a sentence on the thread above the cards where the panel is tall enough.
  const overviewCards = page.locator(".overview .ovSection h4 > span:first-child");
  assert.deepEqual(await overviewCards.allTextContents(), ["Environment", "Output", "Context", "Plan Usage"]);
  assert.equal(await page.locator(".overview .usageAccount").count(), 1, "one plan");
  await page.locator(".overview .ovLast", { hasText: "press h + enter to show help" }).waitFor();
  assert.match(await page.locator(".overview .ovSection").nth(1).innerText(), /^Output\s+1\s+vite\s+press h \+ enter to show help\s*$/);
  assert.match(await page.locator(".overview .ovSay").innerText(), /^\d+ files? changed on .+\.$/);
  // The pressed Overview button above names the panel, so its head repeats no title: only the control that shuts it.
  assert.equal((await page.locator(".overview .ovHead").innerText()).trim(), "", "no second Overview title");
  assert.equal(await page.locator(".overview").getAttribute("aria-label"), "Overview");
  // The context window is one solid bar, as the plans are, never a grid of cells.
  assert.equal(await page.locator(".overview .meter").count(), 0);
  assert.ok(await page.locator(".overview .usageRow .quotaBar").evaluateAll((bars) =>
    bars.length === 1 && bars.every((b) => b.offsetWidth >= 48 && b.offsetHeight > 0 && b.querySelector("i"))));
  await snap("overview");
  // Short of room, the sentence goes; the cards stay.
  await wide.send("Emulation.setDeviceMetricsOverride", { width: await page.evaluate(() => innerWidth), height: 640, deviceScaleFactor: 0, mobile: false });
  await page.locator(".overview .ovSay").waitFor({ state: "hidden" });
  // The runner's work area can clamp the initial window below its requested height.
  for (const height of [768, 940]) {
    await wide.send("Emulation.setDeviceMetricsOverride", { width: await page.evaluate(() => innerWidth), height, deviceScaleFactor: 0, mobile: false });
    await page.locator(".overview .ovSay").waitFor();
  }
  await call("actions.stop", { run: server.id });
  rmSync(join(project, own), { recursive: true });
  await btn("Overview");
  await foot.waitFor();
  await wide.send("Emulation.clearDeviceMetricsOverride");
  await wide.detach();
  // Looking Glass (Ctrl+K) is cmdk: letters in order find a file, and arrows move the lit row.
  for (const theme of ["light", "dark"]) {
    await setTheme(theme);
    await page.keyboard.press("Control+k");
    const glass = page.locator("[cmdk-root]");
    await glass.locator("[cmdk-input]").waitFor();
    await page.keyboard.type("navts");
    const lit = glass.locator("[cmdk-item][data-selected=true]");
    await lit.waitFor();
    const files = glass.locator("[cmdk-group]").filter({ has: page.locator("[cmdk-group-heading]", { hasText: "Files" }) });
    assert.match(await files.locator("[cmdk-item]").first().innerText(), /navigation/);
    const first = await lit.innerText();
    await page.keyboard.press("ArrowDown");
    assert.notEqual(await lit.innerText(), first, "the arrow moves the lit row");
    await page.mouse.move(0, 0);
    await page.waitForTimeout(400);
    await page.screenshot({ path: join(evidence, "shots", "search-" + theme + ".png") });
    await page.keyboard.press("Escape");
    await glass.waitFor({ state: "detached" });
  }
  await page.locator("textarea").fill("/");
  await page.locator(".suggest").waitFor();
  assert.ok(await page.locator(".suggest [role=group]").count() > 1);
  await snap("commands");
  await page.locator("textarea").press("ArrowUp");
  await page.locator(".suggest [aria-selected=true]").waitFor();
  assert.equal(await page.locator(".suggest [role=option]").last().getAttribute("aria-selected"), "true");
  await page.locator("textarea").fill("");
  for (const theme of ["light", "dark"]) {
    await setTheme(theme);
    await click("Account");
    await page.locator(".profileMenu").waitFor();
    assert.equal(await page.locator(".profileMenu [aria-label=Usage] small").count(), 0);
    await page.waitForTimeout(300);
    await page.screenshot({
      path: join(evidence, "shots", "profile-" + theme + ".png"),
    });
    await page.keyboard.press("Escape");
  }
  // A thread that finishes while another is open keeps its Done, a check in a ring, until it is opened; a picture
  // its run read shows under that step.
  const picture = join(project, "shot.png");
  writeFileSync(picture, png(48, 32));
  await call("send", {
    project, machine: "local", worktree: false, provider: "claude", model, effort: "medium",
    text: "Look at the screenshot\nTOOL Read " + JSON.stringify({ file_path: picture }),
  });
  await click("Refresh");
  const unseen = page.locator(".threadRow:not([data-current=true])", { has: page.locator(".status.Done") });
  await unseen.first().waitFor({ timeout: 20000 });
  assert.match(await unseen.first().locator(".status.Done path").getAttribute("d"), /M232,128A104/);
  const opened = await unseen.first().locator(".rowTitle").innerText();
  await unseen.first().locator(".threadLink").click();
  await page.locator(".threadRow[data-current=true] .rowTitle").getByText(opened, { exact: true }).waitFor();
  assert.equal(await page.locator(".threadRow[data-current=true] .Done").count(), 0);
  await page.locator(".steps .head").first().click();
  await page.locator(".stepPicture").waitFor();
  assert.equal(await page.locator(".stepPicture").evaluate((img) => img.complete && img.naturalWidth), 48);
  await snap("picture");
  await click("Workspace");
  await snap("activity");
  await page.locator(".sidebar").getByText("Pico", { exact: true }).waitFor();
  const pilotEditor = page.locator(".pilotSheet");
  const short = await page.context().newCDPSession(page);
  async function checkPilotFooter() {
    await short.send("Emulation.setDeviceMetricsOverride", { width: 940, height: 300, deviceScaleFactor: 0, mobile: false });
    const result = await pilotEditor.evaluate(sheet => {
      const body = sheet.querySelector(".sheetMain");
      const buttons = [...sheet.querySelectorAll(".dialogFoot button")];
      const visible = () => buttons.every(button => {
        const { x, y, width, height } = button.getBoundingClientRect();
        return y >= 0 && y + height <= innerHeight &&
          button.contains(document.elementFromPoint(x + width / 2, y + height / 2));
      });
      body.scrollTop = 0;
      const before = buttons.length === 2 && visible();
      body.scrollTop = body.scrollHeight;
      return { before, scrolled: body.scrollTop > 0, after: visible() };
    });
    assert.deepEqual(result, { before: true, scrolled: true, after: true }, "Both Pilot actions stay in view as the fields scroll");
    await short.send("Emulation.clearDeviceMetricsOverride");
  }
  await click("Add Pilot");
  await page.getByLabel("Pilot name").fill("Scout");
  await checkPilotFooter();
  await pilotEditor.getByRole("button", { name: "Cancel" }).click();
  // Deletion must work even for a Pilot that cannot open a DM on this computer.
  const ember = page.locator(".pilotLink").getByText("Ember", { exact: true });
  await ember.click({ button: "right" });
  await btn("Delete Pilot");
  await page.getByText(/Delete Ember\?/).waitFor();
  assert.equal(await page.locator(".profile").count(), 0, "Delete never opens a DM");
  await page.locator(".dialog .danger").click();
  await ember.waitFor({ state: "detached" });
  await page.locator(".sidebar").getByText("Pico", { exact: true }).click();
  await page.locator(".profile").waitFor();
  await page.locator(".profile").getByText("Edit", { exact: true }).click();
  await pilotEditor.getByText("Project folder", { exact: true }).waitFor();
  assert.equal(await pilotEditor.locator(".dialogFoot .primary").evaluate(button => {
    const { x, y, width, height } = button.getBoundingClientRect();
    return button.contains(document.elementFromPoint(x + width / 2, y + height / 2));
  }), true, "Save is visible before scrolling");
  await checkPilotFooter();
  await short.detach();
  await pilotEditor.locator(".dialogFoot .primary").click();
  await pilotEditor.waitFor({ state: "detached" });
  const editedPico = (await call("home")).pilots.find(p => p.name === "Pico");
  assert.equal(editedPico.model, model);
  assert.ok(!editedPico.effort, "Saving the profile keeps automatic effort");
  assert.equal(
    await page.locator(".transcript .changed").count(),
    0,
    "A new Pilot chat must not inherit a coding thread's edits",
  );
  // Changed product: a Pilot decides on its own when a message becomes a task (it delegates), so its chat has no Task
  // switch that started a separate coding thread from the composer.
  const taskSwitch = page.locator(".composer").getByRole("button", { name: "Task", exact: true });
  assert.equal(await taskSwitch.count(), 0, "a Pilot's chat has no Task switch");
  writeFileSync(reply, "The title change is in place. I also checked the empty state.");
  await page.locator("textarea").fill("How did the navigation review go?");
  await click("Send");
  // The Pilot's sidebar row now previews its newest message too, so the reply is looked for in the conversation.
  await page.getByTestId("center").getByText(/I also checked the empty state/).waitFor();
  await page.locator(".working").waitFor({ state: "detached" });
  await snap("pilots");
  await page.locator(".modelEffort").click();
  await page.locator(".picker .effortTrack").waitFor();
  await page.locator(".pickModel").click();
  const codex = providers.find(p => p.id === "codex");
  await page.locator(".pickProvider").filter({ hasText: codex.name }).locator(".modelRow button").first().click();
  await page.waitForFunction(async () =>
    (await window.nova.call("home")).pilots.find(p => p.name === "Pico").agent === "codex");
  await page.keyboard.press("Escape");
  await page.locator(".composer .model").click();
  await page.locator(".picker .effortTrack").waitFor();
  await page.locator(".pickModel").click();
  const alternate = claude.models.find((m) => m.id !== model);
  await page.locator(".pickProvider").filter({ hasText: claude.name }).getByRole("button", {
    name: alternate.label || alternate.name, exact: true,
  }).click();
  await page.waitForFunction(async (id) =>
    (await window.nova.call("home")).pilots.find((p) => p.name === "Pico").model === id,
    alternate.id,
  );
  assert.equal((await call("home")).pilots.find(p => p.name === "Pico").agent, "claude");
  await page.keyboard.press("Escape");
  assert.equal(
    await page.locator(".transcript .changed").count(),
    0,
    "No coding diff after Workspace data settles",
  );
  await call("channel", { name: "Design", project });
  await click("Refresh");
  await page.locator(".workspaceList").getByText("Design", { exact: true }).click();
  await page.locator("textarea").fill("The navigation changes are ready for review.");
  await click("Send");
  await page.locator(".transcript .prompt").waitFor();
  await snap("channel");
  // Nor has a channel: its Pilots start the work, and its composer carries no model picker of its own.
  assert.equal(await taskSwitch.count(), 0, "a channel has no Task switch");
  assert.equal(await page.locator(".composer .model").count(), 0, "a channel picks no model");
  await click("Command Center");
  await snap("control");
  await btn("Machines");
  await snap("machines");
  await btn("Memory & Audit");
  await snap("memory");
  await btn("PRs");
  await snap("prs");
  assert.ok(
    !(await page.locator(".station").innerText()).includes(
      world.replaceAll("\\", "/"),
    ),
    "PR notes show the repo name only",
  );
  assert.ok(
    !(await page.locator(".station").innerText()).includes(world),
    "PR notes do not expose absolute paths",
  );
  await click("Artifacts");
  await snap("artifacts");
  await click("Customize");
  await snap("connectors");
  for (const tab of ["Plugins", "Skills", "Routines"]) {
    await btn(tab);
    await snap(tab.toLowerCase());
  }
  // The rail's meter pins its card; the Usage page is the card's Open Usage. It opens on Limits where a plan reports
  // any; Tokens keeps a range per period.
  await page.locator(".usageMeter").click();
  await page.locator(".usagePop .usageOpen").click();
  await page.locator(".usage").waitFor();
  await snap("usage");
  await page.locator(".usage [aria-label='Usage view']").getByRole("button", { name: "Tokens", exact: true }).click();
  await page.locator(".usageTop").waitFor();
  const range = page.locator(".usage [aria-label=Range]");
  for (const r of ["30d", "90d"]) {
    await range.getByRole("button", { name: r, exact: true }).click();
    await page.waitForTimeout(400);
    assert.equal(await range.locator("[aria-pressed=true]").innerText(), r);
    await snap("usage-" + r);
  }
  await range.getByRole("button", { name: "7d", exact: true }).click();
  await page.mouse.move(0, 0);
  // An update waits: the cloud button sits right above Usage, and its sheet rolls up every skipped release.
  const cloud = page.locator(".rail .updateRail");
  await cloud.waitFor();
  assert.equal(await cloud.getAttribute("title"), "Update to v" + ahead(3));
  assert.equal(await page.locator(".rail .updateRail + .usageDock").count(), 1);
  for (const theme of ["light", "dark"]) {
    await setTheme(theme);
    await cloud.click();
    // product-copy: begin
    const sheet = page.getByRole("dialog", { name: "Update Nova" });
    // product-copy: end
    await sheet.waitFor();
    assert.deepEqual(await sheet.locator("h3").allInnerTexts(), [3, 2, 1].map((n) => "v" + ahead(n)));
    assert.equal(await sheet.getByRole("button", { name: "Update this computer" }).count(), 1);
    assert.equal(await sheet.getByText("Update all online machines").count(), 0, "no other computer is online");
    await page.waitForTimeout(400);
    await page.screenshot({ path: join(evidence, "shots", "update-" + theme + ".png") });
    await sheet.getByTitle("Close").click();
    await sheet.waitFor({ state: "detached" });
  }
  for (const theme of ["light", "dark"]) {
    await setTheme(theme);
    await click("Settings");
    await page.waitForTimeout(600);
    assert.equal(await page.locator("html").getAttribute("data-theme"), theme);
    await page.screenshot({
      path: join(evidence, "shots", "settings-" + theme + ".png"),
    });
    assert.equal(await page.locator(".sheet nav button").count(), 8);
    await btn("Approvals");
    await page.getByLabel("Thread access").waitFor();
    await page.waitForTimeout(600);
    await page.screenshot({
      path: join(evidence, "shots", "approvals-" + theme + ".png"),
    });
    for (const name of [
      "General",
      "Providers",
      "Computers & Mesh",
      "Pilots",
      "Keybinds",
    ]) {
      await page
        .locator(".sheet nav")
        .getByRole("button", { name, exact: true })
        .click();
      await page.waitForTimeout(550);
      if (name === "General") {
        const sheet = page.locator(".sheet");
        assert.match(await sheet.innerText(), /1 project\b/);
        // The profile is set the way a person sets it: a picture picked from disk, shrunk on the page, and a name typed.
        if (theme === "light") {
          await sheet.locator("input[type=file]").setInputFiles({ name: "me.png", mimeType: "image/png", buffer: png(240, 180) });
          await sheet.getByRole("button", { name: "Remove photo", exact: true }).waitFor();
          await sheet.getByLabel("Display name").fill("  Ada   Lovelace ");
          await sheet.getByLabel("Display name").press("Enter");
        }
        assert.equal(await sheet.getByLabel("Display name").inputValue(), "Ada Lovelace");
        const face = page.locator(".rail .me img.avatar");
        assert.match(await face.getAttribute("src"), /^data:image\/webp;base64,/);
        assert.deepEqual(await face.evaluate((img) => [img.naturalWidth, img.naturalHeight]), [128, 128]);
        // The app saves without waiting for the bridge, so its answer is read until the name lands.
        let stored = (await call("settings")).profile;
        for (let i = 0; i < 30 && !stored?.name; i++) {
          await page.waitForTimeout(100);
          stored = (await call("settings")).profile;
        }
        assert.deepEqual(stored, { name: "Ada Lovelace", photo: await face.getAttribute("src") });
        // Edit both choices beneath the local photo. Removing it reveals the same art in the rail.
        const select = (name) => sheet.getByRole("button", { name, exact: true }).click();
        await call("settings.save", { patch: { profile: { ...stored, art: "galaxy", portrait: "mint" } } });
        await page.waitForFunction(async () => {
          const p = (await window.nova.call("settings")).profile;
          return p.art === "galaxy" && p.portrait === "mint";
        });
        assert.equal(await face.getAttribute("src"), stored.photo);
        await select("Remove photo");
        await page.locator('.rail .me [data-art="galaxy"][data-portrait="mint"]').waitFor();
        await select("Triple planets");
        await page.locator('.rail .me [data-art="triple"][data-portrait="mint"]').waitFor();
        await select("Ringed");
        await select("Amber");
        await page.locator('.rail .me [data-art="ringed"][data-portrait="amber"]').waitFor();
        await sheet.locator(".profileArt").evaluate((grid) => grid.scrollIntoView({ block: "center" }));
        await page.screenshot({ path: join(evidence, "shots", "profile-art-" + theme + ".png") });
        // A second writer goes through the bridge while General stays open.
        const field = sheet.getByLabel("Display name");
        const change = async (profile) => {
          await call("settings.save", { patch: { profile } });
          await page.waitForFunction((portrait) =>
            document.querySelector(".sheet .profileArt [data-portrait]")?.dataset.portrait === portrait,
            profile.portrait);
        };
        await change({ ...stored, name: "River", portrait: "black" });
        assert.equal(await sheet.locator('[aria-label="Pixel portrait"] [aria-pressed=true]').count(), 0);
        assert.equal(await field.inputValue(), "River");
        await field.fill("Draft");
        await change({ photo: stored.photo, portrait: "purple" });
        assert.equal(await field.inputValue(), "Draft");
        await field.press("Enter");
        await page.waitForFunction(async () => (await window.nova.call("settings")).profile.name === "Draft");
        assert.deepEqual((await call("settings")).profile, { ...stored, name: "Draft", portrait: "purple" });
        await change({ photo: stored.photo, portrait: "black" });
        assert.equal(await field.inputValue(), "");
        await call("settings.save", { patch: { profile: stored } });
        await page.waitForFunction(() => document.querySelector(".profileName").value === "Ada Lovelace");
      }
      if (name === "Computers & Mesh") {
        // Signed out with nothing found: the door asks which computer this is, and the pairing code waits folded.
        const sign = page.locator(".sheet .connectSign");
        await sign.getByText("This is my first computer").waitFor();
        assert.equal(await page.locator(".sheet input[name=code]:visible").count(), 0, "no pairing code until asked for");
        await sign.getByText("Other ways to connect").click();
        await page.locator(".sheet input[name=code]").waitFor();
        await page.waitForTimeout(400);
        await page.screenshot({ path: join(evidence, "shots", "computers-other-" + theme + ".png") });
        await sign.getByText("Other ways to connect").click();
        await page.locator(".sheet input[name=code]").waitFor({ state: "hidden" });
      }
      if (name === "Providers") {
        const continuity = page.locator(".sheet .continuity");
        assert.match(await continuity.innerText(), /Auto-failover to another signed-in provider/);
        assert.match(await continuity.innerText(), /Never rotates between accounts of the same provider/);
        await continuity.scrollIntoViewIfNeeded();
        await page.waitForTimeout(400);
        await page.screenshot({ path: join(evidence, "shots", "continuity-" + theme + ".png") });
        // Back to the top for the Providers shot.
        await continuity.evaluate((el) => { for (let p = el.parentElement; p; p = p.parentElement) p.scrollTop = 0; });
        await page.waitForTimeout(200);
      }
      if (name === "Providers") {
        // Open the first provider by keyboard. Keep the closed scene name for comparisons.
        const card = page.locator(".sheet .providerCard").first();
        assert.equal(await card.getAttribute("aria-expanded"), "false");
        await page.screenshot({ path: join(evidence, "shots", "providers-grid-" + theme + ".png") });
        await card.press("Enter");
        await page.locator(".sheet .providerPanel").waitFor();
        assert.equal(await card.getAttribute("aria-expanded"), "true");
        assert.match(
          await page.locator(".sheet .providerPanel").innerText(),
          /Version [\s\S]*Update automatically/,
        );
        await page.waitForTimeout(300);
      }
      await page.screenshot({
        path: join(
          evidence,
          "shots",
          name.split(" ")[0].toLowerCase() + "-settings-" + theme + ".png",
        ),
      });
    }
    await click("Close settings");
    // The profile menu wears the photo and the name; Edit profile opens Settings at General.
    await click("Account");
    const menu = page.locator(".profileMenu");
    assert.equal(await menu.locator(".who b").innerText(), "Ada Lovelace");
    assert.equal(await menu.locator(".who img.avatar").count(), 1);
    await page.waitForTimeout(300);
    await page.screenshot({ path: join(evidence, "shots", "profile-photo-" + theme + ".png") });
    await menu.getByRole("button", { name: "Edit profile" }).click();
    await page.getByLabel("Display name").waitFor();
    assert.equal(await page.locator(".sheet .scroll > h2").innerText(), "General");
    await click("Close settings");
  }
  await click("Threads");
  await page.locator(".threadRow .threadLink").first().click();
  assert.doesNotMatch(
    await page.locator(".sidebar").innerText(),
    /Pico|Ember|Pilots/,
  );
  // A live turn talking after a step keeps its run open: every word it said and every step, in order, reads grouped
  // under the request, and its newest words stream under the run. Done, the run folds to one Worked for line and the
  // answer shows once.
  {
    const hold = join(world, "narrate-hold");
    await page.locator("textarea").fill("NARRATE UNTIL " + hold);
    await click("Send");
    await page.getByText("Nothing matched, so the brief starts from the notes alone.").waitFor();
    // The streamed words can land under the newest turn the thread has loaded before this turn and its steps are in,
    // so the run read is this request's, once every step and word it said is there.
    const words = ["Let me look at the folder first.", "ls -la", "Found it: the folder is empty.", "NOTES.md",
      "Confirmed. One more search"];
    const run = words.reduce((steps, w) => steps.filter({ hasText: w }),
      page.locator(".transcript section[data-turn]").filter({ hasText: "NARRATE UNTIL " + hold }).locator(".steps"));
    await run.waitFor();
    assert.equal(await run.getAttribute("class"), "steps live");
    const said = await run.innerText();
    assert.doesNotMatch(said, /Worked for|\d steps?\n/);
    const order = words.map((w) => said.indexOf(w));
    assert.ok(order.every((n) => n >= 0) && order.every((n, i) => !i || n > order[i - 1]), "every step and word in order: " + order);
    await snap("live-work");
    writeFileSync(hold, "");
    await page.locator(".working").waitFor({ state: "detached" });
    const folded = page.locator(".transcript section[data-turn]").last().locator(".steps");
    assert.equal(await folded.getAttribute("class"), "steps");
    assert.match(await folded.locator(".head").innerText(), /^Worked for/);
    const brief = "The research brief is ready: a native serving layer with a pluggable training step.";
    assert.equal((await page.locator(".transcript section[data-turn]").last().innerText()).split(brief).length - 1, 1, "the answer shows once");
    await snap("worked-for");
  }
  await page.locator("textarea").fill("NARRATE ASK");
  await click("Send");
  await page.getByText("Which runtime should the brief assume?").waitFor();
  const pending = (await call("home")).pending;
  assert.equal(pending.length, 1);
  const { id, thread_id } = pending[0].item;
  assert.ok(thread_id);
  await assert.rejects(
    call("answer", { thread: String(thread_id + 1), id, decision: "deny" }),
    /Question expired/,
  );
  assert.equal((await call("home")).pending.length, 1);
  assert.equal(await page.locator(".transcript .shimmer, .transcript .streaming").count(), 0);
  // The question shortens the column, which keeps to its end: the turn's last words and its changed files stay in view.
  await page.waitForFunction(() => {
    const t = document.querySelector(".chat .transcript");
    return !!t && t.scrollHeight - t.scrollTop - t.clientHeight < 64;
  }, null, { timeout: 2000 });
  await snap("question");
  await page.getByLabel("Python", { exact: true }).check();
  await btn("Send answers");
  await page.locator(".approval").waitFor({ state: "detached" });
  assert.equal((await call("home")).pending.length, 0);
  await page.locator(".working").waitFor({ state: "detached" });
  // Exercise both entry points without touching the system clipboard.
  const bytes = png(80, 60);
  await page.locator(".composer textarea").evaluate((box, data) => {
    for (const kind of ["paste", "drop"]) {
      const transfer = new DataTransfer();
      transfer.items.add(new File([new Uint8Array(data)], kind + ".png", { type: "image/png" }));
      const options = { bubbles: true, cancelable: true };
      const event = kind === "paste"
        ? new ClipboardEvent(kind, { ...options, clipboardData: transfer })
        : new DragEvent(kind, { ...options, dataTransfer: transfer });
      if (box.dispatchEvent(event)) throw Error("Image default was not prevented");
    }
  }, Array.from(bytes));
  await page.waitForFunction(() => document.querySelectorAll(".draftImages img").length === 2 &&
    [...document.querySelectorAll(".draftImages img")].every((img) => img.naturalWidth === 80));
  await snap("images");
  const strip = await page.locator(".draftImages").boundingBox();
  const composer = await page.locator(".composer").boundingBox();
  assert.ok(strip.y + strip.height <= composer.y, "the previews sit above the composer");
  assert.equal((await page.locator(".draftImages img").first().boundingBox()).width, 48);
  await btn("Remove drop.png");
  assert.equal(await page.locator(".draftImages img").count(), 1);
  assert.equal(await page.locator(".composer textarea").inputValue(), "");
  const replies = await page.locator(".transcript article").count();
  await click("Send");
  await page.locator(".draftImages").waitFor({ state: "detached" });
  // The prompt shows the picture itself, read back through the thread, never its `@path` as words.
  const shown = page.locator(".transcript .prompt img.pastedPicture").last();
  await shown.waitFor();
  assert.deepEqual(Buffer.from((await shown.getAttribute("src")).split(",")[1], "base64"), bytes);
  assert.equal(await page.locator(".transcript .prompt").filter({ hasText: "attachments" }).count(), 0, "no raw @path");
  // The store keeps the sent `@path`, and the file there still holds the pasted bytes.
  const sent = [];
  for (const t of (await call("home")).workbench.threads)
    for (const m of (await call("detail", { thread: t.id })).messages)
      if (m.role === "user" && m.body.includes("attachments")) sent.push(m.body.trim().slice(1));
  assert.equal(sent.length, 1, "one prompt pasted a picture");
  assert.deepEqual(readFileSync(sent[0].startsWith('"') ? JSON.parse(sent[0]) : sent[0]), bytes);
  await page.locator(".transcript article").nth(replies).waitFor();
  await page.locator(".working").waitFor({ state: "detached" });
  // A turn a usage limit stops: the card over the composer with its reset, then its answers. Continuity is in Settings,
  // not under Usage's limits.
  await click("Threads");
  await page.locator(".threadRow .threadLink").first().click();
  await page.locator("textarea").fill("USAGE LIMIT");
  await click("Send");
  // Around Send the composer can show and drop a `.limitHold` that is not the limit (the checkpoint's continue card);
  // the limit's own card replaces it, so wait for that card before counting.
  const hold = page.getByRole("status", { name: "Claude usage limit" });
  await hold.waitFor();
  assert.equal(await page.locator(".limitHold").count(), 1, "one recovery card for a usage limit");
  assert.match(await hold.innerText(), /Claude reached its usage limit[\s\S]*Resets [\s\S]*Auto-resume armed/);
  await snap("limit");
  await hold.getByRole("button", { name: "Auto-resume on reset" }).click();
  await hold.getByText("Paused at limit").waitFor();
  assert.equal((await call("settings")).auto_resume_on_reset, false);
  await snap("limit-paused");
  await hold.getByRole("button", { name: "Dismiss", exact: true }).click();
  await page.locator(".limitHold").waitFor({ state: "detached" });
  // A reply's Markdown link to a file of the thread's folder opens it in Files; before, the click went nowhere.
  mkdirSync(join(project, "results"), { recursive: true });
  writeFileSync(join(project, "results", "sweep.md"), "# Sweep results\n\nBest learning rate: **3e-4** after 12 runs.");
  writeFileSync(reply, "The sweep finished. See the [sweep results](results/sweep.md) for every run.");
  await page.locator("textarea").fill("Run the sweep and link its results.");
  await click("Send");
  const sweepLink = page.locator(".transcript article a", { hasText: "sweep results" }).last();
  await sweepLink.waitFor();
  await page.locator(".working").waitFor({ state: "detached" });
  await sweepLink.click();
  const filesPane = page.locator(".benchPane[data-tool=Files]");
  await filesPane.getByText("Best learning rate").waitFor();
  assert.equal(await filesPane.count(), 1, "one Files pane");
  const narrow = await page.context().newCDPSession(page);
  const tall = await page.evaluate(() => innerHeight);
  await narrow.send("Emulation.setDeviceMetricsOverride", { width: 1440, height: tall, deviceScaleFactor: 0, mobile: false });
  const sweepRow = filesPane.locator('button[title="results/sweep.md"]');
  await sweepRow.waitFor();
  assert.equal(await filesPane.getByTitle("Back to files").isVisible(), false, "no Back while the tree is visible");
  await snap("chat-file-link");
  // Narrower than its two columns (a smaller screen) Files shows the file alone. Back to files returns to the list with
  // that file still marked and in view, and a folder folded since opens again when a link names a file in it.
  await narrow.send("Emulation.setDeviceMetricsOverride", { width: 1000, height: tall, deviceScaleFactor: 0, mobile: false });
  await sweepRow.waitFor({ state: "hidden" });
  const previewBar = filesPane.locator(".filePreview .fileBar");
  await previewBar.getByTitle("Show in folder").waitFor();
  assert.ok(await previewBar.evaluate(bar => {
    const bounds = bar.getBoundingClientRect();
    return [...bar.querySelectorAll("button")].every(button => {
      const rect = button.getBoundingClientRect();
      return rect.left >= bounds.left && rect.right <= bounds.right && rect.width > 0;
    });
  }), "a narrow linked preview keeps every file action inside the toolbar");
  await filesPane.getByTitle("Back to files").click();
  await sweepRow.waitFor();
  assert.equal(await sweepRow.getAttribute("aria-current"), "true");
  await filesPane.getByRole("button", { name: "results", exact: true }).click();
  await sweepRow.waitFor({ state: "detached" });
  await sweepLink.click();
  await filesPane.getByText("Best learning rate").waitFor();
  await filesPane.getByTitle("Back to files").click();
  await sweepRow.waitFor();
  assert.ok(await sweepRow.evaluate((row) => {
    const at = row.getBoundingClientRect(), list = row.closest(".scroll").getBoundingClientRect();
    return at.top >= list.top && at.bottom <= list.bottom;
  }), "the linked file's row is in view");
  await narrow.send("Emulation.clearDeviceMetricsOverride");
  await click("Close tools");
  // Drive show through the fake CLI, the real harness and the thread's own project.
  writeFileSync(join(project, "brief.md"), "# Forecast assumptions\n\nUse the **current** order value. <script></script>");
  writeFileSync(join(project, "chart.png"), png(100, 50));
  writeFileSync(join(project, "totals.json"), '{"orders":830}');
  writeFileSync(reply, "Here are the assumptions and monthly projections.");
  await page.locator("textarea").fill("Show the inputs and publish the forecast inline.");
  await click("Send");
  const cards = page.locator(".transcript .inlineFile");
  await cards.locator("strong").filter({ hasText: "current" }).waitFor();
  assert.equal(await cards.locator("script").count(), 0);
  await cards.locator('img[src^="data:image/png;base64,"]').waitFor();
  await cards.locator(".jsonValue").filter({ hasText: "830" }).waitFor();
  await cards.locator(".td").filter({ hasText: "12800" }).waitFor();
  await page.locator(".working").waitFor({ state: "detached" });
  assert.equal(await cards.count(), 4);
  await cards.last().scrollIntoViewIfNeeded();
  await snap("inline-files");
  const launchers = page.locator(".artifactChipRow").filter({ hasText: "Notes.md" });
  await launchers.getByText("Pricing.md").waitFor();
  await launchers.scrollIntoViewIfNeeded();
  await snap("artifact-chips");
  await page.getByRole("button", { name: "Preview in chat: Notes.md" }).click();
  await cards.locator("strong").filter({ hasText: "Seasonality" }).waitFor();
  const notesPreview = page.locator(".artifactChipRow + .inlineFile").filter({ hasText: "Seasonality" });
  await notesPreview.waitFor();
  assert.equal(await launchers.locator(".artifactChipGroup").count(), 2);
  assert.ok((await launchers.getByText("Pricing.md").boundingBox()).y < (await notesPreview.boundingBox()).y);
  await notesPreview.scrollIntoViewIfNeeded();
  await snap("artifact-chips-expanded");
  await page.getByRole("button", { name: "Hide preview of Notes.md" }).click();
  await cards.locator("strong").filter({ hasText: "Seasonality" }).waitFor({ state: "detached" });
  await cards.last().getByRole("button", { name: "Expand" }).click();
  await page.locator(".bench .td").filter({ hasText: "12800" }).waitFor();
  await click("Close preview");
  const totalsCard = cards.filter({ hasText: "totals.json" });
  await totalsCard.getByRole("button", { name: "Expand" }).click();
  const orders = page.locator(".bench .jsonValue");
  await orders.filter({ hasText: /^830$/ }).waitFor();
  writeFileSync(join(project, "totals.json"), '{"orders":1200}');
  await click("Refresh");
  await orders.filter({ hasText: /^1200$/ }).waitFor();
  await totalsCard.locator(".jsonValue").filter({ hasText: /^1200$/ }).waitFor();
  await click("Close preview");
  await shootMenu(cards.last(), "transcript-menu");
  await shootMenu(cards.last(), "open-with-menu");
  rmSync(join(project, "totals.json"));
  await shootMenu(cards.filter({ has: page.locator('[title="totals.json"]') }), "missing-file-menu");
  await shootMenu(launchers.locator(".artifactChipGroup").first(), "chip-menu");
  // A finished turn that narrated between its steps and then showed previews folds every note into Worked for; the
  // previews and the answer stay in the open, the answer once.
  {
    const ask = "NARRATE, then show the inputs and publish the forecast inline.";
    await page.locator("textarea").fill(ask);
    await click("Send");
    // This request's own turn, once its answer is in and the run has ended.
    const turn = page.locator(".transcript section[data-turn]").filter({ hasText: ask })
      .filter({ hasText: "June has the highest projected revenue." });
    await turn.waitFor();
    await page.locator(".working").waitFor({ state: "detached" });
    // A report or preview can split the work into sections with a single duration button.
    const run = turn.locator(".steps").filter({ has: page.locator(".head") });
    assert.equal(await run.getAttribute("class"), "steps");
    assert.equal(await run.locator(".head").getAttribute("aria-expanded"), "false");
    const notes = ["Let me look at the folder first.", "Found it: the folder is empty.", "Confirmed. One more search",
      "The research brief is ready"];
    // Everything the turn shows outside its run.
    const shown = await turn.evaluate((el) => {
      const walk = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
      let text = "";
      for (let n; (n = walk.nextNode());) if (!n.parentElement.closest(".steps")) text += n.data + "\n";
      return text;
    });
    for (const words of notes) assert.ok(!shown.includes(words), "folded away: " + words);
    assert.equal(shown.split("June has the highest projected revenue.").length - 1, 1, "the answer shows once");
    assert.ok(!(await turn.locator(".steps").allInnerTexts()).join("").includes("June has the highest"), "the answer is not repeated in the run");
    // totals.json was removed for the missing-file menu above, so three of the four previews draw.
    assert.equal(await turn.locator(".inlineFile").count(), 3);
    const answer = await turn.getByText("June has the highest projected revenue.").boundingBox();
    assert.ok((await turn.locator(".inlineFile").last().boundingBox()).y < answer.y, "the previews sit before the answer");
    await run.locator(".head").scrollIntoViewIfNeeded();
    await snap("worked-for-previews");
    await run.locator(".head").click();
    await run.locator('.fold[data-open="true"]').waitFor();
    const opened = await run.innerText();
    const order = notes.map((words) => opened.indexOf(words));
    assert.ok(order.every((n, i) => n >= 0 && (!i || n > order[i - 1])), "every note in order in the fold: " + order);
    await run.locator(".head").scrollIntoViewIfNeeded();
    await snap("worked-for-previews-open");
  }
  await click("Artifacts");
  await shootMenu(page.locator("section").filter({ has: page.getByTitle("File actions") }).first(), "artifacts-menu");
  await page.locator(".usageMeter").click();
  await page.locator(".usagePop .usageOpen").click();
  await page.locator(".usage").waitFor();
  assert.equal(await page.locator(".usage .continuity").count(), 0, "Continuity is not under Usage");
  // Continuity is shot in Settings > Providers with the other settings, each theme set before Settings opens.
  // Seed only after the other scenes, so the automatic offer cannot interrupt them.
  const transcript = readFileSync(resolve("../tests/fixtures/sessions/bring-claude.jsonl"), "utf8");
  writeFileSync(join(logs, "a1223344-5566-7788-9900-aabbccddeeff.jsonl"), transcript.replace('"FOLDER"', JSON.stringify(project)));
  await click("Settings");
  await page.locator(".sheet nav button").filter({ hasText: "General" }).click();
  await btn("Import projects");
  await page.getByText("Import 1 project", { exact: true }).waitFor();
  await snap("import-projects");
  await btn("Import 1 project");
  await page.getByText("Imported from Claude Code", { exact: true }).waitFor();
  await page.getByText("Undo", { exact: true }).waitFor({ state: "hidden" });
  await snap("import-thread");
  // Exercise both chrome layouts even on a single-platform runner.
  const switcher = page.getByTitle("Switch workspace", { exact: true });
  const spaces = page.getByRole("group", { name: "Switch workspace" });
  const platform = await page.locator("html").getAttribute("data-platform");
  for (const theme of ["light", "dark"]) {
    await setTheme(theme);
    for (const chrome of ["windows", "macos"]) {
      await page.evaluate(p => document.documentElement.dataset.platform = p, chrome);
      await switcher.click();
      await spaces.locator("[data-current]:focus").waitFor();
      await page.screenshot({ path: join(evidence, "shots", `workspaces-${chrome}-${theme}.png`), animations: "disabled" });
      const box = await spaces.boundingBox(), anchor = await switcher.boundingBox();
      assert.ok(box.x > anchor.x + anchor.width && box.y >= anchor.y, JSON.stringify({ chrome, box, anchor }));
      await page.keyboard.press("End");
      assert.equal(await spaces.locator(":focus").innerText(), "New workspace");
      await page.keyboard.press("Escape");
      await page.locator(".identity:focus").waitFor();
    }
    await page.evaluate(p => document.documentElement.dataset.platform = p, platform);
    await switcher.click();
    await page.locator(".rail").click({ position: { x: 2, y: 100 } });
    await spaces.waitFor({ state: "hidden" });
    await click("Account");
    await btn("Change icon");
    const icons = page.getByRole("group", { name: "Pixel portrait" });
    await icons.getByRole("button", { name: "Black" }).click();
    await page.locator('.rail .me [data-portrait="black"]').waitFor();
    let saved = (await call("settings")).profile;
    for (let i = 0; i < 30 && saved.portrait !== "black"; i++) {
      await page.waitForTimeout(100);
      saved = (await call("settings")).profile;
    }
    assert.equal(saved.portrait, "black");
    assert.equal(saved.photo, undefined);
    await page.screenshot({ path: join(evidence, "shots", `profile-icons-${theme}.png`), animations: "disabled" });
    await page.getByRole("group", { name: "Art style" }).getByRole("button", { name: "Initial" }).click();
    await page.locator(".rail .me .initial").waitFor();
    await click("Close settings");
  }
  await switcher.click();
  const original = await spaces.locator("[data-current]").innerText();
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("Enter");
  await page.getByLabel("Workspace name").fill("Atelier");
  await page.keyboard.press("Enter");
  await page.locator('form[aria-label="New workspace"] .primary:focus').waitFor();
  await page.keyboard.press("Enter");
  await page.locator('form[aria-label="New workspace"]').waitFor({ state: "hidden" });
  await page.locator(".sidebar b").filter({ hasText: "Atelier" }).waitFor();
  await click("Settings");
  await page.locator(".sheet nav").getByText("General", { exact: true }).click();
  await page.locator(".sheet .line").filter({ hasText: "Current workspace" }).getByText("Atelier").waitFor();
  await click("Close settings");
  await switcher.click();
  await spaces.locator("[data-current]").filter({ hasText: "Atelier" }).waitFor();
  await spaces.getByRole("button", { name: original }).click();
  await spaces.waitFor({ state: "hidden" });
  await switcher.click();
  assert.equal(await spaces.locator("[data-current]").innerText(), original);
  await switcher.click();
  await spaces.waitFor({ state: "hidden" });
  assert.ok(existsSync(join(evidence, "spawns.jsonl")));
  console.log("Verified isolated Electron session", evidence);
} catch (err) {
  console.error(String(err));
  if (page && !page.isClosed()) {
    console.error((await page.locator("body").innerText()).slice(0, 900));
    await page.screenshot({ path: join(evidence, "failure.png") });
  }
  throw err;
} finally {
  let watchdog;
  try {
    // Let CDP detach before the last window closes on Windows.
    if (page && !page.isClosed())
      await page.evaluate(() => {
        setTimeout(() => window.close(), 350);
      });
    await app?.close();
    const [code] = await Promise.race([
      exited,
      new Promise((_, reject) => {
        watchdog = setTimeout(
          () => reject(Error("Desktop shutdown timed out")),
          10000,
        );
      }),
    ]);
    assert.equal(code, 0);
  } finally {
    clearTimeout(watchdog);
    child.stderr.destroy();
    if (child.exitCode === null) child.kill();
    rmSync(world, {
      recursive: true,
      force: true,
      maxRetries: 5,
      retryDelay: 400,
    });
  }
}
