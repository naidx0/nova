#!/usr/bin/env node
// The PNG files browsers and link previews still ask for, rendered in Chrome from the brand's own
// drawings: the day icon at 32 (the tab), 180, 192 and 512 (home screens), the sky at half size for phones, and the
// link-preview picture at 1200 by 630, set in the landing's own type with its own Pilots.
//
//   SEQ_CHROME=/path/to/chrome node scripts/make-raster.mjs            icons
//   SEQ_CHROME=... node scripts/make-raster.mjs --og http://127.0.0.1:4173/   icons and the preview picture (needs the site running: `npm run preview`)
import fs from 'node:fs';
import path from 'node:path';
import url from 'node:url';
import { chromium } from 'playwright-core';

const SITE = path.resolve(path.dirname(url.fileURLToPath(import.meta.url)), '..');
const BRAND = path.join(SITE, 'public/brand');
/** The link-preview picture. Its name changes when the picture does: sites that show previews keep the old file by its address. */
const OG = 'og-nova.png';
const CHROME = process.env.SEQ_CHROME || '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';

const ICONS = [
  ['nova-icon-day.svg', 32, 'nova-icon-32.png'],
  ['nova-icon-day.svg', 180, 'nova-icon-180.png'],
  ['nova-icon-day.svg', 192, 'nova-icon-192.png'],
  ['nova-icon-day.svg', 512, 'nova-icon-512.png'],
];

const browser = await chromium.launch({ executablePath: CHROME, headless: true });
for (const [svg, size, out] of ICONS) {
  const page = await browser.newPage({ viewport: { width: size, height: size }, deviceScaleFactor: 1 });
  const data = fs.readFileSync(path.join(BRAND, svg)).toString('base64');
  await page.setContent(`<style>html,body{margin:0;background:transparent}img{display:block;width:${size}px;height:${size}px}</style><img src="data:image/svg+xml;base64,${data}">`);
  await page.screenshot({ path: path.join(BRAND, out), omitBackground: true });
  await page.close();
  console.log(`${out} (${size} px, from ${svg})`);
}

// The sky a phone is given: the book's plate at half its width.
for (const sky of ['sky-day', 'sky-night']) {
  const page = await browser.newPage({ viewport: { width: 1200, height: 675 }, deviceScaleFactor: 1 });
  const data = fs.readFileSync(path.join(BRAND, `${sky}.jpg`)).toString('base64');
  await page.setContent(`<style>html,body{margin:0}img{display:block;width:1200px;height:675px}</style><img src="data:image/jpeg;base64,${data}">`);
  await page.screenshot({ path: path.join(BRAND, `${sky}-s.jpg`), type: 'jpeg', quality: 72 });
  await page.close();
  console.log(`${sky}-s.jpg (1200 px, from ${sky}.jpg)`);
}

const og = process.argv.indexOf('--og');
if (og > 0) {
  // Twice the pixels of the 1200 by 630 a preview asks for would be 2400 wide; previews are shown at about
  // 500, so one-to-one is sharp enough and keeps the file small.
  const page = await browser.newPage({ viewport: { width: 1200, height: 630 }, deviceScaleFactor: 1, reducedMotion: 'reduce', colorScheme: 'light' });
  await page.goto(process.argv[og + 1], { waitUntil: 'networkidle' });
  // The picture is the sky, the name, the page's promise, one line and the company. No controls: nothing
  // in a picture can be pressed. Sized to be read at a third of its width, which is how a post shows it.
  // It is laid over the landing so it is set in the landing's own type and stands its own Pilots in it.
  await page.evaluate(() => {
    const card = document.createElement('div');
    card.id = 'og';
    card.innerHTML = '<img src="/brand/nova-wordmark-on-sky.svg" alt=""><h1>A company<br>you can talk to.</h1><p>People and AI Pilots, working in one conversation.</p>';
    card.append(document.querySelector('.mw-crew'));
    document.body.append(card);
  });
  await page.addStyleTag({
    content: `
      html,body{overflow:hidden!important}
      #og{position:fixed;inset:0;z-index:999;display:grid;align-content:start;justify-items:center;padding:56px 64px 0;background:#bfe1ff url(/brand/sky-day.jpg) center/cover;color:var(--ink);text-align:center}
      #og img{width:176px;height:auto}
      #og h1{margin-top:22px;font:500 122px/.94 var(--display);letter-spacing:-.045em}
      #og p{margin-top:26px;font:400 31px/1.25 var(--read);letter-spacing:-.01em}
      #og .mw-crew{position:absolute;inset:auto 64px 44px;display:flex;justify-content:space-between;margin:0;max-width:none}
      #og .mw-crew li{flex:0 0 68px;padding:0;background:none!important}
    `,
  });
  await page.waitForTimeout(600);
  await page.screenshot({ path: path.join(BRAND, OG) });
  console.log(`${OG} (1200 by 630)`);
}
await browser.close();
