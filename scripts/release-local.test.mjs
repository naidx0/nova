// scripts/release-local.sh: the Mac release build. With --no-build and stub binaries it must pack exactly the archives
// release.yml names, each with a checksum that matches, put seqd inside the app, report an app over 24 MiB without refusing it,
// and refuse an empty app build.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, writeFileSync, readFileSync, readdirSync, rmSync, chmodSync, truncateSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { createHash } from "node:crypto";
import { fileURLToPath } from "node:url";
import { gunzipSync } from "node:zlib";
import { APP_LIMIT_BYTES } from "./check-footprint.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const SCRIPT = path.join(ROOT, "scripts", "release-local.sh");
const mac = process.platform === "darwin";
const triple = process.arch === "arm64" ? "aarch64-apple-darwin" : "x86_64-apple-darwin";

function stubs(dir) {
  const bin = (name, body) => { const p = path.join(dir, name); writeFileSync(p, body); chmodSync(p, 0o755); return p; };
  return { seqd: bin("seqd", "#!/bin/sh\necho seqd\n"), app: bin("sequence", "#!/bin/sh\necho app\n"), node: bin("seq-node", "#!/bin/sh\necho node\n") };
}

const run = (s, out) => spawnSync("bash", [SCRIPT, "--no-build"], {
  encoding: "utf8", windowsHide: true,
  env: { ...process.env, SEQ_RELEASE_SEQD: s.seqd, SEQ_RELEASE_APP: s.app, SEQ_RELEASE_NODE: s.node, SEQ_RELEASE_OUT: out },
});

test("scripts/release-local.sh parses", () => {
  assert.equal(spawnSync("bash", ["-n", SCRIPT], { windowsHide: true }).status, 0);
});

test("release-local.sh packs release.yml's archives, each with a matching checksum, seqd inside the app", { skip: !mac, timeout: 120_000 }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "release-local-"));
  try {
    const out = path.join(dir, "dist");
    const r = run(stubs(dir), out);
    assert.equal(r.status, 0, r.stdout + r.stderr);
    const archives = [`sequence-${triple}.tar.gz`, `seq-node-${triple}.tar.gz`, `Nova-${triple}.zip`];
    for (const a of archives) {
      const want = readFileSync(path.join(out, `${a}.sha256`), "utf8").split(/\s+/)[0];
      const got = createHash("sha256").update(readFileSync(path.join(out, a))).digest("hex");
      assert.equal(got, want, `${a}'s checksum`);
    }
    assert.ok(existsSync(path.join(out, "install-node.sh")), "the server installer is served beside the archives");
    assert.match(readFileSync(path.join(out, "README.txt"), "utf8"), /SEQ_BASE_URL="file:\/\/\$PWD" sh install\.sh/, "the package says how to install it");
    const files = readdirSync(out).sort();
    assert.deepEqual(files.filter((f) => !f.endsWith(".sha256") && !f.endsWith(".sh") && f !== "README.txt").sort(), archives.sort(), "only the named archives");
    const unzipped = path.join(dir, "unzipped");
    assert.equal(spawnSync("ditto", ["-x", "-k", path.join(out, `Nova-${triple}.zip`), unzipped], { windowsHide: true }).status, 0);
    assert.equal(readFileSync(path.join(unzipped, "Nova.app/Contents/MacOS/seqd"), "utf8"), "#!/bin/sh\necho seqd\n", "seqd inside the app");
    const tar = spawnSync("tar", ["-tzf", path.join(out, `sequence-${triple}.tar.gz`)], { encoding: "utf8", windowsHide: true });
    assert.deepEqual(tar.stdout.trim().split("\n").filter((l) => !l.endsWith("/")).sort(), [`sequence-${triple}/seqd`, `sequence-${triple}/sequence`]);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("release-local.sh packs an app over 24 MiB with a size warning (report only, Nov 24), and nothing for an empty app", { skip: !mac, timeout: 120_000 }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "release-local-"));
  try {
    const s = stubs(dir);
    truncateSync(s.app, APP_LIMIT_BYTES + 1);
    const out = path.join(dir, "dist");
    const r = run(s, out);
    assert.equal(r.status, 0, r.stderr);
    assert.match(r.stdout, /warning: .*\(1 B over\).*report only/);
    assert.ok(readdirSync(out).length > 0, "the oversize app was packed");
    truncateSync(s.app, 0);
    const out2 = path.join(dir, "dist-empty");
    assert.notEqual(run(s, out2).status, 0, "an empty app build still fails");
    assert.equal(existsSync(out2), false, "and nothing was packed");
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

// macOS tar copies a file's extended attributes (com.apple.provenance, quarantine) into the archive as
// LIBARCHIVE.xattr.* headers; GNU tar on Debian and Ubuntu prints "Ignoring unknown extended header keyword" for each one
// on every seq-node install. The archives carry the files only.
test("release-local.sh's tarballs carry no Mac file attributes", { skip: !mac, timeout: 120_000 }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "release-local-"));
  try {
    const s = stubs(dir);
    for (const f of [s.seqd, s.app, s.node]) {
      assert.equal(spawnSync("xattr", ["-w", "com.example.planted", "1", f], { windowsHide: true }).status, 0);
    }
    const out = path.join(dir, "dist");
    const r = run(s, out);
    assert.equal(r.status, 0, r.stdout + r.stderr);
    for (const a of [`sequence-${triple}.tar.gz`, `seq-node-${triple}.tar.gz`]) {
      const raw = gunzipSync(readFileSync(path.join(out, a))).toString("latin1");
      assert.ok(raw.includes("echo seqd") || raw.includes("echo node"), `${a} holds the binaries`);
      assert.equal(raw.includes("com.example.planted"), false, `${a} carries no extended attribute`);
    }
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("release-local.sh builds the app with NOVA_BUILD_COMMIT set to this commit, so `sequence --version` names it", { skip: !mac, timeout: 300_000 }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "release-local-"));
  try {
    const s = stubs(dir), seen = path.join(dir, "seen");
    writeFileSync(path.join(dir, "cargo"), `#!/bin/sh\nprintf '%s\\n' "\${NOVA_BUILD_COMMIT:-unset}" >> "${seen}"\n`); chmodSync(path.join(dir, "cargo"), 0o755);
    // Its own queue: inside a gate the machine's queue is held by that gate, and the build's `verify slot` would wait on it.
    const r = spawnSync("bash", [SCRIPT], { windowsHide: true, encoding: "utf8", env: { ...process.env, SEQUENCE_DATA: path.join(dir, "data"), VERIFY_HEAVY: path.join(dir, "heavy"), PATH: `${dir}:${process.env.PATH}`, SEQ_RELEASE_SEQD: s.seqd, SEQ_RELEASE_APP: s.app, SEQ_RELEASE_NODE: s.node, SEQ_RELEASE_OUT: path.join(dir, "dist") } });
    assert.equal(r.status, 0, r.stdout + r.stderr);
    const head = spawnSync("git", ["rev-parse", "--short=12", "HEAD"], { windowsHide: true, cwd: ROOT, encoding: "utf8" }).stdout.trim();
    const got = readFileSync(seen, "utf8").trim().split("\n");
    assert.equal(got.length, 3, "three cargo builds");
    for (const c of got) assert.match(c, new RegExp(`^${head}(-dirty)?$`), "every build carries the commit");
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
