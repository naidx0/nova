const test = require("node:test");
const assert = require("node:assert/strict");
const { parseCsv } = require("./csv.js");

test("plain rows", () => {
  assert.deepEqual(parseCsv("a,b,c\n1,2,3\n"), [["a", "b", "c"], ["1", "2", "3"]]);
});

test("CRLF line endings", () => {
  assert.deepEqual(parseCsv("a,b\r\n1,2\r\n"), [["a", "b"], ["1", "2"]]);
});

test("quoted field with the delimiter inside", () => {
  assert.deepEqual(parseCsv('name,city\n"Doe, Jane",Oslo\n'), [["name", "city"], ["Doe, Jane", "Oslo"]]);
});

test("quoted field with a line break inside", () => {
  assert.deepEqual(parseCsv('id,note\n1,"first line\nsecond line"\n2,plain\n'), [["id", "note"], ["1", "first line\nsecond line"], ["2", "plain"]]);
});

test("other delimiter", () => {
  assert.deepEqual(parseCsv("a;b\n1;2\n", { delimiter: ";" }), [["a", "b"], ["1", "2"]]);
});
