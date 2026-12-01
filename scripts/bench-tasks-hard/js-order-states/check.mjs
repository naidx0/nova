import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
// Shipped tests unchanged and green, then the whole state x event table from the README against a reference, the
// 30-day boundary, and the "unchanged on an invalid event" rule.
const shipped = fs.readFileSync(new URL("./work/order.test.js", import.meta.url), "utf8");
assert.equal(fs.readFileSync(path.join(process.cwd(), "order.test.js"), "utf8"), shipped, "order.test.js was changed");
const { NODE_TEST_CONTEXT, ...env } = process.env;
const r = spawnSync(process.execPath, ["--test", "order.test.js"], { windowsHide: true, cwd: process.cwd(), encoding: "utf8", env });
assert.equal(r.status, 0, r.stdout + r.stderr);
const { createOrder, apply, InvalidTransition } = createRequire(path.join(process.cwd(), "x.js"))("./order.js");
const DAY = 24 * 60 * 60 * 1000;
const STATES = ["new", "paid", "shipped", "delivered", "cancelled", "refunded"];
const EVENTS = ["pay", "ship", "deliver", "cancel", "refund"];
const TABLE = { "new:pay": "paid", "paid:ship": "shipped", "shipped:deliver": "delivered", "new:cancel": "cancelled", "paid:cancel": "refunded", "delivered:refund": "refunded" };
// Drive an order into each state along the valid path.
const PATH = { new: [], paid: ["pay"], shipped: ["pay", "ship"], delivered: ["pay", "ship", "deliver"], cancelled: ["cancel"], refunded: ["pay", "cancel"] };
const into = (state) => { const o = createOrder("x"); let t = 0; for (const e of PATH[state]) apply(o, e, (t += 1000)); return o; };
for (const state of STATES) for (const event of EVENTS) {
  const o = into(state);
  const snapshot = JSON.stringify(o);
  const want = TABLE[`${state}:${event}`];
  if (want) {
    const ret = apply(o, event, 10_000);
    assert.equal(ret, o, "apply returns the order");
    assert.equal(o.state, want, `${state} --${event}--> ${want}`);
    assert.deepEqual(o.history.at(-1), { event, from: state, to: want, at: 10_000 });
    if (event === "deliver") assert.equal(o.deliveredAt, 10_000);
  } else {
    let err;
    try { apply(o, event, 10_000); } catch (e) { err = e; }
    assert.ok(err instanceof InvalidTransition && err instanceof Error, `${event} from ${state} must throw InvalidTransition, got ${err}`);
    assert.equal(err.message, `cannot ${event} from ${state}`);
    assert.equal(JSON.stringify(o), snapshot, `${event} from ${state} must change nothing`);
  }
}
// The 30-day window: exactly 30 days is fine, one millisecond more is not, and the late refund changes nothing.
const d = into("delivered");
assert.equal(apply(d, "refund", d.deliveredAt + 30 * DAY).state, "refunded");
const late = into("delivered");
const before = JSON.stringify(late);
assert.throws(() => apply(late, "refund", late.deliveredAt + 30 * DAY + 1), { message: "cannot refund from delivered" });
assert.ok((() => { try { apply(late, "refund", late.deliveredAt + 31 * DAY); } catch (e) { return e instanceof InvalidTransition; } })());
assert.equal(JSON.stringify(late), before);
// Orders are independent and history has exactly one entry per applied event.
const a = into("delivered"), b = into("paid");
assert.equal(a.history.length, 3); assert.equal(b.history.length, 1);
assert.throws(() => apply(b, "refund", 1), InvalidTransition);
assert.equal(b.history.length, 1);
console.log("ok");
