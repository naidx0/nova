// PLAYWRIGHT=<folder of playwright> node check.cjs [1 how it stands | 2 what happens] : presses everything in ../final.html and says what does not hold. Ends with 1 when something does not.
const fs = require('fs'), path = require('path'), { chromium } = require(process.env.PLAYWRIGHT)
const file = path.join(__dirname, '../final.html'), part = process.argv[2]
// Without the graphics card letters come through a blur at two dots for each point, so it draws here as it does for a person.
const GPU = process.platform === 'darwin' ? ['--use-angle=metal', '--enable-gpu'] : ['--enable-gpu']
let held = 0; const bad = [], errors = [], asked = []
const holds = (is, what) => { if (is) held++; else { bad.push(what); console.log('NOT  ' + what) } }

/* What is asked of a list, in the page. Each gives back what is wrong. */
const looksAt = () => {
  const R = it => it.getBoundingClientRect(), of1 = lines => document.querySelector(`.panel[data-lines="${lines}"]`)
  window.wrongIn = lines => {
    const p = of1(lines), box = p.querySelector('.list'), out = [], L = LISTS[lines], z = zoomed(), left = R(p.querySelector('.left')).left
    const ids = [...box.querySelectorAll('.what')].map(it => it.dataset.id), more = box.querySelector('[data-do=more] span')?.textContent.match(/Show (\d+) more/)?.[1] || 0
    if (new Set(ids).size !== ids.length) out.push('one is there twice')
    if (!L.shut.size && ids.length + +more !== W.all.length) out.push(`${ids.length} and ${more} more are not ${W.all.length}`)
    if (!L.over) for (const key of Object.keys(GROUPS)) { const its = ids.map(of).filter(it => it && it.group === key && !it.pinned); its.forEach((it, i) => { if (i && its[i - 1].made < it.made) out.push(`${it.id} is newer and stands lower`) }) }
    if (p.querySelector('.answers, .act') || /\b(Yes|No)\b/.test([...p.querySelectorAll('button')].map(it => it.textContent).join(' '))) out.push('an answer in the list')
    if (box.scrollWidth > box.clientWidth + 1) out.push('wider than the list')
    let last = -1e9
    for (const line of box.querySelectorAll('.line')) { const r = R(line); if (r.top < last - .6) out.push(`${line.textContent.slice(0, 24)} lies over the one before`); last = r.bottom }
    for (const s of p.querySelectorAll('.session')) {
      const r = R(s), id = s.querySelector('.what').dataset.id, it = of(id), high = Math.round(r.height / z)
      const right = lines === 1 ? [36] : lines === 3 ? [76] : it.st === 'asks' ? [58, 75] : ['wrong', 'new', 'waits'].includes(it.st) || works(it) ? [58] : [36]
      if (!L.over && !right.includes(high)) out.push(`${id} is ${high} high`)
      for (const part of s.querySelectorAll('.first, .works-in')) {
        const its = [...part.children].filter(it => R(it).width), rs = its.map(R)
        if (rs.length && Math.abs((rs[0].left - left) / z - 36) > (its[0].classList.contains('far') ? 1.6 : .6)) out.push(`${id}: words begin at ${((rs[0].left - left) / z).toFixed(1)}`)
        rs.forEach((a, i) => { if (a.right > r.right + .5 || a.bottom > r.bottom + .5) out.push(`${id}: ${its[i].className} goes out of the row`); if (i && a.left < rs[i - 1].right - 2.6) out.push(`${id}: ${its[i].className} lies over ${its[i - 1].className}`) })
        const end = part.querySelector('.end'); if (end && end.scrollWidth > end.clientWidth + 1) out.push(`${id}: ${end.textContent} is cut`)
      }
      if (R(s.querySelector('.name')).width < 56 * z) out.push(`${id}: hardly any name is left`)
      if (isAway(it) !== !!s.querySelector('.gone-is')) out.push(`${id}: the sign of who is away`)
      const moon = s.querySelector('.gone-is'); if (moon) { const m = R(moon); if (!m.width || m.right > r.right) out.push(`${id}: that sign is not seen`) }
      const light = LIGHT(it).split(' ')[0]; if (!s.classList.contains(light)) out.push(`${id}: ${light}`)
      if (it.st !== 'settled' && Math.abs((R(s.querySelector('.stands')).left - left) / z - 15) > .6) out.push(`${id}: its sign is not in the column`)
    }
    return out
  }
  window.placesOf = lines => Object.fromEntries([...of1(lines).querySelectorAll('.list > [data-k]')].map(it => [it.dataset.k, Math.round((R(it).top - R(of1(lines)).top) * 10) / 10 + '/' + it.offsetHeight]))
  // A colour as it is on the screen, over what lies behind it.
  const rgb = it => { const c = document.createElement('canvas').getContext('2d', { willReadFrequently: true }); c.fillStyle = it; c.fillRect(0, 0, 1, 1); return [...c.getImageData(0, 0, 1, 1).data] }
  const lum = c => { const [r, g, b] = c.map(v => (v /= 255) <= .03928 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4); return .2126 * r + .7152 * g + .0722 * b }
  window.pale = () => {
    const out = new Set(), ground = it => { for (; it; it = it.parentElement) { const c = rgb(getComputedStyle(it).backgroundColor); if (c[3] > 250) return c } return [0, 0, 0] }
    for (const it of document.querySelectorAll('.panel :is(.name, .end, .fades, .far-name, .how, .count, .wants, .asks-whole, .stands)')) {
      if (it.closest('.busy') && it.classList.contains('name')) continue
      const ink = it.classList.contains('stands') && it.querySelector('.idle') || it, a = lum(rgb(getComputedStyle(ink).color)), b = lum(ground(it)), k = (Math.max(a, b) + .05) / (Math.min(a, b) + .05), least = it.classList.contains('stands') ? 3 : 4.5
      if (k < least) out.add(`${it.className} ${k.toFixed(2)}`)
    }
    return [...out]
  }
}

