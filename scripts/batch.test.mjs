// Run: node --test scripts/batch.test.mjs
// Batched big checks (ticket 21, part C of ticket 16): the queue, one labelled batch run within the heavy slots, the report a
// status page parses, and the ticket each result lands on. Children are a fake verify (a node script) and seqd is a fake: no
// real touched run, browser, claude, codex or gh.
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import { spawnSync } from "node:child_process";
import os from "node:os";
import path from "node:path";
import { addEntry, readQueue, dropEntries, slug, worktrees, parseVerifyReport, ticketRecord, batchReport, parseBatchReport, writeDigest, runBatch, batchMain, jobsOf, heavyDir, BIG_CHECKS, MAX_JOBS } from "./batch.mjs";
import { heavyHome } from "./verify.mjs";

const tmp = (p) => fs.mkdtempSync(path.join(os.tmpdir(), p));
const quiet = async (f) => { const [l, e] = [console.log, console.error]; console.log = () => {}; console.error = () => {}; try { return await f(); } finally { console.log = l; console.error = e; } };

/** A verify report as scripts/verify.mjs writes it for `touched --checks big`, with each check's Ran cell. */
function verifyReport({ verdict = "PASS", branch = "feat/a", head = "a".repeat(40), checks = {} } = {}) {
  return [`# Verify report: touched, ${verdict}`, "", "| | |", "|---|---|", "| When | Thu Oct 30 2026 21:00:00, 95 s |", `| Branch | ${branch} |`, `| Head | ${head} (clean) |`, `| Base | ${"b".repeat(9)} = ${"b".repeat(40)} |`, "",
    "## Steps", "", "| # | Step | Exit | Time | Result | Log |", "|---|---|---|---|---|---|", "| 01 | script tests | 1 | 40.0 s | FAIL | [log](x) |", "",
    "## What `touched` selected", "", "| Path | Rule |", "|---|---|", "| crates/core/src/x.rs | rust-crate |", "",
    "| Check | Selected because | Ran |", "|---|---|---|", ...Object.entries(checks).map(([c, ran]) => `| ${c} | why | ${ran} |`), "",
    "## What `touched` skipped", "", "| Check | Skipped because |", "|---|---|", "| clippy | not affected |", ""].join("\n");
}

