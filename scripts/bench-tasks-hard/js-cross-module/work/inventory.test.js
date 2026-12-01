const test = require("node:test");
const assert = require("node:assert/strict");
const { reserve, release, available } = require("./inventory.js");

test("reserve returns a new stock and leaves the old one alone", () => {
  const before = { bolt: 10 };
  const after = reserve(before, "bolt", 3);
  assert.deepEqual(after, { bolt: 7 });
  assert.deepEqual(before, { bolt: 10 });
  assert.notEqual(after, before);
});

test("reserve refuses more than is there", () => {
  assert.throws(() => reserve({ bolt: 2 }, "bolt", 3), /insufficient stock for bolt: have 2, need 3/);
  assert.throws(() => reserve({}, "nut", 1), /insufficient stock for nut: have 0, need 1/);
  assert.throws(() => reserve({ bolt: 2 }, "bolt", 0), RangeError);
});

test("release adds back without mutating", () => {
  const before = { bolt: 1 };
  assert.deepEqual(release(before, "bolt", 2), { bolt: 3 });
  assert.deepEqual(release(before, "nut", 2), { bolt: 1, nut: 2 });
  assert.deepEqual(before, { bolt: 1 });
  assert.equal(available(before, "bolt"), 1);
  assert.equal(available(before, "nut"), 0);
});
