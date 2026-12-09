/* ---------- Nova, round eight: state, rail, list, conversation, composer ---------- */
const S = {
  rail: 'code', by: 'active', showSettled: false, team: true, follow: true, artMode: 'view', shelf: new Set(), shelfAll: new Set(),
  rb: false, steps: 'closed', twoLine: true, motion: 'system', density: 'roomy', ccTab: 'overview', ccFilter: 'all', ccQ: '', ccSel: new Set(), ccSort: 'status',
  artSel: null, artKind: 'All', set: 'appearance', defModel: 'Opus 5.5', defAcc: 'ask', alerts: 80, ov: true,
  panels: {}, open: {}, queued: {}, dgOpen: new Set(), chFile: 2,
};
const PINNED = new Set(['t12']), UNREAD = new Set(['t8']), ARCH = new Set();
const live = (t) => ['working', 'needs', 'failed', 'queued', 'paused'].includes(t.s);
const visible = (t) => !ARCH.has(t.id);
const mach = (k, s = 14) => ic(MACHINES[k].icon, s);
const projTile = (k, s = 16) => `<span class="pt" style="--s:${s}px;--c:${PROJ[k].c}">${PROJ[k].n[0].toUpperCase()}</span>`;
const ord = (n) => n + (n === 1 ? 'st' : n === 2 ? 'nd' : n === 3 ? 'rd' : 'th');
const needsList = () => THREADS.filter((t) => (t.s === 'needs' || t.s === 'failed') && visible(t));
const face = (k, s = 20) => (CAST[k] ? `<span class="am" style="--s:${s}px">${k[0]}</span>` : person(k, s));
const busySubs = (t) => (t.subs ? t.subs.filter((k) => SUBS[k].s !== 'done' && !SUBS[k].stopped).length : 0);

/* ---------- thread rows, after T3 Code's: a card while live (project, title, where it runs), one slim line once settled ----------
   the status sits where the time would; on hover it fades out and Settle and More fade in there */
