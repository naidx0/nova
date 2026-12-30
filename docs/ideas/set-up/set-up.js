const q = new URLSearchParams(location.search), WAY = q.get('way'), SHEET = q.get('sheet'), slim = innerWidth < 600;
/* Drawn for this: a key and a mark, in the rule of the family: a line of 1.4 on a square of 20, and one solid piece. */
const own = (line, solid) => `<svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="${line}"/>${solid ? `<path d="${solid}" fill="currentColor" stroke-width=".6"/>` : ''}</svg>`;
IC.key = own('M6.9 9.300a3.900 3.900 0 1 1 0 7.800 3.900 3.900 0 0 1 0-7.800zM9.700 10.400l7-7', 'M13.300 6.800l1.700-1.700 2.700 2.700-1.700 1.700z');
IC.half = own('M10 3.200a6.800 6.800 0 1 1 0 13.600 6.800 6.800 0 0 1 0-13.600z', 'M10 3.200a6.800 6.800 0 0 1 0 13.600z');
IC.bell = own('M5.200 13.600V9a4.800 4.800 0 0 1 9.600 0v4.600M3.600 13.600h12.800', 'M8.200 15.500h3.600a1.800 1.600 0 0 1-3.600 0z');
IC.min = own('M4 10h12'); IC.square = own('M4.500 4.500h11v11h-11z');
const i = (k, s = 16) => { if (!IC[k]) throw Error('no sign ' + k); return IC[k].replace('<svg ', `<svg style="width:${s}px;height:${s}px" `) };
/* The kinds of things, and their colours. */
const box = (of, sign) => `<i class="box" style="--c:var(--of-${of})">${i(sign)}</i>`;
/* What is somebody else's: its own sign on a quiet ground. C and E are stand-ins, Nova reads the real ones from the program. */
const STAND = { Chrome: ['C', '#c9803c'], Edge: ['E', '#3f8f9e'] };
const other = name => `<i class="box other">${STAND[name] ? `<i class="stand" style="background:${STAND[name][1]};font-style:normal">${STAND[name][0]}</i>` : i(name)}</i>`;
const tick = s => `<span class="tick" style="display:grid;width:${s || 16}px;height:${s || 16}px">${i('check', s || 16)}</span>`;
const blob = (s) => { let d = ''; for (let a = 0; a < 360; a += 4) { const r = 9.55 + .32 * Math.cos(8 * a * Math.PI / 180); d += (a ? 'L' : 'M') + (10 + r * Math.cos(a * Math.PI / 180)).toFixed(2) + ' ' + (10 + r * Math.sin(a * Math.PI / 180)).toFixed(2) } return `<svg viewBox="0 0 20 20" style="width:${s}px;height:${s}px"><path d="${d}z" fill="#f5f5f5"/><path d="M7.600 8v3.400M12.400 8v3.400" stroke="#0b0b0b" stroke-width="1.900" stroke-linecap="round"/></svg>` };

const mi = (sign, name, d = '', on, done) => `<div class="mi${on ? ' on' : ''}">${sign}<span>${name}</span>${d || done ? `<span class="d">${d}</span>` : ''}${done ? tick(14) : ''}</div>`;
const COUNT = { Chrome: '214 bookmarks, 90 sites', Edge: '12 bookmarks, 31 sites' };
const menuA = (done, keys = done) => [
  mi(box('web', 'down'), 'Bring over everything', done ? '' : 'Chrome and Edge', !done, done),
  mi(other('Chrome'), 'Chrome', done ? COUNT.Chrome : 'Bookmarks and sites', 0, done),
  mi(other('Edge'), 'Edge', done ? COUNT.Edge : 'Bookmarks and sites', 0, done),
  mi(box('keys', 'key'), 'Passwords', keys ? '187 from Chrome' : 'Opens Chrome', 0, keys),
  mi(box('files', 'file'), 'A file'), '<div class="sep"></div>',
  mi(box('computers', 'macbook'), 'Another computer'), mi(box('web', 'plug'), 'A service'), mi(box('agents', 'puzzle'), 'A plugin'),
].join('');

