// Batched big checks (ticket 21, part C of ticket 16). Owner: "if we have multiple things that need big checks we can bunch
// those together for more large checks but not all at one time so its clearer and easier to see and work with".
//
// Lanes run their small checks (`touched --defer-big`) and queue the big ones (the two cargo test workspaces; ui e2e, layout audit, kit scenes); the
// orchestrator runs the queue as ONE labelled batch at a set point: `touched --base X --checks big` in each entry's worktree,
// at most 3 at once (each child holds a heavy slot in C:/dev/.heavy), then one report, batch-<label>-<time>.md next to the
// verify reports, with a row per branch and ticket, and each result recorded on its own ticket through `seqd ticket`.
//
//   node scripts/verify.mjs batch add --branch B --base REF [--ticket N] [--worktree PATH]
//   node scripts/verify.mjs batch list | drop --branch B
//   node scripts/verify.mjs batch run --label "Batch 3" [--branches a,b] [--base REF] [--jobs N<=3] [--no-record]
//   node scripts/verify.mjs batch digest
//
// The report format is stable (docs/WORKFLOW.md "Batched big checks"); `parseBatchReport` reads it back.
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { formatGateStats, parseLedger, summarizeLedger } from "./gate-stats.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const WIN = process.platform === "win32";
const EXE = WIN ? ".exe" : "";

/** The checks a lane defers to a batch: the ones that take minutes and a browser, plus the two cargo workspaces
 *  (the workspace Rust test and the native app's), the slowest steps a `touched` run selects. Every other check
 *  runs in the lane. */
export const BIG_CHECKS = ["rust tests", "native tests"];
/** The heavy-job limit: never more children at once than this, whatever --jobs says. */
export const MAX_JOBS = 3;
export const DEFAULT_JOBS = 2;
export const QUEUE_FILE = "batch-queue.json";
const SLOTS = ["slot1", "slot2", "slot3"];
const SLOT_WAIT_MS = 60 * 60_000;
const USAGE = `usage: node scripts/verify.mjs batch add --branch B --base REF [--ticket N] [--worktree PATH]
       node scripts/verify.mjs batch list
       node scripts/verify.mjs batch drop --branch B
       node scripts/verify.mjs batch digest
       node scripts/verify.mjs batch run --label "Batch 3" [--branches a,b] [--base REF] [--jobs N (1 to ${MAX_JOBS})] [--no-record]`;