function lead(t) {
  if (t.s === 'working') return spin(t.now ? t.now[0] : 'run', 14);
  if (t.s === 'needs') return ic('alert', 14, 'c-sky');
  if (t.s === 'failed') return ic('alert', 14, 'c-red');
  if (t.s === 'queued' || t.s === 'paused') return '<i class="dot is-hollow"></i>';
  return t.prs === 'merged' ? ic('merge', 14) : ic('check', 14);
}
function status(t) {
  if (t.s === 'working') return `<span class="st st-w">${spin(t.now ? t.now[0] : 'run', 13)}${tick(t.el)}</span>`;
  if (t.s === 'needs') return `<span class="st st-n">${ic('alert', 14)}Needs you</span>`;
  if (t.s === 'failed') return `<span class="st st-f">${ic('alert', 14)}Failed</span>`;
  if (t.s === 'queued') return `<span class="st">Queued ${ord(t.q || 1)}</span>`;
  if (t.s === 'paused') return `<span class="st">${ic('pause', 13)}Paused</span>`;
  if (t.planReady) return `<span class="st st-p">${ic('plan', 14)}Plan ready</span>`;
  if (UNREAD.has(t.id)) return `<span class="st st-d">${ic('checkc', 14)}Done</span>`;
  return `<span class="st">${t.ago}</span>`;
}
const rowX = (t) => `<span class="ar-x"><button type="button" class="ib xs ${PINNED.has(t.id) ? 'is-on' : ''}" data-act="pin" data-id="${t.id}" title="${PINNED.has(t.id) ? 'Unpin' : 'Pin'}" aria-label="${PINNED.has(t.id) ? 'Unpin' : 'Pin'}">${ic('pin', 14)}</button>${live(t) || t.planReady ? `<button type="button" class="ib xs" data-act="settle" data-id="${t.id}" title="Settle" aria-label="Settle">${ic('check', 14)}</button>` : `<button type="button" class="ib xs" data-act="restore" data-id="${t.id}" title="Un-settle" aria-label="Un-settle">${ic('undo', 14)}</button>`}<button type="button" class="ib xs" data-row-menu="${t.id}" title="More" aria-label="More">${ic('more', 14)}</button></span>`;
/* one word for a thread's state: it picks the colour of its status and the weight of its title */
const stOf = (t) => (t.s === 'working' ? 'working' : t.s === 'needs' ? 'needs' : t.s === 'failed' ? 'failed' : t.s === 'queued' ? 'queued' : t.s === 'paused' ? 'paused' : t.planReady ? 'plan' : UNREAD.has(t.id) ? 'done' : 'settled');
const RANK = { needs: 0, failed: 1, working: 2, plan: 3, queued: 4, paused: 5, done: 6, settled: 7 };
function row(t, cur) {
  const n = busySubs(t); const k = stOf(t);
  if (!live(t) && !t.planReady) return `<div class="ar-w" data-row="${t.id}"><div class="ar slim s-${k}" role="button" tabindex="0" data-open-thread="${t.id}" aria-current="${t.id === cur}"><span class="ar-t">${esc(t.t)}</span><span class="ar-s">${status(t)}${rowX(t)}</span></div></div>`;
  const meta = t.s === 'needs' ? `<span class="ar-ask">${esc(t.ask.t)}</span>` : t.s === 'failed' ? `<span class="ar-ask">${esc(t.err)}</span>` : `<span>${PROJ[t.repo].n}</span><span>${t.s === 'queued' ? `Waits for ${MACHINES[t.m].n}` : MACHINES[t.m].n}</span>${n ? `<span>${n} agents</span>` : ''}${t.pr ? `<span class="sp"></span><span>#${t.pr}</span>` : ''}`;
  return `<div class="ar-w" data-row="${t.id}"><div class="ar card s-${k}" role="button" tabindex="0" data-open-thread="${t.id}" aria-current="${t.id === cur}"><span class="ar-1"><span class="ar-t">${esc(t.t)}</span><span class="ar-s">${status(t)}${rowX(t)}</span></span>${S.twoLine ? `<span class="ar-2">${meta}</span>` : ''}</div></div>`;
}
/* sections, as T3 Code has them: Pinned, Active, then the Settled shelf (ten, then more) */
function codeList(cur) {
  const ts = THREADS.filter(visible); let h = '';
  const sec = (name, xs, extra = '') => (xs.length ? `<div class="grp"><div class="grp-h"><span>${name}</span><i class="grp-r"></i><span class="grp-n">${xs.length}</span>${extra}</div>${xs.map((t) => row(t, cur)).join('')}</div>` : '');
  if (S.by === 'project') {
    h += sec('Pinned', ts.filter((t) => PINNED.has(t.id)));
    Object.keys(PROJ).forEach((k) => { h += sec(PROJ[k].n, ts.filter((t) => t.repo === k && !PINNED.has(t.id) && (live(t) || t.planReady || S.showSettled))); });
    return h;
  }
  const rest = ts.filter((t) => !PINNED.has(t.id));
  h += sec('Pinned', ts.filter((t) => PINNED.has(t.id)));
  h += sec('Active', rest.filter((t) => live(t) || t.planReady).sort((x, y) => RANK[stOf(x)] - RANK[stOf(y)]));
  const z = rest.filter((t) => !live(t) && !t.planReady); const open = S.showSettled || S.shelf.has('all'); const n = S.shelfAll.has('all') ? z.length : 10;
  if (z.length) h += `<div class="grp"><button type="button" class="grp-h shelf-h" data-shelf="all" aria-expanded="${open}"><span>Settled</span><i class="grp-r"></i><span class="grp-n">${z.length}</span>${ic('down', 12, 'fold-c')}</button>${open ? z.slice(0, n).map((t) => row(t, cur)).join('') + (z.length > n ? `<button type="button" class="shelf" data-shelf-all="all">${ic('down', 12)}Show ${z.length - n} more</button>` : '') : ''}</div>`;
  return h;
}
const wRow = (key, lead2, name, last, at, u, cur) => `<button type="button" class="wr ${u ? 'is-unread' : ''}" data-open-chat="${key}" aria-current="${cur === key}">${lead2}<span class="wr-b"><span class="wr-1"><b>${name}</b><i>${at}</i></span><span class="wr-2">${esc(last)}</span></span>${u ? `<span class="cnt">${u}</span>` : ''}</button>`;
function workList(cur) {
  const act = `<button type="button" class="wr wr-a" data-open-chat="act:all" aria-current="${cur === 'act:all'}"><span class="hs">${ic('activity', 16)}</span><span class="wr-b"><span class="wr-1"><b>Activity</b></span></span></button>`;
  return act + workList0(cur);
}
function workList0(cur) {
  if (!S.team) return `<div class="grp"><div class="grp-h"><b>Messages</b></div>${DMS.filter((d) => CAST[d.k]).map((d) => wRow('dm:' + d.k, face(d.k, 30), d.k, d.last, d.at, d.u, cur)).join('')}</div>`;
  return `<div class="grp"><div class="grp-h"><b>Channels</b><button type="button" class="ib xs grp-a" data-toast="New channel" aria-label="New channel">${ic('plus', 14)}</button></div>${CHANNELS.map((c) => wRow('chan:' + c.id, `<span class="hs">${ic('hash', 16)}</span>`, c.n, c.last, c.at, c.u, cur)).join('')}</div><div class="grp"><div class="grp-h"><b>Messages</b><button type="button" class="ib xs grp-a" data-toast="New message" aria-label="New message">${ic('plus', 14)}</button></div>${DMS.map((d) => wRow('dm:' + d.k, face(d.k, 30), nameOf(d.k), d.last, d.at, d.u, cur)).join('')}</div>`;
}
function list(o) {
  const r = S.rail;
  const head = `<div class="lh"><b>${r === 'code' ? 'Threads' : 'Workspace'}</b><span class="sp"></span>${r === 'code' ? `<button type="button" class="ib sm" data-pick="view" title="View" aria-label="View">${ic('sliders', 17)}</button><button type="button" class="ib sm" data-new title="New thread (Ctrl N)" aria-label="New thread">${ic('new', 17)}</button>` : `<button type="button" class="ib sm" data-toast="New message" title="New message" aria-label="New message">${ic('new', 17)}</button>`}</div>`;
  return `${head}<div class="ll scroll">${r === 'code' ? codeList(o.cur) : workList(o.chat)}</div>`;
}
function rail(view) {
  const n = needsList().length;
  const b = (attr, val, icon, label, on, extra = '') => `<button type="button" class="rl" ${attr}="${val}" aria-pressed="${on}" title="${label}" aria-label="${label}">${ic(icon, 20)}${extra}</button>`;
  const inApp = !['cc', 'artifacts', 'settings'].includes(view);
  return `<button type="button" class="rl-ws" data-ws title="${S.team ? 'Acme' : 'Personal'}" aria-label="Workspace">${S.team ? 'A' : 'Y'}</button>
    ${b('data-rail', 'code', 'code', 'Threads', S.rail === 'code' && inApp)}
    ${b('data-rail', 'work', 'chat', 'Workspace', S.rail === 'work' && inApp, S.team ? '<i class="rl-u"></i>' : '')}
    <span class="rl-s"></span>
    ${b('data-view-go', 'cc', 'cc', 'Command Center (Ctrl 1)', view === 'cc', n ? `<span class="rl-n" data-needs-n>${n}</span>` : '')}
    ${b('data-view-go', 'artifacts', 'artifact', 'Artifacts', view === 'artifacts')}
    <span class="sp"></span>
    ${b('data-cmdk', '', 'search', 'Search (Ctrl K)', false)}
    ${b('data-view-go', 'settings', 'settings', 'Settings', view === 'settings')}
    <span class="rl-me">${person('you', 28)}</span>`;
}

