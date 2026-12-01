#!/usr/bin/env node
// Summarizes verify ledger.jsonl: red rate, red minutes, first-gate-red branches, top first failing checks, and model breakdown.
//   node scripts/gate-stats.mjs [--ledger FILE] [--json]
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";

export function defaultLedgerPath() {
  const dir = process.env.VERIFY_REPORTS || path.join(os.homedir(), "dev", "verify-reports");
  return path.join(dir, "ledger.jsonl");
}

export function parseLedger(text) {
  const rows = [];
  for (const line of String(text || "").split(/\r?\n/)) {
    if (!line.trim()) continue;
    try { rows.push(JSON.parse(line)); } catch { /* skip malformed line */ }
  }
  return rows;
}

export function summarizeLedger(rows) {
  let passed = 0, red = 0, redSeconds = 0;
  const firstFailCounts = new Map();
  const byBranch = new Map();
  const byModel = new Map();

  for (const r of rows) {
    const isPass = r.verdict === "pass";
    if (isPass) passed++;
    else {
      red++;
      redSeconds += Number(r.seconds) || 0;
      const bad = (r.steps || []).find((s) => s.exit !== 0);
      const key = bad ? bad.name : "(no failing step)";
      firstFailCounts.set(key, (firstFailCounts.get(key) || 0) + 1);
    }
    if (r.branch) {
      const prev = byBranch.get(r.branch);
      if (!prev || String(r.when || "") < String(prev.when || "")) byBranch.set(r.branch, r);
    }
    const model = r.model ? String(r.model) : "unrecorded";
    const m = byModel.get(model) || { runs: 0, passed: 0, red: 0 };
    m.runs++;
    if (isPass) m.passed++; else m.red++;
    byModel.set(model, m);
  }

  let firstGateRed = 0;
  for (const first of byBranch.values()) if (first.verdict !== "pass") firstGateRed++;
  const firstFailures = [...firstFailCounts.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
  const models = [...byModel.entries()].map(([model, s]) => ({ model, ...s })).sort((a, b) => b.runs - a.runs);
  return {
    total: rows.length,
    passed,
    red,
    redRate: rows.length ? red / rows.length : 0,
    redMinutes: Math.round(redSeconds / 60),
    branches: byBranch.size,
    firstGateRed,
    firstFailures,
    models,
  };
}

export function formatGateStats(s) {
  const pct = (s.redRate * 100).toFixed(1);
  const lines = [
    "## Gate stats",
    "",
    `- Runs: ${s.total} (${s.passed} pass, ${s.red} red, ${pct}% red, ${s.redMinutes} red min)`,
    `- First gate red: ${s.firstGateRed} of ${s.branches} branches`,
  ];
  if (s.firstFailures.length) {
    lines.push("", "| First failing check | Count |", "|---|---|");
    for (const [name, count] of s.firstFailures.slice(0, 10)) lines.push(`| ${name.replace(/\|/g, "/")} | ${count} |`);
  }
  const trackedModels = s.models.filter((m) => m.model !== "unrecorded");
  if (trackedModels.length) {
    lines.push("", "| Model | Runs | Pass | Red |", "|---|---|---|---|");
    for (const m of trackedModels) lines.push(`| ${m.model} | ${m.runs} | ${m.passed} | ${m.red} |`);
  }
  lines.push("");
  return lines.join("\n");
}

function main(argv) {
  let ledger = defaultLedgerPath();
  let asJson = false;
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--ledger" && argv[i + 1]) ledger = argv[++i];
    else if (argv[i] === "--json") asJson = true;
  }
  if (!fs.existsSync(ledger)) {
    console.error(`ledger not found: ${ledger}`);
    return 1;
  }
  const summary = summarizeLedger(parseLedger(fs.readFileSync(ledger, "utf8")));
  console.log(asJson ? JSON.stringify(summary, null, 2) : formatGateStats(summary));
  return 0;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) process.exit(main(process.argv.slice(2)));
