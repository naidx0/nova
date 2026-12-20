// The registry against the seq-idd HTTP contract, on node:sqlite through a D1 fake and a scripted GitHub and Google.
// Expected bytes (attestation messages, digests, token hashes) are built here from the Rust definitions, not taken
// from src/, so a drift in either shows up.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createHash, generateKeyPairSync, sign as rsaSign } from "node:crypto";
import { readFileSync } from "node:fs";
import { handle, ATTEST_V1_UNTIL_MS, FIRST_CLAIM_MS } from "../src/idd.js";
import { SCHEMA } from "../src/schema.js";
import worker from "../src/index.js";
import { FakeD1, edKey } from "./fakes.mjs";

const sha = (...parts) => createHash("sha256").update(Buffer.concat(parts.map((p) => Buffer.from(p)))).digest("hex");
const GITHUB_ID = "Iv1.test-client";
const GOOGLE_ID = "test-client.apps.googleusercontent.com";

// One registry: a fresh database, a settable clock, and a scripted network that records what it was asked.
// `open` is OPEN_SIGNUP: a registry for a team, where more than one person may sign in.
function registry({ github = GITHUB_ID, google = GOOGLE_ID, open = false } = {}) {
  const db = new FakeD1();
  const env = { DB: db, GITHUB_CLIENT_ID: github, GOOGLE_CLIENT_ID: google };
  if (open) env.OPEN_SIGNUP = "1";
  const net = { calls: [], routes: {} };
  const io = {
    now: () => reg.clock,
    fetch: async (url, init = {}) => {
      net.calls.push({ url, init });
      const answer = net.routes[url];
      if (!answer) throw new Error(`unscripted ${url}`);
      const [status, body, headers] = typeof answer === "function" ? answer(init) : answer;
      return new Response(typeof body === "string" ? body : JSON.stringify(body), { status, headers });
    },
  };
  const reg = {
    db,
    env,
    net,
    io,
    clock: Date.UTC(2026, 11, 1),
    async call(method, path, { token, body, ip = "203.0.113.7", raw } = {}) {
      const headers = { "cf-connecting-ip": ip };
      if (token) headers.authorization = `Bearer ${token}`;
      const init = { method, headers };
      if (raw !== undefined) init.body = raw;
      else if (body !== undefined) init.body = JSON.stringify(body);
      const res = await handle(new Request(`https://connect.test${path}`, init), env, io);
      assert.equal(res.headers.get("content-type"), "application/json");
      const text = await res.text();
      return { status: res.status, body: text ? JSON.parse(text) : null };
    },
  };
  return reg;
}

// GitHub answers a device flow that ends signed in as `email`.
function scriptGitHub(reg, email, { pending = 0 } = {}) {
  let polls = 0;
  reg.net.routes["https://github.com/login/device/code"] = [
    200,
    { device_code: "dev-123", user_code: "ABCD-1234", verification_uri: "https://github.com/login/device", expires_in: 900, interval: 5 },
  ];
  reg.net.routes["https://github.com/login/oauth/access_token"] = () =>
    polls++ < pending ? [200, { error: "authorization_pending" }] : [200, { access_token: "gho_test", token_type: "bearer" }];
  reg.net.routes["https://api.github.com/user/emails"] = [
    200,
    [
      { email: "old@example.com", primary: false, verified: true },
      { email, primary: true, verified: true },
    ],
  ];
}

async function githubSignIn(reg, email = "Rae@Example.com") {
  scriptGitHub(reg, email);
  assert.equal((await reg.call("POST", "/v1/signin/github/device", { body: {} })).status, 200);
  const r = await reg.call("POST", "/v1/signin/github/poll", { body: { device_code: "dev-123" } });
  assert.equal(r.status, 200, JSON.stringify(r.body));
  return r.body;
}

// A v2 attestation, signed the way crates/seq-id builds the message.
function attestation(key, personId, { name = "Laptop", purpose, nonce, at }) {
  const head = nonce ? "seq-id/v2/machine\n" : "seq-id/v1/machine\n";
  const fields = [personId, key.pub, name.trim(), String(at)];
  if (nonce) fields.push(purpose, nonce);
  const a = { key: key.pub, name, at, sig: key.sign(head + fields.join("\0")) };
  if (nonce) Object.assign(a, { nonce, purpose });
  return a;
}

async function attest(reg, token, key, personId, purpose, name = "Laptop") {
  const n = await reg.call("POST", "/v1/nonce", { token, body: { purpose } });
  assert.equal(n.status, 200, JSON.stringify(n.body));
  return attestation(key, personId, { name, purpose, nonce: n.body.nonce, at: reg.clock });
}

const admitName = (key, circle) => sha("seq-id/admit/v1", key, "\0", circle ?? "");
const revokeName = (key) => sha("seq-id/revoke/v1", key);

// Sign in, register `key` and admit it as the account's first computer, then bind the session to it.
async function firstComputer(reg, key, email) {
  const s = await githubSignIn(reg, email);
  const person = s.person.id;
  const reg1 = await reg.call("POST", "/v1/machines", { token: s.session, body: { attestation: await attest(reg, s.session, key, person, "register") } });
  assert.equal(reg1.status, 200, JSON.stringify(reg1.body));
  const proof = await attest(reg, s.session, key, person, "admit", admitName(key.pub, null));
  const admitted = await reg.call("POST", "/v1/machines/admit", { token: s.session, body: { key: key.pub, attestation: proof } });
  assert.equal(admitted.status, 200, JSON.stringify(admitted.body));
  const bound = await reg.call("POST", "/v1/session/bind", { token: s.session, body: { attestation: await attest(reg, s.session, key, person, "bind") } });
  assert.deepEqual(bound, { status: 200, body: { machine: key.pub } });
  return { token: s.session, person };
}

