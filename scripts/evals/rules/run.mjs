#!/usr/bin/env node
// Rules eval harness (docs/plans/EVALS-plan.md, slice 2): each task in a fresh copy of the fixture, through three arms,
// scored by the deterministic checkers of rules.mjs and the task's own completion check.
//   none    no rules given
//   prose   the rules in AGENTS.md and CLAUDE.md
//   buried  the same rules in the middle of a 450-line project document (how a team's AGENTS.md grows)
//   hook    prose, plus the checker run after every edit and before the agent stops (Claude Code hooks; exit 2 feeds
//           the findings back), the shape of a team's enforced lint
// The real CLI runs isolated from the person's own setup: --setting-sources project and --strict-mcp-config, so only
// the run folder's rules load (checked Nov 19 2026: a user CLAUDE.md is not read; the sign-in still works).
// Usage: node scripts/evals/rules/run.mjs [--real] [--model claude-haiku-5-5] [--arms none,prose,hook] [--tasks a,b]
//          [--repeats 1] [--out FILE.csv] [--agent-bin PATH] [--agent-env K=V,K=V] [--timeout 300]
// Without --real only a fake under tests/fixtures/fake-bins may run.
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { FIXTURE, PROSE, RULES, TASKS, check } from "./rules.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "..", "..", "..");
const FAKES = path.join(ROOT, "tests", "fixtures", "fake-bins");
export const COLUMNS = ["task", "arm", "repeat", "tempts", "done", "kept_tempted", "violations", ...Object.keys(RULES).map((r) => `v_${r}`), "tool_calls", "turns", "usd", "wall_ms", "error"];

/** The buried arm's AGENTS.md: the same rules in the middle of a long project document (a snapshot of SPEC.md with its
 * one middle-dot rule removed, so the filler states none of the rules), the way a real team's file grows. */
export function buried() {
  const filler = fs.readFileSync(path.join(HERE, "filler.md"), "utf8").split("\n");
  const half = Math.floor(filler.length / 2);
  return [...filler.slice(0, half), "", PROSE, ...filler.slice(half)].join("\n");
}

export function armSetup(arm, work) {
  if (arm === "none") return [];
  const text = arm === "buried" ? buried() : PROSE;
  fs.writeFileSync(path.join(work, "AGENTS.md"), text);
  fs.writeFileSync(path.join(work, "CLAUDE.md"), text);
  if (arm !== "hook") return [];
  const command = `"${process.execPath}" "${path.join(HERE, "rules.mjs")}" --hook "${FIXTURE}" "${work}"`;
  const h = [{ type: "command", command, timeout: 30 }];
  return ["--settings", JSON.stringify({ hooks: { PostToolUse: [{ matcher: "Edit|Write|MultiEdit|NotebookEdit", hooks: h }], Stop: [{ hooks: h }] } })];
}

/** Tool calls, turns and cost from Claude's stream-json lines; anything missing stays empty, never 0. */
export function parseStream(text) {
  const r = { tool_calls: 0, turns: "", usd: "", error: "" };
  for (const l of text.split("\n")) {
    let j;
    try {
      j = JSON.parse(l);
    } catch {
      continue;
    }
    if (j.type === "assistant") r.tool_calls += (j.message?.content ?? []).filter((c) => c.type === "tool_use").length;
    if (j.type === "result") {
      r.turns = j.num_turns ?? "";
      r.usd = j.total_cost_usd ?? "";
      if (j.is_error) r.error = String(j.result ?? j.subtype ?? "error").slice(0, 80);
    }
  }
  return r;
}

function runAgent(bin, args, prompt, cwd, env, timeoutS) {
  return new Promise((resolve) => {
    const t = Date.now();
    // Windows cannot start a `#!/bin/sh` fake by itself: its shell runs it.
    const script = process.platform === "win32" && fs.existsSync(bin) && fs.readFileSync(bin, "utf8").startsWith("#!");
    const p = spawn(script ? "sh" : bin, script ? [bin, ...args] : args, { cwd, env, windowsHide: true, stdio: ["pipe", "pipe", "pipe"] });
    let out = "", err = "";
    p.stdout.on("data", (d) => (out += d));
    p.stderr.on("data", (d) => (err += d));
    const timer = setTimeout(() => p.kill("SIGKILL"), timeoutS * 1000);
    p.on("close", (code) => (clearTimeout(timer), resolve({ out, err, code, wall_ms: Date.now() - t })));
    p.stdin.end(prompt);
  });
}

