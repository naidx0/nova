// Which tools Pilots actually call, split by kind of thread: "chat" (a thread with no project) and "code" (one with a
// project). Reads the app's store and run logs, read-only, and prints one table per kind: tool, calls, and the runs
// (threads) that called it. The chat-Pilot toolset decision (docs/memory-research-agenda.md section 7) rests on these
// counts. A Claude run's tool_call line names the raw tool (`Bash`, `Read`, `mcp__seq__memory`); other agents write
// their own labels, so the table also says which agent wrote each row.
//
//   node scripts/tool-usage.mjs [<app data dir>]   (default: ~/Library/Application Support/app.sequence.next)
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";

export function defaultDir() {
  return path.join(os.homedir(), "Library", "Application Support", "app.sequence.next");
}

// `{kind: {agent: {tool: {calls, threads}}}}` from the store's threads and the run logs beside it.
export function usage(dir) {
  const db = new DatabaseSync(path.join(dir, "sequence.db"), { readOnly: true });
  const kindOf = new Map(db.prepare("SELECT id, agent, COALESCE(project, '') AS project FROM threads").all()
    .map((t) => [Number(t.id), { kind: t.project ? "code" : "chat", agent: t.agent }]));
  db.close();
  const out = {};
  const logs = path.join(dir, "runlogs");
  for (const f of fs.existsSync(logs) ? fs.readdirSync(logs) : []) {
    const m = /^(\d+)\.jsonl$/.exec(f);
    if (!m || !kindOf.has(Number(m[1]))) continue;
    const { kind, agent } = kindOf.get(Number(m[1]));
    const seen = new Set();
    for (const line of fs.readFileSync(path.join(logs, f), "utf8").split("\n")) {
      let r;
      try { r = JSON.parse(line); } catch { continue; }
      if (r.kind !== "tool_call" || !r.name) continue;
      const by = r.provider || agent;
      const row = (((out[kind] ??= {})[by] ??= {})[r.name] ??= { calls: 0, threads: 0 });
      row.calls++;
      if (!seen.has(`${by}\u0000${r.name}`)) { seen.add(`${by}\u0000${r.name}`); row.threads++; }
    }
  }
  return out;
}

export function report(u) {
  const lines = [];
  for (const kind of Object.keys(u).sort()) {
    for (const agent of Object.keys(u[kind]).sort()) {
      lines.push(`${kind} threads, ${agent}:`);
      for (const [tool, r] of Object.entries(u[kind][agent]).sort((a, b) => b[1].calls - a[1].calls))
        lines.push(`  ${tool.padEnd(32)} ${String(r.calls).padStart(6)} calls in ${r.threads} threads`);
    }
  }
  return lines.length ? lines.join("\n") : "no tool calls in the run logs";
}

if (import.meta.url === `file://${process.argv[1]}`) console.log(report(usage(process.argv[2] ?? defaultDir())));
