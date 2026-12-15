// Run: node --test scripts/formal-check.test.mjs
import test from "node:test";
import assert from "node:assert/strict";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const SCRIPT = path.join(path.dirname(fileURLToPath(import.meta.url)), "formal-check.mjs");
const run = (env) => spawnSync(process.execPath, [SCRIPT], { encoding: "utf8", windowsHide: true, env: { PATH: process.env.PATH, ...env } });

test("a missing TLC jar is exit 2 with the reason, never a pass", () => {
  for (const env of [{}, { TLA2TOOLS: path.join(path.dirname(SCRIPT), "no-such-tla2tools.jar") }]) {
    const r = run(env);
    assert.equal(r.status, 2, r.stdout + r.stderr);
    assert.match(r.stderr, /TLA2TOOLS/);
    assert.doesNotMatch(r.stdout, /pass/);
  }
});

test("the count reported is TLC's final one, not a progress line, with the depth", async () => {
  const { summary } = await import("./formal-check.mjs");
  // Lines of a real TLC 2.19 run of Approvals.cfg, in order.
  const out = [
    "Finished computing initial states: 24 distinct states generated at 2026-12-14 01:20:19.",
    "Progress(6) at 2026-12-14 01:20:22: 1,179,719 states generated (1,179,719 s/min), 57,289 distinct states found (57,289 ds/min), 28,263 states left on queue.",
    "Model checking completed. No error has been found.",
    "3271080 states generated, 122064 distinct states found, 0 states left on queue.",
    "The depth of the complete state graph search is 10.",
  ].join("\n");
  assert.equal(summary(out), "122,064 distinct states, depth 10");
  assert.equal(summary("Progress(6) at x: 5 states generated (5 s/min), 3 distinct states found (3 ds/min), 2 states left on queue."), "? distinct states, depth ?");
});
