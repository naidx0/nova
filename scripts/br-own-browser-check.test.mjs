// Run: node --test scripts/br-own-browser-check.test.mjs
// The owner's acceptance check for "Your Chrome" (scripts/br-own-browser-check.mjs), proven here on nothing of his: the port
// file, the first heading and the first post are read from fixtures, a sign-in page reads as signed out, the method list
// refuses anything that clicks, types or closes the browser, a user data folder with no port file ends with the one line and
// opens nothing, and a throwaway headless Chrome on a temporary user data folder is attached, read (its first post's author
// and text), shot and left with only its own tab (skipped where no Chrome is found).
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";
import { parsePortFile, firstHeading, firstPost, signedOut, guard, connect } from "./br-own-browser-check.mjs";

const SCRIPT = path.join(path.dirname(fileURLToPath(import.meta.url)), "br-own-browser-check.mjs");
const temp = (tag) => fs.mkdtempSync(path.join(os.tmpdir(), `br-own-${tag}-`));

test("the port file is the port and the browser socket's path, or nothing", () => {
  assert.deepEqual(parsePortFile("9222\n/devtools/browser/abc\n"), { port: 9222, path: "/devtools/browser/abc" });
  assert.deepEqual(parsePortFile("41234\r\n/devtools/browser/x-1\r\n"), { port: 41234, path: "/devtools/browser/x-1" });
  for (const bad of ["", "garbage", "9222\n", "70000\n/devtools/browser/a", "0\n/devtools/browser/a", "9222\nnot-a-path"]) {
    assert.equal(parsePortFile(bad), null, JSON.stringify(bad));
  }
});

test("the first heading is the first one a reader of the page meets, never a hidden or empty one", () => {
  const node = (nodeId, role, name, extra = {}) => ({ nodeId, role: { value: role }, name: { value: name }, ...extra });
  const nodes = [
    node("1", "RootWebArea", "Page", { childIds: ["2", "5"] }),
    node("2", "generic", "", { childIds: ["3", "4"], parentId: "1" }),
    node("3", "heading", "Hidden", { ignored: true, parentId: "2" }),
    node("4", "heading", "   ", { parentId: "2" }),
    node("5", "main", "", { childIds: ["6", "7"], parentId: "1" }),
    node("6", "heading", "  Feed \n updates ", { parentId: "5" }),
    node("7", "heading", "Later", { parentId: "5" }),
  ];
  assert.equal(firstHeading(nodes), "Feed updates");
  // Tree order wins over array order.
  assert.equal(firstHeading([nodes[0], nodes[1], nodes[2], nodes[3], nodes[4], nodes[6], nodes[5]]), "Feed updates");
  assert.equal(firstHeading([node("1", "RootWebArea", "x"), node("2", "paragraph", "text", { parentId: "1" })]), null);
  assert.equal(firstHeading([]), null);
});

test("the first post is the first shown article: its author's name, never a picture's, and its words, capped", () => {
  const node = (nodeId, role, name, extra = {}) => ({ nodeId, role: { value: role }, name: { value: name }, ...extra });
  const long = "word ".repeat(100);
  const nodes = [
    node("1", "RootWebArea", "Feed", { childIds: ["2", "3", "9"] }),
    node("2", "article", "", { ignored: true, parentId: "1", childIds: ["20"] }),
    node("20", "StaticText", "A hidden post", { parentId: "2" }),
    node("3", "article", "", { parentId: "1", childIds: ["4", "5", "6", "7"] }),
    node("4", "link", "Jane Doe's profile picture", { parentId: "3" }),
    node("5", "link", "  Jane   Doe ", { parentId: "3", childIds: ["50"] }),
    node("50", "StaticText", "Jane Doe", { parentId: "5" }),
    node("6", "StaticText", "Shipped the new  release", { parentId: "3" }),
    node("7", "StaticText", long, { parentId: "3" }),
    node("9", "article", "", { parentId: "1", childIds: ["90"] }),
    node("90", "StaticText", "A later post", { parentId: "9" }),
  ];
  const post = firstPost(nodes);
  assert.equal(post.author, "Jane Doe");
  assert.ok(post.text.startsWith("Shipped the new release word"), post.text);
  assert.equal(post.text.length, 300);
  assert.ok(!post.text.includes("hidden") && !post.text.includes("later"), post.text);
  assert.equal(firstPost([node("1", "RootWebArea", "x", { childIds: ["2"] }), node("2", "heading", "No feed", { parentId: "1" })]), null);
  assert.deepEqual(firstPost([node("1", "RootWebArea", "x", { childIds: ["2"] }), node("2", "article", "", { parentId: "1" })]), { author: null, text: null });
});

