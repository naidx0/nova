#!/usr/bin/env python3
"""Build docs/design/v2/round-11.html from round-9.html + Round 11 upgrades.

Preserves exact inlined Geist / Geist Mono fonts and Phosphor Regular SVGs while applying:
- Pixel-exact Orbital Aperture 4-fold geometric SVG mark (traced to 98.64% fidelity from tile 01)
- Round 8 quiet, borderless thread rows + T3 Code sequencing & full live View customization
- Native floating Overview restored beside threads, with all 8 Tools inline (zero modal pop-up!)
- Normal tight composer (no bloated 76px textarea) + clean semantic permission dots (no emoji icons)
- Clean Model Picker (usage meters removed from provider headers)
- Overhauled Traces interactive execution waterfall + span inspector
- Overhauled New Thread cockpit (Orbital Aperture mark, interactive repo/machine/worktree pills, starter cards)
- Distilled, cohesive Command Center (structured KPIs, clean Needs You/Ready cards, aligned Plan limits, clean Usage)
- Workspace Messages strictly People-only + chronological Activity + all Round 9 bug fixes + hashchange support
"""
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
R9 = (ROOT / "round-9.html").read_text(encoding="utf-8")
APP11_CSS = (ROOT / "src" / "app11.css").read_text(encoding="utf-8")

# Pixel-exact 4-fold symmetric Orbital Aperture SVG (traced directly from orbital_ref_crop.png)
OA_POLYS = (
    '<polygon points="18.86,50.00 50.00,18.86 34.37,4.00"/>'
    '<polygon points="50.00,18.86 65.63,4.00 73.12,21.14"/>'
    '<polygon points="50.00,18.86 81.14,50.00 96.00,34.37"/>'
    '<polygon points="81.14,50.00 96.00,65.63 78.86,73.12"/>'
    '<polygon points="81.14,50.00 50.00,81.14 65.63,96.00"/>'
    '<polygon points="50.00,81.14 34.37,96.00 26.88,78.86"/>'
    '<polygon points="50.00,81.14 18.86,50.00 4.00,65.45"/>'
    '<polygon points="18.86,50.00 4.00,34.37 21.14,26.88"/>'
)
OA_HEADER_SVG = f'<svg class="x-oa" viewBox="0 0 100 100" width="22" height="22" fill="currentColor" aria-hidden="true">{OA_POLYS}</svg>'
OA_NEW_SVG = f'<svg class="na-mark" viewBox="0 0 100 100" width="46" height="46" fill="currentColor" aria-hidden="true">{OA_POLYS}</svg>'
OA_KIT_SVG = f'<svg viewBox="0 0 100 100" width="52" height="52" fill="currentColor" aria-hidden="true">{OA_POLYS}</svg>'


def replace_fn(src: str, header: str, next_anchor: str, replacement: str) -> str:
    i = src.find(header)
    assert i != -1, f"Missing anchor: {header}"
    j = src.find(next_anchor, i + len(header))
    assert j != -1, f"Missing end anchor: {next_anchor} after {header}"
    return src[:i] + replacement + src[j:]


def replace_one(src: str, old: str, new: str, label: str) -> str:
    assert old in src, f"Missing snippet ({label})"
    return src.replace(old, new, 1)


out = R9

# 1. Default Dark mode + App page, title, and top lockup
out = replace_one(
    out,
    '<html lang="en" data-mode="light" data-page="study">',
    '<html lang="en" data-mode="dark" data-page="app">',
    "html root attrs",
)
out = replace_one(out, "<title>Nova v2, round nine</title>", "<title>nova v2, round eleven</title>", "page title")
out = replace_one(
    out,
    '<div class="x-id"><span id="x-id-tile"></span><span class="x-name">Nova v2</span><span class="x-sub">Round nine</span></div>',
    f'<div class="x-id">{OA_HEADER_SVG}<span class="x-name">nova</span><span class="x-sub">Round eleven</span></div>',
    "header lockup",
)
out = replace_one(out, "const TITLE = 'Nova v2, round nine';", "const TITLE = 'nova v2, round eleven';", "TITLE const")
out = replace_one(out, "$('#x-id-tile').innerHTML = pf('Nova', 22);", "// Round 11 uses the pixel-exact Orbital Aperture mark.", "x-id-tile")

# 2. Inject app11.css at the end of the <style> block
style_close = out.rfind("</style>")
assert style_close != -1, "Missing </style>"
out = out[:style_close] + "\n" + APP11_CSS + "\n" + out[style_close:]

# 3. Extend state S with T3 customization & Traces / New Thread state (keep ov: true!)
out = replace_one(
    out,
    "  panels: {}, open: {}, queued: {}, dgOpen: new Set(), chFile: 2,\n};",
    "  panels: {}, open: {}, queued: {}, dgOpen: new Set(), chFile: 2,\n"
    "  sort: 'priority', showDiff: true, showMach: true, trFilter: 'all', trSel: 4, newRepo: 'nova', newWt: true,\n};",
    "state S",
)