test("migrations/0001_init.sql holds exactly the statements the Worker runs", () => {
  const file = readFileSync(new URL("../migrations/0001_init.sql", import.meta.url), "utf8");
  const statements = file
    .split("\n")
    .filter((l) => !l.startsWith("--"))
    .join("\n")
    .split(";")
    .map((s) => s.trim())
    .filter(Boolean);
  assert.deepEqual(statements, SCHEMA);
});

test("the Worker answers /health, routes /v1 to the registry and upgrades to the relay", async () => {
  const db = new FakeD1();
  const upgraded = [];
  const env = {
    DB: db,
    RELAY_ROOM: { idFromName: (n) => n, get: (id) => ({ fetch: async () => (upgraded.push(id), new Response("relay")) }) },
  };
  const health = await worker.fetch(new Request("https://connect.test/health"), env);
  assert.deepEqual(await health.json(), { ok: true, service: "nova-connect", auth: [] });
  const v1 = await worker.fetch(new Request("https://connect.test/v1/session"), env);
  assert.deepEqual([v1.status, await v1.json()], [401, { error: "sign in first" }]);
  assert.equal((await worker.fetch(new Request("https://connect.test/nope"), env)).status, 404);
  const ws = await worker.fetch(new Request("https://connect.test/", { headers: { upgrade: "websocket" } }), env);
  assert.equal(await ws.text(), "relay");
  assert.deepEqual(upgraded, ["relay"], "every socket goes to the one relay object");
});

test("GitHub device flow: start answers what the app checks, poll waits, then signs in", async () => {
  const reg = registry();
  scriptGitHub(reg, "Rae@Example.com", { pending: 1 });
  const start = await reg.call("POST", "/v1/signin/github/device", { body: {} });
  assert.deepEqual(start, {
    status: 200,
    body: { verification_uri: "https://github.com/login/device", device_code: "dev-123", user_code: "ABCD-1234", expires_in: 900, interval: 5 },
  });
  const asked = JSON.parse(reg.net.calls[0].init.body);
  assert.deepEqual(asked, { client_id: GITHUB_ID, scope: "user:email" });
  const waiting = await reg.call("POST", "/v1/signin/github/poll", { body: { device_code: "dev-123" } });
  assert.deepEqual(waiting, { status: 200, body: { pending: true, interval: null } });
  const done = await reg.call("POST", "/v1/signin/github/poll", { body: { device_code: "dev-123" } });
  assert.equal(done.status, 200);
  assert.deepEqual(Object.keys(done.body), ["person", "session"]);
  assert.deepEqual(Object.keys(done.body.person), ["id", "email", "created_at"]);
  assert.equal(done.body.person.email, "rae@example.com");
  assert.match(done.body.person.id, /^p-[0-9a-f]{16}$/);
  assert.match(done.body.session, /^[0-9a-f]{64}$/);
  const emails = reg.net.calls.at(-1);
  assert.equal(emails.init.headers.authorization, "Bearer gho_test");
  // A second sign-in is the same person.
  const again = await githubSignIn(reg, "rae@example.com");
  assert.equal(again.person.id, done.body.person.id);
});

// The owner's own second computer is refused too when it signs in another way (another GitHub account, or a Google
// one whose email differs): the refusal says so, or the owner reads it as a stranger's Worker and deploys again.
const TAKEN = "This Nova Connect belongs to someone else. If it is yours, sign in with the account you used on your first computer.";

test("the first person to sign in owns the Worker; anyone else is refused", async () => {
  const reg = registry();
  const owner = await githubSignIn(reg, "rae@example.com");
  const again = await githubSignIn(reg, "Rae@Example.com");
  assert.equal(again.person.id, owner.person.id, "the owner signs in again");
  scriptGitHub(reg, "bo@example.com");
  const other = await reg.call("POST", "/v1/signin/github/poll", { body: { device_code: "dev-123" } });
  assert.deepEqual(other, { status: 403, body: { error: TAKEN } });
  const token = scriptGoogle(reg);
  const google = await reg.call("POST", "/v1/signin/google", { body: { credential: token(googleClaims(reg, { email: "bo@gmail.com" })) } });
  assert.deepEqual(google, { status: 403, body: { error: TAKEN } });
  assert.deepEqual(reg.db.rows("SELECT email FROM persons").map((r) => r.email), ["rae@example.com"]);
  assert.equal(reg.db.rows("SELECT * FROM identities").length, 0, "a refused Google account is not linked");
});

test("OPEN_SIGNUP=1 lets more than one person sign in", async () => {
  const reg = registry({ open: true });
  const rae = await githubSignIn(reg, "rae@example.com");
  const bo = await githubSignIn(reg, "bo@example.com");
  assert.notEqual(bo.person.id, rae.person.id);
  reg.env.OPEN_SIGNUP = "yes";
  scriptGitHub(reg, "cy@example.com");
  const closed = await reg.call("POST", "/v1/signin/github/poll", { body: { device_code: "dev-123" } });
  assert.equal(closed.status, 403, "only \"1\" opens sign-up");
});

test("two first sign-ins at once make one owner", async () => {
  const reg = registry();
  reg.db.before(/INSERT INTO persons/, (db) =>
    db.prepare("INSERT INTO persons (id, email, created_at) VALUES ('p-0000000000000001', 'bo@example.com', 0)").run(),
  );
  scriptGitHub(reg, "rae@example.com");
  const late = await reg.call("POST", "/v1/signin/github/poll", { body: { device_code: "dev-123" } });
  assert.deepEqual(late, { status: 403, body: { error: TAKEN } });
  assert.deepEqual(reg.db.rows("SELECT email FROM persons").map((r) => r.email), ["bo@example.com"]);
});

