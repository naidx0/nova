#!/usr/bin/env node
// Dependency audits for CI (.github/workflows/ci.yml, job security): report every finding, fail only on high or critical.
// Usage: node scripts/audit-gate.mjs --cargo cargo-audit.json --npm npm-audit.json   (markdown on stdout; exit 1 on high or
// critical, 0 otherwise, 64 on a usage error). cargo audit gives a CVSS vector, scored here with the CVSS 3.1 base formula (FIRST,
// https://www.first.org/cvss/v3.1/specification-document, section 7); a finding with no v3 vector is reported as unscored, not
// failed. npm audit gives a severity; high and critical fail. Warnings (unmaintained, yanked) are reported only.
import fs from "node:fs";
import { fileURLToPath } from "node:url";

const W = {
  AV: { N: 0.85, A: 0.62, L: 0.55, P: 0.2 }, AC: { L: 0.77, H: 0.44 }, UI: { N: 0.85, R: 0.62 },
  CIA: { H: 0.56, L: 0.22, N: 0 },
};
/** CVSS 3.1 Roundup: the smallest number with one decimal that is >= x (integer arithmetic, as the specification gives it). */
const roundup = (x) => { const i = Math.round(x * 100000); return i % 10000 === 0 ? i / 100000 : (Math.floor(i / 10000) + 1) / 10; };

/** The CVSS 3.0 or 3.1 base score of a vector, or null when it is not a complete v3 vector. */
export function cvss3Score(vector) {
  const m = /^CVSS:3\.[01]\/(.+)$/.exec(String(vector ?? "").trim());
  if (!m) return null;
  const v = Object.fromEntries(m[1].split("/").map((p) => p.split(":")));
  const scope = v.S;
  if (!W.AV[v.AV] || !W.AC[v.AC] || !W.UI[v.UI] || !["U", "C"].includes(scope) || ![v.C, v.I, v.A].every((x) => x in W.CIA) || !["N", "L", "H"].includes(v.PR)) return null;
  const pr = { N: 0.85, L: scope === "C" ? 0.68 : 0.62, H: scope === "C" ? 0.5 : 0.27 }[v.PR];
  const iss = 1 - (1 - W.CIA[v.C]) * (1 - W.CIA[v.I]) * (1 - W.CIA[v.A]);
  const impact = scope === "U" ? 6.42 * iss : 7.52 * (iss - 0.029) - 3.25 * (iss - 0.02) ** 15;
  const exploit = 8.22 * W.AV[v.AV] * W.AC[v.AC] * pr * W.UI[v.UI];
  if (impact <= 0) return 0;
  return scope === "U" ? roundup(Math.min(impact + exploit, 10)) : roundup(Math.min(1.08 * (impact + exploit), 10));
}

export const severityOf = (score) => (score == null ? "unscored" : score >= 9 ? "critical" : score >= 7 ? "high" : score >= 4 ? "medium" : score > 0 ? "low" : "none");

/** cargo audit --json: [{ id, crate, version, title, score, severity }] for vulnerabilities, and warnings by kind. */
export function cargoFindings(json) {
  const vulns = (json?.vulnerabilities?.list ?? []).map((v) => {
    const score = cvss3Score(v.advisory?.cvss);
    return { id: v.advisory?.id ?? "?", crate: v.package?.name ?? v.advisory?.package ?? "?", version: v.package?.version ?? "?", title: v.advisory?.title ?? "", score, severity: severityOf(score) };
  });
  const warnings = Object.entries(json?.warnings ?? {}).flatMap(([kind, list]) => (list ?? []).map((w) => ({ kind, id: w.advisory?.id ?? "-", crate: w.package?.name ?? "?", version: w.package?.version ?? "?" })));
  return { vulns, warnings };
}

/** npm audit --json (npm 7 and later): counts by severity and the packages at high or critical. */
export function npmFindings(json) {
  const counts = json?.metadata?.vulnerabilities ?? {};
  const high = Object.entries(json?.vulnerabilities ?? {}).filter(([, v]) => ["high", "critical"].includes(v.severity)).map(([name, v]) => ({ name, severity: v.severity, range: v.range ?? "" }));
  return { counts, high };
}

/** The verdict and its markdown. `cargo` and `npm` are parsed JSON or null (not run). */
export function gate(cargo, npm) {
  const out = ["## Dependency audit", ""], c = cargo ? cargoFindings(cargo) : null, n = npm ? npmFindings(npm) : null;
  const cargoHigh = c ? c.vulns.filter((v) => ["high", "critical"].includes(v.severity)) : [];
  if (!c) out.push("- cargo audit: no report (not run)");
  else {
    out.push(`- cargo audit: ${c.vulns.length} vulnerabilities (${cargoHigh.length} high or critical), ${c.warnings.length} warnings`);
    for (const v of c.vulns) out.push(`  - ${v.id} ${v.crate} ${v.version}: ${v.title} (${v.severity}${v.score != null ? ` ${v.score}` : ", no CVSS 3 vector: reported, not failed"})`);
    for (const w of c.warnings) out.push(`  - warning (${w.kind}): ${w.crate} ${w.version} ${w.id}`);
  }
  if (!n) out.push("- npm audit --omit=dev: no report (not run)");
  else {
    out.push(`- npm audit --omit=dev: ${Object.entries(n.counts).filter(([k]) => k !== "total").map(([k, v]) => `${v} ${k}`).join(", ") || "nothing"}`);
    for (const h of n.high) out.push(`  - ${h.name}: ${h.severity} ${h.range}`);
  }
  const fail = cargoHigh.length > 0 || (n?.high.length ?? 0) > 0 || (n ? (n.counts.high ?? 0) + (n.counts.critical ?? 0) > 0 : false);
  out.push("", fail ? "**FAIL**: a high or critical finding (fix or update the dependency)." : "Pass: nothing high or critical (lower findings are reported only).");
  return { fail, markdown: out.join("\n") };
}

export function main(argv) {
  const arg = (k) => { const i = argv.indexOf(k); return i >= 0 ? argv[i + 1] : null; };
  if (!arg("--cargo") && !arg("--npm")) { console.error("usage: node scripts/audit-gate.mjs --cargo cargo-audit.json --npm npm-audit.json"); return 64; }
  const load = (f) => { if (!f) return null; try { return JSON.parse(fs.readFileSync(f, "utf8")); } catch (e) { return { unreadable: `${f}: ${e.message}` }; } };
  const c = load(arg("--cargo")), n = load(arg("--npm"));
  // An audit that did not produce JSON is not a pass: it is reported and fails, so a broken audit step cannot read as clean.
  const broken = [c, n].filter((x) => x?.unreadable).map((x) => x.unreadable);
  const r = gate(c?.unreadable ? null : c, n?.unreadable ? null : n);
  console.log(r.markdown + (broken.length ? `\n\n**FAIL**: unreadable audit output: ${broken.join("; ")}` : ""));
  return r.fail || broken.length ? 1 : 0;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) process.exit(main(process.argv.slice(2)));
