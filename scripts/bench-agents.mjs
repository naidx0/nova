#!/usr/bin/env node
// bench-agents: the same coding tasks through three arms, one CSV row per run, a summary per arm (docs/BENCH.md).
//   A  the raw CLI: `claude -p --output-format stream-json` or `codex exec --json`, in a fresh copy of the task folder
//   B  Nova through `seqd brief` (the default harness)
//   C  Nova through `seqd brief` with another configuration (--c-args, --c-env), so a lean change can be compared with
//      the verbose behaviour it replaces; with no --c-args and no --c-env, C is a second B. --c-seqd runs C on another
//      seqd build, so a Nova change is measured before (B) and after (C) with the two interleaved in time
// Usage:
//   node scripts/bench-agents.mjs [--tasks scripts/bench-tasks/tasks.json] [--arms A,B,C] [--agent claude|codex]
//     [--model <id>] [--effort <level>] [--repeats 1] [--claude <bin>] [--codex <bin>] [--seqd <path>]
//     [--c-args "<extra seqd brief args>"] [--c-env K=V,K=V] [--c-seqd <path>] [--out <csv>] [--timeout 900] [--hold-minutes 0.1]
//     [--real --account-dir <CLAUDE_CONFIG_DIR or CODEX_HOME>]
//   node scripts/bench-agents.mjs --summarize <csv>   the summary and flips of an earlier run; nothing is run
// Each run gets its own folder (a copy of the task's fixture), its own config home and, for Nova, its own SEQUENCE_DB.
// Tokens come from the CLI's own logs of that run alone: Claude's transcripts under projects/<slug of the run folder>/,
// Codex's rollouts whose cwd is the run folder, from the run's start on. Arms B and C take them from the brief report.
// A task's check command decides pass or fail after the agent is done; it runs in the run folder and is never written
// into it ({task_dir} and {work} in it are replaced with the task's folder and the run folder).
// The summary (<out>.summary.md) has a row per arm, with its cache hit ratio, and the flips: each task and repeat where
// the arms disagree, which ones passed and which failed.
// Safety: without --real only the fake binaries in tests/fixtures/fake-bins run, each with an empty config home.
// With --real, --account-dir is required and is passed to the CLI as its home as it is: nothing in it is copied, and the
// only files this script ever opens there are projects/**/*.jsonl and sessions/**/*.jsonl. Credential files are never
// read, copied or named.
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

export const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
export const FAKE_BINS = path.join(ROOT, "tests", "fixtures", "fake-bins");
export const COLUMNS = ["task", "arm", "model", "effort", "repeat", "pass", "wall_ms", "input", "output", "cache_read", "cache_write", "usd", "calls", "held", "split"];
/** The columns before bench v2 (no calls, held or split): such a CSV still reads, for --summarize on older runs. */
const COLUMNS_V1 = COLUMNS.slice(0, 12);
const WIN = process.platform === "win32";

// ------------------------------------------------------------------------------------------------ arguments
/** `--k v`, `--k=v` and bare `--flag`; the rest are positionals. */
export function parseArgs(argv) {
  const out = { _: [], flags: {} };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (!a.startsWith("--")) { out._.push(a); continue; }
    const eq = a.indexOf("=");
    if (eq > 0) { out.flags[a.slice(2, eq)] = a.slice(eq + 1); continue; }
    const next = argv[i + 1];
    if (next !== undefined && !next.startsWith("--")) { out.flags[a.slice(2)] = next; i++; } else out.flags[a.slice(2)] = true;
  }
  return out;
}

// ------------------------------------------------------------------------------------------------ paths and binaries
export const norm = (p) => p.replaceAll("\\", "/");

/** Claude Code's project folder name for a working folder: every character that is not an ASCII letter or digit is `-`. */
export const projectSlug = (cwd) => [...cwd].map((c) => (/[A-Za-z0-9]/.test(c) ? c : "-")).join("");

/** One folder written two ways: `\\?\` prefix, slash direction, a trailing slash and, on Windows, letter case. */
export function sameFolder(a, b) {
  const n = (s) => { let t = norm(String(s).replace(/^\\\\\?\\/, "")).replace(/\/+$/, ""); return WIN ? t.toLowerCase() : t; };
  return n(a) === n(b);
}

/** A fake binary is a file of tests/fixtures/fake-bins whose name starts with `fake-` (the `.cmd` shim counts). */
export function isFakeBin(p) {
  const abs = norm(path.resolve(p));
  return abs.startsWith(norm(FAKE_BINS) + "/") && path.basename(abs).startsWith("fake-");
}

