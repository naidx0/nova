#!/usr/bin/env node
// Local merge train: combines ready lane branches in one persistent worktree (permanently warm cargo target dirs),
// verifies them together in one gate run, bisects out any red branch automatically, and lands the green batch via PR.
//
// Usage:
//   node scripts/train.mjs gate <lane> [<lane> ...] [--worktree PATH] [--no-fetch]
//       the orchestrator's one gate for many lanes: merge them in order onto origin/main in the integration worktree, stop at
//       a conflict naming the lane, run preflight and touched once, and name the lane whose files each red check names.
//       It never pushes, opens a PR or merges anything.
//   node scripts/train.mjs status
//   node scripts/train.mjs run [--branches b1,b2 | --auto] [--dry-run] [--no-fetch] [--worktree PATH]
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { problem as authorshipProblem } from "./authorship.mjs";
import { stamp } from "./batch.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const WIN = process.platform === "win32";
const sh = (cmd, args, opts = {}) => {
  const r = spawnSync(cmd, args, { encoding: "utf8", windowsHide: true, maxBuffer: 1 << 28, ...opts });
  return { code: r.status ?? 1, out: (r.stdout ?? "").trim(), err: (r.stderr ?? r.error?.message ?? "").trim() };
};

/** Default persistent integrator worktree: one stable path so warmTarget and nativeTarget stay warm across trains. */
export const defaultTrainWorktree = () => process.env.VERIFY_TRAIN_WORKTREE ?? (WIN ? "C:/dev/wt-train" : path.join(os.homedir(), "dev", "wt-train"));

/** Order candidate branches: base-red fix/* first, then fast non-native, then heavy native (stable within each tier). */
export function orderBranches(candidates) {
  const rank = (c) => (/^fix\/.*red/i.test(c.branch) ? 0 : c.native ? 2 : 1);
  return candidates.map((c, i) => ({ c, i })).sort((a, b) => rank(a.c) - rank(b.c) || a.i - b.i).map((x) => x.c);
}

/** Reset `wt` to detached `base` and merge each branch cleanly; conflicts abort and move to `skipped`. */
export function mergeCandidates(wt, base, branches, runGit = (args) => sh("git", ["-C", wt, ...args])) {
  const reset = runGit(["checkout", "--detach", "--force", base]);
  if (reset.code !== 0) throw new Error(`cannot checkout ${base} in ${wt}: ${reset.err}`);
  runGit(["clean", "-fd"]);
  const merged = [], skipped = [];
  for (const branch of branches) {
    const m = runGit(["merge", "--no-edit", "--no-ff", branch]);
    if (m.code === 0) merged.push(branch);
    else {
      runGit(["merge", "--abort"]);
      // Only a conflict is a conflict: a merge git refused for another reason (no identity, a locked index) says why.
      const conflict = /CONFLICT|Automatic merge failed/.test(`${m.out}\n${m.err}`);
      skipped.push({ branch, reason: conflict ? "merge conflict" : `merge failed: ${(m.err || m.out).split("\n")[0]}` });
    }
  }
  return { merged, skipped };
}

/** Reset `wt` to detached `base` and merge `branches` in order; the first one that does not merge stops it, its files named. */
export function mergeInOrder(wt, base, branches, runGit = (args) => sh("git", ["-C", wt, ...args])) {
  const reset = runGit(["checkout", "--detach", "--force", base]);
  if (reset.code !== 0) throw new Error(`cannot checkout ${base} in ${wt}: ${reset.err}`);
  runGit(["clean", "-fd"]);
  const merged = [];
  for (const branch of branches) {
    const m = runGit(["merge", "--no-edit", "--no-ff", branch]);
    if (m.code === 0) { merged.push(branch); continue; }
    const conflict = /CONFLICT|Automatic merge failed/.test(`${m.out}\n${m.err}`);
    const files = conflict ? runGit(["diff", "--name-only", "--diff-filter=U"]).out.split("\n").filter(Boolean) : [];
    runGit(["merge", "--abort"]);
    return { merged, stopped: { branch, reason: conflict ? "merge conflict" : `merge failed: ${(m.err || m.out).split("\n")[0]}`, files } };
  }
  return { merged, stopped: null };
}

/** The lanes whose files a red check's log names: a repo path it prints, or the package of a red nextest test. */
export function blame(text, lanes, packages) {
  const paths = new Set(text.match(/\b(?:crates|native|scripts|docs|tests|tools|site|site-nova)\/[\w.\/-]+\.\w+/g) ?? []);
  const dirs = new Set();
  for (const m of text.matchAll(/^\s*(?:FAIL|SIGABRT|SIGSEGV|TIMEOUT)\b(?:.*?\))?\s+(\S+)\s+\S+/gm)) if (packages[m[1]]) dirs.add(packages[m[1]]);
  return Object.entries(lanes).filter(([, files]) => files.some((f) => paths.has(f) || [...dirs].some((d) => f.startsWith(`${d}/`)))).map(([l]) => l).sort();
}

