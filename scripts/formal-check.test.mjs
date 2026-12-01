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
