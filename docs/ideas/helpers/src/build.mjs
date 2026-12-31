// node build.mjs : one file, ../final.html, that needs nothing else. It needs NOVA=<folder "native" of Nova>, for its signs, letters and colours.
import fs from 'node:fs'; import path from 'node:path'; import { fileURLToPath } from 'node:url'
const here = path.dirname(fileURLToPath(import.meta.url)), nova = process.env.NOVA
if (!nova) throw 'Say where Nova is: NOVA=<folder "native" of Nova> node build.mjs'
const icon = f => fs.readFileSync(path.join(nova, 'window/icons', f + '.svg'), 'utf8').trim(), read = f => fs.readFileSync(path.join(here, f), 'utf8')
const all = { asks: 'own/cell-asks', done: 'own/cell-done', wrong: 'own/cell-error', stopped: 'own/cell-stopped', skipped: 'own/cell-skipped', cell: 'own/cell', macbook: 'own/macbook', tower: 'own/tower', studio: 'own/studio', settings: 'own/settings', usage: 'own/usage', stop: 'own/stop',
  plug: 'carbon/plug', inbox: 'carbon/email', find: 'carbon/search', plus: 'carbon/add', x: 'carbon/close', back: 'carbon/arrow-left', more: 'carbon/overflow-menu-horizontal', side: 'carbon/open-panel-left', list: 'carbon/list', users: 'material/group-outline-sharp', check: 'phosphor/check', right: 'phosphor/caret-right-bold', send: 'send',
  claude: 'claude', codex: 'codex', grok: 'grok', antigravity: 'antigravity', omp: 'omp', devin: 'devin' }
const signs = Object.fromEntries(Object.entries(all).map(([k, f]) => [k, icon(f)])); signs.board = read('board.svg').trim()
const who = fs.readdirSync(path.join(nova, 'window/icons/own/who')).sort().map(f => icon('own/who/' + f.slice(0, -4)))
const font = fs.readFileSync(path.join(nova, 'assets/fonts/Geist.woff2')).toString('base64')
// The colours, sizes and times are those of Nova itself, taken from its two sheets as they are.
const tokens = ['tokens.css', 'looks.css'].map(f => fs.readFileSync(path.join(nova, 'window/src', f), 'utf8')).join('\n').replace(/\/\*[\s\S]*?\*\//g, '').replace(/\s*\n\s*/g, '\n')
fs.writeFileSync(path.join(here, '../final.html'), `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>Helpers</title><style>@font-face{font-family:Geist;src:url(data:font/woff2;base64,${font});font-weight:100 900}\n${tokens}\n${read('frame.css')}\n${read('helpers.css')}</style></head><body><script>const SIGNS=${JSON.stringify(signs)},WHO=${JSON.stringify(who)}\n${read('data.js')}\n${read('helpers.js')}\n${read('frame.js')}</script></body></html>\n`)
