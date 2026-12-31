// PLAYWRIGHT=<folder> BROWSER=<program> node check.cjs [black|ultra|night|dusk|press] : one part, or all. Contrast on the finished dots, then a press on everything.
const { chromium } = require(process.env.PLAYWRIGHT || 'playwright'), path = require('path'), zlib = require('zlib')
const lin = v => (v /= 255) <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4, lum = (r, g, b) => .2126 * lin(r) + .7152 * lin(g) + .0722 * lin(b)
const ratio = (a, b) => (Math.max(a, b) + .05) / (Math.min(a, b) + .05)
// a png as the browser writes it: 8 bits, no interlace
const png = b => { let p = 8, w, h, n, d = []; while (p < b.length) { const l = b.readUInt32BE(p), t = b.toString('latin1', p + 4, p + 8), c = b.subarray(p + 8, p + 8 + l); if (t === 'IHDR') { w = c.readUInt32BE(0); h = c.readUInt32BE(4); n = c[9] === 6 ? 4 : 3 } if (t === 'IDAT') d.push(c); p += l + 12 }
  const r = zlib.inflateSync(Buffer.concat(d)), s = w * n, o = Buffer.alloc(s * h); for (let y = 0; y < h; y++) { const f = r[y * (s + 1)]; for (let x = 0; x < s; x++) { const a = x >= n ? o[y * s + x - n] : 0, u = y ? o[(y - 1) * s + x] : 0, c = x >= n && y ? o[(y - 1) * s + x - n] : 0, q = a + u - c, pa = Math.abs(q - a), pb = Math.abs(q - u), pc = Math.abs(q - c)
    o[y * s + x] = r[y * (s + 1) + 1 + x] + [0, a, u, (a + u) >> 1, pa <= pb && pa <= pc ? a : pb <= pc ? u : c][f] } } return { w, h, n, o } }
