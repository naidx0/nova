#!/usr/bin/env node
// The newest verify report in a folder, failures first, for a CI run's summary page ($GITHUB_STEP_SUMMARY).
// Usage: node scripts/ci-summary.mjs <reports folder>   (prints markdown; exit 0 even when the report failed: the verify step
// itself carries the verdict, this only explains it). No report found: says so and exits 1.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

/** The failing steps of a report's Steps table: [{ n, step, result }]. */
export function failedSteps(md) {
  return md.split(/\r?\n/).map((l) => l.match(/^\| (\d+) \| (.+?) \| -?\d+ \| [\d.]+ s \| (FAIL[^|]*) \|/)).filter(Boolean).map((m) => ({ n: m[1], step: m[2], result: m[3].trim() }));
}

export function summary(md) {
  const head = md.split(/\r?\n/)[0] ?? "";
  const verdict = /PASS/.test(head) ? "PASS" : /FAIL/.test(head) ? "FAIL" : "unknown";
  const failed = failedSteps(md);
  const out = [`## ${head.replace(/^#\s*/, "")}`, ""];
  if (failed.length) { out.push("Failing steps (each log is in the run's verify-report artifact):", ""); for (const f of failed) out.push(`- step ${f.n} ${f.step}: ${f.result}`); out.push(""); }
  else if (verdict === "FAIL") out.push("The report failed but names no failing step: read it below.", "");
  out.push("<details><summary>The whole report</summary>", "", md, "", "</details>");
  return out.join("\n");
}

export function newest(dir) {
  if (!fs.existsSync(dir)) return null;
  const mds = fs.readdirSync(dir).filter((f) => f.endsWith(".md")).sort();
  return mds.length ? path.join(dir, mds[mds.length - 1]) : null; // report names sort by time (verify.mjs stamp)
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const f = newest(process.argv[2] ?? "");
  if (!f) { console.log(`No verify report in ${process.argv[2]}: the run stopped before verify wrote one.`); process.exit(1); }
  console.log(summary(fs.readFileSync(f, "utf8")));
}
