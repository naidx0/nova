// scripts/install.sh and scripts/install.ps1, offline: the checksum is checked before anything is unpacked, a wrong or
// missing checksum installs nothing, NOVA_VERSION pins a release and NOVA_INSTALL_DIR the folder, seqd lands on the
// PATH, and release.yml serves what the installers fetch. Nothing here touches the network: downloads come from a
// file:// folder, and the version cases stop at --dry-run. The sh runs need a POSIX sh with curl and shasum (macOS,
// Linux); a fake `uname` and `sysctl` make Linux pass for an Apple silicon Mac up to the unpack. The PowerShell runs
// need Windows.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readlinkSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { createHash } from "node:crypto";
import { fileURLToPath, pathToFileURL } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const SH = path.join(ROOT, "scripts", "install.sh");
const PS1 = path.join(ROOT, "scripts", "install.ps1");
const MAC_ZIP = "Nova-aarch64-apple-darwin.zip";
const WIN_ZIP = "Nova-x86_64-pc-windows-msvc.zip";
const win = process.platform === "win32";
const mac = process.platform === "darwin";
const sha = (bytes) => createHash("sha256").update(bytes).digest("hex");
/** A workflow file as JSON, through PyYAML, as scripts/ci-workflow.test.mjs reads them. */
function load(file) {
  const py = "import sys, json, yaml\nprint(json.dumps(yaml.safe_load(open(sys.argv[1], encoding='utf-8')), default=str))";
  const r = spawnSync(win ? "python" : "python3", ["-I", "-c", py, file], { encoding: "utf8", windowsHide: true });
  assert.equal(r.status, 0, `${file} must parse as YAML (PyYAML): ${r.stderr}`);
  return JSON.parse(r.stdout);
}

test("both installers compare the checksum before they unpack, and refuse an empty one", () => {
  const sh = readFileSync(SH, "utf8");
  const check = sh.indexOf('[ -n "$want" ] && [ "$want" = "$got" ] || fail');
  assert.ok(check > 0, "install.sh compares a non-empty checksum");
  assert.ok(check < sh.indexOf("ditto -x -k"), "install.sh checks before ditto unpacks");
  const ps = readFileSync(PS1, "utf8");
  const pcheck = ps.indexOf("if (-not $want -or $want -ne $got) { Fail");
  assert.ok(pcheck > 0, "install.ps1 compares a non-empty checksum");
  assert.ok(pcheck < ps.indexOf("ExtractToDirectory"), "install.ps1 checks before it extracts");
});

test("release.yml packs the zips the installers fetch, with checksums, and attaches both installers", () => {
  const rel = load(path.join(ROOT, ".github/workflows/release.yml"));
  const pack = rel.jobs.build.steps.find((s) => s.name === "Pack").run;
  assert.match(pack, /zip="Nova-\$\{\{ matrix\.triple \}\}\.zip"/);
  assert.match(pack, /for a in "sequence-\$\{\{ matrix\.triple \}\}\.tar\.gz" "\$zip"; do \$sum "\$a" > "\$a\.sha256"; done/);
  const upload = rel.jobs.build.steps.find((s) => /upload-artifact/.test(s.uses ?? "")).with.path;
  assert.match(upload, /Nova-\$\{\{ matrix\.triple \}\}\.zip\*/);
  const node = rel.jobs.node.steps.find((s) => s.name === "Pack").run;
  for (const f of ["install-node.sh", "install.sh", "install.ps1"]) assert.ok(node.includes(`../scripts/${f}`), `release attaches ${f}`);
  // The asset names agree with the installers and with scripts/release.mjs.
  assert.ok(readFileSync(SH, "utf8").includes('asset="Nova-$triple.zip"'));
  assert.ok(readFileSync(PS1, "utf8").includes('$asset = "Nova-$triple.zip"'));
  assert.ok(readFileSync(path.join(ROOT, "scripts/release.mjs"), "utf8").includes("export const archive = (triple) => `Nova-${triple}.zip`;"));
});

/** The local files `entry` loads with require("./x"), and theirs in turn, as paths relative to desktop/. */
function shipped(entry, read) {
  const seen = new Set();
  const visit = (file) => {
    if (seen.has(file)) return;
    seen.add(file);
    for (const [, dep] of read(file).matchAll(/require\(["']\.\/([^"']+)["']\)/g)) visit(dep);
  };
  visit(entry);
  return [...seen];
}

