// scripts/install-local.sh: install this Mac's own build and prove which Nova macOS will open (Nov 27 2026: three bundles
// with the id app.sequence.next were on the Mac and macOS opened a stale one). Spotlight is a fake (SEQ_MDFIND).
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, mkdirSync, writeFileSync, readFileSync, rmSync, chmodSync, existsSync, realpathSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { createHash } from "node:crypto";
import { fileURLToPath } from "node:url";

const SCRIPT = path.join(path.dirname(fileURLToPath(import.meta.url)), "install-local.sh");
const mac = process.platform === "darwin";
const asset = "Nova-aarch64-apple-darwin.zip";

/** A dist dir like release-local.sh writes: a zipped Nova.app whose `sequence --version` names a commit, and its checksum. */
function dist(dir, { id = "app.sequence.next", corrupt = false } = {}) {
  const app = path.join(dir, "build", "Nova.app"), macos = path.join(app, "Contents", "MacOS");
  mkdirSync(macos, { recursive: true });
  writeFileSync(path.join(macos, "sequence"), '#!/bin/sh\n[ "$1" = --version ] && echo "Nova 0.2.0 (abc123def456)"\n'); chmodSync(path.join(macos, "sequence"), 0o755);
  writeFileSync(path.join(macos, "seqd"), "#!/bin/sh\n"); chmodSync(path.join(macos, "seqd"), 0o755);
  writeFileSync(path.join(app, "Contents", "Info.plist"), `<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>${id}</string></dict></plist>`);
  const out = path.join(dir, "dist");
  mkdirSync(out, { recursive: true });
  assert.equal(spawnSync("ditto", ["-c", "-k", "--keepParent", app, path.join(out, asset)], { windowsHide: true }).status, 0);
  const sum = corrupt ? "0".repeat(64) : createHash("sha256").update(readFileSync(path.join(out, asset))).digest("hex");
  writeFileSync(path.join(out, `${asset}.sha256`), `${sum}  ${asset}\n`);
  return out;
}

/** A HOME holding the person's data, a prefix, and a fake mdfind that lists `found` plus the installed app. */
function machine(dir, found = []) {
  const home = path.join(dir, "home"), prefix = path.join(home, "Applications");
  for (const d of [".sequence", "Library/Application Support/app.sequence.next"]) { mkdirSync(path.join(home, d), { recursive: true }); writeFileSync(path.join(home, d, "keep"), "data"); }
  const mdfind = path.join(dir, "mdfind");
  writeFileSync(mdfind, `#!/bin/sh\nprintf '%s\\n' ${[path.join(realpathSync(dir), "home", "Applications", "Nova.app"), ...found].map((f) => `'${f}'`).join(" ")}\n`);
  chmodSync(mdfind, 0o755);
  return { home, prefix, env: { ...process.env, HOME: home, SEQ_INSTALL_PREFIX: prefix, SEQ_MDFIND: mdfind } };
}

const data = (home) => [".sequence", "Library/Application Support/app.sequence.next"].map((d) => readFileSync(path.join(home, d, "keep"), "utf8"));

test("scripts/install-local.sh parses", () => {
  assert.equal(spawnSync("sh", ["-n", SCRIPT], { windowsHide: true }).status, 0);
});

test("install-local installs the checked build, prints its commit and leaves the person's data alone", { skip: !mac }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "install-local-"));
  try {
    const m = machine(dir, [path.join(dir, "old", "Nova-1125.stale")]);
    const r = spawnSync("sh", [SCRIPT, dist(dir)], { windowsHide: true, encoding: "utf8", env: m.env });
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.ok(existsSync(path.join(m.prefix, "Nova.app/Contents/MacOS/sequence")));
    assert.match(r.stdout, /Nova\.app is Nova 0\.2\.0 \(abc123def456\)/, "the installed binary's own commit");
    assert.match(r.stdout, /Nova-1125\.stale/, "a non-.app copy with the id is named as a note");
    assert.deepEqual(data(m.home), ["data", "data"]);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("install-local fails loudly naming every other Nova.app macOS could open instead", { skip: !mac }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "install-local-"));
  try {
    const strays = ["/Users/x/dev/firstrun-app/Nova.app", "/Users/x/dev/release-probe/SequenceNova.app"];
    const m = machine(dir, strays);
    const r = spawnSync("sh", [SCRIPT, dist(dir)], { windowsHide: true, encoding: "utf8", env: m.env });
    assert.equal(r.status, 3, r.stdout + r.stderr);
    for (const s of strays) assert.ok(r.stderr.includes(s), `names ${s}`);
    assert.doesNotMatch(r.stderr, new RegExp(`${path.basename(dir)}/home/Applications/Nova.app\\n`), "not the one it installed");
    assert.deepEqual(data(m.home), ["data", "data"]);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("install-local installs nothing from a zip whose checksum does not match, and keeps an app that is not Nova", { skip: !mac }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "install-local-"));
  try {
    const m = machine(dir);
    const bad = spawnSync("sh", [SCRIPT, dist(dir, { corrupt: true })], { windowsHide: true, encoding: "utf8", env: m.env });
    assert.notEqual(bad.status, 0);
    assert.equal(existsSync(path.join(m.prefix, "Nova.app")), false);
    const other = path.join(m.prefix, "Nova.app", "Contents");
    mkdirSync(other, { recursive: true });
    writeFileSync(path.join(other, "Info.plist"), '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>com.other.nova</string></dict></plist>');
    const kept = spawnSync("sh", [SCRIPT, dist(mkdtempSync(path.join(dir, "d-")))], { windowsHide: true, encoding: "utf8", env: m.env });
    assert.notEqual(kept.status, 0);
    assert.match(kept.stderr, /is not Nova/);
    assert.match(readFileSync(path.join(other, "Info.plist"), "utf8"), /com\.other\.nova/);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
