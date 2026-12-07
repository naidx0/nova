#!/usr/bin/env node
// One runner for the verification layers in docs/VERIFICATION.md. Steps run one at a time (this machine has little free
// RAM), every child starts hidden (no console window) and is killed with its whole tree, and the run writes one markdown
// evidence report: C:/dev/verify-reports/<timestamp>.md (VERIFY_REPORTS overrides the folder), logs and screenshots in
// the folder of the same name. Exit 0 only when every step passed; 1 on any failure; 64 on a usage error.
//
// Usage: node scripts/verify.mjs <touched|preflight|fast|rust|all> [--base REF] [--no-tiers] [--clippy]
//                                [--min-free-mb N] [--ram-wait MINUTES]
//        node scripts/verify.mjs known-red [--base REF]          (the tests on the known-red list: red on a base commit itself)
//        node scripts/verify.mjs batch <add|list|drop|run> ...   (scripts/batch.mjs: big checks of several branches as one batch)
//   touched  only what the changed paths need (git diff against --base plus uncommitted): the rules are in scripts/touched.mjs and
//         every skipped check names the rule that skipped it. Lanes run this; `all` runs once per integration and before a release.
//         On macOS clippy is left out (CI runs it); --clippy puts it back.
//         --checks small|big runs only the small checks or only the big ones (the BIG_CHECKS list, empty while the Tauri
//         shell is retired); --defer-big [--ticket N] runs the small ones and queues the big ones for the next batch
//         (docs/WORKFLOW.md "Batched big checks")
//         Two tiers: tier 1 (guards, script tests, rustfmt, clippy) runs first; any red there skips tier 2 (cargo test)
//         and the report says so. --no-tiers runs everything whatever tier 1 says.
//         Before any step: the prerequisites (free RAM; a missing one fails in seconds with the fix),
//         cargo goes to a warm shared target dir (warmTarget), every step has a limit near 2.5 x its p95 (deriveTimeouts), and a red tier 1
//         test is run again on the base and labelled "already red on base" or "new red" (classifyReds). docs/WORKFLOW.md "Test tiers".
//   fast  fmt, clippy, the guard tests, the tests of the packages changed since --base, the script tests
//   rust  cargo test --workspace -j 1 --no-fail-fast, release seqd and its size budget
//   all   fast's checks, rust
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { nativeFilter, nativePackages, npmCliPath, repoPlan, walkFiles } from "./touched.mjs";
import { openEntries, quarantinedEntries, failedNodeTests, retryPlan, splitQuarantined, namePattern, todayUtc, FLAKY_FILE } from "./flaky.mjs";
import { gateInputKey, openCache, toolVersions } from "./verify-cache.mjs";
import { BIG_CHECKS, addEntry, batchMain, reportsDir, QUEUE_FILE, stamp } from "./batch.mjs";
import { run as diffComments } from "./diff-comments.mjs";
import { gateRefs, makeBundle, readRemote, remotePlan, runRemote, runnerMain, remoteUp, workerCfg } from "./remote-gate.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const WIN = process.platform === "win32";
const EXE = WIN ? ".exe" : "";
const MIN = 60_000;
if (process.platform === "darwin" && /\/antigravity-tmp\//.test(process.env.TMPDIR ?? "")) {
  const sysTmp = spawnSync("getconf", ["DARWIN_USER_TEMP_DIR"], { encoding: "utf8", windowsHide: true }).stdout?.trim();
  if (sysTmp) process.env.TMPDIR = sysTmp;
}

/** What each mode leaves unproved; printed in every report so a pass is not read as more than it is. */
export const NOT_PROVED = {
  touched: ["everything the changed paths did not select: the skipped table in the report names the rule for each", "dependents of changed crates beyond the direct ones, and the whole Rust workspace unless a shared input changed",
    "checks shown as cached: they passed at an earlier report with the same inputs and tools, and were not run again (--no-cache runs them)", "a red test's label (already red on base, new red) reads one run of that test alone on the base commit: a test that depends on order or on load can read differently there", "the native app end to end and release size budgets (the nightly full run, T2, covers what touched skips)"],
  get preflight() { return ["the Rust and native test runs of what changed: preflight runs only the last gate's red tests and the small checks; `verify push` runs the rest", ...this.touched]; },
  fast: ["the whole Rust workspace (only changed packages and the guards ran)", "the native app end to end", "release size budgets"],
  rust: ["the native app UI", "behaviour against real vendor CLIs (fake binaries only)"],
  all: ["flows that need a signed-in agent or a real CLI", "two machines (peers)", "the native app end to end"],
};

// ---------------------------------------------------------------- pure helpers (tested in scripts/verify.test.mjs)

/** cargo test output -> { passed, failed, ignored, binaries, failures: [names] } */
/** nextest's closing line: "Summary [ 8.0s] 117 tests run: 117 passed (5 slow), 1 failed, 0 skipped" -> counts, or null. */
export function nextestSummary(log) {
  const m = log.match(/^\s*Summary \[[^\]]*\]\s+(\d+) tests? run: (.+)$/m);
  if (!m) return null;
  const n = (word) => +(m[2].match(new RegExp(`(\\d+) (?:${word})`))?.[1] ?? 0);
  return { run: +m[1], passed: n("passed"), failed: n("failed|timed out|timed-out"), skipped: n("skipped") };
}
/** nextest's opening line: "Starting 3731 tests across 292 binaries" -> { tests, binaries }, or null. */
export function nextestStart(log) {
  const m = log.match(/^\s*Starting (\d+) tests? across (\d+) binar/m);
  return m ? { tests: +m[1], binaries: +m[2] } : null;
}

export function cargoTests(log) {
  const r = { passed: 0, failed: 0, ignored: 0, binaries: 0, failures: [] };
  const ns = nextestSummary(log);
  if (ns) {
    // A nextest log carries the captured output of failed tests, which can hold libtest lines of its own: count only nextest's.
    r.binaries = nextestStart(log)?.binaries ?? 1; r.passed = ns.passed; r.failed = ns.failed; r.ignored = ns.skipped;
    for (const m of log.matchAll(/^\s*(?:FAIL|TIMEOUT|SIGABRT|SIGSEGV|SIGKILL|ABORT|LEAK-FAIL)\s+\[[^\]]*\]\s+(?:\(\s*\d+\/\d+\)\s+)?\S+\s+(\S+)/gm)) if (!r.failures.includes(m[1])) r.failures.push(m[1]);
    return r;
  }
  for (const m of log.matchAll(/test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored/g)) { r.binaries++; r.passed += +m[1]; r.failed += +m[2]; r.ignored += +m[3]; }
  for (const m of log.matchAll(/^test (\S+) \.\.\. FAILED$/gm)) r.failures.push(m[1]);
  return r;
}

/** Ticket 732: did every test binary cargo started print a result line? cargo runs test binaries one at a time, so a start line
 *  ("Running <src> (<exe>)" or "Doc-tests <crate>") with no "test result:" before the next start is a binary that never reported
 *  (a crash, a kill). `stopped`: cargo quit after the first failing binary (a "to rerun pass" line with no closing "N target(s)
 *  failed:" list, which only --no-fail-fast prints), so the binaries after it never started and no start line names them. */
export function cargoCompleteness(log) {
  const r = { started: 0, reported: 0, missing: [], stopped: false };
  let open = null;
  for (const line of log.split(String.fromCharCode(10)).map((l) => l.trimEnd())) {
    const run = line.match(/^ +Running (.+?) [(](.+)[)]$/), doc = line.match(/^ +Doc-tests ([^ ]+)/);
    if (run || doc) {
      if (open) r.missing.push(open);
      r.started++;
      const exe = run && run[2].replaceAll(String.fromCharCode(92), "/").split("/").pop().replace(/[.]exe$/, "").replace(/-[0-9a-f]{16}$/, "");
      open = run ? `${exe} (${run[1]})` : `doc-tests ${doc[1]}`;
    } else if (/^test result: (?:ok|FAILED)[.]/.test(line)) { if (open) { r.reported++; open = null; } }
  }
  if (open) r.missing.push(open);
  // nextest: every test it said it would start must be in its summary (a crashed runner prints "Starting" and no "Summary").
  const nst = nextestStart(log);
  if (nst) {
    const sum = nextestSummary(log);
    r.started += nst.binaries; r.reported += sum ? nst.binaries : 0;
    if (!sum) r.missing.push(`nextest (${nst.tests} tests started, no summary line)`);
    else if (sum.run !== nst.tests) r.missing.push(`nextest (${sum.run} of ${nst.tests} tests ran)`);
  }
  r.stopped = /^error: (?:doc)?test failed, to rerun pass/m.test(log) && !/^error: [0-9]+ targets? failed:/m.test(log);
  return r;
}
/** Why a cargo test log cannot excuse a listed failure, or null when every started binary reported and cargo did not stop early. */
export function cargoIncomplete(log) {
  const c = cargoCompleteness(log);
  if (c.missing.length) return `${c.missing.length} of ${c.started} test binaries did not report a result: ${c.missing.join(", ")}`;
  if (c.stopped) return "cargo stopped at the first failing test binary, so the binaries after it never ran (it needs --no-fail-fast)";
  return null;
}

/** node --test (spec reporter) output -> { pass, fail } or null */
export function nodeTests(log) {
  const pass = log.match(/^ℹ pass (\d+)/m), fail = log.match(/^ℹ fail (\d+)/m);
  return pass && fail ? { pass: +pass[1], fail: +fail[1] } : null;
}

/** compare-scenes.mjs output -> { renders, differ, worst, scenes: ["05 dark", ...] } or null */
export function sceneCompare(log) {
  const m = log.match(/(\d+) renders compared, (\d+) differ, worst ([\d.]+)%/);
  if (!m) return null;
  const scenes = [...log.matchAll(/^(\S+) (light|dark): [\d.]+% differ/gm)].map((x) => `${x[1]} ${x[2]}`);
  return { renders: +m[1], differ: +m[2], worst: +m[3], scenes };
}

/** Scenes that differ and were not announced with --expect-scenes. */
export function unexpectedScenes(scenes, expected) {
  return scenes.filter((s) => !expected.includes(s.split(" ")[0]));
}

