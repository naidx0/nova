// Nova icon set, round seven: Lucide's crisp geometry at stroke 1.5, with our own drawn glyphs for the places that
// carry the product's identity (rail, board, bot, home, artifacts). Plus a comparison sheet of three sets.
const path = require('path'), fs = require('fs');
const L = require(path.join(__dirname, '../r6/npm/node_modules/@iconify-json/lucide/icons.json'));
const HG = require(path.join(__dirname, '../r6/npm/node_modules/@iconify-json/hugeicons/icons.json'));
const PH = path.join(__dirname, '../r4/npm/node_modules/@phosphor-icons/core/assets/regular');
const M = { trash: 'trash', download: 'download', minus: 'minus', search: 'search', new: 'square-pen', team: 'users', laptop: 'laptop', server: 'server', monitor: 'monitor', branch: 'git-branch', pr: 'git-pull-request', merge: 'git-merge', commit: 'git-commit-horizontal', diff: 'git-compare', folder: 'folder', file: 'file', settings: 'settings', plan: 'list-checks', todo: 'list-todo', sidebar: 'panel-left', sidebarr: 'panel-right', hash: 'hash', at: 'at-sign', plus: 'plus', send: 'arrow-up', mic: 'mic', attach: 'paperclip', down: 'chevron-down', right: 'chevron-right', left: 'chevron-left', up: 'chevron-up', back: 'arrow-left', x: 'x', check: 'check', checkc: 'circle-check', alert: 'circle-exclamation-point', more: 'ellipsis', stop: 'square', pin: 'pin', archive: 'archive', copy: 'copy', share: 'share', popout: 'arrow-up-right', expand: 'maximize-2', collapse: 'minimize-2', history: 'rotate-ccw-clock', clock: 'clock', eye: 'eye', terminal: 'square-terminal', browser: 'globe', info: 'info', sidechat: 'message-circle', tasks: 'network', traces: 'chart-gantt', lock: 'lock', shield: 'shield', shieldc: 'shield-check', zap: 'zap', user: 'user', edit: 'pencil', sun: 'sun', moon: 'moon', html: 'code-xml', react: 'atom', md: 'file-text', csv: 'sheet', table: 'table', sparkles: 'sparkles', refresh: 'refresh-cw', list: 'list', sort: 'arrow-up-down', filter: 'list-filter', repo: 'book-marked', worktree: 'git-fork', context: 'gauge', cloud: 'cloud', globe: 'globe', link: 'link', cpu: 'cpu', rocket: 'rocket', fork: 'git-fork', think: 'brain', read: 'file-search', run: 'play', test: 'flask-conical', tag: 'tag', calendar: 'calendar', activity: 'activity', bell: 'bell', keyboard: 'keyboard', chev: 'chevron-down', checkpoint: 'flag', summary: 'notebook-text', undo: 'undo-2', hourglass: 'hourglass', image: 'image', slash: 'slash', doc: 'file-text', pause: 'pause', play: 'play', move: 'arrow-right-left', queue: 'list-ordered', chart: 'chart-column', log: 'scroll-text', sliders: 'sliders-horizontal', key: 'key-round', plug: 'plug', palette: 'palette', preview: 'app-window', changes: 'file-diff', write: 'file-pen-line', web: 'globe', handoff: 'forward', layers: 'layers', usage: 'chart-no-axes-column', money: 'circle-dollar-sign', model: 'box', speed: 'gauge', planmode: 'map', bolt: 'zap', esc: 'corner-down-left', star: 'star', external: 'external-link', grip: 'grip-vertical', mail: 'mail', people: 'contact', computer: 'monitor-smartphone' };
const svg = (body) => `<svg viewBox="0 0 24 24">${body.replace(/stroke-width="2"/g, 'stroke-width="1.5"')}</svg>`;
const G = (inner) => `<g fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.5">${inner}</g>`;
/* our own: square geometry, corners of 3, round caps */
const OWN = {
  code: G('<rect x="3" y="4" width="18" height="16" rx="3.5"/><path d="M7.5 10l2.5 2-2.5 2"/><path d="M12.5 14.5h4"/>'),
  chat: G('<path d="M4 6.5A2.5 2.5 0 0 1 6.5 4h8A2.5 2.5 0 0 1 17 6.5v5a2.5 2.5 0 0 1-2.5 2.5H9l-3.5 3v-3H6.5"/><path d="M17 9h.5A2.5 2.5 0 0 1 20 11.5v5A2.5 2.5 0 0 1 17.5 19H17v2.5L14 19h-2.5A2.5 2.5 0 0 1 9.5 17"/>'),
  cc: G('<rect x="3.5" y="3.5" width="7.5" height="9" rx="2"/><rect x="13" y="3.5" width="7.5" height="5" rx="2"/><rect x="13" y="10.5" width="7.5" height="10" rx="2"/><rect x="3.5" y="14.5" width="7.5" height="6" rx="2"/>'),
  inbox: G('<path d="M3.5 13.5V7A3 3 0 0 1 6.5 4h11a3 3 0 0 1 3 3v6.5"/><path d="M3.5 13.5h4.5l1.5 2.5h5l1.5-2.5h4.5V17a3 3 0 0 1-3 3h-11a3 3 0 0 1-3-3z"/>'),
  artifact: G('<rect x="3.5" y="4" width="17" height="16" rx="3"/><path d="M3.5 8.5h17"/><path d="M8 13h4"/><path d="M8 16h8"/>'),
  home: G('<path d="M3.5 10.2 12 3.8l8.5 6.4V17a3 3 0 0 1-3 3h-11a3 3 0 0 1-3-3z"/><path d="M9.5 20v-4.5a2.5 2.5 0 0 1 5 0V20"/>'),
  bot: G('<rect x="4" y="7.5" width="16" height="12" rx="3.5"/><path d="M12 7.5V4.5"/><path d="M9.5 12.5v2"/><path d="M14.5 12.5v2"/><path d="M2 12v3"/><path d="M22 12v3"/>'),
  agents: G('<rect x="3" y="3" width="8" height="8" rx="2.5"/><rect x="13" y="3" width="8" height="8" rx="2.5"/><rect x="3" y="13" width="8" height="8" rx="2.5"/><path d="M17 14v6"/><path d="M14 17h6"/>'),
};
const out = {};
for (const [k, n] of Object.entries(M)) { const ic = L.icons[n]; if (!ic) { console.log('missing lucide', k, n); continue; } out[k] = svg(ic.body); }
for (const [k, b] of Object.entries(OWN)) out[k] = svg(b);
fs.writeFileSync(path.join(__dirname, 'icons.json'), JSON.stringify(out));
/* comparison: the same eight glyphs in three sets */
const cmp = { ph: {}, hg: {}, own: {} };
const PHN = { home: 'house', bot: 'robot', cc: 'squares-four', code: 'code', chat: 'chats', inbox: 'tray', artifact: 'browser', settings: 'gear' };
const HGN = { home: 'home-06', bot: 'bot', cc: 'dashboard-square-02', code: 'source-code', chat: 'bubble-chat', inbox: 'inbox', artifact: 'browser', settings: 'settings-01' };
for (const k of Object.keys(PHN)) {
  cmp.ph[k] = fs.readFileSync(path.join(PH, PHN[k] + '.svg'), 'utf8').replace(/<svg[^>]*>/, '<svg viewBox="0 0 256 256" fill="currentColor">');
  cmp.hg[k] = `<svg viewBox="0 0 24 24">${HG.icons[HGN[k]].body}</svg>`;
  cmp.own[k] = out[k];
}
fs.writeFileSync(path.join(__dirname, 'compare.json'), JSON.stringify(cmp));
console.log(Object.keys(out).length, 'icons');
