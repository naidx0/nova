import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { isMainModule, runChecks } from './v2-checks.mjs';

const IDS = [
  'page-open-flag',
  'peer-id-collision',
  'artifact-key-preserved',
  'no-auto-device-pilot',
  'lan-discovery-enabled',
  'settled-threads-visible',
  'no-sidebar-fg-lock',
  'remote-pilot-envelope',
  'durable-peer-queue',
  'token-map-parity',
];

const CARGO_MDNS = `[features]
peers = ["seq-peer/iroh", "seq-peer/iroh-mdns"]
`;

const CARGO_NO_MDNS = `[features]
peers = ["seq-peer/iroh"]
`;

const IROH_FIXED = `impl Default for IrohOptions {
    fn default() -> IrohOptions {
        IrohOptions { lan_discovery: true, dns_discovery: true }
    }
}
fn after_default() {}
impl IrohNode {
    pub fn start_with_gateway(id: &Identity, mut opts: IrohOptions) -> Result<IrohNode, String> {
        let _ = (id, opts.lan_discovery);
        Ok(todo())
    }
    pub fn wake(&self) {}
}
fn start_dial(ep: &Endpoint, shared: &Arc<Shared>, k: KeyId) {
    let retained = lock(&sh.pending).len(&k) > 0;
    let _ = (ep, retained);
}
`;

// Default stays true. The real downgrade assigns with '='. The old colon regex does not see it.
const IROH_EQUALS_OFF = `impl Default for IrohOptions {
    fn default() -> IrohOptions {
        IrohOptions { lan_discovery: true }
    }
}
fn after_default() {}
impl IrohNode {
    pub fn start_with_gateway(id: &Identity, mut opts: IrohOptions) -> Result<IrohNode, String> {
        if opts.lan_discovery && !cfg!(feature = "iroh-mdns") {
            opts.lan_discovery = false;
        }
        let _ = id;
        Ok(todo())
    }
    pub fn wake(&self) {}
}
fn start_dial(ep: &Endpoint, shared: &Arc<Shared>, k: KeyId) {
    let retained = lock(&sh.pending).len(&k) > 0;
    let _ = retained;
}
`;

// The Electron renderer and the bridge: every shared channel listed, the Settled shelf drawn, and the sidebar read from
// a snapshot the bridge answers off its socket thread. The transcript (thread.tsx) opens a page by its artifact id.
const RENDERER = `const shelves = ["Active", "Settled"];
const channels = home.channels.map((c) => <Channel key={c.id} c={c} />);
const rows = home.workbench.threads.map(row);
const drawn = <>{shelves.map(shelf)}</>;
`;
const TRANSCRIPT = `const open = (a) => call("artifact", { id: a.id });
`;
const BRIDGE = `fn answer(api: Api, req: Request) {
    tokio::task::spawn_blocking(move || rpc::dispatch(&api, req));
}
`;

const CLEAN = {
  'crates/seq-shell/src/live/harness.rs': `pub fn show() {
    let p = page_from_show(data)?;
    Page { open: true, body: p }
}
`,
  'desktop/src/main.tsx': RENDERER,
  'desktop/src/thread.tsx': TRANSCRIPT,
  'crates/seq-bridge/src/main.rs': BRIDGE,
  'crates/seq-shell/src/peers/commands.rs': `pub fn device_link() {}
`,
  'crates/seq-peer/src/iroh.rs': IROH_FIXED,
  'crates/seq-shell/Cargo.toml': CARGO_MDNS,
  'crates/seq-shell/src/peers/machine.rs': `fn queue_runs(&mut self, prompts: Vec<PeerPrompt>, hosted: bool) {
    let _ = (prompts, hosted);
    let envelope = PilotEnvelope {
        pilot_id: id,
        name: name.into(),
        model: model.into(),
        mode: mode.into(),
    };
    self.runs.push(envelope);
}
pub fn tap_chat(&self) {}
`,
  'crates/seq-shell/src/peers/runner.rs': `pub fn plan(req: &RunRequest) -> Result<RunPlan, String> {
    let envelope: &PilotEnvelope = &req.envelope;
    if envelope.pilot_id.is_empty() || envelope.model.is_empty() || envelope.mode.is_empty() {
        return Err("pilot envelope is incomplete".into());
    }
    Ok(RunPlan { teammate: Some(envelope.pilot_id.clone()) })
}
pub fn sent_model() {}
`,
  'crates/seq-shell/src/peers/iroh_net.rs': `pub fn options(key: &KeyId, s: &PeersSettings) -> IrohOptions {
    IrohOptions {
        lan_discovery: s.lan_discovery,
        outbox_dir: Some(s.outbox_dir.clone()),
        ..IrohOptions::default()
    }
}
`,
};

