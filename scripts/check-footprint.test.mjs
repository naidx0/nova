// Run: node --test scripts/check-footprint.test.mjs
import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, writeFileSync, rmSync, truncateSync, mkdirSync, readdirSync, readFileSync, existsSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve, dirname } from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { APP_LIMIT_BYTES, checkSize, defaultAppPath, defaultSeqdPath, seqdLimit, SEQD_LIMIT_BYTES, SEQD_LIMIT_WIN32 } from "./check-footprint.mjs";

const script = join(dirname(fileURLToPath(import.meta.url)), "check-footprint.mjs");
const dir = mkdtempSync(join(tmpdir(), "seq-footprint-"));
test.after(() => rmSync(dir, { recursive: true, force: true }));

function sized(name, bytes) {
  const p = join(dir, name);
  writeFileSync(p, "");
  truncateSync(p, bytes);
  return p;
}
const run = (...args) => spawnSync(process.execPath, [script, ...args], { encoding: "utf8", windowsHide: true });

test("the cap is per-platform: 6 MiB on unix, 9 MiB on Windows MSVC", () => {
  assert.equal(SEQD_LIMIT_BYTES, 6291456);
  assert.equal(SEQD_LIMIT_WIN32, 9437184);
  assert.equal(seqdLimit("win32"), SEQD_LIMIT_WIN32);
  assert.equal(seqdLimit("darwin"), SEQD_LIMIT_BYTES);
  assert.equal(seqdLimit("linux"), SEQD_LIMIT_BYTES);
  // an unknown platform gets the strict unix cap, never a bigger one
  assert.equal(seqdLimit("freebsd"), SEQD_LIMIT_BYTES);
});

test("platform cap: the measured MSVC floor passes on win32 only", () => {
  const floor = sized("msvc-floor", 6_917_632); // ticket 255/285 floor, docs/bench
  assert.equal(checkSize(floor, seqdLimit("win32")).ok, true); // positive control
  assert.equal(checkSize(floor, seqdLimit("darwin")).ok, false); // unix cap still fails it
  assert.equal(checkSize(floor, seqdLimit("linux")).ok, false);
});

test("positive control: small file passes", () => {
  const r = checkSize(sized("small", 4_410_568));
  assert.equal(r.ok, true);
  assert.equal(run(sized("small2", 1000)).status, 0);
});

test("boundary: exactly the limit passes, one byte over fails", () => {
  assert.equal(checkSize(sized("exact", SEQD_LIMIT_BYTES), SEQD_LIMIT_BYTES).ok, true);
  assert.equal(checkSize(sized("over1", SEQD_LIMIT_BYTES + 1), SEQD_LIMIT_BYTES).ok, false);
  const win = seqdLimit("win32");
  assert.equal(checkSize(sized("wexact", win), win).ok, true);
  assert.equal(checkSize(sized("wover", win + 1), win).ok, false);
});

test("negative control: planted oversize file fails with non-zero exit", () => {
  const big = sized("big", seqdLimit() + 1024 * 1024);
  assert.equal(checkSize(big).ok, false);
  const r = run(big);
  assert.equal(r.status, 1);
  assert.match(r.stderr, /limit/);
});

test("the script reads the host platform cap by default", () => {
  assert.equal(run(sized("at-cap", seqdLimit())).status, 0);
  assert.equal(run(sized("past-cap", seqdLimit() + 1)).status, 1);
});

test("missing file fails instead of passing", () => {
  assert.equal(checkSize(join(dir, "nope")).ok, false);
  assert.equal(run(join(dir, "nope")).status, 1);
});

test("--limit overrides", () => {
  const p = sized("mid", 5000);
  assert.equal(run(p, "--limit", "4000").status, 1);
  assert.equal(run(p, "--limit", "6000").status, 0);
});

