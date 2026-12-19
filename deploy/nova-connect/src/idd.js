// The account registry: `seq-idd` (crates/seq-idd) and the `seq-id` registry it serves (crates/seq-id), over D1.
// Same routes, same JSON, same status codes and the same refusal messages as the Rust server, which is what the
// app's client (crates/seq-shell/src/account.rs) codes against. A coordination service, never a data service: it
// keeps persons, hashed session tokens, hashed nonces and public machine keys; no private key, message or provider
// credential. Sign-in is GitHub's device flow (GITHUB_CLIENT_ID) or a Google ID token (GOOGLE_CLIENT_ID). Emailed
// codes need a mailer a Worker does not have, so those two calls say so.
//
// Two deliberate differences from the Rust server. D1 runs requests side by side where seq-idd takes turns on one
// sqlite connection, so every check of a signer's authority is repeated inside the write it allows. And a Google
// sign-in joins a person by Google's immutable subject, and by email only where Google owns the address (Gmail, or a
// Workspace domain named in `hd`): elsewhere a verified address can change hands.
import { keyFromHex, randomHex, sha256Hex, unhex, verify } from "./ed25519.js";
import { SCHEMA } from "./schema.js";

export const SESSION_MS = 30 * 24 * 3600 * 1000;
export const ATTEST_WINDOW_MS = 10 * 60 * 1000;
// v1 attestations (no server-issued nonce) stop counting at 2026-12-17 00:00 UTC, as in seq-id.
export const ATTEST_V1_UNTIL_MS = 1_797_465_600_000;
export const FIRST_CLAIM_MS = 10 * 60 * 1000;
const BODY_MAX = 64 * 1024;
// Provider sign-ins each client may start per window.
const PROVIDER_CALLS = 20;
const PROVIDER_WINDOW_MS = 60 * 1000;
const GOOGLE_JWKS = "https://www.googleapis.com/oauth2/v3/certs";
const GOOGLE_REFETCH_MS = 60 * 1000;
// How long Google's keys are kept: its Cache-Control max-age, between these bounds; the default when it sends none.
const GOOGLE_KEYS_MIN_MS = 60 * 1000;
const GOOGLE_KEYS_MAX_MS = 3600 * 1000;
const GOOGLE_KEYS_DEFAULT_MS = 300 * 1000;
const GOOGLE_DOMAINS = ["gmail.com", "googlemail.com"];
const PURPOSES = ["signin", "signin/google", "register", "bind", "admit", "relay", "revoke"];

class Refusal extends Error {
  constructor(status, message) {
    super(message);
    this.status = status;
  }
}
const no = (message, status = 400) => new Refusal(status, message);
const TAKEN =
  "This Nova Connect belongs to someone else. If it is yours, sign in with the account you used on your first computer.";

const defaultIo = { fetch: (...a) => fetch(...a), now: () => Date.now() };

