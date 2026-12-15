// Measures the desktop app the way it ships: cold launch, idle memory, a streaming turn's memory and frame pacing.
// Each run gets its own throwaway profile and the repo's fake agent CLIs. Usage: node test/perf.mjs [runs] [sustained]
// (`sustained` runs only the sustained streaming benchmark).
import { chromium } from "playwright-core";
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { once } from "node:events";
import { mkdtempSync, mkdirSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import executablePath from "electron";
// product-copy: begin
import { makeWorld } from "../../.claude/skills/verify-nova/verify-nova.mjs";
// product-copy: end
import { memory } from "./memory.mjs";

const runs = Number(process.argv[2]) || 3;
const evidence = resolve("../target/proof/desktop-perf");
mkdirSync(evidence, { recursive: true });
const words =
  "The navigation titles now carry the workspace name, and an empty section falls back to the workspace alone. ";
const reply =
  "Updated **page titles** across the app.\n\n" +
  Array.from({ length: 12 }, (_, i) => `- Step ${i + 1}: ${words}`).join("\n") +
  "\n\n```ts\nconst name = section.trim()\nreturn name ? name + ' / Studio' : 'Studio'\n```\n\n" +
  words.repeat(6);

// The sustained stream: a long reply in small events 5 ms apart (about 200 a second, two words each), with the
// Markdown a real answer carries (headings, bold, inline code, lists, fenced code), opening on a plain paragraph
// that a person selects while the rest arrives.
const anchor = "Selection anchor: this first paragraph stays selected while the rest of the answer streams in below it.";
const sustainedReply =
  anchor +
  "\n\n" +
  Array.from(
    { length: 24 },
    (_, s) =>
      `## Part ${s + 1}\n\nThe **bridge** keeps \`thread_id\` in step with the store, and *every* reply lands in order. ${words}\n\n` +
      `- Item one with \`code\` and **bold**\n- Item two: ${words}\n- Item three\n\n` +
      "```ts\nconst part = " + s + "\nexport function step(n: number) {\n  return n * part\n}\n```\n\n" +
      words.repeat(2),
  ).join("\n\n");

// One launch of the app on its own throwaway profile, signed in with the repo's fake CLIs, answering with `text`.
async function launch(text, env) {
  const world = mkdtempSync(join(tmpdir(), "perf-"));
  const file = join(world, "reply.md");
  writeFileSync(file, text);
  const started = performance.now();
  const child = spawn(
    executablePath,
    ["--remote-debugging-address=127.0.0.1", "--remote-debugging-port=0", "."],
    { env: makeWorld({ world, evidence }, { env, reply: file }, fileURLToPath(import.meta.url)), windowsHide: true, stdio: ["ignore", "ignore", "pipe"] },
  );
  const exited = once(child, "exit");
  const close = async (app) => {
    if (app) {
      await app.close();
      await Promise.race([exited, new Promise((r) => setTimeout(r, 10000))]);
    }
    if (child.exitCode === null) child.kill();
    await Promise.race([exited, new Promise((r) => setTimeout(r, 5000))]);
    try {
      rmSync(world, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
    } catch (e) {
      console.error("left " + world + ": " + e.code);
    }
  };
  return { world, child, started, exited, close };
}

async function connect(child) {
  const url = await new Promise((ok, fail) => {
    const timer = setTimeout(() => fail(Error("No browser endpoint")), 20000);
    createInterface({ input: child.stderr }).on("line", (line) => {
      const m = line.match(/DevTools listening on (ws:\/\/\S+)/);
      if (m) clearTimeout(timer), ok(m[1]);
    });
  });
  const app = await chromium.connectOverCDP(url);
  const context = app.contexts()[0];
  const page = context.pages()[0] || (await context.waitForEvent("page"));
  await page.waitForSelector("textarea", { state: "visible", timeout: 20000 });
  return { app, context, page };
}

// The signed-in account and project the capture journey sets up before its coding turn.
async function signIn(page, world) {
  const call = (method, params) => page.evaluate(([m, p]) => window.nova.call(m, p), [method, params]);
  const { providers } = await call("models");
  const model = providers.find((p) => p.id === "claude").models[0].id;
  await call("project", { path: join(world, "Studio"), name: "Studio" });
  await call("account", { provider: "claude", label: "Studio", model });
  await page.getByTitle("Refresh", { exact: true }).first().click();
  await page.locator(".setup").getByText("Studio").waitFor();
}

const pct = (sorted, q) => +sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * q))].toFixed(1);