test("desktop/package.mjs ships every file the main process loads", () => {
  // A packaged app copies only the files package.mjs names; one main.cjs requires but the list misses is a launch
  // that fails at require.
  const pack = readFileSync(path.join(ROOT, "desktop", "package.mjs"), "utf8");
  const list = pack.match(/for \(const f of (\[[^\]]*\])\)\s*\n\s*copy\(join\(src, f\)/);
  assert.ok(list, "package.mjs copies its main-process files from one list");
  const copied = JSON.parse(list[1]);
  const read = (f) => readFileSync(path.join(ROOT, "desktop", f), "utf8");
  const loads = shipped("main.cjs", read).filter((f) => f !== "preload.cjs");
  assert.ok(loads.length >= 6, `the scan found main.cjs's own modules: ${loads}`);
  assert.deepEqual(loads.filter((f) => !copied.includes(f)), [], "main.cjs loads a file the package leaves out");
  assert.ok(copied.includes("preload.cjs"), "the window's preload ships too");
  // Negative control: a planted require is found, and found missing.
  const planted = (f) => (f === "main.cjs" ? read(f) + '\nrequire("./planted.cjs");' : f === "planted.cjs" ? "" : read(f));
  assert.ok(!copied.includes("planted.cjs") && shipped("main.cjs", planted).includes("planted.cjs"));
});

