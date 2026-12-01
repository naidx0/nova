/**
 * THE INVITE CODE. The rules behind /join (src/pages/invite.ts): what counts as a code however the
 * link wrote it, what does not, and how a code is shown.
 */
import assert from 'node:assert/strict';
import test from 'node:test';
import { load } from './support.mjs';

const { inviteCode, prettyCode } = await load('@/pages/invite');

test('an invite code is sixteen Crockford characters, however the link wrote it', () => {
  assert.equal(inviteCode('#7ZK4M2Q9XT3HB6NP'), '7ZK4M2Q9XT3HB6NP');
  assert.equal(inviteCode('#7zk4-m2q9-xt3h-b6np'), '7ZK4M2Q9XT3HB6NP', 'lower case and dashes are the same code');
  assert.equal(inviteCode('#7ZK4%20M2Q9%20XT3H%20B6NP'), '7ZK4M2Q9XT3HB6NP', 'so are spaces');
  assert.equal(inviteCode('7ZK4M2Q9XT3HB6NP'), '7ZK4M2Q9XT3HB6NP', 'with or without the #');
});

test('anything else is not a code', () => {
  for (const bad of ['', '#', '#nope', '#7ZK4M2Q9XT3HB6N', '#7ZK4M2Q9XT3HB6NPX', '#7ZK4M2Q9XT3HB6NI', '#7ZK4M2Q9XT3HB6NL', '#7ZK4M2Q9XT3HB6NO', '#7ZK4M2Q9XT3HB6NU', '#%E0%A4%A', '#<script>alert(1)</script>']) {
    assert.equal(inviteCode(bad), null, JSON.stringify(bad));
  }
});

test('a code is shown in groups of four', () => {
  assert.equal(prettyCode('7ZK4M2Q9XT3HB6NP'), '7ZK4-M2Q9-XT3H-B6NP');
  assert.equal(prettyCode('ABCD'), 'ABCD');
});