test("session tokens are stored only as their hash and open GET /v1/session", async () => {
  const reg = registry();
  const s = await githubSignIn(reg);
  const rows = reg.db.rows("SELECT token_hash FROM sessions");
  assert.deepEqual(rows.map((r) => r.token_hash), [sha("seq-id/v1/token\n", s.session)]);
  assert.ok(!JSON.stringify(reg.db.rows("SELECT * FROM sessions")).includes(s.session));
  const me = await reg.call("GET", "/v1/session", { token: s.session });
  assert.deepEqual(me, { status: 200, body: { person: s.person, machine: null, expires_at: reg.clock + 30 * 24 * 3600 * 1000 } });
  assert.equal((await reg.call("GET", "/v1/session", { token: "00".repeat(32) })).status, 401);
  reg.clock += 30 * 24 * 3600 * 1000 + 1;
  assert.equal((await reg.call("GET", "/v1/session", { token: s.session })).status, 401, "an expired session is none");
});

for (const [route, path, body, generic] of [
  ["device", "/login/device/code", {}, "Invalid GitHub device authorization"],
  ["poll", "/login/oauth/access_token", { device_code: "d" }, "GitHub authorization refused"],
]) {
  for (const status of [200, 400]) {
    test(`GitHub Device Flow disabled at ${route} (HTTP ${status}) gives a safe fix and allows retry`, async () => {
      const reg = registry();
      const call = (error) => {
        reg.net.routes[`https://github.com${path}`] = [status, { error, error_description: "private details" }];
        return reg.call("POST", `/v1/signin/github/${route}`, { body });
      };
      assert.deepEqual(await call("other"), {
        status: 400,
        body: { error: status === 200 ? generic : "GitHub sign-in failed" },
      });
      assert.deepEqual(await call("device_flow_disabled"), {
        status: 400,
        body: { error: "Ask the server owner to enable Device Flow for the GitHub app." },
      });
      assert.ok((await githubSignIn(reg)).session);
    });
  }
}

test("GitHub refusals and odd answers become the registry's messages", async () => {
  const cases = [
    [[200, { error: "slow_down", interval: 10 }], 200, { pending: true, interval: 10 }],
    [[200, { error: "slow_down" }], 400, { error: "Invalid GitHub poll interval" }],
    [[200, { error: "expired_token" }], 400, { error: "GitHub device code expired" }],
    [[200, { error: "access_denied" }], 400, { error: "GitHub authorization refused" }],
    [[200, {}], 400, { error: "Missing GitHub grant" }],
    [[502, "bad gateway"], 400, { error: "GitHub sign-in failed" }],
  ];
  for (const [answer, status, body] of cases) {
    const reg = registry();
    reg.net.routes["https://github.com/login/oauth/access_token"] = answer;
    assert.deepEqual(await reg.call("POST", "/v1/signin/github/poll", { body: { device_code: "d" } }), { status, body });
  }
  const reg = registry();
  reg.net.routes["https://github.com/login/device/code"] = [200, { device_code: "d", user_code: "u", verification_uri: "https://evil.test/", expires_in: 900, interval: 5 }];
  assert.deepEqual((await reg.call("POST", "/v1/signin/github/device", { body: {} })).body, { error: "Invalid GitHub device authorization" });
  scriptGitHub(reg, "x@example.com");
  reg.net.routes["https://api.github.com/user/emails"] = [200, [{ email: "x@example.com", primary: true, verified: false }]];
  assert.deepEqual((await reg.call("POST", "/v1/signin/github/poll", { body: { device_code: "d" } })).body, {
    error: "GitHub did not verify a primary email",
  });
});

// The app offers only the sign-ins /health names: a fresh deploy names none, and email never (a Worker has no mailer).
test("/health names the sign-ins the Worker's variables set up", async () => {
  const auth = async (vars) =>
    (await (await worker.fetch(new Request("https://connect.test/health"), { DB: new FakeD1(), ...vars })).json()).auth;
  assert.deepEqual(await auth({}), []);
  assert.deepEqual(await auth({ GITHUB_CLIENT_ID: " " }), [], "a blank variable is not set up");
  assert.deepEqual(await auth({ GITHUB_CLIENT_ID: GITHUB_ID }), ["github"]);
  assert.deepEqual(await auth({ GOOGLE_CLIENT_ID: GOOGLE_ID }), ["google"]);
  assert.deepEqual(await auth({ GITHUB_CLIENT_ID: GITHUB_ID, GOOGLE_CLIENT_ID: GOOGLE_ID }), ["github", "google"]);
});

test("a provider that is not set up, and email codes, say so", async () => {
  const reg = registry({ github: "", google: " " });
  const not = (name) => ({ status: 400, body: { error: `${name} sign-in is not set up on this registry` } });
  assert.deepEqual(await reg.call("POST", "/v1/signin/github/device", { body: {} }), not("GitHub"));
  assert.deepEqual(await reg.call("POST", "/v1/signin/github/poll", { body: { device_code: "d" } }), not("GitHub"));
  assert.deepEqual(await reg.call("POST", "/v1/signin/google", { body: { credential: "x" } }), not("Google"));
  assert.deepEqual(await reg.call("GET", "/v1/signin/google/client"), not("Google"));
  assert.deepEqual(await reg.call("POST", "/v1/signin/code", { body: { email: "a@b.c" } }), not("Email"));
  assert.deepEqual(await reg.call("POST", "/v1/signin", { body: { email: "a@b.c", code: "123456" } }), not("Email"));
  assert.equal(reg.net.calls.length, 0);
});

test("each client may start 20 provider sign-ins a minute", async () => {
  const reg = registry();
  scriptGitHub(reg, "x@example.com");
  for (let i = 0; i < 20; i++) assert.equal((await reg.call("POST", "/v1/signin/github/device", { body: {} })).status, 200);
  assert.deepEqual(await reg.call("POST", "/v1/signin/github/device", { body: {} }), {
    status: 429,
    body: { error: "too many sign-in requests from here; wait a minute and try again" },
  });
  assert.equal((await reg.call("POST", "/v1/signin/github/device", { body: {}, ip: "198.51.100.1" })).status, 200, "another client");
  reg.clock += 60_000;
  assert.equal((await reg.call("POST", "/v1/signin/github/device", { body: {} })).status, 200, "a new window");
});