function writeTree(root, files) {
  for (const [rel, body] of Object.entries(files)) {
    const full = join(root, rel);
    mkdirSync(dirname(full), { recursive: true });
    writeFileSync(full, body.replace(/\r\n/g, '\n'));
  }
}

function withTree(files, fn) {
  const root = mkdtempSync(join(tmpdir(), 'v2-checks-'));
  try {
    writeTree(root, files);
    return fn(root);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

function item(burndown, id) {
  const found = burndown.find((b) => b.id === id);
  assert.ok(found, `missing burndown id ${id}`);
  return found;
}

function fixed(files, id) {
  return withTree(files, (root) => item(runChecks(root).burndown, id).fixed);
}

test('v2-checks passes all hard repository guards and lists the ten burndown ids', () => {
  const { hardFailures, burndown } = runChecks(process.cwd());
  assert.deepEqual(hardFailures, []);
  assert.deepEqual(burndown.map((b) => b.id), IDS);
});

test('current tree passes all ten burndown checks, token-map-parity included', () => {
  // Contract change: token-map-parity was OPEN while theme.rs disagreed with the GPUI contract
  // token table (34 rows). The desktop's theme.css holds Round 18's computed values, so the id is
  // closed and nothing allows it.
  const { burndown } = runChecks(process.cwd());
  for (const id of IDS) assert.equal(item(burndown, id).fixed, true, id);
  assert.deepEqual(item(burndown, 'token-map-parity').mismatches, []);
});

test('isMainModule matches resolved paths on Windows and POSIX', () => {
  const scriptPath = resolve('scripts/v2-checks.mjs');
  const scriptUrl = pathToFileURL(scriptPath).href;
  assert.equal(isMainModule(scriptUrl, scriptPath), true);
  assert.equal(isMainModule(scriptUrl, 'scripts/v2-checks.mjs'), true);
  assert.equal(isMainModule(scriptUrl, resolve('scripts/other.mjs')), false);
  assert.equal(isMainModule(scriptUrl, undefined), false);
});

test('CLI entry prints the ten-id burndown and audit mode exits 0', () => {
  const scriptPath = resolve('scripts/v2-checks.mjs');
  const out = execFileSync(process.execPath, [scriptPath], { encoding: 'utf8', windowsHide: true });
  assert.match(out, /Nova v2 fast checks \((\d+(?:\.\d+)?) ms\)/);
  const elapsed = Number(out.match(/Nova v2 fast checks \((\d+(?:\.\d+)?) ms\)/)[1]);
  assert.ok(elapsed < 300, `expected under 300 ms, got ${elapsed}`);
  assert.match(out, /Architecture burndown:\s+\d+\/10 resolved/);
  for (const id of ['lan-discovery-enabled', 'no-sidebar-fg-lock', 'remote-pilot-envelope', 'durable-peer-queue']) {
    assert.match(out, new RegExp(`\\[PASS\\].*${id}`));
  }
  assert.match(out, /\[PASS\].*token-map-parity/);
});

test('--strict exits 0 on the current tree with nothing allowed', () => {
  const scriptPath = resolve('scripts/v2-checks.mjs');
  const out = execFileSync(process.execPath, [scriptPath, '--strict'], { encoding: 'utf8', windowsHide: true });
  assert.match(out, /Architecture burndown:\s+10\/10 resolved/);
});

// The script reads the tree at its working directory. The clean fixture has no contract table, so
// token-map-parity is the one open id there: the strict cases below run against it, with the two
// files the hard guards ask for.
const HARD = { 'docs/plans/NOVA-V2-MASTER-PLAN.md': '# Plan\n', '.github/workflows/ci.yml': "jobs:\n  scripts:\n    steps:\n      - run: node --test 'scripts/*.test.mjs'\n" };
function strictIn(files, args) {
  const scriptPath = resolve('scripts/v2-checks.mjs');
  return withTree({ ...files, ...HARD }, (root) => execFileSync(process.execPath, [scriptPath, ...args], { encoding: 'utf8', windowsHide: true, cwd: root }));
}

test('--strict exits non-zero while a burndown id is open', () => {
  let failed = false;
  try {
    strictIn(CLEAN, ['--strict']);
  } catch (err) {
    failed = true;
    assert.notEqual(err.status, 0);
    const text = `${err.stdout || ''}\n${err.stderr || ''}`;
    assert.match(text, /Architecture burndown:\s+\d+\/10 resolved/);
    assert.match(text, /Strict mode failed/);
  }
  assert.equal(failed, true);
});

test('a clean fixture passes every structural id and still leaves token-map-parity open', () => {
  withTree(CLEAN, (root) => {
    const { burndown } = runChecks(root);
    assert.deepEqual(burndown.map((b) => b.id), IDS);
    for (const id of IDS) {
      if (id === 'token-map-parity') assert.equal(item(burndown, id).fixed, false, id);
      else assert.equal(item(burndown, id).fixed, true, id);
    }
  });
});

test('planted open: false is OPEN and open: true is PASS', () => {
  const openFalse = `pub fn show() {
    let p = page_from_show(data)?;
    Page { open: false }
}
`;
  assert.equal(fixed({ ...CLEAN, 'crates/seq-shell/src/live/harness.rs': openFalse }, 'page-open-flag'), false);
  assert.equal(fixed(CLEAN, 'page-open-flag'), true);
});

test('planted fn device_teammate is OPEN and its absence is PASS', () => {
  const planted = `pub fn device_teammate(s: &Store, key: &str, name: &str) {}
`;
  assert.equal(fixed({ ...CLEAN, 'crates/seq-shell/src/peers/commands.rs': planted }, 'no-auto-device-pilot'), false);
  assert.equal(fixed(CLEAN, 'no-auto-device-pilot'), true);
});

test('lan_discovery = false inside start_with_gateway is OPEN even though the colon regex misses it', () => {
  assert.equal(/lan_discovery:\s*false/.test(IROH_EQUALS_OFF), false);
  assert.equal(
    fixed(
      { ...CLEAN, 'crates/seq-peer/src/iroh.rs': IROH_EQUALS_OFF, 'crates/seq-shell/Cargo.toml': CARGO_MDNS },
      'lan-discovery-enabled',
    ),
    false,
  );
  assert.equal(
    fixed(
      { ...CLEAN, 'crates/seq-peer/src/iroh.rs': IROH_EQUALS_OFF, 'crates/seq-shell/Cargo.toml': CARGO_NO_MDNS },
      'lan-discovery-enabled',
    ),
    false,
  );
});

test('default lan_discovery: true without seq-peer/iroh-mdns is OPEN', () => {
  assert.equal(
    fixed({ ...CLEAN, 'crates/seq-shell/Cargo.toml': CARGO_NO_MDNS }, 'lan-discovery-enabled'),
    false,
  );
});

test('a unit-test lan_discovery: false does not fail the check once the app path is fixed', () => {
  const iroh = `${IROH_FIXED}
mod tests {
    fn connecting_send_queues_instead_of_returning_offline() {
        let _opts = IrohOptions { lan_discovery: false };
    }
}
`;
  assert.match(iroh, /lan_discovery:\s*false/);
  assert.equal(fixed({ ...CLEAN, 'crates/seq-peer/src/iroh.rs': iroh }, 'lan-discovery-enabled'), true);
});

test('a renderer that locks or loads on the sidebar path, or a bridge that answers on its socket thread, is OPEN', () => {
  // Contract change: the GPUI sidebar (native/scenes) is gone; the check reads the Electron renderer and the bridge.
  assert.equal(fixed({ ...CLEAN, 'desktop/src/main.tsx': RENDERER + 'const s = store.lock();\n' }, 'no-sidebar-fg-lock'), false);
  assert.equal(fixed({ ...CLEAN, 'desktop/src/main.tsx': RENDERER + 'const fs = require("node:fs");\n' }, 'no-sidebar-fg-lock'), false);
  assert.equal(fixed({ ...CLEAN, 'crates/seq-bridge/src/main.rs': 'fn answer(api: Api, req: Request) { rpc::dispatch(&api, req); }\n' }, 'no-sidebar-fg-lock'), false);
  assert.equal(fixed({ ...CLEAN, 'desktop/src/main.tsx': RENDERER.replace('home.workbench.threads', 'home.threads') }, 'no-sidebar-fg-lock'), false);
  assert.equal(fixed(CLEAN, 'no-sidebar-fg-lock'), true);
});

test('a renderer that filters shared channels or drops the artifact id is OPEN', () => {
  const filtered = RENDERER.replace('home.channels.map(', 'home.channels.filter((c) => !c.mine).map(');
  assert.equal(fixed({ ...CLEAN, 'desktop/src/main.tsx': filtered }, 'peer-id-collision'), false);
  assert.equal(fixed(CLEAN, 'peer-id-collision'), true);
  // Contract change: the transcript, which opens a page, moved from main.tsx to thread.tsx.
  const dropped = TRANSCRIPT.replace('call("artifact", { id: a.id })', 'call("artifact", { id: a.thread })');
  assert.equal(fixed({ ...CLEAN, 'desktop/src/thread.tsx': dropped }, 'artifact-key-preserved'), false);
  assert.equal(fixed({ ...CLEAN, 'desktop/src/thread.tsx': '', 'desktop/src/main.tsx': RENDERER + TRANSCRIPT }, 'artifact-key-preserved'), false);
  assert.equal(fixed(CLEAN, 'artifact-key-preserved'), true);
  assert.equal(fixed({ ...CLEAN, 'desktop/src/main.tsx': RENDERER.replace('{shelves.map(shelf)}', '{shelves.slice(0, 1).map(shelf)}') }, 'settled-threads-visible'), false);
});

test('PilotEnvelope in another item does not pass remote-pilot-envelope', () => {
  const machine = `pub struct PilotEnvelope { pub pilot_id: String }
fn queue_runs(&mut self, hosted: bool) {
    let place = match hosted {
        true => self.device_place(),
        false => Default::default(),
    };
    let _ = place;
}
pub fn tap_chat(&self) {}
`;
  const runner = `pub fn plan(req: &RunRequest) -> RunPlan {
    RunPlan { teammate: req.pilot.clone() }
}
pub fn sent_model() {}
`;
  assert.equal(
    fixed(
      {
        ...CLEAN,
        'crates/seq-shell/src/peers/machine.rs': machine,
        'crates/seq-shell/src/peers/runner.rs': runner,
      },
      'remote-pilot-envelope',
    ),
    false,
  );
});

test('member path Default::default stays OPEN even when queue_runs names PilotEnvelope', () => {
  const machine = `fn queue_runs(&mut self, hosted: bool) {
    let envelope = PilotEnvelope { pilot_id: "p".into() };
    let place = match hosted {
        true => envelope,
        false => Default::default(),
    };
    let _ = place;
}
pub fn tap_chat(&self) {}
`;
  assert.equal(
    fixed({ ...CLEAN, 'crates/seq-shell/src/peers/machine.rs': machine }, 'remote-pilot-envelope'),
    false,
  );
});

test('queue_runs embedding an envelope is OPEN when plan() never reads it', () => {
  const runner = `pub fn plan(req: &RunRequest) -> RunPlan {
    RunPlan { teammate: req.pilot.clone() }
}
pub fn sent_model() {}
`;
  assert.equal(
    fixed({ ...CLEAN, 'crates/seq-shell/src/peers/runner.rs': runner }, 'remote-pilot-envelope'),
    false,
  );
});

test('plan() forcing teammate: None is OPEN', () => {
  const runner = `pub fn plan(req: &RunRequest) -> RunPlan {
    let envelope: &PilotEnvelope = &req.envelope;
    let _ = envelope;
    RunPlan { teammate: None }
}
pub fn sent_model() {}
`;
  assert.equal(
    fixed({ ...CLEAN, 'crates/seq-shell/src/peers/runner.rs': runner }, 'remote-pilot-envelope'),
    false,
  );
});

test('durable-peer-queue stays OPEN when pending.remove is gone but the shell sets no outbox', () => {
  const net = `pub fn options(key: &KeyId, s: &PeersSettings) -> IrohOptions {
    // outbox_dir: Some(dir) would survive a restart. This build does not set it.
    IrohOptions {
        lan_discovery: s.lan_discovery,
        ..IrohOptions::default()
    }
}
`;
  assert.equal(fixed({ ...CLEAN, 'crates/seq-shell/src/peers/iroh_net.rs': net }, 'durable-peer-queue'), false);
});

test('durable-peer-queue stays OPEN when a test module is the only outbox_dir: Some', () => {
  const net = `pub fn options(key: &KeyId, s: &PeersSettings) -> IrohOptions {
    let _ = (key, s);
    IrohOptions::default()
}
#[cfg(test)]
mod tests {
    #[test]
    fn brace_in_a_string_must_not_reveal_the_fixture() {
        let _ = "brace } here";
        let _ = IrohOptions { outbox_dir: Some(dir) };
    }
}
`;
  assert.equal(fixed({ ...CLEAN, 'crates/seq-shell/src/peers/iroh_net.rs': net }, 'durable-peer-queue'), false);
});

test('durable-peer-queue stays OPEN when start_dial still removes pending', () => {
  const iroh = IROH_FIXED.replace(
    'let retained = lock(&sh.pending).len(&k) > 0;',
    'lock(&sh.pending).remove(&k);',
  );
  assert.notEqual(iroh, IROH_FIXED);
  assert.equal(fixed({ ...CLEAN, 'crates/seq-peer/src/iroh.rs': iroh }, 'durable-peer-queue'), false);
});

test('shell outbox_dir: Some and a dial that keeps frames is PASS', () => {
  assert.equal(fixed(CLEAN, 'durable-peer-queue'), true);
});

test('a note that token-map-parity passed does not flip the id', () => {
  const files = {
    ...CLEAN,
    'crates/seq-guards/tests/token_map.rs': '// token-map-parity PASS\n',
    '.audit/token-map-parity.txt': 'cargo nextest run -p seq-guards --locked\nPASS\n',
  };
  assert.equal(fixed(files, 'token-map-parity'), false);
});

const CONTRACT_PAIR = `## 2. Tokens

| CSS var | Light | Dark | Off4 | \`nova_kit\` |
|---|---|---|---|---|
| \`--bg\` | \`#ffffff\` (\`round-18.html:14\`) | \`#141414\` (\`round-18.html:13\`) | | \`Theme::bg\` light \`0xffffff\`, dark \`0x141414\` |
`;

const THEME_PAIR = `:root {
  --bg: #ffffff;
}
:root.dark {
  --bg: #141414;
}
`;

const THEME_MISMATCH = `:root {
  --bg: #ffffff;
}
:root.dark {
  --bg: #000000;
}
`;

function parity(files) {
  return withTree(files, (root) => item(runChecks(root).burndown, 'token-map-parity'));
}

test('a planted matching theme pair passes token-map-parity', () => {
  const row = parity({
    ...CLEAN,
    'docs/design/v2/GPUI-CONTRACT.md': CONTRACT_PAIR,
    'desktop/src/theme.css': THEME_PAIR,
  });
  assert.equal(row.fixed, true);
  assert.deepEqual(row.mismatches, []);
  assert.ok(row.tokens.includes('--bg'));
});

test('a planted theme mismatch is reported and does not pass', () => {
  const row = parity({
    ...CLEAN,
    'docs/design/v2/GPUI-CONTRACT.md': CONTRACT_PAIR,
    'desktop/src/theme.css': THEME_MISMATCH,
  });
  assert.equal(row.fixed, false);
  assert.ok(row.mismatches.some((m) => m.token === '--bg' && m.kind === 'DIFF' && m.side === 'dark'));
});

test('a planted token the theme does not define is reported MISSING', () => {
  const contract = `## 2. Tokens

| CSS var | Light | Dark | Off4 | \`nova_kit\` |
|---|---|---|---|---|
| \`--s3\` | \`#dfdfdf\` | \`#303030\` | | \`MISSING\` |
| \`--bg\` | \`#ffffff\` | \`#141414\` | | \`Theme::bg\` |
`;
  const row = parity({
    ...CLEAN,
    'docs/design/v2/GPUI-CONTRACT.md': contract,
    'desktop/src/theme.css': THEME_PAIR,
  });
  assert.equal(row.fixed, false);
  assert.ok(row.mismatches.some((m) => m.token === '--s3' && m.kind === 'MISSING'));
  assert.equal(row.mismatches.some((m) => m.token === '--bg'), false);
});

test("renderer token parity catches a missing variable and a wrong dark palette", async () => {
  const {cssTokenReport}=await import("./v2-checks.mjs");
  const contract=readFileSync(resolve("docs/design/v2/GPUI-CONTRACT.md"),"utf8");
  const css=readFileSync(resolve("desktop/src/theme.css"),"utf8");
  assert.ok(cssTokenReport(contract,css).fixed);
  // Changed expectation: the dark ground is now #101010, so the planted wrong palette replaces that value.
  const planted = css.replace("--bg: #101010","--bg: #123456");
  assert.notEqual(planted, css, "the plant lands");
  for (const broken of [css.replace("--bg:", "--removed:"), planted]) {
    assert.ok(cssTokenReport(contract,broken).mismatches.some(m=>m.token==="--bg"));
  }
});

test('token-map-parity reads every token row from the real contract table', () => {
  const md = readFileSync(resolve('docs/design/v2/GPUI-CONTRACT.md'), 'utf8').replace(/\r\n/g, '\n');
  const section = md.split('## 2. Tokens')[1].split('### Literals')[0];
  const fromTable = [];
  for (const line of section.split('\n')) {
    if (!line.startsWith('|')) continue;
    const cell = line.split('|')[1] || '';
    if (!cell.includes('--')) continue;
    for (const m of cell.matchAll(/`--([a-z0-9-]+)`/g)) fromTable.push(`--${m[1]}`);
  }
  assert.ok(fromTable.length >= 40, `control: the contract table has many token rows (${fromTable.length})`);
  const row = item(runChecks(process.cwd()).burndown, 'token-map-parity');
  assert.ok(Array.isArray(row.tokens), 'the check returns the tokens it read');
  for (const name of fromTable) {
    assert.ok(row.tokens.includes(name), `contract token ${name} was not read`);
  }
  assert.ok(row.tokens.length >= fromTable.length);
  assert.equal(row.fixed, row.mismatches.length === 0);
});

test('ci.yml runs the script tests, so --strict with nothing allowed gates every pull request', () => {
  // Contract change: v2-fast.yml ran the script itself; it duplicated ci.yml and is gone. The scripts job runs this file,
  // whose '--strict exits 0 on the current tree with nothing allowed' case is the gate.
  const yml = readFileSync(resolve('.github/workflows/ci.yml'), 'utf8');
  assert.match(yml, /node --test 'scripts\/\*\.test\.mjs'/);
  assert.doesNotMatch(yml, /--allow|V2_CHECKS_ALLOW/);
  assert.deepEqual(withTree({ ...CLEAN, 'docs/plans/NOVA-V2-MASTER-PLAN.md': '# Plan\n' }, (root) => runChecks(root).hardFailures), ['Missing .github/workflows/ci.yml'], 'control: a tree without the workflow fails');
});

test('--strict --allow token-map-parity exits 0 while that id is the only open one', () => {
  const out = strictIn(CLEAN, ['--strict', '--allow', 'token-map-parity']);
  assert.match(out, /\[OPEN\].*token-map-parity/);
  assert.match(out, /\[PASS\].*page-open-flag/);
});

test('--strict --allow of a passing id still fails while another id is open', () => {
  let failed = false;
  try {
    strictIn(CLEAN, ['--strict', '--allow', 'page-open-flag']);
  } catch (err) {
    failed = true;
    assert.notEqual(err.status, 0);
    assert.match(`${err.stdout || ''}\n${err.stderr || ''}`, /Strict mode failed/);
  }
  assert.equal(failed, true);
});

test('settled-threads-visible holds while the renderer draws the Settled shelf, mapped or pinned below the scroller', async () => {
  const { rendererShowsSettled } = await import('./v2-checks.mjs');
  const decl = 'const shelves = ["Pinned", "Active", "Settled"];\n';
  assert.equal(rendererShowsSettled(decl + '{shelves.map(shelf)}'), true, 'every shelf mapped');
  assert.equal(rendererShowsSettled(decl + '{shelves.slice(0, 2).map(shelf)}\n{shelf("Settled", 2)}'), true, 'Settled pinned below');
  assert.equal(rendererShowsSettled(decl + '{shelves.slice(0, 2).map(shelf)}'), false, 'Settled named but never drawn');
  assert.equal(rendererShowsSettled('{shelves.map(shelf)}'), false, 'no Settled shelf at all');
  assert.equal(rendererShowsSettled(readFileSync(resolve('desktop/src/main.tsx'), 'utf8')), true, 'the real renderer');
});
