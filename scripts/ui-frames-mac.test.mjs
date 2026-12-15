// Run: node --test scripts/ui-frames-mac.test.mjs
// Covers scripts/bench/ui-frames-mac.sh without launching the app: it must parse, refuse a missing worktree, and seed an
// onboarded profile (a fresh one opens onboarding, which made the first numbers measure the wrong screen).
import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPT = path.join(path.dirname(fileURLToPath(import.meta.url)), "bench", "ui-frames-mac.sh");

test("scripts/bench/ui-frames-mac.sh parses", () => {
  assert.equal(spawnSync("bash", ["-n", SCRIPT], { windowsHide: true }).status, 0);
});

test("ui-frames-mac.sh refuses a worktree that does not exist", () => {
  const r = spawnSync("bash", [SCRIPT, "/nonexistent-worktree-for-test"], { encoding: "utf8", windowsHide: true });
  assert.notEqual(r.status, 0);
});

test("ui-frames-mac.sh measures the real renderer inside the fake profile", () => {
  const script=fs.readFileSync(SCRIPT,"utf8");
  assert.match(script,/NOVA_FRAME_PROBE=1 node scripts\/desktop-check.mjs/);
  const capture=fs.readFileSync(path.resolve(path.dirname(SCRIPT),"../../desktop/test/capture.mjs"),"utf8");
  assert.match(capture,/makeWorld\(/);
  assert.match(capture,/mkdtempSync\(/);
  assert.match(capture,/requestAnimationFrame\(frame\)/);
  assert.match(capture,/spawn\(\s*exe,/);
  assert.match(capture,/chromium\.connectOverCDP\(/);
  assert.doesNotMatch(capture,/env:\s*process.env\b/);
});