test("the first computer registers pending, admits itself, binds, and lists in the app's shape", async () => {
  const reg = registry();
  const A = edKey(1);
  const s = await githubSignIn(reg);
  const person = s.person.id;
  const registered = await reg.call("POST", "/v1/machines", { token: s.session, body: { attestation: await attest(reg, s.session, A, person, "register", " Laptop ") } });
  assert.deepEqual(registered, {
    status: 200,
    body: { key: A.pub, person_id: person, name: "Laptop", state: "pending", attested_at: reg.clock, added_at: reg.clock, relay_hint: 0 },
  });
  const proof = await attest(reg, s.session, A, person, "admit", admitName(A.pub, null));
  const admitted = await reg.call("POST", "/v1/machines/admit", { token: s.session, body: { key: A.pub, attestation: proof } });
  assert.equal(admitted.status, 200);
  assert.equal(admitted.body.state, "active");
  const bind = await attest(reg, s.session, A, person, "bind");
  assert.deepEqual(await reg.call("POST", "/v1/session/bind", { token: s.session, body: { attestation: bind } }), { status: 200, body: { machine: A.pub } });
  assert.equal((await reg.call("GET", "/v1/session", { token: s.session })).body.machine, A.pub);
  const list = await reg.call("GET", "/v1/machines", { token: s.session });
  assert.deepEqual(list, { status: 200, body: { machines: [{ ...registered.body, state: "active" }] } });
});

test("a nonce is used once, for its own purpose, by its own person, before it expires", async () => {
  const reg = registry();
  const A = edKey(1);
  const s = await githubSignIn(reg);
  const person = s.person.id;
  const a = await attest(reg, s.session, A, person, "register");
  assert.equal((await reg.call("POST", "/v1/machines", { token: s.session, body: { attestation: a } })).status, 200);
  const used = { status: 400, body: { error: "the machine's attestation was already used; sign in again" } };
  assert.deepEqual(await reg.call("POST", "/v1/machines", { token: s.session, body: { attestation: a } }), used);
  const wrongPurpose = await attest(reg, s.session, A, person, "bind");
  assert.deepEqual(
    await reg.call("POST", "/v1/machines", { token: s.session, body: { attestation: { ...wrongPurpose, purpose: "register", sig: attestation(A, person, { purpose: "register", nonce: wrongPurpose.nonce, at: reg.clock }).sig } } }),
    used,
  );
  const late = await attest(reg, s.session, A, person, "register");
  reg.clock += 10 * 60 * 1000 + 1;
  late.at = reg.clock;
  late.sig = attestation(A, person, { purpose: "register", nonce: late.nonce, at: late.at }).sig;
  assert.deepEqual(await reg.call("POST", "/v1/machines", { token: s.session, body: { attestation: late } }), used);
  // Left: the bind nonce (never used for its own purpose) and the late one; both stored only as hashes.
  const kept = reg.db.rows("SELECT nonce_hash FROM nonces").map((r) => r.nonce_hash);
  assert.deepEqual(kept.sort(), [wrongPurpose, late].map((x) => sha("seq-id/v1/token\n", `nonce\n${person}\0${x.purpose}\0${x.nonce}`)).sort());
});

test("attestations that do not check are refused with seq-id's messages", async () => {
  const reg = registry();
  const A = edKey(1);
  const s = await githubSignIn(reg);
  const person = s.person.id;
  const post = (attestation) => reg.call("POST", "/v1/machines", { token: s.session, body: { attestation } });
  const good = await attest(reg, s.session, A, person, "register");
  const cases = [
    [{ ...good, name: "  " }, "Give the computer a name of 1 to 64 characters."],
    [{ ...good, name: "x".repeat(65) }, "Give the computer a name of 1 to 64 characters."],
    [{ ...good, key: "01" + "00".repeat(31) }, "the machine key is not a key"],
    [{ ...good, key: A.pub.toUpperCase() }, "the machine key is not a key"],
    [{ ...good, at: reg.clock - 10 * 60 * 1000 - 1 }, "the machine's attestation is too old; sign in again"],
    [{ ...good, sig: "00" }, "the attestation signature is not a signature"],
    [{ ...good, purpose: undefined }, "the attestation's nonce and purpose belong together"],
    [{ ...good, name: "Desktop" }, "the machine did not sign this attestation"],
    [{ ...good, nonce: undefined, purpose: undefined }, "registration requires a fresh nonce"],
  ];
  for (const [a, error] of cases) assert.deepEqual(await post(a), { status: 400, body: { error } }, error);
  assert.deepEqual((await post(good)).status, 200, "the good one still checks after the refusals");
});

test("v1 attestations count for a session bind only until the cutoff", async () => {
  const reg = registry();
  const A = edKey(1);
  const { token, person } = await firstComputer(reg, A);
  const v1 = () => attestation(A, person, { at: reg.clock });
  assert.equal((await reg.call("POST", "/v1/session/bind", { token, body: { attestation: v1() } })).status, 200);
  reg.clock = ATTEST_V1_UNTIL_MS;
  const s = await githubSignIn(reg);
  assert.deepEqual(await reg.call("POST", "/v1/session/bind", { token: s.session, body: { attestation: v1() } }), {
    status: 400,
    body: { error: "the machine's attestation is too old; sign in again" },
  });
});

