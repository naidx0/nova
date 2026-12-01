// scripts/release.mjs: one command packs a Nova release for naidx0/nova and prints the one command that would publish
// it. It must write nova.json (each platform's url, sha256 and size), a checksum per archive, the installers and the
// notes; tag v<version> by default (overridable); refuse a version the app does not carry; and never run gh or tag.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, rmSync, existsSync, chmodSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { createHash } from "node:crypto";
import { fileURLToPath } from "node:url";
import { appVersion, summary, MAC, WIN, archive, bundleRange, windowsSteps } from "./release.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const SCRIPT = path.join(ROOT, "scripts", "release.mjs");
const version = appVersion(readFileSync(path.join(ROOT, "native", "Cargo.toml"), "utf8"));
const sha = (b) => createHash("sha256").update(b).digest("hex");

test("the release takes the app's own version and the notes' opening paragraph", () => {
  assert.equal(appVersion('[package]\nversion = "9.9.9"\n[workspace.package]\nversion = "0.2.0"\nedition = "2021"\n'), "0.2.0");
  assert.equal(summary("# Nova 0.2.0\n\nThe first release.\nTwo lines.\n\n## Install\n\nx\n"), "The first release.\nTwo lines.");
  assert.ok(existsSync(path.join(ROOT, "docs", "release-notes", `v${version}.md`)), `notes for ${version}`);
});

/** Prebuilt archives in two folders, a PATH whose gh and git only record that they ran, and an out folder. */
function fixture() {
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
  return { dir, mac, win, ran, out: path.join(dir, "out"), env: { ...process.env, PATH: `${bin}${path.delimiter}${process.env.PATH}` } };
}

const release = (f, ...args) => spawnSync(process.execPath, [SCRIPT, ...args, "--mac-dir", f.mac, "--out", f.out], { encoding: "utf8", windowsHide: true, env: f.env, cwd: f.dir });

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
    assert.match(line, new RegExp(`gh release create v${version.replace(/\./g, "\\.")} --repo naidx0/nova --title 'Nova ${version}' --notes-file out/notes.md --latest `));
    for (const n of ["nova.json", "install.sh", "install.ps1", archive(MAC), `${archive(WIN)}.sha256`]) assert.ok(line.includes(`out/${n}`), `uploads ${n}`);
    assert.ok(!line.includes("notes.md out/notes.md") && !line.includes("README"), "the notes go in the body, not as an asset");
    assert.match(r.stdout, /nothing was published, tagged or uploaded/);
    assert.equal(existsSync(f.ran), false, "gh and git were never run");
  } finally { rmSync(f.dir, { recursive: true, force: true }); }
});

test("release.mjs takes another tag with one flag, and refuses a version the app does not carry", { skip: process.platform === "win32" && "a POSIX fake gh" }, () => {
  const f = fixture();
  try {
    const r = release(f, version, "--no-windows", "--tag", `nova-v${version}`);
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.match(r.stdout, new RegExp(`gh release create nova-v${version.replace(/\./g, "\\.")} `));
    const m = JSON.parse(readFileSync(path.join(f.out, "nova.json"), "utf8"));
    assert.deepEqual(Object.keys(m.platforms), [MAC], "a Mac-only release names only the Mac");
    assert.equal(m.platforms[MAC].url, `https://github.com/naidx0/nova/releases/download/nova-v${version}/${archive(MAC)}`);
    const wrong = release(f, "99.0.0", "--no-windows");
    assert.equal(wrong.status, 1);
    assert.match(wrong.stderr, new RegExp(`the app is ${version.replace(/\./g, "\\.")} .*bump it to 99\\.0\\.0 first`));
    assert.equal(existsSync(f.ran), false);
  } finally { rmSync(f.dir, { recursive: true, force: true }); }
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
