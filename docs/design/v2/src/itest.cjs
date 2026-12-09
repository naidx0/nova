const { chromium } = require('playwright');
(async () => {
  const b = await chromium.launch(); const p = await b.newPage({ viewport: { width: 1600, height: 960 } });
  p.setDefaultTimeout(4000); p.on('dialog', (d) => d.accept('Renamed'));
  const errs = []; p.on('pageerror', (e) => errs.push(e.message));
  await p.goto('file://' + __dirname + '/dist/index.html#app/light'); await p.waitForTimeout(300);
  const ok = []; const t = async (n, f) => { try { const r = await f(); ok.push((r === false || r === null || r === undefined ? 'FAIL ' : 'ok   ') + n); } catch (e) { ok.push('FAIL ' + n + ': ' + e.message.split('\n').filter((l) => /intercepts|resolved|not stable|waiting for loc/.test(l)).slice(0, 3).join(' ; ')); } };
  const tool = () => p.getAttribute('[data-pnl]', 'data-tool');
  const panelOn = () => p.getAttribute('[data-app=n]', 'data-panel-on');
  const ev = (f, a) => p.evaluate(f, a);
  /* the thread view: overview beside the chat, panel only for tools */
  await t('a thread opens with the panel closed', async () => (await panelOn()) === 'off' && (await tool()) === '');
  await t('the overview floats beside the chat: environment, context, usage, running', async () => (await p.$$eval('[data-mn] .ov .oc', (x) => x.map((e) => e.dataset.card).join())).startsWith('env,ctx,use,run'));
  await t('the overview has no plan card', async () => !(await p.$('[data-mn] .ov [data-card=plan]')));
  await t('running shows three sub-agents, then more', async () => (await p.$$('[data-card=run] [data-go^="agent:"]')).length === 3 && /1 more/.test(await p.textContent('[data-card=run] .or-more')));
  await t('no sub-agent tab bar', async () => !(await p.$('.stabs')));
  await t('no follow, pause or run-on buttons on screen', async () => !(await p.$('[data-follow]')) && !(await p.$('.tb-run')) && !(await p.$('.tb [data-act=pause]')));
  await t('the tools button opens a tools menu, a tool opens the panel', async () => { await p.click('[data-tools]'); await p.click('.menu [data-add=terminal]'); return (await panelOn()) === 'on' && (await tool()) === 'terminal' && (await p.getAttribute('[data-tools]', 'aria-pressed')) === 'true'; });
  await t('the tools button closes the panel, then reopens the last tool', async () => { await p.click('[data-tools]'); const off = await panelOn(); await p.click('[data-tools]'); return off === 'off' && (await tool()) === 'terminal'; });
  await t('closing the last tab closes the panel', async () => { await p.click('[data-tab-close=terminal]'); return (await panelOn()) === 'off'; });
  /* the conversation */
  await t('sub-agents are rows in the chat with Pilot faces', async () => (await p.$$('.flow .dg-i')).length === 4 && (await p.$$('.flow .dg-r .pf')).length === 4);
  await t('a sub-agent opens in place', async () => { await p.click('.flow [data-dg=s2]'); return (await p.getAttribute('.flow [data-dg=s2]', 'aria-expanded')) === 'true' && !!(await p.$('.flow .dg-i.is-open [data-sc-stop=s2]')); });
  await t('the overview sub-agent link opens it in the chat', async () => { await p.click('.flow [data-dg=s2]'); await p.click('[data-card=run] [data-go="agent:s3"]'); return (await p.getAttribute('.flow [data-dg=s3]', 'aria-expanded')) === 'true'; });
  await t('people and other agents speak in bubbles on the left', async () => (await p.$$('.flow .m-oth .bub')).length === 2);
  await t('a live run shows its last step and the line happening now', async () => (await p.$$('.flow .wk.is-live > .sx')).length === 2 && !!(await p.$('.flow .wk.is-live .sx.is-now .shim')));
  await t('the plan bar sits on the composer and opens to one row per step', async () => { await p.click('[data-rb]'); const rows = await p.$$eval('.rb-l li', (x) => x.map((li) => { const a = li.querySelector('.plan-s').getBoundingClientRect(); const c = li.querySelector('.rb-s').getBoundingClientRect(); return Math.abs(a.top + a.height / 2 - (c.top + c.height / 2)) < 2 && c.left > a.right; })); return rows.length === 7 && rows.every(Boolean); });
  await t('a plan step in the bar opens Plan with the step lit', async () => { await p.click('.rb-l .rb-s[data-go="plan:3"]'); return (await tool()) === 'plan' && !!(await p.$('.pe li[data-i="3"].is-hl')); });
  await t('a plan step can be renamed in place', async () => { await p.click('.pe [data-step-t="p1:5"]'); await p.keyboard.press('End'); await p.keyboard.type(' twice'); await p.keyboard.press('Enter'); return (await ev(() => PLANS.p1.steps[5][0])) === 'Run the native suite twice'; });
  await t('right-click a plan step: move it down', async () => { const a = await ev(() => PLANS.p1.steps[1][0]); await p.click('.pe li[data-i="1"]', { button: 'right' }); await p.click('.menu [data-step-mv="p1:1:1"]'); return (await ev(() => PLANS.p1.steps[2][0])) === a; });
  await t('a file step opens Files at that file', async () => { await p.click('.flow .wk-h'); await p.click('.flow .sx[data-go="files:native/scenes/src/chat/items.rs"]'); return (await tool()) === 'files' && (await p.getAttribute('.fs-r[aria-current=true]', 'data-go')) === 'files:native/scenes/src/chat/items.rs'; });
  await t('an edit step opens Changes with that file open', async () => { await p.click('.flow .sx[data-go="changes:crates/seq-shell/src/live.rs"]'); return (await tool()) === 'changes' && (await p.$$('.cf.is-open')).length === 1 && (await p.textContent('.cf.is-open .cf-n')) === 'live.rs' && (await p.$$('.cf.is-open .hl')).length === 6; });
  await t('changes: one file open at a time', async () => { await p.click('.cf:not(.is-open) [data-ch]'); return (await p.$$('.cf.is-open')).length === 1; });
  await t('changes: the scope menu', async () => { await p.click('[data-pick=chscope]'); await p.click('.menu [data-pick-scope="Latest turn"]'); return /Latest turn/.test(await p.textContent('[data-pick=chscope]')); });
  await t('right-click a file: show its changes', async () => { await p.click('[data-tab=files]'); await p.click('.fs-r[data-file="docs/CORE-API.md"]', { button: 'right' }); return !!(await p.$('.menu [data-ctx=filediff]')) && (await p.keyboard.press('Escape'), true); });
  await t('right-click a message: copy, reply, fork', async () => { await p.click('.flow .m-oth .bub', { button: 'right' }); const a = await p.$$eval('.menu [data-ctx]', (x) => x.map((e) => e.dataset.ctx).join()); await p.keyboard.press('Escape'); return a === 'msgcopy,msgquote,msgfork'; });
  await t('thought opens to its words', async () => { await p.click('.flow .th-h'); return (await p.getAttribute('.flow .th-h', 'aria-expanded')) === 'true'; });
  /* the composer */
  await t('permission and model are one group without chevrons', async () => !!(await p.$('[data-mn] .cz-g .cz-p + .cz-d + .cz-m')) && !(await p.$('[data-mn] .cz-g .ic + .ic')));
  await t('Claude threads show Claude Code\'s modes', async () => { await p.click('[data-mn] .cz-p'); const ks = await p.$$eval('.menu [data-pick-perm]', (x) => x.map((e) => e.dataset.pickPerm).join()); await p.keyboard.press('Escape'); return ks === 'ask,edits,plan,auto,full'; });
  await t('Shift Tab cycles the provider\'s modes and skips Bypass', async () => { await p.click('[data-mn] textarea'); const seq = []; for (let i = 0; i < 4; i++) { await p.keyboard.press('Shift+Tab'); seq.push(await p.getAttribute('[data-mn] .cz-p', 'data-val')); } return seq.join() === 'edits,plan,auto,ask'; });
  await t('switching to a Codex model brings Codex\'s modes', async () => { await p.click('[data-mn] .cz-m'); await p.click('.menu [data-mm-prov=codex]'); await p.click('.menu [data-pick-model="GPT-5.5"]'); await p.click('[data-mn] .cz-p'); const ks = await p.$$eval('.menu [data-pick-perm]', (x) => x.map((e) => e.dataset.pickPerm).join()); await p.keyboard.press('Escape'); return ks === 'readonly,ask,auto,full'; });
  await t('a routed model gets Nova\'s approvals', async () => { await p.click('[data-mn] .cz-m'); await p.click('.menu [data-mm-prov=xai]'); await p.click('.menu [data-pick-model="Grok Build 0.1"]'); await p.click('[data-mn] .cz-p'); const ks = await p.$$eval('.menu [data-pick-perm]', (x) => x.map((e) => e.dataset.pickPerm).join()); await p.keyboard.press('Escape'); return ks === 'ask,edits,full' && (await ev(() => byId('t1').model)) === 'Grok Build 0.1'; });
  await t('the usage card follows the model\'s provider', async () => !(await p.$('[data-card=use]')) || /xAI/.test(await p.textContent('[data-card=use] .oc-h')));
  await t('Ctrl Shift M opens the model picker', async () => { await p.click('[data-mn] textarea'); await p.keyboard.press('Control+Shift+M'); const o = !!(await p.$('.menu.mm')); await p.keyboard.press('Escape'); return o; });
  await t('typing while it works queues a ghost with Steer now', async () => { await p.fill('[data-mn] textarea', 'also bump the version'); await p.keyboard.press('Enter'); return !!(await p.$('.m-you.is-ghost [data-steer]')); });
  await t('Steer now delivers the queued message', async () => { await p.click('[data-steer]'); return !(await p.$('.m-you.is-ghost')); });
  /* the list */
  await t('the list has Pinned, Active and Settled sections', async () => (await p.$$eval('.ll .grp-h > span:first-child', (x) => x.map((e) => e.textContent).join())) === 'Pinned,Active,Settled');
  await t('a live thread is a card, a settled one a slim line', async () => !!(await p.$('[data-row=t4] .ar.card .ar-0 .ar-p')) && (await p.$$('.ll .ar.card .pf')).length === 0);
  await t('hover fades the status and shows Pin, Settle, More', async () => { await p.hover('[data-row=t5] .ar'); await p.waitForTimeout(260); const st = await p.$eval('[data-row=t5] .ar-s .st', (e) => +getComputedStyle(e).opacity); const x = await p.$eval('[data-row=t5] .ar-x', (e) => +getComputedStyle(e).opacity); return st === 0 && x === 1 && (await p.$$('[data-row=t5] .ar-x .ib')).length === 3; });
  await t('hover Pin moves the thread to Pinned', async () => { await p.click('[data-row=t5] [data-act=pin]'); return (await p.$$eval('.ll .grp:first-child [data-row]', (x) => x.map((e) => e.dataset.row))).includes('t5'); });
  await t('hover Settle moves it to the Settled shelf', async () => { await p.hover('[data-row=t6] .ar'); await p.click('[data-row=t6] [data-act=settle]'); await p.click('[data-shelf=all]'); return (await ev(() => byId('t6').s)) === 'settled' && !!(await p.$('[data-row=t6] .ar.slim')); });
  await t('the row menu has the app\'s actions', async () => { await p.click('.ar-w[data-row=t4] .ar', { button: 'right' }); const acts = await p.$$eval('.menu [data-act]', (x) => x.map((e) => e.dataset.act).join()); await p.keyboard.press('Escape'); return ['rename', 'pin', 'unread', 'fork', 'pause', 'stop', 'move', 'copyid', 'settle', 'delete'].every((a) => acts.includes(a)); });
  await t('Run on from the overview moves the thread', async () => { await p.click('[data-open-thread=t4]'); await p.click('.ov [data-pick=where]'); await p.click('.menu [data-pick-where=mini]'); return (await ev(() => byId('t4').m)) === 'mini'; });
  await t('View: by project', async () => { await p.click('[data-pick=view]'); await p.click('[data-pick-by=project]'); const h = await p.$$eval('.ll .grp-h > span:first-child', (x) => x.map((e) => e.textContent)); await p.click('[data-pick=view]'); await p.click('[data-pick-by=active]'); return h.includes('nova-site'); });
  await t('approve settles the ask and the rail count drops', async () => { await p.click('[data-open-thread=t2]'); const n = +(await p.textContent('[data-needs-n]')); await p.click('[data-decide=allow]'); return !!(await p.$('.ask.is-done')) && +(await p.textContent('[data-needs-n]')) === n - 1; });
  await t('Esc in an empty composer interrupts the run', async () => { await p.click('[data-open-thread=t4]'); await p.click('[data-mn] textarea'); await p.keyboard.press('Escape'); return (await ev(() => byId('t4').s)) === 'paused'; });
  /* Command Center */
  await t('Command Center: four numbers and what needs you', async () => { await p.click('[data-view-go=cc]'); return (await p.$$('.kp')).length === 4 && (await p.$$('.cc-nc')).length >= 1; });
  await t('a KPI opens the threads table filtered', async () => { await p.click('.kp[data-cc-f=working]'); return (await p.getAttribute('.fchip[data-cc-f=working]', 'aria-pressed')) === 'true' && (await p.$$eval('.ct tbody tr', (x) => x.every((r) => r.classList.contains('is-working')))); });
  await t('bulk pause applies to the selected', async () => { await p.check('[data-cc-sel=t5]'); await p.check('[data-cc-sel=t12]'); await p.click('[data-bulk=pause]'); return (await ev(() => [byId('t5').s, byId('t12').s].join())) === 'paused,paused'; });
  await t('usage tab has windows, 7 days and models', async () => { await p.click('[data-cc-tab=usage]'); return (await p.$$('.cc-card .um')).length === 4 && (await p.$$('.sb-c')).length === 7; });
  /* artifacts and settings */
  await t('artifacts is a library of thumbnails', async () => { await p.click('[data-view-go=artifacts]'); return (await p.$$('.lib .lb .lb-s')).length === 4; });
  await t('picking one opens it beside the library', async () => { await p.click('.lb[data-art-sel=art_01JF91C2XP]'); return (await p.textContent('.al-p .pn-t')) === 'Pricing toggle' && (await p.getAttribute('.lb[data-art-sel=art_01JF91C2XP]', 'aria-pressed')) === 'true'; });
  await t('right-click an artifact: open, rename, copy, download, delete', async () => { await p.click('.lb[data-art-sel=art_01JF8Z3KQ4]', { button: 'right' }); const a = await p.$$eval('.menu [data-ctx]', (x) => x.map((e) => e.dataset.ctx).join()); await p.keyboard.press('Escape'); return a === 'artopen,artrename,artcopy,artdl,artdel'; });
  await t('Follow and the overview live in Settings', async () => { await p.click('[data-view-go=settings]'); await p.click('[data-set=general]'); const f = !!(await p.$('[data-set-t=follow]')); await p.click('[data-set=appearance]'); await p.click('[data-set-t=ov]'); await p.click('[data-rail=code]'); return f && !(await p.$('[data-mn] .ov')); });
  await t('settings theme switches to dark', async () => { await p.click('[data-view-go=settings]'); await p.click('[data-set-t=ov]'); await p.click('[data-set-s=theme][data-v=dark]'); const d = await p.getAttribute('html', 'data-mode'); await p.click('[data-set-s=theme][data-v=light]'); return d === 'dark'; });
  await t('Security lists each provider\'s modes', async () => { await p.click('[data-set=security]'); return (await p.$$('.set-h')).length === 3; });
  await t('search jumps to Usage', async () => { await p.keyboard.press('Control+k'); await p.keyboard.type('usage'); await p.click('.ck-i[data-ck="cc:usage"]'); return (await p.getAttribute('[data-app=n]', 'data-view')) === 'cc' && !!(await p.$('.sb')); });
  /* kit */
  await t('icons are Phosphor', async () => { await p.click('[data-p=kit]'); return (await p.$$eval('.k-ic svg', (x) => x.every((s) => s.getAttribute('viewBox') === '0 0 256 256'))); });
  await t('Pilots are drawn from their shapes', async () => (await p.$$('.k-pl .pf svg path[mask]')).length >= 27);
  await t('the ring has 28 dots and no sheet behind them', async () => (await p.$$('.k-sp .spn-ring .l')).length === 28 && (await p.$$('.spn .u, .oxm .u')).length === 0);
  await t('spinners carry oxyn geometry', async () => (await p.$$('.k-sp .spn-arc g')).length === 3);
  await t('no middle dots in the page', async () => !(await p.content()).includes('\u00B7'));
  console.log(ok.join('\n')); console.log(errs.length ? 'ERRORS\n' + errs.join('\n') : 'no page errors');
  console.log(ok.filter((x) => x.startsWith('ok')).length + ' of ' + ok.length + ' pass'); await b.close();
})();
