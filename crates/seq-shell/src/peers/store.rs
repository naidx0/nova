//! The peer store: everything peer chats keep between runs, in one SQLite file (`<data dir>/peers/peers.db`).
//! Every write of a pump goes in one transaction, before anything the pump produced is sent, so a crash leaves either
//! the old state or the new one and never a member holding an entry the host forgot.
//!
//! What is here: this machine's consent record, profile and picture, friends, teams (their signed chains), the
//! connection settings, each chat's saved session (roster, sequence numbers, outbox, receipts) and the host's log,
//! and the display history the UI reads. What is never here: the machine key (OS credential store), a code or its
//! token, an invite secret, or anything of a provider account.
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::path::Path;

/// The schema this build writes (`PRAGMA user_version`). A newer file is refused, never rewritten.
pub const SCHEMA: i64 = 1;
/// Display history kept per chat.
pub const HISTORY_KEEP: i64 = 4096;
/// Log entries kept per hosted chat (the host keeps as many for members that reconnect).
pub const LOG_KEEP: i64 = seq_peer::host::LOG_KEEP as i64;

type R<T> = Result<T, String>;

/// People and agents on a saved host or member roster. A blob that is not JSON has no members.
/// An unknown person role is `guest` (no write). An unknown agent kind is skipped.
fn roster_members(saved: &str) -> Vec<sequence_core::rooms::ImportedMember> {
    use sequence_core::rooms::{ImportedMember, RoomRole};
    let Ok(value) = serde_json::from_str::<serde_json::Value>(saved) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(people) = value["roster"]["people"].as_array() {
        for person in people {
            let Some(id) = person["id"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let role = match person["role"].as_str() {
                Some("owner") => RoomRole::Owner,
                Some("admin") | Some("member") => RoomRole::Member,
                _ => RoomRole::Guest,
            };
            out.push(ImportedMember {
                member_kind: "person".into(),
                member_id: id.into(),
                role,
            });
        }
    }
    if let Some(agents) = value["roster"]["agents"].as_array() {
        for agent in agents {
            let Some(id) = agent["id"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let member_kind = match agent["kind"].as_str() {
                Some("agent") if sequence_core::groupchat::member_teammate(id).is_some() => "pilot",
                Some("agent") => "agent",
                _ => continue,
            };
            out.push(ImportedMember {
                member_kind: member_kind.into(),
                member_id: id.into(),
                role: RoomRole::Member,
            });
        }
    }
    out
}

fn e(x: rusqlite::Error) -> String {
    format!("the peer store: {x}")
}

pub struct PeerDb {
    conn: Connection,
}

/// One chat as stored: whether this machine hosts it or is a member, its saved session, and the app's own notes
/// about it (title, project folder: the folder never leaves this machine).
#[derive(Debug, Clone)]
pub struct ChatRow {
    pub chat_id: String,
    pub role: String,
    pub saved: String,
    pub meta: String,
}

impl PeerDb {
    /// Open (or create) the store. Fails closed on a file of a newer schema or one that is not a database.
    pub fn open(path: &Path) -> R<PeerDb> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|x| format!("the peer store folder: {x}"))?;
        }
        let conn = Connection::open(path).map_err(e)?;
        PeerDb::init(conn)
    }

    /// A store in memory (tests).
    pub fn memory() -> R<PeerDb> {
        PeerDb::init(Connection::open_in_memory().map_err(e)?)
    }

    fn init(conn: Connection) -> R<PeerDb> {
        let v: i64 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(e)?;
        if v > SCHEMA {
            return Err(format!(
                "the peer store was written by a newer version (schema {v})"
            ));
        }
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA synchronous=FULL;
             CREATE TABLE IF NOT EXISTS kv(key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS jobs(id TEXT PRIMARY KEY, version INTEGER NOT NULL, active INTEGER NOT NULL, record TEXT NOT NULL);
             CREATE INDEX IF NOT EXISTS jobs_active ON jobs(active) WHERE active=1;
             CREATE TABLE IF NOT EXISTS chats(chat_id TEXT PRIMARY KEY, role TEXT NOT NULL, saved TEXT NOT NULL,
                 meta TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS log(chat_id TEXT NOT NULL, seq INTEGER NOT NULL, entry TEXT NOT NULL,
                 PRIMARY KEY(chat_id, seq));
             CREATE TABLE IF NOT EXISTS history(chat_id TEXT NOT NULL, n INTEGER NOT NULL, item TEXT NOT NULL,
                 PRIMARY KEY(chat_id, n));",
        )
        .map_err(e)?;
        conn.execute_batch(&format!("PRAGMA user_version = {SCHEMA}"))
            .map_err(e)?;
        Ok(PeerDb { conn })
    }

    pub(super) fn active_jobs(&self) -> R<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id FROM jobs WHERE active=1")
            .map_err(e)?;
        let rows = stmt.query_map([], |r| r.get(0)).map_err(e)?;
        rows.collect::<Result<_, _>>().map_err(e)
    }

    /// The newest `limit` jobs, newest first.
    pub(super) fn jobs<T: DeserializeOwned>(&self, limit: usize) -> R<Vec<(String, T)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, record FROM jobs ORDER BY rowid DESC LIMIT ?1")
            .map_err(e)?;
        let rows = stmt
            .query_map([limit as i64], |r| Ok((r.get(0)?, r.get::<_, String>(1)?)))
            .map_err(e)?;
        rows.map(|row| {
            let (id, record) = row.map_err(e)?;
            Ok((
                id,
                crate::json_from_str(&record).map_err(|e| e.to_string())?,
            ))
        })
        .collect()
    }

    pub(super) fn job<T: DeserializeOwned>(&self, id: &str) -> R<Option<T>> {
        let row: Option<String> = self
            .conn
            .query_row("SELECT record FROM jobs WHERE id=?1", [id], |r| r.get(0))
            .optional()
            .map_err(e)?;
        row.map(|s| crate::json_from_str(&s).map_err(|e| e.to_string()))
            .transpose()
    }

    // A stale reader must never claim a job twice, even with two connections to peers.db.
    pub(super) fn save_job(
        &self,
        id: &str,
        version: u64,
        active: bool,
        record: &impl Serialize,
    ) -> R<()> {
        let json = crate::json_to_string(record).map_err(|e| e.to_string())?;
        let sql = if version == 1 {
            "INSERT OR IGNORE INTO jobs(id,version,active,record) VALUES(?1,?2,?3,?4)"
        } else {
            "UPDATE jobs SET version=?2,active=?3,record=?4 WHERE id=?1 AND version=?2-1"
        };
        if self
            .conn
            .execute(sql, params![id, version, active, json])
            .map_err(e)?
            != 1
        {
            return Err("Job already changed".into());
        }
        Ok(())
    }

    pub fn get<T: DeserializeOwned>(&self, key: &str) -> R<Option<T>> {
        let v: Option<String> = self
            .conn
            .query_row("SELECT value FROM kv WHERE key = ?1", [key], |r| r.get(0))
            .optional()
            .map_err(e)?;
        match v {
            Some(s) => crate::json_from_str(&s)
                .map(Some)
                .map_err(|x| format!("the peer store's {key} does not read: {x}")),
            None => Ok(None),
        }
    }

    /// Read one JSON value only when its stored byte length is within `max_bytes`. The length guard runs in SQLite
    /// before rusqlite materializes the value as a Rust String, so corrupted snapshots cannot force an unbounded
    /// allocation before deserialization is rejected.
    pub fn get_bounded<T: DeserializeOwned>(&self, key: &str, max_bytes: usize) -> R<Option<T>> {
        let row: Option<(i64, Option<String>)> = self.conn.query_row(
            "SELECT length(CAST(value AS BLOB)), CASE WHEN length(CAST(value AS BLOB)) <= ?2 THEN value ELSE NULL END FROM kv WHERE key = ?1",
            params![key, max_bytes as i64],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).optional().map_err(e)?;
        let Some((bytes, value)) = row else {
            return Ok(None);
        };
        if bytes < 0 || bytes as usize > max_bytes {
            return Err(format!(
                "the peer store's {key} exceeds its {max_bytes}-byte limit"
            ));
        }
        let value = value.ok_or_else(|| {
            format!("the peer store's {key} could not be read within its byte limit")
        })?;
        crate::json_from_str(&value)
            .map(Some)
            .map_err(|x| format!("the peer store's {key} does not read: {x}"))
    }

    /// Copy each `chats` row into `rooms` and `room_members`. A second call inserts nothing new.
    pub fn import_into_rooms(&self, store: &sequence_core::Store) -> R<usize> {
        let mut added = 0usize;
        for chat in self.chats()? {
            let members = roster_members(&chat.saved);
            let fresh = store
                .import_peer_chat(&chat.chat_id, &members)
                .map_err(|e| format!("the room import: {e}"))?;
            if fresh {
                added += 1;
            }
        }
        Ok(added)
    }

    pub fn chats(&self) -> R<Vec<ChatRow>> {
        let mut st = self
            .conn
            .prepare("SELECT chat_id, role, saved, meta FROM chats ORDER BY chat_id")
            .map_err(e)?;
        let rows = st
            .query_map([], |r| {
                Ok(ChatRow {
                    chat_id: r.get(0)?,
                    role: r.get(1)?,
                    saved: r.get(2)?,
                    meta: r.get(3)?,
                })
            })
            .map_err(e)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(e)
    }

    /// A chat's newest history place, and how many messages and side threads past `after` someone other than `me`
    /// wrote, counted up to `cap` (1236): one query, never the items parsed in Rust. Reactions (either shape) and
    /// files are no messages; an item that is not JSON counts as nothing.
    pub fn unread_since(&self, chat_id: &str, after: i64, me: &str, cap: i64) -> R<(i64, i64)> {
        let field = |path: &str| {
            format!("CASE WHEN json_valid(item) THEN json_extract(item, '{path}') END")
        };
        let sql = format!(
            "SELECT (SELECT COALESCE(MAX(n), 0) FROM history WHERE chat_id = ?1),
                    (SELECT COUNT(*) FROM (SELECT 1 FROM history WHERE chat_id = ?1 AND n > ?2
                       AND {kind} IN ('message', 'thread')
                       AND COALESCE({msg}, '') <> 'reaction'
                       AND COALESCE({from}, '') <> ?3 LIMIT ?4))",
            kind = field("$.kind"),
            msg = field("$.msg.type"),
            from = field("$.from"),
        );
        self.conn
            .query_row(&sql, params![chat_id, after, me, cap], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .map_err(e)
    }

    /// Older hosts saved the shared chat position as the ask sequence. Only
    /// recover the sender counter from this computer's own signed prompt.
    pub(crate) fn host_prompt_sequence(
        &self,
        chat: &str,
        position: u64,
        me: &seq_peer::KeyId,
    ) -> Option<u64> {
        use seq_peer::{Frame, MessageKind, SignedEnvelope};

        let row: String = self
            .conn
            .query_row(
                "SELECT entry FROM log WHERE chat_id = ?1 AND seq = ?2",
                params![chat, position],
                |r| r.get(0),
            )
            .ok()?;
        let saved: seq_peer::host::SavedEntry = crate::json_from_str(&row).ok()?;
        let log = SignedEnvelope::open(saved.entry.as_bytes()).ok()?;
        let Frame::Log { host_seq, entry } = log.payload.frame else {
            return None;
        };
        if saved.seq != position
            || host_seq != position
            || log.key != *me
            || log.payload.chat != chat
        {
            return None;
        }
        let prompt = entry.verify().ok()?;
        (prompt.key == *me
            && prompt.payload.chat == chat
            && matches!(
                prompt.payload.frame,
                Frame::Chat {
                    msg: MessageKind::Prompt,
                    ..
                }
            ))
        .then_some(prompt.payload.seq)
    }

    /// A hosted chat's log entries, oldest first (the JSON of each `seq_peer::host::SavedEntry`).
    pub fn log(&self, chat_id: &str) -> R<Vec<String>> {
        let mut st = self
            .conn
            .prepare("SELECT entry FROM log WHERE chat_id = ?1 ORDER BY seq")
            .map_err(e)?;
        let rows = st.query_map([chat_id], |r| r.get(0)).map_err(e)?;
        rows.collect::<Result<Vec<String>, _>>().map_err(e)
    }

    /// The newest `limit` history items of a chat, oldest first.
    pub fn history(&self, chat_id: &str, limit: i64) -> R<Vec<String>> {
        let mut st = self
            .conn
            .prepare(
                "SELECT item FROM (SELECT n, item FROM history WHERE chat_id = ?1 ORDER BY n DESC LIMIT ?2)
                 ORDER BY n",
            )
            .map_err(e)?;
        let rows = st
            .query_map(params![chat_id, limit.clamp(1, HISTORY_KEEP)], |r| r.get(0))
            .map_err(e)?;
        rows.collect::<Result<Vec<String>, _>>().map_err(e)
    }

    /// What this store says about peer chats being in use (see [`on_record`]).
    pub fn record(&self) -> R<OnRecord> {
        read_record(&self.conn)
    }

    /// One transaction: everything `f` writes, or nothing.
    pub fn write(&mut self, f: impl FnOnce(&Tx<'_>) -> R<()>) -> R<()> {
        let tx = self.conn.transaction().map_err(e)?;
        f(&Tx(&tx))?;
        tx.commit().map_err(e)
    }

    #[cfg(test)]
    pub(crate) fn test_sql(&self, sql: &str) -> R<()> {
        self.conn.execute_batch(sql).map_err(e)
    }
}

/// What the store says before anything opens it for writing: whether the person accepted the risk notice here, and
/// whether this computer has another computer of its own (a link, an unlink still to send, or a circle with another
/// member). The app reads it to start peer chats only when they are used, before any key, thread or socket.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct OnRecord {
    pub consent: bool,
    pub devices: bool,
}