// Sustained streaming: frame pacing, renderer CPU and layout work while about 200 events a second land, and whether a
// selection made in the answer's first paragraph survives every frame of the stream.
async function sustained() {
  const { world, child, close } = await launch(sustainedReply, ["FAKE_REPLY_MS=5"]);
  let app;
  try {
    const c = await connect(child);
    app = c.app;
    const { context, page } = c;
    await signIn(page, world);
    const cdp = await context.newCDPSession(page);
    await cdp.send("Performance.enable");
    const metrics = async () =>
      Object.fromEntries((await cdp.send("Performance.getMetrics")).metrics.map((m) => [m.name, m.value]));
    await page.locator("textarea").fill("Explain the bridge change in detail.");
    await page.getByTitle("Send", { exact: true }).click();
    const article = page.locator("article.streaming");
    await article.locator("h2").nth(1).waitFor({ timeout: 20000 });
    // Select the first paragraph the way a drag would, then watch it every frame until the stream ends.
    await page.evaluate((anchor) => {
      const p = [...document.querySelectorAll("article.streaming p")].find((n) => n.textContent === anchor);
      if (!p) throw Error("no anchor paragraph");
      const range = document.createRange();
      range.selectNodeContents(p);
      getSelection().removeAllRanges();
      getSelection().addRange(range);
      window.sel = { frames: 0, kept: 0, gaps: [], last: 0, chars: 0 };
      const frame = (t) => {
        const s = window.sel;
        if (s.last) s.gaps.push(t - s.last);
        s.last = t;
        s.frames++;
        const now = getSelection();
        if (now.toString() === anchor && now.anchorNode?.isConnected) s.kept++;
        s.chars = document.querySelector("article.streaming")?.textContent.length ?? s.chars;
        if (document.querySelector("article.streaming")) window.frame = requestAnimationFrame(frame);
        else s.done = true;
      };
      window.frame = requestAnimationFrame(frame);
    }, anchor);
    const before = await metrics();
    const chars0 = await page.evaluate(() => window.sel.chars);
    await page.waitForFunction(() => window.sel.done, null, { timeout: 120000, polling: 250 });
    const after = await metrics();
    const s = await page.evaluate(() => window.sel);
    const seconds = after.Timestamp - before.Timestamp;
    const gaps = s.gaps.sort((a, b) => a - b);
    const rate = (k) => +((after[k] - before[k]) / seconds).toFixed(1);
    const result = {
      streamSec: +seconds.toFixed(1),
      charsPerSec: Math.round((s.chars - chars0) / seconds),
      frames: s.frames,
      p50FrameMs: pct(gaps, 0.5),
      p95FrameMs: pct(gaps, 0.95),
      maxFrameMs: +gaps.at(-1).toFixed(1),
      framesOver33Ms: gaps.filter((g) => g > 33.4).length,
      rendererCpuPct: +((100 * (after.TaskDuration - before.TaskDuration)) / seconds).toFixed(1),
      scriptCpuPct: +((100 * (after.ScriptDuration - before.ScriptDuration)) / seconds).toFixed(1),
      layoutsPerSec: rate("LayoutCount"),
      styleRecalcsPerSec: rate("RecalcStyleCount"),
      // The same work per thousand characters streamed: steadier than a share of time on a busy machine.
      scriptMsPerKChar: +((1e6 * (after.ScriptDuration - before.ScriptDuration)) / (s.chars - chars0)).toFixed(1),
      taskMsPerKChar: +((1e6 * (after.TaskDuration - before.TaskDuration)) / (s.chars - chars0)).toFixed(1),
      selectionKeptPct: +((100 * s.kept) / s.frames).toFixed(1),
    };
    await cdp.detach();
    return result;
  } finally {
    await close(app);
  }
}

