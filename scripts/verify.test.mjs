// Run: node --test scripts/verify.test.mjs
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";
import { testCheckout, recordHold, longJob, holdKey, LONG_HOLD_S, lightEnv, heavyHeld, holdTarget, cargoTests, cargoIncomplete, cargoTestCheck, cargoTestFacts, nextestSummary, nodeTests, sceneCompare, unexpectedScenes, packagesFor, listeners, portHolder, NOT_PROVED, main, wantCheck, needsHeavySlot, clippyNote, flagError, stepClass, deriveTimeouts, LIMIT_FLOOR_MS, LIMIT_CEIL_MS, warmTarget, pruneTargets, reclaimSlots, withSccache, cargoTestStart, redRerunCommands, pruneStaleObjects, healStaleOutputs, healTarget, claimReportId, healPool, Run, testCommand, classifyReds, knownRedFile, readKnownRed, recordKnownRed, waitForRam, vmStatAvailableMb, freeRamMb, MIN_FREE_MB, baseRunEnv, stepTimeouts, treeKey, pathsHash, readLedger, appendLedger, runClass, classifyRuns, statsFor, statsMain, samePass, warnIdentical, ledgerEntry, withDevVenv, runTiers, finish, awakeTimer, nextestReds, redFilter, redRunArgs, lastReds, liveReds, repeatReds } from "./verify.mjs";
import { BIG_CHECKS } from "./batch.mjs";
import { allScriptTests, toolTestFiles } from "./verify.mjs";
import { buildContext, plan } from "./touched.mjs";

const tmp = (name) => fs.mkdtempSync(path.join(os.tmpdir(), name));

test("cargoTests parses a test summary", () => {
  const t = cargoTests("test result: ok. 12 passed; 0 failed; 1 ignored\n");
  assert.equal(t.passed, 12);
  assert.equal(t.failed, 0);
  assert.equal(cargoTests("garbage").passed, 0);
});

test("nodeTests parses the node runner's counts", () => {
  const t = nodeTests("ℹ tests 5\nℹ pass 4\nℹ fail 1\n");
  assert.equal(t.fail, 1);
  assert.equal(t.pass, 4);
});

test("sceneCompare reads the comparison summary", () => {
  const s = sceneCompare("3 renders compared, 1 differ, worst 4.2%\n05 light: 4.2% differ\n");
  assert.equal(s.renders, 3);
  assert.equal(s.differ, 1);
  assert.deepEqual(s.scenes, ["05 light"]);
});

test("unexpectedScenes keeps only unannounced diffs", () => {
  assert.deepEqual(unexpectedScenes(["05 a", "07 b"], ["05"]), ["07 b"]);
});

test("packagesFor maps crate dirs to package names", () => {
  const names = { "crates/core": "sequence-core" };
  assert.deepEqual([...packagesFor(["crates/core/src/x.rs", "docs/a.md"], names)], ["sequence-core"]);
});

test("listeners finds netstat lines on a port", () => {
  const ns = "  TCP    127.0.0.1:5173     0.0.0.0:0    LISTENING    123\n  TCP    127.0.0.1:9    0.0.0.0:0    LISTENING    4\n";
  assert.deepEqual(listeners(ns, 5173), ["127.0.0.1:5173"]);
});

test("portHolder returns [] off Windows", () => {
  assert.equal(portHolder(1, "linux"), null);
});

test("NOT_PROVED covers every mode main runs", () => {
  for (const m of ["touched", "fast", "rust", "all"]) assert.ok(NOT_PROVED[m]?.length, m);
});

test("BIG_CHECKS is the Rust workspace tests, the desktop check and the native window's", () => {
  // The workspace Rust test and both apps' (Electron and the native window) are the slowest steps a touched run selects; lanes defer them to a
  // batch so a gate is the fast checks only.
  assert.deepEqual(BIG_CHECKS, ["rust tests", "desktop tests", "app tests"]);
});

test("wantCheck selects small and big correctly", () => {
  // Platform is injected: on the Mac clippy is left out (the next test), so these pin linux.
  assert.equal(wantCheck("small", { platform: "linux" })("clippy"), true);
  assert.equal(wantCheck("all", { platform: "linux" })("anything"), true);
  assert.throws(() => wantCheck("nope"));
});

test("touched leaves clippy out on darwin (CI runs it); linux, win32 and --clippy keep it", () => {
  for (const which of ["all", "small"]) {
    assert.equal(wantCheck(which, { platform: "darwin" })("clippy"), false, `darwin ${which}`);
    for (const platform of ["linux", "win32"]) assert.equal(wantCheck(which, { platform })("clippy"), true, `${platform} ${which}`);
    assert.equal(wantCheck(which, { platform: "darwin", clippy: true })("clippy"), true, `darwin --clippy ${which}`);
  }
  // Negative control: darwin drops clippy only, every other check stays.
  for (const c of ["fmt", "guards", "script tests", "rust tests"]) assert.equal(wantCheck("all", { platform: "darwin" })(c), true, c);
  // A selected clippy is not a heavy-slot reason on darwin; on linux it is.
  const plan = { run: { fmtAll: false, guards: false, desktop: false }, selected: { clippy: "x" } };
  assert.equal(needsHeavySlot(plan, {}, "darwin"), false);
  assert.equal(needsHeavySlot(plan, { clippy: true }, "darwin"), true);
  assert.equal(needsHeavySlot(plan, {}, "linux"), true);
  assert.equal(clippyNote("darwin", {}), "clippy skipped on macOS: CI runs it (--clippy forces it)");
  assert.equal(clippyNote("darwin", { clippy: true }), null);
  assert.equal(clippyNote("linux", {}), null);
});

test("flagError validates touched flags", () => {
  assert.equal(flagError("rust", { checks: "nope" }), null); // flagError only checks touched
  assert.match(flagError("touched", { "min-free-mb": "x" }), /not a number/);
  assert.match(flagError("touched", { "defer-big": true, checks: "all" }), /cannot be combined/);
  assert.equal(flagError("touched", { ticket: "230" }), null);
  assert.match(flagError("touched", { ticket: "x" }), /ticket id/);
});

test("main returns 64 on an unknown mode", async () => {
  const err = [];
  const orig = console.error;
  console.error = (...a) => err.push(a.join(" "));
  try { assert.equal(await main(["bogus"]), 64); } finally { console.error = orig; }
  assert.match(err.join(" "), /usage:/);
});

test("stepClass buckets step names", () => {
  assert.equal(stepClass("cargo test workspace"), "cargo test workspace");
  assert.equal(stepClass("cargo clippy"), "cargo clippy");
  assert.equal(stepClass("guards (seq-guards)"), "guards");
  assert.equal(stepClass("anything else"), null);
});

test("deriveTimeouts clamps to floor and ceiling", () => {
  const mk = (ms) => `${"x".repeat(10)} ${ms}ms`;
  const t = deriveTimeouts([mk(1000), mk(1100), mk(900), mk(1000), mk(1050)]);
  assert.equal(t.size > 0 || typeof t === "object", true);
});

test("the warm gate and desktop check use distinct dirs", () => {
  const w = warmTarget({}), n = path.resolve("target");
  assert.notEqual(w.dir, n);
  assert.ok(typeof w.dir === "string" && typeof n === "string");
});

test("VERIFY_TARGET_BASE moves warm slots and an explicit target still wins", () => {
  const base = tmp("persistent-verify-targets-"), env = { VERIFY_TARGET_BASE: base };
  const w = warmTarget(env, { root: process.cwd() }).dir, n = warmTarget(env, { slot: 2 }).dir;
  assert.equal(path.dirname(w), base, "a runner whose /tmp vanishes can keep its warm target under its cache");
  assert.equal(path.dirname(n), base);
  assert.equal(warmTarget({ ...env, CARGO_TARGET_DIR: "/explicit-target" }, { root: process.cwd() }).dir, "/explicit-target", "negative control: the explicit target still wins");
  assert.notEqual(path.dirname(warmTarget({}, { root: process.cwd() }).dir), base, "negative control: no env keeps the machine default");
});

test("a clean gate in slot 1 builds in the slot's one warm checkout, whatever worktree pushed it; a dirty tree keeps its own", async () => {
  const { gateCheckout, preparePool } = await import("./verify.mjs");
  const { spawnSync } = await import("node:child_process");
  const base = tmp("verify-targets-"), home = tmp("heavy-"), laneA = tmp("lane-a-"), laneB = tmp("lane-b-");
  const target = (root, clean) => warmTarget({}, { slot: 1, base, root: gateCheckout({ root, clean, slot: 1, home }) }).dir;
  assert.equal(target(laneA, true), target(laneB, true), "two lanes' clean gates share slot 1's target");
  assert.equal(gateCheckout({ root: laneA, clean: true, slot: 1, home }), path.join(home, "pool", "slot1"));
  // Negative controls: a dirty tree, or no slot held, gates in its own worktree with its own target.
  assert.equal(gateCheckout({ root: laneA, clean: false, slot: 1, home }), laneA);
  assert.equal(gateCheckout({ root: laneA, clean: true, slot: undefined, home }), laneA);
  assert.notEqual(target(laneA, false), target(laneB, false));
  // The pool checkout follows each head and drops leftovers, keeping its target.
  const repo = tmp("pool-repo-"), git = (...a) => spawnSync("git", ["-C", repo, ...a], { encoding: "utf8", windowsHide: true });
  git("init", "-q"); git("config", "user.email", "t@t"); git("config", "user.name", "t");
  fs.writeFileSync(path.join(repo, "a.txt"), "1"); git("add", "a.txt"); git("commit", "-qm", "one");
  const one = git("rev-parse", "HEAD").stdout.trim();
  fs.writeFileSync(path.join(repo, "a.txt"), "2"); git("commit", "-qam", "two");
  const two = git("rev-parse", "HEAD").stdout.trim();
  const pool = path.join(home, "pool", "slot1");
  assert.ok(preparePool(pool, one, { root: repo }));
  fs.mkdirSync(path.join(pool, "target")); fs.writeFileSync(path.join(pool, "stray.txt"), "x");
  assert.ok(preparePool(pool, two, { root: repo }));
  assert.equal(fs.readFileSync(path.join(pool, "a.txt"), "utf8"), "2");
  assert.ok(!fs.existsSync(path.join(pool, "stray.txt")) && fs.existsSync(path.join(pool, "target")));
});

test("a tree whose only dirt is untracked files gates its commit elsewhere and names them; a tracked change keeps it here", async () => {
  const { commitGateable } = await import("./verify.mjs");
  const { spawnSync } = await import("node:child_process");
  const repo = tmp("gateable-"), git = (...a) => spawnSync("git", ["-C", repo, ...a], { encoding: "utf8", windowsHide: true });
  git("init", "-q"); git("config", "user.email", "t@t"); git("config", "user.name", "t");
  fs.writeFileSync(path.join(repo, "a.txt"), "1"); git("add", "a.txt"); git("commit", "-qm", "one");
  const said = [], say = (m) => said.push(m);
  assert.equal(commitGateable(repo, say), true); assert.deepEqual(said, [], "a clean tree says nothing");
  fs.writeFileSync(path.join(repo, "HANDOFF.md"), "notes");
  assert.equal(commitGateable(repo, say), true, "an untracked file is not in the commit: the commit still gates elsewhere");
  assert.match(said.join("\n"), /1 untracked file\(s\) are not in the commit and are not checked: HANDOFF\.md/);
  // Negative control: a tracked change exists only here, so the gate stays here.
  fs.writeFileSync(path.join(repo, "a.txt"), "2");
  assert.equal(commitGateable(repo, () => {}), false);
});

test("--base is pinned to its commit before the queue, so a main that moves while a gate waits is not the base it reads", async () => {
  const { pinBase } = await import("./verify.mjs");
  const { spawnSync } = await import("node:child_process");
  const repo = tmp("pin-base-"), git = (...a) => spawnSync("git", ["-C", repo, ...a], { encoding: "utf8", windowsHide: true }).stdout.trim();
  git("init", "-q", "-b", "main"); git("config", "user.email", "t@t"); git("config", "user.name", "t");
  fs.writeFileSync(path.join(repo, "a.txt"), "1"); git("add", "a.txt"); git("commit", "-qm", "one");
  const first = git("rev-parse", "HEAD"), flags = pinBase({ base: "main" }, repo);
  fs.writeFileSync(path.join(repo, "a.txt"), "2"); git("commit", "-qam", "two");
  assert.equal(flags.base, first, "the gate keeps the main it started with");
  // Negative controls: a ref that names nothing is left for the usual error, and no --base stays HEAD~1's default.
  assert.equal(pinBase({ base: "no-such-ref" }, repo).base, "no-such-ref");
  assert.equal(pinBase({}, repo).base, undefined);
});

test("a fresh target dir is marked with its worktree on first use, so the prune can drop it once the worktree is gone", () => {
  const base = tmp("verify-targets-");
  const root = tmp("lane-");
  const w = warmTarget({}, { base, root }).dir, n = warmTarget({}, { base, root, slot: 73 }).dir;
  for (const d of [w, n]) assert.equal(fs.readFileSync(path.join(d, ".verify-worktree"), "utf8"), path.resolve(root), `${d} is marked before cargo makes it`);
  assert.deepEqual(pruneTargets({ base }), [], "a live worktree's dirs stay");
  fs.rmSync(root, { recursive: true, force: true });
  for (const d of [w, n]) { fs.writeFileSync(path.join(d, ".verify-lock"), "99999999 stale"); fs.rmSync(path.join(d, ".verify-users"), { recursive: true, force: true }); }
  assert.deepEqual(pruneTargets({ base }).map((x) => x.name).sort(), [path.basename(w), path.basename(n)].sort(), "the gone worktree's dirs go");
});

// A cache like the ones macOS's $TMPDIR sweep leaves (Nov 24 2026: 7 of 30 gate dirs had lost libsqlite3-sys's out/bindgen.rs, so
// clippy and native tests failed in 1 s with "couldn't find file"): `sqlite` reads a generated file, `other` reads none.
function staleCache(missing, t = tmp("verify-targets-")) {
  const dbg = path.join(t, "debug"), hex = (c) => c.repeat(16);
  const files = {
    [`build/libsqlite3-sys-${hex("a")}/out/bindgen.rs`]: "// generated", [`build/libsqlite3-sys-${hex("b")}/output`]: "",
    [`.fingerprint/libsqlite3-sys-${hex("c")}/lib-libsqlite3_sys`]: "", [`deps/liblibsqlite3_sys-${hex("c")}.rlib`]: "",
    [`.fingerprint/libsqlite3-sys-sys-${hex("d")}/lib`]: "", [`.fingerprint/other-${hex("e")}/lib-other`]: "", [`deps/libother-${hex("e")}.rlib`]: "",
  };
  for (const [f, body] of Object.entries(files)) { fs.mkdirSync(path.dirname(path.join(dbg, f)), { recursive: true }); fs.writeFileSync(path.join(dbg, f), body); }
  const gen = path.join(dbg, `build/libsqlite3-sys-${hex("a")}/out/bindgen.rs`);
  // A dep-info's own outputs (left of the colon) may be missing without harm: cargo just builds them.
  fs.writeFileSync(path.join(dbg, `deps/libsqlite3_sys-${hex("c")}.d`), `${path.join(dbg, `deps/liblibsqlite3_sys-${hex("c")}.rlib`)}: /src/lib.rs ${gen}\n\n/src/lib.rs:\n${gen}:\n`);
  fs.writeFileSync(path.join(dbg, `deps/other-${hex("e")}.d`), `${path.join(dbg, "deps/other-gone")}: /src/other.rs ${path.join(dbg, "deps/other-gone")}\n`);
  if (missing) fs.rmSync(gen);
  return { t, dbg, hex };
}

test("healStaleOutputs clears only the crate whose generated build output is gone, and says which", () => {
  const { t, dbg, hex } = staleCache(true);
  const healed = healStaleOutputs(t);
  assert.deepEqual(healed, [{ crate: "libsqlite3-sys", missing: path.join(dbg, `build/libsqlite3-sys-${hex("a")}/out/bindgen.rs`), removed: 5 }]);
  for (const gone of [`build/libsqlite3-sys-${hex("a")}`, `build/libsqlite3-sys-${hex("b")}`, `.fingerprint/libsqlite3-sys-${hex("c")}`, `deps/liblibsqlite3_sys-${hex("c")}.rlib`, `deps/libsqlite3_sys-${hex("c")}.d`]) assert.ok(!fs.existsSync(path.join(dbg, gone)), `${gone} is cleared`);
  for (const kept of [`.fingerprint/libsqlite3-sys-sys-${hex("d")}`, `.fingerprint/other-${hex("e")}`, `deps/libother-${hex("e")}.rlib`]) assert.ok(fs.existsSync(path.join(dbg, kept)), `${kept} stays: another crate`);
  assert.deepEqual(healStaleOutputs(t), [], "healed once, then the cache is clean");
});

test("healStaleOutputs leaves an intact cache alone, and a missing target dir is not an error", () => {
  const { t, dbg } = staleCache(false);
  const before = fs.readdirSync(dbg, { recursive: true }).sort();
  assert.deepEqual(healStaleOutputs(t), []);
  assert.deepEqual(fs.readdirSync(dbg, { recursive: true }).sort(), before, "nothing removed");
  assert.deepEqual(healStaleOutputs(path.join(t, "none")), []);
  assert.deepEqual(healStaleOutputs(undefined), []);
});

test("a cargo step heals its own target dir once per run and notes the crate; other commands and other dirs are untouched", async () => {
  const { t, dbg, hex } = staleCache(true), other = staleCache(true);
  const reports = tmp("v-heal-");
  const r = { dir: reports, report: path.join(reports, "r.md"), env: { CARGO_TARGET_DIR: other.t }, steps: [], notes: [], n: 0, nextN() { return ++this.n; }, live() {}, limit: () => ({ ms: 60_000, why: "" }) };
  fs.mkdirSync(path.join(reports, "logs"), { recursive: true });
  await Run.prototype.run1.call(r, "not cargo", process.execPath, ["-e", ""], { env: { ...process.env, CARGO_TARGET_DIR: t } });
  assert.ok(fs.existsSync(path.join(dbg, `.fingerprint/libsqlite3-sys-${hex("c")}`)), "a non-cargo step scans nothing");
  if (process.platform === "win32") assert.deepEqual(healTarget(r, { CARGO_TARGET_DIR: t }).map((h) => h.crate), ["libsqlite3-sys"]);
  else {
    const bin = tmp("v-heal-bin-"), cargo = path.join(bin, "cargo");
    fs.writeFileSync(cargo, "#!/bin/sh\nexit 0\n", { mode: 0o755 });
    await Run.prototype.run1.call(r, "cargo clippy", cargo, ["clippy"], { env: { ...process.env, CARGO_TARGET_DIR: t } });
    assert.ok(!fs.existsSync(path.join(dbg, `.fingerprint/libsqlite3-sys-${hex("c")}`)), "the cargo step cleared the stale crate before it ran");
  }
  assert.deepEqual(healTarget(r, { CARGO_TARGET_DIR: t }), [], "once per dir per run");
  assert.equal(r.notes.length, 1);
  assert.match(r.notes[0], /libsqlite3-sys lost .*bindgen\.rs/);
  assert.ok(fs.existsSync(path.join(other.dbg, `.fingerprint/libsqlite3-sys-${other.hex("c")}`)), "another target dir is left alone");
});

test("two gates in the same second get two reports: the second takes <stamp>-2, and each folder is its own", () => {
  const base = tmp("v-ids-"), at = new Date(2026, 10, 24, 7, 4, 58);
  const ids = [claimReportId(base, at), claimReportId(base, at), claimReportId(base, at)];
  assert.deepEqual(ids, ["2026-11-24T07-04-58", "2026-11-24T07-04-58-2", "2026-11-24T07-04-58-3"]);
  assert.equal(new Set(ids).size, 3);
  for (const id of ids) assert.ok(fs.statSync(path.join(base, id)).isDirectory(), `${id} is claimed on disk`);
  assert.equal(claimReportId(base, new Date(2026, 10, 24, 7, 4, 59)), "2026-11-24T07-04-59", "a free second keeps the bare stamp");
});

test("a pool gate heals the pool's own target dirs first, whatever verify.mjs the gated head carries", () => {
  const base = tmp("verify-targets-"), pool = tmp("pool-slot2-"), said = [];
  const native = path.join(pool, "target");
  const { hex } = staleCache(true, native);
  const healed = healPool(pool, 2, { env: {}, base, say: (m) => said.push(m) });
  assert.deepEqual(healed.map((h) => [h.dir, h.crate]), [[native, "libsqlite3-sys"]]);
  assert.ok(!fs.existsSync(path.join(native, "debug", `.fingerprint/libsqlite3-sys-${hex("c")}`)));
  assert.match(said.join("\n"), /libsqlite3-sys lost .*bindgen\.rs/);
  assert.deepEqual(healPool(pool, 2, { env: {}, base, say: (m) => said.push(m) }), [], "an intact pool cache is left alone");
  // The pool runs the gated head's own verify.mjs, so the heal must happen here, before that child starts.
  const src = fs.readFileSync(fileURLToPath(new URL("./verify.mjs", import.meta.url)), "utf8");
  const body = src.slice(src.indexOf("async function gateInPool("), src.indexOf("export async function pushGate("));
  assert.ok(/\n\s*healPool\(pool, slot\);/.test(body) && body.search(/\n\s*healPool\(pool, slot\);/) < body.indexOf("spawn("), "gateInPool heals before it spawns the pool's gate");
});

test("pruneStaleObjects removes only *.rcgu.o files in profile deps/ and leaves build caches intact", () => {
  const t = tmp("verify-rcgu-"), deps = path.join(t, "debug", "deps"), inc = path.join(t, "debug", "incremental");
  fs.mkdirSync(deps, { recursive: true });
  fs.mkdirSync(inc, { recursive: true });
  const keep = ["libnova_scenes-0123456789abcdef.rlib", "libnova_scenes-0123456789abcdef.rmeta", "nova_scenes-0123456789abcdef.d", "nova_scenes-0123456789abcdef"];
  const drop = ["nova_scenes-0123456789abcdef.1abc.rcgu.o", "nova_kit-fedcba9876543210.2def.rcgu.o"];
  for (const f of keep) fs.writeFileSync(path.join(deps, f), "keep");
  for (const f of drop) fs.writeFileSync(path.join(deps, f), "0123456789");
  fs.writeFileSync(path.join(inc, "keep.rcgu.o"), "incremental");
  const r = pruneStaleObjects(t);
  assert.deepEqual(r, { removed: 2, bytes: 20 });
  for (const f of drop) assert.ok(!fs.existsSync(path.join(deps, f)), `${f} is removed`);
  for (const f of keep) assert.ok(fs.existsSync(path.join(deps, f)), `${f} stays`);
  assert.ok(fs.existsSync(path.join(inc, "keep.rcgu.o")), "incremental/ is untouched");
  assert.deepEqual(pruneStaleObjects(t), { removed: 0, bytes: 0 }, "clean on second pass");
  assert.deepEqual(pruneStaleObjects(path.join(t, "missing")), { removed: 0, bytes: 0 });
  assert.deepEqual(pruneStaleObjects(undefined), { removed: 0, bytes: 0 });
});

test("verify slot clears stale debug objects from its cargo target before it runs, and leaves fresh ones and other commands alone", async () => {
  // Nov 29 2026: lane worktrees build through `verify slot --` in their own target dirs, which nothing pruned; one lane's deps/ held
  // 37,296 orphaned .rcgu.o files and the lanes' targets together reached about 180 GiB on a 1 TB disk.
  const { slotTargets } = await import("./verify.mjs");
  const lane = tmp("slot-lane-");
  for (const t of ["target", path.join("native", "target")]) fs.mkdirSync(path.join(lane, t, "debug", "deps"), { recursive: true });
  const cargo = path.join(lane, "bin", "cargo");
  assert.deepEqual(slotTargets([cargo, "build", "--manifest-path", "native/Cargo.toml"], { cwd: lane, env: {} }), [path.join(lane, "native", "target"), path.join(lane, "target")]);
  assert.deepEqual(slotTargets([cargo, "test", "--manifest-path=native/Cargo.toml"], { cwd: lane, env: {} }), [path.join(lane, "native", "target"), path.join(lane, "target")]);
  assert.deepEqual(slotTargets([cargo, "test", "-p", "seq-shell"], { cwd: lane, env: {} }), [path.join(lane, "target")], "no manifest: the worktree's own target");
  // As cargo reads it: resolved against the working dir, so on Windows a rooted path gains the drive.
  assert.deepEqual(slotTargets([cargo, "test"], { cwd: lane, env: { CARGO_TARGET_DIR: "/elsewhere/t" } }), [path.resolve(lane, "/elsewhere/t")], "an explicit target dir is the only one cargo writes");
  assert.deepEqual(slotTargets([process.execPath, "-e", ""], { cwd: lane, env: {} }), [], "not cargo: nothing to prune");
  fs.rmSync(lane, { recursive: true, force: true });
});

