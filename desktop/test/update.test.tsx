import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { register } from "node:module";
import { renderToStaticMarkup } from "react-dom/server";
import { execSync, spawn, spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, renameSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { delimiter, dirname, join } from "node:path";
import type { ConnectMachine, UpdateOffer } from "../src/api";
import type { Step } from "../src/update";
import type { Fleet } from "../src/update_sheet";

register(
  "data:text/javascript," +
    encodeURIComponent(
      'export async function load(url, context, next) { if (/\\.(css|svg|png)(\\?.*)?$/.test(url)) return { format: "module", source: "export default \'\'", shortCircuit: true }; return next(url, context); }',
    ),
);
const g = globalThis as any;
g.window = g;
g.matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
g.nova = { call: async () => null, listen: () => () => {}, openExternal: async () => {} };

const updater = createRequire(import.meta.url)("../updater.cjs");
const ui = { ...(await import("../src/update")), ...(await import("../src/update_sheet")) };

// The engine's update_check answer: verified releases, newest first, each with its manifest's notes.
const checked = {
  refused: null,
  releases: [
    { version: "0.3.3", notes: "- **Fleet updates.** Every computer at once.\n- Faster start", url: "u", sha256: "a", size: 1 },
    { version: "0.3.2", notes: "Fixes a crash on resume. Tightens the rail.", url: "u", sha256: "b", size: 1 },
    { version: "0.3.1", notes: "", url: "u", sha256: "c", size: 1 },
    { version: "0.3.0", notes: "- The running one", url: "u", sha256: "d", size: 1 },
    { version: "0.2.3", notes: "- Older", url: "u", sha256: "e", size: 1 },
  ],
};

test("versions compare as three numbers, never as text", () => {
  assert.equal(updater.compare("0.10.0", "0.9.9"), 1);
  assert.equal(updater.compare("v0.3.0", "0.3.0"), 0);
  assert.equal(updater.compare("0.3.0", "0.3.1"), -1);
  assert.equal(updater.semver("0.3.3-rc.1"), null);
  assert.throws(() => updater.compare("latest", "0.3.0"));
  assert.equal(ui.newer("0.10.0", "0.9.0"), true);
  assert.equal(ui.newer("0.3.0", "0.3.0"), false);
  assert.equal(ui.newer(null, "0.3.0"), false);
});

test("a person three releases behind sees every skipped release's highlights, newest first", () => {
  const offer = updater.rollup(checked, "0.3.0");
  assert.equal(offer.current, "0.3.0");
  assert.equal(offer.latest, "0.3.3");
  // product-copy: begin
  assert.equal(offer.url, "https://github.com/naidx0/nova/releases/tag/v0.3.3");
  // product-copy: end
  assert.deepEqual(offer.releases.map((r: { version: string }) => r.version), ["0.3.3", "0.3.2", "0.3.1"]);
  assert.deepEqual(offer.releases[0].notes, ["Fleet updates", "Faster start"]);
  assert.deepEqual(offer.releases[1].notes, ["Fixes a crash on resume", "Tightens the rail"]);
  assert.deepEqual(offer.releases[2].notes, []);
  assert.equal(offer.release.version, "0.3.3", "the newest is what installs");
  // Order of the feed does not matter, and nothing is offered at or above the newest.
  assert.equal(updater.rollup({ releases: [...checked.releases].reverse() }, "0.3.0").latest, "0.3.3");
  assert.equal(updater.rollup(checked, "0.3.3"), null);
  assert.equal(updater.rollup(checked, "0.4.0"), null);
});

test("a refused feed offers nothing, whatever it lists", () => {
  assert.equal(updater.rollup({ ...checked, refused: "found an update it could not verify" }, "0.3.0"), null);
  assert.equal(updater.rollup(null, "0.3.0"), null);
  assert.equal(updater.rollup(checked, "not a version"), null);
});

test("highlights stay short: a bold lead, else the first sentence, cut at 120 characters", () => {
  assert.deepEqual(updater.notes("- **Lead.** body text\n* plain bullet. second sentence"), ["Lead", "plain bullet"]);
  const long = updater.notes("- " + "word ".repeat(60))[0];
  assert.ok(long.length <= 120 && long.endsWith("…"));
  assert.equal(updater.notes(Array(10).fill("- item").join("\n")).length, 6);
});

// The files update.rs leaves after a verified download (update_download): the archive, its manifest and signature,
// nothing unpacked. update_unpack verifies them again and unpacks them afresh into `<tree>/install`.
// product-copy: begin
const KEPT = ["nova.json", "nova.json.sig", "release.zip"];
/** The bundle name a Mac release unpacks to, which the swap moves in. */
const MAC_BUNDLE = "Nova.app";
// product-copy: end
const WINDOWS_APP = ["sequence.exe", "seqd.exe", "seq-bridge.exe", "resources/app/main.cjs"];
function world() {
  return mkdtempSync(join(tmpdir(), "update-test-"));
}
function put(root: string, files: string[], text = "x") {
  for (const f of files) {
    mkdirSync(dirname(join(root, f)), { recursive: true });
    writeFileSync(join(root, f), text);
  }
}

function deps(over: Record<string, unknown> = {}, unpacked = WINDOWS_APP) {
  const did: string[] = [];
  const data = world();
  return {
    did,
    data,
    args: {
      found: updater.rollup(checked, "0.3.0"),
      resume: { thread: "42", page: "Thread" },
      platform: "win32",
      packaged: true,
      pid: 4242,
      execPath: "C:\\Users\\a\\AppData\\Local\\Programs\\Example\\sequence.exe",
      request: async (method: string, params: { release?: { version: string }; path?: string; version?: string }) => {
        if (method === "update_download") {
          did.push(method + " " + params.release!.version);
          const tree = join(data, "updates", params.release!.version, "1");
          put(tree, KEPT);
          return tree;
        }
        did.push(method + " " + params.version);
        const into = join(params.path!, "install");
        put(into, unpacked);
        return into;
      },
      exists: existsSync,
      saveResume: (s: unknown) => did.push("resume " + JSON.stringify(s)),
      launch: (plan: { command: string; args: string[] }) => did.push("launch " + plan.command),
      quit: () => did.push("quit"),
      ...over,
    },
  };
}

test("a download whose SHA-256 does not match is refused before anything is touched", async () => {
  // The engine checks size and SHA-256 against the signed manifest (update.rs, a_bad_checksum_or_size_is_refused_and_not_kept).
  const { did, args } = deps({
    request: async () => {
      throw Error("The download's checksum does not match the release. It was not kept.");
    },
  });
  await assert.rejects(updater.install(args), /checksum does not match/);
  assert.deepEqual(did, [], "no thread saved, no swap started, no quit");
});

test("the kept download is never swapped in: it is verified again and unpacked first", async () => {
  const { did, args, data } = deps();
  assert.deepEqual(await updater.install(args), { version: "0.3.3" });
  const kept = join(data, "updates", "0.3.3", "1");
  assert.deepEqual(readdirSync(kept).filter((f) => f !== "install").sort(), KEPT);
  assert.notDeepEqual(updater.missing("win32", kept, existsSync), [], "the kept tree holds no app to swap in");
  assert.deepEqual(updater.missing("win32", join(kept, "install"), existsSync), []);
  assert.deepEqual(did.slice(0, 2), ["update_download 0.3.3", "update_unpack 0.3.3"]);
  // An archive that does not verify again at unpack time is never swapped.
  const refused = deps({});
  const download = refused.args.request;
  refused.args.request = async (method: string, params: any) => {
    if (method === "update_unpack") throw Error("The downloaded update did not verify, so it was not installed.");
    return download(method, params);
  };
  await assert.rejects(updater.install(refused.args), /did not verify/);
  assert.deepEqual(refused.did, ["update_download 0.3.3"], "no thread saved, no swap, no quit");
});

test("an incomplete unpack, a source run, or nothing to install never swaps", async () => {
  const partial = deps({}, WINDOWS_APP.filter((f) => f !== "seq-bridge.exe"));
  await assert.rejects(updater.install(partial.args), /not a whole/);
  assert.deepEqual(partial.did, ["update_download 0.3.3", "update_unpack 0.3.3"]);
  const source = deps({ packaged: false });
  await assert.rejects(updater.install(source.args), /source run/);
  assert.deepEqual(source.did, ["update_download 0.3.3", "update_unpack 0.3.3"]);
  const none = deps({ found: undefined });
  await assert.rejects(updater.install(none.args), /up to date/);
  assert.deepEqual(none.did, []);
  const linux = deps({ platform: "linux" });
  await assert.rejects(updater.install(linux.args));
  assert.deepEqual(linux.did, ["update_download 0.3.3", "update_unpack 0.3.3"]);
});

test("a verified update saves the open thread, starts the swap, then quits", async () => {
  const { did, args } = deps();
  assert.deepEqual(await updater.install(args), { version: "0.3.3" });
  assert.deepEqual(did, [
    "update_download 0.3.3",
    "update_unpack 0.3.3",
    'resume {"thread":"42","page":"Thread"}',
    "launch powershell.exe",
    "quit",
  ]);
});

test("a swap that cannot start leaves the app open", async () => {
  const failing = deps({
    launch: async () => {
      throw Error("spawn powershell.exe ENOENT");
    },
  });
  await assert.rejects(updater.install(failing.args), /could not start/);
  assert.equal(failing.did.includes("quit"), false, "the app stays open: nothing would bring it back");
  // The real start: a program that cannot run rejects (never an error event nobody hears), one that runs resolves.
  await assert.rejects(updater.start({ command: join(world(), "missing.exe"), args: [] }));
  await updater.start({ command: process.execPath, args: ["-e", "0"] });
});

test("the swap's paths stay data, never script", () => {
  const win = updater.swap("win32", { pid: 7, staged: "C:\\d\\it's", root: "C:\\Example" });
  const script = win.args.at(-1);
  assert.match(script, /Wait-Process -Id 7 /);
  assert.match(script, /\$staged = 'C:\\d\\it''s'/, "a quote in a path is escaped");
  const mac = updater.swap("darwin", { pid: 9, staged: "/d/$(x)", root: "/Applications/Example.app" });
  assert.equal(mac.command, "/bin/sh");
  assert.deepEqual(mac.args.slice(3), ["9", "/d/$(x)", "/Applications/Example.app", "150"], "paths are arguments");
  assert.ok(!mac.args[1].includes("/d/"));
  assert.equal(updater.installRoot("darwin", "/Applications/Example.app/Contents/MacOS/sequence"), "/Applications/Example.app");
  assert.equal(updater.installRoot("win32", "C:\\Example\\sequence.exe"), "C:\\Example");
  assert.throws(() => updater.swap("linux", { pid: 1, staged: "a", root: "b" }));
});

// The swaps run for real on a throwaway install: PowerShell's on Windows, the shell's wherever `sh` runs.
const dead = () => {
  const p = spawnSync(process.execPath, ["-e", "0"]);
  return p.pid!;
};
const read = (f: string) => (existsSync(f) ? readFileSync(f, "utf8") : null);
const onWindows = process.platform === "win32";
const hasSh = spawnSync("sh", ["-c", "exit 0"]).status === 0;

/** A Windows install under `root` that says `tag`, with a harmless program as its sequence.exe. */
function windowsInstall(root: string, tag: string, extra: string[] = []) {
  put(root, ["seqd.exe", "seq-bridge.exe", "resources/app/main.cjs", ...extra]);
  copyFileSync(join(process.env.SystemRoot ?? "C:\\Windows", "System32", "hostname.exe"), join(root, "sequence.exe"));
  writeFileSync(join(root, "version.txt"), tag);
}
function runWindows(plan: { command: string; args: string[] }) {
  return spawnSync(plan.command, plan.args, { windowsHide: true, encoding: "utf8" });
}

test("Windows: the new install goes in whole and the old one is removed after", { skip: !onWindows && "PowerShell swap" }, () => {
  const w = world(), root = join(w, "Example"), staged = join(w, "install");
  windowsInstall(root, "old", ["stale.txt"]);
  windowsInstall(staged, "new");
  const run = runWindows(updater.swap("win32", { pid: dead(), staged, root, wait: 1, hidden: true }));
  assert.equal(run.status, 0, run.stderr);
  assert.equal(read(join(root, "version.txt")), "new");
  assert.match(run.stdout, /opened/, "the new install opens");
  assert.equal(existsSync(join(root, "stale.txt")), false, "the old install's files do not linger");
  assert.equal(existsSync(root + ".old"), false);
});

test("Windows: a copy that fails puts the old install back whole", { skip: !onWindows && "PowerShell swap" }, () => {
  for (const staged of ["missing", "no-app"]) {
    const w = world(), root = join(w, "Example"), from = join(w, staged);
    windowsInstall(root, "old");
    if (staged === "no-app") put(from, ["seqd.exe"]);
    const run = runWindows(updater.swap("win32", { pid: dead(), staged: from, root, wait: 1, hidden: true }));
    assert.notEqual(run.status, 0, staged);
    assert.doesNotMatch(run.stdout, /opened/, staged + ": nothing opens after a rollback");
    assert.equal(read(join(root, "version.txt")), "old", staged);
    assert.equal(existsSync(join(root, "seqd.exe")), true, staged);
    assert.equal(existsSync(root + ".old"), false, staged);
  }
});

test("Windows: the swap reads the install by its long path, as running processes report theirs", { skip: !onWindows && "PowerShell swap" }, (t) => {
  const root = join(world(), "Example Install Folder");
  put(root, ["sequence.exe"]);
  const long = realpathSync.native(root);
  const short = execSync(`cmd /c for %I in ("${root}") do @echo %~sI`, { encoding: "utf8" }).trim();
  if (short === long) return t.skip("no 8.3 names on this volume");
  const script = updater.swap("win32", { pid: 1, staged: "C:\\x", root: short }).args.at(-1);
  assert.ok(script.includes(long), script);
  assert.ok(!script.includes(short), "the short name never reaches the comparison");
});

test("Windows: the app itself still running leaves the install untouched, wherever it runs from", { skip: !onWindows && "PowerShell swap" }, () => {
  const w = world(), root = join(w, "Example"), staged = join(w, "install");
  windowsInstall(root, "old");
  windowsInstall(staged, "new");
  // Running from outside the install, so only the app's own pid says it has not quit.
  const live = spawn(process.execPath, ["-e", "setTimeout(() => {}, 60000)"], { windowsHide: true, stdio: "ignore" });
  try {
    const run = runWindows(updater.swap("win32", { pid: live.pid, staged, root, wait: 1, hidden: true }));
    assert.equal(live.exitCode, null, "the app was running for the whole swap");
    assert.notEqual(run.status, 0, run.stdout + run.stderr);
    assert.doesNotMatch(run.stdout, /opened/);
    assert.equal(read(join(root, "version.txt")), "old");
  } finally {
    live.kill();
  }
});

test("Windows: an app still running after the wait leaves the install untouched", { skip: !onWindows && "PowerShell swap" }, () => {
  const w = world(), root = join(w, "Example"), staged = join(w, "install");
  windowsInstall(root, "old");
  windowsInstall(staged, "new");
  // A process named sequence.exe running from the install, as the app would be. Node runs from any folder; a system
  // tool copied out of System32 may not.
  copyFileSync(process.execPath, join(root, "sequence.exe"));
  const live = spawn(join(root, "sequence.exe"), ["-e", "setTimeout(() => {}, 60000)"], { windowsHide: true, stdio: "ignore" });
  try {
    // The app's pid and the engine pair share one deadline: the whole wait is `wait` seconds, not twice that.
    const started = Date.now();
    const run = runWindows(updater.swap("win32", { pid: live.pid, staged, root, wait: 4, hidden: true }));
    assert.ok(Date.now() - started < 7500, `waited ${Date.now() - started} ms`);
    assert.equal(live.exitCode, null, "the stand-in app was running for the whole swap");
    assert.notEqual(run.status, 0, run.stdout + run.stderr);
    assert.doesNotMatch(run.stdout, /opened/);
    assert.equal(read(join(root, "version.txt")), "old");
    assert.equal(existsSync(root + ".old"), false);
  } finally {
    live.kill();
  }
});

test("Windows: the swap goes in when the app was started from its own folder, as its Start menu shortcut starts it", { skip: !onWindows && "PowerShell swap" }, () => {
  const w = world(), root = join(w, "Example"), staged = join(w, "install");
  windowsInstall(root, "old", ["stale.txt"]);
  windowsInstall(staged, "new");
  // The shortcut starts the app in its install folder, and the swap the app starts inherits that working folder.
  const plan = updater.swap("win32", { pid: dead(), staged, root, wait: 2, hidden: true });
  const run = spawnSync(plan.command, plan.args, { windowsHide: true, encoding: "utf8", cwd: root });
  assert.equal(run.status, 0, run.stderr);
  assert.equal(read(join(root, "version.txt")), "new", "the new install went in");
  assert.match(run.stdout, /opened/);
  assert.equal(existsSync(join(root, "stale.txt")), false);
  assert.equal(existsSync(root + ".old"), false);
});

function swapComplete(root: string) {
  // The install can move between an existence check and the read.
  let version: string;
  try {
    version = readFileSync(join(root, "version.txt"), "utf8");
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return false;
    throw error;
  }
  return version === "new" && !existsSync(root + ".old");
}

test("the Windows swap poll waits through the rename and for cleanup, and reports other read errors", () => {
  const w = realpathSync(world()), root = join(w, "Example");
  put(root, ["version.txt"], "old");
  assert.equal(swapComplete(root), false);
  renameSync(root, root + ".old");
  assert.equal(swapComplete(root), false);
  put(root, ["version.txt"], "new");
  assert.equal(swapComplete(root), false);
  renameSync(root + ".old", join(w, "removed"));
  assert.equal(swapComplete(root), true);
  mkdirSync(join(w, "broken", "version.txt"), { recursive: true });
  assert.throws(() => swapComplete(join(w, "broken")), { code: "EISDIR" });
});

test("Windows: the swap the app starts runs after the app has quit, and opens the new install", { skip: !onWindows && "PowerShell swap" }, async () => {
  const w = world(), root = join(w, "Example"), staged = join(w, "install");
  windowsInstall(root, "old");
  windowsInstall(staged, "new");
  // The app as it updates: it runs in its install folder, starts the swap the way main.cjs does, then quits.
  const app = spawnSync(process.execPath, ["-e", [
    `const updater = require(${JSON.stringify(createRequire(import.meta.url).resolve("../updater.cjs"))});`,
    `const plan = updater.swap("win32", { pid: process.pid, staged: ${JSON.stringify(staged)}, root: ${JSON.stringify(root)}, wait: 10, hidden: true });`,
    "updater.start(plan).then(() => process.exit(0), (err) => { console.error(err.message); process.exit(2); });",
  ].join("\n")], { cwd: root, encoding: "utf8", windowsHide: true });
  assert.equal(app.status, 0, app.stderr);
  const until = Date.now() + 20000;
  while (Date.now() < until && !swapComplete(root))
    await new Promise((r) => setTimeout(r, 200));
  assert.equal(read(join(root, "version.txt")), "new", "the swap ran once the app was gone");
  assert.equal(existsSync(root + ".old"), false);
});

test("Windows: a hold on the install that ends within the wait is waited out", { skip: !onWindows && "PowerShell swap" }, () => {
  const w = world(), root = join(w, "Example"), staged = join(w, "install");
  windowsInstall(root, "old");
  windowsInstall(staged, "new");
  // Another program working in the install for a moment: its working folder keeps the folder from moving.
  const held = spawn(process.execPath, ["-e", "setTimeout(() => {}, 3000)"], { cwd: root, windowsHide: true, stdio: "ignore" });
  try {
    const run = runWindows(updater.swap("win32", { pid: dead(), staged, root, wait: 15, hidden: true }));
    assert.equal(run.status, 0, run.stderr);
    assert.equal(read(join(root, "version.txt")), "new");
    assert.match(run.stdout, /opened/);
    assert.equal(existsSync(root + ".old"), false);
  } finally {
    held.kill();
  }
});

test("Windows: the installer's bin folder, seqd on the PATH, is kept across the swap", { skip: !onWindows && "PowerShell swap" }, () => {
  const w = world(), root = join(w, "Example"), staged = join(w, "install");
  windowsInstall(root, "old", ["bin/seqd.cmd", "stale.txt"]);
  windowsInstall(staged, "new");
  const run = runWindows(updater.swap("win32", { pid: dead(), staged, root, wait: 1, hidden: true }));
  assert.equal(run.status, 0, run.stderr);
  assert.equal(read(join(root, "version.txt")), "new");
  assert.equal(existsSync(join(root, "bin", "seqd.cmd")), true, "seqd stays on the PATH");
  assert.equal(existsSync(join(root, "stale.txt")), false, "nothing else of the old install lingers");
  assert.equal(existsSync(root + ".old"), false);
});

test("Windows: a release that ships its own bin folder keeps it, not the old one", { skip: !onWindows && "PowerShell swap" }, () => {
  const w = world(), root = join(w, "Example"), staged = join(w, "install");
  windowsInstall(root, "old", ["bin/old-only.txt"]);
  writeFileSync(join(root, "bin", "seqd.cmd"), "old");
  windowsInstall(staged, "new");
  put(staged, ["bin/seqd.cmd"], "new");
  const run = runWindows(updater.swap("win32", { pid: dead(), staged, root, wait: 1, hidden: true }));
  assert.equal(run.status, 0, run.stderr);
  assert.equal(read(join(root, "bin", "seqd.cmd")), "new", "the release's own bin goes in");
  assert.equal(existsSync(join(root, "bin", "old-only.txt")), false, "the old bin is not laid over it");
});

test("Windows: a hold on the install that outlasts the wait leaves it untouched and opens it again", { skip: !onWindows && "PowerShell swap" }, () => {
  const w = world(), root = join(w, "Example"), staged = join(w, "install");
  windowsInstall(root, "old");
  windowsInstall(staged, "new");
  const held = spawn(process.execPath, ["-e", "setTimeout(() => {}, 30000)"], { cwd: root, windowsHide: true, stdio: "ignore" });
  try {
    const started = Date.now();
    const run = runWindows(updater.swap("win32", { pid: dead(), staged, root, wait: 2, hidden: true }));
    assert.ok(Date.now() - started < 8000, `waited ${Date.now() - started} ms`);
    assert.notEqual(run.status, 0, run.stdout + run.stderr);
    assert.equal(read(join(root, "version.txt")), "old", "the install was not touched");
    assert.match(run.stdout, /opened/, "the old version opens again");
    assert.equal(existsSync(root + ".old"), false);
  } finally {
    held.kill();
  }
});

test("Windows: the reopened app starts in the home folder, off the install and out of the system folder", { skip: !onWindows && "PowerShell swap" }, async () => {
  const w = world(), root = join(w, "Example"), staged = join(w, "install");
  windowsInstall(root, "old");
  windowsInstall(staged, "new");
  // The new install's app is a stand-in that writes the folder it started in, then quits.
  copyFileSync(process.execPath, join(staged, "sequence.exe"));
  const record = join(w, "record.cjs"), startedIn = join(w, "started-in.txt");
  writeFileSync(record, "require('fs').writeFileSync(process.env.STARTED_IN, process.cwd()); process.exit(0);");
  const plan = updater.swap("win32", { pid: dead(), staged, root, wait: 2, hidden: true });
  const env = { ...process.env, NODE_OPTIONS: "--require " + JSON.stringify(record.replace(/\\/g, "/")), STARTED_IN: startedIn };
  const run = spawnSync(plan.command, plan.args, { windowsHide: true, encoding: "utf8", cwd: root, env });
  assert.equal(run.status, 0, run.stderr);
  const until = Date.now() + 15000;
  while (Date.now() < until && !read(startedIn)) await new Promise((r) => setTimeout(r, 100));
  assert.equal(read(startedIn)?.toLowerCase(), homedir().toLowerCase());
});

// Characters PowerShell reads as syntax: the curly quotes it takes for a single quote, a variable, its escape character,
// a statement end, a call and spaces.
const AWKWARD = "Ex\u2019 \u2018\u201A\u201B $a `b; c & d";

test("Windows: an install path PowerShell would read as syntax stays data in the swap", { skip: !onWindows && "PowerShell swap" }, () => {
  const w = join(world(), AWKWARD), root = join(w, "Example"), staged = join(w, "install");
  windowsInstall(root, "old");
  windowsInstall(staged, "new");
  const run = runWindows(updater.swap("win32", { pid: dead(), staged, root, wait: 2, hidden: true }));
  assert.equal(run.status, 0, run.stderr);
  assert.equal(read(join(root, "version.txt")), "new");
  assert.match(run.stdout, /opened/);
  assert.equal(existsSync(root + ".old"), false);
});

test("start hands over a program and its arguments whole, whatever their characters", async () => {
  const dir = join(world(), AWKWARD);
  mkdirSync(dir);
  const program = join(dir, onWindows ? "stand-in.exe" : "stand-in");
  copyFileSync(process.execPath, program);
  const out = join(dir, "argument.txt"), arg = AWKWARD + " '\"x\\";
  await updater.start({ command: program, args: ["-e", "require('fs').writeFileSync(process.argv[1], process.argv[2])", out, arg] });
  const until = Date.now() + 15000;
  while (Date.now() < until && !read(out)) await new Promise((r) => setTimeout(r, 100));
  assert.equal(read(out), arg);
});

/** A Mac-shaped install: a bundle folder saying `tag`. */
function bundle(root: string, tag: string) {
  put(root, ["Contents/MacOS/sequence"], tag);
}
function runSh(plan: { args: string[] }, opened: string) {
  // A stand-in `open` that records what it was asked to open, and an `xattr` that records what it was asked to clear.
  const bin = world();
  writeFileSync(join(bin, "open"), '#!/bin/sh\nprintf "%s" "$1" > "' + opened.replace(/\\/g, "/") + '"\n', { mode: 0o755 });
  writeFileSync(join(bin, "xattr"), '#!/bin/sh\nprintf "%s|" "$@" > "' + opened.replace(/\\/g, "/") + '.xattr"\n', { mode: 0o755 });
  return spawnSync("sh", plan.args, {
    encoding: "utf8",
    env: { ...process.env, PATH: bin + delimiter + process.env.PATH },
  });
}

test("macOS: the new bundle goes in, then the old one goes", { skip: !hasSh && "sh" }, () => {
  const w = world(), root = join(w, "Example.app"), staged = join(w, "install"), opened = join(w, "opened");
  bundle(root, "old");
  bundle(join(staged, MAC_BUNDLE), "new");
  const run = runSh(updater.swap("darwin", { pid: dead(), staged, root, wait: 1 }), opened);
  assert.equal(run.status, 0, run.stderr);
  assert.equal(read(join(root, "Contents/MacOS/sequence")), "new");
  assert.equal(existsSync(root + ".old"), false);
  assert.ok(read(opened)?.endsWith("Example.app"), "the new app opens");
  // A downloaded update carries the quarantine flag: left on, Gatekeeper asked about the app again after every update.
  assert.ok(read(opened + ".xattr")?.match(/^-dr\|com\.apple\.quarantine\|.*Example\.app\|$/), "the moved-in app's quarantine is cleared");
});

test("macOS: a new bundle that cannot move in leaves the old one in place", { skip: !hasSh && "sh" }, () => {
  const w = world(), root = join(w, "Example.app"), staged = join(w, "install"), opened = join(w, "opened");
  bundle(root, "old");
  mkdirSync(staged);
  const run = runSh(updater.swap("darwin", { pid: dead(), staged, root, wait: 1 }), opened);
  assert.notEqual(run.status, 0);
  assert.equal(read(join(root, "Contents/MacOS/sequence")), "old");
  assert.equal(existsSync(root + ".old"), false);
  assert.ok(read(opened)?.endsWith("Example.app"), "the old app opens again");
});

test("macOS: an app still running after the wait leaves the bundle untouched", { skip: (onWindows || !hasSh) && "a POSIX pid" }, () => {
  const w = world(), root = join(w, "Example.app"), staged = join(w, "install"), opened = join(w, "opened");
  bundle(root, "old");
  bundle(join(staged, MAC_BUNDLE), "new");
  const run = runSh(updater.swap("darwin", { pid: process.pid, staged, root, wait: 1 }), opened);
  assert.notEqual(run.status, 0);
  assert.equal(read(join(root, "Contents/MacOS/sequence")), "old");
  assert.equal(existsSync(root + ".old"), false);
  assert.equal(read(opened), null, "the running app is not opened twice");
});

test("only a thread id and a page name come back after the restart", () => {
  assert.deepEqual(updater.resumeState({ thread: "12", page: "Thread", extra: "x" }), { thread: "12", page: "Thread" });
  assert.deepEqual(updater.resumeState({ thread: "../../x", page: "<script>" }), null);
  assert.equal(updater.resumeState(null), null);
});

const offer: UpdateOffer = updater.rollup(checked, "0.3.0");
const machine = (over: Partial<ConnectMachine>): ConnectMachine => ({
  key: "aa".repeat(32), name: "Studio", this: false, state: "Active", online: true,
  transport: "Relay", rtt_ms: 20, os: "macos", providers: [], ...over,
});

test("the rail shows the cloud button only when an update waits, titled with its version", () => {
  assert.equal(renderToStaticMarkup(<ui.UpdateRail offer={null} open={() => {}} expanded={false} />), "");
  const html = renderToStaticMarkup(<ui.UpdateRail offer={offer} open={() => {}} expanded={false} />);
  assert.match(html, /<button[^>]*class="updateRail"/);
  assert.match(html, /title="Update to v0\.3\.3"/);
  assert.match(html, /class="updateDot"/);
});

// The dot's halo pulsed as a box-shadow, which the compositor cannot run: the main thread repainted the rail every
// frame for as long as an update waited. It is a disc under the dot that only scales and fades, with the same reach
// (5px past the dot's edge) and the same --planw at its peak, on the same 2.4s glide.
test("the waiting dot's halo pulses on the compositor: a disc that scales and fades, never a painted shadow", () => {
  const css = readFileSync(new URL("../src/theme.css", import.meta.url), "utf8").replace(/\r\n/g, "\n");
  // The rule whose whole selector is `selector`, not the end of a list (the line before it does not end in a comma).
  const rule = (selector: string) => {
    const at = css.search(new RegExp("(?<!,)\\n" + selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") + " \\{\\n"));
    assert.ok(at >= 0, selector);
    return css.slice(at, css.indexOf("\n}", at));
  };
  const dot = rule(".rail .updateRail .updateDot");
  assert.match(dot, /\n  width: 6px;\n  height: 6px;/);
  assert.doesNotMatch(dot, /animation|box-shadow|background/, "the dot's own box paints nothing");
  const body = rule(".rail .updateRail .updateDot::after");
  assert.match(body, /\n  background: var\(--plan\);\n  box-shadow: 0 0 0 2px var\(--bg2\);/, "the dot and its ring stay still");
  assert.doesNotMatch(body, /animation/);
  // ::before paints first, so the halo sits under the dot and its ring. 16px scaled to 0.375 is the 6px dot at rest.
  const halo = rule(".rail .updateRail .updateDot::before");
  assert.match(halo, /\n  inset: -5px;\n  background: var\(--planw\);\n  opacity: 0;\n  transform: scale\(0\.375\);\n  animation: updatePulse 2\.4s var\(--glide\) infinite;/);
  const frames = rule("@keyframes updatePulse");
  assert.deepEqual([...frames.matchAll(/\n\s*([\w-]+):/g)].map((m) => m[1]).sort(), ["opacity", "transform"]);
  assert.match(frames, /\n  50% \{\n    opacity: 1;\n    transform: none;\n  \}/);
});

test("the sheet shows the jump, every skipped release, and offers the fleet only with another online computer", () => {
  const sheet = (rows: ConnectMachine[], step: Step = { kind: "idle" }) =>
    renderToStaticMarkup(<ui.UpdateSheet offer={offer} step={step} install={() => {}} refresh={async () => null} clear={() => {}}
      rows={rows} close={() => {}} openExternal={() => {}} />);
  const html = sheet([machine({ this: true }), machine({ key: "bb".repeat(32), online: false })]);
  assert.match(html, /role="dialog"/);
  assert.match(html, /v0\.3\.0<span aria-hidden="true">→<\/span>v0\.3\.3/);
  for (const v of ["v0.3.3", "v0.3.2", "v0.3.1"]) assert.ok(html.includes("<h3>" + v + "</h3>"), v);
  assert.ok(!html.includes("v0.2.3"));
  assert.match(html, /<li>Fleet updates<\/li>/);
  assert.match(html, /Update this computer/);
  assert.match(html, /Release notes on GitHub/);
  assert.match(html, /<button class="link">Check now<\/button>/);
  assert.ok(!html.includes("Update all online machines"), "no other computer is online");
  assert.match(sheet([machine({ this: true }), machine({})]), /Update all online machines \(1\)/);
  const loading = sheet([], { kind: "download", done: 25, total: 100 });
  assert.match(loading, /role="progressbar"[^>]*aria-valuenow="25"/);
  assert.match(loading, /<button class="sq solid" disabled="">Downloading/);
  assert.match(sheet([], { kind: "error", message: "The download's checksum does not match the release." }),
    /role="alert"[^>]*>The download&#x27;s checksum does not match/);
});

test("Update all online machines asks each computer, and shows Queued, Updating, Offline, then Updated", async () => {
  const a = machine({ key: "aa".repeat(32), name: "Studio" });
  const b = machine({ key: "bb".repeat(32), name: "Laptop" });
  const log: string[] = [];
  const asked: string[] = [];
  await ui.dispatchFleet([a, b], "0.3.3", (key, name, state) => log.push(name + " " + state), async (key, version) => {
    asked.push(key.slice(0, 2) + " " + version);
    if (key === b.key) throw Error("That computer is not online");
  });
  assert.deepEqual(asked, ["aa 0.3.3", "bb 0.3.3"]);
  assert.deepEqual(log.slice(0, 2), ["Studio Queued", "Laptop Queued"]);
  assert.deepEqual(log.slice(2).sort(), ["Laptop Offline", "Studio Updating"]);
  const fleet: Fleet = { [a.key]: { name: "Studio", state: "Updating" }, [b.key]: { name: "Laptop", state: "Offline" } };
  assert.deepEqual(ui.settle(fleet, [{ ...a, version: "0.3.2" }], "0.3.3"), fleet, "still on the old version");
  assert.deepEqual(ui.settle(fleet, [{ ...a, online: false, version: "0.3.3" }], "0.3.3"), fleet, "restarting");
  assert.equal(ui.settle(fleet, [{ ...a, version: "0.3.3" }, { ...b, version: "0.3.3" }], "0.3.3")[a.key].state, "Updated");
  assert.equal(ui.settle(fleet, [{ ...b, version: "0.3.3" }], "0.3.3")[b.key].state, "Offline");
});

test("the check runs at launch and every four hours, never twice at once, and stops on quit", async () => {
  let tick: (() => void) | undefined, every = 0, cleared = false, runs = 0;
  let finish: (() => void) | undefined;
  const timers = {
    setInterval: (fn: () => void, ms: number) => { tick = fn; every = ms; return 7; },
    clearInterval: (id: number) => { cleared = id === 7; },
  };
  const check = () => { runs++; return new Promise<void>((done) => { finish = done; }); };
  const poller = updater.poll(check, timers);
  assert.equal(runs, 1, "checked at launch");
  assert.equal(every, 4 * 60 * 60 * 1000);
  tick!();
  assert.equal(poller.now(), poller.now(), "a check asked for while one runs shares it");
  assert.equal(runs, 1, "no second check while the first is out");
  finish!();
  await new Promise((r) => setTimeout(r, 0));
  tick!();
  assert.equal(runs, 2, "the interval checks again");
  poller.stop();
  assert.ok(cleared, "quit clears the interval");
});

test("a fleet ask with no fresh offer checks the signed feed first, and installs only what that check found", async () => {
  const calls: string[] = [];
  const refreshTo = (o: UpdateOffer | null) => async () => { calls.push("refresh"); return o; };
  const install = async () => { calls.push("install"); };
  const older = { ...offer, latest: "0.3.2" };
  assert.equal(await ui.answerFleet("0.3.3", null, refreshTo(offer), install), true);
  assert.deepEqual(calls.splice(0), ["refresh", "install"], "no offer cached: a live check, then the install");
  assert.equal(await ui.answerFleet("0.3.3", older, refreshTo(offer), install), true);
  assert.deepEqual(calls.splice(0), ["refresh", "install"], "a stale offer is checked again");
  assert.equal(await ui.answerFleet("0.3.3", offer, refreshTo(null), install), true);
  assert.deepEqual(calls.splice(0), ["install"], "a fresh offer installs at once");
  assert.equal(await ui.answerFleet("0.3.3", null, refreshTo(older), install), false);
  assert.equal(await ui.answerFleet("0.3.3", null, async () => { throw Error("offline"); }, install), false);
  assert.deepEqual(calls.splice(0), ["refresh"], "nothing newer verified here: nothing installs");
});

test("a computer that never says the new version within the deadline is Failed, and polling stops", () => {
  const key = "aa".repeat(32);
  const start = 1_000_000;
  const fleet: Fleet = { [key]: { name: "Studio", state: "Updating", since: start } };
  const old = [machine({ key, version: "0.3.2" })];
  assert.equal(ui.settle(fleet, old, "0.3.3", start + ui.FLEET_DEADLINE - 1)[key].state, "Updating");
  const late = ui.settle(fleet, old, "0.3.3", start + ui.FLEET_DEADLINE + 1);
  assert.equal(late[key].state, "Failed");
  assert.equal(Object.values(late).some((r) => r.state === "Updating"), false, "nothing left to poll for");
});

test("a machine list that cannot be read still ends in Failed at the deadline", async () => {
  const key = "aa".repeat(32);
  const start = 1_000_000;
  const fleet: Fleet = { [key]: { name: "Studio", state: "Updating", since: start } };
  const failing = async (): Promise<ConnectMachine[]> => { throw Error("unreachable"); };
  const early = await ui.pollFleet(failing, "0.3.3", () => start + ui.FLEET_DEADLINE - 1);
  assert.equal(early(fleet)[key].state, "Updating");
  const late = await ui.pollFleet(failing, "0.3.3", () => start + ui.FLEET_DEADLINE + 1);
  assert.equal(late(fleet)[key].state, "Failed");
  const ok = await ui.pollFleet(async () => [machine({ key, version: "0.3.3" })], "0.3.3", () => start);
  assert.equal(ok(fleet)[key].state, "Updated");
});

test("the window's update calls: check waits for the check out and shows no internals, refresh and install go through", async () => {
  const found = updater.rollup(checked, "0.3.0");
  let release!: () => void;
  const out = new Promise<void>((done) => { release = done; });
  const calls: string[] = [];
  const ctx = {
    lastCheck: () => out,
    found: () => found,
    refresh: async () => { calls.push("refresh"); return updater.offerOf(found); },
    install: async (resume: unknown) => { calls.push("install " + JSON.stringify(resume)); return { version: "0.3.3" }; },
    resume: () => ({ thread: "7" }),
  };
  const asked = updater.answer("check", undefined, ctx);
  release();
  const shownOffer = await asked;
  assert.deepEqual(Object.keys(shownOffer).sort(), ["current", "latest", "releases", "url"], "no release internals");
  assert.equal(shownOffer.latest, "0.3.3");
  assert.equal((await updater.answer("refresh", undefined, ctx)).latest, "0.3.3");
  assert.deepEqual(await updater.answer("install", { thread: "7" }, ctx), { version: "0.3.3" });
  assert.deepEqual(await updater.answer("resume", undefined, ctx), { thread: "7" });
  assert.deepEqual(calls, ["refresh", 'install {"thread":"7"}']);
  assert.equal(await updater.answer("check", undefined, { ...ctx, found: () => undefined }), null);
  assert.throws(() => updater.answer("delete", undefined, ctx), /Unknown update request/);
});

test("version is available without an offer and a refocused app rechecks a stale feed once", async () => {
  assert.equal(updater.answer("version", undefined, { version: () => "0.3.9" }), "0.3.9");
  let now = 0, checks = 0;
  const poller = updater.poll(async () => { checks++; }, globalThis, () => now);
  try {
    await poller.now();
    await poller.focus();
    assert.equal(checks, 1);
    now += 16 * 60_000;
    await Promise.all([poller.focus(), poller.focus()]);
    assert.equal(checks, 2);
  } finally { poller.stop(); }
});
