/* The v2 scenes and the frameless window the Round 18 scripts share (shoot18_app.cjs, dump18_elements.cjs,
   hover18.cjs). Each id is V2Scene::id. A drive takes `click` and the page.
   v2-pr-solo shares the PR summary with v2-pr: the prototype always shows Pilots and pr-bot, and has no solo
   workspace to drive. */
const SCENES = [
  ['v2-new', async (click) => { await click('[data-quick18]'); await click('.menu [data-new]'); }],
  ['v2-threads', async () => {}],
  ['v2-pr', async (click) => { await click('.ll [data-row="t1"] .ar-pr18'); }],
  ['v2-pr-timeline', async (click) => { await click('.ll [data-row="t1"] .ar-pr18'); await click('.pv18-tabs [data-pv18-tab="timeline"]'); await click('[data-pv18-check="rust-windows"]'); }],
  ['v2-pr-code', async (click) => { await click('.ll [data-row="t1"] .ar-pr18'); await click('.pv18-tabs [data-pv18-tab="code"]'); }],
  ['v2-pr-solo', async (click) => { await click('.ll [data-row="t1"] .ar-pr18'); }],
  ['v2-agent-comms', async (click) => { await click('[data-mn] [data-relay18="r1"] [data-relay-who="s1"]'); }],
  ['v2-picker', async (click) => { await click('[data-mn] .c18-me'); await click('.menu [data-mp18-more]'); await click('.menu [data-model17="Opus 5.5"]'); }],
  ['v2-workspace', async (click) => { await click('[data-rail-el] [data-rail=work]'); }],
  ['v2-cc', async (click) => { await click('[data-rail-el] [data-view-go=cc]'); }],
  ['v2-cc-machines', async (click) => { await click('[data-rail-el] [data-view-go=cc]'); await click('[data-cc-tab=machines]'); }],
  ['v2-cc-memory', async (click) => { await click('[data-rail-el] [data-view-go=cc]'); await click('[data-cc-tab=memory]'); await click('[data-mem-scope=personal]'); }],
  /* Round 18 lists pull requests only in Tools (`prList`). The Command Center's PRs tab is composed of Round 18's own
     parts: the bar with a PRs tab after Usage, lit; under the head one section (`.c16-sec`, `sh16`'s markup) holding,
     in the PR body's column (`.pv18-b`, which stretches the rows as the Tools pane does), the repo's `.pv18-h` head and
     the Tools list's own `.pv18-pl` rows of Round 18's PRS, taken from the page. */
  ['v2-cc-prs', async (click, page) => {
    await click('[data-tools]');
    await click('[data-tools-plus18]');
    await click('[data-add="prs"]');
    const rows = await page.evaluate(() => [...document.querySelectorAll('.pv18-lst .pv18-pl[data-pr18]')].map((r) => r.outerHTML).join(''));
    await click('[data-rail-el] [data-view-go=cc]');
    await page.evaluate((rows) => {
      const cc = document.querySelector('.cc16');
      const nav = cc.querySelector('.ccs');
      const usage = nav.querySelector('[data-cc-tab="usage"]');
      const tab = usage.cloneNode(false);
      tab.dataset.ccTab = 'prs';
      tab.textContent = 'PRs';
      nav.querySelectorAll('button').forEach((b) => b.setAttribute('aria-selected', 'false'));
      tab.setAttribute('aria-selected', 'true');
      usage.after(tab);
      const top = cc.querySelector('.cc-top');
      while (top.nextSibling) top.nextSibling.remove();
      const n = String(PRS.length);
      top.insertAdjacentHTML('afterend', `<section class="c16-sec"><div class="c16-sh"><h2>Pull requests</h2><span>${n}</span><span class="sp"></span></div><div class="pv18-b"><h4 class="pv18-h"><span>acme/nova</span><span class="num">${n}</span></h4>${rows}</div></section>`);
    }, rows);
  }],
  ['v2-customize', async (click) => { await click('[data-rail-el] [data-view-go=customize]'); }],
  ['v2-settings', async (click) => { await click('[data-rail-el] [data-view-go=settings]'); }],
  ['v2-avatar', async (click) => { await click('[data-avatar]'); }],
  ['v2-project-menu', async (click) => { await click('[data-quick18]'); await click('.menu [data-new]'); await click('[data-mn] [data-pick="newrepo"]'); }],
  ['v2-projects', async (click) => { await click('.lh [data-pick="view"]'); await click('.menu [data-pick-by="project"]'); await click('[data-quick18]'); await click('.menu [data-new]'); }],
  /* The clone card opens over the new thread, under the sheet scrim. Round 18 draws no clone card, so the reference is
     the new thread under Round 18's own scrim (`.shb`): without it every pixel of the light frame differs. */
  ['v2-clone', async (click, page) => {
    await click('[data-quick18]');
    await click('.menu [data-new]');
    await page.evaluate(() => {
      const w = document.createElement('div');
      w.className = 'sheet-w';
      w.innerHTML = '<div class="shb"></div>';
      document.body.appendChild(w);
    });
  }],
  /* Round 18's Launch Plan open in Tools: the app goes to an artifact by a `data-go="preview:<id>"` press, which no
     control of the open thread carries, so the press is made on a stand-in that leaves before the shot. */
  ['v2-artifact', async (click, page) => {
    await page.evaluate(() => {
      const b = document.createElement('button');
      b.id = 'x-art';
      b.dataset.go = 'preview:art_01JF8Z3KQ4';
      document.querySelector('[data-mn]').appendChild(b);
    });
    await click('#x-art');
    await page.evaluate(() => { const b = document.getElementById('x-art'); if (b) b.remove(); });
  }],
  ['v2-artifacts', async (click) => { await click('[data-rail-el] [data-view-go=artifacts]'); }],
];

const FRAME_CSS = `
.x-bar, .x-toast { display: none !important; }
html, body { margin: 0; height: 100%; overflow: hidden; }
#x-main { min-height: 100vh; }
.app { height: 100vh !important; min-height: 0 !important; }
*, *::before, *::after { animation: none !important; transition: none !important; }
`;

/* SCENES18=v2-cc,v2-cc-prs drives only those scenes (every script shares this list). */
const ONLY = process.env.SCENES18 ? process.env.SCENES18.split(',') : null;

module.exports = { SCENES: ONLY ? SCENES.filter(([id]) => ONLY.includes(id)) : SCENES, FRAME_CSS, W: 1404, H: 864 };
