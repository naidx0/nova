// PLAYWRIGHT=<folder> BROWSER=<program> node shoot.cjs [part of a name] : the pictures, headless
const { chromium } = require(process.env.PLAYWRIGHT || 'playwright'), path = require('path'), out = path.join(__dirname, '../pictures'), only = process.argv[2] || ''
;(async () => {
  const b = await chromium.launch({ executablePath: process.env.BROWSER, args: ['--use-angle=metal', '--enable-gpu', '--ignore-gpu-blocklist'] }), p = await b.newPage({ viewport: { width: 1480, height: 1000 }, deviceScaleFactor: 2 })
  p.on('pageerror', e => { console.error(String(e)); process.exitCode = 1 }); p.on('request', r => /^(file|data|about|blob):/.test(r.url()) || (console.error('asks for', r.url()), process.exitCode = 1))
  const jobs = []
  for (const look of ['black', 'ultra', 'night', 'dusk']) { jobs.push([`classes-${look}`, { show: 'classes', look }]); for (const show of ['first', 'setup', 'settings', 'connections', 'library', 'invites']) for (const wide of look === 'black' ? [480, 860, 1440] : [1440]) jobs.push([`${show}-${wide}-${look}`, { show, wide, look }]) }
  for (const of of ['files', 'passwords', 'computers']) jobs.push([`invites-${of}-1440-black`, { show: 'invites', of, wide: 1440 }])
  for (const [show, more] of [['classes', {}], ['setup', {}], ['invites', {}]]) jobs.push([`${show}-under-the-pointer`, { show, how: 'under', ...more }])
  for (const [name, ask] of jobs.filter(it => it[0].includes(only))) { await p.goto('about:blank'); await p.goto('file://' + path.join(__dirname, '../final.html') + '#bare=1&' + new URLSearchParams(ask)); await p.waitForSelector('.nova, .table'); await p.waitForTimeout(120); await p.locator('.nova, .table').first().screenshot({ path: path.join(out, name + '.jpg'), type: 'jpeg', quality: 88 }) }
  await b.close()
})()
