// Run: node --test scripts/measure-footprint.test.mjs   (Windows only; skipped elsewhere)
// The seqd budget in measure-footprint.ps1 must be the per-platform cap from check-footprint.mjs
// (seqdLimit: 7 MiB on Windows MSVC, ticket 285), not a flat 6 MiB. Each case runs the real script
// against a real exe that exits at once (whoami.exe plus the SEQUENCE_DEBUG_PORT marker appended as
// overlay bytes the loader ignores) and a seqd file of an exact size; nothing is built or installed.
import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, writeFileSync, rmSync, copyFileSync, appendFileSync, truncateSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve, dirname, delimiter } from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { seqdLimit } from "./check-footprint.mjs";

// The script shells out to Get-FileHash; this machine's powershell.exe 5.1 lacks it (the Utility
// module DLL is absent from System32) while pwsh has it, so prefer powershell and fall back.
const shell = process.platform === "win32" && ["powershell", "pwsh"].find((s) => {
  const r = spawnSync(s, ["-NoProfile", "-Command", "if (Get-Command Get-FileHash -ErrorAction SilentlyContinue) { exit 0 } else { exit 1 }"], { windowsHide: true });
  return r.status === 0;
});
const skip = (process.platform !== "win32" && "measure-footprint.ps1 measures a Windows exe (whoami.exe as the app) in Windows PowerShell")
  || (!shell && "a Windows PowerShell with Get-FileHash");
const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const measure = resolve(root, "scripts/measure-footprint.ps1");
const dir = mkdtempSync(join(tmpdir(), "seq-measure-footprint-"));
test.after(() => rmSync(dir, { recursive: true, force: true }));

const whoami = join(process.env.SystemRoot ?? "C:\\Windows", "System32", "whoami.exe");
const app = join(dir, "sequence-next.exe");

function sizedSeqd(name, bytes) {
  const p = join(dir, name);
  writeFileSync(p, "");
  truncateSync(p, bytes);
  return p;
}

// node must be on PATH for the script to read the cap; make sure the same node that runs the
// tests is found even when the caller's PATH lacks it.
const env = { ...process.env, PATH: `${dirname(process.execPath)}${delimiter}${process.env.PATH}` };
const run = (seqd) =>
  spawnSync(
    shell,
    ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", measure, "-App", app, "-Seqd", seqd, "-Out", join(dir, "out.md"), "-NoChat"],
    { encoding: "utf8", windowsHide: true, env },
  );

test("the seqd check uses the win32 cap from check-footprint.mjs", { skip }, () => {
  copyFileSync(whoami, app);
  appendFileSync(app, "SEQUENCE_DEBUG_PORT");
  const cap = seqdLimit("win32");
  // The measured MSVC floor (6,917,632 B, docs/bench/seqd-cap-2026-11-08.md) sits between 6 and 7 MiB:
  // the old flat 6 MiB limit failed it, the win32 cap must pass it.
  const floor = run(sizedSeqd("floor.exe", 6_917_632));
  assert.equal(floor.status, 0, floor.stdout + floor.stderr);
  const atCap = run(sizedSeqd("atcap.exe", cap));
  assert.equal(atCap.status, 0, atCap.stdout + atCap.stderr);
  const over = run(sizedSeqd("over.exe", cap + 1));
  assert.equal(over.status, 1, over.stdout + over.stderr);
  assert.match(over.stdout, /OVER BUDGET: seqd/);
});