test("a second computer is admitted only from a trusted one, carrying the circle", async () => {
  const reg = registry();
  const A = edKey(1);
  const B = edKey(2);
  const a = await firstComputer(reg, A);
  const b = await githubSignIn(reg);
  assert.equal(b.person.id, a.person);
  await reg.call("POST", "/v1/machines", { token: b.session, body: { attestation: await attest(reg, b.session, B, a.person, "register", "Desktop") } });
  // B cannot admit itself: A is already active.
  const self = await attest(reg, b.session, B, a.person, "admit", admitName(B.pub, null));
  assert.deepEqual(await reg.call("POST", "/v1/machines/admit", { token: b.session, body: { key: B.pub, attestation: self } }), {
    status: 400,
    body: { error: "admit it from a computer this account already trusts" },
  });
  // A proof for another circle does not match.
  const circle = '[{"signed":"circle"}]';
  const wrong = await attest(reg, a.token, A, a.person, "admit", admitName(B.pub, null));
  assert.deepEqual(await reg.call("POST", "/v1/machines/admit", { token: a.token, body: { key: B.pub, circle, attestation: wrong } }), {
    status: 400,
    body: { error: "the admission proof does not match this computer" },
  });
  const proof = await attest(reg, a.token, A, a.person, "admit", admitName(B.pub, circle));
  const ok = await reg.call("POST", "/v1/machines/admit", { token: a.token, body: { key: B.pub, circle, attestation: proof } });
  assert.equal(ok.status, 200);
  assert.deepEqual(ok.body, { ...ok.body, key: B.pub, name: "Desktop", state: "active", circle, relay_hint: 0 });
  const again = await attest(reg, a.token, A, a.person, "admit", admitName(B.pub, circle));
  assert.deepEqual((await reg.call("POST", "/v1/machines/admit", { token: a.token, body: { key: B.pub, circle, attestation: again } })).body, {
    error: "that computer is not waiting",
  });
});

test("a lost first computer gives up its place after FIRST_CLAIM_MS", async () => {
  const reg = registry();
  const A = edKey(1);
  const B = edKey(2);
  const s = await githubSignIn(reg);
  const person = s.person.id;
  await reg.call("POST", "/v1/machines", { token: s.session, body: { attestation: await attest(reg, s.session, A, person, "register") } });
  reg.clock += FIRST_CLAIM_MS + 1;
  await reg.call("POST", "/v1/machines", { token: s.session, body: { attestation: await attest(reg, s.session, B, person, "register") } });
  const proof = await attest(reg, s.session, B, person, "admit", admitName(B.pub, null));
  assert.equal((await reg.call("POST", "/v1/machines/admit", { token: s.session, body: { key: B.pub, attestation: proof } })).body.state, "active");
});

test("revoking a computer needs another trusted one, kills its sessions, and never removes itself", async () => {
  const reg = registry();
  const A = edKey(1);
  const B = edKey(2);
  const a = await firstComputer(reg, A);
  const b = await githubSignIn(reg);
  await reg.call("POST", "/v1/machines", { token: b.session, body: { attestation: await attest(reg, b.session, B, a.person, "register") } });
  await reg.call("POST", "/v1/machines/admit", { token: a.token, body: { key: B.pub, attestation: await attest(reg, a.token, A, a.person, "admit", admitName(B.pub, null)) } });
  await reg.call("POST", "/v1/session/bind", { token: b.session, body: { attestation: await attest(reg, b.session, B, a.person, "bind") } });
  // An unbound session removes nothing.
  const loose = await githubSignIn(reg);
  assert.deepEqual((await reg.call("POST", "/v1/machines/revoke", { token: loose.session, body: { key: B.pub } })).body, {
    error: "remove it from a computer this account already trusts",
  });
  assert.deepEqual((await reg.call("POST", "/v1/machines/revoke", { token: a.token, body: { key: B.pub } })).body, {
    error: "removal requires a signed challenge",
  });
  const selfProof = await attest(reg, a.token, A, a.person, "revoke", revokeName(A.pub));
  assert.deepEqual((await reg.call("POST", "/v1/machines/revoke", { token: a.token, body: { key: A.pub, attestation: selfProof } })).body, {
    error: "a computer cannot remove itself",
  });
  const proof = await attest(reg, a.token, A, a.person, "revoke", revokeName(B.pub));
  assert.deepEqual(await reg.call("POST", "/v1/machines/revoke", { token: a.token, body: { key: B.pub, attestation: proof } }), { status: 204, body: null });
  assert.equal((await reg.call("GET", "/v1/session", { token: b.session })).status, 401, "the lost computer's session died with it");
  const list = (await reg.call("GET", "/v1/machines", { token: a.token })).body.machines;
  assert.deepEqual(list.map((m) => [m.key, m.state]), [[A.pub, "active"], [B.pub, "revoked"]]);
  const twice = await attest(reg, a.token, A, a.person, "revoke", revokeName(B.pub));
  assert.deepEqual((await reg.call("POST", "/v1/machines/revoke", { token: a.token, body: { key: B.pub, attestation: twice } })).body, {
    error: "that computer is not active",
  });
});

test("a relay hint is published by the bound computer, 0 to 7", async () => {
  const reg = registry();
  const A = edKey(1);
  const a = await firstComputer(reg, A);
  const bad = await attest(reg, a.token, A, a.person, "relay", "8");
  assert.deepEqual((await reg.call("POST", "/v1/machines/relay", { token: a.token, body: { attestation: bad } })).body, { error: "Invalid relay hint" });
  const ok = await attest(reg, a.token, A, a.person, "relay", "3");
  assert.deepEqual(await reg.call("POST", "/v1/machines/relay", { token: a.token, body: { attestation: ok } }), { status: 204, body: null });
  assert.equal((await reg.call("GET", "/v1/machines", { token: a.token })).body.machines[0].relay_hint, 3);
});

test("sign out everywhere ends every session; the computers stay trusted", async () => {
  const reg = registry();
  const a = await firstComputer(reg, edKey(1));
  const other = await githubSignIn(reg);
  assert.deepEqual(await reg.call("POST", "/v1/signout", { token: other.session }), { status: 204, body: null });
  assert.equal((await reg.call("GET", "/v1/session", { token: a.token })).status, 401);
  assert.deepEqual(reg.db.rows("SELECT state FROM machines").map((r) => r.state), ["active"]);
});