test("the queue: add replaces a branch's entry, keeps the others, and drop removes only entries added before the batch began", () => {
  const dir = tmp("batch-q-");
  try {
    assert.deepEqual(readQueue(dir), [], "no file is an empty queue");
    addEntry(dir, { branch: "feat/a", base: "1".repeat(40), ticket: 11, worktree: "C:/w/a" }, 1000);
    addEntry(dir, { branch: "feat/b", base: "2".repeat(40), ticket: null, worktree: "C:/w/b" }, 2000);
    addEntry(dir, { branch: "feat/a", base: "3".repeat(40), ticket: 12, worktree: "C:/w/a2" }, 3000);
    const q = readQueue(dir);
    assert.deepEqual(q.map((e) => [e.branch, e.ticket, e.base[0], e.added]), [["feat/b", null, "2", 2000], ["feat/a", 12, "3", 3000]]);
    // A lane that queued again while the batch ran keeps its new entry (added after the batch's start).
    addEntry(dir, { branch: "feat/b", base: "4".repeat(40), worktree: "C:/w/b" }, 9000);
    dropEntries(dir, ["feat/a", "feat/b"], 5000);
    assert.deepEqual(readQueue(dir).map((e) => [e.branch, e.base[0]]), [["feat/b", "4"]]);
    assert.throws(() => addEntry(dir, { base: "x" }), /branch/);
    assert.throws(() => addEntry(dir, { branch: "HEAD", base: "x" }), /detached/);
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});

test("labels become file-safe slugs; worktrees map branch to path from git's porcelain list", () => {
  assert.equal(slug("Batch 3"), "3");
  assert.equal(slug("Nightly UI / Oct 30"), "nightly-ui-oct-30");
  assert.equal(slug("batch-7"), "7");
  assert.throws(() => slug("  "), /label/);
  const porcelain = ["worktree C:/repo", "HEAD 1111", "branch refs/heads/main", "", "worktree C:/w/a", "HEAD 2222", "branch refs/heads/feat/a", "", "worktree C:/w/d", "HEAD 3333", "detached", ""].join("\n");
  const m = worktrees(porcelain);
  assert.equal(m.get("feat/a"), "C:/w/a");
  assert.equal(m.get("main"), "C:/repo");
  assert.equal(m.size, 2, "a detached worktree has no branch");
});

test("--jobs is capped at the heavy-job limit of 3; zero or junk is a usage error", () => {
  assert.equal(MAX_JOBS, 3);
  assert.equal(jobsOf(undefined), 2);
  assert.equal(jobsOf("1"), 1);
  assert.equal(jobsOf("5"), 3);
  assert.throws(() => jobsOf("0"), /jobs/);
  assert.throws(() => jobsOf("x"), /jobs/);
});

test("a child's verify report gives its verdict, head and each big check's result; checks it did not run are left out", () => {
  const r = parseVerifyReport(verifyReport({ verdict: "FAIL", checks: { "rust tests": "02 pass", "desktop tests": "03 FAIL", "guards": "cached (green at 2026-10-30T20-00-00)", "script tests": "not run (see notes)", "clippy": "not in this run (--checks big)" } }));
  assert.equal(r.passed, false);
  assert.equal(r.head, "a".repeat(40));
  assert.deepEqual(r.checks, [{ check: "rust tests", result: "pass" }, { check: "desktop tests", result: "FAIL" }, { check: "guards", result: "cached" }, { check: "script tests", result: "not run" }]);
  assert.deepEqual(r.failed, ["desktop tests"]);
  // A failure no check owns (the planner, the runner) is named by its failing step.
  const p = parseVerifyReport(verifyReport({ verdict: "FAIL", checks: { "script tests": "not run (see notes)" } }));
  assert.deepEqual(p.failed, ["script tests"]);
  assert.equal(parseVerifyReport("# Something else\n"), null);
  // The workspace Rust test and both apps' (Electron and the native window) are deferred to the batch, not run in the lane.
  assert.deepEqual(BIG_CHECKS, ["rust tests", "desktop tests", "app tests"]);
});

test("a result lands on its own ticket: a failure in checking, gates or review is sent back; a pass in checking moves to gates; nothing else moves", () => {
  const fail = { ticket: 12, result: "fail", failed: ["rust tests", "desktop tests"] }, pass = { ticket: 11, result: "pass", failed: [] };
  for (const s of ["checking", "gates", "review"]) assert.deepEqual(ticketRecord(fail, s, "Batch 3").args, ["ticket", "fail", "12", "--reason", "Batch 3: rust tests, desktop tests failed", "--link", "batch=Batch 3", "--by", "batch"]);
  assert.deepEqual(ticketRecord(pass, "checking", "Batch 3").args, ["ticket", "move", "11", "gates", "--note", "Batch 3 passed", "--link", "batch=Batch 3", "--by", "batch"]);
  // Negative controls: no ticket, a run that never finished, and statuses the line does not allow from here.
  assert.equal(ticketRecord({ ticket: null, result: "pass" }, null, "B").args, null);
  assert.equal(ticketRecord({ ticket: 4, result: "error", failed: [] }, "checking", "B").args, null);
  assert.match(ticketRecord(fail, "building", "B").note, /building/);
  assert.equal(ticketRecord(fail, "building", "B").args, null);
  assert.equal(ticketRecord(pass, "gates", "B").args, null);
  assert.equal(ticketRecord(pass, "done", "B").args, null);
});

test("the batch report has a stable format that parses back row for row", () => {
  const rows = [
    { branch: "feat/a", ticket: 11, head: "a".repeat(40), base: "b".repeat(40), checks: [{ check: "ui e2e", result: "pass" }, { check: "layout audit", result: "cached" }], result: "pass", failed: [], why: "", report: "2026-10-30T21-00-01.md", log: "batch-3-2026-10-30T21-00-00/01-feat-a.log", record: "moved to gates" },
    { branch: "feat/b", ticket: 12, head: "c".repeat(40), base: "b".repeat(40), checks: [{ check: "ui e2e", result: "FAIL" }], result: "fail", failed: ["ui e2e"], why: "", report: "2026-10-30T21-00-03.md", log: "batch-3-2026-10-30T21-00-00/02-feat-b.log", record: "sent back: Batch 3: ui e2e failed" },
    { branch: "fix/c|d", ticket: null, head: null, base: "b".repeat(40), checks: [], result: "error", failed: [], why: "no worktree for fix/c|d", report: null, log: null, record: "no ticket" },
  ];
  const text = batchReport({ label: "Batch 3", id: "2026-10-30T21-00-00", started: Date.UTC(2026, 9, 30, 21), ms: 812_000, jobs: 2, heavy: "C:/dev/.heavy", rows });
  assert.match(text, /^# Batch report: Batch 3, FAIL\n/);
  const back = parseBatchReport(text);
  assert.equal(back.label, "Batch 3");
  assert.equal(back.passed, false);
  assert.equal(back.seconds, 812);
  assert.deepEqual(back.rows.map((r) => [r.branch, r.ticket, r.result, r.checks.map((c) => `${c.check}=${c.result}`).join(","), r.report]), [
    ["feat/a", 11, "pass", "ui e2e=pass,layout audit=cached", "2026-10-30T21-00-01.md"],
    ["feat/b", 12, "fail", "ui e2e=FAIL", "2026-10-30T21-00-03.md"],
    ["fix/c/d", null, "error", "", null],
  ]);
  assert.equal(parseBatchReport(batchReport({ label: "B", id: "x", started: 0, ms: 0, jobs: 1, heavy: "h", rows: rows.slice(0, 1) })).passed, true);
  assert.equal(parseBatchReport("# Verify report: touched, PASS\n"), null);
});

test("digest: newest 25 batch reports keep per-ticket verdicts and linked flaky/quarantine evidence", async () => {
  const dir = tmp("batch-digest-"), saved = process.env.VERIFY_REPORTS;
  const flaky = ["## Flaky", "", "| Test | Where | Reason | Owner | Since |", "|---|---|---|---|---|", "| retry specimen | test.mjs | timing | owner | 2026-10-30 |", ""].join("\n");
  const quarantine = ["## Quarantined", "", "| Test | Where | Ticket | Since | Outcome |", "|---|---|---|---|---|", "| quarantine specimen | test.mjs | 99 | 2026-10-30 | FAILED (non-blocking) |", ""].join("\n");
  const row = (ticket, report, result = "pass") => ({ branch: `feat/t${ticket}`, ticket, report, result, checks: [], failed: result === "fail" ? ["ui e2e"] : [], why: result === "error" ? "no report" : "", record: "flaky quarantined: words are not evidence" });
  try {
    fs.writeFileSync(path.join(dir, "clean.md"), verifyReport());
    fs.writeFileSync(path.join(dir, "flaky.md"), verifyReport() + flaky);
    fs.writeFileSync(path.join(dir, "quarantine.md"), verifyReport() + quarantine);
    fs.writeFileSync(path.join(dir, "both.md"), verifyReport({ verdict: "FAIL" }) + flaky + quarantine);
    fs.writeFileSync(path.join(dir, "invalid.md"), "not a verify report\n" + flaky);
    for (let day = 1; day <= 26; day++) {
      const id = `2026-10-${String(day).padStart(2, "0")}T21-00-00`;
      const rows = day === 26 ? [row(101, "clean.md"), row(102, "flaky.md"), row(103, "quarantine.md"), row(104, "both.md", "fail"), row(105, "missing.md"), row(106, null, "error"), row(null, "invalid.md"), row(107, "../outside.md")] : [row(day === 25 ? 101 : day, "clean.md")];
      const file = path.join(dir, `batch-history-${id}.md`);
      fs.writeFileSync(file, batchReport({ label: "History", id, started: 0, ms: 0, jobs: 1, heavy: "unused", rows }));
      // Oldest report has the newest mtime: selection must use the report stamp, not filesystem copy time.
      fs.utimesSync(file, 2_000_000_000 - day, 2_000_000_000 - day);
    }
    // Standalone verifies, previous digests and live folders do not consume the 25-report window.
    fs.writeFileSync(path.join(dir, "2026-11-01T00-00-00.md"), verifyReport());
    fs.writeFileSync(path.join(dir, "digest-2026-11-01T00-00-00.md"), "old digest");
    fs.mkdirSync(path.join(dir, "batch-live-2026-11-01T00-00-00.md"));
    const result = writeDigest({ dir, now: new Date(2026, 10, 1, 12, 0, 0) });
    assert.equal(path.basename(result.report), "digest-2026-11-01T12-00-00.md");
    assert.equal(result.sources.length, 25);
    assert.match(result.sources[0], /2026-10-26/);
    assert.match(result.sources.at(-1), /2026-10-02/);
    assert.deepEqual(result.rows.slice(0, 8).map((r) => [r.ticket, r.result, r.flaky, r.quarantined]), [
      [101, "pass", false, false], [102, "pass", true, false], [103, "pass", false, true], [104, "fail", true, true],
      [105, "pass", null, null], [106, "error", null, null], [null, "pass", null, null], [107, "pass", null, null],
    ]);
    assert.equal(result.rows.length, 32, "all rows in the 25 reports survive, including ticketless and repeated runs");
    assert.equal(result.rows.filter((r) => r.ticket === 101).length, 2, "a ticket's earlier run is retained");
    const digest = fs.readFileSync(result.report, "utf8");
    assert.match(digest, /\| 104 \| feat\/t104 \| fail \| yes \| yes \|/);
    assert.match(digest, /\| 105 \| feat\/t105 \| pass \| unknown \| unknown \|/);
    assert.equal(result.rows.some((r) => r.ticket === 1), false, "the 26th report is excluded");
    const before = fs.readFileSync(path.join(dir, result.sources[0]), "utf8");
    process.env.VERIFY_REPORTS = dir;
    assert.equal(await quiet(() => batchMain(["digest"])), 0, "the CLI only writes a digest; it runs no checks or ticket commands");
    assert.equal(fs.readFileSync(path.join(dir, result.sources[0]), "utf8"), before);
    const empty = writeDigest({ dir: path.join(dir, "empty") });
    assert.deepEqual(empty.rows, []);
    assert.match(fs.readFileSync(empty.report, "utf8"), /No batch reports found/);
  } finally {
    if (saved === undefined) delete process.env.VERIFY_REPORTS; else process.env.VERIFY_REPORTS = saved;
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

// ---------------------------------------------------------------- the run, end to end on fakes

const FAKE_VERIFY = `
import fs from "node:fs";
import { spawnSync } from "node:child_process"; import path from "node:path";
const [branch, result, ms] = process.argv.slice(2);
const p = (n) => String(n).padStart(2, "0"), d = new Date();
const id = \`\${d.getFullYear()}-\${p(d.getMonth() + 1)}-\${p(d.getDate())}T\${p(d.getHours())}-\${p(d.getMinutes())}-\${p(d.getSeconds())}\`;
const dir = process.env.VERIFY_REPORTS, run = path.join(dir, id);
fs.mkdirSync(run, { recursive: true });
fs.writeFileSync(path.join(run, "live.json"), JSON.stringify({ mode: "touched", branch, pid: process.pid }));
fs.appendFileSync(process.env.FAKE_TIMES, JSON.stringify({ branch, start: Date.now() }) + "\\n");
setTimeout(() => {
  const out = path.join(dir, id + ".md");
  if (fs.existsSync(out)) throw new Error("report id taken: " + id);
  fs.writeFileSync(out, process.env["FAKE_REPORT_" + branch.replace(/\\W/g, "_")]);
  fs.rmSync(path.join(run, "live.json"));
  fs.appendFileSync(process.env.FAKE_TIMES, JSON.stringify({ branch, end: Date.now() }) + "\\n");
  console.log((result === "pass" ? "PASS" : "FAIL") + ": 1 of 1 steps passed. Report: " + out);
  process.exit(result === "pass" ? 0 : 1);
}, Number(ms));
`;
const FAKE_SEQD = `
import fs from "node:fs";
import { spawnSync } from "node:child_process";
const a = process.argv.slice(2);
fs.appendFileSync(process.env.FAKE_SEQD_LOG, JSON.stringify(a) + "\\n");
if (a[1] === "show") { const s = JSON.parse(process.env.FAKE_SEQD_STATUS)[a[2]]; console.log(JSON.stringify({ id: Number(a[2]), status: s })); }
else console.log("{}");
`;

test("batch run: one labelled batch, at most the free heavy slots at once, one report per child, each failure on its own ticket", async () => {
  const root = tmp("batch-run-"), reports = path.join(root, "reports"), heavy = path.join(root, "heavy");
  fs.mkdirSync(reports); fs.mkdirSync(heavy);
  fs.mkdirSync(path.join(heavy, "slot1")); // another lane holds slot1: this batch may use slot2 and slot3 only
  const verify = path.join(root, "fake-verify.mjs"), seqd = path.join(root, "fake-seqd.mjs"), times = path.join(root, "times.jsonl"), seqLog = path.join(root, "seqd.jsonl");
  fs.writeFileSync(verify, FAKE_VERIFY); fs.writeFileSync(seqd, FAKE_SEQD);
  const saved = { ...process.env };
  Object.assign(process.env, {
    VERIFY_REPORTS: reports, VERIFY_HEAVY: heavy, FAKE_TIMES: times, FAKE_SEQD_LOG: seqLog, FAKE_SEQD_STATUS: JSON.stringify({ 11: "checking", 12: "gates", 13: "building" }),
    FAKE_REPORT_feat_a: verifyReport({ branch: "feat/a", checks: { "ui e2e": "02 pass", "layout audit": "03 pass" } }),
    FAKE_REPORT_feat_b: verifyReport({ verdict: "FAIL", branch: "feat/b", checks: { "ui e2e": "02 FAIL", "kit scenes": "03 pass" } }),
    FAKE_REPORT_feat_c: verifyReport({ verdict: "FAIL", branch: "feat/c", checks: { "layout audit": "02 FAIL" } }),
    FAKE_REPORT_feat_q: verifyReport({ branch: "feat/q", checks: { "ui e2e": "02 pass" } }),
  });
  try {
    for (const [branch, ticket] of [["feat/a", 11], ["feat/b", 12], ["feat/c", 13], ["feat/q", null], ["feat/later", 20]]) addEntry(reports, { branch, base: "b".repeat(40), ticket, worktree: path.join(root, branch.replace("/", "-")) });
    for (const b of ["feat-a", "feat-b", "feat-c", "feat-q"]) fs.mkdirSync(path.join(root, b));
    const outcome = { "feat/a": "pass", "feat/b": "fail", "feat/c": "fail", "feat/q": "pass" };
    const res = await quiet(() => runBatch({ label: "Batch 3", branches: ["feat/a", "feat/b", "feat/c", "feat/q"], jobs: 3, seqd, command: (e) => [process.execPath, [verify, e.branch, outcome[e.branch], "1500"]] }));
    assert.equal(res.ok, false, "a failed entry fails the batch");
    assert.match(path.basename(res.digest), /^digest-.*\.md$/);
    assert.match(fs.readFileSync(res.digest, "utf8"), /\| 12 \| feat\/b \| fail \| no \| no \|/, "even a failed batch writes its digest");
    // One report, named for the label, next to the verify reports.
    assert.match(path.basename(res.report), /^batch-3-\d{4}-\d\d-\d\dT\d\d-\d\d-\d\d\.md$/);
    assert.equal(path.dirname(res.report), reports);
    const back = parseBatchReport(fs.readFileSync(res.report, "utf8"));
    assert.deepEqual(back.rows.map((r) => [r.branch, r.ticket, r.result]), [["feat/a", 11, "pass"], ["feat/b", 12, "fail"], ["feat/c", 13, "fail"], ["feat/q", null, "pass"]]);
    assert.deepEqual(back.rows[1].checks, [{ check: "ui e2e", result: "FAIL" }, { check: "kit scenes", result: "pass" }]);
    // Every child got its own verify report (no two started in the same second).
    const ids = back.rows.map((r) => r.report);
    assert.equal(new Set(ids).size, 4, `distinct reports: ${ids}`);
    for (const id of ids) assert.ok(fs.existsSync(path.join(reports, id)), id);
    // Concurrency: never more than the two free slots, and more than one at a time (it is a batch, not a queue of one).
    const ev = fs.readFileSync(times, "utf8").trim().split("\n").map((l) => JSON.parse(l));
    let now = 0, peak = 0;
    for (const e of ev.map((e) => ({ t: e.start ?? e.end, d: e.start ? 1 : -1 })).sort((a, b) => a.t - b.t || a.d - b.d)) { now += e.d; peak = Math.max(peak, now); }
    assert.equal(peak, 2, "two at once: slot1 was taken");
    assert.deepEqual(fs.readdirSync(heavy).sort(), ["slot1"], "the batch released its slots and left the other lane's");
    // Tickets: 11 (checking, pass) moves to gates; 12 (gates, fail) is sent back; 13 (building) is only looked at.
    const calls = fs.readFileSync(seqLog, "utf8").trim().split("\n").map((l) => JSON.parse(l)).filter((a) => a[1] !== "show").sort((a, b) => a[2].localeCompare(b[2]));
    assert.deepEqual(calls, [
      ["ticket", "move", "11", "gates", "--note", "Batch 3 passed", "--link", "batch=Batch 3", "--by", "batch"],
      ["ticket", "fail", "12", "--reason", "Batch 3: ui e2e failed", "--link", "batch=Batch 3", "--by", "batch"],
    ], "only the two tickets the line allows, each with its own result");
    assert.match(back.rows[2].record, /building/);
    // The entries that ran leave the queue; the one not named stays for the next batch.
    assert.deepEqual(readQueue(reports).map((e) => e.branch), ["feat/later"]);
  } finally {
    for (const k of Object.keys(process.env)) if (!(k in saved)) delete process.env[k];
    Object.assign(process.env, saved);
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test("batch run: a gone worktree falls back to a checkout of the head the entry was gated at, and removes it after", async () => {
  // gate-pr.sh gates in a detached worktree that it removes, and the lane's own worktree goes when the PR lands: the queue
  // entry must still be runnable. The entry records its head; the batch checks that sha out itself.
  const root = tmp("batch-head-"), reports = path.join(root, "reports"), heavy = path.join(root, "heavy"), co = path.join(root, "checkout");
  fs.mkdirSync(reports); fs.mkdirSync(heavy); fs.mkdirSync(co);
  const saved = { ...process.env };
  Object.assign(process.env, { VERIFY_REPORTS: reports, VERIFY_HEAVY: heavy });
  try {
    const head = "d".repeat(40);
    assert.equal(addEntry(reports, { branch: "feat/merged", base: "b".repeat(40), head, worktree: path.join(root, "nowhere") }).head, head);
    addEntry(reports, { branch: "feat/nohead", base: "b".repeat(40), worktree: path.join(root, "nowhere") });
    const calls = [], removed = [], cwds = [];
    const checkout = (h) => { calls.push(h); return { dir: co, remove: () => removed.push(h) }; };
    const res = await quiet(() => runBatch({ label: "H", jobs: 1, record: false, porcelain: "", checkout, command: (e, wt) => { cwds.push(wt); return [process.execPath, ["-e", ""]]; } }));
    assert.deepEqual(calls, [head], "only the entry with a recorded head is checked out");
    assert.deepEqual(removed, [head], "the temporary checkout is removed after the run");
    assert.deepEqual(cwds, [co], "the checks ran in the checkout");
    const back = parseBatchReport(fs.readFileSync(res.report, "utf8"));
    const by = Object.fromEntries(back.rows.map((r) => [r.branch, r]));
    assert.doesNotMatch(by["feat/merged"].why, /no worktree/);
    assert.match(by["feat/nohead"].why, /no worktree/, "negative control: no head, no worktree is still an error row");
  } finally {
    for (const k of Object.keys(process.env)) if (!(k in saved)) delete process.env[k];
    Object.assign(process.env, saved);
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test("batch run: an entry that cannot run is an error row that moves no ticket; no slot free is an error, not a hang", async () => {
  const root = tmp("batch-err-"), reports = path.join(root, "reports"), heavy = path.join(root, "heavy");
  fs.mkdirSync(reports); fs.mkdirSync(heavy);
  const seqd = path.join(root, "fake-seqd.mjs"), seqLog = path.join(root, "seqd.jsonl");
  fs.writeFileSync(seqd, FAKE_SEQD);
  const saved = { ...process.env };
  Object.assign(process.env, { VERIFY_REPORTS: reports, VERIFY_HEAVY: heavy, FAKE_SEQD_LOG: seqLog, FAKE_SEQD_STATUS: JSON.stringify({ 5: "checking" }) });
  try {
    addEntry(reports, { branch: "feat/gone", base: "b".repeat(40), ticket: 5, worktree: path.join(root, "nowhere") });
    const res = await quiet(() => runBatch({ label: "B", jobs: 1, seqd, porcelain: "", command: () => [process.execPath, ["-e", "process.exit(3)"]] }));
    const back = parseBatchReport(fs.readFileSync(res.report, "utf8"));
    assert.equal(back.rows[0].result, "error");
    assert.match(back.rows[0].why, /no worktree/);
    assert.equal(fs.existsSync(seqLog) ? fs.readFileSync(seqLog, "utf8").includes("fail") : false, false, "an error is not the ticket's failure");
    // Every slot taken by other lanes: the entry errors after the wait instead of hanging the batch.
    for (const s of ["slot1", "slot2", "slot3"]) fs.mkdirSync(path.join(heavy, s));
    fs.mkdirSync(path.join(root, "w"));
    addEntry(reports, { branch: "feat/w", base: "b".repeat(40), worktree: path.join(root, "w") });
    const res2 = await quiet(() => runBatch({ label: "B2", jobs: 1, seqd, slotWaitMs: 300, command: () => [process.execPath, ["-e", ""]] }));
    const row = parseBatchReport(fs.readFileSync(res2.report, "utf8")).rows.find((r) => r.branch === "feat/w");
    assert.equal(row.result, "error");
    assert.match(row.why, /heavy slot/);
  } finally {
    for (const k of Object.keys(process.env)) if (!(k in saved)) delete process.env[k];
    Object.assign(process.env, saved);
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test("batch run: a slot left by a killed batch is reclaimed, not waited out", async () => {
  const root = tmp("batch-reclaim-"), reports = path.join(root, "reports"), heavy = path.join(root, "heavy");
  fs.mkdirSync(reports); fs.mkdirSync(heavy);
  const seqd = path.join(root, "fake-seqd.mjs");
  fs.writeFileSync(seqd, FAKE_SEQD);
  const saved = { ...process.env };
  Object.assign(process.env, { VERIFY_REPORTS: reports, VERIFY_HEAVY: heavy });
  try {
    // All three slots held by a process that already exited — what a batch killed before its finally could release them leaves.
    const dead = spawnSync(process.execPath, ["-e", ""], { windowsHide: true }).pid;
    for (const s of ["slot1", "slot2", "slot3"]) { const p = path.join(heavy, s); fs.mkdirSync(p); fs.writeFileSync(path.join(p, "pid"), String(dead)); }
    fs.mkdirSync(path.join(root, "w"));
    addEntry(reports, { branch: "feat/w", base: "b".repeat(40), worktree: path.join(root, "w") });
    const res = await quiet(() => runBatch({ label: "R", jobs: 1, seqd, slotWaitMs: 300, command: () => [process.execPath, ["-e", ""]] }));
    const row = parseBatchReport(fs.readFileSync(res.report, "utf8")).rows.find((r) => r.branch === "feat/w");
    assert.match(row.why, /no verify report/, "the slot was reclaimed and the child ran (its report is missing, the slot wait is not)");
  } finally {
    for (const k of Object.keys(process.env)) if (!(k in saved)) delete process.env[k];
    Object.assign(process.env, saved);
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test("the batch command line: add and list, usage errors exit 64, a branch outside the queue needs --base", async () => {
  const reports = tmp("batch-cli-"), saved = process.env.VERIFY_REPORTS;
  process.env.VERIFY_REPORTS = reports;
  try {
    assert.equal(await quiet(() => batchMain(["add", "--branch", "feat/x", "--base", "HEAD", "--ticket", "21", "--worktree", reports])), 0);
    const [e] = readQueue(reports);
    assert.deepEqual([e.branch, e.ticket, e.worktree], ["feat/x", 21, reports]);
    assert.match(e.base, /^[0-9a-f]{40}$/, "the base is resolved to a commit when queued");
    assert.equal(await quiet(() => batchMain(["list"])), 0);
    assert.equal(await quiet(() => batchMain(["add", "--base", "HEAD"])), 64, "no branch");
    assert.equal(await quiet(() => batchMain(["add", "--branch", "feat/y", "--base", "no-such-ref-xyz"])), 64, "base not a commit");
    assert.equal(await quiet(() => batchMain(["add", "--branch", "feat/y", "--base", "HEAD", "--ticket", "abc"])), 64, "ticket not a number");
    assert.equal(await quiet(() => batchMain(["run"])), 64, "a batch needs a label");
    assert.equal(await quiet(() => batchMain(["run", "--label", "B", "--branches", "feat/not-queued"])), 64, "not queued and no --base");
    assert.equal(await quiet(() => batchMain(["run", "--label", "B", "--jobs", "0"])), 64);
    assert.equal(await quiet(() => batchMain(["nope"])), 64);
    assert.equal(await quiet(() => batchMain(["drop", "--branch", "feat/x"])), 0);
    assert.deepEqual(readQueue(reports), []);
  } finally {
    if (saved === undefined) delete process.env.VERIFY_REPORTS; else process.env.VERIFY_REPORTS = saved;
    fs.rmSync(reports, { recursive: true, force: true });
  }
});

test("batch shares the same default heavy-slot folder as verify.mjs", () => {
  const saved = process.env.VERIFY_HEAVY;
  delete process.env.VERIFY_HEAVY;
  try { assert.equal(heavyDir(), heavyHome()); }
  finally { if (saved !== undefined) process.env.VERIFY_HEAVY = saved; }
});

test("batch run: an existing worktree at a different head than the entry was gated at is not used (the gate reuses its worktree per slot)", async () => {
  const root = tmp("batch-reuse-"), reports = path.join(root, "reports"), heavy = path.join(root, "heavy"), co = path.join(root, "checkout"), reused = path.join(root, "gate-slot1");
  fs.mkdirSync(reports); fs.mkdirSync(heavy); fs.mkdirSync(co); fs.mkdirSync(reused);
  // A real repo whose HEAD is some other commit than the entry's head.
  const sh = (...a) => spawnSync("git", a, { cwd: reused, encoding: "utf8", windowsHide: true });
  sh("init", "-q"); sh("-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "x");
  const there = sh("rev-parse", "HEAD").stdout.trim();
  const saved = { ...process.env };
  Object.assign(process.env, { VERIFY_REPORTS: reports, VERIFY_HEAVY: heavy });
  try {
    const head = "e".repeat(40);
    addEntry(reports, { branch: "feat/old", base: "b".repeat(40), head, worktree: reused });
    addEntry(reports, { branch: "feat/same", base: "b".repeat(40), head: there, worktree: reused });
    const calls = [], cwds = [];
    const checkout = (h) => { calls.push(h); return { dir: co, remove: () => {} }; };
    await quiet(() => runBatch({ label: "R", jobs: 1, record: false, porcelain: "", checkout, command: (e, wt) => { cwds.push(wt); return [process.execPath, ["-e", ""]]; } }));
    assert.deepEqual(calls, [head], "the entry whose head is not the worktree's gets its own checkout");
    assert.deepEqual(cwds.sort(), [co, reused].sort(), "the entry whose head matches runs in the worktree");
  } finally {
    for (const k of Object.keys(process.env)) if (!(k in saved)) delete process.env[k];
    Object.assign(process.env, saved);
    fs.rmSync(root, { recursive: true, force: true });
  }
});
