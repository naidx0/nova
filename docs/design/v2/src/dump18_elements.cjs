/* Visible Round 18 elements, one JSON per v2 scene and theme, into .audit/v2-elements/.
   Same frameless window as shoot18_app.cjs: 1404x864 CSS px, device scale 2, study bar hidden.
   node src/dump18_elements.cjs [dark|light]
   Playwright resolves from docs/design/v2/node_modules (npm install there). PW= overrides the package.
   The study bar, the study notes and the Kit page are outside [data-app] and are not recorded.
   Each element also carries its underline: the text-decoration of it or of the nearest ancestor that draws one. */
const path = require('path');
const fs = require('fs');
const { chromium } = require(process.env.PW || 'playwright');

const FILE = path.resolve(__dirname, '..', 'round-18.html');
const OUT = path.resolve(__dirname, '..', '..', '..', '..', '.audit', 'v2-elements');
const MODES = process.argv.slice(2).length ? process.argv.slice(2) : ['dark', 'light'];
const W = 1404;
const H = 864;
fs.mkdirSync(OUT, { recursive: true });

const { SCENES, FRAME_CSS } = require('./scenes18.cjs');

function grab() {
  const dpr = window.devicePixelRatio || 2;
  const app = document.querySelector('[data-app]');
  if (!app) return { dpr, elements: [] };
  // Popovers (the model picker, every menu) are appended to <body>, outside [data-app], and are part of the app.
  const roots = [app, ...document.querySelectorAll('body > .menu')];
  const inScope = (el) => roots.some((r) => r.contains(el));
  const iconByPath = {};
  if (typeof ICONS === 'object' && ICONS) {
    for (const [key, html] of Object.entries(ICONS)) {
      const found = String(html).match(/d="([^"]+)"/);
      if (found && !iconByPath[found[1]]) iconByPath[found[1]] = key;
    }
  }
  const px = (value) => {
    const n = parseFloat(value);
    return Number.isFinite(n) ? Math.round(n * dpr * 100) / 100 : 0;
  };
  const boxOf = (r) => ({
    x: Math.round(r.left * dpr),
    y: Math.round(r.top * dpr),
    w: Math.round(r.width * dpr),
    h: Math.round(r.height * dpr),
  });
  const parseShadows = (css) => {
    if (!css || css === 'none') return [];
    const parts = css.split(/,(?![^(]*\))/);
    return parts.map((part) => {
      const color = (part.match(/rgba?\([^)]*\)|#[0-9a-fA-F]+/) || ['transparent'])[0];
      const nums = (part.replace(/rgba?\([^)]*\)/, '').match(/-?[\d.]+px/g) || []).map((v) => px(v));
      return {
        inset: /\binset\b/.test(part),
        x: nums[0] || 0,
        y: nums[1] || 0,
        blur: nums[2] || 0,
        spread: nums[3] || 0,
        color,
      };
    });
  };
  const opaqueBg = (el) => {
    for (let e = el; e && e !== document.documentElement; e = e.parentElement) {
      const bg = getComputedStyle(e).backgroundColor;
      if (bg && bg !== 'transparent' && !/rgba\(\s*[\d.]+\s*,\s*[\d.]+\s*,\s*[\d.]+\s*,\s*0\s*\)/.test(bg)) return bg;
    }
    return 'transparent';
  };
  const selectorOf = (el) => {
    const parts = [];
    let e = el;
    while (e && e.nodeType === 1 && e !== app && e !== document.body) {
      let s = e.tagName.toLowerCase();
      const attr = [...e.attributes].find((a) => a.name.startsWith('data-') && a.value && a.value.length < 48 && !a.value.includes('"') && !a.value.includes(' '));
      if (e.id) {
        parts.unshift(s + '#' + CSS.escape(e.id));
        break;
      } else if (attr) {
        s += `[${attr.name}="${attr.value}"]`;
      } else if (e.classList.length) {
        s += '.' + [...e.classList].slice(0, 2).map((c) => CSS.escape(c)).join('.');
      }
      const parent = e.parentElement;
      if (parent) {
        const same = [...parent.children].filter((c) => c.tagName === e.tagName);
        if (same.length > 1) s += `:nth-of-type(${same.indexOf(e) + 1})`;
      }
      parts.unshift(s);
      if (parts.length > 8) break;
      e = e.parentElement;
    }
    return parts.join(' > ');
  };
  const iconKey = (el) => {
    const svg = el.tagName.toLowerCase() === 'svg' ? el : el.querySelector('svg');
    if (!svg) return null;
    const path = svg.querySelector('path');
    const d = path && path.getAttribute('d');
    return (d && iconByPath[d]) || null;
  };
  const directText = (el) => {
    let text = '';
    for (const node of el.childNodes) {
      if (node.nodeType === Node.TEXT_NODE) text += node.nodeValue;
    }
    return text.replace(/\s+/g, ' ').trim();
  };
  const hidden = (el) => {
    for (let e = el; e && e !== document.documentElement; e = e.parentElement) {
      const cs = getComputedStyle(e);
      if (cs.display === 'none' || cs.visibility === 'hidden' || Number(cs.opacity) === 0) return true;
    }
    return false;
  };
  const covered = (el, r) => {
    const x = Math.min(innerWidth - 1, Math.max(0, r.left + r.width / 2));
    const y = Math.min(innerHeight - 1, Math.max(0, r.top + r.height / 2));
    const hit = document.elementFromPoint(x, y);
    if (!hit) return true;
    return !(hit === el || el.contains(hit) || hit.contains(el));
  };
  const records = [];
  const seen = new Set();
  const consider = (el, rect, text) => {
    if (!el || seen.has(el) || !inScope(el) || el.closest('.x-bar, .x-toast')) return;
    if (el.tagName.toLowerCase() === 'svg' && el.parentElement && el.parentElement.classList.contains('ic')) return;
    if (hidden(el)) return;
    const r = rect || el.getBoundingClientRect();
    if (r.width < 1 || r.height < 1 || r.bottom < 1 || r.right < 1 || r.top > innerHeight - 1 || r.left > innerWidth - 1) return;
    if (covered(el, r)) return;
    const cs = getComputedStyle(el);
    const box = boxOf(r);
    const radii = ['TopLeft', 'TopRight', 'BottomRight', 'BottomLeft'].map((side) => px(cs['border' + side + 'Radius']));
    const widths = ['Top', 'Right', 'Bottom', 'Left'].map((side) => px(cs['border' + side + 'Width']));
    const styles = ['Top', 'Right', 'Bottom', 'Left'].map((side) => cs['border' + side + 'Style']);
    const shadows = parseShadows(cs.boxShadow);
    const outlineW = px(cs.outlineWidth);
    const ring = widths.some((n, i) => n >= 0.5 && styles[i] !== 'none' && styles[i] !== 'hidden')
      || (outlineW >= 0.5 && cs.outlineStyle !== 'none' && cs.outlineStyle !== 'hidden')
      || shadows.some((s) => s.blur <= dpr * 2 && Math.abs(s.x) <= dpr * 2 && Math.abs(s.y) <= dpr * 2 && s.spread >= 0.5);
    const rad = Math.max(...radii);
    const small = Math.min(box.w, box.h);
    const tag = el.tagName.toLowerCase();
    const role = el.getAttribute('role') || '';
    const pill = rad >= small * 0.45 && box.w > box.h * 1.25 && box.h <= 80 * dpr;
    const circle = rad >= small * 0.45 && Math.abs(box.w - box.h) <= 4 * dpr;
    const ownText = text != null ? text : directText(el);
    const ownBg = cs.backgroundColor;
    const filled = ownBg && ownBg !== 'transparent' && !/rgba\(\s*[\d.]+\s*,\s*[\d.]+\s*,\s*[\d.]+\s*,\s*0\s*\)/.test(ownBg)
      && ownBg !== opaqueBg(el.parentElement);
    const lifted = shadows.some((s) => !s.inset && (s.blur > dpr * 2 || Math.abs(s.y) > dpr * 2));
    let kind = null;
    if (tag === 'input' || tag === 'textarea' || tag === 'select') kind = 'input';
    else if (el.classList.contains('ic') || (tag === 'svg' && el.closest('.ic'))) kind = 'icon';
    else if (tag === 'button' || role === 'button' || role === 'tab') kind = pill ? 'pill' : (circle ? 'ring' : 'button');
    else if (role === 'row' || el.hasAttribute('data-row') || el.classList.contains('ar')) kind = 'row';
    else if (circle && (ring || ownText)) kind = 'ring';
    else if (pill && (ring || ownText)) kind = 'pill';
    else if (ring && box.w >= 48 && box.h >= 32) kind = 'card';
    else if (ownText && box.w * box.h < innerWidth * innerHeight * dpr * dpr * 0.35) kind = 'text';
    else if (ring) kind = 'card';
    // A popover, sheet or filled panel: a blurred shadow or its own fill, with no ring and no text of its own.
    else if ((lifted || filled) && box.w >= 16 && box.h >= 16) kind = 'surface';
    if (!kind) return;
    seen.add(el);
    let underline = null;
    for (let e = el, depth = 0; e && e !== app && e !== document.body && depth < 4; e = e.parentElement, depth++) {
      const ds = getComputedStyle(e);
      if (/underline/.test(ds.textDecorationLine)) {
        underline = {
          line: ds.textDecorationLine,
          style: ds.textDecorationStyle,
          thickness: ds.textDecorationThickness === 'auto' || ds.textDecorationThickness === 'from-font' ? null : px(ds.textDecorationThickness),
          offset: ds.textUnderlineOffset === 'auto' ? null : px(ds.textUnderlineOffset),
          color: ds.textDecorationColor,
        };
        break;
      }
    }
    records.push({
      el,
      selector: selectorOf(el),
      kind,
      text: (ownText || el.getAttribute('aria-label') || '').slice(0, 48),
      icon: kind === 'icon' ? iconKey(el) : null,
      box,
      radius: radii,
      border: {
        width: widths,
        style: styles,
        color: ['Top', 'Right', 'Bottom', 'Left'].map((side) => cs['border' + side + 'Color']),
      },
      outline: { width: outlineW, style: cs.outlineStyle, color: cs.outlineColor, offset: px(cs.outlineOffset) },
      shadows,
      background: cs.backgroundColor,
      parent_background: opaqueBg(el.parentElement),
      color: cs.color,
      underline,
    });
  };
  for (const el of roots.flatMap((r) => [...r.querySelectorAll('button, a, input, textarea, select, svg, [role], [data-row], .ic, .ar, .card')])) {
    consider(el);
  }
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const text = node.nodeValue.replace(/\s+/g, ' ').trim();
    if (!text) continue;
    const el = node.parentElement;
    if (!el || !inScope(el) || el.closest('.x-bar, script, style, svg')) continue;
    const range = document.createRange();
    range.selectNodeContents(node);
    consider(el, range.getBoundingClientRect(), text);
  }
  // Surfaces the selectors above miss: anything with its own border, ring or fill.
  for (const el of roots.flatMap((r) => [...(r === app ? [] : [r]), ...r.querySelectorAll('div, section, li, span, label')])) {
    if (seen.has(el)) continue;
    const cs = getComputedStyle(el);
    const bg = cs.backgroundColor;
    const hasBg = bg && bg !== 'transparent' && !/rgba\(\s*[\d.]+\s*,\s*[\d.]+\s*,\s*[\d.]+\s*,\s*0\s*\)/.test(bg);
    const hasBorder = ['Top', 'Right', 'Bottom', 'Left'].some((side) => parseFloat(cs['border' + side + 'Width']) >= 0.5 && cs['border' + side + 'Style'] !== 'none');
    if (hasBg || hasBorder || (cs.boxShadow && cs.boxShadow !== 'none') || (parseFloat(cs.outlineWidth) >= 0.5 && cs.outlineStyle !== 'none')) consider(el);
  }
  const index = new Map(records.map((rec, i) => [rec.el, i]));
  const elements = records.map((rec) => {
    let parent = null;
    for (let e = rec.el.parentElement; e && e !== app && e !== document.body; e = e.parentElement) {
      if (index.has(e)) { parent = index.get(e); break; }
    }
    const { el, ...rest } = rec;
    return { ...rest, parent };
  });
  return { dpr, css: [innerWidth, innerHeight], device: [Math.round(innerWidth * dpr), Math.round(innerHeight * dpr)], elements };
}

