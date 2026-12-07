#!/usr/bin/env node
// CI only: lets a cached cargo target dir skip the crates whose sources did not change.
//
//   node scripts/ci-mtimes.mjs restore <target-dir>   after the cache is restored, before the build
//   node scripts/ci-mtimes.mjs stamp <target-dir>     after the build succeeded
//
// Cargo decides a local crate (a workspace member, a vendored path dependency) is stale when a file it read is newer than
// its last build. A fresh checkout makes every file new, so a restored target dir would rebuild all of them. `stamp` writes
// the commit the target was built from; `restore` reads it and dates back what cargo checks and that commit shares with
// HEAD: the files in the target's dep-info (`*.d`) and the build scripts' `rerun-if-changed` paths, folders and all they
// hold included. Files that changed are dated now, so exactly the changed crates rebuild. Nothing else is touched: tests
// that read their fixtures' mtimes (seq-usage's habit window) see the checkout's own times. The stamp is removed before
// the build and written again only after it succeeds: a build that failed half way saves no stamp, and the next run
// rebuilds every local crate instead of trusting it. Without a stamp, or when its commit cannot be fetched, nothing is
// touched and cargo rebuilds every local crate, as on a cold run. The stamp keeps only the local package variants the build
// wrote after restore: an artifact left by another feature set may predate the commit even when its source paths do not.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const STAMP = "nova-built-from";
const BUILD_START = "nova-build-start";
export const OLD = new Date("2000-01-01T00:00:00Z");

const git = (cwd, ...args) => spawnSync("git", args, { cwd, encoding: "utf8", maxBuffer: 1 << 28, windowsHide: true });
const list = (out) => out.split("\0").filter(Boolean);

/** Dates the checkout's files for the target in `target`; returns what it did, for the log and the tests. */
export function restore(repo, target, now = new Date()) {
  fs.mkdirSync(target, { recursive: true });
  fs.writeFileSync(path.join(target, BUILD_START), "");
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
  const changed = new Set(list(diff.stdout).map(norm));
  const tracked = new Set(list(files.stdout).map(norm));
  const watched = cargoInputs(repo, target, tracked);
  let old = 0, fresh = 0;
  for (const f of watched) {
    const p = path.join(repo, f);
    if (!fs.existsSync(p)) continue;
    if (changed.has(f)) { fs.utimesSync(p, now, now); fresh++; } else { fs.utimesSync(p, OLD, OLD); old++; }
  }
  // A folder a build script watches changes when a file in it is added or removed: that folder is new.
  for (const f of changed) {
    const d = path.posix.dirname(f);
    if (watched.has(d) && fs.existsSync(path.join(repo, d))) fs.utimesSync(path.join(repo, d), now, now);
  }
  return { kind: "dated", sha, old, changed: fresh };
}

const norm = (f) => f.split(path.sep).join("/").replace(/\/$/, "");

// Package name -> folder, for build scripts' relative paths and for distinguishing local fingerprints from registry ones.
const packageDirs = (repo, tracked) => {
  const dirs = new Map();
  for (const f of tracked) {
    if (path.posix.basename(f) !== "Cargo.toml") continue;
    const pkg = /^\[package\]\s*$([\s\S]*?)(?=^\[|(?![\s\S]))/m.exec(fs.readFileSync(path.join(repo, f), "utf8"));
    const m = pkg && /^\s*name\s*=\s*"([^"]+)"/m.exec(pkg[1]);
    if (m) dirs.set(m[1], path.posix.dirname(f));
  }
  return dirs;
};

/** Repo-relative paths cargo checks for `target`: dep-info entries, and build-script rerun-if-changed paths (a folder
 *  with everything under it). Paths outside the repo (the registry, the toolchain) are left out. */
