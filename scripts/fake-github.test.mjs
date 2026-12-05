// The fake GitHub a real-app run links computers through (tests/fixtures/fake-bins/fake-github, verify-nova's
// `pair`): it answers the gist calls Nova makes, keeps one account's secret gist from another, and refuses a token it
// was not given. Python only, on 127.0.0.1, no real GitHub.
import test from "node:test";
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const FAKE = path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "tests", "fixtures", "fake-bins", "fake-github");
const PY = process.platform === "win32" ? "python" : "python3";

async function serve(t, args) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "fake-github-"));
  const portFile = path.join(dir, "port"), log = path.join(dir, "calls.log");
  const p = spawn(PY, [FAKE, ...args, "--port-file", portFile, "--log", log], { stdio: ["ignore", "pipe", "inherit"], windowsHide: true });
  t.after(() => { p.kill(); fs.rmSync(dir, { recursive: true, force: true }); });
  await new Promise((ok, no) => { p.stdout.once("data", ok); p.once("exit", (c) => no(new Error(`fake-github exited ${c}`))); });
  const base = `http://127.0.0.1:${fs.readFileSync(portFile, "utf8").trim()}`;
  const call = async (method, p, token, body) => {
    const headers = token ? { Authorization: `Bearer ${token}` } : {};
    const r = await fetch(base + p, { method, headers, body: body && JSON.stringify(body) });
    const text = await r.text();
    return { status: r.status, json: text ? JSON.parse(text) : null };
  };
  return { call, log, port: Number(base.split(":").pop()) };
}

test("one account's list lives in its own secret gist, which another account cannot read", async (t) => {
  const { call, log } = await serve(t, ["--user", "fake_ana=ana:Ana Ruiz", "--user", "fake_bo=bo"]);
  assert.deepEqual((await call("GET", "/user", "fake_ana")).json, { login: "ana", id: 7, name: "Ana Ruiz" });
  assert.equal((await call("GET", "/user", "fake_nobody")).status, 401, "a token it was not given is refused");
  assert.deepEqual((await call("GET", "/gists?per_page=100", "fake_ana")).json, [], "a new account has no gists");

  const made = await call("POST", "/gists", "fake_ana", { description: "list", public: false, files: { "sequence-devices.json": { content: "{}" } } });
  assert.equal(made.status, 201);
  const id = made.json.id;
  const listed = (await call("GET", "/gists?per_page=100", "fake_ana")).json;
  assert.deepEqual(listed.map((g) => [g.id, g.public, Object.keys(g.files)]), [[id, false, ["sequence-devices.json"]]]);
  assert.equal(listed[0].files["sequence-devices.json"].content, undefined, "the list leaves content out, as GitHub does");

  const patched = await call("PATCH", `/gists/${id}`, "fake_ana", { files: { "sequence-devices.json": { content: '{"devices":[]}' } } });
  assert.equal(patched.json.files["sequence-devices.json"].content, '{"devices":[]}');
  assert.equal((await call("GET", `/gists/${id}`, "fake_ana")).json.files["sequence-devices.json"].content, '{"devices":[]}');

  assert.equal((await call("GET", `/gists/${id}`, "fake_bo")).status, 404, "another account never reads a secret gist");
  assert.equal((await call("PATCH", `/gists/${id}`, "fake_bo", { files: {} })).status, 404);
  assert.deepEqual((await call("GET", "/gists?per_page=100", "fake_bo")).json, []);
  assert.deepEqual((await call("GET", "/users/ana/gists", "")).json, [], "a secret gist is not public");

  assert.equal((await call("DELETE", `/gists/${id}`, "fake_ana")).status, 204);
  assert.deepEqual((await call("GET", "/gists?per_page=100", "fake_ana")).json, []);
  const lines = fs.readFileSync(log, "utf8").trim().split("\n");
  assert.ok(lines.includes("POST /gists ana 201") && lines.includes("GET /user - 401"), lines.join("\n"));
});

test("as the run's proxy it logs and refuses every request for a host off this machine", async (t) => {
  const { log, port } = await serve(t, ["--user", "fake_ana=ana"]);
  const net = await import("node:net");
  const said = await new Promise((ok, no) => {
    const s = net.connect(port, "127.0.0.1", () => s.write("CONNECT relay.example.com:443 HTTP/1.1\r\nHost: relay.example.com:443\r\n\r\n"));
    let got = "";
    s.on("data", (d) => { got += d; if (got.includes("\r\n\r\n")) { s.destroy(); ok(got); } });
    s.on("error", no);
  });
  assert.match(said, /^HTTP\/1\.[01] 403/);
  const plain = await fetch(`http://127.0.0.1:${port}/user`, { headers: { Authorization: "Bearer fake_ana" } });
  assert.equal(plain.status, 200, "control: a call to this machine is answered");
  const lines = fs.readFileSync(log, "utf8").trim().split("\n");
  assert.ok(lines.includes("OUTSIDE CONNECT relay.example.com:443 - 403"), lines.join("\n"));
  assert.ok(lines.includes("GET /user ana 200"), lines.join("\n"));
});

test("a token that is not letters, digits and _ is refused before it listens", () => {
  const r = spawnSync(PY, [FAKE, "--user", "bad-token=ana"], { encoding: "utf8", windowsHide: true, timeout: 10000 });
  assert.notEqual(r.status, 0);
  assert.match(r.stderr, /token of letters, digits and _/);
});
