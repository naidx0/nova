// Run: node --test scripts/verify-nova.test.mjs
// .claude/skills/verify-nova/verify-nova.mjs: a run never shows this computer's real name. The app is given a neutral
// one, and a run whose evidence names this machine is caught. Shots go to a public branch.
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import * as vn from "../.claude/skills/verify-nova/verify-nova.mjs";

const NEUTRAL = { win32: "Desk PC", darwin: "Studio Mac" }[process.platform] ?? "Build Box";
const tmp = (tag) => fs.mkdtempSync(path.join(os.tmpdir(), `vn-${tag}-`));
const host = os.hostname().split(".")[0];

test("the app is given a neutral computer name, never this one's", () => {
  const base = tmp("world");
  const run = { world: path.join(base, "world"), evidence: path.join(base, "evidence") };
  const script = path.join(base, "script.txt");
  fs.writeFileSync(script, "quit\n");
  const env = vn.makeWorld(run, { env: [] }, script);
  // The app names this computer from COMPUTERNAME first (seq-shell `default_device_name`), then HOSTNAME, then the
  // system's own name, which is the real one.
  assert.equal(env.COMPUTERNAME, NEUTRAL);
  assert.ok(!Object.values(env).some((v) => String(v).toLowerCase().includes(host.toLowerCase())), "no variable carries this computer's name");
  fs.rmSync(base, { recursive: true, force: true });
});

test("the world runs the fake ACP agent as Antigravity, so the picker can hand a thread to it", () => {
  const base = tmp("acp");
  const run = { world: path.join(base, "world"), evidence: path.join(base, "evidence") };
  const script = path.join(base, "script.txt");
  fs.writeFileSync(script, "quit\n");
  const env = vn.makeWorld(run, { env: [] }, script);
  const bin = path.join(run.world, "bin", process.platform === "win32" ? "agy.cmd" : "agy");
  assert.ok(fs.existsSync(bin), "agy is on the world's PATH");
  const target = process.platform === "win32" ? fs.readFileSync(bin, "utf8") : fs.readlinkSync(bin);
  assert.match(target, /fake-acp/, "and it is the fake ACP agent");
  assert.equal(env.FAKE_ACP_MODELS, "1", "it offers its models, as an ACP agent does, so the picker has a row to pick");
  fs.rmSync(base, { recursive: true, force: true });
});

test("evidence that names this computer is caught, in any case and any text file", () => {
  assert.ok(vn.realNames().some((n) => n.toLowerCase() === host.toLowerCase()), "this computer's host name is one of its real names");
  const dir = tmp("evidence");
  fs.mkdirSync(path.join(dir, "shots"));
  fs.writeFileSync(path.join(dir, "app.log"), `first frame drawn\nthis computer is ${NEUTRAL}\n`);
  fs.writeFileSync(path.join(dir, "shots", "frame.png"), Buffer.from([0x89, 0x50, 0x4e, 0x47]));
  assert.deepEqual(vn.leaks(dir), [], "control: clean evidence passes");
  fs.writeFileSync(path.join(dir, "store.json"), JSON.stringify({ messages: [[`ran on ${host.toLowerCase()}`]] }));
  assert.deepEqual(vn.leaks(dir), ["store.json"], "the planted name is found");
  fs.rmSync(dir, { recursive: true, force: true });
});

test("a script's restart lines cut it into launches of the same world, each ending in quit", () => {
  assert.deepEqual(vn.segments("pilot Ada\nshot a\nquit\n"), ["pilot Ada\nshot a\nquit\n"], "control: no restart, one launch");
  assert.deepEqual(vn.segments("# head\npilot Ada\nrestart\nshot b\n  restart  \nwait 10\nquit\n"), [
    "# head\npilot Ada\nquit\n",
    "shot b\nquit\n",
    "wait 10\nquit\n",
  ]);
});

test("a restart's launch reads the log from its own byte on, whatever came before", () => {
  const d = tmp("logfrom");
  const f = path.join(d, "app.log");
  fs.writeFileSync(f, "first launch: café ✓\n");
  const from = fs.statSync(f).size;
  fs.appendFileSync(f, "script 1: Theme(true)\n");
  assert.equal(vn.logSince(f, from), "script 1: Theme(true)\n", "the second launch's lines only, none cut");
  assert.equal(vn.logSince(f, 0), "first launch: café ✓\nscript 1: Theme(true)\n", "control: from the start, all of it");
  assert.equal(vn.logSince(path.join(d, "none.log"), 0), "", "no log yet is empty");
});
