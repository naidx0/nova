
/* ---------- the overview: small cards floating beside the chat, no panel needed ---------- */
const TOOLS = [['preview', 'Preview', 'preview'], ['changes', 'Changes', 'changes'], ['files', 'Files', 'folder'], ['terminal', 'Terminal', 'terminal'], ['browser', 'Browser', 'web'], ['plan', 'Plan', 'plan'], ['side', 'Side chat', 'sidechat'], ['traces', 'Traces', 'traces']];
const toolOf = (k) => TOOLS.find((x) => x[0] === k);
const tabsOf = (id) => S.panels[id] || (S.panels[id] = []);
const CTX = { used: 124000, max: 200000, compact: 160000 };
const costOf = (t) => t.cost || +((t.el || 120) * 0.0031).toFixed(2);
/* a plan window as the app draws it: label, a 4 px bar with the even-pace tick, the figure; a line only when it matters */
function meter(w, o = {}) {
  const p = pace(w); const say2 = o.lines ? p.line : p.k === 'ahead' ? `Runs out in ${p.line.split('runs out in ')[1]}` : p.k === 'out' ? `Resets in ${p.resets}` : '';
  return `<div class="um" title="${w.label}: ${100 - w.used}% left, resets in ${p.resets}. ${p.line}">${o.prov ? `<span class="um-v">${w.prov}</span>` : ''}<span class="um-l">${w.label}</span><span class="um-b is-${p.k}"><i style="width:${w.used}%"></i><b style="left:${p.tick.toFixed(1)}%"></b></span><span class="um-f">${w.used}%</span></div>${say2 ? `<p class="um-p is-${p.k}">${say2}</p>` : ''}`;
}
/* the overview sits on the window's own ground: a label, then quiet rows; the detail is in each row's tooltip */
const sec = (id, title, body, act = '') => `<section class="os" data-card="${id}"><h4 class="os-h"><span>${title}</span>${act}</h4>${body}</section>`;
const orow = (icon, a, b, attr = '', tip = '') => `<${attr ? 'button type="button"' : 'div'} class="or" ${attr} ${tip ? `data-tip="${esc(tip)}"` : ''}>${icon}<span class="or-l">${a}</span>${b ? `<i>${b}</i>` : ''}</${attr ? 'button' : 'div'}>`;
const bar = (pct, k = '', tick = null, cmp = false) => `<span class="ob is-${k}"><i style="width:${pct}%"></i>${tick !== null ? `<b class="${cmp ? 'cmp' : ''}" style="left:${tick}%"></b>` : ''}</span>`;
const OUTS = { t13: ['art_01JF91C2XP'], t3: ['art_01JF91C2XP'], t1: ['art_01JF8Z7W2M'], t2: ['art_01JF8Z7W2M'] };
/* what the thread has running besides itself: dev servers and watchers, each opens where you can see it */
const SERVERS = { t1: [['localhost:4310', 'seqd dev', 'terminal']], t2: [['localhost:4310', 'seqd dev', 'terminal']], t5: [['localhost:5173', 'vite', 'browser']], t12: [['cargo watch', 'core', 'terminal']] };
function overview(id) {
  const t = byId(id); const m = MACHINES[t.m]; const prov = provOf(t.model);
  const env = sec('env', 'Environment', `${orow(mach(t.m, 14), m.n, t.m === 'mac' ? 'Local' : '', 'data-pick="where"', `Runs on ${m.n}, ${m.link}. Press to move it`)}${orow(ic('branch', 14), t.b, t.add ? ds(t.add, t.del) : '', 'data-go="changes"', `${t.b}: ${t.add || 0} added, ${t.del || 0} removed. Press for Changes`)}${t.pr ? orow(ic('pr', 14), `#${t.pr}`, t.prs === 'merged' ? 'Merged' : t.checks ? `${t.checks[0]}/${t.checks[1]}` : '', 'data-toast="Opens pull request ' + t.pr + '"', t.checks ? `${t.checks[0]} of ${t.checks[1]} checks passed` : '') : ''}`);
  const pct = Math.round((CTX.used / CTX.max) * 100);
  const ctx = sec('ctx', 'Context', `<div class="om" data-tip="${CTX.used.toLocaleString('en-US')} of ${CTX.max.toLocaleString('en-US')} tokens. Compacts at 80%">${bar(pct, '', 80, true)}<span class="om-f">${pct}%</span></div>`, '<button type="button" class="lnk" data-toast="Compacting">Compact</button>');
  const ws = WINDOWS.filter((w) => w.prov === prov.n);
  const use = ws.length ? sec('use', prov.n, ws.map((w) => { const p = pace(w); return `<div class="om" data-tip="${w.label}: ${w.used}% used. ${p.line}. Resets in ${p.resets}"><span class="om-l">${w.label}</span>${bar(w.used, p.k, p.tick)}<span class="om-f ${p.k === 'ahead' || p.k === 'out' ? 'is-warn' : ''}">${w.used}%</span></div>`; }).join(''), '<button type="button" class="lnk" data-view-go="cc" data-cc-tab="usage">Usage</button>') : '';
  const subs = t.subs || []; const srv = SERVERS[t.id] || [];
  const runBody = srv.map(([u, n, tool]) => orow('<i class="lv"></i>', u, '', `data-go="${tool}"`, `${n} on ${u}. Press to open ${tool === 'browser' ? 'it in the Browser' : 'its Terminal'}`)).join('')
    + subs.slice(0, 3).map((k) => { const x = SUBS[k]; return orow(x.s === 'done' ? spin('done', 14) : x.stopped ? ic('stop', 14) : spin(x.now[0], 14), esc(x.t), '', `data-go="agent:${k}"`, `${x.s === 'done' ? 'Done' : x.stopped ? 'Stopped' : esc(x.now[1])}, ${x.model}`); }).join('')
    + (subs.length > 3 ? `<button type="button" class="or or-more" data-go="agents">${subs.length - 3} more</button>` : '');
  const run = runBody ? sec('run', 'Running', runBody) : '';
  const outs = OUTS[t.id] || [];
  const out = outs.length ? sec('out', 'Output', outs.map((k) => orow(ic(KIND_IC[ARTS[k].kind], 14), ARTS[k].n, `v${ARTS[k].v}`, `data-go="preview:${k}"`, `${ARTS[k].kind}, version ${ARTS[k].v}`)).join('')) : '';
  return `<aside class="ov" aria-label="Overview">${env}${run}${ctx}${use}${out}</aside>`;
}
/* ---------- the panel: only for a tool you open ---------- */
function tPlan(id) {
  const t = byId(id); if (!t.plan) return `<div class="pn-b pad"><div class="empty">${ic('plan', 20)}<b>No plan</b><p>Switch to Plan and it writes the steps here first.</p></div></div>`;
  const p = PLANS[t.plan]; const done = p.steps.filter((s) => s[1] === 2).length;
  return `<div class="pn-sub"><b class="pn-t">${esc(p.t)}</b><span class="sp"></span><span class="plan-n">${done} of ${p.steps.length}</span></div><div class="pn-b scroll pad"><ol class="pe" data-plan-ed="${t.plan}">${p.steps.map(([s, st], i) => `<li class="s${st} ${S.hl === i ? 'is-hl' : ''}" data-i="${i}" data-step-row="${t.plan}:${i}"><span class="pe-g">${ic('grip', 14)}</span><span class="plan-s" role="img" aria-label="${STEPW[st]}">${glyph(st)}</span><span class="pe-t" contenteditable="true" spellcheck="false" data-step-t="${t.plan}:${i}">${esc(s)}</span></li>`).join('')}</ol><button type="button" class="pe-add" data-step-add="${t.plan}">${ic('plus', 14)}Add a step</button></div>${t.planReady ? '<div class="pn-f"><span class="sp"></span><button type="button" class="btn pri sm" data-toast="Building from the plan">Build it</button></div>' : ''}`;
}
const TREE = [['crates', 0, 'd'], ['core', 1, 'd'], ['src', 2, 'd'], ['artifacts.rs', 3, 'f', 'crates/core/src/artifacts.rs'], ['rooms.rs', 3, 'f', 'crates/core/src/rooms.rs'], ['store.rs', 3, 'f', 'crates/core/src/store.rs'], ['seq-shell', 1, 'd'], ['src', 2, 'd'], ['live.rs', 3, 'f', 'crates/seq-shell/src/live.rs'], ['native', 0, 'd'], ['scenes', 1, 'd'], ['src', 2, 'd'], ['chat', 3, 'd'], ['items.rs', 4, 'f', 'native/scenes/src/chat/items.rs'], ['stage', 3, 'd'], ['tabs.rs', 4, 'f', 'native/scenes/src/stage/tabs.rs'], ['docs', 0, 'd'], ['CORE-API.md', 1, 'f', 'docs/CORE-API.md']];
const SRC = ['use crate::artifacts::ArtifactId;', '', 'pub struct Stage {', '    tabs: IndexMap<ArtifactId, Tab>,', '    focus: Option<ArtifactId>,', '    dirty: bool,', '}', '', 'impl Stage {', '    pub fn open(&mut self, art: ArtifactId, kind: Kind) {', '        let tab = self.tabs.entry(art).or_insert_with(|| Tab::new(kind));', '        self.focus = Some(art);', '        self.dirty = true;', '    }', '}'];
function tFiles(sel) {
  const f = sel || 'crates/seq-shell/src/live.rs';
  return `<div class="pn-b fs"><div class="fs-t scroll">${TREE.map(([n, d, k, p]) => (k === 'd' ? `<div class="fs-r is-d" style="--d:${d}">${ic('folder', 14)}<span>${n}</span></div>` : `<button type="button" class="fs-r" style="--d:${d}" data-go="files:${p}" data-file="${p}" aria-current="${p === f}">${ic('file', 14)}<span>${n}</span></button>`)).join('')}</div><div class="fs-v scroll"><div class="fs-p">${esc(f)}</div><pre class="code">${SRC.map((l, i) => `<span class="ln">${i + 1}</span>${esc(l)}`).join('\n')}</pre></div></div>`;
}
/* changes: the files, one open at a time with its diff; commit at the bottom */
const HUNK = [[10, 10, 'ctx', 'pub fn open(&mut self, art: ArtifactId, kind: Kind) {'], [11, null, 'del', '    self.tabs.insert(kind, Tab::new(kind));'], [null, 11, 'add', '    let tab = self.tabs.entry(art).or_insert_with(|| Tab::new(kind));'], [null, 12, 'add', '    self.focus = Some(art);'], [12, 13, 'ctx', '    self.dirty = true;'], [13, 14, 'ctx', '}']];
function tChanges() {
  const a = FILES.reduce((s, f) => s + f[1], 0), d = FILES.reduce((s, f) => s + f[2], 0);
  return `<div class="pn-sub"><b class="pn-t">${FILES.length} files</b>${ds(a, d)}<span class="sp"></span><button type="button" class="chip sm" data-pick="chscope">${S.chScope || 'Uncommitted'}${ic('down', 11)}</button></div><div class="pn-b scroll ch">${FILES.map(([f, fa, fd], i) => `<div class="cf ${S.chFile === i ? 'is-open' : ''}" data-file="${f}"><button type="button" class="cf-h" data-ch="${i}">${ic('file', 14)}<span class="cf-n">${f.split('/').pop()}</span><span class="cf-d">${f.split('/').slice(0, -1).join('/')}</span>${ds(fa, fd)}</button><div class="fold ${S.chFile === i ? 'is-open' : ''}"><div><div class="hk">${HUNK.map(([o, n, k, l]) => `<div class="hl ${k}"><span>${o || ''}</span><span>${n || ''}</span><code>${esc(l)}</code></div>`).join('')}</div></div></div></div>`).join('')}</div><div class="pn-f"><input type="text" aria-label="Commit message" placeholder="Commit message"><button type="button" class="btn pri sm" data-commit>Commit</button></div>`;
}
const tPreviewList = () => `<div class="pn-b scroll pad">${Object.entries(ARTS).map(([k, a]) => orow(ic(KIND_IC[a.kind], 16), a.n, `v${a.v}`, `data-go="preview:${k}"`)).join('')}</div>`;
function panel(kind, tool, id, sub, room) {
  if (kind === 'chat') {
    const open = S.open[room] || [];
    const tabs = `<button type="button" class="pt-t" data-tab="about" aria-selected="${tool === 'about'}"><span>About</span></button>${open.length ? `<button type="button" class="pt-t" data-tab="preview" aria-selected="${tool === 'preview'}"><span>Preview</span></button>` : ''}`;
    const body = tool === 'preview' && sub ? artView(sub, room) : `<div class="pn-b scroll pad">${tAbout(room)}</div>`;
    return `<div class="pn-h"><div class="ptabs" role="tablist">${tabs}</div><span class="sp"></span><button type="button" class="ib sm" data-panel-close aria-label="Close">${ic('x', 15)}</button></div><div class="pn-c">${body}</div>`;
  }
  const t = byId(id); const open = tabsOf(id);
  const tabs = open.map((k) => { const x = toolOf(k); return `<span class="pt-w" aria-selected="${tool === k}" data-tab-row="${k}"><button type="button" class="pt-t" data-tab="${k}" aria-selected="${tool === k}">${ic(x[2], 14)}<span>${x[1]}</span>${t.act === k && t.s === 'working' && tool !== k ? '<i class="pt-live"></i>' : ''}</button><button type="button" class="pt-x" data-tab-close="${k}" aria-label="Close ${x[1]}">${ic('x', 11)}</button></span>`; }).join('');
  const body = tool === 'changes' ? tChanges() : tool === 'plan' ? tPlan(id) : tool === 'files' ? tFiles(sub) : tool === 'preview' ? (sub ? artView(sub, room) : tPreviewList()) : tool === 'terminal' ? tTerminal(id) : tool === 'browser' ? tBrowser() : tool === 'side' ? tSide() : tTraces(id);
  return `<div class="pn-h"><div class="ptabs" role="tablist">${tabs}<button type="button" class="ib xs pt-add" data-add-tab title="Open a tool" aria-label="Open a tool">${ic('plus', 14)}</button></div><span class="sp"></span><button type="button" class="ib sm" data-expand aria-label="Full width" title="Full width">${ic('expand', 15)}</button><button type="button" class="ib sm" data-panel-close aria-label="Close the panel" title="Close">${ic('x', 15)}</button></div><div class="pn-c">${body}</div>`;
}

/* ---------- Command Center: less text; the numbers and the actions ---------- */
const CC_TABS = [['overview', 'Inbox'], ['agents', 'Threads'], ['usage', 'Usage'], ['activity', 'Activity']];
const F_OF = { all: () => true, needs: (t) => t.s === 'needs', working: (t) => t.s === 'working', queued: (t) => t.s === 'queued', paused: (t) => t.s === 'paused', failed: (t) => t.s === 'failed', settled: (t) => !live(t) };
const F_N = [['all', 'All'], ['needs', 'Needs you'], ['working', 'Working'], ['queued', 'Queued'], ['paused', 'Paused'], ['failed', 'Failed'], ['settled', 'Settled']];
const stWord = (t) => (t.s === 'working' ? 'Working' : t.s === 'needs' ? 'Needs you' : t.s === 'failed' ? 'Failed' : t.s === 'queued' ? `Queued ${ord(t.q || 1)}` : t.s === 'paused' ? 'Paused' : t.prs === 'merged' ? 'Merged' : t.prs === 'ready' ? 'PR ready' : 'Settled');
function kpis() {
  const n = (f) => THREADS.filter((t) => visible(t) && F_OF[f](t)).length;
  const box = (v, l, attr = '', cls = '') => `<button type="button" class="kp ${cls}" ${attr}><b>${v}</b><i>${l}</i></button>`;
  return `<div class="kps">${box(n('needs') + n('failed'), 'Need you', 'data-cc-tab="agents" data-cc-f="needs"', n('needs') ? 'is-sky' : '')}${box(n('working'), 'Working', 'data-cc-tab="agents" data-cc-f="working"')}${box(n('queued'), 'Queued', 'data-cc-tab="agents" data-cc-f="queued"')}${box(money(USAGE.today), 'Today', 'data-cc-tab="usage"')}</div>`;
}
function ccInbox() {
  const needs = needsList();
  const fresh = THREADS.filter((t) => visible(t) && !live(t) && (t.prs === 'ready' || t.planReady || UNREAD.has(t.id))).slice(0, 5);
  return `<div class="cc-g"><section><h2>Needs you</h2>${needs.length ? `<div class="cc-n">${needs.map((t) => `<div class="cc-nc" data-ask="${t.id}" data-open-row="${t.id}"><i class="dot ${t.s === 'needs' ? 'is-sky' : 'is-red'}"></i><span class="cc-nt"><b>${esc(t.t)}</b><i data-ask-w>${t.s === 'needs' ? esc(t.ask.t) : esc(t.err)}</i></span><span class="cc-na">${t.s === 'needs' ? `<button type="button" class="btn sm" data-board-no="${t.id}">Decline</button><button type="button" class="btn pri sm" data-board-ok="${t.id}">Approve</button>` : `<button type="button" class="btn sm" data-toast="Retrying">Retry</button>`}</span></div>`).join('')}</div>` : `<div class="empty sm">${ic('check', 18)}<b>Nothing needs you</b></div>`}
    <h2>Ready</h2><div class="cc-l">${fresh.map((t) => `<button type="button" class="cc-r" data-open-thread="${t.id}">${lead(t)}<span class="cc-rt">${esc(t.t)}</span><span class="cc-re">${t.planReady ? 'Plan ready' : t.prs === 'ready' ? `#${t.pr}` : t.ago}</span></button>`).join('')}</div></section>
    <section><h2>Plans</h2><div class="cc-card">${WINDOWS.map((w) => meter(w, { prov: true })).join('')}</div>
    <h2>Computers</h2><div class="cc-card">${Object.entries(MACHINES).map(([k, m]) => { const used = THREADS.filter((t) => t.m === k && t.s === 'working').length; return `<button type="button" class="cc-mr ${m.slots ? '' : 'is-off'}" data-cc-tab="agents" data-cc-m="${k}">${ic(m.icon, 16)}<span class="cc-mn">${m.n}</span><span class="cells">${Array.from({ length: Math.max(m.slots, 1) }, (_, i) => `<i class="${i < used ? 'c2' : m.slots ? 'c0' : 'off'}"></i>`).join('')}</span><span class="cc-re">${m.slots ? `${Math.min(used, m.slots)}/${m.slots}` : 'Off'}</span></button>`; }).join('')}</div></section></div>`;
}
function ccAgents() {
  const q = S.ccQ.toLowerCase(); const mf = S.ccM;
  const rows = THREADS.filter((t) => visible(t) && F_OF[S.ccFilter](t) && (!mf || t.m === mf) && (!q || (t.t + t.repo + t.model).toLowerCase().includes(q)));
  const rank = { needs: 0, failed: 1, working: 2, queued: 3, paused: 4, settled: 5, stopped: 5 };
  const key = { status: (t) => rank[t.s] * 1e6 - (t.el || 0), time: (t) => -(t.el || 0), cost: (t) => -costOf(t), computer: (t) => Object.keys(MACHINES).indexOf(t.m) }[S.ccSort];
  rows.sort((a, b) => key(a) - key(b));
  const cnt = (f) => THREADS.filter((t) => visible(t) && F_OF[f](t)).length;
  const sel = [...S.ccSel].filter((id) => rows.some((t) => t.id === id));
  const th = (k, n, cls = '') => `<th class="${cls}">${k ? `<button type="button" data-cc-sort="${k}" aria-pressed="${S.ccSort === k}">${n}${S.ccSort === k ? ic('down', 11) : ''}</button>` : n}</th>`;
  return `<div class="ct-bar"><div class="fchips">${F_N.map(([k, n]) => `<button type="button" class="fchip" data-cc-f="${k}" aria-pressed="${S.ccFilter === k}">${n}<i>${cnt(k)}</i></button>`).join('')}</div><span class="sp"></span>${mf ? `<button type="button" class="chip" data-cc-m="">${MACHINES[mf].n}${ic('x', 11)}</button>` : ''}<label class="srch">${ic('search', 14)}<input type="text" data-cc-q value="${esc(S.ccQ)}" placeholder="Filter" aria-label="Filter threads"></label></div>
  <div class="ct-sel ${sel.length ? 'is-on' : ''}"><b>${sel.length} selected</b><button type="button" class="btn sm" data-bulk="pause">Pause</button><button type="button" class="btn sm" data-bulk="resume">Resume</button><button type="button" class="btn sm" data-bulk="stop">Stop</button><button type="button" class="btn sm" data-bulk="settle">Settle</button><button type="button" class="btn sm" data-pick="bulkmove">Run on</button><span class="sp"></span><button type="button" class="lnk" data-bulk="clear">Clear</button></div>
  <div class="ct-w scroll"><table class="ct"><thead><tr><th class="c-ck"><input type="checkbox" data-cc-all ${sel.length && sel.length === rows.length ? 'checked' : ''} aria-label="Select all"></th>${th('status', 'Status')}${th('', 'Thread')}${th('computer', 'Computer')}${th('', 'Model')}${th('time', 'Time', 'r')}${th('cost', 'Cost', 'r')}<th></th></tr></thead><tbody>${rows.map((t) => `<tr class="is-${t.s}" data-open-row="${t.id}"><td class="c-ck"><input type="checkbox" data-cc-sel="${t.id}" ${S.ccSel.has(t.id) ? 'checked' : ''} aria-label="Select ${esc(t.t)}"></td><td><span class="ct-s s-${t.s}">${lead(t)}${stWord(t)}</span></td><td class="c-t"><b>${esc(t.t)}</b><i>${PROJ[t.repo].n}</i></td><td class="c-m">${MACHINES[t.m].n}</td><td class="c-m">${t.model}</td><td class="r num">${t.s === 'queued' ? '' : fmtEl(t.el || 0)}</td><td class="r num">${money(costOf(t))}</td><td class="c-a"><button type="button" class="ib xs" data-row-menu="${t.id}" aria-label="More">${ic('more', 14)}</button></td></tr>`).join('')}</tbody></table>${rows.length ? '' : `<div class="empty">${ic('search', 18)}<b>No threads match</b></div>`}</div><p class="ct-f">${rows.length} of ${THREADS.filter(visible).length}</p>`;
}
function ccUsage() {
  const max = Math.max(...OBS.spend7.map((d) => d[1] + d[2] + d[3]));
  const week = OBS.spend7.reduce((a, d) => a + d[1] + d[2] + d[3], 0);
  const byModel = {}; THREADS.forEach((t) => { byModel[t.model] = (byModel[t.model] || 0) + costOf(t); });
  const mrows = Object.entries(byModel).sort((a, b) => b[1] - a[1]); const mmax = mrows[0][1];
  return `<div class="cc-g"><section><h2>Plans</h2><div class="cc-card">${WINDOWS.map((w) => meter(w, { prov: true, lines: true })).join('')}</div>
    <h2>Today</h2><div class="cc-card">${USAGE.prov.map(([n, , v], i) => `<div class="cc-ur"><i class="sw u${i}"></i><b>${n}</b><span class="num">${money(v)}</span></div>`).join('')}</div></section>
    <section><h2>7 days <span class="h-n">${money(week)}</span></h2><div class="cc-card"><div class="sb">${OBS.spend7.map(([d, a, b, c]) => `<div class="sb-c" title="${d}: ${money(a + b + c)}"><span class="sb-s"><i class="u0" style="height:${(a / max) * 100}%"></i><i class="u1" style="height:${(b / max) * 100}%"></i><i class="u2" style="height:${(c / max) * 100}%"></i></span><i>${d}</i></div>`).join('')}</div></div>
    <h2>By model</h2><div class="cc-card">${mrows.map(([m, v]) => `<div class="hb"><span class="hb-l">${m}</span><span class="hb-b"><i style="width:${(v / mmax) * 100}%"></i></span><span class="num">${money(v)}</span></div>`).join('')}</div></section></div>`;
}
function ccActivity() {
  const k = OBS.kpi; const mx = Math.max(...OBS.runsHour);
  const stat = (v, l) => `<div class="st-b"><b>${v}</b><i>${l}</i></div>`;
  return `<div class="stats">${stat(k.runs, 'Runs')}${stat(Math.round((k.done / k.runs) * 100) + '%', 'Finished')}${stat(fmtEl(k.p50), 'Median')}${stat(fmtEl(k.p95), 'p95')}${stat(fmtEl(k.wait), 'Wait on you')}${stat(k.tokens + 'M', 'Tokens')}</div>
  <div class="cc-g"><section><h2>Runs by hour</h2><div class="cc-card"><div class="hr">${OBS.runsHour.map((v, h) => `<span class="hr-c" title="${h}:00, ${v} runs"><i style="height:${(v / mx) * 100}%"></i></span>`).join('')}</div><div class="hr-k"><i>12 am</i><i>6 am</i><i>12 pm</i><i>6 pm</i><i>Now</i></div></div>
    <h2>Time</h2><div class="cc-card">${[['Reading', 31], ['Editing', 24], ['Commands', 27], ['Thinking', 9], ['Waiting on you', 9]].map(([n, v]) => `<div class="hb"><span class="hb-l">${n}</span><span class="hb-b"><i style="width:${v * 3}%"></i></span><span class="num">${v}%</span></div>`).join('')}</div></section>
    <section><h2>Computers</h2><div class="cc-card"><table class="mt"><thead><tr><th></th><th class="r">Runs</th><th class="r">Finished</th><th class="r">Latency</th></tr></thead><tbody>${OBS.machines.map(([m, r, s, ms]) => `<tr><td>${MACHINES[m].n}</td><td class="r num">${r}</td><td class="r num">${Math.round(s * 100)}%</td><td class="r num">${ms ? ms + ' ms' : 'Local'}</td></tr>`).join('')}</tbody></table></div></section></div>`;
}
function cc() {
  const body = { overview: ccInbox, agents: ccAgents, usage: ccUsage, activity: ccActivity }[S.ccTab]();
  return `<div class="col scroll"><div class="col-w wide cc"><header class="cc-h"><h1>Command Center</h1><div class="seg" role="tablist">${CC_TABS.map(([k, n]) => `<button type="button" data-cc-tab="${k}" aria-pressed="${S.ccTab === k}">${n}${k === 'overview' && needsList().length ? `<i class="seg-n">${needsList().length}</i>` : ''}</button>`).join('')}</div></header>${S.ccTab === 'overview' ? kpis() : ''}${body}</div></div>`;
}
/* ---------- artifacts: a library of live thumbnails; pick one and it opens beside the grid ---------- */
const thumb = (k) => ART_SRC[k].view().replace(/<(\/?)button/g, '<$1span').replace(/<input[^>]*>/g, '');
function artifactsPage() {
  const kinds = ['All', 'HTML', 'React', 'Markdown', 'CSV'];
  const ks = Object.keys(ARTS).filter((k) => S.artKind === 'All' || ARTS[k].kind === S.artKind);
  const grid = `<div class="lib">${ks.map((k) => { const a = ARTS[k]; return `<button type="button" class="lb" data-art-sel="${k}" aria-pressed="${S.artSel === k}"><span class="lb-v"><span class="lb-s av av-${a.kind.toLowerCase()}">${thumb(k)}</span></span><span class="lb-m"><b>${a.n}</b><i>${a.kind}, v${a.v}, ${a.at}</i></span></button>`; }).join('')}</div>`;
  const a = S.artSel && ARTS[S.artSel];
  const side = a ? `<aside class="al-p"><div class="pn-sub">${ic(KIND_IC[a.kind], 15)}<b class="pn-t">${a.n}</b><span class="pn-v">v${a.v}</span><span class="sp"></span><button type="button" class="btn sm" data-art-open="${S.artSel}">Open in its thread</button><button type="button" class="ib sm" data-art-sel="" aria-label="Close">${ic('x', 15)}</button></div><div class="pn-b scroll av av-${a.kind.toLowerCase()}">${ART_SRC[S.artSel].view()}</div></aside>` : '';
  return `<div class="al-w ${a ? 'has-p' : ''}"><div class="al-l scroll"><header class="cc-h"><h1>Artifacts</h1><div class="seg">${kinds.map((k) => `<button type="button" data-art-kind="${k}" aria-pressed="${S.artKind === k}">${k}</button>`).join('')}</div></header>${grid}</div>${side}</div>`;
}
/* ---------- settings ---------- */
const SET_NAV = [['You', [['general', 'General', 'settings'], ['appearance', 'Appearance', 'palette'], ['notifications', 'Notifications', 'bell'], ['shortcuts', 'Shortcuts', 'keyboard']]], ['Pilots', [['pilots', 'Pilots', 'bot'], ['models', 'Providers', 'model']]], ['Workspace', [['security', 'Security', 'shield'], ['usage', 'Usage', 'usage'], ['devices', 'Devices', 'computer']]]];
const tg = (k, on, label, sub) => `<div class="sr"><span class="sr-l"><b>${label}</b>${sub ? `<i>${sub}</i>` : ''}</span><button type="button" class="tgl" role="switch" aria-checked="${on}" data-set-t="${k}" aria-label="${label}"><i></i></button></div>`;
const sg = (k, val, opts, label, sub) => `<div class="sr"><span class="sr-l"><b>${label}</b>${sub ? `<i>${sub}</i>` : ''}</span><div class="seg">${opts.map(([v, n]) => `<button type="button" data-set-s="${k}" data-v="${v}" aria-pressed="${val === v}">${n}</button>`).join('')}</div></div>`;
function settingsBody() {
  const k = S.set;
  if (k === 'appearance') return `<h1>Appearance</h1>${sg('theme', H.dataset.mode, [['light', 'Light'], ['dark', 'Dark']], 'Theme')}${sg('density', S.density, [['roomy', 'Roomy'], ['compact', 'Compact']], 'Thread rows')}${tg('twoLine', S.twoLine, 'Second line on live threads')}${tg('ov', S.ov, 'Overview beside the chat', 'Environment, context, usage, running, output')}${sg('motion', S.motion, [['system', 'System'], ['full', 'Full'], ['reduced', 'Reduced']], 'Motion')}${tg('stepsOpen', S.steps === 'open', 'Open finished runs')}`;
  if (k === 'general') return `<h1>General</h1><div class="sr"><span class="sr-l"><b>Default model</b></span><button type="button" class="cz-m bd" data-pick="model" data-val="${S.defModel}" data-eff="High" data-def>${S.defModel}<i>High</i></button></div><div class="sr"><span class="sr-l"><b>Default permission</b><i>${PERM_SRC[permSet(S.defModel).k]}</i></span><button type="button" class="cz-p bd" data-pick="perm" data-val="${S.defAcc}" data-model="${S.defModel}" data-def>${ic(permOf(S.defAcc)[3], 15)}<span>${permOf(S.defAcc)[1]}</span></button></div>${sg('runOn', S.runOn || 'mac', [['mac', 'This Mac'], ['mini', 'Mac mini'], ['pc', 'studio-pc'], ['linux', 'linux-01']], 'Start threads on')}${tg('worktree', S.worktree !== false, 'New worktree per thread')}${tg('follow', S.follow, 'Open the tool a thread is using', 'Only while the panel is open')}`;
  if (k === 'notifications') return `<h1>Notifications</h1>${tg('nNeeds', S.nNeeds !== false, 'Needs you')}${tg('nDone', !!S.nDone, 'Finished')}${tg('nFail', S.nFail !== false, 'Failed')}<div class="sr"><span class="sr-l"><b>Warn at</b></span><span class="rng"><input type="range" min="50" max="100" step="5" value="${S.alerts}" data-set-r="alerts" aria-label="Warn at percent"><b class="num" data-alerts>${S.alerts}%</b></span></div>`;
  if (k === 'shortcuts') return `<h1>Shortcuts</h1><table class="mt kb">${[['Search', 'Ctrl K'], ['New thread', 'Ctrl N'], ['Command Center', 'Ctrl 1'], ['Permission', 'Shift Tab'], ['Model', 'Ctrl Shift M'], ['Stop', 'Esc'], ['Send', 'Enter']].map(([a, b]) => `<tr><td>${a}</td><td class="r">${b.split(' ').map((x) => `<kbd class="kbd">${x}</kbd>`).join('')}</td></tr>`).join('')}</table>`;
  if (k === 'pilots') return `<h1>Pilots</h1><p class="set-p">Pilots are their own mode, coming later. Threads and sub-agents use the working marks.</p>${Object.entries(CAST).map(([n, c]) => `<div class="sr">${pf(n, 28)}<span class="sr-l"><b>${n}</b><i>${c.job}</i></span></div>`).join('')}`;
  if (k === 'models') return `<h1>Providers</h1>${PROVIDERS.map((p) => `<div class="sr"><span class="sr-l"><b>${p.n}</b><i>${p.how}</i></span><span class="ok">${ic('check', 13)}Signed in</span></div>`).join('')}`;
  if (k === 'security') return `<h1>Security</h1>${Object.entries(PERMS).map(([pk, list]) => `<h2 class="set-h">${PERM_SRC[pk]}</h2>${list.map(([v, n, d, i]) => `<div class="sr">${ic(i, 18)}<span class="sr-l"><b>${n}</b><i>${d}</i></span></div>`).join('')}`).join('')}${tg('locked', true, 'Full access only in a worktree', 'Always on')}`;
  if (k === 'usage') return `<h1>Usage</h1>${WINDOWS.map((w) => meter(w, { prov: true, lines: true })).join('')}`;
  return `<h1>Devices</h1>${Object.entries(MACHINES).map(([k2, m]) => `<div class="sr">${ic(m.icon, 18)}<span class="sr-l"><b>${m.n}</b><i>${m.os}, ${m.link}</i></span>${m.slots ? `<span class="stp"><button type="button" class="ib xs" data-slots="${k2}:-1" aria-label="Fewer slots">${ic('minus', 13)}</button><b class="num">${m.slots}</b><button type="button" class="ib xs" data-slots="${k2}:1" aria-label="More slots">${ic('plus', 13)}</button></span>` : '<span class="c-m">Offline</span>'}</div>`).join('')}<button type="button" class="btn sm" data-toast="Shows a code to type on the other computer">${ic('plus', 14)}Link a computer</button>`;
}
const settingsPage = () => `<div class="set"><nav class="set-n scroll">${SET_NAV.map(([g, xs]) => `<div class="set-g">${g}</div>${xs.map(([k, n, i]) => `<button type="button" data-set="${k}" aria-current="${S.set === k}">${ic(i, 16)}${n}</button>`).join('')}`).join('')}</nav><div class="set-b scroll"><div class="set-w">${settingsBody()}</div></div></div>`;
/* ---------- the title bar: where you are; one button for tools ---------- */
function titlebar(app) {
  const v = app.dataset.view; let crumb;
  if (v === 'agent') { const t = byId(app.dataset.cur); crumb = `<span class="tb-p">${PROJ[t.repo].n}</span><span class="tb-s">/</span><b class="tb-n" data-rename="${t.id}" title="Double-click to rename">${esc(t.t)}</b>`; }
  else if (v === 'chat') { const [k, id] = app.dataset.chat.split(':'); crumb = k === 'act' ? `${ic('activity', 16)}<b class="tb-n">Activity</b>` : k === 'chan' ? `${ic('hash', 16)}<b class="tb-n">${id}</b>` : `${face(id, 18)}<b class="tb-n">${nameOf(id)}</b>`; }
  else crumb = `<b class="tb-n">${{ cc: 'Command Center', artifacts: 'Artifacts', settings: 'Settings' }[v] || 'New thread'}</b>`;
  const share = S.team && (v === 'agent' || v === 'chat') ? `<span class="faces">${['maya', 'jonas'].map((k) => person(k, 20)).join('')}</span>` : '';
  const tools = v === 'agent' ? `<button type="button" class="ib sm" data-tools title="Tools" aria-label="Tools" aria-pressed="${app.dataset.panelOn === 'on'}">${ic('sidebarr', 18)}</button>` : v === 'chat' ? `<button type="button" class="ib sm" data-panel-toggle aria-label="Details" title="Details">${ic('sidebarr', 18)}</button>` : '';
  return `<button type="button" class="ib sm" data-list-toggle aria-label="Toggle the list" title="Toggle the list">${ic('sidebar', 18)}</button><div class="tb-c">${crumb}</div><span class="sp"></span>${share}${v === 'agent' ? `<button type="button" class="ib sm" data-row-menu="${app.dataset.cur}" aria-label="More">${ic('more', 18)}</button>` : ''}${tools}`;
}
function app(o = {}) {
  const cur = o.cur || 't1';
  return `<div class="app" data-app="n" data-view="agent" data-cur="${cur}" data-chat="chan:launch" data-panel-on="off" data-full="off" data-list="on" data-team="on" data-density="${S.density}">
    <nav class="rail" data-rail-el aria-label="Spaces">${rail('agent')}</nav>
    <aside class="list" data-list-el>${list({ cur, chat: 'chan:launch' })}</aside>
    <section class="main"><header class="tb" data-tb></header><div class="mn" data-mn>${agent(cur)}</div></section>
    <aside class="pn" data-pnl data-kind="agent" data-tool=""></aside>
    <i class="rz rz-l" data-rz="list" role="separator" aria-orientation="vertical" aria-label="Resize the list" tabindex="0"></i><i class="rz rz-p" data-rz="panel" role="separator" aria-orientation="vertical" aria-label="Resize the panel" tabindex="0"></i>
    <div class="cmdk" data-cmdk-layer hidden></div></div>`;
}
function cmdk(q = '') {
  const ql = q.toLowerCase(); const m = (s) => !ql || s.toLowerCase().includes(ql);
  let j = 0; const item = (i, tx, sub, a) => `<button type="button" class="ck-i" data-ck="${a}" ${j++ === 0 ? 'data-first' : ''}>${i}<span>${tx}</span><i>${sub}</i></button>`;
  const g = (n, xs) => (xs.length ? `<div class="ck-g">${n}</div>${xs.join('')}` : '');
  const body = g('Threads', THREADS.filter((t) => m(t.t)).slice(0, 6).map((t) => item(lead(t), esc(t.t), PROJ[t.repo].n, 'thread:' + t.id)))
    + g('Workspace', CHANNELS.filter((c) => m(c.n)).map((c) => item(ic('hash', 16), c.n, '', 'chat:chan:' + c.id)))
    + g('Artifacts', Object.entries(ARTS).filter(([, a]) => m(a.n) || m(a.kind)).map(([k, a]) => item(ic(KIND_IC[a.kind], 16), a.n, a.kind, 'art:' + k)))
    + g('Go to', [['Command Center', 'cc', 'view:cc'], ['Usage', 'usage', 'cc:usage'], ['Artifacts', 'artifact', 'view:artifacts'], ['Settings', 'settings', 'view:settings'], ['New thread', 'new', 'go:new'], ['Light and dark', 'sun', 'go:mode']].filter((x) => m(x[0])).map(([n, i, a]) => item(ic(i, 16), n, '', a)));
  return `<div class="ck" role="dialog" aria-label="Search"><div class="ck-s">${ic('search', 18)}<input type="text" data-ck-q value="${esc(q)}" placeholder="Search" aria-label="Search"></div><div class="ck-l scroll">${body || '<p class="empty-q">No match. Enter starts a thread with this.</p>'}</div></div>`;
}
const pin = (id) => (PINNED.has(id) ? PINNED.delete(id) : PINNED.add(id));
return { czm, effBars, face, S, PINNED, UNREAD, ARCH, pin, live, projTile, app, rail, list, agent, chat, panel, cc, artifactsPage, settingsPage, titlebar, cmdk, composer, planCard, runBar, tabsOf, toolOf, TOOLS, PERMS, permOf, permSet, PERM_SRC, ART_SRC, meter, needsList, overview, lead };
})();
