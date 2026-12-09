/* ---------- kit: icons, Pilot tiles, spinners, menus ---------- */
const ic = (n, s = 16, cls = '') => `<span class="ic ${cls}" style="--s:${s}px" aria-hidden="true">${ICONS[n] || ''}</span>`;

/* A Pilot as the app draws it (native/kit/src/marks/shapes.rs, ported): its shape's outline in the 0..100 box, filled
   in its colour, and the short pill eye pair (11 by 17, 26 apart) cut out on the solid's centroid, held at the rest
   glance. A busy Pilot wears a corner badge (the thinking dots, the working orbit), as shapes::view does. */
function tileSvg(name, size, state) {
  const f = CAST[name] || CAST.Nova; const sh = SHAPES[f.shape];
  const ex = sh.eye[0] - 1.6, ey = sh.eye[1] + 1.2, w = 11, h = 17;
  const eye = (x) => `<rect x="${(x - w / 2).toFixed(2)}" y="${(ey - h / 2).toFixed(2)}" width="${w}" height="${h}" rx="${w / 2}"/>`;
  const id = 'm' + Math.random().toString(36).slice(2, 8);
  const badge = state !== 'idle' && size >= 18 ? `<i class="pf-b pf-${state}"><i></i><i></i><i></i></i>` : '';
  return `<svg viewBox="0 0 100 100" width="${size}" height="${size}" aria-hidden="true"><defs><mask id="${id}"><path d="${sh.d}" fill="#fff"/><g fill="#000">${eye(ex - 13)}${eye(ex + 13)}</g></mask></defs><path d="${sh.d}" fill="${f.c}" mask="url(#${id})"/></svg>${badge}`;
}
/* the face is drawn when painted, so it follows light and dark and the size it is given */
const pf = (name, s = 20, state = 'idle') => `<span class="pf" data-pilot="${name}" data-state="${state}" style="--s:${s}px" title="${name}${CAST[name] ? ', ' + CAST[name].job.toLowerCase() : ''}"></span>`;
function paintPilots(root = document) { $$('.pf', root).forEach((el) => { el.innerHTML = tileSvg(el.dataset.pilot, parseFloat(el.style.getPropertyValue('--s')), el.dataset.state); }); }
const person = (k, s = 20) => { const p = PEOPLE[k] || PEOPLE.you; return `<span class="person" style="--s:${s}px;background:${p.c}" title="${p.n}">${p.n[0]}</span>`; };
const who = (k, s = 20) => (CAST[k] ? pf(k, s) : person(k, s));
const nameOf = (k) => (CAST[k] ? k : (PEOPLE[k] || PEOPLE.you).n);

/* ---------- spinners, after oxyn's loaders, drawn on a 24 box ----------
   ring: oxyn's own mark, a 7 by 7 dot sheet lit where 1.5 <= distance <= 3.3, each lit dot dipping row by row (works, waits on agents)
   arc: three rings of three arcs, 30 degree gaps, each ring half a segment on, turning against its neighbours (runs a command)
   bars: a ring of bars on an inner circle, a swell passing clockwise (reads)
   dots: a centre dot and rings of round(2 pi k) dots, a ping going out (searches)
   wave: nine pill bars, tapered, lifting on three summed sines (thinks)
   square: an 11 by 11 sheet cut to 7, one ring sweeping out by Chebyshev distance (edits, writes); inward for a plan
   needs: the ring at rest in sky; queued: the ring at rest, dim. Nothing that waits on you moves. */
