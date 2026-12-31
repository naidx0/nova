// The parts as they could be. Each is made from facts, so the same facts draw it wide and at 400.
const ico = (name, more = '') => SIGNS[name].replace('<svg ', `<svg class="ico ${more}" `);
const each = (all, make) => all.map(make).join('');
const act = (words, more = '') => `<button class="act ${more}">${words}</button>`;
const from = (what, sign = 'file') => `<span class="from">${ico(sign)}${what}</span>`;
const head = (title, more = '') => `<div class="part-head"><b>${title}</b>${more}</div>`;

const pane = (rows, { typed = '', off = false } = {}) => `
  <div class="at-top">${ico('dots')}${ico('split')}</div><div class="col">${rows}</div>
  <div class="box">${typed ? `<div class="typed">${typed}<i class="caret-line"></i></div>` : 'Say something'}
    <span class="plus">${ico('add')}</span><span class="go ${off ? 'off' : ''}">${ico('up')}</span></div>
  <div class="under">${ico('laptop')}<span>MacBook Pro</span><span>Context<b>1%</b></span></div>`;
const me = words => `<div class="me"><div class="bubble">${words}</div></div>`;
const answer = (inside, when = 'just now') => `<div class="answer">${inside}</div>` + (when ? `<div class="foot">${ico('copy')}<span>${when}</span><span>42 s</span></div>` : '');

/* How a number went, without a scale: beside it, and only where it says so. */
const small = (all, wide = 68, high = 26) => { const a = Math.min(...all), b = Math.max(...all), at = (v, n) => `${(1 + n * (wide - 2) / (all.length - 1)).toFixed(1)} ${(high - 2 - (v - a) / (b - a) * (high - 4)).toFixed(1)}`; return `<svg class="small-line" width="${wide}" height="${high}" viewBox="0 0 ${wide} ${high}"><path d="M${all.map(at).join('L')}" fill="none" stroke="var(--gauge)" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>`; };

/* A questionnaire. `is` is what stands in the field now, the guess until somebody changes it. */
const pick = (label, on, { many = false } = {}) => {
  const [, name, note] = label.match(/^(.*?)(?: \((.*)\))?$/);
  return `<span class="pick ${on ? 'on' : ''}">${on && many ? ico('tick') : ''}${name}${note ? ` <small>${note}</small>` : ''}</span>`;
};
const fields = {
  any: q => `<div class="picks">${each(q.of, it => pick(it, q.is.includes(it.replace(/ \(.*/, '')), { many: true }))}</div>`,
  one: q => `<div class="one-of">${each(q.of, it => `<span class="${it === q.is ? 'on' : ''}">${it}</span>`)}</div>`,
  day: q => `<div class="shows"><span>${q.is}</span>${ico('down')}</div>`,
  number: q => `<div class="counts digits"><i>${ico('minus')}</i><span>${q.is}</span><i>${ico('add')}</i></div>`,
  file: q => `<div class="shows ${q.is ? '' : 'empty'}">${q.is || 'Choose a file'}</div>`,
};
const week = (days, on, free) => `<div class="week">${each(days, ([name, n]) => `<span class="${n === on ? 'on' : free.includes(n) ? '' : 'no'}">${name}<b class="digits">${n}</b></span>`)}</div>`;
const ask = (all, { here = -1 } = {}) => `<div class="field ask">${each(all, (q, n) => `
  <div class="ask-row ${n === here ? 'here' : ''} ${['any', 'one'].includes(q.kind) ? 'wide-field' : ''}" ${q.style ? `style="${q.style}"` : ''}><div><b>${q.asks}</b>${q.why ? `<small>${q.why}</small>` : ''}</div>${fields[q.kind](q)}${q.opens || ''}</div>`)}</div>`;

/* Lines, named at their ends. After they cross, what the better one saves is a tone. */
function lines({ wide, high = 208, names, all, most, step, unit, crosses, ends }) {
  const left = 38, right = wide < 400 ? 74 : 84, top = 14, below = 24, w = wide - left - right, h = high - top - below;
  const x = n => left + 14 + n * (w - 14) / (names.length - 1), y = v => top + h - v / most * h;
  const path = line => line.is.map((v, n) => `${n ? 'L' : 'M'}${x(n).toFixed(1)} ${y(v).toFixed(1)}`).join('');
  const [a, b] = all, area = names.map((_, n) => n).filter(n => n >= crosses.at);
  const wash = area.map((n, i) => `${i ? 'L' : 'M'}${x(n)} ${y(b.is[n])}`).join('') + area.reverse().map(n => `L${x(n)} ${y(a.is[n])}`).join('') + 'Z';
  const sides = []; for (let v = 0; v <= most; v += step) sides.push(`<text x="${left - 10}" y="${y(v) + 4}" text-anchor="end">${v ? unit(v) : 0}</text>`);
  return `<svg class="graph" width="${wide}" height="${high}" viewBox="0 0 ${wide} ${high}">
    <rect x="${left}" y="0" width="${wide - left}" height="${high - below}" rx="10" fill="var(--kind)"/>
    ${sides.join('')}${each(names, (it, n) => `<text x="${x(n)}" y="${high - 5}" text-anchor="middle">${it}</text>`)}
    <path d="${wash}" fill="var(--first)" opacity="0.16"/>
    <path d="${path(b)}" fill="none" stroke="var(--gauge)" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>
    <path d="${path(a)}" fill="none" stroke="var(--first)" stroke-width="2.500" stroke-linecap="round" stroke-linejoin="round"/>
    <circle cx="${x(crosses.at)}" cy="${y(a.is[crosses.at])}" r="6.500" fill="var(--kind)"/><circle cx="${x(crosses.at)}" cy="${y(a.is[crosses.at])}" r="4.500" fill="var(--words)"/>
    <text class="soft" x="${x(crosses.at) + 8}" y="${y(a.is[crosses.at]) + 24}">${crosses.says}</text>
    ${each([[a, 'var(--first)', ends[0]], [b, 'var(--gauge)', ends[1]]], ([line, ink, dy]) => { const at = line.is.length - 1; return `
      <circle cx="${x(at)}" cy="${y(line.is[at])}" r="4" fill="${ink}"/>
      <text class="strong" x="${x(at) + 11}" y="${y(line.is[at]) + dy}">${line.name}</text><text class="digits" x="${x(at) + 11}" y="${y(line.is[at]) + dy + 15}">${line.end}</text>`; })}
  </svg>`;
}

