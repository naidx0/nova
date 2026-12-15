//! The registry's sqlite store: three tables (persons, sessions, machines) plus sign-in codes. File-backed for
//! the server, `:memory:` for tests. Only hashes of tokens and codes are ever stored.
use crate::{AttestPurpose, Machine, MachineState, Person, Session, Store};
use rusqlite::{params, OptionalExtension};
use seq_peer::id::KeyId;

fn state_name(s: MachineState) -> &'static str {
    match s {
        MachineState::Pending => "pending",
        MachineState::Active => "active",
        MachineState::Revoked => "revoked",
    }
}

fn state_of(s: &str) -> MachineState {
    match s {
        "active" => MachineState::Active,
        "revoked" => MachineState::Revoked,
        _ => MachineState::Pending,
    }
}

fn machine_of(r: &rusqlite::Row) -> rusqlite::Result<Machine> {
    let key: String = r.get(0)?;
    let key = KeyId::from_hex(&key).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Text,
            "stored machine key is not a key".into(),
        )
    })?;
    Ok(Machine {
        key,
        person_id: r.get(1)?,
        name: r.get(2)?,
        state: state_of(&r.get::<_, String>(3)?),
        attested_at: r.get(4)?,
        added_at: r.get(5)?,
        circle: r.get(6)?,
        relay_hint: r.get(7)?,
    })
}

/// The registry store. `open` creates the file's tables; `memory` is for tests.
pub struct SqliteStore {
    conn: rusqlite::Connection,
}

impl SqliteStore {
    pub fn open(path: &std::path::Path) -> Result<Self, String> {
        Self::init(rusqlite::Connection::open(path).map_err(|e| e.to_string())?)
    }

    pub fn memory() -> Result<Self, String> {
        Self::init(rusqlite::Connection::open_in_memory().map_err(|e| e.to_string())?)
    }

    fn init(conn: rusqlite::Connection) -> Result<Self, String> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS persons(
                id TEXT PRIMARY KEY, email TEXT NOT NULL UNIQUE, created_at INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS sessions(
                token_hash TEXT PRIMARY KEY, person_id TEXT NOT NULL,
                machine TEXT, expires_at INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS machines(
                person_id TEXT NOT NULL, key TEXT NOT NULL, name TEXT NOT NULL,
                state TEXT NOT NULL, attested_at INTEGER NOT NULL, added_at INTEGER NOT NULL,
                circle TEXT,
                PRIMARY KEY(person_id, key));
             CREATE TABLE IF NOT EXISTS codes(
                email TEXT PRIMARY KEY, code_hash TEXT NOT NULL,
                expires_at INTEGER NOT NULL, tries INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE IF NOT EXISTS nonces(
                owner TEXT NOT NULL, purpose TEXT NOT NULL, nonce_hash TEXT NOT NULL,
                expires_at INTEGER NOT NULL, PRIMARY KEY(owner, purpose, nonce_hash));",
        )
        .map_err(|e| e.to_string())?;
        // Old files predate the circle column; a fresh file already has it, so a duplicate-column answer is fine.
        let _ = conn.execute("ALTER TABLE machines ADD COLUMN circle TEXT", []);
        if !conn
            .column_exists(None, "machines", "relay_hint")
            .map_err(e)?
        {
            conn.execute(
                "ALTER TABLE machines ADD COLUMN relay_hint INTEGER NOT NULL DEFAULT 0",
                [],
            )
            .map_err(e)?;
        }
        Ok(SqliteStore { conn })
    }
}

fn e(x: rusqlite::Error) -> String {
    x.to_string()
}

impl Store for SqliteStore {
    fn person_by_email(&self, email: &str) -> Result<Option<Person>, String> {
        self.conn
            .query_row(
                "SELECT id, email, created_at FROM persons WHERE email=?1",
                [email],
                |r| {
                    Ok(Person {
                        id: r.get(0)?,
                        email: r.get(1)?,
                        created_at: r.get(2)?,
                    })
                },
            )
            .optional()
            .map_err(e)
    }

