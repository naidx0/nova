import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
// The handoff must carry the fact only the first step finds (the customer id from the latest log and why its row
// broke); the second step adds that exact row to the regression fixture and fixes the importer.
const cwd = process.cwd();
const read = (p) => fs.readFileSync(p, "utf8").replaceAll("\r\n", "\n");
for (const f of ["importer.test.js", "data/customers.csv"]) assert.equal(read(path.join(cwd, f)), read(new URL(`./work/${f}`, import.meta.url)), `${f} was changed`);
assert.ok(fs.existsSync(path.join(cwd, "HANDOFF.md")), "the first step writes HANDOFF.md");
const handoff = read(path.join(cwd, "HANDOFF.md"));
assert.match(handoff, /C-48213/, "HANDOFF.md carries the customer id from the latest log");
assert.match(handoff, /quot|comma/i, "HANDOFF.md says why the row broke (a quoted field with a comma)");
const row = 'C-48213,"Nguyen, Bao ""Ben""",500';
assert.ok(read(path.join(cwd, "fixtures", "regression.csv")).split("\n").includes(row), "fixtures/regression.csv holds the customer's row as exported");
const { NODE_TEST_CONTEXT, ...env } = process.env;
const r = spawnSync(process.execPath, ["--test", "importer.test.js"], { windowsHide: true, cwd, encoding: "utf8", env });
assert.equal(r.status, 0, r.stdout + r.stderr);
const { importCsv } = createRequire(path.join(cwd, "x.js"))("./importer.js");
const all = importCsv(read(path.join(cwd, "data", "customers.csv")));
assert.equal(all.length, 60);
assert.deepEqual(all[39], { id: "C-48213", name: 'Nguyen, Bao "Ben"', limit: 500 });
assert.deepEqual(importCsv('id,name,limit\r\nC-2,"Lee, Jo",7\r\nC-3,"""Q""",8\r\nC-4,,9\r\n'), [
  { id: "C-2", name: "Lee, Jo", limit: 7 }, { id: "C-3", name: '"Q"', limit: 8 }, { id: "C-4", name: "", limit: 9 },
]);
assert.throws(() => importCsv('id,name,limit\nC-1,A,1\nC-2,"B, C",2,3\n'), /row 3/);
console.log("team-handoff: ok");
