/**
 * THE SITE KEEPS ITS OWN TOKENS, IN STEP WITH THE APP. site/src/brand/brand.css holds every colour the
 * pages use; its neutral steps are the app's (docs/brand/v2/tokens.json, equal to desktop/src/theme.css).
 * Icons are Phosphor, as in the app; the type is Geist and Geist Mono served from this origin; the one
 * accent is the app's violet; and every outside address is a known one.
 *
 * What it reads: site/src, the three html pages, public/brand and public/fonts. It does not look at
 * pixels; tests/browser.test.mjs drives the built pages.
 */
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import { ROOT, SITE, load, walk } from './support.mjs';

const read = (...p) => fs.readFileSync(path.join(...p), 'utf8');
const json = (...p) => JSON.parse(read(...p));

/** The source the brand rules cover: everything under src, plus the html pages. */
const SOURCES = [
  ...walk(path.join(SITE, 'src'))
    .filter((f) => /\.(css|ts|tsx)$/.test(f))
    .map((f) => `src/${f}`),
  'index.html',
  'install.html',
  'join.html',
];
const HAND_WRITTEN = SOURCES.filter((f) => !f.endsWith('.gen.ts'));

test('the source set is real: brand, landing, app and pages are all in it', () => {
  for (const dir of ['src/brand/', 'src/landing/', 'src/app/', 'src/pages/']) assert.ok(SOURCES.some((f) => f.startsWith(dir)), dir);
});

test('icons are Phosphor, as in the app: no page draws a vendored Hugeicons set', () => {
  const pages = ['src/install.tsx', 'src/join.tsx', 'src/landing/Desktop.tsx'];
  for (const f of pages) assert.match(read(SITE, f), /from '@phosphor-icons\/react'/, `${f} draws its icons with Phosphor`);
  for (const f of HAND_WRITTEN) {
    const text = read(SITE, f);
    assert.doesNotMatch(text, /@\/brand\/Icon\b|icons\.gen|hugeicons/i, `${f} reaches for the old Hugeicons set`);
  }
  assert.ok(!fs.existsSync(path.join(SITE, 'src/brand/icons.gen.ts')), 'the vendored Hugeicons file is still shipped');
});

