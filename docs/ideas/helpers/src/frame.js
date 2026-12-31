// The window around the page and the switches of the drawing. Nothing of this is to be built.
const beside = () => S.wide === 1440 && !!mine.open
const fitsIn = () => beside() || S.wide === 480 ? 'narrow' : S.wide === 860 ? 'middle' : 'wide'
const talk = () => {
  const it = mine.open && one(mine.open)
  if (!it) return ''
  return `<section class="its" data-its="${it.id}"><div class="its-head"><button class="icon mid" ${press('shut')} aria-label="Back to the ${S.as}" title="Back to the ${S.as}">${icon('back')}</button>${sign(it)}<b class="fades">${esc(it.name)}</b>${goes(it) ? `<button class="act bare" ${press('stop', it.id)}>Stop</button>` : ''}</div><div class="how">${model(it)}${where(it)}<span class="time digits">${it.from ? `${hour(it.from)}, ${took({ ...it, st: it.st === 'asks' ? 'work' : it.st })}` : ''}</span></div>
    <div class="talk"><p class="bubble">${esc(it.name)}. It is a part of: ${esc(batch(it.b).name)}.</p>${it.st === 'wait' ? `<p>It begins when ${esc(one(it.after).name)} is done.</p>` : `<p class="steps">Read 6 files, ran 3 commands</p><p>${it.st === 'work' ? `<span class="shines">${esc(it.says)}</span>` : esc(it.says) + (it.st === 'asks' ? '' : '.')}</p>`}${calls(it) ? `<span class="acts">${answers(it)}</span>` : ''}</div><div class="say"><span>Say something</span><span class="send">${icon('send')}</span></div></section>`
}
const FACE = (() => {
  const half = Math.atan(15.63 / 46), quarter = Math.PI / 2, mix = (a, b, k) => a + (b - a) * k
  const at = [...Array(4)].flatMap((_, i) => [[half, 1], [quarter / 2, .76], [quarter - half, 1], [quarter, .62]].map(([a, r]) => [Math.cos(a + i * quarter) * mix(1, r, .34), Math.sin(a + i * quarter) * mix(1, r, .34)]))
  const to = (a, b, k) => [mix(a[0], b[0], k), mix(a[1], b[1], k)], p = it => it.map(n => (n * 16 + 18).toFixed(2)).join(' ')
  const d = at.map((c, i) => `${i ? 'L' : 'M'}${p(to(c, at[(i + 15) % 16], .5))}Q${p(c)} ${p(to(c, at[(i + 1) % 16], .5))}`).join('') + 'Z'
  return `<svg viewBox="0 0 36 36" width="36" height="36"><path d="${d}" fill="#f5f5f5"/><rect x="11.2" y="14" width="3.7" height="8" rx="1.85" fill="#0b0b0b"/><rect x="21.1" y="14" width="3.7" height="8" rx="1.85" fill="#0b0b0b"/></svg>`
})()
const nova = () => {
  const w = S.wide, asks = all.helpers.some(it => it.st === 'asks'), busy = all.helpers.find(it => it.st === 'work')
  const mark = asks ? `<span class="sign s-asks">${icon('asks')}</span>` : busy ? sign(busy) : all.helpers.length ? `<span class="sign s-new">${icon('done')}</span>` : '<span class="sign"><i class="dot"></i></span>'
  const session = (name, time, second, on) => `<div class="session ${on ? 'front' : ''}">${on ? mark : '<span class="sign"><i class="dot"></i></span>'}<span class="fades">${name}</span><small>${time}</small><small class="fades ${on && asks ? 'calls' : ''}">${second}</small></div>`
  return `<div class="nova w${w}"><header class="top">${w === 1440 ? '' : `<span class="place">${icon('side')}</span>`}<span class="place">${icon('inbox')}</span><span class="place">${icon('find')}</span><span class="tab">${mark}<span class="fades">Spring at the shop</span>${icon('x', 'cross')}</span><span class="icon">${icon('plus')}</span></header>
    ${w === 1440 ? `<nav class="left"><div class="tile">${FACE}<span><b>Nova</b><span>Say what to do</span></span></div><p class="group">Default<span>4</span></p>${session('Spring at the shop', 'now', asks ? '1 needs you' : 'Shop', true)}${session('Opening hours', '25 min', 'Website')}${session('Labels for the honey jars', '2 h', 'Shop')}${session('Tax for the last quarter', '1 d', 'Accounts')}</nav>` : ''}
    <main class="pane"><div class="head">${w === 480 ? `<span class="act bare">${icon('back')}Spring</span>` : ''}<span class="tool">${icon('users')}Helpers${icon('x', 'cross')}</span><span class="icon mid">${icon('plus')}</span><span class="grow"></span>${switches()}<span class="icon">${icon('more')}</span><span class="icon">${icon('x')}</span></div><div class="page"><div class="fits ${fitsIn()} ${beside() ? 'beside-talk' : ''}">${VIEWS[S.as](fitsIn())}</div>${talk()}</div></main>
    <footer class="foot"><span class="icon">${icon('settings')}</span><span class="icon">${icon('plug')}</span><span class="icon">${icon('usage')}</span></footer></div>`
}
const oneOf = (key, its) => `<div class="one-of" role="group">${its.map(([is, name]) => `<button data-set="${key}" data-to="${is}" class="${String(S[key]) === String(is) ? 'on' : ''}" aria-pressed="${String(S[key]) === String(is)}">${name}</button>`).join('')}</div>`
const draw = moves => {
  document.documentElement.className = `${S.look} ${S.still ? 'still' : ''}`
  const was = moves && stood(), rolled = [...document.querySelectorAll('.fits:not(.fly *) :is(.scrolls, .in)')].map(it => it.scrollTop), as = document.querySelector('.nova')?.dataset.as, had = document.querySelector('.its'), held = document.activeElement?.dataset?.do && { ...document.activeElement.dataset }
  document.body.innerHTML = (S.bare ? '' : `<div class="bar">${oneOf('with', [[57, '57 helpers'], [3, 3], [1, 1], ['all', 'All at work'], ['done', 'All done'], ['none', 'None']])}${oneOf('wide', [[480, 480], [860, 860], [1440, 1440]])}${oneOf('look', [['night', 'Night'], ['black', 'Ultra black'], ['dusk', 'Dusk']])}<button class="does" data-do="finish">Let one finish</button><button data-slow>${S.slow ? 'Slow: on' : 'Slow: off'}</button></div>`) + `<div class="stage">${nova()}</div>`
  document.querySelector('.nova').dataset.as = S.as
  if (!S.bare) document.querySelector('.stage').style.zoom = Math.min(1, (innerWidth - 40) / S.wide)
  if (moves && as === S.as) document.querySelectorAll('.fits :is(.scrolls, .in)').forEach((it, i) => it.scrollTop = rolled[i] || 0)
  if (held) document.querySelector(`[data-do="${held.do}"][data-id="${held.id || ''}"]`)?.focus({ preventScroll: true })
  if (mine.open) document.querySelector(`.fits [data-k="${mine.open}"]`)?.scrollIntoView({ block: 'nearest' })
  if (!moves || matchMedia('(prefers-reduced-motion: reduce)').matches) return
  const opts = { duration: S.slow ? 1600 : 160, easing: LANDS }, its = document.querySelector('.its'), off = 'translateX(100%)'
  if (its && its.dataset.its !== had?.dataset.its) return void its.animate([{ transform: off }, { transform: 'none' }], opts)
  if (!its && had) { document.querySelector('.page').append(had); return void (had.animate([{ transform: 'none' }, { transform: off }], opts).onfinish = () => had.remove()) }
  glides(was, opts, as === S.as)
}
addEventListener('click', ev => {
  const it = ev.target.closest('[data-do], [data-set], [data-slow]')
  if (!it) return
  if ('slow' in it.dataset) return S.slow = !S.slow, draw()
  if (it.dataset.set) { const { set, to } = it.dataset; S[set] = set === 'wide' ? +to : to; set === 'with' ? starts() : mine.open = null; draw() } else { does[it.dataset.do](it.dataset.id); draw(true) }
  history.replaceState(null, '', '#' + new URLSearchParams({ as: S.as, wide: S.wide, look: S.look, with: S.with }))
})
addEventListener('keydown', ev => { if (ev.key === 'Escape' && mine.open) { mine.open = null; draw(true) } })
addEventListener('resize', () => draw())
starts(); draw()
setInterval(() => document.querySelectorAll('[data-since]').forEach(it => { const t = (it.dataset.how === 'long' ? long : exact)(now() - it.dataset.since); if (it.textContent !== t) it.textContent = t }), 1000)