/* ---------- the conversation ---------- */
const you = (txt) => `<div class="m-you" data-msg><div class="bub">${txt}</div></div>`;
/* someone else talking to your agent, a person or another agent: a bubble on the left, with who it is */
const other = (k, txt, at) => `<div class="m-oth" data-msg>${face(k, 24)}<div><span class="m-on">${nameOf(k).split(' ')[0]}${at ? `<i>${at}</i>` : ''}</span><div class="bub">${txt}</div></div></div>`;
const cmd = (c) => `<code>${esc(c)}</code>`;
const STEP_IC = { read: 'read', search: 'search', edit: 'write', run: 'terminal', think: 'think', plan: 'plan', web: 'web', agent: 'tasks', done: 'check' };
function step([k, verb, what, res, go]) {
  const inner = `${ic(STEP_IC[k], 15)}<span class="sx-v">${verb}</span>${what ? `<span class="sx-w">${what}</span>` : ''}<span class="sx-r">${res || ''}</span>`;
  return go ? `<button type="button" class="sx" data-go="${go}">${inner}</button>` : `<div class="sx">${inner}</div>`;
}
const thought = (sec, words, n = 1) => `<div class="th"><button type="button" class="th-h" data-fold aria-expanded="false">${ic('right', 12, 'fold-c')}<span>Thought for ${sec}s${n > 1 ? ` <em class="rep">${n} times</em>` : ''}</span><span class="th-p">${words}</span></button><div class="fold"><div><p class="th-b">${words}</p></div></div></div>`;
const anyStep = (s) => (s[0] === 'thought' ? thought(s[1], s[2], s[3]) : step(s));
/* the same step over and over is one line with a count; thinking in a row adds up */
function groupSteps(xs) {
  const out = [];
  xs.forEach((s) => {
    const p = out[out.length - 1];
    if (p && s[0] === 'thought' && p[0] === 'thought') { p[1] += s[1]; p[2] = s[2]; p[3] = (p[3] || 1) + 1; }
    else if (p && s[0] !== 'thought' && p[0] === s[0] && p[1] === s[1] && p[2] === s[2]) { p._n = (p._n || 1) + 1; p[3] = `<em class="rep">${p._n} times</em>${s[3] ? ' ' + s[3] : ''}`; p[4] = s[4] || p[4]; }
    else out.push(s.slice());
  });
  return out;
}
function worked(sec, tally, steps, open) {
  const o = open || S.steps === 'open';
  return `<div class="wk"><button type="button" class="wk-h" data-fold aria-expanded="${o}">${ic('right', 12, 'fold-c')}<span>Worked for ${fmtEl(sec)}</span><span class="wk-s">${tally}</span></button><div class="fold ${o ? 'is-open' : ''}"><div><div class="wk-b">${groupSteps(steps).map(anyStep).join('')}</div></div></div></div>`;
}
/* the live run, kept quiet: earlier steps fold, the last one shows, then the one line happening now */
function working(kind, verb, what, sec, steps) {
  const g = groupSteps(steps); const older = g.slice(0, -1), last = g.slice(-1);
  return `<div class="wk is-live">${older.length ? `<button type="button" class="wk-h" data-fold aria-expanded="false">${ic('right', 12, 'fold-c')}<span>${older.length} ${older.length === 1 ? "step" : "steps"}</span></button><div class="fold"><div><div class="wk-b">${older.map(anyStep).join('')}</div></div></div>` : ''}${last.map(anyStep).join('')}<div class="sx is-now">${spin(kind, 15)}<span class="sx-v shim">${verb}</span>${what ? `<span class="sx-w">${what}</span>` : ''}<span class="sx-r">${tick(sec)}</span></div></div>`;
}
const glyph = (st) => (st === 2 ? `<span class="pl-k is-done">${ic('check', 11)}</span>` : st === 1 ? `<span class="pl-k is-now">${spin('edit', 13)}</span>` : st === 3 ? `<span class="pl-k is-x">${ic('x', 10)}</span>` : '<span class="pl-k"></span>');
function planCard(pid, o = {}) {
  const p = PLANS[pid]; const done = p.steps.filter((s) => s[1] === 2).length; const open = !!o.open;
  return `<div class="plan ${open ? 'is-open' : ''}" data-plan="${pid}"><button type="button" class="plan-h" data-plan-t aria-expanded="${open}">${ic('plan', 16)}<b>${esc(p.t)}</b><span class="plan-n">${done} of ${p.steps.length}</span>${ic('down', 13, 'plan-c')}</button><div class="fold ${open ? 'is-open' : ''}"><div><ol class="plan-b">${p.steps.map(([t, st], i) => `<li class="s${st}" data-step-row="${pid}:${i}"><span class="plan-s" role="img" aria-label="${STEPW[st]}">${glyph(st)}</span><button type="button" class="plan-t" data-go="plan:${i}">${esc(t)}</button></li>`).join('')}</ol>${o.ready ? '<div class="plan-f"><button type="button" class="btn sm" data-go="plan">Edit</button><button type="button" class="btn pri sm" data-toast="Building from the plan">Build it</button></div>' : ''}</div></div></div>`;
}
function ask(t) {
  return `<div class="ask" data-ask="${t.id}"><div class="ask-h">${ic('alert', 16)}<b data-ask-w>${esc(t.ask.t)}</b></div><div class="ask-c">${t.id === 't2' ? cmd(t.ask.cmd) : esc(t.ask.cmd)}</div><div class="ask-b"><span class="sp"></span><button type="button" class="btn" data-decide="deny">Decline</button><button type="button" class="btn" data-decide="always" title="Approve this and every later push to this branch">Always</button><button type="button" class="btn pri" data-decide="allow">${t.id === 't3' ? 'Keep going' : 'Approve'}</button></div></div>`;
}
/* hand-offs: each sub-agent wears a Pilot's face, so four agents read as four someones; open one to see it work */
function delegated(t) {
  return `<div class="dg">${t.subs.map((k) => { const x = SUBS[k]; const st = x.s === 'done' ? 'Done' : x.stopped ? 'Stopped' : tick(x.el); const open = S.dgOpen.has(k); return `<div class="dg-i ${open ? 'is-open' : ''}"><button type="button" class="dg-r" data-dg="${k}" aria-expanded="${open}">${x.s === 'done' ? spin('done', 15) : x.stopped ? ic('stop', 15) : spin(x.now[0], 15)}<span class="dg-t">${esc(x.t)}</span><span class="dg-m">${x.model}</span><span class="dg-e">${st}</span></button><div class="fold ${open ? 'is-open' : ''}"><div><div class="dg-b">${x.s === 'done' ? step(['done', 'Finished', 'docs/CORE-API.md', '+14 −2', 'changes:docs/CORE-API.md']) : x.stopped ? '<p class="dg-n">Stopped. Its work stays on ' + x.wt + '.</p>' : step(['read', 'Read', 'native/scenes/tests', '4 files', 'files:native/scenes/tests/stage_tabs.rs']) + `<div class="sx is-now">${spin(x.now[0], 15)}<span class="sx-v shim">${esc(x.now[1])}</span><span class="sx-r"><button type="button" class="lnk" data-sc-stop="${k}">Stop</button></span></div>`}</div></div></div></div>`; }).join('')}</div>`;
}
function checkpoints() {
  const last = CHECKPOINTS[CHECKPOINTS.length - 1];
  return `<div class="cp"><button type="button" class="cp-h" data-fold aria-expanded="false">${ic('checkpoint', 15)}<span class="cp-t">${last[1]}: ${last[2]}</span><span class="cp-l">${last[0]}</span>${ic('down', 13, 'fold-c')}</button><div class="fold"><div><ol class="cp-b">${CHECKPOINTS.slice(0, -1).reverse().map(([at, n, s]) => `<li><i>${at}</i><b>${n}</b><p>${s}</p></li>`).join('')}</ol></div></div></div>`;
}
const artCard = (k) => `<button type="button" class="ac" data-go="preview:${k}">${ic(KIND_IC[ARTS[k].kind], 20)}<span><b>${ARTS[k].n}</b><i>${ARTS[k].kind}, v${ARTS[k].v}</i></span></button>`;
const OPEN = { t1: 'Key Stage tabs by ArtifactId so two pages never share a tab. Split it up so it lands today.', t12: 'Move every Mutex<Store> call onto a StoreActor. Take the afternoon; check in every half hour.', t2: 'Make show(kind=page) open beside the chat, then push the branch.', t3: 'Draw the nine Command Center icons in the kit style.', t4: 'Find why QUIC keepalive drops behind NAT and bench the fix.', t5: 'Rewrite the launch page hero in the brand voice.', t6: 'Review PR 351 for the room kernel.', t11: 'rust-windows is red on PR 351. Fix it.', t7: 'Get the usage rollup under 100 ms.', t8: 'Plan phase 2 of the mesh.', t9: 'Sidebar rows at 34.', t10: 'Audit that the relay stores nothing.', t13: 'Three hero image variants for the site.' };
const READ = [['thought', 6, 'A second page replacing the first means the stage keys its tabs by kind. Check show() before touching the tab model.'], ['read', 'Read', 'live.rs', '412 lines', 'files:crates/seq-shell/src/live.rs'], ['read', 'Read', 'items.rs', '', 'files:native/scenes/src/chat/items.rs'], ['search', 'Searched', 'tabs.insert', '3 hits', 'files:native/scenes/src/stage/tabs.rs'], ['read', 'Read', 'artifacts.rs', '', 'files:crates/core/src/artifacts.rs']];
const ds = (a, d) => `<span class="ds"><i class="a">+${a}</i><i class="d">−${d}</i></span>`;
const say = (txt) => `<div class="m-a" data-msg><p>${txt}</p></div>`;
/* a long thread: earlier turns, each folded to its summary, with commands that repeat */
function history() {
  const T = [['Which crates call Mutex<Store> today?', 'Three crates: core, seq-shell and seq-sync. 58 call sites in all.', 'Searched 58 hits', [['search', 'Searched', 'Mutex<Store>', '58 hits', 'files:crates/core/src/store.rs']]],
    ['Start with core. Keep the public API the same.', 'Moved core onto the actor. The public API is unchanged and the suite passes.', 'Edited 9 files, ran the suite 3 times', [['edit', 'Edited', 'store.rs', '+212 -148', 'changes:crates/core/src/store.rs'], ['run', 'Ran', 'cargo nextest -p core', '2 failed', 'terminal'], ['run', 'Ran', 'cargo nextest -p core', '1 failed', 'terminal'], ['run', 'Ran', 'cargo nextest -p core', 'passed', 'terminal']]],
    ['Why did the first run fail?', 'Two tests read the store from a thread the actor does not own. I moved them behind a handle.', 'Thought 3 times, read 4 files', [['thought', 4, 'The failing tests build a Store directly. They need the handle.'], ['thought', 6, 'A handle clone is cheap, so tests can take one each.'], ['thought', 3, 'Check the second failure is the same cause before changing more.'], ['read', 'Read', 'store_tests.rs', '', 'files:crates/core/src/store.rs']]],
    ['Now seq-shell.', 'seq-shell is done: 31 call sites, one new message type for the sidebar reads.', 'Edited 14 files', [['edit', 'Edited', 'sidebar.rs', '+96 -210', 'changes:native/shell/src/sidebar.rs'], ['edit', 'Edited', 'live.rs', '+12 -3', 'changes:crates/seq-shell/src/live.rs']]],
    ['Run everything and tell me what is slow.', 'Everything passes. The sidebar read is the slow one: 41 ms against a 16 ms budget.', 'Ran 4 commands', [['run', 'Ran', 'cargo nextest --workspace', 'passed', 'terminal'], ['run', 'Ran', 'cargo bench -p core', '41 ms', 'terminal']]],
    ['Fix the sidebar read before moving on.', 'The read now answers from a cached snapshot and refreshes behind it. 9 ms.', 'Edited 2 files', [['edit', 'Edited', 'snapshot.rs', '+64 -0', 'changes:crates/core/src/snapshot.rs']]]];
  return T.map(([q, ans, tally, steps], i) => you(esc(q)) + `<div class="m-a" data-msg>${worked(40 + i * 37, tally, steps)}<p>${ans}</p></div>`).join('');
}
function convo(id) {
  const t = byId(id); let h = you(esc(OPEN[id] || t.t));
  if (id === 't1') {
    h += `<div class="m-a" data-msg>${worked(130, 'Read 4 files, searched once', READ)}<p>Found it: ${cmd('show(kind=page)')} inserts by kind, so a second page replaces the first. I wrote a seven-step plan and split it four ways.</p>${delegated(t)}</div>`;
    h += other('maya', 'Keep the tab close button at 34 like the sidebar rows, please.', '2:18 pm');
    h += other('Reviewer', 'Scene tests pass for two pages. One flaky snapshot on Windows; rerunning it.', '2:19 pm');
    h += `<div class="m-a" data-msg><p>Noted, Maya. Maker has it on the kit tab.</p>${working('wait', 'Waiting on 3 agents', '', 122, [['done', 'Writer finished', 'CORE-API: show(kind)', '+14 −2', 'changes:docs/CORE-API.md'], ['edit', 'Shipper edited', 'live.rs', ds(12, 3), 'changes:crates/seq-shell/src/live.rs']])}</div>`;
  } else if (id === 't12') {
    h += history();
    h += `<div class="m-a" data-msg>${worked(240, 'Read 58 call sites, wrote the plan', [['search', 'Searched', 'Mutex&lt;Store&gt;', '58 hits', 'files:crates/core/src/store.rs'], ['plan', 'Wrote the plan', '5 steps', '', 'plan']])}<p>58 call sites across three crates. I will move them crate by crate and check in every 30 minutes.</p>${checkpoints()}${working('run', 'Running', cmd('cargo nextest -p core'), 1284, [['edit', 'Edited', 'scenes/real.rs', ds(88, 61), 'changes:native/scenes/src/real.rs'], ['thought', 9, 'Two reads in sidebar() still block on the store. Move them after the suite so the diff stays reviewable.']])}</div>`;
  } else if (t.s === 'needs') {
    h += `<div class="m-a" data-msg>${worked(t.el, id === 't2' ? 'Edited 2 files, ran 1 command' : 'Drew 6 icons', id === 't2' ? [['edit', 'Edited', 'live.rs', ds(12, 3), 'changes:crates/seq-shell/src/live.rs'], ['edit', 'Edited', 'items.rs', ds(31, 9), 'changes:native/scenes/src/chat/items.rs'], ['run', 'Ran', cmd('cargo nextest -p seq-shell'), '214 passed', 'terminal']] : [['edit', 'Drew', '6 icons at 16, 20, 28', '', 'preview:art_01JF91C2XP']])}<p>${id === 't2' ? 'The page opens beside the chat and keeps its tab. 214 tests pass. Ready to push three commits.' : 'Six of nine icons are drawn. The last three need the rest of the budget.'}</p>${ask(t)}</div>`;
  } else if (t.s === 'working') {
    const steps = { t4: [['read', 'Read', 'iroh.rs', 'keepalive at 15s', 'files:crates/seq-relay/src/iroh.rs'], ['edit', 'Edited', 'relay/src/conn.rs', ds(18, 4), 'changes:crates/seq-relay/src/conn.rs']], t5: [['read', 'Read', 'BRAND.md', '', 'files:docs/brand/BRAND.md'], ['web', 'Opened', 'localhost:5173/launch', '', 'browser'], ['edit', 'Edited', 'Hero.tsx', ds(42, 30), 'changes:site/src/Hero.tsx']], t6: [['thought', 4, 'Start with rooms.rs: room_send writes two rows, and the PR adds a third.'], ['read', 'Read', 'rooms.rs', '1 of 6 files', 'files:crates/core/src/rooms.rs']] }[id] || [];
    h += `<div class="m-a" data-msg>${working(t.now[0], t.now[1].split(' ')[0], esc(t.now[1].split(' ').slice(1).join(' ')), t.el, steps)}</div>`;
  } else if (t.s === 'failed') {
    h += `<div class="m-a" data-msg>${worked(88, 'Ran 1 command', [['run', 'Ran', cmd('cargo clippy --workspace'), '1 error', 'terminal']], true)}<div class="err"><i class="dot is-red"></i><div><b>Stopped on an error</b><p>${esc(t.err)}</p></div><button type="button" class="btn sm" data-go="terminal">Terminal</button><button type="button" class="btn pri sm" data-toast="Retrying">Retry</button></div></div>`;
  } else if (t.s === 'queued') {
    h += `<div class="sys">${spin('queued', 14)}Queued ${ord(t.q || 1)} on ${MACHINES[t.m].n}<button type="button" class="lnk" data-pick="where">Run elsewhere</button></div>`;
  } else if (t.s === 'paused') {
    h += `<div class="sys">${ic('pause', 14)}Paused<button type="button" class="lnk" data-act="resume" data-id="${t.id}">Resume</button></div>`;
  } else if (t.planReady) {
    h += `<div class="m-a" data-msg>${worked(555, 'Read 9 files, thought 4 times', READ)}<p>Six steps, in the order that keeps main green.</p>${planCard('p8', { open: true, ready: true })}</div>`;
  } else {
    h += `<div class="m-a" data-msg>${worked(t.el || 140, 'Edited 3 files, ran 2 commands', [['edit', 'Edited', 'sidebar.rs', ds(96, 210), 'changes:native/shell/src/sidebar.rs'], ['run', 'Ran', cmd('cargo nextest -p shell'), 'passed', 'terminal']])}<p>Done.${t.pr ? ` ${t.prs === 'merged' ? 'Merged' : 'Opened'} pull request ${t.pr}.` : ''}</p>${id === 't13' ? artCard('art_01JF91C2XP') : ''}</div>`;
  }
  (S.queued[id] || []).forEach((q) => { h += `<div class="m-you is-ghost"><div class="bub">${esc(q)}</div><span class="gh">Queued<button type="button" class="lnk" data-steer="${id}">Steer now</button></span></div>`; });
  return h;
}
/* the plan lives at the bottom, on the composer: the step running now; open it for every step */
function runBar(t) {
  const p = t.plan && (t.s === 'working' || t.s === 'needs' || t.s === 'paused') ? PLANS[t.plan] : null; if (!p) return '';
  const done = p.steps.filter((s) => s[1] === 2).length; const cur = Math.max(0, p.steps.findIndex((s) => s[1] === 1));
  return `<div class="rb ${S.rb ? 'is-open' : ''}"><div class="fold ${S.rb ? 'is-open' : ''}"><div><ol class="rb-l">${p.steps.map(([s, st], i) => `<li class="s${st}" data-step-row="${t.plan}:${i}"><span class="plan-s" role="img" aria-label="${STEPW[st]}">${glyph(st)}</span><button type="button" class="rb-s" data-go="plan:${i}">${esc(s)}</button></li>`).join('')}</ol></div></div><button type="button" class="rb-r" data-rb aria-expanded="${S.rb}">${ic('plan', 15)}<span class="rb-t">${esc(p.steps[cur][0])}</span><span class="rb-n">${done} of ${p.steps.length}</span>${ic(S.rb ? 'down' : 'up', 12)}</button></div>`;
}
/* ---------- the composer: text, then permission and model as one quiet group, then send ----------
   permission speaks the provider's own words: Claude Code's modes, Codex's sandbox presets, Nova's approvals for API models */
