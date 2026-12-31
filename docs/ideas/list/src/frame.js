// The window around the list, the switches of the drawing, and the pointer and the keys. Of this only the pointer and the keys are to be built.
const face = (() => {
  const half = Math.atan(15.63 / 46), quarter = Math.PI / 2, mix = (a, b, k) => a + (b - a) * k
  const at = [...Array(4)].flatMap((_, i) => [[half, 1], [quarter / 2, .76], [quarter - half, 1], [quarter, .62]].map(([a, r]) => [Math.cos(a + i * quarter) * mix(1, r, .34), Math.sin(a + i * quarter) * mix(1, r, .34)]))
  const to = (a, b, k) => [mix(a[0], b[0], k), mix(a[1], b[1], k)], p = it => it.map(n => (n * 16 + 18).toFixed(2)).join(' ')
  const d = at.map((c, i) => `${i ? 'L' : 'M'}${p(to(c, at[(i + 15) % 16], .5))}Q${p(c)} ${p(to(c, at[(i + 1) % 16], .5))}`).join('') + 'Z'
  return `<svg viewBox="0 0 36 36" width="36" height="36"><path d="${d}" fill="#f5f5f5"/><rect x="11.2" y="14" width="3.7" height="8" rx="1.85" fill="#0b0b0b"/><rect x="21.1" y="14" width="3.7" height="8" rx="1.85" fill="#0b0b0b"/></svg>`
})()
const panel = (lines, over = false) => `<div class="panel window" data-lines="${lines}"><nav class="left ${over ? 'over glass' : ''}" aria-label="Sessions"><button class="nova-tile" tabindex="-1"><span class="nova-face">${face}</span><span class="nova-words"><span class="nova-first"><b>Nova</b></span><span class="nova-says">Say what to do</span></span></button><div class="list-box"><div class="list scrolls soft-end"></div></div><div class="left-rest"></div><div class="settled"></div></nav><div class="abouts" aria-hidden="true"></div></div>`
const answers = it => `<div class="answers">${it.answers.map((says, n) => `<button class="act ${n ? '' : 'likely'}" data-do="answer" data-id="${it.id}" data-n="${n}">${says}</button>`).join('')}</div>`
const talk = () => {
  const it = [...W.all, ...W.settled].find(it => it.front)
  if (!it) return '<div class="column"></div>'
  const busy = works(it)
  return `<div class="column"><p class="mine">${esc(it.name)}, please.</p><p class="said">${esc(it.says)}${/[?.]$/.test(it.says) ? '' : '.'}</p>${it.st === 'asks' ? answers(it) : ''}</div><div class="dock-place">${busy ? `<div class="now-does">${COMB}<span>${ago(it.at)}</span><span>${esc(it.says)}</span></div>` : ''}<div class="say">Say something<div class="with"><span class="icon mid">${ico('plus')}</span><span class="grows"></span><span class="act bare model"><b>Opus 5.6</b><span>High</span></span><span class="icon mid">${ico('hears', 'hears')}</span><span class="send">${busy ? '<i></i>' : ico('send')}</span></div></div><div class="foot-under-box"><span class="foot-number">${isAway(it) ? asleep(it.on) : ico(COMPUTERS[it.on].is)}${COMPUTERS[it.on].name}</span><span class="foot-number">${ico('folder')}${it.project}</span></div></div>`
}
const whole = lines => {
  const narrow = S.window < 640, front = W.all.find(it => it.front)
  return `<div class="window whole ${narrow ? 'narrow' : ''}" style="width:${S.window}px"><header class="top"><div class="places">${narrow ? `<span class="place on">${ico('side')}</span>` : ''}<span class="place">${ico('inbox')}</span><span class="place">${ico('find')}</span></div><div class="tabs">${front ? `<div class="tab-place" style="--wide:${narrow ? 150 : 200}"><div class="tab on"><span class="sign">${picture(front)}</span><span class="fades grows">${esc(front.name)}</span></div></div>` : ''}</div><span class="icon" style="margin-top:9px">${ico('plus')}</span></header>
    ${panel(lines, narrow)}<main class="panes"><div class="pane"><div class="pane-talk">${talk()}</div></div></main>
    <footer class="foot"><div class="foot-yours"><span class="icon mid">${ico('settings')}</span><span class="icon mid">${ico('plug')}</span><span class="icon mid">${ico('usage')}</span></div><span class="foot-space"></span>${narrow ? '' : Object.keys(W.away).filter(on => S.many > 1).map(on => `<span class="foot-number">${asleep(on)}${COMPUTERS[on].nick}</span>`).join('') + `<span class="foot-number">${ico('memory')}8.0 GB</span>`}</footer></div>`
}
const NAMES = { 1: ['One', 'One line, and a card.'], 2: ['Two', 'Rows that breathe.'], 3: ['Three', 'Three lines, and the same card.'] }
const sheet = () => `<div class="sheet">${Object.entries(NAMES).map(([lines, [name, tells]]) => `<section><h2>${name}</h2><p class="tells">${tells}</p>${panel(lines)}</section>`).join('')}</div>`

