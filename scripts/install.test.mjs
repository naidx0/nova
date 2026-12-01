// scripts/install.sh: the one-line Mac install. Served from a local folder (file://), it must install a whole app,
// refuse a download whose checksum does not match (installing nothing), refuse an app without seqd, keep an unrelated
// app of the same name, and install nothing on --dry-run.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, rmSync, chmodSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { createHash } from "node:crypto";
import { fileURLToPath } from "node:url";

const SCRIPT = path.join(path.dirname(fileURLToPath(import.meta.url)), "install.sh");
const mac = process.platform === "darwin";
const triple = "aarch64-apple-darwin";
const asset = `Nova-${triple}.zip`;

/** A served folder holding a zipped Nova.app (with or without seqd) and its checksum. */
function serve(dir, { seqd = true, id = "app.sequence.next" } = {}) {
  const app = path.join(dir, "build", "Nova.app");
  mkdirSync(path.join(app, "Contents", "MacOS"), { recursive: true });
  const bin = (n) => { const p = path.join(app, "Contents", "MacOS", n); writeFileSync(p, `#!/bin/sh\necho ${n}\n`); chmodSync(p, 0o755); };
  bin("sequence");
  if (seqd) bin("seqd");
  writeFileSync(path.join(app, "Contents", "Info.plist"), `<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>${id}</string></dict></plist>`);
  const www = path.join(dir, "www");
  mkdirSync(www, { recursive: true });
  assert.equal(spawnSync("ditto", ["-c", "-k", "--keepParent", app, path.join(www, asset)], { windowsHide: true }).status, 0);
  const sum = createHash("sha256").update(readFileSync(path.join(www, asset))).digest("hex");
  writeFileSync(path.join(www, `${asset}.sha256`), `${sum}  ${asset}\n`);
  return www;
}

const install = (www, prefix, ...flags) => spawnSync("sh", [SCRIPT, "--prefix", prefix, "--no-open", ...flags], {
  encoding: "utf8", windowsHide: true, env: { ...process.env, SEQ_BASE_URL: `file://${www}` },
});
/** `install` with HOME at `home` (where --fresh looks for Nova's data). */
const installAt = (home, www, prefix, ...flags) => spawnSync("sh", [SCRIPT, "--prefix", prefix, "--no-open", ...flags], {
  encoding: "utf8", windowsHide: true, env: { ...process.env, HOME: home, SEQ_BASE_URL: `file://${www}` },
});

/** A PATH whose `sysctl` answers as an Intel Mac would. */
function intelPath(dir) {
  const bin = path.join(dir, "fakebin");
  mkdirSync(bin, { recursive: true });
  writeFileSync(path.join(bin, "sysctl"), "#!/bin/sh\necho 0\n");
  chmodSync(path.join(bin, "sysctl"), 0o755);
  return `${bin}:${process.env.PATH}`;
}

test("scripts/install.sh parses", () => {
  assert.equal(spawnSync("sh", ["-n", SCRIPT], { windowsHide: true }).status, 0);
});

test("install.sh downloads from the Nova releases on naidx0/nova", () => {
  const text = readFileSync(SCRIPT, "utf8");
  assert.match(text, /BASE="\$\{SEQ_BASE_URL:-https:\/\/github\.com\/naidx0\/nova\/releases\/latest\/download\}"/);
  assert.doesNotMatch(text, /naidx0\/codeforge/);
});

/** A HOME holding Nova's data and one unrelated folder beside it. */
function homeWithData(dir) {
  const home = path.join(dir, "home");
  const nova = [path.join(home, "Library", "Application Support", "app.sequence.next"), path.join(home, ".sequence")];
  for (const p of nova) { mkdirSync(p, { recursive: true }); writeFileSync(path.join(p, "chats.db"), "x"); }
  const other = path.join(home, "Library", "Application Support", "SomethingElse");
  mkdirSync(other, { recursive: true });
  writeFileSync(path.join(other, "keep"), "x");
  return { home, nova, other };
}