const SPIN_OF = { run: 'arc', work: 'ring', wait: 'ring', read: 'bars', search: 'dots', think: 'wave', edit: 'square', write: 'square', plan: 'plan', needs: 'needs', queued: 'rest' };
/* under 18 px the sheet is 5 by 5, so each dot still reads */
const RING_LIT = (c, r, n) => { const m = (n - 1) / 2, d = Math.hypot(c - m, r - m); return n === 7 ? d >= 1.5 && d <= 3.3 : d >= 0.9 && d <= 2.3; };
function ringSheet(cls, n = 7) {
  let g = ''; const pitch = 24 / n, rad = n === 7 ? 1.3 : 1.75;
  for (let r = 0; r < n; r++) for (let c = 0; c < n; c++) {
    const lit = RING_LIT(c, r, n); if (!lit) continue;
    g += `<circle class="${lit ? 'l' : 'u'}" cx="${(pitch / 2 + c * pitch).toFixed(2)}" cy="${(pitch / 2 + r * pitch).toFixed(2)}" r="${rad}" style="--r:${r}"/>`;
  }
  return g;
}
function spin(kind, s = 16) {
  const k = SPIN_OF[kind] || kind;
  if (kind === 'done') return `<span class="spn spn-done" style="--s:${s}px">${ic('check', s)}</span>`;
  if (kind === 'failed') return `<span class="spn spn-fail" style="--s:${s}px">${ic('x', s)}</span>`;
  let g = '';
  const n = s < 18 ? 5 : 7;
  if (k === 'ring' || k === 'needs' || k === 'rest') g = ringSheet(k, n);
  else if (k === 'arc') {
    const seg = 120, gap = 30;
    g = [11, 7.4, 3.8].map((r, ri) => {
      const off = ri * (seg / 2) - 90; const capfix = (0.75 / r) * (180 / Math.PI);
      const arcs = [0, 1, 2].map((j) => { const a0 = ((off + j * seg + gap / 2 + capfix) * Math.PI) / 180, a1 = ((off + (j + 1) * seg - gap / 2 - capfix) * Math.PI) / 180; return `<path d="M${(12 + r * Math.cos(a0)).toFixed(2)} ${(12 + r * Math.sin(a0)).toFixed(2)}A${r} ${r} 0 0 1 ${(12 + r * Math.cos(a1)).toFixed(2)} ${(12 + r * Math.sin(a1)).toFixed(2)}"/>`; }).join('');
      return `<g class="a${ri}" style="opacity:${(1 - ri * 0.3).toFixed(2)}">${arcs}</g>`;
    }).join('');
  } else if (k === 'bars') {
    const nb = s < 18 ? 10 : 18, bw = s < 18 ? 2.2 : 1.3;
    g = Array.from({ length: nb }, (_, i) => `<g transform="rotate(${(i * 360) / nb} 12 12)"><rect class="b" x="${12 - bw / 2}" y="1.4" width="${bw}" height="${s < 18 ? 5.4 : 4.4}" rx="${bw / 2}" style="--i:${i}"/></g>`).join('');
  } else if (k === 'dots') {
    g = `<circle class="d" cx="12" cy="12" r="${s < 18 ? 1.5 : 0.95}" style="--i:0"/>`;
    (s < 18 ? [[5.2, 6], [10, 12]] : [[3.6, 6], [7.1, 13], [10.6, 19]]).forEach(([r, n], ri) => { for (let j = 0; j < n; j++) { const a = -Math.PI / 2 + (j / n) * Math.PI * 2; g += `<circle class="d" cx="${(12 + r * Math.cos(a)).toFixed(2)}" cy="${(12 + r * Math.sin(a)).toFixed(2)}" r="${s < 18 ? 1.5 : 0.95}" style="--i:${ri + 1}"/>`; } });
  } else if (k === 'wave') {
    const nw = s < 18 ? 5 : 9, pw = 24 / nw;
    g = Array.from({ length: nw }, (_, i) => { const mid = (nw - 1) / 2; const taper = 1 - Math.abs(i - mid) / (mid + 2); const h = 6 + 14 * taper; return `<rect class="w" x="${(pw * i + pw * 0.2).toFixed(2)}" y="${(12 - h / 2).toFixed(2)}" width="${(pw * 0.6).toFixed(2)}" height="${h.toFixed(2)}" rx="${(pw * 0.3).toFixed(2)}" style="--i:${i}"/>`; }).join('');
  } else {
    /* square and plan: the dot sheet, a ring by Chebyshev distance from the centre */
    const pq = 24 / n, m = (n - 1) / 2;
    for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) { const d = Math.max(Math.abs(x - m), Math.abs(y - m)); g += `<circle class="d" cx="${(pq / 2 + x * pq).toFixed(2)}" cy="${(pq / 2 + y * pq).toFixed(2)}" r="${n === 7 ? 1.05 : 1.45}" style="--i:${k === 'plan' ? m - d : d}"/>`; }
  }
  return `<svg class="spn spn-${k}" viewBox="0 0 24 24" width="${s}" height="${s}" aria-hidden="true">${g}</svg>`;
}
/* oxyn's mark at any size: only the lit dots, no sheet behind them; it dips row by row on hover */
const oxMark = (s = 28) => `<svg class="oxm" viewBox="0 0 24 24" width="${s}" height="${s}" aria-hidden="true">${ringSheet('ring')}</svg>`;
/* the terminal keeps its ASCII: a braille spinner for a running command */
const BRAILLE = '⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏';
const brl = () => `<span class="brl" aria-hidden="true">⠋</span>`;
setInterval(() => { if (matchMedia('(prefers-reduced-motion: reduce)').matches) return; $$('.brl').forEach((e) => { e.textContent = BRAILLE[(BRAILLE.indexOf(e.textContent) + 1) % BRAILLE.length]; }); }, 90);
setInterval(() => { if (matchMedia('(prefers-reduced-motion: reduce)').matches) return; $$('.tick[data-el]').forEach((e) => { if (e.closest('[data-done]')) return; const v = +e.dataset.el + 1; e.dataset.el = v; e.textContent = fmtEl(v); }); }, 1000);