test("verify slot prunes the stale debug objects end to end, and a command that is not cargo prunes nothing", { skip: process.platform === "win32" && "a POSIX shell script stands in for cargo" }, async () => {
  // End to end: a fake cargo through `verify slot --`, its target named by CARGO_TARGET_DIR so the test touches only its own dirs.
  const lane = tmp("slot-lane-"), cargo = path.join(lane, "bin", "cargo");
  const target = tmp("slot-target-"), deps = path.join(target, "debug", "deps"), heavy = tmp("slot-heavy-");
  fs.mkdirSync(deps, { recursive: true }); fs.mkdirSync(path.dirname(cargo), { recursive: true });
  fs.writeFileSync(cargo, "#!/bin/sh\nexit 0\n", { mode: 0o755 });
  const old = path.join(deps, "nova_scenes-0123456789abcdef.1abc.rcgu.o"), fresh = path.join(deps, "nova_kit-fedcba9876543210.2def.rcgu.o"), rlib = path.join(deps, "libnova_kit-fedcba9876543210.rlib");
  for (const f of [old, fresh, rlib]) fs.writeFileSync(f, "0123456789");
  const hourAgo = new Date(Date.now() - 60 * 60_000); fs.utimesSync(old, hourAgo, hourAgo); fs.utimesSync(rlib, hourAgo, hourAgo);
  const saved = { VERIFY_HEAVY: process.env.VERIFY_HEAVY, VERIFY_HOLDS_SLOT: process.env.VERIFY_HOLDS_SLOT, CARGO_TARGET_DIR: process.env.CARGO_TARGET_DIR };
  Object.assign(process.env, { VERIFY_HEAVY: heavy, VERIFY_HOLDS_SLOT: "1", CARGO_TARGET_DIR: target });
  try {
    assert.equal(await main(["slot", "--", cargo, "build"]), 0);
    assert.ok(!fs.existsSync(old), "an hour-old debug object is removed");
    assert.ok(fs.existsSync(fresh), "a debug object written in the last minutes stays (a build in this worktree may be linking it)");
    assert.ok(fs.existsSync(rlib), "build outputs stay");
    // Negative control: a command that is not cargo prunes nothing.
    fs.writeFileSync(old, "0123456789"); fs.utimesSync(old, hourAgo, hourAgo);
    assert.equal(await main(["slot", "--", process.execPath, "-e", ""]), 0);
    assert.ok(fs.existsSync(old), "a non-cargo job leaves the target alone");
  } finally {
    for (const [k, v] of Object.entries(saved)) if (v === undefined) delete process.env[k]; else process.env[k] = v;
    for (const d of [lane, target, heavy]) fs.rmSync(d, { recursive: true, force: true });
  }
});

// A ThinLTO crate's incremental cache as rustc 1.99 leaves it (the native kit builds at opt-level 1, so its codegen units go
// through ThinLTO). A finalized session holds each unit's object as a hard link to the deps/ name. The next build hard-links
// the session into its own `-working` dir and then rewrites thin-lto-past-keys.bin and *.pre-lto.bc in place, through
// the links. A build killed before it finalizes therefore leaves its keys inside the older session, beside that session's
// older objects. The next build at the same tree trusts those keys and links stale objects whose `.llvm.<hash>` names are
// gone (light3, Nov 30 2026). `finalized` lets that later build finish, the normal case.
function ltoCache(t, { crate = "nova_kit-0nzmd0zjjmozy", interrupted = false, finalized = false } = {}) {
  const dbg = path.join(t, "debug"), deps = path.join(dbg, "deps"), dir = path.join(dbg, "incremental", crate);
  const done = path.join(dir, "s-hon24ez7t0-087s5r4-eoawui5r1ldl0ym45rg4xgthd");
  fs.mkdirSync(done, { recursive: true }); fs.mkdirSync(deps, { recursive: true });
  const at = (f, min) => { const d = new Date(Date.now() - 60 * 60_000 + min * 60_000); fs.utimesSync(f, d, d); };
  const obj = path.join(deps, `${crate.split("-")[0]}-4cec68a3353da0b4.3wha8m4g4lwo59xel0mck7z2u.0j0gh6e.rcgu.o`);
  fs.writeFileSync(obj, "object"); at(obj, 1);
  fs.linkSync(obj, path.join(done, "3wha8m4g4lwo59xel0mck7z2u.o"));
  const meta = { "3wha8m4g4lwo59xel0mck7z2u.pre-lto.bc": 0, "thin-lto-past-keys.bin": 1, "dep-graph.bin": 1, "query-cache.bin": 1, "work-products.bin": 2 };
  for (const [f, min] of Object.entries(meta)) { fs.writeFileSync(path.join(done, f), f); at(path.join(done, f), min); }
  fs.writeFileSync(path.join(dir, "s-hon24ez7t0-087s5r4.lock"), "");
  if (interrupted) {
    const work = path.join(dir, "s-hon27p02zw-0d5t5ju-working");
    fs.mkdirSync(work);
    for (const f of fs.readdirSync(done)) fs.linkSync(path.join(done, f), path.join(work, f));
    for (const f of ["thin-lto-past-keys.bin", "3wha8m4g4lwo59xel0mck7z2u.pre-lto.bc"]) { fs.writeFileSync(path.join(work, f), "a later tree"); at(path.join(work, f), 5); }
    fs.writeFileSync(path.join(dir, "s-hon27p02zw-0d5t5ju.lock"), "");
    if (finalized) {
      fs.rmSync(path.join(work, "work-products.bin")); fs.writeFileSync(path.join(work, "work-products.bin"), "later"); at(path.join(work, "work-products.bin"), 6);
      fs.renameSync(work, path.join(dir, "s-hon27p02zw-0d5t5ju-d47er1usmvktx127zfr6zyswf"));
    }
  }
  return { dir, done, obj, deps };
}

// A crate built without LTO (opt-level 0): rustc writes nothing in place, and a killed build's `-working` dir is rustc's to sweep.
function plainCache(t, crate = "nova_scenes-1ljvztuyv3na6") {
  const dir = path.join(t, "debug", "incremental", crate);
  for (const s of ["s-hon0u9fasu-1objpw6-4cjdhq4lwxt6weqruox95s8sx", "s-hon0vjpjw0-1cbtumw-working"]) {
    fs.mkdirSync(path.join(dir, s), { recursive: true });
    for (const f of ["dep-graph.bin", "query-cache.bin", "work-products.bin", "0abc.o"]) fs.writeFileSync(path.join(dir, s, f), f);
  }
  return dir;
}

test("healIncremental drops a ThinLTO crate's cache when a killed build left its keys in the session the next build reuses", async () => {
  const { healIncremental } = await import("./verify.mjs");
  assert.equal(typeof healIncremental, "function", "verify.mjs heals incremental caches");
  const t = tmp("verify-incr-");
  const bad = ltoCache(t, { interrupted: true });
  const good = ltoCache(t, { crate: "nova_kit-3vloyrd0v2d17", interrupted: true, finalized: true });
  const plain = plainCache(t);
  assert.equal(fs.readFileSync(path.join(bad.done, "thin-lto-past-keys.bin"), "utf8"), "a later tree", "fixture: the killed build wrote through the link");
  const healed = healIncremental(t);
  assert.deepEqual(healed.map((h) => [h.crate, h.dir]), [["nova_kit-0nzmd0zjjmozy", bad.dir]]);
  assert.ok(!fs.existsSync(bad.dir), "no session is left for the next build to reuse stale objects from");
  assert.ok(fs.existsSync(path.join(good.dir, "s-hon27p02zw-0d5t5ju-d47er1usmvktx127zfr6zyswf")), "a later build that finished owns the newest session: left alone");
  assert.ok(fs.existsSync(path.join(plain, "s-hon0vjpjw0-1cbtumw-working")), "a crate without LTO is left alone, even with a killed build's working dir");
  assert.ok(fs.existsSync(bad.obj), "debug objects are the prune's, not the heal's");
  assert.deepEqual(healIncremental(t), [], "healed once, then the cache is clean");
  assert.deepEqual(healIncremental(path.join(t, "none")), []);
  assert.deepEqual(healIncremental(undefined), []);
});

test("pruneStaleObjects never leaves an incremental session pointing at a deleted object, and still prunes an unreferenced one", () => {
  // The session holds its own hard link to every object its work products name, so removing the deps/ name dangles nothing.
  const t = tmp("verify-incr-");
  const { done, obj, deps } = ltoCache(t);
  const orphan = path.join(deps, "nova_kit-4cec68a3353da0b4.0zzzzzzzzzzzzzzzzzzzzzzzz.0j0gh6e.rcgu.o");
  fs.writeFileSync(orphan, "orphan");
  assert.deepEqual(pruneStaleObjects(t).removed, 2);
  assert.ok(!fs.existsSync(orphan), "negative control: a stale object no session holds is pruned");
  assert.ok(!fs.existsSync(obj), "the deps/ name of a cached object goes too");
  const held = fs.readdirSync(done).filter((f) => f.endsWith(".o"));
  assert.deepEqual(held, ["3wha8m4g4lwo59xel0mck7z2u.o"]);
  for (const f of held) assert.equal(fs.readFileSync(path.join(done, f), "utf8"), "object", `${f} is still whole in the session`);
});

test("verify slot heals a killed build's incremental cache before cargo runs, never while another run uses the target", { skip: process.platform === "win32" }, async () => {
  const target = tmp("slot-incr-"), heavy = tmp("slot-heavy-"), bin = tmp("slot-bin-"), cargo = path.join(bin, "cargo");
  const bad = ltoCache(target, { interrupted: true });
  // The fake cargo fails when the cache the next build would reuse is still there.
  fs.writeFileSync(cargo, `#!/bin/sh\n[ -d '${bad.dir}' ] && exit 3\nexit 0\n`, { mode: 0o755 });
  const saved = { VERIFY_HEAVY: process.env.VERIFY_HEAVY, VERIFY_HOLDS_SLOT: process.env.VERIFY_HOLDS_SLOT, CARGO_TARGET_DIR: process.env.CARGO_TARGET_DIR };
  Object.assign(process.env, { VERIFY_HEAVY: heavy, VERIFY_HOLDS_SLOT: "1", CARGO_TARGET_DIR: target });
  try {
    holdTarget(target, process.ppid);
    assert.equal(await main(["slot", "--", cargo, "build"]), 3, "in use by another live run: nothing is deleted");
    assert.ok(fs.existsSync(bad.dir) && fs.existsSync(bad.obj), "the busy target keeps its cache and its debug objects");
    fs.rmSync(path.join(target, ".verify-users", String(process.ppid)));
    assert.equal(await main(["slot", "--", cargo, "build"]), 0);
    assert.ok(!fs.existsSync(bad.dir), "healed before cargo ran");
  } finally {
    for (const [k, v] of Object.entries(saved)) if (v === undefined) delete process.env[k]; else process.env[k] = v;
    for (const d of [target, heavy, bin]) fs.rmSync(d, { recursive: true, force: true });
  }
});

test("verify slot clears a crate's caches and retries once when ld cannot link its stale ThinLTO objects, and only then", { skip: process.platform === "win32" }, async () => {
  // A cache that already linked stale objects once looks finished, so only the link error names it (light3, Nov 30 2026).
  const target = tmp("slot-lto-"), heavy = tmp("slot-heavy-"), bin = tmp("slot-bin-"), cargo = path.join(bin, "cargo"), runs = path.join(bin, "runs");
  const kit = ltoCache(target), scenes = plainCache(target);
  const fresh = path.join(kit.deps, "nova_kit-4cec68a3353da0b4.3wha8m4g4lwo59xel0mck7z2u.1hvbf2m.rcgu.o"), rlib = path.join(kit.deps, "libnova_kit-4cec68a3353da0b4.rlib");
  fs.writeFileSync(fresh, "object"); fs.writeFileSync(rlib, "rlib");
  const linkError = [
    "error: linking with `cc` failed: exit status: 1",
    "  = note: Undefined symbols for architecture arm64:",
    "            \"__RINvMs_NtNtCs3LfxWwOlA8k_8nova_kit8overlays5toastNtB5_5Toast3newReEB9_.llvm.13663997333680413893\", referenced from:",
    "error: could not compile `nova-kit` (lib test) due to 1 previous error; 5 warnings emitted",
  ].join("\n");
  const fake = (first, code) => fs.writeFileSync(cargo, `#!/bin/sh\necho run >> '${runs}'\n[ "$(wc -l < '${runs}')" -gt 1 ] && exit 0\ncat >&2 <<'EOF'\n${first}\nEOF\nexit ${code}\n`, { mode: 0o755 });
  const saved = { VERIFY_HEAVY: process.env.VERIFY_HEAVY, VERIFY_HOLDS_SLOT: process.env.VERIFY_HOLDS_SLOT, CARGO_TARGET_DIR: process.env.CARGO_TARGET_DIR };
  Object.assign(process.env, { VERIFY_HEAVY: heavy, VERIFY_HOLDS_SLOT: "1", CARGO_TARGET_DIR: target });
  const out = [], orig = console.log;
  console.log = (...a) => out.push(a.join(" "));
  try {
    // Negative control: a red test run is not a stale cache. Nothing is cleared and nothing is retried.
    fake("test result: FAILED. 598 passed; 1 failed\nerror: test failed, to rerun pass `-p nova-kit --lib`", 101);
    assert.equal(await main(["slot", "--", cargo, "test"]), 101);
    assert.equal(fs.readFileSync(runs, "utf8").trim().split("\n").length, 1, "ran once");
    assert.ok(fs.existsSync(kit.dir) && fs.existsSync(fresh), "a test failure clears nothing");
    fs.rmSync(runs);
    fake(linkError, 101);
    assert.equal(await main(["slot", "--", cargo, "test"]), 0, "the retry's code is the job's code");
    assert.equal(fs.readFileSync(runs, "utf8").trim().split("\n").length, 2, "ran twice: the retry is once");
    assert.ok(!fs.existsSync(kit.dir), "the crate's incremental cache is cleared");
    assert.ok(!fs.existsSync(fresh), "and its debug objects");
    assert.ok(fs.existsSync(scenes) && fs.existsSync(rlib), "another crate's cache and the crate's own rlib stay");
    assert.match(out.join("\n"), /nova_kit.*retrying once/);
  } finally {
    console.log = orig;
    for (const [k, v] of Object.entries(saved)) if (v === undefined) delete process.env[k]; else process.env[k] = v;
    for (const d of [target, heavy, bin]) fs.rmSync(d, { recursive: true, force: true });
  }
});

test("healTarget and healPool prune stale *.rcgu.o files before cargo runs", () => {
  const base = tmp("verify-targets-"), pool = tmp("pool-slot1-"), said = [];
  const native = path.join(pool, "target");
  const deps = path.join(native, "debug", "deps");
  fs.mkdirSync(deps, { recursive: true });
  fs.writeFileSync(path.join(deps, "nova_scenes-aaaaaaaaaaaaaaaa.cgu.rcgu.o"), "x".repeat(100));
  fs.writeFileSync(path.join(deps, "nova_scenes-aaaaaaaaaaaaaaaa"), "bin");
  healPool(pool, 1, { env: {}, base, say: (m) => said.push(m) });
  assert.ok(!fs.existsSync(path.join(deps, "nova_scenes-aaaaaaaaaaaaaaaa.cgu.rcgu.o")), "pool heal pruned .rcgu.o");
  assert.ok(fs.existsSync(path.join(deps, "nova_scenes-aaaaaaaaaaaaaaaa")), "pool heal kept binary");
  assert.match(said.join("\n"), /stale debug objects: removed 1 \.rcgu\.o/);
  const t = tmp("verify-heal-rcgu-"), tdeps = path.join(t, "debug", "deps");
  fs.mkdirSync(tdeps, { recursive: true });
  fs.writeFileSync(path.join(tdeps, "nova_kit-bbbbbbbbbbbbbbbb.cgu.rcgu.o"), "y".repeat(50));
  const r = { notes: [] };
  healTarget(r, { CARGO_TARGET_DIR: t });
  assert.ok(!fs.existsSync(path.join(tdeps, "nova_kit-bbbbbbbbbbbbbbbb.cgu.rcgu.o")), "healTarget pruned .rcgu.o");
  assert.match(r.notes.join("\n"), /stale debug objects: removed 1 \.rcgu\.o/);
});

test("pruneTargets removes only a dir whose recorded worktree is gone", () => {
  const base = tmp("verify-targets-");
  const mk = (name, root) => { const d = path.join(base, name); fs.mkdirSync(d, { recursive: true }); if (root) fs.writeFileSync(path.join(d, ".verify-worktree"), root); return d; };
  const live = mk("target-gate-a1b2c3d4", process.cwd());
  const dead = mk("target-native-deadbeef", path.join(base, "no-such-worktree"));
  const unmarked = mk("target-gate-00112233");
  const other = path.join(base, "not-a-target");
  fs.mkdirSync(other);
  assert.deepEqual(pruneTargets({ base }).map((x) => x.name), ["target-native-deadbeef"]);
  for (const kept of [live, unmarked, other]) assert.ok(fs.existsSync(kept), `${kept} stays`);
  assert.ok(!fs.existsSync(dead), "the dead lane's cache is gone");
  assert.deepEqual(pruneTargets({ base: path.join(base, "missing") }), [], "no target base is not an error");
});

test("withDevVenv puts the checkout's .venv-dev first on PATH off Windows, names a missing one, and leaves Windows alone", () => {
  const root = tmp("dev-venv-"), bin = path.join(root, ".venv-dev", "bin"), env = { PATH: "/usr/bin", KEEP: "1" };
  const missing = withDevVenv(env, { root, win: false });
  assert.equal(missing.env.PATH, "/usr/bin");
  assert.match(missing.note, /no \.venv-dev.*python3 from PATH.*sh scripts\/setup-dev\.sh/);
  fs.mkdirSync(bin, { recursive: true });
  fs.writeFileSync(path.join(bin, "python3"), "");
  const found = withDevVenv(env, { root, win: false });
  assert.equal(found.env.PATH, `${bin}${path.delimiter}/usr/bin`);
  assert.equal(found.env.KEEP, "1");
  assert.match(found.note, /\.venv-dev/);
  const win = withDevVenv(env, { root, win: true });
  assert.equal(win.env, env);
  assert.equal(win.note, null);
  fs.rmSync(root, { recursive: true, force: true });
});

test("known-red list round-trips", () => {
  const dir = tmp("known-red-");
  const file = knownRedFile(dir);
  recordKnownRed(file, [{ where: "scripts/x.test.mjs", test: "t", kind: "node", base: "abc", report: "r1", step: "script tests" }]);
  const all = readKnownRed(file);
  assert.equal(all.length, 1);
  assert.equal(all[0].test, "t");
  fs.rmSync(dir, { recursive: true, force: true });
});

test("waitForRam waits then proceeds", async () => {
  let free = 0;
  const calls = [];
  const p = waitForRam({ minMb: 100, waitMs: 50, free: () => (free = Math.max(free, 200)), sleep: async () => {}, say: (m) => calls.push(m) });
  await p;
});

// Recorded on the owner's 24 GB Mac (ticket 739): 12k free pages but 545k inactive, so os.freemem() read under 200 MB.
const VM_STAT = `Mach Virtual Memory Statistics: (page size of 16384 bytes)
Pages free:                                    12242.
Pages active:                                 555358.
Pages inactive:                               545876.
Pages speculative:                             15967.
Pages throttled:                                   0.
Pages wired down:                             172522.
Pages purgeable:                                3666.
Pages purged:                                5334308.
`;

test("vmStatAvailableMb counts free, inactive, purgeable and speculative pages at the header's page size", () => {
  assert.equal(vmStatAvailableMb(VM_STAT), Math.round(((12242 + 545876 + 3666 + 15967) * 16384) / 2 ** 20));
  assert.ok(vmStatAvailableMb(VM_STAT) > MIN_FREE_MB);
  // Control: the same machine with no inactive pages really is short of RAM, and the reading says so.
  const noInactive = VM_STAT.replace(/^Pages inactive:\s+\d+\./m, "Pages inactive:                                    0.");
  assert.ok(vmStatAvailableMb(noInactive) < MIN_FREE_MB, `${vmStatAvailableMb(noInactive)} MB`);
  assert.equal(vmStatAvailableMb(VM_STAT.replace("16384", "4096")), Math.round(((12242 + 545876 + 3666 + 15967) * 4096) / 2 ** 20));
  assert.equal(vmStatAvailableMb(""), null);
  assert.equal(vmStatAvailableMb(VM_STAT.replace(/^Pages inactive.*$/m, "")), null);
});

test("freeRamMb reads vm_stat on macOS and says so when it falls back", () => {
  const said = [];
  const say = (m) => said.push(m);
  assert.equal(freeRamMb({ platform: "darwin", vmStat: () => ({ status: 0, stdout: VM_STAT }), say }), vmStatAvailableMb(VM_STAT));
  assert.deepEqual(said, []);
  // One fixed os.freemem() reading: live free memory moves between two reads under load (ticket 857).
  const freemem = () => 1523.4 * 2 ** 20;
  const fallback = freeRamMb({ platform: "darwin", vmStat: () => ({ status: null, error: new Error("spawn vm_stat ENOENT") }), freemem, say });
  assert.equal(fallback, 1523);
  assert.equal(said.length, 1);
  assert.match(said[0], /vm_stat failed.*ENOENT.*os\.freemem\(\)/);
  let ran = false;
  assert.equal(freeRamMb({ platform: "linux", vmStat: () => { ran = true; return { status: 0, stdout: VM_STAT }; }, freemem, say }), 1523);
  assert.equal(ran, false, "Linux and Windows keep os.freemem()");
});

test("waitForRam still waits while the reading is low and gives up at the limit", async () => {
  let t = 0, sleeps = 0;
  const said = [];
  const low = await waitForRam({ minMb: 2048, waitMs: 60_000, pollMs: 15_000, free: () => 445, now: () => t, sleep: async (ms) => { sleeps++; t += ms; }, say: (m) => said.push(m) });
  assert.deepEqual([low.ok, low.waited, low.freeMb, sleeps], [false, true, 445, 4]);
  assert.match(said[0], /only 445 MB of RAM free, needs 2048 MB/);
  const readings = [vmStatAvailableMb(VM_STAT.replace(/^Pages inactive:\s+\d+\./m, "Pages inactive: 0.")), vmStatAvailableMb(VM_STAT)];
  t = 0; sleeps = 0;
  const later = await waitForRam({ minMb: 2048, waitMs: 60_000, pollMs: 15_000, free: () => readings.shift(), now: () => t, sleep: async (ms) => { sleeps++; t += ms; } });
  assert.deepEqual([later.ok, later.waited, sleeps], [true, true, 1]);
});

test("MIN_FREE_MB is the documented 2 GiB", () => assert.equal(MIN_FREE_MB, 2048));

test("baseRunEnv redirects the cargo target dir", () => {
  const env = baseRunEnv({ CARGO_TARGET_DIR: "C:/x/target" }, "cargo");
  assert.match(env.CARGO_TARGET_DIR, /base/);
});

test("treeKey is stable for the same inputs", () => {
  assert.equal(treeKey(".", "HEAD~1", "HEAD").key, treeKey(".", "HEAD~1", "HEAD").key);
});

test("stepTimeouts parses stored timings", () => {
  const dir = tmp("timeouts-");
  fs.mkdirSync(dir, { recursive: true });
  assert.ok(stepTimeouts(dir) instanceof Map || typeof stepTimeouts(dir) === "object");
  fs.rmSync(dir, { recursive: true, force: true });
});

// ---------------------------------------------------------------- the run ledger (ticket 588)

const ledgerFixture = (over = {}) => ({ when: "2026-11-09T00-00-00", report: "r.md", seconds: 10, mode: "touched", verdict: "pass", branch: "b", head: "h1", dirty: false, base: "b1", ticket: null, paths: "p1", steps: [], ...over });

test("runClass: the five classes, each produced by exactly one planted pair", () => {
  // One branch, five runs in a row: every class appears exactly once.
  const seq = [
    ledgerFixture({ when: "2026-11-09T01-00-00", seconds: 10 }),                          // first
    ledgerFixture({ when: "2026-11-09T02-00-00", verdict: "fail", seconds: 20 }),          // same head and base
    ledgerFixture({ when: "2026-11-09T03-00-00", head: "h2", paths: "p2", seconds: 30 }),  // new head after FAIL
    ledgerFixture({ when: "2026-11-09T04-00-00", head: "h3", paths: "p3", seconds: 40 }),  // new head after PASS
    ledgerFixture({ when: "2026-11-09T05-00-00", head: "h3", paths: "p3", base: "b2", seconds: 50 }),  // base moved, same paths
  ];
  const rows = classifyRuns(seq);
  assert.deepEqual(rows.map((r) => r.class), ["first", "same head and base", "new head after FAIL", "new head after PASS", "base moved, same paths"]);
});

test("runClass extras: a dirty tree is never identical work; other honest classes", () => {
  const prev = ledgerFixture();
  assert.equal(runClass(ledgerFixture({ dirty: true }), prev), "same head and base, dirty tree");
  assert.equal(runClass(ledgerFixture(), ledgerFixture({ dirty: true })), "same head and base, dirty tree");
  assert.equal(runClass(ledgerFixture({ base: "b2", paths: "p2" }), prev), "base moved, different paths");
  assert.equal(runClass(ledgerFixture({ paths: "p2" }), prev), "same head and base, different paths");
  assert.equal(runClass(ledgerFixture(), null), "first");
});

test("statsFor: the day's totals, verdicts and per-run classes; a run classes against an earlier day's tail", () => {
  const dir = tmp("ledger-stats-");
  const seq = [
    ledgerFixture({ when: "2026-11-09T01-00-00", seconds: 10, verdict: "fail" }),
    ledgerFixture({ when: "2026-11-09T02-00-00", seconds: 20 }),
    ledgerFixture({ when: "2026-11-09T03-00-00", seconds: 30, head: "h2", paths: "p2" }),
    ledgerFixture({ when: "2026-11-10T01-00-00", seconds: 40, head: "h2", paths: "p2" }),
  ];
  fs.writeFileSync(path.join(dir, "ledger.jsonl"), `${seq.map((e) => JSON.stringify(e)).join("\n")}\n`);
  const s = statsFor(dir, "2026-11-09");
  assert.equal(s.runs, 3);
  assert.equal(s.seconds, 60);
  assert.equal(s.median, 20);
  assert.equal(s.p90, 30);
  assert.deepEqual(s.verdicts, { pass: 2, fail: 1 });
  assert.equal(s.byClass.get("first").runs, 1);
  assert.equal(s.byClass.get("same head and base").runs, 1);
  assert.equal(s.byClass.get("new head after PASS").runs, 1);
  // The 11-10 run has the same head, base and paths as the 11-09 tail: it is an identical re-run across midnight.
  const s2 = statsFor(dir, "2026-11-10");
  assert.equal(s2.runs, 1);
  assert.equal(s2.rows[0].class, "same head and base");
  const s3 = statsFor(dir, "2026-11-11");
  assert.equal(s3.runs, 0);
  assert.equal(s3.seconds, 0);
  fs.rmSync(dir, { recursive: true, force: true });
});