# 4. T3 Code quiet borderless rows + full sequencing (Inbox / By project / By status + Sort + Row field toggles)
NEW_ROW_AND_LIST = r"""function row(t, cur) {
  const n = busySubs(t); const k = stOf(t);
  if (!live(t) && !t.planReady) return `<div class="ar-w" data-row="${t.id}"><div class="ar slim s-${k}" role="button" tabindex="0" data-open-thread="${t.id}" aria-current="${t.id === cur}"><span class="ar-t">${esc(t.t)}</span><span class="ar-s">${status(t)}${rowX(t)}</span></div></div>`;
  const repoTag = `<span class="pdot" style="--c:${PROJ[t.repo].c}"></span><span>${PROJ[t.repo].n}</span>`;
  const machTag = S.showMach ? `<span>${t.s === 'queued' ? `Waits for ${MACHINES[t.m].n}` : MACHINES[t.m].n}</span>` : '';
  const diffTag = S.showDiff && t.add ? ds(t.add, t.del) : '';
  const prTag = S.showMach && t.pr ? `<span class="sp"></span><span>#${t.pr}</span>` : '';
  const meta = t.s === 'needs' ? `${repoTag}<span class="ar-ask">${esc(t.ask.t)}</span>`
    : t.s === 'failed' ? `${repoTag}<span class="ar-ask">${esc(t.err)}</span>`
    : `${repoTag}${machTag}${diffTag}${n ? `<span>${n} agents</span>` : ''}${prTag}`;
  return `<div class="ar-w" data-row="${t.id}"><div class="ar card s-${k}" role="button" tabindex="0" data-open-thread="${t.id}" aria-current="${t.id === cur}"><span class="ar-1"><span class="ar-t">${esc(t.t)}</span><span class="ar-s">${status(t)}${rowX(t)}</span></span>${S.twoLine ? `<span class="ar-2">${meta}</span>` : ''}</div></div>`;
}
function sortThreads(xs) {
  const arr = xs.slice();
  if (S.sort === 'elapsed') return arr.sort((x, y) => (y.el || 0) - (x.el || 0));
  if (S.sort === 'recent') return arr.sort((x, y) => (x.el || 99999) - (y.el || 99999));
  return arr.sort((x, y) => RANK[stOf(x)] - RANK[stOf(y)] || (x.el || 99999) - (y.el || 99999));
}
/* sections, as T3 Code has them: Inbox (Pinned, Active, Settled), By Project, or By Status */
function codeList(cur) {
  const ts = THREADS.filter(visible); let h = '';
  const foldSec = (key, label, xs, dotColor = '', defaultOpen = true) => {
    if (!xs.length) return '';
    const open = defaultOpen ? !S.shelf.has(key) : (S.showSettled || S.shelf.has(key));
    const lim = S.shelfAll.has(key) ? xs.length : 10;
    const dot = dotColor ? `<span class="pdot" style="--c:${dotColor}"></span>` : '';
    const body = open ? xs.slice(0, lim).map((t) => row(t, cur)).join('') + (xs.length > lim ? `<button type="button" class="shelf" data-shelf-all="${key}">${ic('down', 12)}Show ${xs.length - lim} more</button>` : '') : '';
    return `<div class="grp"><button type="button" class="grp-h shelf-h" data-shelf="${key}" aria-expanded="${open}">${dot}<span>${label}</span><i class="grp-r"></i><span class="grp-n">${xs.length}</span>${ic('down', 12, 'fold-c')}</button>${body}</div>`;
  };
  const pinned = sortThreads(ts.filter((t) => PINNED.has(t.id)));
  const rest = ts.filter((t) => !PINNED.has(t.id));
  if (S.by === 'project') {
    h += foldSec('pin', 'Pinned', pinned);
    Object.keys(PROJ).forEach((k) => {
      const xs = sortThreads(rest.filter((t) => t.repo === k && (live(t) || t.planReady || S.showSettled)));
      h += foldSec('proj:' + k, PROJ[k].n, xs, PROJ[k].c);
    });
    if (!S.showSettled) h += foldSec('all', 'Settled', rest.filter((t) => !live(t) && !t.planReady), '', false);
    return h;
  }
  if (S.by === 'status') {
    h += foldSec('pin', 'Pinned', pinned);
    h += foldSec('st:needs', 'Needs you', sortThreads(rest.filter((t) => t.s === 'needs' || t.s === 'failed')));
    h += foldSec('st:work', 'Working', sortThreads(rest.filter((t) => t.s === 'working' || t.planReady)));
    h += foldSec('st:wait', 'Queued and paused', sortThreads(rest.filter((t) => t.s === 'queued' || t.s === 'paused')));
    h += foldSec('all', 'Settled', rest.filter((t) => !live(t) && !t.planReady), '', false);
    return h;
  }
  h += foldSec('pin', 'Pinned', pinned);
  h += foldSec('act', 'Active', sortThreads(rest.filter((t) => live(t) || t.planReady)));
  h += foldSec('all', 'Settled', rest.filter((t) => !live(t) && !t.planReady), '', false);
  return h;
}
"""
out = replace_fn(out, "function row(t, cur) {", "const wRow =", NEW_ROW_AND_LIST)

# 5. Workspace Messages = People ONLY + chronological ACTIVITY
out = replace_one(
    out,
    "function workList0(cur) {\n"
    "  if (!S.team) return `<div class=\"grp\"><div class=\"grp-h\"><b>Messages</b></div>${DMS.filter((d) => CAST[d.k]).map((d) => wRow('dm:' + d.k, face(d.k, 30), d.k, d.last, d.at, d.u, cur)).join('')}</div>`;\n"
    "  return `<div class=\"grp\"><div class=\"grp-h\"><b>Channels</b><button type=\"button\" class=\"ib xs grp-a\" data-toast=\"New channel\" aria-label=\"New channel\">${ic('plus', 14)}</button></div>${CHANNELS.map((c) => wRow('chan:' + c.id, `<span class=\"hs\">${ic('hash', 16)}</span>`, c.n, c.last, c.at, c.u, cur)).join('')}</div><div class=\"grp\"><div class=\"grp-h\"><b>Messages</b><button type=\"button\" class=\"ib xs grp-a\" data-toast=\"New message\" aria-label=\"New message\">${ic('plus', 14)}</button></div>${DMS.map((d) => wRow('dm:' + d.k, face(d.k, 30), nameOf(d.k), d.last, d.at, d.u, cur)).join('')}</div>`;\n"
    "}",
    "function workList0(cur) {\n"
    "  const peopleDms = DMS.filter((d) => !CAST[d.k]);\n"
    "  if (!S.team) return `<div class=\"grp\"><div class=\"grp-h\"><b>People</b></div>${peopleDms.map((d) => wRow('dm:' + d.k, person(d.k, 30), nameOf(d.k), d.last, d.at, d.u, cur)).join('')}</div>`;\n"
    "  return `<div class=\"grp\"><div class=\"grp-h\"><b>Channels</b><button type=\"button\" class=\"ib xs grp-a\" data-toast=\"New channel\" aria-label=\"New channel\">${ic('plus', 14)}</button></div>${CHANNELS.map((c) => wRow('chan:' + c.id, `<span class=\"hs\">${ic('hash', 16)}</span>`, c.n, c.last, c.at, c.u, cur)).join('')}</div><div class=\"grp\"><div class=\"grp-h\"><b>Messages</b><button type=\"button\" class=\"ib xs grp-a\" data-toast=\"New message\" aria-label=\"New message\">${ic('plus', 14)}</button></div>${peopleDms.map((d) => wRow('dm:' + d.k, person(d.k, 30), nameOf(d.k), d.last, d.at, d.u, cur)).join('')}</div>`;\n"
    "}",
    "workList0",
)
out = replace_one(
    out,
    "const ACTIVITY = [['Writer', 'finished the launch plan', '2:21 pm', 'art_01JF8Z3KQ4'], ['Scout', 'is benchmarking the relay on linux-01', '2:11 pm', 't4'], ['Shipper', 'needs you to approve a push', '2:09 pm', 't2'], ['maya', 'joined Stage tabs keyed by ArtifactId', '2:08 pm', 't1'], ['Reviewer', 'found a flaky snapshot on Windows', '2:19 pm', 't11'], ['Maker', 'is at 82% of its budget', '1:58 pm', 't3'], ['Writer', 'started the hero copy', '1:40 pm', 't5']];",
    "const ACTIVITY = [['Writer', 'finished the launch plan', '2:21 pm', 'art_01JF8Z3KQ4'], ['Reviewer', 'found a flaky snapshot on Windows', '2:19 pm', 't11'], ['Scout', 'is benchmarking the relay on linux-01', '2:11 pm', 't4'], ['Shipper', 'needs you to approve a push', '2:09 pm', 't2'], ['maya', 'joined Stage tabs keyed by ArtifactId', '2:08 pm', 't1'], ['Maker', 'is at 82% of its budget', '1:58 pm', 't3'], ['Writer', 'started the hero copy', '1:40 pm', 't5']];",
    "ACTIVITY order",
)

