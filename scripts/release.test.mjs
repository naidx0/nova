// scripts/release.mjs: one command packs a Nova release for naidx0/nova and prints the one command that would publish
// it. It must write nova.json (each platform's url, sha256 and size), a checksum per archive, the installers and the
// notes; tag v<version> only, with a whole version; refuse a version the app does not carry; sign nova.json with the key in
// the keychain and refuse what the app it built would refuse; and never run gh or tag. A stand-in keychain tool answers
// every run here: no test reaches the real keychain.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, rmSync, existsSync, chmodSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { createHash, createPrivateKey, createPublicKey, generateKeyPairSync } from "node:crypto";
import { fileURLToPath, pathToFileURL } from "node:url";
import { appVersion, summary, MAC, WIN, archive, bundleRange, windowsSteps, releaseKeys, signManifest, verifies } from "./release.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const SCRIPT = path.join(ROOT, "scripts", "release.mjs");
const version = appVersion(readFileSync(path.join(ROOT, "native", "Cargo.toml"), "utf8"));
const sha = (b) => createHash("sha256").update(b).digest("hex");

test("the release takes the app's own version and the notes' opening paragraph", () => {
  assert.equal(appVersion('[package]\nversion = "9.9.9"\n[workspace.package]\nversion = "0.2.0"\nedition = "2021"\n'), "0.2.0");
  assert.equal(summary("# Nova 0.2.0\n\nThe first release.\nTwo lines.\n\n## Install\n\nx\n"), "The first release.\nTwo lines.");
  assert.ok(existsSync(path.join(ROOT, "docs", "release-notes", `v${version}.md`)), `notes for ${version}`);
});

/** Prebuilt archives in two folders, a PATH whose gh and git only record that they ran, an out folder, and a stand-in
 * keychain tool holding a release key made here as `item` (`keyed: false`: no key; `"denied"`: a locked keychain or a
 * Deny). */
function fixture({ keyed = true, item = "nova-release-key" } = {}) {
  const dir = mkdtempSync(path.join(tmpdir(), "release-"));
  const mac = path.join(dir, "mac");
  const win = path.join(dir, "win");
  mkdirSync(mac);
  mkdirSync(win);
  writeFileSync(path.join(mac, archive(MAC)), "mac-zip");
  writeFileSync(path.join(mac, `seq-node-${MAC}.tar.gz`), "node");
  writeFileSync(path.join(win, archive(WIN)), "win-zip");
  const bin = path.join(dir, "bin");
  mkdirSync(bin);
  const ran = path.join(dir, "ran.txt");
  for (const n of ["gh", "git"]) { writeFileSync(path.join(bin, n), `#!/bin/sh\necho ${n} "$@" >> "${ran}"\nexit 1\n`); chmodSync(path.join(bin, n), 0o755); }
  const k = generateKeyPairSync("ed25519");
  const seed = k.privateKey.export({ format: "der", type: "pkcs8" }).subarray(-32).toString("hex");
  const keychain = path.join(dir, "security");
  writeFileSync(keychain, `#!/bin/sh\necho "$@" >> "${dir}/keychain-calls"\n${keyed === true ? `case " $* " in *" -s ${item} "*) echo ${seed} ;; *) exit 44 ;; esac` : keyed ? "exit 51" : "exit 44"}\n`);
  chmodSync(keychain, 0o755);
  const pub = k.publicKey.export({ format: "der", type: "spki" }).subarray(-32).toString("hex");
  return { dir, mac, win, ran, keychain, pub, out: path.join(dir, "out"), env: { ...process.env, PATH: `${bin}${path.delimiter}${process.env.PATH}` } };
}

/** release.mjs as its command line runs it, with the stand-in keychain and the keys its app is built with (`keys`). */
const release = (f, ...args) => {
  const keys = args[0]?.keys ? args.shift().keys : [f.pub];
  const run = path.join(f.dir, "run.mjs");
  writeFileSync(run, `import { cli } from ${JSON.stringify(pathToFileURL(SCRIPT).href)};\ncli(process.argv.slice(2), ${JSON.stringify({ keychain: f.keychain, keys })});\n`);
  return spawnSync(process.execPath, [run, ...args, "--mac-dir", f.mac, "--out", f.out], { encoding: "utf8", windowsHide: true, env: f.env, cwd: f.dir });
};

