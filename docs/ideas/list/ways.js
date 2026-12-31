// The same made-up sessions in today's list and in three new ones. `?see=beside` all four, `?way=b` one of them in the whole
// window, `?see=signs` what else becomes a sign.
const q = new URLSearchParams(location.search), way = q.get('way') || 'today', see = q.get('see') || 'window'

const COMPUTERS = {
  here: { name: 'MacBook Pro', nick: 'MacBook', is: 'macbook' },
  cellar: { name: 'Cellar', nick: 'Cellar', is: 'server' },
  studio: { name: 'Studio', nick: 'Studio', is: 'studio', away: true },
}
const OF = { Shop: 'amber', Website: 'teal', Accounts: 'pink', Market: 'violet' }
const one = (id, name, project, on, stands, time, more = {}) => ({ id, name, project, on, stands, time, ...more })
const ALL = [
  one('market', 'Plan for the spring market', 'Market', 'here', 'rests', '2 h', { pinned: true }),
  one('till', 'Receipt one cent off', 'Shop', 'here', 'asks', '3 min', { says: 'May I change the till too?' }),
  one('invoices', 'Send the invoices', 'Accounts', 'cellar', 'wrong', '18 min', { says: 'No room left on the disk' }),
  one('prices', 'Prices for the summer', 'Shop', 'here', 'ready', '6 min', { says: 'All 34 prices are in the page' }),
  one('form', 'Order form on the phone', 'Website', 'here', 'busy', '12 min', { helpers: 4 }),
  one('letter', 'Letter to all customers', 'Shop', 'cellar', 'busy', '4 min', { front: true }),
  one('hours', 'Opening hours for the spring and the summer in all three shops', 'Website', 'here', 'rests', '25 min'),
  one('photos', 'Photos for the catalogue', 'Shop', 'studio', 'rests', '40 min'),
  one('labels', 'Labels for the honey jars', 'Shop', 'here', 'rests', '2 h'),
  one('tax', 'Tax for the last quarter', 'Accounts', 'cellar', 'rests', '5 h'),
  one('search', 'Search finds nothing', 'Website', 'here', 'rests', '1 d'),
]
const SETTLED = [
  one('names', 'Names for the new jars', 'Shop', 'here', 'settled', '2 d'),
  one('stall', 'Table for the stall', 'Market', 'here', 'settled', '4 d'),
  one('sign', 'Sign over the door', 'Shop', 'studio', 'settled', '6 d'),
]

// Nova's sheet gives each sign a line for signs that have none of their own, and what the drawing says itself counts more there.
const own = (svg, what) => (svg.match(new RegExp(`^<svg[^>]* ${what}="([^"]*)"`)) || [])[1]
const sign = (name, more = '') => SIGNS[name].replace('<svg ', `<svg class="ico ${more}" style="stroke:${own(SIGNS[name], 'stroke') || 'none'};stroke-width:${own(SIGNS[name], 'stroke-width') || 0}" `)
// The comb of a session at work, as `comb` in window/src/signs/cells.rs draws it at its first moment.
const comb = (() => {
  const cell = (x, y, half, light) => {
    const p = [...Array(6)].map((_, i) => [x + half * Math.cos(i * Math.PI / 3 - Math.PI / 2), y + half * Math.sin(i * Math.PI / 3 - Math.PI / 2)])
    return `<polygon points="${p.map(it => it.map(n => (n * 14).toFixed(2)).join(',')).join(' ')}" opacity="${light}"/>`
  }
  const round = [...Array(6)].map((_, i) => { const a = (i + .5) * Math.PI / 3; return cell(.5 + .335 * Math.sin(a), .5 - .335 * Math.cos(a), .158, .5 + .1 * i) })
  return `<svg class="glyph" viewBox="0 0 14 14" width="14" height="14" fill="currentColor">${round.join('')}${cell(.5, .5, .158, 1)}</svg>`
})()
const face = (() => {
  const half = Math.atan(15.63 / 46), quarter = Math.PI / 2, mix = (a, b, k) => a + (b - a) * k
  const at = [...Array(4)].flatMap((_, i) => [[half, 1], [quarter / 2, .76], [quarter - half, 1], [quarter, .62]].map(([a, r]) => [Math.cos(a + i * quarter) * mix(1, r, .34), Math.sin(a + i * quarter) * mix(1, r, .34)]))
  const to = (a, b, k) => [mix(a[0], b[0], k), mix(a[1], b[1], k)], p = it => it.map(n => (n * 16 + 18).toFixed(2)).join(' ')
  const d = at.map((c, i) => `${i ? 'L' : 'M'}${p(to(c, at[(i + 15) % 16], .5))}Q${p(c)} ${p(to(c, at[(i + 1) % 16], .5))}`).join('') + 'Z'
  return `<svg viewBox="0 0 36 36" width="36" height="36"><path d="${d}" fill="#f5f5f5"/><rect x="11.2" y="14" width="3.7" height="8" rx="1.85" fill="#0b0b0b"/><rect x="21.1" y="14" width="3.7" height="8" rx="1.85" fill="#0b0b0b"/></svg>`
})()
const pc = it => `<span class="pc${it.away ? ' gone-pc' : ''}">${sign(it.is)}${it.away ? sign('away', 'moon') : ''}</span>`
const ring = part => { const r = 5.6, all = 2 * Math.PI * r; return `<svg class="ring" viewBox="0 0 14 14"><circle class="all" cx="7" cy="7" r="${r}"/><circle class="part" cx="7" cy="7" r="${r}" stroke-dasharray="${(all * part / 100).toFixed(2)} ${all.toFixed(2)}"/></svg>` }
const crew = n => `<span class="crew">${['spark', 'orbit', 'wave', 'sun'].slice(0, n).map((it, i) => `<span class="who" style="--who:var(--helper-${[0, 1, 3, 2][i]})">${sign('cell', 'under')}${sign('cell', 'whole')}${sign(it, 'drawn')}</span>`).join('')}</span>`