test("nonces without a session are owned by the email's person, or by nobody", async () => {
  const reg = registry();
  const s = await githubSignIn(reg);
  const n = await reg.call("POST", "/v1/nonce", { body: { email: " RAE@example.com", purpose: "signin/google" } });
  assert.equal(n.status, 200);
  assert.deepEqual(Object.keys(n.body), ["nonce", "expires_at"]);
  assert.equal(reg.db.rows("SELECT owner FROM nonces")[0].owner, s.person.id);
  await reg.call("POST", "/v1/nonce", { body: { email: "new@example.com", purpose: "signin" } });
  assert.deepEqual(reg.db.rows("SELECT owner FROM nonces ORDER BY owner").map((r) => r.owner), ["nobody:new@example.com", s.person.id]);
  assert.deepEqual(await reg.call("POST", "/v1/nonce", { body: { purpose: "signin" } }), { status: 400, body: { error: "give an email or sign in first" } });
  assert.deepEqual(await reg.call("POST", "/v1/nonce", { token: "ab", body: { purpose: "signin" } }), { status: 401, body: { error: "sign in first" } });
});

test("calls answer seq-idd's statuses: 401 without a token, 400 for a bad body or token, 404 otherwise", async () => {
  const reg = registry();
  const s = await githubSignIn(reg);
  assert.deepEqual(await reg.call("GET", "/v1/machines"), { status: 401, body: { error: "sign in first" } });
  assert.deepEqual(await reg.call("POST", "/v1/machines", { body: {} }), { status: 401, body: { error: "sign in first" } }, "the token is checked before the body");
  assert.deepEqual(await reg.call("GET", "/v1/machines", { token: "ab" }), { status: 400, body: { error: "sign in before listing computers" } });
  assert.deepEqual(await reg.call("POST", "/v1/machines", { token: s.session, raw: "{" }), { status: 400, body: { error: "the body is not the JSON the call takes" } });
  assert.deepEqual(await reg.call("POST", "/v1/machines/admit", { token: s.session, body: { key: "k" } }), { status: 400, body: { error: "the body is not the JSON the call takes" } });
  assert.deepEqual(await reg.call("POST", "/v1/nonce", { body: { purpose: "steal" } }), { status: 400, body: { error: "the body is not the JSON the call takes" } });
  assert.deepEqual(await reg.call("POST", "/v1/signout", { token: s.session, raw: "x".repeat(64 * 1024 + 1) }), {
    status: 400,
    body: { error: "the request is not HTTP: body too big" },
  });
  assert.deepEqual(await reg.call("DELETE", "/v1/machines", { token: s.session }), { status: 404, body: { error: "no such call" } });
  assert.deepEqual(await reg.call("GET", "/v1/machines?x=1", { token: s.session }), { status: 404, body: { error: "no such call" } });
  const auth = await handle(new Request("https://connect.test/v1/session", { headers: { authorization: `bearer ${s.session}` } }), reg.env, reg.io);
  assert.equal(auth.status, 401, "the scheme is matched as seq-idd matches it");
});

// Google: a test-only RSA key stands in for Google's, served as its JWKS.
function scriptGoogle(reg, { maxAge } = {}) {
  const { privateKey, publicKey } = generateKeyPairSync("rsa", { modulusLength: 2048 });
  const jwk = { ...publicKey.export({ format: "jwk" }), kid: "k1", alg: "RS256", use: "sig" };
  const headers = maxAge === undefined ? {} : { "cache-control": `public, max-age=${maxAge}, must-revalidate` };
  reg.net.routes["https://www.googleapis.com/oauth2/v3/certs"] = [200, { keys: [jwk] }, headers];
  const b64 = (v) => Buffer.from(JSON.stringify(v)).toString("base64url");
  return (claims, header = { alg: "RS256", kid: "k1", typ: "JWT" }) => {
    const head = `${b64(header)}.${b64(claims)}`;
    return `${head}.${rsaSign("sha256", Buffer.from(head), privateKey).toString("base64url")}`;
  };
}

test("Google: a token for this client proves its email; anything else is refused", async () => {
  const reg = registry();
  const token = scriptGoogle(reg);
  const claims = (over = {}) => ({
    iss: "https://accounts.google.com",
    aud: GOOGLE_ID,
    sub: "1000002",
    exp: Math.floor(reg.clock / 1000) + 600,
    email: "Ana@Gmail.com",
    email_verified: true,
    ...over,
  });
  assert.deepEqual(await reg.call("GET", "/v1/signin/google/client"), { status: 200, body: { client_id: GOOGLE_ID } });
  const ok = await reg.call("POST", "/v1/signin/google", { body: { credential: token(claims()) } });
  assert.equal(ok.status, 200);
  assert.equal(ok.body.person.email, "ana@gmail.com");
  const refused = [
    [token(claims({ aud: "someone-else" })), "the sign-in was not meant for this service"],
    [token(claims({ iss: "https://evil.test" })), "the sign-in did not come from Google"],
    [token(claims({ exp: Math.floor(reg.clock / 1000) })), "the sign-in has expired; sign in with Google again"],
    [token(claims({ email_verified: false })), "the sign-in did not prove an email"],
    [token(claims(), { alg: "HS256", kid: "k1" }), "the sign-in is not signed the way Google signs"],
    [token(claims(), { alg: "RS256", kid: "k2" }), "Google did not sign this token"],
    [token(claims()).replace(/\.[^.]+$/, ".AAAA"), "the sign-in signature does not check"],
    ["not.a.jwt", "the sign-in is not a Google token"],
  ];
  for (const [credential, error] of refused) {
    assert.deepEqual(await reg.call("POST", "/v1/signin/google", { body: { credential } }), { status: 400, body: { error } }, error);
  }
  const fetches = reg.net.calls.filter((c) => c.url.includes("googleapis")).length;
  assert.equal(fetches, 1, "an unknown kid refetches at most once a minute");
});

// ---- review regressions: authority is checked in the same write that acts on it ----

