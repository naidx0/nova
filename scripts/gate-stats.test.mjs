// node --test scripts/gate-stats.test.mjs
import assert from "node:assert/strict";
import test from "node:test";
import { formatGateStats, parseLedger, summarizeLedger } from "./gate-stats.mjs";

test("summarizeLedger computes exact red rate, red minutes, first-gate-red, first failing check, and model breakdown", () => {
  const rows = parseLedger([
    JSON.stringify({ when: "2026-11-10T10-00-00", branch: "feat/a", verdict: "fail", seconds: 120, model: "swe-2", steps: [{ name: "guards", exit: 1 }, { name: "clippy", exit: 1 }] }),
    JSON.stringify({ when: "2026-11-10T10-10-00", branch: "feat/a", verdict: "pass", seconds: 60, model: "swe-2", steps: [{ name: "guards", exit: 0 }] }),
    JSON.stringify({ when: "2026-11-10T11-00-00", branch: "feat/b", verdict: "pass", seconds: 30, model: "opus-5-5", steps: [{ name: "guards", exit: 0 }] }),
    JSON.stringify({ when: "2026-11-10T12-00-00", branch: "feat/c", verdict: "fail", seconds: 180, steps: [{ name: "rustfmt", exit: 1 }] }),
    "{bad json line",
  ].join("\n"));

  const s = summarizeLedger(rows);
  assert.equal(s.total, 4);
  assert.equal(s.passed, 2);
  assert.equal(s.red, 2);
  assert.equal(s.redRate, 0.5);
  assert.equal(s.redMinutes, 5);
  assert.equal(s.branches, 3);
  assert.equal(s.firstGateRed, 2);
  assert.deepEqual(s.firstFailures, [["guards", 1], ["rustfmt", 1]]);
  const md = formatGateStats(s);
  assert.match(md, /4 \(2 pass, 2 red, 50\.0% red, 5 red min\)/);
  assert.match(md, /First gate red: 2 of 3 branches/);
  assert.match(md, /\| swe-2 \| 2 \| 1 \| 1 \|/);
});
