// node phone.js <folder>: the questionnaire and the week inside the phone's own page (crates/nova-road/web), with the phone's letters and 44 points to press.
const { chromium } = require('playwright'), fs = require('fs'), path = require('path');
const root = path.join(__dirname, '../../../..'), web = path.join(root, 'crates/nova-road/web'), out = process.argv[2];
const css = fs.readFileSync(path.join(__dirname, 'nova.css'), 'utf8').replace(/@font-face[^}]*}/, '').replace(':root {', ':host {') + `
  :host { display: block; margin-top: 14px; --name: 500 15px/21px Geist; --interface: 400 15px/21px Geist; --second: 400 13px/18px Geist; --finds: 500 19px/25px Geist; }
  .ask-row { padding: 9px 8px 9px 14px; } .pick, .shows, .counts, .counts i { height: 44px; } .pick, .shows, .counts { border-radius: 22px; } .one-of { height: 44px; border-radius: 22px; } .one-of span { height: 40px; }
  .counts i { width: 42px; } .act { height: 44px; padding: 0 20px; } .sends { margin-top: 12px; } .number { grid-template-columns: 1fr 56px 86px; column-gap: 9px; padding: 9px 16px; } .number .small-line { width: 56px; }`;
const facts = `
  \${head('Before I begin')}\${ask([
    { asks: 'Which boxes?', why: 'Nine of ten orders were for these two', kind: 'any', of: ['Small (€18)', 'Family (€32)', 'Office (€58)'], is: ['Small', 'Family'] },
    { asks: 'Order until', why: 'The post needs four days before Easter', kind: 'day', is: 'Sat 20 March' },
    { asks: 'How many at most?', why: 'You packed 104 last year', kind: 'number', is: 120 },
    { asks: 'How do they get them?', why: 'Last year four of ten were picked up', kind: 'one', of: ['Pick up', 'By post', 'Both'], is: 'Both' },
    { asks: 'A picture for the top', why: "Without one I take last year's", kind: 'file', is: '' }])}
  <div class="sends"><span>Leave open what you do not know.</span>\${act('Send', 'main')}</div>`;
const days = [['Mon', 142, 128], ['Tue', 131, 125], ['Wed', 158, 139], ['Thu', 171, 150], ['Fri', 204, 188], ['Sat', 286, 221], ['Sun', 148, 156]];
const one = (name, is, more, old, where, sign) => `<div class="number"><span>${name}</span><b>${is}</b><p>${more}</p>\${small([${old}])}\${from('${where}', '${sign}')}</div>`;
const weekly = `<div class="part"><div class="numbers">${one('Orders', '1,240', '12% more', [1012, 1060, 1031, 1088, 1107, 1240], 'till.csv', 'file')}${one('Taken in', '€27,480', '8% more', [22, 23, 22.6, 24.1, 25.4, 27.5], 'till.csv', 'file')}${one('Sent back', '18', '11 fewer', [24, 31, 27, 25, 29, 18], 'Inbox, 18 letters', 'letter')}</div></div>
  <div class="part">\${head('Orders a day', '<span class="key"><i style="background:var(--gauge)"></i>This week</span><span class="key"><i style="background:var(--beside)"></i>Before</span>')}
  \${columns({ wide: WIDE, high: 214, most: 300, about: 5, names: ${JSON.stringify(days.map(it => it[0]))}, is: ${JSON.stringify(days.map(it => it[1]))}, was: ${JSON.stringify(days.map(it => it[2]))} })}
  <div class="graph-foot">\${from('till.csv, read at 8:02')}\${from('As a table', 'table')}</div></div>`;
const TALKS = {
  1: ['Make a page where people can order our Easter boxes.', "<p>I looked at last year's orders and at the price sheet. Five things only you can say, so I filled in what I would take.</p>", facts],
  3: ['How did the week go?', '<p><strong>A good week, Saturday most of all.</strong> On Sunday the card reader was down for two hours, which cost about €300.</p>', weekly],
};
(async () => {
  const b = await chromium.launch(); fs.mkdirSync(out, { recursive: true });
  for (const [n, [me, says, part]] of Object.entries(TALKS)) {
    const p = await b.newPage({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true, deviceScaleFactor: 2, bypassCSP: true });
    p.on('pageerror', e => { console.error(n, e.message); process.exitCode = 1; });
    await p.route('**/*', r => {
      const f = new URL(r.request().url()).pathname.slice(1) || 'index.html';
      if (f === 'client.mjs') return r.fulfill({ contentType: 'text/javascript', body: '' });
      if (f === 'dots.mjs') return r.fulfill({ contentType: 'text/javascript', body: ['mark', 'icons'].map(it => fs.readFileSync(path.join(root, 'docs/ideas/third', it + '.js'), 'utf8')).join('\n') + "\nexport {ICONS,mark}; export const CELL='', WHO=[], INKS=[]" });
      const file = [path.join(web, f), path.join(root, 'assets', f), path.join(root, 'assets/fonts', f), ...['own', 'carbon'].map(kit => path.join(root, 'window/icons', kit, f.split('/').pop()))].find(it => fs.existsSync(it) && fs.statSync(it).isFile());
      return file ? r.fulfill({ path: file }) : r.abort();
    });
    await p.goto('http://localhost/');
    for (const it of ['signs.js', 'draw.js']) await p.addScriptTag({ path: path.join(__dirname, it) });
    const left = await p.evaluate(async ([me, says, part, css, chip]) => {
      const { talk } = await import('./talk.mjs'), by = id => document.getElementById(id);
      by('pair').hidden = true; document.querySelector('main').hidden = by('rows').hidden = false; by('title').textContent = 'Talk'; by('reach').textContent = 'Here';
      talk({ current: 'a', reach: 'Here', rows: [{ id: '0', text: me, by: 'you' }, { id: '1', html: [says, '<div id="shape"></div>'] }], owner: true }, {}, () => {}, () => {}, true);
      await document.fonts.ready;
      const at = by('shape'), WIDE = Math.floor(at.getBoundingClientRect().width), make = Function('WIDE', 'return `' + part + '`');
      at.attachShadow({ mode: 'open' }).innerHTML = `<style>${css}</style><div class="narrow part">${make(WIDE)}</div>`;
      return Math.round(by('history').getBoundingClientRect().bottom - at.getBoundingClientRect().bottom);
    }, [me, says, part, css]);
    await p.waitForTimeout(150); await p.screenshot({ path: path.join(out, n + '.png') }); await p.close(); console.log(n, 'room left under it:', left);
  }
  await b.close();
})();