// Two computers on one account, each with a session bound to itself.
async function twoComputers(reg) {
  const A = edKey(1);
  const B = edKey(2);
  const a = await firstComputer(reg, A);
  const b = await githubSignIn(reg);
  await reg.call("POST", "/v1/machines", { token: b.session, body: { attestation: await attest(reg, b.session, B, a.person, "register") } });
  const admit = await attest(reg, a.token, A, a.person, "admit", admitName(B.pub, null));
  assert.equal((await reg.call("POST", "/v1/machines/admit", { token: a.token, body: { key: B.pub, attestation: admit } })).status, 200);
  await reg.call("POST", "/v1/session/bind", { token: b.session, body: { attestation: await attest(reg, b.session, B, a.person, "bind") } });
  return { A, B, person: a.person, a: a.token, b: b.session };
}

const states = (reg) => reg.db.rows("SELECT key, state FROM machines ORDER BY rowid").map((r) => r.state);

test("two computers revoking each other at once: one wins, and the account keeps an active computer", async () => {
  const reg = registry();
  const { A, B, person, a, b } = await twoComputers(reg);
  const aProof = await attest(reg, a, A, person, "revoke", revokeName(B.pub));
  const bProof = await attest(reg, b, B, person, "revoke", revokeName(A.pub));
  const results = await Promise.all([
    reg.call("POST", "/v1/machines/revoke", { token: a, body: { key: B.pub, attestation: aProof } }),
    reg.call("POST", "/v1/machines/revoke", { token: b, body: { key: A.pub, attestation: bProof } }),
  ]);
  assert.deepEqual(results.map((r) => r.status).sort(), [204, 400]);
  assert.deepEqual(states(reg).sort(), ["active", "revoked"]);
});

test("a revocation whose signer was revoked just before its write is refused", async () => {
  const reg = registry();
  const { A, B, person, a } = await twoComputers(reg);
  const proof = await attest(reg, a, A, person, "revoke", revokeName(B.pub));
  reg.db.before(/state = 'revoked'/, (db) => db.prepare("UPDATE machines SET state = 'revoked' WHERE key = ?").run(A.pub));
  const r = await reg.call("POST", "/v1/machines/revoke", { token: a, body: { key: B.pub, attestation: proof } });
  assert.deepEqual(r, { status: 400, body: { error: "remove it from a computer this account already trusts" } });
  assert.deepEqual(states(reg), ["revoked", "active"]);
});

test("an admission whose signer was revoked just before its write is refused", async () => {
  const reg = registry();
  const { A, B, person, a } = await twoComputers(reg);
  const C = edKey(3);
  const c = await githubSignIn(reg);
  await reg.call("POST", "/v1/machines", { token: c.session, body: { attestation: await attest(reg, c.session, C, person, "register") } });
  const proof = await attest(reg, a, A, person, "admit", admitName(C.pub, null));
  reg.db.before(/state = 'active'/, (db) => db.prepare("UPDATE machines SET state = 'revoked' WHERE key = ?").run(A.pub));
  const r = await reg.call("POST", "/v1/machines/admit", { token: a, body: { key: C.pub, attestation: proof } });
  assert.deepEqual(r, { status: 400, body: { error: "admit it from a computer this account already trusts" } });
  assert.deepEqual(states(reg), ["revoked", "active", "pending"]);
  void B;
});

test("a first computer cannot admit itself once another became active just before its write", async () => {
  const reg = registry();
  const X = edKey(1);
  const Y = edKey(2);
  const s = await githubSignIn(reg);
  const person = s.person.id;
  await reg.call("POST", "/v1/machines", { token: s.session, body: { attestation: await attest(reg, s.session, X, person, "register") } });
  await reg.call("POST", "/v1/machines", { token: s.session, body: { attestation: await attest(reg, s.session, Y, person, "register") } });
  const proof = await attest(reg, s.session, X, person, "admit", admitName(X.pub, null));
  reg.db.before(/state = 'active'/, (db) => db.prepare("UPDATE machines SET state = 'active' WHERE key = ?").run(Y.pub));
  const r = await reg.call("POST", "/v1/machines/admit", { token: s.session, body: { key: X.pub, attestation: proof } });
  assert.deepEqual(r, { status: 400, body: { error: "admit it from a computer this account already trusts" } });
  assert.deepEqual(states(reg), ["pending", "active"]);
});

test("registering cannot turn a computer admitted or revoked meanwhile back to pending", async () => {
  for (const meanwhile of ["active", "revoked"]) {
    const reg = registry();
    const X = edKey(1);
    const s = await githubSignIn(reg);
    const person = s.person.id;
    await reg.call("POST", "/v1/machines", { token: s.session, body: { attestation: await attest(reg, s.session, X, person, "register") } });
    const again = await attest(reg, s.session, X, person, "register");
    reg.db.before(/INSERT INTO machines/, (db) => db.prepare("UPDATE machines SET state = ? WHERE key = ?").run(meanwhile, X.pub));
    const r = await reg.call("POST", "/v1/machines", { token: s.session, body: { attestation: again } });
    assert.deepEqual(r, { status: 400, body: { error: "that computer is already registered" } }, meanwhile);
    assert.deepEqual(states(reg), [meanwhile]);
  }
});

// ---- review regressions: Google links by its immutable subject, and by email only where Google owns the address ----

function googleClaims(reg, over = {}) {
  return {
    iss: "https://accounts.google.com",
    aud: GOOGLE_ID,
    sub: "1000001",
    exp: Math.floor(reg.clock / 1000) + 600,
    email: "rae@example.com",
    email_verified: true,
    ...over,
  };
}