export function cargoInputs(repo, target, tracked) {
  const out = new Set();
  const rel = (abs) => {
    const r = path.relative(repo, abs);
    return r && !r.startsWith("..") && !path.isAbsolute(r) ? norm(r) : null;
  };
  const addTree = (r) => {
    const abs = path.join(repo, r);
    let st; try { st = fs.statSync(abs); } catch { return; }
    if (r.split("/")[0] === ".git") return; // git's own files: a new commit must rerun the scripts that read HEAD
    if (!st.isDirectory()) { if (tracked.has(r)) out.add(r); return; }
    out.add(r);
    for (const e of fs.readdirSync(abs)) addTree(`${r}/${e}`);
  };
  const pkgDir = packageDirs(repo, tracked);
  // Cargo's two layouts: deps/*.d and build/<pkg>-<hash>/output, or (cargo 1.100's build-dir layout)
  // build/<pkg>/<hash>/out/*.d and build/<pkg>/<hash>/run/stdout.
  const scriptOutput = (p) => {
    const dir = path.dirname(p), name = path.basename(p);
    if (name === "output" && path.basename(path.dirname(dir)) === "build") return path.basename(dir).replace(/-[0-9a-f]{16}$/, "");
    if (name === "stdout" && path.basename(dir) === "run") return path.basename(path.dirname(path.dirname(dir)));
    return null;
  };
  const walk = (dir) => {
    let ents; try { ents = fs.readdirSync(dir, { withFileTypes: true }); } catch { return; }
    for (const e of ents) {
      const p = path.join(dir, e.name);
      if (e.isDirectory()) { if (!["incremental", ".fingerprint", "fingerprint"].includes(e.name)) walk(p); continue; }
      if (e.name.endsWith(".d")) {
        for (const line of fs.readFileSync(p, "utf8").split(/\r?\n/)) {
          const at = line.search(/:(\s|$)/);
          if (at < 0) continue;
          for (const dep of line.slice(at + 1).trim().split(/(?<!\\) +/).filter(Boolean)) {
            const r = rel(path.resolve(ws, dep.replace(/\\ /g, " ")));
            if (r && tracked.has(r)) out.add(r);
          }
        }
        continue;
      }
      const pkg = scriptOutput(p);
      if (pkg === null) continue;
      const base = pkgDir.has(pkg) ? path.join(repo, pkgDir.get(pkg)) : null;
      for (const line of fs.readFileSync(p, "utf8").split(/\r?\n/)) {
        const m = /^cargo::?rerun-if-changed=(.+)$/.exec(line.trim());
        if (!m) continue;
        const abs = path.isAbsolute(m[1]) ? m[1] : base && path.join(base, m[1]);
        const r = abs && rel(path.resolve(abs));
        if (r) addTree(r);
      }
    }
  };
  // rustc writes deps/*.d relative to the folder cargo ran it in: the workspace root, which holds the target dir.
  const ws = path.dirname(target);
  walk(target);
  return out;
}

// A cached target can hold several feature variants of one package. Only variants this build wrote may carry its stamp.
const pruneUnwritten = (repo, target) => {
  const marker = path.join(target, BUILD_START);
  if (!fs.existsSync(marker)) return;
  const started = fs.statSync(marker).mtimeMs;
  const files = git(repo, "ls-files", "-z");
  if (files.status !== 0) throw new Error(`git ls-files failed: ${files.stderr}`);
  const packages = new Set(packageDirs(repo, list(files.stdout).map(norm)).keys());
  const written = (dir) => fs.readdirSync(dir, { withFileTypes: true }).some((e) => {
    const p = path.join(dir, e.name);
    return e.isDirectory() ? written(p) : fs.statSync(p).mtimeMs >= started;
  });
  const fingerprints = (dir) => {
    for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
      if (!e.isDirectory()) continue;
      const m = /^(.+)-([0-9a-f]{16})$/.exec(e.name);
      if (!m || !packages.has(m[1])) continue;
      const p = path.join(dir, e.name);
      if (written(p)) continue;
      fs.rmSync(p, { recursive: true, force: true });
      const deps = path.join(path.dirname(dir), "deps");
      if (!fs.existsSync(deps)) continue;
      for (const d of fs.readdirSync(deps, { withFileTypes: true })) {
        const dep = /^(.+)-([0-9a-f]{16})\.d$/.exec(d.name);
        if (dep && dep[2] === m[2] && dep[1].replaceAll("_", "-") === m[1].replaceAll("_", "-")) {
          fs.rmSync(path.join(deps, d.name));
        }
      }
    }
  };
  const walk = (dir) => {
    for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
      if (!e.isDirectory()) continue;
      const p = path.join(dir, e.name);
      if (e.name === ".fingerprint") fingerprints(p);
      else if (e.name !== "incremental") walk(p);
    }
  };
  walk(target);
  fs.rmSync(marker);
};

/** Records HEAD as the commit `target` was built from. */
export function stamp(repo, target) {
  const head = git(repo, "rev-parse", "HEAD");
  if (head.status !== 0) throw new Error(`git rev-parse HEAD failed: ${head.stderr}`);
  fs.mkdirSync(target, { recursive: true });
  pruneUnwritten(repo, target);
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
