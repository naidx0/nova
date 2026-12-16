// scripts/install.ps1: the one-line Windows install. Served from a local folder (file:///), it must install both exes
// per user with a Start menu shortcut, refuse a download whose checksum does not match (installing nothing), install
// nothing on -DryRun, and with -Fresh list exactly Nova's data, ask once and remove only that. The run cases need
// Windows PowerShell; the static ones run everywhere.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, rmSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { createHash } from "node:crypto";
import { fileURLToPath, pathToFileURL } from "node:url";

const SCRIPT = path.join(path.dirname(fileURLToPath(import.meta.url)), "install.ps1");
const skip = process.platform !== "win32" && "Windows PowerShell";
const asset = "Nova-x86_64-pc-windows-msvc.zip";

test("install.ps1 is plain ASCII and downloads from the Nova releases on naidx0/nova", () => {
  const bytes = readFileSync(SCRIPT);
  assert.ok(bytes.every((b) => b < 128), "PowerShell 5.1 reads a BOM-less file as ANSI");
  const text = bytes.toString("utf8");
  assert.ok(text.includes("'https://github.com/naidx0/nova/releases/latest/download'"));
  assert.ok(text.includes("irm https://github.com/naidx0/nova/releases/latest/download/install.ps1 | iex"));
  assert.doesNotMatch(text, /naidx0\/codeforge/);
});

/** A served folder with a zip of two fake exes and its checksum (`sum` overrides the right one). */
function serve(dir, { sum } = {}) {
  const build = path.join(dir, "build");
  mkdirSync(build, { recursive: true });
  writeFileSync(path.join(build, "sequence.exe"), "app");
  writeFileSync(path.join(build, "seqd.exe"), "seqd");
  writeFileSync(path.join(build, "seq-bridge.exe"), "bridge");
  mkdirSync(path.join(build,"resources/app"),{recursive:true});
  writeFileSync(path.join(build,"resources/app/main.cjs"), "glass");
  mkdirSync(path.join(build, "resources/app/icons"), { recursive: true });
  writeFileSync(path.join(build, "resources/app/icons/nova.ico"), "ico");
  const www = path.join(dir, "www");
  mkdirSync(www, { recursive: true });
  const zip = path.join(www, asset);
  const r = spawnSync("powershell.exe", ["-NoProfile", "-Command", `Compress-Archive -Path '${build}\\*' -DestinationPath '${zip}' -Force`], { windowsHide: true, encoding: "utf8" });
  assert.equal(r.status, 0, r.stderr);
  const right = createHash("sha256").update(readFileSync(zip)).digest("hex");
  writeFileSync(path.join(www, `${asset}.sha256`), `${sum ?? right}  ${asset}\n`);
  return pathToFileURL(www).href;
}

/** A user profile of its own: APPDATA, LOCALAPPDATA and USERPROFILE under `dir`. */
function profile(dir) {
  const p = { APPDATA: path.join(dir, "Roaming"), LOCALAPPDATA: path.join(dir, "Local"), USERPROFILE: path.join(dir, "user") };
  for (const d of Object.values(p)) mkdirSync(d, { recursive: true });
  return p;
}

const run = (dir, base, env, ...args) => spawnSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", SCRIPT,
  "-Prefix", path.join(dir, "Programs", "SequenceNova"), "-StartMenu", path.join(dir, "StartMenu"), "-NoOpen", "-NoPath", ...args],
  { encoding: "utf8", windowsHide: true, env: { ...process.env, ...env, SEQ_BASE_URL: base } });

test("install.ps1 parses", { skip }, () => {
  const parser = `$e=$null;$t=$null;[void][System.Management.Automation.Language.Parser]::ParseFile('${SCRIPT}',[ref]$t,[ref]$e);exit $e.Count`;
  assert.equal(spawnSync("powershell.exe", ["-NoProfile", "-Command", parser], { windowsHide: true }).status, 0);
});

