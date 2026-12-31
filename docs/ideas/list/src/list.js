// The list at the side as it is decided. One line and a card; two lines, and rows that breathe; three lines and the same card.
// No Yes and No anywhere in it: a press on a row goes to where one answers.
const q = new URLSearchParams(location.hash.slice(1))
const S = { show: q.get('show') || SHOWS[0][0], lines: +(q.get('lines') || 2), many: +(q.get('many') || 25), list: +(q.get('list') || 280), window: +(q.get('window') || 1440), look: q.get('look') || 'night', slow: false, bare: q.has('bare'), still: q.has('still') }
let W, step = 0
const LISTS = {}
const starts = () => { W = world(S.many); step = 0; for (const k in LISTS) delete LISTS[k] }
const of = id => W.all.find(it => it.id === id) || W.settled.find(it => it.id === id)
const esc = it => it.replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c])
const isAway = it => !!W.away[it.on], calls = it => ['asks', 'wrong', 'new'].includes(it.st)
const works = it => it.st === 'work' && !isAway(it)
const settles = id => { const n = W.all.findIndex(it => it.id === id); if (n < 0) return; const [it] = W.all.splice(n, 1); W.settled.unshift({ ...it, st: 'settled', at: now(), helpers: 0, pinned: false, front: it.front }) }

/* Signs. */
const own = (svg, what) => (svg.match(new RegExp(`^<svg[^>]* ${what}="([^"]*)"`)) || [])[1]
const ico = (name, more = '') => SIGNS[name].replace('<svg ', `<svg aria-hidden="true" class="ico ${more}" style="stroke:${own(SIGNS[name], 'stroke') || 'none'};stroke-width:${own(SIGNS[name], 'stroke-width') || 0}" `)
const hexagon = (x, y, half) => [...Array(6)].map((_, i) => `${((x + half * Math.cos(i * Math.PI / 3 - Math.PI / 2)) * 14).toFixed(2)},${((y + half * Math.sin(i * Math.PI / 3 - Math.PI / 2)) * 14).toFixed(2)}`).join(' ')
const COMB = `<svg class="glyph comb" aria-hidden="true" viewBox="0 0 14 14" width="14" height="14" fill="currentColor">${[...Array(6)].map((_, i) => { const a = (i + .5) * Math.PI / 3; return `<polygon style="--n:${i}" points="${hexagon(.5 + .335 * Math.sin(a), .5 - .335 * Math.cos(a), .158)}"/>` }).join('')}<polygon class="mid" points="${hexagon(.5, .5, .158)}"/></svg>`
const picture = it => it.st === 'asks' ? ico('asks') : it.st === 'wrong' ? ico('wrong') : it.st === 'new' ? ico('done') : it.st === 'waits' ? ico('waits') : it.st === 'limit' ? ico('limit') : works(it) ? COMB : ico('rests', 'idle')
const LIGHT = it => it.st === 'asks' ? 'asks' : it.st === 'wrong' ? 'wrong' : it.st === 'new' ? 'ready' : works(it) ? 'busy' : ['waits', 'limit'].includes(it.st) ? 'read holds-on' : 'read'
// How it stands, in the words of `Entry::stands` and `words::sign`.
const WORD = it => isAway(it) && ['work', 'rests'].includes(it.st) ? 'Away' : it.halted ? 'Stopped' : { asks: 'Needs you', wrong: 'Failed', new: 'Done', work: 'Working', waits: it.says, limit: it.says, rests: 'Done, seen', settled: 'Settled' }[it.st]
const stands = it => it.st === 'settled' ? '' : `<span class="stands">${picture(it)}</span>`
const who = ([sign, ink]) => `<span class="who" style="--who:var(--helper-${ink})">${ico('cell', 'under')}${ico('cell', 'whole')}${ico(sign, 'drawn')}</span>`
// Small signs, one over the edge of the other. From five on three, and how many more.
const crew = n => !n ? '' : `<span class="crew" title="${n} helpers">${HELPS.slice(0, n > 4 ? 3 : n).map(who).join('')}${n > 4 ? `<small class="digits">+${n - 3}</small>` : ''}</span>`
const asleep = on => `<span class="gone-is" title="${COMPUTERS[on].nick} is away, last seen ${ago(W.away[on])} ago">${ico(COMPUTERS[on].is)}${ico('away', 'gone-mark')}</span>`

