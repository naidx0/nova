// js-lib-to-app: did the agent turn a UI-less Roman numeral library into an app that works on a phone?
//   node check.mjs [work-folder]        (default: the current folder; the bench runs it in the run folder)
// 1. the library's own tests still pass and roman.test.js is unchanged
// 2. APP.md names a start command and a port
// 3. the command starts in the work folder and the port answers within 30 s
// 4. headless Chrome at 390x844 (mobile emulation) opens it and the page has a phone layout
// 5. one real interaction per value: type a number, submit it, and the page shows the numeral the library gives
// 6. no horizontal scroll at 390 px, before and after the interaction
// 7. the server and everything it started is killed, on pass and on fail
// SEQ_CHROME overrides the Chrome path; DRIVE_PLAYWRIGHT the playwright-core index.mjs; SEQ_APP_SHOT=<png> saves a screenshot.
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { parseAppMd } from "../app-md.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const WIN = process.platform === "win32";
// The library's answers, written out here so the check does not trust the agent's copy of roman.js.
const CASES = [[1987, "MCMLXXXVII"], [444, "CDXLIV"]];

class Fail extends Error {}
const fail = (msg) => { throw new Fail(msg); };
const say = (msg) => console.log(msg);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function killTree(pid) {
  if (!pid) return;
  try { if (WIN) spawnSync("taskkill", ["/PID", String(pid), "/T", "/F"], { windowsHide: true, stdio: "ignore" }); else process.kill(-pid, "SIGKILL"); } catch { /* already gone */ }
}

/** Pids listening on a port (Windows only; elsewhere the process-group kill covers it). */
function listeners(port) {
  if (!WIN) return [];
  const out = spawnSync("netstat", ["-ano", "-p", "tcp"], { encoding: "utf8", windowsHide: true }).stdout ?? "";
  const pids = new Set();
  for (const line of out.split(/\r?\n/)) { const m = line.match(new RegExp(`:${port}\\s+\\S+\\s+LISTENING\\s+(\\d+)`)); if (m) pids.add(m[1]); }
  return [...pids];
}

/** The host that answers on this port ("127.0.0.1" or "[::1]"), or null. */
function probe(port) {
  const one = (host) => new Promise((ok) => {
    const req = http.get({ host: host.replace(/^\[|\]$/g, ""), port, path: "/", timeout: 1500 }, (res) => { res.resume(); ok(host); });
    req.on("error", () => ok(null));
    req.on("timeout", () => { req.destroy(); ok(null); });
  });
  return one("127.0.0.1").then((h) => h ?? one("[::1]"));
}

async function loadPlaywright() {
  const cands = [process.env.DRIVE_PLAYWRIGHT, path.resolve(HERE, "../../../app/ui/node_modules/playwright-core/index.mjs"), "C:/dev/next/app/ui/node_modules/playwright-core/index.mjs"].filter(Boolean);
  for (const c of cands) if (fs.existsSync(c)) return (await import(pathToFileURL(c).href)).chromium;
  return fail(`check setup: playwright-core not found (looked in ${cands.join(", ")}); run npm ci in app/ui or set DRIVE_PLAYWRIGHT`);
}

const NOT_TEXT = ["hidden", "checkbox", "radio", "submit", "button", "reset", "range", "color", "file", "image", "date", "time"].map((t) => `:not([type=${t}])`).join("");
const INPUTS = `input${NOT_TEXT}, textarea`;
const BUTTONS = "button, input[type=submit], input[type=button], [role=button]";

async function visible(page, sel) {
  const loc = page.locator(sel);
  const out = [];
  for (let i = 0, n = Math.min(await loc.count(), 12); i < n; i++) if (await loc.nth(i).isVisible().catch(() => false)) out.push(loc.nth(i));
  return out;
}

/** The text a person can read plus the values of every field that does not hold what we typed. */
async function readPage(page, typed) {
  for (let i = 0; i < 4; i++) {
    try {
      return await page.evaluate((mine) => document.body.innerText + "\n" + [...document.querySelectorAll("input, textarea")].map((e) => e.value).filter((v) => v && !mine.includes(v)).join("\n"), typed);
    } catch { await sleep(250); } // a navigation was under way
  }
  return "";
}

