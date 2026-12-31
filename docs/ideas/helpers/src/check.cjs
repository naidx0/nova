// PLAYWRIGHT=<folder of playwright> node check.cjs [folder for pictures] : presses through every state, and says what does not hold.
const { chromium } = require(process.env.PLAYWRIGHT || 'playwright'), path = require('path'), fs = require('fs'), out = process.argv[2]
let bad = 0, good = 0; const holds = (what, is) => { if (is) good++; else { bad++; console.log('NOT', what) } }
;(async () => {
  // Its own sheet writes names and never values.
  const own = fs.readFileSync(path.join(__dirname, 'helpers.css'), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '')
  const values = own.match(/#[0-9a-f]{3,8}\b(?=[^{]*})|rgb\([^)]*\)|font: \d[^;]*;|\b\d+m?s\b/gi) || []; holds('no colour, size of letters or time of its own: ' + values, values.filter(it => it !== '#000').length === 0)
  const b = await chromium.launch(), url = 'file://' + path.join(__dirname, '../final.html')
  const page = async (ask, size = { width: 1600, height: 1040 }) => { const p = await b.newPage({ viewport: size }); p.on('pageerror', e => holds('no error: ' + ask + ' ' + e, false)); p.on('request', r => /^(file|data):/.test(r.url()) || holds('no network: ' + r.url(), false)); await p.goto(url + '#' + ask); return p }
  const shot = (p, name) => out && p.locator('.nova').screenshot({ path: `${out}/${name}.png` })
  const n = (p, st) => p.evaluate(st => all.helpers.filter(it => it.st === st).length, st)
  const over = p => p.evaluate(() => [...document.querySelectorAll('.fits :is(.line, .last, .batch-line, .batch-title, .first, .queue button, h3, .of, .mini, .need)')].flatMap(l => { const k = [...l.children].filter(it => !it.matches('.into, .stop, .plate') && it.offsetWidth && it.offsetHeight).map(it => ({ it, r: it.getBoundingClientRect(), f: it.matches('.fades') ? 8 : 0 })); return k.flatMap((a, i) => k.slice(i + 1).filter(c => a.r.top < c.r.bottom - 2 && c.r.top < a.r.bottom - 2 && a.r.right - a.f > c.r.left + 1 && a.r.left < c.r.left).map(c => a.it.className + '/' + c.it.className + ' ' + l.textContent.slice(0, 30))).concat([...l.children].filter(it => it.scrollWidth > it.clientWidth + 1 && !it.matches('.fades, .says, .name, svg, .into') && getComputedStyle(it).display !== 'inline').map(it => 'wide ' + it.className + ' ' + l.textContent.slice(0, 30))) }))
  const whole = async (p, at) => {
    const o = await over(p); holds(at + ' nothing lies over another: ' + o.slice(0, 3), !o.length)
    const low = await p.evaluate(() => [...document.querySelectorAll('.fits .line')].filter(it => it.offsetHeight !== 38).length); holds(at + ' every row is as high as it is: ' + low, !low)
    const cut = await p.evaluate(() => { const r = document.querySelector('.fits').getBoundingClientRect(); return [...document.querySelectorAll('.fits :is([data-k], .act, .icon)')].filter(it => it.getBoundingClientRect().right > r.right + 1).length }); holds(at + ' nothing goes over the edge', !cut)
  }
  const jobs = []
  for (const as of ['list', 'board']) for (const wide of [480, 860, 1440]) for (const w of ['57', '3', '1', 'all', 'done', 'none']) jobs.push(async () => {
    const at = `${as} ${wide} ${w}:`, p = await page(`as=${as}&wide=${wide}&with=${w}`)
    await whole(p, at)
    const twice = await p.evaluate(() => { const k = [...document.querySelectorAll('.fits [data-k]')].map(it => it.dataset.k); return k.length - new Set(k).size }); holds(at + ' everybody stands there once', twice === 0)
    holds(at + ' the switch is there unless nobody helps', await p.locator('.shows-as').count() === (w === 'none' ? 0 : 1))
    if (w === 'none') holds(at + ' it says so', /Nobody helps here yet/.test(await p.locator('.fits').innerText()))
    await p.close()
  })
  for (const as of ['list', 'board']) for (const wide of [480, 860, 1440]) jobs.push(async () => {
    const at = `${as} ${wide}:`, p = await page(`as=${as}&wide=${wide}`), press = async sel => { await p.locator(sel).first().click({ timeout: 4000 }).catch(async e => { await shot(p, 'x-stuck'); throw at + ' ' + sel + ' ' + e }); await p.waitForTimeout(240) }, column = async id => as === 'board' && wide === 480 && press(`.queue [data-id=${id}]`)
    holds(at + ' 57: 3 work, 1 asks, 2 wait, 2 failed, 1 stopped, 48 done', await p.evaluate(() => JSON.stringify(['work', 'asks', 'wait', 'fail', 'stop', 'done'].map(st => all.helpers.filter(it => it.st === st).length)) === '[3,1,2,2,1,48]' && all.batches.length === 6))
    await press('.into[data-do=open]'); holds(at + ' a helper opens', await p.locator('.its').count() === 1); await whole(p, at + ' beside its talk'); await shot(p, `x-${as}-${wide}-open`)
    await press('[data-do=shut]'); holds(at + ' and shuts', await p.locator('.its').count() === 0)
    await column('needs'); await press('.fits [data-do=yes]'); holds(at + ' yes is heard', await n(p, 'asks') === 0 && await n(p, 'work') === 4)
    await column('needs'); await press('.fits [data-do=without]'); holds(at + ' one goes on without it', await n(p, 'aside') === 1)
    await column('needs'); await press('.fits [data-do=again]'); holds(at + ' one starts again', await n(p, 'fail') === 0 && await n(p, 'work') === 5)
    await column('work'); await press('.fits :is(.card, .ticket) .stop'); holds(at + ' one stops', await n(p, 'stop') === 2)
    await press('[data-do=finish]'); holds(at + ' one finishes', await n(p, 'done') === 49); await whole(p, at + ' later'); await shot(p, `x-${as}-${wide}-later`)
    if (as === 'list') {
      await press('[data-do=fold][data-id=b5]'); holds(at + ' an older batch opens', await p.locator('.past.open .line').count() === 9); await whole(p, at + ' open'); await shot(p, `x-${as}-${wide}-folds`)
      await press('.past [data-do=away]'); holds(at + ' it is put away', await p.locator('[data-b=b5]').count() === 0); await press('[data-do=back]'); holds(at + ' and comes back', await p.locator('[data-b=b5]').count() === 1)
    } else { await column('done'); await press('[data-do=whole]'); holds(at + ' all that are over are there', await p.locator('.is-done [data-k]').count() === 52 - 0 || await p.locator('.is-done [data-k]').count() === await p.evaluate(() => all.helpers.filter(over).length)); await whole(p, at + ' all'); await shot(p, `x-${as}-${wide}-all`) }
    await column('work'); await press('.fits [data-do=stopAll]'); holds(at + ' all stop', await p.evaluate(() => !all.helpers.some(goes))); await whole(p, at + ' stopped')
    await p.close()
  })
  // The switch: everybody sets out from where they stood, and comes to where the page has them. Half way they are between.
  for (const wide of [480, 860, 1440]) for (const [from, to] of [['list', 'board'], ['board', 'list']]) jobs.push(async () => {
    const at = `${from} to ${to} ${wide}:`, p = await page(`as=${from}&wide=${wide}`), rects = sel => p.evaluate(sel => Object.fromEntries([...document.querySelectorAll(sel)].map(it => { const r = it.getBoundingClientRect(); return [it.dataset.k || it.dataset.f, [r.left, r.top]] })), sel)
    const a = await rects('.fits [data-k]'); await p.locator('[data-slow]').click(); await p.locator(`.shows-as [data-id=${to}]`).click()
    const t0 = await rects('.fly [data-f]'); await p.waitForTimeout(250); await shot(p, `x-${from}-to-${to}-${wide}`)
    const z = await rects('.fits:not(.fly *) [data-k]'), both = Object.keys(t0).filter(k => a[k] && z[k])
    holds(at + ` ${both.length} are on their way`, both.length >= (wide === 480 ? 1 : 6))
    const far = both.filter(k => Math.hypot(z[k][0] - a[k][0], z[k][1] - a[k][1]) > 30); holds(at + ' they set out from where they stood', far.every(k => Math.hypot(t0[k][0] - a[k][0], t0[k][1] - a[k][1]) < Math.hypot(z[k][0] - a[k][0], z[k][1] - a[k][1]) * .55))
    await p.waitForTimeout(1700); holds(at + ' and all of it is over', await p.evaluate(() => !document.querySelector('.fly') && ![...document.querySelectorAll('.fits [data-k]')].some(it => it.style.visibility)))
    await p.close()
  })
  for (const as of ['list', 'board']) jobs.push(async () => { const p = await page(`as=${as}&wide=860`); await p.locator('[data-slow]').click(); await p.locator('[data-do=finish]').click(); await p.waitForTimeout(250); holds(as + ' one that finishes glides', await p.locator('.fly [data-f=b64]').count() > 0); await shot(p, `x-${as}-finishes`); await p.locator('[data-do=yes]').first().click({ force: true }); await p.waitForTimeout(1900); holds(as + ' also when pressed on the way', await p.evaluate(() => !document.querySelector('.fly') && all.helpers.every(it => it.st !== 'asks'))); await p.close() })
  jobs.push(async () => { const p = await page('as=list&wide=1440', { width: 1100, height: 800 }); holds('it fits a smaller window', await p.evaluate(() => document.documentElement.scrollWidth <= innerWidth)); if (out) await p.screenshot({ path: out + '/x-small.png' }); await p.close() })
  jobs.push(async () => { const p = await b.newPage({ reducedMotion: 'reduce', viewport: { width: 1600, height: 1040 } }); await p.goto(url + '#as=list&wide=860'); await p.locator('.shows-as [data-id=board]').click(); holds('with less motion nothing moves', await p.locator('.fly').count() === 0); await p.close() })
  // Words at least 4.5 to 1, signs 3 to 1, on the ground that they lie on.
  for (const look of ['night', 'black', 'dusk']) for (const as of ['list', 'board']) jobs.push(async () => {
    const p = await page(`as=${as}&wide=1440&look=${look}`)
    const low = await p.evaluate(() => {
      const c = document.createElement('canvas').getContext('2d', { willReadFrequently: true }), on = (stack) => { c.clearRect(0, 0, 1, 1); stack.forEach(it => { c.fillStyle = it; c.fillRect(0, 0, 1, 1) }); return [...c.getImageData(0, 0, 1, 1).data].slice(0, 3) }
      const light = rgb => rgb.map(v => (v /= 255) <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4).reduce((s, v, i) => s + v * [.2126, .7152, .0722][i], 0)
      const res = []
      for (const it of document.querySelectorAll('.fits *, .shows-as *')) {
        const sign = it.matches('.sign > svg:not(.drawn), .model svg, .where svg, .stop svg, .shows-as svg, .turns svg'), words = [...it.childNodes].some(n => n.nodeType === 3 && n.data.trim())
        if (!sign && !words || it.closest('.rests') || it.matches('.shines')) continue
        const stack = []; for (let up = it; up; up = up.parentElement) { const g = up.parentElement?.querySelector(':scope > .ground, :scope > .plate'); stack.unshift(getComputedStyle(up).backgroundColor); if (g && !up.matches('.ground, .plate') && (g.matches('.ground') || up.matches('.on'))) stack.unshift(getComputedStyle(g).backgroundColor) }
        const a = light(on(stack)), z = light(on([...stack, getComputedStyle(it).color])), is = (Math.max(a, z) + .05) / (Math.min(a, z) + .05)
        if (is < (sign ? 3 : 4.5)) res.push(`${it.className.baseVal ?? it.className} ${it.textContent.slice(0, 20)} ${is.toFixed(2)}`)
      }
      return [...new Set(res)]
    })
    holds(`${look} ${as}: all of it can be read: ${low.slice(0, 4)}`, !low.length); await p.close()
  })
  await Promise.all([1, 2, 3, 4].map(async () => { while (jobs.length) await jobs.shift()().catch(e => holds(String(e).split('\n').slice(0, 9).join(' '), false)) }))
  await b.close(); console.log(`${good} hold, ${bad} do not`); process.exitCode = bad ? 1 : 0
})()
