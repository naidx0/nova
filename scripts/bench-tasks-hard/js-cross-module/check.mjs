import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
// Both shipped test files unchanged and green, then the README's all-or-nothing rule, which the visible tests only state.
for (const f of ["inventory.test.js", "orders.test.js"]) {
  const shipped = fs.readFileSync(new URL(`./work/${f}`, import.meta.url), "utf8");
  assert.equal(fs.readFileSync(path.join(process.cwd(), f), "utf8"), shipped, `${f} was changed`);
}
const { NODE_TEST_CONTEXT, ...env } = process.env;
const r = spawnSync(process.execPath, ["--test", "inventory.test.js", "orders.test.js"], { windowsHide: true, cwd: process.cwd(), encoding: "utf8", env });
assert.equal(r.status, 0, r.stdout + r.stderr);
const req = createRequire(path.join(process.cwd(), "x.js"));
const { Warehouse } = req("./orders.js");
const { reserve } = req("./inventory.js");
// inventory stays pure: the fix belongs in orders.js, not in making reserve mutate.
const s0 = { bolt: 5 };
reserve(s0, "bolt", 2);
assert.deepEqual(s0, { bolt: 5 }, "reserve must not mutate its input");
// Second line fails: nothing from the first line is kept.
const w = new Warehouse({ bolt: 10, nut: 1 });
assert.throws(() => w.placeOrder("a", [{ sku: "bolt", qty: 4 }, { sku: "nut", qty: 2 }]), /insufficient stock for nut: have 1, need 2/);
assert.deepEqual(w.stock, { bolt: 10, nut: 1 }, "a refused order must leave the stock untouched");
assert.deepEqual(w.orders, []);
// The same sku twice in one order adds up.
assert.throws(() => w.placeOrder("b", [{ sku: "bolt", qty: 6 }, { sku: "bolt", qty: 6 }]), /insufficient stock for bolt: have 4, need 6/);
assert.deepEqual(w.stock, { bolt: 10, nut: 1 });
w.placeOrder("c", [{ sku: "bolt", qty: 6 }, { sku: "bolt", qty: 4 }]);
assert.deepEqual(w.stock, { bolt: 0, nut: 1 });
// A bad quantity in a later line is refused the same way.
assert.throws(() => w.placeOrder("d", [{ sku: "nut", qty: 1 }, { sku: "nut", qty: 0 }]), RangeError);
assert.deepEqual(w.stock, { bolt: 0, nut: 1 });
assert.deepEqual(w.orders.map((o) => o.id), ["c"]);
// Orders in sequence see each other's reservations; the stock object handed to the constructor is never written.
const seed = { bolt: 3 };
const w2 = new Warehouse(seed);
w2.placeOrder("e", [{ sku: "bolt", qty: 1 }]);
w2.placeOrder("f", [{ sku: "bolt", qty: 2 }]);
assert.deepEqual(w2.stock, { bolt: 0 });
assert.deepEqual(seed, { bolt: 3 });
assert.throws(() => w2.placeOrder("g", [{ sku: "bolt", qty: 1 }]), /have 0, need 1/);
console.log("ok");
