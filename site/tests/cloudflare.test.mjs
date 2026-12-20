/**
 * THE HOSTING CONTRACT. The site is static output on Cloudflare Pages and Vercel: the same headers on
 * both, a page for every route the Vite build declares, the pages the site no longer has sent to the
 * front page on both hosts, no Functions, no .html 200 rewrites (those loop with Pages pretty URLs),
 * and every file under the 25 MiB Pages limit.
 *
 * What it reads: the committed config (public/_headers, public/_redirects, vercel.json, vite.config.ts,
 * wrangler.toml) and, where a check says so, the dist/ that `npm run build` left.
 */
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import { DIST, NOVA, SITE, parseRedirects, redirectFor, walk } from './support.mjs';

const LIMIT = 25 * 1024 * 1024;
const read = (...p) => fs.readFileSync(path.join(...p), 'utf8');
const vercel = JSON.parse(read(SITE, 'vercel.json'));

/** The pages the Vite build declares: { install: 'install.html', ... } read out of vite.config.ts. */
function declaredPages() {
  const config = read(SITE, 'vite.config.ts');
  const pages = [...config.matchAll(/resolve\(__dirname,\s*'([\w-]+\.html)'\)/g)].map((m) => m[1]);
  assert.ok(pages.length > 0, 'vite.config.ts no longer lists its pages the way this test reads them');
  return pages;
}

/** The addresses the old site had and this one does not. Each must land on the front page, on both hosts. */
const GONE = ['/factory', '/threads', '/pointcast', '/benchmarks'];

function parseHeaders(text) {
  const rules = {};
  let at = null;
  for (const raw of text.split(/\r?\n/)) {
    if (!raw.trim() || raw.trimStart().startsWith('#')) continue;
    if (/^\s/.test(raw)) {
      const m = raw.trim().match(/^([^:]+):\s*(.*)$/);
      assert.ok(m && at, `header line: ${raw}`);
      rules[at][m[1]] = m[2];
    } else {
      at = raw.trim();
      rules[at] = {};
    }
  }
  return rules;
}

test('Cloudflare _headers carry every vercel.json header, and both public folders agree', () => {
  const headers = read(SITE, 'public/_headers');
  assert.equal(headers, read(NOVA, 'public/_headers'), 'site/public and site-nova/public serve the same headers');
  const rules = parseHeaders(headers);
  assert.ok(vercel.headers.length > 0);
  for (const h of vercel.headers) {
    const at = h.source.replace('/(.*)', '/*');
    for (const { key, value } of h.headers) assert.equal(rules[at]?.[key], value, `${at} ${key}`);
  }
});

test('every page the build declares exists, and the three routes are the whole site', () => {
  const pages = declaredPages();
  assert.deepEqual([...pages].sort(), ['index.html', 'install.html', 'join.html']);
  for (const p of pages) assert.ok(fs.existsSync(path.join(SITE, p)), `${p} is declared in vite.config.ts and missing`);
  assert.equal(vercel.cleanUrls, true, '/install serves install.html on Vercel, as Pages pretty URLs do');
  assert.equal(vercel.outputDirectory, 'dist');
});

test('the build leaves each declared page in dist', () => {
  assert.ok(fs.existsSync(DIST), 'dist/ is missing: run npm run build first');
  for (const p of declaredPages()) assert.ok(fs.existsSync(path.join(DIST, p)), `dist/${p}`);
  assert.ok(fs.existsSync(path.join(DIST, '_headers')) && fs.existsSync(path.join(DIST, '_redirects')), 'the hosting files ride along in dist');
});

test('a page that is gone goes to the front page on Cloudflare and on Vercel, never for good', () => {
  const text = read(SITE, 'public/_redirects');
  assert.equal(text, read(NOVA, 'public/_redirects'), 'both public folders carry the same redirects');
  const rules = parseRedirects(text);
  for (const gone of [...GONE, ...GONE.map((g) => `${g}.html`), '/app', '/app/anything/at/all']) {
    const rule = redirectFor(rules, gone);
    assert.ok(rule, `Cloudflare: ${gone} has no redirect`);
    assert.equal(rule.to, '/', gone);
    assert.equal(rule.status, 302, `${gone}: a 301 is kept by browsers for good`);
  }
  // Vercel carries the same list: the same sources, each to / and temporary.
  const vercelFrom = vercel.redirects.map((r) => r.source.replace('/:path*', '/*')).sort();
  assert.deepEqual(vercelFrom, rules.map((r) => r.from).sort(), 'vercel.json and _redirects name the same addresses');
  for (const r of vercel.redirects) {
    assert.equal(r.destination, '/', r.source);
    assert.equal(r.permanent, false, r.source);
  }
});

test('no live route is redirected away, and no redirect is a 200 rewrite to .html', () => {
  const rules = parseRedirects(read(SITE, 'public/_redirects'));
  for (const live of ['/', '/install', '/join', '/brand/desktop/og-nova.png', '/install.sh']) assert.equal(redirectFor(rules, live), null, `${live} must be served, not redirected`);
  for (const r of rules) assert.ok(!(r.status === 200 && /\.html$/i.test(r.to)), `${r.from}: a 200 rewrite to .html loops with Pages pretty URLs`);
  // The parser this test trusts does find such a rule when one is planted.
  const planted = parseRedirects('# note\n/factory /factory.html 200\n');
  assert.deepEqual(planted, [{ from: '/factory', to: '/factory.html', status: 200 }]);
});

test('no Pages Functions, no worker: wrangler is static output only', () => {
  for (const dir of [SITE, NOVA, DIST, path.join(NOVA, 'public'), path.join(SITE, 'public')]) {
    assert.equal(fs.existsSync(path.join(dir, 'functions')), false, `${dir}/functions`);
    assert.equal(fs.existsSync(path.join(dir, '_worker.js')), false, `${dir}/_worker.js`);
  }
  assert.match(read(SITE, 'wrangler.toml'), /pages_build_output_dir\s*=\s*"dist"/);
});

test('every file the site ships is under the 25 MiB Pages limit', () => {
  for (const dir of [path.join(SITE, 'public'), path.join(NOVA, 'public'), DIST]) {
    if (!fs.existsSync(dir)) continue;
    const files = walk(dir);
    assert.ok(files.length > 0, `${dir} is empty`);
    for (const f of files) assert.ok(fs.statSync(path.join(dir, f)).size < LIMIT, `${f} is over 25 MiB`);
  }
});
