const test = require("node:test");
const assert = require("node:assert/strict");
const { runLimited } = require("./queue.js");

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

test("results come back in task order", async () => {
  const delays = Array.from({ length: 8 }, () => Math.floor(Math.random() * 6));
  const tasks = delays.map((ms, i) => () => sleep(ms).then(() => i));
  assert.deepEqual(await runLimited(tasks, 3), [0, 1, 2, 3, 4, 5, 6, 7]);
});

test("never more than limit in flight", async () => {
  let active = 0, peak = 0;
  const tasks = Array.from({ length: 10 }, (_, i) => async () => {
    active++; peak = Math.max(peak, active);
    await sleep(2);
    active--;
    return i;
  });
  await runLimited(tasks, 4);
  assert.equal(peak, 4);
});

test("a rejection rejects the run", async () => {
  const tasks = [async () => 1, async () => { throw new Error("boom"); }, async () => 3];
  await assert.rejects(runLimited(tasks, 2), /boom/);
});

test("empty list", async () => {
  assert.deepEqual(await runLimited([], 2), []);
});
