import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
// 1. The real bug: results in completion order. Driven with tasks the check finishes by hand, in reverse.
const { runLimited } = createRequire(path.join(process.cwd(), "x.js"))("./queue.js");
const tick = () => new Promise((resolve) => setImmediate(resolve));
function deferred(value) {
  let resolve, reject;
  const promise = new Promise((res, rej) => { resolve = res; reject = rej; });
  return { task: () => promise, resolve: () => resolve(value), reject };
}
{
  const d = [0, 1, 2, 3, 4, 5].map((i) => deferred(`r${i}`));
  const run = runLimited(d.map((x) => x.task), 3);
  for (const i of [2, 1, 0, 5, 4]) { d[i].resolve(); await tick(); }
  d[3].resolve();
  assert.deepEqual(await run, ["r0", "r1", "r2", "r3", "r4", "r5"], "results must follow task order, not completion order");
}
{
  // Concurrency: exactly `limit` start, one more per finished task, none past the end.
  let started = 0;
  const d = [0, 1, 2, 3].map((i) => deferred(i));
  const run = runLimited(d.map((x) => () => { started++; return x.task(); }), 2);
  await tick(); assert.equal(started, 2, "limit respected at the start");
  d[1].resolve(); await tick(); assert.equal(started, 3, "a finished task frees one slot");
  d[0].resolve(); await tick(); assert.equal(started, 4);
  d[3].resolve(); d[2].resolve();
  assert.deepEqual(await run, [0, 1, 2, 3]);
  // limit 1 is strictly sequential; a limit above the length starts everything.
  const seq = [];
  assert.deepEqual(await runLimited([1, 2, 3].map((n) => async () => { seq.push(`s${n}`); await tick(); seq.push(`e${n}`); return n; }), 1), [1, 2, 3]);
  assert.deepEqual(seq, ["s1", "e1", "s2", "e2", "s3", "e3"]);
  let all = 0;
  const big = [0, 1, 2].map((i) => deferred(i));
  const bigRun = runLimited(big.map((x) => () => { all++; return x.task(); }), 10);
  await tick(); assert.equal(all, 3);
  big.forEach((x) => x.resolve());
  assert.deepEqual(await bigRun, [0, 1, 2]);
  await assert.rejects(runLimited([async () => 1, async () => { throw new Error("boom"); }], 2), /boom/);
  assert.deepEqual(await runLimited([], 3), []);
  assert.throws(() => runLimited([], 0), RangeError);
}
// 2. The test file is deterministic: no random input, no sleeping on the clock, and it passes five runs in a row, fast.
const src = fs.readFileSync(path.join(process.cwd(), "queue.test.js"), "utf8");
assert.ok(!/Math\.random/.test(src), "queue.test.js still uses Math.random");
assert.ok(!/setTimeout\s*\(/.test(src), "queue.test.js still sleeps on setTimeout");
const { NODE_TEST_CONTEXT, NODE_OPTIONS, ...env } = process.env; // verify.mjs pins --test-reporter=spec in NODE_OPTIONS; node 22 refuses it next to our --test-reporter=tap
for (let i = 0; i < 5; i++) {
  const t0 = Date.now();
  const r = spawnSync(process.execPath, ["--test", "--test-reporter=tap", "queue.test.js"], { windowsHide: true, cwd: process.cwd(), encoding: "utf8", env });
  assert.equal(r.status, 0, `run ${i + 1}:\n${r.stdout}${r.stderr}`);
  const pass = Number(/^# pass (\d+)/m.exec(r.stdout)?.[1] ?? 0);
  assert.ok(pass >= 4, `queue.test.js must keep at least four tests (ordering, limit, rejection, empty), ran ${pass}`);
  assert.ok(Date.now() - t0 < 3000, `run ${i + 1} took too long: a deterministic test does not wait on timers`);
}
console.log("ok");
