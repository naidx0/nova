// Run: node --test scripts/windows-scripts.test.mjs   (Windows only; skipped elsewhere)
// Static and refusal checks for setup-windows.ps1 and measure-footprint.ps1. Nothing is installed,
// built or launched: every case here exits before it would.
import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, writeFileSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve, dirname, parse } from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const skip = process.platform !== "win32" && "PowerShell 5.1 scripts";
const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const setup = join(root, "scripts", "setup-windows.ps1");
const measure = join(root, "scripts", "measure-footprint.ps1");
const dir = mkdtempSync(join(tmpdir(), "seq-winscripts-"));
test.after(() => rmSync(dir, { recursive: true, force: true }));

const ps = (file, ...args) =>
  spawnSync("powershell.exe", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", file, ...args], { encoding: "utf8", windowsHide: true });

for (const file of [setup, measure]) {
  test(`${file.split(/[\\/]/).pop()} parses and is plain ASCII`, { skip }, () => {
    const parser = `$e=$null;$t=$null;[void][System.Management.Automation.Language.Parser]::ParseFile('${file}',[ref]$t,[ref]$e);exit $e.Count`;
    const r = spawnSync("powershell.exe", ["-NoProfile", "-Command", parser], { encoding: "utf8", windowsHide: true });
    assert.equal(r.status, 0, "parse errors");
    const bytes = readFileSync(file);
    assert.ok(bytes.every((b) => b < 128), "non-ASCII byte (PowerShell 5.1 reads BOM-less files as ANSI)");
    assert.ok(!bytes.includes(Buffer.from([0xc2, 0xb7])), "U+00B7");
  });
}

test("setup refuses a -Dest it could damage", { skip }, () => {
  const driveRoot = parse(root).root;
  const nonEmpty = join(dir, "not-a-copy");
  const mk = spawnSync("powershell.exe", ["-NoProfile", "-Command", `New-Item -ItemType Directory -Force '${nonEmpty}' | Out-Null; Set-Content '${join(nonEmpty, "keep.txt")}' x`], { windowsHide: true });
  assert.equal(mk.status, 0);
  for (const [dest, why] of [
    [driveRoot, "drive root"],
    [join(root, "scripts"), "inside the repo"],
    [dirname(root), "contains the repo"],
    [nonEmpty, "non-empty, not a copy"],
  ]) {
    const r = ps(setup, "-Copy", "-Dest", dest);
    assert.equal(r.status, 1, `${why}: ${r.stdout}${r.stderr}`);
    assert.match(r.stdout, /ERROR: -Dest/, why);
  }
  // Nothing was mirrored into the non-empty folder.
  assert.equal(readFileSync(join(nonEmpty, "keep.txt"), "utf8").trim(), "x");
});

test("setup rejects contradictory flags", { skip }, () => {
  const r = ps(setup, "-Copy", "-NoCopy");
  assert.equal(r.status, 1);
  assert.match(r.stdout, /-Copy and -NoCopy together/);
});

test("measure-footprint names what is missing and exits 1", { skip }, () => {
  const out = join(dir, "x.md");
  let r = ps(measure, "-App", join(dir, "nope.exe"), "-Out", out);
  assert.equal(r.status, 1);
  assert.match(r.stdout, /app not found/);
  const app = join(dir, "app.exe");
  writeFileSync(app, "x");
  r = ps(measure, "-App", app, "-Seqd", join(dir, "nope-seqd.exe"), "-Out", out);
  assert.equal(r.status, 1);
  assert.match(r.stdout, /seqd not found/);
});
