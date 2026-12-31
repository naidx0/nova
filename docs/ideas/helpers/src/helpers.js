// The page of who helps: a list by batches, or a board. What is around it, and the switches of the drawing, are in frame.js.
const q = new URLSearchParams(location.hash.slice(1))
const S = { as: q.get('as') || 'list', wide: +q.get('wide') || 860, look: q.get('look') || 'night', with: q.get('with') || '57', slow: false, bare: q.has('bare'), still: q.has('still') }
const esc = it => it.replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c])
const born = performance.now(), now = () => NOW + 14000 + (S.still ? 0 : performance.now() - born)

/* The work, and what one can do to it. */
let all, mine
const starts = () => { all = WITH[S.with](); mine = { open: null, unfolded: new Set(), whole: new Set(), away: new Set(), column: null, fresh: new Set() } }
const batch = id => all.batches.find(it => it.id === id), one = id => all.helpers.find(it => it.id === id), of = id => all.helpers.filter(it => it.b === id)
const here = () => all.batches.filter(it => !mine.away.has(it.id)).toReversed(), there = () => all.helpers.filter(it => !mine.away.has(it.b))
const goes = it => ['work', 'asks', 'wait'].includes(it.st), calls = it => it.st === 'asks' || it.st === 'fail', over = it => ['done', 'stop', 'aside'].includes(it.st), live = id => of(id).some(goes)
const latest = its => its.toSorted((a, b) => b.to - a.to || b.from - a.from), first = its => its.toSorted((a, b) => (a.from ?? 0) - (b.from ?? 0))
const needing = its => [...first(its.filter(it => it.st === 'asks')), ...first(its.filter(it => it.st === 'fail'))]
const ends = (it, st, says) => {
  const to = now(); it.from ??= to; Object.assign(it, { st, to, says })
  if (st !== 'done') return
  mine.fresh.add(it.id)
  all.helpers.filter(b => b.after === it.id && b.st === 'wait').forEach(b => { const [says, word] = STARTS[b.name]; Object.assign(b, { st: 'work', from: to, says, word, after: null }) })
}
const turn = (set, id) => set.has(id) ? set.delete(id) : set.add(id)
const columnOf = it => calls(it) ? 'needs' : goes(it) ? it.st : 'done'
const does = {
  as: to => { S.as = to; mine.open = null },
  open: id => { mine.open = id; if (beside()) mine.column = columnOf(one(id)) }, shut: () => mine.open = null,
  stop: id => ends(one(id), 'stop', 'Stopped'), stopAll: id => (id ? of(id) : there()).filter(goes).forEach(it => ends(it, 'stop', 'Stopped')),
  yes: id => Object.assign(one(id), { st: 'work', says: 'Changing the prices in the shop', word: 'Writing', asked: null }),
  no: id => Object.assign(one(id), { st: 'work', says: 'Only the prices of the market', word: 'Writing', asked: null }),
  again: id => Object.assign(one(id), { st: 'work', from: now(), to: null, says: 'Beginning again', word: 'Thinking' }),
  without: id => one(id).st = 'aside',
  fold: id => turn(mine.unfolded, id), whole: id => turn(mine.whole, id), away: id => mine.away.add(id), back: () => mine.away.clear(), column: id => mine.column = id,
  finish: () => { const it = first(all.helpers.filter(it => it.st === 'work'))[0]; if (it) ends(it, 'done', NEWS[it.name] || 'Done') },
}

/* Words. */
const long = ms => { const s = Math.max(0, Math.round(ms / 1000)), m = Math.floor(s / 60); return s < 60 ? s + ' s' : m < 60 ? m + ' min' : Math.floor(m / 60) + ' h' + (m % 60 ? ` ${m % 60} min` : '') }
const exact = ms => { const s = Math.max(0, Math.floor(ms / 1000)); return s < 60 ? s + ' s' : `${Math.floor(s / 60)} min ${s % 60} s` }
const hour = ms => { const m = Math.floor(ms / MIN) % 1440; return `${Math.floor(m / 60)}:${String(m % 60).padStart(2, '0')}` }
const clock = (from, how = 'long') => `<span data-since="${from}" data-how="${how}">${(how === 'long' ? long : exact)(now() - from)}</span>`
const took = (it, how) => it.st === 'asks' ? clock(it.asked) : it.st === 'wait' || it.to === it.from ? '' : it.to ? long(it.to - it.from) : clock(it.from, how)
const WORD = { asks: 'Needs you', fail: 'Failed', wait: 'Waiting', stop: 'Stopped', aside: 'Set aside', done: '' }
const word = it => it.st === 'work' ? it.word : WORD[it.st], says = it => it.st === 'wait' ? `After ${one(it.after).name}` : it.st === 'aside' ? 'Set aside' : it.says
const COLUMNS = [['needs', 'Needs you', 'Nothing needs you'], ['work', 'Works', 'Nobody works'], ['wait', 'Waits', 'Nobody waits'], ['done', 'Done', 'Nothing is done yet']]

