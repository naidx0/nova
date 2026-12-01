/**
 * THE BUILD STAMP (#350): `npm run build` ends by writing dist/build.txt with the commit and
 * build time, so a stale live deploy is a curl away from a diagnosis. The commit comes from the
 * host's env (Pages/Vercel), then git, then "unknown"; the stamp never fails the build.
 */
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import url from 'node:url';
import { stamp } from '../scripts/stamp-build.mjs';

const SITE = path.resolve(path.dirname(url.fileURLToPath(import.meta.url)), '..');
const tmp = () => fs.mkdtempSync(path.join(os.tmpdir(), 'stamp-'));

test('stamp writes {"commit","built"} to build.txt at the dist root and keeps the rest', () => {
  const dir = tmp();
  try {
    fs.writeFileSync(path.join(dir, 'index.html'), 'landing');
    const r = stamp(dir, { env: { CF_PAGES_COMMIT_SHA: 'abc123' }, now: () => '2026-11-08T00:00:00.000Z' });
    assert.equal(r.commit, 'abc123');
    assert.deepEqual(JSON.parse(fs.readFileSync(path.join(dir, 'build.txt'), 'utf8')), { commit: 'abc123', built: '2026-11-08T00:00:00.000Z' });
    assert.equal(fs.readFileSync(path.join(dir, 'index.html'), 'utf8'), 'landing', 'the stamp adds a file, it does not touch the build');
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});

test('the commit falls back Vercel env, then git HEAD, then "unknown"', () => {
  const dir = tmp();
  try {
    assert.equal(stamp(dir, { env: { VERCEL_GIT_COMMIT_SHA: 'v123' }, now: () => 't' }).commit, 'v123', 'Vercel env');
    const head = stamp(dir, { env: {}, now: () => 't' }).commit;
    assert.match(head, /^[0-9a-f]{40}$/, 'git rev-parse HEAD of this repo');
    assert.equal(stamp(dir, { env: {}, root: path.join(dir, 'no-such-repo'), now: () => 't' }).commit, 'unknown', 'no env and no git: still stamped, never a failed build');
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});

const DIST = path.join(SITE, 'dist');
test('after npm run build, dist/build.txt names the commit and build time', { skip: !fs.existsSync(path.join(DIST, 'index.html')) && 'no dist: run npm run build first' }, () => {
  const j = JSON.parse(fs.readFileSync(path.join(DIST, 'build.txt'), 'utf8'));
  assert.ok(j.commit && j.commit !== '', 'a commit sha (or "unknown")');
  assert.ok(!Number.isNaN(Date.parse(j.built)), 'an ISO build time');
});
