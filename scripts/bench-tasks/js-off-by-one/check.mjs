import assert from "node:assert/strict";
import { createRequire } from "node:module";
import path from "node:path";
const { range } = createRequire(path.join(process.cwd(), "x.js"))("./range.js");
assert.deepEqual(range(3, 5), [3, 4, 5]);
assert.deepEqual(range(0, 0), [0]);
assert.deepEqual(range(-2, 1), [-2, -1, 0, 1]);
assert.deepEqual(range(2, 1), []);
console.log("ok");