/* Signs and small parts. */
const ico = (svg, more = '') => svg.replace('<svg ', `<svg class="ico ${more}" aria-hidden="true" `), icon = (name, more) => ico(SIGNS[name], more)
const ink = n => n < 10 ? n : (n * 3 + Math.floor(n / 10)) % 10
const sign = it => {
  if (it.st === 'work' || it.st === 'wait') return `<span class="sign who ${it.st === 'wait' ? 'rests' : ''}" style="--who:var(--helper-${ink(it.who)})">${icon('cell', 'whole')}${ico(WHO[it.who % 30], 'drawn')}</span>`
  const fresh = it.st === 'done' && mine.fresh.has(it.id)
  return `<span class="sign s-${fresh ? 'new' : it.st}">${icon(fresh ? 'done' : { asks: 'asks', fail: 'wrong', stop: 'stopped', aside: 'skipped', done: 'check' }[it.st])}</span>`
}
const model = it => `<span class="model">${icon(AGENTS[it.a][0])}<span>${AGENTS[it.a][1]}</span></span>`, where = it => `<span class="where">${icon(COMPUTERS[it.on][1])}<span>${COMPUTERS[it.on][0]}</span></span>`
const ring = part => { const r = 6, whole = 2 * Math.PI * r; return `<svg class="ring" viewBox="0 0 14 14" aria-hidden="true"><circle cx="7" cy="7" r="${r}"/>${part ? `<circle class="part" cx="7" cy="7" r="${r}" stroke-dasharray="${(whole * part).toFixed(2)} 99"/>` : ''}</svg>` }
const press = (what, id = '') => `data-do="${what}" data-id="${id}"`
const about = it => esc(`${it.name}\n${AGENTS[it.a][1]} on ${COMPUTERS[it.on][0]}${it.from ? `\nBegan ${hour(it.from)}` : ''}`)
const into = it => `<button class="into" ${press('open', it.id)} title="${about(it)}" aria-label="${esc([it.name, AGENTS[it.a][1], COMPUTERS[it.on][0], word(it) || 'Done'].join(', '))}"></button>`
const stop = it => goes(it) ? `<button class="icon small stop" ${press('stop', it.id)} title="Stop" aria-label="Stop ${esc(it.name)}">${icon('stop')}</button>` : ''
const answers = (it, tight) => it.st === 'asks' ? `<button class="act main" ${press('yes', it.id)}>Yes</button><button class="act" ${press('no', it.id)}>No</button>`
  : it.st === 'fail' ? `<button class="act" ${press('again', it.id)}>Start it again</button>${tight ? `<button class="icon mid" ${press('without', it.id)} title="Carry on without it" aria-label="Carry on without it">${icon('x')}</button>` : `<button class="act bare" ${press('without', it.id)}>Carry on without it</button>`}` : ''
// As many as fit a look, and the rest behind one line.
const some = (its, most, key, draw) => { const cut = !mine.whole.has(key) && its.length > most + 1; return (cut ? its.slice(0, most) : its).map(draw).join('') + (cut ? `<button class="more" data-b="more-${key}" data-holds="${key}" ${press('whole', key)}>${its.length - most} more</button>` : '') }