/** Where a CLI is: a path as given, else the first match on PATH (PATHEXT on Windows). */
export function resolveBin(name) {
  if (name.includes("/") || name.includes("\\")) return fs.existsSync(name) ? path.resolve(name) : null;
  const exts = WIN ? (process.env.PATHEXT ?? ".EXE;.CMD;.BAT").split(";").map((e) => e.toLowerCase()) : [""];
  for (const dir of (process.env.PATH ?? "").split(path.delimiter)) {
    // On Windows an extensionless match is npm's sh shim, which CreateProcess cannot start: only PATHEXT names count.
    for (const ext of WIN ? exts : [""]) { const p = path.join(dir, name + ext); if (fs.existsSync(p) && fs.statSync(p).isFile()) return p; }
  }
  return null;
}

/** The Python the fakes and the py-* task checks run under: `python` where it exists, else `python3` (macOS ships only python3). */
export function pyName() {
  return resolveBin("python") ? "python" : "python3";
}

/** How to start a binary: a fake runs through python (its `.cmd` shim does the same), a `.cmd` through the shell. */
export function launcher(bin) {
  if (isFakeBin(bin)) return { cmd: pyName(), pre: [bin.replace(/\.cmd$/i, "")], shell: false };
  if (/\.(cmd|bat)$/i.test(bin)) return { cmd: bin.includes(" ") ? `"${bin}"` : bin, pre: [], shell: true };
  return { cmd: bin, pre: [], shell: false };
}

// ------------------------------------------------------------------------------------------------ pricing (mirrors crates/seq-usage/src/pricing.rs)
let PRICING;
export function pricing() {
  PRICING ??= JSON.parse(fs.readFileSync(path.join(ROOT, "crates", "seq-usage", "src", "pricing.json"), "utf8"));
  return PRICING;
}
/** Exact key after the same alias normalisation as seq-usage: provider prefix, `[1m]`, a date suffix, `-latest`. */
export function priceOf(model) {
  let base = String(model).split("/").pop().trim();
  if (base.endsWith("[1m]")) base = base.slice(0, -4).trimEnd();
  const m = /^(.*)-(\d{8})$/.exec(base);
  if (m) base = m[1];
  if (base.endsWith("-latest")) base = base.slice(0, -"-latest".length);
  return pricing().models[base] ?? null;
}
/** USD on the standard tier, or null for a model with no price (never 0). */
export function costOf(model, input, output, cacheWrite, cacheRead) {
  const p = priceOf(model);
  if (!p) return null;
  const prompt = input + cacheWrite + cacheRead;
  const r = p.tier && prompt > p.tier.above_tokens ? p.tier : p;
  return (input * r.input + output * r.output + cacheWrite * r.cache_write + cacheRead * r.cache_read) / 1e6;
}

// ------------------------------------------------------------------------------------------------ token scans
export const emptyTokens = () => ({ input: 0, output: 0, cache_read: 0, cache_write: 0, requests: 0, unpriced: 0, usd: null });
function add(t, input, output, cacheWrite, cacheRead, cost) {
  t.input += input; t.output += output; t.cache_write += cacheWrite; t.cache_read += cacheRead; t.requests++;
  if (cost == null) t.unpriced++; else t._usd = (t._usd ?? 0) + cost;
}
function seal(t) { t.usd = t.requests > 0 && t.unpriced === 0 ? t._usd ?? 0 : null; delete t._usd; return t; }
function jsonlFiles(dir, depth = 0, out = []) {
  let entries = [];
  try { entries = fs.readdirSync(dir, { withFileTypes: true }); } catch { return out; }
  for (const e of entries) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) { if (depth < 6) jsonlFiles(p, depth + 1, out); } else if (e.name.endsWith(".jsonl")) out.push(p);
  }
  return out;
}

/** Claude: assistant lines with message.usage in projects/<slug>/, one per message id (and request id), from `since` on. */
export function scanClaude(configDir, slug, sinceMs) {
  const t = emptyTokens(), seen = new Set();
  for (const f of jsonlFiles(path.join(configDir, "projects", slug))) {
    for (const line of fs.readFileSync(f, "utf8").split("\n")) {
      if (!line.includes('"usage"')) continue;
      let v; try { v = JSON.parse(line); } catch { continue; }
      const u = v?.message?.usage, id = v?.message?.id, ts = Date.parse(v?.timestamp ?? "");
      if (!u || !id || !(ts >= sinceMs)) continue;
      const key = `${id}:${v.requestId ?? ""}`;
      if (seen.has(key)) continue;
      seen.add(key);
      const [i, o, cw, cr] = [u.input_tokens ?? 0, u.output_tokens ?? 0, u.cache_creation_input_tokens ?? 0, u.cache_read_input_tokens ?? 0];
      add(t, i, o, cw, cr, typeof v.costUSD === "number" ? v.costUSD : costOf(v.message.model ?? "unknown", i, o, cw, cr));
    }
  }
  return seal(t);
}

