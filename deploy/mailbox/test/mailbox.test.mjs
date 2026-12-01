// The mailbox Worker in workerd (Miniflare), one fresh instance and persist dir per test. No network, no account.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createHash, createPrivateKey, createPublicKey, randomBytes, sign as edSign } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { setTimeout as sleep } from "node:timers/promises";
import { Miniflare } from "miniflare";

const ROOT_DIR = join(dirname(fileURLToPath(import.meta.url)), "..");
const SCRIPT = join(ROOT_DIR, "worker.js");
const COMPAT = readFileSync(join(ROOT_DIR, "wrangler.toml"), "utf8").match(/compatibility_date = "([\d-]+)"/)[1];
const NAME = "sequence-mailbox";
const BASE = "http://mailbox.test";
const PKCS8_ED25519 = Buffer.from("302e020100300506032b657004220420", "hex");

function key(n) {
  const priv = createPrivateKey({ key: Buffer.concat([PKCS8_ED25519, Buffer.alloc(32, n)]), format: "der", type: "pkcs8" });
  const pub = createPublicKey(priv).export({ format: "der", type: "spki" }).subarray(-32).toString("hex");
  return { pub, sign: (text) => edSign(null, Buffer.from(text, "utf8"), priv).toString("hex") };
}
const A = key(1); // the owner
const B = key(2); // a friend on A's list
const C = key(3); // another computer or person
const D = key(4); // a stranger

async function start(t, bindings = {}, dir, extra = {}) {
  const ownDir = !dir;
  dir ??= mkdtempSync(join(tmpdir(), "seq-mailbox-test-"));
  const mf = new Miniflare({
    name: NAME,
    modules: true,
    modulesRoot: ROOT_DIR,
    scriptPath: SCRIPT,
    compatibilityDate: COMPAT,
    durableObjects: {
      MAILBOX: { className: "Mailbox", useSQLite: true },
      ROOT: { className: "Root", useSQLite: true },
    },
    durableObjectsPersist: dir,
    bindings,
    // No request properties from the internet (Miniflare would fetch cf.json): the tests stay offline.
    cf: false,
    ...extra,
  });
  await mf.ready;
  let disposed = false;
  const box = {
    mf,
    dir,
    async stop() {
      if (!disposed) await mf.dispose();
      disposed = true;
    },
  };
  t.after(async () => {
    await box.stop();
    if (ownDir) rmSync(dir, { recursive: true, force: true });
  });
  return box;
}

async function call(mf, method, path, body) {
  const res = await mf.dispatchFetch(BASE + path, {
    method,
    headers: { "content-type": "application/json" },
    body: body === undefined ? undefined : typeof body === "string" ? body : JSON.stringify(body),
  });
  const text = await res.text();
  let json = null;
  try {
    json = JSON.parse(text);
  } catch {}
  return { status: res.status, body: json };
}

function signedList(signer, { owner = signer.pub, ver = 1, keys = [], owners = [], by = signer, extra = {} } = {}) {
  const list = JSON.stringify({ v: 1, owner, ver, keys, owners, at: Date.now(), ...extra });
  return { list, sig: by.sign(`seq-mailbox/v1/allow\n${list}`) };
}

function putList(mf, signer, opts = {}) {
  return call(mf, "PUT", `/m/${opts.path ?? signer.pub}/allow`, signedList(signer, opts));
}

const hex = (n) => randomBytes(n).toString("hex");

function envelope(owner, from, { id = hex(16), at = Date.now(), data = Buffer.from("sealed " + hex(4)), by = from } = {}) {
  const sha = createHash("sha256").update(data).digest("hex");
  const sig = by.sign(`seq-mailbox/v1/drop\n${owner}\n${id}\n${at}\n${sha}`);
  return { from: from.pub, id, at, data: data.toString("base64"), sig };
}

function drop(mf, owner, from, opts = {}, override = {}) {
  return call(mf, "POST", `/m/${owner}/drop`, { ...envelope(owner, from, opts), ...override });
}