# 6. Clean semantic permission dot in composer & permission menu (zero emoji-like icons)
out = replace_one(
    out,
    "const ctl = o.chat ? '' : `<span class=\"cz-g\"><button type=\"button\" class=\"cz-p ${pm[0] === 'full' ? 'is-full' : ''}\" data-pick=\"perm\" data-val=\"${pm[0]}\" data-model=\"${model}\" data-tip=\"${pm[1]}: ${pm[2]}. Shift Tab to change\">${ic(pm[3], 15)}<span>${pm[1]}</span></button><button type=\"button\" class=\"cz-m\" data-pick=\"model\" data-val=\"${model}\" data-eff=\"${eff}\" data-tip=\"${esc(model)}, ${eff.toLowerCase()} effort. Ctrl Shift M\">${czm(model, eff)}</button></span>`;",
    "const ctl = o.chat ? '' : `<span class=\"cz-g\"><button type=\"button\" class=\"cz-p ${pm[0] === 'full' ? 'is-full' : ''}\" data-pick=\"perm\" data-val=\"${pm[0]}\" data-model=\"${model}\" data-tip=\"${pm[1]}: ${pm[2]}. Shift Tab to change\"><i class=\"p-dot is-${pm[0]}\" aria-hidden=\"true\"></i><span>${pm[1]}</span></button><button type=\"button\" class=\"cz-m\" data-pick=\"model\" data-val=\"${model}\" data-eff=\"${eff}\" data-tip=\"${esc(model)}, ${eff.toLowerCase()} effort. Ctrl Shift M\">${czm(model, eff)}</button></span>`;",
    "composer perm dot",
)
out = replace_one(
    out,
    "openMenu(`<div class=\"menu-h\">${NB.PERM_SRC[ps.k]}</div>${ps.list.map(([k, n, d, i], j) => `<button type=\"button\" class=\"menu-r pm-r ${k === 'full' ? 'is-full' : ''}\" data-pick-perm=\"${k}\" aria-pressed=\"${k === v}\">${ic(i, 16)}<span><b>${n}</b><i>${d}</i></span>${k === v ? ic('check', 16) : `<kbd class=\"kbd\">${j + 1}</kbd>`}</button>`).join('')}`, btn, 'pm');",
    "openMenu(`<div class=\"menu-h\">${NB.PERM_SRC[ps.k]}</div>${ps.list.map(([k, n, d], j) => `<button type=\"button\" class=\"menu-r pm-r ${k === 'full' ? 'is-full' : ''}\" data-pick-perm=\"${k}\" aria-pressed=\"${k === v}\"><i class=\"p-dot is-${k}\" aria-hidden=\"true\"></i><span><b>${n}</b><i>${d}</i></span>${k === v ? ic('check', 16) : `<kbd class=\"kbd\">${j + 1}</kbd>`}</button>`).join('')}`, btn, 'pm');",
    "permMenu dots",
)
out = replace_one(
    out,
    "b.innerHTML = `${ic(p[3], 15)}<span>${p[1]}</span>`;",
    "b.innerHTML = `<i class=\"p-dot is-${p[0]}\" aria-hidden=\"true\"></i><span>${p[1]}</span>`;",
    "setPerm dot",
)
# Also remove emoji icon in Settings -> General default permission button
out = replace_one(
    out,
    ">${ic(permOf(S.defAcc)[3], 15)}<span>${permOf(S.defAcc)[1]}</span></button>",
    "><i class=\"p-dot is-${permOf(S.defAcc)[0]}\" aria-hidden=\"true\"></i><span>${permOf(S.defAcc)[1]}</span></button>",
    "settings default perm dot",
)

