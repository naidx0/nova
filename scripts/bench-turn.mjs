#!/usr/bin/env node
// bench-turn: what one provider turn costs before any work is asked of it (docs/BENCH.md, "Turn overhead and latency").
// A tiny prompt ("Reply with exactly: OK") run N times per config through the raw CLI, in an empty folder. It measures
//   context tokens   input + cached + cache-write of the FIRST turn = system prompt + tool schemas + harness context
//   cache hit rate   cached / context on repeat 2 and later (the same prefix inside the cache window)
//   first event ms   spawn to the first event that carries model output (Claude: a content_block_delta with
//                    --include-partial-messages, a true first token; Codex: the first completed agent message, since
//                    `codex exec --json` does not stream deltas, so this is an upper bound on first token)
//   wall ms, output tokens
// Claude is also run with `--tools ""`; the difference in context tokens is the tool-schema weight.
// Usage: node scripts/bench-turn.mjs [--agents claude,codex] [--repeats 3] [--model <id>] [--out <csv>] [--summarize <csv>]
// A CLI that cannot run (not signed in, missing) gives a row with `error` and empty numbers, never zeros.
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";

export const PROMPT = "Reply with exactly: OK";
export const COLUMNS = ["agent", "config", "repeat", "context_tokens", "input", "cached", "cache_write", "output", "cache_hit", "first_event_ms", "wall_ms", "error"];

/** Parse one run's stdout lines into numbers. `t0` is the spawn time and `stamps[i]` the arrival time of line i (ms). */
export function parseClaude(lines, stamps, t0) {
  const r = { error: "" };
  lines.forEach((l, i) => {
    let j; try { j = JSON.parse(l); } catch { return; }
    if (r.first_event_ms === undefined && j.type === "stream_event" && j.event?.type === "content_block_delta") r.first_event_ms = stamps[i] - t0;
    if (j.type === "result") {
      if (j.terminal_reason === "api_error" || j.is_error) r.error = String(j.result ?? j.terminal_reason).slice(0, 80);
      const u = j.usage ?? {};
      r.input = u.input_tokens; r.cached = u.cache_read_input_tokens; r.cache_write = u.cache_creation_input_tokens; r.output = u.output_tokens;
    }
  });
  return finish(r);
}

export function parseCodex(lines, stamps, t0) {
  const r = { error: "" };
  lines.forEach((l, i) => {
    let j; try { j = JSON.parse(l); } catch { return; }
    if (r.first_event_ms === undefined && j.type === "item.completed" && j.item?.type === "agent_message") r.first_event_ms = stamps[i] - t0;
    if (j.type === "turn.completed") {
      const u = j.usage ?? {};
      // Codex reports input including the cached part; split it the way Claude's fields are.
      r.cached = u.cached_input_tokens; r.cache_write = u.cache_write_input_tokens ?? 0;
      r.input = (u.input_tokens ?? 0) - (u.cached_input_tokens ?? 0); r.output = u.output_tokens;
    }
    if (j.type === "error" || j.type === "turn.failed") r.error = String(j.message ?? j.error?.message ?? j.type).slice(0, 80);
  });
  return finish(r);
}

function finish(r) {
  const have = [r.input, r.cached, r.cache_write].every((v) => Number.isFinite(v));
  if (!have && !r.error) r.error = "no usage in the output";
  if (have && !r.error) {
    r.context_tokens = r.input + r.cached + r.cache_write;
    r.cache_hit = r.context_tokens > 0 ? r.cached / r.context_tokens : undefined;
  } else if (r.error) for (const k of ["input", "cached", "cache_write", "output"]) r[k] = undefined; // an error row has no numbers
  return r;
}

export const CONFIGS = {
  claude: [
    { config: "default", args: (m) => ["-p", "--output-format", "stream-json", "--verbose", "--include-partial-messages", ...(m ? ["--model", m] : [])], parse: parseClaude },
    { config: "no-tools", args: (m) => ["-p", "--output-format", "stream-json", "--verbose", "--include-partial-messages", "--tools", "", ...(m ? ["--model", m] : [])], parse: parseClaude },
  ],
  codex: [{ config: "default", args: (m) => ["exec", "--json", "--skip-git-repo-check", ...(m ? ["-m", m] : [])], parse: parseCodex }],
};