test("release.mjs writes nova.json, checksums, installers and notes, and prints the gh command it never runs", { skip: process.platform === "win32" && "a POSIX fake gh" }, () => {
  const f = fixture();
  try {
    const r = release(f, version, "--win-dir", f.win, "--base-url", "file:///srv/nova");
    assert.equal(r.status, 0, r.stdout + r.stderr);
    const m = JSON.parse(readFileSync(path.join(f.out, "nova.json"), "utf8"));
    assert.equal(m.version, version);
    assert.ok(m.notes.length > 20 && !m.notes.includes("##"), "the opening paragraph");
    assert.deepEqual(m.platforms[MAC], { url: `file:///srv/nova/${archive(MAC)}`, sha256: sha("mac-zip"), size: 7 });
    assert.deepEqual(m.platforms[WIN], { url: `file:///srv/nova/${archive(WIN)}`, sha256: sha("win-zip"), size: 7 });
    for (const n of [archive(MAC), archive(WIN), `seq-node-${MAC}.tar.gz`]) {
      assert.equal(readFileSync(path.join(f.out, `${n}.sha256`), "utf8"), `${sha(readFileSync(path.join(f.out, n)))}  ${n}\n`);
    }
    assert.equal(readFileSync(path.join(f.out, "SHA256SUMS"), "utf8").trim().split("\n").length, 3);
    for (const n of ["install.sh", "install.ps1", "install-node.sh"]) {
      assert.equal(readFileSync(path.join(f.out, n), "utf8"), readFileSync(path.join(ROOT, "scripts", n), "utf8"), n);
    }
    assert.equal(readFileSync(path.join(f.out, "notes.md"), "utf8"), readFileSync(path.join(ROOT, "docs", "release-notes", `v${version}.md`), "utf8"));
    const line = r.stdout.split("\n").find((l) => l.trim().startsWith("gh release create"));
    assert.ok(line, r.stdout);
    assert.match(line, new RegExp(`gh release create v${version.replace(/\./g, "\\.")} --repo naidx0/nova --title 'Nova ${version}' --notes-file out/notes.md --draft `));
    assert.ok(line.endsWith(` out/nova.json && gh release edit v${version} --repo naidx0/nova --draft=false --latest`), "a draft until every file is up, nova.json last");
    for (const n of ["nova.json", "nova.json.sig", "install.sh", "install.ps1", archive(MAC), `${archive(WIN)}.sha256`]) assert.ok(line.includes(`out/${n}`), `uploads ${n}`);
    const bytes = readFileSync(path.join(f.out, "nova.json"));
    assert.ok(verifies(bytes, readFileSync(path.join(f.out, "nova.json.sig"), "utf8"), [f.pub]), "nova.json is signed by the keychain's key");
    for (const [n, sum] of [[archive(MAC), sha("mac-zip")], [archive(WIN), sha("win-zip")], ["nova.json", sha(bytes)]]) {
      assert.ok(r.stdout.indexOf(`  ${sum}  ${n}\n`) >= 0 && r.stdout.indexOf(`  ${sum}  ${n}\n`) < r.stdout.indexOf("gh release create"), `${n}'s sha256 is shown before`);
    }
    assert.match(r.stdout, new RegExp(`Nova ${version.replace(/\./g, "\\.")}, to be signed with nova-release-key from your keychain:`));
    assert.ok(r.stdout.indexOf("Signed: nova.json.sig.") > r.stdout.indexOf("  nova.json\n"), "signed only after the hashes");
    assert.equal(readFileSync(path.join(f.dir, "keychain-calls"), "utf8"), "find-generic-password -s nova-release-key -a nova -w\n");
    assert.ok(!line.includes("notes.md out/notes.md") && !line.includes("README"), "the notes go in the body, not as an asset");
    assert.match(r.stdout, /nothing was published, tagged or uploaded/);
    assert.equal(existsSync(f.ran), false, "gh and git were never run");
  } finally { rmSync(f.dir, { recursive: true, force: true }); }
});

