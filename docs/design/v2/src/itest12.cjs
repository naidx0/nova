/* Drives round-12.html in Playwright, dark then light, and checks it against DESIGN.md.
   node src/itest12.cjs            (needs `playwright` resolvable, or PW=<path to the playwright package>) */
const path = require('path');
const fs = require('fs');
const { chromium } = require(process.env.PW || 'playwright');

const FILE = path.resolve(process.env.ROUND || path.join(__dirname, '..', 'round-12.html'));
const TOKENS = {
  dark: { '--bg': '#141414', '--bg2': '#0e0e0e', '--s1': '#1f1f1f', '--s2': '#262626', '--t1': '#f5f5f5', '--t2': '#b0b0b0', '--t3': '#878787', '--sky': '#7cc4ff', '--u0': '#d97757', '--u1': '#8e8e93', '--u2': '#6f86d9' },
  light: { '--bg': '#ffffff', '--bg2': '#f7f7f7', '--s1': '#f3f3f3', '--s2': '#eaeaea', '--t1': '#141414', '--t2': '#525252', '--t3': '#6e6e6e', '--sky': '#0b63bd', '--u0': '#c2603f', '--u1': '#6e6e6e', '--u2': '#27408f' },
};
const PILOTS = ['Writer', 'Scout', 'Shipper', 'Reviewer', 'Maker', 'Nova', 'Planner', 'Guard'];
const TOOLS = 'Preview,Changes,Files,Terminal,Browser,Plan,Side chat,Traces';

/* text below 4.5:1 against its painted background (3:1 for large text); runs in the page */
function contrastScan() {
  const parse = (c) => { const m = c.match(/[\d.]+/g); if (!m) return null; const v = m.map(Number); if (v.length === 3) v.push(1); return v; };
  const blend = (t, b) => [0, 1, 2].map((i) => t[i] * t[3] + b[i] * (1 - t[3])).concat([1]);
  const L = (c) => { const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2]); };
  const bgOf = (el) => { const st = []; for (let e = el; e; e = e.parentElement) { const c = parse(getComputedStyle(e).backgroundColor); if (c && c[3] > 0) { st.push(c); if (c[3] >= 1) break; } } let b = [255, 255, 255, 1]; for (let i = st.length - 1; i >= 0; i--) b = blend(st[i], b); return b; };
  const bad = [];
  for (const el of document.querySelectorAll('[data-app] *')) {
    if (![...el.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim())) continue;
    const r = el.getBoundingClientRect(); if (!r.width || !r.height || r.bottom < 0 || r.top > innerHeight) continue;
    const cs = getComputedStyle(el); if (cs.visibility === 'hidden') continue;
    if (cs.backgroundClip === 'text' || cs.webkitBackgroundClip === 'text') continue; /* the shimmer paints its own gradient */
    let op = 1; for (let e = el; e; e = e.parentElement) op *= +getComputedStyle(e).opacity; if (op < 0.05) continue;
    const fg = parse(cs.color); const bg = bgOf(el); const f = blend([fg[0], fg[1], fg[2], fg[3] * op], bg);
    const a = L(f), b = L(bg); const cr = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
    const big = parseFloat(cs.fontSize) >= 18.66 || (parseFloat(cs.fontSize) >= 14 && +cs.fontWeight >= 700);
    if (cr < (big ? 3 : 4.5) && !el.closest('[aria-hidden=true],svg')) bad.push(`${cr.toFixed(2)} "${el.textContent.trim().slice(0, 30)}"`);
  }
  return [...new Set(bad)];
}

