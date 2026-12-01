// Renders shots/core-*.txt (terminal captures from scripts/core-captures.sh) to PNG with headless
// Chrome. Usage: node scripts/render-captures.mjs   (PW=/tmp/pw/node_modules/playwright-core by default)
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const { chromium } = require(process.env.PW || '/tmp/pw/node_modules/playwright-core');
const root = path.resolve(path.dirname(new URL(import.meta.url).pathname), '..');
const dir = path.join(root, 'shots');
const esc = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
const hl = (s) => esc(s)
  .replace(/("(?:[^"\\]|\\.)*")(\s*:)/g, '<span class=k>$1</span>$2')
  .replace(/: ("(?:[^"\\]|\\.)*")/g, ': <span class=s>$1</span>')
  .replace(/: (-?\d+(?:\.\d+)?)/g, ': <span class=n>$1</span>')
  .replace(/: (true|false|null)/g, ': <span class=b>$1</span>');
const css = `body{margin:0;background:#0d1117;font:13px/1.45 ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;color:#c9d1d9}
.win{margin:16px;border:1px solid #30363d;border-radius:8px;overflow:hidden;width:max-content;min-width:760px;max-width:1500px}
.bar{background:#161b22;padding:8px 12px;color:#8b949e;font-size:12px;border-bottom:1px solid #30363d}
.bar i{display:inline-block;width:10px;height:10px;border-radius:50%;margin-right:6px;background:#30363d}
pre{margin:0;padding:12px 16px;white-space:pre-wrap;word-break:break-word}
.cmd{color:#7ee787}.k{color:#79c0ff}.s{color:#a5d6ff}.n{color:#ffa657}.b{color:#ff7b72}
.row{display:grid;grid-template-columns:56px 78px 1fr;gap:10px;padding:3px 16px;border-bottom:1px solid #161b22}
.t{color:#6e7681;text-align:right}.from{font-weight:600}.lead{color:#d2a8ff}.harness{color:#79c0ff}.human{color:#ffa657}
.deny{color:#ff7b72;font-weight:600}.allow{color:#7ee787;font-weight:600}.sub{color:#8b949e}`;
function plain(name, text) {
  const [first, ...rest] = text.split('\n');
  return `<div class=win><div class=bar><i></i><i></i><i></i> seqd ${esc(name)}</div><pre><span class=cmd>${esc(first)}</span>\n${hl(rest.join('\n'))}</pre></div>`;
}
function describe(from, m) {
  if (from === 'lead') {
    if (m.lead === 'tool_result') return `<b>${m.tool}</b> → ${esc(JSON.stringify(m.result))}${m.is_error ? ' <span class=deny>error</span>' : ''}`;
    return esc(JSON.stringify(m));
  }
  if (from === 'human') return `${esc(m.label)} for <b>${esc(m.approval_for)}</b>: <span class=${m.decision === 'deny' ? 'deny' : 'allow'}>${m.decision}</span>`;
  if (m.kind === 'sub_agent') return `<span class=sub>${esc(m.task_id)} ▸ ${esc(JSON.stringify(m.event))}</span>`;
  const { kind, ...r } = m;
  return `<b>${kind}</b> ${esc(JSON.stringify(r))}`;
}
function timeline(text) {
  const [first, ...lines] = text.trim().split('\n');
  const rows = lines.map((l) => { const e = JSON.parse(l); return `<div class=row><span class=t>${e.t_ms}ms</span><span class="from ${e.from}">${e.from}</span><span>${describe(e.from, e.msg)}</span></div>`; }).join('');
  return `<div class=win><div class=bar><i></i><i></i><i></i> seqd demo delegation: lead → seq-mcp → Codex sub-agent, approvals to the human</div><pre><span class=cmd>${esc(first)}</span></pre>${rows}<pre> </pre></div>`;
}
const browser = await chromium.launch({ executablePath: process.env.CHROME || '/usr/bin/google-chrome', args: ['--no-sandbox'] });
const page = await browser.newPage({ viewport: { width: 1560, height: 600 }, deviceScaleFactor: 1 });
for (const f of fs.readdirSync(dir).filter((f) => /^core-.*\.txt$/.test(f)).sort()) {
  const name = f.replace(/^core-|\.txt$/g, '');
  const text = fs.readFileSync(path.join(dir, f), 'utf8');
  const body = name === 'delegation' ? timeline(text) : plain(name, text);
  await page.setContent(`<!doctype html><meta charset=utf-8><style>${css}</style>${body}`);
  const el = await page.$('.win');
  await el.screenshot({ path: path.join(dir, f.replace(/\.txt$/, '.png')) });
  console.log('shots/' + f.replace(/\.txt$/, '.png'));
}
await browser.close();
