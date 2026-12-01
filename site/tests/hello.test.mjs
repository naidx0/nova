/**
 * THE TALK WITH NOVA. The front page opens on a setup a visitor answers in their own words. These are
 * the readers behind it (src/hello/script.ts): each finds the words it knows in an answer, and returns
 * null when it finds none, so Nova asks again instead of guessing.
 */
import assert from 'node:assert/strict';
import test from 'node:test';
import { load } from './support.mjs';

const { JOBS, MODES, OFFERS, SOURCES, readPlans, readOwnTool, readTeam, readJobs, readSources, readMode, readDecision, readAfter, list } = await load('@/hello/script');
const { TOOLS } = await load('@/landing/works-with');
const { ICON_PATHS } = await load('@/brand/icons.gen');

test('plans: named by product or by maker, "none" is an answer, and nonsense is not', () => {
  assert.deepEqual(readPlans('Claude Code and Codex'), ['claude-code', 'codex']);
  assert.deepEqual(readPlans('i pay for chatgpt and supergrok'), ['codex', 'grok'], 'in the product’s own order');
  assert.deepEqual(readPlans('all of them'), TOOLS.map((t) => t.key));
  assert.deepEqual(readPlans('none yet'), []);
  assert.equal(readPlans('purple elephants'), null);
  for (const t of TOOLS) assert.deepEqual(readPlans(t.name), [t.key], `${t.name} is read by its own name`);
});

test('a tool that is not on the list is heard as one', () => {
  assert.equal(readOwnTool('Devin and another one'), true);
  assert.equal(readOwnTool('my own tool, on ollama'), true);
  assert.equal(readOwnTool('Claude Code and Codex'), false);
});

test('solo or team, and how many', () => {
  assert.deepEqual(readTeam('Just me'), { team: 'solo', size: 1 });
  assert.deepEqual(readTeam('we are a team of 6'), { team: 'team', size: 6 });
  assert.deepEqual(readTeam('A team'), { team: 'team', size: 4 });
  assert.deepEqual(readTeam('1'), { team: 'solo', size: 1 });
  assert.equal(readTeam('purple'), null);
});

test('work, places and rules are read from plain words', () => {
  assert.deepEqual(readJobs('Code and my inbox'), ['code', 'inbox']);
  assert.deepEqual(readJobs('research, design and writing'), ['research', 'design', 'writing']);
  assert.equal(readJobs('hmm'), null);
  assert.deepEqual(readSources('supermemory and granola'), { sources: ['granola'], other: 'supermemory' });
  assert.deepEqual(readSources('in my head'), { sources: [], other: null });
  assert.equal(readSources('purple'), null);
  assert.equal(readMode('full access'), 'full');
  assert.equal(readMode('Auto'), 'auto');
  assert.equal(readMode('accept edits'), 'edits');
  assert.equal(readMode('purple'), null);
  assert.equal(readDecision('Approve'), true);
  assert.equal(readDecision('decline'), false);
  assert.equal(readDecision('purple'), null);
  assert.equal(readAfter('start over'), 'again');
  assert.equal(readAfter('How do I get Nova?'), 'get');
});

test('the answer Nova offers for each step is one its own reader understands', () => {
  assert.ok(readPlans(OFFERS.plans)?.length);
  assert.ok(readTeam(OFFERS.team));
  assert.ok(readJobs(OFFERS.jobs)?.length);
  assert.ok(readSources(OFFERS.brain)?.sources.length);
  assert.ok(readMode(OFFERS.rules));
  assert.equal(readDecision(OFFERS.run), true);
  assert.ok(readAfter(OFFERS.done));
});

test('every tile says something its reader takes: each job, each place, each mode', () => {
  for (const j of JOBS) assert.deepEqual(readJobs(j.label), [j.key], j.label);
  for (const s of SOURCES) assert.ok(readSources(s.name)?.sources.includes(s.key), s.name);
  for (const m of MODES) {
    assert.equal(readMode(m.label), m.key, m.label);
    assert.ok(m.icon in ICON_PATHS, `${m.icon} is a brand icon`);
  }
  assert.equal(new Set(JOBS.map((j) => j.pilot)).size, JOBS.length, 'one Pilot for each kind of work');
});

test('list() joins names the way a person says them', () => {
  assert.equal(list([]), '');
  assert.equal(list(['A']), 'A');
  assert.equal(list(['A', 'B']), 'A and B');
  assert.equal(list(['A', 'B', 'C']), 'A, B and C');
});