/** Packages to test for a list of changed paths: a set of names, or "workspace" when a shared input changed. */
export function packagesFor(files, names) {
  const out = new Set();
  for (const f of files.map((x) => x.replaceAll("\\", "/"))) {
    if (/^(Cargo\.(toml|lock)|tests\/fixtures\/|rust-toolchain)/.test(f)) return "workspace";
    const m = f.match(/^(crates\/[^/]+)\//);
    if (m && names[m[1]]) out.add(names[m[1]]);
  }
  return out;
}

/** netstat -ano lines -> the local addresses listening on `port`. */
export function listeners(netstat, port) {
  return netstat.split(/\r?\n/).map((l) => l.trim().split(/\s+/)).filter((c) => c[0] === "TCP" && c[3] === "LISTENING" && c[1].endsWith(`:${port}`)).map((c) => c[1]);
}

/** Describe a listener on the Vite port; command output is injectable for deterministic platform parsing. */
export function portHolder(port, platform = process.platform, run = (cmd, args) => spawnSync(cmd, args, { encoding: "utf8", windowsHide: true }).stdout ?? "") {
  let pid, name;
  if (platform === "win32") {
    const rows = run("netstat", ["-ano", "-p", "TCP"]).split(/\r?\n/).map((line) => line.trim().split(/\s+/));
    pid = rows.find((c) => c[0] === "TCP" && c[3] === "LISTENING" && c[1].endsWith(`:${port}`))?.[4];
    if (pid) name = run("tasklist", ["/FI", `PID eq ${pid}`, "/FO", "CSV", "/NH"]).match(/^\"([^\"]+)/)?.[1];
  } else if (platform === "darwin") {
    pid = run("lsof", ["-nP", `-iTCP:${port}`, "-sTCP:LISTEN", "-t"]).trim().split(/\s+/)[0];
    if (pid) name = run("ps", ["-p", pid, "-o", "comm="]).trim().split(/[\\/]/).pop();
  } else {
    const out = run("ss", ["-ltnp"]);
    const line = out.split(/\r?\n/).find((row) => row.includes(`:${port} `) || row.trimEnd().endsWith(`:${port}`));
    const match = line?.match(/users:\(\(\"([^\"]+)\",pid=(\d+)/);
    if (match) [, name, pid] = match;
    else {
      // iproute2 may be missing (minimal containers): lsof reads the same table.
      pid = run("lsof", ["-nP", `-iTCP:${port}`, "-sTCP:LISTEN", "-t"]).trim().split(/\s+/)[0];
      if (pid) name = run("ps", ["-p", pid, "-o", "comm="]).trim().split(/[\\/]/).pop();
    }
  }
  return pid && name ? `port ${port} is held by pid ${pid} (${name}); stop it or pick another port` : null;
}

/** True when every listener is a loopback address. An empty list is not loopback-only (nothing listened). */
export { stamp };

/** Which checks a touched run runs (--checks): all, small (every check but BIG_CHECKS) or big (only BIG_CHECKS). */
export function wantCheck(which = "all", { platform = process.platform, clippy = false } = {}) {
  const want = wantWhich(which);
  return platform === "darwin" && !clippy ? (c) => c !== "clippy" && want(c) : want;
}

function wantWhich(which) {
  if (which === "all") return () => true;
  if (which === "small") return (c) => !BIG_CHECKS.includes(c);
  if (which === "big") return (c) => BIG_CHECKS.includes(c);
  // The two halves of a split gate (remote-gate.mjs remotePlan): the runner runs every check but the native tests, the Mac those.
  if (which === "native") return (c) => c === "native tests";
  if (which === "no-native") return (c) => c !== "native tests";
  throw new Error(`--checks ${which}: one of all, small, big, native, no-native`);
}

/** The line a touched run prints when it leaves clippy out (the Mac never runs it, CI does), or null. */
export function clippyNote(platform, flags) {
  return platform === "darwin" && !flags.clippy ? "clippy skipped on macOS: CI runs it (--clippy forces it)" : null;
}

/** A usage error in the flags of `mode`, or null. Checked before a Run exists, so a bad flag starts nothing. */
export function flagError(mode, flags) {
  if (mode !== "touched") return null;
  for (const k of ["min-free-mb", "ram-wait"]) if (flags[k] !== undefined && !/^\d+(\.\d+)?$/.test(flags[k])) return `--${k} ${flags[k]} is not a number`;
  try { wantCheck(flags.checks ?? "all"); } catch (e) { return e.message; }
  if (flags["defer-big"] && (flags.checks ?? "small") !== "small") return `--defer-big runs the small checks and queues the big ones: it cannot be combined with --checks ${flags.checks}`;
  if (flags.ticket !== undefined && !/^\d+$/.test(flags.ticket)) return `--ticket ${flags.ticket} is not a ticket id`;
  return null;
}

/**
 * The two tiers of a touched run. Tier 1 (cheap) always runs in full, so one run names every cheap red. Tier 2 (cargo test, UI build and
 * e2e, layout audit, kit scenes) runs only when tier 1 left the run green; otherwise its checks are recorded as skipped (`r.skipped`) and
 * the report says "skipped: tier 1 red". `tiers: false` (--no-tiers) runs both whatever tier 1 says. Each item is { check, run }, already
 * filtered to the checks this run selects.
 */
export async function runTiers(r, tier1, tier2, { tiers = true, classify = null } = {}) {
  r.tiers = tiers; r.tier2n = tier2.length;
  // Tier 1 checks are independent: each lane runs at once, its own checks in order (the cargo lane shares one target dir lock).
  const lanes = new Map();
  for (const t of tier1) { const k = t.lane ?? t.check; if (!lanes.has(k)) lanes.set(k, []); lanes.get(k).push(t); }
  await Promise.all([...lanes.values()].map(async (ts) => { for (const t of ts) await t.run(); }));
  r.steps.sort((a, b) => a.n.localeCompare(b.n));
  const label = async () => { if (!r.ok && classify) { try { await classify(r); } catch (e) { r.notes.push(`red tests not checked against the base: ${e.message.split("\n")[0]}`); } } };
  await label();
  if (tiers && !r.ok && tier2.length) {
    r.skipped = tier2.map((t) => t.check);
    const red = r.steps.filter((s) => !s.ok).map((s) => `${s.n} ${s.name}`);
    const msg = `skipped: tier 1 red (${red.join("; ")}); tier 2 not run: ${r.skipped.join(", ")}`;
    r.notes.push(msg, "fix tier 1 and run again, or pass --no-tiers to run tier 2 as well");
    r.notProved.push(`tier 2 (${r.skipped.join(", ")}): skipped because tier 1 was red`);
    process.stdout.write(`     ${msg}\n`);
    return;
  }
  for (const t of tier2) await t.run();
  if (tier2.length) await label(); // ticket 830: a red native or rust test is labelled too (classifyReds skips the steps it has done)
}

/// ---------------------------------------------------------------- limits and the warm target (ticket 109)

/** Free RAM a gate with a compile or a browser in it needs at its start: 12 of 158 gates began under 2 GB and some were killed. */
export const MIN_FREE_MB = 2048;
/** The expensive checks of a touched run: they run only when tier 1 is green. Every other check is tier 1. */
export const TIER2_CHECKS = ["rust tests", "native tests"];
const HEAVY_CHECKS = ["clippy", ...TIER2_CHECKS];

const NEXT_CHECKOUT = "C:/dev/next";
const inside = (dir, parent) => { const rel = path.relative(path.resolve(parent), path.resolve(dir)); return rel === "" || (!rel.startsWith("..") && !path.isAbsolute(rel)); };

/** The root the gate's target dirs live under. VERIFY_TARGET_BASE moves them off a machine whose os.tmpdir() is wiped (the WSL runner). */
export function verifyTargetBase(env = process.env) {
  return env.VERIFY_TARGET_BASE || (WIN ? "C:/dev" : path.join(os.tmpdir(), "verify-targets"));
}

/**
 * The cargo target dir of a gate that was not given one: C:/dev/target-slot<N> for the heavy slot the caller holds (VERIFY_SLOT=N, set
 * after `mkdir C:/dev/.heavy/slotN`), else one stable per-machine dir. Whatever worktree holds the slot reuses the compiled dependencies.
 * An explicit CARGO_TARGET_DIR wins; nothing ever builds inside the owner's checkout.
 */
export function warmTarget(env, { slot = process.env.VERIFY_SLOT, base = verifyTargetBase(env), root = process.cwd() } = {}) {
  if (env.CARGO_TARGET_DIR) return { dir: env.CARGO_TARGET_DIR, source: "CARGO_TARGET_DIR from the environment" };
  const n = String(slot ?? "").match(/^(?:slot)?(\d+)$/)?.[1];
  // Keyed by worktree too: test binaries bake env!("CARGO_MANIFEST_DIR") at compile time, so a dir shared by two worktrees replays the other's paths.
  const tree = createHash("sha1").update(path.resolve(root).split(path.sep).join("/").toLowerCase()).digest("hex").slice(0, 8);
  const dir = `${base}/${n ? `target-slot${n}` : "target-gate"}-${tree}`;
  if (inside(dir, NEXT_CHECKOUT)) throw new Error(`${dir} is inside ${NEXT_CHECKOUT}: nothing builds there`);
  stampTarget(dir, root);
  return { dir, source: n ? `heavy slot ${n} (VERIFY_SLOT), this worktree` : "per-machine default (no VERIFY_SLOT), this worktree" };
}

/** The target dir of the native front end (native/Cargo.toml, its own workspace): C:/dev/target-native-<worktree>, never the main
 *  workspace's (GPUI's dependency tree would evict the warm one). An explicit CARGO_NATIVE_TARGET_DIR wins. */
export function nativeTarget(env, { base = verifyTargetBase(env), root = process.cwd() } = {}) {
  if (env.CARGO_NATIVE_TARGET_DIR) return env.CARGO_NATIVE_TARGET_DIR;
  const tree = createHash("sha1").update(path.resolve(root).split(path.sep).join("/").toLowerCase()).digest("hex").slice(0, 8);
  const dir = `${base}/target-native-${tree}`;
  stampTarget(dir, root);
  return dir;
}

/** The worktree a target dir belongs to, recorded inside it as `.verify-worktree`: the hash in its name is one-way, so a prune
 *  reads the manifest instead. Best effort — a dir cargo owns may be briefly locked. */
const TARGET_MANIFEST = ".verify-worktree";
const TARGET_LOCK = ".verify-lock";
function stampTarget(dir, root) {
  // Made here, before cargo first builds in it: a write into a dir that is not there yet failed silently, so nearly every
  // dir went unmarked, the prune never saw it, and 395 GB of dead lanes' caches filled the Mac's disk (Nov 22 2026).
  try {
    fs.mkdirSync(dir, { recursive: true });
    fs.writeFileSync(path.join(dir, TARGET_MANIFEST), path.resolve(root));
    fs.writeFileSync(path.join(dir, TARGET_LOCK), `${process.pid} ${new Date().toISOString()}`);
  } catch { /* best effort */ }
  holdTarget(dir);
}

// Every live run that uses a target dir, one file per pid: `.verify-lock` names only the last run to start, so it hid an earlier one
// still compiling there, and a heal or prune deleted that run's in-flight object files (Nov 27 2026).
const TARGET_USERS = ".verify-users", TARGET_HEAL = ".verify-heal", heldTargets = new Set();
export function holdTarget(dir, pid = process.pid) {
  if (!dir) return;
  try {
    fs.mkdirSync(path.join(dir, TARGET_USERS), { recursive: true });
    fs.writeFileSync(path.join(dir, TARGET_USERS, String(pid)), new Date().toISOString());
  } catch { return; }
  if (pid !== process.pid || heldTargets.has(dir)) return;
  heldTargets.add(dir);
  process.once("exit", () => { try { fs.rmSync(path.join(dir, TARGET_USERS, String(pid)), { force: true }); } catch {} });
}

/** The live pids other than `self` that use a target dir: its `.verify-users` entries and the legacy `.verify-lock`. */
export function targetUsers(dir, { alive = pidAlive, self = process.pid } = {}) {
  const pids = new Set();
  try { for (const f of fs.readdirSync(path.join(dir, TARGET_USERS))) if (/^\d+$/.test(f)) pids.add(Number(f)); } catch {}
  try { pids.add(Number(fs.readFileSync(path.join(dir, TARGET_LOCK), "utf8").trim().split(/\s+/)[0])); } catch {}
  return [...pids].filter((p) => Number.isInteger(p) && p > 0 && p !== self && alive(p));
}

/** Run `fn` only while no other live run uses `dir`, under a mutex so a run that starts meanwhile waits for the delete to finish
 *  before its own cargo starts. Returns fn's result, or { busy: [pids] } and leaves the dir alone. */
function whileAlone(dir, fn, { alive = pidAlive, self = process.pid } = {}) {
  const lock = path.join(dir, TARGET_HEAL), until = Date.now() + 60_000;
  for (;;) {
    try { fs.mkdirSync(lock); fs.writeFileSync(path.join(lock, "pid"), String(process.pid)); break; }
    catch (e) {
      if (e.code === "ENOENT") return fn();
      let pid = 0; try { pid = Number(fs.readFileSync(path.join(lock, "pid"), "utf8")); } catch {}
      if ((pid && !alive(pid)) || Date.now() > until) { fs.rmSync(lock, { recursive: true, force: true }); continue; }
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 50);
    }
  }
  try { const busy = targetUsers(dir, { alive, self }); return busy.length ? { busy } : fn(); }
  finally { fs.rmSync(lock, { recursive: true, force: true }); }
}

function targetBytes(dir) {
  let n = 0;
  const walk = (d) => {
    let es = [];
    try { es = fs.readdirSync(d, { withFileTypes: true }); } catch { return; }
    for (const e of es) {
      const f = path.join(d, e.name);
      if (e.isDirectory()) walk(f);
      else try { n += fs.statSync(f).size; } catch { /* vanished */ }
    }
  };
  walk(dir);
  return n;
}

/** Dead lanes' caches: a target dir whose recorded worktree is gone holds gigabytes nothing reuses (a worktree hash can only be
 *  reached by that worktree). Manifest-less dirs and live lock holders are left. */
export function pruneTargets({ base = verifyTargetBase(), bytes = targetBytes, alive = (pid) => { try { process.kill(pid, 0); return true; } catch { return false; } } } = {}) {
  const dropped = [];
  if (!fs.existsSync(base)) return dropped;
  for (const d of fs.readdirSync(base, { withFileTypes: true })) {
    if (!d.isDirectory() || !/^target-(gate|native|slot\d+)-[0-9a-f]{8}$/.test(d.name)) continue;
    const dir = path.join(base, d.name);
    try {
      const root = fs.readFileSync(path.join(dir, TARGET_MANIFEST), "utf8").trim();
      if (!root || fs.existsSync(root)) continue;
      const size = bytes(dir);
      const gone = whileAlone(dir, () => { fs.rmSync(dir, { recursive: true, force: true }); return true; }, { alive, self: 0 });
      if (gone === true) dropped.push({ name: d.name, bytes: size });
    } catch { /* no manifest yet */ }
  }
  return dropped;
}

/**
 * Generated build outputs a cache has lost. macOS sweeps $TMPDIR files nobody has read for days, so a warm cache can keep a crate's
 * fingerprint but lose its build script's `out/` files (Nov 24 2026: libsqlite3-sys's out/bindgen.rs in 7 of 30 gate dirs). Cargo sees
 * the fresh fingerprint, skips the build script, and clippy and native tests fail in 1 s with "couldn't find file". Each dep-info
 * (`<profile>/deps/*.d`) lists what its compile read; a listed `build/<pkg>-<hash>/out/` file that is gone marks `<pkg>` stale. Only
 * that crate's build, fingerprint and deps entries are removed, so cargo reruns its build script. [{ crate, missing, removed }].
 */
export function healStaleOutputs(target) {
  const healed = [];
  let profiles = [];
  try { profiles = target ? fs.readdirSync(target, { withFileTypes: true }).filter((d) => d.isDirectory()).map((d) => path.join(target, d.name)) : []; } catch { return healed; }
  const HASH = "-[0-9a-f]{16}";
  for (const prof of profiles) {
    // Windows dep-info writes backslashes while the target dir may be named with forward slashes: compare in one form.
    const norm = (x) => (WIN ? x.replace(/\\/g, "/").toLowerCase() : x);
    const deps = path.join(prof, "deps"), build = norm(path.join(prof, "build") + path.sep);
    let names; try { names = fs.readdirSync(deps).filter((f) => f.endsWith(".d")); } catch { continue; }
    const stale = new Map(), seen = new Set();
    for (const f of names) {
      let text; try { text = fs.readFileSync(path.join(deps, f), "utf8"); } catch { continue; }
      for (const line of text.split("\n")) {
        const at = line.search(/:(\s|$)/); if (at < 0) continue; // `outputs: inputs`; only the inputs matter
        for (const tok of line.slice(at + 1).trim().split(/(?<!\\)\s+/)) {
          const p = tok.replace(/\\ /g, " ");
          if (!norm(p).startsWith(build) || seen.has(p)) continue;
          seen.add(p);
          const m = p.slice(build.length).match(new RegExp(`^([^/\\\\]+)${HASH}[/\\\\]out[/\\\\]`));
          if (m && !stale.has(m[1]) && !fs.existsSync(p)) stale.set(m[1], p);
        }
      }
    }
    for (const [pkg, missing] of stale) {
      const lib = pkg.replace(/-/g, "_"), esc = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      const rules = [["build", new RegExp(`^${esc(pkg)}${HASH}$`)], [".fingerprint", new RegExp(`^${esc(pkg)}${HASH}$`)], ["deps", new RegExp(`^(lib)?${esc(lib)}${HASH}(\\..*)?$`)]];
      let removed = 0;
      for (const [sub, re] of rules) {
        let entries = []; try { entries = fs.readdirSync(path.join(prof, sub)); } catch { continue; }
        for (const e of entries) if (re.test(e)) { fs.rmSync(path.join(prof, sub, e), { recursive: true, force: true }); removed++; }
      }
      healed.push({ crate: pkg, missing, removed });
    }
  }
  return healed;
}

/**
 * Orphaned split-debuginfo object files (`*.rcgu.o`) under `<target>/<profile>/deps/`.
 * On macOS, `debug = "line-tables-only"` with incremental compilation writes up to 256 new
 * `<crate>-<hash>.<cgu>.rcgu.o` files into `debug/deps/` on every rebuild and Cargo never
 * deletes earlier ones: long-lived pool target dirs grew to 165k-174k `.rcgu.o` files (~40 GiB
 * each, Nov 24 2026). Every headless test that touches CoreFoundation preferences calls
 * `CFBundleGetMainBundle()` -> `_CFIterateDirectory()` -> `readdir()` over `debug/deps/`,
 * inflating 0.04 s tests to 0.9-1.9 s (~6 min per native gate). Removing `*.rcgu.o` before a
 * cargo run keeps `deps/` at a few thousand entries and frees tens of GiB; Cargo never reads
 * `deps/*.rcgu.o` for fingerprinting or incremental builds (those live in `incremental/`), and
 * crates rebuilt in the run write fresh `.rcgu.o` files.
 */
export function pruneStaleObjects(target, { olderThanMs = 0, now = Date.now() } = {}) {
  let removed = 0, bytes = 0;
  let profiles = [];
  try { profiles = target ? fs.readdirSync(target, { withFileTypes: true }).filter((d) => d.isDirectory()).map((d) => path.join(target, d.name)) : []; } catch { return { removed, bytes }; }
  for (const prof of profiles) {
    const deps = path.join(prof, "deps");
    let entries;
    try { entries = fs.readdirSync(deps); } catch { continue; }
    for (const f of entries) {
      if (!f.endsWith(".rcgu.o")) continue;
      const p = path.join(deps, f);
      let st = null;
      try { st = fs.lstatSync(p); } catch {}
      if (olderThanMs && st && st.mtimeMs > now - olderThanMs) continue;
      try { fs.unlinkSync(p); removed++; bytes += st?.size ?? 0; } catch {}
    }
  }
  return { removed, bytes };
}

const profileDirs = (target) => { try { return target ? fs.readdirSync(target, { withFileTypes: true }).filter((d) => d.isDirectory()).map((d) => path.join(target, d.name)) : []; } catch { return []; } };

/**
 * ThinLTO incremental caches a killed build corrupted. rustc 1.99 hard-links the newest finalized session into its `-working` dir,
 * then rewrites thin-lto-past-keys.bin and *.pre-lto.bc in place, through those links. A build killed before it finalizes leaves
 * its keys and bitcode inside the older session, beside that session's older objects. The next build trusts those keys and reuses
 * objects whose `.llvm.<hash>` symbols are gone, so ld fails with "Undefined symbols" (light3, Nov 30 2026: nova-kit's tests). In
 * a healthy session both are older than work-products.bin, the last file rustc writes before it finalizes. A newer one marks the
 * crate, and its whole incremental dir goes so its next build compiles it whole. [{ crate, dir, file }].
 */
export function healIncremental(target) {
  const healed = [];
  for (const prof of profileDirs(target)) {
    let crates = [];
    try { crates = fs.readdirSync(path.join(prof, "incremental"), { withFileTypes: true }).filter((d) => d.isDirectory()).map((d) => d.name); } catch { continue; }
    for (const crate of crates) {
      const dir = path.join(prof, "incremental", crate);
      let newest = null, at = -1;
      try {
        for (const d of fs.readdirSync(dir, { withFileTypes: true })) {
          const m = d.isDirectory() && !d.name.endsWith("-working") && d.name.match(/^s-([0-9a-z]+)-/);
          if (m && parseInt(m[1], 36) > at) { at = parseInt(m[1], 36); newest = path.join(dir, d.name); }
        }
      } catch { continue; }
      let done, names;
      try { done = fs.statSync(path.join(newest, "work-products.bin")).mtimeMs; names = fs.readdirSync(newest); } catch { continue; }
      const file = names.filter((f) => f === "thin-lto-past-keys.bin" || f.endsWith(".pre-lto.bc")).map((f) => path.join(newest, f))
        .find((f) => { try { return fs.statSync(f).mtimeMs > done; } catch { return false; } });
      if (!file) continue;
      fs.rmSync(dir, { recursive: true, force: true });
      healed.push({ crate, dir, file });
    }
  }
  return healed;
}

/** The backstop for a corrupted cache healIncremental cannot see (a build already linked it once, so it looks finished): the named
 *  crates' incremental dirs and debug objects, so cargo compiles them whole. The number of entries removed. */
export function clearCrateCaches(target, crates) {
  let removed = 0;
  const esc = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  for (const prof of profileDirs(target)) for (const crate of crates) {
    for (const [sub, re] of [["incremental", new RegExp(`^${esc(crate)}-[0-9a-z]+$`)], ["deps", new RegExp(`^${esc(crate)}-[0-9a-f]{16}\\..*\\.rcgu\\.o$`)]]) {
      let entries = []; try { entries = fs.readdirSync(path.join(prof, sub)); } catch { continue; }
      for (const e of entries) if (re.test(e)) { fs.rmSync(path.join(prof, sub, e), { recursive: true, force: true }); removed++; }
    }
  }
  return removed;
}

/** How old a debug object must be before `verify slot` removes it: a second build in the same worktree may be linking a newer one. */
export const SLOT_PRUNE_AGE_MS = 10 * MIN;

/** Before a slot job's cargo runs: its target's stale debug objects and killed builds' incremental caches, only while no other live
 *  run uses the target (this run holds it too). */
function healSlotTarget(t) {
  holdTarget(t);
  try {
    const held = whileAlone(t, () => {
      const p = pruneStaleObjects(t, { olderThanMs: SLOT_PRUNE_AGE_MS });
      if (p.removed) console.log(`verify slot: removed ${p.removed} stale debug object(s) (${(p.bytes / 2 ** 30).toFixed(2)} GiB) in ${t}`);
      for (const h of healIncremental(t)) console.log(`verify slot: ${h.crate}: a killed build left its ThinLTO keys in the session the next build reuses (${path.relative(t, h.file)}); cleared ${path.relative(t, h.dir)} so cargo compiles it whole`);
    });
    if (held?.busy) console.log(`verify slot: stale debug objects and caches: not healed: in use by pid ${held.busy.join(", ")} (${t})`);
  } catch { /* a cache: the job runs either way */ }
}

/**
 * The target dirs a `verify slot --` cargo job writes, for pruneStaleObjects (Nov 29 2026: lane worktrees build in their own target
 * dirs, which only gates pruned; one lane's deps/ held 37,296 orphaned .rcgu.o files, and the lanes' targets reached about 180 GiB).
 * CARGO_TARGET_DIR when set, else the manifest's target and the worktree's target and native/target that exist. [] for a non-cargo job.
 */
export function slotTargets(cmd, { cwd = process.cwd(), env = process.env } = {}) {
  if (path.basename(cmd[0] ?? "", ".exe") !== "cargo") return [];
  if (env.CARGO_TARGET_DIR) return [path.resolve(cwd, env.CARGO_TARGET_DIR)];
  const i = cmd.findIndex((a) => a === "--manifest-path" || a.startsWith("--manifest-path="));
  const manifest = i < 0 ? null : cmd[i] === "--manifest-path" ? cmd[i + 1] : cmd[i].slice("--manifest-path=".length);
  const dirs = [manifest && path.join(path.dirname(path.resolve(cwd, manifest)), "target"), path.join(cwd, "target"), path.join(cwd, "native", "target")];
  return [...new Set(dirs.filter(Boolean))].filter((d) => fs.existsSync(d));
}

/** Heal a cargo step's target dir once per run (pruneStaleObjects + healStaleOutputs), noting what it cleared in the report. */
export function healTarget(r, env) {
  const dir = env?.CARGO_TARGET_DIR;
  if (!dir || (r.healed ??= new Set()).has(dir)) return [];
  r.healed.add(dir);
  holdTarget(dir);
  const held = whileAlone(dir, () => healTargetAlone(r, dir));
  if (held.busy) { const note = `stale debug objects and build outputs: not healed: in use by pid ${held.busy.join(", ")} (${dir})`; r.notes.push(note); process.stdout.write(`${note}\n`); return []; }
  return held;
}

function healTargetAlone(r, dir) {
  try {
    const p = pruneStaleObjects(dir);
    if (p.removed) {
      const note = `stale debug objects: removed ${p.removed} .rcgu.o file(s) (${(p.bytes / 2 ** 30).toFixed(2)} GiB) in ${dir}`;
      r.notes.push(note); process.stdout.write(`${note}\n`);
    }
  } catch (e) { r.notes.push(`stale debug objects: could not prune ${dir}: ${e.message}`); }
  let out = [];
  try { out = healStaleOutputs(dir); } catch (e) { r.notes.push(`stale build outputs: could not scan ${dir}: ${e.message}`); }
  for (const h of out) {
    const note = `stale build outputs: ${h.crate} lost ${path.relative(dir, h.missing)} in ${dir}; cleared its ${h.removed} build, fingerprint and deps entries so cargo rebuilds it`;
    r.notes.push(note); process.stdout.write(`${note}\n`);
  }
  try {
    for (const h of healIncremental(dir)) {
      const note = `stale incremental cache: ${h.crate}: a killed build left its ThinLTO keys in the session the next build reuses; cleared ${path.relative(dir, h.dir)} so cargo compiles it whole`;
      r.notes.push(note); process.stdout.write(`${note}\n`);
    }
  } catch (e) { r.notes.push(`stale incremental cache: could not scan ${dir}: ${e.message}`); }
  return out;
}

/** Free disk a machine of lanes needs: target dirs grow tens of GiB a day (Nov 24 2026: the Mac fell to 79 GiB overnight). */
export const MIN_FREE_DISK_GB = 60;

/** Free GiB on the disk that holds `dir`, or null when the platform cannot say. */
export function freeDiskGb(dir, { statfs = fs.statfsSync } = {}) {
  try { const s = statfs(dir); return Math.round((s.bavail * s.bsize) / 2 ** 30); } catch { return null; }
}

/** Where cargo output piles up: the gate's own target dirs (with the worktree each manifest names) and each worktree's target and
 *  native/target. */
export function targetDirs({ base = verifyTargetBase(), worktrees = () => sh("git", ["worktree", "list", "--porcelain"], { cwd: ROOT }).out.split("\n").filter((l) => l.startsWith("worktree ")).map((l) => l.slice(9)), exists = fs.existsSync } = {}) {
  const out = [];
  try {
    for (const d of fs.readdirSync(base, { withFileTypes: true })) {
      if (!d.isDirectory() || !/^target-/.test(d.name)) continue;
      const dir = path.join(base, d.name);
      let owner = null; try { owner = fs.readFileSync(path.join(dir, TARGET_MANIFEST), "utf8").trim() || null; } catch {}
      out.push({ dir, owner });
    }
  } catch { /* no gate targets yet */ }
  for (const w of worktrees()) for (const t of ["target", "native/target"]) if (exists(path.join(w, t))) out.push({ dir: path.join(w, t), owner: w });
  return out;
}

/** The warning a gate prints when the disk is under MIN_FREE_DISK_GB: the biggest target dirs by `du`, largest first. Sizes are read
 *  only when the disk is low (a du over 100 GiB takes seconds). null when there is room or the free space is unknown. */
export function diskWarning({ free, min = MIN_FREE_DISK_GB, dirs = () => targetDirs(), sizeGb = null, top = 5 }) {
  if (free == null || free >= min) return null;
  const size = sizeGb ?? cachedSizer();
  const sized = dirs().map((d) => ({ ...d, gb: size(d.dir) })).filter((d) => d.gb != null).sort((a, b) => b.gb - a.gb).slice(0, top);
  const list = sized.map((d) => `${d.dir} ${d.gb} GiB${d.owner ? ` (${d.owner}${fs.existsSync(d.owner) ? "" : ", gone"})` : ""}`).join("; ");
  return `disk: ${free} GiB free, under ${min} GiB. Biggest target dirs: ${list || "none found"}. Remove merged worktrees and their target dirs.`;
}

function duGb(dir) {
  const r = spawnSync("du", ["-sk", dir], { encoding: "utf8", windowsHide: true, timeout: 120_000 });
  const kb = Number(r.stdout?.split(/\s/)[0]);
  return r.status === 0 && Number.isFinite(kb) ? Math.round(kb / 2 ** 20) : null;
}

export const DISK_SIZES_TTL_MS = 15 * MIN;
/** duGb behind a file every gate on the machine shares: one du per dir per ttl. Sizing 45 target dirs took 36 s (Nov 29 2026), paid by
 *  every gate on a low disk and by every planted gate in the script tests. */
export function cachedSizer({ file = path.join(verifyTargetBase(), "disk-sizes.json"), ttlMs = DISK_SIZES_TTL_MS, now = Date.now, du = duGb } = {}) {
  const read = () => { try { const c = JSON.parse(fs.readFileSync(file, "utf8")); return c && typeof c === "object" ? c : {}; } catch { return {}; } };
  const seen = read();
  return (dir) => {
    const hit = seen[dir];
    if (hit && now() - hit.at < ttlMs) return hit.gb;
    seen[dir] = { at: now(), gb: du(dir) };
    try { fs.mkdirSync(path.dirname(file), { recursive: true }); fs.writeFileSync(file, JSON.stringify({ ...read(), [dir]: seen[dir] })); } catch { /* a cache */ }
    return seen[dir].gb;
  };
}

/** The fidelity harness's venv python (tools/fidelity/README.md: one venv per worktree). */
const fidelityPython = (root = ROOT) => path.join(root, "tools", "fidelity", ".venv", WIN ? "Scripts" : "bin", `python${EXE}`);

/**
 * The checkout a touched gate runs in while it holds heavy slot `slot` (Nov 23 2026: 195 of 271 native steps compiled cold, because
 * every worktree hashes a target dir of its own). Like the PC runner's one `~/gate-runner` (scripts/remote-gate.mjs), one fixed checkout
 * per slot, `<heavy>/pool/slotN`, gates every clean head, so its target dirs stay warm from gate to gate. A dirty tree gates where it
 * is: its uncommitted work exists nowhere else.
 */
export function gateCheckout({ root = ROOT, clean, slot, home = heavyHome() } = {}) {
  if (!clean || !(Number(slot) > 0)) return root;
  return path.join(home, "pool", `slot${Number(slot)}`);
}

/** Put the pool checkout at `head` (made once, as a detached worktree of `root`'s repository), keeping its venvs, node_modules and
 *  target; false when git refuses, and the gate runs where it is. */
export function preparePool(pool, head, { root = ROOT } = {}) {
  if (!fs.existsSync(path.join(pool, ".git"))) {
    fs.rmSync(pool, { recursive: true, force: true });
    fs.mkdirSync(path.dirname(pool), { recursive: true });
    sh("git", ["-C", root, "worktree", "prune"]);
    if (sh("git", ["-C", root, "worktree", "add", "-q", "--detach", pool, head]).code !== 0) return false;
  } else if (sh("git", ["-C", pool, "checkout", "-q", "-f", "--detach", head]).code !== 0) return false;
  sh("git", ["-C", pool, "clean", "-fdq", "-e", ".venv-dev", "-e", ".venv", "-e", "node_modules", "-e", "target"]);
  const setup = path.join(pool, "scripts", "setup-dev.sh");
  if (!WIN && fs.existsSync(setup) && (!fs.existsSync(path.join(pool, ".venv-dev")) || !fs.existsSync(fidelityPython(pool)))) spawnSync("sh", [setup], { cwd: pool, stdio: "ignore", windowsHide: true });
  return true;
}

/** Point the cargo steps of a run at the warm target (see warmTarget). */
export function useWarmTarget(r) {
  const t = warmTarget(r.env);
  r.env.CARGO_TARGET_DIR = t.dir; r.targetSource = t.source;
}

const STEP_CLASSES = [["cargo test workspace", /^cargo test workspace/], ["cargo test", /^cargo test /], ["cargo clippy", /^cargo clippy/], ["cargo fmt", /^(cargo fmt|rustfmt)/], ["guards", /^guards/], ["script tests", /^script tests/]];
/** The class of a step by its name, as the limits are kept ("ui e2e (12 files)" is "ui e2e"); null for a step with no class. */
export const stepClass = (name) => STEP_CLASSES.find(([, re]) => re.test(name))?.[0] ?? null;

export const LIMIT_FLOOR_MS = 5 * MIN, LIMIT_CEIL_MS = 60 * MIN, LIMIT_SAMPLES = 5;
/**
 * Step limits from past reports: per class of step, 2.5 x the p95 (nearest rank) of its passing, non-cached runs, between a floor and a
 * ceiling, and only from `minSamples` runs up. `texts` are verify reports. Map(class -> { ms, n, p95 }) with p95 in ms.
 */
export function deriveTimeouts(texts, { floorMs = LIMIT_FLOOR_MS, ceilMs = LIMIT_CEIL_MS, minSamples = LIMIT_SAMPLES } = {}) {
  const by = new Map();
  for (const text of texts) {
    for (const m of text.matchAll(/^\| \d+ \| ([^|]+?) \| 0 \| ([\d.]+) s \| pass[^|]*\|/gm)) {
      const cls = stepClass(m[1]), secs = +m[2];
      if (cls && secs > 0) by.set(cls, [...(by.get(cls) ?? []), secs * 1000]);
    }
  }
  const out = new Map();
  for (const [cls, ms] of by) {
    if (ms.length < minSamples) continue;
    const p95 = ms.sort((a, b) => a - b)[Math.ceil(0.95 * ms.length) - 1];
    out.set(cls, { ms: Math.min(ceilMs, Math.max(floorMs, Math.round(2.5 * p95))), n: ms.length, p95 });
  }
  return out;
}

/** deriveTimeouts over the newest reports in `dir` (the reports folder). */
export function stepTimeouts(dir, keep = 400) {
  const files = fs.readdirSync(dir).filter((f) => /^\d{4}-\d\d-\d\dT[\d-]+\.md$/.test(f)).sort().slice(-keep);
  return deriveTimeouts(files.map((f) => { try { return fs.readFileSync(path.join(dir, f), "utf8"); } catch { return ""; } }));
}

const lengthOf = (ms) => (ms < 60_000 ? `${(ms / 1000).toFixed(1)} s` : `${(ms / MIN).toFixed(1)} min`);

// ---------------------------------------------------------------- known reds (ticket 110)

/** The list of tests that fail on a base commit, for the orchestrator to read before it dispatches or merges. */
export const knownRedFile = (dir) => process.env.VERIFY_KNOWN_RED ?? path.join(dir, "known-red.json");

export function readKnownRed(file) {
  try { const v = JSON.parse(fs.readFileSync(file, "utf8")); return Array.isArray(v) ? v : []; } catch { return []; }
}

/** Add entries { where, test, kind, base, report } (refreshing `last_seen` of ones already listed); entries unseen for 30 days drop out. */
export function recordKnownRed(file, entries, now = new Date()) {
  const cutoff = now.getTime() - 30 * 86_400_000, all = readKnownRed(file).filter((e) => Date.parse(e.last_seen ?? e.since ?? 0) >= cutoff);
  const key = (x) => `${x.where}::${x.test}::${x.base}`;
  for (const e of entries) {
    const old = all.find((x) => key(x) === key(e));
    if (old) Object.assign(old, e, { since: old.since, last_seen: now.toISOString() });
    else all.push({ ...e, since: now.toISOString(), last_seen: now.toISOString() });
  }
  fs.mkdirSync(path.dirname(file), { recursive: true });
  const tmp = `${file}.${process.pid}.tmp`;
  fs.writeFileSync(tmp, `${JSON.stringify(all, null, 2)}\n`);
  fs.renameSync(tmp, file);
}

// ---------------------------------------------------------------- the run ledger (ticket 588)

const LEDGER = "ledger.jsonl";

/** A hash of the paths a run's checks were planned from: two runs with the same hash asked the same question. */
export function pathsHash(files) {
  return createHash("sha256").update([...files].sort().join("\n")).digest("hex").slice(0, 16);
}

/** Every parsed line of <dir>/ledger.jsonl in append order; a missing file is an empty ledger and a torn line is skipped. */
export function readLedger(dir) {
  let text;
  try { text = fs.readFileSync(path.join(dir, LEDGER), "utf8"); } catch { return []; }
  return text.split(/\r?\n/).flatMap((l) => { if (!l) return []; try { const e = JSON.parse(l); return e && typeof e === "object" ? [e] : []; } catch { return []; } });
}

/** Append one run's line to the ledger (caller catches: the report is already written, the ledger is advisory). */
export function appendLedger(dir, entry) {
  fs.mkdirSync(dir, { recursive: true });
  fs.appendFileSync(path.join(dir, LEDGER), `${JSON.stringify(entry)}\n`, "utf8");
}

/**
 * What a run was, against the previous run on its branch (docs/design/subagent-performance.md, metric 6): the five
 * classes of the ticket, plus honest extras for what they do not name — a moved base that also changed the selection,
 * a same-head run whose paths differ, and a dirty tree, which is never identical work.
 */
export function runClass(e, prev) {
  if (!prev) return "first";
  if (e.head !== prev.head) return prev.verdict === "pass" ? "new head after PASS" : "new head after FAIL";
  if (e.base !== prev.base) return e.paths === prev.paths ? "base moved, same paths" : "base moved, different paths";
  if (e.paths !== prev.paths) return "same head and base, different paths";
  if (e.dirty || prev.dirty) return "same head and base, dirty tree";
  return "same head and base";
}

/** Every ledger entry with its `class` against the previous entry on its branch; file order is time order. */
export function classifyRuns(entries) {
  const last = new Map();
  return entries.map((e) => {
    const prev = last.get(e.branch) ?? null;
    last.set(e.branch, e);
    return { ...e, class: runClass(e, prev) };
  });
}

/** The latest earlier clean PASS for the same mode, head, base and paths hash, or null: a dirty run is never identical work. */
export function samePass(entries, { mode, head, base, paths }) {
  for (let i = entries.length - 1; i >= 0; i--) {
    const e = entries[i];
    if (e.mode === mode && e.head === head && e.base === base && e.paths === paths && e.verdict === "pass" && e.dirty !== true) return e;
  }
  return null;
}

/** Before the first step: one line when this exact gate already passed on a clean tree (a dirty run never matches). The run still goes ahead; this slice only reports the repeat. */
export function warnIdentical(r) {
  if (r.dirtyStart) return;
  const hit = samePass(readLedger(path.dirname(r.report)), { mode: r.mode, head: r.headSha, base: r.baseSha, paths: r.pathsHash });
  if (hit) process.stdout.write(`note: the same head, base and paths passed before: ${String(hit.report ?? hit.when).replaceAll("\\", "/")}\n`);
}

const queuedSeconds = (q) => (q === undefined || q === null || q === "" || !Number.isFinite(Number(q)) ? null : Number(q));

/** The one JSON line a finished run appends to ledger.jsonl; its verdict is the report headline write() set. */
export function ledgerEntry(r, now = Date.now()) {
  return {
    when: r.id, report: r.report.replaceAll("\\", "/"), seconds: Math.round((now - r.t0) / 1000),
    mode: r.mode, verdict: r.verdict === "PASS" ? "pass" : "fail", branch: r.branch,
    head: r.headSha ?? null, dirty: r.dirty === true, base: r.baseSha ?? null,
    ticket: r.flags.ticket === undefined ? null : Number(r.flags.ticket),
    paths: r.pathsHash ?? null,
    // Seconds this gate waited for its slot (the run's own seconds leave it out); null when it took no slot here.
    queued: queuedSeconds(r.queued ?? process.env.VERIFY_QUEUED_S),
    steps: r.steps.map((s) => ({ name: s.name, exit: s.code, seconds: +(s.ms / 1000).toFixed(1), cached: !!s.cached, ...(s.load ? { load: s.load } : {}) })),
  };
}

const CLASS_ORDER = ["first", "new head after PASS", "new head after FAIL", "base moved, same paths", "base moved, different paths", "same head and base, different paths", "same head and base, dirty tree", "same head and base"];
const medianOf = (xs) => { if (!xs.length) return 0; const s = [...xs].sort((a, b) => a - b), m = s.length >> 1; return s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2; };
const p90Of = (xs) => (xs.length ? [...xs].sort((a, b) => a - b)[Math.ceil(0.9 * xs.length) - 1] : 0);

/** One day's runs with totals and each run's class; classes read the whole ledger, so a run whose branch last ran yesterday still classes against that run. */
export function statsFor(dir, day) {
  const rows = classifyRuns(readLedger(dir)).filter((e) => String(e.when ?? "").startsWith(day));
  const secs = rows.map((e) => e.seconds).filter((n) => Number.isFinite(n));
  const verdicts = { pass: 0, fail: 0 }, byClass = new Map();
  for (const e of rows) {
    verdicts[e.verdict === "pass" ? "pass" : "fail"]++;
    const c = byClass.get(e.class) ?? { runs: 0, seconds: 0 };
    c.runs++; c.seconds += Number.isFinite(e.seconds) ? e.seconds : 0;
    byClass.set(e.class, c);
  }
  return { day, runs: rows.length, seconds: secs.reduce((a, b) => a + b, 0), median: medianOf(secs), p90: p90Of(secs), verdicts, byClass, rows };
}

/** `stats [--day YYYY-MM-DD]`: the day's gate runs and the re-run table (today when --day is omitted). */
export function statsMain(argv) {
  let day;
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--day") day = argv[++i];
    else { console.error(`unknown argument ${argv[i]}\nusage: node scripts/verify.mjs stats [--day YYYY-MM-DD]`); return 64; }
  }
  day ??= stamp().slice(0, 10);
  if (!/^\d{4}-\d{2}-\d{2}$/.test(day)) { console.error(`--day ${day} is not YYYY-MM-DD`); return 64; }
  const s = statsFor(reportsDir(), day);
  if (!s.runs) { console.log(`verify stats ${day}: 0 runs`); return 0; }
  const sec = (n) => `${Math.round(n)} s`;
  console.log(`verify stats ${day}: ${s.runs} runs, ${sec(s.seconds)} total, median ${sec(s.median)}, p90 ${sec(s.p90)}; verdicts: ${s.verdicts.pass} pass, ${s.verdicts.fail} fail`);
  console.log("", "| Class | Runs | Seconds |", "|---|---:|---:|");
  const rank = (c) => { const i = CLASS_ORDER.indexOf(c); return i < 0 ? CLASS_ORDER.length : i; };
  for (const [c, v] of [...s.byClass].sort((a, b) => rank(a[0]) - rank(b[0]) || a[0].localeCompare(b[0]))) console.log(`| ${c} | ${v.runs} | ${Math.round(v.seconds)} |`);
  console.log("", "| When | Branch | Mode | Head | Verdict | Seconds | Class |", "|---|---|---|---|---|---:|---|");
  for (const e of s.rows) console.log(`| ${String(e.when).slice(11).replaceAll("-", ":")} | ${e.branch} | ${e.mode} | ${String(e.head ?? "").slice(0, 12)} | ${e.verdict} | ${sec(Number.isFinite(e.seconds) ? e.seconds : 0)} | ${e.class} |`);
  return 0;
}

// ---------------------------------------------------------------- processes

let current = null; // the running child, killed on Ctrl+C

/** A synchronous command: { code, out, err }, never throws (a missing binary is code 1 and the error in err). */
const sh = (c, a, o = {}) => {
  const r = spawnSync(c, a, { encoding: "utf8", windowsHide: true, maxBuffer: 1 << 28, ...o });
  return { code: r.status ?? 1, out: (r.stdout ?? "").trim(), err: (r.stderr ?? r.error?.message ?? "").trim() };
};
const cleanups = [];
const registeredChildren = new Set();

export function registerChild(child) { if (child?.pid) registeredChildren.add(child.pid); return child; }
export function cleanupRegisteredChild(child) {
  if (!child?.pid || !registeredChildren.delete(child.pid)) return;
  killTree(child.pid);
}
export function cleanupRegisteredChildren() {
  for (const pid of [...registeredChildren]) cleanupRegisteredChild({ pid });
}

/** Kill a process and everything it started. Windows: taskkill /T /F, hidden. */
export function killTree(pid) {
  if (!pid) return;
  if (WIN) spawnSync("taskkill", ["/PID", String(pid), "/T", "/F"], { stdio: "ignore", windowsHide: true });
  else { try { process.kill(-pid, "SIGKILL"); } catch { try { process.kill(pid, "SIGKILL"); } catch {} } }
}


// ---------------------------------------------------------------- one gate per pair of trees (ticket 97)

/**
 * The key of a touched gate: the tree of its base commit and the tree of its head, plus the node version. The plan reads only the diff
 * between those two trees and the head tree itself (the gate's own scripts are in it), so any two runs with the same pair are the
 * same gate, whatever commits, merges or rebases got them there.
 */
export function treeKey(root, base, head = "HEAD", node = process.version) {
  const tree = (ref) => sh("git", ["-C", root, "rev-parse", "--verify", `${ref}^{tree}`]).out;
  const baseTree = tree(base), headTree = tree(head);
  return { key: createHash("sha256").update(JSON.stringify({ baseTree, headTree, node })).digest("hex").slice(0, 40), baseTree, headTree };
}

function inputGateKey(root, base, env = process.env) {
  try {
    const p = repoPlan(root, base, { env });
    return { key: gateInputKey(root, p, { tools: toolVersions(env) }) };
  } catch { return null; }
}

const greenDir = (r) => path.join(path.dirname(r.report), "tree-green");
const gitClean = (root) => sh("git", ["-C", root, "status", "--porcelain"]).out === "";

/**
 * Whether a gate may check HEAD out somewhere else (the second runner, the warm pool, a split): no tracked file differs from it. An
 * untracked file is not in the commit, so it does not keep the gate here (Nov 23: a stray HANDOFF.md queued a push 1518 s on the Mac);
 * it is named as not checked instead. The tree-green cache still asks for a wholly clean tree (gitClean).
 */
export function commitGateable(root, say = (m) => console.log(m)) {
  const lines = sh("git", ["-C", root, "status", "--porcelain", "--untracked-files=all"]).out.split("\n").filter(Boolean);
  if (lines.some((l) => !l.startsWith("?? "))) return false;
  const loose = lines.map((l) => l.slice(3));
  if (loose.length) say(`gate: ${loose.length} untracked file(s) are not in the commit and are not checked: ${loose.slice(0, 5).join(", ")}${loose.length > 5 ? ` and ${loose.length - 5} more` : ""}`);
  return true;
}

/** The changed paths that are real content: a build that rewrites a tracked file with other line endings only (tauri-build's schemas) is not a change. */
function dirtyFiles(root = ROOT) {
  const git = (...a) => sh("git", a, { cwd: root }).out;
  return git("status", "--porcelain").split("\n").filter(Boolean)
    .filter((l) => l.startsWith("??") || sh("git", ["diff", "--quiet", "HEAD", "--", l.slice(3)], { cwd: root }).code !== 0);
}

/** Does this run ask for the full touched gate (so its result stands for the pair of trees, and a stored one may stand for it)? */
const wholeGate = (r) => r.mode === "touched" && !r.flags["no-cache"] && !r.flags["defer-big"] && (r.flags.checks ?? "all") === "all";

/** A green report stored for `key` that still reads PASS, or null. */
function findGreen(r, key) {
  try {
    const hit = JSON.parse(fs.readFileSync(path.join(greenDir(r), `${key}.json`), "utf8"));
    return fs.readFileSync(hit.report, "utf8").startsWith("# Verify report: touched, PASS") ? hit : null;
  } catch { return null; }
}

/**
 * Reuse the green report of the same pair of trees: when it exists, the run records one passing step that names the report and runs
 * nothing. Only for a whole touched gate on a clean checkout (an uncommitted edit is not the head tree); --no-cache, --checks and
 * --defer-big always run. Returns true when it reused a report; otherwise remembers the key so recordGreen can store this run.
 */
export async function tryReuse(r, root = ROOT) {
  r.treeKey = null;
  if (!wholeGate(r) || !gitClean(root)) return false;
  const k = inputGateKey(root, r.baseSha, r.env);
  if (!k?.key) return false;
  r.treeKey = k;
  const hit = findGreen(r, k.key);
  if (!hit) return false;
  r.reused = hit;
  await r.inline("reuse the green report of the same inputs", async () => ({ ok: true, facts: [`reused: the touched gate of ${hit.id} passed with the same selected checks and input contents, at ${hit.head?.slice(0, 12) ?? "?"} on ${hit.branch ?? "?"}: ${hit.report.replaceAll("\\", "/")}`, "a merge outside those inputs does not invalidate it; --no-cache runs the gate again"] }));
  r.notes.push(`reused the green report ${hit.id} (same selected inputs): no check ran in this run`);
  r.notProved.push(`any check in this run: it reused the report ${hit.id}, which covers the same selected inputs; that report's own list of what it did not prove applies`);
  return true;
}

/** Store a finished green whole-gate run under its selected inputs so the next equivalent gate can reuse it. Returns true when stored. */
export function recordGreen(r, reportFile, root = ROOT) {
  if (r.verdict !== "PASS" || r.reused || !wholeGate(r)) return false;
  try {
    const k = r.treeKey ?? (gitClean(root) ? inputGateKey(root, r.baseSha, r.env) : null);
    if (!k?.key) return false;
    fs.mkdirSync(greenDir(r), { recursive: true });
    const head = sh("git", ["-C", root, "rev-parse", "HEAD"]).out;
    fs.writeFileSync(path.join(greenDir(r), `${k.key}.json`), JSON.stringify({ id: r.id, report: reportFile, base: r.baseSha, head, branch: r.branch, inputKey: k.key, at: new Date().toISOString() }));
    // A later gate whose base is this head finds it here: baseStatus.
    fs.mkdirSync(path.join(path.dirname(r.report), "green-heads"), { recursive: true });
    fs.writeFileSync(path.join(path.dirname(r.report), "green-heads", `${head}.json`), JSON.stringify({ id: r.id, report: reportFile, head, at: new Date().toISOString() }));
    return true;
  } catch { return false; }
}

/** A copy of the environment with one PATH key (Windows spells it Path or PATH), set to `value(old)`. */
export function withPath(env, value) {
  const out = { ...env }, keys = Object.keys(out).filter((k) => k.toUpperCase() === "PATH");
  const old = keys.map((k) => out[k]).find(Boolean) ?? "";
  for (const k of keys) delete out[k];
  out.PATH = value(old);
  return out;
}


export function withSccache(env, { probe = () => spawnSync("sccache", ["--version"], { encoding: "utf8", windowsHide: true, env }), home = os.homedir(), platform = process.platform } = {}) {
  if (env.RUSTC_WRAPPER) return { env, note: `RUSTC_WRAPPER already set (${env.RUSTC_WRAPPER}); sccache not added` };
  if (env.VERIFY_NO_SCCACHE) return { env, note: "sccache off (VERIFY_NO_SCCACHE)" };
  const r = probe();
  if (r.error || r.status !== 0) return { env, note: "sccache not found: rustc runs without the shared compile cache" };
  const wrapper = platform === "win32" ? "sccache" : path.join(ROOT, "scripts", "sccache-rustc.sh");
  const out = { ...env, RUSTC_WRAPPER: wrapper };
  if (!out.SCCACHE_DIR) out.SCCACHE_DIR = platform === "win32" ? path.join(home, "AppData", "Local", "sequence-sccache") : path.join(out.XDG_CACHE_HOME ?? path.join(home, ".cache"), "sequence-sccache");
  if (!out.SCCACHE_CACHE_SIZE) out.SCCACHE_CACHE_SIZE = "20G";
  // Bare sccache refuses incremental compiles; the Unix wrapper sends those (workspace members only) to rustc.
  if (platform === "win32") out.CARGO_INCREMENTAL ??= "0";
  return { env: out, note: `rustc cache: sccache at ${out.SCCACHE_DIR}, cap ${out.SCCACHE_CACHE_SIZE}` };
}

export function baseEnv() {
  const cargoBin = path.join(os.homedir(), ".cargo", "bin");
  let env = withPath(process.env, (old) => (fs.existsSync(cargoBin) ? `${cargoBin}${path.delimiter}${old}` : old));
  env = withSccache(env).env;
  env.CARGO_BUILD_JOBS = process.env.CARGO_BUILD_JOBS ?? "1";
  env.SEQUENCE_FAKE_AGENT = "1";
  env.PYTHONDONTWRITEBYTECODE = "1";
  env.SEQUENCE_DATA = throwawayData();
  // The step parsers (counts, failing-tests summary, base-aware red) read the spec reporter. Node 23+ uses it everywhere; older node
  // prints TAP when piped, which named no failure and made every retry and quarantine read as failed. Pin it.
  if (!/--test-reporter\b/.test(env.NODE_OPTIONS ?? "")) env.NODE_OPTIONS = `${env.NODE_OPTIONS ?? ""} --test-reporter=spec`.trim();
  return withChrome(env);
}

/** macOS and Linux: the checkout's dev venv (scripts/setup-dev.sh: PyYAML and Pillow pinned) goes first on PATH for every step, so the
 *  script tests and the fake bins run its python3, not a system one without those packages. None there: PATH stays and the note says
 *  so, since tests needing them will fail. Windows: unchanged (the python on its PATH has them). */
export function withDevVenv(env, { root = ROOT, win = WIN } = {}) {
  if (win) return { env, note: null };
  const bin = path.join(root, ".venv-dev", "bin");
  if (!fs.existsSync(path.join(bin, "python3"))) return { env, note: "no .venv-dev in this checkout: the steps run python3 from PATH, and the script tests that need PyYAML, Pillow or a built seqd fail without them; run sh scripts/setup-dev.sh" };
  return { env: withPath(env, (old) => `${bin}${path.delimiter}${old}`), note: `python: ${bin} first on PATH (made by scripts/setup-dev.sh)` };
}

let throwaway = null;
/** One empty data folder for every step of this process, removed at exit: a gate never reads or writes the person's `~/.sequence`. */
export function throwawayData() {
  if (!throwaway) {
    throwaway = fs.mkdtempSync(path.join(os.tmpdir(), "seq-gate-data-"));
    process.once("exit", () => { try { fs.rmSync(throwaway, { recursive: true, force: true }); } catch {} });
  }
  return throwaway;
}

/** The Chrome every UI test launches. Most default to this platform's path; artifact-content.e2e defaults to /usr/bin/chromium,
 *  so on Windows it failed to start whenever SEQ_CHROME was unset (measured: touched on d880b7c53). An explicit SEQ_CHROME wins. */

export function withChrome(env, exists = fs.existsSync, platform = process.platform) {
  if (env.SEQ_CHROME) return env;
  const p = platform === "win32" ? "C:/Program Files/Google/Chrome/Application/chrome.exe" : platform === "darwin" ? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" : "/usr/bin/google-chrome";
  return exists(p) ? { ...env, SEQ_CHROME: p } : env;
}


/** A report id no other run holds: the second's stamp, or `<stamp>-2`, `-3`... when another gate took that second (Nov 24 2026:
 *  wt-genui's report overwrote wt-guest-link's, both 07-04-58). The run's folder is made here, exclusively, so two gates never share one. */
export function claimReportId(base, now = new Date()) {
  fs.mkdirSync(base, { recursive: true });
  const at = stamp(now);
  for (let n = 1; ; n++) {
    const id = n === 1 ? at : `${at}-${n}`;
    try { fs.mkdirSync(path.join(base, id)); return id; } catch (e) { if (e.code !== "EEXIST") throw e; }
  }
}

export class Run {
  constructor(mode, flags) {
    this.mode = mode; this.flags = flags; this.steps = []; this.notes = []; this.sections = []; this.flaky = []; this.quarantine = []; this.notProved = []; this.skipped = []; this.tiers = null;
    const base = process.env.VERIFY_REPORTS ?? (WIN ? "C:/dev/verify-reports" : path.join(os.tmpdir(), "verify-reports"));
    this.id = claimReportId(base); this.report = path.join(base, `${this.id}.md`); this.dir = path.join(base, this.id); this.knownRedFile = knownRedFile(base);
    fs.mkdirSync(path.join(this.dir, "logs"), { recursive: true });
    const dev = withDevVenv(baseEnv());
    this.env = dev.env; if (dev.note) { this.notes.push(dev.note); process.stdout.write(`${dev.note}\n`); }
    this.t0 = Date.now(); this.queued = queuedSeconds(process.env.VERIFY_QUEUED_S); this.freeMb = freeRamMb(); this.diskGb = freeDiskGb(base);
    const disk = diskWarning({ free: this.diskGb });
    if (disk) { this.notes.push(disk); process.stdout.write(`${disk}\n`); }
    this.branch = flags.branch || sh("git", ["rev-parse", "--abbrev-ref", "HEAD"], { cwd: ROOT }).out; // --branch: a detached gate checkout
    this.live(null);
  }
  get ok() { return this.steps.every((s) => s.ok); }

  /** The run's status while it goes: <dir>/live.json (LIVE_FILE in crates/core/src/factory.rs). The factory board reads it to
   *  say a ticket's check is slow or silent; write() removes it, so a folder with it and no report is a run still going. */
  live(step) {
    const file = path.join(this.dir, "live.json");
    if (step === false) return void fs.rmSync(file, { force: true });
    try { fs.writeFileSync(file, JSON.stringify({ mode: this.mode, branch: this.branch, started: this.t0, step: step ?? null, step_started: step ? Date.now() : null, pid: process.pid })); } catch {}
  }

  /** Run one command, its output to a log file; `facts(log)` returns lines for the report; `check(log, code)` may fail it.
   *  `retry` ("node" or "cargo"): a failure of a test listed open in scripts/flaky.json is run again once (retryFlaky). */
  async step(name, cmd, args, opts = {}) {
    const s = await this.run1(name, cmd, args, opts);
    // Ticket 830: a cargo step's base rerun runs in the step's own workspace (--manifest-path) and from its target dir (classifyReds).
    if (opts.rerun?.kind === "cargo") s.rerun = { ...opts.rerun, ...retryVia(args, opts) };
    if (!s.ok && opts.retry) await retryFlaky(this, s, opts.retry, opts.cwd ?? ROOT, null, todayUtc(), ROOT, retryVia(args, opts));
    return s;
  }

  /** `step` behind the result cache: when `inputs` and the command match a green run, the step is recorded as cached, not run. */
  async cachedStep(check, name, cmd, args, opts, inputs) {
    if (!this.cache || !inputs) return this.step(name, cmd, args, opts);
    const key = this.cache.key({ check, cmd, args, cwd: path.relative(ROOT, opts.cwd ?? ROOT) || ".", inputs });
    const hit = this.cache.get(key);
    if (hit) {
      const n = this.nextN(), line = [path.basename(cmd), ...args].join(" ");
      const s = { n, name, line, cwd: path.relative(ROOT, opts.cwd ?? ROOT) || ".", code: 0, at: Date.now(), ms: 0, log: null, ok: true, why: "", cached: hit, facts: [`cached: green with the same inputs and tools at report ${hit.report ?? "?"} (${hit.at ?? "?"}); --no-cache runs it`] };
      this.steps.push(s);
      process.stdout.write(`[${n}] ${name}: cached (green at ${hit.report ?? "?"})\n`);
      return s;
    }
    const s = await this.step(name, cmd, args, opts);
    if (s.ok && !s.flaky && !s.quarantined) this.cache.put(key, { report: this.id, name });
    return s;
  }

  /** The limit of a step: the caller's `cap`, or 2.5 x the p95 of past passing runs of its class (stepTimeouts) when that is shorter. */
  limit(name, cap) {
    if (this.timeouts === undefined) { try { this.timeouts = stepTimeouts(path.dirname(this.report)); } catch { this.timeouts = new Map(); } }
    const t = this.timeouts.get(stepClass(name));
    return t && t.ms < cap ? { ms: t.ms, why: ` (2.5 x the p95 of ${t.n} past runs)` } : { ms: cap, why: "" };
  }

  /** The next step number. A counter, not steps.length: tier 1 steps run at once and must not share a number or a log file. */
  nextN() { this.seq = Math.max(this.seq ?? 0, this.steps.length) + 1; return String(this.seq).padStart(2, "0"); }

  async run1(name, cmd, args, { cwd = ROOT, timeout = 30 * MIN, env = this.env, facts = () => [], check = null, rerun = null } = {}) {
    const n = this.nextN();
    const log = path.join(this.dir, "logs", `${n}-${name.replace(/[^\w.-]+/g, "-")}.log`);
    const line = [cmd === process.execPath ? "node" : cmd, ...args].map((a) => (/\s/.test(a) ? `"${a}"` : a)).join(" ");
    process.stdout.write(`[${n}] ${name}: ${line}\n`);
    this.live(name);
    const t = Date.now(), load0 = os.loadavg()[0];
    const lim = this.limit(name, timeout);
    if (path.basename(cmd, ".exe") === "cargo") healTarget(this, env);
    if (this.rcDir && path.basename(cmd, ".exe") === "cargo") env = withPath(env, (old) => `${this.rcDir}${path.delimiter}${old}`);
    const { code, timedOut, compileMs, testMs } = await execLogged(cmd, args, { cwd, env, log, limit: lim.ms, note: lim.why });
    const text = fs.readFileSync(log, "utf8");
    let ok = code === 0 && !timedOut, why = timedOut ? `timed out after ${lengthOf(lim.ms)}${lim.why}` : "";
    if (ok && check) { const c = check(text, code); if (c) { ok = false; why = c; } }
    const s = { n, name, line, cwd: path.relative(ROOT, cwd) || ".", cwdAbs: cwd, code, at: t, ms: Date.now() - t, log, ok, why, rerun, timedOut: timedOut || undefined, compileMs: compileMs ?? undefined, testMs: testMs ?? undefined, facts: (() => { try { return facts(text); } catch (e) { return [`facts: ${e.message}`]; } })() };
    if (testMs !== null && testMs !== undefined) s.facts.unshift(`compile ${(compileMs / 1000).toFixed(1)} s, test run ${(testMs / 1000).toFixed(1)} s`);
    // The 1-minute load average at start and end (0 on Windows: none recorded). The same native run took 47 s at low load, 92 to 126 s at 15 to 28.
    if (load0 > 0) { s.load = [+load0.toFixed(1), +os.loadavg()[0].toFixed(1)]; s.facts.push(`load average ${s.load[0]} -> ${s.load[1]} on ${os.availableParallelism()} cores`); }
    const cargoTest = path.basename(cmd, ".exe") === "cargo" && (args[0] === "test" || (args[0] === "nextest" && args[1] === "run"));
    if (!ok && cargoTest) {
      s.rerunCommands = redRerunCommands(text);
      for (const command of s.rerunCommands) process.stdout.write(`     rerun only the red tests: ${command}\n`);
    }
    this.steps.push(s);
    process.stdout.write(`[${n}] exit ${code}${why ? `, ${why}` : ""}, ${(s.ms / 1000).toFixed(1)} s ${ok ? "pass" : "FAIL"}\n`);
    return s;
  }

  /** A step that is not a child process (real mode); `body` returns { ok, facts, why }. */
  async inline(name, body) {
    const n = this.nextN(), t = Date.now();
    const log = path.join(this.dir, "logs", `${n}-${name.replace(/[^\w.-]+/g, "-")}.log`);
    process.stdout.write(`[${n}] ${name}\n`);
    this.live(name);
    let r;
    try { r = await body(log); } catch (e) { r = { ok: false, why: e.message.split("\n")[0], facts: [] }; fs.appendFileSync(log, `${e.stack}\n`); }
    const s = { n, name, line: "(in process)", cwd: ".", code: r.ok ? 0 : 1, ms: Date.now() - t, log, ok: r.ok, why: r.why ?? "", facts: r.facts ?? [] };
    this.steps.push(s);
    process.stdout.write(`[${n}] ${r.ok ? "pass" : "FAIL"}${s.why ? `: ${s.why}` : ""}, ${(s.ms / 1000).toFixed(1)} s\n`);
    return s;
  }

  write() {
    const git = (...a) => sh("git", a, { cwd: ROOT }).out;
    const dirty = dirtyFiles();
    this.dirty = dirty.length > 0;
    const rel = (p) => path.relative(path.dirname(this.report), p).replaceAll("\\", "/");
    const out = [];
    this.verdict = this.ok ? "PASS" : "FAIL"; // the headline; finish() takes the exit code from it
    out.push(`# Verify report: ${this.mode}, ${this.verdict}`, "");
    out.push("| | |", "|---|---|");
    out.push(`| When | ${new Date(this.t0).toString().slice(0, 24)}, ${((Date.now() - this.t0) / 1000).toFixed(0)} s |`);
    if (this.queued !== null) out.push(`| Queue wait | ${this.queued} s before the first step |`);
    out.push(`| Branch | ${git("rev-parse", "--abbrev-ref", "HEAD")} |`);
    out.push(`| Head | ${git("rev-parse", "HEAD")} (${dirty.length ? `dirty: ${dirty.length} files, so this run does not prove a commit` : "clean"}) |`);
    if (this.flags.base || ["touched", "fast", "ui", "all"].includes(this.mode)) out.push(`| Base | ${this.flags.base ?? "HEAD~1 (no --base given)"} = ${this.baseSha} |`);
    if (this.checks) out.push(`| Checks | ${this.checks} |`);
    if (this.mode === "touched" && this.tiers !== null) out.push(`| Tiers | ${!this.tiers ? "off (--no-tiers): everything ran whatever tier 1 said" : this.skipped.length ? `two; tier 2 SKIPPED: tier 1 red (${this.skipped.join(", ")})` : this.tier2n ? "two; tier 1 green, tier 2 ran" : "two; tier 1 green, no tier 2 check selected"} |`);
    if (this.baseInfo) out.push(`| Base status | ${this.baseInfo.state}: ${this.baseInfo.detail.replaceAll("|", "/")} |`);
    if (this.baseReds?.length) out.push(`| Red tests | ${this.baseReds.filter((x) => x.verdict === "already red on base").length} already red on base, ${this.baseReds.filter((x) => x.verdict !== "already red on base").length} new |`);
    out.push(`| Target dir | ${this.env.CARGO_TARGET_DIR ?? "target (default)"}${this.targetSource ? ` (${this.targetSource})` : ""}, CARGO_BUILD_JOBS=${this.env.CARGO_BUILD_JOBS} |`);
    out.push(`| Tools | node ${process.version}, ${sh("cargo", ["--version"], { env: this.env }).out || "cargo not found"} |`);
    const sccache = this.env.RUSTC_WRAPPER === "sccache" || /sccache-rustc\.sh$/.test(this.env.RUSTC_WRAPPER ?? "");
    out.push(`| Rust cache | ${sccache ? `sccache at ${this.env.SCCACHE_DIR}, cap ${this.env.SCCACHE_CACHE_SIZE}` : "none"} |`);
    out.push(`| Free RAM at start | ${this.freeMb} MB |`, `| Free disk at start | ${this.diskGb ?? "unknown"} GiB |`, "");
    out.push("## Steps", "", "| # | Step | Exit | Time | Result | Log |", "|---|---|---|---|---|---|");
    const result = (s) => (s.cached ? "cached (green earlier, same inputs)" : s.quarantine ? `non-blocking: ${s.quarantine.filter((q) => q.passed).length} passed, ${s.quarantine.filter((q) => !q.passed).length} failed` : s.ok ? (s.flaky ? `pass, flaky: ${s.flaky.length} listed test(s) passed on the retry` : "pass") : `FAIL${s.why ? `: ${s.why}` : ""}`);
    for (const s of this.steps) out.push(`| ${s.n} | ${s.name} | ${s.code} | ${(s.ms / 1000).toFixed(1)} s | ${result(s)} | ${s.log ? `[log](${rel(s.log)})` : "none"} |`);
    out.push("", "## Evidence", "");
    for (const s of this.steps) { out.push(`### ${s.n} ${s.name}`, "", `\`${s.line}\` in \`${s.cwd}\`, exit ${s.code}`, ""); for (const f of s.facts) out.push(`- ${f}`); out.push(""); }
    for (const sec of this.sections) out.push(...sec, "");
    if (this.baseReds?.length) {
      out.push("## Red tests against the base", "", `Each red tier 1 test was run again, alone, on the base ${this.baseSha.slice(0, 12)} in a temporary worktree. "already red on base" fails there too, so it is not this change's doing; "new red" passes there, is not there, or could not be checked.`, "", "| Test | Where | Step | Verdict | Detail | Log |", "|---|---|---|---|---|---|");
      for (const x of this.baseReds) out.push(`| ${x.name.replaceAll("|", "/")} | ${x.where} | ${x.step} | ${x.verdict} | ${x.detail.replaceAll("|", "/")} | ${x.log ? `[log](${rel(x.log)})` : "none"} |`);
      out.push("");
    }
    const known = readKnownRed(this.knownRedFile).filter((e) => e.base === this.baseSha);
    if (known.length) {
      out.push("## Known reds on this base", "", `Listed in ${this.knownRedFile.replaceAll("\\", "/")}: tests that fail on ${this.baseSha.slice(0, 12)} itself, so a red of one of them in this run is not this change's doing.`, "", "| Test | Where | Since | Last seen | Report |", "|---|---|---|---|---|");
      for (const e of known) out.push(`| ${String(e.test).replaceAll("|", "/")} | ${e.where} | ${String(e.since ?? "").slice(0, 10)} | ${String(e.last_seen ?? "").slice(0, 10)} | ${e.report ?? ""} |`);
      out.push("");
    }
    if (this.flaky.length) {
      out.push("## Flaky", "", `Listed open in ${FLAKY_FILE}, failed, then passed when run again alone. A test that fails twice fails the run.`, "", "| Test | Where | Reason | Owner | Since |", "|---|---|---|---|---|");
      for (const e of this.flaky) out.push(`| ${e.name.replaceAll("|", "/")} | ${e.file ?? e.package} | ${e.reason.replaceAll("|", "/")} | ${e.owner} | ${e.date} |`);
      out.push("");
    }
    if (this.quarantine.length) {
      out.push("## Quarantined", "", `Listed quarantined in ${FLAKY_FILE} with the ticket that fixes each. They are non-blocking: left out of the blocking test step, run in a step of their own, and reported here; a failure below does not fail the run.`, "", "| Test | Where | Ticket | Since | Outcome |", "|---|---|---|---|---|");
      for (const q of this.quarantine) out.push(`| ${q.name.replaceAll("|", "/")} | ${q.file ?? q.package} | ${q.ticket} | ${q.date} | ${q.passed ? "passed" : "FAILED (non-blocking)"} |`);
      out.push("");
    }
    if (this.notes.length) { out.push("## Notes", ""); for (const n of this.notes) out.push(`- ${n}`); out.push(""); }
    out.push("## Not proved by this run", "");
    for (const n of [...NOT_PROVED[this.mode], ...this.notProved]) out.push(`- ${n}`);
    fs.writeFileSync(this.report, `${out.join("\n")}\n`, "utf8");
    this.live(false);
    return this.report;
  }
}

const RAN_NONE = "the retry ran 0 tests";
/** A step's run context for its flaky retry: the --manifest-path it ran with (null for the root workspace) and its env. */
export const retryVia = (args, opts = {}) => {
  const i = args.indexOf("--manifest-path"), eq = args.find((a) => a.startsWith("--manifest-path="));
  return { manifest: i >= 0 ? args[i + 1] : eq ? eq.slice("--manifest-path=".length) : null, env: opts.env };
};

/**
 * A failed test step whose failures are all listed in scripts/flaky.json: the open ones run again, alone, once; the quarantined ones
 * (ticket 97) are not run again and do not block. Every retry passes: the step passes and the report lists the open tests as flaky and
 * the quarantined ones under Quarantined. Any retry fails, or any failure is not listed, or the log's failures cannot all be named (a
 * build error, a crash, counts that do not add up): the step stays failed. Never more than one retry. `root` is the checkout whose
 * list and paths are read (tests pass a throwaway one). `via` is the failed step's run context (retryVia): a cargo retry runs in the
 * same workspace (--manifest-path) and target dir as the step, or a native test runs against the root workspace and 0 tests run
 * (ticket 816). A retry that runs 0 tests says the retry could not run: never a pass, never "a real failure"; the step stays failed.
 */
export async function retryFlaky(r, s, kind, cwd, entries = null, today = todayUtc(), root = ROOT, via = {}) {
  const text = s.log ? fs.readFileSync(s.log, "utf8") : "";
  let failures, counted;
  if (kind === "node") {
    failures = failedNodeTests(text).map((x) => ({ ...x, file: path.relative(root, path.resolve(cwd, x.file)).replaceAll("\\", "/") }));
    counted = nodeTests(text)?.fail ?? -1;
  } else {
    const t = cargoTests(text); failures = t.failures.map((name) => ({ name })); counted = t.failed;
    // A listed failure is excused only when the run is whole: a binary that never reported may hide a real red (ticket 732).
    const gap = cargoIncomplete(text);
    if (gap) { s.facts.push(`not excused: ${gap}`); s.why = [s.why, gap].filter(Boolean).join("; "); return; }
  }
  if (!failures.length || failures.length !== counted) return;
  let list;
  try { list = entries ?? [...openEntries(root), ...quarantinedEntries(root)]; } catch (e) { s.facts.push(`not retried: ${e.message}`); return; }
  const split = splitQuarantined(failures, list, kind), quarantined = split.quarantined;
  const { retry, real, expired } = retryPlan(split.rest, list.filter((e) => e.status !== "quarantined"), kind, today);
  if (expired.length) {
    // An entry past its expiry buys no more retries: its failure stands until the test is fixed or the entry is renewed with a reason.
    const lines = expired.map((e) => `expired flaky: ${e.name}: fix or renew with a reason (expired ${e.expires}, owner ${e.owner}; ${FLAKY_FILE})`);
    s.facts.push(...lines); s.why = [s.why, ...lines].filter(Boolean).join("; ");
    return;
  }
  if (real.length || (!retry.length && !quarantined.length)) { if (retry.length || quarantined.length) s.facts.push(`not retried: ${real.length} failure(s) not in ${FLAKY_FILE}`); return; }
  for (const e of retry) {
    const label = `retry once (listed flaky): ${e.name.slice(0, 70)}`;
    const x = kind === "node"
      ? await r.run1(label, process.execPath, ["--test", "--test-concurrency=1", `--test-name-pattern=${namePattern(e.name)}`, path.relative(cwd, path.join(root, e.file))], { cwd, facts: nodeFacts, check: (l) => { const t = nodeTests(l); return !t || t.pass + t.fail === 0 ? RAN_NONE : t.pass < 1 || t.fail ? "the retry did not pass" : null; } })
      : await r.run1(label, "cargo", ["test", ...(via.manifest ? ["--manifest-path", via.manifest] : []), "-p", e.package, "--no-fail-fast", "--", "--exact", e.name], { cwd, env: via.env ?? r.env, timeout: 60 * MIN, facts: cargoTestFacts, check: (l) => { const t = cargoTests(l); return t.passed + t.failed === 0 ? RAN_NONE : t.failed || t.passed < 1 ? "the retry did not pass" : null; } });
    // Read the log, not x.why: run1 checks only a run that exited 0, and a cargo that cannot find the package exits 101 with 0 tests.
    const l = x.log && fs.existsSync(x.log) ? fs.readFileSync(x.log, "utf8") : "", nt = nodeTests(l), ran = kind === "node" ? (nt ? nt.pass + nt.fail : 0) : cargoTests(l).passed + cargoTests(l).failed;
    if (x.timedOut) {
      const why = `${e.name}: the retry timed out (step ${x.n}: ${x.why}), so it says nothing about the test; the step stays failed`;
      s.facts.push(why); s.why = [s.why, why].filter(Boolean).join("; ");
      return;
    }
    if (ran === 0) {
      const why = `${e.name}: the retry could not run: it ran 0 tests (step ${x.n}${x.why && x.why !== RAN_NONE ? `, ${x.why}` : ""}), so it says nothing about the test; the step stays failed`;
      s.facts.push(why); s.why = [s.why, why].filter(Boolean).join("; ");
      return;
    }
    if (!x.ok) { s.facts.push(`${e.name}: failed again on the retry (step ${x.n}): a real failure`); return; }
  }
  s.ok = true; s.why = "";
  if (retry.length) {
    s.flaky = retry; r.flaky.push(...retry);
    s.facts.push(`flaky: ${retry.map((e) => e.name).join("; ")} failed, then passed alone (listed in ${FLAKY_FILE})`);
    process.stdout.write(`     flaky: ${retry.length} listed test(s) passed on the retry; step ${s.n} passes\n`);
  }
  if (quarantined.length) {
    s.quarantined = quarantined; r.quarantine.push(...quarantined.map((e) => ({ ...e, passed: false })));
    s.facts.push(...quarantined.map((e) => `quarantined: ${e.name} failed (ticket ${e.ticket}, since ${e.date}); non-blocking, not retried (${FLAKY_FILE})`));
    process.stdout.write(`     quarantined: ${quarantined.length} failed test(s) are non-blocking; step ${s.n} passes\n`);
  }
}



/// ---------------------------------------------------------------- prerequisites, the base's status, red tests against the base (tickets 109 and 110)

/** Calls `onFire` once after `limit` ms of awake time. A tick that arrives much later than `tickMs` means the machine slept
 * (a closed lid pauses every process, the test included), so that gap counts as one tick, not as step time: a bare setTimeout
 * counts the sleep on macOS and killed a healthy cargo step the moment the Mac woke (Nov 21 2026, 70 minutes asleep). */
export function awakeTimer(limit, onFire, { tickMs = Math.max(50, Math.min(5000, Math.floor(limit / 10))), now = Date.now, every = setInterval, stop = clearInterval } = {}) {
  const gapMs = Math.max(4 * tickMs, 30_000);
  let last = now(), awake = 0, done = false;
  const id = every(() => {
    const t = now(), d = t - last; last = t;
    awake += d > gapMs ? tickMs : d;
    if (!done && awake >= limit) { done = true; stop(id); onFire(); }
  }, tickMs);
  id?.unref?.();
  return { clear: () => { done = true; stop(id); } };
}

/** Run a command with its output in `log`; after `limit` ms of awake time (awakeTimer) its whole tree is killed. Resolves { code, timedOut }. */
export function cargoTestStart(line) {
  return /^\s*(Starting \d+ tests? across|Running \S|Doc-tests \S)/.test(line);
}

function execLogged(cmd, args, { cwd, env, log, limit, note = "" }) {
  const fd = fs.openSync(log, "w");
  return new Promise((ok) => {
    let child, timedOut = false, testStarted = null, pending = "";
    const started = Date.now(), cargo = path.basename(cmd, ".exe") === "cargo";
    const feed = (chunk) => {
      fs.writeSync(fd, chunk);
      if (!cargo || testStarted !== null) return;
      pending += chunk.toString();
      const lines = pending.split(/\r?\n/);
      pending = lines.pop() ?? "";
      if (lines.some(cargoTestStart)) testStarted = Date.now();
    };
    try { child = spawn(cmd, args, { cwd, env, stdio: ["ignore", "pipe", "pipe"], windowsHide: true, detached: !WIN }); }
    catch (e) { fs.writeSync(fd, `spawn failed: ${e.message}\n`); fs.closeSync(fd); return ok({ code: 127, timedOut }); }
    child.stdout.on("data", feed);
    child.stderr.on("data", feed);
    current = registerChild(child);
    const timer = awakeTimer(limit, () => { timedOut = true; fs.writeSync(fd, `\nverify: timed out after ${lengthOf(limit)}${note}, killing the tree\n`); killTree(child.pid); });
    child.on("error", (e) => { fs.writeSync(fd, `spawn failed: ${e.message}\n`); });
    child.on("close", (c) => {
      if (cargo && testStarted === null && cargoTestStart(pending)) testStarted = Date.now();
      timer.clear(); cleanupRegisteredChild(child); current = null;
      const end = Date.now(), compileMs = cargo ? (testStarted ?? end) - started : null, testMs = cargo && testStarted !== null ? end - testStarted : null;
      fs.closeSync(fd); ok({ code: c ?? 1, timedOut, compileMs, testMs });
    });
  });
}

/** MB the OS can hand out now from `vm_stat` output: free + inactive + purgeable + speculative pages times the page size in
 * its header. null when a line is missing. macOS only: os.freemem() there counts free pages alone, so a 24 GB Mac with
 * 11 GB reclaimable read 445 MB and every gate stalled (ticket 739). */
export function vmStatAvailableMb(text) {
  const size = Number(/page size of (\d+) bytes/.exec(text)?.[1]);
  const pages = ["free", "inactive", "purgeable", "speculative"].map((k) => Number(new RegExp(`^Pages ${k}:\\s+(\\d+)\\.`, "m").exec(text)?.[1]));
  if (!size || pages.some((n) => !Number.isFinite(n))) return null;
  return Math.round((pages.reduce((a, b) => a + b, 0) * size) / 2 ** 20);
}

/** Available RAM in MB: vm_stat on macOS (says so and uses os.freemem() if vm_stat fails), os.freemem() elsewhere. */
export function freeRamMb({ platform = process.platform, vmStat = () => spawnSync("vm_stat", { encoding: "utf8", windowsHide: true }), freemem = () => os.freemem(), say = (m) => process.stderr.write(`${m}\n`) } = {}) {
  if (platform === "darwin") {
    const r = vmStat();
    const mb = r.status === 0 ? vmStatAvailableMb(r.stdout ?? "") : null;
    if (mb !== null) return mb;
    say(`verify: vm_stat failed or unreadable (status ${r.status}${r.error ? `, ${r.error.message}` : ""}): using os.freemem(), which leaves out reclaimable pages`);
  }
  return Math.round(freemem() / 2 ** 20);
}

/** Wait while free RAM is under `minMb`, polling, for up to `waitMs`. { ok, freeMb, waitedMs, waited }. */
export async function waitForRam({ minMb, waitMs, free = () => freeRamMb(), sleep = (ms) => new Promise((ok) => setTimeout(ok, ms)), now = Date.now, pollMs = 15_000, say = () => {} }) {
  const t0 = now();
  let f = free(), waited = false;
  while (f < minMb) {
    if (now() - t0 >= waitMs) return { ok: false, freeMb: f, waitedMs: now() - t0, waited };
    if (!waited) { say(`only ${f} MB of RAM free, needs ${minMb} MB: waiting up to ${Math.round(waitMs / MIN)} min`); waited = true; }
    await sleep(pollMs);
    f = free();
  }
  return { ok: true, freeMb: f, waitedMs: now() - t0, waited };
}

/** What is known of the base commit: recorded green (a touched gate passed with it as its head), known reds on it, or nothing. */
export function baseStatus(r) {
  const dir = path.dirname(r.report);
  try {
    const hit = JSON.parse(fs.readFileSync(path.join(dir, "green-heads", `${r.baseSha}.json`), "utf8"));
    if (fs.readFileSync(hit.report, "utf8").startsWith("# Verify report: touched, PASS")) return { state: "green", detail: `recorded green: the touched gate ${hit.id} passed with this commit as its head`, reds: [] };
  } catch {}
  const reds = readKnownRed(r.knownRedFile ?? knownRedFile(dir)).filter((e) => e.base === r.baseSha);
  if (reds.length) return { state: "known-red", detail: `known reds on this base: ${reds.map((e) => e.test).join("; ")}`, reds };
  return { state: "unknown", detail: "not recorded green and no known reds on file; a red test is run again on the base to tell whose it is", reds: [] };
}

/**
 * What a gate needs before its first step, checked in seconds: free RAM for anything that compiles
 * (held up to --ram-wait minutes, then refused). Each failure is one step with
 * one plain line that says how to fix it, so a missing prerequisite costs seconds, not the long step it would have broken. Returns true
 * when the gate may go on. Also records what is known of the base (baseStatus). `o` replaces the machine for tests.
 */
export async function gatePrereq(r, p, want, o = {}) {
  const sel = (cs) => cs.some((c) => p.selected[c] && want(c));
  r.baseInfo = baseStatus(r);
  if (r.baseInfo.state !== "green") r.notes.push(`base ${r.baseSha.slice(0, 12)}: ${r.baseInfo.detail}`);
  const missing = [];
  const exists = o.exists ?? fs.existsSync;
  if (sel(["fidelity tests"]) && !exists(o.fidelityPython ?? fidelityPython())) missing.push(["fidelity venv", WIN ? "tools/fidelity/.venv is missing: run `py -3.13 -m venv tools/fidelity/.venv` and `tools/fidelity/.venv/Scripts/python -m pip install -r tools/fidelity/requirements.txt` in this worktree, then run the gate again" : "tools/fidelity/.venv is missing: run `sh scripts/setup-dev.sh` in this worktree (it links the per-machine venv), then run the gate again"]);
  if (!missing.length && sel(HEAVY_CHECKS)) {
    const minMb = o.minMb ?? Number(r.flags["min-free-mb"] ?? process.env.VERIFY_MIN_FREE_MB ?? MIN_FREE_MB);
    const waitMs = o.waitMs ?? Number(r.flags["ram-wait"] ?? process.env.VERIFY_RAM_WAIT_MIN ?? 10) * MIN;
    const w = await waitForRam({ minMb, waitMs, free: o.free, sleep: o.sleep, now: o.now, pollMs: o.pollMs, say: (m) => { process.stdout.write(`     ${m}\n`); r.live("waiting for free RAM"); } });
    if (w.waited && w.ok) r.notes.push(`waited ${lengthOf(w.waitedMs)} for free RAM (${minMb} MB needed, ${w.freeMb} MB free when it went on)`);
    if (!w.ok) missing.push(["free RAM", `only ${w.freeMb} MB of RAM free after waiting ${Math.round(waitMs / MIN)} min (needs ${minMb} MB): close something heavy, or pass --min-free-mb 0 to run anyway`]);
  }
  for (const [name, line] of missing) {
    process.stdout.write(`prerequisite missing: ${line}\n`);
    await r.inline(`prerequisite: ${name}`, async () => ({ ok: false, why: line, facts: [] }));
  }
  return !missing.length;
}

/** Run one rerun on the base (a test, or npm ci); its output goes to a log of its own, not a step of the gate. */
/** A cargo run on the base gets its own target dir: test binaries bake env!("CARGO_MANIFEST_DIR"), and cargo does not rebuild them when
 *  only that path changes, so sharing the gate's warm dir leaves binaries that read the deleted base worktree. */
export function baseRunEnv(env, cmd) {
  return cmd === "cargo" && env.CARGO_TARGET_DIR ? { ...env, CARGO_TARGET_DIR: `${env.CARGO_TARGET_DIR}-base` } : env;
}

/**
 * Ticket 830: the package of each failed test of a cargo test log, in the log's order: [{ name, pkg }]. A step over several packages
 * names the binary of a failure in its "Running <src> (.../deps/<crate>-<hash>)" line; the package is the one cargo itself prints for
 * that binary ("to rerun pass `-p <package> --test <name>`": an integration test's binary is named after its file, not its package).
 * A log without that line: the package of the nearest "unittests" binary at or before it, its crate name with dashes. null: no binary.
 */
export function cargoFailurePackages(log) {
  // nextest names each failure's binary on its own line ("FAIL [0.01s] (3/9) seq-id::registry <test>"; a lib is just the package), in
  // the order cargoTests lists the failures, so the package is the binary id up to "::".
  if (nextestSummary(log)) {
    const rows = [];
    for (const m of log.matchAll(/^\s*(?:FAIL|TIMEOUT|SIGABRT|SIGSEGV|SIGKILL|ABORT|LEAK-FAIL)\s+\[[^\]]*\]\s+(?:\(\s*\d+\/\d+\)\s+)?(\S+)\s+(\S+)/gm)) if (!rows.some((x) => x.name === m[2])) rows.push({ name: m[2], pkg: m[1].split("::")[0] });
    return rows;
  }
  const rows = [];
  let bin = null, unit = null;
  for (const line of log.split("\n")) {
    const run = line.match(/^ +Running (.+?) [(](.+)[)]\r?$/), failed = line.match(/^test (\S+) \.\.\. FAILED$/), hint = line.match(/to rerun pass `-p (\S+)/);
    if (run) {
      const crate = run[2].replaceAll("\\", "/").split("/").pop().replace(/[.]exe$/, "").replace(/-[0-9a-f]{16}$/, "");
      if (run[1].startsWith("unittests ")) unit = crate.replaceAll("_", "-");
      bin = { pkg: null, guess: unit };
    } else if (/^ +Doc-tests /.test(line)) bin = null;
    else if (failed) rows.push({ name: failed[1], bin });
    else if (hint && bin && !bin.pkg) bin.pkg = hint[1];
  }
  return rows.map((x) => ({ name: x.name, pkg: x.bin ? x.bin.pkg ?? x.bin.guess : null }));
}

async function baseRerun(r, name, cmd, args, cwd, limit = 5 * MIN, env = null) {
  r.baseRuns = (r.baseRuns ?? 0) + 1;
  const log = path.join(r.dir, "logs", `base-${String(r.baseRuns).padStart(2, "0")}-${name.replace(/[^\w.-]+/g, "-").slice(0, 40)}.log`);
  const x = await execLogged(cmd, args, { cwd, env: env ?? baseRunEnv(r.env, cmd), log, limit });
  return { ...x, log, text: fs.readFileSync(log, "utf8") };
}

/**
 * The tier 1 steps that failed on a named test: run each failed test alone on the base commit, in a temporary worktree, and label it.
 * "already red on base": it fails there too, so it is not this change's doing (the gate stays red, and the test goes on the known-red
 * list, scripts/verify.mjs reads it into every report). "new red": it passes on the base, or the test is not there, or the base could not
 * be run (the reason is in the detail). Failures that cannot be named (a crash, a build error) are left unclassified. `run` and `root`
 * are for tests. Ticket 830: a cargo step without a fixed package (native tests, rust tests) takes each failure's package from its log
 * (cargoFailurePackages) and runs on the base with the step's --manifest-path and the step's target dir + "-base", removed afterwards.
 * A step is labelled once (`baseChecked`), so the call after tier 2 leaves tier 1's steps alone.
 */
export async function classifyReds(r, { root = ROOT, run = baseRerun } = {}) {
  const todo = [], cachedResults = [];
  let listed = [];
  try { listed = [...openEntries(root), ...quarantinedEntries(root)]; } catch {} // an unreadable list excuses nothing: every red is checked
  const knownOnBase = r.knownRedFile ? readKnownRed(r.knownRedFile).filter((e) => e.base === r.baseSha) : [];
  const ledger = r.report ? readLedger(path.dirname(r.report)) : [];
  const greenStepOnBase = (stepName) => ledger.findLast((e) => e.head === r.baseSha && e.verdict === "pass" && !e.dirty && e.steps?.some((st) => st.name === stepName && st.exit === 0));
  for (const s of r.steps.filter((x) => !x.ok && x.rerun && !x.timedOut && x.log && !x.baseChecked)) {
    s.baseChecked = true;
    const text = fs.readFileSync(s.log, "utf8");
    let failures, counted;
    if (s.rerun.kind === "node") {
      failures = failedNodeTests(text).map((x) => ({ name: x.name, where: path.relative(root, path.resolve(s.cwdAbs, x.file)).replaceAll("\\", "/") }));
      counted = nodeTests(text)?.fail ?? -1;
    } else {
      const t = cargoTests(text), pk = s.rerun.pkg ? null : cargoFailurePackages(text);
      const bins = nextestSummary(text) ? new Map([...text.matchAll(/^\s*(?:FAIL|TIMEOUT|SIGABRT|SIGSEGV|SIGKILL|ABORT|LEAK-FAIL)\s+\[[^\]]*\]\s+(?:\(\s*\d+\/\d+\)\s+)?(\S+)\s+(\S+)/gm)].map((m) => [m[2], m[1]])) : null;
      failures = t.failures.map((name, i) => ({ name, where: s.rerun.pkg ?? pk[i]?.pkg ?? "", nextestBin: bins?.get(name) ?? null }));
      counted = t.failed;
    }
    if (!failures.length || failures.length !== counted) { s.facts.push(`not classified against the base: ${failures.length} failing test(s) could be named, ${counted} counted (a crash, a build error or a file that did not load)`); continue; }
    // A red that scripts/flaky.json lists (quarantined, or open flaky) keeps the label it has: no base run, so no cold base build for it.
    const rest = failures.filter((f) => !listed.some((e) => e.kind === s.rerun.kind && e.name === f.name && (e.kind !== "node" || e.file === f.where)));
    if (rest.length < failures.length) s.facts.push(`not run on the base: ${failures.length - rest.length} failing test(s) listed in ${FLAKY_FILE}`);
    // A red already recorded in known-red.json for this exact base commit needs no second cold base build.
    const unknown = [];
    const baseGreen = greenStepOnBase(s.name);
    for (const f of rest) {
      const hit = knownOnBase.find((e) => e.kind === s.rerun.kind && e.test === f.name && (e.where ?? "") === (f.where ?? ""));
      if (hit) {
        const detail = `cached in known-red.json (report ${hit.report ?? "?"})`;
        cachedResults.push({ step: s.n, where: f.where, name: f.name, kind: s.rerun.kind, verdict: "already red on base", detail, log: null });
        s.facts.push(`already red on base: ${f.name} (${detail})`);
      } else if (baseGreen) {
        const detail = `base already verified green (report ${baseGreen.when ?? "?"})`;
        cachedResults.push({ step: s.n, where: f.where, name: f.name, kind: s.rerun.kind, verdict: "new red", detail, log: null });
        s.facts.push(`new red: ${f.name} (${detail})`);
      } else unknown.push(f);
    }
    if (unknown.length) todo.push({ s, failures: unknown });
  }
  if (!todo.length && !cachedResults.length) return;
  const results = [...cachedResults];
  if (todo.length) {
    const wt = path.join(path.dirname(r.report), "cache", `red-base-${r.id}`);
    const baseTarget = baseRunEnv(r.env, "cargo").CARGO_TARGET_DIR;
    // Every "-base" target dir a base run was pointed at (the root one, and the native step's own), removed with the worktree: on a throw too.
    const baseTargets = new Set(baseTarget && baseTarget !== r.env.CARGO_TARGET_DIR ? [baseTarget] : []);
    const drop = () => { sh("git", ["-C", root, "worktree", "remove", "--force", wt]); fs.rmSync(wt, { recursive: true, force: true }); sh("git", ["-C", root, "worktree", "prune"]); for (const d of baseTargets) fs.rmSync(d, { recursive: true, force: true }); };
    cleanups.push(drop);
    const ranResults = [];
    try {
      const add = sh("git", ["-C", root, "worktree", "add", "--detach", wt, r.baseSha]);
      const fileRuns = new Map();
      for (const { s, failures } of todo) {
        if (s.rerun.kind === "cargo" && add.code === 0) {
          // Batch multiple failures in the same package/binary into one cargo test invocation instead of N serial runs.
          const groups = new Map();
          for (const f of failures) {
            const gk = `${f.where}|${f.nextestBin ?? ""}`;
            if (!groups.has(gk)) groups.set(gk, []);
            groups.get(gk).push(f);
          }
          for (const group of groups.values()) {
            const first = group[0];
            if (!first.where) {
              for (const f of group) ranResults.push({ step: s.n, where: f.where, name: f.name, kind: s.rerun.kind, verdict: "new red", detail: "not checked against the base: its package could not be read from the step log", log: null });
              continue;
            }
            const stepEnv = s.rerun.env ?? r.env, env = baseRunEnv(stepEnv, "cargo"), manifest = s.rerun.manifest;
            if (env.CARGO_TARGET_DIR !== stepEnv.CARGO_TARGET_DIR) baseTargets.add(env.CARGO_TARGET_DIR);
            const bin = first.nextestBin?.includes("::") ? first.nextestBin.split("::")[1] : null;
            const names = group.map((f) => f.name);
            const label = names.length === 1 ? names[0] : `${first.where}-${names.length}-tests`;
            const reds = group.map((f) => ({ pkg: f.where, bin, test: f.name }));
            const x = await run(r, label, "cargo", redRunArgs(reds, manifest ? ["--manifest-path", manifest] : []), wt, manifest ? 60 * MIN : 20 * MIN, env);
            const status = new Map([...x.text.matchAll(/^\s*(PASS|FAIL|TIMEOUT|SIGABRT|SIGSEGV|SIGKILL|ABORT|LEAK-FAIL) \[[^\]]*\]\s+(?:\(\s*\d+\/\d+\)\s+)?\S+\s+(\S+)/gm)].map((m) => [m[2], m[1]]));
            const t = cargoTests(x.text), failedSet = new Set(t.failures);
            for (const f of group) {
              const row = { step: s.n, where: f.where, name: f.name, kind: s.rerun.kind, verdict: "new red", detail: "", log: x.log };
              const nx = status.get(f.name);
              if (nx && nx !== "PASS") row.verdict = "already red on base";
              else if (nx === "PASS" || x.text.includes(`test ${f.name} ... ok`)) row.detail = "passes on the base";
              else if (!nextestSummary(x.text) && failedSet.has(f.name)) row.verdict = "already red on base";
              else row.detail = "not checked against the base: the test did not run there (the base did not build, or the test is not on it)";
              ranResults.push(row);
            }
          }
          continue;
        }
        for (const f of failures) {
          const row = { step: s.n, where: f.where, name: f.name, kind: s.rerun.kind, verdict: "new red", detail: "", log: null };
          ranResults.push(row);
          if (add.code !== 0) { row.detail = `not checked against the base: its worktree failed (${add.err.split("\n")[0]})`; continue; }
          const file = path.join(wt, f.where), cwd = path.join(wt, s.rerun.cwd);
          if (!fs.existsSync(file)) { row.detail = `${f.where} is not on the base`; continue; }
          // The whole file runs, not the one test: a test that leans on an earlier one in its file (a repo the first test sets up) fails alone on
          // any commit, which would read as red on the base. One run per file serves every failed test in it.
          const key = f.where;
          if (!fileRuns.has(key)) fileRuns.set(key, await run(r, path.posix.basename(f.where), process.execPath, ["--test", "--test-concurrency=1", path.relative(cwd, file)], cwd));
          const x = fileRuns.get(key), t = nodeTests(x.text), failedHere = new Set(failedNodeTests(x.text).map((y) => y.name));
          row.log = x.log;
          if (failedHere.has(f.name)) row.verdict = "already red on base";
          else if (x.text.split(/\r?\n/).some((l) => l.trimStart().startsWith(`✔ ${f.name} (`))) row.detail = "passes on the base";
          else row.detail = !t ? "not checked against the base: the base run gave no test summary" : t.fail === failedHere.size ? "the test is not on the base" : "not checked against the base: the file did not load or crashed there";
        }
      }
    } finally { drop(); cleanups.splice(cleanups.indexOf(drop), 1); }
    for (const { s } of todo) for (const x of ranResults.filter((y) => y.step === s.n)) s.facts.push(`${x.verdict}: ${x.name}${x.detail ? ` (${x.detail})` : ""}`);
    const newOld = ranResults.filter((x) => x.verdict === "already red on base");
    if (newOld.length) recordKnownRed(r.knownRedFile, newOld.map((x) => ({ where: x.where, test: x.name, kind: x.kind, base: r.baseSha, report: r.id, step: x.step })));
    results.push(...ranResults);
  }
  r.baseReds = [...(r.baseReds ?? []), ...results];
  const old = results.filter((x) => x.verdict === "already red on base");
  const msg = todo.length
    ? `${results.length} red test(s) run again on the base ${r.baseSha.slice(0, 12)}${cachedResults.length ? ` (${cachedResults.length} cached)` : ""}: ${old.length} already red on base, ${results.length - old.length} new`
    : old.length === cachedResults.length
      ? `${cachedResults.length} red test(s) already recorded on base ${r.baseSha.slice(0, 12)} (known-red.json; no base rebuild)`
      : `${cachedResults.length} red test(s) classified from base cache for ${r.baseSha.slice(0, 12)} (no base rebuild): ${old.length} already red on base, ${results.length - old.length} new`;
  r.notes.push(msg);
  if (old.length === results.length) r.notes.push("every red test is already red on the base: not this change's doing (the gate stays red until the base is fixed or the test is quarantined)");
  process.stdout.write(`     ${msg}\n`);
}

// ---------------------------------------------------------------- steps

const cargo = (r, name, args, opts = {}) => r.step(name, "cargo", args, opts);
const slowCargoTests = (log) => {
  const rows = [];
  for (const line of log.split(/\r?\n/)) {
    const m = line.match(/^\s*(?:PASS|FAIL)\s+\[\s*([0-9.]+)s\]\s+(?:\(\s*\d+\/\d+\)\s+)?(.+?)\s*$/);
    if (m) rows.push({ seconds: Number(m[1]), test: m[2] });
  }
  return rows.sort((a, b) => b.seconds - a.seconds).slice(0, 20).map((x) => `slowest: ${x.seconds.toFixed(3)}s ${x.test}`);
};

export const cargoTestFacts = (log) => { const t = cargoTests(log); const c = cargoCompleteness(log); return [`${t.passed} passed, ${t.failed} failed, ${t.ignored} ignored in ${t.binaries} test binaries`, ...(c.started ? [`${c.reported} of ${c.started} test binaries started reported a result${c.missing.length ? ` (silent: ${c.missing.join(", ")})` : ""}`] : []), ...slowCargoTests(log), ...t.failures.slice(0, 20).map((f) => `failed: ${f}`)]; };
export const cargoTestCheck = (log) => { const t = cargoTests(log); return t.binaries === 0 ? "no test binary ran" : t.failed ? `${t.failed} failed` : cargoIncomplete(log); };
const nodeFacts = (log) => { const t = nodeTests(log); return t ? [`node tests: pass ${t.pass}, fail ${t.fail}`] : ["no node test summary found"]; };
const firstLines = (re, n = 12) => (log) => log.split(/\r?\n/).filter((l) => re.test(l)).slice(0, n);

const fmt = (r) => cargo(r, "cargo fmt --check", ["fmt", "--all", "--", "--check"], { facts: (l) => [`${(l.match(/^Diff in /gm) ?? []).length} files need formatting`] });
const clippy = (r) => cargo(r, "cargo clippy", ["clippy", "--workspace", "--all-targets", "-j", "1", "--", "-D", "warnings"], { timeout: 60 * MIN, facts: (l) => { const x = firstLines(/^(error|warning)(\[|:)/)(l); return x.length ? x : ["no warning or error lines"]; } });
// The five source guards (no_middle_dot, windows_spawn_flags, no_token_reads, tos_lint, guards) live in crates/seq-guards, a crate with
// no dependencies: they only read text, and as tests inside the crates they guard each one compiled that crate's whole dependency tree.
const guards = async (r, jobs = "1", inputs = null) => {
  return r.cachedStep("guards", "guards (seq-guards)", "cargo", ["nextest", "run", "-j", jobs, "--no-fail-fast", "-p", "seq-guards"], { facts: cargoTestFacts, check: cargoTestCheck, retry: "cargo", rerun: { kind: "cargo", pkg: "seq-guards" } }, inputs);
};
/** Script tests: every scripts/*.test.mjs, or the `files` given (repo-relative). */
const allScriptTests = () => fs.readdirSync(path.join(ROOT, "scripts")).filter((f) => f.endsWith(".test.mjs")).map((f) => path.join("scripts", f));
/** The nightly's check: an open entry of scripts/flaky.json past its expiry fails the full run (fix the test or renew the entry with a reason). */
const flakyExpiry = (r) => r.step("flaky entries not expired", process.execPath, ["scripts/flaky.mjs"], { facts: (l) => l.trim().split(/\r?\n/).slice(-3) });
const scriptTests = (r, files = null, inputs = null) => r.cachedStep("script tests", `script tests${files ? ` (${files.length} files)` : ""}`, process.execPath, ["--test", ...(files ?? allScriptTests())], { facts: nodeFacts, retry: "node", rerun: { kind: "node", cwd: "." } }, inputs);

/** npm as a node script: the bare npm shim cannot be spawned without a shell on Windows. */
const npmCli = () => npmCliPath(process.execPath, fs.existsSync);

/** The site's own node tests, repo-relative (site/tests and site-nova/tests). */
const siteTestFiles = () => ["site", "site-nova"].flatMap((d) => fs.readdirSync(path.join(ROOT, d, "tests")).filter((f) => f.endsWith(".test.mjs")).map((f) => path.join(d, "tests", f))).sort();

/**
 * The site checks a `site/` change selects (tickets #392, #399): the deploy build itself (`npm run build` in
 * site/, which type-checks and leaves the dist/ the tests' build assertions read), then site/tests and
 * site-nova/tests. site/node_modules is a prerequisite the step installs when missing or stale (npm ci), like the toolchain.
 */
/** Why `dir`'s node_modules does not match its package-lock.json (npm's own record of what it installed, node_modules/.package-lock.json),
 *  or null when it does: missing, or a locked package absent or at another version. A long-lived checkout kept the install from before a
 *  new dependency, and the site build failed on a missing module instead of installing it. Optional packages may be absent: npm installs
 *  only this platform's. */
export function staleDeps(dir) {
  const read = (f) => { try { return JSON.parse(fs.readFileSync(path.join(dir, f), "utf8")); } catch { return null; } };
  const lock = read("package-lock.json"), have = read(path.join("node_modules", ".package-lock.json"));
  if (!have) return "node_modules is missing";
  if (!lock) return null;
  for (const [k, v] of Object.entries(lock.packages ?? {})) {
    if (!k) continue;
    const h = have.packages?.[k];
    if (!h) { if (!v.optional) return `${k} is locked and not installed`; continue; }
    if (v.version && h.version !== v.version) return `${k} is locked at ${v.version}, installed at ${h.version}`;
  }
  return null;
}

const siteTests = async (r, inputs = null) => {
  const siteDir = path.join(ROOT, "site"), tail = (l) => l.split(/\r?\n/).filter(Boolean).slice(-8);
  const stale = staleDeps(siteDir);
  if (stale) {
    r.notes.push(`site deps reinstalled: ${stale}`);
    const inst = await r.step("site deps (npm ci)", process.execPath, [npmCli(), "ci", "--prefer-offline", "--no-audit", "--no-fund"], { cwd: siteDir, timeout: 10 * MIN, facts: tail });
    if (!inst.ok) return inst;
  }
  const files = siteTestFiles();
  const build = await r.step("site build (npm run build)", process.execPath, [npmCli(), "run", "build"], { cwd: siteDir, timeout: 10 * MIN, facts: tail });
  if (!build.ok) return build;
  return r.cachedStep("site tests", `site tests (${files.length} files)`, process.execPath, ["--test", ...files], { facts: nodeFacts, retry: "node", rerun: { kind: "node", cwd: "." } }, inputs);
};

function packageNames() {
  const names = {};
  for (const dir of [...fs.readdirSync(path.join(ROOT, "crates")).map((d) => `crates/${d}`)]) {
    const toml = path.join(ROOT, dir, "Cargo.toml");
    if (fs.existsSync(toml)) { const m = fs.readFileSync(toml, "utf8").match(/^\[package\][^[]*?^name\s*=\s*"([^"]+)"/m); if (m) names[dir] = m[1]; }
  }
  return names;
}

function changedFiles(base) {
  const diff = sh("git", ["diff", "--name-only", base], { cwd: ROOT }).out.split("\n");
  const untracked = sh("git", ["ls-files", "--others", "--exclude-standard"], { cwd: ROOT }).out.split("\n");
  return [...diff, ...untracked].filter(Boolean);
}

async function targeted(r) {
  const files = changedFiles(r.baseSha);
  const pk = packagesFor(files, packageNames());
  if (pk === "workspace") return cargo(r, "cargo test workspace (shared input changed)", ["nextest", "run", "--workspace", "-j", "1", "--no-fail-fast"], { timeout: 120 * MIN, facts: cargoTestFacts, check: cargoTestCheck, retry: "cargo" });
  if (!pk.size) { r.notes.push(`no Rust package changed since ${r.baseSha.slice(0, 12)} (${files.length} files changed)`); return; }
  return cargo(r, `cargo test ${[...pk].join(" ")}`, ["nextest", "run", "-j", "1", "--no-fail-fast", ...[...pk].flatMap((p) => ["-p", p])], { timeout: 90 * MIN, facts: cargoTestFacts, check: cargoTestCheck, retry: "cargo" });
}

async function touched(r) {
  let p;
  try { p = repoPlan(ROOT, r.baseSha, { env: r.env }); }
  catch (e) { return void (await r.inline("plan the checks", async () => ({ ok: false, why: e.message.split("\n")[0], facts: [] }))); }
  const q = (x) => (x.length ? x.join(", ") : "none");
  console.log(`touched: ${p.changed.length} changed paths; running ${q(Object.keys(p.selected))}`);
  for (const w of p.widened) console.log(`  widened by ${w.path}: ${w.why}`);
  for (const [k, v] of Object.entries(p.skipped)) console.log(`  skipped ${k}: ${v}`);
  const run = p.run, pk = (set) => [...set].flatMap((x) => ["-p", x]);
  r.cache = r.flags["no-cache"] ? null : openCache(ROOT, process.env.VERIFY_CACHE ?? path.join(ROOT, "target", "verify-cache"), { tools: { node: process.version, cargo: sh("cargo", ["-V"], { env: r.env }).out, rustc: sh("rustc", ["-V"], { env: r.env }).out } });
  let inputs = null;
  const inp = (kind) => { if (!r.cache) return null; try { inputs = inputs ?? p.inputs; return inputs[kind]; } catch (e) { r.notes.push(`result cache off: ${e.message.split("\n")[0]}`); r.cache = null; return null; } };
  const ran = {}; // check -> steps
  const mark = (check, s) => { if (s) (ran[check] ??= []).push(s); return s; };
  const which = r.flags.checks ?? (r.flags["defer-big"] ? "small" : "all"), want = wantCheck(which, { clippy: !!r.flags.clippy });
  const clippyOff = clippyNote(process.platform, r.flags);
  if (clippyOff && p.selected.clippy) { console.log(`  ${clippyOff}`); r.notProved.push("clippy: left to CI on the Mac (--clippy runs it here)"); }
  if (which !== "all") {
    r.checks = r.flags["defer-big"] ? "small; the big ones are queued for a batch (--defer-big)" : `${which} only (--checks ${which})`;
    if (which === "native" || which === "no-native") r.notProved.push(which === "native" ? "every check but the native tests: the other half of this split gate ran them on the second runner" : "the native tests: the other half of this split gate ran them on the Mac");
    else r.notProved.push(which === "big" ? "the small checks (fmt, clippy, guards, Rust and script tests): --checks big runs only the BIG_CHECKS list" : `the big checks (${BIG_CHECKS.join(", ") || "none while the Tauri shell is retired"}): ${r.flags["defer-big"] ? "queued for the next batch; this pass covers them only once a batch report shows this branch passing" : "not run (--checks small)"}`);
  }
  if (!(await gatePrereq(r, p, want))) return;
  const jobs = process.env.CARGO_BUILD_JOBS ?? (WIN ? "2" : String(os.availableParallelism()));
  r.env.CARGO_BUILD_JOBS = jobs;
  // Tier 1: cheap, seconds to a few minutes. Tier 2: cargo test, the UI build and everything that runs on it.
  const tier1 = [
    run.fmtAll && want("fmt") && { check: "fmt", run: async () => void mark("fmt", await fmt(r)) },
    !run.fmtAll && run.fmt.length && want("fmt") && { check: "fmt", run: async () => void mark("fmt", await r.cachedStep("fmt", "rustfmt changed files", "rustfmt", ["--check", "--edition", "2021", ...run.fmt], { facts: (l) => [`${(l.match(/^Diff in /gm) ?? []).length} diffs in ${run.fmt.length} changed .rs files`] }, [...run.fmt, "rustfmt.toml"])) },
    p.selected.clippy && want("clippy") && { check: "clippy", lane: "cargo", run: async () => void mark("clippy", await r.cachedStep("clippy", "cargo clippy (changed crates)", "cargo", ["clippy", ...(run.workspace ? ["--workspace"] : pk(run.clippy)), "--all-targets", "-j", jobs, "--", "-D", "warnings"], { timeout: 60 * MIN, facts: (l) => { const x = firstLines(/^(error|warning)(\[|:)/)(l); return x.length ? x : ["no warning or error lines"]; } }, inp("rust"))) },
    run.depCheck && want("dependency check") && { check: "dependency check", run: async () => void mark("dependency check", await r.cachedStep("dependency check", "dependency check", process.execPath, ["scripts/deps-check.mjs"], { facts: (l) => l.split(/\r?\n/).filter(Boolean).slice(-8) }, inp("rust"))) },
    run.guards && want("guards") && { check: "guards", lane: "cargo", run: async () => void mark("guards", await guards(r, jobs, inp("guards"))) },
    (run.scriptTests || run.scripts.size) && want("script tests") && { check: "script tests", run: async () => void mark("script tests", await scriptTests(r, run.scriptTests ? null : [...run.scripts].sort(), inp("scripts"))) },
    run.formal && want("formal checks") && {
      check: "formal checks",
      run: async () => void mark("formal checks", await r.inline("formal checks (TLA+ & Lean)", async () => {
        const res = sh(process.execPath, ["scripts/formal-check.mjs"], { cwd: ROOT, env: r.env });
        const lines = `${res.out}\n${res.err}`.split(/\r?\n/).filter(Boolean);
        if (res.code === 0) return { ok: true, facts: lines };
        if (res.code === 2) { r.notProved.push(`formal checks skipped: ${lines[0] ?? "tool missing"}`); return { ok: true, facts: [`skipped (exit 2): ${lines[0] ?? "tool missing"}`] }; }
        return { ok: false, why: `exit ${res.code}`, facts: lines.slice(0, 12) };
      })),
    },
    run.siteTests && want("site tests") && { check: "site tests", run: async () => void mark("site tests", await siteTests(r, inp("site"))) },
    run.tools && want("tools tests") && { check: "tools tests", run: async () => { const files = [...walkFiles(path.join(ROOT, "tools"), ROOT)].filter((f) => f.endsWith(".test.mjs") && !f.startsWith("tools/fidelity/")); void mark("tools tests", files.length ? await r.step("tools tests", process.execPath, ["--test", ...files], { facts: nodeFacts, rerun: { kind: "node", cwd: "." } }) : await r.inline("tools tests", async () => ({ ok: true, facts: ["no node tests under tools/ (tools/verify is retired)"] }))); } },
    run.fidelity && want("fidelity tests") && { check: "fidelity tests", run: async () => void mark("fidelity tests", await r.step("fidelity tests", fidelityPython(), ["-m", "pytest", "tools/fidelity/tests", "-q"], { timeout: 15 * MIN, facts: (l) => l.split(/\r?\n/).filter((x) => /\b(passed|failed|error)\b/.test(x)).slice(-3) })) },
  ].filter(Boolean);
  const tier2 = [
    p.selected["rust tests"] && want("rust tests") && { check: "rust tests", run: async () => void mark("rust tests", await r.cachedStep("rust tests", `cargo test ${run.workspace ? "workspace" : [...run.test].join(" ")}`, "cargo", ["nextest", "run", "-j", jobs, "--no-fail-fast", ...(run.workspace ? ["--workspace"] : pk(run.test))], { timeout: 120 * MIN, facts: cargoTestFacts, check: cargoTestCheck, retry: "cargo", rerun: { kind: "cargo" } }, inp("rust"))) },
    run.native && want("native tests") && { check: "native tests", run: async () => { const nf = nativeFilter(run); void mark("native tests", await r.step("native tests", "cargo", ["nextest", "run", "--manifest-path", "native/Cargo.toml", ...(WIN ? ["-j", "4"] : []), "--no-fail-fast", ...(nf ? [...nativePackages(run).flatMap((p) => ["-p", p]), "-E", nf] : [])], { env: { ...r.env, CARGO_TARGET_DIR: nativeTarget(r.env, { root: ROOT }) }, timeout: 60 * MIN, facts: cargoTestFacts, check: cargoTestCheck, retry: "cargo", rerun: { kind: "cargo" } })); } },
  ].filter(Boolean);
  await runTiers(r, tier1, tier2, { tiers: !r.flags["no-tiers"], classify: classifyReds });
  await r.inline("comment warnings (non-blocking)", async () => { const c = diffComments(r.baseSha, ROOT); return { ok: true, facts: c.note ? [c.note] : c.warnings.length ? c.warnings : ["no warnings"] }; });
  const outcome = (c) => { const st = ran[c] ?? []; if (!st.length) return r.skipped.includes(c) ? "skipped: tier 1 red" : want(c) ? "not run (see notes)" : c === "clippy" && clippyOff ? "not run on macOS (CI runs it; --clippy forces it)" : r.flags["defer-big"] ? "deferred to the batch queue" : `not in this run (--checks ${which})`; if (st.every((s) => s.cached)) return `cached (green at ${st[0].cached.report ?? "?"})`; return st.map((s) => `${s.n} ${s.cached ? "cached" : s.ok ? (s.flaky ? "pass (flaky)" : "pass") : "FAIL"}`).join(", "); };
  const cell = (v) => v.replaceAll("|", "/");
  r.sections.push(["## What `touched` selected", "", `${p.changed.length} changed paths against ${r.baseSha.slice(0, 12)} (committed and uncommitted).${p.everything ? " An unmapped path selected everything." : ""}`, "", "| Path | Rule |", "|---|---|", ...p.rules.slice(0, 60).map((x) => `| ${x.path} | ${x.rule} |`), ...(p.rules.length > 60 ? [`| and ${p.rules.length - 60} more | |`] : []), "",
    ...(p.widened.length ? ["Widened by shared inputs:", "", "| Path | Widened to |", "|---|---|", ...p.widened.map((w) => `| ${w.path} | ${cell(w.why)} |`), ""] : []),
    "| Check | Selected because | Ran |", "|---|---|---|", ...Object.entries(p.selected).map(([k, v]) => `| ${k} | ${cell(v)} | ${outcome(k)} |`), "", "## What `touched` skipped", "", "| Check | Skipped because |", "|---|---|", ...Object.entries(p.skipped).map(([k, v]) => `| ${k} | ${cell(v)} |`)]);
  r.notes.push(`touched ran ${q(Object.keys(p.selected).filter(want))}; skipped ${q(Object.keys(p.skipped))}${which === "all" ? "" : `; not in this run: ${q(Object.keys(p.selected).filter((c) => !want(c)))}`}${r.cache ? "" : "; result cache off"}`);
  if (r.flags["defer-big"]) await deferBig(r, BIG_CHECKS.filter((c) => p.selected[c]));
}

/** --defer-big: queue the big checks this change selected for the next batch, once the small ones passed. A queue that cannot take
 *  the entry (a detached HEAD) fails the run: the big checks would be neither run nor queued. */
async function deferBig(r, big) {
  if (!big.length) return void r.notes.push("--defer-big: no big check selected; nothing queued");
  if (!r.ok) return void r.notes.push(`--defer-big: ${big.join(", ")} not queued: the small checks failed; fix them and run again`);
  await r.inline("queue the big checks for a batch", async () => {
    const e = addEntry(reportsDir(), { branch: r.branch, base: r.baseSha, ticket: r.flags.ticket === undefined ? null : Number(r.flags.ticket), worktree: ROOT, head: sh("git", ["rev-parse", "HEAD"], { cwd: ROOT }).out || null, checks: big, by: r.id });
    return { ok: true, facts: [`queued ${e.branch} (base ${e.base.slice(0, 12)}${e.ticket != null ? `, ticket ${e.ticket}` : ""}): ${big.join(", ")} in ${path.join(reportsDir(), QUEUE_FILE)}`, "they run with the next batch: node scripts/verify.mjs batch run --label \"Batch N\""] };
  });
}

/** The tests that went red in a log of nextest output: [{ pkg, bin, test }] from "FAIL [ 1.2s] (3/9) pkg[::bin] path". */
export function nextestReds(text) {
  const out = new Map();
  for (const m of String(text).matchAll(/^\s*FAIL \[\s*[\d.]+s\] \(\s*\d+\/\d+\) (\S+) (\S+)\s*$/gm)) {
    const [pkg, bin = null] = m[1].split("::");
    out.set(`${m[1]} ${m[2]}`, { pkg, bin, test: m[2] });
  }
  return [...out.values()];
}

/** The nextest args that run these red tests alone. A red this platform does not build (a cfg(windows) or cfg(linux) test the PC sent
 *  back) matches no test here: `--no-tests=warn` reads that as nothing to run, not nextest's exit 4. */
export function redRunArgs(reds, extra = []) {
  return ["nextest", "run", ...extra, "--no-fail-fast", "--no-tests=warn", ...[...new Set(reds.map((x) => x.pkg))].flatMap((x) => ["-p", x]), "-E", redFilter(reds)];
}

/** Whether `dir` (a native target) holds a debug build of every package in `pkgs`: a rerun there is an incremental build, not a cold one. */
export function nativeWarm(dir, pkgs) {
  let names = []; try { names = fs.readdirSync(path.join(dir, "debug", "deps")); } catch { return false; }
  return [...new Set(pkgs)].every((p) => names.some((n) => n.startsWith(`${p.replaceAll("-", "_")}-`)));
}

/** A nextest -E filter that selects exactly these tests. */
export function redFilter(reds) {
  return reds.map((x) => `(package(=${x.pkg})${x.bin ? ` & binary_id(=${x.pkg}::${x.bin})` : ""} & test(=${x.test}))`).join(" | ");
}

export function redRerunCommands(text) {
  const byPkg = new Map();
  for (const red of nextestReds(text)) {
    if (!byPkg.has(red.pkg)) byPkg.set(red.pkg, []);
    const names = byPkg.get(red.pkg);
    if (!names.includes(red.test)) names.push(red.test);
  }
  return [...byPkg].map(([pkg, names]) => `node scripts/verify.mjs test ${pkg} ${names.join(" ")}`);
}

/** The red tests of this branch's last failed gate (its ledger line and step logs), split by workspace: { report, crates, native }.
 *  null when the branch's last run passed or was never run. `entries` is the ledger, newest last. */
export function lastReds(entries, branch, { read = (f) => fs.readFileSync(f, "utf8"), list = (d) => fs.readdirSync(d) } = {}) {
  const mine = entries.filter((e) => e.branch === branch && (e.mode === "touched" || e.mode === "preflight"));
  const last = mine.at(-1);
  if (!last || last.verdict !== "fail" || !last.report) return null;
  const dir = last.report.replace(/\.md$/, "") + "/logs", crates = [], native = [];
  let files = [];
  try { files = list(dir); } catch { return { report: last.report, crates, native }; }
  for (const f of files) {
    if (f.startsWith("base-")) continue;
    let text = ""; try { text = read(path.join(dir, f)); } catch { continue; }
    (/native/.test(f) ? native : /cargo-test|rust-tests|red-tests-crates/.test(f) ? crates : []).push(...nextestReds(text));
  }
  return { report: last.report, crates, native };
}

/** The last gate's reds without the quarantined ones: a quarantined entry (scripts/flaky.json, ticket 97) never blocks, so the
 *  preflight does not re-run it alone either. Matches kind cargo, package and name; `quarantined` names what was left out. */
export function liveReds(last, entries) {
  if (!last) return null;
  const quarantined = [];
  const keep = (reds) => reds.filter((t) => {
    const q = entries.some((e) => e.status === "quarantined" && e.kind === "cargo" && e.package === t.pkg && e.name === t.test);
    if (q) quarantined.push(`${t.pkg} ${t.test}`);
    return !q;
  });
  return { ...last, crates: keep(last.crates), native: keep(last.native), quarantined };
}

/** Two strikes (docs/WORKFLOW.md "Preflight"): the tests red at both of this branch's last two failed gates. */
export function repeatReds(entries, branch, opts = {}) {
  const mine = entries.filter((e) => e.branch === branch && (e.mode === "touched" || e.mode === "preflight") && e.verdict === "fail");
  if (mine.length < 2) return [];
  const at = (e) => { const x = lastReds([e], branch, opts); return x ? [...x.crates, ...x.native].map((t) => `${t.pkg} ${t.test}`) : []; };
  const prev = new Set(at(mine.at(-2)));
  return at(mine.at(-1)).filter((t) => prev.has(t));
}

/** preflight: the last gate's red tests alone first, then every small check (fmt, clippy, guards, script tests, the rest of tier 1),
 *  never the full Rust or native suites. Runs ahead of every gate in the queue; `verify push` runs it beside
 *  touched. */
async function preflight(r) {
  const branch = r.flags.branch || sh("git", ["rev-parse", "--abbrev-ref", "HEAD"], { cwd: ROOT }).out;
  let entries = []; try { entries = readLedger(reportsDir()); } catch {}
  let listed = []; try { listed = quarantinedEntries(ROOT); } catch {} // an unreadable list leaves every red to re-run
  const last = liveReds(lastReds(entries, branch), listed);
  if (last?.quarantined.length) r.notes.push(`quarantined, not re-run alone: ${last.quarantined.join(", ")} (scripts/flaky.json)`);
  const twice = repeatReds(entries, branch);
  if (twice.length) r.notes.push(`TWO STRIKES: ${twice.join(", ")} went red at this branch's last two gates. Stop re-pushing: read the failing assertion, write down why the last fix missed it, and make the test pass alone before the next push (docs/WORKFLOW.md "Preflight").`);
  if (last && (last.crates.length || last.native.length)) {
    r.notes.push(`the last gate of ${branch} was red (${path.basename(last.report)}); its red tests ran first, alone`);
    if (last.crates.length) await r.step("last gate's red tests (crates)", "cargo", redRunArgs(last.crates), { timeout: 30 * MIN, facts: cargoTestFacts, check: cargoTestCheck });
    const nt = last.native.length ? nativeTarget(r.env, { root: ROOT }) : null;
    if (nt && !nativeWarm(nt, last.native.map((x) => x.pkg))) {
      r.notes.push(`the last gate's native red tests (${last.native.map((x) => x.test).join(", ")}) are left to the touched gate: it runs them in the warm pool, and this worktree's native target ${nt} has no build of their packages (a cold build here took 217 s for one test, Nov 28 2026)`);
      r.notProved.push("the last gate's native red tests: the touched gate runs them in the warm pool");
    } else if (nt) await r.step("last gate's red tests (native)", "cargo", redRunArgs(last.native, ["--manifest-path", "native/Cargo.toml"]), { env: { ...r.env, CARGO_TARGET_DIR: nt }, timeout: 30 * MIN, facts: cargoTestFacts, check: cargoTestCheck });
    if (r.steps.some((s) => !s.ok)) { r.notProved.push("the small checks: the last gate's red tests are still red, so nothing else ran"); return; }
  }
  r.flags.checks = "small";
  await touched(r);
}

const MODES = {
  touched,
  preflight,
  fast: async (r) => { await fmt(r); await clippy(r); await guards(r); await targeted(r); await scriptTests(r); },
  rust: async (r) => {
    await cargo(r, "cargo test workspace", ["nextest", "run", "--workspace", "--profile", "nightly", "-j", "1", "--no-fail-fast"], { timeout: 150 * MIN, facts: cargoTestFacts, check: cargoTestCheck, retry: "cargo" });
    await r.step("native tests (nightly)", "cargo", ["nextest", "run", "--manifest-path", "native/Cargo.toml", "--workspace", "--profile", "nightly", ...(WIN ? ["-j", "4"] : []), "--no-fail-fast"], { env: { ...r.env, CARGO_TARGET_DIR: nativeTarget(r.env, { root: ROOT }) }, timeout: 90 * MIN, facts: cargoTestFacts, check: cargoTestCheck, retry: "cargo" });
    const target = r.env.CARGO_TARGET_DIR ?? path.join(ROOT, "target");
    if ((await cargo(r, "release seqd", ["build", "--release", "-j", "1", "-p", "sequence-daemon"], { timeout: 60 * MIN })).ok)
      await r.step("seqd size budget", process.execPath, ["scripts/check-footprint.mjs", path.join(target, "release", `seqd${EXE}`)], { facts: (l) => l.split(/\r?\n/).filter(Boolean).slice(0, 4) });
  },
  all: async (r) => { await fmt(r); await clippy(r); await guards(r); await scriptTests(r); await flakyExpiry(r); await MODES.rust(r); },
};

/** `known-red [--base REF]`: print the tests on the known-red list (those red on a base commit itself), for the orchestrator to read before it dispatches or merges. */
function knownRedMain(rest) {
  const i = rest.indexOf("--base"), base = i >= 0 ? sh("git", ["rev-parse", "--verify", `${rest[i + 1]}^{commit}`], { cwd: ROOT }).out : null;
  if (i >= 0 && !base) { console.error(`--base ${rest[i + 1]} is not a commit`); return 64; }
  const file = knownRedFile(reportsDir()), all = readKnownRed(file).filter((e) => !base || e.base === base);
  console.log(`${all.length} known red test(s)${base ? ` on ${base.slice(0, 12)}` : ""} in ${file.replaceAll("\\", "/")}`);
  for (const e of all) console.log(`  ${e.test} [${e.where}] base ${String(e.base).slice(0, 12)}, since ${String(e.since).slice(0, 10)}, report ${e.report}`);
  return 0;
}

/** C-toolchain variables some shells export and others do not (Nov 24 2026: SDKROOT and CPATH=/usr/local/include came
 *  from some lanes' shells only). cc-rs build scripts track them, so every switch between such shells rebuilt 37 C-backed
 *  crates (ring, libsqlite3-sys, objc2*, rustls, iroh) in the shared pool target: build p50 128 s vs 89 s without.
 *  Without them clang finds the SDK through xcrun, so every gate, slot job and pool child builds with one fingerprint. */
export const SHELL_BUILD_ENV = ["SDKROOT", "CPATH", "C_INCLUDE_PATH", "CPLUS_INCLUDE_PATH", "OBJC_INCLUDE_PATH", "OBJCPLUS_INCLUDE_PATH"];
export function scrubBuildEnv(env) {
  for (const k of SHELL_BUILD_ENV) delete env[k];
  return SHELL_BUILD_ENV;
}

/** `modes` is the mode table; a test passes its own to plant a red or a throw and read the exit code main returns. */
/** Git's repo-local variables (`git rev-parse --local-env-vars`). A git hook exports GIT_DIR and GIT_WORK_TREE; every
 *  child inherits them, so a test's `git init` or `git config` in its temp dir wrote into the real repository (the
 *  pre-push run of Nov 20 set core.worktree and user.email there and committed onto the branch). The gate runs from
 *  the worktree root, where git finds the same repository without them. */
export function scrubGitEnv(env) {
  const r = spawnSync("git", ["rev-parse", "--local-env-vars"], { encoding: "utf8", windowsHide: true, env: {} });
  const names = r.status === 0 ? r.stdout.split(/\s+/).filter(Boolean) : ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR", "GIT_OBJECT_DIRECTORY", "GIT_PREFIX", "GIT_CONFIG_PARAMETERS", "GIT_CONFIG_COUNT"];
  for (const k of names) delete env[k];
  return names;
}

/**
 * The machine's gate queue (gates run one at a time, each with every core, not four at once thrashing ten). A gate
 * takes a heavy slot (a folder slotN under ~/dev/.heavy, the one lanes, batches and scripts/batch.mjs share) before its first check and
 * frees it at exit; at most VERIFY_SLOTS (default 1) slots are held at once, counting every holder's. Waiters line up oldest first in
 * <heavy>/queue. A slot or queue entry whose process is gone is reclaimed. A caller that already holds a slot (a batch child, a gate
 * script) sets VERIFY_HOLDS_SLOT=1 so the gate does not wait behind itself.
 *
 * Two pools (Nov 23 2026, every check in 2 to 7 minutes): the heavy pool above holds whole gates; the light pool (folders lightN, line
 * <heavy>/queue-light, VERIFY_LIGHT_SLOTS default 2, each job at CARGO_BUILD_JOBS=3) holds `verify slot --` jobs, preflight and
 * `touched --defer-big`, so an ad-hoc test run never queues a push gate behind it and never waits behind one.
 */
export const POOLS = { heavy: { prefix: "slot", queue: "queue", slots: () => Number(process.env.VERIFY_SLOTS ?? 2) || 2 }, light: { prefix: "light", queue: "queue-light", slots: () => Number(process.env.VERIFY_LIGHT_SLOTS ?? Math.max(2, Math.floor(os.availableParallelism() / 3))) || 2 } };
/** The PC's lane workers in the one light line (the PC takes its share): 4 on its 16 cores, 2 while a gate runs there. */
export const PC_WORKERS = () => Number(process.env.VERIFY_PC_WORKERS ?? 4) || 0;
/** The cargo jobs a light-pool job runs with: two of them share the machine with a gate. */
export const LIGHT_JOBS = "3";
export const heavyHome = () => process.env.VERIFY_HEAVY ?? (WIN ? "C:/dev/.heavy" : path.join(os.homedir(), "dev", ".heavy"));
const pidAlive = (pid) => { try { process.kill(pid, 0); return true; } catch (e) { return e.code === "EPERM"; } };
/** Who holds a slot folder: `owner` ("<label> <pid>", the lane scripts and this gate) or `pid` (scripts/batch.mjs), else null. */
const ownerCwd = (file) => {
  try { return fs.readFileSync(file, "utf8").split(/\r?\n/)[1]?.trim() || null; } catch { return null; }
};

export function slotHolder(slot) {
  try { const t = fs.readFileSync(path.join(slot, "owner"), "utf8").split(/\r?\n/, 1)[0].trim().split(/\s+/); const pid = Number(t.at(-1)); if (pid > 0) return { label: t.slice(0, -1).join(" ") || "?", pid }; } catch {}
  try { const pid = Number(fs.readFileSync(path.join(slot, "pid"), "utf8")); if (pid > 0) return { label: "batch", pid }; } catch {}
  return null;
}
/** Remove slots and queue entries whose process is gone (a holder-less slot after 10 minutes: one being taken has its owner in ms). */
export function reclaimSlots(dir, { alive = pidAlive, now = Date.now() } = {}) {
  const gone = [];
  for (const n of fs.existsSync(dir) ? fs.readdirSync(dir) : []) {
    if (!/^(slot|light)\d+$/.test(n)) continue;
    const p = path.join(dir, n), h = slotHolder(p);
    let old = false; try { old = now - fs.statSync(p).mtimeMs > 10 * MIN; } catch {}
    const cwdGone = h && ownerCwd(path.join(p, "owner")) && !fs.existsSync(ownerCwd(path.join(p, "owner")));
    if (h ? !alive(h.pid) || cwdGone : old) { fs.rmSync(p, { recursive: true, force: true }); gone.push(n); }
  }
  for (const q of Object.values(POOLS).map((p) => path.join(dir, p.queue))) {
    for (const n of fs.existsSync(q) ? fs.readdirSync(q) : []) {
      const pid = Number(n.split("-")[1]), file = path.join(q, n), cwd = ownerCwd(file);
      if (!(pid > 0) || !alive(pid) || (cwd && !fs.existsSync(cwd))) fs.rmSync(file, { force: true });
    }
  }
  return gone;
}
/** The cores each heavy gate takes when the heavy pool has more than one slot: the machine's cores split evenly (two slots on the
 *  Mac's ten: 5 and 5), never under 2; null with one slot, so that gate keeps every core. Nov 23 2026: one slot was busy 234 of 360
 *  minutes and a push waited p50 683 s for a gate whose own run was p50 225 s; the PC was idle 88% of the time. */
export function slotShare(slots, cpus = os.availableParallelism(), others = slots - 1) {
  // A gate that finds the other slots empty keeps every core (Nov 23 2026: a lone gate on 5 threads ran its native tests 1.23x slower
  // per test than on 10; a second gate that joins later takes the half, and the two share 15 jobs on 10 cores until the first ends).
  return slots > 1 && others > 0 ? String(Math.max(2, Math.floor(cpus / slots))) : null;
}

/** Priority tier for the gate queue: 0 (base-red fix/*), 1 (every other gate). A native gate no longer ranks below the rest (it was
 *  tier 2, behind every ad-hoc slot job too); ad-hoc jobs now wait in the light pool instead. VERIFY_PRIORITY=2 still asks for last. */
export function queuePriority({ branch = "", env = process.env } = {}) {
  if (/^[012]$/.test(String(env.VERIFY_PRIORITY ?? ""))) return Number(env.VERIFY_PRIORITY);
  if (/^fix\/.*red/i.test(branch)) return 0;
  return 1;
}

/** Light-line tier (shortest job first): 0 for a named `verify test` run and preflight, 1 for a whole package, 2 for a `verify slot`
 *  script (a lane script that runs a series; promoted to 1 after 10 min of waiting). VERIFY_PRIORITY wins. */
export function lightPriority({ mode, names = [], cmd = null, env = process.env, rows = null }) {
  if (/^[012]$/.test(String(env.VERIFY_PRIORITY ?? ""))) return Number(env.VERIFY_PRIORITY);
  if (mode === "preflight" || (mode === "test" && names.length)) return 0;
  // Shortest job first: a command whose past holds took a minute or less (a 20 s seq-guards run) goes ahead of whole suites.
  if (cmd) { const past = (rows ?? readHolds()).filter((r) => r.cmd === holdKey(cmd) && r.code === 0).map((r) => r.held).sort((a, b) => a - b); if (past.length && past[Math.floor((past.length - 1) / 2)] <= 60) return 0; }
  return mode === "test" ? 1 : 2;
}

/** Whether a touched gate goes to the second runner (scripts/remote-gate.mjs): "go", or why not. The PC comes first (load the PC, keep
 *  the Mac fast): every eligible gate goes out, even with the Mac's slot free. It gates here when the tree is
 *  dirty, a native path changed, another gate from here is already out, or the runner does not answer. */
export function remoteDecision({ cfg, clean, refusal, outHeld, up }) {
  if (!cfg) return "no second runner configured (~/dev/.heavy/remote.json)";
  if (!clean) return "uncommitted changes: the runner checks out commits";
  if (refusal) return refusal;
  if (outHeld) return `another gate is already on ${cfg.name}`;
  if (!up()) return `${cfg.name} does not answer`;
  return "go";
}

/** Take the second runner's holder folder for this process; false when a live gate holds it. mkdir is the lock, so two waiters that
 *  see it free at once cannot both take it; a folder with no owner yet is being taken (younger than a minute) or stale. A stale folder
 *  is renamed aside, never removed in place: two gates that both judged it stale would otherwise each rm it, and the second rm would
 *  delete the first one's fresh claim. The folder moved aside is checked to be the one judged stale (same inode and birth time); one
 *  that is not is another gate's new claim and goes back. `between` runs after the stale check, for the race test. */
export function claimRunner(out, label, { pid = process.pid, alive = pidAlive, now = Date.now(), between = () => {} } = {}) {
  let seen = null;
  try { seen = fs.statSync(out); } catch (e) { if (e.code !== "ENOENT") throw e; }
  if (seen) {
    const h = slotHolder(out);
    if (h ? alive(h.pid) : now - seen.mtimeMs < MIN) return false;
    between();
    const aside = `${out}.stale-${pid}-${Math.random().toString(36).slice(2, 10)}`;
    try { fs.renameSync(out, aside); } catch (e) { if (e.code === "ENOENT") return false; throw e; }
    const moved = fs.statSync(aside);
    if (moved.ino !== seen.ino || moved.birthtimeMs !== seen.birthtimeMs) {
      try { fs.renameSync(aside, out); } catch {}
      return false;
    }
    fs.rmSync(aside, { recursive: true, force: true });
  }
  try { fs.mkdirSync(out); } catch (e) { if (e.code === "EEXIST") return false; throw e; }
  fs.writeFileSync(path.join(out, "owner"), `${label} ${pid}`);
  return true;
}

/** True when a heavy gate here would start at once: a heavy slot free and nobody queued for one. */
export function macIdle(dir = heavyHome(), slots = POOLS.heavy.slots()) {
  try {
    const held = fs.readdirSync(dir).filter((n) => /^slot\d+$/.test(n)).length;
    const queued = fs.existsSync(path.join(dir, POOLS.heavy.queue)) ? fs.readdirSync(path.join(dir, POOLS.heavy.queue)).length : 0;
    return held < slots && queued === 0;
  } catch { return false; }
}

/** Wait for `claim()` to take the runner; resolves false when `giveUp()` (checked first, then every poll) says to gate here, or after
 *  `limitMs` (a hung runner gate never holds a push forever). */
export async function waitForRunner({ claim, giveUp = () => false, limitMs = 20 * MIN, pollMs = 2000, wait = (ms) => new Promise((ok) => setTimeout(ok, ms)), now = Date.now }) {
  const t0 = now();
  for (;;) {
    if (claim()) return true;
    if (giveUp() || now() - t0 >= limitMs) return false;
    await wait(pollMs);
  }
}

/** Run a whole touched gate on the second runner when remoteDecision says go; resolves its exit code, or null to gate here. Its report
 *  is kept here word for word with a line naming the runner, goes into the ledger, and a PASS is recorded as tree-green. */
async function tryRemote(flags, checks = "all", { giveUp = null } = {}) {
  if (process.env.VERIFY_NO_REMOTE) return null;
  const cfg = readRemote();
  if (!cfg) return null;
  const base = sh("git", ["rev-parse", "--verify", `${flags.base ?? "HEAD~1"}^{commit}`], { cwd: ROOT }).out;
  const head = sh("git", ["rev-parse", "HEAD"], { cwd: ROOT }).out;
  if (!base || !head) return null;
  const home = heavyHome(), out = path.join(home, `remote-${cfg.name}`), label = `remote:${path.basename(ROOT)}`;
  const claim = () => { try { return claimRunner(out, label); } catch { return false; } };
  let held = claim(), waited = 0;
  const why = remoteDecision({ cfg, clean: commitGateable(ROOT), refusal: null, outHeld: !held && !giveUp, up: () => remoteUp(cfg) });
  if (why !== "go") { if (held) fs.rmSync(out, { recursive: true, force: true }); console.log(`gate: here, not on ${cfg.name}: ${why}`); return null; }
  if (!held) {
    // Busy: wait for the PC rather than take a Mac heavy slot the native tests need, unless the Mac is idle (giveUp).
    const h = slotHolder(out);
    console.log(`gate: ${cfg.name} is busy (${h?.label ?? "?"}); waiting for it, or for an idle Mac slot`);
    const t0 = Date.now();
    held = await waitForRunner({ claim, giveUp });
    waited = Math.round((Date.now() - t0) / 1000);
    if (!held) { console.log(`gate: here, not on ${cfg.name}: ${giveUp() ? "a Mac heavy slot is idle" : "it stayed busy"} after ${waited} s`); return null; }
    console.log(`gate: ${cfg.name} free after ${waited} s`);
  }
  try {
    console.log(`gate: running on ${cfg.name} (the PC first; VERIFY_NO_REMOTE=1 keeps it here)`);
    const repo = sh("git", ["rev-parse", "--path-format=absolute", "--git-common-dir"], { cwd: ROOT }).out;
    const refs = gateRefs(cfg);
    sh("git", ["update-ref", refs.head, head], { cwd: ROOT }); sh("git", ["update-ref", refs.base, base], { cwd: ROOT });
    let bundle = "";
    if (cfg.send === "bundle") {
      // Leave out what the runner has: its origin/main when this repository knows that commit, else this repository's origin/main.
      const theirs = runnerMain(cfg), known = theirs && sh("git", ["cat-file", "-e", `${theirs}^{commit}`], { cwd: ROOT }).code === 0;
      bundle = makeBundle({ root: ROOT, refs, exclude: known ? theirs : "refs/remotes/origin/main" });
    }
    const t0 = Date.now(), res = await runRemote({ cfg, repo, head, base, checks, bundle, noCache: !!flags["no-cache"] });
    if (!res.report.startsWith("# Verify report: touched")) { console.log(`gate: ${cfg.name} sent no report (exit ${res.code}); gating here instead`); return null; }
    const dir = reportsDir(), when = stamp(), file = path.join(dir, `${when}-${cfg.name}.md`);
    fs.mkdirSync(dir, { recursive: true });
    fs.writeFileSync(file, `${res.report.trimEnd()}\n\nRan on ${cfg.name} over ssh (scripts/remote-gate.mjs): head ${head}, base ${base}, exit ${res.code}.\n`);
    // The runner's red cargo tests, where lastReds reads a gate's step logs: the next preflight here runs them first.
    if (res.reds?.trim()) { const logs = path.join(dir, `${when}-${cfg.name}`, "logs"); fs.mkdirSync(logs, { recursive: true }); fs.writeFileSync(path.join(logs, `05-cargo-test-on-${cfg.name}.log`), res.reds); }
    const pass = res.code === 0 && res.report.startsWith("# Verify report: touched, PASS");
    const branch = flags.branch || sh("git", ["rev-parse", "--abbrev-ref", "HEAD"], { cwd: ROOT }).out;
    try { appendLedger(dir, { when, report: file, seconds: Math.round((Date.now() - t0) / 1000), mode: "touched", verdict: pass ? "pass" : "fail", branch, head, dirty: false, base, runner: cfg.name, queued: waited, steps: [] }); } catch {}
    if (pass && checks === "all" && !flags["no-cache"] && !flags["defer-big"] && (flags.checks ?? "all") === "all") {
      const k = inputGateKey(ROOT, base);
      if (k?.key) {
        const g = path.join(dir, "tree-green"); fs.mkdirSync(g, { recursive: true });
        fs.writeFileSync(path.join(g, `${k.key}.json`), JSON.stringify({ id: when, report: file, base, head, branch, inputKey: k.key, at: new Date().toISOString(), runner: cfg.name }));
      }
    }
    console.log(`\n${pass ? "PASS" : "FAIL"} on ${cfg.name}. Report: ${file}\nverify exit code: ${pass ? 0 : 1} (${pass ? "PASS" : "FAIL"})`);
    return pass ? 0 : 1;
  } finally {
    try { fs.rmSync(out, { recursive: true, force: true }); } catch {}
    const refs = gateRefs(cfg);
    sh("git", ["update-ref", "-d", refs.head], { cwd: ROOT }); sh("git", ["update-ref", "-d", refs.base], { cwd: ROOT });
  }
}

/** Pin `--base` to the commit it names now. A gate waits in the queue for minutes; a ref like origin/main read after the wait is a later
 *  main, not the one this branch was gated against, and a split gate's halves read it at different times (Nov 23 2026: #2124's PC half
 *  ran against 292489278, its Mac half against 655f6d52b, which is not an ancestor of the head). A ref that names no commit is kept,
 *  so the usual error still says what was given. */
export function pinBase(flags, root) {
  if (!flags.base) return flags;
  const sha = sh("git", ["rev-parse", "--verify", "--quiet", `${flags.base}^{commit}`], { cwd: root }).out;
  if (sha) flags.base = sha;
  return flags;
}

/** A touched gate split across the machines (remotePlan "split"): the runner runs every check but the native tests while this Mac runs
 *  the native tests, at once; the gate passes when both halves pass. A runner that cannot take its half leaves it to this Mac, after. */
async function splitGate(flags) {
  const half = (checks) => new Promise((resolve) => {
    const args = [path.join(ROOT, "scripts", "verify.mjs"), "touched", "--base", flags.base ?? "HEAD~1", "--checks", checks, ...(flags.branch ? ["--branch", flags.branch] : [])];
    const child = spawn(process.execPath, args, { cwd: ROOT, stdio: "inherit", windowsHide: true, env: { ...process.env, VERIFY_NO_REMOTE: "1" } });
    child.on("error", () => resolve(1));
    child.on("close", (code) => resolve(code ?? 1));
  });
  console.log("gate: split: the native tests here, every other check on the second runner, at once");
  let nativeDone = false;
  const mine = half("native").then((code) => { nativeDone = true; return code; });
  // The PC half waits for a busy PC while the native half runs: a Mac slot for it would only queue behind that half.
  const [native, rest] = await Promise.all([mine, tryRemote(flags, "no-native", { giveUp: () => nativeDone && macIdle() })]);
  const other = rest ?? await half("no-native");
  const code = native === 0 && other === 0 ? 0 : 1;
  console.log(`\nsplit gate: native tests ${native === 0 ? "PASS" : "FAIL"} here, the rest ${other === 0 ? "PASS" : "FAIL"}${rest === null ? " here (the runner could not take them)" : " on the runner"}\nverify exit code: ${code} (${code ? "FAIL" : "PASS"})`);
  return code;
}

/** Wait for a turn and take a slot; returns a release function. `wait`, `alive`, `say`, `now` are for tests. */
export async function takeGateSlot({ dir = heavyHome(), pool = "heavy", slots, label = `verify:${path.basename(ROOT)}`, pid = process.pid, priority = 1, alive = pidAlive, wait = (ms) => new Promise((ok) => setTimeout(ok, ms)), say = (m) => process.stdout.write(m), now = () => Date.now(), prefer = null, borrow = null, borrowSlots, pc = null } = {}) {
  const P = POOLS[pool] ?? POOLS.heavy, own = new RegExp(`^${P.prefix}\\d+$`);
  slots = Math.max(1, Number(slots ?? P.slots()) || 1);
  const q = path.join(dir, P.queue);
  fs.mkdirSync(q, { recursive: true });
  const t0 = now();
  const makeTicket = (tier) => path.join(q, `${tier === 0 ? "000" : tier === 1 ? "00" : "01"}${String(t0).padStart(13, "0")}-${pid}`);
  let tier = Math.max(0, Math.min(2, Number(priority) || 0));
  let ticket = makeTicket(tier);
  // A third line "borrow" marks a waiter that may take an idle heavy slot; a waiter from an older verify.mjs has none.
  const ticketText = `${label}\n${process.cwd()}${borrow ? "\nborrow" : ""}`;
  fs.writeFileSync(ticket, ticketText);
  let told = "", toldAt = 0;
  const onSig = pid === process.pid ? (sig) => { try { fs.rmSync(ticket, { force: true }); } catch {} process.exit(sig === "SIGINT" ? 130 : 143); } : null;
  if (onSig) { process.once("SIGINT", onSig); process.once("SIGTERM", onSig); }
  const offSig = () => { if (onSig) { process.off("SIGINT", onSig); process.off("SIGTERM", onSig); } };
  try {
    for (;;) {
      reclaimSlots(dir, { alive, now: now() });
      // Prevent starvation: a heavy tier-2 gate waiting > 10 min promotes to tier 1 keeping its original timestamp.
      if (tier === 2 && now() - t0 > 10 * MIN) {
        const promoted = makeTicket(1);
        try { fs.renameSync(ticket, promoted); } catch { fs.writeFileSync(promoted, ticketText); fs.rmSync(ticket, { force: true }); }
        tier = 1; ticket = promoted;
      }
      if (!fs.existsSync(ticket)) fs.writeFileSync(ticket, ticketText);
      const line = fs.readdirSync(q).sort();
      const held = fs.readdirSync(dir).filter((n) => own.test(n));
      const ahead = line.indexOf(path.basename(ticket));
      const take = (prefix, k, others, extra = {}) => {
        const p = path.join(dir, `${prefix}${k}`);
        try { fs.mkdirSync(p); } catch (e) { if (e.code === "EEXIST") return null; throw e; }
        fs.writeFileSync(path.join(p, "owner"), `${label} ${pid}\n${process.cwd()}`);
        fs.rmSync(ticket, { force: true });
        offSig();
        if (told || extra.borrowed) say(`gate queue: ${prefix}${k}${extra.borrowed ? " (an idle heavy slot, borrowed)" : ""} taken after ${Math.round((now() - t0) / 1000)} s\n`);
        const release = () => { if (slotHolder(p)?.pid === pid) fs.rmSync(p, { recursive: true, force: true }); };
        Object.assign(release, { slot: k, waited: Math.round((now() - t0) / 1000), others }, extra);
        return release;
      };
      // One line, two machines: the PC's workers (pc<k>) count as free capacity for everyone; a job the PC can run takes one first.
      const pcSlots = pc ? Math.max(0, Number(pc.slots()) || 0) : 0;
      const pcHeld = pcSlots ? fs.readdirSync(dir).filter((n) => /^pc\d+$/.test(n)).length : 0;
      if (pcSlots && pcHeld < pcSlots && ahead < (slots - held.length) + (pcSlots - pcHeld)) {
        for (let k = 1; k <= pcSlots; k++) { const got = take("pc", k, held.length + pcHeld, { pc: k }); if (got) return got; }
      }
      if (held.length + ahead < slots || (pcSlots && held.length < slots && ahead < (slots - held.length) + (pcSlots - pcHeld))) {
        // Affinity: the slot this lane used last first, so its warm checkout stays warm; any free slot otherwise, never a wait for it.
        const order = [...(Number(prefer) > 0 && Number(prefer) <= slots ? [Number(prefer)] : []), ...Array.from({ length: slots + held.length }, (_, i) => i + 1)];
        for (const k of order) { const got = take(P.prefix, k, held.length); if (got) return got; }
      } else if (borrow && POOLS[borrow]) {
        // A full light line: take a heavy slot nobody holds or waits for (Nov 28 2026, 22:32: 8 light jobs queued up to 33 min beside an
        // empty heavy pool), when fewer borrow-capable waiters are ahead than heavy slots are free. Numbered after this pool's slots,
        // so it runs in a warm checkout of its own (lightN+k).
        const B = POOLS[borrow], bq = path.join(dir, B.queue), bOwn = new RegExp(`^${B.prefix}\\d+$`);
        const bSlots = Math.max(1, Number(borrowSlots ?? B.slots()) || 1);
        const bHeld = fs.readdirSync(dir).filter((n) => bOwn.test(n));
        const bWaiting = fs.existsSync(bq) ? fs.readdirSync(bq).length : 0;
        const borrowersAhead = line.slice(0, Math.max(0, ahead)).filter((n) => { try { return fs.readFileSync(path.join(q, n), "utf8").split(/\r?\n/)[2] === "borrow"; } catch { return false; } }).length;
        if (!bWaiting && bHeld.length + borrowersAhead < bSlots) {
          for (let k = 1; k <= bSlots; k++) { const got = take(B.prefix, k, held.length + bHeld.length, { borrowed: true }); if (got) { got.slot = slots + k; return got; } }
        }
      }
      // Said again at least every minute with how long each holder has held its slot, so a waiting caller can see the line move.
      const span = (ms) => (ms < MIN ? `${Math.max(0, Math.round(ms / 1000))} s` : `${Math.floor(ms / MIN)} min`);
      const since = (n) => { try { return ` for ${span(now() - fs.statSync(path.join(dir, n, "owner")).mtimeMs)}`; } catch { return ""; } };
      const who = held.map((n) => { const h = slotHolder(path.join(dir, n)); return `${n} ${h ? `${h.label} (pid ${h.pid})${since(n)}` : "being taken"}`; }).join(", ");
      const key = `${ahead}|${held.map((n) => `${n}:${slotHolder(path.join(dir, n))?.pid}`).join(",")}`;
      if (key !== told || now() - toldAt >= MIN) {
        say(`gate queue: waiting${now() - t0 >= MIN ? ` ${span(now() - t0)}` : ""} (${ahead} ahead of this gate; held: ${who || "none"})${told ? "" : "; a slot often takes 10 to 20 minutes: keep this command running"}\n`);
        told = key; toldAt = now();
      }
      await wait(2000);
    }
  } catch (e) { offSig(); fs.rmSync(ticket, { force: true }); throw e; }
}

/** A light job's cargo jobs (LIGHT_JOBS) and, while another slot is held (`busy`), its nextest test threads too: two light test runs
 *  at every core each beside a gate put 30 test threads on 10 cores (Nov 28 2026, load 15 to 28). Alone it keeps every core. */
export function lightEnv(env, { busy }) {
  const out = { ...env, CARGO_BUILD_JOBS: env.CARGO_BUILD_JOBS ?? LIGHT_JOBS };
  if (busy) out.NEXTEST_TEST_THREADS ??= LIGHT_JOBS;
  return out;
}

/** Whether a heavy-pool slot (a gate) is held now. */
export function heavyHeld(dir = heavyHome()) {
  try { return fs.readdirSync(dir).some((n) => /^slot\d+$/.test(n)); } catch { return false; }
}

/**
 * The warm checkout a `verify test` runs in while it holds light slot `slot`: `<heavy>/pool/lightN`, put at this worktree's HEAD
 * (preparePool), so its target dirs stay warm from run to run. Over five hours of Nov 28, 165 light jobs compiled for 175 min and
 * ran tests for 51; the 96 named runs compiled 114 min to run 6, mostly cold targets of new worktrees. Null (run here) for a tree
 * with any change or untracked file (a new test file not yet committed must not be skipped), inside a pool, or VERIFY_NO_POOL.
 */
export function testCheckout({ root = ROOT, slot, home = heavyHome(), env = process.env, status = () => sh("git", ["-C", root, "status", "--porcelain", "--untracked-files=all"]) } = {}) {
  if (env.VERIFY_NO_POOL || !(Number(slot) > 0)) return null;
  if (path.resolve(root).startsWith(path.join(path.resolve(home), "pool") + path.sep)) return null;
  const st = status();
  if (st.code !== 0 || st.out.trim()) return null;
  return path.join(home, "pool", `light${Number(slot)}`);
}

/** One line per light-slot hold in `<heavy>/holds.jsonl`: what waited how long and held the slot how long, and where it ran. */
export function recordHold(entry, { home = heavyHome() } = {}) {
  try { fs.appendFileSync(path.join(home, "holds.jsonl"), `${JSON.stringify(entry)}\n`, "utf8"); } catch { /* best effort */ }
}

/** The key a hold is logged under (recordHold's `cmd`), so a command's past holds can be found again. Whole, with its test filter: a
 *  named nova-scenes run (10 to 15 s) and the whole package (200 to 480 s) were one key when it kept the first 8 words. */
export const holdKey = (cmd) => cmd.join(" ").slice(0, 400);

/** Whether a slot job is long (over LONG_HOLD_S), so it queues for the heavy pool and leaves the light slots to short runs: the median
 *  of the same command's past holds in holds.jsonl, else a script (not cargo: an A/B, a lane loop) is long and a cargo command is short.
 *  Nov 28 2026: 29 light jobs waited 10,024 s for 4,598 s of holds; light jobs waited 330 to 1,532 s behind holds of up to 481 s while
 *  the heavy pool sat idle. */
export const LONG_HOLD_S = 300;
export function longJob(cmd, { rows = readHolds(), env = process.env } = {}) {
  if (env.VERIFY_SHORT) return false;
  const key = holdKey(cmd), past = rows.filter((r) => r.cmd === key && r.code === 0 && Number.isFinite(r.held)).map((r) => r.held).sort((a, b) => a - b);
  if (past.length) return past[Math.floor((past.length - 1) / 2)] > LONG_HOLD_S;
  return path.basename(cmd[0] ?? "", ".exe") !== "cargo";
}
export function readHolds({ home = heavyHome() } = {}) {
  try { return fs.readFileSync(path.join(home, "holds.jsonl"), "utf8").split("\n").filter(Boolean).map((l) => { try { return JSON.parse(l); } catch { return null; } }).filter(Boolean); } catch { return []; }
}

/** The light slot a lane (its worktree) ran in last, from `<heavy>/affinity.json`, or null; rememberSlot writes it. A lane's next run
 *  in the same slot finds its own last commit in that warm checkout, so it rebuilds only what it changed since (affinity). */
export function lastSlot(cwd, { home = heavyHome() } = {}) {
  try { const n = Number(JSON.parse(fs.readFileSync(path.join(home, "affinity.json"), "utf8"))[path.resolve(cwd)]); return n > 0 ? n : null; } catch { return null; }
}
export function rememberSlot(cwd, slot, { home = heavyHome() } = {}) {
  const file = path.join(home, "affinity.json");
  let all = {}; try { all = JSON.parse(fs.readFileSync(file, "utf8")); } catch { /* first */ }
  all[path.resolve(cwd)] = slot;
  try { const tmpf = `${file}.${process.pid}`; fs.writeFileSync(tmpf, JSON.stringify(all)); fs.renameSync(tmpf, file); } catch { /* best effort */ }
}

/** The key two `verify test` runs share (runShared): the committed tree and the command. Null for a dirty tree, which is not the
 *  commit's tree, so it never shares. */
export function shareKey(cmd, { root = ROOT, sh: run = sh } = {}) {
  const st = run("git", ["-C", root, "status", "--porcelain", "--untracked-files=all"]);
  if (st.code !== 0 || st.out.trim()) return null;
  const tree = run("git", ["-C", root, "rev-parse", "HEAD^{tree}"]);
  if (tree.code !== 0 || !tree.out) return null;
  return createHash("sha256").update(JSON.stringify({ tree: tree.out.trim(), cmd, node: process.version })).digest("hex").slice(0, 32);
}

/**
 * Run `run(log)` once for every caller that asks for the same `key` while it runs: the first caller leads (mkdir is the lock), writes
 * its output to `log` and its exit code next to it; a caller that finds a live leader waits, prints that output and returns that
 * code. A result is shared only while it is being made: once the leader is done, the next identical call runs again (a later run
 * is a new measurement). A leader that died without a result is replaced.
 */
export async function runShared({ home = heavyHome(), key, run, pid = process.pid, alive = pidAlive, say = (m) => process.stdout.write(m), wait = (ms) => new Promise((ok) => setTimeout(ok, ms)), pollMs = 2000 }) {
  const base = path.join(home, "shared"), lead = path.join(base, key);
  fs.mkdirSync(base, { recursive: true });
  for (const n of fs.readdirSync(base)) { try { if (n.includes(".done.") && Date.now() - fs.statSync(path.join(base, n)).mtimeMs > 60 * MIN) fs.rmSync(path.join(base, n), { recursive: true, force: true }); } catch { /* gone */ } }
  for (;;) {
    let leader = null;
    try { fs.mkdirSync(lead); } catch (e) {
      if (e.code !== "EEXIST") throw e;
      try { leader = Number(fs.readFileSync(path.join(lead, "pid"), "utf8")); } catch { leader = 0; }
    }
    if (leader === null) {
      fs.writeFileSync(path.join(lead, "pid"), String(pid));
      let code = 1;
      try { code = await run(path.join(lead, "log")); } finally {
        try { fs.writeFileSync(path.join(lead, "code"), String(code)); fs.renameSync(lead, `${lead}.done.${pid}`); } catch { fs.rmSync(lead, { recursive: true, force: true }); }
      }
      return code;
    }
    if (leader > 0 && !alive(leader)) { fs.rmSync(lead, { recursive: true, force: true }); continue; }
    if (leader === 0) { await wait(pollMs); continue; } // being taken: its pid lands in ms
    say(`verify test: the same run (same tree and command) is already running (pid ${leader}); sharing its result\n`);
    const done = `${lead}.done.${leader}`;
    while (!fs.existsSync(path.join(done, "code"))) {
      if (!alive(leader)) break;
      await wait(pollMs);
    }
    if (!fs.existsSync(path.join(done, "code"))) continue; // it died: run it ourselves
    try { say(fs.readFileSync(path.join(done, "log"), "utf8")); } catch { /* no output */ }
    const code = Number(fs.readFileSync(path.join(done, "code"), "utf8"));
    say(`verify test: shared the result of pid ${leader}'s run: exit ${code}\n`);
    return code;
  }
}

/** Run one command in a light slot (see POOLS) at LIGHT_JOBS cargo jobs and resolve its exit code; the slot is freed however it ends.
 *  `pool` (verify test): a clean tree runs in the slot's warm checkout (testCheckout). */
async function runSlotted(cmd, { cwd, pool = false, priority = 1 } = {}) {
  // Two identical `verify test` runs (same committed tree, same command) queued at once share one run (runShared).
  const key = pool && !process.env.VERIFY_NO_SHARE && !process.env.VERIFY_HOLDS_SLOT ? shareKey(cmd) : null;
  if (key) return runShared({ key, run: (log) => runSlottedOnce(cmd, { cwd, pool, log, priority }) });
  return runSlottedOnce(cmd, { cwd, pool, priority });
}

async function runSlottedOnce(cmd, { cwd, pool = false, log = null, priority = 1, noPc = false } = {}) {
  const t0 = Date.now(), label = `slot:${path.basename(cwd ?? process.cwd())}:${path.basename(cmd[0])}`;
  const lane = cwd ?? process.cwd();
  // Affinity: the lane's last light slot first. Borrow: a free heavy slot when the light line is full and no gate waits.
  // A long job (longJob) waits for a heavy slot, numbered after the light ones so it gets a warm checkout of its own (lightN+k).
  const long = !process.env.VERIFY_HOLDS_SLOT && longJob(cmd);
  if (long) console.log(`verify slot: a long job (past holds over ${LONG_HOLD_S} s, or a script): it queues for a heavy slot, not a light one; VERIFY_SHORT=1 keeps it light`);
  const release = process.env.VERIFY_HOLDS_SLOT ? () => {} : long
    ? await takeGateSlot({ pool: "heavy", label, priority: Math.max(1, priority) })
    : await takeGateSlot({ pool: "light", label, priority, prefer: lastSlot(lane), borrow: process.env.VERIFY_NO_BORROW ? null : "heavy", pc: noPc ? null : pcOffer(cmd, cwd ?? process.cwd()) });
  if (release.pc) {
    const code = await runOnWorker(cmd, release.pc, { cwd: cwd ?? process.cwd() });
    const t2 = Date.now();
    release();
    recordHold({ when: new Date(t0).toISOString(), label, cmd: holdKey(cmd), slot: `pc${release.pc}`, runner: runnerIn(heavyHome())?.name, waited: release.waited, held: Math.round((t2 - t0) / 1000) - release.waited, pooled: true, load: +os.loadavg()[0].toFixed(1), code });
    // The runner could not run it (down, no checkout), or a native run went red there (the WSL runner has reds the Mac does not):
    // run it here, once, in the line without the PC.
    if (code === null) console.log("verify test: the PC worker could not run it; running here");
    else if (code !== 0 && cmd.includes("--manifest-path")) console.log(`verify test: red on the PC worker (exit ${code}); a native red is run again here before it counts`);
    else return code;
    return runSlottedOnce(cmd, { cwd, pool, log, priority, noPc: true });
  }
  if (long && release.slot) { release.slot += POOLS.light.slots(); release.heavy = true; }
  if (release.slot && !release.borrowed && !long) rememberSlot(lane, release.slot);
  const t1 = Date.now();
  let where = cwd, base = process.env;
  const checkout = pool && testCheckout({ slot: release.slot });
  if (checkout) {
    const head = sh("git", ["rev-parse", "HEAD"], { cwd: ROOT }).out;
    if (head && preparePool(checkout, head)) {
      where = checkout; base = { ...process.env };
      delete base.CARGO_TARGET_DIR; delete base.CARGO_NATIVE_TARGET_DIR;
      console.log(`verify test: in the warm checkout ${checkout} at ${head.slice(0, 12)}; VERIFY_NO_POOL=1 runs it in this worktree`);
    }
  } else if (pool && release.slot) console.log("verify test: in this worktree (uncommitted or untracked files, or VERIFY_NO_POOL); a clean tree runs in a warm checkout");
  const targets = slotTargets(cmd, { cwd: where ?? process.cwd(), env: base });
  for (const t of targets) healSlotTarget(t);
  let code = 1;
  try {
    const env = withSccache({ ...lightEnv(base, { busy: (release.others ?? 0) > 0 || heavyHeld() }), VERIFY_HOLDS_SLOT: "1" }).env;
    const once = () => slotChild(cmd, { cwd: where, env, log, release, scan: targets.length > 0 });
    let run = await once();
    // The backstop for a cache the heal could not see: ld names undefined `.llvm.` symbols, so clear those crates and retry once.
    if (run.code !== 0 && run.staleLto.length) {
      let cleared = 0;
      for (const t of targets) {
        const n = whileAlone(t, () => clearCrateCaches(t, run.staleLto));
        if (typeof n === "number") cleared += n; else console.log(`verify slot: not cleared: in use by pid ${n.busy.join(", ")} (${t})`);
      }
      if (cleared) {
        console.log(`verify slot: ld could not link ${run.staleLto.join(", ")}: undefined .llvm. symbols from stale ThinLTO objects; cleared ${cleared} incremental dir(s) and debug object(s) in ${targets.join(", ")}; retrying once`);
        run = await once();
      }
    }
    code = run.code;
    return code;
  } finally {
    release();
    if (release.slot) recordHold({ when: new Date(t0).toISOString(), label, cmd: holdKey(cmd), slot: release.slot, waited: Math.round((t1 - t0) / 1000), held: Math.round((Date.now() - t1) / 1000), pooled: where !== cwd, borrowed: !!release.borrowed, long: !!long, shared: !!log, load: +os.loadavg()[0].toFixed(1), code });
  }
}

/** One run of a slot job's command: { code, staleLto }. With `scan` (a cargo job), its stderr passes through here so a link that
 *  failed on stale ThinLTO objects is told apart: staleLto names the crates cargo could not compile then, else []. */
function slotChild(cmd, { cwd, env, log, release, scan }) {
  return new Promise((resolve) => {
    const child = spawn(cmd[0], cmd.slice(1), { cwd, stdio: [log ? "ignore" : "inherit", log ? "pipe" : "inherit", log || scan ? "pipe" : "inherit"], windowsHide: true, detached: !WIN, env });
    // A shared run (runShared): its output goes to this terminal and to the log its followers print, flushed before the code.
    const file = log ? fs.createWriteStream(log, { flags: "a" }) : null;
    if (file) child.stdout.on("data", (d) => { process.stdout.write(d); file.write(d); });
    const seen = { undef: false, llvm: false, crates: new Set(), tail: "" };
    if (log || scan) child.stderr.on("data", (d) => {
      process.stderr.write(d); file?.write(d);
      if (!scan) return;
      const s = seen.tail + d.toString();
      seen.undef ||= /undefined (symbols?|reference)/i.test(s);
      seen.llvm ||= /\.llvm\.\d/.test(s);
      for (const m of s.matchAll(/could not compile `([^`]+)`/g)) seen.crates.add(m[1].replace(/-/g, "_"));
      seen.tail = s.slice(-256);
    });
    const stop = (sig) => { killTree(child.pid); release(); process.exit(sig === "SIGINT" ? 130 : 143); };
    process.once("SIGINT", stop); process.once("SIGTERM", stop);
    let ended = false;
    const done = (code) => {
      if (ended) return;
      ended = true; process.off("SIGINT", stop); process.off("SIGTERM", stop);
      const r = { code, staleLto: seen.undef && seen.llvm ? [...seen.crates] : [] };
      if (file) file.end(() => resolve(r)); else resolve(r);
    };
    child.on("error", (e) => { console.error(`verify slot: ${e.message}`); done(127); });
    child.on("close", (code) => done(code ?? 1));
  });
}

/** Whether `verify test` runs on the second runner: "go", or why not. Only a root-workspace package (the runner cannot build native/),
 *  a committed clean tree (it checks out commits), at any Mac load when the runner is free (Nov 28 2026: light jobs waited 330 to
 *  1,532 s on the Mac while the PC was idle); VERIFY_NO_REMOTE=1 never. */
export function testOnRunner({ cfg, clean, env = process.env }) {
  if (env.VERIFY_NO_REMOTE) return "VERIFY_NO_REMOTE is set";
  if (!cfg) return "no second runner configured";
  if (!clean) return "uncommitted or untracked files: the runner checks out commits";
  return "go";
}

/** A `verify slot` command the PC can run instead of the Mac: `cargo nextest run` or `cargo test` of root-workspace packages with no
 *  local path in it ({ cmd, args }), else null. 22:26 Nov 28: `verify slot -- cargo nextest run -p seq-guards` (20 s of work) waited
 *  356 s for a light slot while the PC sat idle; only `verify test` went there. */
export function slotTestCommand(cmd) {
  const [bin, ...args] = cmd;
  if (path.basename(bin ?? "", ".exe") !== "cargo") return null;
  if (!((args[0] === "nextest" && args[1] === "run") || args[0] === "test")) return null;
  if (args.some((a) => a.startsWith("--target-dir") || path.isAbsolute(a) || /^~|[\\/]Users[\\/]/.test(a))) return null;
  return { cmd: bin, args };
}

/** The runner named in this queue's own home (`<heavy>/remote.json`): a test with a throwaway VERIFY_HEAVY has none, so it never
 *  reaches the real PC (readRemote's default reads VERIFY_HEAVY_HOME, which such a test does not set). */
const runnerIn = (home) => readRemote(path.join(home, "remote.json"));

/** The PC's workers for this job ({ slots }), or null: a cargo test command (slotTestCommand) on a committed, clean tree, a runner
 *  configured (testOnRunner). While a gate runs on the PC (its `remote-<name>` claim), 2 workers instead of PC_WORKERS. */
export function pcOffer(cmd, cwd, { home = heavyHome(), cfg = runnerIn(home), env = process.env, status = () => sh("git", ["-C", cwd, "status", "--porcelain", "--untracked-files=all"]) } = {}) {
  if (!slotTestCommand(cmd) || !PC_WORKERS() || env.VERIFY_HOLDS_SLOT) return null;
  const st = status();
  if (testOnRunner({ cfg, clean: st.code === 0 && !st.out.trim(), env }) !== "go") return null;
  return { slots: () => (fs.existsSync(path.join(home, `remote-${cfg.name}`)) ? Math.min(2, PC_WORKERS()) : PC_WORKERS()) };
}

/** Run one test command on PC worker k (workerCfg: its own checkout and refs) at this checkout's HEAD; its exit code, or null when the
 *  runner could not run it (down, or the commit could not be fetched or checked out: 90 to 93). */
async function runOnWorker(cmd, k, { cwd }) {
  const cfg = workerCfg(runnerIn(heavyHome()), k, PC_WORKERS()), refs = gateRefs(cfg);
  if (!remoteUp(cfg)) return null;
  const head = sh("git", ["rev-parse", "HEAD"], { cwd }).out, repo = sh("git", ["rev-parse", "--path-format=absolute", "--git-common-dir"], { cwd }).out;
  sh("git", ["update-ref", refs.head, head], { cwd }); sh("git", ["update-ref", refs.base, head], { cwd });
  try {
    let bundle = "";
    if (cfg.send === "bundle") { const theirs = runnerMain(cfg), known = theirs && sh("git", ["cat-file", "-e", `${theirs}^{commit}`], { cwd }).code === 0; bundle = makeBundle({ root: cwd, refs, exclude: known ? theirs : "refs/remotes/origin/main" }); }
    console.log(`verify test: on ${cfg.name} at ${head.slice(0, 12)} (the first free worker; VERIFY_NO_REMOTE=1 runs it here)`);
    const res = await runRemote({ cfg, repo, head, base: head, bundle, cmd });
    if (res.code >= 90 && res.code <= 93) return null;
    console.log(`verify test: exit ${res.code} on ${cfg.name}`);
    return res.code;
  } finally {
    sh("git", ["update-ref", "-d", refs.head], { cwd }); sh("git", ["update-ref", "-d", refs.base], { cwd });
  }
}

/** The members of the two cargo workspaces (the root's and native/'s), read from their manifests: Map(package -> manifest or null). */
function workspacePackages(root) {
  const out = new Map();
  for (const [ws, manifest] of [[".", null], ["native", "native/Cargo.toml"]]) {
    let text; try { text = fs.readFileSync(path.join(root, ws, "Cargo.toml"), "utf8"); } catch { continue; }
    for (const m of text.match(/^members\s*=\s*\[([^\]]*)\]/m)?.[1].match(/"([^"]+)"/g) ?? []) {
      try { const name = fs.readFileSync(path.join(root, ws, m.slice(1, -1), "Cargo.toml"), "utf8").match(/^name\s*=\s*"([^"]+)"/m)?.[1]; if (name) out.set(name, manifest); } catch { /* member without a manifest */ }
    }
  }
  return out;
}

/** The nextest command for one package's tests (`names` filter them by substring), in whichever workspace holds the package; { error }
 *  naming the nearest package when none matches. */
export function testCommand(pkg, names = [], { root = ROOT } = {}) {
  const all = workspacePackages(root);
  if (!all.has(pkg)) {
    const near = [...all.keys()].filter((p) => p.includes(pkg) || pkg.includes(p)).sort((a, b) => Math.abs(a.length - pkg.length) - Math.abs(b.length - pkg.length))[0];
    return { error: `verify test: no workspace member is named ${pkg}${near ? `; did you mean ${near}?` : ""} (packages: ${[...all.keys()].sort().join(", ")})` };
  }
  const manifest = all.get(pkg);
  return { cmd: "cargo", args: ["nextest", "run", ...(manifest ? ["--manifest-path", manifest] : []), "-p", pkg, "--no-fail-fast", ...(names.length ? ["--ignore-default-filter", "-E", names.map((n) => `test(${n})`).join(" | ")] : [])] };
}

/** Run this touched gate in the slot's warm checkout (gateCheckout) and resolve its exit code; false to gate here (a dirty tree, or a
 *  checkout git could not move). The pool's own verify.mjs at this head runs it, with the base as a commit and this branch's name. */
/** Heal the pool checkout's two target dirs before its gate runs. The pool runs the verify.mjs of the head it gates, and a head from
 *  before healStaleOutputs (#2167) would fail on a lost build output (Nov 24 2026: pool/slot2's native tests exited 101 in 9 s). */
export function healPool(pool, slot, { env = process.env, base, say = (m) => console.log(m) } = {}) {
  const at = base ? { base } : {};
  const dirs = [warmTarget(env, { slot, root: pool, ...at }).dir, nativeTarget(env, { root: pool, ...at })];
  const healed = [];
  for (const dir of dirs) {
    holdTarget(dir);
    const busy = whileAlone(dir, () => healPoolDir(dir, healed, say)).busy;
    if (busy) say(`stale debug objects and build outputs: not healed: in use by pid ${busy.join(", ")} (${dir})`);
  }
  return healed;
}

function healPoolDir(dir, healed, say) {
  try {
    const p = pruneStaleObjects(dir);
    if (p.removed) say(`stale debug objects: removed ${p.removed} .rcgu.o file(s) (${(p.bytes / 2 ** 30).toFixed(2)} GiB) in ${dir}`);
  } catch (e) { say(`stale debug objects: could not prune ${dir}: ${e.message}`); }
  let out = []; try { out = healStaleOutputs(dir); } catch (e) { say(`stale build outputs: could not scan ${dir}: ${e.message}`); }
  for (const h of out) { healed.push({ dir, ...h }); say(`stale build outputs: ${h.crate} lost ${path.relative(dir, h.missing)} in ${dir}; cleared its ${h.removed} entries before the pool's gate`); }
  try { for (const h of healIncremental(dir)) say(`stale incremental cache: ${h.crate}: a killed build left its ThinLTO keys in the session the next build reuses; cleared ${path.relative(dir, h.dir)} before the pool's gate`); }
  catch (e) { say(`stale incremental cache: could not scan ${dir}: ${e.message}`); }
  return healed;
}

async function gateInPool({ rest, flags, branch, slot }) {
  const pool = gateCheckout({ clean: commitGateable(ROOT, () => {}), slot });
  if (pool === ROOT) return false;
  const head = sh("git", ["rev-parse", "HEAD"], { cwd: ROOT }).out;
  const base = sh("git", ["rev-parse", "--verify", `${flags.base ?? "HEAD~1"}^{commit}`], { cwd: ROOT }).out;
  if (!head || !base || !preparePool(pool, head)) return false;
  const args = [];
  for (let i = 0; i < rest.length; i++) { if (rest[i] === "--base" || rest[i] === "--branch") { i++; continue; } args.push(rest[i]); }
  args.push("--base", base, "--branch", branch);
  console.log(`gate: in the warm checkout ${pool} (slot ${slot}) at ${head.slice(0, 12)}; VERIFY_NO_POOL=1 gates in this worktree`);
  healPool(pool, slot);
  return new Promise((resolve) => {
    const child = spawn(process.execPath, [path.join(pool, "scripts", "verify.mjs"), "touched", ...args], { cwd: pool, stdio: "inherit", windowsHide: true, env: { ...process.env, VERIFY_HOLDS_SLOT: "1", VERIFY_IN_POOL: "1", VERIFY_NO_REMOTE: "1", VERIFY_SLOT: String(slot) } });
    child.on("error", () => resolve(1));
    child.on("close", (code) => resolve(code ?? 1));
  });
}

// ---------------------------------------------------------------- merge train (Nov 28 2026: one gate for several ready lanes)

const trainDir = () => path.join(reportsDir(), "train-green");

/** The green train that covered this lane head (its record), or null. */
export function trainCovered(head, { dir = trainDir() } = {}) {
  try { return JSON.parse(fs.readFileSync(path.join(dir, `${head}.json`), "utf8")); } catch { return null; }
}

/** Why a push of `head` needs no gate of its own (a green train covered it, and the tree is that commit), or null. */
export function trainSkip({ head, clean, env = process.env, dir = trainDir() }) {
  if (!clean || env.VERIFY_NO_TRAIN) return null;
  const t = trainCovered(head, { dir });
  return t ? `${head.slice(0, 12)} is covered by the green train ${t.train.slice(0, 12)} (${t.branches.join(", ")} on ${t.main.slice(0, 12)})` : null;
}

/**
 * Merge `branches` onto `main` in one checkout and gate the union once (`gate(checkout, mainSha)` resolves an exit code). Green: every
 * lane head is recorded as covered (trainCovered), so a by-hand `verify push` of it reuses the result. Red: bisect the merge order for the first
 * lane whose merge turns the gate red, drop it and train the rest again. A lane that does not merge onto the ones before it is named
 * as a conflict and left out. The union's diff holds every lane's diff, so each lane gets every check its own push would select, and
 * more: the train never narrows a push. `main` and the lanes' own branches and checkouts are never moved.
 */
export async function runTrain({ root = ROOT, branches, main = "origin/main", checkout, dir = trainDir(), gate, say = (m) => console.log(m), alive = pidAlive, wait = (ms) => new Promise((ok) => setTimeout(ok, ms)) }) {
  // One train at a time in the train checkout: a second one waits (claimRunner's lock: mkdir, a dead holder's folder moved aside).
  const lock = `${checkout}.lock`;
  fs.mkdirSync(path.dirname(lock), { recursive: true });
  for (let told = false; !claimRunner(lock, "train", { alive }); told = true) {
    if (!told) say(`train: another train holds ${checkout} (${slotHolder(lock)?.label ?? "?"}); waiting for it`);
    await wait(5000);
  }
  try { return await trainIn({ root, branches, main, checkout, dir, gate, say }); } finally { fs.rmSync(lock, { recursive: true, force: true }); }
}

async function trainIn({ root, branches, main, checkout, dir, gate, say }) {
  const git = (...a) => sh("git", a, { cwd: checkout });
  const mainSha = sh("git", ["-C", root, "rev-parse", "--verify", `${main}^{commit}`]).out;
  if (!mainSha) throw new Error(`train: ${main} is not a commit`);
  const heads = new Map(branches.map((b) => [b, sh("git", ["-C", root, "rev-parse", "--verify", `${b}^{commit}`]).out]));
  const missing = branches.filter((b) => !heads.get(b));
  if (missing.length) throw new Error(`train: not a branch or commit: ${missing.join(", ")}`);
  const res = { main: mainSha, green: [], red: [], conflicts: [], gates: [] };
  // Put the checkout at main and merge `list` in order; { conflict } names the first lane that does not merge.
  const build = (list) => {
    if (!preparePool(checkout, mainSha, { root })) throw new Error(`train: could not put ${checkout} at ${mainSha}`);
    for (const b of list) {
      const m = git("merge", "--no-ff", "--no-edit", "-q", "-m", `train: merge ${b}`, heads.get(b));
      if (m.code !== 0) { git("merge", "--abort"); return { conflict: b }; }
    }
    return { head: git("rev-parse", "HEAD").out };
  };
  const tryList = async (list) => {
    const b = build(list);
    if (b.conflict) return b;
    say(`train: gating ${list.length} lane(s) merged onto ${mainSha.slice(0, 12)}: ${list.join(", ")}`);
    const t0 = Date.now(), code = await gate(checkout, mainSha);
    res.gates.push({ lanes: list, head: b.head, code, seconds: Math.round((Date.now() - t0) / 1000) });
    return { code, head: b.head };
  };
  const record = (list, head) => {
    fs.mkdirSync(dir, { recursive: true });
    for (const b of list) fs.writeFileSync(path.join(dir, `${heads.get(b)}.json`), JSON.stringify({ branch: b, head: heads.get(b), train: head, main: mainSha, branches: list, at: new Date().toISOString() }));
  };
  let rest = [...branches];
  while (rest.length) {
    const r = await tryList(rest);
    if (r.conflict) { say(`train: ${r.conflict} does not merge onto main and the lanes before it; left out`); res.conflicts.push(r.conflict); rest = rest.filter((b) => b !== r.conflict); continue; }
    if (r.code === 0) { record(rest, r.head); res.green.push(...rest); res.head = r.head; break; }
    // Red: the shortest red prefix. Main alone counts as green (lo = 0); the whole list is red (hi).
    let lo = 0, hi = rest.length;
    while (hi - lo > 1) {
      const mid = (lo + hi) >> 1, p = await tryList(rest.slice(0, mid));
      if (p.code === 0) lo = mid; else hi = mid;
    }
    const bad = rest[hi - 1];
    say(`train: ${bad} turned the gate red (main and ${hi - 1} lane(s) before it ${hi === 1 ? "were not gated alone" : "passed"}); left out`);
    res.red.push(bad);
    rest = rest.filter((b) => b !== bad);
  }
  say(`train: green ${res.green.join(", ") || "none"}; red ${res.red.join(", ") || "none"}; conflicts ${res.conflicts.join(", ") || "none"}; ${res.gates.length} gate run(s)`);
  return res;
}

/** `verify train [--main REF] [--push] <branch ...>`: runTrain with the real push gate (preflight and touched, `verify push`) run by
 *  the train checkout's own verify.mjs. --push then pushes each green lane in order (the pre-push
 *  hook gates nothing: hk.pkl). Without --push nothing leaves this machine. */
async function trainMain(rest) {
  const flags = { main: "origin/main", push: false }, branches = [];
  for (let i = 0; i < rest.length; i++) { if (rest[i] === "--main") flags.main = rest[++i]; else if (rest[i] === "--push") flags.push = true; else branches.push(rest[i]); }
  if (!branches.length) { console.error("usage: node scripts/verify.mjs train [--main REF] [--push] <branch ...>"); return 64; }
  const checkout = path.join(heavyHome(), "pool", "train");
  const gate = (co, base) => new Promise((resolve) => {
    const child = spawn(process.execPath, [path.join(co, "scripts", "verify.mjs"), "push", "--base", base, "--branch", `train/${branches.length}-lanes`], { cwd: co, stdio: "inherit", windowsHide: true });
    child.on("error", () => resolve(1)); child.on("close", (code) => resolve(code ?? 1));
  });
  let res;
  try { res = await runTrain({ branches, main: flags.main, checkout, gate }); } catch (e) { console.error(e.message); return 64; }
  if (flags.push && res.green.length) {
    for (const b of res.green) {
      console.log(`train: git push origin ${b}`);
      const p = spawnSync("git", ["push", "origin", b], { cwd: ROOT, stdio: "inherit", windowsHide: true });
      if (p.status !== 0) { console.log(`train: push of ${b} failed (exit ${p.status}); stopped`); return 1; }
    }
  } else if (res.green.length) console.log(`train: covered; push each with \`git push origin <branch>\` (its pre-push hook runs no tests) or rerun with --push`);
  const code = res.red.length || res.conflicts.length ? 1 : 0;
  console.log(`verify exit code: ${code} (${code ? "FAIL" : "PASS"})`);
  return code;
}

/**
 * The push gate, run by hand (`verify push`; the pre-push hook does not run it).
 * Preflight and touched at once, not one after the other (Nov 23 2026: preflight p50 18 s, p90 126 s, ran ahead of
 * a touched gate that waits in the queue or runs on the PC anyway). Preflight still answers first on a red: it stops touched and the
 * push fails at once. `start(mode)` returns { done: Promise<exit code>, stop() }; resolves the push's exit code.
 */
export async function pushGate(start, say = (m) => console.log(m)) {
  const pre = start("preflight"), gate = start("touched");
  const first = await Promise.race([pre.done.then((code) => ({ which: "preflight", code })), gate.done.then((code) => ({ which: "touched", code }))]);
  if (first.which === "preflight" && first.code !== 0) {
    gate.stop();
    say(`push gate: preflight FAIL (exit ${first.code}); the touched gate was stopped\nverify exit code: 1 (FAIL)`);
    return 1;
  }
  const [p, t] = await Promise.all([pre.done, gate.done]);
  const code = p === 0 && t === 0 ? 0 : 1;
  say(`push gate: preflight ${p === 0 ? "PASS" : "FAIL"}, touched ${t === 0 ? "PASS" : "FAIL"}\nverify exit code: ${code} (${code ? "FAIL" : "PASS"})`);
  return code;
}

/** `push --base REF`: pushGate with real children. Preflight's output is held and printed whole when it ends, so the touched gate's
 *  lines stay readable; touched runs in its own process group so a stop takes its slot holder, pool child and ssh with it. */
async function pushMain(rest) {
  const start = (mode) => {
    const quiet = mode === "preflight";
    const child = spawn(process.execPath, [path.join(ROOT, "scripts", "verify.mjs"), mode, ...rest], { cwd: ROOT, stdio: quiet ? ["ignore", "pipe", "pipe"] : "inherit", windowsHide: true, detached: !WIN && !quiet });
    let held = "";
    if (quiet) { child.stdout.on("data", (d) => { held += d; }); child.stderr.on("data", (d) => { held += d; }); }
    const done = new Promise((resolve) => {
      child.on("error", () => resolve(1));
      child.on("close", (code) => { if (quiet) process.stdout.write(`\n---- preflight ----\n${held}---- end of preflight ----\n`); resolve(code ?? 1); });
    });
    const stop = () => {
      // SIGTERM first: the gate's own handler frees its slot and queue ticket; anything still alive after 5 s is killed.
      try { if (WIN) killTree(child.pid); else process.kill(-child.pid, "SIGTERM"); } catch {}
      setTimeout(() => killTree(child.pid), 5000).unref();
    };
    return { done, stop };
  };
  return pushGate(start);
}

export async function main(argv, modes = MODES) {
  scrubGitEnv(process.env);
  scrubBuildEnv(process.env);
  const [mode, ...rest] = argv;
  const flags = {};
  if (mode === "batch") return batchMain(rest); // no Run: a batch writes its own report, and each child its verify report
  if (mode === "known-red") return knownRedMain(rest);
  if (mode === "train") return trainMain(rest);
  if (mode === "push") {
    // A lane a green merge train already gated (verify train): its push gate ran over the union, which holds this lane's diff.
    const head = sh("git", ["rev-parse", "HEAD"], { cwd: ROOT }).out, why = head ? trainSkip({ head, clean: gitClean(ROOT) }) : null;
    if (why) { console.log(`push gate: ${why}; VERIFY_NO_TRAIN=1 gates it alone\nverify exit code: 0 (PASS)`); return 0; }
    return pushMain(rest);
  }
  if (mode === "stats") return statsMain(rest); // read-only: prints the day's ledger table, writes nothing
  if (mode === "slot") { // any heavy job (a release build, a benchmark) waits its turn in the same queue: verify slot -- <cmd> [args]
    const cmd = rest[0] === "--" ? rest.slice(1) : rest;
    if (!cmd.length) { console.error("usage: node scripts/verify.mjs slot -- <command> [args]"); return 64; }
    process.stdout.write("verify slot: a queued job may wait 10 to 20 minutes for a slot behind the gates; run it in the background or with a 30 minute timeout, wait for it and never kill it\n");
    return runSlotted(cmd, { priority: lightPriority({ mode: "slot", cmd }) });
  }
  if (mode === "test") { // one package's tests, or some of them by name, in the slot: verify test <package> [test names]
    const c = rest[0] ? testCommand(rest[0], rest.slice(1)) : { error: "usage: node scripts/verify.mjs test <package> [test name ...]" };
    if (c.error) { console.error(c.error); return 64; }
    process.stdout.write(`verify test: ${[c.cmd, ...c.args].map((a) => (/[\s|()]/.test(a) ? `'${a}'` : a)).join(" ")}\n`);
    return runSlotted([c.cmd, ...c.args], { cwd: ROOT, pool: true, priority: lightPriority({ mode: "test", names: rest.slice(1), cmd: [c.cmd, ...c.args] }) });
  }
  for (let i = 0; i < rest.length; i++) { const k = rest[i].replace(/^--/, ""); if (["allow-release-marker", "keep-profile", "no-cache", "defer-big", "no-tiers", "clippy"].includes(k)) flags[k] = true; else flags[k] = rest[++i]; }
  if (!modes[mode]) { console.error("usage: node scripts/verify.mjs <touched|fast|rust|all> [--base REF] [--no-cache] [--no-tiers] [--checks all|small|big] [--defer-big [--ticket N]] [--branch NAME] [--min-free-mb N] [--ram-wait MINUTES]\n       node scripts/verify.mjs batch <add|list|drop|run> (scripts/batch.mjs)\n       node scripts/verify.mjs known-red [--base REF]\n       node scripts/verify.mjs stats [--day YYYY-MM-DD]\n       node scripts/verify.mjs slot -- <command> (waits its turn in the machine's heavy-job queue)\n       node scripts/verify.mjs test <package> [test name ...] (that package's tests, in its own workspace, in the slot)"); return 64; }
  const bad = flagError(mode, flags);
  if (bad) { console.error(bad); return 64; }
  pinBase(flags, ROOT);
  // One gate at a time on this machine (takeGateSlot); an already-green reusable pair of trees skips the line.
  const canReuse = mode === "touched" && modes === MODES && canReusePair(flags);
  if (mode === "preflight" && canReusePair(flags)) { console.log("preflight: this pair of trees already passed a whole gate; nothing to check"); return 0; }
  const lightSkip = mode === "touched" && modes === MODES && (() => {
    const b = sh("git", ["rev-parse", "--verify", `${flags.base ?? "HEAD~1"}^{commit}`], { cwd: ROOT }).out;
    if (!b) return false;
    try { return !needsHeavySlot(repoPlan(ROOT, b), flags); } catch { return false; }
  })();
  if (["touched", "preflight", "fast", "rust", "all"].includes(mode) && modes === MODES && !process.env.VERIFY_HOLDS_SLOT && !canReuse && !lightSkip) {
    const branch = flags.branch || sh("git", ["rev-parse", "--abbrev-ref", "HEAD"], { cwd: ROOT }).out;
    if (mode === "touched" && (flags.checks ?? "all") === "all" && !flags["defer-big"] && !process.env.VERIFY_NO_REMOTE && readRemote()) {
      const b = sh("git", ["rev-parse", "--verify", `${flags.base ?? "HEAD~1"}^{commit}`], { cwd: ROOT }).out;
      // A dirty tree cannot go to the runner (it checks out commits), so it gates here whole rather than in two passes.
      const code = b && commitGateable(ROOT, () => {}) && remotePlan(changedFiles(b), readRemote()) === "split" ? await splitGate(flags) : await tryRemote(flags, "all", { giveUp: () => macIdle() });
      if (code !== null) return code;
    }
    const light = mode === "preflight" || !!flags["defer-big"];
    const priority = mode === "preflight" ? 0 : queuePriority({ branch });
    const release = await takeGateSlot({ priority, pool: light ? "light" : "heavy", borrow: light && !process.env.VERIFY_NO_BORROW ? "heavy" : null });
    if (light) Object.assign(process.env, lightEnv(process.env, { busy: (release.others ?? 0) > 0 || heavyHeld() }));
    // Two heavy gates at once share the cores: cargo's jobs and nextest's test threads both (the native run passes no -j of its own).
    // Read when the slot is taken: a gate alone keeps all of them.
    const share = !light && slotShare(POOLS.heavy.slots(), os.availableParallelism(), release.others ?? 1);
    if (share) { process.env.CARGO_BUILD_JOBS ??= share; process.env.NEXTEST_TEST_THREADS ??= share; }
    process.env.VERIFY_QUEUED_S = String(release.waited ?? 0); // the pool's child writes the ledger line
    cleanups.push(release); process.once("exit", release);
    const pooled = mode === "touched" && !light && !process.env.VERIFY_IN_POOL && !process.env.VERIFY_NO_POOL && await gateInPool({ rest, flags, branch, slot: release.slot });
    if (pooled !== false) return pooled;
  }
  const r = new Run(mode, flags);
  if (["touched", "preflight", "fast", "rust", "all"].includes(mode)) {
    useWarmTarget(r);
    const dropped = pruneTargets();
    if (dropped.length) r.notes.push(`dead worktree target dirs removed: ${dropped.map((x) => x.name).join(", ")}; freed ${(dropped.reduce((n, x) => n + x.bytes, 0) / 2 ** 30).toFixed(2)} GiB`);
  }
  const base = flags.base ?? "HEAD~1";
  r.baseSha = sh("git", ["rev-parse", "--verify", `${base}^{commit}`], { cwd: ROOT }).out;
  if (!r.baseSha) { console.error(`--base ${base} is not a commit`); return 64; }
  if (!flags.base && mode !== "rust") r.notes.push("no --base given: HEAD~1 was used; pass the commit the branch started from");
  r.headSha = sh("git", ["rev-parse", "HEAD"], { cwd: ROOT }).out;
  r.pathsHash = pathsHash(changedFiles(r.baseSha));
  r.dirtyStart = dirtyFiles().length > 0;
  warnIdentical(r);
  const stop = () => { r.live(false); if (current) killTree(current.pid); cleanupRegisteredChildren(); for (const c of cleanups) try { c(); } catch {} process.exit(130); };
  process.once("SIGINT", stop); process.once("SIGTERM", stop);
  try { if (!(mode === "touched" && await tryReuse(r))) await modes[mode](r); }
  catch (e) { await r.inline("runner", async () => ({ ok: false, why: e.message.split("\n")[0], facts: [e.stack?.split("\n").slice(0, 4).join(" ")] })); }
  finally { cleanupRegisteredChildren(); for (const c of cleanups.splice(0)) { try { await c(); } catch {} } }
  return finish(r);
}

/** True when a touched selection includes any cargo step (clippy, guards, rust/native tests, or cargo fmt --all). */
export function needsHeavySlot(plan, flags = {}, platform = process.platform) {
  if (!plan?.run) return true;
  const which = flags.checks ?? (flags["defer-big"] ? "small" : "all");
  const want = wantCheck(which, { platform, clippy: !!flags.clippy });
  const run = plan.run;
  return Boolean(
    (run.fmtAll && want("fmt")) ||
    (plan.selected?.clippy && want("clippy")) ||
    (run.guards && want("guards")) ||
    (plan.selected?.["rust tests"] && want("rust tests")) ||
    (run.native && want("native tests")),
  );
}

/** True when the selected inputs of this base and HEAD already passed a whole touched gate, so a gate reuses that report. */
function canReusePair(flags) {
  if (flags["no-cache"] || flags["defer-big"] || (flags.checks ?? "all") !== "all" || !gitClean(ROOT)) return false;
  const b = sh("git", ["rev-parse", "--verify", `${flags.base ?? "HEAD~1"}^{commit}`], { cwd: ROOT }).out;
  const k = b && inputGateKey(ROOT, b);
  return !!(k?.key && findGreen({ report: path.join(reportsDir(), "x") }, k.key));
}

/** Write the report, the ledger line and (touched) the green record, and return the exit code read from the report's headline, so a
 *  FAIL report never exits 0 (ticket 806). The last line names the code: a wrapper's `echo "$(date) $?"` reads date's status, not ours. */
export function finish(r) {
  const file = r.write();
  try { appendLedger(path.dirname(r.report), ledgerEntry(r)); } catch (e) { console.error(`note: the run ledger was not updated: ${e.message.split("\n")[0]}`); }
  if (r.mode === "touched") recordGreen(r, file);
  const code = r.verdict === "PASS" ? 0 : 1;
  console.log(`\n${r.verdict}: ${r.steps.filter((s) => s.ok).length} of ${r.steps.length} steps passed. Report: ${file}`);
  for (const command of [...new Set(r.steps.flatMap((s) => s.rerunCommands ?? []))]) console.log(`rerun only the red tests: ${command}`);
  console.log(`verify exit code: ${code} (${r.verdict})`);
  return code;
}

// import.meta.url is symlink-resolved; argv[1] is not. A script invoked through a symlinked path (macOS /var ->
// /private/var, a symlinked checkout) must still be recognized as the entry point or it exits 0 doing nothing.
const invokedAs = (() => { try { return pathToFileURL(fs.realpathSync(process.argv[1])).href; } catch { return null; } })();
if (invokedAs && import.meta.url === invokedAs) process.exit(await main(process.argv.slice(2)));