test("release.mjs tags v<version> only, with a whole version, and refuses a version the app does not carry", { skip: process.platform === "win32" && "a POSIX fake gh" }, () => {
  const f = fixture();
  try {
    const r = release(f, version, "--no-windows");
    assert.equal(r.status, 0, r.stdout + r.stderr);
    const m = JSON.parse(readFileSync(path.join(f.out, "nova.json"), "utf8"));
    assert.deepEqual(Object.keys(m.platforms), [MAC], "a Mac-only release names only the Mac");
    assert.equal(m.platforms[MAC].url, `https://github.com/naidx0/nova/releases/download/v${version}/${archive(MAC)}`);
    const tagged = release(f, version, "--no-windows", "--tag", `nova-v${version}`);
    assert.match(tagged.stderr, /unknown option --tag/, "a later FIRST_SIGNED makes history only of a tag v<version>");
    for (const v of ["0.02.2", "1.2", "1.2.3-rc.1", "18446744073709551616.0.0"]) {
      const bad = release(f, v, "--no-windows");
      assert.equal(bad.status, 1, v);
      assert.match(bad.stderr, /is not a whole version \(three numbers, no leading zero\)/, v);
    }
    const wrong = release(f, "99.0.0", "--no-windows");
    assert.equal(wrong.status, 1);
    assert.match(wrong.stderr, new RegExp(`the app is ${version.replace(/\./g, "\\.")} .*bump it to 99\\.0\\.0 first`));
    assert.equal(existsSync(f.ran), false);
  } finally { rmSync(f.dir, { recursive: true, force: true }); }
});

test("release.mjs refuses to publish a manifest the app it built would refuse", { skip: process.platform === "win32" && "a POSIX fake gh" }, () => {
  const f = fixture();
  try {
    const other = generateKeyPairSync("ed25519").publicKey.export({ format: "der", type: "spki" }).subarray(-32).toString("hex");
    for (const keys of [[other], []]) {
      const r = release(f, { keys }, version, "--no-windows");
      assert.equal(r.status, 1, r.stdout + r.stderr);
      assert.match(r.stderr, /the app this release carries would refuse its nova\.json: the key in your keychain is not in RELEASE_KEYS/);
      assert.equal(existsSync(path.join(f.out, "nova.json.sig")), false, "no signature is left");
      assert.ok(!r.stdout.includes("gh release create"), "no command to publish it");
    }
  } finally { rmSync(f.dir, { recursive: true, force: true }); }
});

test("release.mjs refuses when the keychain has no release key", { skip: process.platform === "win32" && "a POSIX fake gh" }, () => {
  const f = fixture({ keyed: false });
  try {
    const r = release(f, version, "--no-windows");
    assert.equal(r.status, 1);
    assert.match(r.stderr, /no release key in your keychain \(nova-release-key\): run node scripts\/release-key\.mjs once first/);
    assert.equal(existsSync(path.join(f.out, "nova.json.sig")), false);
  } finally { rmSync(f.dir, { recursive: true, force: true }); }
});

test("release.mjs tells a locked or denied keychain from no key, and signs with the item --item names", { skip: process.platform === "win32" && "a POSIX fake gh" }, () => {
  const f = fixture({ keyed: "denied" });
  try {
    const r = release(f, version, "--no-windows", "--item", "nova-release-key-2");
    assert.equal(r.status, 1);
    assert.match(r.stderr, /could not read nova-release-key-2 from your keychain \(exit 51\): unlock it/);
    assert.ok(!r.stderr.includes("release-key.mjs") && !r.stdout.includes("Signed"), "not sent to make a key it has");
    assert.equal(readFileSync(path.join(f.dir, "keychain-calls"), "utf8"), "find-generic-password -s nova-release-key-2 -a nova -w\n");
  } finally { rmSync(f.dir, { recursive: true, force: true }); }
  const g = fixture({ item: "nova-release-key-2" });
  try {
    assert.match(release(g, version, "--no-windows").stderr, /no release key in your keychain \(nova-release-key\)/, "only the second item holds a key");
    const r = release(g, version, "--no-windows", "--item", "nova-release-key-2");
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /to be signed with nova-release-key-2 from your keychain:/);
    const signed = verifies(readFileSync(path.join(g.out, "nova.json")), readFileSync(path.join(g.out, "nova.json.sig"), "utf8"), [g.pub]);
    assert.ok(signed, "signed by the key the named item holds");
  } finally { rmSync(g.dir, { recursive: true, force: true }); }
});

