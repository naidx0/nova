// node draw.js [name]: reads the signs of the window into signs.js, then makes each picture, or the one with that name.
const { chromium } = require('playwright'); const fs = require('fs'), path = require('path');
const ICONS = path.join(__dirname, '../../../window/icons'), HUGE = path.join(__dirname, '../../../assets/icons');
const SIGNS = {
  mail: 'carbon/email', search: 'carbon/search', plus: 'carbon/add', x: 'carbon/close', chat: 'own/chat-new', sidebar: 'carbon/open-panel-left', settings: 'own/settings', plug: 'carbon/plug', usage: 'own/usage',
  max: 'carbon/checkbox-checked', page: 'own/page', terminal: 'own/terminal', canvas: 'own/canvas', folder: 'own/folder', file: 'carbon/document', check: 'phosphor/check', caret: 'phosphor/caret-down-bold',
  macbook: 'own/macbook', desktop: 'own/desktop', star: 'carbon/star', memory: 'own/memories', library: 'own/library', goal: 'material/checklist-sharp', users: 'material/group-outline-sharp', cell: 'own/cell',
  monitor: 'own/monitor', split: 'carbon/split-screen', claude: 'claude', codex: 'codex', devin: 'devin', linear: 'services/linear', notion: 'services/notion', send: 'send', image: 'carbon/image', time: 'carbon/time',
};
const HUGES = { puzzle: 'puzzle', clip: 'paperclip', mic: 'mic', down: 'arrow-down' };
const PICTURES = [
  ['boxes', 'sheet=boxes', 1180, 0], ['beside', 'sheet=beside', 1440, 0], ['places', 'sheet=places', 1180, 0], ['passwords', 'sheet=passwords', 1180, 0],
  ...['a-1-menu', 'a-2-passwords', 'a-3-done', 'b-1-browser', 'b-2-passwords', 'b-3-file', 'b-4-done'].flatMap(s => [[s + '-1440', 'way=' + s, 1440, 900], [s + '-480', 'way=' + s, 480, 800]]),
];
(async () => {
  const read = (root, all) => Object.entries(all).filter(([, f]) => fs.existsSync(path.join(root, f + '.svg'))).map(([k, f]) => [k, fs.readFileSync(path.join(root, f + '.svg'), 'utf8').trim().replace('<svg ', f.startsWith('services/') ? '<svg fill="currentColor" ' : '<svg ')]);
  fs.writeFileSync(path.join(__dirname, 'signs.js'), 'window.IC=' + JSON.stringify(Object.fromEntries([...read(ICONS, SIGNS), ...read(HUGE, HUGES)]), null, 1) + '\n');
  const only = process.argv[2], b = await chromium.launch();
  for (const [name, q, w, h] of PICTURES.filter(it => !only || it[0].startsWith(only))) {
    const p = await b.newPage({ viewport: { width: w, height: h || 60 }, deviceScaleFactor: 2 });
    p.on('pageerror', e => { console.error(name, e.message); process.exitCode = 1 });
    p.on('requestfailed', r => { console.error(name, 'missing', r.url()); process.exitCode = 1 });
    await p.goto('file://' + __dirname + '/set-up.html?' + q); await p.evaluate('document.fonts.ready'); await p.waitForFunction('window.READY');
    const cut = await p.evaluate(() => [...document.querySelectorAll('.nocut')].filter(n => n.scrollWidth > n.clientWidth + 1).map(n => n.textContent));
    if (cut.length) { console.error(name, 'cut', cut); process.exitCode = 1 }
    await p.screenshot({ path: path.join(__dirname, name + '.png'), fullPage: !h }); await p.close(); console.log(name);
  }
  await b.close();
})();