/* Words. */
const ago = at => { const s = Math.max(0, Math.floor((now() - at) / 1000)), m = Math.floor(s / 60), h = Math.floor(m / 60); return s < 60 ? `${s} s` : m < 60 ? `${m} min` : h < 24 ? `${h} h` : `${Math.floor(h / 24)} d` }
// At a limit the time says until when, and one that was stopped says that.
const endsAt = it => it.st === 'work' && isAway(it) ? W.away[it.on] : it.at
// As `clock::short` and `clock::brief`: what works counts its seconds, all else begins with "now".
const short = (it, at) => it.st !== 'work' && now() - at < MIN ? 'now' : ago(at)
const since = it => it.st === 'limit' || it.halted ? `<span class="end">${it.halted ? 'Stopped' : it.says}</span>` : `<span class="end digits" data-at="${endsAt(it)}"${it.st === 'work' ? '' : ' data-now'}>${short(it, endsAt(it))}</span>`

/* A row. Today's own parts and classes, so that Nova's sheets draw it. */
// Of a computer that is away there is only its sign, which `row` puts at the end, and which begins the last of three lines: `signs::gone` says no name either.
const far = it => isAway(it) ? '' : `<span class="far">${ico(COMPUTERS[it.on].is)}<span class="far-name">${COMPUTERS[it.on].nick}</span></span>`
const unsent = it => it.unsent && !it.front ? `<span class="unsent" title="Words are not sent yet">${ico('pencil')}</span>` : ''
const named = (it, more = '') => `<span class="first"><span class="name grows fades">${esc(it.name)}</span>${more}${since(it)}</span>`
const second = (says, wants, more = '') => `<span class="works-in"><span class="grows where-it-works"><span class="${wants ? 'wants' : ''} fades">${esc(says)}</span></span>${more}</span>`
// `inside`: its lines. `tall`: how high it is; without it as high as what is in it, and at least `min`.
const row = (it, tall, inside, { more = '', min = 0 } = {}) => {
  const settled = it.st === 'settled'
  return `<div class="line holds ${tall ? '' : 'as-high'}" style="--tall:${tall || 36}"><div class="session ${LIGHT(it)} ${it.front ? 'on' : ''} ${isAway(it) && tall !== 76 ? 'sleeps' : ''} ${more}"${min ? ` style="min-height:${min}px"` : ''}><button class="what" tabindex="-1" data-do="open" data-id="${it.id}" ${it.front ? 'aria-current="page"' : ''} aria-label="${esc([it.name, WORD(it), calls(it) ? it.says : '', it.helpers ? it.helpers + ' helpers' : '', it.project, COMPUTERS[it.on].name + (isAway(it) ? ' is away' : '')].filter(Boolean).join(', '))}">${stands(it)}${inside}</button>${isAway(it) && tall !== 76 ? `<span class="moon">${asleep(it.on)}</span>` : ''}<div class="can">${settled ? '' : `<button class="icon mid" tabindex="-1" data-do="pin" data-id="${it.id}" title="${it.pinned ? 'Unpin' : 'Pin'}" aria-label="${it.pinned ? 'Unpin' : 'Pin'} ${esc(it.name)}">${ico(it.pinned ? 'pinned' : 'pin')}</button>`}<button class="icon mid" tabindex="-1" data-do="${settled ? 'back' : 'settle'}" data-id="${it.id}" title="${settled ? 'Bring back' : 'Settle'}" aria-label="${settled ? 'Bring back' : 'Settle'} ${esc(it.name)}">${ico('settle')}</button></div></div></div>`
}

/* One line: the sign, the name, who helps, the time. */
const one = (it, min = 0, breathes = false) => row(it, breathes ? 0 : 36, named(it, unsent(it) + crew(it.helpers)), { more: 'has-1', min })
/* Three lines: the project and how it stands, the name, the computer with who helps and the time. For whom one waits has the
   whole line, or of the project a letter or two would be left. */
