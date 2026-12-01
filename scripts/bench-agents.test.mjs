// Tests for scripts/bench-agents.mjs, against the fake binaries only (tests/fixtures/fake-bins): no real claude, codex or
// account is ever started. The end-to-end cases need a built seqd for arms B and C: SEQD, CARGO_TARGET_DIR or
// target/{release,debug} (see defaultSeqd); without one they skip with a named reason, unless BENCH_REQUIRE_SEQD=1, which makes them fail.
import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import {
  COLUMNS, FAKE_BINS, ROOT, briefArgs, costOf, csvLine, defaultSeqd, fillCheck, flips, flipsTable, heldFromClaudeStream, heldOutFlips, isFakeBin,
  launcher, loadTasks, main, median, p90, parseArgs, parseCsv, priceOf, projectSlug, pyName, rawCliArgs, resolveBin, runCheck, sameFolder, scanClaude,
  scanCodex, schedule, settle, splitTables, summarize, summarizeBySplit, summaryTable, toCsv,
} from "./bench-agents.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const SCRIPT = path.join(HERE, "bench-agents.mjs");
const TASKS = path.join(HERE, "bench-tasks", "tasks.json");
const HARD_TASKS = path.join(HERE, "bench-tasks-hard", "tasks.json");
const TEAM_TASKS = path.join(HERE, "bench-tasks-team", "tasks.json");
const WIN = process.platform === "win32";
const fake = (name) => path.join(FAKE_BINS, `fake-${name}${WIN ? ".cmd" : ""}`);
const tmp = (tag) => fs.mkdtempSync(path.join(os.tmpdir(), `bench-agents-${tag}-`));
const rm = (p) => fs.rmSync(p, { recursive: true, force: true });
const line = (id, ts, model, [i, o, cw, cr], extra = {}) => JSON.stringify({ type: "assistant", sessionId: "s", timestamp: ts, requestId: `req-${id}`, message: { id: `msg-${id}`, model, usage: { input_tokens: i, output_tokens: o, cache_creation_input_tokens: cw, cache_read_input_tokens: cr } }, ...extra }) + "\n";
const SINCE = Date.parse("2026-10-29T10:00:00.000Z");
const AFTER = "2026-10-29T10:00:05.000Z", BEFORE = "2026-10-29T09:59:00.000Z";

test("parseArgs: --k v, --k=v, bare flags and positionals", () => {
  assert.deepEqual(parseArgs(["--arms", "A,B", "--real", "--model=haiku", "x"]), { _: ["x"], flags: { arms: "A,B", real: true, model: "haiku" } });
});

test("projectSlug and sameFolder follow the CLIs' spelling rules", () => {
  assert.equal(projectSlug("C:\\dev\\next"), "C--dev-next");
  assert.equal(projectSlug("/work/run 1"), "-work-run-1");
  assert.ok(sameFolder("\\\\?\\C:\\work\\run1", "C:/work/run1/"));
  assert.ok(!sameFolder("C:/work/run1", "C:/work/run10"));
  if (WIN) assert.ok(sameFolder("c:/Work/Run1", "C:/work/run1"));
});

test("csv: the fixed columns, quoting, and an unpriced run as an empty usd", () => {
  // Changed contract (bench v2): calls, held and split follow usd; a row without them leaves them empty (unknown).
  assert.deepEqual(COLUMNS, ["task", "arm", "model", "effort", "repeat", "pass", "wall_ms", "input", "output", "cache_read", "cache_write", "usd", "calls", "held", "split"]);
  const row = { task: "t,1", arm: "A", model: "m", effort: "", repeat: 1, pass: true, wall_ms: 12, input: 10, output: 5, cache_read: 100, cache_write: 3, usd: null };
  assert.equal(csvLine(row), '"t,1",A,m,,1,true,12,10,5,100,3,,,,');
  assert.equal(csvLine({ ...row, calls: 4, held: 0, split: "held" }), '"t,1",A,m,,1,true,12,10,5,100,3,,4,0,held');
  assert.equal(toCsv([row]).split("\n")[0], COLUMNS.join(","));
  assert.equal(median([3, 1, 2]), 2);
  assert.equal(median([4, 1, 3, 2]), 2.5);
  assert.equal(median([]), null);
});

test("pricing mirrors crates/seq-usage/src/pricing.json: aliases resolve, unknown models are unpriced, never 0", () => {
  const p = priceOf("claude-sonnet-4-6");
  assert.ok(p && p.input > 0);
  assert.deepEqual(priceOf("anthropic/claude-sonnet-4-6-20260101[1m]"), p);
  assert.deepEqual(priceOf("claude-sonnet-4-6-latest"), p);
  assert.equal(priceOf("fake-sonnet"), null);
  assert.equal(costOf("fake-sonnet", 10, 5, 3, 100), null);
  const want = (10 * p.input + 5 * p.output + 3 * p.cache_write + 100 * p.cache_read) / 1e6;
  assert.ok(Math.abs(costOf("claude-sonnet-4-6", 10, 5, 3, 100) - want) < 1e-15);
  assert.equal(costOf("claude-sonnet-4-6", 0, 0, 0, 0), 0, "a priced model with no tokens is $0; only unknown models are unpriced");
});

