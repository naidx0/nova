// The signs of Nova, read from `window/icons` by `node icons.js`, which writes `signs.js` beside it.
const fs = require('fs'), path = require('path'), at = path.join(__dirname, '../../../window/icons')
const all = {
  asks: 'own/cell-asks', done: 'own/cell-done', wrong: 'own/cell-error', cell: 'own/cell', rests: 'own/rests', away: 'own/away',
  macbook: 'own/macbook', studio: 'own/studio', server: 'own/server', mini: 'own/mini', phone: 'own/phone', folder: 'own/folder', chat: 'own/chat',
  settings: 'own/settings', usage: 'own/usage', processor: 'own/processor', memory: 'own/memory', disk: 'own/disk', hears: 'own/hears',
  plug: 'carbon/plug', inbox: 'carbon/email', find: 'carbon/search', plus: 'carbon/add', check: 'carbon/checkmark', x: 'carbon/close',
  more: 'carbon/overflow-menu-horizontal', split: 'carbon/split-screen', users: 'material/group-outline-sharp', settle: 'phosphor/check',
  pin: 'phosphor/push-pin', pinned: 'phosphor/push-pin-fill', right: 'phosphor/caret-right-bold', claude: 'claude', send: 'send',
  spark: 'own/who/01-spark', orbit: 'own/who/02-orbit', wave: 'own/who/04-wave', sun: 'own/who/07-sun',
}
const out = Object.fromEntries(Object.entries(all).map(([k, f]) => [k, fs.readFileSync(path.join(at, f + '.svg'), 'utf8').trim()]))
fs.writeFileSync(path.join(__dirname, 'signs.js'), 'const SIGNS = ' + JSON.stringify(out, null, 1) + '\n')