function reply(status, body) {
  return new Response(status === 204 ? null : JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

// ---- request bodies: the shapes serde derives in crates/seq-idd/src/server.rs ----

const isStr = (v) => typeof v === "string";
const opt = (check) => (v) => v == null || check(v);
const isAtt = (v) =>
  v !== null &&
  typeof v === "object" &&
  isStr(v.key) &&
  isStr(v.name) &&
  Number.isSafeInteger(v.at) &&
  isStr(v.sig) &&
  opt(isStr)(v.nonce) &&
  opt((p) => PURPOSES.includes(p))(v.purpose);

function body(raw, shape) {
  let v;
  try {
    v = JSON.parse(raw);
  } catch {}
  if (v === null || typeof v !== "object" || Array.isArray(v) || !Object.entries(shape).every(([k, ok]) => ok(v[k]))) {
    throw no("the body is not the JSON the call takes");
  }
  return v;
}

const att = (a) => (a == null ? null : { ...a, nonce: a.nonce ?? null, purpose: a.purpose ?? null });

// ---- seq-id: attestations ----

function attestationMessage(personId, key, name, at, v2) {
  const head = v2 ? "seq-id/v2/machine\n" : "seq-id/v1/machine\n";
  const fields = [personId, key, name, String(at)];
  if (v2) fields.push(v2.purpose, v2.nonce);
  return new TextEncoder().encode(head + fields.join("\0"));
}

export const admissionDigest = (key, circle) => sha256Hex("seq-id/admit/v1", key, "\0", circle ?? "");
export const revocationDigest = (key) => sha256Hex("seq-id/revoke/v1", key);
const hash = (what) => sha256Hex("seq-id/v1/token\n", what);
const nonceHash = (owner, purpose, nonce) => hash(`nonce\n${owner}\0${purpose}\0${nonce}`);

const cleanEmail = (e) => e.trim().toLowerCase();
const validEmail = (e) =>
  new TextEncoder().encode(e).length <= 254 && e.split("@").length === 2 && !/\s/u.test(e);

function machineJson(r) {
  const m = {
    key: r.key,
    person_id: r.person_id,
    name: r.name,
    state: r.state,
    attested_at: r.attested_at,
    added_at: r.added_at,
  };
  if (r.circle != null) m.circle = r.circle;
  m.relay_hint = r.relay_hint ?? 0;
  return m;
}

const schemaReady = new WeakMap();

// The registry over one D1 database. Every entry point takes the session token, never a person id.
class Registry {
  constructor(db, now, openSignup = false) {
    this.db = db;
    this.now = now;
    this.openSignup = openSignup;
  }

  q(sql, ...args) {
    return this.db.prepare(sql).bind(...args);
  }

  person(id) {
    return this.q("SELECT id, email, created_at FROM persons WHERE id = ?", id).first();
  }

  machine(personId, key) {
    return this.q(
      "SELECT key, person_id, name, state, attested_at, added_at, circle, relay_hint FROM machines WHERE person_id = ? AND key = ?",
      personId,
      key,
    ).first();
  }

  async machines(personId) {
    const { results } = await this.q(
      "SELECT key, person_id, name, state, attested_at, added_at, circle, relay_hint FROM machines WHERE person_id = ? ORDER BY rowid",
      personId,
    ).all();
    return results;
  }

  async issueNonce(owner, purpose) {
    const nonce = randomHex(32);
    const at = this.now();
    const expiresAt = at + ATTEST_WINDOW_MS;
    await this.db.batch([
      this.q("DELETE FROM nonces WHERE expires_at < ?", at),
      this.q(
        "INSERT INTO nonces (owner, purpose, nonce_hash, expires_at) VALUES (?, ?, ?, ?)",
        owner,
        purpose,
        await nonceHash(owner, purpose, nonce),
        expiresAt,
      ),
    ]);
    return { nonce, expires_at: expiresAt };
  }

  // `check_attestation`: the key is a real key, the time is in the window, the signature checks, and a v2
  // attestation's nonce, issued for this purpose, is consumed exactly once.
  async checked(personId, a, purpose, at) {
    const name = a.name.trim();
    if (!name || [...name].length > 64 || name.includes("\0")) throw no("Give the computer a name of 1 to 64 characters.");
    const key = keyFromHex(a.key);
    if (!key) throw no("the machine key is not a key");
    if (Math.abs(a.at - at) > ATTEST_WINDOW_MS) throw no("the machine's attestation is too old; sign in again");
    const sig = unhex(a.sig);
    if (!sig || sig.length !== 64) throw no("the attestation signature is not a signature");
    if ((a.nonce === null) !== (a.purpose === null)) throw no("the attestation's nonce and purpose belong together");
    const v2 = a.nonce === null ? null : { nonce: a.nonce, purpose: a.purpose };
    if (!v2 && at >= ATTEST_V1_UNTIL_MS) throw no("the machine's attestation is too old; sign in again");
    if (!(await verify(key, attestationMessage(personId, a.key, name, a.at, v2), sig))) {
      throw no("the machine did not sign this attestation");
    }
    if (v2) {
      const taken =
        v2.purpose === purpose &&
        (
          await this.q(
            "DELETE FROM nonces WHERE owner = ? AND purpose = ? AND nonce_hash = ? AND expires_at >= ?",
            personId,
            purpose,
            await nonceHash(personId, purpose, v2.nonce),
            at,
          ).run()
        ).meta.changes === 1;
      if (!taken) throw no("the machine's attestation was already used; sign in again");
    }
    return { key: a.key, person_id: personId, name, state: "pending", attested_at: a.at, added_at: at };
  }

  // A provider proved `email`: find or make its person and open a session.
  async signedIn(email, a, purpose) {
    email = cleanEmail(email);
    if (!validEmail(email)) throw no("the sign-in did not prove an email");
    return this.openSession(await this.personFor(email), a, purpose);
  }

  // The first person to sign in owns this Worker: a new person is made only while there is none, unless OPEN_SIGNUP
  // is "1". The check is inside the insert, so two first sign-ins at once still make one owner.
  async personFor(email) {
    await this.q(
      `INSERT INTO persons (id, email, created_at) SELECT ?1, ?2, ?3
       WHERE ?4 = 1 OR NOT EXISTS (SELECT 1 FROM persons)
       ON CONFLICT (email) DO NOTHING`,
      `p-${randomHex(32).slice(0, 16)}`,
      email,
      this.now(),
      this.openSignup ? 1 : 0,
    ).run();
    const person = await this.q("SELECT id, email, created_at FROM persons WHERE email = ?", email).first();
    // The owner's own second computer lands here too when it signs in another way: say so, or it reads as a stranger's.
    if (!person) throw no(TAKEN, 403);
    return person;
  }

  // Google proved `c.sub` (and an email). A subject already linked keeps its person. Otherwise the email joins its
  // person only where Google owns the address, and only if that person has no other Google account linked; any other
  // address gets a person of its own, named for the subject, so a recycled address never opens someone else's account.
  async googleSignedIn(c, a) {
    const linked = () =>
      this.q("SELECT person_id FROM identities WHERE provider = 'google' AND subject = ?", c.sub).first();
    let row = await linked();
    if (!row) {
      const email = cleanEmail(c.email);
      const domain = email.slice(email.lastIndexOf("@") + 1);
      const owned =
        validEmail(email) && (GOOGLE_DOMAINS.includes(domain) || (isStr(c.hd) && c.hd.toLowerCase() === domain));
      const person = await this.personFor(owned ? email : `google:${c.sub}`);
      await this.q(
        `INSERT INTO identities (provider, subject, person_id) SELECT 'google', ?1, ?2
         WHERE NOT EXISTS (SELECT 1 FROM identities WHERE provider = 'google' AND person_id = ?2)
         ON CONFLICT (provider, subject) DO NOTHING`,
        c.sub,
        person.id,
      ).run();
      row = await linked();
      if (!row) throw no("this account already signs in with another Google account");
    }
    return this.openSession(await this.person(row.person_id), a, "signin/google");
  }

  // A session for `person`, bound to the machine when `a` is an attestation from one already active.
  async openSession(person, a, purpose) {
    let machine = null;
    if (a) {
      const m = await this.checked(person.id, a, purpose, this.now());
      if ((await this.machine(person.id, m.key))?.state === "active") machine = m.key;
    }
    const token = randomHex(32);
    await this.q(
      "INSERT INTO sessions (token_hash, person_id, machine, expires_at) VALUES (?, ?, ?, ?)",
      await hash(token),
      person.id,
      machine,
      this.now() + SESSION_MS,
    ).run();
    return { person, session: token };
  }

  // The person and session a token opens, or null: expired, unknown, or bound to a key no longer active.
  async session(token) {
    const s = await this.q("SELECT person_id, machine, expires_at FROM sessions WHERE token_hash = ?", await hash(token)).first();
    if (!s || this.now() > s.expires_at) return null;
    if (s.machine !== null && (await this.machine(s.person_id, s.machine))?.state !== "active") return null;
    const person = await this.person(s.person_id);
    return person ? { person, s } : null;
  }

  async need(token, why) {
    const open = await this.session(token);
    if (!open) throw no(why);
    return open;
  }

  async registerMachine(token, a) {
    const { person } = await this.need(token, "sign in before registering a computer");
    if (a.nonce === null) throw no("registration requires a fresh nonce");
    const m = await this.checked(person.id, a, "register", this.now());
    const stored = await this.machine(person.id, m.key);
    if (stored) {
      if (stored.state !== "pending") throw no("that computer is already registered");
      m.added_at = stored.added_at;
    }
    const written = await this.q(
      `INSERT INTO machines (person_id, key, name, state, attested_at, added_at) VALUES (?, ?, ?, ?, ?, ?)
       ON CONFLICT (person_id, key) DO UPDATE SET name = excluded.name, state = excluded.state,
         attested_at = excluded.attested_at, added_at = excluded.added_at
       WHERE machines.state = 'pending'`,
      m.person_id,
      m.key,
      m.name,
      m.state,
      m.attested_at,
      m.added_at,
    ).run();
    // Admitted or revoked since the read above: the write left it alone.
    if (written.meta.changes !== 1) throw no("that computer is already registered");
    return machineJson({ ...m, circle: null, relay_hint: 0 });
  }

  // Admit a pending machine: the proof is signed by the session's own active machine, or the machine is the
  // account's first and admits itself while nothing is active yet.
  async admitMachine(token, keyHex, circle, proof) {
    const { person, s } = await this.need(token, "sign in before admitting a computer");
    if (!keyFromHex(keyHex)) throw no("the machine key is not a key");
    if (proof.nonce === null || proof.name !== (await admissionDigest(keyHex, circle))) {
      throw no("the admission proof does not match this computer");
    }
    const signer = (await this.checked(person.id, proof, "admit", this.now())).key;
    const at = this.now();
    const bySigner = s.machine === signer;
    const trusted = async () => {
      if (bySigner) return (await this.machine(person.id, signer))?.state === "active";
      const machines = await this.machines(person.id);
      const first = machines.find((m) => at - m.attested_at <= FIRST_CLAIM_MS);
      return (
        s.machine === null &&
        signer === keyHex &&
        circle === null &&
        first?.key === keyHex &&
        machines.every((m) => m.state === "pending")
      );
    };
    const untrusted = "admit it from a computer this account already trusts";
    if (!(await trusted())) throw no(untrusted);
    const m = await this.machine(person.id, keyHex);
    if (!m) throw no("that computer has not registered");
    if (m.state !== "pending") throw no("that computer is not waiting");
    // The reads above choose the message; this write decides. It repeats the trust rule in SQL, so a signer revoked
    // or another computer admitted meanwhile cannot slip between the check and the change.
    const written = await (bySigner
      ? this.q(
          `UPDATE machines SET state = 'active', circle = COALESCE(?1, circle)
           WHERE person_id = ?2 AND key = ?3 AND state = 'pending'
             AND EXISTS (SELECT 1 FROM machines WHERE person_id = ?2 AND key = ?4 AND state = 'active')`,
          circle,
          person.id,
          keyHex,
          signer,
        )
      : this.q(
          `UPDATE machines SET state = 'active'
           WHERE person_id = ?1 AND key = ?2 AND state = 'pending'
             AND NOT EXISTS (SELECT 1 FROM machines WHERE person_id = ?1 AND state != 'pending')
             AND key = (SELECT key FROM machines WHERE person_id = ?1 AND ?3 - attested_at <= ?4 ORDER BY rowid LIMIT 1)`,
          person.id,
          keyHex,
          at,
          FIRST_CLAIM_MS,
        )
    ).run();
    if (written.meta.changes !== 1) {
      throw no((await trusted()) ? "that computer is not waiting" : untrusted);
    }
    return machineJson({ ...m, state: "active", circle: circle ?? m.circle });
  }

  async bindSession(token, a) {
    const { person } = await this.need(token, "sign in before binding a computer");
    const m = await this.checked(person.id, a, "bind", this.now());
    if ((await this.machine(person.id, m.key))?.state !== "active") throw no("that computer is not active on this account");
    await this.q("UPDATE sessions SET machine = ? WHERE token_hash = ?", m.key, await hash(token)).run();
    return m.key;
  }

  // The relay hint is an index into the relays both computers already trust; never a URL from the registry.
  async publishRelay(token, a) {
    const { person, s } = await this.need(token, "Sign in first");
    const hint = /^\+?[0-9]+$/.test(a.name) ? Number(a.name) : NaN;
    if (!(hint >= 0 && hint <= 7)) throw no("Invalid relay hint");
    if (a.nonce === null) throw no("Missing relay nonce");
    const signer = (await this.checked(person.id, a, "relay", this.now())).key;
    if (s.machine !== signer || (await this.machine(person.id, signer))?.state !== "active") {
      throw no("Computer is not active");
    }
    await this.q(
      "UPDATE machines SET relay_hint = ? WHERE person_id = ? AND key = ? AND state = 'active'",
      hint,
      person.id,
      signer,
    ).run();
  }

  // Remove one machine (a lost laptop): signed by the session's own active machine, never itself. Its sessions
  // die with it, in the same transaction.
  async revokeMachine(token, keyHex, proof) {
    const { person, s } = await this.need(token, "sign in before removing a computer");
    const trusts = "remove it from a computer this account already trusts";
    const bound = s.machine;
    if (bound === null) throw no(trusts);
    if (!proof) throw no("removal requires a signed challenge");
    if (proof.nonce === null || proof.name !== (await revocationDigest(keyHex))) {
      throw no("the removal proof does not match this computer");
    }
    const signer = (await this.checked(person.id, proof, "revoke", this.now())).key;
    if (signer !== bound || (await this.machine(person.id, bound))?.state !== "active") throw no(trusts);
    if (!keyFromHex(keyHex)) throw no("the machine key is not a key");
    if (keyHex === bound) throw no("a computer cannot remove itself");
    const [revoked] = await this.db.batch([
      this.q(
        `UPDATE machines SET state = 'revoked' WHERE person_id = ?1 AND key = ?2 AND state = 'active'
           AND EXISTS (SELECT 1 FROM machines WHERE person_id = ?1 AND key = ?3 AND state = 'active')`,
        person.id,
        keyHex,
        bound,
      ),
      this.q(
        `DELETE FROM sessions WHERE person_id = ?1 AND machine = ?2
           AND EXISTS (SELECT 1 FROM machines WHERE person_id = ?1 AND key = ?2 AND state = 'revoked')`,
        person.id,
        keyHex,
      ),
    ]);
    if (revoked.meta.changes !== 1) {
      // Two computers removing each other at once: the second finds its own signer gone and changes nothing.
      if ((await this.machine(person.id, bound))?.state !== "active") throw no(trusts);
      throw no("that computer is not active");
    }
  }

  async signOutEverywhere(token) {
    const { person } = await this.need(token, "sign in before signing out");
    await this.q("DELETE FROM sessions WHERE person_id = ?", person.id).run();
  }

  // One provider sign-in counted against its client: PROVIDER_CALLS a window.
  async turn(client) {
    const at = this.now();
    const row = await this.q(
      `INSERT INTO provider_calls (client, since, n) VALUES (?1, ?2, 1)
       ON CONFLICT (client) DO UPDATE SET
         n = CASE WHEN ?2 - since >= ?3 THEN 1 ELSE n + 1 END,
         since = CASE WHEN ?2 - since >= ?3 THEN ?2 ELSE since END
       RETURNING n`,
      client,
      at,
      PROVIDER_WINDOW_MS,
    ).first();
    if (row.n > PROVIDER_CALLS) throw no("too many sign-in requests from here; wait a minute and try again", 429);
  }
}

// ---- providers ----

async function providerJson(io, url, init, failed, deviceFlow = false) {
  let r, v;
  try {
    r = await io.fetch(url, { ...init, signal: AbortSignal.timeout(6000) });
    const text = r.ok || deviceFlow ? await r.text() : "";
    if (text.length > 65536) throw no(failed);
    v = JSON.parse(text);
  } catch {
    throw no(failed);
  }
  if (deviceFlow && v?.error === "device_flow_disabled") {
    throw no("Ask the server owner to enable Device Flow for the GitHub app.");
  }
  if (!r.ok) throw no(failed);
  return v;
}

// One call to GitHub, as crates/seq-idd/src/github.rs makes it.
function github(io, path, payload, bearer) {
  const headers = { accept: "application/json", "user-agent": "Nova-Connect" };
  if (bearer !== undefined) {
    if (!bearer || !/^[\x21-\x7e]+$/.test(bearer)) throw no("Invalid GitHub request");
    headers.authorization = `Bearer ${bearer}`;
    return providerJson(io, "https://api.github.com/user/emails", { headers }, "GitHub sign-in failed");
  }
  headers["content-type"] = "application/json";
  return providerJson(
    io,
    `https://github.com${path}`,
    { method: "POST", headers, body: JSON.stringify(payload) },
    "GitHub sign-in failed",
    true,
  );
}

const graphic = (s) => typeof s === "string" && s.length > 0 && /^[\x21-\x7e]+$/.test(s);
const seconds = (n) => Number.isSafeInteger(n) && n >= 1 && n <= 3600;

async function githubStart(io, client) {
  const v = await github(io, "/login/device/code", { client_id: client, scope: "user:email" });
  const uri = "https://github.com/login/device";
  if (v?.verification_uri !== uri || !graphic(v.device_code) || !graphic(v.user_code) || !seconds(v.expires_in) || !seconds(v.interval)) {
    throw no("Invalid GitHub device authorization");
  }
  return {
    verification_uri: uri,
    device_code: v.device_code,
    user_code: v.user_code,
    expires_in: v.expires_in,
    interval: v.interval,
  };
}

// Waiting: { interval }, or authorized: { token }.
async function githubPoll(io, client, code) {
  const v = await github(io, "/login/oauth/access_token", {
    client_id: client,
    device_code: code,
    grant_type: "urn:ietf:params:oauth:grant-type:device_code",
  });
  switch (v?.error) {
    case undefined:
    case null:
      if (!isStr(v?.access_token) || !v.access_token) throw no("Missing GitHub grant");
      return { token: v.access_token };
    case "authorization_pending":
      return { interval: null };
    case "slow_down":
      if (!seconds(v.interval)) throw no("Invalid GitHub poll interval");
      return { interval: v.interval };
    case "expired_token":
      throw no("GitHub device code expired");
    default:
      throw no("GitHub authorization refused");
  }
}

async function githubEmail(io, token) {
  const rows = await github(io, "/user/emails", undefined, token);
  const row = Array.isArray(rows) ? rows.find((r) => r?.primary === true && r?.verified === true) : undefined;
  if (!isStr(row?.email)) throw no("GitHub did not verify a primary email");
  return row.email;
}

function b64url(s) {
  if (!/^[A-Za-z0-9_-]*$/.test(s) || s.length % 4 === 1) return null;
  const bin = atob(s.replace(/-/g, "+").replace(/_/g, "/") + "=".repeat((4 - (s.length % 4)) % 4));
  return Uint8Array.from(bin, (c) => c.charCodeAt(0));
}

function jwtPart(s) {
  const b = b64url(s);
  try {
    const v = b && JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(b));
    if (v && typeof v === "object" && !Array.isArray(v)) return v;
  } catch {}
  throw no("the sign-in is not a Google token");
}

// Google's key set, kept per isolate. Concurrent sign-ins share one download; keys count only while Cache-Control
// allows; a kid the set does not know triggers one refetch, at most once a minute.
async function googleKey(io, kid) {
  const cache = (io.googleCache ??= { keys: new Map(), fetchedAt: -Infinity, expiresAt: 0, loading: null });
  const now = io.now();
  if (now >= cache.expiresAt || (!cache.keys.has(kid) && now - cache.fetchedAt > GOOGLE_REFETCH_MS)) {
    cache.loading ??= loadGoogleKeys(io, cache).finally(() => (cache.loading = null));
  }
  if (cache.loading) await cache.loading;
  const k = cache.keys.get(kid);
  if (!k) throw no("Google did not sign this token");
  return k;
}

async function loadGoogleKeys(io, cache) {
  const at = io.now();
  cache.fetchedAt = at;
  // Until a download succeeds, no old key counts.
  cache.keys = new Map();
  cache.expiresAt = at + GOOGLE_KEYS_MIN_MS;
  let text;
  let maxAge;
  try {
    const r = await io.fetch(GOOGLE_JWKS, { signal: AbortSignal.timeout(10_000) });
    if (!r.ok) throw new Error(`HTTP ${r.status}`);
    text = await r.text();
    maxAge = /(?:^|,)\s*max-age=(\d+)/i.exec(r.headers.get("cache-control") ?? "")?.[1];
  } catch (e) {
    throw no(`Google's keys did not download: ${e.message}`);
  }
  let jwks;
  try {
    jwks = JSON.parse(text);
  } catch {}
  if (!Array.isArray(jwks?.keys) || !jwks.keys.every((k) => isStr(k?.kty) && isStr(k.n) && isStr(k.e) && opt(isStr)(k.kid))) {
    throw no("Google's keys were not the expected JSON");
  }
  cache.keys = new Map(
    jwks.keys.filter((k) => k.kty === "RSA" && isStr(k.kid) && b64url(k.n) && b64url(k.e)).map((k) => [k.kid, k]),
  );
  const keep = maxAge === undefined ? GOOGLE_KEYS_DEFAULT_MS : Number(maxAge) * 1000;
  cache.expiresAt = at + Math.min(GOOGLE_KEYS_MAX_MS, Math.max(GOOGLE_KEYS_MIN_MS, keep));
}

// What a Google ID token proves for this client id (crates/seq-idd/src/claims.rs): its subject, email and hd.
async function googleClaims(io, clientId, credential) {
  const parts = credential.split(".");
  if (parts.length !== 3) throw no("the sign-in is not a Google token");
  const h = jwtPart(parts[0]);
  if (!isStr(h.alg) || !isStr(h.kid)) throw no("the sign-in is not a Google token");
  if (h.alg !== "RS256") throw no("the sign-in is not signed the way Google signs");
  const jwk = await googleKey(io, h.kid);
  const sig = b64url(parts[2]);
  if (!sig) throw no("the sign-in signature is not a signature");
  const bits = b64url(jwk.n).length * 8;
  let ok = false;
  if (bits >= 2048 && bits <= 8192) {
    try {
      const key = await crypto.subtle.importKey(
        "jwk",
        { kty: "RSA", n: jwk.n, e: jwk.e, ext: true },
        { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" },
        false,
        ["verify"],
      );
      ok = await crypto.subtle.verify("RSASSA-PKCS1-v1_5", key, sig, new TextEncoder().encode(`${parts[0]}.${parts[1]}`));
    } catch {}
  }
  if (!ok) throw no("the sign-in signature does not check");
  const b = jwtPart(parts[1]);
  if (
    !isStr(b.iss) ||
    !isStr(b.aud) ||
    !isStr(b.sub) ||
    !b.sub ||
    !Number.isSafeInteger(b.exp) ||
    !isStr(b.email) ||
    !opt((x) => typeof x === "boolean")(b.email_verified) ||
    !opt(isStr)(b.hd)
  ) {
    throw no("the sign-in is not a Google token");
  }
  if (b.iss !== "accounts.google.com" && b.iss !== "https://accounts.google.com") throw no("the sign-in did not come from Google");
  if (b.aud !== clientId) throw no("the sign-in was not meant for this service");
  if (b.exp * 1000 <= io.now()) throw no("the sign-in has expired; sign in with Google again");
  if (!b.email || b.email_verified !== true) throw no("the sign-in did not prove an email");
  return { sub: b.sub, email: b.email, hd: b.hd ?? null };
}

// ---- the HTTP surface ----

async function readBody(req) {
  const tooBig = () => no("the request is not HTTP: body too big");
  if (Number(req.headers.get("content-length") || 0) > BODY_MAX) throw tooBig();
  const buf = new Uint8Array(await req.arrayBuffer());
  if (buf.length > BODY_MAX) throw tooBig();
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(buf);
  } catch {
    return "";
  }
}

function bearer(req) {
  const h = req.headers.get("authorization")?.trim();
  return h?.startsWith("Bearer ") ? h.slice(7) : null;
}

const setting = (v) => (typeof v === "string" && v.trim() ? v.trim() : null);

// The sign-ins this Worker's variables set up, for /health: the app offers only these. Never email (no mailer).
export const authMethods = (env) =>
  [
    ["github", env.GITHUB_CLIENT_ID],
    ["google", env.GOOGLE_CLIENT_ID],
  ]
    .filter(([, id]) => setting(id))
    .map(([name]) => name);

async function ensureSchema(db) {
  if (!schemaReady.has(db)) {
    const ready = db.batch(SCHEMA.map((s) => db.prepare(s)));
    schemaReady.set(db, ready);
    ready.catch(() => schemaReady.delete(db));
  }
  await schemaReady.get(db);
}

export async function handle(req, env, io = defaultIo) {
  try {
    const url = new URL(req.url);
    const call = `${req.method} ${url.pathname}${url.search}`;
    const raw = req.method === "GET" || req.method === "HEAD" ? "" : await readBody(req);
    await ensureSchema(env.DB);
    const reg = new Registry(env.DB, io.now, env.OPEN_SIGNUP === "1");
    const out = await route(call, raw, bearer(req), req.headers.get("cf-connecting-ip") ?? "unknown", reg, env, io);
    return reply(out === undefined ? 204 : 200, out);
  } catch (e) {
    if (e instanceof Refusal) return reply(e.status, { error: e.message });
    return reply(500, { error: "the call failed" });
  }
}

async function route(call, raw, auth, client, reg, env, io) {
  const token = () => {
    if (auth === null) throw no("sign in first", 401);
    return auth;
  };
  const githubId = setting(env.GITHUB_CLIENT_ID);
  const googleId = setting(env.GOOGLE_CLIENT_ID);
  const notSetUp = (name) => no(`${name} sign-in is not set up on this registry`);
  switch (call) {
    case "POST /v1/signin/github/device": {
      if (!githubId) throw notSetUp("GitHub");
      await reg.turn(client);
      return githubStart(io, githubId);
    }
    case "POST /v1/signin/github/poll": {
      if (!githubId) throw notSetUp("GitHub");
      const b = body(raw, { device_code: isStr });
      await reg.turn(client);
      const p = await githubPoll(io, githubId, b.device_code);
      if (!p.token) return { pending: true, interval: p.interval };
      return reg.signedIn(await githubEmail(io, p.token), null, "signin/google");
    }
    case "POST /v1/signin/google": {
      if (!googleId) throw notSetUp("Google");
      const b = body(raw, { credential: isStr, attestation: opt(isAtt) });
      await reg.turn(client);
      return reg.googleSignedIn(await googleClaims(io, googleId, b.credential), att(b.attestation));
    }
    case "GET /v1/signin/google/client": {
      if (!googleId) throw notSetUp("Google");
      return { client_id: googleId };
    }
    case "POST /v1/signin/code":
      body(raw, { email: isStr });
      throw notSetUp("Email");
    case "POST /v1/signin":
      body(raw, { email: isStr, code: isStr, attestation: opt(isAtt) });
      throw notSetUp("Email");
    case "POST /v1/nonce": {
      const b = body(raw, { email: opt(isStr), purpose: (p) => PURPOSES.includes(p) });
      let owner;
      if (auth !== null) {
        const open = await reg.session(auth);
        if (!open) throw no("sign in first", 401);
        owner = open.person.id;
      } else if (b.email != null) {
        // Anyone may ask for these, so each client gets PROVIDER_CALLS a window, like a provider sign-in.
        await reg.turn(`nonce:${client}`);
        const email = cleanEmail(b.email);
        const p = await reg.db.prepare("SELECT id FROM persons WHERE email = ?").bind(email).first();
        owner = p ? p.id : `nobody:${email}`;
      } else {
        throw no("give an email or sign in first");
      }
      return reg.issueNonce(owner, b.purpose);
    }
    case "GET /v1/session": {
      const open = await reg.session(token());
      if (!open) throw no("sign in first", 401);
      return { person: open.person, machine: open.s.machine, expires_at: open.s.expires_at };
    }
    case "POST /v1/session/bind": {
      const t = token();
      return { machine: await reg.bindSession(t, att(body(raw, { attestation: isAtt }).attestation)) };
    }
    case "GET /v1/machines": {
      const { person } = await reg.need(token(), "sign in before listing computers");
      return { machines: (await reg.machines(person.id)).map(machineJson) };
    }
    case "POST /v1/machines": {
      const t = token();
      return reg.registerMachine(t, att(body(raw, { attestation: isAtt }).attestation));
    }
    case "POST /v1/machines/relay": {
      const t = token();
      return void (await reg.publishRelay(t, att(body(raw, { attestation: isAtt }).attestation)));
    }
    case "POST /v1/machines/admit": {
      const b = body(raw, { attestation: isAtt, key: isStr, circle: opt(isStr) });
      return reg.admitMachine(token(), b.key, b.circle ?? null, att(b.attestation));
    }
    case "POST /v1/machines/revoke": {
      const b = body(raw, { key: isStr, attestation: opt(isAtt) });
      return void (await reg.revokeMachine(token(), b.key, att(b.attestation)));
    }
    case "POST /v1/signout":
      return void (await reg.signOutEverywhere(token()));
    default:
      throw no("no such call", 404);
  }
}
