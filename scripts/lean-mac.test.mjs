// scripts/bench/lean-mac.sh: the Mac lean bench. These pin what can be pinned without a built app: it parses, it refuses a
// missing exe (exit 2) and an unknown mode (exit 64), and `size` reports a real file's byte count.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, writeFileSync, readFileSync, chmodSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPT = path.join(path.dirname(fileURLToPath(import.meta.url)), "bench/lean-mac.sh");
// The script launches the exe it is given: here a stub, but the guard (qa-isolation) wants every launcher to name its own data dir.
const DATA = mkdtempSync(path.join(tmpdir(), "lean-mac-data-"));
const run = (...a) => spawnSync("bash", [SCRIPT, ...a], { encoding: "utf8", env: { ...process.env, SEQUENCE_DATA: DATA }, windowsHide: true });

test("scripts/bench/lean-mac.sh parses", () => {
  assert.equal(spawnSync("bash", ["-n", SCRIPT], { windowsHide: true }).status, 0);
});

test("lean-mac.sh refuses a missing exe and an unknown mode", () => {
  assert.equal(run("/no/such/exe", "idle").status, 2);
  const dir = mkdtempSync(path.join(tmpdir(), "lean-mac-"));
  try {
    const exe = path.join(dir, "fake");
    writeFileSync(exe, "#!/bin/sh\nexit 0\n");
    chmodSync(exe, 0o755);
    assert.equal(run(exe, "nonsense").status, 64);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("lean-mac.sh size reports the exe's byte count", { skip: process.platform !== "darwin" }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "lean-mac-"));
  try {
    const exe = path.join(dir, "fake");
    writeFileSync(exe, "#!/bin/sh\nexit 0\n");
    chmodSync(exe, 0o755);
    assert.match(run(exe, "size").stdout, /^17 bytes/);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

// The idle bench stops the app it started: it used to kill only the subshell that launched it, leaving the app running
// (one orphan per bench run).
test("lean-mac.sh idle stops the app it started", { skip: process.platform !== "darwin", timeout: 60_000 }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "lean-mac-"));
  try {
    const exe = path.join(dir, "fake");
    const pidFile = path.join(dir, "pid");
    writeFileSync(exe, `#!/bin/sh\necho $$ > '${pidFile}'\nexec sleep 300\n`);
    chmodSync(exe, 0o755);
    const r = run(exe, "idle", "1", "1");
    assert.equal(r.status, 0, r.stdout + r.stderr);
    const pid = Number(readFileSync(pidFile, "utf8").trim());
    let alive = true;
    try { process.kill(pid, 0); } catch { alive = false; }
    if (alive) process.kill(pid, "SIGKILL");
    assert.equal(alive, false, `the app (pid ${pid}) outlived the bench`);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
