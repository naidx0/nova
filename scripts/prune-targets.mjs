// Delete cargo target dirs nobody needs: `node scripts/prune-targets.mjs [--root C:/dev] [--base REF] [--days 7] [--idle-min 60] [--keep NAME ...] [--yes]`
// Dry run by default: prints a table of every candidate, the verdict and the reason; `--yes` deletes the ones marked DELETE.
// Candidates: <root>/target-* and <worktree>/target for every git worktree. A dir is DELETE when it is not in use and
//   - its owner is gone (no worktree with the same wave number, for root dirs; the worktree's own dir is gone), or
//   - every owner's branch is already merged into --base (and is not the base itself), or
//   - nothing in it changed for --days days.
// Never touched: a dir changed in the last --idle-min minutes, a dir the OS will not let us rename (an open handle: a
// running cargo, rustc, linker, test binary or antivirus scan), the dir in $CARGO_TARGET_DIR of this process, a --keep name,
// and the owners of the base branch and the main checkout (the integration lane's warm dir).
import { createHash } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { targetUsers } from "./verify.mjs";

/** Newest mtime (ms) among the dir, its children and grandchildren: cheap, and cargo touches those on every build. */
export function newestMtime(dir) {
  let m = fs.statSync(dir).mtimeMs;
  const bump = (p) => { try { m = Math.max(m, fs.statSync(p).mtimeMs); } catch { /* vanished */ } };
  let kids = [];
  try { kids = fs.readdirSync(dir); } catch { return m; }
  for (const k of kids) {
    const p = path.join(dir, k); bump(p);
    try { if (fs.statSync(p).isDirectory()) for (const g of fs.readdirSync(p)) bump(path.join(p, g)); } catch { /* skip */ }
  }
  return m;
}

export function dirBytes(dir) {
  let n = 0;
  const walk = (p) => { let es = []; try { es = fs.readdirSync(p, { withFileTypes: true }); } catch { return; } for (const e of es) { const f = path.join(p, e.name); if (e.isDirectory()) walk(f); else try { n += fs.statSync(f).size; } catch { /* skip */ } } };
  walk(dir);
  return n;
}

/** True when a live verify run holds the dir, or the OS will not let us rename it away and back (an open handle, on Windows only). */
export function inUse(dir) {
  if (targetUsers(dir, { self: 0 }).length) return true;
  const probe = `${dir}.prune-probe`;
  try { fs.renameSync(dir, probe); } catch { return true; }
  try { fs.renameSync(probe, dir); } catch { return true; }
  return false;
}

const wave = (name) => (/(\d+)/.exec(name) ?? [])[1] ?? null;
const targetHash = (name) => (/^target-(?:gate|native|slot\d+)-([0-9a-f]{8})$/.exec(name) ?? [])[1] ?? null;
export const worktreeHash = (p) => createHash("sha1").update(path.resolve(p).split(path.sep).join("/").toLowerCase()).digest("hex").slice(0, 8);

/**
 * Pure planning step. `worktrees` = [{ path, branch }], `isMerged(branch)` and `isBase(branch)` answer from git.
 * Returns [{ dir, verdict: "DELETE"|"KEEP", reason }] for every candidate.
 */
export function plan({ root, worktrees, isMerged, isBase, now = Date.now(), days = 7, idleMin = 60, keep = [], mainPath, envTarget, existsDir = (p) => fs.existsSync(p), mtime = newestMtime, busy = inUse }) {
  const norm = (p) => path.resolve(p).replaceAll("\\", "/").toLowerCase();
  const byHash = new Map(worktrees.map((t) => [worktreeHash(t.path), t]));
  const cands = [];
  let names = [];
  try { names = fs.readdirSync(root); } catch { /* no root */ }
  for (const n of names) {
    if (!/^target(-|$)/.test(n)) continue;
    const p = path.join(root, n);
    try { if (!fs.statSync(p).isDirectory()) continue; } catch { continue; }
    const hash = targetHash(n);
    const w = hash ? null : wave(n);
    const owners = hash ? (byHash.has(hash) ? [byHash.get(hash)] : []) : w ? worktrees.filter((t) => wave(path.basename(t.path)) === w) : [];
    cands.push({ dir: p, name: n, owners, rootDir: true, wave: w, hash });
  }
  for (const t of worktrees) {
    for (const sub of ["target", path.join("native", "target")]) {
      const p = path.join(t.path, sub);
      if (existsDir(p)) cands.push({ dir: p, name: `${path.basename(t.path)}/${sub.replaceAll("\\", "/")}`, owners: [t], rootDir: false });
    }
  }
  const out = [];
  for (const c of cands) {
    const verdict = (v, reason) => out.push({ dir: c.dir, verdict: v, reason, owners: c.owners.map((o) => o.branch) });
    if (keep.some((k) => c.name === k || c.dir.replaceAll("\\", "/").endsWith(k.replaceAll("\\", "/")))) { verdict("KEEP", "named by --keep"); continue; }
    if (envTarget && norm(envTarget) === norm(c.dir)) { verdict("KEEP", "this process's CARGO_TARGET_DIR"); continue; }
    const protectedOwner = c.owners.find((o) => isBase(o.branch) || (mainPath && norm(o.path) === norm(mainPath)));
    if (protectedOwner) { verdict("KEEP", `owner ${protectedOwner.branch} is the base or the main checkout`); continue; }
    const ageMin = (now - mtime(c.dir)) / 60000;
    if (ageMin < idleMin) { verdict("KEEP", `changed ${Math.round(ageMin)} min ago (idle limit ${idleMin})`); continue; }
    let why = null;
    if (c.rootDir && !c.wave && !c.hash) why = null;
    else if (c.rootDir && c.owners.length === 0) why = c.hash ? `no worktree for target hash ${c.hash}` : `no worktree for wave ${c.wave}`;
    else if (c.owners.length && c.owners.every((o) => isMerged(o.branch))) why = `owner branch(es) merged into base: ${c.owners.map((o) => o.branch).join(", ")}`;
    if (!why && ageMin > days * 1440) why = `untouched for ${Math.round(ageMin / 1440)} days`;
    if (!why) { verdict("KEEP", c.owners.length ? `owner ${c.owners.map((o) => o.branch).join(", ")} not merged, changed ${Math.round(ageMin / 60)} h ago` : "no rule matched"); continue; }
    if (busy(c.dir)) { verdict("KEEP", "in use: the OS refused a rename (an open handle)"); continue; }
    verdict("DELETE", why);
  }
  return out;
}