/* The list. */
const line = it => `<div class="line ${over(it) ? 'over' : ''}" data-k="${it.id}">${into(it)}${sign(it)}<span class="name fades">${esc(it.name)}</span><span class="says fades">${esc(says(it))}</span>${model(it)}${where(it)}<span class="word ${it.st === 'fail' ? 'broke' : ''}">${word(it)}</span><span class="time digits">${took(it)}</span>${stop(it)}</div>`
const need = (w, newest) => it => `<div class="need st-${it.st}" data-k="${it.id}">${into(it)}${sign(it)}<span class="name fades">${esc(it.name)}${it.st === 'asks' ? `<small class="calls digits">${took(it)}</small>` : it.b === newest ? '' : `<small>${esc(batch(it.b).name)}</small>`}</span><span class="why fades">${esc(it.says)}</span><span class="acts"><span class="bits">${model(it)}${where(it)}</span>${answers(it, w === 'narrow')}</span></div>`
const then = it => first(all.helpers.filter(b => b.after === it.id && b.st === 'wait')).map(b => `<button class="then" data-k="${b.id}" ${press('open', b.id)} title="${about(b)}">${sign(b)}<span class="fades">Then <b>${esc(b.name)}</b></span></button>`).join('')
const card = (it, n, its) => { const dense = its.length > 6; return `<div class="card ${dense ? 'dense' : ''}" data-k="${it.id}">${into(it)}<div class="first">${sign(it)}<span class="name ${dense ? 'fades' : ''}">${esc(it.name)}</span>${dense ? `<span class="time digits">${took(it)}</span>` : ''}</div><p class="says fades"><span class="${n < 6 ? 'shines' : ''}">${esc(it.says)}</span></p><div class="last">${model(it)}${where(it)}<span class="time digits">${took(it, 'exact')}</span></div>${then(it)}${stop(it)}</div>` }
const came = (id, short) => {
  const its = of(id), n = st => its.filter(it => it.st === st).length
  if (live(id)) return its.length > 1 ? `<span class="counts" title="${n('done')} of ${its.length} done">${ring(n('done') / its.length)}<span class="digits">${n('done')} of ${its.length}</span></span>` : ''
  const odd = [n('fail') && `${n('fail')} failed`, n('stop') && `${n('stop')} stopped`, n('aside') && `${n('aside')} set aside`].filter(Boolean)
  return `<span class="counts digits">${[...odd, !(short && odd.length) && n('done') && `${n('done')} done`].filter(Boolean).join(', ')}</span>`
}
const whole = id => live(id) ? of(id).filter(goes).length > 1 ? `<span class="acts"><button class="act bare" ${press('stopAll', id)}>Stop all</button></span>` : '' : `<span class="acts"><button class="act bare" ${press('away', id)}>Put away</button></span>`
const list = w => {
  const its = here(), newest = its[0]?.id, asks = needing(there())
  const large = b => {
    const own = of(b.id), works = first(own.filter(it => it.st === 'work')), across = w === 'narrow' ? 1 : Math.min(3, Math.max(works.length, 1))
    const waits = own.filter(it => it.st === 'wait' && one(it.after).st !== 'work')
    return `<section class="batch"><div class="batch-title" data-b="${b.id}" data-holds="${b.id}"><h2 class="fades">${esc(b.name)}</h2>${came(b.id)}${whole(b.id)}</div><div class="cards" style="--across:${across}">${works.map(card).join('')}</div>${waits.map(line).join('')}${some(latest(own.filter(over)), live(b.id) ? 8 : 16, 'over-' + b.id, line)}</section>`
  }
  const past = b => { const open = mine.unfolded.has(b.id); return `<section class="past ${open ? 'open' : ''}">${open ? `<i class="ground" data-g="${b.id}"></i>` : ''}<div class="batch-line" data-b="${b.id}" data-holds="${b.id}"><button class="into" ${press('fold', b.id)} aria-expanded="${open}" aria-label="${esc(b.name)}"></button><span class="turns">${icon('right')}</span><span class="fades grow">${esc(b.name)}</span>${came(b.id, w === 'narrow')}${open ? whole(b.id) : ''}${open && w === 'narrow' ? '' : `<span class="when digits">${hour(b.began)}</span>`}</div>${open ? [...needing(of(b.id)).filter(it => !asks.includes(it)), ...latest(of(b.id).filter(over))].map(line).join('') : ''}</section>` }
  const large_ = its.filter((b, n) => !n || live(b.id)), older = its.filter(b => !large_.includes(b))
  return `<div class="scrolls">${its.length ? '' : `<p class="none">${mine.away.size ? 'All of it is put away' : 'Nobody helps here yet'}</p>`}${asks.length ? `<section class="needs"><i class="ground" data-g="needs"></i>${some(asks, 5, 'needs', need(w, newest))}</section>` : ''}${large_.map(large).join('')}${older.map((b, n) => (n && older[n - 1].day === b.day ? '' : `<p class="day" data-b="day${b.day}">${b.day ? 'Yesterday' : 'Today'}</p>`) + past(b)).join('')}${mine.away.size ? `<div class="put" data-b="put">${mine.away.size} put away<button class="act bare" ${press('back')}>Bring back</button></div>` : ''}</div>`
}

