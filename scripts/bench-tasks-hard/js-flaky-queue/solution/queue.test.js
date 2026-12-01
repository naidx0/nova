const test = require("node:test");
const assert = require("node:assert/strict");
const { runLimited } = require("./queue.js");

/** A task whose completion the test controls. */
function deferred(value) {
  let resolve, reject;
  const promise = new Promise((res, rej) => { resolve = res; reject = rej; });
  return { task: () => promise, resolve: () => resolve(value), reject };
}
const tick = () => new Promise((resolve) => setImmediate(resolve));

test("results come back in task order even when later tasks finish first", async () => {
  const d = [0, 1, 2, 3, 4].map((i) => deferred(i));
  const run = runLimited(d.map((x) => x.task), 3);
  d[2].resolve(); await tick();
  d[0].resolve(); await tick();
  d[4].resolve(); await tick();
  d[1].resolve(); await tick();
  d[3].resolve();
  assert.deepEqual(await run, [0, 1, 2, 3, 4]);
});

test("never more than limit in flight, and a finished task frees a slot", async () => {
  let started = 0;
  const d = [0, 1, 2, 3, 4].map((i) => { const x = deferred(i); const task = x.task; x.task = () => { started++; return task(); }; return x; });
  const run = runLimited(d.map((x) => x.task), 2);
  await tick();
  assert.equal(started, 2);
  d[1].resolve(); await tick();
  assert.equal(started, 3);
  d[0].resolve(); d[2].resolve(); await tick();
  assert.equal(started, 5);
  d[3].resolve(); d[4].resolve();
  assert.deepEqual(await run, [0, 1, 2, 3, 4]);
});

test("a rejection rejects the run", async () => {
  const tasks = [async () => 1, async () => { throw new Error("boom"); }, async () => 3];
  await assert.rejects(runLimited(tasks, 2), /boom/);
});

test("empty list", async () => {
  assert.deepEqual(await runLimited([], 2), []);
});
