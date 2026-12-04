#!/usr/bin/env node
// CI only: main keeps one cached target dir per family.
//
//   node scripts/ci-caches.mjs prune     deletes main's older entries of each target-dir family ($GH_TOKEN, $REPO)
//
// ci.yml saves a target dir under a key that ends in the run's id, because a cache entry cannot be overwritten. Every
// run of main so adds a new entry of each family (about 3.4 GB in all), and the repository's caches are capped at
// 10 GB: past it GitHub evicts whatever was read longest ago, which took main's newest macOS target while its readers
// sat in the runner queue, and every pull request then built cold. Only main saves these (ci.yml), and after each of
// its runs this deletes all but the newest entry of each family, so the total stays near one run's worth. A family nothing
// saves any more (the Linux native target) loses every entry.
// It touches nothing else: not a pull request's entries, not the registry caches rust-cache keeps.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import { fileURLToPath } from "node:url";

export const MAIN = "refs/heads/main";
/** A target-dir key as ci.yml writes it: `<family>-<run id>-<attempt>`. The family holds the job, the OS and the lock
 *  file's hash. */
const KEY = /^((?:rust|native)-.+)-\d+-\d+$/;
/** Families nothing saves any more: main keeps none of their entries. The Linux app is built by hand, cold (linux-app.yml). */
const RETIRED = /^native-Linux-/;

/** The entries to delete: of each target-dir family on main, all but the newest. `caches`: GitHub's list
 *  (`{ id, key, ref, created_at }`). */
export function stale(caches) {
  const newest = new Map(), out = [];
  const mine = caches.filter((c) => c.ref === MAIN && KEY.test(c.key)).sort((a, b) => String(b.created_at).localeCompare(String(a.created_at)));
  for (const c of mine) {
    const family = KEY.exec(c.key)[1];
    if (newest.has(family) || RETIRED.test(c.key)) out.push(c); else newest.set(family, c);
  }
  return out;
}

if (process.argv[1] && fs.realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  if (process.argv[2] !== "prune" || !process.env.REPO) {
    console.error("usage: REPO=<owner/name> node scripts/ci-caches.mjs prune");
    process.exit(2);
  }
  const gh = (...args) => {
    const r = spawnSync("gh", ["api", ...args], { encoding: "utf8", windowsHide: true, maxBuffer: 1 << 26 });
    if (r.status !== 0) throw new Error(`gh api ${args.join(" ")} failed: ${r.stderr.trim().split("\n").pop()}`);
    return r.stdout;
  };
  const repo = process.env.REPO;
  const caches = JSON.parse(gh("--paginate", "--slurp", `repos/${repo}/actions/caches?ref=${MAIN}&per_page=100`)).flatMap((page) => page.actions_caches);
  const gone = stale(caches);
  for (const c of gone) {
    gh("-X", "DELETE", `repos/${repo}/actions/caches/${c.id}`);
    console.log(`deleted ${c.key} (${Math.round(c.size_in_bytes / 2 ** 20)} MB, saved ${c.created_at})`);
  }
  console.log(`${caches.length} entries on main, ${gone.length} deleted`);
}