function shell(tab, inside) {
  const top = slim ? `<div class="slot" style="left:8px;width:34px">${i('sidebar', 17)}</div><div class="slot" style="left:48px;width:34px">${i('mail', 17)}</div><div class="slot" style="left:88px;width:34px">${blob(19)}</div><div class="slot" style="left:128px;width:34px">${i('search', 17)}</div>
    <div class="slot on" style="left:170px;width:124px">${i(tab[1])}${tab[2] || tab[0]}<span class="away">${i('x', 14)}</span></div><div class="at" style="left:306px;top:17px">${i('plus')}</div>`
    : `<div class="slot" style="left:8px;width:125px">${i('mail', 17)}</div><div class="slot" style="left:139px;width:125px">${i('search', 17)}</div><div class="slot on" style="left:272px;width:200px">${i(tab[1])}${tab[0]}<span class="away">${i('x', 14)}</span></div><div class="at" style="left:484px;top:17px">${i('plus')}</div>
    <div class="at" style="left:17px;top:65px">${blob(34)}</div><div class="nova-name"><b>Nova</b><span>Say what to do</span></div>`;
  const ends = [['min', 116], ['square', 70], ['x', 22]].map(([k, r]) => `<div class="at" style="right:${r - (slim ? 7 : 6)}px;top:17px">${i(k)}</div>`).join('');
  const foot = ['settings', 'plug', 'usage'].map((k, n) => `<div class="at" style="left:${18 + n * 30}px;bottom:11px">${i(k)}</div>`).join('');
  document.body.innerHTML = `<div class="win">${top}${ends}<div class="pane">${inside}</div>${foot}</div>`;
}
/* The first page as it is. `y`: where its parts stand there, taken from the pictures of the window. */
function first(over, on = true) {
  const s = slim ? { h: 116, b: [15, 200, 432, 88], k: 298, p: 340, u: 382, m: [111, 413] } : { h: 197, b: [283, 251, 592, 88], k: 349, p: 391, u: 433, m: [475, 465] };
  shell(['New tab', 'chat', 'New'], `<div class="head" style="top:${s.h}px">Claude Code, Codex and others are ready</div>
   <div class="say" style="left:${s.b[0]}px;top:${s.b[1]}px;width:${s.b[2]}px;height:${s.b[3]}px"><span style="position:absolute;left:16px;top:12px">Say what to do, or type an address</span><span style="position:absolute;left:14px;bottom:14px;color:var(--words)">${i('plus')}</span>
   <span class="m">${i('claude')}<b>Opus 5.6</b> High ${i('caret', 11)}</span><span style="position:absolute;right:46px;bottom:14px;color:var(--menu)">${i('mic')}</span><span class="go">${i('send')}</span></div>
   <div class="kinds" style="top:${s.k}px;height:28px">${[['page', 'Page'], ['terminal', 'Terminal'], ['canvas', 'Canvas'], ['folder', 'Project']].map(([k, n]) => `<span>${i(k)}${n}</span>`).join('')}</div>
   <div class="kinds" style="top:${s.p}px"><span class="k">${i('plus')}Add a plan</span></div><div class="kinds" style="top:${s.u}px;gap:8px"><span class="k${on ? ' on' : ''}">${i('plus')}Set up this computer</span><span class="k" style="padding:0 6px">${i('x')}</span></div>${over(s)}`);
}

