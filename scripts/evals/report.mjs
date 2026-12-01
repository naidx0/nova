#!/usr/bin/env node
// evals report: runs Nova's eval tests locally (no GitHub Actions) and writes one report of what they measure, with the
// weak spots named. Nothing here calls a model.
//   memory recall   crates/core/tests/memory_recall_eval.rs   strata: literal, paraphrase, updates, abstention, composition, scale, scope
//   brain recall    crates/core/tests/brain_recall_eval.rs    the person's own words: authorship, corrections, secrets, projects
//   memory layer    crates/core/tests/memory_layer_bench.rs   bytes a turn is given, MRR on the fixture queries
//   behaviour       crates/seq-mcp/tests/behavior_eval.rs     the scorer can tell a good agent from four planted bad ones
// Usage: node scripts/evals/report.mjs [--out docs/EVALS.md] [--json FILE] [--from-logs DIR]
//   --from-logs reads <name>.log files written by an earlier run instead of running cargo (fast, for the report only).
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");

export const SUITES = [
  { name: "memory_recall", pkg: "sequence-core", test: "memory_recall_eval", bin: "core_suite" },
  { name: "brain_recall", pkg: "sequence-core", test: "brain_recall_eval", bin: "core_suite" },
  { name: "memory_layer", pkg: "sequence-core", test: "memory_layer_bench", bin: "core_suite" },
  { name: "behaviour", pkg: "seq-mcp", test: "behavior_eval", bin: "mcp_suite" },
];

export function cargoArgs(s) {
  const args = ["test", "-q", "--release", "-p", s.pkg, "--test", s.bin ?? s.test];
  if (s.bin) args.push(`${s.test}::`);
  return [...args, "--", "--nocapture", "--test-threads", "1"];
}

const frac = (s) => {
  const m = /(\d+)\s*\/\s*(\d+)/.exec(s ?? "");
  return m ? { k: Number(m[1]), n: Number(m[2]) } : null;
};

/** The stratum rows of memory_recall_eval's tables, one per name (the last print wins). */
export function strata(log) {
  const rows = new Map();
  for (const line of log.split("\n")) {
    const c = line.replace(/^\.+/, "").split("|").map((s) => s.trim());
    if (c.length < 9 || !c[2] || !/^\d+$/.test(c[2])) continue;
    rows.set(c[1], { name: c[1], n: Number(c[2]), hit: frac(c[3]), ranked: frac(c[4]), mrr: Number(c[5]), median_ms: Number(c[6]), max_ms: Number(c[7]), note: c[8] });
  }
  return [...rows.values()];
}

/** Scope leak counts ("<engine> / scope: ... leaks N"). */
export function leaks(log) {
  return [...log.matchAll(/^\.*(.+?) \/ scope: (.*?), leaks (\d+)/gm)].map((m) => ({ engine: m[1], detail: m[2], leaks: Number(m[3]) }));
}

/** Abstention: how many plain and trap queries (no note answers them) still got a note ranked in. */
export function abstention(log) {
  return [...log.matchAll(/^\.*(.+?) \/ abstention detail: a note was ranked in for (\d+) of (\d+) plain and (\d+) of (\d+) trap/gm)].map((m) => ({
    engine: m[1], plain: { k: Number(m[2]), n: Number(m[3]) }, trap: { k: Number(m[4]), n: Number(m[5]) },
  }));
}

/** What to look at: a non-control stratum that missed a relevant note or ranks it low, any leak, any trap answered. */
export function weakSpots({ rows, scope, abst }) {
  const out = [];
  for (const r of rows) {
    if (/control|abstention/.test(r.name)) continue;
    if (r.hit && r.hit.k < r.hit.n) out.push(`${r.name}: hit ${r.hit.k}/${r.hit.n}`);
    else if (r.mrr < 0.8) out.push(`${r.name}: MRR ${r.mrr.toFixed(3)}`);
  }
  for (const s of scope) if (s.leaks > 0) out.push(`${s.engine}: ${s.leaks} scope leak(s)`);
  for (const a of abst) if (a.trap.k > 0) out.push(`${a.engine} / abstention: a note ranked in for ${a.trap.k}/${a.trap.n} trap queries`);
  return out;
}

function runSuite(s, logs) {
  if (logs) return { log: fs.readFileSync(path.join(logs, `${s.name}.log`), "utf8"), status: 0, secs: 0 };
  const t = Date.now();
  const r = spawnSync("cargo", cargoArgs(s), { cwd: ROOT, encoding: "utf8", maxBuffer: 64 << 20, windowsHide: true });
  return { log: `${r.stdout}\n${r.stderr}`, status: r.status, secs: Math.round((Date.now() - t) / 1000) };
}