/** Codex: token_count events of rollouts whose session_meta.cwd is `cwd`, from `since` on (one per cumulative total). */
export function scanCodex(codexHome, cwd, sinceMs) {
  const t = emptyTokens(), seen = new Set();
  for (const f of jsonlFiles(path.join(codexHome, "sessions"))) {
    const st = { session: "", model: "", cwd: "" };
    for (const line of fs.readFileSync(f, "utf8").split("\n")) {
      if (!/session_meta|turn_context|token_count/.test(line)) continue;
      let v; try { v = JSON.parse(line); } catch { continue; }
      const p = v?.payload ?? {};
      if (v.type === "session_meta") { st.session = p.id ?? ""; st.cwd = p.cwd ?? ""; continue; }
      if (v.type === "turn_context") { st.model = p.model ?? ""; continue; }
      if (v.type !== "event_msg" || p.type !== "token_count") continue;
      const last = p.info?.last_token_usage, ts = Date.parse(v.timestamp ?? "");
      if (!last || !(ts >= sinceMs) || !sameFolder(st.cwd, cwd)) continue;
      const key = `${st.session}:${p.info?.total_token_usage?.total_tokens ?? 0}`;
      if (seen.has(key)) continue;
      seen.add(key);
      const cached = last.cached_input_tokens ?? 0, input = Math.max(0, (last.input_tokens ?? 0) - cached), output = last.output_tokens ?? 0;
      add(t, input, output, 0, cached, costOf(st.model || "unknown", input, output, 0, cached));
    }
  }
  return seal(t);
}

// ------------------------------------------------------------------------------------------------ CSV and summary
export const csvCell = (v) => { const s = v == null ? "" : String(v); return /[",\n]/.test(s) ? `"${s.replaceAll('"', '""')}"` : s; };
export const csvLine = (row) => COLUMNS.map((c) => csvCell(row[c])).join(",");
export const toCsv = (rows) => [COLUMNS.join(","), ...rows.map(csvLine)].join("\n") + "\n";
export const median = (xs) => { if (!xs.length) return null; const s = [...xs].sort((a, b) => a - b), m = s.length >> 1; return s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2; };
const total = (r) => r.input + r.output + r.cache_read + r.cache_write;

/** One CSV file back into rows (the inverse of toCsv): numbers as numbers, pass as a boolean, an empty usd as null. */
export function parseCsv(text) {
  const records = [];
  let rec = [], cell = "", quoted = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quoted) {
      if (c === '"' && text[i + 1] === '"') { cell += '"'; i++; } else if (c === '"') quoted = false; else cell += c;
    } else if (c === '"') quoted = true;
    else if (c === ",") { rec.push(cell); cell = ""; }
    else if (c === "\n" || c === "\r") {
      if (c === "\r" && text[i + 1] === "\n") i++;
      rec.push(cell); cell = "";
      if (rec.some((x) => x !== "")) records.push(rec);
      rec = [];
    } else cell += c;
  }
  if (cell !== "" || rec.length) { rec.push(cell); if (rec.some((x) => x !== "")) records.push(rec); }
  const [head, ...body] = records;
  const cols = [COLUMNS, COLUMNS_V1].find((c) => head && head.join(",") === c.join(","));
  if (!cols) throw new Error(`not a bench-agents CSV: the header must be the columns ${COLUMNS.join(",")}`);
  const num = new Set(["repeat", "wall_ms", "input", "output", "cache_read", "cache_write"]);
  return body.map((r) => Object.fromEntries(cols.map((c, i) => {
    const v = r[i] ?? "";
    if (c === "pass") return [c, v === "true"];
    // usd, calls and held: empty is unknown (unpriced, not counted), never 0.
    if (c === "usd" || c === "calls" || c === "held") return [c, v === "" ? null : Number(v)];
    return [c, num.has(c) ? Number(v) : v];
  })));
}

/** The 90th percentile by nearest rank (the smallest value with at least 90% of the values at or below it). */
export const p90 = (xs) => { if (!xs.length) return null; const s = [...xs].sort((a, b) => a - b); return s[Math.ceil(0.9 * s.length) - 1]; };

/** Per arm: runs, completion, median tokens (total, input, output), total USD of the priced runs and how many were unpriced,
 * and the cache hit ratio: cache_read over every prompt token (input + cache_read + cache_write), null with none.
 * Bench v2 adds pass^k (tau-bench's consistency: the tasks whose every repeat passed, k the fewest repeats any task
 * had), cost per solved task (total USD over passes; null when a run is unpriced or nothing passed), median and p90
 * wall time, median model calls and total held approvals (each null when no run of the arm reported them). */
