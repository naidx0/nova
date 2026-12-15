/**
 * THE SITE FOLLOWS THE BOOK. The brand book in docs/brand/concepts/good-company is the source: the logo
 * files are the book's files byte for byte, the live wordmark's geometry is read out of them, icons carry
 * the names icons.json allows, every colour in the source is a colour the book names, the type is the
 * book's four faces served from this origin, and the twelve Pilots are the book's twelve.
 *
 * What it reads: site/src, the three html pages, public/brand and public/fonts, against the book's json
 * and logo folder. It does not look at pixels; tests/browser.test.mjs drives the built pages.
 */
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import { ICONS, LOGO_FILES, logoModule } from '../scripts/make-brand.mjs';
import { BOOK, SITE, load, walk } from './support.mjs';

const read = (...p) => fs.readFileSync(path.join(...p), 'utf8');
const json = (...p) => JSON.parse(read(...p));

/** The source the brand rules cover: everything under src except the native mirror, plus the html pages. */
const SOURCES = [
  ...walk(path.join(SITE, 'src'))
    .filter((f) => /\.(css|ts|tsx)$/.test(f) && !f.startsWith('nova/'))
    .map((f) => `src/${f}`),
  'index.html',
  'install.html',
  'join.html',
  'public/manifest.webmanifest',
];
const HAND_WRITTEN = SOURCES.filter((f) => !f.endsWith('.gen.ts'));

test('the source set is real: brand, landing, hello, meadow, sky, app and pages are all in it', () => {
  for (const dir of ['src/brand/', 'src/landing/', 'src/hello/', 'src/meadow/', 'src/sky/', 'src/app/', 'src/pages/']) assert.ok(SOURCES.some((f) => f.startsWith(dir)), dir);
  assert.ok(!SOURCES.some((f) => f.startsWith('src/nova/')), 'src/nova is the native mirror, pinned by its own tests');
});

test('every logo file the site ships is the book’s file, byte for byte', () => {
  const shipped = fs.readdirSync(path.join(SITE, 'public/brand')).filter((f) => f.endsWith('.svg'));
  assert.deepEqual(shipped.sort(), [...LOGO_FILES].sort(), 'public/brand holds exactly the logo files make-brand installs');
  for (const f of LOGO_FILES) {
    assert.ok(fs.readFileSync(path.join(SITE, 'public/brand', f)).equals(fs.readFileSync(path.join(BOOK, 'logo', f))), `${f} differs from the book: run node scripts/make-brand.mjs`);
  }
});

test('the live wordmark’s geometry is generated from the logo files, not edited by hand', () => {
  assert.equal(read(SITE, 'src/brand/logo.gen.ts'), logoModule(), 'logo.gen.ts is stale: run node scripts/make-brand.mjs');
});

test('every icon carries a name icons.json allows, and the generated set is the listed set', async () => {
  const allowed = new Set(json(BOOK, 'icons.json').groups.flatMap((g) => g.icons.map((i) => i.name)));
  for (const name of ICONS) assert.ok(allowed.has(name), `"${name}" is not in the book's icons.json`);
  const { ICON_PATHS } = await load('@/brand/icons.gen');
  assert.deepEqual(Object.keys(ICON_PATHS).sort(), [...ICONS].sort(), 'icons.gen.ts is stale: run node scripts/make-brand.mjs --icons <package>');
  for (const [name, paths] of Object.entries(ICON_PATHS)) {
    assert.ok(paths.length > 0, name);
    for (const d of paths) assert.match(d, /^M[\d\s.,MmLlHhVvCcSsQqTtAaZzeE-]+$/, `${name}: a path on the 24 grid`);
  }
  // Each use in the source names a generated icon (tsc checks the same; this catches a name built at run time).
  const used = new Set();
  for (const f of HAND_WRITTEN.filter((x) => x.endsWith('.tsx'))) {
    for (const m of read(SITE, f).matchAll(/<Icon\s+name="([\w-]+)"/g)) used.add(m[1]);
  }
  assert.ok(used.size > 5, 'the icon scan found the icons the pages draw');
  for (const name of used) assert.ok(name in ICON_PATHS, `<Icon name="${name}"> is not generated`);
});

/** Colours outside the book, each with the reason it is allowed. Anything else fails. */
const COLOUR_EXCEPTIONS = {
  '#bfe1ff': 'the middle of the day sky plate, painted behind it while the plate loads',
  '#b9b9b9': 'the silhouette grey a Pilot is shown in before it is given a colour',
};

