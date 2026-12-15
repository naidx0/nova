#!/usr/bin/env node
// Draws the Nova app icon, the one picture the apps, the site and the brand book share: four rounded seats with an
// open four-point star between them, washed with the book's own sky (backgrounds/blend.js, its stops pulled in so
// the whole run from sky to peach fits the mark), floating full-bleed with no outer border tile.
//
//   SEQ_CHROME=/path/to/chrome node scripts/make-icon.mjs
//
// Writes, from nothing but blend.js:
//   docs/brand/concepts/good-company/logo/nova-icon-{day,night}.svg     the icon (512 box), the sky embedded
// Then run `node scripts/make-brand.mjs` and `node scripts/make-raster.mjs` for the site's copies.
import fs from 'node:fs';
import path from 'node:path';
import url from 'node:url';
import { createRequire } from 'node:module';
import { chromium } from 'playwright-core';

const SITE = path.resolve(path.dirname(url.fileURLToPath(import.meta.url)), '..');
const ROOT = path.resolve(SITE, '..');
const BOOK = path.join(ROOT, 'docs/brand/concepts/good-company');
const CHROME = process.env.SEQ_CHROME || '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
const blend = createRequire(import.meta.url)(path.join(BOOK, 'backgrounds/blend.js'));

/** The sky on the seats: the plate's own swirl and streaks, its run pulled in to fit a mark. */
const WASH = {
  day: { span: 1.05, t0: 0.3, streak: 0.11, fine: 0.035,
    stops: [[0, '#3f93e0'], [0.18, '#4ea7f0'], [0.36, '#7cc4ff'], [0.5, '#cfe8ff'], [0.58, '#fff2ea'], [0.7, '#ffdcc8'], [0.86, '#ffc7aa'], [1, '#ffb894']] },
  // The night plate is mostly black, which would hide a seat; here its black is only the seam between sky and peach.
  night: { span: 1.05, t0: 0.3, streak: 0.1, fine: 0.03,
    stops: [[0, '#3f93e0'], [0.16, '#2a73b3'], [0.34, '#1d5c94'], [0.48, '#14304a'], [0.56, '#2a1f1c'], [0.68, '#6b4231'], [0.84, '#b98062'], [1, '#e0a283']] },
};
/** The faint edge that keeps a seat crisp against both light and dark surfaces. */
const LOOK = {
  day: { edge: 'rgba(20,20,20,0.08)' },
  night: { edge: 'rgba(255,255,255,0.12)' },
};

/** One seat (the top left) in a 256 box: outer corner 30, the big inner corner 62, `gap` between seats. */
function seat(gap) {
  const e = 128 - gap / 2, r = 30, R = 62;
  return `M32,${32 + r} A${r},${r} 0 0 1 ${32 + r},32 H${e} V${e - R} A${R},${R} 0 0 1 ${e - R},${e} H32 Z`;
}
function seats(gap) {
  const q = seat(gap);
  return [`<path d="${q}"/>`, `<path transform="matrix(-1 0 0 1 256 0)" d="${q}"/>`,
    `<path transform="matrix(1 0 0 -1 0 256)" d="${q}"/>`, `<path transform="matrix(-1 0 0 -1 256 256)" d="${q}"/>`].join('');
}

/** The website's full-bleed SVG with a transparent exterior and open center star. */
function icon(mode, jpg) {
  const { edge } = LOOK[mode];
  const size = 512, gap = 12;
  const s = size / 192;
  const off = (size - 256 * s) / 2;
  const id = `n${mode[0]}`;
  const body = `<defs><clipPath id="${id}">${seats(gap)}</clipPath></defs>`
    + `<g transform="translate(${off} ${off}) scale(${s})">`
    + `<image href="data:image/jpeg;base64,${jpg}" x="32" y="32" width="192" height="192" preserveAspectRatio="xMidYMid slice" clip-path="url(#${id})"/>`
    + `<g fill="none" stroke="${edge}" stroke-width="${1.5 / Math.max(s, 1)}">${seats(gap)}</g></g>`;
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${size} ${size}" role="img" aria-label="Nova"><title>Nova</title>${body}</svg>\n`;
}

const browser = await chromium.launch({ executablePath: CHROME, headless: true });
const page = await browser.newPage({ viewport: { width: 1024, height: 1024 }, deviceScaleFactor: 1 });

/** The wash as a 640 px square JPEG: blend.js renders the plate, the middle square is cut out and encoded in Chrome. */
async function wash(mode) {
  Object.assign(blend.PRE[mode], WASH[mode]);
  const bmp = blend.render(mode, 1820).toString('base64');
  return page.evaluate(async (src) => {
    const img = new Image();
    img.src = src;
    await img.decode();
    const c = document.createElement('canvas');
    c.width = c.height = 640;
    const side = img.height;
    c.getContext('2d').drawImage(img, (img.width - side) / 2, 0, side, side, 0, 0, 640, 640);
    return c.toDataURL('image/jpeg', 0.86).split(',')[1];
  }, `data:image/bmp;base64,${bmp}`);
}

for (const mode of ['day', 'night']) {
  const jpg = await wash(mode);
  const svg = path.join(BOOK, `logo/nova-icon-${mode}.svg`);
  fs.writeFileSync(svg, icon(mode, jpg));
  console.log(path.relative(ROOT, svg));
}
await browser.close();
