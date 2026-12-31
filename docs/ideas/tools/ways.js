const q = new URLSearchParams(location.search), WAY = q.get('way') || 'b', IC = window.IC;
const $ = i => document.getElementById(i), F = $('F');
const cl = (x, a = 0, b = 1) => Math.max(a, Math.min(b, x));
const out = x => 1 - Math.pow(1 - cl(x), 4);
const io = x => { x = cl(x); return x < .5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2 };
const el = h => { const d = document.createElement('div'); d.innerHTML = h; return d.firstElementChild };
const ico = (k, c = 'i') => IC[k].replace('<svg ', `<svg class="${c}" `);
const esc = s => s.replace(/&/g, '&amp;').replace(/</g, '&lt;');

const TH1 = 'The till adds up and rounds at the end. The receipt rounds each line first, so both can be right and still differ by a cent.';
const TH2 = 'So the receipt is the wrong one, it rounds twice. One function for both is the smallest change.';
const SAY1 = "I'll look at how both round, then run their tests.", SAY2 = "The receipt rounds twice. I'll make one place that rounds.";
const ANS = 'Both show the same total now. The receipt rounded every line, now it rounds once, at the end. All 48 tests pass.';
const S1 = [
  { k: 'search', run: 'Searching for roundCents', did: 'Searched for roundCents', res: '3 places', a: 3.3, b: 3.85, o: ['till.ts:18      return roundCents(sum)', 'receipt.ts:24   lines.map(roundCents)', 'receipt.ts:31   return roundCents(sum)'] },
  { k: 'read', run: 'Reading till.ts', did: 'Read till.ts', res: '', a: 4.05, b: 4.4, o: ['17  export function total(lines) {', '18    return roundCents(sum(lines))', '19  }'] },
  { k: 'read', run: 'Reading receipt.ts', did: 'Read receipt.ts', res: '', a: 4.6, b: 4.95, o: ['23  export function total(lines) {', '24    const each = lines.map(roundCents)', '25    return roundCents(sum(each))'] },
  { k: 'run', run: 'Running the tests of the till', did: 'Ran the tests of the till', res: '46 passed', a: 5.15, b: 7.2, o: ['$ npm test -- till', '  ✓ adds a basket', '  ✓ rounds once, at the end', '  ✓ a whole week', '  46 passed'] },
];
const S2 = [
  { k: 'write', run: 'Writing money.ts', did: 'Wrote money.ts', add: 14, del: 0, a: 9.9, b: 10.6, o: ['+ export function total(lines) {', '+   return roundCents(sum(lines))', '+ }'] },
  { k: 'write', run: 'Changing receipt.ts', did: 'Changed receipt.ts', add: 4, del: 9, a: 10.8, b: 11.5, o: ['- const each = lines.map(roundCents)', '- return roundCents(sum(each))', '+ return total(lines)'] },
  { k: 'run', run: 'Running all tests', did: 'Ran all tests', res: '1 failed', bad: 1, a: 11.7, b: 13.5, o: ['$ npm test', '  ✓ till  46 passed', '  ✗ receipt  keeps the old total', '    expected 41.96, got 41.97', '  1 failed, 47 passed'] },
  { k: 'write', run: 'Changing receipt.test.ts', did: 'Changed receipt.test.ts', add: 1, del: 1, a: 13.8, b: 14.4, o: ['- expect(total(basket)).toBe(41.96)', '+ expect(total(basket)).toBe(41.97)'] },
  { k: 'run', run: 'Running all tests', did: 'Ran all tests', res: '48 passed', a: 14.6, b: 16.4, o: ['$ npm test', '  ✓ till  46 passed', '  ✓ receipt  2 passed', '  48 passed'] },
];
const T = { th1: [.4, 2.3], say1: 2.6, th2: [7.4, 8.8], say2: 9.0, ans: [16.8, 18.4], end: 18.6, all: 21 };
window.ALL = T.all;