const only = process.argv[2], PLACES = ['first', 'setup', 'settings', 'connections', 'library', 'invites']; let bad = 0; const say = (ok, t) => { console.log(ok ? 'ok  ' : 'BAD ', t); if (!ok) bad++ }
;(async () => {
  const b = await chromium.launch({ executablePath: process.env.BROWSER, args: ['--use-angle=metal', '--enable-gpu', '--ignore-gpu-blocklist'] }), p = await b.newPage({ viewport: { width: 1480, height: 1000 }, deviceScaleFactor: 2 })
  p.on('pageerror', e => say(false, 'error on the page: ' + e))
  const go = async ask => { await p.goto('about:blank'); await p.goto('file://' + path.join(__dirname, '../final.html') + '#' + new URLSearchParams(ask)); await p.waitForSelector('.nova, .table'); await p.waitForTimeout(150) }
  for (const look of ['black', 'ultra', 'night', 'dusk'].filter(l => !only || only === l)) {
    const words = { r: 99, n: 0 }, signs = { share: 1, n: 0 }
    for (const how of ['reduced', 'under']) for (const [show, wide, of] of [['classes', 1440], ...['first', 'setup', 'settings', 'connections', 'library'].flatMap(s => [480, 860, 1440].map(w => [s, w])), ...['files', 'routines', 'passwords', 'computers'].flatMap(o => [480, 1440].map(w => ['invites', w, o]))]) {
      if (how === 'under' && !['classes', 'setup', 'invites'].includes(show)) continue
      await go({ show, wide, look, how, bare: 1, ...(of ? { of } : {}) })
      const at = `${show} ${of || ''} ${wide} ${how === 'under' ? 'under the pointer' : 'at rest'}`, full = show === 'classes'
      // The signs, painted in a colour that no ribbon has: then the dots just outside them, with their shadow, are known
      const S = await p.evaluate(() => { document.head.insertAdjacentHTML('beforeend', '<style id="k">.floats svg, .ground-of > svg, .floats svg *, .ground-of > svg * { color: #0f0 !important } .floats svg [fill="#f5f5f5"], .ground-of svg [fill="#f5f5f5"] { fill: #0f0 !important }</style>'); return [...document.querySelectorAll('.floats svg, .ground-of > svg')].map(e => { const q = e.getBoundingClientRect(); return { x: q.x + scrollX, y: q.y + scrollY, w: q.width, h: q.height } }) })
      const im = png(await p.screenshot({ fullPage: full })), dot = (x, y) => (y * im.w + x) * im.n, green = k => im.o[k + 1] - Math.max(im.o[k], im.o[k + 2])
      for (const s of S) { let low = 0, all = 0; const x0 = Math.floor(s.x * 2) - 6, y0 = Math.floor(s.y * 2) - 6, W = Math.ceil(s.w * 2) + 12, H = Math.ceil(s.h * 2) + 12, is = (x, y) => x >= 0 && y >= 0 && x < im.w && y < im.h && green(dot(x, y)) > 200
        for (let y = y0; y < y0 + H; y++) for (let x = x0; x < x0 + W; x++) { if (x < 3 || y < 3 || x >= im.w - 3 || y >= im.h - 3 || is(x, y)) continue; let near = false, soft = false; for (let j = -3; j <= 3; j++) for (let i = -3; i <= 3; i++) if (is(x + i, y + j)) Math.max(Math.abs(i), Math.abs(j)) < 3 ? soft = true : near = true
          if (near && !soft) { const k = dot(x, y); all++; if (ratio(.91, lum(im.o[k], im.o[k + 1], im.o[k + 2])) < 3) low++ } }
        if (all) { signs.n++; if (process.env.EACH && 1 - low / all < .9) console.log('     ', at, S.indexOf(s) + 1, (100 - low / all * 100).toFixed(0) + '%'); if (1 - low / all < signs.share) Object.assign(signs, { share: 1 - low / all, at: `${at}, sign ${S.indexOf(s) + 1}` }) } }
      const its = await p.evaluate(() => { const out = []; for (const e of document.querySelectorAll('.head h1, .head p, .card .words b, .card .words > span, .invites h2, .invites p, .first h1')) { const g = document.createRange(); g.selectNodeContents(e); const q = g.getBoundingClientRect(), c = getComputedStyle(e).color.match(/[\d.]+/g).map(Number); if (q.width) out.push({ x: q.x + scrollX, y: q.y + scrollY, w: q.width, h: q.height, c, t: e.textContent.trim() }) }
        document.head.insertAdjacentHTML('beforeend', '<style>.on-it > *, .on-it > div > *, .card .words *, .first h1 { visibility: hidden !important }</style>'); return out })
      const no = png(await p.screenshot({ fullPage: full }))
      for (const it of its) { const l = lum(...it.c); words.n++; for (let y = Math.max(0, Math.floor(it.y * 2)); y < Math.min(no.h, (it.y + it.h) * 2); y++) for (let x = Math.max(0, Math.floor(it.x * 2)); x < Math.min(no.w, (it.x + it.w) * 2); x++) { const k = (y * no.w + x) * no.n, r = ratio(l, lum(no.o[k], no.o[k + 1], no.o[k + 2])); if (r < words.r) Object.assign(words, { r, at: `"${it.t}" ${at}` }) } }
    }
    say(words.r >= 4.5, `${look}: lowest contrast of ${words.n} words ${words.r.toFixed(2)} to 1, at ${words.at}`)
    say(signs.share >= .8, `${look}: of ${signs.n} floating signs the least clear one stands out 3 to 1 or more along ${(signs.share * 100).toFixed(0)}% of its edge, at ${signs.at}`)
  }
  if (!only || only === 'press') {
    await go({}); say(await p.locator('.member').count() === 12 && await p.locator('.member canvas').count() === 48, 'the table has 12 members in four sizes')
    for (const look of ['ultra', 'night', 'dusk', 'black']) { await p.click(`[data-set=look][data-to=${look}]`); say(await p.locator(`[data-set=look][data-to=${look}]`).getAttribute('aria-pressed') === 'true', `look ${look}`) }
    for (const s of PLACES) { await p.click(`[data-set=show][data-to=${s}]`); for (const wide of [480, 860, 1440]) { await p.click(`[data-set=wide][data-to="${wide}"]`); const over = await p.evaluate(() => [...document.querySelectorAll('.pane, .of-set, .set-up, .tiles, .head, .page, .invites')].filter(e => e.scrollWidth > e.clientWidth + 1).map(e => e.className)), many = await p.locator('.nova canvas').count(); say(!over.length && many === 1, `${s} ${wide}: fits, one ribbon${over.length ? ', wider: ' + over : ''}${many !== 1 ? ', but ' + many : ''}`) } }
    for (const of of ['files', 'passwords', 'computers', 'routines']) { await p.click(`[data-set=of][data-to=${of}]`); say(await p.locator('.invites canvas').getAttribute('data-member') === of, `the inviting card of ${of}`) }
    await p.click('[data-set=show][data-to=setup]'); for (const k of [0, 1, 2, 3]) { await p.click(`[data-at="${k}"]`); say(await p.locator('.tile.card').getAttribute('data-at') === String(k) && await p.locator('.tile canvas').count() === 1, `set up: card ${k + 1} has the only ribbon`) }
    await p.locator('[data-at="0"]').focus(); await p.keyboard.press('Tab'); await p.keyboard.press('Enter'); say(await p.evaluate(() => document.activeElement?.dataset?.at) === '1' && await p.locator('[data-at="1"]').getAttribute('aria-pressed') === 'true', 'keys alone: Tab and Enter choose a card, and the place stays')
    await go({}); const seen = m => p.locator(`[data-of=${m}] .card canvas`).evaluate(c => { let s = 0; for (const v of c.getContext('2d').getImageData(0, 0, c.width, c.height).data) s = (s * 31 + v) >>> 0; return s })
    for (const m of ['looks', 'skills', 'web', 'memory']) { await p.mouse.move(5, 300); await p.waitForTimeout(600); const rest = await seen(m); await p.locator(`[data-of=${m}] .card`).hover(); await p.waitForTimeout(600); const turned = await seen(m); await p.mouse.move(5, 300); await p.waitForTimeout(600); say(rest !== turned && rest === await seen(m), `${m}: under the pointer it turns, and it comes back to the very same dots`) }
    const rest = await seen('web'); await p.emulateMedia({ reducedMotion: 'reduce' }); await p.locator('[data-of=web] .card').hover(); await p.waitForTimeout(600); say(rest === await seen('web'), 'the system asks for less motion: it stands still')
    await p.emulateMedia({ reducedMotion: 'no-preference' }); await p.click('[data-set=how][data-to=reduced]'); await p.locator('[data-of=web] .card').hover(); await p.waitForTimeout(600); say(rest === await seen('web'), 'the switch Less motion: it stands still')
    await go({}); await p.click('[data-set=show][data-to=first]'); await p.waitForTimeout(900); say(await p.locator('.comes').evaluate(c => c.getAnimations().every(a => a.playState === 'finished') && getComputedStyle(c).maskPosition.startsWith('0%')), 'a head is uncovered once and ends whole')
    const t = await p.content(); say(!/[\u2014\u2013\u00b7]/.test(t.replace(/<script[\s\S]*?<\/script>/g, '')), 'no long dash and no middle dot on the page')
  }
  await b.close(); console.log(bad ? `${bad} bad` : 'all good'); process.exitCode = bad ? 1 : 0
})()