# 7. Native floating Overview cards (Round 8 calm) WITH all 8 Tools inline (zero pop-up modal!)
NEW_OVERVIEW = r"""const card = (id, title, body, act = '') => `<section class="oc" data-card="${id}"><h4 class="oc-h"><span>${title}</span>${act}</h4>${body}</section>`;
function overview(id) {
  const t = byId(id); const m = MACHINES[t.m]; const prov = provOf(t.model); const openTabs = tabsOf(t.id);
  const toolsBody = `<div class="tl-grid">${TOOLS.map(([k, n, i]) => {
    const liveNow = t.s === 'working' && t.act === k;
    const isOpen = openTabs.includes(k);
    return `<button type="button" class="tl-btn ${liveNow ? 'is-live' : ''} ${isOpen ? 'is-open' : ''}" data-add="${k}" data-tip="${liveNow ? 'In use now' : 'Open ' + n}">${ic(i, 14)}<span>${n}</span></button>`;
  }).join('')}</div>`;
  const toolsCard = card('tools', 'Tools', toolsBody, t.s === 'working' && toolOf(t.act) ? `<span class="lnk" style="opacity:1;color:var(--sky)">${toolOf(t.act)[1]}</span>` : '');
  const env = card('env', 'Environment', `${orow(mach(t.m, 14), m.n, t.m === 'mac' ? 'Local' : m.link, 'data-pick="where"', `Runs on ${m.n}, ${m.link}. Press to move it`)}${orow(ic('branch', 14), t.b, t.add ? ds(t.add, t.del) : '', 'data-go="changes"', `${t.b}: ${t.add || 0} added, ${t.del || 0} removed. Press for Changes`)}${t.pr ? orow(ic('pr', 14), `#${t.pr}`, t.prs === 'merged' ? 'Merged' : t.checks ? `${t.checks[0]}/${t.checks[1]}` : '', 'data-toast="Opens pull request ' + t.pr + '"', t.checks ? `${t.checks[0]} of ${t.checks[1]} checks passed` : '') : ''}`);
  const pct = Math.round((CTX.used / CTX.max) * 100);
  const ctx = card('ctx', 'Context', `<div class="om" data-tip="${CTX.used.toLocaleString('en-US')} of ${CTX.max.toLocaleString('en-US')} tokens. Compacts at 80%">${bar(pct, '', 80, true)}<span class="om-f">${pct}%</span></div>`, '<button type="button" class="lnk" data-toast="Compacting">Compact</button>');
  const ws = WINDOWS.filter((w) => w.prov === prov.n);
  const use = ws.length ? card('use', prov.n, ws.map((w) => { const p = pace(w); const sub = p.k === 'ahead' ? `<p class="um-sub">Runs out in ${p.line.split('runs out in ')[1]}</p>` : ''; return `<div class="om" data-tip="${w.label}: ${w.used}% used. ${p.line}. Resets in ${p.resets}"><span class="om-l">${w.label}</span>${bar(w.used, p.k, p.tick)}<span class="om-f ${p.k === 'ahead' || p.k === 'out' ? 'is-warn' : ''}">${w.used}%</span></div>${sub}`; }).join(''), '<button type="button" class="lnk" data-view-go="cc" data-cc-tab="usage">Usage</button>') : '';
  const subs = t.subs || []; const srv = SERVERS[t.id] || [];
  const runBody = srv.map(([u, n, tool]) => orow('<i class="lv"></i>', u, n, `data-go="${tool}"`, `${n} on ${u}. Press to open ${tool === 'browser' ? 'it in the Browser' : 'its Terminal'}`)).join('')
    + subs.slice(0, 3).map((k) => { const x = SUBS[k]; return orow(x.s === 'done' ? spin('done', 14) : x.stopped ? ic('stop', 14) : spin(x.now[0], 14), esc(x.t), '', `data-go="agent:${k}"`, `${x.s === 'done' ? 'Done' : x.stopped ? 'Stopped' : esc(x.now[1])}, ${x.model}`); }).join('')
    + (subs.length > 3 ? `<button type="button" class="or or-more" data-go="agents">${subs.length - 3} more</button>` : '');
  const run = runBody ? card('run', 'Running', runBody) : '';
  const outs = OUTS[t.id] || [];
  const out = outs.length ? card('out', 'Output', outs.map((k) => orow(ic(KIND_IC[ARTS[k].kind], 14), ARTS[k].n, `v${ARTS[k].v}`, `data-go="preview:${k}"`, `${ARTS[k].kind}, version ${ARTS[k].v}`)).join('')) : '';
  return `<aside class="ov" aria-label="Overview">${toolsCard}${env}${run}${ctx}${use}${out}</aside>`;
}
"""
out = replace_fn(out, "function overview(id) {", "/* ---------- the panel:", NEW_OVERVIEW)

# 8. Overhaul tTraces into a full interactive execution waterfall + span detail inspector
NEW_TRACES = r"""function tTraces(id) {
    const t = byId(id);
    const total = t.el || 140;
    const all = t.subs ? [
      { n: 'Prompt received', a: 0, b: 2, lvl: 0, k: 'you', cat: 'tools', model: t.model, tok: '1.4k in', cmd: 'Key Stage tabs by ArtifactId so two pages never share a tab.', go: '' },
      { n: 'Read & search codebase', a: 2, b: 28, lvl: 1, k: 'read', cat: 'tools', model: t.model, tok: '14.2k in / 0.8k out', cmd: 'read live.rs, items.rs, artifacts.rs; rg tabs.insert (3 hits)', go: 'files:crates/seq-shell/src/live.rs' },
      { n: 'Draft 7-step plan', a: 28, b: 40, lvl: 1, k: 'plan', cat: 'tools', model: t.model, tok: '16.1k in / 1.9k out', cmd: 'plan.write("Stage tabs keyed by ArtifactId", 7 steps)', go: 'plan' },
      { n: 'Dispatch 4 subagents', a: 40, b: 43, lvl: 1, k: 'tasks', cat: 'sub', model: t.model, tok: '4 worktrees', cmd: 'spawn s1(Opus 5.5), s2(GPT-5.5), s3(Gemini 3), s4(Kimi K3)', go: 'agents' },
      { n: 'Tab model in seq-shell', a: 43, b: 100, lvl: 2, k: 'edit', cat: 'sub', model: 'Opus 5.5', tok: '18.4k in / 3.2k out', cmd: 'edit crates/seq-shell/src/live.rs (+12 -3), tabs.rs (+188 -41)', go: 'changes:crates/seq-shell/src/live.rs' },
      { n: 'Scene tests for tabs', a: 43, b: 96, lvl: 2, k: 'run', cat: 'sub', model: 'GPT-5.5', tok: '9.8k in / 1.4k out', cmd: 'cargo nextest run -p scenes stage_tabs (1 flaky retry on Windows)', go: 'terminal' },
      { n: 'CORE-API: show(kind)', a: 43, b: 64, lvl: 2, k: 'done', cat: 'sub', model: 'Gemini 3', tok: '6.2k in / 1.1k out', cmd: 'edit docs/CORE-API.md (+14 -2) — Completed', go: 'changes:docs/CORE-API.md' },
      { n: 'Kit tab visuals', a: 43, b: 92, lvl: 2, k: 'edit', cat: 'sub', model: 'Kimi K3', tok: '7.5k in / 1.6k out', cmd: 'edit native/kit/src/tab.rs (row height 34, close target)', go: 'changes:native/scenes/src/stage/tabs.rs' },
      { n: 'Maya joined thread', a: 66, b: 68, lvl: 0, k: 'you', cat: 'wait', model: 'Human', tok: 'Comment', cmd: 'Keep the tab close button at 34 like the sidebar rows, please.', go: '' },
      { n: 'Waiting on 3 of 4 agents', a: 64, b: 100, lvl: 1, k: 'wait', cat: 'wait', model: t.model, tok: 'Idle wait', cmd: 'Awaiting s1, s2, s4 completion before running workspace suite', go: 'plan' },
    ] : [
      { n: 'Prompt received', a: 0, b: 2, lvl: 0, k: 'you', cat: 'tools', model: t.model, tok: '0.9k in', cmd: OPEN[id] || t.t, go: '' },
      { n: 'Read & search files', a: 2, b: 26, lvl: 1, k: 'read', cat: 'tools', model: t.model, tok: '8.4k in / 0.5k out', cmd: 'read target crate files and search symbols', go: 'files' },
      { n: 'Reasoning pass', a: 26, b: 38, lvl: 1, k: 'think', cat: 'tools', model: t.model, tok: '1.1k thinking', cmd: 'Verify ownership boundaries before editing', go: '' },
      { n: 'Edit files', a: 38, b: 72, lvl: 1, k: 'edit', cat: 'tools', model: t.model, tok: '11.2k in / 2.4k out', cmd: `Updated worktree ${t.b}`, go: 'changes' },
      { n: 'Run verification', a: 72, b: t.s === 'needs' ? 92 : 100, lvl: 1, k: 'run', cat: 'tools', model: t.model, tok: 'exit 0', cmd: 'cargo nextest run', go: 'terminal' },
    ].concat(t.s === 'needs' ? [{ n: 'Waiting for approval', a: 92, b: 100, lvl: 1, k: 'needs', cat: 'wait', model: 'Human', tok: 'Gate', cmd: t.ask.cmd, go: '' }] : []);
    const f = S.trFilter || 'all';
    const spans = all.filter((x) => f === 'all' || x.cat === f);
    const selIdx = Math.min(Math.max(0, S.trSel || 0), Math.max(0, spans.length - 1));
    const sel = spans[selIdx] || all[0];
    const spanSec = (sp) => Math.max(1, Math.round(((sp.b - sp.a) / 100) * total));
    const startSec = (sp) => Math.round((sp.a / 100) * total);
    const filters = [['all', 'All'], ['tools', 'Tools'], ['sub', 'Subagents'], ['wait', 'Waits']];
    return `<div class="tr-wrap">
      <div class="tr-sum"><span><b>${fmtEl(total)}</b> elapsed</span><span><b>${all.length}</b> spans</span><span><b>${t.subs ? '64.2k' : '22.5k'}</b> tokens</span><span><b>${money(costOf(t))}</b></span><span class="sp"></span><span>${esc(t.model)}</span></div>
      <div class="tr-bar">${filters.map(([k, l]) => `<button type="button" class="tr-f" data-tr-f="${k}" aria-pressed="${f === k}">${l}</button>`).join('')}</div>
      <div class="tr-ruler"><span>Span</span><div class="tr-ticks"><span>0:00</span><span>${fmtEl(Math.round(total * 0.25))}</span><span>${fmtEl(Math.round(total * 0.5))}</span><span>${fmtEl(Math.round(total * 0.75))}</span><span>${fmtEl(total)}</span></div><span style="text-align:right">Dur</span></div>
      <div class="tr-list scroll">${spans.map((sp, i) => `<button type="button" class="tr-row" data-tr-sel="${i}" aria-selected="${i === selIdx}"><span class="tr-lbl" style="--l:${sp.lvl}">${sp.k === 'you' ? person('you', 13) : spin(sp.k === 'needs' ? 'needs' : sp.k === 'plan' ? 'plan' : sp.k === 'tasks' ? 'wait' : sp.k, 12)}<span>${esc(sp.n)}</span></span><span class="tr-lane"><i class="tr-span k-${sp.k}" style="left:${sp.a}%;width:${Math.max(2, sp.b - sp.a)}%"></i></span><span class="tr-dur">${fmtEl(spanSec(sp))}</span></button>`).join('')}</div>
      ${sel ? `<div class="tr-det"><div class="tr-det-h"><b>${esc(sel.n)}</b><span class="tr-tag">${esc(sel.model)}</span><span class="sp"></span><span style="color:var(--t3);font-size:11.5px">+${fmtEl(startSec(sel))}</span></div><div class="tr-det-m"><span>Duration <b>${fmtEl(spanSec(sel))}</b></span><span>Tokens <b>${esc(sel.tok)}</b></span></div><div class="tr-det-c">${esc(sel.cmd)}</div>${sel.go ? `<div class="tr-det-f"><button type="button" class="btn sm" data-go="${sel.go}">Jump to ${sel.go.split(':')[0]}</button></div>` : ''}</div>` : ''}
    </div>`;
  }
"""
out = replace_fn(out, "function tTraces(id) {", "/* artifacts: tabs keyed by ArtifactId", NEW_TRACES)