test("a sign-in page reads as signed out, a feed does not", () => {
  for (const out of ["https://www.linkedin.com/login", "https://www.linkedin.com/authwall?trk=x", "https://www.linkedin.com/checkpoint/lg/login", "https://www.instagram.com/accounts/login/?next=%2F", "https://www.linkedin.com/uas/login"]) {
    assert.equal(signedOut(out), true, out);
  }
  for (const feed of ["https://www.linkedin.com/feed/", "https://www.instagram.com/", "https://www.instagram.com/loginhelp_fan/"]) {
    assert.equal(signedOut(feed), false, feed);
  }
});

test("the check only reads: clicking, typing, scripts, cookies and closing the browser are refused before they are sent", () => {
  for (const ok of ["Target.createTarget", "Target.attachToTarget", "Target.getTargetInfo", "Target.closeTarget", "Page.enable", "Page.navigate", "Page.captureScreenshot", "Accessibility.getFullAXTree"]) {
    assert.doesNotThrow(() => guard(ok), ok);
  }
  for (const no of ["Input.dispatchMouseEvent", "Input.insertText", "Browser.close", "Runtime.evaluate", "Network.getCookies", "Storage.getCookies", "Target.getTargets", "DOM.setAttributeValue"]) {
    assert.throws(() => guard(no), /not a read/, no);
  }
});

const run = (args) =>
  new Promise((resolve) => {
    const child = spawn(process.execPath, [SCRIPT, ...args], { stdio: ["ignore", "pipe", "pipe"], windowsHide: true });
    let out = "";
    child.stdout.on("data", (d) => (out += d));
    child.stderr.on("data", (d) => (out += d));
    child.on("close", (code) => resolve({ code, out }));
  });

