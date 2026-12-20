#!/usr/bin/env node
// One command to make a Nova release on the Mac, or on a Windows PC with the archives handed in, ready for naidx0/nova:
//
//   node scripts/release.mjs 0.2.0
//
// 1. builds the Mac archives (scripts/release-local.sh, into dist-release/);
// 2. builds the Windows archive on the PC over ssh, in its own worktree (C:/dev/wt-up, off C:/dev/next), from this very
//    commit (sent as a git bundle of only what the PC lacks; nothing is pushed or fetched), and copies Nova-x86_64-pc-windows-msvc.zip back;
// 3. writes nova.json (what the app's updater reads), a .sha256 for each archive, SHA256SUMS, the installers
//    (install.sh, install.ps1, install-node.sh) and notes.md (docs/release-notes/v<version>.md) into dist-release/;
// 4. prints the version and each sha256, signs nova.json with the release key in the login keychain, on Windows in
//    Windows Credential Manager (nova.json.sig, docs/SIGNING.md), and refuses to go on when the app it built would refuse
//    that signature;
// 5. prints the commands that would publish it: a draft with every file, then made public. The draft is what keeps a
//    publish cut short from installs: gh uploads several files at once, so no upload order can.
//
// It never publishes, tags or uploads: that waits for the maintainer's yes.
//
// The tag is always v<version>, and <version> three whole numbers: a later FIRST_SIGNED makes history only of a release
// tagged so (docs/SIGNING.md). Flags:
//   --repo <owner/r>   default naidx0/nova
//   --mac-dir <dir>    take Nova-aarch64-apple-darwin.zip (and the other Mac archives) from there instead of building
//                      (on Windows always: only a Mac builds them)
//   --win-dir <dir>    take Nova-x86_64-pc-windows-msvc.zip from there instead of building it on the PC
//   --no-windows       a Mac-only release
//   --base-url <url>   where the archives will be served (default https://github.com/<repo>/releases/download/<tag>);
//                      a test's file:// folder
//   --out <dir>        default dist-release/
//   --item <name>      the keychain item, on Windows the generic credential, holding the release key (default
//                      nova-release-key; docs/SIGNING.md, rotation)
// NOVA_WIN_HOST (default pcuser@192.0.2.10) and NOVA_WIN_DIR (default C:/dev/wt-up) name the PC and its worktree.
import { spawnSync } from "node:child_process";
import { createHash, createPrivateKey, createPublicKey, sign, verify } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { ITEM, KEYCHAIN } from "./release-key.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
export const MAC = "aarch64-apple-darwin";
export const WIN = "x86_64-pc-windows-msvc";
export const archive = (triple) => `Nova-${triple}.zip`;

/** The app version follows the root workspace. */
export function appVersion(cargoToml) {
  const ws = cargoToml.slice(cargoToml.indexOf("[workspace.package]"));
  const m = ws.match(/^version\s*=\s*"([^"]+)"/m);
  if (!m) throw new Error("Cargo.toml has no [workspace.package] version");
  return m[1];
}

/** What the app shows under "What is new": the notes' opening paragraph (between the title and the first section). */
export function summary(notesMd) {
  const lines = notesMd.replace(/\r\n/g, "\n").split("\n");
  const body = [];
  for (const l of lines.slice(lines.findIndex((x) => x.startsWith("# ")) + 1)) {
    if (l.startsWith("## ")) break;
    body.push(l);
  }
  return body.join("\n").trim();
}

export const sha256 = (file) => createHash("sha256").update(readFileSync(file)).digest("hex");

/** nova.json: the version, its summary, and each platform's archive with its sha256 and size. */
export function manifest({ version, notes, baseUrl, files }) {
  const platforms = {};
  for (const [triple, file] of Object.entries(files)) {
    platforms[triple] = { url: `${baseUrl.replace(/\/$/, "")}/${path.basename(file)}`, sha256: sha256(file), size: statSync(file).size };
  }
  return { version, notes, platforms };
}