/** Every cargo package's name and its dir under crates/ and native/. */
function packageDirs(root) {
  const out = {};
  for (const top of ["crates", "native"]) {
    let kids = []; try { kids = fs.readdirSync(path.join(root, top)); } catch { continue; }
    for (const k of kids) {
      let text = ""; try { text = fs.readFileSync(path.join(root, top, k, "Cargo.toml"), "utf8"); } catch { continue; }
      const name = /\[package\][^[]*?\bname\s*=\s*"([^"]+)"/.exec(text)?.[1];
      if (name) out[name] = `${top}/${k}`;
    }
  }
  return out;
}

/** Run verify in `wt`, its output streamed and kept; resolves { code, text }. */
function verifyIn(wt, args) {
  return new Promise((ok) => {
    const child = spawn(process.execPath, ["scripts/verify.mjs", ...args], { cwd: wt, stdio: ["ignore", "pipe", "pipe"], windowsHide: true });
    let text = "";
    const keep = (d) => { text += d; process.stdout.write(d); };
    child.stdout.on("data", keep); child.stderr.on("data", keep);
    child.on("error", (e) => ok({ code: 127, text: e.message }));
    child.on("close", (code) => ok({ code: code ?? 1, text }));
  });
}

/** The red steps of a verify run's report, each with the lanes its log names. */
function redOwners(text, lanes, packages) {
  const report = [...text.matchAll(/Report: (\S+\.md)/g)].pop()?.[1];
  if (!report || !fs.existsSync(report)) return [{ step: "(no report)", lanes: blame(text, lanes, packages) }];
  const rows = [];
  for (const m of fs.readFileSync(report, "utf8").matchAll(/^\| (\d+) \| ([^|]+?) \| [^|]* \| [^|]* \| FAIL[^|]* \| \[log\]\(([^)]+)\) \|/gm)) {
    let log = ""; try { log = fs.readFileSync(path.join(path.dirname(report), m[3]), "utf8"); } catch { /* gone */ }
    rows.push({ step: `${m[1]} ${m[2]}`, lanes: blame(log, lanes, packages) });
  }
  return rows.length ? rows : [{ step: "(red, no FAIL row)", lanes: blame(text, lanes, packages) }];
}

async function gateLanes(root, branches, flags) {
  if (!branches.length) { console.error("train gate: name the lane branches, in merge order"); return 64; }
  if (!flags["no-fetch"]) sh("git", ["-C", root, "fetch", "-q", "origin", "main"]);
  const base = sh("git", ["-C", root, "rev-parse", "--verify", "origin/main^{commit}"]).out;
  if (!base) { console.error("train gate: origin/main does not resolve"); return 1; }
  for (const b of branches) {
    const why = authorshipCheck(root, base, b);
    if (why) { console.error(`train gate: STOP at ${b}: ${why} (node scripts/authorship.mjs fix in that lane)`); return 1; }
  }
  const wt = flags.worktree ?? defaultTrainWorktree();
  ensureWorktree(root, wt, base);
  const m = mergeInOrder(wt, base, branches);
  if (m.stopped) {
    console.error(`train gate: STOP at ${m.stopped.branch}: ${m.stopped.reason}${m.stopped.files.length ? ` in ${m.stopped.files.join(", ")}` : ""}; merged before it: ${m.merged.join(", ") || "none"}`);
    return 1;
  }
  const lanes = Object.fromEntries(branches.map((b) => [b, sh("git", ["-C", root, "diff", "--name-only", `${base}...${b}`]).out.split("\n").filter(Boolean)]));
  const packages = packageDirs(wt);
  console.log(`train gate: ${branches.join(", ")} merged onto ${base.slice(0, 12)} in ${wt}; preflight, then touched`);
  const results = [];
  for (const mode of ["preflight", "touched"]) {
    const r = await verifyIn(wt, [mode, "--base", base, "--branch", "train-gate"]);
    results.push({ mode, ...r });
    if (r.code !== 0) break;
  }
  console.log("\ntrain gate summary\n| Run | Exit | Red step | Lanes whose files it names |\n|---|---|---|---|");
  for (const r of results) {
    if (r.code === 0) { console.log(`| ${r.mode} | 0 | | |`); continue; }
    for (const o of redOwners(r.text, lanes, packages)) console.log(`| ${r.mode} | ${r.code} | ${o.step} | ${o.lanes.join(", ") || "none: shared code or already red on main"} |`);
  }
  if (results.length < 2) console.log("| touched | | not run: preflight red | |");
  const pass = results.length === 2 && results.every((r) => r.code === 0);
  console.log(`train gate: ${pass ? "PASS" : "FAIL"}; nothing was pushed or merged`);
  return pass ? 0 : 1;
}