/** The write-ups of real-model evals in docs/evals (the rules eval and the ones after it), newest first. */
export const agentEvals = () => {
  const dir = path.join(ROOT, "docs", "evals");
  return fs.existsSync(dir) ? fs.readdirSync(dir).filter((f) => f.endsWith(".md")).sort().reverse() : [];
};

export function render(res, at, commit) {
  const rows = strata(res.memory_recall.log);
  const scope = leaks(res.memory_recall.log);
  const abst = abstention(res.memory_recall.log);
  const weak = weakSpots({ rows, scope, abst });
  const brain = res.brain_recall.log.split("\n").map((l) => l.replace(/^\.+/, "").trim()).filter((l) => /^[a-z][\w -]*[:@]/i.test(l) && !l.startsWith("test "));
  const layer = res.memory_layer.log.split("\n").filter((l) => /^\.*(base|this branch)/.test(l)).map((l) => l.replace(/^\.+/, ""));
  const status = SUITES.map((s) => `| ${s.name} | \`${s.test}\` | ${res[s.name].status === 0 ? "pass" : `FAIL (exit ${res[s.name].status})`} | ${res[s.name].secs} s |`).join("\n");
  const table = rows.map((r) => `| ${r.name} | ${r.n} | ${r.hit ? `${r.hit.k}/${r.hit.n}` : ""} | ${r.ranked ? `${r.ranked.k}/${r.ranked.n}` : ""} | ${r.mrr.toFixed(3)} | ${r.median_ms} | ${r.note} |`).join("\n");
  const md = `# Evals report

Generated by \`node scripts/evals/report.mjs\` at ${at}, commit ${commit}. Local only, no model called. Real-model write-ups live in \`docs/evals/\`.

## Suites

| Suite | Test | Result | Time |
|---|---|---|---|
${status}

## Weak spots

${weak.length ? weak.map((w) => `- ${w}`).join("\n") : "- none"}

## Memory recall by stratum

A **hit** is a relevant note in what the turn is given; **ranked** is one the query's words ranked in (not there as pinned or recent); **MRR** is the reciprocal rank of the first relevant note. Rows marked control are there to prove the stratum can fail.

| Stratum | n | Hit | Ranked | MRR | Median ms | Note |
|---|---|---|---|---|---|---|
${table}

Scope: ${scope.map((s) => `${s.engine}: ${s.detail}, leaks ${s.leaks}`).join("; ") || "not printed"}.

Abstention (queries no note answers): ${abst.map((a) => `${a.engine}: a note ranked in for ${a.plain.k}/${a.plain.n} plain and ${a.trap.k}/${a.trap.n} trap queries`).join("; ") || "not printed"}.

## The person's brain

${brain.map((l) => `- ${l}`).join("\n")}

## Bytes a turn is given

${layer.map((l) => `- ${l}`).join("\n")}

## Agent evals (real model runs, written up by hand)

${agentEvals().map((f) => `- [${f}](evals/${f})`).join("\n") || "- none yet"}
`;
  return { md, json: { at, commit, suites: Object.fromEntries(SUITES.map((s) => [s.name, { status: res[s.name].status, secs: res[s.name].secs }])), strata: rows, scope, abstention: abst, weak } };
}

export function main(argv) {
  const o = { out: path.join(ROOT, "docs", "EVALS.md") };
  for (let i = 0; i < argv.length; i++) if (argv[i].startsWith("--")) o[argv[i].slice(2).replace(/-(\w)/g, (_, c) => c.toUpperCase())] = argv[++i];
  const res = {};
  for (const s of SUITES) {
    process.stderr.write(`evals: ${s.name}\n`);
    res[s.name] = runSuite(s, o.fromLogs);
  }
  const at = new Date().toISOString();
  const commit = spawnSync("git", ["rev-parse", "--short", "HEAD"], { cwd: ROOT, encoding: "utf8", windowsHide: true }).stdout.trim();
  const { md, json } = render(res, at, commit);
  fs.writeFileSync(o.out, md);
  const jsonOut = o.json ?? path.join(os.homedir(), "dev", "bench-reports", `evals-${at.replace(/[:.]/g, "-")}.json`);
  fs.mkdirSync(path.dirname(jsonOut), { recursive: true });
  fs.writeFileSync(jsonOut, JSON.stringify(json, null, 2) + "\n");
  process.stdout.write(`Weak spots:\n${json.weak.map((w) => `- ${w}`).join("\n") || "- none"}\nReport: ${o.out}\nJSON: ${jsonOut}\n`);
  return SUITES.some((s) => res[s.name].status !== 0) ? 1 : 0;
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) process.exit(main(process.argv.slice(2)));
