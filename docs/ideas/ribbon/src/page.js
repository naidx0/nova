/* The page that shows them. Of this file nothing is to be built but what stands under "Paints": when it is drawn, and how it turns. */
const S = { show: 'classes', wide: 1440, look: 'black', how: 'still', ...Object.fromEntries(new URLSearchParams(location.hash.slice(1))) }; S.wide = +S.wide
const G = '#0b0b0c'
const THINGS = { // name, sign, what it says on a card
  start: ['Start', 'face', 'The first page of all'], looks: ['Looks', 'looks', 'The settings'],
  agents: ['Agents', 'cell', 'Nobody works yet'], skills: ['Skills', 'bolt', 'What an agent can do'], routines: ['Routines', 'clock', 'What runs by itself'], files: ['Files', 'folder', 'What was made'],
  web: ['Web', 'page', 'Bookmarks and sites'], computers: ['Computers', 'macbook', 'Yours, near and far'], services: ['Services', 'plug', 'Where you are signed in'], letters: ['Messages', 'mail', 'Mail and requests'],
  passwords: ['Passwords', 'key', 'Only you see them'], memory: ['Memory', 'memory', 'What Nova keeps'],
}
const LOOKS = [['black', 'Ultra black'], ['ultra', 'Black'], ['night', 'Night'], ['dusk', 'Dusk']], HANDS = { silk: 'Silk', stroke: 'Stroke', lines: 'Lines', light: 'Light' }
const i = k => { if (!IC[k]) throw Error('no sign ' + k); return IC[k] }
const ground = (member, calm = 'none', on = '') => `<canvas class="ground" data-member="${member}" data-calm="${calm}" data-on="${on}" aria-hidden="true"></canvas>`
const bare = k => `<i class="bare-sign">${i(k)}</i>`
const act = (t, c = '') => `<button class="act ${c}">${t}</button>`
const floats = (member, g) => `<i class="ground-of" style="--g:${g}px">${ground(member)}${i(THINGS[member][1])}</i>`
const row = (sign, n, says, end) => `<div class="of">${bare(sign)}<div class="w"><b>${n}</b><span>${says}</span></div>${end}</div>`
const done = t => `<small>${t}</small>`
/* A head: the ribbon lies on the right, the words stand on the left. */
const head = (member, title, says = '') => `<header class="head">${ground(member, 'beside')}<div class="on-it"><h1>${title}</h1>${says ? `<p>${says}</p>` : ''}</div></header>`
/* The one card that invites: a large sign floats over the ribbon, the words stand where it has sunk. */
const invites = (member, title, says, press) => `<section class="invites" data-turns>${ground(member, '76')}<i class="floats">${i(THINGS[member][1])}</i><div class="on-it"><div><h2>${title}</h2><p>${says}</p></div>${act(press, 'main')}</div></section>`

/* The table of the classes */
const classes = () => `<div class="table"><h1>Which hand for which thing</h1>${Object.entries(CLASSES).map(([k, c]) => `<section class="class" data-class="${k}"><header><b>${c.name}</b><em>${HANDS[c.hand]}</em><span>${c.why}</span></header>${Object.entries(MEMBERS).filter(it => it[1].of === k).map(([m]) => { const [n, sign, says] = THINGS[m]
  return `<div class="member" data-of="${m}"><div class="its"><i class="bare-sign">${i(sign)}</i><b>${n}</b></div>${floats(m, 64)}${floats(m, 96)}<button class="card" data-turns>${ground(m, '52')}<i class="floats">${i(sign)}</i><span class="words"><b>${n}</b><span>${says}</span></span></button><div class="head">${ground(m, 'beside')}<div class="on-it"><h1>${n}</h1><p>${says}</p></div></div></div>` }).join('')}</section>`).join('')}</div>`

/* The real places */
const plan = (k, n, s) => `<button class="plan">${i(k)}<span>${n}<small>${s}</small></span></button>`
const first = () => `<div class="first"><div class="over">${ground('start', 'none', '--page')}</div><div class="asks-it"><h1>Which plan do you have?</h1><div class="plans"><button class="plan all">${i('omp')}<span>OMP<small>All your plans, or a free model</small></span><em>Recommended</em></button><p class="own-words">Or the maker's own program</p>${plan('claude', 'Claude Code', 'Claude')}${plan('codex', 'Codex', 'ChatGPT')}${plan('antigravity', 'Antigravity', 'Google AI')}${plan('grok', 'Grok Build', 'SuperGrok')}</div></div></div>`
const PARTS = [['Browser', 'web', '226 bookmarks', () => row('page', 'Bookmarks', '226, and the sites you use most', done('Brought over'))], ['Passwords', 'passwords', 'Not yet', () => row('key', 'From your browser', 'It saves them in a file, and Nova asks before it reads it', act('Bring over', 'main'))],
  ['Services', 'services', 'None yet', () => row('linear', 'Linear', 'Issues and projects', act('Connect', 'main')) + row('notion', 'Notion', 'Its pages and tables', act('Connect'))], ['Computers', 'computers', 'Only this one', () => row('desktop', 'Another computer', 'Nova shows a code there', act('Add', 'main'))]]