/* This week, and the one before beside it. What the answer is about has the colour, what one pressed is lit and stands in the box. */
function columns({ wide, high = 196, names, is, was, most, about, lit = about }) {
  const below = 24, slot = wide / names.length, h = high - below, y = v => h - v / most * (h - 30), bar = Math.min(24, slot * 0.32), old = Math.min(14, slot * 0.2);
  const col = (x, w, v, ink) => { const t = y(v), r = Math.min(4, w / 2); return `<path d="M${x} ${h}V${t + r}q0 ${-r} ${r} ${-r}h${w - 2 * r}q${r} 0 ${r} ${r}V${h}Z" fill="${ink}"/>`; };
  return `<svg class="graph digits" width="${wide}" height="${high}" viewBox="0 0 ${wide} ${high}">
    <rect width="${wide}" height="${h}" rx="10" fill="var(--kind)"/>
    ${lit >= 0 ? `<rect x="${lit * slot}" width="${slot}" height="${h}" rx="10" fill="var(--soft)"/>` : ''}
    ${each(names, (it, n) => { const mid = slot * (n + 0.5), left = mid - (bar + old + 2) / 2; return `
      ${col(left, old, was[n], 'var(--beside)')}${col(left + old + 2, bar, is[n], n === about ? 'var(--first)' : 'var(--gauge)')}
      <text class="${n === lit ? 'strong' : 'soft'}" x="${left + old + 2 + bar / 2}" y="${y(is[n]) - 6}" text-anchor="middle">${is[n]}</text>
      <text class="${n === lit ? 'strong' : ''}" x="${mid}" y="${high - 5}" text-anchor="middle">${it}</text>`; })}
  </svg>`;
}

/* The comb of the window: seven cells and a light that goes round. */
function comb(t = 0.4, size = 16) {
  const cells = [[-0.5, -1, 0], [0.5, -1, 1], [-1, 0, 5], [0, 0, null], [1, 0, 2], [-0.5, 1, 4], [0.5, 1, 3]], d = 5.05;
  return `<svg width="${size}" height="${size}" viewBox="-8 -8 16 16">${each(cells, ([x, y, k]) => {
    const l = k === null ? 0.8 : 0.36 + 0.64 * Math.max(0, Math.cos(k / 6 * 2 * Math.PI - t * 2 * Math.PI / 1.7)) ** 2;
    const p = Array.from({ length: 6 }, (_, i) => { const a = Math.PI / 6 + i * Math.PI / 3; return `${(x * d + 2.55 * Math.cos(a)).toFixed(2)},${(y * d * 0.866 + 2.55 * Math.sin(a)).toFixed(2)}`; }).join(' ');
    return `<polygon points="${p}" fill="#f0f0f0" opacity="${l.toFixed(3)}"/>`; })}</svg>`;
}

const step = ({ is, name, came = '', more = '' }) => `<div class="step ${{ done: 'was', now: 'now' }[is] || ''}">
  <span class="sign">${{ done: ico('check'), now: comb(), asks: `<span class="blue">${ico('asks')}</span>` }[is] || '<i class="dot"></i>'}</span><span>${name}</span><span class="came digits">${came}</span>${more ? `<div class="more">${more}</div>` : ''}</div>`;

const quiz = {
  was: (q, said) => `<div class="quiz-row"><div class="quiz-ask"><span style="color:var(--good)">${ico('done', '')}</span><span>${q}</span></div><p class="quiz-said">${said}</p></div>`,
  now: (n, q, all, why) => `<div class="quiz-row"><div class="quiz-ask"><span class="digits">${n}</span><span>${q}</span></div>
    <div class="quiz-all">${each(all, ([words, is]) => `<div class="quiz-one ${is || ''}"><span>${words}</span>${is ? `<small>${is === 'right' ? 'right' : 'yours'}</small>${ico(is === 'right' ? 'done' : 'bad')}` : ''}</div>`)}</div>${why ? `<p class="quiz-why">${why}</p>` : ''}</div>`,
  comes: (n, q) => `<div class="quiz-row comes"><div class="quiz-ask"><span class="digits">${n}</span><span>${q}</span></div></div>`,
};
const record = all => `<div class="record">${each(all, q => `<div><span>${q.asks}</span><b>${[].concat(q.is).join(', ') || 'left open'}</b></div>`)}</div>`;