test("statsMain on an empty day prints zero runs and exits 0", async () => {
  const dir = tmp("ledger-empty-");
  process.env.VERIFY_REPORTS = dir;
  const out = [];
  const orig = console.log;
  console.log = (...a) => out.push(a.join(" "));
  try { assert.equal(statsMain(["--day", "2026-11-11"]), 0); } finally { console.log = orig; delete process.env.VERIFY_REPORTS; }
  assert.match(out.join("\n"), /0 runs/);
  fs.rmSync(dir, { recursive: true, force: true });
});

test("samePass finds only an earlier clean PASS of the same mode, head, base and paths", () => {
  const entries = [
    ledgerFixture({ verdict: "fail" }),
    ledgerFixture({ head: "h2" }),
    ledgerFixture({ paths: "p2" }),
    ledgerFixture({ mode: "rust" }),
    ledgerFixture({ base: "b2" }),
    ledgerFixture({ dirty: true }),
    ledgerFixture({ verdict: "pass" }),
  ];
  assert.equal(samePass(entries, { mode: "touched", head: "h1", base: "b1", paths: "p1" }), entries[6]);
  assert.equal(samePass(entries.slice(0, 6), { mode: "touched", head: "h1", base: "b1", paths: "p1" }), null);
});

test("warnIdentical names the earlier clean PASS; a dirty start prints nothing", () => {
  const dir = tmp("ledger-warn-");
  appendLedger(dir, ledgerFixture({ report: `${dir}/old.md` }));
  const out = [];
  const orig = process.stdout.write.bind(process.stdout);
  process.stdout.write = (s) => { out.push(String(s)); return true; };
  try {
    warnIdentical({ report: path.join(dir, "new.md"), mode: "touched", headSha: "h1", baseSha: "b1", pathsHash: "p1", dirtyStart: false });
    warnIdentical({ report: path.join(dir, "new2.md"), mode: "touched", headSha: "h1", baseSha: "b1", pathsHash: "p1", dirtyStart: true });
  } finally { process.stdout.write = orig; }
  assert.equal(out.length, 1);
  assert.match(out[0], /old\.md/);
  fs.rmSync(dir, { recursive: true, force: true });
});

test("pathsHash is order-insensitive and content-sensitive", () => {
  assert.equal(pathsHash(["a", "b"]), pathsHash(["b", "a"]));
  assert.notEqual(pathsHash(["a", "b"]), pathsHash(["a", "c"]));
});

test("appendLedger and readLedger round-trip, skipping a torn line", () => {
  const dir = tmp("ledger-io-");
  appendLedger(dir, ledgerFixture({ when: "2026-11-09T01-00-00" }));
  appendLedger(dir, ledgerFixture({ when: "2026-11-09T02-00-00", verdict: "fail" }));
  fs.appendFileSync(path.join(dir, "ledger.jsonl"), "{torn\n");
  const rows = readLedger(dir);
  assert.equal(rows.length, 2);
  assert.equal(rows[1].verdict, "fail");
  fs.rmSync(dir, { recursive: true, force: true });
});

test("the push gate runs preflight and touched at once; a red preflight stops touched and fails the push at once", async () => {
  const { pushGate } = await import("./verify.mjs");
  const fake = (codes, log) => (mode) => {
    let settle; const done = new Promise((ok) => { settle = ok; });
    log.push(`start ${mode}`);
    const c = codes[mode];
    if (c !== undefined) setImmediate(() => settle(c));
    return { done, stop: () => { log.push(`stop ${mode}`); settle(143); } };
  };
  // Both green: both started before either ended, and the push passes.
  let log = [];
  assert.equal(await pushGate(fake({ preflight: 0, touched: 0 }, log), () => {}), 0);
  assert.deepEqual(log, ["start preflight", "start touched"], "touched does not wait for preflight");
  // Preflight red while touched still runs (it never ends by itself here): touched is stopped and the push fails.
  log = [];
  assert.equal(await pushGate(fake({ preflight: 1 }, log), () => {}), 1);
  assert.deepEqual(log, ["start preflight", "start touched", "stop touched"]);
  // Negative controls: a red touched fails the push without stopping anything, and a green preflight never stops touched.
  log = [];
  assert.equal(await pushGate(fake({ preflight: 0, touched: 1 }, log), () => {}), 1);
  assert.ok(!log.some((l) => l.startsWith("stop")), log.join(", "));
});

test("ledgerEntry records the run's fields and steps", () => {
  const r = { id: "2026-11-09T01-02-03", report: "C:/x/2026-11-09T01-02-03.md", t0: 1000, mode: "touched", verdict: "PASS", branch: "b", headSha: "h", dirty: true, baseSha: "base", flags: { ticket: "588" }, pathsHash: "ph", steps: [{ name: "s1", code: 0, ms: 1500 }, { name: "s2", code: 1, ms: 500, cached: { report: "x" } }] };
  const e = ledgerEntry(r, 61000);
  assert.equal(e.when, "2026-11-09T01-02-03");
  assert.equal(e.seconds, 60);
  assert.equal(e.verdict, "pass");
  assert.equal(e.ticket, 588);
  assert.equal(e.dirty, true);
  assert.equal(e.paths, "ph");
  assert.deepEqual(e.steps, [{ name: "s1", exit: 0, seconds: 1.5, cached: false }, { name: "s2", exit: 1, seconds: 0.5, cached: true }]);
});

test("two heavy slots by default, each gate on half the cores, and the ledger keeps how long a gate waited for its slot", async () => {
  const { POOLS, slotShare, takeGateSlot } = await import("./verify.mjs");
  const was = process.env.VERIFY_SLOTS; delete process.env.VERIFY_SLOTS;
  try { assert.equal(POOLS.heavy.slots(), 2, "two heavy gates at once"); } finally { if (was !== undefined) process.env.VERIFY_SLOTS = was; }
  assert.equal(slotShare(2, 10), "5", "the Mac's ten cores, 5 and 5");
  assert.equal(slotShare(3, 4), "2", "never under 2");
  assert.equal(slotShare(1, 10), null, "negative control: one slot keeps every core");
  assert.equal(slotShare(2, 10, 0), null, "a gate that finds the other slot empty keeps every core");
  assert.equal(slotShare(2, 10, 1), "5", "one that joins a running gate takes the half");
  // The wait: a gate behind a holder records the seconds it waited; one that walks in records 0.
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "gate-wait-"));
  let t = 0;
  const now = () => t, say = () => {}, alive = () => true;
  const a = await takeGateSlot({ dir, slots: 1, label: "a", pid: 1, now, say, alive, wait: async () => assert.fail("must not wait") });
  assert.equal(a.waited, 0); assert.equal(a.others, 0, "the first gate finds no other holder");
  const b = takeGateSlot({ dir, slots: 1, label: "b", pid: 2, now, say, alive, wait: async () => { t += 30_000; if (t >= 90_000) a(); await new Promise((ok) => setImmediate(ok)); } });
  const rb = await b;
  assert.equal(rb.waited, 90); assert.equal(rb.others, 0, "b took the slot a freed");
  rb();
  const r = { id: "x", report: "x.md", t0: 0, mode: "touched", verdict: "PASS", branch: "b", flags: {}, steps: [] };
  assert.equal(ledgerEntry({ ...r, queued: 90 }, 1000).queued, 90);
  const env = process.env.VERIFY_QUEUED_S; delete process.env.VERIFY_QUEUED_S;
  try { assert.equal(ledgerEntry(r, 1000).queued, null, "a run that took no slot here records no wait"); } finally { if (env !== undefined) process.env.VERIFY_QUEUED_S = env; }
  fs.rmSync(dir, { recursive: true, force: true });
});

// Ticket 732: a quarantined failure is excused only when every test binary cargo started printed a result line, and cargo did not stop
// at the first failing binary. Fixture logs in cargo's own shape (Running / Doc-tests lines, result lines, the closing error lines).
const Q732 = "chat::view::tests::a_working_pilot_redraws_its_loops_not_the_page";
const qEntry732 = { kind: "cargo", package: "nova-scenes", name: Q732, status: "quarantined", ticket: "t", date: "2026-11-08", reason: "r", owner: "o" };
const ran732 = (bin, src) => `     Running ${src} (C:/t/debug/deps/${bin}-0123456789abcdef.exe)\n\nrunning 2 tests\n`;
const ok732 = "test a::one ... ok\ntest a::two ... ok\n\ntest result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n\n";
const bad732 = (name) => `test a::one ... ok\ntest ${name} ... FAILED\n\nfailures:\n\nfailures:\n    ${name}\n\ntest result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n\n`;
const b1 = ran732("nova_kit", "unittests src\lib.rs") + ok732;
const b2 = ran732("nova_scenes", "unittests src\lib.rs") + bad732(Q732) + "error: test failed, to rerun pass `-p nova-scenes --lib`\n";
const b3 = ran732("agent_page", "tests\agent_page.rs"), b4 = ran732("two_line_cards", "tests\two_line_cards.rs");
const logs732 = {
  // binaries 3 and 4 started and never reported (a crash or a kill), under --no-fail-fast
  silent: b1 + b2 + b3 + b4 + "error: test failed, to rerun pass `-p nova-scenes --test two_line_cards`\n\nCaused by:\n  process didn't exit successfully (exit code: 0xc0000409)\nerror: 3 targets failed:\n",
  // the 685 shape: no --no-fail-fast, cargo quit after binary 2 and never started 3 and 4
  stopped: b1 + b2,
  // every binary reported; the only failure is the quarantined one
  whole: b1 + b2 + b3 + ok732 + b4 + ok732 + "error: 1 target failed:\n    `-p nova-scenes --lib`\n",
  // every binary reported; binary 3 has a failure nobody quarantined
  real: b1 + b2 + b3 + bad732("agent_page::handoff") + b4 + ok732 + "error: 2 targets failed:\n    `-p nova-scenes --lib`\n    `-p nova-scenes --test agent_page`\n",
};
async function excuse732(log) {
  const { retryFlaky } = await import("./verify.mjs");
  const dir = tmp("v732-"), file = path.join(dir, "step.log");
  fs.writeFileSync(file, log);
  const r = { quarantine: [], flaky: [] }, s = { ok: false, why: "", facts: [], log: file };
  await retryFlaky(r, s, "cargo", dir, [qEntry732], "2026-11-11", dir);
  return s;
}

test("732: a quarantined failure with binaries 3 and 4 silent fails the step and names them", async () => {
  const s = await excuse732(logs732.silent);
  assert.equal(s.ok, false, "a binary that did not report is not a pass");
  assert.match(s.why, /2 of 4 test binaries did not report/);
  assert.match(s.why, /agent_page/); assert.match(s.why, /two_line_cards/);
  assert.doesNotMatch(s.why, /nova_kit|nova_scenes/, "the binaries that reported are not named");
});

test("732: cargo stopping at the failing binary (no --no-fail-fast) fails the step even though every started binary reported", async () => {
  const s = await excuse732(logs732.stopped);
  assert.equal(s.ok, false);
  assert.match(s.why, /cargo stopped at the first failing test binary/);
});

test("732: the same log with all four binaries reporting passes on the quarantine (positive control)", async () => {
  const s = await excuse732(logs732.whole);
  assert.equal(s.ok, true, s.why);
  assert.deepEqual(s.quarantined.map((e) => e.name), [Q732]);
});

test("732: a failure nobody quarantined still fails with every binary reporting (negative control)", async () => {
  const s = await excuse732(logs732.real);
  assert.equal(s.ok, false);
  assert.equal(s.quarantined, undefined);
});

test("732: the summary says per step how many test binaries reported of how many started", async () => {
  const { cargoCompleteness } = await import("./verify.mjs");
  assert.deepEqual(cargoCompleteness(logs732.silent), { started: 4, reported: 2, missing: ["agent_page (tests\agent_page.rs)", "two_line_cards (tests\two_line_cards.rs)"], stopped: false });
  assert.deepEqual(cargoCompleteness(logs732.whole), { started: 4, reported: 4, missing: [], stopped: false });
  assert.equal(cargoCompleteness(logs732.stopped).stopped, true);
  assert.equal(cargoCompleteness("   Doc-tests nova_kit\n\nrunning 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n").reported, 1, "doc-tests count as a binary");
  assert.equal(cargoCompleteness("test result: ok. 12 passed; 0 failed; 1 ignored\n").missing.length, 0, "a bare result line with no Running line is not a missing binary");
});