function runOne(bin, args, parse, cwd) {
  return new Promise((resolve) => {
    const t0 = Date.now(); const lines = []; const stamps = []; let buf = "";
    let child;
    try { child = spawn(bin, args, { cwd, windowsHide: true, stdio: ["pipe", "pipe", "pipe"] }); } catch (e) { return resolve({ error: `cannot start: ${e.message}`.slice(0, 80) }); }
    child.on("error", (e) => resolve({ error: `cannot start: ${e.message}`.slice(0, 80) }));
    child.stdout.on("data", (d) => {
      buf += d; let k;
      while ((k = buf.indexOf("\n")) >= 0) { lines.push(buf.slice(0, k)); stamps.push(Date.now()); buf = buf.slice(k + 1); }
    });
    child.stdin.end(PROMPT + "\n");
    const kill = setTimeout(() => child.kill(), 120000);
    child.on("close", () => { clearTimeout(kill); const r = parse(lines, stamps, t0); r.wall_ms = Date.now() - t0; resolve(r); });
  });
}

const fmt = (v) => (v === undefined ? "" : typeof v !== "number" ? String(v).replaceAll(",", ";") : Number.isInteger(v) ? String(v) : v.toFixed(3));
export const row = (o) => COLUMNS.map((c) => fmt(o[c])).join(",");

export function summarize(csv) {
  const [head, ...rows] = csv.trim().split("\n"); const cols = head.split(",");
  const recs = rows.map((l) => Object.fromEntries(l.split(",").map((v, i) => [cols[i], v])));
  const groups = new Map();
  for (const r of recs) { const k = `${r.agent}/${r.config}`; (groups.get(k) ?? groups.set(k, []).get(k)).push(r); }
  const med = (a) => { const s = a.filter((v) => v !== "").map(Number).sort((x, y) => x - y); return s.length ? s[Math.floor(s.length / 2)] : ""; };
  const out = ["| agent/config | runs ok | context tokens (1st turn) | cache hit (repeat 2+) | first event ms | wall ms | output |", "|---|---|---|---|---|---|---|"];
  for (const [k, g] of groups) {
    const ok = g.filter((r) => !r.error);
    const first = ok.filter((r) => r.repeat === "1"); const later = ok.filter((r) => Number(r.repeat) >= 2);
    const hit = med(later.map((r) => r.cache_hit));
    out.push(`| ${k} | ${ok.length}/${g.length}${g[0].error && !ok.length ? ` (${g[0].error})` : ""} | ${med(first.map((r) => r.context_tokens))} | ${hit === "" ? "" : (hit * 100).toFixed(0) + "%"} | ${med(ok.map((r) => r.first_event_ms))} | ${med(ok.map((r) => r.wall_ms))} | ${med(ok.map((r) => r.output))} |`);
  }
  return out.join("\n");
}

async function main() {
  const a = process.argv.slice(2); const flag = (n, d) => { const i = a.indexOf(`--${n}`); return i >= 0 ? a[i + 1] : d; };
  if (flag("summarize")) { console.log(summarize(fs.readFileSync(flag("summarize"), "utf8"))); return; }
  const agents = flag("agents", "claude,codex").split(","); const repeats = Number(flag("repeats", "3")); const model = flag("model", "");
  const out = flag("out", path.join(process.env.BENCH_REPORTS ?? path.join(os.homedir(), "dev", "bench-reports"), `turn-${new Date().toISOString().replace(/[:.]/g, "-")}.csv`));
  fs.mkdirSync(path.dirname(out), { recursive: true });
  const cwd = fs.mkdtempSync(path.join(os.tmpdir(), "bench-turn-"));
  const lines = [COLUMNS.join(",")];
  for (const agent of agents) for (const c of CONFIGS[agent] ?? []) for (let n = 1; n <= repeats; n++) {
    const r = await runOne(agent, c.args(model), c.parse, cwd);
    lines.push(row({ agent, config: c.config, repeat: n, ...r }));
    console.error(`${agent}/${c.config} #${n}: ${r.error || `context ${r.context_tokens}, hit ${(r.cache_hit * 100).toFixed(0)}%, first ${r.first_event_ms} ms, wall ${r.wall_ms} ms`}`);
  }
  fs.writeFileSync(out, lines.join("\n") + "\n"); fs.rmSync(cwd, { recursive: true, force: true });
  const sum = summarize(lines.join("\n")); fs.writeFileSync(out.replace(/\.csv$/, ".summary.md"), sum + "\n");
  console.log(sum + `\n\nCSV: ${out}`);
}
if (import.meta.url === pathToFileURL(process.argv[1]).href) main();
