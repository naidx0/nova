// Each step is one actual command capture. Wall times exclude compilation.
import { execFileSync } from "node:child_process";
import assert from "node:assert/strict";

const output = execFileSync("cargo", [
  "run", "--offline", "--locked", "-p", "seq-shell", "--example", "parallax_bench",
], { cwd: new URL("../../", import.meta.url), encoding: "utf8", stdio: ["ignore", "pipe", "inherit"], windowsHide: true });

const cases = new Map();
for (const line of output.trim().split("\n")) {
  const [name, after, runs, us, correct, falseCause] = line.split(" ");
  const row = cases.get(name) ?? {};
  row[after === "true" ? "after" : "before"] = [+runs, +us, +(correct === "true"), +(falseCause === "true")];
  cases.set(name, row);
}
assert.equal(cases.size, 20);
console.log("Case | Before runs | Before us | After runs | After us");
console.log("---|---:|---:|---:|---:");
for (const [name, { before, after }] of cases) {
  console.log([name, ...before.slice(0, 2), ...after.slice(0, 2)].join(" | "));
}
for (const method of ["before", "after"]) {
  const [runs, us, correct, falseClaims] = [...cases.values()].reduce(
    (acc, row) => acc.map((v, i) => v + row[method][i]), [0, 0, 0, 0]);
  console.log(`${method}  ${runs} runs  ${us} us  ${correct}/20 correct  ${falseClaims}/20 false claims`);
  if (method === "after") {
    assert.equal(correct, 20);
    assert.equal(falseClaims, 0);
  }
}