(async () => {
  const browser = await chromium.launch();
  const results = []; const errors = [];
  const src = fs.readFileSync(FILE, 'utf8');
  results.push((src.includes('\u00b7') ? 'FAIL ' : 'ok   ') + 'file: no middle dot (U+00B7) anywhere in HTML, CSS or JS');

  for (const mode of ['dark', 'light']) {
    const p = await browser.newPage({ viewport: { width: 1600, height: 960 } });
    p.setDefaultTimeout(4000);
    p.on('pageerror', (e) => errors.push(`${mode} pageerror: ${e.message}`));
    p.on('console', (m) => { if (m.type() === 'error') errors.push(`${mode} console: ${m.text()}`); });
    await p.goto('file:///' + FILE.replace(/\\/g, '/') + '#app/' + mode); await p.waitForTimeout(400);
    const ev = (f, a) => p.evaluate(f, a);
    const t = async (n, f) => { try { const r = await f(); results.push((r === true ? 'ok   ' : 'FAIL ') + `${mode}: ${n}${r === true ? '' : '  -> ' + JSON.stringify(r)}`); } catch (e) { results.push(`FAIL ${mode}: ${n}  -> ${e.message.split('\n')[0]}`); } };
    const contrast = async (n) => t(`${n}: every text passes WCAG AA`, async () => { const bad = await ev(contrastScan); return bad.length ? bad : true; });
    const noModal = async () => !(await ev(() => [...document.querySelectorAll('.tp, [data-tp], [role=dialog]')].some((e) => getComputedStyle(e).display !== 'none' && e.getBoundingClientRect().width > 0)));

    await t('tokens match DESIGN.md', async () => { const got = await ev((ks) => Object.fromEntries(ks.map((k) => [k, getComputedStyle(document.documentElement).getPropertyValue(k).trim().toLowerCase()])), Object.keys(TOKENS[mode])); const off = Object.entries(TOKENS[mode]).filter(([k, v]) => got[k] !== v); return off.length ? off.map(([k, v]) => `${k} ${got[k]} != ${v}`) : true; });
    await t('Orbital Aperture: 8 polygons in currentColor beside a lowercase Geist Medium nova', async () => ev(() => { const s = document.querySelector('.x-id svg'); const n = document.querySelector('.x-name'); const c = getComputedStyle(n); return s.querySelectorAll('polygon').length === 8 && s.getAttribute('fill') === 'currentColor' && n.textContent === 'nova' && c.fontWeight === '500' && /Geist/.test(c.fontFamily) && Math.abs(parseFloat(c.letterSpacing) + 0.375) < 0.01; }));
    await t('the thread list sits on the canvas', async () => ev(() => getComputedStyle(document.querySelector('[data-list-el]')).backgroundColor === getComputedStyle(document.querySelector('.app')).backgroundColor));
    await t('sections are Pinned, Active, Settled', async () => (await ev(() => [...document.querySelectorAll('.ll .grp-h > span:first-child')].map((e) => e.textContent).join())) === 'Pinned,Active,Settled');
    await t('thread rows are borderless: no border, outline, shadow or bracket', async () => ev(() => [...document.querySelectorAll('.ar')].every((e) => { const c = getComputedStyle(e); const b = getComputedStyle(e, '::before'); return c.borderTopWidth === '0px' && c.borderLeftWidth === '0px' && c.boxShadow === 'none' && c.outlineStyle === 'none' && (b.content === 'none' || b.content === 'normal'); })));
    await t('hover fades the status into Pin, Settle, More', async () => { await p.hover('[data-row=t5] .ar'); await p.waitForTimeout(280); const r = await ev(() => [+getComputedStyle(document.querySelector('[data-row=t5] .ar-s .st')).opacity, +getComputedStyle(document.querySelector('[data-row=t5] .ar-x')).opacity, document.querySelectorAll('[data-row=t5] .ar-x .ib').length]); await p.mouse.move(800, 5); return r[0] === 0 && r[1] === 1 && r[2] === 3 ? true : r; });
    await t('View menu: Group by, Sort, Row details; By status regroups the list', async () => { await p.click('[data-pick=view]'); const h = await ev(() => [...document.querySelectorAll('.menu .menu-h')].map((e) => e.textContent).join()); await p.click('[data-pick-by=status]'); const g = await ev(() => [...document.querySelectorAll('.ll .grp-h > span:first-child')].map((e) => e.textContent).join()); await p.click('[data-pick=view]'); await p.click('[data-pick-by=active]'); return h === 'Group by,Sort,Row details' && g.includes('Needs you') ? true : [h, g]; });
    await t('View menu rows line up: no icons in any group', async () => { await p.click('[data-pick=view]'); const n = await ev(() => document.querySelectorAll('.menu .menu-r > svg:first-child, .menu .menu-r > .ic:first-child').length); await p.keyboard.press('Escape'); return n === 0 ? true : n; });
    await t('Overview floats beside the thread at 252px', async () => ev(() => { const o = document.querySelector('[data-mn] .ov'); const c = document.querySelector('[data-mn] [data-col]'); return o.offsetWidth === 252 && o.getBoundingClientRect().left >= c.getBoundingClientRect().right - 1; }));
    await t('Overview Tools card lists the 8 tools inline, in order', async () => (await ev(() => [...document.querySelectorAll('.ov [data-card=tools] .tl-btn > span:not(.ic)')].map((e) => e.textContent).join())) === TOOLS);
    await t('Overview card headings have no dead band above them', async () => ev(() => [...document.querySelectorAll('.ov .oc')].every((c) => c.querySelector('.oc-h').getBoundingClientRect().top - c.getBoundingClientRect().top <= 7)));
    await t('the tool in use carries the Sky wash and nothing else is Sky in the card heading', async () => ev(() => document.querySelectorAll('.ov .tl-btn.is-live').length === 1 && !document.querySelector('.ov [data-card=tools] .oc-h .lnk')));
    await t('a tool in the overview opens the docked panel, never a modal', async () => { await p.click('.ov [data-add=traces]'); await p.waitForTimeout(250); return (await ev(() => document.querySelector('[data-app]').dataset.panelOn === 'on' && document.querySelector('[data-pnl]').dataset.tool === 'traces')) && (await noModal()); });
    await t('the overview steps aside while the panel is open', async () => ev(() => !document.querySelector('[data-mn] .ov') || getComputedStyle(document.querySelector('[data-mn] .ov')).display === 'none'));
    await t('Traces: summary, 4 filters, ruler, waterfall and span drawer', async () => ev(() => !!document.querySelector('.tr-sum') && document.querySelectorAll('.tr-f').length === 4 && !!document.querySelector('.tr-ruler') && document.querySelectorAll('.tr-row').length >= 5 && !!document.querySelector('.tr-det')));
    await t('Traces: the ruler ticks span the lanes', async () => ev(() => { const a = document.querySelector('.tr-ticks').getBoundingClientRect(); const b = document.querySelector('.tr-lane').getBoundingClientRect(); return Math.abs(a.left - b.left) < 2 && Math.abs(a.right - b.right) < 2 ? true : [a.left, b.left, a.right, b.right]; }));
    await t('Traces: Waits filters the spans and a row fills the drawer', async () => { const all = await ev(() => document.querySelectorAll('.tr-row').length); await p.click('[data-tr-f=wait]'); const w = await ev(() => document.querySelectorAll('.tr-row').length); await p.click('.tr-row[data-tr-sel="1"]'); const d = await ev(() => document.querySelector('.tr-det-h b').textContent); await p.click('[data-tr-f=all]'); return w < all && w > 0 && d.length > 0 ? true : [all, w, d]; });
    await contrast('traces panel');
    await t('titlebar Tools closes the panel and the overview marks the open tool', async () => { await p.click('[data-tools]'); await p.waitForTimeout(250); return ev(() => document.querySelector('[data-app]').dataset.panelOn === 'off' && getComputedStyle(document.querySelector('[data-mn] .ov')).display !== 'none' && document.querySelector('.ov [data-add=traces]').classList.contains('is-open')); });
    await t('titlebar Tools reopens the panel directly, no palette', async () => { await p.click('[data-tools]'); await p.waitForTimeout(200); const on = await ev(() => document.querySelector('[data-app]').dataset.panelOn); const m = await noModal(); await p.click('[data-panel-close]'); return on === 'on' && m; });
    await t('composer: one row, permission as a 7px dot with no icon', async () => ev(() => { const ta = document.querySelector('[data-mn] textarea'); const d = document.querySelector('[data-mn] .cz-p .p-dot'); return ta.rows === 1 && ta.offsetHeight <= 40 && d && d.offsetWidth === 7 && !document.querySelector('[data-mn] .cz-p svg'); }));
    await t('composer radius 14, concentric rows in 12px cards', async () => ev(() => { const r = (s) => getComputedStyle(document.querySelector(s)).borderRadius; return r('[data-mn] .cz') === '14px' && r('.ov .oc') === '12px' && r('.ov .tl-btn') === '6px' && r('.ov .or') === '6px'; }));
    await t('permission picker: dots only, no emoji or icon', async () => { await p.click('[data-mn] .cz-p'); const r = await ev(() => { const rows = [...document.querySelectorAll('.menu [data-pick-perm]')]; return rows.length >= 3 && rows.every((e) => e.querySelector('.p-dot') && !e.querySelector('svg:not(:last-child)')) && !/[\u{1F300}-\u{1FAFF}☀-➿]/u.test(document.querySelector('.menu').textContent); }); await p.keyboard.press('Escape'); return r; });
    await t('model picker: 520 wide, no usage meters, Geist keycap, segmented effort with names', async () => { await p.click('[data-mn] .cz-m'); const r = await ev(() => { const m = document.querySelector('.menu.mm'); const k = m.querySelector('kbd'); const seg = [...m.querySelectorAll('.mp-t button')].map((b) => b.textContent); const meters = [...m.querySelectorAll('.mp-w, .mp-g .ob, .mp-g [class*=bar]')].filter((e) => getComputedStyle(e).display !== 'none'); return [m.offsetWidth, meters.length, /Geist/.test(getComputedStyle(k).fontFamily) && !/Mono/.test(getComputedStyle(k).fontFamily), seg.join()]; }); await p.click('.menu [data-pick-eff=Medium]'); const on = await ev(() => document.querySelectorAll('[data-mn] .cz-m .eb i.on').length); await p.keyboard.press('Escape'); return r[0] === 520 && r[1] === 0 && r[2] && r[3] === ['Low','Medium','High','X-high','M'+'ax'].join() && on === 2 ? true : r.concat([on]); });
    await contrast('thread');

    /* new thread cockpit */
    await p.keyboard.press('Escape'); await p.keyboard.press('Control+n'); await p.waitForTimeout(250);
    await t('new thread: 46px mark, three setup pills, three starter cards, centred', async () => ev(() => { const m = document.querySelector('.na-mark'); const na = document.querySelector('.na').getBoundingClientRect(); const mn = document.querySelector('[data-mn]').getBoundingClientRect(); const mid = (na.top + na.bottom) / 2; return m.getBoundingClientRect().width === 46 && m.querySelectorAll('polygon').length === 8 && document.querySelectorAll('.na-pill').length === 3 && document.querySelectorAll('.na-q').length === 3 && Math.abs(mid - (mn.top + mn.bottom) / 2) < 40; }));
    await t('new thread: a starter fills the composer', async () => { await p.click('.na-q'); return (await p.inputValue('[data-mn] textarea')).length > 0; });
    await t('new thread: worktree pill toggles', async () => { await p.click('[data-new-wt]'); return /Current branch/.test(await p.textContent('[data-new-wt]')); });
    await contrast('new thread');

    /* command center */
    await p.click('[data-view-go=cc]'); await p.waitForTimeout(250);
    await t('Command Center: full width, four tabs, four KPIs', async () => ev(() => document.querySelectorAll('.kp').length === 4 && [...document.querySelectorAll('[data-cc-tab]')].map((e) => e.textContent.replace(/\d+/g, '').trim()).filter((x, i, a) => a.indexOf(x) === i).slice(0, 4).join() === 'Inbox,Threads,Usage,Activity' && document.querySelector('[data-list-el]').offsetWidth === 0));
    await t('primary buttons are inverted monochrome, never Sky', async () => ev(() => [...document.querySelectorAll('.btn.pri')].every((b) => { const c = getComputedStyle(b); const root = getComputedStyle(document.documentElement); const rgb = (h) => { const x = h.trim().replace('#', ''); return `rgb(${parseInt(x.slice(0, 2), 16)}, ${parseInt(x.slice(2, 4), 16)}, ${parseInt(x.slice(4, 6), 16)})`; }; return c.backgroundColor === rgb(root.getPropertyValue('--t1')) && c.backgroundColor !== rgb(root.getPropertyValue('--sky')); })));
    await t('rows inside cards are concentric (6px in 12px)', async () => ev(() => [...document.querySelectorAll('.cc-nc, .cc-r, .cc-mr')].every((e) => getComputedStyle(e).borderRadius === '6px')));
    await t('rows stay inside their card padding', async () => ev(() => [...document.querySelectorAll('.cc-card .cc-r, .cc-card .cc-nc, .cc-card .cc-mr')].every((r) => { const c = r.closest('.cc-card').getBoundingClientRect(); const b = r.getBoundingClientRect(); return b.left >= c.left + 5 && b.right <= c.right - 5; })));
    await t('secondary buttons are visible on their card', async () => ev(() => { const b = document.querySelector('.cc-card .btn:not(.pri)'); return getComputedStyle(b).backgroundColor !== getComputedStyle(b.closest('.cc-card')).backgroundColor; }));
    await contrast('command center inbox');
    await t('threads table: no "0s" for a thread that never ran', async () => { await p.click('[data-cc-tab=agents]'); return !(await ev(() => [...document.querySelectorAll('.ct td.num')].some((e) => e.textContent.trim() === '0s'))); });
    await t('usage: provider swatches use the provider tokens', async () => { await p.click('[data-cc-tab=usage]'); return ev(() => { const root = getComputedStyle(document.documentElement); return [0, 1, 2].every((i) => { const s = document.querySelector(`.sb-leg .sw.u${i}`); const tmp = document.createElement('i'); tmp.style.color = root.getPropertyValue(`--u${i}`); document.body.appendChild(tmp); const want = getComputedStyle(tmp).color; tmp.remove(); return getComputedStyle(s).backgroundColor === want; }); }); });
    await contrast('usage');
    await t('activity tab renders', async () => { await p.click('[data-cc-tab=activity]'); return ev(() => document.querySelector('[data-mn]').textContent.length > 100); });

    /* workspace */
    await p.click('[data-rail=work]'); await p.waitForTimeout(250);
    await t('Workspace: Activity, Channels, Messages with people only', async () => ev((pilots) => { const heads = [...document.querySelectorAll('.ll .grp-h b, [data-list-el] .grp-h b')].map((e) => e.textContent); const msgs = [...document.querySelectorAll('[data-list-el] [data-open-chat^="dm:"]')].map((e) => e.querySelector('b').textContent); return !!document.querySelector('[data-open-chat="act:all"]') && heads.includes('Channels') && heads.includes('Messages') && msgs.length >= 3 && msgs.every((n) => !pilots.includes(n)) ? true : [heads, msgs]; }, PILOTS));
    await t('Workspace: nothing on screen opens a direct message with a Pilot', async () => ev((pilots) => { const bad = [...document.querySelectorAll('[data-open-chat^="dm:"]')].map((e) => e.dataset.openChat.slice(3)).filter((k) => pilots.includes(k)); return bad.length ? bad : true; }, PILOTS));
    await t('Workspace: Route to bar sits above the composer and routes a Pilot', async () => { const has = await ev(() => !!document.querySelector('[data-route]')); await p.click('[data-route=Scout]'); return has && (await p.inputValue('[data-mn] textarea')).startsWith('@Scout'); });
    await contrast('workspace');

    /* other pages render cleanly */
    for (const pg of ['study', 'kit']) {
      await t(`${pg} page renders`, async () => { await p.click(`[data-p=${pg}]`); await p.waitForTimeout(200); return ev(() => document.body.innerText.length > 200); });
    }
    await p.close();
  }
  results.push((errors.length ? 'FAIL ' : 'ok   ') + 'no page or console errors' + (errors.length ? '\n  ' + errors.join('\n  ') : ''));
  console.log(results.join('\n'));
  const pass = results.filter((r) => r.startsWith('ok')).length;
  console.log(`${pass} of ${results.length} pass`);
  await browser.close();
  process.exit(pass === results.length ? 0 : 1);
})();