test("--app reports against 24 MiB and never fails on size: an oversize app passes with a printed warning (Nov 24)", () => {
  assert.equal(APP_LIMIT_BYTES, 25165824);
  assert.equal(run("--app", sized("app-macos-nov12", 16513824)).status, 0);
  assert.equal(run("--app", sized("app-v010-nov22", 17863056)).status, 0, "the v0.1.0 release build fits");
  assert.equal(run("--app", sized("app-at-cap", APP_LIMIT_BYTES)).status, 0);
  const over = run("--app", sized("app-over", APP_LIMIT_BYTES + 1));
  assert.equal(over.status, 0, "an app over 24 MiB does not fail a gate");
  assert.match(over.stdout, /^warning: .*25165824 B limit \(1 B over\) \(report only/m);
  const big = run("--app", sized("app-way-over", 28144128));
  assert.equal(big.status, 0);
  assert.match(big.stdout, /2978304 B over/);
  assert.match(run("--app", sized("app-under", 18404128)).stdout, /6761696 B, 26\.9% headroom/, "under the line prints its headroom");
  assert.equal(run("--app", sized("app-over-limit", 2000), "--limit", "1000").status, 1, "an explicit --limit still enforces");
  assert.equal(run(sized("seqd-over", SEQD_LIMIT_WIN32 + 1)).status, 1, "seqd keeps its hard cap");
});

test("--app refuses a directory: a folder's own entry size is not a binary size", () => {
  const folder = join(dir, "Sequence.app");
  mkdirSync(folder);
  const r = run("--app", folder);
  assert.notEqual(r.status, 0);
  assert.match(r.stderr, /not a regular file/);
  assert.equal(checkSize(folder).ok, false);
  assert.equal(run(folder).status, 1); // the seqd path is checked the same way
  assert.equal(run("--app", sized("app-regular", 1000)).status, 0); // positive control
});

test("the refusal names what was given: a folder is a folder, a device is a device", () => {
  const folder = join(dir, "named.app");
  mkdirSync(folder);
  const f = run("--app", folder);
  assert.equal(f.status, 1);
  assert.match(f.stderr, /is a folder/);
  // /dev/null exists off Windows only; there the folder case above is the whole test.
  if (process.platform !== "win32") {
    const d = run("--app", "/dev/null");
    assert.equal(d.status, 1);
    assert.match(d.stderr, /is a character device, not a regular file/);
    assert.doesNotMatch(d.stderr, /folder/); // /dev/null is not a folder
  }
});

test("a 0-byte file fails as an empty build output, for --app and for seqd", () => {
  const empty = sized("empty-output", 0);
  const r = run("--app", empty);
  assert.equal(r.status, 1);
  assert.match(r.stderr, /empty build output/);
  assert.equal(checkSize(empty).ok, false);
  assert.equal(run(empty).status, 1);
  assert.equal(run(empty, "--limit", "999999999").status, 1); // a roomy cap does not excuse it
  assert.equal(run("--app", sized("one-byte", 1)).status, 0); // positive control: the check is on size 0 only
});

// Reviewer case from PR 1171 (#1168): a link is measured by its target, so lstatSync in place of statSync must go red.
test("--app follows a symlink to a file and measures the target, not the link", () => {
  const target = sized("link-target", 1024);
  const link = join(dir, "link-to-file");
  const bigLink = join(dir, "link-to-big");
  let linked = true;
  try {
    symlinkSync(target, link);
    symlinkSync(sized("link-big-target", APP_LIMIT_BYTES + 1), bigLink);
  } catch (e) {
    if (e.code !== "EPERM") throw e;
    linked = false; // a host that refuses symlinks (Windows without the privilege): nothing about a link to check
  }
  if (linked) {
    assert.equal(run("--app", link).status, 0);
    assert.equal(checkSize(link).ok, true);
    assert.equal(checkSize(link).size, 1024);
    assert.match(run("--app", bigLink).stdout, /1 B over/); // measures the target: over the line (report only)
  }
});

test("--limit wins over --app's default in either order (1059)", () => {
  const p = sized("app-mid", 5000);
  assert.equal(run("--limit", "4000", "--app", p).status, 1);
  assert.equal(run("--app", p, "--limit", "4000").status, 1);
  assert.equal(run("--limit", "6000", "--app", p).status, 0);
  assert.equal(run("--app", p, "--limit", "6000").status, 0);
});

// Nov 24 2026: nothing measured the desktop bridge on Windows, where main sat 300,032 B under the cap and #2165 went 2,955,776 B
// over. `--app` alone measures this platform's own release build of it.
test("--app with no path measures this platform's native release build, and says where it looked", () => {
  const root = mkdtempSync(join(tmpdir(), "seq-footprint-root-"));
  const exe = defaultAppPath(root, process.platform, {});
  const r0 = spawnSync(process.execPath, [script, "--app", "--root", root], { env: { ...process.env, CARGO_TARGET_DIR: "" }, encoding: "utf8", windowsHide: true });
  assert.equal(r0.status, 1, "no build: not measured is a failure, never a pass");
  assert.ok(r0.stderr.includes(exe), r0.stderr);
  mkdirSync(dirname(exe), { recursive: true });
  writeFileSync(exe, ""); truncateSync(exe, 24_865_792); // main on Windows, Nov 24
  const r1 = spawnSync(process.execPath, [script, "--app", "--root", root], { env: { ...process.env, CARGO_TARGET_DIR: "" }, encoding: "utf8", windowsHide: true });
  assert.equal(r1.status, 0, r1.stderr);
  assert.match(r1.stdout, /24865792 B <= 25165824 B limit \(300032 B, 1\.2% headroom\)/);
  truncateSync(exe, 28_121_600); // #2165 on Windows: over the line, reported, not failed (Nov 24)
  const r2 = spawnSync(process.execPath, [script, "--app", "--root", root], { env: { ...process.env, CARGO_TARGET_DIR: "" }, encoding: "utf8", windowsHide: true });
  assert.equal(r2.status, 0, r2.stderr);
  assert.match(r2.stdout, /^warning: .*2955776 B over/m);
  rmSync(root, { recursive: true, force: true });
});

test("the app's default path is target's release build for the platform, or CARGO_TARGET_DIR's", () => {
  const root = resolve("/r");
  assert.equal(defaultAppPath(root, "win32", {}), join(root, "target", "release", "seq-bridge.exe"));
  assert.equal(defaultAppPath(root, "darwin", {}), join(root, "target", "release", "seq-bridge"));
  assert.equal(defaultAppPath(root, "linux", { CARGO_TARGET_DIR: "/t" }), resolve("/t", "release", "seq-bridge"));
});

test("default path names the platform binary", () => {
  const root = resolve("/r");
  assert.equal(defaultSeqdPath(root, "win32", { CARGO_TARGET_DIR: "other" }), join(root, "other", "release", "seqd.exe"));
  assert.equal(defaultSeqdPath(root, "win32", {}), join(root, "target", "release", "seqd.exe"));
  assert.equal(defaultSeqdPath(root, "linux", {}), join(root, "target", "release", "seqd"));
});

// Ticket 42: `features = ["full"]` on tokio in seq-mcp and seq-providers pulled fs, signal and parking_lot into seqd
// (20,480 B) although nothing in the tree uses them. The crates take the workspace's tokio set instead.
const enablesTokioFull = (toml) => /^\s*tokio\s*=\s*\{[^}\n]*"full"/m.test(toml);

test("tokio-full detector: planted specimen is found, the workspace form is not", () => {
  assert.equal(enablesTokioFull('tokio = { workspace = true, features = ["full"] }'), true);
  assert.equal(enablesTokioFull('tokio = { version = "1", features = ["rt", "full"] }'), true);
  assert.equal(enablesTokioFull("tokio.workspace = true"), false);
  assert.equal(enablesTokioFull('tokio = { workspace = true, features = ["test-util"] }'), false);
});

test("no crate enables tokio's full feature set", () => {
  const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
  const tomls = readdirSync(join(root, "crates"))
    .map((d) => join(root, "crates", d, "Cargo.toml"))
    .filter((p) => existsSync(p));
  assert.ok(tomls.length > 5, "the crates were found");
  const bad = tomls.filter((p) => enablesTokioFull(readFileSync(p, "utf8")));
  assert.deepEqual(bad, [], "name the tokio features used instead of full");
});
