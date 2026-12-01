// Run: node --test scripts/prune-targets.test.mjs
// prune-targets: the planning rules on a throwaway root. Every DELETE reason has a planted dir that produces only it,
// and every protection has one that would otherwise be deleted (a scan that finds nothing means nothing until it found one).
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { plan, inUse, newestMtime, dirBytes, worktreeHash } from "./prune-targets.mjs";

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "prune-test-"));
test.after(() => fs.rmSync(tmp, { recursive: true, force: true }));
const mk = (rel, bytes = 4) => { const f = path.join(tmp, rel, "debug", "x.bin"); fs.mkdirSync(path.dirname(f), { recursive: true }); fs.writeFileSync(f, Buffer.alloc(bytes)); return path.join(tmp, rel); };
const NOW = Date.now(), H = 3600000, D = 24 * H;
const base = { root: tmp, now: NOW, isBase: (b) => b === "base", isMerged: (b) => b === "merged" || b === "base", mainPath: path.join(tmp, "main"), busy: () => false };
const wt = (name, branch) => ({ path: path.join(tmp, name), branch });
const verdict = (rows, dir) => rows.find((r) => r.dir === dir);
const at = (ageMs) => () => NOW - ageMs;

test("root dir whose wave has no worktree is deleted; one with a live unmerged owner is kept", () => {
  const orphan = mk("target-w17int"), live = mk("target-w30");
  const rows = plan({ ...base, worktrees: [wt("main", "base"), wt("wt30-x", "feat/live")], mtime: at(5 * H) });
  assert.equal(verdict(rows, orphan).verdict, "DELETE");
  assert.match(verdict(rows, orphan).reason, /no worktree for wave 17/);
  assert.equal(verdict(rows, live).verdict, "KEEP");
});

test("owner merged into base is deleted, but never the base's own owner", () => {
  const done = mk("target-w21"), integ = mk("target-w25");
  const rows = plan({ ...base, worktrees: [wt("main", "base"), wt("wt21-fastgate", "merged"), wt("wt25-int", "base")], mtime: at(5 * H) });
  assert.equal(verdict(rows, done).verdict, "DELETE");
  assert.match(verdict(rows, done).reason, /merged into base/);
  assert.equal(verdict(rows, integ).verdict, "KEEP");
  assert.match(verdict(rows, integ).reason, /base or the main checkout/);
});

test("a wave with two owners is deleted only when both are merged", () => {
  const d = mk("target-w22");
  const rows = plan({ ...base, worktrees: [wt("main", "base"), wt("wt22-a", "merged"), wt("wt22-b", "feat/open")], mtime: at(5 * H) });
  assert.equal(verdict(rows, d).verdict, "KEEP");
});

test("age rule: unmerged owner, old dir deleted; young dir kept", () => {
  const old = mk("target-w40"), young = mk("target-w41");
  const rows = plan({ ...base, worktrees: [wt("main", "base"), wt("wt40-a", "feat/a"), wt("wt41-a", "feat/b")], mtime: (d) => NOW - (d === old ? 10 * D : 3 * D) });
  assert.equal(verdict(rows, old).verdict, "DELETE");
  assert.match(verdict(rows, old).reason, /untouched for 10 days/);
  assert.equal(verdict(rows, young).verdict, "KEEP");
});

test("a dir changed inside the idle window is kept even when its owner is gone", () => {
  const d = mk("target-w50");
  const rows = plan({ ...base, worktrees: [wt("main", "base")], mtime: at(10 * 60000) });
  assert.equal(verdict(rows, d).verdict, "KEEP");
  assert.match(verdict(rows, d).reason, /changed 10 min ago/);
});

test("--keep, CARGO_TARGET_DIR and an open handle protect an otherwise deletable dir", () => {
  const a = mk("target-w60"), b = mk("target-w61"), c = mk("target-w62");
  const rows = plan({ ...base, worktrees: [wt("main", "base")], mtime: at(5 * H), keep: ["target-w60"], envTarget: b, busy: (d) => d === c });
  assert.equal(verdict(rows, a).reason, "named by --keep");
  assert.match(verdict(rows, b).reason, /CARGO_TARGET_DIR/);
  assert.match(verdict(rows, c).reason, /in use/);
  assert.ok([a, b, c].every((d) => verdict(rows, d).verdict === "KEEP"));
});

test("a worktree's own target dir follows its branch; a missing one is not a candidate", () => {
  const w = wt("wt70-a", "merged");
  fs.mkdirSync(w.path, { recursive: true });
  const t = mk("wt70-a/target");
  const rows = plan({ ...base, worktrees: [wt("main", "base"), w, wt("wt71-gone", "merged")], mtime: at(5 * H) });
  assert.equal(verdict(rows, t).verdict, "DELETE");
  assert.equal(rows.filter((r) => r.dir.includes("wt71-gone")).length, 0);
});

test("a name without a wave number is never deleted on ownership alone", () => {
  const d = mk("target-scratch");
  const rows = plan({ ...base, worktrees: [wt("main", "base")], mtime: at(5 * H) });
  assert.equal(verdict(rows, d).verdict, "KEEP");
});

test("inUse: a dir that can be renamed is free; a missing dir reads as in use (nothing to delete)", () => {
  const d = mk("target-w80");
  assert.equal(inUse(d), false);
  assert.ok(fs.existsSync(d), "the probe put the dir back");
  assert.equal(inUse(path.join(tmp, "nope")), true);
});

test("newestMtime sees a file two levels down; dirBytes counts it", () => {
  const d = mk("target-w81", 123);
  const f = path.join(d, "debug", "x.bin"), t = new Date(NOW + 5 * H);
  fs.utimesSync(f, t, t);
  assert.ok(newestMtime(d) >= t.getTime() - 2000);
  assert.equal(dirBytes(d), 123);
});

test("hash-keyed verify-targets dirs and worktree native/target follow live worktrees", () => {
  const live = wt("wt-live-mac", "feat/open"), merged = wt("wt-done-mac", "merged");
  fs.mkdirSync(live.path, { recursive: true });
  fs.mkdirSync(merged.path, { recursive: true });
  const liveNative = mk(`target-native-${worktreeHash(live.path)}`);
  const orphanNative = mk("target-native-deadbeef");
  const mergedWtNative = mk("wt-done-mac/native/target");
  const rows = plan({ ...base, worktrees: [wt("main", "base"), live, merged], mtime: at(5 * H) });
  assert.equal(verdict(rows, liveNative).verdict, "KEEP");
  assert.equal(verdict(rows, orphanNative).verdict, "DELETE");
  assert.match(verdict(rows, orphanNative).reason, /no worktree for target hash deadbeef/);
  assert.equal(verdict(rows, mergedWtNative).verdict, "DELETE");
  assert.match(verdict(rows, mergedWtNative).reason, /merged into base/);
});

test("inUse: a dir a live verify run holds is in use even when the OS allows the rename (macOS, Linux)", () => {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), "prune-held-"));
  fs.mkdirSync(path.join(d, ".verify-users"));
  fs.writeFileSync(path.join(d, ".verify-users", "99999999"), "a run that exited");
  assert.equal(inUse(d), false, "negative control: a dead holder does not keep it");
  fs.writeFileSync(path.join(d, ".verify-users", String(process.pid)), "this live process");
  assert.equal(inUse(d), true);
});
