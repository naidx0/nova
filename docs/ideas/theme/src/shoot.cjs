// node shoot.cjs [part of a name]: the pictures, headless
const { chromium } = require('playwright'), path = require('path'), fs = require('fs'), out = path.join(__dirname, '../pictures'), only = process.argv[2] || ''
;(async () => {
  fs.mkdirSync(out, { recursive: true })
  const b = await chromium.launch({ args: ['--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--ignore-gpu-blocklist'] }), p = await b.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: +process.env.SCALE || 2 })
  p.on('pageerror', e => { console.error(String(e).slice(0, 500)); process.exitCode = 1 })
  for (const way of ['a', 'b']) for (const show of ['first', 'settings', 'empty', 'news', 'site', 'icon']) { const name = `${way}-${show}`; if (!name.includes(only)) continue
    await p.goto('about:blank'); await p.goto('file://' + path.join(__dirname, '../final.html') + `#way=${way}&show=${show}`); await p.waitForSelector('body[data-done]'); await p.evaluate(() => document.fonts.ready); await p.waitForTimeout(200); await p.locator('.stage > *').screenshot({ path: path.join(out, name + '.jpg'), type: 'jpeg', quality: 88 }) }
  await b.close()
})()