// A WebSocket client over dispatchFetch with a message queue.
async function connect(mf, owner) {
  const res = await mf.dispatchFetch(`${BASE}/m/${owner}/ws`, { headers: { Upgrade: "websocket" } });
  if (res.status !== 101) return { status: res.status, body: await res.json().catch(() => null) };
  const ws = res.webSocket;
  const queue = [];
  const waiters = [];
  let closeEvent = null;
  const closed = new Promise((resolve) =>
    ws.addEventListener("close", (e) => {
      closeEvent = e;
      while (waiters.length) waiters.shift()(null);
      resolve(e);
    }),
  );
  ws.addEventListener("message", (e) => {
    const m = JSON.parse(e.data);
    if (waiters.length) waiters.shift()(m);
    else queue.push(m);
  });
  ws.accept();
  return {
    status: 101,
    ws,
    closed,
    get isClosed() {
      return closeEvent !== null;
    },
    send: (m) => ws.send(typeof m === "string" ? m : JSON.stringify(m)),
    // The next message, or null after `ms` or once closed.
    next(ms = 3000) {
      if (queue.length) return Promise.resolve(queue.shift());
      if (closeEvent) return Promise.resolve(null);
      return new Promise((resolve) => {
        const w = (m) => {
          clearTimeout(timer);
          resolve(m);
        };
        const timer = setTimeout(() => {
          waiters.splice(waiters.indexOf(w), 1);
          resolve(null);
        }, ms);
        waiters.push(w);
      });
    },
    close: () => ws.close(1000, "done"),
  };
}

async function challenge(client) {
  const ch = await client.next();
  assert.equal(ch?.t, "challenge");
  assert.equal(ch.proto, "seq-mailbox/1");
  assert.match(ch.nonce, /^[0-9a-f]{32}$/);
  return ch.nonce;
}

const pickupSig = (signer, owner, nonce) => signer.sign(`seq-mailbox/v1/pickup\n${owner}\n${nonce}`);

// Connects and authenticates as the owner; returns the client after `ready`.
async function pickup(mf, owner = A) {
  const client = await connect(mf, owner.pub);
  assert.equal(client.status, 101);
  const nonce = await challenge(client);
  client.send({ t: "auth", sig: pickupSig(owner, owner.pub, nonce) });
  assert.deepEqual(await client.next(), { t: "ready" });
  return client;
}

// Reads mail messages until `n` items came (or nothing comes for `ms`); returns the items and the batch sizes.
async function takeMail(client, n, ms = 1500) {
  const items = [];
  const batches = [];
  while (items.length < n) {
    const m = await client.next(ms);
    if (!m) break;
    assert.equal(m.t, "mail");
    batches.push(m.items.length);
    items.push(...m.items);
  }
  return { items, batches };
}

async function expectAuthError(client) {
  assert.deepEqual(await client.next(), { t: "error", code: "auth" });
  await client.closed;
}

// --- routes ---

test("GET / answers the protocol", async (t) => {
  const { mf } = await start(t);
  assert.deepEqual(await call(mf, "GET", "/"), { status: 200, body: { proto: "seq-mailbox/1" } });
});

// --- drops ---

test("a drop by a listed key is kept and the owner picks it up", async (t) => {
  const { mf } = await start(t);
  assert.deepEqual(await putList(mf, A, { keys: [B.pub] }), { status: 200, body: { ver: 1 } });
  const env = envelope(A.pub, B, { data: Buffer.from([0, 1, 2, 250, 255]) });
  assert.deepEqual(await call(mf, "POST", `/m/${A.pub}/drop`, env), { status: 200, body: { kept: true } });
  const client = await pickup(mf);
  const { items } = await takeMail(client, 1);
  assert.deepEqual(items, [{ id: env.id, from: B.pub, at: env.at, data: env.data }]);
  client.close();
});

test("a drop for a key with no list is 404 no_mailbox", async (t) => {
  const { mf } = await start(t);
  assert.deepEqual(await drop(mf, A.pub, B), { status: 404, body: { error: "no_mailbox" } });
});

test("a malformed drop is 400 bad_request", async (t) => {
  const { mf } = await start(t);
  await putList(mf, A, { keys: [B.pub] });
  const bad = [
    "not json",
    { ...envelope(A.pub, B), id: "abc" },
    { ...envelope(A.pub, B), id: "A".repeat(32) },
    { ...envelope(A.pub, B), at: "1" },
    { ...envelope(A.pub, B), data: "not base64!" },
    { ...envelope(A.pub, B), data: "YWJj" + "=" },
    { ...envelope(A.pub, B), sig: "00" },
    { ...envelope(A.pub, B), from: B.pub.toUpperCase() },
    (({ data, ...rest }) => rest)(envelope(A.pub, B)),
  ];
  for (const body of bad) {
    assert.deepEqual(await call(mf, "POST", `/m/${A.pub}/drop`, body), { status: 400, body: { error: "bad_request" } });
  }
});