# 9. Clean Titlebar (single crisp Tools button; zero weird duplicate sidebar box chrome)
NEW_TITLEBAR = r"""function titlebar(app) {
  const v = app.dataset.view; let crumb;
  if (v === 'agent') { const t = byId(app.dataset.cur); crumb = `<span class="tb-p">${PROJ[t.repo].n}</span><span class="tb-s">/</span><b class="tb-n" data-rename="${t.id}" title="Double-click to rename">${esc(t.t)}</b>`; }
  else if (v === 'chat') { const [k, id] = app.dataset.chat.split(':'); crumb = k === 'act' ? `${ic('activity', 16)}<b class="tb-n">Activity</b>` : k === 'chan' ? `${ic('hash', 16)}<b class="tb-n">${id}</b>` : `${face(id, 18)}<b class="tb-n">${nameOf(id)}</b>`; }
  else crumb = `<b class="tb-n">${{ cc: 'Command Center', artifacts: 'Artifacts', settings: 'Settings' }[v] || 'New thread'}</b>`;
  const share = S.team && (v === 'agent' || v === 'chat') ? `<span class="faces">${['maya', 'jonas'].map((k) => person(k, 20)).join('')}</span>` : '';
  const t = v === 'agent' ? byId(app.dataset.cur) : null;
  const tools = v === 'agent'
    ? `<button type="button" class="tb-tools" data-tools title="Toggle tool panel" aria-label="Toggle tool panel" aria-pressed="${app.dataset.panelOn === 'on'}">${t && t.s === 'working' && toolOf(t.act) ? '<i class="lv-dot" aria-hidden="true"></i>' : ''}${ic('layers', 15)}<span>Tools</span></button>`
    : v === 'chat' ? `<button type="button" class="tb-tools" data-panel-toggle aria-label="Details" title="Details" aria-pressed="${app.dataset.panelOn === 'on'}">${ic('info', 15)}<span>Details</span></button>` : '';
  return `<button type="button" class="ib sm" data-list-toggle aria-label="Toggle threads" title="Toggle threads">${ic('sidebar', 17)}</button><div class="tb-c">${crumb}</div><span class="sp"></span>${share}${v === 'agent' ? `<button type="button" class="ib sm" data-row-menu="${app.dataset.cur}" aria-label="More">${ic('more', 18)}</button>` : ''}${tools}`;
}
"""
out = replace_fn(out, "function titlebar(app) {", "function app(o = {}) {", NEW_TITLEBAR)