export function summarize(rows) {
  const arms = new Map();
  for (const r of rows) {
    const s = arms.get(r.arm) ?? { arm: r.arm, runs: 0, passed: 0, totals: [], inputs: [], outputs: [], walls: [], calls: [], callsSolved: [], held: [], tasks: new Map(), usd: 0, unpriced: 0, cacheRead: 0, prompt: 0 };
    s.runs++; if (r.pass) s.passed++;
    s.totals.push(total(r)); s.inputs.push(r.input); s.outputs.push(r.output);
    if (typeof r.wall_ms === "number") s.walls.push(r.wall_ms);
    if (r.calls != null) s.calls.push(r.calls);
    if (r.calls != null && r.pass) s.callsSolved.push(r.calls);
    if (r.held != null) s.held.push(r.held);
    const t = s.tasks.get(r.task) ?? []; t.push(!!r.pass); s.tasks.set(r.task, t);
    s.cacheRead += r.cache_read; s.prompt += r.input + r.cache_read + r.cache_write;
    if (r.usd == null) s.unpriced++; else s.usd += r.usd;
    arms.set(r.arm, s);
  }
  return [...arms.values()].sort((a, b) => a.arm.localeCompare(b.arm)).map((s) => {
    const tasks = [...s.tasks.values()];
    return {
      arm: s.arm, runs: s.runs, passed: s.passed, pass_pct: s.runs ? Math.round((1000 * s.passed) / s.runs) / 10 : 0,
      median_tokens: median(s.totals), median_input: median(s.inputs), median_output: median(s.outputs),
      total_usd: s.unpriced === s.runs ? null : s.usd, unpriced_runs: s.unpriced,
      cache_hit: s.prompt > 0 ? s.cacheRead / s.prompt : null,
      tasks: tasks.length, tasks_all_passed: tasks.filter((t) => t.every(Boolean)).length, k: Math.min(...tasks.map((t) => t.length)),
      cost_per_solved: s.unpriced === 0 && s.passed > 0 ? s.usd / s.passed : null,
      median_wall_ms: median(s.walls), p90_wall_ms: p90(s.walls),
      median_calls: median(s.calls), median_calls_solved: median(s.callsSolved), held: s.held.length ? s.held.reduce((a, b) => a + b, 0) : null,
    };
  });
}

/** The summary per split (in the order the splits first appear), each over that split's rows alone. */
export function summarizeBySplit(rows) {
  const splits = [...new Set(rows.map((r) => r.split || "open"))];
  return splits.map((split) => ({ split, summary: summarize(rows.filter((r) => (r.split || "open") === split)) }));
}

export function summaryTable(summary) {
  const usd = (s) => (s.total_usd == null ? "unpriced" : `$${s.total_usd.toFixed(4)}${s.unpriced_runs ? ` (+${s.unpriced_runs} unpriced)` : ""}`);
  const hit = (s) => (s.cache_hit == null ? "n/a" : `${Math.round(1000 * s.cache_hit) / 10}%`);
  const or = (v, f = (x) => x) => (v == null ? "n/a" : f(v));
  const secs = (ms) => `${Math.round(ms / 100) / 10} s`;
  const passK = (s) => `${s.tasks_all_passed}/${s.tasks} (k=${s.k})`;
  const perSolved = (s) => (s.cost_per_solved != null ? `$${s.cost_per_solved.toFixed(4)}` : s.passed === 0 ? "none solved" : "unpriced");
  const aCalls = summary.find((s) => s.arm === "A")?.median_calls;
  const vsA = (s) => (s.arm === "A" ? "-" : aCalls == null || s.median_calls == null ? "n/a" : `${s.median_calls - aCalls > 0 ? "+" : ""}${s.median_calls - aCalls}`);
  const lines = ["| Arm | Runs | Completion | pass^k | Cost per solved | Median wall | p90 wall | Median calls | Held | Median tokens | Median input | Median output | Total USD | Cache hit | Calls/solved | Calls vs A |", "|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|"];
  for (const s of summary) lines.push(`| ${s.arm} | ${s.runs} | ${s.passed}/${s.runs} (${s.pass_pct}%) | ${passK(s)} | ${perSolved(s)} | ${or(s.median_wall_ms, secs)} | ${or(s.p90_wall_ms, secs)} | ${or(s.median_calls)} | ${or(s.held)} | ${s.median_tokens} | ${s.median_input} | ${s.median_output} | ${usd(s)} | ${hit(s)} | ${or(s.median_calls_solved)} | ${vsA(s)} |`);
  return lines.join("\n") + "\n";
}

/** One table per split, each headed by its name. */
export function splitTables(rows) {
  return summarizeBySplit(rows).map(({ split, summary }) => `### Split ${split}\n\n${summaryTable(summary)}`).join("\n");
}

/** The flips of the held-out split alone: the tasks never tuned on, read on their own before adopting a change. */
export const heldOutFlips = (rows) => flips(rows.filter((r) => r.split === "held"));

/** The flips: each (task, repeat) where the arms that ran it disagree, some passing and some failing, with which arms
 * fell on each side, in the order the tasks first appear. A total pass rate hides a task that one arm broke and another
 * fixed; this is the list to read before adopting a change (the "look at which tasks flipped" step). */
