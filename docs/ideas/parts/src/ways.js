// The same five questions in three ways, with the same hand: it takes the guesses, wants another day, and leaves the picture open.
const q = new URLSearchParams(location.search), WAY = q.get('way') || 'b', $ = id => document.getElementById(id);
document.documentElement.className = (q.get('look') || 'night') + ' narrow';
const part = (t, from, long) => Math.max(0, Math.min(1, (t - from) / long));
const lands = x => 1 - (1 - x) ** 4, goes = x => x < 0.5 ? 4 * x ** 3 : 1 - (2 - 2 * x) ** 3 / 2;
/* A thing that comes: only see-through and moved, as in the window. */
const comes = (t, at, by = 8) => { const x = lands(part(t, at, 0.28)); return `opacity:${x.toFixed(3)};transform:translateY(${((1 - x) * by).toFixed(2)}px)`; };
/* Words as they are written. */
const says = (t, at, words) => each(words.match(/<[^>]+>[^<]*<\/[^>]+>[.,]?|\S+/g), (it, n) => t < at + n * 0.035 ? '' : `<span style="opacity:${part(t, at + n * 0.035, 0.18).toFixed(2)}">${it}</span> `);

const DAYS = [['Mon', 15], ['Tue', 16], ['Wed', 17], ['Thu', 18], ['Fri', 19], ['Sat', 20], ['Sun', 21]], FREE = [15, 16, 17, 18, 19, 20];
const day = n => `${DAYS.find(it => it[1] === n)[0]} ${n} March`, days = n => week(DAYS, n, FREE);
const five = is => [
  { asks: 'Which boxes?', why: 'Nine of ten orders were for these two', kind: 'any', of: ['Small (€18)', 'Family (€32)', 'Office (€58)'], is: ['Small', 'Family'] },
  { asks: 'Order until', why: 'The post needs four days before Easter', kind: 'day', is: day(is) },
  { asks: 'How many at most?', why: 'You packed 104 last year', kind: 'number', is: 120 },
  { asks: 'How do they get them?', why: 'Last year four of ten were picked up', kind: 'one', of: ['Pick up', 'By post', 'Both'], is: 'Both' },
  { asks: 'A picture for the top', why: "Without one I take last year's", kind: 'file', is: '' },
];
const LOOKED = "I looked at last year's orders and at the price sheet. Five things only you can say";

/* What the hand does: when it presses, and on what. */
const WAYS = {
  a: { name: 'One at a time', all: 11.4, sent: 8.3, hand: [[2.9, '.next'], [4.1, '.week span:nth-child(4)'], [5, '.next'], [6, '.next'], [7, '.next'], [8.2, '.skip']] },
  b: { name: 'All on one card', all: 9.8, sent: 6.7, hand: [[4.1, '.ask-row:nth-child(2) .shows'], [5.3, '.week span:nth-child(4)'], [6.6, '.act.main']] },
  c: { name: 'In the middle of the answer', all: 9.2, sent: 6.1, hand: [[3.6, '.guess.day'], [4.8, '.week span:nth-child(4)'], [6, '.act.main']] },
}, way = WAYS[WAY], [P1, P2] = way.hand.slice(WAY === 'a' ? 1 : 0).map(it => it[0]);
window.ALL = way.all;

/* What comes after: the bubble says only what is not as it was guessed, then the work begins. */
const after = t => t < way.sent + 0.1 ? '' : `<div style="${comes(t, way.sent + 0.1)}">${me('<div class="facts"><span>Order until</span><span>Thu 18 March</span><em>The rest as you guessed</em></div>').replace('class="me"', 'class="me" style="margin-top:17px"')}</div>`
  + (t < way.sent + 0.7 ? '' : `<div class="answer" style="margin-top:14px"><p>${says(t, way.sent + 0.7, 'I begin with the form. The picture can still come later.')}</p></div>`)
  + (t < way.sent + 1.3 ? '' : `<div class="work" style="margin-top:6px;${comes(t, way.sent + 1.3, 4)}">${comb(t)}<span>Writing order.html</span></div>`);