/** The shortcut at `lnk` wears Nova's .ico and carries the AppUserModelID main.cjs gives Nova's windows. */
function shortcutIsNovas(lnk, prefix) {
  // The path travels in the environment, so a quote in it cannot end the PowerShell string.
  const read = (expr) => spawnSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", expr],
    { encoding: "utf8", windowsHide: true, env: { ...process.env, NOVA_TEST_LNK: lnk } });
  // Nova's .ico, never the exe's cached icon, which an update over an older build would keep showing.
  const icon = read("(New-Object -ComObject WScript.Shell).CreateShortcut($env:NOVA_TEST_LNK).IconLocation");
  assert.equal(icon.stdout.trim(), `${path.join(prefix, "resources", "app", "icons", "nova.ico")},0`, icon.stderr);
  // A pinned shortcut and the running window are one taskbar button only when their ids match.
  const id = read("$f = Get-Item -LiteralPath $env:NOVA_TEST_LNK; (New-Object -ComObject Shell.Application).Namespace($f.DirectoryName).ParseName($f.Name).ExtendedProperty('System.AppUserModel.ID')");
  assert.equal(id.stdout.trim(), "app.sequence.next", id.stderr);
}

test("install.ps1 installs both exes per user and adds a Start menu shortcut", { skip }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "install-ps1-"));
  try {
    const r = run(dir, serve(dir), profile(dir));
    assert.equal(r.status, 0, r.stdout + r.stderr);
    const prefix = path.join(dir, "Programs", "SequenceNova");
    assert.equal(readFileSync(path.join(prefix, "sequence.exe"), "utf8"), "app");
    assert.equal(readFileSync(path.join(prefix, "seqd.exe"), "utf8"), "seqd");
    assert.equal(readFileSync(path.join(prefix, "seq-bridge.exe"), "utf8"), "bridge");
    assert.equal(readFileSync(path.join(prefix,"resources/app/main.cjs"),"utf8"),"glass");
    const lnk = path.join(dir, "StartMenu", "Nova.lnk");
    assert.ok(existsSync(lnk), "the Start menu shortcut");
    shortcutIsNovas(lnk, prefix);
    assert.equal(run(dir, serve(dir), profile(dir)).status, 0, "a second run replaces its own install");
    shortcutIsNovas(lnk, prefix);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("install.ps1 refuses a download that does not match its checksum, and installs nothing", { skip }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "install-ps1-"));
  try {
    const r = run(dir, serve(dir, { sum: "0".repeat(64) }), profile(dir));
    assert.notEqual(r.status, 0);
    assert.match(r.stdout + r.stderr, /does not match its checksum/);
    assert.equal(existsSync(path.join(dir, "Programs", "SequenceNova")), false);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("install.ps1 -Fresh lists exactly Nova's data, asks once and removes only that", { skip }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "install-ps1-"));
  try {
    const env = profile(dir);
    const nova = [path.join(env.APPDATA, "app.sequence.next"), path.join(env.USERPROFILE, ".sequence")];
    for (const p of nova) { mkdirSync(p, { recursive: true }); writeFileSync(path.join(p, "x"), "x"); }
    const other = path.join(env.APPDATA, "SomethingElse");
    mkdirSync(other, { recursive: true });
    const dry = run(dir, serve(dir), env, "-Fresh", "-DryRun");
    assert.equal(dry.status, 0, dry.stderr);
    for (const p of nova) assert.ok(dry.stdout.includes(p), `lists ${p}`);
    assert.ok(!dry.stdout.includes(other), "never lists what is not Nova's");
    assert.equal(existsSync(path.join(dir, "Programs")), false, "a dry run installs nothing");
    const asked = run(dir, serve(dir), env, "-Fresh");
    assert.notEqual(asked.status, 0, "no one answered: nothing happens");
    assert.match(asked.stdout + asked.stderr, /nothing was removed or installed/);
    assert.ok(nova.every(existsSync));
    const r = run(dir, serve(dir), env, "-Fresh", "-Yes");
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.equal(nova.filter(existsSync).length, 0, "Nova's data is gone");
    assert.ok(existsSync(other), "the folder beside it stays");
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
