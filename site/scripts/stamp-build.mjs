#!/usr/bin/env node
// Stamps dist/build.txt with the commit and build time, so a stale live deploy is
// a curl away from a diagnosis instead of a guess (#350). The commit comes from the
// host's env (Cloudflare Pages: CF_PAGES_COMMIT_SHA, Vercel: VERCEL_GIT_COMMIT_SHA),
// then `git rev-parse HEAD`, then "unknown"; a missing stamp never fails the build.
import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import url from 'node:url';

const HERE = path.dirname(url.fileURLToPath(import.meta.url));

function gitSha(root) {
  const r = spawnSync('git', ['-C', root, 'rev-parse', 'HEAD'], { encoding: 'utf8', windowsHide: true });
  return r.status === 0 ? r.stdout.trim() : '';
}

/** Writes <distDir>/build.txt as {"commit","built"} and returns { file, commit }. */
export function stamp(distDir, { env = process.env, root = path.resolve(HERE, '../..'), now = () => new Date().toISOString() } = {}) {
  const commit = env.CF_PAGES_COMMIT_SHA || env.VERCEL_GIT_COMMIT_SHA || gitSha(root) || 'unknown';
  const file = path.join(distDir, 'build.txt');
  fs.writeFileSync(file, `${JSON.stringify({ commit, built: now() })}\n`);
  return { file, commit };
}

if (process.argv[1] && path.resolve(process.argv[1]) === url.fileURLToPath(import.meta.url)) {
  const { file, commit } = stamp(path.resolve(HERE, '../dist'));
  console.log(`build stamped: ${path.relative(process.cwd(), file)} (commit ${commit.slice(0, 12)})`);
}