const oneOf = (key, name, its) => `<div class="one-of" role="group" aria-label="${name}"><em>${name}</em>${its.map(([is, says]) => `<button data-set="${key}" data-to="${is}" class="${String(S[key]) === String(is) ? 'on' : ''}" aria-pressed="${String(S[key]) === String(is)}">${says ?? is}</button>`).join('')}</div>`
const bar = () => `<div class="bar"><div>${oneOf('show', 'Show', SHOWS)}${S.show === 'window' ? oneOf('lines', 'Lines per session', Object.entries(NAMES).map(([n, it]) => [n, it[0]])) : ''}</div><div>${oneOf('many', 'Sessions', [[0], [1], [8], [25], [60]])}${oneOf('list', 'List', [[240], [280], [340]])}${S.show === 'window' ? oneOf('window', 'Window', [[480], [860], [1440]]) : ''}${oneOf('look', 'Look', [['night', 'Night'], ['black', 'Ultra black'], ['dusk', 'Dusk']])}</div>
  <div class="acts-bar"><em>One session</em><button class="does" data-play="next">${step < STEPS.length ? 'Next: ' + STEPS[step].says : 'Again from the start'}</button><button data-play="all">Play it all</button><em></em><button data-play="cellar">${W.away.cellar ? 'Cellar comes back' : 'Cellar goes away'}</button><button data-play="slow" class="${S.slow ? 'on' : ''}">Slow</button></div></div>`
const page = () => {
  document.documentElement.className = [S.look, S.still ? 'still' : ''].join(' ').trim()
  document.body.style.setProperty('--left-wide', S.list + 'px'); document.body.style.setProperty('--list-wide', S.list + 'px'); document.body.style.setProperty('--theirs', '0px')
  document.body.innerHTML = (S.bare ? '' : bar()) + `<div class="stage">${S.show === 'window' ? whole(S.lines) : sheet()}</div>`
  if (!S.bare && S.show === 'window') document.querySelector('.stage').style.zoom = Math.min(1, (innerWidth - 40) / S.window)
  for (const k in LISTS) { LISTS[k].over = false; LISTS[k].card = null }
  document.querySelectorAll('.panel').forEach(it => draws(list(it.dataset.lines), false))
}
const rebar = () => { const it = document.querySelector('.bar'); if (it) it.outerHTML = bar() }
const goesOn = () => {
  if (step >= STEPS.length) { starts(); return page() }
  STEPS[step].does()
  step++; all(true); rebar()
}
let plays = 0
const acts = { next: goesOn, slow: () => { S.slow = !S.slow; rebar() }, cellar: () => { W.away.cellar ? delete W.away.cellar : W.away.cellar = now(); all(true); rebar() }, all: () => { starts(); page(); clearInterval(plays); plays = setInterval(() => { goesOn(); if (step >= STEPS.length) clearInterval(plays) }, S.slow ? 3000 : 1500) } }
// What the person does goes on also when they did a step of the story themselves: then that step has nothing left to do.
addEventListener('click', ev => {
  const it = ev.target.closest('[data-do], [data-set], [data-play]'); if (!it) return
  if (it.dataset.play) { if (it.dataset.play !== 'slow') clearInterval(plays); return acts[it.dataset.play]() }
  if (it.dataset.set) { const { set, to } = it.dataset; S[set] = isNaN(+to) ? to : +to; if (set === 'many') { clearInterval(plays); starts() } page(); return history.replaceState(null, '', '#' + new URLSearchParams({ show: S.show, lines: S.lines, many: S.many, list: S.list, window: S.window, look: S.look })) }
  const at = it.closest('.panel'), L = at && list(at.dataset.lines), what = it.dataset.do
  does[what](it.dataset, L)
  if (!L) return all(true)
  // Nobody else moves under the pointer. What the person moved, folded or brought back goes at once.
  document.querySelectorAll('.panel').forEach(p => { const o = list(p.dataset.lines), was = o.over; if (o === L && NOW.has(what)) o.over = false; draws(o); o.over = was })
  document.querySelectorAll('.pane-talk').forEach(it => it.innerHTML = talk())
  if (L.shows) { sees(at, at.querySelector(`[data-k="${L.shows}"]`)); L.shows = null }
})
const sees = (at, line) => { const box = at.querySelector('.list'), top = line.offsetTop, end = top + line.offsetHeight + 34; if (top < box.scrollTop) box.scrollTop = top; else if (end > box.scrollTop + box.clientHeight) box.scrollTop = end - box.clientHeight }

