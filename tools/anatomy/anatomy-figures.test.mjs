/**
 * THE ANATOMY FIGURE GENERATOR (#404, redrawn as v3 in #417): tools/anatomy/anatomy-figures.mjs
 * draws the site's two figures with the vendored anatomy skill (owner-authored geometry). The run
 * is deterministic — two runs are byte-identical. Changed contract (#1305): the landing no longer
 * inlines the figures, so there is no committed site copy to compare; the generator stays pinned. Structure is locked too: six named
 * layers in stack order, the vault's IN and OUT stations, its log and auto-check, a flowing wire,
 * no broken geometry.
 */
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import url from 'node:url';

const HERE = path.dirname(url.fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, '..', '..');
const SCRIPT = path.join(HERE, 'anatomy-figures.mjs');
const NAMES = ['layers.svg', 'memory.svg'];

const run = () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'anatomy-'));
  execFileSync(process.execPath, [SCRIPT, dir], { cwd: ROOT, windowsHide: true });
  return Object.fromEntries(NAMES.map((n) => [n, fs.readFileSync(path.join(dir, n))]));
};

test('two runs are byte-identical', () => {
  const a = run();
  const b = run();
  for (const n of NAMES) {
    assert.ok(a[n].length > 1000, `${n}: the generator wrote a figure`);
    assert.deepEqual(a[n], b[n], `${n}: deterministic output`);
  }
  // If a site copy comes back, it must again be the generator's output.
  for (const n of NAMES) {
    const p = path.join(ROOT, 'site', 'src', 'nova', n);
    if (fs.existsSync(p)) assert.deepEqual(fs.readFileSync(p), a[n], `site/src/nova/${n} is what the generator writes`);
  }
});

test('the figures carry their structure: six named layers, the vault stations, a flowing wire', () => {
  const a = run();
  const layers = a['layers.svg'].toString('utf8');
  const order = [...layers.matchAll(/data-layer="([a-z]+)"/g)].map((x) => x[1]);
  assert.deepEqual(order, ['voice', 'providers', 'memory', 'factory', 'pilots', 'threads'], 'six layers, bottom to top');
  for (const n of ['Voice', 'Providers', 'Memory', 'Factory', 'Pilots', 'Threads'])
    assert.match(layers, new RegExp(`class="iso-tag"[^>]*>${n}</text>`), `${n} is labelled`);
  assert.match(layers, /role="img" aria-label=/, 'the figure names itself to a reader');
  for (const cls of ['nv-stamp', 'nv-lamp']) assert.match(layers, new RegExp(`class="${cls}"`), `the ${cls} part is drawn`);
  const memory = a['memory.svg'].toString('utf8');
  for (const n of ['IN', 'OUT', 'log', 'auto-check'])
    assert.match(memory, new RegExp(`class="iso-tag"[^>]*>${n}</text>`), `the ${n} station is labelled`);
  for (const cls of ['nv-stamp', 'nv-scan', 'nv-tape', 'nv-hand']) assert.match(memory, new RegExp(`class="${cls}"`), `the ${cls} part is drawn`);
  assert.match(memory, /data-flow/, 'the add/extract wire flows');
  assert.doesNotMatch(layers + memory, /NaN|Infinity|<image|href=/, 'no broken geometry, no external resource');
});