/** Every hex colour written in `text`, lower-case. */
const hexes = (text) => [...text.matchAll(/#(?:[0-9a-fA-F]{8}|[0-9a-fA-F]{6}|[0-9a-fA-F]{3})(?![0-9a-zA-Z_-])/g)].map((m) => m[0].toLowerCase());

test('every colour in the source is one the book names', () => {
  const book = new Set();
  const collect = (v) => {
    if (typeof v === 'string') hexes(v).forEach((h) => book.add(h));
    else if (v && typeof v === 'object') Object.values(v).forEach(collect);
  };
  collect(json(BOOK, 'tokens.json'));
  collect(json(BOOK, 'pilots.json'));
  assert.ok(book.has('#7cc4ff') && book.has('#141414'), 'the book’s sky and ink were read');

  const seen = new Set();
  for (const f of HAND_WRITTEN) {
    for (const h of hexes(read(SITE, f))) {
      seen.add(h);
      assert.ok(book.has(h) || h in COLOUR_EXCEPTIONS, `${f}: ${h} is not a colour in tokens.json or pilots.json`);
    }
  }
  assert.ok(seen.size >= 10, 'the scan read the colours the pages use');
  for (const h of Object.keys(COLOUR_EXCEPTIONS)) assert.ok(seen.has(h), `${h} is listed as an exception and no longer used: remove it`);
  // The scan does catch a colour from outside the book.
  assert.deepEqual(hexes('a { color: #8B5CF6; border: 1px solid #fff }'), ['#8b5cf6', '#fff']);
  assert.ok(!book.has('#8b5cf6'), 'purple is not in the book');
});

test('four typefaces, served from this origin, used only through tokens', () => {
  const css = read(SITE, 'src/brand/brand.css');
  const faces = [...css.matchAll(/@font-face\s*{[^}]*font-family:\s*'([^']+)'[^}]*url\('([^']+)'\)/g)].map((m) => ({ family: m[1], file: m[2] }));
  assert.deepEqual(faces.map((f) => f.family).sort(), ['Funnel Display', 'Geist', 'Geist Mono', 'Inter Tight']);
  for (const f of faces) {
    assert.match(f.file, /^\/fonts\/[\w-]+\.woff2$/, `${f.family} is served from /fonts`);
    assert.ok(fs.existsSync(path.join(SITE, 'public', f.file)), `${f.file} is missing`);
  }
  const shipped = fs.readdirSync(path.join(SITE, 'public/fonts')).sort();
  assert.deepEqual(shipped, ['LICENSES.txt', ...faces.map((f) => path.basename(f.file))].sort(), 'public/fonts holds the four faces and their licence, nothing else');
  // The Open Font License asks that its text and each copyright notice travel with the files.
  const licence = read(SITE, 'public/fonts/LICENSES.txt');
  assert.match(licence, /SIL OPEN FONT LICENSE Version 1\.1/);
  for (const f of faces) assert.ok(licence.includes(`${f.family} (${path.basename(f.file)})`), `${f.family} is named in LICENSES.txt`);
  assert.equal(licence.match(/^Copyright \d{4} The .+ Project Authors/gm)?.length, 4, 'four copyright notices');
  // A family is named in brand.css (the faces and the four tokens) and nowhere else.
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

test('the twelve Pilots are the book’s twelve, each drawn by the engine from its definition', async () => {
  const { PILOTS, WEAR } = await load('@/brand/pilots');
  const book = json(BOOK, 'pilots.json').pilots;
  assert.equal(PILOTS.length, book.length);
  assert.deepEqual(PILOTS.map((p) => [p.name, p.hex]), book.map((p) => [p.name, p.hex]));
  assert.equal(new Set(PILOTS.map((p) => p.key)).size, PILOTS.length, 'every Pilot has its own key');
  for (const p of PILOTS) assert.ok(p.definition && typeof p.definition === 'object', `${p.name} carries its definition`);
  assert.deepEqual(WEAR.map((w) => w.hex).sort(), Object.values(json(BOOK, 'tokens.json').colour.pilotDefaults).sort(), 'the colours a Pilot can wear are the book’s defaults');
  // No Pilot is a traced file: the site holds no Pilot drawings of its own.
  const drawn = walk(path.join(SITE, 'public')).filter((f) => /pilot/i.test(f));
  assert.deepEqual(drawn, [], 'Pilots are drawn by open-bot-avatar, never shipped as files');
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
  assert.match(read(SITE, 'src/meadow/Meadow.tsx'), /logos belong to their owners/, 'the footer says whose they are');
});

test('the sky plates and the link-preview picture are there and small enough to load fast', () => {
  for (const [f, max] of [['sky-day.jpg', 320_000], ['sky-night.jpg', 320_000], ['sky-day-s.jpg', 80_000], ['sky-night-s.jpg', 80_000], ['og-nova.png', 700_000]]) {
    const size = fs.statSync(path.join(SITE, 'public/brand', f)).size;
    assert.ok(size > 10_000 && size < max, `${f} is ${size} bytes`);
  }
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
