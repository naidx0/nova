const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { main } = require("./grepl.js");
const { parseArgs, UsageError } = require("./args.js");

function run(argv) {
  let out = "", err = "";
  const code = main(argv, (s) => { out += s; }, (s) => { err += s; });
  return { code, out, err };
}
const dir = fs.mkdtempSync(path.join(os.tmpdir(), "grepl-"));
const a = path.join(dir, "a.txt"), b = path.join(dir, "b.txt");
fs.writeFileSync(a, "Apple pie\nbanana\ncherry\napple tart\n");
fs.writeFileSync(b, "grape\nAPPLE\n");

test("prints matching lines, exit 0", () => {
  assert.deepEqual(run(["apple", a]), { code: 0, out: "apple tart\n", err: "" });
});

test("-i ignores case, -n numbers lines, two files get a prefix", () => {
  assert.equal(run(["-in", "apple", a, b]).out, `${a}:1:Apple pie\n${a}:4:apple tart\n${b}:2:APPLE\n`);
});

test("-c counts per file", () => {
  assert.equal(run(["-c", "an", a]).out, "1\n");
  assert.equal(run(["--count", "--ignore-case", "apple", a, b]).out, `${a}:2\n${b}:1\n`);
});

test("exit 1 when nothing matches, 2 on usage errors", () => {
  assert.equal(run(["zzz", a]).code, 1);
  assert.equal(run(["--bogus", "x", a]).code, 2);
  assert.equal(run(["x"]).code, 2);
  assert.equal(run(["x", path.join(dir, "missing.txt")]).code, 2);
  assert.throws(() => parseArgs(["-q", "x", a]), UsageError);
});

test("--help prints usage and exits 0", () => {
  const r = run(["--help"]);
  assert.equal(r.code, 0);
  assert.match(r.out, /^usage: grepl/);
  assert.match(r.out, /--ignore-case/);
});