const PERMS = {
  claude: [['ask', 'Ask', 'Asks before it edits or runs anything', 'hand'], ['edits', 'Accept edits', 'Edits on its own, asks before commands', 'write'], ['plan', 'Plan', 'Reads and plans, changes nothing', 'planmode'], ['auto', 'Auto', 'A reviewer approves safe actions, asks you about the rest', 'auto'], ['full', 'Bypass', 'Never asks. Worktree only', 'bolt']],
  codex: [['readonly', 'Read only', 'Reads, never writes', 'readonly'], ['ask', 'Ask', 'Writes in the worktree, asks for anything outside', 'hand'], ['auto', 'Auto', 'Approves for you inside the worktree', 'auto'], ['full', 'Full access', 'No sandbox. Worktree only', 'bolt']],
  harness: [['ask', 'Ask', 'Nova asks before edits and commands', 'hand'], ['edits', 'Accept edits', 'Edits freely, asks before commands', 'write'], ['full', 'Full access', 'Never asks. Worktree only', 'bolt']],
};
const permSet = (model) => { const k = provOf(model).k; return { k: k === 'claude' || k === 'codex' ? k : 'harness', list: PERMS[k === 'claude' || k === 'codex' ? k : 'harness'] }; };
const permOf = (k, model = S.defModel) => permSet(model).list.find((p) => p[0] === k) || permSet(model).list[0];
const PERM_SRC = { claude: 'Claude Code modes', codex: 'Codex sandbox', harness: 'Nova approvals' };
/* effort as bars, one per level the provider offers, lit up to the chosen one */
const effBars = (model, eff) => { const l = provOf(model).eff; const n = Math.max(0, l.indexOf(eff)); return `<span class="eb" aria-hidden="true">${l.map((_, i) => `<i class="${i <= n ? 'on' : ''}"></i>`).join('')}</span>`; };
const czm = (model, eff) => `<span>${esc(model)}</span>${effBars(model, eff)}`;
function composer(o = {}) {
  const model = o.model || S.defModel; const eff = o.eff || 'High'; const pm = permOf(o.acc || 'ask', model);
  const ctl = o.chat ? '' : `<span class="cz-g"><button type="button" class="cz-p ${pm[0] === 'full' ? 'is-full' : ''}" data-pick="perm" data-val="${pm[0]}" data-model="${model}" data-tip="${pm[1]}: ${pm[2]}. Shift Tab to change">${ic(pm[3], 15)}<span>${pm[1]}</span></button><button type="button" class="cz-m" data-pick="model" data-val="${model}" data-eff="${eff}" data-tip="${esc(model)}, ${eff.toLowerCase()} effort. Ctrl Shift M">${czm(model, eff)}</button></span>`;
  const go = o.working ? `<button type="button" class="cz-go is-stop" data-send data-stop title="Stop (Esc)" aria-label="Stop">${ic('stop', 14)}</button>` : `<button type="button" class="cz-go" data-send aria-label="Send">${ic('send', 17)}</button>`;
  return `<div class="cz-w">${o.bar || ''}<div class="cz" data-cmp data-perm="${pm[0]}"><textarea rows="1" aria-label="Message" placeholder="${esc(o.ph || 'Ask for a change')}"></textarea><div class="cz-r"><button type="button" class="ib sm" data-toast="Attach files or a page" aria-label="Attach">${ic('plus', 18)}</button><span class="sp"></span>${ctl}${go}</div></div></div>`;
}
/* ---------- a thread: the chat, and the overview floating beside it ---------- */
function agent(id) {
  const t = byId(id);
  return `<div class="tv"><div class="tv-c"><div class="col scroll" data-col><div class="col-w"><div class="flow">${convo(id)}</div></div></div><button type="button" class="jump" data-jump hidden aria-label="Jump to the latest">${ic('down', 14)}Latest</button>${composer({ model: t.model, eff: t.eff, acc: t.acc, bar: runBar(t), working: t.s === 'working' })}</div>${S.ov ? overview(id) : ''}</div>`;
}
/* ---------- chats ---------- */
const CHAN = [['maya', '2:02 pm', 'Pricing table is in the launch folder. Can a Pilot check the numbers against the plan?'], ['priya', '2:04 pm', '<span class="at">@Writer</span> take a pass at the hero too?'], ['Writer', '2:05 pm', 'On it. I started a thread for the hero copy.', { by: 'Priya', th: 't5' }], ['maya', '2:11 pm', '<span class="at">@Scout</span> can you bench the relay before we launch?'], ['Scout', '2:11 pm', 'Running on linux-01. Numbers in about ten minutes.', { by: 'Maya', th: 't4' }], ['Writer', '2:21 pm', 'Draft of the launch plan is up.', { by: 'Priya', art: 'art_01JF8Z3KQ4' }], ['you', '2:22 pm', 'Thanks both. I will review the hero once Writer is done.']];
const agentCard = (id) => { const t = byId(id); return `<button type="button" class="ac" data-open-thread="${id}">${spin(t.now ? t.now[0] : 'run', 16)}<span><b>${esc(t.t)}</b><i>${MACHINES[t.m].n}</i></span>${tick(t.el)}</button>`; };
const chanMsg = ([k, at, txt, o]) => `<div class="cm" data-msg>${face(k, 30)}<div class="cm-b"><div class="cm-h"><b>${nameOf(k)}</b><i>${at}</i></div><p>${txt}</p>${o && o.th ? agentCard(o.th) : ''}${o && o.art ? artCard(o.art) : ''}</div></div>`;
const ACTIVITY = [['Writer', 'finished the launch plan', '2:21 pm', 'art_01JF8Z3KQ4'], ['Scout', 'is benchmarking the relay on linux-01', '2:11 pm', 't4'], ['Shipper', 'needs you to approve a push', '2:09 pm', 't2'], ['maya', 'joined Stage tabs keyed by ArtifactId', '2:08 pm', 't1'], ['Reviewer', 'found a flaky snapshot on Windows', '2:19 pm', 't11'], ['Maker', 'is at 82% of its budget', '1:58 pm', 't3'], ['Writer', 'started the hero copy', '1:40 pm', 't5']];
/* Pilots are routed from here and from channels, and nowhere else: pick one and its @name goes into the message */
const routeBar = () => `<div class="rt"><span>Route to</span>${['Writer', 'Scout', 'Shipper', 'Reviewer', 'Maker'].map((n) => `<button type="button" class="rt-c" data-route="${n}">${face(n, 16)}${n}</button>`).join('')}</div>`;
function chat(key) {
  const [k, id] = key.split(':'); let body;
  if (k === 'act') return `<div class="col scroll" data-col><div class="col-w"><h2 class="act-h">Activity</h2><div class="act">${ACTIVITY.map(([w, t, at, to]) => `<button type="button" class="act-r" ${to.startsWith('art_') ? `data-go="preview:${to}"` : `data-open-thread="${to}"`}>${face(w, 24)}<span><b>${nameOf(w).split(' ')[0]}</b> ${t}</span><i>${at}</i></button>`).join('')}</div></div></div>${composer({ chat: true, ph: 'Message a Pilot or the workspace', bar: routeBar() })}`;
  if (k === 'chan') body = CHAN.map(chanMsg).join('');
  else if (CAST[id]) body = you('What needs me this afternoon?') + other(id, `Two things. Shipper wants to push ${cmd('v2/stage-tabs')}, and Maker is at 82% of its budget.`, '2:20 pm');
  else body = [['maya', 'Can Writer take the FAQ too?'], ['you', 'Yes. I will hand it the plan doc.'], ['maya', 'Perfect. I am out from 4, Jonas has the launch.']].map(([w, s]) => (w === 'you' ? you(esc(s)) : other(w, esc(s)))).join('');
  const ph = k === 'chan' ? `Message #${id}` : `Message ${nameOf(id).split(' ')[0]}`;
  return `<div class="col scroll" data-col><div class="col-w"><div class="flow">${body}</div></div></div>${composer({ chat: true, ph, bar: routeBar() })}`;
}