export function flips(rows) {
  const runs = new Map();
  for (const r of rows) {
    const key = `${r.task}\u0000${r.repeat}`;
    const k = runs.get(key) ?? { task: r.task, repeat: r.repeat, arms: new Map() };
    k.arms.set(r.arm, r.pass);
    runs.set(key, k);
  }
  const out = [];
  for (const k of runs.values()) {
    const arms = [...k.arms.keys()].sort();
    const passed = arms.filter((a) => k.arms.get(a)), failed = arms.filter((a) => !k.arms.get(a));
    if (passed.length && failed.length) out.push({ task: k.task, repeat: k.repeat, passed, failed });
  }
  return out;
}

export function flipsTable(list) {
  if (!list.length) return "No flips: every task passed or failed alike in every arm, in every repeat.\n";
  const lines = ["| Task | Repeat | Passed | Failed |", "|---|---|---|---|"];
  for (const f of list) lines.push(`| ${f.task} | ${f.repeat} | ${f.passed.join(", ")} | ${f.failed.join(", ")} |`);
  return lines.join("\n") + "\n";
}

/** The run order: per task, each repeat runs every arm before the next repeat, so the arms interleave in time. */
export function schedule(tasks, arms, repeats) {
  const out = [];
  for (const task of tasks) for (let repeat = 1; repeat <= repeats; repeat++) for (const arm of arms) out.push({ task, arm, repeat });
  return out;
}

// ------------------------------------------------------------------------------------------------ tasks
export function loadTasks(file) {
  const abs = path.resolve(file);
  const list = JSON.parse(fs.readFileSync(abs, "utf8"));
  if (!Array.isArray(list) || !list.length) throw new Error(`${file}: a non-empty JSON array of tasks`);
  const dir = path.dirname(abs);
  return list.map((t, i) => {
    for (const k of ["id", "prompt", "check"]) if (typeof t[k] !== "string" || !t[k]) throw new Error(`${file}: task ${i} needs a string ${k}`);
    if (!/^[A-Za-z0-9._-]+$/.test(t.id)) throw new Error(`${file}: task id ${JSON.stringify(t.id)} must be a plain name`);
    const src = t.fixture ?? t.repo;
    if (typeof src !== "string") throw new Error(`${file}: task ${t.id} needs a fixture or repo folder`);
    const source = path.resolve(dir, src);
    if (!fs.existsSync(source) || !fs.statSync(source).isDirectory()) throw new Error(`${file}: task ${t.id}: ${source} is not a folder`);
    const split = t.split ?? "open";
    if (!/^[a-z]+$/.test(split)) throw new Error(`${file}: task ${t.id}: split ${JSON.stringify(split)} is a plain lowercase word`);
    return { id: t.id, prompt: t.prompt, check: t.check, source, task_dir: path.dirname(source), timeout_s: t.timeout_s ?? null, split };
  });
}

/** The check command with its placeholders filled; forward slashes so it reads the same in cmd.exe and sh. */
export const fillCheck = (check, task, work) => check.replaceAll("{task_dir}", norm(task.task_dir)).replaceAll("{work}", norm(work));

/** The environment a run or its check gets: the caller's, without a node test runner's own context (a check that runs
 * `node --test` under `node --test` would otherwise report to the outer runner instead of exiting with its result). */
export function cleanEnv(env = process.env) {
  const { NODE_TEST_CONTEXT, ...rest } = env;
  return rest;
}

export function runCheck(task, work, env = process.env) {
  // The task checks name `python`; on a Mac only `python3` exists, so the leading interpreter is resolved here.
  const cmd = fillCheck(task.check, task, work).replace(/^python(?=\s)/, pyName());
  const r = spawnSync(cmd, { shell: true, cwd: work, encoding: "utf8", timeout: 120_000, windowsHide: true, env: cleanEnv(env) });
  return { pass: r.status === 0, status: r.status, output: `${r.stdout ?? ""}${r.stderr ?? ""}` };
}

// ------------------------------------------------------------------------------------------------ one run
function copyTree(src, dst) {
  fs.cpSync(src, dst, { recursive: true, filter: (p) => !/[\\/](node_modules|target|\.next|dist)$/.test(p) });
}