test("a drop by an unlisted key is 403 not_allowed", async (t) => {
  const { mf } = await start(t);
  await putList(mf, A, { keys: [B.pub] });
  assert.deepEqual(await drop(mf, A.pub, D), { status: 403, body: { error: "not_allowed" } });
});

test("a drop with a bad signature is 403 bad_sig", async (t) => {
  const { mf } = await start(t);
  await putList(mf, A, { keys: [B.pub] });
  assert.deepEqual(await drop(mf, A.pub, B, { by: D }), { status: 403, body: { error: "bad_sig" } });
  // Signed for another owner: the signature covers the owner, so it fails here.
  const other = envelope(C.pub, B);
  assert.deepEqual(await call(mf, "POST", `/m/${A.pub}/drop`, other), { status: 403, body: { error: "bad_sig" } });
});

test("a drop with at out of skew is 400 bad_time", async (t) => {
  const { mf } = await start(t, { AT_SKEW_MS: "60000" });
  await putList(mf, A, { keys: [B.pub] });
  assert.deepEqual(await drop(mf, A.pub, B, { at: Date.now() - 120_000 }), { status: 400, body: { error: "bad_time" } });
  assert.deepEqual(await drop(mf, A.pub, B, { at: Date.now() + 120_000 }), { status: 400, body: { error: "bad_time" } });
  assert.equal((await drop(mf, A.pub, B, { at: Date.now() - 30_000 })).status, 200);
});

test("a drop over MAX_ITEM_BYTES is 413 too_large", async (t) => {
  const { mf } = await start(t, { MAX_ITEM_BYTES: "64" });
  await putList(mf, A, { keys: [B.pub] });
  assert.deepEqual(await drop(mf, A.pub, B, { data: Buffer.alloc(65, 7) }), { status: 413, body: { error: "too_large" } });
  assert.equal((await drop(mf, A.pub, B, { data: Buffer.alloc(64, 7) })).status, 200);
});

// --- pickup ---

test("pickup without a list is 404 and without the upgrade is 426", async (t) => {
  const { mf } = await start(t);
  assert.deepEqual(await connect(mf, A.pub), { status: 404, body: { error: "no_mailbox" } });
  await putList(mf, A);
  assert.equal((await call(mf, "GET", `/m/${A.pub}/ws`)).status, 426);
});

test("pickup refuses a signature over an earlier connection's nonce", async (t) => {
  const { mf } = await start(t);
  await putList(mf, A);
  const first = await connect(mf, A.pub);
  const oldNonce = await challenge(first);
  first.close();
  const second = await connect(mf, A.pub);
  const nonce = await challenge(second);
  assert.notEqual(nonce, oldNonce);
  second.send({ t: "auth", sig: pickupSig(A, A.pub, oldNonce) });
  await expectAuthError(second);
});

test("pickup refuses a stranger's signature", async (t) => {
  const { mf } = await start(t);
  await putList(mf, A);
  const client = await connect(mf, A.pub);
  const nonce = await challenge(client);
  client.send({ t: "auth", sig: pickupSig(D, A.pub, nonce) });
  await expectAuthError(client);
});

test("a second auth on one nonce fails", async (t) => {
  const { mf } = await start(t);
  await putList(mf, A);
  const client = await connect(mf, A.pub);
  const nonce = await challenge(client);
  const sig = pickupSig(A, A.pub, nonce);
  client.send({ t: "auth", sig });
  assert.deepEqual(await client.next(), { t: "ready" });
  client.send({ t: "auth", sig });
  await expectAuthError(client);
});

test("any message before auth fails", async (t) => {
  const { mf } = await start(t);
  await putList(mf, A);
  const client = await connect(mf, A.pub);
  await challenge(client);
  client.send({ t: "ack", ids: [] });
  await expectAuthError(client);
});

test("an authed owner gets a new drop pushed live", async (t) => {
  const { mf } = await start(t);
  await putList(mf, A, { keys: [B.pub] });
  const client = await pickup(mf);
  assert.equal(await client.next(300), null);
  const env = envelope(A.pub, B);
  assert.equal((await call(mf, "POST", `/m/${A.pub}/drop`, env)).status, 200);
  assert.deepEqual(await client.next(), { t: "mail", items: [{ id: env.id, from: B.pub, at: env.at, data: env.data }] });
  client.close();
});