test("release.mjs reads the keys the app is built with from update.rs", () => {
  const a = "ab".repeat(32);
  const b = "CD".repeat(32);
  assert.deepEqual(releaseKeys(`pub const RELEASE_KEYS: &[&str] = &[\n    "${a}",\n    // rotated in\n    "${b}",\n];`), [a, b.toLowerCase()]);
  assert.deepEqual(releaseKeys("pub const RELEASE_KEYS: &[&str] = &[];"), []);
  assert.deepEqual(releaseKeys(`pub const RELEASE_KEYS: &[&str] =\n    &["${a}"];`), [a], "as rustfmt lays out one long key");
  assert.throws(() => releaseKeys("pub const KEYS: &[&str] = &[];"), /has no RELEASE_KEYS/);
  for (const k of releaseKeys(readFileSync(path.join(ROOT, "crates", "seq-shell", "src", "update.rs"), "utf8"))) assert.match(k, /^[0-9a-f]{64}$/);
});

test("the signed fixture is what release.mjs signs today", () => {
  const dir = path.join(ROOT, "tests", "fixtures", "signed-update");
  const bytes = readFileSync(path.join(dir, "nova.json"));
  const seed = createHash("sha256").update("nova test-only release key: signs nothing real").digest();
  const sig = signManifest(bytes, seed);
  assert.equal(readFileSync(path.join(dir, "nova.json.sig"), "utf8"), sig, "crates/seq-shell/src/update.rs verifies this file");
  const pub = createPublicKey(createPrivateKey({ key: Buffer.concat([Buffer.from("302e020100300506032b657004220420", "hex"), seed]), format: "der", type: "pkcs8" })).export({ format: "der", type: "spki" }).subarray(-32).toString("hex");
  assert.ok(verifies(bytes, sig, [pub]));
  assert.equal(verifies(Buffer.concat([bytes, Buffer.from(" ")]), sig, [pub]), false, "one byte more");
});

test("the PC gets only the commits it lacks, counted from the ones it already has (its git cannot fetch over ssh)", () => {
  const dir = mkdtempSync(path.join(tmpdir(), "release-git-"));
  try {
    const git = (...a) => spawnSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", ...a], { cwd: dir, encoding: "utf8", windowsHide: true });
    git("init", "-q");
    const commit = (m) => { git("commit", "-q", "--allow-empty", "-m", m); return git("rev-parse", "HEAD").stdout.trim(); };
    const a = commit("a");
    const b = commit("b");
    const c = commit("c");
    const unknown = "0123456789abcdef0123456789abcdef01234567";
    assert.deepEqual(bundleRange(dir, [a, unknown]), [`^${a}`, "HEAD"], "from what the PC has");
    assert.deepEqual(bundleRange(dir, [a, b]), [`^${a}`, `^${b}`, "HEAD"], "every commit it has is left out");
    assert.deepEqual(bundleRange(dir, [unknown, ""]), ["HEAD"], "nothing in common: the whole history");
    assert.equal(bundleRange(dir, [c]), null, "it has this commit already: nothing to send");
    const file = path.join(dir, "head.bundle");
    const made = git("bundle", "create", file, ...bundleRange(dir, [b]));
    assert.equal(made.status, 0, made.stderr);
    assert.match(git("bundle", "list-heads", file).stdout, new RegExp(`^${c} HEAD`), "the bundle carries the commit the PC fetches");
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("the PC builds the app without sccache, so cargo can pass rustc's 38k-char line through a file", () => {
  const steps = windowsSteps("0123456789abcdef0123456789abcdef01234567", "C:/dev/wt-up").join("\n");
  const app = steps.split("\n").find((l) => l.includes("--manifest-path native/Cargo.toml -p sequence"));
  assert.ok(app, "the app build step");
  assert.match(app, /\$env:VERIFY_NO_SCCACHE='1'/, "sccache spawns rustc itself and fails with os error 206 on Windows");
  assert.match(steps, /\$env:NOVA_BUILD_COMMIT='0123456789ab'/, "the build names its commit");
  assert.match(steps, /checkout -q --detach 0123456789abcdef0123456789abcdef01234567/);
});