/** Find a green subset via binary split; every returned `passed` set was tested together and passed `testBatch`. */
export async function bisectBatch(branches, testBatch) {
  if (!branches.length) return { passed: [], failed: [] };
  if (await testBatch(branches)) return { passed: [...branches], failed: [] };
  if (branches.length === 1) return { passed: [], failed: [...branches] };
  const mid = Math.ceil(branches.length / 2);
  const left = await bisectBatch(branches.slice(0, mid), testBatch);
  const right = await bisectBatch(branches.slice(mid), testBatch);
  const failed = [...left.failed, ...right.failed];
  if (!left.passed.length) return { passed: right.passed, failed };
  if (!right.passed.length) return { passed: left.passed, failed };
  const both = [...left.passed, ...right.passed];
  if (await testBatch(both)) return { passed: both, failed };
  // Interaction failure between two individually green halves: keep the larger half and defer the smaller.
  const [keep, defer] = left.passed.length >= right.passed.length ? [left.passed, right.passed] : [right.passed, left.passed];
  return { passed: keep, failed: [...failed, ...defer] };
}

/** Local non-main, non-train branches with commits ahead of `base`. */
export function discoverCandidates(root, base = "origin/main") {
  const raw = sh("git", ["-C", root, "for-each-ref", "--format=%(refname:short)", "refs/heads"]).out;
  const out = [];
  for (const branch of raw.split("\n").map((s) => s.trim()).filter(Boolean)) {
    if (branch === "main" || branch.startsWith("train/")) continue;
    const count = Number(sh("git", ["-C", root, "rev-list", "--count", `${base}..${branch}`]).out || 0);
    if (!count) continue;
    const files = sh("git", ["-C", root, "diff", "--name-only", `${base}...${branch}`]).out.split("\n").filter(Boolean);
    const native = files.some((f) => f.startsWith("native/"));
    out.push({ branch, count, files: files.length, native });
  }
  return orderBranches(out);
}

function ensureWorktree(root, wt, base) {
  if (!fs.existsSync(wt)) {
    const add = sh("git", ["-C", root, "worktree", "add", "--detach", wt, base]);
    if (add.code !== 0) throw new Error(`worktree add failed: ${add.err}`);
  }
  if (!WIN) {
    const cache = process.env.XDG_CACHE_HOME ?? path.join(os.homedir(), ".cache");
    const links = [
      [path.join(wt, ".venv-dev"), process.env.SEQ_DEV_VENV ?? path.join(cache, "sequence-dev-venv")],
      [path.join(wt, "tools", "fidelity", ".venv"), process.env.SEQ_FIDELITY_VENV ?? path.join(cache, "sequence-fidelity-venv")],
    ];
    for (const [dst, src] of links) if (!fs.existsSync(dst) && fs.existsSync(src)) try { fs.symlinkSync(src, dst); } catch {}
  }
}

function authorshipCheck(root, base, branch) {
  const r = sh("git", ["-C", root, "log", "--format=%H%x1f%an <%ae>%x1f%B%x1e", `${base}..${branch}`]);
  if (r.code !== 0) return null;
  for (const raw of r.out.split("\x1e").map((x) => x.replace(/^\n/, "")).filter(Boolean)) {
    const [sha, author, message = ""] = raw.split("\x1f");
    const why = authorshipProblem({ author, message });
    if (why) return `${sha.slice(0, 9)} has ${why}`;
  }
  return null;
}