const LIGHT = { asks: 'asks', wrong: 'wrong', ready: 'ready', busy: 'busy', rests: 'read', settled: 'read' }
const stands = it => it.stands === 'settled' ? '' : `<span class="stands">${{ asks: sign('asks'), wrong: sign('wrong'), ready: sign('done'), busy: comb, rests: sign('rests', 'idle') }[it.stands]}</span>`
const line = (it, high, inside, more = '') => `<div class="line holds" style="--tall:${high}"><div class="session ${LIGHT[it.stands]} ${it.front ? 'on' : ''} ${more}" style="--of:var(--${OF[it.project]})"><button class="what">${stands(it)}${inside}</button><div class="can"><span class="icon mid">${sign(it.pinned ? 'pinned' : 'pin')}</span><span class="icon mid">${sign('settle')}</span></div></div></div>`
const head = (name, count, more = '') => `<div class="line heads"><button class="head ${more}"><span>${name}</span><i class="turns-open open">${sign('right')}</i><span class="grows"></span><span class="count digits">${count}</span></button></div>`
const plain = name => `<div class="line heads"><p class="head pins"><span>${name}</span></p></div>`

// As `one` in window/src/left/mod.rs draws it with two lines.
const today = it => {
  const on = COMPUTERS[it.on], turn = ['asks', 'wrong', 'ready'].includes(it.stands)
  const far = `<span class="far">${on.away ? `<span class="gone"><span class="gone-in"><span class="gone-is">${sign(on.is)}${sign('away', 'gone-mark')}</span><span class="fades">${on.nick}</span></span></span>` : sign(on.is) + on.nick}</span>`
  const what = turn ? `<span class="wants fades">${it.says}</span>` : `<span class="fades">${it.project}</span>`
  return line(it, 56, `<span class="first"><span class="name grows fades">${it.name}</span><span class="end digits">${it.time}</span></span><span class="works-in"><span class="grows where-it-works">${what}${it.helpers ? `<span class="how-many digits">${it.helpers} helpers</span>` : ''}</span>${far}</span>`)
}
// A row of all three: one line, and a second one only for what it asks or why it failed.
const row = (it, { high = 36, two = 54, says = it.says && it.stands !== 'ready', more = '' } = {}) => {
  const on = COMPUTERS[it.on], turn = ['asks', 'wrong', 'ready'].includes(it.stands)
  const end = [it.helpers ? crew(it.helpers) : '', it.on !== 'here' ? pc(on) : ''].join('')
  return line(it, says ? two : high, `<span class="first"><span class="name grows fades">${it.name}</span>${end ? `<span class="end digits">${end}</span>` : ''}</span>${says ? `<span class="second"><span class="fades">${it.says}</span></span>` : ''}`, (turn ? 'calls-you ' : '') + (says ? 'two ' : '') + more)
}

