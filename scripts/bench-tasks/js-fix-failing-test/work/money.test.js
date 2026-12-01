const test = require("node:test");
const assert = require("node:assert/strict");
const { add, format } = require("./money.js");

test("add sums cents", () => {
  assert.equal(add(150, 250), 400);
  assert.equal(add(0, 5), 5);
});

test("format prints dollars and cents", () => {
  assert.equal(format(400), "$4.00");
  assert.equal(format(-5), "-$0.05");
});
