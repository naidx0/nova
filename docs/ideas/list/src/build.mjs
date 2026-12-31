// NOVA=<folder "native" of Nova> node build.mjs : ../final.html, one file that needs nothing else.
import fs from 'node:fs'; import path from 'node:path'; import { fileURLToPath } from 'node:url'
const here = path.dirname(fileURLToPath(import.meta.url)), nova = process.env.NOVA
if (!nova) throw 'Say where Nova is: NOVA=<folder "native"> node build.mjs'
const read = f => fs.readFileSync(path.join(here, f), 'utf8'), icon = f => fs.readFileSync(path.join(nova, 'window/icons', f + '.svg'), 'utf8').trim()
const all = { asks: 'own/cell-asks', done: 'own/cell-done', wrong: 'own/cell-error', cell: 'own/cell', rests: 'own/rests', waits: 'own/cell-waits', limit: 'own/cell-limit', pencil: 'carbon/edit', diff: 'material/difference-outline-sharp', away: 'own/away', macbook: 'own/macbook', studio: 'own/studio', server: 'own/server', folder: 'own/folder', settings: 'own/settings', usage: 'own/usage', hears: 'own/hears', processor: 'own/processor', memory: 'own/memory', disk: 'own/disk',
  plug: 'carbon/plug', inbox: 'carbon/email', find: 'carbon/search', plus: 'carbon/add', x: 'carbon/close', more: 'carbon/overflow-menu-horizontal', split: 'carbon/split-screen', side: 'carbon/open-panel-left', settle: 'phosphor/check', pin: 'phosphor/push-pin', pinned: 'phosphor/push-pin-fill', right: 'phosphor/caret-right-bold', claude: 'claude', send: 'send',
  spark: 'own/who/01-spark', orbit: 'own/who/02-orbit', bloom: 'own/who/03-bloom', wave: 'own/who/04-wave', sun: 'own/who/07-sun', star: 'own/who/09-star', gem: 'own/who/26-gem' }
const signs = Object.fromEntries(Object.entries(all).map(([k, f]) => [k, icon(f)]))
const font = fs.readFileSync(path.join(nova, 'assets/fonts/Geist.woff2')).toString('base64')
const sheets = ['tokens', 'looks', 'look', 'left/left', 'reach/reach', 'top/top', 'foot/foot', 'panes/panes'].map(f => fs.readFileSync(path.join(nova, 'window/src', f + '.css'), 'utf8')).join('\n').replace(/\/\*[\s\S]*?\*\//g, '').replace(/\s*\n\s*/g, '\n')
const SHOWS = [['window', 'In the window'], ['three', 'All three side by side']]
fs.writeFileSync(path.join(here, '../final.html'), `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>The list at the side</title><style>@font-face{font-family:Geist;src:url(data:font/woff2;base64,${font});font-weight:100 900}\n${sheets}\n${read('frame.css')}\n${read('list.css')}</style></head><body><script>const SIGNS=${JSON.stringify(signs)}, SHOWS=${JSON.stringify(SHOWS)}\n${read('data.js')}\n${read('list.js')}\n${read('frame.js')}</script></body></html>\n`)