/** What a release key signs before nova.json's bytes (`SIGNED_PREFIX` in crates/seq-shell/src/update.rs). */
export const SIGNED_PREFIX = "nova-release-manifest-v1\n";
const PKCS8 = Buffer.from("302e020100300506032b657004220420", "hex");
const SPKI = Buffer.from("302a300506032b6570032100", "hex");

/** nova.json.sig: the ed25519 signature of the prefix and the manifest's bytes, in hex, and a newline. */
export function signManifest(bytes, seed) {
  const key = createPrivateKey({ key: Buffer.concat([PKCS8, seed]), format: "der", type: "pkcs8" });
  return `${sign(null, Buffer.concat([Buffer.from(SIGNED_PREFIX), bytes]), key).toString("hex")}\n`;
}

/** Whether one of `keys` (hex) signed `bytes`, as the app built with them checks. */
export function verifies(bytes, sigText, keys) {
  const hex = sigText.trim();
  if (!/^[0-9a-fA-F]{128}$/.test(hex)) return false;
  const signed = Buffer.concat([Buffer.from(SIGNED_PREFIX), bytes]);
  return keys.some((k) => {
    try {
      return verify(null, signed, createPublicKey({ key: Buffer.concat([SPKI, Buffer.from(k, "hex")]), format: "der", type: "spki" }), Buffer.from(hex, "hex"));
    } catch {
      return false;
    }
  });
}

/** The keys the app is built with: `RELEASE_KEYS` in crates/seq-shell/src/update.rs. */
export function releaseKeys(source) {
  const m = source.match(/pub const RELEASE_KEYS: &\[&str\] =\s*&\[([^\]]*)\];/);
  if (!m) throw new Error("crates/seq-shell/src/update.rs has no RELEASE_KEYS");
  return [...m[1].matchAll(/"([0-9a-fA-F]{64})"/g)].map((k) => k[1].toLowerCase());
}