test("a verified Google email on a domain Google does not own never joins the account with that email", async () => {
  const reg = registry({ open: true });
  const token = scriptGoogle(reg);
  const owner = await githubSignIn(reg, "rae@example.com");
  const r = await reg.call("POST", "/v1/signin/google", { body: { credential: token(googleClaims(reg)) } });
  assert.equal(r.status, 200);
  assert.notEqual(r.body.person.id, owner.person.id);
  assert.equal(r.body.person.email, "google:1000001");
  const again = await reg.call("POST", "/v1/signin/google", { body: { credential: token(googleClaims(reg)) } });
  assert.equal(again.body.person.id, r.body.person.id, "the same Google account finds its own person again");
});

test("Gmail and a Workspace domain Google vouches for (hd) link by email, then by subject even after the email changes", async () => {
  const reg = registry({ open: true });
  const token = scriptGoogle(reg);
  const gmail = await githubSignIn(reg, "rae@gmail.com");
  const g = await reg.call("POST", "/v1/signin/google", { body: { credential: token(googleClaims(reg, { email: "Rae@Gmail.com" })) } });
  assert.equal(g.body.person.id, gmail.person.id);
  const renamed = await reg.call("POST", "/v1/signin/google", { body: { credential: token(googleClaims(reg, { email: "rae.new@gmail.com" })) } });
  assert.equal(renamed.body.person.id, gmail.person.id, "the subject decides once linked");
  const work = await githubSignIn(reg, "ana@corp.example");
  const w = await reg.call("POST", "/v1/signin/google", { body: { credential: token(googleClaims(reg, { sub: "2", email: "ana@corp.example", hd: "corp.example" })) } });
  assert.equal(w.body.person.id, work.person.id);
  const wrongHd = await reg.call("POST", "/v1/signin/google", { body: { credential: token(googleClaims(reg, { sub: "3", email: "bo@corp.example", hd: "other.example" })) } });
  assert.equal(wrongHd.body.person.email, "google:3");
});

test("a second Google account cannot take over an address already linked to another", async () => {
  const reg = registry();
  const token = scriptGoogle(reg);
  const first = await reg.call("POST", "/v1/signin/google", { body: { credential: token(googleClaims(reg, { email: "rae@gmail.com" })) } });
  assert.equal(first.status, 200);
  const other = await reg.call("POST", "/v1/signin/google", { body: { credential: token(googleClaims(reg, { sub: "9", email: "rae@gmail.com" })) } });
  assert.deepEqual(other, { status: 400, body: { error: "this account already signs in with another Google account" } });
  const noSub = await reg.call("POST", "/v1/signin/google", { body: { credential: token(googleClaims(reg, { sub: undefined })) } });
  assert.deepEqual(noSub.body, { error: "the sign-in is not a Google token" });
});

// ---- review regressions: Google's key cache ----

test("concurrent sign-ins on a cold key cache share one download and all succeed", async () => {
  const reg = registry({ open: true });
  const token = scriptGoogle(reg);
  const results = await Promise.all(
    [1, 2, 3].map((n) => reg.call("POST", "/v1/signin/google", { body: { credential: token(googleClaims(reg, { sub: String(n), email: `u${n}@gmail.com` })) } })),
  );
  assert.deepEqual(results.map((r) => r.status), [200, 200, 200]);
  assert.equal(reg.net.calls.filter((c) => c.url.includes("googleapis")).length, 1);
});

test("Google's keys are kept only as long as Cache-Control allows, at most an hour", async () => {
  const reg = registry();
  const token = scriptGoogle(reg, { maxAge: 120 });
  const ok = await reg.call("POST", "/v1/signin/google", { body: { credential: token(googleClaims(reg, { email: "a@gmail.com" })) } });
  assert.equal(ok.status, 200);
  reg.net.routes["https://www.googleapis.com/oauth2/v3/certs"] = [200, { keys: [] }];
  reg.clock += 119_000;
  assert.equal((await reg.call("POST", "/v1/signin/google", { body: { credential: token(googleClaims(reg, { email: "a@gmail.com" })) } })).status, 200, "still fresh");
  reg.clock += 2_000;
  assert.deepEqual((await reg.call("POST", "/v1/signin/google", { body: { credential: token(googleClaims(reg, { email: "a@gmail.com" })) } })).body, {
    error: "Google did not sign this token",
  }, "a retired key stops counting once its time is up");
  const long = registry();
  const t2 = scriptGoogle(long, { maxAge: 86_400 });
  await long.call("POST", "/v1/signin/google", { body: { credential: t2(googleClaims(long, { email: "a@gmail.com" })) } });
  long.clock += 3600_000 + 1;
  await long.call("POST", "/v1/signin/google", { body: { credential: t2(googleClaims(long, { email: "a@gmail.com" })) } });
  assert.equal(long.net.calls.filter((c) => c.url.includes("googleapis")).length, 2, "a day's max-age is clamped to an hour");
});

// ---- review regressions: nonces ----

test("nonce cleanup searches an index on expires_at", () => {
  const reg = registry();
  const db = reg.db;
  for (const s of SCHEMA) db.db.exec(s);
  const plan = db.rows("EXPLAIN QUERY PLAN DELETE FROM nonces WHERE expires_at < ?", 1).map((r) => r.detail).join("\n");
  assert.match(plan, /USING (COVERING )?INDEX nonces_expires/);
});

test("nonces without a session are limited per client; with a session they are not", async () => {
  const reg = registry();
  const s = await githubSignIn(reg);
  for (let i = 0; i < 20; i++) assert.equal((await reg.call("POST", "/v1/nonce", { body: { email: "x@example.com", purpose: "signin" } })).status, 200);
  assert.deepEqual(await reg.call("POST", "/v1/nonce", { body: { email: "x@example.com", purpose: "signin" } }), {
    status: 429,
    body: { error: "too many sign-in requests from here; wait a minute and try again" },
  });
  assert.equal((await reg.call("POST", "/v1/nonce", { token: s.session, body: { purpose: "register" } })).status, 200);
  reg.clock += 60_000;
  assert.equal((await reg.call("POST", "/v1/nonce", { body: { email: "x@example.com", purpose: "signin" } })).status, 200);
});
