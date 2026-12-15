/* Round 18 controls at rest and under :hover, one JSON per v2 scene and theme, into .audit/v2-hover/ref/.
   Same frameless window and scene drive as dump18_elements.cjs (1404x864 CSS px, device scale 2).
   Hover is forced over CDP (CSS.forcePseudoState) on the control and every ancestor, as a real pointer matches
   them: no pointer moves, so no tooltip opens and no neighbour is hovered by accident.
     node src/hover18.cjs [dark|light] [--scene v2-threads] [--discover]
   The controls are the pairs in tools/fidelity/v2_hover.json: a GPUI debug selector (`handle`) and the Round 18
   selector (`css`) of the same control. --discover ignores the pairs and lists every control whose own style or
   contents change under hover, with a selector, so a new pair can be written.
   Each control records, at rest and hovered: the computed fill (composited over what is under it), ink, border and
   ring, the descendants whose colour, fill or opacity changed, and a clip of the pixels (4 CSS px of context). */
const path = require('path');
const fs = require('fs');
const { chromium } = require(process.env.PW || 'playwright');
const { SCENES, FRAME_CSS, W, H } = require('./scenes18.cjs');

const ROOT = path.resolve(__dirname, '..', '..', '..', '..');
const FILE = path.resolve(__dirname, '..', 'round-18.html');
const OUT = process.env.V2_HOVER_OUT || path.join(ROOT, '.audit', 'v2-hover', 'ref');
const PAIRS = JSON.parse(fs.readFileSync(path.join(ROOT, 'tools', 'fidelity', 'v2_hover.json'), 'utf8')).scenes;
const argv = process.argv.slice(2);
const flag = (name) => { const i = argv.indexOf(name); return i < 0 ? null : argv[i + 1]; };
const DISCOVER = argv.includes('--discover');
const ONLY = flag('--scene');
const MODES = argv.filter((a) => a === 'dark' || a === 'light');
const PAD = 4;

/* Runs in the page. Reads one tagged control: its box, its own computed style, and every descendant's. */
function read(n) {
  const el = document.querySelector(`[data-hv="${n}"]`);
  if (!el) return null;
  const rgba = (css) => {
    /* color-mix() computes to color(srgb r g b / a), each channel 0 to 1. */
    const mixed = String(css).match(/color\(srgb ([^)]+)\)/);
    if (mixed) {
      const p = mixed[1].split(/[\s/]+/).filter(Boolean).map(Number);
      return [Math.round(p[0] * 255), Math.round(p[1] * 255), Math.round(p[2] * 255), p.length > 3 ? p[3] : 1];
    }
    const m = String(css).match(/rgba?\(([^)]+)\)/);
    if (!m) return [0, 0, 0, 0];
    const p = m[1].split(/[\s,/]+/).filter(Boolean).map(Number);
    return [p[0], p[1], p[2], p.length > 3 ? p[3] : 1];
  };
  /* The colour a viewer sees inside the box: each ancestor's fill laid over the one under it. */
  const fill = (node) => {
    const chain = [];
    for (let e = node; e; e = e.parentElement) chain.push(e);
    let out = [255, 255, 255];
    for (const e of chain.reverse()) {
      const c = rgba(getComputedStyle(e).backgroundColor);
      out = out.map((v, i) => v * (1 - c[3]) + c[i] * c[3]);
    }
    return out.map((v) => Math.round(v));
  };
  const shown = (node) => {
    let o = 1;
    for (let e = node; e && e !== document.documentElement; e = e.parentElement) {
      const cs = getComputedStyle(e);
      if (cs.display === 'none' || cs.visibility === 'hidden') return 0;
      o *= Number(cs.opacity);
    }
    return Math.round(o * 100) / 100;
  };
  const own = (node) => {
    const cs = getComputedStyle(node);
    return {
      fill: fill(node),
      background: cs.backgroundColor,
      ink: rgba(cs.color).slice(0, 3),
      border: { width: parseFloat(cs.borderTopWidth) || 0, style: cs.borderTopStyle, color: rgba(cs.borderTopColor) },
      shadow: cs.boxShadow,
      outline: cs.outlineStyle === 'none' ? null : { width: parseFloat(cs.outlineWidth) || 0, color: rgba(cs.outlineColor) },
      opacity: shown(node),
      underline: /underline/.test(cs.textDecorationLine),
      transform: cs.transform === 'none' ? null : cs.transform,
      radius: parseFloat(cs.borderTopLeftRadius) || 0,
    };
  };
  const r = el.getBoundingClientRect();
  const parts = [...el.querySelectorAll('*')].slice(0, 400).map((d, i) => {
    const cs = getComputedStyle(d);
    const b = d.getBoundingClientRect();
    return {
      i,
      tag: d.tagName.toLowerCase() + (d.classList.length ? '.' + [...d.classList].slice(0, 2).join('.') : ''),
      ink: rgba(cs.color).slice(0, 3),
      background: cs.backgroundColor,
      opacity: shown(d),
      box: [b.left, b.top, b.width, b.height].map((v) => Math.round(v * 100) / 100),
    };
  });
  return { box: [r.left, r.top, r.width, r.height].map((v) => Math.round(v * 100) / 100), own: own(el), parts };
}

