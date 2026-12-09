//! Unified Schema v55 room repository and migration backfill.
use crate::ids::{is_valid_uuid_v7, legacy_thread_room_id, new_id, RoomKind};
use crate::store::{now, Store};
use rusqlite::{params, Connection, OptionalExtension, Result};
use serde::{Deserialize, Serialize};

pub(crate) const SCHEMA_V55: &str = r#"
CREATE TABLE IF NOT EXISTS rooms(
  room_uid TEXT PRIMARY KEY,
  thread_id INTEGER UNIQUE REFERENCES threads(id) ON DELETE CASCADE,
  kind TEXT NOT NULL,
  host_device_id TEXT,
  origin_device_id TEXT,
  settled_at INTEGER,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS rooms_kind ON rooms(kind, updated_at DESC);
CREATE INDEX IF NOT EXISTS rooms_settled ON rooms(settled_at) WHERE settled_at IS NOT NULL;
CREATE TABLE IF NOT EXISTS room_stage_tabs(
  room_uid TEXT NOT NULL REFERENCES rooms(room_uid) ON DELETE CASCADE,
  tab_key TEXT NOT NULL,
  tab_kind TEXT NOT NULL,
  title TEXT NOT NULL,
  position INTEGER NOT NULL,
  active INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY(room_uid, tab_key)
);
"#;

/// Created after `migrate(conn)` because it references `threads` columns added during migration.
pub(crate) const TRIGGERS_V55: &str = r#"
CREATE TRIGGER IF NOT EXISTS threads_rooms_au
AFTER UPDATE OF kind, settled_at, updated_at ON threads
BEGIN
  UPDATE rooms SET
    kind = CASE WHEN NEW.kind = 'channel' THEN 'channel' ELSE rooms.kind END,
    settled_at = NEW.settled_at,
    updated_at = NEW.updated_at
  WHERE thread_id = NEW.id;
END;
CREATE TRIGGER IF NOT EXISTS threads_rooms_ad
AFTER DELETE ON threads
BEGIN
  DELETE FROM rooms WHERE thread_id = OLD.id;
END;
"#;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomRecord {
    pub room_uid: String,
    pub thread_id: Option<i64>,
    pub kind: RoomKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settled_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageTabRecord {
    pub tab_key: String,
    pub tab_kind: String,
    pub title: String,
    pub position: i64,
    pub active: bool,
}

fn row_to_record(r: &rusqlite::Row<'_>) -> Result<RoomRecord> {
    let kind_raw: String = r.get(2)?;
    let kind = RoomKind::parse(&kind_raw).unwrap_or(RoomKind::CodeThread);
    Ok(RoomRecord {
        room_uid: r.get(0)?,
        thread_id: r.get(1)?,
        kind,
        host_device_id: r.get(3)?,
        origin_device_id: r.get(4)?,
        settled_at: r.get(5)?,
        created_at: r.get(6)?,
        updated_at: r.get(7)?,
    })
}

const SELECT_COLS: &str =
    "SELECT room_uid, thread_id, kind, host_device_id, origin_device_id, settled_at, created_at, updated_at FROM rooms";

/// Backfills any `threads` rows lacking a `rooms` record using deterministic UUIDv7 room UIDs.
pub(crate) fn backfill_conn(conn: &Connection) -> Result<usize> {
    let mut stmt = conn.prepare(
        "SELECT t.id, t.kind, t.settled_at, t.created_at, t.updated_at
         FROM threads t
         LEFT JOIN rooms r ON r.thread_id = t.id
         WHERE r.thread_id IS NULL
         ORDER BY t.id",
    )?;
    let missing: Vec<(i64, String, Option<i64>, i64, i64)> = stmt
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<Result<_>>()?;
    let mut inserted = 0usize;
    for (thread_id, kind_raw, settled_at, created_at, updated_at) in missing {
        let uid = legacy_thread_room_id(thread_id, created_at);
        let kind = RoomKind::from_thread_kind(&kind_raw);
        let rows = conn.execute(
            "INSERT OR IGNORE INTO rooms(room_uid, thread_id, kind, settled_at, created_at, updated_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                uid.as_str(),
                thread_id,
                kind.as_str(),
                settled_at,
                created_at,
                updated_at
            ],
        )?;
        inserted += rows;
    }
    Ok(inserted)
}

