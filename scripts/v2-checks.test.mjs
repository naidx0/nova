import test from 'node:test';
import assert from 'node:assert/strict';
import { runChecks } from './v2-checks.mjs';

test('v2-checks passes all hard repository guards', () => {
  const { hardFailures, burndown } = runChecks(process.cwd());
  assert.deepEqual(hardFailures, []);
  assert.ok(burndown.length >= 6, 'expected at least 6 v2 burndown guards');
});