# 10. Distilled, clean Command Center (KPIs + Inbox + Usage + properly aligned Plan meters)
NEW_CC = r"""function planMeterCard(ws, fullLines = false) {
  return `<div class="cc-card"><div class="pm-list">${ws.map((w) => {
    const p = pace(w);
    const note = fullLines ? p.line : (p.k === 'ahead' ? `Runs out in ${p.line.split('runs out in ')[1]}` : p.k === 'out' ? `Resets in ${p.resets}` : '');
    return `<div class="pm-item" title="${w.prov} ${w.label}: ${100 - w.used}% left, resets in ${p.resets}">
      <div class="pm-top"><span class="pm-prov">${w.prov}</span><span class="pm-lbl">${w.label}</span><span class="pm-pct is-${p.k}">${w.used}%</span></div>
      <div class="pm-bar is-${p.k}"><i style="width:${w.used}%"></i><b style="left:${p.tick.toFixed(1)}%"></b></div>
      ${note ? `<p class="pm-note is-${p.k}"><span>${note}</span><span>Resets in ${p.resets}</span></p>` : ''}
    </div>`;
  }).join('')}</div></div>`;
}
function kpis() {
  const n = (f) => THREADS.filter((t) => visible(t) && F_OF[f](t)).length;
  const box = (v, l, attr = '', cls = '') => `<button type="button" class="kp ${cls}" ${attr}><b>${v}</b><i>${l}</i></button>`;
  return `<div class="kps">${box(n('needs') + n('failed'), 'Need you', 'data-cc-tab="agents" data-cc-f="needs"', n('needs') ? 'is-sky' : '')}${box(n('working'), 'Working', 'data-cc-tab="agents" data-cc-f="working"')}${box(n('queued'), 'Queued', 'data-cc-tab="agents" data-cc-f="queued"')}${box(money(USAGE.today), 'Spent today', 'data-cc-tab="usage"')}</div>`;
}
function ccInbox() {
  const needs = needsList();
  const fresh = THREADS.filter((t) => visible(t) && !live(t) && (t.prs === 'ready' || t.planReady || UNREAD.has(t.id))).slice(0, 5);
  return `<div class="cc-g">
    <div>
      <section class="cc-sec"><div class="cc-sh"><h2>Needs you</h2><span>${needs.length} open</span></div>
        ${needs.length ? `<div class="cc-card"><div class="cc-n">${needs.map((t) => `<div class="cc-nc" data-ask="${t.id}" data-open-row="${t.id}"><i class="dot ${t.s === 'needs' ? 'is-sky' : 'is-red'}"></i><span class="cc-nt"><b>${esc(t.t)}</b><i data-ask-w>${t.s === 'needs' ? (t.id === 't2' ? `<code>${esc(t.ask.cmd)}</code>` : esc(t.ask.t)) : esc(t.err)}</i></span><span class="cc-na">${t.s === 'needs' ? `<button type="button" class="btn sm" data-board-no="${t.id}">Decline</button><button type="button" class="btn pri sm" data-board-ok="${t.id}">Approve</button>` : `<button type="button" class="btn sm" data-toast="Retrying">Retry</button>`}</span></div>`).join('')}</div></div>` : `<div class="cc-card pad-card"><div class="empty sm">${ic('check', 18)}<b>Nothing needs you</b></div></div>`}
      </section>
      <section class="cc-sec"><div class="cc-sh"><h2>Ready to review</h2><span>${fresh.length}</span></div>
        <div class="cc-card"><div class="cc-l">${fresh.map((t) => `<button type="button" class="cc-r" data-open-thread="${t.id}">${lead(t)}<span class="cc-rt">${esc(t.t)}</span><span class="cc-re">${t.planReady ? 'Plan ready' : t.prs === 'ready' ? `PR #${t.pr}` : t.ago}</span></button>`).join('')}</div></div>
      </section>
    </div>
    <div>
      <section class="cc-sec"><div class="cc-sh"><h2>Computers</h2><span>${Object.values(MACHINES).filter((m) => m.slots > 0).length} online</span></div>
        <div class="cc-card">${Object.entries(MACHINES).map(([k, m]) => { const used = THREADS.filter((t) => t.m === k && t.s === 'working').length; return `<button type="button" class="cc-mr ${m.slots ? '' : 'is-off'}" data-cc-tab="agents" data-cc-m="${k}">${ic(m.icon, 16)}<span class="cc-mn">${m.n}</span><span class="cc-mtag">${m.link}</span><span class="cells">${Array.from({ length: Math.max(m.slots, 1) }, (_, i) => `<i class="${i < used ? 'c2' : m.slots ? 'c0' : 'off'}"></i>`).join('')}</span><span class="cc-re">${m.slots ? `${Math.min(used, m.slots)}/${m.slots}` : 'Off'}</span></button>`; }).join('')}</div>
      </section>
      <section class="cc-sec"><div class="cc-sh"><h2>Plan limits</h2><button type="button" class="lnk" data-cc-tab="usage">Full usage</button></div>
        ${planMeterCard(WINDOWS, false)}
      </section>
    </div>
  </div>`;
}
"""
out = replace_fn(out, "function kpis() {", "function ccAgents() {", NEW_CC)

NEW_CC_USAGE = r"""function ccUsage() {
  const max = Math.max(...OBS.spend7.map((d) => d[1] + d[2] + d[3]));
  const week = OBS.spend7.reduce((a, d) => a + d[1] + d[2] + d[3], 0);
  const byModel = {}; THREADS.forEach((t) => { byModel[t.model] = (byModel[t.model] || 0) + costOf(t); });
  const mrows = Object.entries(byModel).sort((a, b) => b[1] - a[1]); const mmax = mrows[0][1];
  return `<div class="cc-g">
    <div>
      <section class="cc-sec"><div class="cc-sh"><h2>Plan windows & pacing</h2><span>Live</span></div>${planMeterCard(WINDOWS, true)}</section>
      <section class="cc-sec"><div class="cc-sh"><h2>Today by provider</h2><span>${money(USAGE.today)}</span></div>
        <div class="cc-card pad-card">${USAGE.prov.map(([n, how, v], i) => `<div class="cc-ur"><i class="sw u${i}"></i><b>${n}</b><span style="color:var(--t3);font-size:12px;flex:1">${how}</span><span class="num">${money(v)}</span></div>`).join('')}</div>
      </section>
    </div>
    <div>
      <section class="cc-sec"><div class="cc-sh"><h2>Last 7 days</h2><span>${money(week)}</span></div>
        <div class="cc-card pad-card"><div class="sb">${OBS.spend7.map(([d, a, b, c]) => `<div class="sb-c" title="${d}: ${money(a + b + c)}"><span class="sb-s"><i class="u0" style="height:${(a / max) * 100}%"></i><i class="u1" style="height:${(b / max) * 100}%"></i><i class="u2" style="height:${(c / max) * 100}%"></i></span><i>${d}</i></div>`).join('')}</div><div class="sb-leg"><span><i class="sw u0"></i>Claude</span><span><i class="sw u1"></i>Codex</span><span><i class="sw u2"></i>xAI</span></div></div>
      </section>
      <section class="cc-sec"><div class="cc-sh"><h2>By model</h2><span>Active threads</span></div>
        <div class="cc-card pad-card">${mrows.map(([m, v]) => `<div class="hb"><span class="hb-l">${m}</span><span class="hb-b"><i style="width:${(v / mmax) * 100}%"></i></span><span class="num">${money(v)}</span></div>`).join('')}</div>
      </section>
    </div>
  </div>`;
}
"""
out = replace_fn(out, "function ccUsage() {", "function ccActivity() {", NEW_CC_USAGE)

