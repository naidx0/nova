/* Measure every Pilot mark (svg.bot18) and person avatar (.person) Round 18 draws, per scene, with the nearest
   classed ancestors so each can be tied to a place. Writes .audit/lane-v/marks18-sizes.json.
   node src/marks18_sizes.cjs   (Playwright from docs/design/v2/node_modules) */
const path = require('path');
const fs = require('fs');
const { chromium } = require(process.env.PW || 'playwright');
const { SCENES, FRAME_CSS, W, H } = require('./scenes18.cjs');
const FILE = path.resolve(__dirname, '..', 'round-18.html');
const OUT = path.resolve(__dirname, '..', '..', '..', '..', '.audit', 'lane-v');
const EXTRA = [
  ['v2-workspace-chat', async (click) => { await click('[data-rail-el] [data-rail=work]'); }],
];
(async () => {
  const browser = await chromium.launch();
  const rows = [];
  for (const [id, drive] of [...SCENES, ...EXTRA]) {
    const page = await browser.newPage({ viewport: { width: W, height: H }, deviceScaleFactor: 2 });
    await page.goto('file://' + FILE);
    await page.addStyleTag({ content: FRAME_CSS });
    await page.evaluate(() => document.documentElement.setAttribute('data-mode', 'dark'));
    const click = async (sel) => { await page.click(sel, { timeout: 4000 }).catch(() => {}); await page.waitForTimeout(80); };
    await drive(click, page);
    await page.waitForTimeout(150);
    const got = await page.evaluate(() => {
      const ctx = (el) => { const out = []; let n = el.parentElement; while (n && out.length < 4) { const c = (n.className && n.className.baseVal === undefined) ? String(n.className).trim().split(/\s+/)[0] : ''; if (c) out.push(c); n = n.parentElement; } return out.join(' < '); };
      const vis = (r) => r.width > 0 && r.height > 0 && r.bottom > 0 && r.top < innerHeight;
      const res = [];
      document.querySelectorAll('svg.bot18').forEach((el) => { const r = el.getBoundingClientRect(); if (vis(r)) res.push({ kind: 'pilot', w: r.width, h: r.height, ctx: ctx(el) }); });
      document.querySelectorAll('.person').forEach((el) => { const r = el.getBoundingClientRect(); if (vis(r)) res.push({ kind: 'person', w: r.width, h: r.height, ctx: ctx(el) }); });
      return res;
    });
    got.forEach((g) => rows.push({ scene: id, ...g }));
    await page.close();
  }
  await browser.close();
  fs.mkdirSync(OUT, { recursive: true });
  fs.writeFileSync(path.join(OUT, 'marks18-sizes.json'), JSON.stringify(rows, null, 1));
  const agg = {};
  rows.forEach((r) => { const k = `${r.kind.padEnd(6)} ${String(r.w).padStart(4)}  ${r.ctx}`; agg[k] = (agg[k] || new Set()).add(r.scene); });
  Object.keys(agg).sort().forEach((k) => console.log(k, '  [', [...agg[k]].slice(0, 3).join(','), ']'));
})();