test("scanClaude counts one project folder from the start on, once per message, and prices known models", () => {
  const cfg = tmp("claude-scan");
  try {
    const mine = path.join(cfg, "projects", "C--work-run1"), other = path.join(cfg, "projects", "C--work-run2");
    fs.mkdirSync(mine, { recursive: true }); fs.mkdirSync(other, { recursive: true });
    const a = line("a1", AFTER, "claude-sonnet-4-6", [10, 5, 3, 100]);
    fs.writeFileSync(path.join(mine, "lead.jsonl"), a + a); // the CLI logs a message twice while streaming
    fs.writeFileSync(path.join(mine, "helper.jsonl"), line("b1", AFTER, "claude-sonnet-4-6", [20, 7, 0, 400]));
    fs.writeFileSync(path.join(mine, "earlier.jsonl"), line("old", BEFORE, "claude-sonnet-4-6", [777777, 1, 1, 1]));
    fs.writeFileSync(path.join(other, "x.jsonl"), line("x1", AFTER, "claude-sonnet-4-6", [555555, 1, 1, 1]));
    const t = scanClaude(cfg, "C--work-run1", SINCE);
    assert.deepEqual([t.input, t.output, t.cache_write, t.cache_read, t.requests, t.unpriced], [30, 12, 3, 500, 2, 0]);
    assert.ok(Math.abs(t.usd - (costOf("claude-sonnet-4-6", 10, 5, 3, 100) + costOf("claude-sonnet-4-6", 20, 7, 0, 400))) < 1e-15);
    // A logged costUSD wins over the estimate; one unpriced call makes the run unpriced.
    fs.appendFileSync(path.join(mine, "helper.jsonl"), line("c1", AFTER, "fake-sonnet", [1, 1, 0, 0]));
    const u = scanClaude(cfg, "C--work-run1", SINCE);
    assert.deepEqual([u.requests, u.unpriced, u.usd, u.input], [3, 1, null, 31]);
    assert.deepEqual(scanClaude(cfg, "C--nothing", SINCE).requests, 0);
  } finally { rm(cfg); }
});

test("scanCodex counts the rollouts of the run folder, however it is spelled, from the start on", () => {
  const home = tmp("codex-scan");
  try {
    const day = path.join(home, "sessions", "2026", "10", "29");
    fs.mkdirSync(day, { recursive: true });
    const roll = (session, cwd, model, ts, [i, c, o], total) => [
      { timestamp: ts, type: "session_meta", payload: { id: session, cwd, timestamp: ts } },
      { timestamp: ts, type: "turn_context", payload: { model } },
      { timestamp: ts, type: "event_msg", payload: { type: "token_count", info: { last_token_usage: { input_tokens: i, cached_input_tokens: c, output_tokens: o, reasoning_output_tokens: 0 }, total_token_usage: { total_tokens: total } } } },
    ].map((x) => JSON.stringify(x)).join("\n") + "\n";
    const cwd = WIN ? "C:\\work\\run1" : "/work/run1";
    fs.writeFileSync(path.join(day, "rollout-a.jsonl"), roll("sa", cwd, "gpt-5", AFTER, [40, 20, 8], 48));
    fs.writeFileSync(path.join(day, "rollout-b.jsonl"), roll("sb", "/work/elsewhere", "gpt-5", AFTER, [999999, 0, 1], 1000000));
    fs.writeFileSync(path.join(day, "rollout-c.jsonl"), roll("sc", cwd, "gpt-5", BEFORE, [888888, 0, 1], 888889));
    const t = scanCodex(home, (WIN ? "c:/work/run1/" : "/work/run1/"), SINCE);
    assert.deepEqual([t.input, t.output, t.cache_read, t.cache_write, t.requests, t.unpriced], [20, 8, 20, 0, 1, 0]);
    assert.equal(t.usd, costOf("gpt-5", 20, 8, 0, 20));
  } finally { rm(home); }
});

test("summarize: completion, medians and total USD per arm; schedule interleaves the arms per task", () => {
  const rows = [
    { arm: "A", pass: true, input: 10, output: 5, cache_read: 100, cache_write: 0, usd: 0.5 },
    { arm: "A", pass: false, input: 30, output: 5, cache_read: 100, cache_write: 0, usd: null },
    { arm: "B", pass: true, input: 20, output: 1, cache_read: 0, cache_write: 0, usd: 0.25 },
  ];
  const s = summarize(rows);
  assert.deepEqual(s.map((x) => [x.arm, x.runs, x.passed, x.pass_pct, x.median_tokens, x.total_usd, x.unpriced_runs]), [["A", 2, 1, 50, 125, 0.5, 1], ["B", 1, 1, 100, 21, 0.25, 0]]);
  const plan = schedule([{ id: "t1" }, { id: "t2" }], ["A", "B"], 2);
  assert.deepEqual(plan.map((p) => `${p.task.id}-${p.arm}-${p.repeat}`), ["t1-A-1", "t1-B-1", "t1-A-2", "t1-B-2", "t2-A-1", "t2-B-1", "t2-A-2", "t2-B-2"]);
});

// Bench v2 fixture runs: two tasks x three repeats per arm, split open and held, with calls, held and wall times.
const run = (task, arm, repeat, pass, o = {}) => ({ task, arm, model: "m", effort: "", repeat, pass, wall_ms: 1000 * repeat, input: 10, output: 5, cache_read: 0, cache_write: 0, usd: 0.1, calls: 3, held: 0, split: "open", ...o });
const V2_FLAKY = [
  // A passes 5 of 6 runs, but t2 failed once: pass^3 is 1 of 2 tasks, below its 83% pass (positive control).
  ...[1, 2, 3].map((r) => run("t1", "A", r, true)), ...[1, 2, 3].map((r) => run("t2", "A", r, r !== 2, { split: "held", calls: 5 + r, held: 1 })),
  // B: t1 every time, t2 once (4 of 6); its t1 runs are unpriced.
  ...[1, 2, 3].map((r) => run("t1", "B", r, true, { wall_ms: 100 * r, usd: null })), ...[1, 2, 3].map((r) => run("t2", "B", r, r === 2, { split: "held", wall_ms: 10_000 })),
];
const V2_STEADY = [
  // Every task passes in all its repeats or in none: pass^3 equals pass (negative control).
  ...[1, 2, 3].map((r) => run("t1", "A", r, true)), ...[1, 2, 3].map((r) => run("t2", "A", r, false, { split: "held" })),
];