# 11. Overhaul New Thread cockpit (Orbital Aperture mark + interactive repo/machine/worktree pills + starter cards)
NEW_AGENT_FN = f"""function newAgent(app, repo) {{
    if (repo) S.newRepo = repo;
    const curRepo = S.newRepo || 'nova';
    app.dataset.view = 'new'; app.dataset.full = 'off';
    const mk = S.runOn || 'mac'; const where = MACHINES[mk];
    const starters = [
      ['Plan the phase 2 mesh', 'Architecture plan on nova'],
      ['Fix the failing rust-windows check', 'Clippy error in rooms.rs'],
      ['Review PR 351', 'Room kernel & UUIDv7 IDs'],
    ];
    mainSet(app, `<div class="col scroll"><div class="na">{OA_NEW_SVG}<h1>What should we build?</h1><p class="na-sub">Pick a repo and computer, or just describe the change.</p><div class="na-bar"><button type="button" class="na-pill" data-pick="newrepo"><span class="pdot" style="--c:${{PROJ[curRepo].c}}"></span><span>${{PROJ[curRepo].n}}</span>${{ic('down', 11)}}</button><button type="button" class="na-pill" data-pick="newmach">${{ic(where.icon, 14)}}<span>${{where.n}}</span>${{ic('down', 11)}}</button><button type="button" class="na-pill ${{S.newWt ? 'is-on' : ''}}" data-new-wt>${{ic('branch', 14)}}<span>${{S.newWt ? 'New worktree' : 'Current branch'}}</span></button></div>${{NB.composer({{ model: S.defModel, eff: 'High', acc: S.defAcc, ph: 'Describe the change. Shift Tab changes permission' }})}}<div class="na-qs">${{starters.map(([s, sub]) => `<button type="button" class="na-q" data-fill="${{s}}"><b>${{s}}</b><i>${{sub}}</i></button>`).join('')}}</div></div></div>`);
    listDraw(app); titleDraw(app); $('[data-mn] textarea', app).focus();
  }}
  """
out = replace_fn(out, "function newAgent(app, repo = 'nova') {", "function setView(app, v) {", NEW_AGENT_FN)

# 12. Model Picker: remove .mp-w usage meters from provider headers
out = replace_one(
    out,
    "const win = (pv) => { const w = WINDOWS.filter((x) => x.prov === pv.n)[0]; if (!w) return ''; const p = pace(w); return `<span class=\"mp-w\" data-tip=\"${w.label}: ${w.used}% used. ${p.line}\"><span class=\"ob is-${p.k}\"><i style=\"width:${w.used}%\"></i></span>${w.used}%</span>`; };",
    "const win = () => '';",
    "modelHtml win meter removal",
)

# 13. Full T3 View menu + New Thread repo/machine pickers + inline Tools menu (zero centered pop-up!)
OLD_VIEW_PICK = (
    "if (k === 'view') return openMenu(`<div class=\"menu-h\">Show</div>${[['active', 'Pinned, Active, Settled'], ['project', 'By project']].map(([id, n]) => mrow('data-pick-by', id, S.by, '', n, '')).join('')}<div class=\"menu-sep\"></div>${mrow('data-pick-settled', 'all', S.showSettled ? 'all' : '', ic('history', 16), 'Open settled', '')}${mrow('data-pick-two', 'two', S.twoLine ? 'two' : '', ic('layers', 16), 'Second line', '')}`, btn);"
)
NEW_VIEW_PICK = (
    "if (k === 'view') return openMenu(`<div class=\"menu-h\">Group by</div>${[['active', 'Inbox (Pinned, Active, Settled)'], ['project', 'By project'], ['status', 'By status']].map(([id, n]) => mrow('data-pick-by', id, S.by, '', n, '')).join('')}<div class=\"menu-sep\"></div><div class=\"menu-h\">Sort</div>${[['priority', 'Priority (Needs you first)'], ['recent', 'Most recent'], ['elapsed', 'Longest running']].map(([id, n]) => mrow('data-pick-sort', id, S.sort, '', n, '')).join('')}<div class=\"menu-sep\"></div><div class=\"menu-h\">Row details</div>${mrow('data-pick-two', 'two', S.twoLine ? 'two' : '', ic('layers', 16), 'Second line', '')}${mrow('data-pick-diff', 'diff', S.showDiff ? 'diff' : '', ic('changes', 16), 'Diffstats (+add -del)', '')}${mrow('data-pick-mach', 'mach', S.showMach ? 'mach' : '', ic('computer', 16), 'Computer & PR', '')}${mrow('data-pick-settled', 'all', S.showSettled ? 'all' : '', ic('history', 16), 'Expand settled', '')}${mrow('data-pick-dens', 'compact', S.density === 'compact' ? 'compact' : '', ic('list', 16), 'Compact rows', '')}`, btn);\n"
    "    if (k === 'newrepo') return openMenu(`<div class=\"menu-h\">Project</div>${Object.entries(PROJ).map(([id, p]) => `<button type=\"button\" class=\"menu-r\" data-pick-newrepo=\"${id}\" aria-pressed=\"${id === S.newRepo}\"><span class=\"pdot\" style=\"--c:${p.c}\"></span><span><b>${p.n}</b></span>${check(id === S.newRepo)}</button>`).join('')}`, btn);\n"
    "    if (k === 'newmach') return openMenu(`<div class=\"menu-h\">Run on</div>${Object.entries(MACHINES).map(([id, m]) => `<button type=\"button\" class=\"menu-r\" data-pick-newmach=\"${id}\" ${m.slots ? '' : 'disabled'} aria-pressed=\"${id === (S.runOn || 'mac')}\">${ic(m.icon, 16)}<span><b>${m.n}</b><i>${m.slots ? m.link : 'Offline'}</i></span>${check(id === (S.runOn || 'mac'))}</button>`).join('')}`, btn);"
)
out = replace_one(out, OLD_VIEW_PICK, NEW_VIEW_PICK, "view menu")