/* The board. */
const ticket = (w, newest) => it => `<div class="ticket st-${it.st}" data-k="${it.id}">${into(it)}<div class="first">${sign(it)}<span class="name">${esc(it.name)}</span></div><p class="says">${esc(says(it))}</p>${it.b === newest ? '' : `<p class="from fades">${esc(batch(it.b).name)}</p>`}${calls(it) ? `<span class="acts">${answers(it, w === 'middle')}</span>` : ''}<div class="last">${model(it)}${where(it)}<span class="time digits ${it.st === 'asks' ? 'calls' : ''}">${took(it)}</span></div>${stop(it)}</div>`
const mini = it => `<div class="mini" data-k="${it.id}">${into(it)}${sign(it)}<span class="fades">${esc(it.name)}</span><span class="time digits">${took(it)}</span></div>`
const board = w => {
  const its = there(), newest = here()[0]?.id, in_ = { needs: needing(its), work: first(its.filter(it => it.st === 'work')), wait: its.filter(it => it.st === 'wait'), done: latest(its.filter(over)) }
  if (!its.length) return list(w)
  const many = id => id === 'done' ? in_.done.filter(it => it.st === 'done').length : in_[id].length, runs = its.filter(goes).length
  const all_ = runs > 1 ? `<button class="act bare" ${press('stopAll')} title="Stop all ${runs}">Stop all</button>` : ''
  // Those of one batch stand under its name.
  const over_ = (it, n, them) => (n && them[n - 1].b === it.b ? '' : `<p class="of" data-b="of-${it.b}"><span class="fades">${esc(batch(it.b).name)}</span><span class="digits">${batch(it.b).day ? 'Tue ' : ''}${hour(batch(it.b).began)}</span></p>`) + (w === 'narrow' ? line : mini)(it)
  const column = ([id, name, none]) => `<section class="column" aria-label="${name}">${w === 'narrow' ? '' : `<h3>${name}<span class="digits">${many(id)}</span>${id === 'work' ? all_ : ''}</h3>`}<div class="in is-${id}">${id === 'done' ? some(in_.done, w === 'narrow' ? 12 : 8, 'done', over_) : in_[id].map(ticket(w, newest)).join('')}${w === 'narrow' ? !in_[id].length ? `<p class="none">${none}</p>` : id === 'work' ? all_ : '' : ''}</div></section>`
  const at = mine.column || COLUMNS.find(([id]) => in_[id].length)[0]
  return `${w === 'narrow' ? `<div class="several queue" role="radiogroup" aria-label="Column"><i class="plate" data-b="queue" style="left:calc(${COLUMNS.findIndex(it => it[0] === at)} * (25% - 1px) + 2px)"></i>${COLUMNS.map(([id, name]) => `<button class="${id === at ? 'on' : ''}" role="radio" aria-checked="${id === at}" ${press('column', id)}>${name}<span class="digits">${many(id)}</span></button>`).join('')}</div>` : ''}<div class="columns">${COLUMNS.filter(it => w !== 'narrow' || it[0] === at).map(column).join('')}</div>`
}
const VIEWS = { list, board }

/* The switch in the head: two signs, and their words for who hears them or rests on them. */
const switches = () => all.helpers.length ? `<div class="several shows-as" role="radiogroup" aria-label="Show as"><i class="plate" data-b="shows-as" style="left:${S.as === 'list' ? 2 : 36}px"></i>${[['list', 'List'], ['board', 'Board']].map(([id, name]) => `<button class="${S.as === id ? 'on' : ''}" role="radio" aria-checked="${S.as === id}" aria-label="${name}" title="${name}" ${press('as', id)}>${icon(id)}</button>`).join('')}</div>` : ''