test("pass^k: the tasks whose every repeat passed; it differs from pass on a flaky task and equals it on steady ones", () => {
  const flaky = Object.fromEntries(summarize(V2_FLAKY).map((x) => [x.arm, x]));
  assert.deepEqual([flaky.A.passed, flaky.A.runs, flaky.A.tasks_all_passed, flaky.A.tasks, flaky.A.k], [5, 6, 1, 2, 3]);
  assert.notEqual(flaky.A.tasks_all_passed / flaky.A.tasks, flaky.A.passed / flaky.A.runs, "positive control: pass^3 is below pass");
  const steady = summarize(V2_STEADY)[0];
  assert.deepEqual([steady.passed, steady.runs, steady.tasks_all_passed, steady.tasks, steady.k], [3, 6, 1, 2, 3]);
  assert.equal(steady.tasks_all_passed / steady.tasks, steady.passed / steady.runs, "negative control: pass^3 equals pass");
  // k is the fewest repeats any task had: a task cut short counts as what it ran.
  assert.equal(summarize([...V2_STEADY, run("t3", "A", 1, true)])[0].k, 1);
});

test("cost per solved task, median and p90 wall, median calls and held approvals per arm", () => {
  const s = Object.fromEntries(summarize(V2_FLAKY).map((x) => [x.arm, x]));
  assert.ok(Math.abs(s.A.cost_per_solved - 0.6 / 5) < 1e-12, String(s.A.cost_per_solved));
  assert.equal(s.B.cost_per_solved, null, "an unpriced run leaves cost per solved empty, never a partial sum");
  assert.equal(summarize([run("t", "A", 1, false)])[0].cost_per_solved, null, "nothing solved: no cost per solved");
  assert.deepEqual([s.A.median_wall_ms, s.A.p90_wall_ms], [2000, 3000]);
  assert.deepEqual([s.B.median_wall_ms, s.B.p90_wall_ms], [5150, 10_000]);
  assert.deepEqual([p90([1, 2, 3, 4, 5, 6, 7, 8, 9, 10]), p90([5]), p90([])], [9, 5, null]);
  assert.deepEqual([s.A.median_calls, s.A.held], [4.5, 3]);
  assert.deepEqual([s.B.median_calls, s.B.held], [3, 0]);
  const unknown = summarize([run("t", "A", 1, true, { calls: null, held: null })])[0];
  assert.deepEqual([unknown.median_calls, unknown.held], [null, null], "unknown calls and held stay unknown, never 0");
  const t = summaryTable(Object.values(s));
  assert.match(t.split("\n")[0], /^\| Arm \| Runs \| Completion \| pass\^k \| Cost per solved \| Median wall \| p90 wall \| Median calls \| Held \|/);
  assert.match(t, /^\| A \| 6 \| 5\/6 \(83\.3%\) \| 1\/2 \(k=3\) \| \$0\.1200 \| 2 s \| 3 s \| 4\.5 \| 3 \|/m);
  assert.match(t, /^\| B \| 6 \| 4\/6 \(66\.7%\) \| 1\/2 \(k=3\) \| unpriced \| 5\.2 s \| 10 s \| 3 \| 0 \|/m);
});

