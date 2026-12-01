const test = require("node:test");
const assert = require("node:assert/strict");
const { createOrder, apply, InvalidTransition } = require("./order.js");

const DAY = 24 * 60 * 60 * 1000;

test("the happy path", () => {
  const o = createOrder("o1");
  apply(o, "pay", 1000);
  apply(o, "ship", 2000);
  apply(o, "deliver", 3000);
  assert.equal(o.state, "delivered");
  assert.equal(o.deliveredAt, 3000);
  assert.deepEqual(o.history.map((h) => [h.event, h.from, h.to, h.at]), [["pay", "new", "paid", 1000], ["ship", "paid", "shipped", 2000], ["deliver", "shipped", "delivered", 3000]]);
});

test("cancelling a new order", () => {
  const o = apply(createOrder("o2"), "cancel", 5);
  assert.equal(o.state, "cancelled");
});

test("cancelling a paid order refunds it", () => {
  const o = apply(apply(createOrder("o3"), "pay", 1), "cancel", 2);
  assert.equal(o.state, "refunded");
});

test("an event that does not apply throws InvalidTransition and changes nothing", () => {
  const o = createOrder("o4");
  assert.throws(() => apply(o, "ship", 1), InvalidTransition);
  assert.throws(() => apply(o, "ship", 1), { message: "cannot ship from new" });
  assert.equal(o.state, "new");
  assert.deepEqual(o.history, []);
});

test("refund within the window", () => {
  const o = createOrder("o5");
  apply(o, "pay", 0); apply(o, "ship", 0); apply(o, "deliver", 10 * DAY);
  apply(o, "refund", 20 * DAY);
  assert.equal(o.state, "refunded");
});