const draws = {
  a: t => {
    const at = [1.5, ...way.hand.filter(it => it[1] !== '.week span:nth-child(4)').map(it => it[0] + 0.06)], n = at.filter(it => t >= it).length - 1, all = five(t > way.hand[1][0] + 0.02 ? 18 : 20), one = all[n];
    const card = n < 0 || n > 5 ? '' : (() => {
      const last = n === 5, x = last ? 1 - part(t, at[5], 0.18) : 1; if (x <= 0) return ''; const it = last ? all[4] : one, k = last ? 1 : lands(part(t, at[n], 0.24));
      const moves = n ? `opacity:${k.toFixed(3)};transform:translateX(${((1 - k) * 14).toFixed(2)}px)` : '';
      return `<div class="over" style="${n ? `opacity:${x.toFixed(3)};transform:translateY(${((1 - x) * 10).toFixed(2)}px)` : comes(t, at[0], 14)}"><div style="${moves}">
        <div class="top"><span class="blue">${ico('asks')}</span><div><b>${it.asks}</b><small>${it.why}</small></div><span class="of">${Math.min(n, 4) + 1} of 5</span></div>
        <div class="mid">${it.kind === 'day' ? days(t > way.hand[1][0] + 0.02 ? 18 : 20) : fields[it.kind](it)}</div></div>
        <div class="end">${it.kind === 'file' ? act('Leave it open', 'main skip') : act('Next', 'main next')}</div></div>`; })();
    return { rows: me('Make a page where people can order our Easter boxes.') + `<div class="answer"><p>${says(t, 0.3, LOOKED + '.')}</p></div>` + after(t), over: card };
  },
  b: t => {
    const at = n => 1.5 + n * 0.22, is = t > P2 + 0.02 ? 18 : 20, open = lands(part(t, P1 + 0.05, 0.26)) * (1 - lands(part(t, P2 + 0.24, 0.26))), sent = t >= way.sent;
    const all = five(is).filter((_, n) => t >= at(n)).map((it, n) => ({ ...it, style: comes(t, at(n), 6), opens: n === 1 && open > 0.002 ? `<div class="opens" style="height:${(open * 68).toFixed(1)}px;opacity:${open.toFixed(2)};overflow:hidden">${days(is)}</div>` : '' }));
    const sends = t < at(5) ? '' : `<div class="sends" style="${comes(t, at(5), 6)}"><span>Leave open what you do not know.</span>${act('Send', 'main')}</div>`;
    const folds = lands(part(t, way.sent, 0.4)), high = 387 + (158 - 387) * folds, card = sent
      ? `<div style="position:relative;height:${high.toFixed(1)}px"><div class="field" style="position:absolute;inset:0 0 ${(40 * (1 - folds)).toFixed(1)}px;overflow:hidden"><div style="position:absolute;inset:0 0 auto;opacity:${(1 - part(t, way.sent, 0.12)).toFixed(2)}">${ask(all)}</div><div style="opacity:${part(t, way.sent + 0.08, 0.2).toFixed(2)}">${record(all)}</div></div></div>`
      : ask(all, { here: open > 0.4 ? 1 : -1 }) + sends;
    return { rows: me('Make a page where people can order our Easter boxes.') + `<div class="answer"><p>${says(t, 0.3, LOOKED + ', so I filled in what I would take.')}</p>`
      + (t < at(0) - 0.1 ? '' : `<div class="part">${head('Before I begin')}${card}</div>`) + '</div>' + after(t) };
  },
  c: t => {
    const is = t > P2 + 0.02 ? 18 : 20, sent = t >= way.sent, open = lands(part(t, P1 + 0.05, 0.2)) * (1 - part(t, P2 + 0.24, 0.14));
    const guess = (words, more = '') => `<span class="guess ${more}">${words}</span>`;
    const text = `${LOOKED}, so I would do it like this:`, plan = `The page sells ${guess('Small and Family')} boxes. People order until ${guess(day(is), 'day ' + (open > 0.3 ? 'here' : ''))} and ${guess('120')} boxes at most, and they ${guess('pick them up or get them by post')}. On top stands ${guess("last year's picture")}.`;
    const pops = open <= 0.002 ? '' : `<div class="pops" style="opacity:${open.toFixed(2)};transform:translateY(${((1 - open) * -6).toFixed(1)}px)"><b>Order until</b><small>The post needs four days before Easter</small>${days(is)}</div>`;
    const sends = t < 2.5 ? '' : sent && t > way.sent + 0.16 ? '' : `<div class="part sends" style="${sent ? `opacity:${(1 - part(t, way.sent, 0.16)).toFixed(2)}` : comes(t, 2.5, 6)}"><span>Press what is not right.</span>${act('Begin like this', 'main')}</div>`;
    return { rows: me('Make a page where people can order our Easter boxes.') + `<div class="answer"><p>${says(t, 0.3, text)}</p>${t < 1.1 ? '' : `<p style="line-height:29px">${says(t, 1.1, plan)}</p>`}${sends}</div>` + after(t) + pops };
  },
};