/** The release key's seed, read from the login keychain; macOS asks the first time. */
export function keychainSeed(tool = KEYCHAIN, service = ITEM.service) {
  const r = spawnSync(tool, ["find-generic-password", "-s", service, "-a", ITEM.account, "-w"], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"], windowsHide: true });
  const hex = (r.stdout ?? "").trim();
  if (r.status === 44) throw new Error(`no release key in your keychain (${service}): run node scripts/release-key.mjs once first (docs/SIGNING.md)`);
  if (r.status !== 0 || !/^[0-9a-f]{64}$/.test(hex)) throw new Error(`could not read ${service} from your keychain (exit ${r.status ?? r.signal}): unlock it, and allow the access when macOS asks`);
  return Buffer.from(hex, "hex");
}

/** Windows PowerShell, by absolute path: a `powershell` earlier on PATH is never run. */
const POWERSHELL = path.join(process.env.SystemRoot || "C:\\Windows", "System32", "WindowsPowerShell", "v1.0", "powershell.exe");
/** What reads the release key on Windows: one generic credential's secret, in hex, from Windows Credential Manager. */
export const CREDMAN = path.join(ROOT, "scripts", "release-cred.ps1");
/** Windows' errors for no such credential, and for a sign-in with no credential store (ssh with a key). */
const [NOT_FOUND, NO_LOGON_SESSION] = [1168, 1312];

/** The release key's seed from the generic credential `target` in Windows Credential Manager; `script` reads it
 * (release-cred.ps1, or a test's stand-in). The secret comes back on a pipe only: never a file or an argument. */
export function credentialSeed(script = CREDMAN, target = ITEM.service) {
  const args = ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", script, "-Target", target];
  return seedFromCredential(spawnSync(POWERSHELL, args, { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"], windowsHide: true }), target);
}

/** The seed in what release-cred.ps1 printed: the credential's bytes in hex, holding the seed's 64 hex characters in
 * UTF-16, as Windows keeps a typed password (or UTF-8). No message carries the secret. */
export function seedFromCredential(r, target) {
  const store = "Windows Credential Manager";
  if (r.error) throw new Error(`could not run Windows PowerShell to read ${target} (${r.error.code ?? r.error.message})`);
  if (r.status === NOT_FOUND) throw new Error(`no release key in ${store} (${target}): store it once first (docs/SIGNING.md, Signing on Windows)`);
  if (r.status === NO_LOGON_SESSION) {
    throw new Error(`could not read ${target} from ${store}: this sign-in has no credential store (error 1312, a session over ssh with a key); run it at the computer itself`);
  }
  if (r.status !== 0) throw new Error(`could not read ${target} from ${store} (exit ${r.status ?? r.signal})`);
  const out = r.stdout ?? "";
  const blob = Buffer.from(/^(?:[0-9a-fA-F]{2})*$/.test(out) ? out : "", "hex");
  const hex = blob.toString(blob.includes(0) ? "utf16le" : "utf8").trim();
  blob.fill(0);
  if (!/^[0-9a-fA-F]{64}$/.test(hex)) throw new Error(`${target} in ${store} is not a release key: store its seed, 64 hex characters (docs/SIGNING.md, Signing on Windows)`);
  return Buffer.from(hex, "hex");
}

/** Where this computer keeps the release key, and how its seed is read. */
const STORE = process.platform === "win32" ? { name: "Windows Credential Manager", seed: credentialSeed } : { name: "your keychain", seed: keychainSeed };

/** The files a release uploads, in a stable order, nova.json last. That helps only an upload one file at a time; gh
 * sends several at once, so the draft (ghCommand) is what keeps a publish cut short from installs. */
export function uploads(out) {
  const keep = (n) => /\.(zip|tar\.gz|sha256)$/.test(n) || ["nova.json", "nova.json.sig", "SHA256SUMS", "install.sh", "install.ps1", "install-node.sh"].includes(n);
  const last = (n) => Number(n === "nova.json");
  return readdirSync(out).filter(keep).sort((a, b) => last(a) - last(b) || (a < b ? -1 : 1)).map((n) => path.join(out, n));
}

/** The commands that would publish it: a draft (which installs never read) until every file is up, then public. Written
 * for this computer's shell: a POSIX shell, or on Windows PowerShell, whose 5.1 has no `&&`. */
export function ghCommand({ repo, tag, version, out, windowsOnly = false, platform = process.platform }) {
  const ps = platform === "win32";
  const q = (s) => (/^[\w./@:+=-]+$/.test(s) ? s : ps ? `'${s.replace(/'/g, "''")}'` : `'${s.replace(/'/g, "'\\''")}'`);
  const real = (p) => { try { return realpathSync(p); } catch { return p; } };
  const rel = (p) => (path.relative(real(process.cwd()), real(p)) || p).split(path.sep).join("/");
  const files = uploads(out).map((f) => q(rel(f)));
  const create = ["gh release create", q(tag), "--repo", q(repo), "--title", q(`Nova ${version}`), "--notes-file", q(rel(path.join(out, "notes.md"))), "--draft", ...files].join(" ");
  const edit = ["gh release edit", q(tag), "--repo", q(repo), windowsOnly ? "--draft=false --latest=false" : "--draft=false --latest"].join(" ");
  return ps ? `${create}; if ($LASTEXITCODE -eq 0) { ${edit} }` : `${create} && ${edit}`;
}

function parse(argv) {
  const o = { repo: "naidx0/nova", windows: true };
  const rest = [];
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    const val = () => { if (i + 1 >= argv.length) throw new Error(`${a} needs a value`); return argv[++i]; };
    if (a === "--repo") o.repo = val();
    else if (a === "--mac-dir") o.macDir = path.resolve(val());
    else if (a === "--win-dir") o.winDir = path.resolve(val());
    else if (a === "--windows-only") o.windowsOnly = true;
    else if (a === "--no-windows") o.windows = false;
    else if (a === "--base-url") o.baseUrl = val();
    else if (a === "--out") o.out = path.resolve(val());
    else if (a === "--item") {
      o.item = val();
      if (!/^\w[\w.-]*$/.test(o.item)) throw new Error("--item takes a name of letters, digits, _, . and -, never first a -");
    }
    else if (a.startsWith("--")) throw new Error(`unknown option ${a}`);
    else rest.push(a);
  }
  if (o.windowsOnly && (!o.winDir || o.macDir || !o.windows)) {
    throw new Error("--windows-only requires --win-dir without --mac-dir or --no-windows");
  }
  if (rest.length !== 1) throw new Error("usage: node scripts/release.mjs <version> [--mac-dir <dir>] [--win-dir <dir> | --no-windows]");
  o.version = rest[0].replace(/^v/, "");
  const whole = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(o.version) && o.version.split(".").every((n) => BigInt(n) < 2n ** 64n);
  if (!whole) throw new Error(`${rest[0]} is not a whole version (three numbers, no leading zero): a release is tagged v<version>, and only such a tag becomes history (docs/SIGNING.md)`);
  o.tag = `v${o.version}`;
  o.out ??= path.join(ROOT, "dist-release");
  o.baseUrl ??= `https://github.com/${o.repo}/releases/download/${o.tag}`;
  return o;
}

function run(cmd, args, opts = {}) {
  const r = spawnSync(cmd, args, { stdio: "inherit", windowsHide: true, ...opts });
  if (r.status !== 0) throw new Error(`${cmd} ${args.join(" ")} exited ${r.status ?? r.signal}`);
  return r;
}
const git = (...args) => spawnSync("git", args, { cwd: ROOT, encoding: "utf8", windowsHide: true }).stdout.trim();

/**
 * The rev-list for the bundle that brings this checkout's HEAD to the PC: everything it has (`pcHeads`, those this
 * checkout knows) is left out. The PC's git cannot fetch the private repo over ssh (no credential prompt), so nothing
 * is fetched there. A bundle carries refs, so the tip is HEAD itself. null when the PC has HEAD already.
 */
export function bundleRange(cwd, pcHeads) {
  const ok = (...args) => spawnSync("git", args, { cwd, encoding: "utf8", windowsHide: true }).status === 0;
  const known = [...new Set(pcHeads.filter((c) => /^[0-9a-f]{7,40}$/.test(c) && ok("cat-file", "-e", `${c}^{commit}`)))];
  if (known.some((c) => ok("merge-base", "--is-ancestor", "HEAD", c))) return null;
  return [...known.map((c) => `^${c}`), "HEAD"];
}

/**
 * The PowerShell steps that build the Windows pair from `sha` in the PC worktree `wt` and zip it. The app is built
 * without sccache: its rustc line (318 -L entries, 38k chars) is past Windows' 32k limit, and cargo only falls back to
 * an argfile when it spawns rustc itself (sccache's own spawn fails with os error 206).
 */
export function windowsSteps(sha, wt) {
  const out = `${wt}/dist-release-win`;
  return [
    `git -C '${wt}' checkout -q --detach ${sha}; if ($LASTEXITCODE) { exit $LASTEXITCODE }`,
    `Set-Location '${wt}'`,
    `$env:NOVA_BUILD_COMMIT='${sha.slice(0, 12)}'`,
    "node scripts/verify.mjs slot -- cargo build --locked --release -p sequence-daemon; if ($LASTEXITCODE) { exit $LASTEXITCODE }",
    "$env:VERIFY_NO_SCCACHE='1'; node scripts/verify.mjs slot -- cargo build --locked --release -p seq-bridge; if ($LASTEXITCODE) { exit $LASTEXITCODE }",
    `Remove-Item -Recurse -Force '${out}' -ErrorAction SilentlyContinue; New-Item -ItemType Directory '${out}' | Out-Null`,
    "node scripts/test-switch-check.mjs target/release/seqd.exe target/release/seq-bridge.exe; if ($LASTEXITCODE) { exit $LASTEXITCODE }",
    "npm ci --prefix desktop; if ($LASTEXITCODE) { exit $LASTEXITCODE }",
    "npm run build --prefix desktop; if ($LASTEXITCODE) { exit $LASTEXITCODE }",
    `node desktop/package.mjs '${out}/app' target/release/seq-bridge.exe target/release/seqd.exe; if ($LASTEXITCODE) { exit $LASTEXITCODE }`,
    `Compress-Archive -Path '${out}/app/*' -DestinationPath '${out}/${archive(WIN)}'`,
  ];
}

/** Builds sequence.exe and seqd.exe on the PC from this commit and copies the zipped pair into `dest`. */
function buildWindows(dest) {
  const host = process.env.NOVA_WIN_HOST || "pcuser@192.0.2.10";
  const wt = process.env.NOVA_WIN_DIR || "C:/dev/wt-up";
  const sha = git("rev-parse", "HEAD");
  const tmp = mkdtempSync(path.join(tmpdir(), "nova-release-"));
  const bundle = path.join(tmp, "head.bundle");
  const ps = (cmd) => [host, `powershell -NoProfile -Command "$ErrorActionPreference='Stop'; ${cmd.replace(/"/g, '\\"')}"`];
  const ssh = (cmd) => run("ssh", ps(cmd));
  try {
    // A worktree of its own off the PC's checkout, at whatever that checkout has; the commit comes in a bundle.
    ssh(`if (-not (Test-Path '${wt}')) { git -C C:/dev/next worktree add -q --detach '${wt}' HEAD; if ($LASTEXITCODE) { exit $LASTEXITCODE } }`);
    const has = run("ssh", ps(`git -C '${wt}' for-each-ref --format='%(objectname)' refs/heads/main refs/remotes/origin/main; git -C '${wt}' rev-parse HEAD`), { stdio: ["ignore", "pipe", "inherit"], encoding: "utf8" });
    const range = bundleRange(ROOT, has.stdout.split(/\s+/).filter(Boolean));
    if (range) {
      run("git", ["bundle", "create", bundle, ...range], { cwd: ROOT });
      run("scp", ["-q", bundle, `${host}:${wt}/../wt-up-head.bundle`]);
      ssh(`git -C '${wt}' fetch -q '${wt}/../wt-up-head.bundle' HEAD; if ($LASTEXITCODE) { exit $LASTEXITCODE }; Remove-Item '${wt}/../wt-up-head.bundle'`);
    }
    const out = `${wt}/dist-release-win`;
    ssh(windowsSteps(sha, wt).join("; "));
    run("scp", ["-q", `${host}:${out}/${archive(WIN)}`, path.join(dest, archive(WIN))]);
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
}

/** `opts.keychain` and `opts.keys` are what a test hands in: a stand-in key store tool (the keychain's, on Windows
 * release-cred.ps1's) and the keys its app would hold. */
export function main(argv, opts = {}) {
  const o = parse(argv);
  if (process.platform === "win32" && !o.macDir && !o.windowsOnly) throw new Error("on Windows, hand in the Mac archives with --mac-dir <dir>: scripts/release-local.sh builds them only on a Mac (docs/SIGNING.md)");
  const declared = appVersion(readFileSync(path.join(ROOT, "Cargo.toml"), "utf8"));
  if (declared !== o.version) throw new Error(`the app is ${declared} (Cargo.toml); bump it to ${o.version} first`);
  const notesFile = path.join(ROOT, "docs/release-notes", `v${o.version}.md`);
  if (!existsSync(notesFile)) throw new Error(`write ${path.relative(ROOT, notesFile)} first`);
  if (!o.macDir && !o.windowsOnly && git("status", "--porcelain", "--untracked-files=no")) throw new Error("commit first: a release is built from a commit");

  if (o.windowsOnly) {
    mkdirSync(o.out, { recursive: true });
    if (readdirSync(o.out).length) throw new Error("Choose an empty --out directory for a Windows-only release");
  } else if (o.macDir) {
    rmSync(o.out, { recursive: true, force: true });
    mkdirSync(o.out, { recursive: true });
    for (const n of readdirSync(o.macDir).filter((n) => /\.(zip|tar\.gz)$/.test(n))) copyFileSync(path.join(o.macDir, n), path.join(o.out, n));
  } else {
    run("sh", [path.join(ROOT, "scripts/release-local.sh")], { cwd: ROOT, env: { ...process.env, SEQ_RELEASE_OUT: o.out } });
  }
  if (!o.windowsOnly && !existsSync(path.join(o.out, archive(MAC)))) throw new Error(`no ${archive(MAC)} in ${o.out}`);

  const files = o.windowsOnly ? {} : { [MAC]: path.join(o.out, archive(MAC)) };
  if (o.windows) {
    if (o.winDir) copyFileSync(path.join(o.winDir, archive(WIN)), path.join(o.out, archive(WIN)));
    else buildWindows(o.out);
    files[WIN] = path.join(o.out, archive(WIN));
  }

  for (const n of o.windowsOnly ? ["install.ps1"] : ["install.sh", "install.ps1", "install-node.sh"]) copyFileSync(path.join(ROOT, "scripts", n), path.join(o.out, n));
  const notes = readFileSync(notesFile, "utf8");
  writeFileSync(path.join(o.out, "notes.md"), notes);
  writeFileSync(path.join(o.out, "nova.json"), `${JSON.stringify(manifest({ version: o.version, notes: summary(notes), baseUrl: o.baseUrl, files }), null, 2)}\n`);
  const sums = [];
  for (const n of readdirSync(o.out).filter((n) => /\.(zip|tar\.gz)$/.test(n)).sort()) {
    const line = `${sha256(path.join(o.out, n))}  ${n}\n`;
    writeFileSync(path.join(o.out, `${n}.sha256`), line);
    sums.push(line);
  }
  writeFileSync(path.join(o.out, "SHA256SUMS"), sums.join(""));
  rmSync(path.join(o.out, "README.txt"), { force: true });

  const sigFile = path.join(o.out, "nova.json.sig");
  rmSync(sigFile, { force: true });
  const bytes = readFileSync(path.join(o.out, "nova.json"));
  console.log(`\nNova ${o.version}, to be signed with ${o.item ?? ITEM.service} from ${STORE.name}:`);
  for (const f of Object.values(files)) console.log(`  ${sha256(f)}  ${path.basename(f)}`);
  console.log(`  ${createHash("sha256").update(bytes).digest("hex")}  nova.json`);
  const seed = STORE.seed(opts.keychain, o.item);
  const sig = signManifest(bytes, seed);
  seed.fill(0);
  const keys = opts.keys ?? releaseKeys(readFileSync(path.join(ROOT, "crates/seq-shell/src/update.rs"), "utf8"));
  if (!verifies(bytes, sig, keys)) {
    throw new Error(`the app this release carries would refuse its nova.json: the key in ${STORE.name} is not in RELEASE_KEYS (crates/seq-shell/src/update.rs, docs/SIGNING.md). Nothing was signed.`);
  }
  writeFileSync(sigFile, sig);
  console.log("Signed: nova.json.sig.");

  console.log(`\nNova ${o.version} is ready in ${path.relative(process.cwd(), o.out) || "."} (nothing was published, tagged or uploaded).`);
  console.log("To publish it, after checking it, run:\n");
  console.log(`  ${ghCommand(o)}\n`);
}

export function cli(argv, opts) {
  try {
    main(argv, opts);
  } catch (e) {
    console.error(`release: ${e.message}`);
    process.exit(1);
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) cli(process.argv.slice(2));
