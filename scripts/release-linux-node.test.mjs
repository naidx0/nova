// scripts/release-linux-node.sh: Linux seq-node for a local release, built in Docker. The build itself is proved by
// scripts/test-install-node.sh; here: it parses, and a CPU it cannot build is refused before Docker is touched.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, existsSync, readdirSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPT = path.join(path.dirname(fileURLToPath(import.meta.url)), "release-linux-node.sh");

test("scripts/release-linux-node.sh parses", () => {
  assert.equal(spawnSync("sh", ["-n", SCRIPT], { windowsHide: true }).status, 0);
});

test("an unknown CPU is refused before any build, and nothing is packed", () => {
  const out = mkdtempSync(path.join(tmpdir(), "release-linux-node-"));
  try {
    // docker is not on this PATH: a refusal that reached Docker would fail differently.
    // PATH is narrowed inside the shell: Windows cannot find `sh` itself on a narrowed one.
    const r = spawnSync("sh", ["-c", 'PATH=/usr/bin:/bin exec sh "$0" riscv64', SCRIPT], { encoding: "utf8", windowsHide: true, env: { ...process.env, SEQ_RELEASE_OUT: out } });
    assert.equal(r.status, 2, r.stdout + r.stderr);
    assert.match(r.stderr, /unknown CPU riscv64/);
    assert.deepEqual(readdirSync(out), []);
  } finally { rmSync(out, { recursive: true, force: true }); }
});