export function runProcess(cmd, args, { cwd, env, stdin, timeoutMs, shell, log }) {
  return new Promise((resolve) => {
    const started = Date.now();
    const child = spawn(cmd, args, { cwd, env, shell, windowsHide: true, stdio: ["pipe", "pipe", "pipe"] });
    let out = "", err = "", timedOut = false;
    const timer = setTimeout(() => { timedOut = true; child.kill(); }, timeoutMs);
    child.stdout.on("data", (d) => { out += d; });
    child.stderr.on("data", (d) => { err += d; });
    child.on("error", (e) => { err += `\nspawn error: ${e.message}`; });
    child.on("close", (code) => {
      clearTimeout(timer);
      fs.writeFileSync(log, `$ ${cmd} ${args.join(" ")}\n--- stdout\n${out}\n--- stderr\n${err}\n--- exit ${code}${timedOut ? " (timed out)" : ""}\n`);
      resolve({ code, out, err, timedOut, wall_ms: Date.now() - started });
    });
    // A child can exit before it reads its stdin (a build that fails at once, a CLI that ignores it): the write then
    // fails with EPIPE (EOF on Windows) on the stream, which unhandled throws out of the run (Nov 23 2026, a red push).
    child.stdin.on("error", (e) => { if (e.code !== "EPIPE" && e.code !== "EOF")err += `\nstdin error: ${e.message}`; });
    if (stdin != null) child.stdin.end(stdin); else child.stdin.end();
  });
}

/** Arm A held approvals for Claude: the permission_denials of the stream's last result line (the calls `-p` refused
 * because nobody was there to say yes), or null when no result line carries them. Codex exec asks nothing: null. */
export function heldFromClaudeStream(stdout) {
  let held = null;
  for (const l of String(stdout).split("\n")) {
    if (!l.includes('"result"')) continue;
    let v; try { v = JSON.parse(l); } catch { continue; }
    if (v?.type === "result") held = Array.isArray(v.permission_denials) ? v.permission_denials.length : null;
  }
  return held;
}

/** Arm A command line for a CLI: the prompt goes on stdin, so no shell ever sees it. */
export function rawCliArgs(agent, { model, effort }) {
  if (agent === "claude") {
    // Edits are accepted and only the task's own test runners may run: never a blanket skip of permissions.
    return ["-p", "--output-format", "stream-json", "--verbose", "--permission-mode", "acceptEdits", "--allowedTools", "Bash(node:*)", "Bash(npm test:*)", "Bash(python:*)", "Bash(py:*)", ...(model ? ["--model", model] : []), ...(effort ? ["--effort", effort] : [])];
  }
  // Codex 0.164 has no --full-auto: the workspace-write sandbox is the same autonomy, inside the run's folder.
  return ["exec", "--json", "--sandbox", "workspace-write", "--skip-git-repo-check", ...(model ? ["-m", model] : []), ...(effort ? ["-c", `model_reasoning_effort=${effort}`] : [])];
}

/** `seqd brief` arguments for arms B and C. `--mode auto` is Nova's counterpart of arm A's accepted edits plus test
 *  runners: edits inside the run's folder and known-safe commands run, anything else is held and denied. */
export function briefArgs({ briefFile, work, agent, bin, cfg, report, holdMinutes, model, effort, extra }) {
  return ["brief", briefFile, "--project", work, "--agent", agent, "--program", bin, "--config-dir", cfg, "--report", report, "--json", "--mode", "auto",
    "--hold-minutes", String(holdMinutes), ...(model ? ["--model", model] : []), ...(effort ? ["--effort", effort] : []), ...extra];
}

