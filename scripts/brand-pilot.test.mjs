// Sequence Pilot identity: mapping, optical files, runtime copies, no Diagonal Fade leftovers.
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const PKG = path.join(ROOT, "docs/brand/pilot");
const read = (p) => fs.readFileSync(path.join(ROOT, p), "utf8");
const exists = (p) => fs.existsSync(path.join(ROOT, p));

test("canonical mapping is DEFAULT=A listen, THINKING=B-think, SEARCHING=C-listen", () => {
  const readme = read("docs/brand/pilot/README.md");
  const states = JSON.parse(read("docs/brand/pilot/states/pilot-states.json"));
  assert.match(readme, /DEFAULT[\s\S]*A-listen/);
  assert.match(readme, /THINKING[\s\S]*B-think/);
  assert.match(readme, /SEARCHING[\s\S]*C-listen/);
  assert.equal(states.states.default.source, "A-listen");
  assert.equal(states.states.thinking.source, "B-think");
  assert.equal(states.states.searching.source, "C-listen");
  assert.equal(states.slices.length, 3);
});

test("optical 16/24/32/48/64 SVGs exist and 24/48 are marked unreviewed", () => {
  for (const st of ["default", "thinking", "searching"]) {
    assert.ok(exists(`docs/brand/pilot/states/${st}/svg/pilot-${st}-tile-master.svg`));
    assert.ok(exists(`docs/brand/pilot/states/${st}/svg/pilot-${st}-mark.svg`));
    for (const n of [16, 24, 32, 48, 64]) {
      assert.ok(exists(`docs/brand/pilot/states/${st}/tile/svg/pilot-${st}-tile-${n}.svg`), `${st} tile ${n}`);
      assert.ok(exists(`docs/brand/pilot/states/${st}/mark/svg/pilot-${st}-mark-${n}.svg`), `${st} mark ${n}`);
    }
  }
  const repo = read("docs/brand/pilot/REPO.md");
  assert.match(repo, /24 and 48 are newly derived/);
  assert.match(repo, /has not been opened on a Mac/);
});

test("transparent marks declare even-odd holes and no tile fill", () => {
  const mark = read("docs/brand/pilot/states/default/svg/pilot-default-mark.svg");
  assert.match(mark, /fill-rule="evenodd"/);
  // Changed contract (the locked Nova owl, docs/brand/nova): the tile is the violet tile, not #DAD3EA.
  assert.doesNotMatch(mark, /#5636e6/);
  assert.doesNotMatch(mark, /drop-shadow|feDropShadow|flood-opacity/);
  const tile = read("docs/brand/pilot/states/default/svg/pilot-default-tile-master.svg");
  assert.match(tile, /#5636e6/);
});

test("runtime icons are Pilot, not Diagonal Fade", () => {
  for (const p of [
    "site/public/favicon.svg",
    "site/public/sequence-mark.svg",
    "site/public/sequence-app-icon.svg",
    "site-nova/public/favicon.svg",
    "site-nova/public/sequence-mark.svg",
    "site/public/sequence-app-icon.svg",
  ]) assert.ok(exists(p), p);
  const fade = "Diagonal Fade";
  for (const p of ["site/public/favicon.svg", "site/public/sequence-mark.svg", "site-nova/public/favicon.svg"]) {
    assert.equal(read(p).includes(fade), false, p);
  }
});

test("make-icon.py --check is clean after install", () => {
  const r = spawnSync("python3", [path.join(ROOT, "scripts/make-icon.py"), "--check"], { encoding: "utf8", windowsHide: true });
  assert.equal(r.status, 0, `make-icon.py --check (needs python3 with Pillow: python3 -m pip install pillow): ${r.error?.message ?? ""}${r.stderr}${r.stdout}`);
});

test("inventory names reachable four-square mascot paths and GPUI family live_mark", () => {
  const inv = read("docs/brand/pilot/INVENTORY.md");
  assert.match(inv, /WorkingRow/);
  assert.match(inv, /pilotFace/);
  assert.match(inv, /WaitHead/);
  assert.match(inv, /TraceTab/);
  assert.match(inv, /live_mark/);
  assert.match(inv, /bundle icon/);
  assert.match(inv, /Ctrl\+K/);
  assert.match(inv, /KIT_MARK/);
});



test("the site icon generator writes the day and night SVGs without the retired desktop outputs", () => {
  const generator = read("site/scripts/make-icon.mjs");
  assert.match(generator, /for \(const mode of \['day', 'night'\]\)/);
  assert.match(generator, /logo\/nova-icon-\$\{mode\}\.svg/);
  assert.match(generator, /fs\.writeFileSync\(svg, icon\(mode, jpg\)\)/);
  assert.doesNotMatch(generator, /native\/scenes|nova-icon-.*-macos-/);
});