export const stamp = (d = new Date()) => { const p = (n) => String(n).padStart(2, "0"); return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}T${p(d.getHours())}-${p(d.getMinutes())}-${p(d.getSeconds())}`; };
const isStamp = (s) => /^\d{4}-\d\d-\d\dT\d\d-\d\d-\d\d(?:-\d+)?$/.test(s); // -N: a second another gate took (claimReportId)
/** Where verify reports go (the same rule as scripts/verify.mjs `Run` and crates/core/src/factory.rs `reports_dir`). */
export const reportsDir = () => process.env.VERIFY_REPORTS ?? (WIN ? "C:/dev/verify-reports" : path.join(os.tmpdir(), "verify-reports"));
/** The heavy-job slots every lane shares (docs/WORKFLOW.md): a slot is a folder slot1..slot3 that exists while a job holds it. */
export const heavyDir = () => process.env.VERIFY_HEAVY ?? (WIN ? "C:/dev/.heavy" : path.join(os.homedir(), "dev", ".heavy"));
const sleep = (ms) => new Promise((ok) => setTimeout(ok, ms));
const git = (args, cwd = ROOT) => { const r = spawnSync("git", args, { cwd, encoding: "utf8", windowsHide: true }); return r.status === 0 ? r.stdout.trim() : null; };

// ---------------------------------------------------------------- the queue (<reports>/batch-queue.json)

/** The queued entries, oldest first. No file is an empty queue; a file that does not parse is an error (never a silent empty). */
export function readQueue(dir) {
  const file = path.join(dir, QUEUE_FILE);
  let text;
  try { text = fs.readFileSync(file, "utf8"); } catch (e) { if (e.code === "ENOENT") return []; throw e; }
  const v = JSON.parse(text);
  if (!Array.isArray(v?.entries)) throw new Error(`${file}: no entries list`);
  return v.entries;
}

/** Read, change and write the queue under a lock folder: lanes queue at the same time. A lock older than 30 s was left by a dead process. */
function changeQueue(dir, f) {
  fs.mkdirSync(dir, { recursive: true });
  const lock = path.join(dir, `${QUEUE_FILE}.lock`), t0 = Date.now();
  for (;;) {
    try { fs.mkdirSync(lock); break; } catch (e) {
      if (e.code !== "EEXIST") throw e;
      try { if (Date.now() - fs.statSync(lock).mtimeMs > 30_000) { fs.rmdirSync(lock); continue; } } catch {}
      if (Date.now() - t0 > 60_000) throw new Error(`${lock} has been held for a minute`);
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 50);
    }
  }
  try { const out = f(readQueue(dir)); fs.writeFileSync(path.join(dir, QUEUE_FILE), `${JSON.stringify({ entries: out }, null, 2)}\n`); return out; }
  finally { fs.rmdirSync(lock); }
}

/** Queue a branch's big checks. A branch has one entry: queuing it again replaces it (a new base, ticket or worktree). */
export function addEntry(dir, e, now = Date.now()) {
  if (!e?.branch) throw new Error("a queue entry needs a branch (--branch)");
  if (e.branch === "HEAD") throw new Error("a detached HEAD has no branch to queue: check out the lane's branch or pass --branch");
  if (!e.base) throw new Error("a queue entry needs a base (--base)");
  const entry = { branch: e.branch, base: e.base, ticket: e.ticket ?? null, worktree: e.worktree ?? null, head: e.head ?? null, checks: e.checks ?? [], added: now, by: e.by ?? "" };
  changeQueue(dir, (q) => [...q.filter((x) => x.branch !== e.branch), entry]);
  return entry;
}

/** Remove the entries of `branches` queued at or before `before` (one queued again while a batch ran stays for the next). */
export function dropEntries(dir, branches, before = Infinity) {
  const set = new Set(branches);
  return changeQueue(dir, (q) => q.filter((x) => !(set.has(x.branch) && x.added <= before)));
}

// ---------------------------------------------------------------- pure helpers

/** A label as a file name part: "Batch 3" -> "3", "Nightly UI / Oct 30" -> "nightly-ui-oct-30". */
export function slug(label) {
  const s = String(label ?? "").trim().toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").replace(/^batch-(?=.)/, "");
  if (!s) throw new Error('a batch needs a label (--label "Batch 3")');
  return s;
}

/** `git worktree list --porcelain` -> Map(branch -> worktree path). Detached worktrees have no branch. */
export function worktrees(porcelain) {
  const m = new Map();
  let wt = null;
  for (const l of String(porcelain ?? "").split(/\r?\n/)) {
    if (l.startsWith("worktree ")) wt = l.slice(9);
    else if (l.startsWith("branch refs/heads/") && wt) m.set(l.slice(18), wt);
  }
  return m;
}

/** --jobs: default 2, at most MAX_JOBS; zero or junk is a usage error. */
export function jobsOf(v) {
  if (v === undefined || v === null) return DEFAULT_JOBS;
  const n = Number(v);
  if (!Number.isInteger(n) || n < 1) throw new Error(`--jobs ${v}: a whole number from 1 to ${MAX_JOBS}`);
  return Math.min(n, MAX_JOBS);
}

const cells = (l) => l.trim().replace(/^\|/, "").replace(/\|$/, "").split(" | ").map((c) => c.trim());
const resultOf = (ran) => (/FAIL/.test(ran) ? "FAIL" : /^cached/.test(ran) ? "cached" : /^not run/.test(ran) ? "not run" : /^(not in this run|deferred)/.test(ran) ? null : /\bpass\b/.test(ran) ? "pass" : null);

/**
 * A verify report (scripts/verify.mjs `Run.write`) -> { mode, passed, head, checks: [{ check, result }], failed }. `checks` are the
 * rows of "What `touched` selected" that ran here (pass, FAIL, cached, not run); `failed` names the failed checks, else the failed
 * steps. null when the text is not a verify report.
 */
export function parseVerifyReport(text) {
  const lines = String(text).split(/\r?\n/);
  const m = lines[0]?.match(/^# Verify report: (\S+), (PASS|FAIL)\s*$/);
  if (!m) return null;
  let head = null, section = "";
  const checks = [], steps = [];
  for (const l of lines) {
    if (l.startsWith("## ")) { section = l.trim(); continue; }
    if (!l.startsWith("|")) continue;
    const c = cells(l);
    if (c[0] === "Head") head = c[1]?.split(" ")[0] ?? null;
    else if (section === "## Steps" && c.length === 6 && /^\d\d$/.test(c[0]) && /^FAIL/.test(c[4])) steps.push(c[1]);
    else if (section === "## What `touched` selected" && c.length === 3 && c[0] !== "Check" && !/^-+$/.test(c[0])) { const result = resultOf(c[2]); if (result) checks.push({ check: c[0], result }); }
  }
  const passed = m[2] === "PASS";
  const failedChecks = checks.filter((c) => c.result === "FAIL").map((c) => c.check);
  return { mode: m[1], passed, head, checks, failed: failedChecks.length || passed ? failedChecks : steps.length ? steps : ["verify"] };
}

/**
 * What a row records on its ticket: { args: seqd arguments or null, note }. The line's table decides: a failure in checking, gates
 * or review is `ticket fail` (back to building, one failed round); a pass in checking moves to gates; anything else moves nothing.
 * Both carry `batch=<label>`. A run that did not finish (error) is not the ticket's failure.
 */
export function ticketRecord(row, status, label) {
  if (row.ticket == null) return { args: null, note: "no ticket" };
  const id = String(row.ticket), tail = ["--link", `batch=${label}`, "--by", "batch"];
  if (row.result === "error") return { args: null, note: `not recorded: the checks did not finish; ticket ${id} keeps its place` };
  if (row.result === "fail") {
    const reason = `${label}: ${row.failed.join(", ")} failed`;
    if (["checking", "gates", "review"].includes(status)) return { args: ["ticket", "fail", id, "--reason", reason, ...tail], note: `sent back: ${reason}` };
    return { args: null, note: `not recorded: ticket ${id} is ${status ?? "unknown"}; only checking, gates or review can be sent back` };
  }
  if (status === "checking") return { args: ["ticket", "move", id, "gates", "--note", `${label} passed`, ...tail], note: "moved to gates" };
  return { args: null, note: `not recorded: ticket ${id} is ${status ?? "unknown"}; a pass moves only a ticket in checking` };
}

const cell = (v) => String(v).replaceAll("|", "/");
const short = (sha) => (sha ? sha.slice(0, 12) : "-");
const RESULT = { pass: () => "pass", fail: (r) => `FAIL: ${r.failed.join(", ")}`, error: (r) => `error: ${r.why}` };

/** The batch report (docs/WORKFLOW.md "Batched big checks"): one row per branch, in queue order. */
export function batchReport({ label, id, started, ms, jobs, heavy, rows }) {
  const ok = rows.length > 0 && rows.every((r) => r.result === "pass");
  const n = (k) => rows.filter((r) => r.result === k).length;
  const link = (text, target) => (target ? `[${text}](${target.replaceAll("\\", "/")})` : "none");
  return [
    `# Batch report: ${label}, ${ok ? "PASS" : "FAIL"}`, "",
    "| | |", "|---|---|",
    `| Label | ${cell(label)} |`, `| Id | ${id} |`,
    `| When | ${new Date(started).toString().slice(0, 24)}, ${Math.round(ms / 1000)} s |`,
    `| Jobs | ${jobs} at once, heavy slots in ${heavy} |`,
    `| Entries | ${rows.length}: ${n("pass")} pass, ${n("fail")} fail, ${n("error")} error |`, "",
    "## Results", "",
    "| Branch | Ticket | Head | Base | Checks | Result | Report | Log | Ticket record |", "|---|---|---|---|---|---|---|---|---|",
    ...rows.map((r) => `| ${cell(r.branch)} | ${r.ticket ?? "-"} | ${short(r.head)} | ${short(r.base)} | ${r.checks.length ? r.checks.map((c) => `${cell(c.check)}: ${c.result}`).join("; ") : "none"} | ${cell(RESULT[r.result](r))} | ${link(r.report ? path.basename(r.report, ".md") : "", r.report)} | ${link("log", r.log)} | ${cell(r.record || "-")} |`), "",
    "## Not proved by this batch", "",
    "- the small checks (fmt, clippy, guards, Rust, script and UI unit tests): each lane's `touched --defer-big` ran them, see its own report",
    "- a head newer than the one in its row: a lane that committed after the batch started needs the next batch",
    "- branches together: each ran in its own worktree against its own base, never merged with the others",
    "- an error row: its checks did not run, and its ticket was not moved", "",
  ].join("\n");
}