/* ---------- menus ---------- */
let MENU = null;
function closeMenu() { if (MENU) { MENU.remove(); MENU = null; } }
function openMenu(html, anchor, cls = '') {
  closeMenu();
  const m = document.createElement('div'); m.className = 'menu ' + cls; m.innerHTML = html; document.body.appendChild(m); paintPilots(m);
  const r = anchor.getBoundingClientRect(); const mh = m.offsetHeight, mw = m.offsetWidth;
  const up = r.bottom + mh + 12 > innerHeight && r.top > mh + 12;
  m.style.top = (up ? r.top - mh - 6 : r.bottom + 6) + scrollY + 'px';
  m.style.left = Math.min(innerWidth - mw - 12, Math.max(12, r.left)) + 'px';
  MENU = m; m.anchor = anchor; const f = $('button', m); if (f) f.focus({ preventScroll: true });
}
/* ---------- models: by provider, each with how it is paid for, what it is good at, and the effort it takes ---------- */
const PROVIDERS = [
  { k: 'claude', n: 'Claude', how: 'Your plan, through the Claude CLI', win: 0, eff: ['Low', 'Medium', 'High', 'Extra high', 'Max'], models: [['Opus 5.5', 'Hardest work, long runs, plans', '1M'], ['Sonnet 5.5', 'Fast and strong for most code', '1M'], ['Fable 5.2', 'Writing and review', '1M'], ['Haiku 5.5', 'Quick edits and lookups', '200K']] },
  { k: 'codex', n: 'Codex', how: 'Your plan, through the Codex CLI', win: 2, eff: ['Low', 'Medium', 'High', 'Extra high'], models: [['GPT-5.5', 'Strong all-round coder', '400K'], ['GPT-5.5 mini', 'Cheap and quick', '400K']] },
  { k: 'xai', n: 'xAI', how: 'API, your key, per token', win: 3, eff: ['Low', 'Medium', 'High'], models: [['Grok Build 0.1', 'Agentic coding, long runs', '256K'], ['Grok 4.7', 'Research and reasoning', '256K']] },
  { k: 'gemini', n: 'Gemini', how: 'API key', eff: ['Low', 'Medium', 'High'], models: [['Gemini 3', 'Big context, docs and images', '2M']] },
  { k: 'kimi', n: 'Kimi', how: 'Through ACP', eff: ['Medium', 'High'], models: [['Kimi K3', 'Front-end and visuals', '256K']] },
];
const provOf = (m) => PROVIDERS.find((p) => p.models.some((x) => x[0] === m)) || PROVIDERS[0];
const MODELS = PROVIDERS.flatMap((p) => p.models.map((m) => [m[0], p.n]));