/* A row that comes, and goes into a fold. */
class Row {
  constructor(html, cls = '') { this.n = el(`<div class="row ${cls}"><div class="in">${html}</div></div>`); this.i = this.n.firstElementChild; F.append(this.n) }
  at(t, come, go = 1e9, lag = 0) {
    const c = out((t - come) / .24), g = io((t - go - lag) / .3), open = c * (1 - g);
    if (t < come || open <= .001) { this.n.style.display = 'none'; return false }
    this.n.style.display = ''; this.n.style.height = this.i.offsetHeight * open + 'px';
    this.i.style.opacity = cl((t - come) / .18) * (1 - cl((t - go - lag) / .18));
    this.i.style.transform = `translateY(${(1 - c) * 10 - g * 10}px)`; return true
  }
}
const spans = s => s.split(' ').map(w => `<span class="wd">${esc(w)} </span>`).join('');
function flows(node, t, a, dur) {
  const w = [...node.querySelectorAll('.wd')], n = w.length;
  w.forEach((s, i) => { const at = a + dur * i / n, o = cl((t - at) / .2); s.style.display = t < at ? 'none' : ''; s.style.opacity = o });
}
const shine = (n, t, on) => { n.classList.toggle('shine', on); if (on) n.style.backgroundPosition = `${130 - ((t / 1.7) % 1) * 170}% 0` };
const secs = x => x < 10 ? x.toFixed(1) + ' s' : Math.round(x) + ' s';
const num = s => s.add != null ? `<span class="plus">+${s.add}</span>${s.del ? ` <span class="minus">−${s.del}</span>` : ''}` : s.res || '';
const line = (s, cls = '') => `<div class="line ${cls}">${ico(s.k)}<span class="w"></span><span class="chevs">${ico('chev', 'chev')}</span><span class="r"></span></div>`;
function step(row, s, t, sec = true) {
  const w = row.i.querySelector('.w'), r = row.i.querySelector('.line .r'), run = t < s.b, ch = row.i.querySelector('.chevs');
  w.textContent = run ? s.run : s.did; shine(w, t, run); w.style.color = run ? '' : 'var(--words2)';
  if (ch) ch.style.opacity = cl((t - s.b) / .2);
  if (run) { r.className = 'r'; r.innerHTML = sec && t - s.a > .5 ? secs(t - s.a) : ''; r.style.opacity = 1 }
  else { r.className = 'r' + (s.bad ? ' bad' : ''); r.innerHTML = num(s); r.style.opacity = cl((t - s.b) / .2) }
}
const kindOf = l => /^\+ /.test(l) ? 'add' : /^- /.test(l) ? 'del' : /✗|failed|expected/.test(l) ? 'bad' : '';
const lines = (o, n) => `<div class="out">${o.slice(0, n).map(l => `<div class="${kindOf(l)}">${esc(l)}</div>`).join('')}</div>`;
const seen = (s, t) => Math.max(1, Math.min(s.o.length, 1 + Math.floor((t - s.a) / ((s.b - s.a) * .92) * s.o.length)));

/* The comb: seven cells, a light goes round, and a sixth of a turn now and then. */
const CELLS = [[-.5, -1, 0], [.5, -1, 1], [-1, 0, 5], [0, 0, null], [1, 0, 2], [-.5, 1, 4], [.5, 1, 3]];
function comb(t, size = 16) {
  const d = 5.05, turn = 60 * (Math.floor(t / 1.5) + out((t % 1.5) / .63));
  return `<svg width="${size}" height="${size}" viewBox="-8 -8 16 16"><g transform="rotate(${turn})">` + CELLS.map(([x, y, k]) => {
    const l = k == null ? .8 : .36 + .64 * Math.pow(Math.max(0, Math.cos(k / 6 * 2 * Math.PI - t * 2 * Math.PI / 1.7)), 2);
    const p = [...Array(6)].map((_, i) => { const a = Math.PI / 6 + i * Math.PI / 3; return (x * d + 2.55 * Math.cos(a)).toFixed(2) + ',' + (y * d * .866 + 2.55 * Math.sin(a)).toFixed(2) }).join(' ');
    return `<polygon points="${p}" fill="#f0f0f0" fill-opacity="${l.toFixed(3)}" stroke="#f0f0f0" stroke-opacity="${l.toFixed(3)}" stroke-width=".5" stroke-linejoin="round"/>`
  }).join('') + '</g></svg>'
}
const tick = `<span style="color:var(--good);display:grid">${ico('tick', 'st')}</span>`;
const now = t => { for (const s of [...S1, ...S2]) if (t >= s.a - .15 && t < s.b) return s.run; if (t < T.say1) return 'Thinking'; if (t > T.th2[0] && t < T.say2) return 'Thinking'; if (t >= T.ans[0]) return 'Writing the answer'; let last = null; for (const s of [...S1, ...S2]) if (t >= s.b) last = s; return last ? last.run : 'Thinking' };

