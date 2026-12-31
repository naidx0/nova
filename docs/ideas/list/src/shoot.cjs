// PLAYWRIGHT=<folder of playwright> node shoot.cjs [1 | 2] : the pictures in ../pictures. Everything stands still in them.
const path = require('path'), { chromium } = require(process.env.PLAYWRIGHT), out = path.join(__dirname, '..'), part = process.argv[2]
// Without the graphics card the blur behind glass is drawn wrong at two dots for each point, and letters come through it.
const GPU = process.platform === 'darwin' ? ['--use-angle=metal', '--enable-gpu'] : ['--enable-gpu']
const NAME = { 1: 'one', 2: 'two', 3: 'three' }
;(async () => {
  const b = await chromium.launch({ args: GPU }), p = await b.newPage({ viewport: { width: 960, height: 972 }, deviceScaleFactor: 2 })
  p.on('pageerror', e => { console.log('ERR ' + e.stack); process.exitCode = 1 })
  const go = async (h, width = 960, height = 972) => { await p.setViewportSize({ width, height }); await p.mouse.move(2, 2); await p.goto('about:blank'); await p.goto('file://' + out + '/final.html#' + h); await p.evaluate(() => document.fonts.ready); await p.waitForTimeout(80) }
  const shot = (name, clip) => p.screenshot({ path: path.join(out, 'pictures', name + '.png'), ...(clip ? { clip } : {}) })
  if (part !== '2') {
    for (const [many, look, name] of [[0], [1], [8], [25], [60], [25, 'black', 'ultra-black'], [25, 'dusk', 'dusk'], [60, 'black', '60-ultra-black'], [60, 'dusk', '60-dusk']]) { await go(`show=three&many=${many}&look=${look || 'night'}&bare&still`); await shot(name ? `all-${name}` : `all-${many}-sessions`) }
    for (const list of [240, 340]) { await go(`show=three&many=25&list=${list}&bare&still`, 26 + 3 * (list + 32)); await shot(`all-${list}-wide`) }
    await go('show=three&many=25&bare&still'); await p.evaluate(() => { W.away.cellar = now() - 3 * MIN; all(false); for (const it of document.querySelectorAll('.panel')) it.querySelector('.settled .head').click() }); await shot('all-cellar-away-and-settled-open')
    await go('show=three&many=25&bare&still'); await p.evaluate(() => { for (const k of ['g-d', 'g-w']) document.querySelectorAll(`[data-k=${k}] .head`).forEach(it => it.click()) }); await p.mouse.move(2, 2); await shot('all-folded')
    // Further down: one that waits, one that was stopped, one with words that are not sent.
    await go('show=three&many=25&bare&still'); await p.evaluate(() => { document.querySelectorAll('[data-do=more]').forEach(it => it.click()); document.querySelectorAll('.list').forEach(it => { const at = it.querySelector('[data-k=bees]'); it.scrollTop = at.offsetTop - 60 }) }); await shot('all-further-down')
  }
  if (part !== '1') {
    // The window in every width, with the card on a question.
    for (const n of [1, 2, 3]) for (const width of [480, 860, 1440]) { await go(`show=window&lines=${n}&many=25&window=${width}&bare&still`, width + 48, 920); await p.hover('.list [data-k=refund] .what', { position: { x: 60, y: 14 } }); await p.waitForTimeout(400); await shot(`${NAME[n]}-window-${width}`, { x: 24, y: 0, width, height: 900 }) }
    // The card in each state, one below the other.
    const cards = []
    for (const [id, says] of [['refund', 'Needs you'], ['invoices', 'Failed'], ['prices', 'Done'], ['form', 'Working, four help'], ['supplier', 'Waits'], ['tax', 'At its limit'], ['hours', 'At rest, a long name'], ['returns', 'Stopped'], ['photos', 'Its computer is away'], ['bees', 'Words not sent']]) {
      await go('show=window&lines=1&many=25&window=860&bare&still', 908, 1400); await p.evaluate(() => { document.querySelector('.whole').style.height = '1390px'; document.querySelector('[data-do=more]').click() }); await p.mouse.move(2, 2); await p.hover(`.list [data-k=${id}] .what`, { position: { x: 60, y: 14 } }); await p.waitForTimeout(400)
      const [r, a] = await p.evaluate(id => [document.querySelector(`.list [data-k=${id}]`), document.querySelector('.about')].map(it => { const r = it.getBoundingClientRect(); return { x: r.x, y: r.y, w: r.width, h: r.height } }), id), y = Math.min(r.y, a.y) - 6
      cards.push([says, (await p.screenshot({ clip: { x: r.x - 8, y, width: a.x + a.w - r.x + 18, height: Math.max(r.y + r.h, a.y + a.h) - y + 10 } })).toString('base64'), a.x + a.w - r.x + 18])
    }
    const paper = async (name, its, width, wrap) => { await p.setViewportSize({ width, height: 600 }); await p.setContent(`<body style="margin:0;padding:24px;background:#000;color:#a6a6a6;font:400 13.5px/18px Geist,sans-serif;display:flex;flex-wrap:${wrap};gap:24px 28px;align-items:flex-start;width:max-content;max-width:${width - 48}px">${its.map(([says, it, w]) => `<div><p style="margin:0 0 8px">${says}</p><img style="display:block;width:${w}px;border-radius:10px" src="data:image/png;base64,${it}"></div>`).join('')}`); await p.waitForTimeout(150); const box = await p.evaluate(() => [document.body.scrollWidth, document.body.scrollHeight]); await p.setViewportSize({ width: box[0], height: box[1] }); await shot(name) }
    await paper('card-each-state', cards, 1300, 'wrap')
    // The rows themselves, each state large enough to lay a ruler on it, and each under the pointer.
    for (const n of [1, 2, 3]) {
      const its = []
      for (const over of [false, true]) for (const [id, says] of [['till', 'Needs you'], ['jars2', 'A long question'], ['invoices', 'Failed'], ['prices', 'Done'], ['form', 'Works, four help'], ['supplier', 'Waits'], ['tax', 'Limit'], ['returns', 'Stopped'], ['bees', 'Not sent'], ['photos', 'Away'], ['letter', 'Open, works']]) {
        if (over && !['till', 'form', 'photos'].includes(id)) continue
        await go(`show=window&lines=${n}&many=25&window=860&bare&still`, 908, 2300); await p.evaluate(() => { document.querySelector('.whole').style.height = '2290px'; W.all.push({ ...of('till'), id: 'jars2', name: 'Order 600 new jars', made: 0.5, says: 'They are cheaper by the thousand. May I order one thousand for 480.00?' }); document.querySelector('[data-do=more]').click(); all(false) }); await p.mouse.move(2, 2)
        if (over) { await p.hover(`.list [data-k=${id}] .what`, { position: { x: 60, y: 14 } }); await p.waitForTimeout(300); await p.evaluate(() => document.querySelector('.about')?.remove()) }
        const r = await p.evaluate(id => { const r = document.querySelector(`.list [data-k=${id}] .session`).getBoundingClientRect(); return { x: r.x, y: r.y, width: r.width, height: r.height } }, id)
        its.push([`${says}${over ? ', the pointer on it' : ''}, ${Math.round(r.height)} high`, (await p.screenshot({ clip: { x: r.x - 8, y: r.y - 1, width: r.width + 16, height: r.height + 2 } })).toString('base64'), r.width + 16])
      }
      await paper(`${NAME[n]}-each-state`, its, 1000, 'wrap')
    }
    // One session through its life: the same place of the list after every step.
    for (const n of [1, 2, 3]) {
      await go(`show=window&lines=${n}&many=25&bare&still`, 1600, 972); const its = []
      const frame = async says => { const box = await (await p.$('.panel .left')).boundingBox(); its.push([says, (await p.screenshot({ clip: { x: box.x, y: box.y + 60, width: box.width, height: 420 } })).toString('base64'), box.width]) }
      await frame('As it was'); for (let i = 0; i < 10; i++) { const says = await p.evaluate(() => STEPS[step].says); await p.evaluate(() => goesOn()); await frame(says) }
      await paper(`${NAME[n]}-one-session`, its, 1900, 'wrap')
    }
  }
  await b.close()
})()