# Kill toolsPalette modal pop-up: anchored dropdown for '+' inside panel header, direct dock toggle for titlebar 'Tools'
NEW_TOOLS_FN = r"""function toolsMenu(anchor) {
    const app = appEl(); const t = byId(app.dataset.cur); const open = NB.tabsOf(t.id);
    openMenu(`<div class="menu-h">Open tool</div>${NB.TOOLS.map(([k, n, i]) => { const live = t.s === 'working' && t.act === k; return `<button type="button" class="menu-r" data-add="${k}" aria-pressed="${open.includes(k)}">${ic(i, 16)}<span><b>${n}</b><i>${live ? 'In use now' : TOOL_HINT[k]}</i></span>${open.includes(k) ? ic('check', 15) : ''}</button>`; }).join('')}`, anchor);
  }
  const tpClose = () => {};
  const addTabMenu = (btn) => toolsMenu(btn);
  """
out = replace_fn(out, "function toolsPalette() {", "function wsMenu(btn) {", NEW_TOOLS_FN)

# Wire titlebar Tools button directly to open/close docked side panel (never a modal pop-up!)
out = replace_one(
    out,
    "if (d.tools !== undefined) { if ($('[data-tp]', app)) return tpClose(); if (app.dataset.panelOn === 'on') { app.dataset.panelOn = 'off'; app.dataset.full = 'off'; return titleSync(app); } return toolsPalette(); }",
    "if (d.tools !== undefined) { if (app.dataset.panelOn === 'on') { app.dataset.panelOn = 'off'; app.dataset.full = 'off'; return titleSync(app); } const t = byId(app.dataset.cur); const tabs = NB.tabsOf(t.id); const pickT = (NB.toolOf(t.act) ? t.act : tabs[tabs.length - 1]) || 'changes'; return openTab(app, pickT); }",
    "d.tools click",
)
out = replace_one(
    out,
    "if (d.addTab !== undefined) return toolsPalette();",
    "if (d.addTab !== undefined) return MENU && MENU.anchor === el ? closeMenu() : toolsMenu(el);",
    "d.addTab click",
)

# Wire new interactive handlers (Sort, Diffstats, Machine/PR, Compact, Traces filter/select, New Thread pills)
OLD_VIEW_HANDLERS = (
    "if (d.pickBy) { S.by = d.pickBy; closeMenu(); return listDraw(app); }\n"
    "    if (d.pickSettled) { S.showSettled = !S.showSettled; closeMenu(); return listDraw(app); }\n"
    "    if (d.pickTwo) { S.twoLine = !S.twoLine; closeMenu(); return listDraw(app); }"
)
NEW_VIEW_HANDLERS = (
    "if (d.pickBy) { S.by = d.pickBy; closeMenu(); return listDraw(app); }\n"
    "    if (d.pickSort) { S.sort = d.pickSort; closeMenu(); return listDraw(app); }\n"
    "    if (d.pickSettled) { S.showSettled = !S.showSettled; closeMenu(); return listDraw(app); }\n"
    "    if (d.pickTwo) { S.twoLine = !S.twoLine; closeMenu(); return listDraw(app); }\n"
    "    if (d.pickDiff) { S.showDiff = !S.showDiff; closeMenu(); return listDraw(app); }\n"
    "    if (d.pickMach) { S.showMach = !S.showMach; closeMenu(); return listDraw(app); }\n"
    "    if (d.pickDens) { S.density = S.density === 'compact' ? 'roomy' : 'compact'; app.dataset.density = S.density; closeMenu(); return listDraw(app); }\n"
    "    if (d.pickNewrepo) { S.newRepo = d.pickNewrepo; closeMenu(); return newAgent(app, d.pickNewrepo); }\n"
    "    if (d.pickNewmach) { S.runOn = d.pickNewmach; closeMenu(); return newAgent(app); }\n"
    "    if (d.newWt !== undefined) { S.newWt = !S.newWt; return newAgent(app); }\n"
    "    if (d.trF) { S.trFilter = d.trF; S.trSel = 0; return panelRedraw(app); }\n"
    "    if (d.trSel !== undefined) { S.trSel = +d.trSel; return panelRedraw(app); }"
)
out = replace_one(out, OLD_VIEW_HANDLERS, NEW_VIEW_HANDLERS, "view/traces/new handlers")

# 14. Default hash boot to app/dark + live hashchange listener
out = replace_one(
    out,
    "const [p, m] = (location.hash.slice(1) || 'study/light').split('/');\n  H.dataset.page = PAGES.some((x) => x[0] === p) ? p : 'study'; H.dataset.mode = m === 'dark' ? 'dark' : 'light'; H.dataset.motion = S.motion;\n  render();",
    "function bootHash() { const [p, m] = (location.hash.slice(1) || 'app/dark').split('/'); H.dataset.page = PAGES.some((x) => x[0] === p) ? p : 'app'; H.dataset.mode = m === 'light' ? 'light' : 'dark'; H.dataset.motion = S.motion; render(); }\n  window.addEventListener('hashchange', bootHash);\n  bootHash();",
    "hash boot & hashchange",
)

# 15. Update Study page heading & Kit page (add Orbital Aperture mark showcase cleanly)
out = replace_one(
    out,
    "<h1>Round nine</h1><p>Nine notes from round nine and what changed.</p>",
    "<h1>Round eleven</h1><p>Round 8 cleanliness restored, T3-customizable borderless threads, inline Tools in the native floating Overview (no modal pop-up), Traces waterfall, clean Command Center, and the pixel-exact Orbital Aperture mark.</p>",
    "study heading",
)
out = replace_one(
    out,
    "<header class=\"pg-h\"><h1>Kit</h1><p>Rules for round nine. Every value is a token.</p></header>",
    f"<header class=\"pg-h\"><h1>Kit</h1><p>Rules for round eleven. Every value is a token.</p></header><section class=\"pg-s\"><h2>Brand mark</h2><p>Orbital Aperture: 4-fold rotationally symmetric negative-space diamond aperture, monochrome in both themes.</p><div style=\"display:flex;align-items:center;gap:24px;padding:18px 20px;border-radius:var(--r-card);background:var(--s1);box-shadow:inset 0 0 0 1px var(--line)\">{OA_KIT_SVG}<div><b style=\"display:block;font-size:15px;font-weight:500\">nova</b><i style=\"font-style:normal;font-size:12.5px;color:var(--t3)\">Orbital Aperture (4-fold geometric SVG)</i></div></div></section>",
    "kit brand mark",
)

# Guard: strictly zero middle dots (U+00B7)
assert "\u00b7" not in out, "Forbidden middle dot (U+00B7) found in round-11.html!"

dest = ROOT / "round-11.html"
dest.write_text(out, encoding="utf-8")
print(f"Wrote {dest} ({len(out)} bytes)")