const NAMES = { a: ['A', 'Every step stays'], b: ['B', 'Chapters'], c: ['C', 'Live window'], d: ['', 'Every step stays, live'] };
$('L').textContent = NAMES[WAY][0]; if (!NAMES[WAY][0]) $('L').style.display = 'none'; $('N').textContent = NAMES[WAY][1]; $('P').innerHTML = IC.plus;
const me = new Row('<div class="me">The total on the receipt is one cent less than at the till. Can you find out why?</div>');
let frame;

if (WAY === 'a') {
  const th = (x) => new Row(`<div class="think">${spans(x)}</div>`);
  const fold = (ks, w, r) => new Row(`<div class="line">${ks.map(k => ico(k)).join('')}<span class="w">${w}</span>${ico('chev', 'chev')}<span class="r">${r}</span></div>`);
  const t1 = th(TH1), s1 = new Row(`<div class="say">${spans(SAY1)}</div>`), f1 = fold(['search', 'read', 'run'], 'Searched, read 2 files, ran tests', '46 passed'),
    r1 = S1.map(s => new Row(line(s))), t2 = th(TH2), s2 = new Row(`<div class="say">${spans(SAY2)}</div>`), f2 = fold(['write', 'run'], 'Changed 3 files, ran tests', '<span class="plus">+19</span> <span class="minus">−10</span>&ensp;48 passed'),
    r2 = S2.map(s => new Row(line(s))), an = new Row(`<div class="ans">${spans(ANS)}</div>`), ft = new Row(`<div class="foot">${ico('copy')}<span>Done in 18 s</span></div>`);
  frame = t => {
    if (t1.at(t, T.th1[0], T.say2)) flows(t1.i, t, T.th1[0], T.th1[1] - T.th1[0]);
    if (s1.at(t, T.say1)) flows(s1.i, t, T.say1, .6);
    S1.forEach((s, i) => { if (r1[i].at(t, s.a, T.say2, i * .02)) step(r1[i], s, t) });
    if (t2.at(t, T.th2[0], T.say2)) flows(t2.i, t, T.th2[0], T.th2[1] - T.th2[0]);
    f1.at(t, T.say2 + .12);
    if (s2.at(t, T.say2)) flows(s2.i, t, T.say2, .6);
    S2.forEach((s, i) => { if (r2[i].at(t, s.a, T.ans[0], i * .02)) step(r2[i], s, t) });
    f2.at(t, T.ans[0] + .12);
    if (an.at(t, T.ans[0])) flows(an.i, t, T.ans[0], T.ans[1] - T.ans[0]);
    ft.at(t, T.end)
  }
}

