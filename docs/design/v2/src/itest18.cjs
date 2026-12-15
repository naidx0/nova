/* Drives round-18.html, brand-book.html and review-index.html in Playwright, dark then light, against
   .claude/skills/nova-design/SKILL.md and docs/design/v2/PHILOSOPHY.md.
   PW=<path to the playwright package> node src/itest18.cjs; exits 1 on any failure.
   Every scan for something that must be absent first runs against src/base17.html (round 17, frozen), which still has
   it, so a scan that can find nothing fails loudly. */
const path = require('path');
const fs = require('fs');
const { chromium } = require(process.env.PW || 'playwright');

const V2 = path.resolve(__dirname, '..');
const FILE = path.join(V2, 'round-18.html');
const BASE = path.join(__dirname, 'base17.html');
const BOOK = path.join(V2, 'brand-book.html');
const INDEX = path.join(V2, 'review-index.html');
const url = (f, h) => 'file:///' + f.replace(/\\/g, '/') + '#' + h;

function contrastScan(scope) {
  const parse = (c) => { const m = c.match(/[\d.]+/g); if (!m) return null; let v = m.map(Number); if (/^color\(srgb/.test(c)) v = v.map((x, i) => (i < 3 ? x * 255 : x)); if (v.length === 3) v.push(1); return v; };
  const blend = (t, b) => [0, 1, 2].map((i) => t[i] * t[3] + b[i] * (1 - t[3])).concat([1]);
  const L = (c) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2]); };
  const bgOf = (el) => { const st = []; for (let e = el; e; e = e.parentElement) { const c = parse(getComputedStyle(e).backgroundColor); if (c && c[3] > 0) { st.push(c); if (c[3] >= 1) break; } } let b = [255, 255, 255, 1]; for (let i = st.length - 1; i >= 0; i--) b = blend(st[i], b); return b; };
  const bad = [];
  for (const el of document.querySelectorAll(scope || '[data-app] *, .menu *, [data-avs] *')) {
    if (![...el.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim())) continue;
    const r = el.getBoundingClientRect(); if (!r.width || !r.height || r.bottom < 0 || r.top > innerHeight) continue;
    const cs = getComputedStyle(el); if (cs.visibility === 'hidden') continue;
    if (cs.backgroundClip === 'text' || cs.webkitBackgroundClip === 'text') continue;
    let op = 1; for (let e = el; e; e = e.parentElement) op *= +getComputedStyle(e).opacity; if (op < 0.05) continue;
    if (el.closest('[disabled]')) continue;
    if (el.closest('[data-sheet-w]') === null && document.querySelector('[data-sheet-w]') && el.closest('[data-app]')) continue;
    const fg = parse(cs.color); const bg = bgOf(el); const f = blend([fg[0], fg[1], fg[2], fg[3] * op], bg);
    const a = L(f), b = L(bg); const cr = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
    const big = parseFloat(cs.fontSize) >= 18.66 || (parseFloat(cs.fontSize) >= 14 && +cs.fontWeight >= 700);
    if (cr < (big ? 3 : 4.5) && !el.closest('[aria-hidden=true],svg')) bad.push(`${cr.toFixed(2)} "${el.textContent.trim().slice(0, 30)}"`);
  }
  return [...new Set(bad)];
}
/* an icon beside its words: their vertical centres agree within a pixel and a half */
function iconCentring(scope) {
  const bad = [];
  for (const ic of document.querySelectorAll(scope || '[data-app] .ic, .menu .ic')) {
    const r = ic.getBoundingClientRect(); if (!r.width || r.bottom < 0 || r.top > innerHeight || ic.closest('[aria-hidden=true]:not(.ic)')) continue;
    const host = ic.parentElement; if (!host) continue;
    const cs = getComputedStyle(host); if (!/flex|grid/.test(cs.display) || cs.flexDirection === 'column') continue;
    let text = null;
    for (const n of host.childNodes) {
      if (n === ic) continue;
      if (n.nodeType === 3 && n.textContent.trim()) { text = n; break; }
      if (n.nodeType === 1 && !n.matches('.ic,svg,.spn,.pf,.person') && getComputedStyle(n).position !== 'absolute' && n.textContent.trim() && n.children.length === 0 && n.getBoundingClientRect().height < 24) { text = n.firstChild; break; }
    }
    if (!text || text.nodeType !== 3) continue;
    const rg = document.createRange(); rg.selectNodeContents(text); const rr = rg.getClientRects()[0]; if (!rr || rr.height > 26) continue;
    const fs2 = parseFloat(getComputedStyle(text.parentElement).fontSize); const tc = rr.top + rr.height / 2 + fs2 * 0.04;
    const d = Math.abs((r.top + r.bottom) / 2 - tc);
    if (d > 1.5) bad.push(`${d.toFixed(1)}px "${host.textContent.trim().slice(0, 24)}"`);
  }
  return [...new Set(bad)];
}
const overflowX = () => document.documentElement.scrollWidth - innerWidth;
const permInComposer = () => document.querySelectorAll('.cz-w [data-pick="perm"], .cz-w .cz-p').length;
const movingSpinners = () => { const roots = new Set(); for (const a of document.getAnimations()) { if (a.playState !== 'running' || !a.effect || !a.effect.target) continue; const t = a.effect.target; const r = t.closest && t.closest('.spn, .ll .ar.card'); if (r) roots.add(r); } return roots.size; };
const topLine = () => { const r = document.querySelector('.ll .ar.card.s-working'); if (!r) return 'no row'; const b = getComputedStyle(r, '::before'); return b.content === 'none' || b.display === 'none' ? 'none' : `line ${b.animationName}`; };
const menuAboveSheet = () => { const m = document.querySelector('.menu'); if (!m) return 'no menu'; const r = m.getBoundingClientRect(); const hit = document.elementFromPoint(r.left + r.width / 2, r.top + Math.min(r.height / 2, 40)); return hit && m.contains(hit) ? 'above' : 'behind'; };
const pilotsDither = () => [...document.querySelectorAll('[data-app] .pf')].filter((p) => p.querySelector('mask, svg.dav, .dav')).length;
const toolsProse = () => { const pn = document.querySelector('[data-pnl]'); return pn ? /Open a tool|Drag the edge|It snaps|Browse the worktree|Commands it ran/.test(pn.innerText) : false; };

