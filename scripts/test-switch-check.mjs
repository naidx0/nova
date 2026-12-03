#!/usr/bin/env node
// Fails when a binary about to ship carries seq-vault's test switch (crates/seq-vault/src/test_switch.rs): a build with
// it keeps every secret in a throwaway store instead of the OS credential store. The switch's code names its folder with
// MARKER, so a binary that holds the string was built with it. The marker is read from that source, never copied here.
// Usage: node scripts/test-switch-check.mjs <binary>...   (release.yml and scripts/release-local.sh, after the builds)
import { readFileSync, realpathSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");

/** The marker the test switch's code holds, from its own source. */
export function marker(src = readFileSync(join(ROOT, "crates/seq-vault/src/test_switch.rs"), "utf8")) {
  const m = /pub const MARKER: &str = "([^"]+)";/.exec(src);
  if (!m) throw new Error("no MARKER in crates/seq-vault/src/test_switch.rs");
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
  const bad = carriers(paths);
  for (const p of bad) console.error(`${p}: built with seq-vault's test switch (\`testing\`); a shipped binary must not have it`);
  if (bad.length === 0) console.log(`test-switch-check: ${paths.length} binaries without the test switch`);
  return bad.length ? 1 : 0;
}

// Real paths on both sides: node resolves this module through symlinks (and junctions, drive-letter case) while argv[1]
// keeps the path as typed, so a plain compare would skip main() and exit 0 having scanned nothing.
const real = (p) => realpathSync.native(p);
if (process.argv[1] && real(process.argv[1]) === real(fileURLToPath(import.meta.url))) process.exit(main(process.argv.slice(2)));
