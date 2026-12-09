/* ---------- boot, round nine: pages, mode, every interaction ---------- */
(() => {
  const M = $('#x-main');
  const PAGES = [['study', 'Study'], ['app', 'App'], ['kit', 'Kit']];
  const S = NB.S;
  const TITLE = 'Nova v2, round nine';
  /* the panel's tools were renamed: the old act names map onto them */
  const ACT = { tasks: 'changes', agents: 'changes', details: '', overview: '', artifacts: 'preview' };
  THREADS.forEach((t) => { t.act = ACT[t.act] || t.act; });
  let toastT;
  const toast = (t) => { const el = $('#x-toast'); el.textContent = t; el.classList.add('on'); clearTimeout(toastT); toastT = setTimeout(() => el.classList.remove('on'), 2400); };
  $('#x-id-tile').innerHTML = pf('Nova', 22);
  $('#x-pages').innerHTML = PAGES.map(([p, n]) => `<button type="button" data-p="${p}">${n}</button>`).join('');
  const modeIcon = () => { $('#x-mode').innerHTML = ic(isDark() ? 'sun' : 'moon', 18); $('#x-mode').title = isDark() ? 'Switch to light' : 'Switch to dark'; };
  const appEl = () => $('[data-app=n]');
  const room = (app) => (app.dataset.view === 'chat' ? app.dataset.chat : app.dataset.cur);
  const reduced = () => H.dataset.motion === 'reduced' || (H.dataset.motion !== 'full' && matchMedia('(prefers-reduced-motion: reduce)').matches);
  function syncTitle() { const n = THREADS.filter((t) => t.s === 'needs').length; document.title = (n ? `(${n}) ` : '') + TITLE; }
  function render() {
    const p = H.dataset.page;
    M.innerHTML = p === 'app' ? NB.app() : p === 'kit' ? kitPage() : studyPage();
    $$('#x-pages button').forEach((b) => b.setAttribute('aria-pressed', String(b.dataset.p === p)));
    history.replaceState(null, '', `#${p}/${H.dataset.mode}`);
    const app = appEl(); if (app) { titleDraw(app); panelSet(app, 'agent', ''); scrollEnd(app); }
    paintPilots(document); syncTitle(); modeIcon(); scrollTo(0, 0);
  }
  const go = (p) => { H.dataset.page = p; render(); };

  /* ---------- the parts of the window ---------- */
  function titleDraw(app) { const tb = $('[data-tb]', app); tb.innerHTML = NB.titlebar(app); paintPilots(tb); }
  function railDraw(app) { const r = $('[data-rail-el]', app); r.innerHTML = NB.rail(app.dataset.view); paintPilots(r); }
  function listDraw(app) {
    const l = $('[data-list-el]', app); const sc = $('.ll', l); const top = sc ? sc.scrollTop : 0;
    l.innerHTML = NB.list({ cur: app.dataset.view === 'agent' ? app.dataset.cur : '', chat: app.dataset.view === 'chat' ? app.dataset.chat : '' });
    paintPilots(l); $('.ll', l).scrollTop = top; railDraw(app); syncTitle();
  }
  function panelSet(app, kind, tool, sub) {
    const pn = $('[data-pnl]', app); pn.dataset.kind = kind; pn.dataset.tool = tool; pn.dataset.sub = sub || '';
    if (kind === 'agent' && !tool) { app.dataset.panelOn = 'off'; pn.innerHTML = ''; titleSync(app); return; }
    titleSync(app);
    pn.innerHTML = NB.panel(kind, tool, app.dataset.cur, sub, room(app)); paintPilots(pn);
    if (app.dataset.full === 'on') $$('[data-expand]', pn).forEach((x) => { x.innerHTML = ic('collapse', 15); });
  }
  const titleSync = (app) => { const b = $('[data-tools]', app); if (b) b.setAttribute('aria-pressed', String(app.dataset.panelOn === 'on')); };
  const panelRedraw = (app) => { const pn = $('[data-pnl]', app); panelSet(app, pn.dataset.kind, pn.dataset.tool, pn.dataset.sub || undefined); };
  const scrollEnd = (app) => { const c = $('[data-mn] [data-col]', app); if (c && app.dataset.view === 'agent') c.scrollTop = c.scrollHeight; };
  function mainSet(app, html) { const mn = $('[data-mn]', app); mn.innerHTML = html; paintPilots(mn); scrollEnd(app); }
  /* the panel is only for tools: a thread reopens on the tool you left open; with Follow on (Settings) and the panel open, on the tool it is using */
  function startTool(app, t) {
    if (app.dataset.panelOn !== 'on') return '';
    const tabs = NB.tabsOf(t.id);
    if (S.follow && t.s === 'working' && NB.toolOf(t.act)) { if (!tabs.includes(t.act)) tabs.push(t.act); return t.act; }
    return tabs[tabs.length - 1] || '';
  }
  function openThread(app, id, tab) {
    app.dataset.view = 'agent'; app.dataset.cur = id; app.dataset.full = 'off'; S.tab = tab || 'main'; S.rb = false; S.hl = null; NB.UNREAD.delete(id);
    if (S.rail !== 'code') S.rail = 'code';
    mainSet(app, NB.agent(id));
    panelSet(app, 'agent', startTool(app, byId(id)));
    listDraw(app); titleDraw(app);
  }
  function openChat(app, key) {
    app.dataset.view = 'chat'; app.dataset.chat = key; app.dataset.full = 'off';
    S.rail = 'work';
    mainSet(app, NB.chat(key));
    const open = S.open[key]; panelSet(app, 'chat', open && open.length ? 'preview' : 'about', open && open.length ? open[open.length - 1] : undefined);
    listDraw(app); titleDraw(app);
  }
  function newAgent(app, repo = 'nova') {
    app.dataset.view = 'new'; app.dataset.full = 'off';
    const where = MACHINES[S.runOn || 'mac'];
    mainSet(app, `<div class="col scroll"><div class="na">${pf('Nova', 44)}<h1>What should we build?</h1><p class="na-e"><button type="button" class="chip" data-toast="Pick a project">${NB.projTile(repo, 14)}${PROJ[repo].n}</button><button type="button" class="chip" data-set-jump="general">${ic(where.icon, 14)}${where.n}</button><button type="button" class="chip" data-set-jump="general">${ic('branch', 14)}New worktree</button></p>${NB.composer({ model: S.defModel, eff: 'High', acc: S.defAcc, ph: 'Describe the change. Shift Tab changes the permission' })}<div class="qa">${['Plan the phase 2 mesh', 'Fix the failing rust-windows check', 'Review PR 351'].map((s) => `<button type="button" class="chip" data-fill="${s}">${s}</button>`).join('')}</div></div></div>`);
    listDraw(app); titleDraw(app); $('[data-mn] textarea', app).focus();
  }
  function setView(app, v) {
    if (v === 'agent') return openThread(app, app.dataset.cur);
    app.dataset.view = v; app.dataset.full = 'off';
    mainSet(app, v === 'cc' ? NB.cc() : v === 'settings' ? NB.settingsPage() : NB.artifactsPage());
    railDraw(app); titleDraw(app);
  }
  function refreshAll(app) {
    listDraw(app); titleDraw(app);
    if (app.dataset.view === 'cc') ccDraw(app);
    if (app.dataset.view === 'agent') ovDraw(app);
  }
  function ovDraw(app) { const ov = $('[data-mn] .ov', app); if (ov && app.dataset.view === 'agent') { ov.outerHTML = NB.overview(app.dataset.cur); paintPilots($('[data-mn]', app)); } }
  function ccDraw(app, keepFocus) {
    const q = keepFocus && document.activeElement && document.activeElement.matches('[data-cc-q]'); const pos = q ? document.activeElement.selectionStart : 0;
    const sc = $('[data-mn] .col', app); const top = sc ? sc.scrollTop : 0;
    mainSet(app, NB.cc()); const sc2 = $('[data-mn] .col', app); if (sc2) sc2.scrollTop = top;
    if (q) { const i = $('[data-cc-q]', app); i.focus(); i.setSelectionRange(pos, pos); }
  }
  function decide(id, ok) {
    const t = byId(id); if (t.s !== 'needs') return;
    t.s = 'working'; t.now = ok ? (id === 't3' ? ['edit', 'Drawing the last 3 icons'] : ['run', 'Pushing v2/stage-tabs']) : ['think', 'Carrying on without it'];
    t.act = ok && id === 't2' ? 'terminal' : t.act;
    $$(`[data-ask="${id}"]`).forEach((box) => { box.classList.add('is-done'); const w = $('[data-ask-w]', box); if (w) w.textContent = ok ? `Approved: ${t.ask.t}` : `Declined: ${t.ask.t}`; });
    const app = appEl(); if (app) refreshAll(app);
    syncTitle(); toast(ok ? `Approved. ${t.p} carries on.` : `Declined. ${t.p} was told.`);
  }
  /* ---------- links: every step, file, plan step and output opens where it happened ---------- */
  function openTab(app, k, sub) {
    if (app.dataset.view !== 'agent') openThread(app, app.dataset.cur);
    const tabs = NB.tabsOf(app.dataset.cur); if (!tabs.includes(k)) tabs.push(k);
    app.dataset.panelOn = 'on'; panelSet(app, 'agent', k, sub);
  }
  const flash = (el) => { if (!el) return; el.scrollIntoView({ block: 'nearest', behavior: reduced() ? 'auto' : 'smooth' }); el.classList.remove('is-hl'); void el.offsetWidth; el.classList.add('is-hl'); };
  function goTo(app, g) {
    const [k, ...r] = g.split(':'); const v = r.join(':');
    const t = byId(app.dataset.cur);
    /* a sub-agent opens in place, in the chat; the overview's "more" lands on the list of them */
    if (k === 'agent') { if (!t.subs) return; S.dgOpen.add(v); mainSet(app, NB.agent(t.id)); const i = $(`[data-dg="${v}"]`, app); return flash(i && i.closest('.dg-i')); }
    if (k === 'agents') return flash($('[data-mn] .dg', app));
    if (k === 'preview' && v) return artOpen(app, v);
    if (k === 'plan') { S.hl = v === '' ? null : +v; openTab(app, 'plan'); return flash($(`.pe [data-i="${v}"]`, app)); }
    if (k === 'changes') { if (v) { const i = FILES.findIndex((f) => f[0] === v || f[0].endsWith('/' + v.split('/').pop())); if (i >= 0) S.chFile = i; } openTab(app, 'changes'); if (v) flash($('[data-pnl] .cf.is-open', app)); return; }
    if (k === 'files') return openTab(app, 'files', v || undefined);
    openTab(app, k);
  }
  /* artifacts: open the exact ArtifactId as a Preview tab beside its room */
  function artOpen(app, k) {
    if (['cc', 'artifacts', 'new', 'settings'].includes(app.dataset.view)) openThread(app, app.dataset.cur);
    const r = room(app); const list = S.open[r] || (S.open[r] = []);
    if (!list.includes(k)) list.push(k);
    app.dataset.panelOn = 'on'; S.artMode = 'view';
    if (app.dataset.view === 'chat') return panelSet(app, 'chat', 'preview', k);
    const tabs = NB.tabsOf(app.dataset.cur); if (!tabs.includes('preview')) tabs.push('preview');
    panelSet(app, 'agent', 'preview', k);
  }
  function artClose(app, k) {
    const r = room(app); const list = (S.open[r] || []).filter((x) => x !== k); S.open[r] = list;
    const kind = app.dataset.view === 'chat' ? 'chat' : 'agent';
    panelSet(app, kind, list.length || kind === 'agent' ? 'preview' : 'about', list.length ? list[list.length - 1] : undefined);
  }
  /* a plan step moves Pending, In progress, Done, Cancelled; every view of the plan follows */
  function planSync(app, pid) {
    $$(`[data-plan="${pid}"]`, app).forEach((el) => { el.outerHTML = NB.planCard(pid, { open: el.classList.contains('is-open'), ready: !!$('.plan-f', el) }); });
    const rb = $('.rb', app); if (rb && app.dataset.view === 'agent') rb.outerHTML = NB.runBar(byId(app.dataset.cur)) || '<span hidden></span>';
    const pn = $('[data-pnl]', app); if (pn.dataset.tool === 'plan') panelRedraw(app);
    paintPilots(app);
  }
  function stepCycle(app, pid, i) { const s = PLANS[pid].steps[i]; s[1] = (s[1] + 1) % 4; planSync(app, pid); }
  /* ---------- the composer ---------- */
  function grow(ta) { ta.style.height = 'auto'; ta.style.height = Math.min(ta.scrollHeight, 208) + 'px'; }
  function goBtn(c) {
    const b = $('.cz-go', c); if (!b || b.dataset.stop === undefined) return;
    const typed = !!$('textarea', c).value.trim();
    b.classList.toggle('is-stop', !typed); b.innerHTML = typed ? ic('send', 17) : ic('stop', 13);
    b.title = typed ? 'Queue it. It is read when the current step ends' : 'Stop the run (Esc)'; b.setAttribute('aria-label', typed ? 'Queue' : 'Stop');
  }
  function send(el) {
    const c = el.closest('[data-cmp]'); const ta = $('textarea', c); const v = ta.value.trim();
    const app = appEl(); const t = app && app.dataset.view === 'agent' ? byId(app.dataset.cur) : null;
    if (!v) { if (t && t.s === 'working' && el.dataset.stop !== undefined) return interrupt(app, t); ta.focus(); return; }
    if (app && app.dataset.view === 'new') { toast(`Started on ${MACHINES[S.runOn || 'mac'].n} with ${S.defModel}, ${NB.permOf(S.defAcc)[1].toLowerCase()}.`); ta.value = ''; return openThread(app, 't7'); }
    const flow = $('.flow', c.closest('[data-mn]'));
    if (t && t.s === 'working') {
      (S.queued[t.id] || (S.queued[t.id] = [])).push(v);
      flow.insertAdjacentHTML('beforeend', `<div class="m-you is-ghost"><div class="bub">${esc(v)}</div><span class="gh">Queued<button type="button" class="lnk" data-steer="${t.id}">Steer now</button></span></div>`);
      toast(`Queued. ${t.p} reads it when this step ends.`);
    } else { flow.insertAdjacentHTML('beforeend', `<div class="m-you"><div class="bub">${esc(v)}</div></div>`); toast('Sent'); }
    const sc = flow.closest('.scroll'); if (sc) sc.scrollTop = sc.scrollHeight;
    ta.value = ''; grow(ta); goBtn(c);
  }
  function interrupt(app, t) {
    t._now = t.now; t.s = 'paused'; t.now = ['wait', 'Interrupted, waiting for you'];
    mainSet(app, NB.agent(t.id)); listDraw(app); titleDraw(app); toast(`Interrupted. ${t.p} waits for what to do next.`);
  }
  /* ---------- menus ---------- */
  const check = (on) => (on ? ic('check', 16) : '');
  const mrow = (attr, val, cur, icon, n, d) => `<button type="button" class="menu-r" ${attr}="${esc(val)}" aria-pressed="${val === cur}">${icon}<span><b>${n}</b>${d ? `<i>${d}</i>` : ''}</span>${check(val === cur)}</button>`;
  /* the model picker: providers on the left with how each is paid for; models with what they are good at; effort; default */
  let MM = null;
  function modelMenu(btn) {
    const v = btn.dataset.val; MM = { prov: MM && MM.anchor === btn ? MM.prov : provOf(v).k, eff: btn.dataset.eff, q: '', anchor: btn };
    openMenu(modelHtml(), btn, 'mm'); const q = $('[data-mm-q]', MENU); if (q) q.focus();
  }
  /* the model picker: one list grouped by provider, each model with what it is for; effort as a track; default at the foot */
  function modelHtml() {
    const v = MM.anchor.dataset.val; const q = MM.q.toLowerCase();
    const win = (pv) => { const w = WINDOWS.filter((x) => x.prov === pv.n)[0]; if (!w) return ''; const p = pace(w); return `<span class="mp-w" data-tip="${w.label}: ${w.used}% used. ${p.line}"><span class="ob is-${p.k}"><i style="width:${w.used}%"></i></span>${w.used}%</span>`; };
    const groups = PROVIDERS.map((x) => [x, x.models.filter((m) => !q || (m[0] + m[1] + x.n).toLowerCase().includes(q))]).filter((g) => g[1].length);
    const list = groups.map(([x, ms]) => `<div class="mp-g"><b>${x.n}</b><i>${x.how}</i>${win(x)}</div>${ms.map(([n, d, ctx]) => `<button type="button" class="mm-r" data-pick-model="${n}" aria-pressed="${n === v}"><span class="mp-n">${n}</span><span class="mp-d">${d}</span><span class="mp-c">${ctx}</span>${n === v ? ic('check', 15) : '<span class="mp-k"></span>'}</button>`).join('')}`).join('') || '<p class="mm-e">No model matches.</p>';
    const effs = provOf(v).eff; const j = Math.max(0, effs.indexOf(MM.eff));
    const isDef = S.defModel === v;
    return `<div class="mp-s">${ic('search', 15)}<input type="text" data-mm-q value="${esc(MM.q)}" placeholder="Search models" aria-label="Search models"><kbd class="kbd">Ctrl Shift M</kbd></div><div class="mp-l scroll">${list}</div><div class="mp-e"><span class="mp-el">Effort</span><span class="mp-t" style="--n:${effs.length};--j:${j}">${effs.map((x, i) => `<button type="button" data-pick-eff="${x}" aria-pressed="${x === MM.eff}" aria-label="${x} effort" class="${i <= j ? 'on' : ''}"><i></i></button>`).join('')}</span><span class="mp-ev">${MM.eff}</span></div><div class="mp-f">${MM.anchor.dataset.def !== undefined ? '<span>For new threads</span>' : `<button type="button" class="lnk" data-pick-def ${isDef ? 'disabled' : ''}>${isDef ? 'Your default for new threads' : 'Make it the default'}</button>`}<span class="sp"></span><span>Arrows pick, left and right set effort</span></div>`;
  }
  const mmDraw = () => { const q = document.activeElement && document.activeElement.matches('[data-mm-q]'); MENU.innerHTML = modelHtml(); if (q) { const i = $('[data-mm-q]', MENU); i.focus(); i.setSelectionRange(i.value.length, i.value.length); } };
  function applyModel(n) {
    const b = MM.anchor; const p = provOf(n); if (!p.eff.includes(MM.eff)) MM.eff = p.eff.includes('High') ? 'High' : p.eff[p.eff.length - 1];
    b.dataset.val = n; b.dataset.eff = MM.eff; b.innerHTML = NB.czm(n, MM.eff); b.dataset.tip = `${n}, ${MM.eff.toLowerCase()} effort. Ctrl Shift M`;
    const app = appEl();
    /* a new provider brings its own permission modes: keep the mode if it has one by that name, else its first */
    const g = b.closest('.cz-g'); const pb = g ? $('.cz-p', g) : b.dataset.def !== undefined && app ? $('[data-pick=perm][data-def]', app) : null;
    if (pb) { pb.dataset.model = n; const has = NB.permSet(n).list.some((x) => x[0] === pb.dataset.val); setPerm(pb, has ? pb.dataset.val : NB.permSet(n).list[0][0], true); }
    if (b.dataset.def !== undefined) S.defModel = n;
    else if (app && app.dataset.view === 'agent') { const t = byId(app.dataset.cur); t.model = n; t.eff = MM.eff; ovDraw(app); }
  }
  function permMenu(btn) {
    const v = btn.dataset.val; const ps = NB.permSet(btn.dataset.model);
    openMenu(`<div class="menu-h">${NB.PERM_SRC[ps.k]}</div>${ps.list.map(([k, n, d, i], j) => `<button type="button" class="menu-r pm-r ${k === 'full' ? 'is-full' : ''}" data-pick-perm="${k}" aria-pressed="${k === v}">${ic(i, 16)}<span><b>${n}</b><i>${d}</i></span>${k === v ? ic('check', 16) : `<kbd class="kbd">${j + 1}</kbd>`}</button>`).join('')}`, btn, 'pm');
  }
  function applyPerm(k) {
    const b = MENU ? MENU.anchor : null; if (b) setPerm(b, k); closeMenu();
  }
  function setPerm(b, k, quiet) {
    const p = NB.permOf(k, b.dataset.model); b.dataset.val = p[0]; b.innerHTML = `${ic(p[3], 15)}<span>${p[1]}</span>`; b.classList.toggle('is-full', p[0] === 'full'); b.dataset.tip = `${p[1]}: ${p[2]}. Shift Tab to change`;
    const app = appEl(); const cz = b.closest('.cz'); if (cz) cz.dataset.perm = p[0];
    if (b.dataset.def !== undefined) { S.defAcc = p[0]; return quiet ? null : toast(`New threads start with ${p[1].toLowerCase()}`); }
    if (quiet) { if (app && app.dataset.view === 'agent') byId(app.dataset.cur).acc = p[0]; return null; }
    if (app && app.dataset.view === 'agent') byId(app.dataset.cur).acc = k;
    toast(k === 'plan' ? 'Plan. It reads and plans, then waits for Build it' : k === 'full' ? `${p[1]}, in its worktree only` : p[1]);
  }
  function whereMenu(btn, ids) {
    const app = appEl(); const one = !ids; const t = one ? byId(app.dataset.cur) : null; const cur = one ? t.m : '';
    openMenu(`<div class="menu-h">${one ? 'Run on' : `Run ${ids.length} agents on`}</div>${Object.entries(MACHINES).map(([k, m]) => { const used = THREADS.filter((x) => x.m === k && x.s === 'working').length; const d = !m.slots ? 'Offline' : `${Math.min(used, m.slots)} of ${m.slots} slots busy${used >= m.slots ? ', it queues' : ''}, ${m.link}`; return `<button type="button" class="menu-r" data-pick-where="${k}" ${m.slots ? '' : 'disabled'} aria-pressed="${k === cur}">${ic(m.icon, 16)}<span><b>${m.n}</b><i>${d}</i></span>${check(k === cur)}</button>`; }).join('')}<div class="menu-sep"></div>${one ? `<div class="menu-r is-static">${ic('branch', 16)}<span><b>${t.b}</b><i>Its worktree moves with it, from the last checkpoint</i></span></div>` : ''}<button type="button" class="menu-r" data-toast="Shows a code to type on the other computer">${ic('plus', 16)}<span><b>Link a computer</b></span></button>`, btn);
    MENU.ids = ids;
  }
  function moveTo(ids, k) {
    const m = MACHINES[k]; let queued = 0;
    ids.forEach((id) => { const t = byId(id); if (t.m === k) return; t.m = k; if (t.s === 'working') { const used = THREADS.filter((x) => x.m === k && x.s === 'working' && x !== t).length; if (used >= m.slots) { t.s = 'queued'; t.q = ++queued; } } });
    const app = appEl(); if (app.dataset.view === 'agent') { mainSet(app, NB.agent(app.dataset.cur)); panelRedraw(app); }
    refreshAll(app);
    toast(ids.length === 1 ? `Moved to ${m.n}. ${queued ? 'Its slots are full, so it queues.' : 'It picks up from its last checkpoint.'}` : `${ids.length} agents moved to ${m.n}${queued ? `, ${queued} queued` : ''}`);
  }
  function pick(btn) {
    const k = btn.dataset.pick;
    if (k === 'model') return modelMenu(btn);
    if (k === 'perm') return permMenu(btn);
    if (k === 'where') return whereMenu(btn);
    if (k === 'bulkmove') return whereMenu(btn, [...S.ccSel]);
    if (k === 'view') return openMenu(`<div class="menu-h">Show</div>${[['active', 'Pinned, Active, Settled'], ['project', 'By project']].map(([id, n]) => mrow('data-pick-by', id, S.by, '', n, '')).join('')}<div class="menu-sep"></div>${mrow('data-pick-settled', 'all', S.showSettled ? 'all' : '', ic('history', 16), 'Open settled', '')}${mrow('data-pick-two', 'two', S.twoLine ? 'two' : '', ic('layers', 16), 'Second line', '')}`, btn);
    if (k === 'chscope') return openMenu(`<div class="menu-h">Show changes</div>${[['Uncommitted', 'Not yet in a commit'], ['Staged', 'In the next commit'], ['Latest turn', 'What the last run changed'], ['Branch', 'Everything since main']].map(([n, dd]) => mrow('data-pick-scope', n, S.chScope || 'Uncommitted', '', n, dd)).join('')}`, btn);
    if (k === 'invite') return openMenu(`<div class="menu-h">People</div>${['maya', 'priya', 'jonas'].map((p) => `<button type="button" class="menu-r" data-invite="${PEOPLE[p].n}">${person(p, 20)}<span><b>${PEOPLE[p].n}</b></span></button>`).join('')}<div class="menu-h">Pilots</div>${['Shipper', 'Scout', 'Maker', 'Reviewer'].map((p) => `<button type="button" class="menu-r" data-invite="${p}">${pf(p, 20)}<span><b>${p}</b><i>${CAST[p].job}</i></span></button>`).join('')}`, btn);
  }
  /* tools open as a floating palette in the middle of the window; the ones in use and the ones the agent is using now are marked */
  const TOOL_HINT = { preview: 'Pages and artifacts', changes: 'Files changed', files: 'Browse the worktree', terminal: 'Commands it ran', browser: 'Localhost and the web', plan: 'Steps, editable', side: 'Ask without steering', traces: 'Every span of the run' };
  function toolsPalette() {
    const app = appEl(); const t = byId(app.dataset.cur); const open = NB.tabsOf(t.id);
    let l = $('[data-tp]', app); if (l) l.remove();
    l = document.createElement('div'); l.className = 'tp'; l.dataset.tp = '';
    l.innerHTML = `<div class="tp-c" role="dialog" aria-label="Tools"><div class="tp-h"><b>Tools</b><span>${t.s === 'working' ? 'Glowing ones are in use right now' : ''}</span></div><div class="tp-g">${NB.TOOLS.map(([k, n, i]) => { const live = t.s === 'working' && t.act === k; return `<button type="button" class="tp-t ${live ? 'is-live' : ''} ${open.includes(k) ? 'is-open' : ''}" data-add="${k}">${ic(i, 20)}<b>${n}</b><i>${live ? 'In use now' : TOOL_HINT[k]}</i></button>`; }).join('')}</div></div>`;
    app.appendChild(l); paintPilots(l); const f = $('.tp-t', l); if (f) f.focus({ preventScroll: true });
  }
  const tpClose = () => { const l = $('[data-tp]', appEl()); if (l) l.remove(); };
  const addTabMenu = () => toolsPalette();
  function wsMenu(btn) { openMenu(`<div class="menu-h">Workspace</div>${mrow('data-pick-ws', 'team', S.team ? 'team' : 'solo', '<span class="rl-ws mini">A</span>', 'Acme', '4 people, 9 Pilots')}${mrow('data-pick-ws', 'solo', S.team ? 'team' : 'solo', '<span class="rl-ws mini">Y</span>', 'Personal', 'Just you and your Pilots')}`, btn); }
  /* the row menu, as shell/sidebar.rs has it */
  function rowMenuHtml(id) {
    const t = byId(id); const lv = NB.live(t);
    const r = (a, i, n, cls = '') => `<button type="button" class="menu-r ${cls}" data-act="${a}" data-id="${id}">${ic(i, 16)}<span><b>${n}</b></span></button>`;
    return `${r('rename', 'write', 'Rename')}${r('pin', 'pin', NB.PINNED.has(id) ? 'Unpin' : 'Pin')}${r('unread', 'eye', NB.UNREAD.has(id) ? 'Mark as read' : 'Mark as unread')}${r('fork', 'fork', 'Fork')}<div class="menu-sep"></div>${t.s === 'working' ? r('pause', 'pause', 'Pause') : t.s === 'paused' ? r('resume', 'play', 'Resume') : ''}${lv && t.s !== 'needs' ? r('stop', 'stop', 'Stop') : ''}${r('move', 'move', 'Run on another computer')}${r('project', 'folder', 'Move to project')}<div class="menu-sep"></div>${r('copyid', 'copy', 'Copy thread ID')}${r('copypath', 'copy', 'Copy folder path')}<div class="menu-sep"></div>${lv ? r('settle', 'check', 'Settle') : r('restore', 'undo', 'Restore')}${r('delete', 'trash', 'Delete', 'is-del')}`;
  }
  const rowMenuAt = (id, x, y) => menuAt(rowMenuHtml(id), x, y);
  function menuAt(html, x, y) {
    closeMenu(); const m = document.createElement('div'); m.className = 'menu'; m.innerHTML = html;
    document.body.appendChild(m); m.style.left = Math.min(x, innerWidth - m.offsetWidth - 12) + 'px'; m.style.top = Math.min(y, innerHeight - m.offsetHeight - 12) + scrollY + 'px'; MENU = m;
  }
  function act(a, id) {
    const app = appEl(); const t = byId(id);
    if (a === 'pin') { NB.pin(id); toast(NB.PINNED.has(id) ? 'Pinned' : 'Unpinned'); }
    if (a === 'unread') { NB.UNREAD.has(id) ? NB.UNREAD.delete(id) : NB.UNREAD.add(id); toast(NB.UNREAD.has(id) ? 'Marked as unread' : 'Marked as read'); }
    if (a === 'settle') { t._s = t.s; t.s = 'settled'; t.ago = 'now'; toast(`Settled. ${t.t}`); }
    if (a === 'restore') { t.s = 'paused'; t.now = ['wait', 'Restored, waiting for a message']; toast('Restored. Send a message to pick it up'); }
    if (a === 'pause') { t._now = t.now; t.s = 'paused'; t.now = ['wait', 'Paused after its current step']; toast(`Paused. ${t.p} stops after this step`); }
    if (a === 'resume') { t.s = 'working'; t.now = t._now && t._now[0] !== 'wait' ? t._now : ['run', 'Picking up where it stopped']; toast('Resumed'); }
    if (a === 'stop') { t.s = 'settled'; t.ago = 'now'; toast(`Stopped. The worktree ${t.b} is kept`); }
    if (a === 'delete') { NB.ARCH.add(id); toast(`Deleted. ${t.t}`); if (app.dataset.cur === id) return openThread(app, THREADS.find((x) => !NB.ARCH.has(x.id)).id); }
    if (a === 'fork') toast('Forked into a new agent from its last message');
    if (a === 'copyid') toast(`Copied ${id.toUpperCase()}`);
    if (a === 'copypath') toast(`Copied ~/wt/${t.b.split('/').pop()}`);
    if (a === 'project') toast('Pick a project in the next menu');
    if (a === 'move') { if (app.dataset.cur !== id || app.dataset.view !== 'agent') openThread(app, id); return whereMenu($('.ov [data-pick="where"]', app) || $('[data-tb] [data-row-menu]', app)); }
    if (a === 'rename') { const n = prompt('Rename', t.t); if (n && n.trim()) t.t = n.trim(); }
    if (app.dataset.view === 'agent' && app.dataset.cur === id && ['settle', 'restore', 'pause', 'resume', 'stop'].includes(a)) mainSet(app, NB.agent(id));
    refreshAll(app);
  }
  /* ---------- the panel follows what the agent is using: a new tool opens as a tab, never more than one move per step ---------- */
  const ACTSEQ = { t1: ['changes', 'plan'], t12: ['terminal', 'changes', 'plan'], t4: ['terminal', 'files'], t5: ['browser', 'changes'], t6: ['changes', 'files'] };
  setInterval(() => {
    const app = appEl(); if (!app || app.dataset.view !== 'agent' || app.dataset.full === 'on') return;
    const t = byId(app.dataset.cur); const seq = ACTSEQ[t.id]; if (!seq || t.s !== 'working' || app.dataset.panelOn !== 'on') return;
    t.act = seq[(seq.indexOf(t.act) + 1) % seq.length];
    const pn = $('[data-pnl]', app);
    if (S.follow && !MENU && !pn.contains(document.activeElement) && !pn.matches(':hover')) openTab(app, t.act);
    else { $$('.pt-live', pn).forEach((x) => x.remove()); const b = $(`.pt-t[data-tab="${t.act}"]:not([aria-selected=true])`, pn); if (b) b.insertAdjacentHTML('beforeend', '<i class="pt-live"></i>'); }
  }, 9000);
  /* ---------- settings change the study as you use them ---------- */
  function setChange(app, k, v) {
    if (k === 'theme') { H.dataset.mode = v; modeIcon(); paintPilots(document); history.replaceState(null, '', `#${H.dataset.page}/${v}`); }
    else if (k === 'density') { S.density = v; app.dataset.density = v; }
    else if (k === 'motion') { S.motion = v; H.dataset.motion = v; }
    else if (k === 'stepsOpen') S.steps = S.steps === 'open' ? 'closed' : 'open';
    else if (k === 'pausedAll') { S.pausedAll = !S.pausedAll; toast(S.pausedAll ? 'All Pilots paused. Running steps finish first' : 'All Pilots resumed'); }
    else if (k === 'locked') return toast('Always on: full access never touches your checkout');
    else if (v === undefined) S[k] = S[k] === undefined ? false : !S[k];
    else S[k] = v;
    if (k === 'twoLine' || k === 'density') listDraw(app);
    const sc = $('.set-b', app); const top = sc ? sc.scrollTop : 0; mainSet(app, NB.settingsPage()); $('.set-b', app).scrollTop = top;
  }

  /* ---------- clicks ---------- */
  document.addEventListener('click', (e) => {
    const app = appEl();
    if (MENU && !e.target.closest('.menu') && (!e.target.closest('button') || e.target.closest('button') !== MENU.anchor)) closeMenu();
    if (e.target.matches('[data-cmdk-layer]')) { e.target.hidden = true; return; }
    const row = e.target.closest('[data-open-row]');
    if (row && !e.target.closest('button,input')) return openThread(app, row.dataset.openRow);
    const el = e.target.closest('button,[role=button],[data-p]');
    if (!el || el.disabled) return;
    const d = el.dataset;
    if (d.p) return go(d.p);
    if (el.id === 'x-mode') { H.dataset.mode = isDark() ? 'light' : 'dark'; history.replaceState(null, '', `#${H.dataset.page}/${H.dataset.mode}`); paintPilots(document); modeIcon(); if (app && app.dataset.view === 'settings') mainSet(app, NB.settingsPage()); return; }
    if (d.toast) toast(d.toast);
    /* menus */
    if (d.pick) return MENU && MENU.anchor === el ? closeMenu() : pick(el);
    if (d.ws !== undefined) return MENU && MENU.anchor === el ? closeMenu() : wsMenu(el);
    if (d.mmProv) { MM.prov = d.mmProv; MM.q = ''; return mmDraw(); }
    if (d.pickModel) { applyModel(d.pickModel); toast(`${d.pickModel}, ${MM.eff.toLowerCase()} effort`); return closeMenu(); }
    if (d.pickEff) { MM.eff = d.pickEff; const b = MM.anchor; b.dataset.eff = d.pickEff; b.innerHTML = NB.czm(b.dataset.val, d.pickEff); b.dataset.tip = `${b.dataset.val}, ${d.pickEff.toLowerCase()} effort. Ctrl Shift M`; if (b.dataset.def === undefined && app.dataset.view === 'agent') byId(app.dataset.cur).eff = d.pickEff; return mmDraw(); }
    if (d.pickDef !== undefined) { S.defModel = MM.anchor.dataset.val; toast(`${S.defModel} is your default for new agents`); return mmDraw(); }
    if (d.pickPerm) return applyPerm(d.pickPerm);
    if (d.pickWhere) { const ids = MENU.ids || [app.dataset.cur]; closeMenu(); return moveTo(ids, d.pickWhere); }
    if (d.pickScope) { S.chScope = d.pickScope; closeMenu(); return panelRedraw(app); }
    if (d.ctx) { closeMenu(); return ctxDo(app, d.ctx, d.v); }
    if (d.pickBy) { S.by = d.pickBy; closeMenu(); return listDraw(app); }
    if (d.pickSettled) { S.showSettled = !S.showSettled; closeMenu(); return listDraw(app); }
    if (d.pickTwo) { S.twoLine = !S.twoLine; closeMenu(); return listDraw(app); }
    if (d.pickWs) { S.team = d.pickWs === 'team'; app.dataset.team = S.team ? 'on' : 'off'; closeMenu(); listDraw(app); titleDraw(app); return toast(S.team ? 'Acme' : 'Personal'); }
    if (d.invite) { closeMenu(); return toast(`${d.invite} added to the channel`); }
    if (d.add) { closeMenu(); tpClose(); return d.add === 'preview' ? openTab(app, 'preview') : goTo(app, d.add); }
    if (d.rowMenu) { e.stopPropagation(); if (MENU && MENU.anchor === el) return closeMenu(); return openMenu(rowMenuHtml(d.rowMenu), el); }
    if (d.act) { closeMenu(); return act(d.act, d.id); }
    if (d.ck) { $('[data-cmdk-layer]', app).hidden = true; return ckGo(app, d.ck); }
    if (!app) return;
    /* rail and list */
    if (d.rail) { S.rail = d.rail; const v = app.dataset.view; if (d.rail === 'work') return v === 'chat' ? listDraw(app) : openChat(app, app.dataset.chat); return v === 'agent' ? listDraw(app) : openThread(app, app.dataset.cur); }
    if (d.viewGo) { if (d.ccTab) S.ccTab = d.ccTab; return setView(app, d.viewGo); }
    if (d.cmdk !== undefined) return openCk(app);
    if (d.kids) { S.kids.has(d.kids) ? S.kids.delete(d.kids) : S.kids.add(d.kids); e.stopPropagation(); return listDraw(app); }
    if (d.shelf) { S.shelf.has(d.shelf) ? S.shelf.delete(d.shelf) : S.shelf.add(d.shelf); return listDraw(app); }
    if (d.shelfAll) { S.shelfAll.has(d.shelfAll) ? S.shelfAll.delete(d.shelfAll) : S.shelfAll.add(d.shelfAll); return listDraw(app); }
    if (d.openSub) { const [tid, sid] = d.openSub.split(':'); return openThread(app, tid, sid); }
    if (d.openThread) return openThread(app, d.openThread);
    if (d.openChat) return openChat(app, d.openChat);
    if (d.new !== undefined) return newAgent(app);
    if (d.newIn) return newAgent(app, d.newIn);
    if (d.fill) { const ta = $('[data-mn] textarea', app); ta.value = d.fill; ta.focus(); return; }
    /* window */
    if (d.listToggle !== undefined) { app.dataset.list = app.dataset.list === 'on' ? 'off' : 'on'; return; }
    if (d.tools !== undefined) { if ($('[data-tp]', app)) return tpClose(); if (app.dataset.panelOn === 'on') { app.dataset.panelOn = 'off'; app.dataset.full = 'off'; return titleSync(app); } return toolsPalette(); }
    if (d.panelClose !== undefined) { app.dataset.panelOn = 'off'; app.dataset.full = 'off'; return titleSync(app); }
    if (d.panelToggle !== undefined) { app.dataset.panelOn = app.dataset.panelOn === 'on' ? 'off' : 'on'; app.dataset.full = 'off'; return; }
    if (d.expand !== undefined) { app.dataset.full = app.dataset.full === 'on' ? 'off' : 'on'; el.innerHTML = ic(app.dataset.full === 'on' ? 'collapse' : 'expand', 15); return; }
    /* conversation */
    if (d.fold !== undefined) { const f = el.parentNode.querySelector(':scope > .fold'); const open = el.getAttribute('aria-expanded') !== 'true'; el.setAttribute('aria-expanded', String(open)); if (f) f.classList.toggle('is-open', open); return; }
    if (d.planT !== undefined) { const p = el.closest('.plan'); const open = !p.classList.contains('is-open'); p.classList.toggle('is-open', open); $(':scope > .fold', p).classList.toggle('is-open', open); el.setAttribute('aria-expanded', String(open)); return; }
    if (d.go) return goTo(app, d.go);
    if (d.dg) { const i = el.closest('.dg-i'); const open = !i.classList.contains('is-open'); open ? S.dgOpen.add(d.dg) : S.dgOpen.delete(d.dg); i.classList.toggle('is-open', open); $(':scope > .fold', i).classList.toggle('is-open', open); el.setAttribute('aria-expanded', String(open)); return; }
    if (d.ch) { const i = +d.ch; const f = el.closest('.cf'); const open = !f.classList.contains('is-open'); S.chFile = open ? i : -1; $$('.cf', f.parentNode).forEach((x) => { const on = x === f && open; x.classList.toggle('is-open', on); $(':scope > .fold', x).classList.toggle('is-open', on); }); return; }
    if (d.stepSet) { const [pid, i, st] = d.stepSet.split(':'); PLANS[pid].steps[+i][1] = +st; return planSync(app, pid); }
    if (d.stepMv) { const [pid, i, by] = d.stepMv.split(':'); const xs = PLANS[pid].steps; const j = +i + +by; if (j < 0 || j >= xs.length) return; [xs[+i], xs[j]] = [xs[j], xs[+i]]; return planSync(app, pid); }
    if (d.artSel !== undefined) { S.artSel = d.artSel || null; return mainSet(app, NB.artifactsPage()); }
    if (d.step) { const [pid, i] = d.step.split(':'); return stepCycle(app, pid, +i); }
    if (d.stepAdd) { PLANS[d.stepAdd].steps.push(['New step', 0]); planSync(app, d.stepAdd); const ts = $$('.pe-t', app); const last = ts[ts.length - 1]; if (last) { last.focus(); document.getSelection().selectAllChildren(last); } return; }
    if (d.stepDel) { const [pid, i] = d.stepDel.split(':'); PLANS[pid].steps.splice(+i, 1); S.hl = null; planSync(app, pid); return toast('Step removed. The agent hears at its next step'); }
    if (d.rb !== undefined) { S.rb = !S.rb; const rb = $('.rb', app); rb.outerHTML = NB.runBar(byId(app.dataset.cur)); paintPilots(app); return; }
    if (d.decide) return decide(el.closest('[data-ask]').dataset.ask, d.decide !== 'deny');
    if (d.boardOk) return decide(d.boardOk, true);
    if (d.boardNo) return decide(d.boardNo, false);
    if (d.scStop) { SUBS[d.scStop].stopped = true; mainSet(app, NB.agent(app.dataset.cur)); listDraw(app); return toast(`Stopped. Its work stays on ${SUBS[d.scStop].wt}.`); }
    if (d.steer) { const t = byId(d.steer); const q = S.queued[t.id] || []; S.queued[t.id] = []; $$('.m-you.is-ghost', app).forEach((g) => { g.classList.remove('is-ghost'); $('.gh', g).remove(); }); return toast(q.length ? `Steered. ${t.p} stops this step and reads it now.` : 'Nothing queued'); }
    if (d.send !== undefined) return send(el);
    /* panel */
    if (d.tab) { const pn = $('[data-pnl]', app); if (pn.dataset.kind === 'chat') { const open = S.open[room(app)] || []; return panelSet(app, 'chat', d.tab, d.tab === 'preview' ? open[open.length - 1] : undefined); } const keep = d.tab === 'preview' && S.open[room(app)] && S.open[room(app)].length ? S.open[room(app)].slice(-1)[0] : undefined; return panelSet(app, 'agent', d.tab, keep); }
    if (d.tabClose) { const tabs = NB.tabsOf(app.dataset.cur); tabs.splice(tabs.indexOf(d.tabClose), 1); const pn = $('[data-pnl]', app); return panelSet(app, 'agent', pn.dataset.tool === d.tabClose ? (tabs[tabs.length - 1] || '') : pn.dataset.tool, pn.dataset.sub || undefined); }
    if (d.addTab !== undefined) return toolsPalette();
    if (d.artList !== undefined) { const r = room(app); const open = S.open[r] || []; return MENU && MENU.anchor === el ? closeMenu() : openMenu(`<div class="menu-h">Open an artifact</div>${Object.entries(ARTS).map(([k, a]) => `<button type="button" class="menu-r" data-art-open="${k}" aria-pressed="${open.includes(k)}">${ic(KIND_IC[a.kind], 16)}<span><b>${a.n}</b><i>${a.kind}, v${a.v}</i></span>${open.includes(k) ? ic('check', 16) : ''}</button>`).join('')}`, el); }
    if (d.route) { const ta = $('[data-mn] textarea', app); if (ta) { ta.value = (ta.value.replace(/^@\w+ /, '')); ta.value = `@${d.route} ${ta.value}`; ta.focus(); grow(ta); goBtn(ta.closest('[data-cmp]')); } return; }
    if (d.jump !== undefined) { const c = $('[data-mn] [data-col]', app); if (c) c.scrollTo({ top: c.scrollHeight, behavior: reduced() ? 'auto' : 'smooth' }); return; }
    if (d.artOpen) { closeMenu(); return artOpen(app, d.artOpen); }
    if (d.artClose) return artClose(app, d.artClose);
    if (d.artMode) { S.artMode = d.artMode; return panelRedraw(app); }
    if (d.rxB) { const r = el.closest('.rx'); $$('[data-rx-b]', r).forEach((x) => x.setAttribute('aria-pressed', String(x === el))); $$('.rx-p', r).forEach((p) => { p.textContent = '$' + p.dataset[d.rxB]; }); return; }
    if (d.commit !== undefined) { const i = $('[data-pnl] .pn-f input', app); return toast(`Committed ${FILES.length} files${i && i.value.trim() ? `: ${i.value.trim()}` : ''}`); }
    /* Command Center */
    if (d.ccTab) { S.ccTab = d.ccTab; if (d.ccF) S.ccFilter = d.ccF; if (d.ccM !== undefined) S.ccM = d.ccM || null; return app.dataset.view === 'cc' ? ccDraw(app) : setView(app, 'cc'); }
    if (d.ccF) { S.ccFilter = d.ccF; return ccDraw(app); }
    if (d.ccM !== undefined) { S.ccM = d.ccM || null; return ccDraw(app); }
    if (d.ccSort) { S.ccSort = d.ccSort; return ccDraw(app); }
    if (d.bulk) {
      const ids = [...S.ccSel]; if (d.bulk === 'clear') { S.ccSel.clear(); return ccDraw(app); }
      let n = 0; ids.forEach((id) => { const t = byId(id); if (d.bulk === 'pause' && t.s === 'working') { t._now = t.now; t.s = 'paused'; t.now = ['wait', 'Paused after its current step']; n++; } if (d.bulk === 'resume' && t.s === 'paused') { t.s = 'working'; t.now = t._now && t._now[0] !== 'wait' ? t._now : ['run', 'Picking up where it stopped']; n++; } if ((d.bulk === 'stop' || d.bulk === 'settle') && NB.live(t)) { t.s = 'settled'; t.ago = 'now'; n++; } });
      S.ccSel.clear(); refreshAll(app); return toast(`${{ pause: 'Paused', resume: 'Resumed', stop: 'Stopped', settle: 'Settled' }[d.bulk]} ${n} of ${ids.length}${n < ids.length ? '. The rest were not in a state for it' : ''}`);
    }
    if (d.artKind) { S.artKind = d.artKind; return mainSet(app, NB.artifactsPage()); }
    /* settings */
    if (d.set) { S.set = d.set; return mainSet(app, NB.settingsPage()); }
    if (d.setJump) { S.set = d.setJump; return setView(app, 'settings'); }
    if (d.setT) return setChange(app, d.setT);
    if (d.setS) return setChange(app, d.setS, d.v);
    if (d.slots) { const [k, n] = d.slots.split(':'); const m = MACHINES[k]; m.slots = Math.max(1, Math.min(8, m.slots + +n)); return setChange(app, '_slots', 1); }
  });
  document.addEventListener('change', (e) => {
    const app = appEl(); if (!app) return;
    if (e.target.matches('[data-cc-sel]')) { const id = e.target.dataset.ccSel; e.target.checked ? S.ccSel.add(id) : S.ccSel.delete(id); return ccDraw(app); }
    if (e.target.matches('[data-cc-all]')) { const ids = $$('[data-cc-sel]', app).map((x) => x.dataset.ccSel); if (e.target.checked) ids.forEach((id) => S.ccSel.add(id)); else S.ccSel.clear(); return ccDraw(app); }
  });
  /* right-click edits where you are: a thread, a plan step, a message, a file, a tool tab, a sub-agent, an artifact */
  const cr = (a, v, icon, n, cls = '') => `<button type="button" class="menu-r ${cls}" data-ctx="${a}" data-v="${esc(v)}">${ic(icon, 16)}<span><b>${n}</b></span></button>`;
  const sep = '<div class="menu-sep"></div>';
  function ctxHtml(el) {
    let x;
    if ((x = el.closest('[data-step-row]'))) { const v = x.dataset.stepRow; const [pid, i] = v.split(':'); const st = PLANS[pid].steps[+i][1]; return `${cr('stepedit', v, 'write', 'Edit the words')}${cr('stepask', v, 'chat', 'Ask about this step')}${st === 0 ? cr('stepskip', v, 'x', 'Ask it to skip this') : ''}`; }
    if ((x = el.closest('.dg-i'))) { const k = $('[data-dg]', x).dataset.dg; return `${cr('subopen', k, 'right', 'Show its steps')}${cr('submsg', k, 'chat', 'Message it')}${SUBS[k].s === 'done' || SUBS[k].stopped ? '' : sep + cr('substop', k, 'stop', 'Stop', 'is-del')}`; }
    if ((x = el.closest('[data-tab-row]'))) { const k = x.dataset.tabRow; return `${cr('tabclose', k, 'x', 'Close')}${cr('tabothers', k, 'x', 'Close the others')}${cr('tabwin', k, 'popout', 'Open in a window')}`; }
    if ((x = el.closest('.lb,[data-art-open]'))) { const k = x.dataset.artSel || x.dataset.artOpen; return `${cr('artopen', k, 'chat', 'Open in its thread')}${cr('artrename', k, 'write', 'Rename')}${cr('artcopy', k, 'copy', 'Copy link')}${cr('artdl', k, 'download', 'Download')}${sep}${cr('artdel', k, 'trash', 'Delete', 'is-del')}`; }
    if ((x = el.closest('[data-file]'))) { const f = x.dataset.file; return `${cr('fileopen', f, 'file', 'Open in Files')}${cr('filediff', f, 'changes', 'Show its changes')}${cr('filecopy', f, 'copy', 'Copy path')}${cr('filemention', f, 'plus', 'Mention in the message')}`; }
    if ((x = el.closest('[data-msg]'))) { const mine = x.classList.contains('m-you'); return `${cr('msgcopy', '', 'copy', 'Copy')}${mine ? cr('msgedit', '', 'write', 'Edit and send again') : cr('msgquote', '', 'chat', 'Reply to this')}${cr('msgfork', '', 'fork', 'Fork from here')}`; }
    if ((x = el.closest('[data-row],[data-open-row]'))) return rowMenuHtml(x.dataset.row || x.dataset.openRow);
    return '';
  }
  let CTX_EL = null;
  document.addEventListener('contextmenu', (e) => { if (e.target.closest('input,textarea') || (e.target.isContentEditable && !getSelection().isCollapsed)) return; const h = ctxHtml(e.target); if (!h) return; e.preventDefault(); CTX_EL = e.target; menuAt(h, e.clientX, e.clientY); });
  function ctxDo(app, a, v) {
    const ta = $('[data-mn] textarea', app);
    if (a === 'stepedit') { const [, i] = v.split(':'); S.hl = +i; openTab(app, 'plan'); const t = $(`[data-step-t="${v}"]`, app); if (t) { t.focus(); document.getSelection().selectAllChildren(t); } return; }
    if (a === 'stepask') { const [pid, i] = v.split(':'); if (ta) { ta.value = `About step ${+i + 1}, ${PLANS[pid].steps[+i][0]}: `; ta.focus(); grow(ta); } return; }
    if (a === 'stepskip') { const [pid, i] = v.split(':'); return toast(`Asked to skip "${PLANS[pid].steps[+i][0]}". The agent decides at its next step`); }
    if (a === 'subopen') return goTo(app, 'agent:' + v);
    if (a === 'submsg') { if (ta) { ta.value = `@${SUBS[v].p} `; ta.focus(); } return; }
    if (a === 'substop') { SUBS[v].stopped = true; mainSet(app, NB.agent(app.dataset.cur)); listDraw(app); ovDraw(app); return toast(`Stopped. Its work stays on ${SUBS[v].wt}.`); }
    if (a === 'tabclose') { const b = $(`[data-tab-close="${v}"]`, app); if (b) b.click(); return; }
    if (a === 'tabothers') { const tabs = NB.tabsOf(app.dataset.cur); tabs.splice(0, tabs.length, v); return panelSet(app, 'agent', v); }
    if (a === 'tabwin') return toast('Opens in its own window');
    if (a === 'artopen') return artOpen(app, v);
    if (a === 'artrename') { const n = prompt('Rename', ARTS[v].n); if (n && n.trim()) { ARTS[v].n = n.trim(); if (app.dataset.view === 'artifacts') mainSet(app, NB.artifactsPage()); else panelRedraw(app); } return; }
    if (a === 'artcopy') return toast('Link copied');
    if (a === 'artdl') return toast(`Downloaded ${ARTS[v].n}`);
    if (a === 'artdel') return toast('Deleting an artifact asks first in the app');
    if (a === 'fileopen') return goTo(app, 'files:' + v);
    if (a === 'filediff') return goTo(app, 'changes:' + v);
    if (a === 'filecopy') return toast(`Copied ${v}`);
    if (a === 'filemention') { if (ta) { ta.value += `@${v.split('/').pop()} `; ta.focus(); } return; }
    const m = CTX_EL && CTX_EL.closest('[data-msg]'); const txt = m ? ($('.bub', m) || m).textContent.trim() : '';
    if (a === 'msgcopy') return toast('Copied');
    if (a === 'msgedit') { if (ta) { ta.value = txt; ta.focus(); grow(ta); goBtn(ta.closest('[data-cmp]')); } return; }
    if (a === 'msgquote') { if (ta) { ta.value = `> ${txt.slice(0, 80)}\n`; ta.focus(); grow(ta); } return; }
    if (a === 'msgfork') return toast('Forked into a new thread from this message');
  }
  document.addEventListener('dblclick', (e) => { const r = e.target.closest('[data-rename]'); if (r) act('rename', r.dataset.rename); });
  /* a step's words, once you have changed them, go back to the plan */
  document.addEventListener('focusout', (e) => {
    if (!e.target.matches('[data-step-t]')) return; const [pid, i] = e.target.dataset.stepT.split(':'); const v = e.target.textContent.trim(); const s = PLANS[pid].steps[+i];
    if (!s || !v || v === s[0]) return; s[0] = v; const app = appEl(); $$(`[data-plan="${pid}"]`, app).forEach((el) => { el.outerHTML = NB.planCard(pid, { open: el.classList.contains('is-open'), ready: !!$('.plan-f', el) }); }); toast('Step changed. The agent hears at its next step');
  });
  /* ---------- search ---------- */
  function openCk(app) { const l = $('[data-cmdk-layer]', app); l.innerHTML = NB.cmdk(''); l.hidden = false; paintPilots(l); $('[data-ck-q]', l).focus(); }
  function ckGo(app, a) {
    const [k, ...r] = a.split(':'); const v = r.join(':');
    if (k === 'thread') return openThread(app, v);
    if (k === 'chat') return openChat(app, v);
    if (k === 'art') return artOpen(app, v);
    if (k === 'view') return setView(app, v);
    if (k === 'cc') { S.ccTab = v; return setView(app, 'cc'); }
    if (a === 'go:new') return newAgent(app);
    if (a === 'go:mode') $('#x-mode').click();
  }
  document.addEventListener('input', (e) => {
    const app = appEl();
    if (e.target.matches('[data-ck-q]')) { const l = e.target.closest('[data-cmdk-layer]'); const d = document.createElement('div'); d.innerHTML = NB.cmdk(e.target.value); $('.ck-l', l).replaceWith($('.ck-l', d)); paintPilots(l); return; }
    if (e.target.matches('[data-mm-q]')) { MM.q = e.target.value; return mmDraw(); }
    if (e.target.matches('[data-cc-q]')) { S.ccQ = e.target.value; return ccDraw(app, true); }
    if (e.target.matches('[data-set-r]')) { S.alerts = +e.target.value; $('[data-alerts]', app).textContent = S.alerts + '%'; return; }
    if (e.target.matches('.cz textarea')) { grow(e.target); goBtn(e.target.closest('[data-cmp]')); }
  });
  document.addEventListener('keydown', (e) => {
    const app = appEl(); const mod = e.metaKey || e.ctrlKey;
    if (e.key === 'Escape') {
      if (app && $('[data-tp]', app)) { tpClose(); const b = $('[data-tools]', app); if (b) b.focus(); return; }
      if (MENU) { const a = MENU.anchor; closeMenu(); if (a && a.focus) a.focus(); return; }
      const l = app && $('[data-cmdk-layer]', app); if (l && !l.hidden) { l.hidden = true; return; }
      if (app && app.dataset.view === 'agent' && e.target.matches('.cz textarea') && !e.target.value) { const t = byId(app.dataset.cur); if (t.s === 'working') return interrupt(app, t); }
    }
    /* the model picker by keyboard: up and down choose, left and right set effort, Enter applies */
    if (MENU && MENU.classList.contains('mm')) {
      const rows = $$('.mm-r', MENU); const i = rows.indexOf(document.activeElement);
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); const n = rows[(i + (e.key === 'ArrowDown' ? 1 : rows.length - 1) + (i < 0 && e.key === 'ArrowDown' ? 0 : 0)) % rows.length] || rows[0]; if (n) n.focus(); return; }
      if ((e.key === 'ArrowLeft' || e.key === 'ArrowRight') && !e.target.matches('input')) { e.preventDefault(); const effs = $$('[data-pick-eff]', MENU); const j = effs.findIndex((x) => x.getAttribute('aria-pressed') === 'true'); const n = effs[Math.max(0, Math.min(effs.length - 1, j + (e.key === 'ArrowRight' ? 1 : -1)))]; const f = document.activeElement.dataset.pickModel; if (n) n.click(); if (f) { const r = $(`[data-pick-model="${f}"]`, MENU); if (r) r.focus(); } return; }
      if (e.key === 'Enter' && e.target.matches('[data-mm-q]')) { e.preventDefault(); const r = rows[0]; if (r) r.click(); return; }
    }
    if (MENU && MENU.classList.contains('pm') && /^[1-9]$/.test(e.key)) { const l = NB.permSet(MENU.anchor.dataset.model).list; if (l[+e.key - 1]) { e.preventDefault(); return applyPerm(l[+e.key - 1][0]); } }
    if (e.target.matches('[data-ck-q]') && e.key === 'Enter') { const f = $('[data-first]', e.target.closest('.ck')); if (f) f.click(); else { e.target.closest('[data-cmdk-layer]').hidden = true; newAgent(app); } return; }
    /* Shift Tab cycles the provider's own modes, as its CLI does; the one that never asks is only in the menu */
    if (e.target.matches('.cz textarea') && e.key === 'Tab' && e.shiftKey) { const b = $('.cz-p', e.target.closest('[data-cmp]')); if (b) { e.preventDefault(); const order = NB.permSet(b.dataset.model).list.map((x) => x[0]).filter((x) => x !== 'full'); setPerm(b, order[(order.indexOf(b.dataset.val) + 1) % order.length]); } return; }
    if (e.target.matches('.cz textarea') && e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); return send(e.target); }
    if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) { const el = document.activeElement; const h = el && ctxHtml(el); if (h) { e.preventDefault(); CTX_EL = el; const r = el.getBoundingClientRect(); menuAt(h, r.left + 12, r.bottom); } return; }
    if (e.target.matches('.ar[role=button]') && (e.key === 'Enter' || e.key === ' ')) { e.preventDefault(); return e.target.click(); }
    if (e.target.matches('[data-step-t]') && e.key === 'Enter') { e.preventDefault(); e.target.blur(); return; }
    if (!app) return;
    if (mod && e.shiftKey && e.key.toLowerCase() === 'm') { const b = $('[data-mn] .cz-m', app); if (b) { e.preventDefault(); return modelMenu(b); } }
    if (mod && e.key.toLowerCase() === 'k') { e.preventDefault(); return openCk(app); }
    if (mod && e.key.toLowerCase() === 'n') { e.preventDefault(); return newAgent(app); }
    if (mod && e.key === '1') { e.preventDefault(); return setView(app, 'cc'); }
  });
  /* ---------- tooltips: the detail behind a quiet row, after a short beat ---------- */
  let TIP = null; let tipT = 0;
  const tipHide = () => { clearTimeout(tipT); if (TIP) { TIP.remove(); TIP = null; } };
  function tipShow(el) {
    tipHide(); const d = document.createElement('div'); d.className = 'tip'; d.setAttribute('role', 'tooltip'); d.textContent = el.dataset.tip; document.body.appendChild(d); TIP = d; d.anchor = el;
    const r = el.getBoundingClientRect(); const w = d.offsetWidth, h = d.offsetHeight;
    const left = Math.max(8, Math.min(innerWidth - w - 8, r.left + r.width / 2 - w / 2)); const below = r.bottom + 6 + h < innerHeight;
    d.style.left = left + 'px'; d.style.top = (below ? r.bottom + 6 : r.top - h - 6) + scrollY + 'px';
  }
  document.addEventListener('mouseover', (e) => { const el = e.target.closest('[data-tip]'); if (!el || (TIP && TIP.anchor === el)) return; tipHide(); tipT = setTimeout(() => { if (el.isConnected && el.matches(':hover')) tipShow(el); }, 380); });
  document.addEventListener('mouseout', (e) => { const el = e.target.closest('[data-tip]'); if (el && !el.contains(e.relatedTarget)) tipHide(); });
  document.addEventListener('focusin', (e) => { if (e.target.matches('[data-tip]:focus-visible')) tipShow(e.target); });
  document.addEventListener('focusout', tipHide); document.addEventListener('mousedown', tipHide, true); document.addEventListener('scroll', tipHide, true);
  document.addEventListener('mousedown', (e) => { if (e.target.matches('[data-tp]')) tpClose(); });
  /* jump to the latest: shows once you scroll up in a long conversation */
  document.addEventListener('scroll', (e) => { const c = e.target; if (!c.matches || !c.matches('[data-col]')) return; const j = $('[data-jump]', c.closest('[data-mn]')); if (j) j.hidden = c.scrollHeight - c.scrollTop - c.clientHeight < 240; }, true);
  /* the list and the panel are yours to size: drag the edge, arrows nudge, double-click resets */
  function rzSet(app, which, w) { const lim = which === 'list' ? [232, 440] : [340, 760]; w = Math.max(lim[0], Math.min(lim[1], Math.round(w))); app.style.setProperty(which === 'list' ? '--lw' : '--pw', w + 'px'); return w; }
  document.addEventListener('pointerdown', (e) => {
    const h = e.target.closest('[data-rz]'); if (!h) return; e.preventDefault(); const app = appEl(); const which = h.dataset.rz; h.setPointerCapture(e.pointerId); h.classList.add('is-drag'); document.body.classList.add('is-rz');
    const move = (ev) => { const r = app.getBoundingClientRect(); rzSet(app, which, which === 'list' ? ev.clientX - r.left - 52 : r.right - ev.clientX); };
    const up = () => { h.classList.remove('is-drag'); document.body.classList.remove('is-rz'); h.removeEventListener('pointermove', move); h.removeEventListener('pointerup', up); };
    h.addEventListener('pointermove', move); h.addEventListener('pointerup', up);
  });
  document.addEventListener('dblclick', (e) => { const h = e.target.closest('[data-rz]'); if (h) appEl().style.removeProperty(h.dataset.rz === 'list' ? '--lw' : '--pw'); });
  document.addEventListener('keydown', (e) => { const h = e.target.closest && e.target.closest('[data-rz]'); if (!h || !['ArrowLeft', 'ArrowRight'].includes(e.key)) return; e.preventDefault(); const app = appEl(); const which = h.dataset.rz; const cur = parseFloat(getComputedStyle(app).getPropertyValue(which === 'list' ? '--lw' : '--pw')); rzSet(app, which, cur + (e.key === 'ArrowRight' ? 1 : -1) * (which === 'list' ? 1 : -1) * 16); });
  /* ---------- start ---------- */
  const [p, m] = (location.hash.slice(1) || 'study/light').split('/');
  H.dataset.page = PAGES.some((x) => x[0] === p) ? p : 'study'; H.dataset.mode = m === 'dark' ? 'dark' : 'light'; H.dataset.motion = S.motion;
  render();
})();
