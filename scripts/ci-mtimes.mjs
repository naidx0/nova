#!/usr/bin/env node
// CI only: lets a cached cargo target dir skip the crates whose sources did not change.
//
//   node scripts/ci-mtimes.mjs restore <target-dir>   after the cache is restored, before the build
//   node scripts/ci-mtimes.mjs stamp <target-dir>     after the build succeeded
//
// Cargo decides a local crate (a workspace member, a vendored path dependency) is stale when a source file is newer than
// its last build. A fresh checkout makes every file new, so a restored target dir would rebuild all of them. `stamp` writes
// the commit the target was built from; `restore` reads it, dates every tracked file that commit and HEAD share back to
// 2000-01-01 and dates every file that differs now, so exactly the changed crates rebuild. The stamp is removed before
// the build and written again only after it succeeds: a build that failed half way saves no stamp, and the next run
// rebuilds every local crate instead of trusting it. Without a stamp, or when its commit cannot be fetched, nothing is
// touched and cargo rebuilds every local crate, as on a cold run.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const STAMP = "nova-built-from";
export const OLD = new Date("2000-01-01T00:00:00Z");

const git = (cwd, ...args) => spawnSync("git", args, { cwd, encoding: "utf8", maxBuffer: 1 << 28, windowsHide: true });
const list = (out) => out.split("\0").filter(Boolean);

/** Dates the checkout's files for the target in `target`; returns what it did, for the log and the tests. */
export function restore(repo, target, now = new Date()) {
  const stampFile = path.join(target, STAMP);
  if (!fs.existsSync(stampFile)) return { kind: "no-stamp" };
  const sha = fs.readFileSync(stampFile, "utf8").trim();
  fs.rmSync(stampFile);
  if (!/^[0-9a-f]{40}$/.test(sha)) return { kind: "bad-stamp", sha };
  const has = () => git(repo, "cat-file", "-e", `${sha}^{commit}`).status === 0;
  if (!has()) git(repo, "fetch", "--quiet", "--no-tags", "--depth=1", "origin", sha);
  if (!has()) return { kind: "unknown-commit", sha };
  const diff = git(repo, "diff", "--name-only", "-z", "--no-renames", sha, "HEAD");
  const files = git(repo, "ls-files", "-z");
  if (diff.status !== 0 || files.status !== 0) return { kind: "git-failed", sha };
  const changed = new Set(list(diff.stdout));
  let old = 0, fresh = 0;
  for (const f of list(files.stdout)) {
    const p = path.join(repo, f);
    if (!fs.existsSync(p)) continue;
    if (changed.has(f)) { fs.utimesSync(p, now, now); fresh++; } else { fs.utimesSync(p, OLD, OLD); old++; }
  }
  return { kind: "dated", sha, old, changed: fresh };
}

/** Records HEAD as the commit `target` was built from. */
export function stamp(repo, target) {
  const head = git(repo, "rev-parse", "HEAD");
  if (head.status !== 0) throw new Error(`git rev-parse HEAD failed: ${head.stderr}`);
  fs.mkdirSync(target, { recursive: true });
  fs.writeFileSync(path.join(target, STAMP), head.stdout.trim() + "\n");
  return head.stdout.trim();
}

if (process.argv[1] && fs.realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [cmd, target] = process.argv.slice(2);
  if (!["restore", "stamp"].includes(cmd) || !target) {
    console.error("usage: node scripts/ci-mtimes.mjs restore|stamp <target-dir>");
    process.exit(2);
  }
  const repo = process.cwd();
  if (cmd === "stamp") console.log(`${target}: built from ${stamp(repo, path.resolve(target))}`);
  else {
    const r = restore(repo, path.resolve(target));
    const say = {
      "no-stamp": "no stamp: every local crate rebuilds",
      "bad-stamp": `a stamp that is not a commit (${r.sha}): every local crate rebuilds`,
      "unknown-commit": `built from ${r.sha}, which cannot be fetched: every local crate rebuilds`,
      "git-failed": `git could not compare with ${r.sha}: every local crate rebuilds`,
      dated: `built from ${r.sha}: ${r.changed} files changed since, ${r.old} dated back`,
    }[r.kind];
    console.log(`${target}: ${say}`);
  }
}
