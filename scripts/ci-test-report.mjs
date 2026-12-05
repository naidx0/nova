#!/usr/bin/env node
// CI only: the failed tests of a nextest JUnit report (target/nextest/ci/junit.xml), as one GitHub annotation per failure
// (`gh run view <id>` lists them by name) and a table on the run's summary page with the command that reruns each.
// Usage: node scripts/ci-test-report.mjs <junit.xml> [--root native]   (exit 0: the test step carries the verdict; a
// missing report prints a note, since a build that failed before the tests ran writes none; --root is the workspace
// folder the panics' paths are relative to)
import fs from "node:fs";
import { fileURLToPath } from "node:url";

const decode = (s) => s.replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&quot;/g, '"').replace(/&apos;/g, "'").replace(/&amp;/g, "&");
const attr = (tag, name) => { const m = new RegExp(`\\b${name}="([^"]*)"`).exec(tag); return m ? decode(m[1]) : null; };

/** The failed tests: { binary, name, why, at }. `why` is the panic's message line, or the failure's own message; `at`
 *  the panic's file:line:col. A flaky retry that passed is not a failure. */
export function failures(xml) {
  const out = [];
  for (const suite of xml.matchAll(/<testsuite\b([^>]*)>([\s\S]*?)<\/testsuite>/g)) {
    const binary = attr(suite[1], "name");
    for (const tc of suite[2].matchAll(/<testcase\b([^>]*?)(?:\/>|>([\s\S]*?)<\/testcase>)/g)) {
      const f = /<failure\b([^>]*?)(?:\/>|>([\s\S]*?)<\/failure>)/.exec(tc[2] ?? "");
      if (!f) continue;
      const text = decode(f[2] ?? "");
      const lines = text.split("\n");
      const p = lines.findIndex((l) => /panicked at /.test(l));
      const at = p >= 0 ? (/panicked at (\S+?):?$/.exec(lines[p].trim())?.[1] ?? null) : null;
      const why = (p >= 0 && lines[p + 1]?.trim()) || attr(f[1], "message") || "failed";
      out.push({ binary, name: attr(tc[1], "name"), why, at });
    }
  }
  return out;
}

const esc = (s) => s.replace(/%/g, "%25").replace(/\r/g, "%0D").replace(/\n/g, "%0A");

/** The annotations and the summary markdown for a report; both empty when nothing failed. */
export function report(xml, { root = "" } = {}) {
  const fs_ = failures(xml);
  if (!fs_.length) return { annotations: [], summary: "" };
  const annotations = fs_.map((f) => {
    const loc = f.at && /^(.+?):(\d+)(?::\d+)?$/.exec(f.at);
    // A panic names its file from the workspace root: the repository's for root crates, native/ for the app's.
    const file = loc && [root, loc[1].replace(/\\/g, "/")].filter(Boolean).join("/");
    const props = loc ? ` file=${file},line=${loc[2]}` : "";
    return `::error${props}::${esc(`FAIL ${f.binary} ${f.name}: ${f.why.split("\n")[0]}`)}`;
  });
  const rows = fs_.map((f) => `| \`${f.binary}\` | \`${f.name}\` | ${f.why.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/\|/g, "\\|")} |`);
  const rerun = fs_.map((f) => `cargo nextest run -p ${f.binary.split("::")[0]} -E 'test(=${f.name})'`);
  const summary = [`### ${fs_.length} test${fs_.length === 1 ? "" : "s"} failed`, "", "| Binary | Test | Why |", "|---|---|---|", ...rows, "", "Rerun one (native tests add `--manifest-path native/Cargo.toml`):", "", "```", ...rerun, "```", ""].join("\n");
  return { annotations, summary };
}

if (process.argv[1] && fs.realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const file = process.argv[2];
  if (!file) { console.error("usage: node scripts/ci-test-report.mjs <junit.xml>"); process.exit(64); }
  if (!fs.existsSync(file)) { console.log(`no test report at ${file}: the tests did not run`); process.exit(0); }
  const at = process.argv.indexOf("--root");
  const r = report(fs.readFileSync(file, "utf8"), { root: at > 0 ? process.argv[at + 1] : "" });
  for (const a of r.annotations.slice(0, 50)) console.log(a);
  if (r.summary && process.env.GITHUB_STEP_SUMMARY) fs.appendFileSync(process.env.GITHUB_STEP_SUMMARY, r.summary + "\n");
}