    fn put_person(&self, p: &Person) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO persons(id, email, created_at) VALUES(?1, ?2, ?3)",
                params![p.id, p.email, p.created_at],
            )
            .map_err(e)?;
        Ok(())
    }

    fn person(&self, id: &str) -> Result<Option<Person>, String> {
        self.conn
            .query_row(
                "SELECT id, email, created_at FROM persons WHERE id=?1",
                [id],
                |r| {
                    Ok(Person {
                        id: r.get(0)?,
                        email: r.get(1)?,
                        created_at: r.get(2)?,
                    })
                },
            )
            .optional()
            .map_err(e)
    }

    fn put_session(
        &self,
        token_hash: &str,
        person_id: &str,
        machine: Option<KeyId>,
        expires_at: i64,
    ) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO sessions(token_hash, person_id, machine, expires_at) VALUES(?1, ?2, ?3, ?4)",
                params![token_hash, person_id, machine.map(|k| k.to_hex()), expires_at],
            )
            .map_err(e)?;
        Ok(())
    }

    fn session(&self, token_hash: &str) -> Result<Option<Session>, String> {
        self.conn
            .query_row(
                "SELECT person_id, machine, expires_at FROM sessions WHERE token_hash=?1",
                [token_hash],
                |r| {
                    Ok(Session {
                        person_id: r.get(0)?,
                        machine: r
                            .get::<_, Option<String>>(1)?
                            .and_then(|h| KeyId::from_hex(&h)),
                        expires_at: r.get(2)?,
                    })
                },
            )
            .optional()
            .map_err(e)
    }

    fn set_session_machine(&self, token_hash: &str, key: &KeyId) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE sessions SET machine=?2 WHERE token_hash=?1",
                params![token_hash, key.to_hex()],
            )
            .map_err(e)?;
        Ok(())
    }

    fn delete_sessions(&self, person_id: &str) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM sessions WHERE person_id=?1", [person_id])
            .map_err(e)?;
        Ok(())
    }

    fn revoke_machine(&self, person_id: &str, key: &KeyId) -> Result<bool, String> {
        let tx = self.conn.unchecked_transaction().map_err(e)?;
        let key = key.to_hex();
        let revoked = tx
            .execute(
                "UPDATE machines SET state='revoked' WHERE person_id=?1 AND key=?2 AND state='active'",
                params![person_id, key],
            )
            .map_err(e)?;
        if revoked == 0 {
            return Ok(false);
        }
        tx.execute(
            "DELETE FROM sessions WHERE person_id=?1 AND machine=?2",
            params![person_id, key],
        )
        .map_err(e)?;
        tx.commit().map_err(e)?;
        Ok(true)
    }

    fn put_machine(&self, m: &Machine) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO machines(person_id, key, name, state, attested_at, added_at)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(person_id, key) DO UPDATE SET
                    name=excluded.name, state=excluded.state,
                    attested_at=excluded.attested_at, added_at=excluded.added_at",
                params![
                    m.person_id,
                    m.key.to_hex(),
                    m.name,
                    state_name(m.state),
                    m.attested_at,
                    m.added_at
                ],
            )
            .map_err(e)?;
        Ok(())
    }

    fn machine(&self, person_id: &str, key: &KeyId) -> Result<Option<Machine>, String> {
        self.conn
            .query_row(
                "SELECT key, person_id, name, state, attested_at, added_at, circle, relay_hint
                 FROM machines WHERE person_id=?1 AND key=?2",
                params![person_id, key.to_hex()],
                machine_of,
            )
            .optional()
            .map_err(e)
    }

    fn machines(&self, person_id: &str) -> Result<Vec<Machine>, String> {
        let mut st = self
            .conn
            .prepare(
                "SELECT key, person_id, name, state, attested_at, added_at, circle, relay_hint
                 FROM machines WHERE person_id=?1 ORDER BY rowid",
            )
            .map_err(e)?;
        let rows = st
            .query_map([person_id], machine_of)
            .map_err(e)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(e)?;
        Ok(rows)
    }

    fn set_machine_state(
        &self,
        person_id: &str,
        key: &KeyId,
        state: MachineState,
    ) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE machines SET state=?3 WHERE person_id=?1 AND key=?2",
                params![person_id, key.to_hex(), state_name(state)],
            )
            .map_err(e)?;
        Ok(())
    }

    fn set_relay(&self, person_id: &str, key: &KeyId, hint: u8) -> Result<(), String> {
        self.conn.execute("UPDATE machines SET relay_hint=?3 WHERE person_id=?1 AND key=?2 AND state='active'",params![person_id,key.to_hex(),hint]).map_err(e)?;
        Ok(())
    }

    fn set_machine_circle(&self, person_id: &str, key: &KeyId, circle: &str) -> Result<(), String> {
        self.conn
            .execute(
                "UPDATE machines SET circle=?3 WHERE person_id=?1 AND key=?2",
                params![person_id, key.to_hex(), circle],
            )
            .map_err(e)?;
        Ok(())
    }

    fn put_code(
        &self,
        email: &str,
        code_hash: &str,
        expires_at: i64,
        tries: u32,
    ) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO codes(email, code_hash, expires_at, tries) VALUES(?1, ?2, ?3, ?4)
                 ON CONFLICT(email) DO UPDATE SET code_hash=excluded.code_hash,
                    expires_at=excluded.expires_at, tries=excluded.tries",
                params![email, code_hash, expires_at, tries],
            )
            .map_err(e)?;
        Ok(())
    }

    fn code(&self, email: &str) -> Result<Option<(String, i64, u32)>, String> {
        self.conn
            .query_row(
                "SELECT code_hash, expires_at, tries FROM codes WHERE email=?1",
                [email],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(e)
    }

    fn code_attempts(&self, email: &str) -> Result<(), String> {
        self.conn
            .execute("UPDATE codes SET tries=tries+1 WHERE email=?1", [email])
            .map_err(e)?;
        Ok(())
    }

    fn delete_code(&self, email: &str) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM codes WHERE email=?1", [email])
            .map_err(e)?;
        Ok(())
    }

    fn put_nonce(
        &self,
        owner: &str,
        purpose: AttestPurpose,
        nonce_hash: &str,
        expires_at: i64,
    ) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT INTO nonces(owner, purpose, nonce_hash, expires_at) VALUES(?1, ?2, ?3, ?4)",
                params![owner, purpose.as_str(), nonce_hash, expires_at],
            )
            .map_err(e)?;
        Ok(())
    }

    fn take_nonce(
        &self,
        owner: &str,
        purpose: AttestPurpose,
        nonce_hash: &str,
        at_now: i64,
    ) -> Result<bool, String> {
        let n = self
            .conn
            .execute(
                "DELETE FROM nonces WHERE owner=?1 AND purpose=?2 AND nonce_hash=?3 AND expires_at>=?4",
                params![owner, purpose.as_str(), nonce_hash, at_now],
            )
            .map_err(e)?;
        Ok(n == 1)
    }
}
