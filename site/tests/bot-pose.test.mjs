/* bots.ts is the site's mirror of the native bot motion (native/kit/src/marks/bot_motion.rs, bot_pose).
 * The fixture is written by nova-kit's bot_pose_fixture test from the Rust motion; every sample must
 * come back from bots.ts `pose` within 1e-6. This is what lets shared_mark exempt bots.ts's own Pose. */
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import url from 'node:url';
import { build } from 'esbuild';

const HERE = path.dirname(url.fileURLToPath(import.meta.url));
const SITE = path.resolve(HERE, '..');
const CACHE = path.join(SITE, 'node_modules', '.cache');
fs.mkdirSync(CACHE, { recursive: true });
const dir = fs.mkdtempSync(path.join(CACHE, 'bot-pose-'));
const outfile = path.join(dir, 'entry.mjs');
await build({
  stdin: { contents: `export * from '@/nova/bots';`, resolveDir: SITE, loader: 'ts' },
  bundle: true, format: 'esm', platform: 'node', outfile,
  alias: { '@': path.join(SITE, 'src') }, logLevel: 'silent',
});
const m = await import(url.pathToFileURL(outfile).href);
const rows = JSON.parse(fs.readFileSync(path.join(HERE, 'fixtures/bot-poses.json'), 'utf8'));
const NUM = ['yaw', 'roll', 'lift', 'sx', 'sy', 'gx', 'gy', 'blink', 'sqL', 'sqR', 'lid', 'wig'];

const mismatches = (pose) => {
  const bad = [];
  for (const r of rows) {
    const p = pose(r.seed, r.tMs / 1000, r.state);
    if (p.eye !== r.eye) bad.push(`${r.seed} ${r.state} ${r.tMs}ms eye ${p.eye} != ${r.eye}`);
    for (const k of NUM) if (Math.abs(p[k] - r[k]) > 1e-6) bad.push(`${r.seed} ${r.state} ${r.tMs}ms ${k} ${p[k]} != ${r[k]}`);
  }
  return bad;
};

test('the fixture covers every state the site draws', () => {
  for (const s of m.BOT_STATES) assert.ok(rows.some((r) => r.state === s), s);
  assert.ok(rows.length >= 100);
});

test('bots.ts pose is the Rust bot_pose at every sample', () => {
  const bad = mismatches(m.pose);
  assert.deepEqual(bad.slice(0, 12), [], `${bad.length} mismatches`);
});

test('controls: a drifted port is caught, the real one is not', () => {
  const drift = (seed, t, s) => ({ ...m.pose(seed, t, s), roll: m.pose(seed, t, s).roll + 0.01 });
  assert.ok(mismatches(drift).length > 0, 'a 0.01 deg roll drift must fail');
  assert.equal(mismatches(m.pose).length, 0);
});
