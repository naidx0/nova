import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import electron from "electron";
import { _electron } from "playwright-core";
import { build } from "vite";
import tailwind from "@tailwindcss/vite";

declare global {
  interface Window {
    terminalFixture: typeof import("./terminal_fixture");
  }
}

test("Terminal Find and xterm search ship in the lazy terminal chunk", async () => {
  const result = await build({ logLevel: "error", build: { write: false } });
  assert.ok("output" in result);
  const chunks = result.output.filter((file) => file.type === "chunk");
  const entry = chunks.find((chunk) => chunk.isEntry);
  assert.ok(entry);
  assert.ok(Buffer.byteLength(entry.code) < 380_000);
  const terminal = chunks.find((chunk) => chunk.moduleIds.some((id) => id.endsWith("/src/terminal.tsx")));
  assert.ok(terminal?.isDynamicEntry);
  assert.deepEqual(
    chunks.filter((chunk) => chunk.moduleIds.some((id) => id.includes("/@xterm/addon-search/")))
      .map((chunk) => chunk.fileName),
    [terminal.fileName],
  );
  // Build the same launch graph without bundling the addon. Unrelated launch changes affect both builds.
  const control = await build({
    logLevel: "error",
    build: { write: false, rolldownOptions: { external: ["@xterm/addon-search"] } },
  });
  assert.ok("output" in control);
  const controlEntry = control.output.find((file) => file.type === "chunk" && file.isEntry);
  assert.ok(controlEntry?.type === "chunk");
  assert.equal(Buffer.byteLength(entry.code), Buffer.byteLength(controlEntry.code), "search adds no launch bytes");
});