function git(args, cwd) { const r = spawnSync("git", args, { cwd, encoding: "utf8", windowsHide: true }); return { code: r.status, out: (r.stdout ?? "").trim() }; }

export function gitWorktrees(repo) {
  const r = git(["worktree", "list", "--porcelain"], repo);
  const list = []; let cur = null;
  for (const line of r.out.split(/\r?\n/)) {
    if (line.startsWith("worktree ")) { cur = { path: line.slice(9), branch: "(detached)" }; list.push(cur); }
    else if (line.startsWith("branch ") && cur) cur.branch = line.slice(7).replace("refs/heads/", "");
  }
  return list;
}

const fmtGB = (b) => (b / 1073741824).toFixed(1) + " GB";

async function main(argv) {
  const o = { keep: [] };
  for (let i = 0; i < argv.length; i++) {
    const k = argv[i];
    if (k === "--yes" || k === "--no-size") o[k.slice(2)] = true;
    else if (k === "--keep") o.keep.push(argv[++i]);
    else if (k.startsWith("--")) o[k.slice(2)] = argv[++i];
    else { console.error(`unknown argument ${k}`); return 64; }
  }
  const defaultRoot = process.env.VERIFY_TARGET_BASE || (process.platform === "win32" ? "C:/dev" : path.join(os.tmpdir(), "verify-targets"));
  const repo = o.repo ?? process.cwd(), base = o.base ?? "HEAD", root = o.root ?? defaultRoot;
  const wts = gitWorktrees(repo);
  if (!wts.length) { console.error(`no git worktrees found from ${repo}`); return 2; }
  const baseTip = git(["rev-parse", base], repo);
  if (baseTip.code !== 0) { console.error(`cannot resolve --base ${base}`); return 2; }
  const baseBranch = git(["rev-parse", "--abbrev-ref", base], repo).out;
  const merged = new Map();
  const isMerged = (b) => { if (!merged.has(b)) merged.set(b, b !== "(detached)" && git(["merge-base", "--is-ancestor", b, base], repo).code === 0); return merged.get(b); };
  const isBase = (b) => b === baseBranch || git(["rev-parse", b], repo).out === baseTip.out;
  const rows = plan({ root, worktrees: wts, isMerged, isBase, days: Number(o.days ?? 7), idleMin: Number(o["idle-min"] ?? 60), keep: o.keep, mainPath: wts[0].path, envTarget: process.env.CARGO_TARGET_DIR });
  let total = 0;
  console.log(`prune-targets: ${rows.length} candidate dirs under ${root} and the ${wts.length} worktrees, base ${base} (${baseTip.out.slice(0, 9)}), ${o.yes ? "DELETING" : "dry run (add --yes to delete)"}`);
  for (const r of rows) {
    r.bytes = o["no-size"] ? 0 : dirBytes(r.dir);
    if (r.verdict === "DELETE") total += r.bytes;
    console.log(`${r.verdict.padEnd(6)} ${o["no-size"] ? "" : fmtGB(r.bytes).padStart(9)}  ${r.dir}  ${r.reason}`);
  }
  const del = rows.filter((r) => r.verdict === "DELETE");
  console.log(`${del.length} to delete${o["no-size"] ? "" : `, ${fmtGB(total)}`}; ${rows.length - del.length} kept`);
  if (o.yes) for (const r of del) {
    try { fs.rmSync(r.dir, { recursive: true, force: true, maxRetries: 3 }); console.log(`deleted ${r.dir}`); }
    catch (e) { console.log(`FAILED ${r.dir}: ${e.message.split("\n")[0]}`); }
  }
  return 0;
}

if (process.argv[1] && path.resolve(process.argv[1]) === path.resolve(fileURLToPath(import.meta.url))) main(process.argv.slice(2)).then((c) => process.exit(c));