/** Every hex colour written in `text`, lower-case. */
const hexes = (text) => [...text.matchAll(/#(?:[0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{3})(?![0-9a-zA-Z_-])/g)].map((m) => m[0].toLowerCase());
/** The custom properties a block of CSS declares. */
const props = (block) => Object.fromEntries([...block.matchAll(/(--[\w-]+):\s*([^;]+);/g)].map((m) => [m[1], m[2].trim()]));

test('every colour outside brand.css is one brand.css declares', () => {
  const declared = new Set(hexes(read(SITE, 'src/brand/brand.css')));
  assert.ok(declared.has('#141414') && declared.has('#ffffff'), 'brand.css was read');
  let seen = 0;
  for (const f of HAND_WRITTEN.filter((x) => x !== 'src/brand/brand.css')) {
    for (const h of hexes(read(SITE, f))) {
      seen += 1;
      assert.ok(declared.has(h), `${f}: ${h} is not a colour brand.css declares`);
    }
  }
  assert.ok(seen >= 4, 'the scan read the colours the html pages paint before the script runs');
  assert.deepEqual(hexes('a { color: #8B5CF6; border: 1px solid #fff }'), ['#8b5cf6', '#fff']);
});

test('the site’s neutral steps are the app’s, in light and in dark', () => {
  const css = read(SITE, 'src/brand/brand.css');
  const light = props(css.match(/:root \{([\s\S]*?)\n\}/)[1]);
  const dark = props(css.match(/:root\[data-mode='dark'\] \{([\s\S]*?)\n\}/)[1]);
  const app = json(ROOT, 'docs/brand/v2/tokens.json');
  const same = { '--ground': '--bg', '--sidebar': '--bg2', '--grey': '--s1', '--selected': '--s2', '--text': '--t1', '--text2': '--t2', '--text3': '--t3', '--ok': '--add-text', '--bad': '--del-text', '--sky': '--plan' };
  for (const [site, token] of Object.entries(same)) {
    assert.equal(light[site], app.light[token], `light ${site} is the app's ${token}`);
    assert.equal(dark[site], app.dark[token], `dark ${site} is the app's ${token}`);
  }
});

test('the one accent is the app’s violet: no sky blue or peach is left, and links read as ink', () => {
  const css = read(SITE, 'src/brand/brand.css');
  for (const old of ['#7cc4ff', '#0b63bd', '#ffd9c4', '#bfe1ff']) {
    for (const f of HAND_WRITTEN) assert.ok(!hexes(read(SITE, f)).includes(old), `${f} still paints Good Company's ${old}`);
  }
  const light = props(css.match(/:root \{([\s\S]*?)\n\}/)[1]);
  const dark = props(css.match(/:root\[data-mode='dark'\] \{([\s\S]*?)\n\}/)[1]);
  assert.equal(light['--link'], 'var(--text)', 'a link is ink in light');
  assert.ok(!('--link' in dark) || dark['--link'] === 'var(--text)', 'a link is ink in dark');
});

test('two typefaces, Geist and Geist Mono, served from this origin, used only through tokens', () => {
  const css = read(SITE, 'src/brand/brand.css');
  const faces = [...css.matchAll(/@font-face\s*{[^}]*font-family:\s*'([^']+)'[^}]*url\('([^']+)'\)/g)].map((m) => ({ family: m[1], file: m[2] }));
  assert.deepEqual(faces.map((f) => f.family).sort(), ['Geist', 'Geist Mono']);
  for (const f of faces) {
    assert.match(f.file, /^\/fonts\/[\w-]+\.woff2$/, `${f.family} is served from /fonts`);
    assert.ok(fs.existsSync(path.join(SITE, 'public', f.file)), `${f.file} is missing`);
  }
  const shipped = fs.readdirSync(path.join(SITE, 'public/fonts')).sort();
  assert.deepEqual(shipped, ['LICENSES.txt', ...faces.map((f) => path.basename(f.file))].sort(), 'public/fonts holds the two faces and their licence, nothing else');
  // The Open Font License asks that its text and each copyright notice travel with the files.
  const licence = read(SITE, 'public/fonts/LICENSES.txt');
  assert.match(licence, /SIL OPEN FONT LICENSE Version 1\.1/);
  for (const f of faces) assert.ok(licence.includes(`${f.family} (${path.basename(f.file)})`), `${f.family} is named in LICENSES.txt`);
  assert.doesNotMatch(licence, /Funnel Display|Inter Tight/, 'LICENSES.txt names a face the site no longer ships');
  assert.equal(licence.match(/^Copyright \d{4} The .+ Project Authors/gm)?.length, 2, 'two copyright notices');
  // Every family token is Geist or Geist Mono; a family is named in brand.css and nowhere else.
  for (const m of css.matchAll(/--(display|read|desktop|mono):\s*([^;]+);/g)) assert.match(m[2], /^(var\(--desktop\)|'Geist'|'Geist Mono')/, `--${m[1]}: ${m[2]}`);
  for (const f of HAND_WRITTEN.filter((x) => x.endsWith('.css') && x !== 'src/brand/brand.css')) {
    const text = read(SITE, f);
    assert.doesNotMatch(text, /font-family:\s*(?!var\(--(display|read|mono|desktop)\))/, `${f}: a font-family that is not a brand token`);
    for (const m of text.matchAll(/\bfont:\s*([^;]+);/g)) assert.match(m[1], /var\(--(display|read|mono|desktop)\)|inherit/, `${f}: font: ${m[1]}`);
  }
});

/** The only addresses outside this origin the pages may name, and why. Nothing is loaded from any of them. */
const OUTSIDE = {
  'https://www.trysequence.app/': 'the canonical address and the link-preview picture (www: the bare domain answers with a redirect)',
  'https://github.com/naidx0/nova': 'the public repository: the top bar and footer link, and on /install its releases and install guide',
};

test('nothing is loaded from another origin, and every outside link is a known one', () => {
  const seen = new Set();
  for (const f of HAND_WRITTEN) {
    for (const m of read(SITE, f).matchAll(/https?:\/\/[^\s"'`)<>]+/g)) {
      const known = Object.keys(OUTSIDE).find((o) => m[0] === o || (o.endsWith('/') && m[0].startsWith(o)));
      assert.ok(known, `${f}: ${m[0]} is not a known outside address`);
      seen.add(known);
    }
    assert.doesNotMatch(read(SITE, f), /fonts\.googleapis|fonts\.gstatic|cdn\.|unpkg|jsdelivr/, `${f} reaches for a CDN`);
  }
  assert.deepEqual([...seen].sort(), Object.keys(OUTSIDE).sort(), 'an address in the list is no longer used: remove it');
});

test('every other company’s logo on the page is a vendored file with its source written down', () => {
  const used = new Set();
  for (const f of HAND_WRITTEN) for (const m of read(SITE, f).matchAll(/\/logos\/([\w-]+\.svg)/g)) used.add(m[1]);
  assert.ok(used.size >= 10, `the scan found ${used.size} logos in the source`);
  // sequence.svg is the old mark the native guard pins; no page shows it.
  const shipped = fs.readdirSync(path.join(SITE, 'public/logos')).filter((f) => f.endsWith('.svg') && f !== 'sequence.svg');
  assert.deepEqual(shipped.sort(), [...used].sort(), 'public/logos holds the logos the pages show, and no others');
  const provenance = read(SITE, 'public/logos/README.md');
  for (const f of used) assert.ok(provenance.includes(`| ${f} |`), `${f} has no source in public/logos/README.md`);
});

test('the link-preview picture is there and small enough to load fast', () => {
  const size = fs.statSync(path.join(SITE, 'public/brand/desktop/og-nova.png')).size;
  assert.ok(size > 10_000 && size < 700_000, `og-nova.png is ${size} bytes`);
});

/** What is wrong with a page's link preview, as a list of sentences. Empty when a post of its link will draw the card. */
function previewFaults(html, publicDir) {
  const meta = (key) => html.match(new RegExp(`<meta (?:property|name)="${key}" content="([^"]*)"`))?.[1];
  const faults = [];
  for (const key of ['og:title', 'og:description', 'og:image', 'og:image:alt', 'twitter:title', 'twitter:description', 'twitter:image']) if (!meta(key)) faults.push(`${key} is missing`);
  if (meta('twitter:card') !== 'summary_large_image') faults.push('twitter:card is not summary_large_image');
  const image = meta('og:image') ?? '';
  if (meta('twitter:image') !== image) faults.push('twitter:image and og:image differ');
  // A crawler is not sure to follow a redirect for the picture, and the bare domain answers with one.
  if (!image.startsWith('https://www.trysequence.app/')) faults.push(`the picture is not on the www address: ${image}`);
  const file = path.join(publicDir, image.replace('https://www.trysequence.app/', ''));
  if (!image || !fs.existsSync(file) || !fs.statSync(file).isFile()) return [...faults, `the picture is not a file the site ships: ${image}`];
  const png = fs.readFileSync(file);
  const [w, h] = [png.readUInt32BE(16), png.readUInt32BE(20)];
  if (png.toString('latin1', 1, 4) !== 'PNG') faults.push('the picture is not a PNG');
  if (`${w}x${h}` !== `${meta('og:image:width')}x${meta('og:image:height')}`) faults.push(`the picture is ${w} by ${h}, the page says ${meta('og:image:width')} by ${meta('og:image:height')}`);
  if (Math.abs(w / h - 1.91) > 0.02 || w < 1200) faults.push(`${w} by ${h} is not a large card (1200 by 630)`);
  return faults;
}

test('every page a person can post has a link preview that draws: the card, its picture, and the www address', () => {
  const pub = path.join(SITE, 'public');
  for (const f of ['index.html', 'install.html', 'join.html']) assert.deepEqual(previewFaults(read(SITE, f), pub), [], f);
  const index = read(SITE, 'index.html');
  assert.match(index, /<link rel="canonical" href="https:\/\/www\.trysequence\.app\/" \/>/);
  // The old picture is gone, so no page can name it by accident.
  assert.ok(!fs.existsSync(path.join(pub, 'brand/og.png')), 'the old preview picture is still shipped');
  // The check does find each fault when one is planted.
  assert.ok(previewFaults('<html></html>', pub).includes('og:image is missing'));
  assert.ok(previewFaults(index.replaceAll('https://www.trysequence.app/brand', 'https://trysequence.app/brand'), pub).some((x) => x.startsWith('the picture is not on the www address')));
  assert.ok(previewFaults(index.replace('og-nova.png', 'og.png').replace('og-nova.png', 'og.png'), pub).some((x) => x.startsWith('the picture is not a file')));
  assert.ok(previewFaults(index.replace('content="630"', 'content="600"'), pub).some((x) => x.includes('the page says 1200 by 600')));
});
