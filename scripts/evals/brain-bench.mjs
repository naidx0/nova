// Offline comparison against the last revision before code evidence and idle briefs.
// Both binaries run the same Rust fixture. Only the old API adapter differs.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import assert from "node:assert/strict";

const root = fileURLToPath(new URL("../../", import.meta.url));
const base = "90b6c1bd0ff8fbeefd1b45143c4aa31a90385b7f";
const scratch = mkdtempSync(join(tmpdir(), "brain-bench-"));
const example = "crates/core/examples/brain_bench";
function measure(cwd) {
  const args = ["run", "--offline", "--locked", "--quiet", "-p", "sequence-core", "--example", "brain_bench"];
  return JSON.parse(execFileSync("cargo", args, {
    cwd, encoding: "utf8", stdio: ["ignore", "pipe", "inherit"], windowsHide: true,
    env: { ...process.env, CARGO_TARGET_DIR: join(root, "target", "brain-bench") },
  }));
}
try {
  const input = execFileSync("git", ["archive", base, "Cargo.toml", "Cargo.lock", "crates", ".claude/agents"], {
    cwd: root, maxBuffer: 128 * 1024 * 1024, windowsHide: true,
  });
  execFileSync("tar", ["-xf", "-", "-C", scratch], { input, windowsHide: true });
  mkdirSync(join(scratch, example), { recursive: true });
  copyFileSync(join(root, example, "main.rs"), join(scratch, example, "main.rs"));
  writeFileSync(join(scratch, example, "adapter.rs"), `
use sequence_core::{store::Message, Store};
pub fn packet(_: &Store, _: i64, history: &[Message]) -> String {
    sequence_core::context::pack_handoff_at(&[], history, "library only", "Claude", "partial reply", 24000, None).prompt
}
pub fn prepare(_: &Store, _: i64) -> bool { false }
`);
  const before = measure(scratch);
  const after = measure(root);
  console.log("Base", base, "vs working tree. In-memory SQLite, dev build, 200 turns, 501 wake samples.");
  console.table({ before, after });
  assert.equal(before.leaks, 1);
  assert.equal(before.stale, 1);
  assert.equal(before.fields, 3);
  assert.equal(after.leaks, 0);
  assert.equal(after.stale, 0);
  assert.equal(after.flags, 1);
  assert.equal(after.fields, 8);
  assert.equal(after.cache, true);
} finally {
  rmSync(scratch, { recursive: true, force: true });
}