/* The pointer: `over`, `moved` and `out` of card.rs. */
const rowAt = it => { const line = it.closest?.('.line.holds'); return line?.querySelector('.what')?.dataset.id }
document.addEventListener('pointerover', ev => {
  const p = ev.target.closest?.('.panel'); if (!p) return
  const L = list(p.dataset.lines); L.over ||= true
  const id = rowAt(ev.target)
  if (!id) { L.on = null; return closes(L) }
  if (id === L.pressed) return
  L.pressed = null; if (L.on?.id !== id) wants(L, id, 'row')
})
document.addEventListener('pointermove', ev => { const p = ev.target.closest?.('.panel'), L = p && list(p.dataset.lines); if (L?.on && !L.card && performance.now() - L.went >= NEXT_ONE && L.due) wants(L, L.on.id, L.on.from) })
document.addEventListener('pointerout', ev => {
  const p = ev.target.closest?.('.panel'); if (!p || p.contains(ev.relatedTarget)) return
  const L = list(p.dataset.lines); L.on = L.pressed = null; closes(L)
  if (L.over) { L.over = false; draws(L) }
})
// After a press it comes with the next session.
document.addEventListener('pointerdown', ev => { const p = ev.target.closest?.('.panel'); if (!p) return; const L = list(p.dataset.lines); closes(L); L.due = 0; L.went = -1e9; L.pressed = rowAt(ev.target); L.on = null })
// One that lies still for 2 s means to press nothing: `LIES` of press.rs. From then on all find their places.
let lies = 0
document.addEventListener('pointermove', ev => { const p = ev.target.closest?.('.panel'); clearTimeout(lies); if (!p) return; const L = list(p.dataset.lines); L.over = true; lies = setTimeout(() => { if (L.over) { L.over = false; draws(L) } }, 2000) })
document.addEventListener('scroll', ev => { const p = ev.target.closest?.('.panel'); if (!p || !ev.target.matches('.list')) return; const L = list(p.dataset.lines); if (L.card && L.card.from !== 'keys') closes(L) }, true)

/* The keys. Tab comes to the list once, and the arrows go through it. Its card comes with the row that they are at. */
addEventListener('keydown', ev => {
  const p = ev.target.closest?.('.panel'); if (!p) return
  const L = list(p.dataset.lines), rows = [...p.querySelectorAll('.list .what, .list .head:not([disabled]), .settled .head, .settled .what')], n = rows.indexOf(ev.target.closest('.line')?.querySelector('.what') || ev.target)
  const to = it => { if (!it) return; ev.preventDefault(); it.focus({ preventScroll: true }); const line = it.closest('.list .line'); if (line) sees(p, line); closes(L); if (it.matches('.what')) card(L, it.dataset.id, 'keys') }
  const can = [...ev.target.closest('.line')?.querySelectorAll('.can button') || []], at = can.indexOf(ev.target)
  if (ev.key === 'ArrowDown') to(rows[n + 1])
  else if (ev.key === 'ArrowUp') to(rows[n - 1])
  else if (ev.key === 'Home') to(rows[0])
  else if (ev.key === 'End') to(rows.at(-1))
  else if (ev.key === 'ArrowRight' && can[at + 1]) { ev.preventDefault(); can[at + 1].focus() }
  else if (ev.key === 'ArrowLeft' && at >= 0) { ev.preventDefault(); (can[at - 1] || rows[n]).focus() }
  else if (ev.key === 'Escape') closes(L)
})
document.addEventListener('focusout', ev => { const p = ev.target.closest?.('.panel'), L = p && list(p.dataset.lines); if (L?.card?.from === 'keys' && !p.contains(ev.relatedTarget) && ev.relatedTarget) closes(L) })
addEventListener('resize', () => page())
starts(); page()
if (!S.still) setInterval(() => document.querySelectorAll('[data-at]').forEach(it => { const t = 'now' in it.dataset && now() - it.dataset.at < MIN ? 'now' : ago(+it.dataset.at); if (it.textContent !== t) it.textContent = t }), 1000)
