#!/usr/bin/env node
// Fails when a binary about to ship carries a debug-only switch, found by the marker string its code holds:
// - seq-vault's test switch (crates/seq-vault/src/test_switch.rs), which keeps every secret in a throwaway store instead
//   of the OS credential store;
// - seq-peer's `local-relay-ca` (crates/seq-peer/src/local_relay_ca.rs), which trusts a run's own relay root.
// Each marker is read from its source, never copied here.
// Usage: node scripts/test-switch-check.mjs <binary>...   (release.yml and scripts/release-local.sh, after the builds)
import { readFileSync, realpathSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");

/** The debug-only switches a shipped binary must not carry: where each marker is, and what the switch does. */
export const SWITCHES = [
  { file: "crates/seq-vault/src/test_switch.rs", what: "seq-vault's test switch (`testing`)" },
  { file: "crates/seq-peer/src/local_relay_ca.rs", what: "seq-peer's `local-relay-ca`, which trusts a run's own relay root" },
];

/** The marker a switch's code holds, from its own source (the test switch's by default). */
export function marker(src = readFileSync(join(ROOT, SWITCHES[0].file), "utf8"), file = SWITCHES[0].file) {
  const m = /pub const MARKER: &str = "([^"]+)";/.exec(src);
  if (!m) throw new Error(`no MARKER in ${file}`);
  return m[1];
}

/** The files among `paths` that carry the marker; `read` returns a file's bytes. */
export function carriers(paths, mark = marker(), read = (p) => readFileSync(p)) {
  const needle = Buffer.from(mark);
  return paths.filter((p) => read(p).includes(needle));
}

function main(paths) {
  if (paths.length === 0) {
    console.error("usage: node scripts/test-switch-check.mjs <binary>...");
    return 2;
  }
  let bad = 0;
  for (const { file, what } of SWITCHES) {
    for (const p of carriers(paths, marker(readFileSync(join(ROOT, file), "utf8"), file))) {
      console.error(`${p}: built with ${what}; a shipped binary must not have it`);
      bad++;
    }
  }
  if (bad === 0) console.log(`test-switch-check: ${paths.length} binaries without a debug-only switch`);
  return bad ? 1 : 0;
}

// Real paths on both sides: node resolves this module through symlinks (and junctions, drive-letter case) while argv[1]
// keeps the path as typed, so a plain compare would skip main() and exit 0 having scanned nothing.
const real = (p) => realpathSync.native(p);
if (process.argv[1] && real(process.argv[1]) === real(fileURLToPath(import.meta.url))) process.exit(main(process.argv.slice(2)));