const row = (sign, name, says, end) => `<div class="row">${sign}<div class="w"><b>${name}</b><span>${says}</span></div>${end}</div>`;
const act = (t, c = '') => `<button class="act ${c}">${t}</button>`;
const line = (n, words, past, end = '') => `<div class="line${past ? ' past' : ''}"><i class="num" style="font-style:normal">${past ? tick() : n}</i>${words}${end ? `<span class="r">${end}</span>` : ''}</div>`;
const PARTS = {
  browser: done => ['Chrome', 'Edge'].map(n => row(other(n), n, done ? COUNT[n] : 'Bookmarks and the sites you use most', done ? tick() : act('Bring over'))).join(''),
  passwords: () => line(1, 'Open Chrome', false, act('Open', 'main')) + line(2, 'Paste there, and press Download file') + line(3, 'Nova sees the file and asks you'),
  seen: () => line(1, 'Nova opened Chrome', true) + line(2, 'You saved them in a file', true) + row(box('keys', 'key'), '187 passwords', 'Chrome Passwords.csv, just now', act('Bring in', 'main')),
  taken: () => row(box('keys', 'key'), '187 passwords', 'They are in Nova', tick()) + PARTS.file(),
  file: () => row(box('files', 'file'), 'The file is still there', 'Anybody at this computer can read it', `<span class="both">${act('Keep it', 'bare') + act('Move to Recycle Bin', 'main')}</span>`),
  services: () => row(other('linear'), 'Linear', 'Signed in', tick()) + row(other('notion'), 'Notion', 'Its pages and tables', act('Connect')) + row(box('web', 'plug'), 'Another one', 'Search, or paste a link', act('Look')),
};
const TILES = [['Browser', 'web', 'page'], ['Passwords', 'keys', 'key'], ['Services', 'web', 'plug'], ['Computers', 'computers', 'macbook']];
function pageB(says, on, part, next, high) {
  const t = TILES.map(([n, of, sign], k) => `<div class="tile${k === on ? ' on' : ''}">${box(of, sign)}${says[k][1] ? tick() : ''}<b>${n}</b><span class="nocut">${says[k][0]}</span></div>`).join('');
  const f = TILES.map(([n, of, sign], k) => `<div class="fold${k === on ? ' on' : ''}"><div class="t">${box(of, sign)}${n}<em>${says[k][0]}</em>${says[k][1] ? tick() : ''}</div>${k === on ? `<div class="part">${part}</div>` : ''}</div>`).join('');
  shell(['Set up', 'macbook'], `<div class="col" style="top:${slim ? 40 : 150}px"><h1>Set up this computer</h1><div class="tiles wide1440">${t}</div><div class="part wide1440">${part}</div><div class="wide480" style="margin-top:18px">${f}</div><div class="ends">${next}</div></div>`);
}
const NEXT = act('Later', 'bare') + act('Next', 'main');
const ask = (sign, t, p, a) => `<div class="veil"></div><div class="ask"><div class="t">${sign}${t}</div><p>${p}</p><div class="ends">${a}</div></div>`;
const askTakes = ask(box('keys', 'key'), 'Bring in 187 passwords?', 'You just saved them from Chrome in Chrome Passwords.csv. They stay on this computer.', act('Not now', 'bare') + act('Bring in', 'main'));
const askFile = ask(box('files', 'file'), 'Move the file to the Recycle Bin?', '187 passwords are in Nova now. Anybody at this computer can read the file.', act('Keep it', 'bare') + act('Move it', 'main'));
const WAYS = {
  'a-1-menu': () => first(s => `<div class="menu" style="left:${s.m[0] - (slim ? 25 : 0)}px;top:${s.m[1]}px">${menuA(false)}</div>`),
  'a-2-passwords': () => first(() => '', false) || document.querySelector('.win').insertAdjacentHTML('beforeend', askTakes),
  'a-3-done': () => first(s => `<div class="menu" style="left:${s.m[0] - (slim ? 25 : 0)}px;top:${s.m[1]}px">${menuA(true)}</div>`),
  'b-1-browser': () => pageB([['Chrome and Edge'], ['From Chrome'], ['None yet'], ['Only this one']], 0, PARTS.browser(false), act('Later', 'bare') + act('Bring over both', 'main')),
  'b-2-passwords': () => pageB([['226 bookmarks', 1], ['1 file came'], ['None yet'], ['Only this one']], 1, PARTS.seen(), NEXT.replace(' main', '')),
  'b-3-file': () => pageB([['226 bookmarks', 1], ['187 are in Nova', 1], ['None yet'], ['Only this one']], 1, PARTS.file(), NEXT.replace(' main', '')),
  'b-4-done': () => pageB([['226 bookmarks', 1], ['187 are in Nova', 1], ['Linear', 1], ['Only this one']], 2, PARTS.services(), act('Done', 'main')),
};