;(async () => {
  for (const f of [file]) { const text = fs.readFileSync(f, 'utf8'); holds(!/[\u00b7\u2013\u2014]/.test(text), 'no long dash and no middle dot'); holds(!/\bcursor\b/i.test(text.replace(/cursor\s*:/g, '')), 'a word that has to stay out'); holds(!/chr.me|saf.ri|\/Us[e]rs\//i.test(text.replace(/-chrome/g, '')), 'a maker or a folder that has to stay out') }
  const own = fs.readFileSync(path.join(__dirname, 'list.css'), 'utf8'), text = fs.readFileSync(file, 'utf8')
  holds(!/#[0-9a-f]{3,8}\b|rgba?\(|oklch\(|hsl\(/i.test(own.replace(/#000\b/g, '')), 'list.css has a colour of its own')
  holds(!/at-end|sticks|ALSO/.test(text), 'what is not decided is in final.html')
  const names = new Set([...text.matchAll(/(--[a-z0-9-]+)\s*:/g)].map(it => it[1])); [...own.matchAll(/var\((--[a-z0-9-]+)[,)]/g)].forEach(it => holds(names.has(it[1]), `${it[1]} is not a name of tokens.css`))

  const b = await chromium.launch({ args: GPU }), p = await b.newPage({ viewport: { width: 1500, height: 1010 } })
  p.on('pageerror', e => { errors.push(e.message); console.log('ERR ' + e.stack) }); p.on('request', r => { if (!/^(file|data|about|blob):/.test(r.url())) asked.push(r.url()) })
  const go = async h => { await p.mouse.move(2, 2); await p.goto('about:blank'); await p.goto('file://' + file + '#' + h); await p.evaluate(() => document.fonts.ready); await p.evaluate(looksAt) }
  // What is on its way arrives first. What never does is found.
  const wrong = async lines => { await p.waitForFunction(() => !document.querySelector('.flies, .ghost, .moves'), null, { timeout: 1000 }).catch(() => {}); return p.evaluate(n => wrongIn(n), lines) }, fine = async (lines, what) => { const it = await wrong(lines); holds(!it.length, `${what}: ${it.slice(0, 4).join('; ')}`) }
  const places = lines => p.evaluate(n => placesOf(n), lines), wait = ms => p.waitForTimeout(ms), next = async () => { const says = await p.evaluate(() => STEPS[step].says); await p.evaluate(() => goesOn()); await wait(200); return says }
  const about = () => p.evaluate(() => { const it = document.querySelector('.about:not(.goes)'); if (!it) return null; const r = it.getBoundingClientRect(); return { of: it.dataset.of, says: it.innerText, left: r.left, right: r.right, top: r.top, bottom: r.bottom, cut: [...it.querySelectorAll('.about-asks, .about-name')].some(it => it.scrollHeight > it.clientHeight + 1) } })

  /* The checks find what is planted. */
  await go('show=three&many=25&bare&still')
  const planted = await p.evaluate(() => {
    const box = document.querySelector('.panel[data-lines="2"] .list'), out = {}, says = what => wrongIn(2).some(it => it.includes(what))
    const twin = box.querySelector('[data-k=till]').cloneNode(true); box.append(twin); out.twice = says('there twice'); twin.remove()
    const it = box.querySelector('[data-k=prices]'); it.style.marginTop = '-20px'; out.over = says('lies over the one before'); it.style.marginTop = ''
    const yes = document.createElement('button'); yes.textContent = 'Yes'; box.append(yes); out.answer = says('an answer'); yes.remove()
    const s = it.querySelector('.session'); s.style.minHeight = '70px'; out.high = says('70 high'); s.style.minHeight = ''
    const first = box.querySelector('[data-k=till]'), stood = first.nextElementSibling; box.append(first); out.order = says('newer and stands lower'); stood.before(first)
    const end = it.querySelector('.end'); end.style.color = '#333'; out.pale = pale().length === 1; end.style.color = ''
    return { ...out, clean: !wrongIn(2).length && !pale().length }
  })
  Object.entries(planted).forEach(([k, is]) => holds(is, 'the check itself: ' + k))

  if (part !== '2') {
    /* How it stands: every number, every width, one, two and three lines, with Settled open and with what is behind "more". */
    for (const many of [0, 1, 8, 25, 60]) for (const wide of [240, 280, 340]) {
      await go(`show=three&many=${many}&list=${wide}&bare&still`)
      for (const lines of [1, 2, 3]) {
        const what = `${lines} lines, ${many} sessions, ${wide} wide`; await fine(lines, what)
        await p.evaluate(n => { const q = document.querySelector(`.panel[data-lines="${n}"]`); q.querySelector('.settled .head').click(); q.querySelector('[data-do="rest-all"]')?.click(); q.querySelector('[data-do=more]')?.click() }, lines); await fine(lines, what + ', all open')
      }
    }
    for (const look of ['night', 'black', 'dusk']) for (const away of [false, true]) { await go(`show=three&many=60&look=${look}&bare&still`); if (away) await p.evaluate(() => { W.away.cellar = now() - 3 * MIN; all(false) }); const it = await p.evaluate(() => pale()); holds(!it.length, `${look}: ${it.slice(0, 4).join('; ')}`); for (const n of [1, 2, 3]) await fine(n, `${n} lines, ${look}, away ${away}`) }
    /* The window, in every width: the card is beside the list, whole, and never in the way. */
    for (const width of [480, 860, 1440]) for (const wide of [240, 280, 340]) for (const lines of [1, 2, 3]) {
      await p.setViewportSize({ width: Math.max(700, width + 60), height: 960 }); await go(`show=window&lines=${lines}&window=${width}&list=${wide}&many=25&bare&still`); await fine(lines, `${lines} lines in ${width}`)
      for (const id of ['refund', 'form', 'hours', 'photos']) {
        const row = `.list [data-k=${id}] .what`; await p.locator(row).scrollIntoViewIfNeeded(); await p.mouse.move(2, 2); await p.hover(row, { position: { x: 60, y: 14 } }); await wait(340)
        const it = await about(), box = await p.evaluate(() => { const a = document.querySelector('.left').getBoundingClientRect(), w = document.querySelector('.whole').getBoundingClientRect(); return { list: a.right, right: w.right, bottom: w.bottom } })
        if (width === 480 && 480 - wide - 20 < 180) { holds(!it, `no room, and a card at ${wide} in 480`); continue }
        holds(it?.of === id && it.left >= box.list && it.right <= box.right && it.bottom <= box.bottom && !it.cut, `the card of ${id}, ${lines} lines, ${wide} in ${width}: ${JSON.stringify(it)}`)
      }
    }
  }
  if (part !== '1') {
    /* What lies over the talk: white words behind it change its ground by a few steps of 255 and are no shape in it. Looked at in
       the picture, at two dots for each point. And the same without a blur has to be found. */
    const q = await b.newPage({ viewport: { width: 1500, height: 960 }, deviceScaleFactor: 2 }), dots = async clip => { const it = (await q.screenshot({ clip })).toString('base64'); return q.evaluate(async it => { const i = new Image(); i.src = 'data:image/png;base64,' + it; await i.decode(); const c = document.createElement('canvas'); c.width = i.width; c.height = i.height; const x = c.getContext('2d'); x.drawImage(i, 0, 0); const d = x.getImageData(0, 0, i.width, i.height).data; return [...d.filter((_, n) => n % 4 === 1)] }, it) }
    const ground = async (what, blurs) => {
      const clip = await q.evaluate(([what, blurs]) => { const it = document.querySelector(what), r = it.getBoundingClientRect(); document.getElementById('bare')?.remove(); const s = document.createElement('style'); s.id = 'bare'; s.textContent = `${what} > * { visibility: hidden !important } .pane > *, .dock-place { visibility: hidden } .pane > #white { visibility: visible } ${blurs ? '' : `${what} { backdrop-filter: none !important }`}`; document.head.append(s); return { x: r.x + 16, y: r.y + 16, width: Math.min(r.width - 32, 260), height: Math.min(r.height - 32, 160) } }, [what, blurs])
      await wait(60); const plain = await dots(clip)
      await q.evaluate(() => { const it = document.createElement('div'); it.id = 'white'; it.style.cssText = 'position:absolute;inset:0;overflow:hidden;color:#fff;font:400 14.5px/22px Geist'; it.textContent = 'White words that lie behind it. '.repeat(900); document.querySelector('.pane').append(it) })
      await wait(120); const now = await dots(clip); await q.evaluate(() => document.getElementById('white').remove())
      let most = 0, low = 255, high = 0; now.forEach((it, n) => { most = Math.max(most, Math.abs(it - plain[n])); low = Math.min(low, it); high = Math.max(high, it) }); return { most, apart: high - low }
    }
    for (const look of ['night', 'black', 'dusk']) for (const [width, what] of [[1440, '.about'], [480, '.about'], [480, '.left.over']]) {
      await q.goto('about:blank'); await q.goto(`file://${file}#show=window&lines=1&many=25&window=${width}&look=${look}&bare&still`); await q.evaluate(() => document.fonts.ready); await q.mouse.move(2, 2)
      if (what === '.about') { await q.hover('.list [data-k=refund] .what', { position: { x: 60, y: 14 } }); await wait(380) }
      const is = await ground(what, true), open = await ground(what, false); console.log(`ground of ${what} in ${width}, ${look}: ${is.most} steps from the one without words, ${is.apart} apart in itself. Without the blur: ${open.most}, ${open.apart}`)
      // No shape in it: 6, as `a_busy_talk_is_no_shape_behind_the_box` of Nova. All of it a little lighter: 8.
      holds(is.most <= 8 && is.apart <= 6, `words come through ${what} in ${width}, ${look}: ${JSON.stringify(is)}`); holds(open.apart > 20, 'the check itself: no blur is found')
    }
    await q.close()
    await p.setViewportSize({ width: 1500, height: 1010 })
    /* One session through its life. All others keep their order, and in one and three lines every height too. */
    for (const many of [0, 1, 25]) {
      await go(`show=three&many=${many}&bare`); const order = n => p.evaluate(n => LISTS[n].order.filter(it => it !== 'cards'), n), was = [0, await order(1), await order(2), await order(3)]
      for (let i = 0; i < 9; i++) { const says = await next(); for (const n of [1, 2, 3]) { await fine(n, `${says}, ${n} lines, ${many} sessions`); holds(String(await order(n)) === String(was[n]), `${says}: the others keep their order`); holds(await p.evaluate(n => LISTS[n].order.find(it => of(it) && !of(it).pinned) === 'cards', n), `${says}: it stays on top`) } }
      await next(); await wait(120); holds(await p.evaluate(() => W.settled[0].id === 'cards' && !document.querySelector('.list [data-k=cards]') && !document.querySelector('.flies, .ghost, .moves')), 'settled, and nothing is left over')
    }
    /* The pointer in the list: whatever comes, no other row moves by one point and none changes its height. When it goes, all is right. */
    for (const n of [1, 2, 3]) {
      await go(`show=three&many=25&bare`); await next(); await p.hover(`.panel[data-lines="${n}"] [data-k=letter] .what`); const was = await places(n); let nth = 0; const was0 = await p.evaluate(n => { const r = document.querySelector(`.panel[data-lines="${n}"] [data-k=letter]`).getBoundingClientRect(); return r.top + r.height / 2 }, n)
      const same = async what => { await p.mouse.move(70 + (n - 1) * 312 + nth++ % 2, was0); await wait(200); const is = await places(n), off = Object.keys(was).filter(k => is[k] !== was[k]); holds(!off.length, `${n} lines, ${what}, under the pointer: ${off.slice(0, 3).map(k => `${k} ${was[k]} ${is[k]}`)}`) }
      for (let i = 0; i < 8; i++) await same(await next())
      await p.evaluate(() => { Object.assign(of('prices'), { st: 'asks', says: 'Two prices end in 95 and all others in 90. May I make all of them end in 90?' }); Object.assign(of('till'), { st: 'rests' }); Object.assign(of('labels'), { st: 'asks', says: 'Print all of them now, or only the first sheet to look at it?' }); all(true) }); await same('three change at once')
      await p.evaluate(() => { W.away.cellar = now(); all(true) }); await same('a computer goes away')
      await p.evaluate(() => { W.all.unshift({ ...of('letter'), id: 'fresh', name: 'Begun elsewhere', front: false, made: 2e6 }); all(true) }); await same('a new one comes')
      if (n === 2) { await wait(2300); await fine(n, 'the pointer lies still for 2 s') }
      await p.mouse.move(2, 2); await wait(260); await fine(n, `${n} lines, the pointer has gone`); holds(await p.evaluate(n => LISTS[n].order.find(it => of(it) && !of(it).pinned) === 'fresh', n), 'then the new one is on top')
    }
    /* Under the pointer: the buttons cover nothing that is still seen, and beside the name nothing goes. */
    for (const n of [1, 2, 3]) for (const wide of [240, 280]) for (const id of ['form', 'refund', 'photos', 'stock', 'supplier']) {
      await go(`show=window&lines=${n}&many=25&list=${wide}&bare&still`); await p.hover(`.list [data-k=${id}] .what`, { position: { x: 60, y: 16 } }); await wait(20)
      const out = await p.evaluate(id => { const s = document.querySelector(`.list [data-k=${id}] .session`), R = it => it.getBoundingClientRect(), c = [...s.querySelectorAll('.can .ico')].map(R), left = Math.min(...c.map(r => r.left)), top = Math.min(...c.map(r => r.top)), end = Math.max(...c.map(r => r.bottom)), out = []
        for (const it of s.querySelectorAll('.works-in > *, .asks-whole')) { const r = R(it); if (getComputedStyle(it).opacity !== '1' || getComputedStyle(it.parentNode).maskImage !== 'none') out.push(it.className + ' goes'); if (r.right > left && r.bottom > top + 1 && r.top < end - 1) out.push(it.className + ' lies under a button') }
        for (const it of s.querySelectorAll('.first > :is(.crew, .unsent)')) if (getComputedStyle(it).opacity !== '0') out.push(it.className + ' is cut'); const m = s.querySelector('.moon'); if (m && R(m).left < Math.max(...c.map(r => r.right))) out.push('the sign of who is away'); return out }, id)
      holds(!out.length, `${n} lines, ${wide} wide, the pointer on ${id}: ${out.join('; ')}`)
    }
    /* The times of the card. */
    await go('show=window&lines=1&many=25&bare'); const row = id => `.list [data-k=${id}] .what`
    await p.hover(row('letter')); await wait(200); holds(!await about(), 'no card after 200 ms'); await wait(180); holds((await about())?.of === 'letter', 'a card after 300 ms')
    await p.hover(row('prices')); await wait(40); holds((await about())?.of === 'prices', 'at the next row it is there at once')
    const c = await about(); await p.mouse.move(c.left + 60, c.top + 20, { steps: 4 }); await wait(120); holds(!await about(), 'on the way to the card it goes, there is nothing to press in it')
    await p.hover(row('till')); await wait(380); await p.mouse.down(); await p.mouse.up(); await wait(400); holds(!await about(), 'after a press it is gone, and stays so')
    holds(await p.evaluate(() => of('till').front && [...document.querySelectorAll('.pane-talk .answers button')].map(it => it.textContent).join() === 'Yes,No'), 'a press on the row leads to where one answers')
    await p.click('.pane-talk .answers button'); await wait(200); holds(await p.evaluate(() => of('till').st === 'work' && !!document.querySelector('.list [data-k=till] .busy')), 'answered there, and the row works')
    await p.hover(row('letter')); await p.mouse.move(2, 2); await wait(500); holds(!await about(), 'who only passes brings none')
    /* What one presses: settle, back, pin, fold, more, Settled. */
    for (const n of [1, 2, 3]) {
      await go(`show=window&lines=${n}&many=25&bare`); const order = () => p.evaluate(n => LISTS[n].order.join(), n), was = await order()
      await p.hover(row('prices')); await wait(300); await p.click('.list [data-k=prices] [data-do=settle]'); await p.mouse.move(2, 2); await wait(240); await fine(n, 'settled'); holds(!(await order()).includes('prices'), 'settled goes')
      await p.click('.settled .head'); await wait(200); await p.hover('.settled .session'); await p.click('.settled [data-do=back][data-id=prices]'); await p.mouse.move(2, 2); await wait(240); holds(await order() === was, `${n} lines: brought back it stands where it stood`); await fine(n, 'brought back')
      await p.hover(row('letter')); await p.click('.list [data-k=letter] [data-do=pin]'); await p.mouse.move(2, 2); await wait(240); holds((await order()).startsWith('pinned,market,letter'), 'pinned stands over all groups'); await fine(n, 'pinned')
      await p.hover(row('letter')); await p.click('.list [data-k=letter] [data-do=pin]'); await p.mouse.move(2, 2); await wait(240); holds(await order() === was, 'and goes back to its place')
      await p.click('[data-k=g-d] .head'); await p.mouse.move(2, 2); await wait(240); holds((await p.textContent('[data-k=g-d]')).includes('1 needs you'), 'a folded group says who needs you'); await p.click('[data-k=g-d] .head'); await p.click('[data-do=more]'); await p.mouse.move(2, 2); await wait(240); await fine(n, 'more'); holds((await p.textContent('[data-do=more]')) === 'Show less', 'Show less')
    }
    /* The keys alone. */
    await go('show=window&lines=1&many=25&bare'); await p.evaluate(() => document.querySelector('.list .session.on .what').focus())
    await p.keyboard.press('ArrowDown'); let it = await about(); holds(it?.of === 'prices', 'an arrow brings the card at once'); await p.keyboard.press('Escape'); await wait(120); holds(!await about(), 'Escape puts it away')
    await p.keyboard.press('ArrowRight'); holds(await p.evaluate(() => document.activeElement.dataset.do === 'pin'), 'right leads to what one can do'); await p.keyboard.press('ArrowRight'); await p.keyboard.press('ArrowRight'); holds(await p.evaluate(() => document.activeElement.dataset.do === 'settle'), 'and stops at the last'); await p.keyboard.press('ArrowLeft'); await p.keyboard.press('ArrowLeft'); holds(await p.evaluate(() => document.activeElement.dataset.do === 'open'), 'and back')
    await p.keyboard.press('ArrowDown'); await p.keyboard.press('ArrowUp'); await p.keyboard.press('Enter'); await wait(60); holds(await p.evaluate(() => of('prices').front && document.activeElement.dataset.id === 'prices'), 'Enter opens it and the keyboard stays there')
    await p.keyboard.press('End'); holds(await p.evaluate(() => !!document.activeElement.closest('.settled')), 'End'); await p.keyboard.press('Home'); holds(await p.evaluate(() => document.activeElement.dataset.id === 'market'), 'Home')
    const all = await p.evaluate(() => document.querySelectorAll('.panel [tabindex="0"]').length); holds(all === 1, `Tab comes to the list once, not ${all} times`)
    for (let i = 0; i < 40; i++) { await p.keyboard.press('ArrowDown'); const off = await p.evaluate(() => { const a = document.activeElement.getBoundingClientRect(), b = document.activeElement.closest('.list')?.getBoundingClientRect(); return b && (a.top < b.top - 1 || a.bottom > b.bottom + 1) }); if (off) holds(false, 'the row with the keyboard is out of sight') }
    /* Less movement. */
    await p.emulateMedia({ reducedMotion: 'reduce' }); await go('show=three&many=25&bare'); await next(); await p.evaluate(() => goesOn()); await p.hover('.panel[data-lines="1"] [data-k=letter] .what'); await wait(340)
    const runs = await p.evaluate(() => document.getAnimations().filter(it => it.playState === 'running' && it.timeline === document.timeline).map(it => it.animationName || 'moves')); holds(!runs.length, `less movement, and still: ${runs.slice(0, 3)}`); await p.emulateMedia({ reducedMotion: 'no-preference' })
    /* What stands in sight stays there when something grows above it. */
    await go('show=window&lines=2&many=60&bare&still'); const kept = await p.evaluate(() => { const box = document.querySelector('.list'); box.scrollTop = 400; const line = [...box.children].find(it => it.offsetTop >= 400), y = line.getBoundingClientRect().top; Object.assign(of('till'), { says: 'May I change the till too, or only the receipts that are printed from tomorrow on?' }); W.all.unshift({ ...of('letter'), id: 'fresh', made: 2e6, front: false }); all(true); return Math.abs(document.querySelector(`[data-k="${line.dataset.k}"]`).getBoundingClientRect().top - y) }); holds(kept < 1, `what one reads went by ${kept}`)
    /* Every switch and the whole story by hand. */
    await go('show=window&many=8'); for (const k of await p.$$eval('[data-set]', its => its.map(it => `[data-set="${it.dataset.set}"][data-to="${it.dataset.to}"]`))) { const it = await p.$(k); if (it) await it.click() } for (let i = 0; i < 11; i++) await p.click('[data-play=next]'); for (const it of ['cellar', 'cellar', 'slow', 'slow', 'all']) await p.click(`[data-play=${it}]`); await wait(300); holds(true, 'switches')
  }
  holds(!errors.length, `errors in the page: ${errors.slice(0, 2)}`); holds(!asked.length, `asks the net: ${asked.slice(0, 2)}`); await b.close(); console.log(`${held} hold, ${bad.length} do not`); process.exit(bad.length ? 1 : 0)
})()