const nova = `<button class="nova-tile"><span class="nova-face">${face}</span><span class="nova-words"><span class="nova-first"><b>Nova</b></span><span class="nova-says">Say what to do</span></span></button>`
const settled = (open, draw) => `<button id="settled" class="head"><span>Settled</span><i class="turns-open ${open ? 'open' : ''}">${sign('right')}</i><span class="grows"></span><span class="count digits">${SETTLED.length}</span></button>${open ? `<div class="rest-place"><div class="rest">${SETTLED.map(draw).join('')}</div></div>` : ''}`
const has = (...all) => ALL.filter(it => !it.pinned && all.includes(it.stands))
const pinned = ALL.filter(it => it.pinned), free = ALL.filter(it => !it.pinned)

const LISTS = {
  today: () => plain('Pinned') + pinned.map(today).join('') + head('Default', free.length) + free.map(today).join(''),
  a: () => plain('Pinned') + pinned.map(it => row(it)).join('') + head('Default', free.length) + free.map(it => row(it)).join(''),
  b: () => `<div class="line heads"><button class="head first-of"><span>Your turn</span></button></div><div class="mine-now">${has('asks', 'wrong', 'ready').map(it => row(it, { two: 52, says: true })).join('')}</div>`
    + `` + plain('At work') + has('busy').map(it => row(it)).join('')
    + plain('Pinned') + pinned.map(it => row(it, { high: 34 })).join('')
    + head('Default', has('rests').length) + has('rests').map(it => row(it, { high: 34 })).join(''),
  c: () => plain('Pinned') + pinned.map(it => row(it)).join('') + ['Shop', 'Accounts', 'Website'].map(name => project(name) + ALL.filter(it => it.project === name).map(it => row(it, { high: 34 })).join('')).join(''),
}
const project = (name, sum = '') => `<div class="line heads"><button class="project" style="--of:var(--${OF[name]})"><span class="letter">${name[0]}</span><span>${name}</span><i class="turns-open ${sum ? '' : 'open'}">${sign('right')}</i>${sum}</button></div>`
const list = (way, open) => `<nav class="left ${way === 'today' ? '' : 'calm way-' + way}" style="--tall:${way === 'today' ? 56 : 36}">${nova}<div class="list scrolls soft-end">${LISTS[way]()}</div><div class="left-rest"></div>${settled(open, way === 'today' ? today : it => row(it, { high: 34 }))}</nav>`

const number = (key, inside, more = '') => `<div><button class="foot-number says-${key} ${more}">${inside}</button></div>`
const words = it => `<span class="words">${it}</span>`
const part = (name, says) => `<span class="foot-part">${name}<em>${says}</em></span>`
const under = (now, on = COMPUTERS.cellar, full = 34) => now
  ? `<div class="foot-under-box">${number('computers', sign(on.is) + words(on.name))}${number('folder', sign('folder') + words('Shop'))}${number('context', part('Context', full + '%'))}</div>`
  : `<div class="foot-under-box calm-foot">${on === COMPUTERS.here ? '' : number('there', pc(on))}${number('folder', sign('folder') + words('Shop'))}${number('context', (full >= 70 ? words(full + '%') : '') + ring(full), full >= 70 ? 'near' : '')}</div>`
const foot = now => now
  ? `<div class="foot-says"><span class="foot-away" style="margin:6px 8px 0 0"><span class="gone"><span class="gone-in"><span class="gone-is">${sign('studio')}${sign('away', 'gone-mark')}</span><span>Studio</span></span></span></span>${number('plans', sign('claude') + part('5 h', '34%') + part('Week', '12%'))}${number('processor', sign('processor') + words('20%'))}${number('memory', sign('memory') + words('8.0 GB'))}${number('disk', sign('disk') + words('212 GB free'))}</div>`
  : `<div class="foot-says calm-foot">${number('away', pc(COMPUTERS.studio))}${number('plans', sign('claude') + ring(34))}${number('cpu', sign('processor') + ring(20))}${number('ram', sign('memory') + ring(33))}${number('room', sign('disk') + ring(58))}</div>`

