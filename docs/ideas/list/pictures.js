// `node pictures.js` draws every page of `ways.html` into this folder, twice as large as on the screen. Needs Playwright.
const { chromium } = require('playwright'), path = require('path')
const ALL = { '1-beside': 'see=beside', '2-today': 'way=today', '3-a-one-line-each': 'way=a', '4-b-your-turn-first': 'way=b', '5-c-by-project': 'way=c', '6-signs': 'see=signs' }
;(async () => {
  const browser = await chromium.launch(), page = await browser.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2 })
  page.on('pageerror', e => { console.error(e); process.exitCode = 1 })
  page.on('requestfailed', r => { console.error('missing', r.url()); process.exitCode = 1 })
  for (const [name, ask] of Object.entries(ALL)) {
    await page.goto('file://' + path.join(__dirname, 'ways.html') + '?' + ask)
    await page.evaluate(() => document.fonts.ready)
    await page.locator(ask.startsWith('see') ? 'body > div' : '.window').screenshot({ path: path.join(process.argv[2] || __dirname, name + '.png') })
  }
  await browser.close()
})()