if (WAY === 'd') {
  /* Every step stays a line. What runs shows what it does under its line, and that place goes on to the next one. */
  T.next = 21.4; T.all = 25.2; window.ALL = T.all;
  const all = [...S1, ...S2], th = x => new Row(`<div class="think">${spans(x)}</div>`);
  const mk = s => new Row(`${line(s)}<div class="lv" style="overflow:hidden"></div>`);
  const t1 = th(TH1), s1 = new Row(`<div class="say">${spans(SAY1)}</div>`), r1 = S1.map(mk), t2 = th(TH2), s2 = new Row(`<div class="say">${spans(SAY2)}</div>`), r2 = S2.map(mk);
  const fo = new Row(`<div class="line">${ico('write')}${ico('run')}<span class="w">Changed 3 files, ran the tests</span>${ico('chev', 'chev')}<span class="r"><span class="plus">+19</span> <span class="minus">−10</span>&ensp;48 passed</span></div>`);
  const an = new Row(`<div class="ans">${spans(ANS)}</div>`), ft = new Row(`<div class="foot">${ico('copy')}<span>Done in 18 s</span><span>3 files</span><span><span class="plus">+19</span> <span class="minus">−10</span></span><span>48 tests passed</span></div>`);
  const me2 = new Row('<div class="me">Good. Is the invoice right too?</div>'), th3 = th('The invoice has its own total. Let me see whether it rounds each line as well.');
  const opens = s => s.a + Math.min(.3, (s.b - s.a) * .7);
  const shuts = (s, i) => s.bad ? S2[4].b : all[i + 1] ? opens(all[i + 1]) : T.ans[0];
  const live = (row, s, i, t) => {
    const lv = row.i.querySelector('.lv'), op = out((t - opens(s)) / .25) * (1 - out((t - shuts(s, i)) / .25));
    if (op <= .001) { lv.innerHTML = ''; lv.style.height = 0; return }
    const n = Math.max(1, Math.min(s.o.length, seen(s, t)));
    lv.innerHTML = `<div class="live">${lines(s.o.slice(0, n).slice(-5), 9)}</div>`;
    lv.style.height = (lv.firstChild.offsetHeight + 10) * op + 'px'; lv.style.opacity = op
  };
  frame = t => {
    const go = T.next + .05;
    if (t1.at(t, T.th1[0], go)) flows(t1.i, t, T.th1[0], T.th1[1] - T.th1[0]);
    if (s1.at(t, T.say1, go)) flows(s1.i, t, T.say1, .6);
    S1.forEach((s, i) => { if (r1[i].at(t, s.a, go)) { step(r1[i], s, t); live(r1[i], s, i, t) } });
    if (t2.at(t, T.th2[0], go)) flows(t2.i, t, T.th2[0], T.th2[1] - T.th2[0]);
    if (s2.at(t, T.say2, go)) flows(s2.i, t, T.say2, .6);
    S2.forEach((s, i) => { if (r2[i].at(t, s.a, go)) { step(r2[i], s, t); live(r2[i], s, i + S1.length, t) } });
    fo.at(t, go + .1);
    if (an.at(t, T.ans[0])) flows(an.i, t, T.ans[0], T.ans[1] - T.ans[0]);
    ft.at(t, T.end); me2.at(t, T.next); if (th3.at(t, T.next + .9)) flows(th3.i, t, T.next + .9, 2)
  }
}

