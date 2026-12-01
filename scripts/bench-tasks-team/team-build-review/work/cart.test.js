"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { total } = require("./cart.js");

test("sums price times quantity", () => {
  assert.equal(total([{ price: 2.5, qty: 2 }, { price: 1, qty: 3 }]), 8);
});

test("an empty basket totals 0", () => {
  assert.equal(total([]), 0);
});

test("a coupon takes its percentage off", () => {
  assert.equal(total([{ price: 20, qty: 1 }], { percent: 25 }), 15);
});
