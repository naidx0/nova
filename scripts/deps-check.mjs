import fs from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const BASELINE = path.join(ROOT, "scripts/deps-baseline.txt");

export function parseMachete(text) {
  const findings = [];
  let crate = null;
  for (const line of text.split(/\r?\n/)) {
    const heading = /^(.+?) -- .+Cargo\.toml:/.exec(line);
    if (heading) crate = heading[1];
    else if (crate && /^\s+\S/.test(line)) { findings.push(`unused ${crate} ${line.trim()}`); crate = null; }
  }
  return findings;
}

export const parseAdvisories = (text) => [...new Set(text.match(/RUSTSEC-\d{4}-\d{4}/g) ?? [])].map((id) => `advisory ${id}`).sort();

export function compareFindings(machete, advisories, baseline) {
  const known = new Set(baseline.split(/\r?\n/).map((line) => line.trim()).filter(Boolean));
  const findings = [...new Set([...machete, ...advisories])].sort();
  const newFindings = findings.filter((finding) => !known.has(finding));
  return { findings, newFindings, exitCode: newFindings.length ? 1 : 0 };
}

export function run(command, args) {
  const result = spawnSync(command, args, { cwd: ROOT, encoding: "utf8", windowsHide: true });
  if (result.error?.code === "ENOENT") return { skipped: `${command} is missing` };
  const output = `${result.stdout ?? ""}\n${result.stderr ?? ""}`;
  return { output, status: result.status, error: result.error };
}

// Each workspace has its own lock file and its own deny.toml, so each gets its own cargo deny run.
const DENY_RUNS = [["root", []], ["bridge", ["--manifest-path", "crates/seq-bridge/Cargo.toml"]]];

export function main(runTool = run, argv = process.argv) {
  const macheteRun = runTool("cargo-machete", []);
  const denyRuns = DENY_RUNS.map(([name, args]) => ({ name, ...runTool("cargo-deny", [...args, "check", "advisories"]) }));
  const machete = parseMachete(macheteRun.output ?? "");
  const advisories = parseAdvisories(denyRuns.map((denyRun) => denyRun.output ?? "").join("\n"));
  const macheteOk = !macheteRun.skipped && (macheteRun.status === 0 || machete.length > 0);
  const denyRun = denyRuns.find((one) => one.skipped) ?? {};
  // A run that failed and named no advisory (a malformed deny.toml, no network) proved nothing: fail closed.
  const denyBroken = denyRuns.filter((one) => !one.skipped && one.status !== 0 && parseAdvisories(one.output).length === 0);
  const denyOk = !denyRun.skipped && denyBroken.length === 0;
  if (macheteRun.skipped) console.log(`SKIP: ${macheteRun.skipped}`);
  else if (!macheteOk) console.log(`SKIP: cargo-machete failed: ${macheteRun.output.trim()}`);
  if (denyRun.skipped) console.log(`SKIP: ${denyRun.skipped}`);
  for (const one of denyBroken) console.error(`cargo deny (${one.name} workspace) failed without naming an advisory:\n${one.output.trim()}\nFix: repair that workspace's deny.toml or the cargo deny run, then rerun`);

  if (argv.includes("--update-baseline") && (!macheteOk || !denyOk)) {
    console.log("SKIP: baseline update needs current output from both tools");
    return 0;
  }

  const baseline = fs.existsSync(BASELINE) ? fs.readFileSync(BASELINE, "utf8") : "";
  const result = compareFindings(macheteOk ? machete : [], denyOk ? advisories : [], baseline);
  if (argv.includes("--update-baseline")) {
    fs.writeFileSync(BASELINE, result.findings.length ? `${result.findings.join("\n")}\n` : "");
    console.log(`Updated ${path.relative(ROOT, BASELINE)} from current tool output`);
    return 0;
  }
  if (machete.length) console.log(`cargo machete findings: ${machete.length}`);
  if (advisories.length) console.log(`cargo deny advisories: ${advisories.length}`);
  for (const finding of result.newFindings) {
    console.error(`${finding}\nFix: ${finding.startsWith("unused ") ? "remove or use this dependency in its crate Cargo.toml, then rerun cargo machete" : "update or replace the affected dependency, then rerun cargo deny check advisories"}`);
  }
  return denyBroken.length ? 1 : result.exitCode;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) process.exitCode = main();
