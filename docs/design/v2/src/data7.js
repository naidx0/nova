'use strict';
/* ---------- helpers ---------- */
const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => [...r.querySelectorAll(s)];
const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);
const money = (v) => '$' + v.toFixed(2);
const H = document.documentElement;
const isDark = () => H.dataset.mode !== 'light';
const fmtEl = (s) => (s >= 3600 ? `${Math.floor(s / 3600)}h ${String(Math.floor((s % 3600) / 60)).padStart(2, '0')}m` : s >= 60 ? `${Math.floor(s / 60)}m ${String(s % 60).padStart(2, '0')}s` : `${s}s`);
const tick = (s) => `<span class="tick" data-el="${s}">${fmtEl(s)}</span>`;
const diffstat = (a, d) => (a || d ? `<span class="ds"><i class="a">+${a}</i><i class="d">−${d}</i></span>` : '');

/* ---------- the cast, as the app draws it ----------
   native/kit/src/marks: a Pilot's face is one of twelve soft shapes (shapes.rs) with a short pill eye pair, in one of the
   twelve bright offered colours (bot_alloc.rs OFFERED_COLOURS, one value in both themes; blue and red stay out).
   Lead, Scout, Shipper and Reviewer are the roster presets (spec.rs presets): their seeds pick the shape, their colour
   wears its nearest offered colour (WEARS). The other five are hired looks picked the same way. */
const CAST = {
  Lead: { shape: 'blob', c: '#818cf8', job: 'Runs the room', preset: true },
  Scout: { shape: 'squircle', c: '#4ade80', job: 'Research', preset: true },
  Shipper: { shape: 'octagon', c: '#c4b5fd', job: 'Builds and ships', preset: true },
  Reviewer: { shape: 'flower', c: '#fb923c', job: 'Reviews the work', preset: true },
  Nova: { shape: 'circle', c: '#67e8f9', job: 'Your default Pilot' },
  Planner: { shape: 'leaf', c: '#facc15', job: 'Plans' },
  Maker: { shape: 'heart', c: '#f472b6', job: 'Design' },
  Writer: { shape: 'cloud', c: '#fdba74', job: 'Words' },
  Guard: { shape: 'hexagon', c: '#6ee7b7', job: 'Access' },
};
const PEOPLE = { you: { n: 'You', c: '#6e56cf' }, maya: { n: 'Maya Chen', c: '#d6409f' }, jonas: { n: 'Jonas Weber', c: '#3e63dd' }, priya: { n: 'Priya Rao', c: '#c78a1a' } };

/* ---------- computers: they run agents; they are not Pilots ---------- */
const MACHINES = {
  mac: { n: 'This Mac', icon: 'laptop', os: 'macOS 26', hw: 'M4 Pro, 48 GB', link: 'This computer', ms: 0, cpu: 38, ram: 44, slots: 3 },
  mini: { n: 'Mac mini', icon: 'monitor', os: 'macOS 26', hw: 'M4, 32 GB', link: 'LAN direct', ms: 2, cpu: 71, ram: 58, slots: 2 },
  pc: { n: 'studio-pc', icon: 'monitor', os: 'Windows 11', hw: 'Ryzen 9, 64 GB', link: 'Direct QUIC', ms: 18, cpu: 44, ram: 37, slots: 3 },
  linux: { n: 'linux-01', icon: 'server', os: 'Ubuntu 24.04', hw: 'EPYC, 128 GB', link: 'Relay', ms: 64, cpu: 52, ram: 61, slots: 2 },
  tp: { n: 'thinkpad', icon: 'laptop', os: 'Fedora 43', hw: 'i7, 16 GB', link: 'Offline', ms: null, cpu: 0, ram: 0, slots: 0 },
};
const PROJ = { nova: { n: 'nova', c: '#3e63dd' }, 'nova-site': { n: 'nova-site', c: '#a8693f' }, 'seq-relay': { n: 'seq-relay', c: '#0b9488' } };

