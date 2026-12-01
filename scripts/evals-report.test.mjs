// scripts/evals/report.mjs: the parsers read the eval tests' real print format (lines copied from a run), and the weak
// spot rules flag a miss, a low rank, a leak and an answered trap, but never a control row.
import { test } from "node:test";
import assert from "node:assert/strict";
import { abstention, cargoArgs, leaks, render, strata, weakSpots } from "./evals/report.mjs";

const LOG = `
.| stratum (engine / case)                          |   n | hit      | ranked   | MRR   | median ms | max ms   | also |
|--------------------------------------------------|-----|----------|----------|-------|-----------|----------|------|
| chat turn / literal                              |  20 |  20/20  |  20/20  | 1.000 |      0.88 |     1.86 | 0  |
| chat turn / paraphrase, no aliases (control)     |  20 |   0/20  |   0/20  | 0.000 |      0.35 |     1.46 | 0  |
| chat turn / update, newer note: newer wins       |   6 |   4/6   |   5/6   | 0.750 |      0.64 |     1.54 | 6 queries given both, unmarked |
| chat turn / composition, depth 3: all notes      |   8 |   8/8   |   8/8   | 0.172 |      1.55 |     2.20 | 0  |
| chat turn / abstention, trap queries             |   6 |   0/6   |   0/6   | 0.000 |      0.75 |     1.59 | 19 match rows in all |
layered / scope: 220 recalls over 17 entries and 10 seats, 15 controls found by their owner, leaks 0
...chat turn / scope: 56 recalls over 10 notes and 4 seats, 9 controls found by their owner, leaks 2
chat turn / abstention detail: a note was ranked in for 0 of 6 plain and 6 of 6 trap queries; 6 notes given a query on average anyway (pinned and the newest)
`;

test("strata, leaks and abstention parse the printed format", () => {
  const rows = strata(LOG);
  assert.equal(rows.length, 5);
  assert.deepEqual(rows[2], { name: "chat turn / update, newer note: newer wins", n: 6, hit: { k: 4, n: 6 }, ranked: { k: 5, n: 6 }, mrr: 0.75, median_ms: 0.64, max_ms: 1.54, note: "6 queries given both, unmarked" });
  assert.deepEqual(leaks(LOG).map((l) => [l.engine, l.leaks]), [["layered", 0], ["chat turn", 2]]);
  assert.deepEqual(abstention(LOG), [{ engine: "chat turn", plain: { k: 0, n: 6 }, trap: { k: 6, n: 6 } }]);
});

test("weak spots: a miss, a low rank, a leak and an answered trap; never a control or a clean row", () => {
  const weak = weakSpots({ rows: strata(LOG), scope: leaks(LOG), abst: abstention(LOG) });
  assert.deepEqual(weak, [
    "chat turn / update, newer note: newer wins: hit 4/6",
    "chat turn / composition, depth 3: all notes: MRR 0.172",
    "chat turn: 2 scope leak(s)",
    "chat turn / abstention: a note ranked in for 6/6 trap queries",
  ]);
  const clean = "| chat turn / literal | 20 | 20/20 | 20/20 | 1.000 | 0.88 | 1.86 | 0 |";
  assert.deepEqual(weakSpots({ rows: strata(clean), scope: [], abst: [] }), []);
});

test("render names a failed suite", () => {
  const ok = { log: LOG, status: 0, secs: 1 };
  const { md, json } = render({ memory_recall: ok, brain_recall: ok, memory_layer: ok, behaviour: { log: "", status: 101, secs: 1 } }, "t", "abc");
  assert.match(md, /\| behaviour \| `behavior_eval` \| FAIL \(exit 101\)/);
  assert.equal(json.suites.behaviour.status, 101);
});

test("folded core evals run their module inside the suite binary; an unfolded suite keeps its own target", () => {
  const core = cargoArgs({ pkg: "sequence-core", test: "memory_recall_eval", bin: "core_suite" });
  assert.deepEqual(core.slice(0, 8), ["test", "-q", "--release", "-p", "sequence-core", "--test", "core_suite", "memory_recall_eval::"]);
  const separate = cargoArgs({ pkg: "seq-mcp", test: "behavior_eval" });
  assert.deepEqual(separate.slice(0, 7), ["test", "-q", "--release", "-p", "seq-mcp", "--test", "behavior_eval"]);
  assert.equal(separate.includes("core_suite"), false);
});
