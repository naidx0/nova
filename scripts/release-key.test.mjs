// scripts/release-key.mjs: the one command that makes Nova's release key. The seed reaches the keychain tool on its
// standard input only: never its arguments, its environment, a file, stdout or stderr, on success and on each failure.
// A stand-in keychain tool records its arguments, environment and a hash of its input; it never runs the real one.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createHash, createPrivateKey, generateKeyPairSync } from "node:crypto";
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { DEFAULTS, ITEM, KEYCHAIN, main } from "./release-key.mjs";

const SCRIPT = fileURLToPath(new URL("./release-key.mjs", import.meta.url));
const skip = process.platform === "win32" && "a POSIX stand-in keychain tool";
const PKCS8 = Buffer.from("302e020100300506032b657004220420", "hex");
const seedOf = (k) => k.privateKey.export({ format: "der", type: "pkcs8" }).subarray(-32);
const pubOf = (k) => k.publicKey.export({ format: "der", type: "spki" }).subarray(-32).toString("hex");

/** Every encoding of a seed the scan knows. */
function encodings(seed) {
  const pem = createPrivateKey({ key: Buffer.concat([PKCS8, seed]), format: "der", type: "pkcs8" }).export({ format: "pem", type: "pkcs8" });
  const hex = seed.toString("hex");
  return { "lower hex": hex, "upper hex": hex.toUpperCase(), base64: seed.toString("base64"), base64url: seed.toString("base64url"), "raw bytes": seed, PEM: pem, "JSON byte array": JSON.stringify([...seed]) };
}

/** The encodings of `seed` found in `bytes`. */
function leaks(seed, bytes) {
  const b = Buffer.from(bytes);
  const text = b.toString("latin1");
  const hex = seed.toString("hex");
  const found = [];
  if (text.includes(hex)) found.push("lower hex");
  if (text.includes(hex.toUpperCase())) found.push("upper hex");
  if (text.includes(seed.toString("base64").replace(/=+$/, ""))) found.push("base64");
  if (text.includes(seed.toString("base64url"))) found.push("base64url");
  if (b.includes(seed)) found.push("raw bytes");
  for (const m of text.matchAll(/-----BEGIN [A-Z ]+-----([\s\S]*?)-----END/g)) {
    if (Buffer.from(m[1].replace(/\\n|\s/g, ""), "base64").includes(seed)) found.push("PEM");
  }
  if (text.replace(/\s/g, "").includes([...seed].join(","))) found.push("JSON byte array");
  return found;
}

const walk = (dir) => readdirSync(dir, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(path.join(dir, e.name)) : [path.join(dir, e.name)]));

/** Where `seed` shows: the tool's arguments and environment, every file under `dir`, stdout and stderr. */
function scan(seed, dir, run, calls) {
  const where = [];
  const look = (channel, bytes) => where.push(...leaks(seed, bytes).map((e) => `${e} in ${channel}`));
  for (const c of calls) {
    look("its arguments", JSON.stringify(c.argv));
    look("its environment", JSON.stringify(c.env));
  }
  for (const f of walk(dir)) look(`file ${path.relative(dir, f)}`, readFileSync(f));
  look("stdout", run.stdout);
  look("stderr", run.stderr);
  return where;
}

/** A stand-in keychain tool in `dir`: it records each call and answers as an absent or present item (an older one,
 * whose comment is not the new public key), or fails, or says it stored the item and does not (`forgets`). A find
 * prints the item's attributes, as the real tool does without -w, never its secret. */
function standIn(dir, { exists = false, fails = false, forgets = false } = {}) {
  const tool = path.join(dir, "security");
  const log = path.join(dir, "calls.jsonl");
  writeFileSync(tool, `#!${process.execPath}
const fs = require("fs"), crypto = require("crypto");
const input = fs.readFileSync(0).toString();
const call = { argv: process.argv.slice(2), env: process.env, stdinSha256: crypto.createHash("sha256").update(input).digest("hex") };
const w = input.match(/ -w ([0-9a-fA-F]+) /);
if (w) {
  const key = crypto.createPrivateKey({ key: Buffer.concat([Buffer.from(${JSON.stringify(PKCS8.toString("hex"))}, "hex"), Buffer.from(w[1], "hex")]), format: "der", type: "pkcs8" });
  call.stdin = input.replace(w[1], "<seed>");
  call.publicKey = crypto.createPublicKey(key).export({ format: "der", type: "spki" }).subarray(-32).toString("hex");
}
fs.appendFileSync(${JSON.stringify(log)}, JSON.stringify(call) + "\\n");
const stored = ${JSON.stringify(path.join(dir, "stored"))};
if (call.argv[0] === "find-generic-password") {
  const held = fs.existsSync(stored) ? fs.readFileSync(stored, "utf8") : ${exists} ? "an older key" : null;
  if (held === null) process.exit(44);
  process.stdout.write('keychain: "login.keychain-db"\\nattributes:\\n    "icmt"<blob>="' + held + '"\\n');
  process.exit(0);
}
if (${fails}) { process.stdout.write(input); process.stderr.write("security: could not add: " + input); process.exit(1); }
if (!${forgets}) fs.writeFileSync(stored, (input.match(/ -j (\\S+) /) ?? [])[1] ?? "");
`);
  chmodSync(tool, 0o755);
  return { tool, calls: () => (existsSync(log) ? readFileSync(log, "utf8").trim().split("\n").map((l) => JSON.parse(l)) : []) };
}