/** A batch report -> { label, passed, id, when, seconds, jobs, rows: [{ branch, ticket, head, base, checks, result, failed, why, report, log, record }] } or null. */
export function parseBatchReport(text) {
  const lines = String(text).split(/\r?\n/);
  const m = lines[0]?.match(/^# Batch report: (.+), (PASS|FAIL)\s*$/);
  if (!m) return null;
  const out = { label: m[1], passed: m[2] === "PASS", id: null, when: null, seconds: null, jobs: null, rows: [] };
  const target = (x) => x.match(/\]\(([^)]+)\)/)?.[1] ?? null;
  let section = "";
  for (const l of lines) {
    if (l.startsWith("## ")) { section = l.trim(); continue; }
    if (!l.startsWith("|")) continue;
    const c = cells(l);
    if (section !== "## Results") {
      if (c[0] === "Id") out.id = c[1];
      else if (c[0] === "When") { const w = c[1].match(/^(.*), (\d+) s$/); if (w) { out.when = w[1]; out.seconds = Number(w[2]); } }
      else if (c[0] === "Jobs") out.jobs = parseInt(c[1], 10);
      continue;
    }
    if (c.length !== 9 || c[0] === "Branch" || /^-+$/.test(c[0])) continue;
    const [branch, ticket, head, base, checks, result, report, log, record] = c;
    const r = result === "pass" ? { result: "pass", failed: [], why: "" } : result.startsWith("FAIL: ") ? { result: "fail", failed: result.slice(6).split(", "), why: "" } : { result: "error", failed: [], why: result.replace(/^error: /, "") };
    out.rows.push({ branch, ticket: ticket === "-" ? null : Number(ticket), head: head === "-" ? null : head, base: base === "-" ? null : base,
      checks: checks === "none" ? [] : checks.split("; ").map((x) => { const i = x.lastIndexOf(": "); return { check: x.slice(0, i), result: x.slice(i + 2) }; }),
      ...r, report: target(report), log: target(log), record });
  }
  return out;
}