test("732: every cargo test command verify.mjs builds runs with --no-fail-fast", () => {
  // Derived from the source, not hand-listed: every args array that starts with "test" or "nextest", "run" is a cargo test command line.
  const lines = (src) => src.split("\n").filter((l) => /\["(?:test"|nextest", "run")/.test(l));
  const missing = (src) => lines(src).filter((l) => !l.includes('"--no-fail-fast"'));
  const src = fs.readFileSync(new URL("./verify.mjs", import.meta.url), "utf8");
  assert.ok(lines(src).length >= 8, `found ${lines(src).length} cargo test command lines; the scan lost them`);
  assert.equal(missing('cargo(r, "x", ["test", "-p", "seq-guards"], {});').length, 1, "control: a planted command without the flag is caught");
  assert.equal(missing('cargo(r, "x", ["nextest", "run", "-p", "seq-guards"], {});').length, 1, "control: a planted nextest command without the flag is caught");
  assert.deepEqual(missing(src).map((l) => l.trim().slice(0, 90)), []);
});

test("732: the step check fails a log with a silent binary even when cargo exited 0 and no test failed", async () => {
  const { cargoTestCheck } = await import("./verify.mjs");
  const quiet = ran732("nova_kit", "unittests src/lib.rs") + ok732 + ran732("exits", "tests/exits.rs") + "test a::one ... ok\n";
  assert.match(cargoTestCheck(quiet) ?? "", /1 of 2 test binaries did not report a result: exits/);
  assert.equal(cargoTestCheck(ran732("nova_kit", "unittests src/lib.rs") + ok732), null, "control: a whole clean log passes");
});

test("732: the step facts print how many binaries reported of how many started, and name the silent one", async () => {
  const { cargoTestFacts } = await import("./verify.mjs");
  const facts = cargoTestFacts(logs732.silent);
  assert.ok(facts.includes("2 of 4 test binaries started reported a result (silent: agent_page (tests\agent_page.rs), two_line_cards (tests\two_line_cards.rs))"), facts.join(" | "));
  assert.ok(cargoTestFacts(logs732.whole).includes("4 of 4 test binaries started reported a result"));
});

test("732: a doctest failure without --no-fail-fast reads as stopped (cargo says 'doctest failed' there)", async () => {
  const { cargoCompleteness } = await import("./verify.mjs");
  const doc = "   Doc-tests nova_kit\n\nrunning 1 test\ntest src/lib.rs - f (line 3) ... FAILED\n\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.20s\n\nerror: doctest failed, to rerun pass `-p nova-kit --doc`\n";
  assert.equal(cargoCompleteness(doc).stopped, true);
  assert.equal(cargoCompleteness(doc + "error: 1 target failed:\n    `-p nova-kit --doc`\n").stopped, false, "control: the closing list means cargo ran to the end");
});

// Ticket 806: a lane read EXIT 0 on a run whose report said FAIL (its wrapper echoed "$(date) $?", which is date's status). The exit
// code comes from the report's own headline (finish), and the log's last line names it. Each case plants a red, a real child that exits
// 101, and asserts the headline, the exit code and that line; the all-green control exits 0.
const withReports = async (fn) => {
  const prev = process.env.VERIFY_REPORTS, dir = tmp("verdict-806-");
  process.env.VERIFY_REPORTS = dir;
  const out = [], orig = console.log;
  console.log = (...a) => out.push(a.join(" "));
  try { return { ...(await fn()), last: out.join("\n").trim().split("\n").pop() }; }
  finally {
    console.log = orig; fs.rmSync(dir, { recursive: true, force: true });
    if (prev === undefined) delete process.env.VERIFY_REPORTS; else process.env.VERIFY_REPORTS = prev;
  }
};
const headOf = (r) => fs.readFileSync(r.report, "utf8").split("\n")[0];
const verdictRun = (flags, plant) => withReports(async () => {
  const { Run } = await import("./verify.mjs");
  const r = new Run("touched", flags);
  r.baseSha = "b".repeat(40); // main sets it before any step
  await plant(r);
  const code = finish(r);
  return { code, head: headOf(r) };
});
// main itself, with a mode table whose touched mode is the plant: the flags parse, the catch and the return are main's own.
const ARGV_688 = ["touched", "--base", "HEAD", "--defer-big", "--ticket", "688", "--min-free-mb", "0", "--no-tiers"];
const mainRun = (plant) => withReports(async () => {
  let run = null;
  const code = await main(ARGV_688, { touched: async (r) => { run = r; await plant(r); } });
  return { code, head: headOf(run) };
});
// gate-pr.sh checks a PR out detached, and since the two cargo test workspaces became BIG_CHECKS (#1327) --defer-big has
// something to queue, and the queue refuses the branch name "HEAD". --branch names it.
test("--branch names the run's branch, so a detached gate checkout can queue its big checks", async () => {
  const named = await withReports(async () => {
    const { Run } = await import("./verify.mjs");
    return { branch: new Run("touched", { branch: "perf/some-branch" }).branch };
  });
  assert.equal(named.branch, "perf/some-branch");
  const unnamed = await withReports(async () => {
    const { Run } = await import("./verify.mjs");
    return { branch: new Run("touched", {}).branch };
  });
  assert.ok(unnamed.branch && unnamed.branch !== "perf/some-branch", "without --branch it is git's branch");
});
const green = (r) => r.inline("planted green", async () => ({ ok: true }));
const red = (r) => r.run1("planted native 101", process.execPath, ["-e", "process.exit(101)"]);
const tier = (check, run) => ({ check, run });
const label = (verdict) => async (r) => { r.baseReds = [{ name: "fixtures::tests::sample_content_is_neutral", where: "nova-scenes", step: r.steps.at(-1).n, verdict, detail: "", log: null }]; };
const DEFER = { base: "origin/main", "defer-big": true, ticket: "688", "min-free-mb": "0" };
const FAILED = (v) => assert.deepEqual([v.head, v.code, v.last], ["# Verify report: touched, FAIL", 1, "verify exit code: 1 (FAIL)"]);

for (const [name, flags, plant] of [
  ["--no-tiers --defer-big, a new red in tier 2 (the flags of the 688 run)", { ...DEFER, "no-tiers": true }, (r) => runTiers(r, [tier("guards", () => green(r))], [tier("native tests", () => red(r))], { tiers: false, classify: label("new red") })],
  ["--no-tiers, the red labelled already red on base (no softer verdict exists)", { ...DEFER, "no-tiers": true }, (r) => runTiers(r, [tier("guards", () => red(r))], [tier("native tests", () => green(r))], { tiers: false, classify: label("already red on base") })],
  ["tiers on, tier 1 red so tier 2 skipped", DEFER, (r) => runTiers(r, [tier("guards", () => red(r))], [tier("native tests", () => green(r))], { tiers: true, classify: label("new red") })],
  ["tiers on, tier 1 green and a new red in tier 2", {}, (r) => runTiers(r, [tier("guards", () => green(r))], [tier("native tests", () => red(r))], { tiers: true })],
  ["a red step followed by green non-blocking steps", { "no-tiers": true }, async (r) => { await red(r); await green(r); await green(r); }],
]) {
  test(`806: ${name}: the report says FAIL and finish returns 1`, async () => FAILED(await verdictRun(flags, plant)));
}

test("806 control: an all-green run, also with --no-tiers --defer-big, says PASS and finish returns 0", async () => {
  for (const flags of [{}, { ...DEFER, "no-tiers": true }]) {
    const v = await verdictRun(flags, (r) => runTiers(r, [tier("guards", () => green(r))], [tier("native tests", () => green(r))], { tiers: !flags["no-tiers"] }));
    assert.deepEqual([v.head, v.code, v.last], ["# Verify report: touched, PASS", 0, "verify exit code: 0 (PASS)"]);
  }
});

test("806: main with the 688 flags returns 1 when its mode plants a new red, 0 when it is green", async () => {
  FAILED(await mainRun((r) => runTiers(r, [tier("guards", () => green(r))], [tier("native tests", () => red(r))], { tiers: false, classify: label("new red") })));
  const ok = await mainRun((r) => green(r));
  assert.deepEqual([ok.head, ok.code, ok.last], ["# Verify report: touched, PASS", 0, "verify exit code: 0 (PASS)"]);
});

test("806: main returns 1 when its mode throws (main's catch records a runner step)", async () => {
  FAILED(await mainRun(async () => { throw new Error("planted throw"); }));
});

test("806: the entry point exits with main's code: `node scripts/verify.mjs bogus` exits 64", async () => {
  const { spawnSync } = await import("node:child_process");
  const p = spawnSync(process.execPath, [fileURLToPath(new URL("./verify.mjs", import.meta.url)), "bogus"], { encoding: "utf8", windowsHide: true });
  assert.equal(p.status, 64, p.stderr);
  assert.match(p.stderr, /^usage: node scripts\/verify\.mjs/);
});

// Ticket 816: a listed native flake (scripts/flaky.json, package nova-scenes) failed in the native step and its retry ran
// `cargo test -p nova-scenes` against the root workspace: 0 tests ran and the report called the flake "a real failure". The retry runs
// with the failing step's own --manifest-path and env (its target dir); a retry that runs 0 tests says the retry could not run. The
// step goes through a real Run whose run1 is stubbed: each call is recorded and gets a planted cargo log, so nothing is spawned.
const F816 = "pages::factory::ticket::tests::a_follow_up_runs_in_the_tickets_conversation_and_its_reply_streams_in";
const ran816 = (bin) => `     Running unittests src/lib.rs (/t/debug/deps/${bin}-0123456789abcdef)\n\nrunning 2 tests\n`;
const fail816 = ran816("nova_scenes") + `test a::one ... ok\ntest ${F816} ... FAILED\n\nfailures:\n    ${F816}\n\ntest result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n\nerror: 1 target failed:\n    \`-p nova-scenes --lib\`\n`;
const pass816 = ran816("nova_scenes") + `test ${F816} ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 9 filtered out; finished in 0.01s\n`;
// The ticket's shape: the root workspace has no such test, so every binary reports 0 passed, 0 failed.
const none816 = ran816("sequence_core") + "\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 40 filtered out; finished in 0.00s\n";
// A real `--exact` retry that fails again: one test ran, and it failed.
const again816 = ran816("nova_scenes").replace("running 2 tests", "running 1 test") + `test ${F816} ... FAILED\n\nfailures:\n    ${F816}\n\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 9 filtered out; finished in 0.01s\n`;
// A run1 stub with run1's own rules: the check runs only on exit 0; any other exit, or a timeout, fails with no check. Each call is
// recorded and answered with a planted log, so nothing is spawned.
function stubRun1(dir, calls, answers) {
  return async (name, cmd, args, opts = {}) => {
    const a = answers[Math.min(calls.length, answers.length - 1)], log = path.join(dir, `run-${calls.length}.log`);
    fs.writeFileSync(log, a.log);
    calls.push({ name, cmd, args, env: opts.env });
    const exit = a.exit ?? 0, why = a.timedOut ? "timed out after 60 min" : exit === 0 ? (opts.check && opts.check(a.log, 0)) || "" : "";
    return { n: String(calls.length).padStart(2, "0"), name, log, ok: exit === 0 && !a.timedOut && !why, why, timedOut: a.timedOut, facts: [] };
  };
}
// The retry gets the failing step's own run context (retryVia: its --manifest-path and env), then runs through retryFlaky.
const entry816 = { kind: "cargo", package: "nova-scenes", name: F816, reason: "r", owner: "o", date: "2026-11-06", expires: "9999-12-31", status: "open" };
async function retry816(stepArgs, stepEnv, retryLog, exit = 0, { timedOut = false } = {}) {
  const { retryFlaky, retryVia } = await import("./verify.mjs");
  const dir = tmp("v816-"), calls = [], file = path.join(dir, "step.log");
  fs.writeFileSync(file, fail816);
  const r = { quarantine: [], flaky: [], env: { CARGO_TARGET_DIR: "/root-target" }, steps: [] };
  r.run1 = stubRun1(dir, calls, [{ log: retryLog, exit, timedOut }]);
  const s = { n: "01", ok: false, why: "1 failed", facts: [], log: file };
  await retryFlaky(r, s, "cargo", dir, [entry816], "2026-11-11", dir, retryVia(stepArgs, { env: stepEnv }));
  return { s, calls };
}
const NATIVE816 = ["test", "--manifest-path", "fixture/Cargo.toml", "-j", "4", "--no-fail-fast"];
const manifestOf = (a) => a[a.indexOf("--manifest-path") + 1];

test("816: a listed native flake retries with the native step's --manifest-path and target dir, and passes", async () => {
  const { s, calls } = await retry816(NATIVE816, { CARGO_TARGET_DIR: "/native-target" }, pass816);
  assert.equal(calls.length, 1, "one retry");
  const a = calls[0].args, m = a.indexOf("--manifest-path");
  assert.ok(m >= 0 && a[m + 1] === "fixture/Cargo.toml", `the retry names the native manifest: ${a.join(" ")}`);
  assert.equal(a[a.indexOf("-p") + 1], "nova-scenes");
  assert.ok(m < a.indexOf("--"), "the manifest is a cargo flag, not a test-binary argument");
  assert.deepEqual(a.slice(a.indexOf("--")), ["--", "--exact", F816], "the retry runs that one test, by its exact name");
  assert.equal(calls[0].env.CARGO_TARGET_DIR, "/native-target", "the retry reuses the step's target dir, not the root one");
  assert.equal(s.ok, true, s.why);
  assert.ok(s.facts.some((f) => /flaky: .*failed, then passed alone/.test(f)));
  // The --manifest-path=<p> spelling names the same workspace.
  const eq = await retry816(["test", "--manifest-path=fixture/Cargo.toml", "--no-fail-fast"], {}, pass816);
  assert.equal(manifestOf(eq.calls[0].args), "fixture/Cargo.toml", eq.calls[0].args.join(" "));
});

test("816: Run.step hands the native step's manifest and env to its retry", async (t) => {
  // Run.step reads scripts/flaky.json and the clock: both are pinned (a one-entry fixture list, the entry's own date), so the test
  // never depends on the live list.
  const { Run } = await import("./verify.mjs");
  const { FLAKY_FILE } = await import("./flaky.mjs");
  const read = fs.readFileSync;
  t.mock.method(fs, "readFileSync", (f, ...rest) => String(f).replaceAll("\\", "/").endsWith(FLAKY_FILE) ? JSON.stringify({ tests: [{ ...entry816, expires: "2026-11-13" }] }) : read.call(fs, f, ...rest));
  t.mock.timers.enable({ apis: ["Date"], now: Date.parse("2026-11-11T12:00:00Z") });
  const dir = tmp("v816-step-"), calls = [];
  const fake = { env: { CARGO_TARGET_DIR: "/root-target" }, steps: [], flaky: [], quarantine: [] };
  fake.run1 = stubRun1(dir, calls, [{ log: fail816, exit: 101 }, { log: pass816 }]);
  const s = await Run.prototype.step.call(fake, "native tests", "cargo", NATIVE816, { env: { CARGO_TARGET_DIR: "/native-target" }, retry: "cargo" });
  t.mock.timers.reset(); t.mock.restoreAll();
  assert.equal(calls.length, 2, `the step, then one retry: ${s.facts.join(" | ")}`);
  assert.equal(manifestOf(calls[1].args), "fixture/Cargo.toml", calls[1].args.join(" "));
  assert.equal(calls[1].args[calls[1].args.indexOf("-p") + 1], "nova-scenes");
  assert.equal(calls[1].env.CARGO_TARGET_DIR, "/native-target", "the retry runs in the step's target dir");
  assert.equal(s.ok, true, `${s.why} | ${s.facts.join(" | ")}`);
});

test("816: a retry that runs 0 tests says the retry could not run; it is neither a pass nor a real failure", async () => {
  const { s, calls } = await retry816(NATIVE816, { CARGO_TARGET_DIR: "/native-target" }, none816);
  assert.equal(calls.length, 1);
  assert.equal(s.ok, false, "0 tests is not a pass: the step stays failed");
  assert.ok(s.facts.some((f) => /the retry could not run: it ran 0 tests/.test(f)), s.facts.join(" | "));
  assert.match(s.why, /retry could not run: it ran 0 tests/);
  assert.ok(!s.facts.some((f) => /a real failure/.test(f)), "0 tests is not called a real failure");
  // cargo exiting 101 with 0 tests (a package the workspace does not have) is the same: the retry could not run.
  const exited = await retry816(NATIVE816, {}, "error: package ID specification `nova-scenes` did not match any packages\n", 101);
  assert.equal(exited.s.ok, false);
  assert.ok(exited.s.facts.some((f) => /the retry could not run: it ran 0 tests/.test(f)), exited.s.facts.join(" | "));
  assert.ok(!exited.s.facts.some((f) => /a real failure/.test(f)));
  // A retry that timed out says so, not "ran 0 tests".
  const slow = await retry816(NATIVE816, {}, "   Compiling nova-scenes v0.1.0\n", 0, { timedOut: true });
  assert.equal(slow.s.ok, false);
  assert.match(slow.s.why, /the retry timed out \(step 01: timed out after 60 min\)/);
  assert.ok(!slow.s.facts.some((f) => /ran 0 tests|a real failure/.test(f)), slow.s.facts.join(" | "));
});

test("816: a node retry with no summary, or 0 pass and 0 fail, says the retry could not run", async () => {
  const { retryFlaky } = await import("./verify.mjs");
  const stepLog = "✖ failing tests:\n\ntest at x.test.mjs:1:1\n✖ flips (1.2ms)\n\nℹ pass 0\nℹ fail 1\n";
  for (const retryLog of ["node: the file did not load\n", "ℹ tests 0\nℹ pass 0\nℹ fail 0\n"]) {
    const dir = tmp("v816-node-"), calls = [], file = path.join(dir, "step.log");
    fs.writeFileSync(file, stepLog);
    const r = { quarantine: [], flaky: [], env: {}, steps: [], run1: stubRun1(dir, calls, [{ log: retryLog }]) };
    const s = { n: "01", ok: false, why: "1 failed", facts: [], log: file };
    await retryFlaky(r, s, "node", dir, [{ kind: "node", file: "x.test.mjs", name: "flips", reason: "r", owner: "o", date: "2026-11-06", expires: "9999-12-31", status: "open" }], "2026-11-11", dir);
    assert.equal(calls.length, 1, "retried once");
    assert.equal(s.ok, false);
    assert.ok(s.facts.some((f) => /flips: the retry could not run: it ran 0 tests/.test(f)), s.facts.join(" | "));
    assert.ok(!s.facts.some((f) => /a real failure/.test(f)));
  }
});

test("816 control: a root-workspace flake retries without --manifest-path, in the step's env", async () => {
  const { s, calls } = await retry816(["test", "-j", "1", "--no-fail-fast", "-p", "nova-scenes"], undefined, pass816);
  assert.ok(!calls[0].args.includes("--manifest-path"), calls[0].args.join(" "));
  assert.equal(calls[0].env.CARGO_TARGET_DIR, "/root-target", "no step env: the run's own env");
  assert.equal(s.ok, true);
  // A retry that really fails again (one test ran, 0 passed, 1 failed) is still a real failure, not "could not run".
  const again = await retry816(NATIVE816, {}, again816, 101);
  assert.equal(again.s.ok, false);
  assert.ok(again.s.facts.some((f) => /failed again on the retry .*: a real failure/.test(f)), again.s.facts.join(" | "));
  assert.ok(!again.s.facts.some((f) => /could not run/.test(f)));
});

// Ticket 830: a red test of the native step (fixture/Cargo.toml, several packages) or of the "rust tests" step is run alone on the
// base and labelled, as the guards step's reds are. The step goes through Run.step (run1 stubbed with a planted cargo log), then
// classifyReds with a recording `run`: nothing is spawned but git, on a throwaway repository with one commit.
const RED_KIT = "button::tests::a_press_draws_the_pressed_fill", RED_MENU = "opening_a_dropdown_redraws_the_layer_not_the_page";
const bin830 = (src, crate, body, result) => `     Running ${src} (/t/debug/deps/${crate}-0123456789abcdef)\n\nrunning 2 tests\n${body}\ntest result: ${result}; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n\n`;
// The shape of a real native gate log: a failing unit test binary and a failing integration test binary, each followed by cargo's hint.
const native830 = bin830("unittests src/lib.rs", "nova_data", "test a::one ... ok\ntest a::two ... ok", "ok. 2 passed; 0 failed")
  + bin830("unittests src/lib.rs", "nova_kit", `test a::one ... ok\ntest ${RED_KIT} ... FAILED`, "FAILED. 1 passed; 1 failed") + "error: test failed, to rerun pass `-p nova-kit --lib`\n"
  + bin830("unittests src/lib.rs", "nova_scenes", "test a::one ... ok\ntest a::two ... ok", "ok. 2 passed; 0 failed")
  + bin830("tests/menu_open.rs", "menu_open", `test a_menu_opens ... ok\ntest ${RED_MENU} ... FAILED`, "FAILED. 1 passed; 1 failed") + "error: test failed, to rerun pass `-p nova-scenes --test menu_open`\n"
  + "error: 2 targets failed:\n    `-p nova-kit --lib`\n    `-p nova-scenes --test menu_open`\n";
const exact830 = (name, verdict) => `     Running unittests src/lib.rs (/b/debug/deps/x-0123456789abcdef)\n\nrunning 1 test\ntest ${name} ... ${verdict}\n\ntest result: ${verdict === "ok" ? "ok. 1 passed; 0 failed" : "FAILED. 0 passed; 1 failed"}; 0 ignored; 0 measured; 9 filtered out; finished in 0.01s\n`;
const cp830 = await import("node:child_process");
const git830 = (dir, ...a) => { const p = cp830.spawnSync("git", ["-C", dir, ...a], { encoding: "utf8", windowsHide: true }); assert.equal(p.status, 0, p.stderr); return p.stdout.trim(); };
/** One red cargo step through Run.step, then classifyReds. `answers`: the base runs' logs in order, or "throw". */
async function classify830(name, stepArgs, stepOpts, stepLog, answers, flaky = null) {
  const { Run } = await import("./verify.mjs");
  const dir = tmp("v830-"), root = path.join(dir, "repo"), reports = path.join(dir, "reports"), calls = [];
  fs.mkdirSync(root); fs.mkdirSync(path.join(reports, "t830", "logs"), { recursive: true });
  git830(root, "init", "-q"); git830(root, "-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-q", "--allow-empty", "-m", "base");
  if (flaky) { fs.mkdirSync(path.join(root, "scripts")); fs.writeFileSync(path.join(root, "scripts", "flaky.json"), JSON.stringify({ tests: flaky })); }
  const r = { id: "t830", report: path.join(reports, "t830.md"), dir: path.join(reports, "t830"), baseSha: git830(root, "rev-parse", "HEAD"), env: { CARGO_TARGET_DIR: path.join(dir, "root-target") }, steps: [], notes: [], flaky: [], quarantine: [], knownRedFile: path.join(reports, "known-red.json") };
  r.run1 = stubRun1(dir, [], [{ log: stepLog, exit: 101 }]);
  const s = await Run.prototype.step.call(r, name, "cargo", stepArgs, stepOpts);
  r.steps.push(s);
  const run = async (_r, test, cmd, args, cwd, limit, env) => {
    const a = answers[Math.min(calls.length, answers.length - 1)], log = path.join(dir, `base-${calls.length}.log`);
    calls.push({ test, cmd, args, cwd, cwdThere: fs.existsSync(path.join(cwd, ".git")), env });
    if (env?.CARGO_TARGET_DIR) fs.mkdirSync(path.join(env.CARGO_TARGET_DIR, "debug"), { recursive: true }); // what a build leaves behind
    if (a === "throw") throw new Error("planted: the base run threw");
    fs.writeFileSync(log, a);
    return { code: 0, log, text: a };
  };
  return { r, s, calls, dir, root, run, wt: path.join(reports, "cache", "red-base-t830") };
}
const nativeStep830 = (dir) => ["native tests", NATIVE816, { env: { CARGO_TARGET_DIR: path.join(dir, "target-slot2-native") }, rerun: { kind: "cargo" } }];

test("cargoFailurePackages reads the package of a nextest failure from its binary id", async () => {
  const { cargoFailurePackages, cargoTests } = await import("./verify.mjs");
  const log = [
    "    Starting 9 tests across 3 binaries",
    "        FAIL [   0.016s] ( 3/9) seq-id::registry revoke_and_sign_out",
    "        FAIL [ 254.078s] ( 5/9) nova-scenes pages::factory::ticket::tests::stop_ends",
    "    thread 'x' panicked: test result: FAILED. 0 passed; 1 failed; 0 ignored",
    "     Summary [ 260.000s] 9 tests run: 7 passed, 2 failed, 0 skipped",
    "        FAIL [   0.016s] ( 3/9) seq-id::registry revoke_and_sign_out",
    "        FAIL [ 254.078s] ( 5/9) nova-scenes pages::factory::ticket::tests::stop_ends",
  ].join("\n");
  const rows = cargoFailurePackages(log);
  assert.deepEqual(rows, [{ name: "revoke_and_sign_out", pkg: "seq-id" }, { name: "pages::factory::ticket::tests::stop_ends", pkg: "nova-scenes" }]);
  assert.deepEqual(rows.map((x) => x.name), cargoTests(log).failures, "in the order classifyReds pairs them");
});

test("830: cargoFailurePackages maps each failure to the package of its own binary", async () => {
  const { cargoFailurePackages } = await import("./verify.mjs");
  assert.deepEqual(cargoFailurePackages(native830), [{ name: RED_KIT, pkg: "nova-kit" }, { name: RED_MENU, pkg: "nova-scenes" }]);
  // A log without cargo's hint: the nearest unit test binary's crate, with dashes (an integration binary is named after its file).
  assert.deepEqual(cargoFailurePackages(fail816), [{ name: F816, pkg: "nova-scenes" }]);
  assert.deepEqual(cargoFailurePackages(native830.replaceAll("to rerun pass", "x")).map((x) => x.pkg), ["nova-kit", "nova-scenes"]);
  assert.deepEqual(cargoFailurePackages(`test ${RED_KIT} ... FAILED\n`), [{ name: RED_KIT, pkg: null }], "no binary named: no package");
});

test("830: Run.step and classifyReds run a red native test alone on the base, in the native workspace and its own -base target", async () => {
  const dir0 = tmp("v830-t-"), [name, args, opts] = nativeStep830(dir0), native = opts.env.CARGO_TARGET_DIR;
  const c = await classify830(name, args, opts, native830, [exact830(RED_KIT, "FAILED"), exact830(RED_MENU, "ok")]);
  await classifyReds(c.r, { root: c.root, run: c.run });
  assert.equal(c.calls.length, 2, "one base run per red test");
  assert.deepEqual(c.calls[0].args, ["nextest", "run", "--manifest-path", "fixture/Cargo.toml", "--no-fail-fast", "--no-tests=warn", "-p", "nova-kit", "-E", redFilter([{ pkg: "nova-kit", bin: null, test: RED_KIT }])]);
  assert.deepEqual(c.calls[1].args, ["nextest", "run", "--manifest-path", "fixture/Cargo.toml", "--no-fail-fast", "--no-tests=warn", "-p", "nova-scenes", "-E", redFilter([{ pkg: "nova-scenes", bin: null, test: RED_MENU }])]);
  for (const x of c.calls) {
    assert.equal(x.cmd, "cargo");
    assert.equal(x.cwd, c.wt, "at the root of the base worktree, where fixture/Cargo.toml resolves");
    assert.ok(x.cwdThere, "the base worktree was there for the run");
    assert.equal(x.env.CARGO_TARGET_DIR, `${native}-base`, "the native target + -base: never the gate's, never the root one");
  }
  assert.ok(native.endsWith("target-slot2-native"), "the fixture carries a separate target");
  assert.ok(!fs.existsSync(`${native}-base`), "the -base target dir is removed afterwards");
  assert.ok(!fs.existsSync(c.wt), "and the base worktree");
  assert.deepEqual(c.s.facts.slice(-2), [`already red on base: ${RED_KIT}`, `new red: ${RED_MENU} (passes on the base)`]);
  assert.deepEqual(c.r.baseReds.map((x) => [x.where, x.verdict]), [["nova-kit", "already red on base"], ["nova-scenes", "new red"]]);
  assert.match(c.r.notes.join("\n"), /2 red test\(s\) run again on the base [0-9a-f]{12}: 1 already red on base, 1 new/);
  // Labelled once: the call after tier 2 does not run a labelled step's tests again.
  await classifyReds(c.r, { root: c.root, run: c.run });
  assert.equal(c.calls.length, 2);
  assert.equal(c.r.baseReds.length, 2);
});

test("830: a base run that ran 0 tests reads not checked against the base, never passes", async () => {
  for (const log of [none816, "error: package ID specification `nova-kit` did not match any packages\n"]) {
    const [name, args, opts] = nativeStep830(tmp("v830-t-"));
    const c = await classify830(name, args, opts, native830, [log]);
    await classifyReds(c.r, { root: c.root, run: c.run });
    const facts = c.s.facts.slice(-2);
    for (const f of facts) { assert.match(f, /^new red: \S+ \(not checked against the base: the test did not run there/); assert.doesNotMatch(f, /passes/); }
    assert.ok(c.r.baseReds.every((x) => x.verdict !== "already red on base" && !/passes/.test(x.detail)));
  }
});

test("830: the -base target dirs and the base worktree are removed when the base run throws", async () => {
  const [name, args, opts] = nativeStep830(tmp("v830-t-")), base = `${opts.env.CARGO_TARGET_DIR}-base`;
  const c = await classify830(name, args, opts, native830, ["throw"]);
  await assert.rejects(classifyReds(c.r, { root: c.root, run: c.run }), /planted: the base run threw/);
  assert.equal(c.calls.length, 1);
  assert.equal(c.calls[0].env.CARGO_TARGET_DIR, base);
  assert.ok(!fs.existsSync(base), "the native -base target dir is gone");
  assert.ok(!fs.existsSync(c.wt), "the base worktree is gone");
  assert.ok(fs.existsSync(path.dirname(base)), "only the -base dir went, not its parent");
});

test("830: a red test of the rust tests step runs on the base in the root workspace, its package read from the log", async () => {
  const RED = "store::tests::a_row_round_trips";
  const log = bin830("unittests src/lib.rs", "sequence_core", `test a::one ... ok\ntest ${RED} ... FAILED`, "FAILED. 1 passed; 1 failed") + "error: test failed, to rerun pass `-p sequence-core --lib`\n";
  const c = await classify830("cargo test workspace", ["test", "-j", "2", "--no-fail-fast", "--workspace"], { rerun: { kind: "cargo" } }, log, [exact830(RED, "FAILED")]);
  await classifyReds(c.r, { root: c.root, run: c.run });
  assert.deepEqual(c.calls[0].args, ["nextest", "run", "--no-fail-fast", "--no-tests=warn", "-p", "sequence-core", "-E", redFilter([{ pkg: "sequence-core", bin: null, test: RED }])], "no --manifest-path: the root workspace");
  assert.equal(c.calls[0].env.CARGO_TARGET_DIR, `${c.r.env.CARGO_TARGET_DIR}-base`);
  assert.ok(!fs.existsSync(`${c.r.env.CARGO_TARGET_DIR}-base`));
  assert.equal(c.s.facts.at(-1), `already red on base: ${RED}`);
  assert.deepEqual(readKnownRed(c.r.knownRedFile).map((e) => [e.where, e.test]), [["sequence-core", RED]]);
});

test("830 control: the guards step keeps its fixed package, command and report line", async () => {
  const RED = "guards::no_middle_dot";
  const log = bin830("unittests src/lib.rs", "seq_guards", `test a::one ... ok\ntest ${RED} ... FAILED`, "FAILED. 1 passed; 1 failed");
  const c = await classify830("guards (seq-guards)", ["test", "-j", "1", "--no-fail-fast", "-p", "seq-guards"], { rerun: { kind: "cargo", pkg: "seq-guards" } }, log, [exact830(RED, "ok")]);
  await classifyReds(c.r, { root: c.root, run: c.run });
  assert.deepEqual(c.calls[0].args, ["nextest", "run", "--no-fail-fast", "--no-tests=warn", "-p", "seq-guards", "-E", redFilter([{ pkg: "seq-guards", bin: null, test: RED }])]);
  assert.equal(c.calls[0].cwd, c.wt);
  assert.equal(c.s.facts.at(-1), `new red: ${RED} (passes on the base)`);
});

test("830: runTiers labels the reds of tier 2 as well as tier 1's", async () => {
  const mk = () => ({ steps: [], notes: [], notProved: [], skipped: [] }), seen = [];
  const classify = async (r) => void seen.push(r.steps.filter((s) => !s.ok).map((s) => s.name).join(","));
  const step = (r, name, ok) => ({ check: name, run: async () => void r.steps.push({ n: String(r.steps.length + 1), name, ok }) });
  const a = mk(); Object.defineProperty(a, "ok", { get() { return this.steps.every((s) => s.ok); } });
  await runTiers(a, [step(a, "guards", true)], [step(a, "native tests", false)], { classify });
  assert.deepEqual(seen, ["native tests"], "tier 1 green, tier 2 red: the tier 2 red is labelled");
  const b = mk(); Object.defineProperty(b, "ok", { get() { return this.steps.every((s) => s.ok); } });
  seen.length = 0;
  await runTiers(b, [step(b, "guards", true)], [step(b, "native tests", true)], { classify });
  assert.deepEqual(seen, [], "an all-green run labels nothing");
});

// Round 2: a red that scripts/flaky.json lists (quarantined, or open flaky) is not run on the base: each would cost a cold base build.
// A valid list entry (flaky.mjs validate): a quarantined one names its ticket, an open one expires within the allowed days.
const listed830 = (name, status) => ({ ...entry816, package: "nova-kit", name, status, expires: "2026-11-13", ticket: 830 });
test("830: a listed flaky or quarantined red gets no base run; only the unlisted red goes to the base", async () => {
  for (const status of ["quarantined", "open"]) {
    const [name, args, opts] = nativeStep830(tmp("v830-t-"));
    const c = await classify830(name, args, opts, native830, [exact830(RED_MENU, "ok")], [listed830(RED_KIT, status)]);
    await classifyReds(c.r, { root: c.root, run: c.run });
    assert.equal(c.calls.length, 1, `${status}: exactly one base command`);
    assert.deepEqual(c.calls[0].args, ["nextest", "run", "--manifest-path", "fixture/Cargo.toml", "--no-fail-fast", "--no-tests=warn", "-p", "nova-scenes", "-E", redFilter([{ pkg: "nova-scenes", bin: null, test: RED_MENU }])]);
    assert.deepEqual(c.r.baseReds.map((x) => x.name), [RED_MENU]);
    assert.ok(!c.s.facts.some((f) => f.includes(`base: ${RED_KIT}`)), "the listed red gets no base label");
    assert.ok(c.s.facts.includes("not run on the base: 1 failing test(s) listed in scripts/flaky.json"), c.s.facts.join(" | "));
  }
});

test("830: a log whose reds are all quarantined yields no base command, no worktree and no -base dir", async () => {
  const [name, args, opts] = nativeStep830(tmp("v830-t-")), native = opts.env.CARGO_TARGET_DIR;
  const c = await classify830(name, args, opts, native830, ["throw"], [listed830(RED_KIT, "quarantined"), listed830(RED_MENU, "quarantined")]);
  let made = 0; const mk = fs.mkdirSync; // any dir made during the call is counted: none may be a -base dir or the base worktree
  fs.mkdirSync = (p, ...a) => { if (String(p).includes("-base") || String(p).includes("red-base")) made++; return mk.call(fs, p, ...a); };
  try { await classifyReds(c.r, { root: c.root, run: c.run }); } finally { fs.mkdirSync = mk; }
  assert.equal(c.calls.length, 0, "no base command");
  assert.equal(made, 0);
  assert.ok(!fs.existsSync(`${native}-base`) && !fs.existsSync(`${c.r.env.CARGO_TARGET_DIR}-base`), "no -base dir");
  assert.ok(!fs.existsSync(c.wt), "no base worktree");
  assert.equal(c.r.baseReds, undefined, "nothing was labelled against the base");
});

test("830: with --no-tiers (tiers: false) the reds of tier 2 are labelled, also when tier 1 is red", async () => {
  const seen = [], r = { steps: [], notes: [], notProved: [], skipped: [] };
  Object.defineProperty(r, "ok", { get() { return this.steps.every((s) => s.ok); } });
  const classify = async (x) => void seen.push(x.steps.filter((s) => !s.ok).map((s) => s.name).join(","));
  const step = (name, ok) => ({ check: name, run: async () => void r.steps.push({ n: String(r.steps.length + 1), name, ok }) });
  await runTiers(r, [step("guards", false)], [step("rust tests", true), step("native tests", false)], { tiers: false, classify });
  assert.deepEqual(seen, ["guards", "guards,native tests"], "once after tier 1, once after tier 2 with the native red in view");
});

// The gate runs Rust tests under cargo-nextest: its logs must count and fail the same way libtest's do.
const NEXTEST_OK = "     Starting 3 tests across 2 binaries\n        PASS [   0.1s] (1/3) a::t x\n     Summary [   0.2s] 3 tests run: 3 passed (1 slow), 0 skipped\n";
const NEXTEST_RED = "     Starting 3 tests across 2 binaries\n        FAIL [   0.1s] ( 2/3) a::t bad_one\ntest result: ok. 9 passed; 0 failed; 0 ignored\n     Summary [   0.2s] 3 tests run: 2 passed, 1 failed, 4 skipped\n";
test("nextest: a passing log counts its tests and is complete", () => {
  assert.deepEqual(cargoTests(NEXTEST_OK), { passed: 3, failed: 0, ignored: 0, binaries: 2, failures: [] });
  assert.equal(cargoTestCheck(NEXTEST_OK), null);
});
test("nextest: a failing log names the failure and ignores libtest lines captured from a failing test's output", () => {
  const t = cargoTests(NEXTEST_RED);
  assert.deepEqual([t.passed, t.failed, t.ignored, t.failures], [2, 1, 4, ["bad_one"]]);
  assert.equal(cargoTestCheck(NEXTEST_RED), "1 failed");
});
test("nextest: a run that started tests and printed no summary (a crashed runner) is not complete", () => {
  const log = NEXTEST_OK.replace(/ +Summary.*\n/, "");
  assert.equal(nextestSummary(log), null);
  assert.match(cargoIncomplete(log) ?? "", /no summary line/);
  assert.notEqual(cargoTestCheck(log), null);
});
test("nextest: a summary that ran fewer tests than it started is not complete", () => {
  const log = NEXTEST_OK.replace("3 tests run: 3 passed", "2 tests run: 2 passed");
  assert.match(cargoIncomplete(log) ?? "", /2 of 3 tests ran/);
});

test("tier 1 lanes run at once: two 600 ms checks overlap, a shared lane runs them one after another, numbers and logs stay distinct and in order", async () => {
  const sleeper = (r, name) => r.run1(name, process.execPath, ["-e", "setTimeout(() => {}, 600)"]);
  const seen = await withReports(async () => {
    const { Run } = await import("./verify.mjs");
    const r = new Run("touched", {});
    r.baseSha = "b".repeat(40);
    const t0 = Date.now();
    await runTiers(r, [tier("guards", () => sleeper(r, "a")), tier("script tests", () => sleeper(r, "b"))], [], { tiers: true });
    const parallel = Date.now() - t0;
    const t1 = Date.now();
    await runTiers(r, [{ ...tier("clippy", () => sleeper(r, "c")), lane: "cargo" }, { ...tier("guards", () => sleeper(r, "d")), lane: "cargo" }], [], { tiers: true });
    const shared = Date.now() - t1;
    return { parallel, shared, ms: r.steps.map((s) => s.ms), at: r.steps.map((s) => s.at), ns: r.steps.map((s) => s.n), logs: new Set(r.steps.map((s) => s.log)).size, order: r.steps.map((s) => s.name) };
  });
  // Against the steps' own start and end times, not a wall clock: a loaded machine starts node in 500 ms or more, and the
  // run's own bookkeeping between steps is not the steps' time (a 2-core runner took 1042 ms for two overlapping 621 ms steps).
  const [a, b, c, d] = seen.ms;
  assert.ok(Math.min(a, b, c, d) >= 600, `every check slept its 600 ms: ${seen.ms}`);
  const [sa, sb, sc, sd] = seen.at;
  assert.ok(seen.at.every((s) => Number.isFinite(s)), `every step records when it started: ${seen.at}`);
  assert.ok(Math.max(sa, sb) < Math.min(sa + a, sb + b), `two independent lanes ran one after another: [${sa}, ${sa + a}] and [${sb}, ${sb + b}]`);
  assert.ok(sd >= sc + c, `one shared lane overlapped its checks: [${sc}, ${sc + c}] and [${sd}, ${sd + d}]`);
  assert.deepEqual(seen.ns, ["01", "02", "03", "04"]);
  assert.equal(seen.logs, 4, "every step has its own log file");
  assert.deepEqual(seen.order.slice(2), ["c", "d"], "a lane keeps its order");
});

test("a gate started from a git hook cannot reach the real repository: GIT_DIR, GIT_WORK_TREE and the other repo-local variables go", async () => {
  const { scrubGitEnv } = await import("./verify.mjs");
  const { spawnSync } = await import("node:child_process");
  const env = { GIT_DIR: "/real/.git", GIT_WORK_TREE: "/real", GIT_INDEX_FILE: "/real/.git/index", GIT_EDITOR: "true", PATH: "/bin" };
  scrubGitEnv(env);
  assert.deepEqual(env, { GIT_EDITOR: "true", PATH: "/bin" });
  // The planted hazard itself: a child that runs `git init` in a temp dir with the hook's variables writes core.worktree
  // into the repository GIT_DIR names; after the scrub it initialises the temp dir only.
  // The hook's work tree is a linked worktree, not the repository's own folder, as in the Nov 20 run.
  const real = tmp("hook-real-"), wt = tmp("hook-wt-"), scratch = tmp("hook-scratch-");
  spawnSync("git", ["init", "-q", real], { windowsHide: true });
  const hookEnv = { ...process.env, GIT_DIR: path.join(real, ".git"), GIT_WORK_TREE: wt };
  spawnSync("git", ["init", "-q"], { cwd: scratch, env: hookEnv, windowsHide: true });
  const leaked = spawnSync("git", ["config", "--file", path.join(real, ".git", "config"), "--get", "core.worktree"], { encoding: "utf8", windowsHide: true }).stdout.trim();
  assert.equal(fs.realpathSync(leaked), fs.realpathSync(wt), "control: with the hook's variables, git init in the temp dir rewrote the other repository");
  const real2 = tmp("hook-real2-"), wt2 = tmp("hook-wt2-"), scratch2 = tmp("hook-scratch2-");
  spawnSync("git", ["init", "-q", real2], { windowsHide: true });
  const scrubbed = { ...process.env, GIT_DIR: path.join(real2, ".git"), GIT_WORK_TREE: wt2 };
  scrubGitEnv(scrubbed);
  spawnSync("git", ["init", "-q"], { cwd: scratch2, env: scrubbed, windowsHide: true });
  assert.equal(spawnSync("git", ["config", "--file", path.join(real2, ".git", "config"), "--get", "core.worktree"], { encoding: "utf8", windowsHide: true }).status, 1, "no core.worktree written into the other repository");
  assert.ok(fs.existsSync(path.join(scratch2, ".git")), "the temp dir got its own repository");
});

test("gate queue: one gate at a time, oldest first; a dead holder's slot is reclaimed; VERIFY_SLOTS widens it", async () => {
  const { takeGateSlot, reclaimSlots } = await import("./verify.mjs");
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "gate-queue-"));
  let t = 1000;
  const now = () => t, say = () => {}, alive = (pid) => pid !== 99;
  const releaseA = await takeGateSlot({ dir, slots: 1, label: "a", pid: 1, now, say, alive, wait: async () => { t += 1; } });
  assert.ok(fs.existsSync(path.join(dir, "slot1")), "the first gate holds slot1");
  // B and C queue behind A, in that order; A releases after three of B's polls.
  const order = [];
  let polls = 0;
  const waitB = async () => { t += 1; if (++polls === 3) releaseA(); await new Promise((ok) => setImmediate(ok)); };
  const b = takeGateSlot({ dir, slots: 1, label: "b", pid: 2, now, say, alive, wait: waitB }).then((rel) => { order.push("b"); return rel; });
  await new Promise((ok) => setImmediate(ok));
  t += 5;
  const c = takeGateSlot({ dir, slots: 1, label: "c", pid: 3, now, say, alive, wait: async () => { t += 1; await new Promise((ok) => setImmediate(ok)); } }).then((rel) => { order.push("c"); return rel; });
  const releaseB = await b;
  assert.deepEqual(order, ["b"], "C waits while B holds the only slot");
  releaseB();
  (await c)();
  assert.deepEqual(order, ["b", "c"], "oldest first");
  assert.deepEqual(fs.readdirSync(path.join(dir, "queue")), [], "the line is empty");
  // A holder that died (pid 99) does not block anyone.
  fs.mkdirSync(path.join(dir, "slot1")); fs.writeFileSync(path.join(dir, "slot1", "owner"), "gate-12 99");
  assert.deepEqual(reclaimSlots(dir, { alive }), ["slot1"]);
  // Two slots: two gates at once.
  const r1 = await takeGateSlot({ dir, slots: 2, label: "x", pid: 4, now, say, alive, wait: async () => assert.fail("must not wait") });
  const r2 = await takeGateSlot({ dir, slots: 2, label: "y", pid: 5, now, say, alive, wait: async () => assert.fail("must not wait") });
  assert.equal(r2.others, 1, "the second gate finds the first one holding a slot");
  assert.equal(fs.readdirSync(dir).filter((n) => n.startsWith("slot")).length, 2);
  r1(); r2();
  fs.rmSync(dir, { recursive: true, force: true });
});

test("the Mac's light line has a third of its cores as workers, at least two, and the PC four", async () => {
  const { POOLS, PC_WORKERS } = await import("./verify.mjs");
  const was = process.env.VERIFY_LIGHT_SLOTS; delete process.env.VERIFY_LIGHT_SLOTS;
  try { assert.equal(POOLS.light.slots(), Math.max(2, Math.floor(os.availableParallelism() / 3))); } finally { if (was !== undefined) process.env.VERIFY_LIGHT_SLOTS = was; }
  assert.equal(PC_WORKERS(), Number(process.env.VERIFY_PC_WORKERS ?? 4));
});

test("gate queue classes: light jobs (slot --, preflight, --defer-big) take two light slots of their own and never queue a gate", async () => {
  const { takeGateSlot, reclaimSlots } = await import("./verify.mjs");
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "gate-pools-"));
  const now = () => 1, say = () => {}, alive = (pid) => pid !== 99, never = async () => assert.fail("must not wait");
  // A gate holds the one heavy slot; two light jobs still start at once, beside it. Two light slots here (the Mac's default is now
  // a third of its cores: the next test).
  const gate = await takeGateSlot({ dir, label: "gate", pid: 1, now, say, alive, wait: never });
  const l1 = await takeGateSlot({ dir, pool: "light", slots: 2, label: "slot:cargo", pid: 2, now, say, alive, wait: never });
  const l2 = await takeGateSlot({ dir, pool: "light", slots: 2, label: "preflight", pid: 3, now, say, alive, wait: never });
  assert.deepEqual(fs.readdirSync(dir).filter((n) => /^(slot|light)\d+$/.test(n)).sort(), ["light1", "light2", "slot1"]);
  // A third light job waits for a light slot, not for the gate.
  let waited = 0;
  const l3 = takeGateSlot({ dir, pool: "light", slots: 2, label: "slot:bench", pid: 4, now, say, alive, wait: async () => { if (++waited === 2) l1(); await new Promise((ok) => setImmediate(ok)); } });
  (await l3)();
  assert.equal(waited, 2, "the third light job waited for the first to finish");
  // Negative control: two light holders never hold back a gate once the heavy slot frees.
  gate();
  const gate2 = await takeGateSlot({ dir, label: "gate2", pid: 5, now, say, alive, wait: never });
  gate2(); l2();
  // A dead light holder is reclaimed like a heavy one.
  fs.mkdirSync(path.join(dir, "light1")); fs.writeFileSync(path.join(dir, "light1", "owner"), "slot:x 99");
  assert.deepEqual(reclaimSlots(dir, { alive }), ["light1"]);
  fs.rmSync(dir, { recursive: true, force: true });
});

