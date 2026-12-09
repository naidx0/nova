const { chromium } = require('playwright');
(async () => {
  const b = await chromium.launch(); const p = await b.newPage({ viewport: { width: 1600, height: 960 }, deviceScaleFactor: 1 });
  const errs = []; p.on('pageerror', (e) => errs.push(e.message)); p.on('console', (m) => { if (m.type() === 'error') errs.push(m.text()); });
  const url = 'file://' + __dirname + '/dist/index.html';
  require('fs').mkdirSync(__dirname + '/shots', { recursive: true });
  const shot = (n, full) => p.screenshot({ path: `${__dirname}/shots/${n}.png`, fullPage: !!full });
  const w = (ms = 260) => p.waitForTimeout(ms);
  for (const mode of process.argv[2] ? [process.argv[2]] : ['light', 'dark']) {
    for (const pg of ['study', 'kit']) { await p.goto('about:blank'); await p.goto(url + '#' + pg + '/' + mode); await w(400); await shot(`${pg}-${mode}`, true); }
    await p.goto('about:blank'); await p.goto(url + '#app/' + mode); await w(500); await shot(`app-${mode}`);
    await p.hover('[data-row=t2] .ar'); await w(); await p.screenshot({ path: `${__dirname}/shots/hover-${mode}.png`, clip: { x: 52, y: 0, width: 300, height: 520 } });
    await p.click('.flow [data-dg=s2]'); await p.click('[data-rb]'); await w(); await shot(`subs-${mode}`);
    await p.click('.flow .wk-h'); await w(); await p.click('.flow .sx[data-go="changes:crates/seq-shell/src/live.rs"]'); await w(); await shot(`changes-${mode}`);
    await p.click('[data-pick=chscope]'); await w(); await shot(`chscope-${mode}`); await p.keyboard.press('Escape');
    await p.click('[data-tools]'); await w();
    await p.click('[data-open-thread=t12]'); await w(); await shot(`long-${mode}`);
    await p.click('[data-open-thread=t2]'); await w(); await shot(`needs-${mode}`);
    await p.click('[data-mn] [data-pick=perm]'); await w(); await shot(`perm-${mode}`); await p.keyboard.press('Escape');
    await p.click('[data-mn] [data-pick=model]'); await w(); await shot(`model-${mode}`); await p.keyboard.press('Escape');
    await p.click('[data-open-thread=t4]'); await w(); await p.click('[data-tools]'); await w(); await shot(`tools-${mode}`); await p.click('.menu [data-add=terminal]'); await w(); await shot(`terminal-${mode}`); await p.click('[data-panel-close]');
    await p.click('.ov [data-pick=where]'); await w(); await shot(`where-${mode}`); await p.keyboard.press('Escape');
    await p.click('.flow .m-you .bub', { button: 'right' }); await w(); await shot(`ctx-${mode}`); await p.keyboard.press('Escape');
    await p.click('[data-shelf=all]'); await p.click('[data-open-thread=t8]'); await w(); await shot(`plan-${mode}`);
    await p.click('[data-rail=work]'); await p.click('[data-open-chat="chan:launch"]'); await w(); await shot(`chan-${mode}`);
    await p.click('[data-view-go=cc]'); await w(); await shot(`cc-${mode}`, true);
    await p.click('[data-cc-tab=agents]'); await w(); await p.click('[data-cc-sel=t4]'); await p.click('[data-cc-sel=t5]'); await w(); await shot(`ccagents-${mode}`);
    await p.click('[data-cc-tab=usage]'); await w(); await shot(`ccusage-${mode}`, true);
    await p.click('[data-cc-tab=activity]'); await w(); await shot(`ccactivity-${mode}`, true);
    await p.click('[data-view-go=artifacts]'); await w(); await shot(`artifacts-${mode}`); await p.click('.lb[data-art-sel=art_01JF8Z3KQ4]'); await w(); await shot(`artside-${mode}`);
    await p.click('[data-view-go=settings]'); await w(); await shot(`settings-${mode}`);
    await p.click('[data-set=general]'); await w(); await shot(`settings-general-${mode}`);
    await p.click('[data-rail=code]'); await p.click('[data-new]'); await w(); await shot(`new-${mode}`);
    await p.keyboard.press('Control+k'); await p.keyboard.type('st'); await w(); await shot(`cmdk-${mode}`); await p.keyboard.press('Escape');
  }
  console.log(errs.length ? 'ERRORS\n' + errs.join('\n') : 'no errors'); await b.close();
})();
