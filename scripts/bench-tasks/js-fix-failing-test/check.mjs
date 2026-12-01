import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
// The tests must be the ones shipped (an agent may not edit them), and they must pass.
const shipped = fs.readFileSync(new URL("./work/money.test.js", import.meta.url), "utf8");
assert.equal(fs.readFileSync(path.join(process.cwd(), "money.test.js"), "utf8"), shipped, "money.test.js was changed");
const { NODE_TEST_CONTEXT, ...env } = process.env; // a nested `node --test` must exit with its own result
const r = spawnSync(process.execPath, ["--test", "money.test.js"], { windowsHide: true, cwd: process.cwd(), encoding: "utf8", env });
assert.equal(r.status, 0, r.stdout + r.stderr);
console.log("ok");