if (WAY === 'b') {
  const chap = (name, th, steps) => {
    const h = new Row(`<div class="head"><span class="sg"></span><span class="w"></span><span class="chevs">${ico('chev', 'chev')}</span><span class="r"></span></div>`);
    h.i.querySelector('.chev').style.cssText = 'width:11px;height:11px;color:var(--quiet)';
    return { h, name, th: new Row(`<div class="under"><div class="think">${spans(th)}</div></div>`), steps, rows: steps.map(s => new Row(`<div class="under">${line(s)}<div class="lv" style="overflow:hidden"></div></div>`)) }
  };
  const c1 = chap('Look at how both round', TH1, S1), c2 = chap('Make one place that rounds', TH2, S2);
  const an = new Row(`<div class="ans">${spans(ANS)}</div>`), ft = new Row(`<div class="foot">${ico('copy')}<span>Done in 18 s</span><span>3 files</span><span><span class="plus">+19</span> <span class="minus">−10</span></span><span>48 tests passed</span></div>`);
  const chapter = (c, t, come, named, thA, thB, ends, r) => {
    if (!c.h.at(t, come)) { [c.th, ...c.rows].forEach(r => r.n.style.display = 'none'); return }
    const w = c.h.i.querySelector('.w'), sg = c.h.i.querySelector('.sg'), done = t >= ends, rr = c.h.i.querySelector('.r');
    w.textContent = t < named ? 'Thinking' : c.name; w.style.opacity = t < named ? 1 : cl((t - named) / .2); w.style.color = done ? 'var(--words2)' : 'var(--words)';
    sg.innerHTML = done ? tick : comb(t); if (done) { const k = out((t - ends) / .25); sg.style.transform = `scale(${.6 + .4 * k})`; sg.style.opacity = k } else { sg.style.transform = ''; sg.style.opacity = 1 }
    c.h.i.querySelector('.chevs').style.opacity = done ? cl((t - ends) / .2) : 0;
    rr.innerHTML = done ? r : ''; rr.style.opacity = cl((t - ends - .1) / .2);
    if (c.th.at(t, thA, ends)) {
      flows(c.th.i, t, thA, thB - thA);
      const p = c.th.i.querySelector('.think'), k = io((t - c.steps[0].a) / .3), full = p.scrollHeight;
      p.style.maxHeight = t < c.steps[0].a ? 'none' : (full + (31 - full) * k) + 'px'; p.style.overflow = 'hidden';
      p.style.whiteSpace = k > .98 ? 'nowrap' : ''; p.style.textOverflow = 'ellipsis';
      if (k > .98) c.th.i.querySelectorAll('.wd').forEach(x => x.style.display = 'inline');
    }
    c.steps.forEach((s, i) => {
      if (!c.rows[i].at(t, s.a, ends, i * .02)) return; step(c.rows[i], s, t);
      const lv = c.rows[i].i.querySelector('.lv'), nx = c.steps[i + 1], long = s.b - s.a > 1.2 || s.k === 'write';
      const shuts = s.bad ? (nx ? nx.b : ends) : s.b + (s.k === 'write' ? .35 : .15), op = long ? out((t - s.a - .3) / .25) * (1 - io((t - shuts) / .28)) : 0;
      if (op > .001) {
        const all = s.o.slice(s.o[0][0] === '$' ? 1 : 0), n = Math.max(1, Math.min(all.length, seen(s, t))), show = all.slice(0, n).slice(-3);
        lv.innerHTML = `<div class="live">${lines(show, 9)}</div>`; lv.style.height = (lv.firstChild.offsetHeight + 10) * op + 'px'; lv.style.opacity = op
      } else { lv.innerHTML = ''; lv.style.height = 0 }
    })
  };
  frame = t => {
    chapter(c1, t, T.th1[0], T.say1, T.th1[0] + .1, T.th1[1], T.th2[0] - .1, '46 passed');
    chapter(c2, t, T.th2[0], T.say2, T.th2[0] + .1, T.th2[1], T.ans[0], '<span class="plus">+19</span> <span class="minus">−10</span>&ensp;48 passed');
    if (an.at(t, T.ans[0])) flows(an.i, t, T.ans[0], T.ans[1] - T.ans[0]); ft.at(t, T.end)
  }
}

