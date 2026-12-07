#!/usr/bin/env node
// Draws the Nova app icon, the one picture the apps, the site and the brand book share: four rounded seats with an
// open four-point star between them, washed with the book's own sky (backgrounds/blend.js, its stops pulled in so
// the whole run from sky to peach fits the mark), on a plain paper tile in light and a night tile in dark.
//
//   SEQ_CHROME=/path/to/chrome node scripts/make-icon.mjs
//
// Writes, from nothing but blend.js:
//   docs/brand/concepts/good-company/logo/nova-icon-{day,night}.svg     the icon (512 box), the sky embedded
//   docs/brand/nova/app-icon/nova-icon-{day,night}-macos-{32..1024}.png  macOS sizes (bundle_macos.py, make_windows_icon.py)
//   native/scenes/assets/brand-icon-{day,night}.png                    the app's own copy, the 64 frame (its SVG renderer draws no images)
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
/** The tile's ground, and the faint edge that keeps a seat where its wash meets the ground's own tone. */
const LOOK = {
  day: { ground: '#ffffff', edge: 'rgba(20,20,20,0.08)', rim: 'rgba(20,20,20,0.06)' },
  night: { ground: '#121212', edge: 'rgba(255,255,255,0.12)', rim: 'rgba(255,255,255,0.07)' },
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

/**
 * The icon in a `size` box. The tile is `plate` wide at `inset` (the macOS grid: 824 of 1024 at 100), the seats
 * `k` of it. Small sizes take a bigger mark and wider gaps, so the star still opens at 16 px.
 */
function icon(mode, jpg, { size = 512, inset = 0, plate = size, k = 0.555, gap = 12 } = {}) {
  const { ground, edge, rim } = LOOK[mode];
  const rx = plate * 0.2246;
  const s = (plate * k) / 192;
  const off = inset + (plate - 256 * s) / 2;
  const id = `n${mode[0]}`;
  const body = `<defs><clipPath id="${id}">${seats(gap)}</clipPath></defs>`
    + `<rect x="${inset}" y="${inset}" width="${plate}" height="${plate}" rx="${rx}" fill="${ground}"/>`
    + `<rect x="${inset + 0.5}" y="${inset + 0.5}" width="${plate - 1}" height="${plate - 1}" rx="${rx - 0.5}" fill="none" stroke="${rim}"/>`
    + `<g transform="translate(${off} ${off}) scale(${s})">`
    + `<image href="data:image/jpeg;base64,${jpg}" x="32" y="32" width="192" height="192" preserveAspectRatio="xMidYMid slice" clip-path="url(#${id})"/>`
    + `<g fill="none" stroke="${edge}" stroke-width="${1.5 / Math.max(s, 1)}">${seats(gap)}</g></g>`;
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${size} ${size}" role="img" aria-label="Nova"><title>Nova</title>${body}</svg>\n`;
}

const SMALL = (size) => ({ size, k: 0.7, gap: 22 }); // full-bleed, the optical cut for 16 and 32 (at 1x and 2x)
const MACOS = (size) => ({ size, inset: (size * 100) / 1024, plate: (size * 824) / 1024 });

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

async function png(svg, size, out) {
  await page.setViewportSize({ width: size, height: size });
  const data = Buffer.from(svg).toString('base64');
  await page.setContent(`<style>html,body{margin:0;background:transparent}img{display:block;width:${size}px;height:${size}px}</style><img src="data:image/svg+xml;base64,${data}">`);
  await page.locator('img').evaluate((i) => i.decode());
  await page.screenshot({ path: out, omitBackground: true, clip: { x: 0, y: 0, width: size, height: size } });
  console.log(path.relative(ROOT, out));
}

for (const mode of ['day', 'night']) {
  const jpg = await wash(mode);
  const svg = path.join(BOOK, `logo/nova-icon-${mode}.svg`);
  fs.writeFileSync(svg, icon(mode, jpg));
  console.log(path.relative(ROOT, svg));
  // macOS: 32 and 64 are 16 and 32 at 2x, full bleed; 128 up stand on the 824/1024 grid.
  for (const px of [32, 64]) await png(icon(mode, jpg, SMALL(px)), px, path.join(ROOT, `docs/brand/nova/app-icon/nova-icon-${mode}-macos-${px}.png`));
  for (const px of [128, 256, 512, 1024]) await png(icon(mode, jpg, MACOS(px)), px, path.join(ROOT, `docs/brand/nova/app-icon/nova-icon-${mode}-macos-${px}.png`));
  fs.copyFileSync(path.join(ROOT, `docs/brand/nova/app-icon/nova-icon-${mode}-macos-64.png`), path.join(ROOT, `native/scenes/assets/brand-icon-${mode}.png`));
}
await browser.close();