pub(crate) fn ensure_thread_room_conn(
    conn: &Connection,
    thread_id: i64,
    kind_hint: Option<RoomKind>,
) -> Result<Option<RoomRecord>> {
    if let Some(found) = get_by_thread_id_conn(conn, thread_id)? {
        return Ok(Some(found));
    }
    let row: Option<(String, Option<i64>, i64, i64)> = conn
        .query_row(
            "SELECT kind, settled_at, created_at, updated_at FROM threads WHERE id = ?1",
            [thread_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((thread_kind, settled_at, created_at, updated_at)) = row else {
        return Ok(None);
    };
    let kind = kind_hint.unwrap_or_else(|| RoomKind::from_thread_kind(&thread_kind));
    let uid = legacy_thread_room_id(thread_id, created_at);
    conn.execute(
        "INSERT OR IGNORE INTO rooms(room_uid, thread_id, kind, settled_at, created_at, updated_at)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            uid.as_str(),
            thread_id,
            kind.as_str(),
            settled_at,
            created_at,
            updated_at
        ],
    )?;
    get_by_thread_id_conn(conn, thread_id)
}

pub(crate) fn get_by_thread_id_conn(
    conn: &Connection,
    thread_id: i64,
) -> Result<Option<RoomRecord>> {
    conn.query_row(
        &format!("{SELECT_COLS} WHERE thread_id = ?1"),
        [thread_id],
        row_to_record,
    )
    .optional()
}

pub(crate) fn get_by_room_uid_conn(
    conn: &Connection,
    room_uid: &str,
) -> Result<Option<RoomRecord>> {
    conn.query_row(
        &format!("{SELECT_COLS} WHERE room_uid = ?1"),
        [room_uid],
        row_to_record,
    )
    .optional()
}

pub(crate) fn resolve_or_create_conn(
    conn: &Connection,
    thread_id: i64,
    preferred_uid: Option<&str>,
    kind: RoomKind,
    host_device_id: Option<&str>,
    origin_device_id: Option<&str>,
) -> Result<RoomRecord> {
    if let Some(uid) = preferred_uid.filter(|u| !u.trim().is_empty()) {
        if let Some(existing) = get_by_room_uid_conn(conn, uid)? {
            return Ok(existing);
        }
    }
    if let Some(existing) = get_by_thread_id_conn(conn, thread_id)? {
        let next_kind = if existing.kind == RoomKind::CodeThread && kind != RoomKind::CodeThread {
            kind.as_str()
        } else {
            existing.kind.as_str()
        };
        if (existing.host_device_id.is_none() && host_device_id.is_some())
            || (existing.origin_device_id.is_none() && origin_device_id.is_some())
            || next_kind != existing.kind.as_str()
        {
            conn.execute(
                "UPDATE rooms
                 SET kind = ?2,
                     host_device_id = COALESCE(host_device_id, ?3),
                     origin_device_id = COALESCE(origin_device_id, ?4),
                     updated_at = ?5
                 WHERE room_uid = ?1",
                params![
                    &existing.room_uid,
                    next_kind,
                    host_device_id,
                    origin_device_id,
                    now()
                ],
            )?;
            if let Some(updated) = get_by_room_uid_conn(conn, &existing.room_uid)? {
                return Ok(updated);
            }
        }
        return Ok(existing);
    }
    let (settled_at, created_at, updated_at): (Option<i64>, i64, i64) = conn
        .query_row(
            "SELECT settled_at, created_at, updated_at FROM threads WHERE id = ?1",
            [thread_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .unwrap_or_else(|| {
            let t = now();
            (None, t, t)
        });
    let uid = match preferred_uid.filter(|u| is_valid_uuid_v7(u)) {
        Some(u) => u.to_string(),
        None => new_id().to_hyphenated(),
    };
    conn.execute(
        "INSERT OR IGNORE INTO rooms(room_uid, thread_id, kind, host_device_id, origin_device_id, settled_at, created_at, updated_at)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            &uid,
            thread_id,
            kind.as_str(),
            host_device_id,
            origin_device_id,
            settled_at,
            created_at,
            updated_at
        ],
    )?;
    if let Some(rec) = get_by_thread_id_conn(conn, thread_id)? {
        return Ok(rec);
    }
    Ok(RoomRecord {
        room_uid: uid,
        thread_id: Some(thread_id),
        kind,
        host_device_id: host_device_id.map(str::to_string),
        origin_device_id: origin_device_id.map(str::to_string),
        settled_at,
        created_at,
        updated_at,
    })
}

pub fn get_by_thread_id(store: &Store, thread_id: i64) -> Result<Option<RoomRecord>> {
    ensure_thread_room_conn(&store.conn, thread_id, None)
}

pub fn get_by_room_uid(store: &Store, room_uid: &str) -> Result<Option<RoomRecord>> {
    get_by_room_uid_conn(&store.conn, room_uid)
}

pub fn resolve_or_create_room(
    store: &Store,
    thread_id: i64,
    room_uid: Option<&str>,
    kind: RoomKind,
    host_device_id: Option<&str>,
    origin_device_id: Option<&str>,
) -> Result<RoomRecord> {
    resolve_or_create_conn(
        &store.conn,
        thread_id,
        room_uid,
        kind,
        host_device_id,
        origin_device_id,
    )
}

pub fn transfer_host(
    store: &Store,
    room_uid: &str,
    new_host_device_id: Option<&str>,
) -> Result<bool> {
    let rows = store.conn.execute(
        "UPDATE rooms SET host_device_id = ?2, updated_at = ?3 WHERE room_uid = ?1",
        params![room_uid, new_host_device_id, now()],
    )?;
    Ok(rows > 0)
}

pub fn list_settled_rooms(store: &Store) -> Result<Vec<RoomRecord>> {
    backfill_conn(&store.conn)?;
    let mut stmt = store.conn.prepare(&format!(
        "{SELECT_COLS} WHERE settled_at IS NOT NULL ORDER BY settled_at DESC, updated_at DESC"
    ))?;
    let rows = stmt.query_map([], row_to_record)?.collect();
    rows
}

pub fn list_rooms(store: &Store, kind: Option<RoomKind>) -> Result<Vec<RoomRecord>> {
    backfill_conn(&store.conn)?;
    match kind {
        Some(k) => {
            let mut stmt = store.conn.prepare(&format!(
                "{SELECT_COLS} WHERE kind = ?1 ORDER BY updated_at DESC"
            ))?;
            let rows = stmt.query_map([k.as_str()], row_to_record)?.collect();
            rows
        }
        None => {
            let mut stmt = store
                .conn
                .prepare(&format!("{SELECT_COLS} ORDER BY updated_at DESC"))?;
            let rows = stmt.query_map([], row_to_record)?.collect();
            rows
        }
    }
}

pub fn backfill_rooms(store: &Store) -> Result<usize> {
    backfill_conn(&store.conn)
}

impl Store {
    pub fn room_by_thread_id(&self, thread_id: i64) -> Result<Option<RoomRecord>> {
        get_by_thread_id(self, thread_id)
    }

    pub fn room_by_uid(&self, room_uid: &str) -> Result<Option<RoomRecord>> {
        get_by_room_uid(self, room_uid)
    }

    pub fn resolve_or_create_room(
        &self,
        thread_id: i64,
        room_uid: Option<&str>,
        kind: RoomKind,
        host_device_id: Option<&str>,
        origin_device_id: Option<&str>,
    ) -> Result<RoomRecord> {
        resolve_or_create_room(
            self,
            thread_id,
            room_uid,
            kind,
            host_device_id,
            origin_device_id,
        )
    }

    pub fn transfer_room_host(
        &self,
        room_uid: &str,
        new_host_device_id: Option<&str>,
    ) -> Result<bool> {
        transfer_host(self, room_uid, new_host_device_id)
    }

    pub fn list_settled_rooms(&self) -> Result<Vec<RoomRecord>> {
        list_settled_rooms(self)
    }

    pub fn list_rooms(&self, kind: Option<RoomKind>) -> Result<Vec<RoomRecord>> {
        list_rooms(self, kind)
    }

    pub fn backfill_rooms(&self) -> Result<usize> {
        backfill_rooms(self)
    }

    pub fn room_stage_tabs(&self, room_uid: &str) -> Result<Vec<StageTabRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT tab_key, tab_kind, title, position, active
             FROM room_stage_tabs
             WHERE room_uid = ?1
             ORDER BY position ASC, tab_key ASC",
        )?;
        let rows = stmt
            .query_map([room_uid], |r| {
                Ok(StageTabRecord {
                    tab_key: r.get(0)?,
                    tab_kind: r.get(1)?,
                    title: r.get(2)?,
                    position: r.get(3)?,
                    active: r.get::<_, i64>(4)? != 0,
                })
            })?
            .collect();
        rows
    }

    pub fn save_room_stage_tabs(&self, room_uid: &str, tabs: &[StageTabRecord]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM room_stage_tabs WHERE room_uid = ?1",
            [room_uid],
        )?;
        for (idx, tab) in tabs.iter().enumerate() {
            let pos = if tab.position >= 0 {
                tab.position
            } else {
                idx as i64
            };
            tx.execute(
                "INSERT INTO room_stage_tabs(room_uid, tab_key, tab_kind, title, position, active)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    room_uid,
                    &tab.tab_key,
                    &tab.tab_kind,
                    &tab.title,
                    pos,
                    i64::from(tab.active)
                ],
            )?;
        }
        tx.commit()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::is_valid_uuid_v7;
    use crate::store::Store;

    #[test]
    fn resolves_transfers_host_and_tracks_settled_rooms() {
        let store = Store::memory_db().expect("memory store");
        let t1 = store
            .create_thread("Build channel", "claude", None)
            .expect("create channel");
        store
            .conn
            .execute("UPDATE threads SET kind='channel' WHERE id=?1", [t1])
            .expect("update thread kind");

        let room = store
            .resolve_or_create_room(
                t1,
                None,
                RoomKind::Channel,
                Some("device-a"),
                Some("device-a"),
            )
            .expect("resolve room");
        assert!(is_valid_uuid_v7(&room.room_uid));
        assert_eq!(room.kind, RoomKind::Channel);
        assert_eq!(room.host_device_id.as_deref(), Some("device-a"));

        // Resolving again by thread or uid keeps the exact same room_uid without duplicating rows.
        let again = store
            .resolve_or_create_room(
                t1,
                Some(&room.room_uid),
                RoomKind::Channel,
                Some("device-b"),
                Some("device-b"),
            )
            .expect("idempotent resolve");
        assert_eq!(again.room_uid, room.room_uid);
        assert_eq!(store.list_rooms(Some(RoomKind::Channel)).unwrap().len(), 1);

        // Host transfer keeps room_uid invariant and updates host_device_id.
        assert!(store
            .transfer_room_host(&room.room_uid, Some("device-b"))
            .expect("transfer host"));
        let moved = store
            .room_by_uid(&room.room_uid)
            .expect("lookup")
            .expect("present");
        assert_eq!(moved.room_uid, room.room_uid);
        assert_eq!(moved.host_device_id.as_deref(), Some("device-b"));

        // Settling the thread propagates via threads_rooms_au trigger and stays visible in list_settled_rooms.
        store
            .conn
            .execute(
                "UPDATE threads SET settled_at = 1700000100000, updated_at = 1700000100000 WHERE id = ?1",
                [t1],
            )
            .expect("settle thread");
        let settled = store.list_settled_rooms().expect("list settled");
        assert_eq!(settled.len(), 1);
        assert_eq!(settled[0].room_uid, room.room_uid);
        assert_eq!(settled[0].settled_at, Some(1_700_000_100_000));
    }

    #[test]
    fn backfill_is_idempotent_and_deterministic() {
        let store = Store::memory_db().expect("memory store");
        let t = store
            .create_thread("Legacy thread", "codex", None)
            .expect("create thread");
        store
            .conn
            .execute("DELETE FROM rooms WHERE thread_id=?1", [t])
            .expect("clear rooms row");

        assert_eq!(store.backfill_rooms().expect("first backfill"), 1);
        assert_eq!(store.backfill_rooms().expect("second backfill"), 0);
        let rec = store
            .room_by_thread_id(t)
            .expect("lookup")
            .expect("backfilled room");
        assert!(is_valid_uuid_v7(&rec.room_uid));
        assert_eq!(rec.thread_id, Some(t));
    }

    #[test]
    fn resolve_preserves_non_null_host_and_persists_stage_tabs() {
        let store = Store::memory_db().expect("memory store");
        let tid = store
            .create_thread("Remote channel", "claude", None)
            .expect("create thread");
        let initial = store
            .room_by_thread_id(tid)
            .expect("lookup")
            .expect("initial room");
        assert_eq!(initial.host_device_id, None);
        assert_eq!(initial.kind, RoomKind::CodeThread);

        let populated = store
            .resolve_or_create_room(
                tid,
                None,
                RoomKind::Channel,
                Some("host-a"),
                Some("origin-a"),
            )
            .expect("populate host/origin/kind");
        assert_eq!(populated.room_uid, initial.room_uid);
        assert_eq!(populated.kind, RoomKind::Channel);
        assert_eq!(populated.host_device_id.as_deref(), Some("host-a"));
        assert_eq!(populated.origin_device_id.as_deref(), Some("origin-a"));

        // Second resolve must not overwrite already-populated host/origin (use transfer_room_host instead).
        let kept = store
            .resolve_or_create_room(
                tid,
                None,
                RoomKind::CodeThread,
                Some("host-b"),
                Some("origin-b"),
            )
            .expect("preserve populated host");
        assert_eq!(kept.kind, RoomKind::Channel);
        assert_eq!(kept.host_device_id.as_deref(), Some("host-a"));
        assert_eq!(kept.origin_device_id.as_deref(), Some("origin-a"));

        let tabs = vec![
            StageTabRecord {
                tab_key: "artifact:page-1".into(),
                tab_kind: "page".into(),
                title: "Plan".into(),
                position: 0,
                active: false,
            },
            StageTabRecord {
                tab_key: "artifact:page-2".into(),
                tab_kind: "html".into(),
                title: "Mockup".into(),
                position: 1,
                active: true,
            },
        ];
        store
            .save_room_stage_tabs(&populated.room_uid, &tabs)
            .expect("save tabs");
        assert_eq!(
            store
                .room_stage_tabs(&populated.room_uid)
                .expect("load tabs"),
            tabs
        );
    }
}