test("Terminal Find scopes its shortcuts and highlights wrapped scrollback", { timeout: 30_000 }, async () => {
  const world = realpathSync(mkdtempSync(join(tmpdir(), "terminal-find-")));
  const outDir = join(world, "renderer");
  const launch = join(world, "main.cjs");
  try {
    await build({
      configFile: false,
      define: { "process.env.NODE_ENV": JSON.stringify("production") },
      plugins: [tailwind()],
      base: "./",
      logLevel: "error",
      build: {
        outDir,
        lib: { entry: "test/terminal_fixture.tsx", name: "terminalFixture", formats: ["iife"], fileName: "fixture", cssFileName: "fixture" },
      },
    });
    writeFileSync(join(outDir, "index.html"), '<link rel="stylesheet" href="./fixture.css"><body><script src="./fixture.iife.js"></script></body>');
    writeFileSync(launch, `
      const { app, BrowserWindow } = require("electron");
      app.setPath("userData", process.env.SEQUENCE_DEBUG_PROFILE);
      app.whenReady().then(() => {
        const win = new BrowserWindow({ width: 760, height: 380, show: false,
          webPreferences: { backgroundThrottling: false, offscreen: true } });
        win.loadFile(${JSON.stringify(join(outDir, "index.html"))});
      });
    `);
    const app = await _electron.launch({
      executablePath: electron as unknown as string,
      args: ["--disable-background-networking", launch],
      env: { ...process.env, SEQUENCE_DEBUG_PROFILE: join(world, "profile"), SEQUENCE_DATA: join(world, "data") },
    });
    try {
      const page = await app.firstWindow();
      page.setDefaultTimeout(5_000);
      page.on("pageerror", (error) => console.error(error.message));
      const pty = page.locator(".xterm-helper-textarea");
      await pty.waitFor({ state: "attached" });
      await page.waitForFunction(() => document.activeElement?.classList.contains("xterm-helper-textarea"));
      await page.evaluate(() => {
        const { fixture } = window.terminalFixture;
        const { cols } = fixture.dimensions;
        const lines = Array.from({ length: 5_000 }, (_, i) => `Build log ${i + 1} complete`);
        lines[1] = "Old scrollback marker";
        lines[4_995] = "WRAPPED-MATCH in uppercase";
        lines[4_997] = " ".repeat(cols - 4) + "Wrapped-match across two rows";
        fixture.output(lines.join("\r\n") + "\r\nFixture ready");
      });
      await page.locator(".xterm-rows").getByText("Fixture ready").waitFor();

      const evidence = process.env.NOVA_TERMINAL_FIND_EVIDENCE;
      const capture = async (scene: string) => {
        if (!evidence) return;
        mkdirSync(evidence, { recursive: true });
        for (const theme of ["dark", "light"]) {
          await page.evaluate((value) => window.terminalFixture.theme(value), theme);
          await page.waitForFunction((value) => document.documentElement.dataset.theme === value, theme);
          await page.screenshot({ path: join(evidence, `terminal-${scene}-${theme}.png`) });
        }
      };
      await capture("before");

      const find = page.getByRole("textbox", { name: "Find in terminal" });
      await page.getByRole("button", { name: "Outside terminal" }).press("Control+f");
      assert.equal(await find.count(), 0);
      await pty.press("Control+f");
      await find.waitFor();
      assert.ok(await find.evaluate((el) => el === document.activeElement));

      const status = page.getByRole("status");
      // Search 0.16 gives the active decoration an outline on each row.
      const active = page.locator('.xterm-find-result-decoration[style*="outline:"]:visible');
      await find.fill("Wrapped-match");
      await status.filter({ hasText: "2 / 2" }).waitFor();
      await active.nth(1).waitFor();
      assert.equal(await active.count(), 2, "the active match is highlighted on both wrapped rows");
      await pty.press("Meta+f");
      assert.ok(await find.evaluate((el) => el === document.activeElement));
      assert.ok(await find.evaluate((el) =>
        el instanceof HTMLInputElement && el.selectionStart === 0 && el.selectionEnd === el.value.length
      ));
      await find.press("Enter");
      await status.filter({ hasText: "1 / 2" }).waitFor();
      await find.press("Shift+Enter");
      await status.filter({ hasText: "2 / 2" }).waitFor();
      await page.getByRole("button", { name: "Match case" }).click();
      await status.filter({ hasText: "1 / 1" }).waitFor();

      await capture("find");

      await find.fill("Old scrollback marker");
      await status.filter({ hasText: "1 / 1" }).waitFor();
      await page.locator(".xterm-rows").getByText("Old scrollback marker").waitFor();

      // A new query starts from the newest output, as the first one does: "Build log 49" matches 109 lines, the newest
      // last, and 11 of them lie above line 700. Typing on or deleting back keeps the current match.
      await find.fill("Build log 700 complete");
      await status.filter({ hasText: "1 / 1" }).waitFor();
      await find.fill("Build log 49");
      await status.filter({ hasText: "109 / 109" }).waitFor();
      await find.fill("Build log 499 complete");
      await status.filter({ hasText: "1 / 1" }).waitFor();
      await find.fill("Build log 499");
      await status.filter({ hasText: "1 / 9" }).waitFor();
      const { searches, highlights, themeReads } = await find.evaluate(async (input: HTMLInputElement) => {
        const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
        const readStyle = window.getComputedStyle;
        let themeReads = 0;
        const status = document.querySelector(".terminalFind [role=status]")!;
        const highlight = '.xterm-find-result-decoration[style*="outline:"]:not([style*="display: none"])';
        const searches: number[] = [];
        const highlights: number[] = [];
        for (let i = 0; i < 20; i++) {
          for (const [query, count] of [[`Build log ${4_000 + i} complete`, "1 / 1"], [" complete", "1000+ matches"]]) {
            const previous = document.querySelector(highlight);
            const start = performance.now();
            setValue.call(input, query);
            window.getComputedStyle = (element, pseudo) => {
              if (element === document.documentElement) themeReads++;
              return readStyle(element, pseudo);
            };
            try {
              input.dispatchEvent(new Event("input", { bubbles: true }));
            } finally {
              window.getComputedStyle = readStyle;
            }
            searches.push(performance.now() - start);
            while (true) {
              const current = document.querySelector(highlight);
              if (status.textContent === count && current && current !== previous) break;
              await new Promise(requestAnimationFrame);
              if (performance.now() - start > 500) throw Error(`Missing search highlight for ${query}`);
            }
            highlights.push(performance.now() - start);
          }
        }
        return { searches, highlights, themeReads };
      });
      assert.equal(themeReads, 0, "typing does not resolve the root theme again");
      const p95 = (times: number[]) => times.sort((a, b) => a - b)[Math.ceil(times.length * 0.95) - 1];
      const searchP95 = p95(searches);
      const observedP95 = p95(highlights);
      console.log(`5,000 lines, 40 searches, search and highlight registration p95 ${searchP95.toFixed(1)} ms, observed highlight p95 ${observedP95.toFixed(1)} ms`);
      // Shared runners can delay offscreen frame delivery. Budget input handling through decoration registration,
      // and require a fresh visible highlight and correct count for every search in the loop above.
      assert.ok(searchP95 < 50, `scrollback search and highlight registration p95 ${searchP95.toFixed(1)} ms exceeds 50 ms`);

      await find.fill("missing");
      await status.filter({ hasText: "0 matches" }).waitFor();
      await find.fill("Wrapped-match");
      await active.nth(1).waitFor();
      await find.press("Escape");
      assert.equal(await find.count(), 0);
      assert.equal(await active.count(), 0);
      assert.ok(await pty.evaluate((el) => el === document.activeElement));
      assert.deepEqual(await page.evaluate(() => window.terminalFixture.fixture.writes), []);
      await pty.press("Meta+f");
      await find.waitFor();
      assert.equal(await find.inputValue(), "");
    } finally {
      await app.close();
    }
  } finally {
    rmSync(world, { recursive: true, force: true });
  }
});