export async function runOne({ task, arm, repeat }, o) {
  const name = `${task.id}-${arm}-r${repeat}`;
  const dir = path.join(o.runsDir, name), work = path.join(dir, "work"), cfg = o.accountDir ?? path.join(dir, "cfg");
  fs.mkdirSync(dir, { recursive: true });
  copyTree(task.source, work);
  if (!o.accountDir) fs.mkdirSync(cfg, { recursive: true });
  const homeVar = o.agent === "claude" ? "CLAUDE_CONFIG_DIR" : "CODEX_HOME";
  const baseEnv = { ...cleanEnv(), DISABLE_AUTOUPDATER: "1" };
  delete baseEnv.CLAUDE_CONFIG_DIR; delete baseEnv.CODEX_HOME;
  const timeoutMs = 1000 * (task.timeout_s ?? o.timeoutS);
  const startMs = Date.now();
  let tokens, outcome, wall_ms, held = null;
  if (arm === "A") {
    const l = launcher(o.bin);
    const r = await runProcess(l.cmd, [...l.pre, ...rawCliArgs(o.agent, o)], { cwd: work, env: { ...baseEnv, [homeVar]: cfg }, stdin: task.prompt, timeoutMs, shell: l.shell, log: path.join(dir, "agent.log") });
    wall_ms = r.wall_ms;
    outcome = r.timedOut ? "timeout" : r.code === 0 ? "finished" : `exit ${r.code}`;
    // The CLI logs transcripts under its canonical cwd (macOS resolves /tmp and /var to /private/...): scan that path.
    const realWork = fs.realpathSync(work);
    tokens = o.agent === "claude" ? scanClaude(cfg, projectSlug(realWork), startMs - 1000) : scanCodex(cfg, realWork, startMs - 1000);
    if (o.agent === "claude") held = heldFromClaudeStream(r.out);
  } else {
    const briefFile = path.join(dir, "brief.md"), report = path.join(dir, "report.md");
    fs.writeFileSync(briefFile, task.prompt.endsWith("\n") ? task.prompt : task.prompt + "\n");
    const extra = arm === "C" ? o.cArgs : [];
    const env = { ...baseEnv, SEQUENCE_DB: path.join(dir, "seq.db"), SEQUENCE_DATA: path.join(dir, "data"), ...(arm === "C" ? o.cEnv : {}) };
    const args = briefArgs({ briefFile, work, agent: o.agent, bin: o.bin, cfg, report, holdMinutes: o.holdMinutes, model: o.model, effort: o.effort, extra });
    const r = await runProcess(arm === "C" ? o.cSeqd : o.seqd, args, { cwd: dir, env, stdin: "", timeoutMs, shell: false, log: path.join(dir, "agent.log") });
    wall_ms = r.wall_ms;
    let j = null;
    try { j = JSON.parse(r.out.trim().split("\n").pop()); } catch { j = null; }
    outcome = r.timedOut ? "timeout" : j?.outcome ?? `exit ${r.code}`;
    held = Array.isArray(j?.unanswered) ? j.unanswered.length : null;
    tokens = j?.tokens ? { input: j.tokens.input, output: j.tokens.output, cache_read: j.tokens.cache_read, cache_write: j.tokens.cache_write, requests: j.tokens.requests, unpriced: j.tokens.unpriced, usd: j.tokens.usd ?? null } : emptyTokens();
  }
  const check = runCheck(task, work, baseEnv);
  fs.writeFileSync(path.join(dir, "check.log"), `${fillCheck(task.check, task, work)}\n--- exit ${check.status}\n${check.output}`);
  return { task: task.id, arm, model: o.model ?? "", effort: o.effort ?? "", repeat, pass: check.pass, wall_ms, input: tokens.input, output: tokens.output, cache_read: tokens.cache_read, cache_write: tokens.cache_write, usd: tokens.usd, calls: tokens.requests ?? null, held, split: task.split, outcome, requests: tokens.requests, dir };
}

// ------------------------------------------------------------------------------------------------ main
export function defaultSeqd(root = ROOT, env = process.env) {
  const exe = WIN ? "seqd.exe" : "seqd";
  const candidates = [env.SEQD, path.join(root, "target", "release", exe), path.join(root, "target", "debug", exe)];
  if (env.CARGO_TARGET_DIR) candidates.push(path.join(env.CARGO_TARGET_DIR, "release", exe), path.join(env.CARGO_TARGET_DIR, "debug", exe));
  return candidates.find((c) => c && fs.existsSync(c)) ?? null;
}

export function reportsDir(env = process.env) {
  return env.BENCH_REPORTS ?? (WIN ? "C:/dev/bench-reports" : path.join(os.tmpdir(), "bench-reports"));
}

/** Resolve and check the options; throws with the sentence to print. Pure apart from reading the file system. */
export function settle(flags) {
  const agent = flags.agent ?? "claude";
  if (!["claude", "codex"].includes(agent)) throw new Error(`--agent is claude or codex, not ${agent}`);
  const arms = String(flags.arms ?? "A,B,C").split(",").map((s) => s.trim()).filter(Boolean);
  for (const a of arms) if (!["A", "B", "C"].includes(a)) throw new Error(`--arms names A, B or C, not ${a}`);
  const real = flags.real === true;
  const given = flags[agent] ?? (real ? agent : path.join(FAKE_BINS, `fake-${agent}${WIN ? ".cmd" : ""}`));
  const bin = resolveBin(given);
  if (!bin) throw new Error(`${given}: no such binary`);
  if (!real && !isFakeBin(bin)) throw new Error(`refusing to run ${bin}: it is not a fake binary; pass --real to run a real CLI`);
  if (real && !flags["account-dir"]) throw new Error("--real needs --account-dir <the CLI's config home>; it is passed to the CLI as it is, never copied");
  if (!real && flags["account-dir"]) throw new Error("--account-dir is for --real runs only; fake runs get an empty home each");
  const accountDir = real ? path.resolve(flags["account-dir"]) : null;
  if (accountDir && !fs.existsSync(accountDir)) throw new Error(`--account-dir ${accountDir}: no such folder`);
  const repeats = Number(flags.repeats ?? 1);
  if (!Number.isInteger(repeats) || repeats < 1) throw new Error("--repeats is a whole number of 1 or more");
  const needSeqd = arms.some((a) => a !== "A");
  const seqd = needSeqd ? (flags.seqd ? resolveBin(flags.seqd) : defaultSeqd()) : null;
  if (needSeqd && !seqd) throw new Error("arms B and C need seqd: pass --seqd <path> or build target/release/seqd");
  const cSeqd = typeof flags["c-seqd"] === "string" ? resolveBin(flags["c-seqd"]) : seqd;
  if (!cSeqd && typeof flags["c-seqd"] === "string") throw new Error(`--c-seqd ${flags["c-seqd"]}: no such binary`);
  const cArgs = typeof flags["c-args"] === "string" ? flags["c-args"].split(/\s+/).filter(Boolean) : [];
  const cEnv = {};
  if (typeof flags["c-env"] === "string") for (const kv of flags["c-env"].split(",")) { const i = kv.indexOf("="); if (i > 0) cEnv[kv.slice(0, i)] = kv.slice(i + 1); }
  const stamp = new Date().toISOString().replace(/[:.]/g, "-");
  const out = flags.out ? path.resolve(flags.out) : path.join(reportsDir(), `bench-${stamp}.csv`);
  return {
    agent, arms, real, bin, accountDir, repeats, seqd, cSeqd, cArgs, cEnv, out,
    runsDir: flags["runs-dir"] ? path.resolve(flags["runs-dir"]) : out.replace(/\.csv$/, "") + "-runs",
    model: typeof flags.model === "string" ? flags.model : null,
    effort: typeof flags.effort === "string" ? flags.effort : null,
    timeoutS: Number(flags.timeout ?? 900),
    holdMinutes: Number(flags["hold-minutes"] ?? 0.1),
    tasksFile: flags.tasks ?? path.join(ROOT, "scripts", "bench-tasks", "tasks.json"),
  };
}