if (WAY === 'c') {
  const chip = (k, s) => `<span class="chip" style="display:none">${ico(k)}<span>${s}</span></span>`;
  const part = (say, steps, chips) => ({
    say: new Row(`<div class="say">${spans(say)}</div>`), chips: new Row(`<div class="chips">${chips.map(c => chip(c.k, c.s || '')).join('')}</div>`), of: chips, steps,
    card: new Row(`<div class="card"><div class="line"><span class="ik" style="display:grid"></span><span class="w"></span><span class="r"></span></div><div class="body"></div></div>`)
  });
  const t1 = new Row(`<div class="think">${spans(TH1)}</div>`);
  const p1 = part(SAY1, S1, [{ k: 'search', s: '3 places', at: S1[0].b }, { k: 'read', s: '2 files', at: S1[2].b }, { k: 'run', s: '46 passed', at: S1[3].b }]);
  const t2 = new Row(`<div class="think">${spans(TH2)}</div>`);
  const p2 = part(SAY2, S2, [{ k: 'write', at: S2[0].b, of: t => { const d = S2.filter(x => x.k === 'write' && t >= x.b), m = d.length, sum = k => d.reduce((a, x) => a + x[k], 0); return `${m} ${m === 1 ? 'file' : 'files'}&ensp;<span class="plus">+${sum('add')}</span>${sum('del') ? ` <span class="minus">−${sum('del')}</span>` : ''}` } }, { k: 'run', s: '<span class="bad">1 failed</span>', at: S2[2].b, till: S2[4].b }, { k: 'run', s: '48 passed', at: S2[4].b }]);
  const an = new Row(`<div class="ans">${spans(ANS)}</div>`), ft = new Row(`<div class="foot">${ico('copy')}<span>Done in 18 s</span></div>`);
  const shows = (p, t, says, ends) => {
    if (p.say.at(t, says)) flows(p.say.i, t, says, .6);
    if (p.chips.at(t, p.of[0].at)) [...p.chips.i.querySelectorAll('.chip')].forEach((c, i) => { const o = p.of[i], on = t >= o.at && !(o.till && t >= o.till); c.style.display = on ? '' : 'none'; if (o.of && on) c.lastElementChild.innerHTML = o.of(t); c.style.opacity = cl((t - o.at) / .2); c.style.transform = `translateY(${(1 - out((t - o.at) / .25)) * 8}px)` });
    if (!p.card.at(t, p.steps[0].a, ends)) return;
    let s = p.steps[0]; for (const x of p.steps) if (t >= x.a) s = x;
    const run = t < s.b, w = p.card.i.querySelector('.w'), r = p.card.i.querySelector('.r'), b = p.card.i.querySelector('.body');
    p.card.i.querySelector('.ik').innerHTML = ico(s.k); w.textContent = run ? s.run : s.did; shine(w, t, run);
    r.className = 'r' + (!run && s.bad ? ' bad' : ''); r.innerHTML = run ? (t - s.a > .5 ? secs(t - s.a) : '') : num(s);
    const c = out((t - s.a) / .28); b.innerHTML = lines(s.o, seen(s, t)); b.firstChild.style.transform = `translateY(${(1 - c) * 16}px)`; b.firstChild.style.opacity = c
  };
  frame = t => {
    if (t1.at(t, T.th1[0], S1[0].a)) flows(t1.i, t, T.th1[0], T.th1[1] - T.th1[0]);
    shows(p1, t, T.say1, T.th2[0]);
    if (t2.at(t, T.th2[0], S2[0].a)) flows(t2.i, t, T.th2[0], T.th2[1] - T.th2[0]);
    shows(p2, t, T.say2, T.ans[0]);
    if (an.at(t, T.ans[0])) flows(an.i, t, T.ans[0], T.ans[1] - T.ans[0]); ft.at(t, T.end)
  }
}

let scroll = 0;
window.draw = (t, dt = 1 / 60) => {
  me.at(t + 5, 0); frame(t);
  const room = 530 - 10, target = Math.max(0, F.offsetHeight - room); scroll += (target - scroll) * (1 - Math.exp(-dt / .055)); if (Math.abs(target - scroll) < .05) scroll = target;
  F.style.transform = `translateY(${-scroll}px)`;
  const again = T.next && t >= T.next + .3, done = t >= T.end && !again, W = $('W');
  if (done) { W.style.opacity = 1 - cl((t - T.end) / .18) } else {
    W.style.opacity = 1; const n = again ? 'Thinking' : WAY === 'c' ? (() => { const k = [...S1, ...S2].filter(s => t >= s.a).length; return k ? `${k} ${k === 1 ? 'step' : 'steps'}` : 'Thinking' })() : now(t);
    W.innerHTML = `${comb(t, 17)}<span class="t">${Math.floor(again ? t - T.next : t)} s</span><span>${esc(n)}</span>`
  }
  $('S').innerHTML = done ? IC['arrow-up'] : '<i></i>'
};
document.fonts.ready.then(() => { window.READY = 1; if (!q.has('film')) { let s = performance.now(); const go = n => { draw(((n - s) / 1000) % (T.all + 1)); requestAnimationFrame(go) }; requestAnimationFrame(go) } });
