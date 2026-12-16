// In-memory stand-ins for the Workers runtime pieces the code touches: D1 and a Durable Object's SQLite storage
// run real SQL on node:sqlite, so the schema and every query are exercised; sockets record what they were sent.
import { createPrivateKey, createPublicKey, sign } from "node:crypto";
import { DatabaseSync } from "node:sqlite";

function run(db, sql, args) {
  const st = db.prepare(sql);
  if (st.columns().length > 0) return { results: st.all(...args), meta: { changes: 0 } };
  const r = st.run(...args);
  return { results: [], meta: { changes: Number(r.changes) } };
}

class D1Statement {
  constructor(d1, sql, args = []) {
    this.d1 = d1;
    this.sql = sql;
    this.args = args;
  }
  bind(...args) {
    return new D1Statement(this.d1, this.sql, args);
  }
  exec() {
    this.d1.interleave([this]);
    return run(this.d1.db, this.sql, this.args);
  }
  async first() {
    return this.exec().results[0] ?? null;
  }
  async all() {
    return { success: true, ...this.exec() };
  }
  async run() {
    return { success: true, ...this.exec() };
  }
}

// D1's binding: prepare, bind, first, all, run, and batch as one transaction.
export class FakeD1 {
  constructor() {
    this.db = new DatabaseSync(":memory:");
    this.hooks = [];
  }
  prepare(sql) {
    return new D1Statement(this, sql);
  }
  // Run `fn` once, just before the first statement (or batch) whose SQL matches `pattern`: another request's
  // write landing between this request's reads and its write.
  before(pattern, fn) {
    this.hooks.push({ pattern, fn });
  }
  interleave(stmts) {
    const at = this.hooks.findIndex((h) => stmts.some((s) => h.pattern.test(s.sql)));
    if (at >= 0) this.hooks.splice(at, 1)[0].fn(this.db);
  }
  async batch(stmts) {
    this.interleave(stmts);
    this.db.exec("BEGIN");
    try {
      const out = stmts.map((s) => ({ success: true, ...run(this.db, s.sql, s.args) }));
      this.db.exec("COMMIT");
      return out;
    } catch (e) {
      this.db.exec("ROLLBACK");
      throw e;
    }
  }
  rows(sql, ...args) {
    return this.db.prepare(sql).all(...args);
  }
}

export class FakeSocket {
  constructor() {
    this.sent = [];
    this.closed = null;
    this.attachment = null;
  }
  send(m) {
    if (this.closed) throw new Error("closed");
    this.sent.push(m);
  }
  close(code, reason) {
    this.closed ??= { code, reason };
  }
  serializeAttachment(v) {
    this.attachment = v === null ? null : structuredClone(v);
  }
  deserializeAttachment() {
    return this.attachment === null ? null : structuredClone(this.attachment);
  }
  // Frames received, parsed, and forgotten.
  take() {
    const out = this.sent.map((m) => JSON.parse(m));
    this.sent = [];
    return out;
  }
}

// A Durable Object's state: SQLite storage, an alarm, and the hibernation API's socket list.
export class FakeState {
  constructor() {
    const db = new DatabaseSync(":memory:");
    this.sockets = [];
    this.alarm = null;
    this.storage = {
      sql: {
        exec: (sql, ...args) => {
          const { results, meta } = run(db, sql, args);
          return { toArray: () => results, one: () => results[0], rowsWritten: meta.changes };
        },
      },
      getAlarm: async () => this.alarm,
      setAlarm: async (t) => void (this.alarm = t),
    };
  }
  acceptWebSocket(ws) {
    this.sockets.push(ws);
  }
  getWebSockets() {
    return this.sockets.filter((ws) => !ws.closed);
  }
}

const PKCS8_ED25519 = Buffer.from("302e020100300506032b657004220420", "hex");

// A deterministic ed25519 key: its public key hex and a signer over bytes or text.
export function edKey(n) {
  const priv = createPrivateKey({ key: Buffer.concat([PKCS8_ED25519, Buffer.alloc(32, n)]), format: "der", type: "pkcs8" });
  const pub = createPublicKey(priv).export({ format: "der", type: "spki" }).subarray(-32).toString("hex");
  return { pub, sign: (msg) => sign(null, Buffer.from(msg), priv).toString("hex") };
}