/// The largest value [`on_record`] reads (a circle of many computers is far smaller).
const RECORD_MAX: i64 = 1 << 20;

/// [`OnRecord`] of the store at `path`, read only: a missing file is a store with nothing in it, and nothing is
/// created or written.
pub fn on_record(path: &Path) -> R<OnRecord> {
    if !path.is_file() {
        return Ok(OnRecord::default());
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    read_record(&Connection::open_with_flags(path, flags).map_err(e)?)
}

/// A room uses the peer listener even when this machine has no personal links.
pub fn has_rooms(path: &Path) -> bool {
    Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .and_then(|c| {
            c.query_row(
                "SELECT EXISTS(SELECT 1 FROM chats WHERE chat_id GLOB 'r:*')",
                [],
                |r| r.get(0),
            )
        })
        .unwrap_or(false)
}

fn read_record(conn: &Connection) -> R<OnRecord> {
    let tables: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'kv'",
            [],
            |r| r.get(0),
        )
        .map_err(e)?;
    if tables == 0 {
        return Ok(OnRecord::default());
    }
    let value = |key: &str| -> R<serde_json::Value> {
        let row: Option<Option<String>> = conn
            .query_row(
                "SELECT CASE WHEN length(CAST(value AS BLOB)) <= ?2 THEN value END FROM kv WHERE key = ?1",
                params![key, RECORD_MAX],
                |r| r.get(0),
            )
            .optional()
            .map_err(e)?;
        match row {
            None => Ok(serde_json::Value::Null),
            Some(None) => Err(format!(
                "the peer store's {key} exceeds its {RECORD_MAX}-byte limit"
            )),
            Some(Some(s)) => crate::json_from_str(&s)
                .map_err(|x| format!("the peer store's {key} does not read: {x}")),
        }
    };
    let listed =
        |key: &str| -> R<bool> { Ok(value(key)?.as_array().is_some_and(|a| !a.is_empty())) };
    let circle = match value("circle")? {
        serde_json::Value::Null => false,
        v => {
            let entries: Vec<seq_peer::team::Signed> = serde_json::from_value(v)
                .map_err(|x| format!("the peer store's circle does not read: {x}"))?;
            seq_peer::circle::Circle::from_entries(&entries).is_ok_and(|c| c.members().count() > 1)
        }
    };
    Ok(OnRecord {
        consent: !value("consent")?.is_null(),
        devices: listed("devices")? || listed("parting")? || circle,
    })
}