const results = []; const errors = [];
(async () => {
  const browser = await chromium.launch();
  const rec = (ok, n, why) => results.push((ok ? 'ok   ' : 'FAIL ') + n + (ok ? '' : '  -> ' + JSON.stringify(why)));
  const src = fs.readFileSync(FILE, 'utf8'); const book = fs.readFileSync(BOOK, 'utf8'); const idx = fs.readFileSync(INDEX, 'utf8');
  for (const [n, s] of [['round-18.html', src], ['brand-book.html', book], ['review-index.html', idx]]) rec(!s.includes('\u00b7'), `${n}: no middle dot (U+00B7)`);
  for (const f of fs.readdirSync(__dirname).filter((x) => /\.(js|cjs|css|py|html|json)$/.test(x) && x !== 'base17.html')) rec(!fs.readFileSync(path.join(__dirname, f), 'utf8').includes('\u00b7'), `src/${f}: no middle dot (U+00B7)`);
  rec(/round-18\.html#app\/dark/.test(idx) && !/round-(?:[2-9]|1[0-7])\.html/.test(idx), 'review index leads with round 18 and links no deleted round');
  const left = fs.readdirSync(V2).filter((f) => /\.html$/.test(f)).sort();
  rec(JSON.stringify(left) === JSON.stringify(['brand-book.html', 'review-index.html', 'round-18.html']), 'the design tree holds round 18, the brand book and the index only', left);
  rec(!fs.readdirSync(__dirname).some((f) => /17|16/.test(f) && f !== 'base17.html'), 'src keeps no round 16 or 17 build chain, only the frozen base17.html', fs.readdirSync(__dirname).filter((f) => /17|16/.test(f)));
  rec(/round-18\.html\?scene=/.test(book) && !/round-1[67]\.html/.test(book) && (book.match(/data-r16-scene="/g) || []).length >= 15, 'brand book live frames point at round 18, fifteen or more');
  rec(/data-es18-showcase/.test(book) && /data-sph-showcase/.test(book) && /data-bot-showcase/.test(book) && /data-picker18-showcase/.test(book), 'brand book carries the effort slider, sphere avatars, bot marks and the picker as specimens');
  rec(!/es17-asc|░▒▓/.test(book), 'no ASCII effort accent in the book');
  rec(/data-r18-pr>[\s\S]*?data-r16-scene="pr-review"[\s\S]*?data-r16-scene="agent-comms"/.test(book) && /data-r18-pr-art[\s\S]*?data-r16-scene="pr-timeline"[\s\S]*?data-r16-scene="pr-code"[\s\S]*?data-r16-scene="agent-comms"/.test(book) && /#p-artifacts\.on iframe\[data-r16-scene\]/.test(book), 'brand book: live #352 and agent comms frames in the UI kit and on Artifacts');
  const GEO = ['orb', 'block', 'diamond', 'hexagon', 'octagon', 'capsule', 'burst', 'prism', 'chevron', 'lozenge'];
  const ORG = /\b(bat|mushroom|acorn|bell|owl|fox|onigiri|antenna|leaf|heart|flower|cloud|blob|star): \[/i;
  for (const [n, s] of [['round-18.html', src], ['brand-book.html', book]]) { const m = s.match(/const BOTS = \{([\s\S]*?)\};/); rec(m && !ORG.test(m[1]), `${n}: Pilot silhouettes carry no organic or novelty shape`, m && (m[1].match(ORG) || [])[0]); }
  {
    const p = await browser.newPage(); await p.goto(url(BOOK, 'kit')); await p.waitForTimeout(500);
    const bk = await p.evaluate(() => ({ ids: R18.BOT_IDS.join(), names: [...document.querySelectorAll('#botg figcaption, #pmarks span')].map((x) => x.textContent) }));
    rec(bk.ids === GEO.join() && !bk.names.some((x) => /Bell|Mushroom|Acorn|Owl|Fox|Bat|Onigiri|Antenna|Leaf|Heart|Flower|Cloud|Star/.test(x)), 'brand book: the ten geometric Pilot silhouettes, nothing organic', bk);
    await p.close();
  }

  /* controls: round 17 still has what round 18 removes */
  const ctl = {};
  {
    const p = await browser.newPage({ viewport: { width: 1600, height: 960 } });
    await p.goto(url(BASE, 'app/dark')); await p.waitForTimeout(900);
    ctl.top = await p.evaluate(topLine);
    ctl.appmenu = await p.evaluate(() => !!document.querySelector('[data-appmenu18]'));
    await p.click('[data-rail=work]'); await p.waitForTimeout(300);
    ctl.bots = await p.evaluate(() => document.querySelectorAll('[data-app] .pf svg.bot18').length);
    ctl.dither = await p.evaluate(pilotsDither);
    ctl.organic = await p.evaluate(() => ['leaf', 'heart', 'cloud', 'flower'].filter((k) => SHAPES[k]).length);
    ctl.words = await p.evaluate(() => [...document.querySelectorAll('.ll .ar .st')].some((x) => /Working|Waiting/.test(x.textContent)));
    await p.click('[data-rail=code]'); await p.waitForTimeout(300);
    await p.click('[data-mn] .c17-me'); await p.waitForTimeout(250); await p.click('.menu [data-eff17="Peak"]'); await p.waitForTimeout(150); await p.keyboard.press('ArrowRight'); await p.waitForTimeout(150);
    ctl.ascii = await p.evaluate(() => !!document.querySelector('.menu .es17-asc'));
    ctl.wall = await p.evaluate(() => document.querySelectorAll('.menu [data-model17]').length);
    await p.keyboard.press('Escape'); await p.waitForTimeout(150);
    await p.click('[data-tools]'); await p.waitForTimeout(300);
    ctl.prose = await p.evaluate(toolsProse);
    await p.click('[data-panel-close]');
    await p.click('[data-view-go=settings]'); await p.waitForTimeout(300);
    ctl.search = await p.evaluate(() => !!document.querySelector('[data-sheet] input[placeholder="Search Settings"]'));
    await p.close();
    rec(ctl.top.startsWith('line'), 'control: round 17 draws a loading line over running rows', ctl.top);
    rec(!ctl.appmenu, 'control: round 17 has no Nova menu');
    rec(ctl.bots === 0 && ctl.dither > 0, 'control: round 17 Pilots are masked tiles, not bot silhouettes', ctl);
    rec(ctl.organic === 4, 'control: round 17 still carries leaf, heart, cloud and flower outlines', ctl.organic);
    rec(ctl.ascii, 'control: round 17 shows the ASCII Ultracode accent');
    rec(ctl.wall >= 10, 'control: round 17 picker lists every model at once', ctl.wall);
    rec(ctl.prose, 'control: round 17 Tools carries helper prose');
    rec(!ctl.search, 'control: round 17 Settings has no Search Settings');
  }

  for (const mode of ['dark', 'light']) {
    const p = await browser.newPage({ viewport: { width: 1600, height: 960 } });
    p.on('pageerror', (e) => errors.push(`${mode}: ${e.message}`));
    p.on('console', (m) => { if (m.type() === 'error') errors.push(`${mode} console: ${m.text()}`); });
    const w = (ms = 260) => p.waitForTimeout(ms);
    const ev = (fn, ...a) => p.evaluate(fn, ...a);
    const click = async (q) => { await p.click(q); await w(); };
    const T = (n) => `${mode}: ${n}`;
    const aa = async (n, scope) => { const c = await ev(contrastScan, scope); rec(c.length === 0, T(`${n}: WCAG AA`), c); const o = await ev(overflowX); rec(o <= 0, T(`${n}: no horizontal overflow`), o); };
    const centred = async (n, scope) => { const c = await ev(iconCentring, scope); rec(c.length === 0, T(`${n}: icons centred on their words`), c); };
    await p.goto(url(FILE, 'app/' + mode)); await w(900);

    /* the thread list and spinners */
    rec((await ev(topLine)) === 'none', T('no loading line over running rows'), await ev(topLine));
    const rows = await ev(() => {
      const hex = (c) => '#' + c.match(/\d+/g).slice(0, 3).map((x) => (+x).toString(16).padStart(2, '0')).join('');
      const v = (n) => getComputedStyle(document.documentElement).getPropertyValue(n).trim();
      const run = document.querySelector('.ll .ar.card.s-working:not([aria-current=true])'); const fail = document.querySelector('.ll .ar.s-failed:not([aria-current=true]) .ar-t');
      return { ring: !!run.querySelector('.spn-ring, .spn-dots'), tick: !!run.querySelector('.tick'), runT: hex(getComputedStyle(run.querySelector('.ar-t')).color), shim: getComputedStyle(run.querySelector('.ar-t')).backgroundClip, failT: hex(getComputedStyle(fail).color), t1: v('--t1'), t2: v('--t2') };
    });
    rec(rows.ring && rows.tick && rows.runT === rows.t1 && rows.shim !== 'text', T('running rows: bright title, spinner and clock, no title shimmer'), rows);
    rec(rows.failT === rows.t2, T('failed rows dim to the secondary ink'), rows);
    const words = await ev(() => { const st = [...document.querySelectorAll('.ll .ar.card.s-working .st18')]; return { work: st.filter((x) => x.querySelector('.spn-ring') && /^Working/.test(x.querySelector('.st18-l').textContent) && x.querySelector('.tick')).length, wait: st.filter((x) => x.querySelector('.spn-dots') && x.querySelector('.st18-l').textContent === 'Waiting').length, all: document.querySelectorAll('.ll .ar.card.s-working').length, bare: document.querySelectorAll('.ll .ar.card.s-working .st:not(.st18)').length }; });
    rec(words.work >= 3 && words.wait >= 1 && words.bare === 0, T('running rows read Working with the ring, Waiting with the dots, then the clock'), words);
    rec((await ev(() => BOT_IDS.join())) === GEO.join() && (await ev(() => !['leaf', 'heart', 'cloud', 'flower', 'star', 'blob'].some((k) => SHAPES[k]))), T('Pilot silhouettes are the ten geometric shapes; organic outlines are gone'));
    const subs = await ev(() => ({ sq: document.querySelectorAll('[data-mn] .dg .spn-sh18.is-square').length, ci: document.querySelectorAll('[data-mn] .dg .spn-sh18.is-circle').length, ring: document.querySelectorAll('[data-mn] .dg-r .spn-ring:not(.spn-sh18)').length, shim: document.querySelectorAll('[data-mn] .dg-t.sh18').length, live: document.querySelectorAll('[data-mn] .dg-r').length, brl: document.querySelectorAll('[data-mn] .dg .spn-braille, .ll .spn-braille').length }));
    rec(subs.sq >= 1 && subs.ci >= 1 && subs.ring >= 1 && subs.brl === 0, T('running subagents wear ring, square and circle, never braille'), subs);
    rec(subs.shim >= 3, T('running subagent names shimmer'), subs);
    rec((await ev(() => !!document.querySelector('[data-mn] .spn-dots'))), T('waiting on agents is dots'));
    let maxMoving = 0; for (let i = 0; i < 5; i++) { maxMoving = Math.max(maxMoving, await ev(movingSpinners)); await w(350); }
    rec(maxMoving >= 1 && maxMoving <= 3, T('at most three spinners move at once'), maxMoving);

    /* a subagent opens on its conversation: the prompt at the top, steps and what it said, its own composer */
    await click('[data-mn] .dg-r[data-dg="s2"]');
    const sub = await ev(() => { const i = document.querySelector('[data-ins-el]'); const f = i.querySelector('[data-ic18-flow]'); const first = f.querySelector('.flow').firstElementChild; const cz = i.querySelector('.cz-w'); return { prompt: first.matches('.ic18-ask') && !!first.querySelector('.m-you .bub') && /Write scene tests/.test(first.textContent), steps: f.querySelectorAll('.sx').length, said: f.querySelectorAll('.m-a').length, scene: !!f.querySelector('.wk.is-live [data-fold]') && !!f.querySelector('.sx.is-now .shim') && !!f.querySelector('.sx.is-now .spn'), line: getComputedStyle(cz).borderTopWidth + ' ' + getComputedStyle(cz.parentElement).borderTopWidth, real: !!cz.querySelector('.c18 [data-czplus18]') && !!cz.querySelector('[data-mic18]'), noOps: !/Terminal|Changes|Live trace|Files touched|>Pilot</.test(i.innerHTML.replace(/<textarea[\s\S]*?<\/textarea>/, '')), meta: (i.querySelector('.ic18-meta') || {}).textContent || '', atEnd: f.scrollHeight - f.scrollTop - f.clientHeight < 2, under: i.querySelector('.ic18-meta').getBoundingClientRect().top > i.querySelector('[data-ic18-q]').getBoundingClientRect().bottom }; });
    rec(sub.prompt && sub.steps >= 3 && sub.said >= 1 && sub.noOps, T('a subagent opens on its conversation: the prompt first, steps and what it said, no terminal or trace panel'), sub);
    rec(sub.scene && sub.real && sub.line === '0px 0px', T('the drawer is the thread scene: folded steps, the live line with its spinner and shimmer, the real composer, no divider'), sub);
    rec(/wt\/stage-tabs-2/.test(sub.meta) && /GPT-5\.5/.test(sub.meta) && sub.under && sub.atEnd, T('under its composer: worktree, model and clock; it opens on the newest line'), sub);
    await click('[data-ins-el] [data-ic18-q]'); await p.keyboard.type('Skip the Windows rerun'); await p.keyboard.press('Enter'); await w();
    rec((await ev(() => { const f = document.querySelector('[data-ic18-flow]'); const last = f.querySelector('.flow').lastElementChild; return last.matches('.m-you') && /Skip the Windows rerun/.test(last.textContent) && document.activeElement.matches('[data-ic18-q]') && document.activeElement.value === ''; })), T('Message sends to that worker and shows in its conversation'));
    await aa('subagent conversation', '[data-ins-el] *');
    await click('[data-ins-el] [data-ins-close]');
    await p.click('[data-mn] .dg-r[data-dg="s1"]', { button: 'right' }); await w();
    await click('.menu [data-ctx="submsg"]');
    rec((await ev(() => document.querySelector('[data-ins-el]').dataset.sub === 's1' && document.activeElement.matches('[data-ic18-q]'))), T('Message it from the menu opens that conversation, focused'));
    await click('[data-ins-el] [data-ins-close]');

    /* people and Pilots */
    rec((await ev(() => document.querySelectorAll('[data-app] .person.dav-p svg.dav18').length)) >= 3 && (await ev(() => [...document.querySelectorAll('[data-app] .person')].filter((e) => e.getBoundingClientRect().width && !e.querySelector('svg')).length)) === 0, T('people wear dithered spheres, never letters'));
    const specks = await ev(() => DAV_IDS.map((id) => { const svg = davSvg(id, '#5eead4', 40); const d = svg.match(/<path d="([^"]*)" fill="#5eead4"/)[1]; const on = new Set(); for (const m of d.matchAll(/M(\d+) (\d+)h(\d+)/g)) for (let i = 0; i < +m[3]; i++) on.add(`${+m[1] + i},${m[2]}`); let lone = 0; for (const c of on) { const [x, y] = c.split(',').map(Number); let k = 0; for (let dy = -1; dy <= 1; dy++) for (let dx = -1; dx <= 1; dx++) if ((dx || dy) && on.has(`${x + dx},${y + dy}`)) k++; if (k < 2) lone++; } return lone; }));
    rec(specks.every((n) => n === 0), T('people spheres carry no stray specks around the subject'), specks);
    await centred('thread view');
    await aa('thread view');

    /* composer */
    const cz = await ev(() => { const g = (q) => document.querySelector('[data-mn] .c18 ' + q); const r = (e) => e.getBoundingClientRect(); const go = g('.c18-go'); return { plus: !!g('.c18-plus'), mic: !!g('[data-mic18]'), pill: g('.c18-me').textContent.trim(), round: Math.abs(r(go).width - r(go).height) < 1 && parseFloat(getComputedStyle(go).borderRadius) >= r(go).width / 2 }; });
    rec(cz.plus && cz.mic && cz.round && /Opus 5\.5/.test(cz.pill) && /High/.test(cz.pill), T('composer: round plus, one model pill, mic, round send'), cz);
    rec((await ev(permInComposer)) === 0, T('no permission control in the composer'));
    await click('[data-mn] [data-mic18]'); rec((await ev(() => document.querySelector('[data-mn] [data-mic18]').getAttribute('aria-pressed'))) === 'true', T('the mic toggles listening')); await click('[data-mn] [data-mic18]');

    /* picker */
    await click('[data-mn] .c18-me');
    const pk = await ev(() => ({ fav: [...document.querySelector('.menu.mp18 .mp18-l').children].findIndex((c) => c.matches('.mp18-sep')), more: !!document.querySelector('.menu [data-mp18-more]'), es: !!document.querySelector('.menu [data-es17]'), h: document.querySelector('.menu.mp18').getBoundingClientRect().height }));
    rec(pk.fav >= 3 && pk.fav <= 6 && pk.more && !pk.es && pk.h < 360, T('picker: a short favourites list, More Models, no slider until a model is clicked'), pk);
    rec(!(await ev(() => !!document.querySelector('.menu .mp18-ed, .menu [data-mp18-edit]'))), T('picker: no hidden Edit link'));
    const lx0 = await ev(() => document.querySelector('.menu .mp18-main').getBoundingClientRect().left);
    const mb0 = await ev(() => document.querySelector('.menu').getBoundingClientRect().bottom);
    rec(JSON.stringify(await ev(() => [...document.querySelectorAll('.menu .mp18-l > .mp18-r [data-model17]')].map((b) => b.dataset.model17))) === JSON.stringify(['Opus 5.5', 'GPT-5.5', 'Sonnet 5.5', 'Grok Build 0.1', 'Gemini 3']), T('starred models come first, most used on top'));
    await click('.menu [data-model17="Opus 5.5"]');
    const es = await ev(() => { const s = document.querySelector('.menu .es18'); const th = s.querySelector('.es18-th').getBoundingClientRect(); const m = document.querySelector('.menu').getBoundingClientRect(); const l = document.querySelector('.menu .mp18-main').getBoundingClientRect(); const x = document.querySelector('.menu [data-mp18-x]').getBoundingClientRect(); const dots = [...s.querySelectorAll('.es18-d')].map((d) => d.getBoundingClientRect().left); const xw = document.querySelector('.menu [data-mp18-xw]'); return { gap: dots[1] - dots[0], slide: getComputedStyle(xw).transitionProperty + ' ' + getComputedStyle(xw).transitionDuration, mb: m.bottom, stops: s.querySelectorAll('[data-eff17]').length, dots: s.querySelectorAll('.es18-d').length, lab: [...s.querySelector('.es18-lab').children].map((x) => x.textContent).join(' '), fader: th.height > th.width && th.width >= 20 && parseFloat(getComputedStyle(s.querySelector('.es18-th')).borderRadius) <= 6 && parseFloat(getComputedStyle(s.querySelector('.es18-tr')).borderRadius) <= 8, left: th.left, under: x.top >= l.bottom - 1 && x.width >= l.width, listLeft: l.left, onScreen: m.bottom <= innerHeight && m.right <= innerWidth && m.left >= 0, open: document.querySelector('.menu [data-model17="Opus 5.5"]').getAttribute('aria-expanded') }; });
    rec(es.stops === 6 && es.dots === 6 && es.lab === 'Faster Smarter' && es.fader && es.onScreen && es.under && es.open === 'true' && es.gap >= 40, T('clicking a model slides the slider open under the list: six well spaced dot stops, Faster and Smarter, a wide rectangular thumb on a squared track, on screen'), es);
    rec(/grid-template-rows/.test(es.slide) && parseFloat(es.slide.split(' ').pop()) <= 0.2 && Math.abs(es.mb - mb0) < 1, T('the slider slides open in 180 ms and the menu grows upward from the pill'), { slide: es.slide, mb0, mb: es.mb });
    rec(Math.abs(es.listLeft - lx0) < 1, T('the list stays where it was when the slider pops out'), [lx0, es.listLeft]);
    await click('.menu [data-eff17="Extra high"]'); await w(250);
    const ex = await ev(() => { const s = document.querySelector('.menu .es18'); const th = s.querySelector('.es18-th').getBoundingClientRect(); const f = s.querySelector('.es18-fill').getBoundingClientRect(); return { left: th.left, fillEnd: f.right, thEnd: th.right, trig: document.querySelector('[data-mn] .c18-me').textContent }; });
    rec(ex.left > es.left + 40 && Math.abs(ex.fillEnd - ex.thEnd) <= 3 && /X-high/.test(ex.trig), T('the thumb glides to Extra high and the fill follows it'), ex);
    await click('.menu [data-eff17="Ultracode"]'); await w(250);
    const ul = await ev(() => { const s = document.querySelector('.menu .es18'); return { ultra: s.classList.contains('is-ultra'), px: s.querySelectorAll('.es18-px rect').length, op: getComputedStyle(s.querySelector('.es18-px')).opacity, ascii: /[░▒▓█]/.test(document.querySelector('.menu').textContent) || !!document.querySelector('.menu .es17-asc') }; });
    rec(ul.ultra && ul.px > 60 && ul.op === '1' && !ul.ascii, T('Ultracode fills gray into violet in fine pixels, no ASCII'), ul);
    const tr = await p.locator('.menu .es18-tr').boundingBox();
    await p.mouse.move(tr.x + 6, tr.y + tr.height / 2); await p.mouse.down(); await p.mouse.move(tr.x + tr.width * 0.42, tr.y + tr.height / 2, { steps: 6 }); await p.mouse.up(); await w(200);
    rec(/Medium|High/.test(await ev(() => document.querySelector('[data-mn] .c18-me').textContent)), T('dragging the track picks the nearest stop'));
    await aa('picker with effort');
    await centred('picker', '.menu .ic');
    await click('.menu [data-mp18-fav="Gemini 3"]');
    rec(!(await ev(() => [...document.querySelectorAll('.menu .mp18-l > .mp18-r')].some((r) => /Gemini 3/.test(r.textContent)))), T('unstarring takes a model out of favourites'));
    await click('.menu [data-mp18-more]');
    rec((await ev(() => /Haiku 5\.5/.test(document.querySelector('.menu .mp18-l').textContent) && /Gemini 3/.test(document.querySelector('.menu .mp18-l').textContent))), T('More Models opens the rest'));
    await click('.menu [data-model17="Sonnet 5.5"]');
    rec(/Sonnet 5\.5/.test(await ev(() => document.querySelector('[data-mn] .c18-me').textContent)) && (await ev(() => (document.querySelector('.menu .mp18-xh b') || {}).textContent)) === 'Sonnet 5.5', T('clicking another model picks it and its slider pops out'));
    await click('.menu [data-eff17="Low"]'); await click('.menu [data-mp18-done]');
    rec(!(await ev(() => !!document.querySelector('.menu'))) && /Low/.test(await ev(() => document.querySelector('[data-mn] .c18-me').textContent)), T('Done closes the picker on Sonnet 5.5 at Low'));
    await click('[data-mn] .c18-me'); await click('.menu [data-model17="Opus 5.5"]'); await click('.menu [data-model17="Sonnet 5.5"]');
    rec((await ev(() => document.querySelector('.menu [data-es17-v]').textContent)) === 'Low', T('the effort is remembered for that model next time'));
    await p.keyboard.press('Escape'); await w();

    /* menus */
    await click('[data-appmenu18]');
    rec((await ev(() => { const m = document.querySelector('.menu.m18-app'); return !!m && /Settings/.test(m.textContent) && /Quit Nova/.test(m.textContent) && /New thread/.test(m.textContent); })), T('the Nova menu opens'));
    await centred('Nova menu', '.menu .ic'); await aa('Nova menu', '.menu *');
    await p.keyboard.press('Escape'); await w();
    await click('[data-quick18]');
    rec((await ev(() => { const m = document.querySelector('.menu.m18'); return !!m && /Create Pilot/.test(m.textContent) && /New routine/.test(m.textContent); })), T('the plus menu opens'));
    await p.keyboard.press('Escape'); await w();
    await p.keyboard.press('Control+k'); await w();
    rec((await ev(() => { const l = document.querySelector('[data-cmdk-layer]'); return l && !l.hidden && !!l.querySelector('[data-ck-q]'); })), T('Ctrl K opens search'));
    await p.keyboard.press('Escape'); await w();
    await click('[data-mn] [data-czplus18]');
    rec((await ev(() => /Files/.test((document.querySelector('.menu.m18') || {}).textContent || ''))), T('the composer plus opens attach')); await p.keyboard.press('Escape'); await w();

    /* tools */
    await click('[data-tools]');
    rec(!(await ev(toolsProse)) && (await ev(() => document.querySelectorAll('.th18-t').length)) === 8 && (await ev(() => document.querySelectorAll('.th18-t i').length)) === 0, T('Tools: eight plain cards, no helper prose'));
    rec((await ev(() => (document.querySelector('.th18-h') || {}).textContent || '')).startsWith('Running'), T('Tools: a Running strip under the cards'));
    await click('[data-tools-plus18]');
    rec((await ev(() => { const m = document.querySelector('.menu.tp18'); return !!m && m.querySelector('input').placeholder === 'Open any file, URL, ...' && m.querySelectorAll('.k18-k').length >= 8; })), T('the plus searches: Open any file, URL, with shortcuts'));
    await p.keyboard.type('term'); await w();
    rec((await ev(() => [...document.querySelectorAll('.menu.tp18 [data-add]')].map((b) => b.dataset.add).join())) === 'terminal', T('typing filters what to open'));
    await p.keyboard.press('Enter'); await w();
    rec((await ev(() => document.querySelector('[data-pnl]').dataset.tool)) === 'terminal', T('Enter opens it'));
    await aa('tools'); await centred('tools', '[data-pnl] .ic');
    await click('[data-pnl] [data-tab="traces"], [data-pnl] [data-tools-plus18]');
    if (await ev(() => !!document.querySelector('.menu.tp18'))) await click('.menu.tp18 [data-add="traces"]');
    const trc = await ev(() => ({ ph: document.querySelectorAll('.tr18-g.is-phase').length, ag: document.querySelectorAll('.tr18-g.is-agent').length, spans: document.querySelectorAll('.tr18-s').length }));
    rec(trc.ph === 3 && trc.ag === 7 && trc.spans === 0, T('Traces fold into three phases and seven agents, spans hidden'), trc);
    await click('[data-tr18="a:s2"]');
    rec((await ev(() => document.querySelectorAll('.tr18-s').length)) >= 3, T('opening an agent shows its spans'));
    await aa('traces');
    await click('[data-panel-close]');

    /* pull request #352: the thread row's number opens it in the right half, beside the thread */
    const pvTool = () => ev(() => document.querySelector('[data-pnl]').dataset.tool);
    await click('.ll [data-row="t1"] .ar-pr18[data-pr18="352"]');
    const pv = await ev(() => { const pn = document.querySelector('[data-pnl]'); const t = (q) => (pn.querySelector(q) || {}).textContent || ''; const tab = [...pn.querySelectorAll('.pn-h .pt-t')].find((b) => b.getAttribute('aria-selected') === 'true'); return { tool: pn.dataset.tool, cur: document.querySelector('[data-app]').dataset.cur, snap: document.querySelector('[data-app]').dataset.snap, tab: tab ? tab.textContent.trim() : '', tabIcon: !!(tab && tab.querySelector('.ic svg')), close: !!pn.querySelector('.pn-h [data-tab-close="pr"]'), plus: !!pn.querySelector('.pn-h [data-tools-plus18]'), expand: !!pn.querySelector('.pn-h [data-expand]'), repo: t('.pv18-repo'), merge: (pn.querySelector('[data-pv18-merge]') || {}).className || '', refresh: !!pn.querySelector('[data-pv18-refresh]'), title: t('.pv18-t'), by: t('.pv18-by'), cmd: t('.pv18-cmd'), br: t('.pv18-br'), fs: t('.pv18-fs'), tabs: [...pn.querySelectorAll('.pv18-tabs [role=tab]')].map((b) => b.textContent).join(), pill: t('[data-pv18-pill]'), ring: !!pn.querySelector('[data-pv18-pill] .spn-ring') }; });
    rec(pv.tool === 'pr' && pv.cur === 't1' && pv.snap === '50' && pv.tab === '#352' && pv.tabIcon && pv.close && pv.plus && pv.expand, T('#352 in the thread row opens its PR tab in a 50/50 split: PR icon, #352, close, plus, expand'), pv);
    rec(/acme\/nova#352/.test(pv.repo) && /pri/.test(pv.merge) && pv.refresh && pv.title === 'Stage tabs keyed by ArtifactId with room_stage_tabs persistence' && /Maya Chen\s*updated just now/.test(pv.by) && pv.cmd === 'gh pr checkout 352', T('PR header: repo link, Merge and Refresh, title, author and the checkout command'), pv);
    rec(/^main\s*v2\/stage-tabs$/.test(pv.br.trim()) && /6 files\s*\+412\s*−?-?88/.test(pv.fs.replace('−', '-')) && pv.tabs === 'Summary,Timeline,Code' && pv.pill === '1 of 9 running' && pv.ring, T('PR header: branch route, 6 files +412 -88, Summary Timeline Code, a running checks pill with the ring'), pv);
    const sm = await ev(() => { const b = document.querySelector('[data-pv18-body]'); return { body: b.dataset.pv18Body, adds: b.querySelectorAll('[data-pv18-add]').length, hs: [...b.querySelectorAll('.pv18-md h3')].map((h) => h.textContent).join(), rows: b.querySelectorAll('.pv18-tb tbody tr').length, watch: (b.querySelector('[data-pv18-watch]') || {}).getAttribute && b.querySelector('[data-pv18-watch]').getAttribute('aria-checked'), bot: !!b.querySelector('.pv18-chip .pf svg.bot18') }; });
    rec(sm.body === 'summary' && sm.adds === 2 && sm.hs === 'Summary,Proof,Key changes' && sm.rows === 4 && sm.watch === 'true' && sm.bot, T('Summary: reviewers and labels with add, the description with a proof table, Watch until it lands'), sm);
    await aa('PR summary', '[data-pnl] *'); await centred('PR summary', '[data-pnl] .ic');
    await click('[data-pv18-watch]');
    rec((await ev(() => document.querySelector('[data-pv18-watch]').getAttribute('aria-checked'))) === 'false', T('Watch until it lands toggles'));
    await click('[data-pv18-add="rev"]'); await click('.menu [data-pv18-pick="rev:priya"]');
    rec((await ev(() => /Priya Rao/.test(document.querySelector('.pv18-meta').textContent))), T('adding a reviewer from the plus shows them'));
    await click('[data-pv18-desc]');
    rec((await ev(() => !document.querySelector('.pv18-md') && document.querySelector('[data-pv18-desc]').getAttribute('aria-expanded') === 'false')), T('the description folds'));
    await click('[data-pv18-desc]');
    await click('.pv18-tabs [data-pv18-tab="timeline"]');
    const tl = await ev(() => { const b = document.querySelector('[data-pv18-body]'); return { body: b.dataset.pv18Body, commits: b.querySelectorAll('.pv18-cm').length, review: !!b.querySelector('.pv18-rv .pf svg.bot18') && /pr-bot/.test(b.querySelector('.pv18-rv').textContent) && /Approved/.test(b.querySelector('.pv18-rv').textContent), dither: b.querySelectorAll('.pv18-rv .pf .dav').length, checks: b.querySelectorAll('[data-pv18-check]').length, run: b.querySelectorAll('[data-pv18-check] .spn-ring').length, logs: b.querySelectorAll('[data-pr-check-log]').length }; });
    rec(tl.body === 'timeline' && tl.commits === 3 && tl.review && tl.dither === 0 && tl.checks === 9 && tl.run === 1 && tl.logs === 0, T('Timeline: three commits, the pr-bot verdict on its geometric silhouette, nine checks with one running'), tl);
    await click('[data-pv18-check="rust-windows"]');
    const lg = await ev(() => { const l = document.querySelector('[data-pr-check-log="rust-windows"]'); return { open: !!l && l.getBoundingClientRect().height > 60, txt: l ? l.textContent : '', exp: document.querySelector('[data-pv18-check="rust-windows"]').getAttribute('aria-expanded'), mono: l ? getComputedStyle(l.querySelector('pre')).fontFamily : '' }; });
    rec(lg.open && /cargo nextest run/.test(lg.txt) && lg.exp === 'true' && /Geist Mono|monospace/.test(lg.mono), T('a check row expands its log in place'), lg);
    await aa('PR timeline', '[data-pnl] *'); await centred('PR timeline', '[data-pnl] .ic');
    await click('[data-pv18-check="rust-windows"]');
    rec((await ev(() => document.querySelectorAll('[data-pr-check-log]').length)) === 0, T('and folds it again'));
    await click('.pv18-tabs [data-pv18-tab="code"]');
    const cd = await ev(() => { const b = document.querySelector('[data-pv18-body]'); return { body: b.dataset.pv18Body, files: b.querySelectorAll('[data-pv18-file]').length, cur: (b.querySelector('[data-pv18-file][aria-current=true] .pv18-fn') || {}).textContent, path: b.querySelector('.pv18-dvh .mono').textContent, add: b.querySelectorAll('.hl.add').length, del: b.querySelectorAll('.hl.del').length, hl: b.querySelectorAll('.hl code .tk-k').length, note: !!b.querySelector('.pv18-note .pf svg.bot18'), work: !!b.querySelector('[data-pv18-work]') }; });
    rec(cd.body === 'code' && cd.files === 6 && cd.cur === 'tabs.rs' && cd.path === 'native/scenes/src/stage/tabs.rs' && cd.add >= 2 && cd.del >= 1 && cd.hl >= 3 && cd.note && cd.work, T('Code: six files, a syntax-highlighted hunk, pr-bot\'s inline note with Work on this'), cd);
    await aa('PR code', '[data-pnl] *'); await centred('PR code', '[data-pnl] .ic');
    await click('[data-pv18-file="4"]');
    rec((await ev(() => document.querySelector('.pv18-dvh .mono').textContent)) === 'docs/CORE-API.md' && !(await ev(() => !!document.querySelector('.pv18-note'))), T('picking another file shows its diff'));
    await click('[data-pv18-file="2"]'); await click('[data-pv18-work]');
    rec(/Sent to Shipper/.test(await ev(() => document.querySelector('.pv18-note').textContent)), T('Work on this hands the note to the thread'));
    await click('[data-pv18-refresh]'); await w(800);
    const rf = await ev(() => ({ pill: document.querySelector('[data-pv18-pill]').textContent, ring: !!document.querySelector('[data-pv18-pill] .spn'), ov: [...document.querySelectorAll('[data-mn] [data-pr18="352"]')].map((x) => x.textContent).join() }));
    rec(rf.pill === '9 of 9 passing' && !rf.ring && /9\/9/.test(rf.ov), T('Refresh settles the running check: 9 of 9 passing, and the Overview follows'), rf);
    let pvMoving = 0; for (let i = 0; i < 3; i++) { pvMoving = Math.max(pvMoving, await ev(movingSpinners)); await w(300); }
    rec(pvMoving <= 3, T('with the PR open, at most three spinners move'), pvMoving);
    await click('[data-pnl] [data-panel-close]');
    /* the Overview's #352 opens the same tab */
    await click('[data-mn] .ovz [data-pr18="352"]');
    rec((await pvTool()) === 'pr', T('#352 in the Overview opens the PR tab'));
    /* Tools plus: source control; Issues start a coding thread in one click */
    await click('[data-pnl] [data-tools-plus18]');
    rec((await ev(() => { const m = document.querySelector('.menu.tp18'); return !!m && !!m.querySelector('[data-add="prs"]') && !!m.querySelector('[data-add="issues"]') && !!m.querySelector('[data-pr18="352"]'); })), T('the Tools plus offers Pull requests, Issues and #352'));
    await click('.menu.tp18 [data-add="issues"]');
    const is = await ev(() => { const pn = document.querySelector('[data-pnl]'); const r = pn.querySelector('[data-issue18="348"]'); return { tool: pn.dataset.tool, n: pn.querySelectorAll('[data-issue18]').length, link: !!(r && r.querySelector('[data-pr18="352"]')), start: !!(r && r.querySelector('[data-iss18-start="348"]')) }; });
    rec(is.tool === 'issues' && is.n === 3 && is.link && is.start, T('Issues: #348 linked to #352 with Start coding thread'), is);
    await click('[data-iss18-start="348"]');
    rec(/Thread started/.test(await ev(() => document.querySelector('[data-issue18="348"]').textContent)), T('Start coding thread starts one'));
    await aa('Issues', '[data-pnl] *');
    await click('[data-pnl] [data-tools-plus18]'); await click('.menu.tp18 [data-add="prs"]');
    rec((await ev(() => document.querySelectorAll('[data-pnl] .pv18-pl[data-pr18]').length)) === 3 && (await ev(() => document.querySelectorAll('[data-pnl] .pv18-pl[data-open-thread]').length)) === 3, T('Pull requests lists three PRs and their worktrees'));
    await aa('Pull requests', '[data-pnl] *');
    await click('[data-pnl] .pv18-pl[data-pr18="352"]');
    rec((await pvTool()) === 'pr', T('#352 in Pull requests opens it'));
    await click('[data-pnl] [data-panel-close]');

    /* agents talking to agents: relay cards with a direction, a time and a state; either name opens that session */
    const rl = await ev(() => { const c = (id) => document.querySelector(`[data-mn] [data-relay18="${id}"]`); const r1 = c('r1'), r2 = c('r2'); const ho = document.querySelector('[data-mn] [data-handoff18]'); const who = (r) => [...r.querySelectorAll('.rl18-h [data-relay-who]')].map((b) => b.textContent); return { r1: r1 && who(r1), arrow: !!(r1 && r1.querySelector('.rl18-h .rl18-to')), st1: r1 && r1.querySelector('.rl18-st').textContent, re: r1 && (r1.querySelector('.rl18-re') || {}).textContent, msg: r1 && r1.querySelector('.rl18-m').textContent, st2: r2 && r2.querySelector('.rl18-st').textContent, marks: r1 && r1.querySelectorAll('svg.sm18').length, moving: r1 && r1.querySelectorAll('.spn').length, line: r1 && getComputedStyle(r1).boxShadow, ho: ho && ho.textContent.replace(/\s+/g, ' ').trim(), hoBot: !!(ho && ho.querySelector('.pf svg.bot18')) }; });
    rec(JSON.stringify(rl.r1) === '["Tab model in seq-shell","Scene tests for tabs"]' && rl.arrow && rl.st1 === 'Replied' && rl.st2 === 'Delivered' && rl.marks === 3 && rl.moving === 0 && /inset/.test(rl.line), T('relay card: sender, arrow, receiver as still geometric marks, on a hairline, Replied and Delivered'), rl);
    rec(/Updated StageTabRecord key to ArtifactId/.test(rl.msg) && /Scene tests pass for two pages; 0 flakes on rerun/.test(rl.re), T('relay card: the message, and the reply nested under it'), rl);
    rec(/^Stage tabs@pr-botReady for diff audit on #3522:18 pmWaiting$/.test(rl.ho) && rl.hoBot, T('handoff strip: Stage tabs to @pr-bot on its geometric silhouette, Waiting'), rl);
    await aa('agent comms', '[data-mn] .rl18-l *'); await centred('agent comms', '[data-mn] .rl18-l .ic');
    await click('[data-mn] [data-relay18="r1"] [data-relay-who="s2"]');
    rec((await ev(() => { const i = document.querySelector('[data-ins-el]'); return !!i && i.dataset.sub === 's2' && !!i.querySelector('[data-relay18="r1"]'); })), T('clicking the receiver opens its conversation, with the relay in it'));
    await click('[data-ins-el] [data-ins-close]');
    await click('[data-mn] [data-relay18="r1"] [data-relay-who="s1"]');
    rec((await ev(() => (document.querySelector('[data-ins-el]') || {}).dataset.sub)) === 's1', T('clicking the sender opens its conversation'));
    await click('[data-ins-el] [data-ins-close]');
    await click('[data-mn] [data-handoff18] [data-pr18="352"]');
    rec((await pvTool()) === 'pr', T('#352 in the handoff opens the PR'));
    await click('[data-pnl] [data-panel-close]');

    /* rooms */
    await click('[data-rail=work]');
    await click('[data-newmsg18]');
    const nm = await ev(() => { const m = document.querySelector('.menu.nm18'); return m ? { ppl: m.querySelectorAll('[data-open-chat^="dm:"] .person').length, pil: m.querySelectorAll('[data-open-chat^="dm:"] .pf').length, chan: m.querySelectorAll('[data-open-chat^="chan:"]').length } : null; });
    rec(nm && nm.ppl >= 2 && nm.pil >= 3 && nm.chan >= 1, T('Workspace New message lists people, Pilots and channels'), nm);
    await click('.menu.nm18 [data-open-chat="dm:maya"]');
    rec((await ev(() => document.querySelector('[data-app]').dataset.chat)) === 'dm:maya' && (await ev(() => /Message Maya/.test(document.querySelector('[data-mn] textarea').placeholder))), T('picking a person opens that conversation'));
    await aa('direct message');
    await click('[data-open-chat="chan:engineering"]');
    rec((await ev(pilotsDither)) === 0 && (await ev(() => document.querySelectorAll('[data-app] .pf svg.bot18').length)) >= 4, T('Pilots wear open-bot-avatar silhouettes, never dither'));
    const room = await ev(() => ({ bots: document.querySelectorAll('[data-mn] .cm .pf svg.bot18').length, people: document.querySelectorAll('[data-mn] .cm .person.dav-p').length, cards: document.querySelectorAll('[data-mn] [data-ts18-card]').length }));
    rec(room.bots >= 2 && room.people >= 2 && room.cards === 2, T('#engineering: people and Pilots, and two tool setup cards'), room);
    const cta = await ev(() => { const b = document.querySelector('[data-ts18="github:connect"]'); const pl = getComputedStyle(document.documentElement).getPropertyValue('--plan').trim(); const t = document.createElement('i'); t.style.color = pl; document.body.appendChild(t); const want = getComputedStyle(t).color; t.remove(); const cs = getComputedStyle(b); return { bg: cs.backgroundColor, want, text: b.textContent.trim(), h: b.getBoundingClientRect().height }; });
    rec(cta.bg === cta.want && cta.text === 'Connect GitHub' && cta.h >= 30, T('Connect GitHub is the violet button'), cta);
    await click('[data-ts18="github:connect"]');
    rec((await ev(() => !!document.querySelector('[data-ts18-card="github"] .spn-arc'))), T('Connect GitHub shows the arc'));
    await w(1000);
    rec(/GitHub connected/.test(await ev(() => document.querySelector('[data-ts18-card="github"]').textContent)), T('then GitHub is connected'));
    await aa('room'); await centred('room', '[data-mn] .ic');
    if (await ev(() => document.querySelector('[data-app]').dataset.panelOn !== 'on')) await click('[data-tb] [data-panel-toggle]');
    const det = await ev(() => ({ secs: [...document.querySelectorAll('[data-pnl] .dx18-s h3 span:first-child')].map((x) => x.textContent), exp: !!document.querySelector('[data-pnl] [data-export18]'), stats: document.querySelectorAll('[data-pnl] .dx17-stats').length }));
    rec(['Members', 'Threads', 'Outputs', 'Routines'].every((s) => det.secs.includes(s)) && det.exp && det.stats === 0, T('channel details: members, threads, outputs, routines, export'), det);
    await aa('room details');
    await click('[data-open-chat="dm:Scout"]');
    if (await ev(() => document.querySelector('[data-app]').dataset.panelOn !== 'on')) await click('[data-tb] [data-panel-toggle]');
    rec((await ev(() => !!document.querySelector('[data-pnl] [data-open-chat="dm:Scout"]') && !!document.querySelector('[data-pnl] [data-export18]') && /Active threads/.test(document.querySelector('[data-pnl]').textContent))), T('Pilot details: Message, Export, active threads'));
    rec((await ev(() => (document.querySelector('[data-pnl] .pf svg.bot18 path') || { getAttribute: () => '' }).getAttribute('d') === SHAPES.diamond.d)), T('Scout wears the Diamond silhouette'));
    const run = await ev(() => ({ det: (document.querySelector('[data-pnl] .dx18-hd [data-pilot-run]') || {}).textContent, head: (document.querySelector('[data-tb] [data-pilot-run]') || {}).textContent }));
    rec(run.det === 'Opus 5.5High' && run.head === 'Opus 5.5High', T('Pilot details and the Pilot header say which model and effort it runs on'), run);
    await aa('Pilot details');
    await click('[data-rail=code]');

    /* Command Center */
    await click('[data-view-go=cc]');
    await p.click('[data-cc-tab=machines]'); await p.click('[data-view-go=customize]');
    const fade = await ev(() => { const mn = document.querySelector('[data-mn]'); const c = mn.firstElementChild; const cs = getComputedStyle(c); return { on: mn.classList.contains('v18-in'), name: cs.animationName, dur: parseFloat(cs.animationDuration), ease: cs.animationTimingFunction }; });
    rec(fade.on && fade.name === 'v18in' && fade.dur > 0 && fade.dur <= 0.16, T('moving to another screen fades in within 160 ms, ease-out'), fade);
    await w(); await click('[data-view-go=cc]');
    rec((await ev(() => document.querySelectorAll('.k18-row .k18').length)) === 4 && !(await ev(() => !!document.querySelector('.k17-mini'))), T('Control: four clean cards, no telemetry line'));
    await aa('Control'); await centred('Control', '[data-mn] .ic');
    await click('[data-cc-tab=machines]'); await click('[data-mach18="mini"]');
    rec(/Notify[\s\S]*Schedule/.test(await ev(() => document.querySelector('[data-mach-row="mini"]').textContent)), T('Machines unfold with notify and schedule'));
    await click('[data-mnot18="mini:quiet:night"]');
    rec((await ev(() => document.querySelector('[data-mnot18="mini:quiet:night"]').getAttribute('aria-pressed'))) === 'true', T('quiet hours set'));
    await aa('Machines');
    await click('[data-machv18="mesh"]');
    rec((await ev(() => document.querySelectorAll('[data-mesh-graph] .mg17-n[data-mesh]').length)) === 5, T('Machines shows the mesh graph'));
    await click('[data-cc-tab=memory]');
    rec((await ev(() => [...document.querySelectorAll('.mm18-r')].every((r) => r.querySelectorAll('.mm18-st > span').length === 5))) && (await ev(() => document.querySelectorAll('.mm18-r').length)) >= 6, T('Memory: every entry shows hits, scope, recency, lookup and outcome'));
    await aa('Memory'); await centred('Memory', '[data-mn] .ic');
    await click('[data-mem-scope="personal"]');
    const k0 = await ev(() => document.querySelector('[data-mem-scope="team"] .num').textContent);
    await click('[data-mm18-edit="personal:0"]');
    const ed = await ev(() => { const r = document.querySelector('.mm18-r.is-edit'); return { focus: document.activeElement && document.activeElement.matches('[data-mm18-ta]'), secs: [...r.querySelectorAll('.mm18-lb')].map((x) => x.textContent).join(), buttons: r.querySelectorAll('button:not(.lnk)').length }; });
    rec(ed.focus && ed.secs === 'Memory,Kind,Scope,Learned from' && ed.buttons === 2, T('Edit opens the memory as four plain sections with two controls, text focused'), ed);
    await aa('Memory edit');
    await p.fill('[data-mm18-ta]', 'Rows at 34 px in every list, 30 in menus'); await p.selectOption('[data-mm18-f=scope]', 'team'); await p.selectOption('[data-mm18-f=kind]', 'Convention'); await click('[data-mm18-save]');
    rec(!(await ev(() => /Rows at 34 px in every list, 30/.test(document.querySelector('[data-mem-grid]').textContent))) && (await ev(() => document.querySelector('[data-mem-scope="team"] .num').textContent)) === String(+k0 + 1), T('Done moves it to Team and the counts follow'));
    await click('[data-mem-scope="team"]');
    rec((await ev(() => { const r = document.querySelector('[data-mem-grid] .mm18-r'); return /Rows at 34 px in every list, 30 in menus/.test(r.textContent) && r.querySelector('.mm18-k').textContent === 'Convention'; })), T('the edited memory leads Team, with its new kind'));
    const n0 = await ev(() => document.querySelectorAll('.mm18-r').length);
    await click('[data-mm18-edit="team:0"]'); await click('[data-mm18-del]');
    rec((await ev(() => document.querySelectorAll('.mm18-r').length)) === n0 - 1, T('the bin deletes it'));
    await click('[data-mm18-edit="team:0"]'); await p.keyboard.type(' typo'); await p.keyboard.press('Escape'); await w();
    rec(!(await ev(() => !!document.querySelector('[data-mm18-ta]'))) && !(await ev(() => / typo/.test(document.querySelector('[data-mem-grid]').textContent))), T('Escape cancels an edit and keeps the old text'));
    await click('[data-mem-scope="personal"]');
    await click('[data-mem-view=audit]');
    const au0 = await ev(() => { const l = document.querySelector('[data-audit]'); l.dataset.mark = 'kept'; const r = document.querySelector('.au16-r[data-aud="2"]').getBoundingClientRect(); return { top: r.top, sc: document.querySelector('[data-mn] .col').scrollTop }; });
    await p.click('.au16-r[data-aud="1"]'); await w(40);
    const mid = await ev(() => { const f = document.querySelector('.au18-f'); return f ? f.getBoundingClientRect().height : -1; });
    await w(260);
    const au1 = await ev(() => { const l = document.querySelector('[data-audit]'); const f = document.querySelector('.au18-f'); return { same: l.dataset.mark === 'kept', sc: document.querySelector('[data-mn] .col').scrollTop, h: f ? f.getBoundingClientRect().height : 0, exp: document.querySelector('.au16-r[data-aud="1"]').getAttribute('aria-expanded'), dur: f ? getComputedStyle(f).transitionDuration : '' }; });
    rec(au1.same && au1.sc === au0.sc && au1.h > 100 && mid >= 0 && mid < au1.h && au1.exp === 'true' && parseFloat(au1.dur) <= 0.16, T('an audit row folds open in place: nothing redraws or jumps, 160 ms'), { au0, mid, au1 });
    await click('.au16-r[data-aud="3"]'); await w(300);
    rec((await ev(() => document.querySelectorAll('.au16.is-open').length === 1 && document.querySelectorAll('.au16-p').length === 1 && document.querySelector('.au16-r[data-aud="3"]').getAttribute('aria-expanded') === 'true')), T('opening another row folds the first'));
    await aa('Audit');
    await click('[data-mem-view=memory]');
    await click('[data-cc-tab=usage]'); await aa('Usage');

    /* Customize */
    await click('[data-view-go=customize]');
    const tabs = await ev(() => [...document.querySelectorAll('.cu18 .ccs [data-cust] svg path')].map((x) => x.getAttribute('d').slice(0, 10)));
    rec(tabs.length === 4 && tabs[1] === 'M215.79,11' && tabs[2] === 'M240,128a8' && tabs[3] === 'M245.11,60', T('Customize tabs: lightning, pulse and planet from Phosphor'), tabs);
    rec((await ev(() => (document.querySelector('[data-plug="github"]') || document.body).closest('.cu-r').querySelector('.cu-i svg').getAttribute('viewBox'))) === '0 0 24 24', T('Plugins wear the real GitHub logo'));
    await click('[data-cust=routines]');
    rec(/made by Scout/.test(await ev(() => document.querySelector('[data-mn]').textContent)), T('Routines show the ones Pilots made'));
    await aa('Routines'); await centred('Routines', '[data-mn] .ic');
    await click('[data-cust=mcp]');
    const cn = await ev(() => ({ n: document.querySelectorAll('.cn18').length, gh: (document.querySelector('[data-conn18="github"] svg path') || { getAttribute: () => '' }).getAttribute('d').slice(0, 8), routes: document.querySelectorAll('[data-conn18="gmail"] .cn18-rt span').length }));
    rec(cn.n === 6 && cn.gh === 'M12 .297' && cn.routes === 3, T('Connectors: six with real logos and what they route'), cn);
    rec((await ev(() => [...document.querySelectorAll('[data-con18]')].every((b) => b.classList.contains('cta18') && /^Connect /.test(b.textContent)))), T('Connectors: every Connect is the violet button with its name'));
    await click('[data-con18="gmail"]'); await w(900);
    rec((await ev(() => !!document.querySelector('[data-con18-on="gmail"]'))), T('Connect Gmail works'));
    await aa('Connectors');

    /* Settings */
    await click('[data-view-go=settings]');
    const sz = await ev(() => { const r = document.querySelector('.sheet').getBoundingClientRect(); return [Math.round(r.width), Math.round(r.height)]; });
    rec(sz[0] === 980 && sz[1] === 680, T('Settings is a 980 by 680 sheet'), sz);
    rec((await ev(() => document.querySelectorAll('[data-sheet] .s18-card').length)) >= 3 && (await ev(() => !!document.querySelector('[data-sheet] .set-n input[placeholder="Search Settings"]'))), T('Search Settings and grouped cards'));
    await aa('Settings', '[data-sheet] *'); await centred('Settings', '[data-sheet] .ic');
    await click('[data-sheet] [data-pick=model][data-def]');
    rec((await ev(menuAboveSheet)) === 'above', T('Default model opens above the sheet'));
    await p.keyboard.press('Escape'); await w();
    if (await ev(() => !!document.querySelector('.menu'))) await ev(() => document.body.click());
    await p.fill('[data-set-q18]', 'mesh'); await w();
    rec(JSON.stringify(await ev(() => [...document.querySelectorAll('[data-set-nav18] [data-set]')].map((b) => b.dataset.set))) === '["computers"]', T('Search Settings filters the nav'));
    await click('[data-set-nav18] [data-set=computers]');
    rec((await ev(() => document.querySelectorAll('[data-sheet] [data-mesh-graph] .mg17-n[data-mesh]').length)) === 5 && (await ev(() => document.querySelectorAll('[data-sheet] .mx18').length)) === 5, T('Computers & Mesh: graph and machines that unfold'));
    await aa('Mesh', '[data-sheet] *');
    await p.fill('[data-set-q18]', ''); await w();
    await click('[data-sheet] [data-set=pilots]');
    rec((await ev(() => document.querySelectorAll('[data-sheet] .pf svg.bot18').length)) >= 4 && (await ev(() => [...document.querySelectorAll('[data-sheet] .pf')].filter((x) => x.querySelector('mask, .dav')).length)) === 0, T('Pilots page: bot silhouettes only'));
    await click('[data-pil-new]'); await p.fill('[data-tf] [data-pn=name]', 'Docs Keeper'); await p.keyboard.press('Enter'); await w();
    rec((await ev(() => [...document.querySelectorAll('[data-tf] [data-pn-shape]')].map((b) => b.dataset.pnShape).join())) === 'orb,block,diamond,hexagon,octagon,capsule,burst,prism,chevron,lozenge' && !(await ev(() => !!document.querySelector('[data-tf] [data-pn-glyph]'))), T('Create Pilot: the ten geometric silhouettes, no dithered scenes'));
    await click('[data-pn-shape="burst"]');
    rec((await ev(() => document.querySelector('.tf17-pv svg path').getAttribute('d') === SHAPES.burst.d)), T('picking Burst shows it'));
    await aa('Create Pilot', '[data-sheet] *');
    await p.keyboard.press('Escape'); await w();

    /* avatar */
    await click('[data-avatar]');
    rec((await ev(() => document.querySelectorAll('[data-avs] [data-av-mark] svg.dav18').length)) === 12 && !(await ev(() => !!document.querySelector('[data-av-style]'))), T('Avatar: twelve spheres, no ASCII option'));
    await aa('Avatar', '[data-avs] *');
    await click('[data-av-cancel]');
    await p.close();
  }

  /* phone width: no horizontal page scroll */
  {
    const p = await browser.newPage({ viewport: { width: 390, height: 844 } });
    await p.goto(url(FILE, 'study/dark')); await p.waitForTimeout(600);
    rec((await p.evaluate(overflowX)) <= 0, 'study at 390: no horizontal overflow', await p.evaluate(overflowX));
    await p.close();
  }
  await browser.close();
  for (const e of errors) results.push('FAIL page error ' + e);
  const bad = results.filter((r) => r.startsWith('FAIL'));
  console.log(results.join('\n'));
  console.log(`\n${results.length - bad.length} of ${results.length} pass`);
  process.exit(bad.length ? 1 : 0);
})().catch((e) => { console.log(results.join('\n')); console.log('CRASH ' + e.message.split('\n').slice(0, 3).join(' ')); process.exit(1); });
