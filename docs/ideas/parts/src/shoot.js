// node shoot.js <out.png> <page with its query> <wide> <high> : one picture at 2x
const { chromium } = require('playwright'), path = require('path');
(async () => {
  const jobs = process.argv.slice(2), b = await chromium.launch();
  for (let i = 0; i < jobs.length; i += 4) {
    const [out, page, wide, high] = jobs.slice(i, i + 4);
    const p = await b.newPage({ viewport: { width: +wide, height: +high }, deviceScaleFactor: 2 });
    p.on('pageerror', e => { console.error(page, e.message); process.exitCode = 1; });
    await p.goto('file://' + path.join(__dirname, page)); await p.waitForFunction('window.READY', null, { timeout: 5000 });
    await p.screenshot({ path: out }); await p.close();
  }
  await b.close();
})();
