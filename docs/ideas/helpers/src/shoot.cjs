// PLAYWRIGHT=<folder of playwright> node shoot.cjs [folder] : every state, headless, and sheets of them to look at.
const { chromium } = require(process.env.PLAYWRIGHT || 'playwright'), path = require('path'), out = path.resolve(process.argv[2] || path.join(__dirname, '../pictures'))
;(async () => {
  const b = await chromium.launch(), bad = e => { console.error(String(e)); process.exitCode = 1 }, jobs = []
  for (const as of ['list', 'board']) for (const w of [480, 860, 1440]) {
    for (const n of ['57', '3', '1', 'all', 'done', 'none']) jobs.push([`${as}-${n}-${w}-night`, { as, wide: w, with: n, look: 'night' }])
    for (const look of ['black', 'dusk']) jobs.push([`${as}-57-${w}-${look}`, { as, wide: w, with: '57', look }])
  }
  await Promise.all([1, 2].map(async () => { const p = await b.newPage({ viewport: { width: 1600, height: 1000 }, deviceScaleFactor: 2 }); p.on('pageerror', bad); p.on('request', r => /^(file|data|about):/.test(r.url()) || bad(r.url()))
    while (jobs.length) { const [name, ask] = jobs.shift(); await p.goto('about:blank'); await p.goto('file://' + path.join(__dirname, '../final.html') + '#bare&still&' + new URLSearchParams(ask)); await p.evaluate(() => document.fonts.ready); await p.locator('.nova').screenshot({ path: path.join(out, name + '.png') }) }
    await p.close() }))
  await b.close()
})()
