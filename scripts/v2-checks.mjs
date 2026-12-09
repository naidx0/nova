#!/usr/bin/env node
// Fast Nova v2 architectural & regression checks (<300ms, no Cargo compile required).
// Usage:
//   node scripts/v2-checks.mjs          # audit mode (fails on hard regressions, reports v2 burndown)
//   node scripts/v2-checks.mjs --strict # strict mode (fails if any v2 burndown item remains open)
import { readFileSync, existsSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const ROOT = resolve(process.cwd());
const STRICT = process.argv.includes('--strict');

function readRel(rel) {
  const full = join(ROOT, rel);
  return existsSync(full) ? readFileSync(full, 'utf8') : null;
}

export function runChecks(rootDir = ROOT) {
  const read = (rel) => {
    const full = join(rootDir, rel);
    return existsSync(full) ? readFileSync(full, 'utf8') : null;
  };

  const hardFailures = [];
  const burndown = [];

  // 1. Hard check: Master plan exists & has no middle dot (U+00B7)
  const plan = read('docs/plans/NOVA-V2-MASTER-PLAN.md');
  if (!plan) {
    hardFailures.push('Missing docs/plans/NOVA-V2-MASTER-PLAN.md');
  } else if (plan.includes('\u00b7')) {
    hardFailures.push('docs/plans/NOVA-V2-MASTER-PLAN.md contains forbidden middle dot (U+00B7)');
  }

  // 2. Hard check: Blazing Fast CI workflow exists and targets vision/**
  const fastCi = read('.github/workflows/v2-fast.yml');
  if (!fastCi) {
    hardFailures.push('Missing .github/workflows/v2-fast.yml');
  } else if (!fastCi.includes('vision/**')) {
    hardFailures.push('.github/workflows/v2-fast.yml must trigger on vision/** branches');
  }

  // 3. Burndown tracker: 6 Nova v2 architectural smoking guns
  const liveRs = read('crates/seq-shell/src/live.rs') || '';
  burndown.push({
    id: 'page-open-flag',
    area: 'Pages / Artifacts',
    fixed: !/page_from_show[\s\S]{0,240}open:\s*false/.test(liveRs),
    detail: 'crates/seq-shell/src/live.rs: show(kind="page") must not hardcode open: false'
  });

  const realRs = read('native/scenes/src/real.rs') || '';
  burndown.push({
    id: 'peer-id-collision',
    area: 'Channels / People',
    fixed: !/pub fn peer_listed[\s\S]{0,220}strip_prefix\('n'\)/.test(realRs),
    detail: 'native/scenes/src/real.rs: peer_listed must not hide shared channels on integer n<id> collision'
  });

  const docsRs = read('native/scenes/src/pages/home/docs.rs') || '';
  burndown.push({
    id: 'artifact-key-preserved',
    area: 'Pages / Artifacts',
    fixed: !/let\s*\(tid,\s*_\)\s*=\s*d\.id\.strip_prefix\("artifact:"\)/.test(docsRs),
    detail: 'native/scenes/src/pages/home/docs.rs: page_route must not discard the clicked artifact key'
  });

  const peersCmdRs = read('crates/seq-shell/src/peers/commands.rs') || '';
  burndown.push({
    id: 'no-auto-device-pilot',
    area: 'Device Mesh / Pilots',
    fixed: !/fn device_teammate\(/.test(peersCmdRs),
    detail: 'crates/seq-shell/src/peers/commands.rs: stop auto-creating synthetic device stand-in Pilots'
  });

  const irohRs = read('crates/seq-peer/src/iroh.rs') || '';
  burndown.push({
    id: 'lan-discovery-enabled',
    area: 'Device Mesh / Sync',
    fixed: !/lan_discovery:\s*false/.test(irohRs),
    detail: 'crates/seq-peer/src/iroh.rs: enable LAN discovery by default for instant local device sync'
  });

  const sidebarRs = read('native/shell/src/sidebar.rs') || '';
  burndown.push({
    id: 'settled-threads-visible',
    area: 'Sidebar / UX',
    fixed: !/fn section_archive[\s\S]{0,1200}\.opacity\(k\)/.test(sidebarRs),
    detail: 'native/shell/src/sidebar.rs: settled threads must be visible via filter pills, not opacity(0.0) hover icon'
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
  }

  if (hardFailures.length > 0) {
    console.error('\nHard check failures:');
    for (const f of hardFailures) console.error(`  FAIL: ${f}`);
    process.exit(1);
  }

  if (STRICT && fixedCount < burndown.length) {
    console.error(`\nStrict mode failed: ${burndown.length - fixedCount} v2 burndown item(s) still open.`);
    process.exit(1);
  }
}