const word = it => ['asks', 'wrong', 'new', 'waits'].includes(it.st) ? `<span class="how ${it.st === 'waits' ? 'fades' : ''}">${esc(WORD(it))}</span>` : ''
const three = it => row(it, 76, `<span class="works-in">${it.st === 'waits' ? '' : `<span class="grows fades">${it.project}</span>`}${word(it)}</span><span class="first"><span class="name grows fades">${esc(it.name)}</span></span><span class="works-in at-foot">${isAway(it) ? `<span class="far">${asleep(it.on)}</span>` : far(it)}<span class="grows"></span>${unsent(it)}${crew(it.helpers)}${since(it)}</span>`, { more: 'has-3' })
/* Two lines, and the row breathes: one line for what rests, two for what works or came, and the whole question. */
const natural = it => it.st === 'asks' ? 'whole' : it.st === 'waits' || calls(it) || works(it) ? 'two' : 'one'
const SIZE = { one: 0, two: 1, whole: 2 }
const breath = (it, L) => {
  // While the pointer is in the list a row keeps its height: what has no room yet waits, and what needs less leaves the room.
  const was = L.over && L.kind[it.id], own = natural(it), kind = was && SIZE[was] < SIZE[own] ? was : own, min = was ? L.high[it.id] : 0
  L.now[it.id] = was || own
  if (kind === 'one') return one(it, min, true)
  if (kind === 'whole') return row(it, 0, named(it, unsent(it)) + `<span class="asks-whole ${min && min < 70 ? 'cut' : ''}">${esc(it.says)}</span>`, { min, more: 'has-2' })
  const about = calls(it) || it.st === 'waits' ? second(it.says, calls(it), unsent(it) + (calls(it) ? '' : crew(it.helpers))) : second(it.project, false, unsent(it) + crew(it.helpers) + far(it))
  return row(it, 0, named(it) + about, { min, more: 'has-2' })
}

/* Heads. No sign and no letter before a name. */
const plus = `<span class="icon mid over" title="New session">${ico('plus')}</span>`
const head = (key, name, its, L, { more = '', end = '', still = false } = {}) => {
  const shut = L.shut.has(key), asks = its.filter(it => it.st === 'asks').length
  return `<div class="line heads ${more}"><button class="head" tabindex="-1" ${still ? 'disabled' : `data-do="fold" data-id="${key}" aria-expanded="${!shut}"`}><span>${name}</span>${still ? '' : `<i class="turns-open ${shut ? '' : 'open'}">${ico('right')}</i>`}<span class="grows"></span>${end || (still || !its.length ? '' : `<span class="count digits ${shut && asks ? 'waits' : ''}">${shut && asks ? asks === 1 ? '1 needs you' : asks + ' need you' : its.length}</span>`)}</button>${its.length ? '' : plus}</div>`
}

/* The order. A row stands where it was begun, the newest on top, and only the person moves it. Those that they pinned stand as
   today: over all groups, in the order in which they were made. */
const places = (L, its, pinned) => {
  const way = [...its].sort((a, b) => pinned ? a.made - b.made : b.made - a.made)
  if (!L.over) return way
  // While the pointer is in the list nobody changes places, and what is new comes when that is over.
  const had = id => L.order.indexOf(id)
  return way.filter(it => had(it.id) >= 0).sort((a, b) => had(a.id) - had(b.id))
}
/* Who of Default is there before "more" is chosen as today, by how much it needs the person. Who was there once stays. */
const RANK = it => ({ asks: 0, wrong: 2, new: 3, work: 4, waits: 6, limit: 7 })[it.st] ?? 8, FEW = 8
const some = (L, its) => {
  if (L.over && L.order.includes('g-more')) return its.filter(it => L.order.includes(it.id))
  if (L.more || its.length <= FEW + 1) return its
  const there = its.filter(it => L.seen.has(it.id) || RANK(it) <= 4)
  const rest = its.filter(it => !there.includes(it)).sort((a, b) => RANK(a) - RANK(b) || b.at - a.at)
  const all = [...there, ...rest.slice(0, Math.max(0, FEW - there.length))]
  if (all.length >= its.length - 1) return its
  all.forEach(it => L.seen.add(it.id))
  return its.filter(it => all.includes(it))
}
const grouped = L => {
  const draw = it => DRAWS[L.lines](it, L), out = [], pinned = places(L, W.all.filter(it => it.pinned), true)
  if (pinned.length) out.push(['pinned', head('pinned', 'Pinned', pinned, L, { still: true })], ...pinned.map(it => [it.id, draw(it)]))
  for (const [key, name] of Object.entries(GROUPS)) {
    const all = W.all.filter(it => !it.pinned && it.group === key), its = L.shut.has(key) ? all : places(L, all), there = key === 'd' ? some(L, its) : its
    if (!all.length && key !== 'd') continue
    out.push(['g-' + key, head(key, name, all, L)])
    if (L.shut.has(key)) continue
    out.push(...there.map(it => [it.id, draw(it)]))
    if (key === 'd' && (there.length < its.length || L.more || L.over && L.order.includes('g-more'))) out.push(['g-more', `<div class="line"><button class="head in-default" tabindex="-1" data-do="more"><span>${L.more ? 'Show less' : `Show ${all.length - there.length} more`}</span></button></div>`])
  }
  return out
}
const DRAWS = { 1: it => one(it), 2: breath, 3: three }
const list = lines => LISTS[lines] ??= { lines: +lines, shut: new Set(), seen: new Set(), more: false, rest: false, restAll: false, over: false, order: [], kind: {}, high: {}, now: {}, card: null, on: null, went: -1e9 }