test("with no port file the check says remote debugging is off, opens nothing for a folder that is not the person's, and fails", async () => {
  const dir = temp("off");
  try {
    const r = await run(["--user-data", dir, "--out", path.join(dir, "shots")]);
    assert.equal(r.code, 2, r.out);
    assert.match(r.out, /Remote debugging is off/);
    assert.doesNotMatch(r.out, /Opened chrome:\/\//, "a test folder never opens the person's browser");
    assert.equal(fs.existsSync(path.join(dir, "shots")), false, "nothing was written");
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

/** A Chrome, Edge or Chromium on this machine, or null. */
function findChrome() {
  const env = process.env;
  if (env.SEQ_CHROME) return env.SEQ_CHROME;
  const candidates =
    process.platform === "darwin"
      ? [
          "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
          "/Applications/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing",
          "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
          "/Applications/Chromium.app/Contents/MacOS/Chromium",
        ]
      : process.platform === "win32"
        ? [env.ProgramFiles, env["ProgramFiles(x86)"], env.LOCALAPPDATA]
            .filter(Boolean)
            .flatMap((d) => [path.join(d, "Google/Chrome/Application/chrome.exe"), path.join(d, "Microsoft/Edge/Application/msedge.exe")])
        : (env.PATH || "")
            .split(":")
            .filter(Boolean)
            .flatMap((d) => ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "microsoft-edge"].map((b) => path.join(d, b)));
  return candidates.find((p) => fs.existsSync(p)) ?? null;
}

/** How long a browser that is still running may take to listen. A failed run waited 20 s with nothing to say whether
 * its browser was slow or gone; a passing one takes 9 to 11 s for the whole test on the same runner. */
const LISTEN_MS = 60_000;

/** The port file browser `child` writes into `dir` once it listens: `{ found, after }` (ms). Otherwise `{ why }`, with its
 * exit code and what it printed: at once when it exits, and after `ms` while it runs. */
async function waitForPortFile(dir, child, ms = LISTEN_MS) {
  const start = Date.now();
  const gone = () => child.failed || child.exitCode !== null || child.signalCode !== null;
  for (;;) {
    try {
      const found = parsePortFile(fs.readFileSync(path.join(dir, "DevToolsActivePort"), "utf8"));
      if (found) return { found, after: Date.now() - start };
    } catch {}
    const waited = Date.now() - start;
    if (gone() || waited >= ms) {
      if (child.failed) return { why: `the browser could not start: ${child.failed.message}` };
      if (gone()) await Promise.race([child.printedAll, new Promise((r) => setTimeout(r, 500))]);
      const state = gone() ? `exited with code ${child.exitCode} (signal ${child.signalCode})` : "is still running";
      return { why: `the browser ${state} after ${waited} ms and never listened; it printed:\n${child.printed.trim() || "(nothing)"}` };
    }
    await new Promise((r) => setTimeout(r, 100));
  }
}

/** Starts a browser as the leader of its own process group (outside Windows), so teardown can stop its helpers too. The
 * last 4 KB it prints on stderr are kept, so one that never listens says why; one that cannot start at all (no such
 * file) keeps the spawn's error instead of throwing it. */
function launch(bin, args) {
  const child = spawn(bin, args, { stdio: ["ignore", "ignore", "pipe"], windowsHide: true, detached: process.platform !== "win32" });
  child.printed = "";
  child.failed = null;
  child.on("error", (e) => (child.failed = e));
  child.stderr.on("data", (d) => (child.printed = (child.printed + d).slice(-4096)));
  child.printedAll = new Promise((r) => child.stderr.once("close", r));
  return child;
}

/** Stops a launched browser and every helper it started, and returns once none is left. Train 78 hit ENOTEMPTY on the
 * profile's Default folder: Chrome's helpers outlived the main process and kept writing into it. */
async function stopTree(child) {
  if (child.failed) return;
  const exited = new Promise((r) => (child.exitCode !== null || child.signalCode !== null ? r() : child.once("exit", r)));
  if (process.platform === "win32") {
    child.kill();
    await exited;
    return;
  }
  try {
    process.kill(-child.pid, "SIGKILL");
  } catch {}
  await exited;
  for (let i = 0; i < 200; i++) {
    try {
      process.kill(-child.pid, 0);
    } catch {
      return;
    }
    await new Promise((r) => setTimeout(r, 50));
  }
}

test("teardown stops a browser's helpers too, so nothing writes into its folder after it is removed", { skip: process.platform === "win32" && "Windows stops only the main process here" }, async () => {
  const profile = temp("helper-profile");
  const pidFile = path.join(temp("helper-pid"), "pid");
  // A stand-in browser: a main process that starts a helper, and the helper keeps writing into the profile.
  const helper = `const fs=require("fs"),p=require("path");let i=0;setInterval(()=>{try{fs.mkdirSync(process.argv[1],{recursive:true});fs.writeFileSync(p.join(process.argv[1],"w"+(i++%5)),"x")}catch{}},10);`;
  const main = `const c=require("child_process").spawn(process.execPath,["-e",${JSON.stringify(helper)},process.argv[1]],{stdio:"ignore"});require("fs").writeFileSync(process.argv[2],String(c.pid));setInterval(()=>{},1000);`;
  const child = launch(process.execPath, ["-e", main, profile, pidFile]);
  for (let i = 0; i < 100 && !(fs.existsSync(pidFile) && fs.readdirSync(profile).length > 0); i++) await new Promise((r) => setTimeout(r, 50));
  const helperPid = Number(fs.readFileSync(pidFile, "utf8"));
  assert.ok(helperPid > 0, "the helper started");
  await stopTree(child);
  try {
    // A killed helper can answer for a moment while the system reaps it (train 79's lanes saw that under load), so the
    // check waits up to 2 s; a helper that was never stopped still answers then.
    const answers = () => {
      try {
        process.kill(helperPid, 0);
        return true;
      } catch {
        return false;
      }
    };
    for (let i = 0; i < 40 && answers(); i++) await new Promise((r) => setTimeout(r, 50));
    assert.throws(() => process.kill(helperPid, 0), { code: "ESRCH" }, "the helper stops with the browser");
    fs.rmSync(profile, { recursive: true, force: true });
    await new Promise((r) => setTimeout(r, 200));
    assert.ok(!fs.existsSync(profile), "nothing writes into the removed profile");
  } finally {
    try { process.kill(helperPid, "SIGKILL"); } catch {}
    fs.rmSync(profile, { recursive: true, force: true });
    fs.rmSync(path.dirname(pidFile), { recursive: true, force: true });
  }
});

test("a browser that exits before it listens fails the wait at once with its exit code and what it printed; one that runs and never listens still fails", { timeout: 30_000 }, async () => {
  const dir = temp("no-port");
  try {
    const gone = launch(process.execPath, ["-e", "process.stderr.write('stub: no usable sandbox\\n'); process.exit(3)"]);
    const start = Date.now();
    const r = await waitForPortFile(dir, gone);
    assert.ok(Date.now() - start < 5_000, `the wait ended when the browser did, not ${Date.now() - start} ms later`);
    assert.ok(!r?.found, "nothing listened");
    assert.match(r?.why ?? "", /exited with code 3/);
    assert.match(r.why, /stub: no usable sandbox/);

    const stuck = launch(process.execPath, ["-e", "process.stderr.write('stub: still starting\\n'); setInterval(() => {}, 1000)"]);
    try {
      const r2 = await waitForPortFile(dir, stuck, 1_000);
      assert.ok(!r2?.found, "nothing listened");
      assert.match(r2?.why ?? "", /still running/);
      assert.match(r2.why, /stub: still starting/);
    } finally {
      await stopTree(stuck);
    }
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("a browser that cannot start (a SEQ_CHROME that does not exist) fails the wait at once and says why", { timeout: 30_000 }, async () => {
  const dir = temp("no-binary");
  try {
    const missing = path.join(dir, "no-such-chrome");
    const child = launch(missing, ["--headless=new"]);
    const start = Date.now();
    const r = await waitForPortFile(dir, child, 10_000);
    assert.ok(Date.now() - start < 5_000, `the wait ended when the spawn failed, not ${Date.now() - start} ms later`);
    assert.ok(!r?.found, "nothing listened");
    assert.match(r?.why ?? "", /could not start/);
    assert.match(r.why, /ENOENT/);
    await stopTree(child);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("on a throwaway Chrome the check opens its own tabs, reads each title and heading, shoots each, and closes only its own", { timeout: 90_000 }, async (t) => {
  const chromeBin = findChrome();
  if (!chromeBin) {
    // Like the Rust real-browser tests: a machine with no browser has nothing to attach to, and says so.
    t.diagnostic("no Chrome, Edge or Chromium on this machine: nothing to attach to");
    return;
  }
  const home = temp("home");
  const pages = temp("pages");
  const out = path.join(pages, "shots");
  const page = (name, title, heading) => {
    const p = path.join(pages, `${name}.html`);
    fs.writeFileSync(p, `<!doctype html><title>${title}</title><body><nav><h2 hidden>Not seen</h2></nav><main><h1>${heading}</h1><article><a href="#">${name} author</a><p>${name} post text</p></article></main>`);
    return `file:///${p.replace(/\\/g, "/").replace(/^\//, "")}`;
  };
  const a = page("first", "First page", "First heading");
  const b = page("second", "Second page", "Second heading");
  const args = [`--user-data-dir=${home}`, "--headless=new", "--no-first-run", "--no-default-browser-check", "--remote-debugging-port=0", "about:blank"];
  if (process.platform === "darwin") args.splice(1, 0, "--use-mock-keychain");
  const chrome = launch(chromeBin, args);
  let watcher;
  try {
    const { found, after: listened, why } = await waitForPortFile(home, chrome);
    assert.ok(found, `the throwaway Chrome listens: ${why}`);
    t.diagnostic(`the throwaway Chrome listened after ${listened} ms`);
    watcher = await connect(found.port, found.path, { allow: ["Target.getTargets"] });
    const pagesNow = async () => (await watcher.call("Target.getTargets")).targetInfos.filter((i) => i.type === "page").map((i) => i.targetId).sort();
    const before = await pagesNow();
    assert.equal(before.length, 1, "the browser's own tab");

    const r = await run(["--user-data", home, "--out", out, "--url", `first=${a}`, "--url", `second=${b}`]);
    assert.equal(r.code, 0, r.out);
    for (const s of ["First page", "First heading", "first author", "first post text", "Second page", "Second heading", "second author", "second post text", "PASS: all 2 sites"]) assert.ok(r.out.includes(s), `${s} in:\n${r.out}`);
    assert.ok(!r.out.includes("Not seen"), "a hidden heading is not the first heading");
    for (const name of ["first", "second"]) {
      const png = fs.readFileSync(path.join(out, `${name}.png`));
      assert.deepEqual([...png.subarray(0, 4)], [0x89, 0x50, 0x4e, 0x47], `${name}.png is a PNG`);
    }
    let after = await pagesNow();
    for (let i = 0; i < 50 && after.join() !== before.join(); i++) {
      await new Promise((r) => setTimeout(r, 100));
      after = await pagesNow();
    }
    assert.deepEqual(after, before, "only the check's own tabs closed, and the browser is still running");
  } finally {
    watcher?.close();
    await stopTree(chrome);
    // Async: Node 24's native rmSync ignores maxRetries and throws EPERM at once while Chrome's helpers still hold the profile.
    await fs.promises.rm(home, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
    fs.rmSync(pages, { recursive: true, force: true });
  }
});
