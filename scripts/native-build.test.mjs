// Run: node --test scripts/native-build.test.mjs
// The script that puts the native window and its engine in one folder: what it accepts, what it refuses to write over, when
// it leaves a running engine alone, and that the data folder's name is the one the window looks for.
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { BUILDS, DATA, busy, checkFolder, connect, options, place } from "./native-build.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const read = (f) => fs.readFileSync(path.join(ROOT, f), "utf8");
const temp = (t) => {
  const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "nova-native-build-")));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  return dir;
};

test("a folder is needed, projects must exist, and only --stop is an option", (t) => {
  const dir = temp(t);
  assert.throws(() => options([]), /usage/);
  assert.throws(() => options(["out", "--force"]), /unknown option --force/);
  assert.throws(() => options(["out", "gone"], dir), /gone is not a folder/);
  fs.mkdirSync(path.join(dir, "Studio"));
  assert.deepEqual(options(["out", "Studio", "--stop"], dir), { folder: path.join(dir, "out"), projects: [path.join(dir, "Studio")], stop: true });
});

test("a folder with other files is refused, an empty one and an earlier build are not", (t) => {
  const dir = temp(t);
  checkFolder(path.join(dir, "new"));
  checkFolder(dir);
  fs.writeFileSync(path.join(dir, "letter.txt"), "mine");
  assert.throws(() => checkFolder(dir), /already holds other files/);
  fs.mkdirSync(path.join(dir, DATA));
  checkFolder(dir);
});

test("building again replaces the programs and keeps what the person has", (t) => {
  const dir = temp(t), made = path.join(dir, "made"), out = path.join(dir, "out");
  fs.mkdirSync(made);
  const program = path.join(made, "nova");
  for (const version of ["one", "two"]) {
    fs.writeFileSync(program, version);
    place(out, [program]);
    assert.equal(fs.readFileSync(path.join(out, "nova"), "utf8"), version);
    fs.writeFileSync(path.join(out, DATA, "chats"), "kept");
  }
  assert.equal(fs.readFileSync(path.join(out, DATA, "chats"), "utf8"), "kept");
  assert.deepEqual(fs.readdirSync(out).sort(), ["nova", DATA], "nothing half copied stays");
});

test("a session at work or waiting for the person holds the build, others do not", () => {
  const threads = ["Working", "Waiting", "NeedsYou", "Done", "Idle", "Stopped", "Failed"].map((status) => ({ status, title: status }));
  assert.deepEqual(busy({ workbench: { threads } }), ["Working", "Waiting", "NeedsYou"]);
  assert.deepEqual(busy({}), []);
});

test("the words for a session's state are the engine's own", () => {
  const states = /pub enum V2ThreadStatus \{([^}]*)\}/.exec(read("crates/seq-shell/src/v2_bridge.rs"))[1];
  for (const word of ["Working", "Waiting", "NeedsYou"]) assert.match(states, new RegExp(`\\b${word},`));
});

test("no engine and a file left behind both count as none running", async (t) => {
  const dir = temp(t);
  assert.equal(await connect(dir), null);
  fs.writeFileSync(path.join(dir, "host.json"), JSON.stringify({ host_generation: "0".repeat(32), port: 1, pid: 1 }));
  assert.equal(await connect(dir), null);
});

test("the window looks for the folder this script makes, and every program built is one the manifests name", () => {
  assert.ok(read("app/src/place.rs").includes(`beside.join("${DATA}")`));
  const manifests = { "seq-bridge": "crates/seq-bridge/Cargo.toml", "sequence-daemon": "crates/daemon/Cargo.toml", nova: "app/Cargo.toml" };
  for (const { packages } of BUILDS) for (const name of packages) assert.match(read(manifests[name]), new RegExp(`^name = "${name}"$`, "m"));
});