// ---------------------------------------------------------------- digest (read-only evidence; no ticket changes or checks)

/**
 * Summarize the newest 25 batch reports by filename stamp, newest first, preserving each ticket/run observation (no dedupe).
 * Batch rows own the verdict, including runner errors. Flaky/quarantine flags come only from the linked verify report's
 * evidence tables, never from a branch name, ticket record or a later run. Missing evidence is unknown, not a clean pass.
 * Standalone verify reports have no ticket ID, so they supply evidence through batch links rather than extra digest rows.
 * Writes <dir>/digest-<stamp>.md and returns { report, sources, rows }; an empty directory produces an explicit empty digest.
 */
export function writeDigest({ dir = reportsDir(), now = new Date() } = {}) {
  fs.mkdirSync(dir, { recursive: true });
  const pattern = /^batch-[a-z0-9-]+-(\d{4}-\d\d-\d\dT\d\d-\d\d-\d\d)\.md$/;
  const sources = fs.readdirSync(dir, { withFileTypes: true }).filter((e) => e.isFile() && pattern.test(e.name))
    .map((e) => e.name).sort((a, b) => pattern.exec(b)[1].localeCompare(pattern.exec(a)[1]) || b.localeCompare(a)).slice(0, 25);
  const flags = (target) => {
    const unknown = { flaky: null, quarantined: null };
    if (!target) return unknown;
    const file = path.resolve(dir, target), rel = path.relative(path.resolve(dir), file);
    if (rel.startsWith(`..${path.sep}`) || rel === ".." || path.isAbsolute(rel)) return unknown;
    let text;
    try { text = fs.readFileSync(file, "utf8"); } catch (e) { if (["ENOENT", "EISDIR"].includes(e.code)) return unknown; throw e; }
    if (!parseVerifyReport(text)) return unknown;
    let section = "";
    const out = { flaky: false, quarantined: false };
    for (const line of text.split(/\r?\n/)) {
      if (line.startsWith("## ")) { section = line.trim(); continue; }
      if (!["## Flaky", "## Quarantined"].includes(section) || !line.startsWith("|")) continue;
      const c = cells(line);
      if (c.length === 5 && c[0] !== "Test" && !/^-+$/.test(c[0])) out[section === "## Flaky" ? "flaky" : "quarantined"] = true;
    }
    return out;
  };
  const rows = sources.flatMap((source) => {
    const batch = parseBatchReport(fs.readFileSync(path.join(dir, source), "utf8"));
    if (!batch) throw new Error(`${source}: not a batch report`);
    return batch.rows.map((row) => ({ ...row, source, ...flags(row.report) }));
  });
  const flag = (v) => v === null ? "unknown" : v ? "yes" : "no";
  const ledgerFile = path.join(dir, "ledger.jsonl");
  const gateStatsBlock = fs.existsSync(ledgerFile)
    ? [formatGateStats(summarizeLedger(parseLedger(fs.readFileSync(ledgerFile, "utf8"))))]
    : [];
  const report = path.join(dir, `digest-${stamp(now)}.md`);
  fs.writeFileSync(report, [
    "# Batch digest", "", `Newest ${sources.length} batch reports (limit 25), newest first; one row per ticket/branch/run.`, "",
    "Status is the batch verdict; flaky and quarantined are independent flags from the linked verify evidence tables.",
    "Unknown means the linked verify evidence is missing or invalid. Error means the batch checks did not finish.", "",
    "| Ticket | Branch | Status | Flaky | Quarantined | Batch report | Verify report |", "|---|---|---|---|---|---|---|",
    ...rows.map((r) => `| ${r.ticket ?? "-"} | ${cell(r.branch)} | ${r.result} | ${flag(r.flaky)} | ${flag(r.quarantined)} | [batch](${r.source}) | ${r.report ? cell(r.report) : "none"} |`), "",
    ...(!sources.length ? ["No batch reports found.", ""] : []),
    ...gateStatsBlock,
  ].join("\n"), "utf8");
  return { report, sources, rows };
}