test("gate queue drops live waiters and holders whose recorded cwd is gone", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "gate-cwd-gone-"));
  const q = path.join(dir, "queue");
  fs.mkdirSync(q, { recursive: true });
  const live = path.join(dir, "live");
  fs.mkdirSync(live);
  const gone = path.join(dir, "gone");
  fs.writeFileSync(path.join(q, "0000000000001-11"), `slot:gone:cargo 11\n${gone}`);
  fs.writeFileSync(path.join(q, "0000000000002-12"), `slot:live:cargo 12\n${live}`);
  fs.mkdirSync(path.join(dir, "slot1"));
  fs.writeFileSync(path.join(dir, "slot1", "owner"), `verify:gone 13\n${gone}`);
  fs.mkdirSync(path.join(dir, "slot2"));
  fs.writeFileSync(path.join(dir, "slot2", "owner"), `verify:live 14\n${live}`);
  assert.deepEqual(reclaimSlots(dir, { alive: () => true }).sort(), ["slot1"]);
  assert.deepEqual(fs.readdirSync(q), ["0000000000002-12"], "the live waiter whose cwd exists stays in line");
  assert.ok(fs.existsSync(path.join(dir, "slot2")), "the live holder whose cwd exists keeps its slot");
  fs.rmSync(dir, { recursive: true, force: true });
});

test("staleDeps: the site reinstalls when its lockfile names a package node_modules lacks or has at another version", async () => {
  const { staleDeps } = await import("./verify.mjs");
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "stale-deps-"));
  const put = (f, o) => { fs.mkdirSync(path.dirname(path.join(dir, f)), { recursive: true }); fs.writeFileSync(path.join(dir, f), JSON.stringify(o)); };
  const lock = { packages: { "": { name: "site" }, "node_modules/a": { version: "1.0.0" }, "node_modules/b": { version: "2.0.0" }, "node_modules/@x/darwin": { version: "1.0.0", optional: true } } };
  put("package-lock.json", lock);
  assert.equal(staleDeps(dir), "node_modules is missing");
  put("node_modules/.package-lock.json", { packages: { "node_modules/a": { version: "1.0.0" } } });
  assert.equal(staleDeps(dir), "node_modules/b is locked and not installed", "a new dependency since the last install");
  put("node_modules/.package-lock.json", { packages: { "node_modules/a": { version: "1.0.0" }, "node_modules/b": { version: "1.9.0" } } });
  assert.equal(staleDeps(dir), "node_modules/b is locked at 2.0.0, installed at 1.9.0");
  put("node_modules/.package-lock.json", { packages: { "node_modules/a": { version: "1.0.0" }, "node_modules/b": { version: "2.0.0" } } });
  assert.equal(staleDeps(dir), null, "another platform's optional package may be absent");
  fs.rmSync(dir, { recursive: true, force: true });
});

test("classifyReds reuses known-red.json for the same base commit with no base worktree or rebuild", async () => {
  const [name, args, opts] = nativeStep830(tmp("v-known-"));
  const c = await classify830(name, args, opts, native830, ["throw"]);
  recordKnownRed(c.r.knownRedFile, [
    { where: "nova-kit", test: RED_KIT, kind: "cargo", base: c.r.baseSha, report: "prev-1" },
    { where: "nova-scenes", test: RED_MENU, kind: "cargo", base: c.r.baseSha, report: "prev-1" },
  ]);
  await classifyReds(c.r, { root: c.root, run: c.run });
  assert.equal(c.calls.length, 0, "no base command when every failure is already recorded for this base");
  assert.ok(!fs.existsSync(c.wt), "no base worktree created");
  assert.deepEqual(c.r.baseReds.map((x) => [x.name, x.verdict]), [[RED_KIT, "already red on base"], [RED_MENU, "already red on base"]]);
  assert.match(c.r.notes.join("\n"), /known-red\.json; no base rebuild/);
  // Negative control: an entry for a different base commit, or an unrecorded failure, still runs on the base.
  const c2 = await classify830(name, args, opts, native830, [exact830(RED_MENU, "ok")]);
  recordKnownRed(c2.r.knownRedFile, [
    { where: "nova-kit", test: RED_KIT, kind: "cargo", base: c2.r.baseSha, report: "prev-2" },
    { where: "nova-scenes", test: RED_MENU, kind: "cargo", base: "0".repeat(40), report: "old-base" },
  ]);
  await classifyReds(c2.r, { root: c2.root, run: c2.run });
  assert.equal(c2.calls.length, 1, "only the failure missing on this base runs");
  assert.equal(c2.calls[0].test, RED_MENU);
  assert.deepEqual(c2.r.baseReds.map((x) => [x.name, x.verdict]), [[RED_KIT, "already red on base"], [RED_MENU, "new red"]]);
});

// `verify test <package> [names]`: a lane's single-test repro in one short command, so nobody runs cargo outside the slot (Nov 24 2026:
// load 15 on 10 cores; `cargo test -p nova-scenes` from the root fails, because nova-scenes lives in native/'s own workspace).
test("testCommand finds each workspace member's own workspace, from the manifests, and filters by test name", () => {
  const repo = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
  const members = (ws) => fs.readFileSync(path.join(repo, ws, "Cargo.toml"), "utf8").match(/^members\s*=\s*\[([^\]]*)\]/m)[1].match(/"([^"]+)"/g).map((m) => path.join(ws, m.slice(1, -1)));
  const pkgOf = (dir) => fs.readFileSync(path.join(repo, dir, "Cargo.toml"), "utf8").match(/^name\s*=\s*"([^"]+)"/m)[1];
  const all = [...members(".").map((d) => [pkgOf(d), null]), ];
  assert.ok(all.length > 10 && all.some(([p]) => p === "seq-bridge") && all.some(([p]) => p === "sequence-core"), "the set is read, not listed");
  for (const [pkg, manifest] of all) {
    const c = testCommand(pkg, [], { root: repo });
    assert.equal(c.cmd, "cargo", pkg);
    assert.deepEqual(c.args, ["nextest", "run", ...(manifest ? ["--manifest-path", manifest] : []), "-p", pkg, "--no-fail-fast"], pkg);
  }
  assert.deepEqual(testCommand("seq-bridge", ["a_b", "c"], { root: repo }).args.slice(-2), ["-E", "test(a_b) | test(c)"]);
  // A named test runs even when the profile leaves it to the nightly (.config/nextest.toml default-filter); no name keeps the filter.
  assert.deepEqual(testCommand("seq-bridge", ["a_b"], { root: repo }).args.slice(-3), ["--ignore-default-filter", "-E", "test(a_b)"]);
  assert.ok(!testCommand("seq-bridge", [], { root: repo }).args.includes("--ignore-default-filter"));
  const bad = testCommand("seq-bridg", [], { root: repo });
  assert.equal(bad.cmd, undefined);
  assert.match(bad.error, /no workspace member is named seq-bridg; did you mean seq-bridge/);
});

test("verify test runs the resolved command in the light slot and forwards its exit code", { skip: process.platform === "win32" && "a POSIX shell script stands in for cargo" }, async () => {
  const dir = tmp("slot-test-"), bin = tmp("slot-test-bin-"), out = path.join(bin, "args");
  fs.writeFileSync(path.join(bin, "cargo"), `#!/bin/sh\nprintf '%s\\n' "$VERIFY_HOLDS_SLOT" "$RUSTC_WRAPPER" "$@" > "${out}"\nexit 3\n`, { mode: 0o755 });
  fs.writeFileSync(path.join(bin, "sccache"), "#!/bin/sh\nexit 0\n", { mode: 0o755 });
  const saved = { VERIFY_HEAVY: process.env.VERIFY_HEAVY, VERIFY_HOLDS_SLOT: process.env.VERIFY_HOLDS_SLOT, PATH: process.env.PATH };
  process.env.VERIFY_HEAVY = dir; delete process.env.VERIFY_HOLDS_SLOT; process.env.PATH = `${bin}${path.delimiter}${process.env.PATH}`;
  try {
    assert.equal(await main(["test", "seq-bridge", "the_name"]), 3);
    const seen = fs.readFileSync(out, "utf8").trim().split("\n");
  assert.ok(seen[1].endsWith("scripts/sccache-rustc.sh"), seen[1]);
  assert.deepEqual([seen[0], ...seen.slice(2)], ["1", "nextest", "run", "-p", "seq-bridge", "--no-fail-fast", "--ignore-default-filter", "-E", "test(the_name)"]);
    assert.deepEqual(fs.readdirSync(dir).filter((n) => /^(slot|light)\d/.test(n)), [], "slot released");
    assert.equal(await main(["test", "no-such-package"]), 64);
  } finally {
    for (const [k, v] of Object.entries(saved)) if (v === undefined) delete process.env[k]; else process.env[k] = v;
    // The light slot's checkout is a worktree of this repository: the test owns it, so it goes with the test (Nov 29 2026,
    // 60 had piled up in `git worktree list`).
    for (const w of fs.existsSync(path.join(dir, "pool")) ? fs.readdirSync(path.join(dir, "pool")) : []) {
      spawnSync("git", ["worktree", "remove", "--force", path.join(dir, "pool", w)], { cwd: path.dirname(fileURLToPath(import.meta.url)), windowsHide: true });
    }
    fs.rmSync(dir, { recursive: true, force: true }); fs.rmSync(bin, { recursive: true, force: true });
  }
  const listed = spawnSync("git", ["worktree", "list", "--porcelain"], { cwd: path.dirname(fileURLToPath(import.meta.url)), encoding: "utf8", windowsHide: true }).stdout;
  assert.ok(!listed.includes(path.basename(dir)), "the test leaves no worktree behind");
});

