import test from "node:test";
import assert from "node:assert/strict";
import { compareFindings, main, parseMachete, parseAdvisories, run } from "./deps-check.mjs";

const machete = (text) => parseMachete(text);
const advisories = (text) => parseAdvisories(text);
const baseline = "unused w5-readcache-probe sequence_core\nadvisory RUSTSEC-2024-0370\n";

test("no findings pass", () => {
  const result = compareFindings(machete("Analyzing dependencies...\nDone!\n"), advisories("advisories: []\n"), "");
  assert.deepEqual(result.newFindings, []);
  assert.equal(result.exitCode, 0);
});

test("baseline findings pass", () => {
  const result = compareFindings(
    machete("w5-readcache-probe -- ./crates/w5-readcache-probe/Cargo.toml:\n\tsequence_core\n"),
    advisories("warning RUSTSEC-2024-0370: affected dependency\n"),
    baseline,
  );
  assert.deepEqual(result.newFindings, []);
  assert.equal(result.exitCode, 0);
});

test("new findings fail", () => {
  const result = compareFindings(
    machete("new-crate -- ./crates/new-crate/Cargo.toml:\n\tnew_dep\n"),
    advisories("warning RUSTSEC-2026-9999: affected dependency\n"),
    baseline,
  );
  assert.deepEqual(result.newFindings, ["advisory RUSTSEC-2026-9999", "unused new-crate new_dep"]);
  assert.equal(result.exitCode, 1);
});

// main() through fake tools: it reads the real scripts/deps-baseline.txt, so a stale entry there shows here.
const clean = { output: "advisories ok\n", status: 0 };
const isBridge = (args) => args.join(" ").includes("--manifest-path crates/seq-bridge/Cargo.toml");
function check(deny) {
  const errors = [];
  const logs = [];
  const original = [console.error, console.log];
  console.error = (line) => errors.push(line);
  console.log = (line) => logs.push(line);
  try {
    const exitCode = main((command, args) => (command === "cargo-machete" ? { output: "Done!\n", status: 0 } : deny(args)), ["node", "deps-check.mjs"]);
    return { exitCode, errors: errors.join("\n"), logs: logs.join("\n") };
  } finally {
    [console.error, console.log] = original;
  }
}

test("both workspaces clean exit 0", () => {
  const calls = [];
  const result = check((args) => { calls.push(isBridge(args)); return clean; });
  assert.deepEqual(calls, [false, true]);
  assert.deepEqual(result, { exitCode: 0, errors: "", logs: "" });
});

test("an advisory the old baseline listed is a finding now", () => {
  const result = check((args) => (isBridge(args) ? clean : { output: "error[vulnerability] RUSTSEC-2026-0384: tokio\n", status: 1 }));
  assert.equal(result.exitCode, 1);
  assert.match(result.errors, /advisory RUSTSEC-2026-0384/);
});

test("a bridge-only advisory is reported", () => {
  const result = check((args) => (isBridge(args) ? { output: "error[unmaintained] RUSTSEC-2026-9998: bridge dep\n", status: 1 } : clean));
  assert.equal(result.exitCode, 1);
  assert.match(result.errors, /advisory RUSTSEC-2026-9998/);
});

test("a cargo deny failure that names no advisory fails", () => {
  const result = check((args) => (isBridge(args) ? { output: "error: failed to parse deny.toml\n", status: 1 } : clean));
  assert.equal(result.exitCode, 1);
  assert.match(result.errors, /bridge workspace\) failed without naming an advisory:\nerror: failed to parse deny.toml/);
});

test("a missing cargo-deny still reads as SKIP", () => {
  const missing = run("cargo-deny-not-installed-970", []);
  assert.deepEqual(missing, { skipped: "cargo-deny-not-installed-970 is missing" });
  const result = check(() => missing);
  assert.equal(result.exitCode, 0);
  assert.match(result.logs, /SKIP: cargo-deny-not-installed-970 is missing/);
});