export async function trainMain(argv, root = ROOT) {
  const [cmd, ...rest] = argv;
  const flags = {};
  for (let i = 0; i < rest.length; i++) {
    const k = rest[i].replace(/^--/, "");
    if (["auto", "dry-run", "no-fetch"].includes(k)) flags[k] = true;
    else flags[k] = rest[++i];
  }
  if (cmd === "gate") {
    const branches = [], gf = {};
    for (let i = 0; i < rest.length; i++) {
      if (rest[i] === "--no-fetch") gf["no-fetch"] = true;
      else if (rest[i] === "--worktree") gf.worktree = rest[++i];
      else branches.push(rest[i]);
    }
    return gateLanes(root, branches, gf);
  }
  if (!["status", "run"].includes(cmd)) {
    console.error("usage: node scripts/train.mjs gate <lane> [<lane> ...] [--worktree PATH] [--no-fetch]\n       node scripts/train.mjs status\n       node scripts/train.mjs run [--branches b1,b2 | --auto] [--dry-run] [--no-fetch] [--worktree PATH]");
    return 64;
  }
  if (!flags["no-fetch"]) sh("git", ["-C", root, "fetch", "-q", "origin", "main"]);
  const base = sh("git", ["-C", root, "rev-parse", "--verify", "origin/main^{commit}"]).out;
  if (!base) { console.error("train: origin/main does not resolve"); return 1; }
  const all = discoverCandidates(root, base);
  if (cmd === "status") {
    if (!all.length) { console.log("train: 0 local branches ahead of origin/main"); return 0; }
    console.log("| Branch | Commits | Files | Kind | Authorship |\n|---|---:|---:|---|---|");
    for (const c of all) {
      const auth = authorshipCheck(root, base, c.branch) ? "FAIL" : "ok";
      console.log(`| ${c.branch} | ${c.count} | ${c.files} | ${c.native ? "native" : "fast"} | ${auth} |`);
    }
    return 0;
  }
  const wanted = flags.branches ? flags.branches.split(",").map((s) => s.trim()).filter(Boolean) : flags.auto ? all.map((c) => c.branch) : [];
  if (!wanted.length) { console.error("train run: pass --branches b1,b2 or --auto"); return 64; }
  const skipped = [], ready = [];
  for (const b of wanted) {
    const authErr = authorshipCheck(root, base, b);
    if (authErr) skipped.push({ branch: b, reason: authErr });
    else ready.push(b);
  }
  if (!ready.length) { console.log("train: no eligible branches", skipped); return 1; }
  const wt = flags.worktree ?? defaultTrainWorktree();
  ensureWorktree(root, wt, base);
  const initial = mergeCandidates(wt, base, ready);
  skipped.push(...initial.skipped);
  if (!initial.merged.length) { console.log("train: every branch conflicted with origin/main", skipped); return 1; }
  const testBatch = async (subset) => {
    const m = mergeCandidates(wt, base, subset);
    if (m.merged.length !== subset.length) return false;
    console.log(`train: gating [${subset.join(", ")}] in ${wt}`);
    const r = sh(process.execPath, ["scripts/verify.mjs", "touched", "--base", base], { cwd: wt, stdio: "inherit" });
    return r.code === 0;
  };
  const { passed, failed } = await bisectBatch(initial.merged, testBatch);
  for (const b of failed) skipped.push({ branch: b, reason: "gate failed" });
  console.log(`train summary: passed=[${passed.join(", ")}] skipped=[${skipped.map((s) => `${s.branch} (${s.reason})`).join(", ")}]`);
  if (!passed.length) return 1;
  // Leave wt at the exact green merged tree of `passed`.
  mergeCandidates(wt, base, passed);
  if (flags["dry-run"]) return 0;
  const branch = `train/${stamp().replaceAll(":", "-")}`;
  const co = sh("git", ["-C", wt, "checkout", "-B", branch]);
  if (co.code !== 0) { console.error(co.err); return 1; }
  const push = sh("git", ["-C", wt, "push", "-u", "origin", branch], { stdio: "inherit" });
  if (push.code !== 0) return 1;
  const title = `Merge train: ${passed.join(", ")}`;
  const body = `Automated local merge train gated on \`${base.slice(0, 12)}\`.\n\nIncluded branches:\n${passed.map((b) => `- \`${b}\``).join("\n")}${skipped.length ? `\n\nDeferred:\n${skipped.map((s) => `- \`${s.branch}\`: ${s.reason}`).join("\n")}` : ""}`;
  const pr = sh("gh", ["pr", "create", "--base", "main", "--head", branch, "--title", title, "--body", body], { cwd: wt });
  if (pr.code !== 0) { console.error(pr.err); return 1; }
  console.log(`train PR: ${pr.out}`);
  for (let i = 0; i < 10; i++) {
    const v = sh("gh", ["pr", "view", pr.out, "--json", "mergeable", "-q", ".mergeable"], { cwd: wt });
    if (v.out === "MERGEABLE") break;
    if (v.out === "CONFLICTING") { console.error(`train PR conflicting: ${pr.out}`); return 1; }
    await new Promise((ok) => setTimeout(ok, 2000));
  }
  const merge = sh("gh", ["pr", "merge", pr.out, "--merge", "--delete-branch"], { cwd: wt, stdio: "inherit" });
  if (merge.code !== 0) return 1;
  sh("git", ["-C", root, "fetch", "-q", "origin", "main"]);
  const cur = sh("git", ["-C", root, "rev-parse", "--abbrev-ref", "HEAD"]).out;
  sh("git", ["-C", root, ...(cur === "main" ? ["merge", "--ff-only", "origin/main"] : ["branch", "-f", "main", "origin/main"])]);
  return 0;
}

const invokedAs = (() => { try { return pathToFileURL(fs.realpathSync(process.argv[1])).href; } catch { return null; } })();
if (invokedAs && import.meta.url === invokedAs) process.exit(await trainMain(process.argv.slice(2)));