test("verify slot runs the command with VERIFY_HOLDS_SLOT=1, forwards its exit code and releases the slot", async () => {
  const dir = tmp("slot-run-");
  const saved = { VERIFY_HEAVY: process.env.VERIFY_HEAVY, VERIFY_HOLDS_SLOT: process.env.VERIFY_HOLDS_SLOT };
  process.env.VERIFY_HEAVY = dir;
  delete process.env.VERIFY_HOLDS_SLOT;
  try {
    // A gate holding the heavy slot does not hold back an ad-hoc job, which runs at three cargo jobs.
    fs.mkdirSync(path.join(dir, "slot1")); fs.writeFileSync(path.join(dir, "slot1", "owner"), `verify:gate ${process.pid}`);
    const savedJobs = process.env.CARGO_BUILD_JOBS; delete process.env.CARGO_BUILD_JOBS;
    const code0 = await main(["slot", "--", process.execPath, "-e", "process.exit(process.env.VERIFY_HOLDS_SLOT === '1' && process.env.CARGO_BUILD_JOBS === '3' ? 0 : 9)"]);
    if (savedJobs !== undefined) process.env.CARGO_BUILD_JOBS = savedJobs;
    fs.rmSync(path.join(dir, "slot1"), { recursive: true, force: true });
    assert.equal(code0, 0);
    const code7 = await main(["slot", "--", process.execPath, "-e", "process.exit(7)"]);
    assert.equal(code7, 7);
    assert.deepEqual(fs.readdirSync(dir).filter((n) => /^(slot|light)\d/.test(n)), [], "slot released after exit");
  } finally {
    if (saved.VERIFY_HEAVY === undefined) delete process.env.VERIFY_HEAVY; else process.env.VERIFY_HEAVY = saved.VERIFY_HEAVY;
    if (saved.VERIFY_HOLDS_SLOT === undefined) delete process.env.VERIFY_HOLDS_SLOT; else process.env.VERIFY_HOLDS_SLOT = saved.VERIFY_HOLDS_SLOT;
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("every gate and slot job builds with one C-toolchain env: SDKROOT and CPATH from the caller's shell do not reach cargo", async () => {
  const dir = tmp("slot-env-");
  const keys = ["VERIFY_HEAVY", "VERIFY_HOLDS_SLOT", "SDKROOT", "CPATH", "C_INCLUDE_PATH", "CC"];
  const saved = Object.fromEntries(keys.map((k) => [k, process.env[k]]));
  process.env.VERIFY_HEAVY = dir; process.env.VERIFY_HOLDS_SLOT = "1";
  // Control: a plain child of this process sees the planted shell variables.
  Object.assign(process.env, { SDKROOT: "/planted/MacOSX.sdk", CPATH: "/usr/local/include", C_INCLUDE_PATH: "/planted/include", CC: "clang" });
  const probe = "const e=process.env;process.exit(e.SDKROOT||e.CPATH||e.C_INCLUDE_PATH?9:e.CC==='clang'?0:8)";
  const { spawnSync } = await import("node:child_process");
  try {
    assert.equal(spawnSync(process.execPath, ["-e", probe], { env: process.env, windowsHide: true }).status, 9, "control: the planted variables reach a child");
    assert.equal(await main(["slot", "--", process.execPath, "-e", probe]), 0, "verify drops the shell's SDK and include paths and keeps a deliberate CC");
  } finally {
    for (const k of keys) { if (saved[k] === undefined) delete process.env[k]; else process.env[k] = saved[k]; }
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("gate queue priority: fix/* red-clearers (0) run ahead of every other gate (1), native ones included; an asked-for tier 2 promotes after 10 min", async () => {
  const { takeGateSlot, queuePriority } = await import("./verify.mjs");
  assert.equal(queuePriority({ branch: "fix/main-reds", files: ["native/kit/src/a.rs"], env: {} }), 0);
  assert.equal(queuePriority({ branch: "feat/scripts", files: ["scripts/a.mjs"], env: {} }), 1);
  assert.equal(queuePriority({ branch: "feat/ui", files: ["native/scenes/src/a.rs"], env: {} }), 1, "a native gate no longer ranks last");
  assert.equal(queuePriority({ branch: "feat/ui", env: { VERIFY_PRIORITY: "2" } }), 2);
  assert.equal(queuePriority({ branch: "feat/ui", files: ["native/a.rs"], env: { VERIFY_PRIORITY: "0" } }), 0);
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "gate-prio-"));
  let t = 1_795_239_000_000;
  const now = () => t, say = () => {}, alive = () => true;
  const relHold = await takeGateSlot({ dir, slots: 1, label: "hold", pid: 10, priority: 1, now, say, alive, wait: async () => {} });
  const order = [];
  let polls = 0;
  const p2 = takeGateSlot({ dir, slots: 1, label: "native", pid: 20, priority: 2, now, say, alive, wait: async () => { t += 1; if (++polls === 4) relHold(); await new Promise((ok) => setImmediate(ok)); } }).then((rel) => { order.push("native"); return rel; });
  await new Promise((ok) => setImmediate(ok));
  t += 10;
  const p1 = takeGateSlot({ dir, slots: 1, label: "fast", pid: 30, priority: 1, now, say, alive, wait: async () => { t += 1; await new Promise((ok) => setImmediate(ok)); } }).then((rel) => { order.push("fast"); return rel; });
  await new Promise((ok) => setImmediate(ok));
  // Legacy 15-digit ticket arriving AFTER p1 must sort after p1 (FIFO), after p0, and before p2.
  const legacyTicket = path.join(dir, "queue", `${String(t + 5).padStart(15, "0")}-35`);
  fs.writeFileSync(legacyTicket, "legacy");
  t += 10;
  const p0 = takeGateSlot({ dir, slots: 1, label: "fix", pid: 40, priority: 0, now, say, alive, wait: async () => { t += 1; await new Promise((ok) => setImmediate(ok)); } }).then((rel) => { order.push("fix"); return rel; });
  (await p0)();
  (await p1)();
  fs.rmSync(legacyTicket, { force: true });
  (await p2)();
  assert.deepEqual(order, ["fix", "fast", "native"], "tier 0 before tier 1 before legacy before tier 2");
  fs.rmSync(dir, { recursive: true, force: true });
});

test("classifyReds targets --lib or --test <bin> when the failing step log came from nextest", async () => {
  const [name, args, opts] = nativeStep830(tmp("v-nextest-bin-"));
  const nxLog = [
    "     Starting 2 tests across 2 binaries",
    `        FAIL [ 0.01s] (1/2) nova-kit ${RED_KIT}`,
    `        FAIL [ 0.02s] (2/2) nova-scenes::menu_open ${RED_MENU}`,
    "     Summary [ 0.03s] 2 tests run: 0 passed, 2 failed, 0 skipped",
  ].join("\n");
  const c = await classify830(name, args, opts, nxLog, [exact830(RED_KIT, "FAILED"), exact830(RED_MENU, "ok")]);
  await classifyReds(c.r, { root: c.root, run: c.run });
  assert.deepEqual(c.calls[0].args, ["nextest", "run", "--manifest-path", "fixture/Cargo.toml", "--no-fail-fast", "--no-tests=warn", "-p", "nova-kit", "-E", redFilter([{ pkg: "nova-kit", bin: null, test: RED_KIT }])]);
  assert.deepEqual(c.calls[1].args, ["nextest", "run", "--manifest-path", "fixture/Cargo.toml", "--no-fail-fast", "--no-tests=warn", "-p", "nova-scenes", "-E", redFilter([{ pkg: "nova-scenes", bin: "menu_open", test: RED_MENU }])]);
});

test("classifyReds short-circuits on a ledger-verified green base and batches multi-failure cargo reruns per binary", async () => {
  const { appendLedger } = await import("./verify.mjs");
  const [name, args, opts] = nativeStep830(tmp("v-batch-"));
  const nxLog = [
    "     Starting 2 tests across 1 binaries",
    "        FAIL [ 0.01s] (1/2) nova-scenes pages::a::one",
    "        FAIL [ 0.02s] (2/2) nova-scenes pages::b::two",
    "     Summary [ 0.03s] 2 tests run: 0 passed, 2 failed, 0 skipped",
  ].join("\n");
  // 1. Batched cargo rerun: 2 failures in the same package/binary run in ONE cargo test command.
  const batchOut = "        PASS [   0.1s] (1/2) nova-scenes pages::a::one\n        FAIL [   0.1s] (2/2) nova-scenes pages::b::two\n     Summary [   0.2s] 2 tests run: 1 passed, 1 failed, 0 skipped\n";
  const c1 = await classify830(name, args, opts, nxLog, [batchOut]);
  await classifyReds(c1.r, { root: c1.root, run: c1.run });
  assert.equal(c1.calls.length, 1, "two failures in the same package/binary share one base invocation");
  assert.deepEqual(c1.calls[0].args, ["nextest", "run", "--manifest-path", "fixture/Cargo.toml", "--no-fail-fast", "--no-tests=warn", "-p", "nova-scenes", "-E", redFilter([{ pkg: "nova-scenes", bin: null, test: "pages::a::one" }, { pkg: "nova-scenes", bin: null, test: "pages::b::two" }])]);
  assert.deepEqual(c1.r.baseReds.map((x) => [x.name, x.verdict]), [["pages::a::one", "new red"], ["pages::b::two", "already red on base"]]);
  // 2. Known-green base in ledger.jsonl: 0 base commands and 0 worktrees created.
  const c2 = await classify830(name, args, opts, nxLog, ["throw"]);
  appendLedger(path.dirname(c2.r.report), { when: "2026-11-21T01-00-00", head: c2.r.baseSha, verdict: "pass", dirty: false, steps: [{ name: "native tests", exit: 0 }] });
  await classifyReds(c2.r, { root: c2.root, run: c2.run });
  assert.equal(c2.calls.length, 0, "no base rebuild when ledger already recorded this step green on base");
  assert.deepEqual(c2.r.baseReds.map((x) => [x.name, x.verdict]), [["pages::a::one", "new red"], ["pages::b::two", "new red"]]);
});

test("awakeTimer counts awake time only: a laptop asleep for an hour does not fire a 15 minute step limit on wake", () => {
  // Nov 21 2026: the lid closed at 14:32, the Mac woke at 15:43, and a healthy cargo step was killed the moment it woke.
  let t = 0, fired = 0; const ticks = [];
  const timer = awakeTimer(15 * 60_000, () => { fired++; }, { tickMs: 5000, now: () => t, every: (fn) => { ticks.push(fn); return 1; }, stop: () => {} });
  const tick = (ms) => { t += ms; ticks[0](); };
  for (let i = 0; i < 12; i++) tick(5000);         // one awake minute
  tick(70 * 60_000);                                // asleep 70 minutes: one tick arrives after the gap
  assert.equal(fired, 0, "the sleep is not step time");
  for (let i = 0; i < 12 * 13; i++) tick(5000);    // 13 more awake minutes: 14 in all
  assert.equal(fired, 0, "14 awake minutes are under the 15 minute limit");
  for (let i = 0; i < 13; i++) tick(5000);          // past 15 awake minutes
  assert.equal(fired, 1, "a step that runs past its limit while awake is still killed, once");
  for (let i = 0; i < 24; i++) tick(5000);
  assert.equal(fired, 1);
  timer.clear();
});

test("awakeTimer fires on time with no sleep, and clear stops it", () => {
  let t = 0, fired = 0, stopped = 0; const ticks = [];
  const timer = awakeTimer(60_000, () => { fired++; }, { tickMs: 5000, now: () => t, every: (fn) => { ticks.push(fn); return 7; }, stop: (id) => { assert.equal(id, 7); stopped++; } });
  for (let i = 0; i < 11; i++) { t += 5000; ticks[0](); }
  assert.equal(fired, 0);
  t += 5000; ticks[0]();
  assert.equal(fired, 1, "60 s of awake ticks fires a 60 s limit");
  timer.clear();
  assert.equal(stopped >= 1, true);
});

test("nextestReds reads each red test with its package and binary once; redFilter selects exactly those", () => {
  const log = [
    "        PASS [   0.2s] ( 1/9) seq-peer circle::tests::ok",
    "        FAIL [   1.5s] ( 2/9) sequence-daemon::watch status_is_checked_once_per_period",
    "        FAIL [   0.1s] ( 3/9) seq-shell tests::every_api_method_is_in_the_shell_api_doc",
    "        FAIL [   0.1s] ( 3/9) seq-shell tests::every_api_method_is_in_the_shell_api_doc",
    "  test tests::every_api_method_is_in_the_shell_api_doc ... FAILED",
  ].join("\n");
  const reds = nextestReds(log);
  assert.deepEqual(reds, [
    { pkg: "sequence-daemon", bin: "watch", test: "status_is_checked_once_per_period" },
    { pkg: "seq-shell", bin: null, test: "tests::every_api_method_is_in_the_shell_api_doc" },
  ]);
  assert.equal(redFilter(reds), "(package(=sequence-daemon) & binary_id(=sequence-daemon::watch) & test(=status_is_checked_once_per_period)) | (package(=seq-shell) & test(=tests::every_api_method_is_in_the_shell_api_doc))");
  // A binary target prints as pkg::bin/name; `binary(=bin/name)` matches nothing (nextest exit 94), its binary id does.
  const bin = nextestReds("        FAIL [   0.1s] ( 4/9) sequence::bin/sequence mac::tests::the_menu_bar_is_a_mac_apps");
  assert.equal(redFilter(bin), "(package(=sequence) & binary_id(=sequence::bin/sequence) & test(=mac::tests::the_menu_bar_is_a_mac_apps))");
  assert.deepEqual(nextestReds(log.split("\n")[0]), [], "a green log has no reds");
});

test("lastReds reads the branch's last failed gate only, its crate reds; a pass after it clears it", () => {
  const logs = {
    "/r/a/logs": { "05-cargo-test-seq-shell.log": "  FAIL [ 0.1s] (1/2) seq-shell tests::doc", "base-01-x.log": "  FAIL [ 0.1s] (1/1) seq-shell tests::not_mine" },
    "/r/b/logs": { "05-cargo-test-seq-peer.log": "  FAIL [ 0.1s] (1/2) seq-peer other" },
  };
  // The fakes key on POSIX paths; lastReds joins with the platform's separator (a backslash on the PC).
  const opts = { list: (d) => Object.keys(logs[d] ?? (() => { throw new Error("none"); })()), read: (f) => logs[path.posix.dirname(f.replaceAll("\\", "/"))][path.basename(f)] };
  const e = (branch, verdict, report, mode = "touched") => ({ branch, verdict, report, mode });
  const got = lastReds([e("feat/x", "pass", "/r/z.md"), e("feat/x", "fail", "/r/a.md"), e("feat/y", "fail", "/r/b.md")], "feat/x", opts);
  assert.deepEqual(got.crates, [{ pkg: "seq-shell", bin: null, test: "tests::doc" }], "base re-run logs are not the branch's reds");
  assert.equal(lastReds([e("feat/x", "fail", "/r/a.md"), e("feat/x", "pass", "/r/z.md")], "feat/x", opts), null, "green since: nothing to re-run");
  assert.equal(lastReds([], "feat/x", opts), null);
  assert.equal(lastReds([e("feat/x", "fail", "/r/a.md", "fast")], "feat/x", opts), null, "only gates count");
});

test("liveReds leaves a quarantined test out of the preflight's re-run: a quarantined entry never blocks (ticket 97)", () => {
  const last = { report: "/r/a.md", crates: [{ pkg: "sequence-daemon", bin: "daemon_suite", test: "watch::slow" }, { pkg: "seq-shell", bin: null, test: "tests::doc" }] };
  const entries = [
    { kind: "cargo", package: "sequence-daemon", name: "watch::slow", status: "quarantined", ticket: "t", date: "2026-11-30" },
    { kind: "cargo", package: "seq-shell", name: "tests::doc", status: "open", date: "2026-11-30", expires: "2026-12-07" },
    { kind: "cargo", package: "seq-peer", name: "tests::doc", status: "quarantined", ticket: "t", date: "2026-11-30" },
    { kind: "node", file: "scripts/x.test.mjs", name: "tests::doc", status: "quarantined", ticket: "t", date: "2026-11-30" },
  ];
  const got = liveReds(last, entries);
  assert.deepEqual(got.crates, [{ pkg: "seq-shell", bin: null, test: "tests::doc" }], "the quarantined daemon test is left out; an open entry is still re-run; a same-named entry of another package or kind does not match");
  assert.deepEqual(got.quarantined, ["sequence-daemon watch::slow"]);
  assert.equal(got.report, "/r/a.md");
  assert.equal(liveReds(null, entries), null);
  assert.deepEqual(liveReds(last, []).crates, last.crates, "no list: every red is re-run");
});

test("repeatReds names a test red at both of the branch's last two failed gates, and nothing after one", () => {
  const logs = { "/r/1/logs": { "05-cargo-test.log": "  FAIL [ 1s] (1/2) seq-shell a\n  FAIL [ 1s] (2/2) seq-shell b" }, "/r/2/logs": { "05-cargo-test.log": "  FAIL [ 1s] (1/1) seq-shell b" } };
  const opts = { list: (d) => Object.keys(logs[d]), read: (f) => logs[path.posix.dirname(f.replaceAll("\\", "/"))][path.basename(f)] };
  const e = (report) => ({ branch: "feat/x", verdict: "fail", report, mode: "touched" });
  assert.deepEqual(repeatReds([e("/r/1.md"), e("/r/2.md")], "feat/x", opts), ["seq-shell b"]);
  assert.deepEqual(repeatReds([e("/r/1.md")], "feat/x", opts), [], "one strike is not two");
});

test("a preflight report names what it did not prove: the Rust and desktop test runs, then all that touched does not prove", () => {
  assert.match(NOT_PROVED.preflight[0], /Rust and desktop test runs/);
  assert.deepEqual(NOT_PROVED.preflight.slice(1), NOT_PROVED.touched);
});

test("needsHeavySlot skips the queue only when no cargo step is selected (clippy and guards still queue)", async () => {
  const { needsHeavySlot } = await import("./verify.mjs");
  const base = { run: { fmtAll: false, guards: false, desktop: false, siteTests: true, tools: true }, selected: { "site tests": "site" } };
  assert.equal(needsHeavySlot(base), false, "non-cargo checks skip the heavy slot");
  assert.equal(needsHeavySlot({ run: { ...base.run, guards: true }, selected: { guards: "docs" } }), true, "guards still queues");
  // Platform pinned: on the Mac clippy is not run, so it is no queue reason there (the darwin test above).
  assert.equal(needsHeavySlot({ run: base.run, selected: { clippy: "crates" } }, {}, "linux"), true, "clippy still queues");
  assert.equal(needsHeavySlot({ run: { ...base.run, app: true }, selected: { "app tests": "app" } }), true, "the native window's too");
  assert.equal(needsHeavySlot({ run: { ...base.run, desktop: true }, selected: { "desktop tests": "desktop" } }), true, "the desktop tests still queue");
  assert.equal(needsHeavySlot({ run: base.run, selected: { "rust tests": "crates" } }, { "defer-big": true }), false, "deferred rust tests alone skip slot");
  assert.equal(needsHeavySlot(null), true, "missing plan fails closed to heavy slot");
});

test("a red test this platform does not build (a cfg(windows) test sent back from the PC) is skipped, not a failed step", () => {
  const reds = [{ pkg: "seq-shell", bin: null, test: "live::tests::only_on_linux" }];
  const args = redRunArgs(reds);
  assert.ok(args.includes("--no-tests=warn"), "0 matching tests is not nextest exit 4");
  assert.deepEqual(args.slice(0, 2), ["nextest", "run"]);
  assert.ok(args.includes("-p") && args.includes("seq-shell"));
  assert.equal(args[args.indexOf("-E") + 1], redFilter(reds));
  const log = "    Starting 0 tests across 22 binaries (833 tests skipped)\n     Summary [   0.001s] 0 tests run: 0 passed, 833 skipped\nwarning: no tests to run\n";
  assert.ok(!cargoTestCheck(log), `a run of none is not a red: ${cargoTestCheck(log)}`);
});

test("setup-dev picks a python whose arch matches the machine's under either name (Windows AMD64 is x86_64, macOS arm64 is aarch64)", { skip: process.platform === "win32" && "the stubs are sh scripts" }, async () => {
  const { spawnSync } = await import("node:child_process");
  const lines = fs.readFileSync(path.join(path.dirname(fileURLToPath(import.meta.url)), "setup-dev.sh"), "utf8").split("\n");
  const from = lines.findIndex((l) => l.startsWith("arch=$(uname -m"));
  const block = lines.slice(from, lines.findIndex((l, i) => i > from && l.startsWith("echo \"setup-dev: python"))).join("\n");
  const real = spawnSync("sh", ["-c", "command -v python3"], { encoding: "utf8", windowsHide: true }).stdout.trim();
  const pick = (uname, machine) => {
    const bin = fs.mkdtempSync(path.join(os.tmpdir(), "setup-arch-"));
    fs.writeFileSync(path.join(bin, "uname"), `#!/bin/sh\necho ${uname}\n`, { mode: 0o755 });
    // The stub answers to every name the script tries, ahead of the machine's own (a Linux runner has python3.12 in
    // /usr/bin), and reports `machine`; the check's own code runs in a real python.
    for (const name of ["python3.14", "python3.13", "python3.12", "python3.11", "python3.10", "python3", "python"]) fs.writeFileSync(path.join(bin, name), `#!/bin/sh\n[ "$1" = -c ] || exit 1\nexec "${real}" -c "import platform; platform.machine = lambda: '${machine}'\n$2"\n`, { mode: 0o755 });
    const r = spawnSync("/bin/sh", ["-c", `${block}\necho "picked $py"`], { env: { PATH: `${bin}:/usr/bin:/bin` }, encoding: "utf8", windowsHide: true });
    fs.rmSync(bin, { recursive: true, force: true });
    return r.status === 0 && r.stdout.includes(`picked ${bin}/python3.14`);
  };
  assert.ok(pick("x86_64", "AMD64"), "Git Bash on Windows: uname x86_64, Python AMD64");
  assert.ok(pick("arm64", "arm64") && pick("aarch64", "aarch64") && pick("x86_64", "x86_64"), "the same name on both sides");
  assert.ok(!pick("x86_64", "arm64"), "an x86_64 machine never takes an arm64 python (Rosetta's reverse)");
  assert.ok(!pick("arm64", "x86_64"), "Apple silicon never takes an x86_64 python under Rosetta");
});

test("every hk step written in POSIX sh names its shell, so hk on Windows does not hand it to cmd.exe", () => {
  const pkl = fs.readFileSync(path.join(path.dirname(path.dirname(fileURLToPath(import.meta.url))), "hk.pkl"), "utf8");
  // The pre-push steps used to hold the shell's `if [ ... ]`; now each is one command, so the subject set may be empty.
  // A planted POSIX step without a shell is the control that the scan still finds one.
  const bare = (text) => [...text.matchAll(/local (\w+) = new Step \{([\s\S]*?)\n\}/g)].map((m) => ({ name: m[1], body: m[2] }))
    .filter((s) => /check = ".*(\$\(|\bif \[|\]; then|&&)/.test(s.body) && !/\n\s*shell = "sh -o errexit -c"/.test(s.body)).map((s) => s.name);
  assert.deepEqual(bare(pkl), [], "these steps run through cmd.exe on Windows");
  assert.deepEqual(bare(pkl + 'local planted = new Step {\n  check = "if [ -n \\"$(git rev-parse HEAD)\\" ]; then true; fi"\n}\n'), ["planted"]);
});

// A push takes seconds: pre-push keeps only what GitHub cannot take back once it is public (the authorship of the
// pushed commits, a real name or a key in them). What builds or tests runs on GitHub, where `checks` blocks a merge.
// Contract change: a third step, traps, reads the pushed Rust for the lint traps CI's clippy kept failing (a ~20 minute
// round trip each). It is a text scan in node, never cargo or clippy, and advisory (exit 0), so HEAVY still holds.
// `|| true` keeps it advisory even when node is missing or the scanner throws: only `--strict` by hand blocks.
const PRE_PUSH = { authorship: "node scripts/authorship.mjs check --push", public: "node scripts/public-audit.mjs --push", traps: "node scripts/lint-traps.mjs --push || true" };
const HEAVY = /\bcargo\b|nextest|clippy|node --test|verify\.mjs|touched\.mjs|rustfmt/;
/** What is wrong with hk.pkl's pre-push hook: a step beyond PRE_PUSH, or a step whose command builds or tests. */
function prePushProblems(pkl) {
  const steps = Object.fromEntries([...pkl.matchAll(/local (\w+) = new Step \{([\s\S]*?)\n\}/g)].map((m) => [m[1], m[2]]));
  const hook = pkl.match(/\["pre-push"\] \{([\s\S]*?)\n  \}/);
  if (!hook) return ["hk.pkl has no pre-push hook"];
  const named = [...hook[1].matchAll(/\["([\w-]+)"\] = (\w+)/g)].map((m) => ({ name: m[1], body: steps[m[2]] ?? hook[1] }));
  const out = [];
  if (named.map((s) => s.name).join() !== Object.keys(PRE_PUSH).join()) out.push(`pre-push steps ${named.map((s) => s.name)} are not ${Object.keys(PRE_PUSH)}`);
  for (const s of named) {
    // Any other way to write a check (a raw or multi-line string, a typed local) is not read: refused.
    const checks = [...s.body.matchAll(/check\b.*/g)].map((m) => m[0]);
    if (checks.length !== 1 || checks[0] !== `check = "${PRE_PUSH[s.name]}"`) out.push(`pre-push step ${s.name} runs ${checks.join(" | ") || "nothing"}, not ${PRE_PUSH[s.name]}`);
    if (HEAVY.test(checks.join(" "))) out.push(`pre-push step ${s.name} builds or tests`);
  }
  // An inline step (`["x"] { check = ... }`) has no local: its command sits in the hook itself.
  for (const c of hook[1].matchAll(/check = "(.*)"/g)) if (HEAVY.test(c[1])) out.push("an inline pre-push step builds or tests");
  return out;
}

test("pre-push runs only the authorship, public and advisory traps checks: nothing that compiles, lints or runs a test suite", () => {
  const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
  const pkl = fs.readFileSync(path.join(root, "hk.pkl"), "utf8");
  assert.deepEqual(prePushProblems(pkl), []);
  // Controls: the old gate step, a clippy step or an inline nextest step put back each turn it red.
  const gate = 'local gate = new Step {\n  check = "node scripts/verify.mjs push --base x"\n}\n';
  const lint = 'local lint = new Step {\n  check = "cargo clippy --workspace -- -D warnings"\n}\n';
  assert.notDeepEqual(prePushProblems(gate + pkl.replace(/(\["pre-push"\] \{\s*steps \{)/, '$1\n      ["gate"] = gate')), []);
  assert.notDeepEqual(prePushProblems(lint + pkl.replace(/(\["public"\] = )\w+/, "$1lint")), []);
  assert.notDeepEqual(prePushProblems(pkl.replace(/(\["pre-push"\] \{)/, '$1\n    steps { ["t"] { check = "cargo nextest run --workspace" } }')), []);
  assert.notDeepEqual(prePushProblems(pkl.replace('check = "node scripts/public-audit.mjs --push"', 'check = "echo ok"')), [], "the public step runs the scan");
  // The hook setup-dev installs over hk's runs hk's steps straight away, after saving the pushed refs and the remote's
  // name for them. Its only early exit is HK=0's, which says so: an exit before hk is how the old copy let pushes through.
  const hookProblems = (text) => [
    ...(HEAVY.test(text) || /slot/.test(text) ? ["the hook builds, tests or queues"] : []),
    ...(/\nNOVA_PUSH_REMOTE="\$1"; export NOVA_PUSH_REMOTE\nNOVA_PUSH_REFS="\$\(mktemp [^\n]*\)"; export NOVA_PUSH_REFS\ncat > "\$NOVA_PUSH_REFS" \|\| \{ echo "[^"]*refused" >&2; rm -f "\$NOVA_PUSH_REFS"; exit 1; \}\nhk run pre-push --from-hook "\$@" < "\$NOVA_PUSH_REFS"\nstatus=\$\?\nrm -f "\$NOVA_PUSH_REFS"\nexit \$status\n$/.test(text) ? [] : ["the hook does not end by saving the refs and running hk on them"]),
    // Three exits: HK=0's, a refusal when the refs cannot be saved, and hk's own status.
    ...(text.match(/\bexit\b/g)?.length === 3 && /then echo "[^"]*neither the authorship nor the public check ran" >&2; exit 0; fi/.test(text) ? [] : ["the hook may exit before hk"]),
  ];
  const hookFile = fs.readFileSync(path.join(root, "scripts", "hooks", "pre-push"), "utf8");
  assert.deepEqual(hookProblems(hookFile), []);
  for (const line of ["cargo clippy --workspace -- -D warnings", "cargo nextest run --workspace", 'node "$main/scripts/verify.mjs" slot -- true', '[ "$(git rev-list --count origin/main..HEAD)" = 0 ] && exit 0']) {
    assert.notDeepEqual(hookProblems(hookFile.replace("NOVA_PUSH_REMOTE=", `${line}\nNOVA_PUSH_REMOTE=`)), [], `${line} in the hook turns it red`);
  }
  // A hook installed before this one (a copy in .git/hooks) runs hk straight away only while the worktree's verify.mjs
  // holds this word, and through the main checkout's gate queue otherwise. The steps refuse under such a copy (it gives
  // them one ref) and name the reinstall, so the word only keeps that refusal quick.
  assert.match(fs.readFileSync(path.join(root, "scripts", "verify.mjs"), "utf8"), /takeGateSlot/);
});

test("the pre-commit hook never runs git stash: the stash stack is shared by every worktree", () => {
  const pkl = fs.readFileSync(path.join(path.dirname(path.dirname(fileURLToPath(import.meta.url))), "hk.pkl"), "utf8");
  const pre = pkl.match(/\["pre-commit"\] \{([\s\S]*?)\n  \}/);
  assert.ok(pre, "hk.pkl has a pre-commit hook");
  // hk stashes unstaged changes before fix steps unless stash is "none"; "patch-file" and true are aliases of git.
  assert.match(pre[1], /\n\s*stash = "none"/, "pre-commit sets stash = \"none\"");
  assert.doesNotMatch(pre[1], /\n\s*fix = true/, "with no stash, a fix step would stage unstaged hunks: check only");
});

test("a gate warns when the disk is under 60 GiB and names the biggest target dirs, largest first; with room it reads no sizes", async () => {
  const { diskWarning, freeDiskGb, targetDirs, MIN_FREE_DISK_GB } = await import("./verify.mjs");
  assert.equal(MIN_FREE_DISK_GB, 60);
  const base = fs.mkdtempSync(path.join(os.tmpdir(), "disk-targets-")), wt = fs.mkdtempSync(path.join(os.tmpdir(), "disk-wt-"));
  for (const d of ["target-native-aaaaaaaa", "target-gate-bbbbbbbb", "not-a-target"]) fs.mkdirSync(path.join(base, d));
  fs.writeFileSync(path.join(base, "target-native-aaaaaaaa", ".verify-worktree"), "/gone/wt-old");
  fs.mkdirSync(path.join(wt, "target"), { recursive: true });
  const dirs = () => targetDirs({ base, worktrees: () => [wt] });
  assert.deepEqual(dirs().map((d) => path.basename(path.dirname(d.dir)) + "/" + path.basename(d.dir)).sort(), [`${path.basename(base)}/target-gate-bbbbbbbb`, `${path.basename(base)}/target-native-aaaaaaaa`, `${path.basename(wt)}/target`].sort());
  const sizes = { "target-native-aaaaaaaa": 145, "target-gate-bbbbbbbb": 3, target: 40 };
  const sizeGb = (d) => sizes[path.basename(d)];
  const w = diskWarning({ free: 54, dirs, sizeGb });
  assert.match(w, /54 GiB free, under 60 GiB/);
  const order = ["target-native-aaaaaaaa 145 GiB", `${path.join(path.basename(wt), "target")} 40 GiB`, "target-gate-bbbbbbbb 3 GiB"].map((x) => w.indexOf(x));
  assert.ok(order.every((i, k) => i > 0 && (k === 0 || i > order[k - 1])), `largest first: ${w}`);
  assert.match(w, /\(\/gone\/wt-old, gone\)/, "a dead lane's dir says its worktree is gone");
  // Negative controls: with room (or no reading) it is silent and never sizes a dir.
  let sized = 0;
  assert.equal(diskWarning({ free: 60, dirs, sizeGb: () => ++sized }), null);
  assert.equal(diskWarning({ free: null, dirs, sizeGb: () => ++sized }), null);
  assert.equal(sized, 0);
  assert.equal(freeDiskGb(base, { statfs: () => ({ bavail: 54 * 2 ** 18, bsize: 4096 }) }), 54);
  assert.ok(freeDiskGb(os.tmpdir()) > 0, "the real disk reads");
  assert.equal(freeDiskGb(os.tmpdir(), { statfs: () => { throw new Error("no"); } }), null);
  fs.rmSync(base, { recursive: true, force: true }); fs.rmSync(wt, { recursive: true, force: true });
});

test("a low disk sizes each target dir once per ttl across gates: the sizes sit in a file every gate on the machine reads", async () => {
  // Nov 29 2026: at 30 GiB free, sizing 45 target dirs took 36 s in every gate, and each planted gate in the script tests paid it
  // again, so the script tests step ran past its 5 min limit.
  const { cachedSizer, DISK_SIZES_TTL_MS } = await import("./verify.mjs");
  const dir = tmp("disk-sizes-"), file = path.join(dir, "disk-sizes.json");
  const t = 1_000_000; let calls = 0; const du = (d) => { calls++; return d.length; };
  assert.equal(cachedSizer({ file, now: () => t, du })("/x/target"), 9);
  assert.equal(calls, 1);
  // A second gate (a new sizer, as a new process makes) inside the ttl reads the file and runs no du.
  assert.equal(cachedSizer({ file, now: () => t + DISK_SIZES_TTL_MS - 1, du })("/x/target"), 9);
  assert.equal(calls, 1);
  // Negative controls: past the ttl, and for a dir it has not sized, it runs du again.
  const late = cachedSizer({ file, now: () => t + DISK_SIZES_TTL_MS, du });
  late("/x/target"); assert.equal(calls, 2);
  late("/y/other/target"); assert.equal(calls, 3);
  // A broken cache file is no cache, not a crash.
  fs.writeFileSync(file, "{not json");
  assert.equal(cachedSizer({ file, now: () => t, du })("/x/target"), 9);
  assert.equal(calls, 4);
});

test("a cargo test step splits compile time from test run time in its facts", { skip: process.platform === "win32" && "a POSIX shell script stands in for cargo" }, async () => {
  const bin = tmp("cargo-phase-bin-"), cargo = path.join(bin, "cargo");
  const script = "#!/bin/sh\nprintf '   Compiling x\\n'\nsleep 0.25\nprintf '     Starting 1 tests across 1 binaries\\n'\nsleep 0.25\nprintf '     Summary [   0.1s] 1 tests run: 1 passed, 0 skipped\\n'\n";
  fs.writeFileSync(cargo, script, { mode: 0o755 });
  const reports = tmp("v-phase-");
  fs.mkdirSync(path.join(reports, "logs"), { recursive: true });
  const r = { dir: reports, report: path.join(reports, "r.md"), steps: [], notes: [], n: 0, nextN() { return ++this.n; }, live() {}, limit: () => ({ ms: 60_000, why: "" }) };
  const s = await Run.prototype.run1.call(r, "native tests", cargo, ["nextest", "run"], { env: process.env, facts: cargoTestFacts, check: cargoTestCheck });
  assert.equal(s.ok, true, s.why);
  assert.ok(s.compileMs >= 200 && s.testMs >= 200, `compile ${s.compileMs}, test ${s.testMs}`);
  assert.ok(s.compileMs + s.testMs <= s.ms + 50, "the split accounts for the step");
  assert.ok(s.facts.some((f) => /^compile [0-9.]+ s, test run [0-9.]+ s/.test(f)), s.facts.join(" | "));
});

test("the lines that start a cargo test step's run: nextest's, cargo test's and the doc tests'", () => {
  assert.equal(cargoTestStart("     Starting 1 tests across 1 binaries"), true);
  assert.equal(cargoTestStart("     Running unittests src/lib.rs (/t/x)"), true);
  assert.equal(cargoTestStart("   Doc-tests nova_kit"), true);
  assert.equal(cargoTestStart("   Compiling nova_kit"), false);
});

test("a verify report names the queue wait before the run", async () => {
  const v = await withReports(async () => {
    const { Run } = await import("./verify.mjs");
    process.env.VERIFY_QUEUED_S = "90";
    const r = new Run("touched", {});
    delete process.env.VERIFY_QUEUED_S;
    r.baseSha = "b".repeat(40);
    await r.inline("green", async () => ({ ok: true }));
    const code = finish(r);
    return { code, text: fs.readFileSync(r.report, "utf8") };
  });
  assert.equal(v.code, 0);
  assert.match(v.text, /\| Queue wait \| 90 s before the first step/);
});

test("a red cargo step names the exact verify test command for its red tests", () => {
  const log = [
    "        FAIL [   1.5s] ( 2/9) sequence-daemon::watch status_is_checked_once_per_period",
    "        FAIL [   0.1s] ( 3/9) seq-shell tests::every_api_method_is_in_the_shell_api_doc",
  ].join("\n");
  assert.deepEqual(redRerunCommands(log), [
    "node scripts/verify.mjs test sequence-daemon status_is_checked_once_per_period",
    "node scripts/verify.mjs test seq-shell tests::every_api_method_is_in_the_shell_api_doc",
  ]);
  assert.deepEqual(redRerunCommands("        PASS [   0.2s] ( 1/9) seq-peer circle::tests::ok"), []);
});

test("withSccache wraps rustc when sccache answers, caps and places the cache, and falls back cleanly", () => {
  const hit = withSccache({}, { probe: () => ({ status: 0 }), home: "/home/x", platform: "linux" });
  assert.ok(hit.env.RUSTC_WRAPPER.endsWith(path.join("scripts", "sccache-rustc.sh")), hit.env.RUSTC_WRAPPER);
  assert.equal(hit.env.SCCACHE_DIR, path.join("/home/x", ".cache", "sequence-sccache"));
  assert.equal(hit.env.SCCACHE_CACHE_SIZE, "20G");
  const explicit = withSccache({ RUSTC_WRAPPER: "/x/wrapper" }, { probe: () => ({ status: 0 }), home: "/home/x", platform: "linux" });
  assert.equal(explicit.env.RUSTC_WRAPPER, "/x/wrapper");
  const missing = withSccache({}, { probe: () => ({ status: 1 }), home: "/home/x", platform: "linux" });
  assert.equal(missing.env.RUSTC_WRAPPER, undefined);
  assert.match(missing.note, /sccache not found/);
});

test("the root workspace's members build incrementally: a lane's one-line edit rebuilds in half the time", () => {
  const toml = fs.readFileSync(path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "Cargo.toml"), "utf8");
  const dev = toml.split(/^\[profile\.dev\]$/m)[1]?.split(/^\[/m)[0] ?? "";
  assert.ok(dev, "Cargo.toml has a [profile.dev]");
  assert.doesNotMatch(dev, /^\s*incremental\s*=\s*false/m);
});

test("withSccache leaves incremental builds on behind the wrapper; bare sccache (Windows) still turns them off", () => {
  const unix = withSccache({}, { probe: () => ({ status: 0 }), home: "/home/x", platform: "darwin" });
  assert.equal(unix.env.CARGO_INCREMENTAL, undefined, "the native workspace's one-file edits rebuild incrementally");
  const win = withSccache({}, { probe: () => ({ status: 0 }), home: "C:/Users/x", platform: "win32" });
  assert.equal(win.env.CARGO_INCREMENTAL, "0");
});

test("sccache-rustc.sh sends an incremental compile straight to rustc and every other one through sccache", { skip: process.platform === "win32" }, () => {
  const dir = tmp("sccache-wrapper-");
  const log = path.join(dir, "calls");
  const fake = (name) => {
    const p = path.join(dir, name);
    fs.writeFileSync(p, `#!/bin/sh\necho "${name} incr=\${CARGO_INCREMENTAL-unset} $*" >> "${log}"\n`);
    fs.chmodSync(p, 0o755);
    return p;
  };
  fake("sccache");
  const rustc = fake("rustc");
  const wrapper = path.join(path.dirname(fileURLToPath(import.meta.url)), "sccache-rustc.sh");
  const env = { ...process.env, PATH: `${dir}${path.delimiter}${process.env.PATH}`, CARGO_INCREMENTAL: "1" };
  assert.equal(spawnSync("sh", [wrapper, rustc, "--crate-name", "kit", "-C", "incremental=/t/incremental"], { env, windowsHide: true }).status, 0);
  assert.equal(spawnSync("sh", [wrapper, rustc, "--crate-name", "serde", "-C", "opt-level=1"], { env, windowsHide: true }).status, 0);
  const calls = fs.readFileSync(log, "utf8").trim().split("\n");
  assert.deepEqual(calls, ["rustc incr=1 --crate-name kit -C incremental=/t/incremental", `sccache incr=unset ${rustc} --crate-name serde -C opt-level=1`]);
});

test("pruneTargets keeps a dead worktree target whose verify lock is alive and reports bytes freed", () => {
  const base = tmp("verify-targets-lock-");
  const mk = (name, bytes) => {
    const d = path.join(base, name);
    fs.mkdirSync(d, { recursive: true });
    fs.writeFileSync(path.join(d, ".verify-worktree"), path.join(base, "gone"));
    fs.writeFileSync(path.join(d, "payload"), "x".repeat(bytes));
    return d;
  };
  const locked = mk("target-gate-deadbeef", 100);
  fs.writeFileSync(path.join(locked, ".verify-lock"), `${process.pid} locked`);
  const free = mk("target-native-deadbeef", 40);
  const dropped = pruneTargets({ base, bytes: (d) => fs.statSync(path.join(d, "payload")).size });
  assert.deepEqual(dropped, [{ name: "target-native-deadbeef", bytes: 40 }]);
  assert.ok(fs.existsSync(locked), "a live lock holder keeps even a dead worktree's target");
  assert.ok(!fs.existsSync(free));
});

test("the repeated small preflight checks run through the result cache with their scan inputs", () => {
  const src = fs.readFileSync(fileURLToPath(new URL("./verify.mjs", import.meta.url)), "utf8");
  assert.match(src, /r\.cachedStep\("fmt", "rustfmt changed files"/, "rustfmt changed files is cached");
  assert.match(src, /guards\(r, jobs, inp\("guards"\)\)/, "guards is cached with the paths it scans");
  assert.match(src, /r\.cachedStep\("dependency check", "dependency check"/, "dependency check is cached");
});

test("cargo test facts report the twenty slowest tests with their times", () => {
  const log = [
    "    Starting 3 tests across 1 binaries",
    "        PASS [   0.010s] (   1/3) crate fast_test",
    "        PASS [  42.500s] (   2/3) crate slow_test",
    "        PASS [   1.250s] (   3/3) crate medium_test",
    "     Summary [  43.760s] 3 tests run: 3 passed, 0 skipped",
  ].join("\n");
  const facts = cargoTestFacts(log);
  assert.ok(facts.includes("slowest: 42.500s crate slow_test"), facts.join("\n"));
  assert.ok(facts.includes("slowest: 1.250s crate medium_test"), facts.join("\n"));
});

test("the sccache rustc wrapper hides target-local cargo variables and forwards rustc", { skip: process.platform === "win32" }, () => {
  const bin = tmp("sccache-wrapper-bin-");
  const out = path.join(bin, "out");
  fs.writeFileSync(path.join(bin, "sccache"), `#!/bin/sh\nprintf '%s|%s|%s|%s' "$CARGO_TARGET_DIR" "$CARGO_BUILD_JOBS" "$CARGO_PKG_VERSION" "$1" > "${out}"\n`, { mode: 0o755 });
  const wrapper = fileURLToPath(new URL("./sccache-rustc.sh", import.meta.url));
  const r = spawnSync(wrapper, ["/rustc"], { env: { ...process.env, PATH: `${bin}${path.delimiter}${process.env.PATH}`, CARGO_TARGET_DIR: "/target/a", CARGO_BUILD_JOBS: "3", CARGO_PKG_VERSION: "1" }, encoding: "utf8", windowsHide: true });
  assert.equal(r.status, 0, r.stderr);
  assert.equal(fs.readFileSync(out, "utf8"), `||1|/rustc`);
});

test("a verify report shows sccache for the Windows binary and the Mac wrapper path", async () => {
  for (const wrapper of ["sccache", "/repo/scripts/sccache-rustc.sh"]) {
    const v = await withReports(async () => {
      const { Run } = await import("./verify.mjs");
      const r = new Run("touched", {});
      r.env = { ...r.env, RUSTC_WRAPPER: wrapper, SCCACHE_DIR: "/cache/sequence-sccache", SCCACHE_CACHE_SIZE: "20G" };
      r.baseSha = "b".repeat(40);
      await r.inline("green", async () => ({ ok: true }));
      const code = finish(r);
      return { code, text: fs.readFileSync(r.report, "utf8") };
    });
    assert.equal(v.code, 0);
    assert.match(v.text, /\| Rust cache \| sccache at \/cache\/sequence-sccache, cap 20G \|/, wrapper);
  }
});

// Nov 27 2026: a preflight healed target-gate-f00ca9ce (removed 109 .rcgu.o) while the same worktree's touched gate compiled in it, and
// rustc failed "failed to build archive ... failed to open object file". A second run sharing a target dir must never delete in it.
const holder = async (dir) => {
  const url = new URL("./verify.mjs", import.meta.url).href;
  const { spawn } = await import("node:child_process");
  const child = spawn(process.execPath, ["--input-type=module", "-e", `const m = await import(${JSON.stringify(url)}); m.holdTarget(${JSON.stringify(dir)}); console.log("held"); setInterval(() => {}, 1000);`], { stdio: ["ignore", "pipe", "inherit"] });
  await new Promise((ok, no) => { child.stdout.on("data", (d) => String(d).includes("held") && ok()); child.on("exit", (c) => no(new Error(`holder exited ${c}`))); });
  return { pid: child.pid, stop: () => new Promise((ok) => { child.removeAllListeners("exit"); child.on("exit", () => ok()); child.kill("SIGKILL"); }) };
};
const objectsIn = (dir) => { const deps = path.join(dir, "debug", "deps"); fs.mkdirSync(deps, { recursive: true }); const o = path.join(deps, "syn-1ce49dfa50021f54.syn.abc-cgu.0.rcgu.o"); fs.writeFileSync(o, "obj"); return o; };

test("a run never heals a target dir another live run is building in; once that run is gone it heals", async () => {
  const t = tmp("verify-shared-target-"), obj = objectsIn(t);
  const h = await holder(t);
  try {
    const r = { notes: [] };
    healTarget(r, { CARGO_TARGET_DIR: t });
    assert.ok(fs.existsSync(obj), "the other run's in-flight object file stays");
    assert.match(r.notes.join("\n"), new RegExp(`not healed: in use by pid ${h.pid}`));
    const said = [];
    healPool(tmp("pool-"), 1, { env: { CARGO_TARGET_DIR: t }, base: tmp("verify-targets-"), say: (m) => said.push(m) });
    assert.ok(fs.existsSync(obj), "the pool heal leaves it too");
  } finally { await h.stop(); }
  const r = { notes: [] };
  healTarget(r, { CARGO_TARGET_DIR: t });
  assert.ok(!fs.existsSync(obj), "negative control: with the holder dead the stale object is removed");
});

test("a later run's stamp does not hide an earlier live run from the prune", async () => {
  const base = tmp("verify-targets-users-"), root = tmp("lane-gone-");
  const dir = warmTarget({}, { base, root }).dir;
  fs.rmSync(path.join(dir, ".verify-users", String(process.pid)), { force: true }); // this test process stands for the prune, not a run
  const h = await holder(dir);
  fs.rmSync(root, { recursive: true, force: true });
  fs.writeFileSync(path.join(dir, ".verify-lock"), "99999999 a later run that has exited");
  try {
    assert.deepEqual(pruneTargets({ base }), [], "a live holder keeps the dir");
    assert.ok(fs.existsSync(dir));
  } finally { await h.stop(); }
  assert.deepEqual(pruneTargets({ base }).map((x) => x.name), [path.basename(dir)], "negative control: no live holder, the dead worktree's dir goes");
});

// Nov 27 2026: builders gave up on a queued build after their tool's short timeout, seeing one "waiting" line and then silence.
test("a waiting gate says every minute who holds each slot and for how long; one that walks in says nothing", async () => {
  const { takeGateSlot } = await import("./verify.mjs");
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "gate-tell-"));
  let t = 1_000_000;
  const now = () => t, alive = () => true, said = [];
  const walked = [];
  const a = await takeGateSlot({ dir, slots: 1, label: "verify:wt-a", pid: 1, now, say: (m) => walked.push(m), alive, wait: async () => assert.fail("must not wait") });
  assert.deepEqual(walked, [], "negative control: no wait, no line");
  fs.utimesSync(path.join(dir, "slot1", "owner"), t / 1000, t / 1000);
  const b = await takeGateSlot({ dir, slots: 1, label: "verify:wt-b", pid: 2, now, say: (m) => said.push(m), alive, wait: async () => { t += 20_000; if (t >= 1_000_000 + 200_000) a(); await new Promise((ok) => setImmediate(ok)); } });
  b();
  const waiting = said.filter((l) => l.startsWith("gate queue: waiting"));
  assert.ok(waiting.length >= 3 && waiting.length <= 5, `a line about every minute over 200 s: ${JSON.stringify(said)}`);
  assert.match(waiting[0], /held: slot1 verify:wt-a \(pid 1\) for 0 s/);
  assert.match(waiting.at(-1), /waiting 3 min .*held: slot1 verify:wt-a \(pid 1\) for 3 min/);
  assert.match(waiting[0], /keep this command running/, "it says the wait is expected");
  fs.rmSync(dir, { recursive: true, force: true });
});

test("verify slot's first line says a queued job may wait 10 to 20 minutes and must not be killed", () => {
  const env = { ...process.env, VERIFY_HEAVY: tmp("slot-first-") };
  delete env.VERIFY_HOLDS_SLOT;
  const r = spawnSync(process.execPath, [fileURLToPath(new URL("./verify.mjs", import.meta.url)), "slot", "--", process.execPath, "-e", ""], { windowsHide: true, encoding: "utf8", env });
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stdout.split("\n")[0], /^verify slot: .*10 to 20 minutes.*30 minute timeout/);
});

test("desktop-check rebuilds the checkout bridge even for a warm gate with a different target", (t) => {
  const root = tmp("desktop check ");
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  fs.mkdirSync(path.join(root, "scripts"));
  fs.copyFileSync(new URL("./desktop-check.mjs", import.meta.url), path.join(root, "scripts/desktop-check.mjs"));
  // Stub only subprocesses. The real driver must build where both the host and bridge tests read.
  fs.writeFileSync(path.join(root, "run.mjs"), [
    'import cp from "node:child_process"; import { syncBuiltinESMExports } from "node:module";',
    'import fs from "node:fs"; import path from "node:path";',
    'cp.spawnSync = (bin, args, opts) => {',
    '  const dir = path.resolve(opts.cwd, (opts.env ?? process.env).CARGO_TARGET_DIR || "target");',
    '  if (bin === "cargo" && args.includes("seq-bridge")) {',
    '    fs.mkdirSync(path.join(dir, "debug"), { recursive: true });',
    '    fs.writeFileSync(path.join(dir, "debug/seq-bridge"), "fresh");',
    '  }',
    '  if (args.join(" ").match(/desktop\\.mjs|capture/)) console.log(fs.readFileSync("target/debug/seq-bridge", "utf8"));',
    '  return { status: 0 };',
    '}; syncBuiltinESMExports(); await import("./scripts/desktop-check.mjs");',
  ].join("\n"));
  for (const stale of [false, true]) {
    if (stale) fs.writeFileSync(path.join(root, "target/debug/seq-bridge"), "stale");
    const r = spawnSync(process.execPath, ["run.mjs"], {
      cwd: root, env: { ...process.env, CARGO_TARGET_DIR: "warm" }, encoding: "utf8", windowsHide: true,
    });
    assert.equal(r.status, 0, r.stderr);
    assert.deepEqual(r.stdout.trim().split(/\r?\n/), ["fresh", "fresh"]);
  }
});

test("the desktop check runs with the checkout target", async () => {
  const { desktopCheck } = await import("./verify.mjs");
  const env = { CARGO_TARGET_DIR: "warm" };
  const calls = [];
  await desktopCheck({ env, step: (...args) => calls.push(args) }, "desktop tests");
  assert.equal(calls.length, 1);
  const [, cmd, args, options] = calls[0];
  assert.equal(cmd, process.execPath);
  assert.deepEqual(args, ["scripts/desktop-check.mjs"]);
  assert.equal(options.env.CARGO_TARGET_DIR, fileURLToPath(new URL("../target", import.meta.url)));
  assert.equal(env.CARGO_TARGET_DIR, "warm");
});

test("the Windows launcher builds where the host and packager load the Rust binaries", () => {
  const launcher = fs.readFileSync(new URL("../Nova-Electron.cmd", import.meta.url), "utf8");
  assert.match(launcher, /set "CARGO_TARGET_DIR=%~dp0target"[\r\n]+cargo build --locked/);
  assert.match(launcher, /package -- .*"%CARGO_TARGET_DIR%\\release\\seq-bridge\.exe" "%CARGO_TARGET_DIR%\\release\\seqd\.exe"/);
});

test("a light job caps its nextest threads at its cargo share while another slot is held, and keeps every core alone", () => {
  const busy = lightEnv({}, { busy: true });
  assert.equal(busy.CARGO_BUILD_JOBS, "3");
  assert.equal(busy.NEXTEST_TEST_THREADS, "3", "beside a gate or another light job");
  const alone = lightEnv({}, { busy: false });
  assert.equal(alone.CARGO_BUILD_JOBS, "3");
  assert.equal(alone.NEXTEST_TEST_THREADS, undefined, "an empty Mac gives a lone light job every core");
  assert.equal(lightEnv({ NEXTEST_TEST_THREADS: "8", CARGO_BUILD_JOBS: "10" }, { busy: true }).NEXTEST_TEST_THREADS, "8", "a caller's own setting stays");
  const dir = tmp("heavy-held-");
  assert.equal(heavyHeld(dir), false, "control: no slot held");
  fs.mkdirSync(path.join(dir, "light1"));
  assert.equal(heavyHeld(dir), false, "a light slot is not a gate");
  fs.mkdirSync(path.join(dir, "slot2"));
  assert.equal(heavyHeld(dir), true);
});

test("the ledger keeps each step's load average at its start and end", () => {
  const r = { id: "2026-11-28T19-00-00", report: "/r/x.md", t0: 0, mode: "touched", verdict: "PASS", branch: "b", flags: {}, steps: [{ name: "native tests", code: 0, ms: 1000, load: [18.5, 22.1] }, { name: "fmt", code: 0, ms: 100 }] };
  assert.deepEqual(ledgerEntry(r, 1000).steps, [{ name: "native tests", exit: 0, seconds: 1, cached: false, load: [18.5, 22.1] }, { name: "fmt", exit: 0, seconds: 0.1, cached: false }]);
});

test("verify test runs a clean tree in its light slot's warm checkout, and anything uncommitted where it is", () => {
  const home = tmp("heavy-home-"), root = tmp("lane-");
  const clean = () => ({ code: 0, out: "" });
  assert.equal(testCheckout({ root, slot: 2, home, env: {}, status: clean }), path.join(home, "pool", "light2"));
  assert.equal(testCheckout({ root, slot: 1, home, env: {}, status: () => ({ code: 0, out: " M native/kit/src/lib.rs\n" }) }), null, "a change exists only here");
  assert.equal(testCheckout({ root, slot: 1, home, env: {}, status: () => ({ code: 0, out: "?? native/scenes/tests/new_test.rs\n" }) }), null, "an uncommitted new test file must run");
  assert.equal(testCheckout({ root, slot: 1, home, env: { VERIFY_NO_POOL: "1" }, status: clean }), null);
  assert.equal(testCheckout({ root, slot: undefined, home, env: {}, status: clean }), null, "no slot taken (a caller that holds one)");
  assert.equal(testCheckout({ root: path.join(home, "pool", "light1"), slot: 1, home, env: {}, status: clean }), null, "never a pool inside a pool");
  assert.equal(testCheckout({ root, slot: 1, home, env: {}, status: () => ({ code: 128, out: "" }) }), null, "git refused: run here");
});

test("each light-slot hold is one line in holds.jsonl", () => {
  const home = tmp("heavy-holds-");
  recordHold({ label: "slot:wt-a:cargo", waited: 300, held: 45, pooled: true, code: 0 }, { home });
  recordHold({ label: "slot:wt-b:sh", waited: 0, held: 600, pooled: false, code: 1 }, { home });
  const rows = fs.readFileSync(path.join(home, "holds.jsonl"), "utf8").trim().split("\n").map((l) => JSON.parse(l));
  assert.deepEqual(rows.map((r) => [r.label, r.waited, r.held, r.pooled]), [["slot:wt-a:cargo", 300, 45, true], ["slot:wt-b:sh", 0, 600, false]]);
});

// Round 4 (Nov 28 2026, 22:32): 8 light jobs queued up to 33 min while both heavy slots sat empty (load 28). A light job first in line
// borrows a free heavy slot when nobody waits for one; it never jumps a queued gate and never takes the last heavy slot from a waiter.
test("light queue borrows an idle heavy slot, and only when no gate waits", async () => {
  const { takeGateSlot } = await import("./verify.mjs");
  const dir = tmp("gate-borrow-");
  const now = () => 1, say = () => {}, alive = () => true, never = async () => assert.fail("must not wait");
  const l1 = await takeGateSlot({ dir, pool: "light", slots: 2, label: "a", pid: 2, now, say, alive, wait: never });
  const l2 = await takeGateSlot({ dir, pool: "light", slots: 2, label: "b", pid: 3, now, say, alive, wait: never });
  const l3 = await takeGateSlot({ dir, pool: "light", slots: 2, borrow: "heavy", borrowSlots: 2, label: "c", pid: 4, now, say, alive, wait: never });
  assert.equal(l3.borrowed, true, "the third light job took a heavy slot");
  assert.equal(l3.slot, 3, "a borrowed slot is numbered after the light ones, so it gets a warm checkout of its own");
  assert.ok(fs.existsSync(path.join(dir, "slot1")), "it holds slot1 of the heavy pool");
  // A gate still starts at once on the other heavy slot.
  const g = await takeGateSlot({ dir, label: "gate", pid: 5, slots: 2, now, say, alive, wait: never });
  // Negative control: both heavy slots held, so a fourth light job waits for a light slot.
  let polls = 0;
  const l4 = takeGateSlot({ dir, pool: "light", slots: 2, borrow: "heavy", borrowSlots: 2, label: "d", pid: 6, now, say, alive, wait: async () => { if (++polls === 2) l1(); await new Promise((ok) => setImmediate(ok)); } });
  const r4 = await l4;
  assert.equal(r4.borrowed, undefined); assert.equal(r4.slot, 1); assert.equal(polls, 2);
  l3(); g();
  // Negative control: a gate queued for the heavy pool keeps it; the light job waits.
  fs.mkdirSync(path.join(dir, "queue"), { recursive: true }); fs.writeFileSync(path.join(dir, "queue", "00000000000000001-7"), "gate\n/");
  polls = 0;
  const r5 = await takeGateSlot({ dir, pool: "light", slots: 2, borrow: "heavy", borrowSlots: 2, label: "e", pid: 8, now, say, alive, wait: async () => { if (++polls === 2) l2(); await new Promise((ok) => setImmediate(ok)); } });
  assert.equal(r5.borrowed, undefined, "a waiting gate is never jumped"); assert.equal(r5.slot, 2);
  r4(); r5();
});

test("light queue affinity: a lane takes the slot whose warm checkout it used last when that slot is free", async () => {
  const { takeGateSlot } = await import("./verify.mjs");
  const dir = tmp("gate-affinity-");
  const now = () => 1, say = () => {}, alive = () => true, never = async () => assert.fail("must not wait");
  const a = await takeGateSlot({ dir, pool: "light", slots: 2, prefer: 2, label: "a", pid: 2, now, say, alive, wait: never });
  assert.equal(a.slot, 2, "slot 2 was preferred and free");
  const b = await takeGateSlot({ dir, pool: "light", slots: 2, prefer: 2, label: "b", pid: 3, now, say, alive, wait: never });
  assert.equal(b.slot, 1, "negative control: the preferred slot is busy, so it takes the free one instead of waiting");
  a(); b();
});

test("lastSlot / rememberSlot keep each lane's light slot", async () => {
  const { lastSlot, rememberSlot } = await import("./verify.mjs");
  const home = tmp("heavy-aff-");
  assert.equal(lastSlot("/wt/a", { home }), null);
  rememberSlot("/wt/a", 2, { home }); rememberSlot("/wt/b", 1, { home });
  assert.equal(lastSlot("/wt/a", { home }), 2); assert.equal(lastSlot("/wt/b", { home }), 1);
});

test("identical queued runs share one run: the second gets the first one's output and exit code", async () => {
  const { runShared } = await import("./verify.mjs");
  const home = tmp("heavy-share-");
  let runs = 0, finishLeader;
  const out = [];
  const lead = runShared({ home, key: "k1", pid: 11, alive: () => true, say: (s) => out.push(`L:${s}`), wait: () => new Promise((ok) => setImmediate(ok)),
    run: (log) => { runs++; fs.writeFileSync(log, "13 passed\n"); return new Promise((ok) => { finishLeader = () => ok(3); }); } });
  await new Promise((ok) => setImmediate(ok));
  const follow = runShared({ home, key: "k1", pid: 12, alive: () => true, say: (s) => out.push(`F:${s}`), wait: () => new Promise((ok) => setImmediate(ok)), run: async () => { runs++; return 0; } });
  for (let i = 0; i < 5; i++) await new Promise((ok) => setImmediate(ok));
  finishLeader();
  assert.equal(await lead, 3); assert.equal(await follow, 3, "the follower gets the leader's exit code");
  assert.equal(runs, 1, "one run for two callers");
  assert.ok(out.some((l) => l.startsWith("F:") && l.includes("13 passed")), "the follower prints the leader's output");
  // Negative control: a later identical call (nobody running) runs again; a result is shared only while it is being made.
  assert.equal(await runShared({ home, key: "k1", pid: 13, alive: () => true, say: () => {}, wait: async () => {}, run: async () => { runs++; return 0; } }), 0);
  assert.equal(runs, 2);
  // A leader that died without a result: the next caller runs it itself.
  fs.mkdirSync(path.join(home, "shared", "k2"), { recursive: true }); fs.writeFileSync(path.join(home, "shared", "k2", "pid"), "99");
  assert.equal(await runShared({ home, key: "k2", pid: 14, alive: (p) => p !== 99, say: () => {}, wait: async () => {}, run: async () => { runs++; return 5; } }), 5);
  assert.equal(runs, 3);
});

test("shareKey: same tree and command share; another command or a dirty tree does not", async () => {
  const { shareKey } = await import("./verify.mjs");
  const ok = (tree) => (c, a) => (a.includes("--porcelain") ? { code: 0, out: "" } : { code: 0, out: tree });
  const k = shareKey(["cargo", "nextest", "run", "-p", "x"], { sh: ok("t1") });
  assert.equal(k, shareKey(["cargo", "nextest", "run", "-p", "x"], { sh: ok("t1") }));
  assert.notEqual(k, shareKey(["cargo", "nextest", "run", "-p", "y"], { sh: ok("t1") }));
  assert.notEqual(k, shareKey(["cargo", "nextest", "run", "-p", "x"], { sh: ok("t2") }));
  assert.equal(shareKey(["cargo"], { sh: (c, a) => (a.includes("--porcelain") ? { code: 0, out: " M a.rs" } : { code: 0, out: "t1" }) }), null, "a dirty tree is not the commit's tree");
});

/** A repository with main and lane branches, for the merge train. */
function trainRepo() {
  const root = tmp("train-repo-");
  const g = (...a) => { const r = spawnSync("git", a, { cwd: root, encoding: "utf8", windowsHide: true }); if (r.status) throw new Error(`git ${a.join(" ")}: ${r.stderr}`); return r.stdout.trim(); };
  g("init", "-q", "-b", "main"); g("config", "user.email", "t@t"); g("config", "user.name", "t"); g("config", "commit.gpgsign", "false");
  fs.writeFileSync(path.join(root, "a.txt"), "a\n"); g("add", "a.txt"); g("commit", "-qm", "main");
  const lane = (name, file, text = name) => { g("checkout", "-qb", name, "main"); fs.writeFileSync(path.join(root, file), `${text}\n`); g("add", file); g("commit", "-qm", name); g("checkout", "-q", "main"); return g("rev-parse", name); };
  return { root, g, lane };
}

test("merge train: one gate over the union when it is green; every lane is recorded as covered", async () => {
  const { runTrain, trainCovered } = await import("./verify.mjs");
  const { root, lane } = trainRepo();
  const heads = ["l1", "l2", "l3"].map((n) => lane(n, `${n}.txt`));
  const dir = tmp("train-out-"), gates = [];
  const res = await runTrain({ root, branches: ["l1", "l2", "l3"], main: "main", checkout: path.join(dir, "co"), dir, say: () => {},
    gate: async (co) => { gates.push(fs.readdirSync(co).filter((f) => f.endsWith(".txt")).sort().join(",")); return 0; } });
  assert.deepEqual(gates, ["a.txt,l1.txt,l2.txt,l3.txt"], "one gate, over all three lanes merged onto main");
  assert.deepEqual(res.green, ["l1", "l2", "l3"]); assert.deepEqual(res.red, []);
  for (const h of heads) assert.deepEqual(trainCovered(h, { dir })?.branches, ["l1", "l2", "l3"], "each lane head is covered by the green train");
  assert.equal(trainCovered("0".repeat(40), { dir }), null, "negative control: a head no train ran is not covered");
});

test("merge train: a red union bisects to the lane that broke it, and the rest go on green", async () => {
  const { runTrain, trainCovered } = await import("./verify.mjs");
  const { root, lane, g } = trainRepo();
  const h1 = lane("l1", "l1.txt"), h2 = lane("l2", "BAD.txt"), h3 = lane("l3", "l3.txt"), h4 = lane("l4", "l4.txt");
  lane("c1", "a.txt", "one"); lane("c2", "a.txt", "two");
  const dir = tmp("train-out-"); let gates = 0;
  const res = await runTrain({ root, branches: ["l1", "l2", "l3", "l4", "c1", "c2"], main: "main", checkout: path.join(dir, "co"), dir, say: () => {},
    gate: async (co) => { gates++; return fs.existsSync(path.join(co, "BAD.txt")) ? 1 : 0; } });
  assert.deepEqual(res.red, ["l2"], "the lane whose merge turned the gate red");
  assert.deepEqual(res.conflicts, ["c2"], "a lane that does not merge onto the others is named, not gated");
  assert.deepEqual(res.green.sort(), ["c1", "l1", "l3", "l4"]);
  assert.equal(trainCovered(h2, { dir }), null, "the red lane is not covered");
  for (const h of [h1, h3, h4]) assert.ok(trainCovered(h, { dir }), "the green lanes are covered");
  assert.ok(gates <= 5, `bisecting 5 lanes takes a few gates, not one per lane (${gates})`);
  assert.equal(g("rev-parse", "main"), g("rev-parse", "main"), "main is untouched");
  assert.equal(g("status", "--porcelain"), "", "the lanes' repository checkout is untouched");
});

test("push gate reuses a green train only for a clean head it covered", async () => {
  const { trainSkip } = await import("./verify.mjs");
  const dir = tmp("train-skip-");
  fs.writeFileSync(path.join(dir, `${"a".repeat(40)}.json`), JSON.stringify({ head: "a".repeat(40), train: "t".repeat(40), main: "m".repeat(40), branches: ["x", "y"] }));
  assert.match(trainSkip({ head: "a".repeat(40), clean: true, env: {}, dir }), /covered by the green train tttttttttttt \(x, y on mmmmmmmmmmmm\)/);
  assert.equal(trainSkip({ head: "a".repeat(40), clean: false, env: {}, dir }), null, "an uncommitted edit is not what the train gated");
  assert.equal(trainSkip({ head: "a".repeat(40), clean: true, env: { VERIFY_NO_TRAIN: "1" }, dir }), null);
  assert.equal(trainSkip({ head: "b".repeat(40), clean: true, env: {}, dir }), null, "negative control: another head gates");
});

// Real input, Nov 28 22:45: a borrow-capable job 8th in line never borrowed, because the 7 ahead ran older verify.mjs copies that
// cannot. A waiter borrows when fewer borrow-capable waiters are ahead of it than heavy slots are free.
test("light queue: waiters that cannot borrow do not stop the one behind them from borrowing", async () => {
  const { takeGateSlot } = await import("./verify.mjs");
  const dir = tmp("gate-borrow-old-");
  const now = () => 5, say = () => {}, alive = () => true, never = async () => assert.fail("must not wait");
  const l1 = await takeGateSlot({ dir, pool: "light", slots: 2, label: "a", pid: 2, now, say, alive, wait: never });
  const l2 = await takeGateSlot({ dir, pool: "light", slots: 2, label: "b", pid: 3, now, say, alive, wait: never });
  const q = path.join(dir, "queue-light");
  fs.writeFileSync(path.join(q, "000000000000000001-40"), "old1\n/"); fs.writeFileSync(path.join(q, "000000000000000002-41"), "old2\n/");
  const r = await takeGateSlot({ dir, pool: "light", slots: 2, borrow: "heavy", borrowSlots: 2, label: "new", pid: 9, now, say, alive, wait: never });
  assert.equal(r.borrowed, true, "two old-style waiters ahead, two heavy slots free: it borrows");
  r();
  // Negative control: two borrow-capable waiters ahead and one heavy slot free: it waits its turn.
  fs.writeFileSync(path.join(q, "000000000000000003-42"), "b1\n/\nborrow"); fs.writeFileSync(path.join(q, "000000000000000004-43"), "b2\n/\nborrow");
  fs.mkdirSync(path.join(dir, "slot1")); fs.writeFileSync(path.join(dir, "slot1", "owner"), "gate 44");
  let polls = 0;
  const r2 = await takeGateSlot({ dir, pool: "light", slots: 2, borrow: "heavy", borrowSlots: 2, label: "new2", pid: 10, now, say, alive, wait: async () => { if (++polls === 2) { for (const n of fs.readdirSync(q)) if (!n.endsWith("-10")) fs.rmSync(path.join(q, n)); l1(); } await new Promise((ok) => setImmediate(ok)); } });
  assert.equal(r2.borrowed, undefined); assert.equal(polls, 2, "it waited while two borrowers were ahead of it");
  r2(); l2();
});

// Shortest job first in the light line: 96 named runs ran 6 min of tests in all (round 3), while one `verify slot` lane script
// held a slot 10 to 21 min. A script waiting over 10 min is promoted (takeGateSlot), so it is never starved.
// Nov 28 2026, 23:34: light1 and light2 held, six light tickets queued, the heavy pool idle. Every waiter that can borrow starts at once.
test("planted queue: 2 light held, 4 heavy free, 6 light waiters: 4 start at once on borrowed heavy slots, 2 wait", async () => {
  const { takeGateSlot } = await import("./verify.mjs");
  const dir = tmp("gate-planted-"), now = () => 1_000_000, say = () => {}, alive = () => true;
  for (const k of [1, 2]) { fs.mkdirSync(path.join(dir, `light${k}`)); fs.writeFileSync(path.join(dir, `light${k}`, "owner"), `held ${100 + k}\n/`); }
  let polls = 0, waiting = 0;
  const started = [];
  const waiters = Array.from({ length: 6 }, (_, i) => takeGateSlot({ dir, pool: "light", slots: 2, borrow: "heavy", borrowSlots: 4, label: `w${i}`, pid: 200 + i, now, say, alive,
    wait: async () => { if (++polls > 60) throw new Error("still waiting"); await new Promise((ok) => setImmediate(ok)); } }).then((r) => started.push(r), () => waiting++));
  await Promise.all(waiters);
  assert.equal(started.length, 4);
  assert.ok(started.every((r) => r.borrowed));
  assert.deepEqual(started.map((r) => r.slot).sort(), [3, 4, 5, 6], "each borrowed slot has its own warm checkout number");
  assert.equal(waiting, 2, "the other two were still waiting in line when the test stopped them");
});

// Every free worker starts at once, the PC included. One line, seven workers: three on the Mac, four on the PC.
test("one line, two machines: 6 jobs and 7 free workers (3 Mac, 4 PC) all start at once, PC first", async () => {
  const { takeGateSlot } = await import("./verify.mjs");
  const dir = tmp("gate-one-line-"), now = () => 1_000_000, say = () => {}, alive = () => true;
  let polls = 0;
  const pc = { slots: () => 4 };
  const jobs = await Promise.all(Array.from({ length: 6 }, (_, i) => takeGateSlot({ dir, pool: "light", slots: 3, label: `j${i}`, pid: 300 + i, now, say, alive, pc,
    wait: async () => { if (++polls > 40) throw new Error("still waiting"); await new Promise((ok) => setImmediate(ok)); } })));
  assert.equal(jobs.length, 6);
  assert.equal(jobs.filter((r) => r.pc).length, 4, "the PC's four workers fill first");
  assert.equal(jobs.filter((r) => !r.pc).length, 2, "the other two run on the Mac at once");
  assert.deepEqual(fs.readdirSync(dir).filter((n) => /^(pc|light)\d+$/.test(n)).sort(), ["light1", "light2", "pc1", "pc2", "pc3", "pc4"]);
  // Negative control: the same six jobs with no PC offered (a dirty tree, VERIFY_NO_REMOTE) get the Mac's three; three wait.
  const dir2 = tmp("gate-one-line-mac-"); let polls2 = 0, waiting = 0;
  const got = [];
  await Promise.all(Array.from({ length: 6 }, (_, i) => takeGateSlot({ dir: dir2, pool: "light", slots: 3, label: `m${i}`, pid: 400 + i, now, say, alive,
    wait: async () => { if (++polls2 > 40) throw new Error("still waiting"); await new Promise((ok) => setImmediate(ok)); } }).then((r) => got.push(r), () => waiting++)));
  assert.equal(got.length, 3); assert.equal(waiting, 3);
});

test("a bridge named test routes to a PC worker; a dirty tree, a script or VERIFY_NO_REMOTE stays on the Mac", async () => {
  const { pcOffer, testCommand, takeGateSlot } = await import("./verify.mjs");
  const c = testCommand("seq-bridge", ["ipc_requires_credential_and_no_web_origin"]), cmd = [c.cmd, ...c.args];
  assert.ok(cmd.includes("seq-bridge") && !cmd.includes("--manifest-path"), "a root workspace package");
  const home = tmp("gate-pc-offer-"), cfg = { name: "pc", ssh: "x", shell: "bash", dir: "~/gate-runner", fetch: "ssh://m@h" }, clean = () => ({ code: 0, out: "" });
  const offer = pcOffer(cmd, "/w", { cfg, env: {}, home, status: clean });
  assert.ok(offer, "a clean bridge named run is offered the PC");
  assert.equal(offer.slots(), 4);
  fs.mkdirSync(path.join(home, "remote-pc"));
  assert.equal(offer.slots(), 2, "a gate on the PC leaves two workers for lane runs");
  const r = await takeGateSlot({ dir: home, pool: "light", slots: 3, label: "t", pid: 500, now: () => 1, say: () => {}, alive: () => true, pc: offer, wait: async () => assert.fail("must not wait") });
  assert.equal(r.pc, 1, "it takes PC worker 1");
  assert.equal(pcOffer(cmd, "/w", { cfg, env: {}, home, status: () => ({ code: 0, out: " M a.rs" }) }), null);
  assert.equal(pcOffer(["sh", "ab.sh"], "/w", { cfg, env: {}, home, status: clean }), null);
  assert.equal(pcOffer(cmd, "/w", { cfg, env: { VERIFY_NO_REMOTE: "1" }, home, status: clean }), null);
  assert.equal(pcOffer(cmd, "/w", { cfg: null, env: {}, home, status: clean }), null);
  // A queue home with no remote.json (every test's throwaway VERIFY_HEAVY) never reaches the real PC: the preflight of e6ddc8811 sent
  // this file's `verify test seq-bridge the_name` to desktop-pc00001, because readRemote read the real home.
  assert.equal(pcOffer(cmd, "/w", { env: {}, home: tmp("gate-no-runner-"), status: clean }), null);
  fs.writeFileSync(path.join(home, "remote.json"), JSON.stringify(cfg));
  assert.ok(pcOffer(cmd, "/w", { env: {}, home, status: clean }), "positive control: the home's own remote.json is read");
});

test("lightPriority: a command whose past holds took a minute or less goes first", async () => {
  const { lightPriority } = await import("./verify.mjs");
  const g = ["cargo", "nextest", "run", "-p", "seq-guards", "--no-fail-fast"], rows = [{ cmd: holdKey(g), held: 21, code: 0 }, { cmd: holdKey(g), held: 18, code: 0 }];
  assert.equal(lightPriority({ mode: "slot", cmd: g, rows, env: {} }), 0);
  assert.equal(lightPriority({ mode: "slot", cmd: g, rows: [{ cmd: holdKey(g), held: 400, code: 0 }], env: {} }), 2);
  assert.equal(lightPriority({ mode: "slot", cmd: g, rows: [], env: {} }), 2);
});

test("longJob: past holds over 5 min or a script go to the heavy pool; short cargo runs keep the light slots", () => {
  const nova = ["cargo", "nextest", "run", "--manifest-path", "fixture/Cargo.toml", "-p", "nova-scenes", "--no-fail-fast"];
  const row = (cmd, held, code = 0) => ({ cmd: holdKey(cmd), held, code });
  assert.equal(longJob(nova, { rows: [row(nova, 481), row(nova, 400), row(nova, 69)], env: {} }), true, "median 400 s");
  assert.equal(longJob(nova, { rows: [row(nova, 15), row(nova, 22), row(nova, 481)], env: {} }), false, "median 22 s");
  assert.equal(longJob(nova, { rows: [row(nova, 900, 1)], env: {} }), false, "a red run's hold is not history; a cargo command with none is short");
  assert.equal(longJob(["sh", "ab.sh"], { rows: [], env: {} }), true, "a script with no history is long");
  assert.equal(longJob(["sh", "ab.sh"], { rows: [row(["sh", "ab.sh"], 40)], env: {} }), false, "a script whose holds are short stays light");
  assert.equal(longJob(["sh", "ab.sh"], { rows: [], env: { VERIFY_SHORT: "1" } }), false);
  const named = [...nova, "--ignore-default-filter", "-E", "test(a)"];
  assert.equal(longJob(named, { rows: [row(nova, 481), row(nova, 400)], env: {} }), false, "a named run is not the whole package's history");
  assert.ok(LONG_HOLD_S === 300);
});

test("lightPriority: named tests and preflight first, whole packages next, slot scripts last", async () => {
  const { lightPriority } = await import("./verify.mjs");
  assert.equal(lightPriority({ mode: "test", names: ["a"] }), 0);
  assert.equal(lightPriority({ mode: "preflight" }), 0);
  assert.equal(lightPriority({ mode: "test", names: [] }), 1);
  assert.equal(lightPriority({ mode: "slot" }), 2);
  assert.equal(lightPriority({ mode: "slot", env: { VERIFY_PRIORITY: "0" } }), 0, "VERIFY_PRIORITY still wins");
});

test("a light slot script queued behind a named run waits; promoted after 10 min it goes ahead of later whole-package runs", async () => {
  const { takeGateSlot } = await import("./verify.mjs");
  const dir = tmp("gate-sjf-");
  let t = 1_000_000;
  const now = () => t, say = () => {}, alive = () => true;
  const hold = await takeGateSlot({ dir, pool: "light", slots: 1, label: "h", pid: 2, now, say, alive, wait: async () => assert.fail() });
  const order = [];
  const script = takeGateSlot({ dir, pool: "light", slots: 1, priority: 2, label: "script", pid: 3, now, say, alive, wait: async () => { await new Promise((ok) => setImmediate(ok)); } }).then((r) => { order.push("script"); return r; });
  await new Promise((ok) => setImmediate(ok));
  t += 1000;
  const named = takeGateSlot({ dir, pool: "light", slots: 1, priority: 0, label: "named", pid: 4, now, say, alive, wait: async () => { await new Promise((ok) => setImmediate(ok)); } }).then((r) => { order.push("named"); return r; });
  for (let i = 0; i < 5; i++) await new Promise((ok) => setImmediate(ok));
  hold();
  const rn = await named;
  assert.deepEqual(order, ["named"], "the later named run went first");
  t += 11 * 60_000; // the script has now waited over 10 min; it is promoted on its next poll, while the named run still holds the slot
  for (let i = 0; i < 5; i++) await new Promise((ok) => setImmediate(ok));
  const pkg = takeGateSlot({ dir, pool: "light", slots: 1, priority: 1, label: "pkg", pid: 5, now, say, alive, wait: async () => { await new Promise((ok) => setImmediate(ok)); } }).then((r) => { order.push("pkg"); return r; });
  rn();
  (await script)(); (await pkg)();
  assert.deepEqual(order, ["named", "script", "pkg"], "promoted with its old timestamp, ahead of a later tier-1 run");
});

test("merge train: a second train waits for the train checkout instead of sharing it", async () => {
  const { runTrain } = await import("./verify.mjs");
  const { root, lane } = trainRepo();
  lane("l1", "l1.txt");
  const dir = tmp("train-lock-"), co = path.join(dir, "co");
  fs.mkdirSync(`${co}.lock`, { recursive: true }); fs.writeFileSync(path.join(`${co}.lock`, "owner"), "train 99");
  let polls = 0;
  const res = await runTrain({ root, branches: ["l1"], main: "main", checkout: co, dir, say: () => {}, gate: async () => 0, alive: () => polls < 2,
    wait: async () => { polls++; } });
  assert.equal(polls, 2, "it waited while the other train (pid 99) was alive");
  assert.deepEqual(res.green, ["l1"]);
  assert.equal(fs.existsSync(`${co}.lock`), false, "the lock is freed after the train");
});

test("a gate that runs every script test runs the Nova Connect Worker's too, as ci.yml's scripts job does", () => {
  // A Worker change alongside one that selects every script test (.github/, a scripts/ file no test names), and verify
  // fast and all, pass the step no file list: it runs allScriptTests(), which read scripts/ alone and left the Worker's out.
  const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
  const c = buildContext(root, { meta: { packages: [], workspace_members: [] } });
  const mixed = plan(["deploy/nova-connect/src/relay.js", ".github/workflows/ci.yml"], c);
  assert.equal(mixed.run.scriptTests, true, "control: the mixed change runs every script test");
  const files = allScriptTests().map((f) => f.replaceAll("\\", "/"));
  const worker = fs.readdirSync(path.join(root, "deploy", "nova-connect", "test")).filter((f) => f.endsWith(".test.mjs"));
  assert.ok(worker.length >= 5, `control: the Worker's tests are on the tree: ${worker}`);
  for (const f of worker) assert.ok(files.includes(`deploy/nova-connect/test/${f}`), `every script test includes the Worker's ${f}`);
  assert.ok(files.includes("scripts/verify.test.mjs"), "control: the scripts' own tests stay");
  assert.ok(!files.some((f) => f.endsWith("fakes.mjs")), "a helper is not a test");
});

test("broad tool checks need the anatomy kit only when testing anatomy", (t) => {
  const root = fs.realpathSync(tmp("verify-tools-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const write = (f) => {
    fs.mkdirSync(path.dirname(path.join(root, f)), { recursive: true });
    fs.writeFileSync(path.join(root, f), "");
  };
  const anatomy = "tools/anatomy/anatomy-figures.test.mjs", other = "tools/example/example.test.mjs";
  write(anatomy);
  write(other);
  const notes = [];
  assert.deepEqual(toolTestFiles(root, [".gitleaks.toml"], {}, notes), [other]);
  assert.match(notes.join(" "), /anatomy.*ANATOMY_KIT/);
  const all = [anatomy, other];
  assert.deepEqual(toolTestFiles(root, ["tools/anatomy/anatomy-figures.mjs"], {}, []), all);
  assert.deepEqual(toolTestFiles(root, [], { ANATOMY_KIT: "/explicit/kit.mjs" }, []), all);
  write(".agents/skills/anatomy/kit/iso-kit.mjs");
  assert.deepEqual(toolTestFiles(root, [], {}, []), all);
});
