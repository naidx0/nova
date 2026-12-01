const test = require("node:test");
const assert = require("node:assert/strict");
const { Warehouse } = require("./orders.js");

test("placing an order takes the lines out of stock", () => {
  const w = new Warehouse({ bolt: 10, nut: 4 });
  const order = w.placeOrder("o1", [{ sku: "bolt", qty: 3 }, { sku: "nut", qty: 4 }]);
  assert.deepEqual(order, { id: "o1", lines: [{ sku: "bolt", qty: 3 }, { sku: "nut", qty: 4 }] });
  assert.deepEqual(w.stock, { bolt: 7, nut: 0 });
  assert.deepEqual(w.orders.map((o) => o.id), ["o1"]);
});

test("an order the stock cannot cover is refused", () => {
  const w = new Warehouse({ bolt: 2 });
  assert.throws(() => w.placeOrder("o2", [{ sku: "bolt", qty: 3 }]), /insufficient stock/);
  assert.deepEqual(w.orders, []);
});
