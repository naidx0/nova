/* Screenshots and checks of brand-book.html: every page in dark and light at 1440, key pages at 390.
   Checks: no page or console errors, no horizontal overflow, every visible text passes WCAG AA on what it sits on
   (aria-hidden specimens excepted), no U+00B7, no effort bars.
   PW=<path to the playwright package> node src/shoot_brand.cjs [page ...]; exits 1 on any failure.
   Round 18: the kit's live frames of round-18.html must load without errors and match the theme; no bars or
   square spinner anywhere. Shots go to .audit/r18shots/brand/. */
const path = require('path');
const fs = require('fs');
const { chromium } = require(process.env.PW || 'playwright');

const FILE = path.resolve(__dirname, '..', 'brand-book.html');
const OUT = path.resolve(__dirname, '..', '..', '..', '..', '.audit', 'r18shots', 'brand');
const ALL = ['profile', 'identity', 'type', 'color', 'icons', 'motion', 'kit', 'states', 'artifacts', 'interactions', 'product', 'deck', 'marketing', 'scenes', 'screens'];
const PAGES = process.argv.slice(2).length ? process.argv.slice(2) : ALL;
const PHONE = ['profile', 'kit', 'artifacts', 'product', 'deck', 'marketing'];
fs.mkdirSync(OUT, { recursive: true });

function contrastScan() {
  const parse = (c) => { const m = c.match(/[\d.]+/g); if (!m) return null; let v = m.map(Number); if (/^color\(srgb/.test(c)) v = v.map((x, i) => (i < 3 ? x * 255 : x)); if (v.length === 3) v.push(1); return v; };
  const blend = (t, b) => [0, 1, 2].map((i) => t[i] * t[3] + b[i] * (1 - t[3])).concat([1]);
  const L = (c) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2]); };
  const bgOf = (el) => { const st = []; for (let e = el; e; e = e.parentElement) { const c = parse(getComputedStyle(e).backgroundColor); if (c && c[3] > 0) { st.push(c); if (c[3] >= 1) break; } } let b = [255, 255, 255, 1]; for (let i = st.length - 1; i >= 0; i--) b = blend(st[i], b); return b; };
  const bad = [];
  for (const el of document.querySelectorAll('article.page.on *, header.top *, nav.side *')) {
    if (![...el.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim())) continue;
    const r = el.getBoundingClientRect(); if (!r.width || !r.height) continue;
    const cs = getComputedStyle(el); if (cs.visibility === 'hidden') continue;
    if (cs.backgroundClip === 'text' || cs.webkitBackgroundClip === 'text') continue;
    let op = 1; for (let e = el; e; e = e.parentElement) op *= +getComputedStyle(e).opacity; if (op < 0.05) continue;
    if (el.closest('[disabled],[aria-hidden=true],svg')) continue;
    const fg = parse(cs.color); const bg = bgOf(el); const f = blend([fg[0], fg[1], fg[2], fg[3] * op], bg);
    const a = L(f), b = L(bg); const cr = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
    const big = parseFloat(cs.fontSize) >= 18.66 || (parseFloat(cs.fontSize) >= 14 && +cs.fontWeight >= 700);
    if (cr < (big ? 3 : 4.5)) bad.push(`${cr.toFixed(2)} "${el.textContent.trim().slice(0, 40)}" (${el.className || el.tagName})`);
  }
  return [...new Set(bad)];
}