test("per split: each split's own summary, and the held-out flips on their own", () => {
  const by = summarizeBySplit(V2_FLAKY);
  assert.deepEqual(by.map((x) => x.split), ["open", "held"]);
  const held = Object.fromEntries(by[1].summary.map((x) => [x.arm, x]));
  assert.deepEqual([held.A.passed, held.A.runs, held.A.tasks_all_passed, held.B.passed], [2, 3, 0, 1]);
  const tables = splitTables(V2_FLAKY);
  assert.match(tables, /^### Split open$/m);
  assert.match(tables, /^### Split held$/m);
  // A CSV from before bench v2 has no split: every row is open.
  assert.deepEqual(summarizeBySplit(parseCsv(fs.readFileSync(FLIPS_CSV, "utf8"))).map((x) => x.split), ["open"]);
  // Held-out flips: t2 repeats 1 and 3 (A passed, B failed) and 2 (B passed, A failed); the open t1 never flips.
  assert.deepEqual(heldOutFlips(V2_FLAKY), [
    { task: "t2", repeat: 1, passed: ["A"], failed: ["B"] },
    { task: "t2", repeat: 2, passed: ["B"], failed: ["A"] },
    { task: "t2", repeat: 3, passed: ["A"], failed: ["B"] },
  ]);
  assert.deepEqual(heldOutFlips(V2_FLAKY.map((r) => ({ ...r, split: "open" }))), [], "control: no held split, no held-out flips");
});

test("held approvals of the raw Claude CLI: the permission_denials of its last result line", () => {
  const result = (n) => JSON.stringify({ type: "result", subtype: "success", result: "ok", permission_denials: Array.from({ length: n }, (_, i) => ({ tool_name: "Bash", tool_use_id: `t${i}` })) });
  assert.equal(heldFromClaudeStream([JSON.stringify({ type: "assistant", message: { content: [{ type: "text", text: '"result"' }] } }), result(2)].join("\n")), 2);
  assert.equal(heldFromClaudeStream(result(0)), 0);
  assert.equal(heldFromClaudeStream('{"type":"result","result":"ok"}'), null, "a result line without the field: unknown");
  assert.equal(heldFromClaudeStream("not json\n"), null, "no result line: unknown");
});

const FLIPS_CSV = path.join(ROOT, "tests", "fixtures", "bench-agents", "flips.csv");
const NO_FLIPS_CSV = path.join(ROOT, "tests", "fixtures", "bench-agents", "no-flips.csv");

test("parseCsv reads back what toCsv writes: types, quoting, an empty usd as unpriced", () => {
  // Changed contract (bench v2): the row carries calls, held and split; an empty calls or held is unknown (null), never 0.
  const row = { task: "t,1", arm: "A", model: 'm"x', effort: "", repeat: 2, pass: false, wall_ms: 12, input: 10, output: 5, cache_read: 100, cache_write: 3, usd: null, calls: null, held: null, split: "open" };
  assert.deepEqual(parseCsv(toCsv([row, { ...row, pass: true, usd: 0.25, calls: 7, held: 2, split: "held" }])), [row, { ...row, pass: true, usd: 0.25, calls: 7, held: 2, split: "held" }]);
  // A CSV written before bench v2 (flips.csv has the twelve old columns) still reads, without the new keys.
  const rows = parseCsv(fs.readFileSync(FLIPS_CSV, "utf8"));
  assert.equal(rows.length, 15);
  assert.deepEqual(rows[2], { task: "same-pass", arm: "C", model: "m", effort: "", repeat: 1, pass: true, wall_ms: 100, input: 0, output: 5, cache_read: 0, cache_write: 0, usd: null });
  assert.throws(() => parseCsv("task,arm\nx,A\n"), /columns/);
});

test("flips: exactly the planted (task, repeat) pairs where the arms disagree; identical outcomes give none", () => {
  const f = flips(parseCsv(fs.readFileSync(FLIPS_CSV, "utf8")));
  assert.deepEqual(f, [
    { task: "flip-one", repeat: 1, passed: ["B"], failed: ["A", "C"] },
    { task: "c-regress", repeat: 1, passed: ["A", "B"], failed: ["C"] },
  ]);
  const table = flipsTable(f);
  assert.match(table, /^\| Task \| Repeat \| Passed \| Failed \|$/m);
  assert.match(table, /^\| flip-one \| 1 \| B \| A, C \|$/m);
  assert.match(table, /^\| c-regress \| 1 \| A, B \| C \|$/m);
  assert.equal(table.split("\n").filter((l) => l.startsWith("| ") && !l.startsWith("| Task")).length, 2);
  // Controls: the same runs with the planted failures turned into passes, and a single arm (nothing to compare).
  const none = parseCsv(fs.readFileSync(NO_FLIPS_CSV, "utf8"));
  assert.deepEqual(flips(none), []);
  assert.match(flipsTable([]), /No flips/);
  assert.deepEqual(flips(parseCsv(fs.readFileSync(FLIPS_CSV, "utf8")).filter((r) => r.arm === "B")), []);
});

test("summary: a cache hit ratio per arm, cache_read over input plus cache_read plus cache_write, n/a with no prompt tokens", () => {
  const s = Object.fromEntries(summarize(parseCsv(fs.readFileSync(FLIPS_CSV, "utf8"))).map((x) => [x.arm, x]));
  assert.equal(s.A.cache_hit, 0.9); // 90 of 100 prompt tokens, every run
  assert.equal(s.B.cache_hit, 0.6); // 60 of 20 + 60 + 20
  assert.equal(s.C.cache_hit, null); // no prompt tokens at all: unknown, never 0
  const t = summaryTable(Object.values(s));
  assert.match(t.split("\n")[0], /\| Cache hit \|/);
  // Changed contract (calls-vs-A columns): the row no longer ends at Cache hit.
  assert.match(t, /^\| A \| 5 \|.*\| 90% \|/m);
  assert.match(t, /^\| B \| 5 \|.*\| 60% \|/m);
  assert.match(t, /^\| C \| 5 \|.*\| n\/a \|/m);
});

test("calls over solved runs only, and each arm's median calls against arm A's", () => {
  // A's solved runs called 3,3,3,6,8 -> median 3; B's 3,3,3,3 -> 3. The failed runs' calls do not count.
  const s = Object.fromEntries(summarize(V2_FLAKY).map((x) => [x.arm, x]));
  assert.equal(s.A.median_calls_solved, 3);
  assert.equal(s.B.median_calls_solved, 3);
  assert.equal(summarize([run("t", "A", 1, false)])[0].median_calls_solved, null, "nothing solved: unknown, never 0");
  const t = summaryTable(Object.values(s));
  assert.match(t.split("\n")[0], /\| Calls\/solved \| Calls vs A \|$/);
  assert.match(t, /^\| A \|.*\| 3 \| - \|$/m);
  assert.match(t, /^\| B \|.*\| 3 \| -1\.5 \|$/m);
  const noA = summaryTable(summarize([run("t", "B", 1, true)]));
  assert.match(noA, /^\| B \|.*\| 3 \| n\/a \|$/m, "no arm A: the delta is unknown, never 0");
});

test("--summarize <csv> prints the summary and the flips of an earlier run without running anything", () => {
  const r = spawnSync(process.execPath, [SCRIPT, "--summarize", FLIPS_CSV], { encoding: "utf8", windowsHide: true });
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stdout, /\| Arm \|/);
  assert.match(r.stdout, /^\| flip-one \| 1 \| B \| A, C \|$/m);
});

test("command lines: arm A takes the prompt on stdin and the model and effort as flags; B and C go through seqd brief", () => {
  assert.deepEqual(rawCliArgs("claude", { model: "claude-haiku-5-5", effort: "high" }), ["-p", "--output-format", "stream-json", "--verbose", "--permission-mode", "acceptEdits", "--allowedTools", "Bash(node:*)", "Bash(npm test:*)", "Bash(python:*)", "Bash(py:*)", "--model", "claude-haiku-5-5", "--effort", "high"]);
  assert.deepEqual(rawCliArgs("codex", { model: "gpt-6-luna", effort: "low" }), ["exec", "--json", "--sandbox", "workspace-write", "--skip-git-repo-check", "-m", "gpt-6-luna", "-c", "model_reasoning_effort=low"]);
  const b = briefArgs({ briefFile: "b.md", work: "w", agent: "claude", bin: "c", cfg: "h", report: "r.md", holdMinutes: 0.1, model: "m", effort: "e", extra: ["--lean"] });
  assert.deepEqual(b, ["brief", "b.md", "--project", "w", "--agent", "claude", "--program", "c", "--config-dir", "h", "--report", "r.md", "--json", "--mode", "auto", "--hold-minutes", "0.1", "--model", "m", "--effort", "e", "--lean"]);
  assert.ok(isFakeBin(fake("claude")) && isFakeBin(path.join(FAKE_BINS, "fake-codex")));
  assert.ok(!isFakeBin(process.execPath) && !isFakeBin(path.join(FAKE_BINS, "npm")));
  // The fake runs under `python` or `python3`, whichever the machine has (macOS ships only python3).
  assert.deepEqual(launcher(fake("claude")), { cmd: pyName(), pre: [path.join(FAKE_BINS, "fake-claude")], shell: false });
});

test("refuses a real CLI without --real, --real without --account-dir, and --account-dir without --real", () => {
  assert.throws(() => settle({ arms: "A", claude: process.execPath }), /refusing to run .*not a fake binary.*--real/);
  assert.throws(() => settle({ arms: "A", real: true, claude: process.execPath }), /--real needs --account-dir/);
  assert.throws(() => settle({ arms: "A", "account-dir": os.tmpdir() }), /--account-dir is for --real runs only/);
  const r = spawnSync(process.execPath, [SCRIPT, "--arms", "A", "--claude", process.execPath, "--tasks", TASKS], { encoding: "utf8", windowsHide: true });
  assert.equal(r.status, 2, r.stdout + r.stderr);
  assert.match(r.stderr, /refusing to run/);
  // The script never names or opens credential files: the only files it reads under a home are the usage logs.
  const src = fs.readFileSync(SCRIPT, "utf8");
  assert.ok(!/credentials\.json|auth\.json|oauth_creds|keychain/.test(src), "no credential file names");
  assert.equal((src.match(/\b(cpSync|copyFileSync)\(/g) ?? []).length, 1, "the one copy is the task folder (copyTree); a config home is never copied");
  assert.match(src.split("function copyTree")[1].split("\n")[1], /cpSync\(src, dst/);
});

test("--c-seqd: arm C runs its own seqd build, so a before and an after build interleave in one run; without it C runs B's", async () => {
  const base = { arms: "B,C", seqd: process.execPath };
  assert.equal(settle(base).cSeqd, settle(base).seqd);
  const py = resolveBin("python") ?? resolveBin("python3");
  assert.ok(py, "python or python3 on PATH (the task checks need one too)");
  assert.equal(settle({ ...base, "c-seqd": py }).cSeqd, py);
  assert.throws(() => settle({ ...base, "c-seqd": path.join(os.tmpdir(), "no-such-seqd", "seqd.exe") }), /--c-seqd .*no such binary/);
  // Two stand-ins for two builds (node and the resolved python: each refuses `brief` at once), so no agent and no seqd ever starts.
  const dir = tmp("c-seqd");
  try {
    const { rows } = await main(["--tasks", fakeTasks(dir), "--arms", "B,C", "--seqd", process.execPath, "--c-seqd", py, "--out", path.join(dir, "c.csv")], () => {});
    assert.deepEqual(rows.map((r) => `${r.task}-${r.arm}`), ["write-file-B", "write-file-C", "always-pass-B", "always-pass-C", "always-fail-B", "always-fail-C"]);
    for (const r of rows) {
      const ran = fs.readFileSync(path.join(r.dir, "agent.log"), "utf8").split("\n")[0];
      assert.ok(ran.startsWith(`$ ${r.arm === "C" ? py : process.execPath} brief `), `${r.task}-${r.arm}: ${ran}`);
    }
  } finally { rm(dir); }
});

// Both task sets, derived from their tasks.json: the starter set and the hard set (scripts/bench-tasks-hard/README.md).
for (const [name, file, min, max] of [["starter", TASKS, 6, 10], ["hard", HARD_TASKS, 12, 12], ["team", TEAM_TASKS, 4, 4]]) test(`every ${name} task's check fails on the fixture as shipped and passes with its solution applied`, () => {
  const tasks = loadTasks(file);
  assert.ok(tasks.length >= min && tasks.length <= max, `${tasks.length} tasks`);
  assert.equal(new Set(tasks.map((t) => t.id)).size, tasks.length, "ids are unique");
  for (const t of tasks) {
    const solution = path.join(t.task_dir, "solution");
    assert.ok(fs.existsSync(solution), `${t.id} has a solution folder`);
    assert.ok(!fs.existsSync(path.join(t.source, "solution")) && !fs.readdirSync(t.source).some((f) => /^check\./.test(f)), `${t.id}: the agent's copy holds neither the check nor the solution`);
    const work = tmp(`task-${t.id}`);
    try {
      fs.cpSync(t.source, work, { recursive: true });
      const raw = runCheck(t, work);
      assert.equal(raw.pass, false, `${t.id}: the check must fail before the fix:\n${raw.output}`);
      fs.cpSync(solution, work, { recursive: true });
      const t0 = Date.now();
      const fixed = runCheck(t, work);
      assert.equal(fixed.pass, true, `${t.id}: the check must pass after the fix:\n${fixed.output}`);
      assert.ok(Date.now() - t0 < 30_000, `${t.id}: the check must finish in under 30 s`);
    } finally { rm(work); }
    // The team set also plants a plausible wrong result (wrong/): the check must fail on it too.
    if (name !== "team") continue;
    const wrong = path.join(t.task_dir, "wrong");
    assert.ok(fs.existsSync(wrong), `${t.id} has a wrong folder`);
    const bad = tmp(`wrong-${t.id}`);
    try {
      fs.cpSync(t.source, bad, { recursive: true });
      fs.cpSync(wrong, bad, { recursive: true });
      const r = runCheck(t, bad);
      assert.equal(r.pass, false, `${t.id}: the check must fail on the planted wrong result:\n${r.output}`);
      assert.match(r.output, /AssertionError/, `${t.id}: it fails on an assertion, not a crash`);
    } finally { rm(bad); }
  }
  if (name === "team") {
    const readme = fs.readFileSync(path.join(path.dirname(file), "README.md"), "utf8");
    for (const t of tasks) assert.match(readme, new RegExp(`^\\| \`${t.id}\` \\| .+ \\| .+ \\| .+ \\|$`, "m"), `${t.id} has a README row`);
  }
  if (name === "starter") assert.equal(fillCheck('node "{task_dir}/check.mjs" {work}', { task_dir: "C:\\t" }, "C:\\w"), 'node "C:/t/check.mjs" C:/w');
  if (name === "hard") {
    // The hard set's README explains every task in one table row, and the set is half JS, half Python.
    const readme = fs.readFileSync(path.join(path.dirname(file), "README.md"), "utf8");
    for (const t of tasks) assert.match(readme, new RegExp(`^\\| \`${t.id}\` \\| (JS|Python) \\| .+ \\| .+ \\|$`, "m"), `${t.id} has a README row`);
    assert.equal(tasks.filter((t) => t.id.startsWith("js-")).length, 6);
    assert.equal(tasks.filter((t) => t.id.startsWith("py-")).length, 6);
    // Four held-out tasks, two per language, named in the README's held-out section; the rest are open.
    const held = tasks.filter((t) => t.split === "held").map((t) => t.id);
    assert.equal(held.length, 4, held.join(", "));
    assert.equal(held.filter((id) => id.startsWith("js-")).length, 2);
    assert.deepEqual(tasks.filter((t) => t.split !== "held").map((t) => t.split), Array(8).fill("open"));
    const section = readme.split("## Held-out split")[1] ?? "";
    for (const id of held) assert.ok(section.includes(`\`${id}\``), `${id} is listed in the README's held-out section`);
  }
});

/** A task list for the fakes: fake-claude writes the files named in WRITE blocks of the prompt it is given directly. */
function fakeTasks(dir) {
  const fixture = path.join(dir, "fixture");
  fs.mkdirSync(fixture, { recursive: true });
  fs.writeFileSync(path.join(fixture, "README.md"), "# fixture\n");
  const tasks = [
    { id: "write-file", fixture: "fixture", prompt: "Make done.txt.\nWRITE done.txt\nfinished\nEND\n", check: `node -e "require('fs').accessSync('done.txt')"` },
    { id: "always-pass", fixture: "fixture", prompt: "Say hello.", check: `node -e "process.exit(0)"` },
    { id: "always-fail", fixture: "fixture", prompt: "Say hello.", check: `node -e "process.exit(1)"` },
  ];
  const file = path.join(dir, "tasks.json");
  fs.writeFileSync(file, JSON.stringify(tasks));
  return file;
}

const seqd = defaultSeqd(ROOT, process.env);

/** The skip option for a test that needs a built seqd: a named reason when none is built, nothing when one is.
 *  BENCH_REQUIRE_SEQD=1 (the nightly and any lane that builds seqd) turns the skip back into a failure, so a missing build can never hide there. */
export function seqdSkip(found, env = process.env) {
  if (found || env.BENCH_REQUIRE_SEQD === "1") return false;
  return "no built seqd (set SEQD or CARGO_TARGET_DIR, or build target/release/seqd; BENCH_REQUIRE_SEQD=1 makes this a failure)";
}

test("seqd skip: a named reason with no build, no skip with one, and a failure when the build is required", () => {
  assert.match(seqdSkip(null, {}), /no built seqd/);
  assert.equal(seqdSkip("/x/seqd", {}), false);
  assert.equal(seqdSkip(null, { BENCH_REQUIRE_SEQD: "1" }), false, "required: not skipped, so the assert in the test body fails it");
});

test("end to end on fake-claude: a CSV row per run, interleaved arms, pass from the check, tokens from the fixture", { skip: seqdSkip(seqd) }, async () => {
  assert.ok(seqd, "arms B and C need a built seqd: set SEQD or CARGO_TARGET_DIR, or build target/release/seqd");
  const dir = tmp("e2e");
  try {
    const tasksFile = fakeTasks(dir), out = path.join(dir, "bench.csv");
    const logs = [];
    const { rows, summary } = await main(["--tasks", tasksFile, "--arms", "A,B,C", "--out", out, "--seqd", seqd, "--c-env", "FAKE_ERROR=1", "--c-args", "--hold-minutes 0.01", "--hold-minutes", "0.02"], (s) => logs.push(s));
    const csv = fs.readFileSync(out, "utf8").trim().split("\n");
    assert.equal(csv[0], COLUMNS.join(","));
    assert.equal(csv.length, 1 + 9, "three tasks x three arms");
    assert.deepEqual(rows.map((r) => `${r.task}-${r.arm}`), ["write-file-A", "write-file-B", "write-file-C", "always-pass-A", "always-pass-B", "always-pass-C", "always-fail-A", "always-fail-B", "always-fail-C"]);
    const by = Object.fromEntries(rows.map((r) => [`${r.task}-${r.arm}`, r]));
    // pass follows the hidden check, run in the run folder after the agent (fake-claude acts on the prompt text it is
    // given). Changed contract (bench of Oct 29 2026): a brief of at most 4 KB now travels in the prompt, so the brief's
    // agent sees the WRITE block as the raw CLI does and writes done.txt; B passes like A. It used to hear only where the
    // brief is, and fail. C writes it too: its FAKE_ERROR ends the turn after the fake has acted on the prompt.
    assert.equal(by["write-file-A"].pass, true);
    assert.equal(by["write-file-B"].pass, true);
    assert.equal(by["write-file-C"].pass, true);
    for (const arm of ["A", "B", "C"]) { assert.equal(by[`always-pass-${arm}`].pass, true); assert.equal(by[`always-fail-${arm}`].pass, false); }
    // Arm A: one fake turn, the fixture's usage line, on a model with no price.
    for (const t of ["write-file", "always-pass", "always-fail"]) {
      const r = by[`${t}-A`];
      assert.deepEqual([r.input, r.output, r.cache_read, r.cache_write, r.usd, r.outcome], [10, 5, 100, 3, null, "finished"], JSON.stringify(r));
      assert.ok(r.wall_ms > 0 && r.repeat === 1 && r.model === "" && r.effort === "");
    }
    // Arms B and C: the brief report's numbers equal this script's own scan of the run's config home (two readers, one
    // answer), and are whole fake turns; C ran with its own env (FAKE_ERROR ends the turn as failed) and args.
    for (const arm of ["B", "C"]) for (const t of ["write-file", "always-pass", "always-fail"]) {
      const r = by[`${t}-${arm}`];
      const own = scanClaude(path.join(r.dir, "cfg"), projectSlug(fs.realpathSync(path.join(r.dir, "work"))), 0);
      assert.deepEqual([r.input, r.output, r.cache_read, r.cache_write, r.usd], [own.input, own.output, own.cache_read, own.cache_write, own.usd], `${t}-${arm}: ${JSON.stringify(r)} vs ${JSON.stringify(own)}`);
      assert.ok(r.requests >= 1 && r.input === 10 * r.requests && r.cache_write === 3 * r.requests, JSON.stringify(r));
      assert.equal(r.outcome, arm === "C" ? "failed" : "finished", JSON.stringify(r));
      assert.ok(fs.existsSync(path.join(r.dir, "report.md")) && fs.existsSync(path.join(r.dir, "seq.db")), "its own report and database");
    }
    // The CSV carries the same numbers, with an empty usd for the unpriced model.
    const a = csv.find((l) => l.startsWith("write-file,A,"));
    // Changed contract (bench v2): then calls (one fake request), held (fake-claude's result line has no
    // permission_denials: unknown, empty) and the split (the task names none: open).
    assert.equal(a, "write-file,A,,,1,true," + by["write-file-A"].wall_ms + ",10,5,100,3,,1,,open");
    for (const r of rows) assert.equal(r.calls, r.requests, `${r.task}-${r.arm}: calls are the run's model requests`);
    for (const r of rows) assert.equal(r.held, r.arm === "A" ? null : 0, `${r.task}-${r.arm}: B and C report the brief's unanswered asks (none here)`);
    const s = Object.fromEntries(summary.map((x) => [x.arm, x]));
    // Changed contract, as above: B and C pass write-file now, so each arm passes two of three (always-fail fails).
    assert.deepEqual([s.A.runs, s.A.passed, s.B.passed, s.C.passed, s.A.total_usd, s.A.unpriced_runs], [3, 2, 2, 2, null, 3]);
    assert.equal(s.A.median_tokens, 118);
    assert.ok(logs.some((l) => /\| Arm \|/.test(l)) && fs.existsSync(out.replace(/\.csv$/, ".summary.md")));
    // Every arm passed and failed the same tasks here, so the flips section says there are none.
    const md = fs.readFileSync(out.replace(/\.csv$/, ".summary.md"), "utf8");
    assert.match(md, /## Flips/);
    assert.match(md, /No flips/);
    // Every run had its own folder and its own empty config home, so no run's logs land in another's count.
    assert.equal(new Set(rows.map((r) => r.dir)).size, 9);
  } finally { rm(dir); }
});

test("a priced model, repeats and effort reach the rows; fake-codex arm A counts its rollout", async () => {
  const dir = tmp("e2e-codex");
  try {
    const tasksFile = fakeTasks(dir);
    const one = JSON.parse(fs.readFileSync(tasksFile, "utf8")).slice(1, 2);
    fs.writeFileSync(tasksFile, JSON.stringify(one));
    const quiet = () => {};
    const c = await main(["--tasks", tasksFile, "--arms", "A", "--repeats", "2", "--model", "claude-sonnet-4-6", "--effort", "high", "--out", path.join(dir, "c.csv")], quiet);
    assert.deepEqual(c.rows.map((r) => [r.repeat, r.model, r.effort, r.pass]), [[1, "claude-sonnet-4-6", "high", true], [2, "claude-sonnet-4-6", "high", true]]);
    for (const r of c.rows) assert.ok(Math.abs(r.usd - costOf("claude-sonnet-4-6", 10, 5, 3, 100)) < 1e-15, JSON.stringify(r));
    assert.equal(c.summary[0].total_usd, 2 * costOf("claude-sonnet-4-6", 10, 5, 3, 100));
    const x = await main(["--tasks", tasksFile, "--arms", "A", "--agent", "codex", "--model", "gpt-5", "--out", path.join(dir, "x.csv")], quiet);
    const r = x.rows[0];
    assert.deepEqual([r.input, r.output, r.cache_read, r.cache_write, r.pass, r.outcome], [20, 8, 20, 0, true, "finished"], JSON.stringify(r));
    assert.equal(r.usd, costOf("gpt-5", 20, 8, 0, 20));
    assert.match(fs.readFileSync(path.join(r.dir, "agent.log"), "utf8"), /codex_home=.*cfg/);
  } finally { rm(dir); }
});

// Token gate (lane H slice 1, Nov 15 2026). The fakes emit one fixed usage line per model request, so a run's calls and
// tokens are deterministic. Pinned per arm for two starter tasks; the ceiling is measured + 15% (the prompt_budget.rs
// pattern), so one extra model call or round trip per task fails the gate, and a deliberate change re-pins the numbers.
const TOKEN_MEASURED = { calls: 1, input: 10, output: 5, cache_read: 100, cache_write: 3 };
const TOKEN_ARMS = ["B", "C"];
const TOKEN_TASKS = ["write-file", "always-pass"];

/** The runs that break the ceiling, as readable sentences; none when every run is within measured + 15%. */
function tokenViolations(rows, measured = TOKEN_MEASURED) {
  const out = [];
  for (const r of rows) for (const [k, v] of Object.entries(measured)) {
    const ceiling = Math.floor((v * 115) / 100); // floor: one extra call on a pin of 1 must trip, not hide in rounding
    if (r[k] > ceiling) out.push(`${r.task}-${r.arm}: ${k} ${r[k]} over ${ceiling} (pinned ${v})`);
  }
  return out;
}

test("token gate: the gate itself flags a heavier run and passes a pinned one (positive and negative control)", () => {
  const pinned = { task: "write-file", arm: "B", ...TOKEN_MEASURED };
  assert.deepEqual(tokenViolations([pinned]), []);
  assert.deepEqual(tokenViolations([{ ...pinned, calls: 1, input: 11, cache_read: 115, cache_write: 3 }]), [], "inside +15% of each pin");
  const heavy = tokenViolations([{ ...pinned, calls: 2, input: 20, output: 10, cache_read: 200, cache_write: 6 }]);
  assert.equal(heavy.length, 5, `one extra model call trips every column: ${heavy.join("; ")}`);
});

test("token gate: arms B and C through seqd brief on the fake claude stay at the pinned calls and tokens, three repeats", { skip: seqdSkip(seqd) }, async () => {
  assert.ok(seqd, "arms B and C need a built seqd: set SEQD or CARGO_TARGET_DIR, or build target/release/seqd");
  const dir = tmp("tokengate");
  try {
    const tasksFile = fakeTasks(dir);
    const two = JSON.parse(fs.readFileSync(tasksFile, "utf8")).filter((t) => TOKEN_TASKS.includes(t.id));
    assert.deepEqual(two.map((t) => t.id), TOKEN_TASKS);
    fs.writeFileSync(tasksFile, JSON.stringify(two));
    const { rows } = await main(["--tasks", tasksFile, "--arms", TOKEN_ARMS.join(","), "--repeats", "3", "--out", path.join(dir, "gate.csv"), "--seqd", seqd], () => {});
    assert.equal(rows.length, TOKEN_TASKS.length * TOKEN_ARMS.length * 3);
    assert.deepEqual(tokenViolations(rows), []);
    for (const r of rows) assert.equal(r.outcome, "finished", `${r.task}-${r.arm}: ${JSON.stringify(r)}`);
  } finally { rm(dir); }
});

test("a child that exits before it reads its stdin ends the run with its exit code, without throwing", async () => {
  const { runProcess } = await import("./bench-agents.mjs");
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "bench-stdin-"));
  try {
    for (let k = 0; k < 5; k++) {
      // A megabyte the child never reads: the pipe fills, the child is gone, the write gets EPIPE.
      const r = await runProcess(process.execPath, ["-e", "process.exit(3)"], { cwd: dir, env: process.env, stdin: "x".repeat(1 << 20), timeoutMs: 30_000, shell: false, log: path.join(dir, `run-${k}.log`) });
      assert.equal(r.code, 3);
      assert.ok(!/stdin error/.test(r.err), r.err);
    }
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});
