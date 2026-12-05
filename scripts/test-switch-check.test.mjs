import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, relative } from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { carriers, marker } from "./test-switch-check.mjs";

const SCRIPT = fileURLToPath(new URL("./test-switch-check.mjs", import.meta.url));
const SCRIPTS = dirname(SCRIPT);
const ROOT = join(SCRIPTS, "..");

test("the marker is read from the test switch's own source", () => {
  assert.equal(marker('pub const MARKER: &str = "abc-store";\n'), "abc-store");
  assert.throws(() => marker("no marker here"), /no MARKER/);
  assert.match(marker(), /^[a-z-]{8,}$/);
});

test("a binary with the marker planted fails the check and a clean one passes", () => {
  const dir = mkdtempSync(join(tmpdir(), "test-switch-check-"));
  try {
    const planted = join(dir, "planted");
    const clean = join(dir, "clean");
    writeFileSync(planted, Buffer.concat([Buffer.from([0, 1, 2, 0xff]), Buffer.from(`${marker()}-1234-0-`), Buffer.from([0])]));
    writeFileSync(clean, Buffer.from([0, 1, 2, 0xff, 0x73, 0x65, 0x71]));
    assert.deepEqual(carriers([planted, clean]), [planted]);
    const run = (...files) => spawnSync(process.execPath, [SCRIPT, ...files], { encoding: "utf8", windowsHide: true });
    assert.equal(run(planted, clean).status, 1);
    assert.match(run(planted).stderr, /test switch/);
    assert.equal(run(clean).status, 0);
    assert.equal(run().status, 2, "no file named is a usage error, not a pass");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("a binary built with seq-peer's local-relay-ca fails the check, named as that switch", () => {
  const mark = marker(readFileSync(join(ROOT, "crates/seq-peer/src/local_relay_ca.rs"), "utf8"));
  assert.match(mark, /^[a-z-]{8,}$/);
  assert.notEqual(mark, marker(), "its own marker, not the test switch's");
  const dir = mkdtempSync(join(tmpdir(), "test-switch-check-relay-"));
  try {
    const planted = join(dir, "planted");
    writeFileSync(planted, Buffer.concat([Buffer.from([0, 0xff]), Buffer.from(`relay root refused (${mark})`), Buffer.from([0])]));
    const r = spawnSync(process.execPath, [SCRIPT, planted], { encoding: "utf8", windowsHide: true });
    assert.equal(r.status, 1, r.stdout + r.stderr);
    assert.match(r.stderr, /local-relay-ca/);
    assert.doesNotMatch(r.stderr, /test switch/, "named as the switch it is");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("run through a symlinked folder or a relative path, the check still scans and fails on a planted file", () => {
  const dir = mkdtempSync(join(tmpdir(), "test-switch-check-link-"));
  try {
    const planted = join(dir, "planted");
    writeFileSync(planted, Buffer.from(`\0${marker()}-1-0-\0`));
    // A junction on Windows: no admin right needed, and the same lexical-versus-real path split as a symlink.
    const link = join(dir, "scripts-link");
    symlinkSync(SCRIPTS, link, process.platform === "win32" ? "junction" : "dir");
    const run = (script, cwd) => spawnSync(process.execPath, [script, planted], { cwd, encoding: "utf8", windowsHide: true });
    const linked = run(join(link, "test-switch-check.mjs"), dir);
    assert.equal(linked.status, 1, `through a symlinked folder: ${linked.stdout}${linked.stderr}`);
    const rel = run(relative(ROOT, SCRIPT), ROOT);
    assert.equal(rel.status, 1, `through a relative path: ${rel.stdout}${rel.stderr}`);
    const relLink = run(relative(dir, join(link, "test-switch-check.mjs")), dir);
    assert.equal(relLink.status, 1, `relative, through the link: ${relLink.stdout}${relLink.stderr}`);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

// Every place a release flow packs a binary has the check before it. The flows are derived: every script and workflow
// with a pack command (tar -c, Compress-Archive, ditto -c, zip, 7z a), not a hand-written list.
const PACK = /Compress-Archive|\btar\b[^\n|]*\s-[a-zA-Z]*c[a-zA-Z]*f?\b|\bditto\s+-c\b|\bzip\s+-|\b7z\s+a\b/g;
// A command line that runs the check; a comment naming it is not one.
const CHECK = /^(?![ \t]*(?:#|\/\/)).*test-switch-check\.mjs/gm;
// Packs nothing that ships: each entry says why. The list is checked to stay true (each still packs).
const NOT_SHIPPED = {
  "scripts/test-install-node.sh": "packs a seq-node built for its own install test, into a temporary folder",
};

/** Text spans a check must share with the pack it guards: a workflow's jobs, else the whole file. */
function units(text, file) {
  if (!file.startsWith(".github/workflows/")) return [{ name: file, start: 0, text }];
  const jobs = text.indexOf("\njobs:");
  if (jobs < 0) return [{ name: file, start: 0, text }];
  const re = /^ {2}([A-Za-z0-9_-]+):\s*$/gm;
  re.lastIndex = jobs;
  const heads = [...text.matchAll(re)].filter((m) => m.index > jobs);
  return heads.map((m, i) => {
    const end = i + 1 < heads.length ? heads[i + 1].index : text.length;
    return { name: `${file} job ${m[1]}`, start: m.index, text: text.slice(m.index, end) };
  });
}

/** The pack commands in `text` with no test-switch check earlier in the same unit, as "<unit>: <line>". */
export function unguardedPacks(text, file) {
  const bad = [];
  for (const u of units(text, file)) {
    const firstCheck = [...u.text.matchAll(CHECK)][0]?.index ?? Infinity;
    for (const m of u.text.matchAll(PACK)) {
      if (m.index < firstCheck) bad.push(`${u.name}: ${u.text.slice(u.text.lastIndexOf("\n", m.index) + 1, u.text.indexOf("\n", m.index)).trim()}`);
    }
  }
  return bad;
}

function flows() {
  const files = [];
  for (const d of ["scripts", ".github/workflows"]) {
    for (const f of readdirSync(join(ROOT, d))) {
      if (!/\.(sh|mjs|ps1|ya?ml)$/.test(f) || /\.test\.mjs$/.test(f) || f === "test-switch-check.mjs") continue;
      const rel = `${d}/${f}`;
      const text = readFileSync(join(ROOT, rel), "utf8");
      if (text.match(PACK)) files.push({ rel, text });
    }
  }
  return files;
}

test("every release flow runs the test-switch check before it packs a binary", () => {
  const all = flows();
  const names = all.map((f) => f.rel);
  for (const want of [".github/workflows/release.yml", "scripts/release-local.sh", "scripts/release.mjs", "scripts/release-linux-node.sh"]) {
    assert.ok(names.includes(want), `${want} is found as a flow that packs`);
  }
  for (const f of Object.keys(NOT_SHIPPED)) assert.ok(names.includes(f), `${f} is excused but no longer packs: drop it from the list`);
  const bad = all.filter((f) => !(f.rel in NOT_SHIPPED)).flatMap((f) => unguardedPacks(f.text, f.rel));
  assert.deepEqual(bad, [], "a pack without the test-switch check before it");
});

test("controls: the pack scan flags a flow with a check removed and passes one with the check first", () => {
  assert.deepEqual(unguardedPacks("cargo build\nnode scripts/test-switch-check.mjs a\ntar -czf a.tgz a\n", "scripts/x.sh"), []);
  assert.equal(unguardedPacks("cargo build\ntar -czf a.tgz a\nnode scripts/test-switch-check.mjs a\n", "scripts/x.sh").length, 1, "after the pack is too late");
  assert.equal(unguardedPacks("# node scripts/test-switch-check.mjs a\ntar -czf a.tgz a\n", "scripts/x.sh").length, 1, "a comment is not a check");
  assert.equal(unguardedPacks("Compress-Archive -Path a.exe -DestinationPath a.zip\n", "scripts/x.mjs").length, 1);
  // Each real flow, with each one of its checks removed in turn, is flagged.
  for (const f of flows().filter((f) => !(f.rel in NOT_SHIPPED))) {
    const lines = f.text.split("\n");
    const checks = lines.flatMap((l, i) => (/test-switch-check\.mjs/.test(l) && !/^\s*(#|\/\/)/.test(l) ? [i] : []));
    assert.ok(checks.length > 0, `${f.rel} has a check`);
    for (const i of checks) {
      const without = lines.filter((_, j) => j !== i).join("\n");
      assert.ok(unguardedPacks(without, f.rel).length > 0, `${f.rel} without line ${i + 1} is flagged`);
    }
  }
});