/* ---------- agents ---------- */
/* act: the tool the agent is using right now; the panel follows it */
const THREADS = [
  { id: 't1', t: 'Stage tabs keyed by ArtifactId', p: 'Shipper', repo: 'nova', b: 'v2/stage-tabs', pr: 352, checks: [9, 15], m: 'mini', s: 'working', el: 252, model: 'Opus 5.5', eff: 'High', subs: ['s1', 's2', 's3', 's4'], add: 412, del: 88, act: 'tasks', now: ['wait', 'Waiting on 3 of 4 agents'], plan: 'p1' },
  { id: 't12', t: 'Move the store onto StoreActor', p: 'Shipper', repo: 'nova', b: 'v2/store-actor', pr: null, m: 'linux', s: 'working', el: 13340, model: 'Grok Build 0.1', eff: 'High', add: 2184, del: 1720, act: 'details', now: ['run', 'Running cargo nextest -p core'], plan: 'p12', long: true },
  { id: 't2', t: 'show(kind=page) opens beside the chat', p: 'Shipper', repo: 'nova', b: 'v2/stage-tabs', pr: 352, checks: [9, 15], m: 'mini', s: 'needs', el: 123, model: 'Opus 5.5', eff: 'High', add: 43, del: 12, act: 'changes', ask: { t: 'Push v2/stage-tabs', cmd: 'git push origin v2/stage-tabs', why: '3 commits, 214 tests passed' } },
  { id: 't3', t: 'Command Center icons', p: 'Maker', repo: 'nova', b: 'v2/cc-icons', m: 'pc', s: 'needs', el: 100, model: 'GPT-5.5', eff: 'Medium', act: 'artifacts', ask: { t: 'Keep going past 80% of the budget', cmd: '$3.30 of $4.00 spent, 6 of 9 icons drawn', why: '' } },
  { id: 't4', t: 'QUIC keepalive under NAT', p: 'Scout', repo: 'seq-relay', b: 'relay/keepalive', m: 'linux', s: 'working', el: 668, model: 'Grok 4.7', eff: 'High', add: 18, del: 4, act: 'terminal', now: ['run', 'Running cargo bench -p seq-relay'] },
  { id: 't5', t: 'Launch page copy', p: 'Writer', repo: 'nova-site', b: 'site/launch', pr: 353, checks: [15, 15], m: 'mac', s: 'working', el: 381, model: 'Sonnet 5.5', eff: 'Medium', add: 142, del: 28, act: 'browser', now: ['edit', 'Editing Hero.tsx'] },
  { id: 't6', t: 'Review PR 351', p: 'Reviewer', repo: 'nova', b: 'v2/room-kernel', pr: 351, checks: [14, 15], m: 'pc', s: 'working', el: 182, model: 'Opus 5.5', eff: 'High', act: 'changes', now: ['read', 'Reading crates/core/src/rooms.rs'] },
  { id: 't11', t: 'Fix the rust-windows check', p: 'Shipper', repo: 'nova', b: 'v2/room-kernel', pr: 351, checks: [14, 15], m: 'pc', s: 'failed', ago: '12m', model: 'GPT-5.5', eff: 'High', act: 'terminal', err: 'cargo clippy: 1 error in crates/core/src/rooms.rs' },
  { id: 't7', q: 1, t: 'Usage rollup under 100 ms', p: 'Shipper', repo: 'nova', b: 'v2/usage', m: 'mini', s: 'queued', model: 'Sonnet 5.5', eff: 'Medium', act: 'details' },
  { id: 't8', t: 'Phase 2 mesh plan', p: 'Planner', repo: 'nova', b: 'plan/mesh', m: 'mac', s: 'settled', ago: '9m', model: 'Opus 5.5', eff: 'Max', act: 'plan', plan: 'p8', planReady: true },
  { id: 't9', t: 'Sidebar rows at 34', p: 'Shipper', repo: 'nova', b: 'v2/sidebar-34', pr: 348, prs: 'merged', m: 'mac', s: 'settled', ago: '1h', model: 'Sonnet 5.5', eff: 'Medium', act: 'details' },
  { id: 't10', t: 'Relay stores nothing audit', p: 'Guard', repo: 'seq-relay', b: 'main', m: 'linux', s: 'settled', ago: '1d', model: 'Opus 5.5', eff: 'High', act: 'details' },
  { id: 't13', t: 'Hero image variants', p: 'Maker', repo: 'nova-site', b: 'site/hero-art', m: 'pc', s: 'settled', ago: '2h', model: 'GPT-5.5', eff: 'Medium', act: 'artifacts' },
];
/* the rest of the day's agents, so every list has to scale */
(() => {
  const T = ['Bump gpui to 0.2', 'Flaky test in seq-sync', 'Docs: CORE-API events', 'Dark mode contrast pass', 'Relay metrics endpoint', 'Usage CSV export', 'Fix the tray icon blur', 'Keychain probe on Windows', 'Trim seqd to 5.8 MiB', 'Pin icons at 14 px', 'Onboarding copy', 'Search index rebuild', 'Peer chat file resend', 'Sidebar keyboard nav', 'Codex app-server bump', 'ACP fork support', 'Release notes 2.0', 'Pricing page FAQ', 'Bench sync on 10k ops', 'Clippy on Windows', 'Theme tokens audit', 'Shot scenes at 2x', 'Accounts: sign-in status', 'MCP approve timeout', 'Fake-codex fixture', 'Corpus paged reads', 'Context packer cap', 'Store vacuum on idle', 'Wake on LAN for mini', 'Artifacts by id in sync', 'Settings search', 'Routine: nightly deps'];
  const P = ['Shipper', 'Scout', 'Writer', 'Reviewer', 'Maker', 'Guard', 'Planner'], R = ['nova', 'nova', 'nova', 'seq-relay', 'nova-site'], Mk = ['mac', 'mini', 'pc', 'linux'], Md = ['Opus 5.5', 'Sonnet 5.5', 'GPT-5.5', 'Grok Build 0.1'];
  T.forEach((t, i) => {
    const s = i === 3 ? 'paused' : i === 7 ? 'queued' : i === 11 ? 'queued' : i === 19 ? 'failed' : 'settled';
    THREADS.push({ id: 'b' + i, t, p: P[i % 7], repo: R[i % 5], b: 'v2/' + t.toLowerCase().replace(/[^a-z0-9]+/g, '-').slice(0, 20), m: Mk[i % 4], s, el: 60 + i * 37, ago: ['14m', '32m', '1h', '2h', '3h', '5h', 'Yesterday', 'Mon'][i % 8], model: Md[i % 4], eff: 'High', act: 'details', bulk: true, pr: i % 3 === 0 ? 340 + i : null, prs: i % 6 === 0 ? 'merged' : i % 3 === 0 ? 'ready' : null, err: s === 'failed' ? 'cargo clippy: 2 errors on studio-pc' : undefined, now: s === 'paused' ? ['run', 'Paused at step 3 of 5'] : undefined, q: s === 'queued' ? (i === 7 ? 2 : 3) : undefined, cost: +(0.2 + (i % 7) * 0.37).toFixed(2) });
  });
})();
const byId = (id) => THREADS.find((t) => t.id === id);
const SUBS = {
  s1: { t: 'Tab model in seq-shell', model: 'Opus 5.5', p: 'Shipper', el: 191, s: 'working', now: ['edit', 'Editing live.rs'], wt: 'wt/stage-tabs-1' },
  s2: { t: 'Scene tests for tabs', model: 'GPT-5.5', p: 'Reviewer', el: 176, s: 'working', now: ['run', 'Running nextest -p scenes'], wt: 'wt/stage-tabs-2' },
  s3: { t: 'CORE-API: show(kind)', model: 'Gemini 3', p: 'Writer', el: 84, s: 'done', now: ['done', 'Doc updated'], wt: 'wt/stage-tabs-3' },
  s4: { t: 'Kit tab visuals', model: 'Kimi K3', p: 'Maker', el: 160, s: 'working', now: ['edit', 'Drawing tab.rs'], wt: 'wt/stage-tabs-4' },
};
/* plans: steps with state 0 pending, 1 in progress, 2 done, 3 cancelled */
const PLANS = {
  p1: { t: 'Stage tabs keyed by ArtifactId', steps: [['Find where a second page replaces the first', 2], ['Key the tab map by ArtifactId in seq-shell', 1], ['Scene tests: two pages, two tabs', 1], ['Document show(kind) in CORE-API', 2], ['Kit tab at row height 34', 1], ['Run the native suite', 0], ['Push and open the pull request', 0]] },
  p12: { t: 'Move the store onto StoreActor', steps: [['Map every Mutex<Store> call site', 2], ['Write StoreActor with a WAL reader pool', 2], ['Move the 58 call sites, crate by crate', 1], ['Sidebar reads from the room_summary projection', 0], ['Prove under 1 ms with 100 threads', 0]] },
  p8: { t: 'Phase 2 mesh plan', steps: [['Stop auto-created device Pilots', 0], ['Turn on LAN and DNS discovery', 0], ['Queue frames durably on a dial timeout', 0], ['Send the full Pilot envelope inline', 0], ['Sync live Pilot status', 0], ['Two-computer proof run', 0]] },
};
const STEPW = ['Pending', 'In progress', 'Done', 'Cancelled'];
/* the long run: checkpoints the agent writes on its own, every 30 minutes */
const CHECKPOINTS = [
  ['11:02 am', 'Started', 'Mapped 58 call sites across core, seq-shell and scenes. Plan written.'],
  ['11:32 am', 'Checkpoint 1', 'StoreActor compiles. Reader pool of 4, one batched writer. 0 of 58 moved.'],
  ['12:02 pm', 'Checkpoint 2', 'core moved: 19 of 58 call sites. 1,204 tests pass.'],
  ['12:32 pm', 'Checkpoint 3', 'seq-shell half done: 27 of 58. Found a lock held across an await in live.rs; fixed it.'],
  ['1:02 pm', 'Checkpoint 4', '34 of 58. scenes still read the store on the UI thread in 6 places.'],
  ['1:32 pm', 'Checkpoint 5', '41 of 58. Running the full core suite before scenes.'],
];