/* What changed its place goes there from where it stood. Laid out once, where it ends; only painted elsewhere on the way. */
const LANDS = 'cubic-bezier(0.23, 1, 0.32, 1)', zoomed = () => document.querySelector('.stage').style.zoom || 1
const place = (it, page) => { const a = it.getBoundingClientRect(), p = page.getBoundingClientRect(), z = zoomed(); return { x: (a.left - p.left) / z, y: (a.top - p.top) / z, w: a.width / z, h: a.height / z } }
const seen = (it, at, page) => { const room = place(it.closest('.in, .scrolls') || page, page); return at.y < room.y + room.h && at.y + at.h > room.y && at.h > 0 }
const stood = () => {
  const page = document.querySelector('.page'), was = { k: new Map(), b: new Map(), g: new Map(), fits: document.querySelector('.fits')?.className }
  if (!page) return was
  for (const it of document.querySelectorAll('.fits:not(.fly *) [data-k]')) { const at = place(it, page); was.k.set(it.dataset.k, { it, at, seen: seen(it, at, page) }) }
  for (const it of document.querySelectorAll('.pane [data-b]')) was.b.set(it.dataset.b, { it, at: place(it, page) })
  for (const it of document.querySelectorAll('.fits [data-g]')) was.g.set(it.dataset.g, { it, at: place(it, page) })
  // One that is still on its way sets out again from where it is seen.
  for (const it of document.querySelectorAll('.fly [data-f]')) { const w = was.k.get(it.dataset.f); if (w) { w.at = place(it, page); w.seen = true } }
  return was
}
const glides = (was, opts, same) => {
  const page = document.querySelector('.page'), is = stood(), fly = document.createElement('div'), rooms = {}
  fly.className = 'fly'
  const room = fits => rooms[fits] ??= fly.appendChild(Object.assign(document.createElement('div'), { className: fits }))
  // Its own picture as it is now, painted over the columns on its way: a ticket sets out from where its row stood.
  const flies = (it, fits, key, from, to, fades) => {
    const c = it.cloneNode(true), size = place(it, page); c.removeAttribute('data-k'); c.dataset.f = key; c.querySelectorAll('[data-k]').forEach(it => it.remove())
    const w = it.isConnected ? size : from
    c.style.cssText += `;left:0;top:0;width:${w.w}px;height:${w.h}px`
    room(fits).append(c)
    return c.animate([{ transform: `translate(${from.x}px, ${from.y}px)`, opacity: 1 }, { transform: `translate(${to.x}px, ${to.y}px)`, opacity: fades === 'out' ? 0 : 1 }], { ...opts, fill: 'both' })
  }
  const form = it => it.className.replace(/ ?(over|st-\w+)/g, '')
  page.append(fly)
  for (const [key, n] of is.k) {
    const w = was.k.get(key)
    if (!w || !w.seen && !n.seen) { if (!w) n.it.animate([{ opacity: 0 }, { opacity: 1 }], opts); continue }
    if (Math.abs(w.at.x - n.at.x) + Math.abs(w.at.y - n.at.y) < 1 && form(w.it) === form(n.it)) continue
    const to = flies(n.it, is.fits, key, w.at, n.at)
    n.it.style.visibility = 'hidden'; to.finished.then(() => n.it.style.visibility = '', () => {})
  }
  // One that has no place of its own any more goes to what holds it.
  if (same) for (const [key, w] of was.k) {
    if (is.k.has(key) || !w.seen) continue
    const it = one(key), to = it && [columnOf(it) === 'needs' ? 'needs' : '', 'over-' + it.b, 'done', it.b].map(id => id && document.querySelector(`.fits:not(.fly *) [data-holds="${id}"]`)).find(Boolean)
    if (to) flies(w.it, was.fits, key, w.at, { ...place(to, page) }, 'out')
  }
  for (const [key, n] of is.b) {
    const w = was.b.get(key)
    if (!w) n.it.animate([{ opacity: 0 }, { opacity: 1 }], opts)
    else if (Math.abs(w.at.x - n.at.x) + Math.abs(w.at.y - n.at.y) > 1) n.it.animate([{ transform: `translate(${w.at.x - n.at.x}px, ${w.at.y - n.at.y}px)` }, { transform: 'none' }], opts)
  }
  for (const [key, n] of is.g) { const w = was.g.get(key); w ? n.it.animate([{ height: w.at.h + 'px', transform: `translateY(${w.at.y - n.at.y}px)` }, { height: n.at.h + 'px', transform: 'none' }], opts) : n.it.animate([{ opacity: 0 }, { opacity: 1 }], opts) }
  Promise.allSettled(fly.getAnimations({ subtree: true }).filter(it => it.effect.getTiming().iterations === 1).map(it => it.finished)).then(() => fly.remove())
}