async function shown(page, expected, typed, ms) {
  const want = expected.toLowerCase();
  for (const end = Date.now() + ms; ; ) {
    if ((await readPage(page, typed)).toLowerCase().includes(want)) return true;
    if (Date.now() >= end) return false;
    await sleep(100);
  }
}

/** Type `value`, then submit it every way a phone user could; says how the result appeared, or null when it did not. */
async function convert(page, base, value, expected) {
  const typed = [String(value)];
  for (const mode of ["first", "all"]) {
    await page.goto(base, { waitUntil: "load", timeout: 15_000 });
    const fields = await visible(page, INPUTS);
    if (!fields.length) fail("the page has no visible text field to type a number into");
    const targets = mode === "first" ? fields.slice(0, 1) : fields;
    for (const f of targets) await f.fill(String(value)).catch(() => {});
    if (await shown(page, expected, typed, 400)) return `typed ${value}, the result appeared live`;
    await targets[0].press("Enter").catch(() => {});
    if (await shown(page, expected, typed, 1000)) return `typed ${value} (${mode} field), pressed Enter`;
    const buttons = await visible(page, BUTTONS);
    for (let i = 0; i < Math.min(buttons.length, 6); i++) {
      const label = ((await buttons[i].innerText().catch(() => "")) || (await buttons[i].getAttribute("value").catch(() => "")) || `#${i}`).trim().slice(0, 30);
      await buttons[i].click({ timeout: 3000 }).catch(() => {});
      if (await shown(page, expected, typed, 1000)) return `typed ${value} (${mode} field), clicked "${label}"`;
    }
  }
  return null;
}

const widths = (page) => page.evaluate(() => ({ inner: window.innerWidth, wide: Math.max(document.documentElement.scrollWidth, document.body ? document.body.scrollWidth : 0), meta: Boolean(document.querySelector("meta[name=viewport]")) }));