/* ---------- workspace ---------- */
const CHANNELS = [
  { id: 'launch', n: 'launch', u: 3, last: 'Maya: pricing table is in', at: '2:22 pm' },
  { id: 'design', n: 'design-review', u: 0, last: 'Maker: six icons drawn', at: '1:40 pm' },
  { id: 'ops', n: 'ops', u: 0, last: 'Priya: linux-01 is back', at: '11:05 am' },
];
const DMS = [
  { k: 'maya', u: 1, last: 'Can Writer take the FAQ too?', at: '2:18 pm' },
  { k: 'Nova', u: 0, last: 'Two things need you this afternoon.', at: '2:20 pm' },
  { k: 'jonas', u: 0, last: 'Looks good, ship it', at: '1:12 pm' },
  { k: 'Scout', u: 0, last: 'Bench numbers are in', at: '12:40 pm' },
  { k: 'priya', u: 0, last: 'Relay keys rotated', at: 'Mon' },
];

/* ---------- artifacts, keyed by ArtifactId ---------- */
const ARTS = {
  art_01JF8Z3KQ4: { n: 'Launch Plan', kind: 'HTML', by: 'Writer', v: 3, at: '2:21 pm' },
  art_01JF91C2XP: { n: 'Pricing toggle', kind: 'React', by: 'Maker', v: 2, at: '2:18 pm' },
  art_01JF8Z7W2M: { n: 'UI Checklist', kind: 'Markdown', by: 'Writer', v: 5, at: '1:52 pm' },
  art_01JF90B6TR: { n: 'Pricing table', kind: 'CSV', by: 'Writer', v: 1, at: '1:40 pm' },
};
const KIND_IC = { HTML: 'html', React: 'react', Markdown: 'md', CSV: 'csv' };