let turn = 1
const setup = () => `<div class="set-up"><h1>Set up this computer</h1><div class="tiles">${PARTS.map(([n, m, says], k) => `<button class="tile ${k === turn ? 'card on' : ''}" ${k === turn ? 'data-turns' : ''} data-at="${k}" aria-pressed="${k === turn}">${k === turn ? ground(m, '52') : ''}<i class="${k === turn ? 'floats' : 'rests'}">${i(THINGS[m][1])}</i><span class="words"><b>${n}</b><span>${says}</span></span></button>`).join('')}</div><div class="piece">${PARTS[turn][3]()}</div><div class="ends">${act('Later', 'bare')}<button class="act" data-next>Next</button></div></div>`
const several = (on, ...its) => `<span class="several">${its.map(n => `<i class="${n === on ? 'on' : ''}">${n}</i>`).join('')}</span>`, sets = (n, end) => `<div class="sets"><span>${n}</span>${end}</div>`, turns = '<i class="turns"></i>'
const group = (sign, n, its) => `<h3 class="group">${sign ? bare(sign) : ''}${n}</h3>${its}`
const settings = () => head('looks', 'General') + `<div class="body">` + group('cell', 'What agents may do', sets('Commands', several('Auto', 'Ask', 'Auto', 'Bypass'))) + group('looks', 'Look', sets('Theme', several(LOOKS.find(it => it[0] === S.look)[1], 'Dusk', 'Night', 'Black', 'Ultra black')) + sets('Lines per session', several('Two', 'One', 'Two', 'Three')) + sets('Name sessions automatically', turns)) + group('mail', 'Messages', sets('Say when something needs you', turns)) + group('memory', 'While you write', sets('Learn from what you write', turns)) + `</div>`
const connections = () => head('services', 'Connections', 'What agents may use in your name') + `<div class="body">` + group('', 'Signed in', row('linear', 'Linear', 'Issues and projects', done('Jam Shop')) + row('notion', 'Notion', 'Its pages and tables', done('Jam Shop')) + row('github', 'GitHub', 'Code, issues and requests', done('jam-shop'))) + group('', 'More', row('slack', 'Slack', 'Messages and channels', act('Connect')) + row('figma', 'Figma', 'Drawings and their numbers', act('Connect')) + row('sentry', 'Sentry', 'What went wrong, and where', act('Connect'))) + `</div>`
const library = () => head('files', 'Library', 'What agents made') + `<div class="body">` + group('', 'Today', row('page', 'Labels for the jars', 'Page', done('Shop')) + row('table', 'Prices for spring', 'Table', done('Shop')) + row('chart', 'Jars sold each week', 'Chart', done('Shop'))) + group('', 'Yesterday', row('file', 'Letter to the growers', 'File', done('Growers')) + row('page', 'A plan for the tasting', 'Page', done('Growers')) + row('table', 'Who comes to the tasting', 'Table', done('Growers'))) + `</div>`
const INVITES = { files: ['Nothing made yet', 'What agents make for you is kept here', 'Ask for something'], routines: ['Nothing runs by itself yet', 'Every morning, every Monday, or when a letter comes', 'Make a routine'], passwords: ['No passwords yet', 'They stay on this computer, and only you see them', 'Bring them over'], computers: ['Only this computer', 'Agents can work on your others too', 'Add a computer'] }
if (!INVITES[S.of]) S.of = 'routines'
const inviting = () => `<div class="body alone"><h1>${THINGS[S.of][0]}</h1>${invites(S.of, ...INVITES[S.of])}</div>`

const shell = (tab, sign, inner, over = '') => { const wide = S.wide === 1440
  return `<div class="nova w${S.wide}">${wide ? `<div class="slot" style="left:8px;width:125px">${i('mail')}</div><div class="slot" style="left:139px;width:125px">${i('search')}</div>` : `<div class="slot" style="left:8px;width:34px">${i('sidebar')}</div><div class="slot" style="left:48px;width:34px">${i('mail')}</div><div class="slot" style="left:88px;width:34px">${i('search')}</div>`}<div class="slot tab" style="left:${wide ? 272 : 130}px;width:200px">${i(sign)}${tab}<span class="away">${i('x')}</span></div>
  ${wide ? `<div class="at" style="left:17px;top:65px"><i class="its-face">${i('face')}</i></div><div class="its-name"><b>Nova</b><span>Say what to do</span></div>` : ''}<div class="pane">${inner}</div>${over}${['settings', 'plug', 'usage'].map((k, n) => `<div class="at" style="left:${18 + n * 30}px;bottom:11px">${i(k)}</div>`).join('')}</div>` }
