import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { isMainModule, runChecks } from './v2-checks.mjs';

test('v2-checks passes all hard repository guards', () => {
  const { hardFailures, burndown } = runChecks(process.cwd());
  assert.deepEqual(hardFailures, []);
  assert.ok(burndown.length >= 6, 'expected at least 6 v2 burndown guards');
});

test('isMainModule matches resolved paths on Windows and POSIX', () => {
  const scriptPath = resolve('scripts/v2-checks.mjs');
  const scriptUrl = pathToFileURL(scriptPath).href;
  assert.equal(isMainModule(scriptUrl, scriptPath), true);
  assert.equal(isMainModule(scriptUrl, 'scripts/v2-checks.mjs'), true);
  assert.equal(isMainModule(scriptUrl, resolve('scripts/other.mjs')), false);
  assert.equal(isMainModule(scriptUrl, undefined), false);
});

test('CLI entry actually runs and prints burndown instead of silent exit 0', () => {
  const scriptPath = resolve('scripts/v2-checks.mjs');
  const out = execFileSync(process.execPath, [scriptPath], { encoding: 'utf8' });
  assert.match(out, /Nova v2 fast checks/);
  assert.match(out, /Architecture burndown:\s+\d+\/\d+ resolved/);
});
