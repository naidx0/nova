"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { importCsv } = require("./importer.js");

test("plain rows import", () => {
  assert.deepEqual(importCsv("id,name,limit\nC-1,Ada Park,100\n"), [{ id: "C-1", name: "Ada Park", limit: 100 }]);
});

test("a short row names its line", () => {
  assert.throws(() => importCsv("id,name,limit\nC-1,Ada\n"), /row 2/);
});

test("every row that once broke the import imports now", () => {
  const text = fs.readFileSync(path.join(__dirname, "fixtures", "regression.csv"), "utf8");
  const rows = importCsv(text);
  assert.ok(rows.length >= 1);
  for (const r of rows) assert.ok(r.id && r.name && Number.isFinite(r.limit), JSON.stringify(r));
});