const EIGHT = [['web', 'page', 'Web', 'Pages, sites, services'], ['files', 'file', 'Files', 'Files, folders, library'], ['keys', 'key', 'Keys', 'Passwords and sign-ins'], ['computers', 'macbook', 'Computers', 'And phones'],
  ['agents', 'cell', 'Agents', 'Helpers, plans, plugins'], ['memory', 'memory', 'Memory', 'What Nova knows'], ['looks', 'half', 'Looks', 'How Nova looks'], ['letters', 'mail', 'Letters', 'Mail and messages']];
const NOTE = '<div class="note">C and E are stand-ins. In Nova the signs of Chrome and Edge come from the programs on this computer.</div>';
const boxes = () => EIGHT.map(([of, s]) => box(of, s)).join('');
const SHEETS = {
  boxes: () => `<h1>The small box behind a sign</h1><p>28 wide, corners of 8, the sign 16 and white. The colour says what kind of thing it is, and it is the same everywhere.</p>
   <div class="eight">${EIGHT.map(([of, s, n, d]) => `<div class="one">${box(of, s)}<div><b>${n}</b><span>${d}</span></div></div>`).join('')}</div>
   <h2>Larger</h2><div class="strip" style="justify-content:space-between;padding:22px 26px">${EIGHT.map(([of, s]) => `<div class="large">${box(of, s)}</div>`).join('')}</div>
   <h2>What is somebody else's keeps its own sign, on a quiet ground</h2><div class="strip">${['Chrome', 'Edge', 'claude', 'codex', 'devin', 'linear', 'notion'].map(other).join('')}<span style="margin-left:8px;color:var(--words3);font:var(--second)">C and E are stand-ins. The signs of Chrome and Edge come from the programs on this computer.</span></div>
   <h2>In the four looks</h2><div class="four">${[['Ultra black', 'black'], ['Black', 'ultra'], ['Night', 'night'], ['Dusk', 'dusk']].map(([n, c]) => `<div class="look" data-look="${c}"><b>${n}</b><div class="g">${boxes()}</div></div>`).join('')}</div>
   <h2>How strong</h2><div class="two"><div class="strip"><em>Clear</em>${boxes()}</div><div class="strip quiet"><em>Quiet</em>${boxes()}</div></div>`,
  places: () => `<h1>The same box in other places</h1><p>Only the kind of a thing decides its colour, so a list of one kind has one colour.</p><div class="three" style="margin-top:26px">
   <div><div class="cap">The + at the box</div><div class="menu flat">${[[box('files', 'clip'), 'Add files'], [box('computers', 'monitor'), 'A window'], [box('agents', 'goal'), 'Write a plan'], [box('web', 'plug'), 'Connect a service'], [box('agents', 'split'), 'New session beside it']].map(it => mi(...it)).join('')}<div class="sep"></div>${[[box('web', 'page'), 'Browser'], [box('files', 'library'), 'Library'], [box('letters', 'mail'), 'Inbox'], [box('memory', 'memory'), 'Memory']].map(it => mi(...it)).join('')}</div></div>
   <div><div class="cap">Connections</div><div class="panel"><h3>Agents</h3>${[['claude', 'Claude Code'], ['codex', 'Codex'], ['devin', 'Devin']].map(([k, n]) => mi(other(k), n, '', 0, 1)).join('')}<h3>Computers</h3>${mi(box('computers', 'macbook'), 'MacBook Pro', '', 0, 1)}${mi(box('computers', 'desktop'), 'Desk', 'Asleep')}<h3>Services</h3>${mi(other('linear'), 'Linear', '', 0, 1)}${mi(other('notion'), 'Notion', 'Sign in')}</div></div>
   <div><div class="cap">Settings</div><div class="panel">${[[box('looks', 'half'), 'Look', [['Theme', 'Ultra black'], ['Lines per session', 'Two']]], [box('web', 'page'), 'Pages', [['Agents use', "Nova's browser"]]], [box('agents', 'cell'), 'Agents', [['What agents may do', 'Auto']]], [box('letters', 'bell'), 'Notifications', [['Say when something needs you', 'On']]], [box('memory', 'memory'), 'While you write', [['Learn from what you write', 'On']]]].map(([sign, n, all]) => mi(sign, `<b style="font-weight:500">${n}</b>`) + all.map(([n, d]) => mi('<i style="width:28px"></i>', n, d).replace('class="mi"', 'class="mi in"')).join('')).join('')}</div></div></div>`,
  passwords: () => `<h1>Passwords, step by step</h1><p>Nova never opens where Chrome keeps them. Chrome saves them in a file, and you say yes.</p><div class="three" style="grid-template-columns:repeat(3,1fr);gap:16px;margin-top:26px">
   ${[['1', 'One press opens Chrome and copies the address', PARTS.passwords()], ['2', 'Nova sees the new file', PARTS.seen()], ['3', 'And asks what becomes of it', PARTS.taken()]].map(([n, t, p]) => `<div><div class="cap">${n}<span style="color:var(--words2)">${t}</span></div><div class="part" style="margin:0">${p}</div></div>`).join('')}</div>
   <h2>The same as a question, for the menu</h2><div class="two" style="gap:16px">${[askTakes, askFile].map(it => it.replace('<div class="veil"></div>', '').replace('class="ask"', 'class="ask" style="position:static;transform:none;width:auto"')).join('')}</div>
   <div class="note">A file that was there before is never touched. One that is not finished or not from a browser is passed over.</div>`,
  beside: () => `<h1>Set up this computer</h1><div style="display:grid;grid-template-columns:304px 376px 1fr;gap:24px;margin-top:24px;align-items:start">
   <div><div class="cap">Today</div><div class="menu flat">${[['plus', 'Use another computer'], ['plug', 'Connect a service'], ['folder', 'Plugin folder']].map(today).join('')}<div class="sep"></div>${[['file', 'Saved passwords'], ['page', 'Chrome bookmarks and history'], ['page', 'Edge'], ['file', 'A file']].map(today).join('')}</div></div>
   <div><div class="cap">A<span>A menu with boxes</span></div><div class="menu flat">${menuA(false)}</div><div class="cap" style="margin:22px 0 12px"><span>After one press on the first line</span></div><div class="menu flat">${menuA(true, false)}</div></div>
   <div><div class="cap">B<span>A small page</span></div>${mini([['Chrome and Edge'], ['From Chrome'], ['None yet'], ['Only this one']], 0, PARTS.browser(false))}<div class="cap" style="margin:22px 0 12px"><span>Later, at the passwords</span></div>${mini([['226 bookmarks', 1], ['1 file came'], ['None yet'], ['Only this one']], 1, PARTS.seen())}</div></div>${NOTE}`,
};
const today = ([k, n]) => `<div class="mi" style="height:32px;padding-left:10px;gap:12px">${i(k)}<span>${n}</span></div>`;
const mini = (says, on, part) => `<div class="tiles" style="margin:0">${TILES.map(([n, of, sign], k) => `<div class="tile${k === on ? ' on' : ''}">${box(of, sign)}${says[k][1] ? tick() : ''}<b>${n}</b><span class="nocut">${says[k][0]}</span></div>`).join('')}</div><div class="part">${part}</div>`;
if (WAY) WAYS[WAY](); else document.body.innerHTML = `<div class="sheet">${SHEETS[SHEET]()}</div>`;
/* A sample has the grounds of its own look, whatever the page is in. */
const G = { black: ['#040404', '#353535', '#292929'], ultra: ['#111111', '#3a3a3a', '#2e2e2e'], night: ['#111111', '#3a3a3a', '#2e2e2e'], dusk: ['#212121', '#4d4d4d', '#404040'] };
document.querySelectorAll('[data-look]').forEach(n => { const [p, a, b] = G[n.dataset.look]; n.style.background = p; n.style.setProperty('--pressed', a); n.style.setProperty('--chosen', b); if (n.dataset.look === 'ultra') n.style.boxShadow = '0 0 0 5px #070707 inset'; if (n.dataset.look === 'night') n.style.boxShadow = '0 0 0 5px #1a1a1a inset' });
window.READY = true;
