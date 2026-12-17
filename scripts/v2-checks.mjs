#!/usr/bin/env node
// Fast Nova v2 architectural & regression checks (<300ms, no Cargo compile required).
// Usage:
//   node scripts/v2-checks.mjs                         # audit mode (fails on hard regressions, reports v2 burndown)
//   node scripts/v2-checks.mjs --strict                # fails if any v2 burndown item remains open
//   node scripts/v2-checks.mjs --strict --allow a,b    # same, but known-open ids do not fail the run
//
// Ten burndown ids. Nine are structural. `token-map-parity` reads the section 2 token
// table in docs/design/v2/GPUI-CONTRACT.md against the desktop's desktop/src/theme.css.
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const ROOT = resolve(process.cwd());
const STRICT = process.argv.includes('--strict');

function norm(src) {
  return src.replace(/\r\n/g, '\n');
}

function readAt(rootDir, rel) {
  const full = join(rootDir, rel);
  return existsSync(full) ? norm(readFileSync(full, 'utf8')) : '';
}

// Blank comments and string interiors so a comment cannot forge or hide a hit.
// Newlines stay put so function slicing still sees real signatures.
function maskNonCode(src) {
  const out = src.split('');
  let i = 0;
  while (i < out.length) {
    const c = out[i];
    const n = out[i + 1];
    if (c === '/' && n === '/') {
      out[i] = ' ';
      out[i + 1] = ' ';
      i += 2;
      while (i < out.length && out[i] !== '\n') {
        out[i] = ' ';
        i++;
      }
      continue;
    }
    if (c === '/' && n === '*') {
      out[i] = ' ';
      out[i + 1] = ' ';
      i += 2;
      while (i < out.length && !(out[i] === '*' && out[i + 1] === '/')) {
        if (out[i] !== '\n') out[i] = ' ';
        i++;
      }
      if (i < out.length) {
        out[i] = ' ';
        if (out[i + 1] !== undefined) out[i + 1] = ' ';
        i += 2;
      }
      continue;
    }
    if (c === '"') {
      i++;
      while (i < out.length) {
        if (out[i] === '\\') {
          out[i] = ' ';
          i++;
          if (i < out.length && out[i] !== '\n') out[i] = ' ';
          i++;
          continue;
        }
        if (out[i] === '"') {
          i++;
          break;
        }
        if (out[i] !== '\n') out[i] = ' ';
        i++;
      }
      continue;
    }
    i++;
  }
  return out.join('');
}

function blankBalanced(lines, start) {
  let depth = 0;
  let seen = false;
  for (let i = start; i < lines.length; i++) {
    for (const ch of lines[i]) {
      if (ch === '{') {
        depth++;
        seen = true;
      } else if (ch === '}') depth--;
    }
    lines[i] = ' '.repeat(lines[i].length);
    if (seen && depth <= 0) return i;
  }
  return lines.length - 1;
}

const FN_LINE = /^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\b/;
const MOD_LINE = /^\s*(?:pub\s+)?mod\b/;

// Drop `#[cfg(test)]` modules and functions, and `#[test]` functions, so a
// fixture's `outbox_dir: Some` cannot turn the shell check green.
function blankTestItems(masked) {
  const lines = masked.split('\n');
  for (let i = 0; i < lines.length; i++) {
    const inlineMod = /^\s*#\[cfg\(test\)\]\s*(?:pub\s+)?mod\b/.test(lines[i]);
    const inlineFn = /^\s*#\[cfg\(test\)\]\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\b/.test(lines[i]);
    const cfgOnly = /^\s*#\[cfg\(test\)\]\s*$/.test(lines[i]);
    const testOnly = /^\s*#\[test\]\s*$/.test(lines[i]);
    if (inlineMod || inlineFn) {
      i = blankBalanced(lines, i);
      continue;
    }
    if (!cfgOnly && !testOnly) continue;
    let j = i + 1;
    while (j < lines.length && lines[j].trim() === '') j++;
    if (j >= lines.length) break;
    const take = (cfgOnly && (MOD_LINE.test(lines[j]) || FN_LINE.test(lines[j]))) || (testOnly && FN_LINE.test(lines[j]));
    if (!take) continue;
    lines[i] = ' '.repeat(lines[i].length);
    i = blankBalanced(lines, j);
  }
  return lines.join('\n');
}

