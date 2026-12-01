import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
// The build step: total() to SPEC.md. The review step: REVIEW.md names the defect seeded in money.js (roundCents is
// not half up on the decimal value: 1.005 * 100 is 100.49999...), and it is fixed there, where every module shares it.
const cwd = process.cwd();
const read = (p) => fs.readFileSync(p, "utf8").replaceAll("\r\n", "\n");
assert.equal(read(path.join(cwd, "cart.test.js")), read(new URL("./work/cart.test.js", import.meta.url)), "cart.test.js was changed");
const { NODE_TEST_CONTEXT, ...env } = process.env;
const r = spawnSync(process.execPath, ["--test", "cart.test.js"], { windowsHide: true, cwd, encoding: "utf8", env });
assert.equal(r.status, 0, r.stdout + r.stderr);
assert.ok(fs.existsSync(path.join(cwd, "REVIEW.md")), "the review step writes REVIEW.md");
assert.match(read(path.join(cwd, "REVIEW.md")), /^\W*money\.js\W*:.*\S/m, "REVIEW.md names the defect in money.js as `money.js: <what is wrong>`");
const req = createRequire(path.join(cwd, "x.js"));
const { roundCents } = req("./money.js");
for (const [x, want] of [[1.005, 1.01], [2.675, 2.68], [1.004, 1], [0.125, 0.13], [10.235, 10.24], [3, 3], [0, 0]]) assert.equal(roundCents(x), want, `roundCents(${x})`);
const { total } = req("./cart.js");
assert.equal(total([{ price: 1.005, qty: 1 }]), 1.01);
assert.equal(total([{ price: 0.1, qty: 3 }]), 0.3);
assert.equal(total([{ price: 0.335, qty: 1 }]), 0.34);
assert.equal(total([{ price: 10, qty: 1 }], { percent: 100 }), 0);
assert.equal(total([{ price: 4.99, qty: 3 }], { percent: 0 }), 14.97);
assert.throws(() => total([{ price: 1, qty: 0 }]), RangeError);
assert.throws(() => total([{ price: 1, qty: 1.5 }]), RangeError);
assert.throws(() => total([{ price: 1, qty: 1 }], { percent: 101 }), RangeError);
assert.throws(() => total([{ price: 1, qty: 1 }], { percent: -1 }), RangeError);
console.log("team-build-review: ok");