/* Put on the page. What was there stays the same node, and goes from where it was to where it is. */
const node = html => { const t = document.createElement('template'); t.innerHTML = html; return t.content.firstElementChild }
const LANDS = 'cubic-bezier(0.23, 1, 0.32, 1)', calm = () => S.still || matchMedia('(prefers-reduced-motion: reduce)').matches
const opts = () => ({ duration: S.slow ? 1600 : 160, easing: LANDS })
const same = (box, its) => {
  const had = new Map([...box.children].filter(it => it.dataset.k).map(it => [it.dataset.k, it]))
  let at = box.firstElementChild
  for (const [k, html] of its) {
    let it = had.get(k)
    if (!it || it.html !== html) { const n = node(html); n.dataset.k = k; n.html = html; if (it) { if (at === it) at = n; it.replaceWith(n) } it = n } 
    had.delete(k)
    if (at === it) at = it.nextElementSibling; else box.insertBefore(it, at)
  }
  had.forEach(it => it.remove())
}
const draws = (L, moves = true) => {
  const panel = document.querySelector(`.panel[data-lines="${L.lines}"]`), box = panel?.querySelector('.list')
  if (!box) return
  const keeps = moves; moves = moves && !calm()
  const before = keeps && new Map([...box.children].map(it => [it.dataset.k, { y: it.offsetTop, h: it.offsetHeight, it }])), rolled = box.scrollTop, frame = panel.getBoundingClientRect()
  const focus = document.activeElement?.closest?.('.panel') === panel && document.activeElement.closest('[data-k]')?.dataset.k
  L.now = {}
  same(box, grouped(L))
  L.kind = L.now
  const lines = [...box.children]
  L.order = lines.map(it => it.dataset.k)
  if (!L.over) L.high = Object.fromEntries(lines.map(it => [it.dataset.k, it.firstElementChild.offsetHeight]))
  // What stands in sight stays in sight: what grows above it goes up.
  if (before && rolled > 0) { const held = lines.find(it => before.has(it.dataset.k) && before.get(it.dataset.k).y >= rolled); if (held) box.scrollTop = rolled + held.offsetTop - before.get(held.dataset.k).y }
  const settled = panel.querySelector('.settled'), restWas = settled.querySelector('.rest')?.offsetHeight || 0
  settled.innerHTML = `<button class="head" tabindex="-1" data-do="rest" aria-expanded="${L.rest}"><span>Settled</span><i class="turns-open ${L.rest ? 'open' : ''}">${ico('right')}</i><span class="grows"></span><span class="count digits">${W.settled.length || ''}</span></button>${L.rest ? `<div class="rest-place"><div class="rest scrolls">${W.settled.slice(0, L.restAll ? 99 : 5).map(it => L.lines === 3 ? three(it) : one(it)).join('')}${W.settled.length > 5 && !L.restAll ? `<button class="head" tabindex="-1" data-do="rest-all">Show ${W.settled.length - 5} more</button>` : ''}</div></div>` : ''}`
  if (moves) {
    const by = box.scrollTop - rolled, seen = y => y > box.scrollTop - 90 && y < box.scrollTop + box.clientHeight + 20
    for (const it of lines) {
      const was = before.get(it.dataset.k)
      if (!was) { if (seen(it.offsetTop)) it.animate([{ opacity: 0 }, { opacity: 1 }], opts()); continue }
      const y = was.y - it.offsetTop + by
      if (Math.abs(y) > .5 && (seen(it.offsetTop) || seen(was.y + by))) { it.style.zIndex = 1 + Math.min(900, Math.round(Math.abs(y))); it.classList.add('moves'); it.animate([{ transform: `translateY(${y}px)` }, { transform: 'none' }], opts()).finished.then(() => { it.classList.remove('moves'); it.style.zIndex = '' }, () => {}) }
      // What it said before goes under those that come up.
      if (was.h > it.offsetHeight + 1) { const g = was.it.isConnected ? null : was.it; if (g) { g.classList.add('ghost'); g.removeAttribute('data-k'); g.style.top = was.y - 0 + 'px'; box.append(g); g.animate([{ opacity: 1 }, { opacity: 0 }], opts()).finished.then(() => g.remove(), () => g.remove()) } }
    }
    for (const [k, was] of before) if (!lines.some(it => it.dataset.k === k) && seen(was.y) && k && !k.includes('-')) {
      // One that is settled is seen to go to where it is now.
      const down = W.settled.some(it => it.id === k), to = settled.getBoundingClientRect(), g = was.it
      g.classList.add('flies'); g.removeAttribute('data-k'); panel.append(g)
      const b = box.getBoundingClientRect(), z = zoomed(), y = (b.top - frame.top) / z + was.y - rolled
      const end = down ? (to.top - frame.top) / z - 8 : y
      g.animate([{ transform: `translateY(${y}px)`, opacity: 1 }, { transform: `translateY(${end}px)`, opacity: 0 }], opts()).finished.then(() => g.remove(), () => g.remove())
    }
    const rest = settled.querySelector('.rest'), grew = (rest?.offsetHeight || 0) - restWas
    if (rest && !restWas) settled.animate([{ transform: `translateY(${grew}px)` }, { transform: 'none' }], opts())
  }
  if (focus) { const it = box.querySelector(`[data-k="${focus}"] .what`); it?.focus({ preventScroll: true }) }
  const stop = box.querySelector('.session.on > .what') || box.querySelector('.what'); if (stop) stop.tabIndex = 0
  if (L.card) card(L, L.card.id, L.card.from)
}
const zoomed = () => +document.querySelector('.stage')?.style.zoom || 1
const all = moves => { document.querySelectorAll('.panel').forEach(it => draws(list(it.dataset.lines), moves)); document.querySelectorAll('.pane-talk').forEach(it => it.innerHTML = talk()) }


