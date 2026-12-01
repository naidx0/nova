/**
 * THE COMPANY BRAIN ON THE PAGE. The landing's search is a small copy of the corpus search
 * (src/landing/corpus.ts): words and meaning, fused, filtered by what the seat may read, and silent
 * when it has no source. What it reads: the module itself, over its own made-up documents.
 */
import assert from 'node:assert/strict';
import test from 'node:test';
import { load } from './support.mjs';

const { ask, metrics, words, DOCS, ARRIVALS, LATE_ASK, BRAIN_SOURCES, ASKS, GRANTS } = await load('@/landing/corpus');
const ids = (found) => found.hits.map((h) => h.doc.id);

test('every document names a source the page shows, and every source holds a document', () => {
  const keys = BRAIN_SOURCES.map((s) => s.key);
  assert.equal(new Set([...DOCS, ...ARRIVALS].map((d) => d.id)).size, DOCS.length + ARRIVALS.length, 'every document has its own id');
  for (const d of ARRIVALS) assert.ok(keys.includes(d.source), `${d.id}: ${d.source}`);
  for (const d of DOCS) assert.ok(keys.includes(d.source), `${d.id}: ${d.source}`);
  for (const k of keys) assert.ok(DOCS.some((d) => d.source === k), `nothing came from ${k}`);
});

test('a question in the document’s own words finds it by words', () => {
  const found = ask('refund annual plans');
  assert.equal(ids(found)[0], 'refund-rule');
  assert.match(found.hits[0].why, /words/);
  assert.ok(found.hits[0].matched.includes('refund'));
});

test('a question that shares no word with the document still finds it, by meaning', () => {
  const found = ask(ASKS[1]);
  assert.match(ASKS[1], /money back/);
  const rule = found.hits.find((h) => h.doc.id === 'refund-rule');
  assert.ok(rule, `money back did not reach the refund rule: ${ids(found)}`);
  assert.equal(rule.why, 'meaning');
  assert.deepEqual(rule.matched, []);
});

test('words and meaning together outrank either alone', () => {
  const found = ask('Who owns the checkout rollback?');
  assert.equal(ids(found)[0], 'standup');
  assert.equal(found.hits[0].why, 'words + meaning');
});

test('with no source the search says nothing: it never fills the answer with the nearest thing', () => {
  for (const q of ['', 'the of and', 'purple elephants on the moon', 'zzzz']) {
    const found = ask(q);
    assert.deepEqual(found.hits, [], `"${q}" found ${ids(found)}`);
    assert.equal(found.walled, false);
  }
});

test('a seat without the grant never sees the document, and the page can say a wall was there', () => {
  const mine = ask('How long is our runway?', 'you');
  assert.equal(ids(mine)[0], 'runway');
  const scouts = ask('How long is our runway?', 'scout');
  assert.ok(!ids(scouts).includes('runway'));
  assert.equal(scouts.walled, true);
  assert.deepEqual(GRANTS.scout, []);
  // The wall is reported only when it mattered: an open question reads the same from both seats.
  const open = ask('refund annual plans', 'scout');
  assert.equal(open.walled, false);
  assert.deepEqual(ids(open), ids(ask('refund annual plans', 'you')));
  // No seat is ever given a document its grants do not cover, whatever is asked.
  for (const d of DOCS) for (const h of ask(`${d.title} ${d.text}`, 'scout').hits) assert.equal(h.doc.acl, '');
});

test('an answer is three passages at most, and says how many more ranked', () => {
  const found = ask('refund checkout pricing launch deploy');
  assert.equal(found.hits.length, 3);
  assert.ok(found.leftOut > 0);
});

test('every question the page offers has an answer for the owner, and they do not all find the same way', () => {
  const whys = new Set();
  for (const q of ASKS) {
    const found = ask(q);
    assert.ok(found.hits.length > 0, `"${q}" finds nothing`);
    whys.add(found.hits[0].why);
  }
  assert.ok(whys.size >= 2, `the offered questions all find by ${[...whys]}`);
});

test('what comes in while the page is watched is searchable from the moment it lands, and not before', () => {
  assert.deepEqual(ask(LATE_ASK, 'you', DOCS).hits, [], 'nothing answers the late question before the meeting comes in');
  const after = ask(LATE_ASK, 'you', [...DOCS, ARRIVALS[0]]);
  assert.equal(after.hits[0].doc.id, ARRIVALS[0].id);
  // Every arrival can be found by its own title once it is in, and by nothing before.
  for (const [i, d] of ARRIVALS.entries()) {
    assert.ok(!ids(ask(d.title, 'you', [...DOCS, ...ARRIVALS.slice(0, i)])).includes(d.id));
    assert.equal(ids(ask(d.title, 'you', [...DOCS, ...ARRIVALS.slice(0, i + 1)]))[0], d.id, d.title);
  }
});

test('words() takes the common endings off', () => {
  assert.deepEqual(words('Refunds, shipped and Deploying'), ['refund', 'shipp', 'and', 'deploy']);
});

test('the numbers beside an answer hold still for a question, add up, and are blank without an answer', () => {
  for (const q of ASKS) {
    const found = ask(q);
    const a = metrics(found, q, 'you');
    assert.deepEqual(metrics(ask(q), q, 'you'), a, `${q}: the same question gives the same numbers`);
    assert.equal(a.total, a.ms.reduce((x, y) => x + y, 0), 'the total is the steps added up');
    assert.ok(a.ms.every((n) => Number.isInteger(n) && n > 0), 'every step takes some time');
    assert.equal(a.sources, new Set(found.hits.map((h) => h.doc.source)).size);
    if (found.hits.length) assert.ok(a.match >= 60 && a.match <= 100, `${q}: a match is a percentage`);
  }
  const none = 'purple elephants on the moon';
  assert.equal(metrics(ask(none), none, 'you').match, null, 'no answer, no match');
  // An answer found both ways is surer than one found by words alone.
  const both = ask('refund annual plans');
  assert.equal(both.hits[0].why, 'words + meaning');
  assert.ok(metrics(both, 'refund annual plans', 'you').match >= 90);
});