let down = 0, begins = [430, 812], last = -1;
function draw(t, dt = 1 / 60) {
  if (t === 0) { down = 0; begins = [430, 812]; last = -1; }
  const { rows, over = '' } = draws[WAY](t), it = $('pane');
  it.innerHTML = pane('').replace('<div class="col"></div>', `<div class="talk"><div class="col" style="position:relative;transform:translateY(${-down.toFixed(2)}px)">${rows}</div></div>${over}`);
  const word = it.querySelector('.guess.day'), pops = it.querySelector('.pops');
  if (pops) { pops.style.left = word.offsetLeft + 'px'; pops.style.top = word.offsetTop + word.offsetHeight + 6 + 'px'; }
  /* The talk stays at its end, as in the window. */
  const must = Math.max(0, it.querySelector('.col').offsetHeight - it.querySelector('.talk').offsetHeight);
  down += (must - down) * (1 - Math.exp(-dt * 13)); if (Math.abs(must - down) < 0.2) down = must;
  it.querySelector('.col').style.transform = `translateY(${-down.toFixed(2)}px)`;
  /* The hand is on its way to what it presses next for seven tenths of a second. */
  const now = way.hand.findIndex(([at]) => t < at + 0.12), next = way.hand[now], long = 0.7;
  if (next && t > next[0] - long) {
    const goal = document.querySelector('#pane ' + next[1]);
    if (goal) {
      const r = goal.getBoundingClientRect(), x = goes(part(t, next[0] - long, long - 0.06));
      if (last !== now) { last = now; begins = [...(draw.at || begins)]; }
      draw.at = [begins[0] + (r.left + r.width / 2 + 4 - begins[0]) * x, begins[1] + (r.top + r.height / 2 + 2 - begins[1]) * x];
    }
  }
  const at = draw.at || begins, did = way.hand.filter(([w]) => t >= w), since = did.length ? t - did.at(-1)[0] : 9;
  $('hand').style.transform = `translate(${at[0] - 3}px,${at[1] - 2}px) scale(${since < 0.16 ? 0.88 + 0.12 * since / 0.16 : 1})`;
  $('hand').style.opacity = t < way.hand[0][0] - 1.1 ? 0 : 1 - part(t, way.sent + 0.5, 0.3);
  if (did.length && since < 0.4) { draw.ring ??= at; const x = lands(since / 0.4); $('ring').style.transform = `translate(${draw.ring[0]}px,${draw.ring[1]}px) scale(${0.25 + 0.75 * x})`; $('ring').style.opacity = 1 - x; } else { draw.ring = null; $('ring').style.opacity = 0; }
  $('count').textContent = did.length === 1 ? '1 press' : `${did.length} presses`;
}
$('letter').textContent = WAY.toUpperCase(); $('way').textContent = way.name;
document.fonts.ready.then(() => {
  draw(0); window.READY = true;
  if (!q.has('film')) { const since = performance.now(); let was = 0; const plays = now => { const t = (now - since) / 1000 % way.all; if (t < was) { draw.at = null; draw(0); } draw(t, Math.min(0.05, Math.max(0.001, t - was))); was = t; requestAnimationFrame(plays); }; requestAnimationFrame(plays); }
});
