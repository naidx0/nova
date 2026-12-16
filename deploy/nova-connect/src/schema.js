// The registry's tables in D1: the tables of `SqliteStore` (crates/seq-id/src/store.rs) without the emailed-code
// table (a Worker has no mailer), plus the Google subjects linked to persons, an index for expiring nonces, and the
// per-client count of provider sign-ins and unsigned nonces. migrations/0001_init.sql holds the same statements (a
// test keeps them equal); the Worker also runs them once per isolate, so a deploy that skipped the migration works.
export const SCHEMA = [
  "CREATE TABLE IF NOT EXISTS persons (id TEXT PRIMARY KEY, email TEXT NOT NULL UNIQUE, created_at INTEGER NOT NULL)",
  "CREATE TABLE IF NOT EXISTS sessions (token_hash TEXT PRIMARY KEY, person_id TEXT NOT NULL, machine TEXT, expires_at INTEGER NOT NULL)",
  "CREATE TABLE IF NOT EXISTS machines (person_id TEXT NOT NULL, key TEXT NOT NULL, name TEXT NOT NULL, state TEXT NOT NULL, attested_at INTEGER NOT NULL, added_at INTEGER NOT NULL, circle TEXT, relay_hint INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (person_id, key))",
  "CREATE TABLE IF NOT EXISTS nonces (owner TEXT NOT NULL, purpose TEXT NOT NULL, nonce_hash TEXT NOT NULL, expires_at INTEGER NOT NULL, PRIMARY KEY (owner, purpose, nonce_hash))",
  "CREATE INDEX IF NOT EXISTS nonces_expires ON nonces (expires_at)",
  "CREATE TABLE IF NOT EXISTS identities (provider TEXT NOT NULL, subject TEXT NOT NULL, person_id TEXT NOT NULL, PRIMARY KEY (provider, subject))",
  "CREATE TABLE IF NOT EXISTS provider_calls (client TEXT PRIMARY KEY, since INTEGER NOT NULL, n INTEGER NOT NULL)",
];
