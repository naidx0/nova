/* Frameless Round 18 shots at the app's window: 1404x864 CSS px, device scale 2, so 2808x1728.
   The study bar (logo, "Round eighteen", Study / App / Kit, theme toggle) is hidden and the app
   fills the viewport. One PNG per GPUI v2-* scene, dark and light, in .audit/r18-app/.
   node src/shoot18_app.cjs [dark|light]
   Playwright resolves from docs/design/v2/node_modules (npm install there). PW= overrides the package. */
const path = require('path');
const fs = require('fs');
const { chromium } = require(process.env.PW || 'playwright');

const FILE = path.resolve(__dirname, '..', 'round-18.html');
const OUT = path.resolve(__dirname, '..', '..', '..', '..', '.audit', 'r18-app');
const MODES = process.argv.slice(2).length ? process.argv.slice(2) : ['dark', 'light'];
const W = 1404;
const H = 864;
fs.mkdirSync(OUT, { recursive: true });

const { SCENES, FRAME_CSS } = require('./scenes18.cjs');

function pngSize(buf) {
  return { w: buf.readUInt32BE(16), h: buf.readUInt32BE(20) };
}

(async () => {
  const browser = await chromium.launch();
  const errs = [];
  let n = 0;
  for (const mode of MODES) {
    for (const [id, drive] of SCENES) {
      const page = await browser.newPage({ viewport: { width: W, height: H }, deviceScaleFactor: 2, reducedMotion: 'reduce' });
      page.on('pageerror', (e) => errs.push(`${id} ${mode}: ${e.message}`));
      page.on('console', (m) => { if (m.type() === 'error') errs.push(`${id} ${mode} console: ${m.text()}`); });
      const url = 'file:///' + FILE.replace(/\\/g, '/') + '#app/' + mode;
      await page.goto(url);
      await page.addStyleTag({ content: FRAME_CSS });
      await page.evaluate(async () => {
        await document.fonts.ready;
        if (!document.fonts.check('16px Geist') || !document.fonts.check('16px "Geist Mono"')) throw new Error('Geist did not load');
      });
      await page.waitForTimeout(400);
      const click = async (q) => { await page.click(q); await page.waitForTimeout(220); };
      try {
        await drive(click, page);
        await page.waitForTimeout(180);
        const fit = await page.evaluate(() => {
          const app = document.querySelector('[data-app]');
          const bar = document.querySelector('.x-bar');
          const r = app.getBoundingClientRect();
          const b = bar.getBoundingClientRect();
          return { w: Math.round(r.width), h: Math.round(r.height), bar: Math.round(b.height) };
        });
        if (fit.w !== W || fit.h !== H || fit.bar !== 0) errs.push(`${id} ${mode}: frame not hidden (${fit.w}x${fit.h}, bar ${fit.bar})`);
        const buf = await page.screenshot({ type: 'png' });
        const sz = pngSize(buf);
        if (sz.w !== W * 2 || sz.h !== H * 2) errs.push(`${id} ${mode}: png ${sz.w}x${sz.h}`);
        fs.writeFileSync(path.join(OUT, `${id}-${mode}.png`), buf);
        n++;
      } catch (e) {
        errs.push(`${id} ${mode}: ${e.message.split('\n')[0]}`);
      }
      await page.close();
    }
  }
  await browser.close();
  console.log(`${n} shots in ${OUT}`);
  console.log(errs.length ? 'ERRORS\n' + errs.join('\n') : 'no errors');
  process.exit(errs.length ? 1 : 0);
})().catch((e) => { console.log('CRASH ' + e.message.split('\n').slice(0, 4).join(' ')); process.exit(1); });