/* Runs in the page. Every visible control, tagged data-hv, for --discover. */
function candidates() {
  const app = document.querySelector('[data-app]');
  const roots = [app, ...document.querySelectorAll('body > .menu')];
  const seen = new Set();
  const out = [];
  const selectorOf = (el) => {
    const parts = [];
    for (let e = el; e && e.nodeType === 1 && e !== app && e !== document.body && parts.length < 5; e = e.parentElement) {
      let s = e.tagName.toLowerCase();
      const attr = [...e.attributes].find((a) => a.name.startsWith('data-') && a.name !== 'data-hv' && a.value.length < 40 && !/["\s]/.test(a.value));
      if (attr) s += attr.value ? `[${attr.name}="${attr.value}"]` : `[${attr.name}]`;
      else if (e.classList.length) s += '.' + [...e.classList].slice(0, 2).map((c) => CSS.escape(c)).join('.');
      const same = e.parentElement ? [...e.parentElement.children].filter((c) => c.tagName === e.tagName) : [];
      if (same.length > 1 && !attr) s += `:nth-of-type(${same.indexOf(e) + 1})`;
      parts.unshift(s);
    }
    return parts.join(' > ');
  };
  for (const root of roots) {
    for (const el of root.querySelectorAll('button, a, [role=button], [role=tab], [role=menuitem], [data-row], [tabindex], .ar, .menu-r, .card')) {
      if (seen.has(el)) continue;
      const r = el.getBoundingClientRect();
      if (r.width < 4 || r.height < 4 || r.right < 0 || r.bottom < 0 || r.left > innerWidth || r.top > innerHeight) continue;
      const cs = getComputedStyle(el);
      if (cs.display === 'none' || cs.visibility === 'hidden') continue;
      seen.add(el);
      el.setAttribute('data-hv', String(out.length));
      out.push({ n: out.length, css: selectorOf(el), text: (el.getAttribute('aria-label') || el.textContent || '').replace(/\s+/g, ' ').trim().slice(0, 32) });
    }
  }
  return out;
}

/* What differs between two reads of one control. */
function changes(rest, hover) {
  const out = [];
  const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
  for (const key of ['fill', 'ink', 'border', 'shadow', 'outline', 'opacity', 'underline', 'transform']) {
    if (!same(rest.own[key], hover.own[key])) out.push({ what: key, rest: rest.own[key], hover: hover.own[key] });
  }
  for (let i = 0; i < Math.min(rest.parts.length, hover.parts.length); i++) {
    const a = rest.parts[i];
    const b = hover.parts[i];
    for (const key of ['ink', 'background', 'opacity']) {
      if (!same(a[key], b[key])) out.push({ what: `${a.tag} ${key}`, rest: a[key], hover: b[key], box: b.box });
    }
  }
  return out;
}

(async () => {
  const browser = await chromium.launch();
  const errs = [];
  let n = 0;
  for (const mode of MODES.length ? MODES : ['dark', 'light']) {
    for (const [id, drive] of SCENES) {
      if (ONLY && id !== ONLY) continue;
      const pairs = PAIRS[id] || [];
      if (!DISCOVER && !pairs.length) continue;
      const page = await browser.newPage({ viewport: { width: W, height: H }, deviceScaleFactor: 2, reducedMotion: 'reduce' });
      page.on('pageerror', (e) => errs.push(`${id} ${mode}: ${e.message}`));
      try {
        await page.goto('file:///' + FILE.replace(/\\/g, '/') + '#app/' + mode);
        await page.addStyleTag({ content: FRAME_CSS });
        await page.evaluate(async () => { await document.fonts.ready; });
        await page.waitForTimeout(400);
        const click = async (q) => { await page.click(q); await page.waitForTimeout(220); };
        await drive(click, page);
        await page.mouse.move(-5, -5);
        await page.waitForTimeout(180);
        let subjects;
        if (DISCOVER) {
          subjects = (await page.evaluate(candidates)).map((c) => ({ handle: `c${c.n}`, css: c.css, text: c.text, n: c.n }));
        } else {
          subjects = [];
          for (const [i, p] of pairs.entries()) {
            const found = await page.evaluate(({ css, i }) => {
              const all = document.querySelectorAll(css);
              if (all.length) { all[0].setAttribute('data-hv', String(i)); all[0].setAttribute('data-hv-paired', '1'); }
              return all.length;
            }, { css: p.css, i });
            if (!found) { errs.push(`${id} ${mode}: no element for ${p.handle} (${p.css})`); continue; }
            subjects.push({ ...p, n: i });
          }
        }
        const cdp = await page.context().newCDPSession(page);
        await cdp.send('DOM.enable');
        await cdp.send('CSS.enable');
        const { root } = await cdp.send('DOM.getDocument', { depth: 0 });
        const clipDir = path.join(OUT, 'clips', `${id}-${mode}`);
        if (!DISCOVER) fs.mkdirSync(clipDir, { recursive: true });
        const controls = [];
        for (const s of subjects) {
          /* The control and its ancestors, as :hover matches them. */
          const marked = await page.evaluate((k) => {
            document.querySelectorAll('[data-hv-up]').forEach((e) => e.removeAttribute('data-hv-up'));
            let depth = 0;
            for (let e = document.querySelector(`[data-hv="${k}"]`); e && e !== document.documentElement; e = e.parentElement) { e.setAttribute('data-hv-up', '1'); depth++; }
            return depth;
          }, s.n);
          if (!marked) continue;
          const { nodeIds } = await cdp.send('DOM.querySelectorAll', { nodeId: root.nodeId, selector: '[data-hv-up]' });
          const rest = await page.evaluate(read, s.n);
          const b = rest.box;
          const clip = { x: Math.max(0, b[0] - PAD), y: Math.max(0, b[1] - PAD), width: Math.min(W, b[0] + b[2] + PAD) - Math.max(0, b[0] - PAD), height: Math.min(H, b[1] + b[3] + PAD) - Math.max(0, b[1] - PAD) };
          const visible = clip.width > 1 && clip.height > 1;
          if (!DISCOVER && visible) fs.writeFileSync(path.join(clipDir, `${s.handle}-rest.png`), await page.screenshot({ type: 'png', clip }));
          for (const nodeId of nodeIds) await cdp.send('CSS.forcePseudoState', { nodeId, forcedPseudoClasses: ['hover'] });
          const hover = await page.evaluate(read, s.n);
          if (!DISCOVER && visible) fs.writeFileSync(path.join(clipDir, `${s.handle}-hover.png`), await page.screenshot({ type: 'png', clip }));
          for (const nodeId of nodeIds) await cdp.send('CSS.forcePseudoState', { nodeId, forcedPseudoClasses: [] });
          const diff = changes(rest, hover);
          if (DISCOVER) {
            if (diff.length) controls.push({ css: s.css, text: s.text, box: b, changes: diff.slice(0, 6) });
          } else {
            controls.push({ handle: s.handle, css: s.css, only: s.only, box: b, clip: [clip.x, clip.y, clip.width, clip.height], rest: rest.own, hover: hover.own, changes: diff.slice(0, 24) });
          }
        }
        /* Coverage: the controls that change under hover and have no pair yet. */
        const unpaired = [];
        if (!DISCOVER) {
          for (const c of await page.evaluate(candidates)) {
            const depth = await page.evaluate((k) => {
              document.querySelectorAll('[data-hv-up]').forEach((e) => e.removeAttribute('data-hv-up'));
              const el = document.querySelector(`[data-hv="${k}"]`);
              if (!el || el.hasAttribute('data-hv-paired')) return 0;
              let d = 0;
              for (let e = el; e && e !== document.documentElement; e = e.parentElement) { e.setAttribute('data-hv-up', '1'); d++; }
              return d;
            }, c.n);
            if (!depth) continue;
            const { nodeIds } = await cdp.send('DOM.querySelectorAll', { nodeId: root.nodeId, selector: '[data-hv-up]' });
            const rest = await page.evaluate(read, c.n);
            for (const nodeId of nodeIds) await cdp.send('CSS.forcePseudoState', { nodeId, forcedPseudoClasses: ['hover'] });
            const hover = await page.evaluate(read, c.n);
            for (const nodeId of nodeIds) await cdp.send('CSS.forcePseudoState', { nodeId, forcedPseudoClasses: [] });
            if (changes(rest, hover).length) unpaired.push({ css: c.css, text: c.text });
          }
        }
        const file = path.join(OUT, `${id}-${mode}${DISCOVER ? '.discover' : ''}.json`);
        fs.mkdirSync(OUT, { recursive: true });
        fs.writeFileSync(file, JSON.stringify({ scene: `${id}-${mode}`, dpr: 2, css: [W, H], controls, unpaired }, null, DISCOVER ? 1 : 0));
        console.log(`${id}-${mode}: ${controls.length} controls${DISCOVER ? ' change under hover' : `, ${unpaired.length} more change under hover with no pair`}`);
        n++;
      } catch (e) {
        errs.push(`${id} ${mode}: ${e.message.split('\n')[0]}`);
      }
      await page.close();
    }
  }
  await browser.close();
  console.log(`${n} files in ${OUT}`);
  console.log(errs.length ? 'ERRORS\n' + errs.join('\n') : 'no errors');
  process.exit(errs.length ? 1 : 0);
})().catch((e) => { console.log('CRASH ' + e.message.split('\n').slice(0, 4).join(' ')); process.exit(1); });
