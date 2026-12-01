//! Signed checkpoints of the folded memory tables (#1060, docs/memory-snapshots-plan.md): the tables after the first N
//! operations in fold order and the hash of those operations, signed with this machine's key as a [`Head`] is. A load
//! trusts one only when its signature and its prefix both check, and then folds only the operations after it; anything
//! else is deleted and the whole log is replayed.
use super::oplog::{self, device, sig64, ORDER};
use super::*;
use crate::proof::sha256_hex;

/// v2 since slice 2b, which signs only a fresh fold of the log: a snapshot signed before it (slice 2a could sign rows no
/// operation made) is refused, dropped and replaced.
const DOMAIN: &str = "seq-sync/v2/snapshot\n";
const KEY: &str = "mem.snapshot";
/// How many operations the stored snapshot covers, kept beside it: the cadence check runs on every change of the log and
/// reads this, never the whole snapshot. Only the cadence reads it; a load trusts the signed count alone.
const OPS_KEY: &str = "mem.snapshot.ops";
/// Operations between two snapshots.
pub const SNAPSHOT_EVERY: usize = 512;
const ENTRY_COLS: &str = "id,owner_kind,owner_id,layer,layer_key,home,text,kind,source,pinned,uses,version,created_at,updated_at,valid_until,deleted_at,superseded_by,reviewed,topic,aliases,uid,origin,local_only";
const HISTORY_COLS: &str = r#"id,entry_id,version,op,text,"by",at"#;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub device: String,
    /// How many operations of the log, in fold order, the state covers.
    pub ops: usize,
    /// [`prefix`] of those operations.
    pub prefix: String,
    /// The folded `mem_entries` and `mem_history` rows (JSON).
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedSnapshot {
    pub snap: Snapshot,
    /// The signer's ed25519 public key in hex, as in [`SignedHead`].
    pub key: String,
    pub sig: String,
}

/// A signature check over (public key in hex, message, signature).
pub type SigCheck = dyn Fn(&str, &[u8], &[u8; 64]) -> bool;

/// Who a snapshot may be signed by: this machine's own key, the only one, since only this device writes its snapshot.
/// Any key of the device circle would let a peer sign, for this device, tables no operation made. `check` is the
/// signature check (`seq_peer::id::verify`).
pub struct Trust<'a> {
    /// This machine's ed25519 public key in hex, as [`Store::mem_snapshot`] takes it.
    pub key: &'a str,
    pub check: &'a SigCheck,
}

impl Snapshot {
    fn message(&self) -> Vec<u8> {
        let state = sha256_hex(self.state.as_bytes());
        format!(
            "{DOMAIN}{}\n{}\n{}\n{state}",
            self.device, self.ops, self.prefix
        )
        .into_bytes()
    }
}

/// The hash of the first operations of the log in fold order, over their own hashes (each commits to its body and to
/// the operation before it on its device).
pub(crate) fn prefix(hashes: &[impl std::borrow::Borrow<str>]) -> String {
    sha256_hex(format!("seq-sync/v1/prefix\n{}", hashes.join("\n")).as_bytes())
}

/// The stored snapshot when it verifies against `trust` and the log whose hashes in fold order are `hashes`: how many
/// operations it covers and its state. One that does not verify is deleted.
pub(crate) fn usable(
    c: &rusqlite::Connection,
    trust: &Trust,
    hashes: &[&str],
) -> rusqlite::Result<Option<(usize, String)>> {
    let Some(raw) = stored(c)? else {
        return Ok(None);
    };
    let me = device(c)?;
    let good = crate::json_from_str::<SignedSnapshot>(&raw)
        .ok()
        .filter(|s| {
            s.snap.device == me
                && s.snap.ops <= hashes.len()
                && s.key == trust.key
                && sig64(&s.sig).is_some_and(|sig| (trust.check)(&s.key, &s.snap.message(), &sig))
                && prefix(&hashes[..s.snap.ops]) == s.snap.prefix
        });
    match good {
        Some(s) => Ok(Some((s.snap.ops, s.snap.state))),
        None => forget(c).map(|_| None),
    }
}

fn stored(c: &rusqlite::Connection) -> rusqlite::Result<Option<String>> {
    c.query_row("SELECT value FROM app_kv WHERE key=?1", [KEY], |r| r.get(0))
        .optional()
}

/// Drop the stored snapshot (a purge: it may hold the purged note's text).
pub(crate) fn forget(c: &rusqlite::Connection) -> rusqlite::Result<()> {
    c.execute("DELETE FROM app_kv WHERE key IN (?1,?2)", [KEY, OPS_KEY])
        .map(|_| ())
}