test("an unauthed connection gets no push", async (t) => {
  const { mf } = await start(t);
  await putList(mf, A, { keys: [B.pub] });
  const client = await connect(mf, A.pub);
  await challenge(client);
  await drop(mf, A.pub, B);
  assert.equal(await client.next(500), null);
  client.close();
});

// Miniflare can force hibernation: unsafeEvictDurableObject with webSockets "hibernate" drops the object from memory
// and keeps the socket, so this fails if the authed state lived only in memory.
test("the socket stays usable after the object hibernates", async (t) => {
  const { mf } = await start(t);
  await putList(mf, A, { keys: [B.pub] });
  const client = await pickup(mf);
  await mf.unsafeEvictDurableObject(NAME, "Mailbox", { name: A.pub, webSockets: "hibernate" });
  client.send({ t: "ping" });
  assert.deepEqual(await client.next(), { t: "pong" });
  const env = envelope(A.pub, B);
  assert.equal((await call(mf, "POST", `/m/${A.pub}/drop`, env)).status, 200);
  const mail = await client.next();
  assert.deepEqual(mail?.items?.map((i) => i.id), [env.id]);
  await mf.unsafeEvictDurableObject(NAME, "Mailbox", { name: A.pub, webSockets: "hibernate" });
  client.send({ t: "ack", ids: [env.id] });
  await sleep(200);
  client.close();
  const again = await pickup(mf);
  assert.equal(await again.next(500), null);
  again.close();
});

test("ack deletes and mail not acked comes again on the next connection", async (t) => {
  const { mf } = await start(t);
  await putList(mf, A, { keys: [B.pub] });
  const one = envelope(A.pub, B);
  const two = envelope(A.pub, B);
  await call(mf, "POST", `/m/${A.pub}/drop`, one);
  await call(mf, "POST", `/m/${A.pub}/drop`, two);
  const first = await pickup(mf);
  assert.deepEqual((await takeMail(first, 2)).items.map((i) => i.id), [one.id, two.id]);
  first.send({ t: "ack", ids: [one.id] });
  await sleep(200);
  first.close();
  const second = await pickup(mf);
  assert.deepEqual((await takeMail(second, 2, 500)).items.map((i) => i.id), [two.id]);
  second.close();
});

test("a replayed drop of a taken id answers kept and is not delivered again", async (t) => {
  const { mf } = await start(t);
  await putList(mf, A, { keys: [B.pub] });
  const env = envelope(A.pub, B);
  await call(mf, "POST", `/m/${A.pub}/drop`, env);
  // A resend while it is still kept: answered kept, stored once.
  assert.deepEqual(await call(mf, "POST", `/m/${A.pub}/drop`, env), { status: 200, body: { kept: true } });
  const first = await pickup(mf);
  assert.deepEqual((await takeMail(first, 2, 500)).items.map((i) => i.id), [env.id]);
  first.send({ t: "ack", ids: [env.id] });
  await sleep(200);
  assert.deepEqual(await call(mf, "POST", `/m/${A.pub}/drop`, env), { status: 200, body: { kept: true } });
  assert.equal(await first.next(500), null);
  first.close();
  const second = await pickup(mf);
  assert.equal(await second.next(500), null);
  second.close();
});

test("the backlog comes oldest first in batches of at most 64 items or 768 KiB", async (t) => {
  const { mf } = await start(t);
  await putList(mf, A, { keys: [B.pub] });
  const ids = [];
  for (let i = 0; i < 70; i++) {
    const env = envelope(A.pub, B);
    ids.push(env.id);
    assert.equal((await call(mf, "POST", `/m/${A.pub}/drop`, env)).status, 200);
  }
  let client = await pickup(mf);
  let got = await takeMail(client, 70);
  assert.deepEqual(got.items.map((i) => i.id), ids);
  assert.deepEqual(got.batches, [64, 6]);
  client.send({ t: "ack", ids });
  await sleep(200);
  client.close();
  // Two items of 400 KB (533 KB as base64) do not fit one 768 KiB message.
  const big = [envelope(A.pub, B, { data: randomBytes(400_000) }), envelope(A.pub, B, { data: randomBytes(400_000) })];
  for (const env of big) assert.equal((await call(mf, "POST", `/m/${A.pub}/drop`, env)).status, 200);
  client = await pickup(mf);
  got = await takeMail(client, 2);
  assert.deepEqual(got.items.map((i) => i.id), big.map((e) => e.id));
  assert.deepEqual(got.batches, [1, 1]);
  client.close();
});