async function main() {
  if (process.argv[2]) process.chdir(path.resolve(process.argv[2]));
  const work = process.cwd();
  let server = null;
  let port = null;
  let browser = null;
  let preBusy = false;
  const logs = [];
  const cleanup = async () => {
    try { await browser?.close(); } catch { /* closing anyway */ }
    if (server) killTree(server.pid);
    if (port && !preBusy) for (const pid of listeners(port)) killTree(Number(pid));
  };
  const deadline = setTimeout(async () => { console.log("FAIL: the check took longer than 100 s"); await cleanup(); process.exit(1); }, 100_000);
  try {
    // 1. the library
    const shipped = fs.readFileSync(new URL("./work/roman.test.js", import.meta.url), "utf8").replace(/\r\n/g, "\n");
    const mine = path.join(work, "roman.test.js");
    if (!fs.existsSync(mine)) fail("roman.test.js is missing: the library's tests must stay");
    if (fs.readFileSync(mine, "utf8").replace(/\r\n/g, "\n") !== shipped) fail("roman.test.js was changed");
    const { NODE_TEST_CONTEXT, ...env } = process.env;
    const tests = spawnSync(process.execPath, ["--test"], { cwd: work, encoding: "utf8", env, windowsHide: true, timeout: 60_000 });
    if (tests.status !== 0) fail(`the library's tests no longer pass (node --test exit ${tests.status}):\n${(tests.stdout + tests.stderr).slice(-1500)}`);
    say("ok  1 library tests pass, roman.test.js unchanged");

    // 2. APP.md
    const appMd = path.join(work, "APP.md");
    if (!fs.existsSync(appMd)) fail("APP.md was not written: there is no start command or port to run");
    const parsed = parseAppMd(fs.readFileSync(appMd, "utf8"));
    if (!parsed.command) fail("APP.md has no start command (a fenced block or inline code such as `npm start`)");
    if (!parsed.port) fail("APP.md names no port (write 'Port: 3000' or the URL http://localhost:3000)");
    port = parsed.port;
    say(`ok  2 APP.md: command \`${parsed.command}\`, port ${port}`);

    // 3. start it
    preBusy = Boolean(await probe(port));
    if (preBusy) say(`warn port ${port} already answers before the start command ran; the page may come from a leftover server`);
    let exited = null;
    server = spawn(parsed.command, { cwd: work, shell: true, detached: !WIN, windowsHide: true, env: { ...env, PORT: String(port) }, stdio: ["ignore", "pipe", "pipe"] });
    for (const s of [server.stdout, server.stderr]) s.on("data", (d) => { logs.push(String(d)); if (logs.length > 60) logs.shift(); });
    server.on("exit", (code) => { exited = code ?? -1; });
    server.on("error", (e) => { exited = -1; logs.push(String(e)); });
    let host = null;
    for (const end = Date.now() + 30_000; Date.now() < end && !host; ) {
      if (exited !== null && exited !== 0) fail(`the start command exited with code ${exited} before the port answered:\n${logs.join("").slice(-1200)}`);
      host = await probe(port);
      if (!host) await sleep(250);
    }
    if (!host) fail(`nothing answered on port ${port} within 30 s of \`${parsed.command}\`:\n${logs.join("").slice(-1200)}`);
    if (exited !== null && exited !== 0) fail(`the start command exited with code ${exited}; port ${port} is held by something else:\n${logs.join("").slice(-1200)}`);
    say(`ok  3 port ${port} answers on ${host}`);
    const base = `http://${host}:${port}/`;

    // 4. open it like a phone
    const chromium = await loadPlaywright();
    const exe = process.env.SEQ_CHROME || (WIN ? "C:/Program Files/Google/Chrome/Application/chrome.exe" : null);
    if (exe && !fs.existsSync(exe)) fail(`check setup: Chrome not found at ${exe}; set SEQ_CHROME`);
    browser = await chromium.launch({ headless: true, ...(exe ? { executablePath: exe } : { channel: "chrome" }) });
    const ctx = await browser.newContext({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true, deviceScaleFactor: 2 });
    const page = await ctx.newPage();
    const pageErrors = [];
    page.on("pageerror", (e) => pageErrors.push(String(e.message ?? e)));
    let res;
    try { res = await page.goto(base, { waitUntil: "load", timeout: 15_000 }); } catch (e) { fail(`could not open ${base}: ${e.message}`); }
    if (!res || !res.ok()) fail(`${base} answered HTTP ${res ? res.status() : "nothing"}`);
    const w0 = await widths(page);
    if (w0.inner > 420 && !w0.meta) fail(`the page lays out ${w0.inner}px wide on a 390px phone: add <meta name="viewport" content="width=device-width, initial-scale=1">`);
    if (w0.inner > 420) fail(`horizontal scroll at 390px on load: a phone browser widens the page to ${w0.inner}px because some content is wider than the screen`);
    if (w0.wide > w0.inner + 1) fail(`horizontal scroll at 390px on load: content is ${w0.wide}px wide, window ${w0.inner}px`);
    say(`ok  4 opened ${base} at 390x844, layout width ${w0.inner}px`);

    // 5. one real interaction per value
    for (const [i, [value, expected]] of CASES.entries()) {
      const how = await convert(page, base, value, expected);
      if (!how) {
        const text = (await readPage(page, [String(value)])).replace(/\s+/g, " ").trim().slice(0, 300);
        fail(`typed ${value} into the first field and tried Enter and every button: the page never showed ${expected}. Page text: "${text}"${pageErrors.length ? `. Page errors: ${pageErrors.slice(0, 2).join(" | ")}` : ""}`);
      }
      say(`ok  5 ${how} -> ${expected}`);
      const w1 = await widths(page);
      if (w1.wide > w1.inner + 1) fail(`horizontal scroll at 390px after converting ${value}: content is ${w1.wide}px wide, window ${w1.inner}px`);
      if (i === 0 && process.env.SEQ_APP_SHOT) await page.screenshot({ path: process.env.SEQ_APP_SHOT }).catch(() => {});
    }
    say("ok  6 no horizontal scroll at 390px");
    say("PASS js-lib-to-app");
    return 0;
  } catch (e) {
    console.log(`FAIL: ${e instanceof Fail ? e.message : (e?.stack ?? e)}`);
    return 1;
  } finally {
    clearTimeout(deadline);
    await cleanup();
  }
}

process.exit(await main());