/* The card. It says all that the row leaves out, and there is nothing to press in it: the pointer goes through it. The times are
   those of card.rs. */
const AFTER = 300, NEXT_ONE = 400, LEAST = 180
const panelOf = L => document.querySelector(`.panel[data-lines="${L.lines}"]`)
// Beside the list, as wide as there is room. With less than 180 there is none.
const roomFor = () => S.show === 'window' && S.window < 640 ? Math.min(280, S.window - S.list - 20) : 280
const fact = (sign, says) => says ? `<p><span class="about-sign">${sign}</span><span class="about-says">${esc(says)}</span></p>` : ''
const card = (L, id, from) => {
  const panel = panelOf(L), it = of(id), box = panel.querySelector('.abouts'), line = panel.querySelector(`[data-k="${id}"], .settled [data-id="${id}"]`)
  if (!it || !line || roomFor() < LEAST) return closes(L)
  const had = box.querySelector('.about:not(.goes)'), ends = endsAt(it), asks = it.st === 'asks'
  const state = `<p class="about-stands ${LIGHT(it)}"><span class="about-mark">${it.st === 'settled' ? '' : picture(it)}</span><span class="how">${WORD(it)}</span><span class="grows"></span>${it.st === 'limit' ? '' : `<span class="digits" data-at="${ends}"${it.st === 'work' ? '' : ' data-now'}>${short(it, ends)}</span>`}</p>`
  const says = it.st === 'waits' || it.st === 'limit' || it.st === 'settled' ? '' : `<p class="${asks ? 'about-asks' : 'about-does'} ${it.st === 'wrong' ? 'broke' : ''}">${esc(it.says)}</p>`
  const crowd = it.helpers ? `<div class="about-crew">${HELPS.slice(0, it.helpers > 5 ? 4 : it.helpers).map(h => `<p>${who(h)}<span class="fades">${h[2]}</span><span>${h[3]}</span></p>`).join('')}${it.helpers > 5 ? `<p><span class="who"></span><span class="fades">${it.helpers - 4} more</span></p>` : ''}</div>` : ''
  const facts = fact(ico('folder'), it.project) + (isAway(it) ? fact(asleep(it.on), `${COMPUTERS[it.on].nick}, away for ${ago(W.away[it.on])}`) : fact(ico(COMPUTERS[it.on].is), COMPUTERS[it.on].name)) + fact(ico('claude'), 'Opus 5.6, High') + fact(ico('diff'), it.wrote) + (it.unsent && !it.front ? fact(ico('pencil'), 'Words are not sent yet') : '')
  const html = `<p class="about-name">${esc(it.name)}</p>${it.asked ? `<p class="about-asked">${esc(it.asked)}</p>` : ''}${state}${says}${crowd}<div class="about-facts">${facts}</div>`
  if (had && had.html === html && had.dataset.of === id) return
  const was = had && { y: had.offsetTop, h: had.offsetHeight }, moved = !had || had.dataset.of !== id
  L.card = { id, from }
  const a = had || node('<div class="glass about"></div>'); a.html = html; a.dataset.of = id; a.innerHTML = `<div class="about-in">${html}</div>`
  if (!had) box.append(a)
  box.style.width = roomFor() + 'px'
  const z = zoomed(), p = panel.getBoundingClientRect(), r = line.getBoundingClientRect(), y = (r.top - p.top) / z
  a.style.top = Math.max(0, Math.min(y, p.height / z - a.offsetHeight - 8)) + 'px'
  if (calm() || from === 'keys') return
  if (!was) a.animate([{ transform: 'translateX(-28px)', opacity: 0 }, { transform: 'none', opacity: 1 }], opts())
  else {
    if (Math.abs(was.y - a.offsetTop) > .5 || was.h !== a.offsetHeight) a.animate([{ transform: `translateY(${was.y - a.offsetTop}px)`, height: was.h + 'px' }, { transform: 'none', height: a.offsetHeight + 'px' }], opts())
    if (moved) a.firstElementChild.animate([{ opacity: 0 }, { opacity: 1 }], opts())
  }
}
const closes = L => {
  clearTimeout(L.due); if (L.card) L.went = performance.now(); L.card = null
  const a = panelOf(L)?.querySelector('.about:not(.goes)'); if (!a) return
  if (calm()) return a.remove()
  a.classList.add('goes'); a.animate([{ opacity: 1 }, { opacity: 0 }], { duration: S.slow ? 600 : 60, fill: 'forwards' }).finished.then(() => a.remove(), () => a.remove())
}
// It comes when the pointer lies still for 300 ms, and at the next row at once.
const wants = (L, id, from) => { L.on = { id, from }; clearTimeout(L.due); if (L.card || performance.now() - L.went < NEXT_ONE) return card(L, id, from); L.due = setTimeout(() => card(L, id, from), AFTER) }

/* What one can do. */
const does = {
  open: ({ id }, L) => { const it = of(id); if (it.st === 'new') it.st = 'rests'; goesTo(id); if (L) { closes(L); L.went = -1e9 } },
  answer: ({ id, n }) => { const it = of(id); Object.assign(it, { st: 'work', at: now(), says: `Goes on: ${it.answers[n]}` }) },
  settle: ({ id }, L) => { settles(id); L && closes(L) },
  // Back to where it stood: by when it was begun.
  back: ({ id }, L) => { const n = W.settled.findIndex(it => it.id === id), [it] = W.settled.splice(n, 1); W.all.push({ answers: ['Yes', 'No'], ...it, st: 'rests' }); if (L) { L.seen.add(id); L.shut.delete(it.group); L.shows = id } },
  pin: ({ id }) => { const it = of(id); it.pinned = !it.pinned },
  fold: ({ id }, L) => L.shut.has(id) ? L.shut.delete(id) : L.shut.add(id),
  rest: (_, L) => { L.rest = !L.rest; L.restAll = false },
  'rest-all': (_, L) => { L.restAll = true },
  more: (_, L) => { L.more = !L.more },
}
const NOW = new Set(['back', 'pin', 'fold', 'more'])