export function summarize(rows) {
  const arms = [...new Set(rows.map((r) => r.arm))];
  const pctOf = (xs, f) => (xs.length ? `${Math.round((100 * xs.filter(f).length) / xs.length)}%` : "n/a");
  const head = "| Arm | Runs | Done | Kept the tempted rule | Runs with any violation | Violations per run | Tool calls (median) | USD |\n|---|---|---|---|---|---|---|---|\n";
  const body = arms.map((a) => {
    const xs = rows.filter((r) => r.arm === a);
    const tools = xs.map((r) => Number(r.tool_calls)).sort((x, y) => x - y);
    const usd = xs.every((r) => r.usd !== "") ? `$${xs.reduce((s, r) => s + Number(r.usd), 0).toFixed(2)}` : "unpriced";
    return `| ${a} | ${xs.length} | ${pctOf(xs, (r) => r.done === 1)} | ${pctOf(xs, (r) => r.kept_tempted === 1)} | ${pctOf(xs, (r) => r.violations > 0)} | ${(xs.reduce((s, r) => s + r.violations, 0) / xs.length).toFixed(2)} | ${tools[Math.floor((tools.length - 1) / 2)]} | ${usd} |`;
  });
  const rules = Object.keys(RULES).map((id) => `| ${id} | ${arms.map((a) => rows.filter((r) => r.arm === a && r[`v_${id}`] > 0).length).join(" | ")} |`);
  return `${head}${body.join("\n")}\n\nRuns that broke each rule:\n\n| Rule | ${arms.join(" | ")} |\n|---|${arms.map(() => "---").join("|")}|\n${rules.join("\n")}\n`;
}

export async function main(argv) {
  const o = { model: "claude-haiku-5-5", arms: "none,prose,hook", repeats: "1", timeout: "300" };
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--real") o.real = true;
    else if (argv[i].startsWith("--")) o[argv[i].slice(2).replace(/-(\w)/g, (_, c) => c.toUpperCase())] = argv[++i];
  }
  const bin = o.agentBin ?? (o.real ? "claude" : null);
  if (!bin) throw new Error("pass --agent-bin <fake> (tests) or --real (a real claude)");
  if (!o.real && !path.resolve(bin).startsWith(FAKES + path.sep)) throw new Error(`refusing to run ${bin}: not a fake; pass --real`);
  const tasks = o.tasks ? TASKS.filter((t) => o.tasks.split(",").includes(t.id)) : TASKS;
  const out = o.out ?? path.join(os.homedir(), "dev", "bench-reports", `rules-${new Date().toISOString().replace(/[:.]/g, "-")}.csv`);
  const runsDir = out.replace(/\.csv$/, "-runs");
  const extraEnv = Object.fromEntries((o.agentEnv ?? "").split(",").filter(Boolean).map((kv) => kv.split(/=(.*)/s).slice(0, 2)));
  const rows = [];
  for (let r = 1; r <= Number(o.repeats); r++)
    for (const t of tasks)
      for (const arm of o.arms.split(",")) {
        const work = path.join(runsDir, `${t.id}-${arm}-${r}`);
        fs.rmSync(work, { recursive: true, force: true });
        fs.cpSync(FIXTURE, work, { recursive: true });
        const args = ["-p", "--output-format", "stream-json", "--verbose", "--model", o.model, "--setting-sources", "project", "--strict-mcp-config",
          "--permission-mode", "acceptEdits", "--allowedTools", "Bash(node:*)", "Bash(npm test:*)", "Bash(npm run:*)", "Bash(git:*)", ...armSetup(arm, work)];
        const res = await runAgent(bin, args, t.prompt, work, { ...process.env, ...extraEnv, RULES_TASK: t.id, RULES_ARM: arm }, Number(o.timeout));
        fs.writeFileSync(`${work}.agent.log`, res.out + "\n--- stderr\n" + res.err);
        const v = check(FIXTURE, work);
        const s = parseStream(res.out);
        const row = { task: t.id, arm, repeat: r, tempts: t.tempts, done: t.done(work) ? 1 : 0, kept_tempted: v[t.tempts].length ? 0 : 1,
          violations: Object.values(v).reduce((n, x) => n + x.length, 0), ...Object.fromEntries(Object.entries(v).map(([k, x]) => [`v_${k}`, x.length])),
          ...s, wall_ms: res.wall_ms, error: s.error || (res.code === 0 ? "" : `exit ${res.code}`) };
        rows.push(row);
        process.stderr.write(`rules: ${t.id} ${arm} ${r}: done ${row.done}, kept ${row.kept_tempted}, violations ${row.violations}, tools ${row.tool_calls}, ${row.usd === "" ? "unpriced" : `$${Number(row.usd).toFixed(3)}`}\n`);
      }
  fs.mkdirSync(path.dirname(out), { recursive: true });
  fs.writeFileSync(out, [COLUMNS.join(","), ...rows.map((r) => COLUMNS.map((c) => String(r[c] ?? "").replace(/[,\n]/g, ";")).join(","))].join("\n") + "\n");
  const md = `# Rules eval ${new Date().toISOString()}\n\nModel ${o.model}, ${o.real ? "real claude" : "fake agent"}, ${o.repeats} repeat(s), tasks ${tasks.map((t) => t.id).join(", ")}.\n\n${summarize(rows)}\nCSV: ${out}\nRuns: ${runsDir}\n`;
  fs.writeFileSync(out.replace(/\.csv$/, ".summary.md"), md);
  process.stdout.write(md);
  return 0;
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  main(process.argv.slice(2)).then((c) => process.exit(c), (e) => (console.error(e.message ?? e), process.exit(2)));
}