function codeForScan(src) {
  return blankTestItems(maskNonCode(norm(src)));
}

function sliceFn(src, name) {
  const lines = src.split('\n');
  const sig = new RegExp(`^(\\s*)(?:pub(?:\\([^)]*\\))?\\s+)?(?:async\\s+)?fn\\s+${name}\\b`);
  let start = -1;
  let indentLen = 0;
  for (let i = 0; i < lines.length; i++) {
    const m = sig.exec(lines[i]);
    if (m) {
      start = i;
      indentLen = m[1].length;
      break;
    }
  }
  if (start < 0) return '';
  const boundary = /^(\s*)(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:fn|struct|enum|impl|trait|mod|const|static|type)\b/;
  let end = lines.length;
  for (let i = start + 1; i < lines.length; i++) {
    const m = boundary.exec(lines[i]);
    if (m && m[1].length <= indentLen) {
      end = i;
      break;
    }
  }
  return lines.slice(start, end).join('\n');
}

function peersEnablesMdns(cargo) {
  const lines = cargo.split('\n').map((line) => {
    let inStr = false;
    for (let i = 0; i < line.length; i++) {
      const c = line[i];
      if (c === '"') inStr = !inStr;
      else if (c === '#' && !inStr) return line.slice(0, i);
    }
    return line;
  });
  const m = /(?:^|\n)peers\s*=\s*\[([\s\S]*?)\]/.exec(lines.join('\n'));
  return Boolean(m && /["']seq-peer\/iroh-mdns["']/.test(m[1]));
}

// The app downgrade is `opts.lan_discovery = false` inside the feature gate.
// A colon literal anywhere in the file is how unit tests turn discovery off.
function lanDowngraded(startBody) {
  if (/lan_discovery\s*=\s*false/.test(startBody)) return true;
  if (/!\s*cfg!\s*\(\s*feature\s*=\s*"iroh-mdns"\s*\)/.test(startBody)) return true;
  if (/cfg!\s*\(\s*not\s*\(\s*feature\s*=\s*"iroh-mdns"\s*\)/.test(startBody)) return true;
  return false;
}

function walkRust(dir, acc = []) {
  if (!existsSync(dir)) return acc;
  for (const ent of readdirSync(dir, { withFileTypes: true })) {
    if (ent.name === 'tests' || ent.name === 'target') continue;
    const full = join(dir, ent.name);
    if (ent.isDirectory()) {
      walkRust(full, acc);
      continue;
    }
    if (!ent.name.endsWith('.rs')) continue;
    if (ent.name === 'tests.rs' || ent.name.endsWith('_tests.rs')) continue;
    acc.push(full);
  }
  return acc;
}

function normHex(raw) {
  let h = raw.toLowerCase();
  if (h.length === 3) h = h.split('').map((c) => c + c).join('');
  return h.padStart(6, '0').slice(-6);
}

function hexToRgb(hex) {
  return {
    r: Number.parseInt(hex.slice(0, 2), 16),
    g: Number.parseInt(hex.slice(2, 4), 16),
    b: Number.parseInt(hex.slice(4, 6), 16),
  };
}

function sameColour(a, b) {
  return Boolean(a && b && a.r === b.r && a.g === b.g && a.b === b.b && Math.abs(a.a - b.a) < 1e-6);
}

function contractRows(src) {
  const text = norm(src);
  const start = text.indexOf('## 2. Tokens');
  if (start < 0) return [];
  let rest = text.slice(start);
  const cuts = ['\n### ', '\n## '].map((mark) => rest.indexOf(mark)).filter((n) => n > 0);
  if (cuts.length) rest = rest.slice(0, Math.min(...cuts));
  const rows = [];
  for (const line of rest.split('\n')) {
    if (!line.startsWith('|')) continue;
    const cells = line.split('|').slice(1, -1).map((c) => c.trim());
    if (cells.length < 5 || !cells[0].includes('--')) continue;
    const tokens = [...cells[0].matchAll(/`--([a-z0-9-]+)`/g)].map((m) => `--${m[1]}`);
    if (tokens.length === 0) continue;
    rows.push({ tokens, text:cells[0].includes('as text'), light: cells[1], dark: cells[2], kit: cells[4] });
  }
  return rows;
}

function coloursIn(cell) {
  const out = [];
  const re = /#([0-9a-fA-F]{6}|[0-9a-fA-F]{3})\b|rgba\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*,\s*(\.\d+|\d+\.\d+|\d+)\s*\)/g;
  for (const m of cell.matchAll(re)) {
    if (m[1]) {
      const h = normHex(m[1]);
      out.push({ ...hexToRgb(h), a: 1, text: `#${h}` });
    } else {
      const a = Number(m[5]);
      out.push({ r: Number(m[2]), g: Number(m[3]), b: Number(m[4]), a, text: `rgba(${m[2]},${m[3]},${m[4]},${a})` });
    }
  }
  return out;
}

// The Settled shelf is drawn when every shelf is mapped or when it is pinned below the scroller.
export function rendererShowsSettled(src) {
  return src.includes('"Settled"') && (src.includes('shelves.map(') || /shelf\("Settled"/.test(src));
}

// Compare both palettes directly with the contract, including separate diff text and shadow scopes.
export function cssTokenReport(contract, css) {
  const tokens=[], mismatches=[];
  const rules=css.replace(/\/\*[^]*?\*\//g,"").matchAll(/:root([^{}]*)\{([^{}]*)\}/g);
  const maps = {light:new Map(),dark:new Map()};
  for(const [,selector,body] of rules) {
    const map = selector.includes("dark")?maps.dark:maps.light;
    for(const [,name,value] of body.matchAll(/(--[\w-]+)\s*:\s*([^;]+);/g)) map.set(name,value);
  }
  for(const row of contractRows(contract)) {
    for(const token of row.tokens) {
      tokens.push(token);
      for(const side of ["light","dark"]) {
        const cell=row[side].trim()==="same"?row.light:row[side];
        const field = token + (row.text ? "-text":"");
        const value = maps[side].get(field) ?? (side==="dark" ? maps.light.get(field) : undefined);
        const expected = coloursIn(cell)[0];
        if (!value || (expected && !coloursIn(value).some(c=>sameColour(c,expected)))) {
          mismatches.push({token,side,kind:value?"DIFF":"MISSING",contract:cell,kit:value});
        }
      }
    }
  }
  return {tokens,mismatches,fixed:tokens.length>0&&!mismatches.length,detail:"Round 18 CSS variables in both themes"};
}

function formatMismatch(m) {
  if (m.kind === 'MISSING') return `${m.token} MISSING ${m.side}`;
  return `${m.token} DIFF ${m.side} contract ${m.contract || '?'} theme.css ${m.kit}`;
}

function allowIds(argv) {
  const ids = [];
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--allow') {
      for (const id of (argv[i + 1] || '').split(',')) if (id.trim()) ids.push(id.trim());
      i++;
    } else if (a.startsWith('--allow=')) {
      for (const id of a.slice('--allow='.length).split(',')) if (id.trim()) ids.push(id.trim());
    }
  }
  return ids;
}

function shellSetsDurableOutbox(rootDir) {
  const re = /outbox_dir\s*[:=]\s*Some\b/;
  for (const file of walkRust(join(rootDir, 'crates', 'seq-shell', 'src'))) {
    const raw = readFileSync(file, 'utf8');
    if (!raw.includes('outbox_dir')) continue;
    if (re.test(codeForScan(raw))) return true;
  }
  return false;
}

export function runChecks(rootDir = ROOT) {
  const read = (rel) => readAt(rootDir, rel);

  const hardFailures = [];
  const burndown = [];

  // 1. Hard check: Master plan exists & has no middle dot (U+00B7)
  const plan = read('docs/plans/NOVA-V2-MASTER-PLAN.md');
  if (!plan) {
    hardFailures.push('Missing docs/plans/NOVA-V2-MASTER-PLAN.md');
  } else if (plan.includes('\u00b7')) {
    hardFailures.push('docs/plans/NOVA-V2-MASTER-PLAN.md contains forbidden middle dot (U+00B7)');
  }

  // 2. Hard check: CI runs the script tests, and with them this script in --strict (scripts/v2-checks.test.mjs).
  const ci = read('.github/workflows/ci.yml');
  if (!ci) {
    hardFailures.push('Missing .github/workflows/ci.yml');
  } else if (!ci.includes("node --test 'scripts/*.test.mjs'")) {
    hardFailures.push(".github/workflows/ci.yml must run node --test 'scripts/*.test.mjs'");
  }

  // 3. Burndown tracker: 6 smoking guns plus 4 spec §6.1 contract checks.
  const liveRs = read('crates/seq-shell/src/live/harness.rs');
  burndown.push({
    id: 'page-open-flag',
    area: 'Pages / Artifacts',
    fixed: !/page_from_show[\s\S]{0,240}open:\s*false/.test(liveRs),
    detail: 'crates/seq-shell/src/live/harness.rs: show(kind="page") must not hardcode open: false',
  });

  const renderer = read('desktop/src/main.tsx');
  burndown.push({
    id: 'peer-id-collision',
    area: 'Channels / People',
    fixed: renderer.includes('home.channels.map(') && !renderer.includes('home.channels.filter('),
    detail: 'desktop/src/main.tsx: the sidebar must list every shared channel, never filter one out by its id',
  });

  burndown.push({
    id: 'artifact-key-preserved',
    area: 'Pages / Artifacts',
    fixed: /call\("artifact",\s*\{\s*id:\s*a\.id/.test(read('desktop/src/thread.tsx')),
    detail: 'desktop/src/thread.tsx: opening a page from the transcript must pass the clicked artifact id',
  });

  const peersCmdRs = read('crates/seq-shell/src/peers/commands.rs');
  burndown.push({
    id: 'no-auto-device-pilot',
    area: 'Device Mesh / Pilots',
    fixed: !/fn device_teammate\(/.test(peersCmdRs),
    detail: 'crates/seq-shell/src/peers/commands.rs: stop auto-creating synthetic device stand-in Pilots',
  });

  const irohRs = read('crates/seq-peer/src/iroh.rs');
  const irohCode = maskNonCode(irohRs);
  const defaults = sliceFn(irohCode, 'default');
  const started = sliceFn(irohCode, 'start_with_gateway');
  const dial = sliceFn(irohCode, 'start_dial');
  const lanOn = peersEnablesMdns(read('crates/seq-shell/Cargo.toml'))
    && /lan_discovery\s*:\s*true/.test(defaults)
    && !/lan_discovery\s*:\s*false/.test(defaults)
    && started.length > 0
    && !lanDowngraded(started);
  burndown.push({
    id: 'lan-discovery-enabled',
    area: 'Device Mesh / Sync',
    fixed: lanOn,
    detail: 'start_with_gateway must not force lan_discovery off, and seq-shell peers must include seq-peer/iroh-mdns',
  });

  burndown.push({
    id: 'settled-threads-visible',
    area: 'Sidebar / UX',
    fixed: rendererShowsSettled(renderer),
    detail: 'desktop/src/main.tsx: the sidebar must draw the Settled shelf',
  });

  burndown.push({
    id: 'no-sidebar-fg-lock',
    area: 'Sidebar / UX',
    fixed: renderer.includes('home.workbench.threads') && !/\.lock\(|require\(/.test(renderer) && /spawn_blocking\(move\s*\|\|\s*rpc::dispatch/.test(read('crates/seq-bridge/src/main.rs')),
    detail: 'desktop/src/main.tsx and crates/seq-bridge/src/main.rs: the sidebar reads a snapshot, and the bridge answers off its socket thread',
  });

  const queue = sliceFn(maskNonCode(read('crates/seq-shell/src/peers/machine.rs')), 'queue_runs');
  const planBody = sliceFn(maskNonCode(read('crates/seq-shell/src/peers/runner.rs')), 'plan');
  const memberStripped = /false\s*=>\s*Default::default\(\)/.test(queue);
  const queueEmbeds = /PilotEnvelope/.test(queue);
  const planReads = /PilotEnvelope|req\.envelope\b/.test(planBody);
  const forcesNone = /teammate\s*:\s*None\b/.test(queue) || /teammate\s*:\s*None\b/.test(planBody);
  burndown.push({
    id: 'remote-pilot-envelope',
    area: 'Device Mesh / Pilots',
    fixed: queue.length > 0 && planBody.length > 0 && queueEmbeds && planReads && !memberStripped && !forcesNone,
    detail: 'queue_runs() must embed PilotEnvelope on every path, and runner plan() must read that envelope',
  });

  const dropsPending = dial.length === 0
    || /pending\s*\)\s*\.remove\s*\(|pending\.remove\s*\(/.test(dial);
  burndown.push({
    id: 'durable-peer-queue',
    area: 'Device Mesh / Sync',
    // Dial retention is not durability. PASS needs the shell to pass outbox_dir: Some.
    fixed: !dropsPending && shellSetsDurableOutbox(rootDir),
    detail: 'seq-shell must set outbox_dir: Some; start_dial must not remove sh.pending',
  });

  const parity = cssTokenReport(read('docs/design/v2/GPUI-CONTRACT.md'), read('desktop/src/theme.css'));
  burndown.push({
    id: 'token-map-parity',
    area: 'Design tokens',
    fixed: parity.fixed,
    detail: parity.detail,
    tokens: parity.tokens,
    mismatches: parity.mismatches,
  });

  return { hardFailures, burndown };
}

export function isMainModule(metaUrl, argv1) {
  if (!argv1) return false;
  return metaUrl === pathToFileURL(resolve(argv1)).href;
}

if (isMainModule(import.meta.url, process.argv[1])) {
  const t0 = performance.now();
  const { hardFailures, burndown } = runChecks(ROOT);
  const fixedCount = burndown.filter((b) => b.fixed).length;
  const elapsed = (performance.now() - t0).toFixed(1);

  console.log(`Nova v2 fast checks (${elapsed} ms)`);
  console.log(`Architecture burndown: ${fixedCount}/${burndown.length} resolved`);
  for (const item of burndown) {
    console.log(`  [${item.fixed ? 'PASS' : 'OPEN'}] (${item.area}) ${item.id} - ${item.detail}`);
    for (const mismatch of item.mismatches || []) console.log(`    ${formatMismatch(mismatch)}`);
  }

  if (hardFailures.length > 0) {
    console.error('\nHard check failures:');
    for (const f of hardFailures) console.error(`  FAIL: ${f}`);
    process.exit(1);
  }

  if (STRICT) {
    const allow = new Set(allowIds(process.argv));
    const known = new Set(burndown.map((b) => b.id));
    const unknown = [...allow].filter((id) => !known.has(id));
    if (unknown.length > 0) {
      console.error(`\nStrict mode failed: unknown allow id(s): ${unknown.join(', ')}`);
      process.exit(1);
    }
    const blocking = burndown.filter((b) => !b.fixed && !allow.has(b.id));
    if (blocking.length > 0) {
      console.error(`\nStrict mode failed: ${blocking.length} v2 burndown item(s) still open.`);
      process.exit(1);
    }
  }
}