(async () => {
  const html = fs.readFileSync(FILE, 'utf8');
  const errs = [];
  if (html.includes(String.fromCharCode(0xb7))) errs.push('brand-book.html: middle dot (U+00B7)');
  if (/class="efx"|signal-bar/.test(html)) errs.push('brand-book.html: effort bars');
  const b = await chromium.launch();
  let shots = 0, scans = 0;
  for (const [w, tag] of [[1440, ''], [390, '-phone']]) {
    const p = await b.newPage({ viewport: { width: w, height: 900 }, deviceScaleFactor: w < 500 ? 2 : 1 });
    p.on('pageerror', (e) => errs.push('pageerror: ' + e.message));
    p.on('console', (m) => { if (m.type() === 'error') errs.push('console: ' + m.text()); });
    for (const mode of ['dark', 'light']) {
      for (const pg of tag ? PAGES.filter((x) => PHONE.includes(x)) : PAGES) {
        await p.goto('about:blank');
        await p.goto(`file:///${FILE.replace(/\\/g, '/')}#${pg}/${mode}`);
        await p.waitForLoadState('networkidle').catch(() => {});
        await p.waitForTimeout(pg === 'kit' ? 3200 : 600);
        const spinBad = await p.evaluate(() => document.querySelectorAll('.spn-bars, .spn-square, .spn-plan').length);
        if (spinBad) errs.push(`${pg}/${mode}${tag}: ${spinBad} spinners outside the whitelist`);
        if (pg === 'kit') {
          /* file:// frames are opaque origins to the book, so each frame is read through Playwright */
          const fr = [];
          for (const f of p.frames().filter((x) => /round-18\.html\?scene=/.test(x.url()))) fr.push(await f.evaluate(() => [new URLSearchParams(location.search).get('scene'), !!document.querySelector('[data-app]'), document.documentElement.dataset.mode]).catch(() => [f.url(), false, '']));
          if (fr.length < 15) errs.push(`kit/${mode}${tag}: only ${fr.length} live frames`);
          fr.filter(([, ok, th]) => !ok || th !== mode).forEach(([k, ok, th]) => errs.push(`kit/${mode}${tag}: frame ${k} ${ok ? 'theme ' + th : 'did not load the app'}`));
          for (const k of ['pr-review', 'agent-comms']) if (!fr.some(([x, ok]) => x === k && ok)) errs.push(`kit/${mode}${tag}: no live ${k} frame`);
        }
        if (pg === 'artifacts') {
          await p.waitForTimeout(2200);
          const fr = [];
          for (const f of p.frames().filter((x) => /round-18\.html\?scene=/.test(x.url()))) fr.push(await f.evaluate(() => [new URLSearchParams(location.search).get('scene'), !!document.querySelector('[data-app] [data-pv18], [data-app] [data-relay18]'), document.documentElement.dataset.mode]).catch(() => ['?', false, '']));
          for (const k of ['pr-timeline', 'pr-code', 'agent-comms']) if (!fr.some(([x, ok, th]) => x === k && ok && th === mode)) errs.push(`artifacts/${mode}${tag}: frame ${k} missing, not drawn or wrong theme`);
          if (!tag) { await p.evaluate(() => document.querySelector('[data-r18-pr-art]').scrollIntoView()); await p.waitForTimeout(700); await p.screenshot({ path: path.join(OUT, `artifacts-frames-${mode}.png`) }); shots++; }
        }
        const over = await p.evaluate(() => document.documentElement.scrollWidth - innerWidth);
        if (over > 0) errs.push(`${pg}/${mode}${tag}: horizontal overflow ${over}px`);
        const bad = await p.evaluate(contrastScan); scans++;
        if (bad.length) errs.push(`${pg}/${mode}${tag}: contrast\n  ` + bad.join('\n  '));
        await p.screenshot({ path: path.join(OUT, `${pg}-${mode}${tag}.png`), fullPage: true }); shots++;
        /* a full-page capture leaves iframes blank, so the live frames get a viewport shot of their own */
        if (pg === 'kit' && !tag) { await p.evaluate(() => document.querySelector('.r16g').scrollIntoView()); await p.waitForTimeout(700); await p.screenshot({ path: path.join(OUT, `kit-frames-${mode}.png`) }); shots++;
          await p.evaluate(() => document.querySelector('[data-r18-pr]').scrollIntoView()); await p.waitForTimeout(700); await p.screenshot({ path: path.join(OUT, `kit-pr-comms-${mode}.png`) }); shots++;
          for (const [q, n] of [['[data-picker18-showcase]', 'kit-picker'], ['[data-es18-showcase]', 'kit-effort'], ['[data-sph-showcase]', 'kit-avatars'], ['[data-bot-showcase]', 'kit-pilots']]) { await p.evaluate((x) => document.querySelector(x).scrollIntoView({ block: 'center' }), q); await p.waitForTimeout(250); await p.screenshot({ path: path.join(OUT, `${n}-${mode}.png`) }); shots++; } }
      }
    }
    await p.close();
  }
  await b.close();
  console.log(`${shots} shots, ${scans} contrast scans, into ${OUT}`);
  console.log(errs.length ? 'ERRORS\n' + errs.join('\n') : 'no errors');
  process.exit(errs.length ? 1 : 0);
})();