test("install.sh --fresh lists exactly what it removes, removes only Nova's data, then installs", { skip: !mac }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "install-"));
  try {
    const { home, nova, other } = homeWithData(dir);
    const prefix = path.join(dir, "Applications");
    const dry = installAt(home, serve(dir), prefix, "--fresh", "--dry-run");
    assert.equal(dry.status, 0, dry.stderr);
    assert.match(dry.stdout, /would remove:/);
    for (const p of nova) assert.ok(dry.stdout.includes(p), `lists ${p}`);
    assert.ok(!dry.stdout.includes(other), "never lists what is not Nova's");
    assert.ok(nova.every(existsSync), "a dry run removes nothing");
    const r = installAt(home, serve(dir), prefix, "--fresh", "--yes");
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.equal(nova.filter(existsSync).length, 0, "Nova's data is gone");
    assert.ok(existsSync(path.join(other, "keep")), "the folder beside it stays");
    assert.ok(existsSync(path.join(prefix, "Nova.app/Contents/MacOS/sequence")));
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("install.sh --fresh without a yes removes and installs nothing; a plain install keeps the data", { skip: !mac }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "install-"));
  try {
    const { home, nova } = homeWithData(dir);
    const prefix = path.join(dir, "Applications");
    // No terminal to ask (stdin is a pipe and the test has no controlling tty answer): it refuses.
    const r = spawnSync("sh", [SCRIPT, "--prefix", prefix, "--no-open", "--fresh"], {
      encoding: "utf8", windowsHide: true, input: "", detached: true, env: { ...process.env, HOME: home, SEQ_BASE_URL: `file://${serve(dir)}` },
    });
    assert.notEqual(r.status, 0);
    assert.match(r.stderr, /nothing was removed or installed/);
    assert.ok(nova.every(existsSync) && !existsSync(path.join(prefix, "Nova.app")));
    const plain = installAt(home, serve(dir), prefix);
    assert.equal(plain.status, 0, plain.stderr);
    assert.ok(nova.every(existsSync), "never by default");
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("install.sh installs a whole Nova.app from a checked download", { skip: !mac }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "install-"));
  try {
    const prefix = path.join(dir, "Applications");
    const r = install(serve(dir), prefix);
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.equal(readFileSync(path.join(prefix, "Nova.app/Contents/MacOS/seqd"), "utf8"), "#!/bin/sh\necho seqd\n");
    // A second run replaces its own app.
    assert.equal(install(serve(dir), prefix).status, 0);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("install.sh refuses a download that does not match its checksum, and installs nothing", { skip: !mac }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "install-"));
  try {
    const www = serve(dir);
    writeFileSync(path.join(www, `${asset}.sha256`), `${"0".repeat(64)}  ${asset}\n`);
    const prefix = path.join(dir, "Applications");
    const r = install(www, prefix);
    assert.notEqual(r.status, 0);
    assert.match(r.stderr, /does not match its checksum/);
    assert.equal(existsSync(path.join(prefix, "Nova.app")), false);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("install.sh refuses an app without seqd", { skip: !mac }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "install-"));
  try {
    const prefix = path.join(dir, "Applications");
    const r = install(serve(dir, { seqd: false }), prefix);
    assert.notEqual(r.status, 0);
    assert.match(r.stderr, /not a whole Nova.app/);
    assert.equal(existsSync(path.join(prefix, "Nova.app")), false);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("install.sh keeps an unrelated app of the same name", { skip: !mac }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "install-"));
  try {
    const prefix = path.join(dir, "Applications");
    const other = path.join(prefix, "Nova.app", "Contents");
    mkdirSync(other, { recursive: true });
    writeFileSync(path.join(other, "Info.plist"), `<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>com.someone.else</string></dict></plist>`);
    const r = install(serve(dir), prefix);
    assert.notEqual(r.status, 0);
    assert.match(r.stderr, /is not Nova/);
    assert.ok(existsSync(path.join(other, "Info.plist")), "the other app is untouched");
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("install.sh retires the app under its old name, SequenceNova.app, and only when it is ours", { skip: !mac }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "install-"));
  const plist = (id) => `<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>${id}</string></dict></plist>`;
  try {
    for (const [id, kept] of [["app.sequence.next", false], ["com.someone.else", true]]) {
      const prefix = path.join(dir, `Applications-${kept}`);
      const old = path.join(prefix, "SequenceNova.app", "Contents");
      mkdirSync(old, { recursive: true });
      writeFileSync(path.join(old, "Info.plist"), plist(id));
      const r = install(serve(path.join(dir, `www-${kept}`)), prefix);
      assert.equal(r.status, 0, r.stdout + r.stderr);
      assert.ok(existsSync(path.join(prefix, "Nova.app/Contents/MacOS/seqd")), "Nova.app is installed");
      assert.equal(existsSync(path.join(old, "Info.plist")), kept, kept ? "someone else's app stays" : "the old-named copy of Nova is retired");
    }
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("install.sh --dry-run installs nothing", { skip: !mac }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "install-"));
  try {
    const prefix = path.join(dir, "Applications");
    const r = install(serve(dir), prefix, "--dry-run");
    assert.equal(r.status, 0);
    assert.match(r.stdout, /would download/);
    assert.equal(existsSync(prefix), false);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("install.sh refuses an Intel Mac before downloading anything", { skip: !mac }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "install-"));
  try {
    const prefix = path.join(dir, "Applications");
    const r = spawnSync("sh", [SCRIPT, "--prefix", prefix], {
      encoding: "utf8", windowsHide: true, env: { ...process.env, PATH: intelPath(dir), SEQ_BASE_URL: `file://${serve(dir)}` },
    });
    assert.notEqual(r.status, 0);
    assert.match(r.stderr, /needs a Mac with Apple silicon/);
    assert.doesNotMatch(r.stdout, /Downloading/);
    assert.equal(existsSync(prefix), false);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