const sheet = (on, inner) => `<div class="sheet"><nav class="lists">${['General', 'Connections', 'Keys'].map(n => `<span class="${n === on ? 'on' : ''}">${n}</span>`).join('')}</nav><div class="of-set">${inner}</div></div>`
const PLACES = { first: ['First start', () => shell('New tab', 'chat', first())], setup: ['Set up', () => shell('Set up', 'macbook', setup())], settings: ['Settings', () => shell('New tab', 'chat', '', sheet('General', settings()))], connections: ['Connections', () => shell('New tab', 'chat', '', sheet('Connections', connections()))], library: ['Library', () => shell('Library', 'folder', `<div class="page">${library()}</div>`)], invites: ['A card that invites', () => shell(THINGS[S.of][0], THINGS[S.of][1], `<div class="page">${inviting()}</div>`)] }

/* Paints. A ribbon is drawn once and kept. Under the pointer it turns a little and stays so; when the pointer has left it goes back. */
const CALM = { none: () => undefined, beside: () => Ribbon.beside }
const put = (c, aa = 3) => { const { member, calm, on, turned } = c.dataset, wide = c.clientWidth, high = c.clientHeight; if (!wide) return
  const narrow = calm === 'beside' && wide < 520 // no room beside the words: it lies over them and sinks before they begin
  Ribbon.paint(c, { member, wide, high, base: on ? getComputedStyle(document.documentElement).getPropertyValue(on).trim() : G, calm: narrow ? Ribbon.sinks(high, 64) : CALM[calm] ? CALM[calm]() : Ribbon.sinks(high, +calm), dpr: Math.max(devicePixelRatio, 1), turned: +turned || 0, aa }) }
const quiet = () => S.how === 'reduced' || matchMedia('(prefers-reduced-motion: reduce)').matches
const LANDS = k => 1 - (1 - k) ** 4
const goes = (c, to) => { if (quiet() || S.how === 'under') return; const from = +c.dataset.turned || 0, t0 = performance.now(), id = c.dataset.id = Math.random() + ''; const step = now => { if (c.dataset.id !== id || !c.isConnected) return; const k = Math.min(1, Math.max(0, now - t0) / 420); c.dataset.turned = from + (to - from) * LANDS(k); put(c, k < 1 ? 2 : 3); if (k < 1) requestAnimationFrame(step) }; requestAnimationFrame(step) }
let was = ''
const draw = () => {
  document.documentElement.className = S.look === 'ultra' ? '' : S.look; document.body.className = (S.look === 'ultra' ? 'ultra-dark ' : '') + (quiet() ? 'reduced ' : '') + (S.how === 'under' ? 'under' : '')
  const oneOf = (key, its) => `<div class="one-of" role="group">${its.map(([is, n]) => `<button data-set="${key}" data-to="${is}" class="${String(S[key]) === String(is) ? 'on' : ''}" aria-pressed="${String(S[key]) === String(is)}">${n}</button>`).join('')}</div>`
  const place = PLACES[S.show], held = document.activeElement?.dataset, sel = held?.at ? `[data-at="${held.at}"]` : 'next' in (held || {}) ? '[data-next]' : held?.set ? `[data-set="${held.set}"][data-to="${held.to}"]` : ''
  document.body.innerHTML = ('bare' in S ? '' : `<div class="bar">${oneOf('show', [['classes', 'The classes'], ...Object.entries(PLACES).map(([k, v]) => [k, v[0]])])}${S.show === 'invites' ? oneOf('of', Object.keys(INVITES).map(k => [k, THINGS[k][0]])) : ''}${place ? oneOf('wide', [[480, 480], [860, 860], [1440, 1440]]) : ''}${oneOf('how', [['still', 'At rest'], ['under', 'Under the pointer'], ['reduced', 'Less motion']])}${oneOf('look', LOOKS)}</div>`) + (place ? `<div class="stage">${place[1]()}</div>` : classes())
  const it = document.querySelector('.nova'); if (it && !('bare' in S)) it.style.zoom = Math.min(1, (innerWidth - 40) / S.wide)
  const comes = place && was !== S.show && !quiet() && !('bare' in S); was = S.show
  document.querySelectorAll('canvas.ground').forEach(c => { if (S.how === 'under' && c.closest('[data-turns]')) c.dataset.turned = 1; put(c); if (comes && c.closest('.over, header.head')) c.classList.add('comes') })
  if (sel) document.querySelector(sel)?.focus({ preventScroll: true })
}
addEventListener('click', ev => { const it = ev.target.closest('[data-set], [data-at], [data-next]'); if (!it) return; const d = it.dataset
  if (d.set) S[d.set] = d.set === 'wide' ? +d.to : d.to; else turn = d.at ? +d.at : (turn + 1) % 4
  draw(); if (d.set) history.replaceState(null, '', '#' + new URLSearchParams(S)) })
for (const [on, to] of [['pointerover', 1], ['pointerout', 0]]) addEventListener(on, ev => { const c = ev.target.closest?.('[data-turns]'); if (c && !c.contains(ev.relatedTarget)) goes(c.querySelector('canvas'), to) })
addEventListener('resize', draw)
document.fonts.ready.then(draw)