/* ---------- changes ---------- */
const FILES = [['crates/seq-shell/src/live.rs', 12, 3], ['native/scenes/src/chat/items.rs', 31, 9], ['native/scenes/src/stage/tabs.rs', 188, 41], ['crates/core/src/artifacts.rs', 22, 6], ['docs/CORE-API.md', 14, 2], ['native/scenes/tests/stage_tabs.rs', 145, 27]];
const DIFF = [['ctx', '  pub fn open(&mut self, art: ArtifactId, kind: Kind) {'], ['del', '-     self.tabs.insert(kind, Tab::new(kind));'], ['add', '+     let tab = self.tabs.entry(art).or_insert_with(|| Tab::new(kind));'], ['add', '+     self.focus = Some(art);'], ['ctx', '      self.dirty = true;'], ['ctx', '  }']];

/* ---------- pull requests and usage ---------- */
const PRS = [
  { n: 352, t: 'Stage tabs keyed by ArtifactId', b: 'v2/stage-tabs', by: 'Shipper', st: 'run', w: '9 of 15 checks', th: 't1' },
  { n: 351, t: 'Room kernel and UUIDv7 ids', b: 'v2/room-kernel', by: 'Shipper', st: 'fail', w: 'rust-windows failed', th: 't11' },
  { n: 353, t: 'Launch page copy', b: 'site/launch', by: 'Writer', st: 'ok', w: 'Ready to merge', th: 't5' },
];
const USAGE = { today: 18.42, prov: [['Claude', 'Plan, through its CLI', 9.84, '62% of the session'], ['Codex', 'Plan, through its CLI', 3.11, '28% of the session'], ['xAI', 'API, your key, per token', 5.47, '2.1M tokens']] };
/* plan windows, as crates/seq-usage names them; pacing as pages/home/limits.rs works it out */
const WINDOWS = [
  { prov: 'Claude', label: 'Session', len: 5 * 3600, left: 6600, used: 78 },
  { prov: 'Claude', label: 'Weekly', len: 7 * 86400, left: 3 * 86400 + 4 * 3600, used: 41 },
  { prov: 'Codex', label: 'Session', len: 5 * 3600, left: 12600, used: 28 },
  { prov: 'xAI', label: 'Monthly credit limit', len: 30 * 86400, left: 22 * 86400, used: 14 },
];
const span = (s) => (s >= 86400 ? `${Math.floor(s / 86400)}d ${Math.floor((s % 86400) / 3600)}h` : s >= 3600 ? `${Math.floor(s / 3600)}h ${Math.floor((s % 3600) / 60)}m` : `${Math.floor(s / 60)}m`);
function pace(w) {
  const elapsed = Math.min(1, Math.max(0, (w.len - w.left) / w.len)); const gap = w.used - elapsed * 100;
  const k = w.used >= 100 ? 'out' : gap > 5 ? 'ahead' : gap < -5 ? 'under' : 'on';
  const runsOut = (100 - w.used) / (w.used / Math.max(1, w.len - w.left));
  const line = { out: `Used up. It resets in ${span(w.left)}`, ahead: `Ahead of pace. At this rate it runs out in ${span(runsOut)}`, under: `${Math.round(-gap)}% spare. Use it before it resets in ${span(w.left)}`, on: 'On pace' }[k];
  return { k, tick: elapsed * 100, line, resets: span(w.left) };
}
/* observability: the last 24 hours and 7 days */
const OBS = {
  runsHour: [3, 2, 1, 0, 0, 1, 2, 4, 9, 14, 17, 15, 12, 16, 19, 22, 18, 13, 9, 7, 6, 5, 4, 6],
  spend7: [['Mon', 11.2, 2.4, 1.1], ['Tue', 14.8, 3.0, 2.2], ['Wed', 9.6, 1.8, 4.0], ['Thu', 16.1, 3.9, 3.1], ['Fri', 12.4, 2.2, 1.9], ['Sat', 4.2, 0.6, 0.4], ['Today', 9.84, 3.11, 5.47]],
  kpi: { runs: 214, done: 188, failed: 9, stopped: 4, p50: 252, p95: 1620, wait: 96, tokens: 18.4, approvals: 41 },
  pilots: [['Shipper', 96, 0.94, 7.12, 318], ['Scout', 41, 0.98, 3.40, 404], ['Reviewer', 33, 0.97, 2.86, 190], ['Writer', 22, 1.0, 1.95, 241], ['Maker', 14, 0.86, 2.41, 330], ['Planner', 8, 1.0, 0.68, 555]],
  machines: [['mac', 61, 0.97, 0], ['mini', 58, 0.95, 2], ['pc', 47, 0.91, 18], ['linux', 48, 0.96, 64]],
};