// --- expiry ---

test("an item past TTL_MS is not delivered (deleted on the next request)", async (t) => {
  const { mf } = await start(t, { TTL_MS: "1500" });
  await putList(mf, A, { keys: [B.pub] });
  const old = envelope(A.pub, B);
  await call(mf, "POST", `/m/${A.pub}/drop`, old);
  await sleep(1700);
  const fresh = envelope(A.pub, B);
  await call(mf, "POST", `/m/${A.pub}/drop`, fresh);
  const client = await pickup(mf);
  assert.deepEqual((await takeMail(client, 2, 500)).items.map((i) => i.id), [fresh.id]);
  client.close();
});

test("the alarm deletes expired items without a request", async (t) => {
  // Storage inspection reads the object's SQLite without a fetch, so the lazy delete cannot run.
  const { mf } = await start(t, { TTL_MS: "1500" }, undefined, { unsafeInspectDurableObjects: true });
  await putList(mf, A, { keys: [B.pub] });
  await drop(mf, A.pub, B);
  const storage = await mf.unsafeGetDurableObjectStorage(NAME, "Mailbox", { name: A.pub });
  const count = async () => (await storage.exec("SELECT COUNT(*) AS n FROM items"))[0].n;
  assert.equal(await count(), 1);
  await sleep(2500);
  assert.equal(await count(), 0);
});

// --- caps ---

test("MAX_ITEMS gives 429 full", async (t) => {
  const { mf } = await start(t, { MAX_ITEMS: "2" });
  await putList(mf, A, { keys: [B.pub, C.pub] });
  assert.equal((await drop(mf, A.pub, B)).status, 200);
  assert.equal((await drop(mf, A.pub, C)).status, 200);
  assert.deepEqual(await drop(mf, A.pub, B), { status: 429, body: { error: "full" } });
});

test("MAX_BYTES gives 429 full", async (t) => {
  const { mf } = await start(t, { MAX_BYTES: "100" });
  await putList(mf, A, { keys: [B.pub, C.pub] });
  assert.equal((await drop(mf, A.pub, B, { data: Buffer.alloc(60) })).status, 200);
  assert.deepEqual(await drop(mf, A.pub, C, { data: Buffer.alloc(60) }), { status: 429, body: { error: "full" } });
  assert.equal((await drop(mf, A.pub, C, { data: Buffer.alloc(40) })).status, 200);
});

test("MAX_PER_SENDER gives 429 full", async (t) => {
  const { mf } = await start(t, { MAX_PER_SENDER: "2" });
  await putList(mf, A, { keys: [B.pub, C.pub] });
  assert.equal((await drop(mf, A.pub, B)).status, 200);
  assert.equal((await drop(mf, A.pub, B)).status, 200);
  assert.deepEqual(await drop(mf, A.pub, B), { status: 429, body: { error: "full" } });
  assert.equal((await drop(mf, A.pub, C)).status, 200);
});

test("DROPS_PER_MIN gives 429 slow_down", async (t) => {
  const { mf } = await start(t, { DROPS_PER_MIN: "3" });
  await putList(mf, A, { keys: [B.pub, C.pub] });
  for (let i = 0; i < 3; i++) assert.equal((await drop(mf, A.pub, B)).status, 200);
  assert.deepEqual(await drop(mf, A.pub, B), { status: 429, body: { error: "slow_down" } });
  assert.equal((await drop(mf, A.pub, C)).status, 200);
});

// --- the list ---

test("a stale ver is 409", async (t) => {
  const { mf } = await start(t);
  assert.deepEqual(await putList(mf, A, { ver: 5 }), { status: 200, body: { ver: 5 } });
  assert.deepEqual(await putList(mf, A, { ver: 5 }), { status: 409, body: { error: "stale" } });
  assert.deepEqual(await putList(mf, A, { ver: 4 }), { status: 409, body: { error: "stale" } });
  assert.deepEqual(await putList(mf, A, { ver: 6, keys: [B.pub] }), { status: 200, body: { ver: 6 } });
  assert.equal((await drop(mf, A.pub, B)).status, 200);
});