const whole = way => {
  const now = way === 'today'
  const theirs = ['M0 5.5h11', 'M.5 .5h10v10h-10z', 'M.5 .5l10 10M10.5 .5l-10 10'].map(d => `<i><svg viewBox="0 0 11 11"><path d="${d}"/></svg></i>`).join('')
  return `<div class="window whole"><header class="top"><div class="places"><span class="place">${sign('inbox')}<span class="badge">1</span></span><span class="place">${sign('find')}</span></div>
    <div class="tabs"><div class="tab-place" style="--wide:200"><div class="tab on"><span class="sign">${comb}</span><span class="fades grows">Letter to all customers</span><span class="cross">${sign('x')}</span></div></div></div><span class="icon more" style="margin-top:9px">${sign('plus')}</span><div class="theirs">${theirs}</div></header>
    ${list(way, false)}
    <main class="panes"><div class="pane"><div class="column"><p class="mine">Write to all customers that the shop has new opening hours.</p><p class="said">I take the 412 addresses from the shop and write one letter for all. You see it before it goes out.</p></div>
    <div class="pane-can"><span class="icon mid">${sign('more')}</span><span class="icon mid">${sign('split')}</span></div>
    <div class="dock-place"><div class="now-does">${comb}<span>4 min</span><span>Writing letter.md</span></div><div class="say">Say something<div class="with"><span class="icon mid">${sign('plus')}</span><span class="grows"></span><span class="act bare model"><b>Opus 5.6</b><span>High</span></span><span class="icon mid">${sign('hears', 'hears')}</span><span class="send"><i></i></span></div></div>${under(now)}</div></div></main>
    <footer class="foot"><div class="foot-yours"><span class="icon mid">${sign('settings')}</span><span class="icon mid">${sign('plug')}</span><span class="icon mid">${sign('usage')}</span></div><span class="foot-space"></span>${foot(now)}</footer></div>`
}

const TELLS = {
  today: ['Today', 'Two lines for each, and the computer in every one.'],
  a: ['A. One line each', 'The same order as today. A second line only for a question or a fault.'],
  b: ['B. Your turn first', 'What waits for you lies together on top. Then what works, then all else.'],
  c: ['C. By project', 'Each project once, with its colour. The one that needs you is on top.'],
}
const beside = () => `<div class="sheet">${Object.keys(TELLS).map(way => `<section><h2>${TELLS[way][0]}</h2><p class="tells">${TELLS[way][1]}</p><div class="window">${list(way, true)}</div></section>`).join('')}</div>`

const of = id => ALL.find(it => it.id === id)
const cell = it => `<div class="cell">${it}</div>`
const small = (it, way) => `<div class="window"><nav class="left ${way ? 'calm way-' + way : ''}">${it}</nav></div>`
const quiet = it => ({ ...it, front: false })
const board = () => {
  const rows = [
    ['On this computer', 'Nothing says so', cell(small(today(quiet(of('labels'))))), cell(small(row(quiet(of('labels'))), 'a'))],
    ['Runs elsewhere', 'Its sign at the end', cell(small(today(quiet(of('letter'))))), cell(small(row(quiet(of('letter'))), 'a'))],
    ['Is away', 'The sign you know', cell(small(today(of('photos')))), cell(small(row(of('photos')), 'a'))],
    ['Under the pointer', 'Name and since when', cell(`<span class="pointed"><span class="several-of"><span>${pc(COMPUTERS.studio)}Studio</span></span><span class="tip">Studio is away, last seen 40 min ago</span></span>`), cell(`<span class="pointed"><span class="spot">${pc(COMPUTERS.studio)}</span><span class="tip">Studio is away, last seen 40 min ago</span></span>`)],
    ['Two of a kind', 'Then the name stays', cell(`<span class="several-of"><span>${sign('server')}Cellar</span><span>${sign('server')}Attic</span></span>`), cell(`<span class="several-of"><span>${sign('server')}Cellar</span><span>${sign('server')}Attic</span></span>`)],
    ['Who helps', 'Their own cells', cell(small(today(of('form')))), cell(small(row(of('form')), 'a'))],
    ['Under the box', 'On this computer', cell(under(true, COMPUTERS.here, 1)), cell(under(false, COMPUTERS.here, 1))],
    ['Context', 'From 70% it says so', cell(under(true, COMPUTERS.cellar, 74)), cell(under(false, COMPUTERS.cellar, 74))],
    ['The foot', 'Numbers under the pointer', cell(foot(true)), cell(foot(false))],
  ]
  return `<div class="board"><h2>Signs in place of words</h2><div class="rows"><b></b><b>Today</b><b>New</b>${rows.map(([name, tells, a, b]) => `<p>${name}<small>${tells}</small></p>${a}${b}`).join('')}</div></div>`
}

document.body.innerHTML = see === 'beside' ? beside() : see === 'signs' ? board() : whole(way)