/// Writes inside one transaction.
pub struct Tx<'a>(&'a rusqlite::Transaction<'a>);

impl Tx<'_> {
    pub fn put<T: Serialize>(&self, key: &str, value: &T) -> R<()> {
        let s = crate::json_to_string(value).map_err(|x| x.to_string())?;
        self.0
            .execute(
                "INSERT INTO kv(key, value) VALUES(?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, s],
            )
            .map_err(e)?;
        Ok(())
    }

    /// Moves the value under `key` to `<key>.unread`, kept for the person; refused while one is kept there already.
    pub fn set_aside(&self, key: &str) -> R<()> {
        self.0
            .execute(
                "INSERT INTO kv(key, value) SELECT ?2, value FROM kv WHERE key = ?1",
                params![key, format!("{key}.unread")],
            )
            .map_err(e)?;
        self.delete(key)
    }

    pub fn delete(&self, key: &str) -> R<()> {
        self.0
            .execute("DELETE FROM kv WHERE key = ?1", [key])
            .map_err(e)?;
        Ok(())
    }

    pub fn put_chat(&self, chat_id: &str, role: &str, saved: &str, meta: &str) -> R<()> {
        self.0
            .execute(
                "INSERT INTO chats(chat_id, role, saved, meta) VALUES(?1, ?2, ?3, ?4)
                 ON CONFLICT(chat_id) DO UPDATE SET role = excluded.role, saved = excluded.saved,
                 meta = excluded.meta",
                params![chat_id, role, saved, meta],
            )
            .map_err(e)?;
        Ok(())
    }

    /// Forget a chat here: its session, log and history.
    pub fn drop_chat(&self, chat_id: &str) -> R<()> {
        for t in ["chats", "log", "history"] {
            self.0
                .execute(&format!("DELETE FROM {t} WHERE chat_id = ?1"), [chat_id])
                .map_err(e)?;
        }
        Ok(())
    }

    /// Append log entries (`(seq, json)`) and keep the newest [`LOG_KEEP`].
    pub fn append_log(&self, chat_id: &str, entries: &[(u64, String)]) -> R<()> {
        for (seq, entry) in entries {
            self.0
                .execute(
                    "INSERT OR REPLACE INTO log(chat_id, seq, entry) VALUES(?1, ?2, ?3)",
                    params![chat_id, *seq as i64, entry],
                )
                .map_err(e)?;
        }
        if let Some((last, _)) = entries.last() {
            self.0
                .execute(
                    "DELETE FROM log WHERE chat_id = ?1 AND seq <= ?2",
                    params![chat_id, *last as i64 - LOG_KEEP],
                )
                .map_err(e)?;
        }
        Ok(())
    }

    /// Add display history items, each under its place in the host's log (`host_seq`; the same place twice is kept
    /// once), and keep the newest [`HISTORY_KEEP`].
    pub fn append_history(&self, chat_id: &str, items: &[(u64, String)]) -> R<()> {
        if items.is_empty() {
            return Ok(());
        }
        for (n, item) in items {
            self.0
                .execute(
                    "INSERT OR IGNORE INTO history(chat_id, n, item) VALUES(?1, ?2, ?3)",
                    params![chat_id, *n as i64, item],
                )
                .map_err(e)?;
        }
        let top: i64 = self
            .0
            .query_row(
                "SELECT COALESCE(MAX(n), 0) FROM history WHERE chat_id = ?1",
                [chat_id],
                |r| r.get(0),
            )
            .map_err(e)?;
        self.0
            .execute(
                "DELETE FROM history WHERE chat_id = ?1 AND n <= ?2",
                params![chat_id, top - HISTORY_KEEP],
            )
            .map_err(e)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The time, then a count that makes the name this test's own: the clock ticks in microseconds on macOS, so two tests
    /// starting in one tick were given the same folder and the first to finish removed it under the other (ticket 985).
    fn uniq() -> u128 {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        (now << 32) | u128::from(n)
    }

    fn tmp(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!(
            "seq-peerdb-{tag}-{}-{}",
            std::process::id(),
            uniq()
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn values_chats_logs_and_history_survive_reopening_and_a_failed_transaction_writes_nothing() {
        let d = tmp("reopen");
        let path = d.join("peers.db");
        {
            let mut db = PeerDb::open(&path).unwrap();
            db.write(|t| {
                t.put("profile", &serde_json::json!({ "name": "Alex" }))?;
                t.put_chat("c1", "host", "{\"v\":1}", "{}")?;
                t.append_log("c1", &[(1, "a".into()), (2, "b".into())])?;
                t.append_history("c1", &[(1, "h1".into()), (2, "h2".into())])?;
                // The same place in the log again (a page of history that overlaps): kept once.
                t.append_history("c1", &[(2, "h2 again".into())])
            })
            .unwrap();
            // A transaction that fails half way leaves nothing behind.
            let r = db.write(|t| {
                t.put("profile", &serde_json::json!({ "name": "Changed" }))?;
                t.append_log("c1", &[(3, "c".into())])?;
                Err("disk full".into())
            });
            assert!(r.is_err());
        }
        let db = PeerDb::open(&path).unwrap();
        let p: serde_json::Value = db.get("profile").unwrap().unwrap();
        assert_eq!(p["name"], "Alex");
        assert_eq!(db.chats().unwrap()[0].role, "host");
        assert_eq!(db.log("c1").unwrap(), ["a", "b"]);
        assert_eq!(db.history("c1", 10).unwrap(), ["h1", "h2"]);
        assert_eq!(db.history("c1", 1).unwrap(), ["h2"]);
        drop(db);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn bounded_json_read_rejects_oversize_before_deserializing() {
        let db = PeerDb::memory().unwrap();
        db.test_sql("INSERT INTO kv(key,value) VALUES('large','\"0123456789\"');")
            .unwrap();
        let error = db.get_bounded::<String>("large", 8).unwrap_err();
        assert!(error.contains("8-byte limit"));
        db.test_sql("INSERT INTO kv(key,value) VALUES('small','\"ok\"');")
            .unwrap();
        assert_eq!(
            db.get_bounded::<String>("small", 8).unwrap().as_deref(),
            Some("ok")
        );
    }

    #[test]
    fn the_log_and_history_keep_only_the_newest_entries() {
        let mut db = PeerDb::memory().unwrap();
        let many: Vec<(u64, String)> = (1..=(LOG_KEEP as u64 + 10))
            .map(|i| (i, format!("e{i}")))
            .collect();
        db.write(|t| t.append_log("c1", &many)).unwrap();
        let log = db.log("c1").unwrap();
        assert_eq!(log.len() as i64, LOG_KEEP);
        assert_eq!(log[0], "e11");
        let items: Vec<(u64, String)> = (1..=(HISTORY_KEEP as u64 + 5))
            .map(|i| (i, format!("i{i}")))
            .collect();
        db.write(|t| t.append_history("c1", &items)).unwrap();
        let h = db.history("c1", HISTORY_KEEP).unwrap();
        assert_eq!(h.len() as i64, HISTORY_KEEP);
        assert_eq!(h[0], "i6");
    }

    /// The app's lazy start reads this before anything else of peer chats: never a file made or a byte written.
    #[test]
    fn the_record_reads_consent_and_devices_without_creating_or_writing_the_store() {
        let d = tmp("record");
        let path = d.join("peers.db");
        assert_eq!(on_record(&path), Ok(OnRecord::default()));
        assert!(!path.exists(), "a missing store is not created");
        let mut db = PeerDb::open(&path).unwrap();
        assert_eq!(on_record(&path), Ok(OnRecord::default()), "an empty store");
        db.write(|t| t.put("consent", &serde_json::json!({ "machine": "k" })))
            .unwrap();
        let consent = OnRecord {
            consent: true,
            devices: false,
        };
        assert_eq!(
            on_record(&path),
            Ok(consent),
            "read while the app has it open"
        );
        db.write(|t| t.put("devices", &serde_json::json!([{ "name": "Laptop" }])))
            .unwrap();
        let both = OnRecord {
            consent: true,
            devices: true,
        };
        assert_eq!(on_record(&path), Ok(both), "a linked computer");
        db.write(|t| {
            t.put("devices", &serde_json::json!([]))?;
            t.put("parting", &serde_json::json!([["k", 1]]))
        })
        .unwrap();
        assert_eq!(on_record(&path), Ok(both), "an unlink still to send");
        db.write(|t| t.put("parting", &serde_json::json!([])))
            .unwrap();
        assert_eq!(on_record(&path), Ok(consent), "nothing linked any more");
        db.write(|t| t.put("circle", &serde_json::json!("not a circle")))
            .unwrap();
        assert!(on_record(&path).is_err(), "a circle that does not read");
        drop(db);
        let before = std::fs::read(&path).unwrap();
        let _ = on_record(&path);
        assert_eq!(
            std::fs::read(&path).unwrap(),
            before,
            "reading writes nothing"
        );
    }

    #[test]
    fn a_store_from_a_newer_version_is_refused_not_rewritten() {
        let d = tmp("newer");
        let path = d.join("peers.db");
        {
            let c = Connection::open(&path).unwrap();
            c.execute_batch("PRAGMA user_version = 99").unwrap();
        }
        assert!(PeerDb::open(&path).err().unwrap().contains("newer"));
        let c = Connection::open(&path).unwrap();
        let v: i64 = c
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, 99);
        drop(c);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// An older peers.db (user_version 0, the chat tables, no rooms) imports once per chat_id.
    /// Running the import again does not add a room or a member.
    #[test]
    fn peer_chat_import_upgrades_an_old_peers_db_without_duplicates() {
        let d = tmp("import");
        let path = d.join("peers.db");
        let saved = |people: &str, agents: &str| {
            format!(r#"{{"v":1,"roster":{{"people":[{people}],"agents":[{agents}]}}}}"#)
        };
        {
            let c = Connection::open(&path).unwrap();
            c.execute_batch(
                "CREATE TABLE chats(chat_id TEXT PRIMARY KEY, role TEXT NOT NULL, saved TEXT NOT NULL, meta TEXT NOT NULL);
                 CREATE TABLE kv(key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 CREATE TABLE log(chat_id TEXT NOT NULL, seq INTEGER NOT NULL, entry TEXT NOT NULL, PRIMARY KEY(chat_id, seq));
                 CREATE TABLE history(chat_id TEXT NOT NULL, n INTEGER NOT NULL, item TEXT NOT NULL, PRIMARY KEY(chat_id, n));
                 PRAGMA user_version = 0;",
            )
            .unwrap();
            let rows = [
                (
                    "c1",
                    saved(
                        r#"{"id":"alex","role":"owner"},{"id":"bo","role":"member"},{"id":"ada","role":"admin"}"#,
                        r#"{"id":"mate:ada","kind":"agent","name":"Ada"},{"id":"claude","kind":"agent","name":"Claude"},{"id":"nope","kind":"bot"}"#,
                    ),
                ),
                (
                    "c2",
                    saved(
                        r#"{"id":"sam","role":"owner"},{"id":"pat","role":"vip"}"#,
                        "",
                    ),
                ),
                ("c3", "not json".into()),
            ];
            for (id, body) in rows {
                c.execute(
                    "INSERT INTO chats(chat_id, role, saved, meta) VALUES(?1, 'host', ?2, '{}')",
                    params![id, body],
                )
                .unwrap();
            }
        }
        let db = PeerDb::open(&path).unwrap();
        let version: i64 = db
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 1, "opening the old file brings it to this schema");
        let store = sequence_core::Store::memory_db().unwrap();
        assert_eq!(db.import_into_rooms(&store).unwrap(), 3);
        assert_eq!(db.import_into_rooms(&store).unwrap(), 0);

        let room = |id: &str| {
            let uid = sequence_core::rooms::peer_chat_room_uid(id);
            store.room_by_uid(&uid).unwrap().expect(id)
        };
        assert_eq!(room("c1").kind, sequence_core::ids::RoomKind::Channel);
        assert_eq!(room("c1").thread_id, None);
        let members = |id: &str| store.room_member_rows(&room(id).room_uid).unwrap();
        let c1 = members("c1");
        assert_eq!(c1.len(), 5);
        assert_eq!(
            c1.iter().find(|m| m.member_id == "alex").unwrap().role,
            "owner"
        );
        assert_eq!(
            c1.iter().find(|m| m.member_id == "bo").unwrap().role,
            "member"
        );
        assert_eq!(
            c1.iter().find(|m| m.member_id == "ada").unwrap().role,
            "member"
        );
        assert_eq!(
            c1.iter()
                .find(|m| m.member_id == "mate:ada")
                .unwrap()
                .member_kind,
            "pilot"
        );
        assert_eq!(
            c1.iter()
                .find(|m| m.member_id == "claude")
                .unwrap()
                .member_kind,
            "agent"
        );
        assert!(c1.iter().all(|m| m.member_id != "nope"));
        let c2 = members("c2");
        assert_eq!(c2.len(), 2);
        assert_eq!(
            c2.iter().find(|m| m.member_id == "sam").unwrap().role,
            "owner"
        );
        assert_eq!(
            c2.iter().find(|m| m.member_id == "pat").unwrap().role,
            "guest"
        );
        assert!(members("c3").is_empty());
        assert_eq!(db.import_into_rooms(&store).unwrap(), 0);
        assert_eq!(members("c1").len(), 5);
        assert_eq!(members("c2").len(), 2);
        drop(db);
        let _ = std::fs::remove_dir_all(&d);
    }
}