/** Runs `fn` with stdout and stderr caught, inside `dir` and with `dir` as the temp folder. */
function caught(dir, fn) {
  const out = [];
  const err = [];
  const [w1, w2, cwd, tmp] = [process.stdout.write, process.stderr.write, process.cwd(), process.env.TMPDIR];
  process.stdout.write = (c) => out.push(Buffer.from(c)) > 0;
  process.stderr.write = (c) => err.push(Buffer.from(c)) > 0;
  process.chdir(dir);
  process.env.TMPDIR = dir;
  try {
    return { code: fn(), stdout: Buffer.concat(out), stderr: Buffer.concat(err) };
  } finally {
    process.stdout.write = w1;
    process.stderr.write = w2;
    process.chdir(cwd);
    if (tmp === undefined) delete process.env.TMPDIR;
    else process.env.TMPDIR = tmp;
  }
}

/** A temp folder with a recording `security` first on PATH, which nothing may run. */
function world(t) {
  const dir = mkdtempSync(path.join(tmpdir(), "release-key-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const bin = path.join(dir, "path-bin");
  mkdirSync(bin);
  writeFileSync(path.join(bin, "security"), `#!/bin/sh\necho ran > "${dir}/path-security-ran"\n`);
  chmodSync(path.join(bin, "security"), 0o755);
  const was = process.env.PATH;
  process.env.PATH = `${bin}${path.delimiter}${was}`;
  t.after(() => { process.env.PATH = was; });
  return dir;
}

test("the leak scan finds a seed planted in each channel and encoding before it may say none", { skip }, (t) => {
  const seed = seedOf(generateKeyPairSync("ed25519"));
  for (const [name, value] of Object.entries(encodings(seed))) {
    const dir = world(t);
    const s = standIn(dir);
    const text = name !== "raw bytes";
    if (text) spawnSync(s.tool, ["find-generic-password", value], { env: { ...process.env, PLANTED: value }, input: "", windowsHide: true });
    mkdirSync(path.join(dir, "deep"));
    writeFileSync(path.join(dir, "deep", "planted"), value);
    const run = caught(dir, () => { process.stdout.write(value); process.stderr.write(value); return 0; });
    const where = scan(seed, dir, run, s.calls());
    const channels = [...(text ? ["its arguments", "its environment"] : []), "file deep/planted", "stdout", "stderr"];
    for (const c of channels) assert.ok(where.includes(`${name} in ${c}`), `${name} planted in ${c}: found ${where}`);
  }
  // An argument or a variable cannot carry the seed's raw bytes (a zero byte ends it); only its encodings.
});

test("the keychain tool is /usr/bin/security by absolute path, and a security first on PATH never runs", { skip }, (t) => {
  assert.equal(KEYCHAIN, "/usr/bin/security");
  assert.equal(DEFAULTS.tool, KEYCHAIN);
  assert.ok(path.isAbsolute(DEFAULTS.tool));
  const dir = world(t);
  const s = standIn(dir);
  assert.equal(caught(dir, () => main([], { tool: s.tool })).code, 0);
  assert.equal(existsSync(path.join(dir, "path-security-ran")), false, "the planted security was never run");
});

test("release-key stores the seed through the keychain tool's standard input only", { skip }, (t) => {
  const dir = world(t);
  const s = standIn(dir);
  const k = generateKeyPairSync("ed25519");
  const seed = seedOf(k);
  const run = caught(dir, () => main([], { tool: s.tool, generate: () => k }));
  assert.equal(run.code, 0, run.stderr.toString());
  const [find, put, kept] = s.calls();
  assert.deepEqual(find.argv, ["find-generic-password", "-s", ITEM.service, "-a", ITEM.account]);
  assert.deepEqual(kept.argv, find.argv, "it looks once more, at the attributes only");
  assert.deepEqual(put.argv, ["-i"], "the seed is not an argument");
  const line = `add-generic-password -a ${ITEM.account} -s ${ITEM.service} -w ${seed.toString("hex")} -j ${pubOf(k)} -T ""\n`;
  assert.equal(put.stdin, line.replace(seed.toString("hex"), "<seed>"));
  assert.equal(put.stdinSha256, createHash("sha256").update(line).digest("hex"), "the seed itself, on standard input");
  const said = run.stdout.toString().split("\n");
  assert.equal(said[0], pubOf(k), "the public key first");
  assert.equal(put.publicKey, said[0], "the stored seed is the printed key's other half");
  assert.deepEqual(scan(seed, dir, run, s.calls()), []);
});

test("release-key refuses when the item exists, makes no key and leaks nothing", { skip }, (t) => {
  const dir = world(t);
  const s = standIn(dir, { exists: true });
  const k = generateKeyPairSync("ed25519");
  let made = 0;
  const run = caught(dir, () => main([], { tool: s.tool, generate: () => (made++, k) }));
  assert.equal(run.code, 1);
  assert.match(run.stderr.toString(), /already holds nova-release-key\. Run with --replace/);
  assert.equal(made, 0, "no key is made");
  assert.deepEqual(s.calls().map((c) => c.argv[0]), ["find-generic-password"]);
  assert.equal(run.stdout.length, 0);
  assert.deepEqual(scan(seedOf(k), dir, run, s.calls()), []);
});

test("release-key --replace replaces the item and leaks nothing", { skip }, (t) => {
  const dir = world(t);
  const s = standIn(dir, { exists: true });
  const k = generateKeyPairSync("ed25519");
  const run = caught(dir, () => main(["--replace"], { tool: s.tool, generate: () => k }));
  assert.equal(run.code, 0, run.stderr.toString());
  assert.match(s.calls()[1].stdin, / -T "" -U\n$/, "an update of the item");
  assert.equal(s.calls()[1].publicKey, pubOf(k));
  assert.deepEqual(scan(seedOf(k), dir, run, s.calls()), []);
});

test("release-key says the keychain tool failed without ever showing the key", { skip }, (t) => {
  const dir = world(t);
  const s = standIn(dir, { fails: true });
  const k = generateKeyPairSync("ed25519");
  const run = caught(dir, () => main([], { tool: s.tool, generate: () => k }));
  assert.equal(run.code, 1);
  assert.equal(run.stderr.toString(), "release-key: the keychain tool did not store the key (exit 1).\n", "the exit code, none of its words");
  assert.equal(run.stdout.length, 0, "no public key for a key that was not stored");
  assert.deepEqual(scan(seedOf(k), dir, run, s.calls()), [], "the tool echoed the key; nothing passed it on");
});

test("release-key prints no public key when the keychain tool says it stored the key and did not", { skip }, (t) => {
  const dir = world(t);
  const s = standIn(dir, { forgets: true });
  const k = generateKeyPairSync("ed25519");
  const run = caught(dir, () => main([], { tool: s.tool, generate: () => k }));
  assert.equal(run.code, 1);
  assert.match(run.stderr.toString(), /said it stored the key, but nova-release-key in your keychain is not it \(exit 44\)/);
  assert.equal(run.stdout.length, 0, "no public key");
  assert.deepEqual(scan(seedOf(k), dir, run, s.calls()), []);
});

test("release-key --replace prints no public key when the item the keychain holds is still the old one", { skip }, (t) => {
  const dir = world(t);
  const s = standIn(dir, { exists: true, forgets: true });
  const k = generateKeyPairSync("ed25519");
  const run = caught(dir, () => main(["--replace"], { tool: s.tool, generate: () => k }));
  assert.equal(run.code, 1);
  assert.equal(run.stderr.toString(), "release-key: the keychain tool said it stored the key, but nova-release-key in your keychain is not it (exit 0).\n", "none of the tool's words");
  assert.equal(run.stdout.length, 0, "no public key");
  const kept = s.calls().at(-1).argv;
  assert.ok(kept[0] === "find-generic-password" && !kept.includes("-w") && !kept.includes("-g"), "attributes only: no secret read, no dialog");
  assert.deepEqual(scan(seedOf(k), dir, run, s.calls()), []);
});

test("release-key --item keeps a second key beside the first, and takes only a plain item name", { skip }, (t) => {
  const dir = world(t);
  const s = standIn(dir);
  const run = caught(dir, () => main(["--item", "nova-release-key-2"], { tool: s.tool }));
  assert.equal(run.code, 0, run.stderr.toString());
  assert.deepEqual(s.calls()[0].argv, ["find-generic-password", "-s", "nova-release-key-2", "-a", ITEM.account]);
  assert.match(s.calls()[1].stdin, /^add-generic-password -a nova -s nova-release-key-2 -w <seed> -j [0-9a-f]{64} -T ""\n$/);
  for (const bad of [["--item"], ["--item", "a b"], ["--item", "x\"; rm"], ["--other"], ["--item", "--replace"], ["--item", "-x"]]) {
    const r = caught(dir, () => main(bad, { tool: s.tool }));
    assert.equal(r.code, 1, bad.join(" "));
    assert.match(r.stderr.toString(), /^release-key: usage/);
  }
  assert.equal(s.calls().length, 3, "a usage error calls nothing");
});

test("release-key takes its key generator as an argument and reads no environment", { skip }, (t) => {
  const source = readFileSync(SCRIPT, "utf8");
  assert.equal(source.includes("process.env"), false, "no switch by environment variable");
  assert.equal(source.match(/generateKeyPairSync\(/g).length, 1, "one generator, the default");
  const dir = world(t);
  const s = standIn(dir);
  const run = caught(dir, () => main([], { tool: s.tool }));
  assert.equal(run.code, 0, run.stderr.toString());
  const said = run.stdout.toString().split("\n")[0];
  assert.match(said, /^[0-9a-f]{64}$/);
  assert.equal(s.calls()[1].publicKey, said, "its own generator's seed is the printed key's other half");
});