test("desktop/package.mjs signs the Mac bundle again once it has changed it, inner programs first", () => {
  // Copying Electron.app, renaming its executable and adding seq-bridge and seqd broke Electron's signature, so macOS
  // asked again and again whether to trust sequence and seq-bridge. Every change comes first, then the signature.
  const pack = readFileSync(path.join(ROOT, "desktop", "package.mjs"), "utf8");
  const at = (needle) => {
    const i = pack.indexOf(needle);
    assert.ok(i > 0, `package.mjs has ${needle}`);
    return i;
  };
  const changed = Math.max(at('join(bin, "sequence" + suffix)'), at('join(bin, "seqd" + suffix)'), at('join(resources, "package.json")'));
  const bridge = at('sign("--sign", "-", join(bin, "seq-bridge"))');
  const seqd = at('sign("--sign", "-", join(bin, "seqd"))');
  const bundle = at('sign("--deep", "--sign", "-", app)');
  const verify = at('"codesign", ["--verify", "--deep", "--strict", app]');
  assert.ok(changed < bridge && changed < seqd, "the inner programs are signed after the last change");
  assert.ok(bridge < bundle && seqd < bundle, "then the bundle, which seals them");
  assert.ok(bundle < verify, "and a bundle that does not verify fails the package");
  assert.match(pack, /const sign = \(\.\.\.args\) => execFileSync\("codesign", \["--force", \.\.\.args\], \{ windowsHide: true \}\);/);
  assert.match(pack, /if \(mac\) \{\n\s*const app = join\(stage, "Nova\.app"\);/, "only a Mac package signs");
});

test("install.sh clears the download's quarantine flag from the app it moved in", () => {
  const sh = readFileSync(SH, "utf8");
  const moved = sh.indexOf('mv "$new" "$PREFIX/$APP"');
  const cleared = sh.indexOf('xattr -dr com.apple.quarantine "$PREFIX/$APP" 2>/dev/null || true');
  assert.ok(moved > 0 && cleared > moved, "cleared after the move");
  assert.ok(cleared < sh.indexOf('say "Installed $PREFIX/$APP"'), "before the install is reported");
});

// ---- install.sh -------------------------------------------------------------------------------------------------

// Git Bash runs them too: its curl reads file:///C:/ URLs and its sh takes a Windows PATH.

/** A HOME of its own and a PATH whose `uname` and `sysctl` answer as an Apple silicon Mac. */
function macWorld(dir) {
  const home = path.join(dir, "home");
  const bin = path.join(dir, "fakebin");
  mkdirSync(home, { recursive: true });
  mkdirSync(bin, { recursive: true });
  for (const [n, out] of [["uname", "Darwin"], ["sysctl", "1"]]) {
    writeFileSync(path.join(bin, n), `#!/bin/sh\necho ${out}\n`);
    chmodSync(path.join(bin, n), 0o755);
  }
  return { home, PATH: mac ? process.env.PATH : `${bin}${path.delimiter}${process.env.PATH}` };
}

/** A served folder with `bytes` as the Mac zip and `sum` as its checksum file (none when `sum` is null). */
function serveBytes(dir, bytes, sum) {
  const www = path.join(dir, "www");
  mkdirSync(www, { recursive: true });
  writeFileSync(path.join(www, MAC_ZIP), bytes);
  if (sum !== null) writeFileSync(path.join(www, `${MAC_ZIP}.sha256`), sum === undefined ? `${sha(bytes)}  ${MAC_ZIP}\n` : sum);
  return pathToFileURL(www).href;
}

/** HOME under the test folder `dir`, followed by `rest`, in whichever form the shell prints it. */
const home = (dir, rest) => new RegExp(`${path.basename(dir)}[/\\\\]home${rest.replaceAll(".", "\\.")}`);
const sh = (world, env, ...args) => spawnSync("sh", [SH, "--no-open", ...args], {
  encoding: "utf8", windowsHide: true, env: { ...process.env, HOME: world.home, PATH: world.PATH, SEQ_BASE_URL: "", NOVA_VERSION: "", NOVA_INSTALL_DIR: "", ...env },
});

test("install.sh: NOVA_VERSION pins that release and NOVA_INSTALL_DIR the folder; --prefix still wins", () => {
  const dir = mkdtempSync(path.join(tmpdir(), "install-desktop-"));
  try {
    const world = macWorld(dir);
    const to = path.join(dir, "Apps");
    for (const v of ["0.3.0", "v0.3.0"]) {
      const r = sh(world, { NOVA_VERSION: v, NOVA_INSTALL_DIR: to }, "--dry-run");
      assert.equal(r.status, 0, r.stdout + r.stderr);
      assert.ok(r.stdout.includes(`https://github.com/naidx0/nova/releases/download/v0.3.0/${MAC_ZIP}`), r.stdout);
      assert.ok(r.stdout.includes(`install ${to}/Nova.app`), r.stdout);
      // Git Bash shows HOME in its own /tmp form, so match HOME by the test folder's name.
      assert.match(r.stdout, home(dir, "/.local/bin"));
    }
    const latest = sh(world, {}, "--dry-run");
    assert.ok(latest.stdout.includes(`https://github.com/naidx0/nova/releases/latest/download/${MAC_ZIP}`), latest.stdout);
    assert.match(latest.stdout, home(dir, "/Applications/Nova.app"));
    const flag = sh(world, { NOVA_INSTALL_DIR: to }, "--dry-run", "--prefix", path.join(dir, "Flag"));
    assert.ok(flag.stdout.includes(`install ${path.join(dir, "Flag")}/Nova.app`), flag.stdout);
    assert.equal(existsSync(to), false, "a dry run installs nothing");
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("install.sh refuses a NOVA_VERSION that is not a release, before anything else", () => {
  const dir = mkdtempSync(path.join(tmpdir(), "install-desktop-"));
  try {
    const world = macWorld(dir);
    for (const v of ["latest", "0.3", "0.3.0-rc.1", "../../evil/0.3.0", "03.0.0"]) {
      const r = sh(world, { NOVA_VERSION: v }, "--dry-run");
      assert.notEqual(r.status, 0, v);
      assert.match(r.stderr, /NOVA_VERSION must be a release such as 0\.3\.0/, v);
      assert.doesNotMatch(r.stdout, /would download/, v);
    }
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("install.sh installs nothing when the checksum is wrong, missing or empty", () => {
  const bytes = Buffer.from("not really a zip, and never unpacked");
  for (const [name, sum, why] of [
    ["wrong", `${"0".repeat(64)}  ${MAC_ZIP}\n`, /does not match its checksum/],
    ["missing", null, /could not download its checksum/],
    ["empty", "", /does not match its checksum/],
  ]) {
    const dir = mkdtempSync(path.join(tmpdir(), "install-desktop-"));
    try {
      const world = macWorld(dir);
      const to = path.join(dir, "Apps");
      const r = sh(world, { SEQ_BASE_URL: serveBytes(dir, bytes, sum), NOVA_INSTALL_DIR: to });
      assert.notEqual(r.status, 0, name);
      assert.match(r.stderr, why, `${name}: ${r.stderr}`);
      assert.equal(existsSync(to), false, `${name}: nothing is installed`);
      assert.equal(existsSync(path.join(world.home, ".local")), false, `${name}: nothing is linked`);
    } finally { rmSync(dir, { recursive: true, force: true }); }
  }
});

test("install.sh: a right checksum gets past the check (a control for the refusals above)", { skip: mac && "macOS unpacks it for real: scripts/install.test.mjs" }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "install-desktop-"));
  try {
    const world = macWorld(dir);
    const r = sh(world, { SEQ_BASE_URL: serveBytes(dir, Buffer.from("bytes"), undefined), NOVA_INSTALL_DIR: path.join(dir, "Apps") });
    assert.notEqual(r.status, 0, "Linux has no ditto, so it stops at the unpack");
    assert.doesNotMatch(r.stderr, /checksum/, r.stderr);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

/** A served folder with a zipped Nova.app holding executable sequence and seqd, and its checksum. */
function serveApp(dir) {
  const app = path.join(dir, "build", "Nova.app");
  mkdirSync(path.join(app, "Contents", "MacOS"), { recursive: true });
  for (const n of ["sequence", "seqd"]) {
    writeFileSync(path.join(app, "Contents", "MacOS", n), `#!/bin/sh\necho ${n}\n`);
    chmodSync(path.join(app, "Contents", "MacOS", n), 0o755);
  }
  writeFileSync(path.join(app, "Contents", "Info.plist"), '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>app.sequence.next</string></dict></plist>');
  const www = path.join(dir, "www");
  mkdirSync(www, { recursive: true });
  assert.equal(spawnSync("ditto", ["-c", "-k", "--keepParent", app, path.join(www, MAC_ZIP)], { windowsHide: true }).status, 0);
  writeFileSync(path.join(www, `${MAC_ZIP}.sha256`), `${sha(readFileSync(path.join(www, MAC_ZIP)))}  ${MAC_ZIP}\n`);
  return pathToFileURL(www).href;
}

test("install.sh links seqd into ~/.local/bin, and keeps a seqd there that is not a link", { skip: !mac && "macOS (ditto)" }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "install-desktop-"));
  try {
    const world = macWorld(dir);
    const to = path.join(dir, "Apps");
    const r = sh(world, { SEQ_BASE_URL: serveApp(dir), NOVA_INSTALL_DIR: to });
    assert.equal(r.status, 0, r.stdout + r.stderr);
    const link = path.join(world.home, ".local", "bin", "seqd");
    assert.ok(lstatSync(link).isSymbolicLink());
    assert.equal(readlinkSync(link), path.join(to, "Nova.app", "Contents", "MacOS", "seqd"));
    assert.equal(sh(world, { SEQ_BASE_URL: serveApp(path.join(dir, "again")), NOVA_INSTALL_DIR: to }).status, 0, "a second run relinks");
    rmSync(link);
    writeFileSync(link, "mine");
    const kept = sh(world, { SEQ_BASE_URL: serveApp(path.join(dir, "third")), NOVA_INSTALL_DIR: to });
    assert.equal(kept.status, 0, kept.stderr);
    assert.match(kept.stdout, /Kept your own/);
    assert.equal(readFileSync(link, "utf8"), "mine");
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

// ---- install.ps1 ------------------------------------------------------------------------------------------------

const noPs = !win && "Windows PowerShell";

/** A served folder with a zip of the app's four required files and its checksum (`sum` replaces it, null drops it). */
function serveWin(dir, sum) {
  const build = path.join(dir, "build");
  mkdirSync(path.join(build, "resources", "app"), { recursive: true });
  for (const f of ["sequence.exe", "seqd.exe", "seq-bridge.exe", "resources/app/main.cjs"]) writeFileSync(path.join(build, f), f);
  const www = path.join(dir, "www");
  mkdirSync(www, { recursive: true });
  const zip = path.join(www, WIN_ZIP);
  const r = spawnSync("powershell.exe", ["-NoProfile", "-Command", `Compress-Archive -Path '${build}\\*' -DestinationPath '${zip}' -Force`], { windowsHide: true, encoding: "utf8" });
  assert.equal(r.status, 0, r.stderr);
  if (sum !== null) writeFileSync(path.join(www, `${WIN_ZIP}.sha256`), `${sum ?? sha(readFileSync(zip))}  ${WIN_ZIP}\n`);
  return pathToFileURL(www).href;
}

/** A profile of its own (APPDATA, LOCALAPPDATA, USERPROFILE under `dir`), and a registry key of its own for Path. */
function winWorld(dir) {
  const env = { APPDATA: path.join(dir, "Roaming"), LOCALAPPDATA: path.join(dir, "Local"), USERPROFILE: path.join(dir, "user") };
  for (const d of Object.values(env)) mkdirSync(d, { recursive: true });
  const key = `HKCU:\\Software\\NovaInstallTest-${path.basename(dir)}`;
  return { env, key };
}

const ps = (dir, env, ...args) => spawnSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", PS1,
  "-StartMenu", path.join(dir, "StartMenu"), "-NoOpen", ...args],
  { encoding: "utf8", windowsHide: true, env: { ...process.env, SEQ_BASE_URL: "", NOVA_VERSION: "", NOVA_INSTALL_DIR: "", ...env } });
const psRun = (command) => spawnSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", command], { encoding: "utf8", windowsHide: true });

test("install.ps1: NOVA_VERSION pins that release and NOVA_INSTALL_DIR the folder; -Prefix still wins", { skip: noPs }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "install-desktop-"));
  try {
    const { env } = winWorld(dir);
    const to = path.join(dir, "Nova");
    for (const v of ["0.3.0", "v0.3.0"]) {
      const r = ps(dir, { ...env, NOVA_VERSION: v, NOVA_INSTALL_DIR: to }, "-DryRun");
      assert.equal(r.status, 0, r.stdout + r.stderr);
      assert.ok(r.stdout.includes(`https://github.com/naidx0/nova/releases/download/v0.3.0/${WIN_ZIP}`), r.stdout);
      assert.ok(r.stdout.includes(`install ${to} `), r.stdout);
      assert.ok(r.stdout.includes(`would put seqd on your PATH (${path.join(to, "bin")})`), r.stdout);
    }
    const latest = ps(dir, env, "-DryRun");
    assert.ok(latest.stdout.includes(`https://github.com/naidx0/nova/releases/latest/download/${WIN_ZIP}`), latest.stdout);
    assert.ok(latest.stdout.includes(`install ${path.join(env.LOCALAPPDATA, "Programs", "SequenceNova")} `), latest.stdout);
    const flag = ps(dir, { ...env, NOVA_INSTALL_DIR: to }, "-DryRun", "-NoPath", "-Prefix", path.join(dir, "Flag"));
    assert.ok(flag.stdout.includes(`install ${path.join(dir, "Flag")} `), flag.stdout);
    assert.doesNotMatch(flag.stdout, /PATH/, "-NoPath leaves the PATH alone");
    const bad = ps(dir, { ...env, NOVA_VERSION: "latest" }, "-DryRun");
    assert.notEqual(bad.status, 0);
    assert.match(bad.stdout + bad.stderr, /NOVA_VERSION must be a release such as 0\.3\.0/);
    assert.equal(existsSync(to), false, "a dry run installs nothing");
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("install.ps1 installs nothing when the checksum is missing", { skip: noPs }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "install-desktop-"));
  try {
    const { env } = winWorld(dir);
    const to = path.join(dir, "Nova");
    const r = ps(dir, { ...env, SEQ_BASE_URL: serveWin(dir, null), NOVA_INSTALL_DIR: to }, "-NoPath");
    assert.notEqual(r.status, 0);
    assert.match(r.stdout + r.stderr, /could not download[\s\S]*\.sha256/);
    assert.equal(existsSync(to), false);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("install.ps1 puts seqd on the PATH through bin\\seqd.cmd, keeps %VARIABLES% in Path, and adds it once", { skip: noPs }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "install-desktop-"));
  const { env, key } = winWorld(dir);
  try {
    const made = psRun(`New-Item -Path '${key}' -Force | Out-Null; New-ItemProperty -Path '${key}' -Name Path -PropertyType ExpandString -Value '%USERPROFILE%\\tools;C:\\x' -Force | Out-Null`);
    assert.equal(made.status, 0, made.stderr);
    const to = path.join(dir, "Nova");
    for (const round of [1, 2]) {
      const r = ps(dir, { ...env, SEQ_BASE_URL: serveWin(path.join(dir, `r${round}`)), NOVA_INSTALL_DIR: to }, "-PathKey", key);
      assert.equal(r.status, 0, r.stdout + r.stderr);
    }
    assert.equal(readFileSync(path.join(to, "seqd.exe"), "utf8"), "seqd.exe");
    assert.equal(readFileSync(path.join(to, "bin", "seqd.cmd"), "utf8").trim(), '@"%~dp0..\\seqd.exe" %*');
    const read = psRun(`$k = Get-Item -LiteralPath '${key}'; $k.GetValueKind('Path').ToString() + '|' + $k.GetValue('Path', '', 'DoNotExpandEnvironmentNames')`);
    assert.equal(read.stdout.trim(), `ExpandString|%USERPROFILE%\\tools;C:\\x;${path.join(to, "bin")}`, "appended once, the rest untouched");
  } finally {
    psRun(`Remove-Item -LiteralPath '${key}' -Recurse -Force -ErrorAction SilentlyContinue`);
    rmSync(dir, { recursive: true, force: true });
  }
});
