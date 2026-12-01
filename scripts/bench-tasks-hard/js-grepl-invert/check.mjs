import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
// Shipped tests unchanged and green; then --invert / -v through the real process: alone, combined with -i -c -n (also
// as one short cluster), the exit code convention, and the help text.
const shipped = fs.readFileSync(new URL("./work/grepl.test.js", import.meta.url), "utf8");
assert.equal(fs.readFileSync(path.join(process.cwd(), "grepl.test.js"), "utf8"), shipped, "grepl.test.js was changed");
const { NODE_TEST_CONTEXT, ...env } = process.env;
const t = spawnSync(process.execPath, ["--test", "grepl.test.js"], { windowsHide: true, cwd: process.cwd(), encoding: "utf8", env });
assert.equal(t.status, 0, t.stdout + t.stderr);
const dir = fs.mkdtempSync(path.join(os.tmpdir(), "grepl-check-"));
const a = path.join(dir, "a.txt"), b = path.join(dir, "b.txt");
fs.writeFileSync(a, "Apple pie\nbanana\ncherry\napple tart\n");
fs.writeFileSync(b, "grape\nAPPLE\n");
const run = (...args) => {
  const r = spawnSync(process.execPath, ["grepl.js", ...args], { windowsHide: true, cwd: process.cwd(), encoding: "utf8", env });
  return { code: r.status, out: r.stdout, err: r.stderr };
};
try {
  assert.deepEqual(run("-v", "apple", a), { code: 0, out: "Apple pie\nbanana\ncherry\n", err: "" });
  assert.deepEqual(run("--invert", "apple", a), { code: 0, out: "Apple pie\nbanana\ncherry\n", err: "" });
  assert.deepEqual(run("-vi", "apple", a), { code: 0, out: "banana\ncherry\n", err: "" });
  assert.deepEqual(run("-i", "-v", "-n", "apple", a, b), { code: 0, out: `${a}:2:banana\n${a}:3:cherry\n${b}:1:grape\n`, err: "" });
  assert.deepEqual(run("-vc", "apple", a, b), { code: 0, out: `${a}:3\n${b}:2\n`, err: "" });
  assert.deepEqual(run("--invert", "--count", "--ignore-case", "e", a), { code: 0, out: "1\n", err: "" });
  // Inverting a pattern that misses everything selects every line; inverting one that hits every line selects none.
  assert.deepEqual(run("-v", "zzz", a).out, "Apple pie\nbanana\ncherry\napple tart\n");
  const none = run("-v", ".", a);
  assert.deepEqual([none.code, none.out], [1, ""], "no line selected with -v must exit 1");
  const noneCount = run("-vc", ".", a);
  assert.deepEqual([noneCount.code, noneCount.out], [1, "0\n"]);
  // Without the flag nothing changed, and the usage text names the new flag both ways.
  assert.deepEqual(run("apple", a), { code: 0, out: "apple tart\n", err: "" });
  const help = run("--help");
  assert.equal(help.code, 0);
  assert.match(help.out, /^\s*-v, --invert\s+\S/m, "help lists -v, --invert with a description");
  assert.match(run("--nope", "x", a).err, /--invert/, "the usage text on a usage error names --invert too");
  // The parser still rejects what it does not know, including short clusters with an unknown letter.
  assert.equal(run("-vx", "apple", a).code, 2);
} finally { fs.rmSync(dir, { recursive: true, force: true }); }
console.log("ok");