(async () => {
  const browser = await chromium.launch();
  const errs = [];
  let n = 0;
  for (const mode of MODES) {
    for (const [id, drive] of SCENES) {
      const page = await browser.newPage({ viewport: { width: W, height: H }, deviceScaleFactor: 2, reducedMotion: 'reduce' });
      page.on('pageerror', (e) => errs.push(`${id} ${mode}: ${e.message}`));
      const url = 'file:///' + FILE.replace(/\\/g, '/') + '#app/' + mode;
      try {
        await page.goto(url);
        await page.addStyleTag({ content: FRAME_CSS });
        await page.evaluate(async () => {
          await document.fonts.ready;
          if (!document.fonts.check('16px Geist') || !document.fonts.check('16px "Geist Mono"')) throw new Error('Geist did not load');
        });
        await page.waitForTimeout(400);
        const click = async (q) => { await page.click(q); await page.waitForTimeout(220); };
        await drive(click, page);
        await page.waitForTimeout(180);
        const fit = await page.evaluate(() => {
          const app = document.querySelector('[data-app]');
          const bar = document.querySelector('.x-bar');
          const r = app.getBoundingClientRect();
          const b = bar.getBoundingClientRect();
          return { w: Math.round(r.width), h: Math.round(r.height), bar: Math.round(b.height) };
        });
        if (fit.w !== W || fit.h !== H || fit.bar !== 0) errs.push(`${id} ${mode}: frame not hidden (${fit.w}x${fit.h}, bar ${fit.bar})`);
        const dumped = await page.evaluate(grab);
        const file = path.join(OUT, `${id}-${mode}.json`);
        fs.writeFileSync(file, JSON.stringify({ scene: `${id}-${mode}`, ...dumped }));
        n++;
        console.log(`${id}-${mode}: ${dumped.elements.length} elements`);
      } catch (e) {
        errs.push(`${id} ${mode}: ${e.message.split('\n')[0]}`);
      }
      await page.close();
    }
  }
  await browser.close();
  console.log(`${n} dumps in ${OUT}`);
  console.log(errs.length ? 'ERRORS\n' + errs.join('\n') : 'no errors');
  process.exit(errs.length ? 1 : 0);
})().catch((e) => { console.log('CRASH ' + e.message.split('\n').slice(0, 4).join(' ')); process.exit(1); });
