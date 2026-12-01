// Run: node --test tools/walk/poke.test.mjs
// tools/walk/poke.m posts presses, scrolls and keys to one pid's own window. Walks could not click (Nov 27 walk report): a plain
// posted press lands at the window's corner and is dropped. The self-test opens a window of its own off screen, sends the old
// plain press (negative control: must reach nothing) and poke's press, release, scroll and key (positive control: must arrive at
// the point sent). macOS only; it never moves the pointer or touches another app.
import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const SRC = path.join(path.dirname(fileURLToPath(import.meta.url)), "poke.m");
const mac = process.platform === "darwin";

function build(t) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "poke-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const bin = path.join(dir, "poke");
  const r = spawnSync("clang", ["-fobjc-arc", "-O2", "-Wall", "-Werror", "-framework", "AppKit", SRC, "-o", bin], { encoding: "utf8", windowsHide: true });
  assert.equal(r.status, 0, r.stderr);
  return bin;
}

test("poke builds and refuses bad arguments", { skip: !mac && "macOS only" }, (t) => {
  const bin = build(t);
  for (const args of [[], ["notapid", "click"], [String(process.pid), "nosuchcommand"]]) {
    const r = spawnSync(bin, args, { encoding: "utf8", windowsHide: true });
    assert.equal(r.status, 2, `${args.join(" ")}: ${r.stdout}${r.stderr}`);
  }
});

test("a plain posted press reaches nothing, poke's press, scroll and key arrive where sent", { skip: !mac && "macOS only" }, (t) => {
  const bin = build(t);
  const r = spawnSync(bin, ["selftest"], { encoding: "utf8", timeout: 30_000, windowsHide: true });
  assert.notEqual(r.status, 3, `this process may not post events at all (not even a key reached the view): ${r.stdout}`);
  assert.match(r.stdout, /raw press reached the view: nothing/, r.stdout);
  assert.match(r.stdout, /poke reached the view: down 100 150, up 100 150, scroll 120 60, key/, r.stdout);
  assert.equal(r.status, 0, r.stdout + r.stderr);
});