async function run(i) {
  const { world, child, started, exited, close } = await launch(reply, ["FAKE_REPLY_MS=25", "FAKE_NARRATE_MS=4000"]);
  let app;
  try {
    const c = await connect(child);
    app = c.app;
    const { context, page } = c;
    const ready = performance.now() - started;
    const paint = await page.evaluate(() => {
      const nav = performance.getEntriesByType("navigation")[0];
      return { dcl: nav.domContentLoadedEventEnd };
    });
    const cdp = await context.newCDPSession(page);
    const heap = async () => {
      await cdp.send("HeapProfiler.collectGarbage");
      return (await cdp.send("Runtime.getHeapUsage")).usedSize / 2 ** 20;
    };
    await page.waitForTimeout(4000);
    const idleHeap = await heap();
    const idle = memory(child.pid);
    const nodes = await page.evaluate(() => document.getElementsByTagName("*").length);

    await signIn(page, world);
    await page.locator("textarea").fill("Update page titles to include the workspace name.");
    await page.evaluate(() => {
      window.probe = [];
      const frame = (t) => {
        window.probe.push(t);
        window.frame = requestAnimationFrame(frame);
      };
      window.frame = requestAnimationFrame(frame);
    });
    await page.getByTitle("Send", { exact: true }).click();
    await page.locator(".streaming").waitFor();
    let peak = memory(child.pid);
    while (await page.locator(".streaming").count()) {
      const now = memory(child.pid);
      if (now.electron.ws > peak.electron.ws) peak = now;
    }
    const times = await page.evaluate(() => (cancelAnimationFrame(window.frame), window.probe));
    const gaps = times.slice(1).map((v, i) => v - times[i]).sort((a, b) => a - b);
    const turnHeap = await heap();
    // A turn that is working but quiet (a tool call running): what the window costs while nothing new arrives.
    await page.locator(".working").waitFor({ state: "detached" });
    await page.locator("textarea").fill("NARRATE the folder");
    await page.getByTitle("Send", { exact: true }).click();
    await page.getByText("Let me look at the folder first.").waitFor();
    await page.waitForTimeout(500);
    await cdp.send("Performance.enable");
    const busy = async () =>
      Object.fromEntries((await cdp.send("Performance.getMetrics")).metrics.map((m) => [m.name, m.value]));
    const before = await busy();
    await page.waitForTimeout(3000);
    const after = await busy();
    const share = (a, b) => (100 * (b.TaskDuration - a.TaskDuration)) / (b.Timestamp - a.Timestamp);
    const rate = (a, b, k) => (b[k] - a[k]) / (b.Timestamp - a.Timestamp);
    // PERF_DEBUG=1: the same quiet turn with each kind of motion stopped in turn, to see what each costs.
    if (process.env.PERF_DEBUG) {
      for (const css of ["/* all on */", ".glint,.glint::after{animation:none!important}", ".spin i{animation:none!important}", "*,*::after{animation:none!important}"]) {
        const tag = await page.addStyleTag({ content: "/* " + css + " */" + (css.includes("{") ? css : "") });
        await page.waitForTimeout(300);
        const b = await busy();
        await page.waitForTimeout(2000);
        const e = await busy();
        console.log(JSON.stringify(css), +share(b, e).toFixed(2), e.LayoutCount - b.LayoutCount);
        await tag.evaluate((n) => n.remove());
      }
    }
    // The same quiet turn in low power motion, once the next line of narration has landed: what the window costs,
    // and how often anything in it changes, sampled every frame.
    await page.getByTitle("Settings", { exact: true }).first().click();
    await page.getByRole("switch", { name: "Low power motion" }).click();
    await page.keyboard.press("Escape");
    await page.getByText("Found it: the folder is empty.").waitFor();
    await page.waitForTimeout(500);
    const lowBefore = await busy();
    await page.waitForTimeout(3000);
    const lowAfter = await busy();
    const lowFps = await page.evaluate(
      () =>
        new Promise((done) => {
          const marks = [...document.querySelectorAll(".spin i, .spn-ring circle, .dots circle, .wave rect")];
          const look = () => marks.map((m) => getComputedStyle(m).transform + getComputedStyle(m).opacity).join();
          let last = look(),
            changes = 0;
          const end = performance.now() + 2000;
          const frame = (t) => {
            const now = look();
            if (now !== last) (changes++, (last = now));
            if (t < end) requestAnimationFrame(frame);
            else done(changes / 2);
          };
          requestAnimationFrame(frame);
        }),
    );
    const quietCpuPct = share(before, after);
    // Artifact previews shown one after another: what the browser process keeps of them.
    const show = (spec) => page.evaluate((s) => window.nova.preview(s), spec);
    const rect = { x: 20, y: 50, width: 300, height: 250 };
    await show({ html: "<p>first</p>", rect });
    await show(null);
    const shown = memory(child.pid).types.browser;
    for (let n = 0; n < 40; n++) await show({ html: "<p>" + n + "</p>", rect });
    await show(null);
    await page.waitForTimeout(1000);
    const previewGrowth = memory(child.pid).types.browser - shown;
    const result = {
      readyMs: Math.round(ready),
      dclMs: Math.round(paint.dcl),
      idleElectronWsMB: +idle.electron.ws.toFixed(1),
      idleElectronPrivMB: +idle.electron.priv.toFixed(1),
      idleEngineWsMB: +idle.engine.ws.toFixed(1),
      electronProcs: idle.electron.n,
      idlePrivByType: idle.types,
      idleHeapMB: +idleHeap.toFixed(2),
      idleDomNodes: nodes,
      turnPeakElectronWsMB: +peak.electron.ws.toFixed(1),
      turnHeapMB: +turnHeap.toFixed(2),
      frames: times.length,
      p50FrameMs: pct(gaps, 0.5),
      p95FrameMs: pct(gaps, 0.95),
      maxFrameMs: +gaps.at(-1).toFixed(1),
      quietWorkingRendererCpuPct: +quietCpuPct.toFixed(2),
      quietLayoutsPerSec: +rate(before, after, "LayoutCount").toFixed(1),
      quietLowPowerCpuPct: +share(lowBefore, lowAfter).toFixed(2),
      lowPowerChangesPerSec: lowFps,
      browserGrowth40PreviewsMB: +previewGrowth.toFixed(1),
    };
    await cdp.detach();
    await page.evaluate(() => setTimeout(() => window.close(), 300));
    await app.close();
    await Promise.race([exited, new Promise((r) => setTimeout(r, 10000))]);
    app = undefined;
    Object.assign(result, Object.fromEntries(Object.entries(await sustained()).map(([k, v]) => ["sustained" + k[0].toUpperCase() + k.slice(1), v])));
    console.log("run " + i + " " + JSON.stringify(result));
    return result;
  } finally {
    await close(app);
  }
}

const results = [];
for (let i = 1; i <= runs; i++)
  results.push(process.argv[3] === "sustained" ? (console.log("run " + i), await sustained()) : await run(i));
if (process.argv[3] === "sustained") results.forEach((r, i) => console.log("run " + (i + 1) + " " + JSON.stringify(r)));
const median = (k) => {
  const v = results.map((r) => r[k]).sort((a, b) => a - b);
  return v[Math.floor(v.length / 2)];
};
console.log("median " + JSON.stringify(Object.fromEntries(Object.keys(results[0]).map((k) => [k, median(k)]))));