test("the first list claims the Worker; other keys need to be in the claimer's owners", async (t) => {
  const { mf } = await start(t);
  assert.equal((await putList(mf, A)).status, 200);
  assert.deepEqual(await putList(mf, C), { status: 403, body: { error: "not_owner" } });
  assert.equal((await putList(mf, A, { ver: 2, owners: [C.pub] })).status, 200);
  assert.deepEqual(await putList(mf, C), { status: 200, body: { ver: 1 } });
  assert.deepEqual(await putList(mf, D), { status: 403, body: { error: "not_owner" } });
  // Taking C out of owners stops C's next list.
  assert.equal((await putList(mf, A, { ver: 3, owners: [] })).status, 200);
  assert.deepEqual(await putList(mf, C, { ver: 2 }), { status: 403, body: { error: "not_owner" } });
});

test("with OWNER set another key cannot claim", async (t) => {
  const { mf } = await start(t, { OWNER: C.pub });
  assert.deepEqual(await putList(mf, A), { status: 403, body: { error: "not_owner" } });
  assert.equal((await putList(mf, C, { owners: [A.pub] })).status, 200);
  assert.equal((await putList(mf, A)).status, 200);
});

test("a list signed by a different key is 403 bad_sig", async (t) => {
  const { mf } = await start(t);
  assert.deepEqual(await putList(mf, A, { by: D }), { status: 403, body: { error: "bad_sig" } });
  // A list signed by D for D's own key, sent to A's path.
  assert.deepEqual(await putList(mf, D, { path: A.pub }), { status: 403, body: { error: "bad_sig" } });
  // Nothing was stored or claimed: A can still claim.
  assert.equal((await putList(mf, A)).status, 200);
});

test("a malformed list is 400 bad_request", async (t) => {
  const { mf } = await start(t);
  const bad = [
    "not json",
    { list: "{}" },
    signedList(A, { owner: C.pub }),
    signedList(A, { ver: -1 }),
    signedList(A, { keys: ["xyz"] }),
    signedList(A, { keys: Array.from({ length: 1025 }, (_, i) => i.toString(16).padStart(64, "0")) }),
    signedList(A, { owners: Array.from({ length: 257 }, (_, i) => i.toString(16).padStart(64, "0")) }),
    signedList(A, { extra: { v: 2 } }),
    { list: "not json", sig: A.sign("seq-mailbox/v1/allow\nnot json") },
  ];
  for (const body of bad) {
    assert.deepEqual(await call(mf, "PUT", `/m/${A.pub}/allow`, body), { status: 400, body: { error: "bad_request" } });
  }
  assert.equal((await putList(mf, A)).status, 200);
});

// --- lifetime ---

test("a stored envelope survives a Worker restart", async (t) => {
  const dir = mkdtempSync(join(tmpdir(), "seq-mailbox-test-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const first = await start(t, {}, dir);
  await putList(first.mf, A, { keys: [B.pub] });
  const env = envelope(A.pub, B);
  assert.equal((await call(first.mf, "POST", `/m/${A.pub}/drop`, env)).status, 200);
  await first.stop();
  const second = await start(t, {}, dir);
  const client = await pickup(second.mf);
  assert.deepEqual((await takeMail(client, 1)).items, [{ id: env.id, from: B.pub, at: env.at, data: env.data }]);
  client.close();
  // The claim survived too.
  assert.deepEqual(await putList(second.mf, D), { status: 403, body: { error: "not_owner" } });
});

test("ping gets pong", async (t) => {
  const { mf } = await start(t);
  await putList(mf, A);
  const client = await connect(mf, A.pub);
  await challenge(client);
  client.send({ t: "ping" });
  assert.deepEqual(await client.next(), { t: "pong" });
  client.send({ t: "auth", sig: "00".repeat(64) });
  await expectAuthError(client);
});

test("wipe removes the list and the mail", async (t) => {
  const { mf } = await start(t);
  await putList(mf, A, { keys: [B.pub] });
  await drop(mf, A.pub, B);
  const client = await pickup(mf);
  await takeMail(client, 1);
  client.send({ t: "wipe" });
  await client.closed;
  assert.deepEqual(await drop(mf, A.pub, B), { status: 404, body: { error: "no_mailbox" } });
  assert.equal((await connect(mf, A.pub)).status, 404);
  // A new list starts over, empty.
  assert.equal((await putList(mf, A, { keys: [B.pub] })).status, 200);
  const after = await pickup(mf);
  assert.equal(await after.next(500), null);
  after.close();
});