// ---------------------------------------------------------------- running a batch

/** A slot whose holder is gone: the pid file names a dead (or unreadable) process, or a bare dir left by a killed
 *  pre-pid run — its mtime stands still, so a minute old means abandoned, not mid-acquisition. */
const pidLive = (pid) => { try { process.kill(pid, 0); return true; } catch (e) { return e.code === "EPERM"; } };
const slotReclaimable = (p) => {
  let pid = null;
  try { pid = Number(fs.readFileSync(path.join(p, "pid"), "utf8")); } catch { /* none */ }
  if (pid !== null) return !Number.isInteger(pid) || pid <= 0 || !pidLive(pid);
  return Date.now() - fs.statSync(p).mtimeMs > 60_000;
};

/** Take a free heavy slot (mkdir is atomic), waiting up to `waitMs`. The slot's path, or null when none came free. */
async function takeSlot(dir, waitMs) {
  fs.mkdirSync(dir, { recursive: true });
  const t0 = Date.now();
  for (;;) {
    for (const s of SLOTS) {
      const p = path.join(dir, s);
      try { fs.mkdirSync(p); return p; } catch (e) {
        if (e.code !== "EEXIST") throw e;
        if (slotReclaimable(p)) {
          fs.rmSync(p, { recursive: true, force: true });
          try { fs.mkdirSync(p); return p; } catch (e2) { if (e2.code !== "EEXIST") throw e2; }
        }
      }
    }
    if (Date.now() - t0 >= waitMs) return null;
    await sleep(Math.min(500, Math.max(50, waitMs / 4)));
  }
}

const stampDirs = (dir) => { try { return fs.readdirSync(dir).filter(isStamp); } catch { return []; } };
const livePid = (dir, d) => { try { return JSON.parse(fs.readFileSync(path.join(dir, d, "live.json"), "utf8")).pid; } catch { return null; } };

/** Wait until a child has taken its report id (its run folder with live.json naming its pid; any new run folder after 10 s, for a
 *  verify.mjs without live.json), then until the clock has left that second, so the next child cannot take the same id. */
async function settle(dir, before, child, exited) {
  const t0 = Date.now();
  let seen = null;
  while (!exited() && Date.now() - t0 < 120_000) {
    const fresh = stampDirs(dir).filter((d) => !before.has(d)).sort();
    seen = fresh.find((d) => livePid(dir, d) === child.pid) ?? (Date.now() - t0 > 10_000 ? fresh.pop() ?? null : null);
    if (seen) break;
    await sleep(100);
  }
  const floor = seen ?? stamp();
  while (stamp() <= floor) await sleep(100);
}