export async function main(argv, log = (s) => process.stdout.write(s + "\n")) {
  const { flags } = parseArgs(argv);
  if (typeof flags.summarize === "string") {
    // An earlier run's CSV: its summary and flips again; nothing is run.
    const rows = parseCsv(fs.readFileSync(flags.summarize, "utf8"));
    const summary = summarize(rows), flipped = flips(rows);
    log(summaryTable(summary));
    log(splitTables(rows));
    log("Flips (the arms disagree on a task's repeat):\n\n" + flipsTable(flipped));
    log("Held-out flips:\n\n" + flipsTable(heldOutFlips(rows)));
    return { rows, summary, flips: flipped, out: flags.summarize };
  }
  const o = settle(flags);
  const tasks = loadTasks(o.tasksFile);
  fs.mkdirSync(o.runsDir, { recursive: true });
  fs.mkdirSync(path.dirname(o.out), { recursive: true });
  const plan = schedule(tasks, o.arms, o.repeats);
  log(`bench-agents: ${tasks.length} task(s) x ${o.arms.join("")} x ${o.repeats} = ${plan.length} run(s), agent ${o.agent}${o.real ? " (REAL CLI)" : " (fake)"}, model ${o.model ?? "default"}, effort ${o.effort ?? "default"}`);
  const rows = [];
  fs.writeFileSync(o.out, COLUMNS.join(",") + "\n");
  for (const item of plan) {
    const row = await runOne(item, o);
    rows.push(row);
    fs.appendFileSync(o.out, csvLine(row) + "\n");
    log(`${row.task} ${row.arm} r${row.repeat}: ${row.pass ? "pass" : "fail"} (${row.outcome}) ${row.wall_ms} ms, ${row.calls ?? "?"} calls, ${row.held ?? "?"} held, ${row.input} in, ${row.output} out, ${row.cache_read} cr, ${row.cache_write} cw, ${row.usd == null ? "unpriced" : "$" + row.usd.toFixed(4)}`);
  }
  const summary = summarize(rows);
  const table = summaryTable(summary);
  const flipped = flips(rows), flipTable = flipsTable(flipped), heldTable = flipsTable(heldOutFlips(rows));
  fs.writeFileSync(o.out.replace(/\.csv$/, "") + ".summary.md", `# bench-agents ${new Date().toISOString()}\n\nAgent ${o.agent}, model ${o.model ?? "default"}, effort ${o.effort ?? "default"}, ${o.real ? "real CLI" : "fake binaries"}.\n\n${table}\n## By split\n\n${splitTables(rows)}\n## Held-out flips\n\nThe held-out split's tasks whose arms disagree; a change is adopted only when none of them goes from pass to fail.\n\n${heldTable}\n## Flips\n\nThe tasks whose arms disagree in a repeat (some passed, some failed).\n\n${flipTable}\nCSV: ${o.out}\nRuns: ${o.runsDir}\n`);
  log("\n" + table);
  log("Flips:\n" + flipTable);
  log("Held-out flips:\n" + heldTable);
  log(`CSV: ${o.out}`);
  return { rows, summary, flips: flipped, out: o.out };
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  main(process.argv.slice(2)).catch((e) => { process.stderr.write(`bench-agents: ${e.message}\n`); process.exit(2); });
}
