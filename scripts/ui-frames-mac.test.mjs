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

test("ui-frames-mac.sh seeds an already-onboarded profile and never touches the person's data", () => {
  const text = fs.readFileSync(SCRIPT, "utf8");
  assert.match(text, /onboarded.*true/, "the throwaway profile is marked onboarded");
  assert.match(text, /SEQUENCE_DATA=\$W\/profile\/data/, "the app's data dir is the throwaway one");
  assert.match(text, /env -i /, "the app starts with a clean environment");
});