/** The seqd that records tickets: $SEQD, else seqd on PATH, else this tree's release or debug build. A .mjs/.js runs under node (tests). */
export function seqdBin(explicit = null) {
  if (explicit ?? process.env.SEQD) return explicit ?? process.env.SEQD;
  const found = spawnSync(WIN ? "where" : "which", ["seqd"], { encoding: "utf8", windowsHide: true });
  if (found.status === 0 && found.stdout.trim()) return found.stdout.split(/\r?\n/)[0].trim();
  return ["release", "debug"].map((p) => path.join(ROOT, "target", p, `seqd${EXE}`)).find((p) => fs.existsSync(p)) ?? null;
}

function seqd(bin, args) {
  const [c, a] = /\.m?js$/i.test(bin) ? [process.execPath, [bin, ...args]] : [bin, args];
  const r = spawnSync(c, a, { encoding: "utf8", windowsHide: true, timeout: 60_000 });
  return { code: r.status ?? 1, out: (r.stdout ?? "").trim(), err: (r.stderr ?? r.error?.message ?? "").trim() };
}

const quote = (args) => args.map((a) => (/[\s"]/.test(a) ? `"${a.replaceAll('"', '\\"')}"` : a)).join(" ");

/** Record one finished row on its ticket (or say why not) into `row.record`. */
function recordRow(row, label, { record, bin }) {
  if (row.ticket == null) { row.record = "no ticket"; return; }
  if (row.result === "error") { row.record = ticketRecord(row, null, label).note; return; }
  if (!record) { row.record = "not recorded (--no-record)"; return; }
  if (!bin) { row.record = `not recorded: no seqd (set SEQD or build it); see docs/WORKFLOW.md "Batched big checks" for the command`; return; }
  const show = seqd(bin, ["ticket", "show", String(row.ticket), "--json"]);
  let status = null;
  try { status = JSON.parse(show.out).status ?? null; } catch {}
  if (show.code !== 0 || !status) { row.record = `not recorded: seqd ticket show ${row.ticket} failed (${(show.err || show.out).split("\n")[0].slice(0, 120)})`; return; }
  const rec = ticketRecord(row, status, label);
  if (!rec.args) { row.record = rec.note; return; }
  const r = seqd(bin, rec.args);
  row.record = r.code === 0 ? `${rec.note} (batch=${label})` : `seqd refused (exit ${r.code}: ${(r.err || r.out).split("\n")[0].slice(0, 120)}); by hand: seqd ${quote(rec.args)}`;
}

/**
 * Run a batch: the queued entries (or those of `branches`; a branch not queued needs `base`), each as `command(entry, worktree)`
 * (default: that worktree's `scripts/verify.mjs touched --base <base> --checks big`) in its worktree, at most `jobs` at once and each
 * holding a heavy slot. Writes <reports>/batch-<slug>-<stamp>.md and logs in the folder of that name; records each ticket.
 * Entries that ran (pass or fail) leave the queue; error rows stay queued. Resolves to { report, ok, rows }.
 */
/** A throwaway detached checkout of `head` (a sha the shared object store still holds, though its branch was deleted when the PR
 *  landed): { dir, remove } or null. The gate's own worktree and the lane's are gone by the time a batch runs. */
export function defaultCheckout(head) {
  // realpath: on macOS tmpdir is /var/folders (a symlink to /private/var), and the child's entry guard
  // compares a resolved import.meta.url to argv[1] — a symlinked argv[1] never matches, so it exits 0 silently.
  const dir = fs.mkdtempSync(path.join(fs.realpathSync(os.tmpdir()), "batch-wt-"));
  if (git(["worktree", "add", "--detach", dir, head]) === null) { fs.rmSync(dir, { recursive: true, force: true }); return null; }
  return { dir, remove: () => { git(["worktree", "remove", "--force", dir]); fs.rmSync(dir, { recursive: true, force: true }); } };
}

export async function runBatch({ label, branches = null, base = null, jobs = DEFAULT_JOBS, seqd: seqdPath = null, command = null, porcelain = null, slotWaitMs = SLOT_WAIT_MS, record = true, checkout = defaultCheckout }) {
  const dir = reportsDir(), heavy = heavyDir(), id = stamp(), name = `batch-${slug(label)}-${id}`, logs = path.join(dir, name);
  fs.mkdirSync(logs, { recursive: true });
  const t0 = Date.now(), queue = readQueue(dir);
  const entries = branches ? branches.map((b) => queue.find((e) => e.branch === b) ?? { branch: b, base, ticket: null, worktree: null }) : queue;
  for (const e of entries) if (!e.base) throw new Error(`${e.branch} is not queued: queue it (batch add) or pass --base`);
  const wts = worktrees(porcelain ?? git(["worktree", "list", "--porcelain"]) ?? "");
  const cmd = command ?? ((e, wt) => [process.execPath, [path.join(wt, "scripts", "verify.mjs"), "touched", "--base", e.base, "--checks", "big"]]);
  const bin = record ? seqdBin(seqdPath) : null;
  const rows = entries.map((e) => ({ branch: e.branch, ticket: e.ticket ?? null, head: null, base: e.base, checks: [], result: "error", failed: [], why: "", report: null, log: null, record: "" }));
  let gate = Promise.resolve();
  const serial = (f) => { const p = gate.then(f); gate = p.catch(() => {}); return p; };
  const say = (m) => console.log(`[${label}] ${m}`);
  say(`${entries.length} entries, ${jobs} at once, report ${path.join(dir, `${name}.md`)}`);

  async function one(i) {
    const e = entries[i], row = rows[i];
    // A worktree counts only while it is still at the head the entry was gated at: the gate's per-slot worktree is reused by the
    // next PR, so its path outlives its commit (an entry with no head keeps the old rule).
    const atHead = (p) => !e.head || git(["rev-parse", "HEAD"], p) === e.head;
    let wt = [e.worktree, wts.get(e.branch)].find((p) => p && fs.existsSync(p) && atHead(p));
    if (!wt && !e.head) { row.why = `no worktree for ${e.branch}${e.worktree ? ` (${e.worktree} is gone)` : ""}; still queued (batch drop --branch ${e.branch})`; return; }
    const slot = await takeSlot(heavy, slotWaitMs);
    if (!slot) { row.why = `no heavy slot free in ${heavy} after ${Math.round(slotWaitMs / 1000)} s; still queued`; return; }
    fs.writeFileSync(path.join(slot, "pid"), String(process.pid));
    let co = null;
    try {
      if (!wt) {
        co = checkout(e.head);
        if (!co) { row.why = `no worktree for ${e.branch} (${e.worktree} is gone) and ${e.head.slice(0, 12)} could not be checked out; still queued`; return; }
        wt = co.dir;
      }
      const log = path.join(logs, `${String(i + 1).padStart(2, "0")}-${e.branch.replace(/[^\w.-]+/g, "-")}.log`);
      row.log = path.relative(dir, log);
      const [c, a] = cmd(e, wt);
      const { done } = await serial(async () => {
        const before = new Set(stampDirs(dir)), fd = fs.openSync(log, "w");
        let code = null;
        const child = spawn(c, a, { cwd: wt, env: { ...process.env, VERIFY_HOLDS_SLOT: "1" }, stdio: ["ignore", fd, fd], windowsHide: true });
        const done = new Promise((ok) => { child.on("error", (err) => { fs.writeSync(fd, `spawn failed: ${err.message}\n`); }); child.on("close", (x) => { code = x ?? 1; fs.closeSync(fd); ok(code); }); });
        say(`${e.branch}: started in ${path.basename(slot)} (${path.relative(dir, log)})`);
        await settle(dir, before, child, () => code !== null);
        return { done }; // not the promise itself: an async function would wait for it, and the children would run one by one
      });
      const code = await done;
      const text = fs.readFileSync(log, "utf8");
      const file = [...text.matchAll(/Report: (.+\.md)\s*$/gm)].pop()?.[1]?.trim();
      const parsed = file && fs.existsSync(file) ? parseVerifyReport(fs.readFileSync(file, "utf8")) : null;
      if (!parsed) { row.why = `no verify report (exit ${code}); see the log; still queued`; return; }
      Object.assign(row, { report: path.relative(dir, file), head: parsed.head, checks: parsed.checks, result: parsed.passed && code === 0 ? "pass" : "fail", failed: parsed.passed && code !== 0 ? [`verify exit ${code}`] : parsed.failed });
    } finally { co?.remove(); fs.rmSync(slot, { recursive: true, force: true }); }
  }

  let next = 0;
  await Promise.all(Array.from({ length: Math.min(jobs, entries.length) }, async () => {
    while (next < entries.length) {
      const i = next++;
      try { await one(i); } catch (err) { rows[i].why = `${err.message.split("\n")[0]}; still queued`; rows[i].result = "error"; }
      recordRow(rows[i], label, { record, bin });
      say(`${rows[i].branch}: ${RESULT[rows[i].result](rows[i])}; ticket: ${rows[i].record}`);
    }
  }));
  const ran = rows.filter((r) => r.result !== "error").map((r) => r.branch);
  if (ran.length) dropEntries(dir, ran, t0);
  const report = path.join(dir, `${name}.md`);
  fs.writeFileSync(report, batchReport({ label, id, started: t0, ms: Date.now() - t0, jobs, heavy, rows }), "utf8");
  const ok = rows.length > 0 && rows.every((r) => r.result === "pass");
  say(`${ok ? "PASS" : "FAIL"}: ${rows.filter((r) => r.result === "pass").length} of ${rows.length} passed. Report: ${report}`);
  const digest = writeDigest({ dir }).report;
  say(`Digest: ${digest}`);
  return { report, ok, rows, digest };
}

// ---------------------------------------------------------------- the command line (verify.mjs batch ...)

export async function batchMain(argv) {
  const [sub, ...rest] = argv;
  const flags = {};
  for (let i = 0; i < rest.length; i++) { const k = rest[i].replace(/^--/, ""); if (k === "no-record") flags[k] = true; else flags[k] = rest[++i]; }
  const usage = (msg) => { console.error(`${msg}\n${USAGE}`); return 64; };
  const dir = reportsDir();
  const commit = (ref) => git(["rev-parse", "--verify", `${ref}^{commit}`]);
  try {
    if (sub === "digest") {
      console.log(`Digest: ${writeDigest({ dir }).report}`);
      return 0;
    }
    if (sub === "add") {
      if (!flags.branch) return usage("batch add: missing --branch");
      if (!flags.base) return usage("batch add: missing --base (the commit the branch started from)");
      const base = commit(flags.base);
      if (!base) return usage(`--base ${flags.base} is not a commit`);
      if (flags.ticket !== undefined && !/^\d+$/.test(flags.ticket)) return usage(`--ticket ${flags.ticket} is not a ticket id`);
      const e = addEntry(dir, { branch: flags.branch, base, ticket: flags.ticket === undefined ? null : Number(flags.ticket), worktree: flags.worktree ? path.resolve(flags.worktree) : null, by: "batch add" });
      console.log(`queued ${e.branch} (base ${base.slice(0, 12)}${e.ticket != null ? `, ticket ${e.ticket}` : ""}) in ${path.join(dir, QUEUE_FILE)}`);
      return 0;
    }
    if (sub === "list") {
      const q = readQueue(dir);
      if (!q.length) console.log(`nothing queued (${path.join(dir, QUEUE_FILE)})`);
      for (const e of q) console.log(`${e.branch}  base ${short(e.base)}  ticket ${e.ticket ?? "-"}  ${e.checks?.length ? e.checks.join(", ") : "big checks"}  queued ${new Date(e.added).toString().slice(0, 24)}  ${e.worktree ?? "(worktree from git)"}`);
      return 0;
    }
    if (sub === "drop") {
      if (!flags.branch) return usage("batch drop: missing --branch");
      dropEntries(dir, [flags.branch]);
      console.log(`dropped ${flags.branch}`);
      return 0;
    }
    if (sub === "run") {
      const label = flags.label;
      try { slug(label); } catch (e) { return usage(e.message); }
      let jobs;
      try { jobs = jobsOf(flags.jobs); } catch (e) { return usage(e.message); }
      const base = flags.base ? commit(flags.base) : null;
      if (flags.base && !base) return usage(`--base ${flags.base} is not a commit`);
      const branches = flags.branches ? flags.branches.split(",").map((b) => b.trim()).filter(Boolean) : null;
      const q = readQueue(dir);
      for (const b of branches ?? []) if (!base && !q.some((e) => e.branch === b)) return usage(`${b} is not queued: queue it (batch add) or pass --base`);
      if (!(branches ?? q).length) { console.log(`nothing queued (${path.join(dir, QUEUE_FILE)}): no batch run`); return 0; }
      return (await runBatch({ label, branches, base, jobs, record: !flags["no-record"] })).ok ? 0 : 1;
    }
  } catch (e) { console.error(`batch: ${e.message}`); return 1; }
  return usage(sub ? `batch: no command ${sub}` : "batch: what to do?");
}