/// The snapshot's rows into the emptied tables.
pub(crate) fn restore(c: &rusqlite::Connection, state: &str) -> rusqlite::Result<()> {
    for (table, cols, at) in [
        ("mem_entries", ENTRY_COLS, "e"),
        ("mem_history", HISTORY_COLS, "h"),
    ] {
        let pick: Vec<String> = (0..cols.split(',').count())
            .map(|i| format!("json_extract(value,'$[{i}]')"))
            .collect();
        c.execute(
            &format!(
                "INSERT INTO {table}({cols}) SELECT {} FROM json_each(?1,'$.{at}')",
                pick.join(",")
            ),
            [state],
        )?;
    }
    Ok(())
}

/// Every row, local-only notes and this device's places included: a snapshot is never sent to a peer (#1060 slice 2a).
fn state(c: &rusqlite::Connection) -> rusqlite::Result<String> {
    c.query_row(
        &format!(
            "SELECT json_object('e',json((SELECT json_group_array(json_array({ENTRY_COLS})) FROM (SELECT * FROM mem_entries ORDER BY id))),
             'h',json((SELECT json_group_array(json_array({HISTORY_COLS})) FROM (SELECT * FROM mem_history ORDER BY id))))"
        ),
        [],
        |r| r.get(0),
    )
}

impl Store {
    /// Sign and keep a snapshot of the memory tables when they are the folded log and [`SNAPSHOT_EVERY`] operations
    /// came since the last one. The tables are folded again first, from the stored snapshot when `trust` accepts it and
    /// the operations after it ([`oplog::rebuild_from`]): only a fold of the log is signed, never a row written into
    /// the tables some other way. `trust.key` is this machine's public key in hex and `sign` its signer, as
    /// [`Head::sign`] takes them. Returns whether one was written.
    pub fn mem_snapshot(
        &self,
        trust: &Trust,
        sign: impl FnOnce(&[u8]) -> [u8; 64],
    ) -> Result<bool, String> {
        let tx = rusqlite::Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)
            .map_err(db)?;
        let count = tx
            .query_row("SELECT count(*) FROM mem_ops", [], |r| r.get::<_, i64>(0))
            .map_err(db)? as usize;
        let last = tx
            .query_row("SELECT value FROM app_kv WHERE key=?1", [OPS_KEY], |r| {
                r.get::<_, String>(0)
            })
            .optional()
            .map_err(db)?
            .and_then(|n| n.parse::<usize>().ok())
            // A count beyond the log is no snapshot of it (a planted one), so the next is taken.
            .filter(|&n| n <= count)
            .unwrap_or(0);
        if !folded(&tx).map_err(db)? || count - last < SNAPSHOT_EVERY {
            return Ok(false);
        }
        oplog::rebuild_from(&tx, Some(trust)).map_err(db)?;
        let hashes: Vec<String> = tx
            .prepare(&format!("SELECT hash FROM mem_ops {ORDER}"))
            .and_then(|mut st| st.query_map([], |r| r.get(0))?.collect())
            .map_err(db)?;
        let snap = Snapshot {
            device: device(&tx).map_err(db)?,
            ops: hashes.len(),
            prefix: prefix(&hashes),
            state: state(&tx).map_err(db)?,
        };
        let sig = sign(&snap.message())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let raw = crate::json_to_string(&SignedSnapshot {
            snap,
            key: trust.key.into(),
            sig,
        })
        .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT OR REPLACE INTO app_kv(key,value) VALUES(?1,?2),(?3,?4)",
            params![KEY, raw, OPS_KEY, hashes.len().to_string()],
        )
        .map_err(db)?;
        tx.commit().map_err(db)?;
        Ok(true)
    }

    /// The memory tables from the log, from the stored snapshot when `trust` accepts it and then only the operations
    /// after it ([`oplog::rebuild_from`]), in one transaction. Returns how many operations were folded.
    pub fn mem_load(&self, trust: &Trust) -> Result<usize, String> {
        let tx = rusqlite::Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)
            .map_err(db)?;
        let n = oplog::rebuild_from(&tx, Some(trust)).map_err(db)?;
        tx.commit().map_err(db)?;
        Ok(n)
    }

    /// At boot: [`Store::mem_load`] when the tables are not the folded log yet (never folded, or after an import), the
    /// one case where the next [`Store::mem_apply`] would replay the whole log. Folded tables persist and are kept: a
    /// load would delete and re-insert every note for nothing. Returns how many operations were folded, `None` if kept.
    pub fn mem_boot(&self, trust: &Trust) -> Result<Option<usize>, String> {
        let tx = rusqlite::Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)
            .map_err(db)?;
        if folded(&tx).map_err(db)? {
            return Ok(None);
        }
        let n = oplog::rebuild_from(&tx, Some(trust)).map_err(db)?;
        tx.commit().map_err(db)?;
        Ok(Some(n))
    }
}

fn folded(c: &rusqlite::Connection) -> rusqlite::Result<bool> {
    c.query_row("SELECT 1 FROM app_kv WHERE key=?1", [oplog::FOLDED], |_| {
        Ok(())
    })
    .optional()
    .map(|r| r.is_some())
}

#[cfg(test)]
mod tests;
