//! Unified Schema v55 room repository: `rooms` plus members, events and `room_summary`.
use crate::ids::{
    deterministic_uuid, is_valid_uuid_v7, legacy_thread_room_id, new_id, ArtifactId, RoomKind,
};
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
"#;

/// Schema 56: the Stage's open tabs. An `artifact` tab names the artifact it shows (`artifact_id`, see
/// [`stage_artifact_id`]); `tab_kind` is one of [`STAGE_TAB_KINDS`].
pub(crate) const STAGE_TABS_V56: &str = r#"
CREATE TABLE IF NOT EXISTS room_stage_tabs(
  room_uid TEXT NOT NULL REFERENCES rooms(room_uid) ON DELETE CASCADE,
  tab_key TEXT NOT NULL,
  tab_kind TEXT NOT NULL CHECK(tab_kind IN ('changes','files','terminal','browser','preview','plan','side_chat','traces','artifact')),
  artifact_id TEXT,
  title TEXT NOT NULL,
  position INTEGER NOT NULL,
  active INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY(room_uid, tab_key)
);
"#;

/// The kinds a Stage tab can be; the `room_stage_tabs.tab_kind` check holds the same list.
pub const STAGE_TAB_KINDS: [&str; 9] = [
    "changes",
    "files",
    "terminal",
    "browser",
    "preview",
    "plan",
    "side_chat",
    "traces",
    "artifact",
];

/// The portable id of artifact `key` in the room `room_uid` (the room of the thread that holds it): the same room and
/// key give the same id on every computer. `room://open_artifact` and an `artifact` stage tab carry it.
pub fn stage_artifact_id(room_uid: &str, key: &str) -> ArtifactId {
    ArtifactId(deterministic_uuid("artifact", &format!("{room_uid}\n{key}")).to_hyphenated())
}

/// The artifact id of `tab_key` in room `room_uid`: a key `<thread id>:<key>` names a page of another thread (a
/// sub-thread's page shown beside its parent), keyed by that thread's room; any other key is this room's.
fn tab_artifact_id(conn: &Connection, room_uid: &str, tab_key: &str) -> Result<String> {
    if let Some((id, key)) = tab_key.split_once(':') {
        if let Ok(tid) = id.parse::<i64>() {
            if let Some(room) = ensure_thread_room_conn(conn, tid, None)? {
                return Ok(stage_artifact_id(&room.room_uid, key).0);
            }
        }
    }
    Ok(stage_artifact_id(room_uid, tab_key).0)
}

/// Bring `room_stage_tabs` to schema 56. A store made before has the table without `artifact_id` and with a free-text
/// `tab_kind`: it is rebuilt, every row kept, a kind outside [`STAGE_TAB_KINDS`] (an older build's `page` or `html`)
/// read as `artifact`, and each artifact tab given its derived id. A table already at 56 is left as it is.
pub(crate) fn stage_tabs_v56(conn: &Connection) -> Result<()> {
    let cols: Vec<String> = conn
        .prepare("SELECT name FROM pragma_table_info('room_stage_tabs')")?
        .query_map([], |r| r.get(0))?
        .collect::<Result<_>>()?;
    if cols.iter().any(|c| c == "artifact_id") {
        return Ok(());
    }
    if cols.is_empty() {
        return conn.execute_batch(STAGE_TABS_V56);
    }
    conn.execute_batch(&format!(
        "ALTER TABLE room_stage_tabs RENAME TO room_stage_tabs_v55;
         {STAGE_TABS_V56}
         INSERT INTO room_stage_tabs(room_uid, tab_key, tab_kind, title, position, active)
           SELECT room_uid, tab_key,
                  CASE WHEN tab_kind IN ('changes','files','terminal','browser','preview','plan','side_chat','traces','artifact')
                       THEN tab_kind ELSE 'artifact' END,
                  title, position, active
           FROM room_stage_tabs_v55;
         DROP TABLE room_stage_tabs_v55;"
    ))?;
    let rows: Vec<(String, String)> = conn
        .prepare("SELECT room_uid, tab_key FROM room_stage_tabs WHERE tab_kind='artifact'")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_>>()?;
    for (room_uid, tab_key) in rows {
        let id = tab_artifact_id(conn, &room_uid, &tab_key)?;
        conn.execute(
            "UPDATE room_stage_tabs SET artifact_id=?3 WHERE room_uid=?1 AND tab_key=?2",
            params![room_uid, tab_key, id],
        )?;
    }
    Ok(())
}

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
    /// One of [`STAGE_TAB_KINDS`]; anything else is refused on save.
    pub tab_kind: String,
    /// The artifact an `artifact` tab shows ([`stage_artifact_id`]). Saving an `artifact` tab without one derives it
    /// from the tab key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_id: Option<String>,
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

/// Stable room uid for a `peers.db` `chat_id`. The same id always names the same room.
pub fn peer_chat_room_uid(chat_id: &str) -> String {
    crate::ids::deterministic_uuid("peer-chat", chat_id.trim()).to_hyphenated()
}

/// `n<thread id>` when every character after `n` is a digit. Anything else is a peer chat id.
fn thread_chat_id(chat_id: &str) -> Option<i64> {
    let rest = chat_id.trim().strip_prefix('n')?;
    if rest.is_empty() || !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    rest.parse().ok()
}

fn chat_room(store: &Store, chat_id: &str) -> Result<Option<RoomRecord>> {
    if let Some(tid) = thread_chat_id(chat_id) {
        if let Some(room) = get_by_thread_id_conn(&store.conn, tid)? {
            return Ok(Some(room));
        }
    }
    get_by_room_uid_conn(&store.conn, &peer_chat_room_uid(chat_id))
}

/// Protocol ids fit 64 characters. The host key authenticates the room namespace,
/// including legacy rooms whose uid was derived from a local thread number and timestamp.
pub fn shared_session(host: &str, uid: &str) -> String {
    use sha2::{Digest, Sha256};
    let tag = format!("{:x}", Sha256::digest(format!("nova-room/{host}/{uid}")));
    format!("r:{}:{uid}", &tag[..25])
}

/// A new invitation namespace on each share, so an old link cannot rejoin after unshare.
pub fn coding_session(host: &str, uid: &str) -> String {
    use sha2::{Digest, Sha256};
    let tag = format!("{:x}", Sha256::digest(format!("nova-session/{host}/{uid}")));
    format!("r:s{}:{uid}", &tag[..24])
}

pub fn shared_by(chat: &str, host: &str) -> bool {
    chat.rsplit_once(':').is_some_and(|(_, uid)| {
        is_valid_uuid_v7(uid)
            && (shared_session(host, uid) == chat || coding_session(host, uid) == chat)
    })
}

impl Store {
    pub fn shared_thread(&self, chat: &str) -> Result<Option<i64>> {
        if !chat.starts_with("r:") {
            return Ok(None);
        }
        let Some(uid) = self.kv(&format!("room:local:{chat}"))? else {
            return Ok(None);
        };
        Ok(self.room_by_uid(&uid)?.and_then(|r| r.thread_id))
    }

    pub fn shared_session_for(&self, thread: i64) -> Result<Option<String>> {
        let Some(room) = self.room_by_thread_id(thread)? else {
            return Ok(None);
        };
        self.kv(&format!("room:session:{}", room.room_uid))
    }

    /// A guest gets a local row of its own. A coding session never creates a channel.
    pub fn bind_shared_room(
        &self,
        chat: &str,
        host: &str,
        local: Option<i64>,
        title: &str,
    ) -> Result<i64> {
        let invalid = || rusqlite::Error::InvalidParameterName("Invalid room binding".into());
        if !shared_by(chat, host) {
            return Err(invalid());
        }
        if let Some(t) = self.shared_thread(chat)? {
            return if local.is_none_or(|id| id == t) {
                Ok(t)
            } else {
                Err(invalid())
            };
        }
        let tx = crate::store::Savepoint::new(&self.conn, "bind_shared_room")?;
        let coding = chat.starts_with("r:s");
        let thread = match local {
            Some(t) if coding => t,
            None if coding => self.create_thread(title, "shared", None)?,
            Some(t) => {
                let id = self.ensure_thread_chat(t).map_err(|_| invalid())?;
                if !self.chat_members(&id)?.iter().any(|m| m.id == "me") {
                    self.add_chat_member(&id, &crate::group::ChatMember::person("me", "You"))?;
                }
                t
            }
            None => self.create_channel(title, "You").map_err(|_| invalid())?[1..]
                .parse()
                .map_err(|_| invalid())?,
        };
        let uid = room_for_chat(self, &crate::groupchat::chat_id_of(thread))?.room_uid;
        if (!coding && local.is_some() && shared_session(host, &uid) != chat)
            || self.shared_session_for(thread)?.is_some()
        {
            return Err(invalid());
        }
        self.set_kv(&format!("room:local:{chat}"), &uid)?;
        self.set_kv(&format!("room:session:{uid}"), chat)?;
        tx.release()?;
        Ok(thread)
    }
}

/// The thread's room when `chat_id` is `n<id>` and that thread exists. Otherwise the peer-chat room.
pub fn room_for_chat(store: &Store, chat_id: &str) -> Result<RoomRecord> {
    if let Some(tid) = thread_chat_id(chat_id).or(store.shared_thread(chat_id)?) {
        if let Some(thread) = store.thread(tid)? {
            let kind = RoomKind::from_thread_kind(&thread.kind);
            return resolve_or_create_room(store, tid, None, kind, None, None);
        }
    }
    ensure_peer_room(store, chat_id)
}

fn ensure_peer_room(store: &Store, chat_id: &str) -> Result<RoomRecord> {
    let uid = peer_chat_room_uid(chat_id);
    if let Some(existing) = get_by_room_uid_conn(&store.conn, &uid)? {
        return Ok(existing);
    }
    let t = now();
    store.conn.execute(
        "INSERT OR IGNORE INTO rooms(room_uid, thread_id, kind, created_at, updated_at)
         VALUES(?1, NULL, ?2, ?3, ?3)",
        params![uid, RoomKind::Channel.as_str(), t],
    )?;
    get_by_room_uid_conn(&store.conn, &uid)?.ok_or_else(|| {
        rusqlite::Error::InvalidParameterName("peer chat room was not stored".into())
    })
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
            "SELECT tab_key, tab_kind, artifact_id, title, position, active
             FROM room_stage_tabs
             WHERE room_uid = ?1
             ORDER BY position ASC, tab_key ASC",
        )?;
        let rows = stmt
            .query_map([room_uid], |r| {
                Ok(StageTabRecord {
                    tab_key: r.get(0)?,
                    tab_kind: r.get(1)?,
                    artifact_id: r.get(2)?,
                    title: r.get(3)?,
                    position: r.get(4)?,
                    active: r.get::<_, i64>(5)? != 0,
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
            let artifact_id = match (&tab.artifact_id, tab.tab_kind.as_str()) {
                (Some(id), _) => Some(id.clone()),
                (None, "artifact") => Some(tab_artifact_id(&tx, room_uid, &tab.tab_key)?),
                (None, _) => None,
            };
            tx.execute(
                "INSERT INTO room_stage_tabs(room_uid, tab_key, tab_kind, artifact_id, title, position, active)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    room_uid,
                    &tab.tab_key,
                    &tab.tab_kind,
                    artifact_id,
                    &tab.title,
                    pos,
                    i64::from(tab.active)
                ],
            )?;
        }
        tx.commit()
    }
}

/// Columns of one materialized `room_summary` row, in insert order.
const SUMMARY_COLS: &str =
    "room_uid, state, last_preview, unread_count, waiting_count, failed_count, \
active_pilot_id, diff_added, diff_removed, pr_number, pr_state, subagent_count, updated_at";

/// How many characters of the newest text row `last_preview` keeps.
const PREVIEW_CHARS: usize = 140;

/// The columns of a room's summary row, as `row_to_summary` reads them, from `rooms AS r`.
macro_rules! room_summary_cols {
    () => {
        "SELECT r.room_uid, r.thread_id, r.kind, r.host_device_id, \
r.origin_device_id, r.settled_at, r.created_at, r.updated_at, s.state, s.last_preview, s.unread_count, \
s.waiting_count, s.failed_count, s.active_pilot_id, s.diff_added, s.diff_removed, s.pr_number, s.pr_state, \
s.subagent_count, s.updated_at FROM rooms AS r"
    };
}
/// One indexed read of `rooms` joined to `room_summary`. `rooms_updated` matches the order.
pub(crate) const LIST_ROOM_SUMMARIES_SQL: &str = concat!(
    room_summary_cols!(),
    " INDEXED BY rooms_updated JOIN room_summary AS s \
ON s.room_uid=r.room_uid ORDER BY r.updated_at DESC, r.room_uid ASC"
);
/// One thread's row of [`LIST_ROOM_SUMMARIES_SQL`], by `rooms.thread_id` (unique).
const THREAD_ROOM_SUMMARY_SQL: &str = concat!(
    room_summary_cols!(),
    " JOIN room_summary AS s ON s.room_uid=r.room_uid WHERE r.thread_id=?1"
);

/// Tables added after `rooms` / `room_stage_tabs` shipped at version 55. Keyed by `room_uid`, never `room_id`.
pub(crate) const SCHEMA_V55_SIDE: &str = r#"
CREATE TABLE IF NOT EXISTS room_members(
  room_uid TEXT NOT NULL REFERENCES rooms(room_uid) ON DELETE CASCADE,
  member_kind TEXT NOT NULL CHECK(member_kind IN ('person','pilot','agent')),
  member_id TEXT NOT NULL,
  role TEXT NOT NULL CHECK(role IN ('owner','member','guest')),
  added_by TEXT,
  added_at INTEGER NOT NULL,
  PRIMARY KEY(room_uid, member_kind, member_id)
);
CREATE TABLE IF NOT EXISTS room_events(
  event_id TEXT PRIMARY KEY,
  room_uid TEXT NOT NULL REFERENCES rooms(room_uid) ON DELETE CASCADE,
  seq INTEGER NOT NULL,
  author_kind TEXT NOT NULL,
  author_id TEXT NOT NULL,
  kind TEXT NOT NULL,
  payload_json TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  UNIQUE(room_uid, seq)
);
CREATE INDEX IF NOT EXISTS idx_room_events_room_seq ON room_events(room_uid, seq);
CREATE TABLE IF NOT EXISTS room_summary(
  room_uid TEXT PRIMARY KEY REFERENCES rooms(room_uid) ON DELETE CASCADE,
  state TEXT NOT NULL DEFAULT 'idle',
  last_preview TEXT NOT NULL DEFAULT '',
  unread_count INTEGER NOT NULL DEFAULT 0,
  waiting_count INTEGER NOT NULL DEFAULT 0,
  failed_count INTEGER NOT NULL DEFAULT 0,
  active_pilot_id TEXT,
  diff_added INTEGER NOT NULL DEFAULT 0,
  diff_removed INTEGER NOT NULL DEFAULT 0,
  pr_number INTEGER,
  pr_state TEXT,
  subagent_count INTEGER NOT NULL DEFAULT 0,
  updated_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS rooms_updated ON rooms(updated_at DESC, room_uid);
"#;

/// `owner`, `member` or `guest`. Anything else is not a role.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoomRole {
    Owner,
    Member,
    Guest,
}

impl RoomRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Member => "member",
            Self::Guest => "guest",
        }
    }

    /// Unknown text is not a role. Callers deny that the same way as a missing row.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "owner" => Some(Self::Owner),
            "member" => Some(Self::Member),
            "guest" => Some(Self::Guest),
            _ => None,
        }
    }

    pub fn can_write(self) -> bool {
        allows_room_write(Some(self))
    }
}

/// `None` and [`RoomRole::Guest`] deny a write. Owner and member allow one.
pub fn allows_room_write(role: Option<RoomRole>) -> bool {
    matches!(role, Some(RoomRole::Owner | RoomRole::Member))
}

/// One `rooms` row joined to its `room_summary` row. `updated_at` is the room's; `summary_updated_at` is the
/// summary's. Optional fields are omitted when null.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomSummaryRow {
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
    pub state: String,
    pub last_preview: String,
    pub unread_count: i64,
    pub waiting_count: i64,
    pub failed_count: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_pilot_id: Option<String>,
    pub diff_added: i64,
    pub diff_removed: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_number: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_state: Option<String>,
    pub subagent_count: i64,
    pub summary_updated_at: i64,
}

/// One appended `room_events` row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomEventRecord {
    pub event_id: String,
    pub room_uid: String,
    pub seq: i64,
    pub author_kind: String,
    pub author_id: String,
    pub kind: String,
    pub payload_json: String,
    pub created_at: i64,
}

/// One `room_members` row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomMemberRecord {
    pub room_uid: String,
    pub member_kind: String,
    pub member_id: String,
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added_by: Option<String>,
    pub added_at: i64,
}

/// A person, Pilot or agent copied from a `peers.db` chat roster.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedMember {
    pub member_kind: String,
    pub member_id: String,
    pub role: RoomRole,
}

fn bad_arg(what: &str) -> rusqlite::Error {
    rusqlite::Error::InvalidParameterName(what.into())
}

fn trimmed<'a>(value: &'a str, what: &'static str) -> Result<&'a str> {
    let value = value.trim();
    if value.is_empty() {
        Err(bad_arg(what))
    } else {
        Ok(value)
    }
}

fn member_kind_ok(kind: &str) -> Result<()> {
    if matches!(kind, "person" | "pilot" | "agent") {
        Ok(())
    } else {
        Err(bad_arg("room member kind must be person, pilot or agent"))
    }
}

/// Newest text body, or its `delta` when the body is a text event, cut to [`PREVIEW_CHARS`].
fn preview_expr(thread: &str) -> String {
    format!(
        "COALESCE((SELECT substr(CASE WHEN json_valid(m.body) AND json_extract(m.body,'$.type')='text' \
THEN COALESCE(json_extract(m.body,'$.delta'),'') ELSE m.body END,1,{PREVIEW_CHARS}) FROM messages m \
WHERE m.thread_id={thread} AND m.kind='text' ORDER BY m.id DESC LIMIT 1),'')"
    )
}

/// Text rows after the seen mark that are news: not the person's own words, and not a continuation of the
/// previous unread text from the same non-user author. `COALESCE` makes a missing `LAG` "not a continuation"
/// rather than unknown, which SQL would drop.
fn unread_window_expr(thread: &str) -> String {
    format!(
        "(SELECT COUNT(*) FROM (SELECT m.kind AS kind, m.role AS role, m.author AS author, \
LAG(m.kind) OVER (ORDER BY m.id) AS prev_kind, LAG(m.role) OVER (ORDER BY m.id) AS prev_role, \
LAG(m.author) OVER (ORDER BY m.id) AS prev_author FROM messages m WHERE m.thread_id={thread} \
AND m.id>(SELECT COALESCE((SELECT last_seen_id FROM thread_seen WHERE thread_id={thread}),0)) \
AND m.kind IN ('text','exit')) AS unread_rows WHERE kind='text' \
AND NOT (role='user' AND (author IS NULL OR author='me')) \
AND NOT COALESCE(role<>'user' AND prev_kind='text' AND prev_role<>'user' AND prev_author IS author, 0))"
    )
}

/// +1 when `NEW` is a new unread text row, else 0. Same rule as [`unread_window_expr`], one previous row.
fn unread_delta_expr() -> String {
    "CASE WHEN NEW.kind<>'text' THEN 0 \
WHEN NEW.id<=COALESCE((SELECT last_seen_id FROM thread_seen WHERE thread_id=NEW.thread_id),0) THEN 0 \
WHEN NEW.role='user' AND (NEW.author IS NULL OR NEW.author='me') THEN 0 \
WHEN NEW.role<>'user' AND COALESCE((SELECT p.kind='text' AND p.role<>'user' AND p.author IS NEW.author \
FROM messages p WHERE p.thread_id=NEW.thread_id AND p.id<NEW.id \
AND p.id>COALESCE((SELECT last_seen_id FROM thread_seen WHERE thread_id=NEW.thread_id),0) \
AND p.kind IN ('text','exit') ORDER BY p.id DESC LIMIT 1),0) THEN 0 ELSE 1 END"
        .to_string()
}

fn waiting_expr(thread: &str) -> String {
    format!(
        "COALESCE((SELECT COUNT(*) FROM held_approvals h WHERE h.thread_id={thread} AND h.state='pending'),0)"
    )
}

fn diff_expr(thread: &str, col: &str) -> String {
    format!("COALESCE((SELECT SUM(a.{col}) FROM artifacts a WHERE a.thread_id={thread}),0)")
}

fn pilot_expr(thread: &str) -> String {
    format!(
        "(SELECT COALESCE(json_extract(m.body,'$.pilot_uid'), json_extract(m.body,'$.id')) FROM messages m \
WHERE m.thread_id={thread} AND m.kind='teammate' AND json_valid(m.body) ORDER BY m.id DESC LIMIT 1)"
    )
}

fn subagent_expr(thread: &str) -> String {
    format!("COALESCE((SELECT COUNT(*) FROM threads c WHERE c.parent_id={thread}),0)")
}

fn pr_number_expr(pr: &str) -> String {
    format!(
        "CASE WHEN instr(IFNULL({pr},''),'/pull/')>0 AND substr({pr},instr({pr},'/pull/')+6) GLOB '[0-9]*' \
THEN CAST(substr({pr},instr({pr},'/pull/')+6) AS INTEGER) WHEN IFNULL({pr},'') GLOB '[0-9]*' \
THEN CAST({pr} AS INTEGER) ELSE NULL END"
    )
}

fn summary_values(room_uid: &str, thread_id: &str, updated_at: &str) -> String {
    format!(
        "{room_uid}, CASE WHEN t.settled_at IS NOT NULL THEN 'settled' WHEN t.status IS NOT NULL THEN t.status \
ELSE 'idle' END, {preview}, {unread}, {waiting}, CASE WHEN t.status='failed' THEN 1 ELSE 0 END, {pilot}, \
{added}, {removed}, {pr}, NULLIF(t.pr_state,''), {subs}, {updated_at}",
        preview = preview_expr(thread_id),
        unread = unread_window_expr(thread_id),
        waiting = waiting_expr(thread_id),
        pilot = pilot_expr(thread_id),
        added = diff_expr(thread_id, "added"),
        removed = diff_expr(thread_id, "removed"),
        pr = pr_number_expr("t.pr"),
        subs = subagent_expr(thread_id),
    )
}

fn update_summary(set_clause: &str, thread_expr: &str) -> String {
    format!(
        "UPDATE room_summary SET {set_clause} WHERE room_uid=(SELECT room_uid FROM rooms WHERE thread_id={thread_expr})"
    )
}

/// Triggers that keep `room_summary` current. Message triggers wait until a `rooms` row exists: an import writes
/// its lines before that row, and the room insert computes the summary from them.
fn side_triggers() -> String {
    let values = summary_values("NEW.room_uid", "NEW.thread_id", "NEW.updated_at");
    let preview_new = preview_expr("NEW.thread_id");
    let preview_old = preview_expr("OLD.thread_id");
    let unread_new = unread_window_expr("NEW.thread_id");
    let unread_old = unread_window_expr("OLD.thread_id");
    let pilot_old = pilot_expr("OLD.thread_id");
    let delta = unread_delta_expr();
    let waiting_new = waiting_expr("NEW.thread_id");
    let waiting_old = waiting_expr("OLD.thread_id");
    let added_new = diff_expr("NEW.thread_id", "added");
    let removed_new = diff_expr("NEW.thread_id", "removed");
    let added_old = diff_expr("OLD.thread_id", "added");
    let removed_old = diff_expr("OLD.thread_id", "removed");
    let pr_new = pr_number_expr("NEW.pr");
    format!(
        "
CREATE TRIGGER IF NOT EXISTS rooms_summary_ai
AFTER INSERT ON rooms
BEGIN
  INSERT OR IGNORE INTO room_summary({SUMMARY_COLS})
  SELECT {values}
  FROM (SELECT 1) AS seed
  LEFT JOIN threads t ON t.id=NEW.thread_id;
END;
CREATE TRIGGER IF NOT EXISTS messages_room_summary_ai
AFTER INSERT ON messages
WHEN EXISTS(SELECT 1 FROM rooms WHERE thread_id=NEW.thread_id)
BEGIN
  {msg_ins};
END;
CREATE TRIGGER IF NOT EXISTS messages_room_summary_au
AFTER UPDATE OF body ON messages
WHEN EXISTS(SELECT 1 FROM rooms WHERE thread_id=NEW.thread_id)
BEGIN
  {msg_body};
END;
CREATE TRIGGER IF NOT EXISTS messages_room_summary_ad
AFTER DELETE ON messages
WHEN EXISTS(SELECT 1 FROM rooms WHERE thread_id=OLD.thread_id)
BEGIN
  {msg_del};
END;
CREATE TRIGGER IF NOT EXISTS thread_seen_room_summary_ai
AFTER INSERT ON thread_seen
BEGIN
  {seen};
END;
CREATE TRIGGER IF NOT EXISTS thread_seen_room_summary_au
AFTER UPDATE ON thread_seen
BEGIN
  {seen_up};
END;
CREATE TRIGGER IF NOT EXISTS held_approvals_room_summary_ai
AFTER INSERT ON held_approvals
WHEN NEW.thread_id IS NOT NULL
BEGIN
  {hold_ins};
END;
CREATE TRIGGER IF NOT EXISTS held_approvals_room_summary_au
AFTER UPDATE OF state, thread_id ON held_approvals
BEGIN
  {hold_up};
  {hold_old};
END;
CREATE TRIGGER IF NOT EXISTS held_approvals_room_summary_ad
AFTER DELETE ON held_approvals
WHEN OLD.thread_id IS NOT NULL
BEGIN
  {hold_del};
END;
CREATE TRIGGER IF NOT EXISTS artifacts_room_summary_ai
AFTER INSERT ON artifacts
BEGIN
  {art_ins};
END;
CREATE TRIGGER IF NOT EXISTS artifacts_room_summary_au
AFTER UPDATE OF added, removed ON artifacts
BEGIN
  {art_up};
END;
CREATE TRIGGER IF NOT EXISTS artifacts_room_summary_ad
AFTER DELETE ON artifacts
BEGIN
  {art_del};
END;
CREATE TRIGGER IF NOT EXISTS threads_room_summary_au
AFTER UPDATE OF status, settled_at, pr, pr_state ON threads
BEGIN
  {thread_up};
END;
CREATE TRIGGER IF NOT EXISTS threads_room_summary_sub_ai
AFTER INSERT ON threads
WHEN NEW.parent_id IS NOT NULL
BEGIN
  {sub_ins};
END;
CREATE TRIGGER IF NOT EXISTS threads_room_summary_sub_ad
AFTER DELETE ON threads
WHEN OLD.parent_id IS NOT NULL
BEGIN
  {sub_del};
END;
",
        msg_ins = update_summary(
            &format!(
                "last_preview={preview_new}, unread_count=unread_count+({delta}), \
active_pilot_id=CASE WHEN NEW.kind='teammate' AND json_valid(NEW.body) THEN \
COALESCE(json_extract(NEW.body,'$.pilot_uid'), json_extract(NEW.body,'$.id'), active_pilot_id) \
ELSE active_pilot_id END, updated_at=NEW.created_at"
            ),
            "NEW.thread_id",
        ),
        msg_body = update_summary(
            &format!("last_preview={preview_new}, updated_at=NEW.created_at"),
            "NEW.thread_id",
        ),
        msg_del = update_summary(
            &format!(
                "last_preview={preview_old}, unread_count={unread_old}, active_pilot_id={pilot_old}, \
updated_at=OLD.created_at"
            ),
            "OLD.thread_id",
        ),
        seen = update_summary(
            &format!("unread_count={unread_new}, updated_at=NEW.seen_at"),
            "NEW.thread_id",
        ),
        seen_up = update_summary(
            &format!("unread_count={unread_new}, updated_at=NEW.seen_at"),
            "NEW.thread_id",
        ),
        hold_ins = update_summary(
            &format!("waiting_count={waiting_new}, updated_at=NEW.asked_at"),
            "NEW.thread_id",
        ),
        hold_up = update_summary(
            &format!("waiting_count={waiting_new}, updated_at=NEW.asked_at"),
            "NEW.thread_id",
        ),
        hold_old = update_summary(
            &format!("waiting_count={waiting_old}"),
            "OLD.thread_id",
        )
        .replace(
            "WHERE room_uid=",
            "WHERE OLD.thread_id IS NOT NEW.thread_id AND room_uid=",
        ),
        hold_del = update_summary(
            &format!("waiting_count={waiting_old}, updated_at=OLD.asked_at"),
            "OLD.thread_id",
        ),
        art_ins = update_summary(
            &format!("diff_added={added_new}, diff_removed={removed_new}, updated_at=NEW.created_at"),
            "NEW.thread_id",
        ),
        art_up = update_summary(
            &format!("diff_added={added_new}, diff_removed={removed_new}, updated_at=NEW.created_at"),
            "NEW.thread_id",
        ),
        art_del = update_summary(
            &format!("diff_added={added_old}, diff_removed={removed_old}, updated_at=OLD.created_at"),
            "OLD.thread_id",
        ),
        thread_up = update_summary(
            &format!(
                "state=CASE WHEN NEW.settled_at IS NOT NULL THEN 'settled' ELSE NEW.status END, \
failed_count=CASE WHEN NEW.status='failed' THEN 1 ELSE 0 END, pr_number={pr_new}, \
pr_state=NULLIF(NEW.pr_state,''), updated_at=NEW.updated_at"
            ),
            "NEW.id",
        ),
        sub_ins = update_summary(
            "subagent_count=subagent_count+1, updated_at=NEW.created_at",
            "NEW.parent_id",
        ),
        sub_del = update_summary(
            "subagent_count=CASE WHEN subagent_count>0 THEN subagent_count-1 ELSE 0 END",
            "OLD.parent_id",
        ),
    )
}

fn row_to_summary(r: &rusqlite::Row<'_>) -> Result<RoomSummaryRow> {
    let kind_raw: String = r.get(2)?;
    Ok(RoomSummaryRow {
        room_uid: r.get(0)?,
        thread_id: r.get(1)?,
        kind: RoomKind::parse(&kind_raw).unwrap_or(RoomKind::CodeThread),
        host_device_id: r.get(3)?,
        origin_device_id: r.get(4)?,
        settled_at: r.get(5)?,
        created_at: r.get(6)?,
        updated_at: r.get(7)?,
        state: r.get(8)?,
        last_preview: r.get(9)?,
        unread_count: r.get(10)?,
        waiting_count: r.get(11)?,
        failed_count: r.get(12)?,
        active_pilot_id: r.get(13)?,
        diff_added: r.get(14)?,
        diff_removed: r.get(15)?,
        pr_number: r.get(16)?,
        pr_state: r.get(17)?,
        subagent_count: r.get(18)?,
        summary_updated_at: r.get(19)?,
    })
}

/// One summary per room that lacks one. Returns how many rows were inserted.
pub(crate) fn backfill_summaries_conn(conn: &Connection) -> Result<usize> {
    let values = summary_values("r.room_uid", "r.thread_id", "r.updated_at");
    conn.execute(
        &format!(
            "INSERT INTO room_summary({SUMMARY_COLS}) SELECT {values} FROM rooms r \
LEFT JOIN threads t ON t.id=r.thread_id \
WHERE NOT EXISTS (SELECT 1 FROM room_summary s WHERE s.room_uid=r.room_uid)"
        ),
        [],
    )
}

const SIDE_OBJECTS: &[(&str, &str)] = &[
    ("table", "room_members"),
    ("table", "room_events"),
    ("table", "room_summary"),
    ("index", "idx_room_events_room_seq"),
    ("index", "rooms_updated"),
];

/// Names of every trigger [`side_triggers`] installs. The open check reads these and writes nothing when each exists.
const SIDE_TRIGGER_NAMES: &[&str] = &[
    "rooms_summary_ai",
    "messages_room_summary_ai",
    "messages_room_summary_au",
    "messages_room_summary_ad",
    "thread_seen_room_summary_ai",
    "thread_seen_room_summary_au",
    "held_approvals_room_summary_ai",
    "held_approvals_room_summary_au",
    "held_approvals_room_summary_ad",
    "artifacts_room_summary_ai",
    "artifacts_room_summary_au",
    "artifacts_room_summary_ad",
    "threads_room_summary_au",
    "threads_room_summary_sub_ai",
    "threads_room_summary_sub_ad",
];

/// True when the side tables, indexes, summary triggers, and one summary per room are already stored.
/// Reads only: an `INSERT` takes the write lock even when it inserts nothing.
fn v55_side_current(conn: &Connection) -> Result<bool> {
    {
        let mut object = conn.prepare("SELECT 1 FROM sqlite_master WHERE type=?1 AND name=?2")?;
        for &(kind, name) in SIDE_OBJECTS {
            if !object.exists(params![kind, name])? {
                return Ok(false);
            }
        }
    }
    {
        let mut trigger =
            conn.prepare("SELECT 1 FROM sqlite_master WHERE type='trigger' AND name=?1")?;
        for &name in SIDE_TRIGGER_NAMES {
            if !trigger.exists([name])? {
                return Ok(false);
            }
        }
    }
    let gap: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM rooms r WHERE NOT EXISTS (\
            SELECT 1 FROM room_summary s WHERE s.room_uid=r.room_uid))",
        [],
        |r| r.get(0),
    )?;
    Ok(!gap)
}

/// Side tables, their triggers, and a summary for every room. When those are already present this only
/// reads, so an up-to-date store opens while another connection holds the write lock. A missing object or
/// summary is created and the gap is filled.
pub(crate) fn ensure_v55_side(conn: &Connection) -> Result<()> {
    if v55_side_current(conn)? {
        return Ok(());
    }
    conn.execute_batch(SCHEMA_V55_SIDE)?;
    conn.execute_batch(&side_triggers())?;
    backfill_summaries_conn(conn)?;
    Ok(())
}

impl Store {
    /// Every room with its summary, one indexed join, newest room activity first. Does not write.
    pub fn list_room_summaries(&self) -> Result<Vec<RoomSummaryRow>> {
        let mut stmt = self.conn.prepare(LIST_ROOM_SUMMARIES_SQL)?;
        let rows = stmt.query_map([], row_to_summary)?.collect();
        rows
    }

    /// Thread `thread_id`'s row of [`Store::list_room_summaries`], without reading every room's.
    pub fn room_summary_of_thread(&self, thread_id: i64) -> Result<Option<RoomSummaryRow>> {
        self.conn
            .prepare_cached(THREAD_ROOM_SUMMARY_SQL)?
            .query_row([thread_id], row_to_summary)
            .optional()
    }

    /// Insert summaries for rooms that lack one. A second call inserts nothing.
    pub fn backfill_room_summaries(&self) -> Result<usize> {
        backfill_summaries_conn(&self.conn)
    }

    /// The member's role, or `None` when there is no grant. `None` denies: a blank id, an unknown kind, a missing
    /// row, and a stored role outside owner/member/guest all come back as `None`.
    pub fn room_member_role(
        &self,
        room_uid: &str,
        member_kind: &str,
        member_id: &str,
    ) -> Result<Option<RoomRole>> {
        let room_uid = room_uid.trim();
        let member_kind = member_kind.trim();
        let member_id = member_id.trim();
        if room_uid.is_empty() || member_kind.is_empty() || member_id.is_empty() {
            return Ok(None);
        }
        if !matches!(member_kind, "person" | "pilot" | "agent") {
            return Ok(None);
        }
        let role: Option<String> = self
            .conn
            .query_row(
                "SELECT role FROM room_members WHERE room_uid=?1 AND member_kind=?2 AND member_id=?3",
                params![room_uid, member_kind, member_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(role.as_deref().and_then(RoomRole::parse))
    }

    /// Grant or replace `role` on `(room, kind, id)`. Empty ids and unknown kinds are refused.
    pub fn add_room_member(
        &self,
        room_uid: &str,
        member_kind: &str,
        member_id: &str,
        role: RoomRole,
        added_by: Option<&str>,
    ) -> Result<()> {
        let room_uid = trimmed(room_uid, "room member needs a room")?;
        let member_kind = trimmed(member_kind, "room member needs a kind")?;
        let member_id = trimmed(member_id, "room member needs an id")?;
        member_kind_ok(member_kind)?;
        let added_by = added_by.map(str::trim).filter(|s| !s.is_empty());
        self.conn.execute(
            "INSERT INTO room_members(room_uid, member_kind, member_id, role, added_by, added_at)
             VALUES(?1,?2,?3,?4,?5,?6)
             ON CONFLICT(room_uid, member_kind, member_id) DO UPDATE SET
               role=excluded.role, added_by=excluded.added_by, added_at=excluded.added_at",
            params![
                room_uid,
                member_kind,
                member_id,
                role.as_str(),
                added_by,
                now()
            ],
        )?;
        Ok(())
    }

    /// Append one event. `seq` is one past the room's current max, in the same transaction.
    pub fn append_room_event(
        &self,
        room_uid: &str,
        author_kind: &str,
        author_id: &str,
        kind: &str,
        payload_json: &str,
    ) -> Result<RoomEventRecord> {
        let room_uid = trimmed(room_uid, "room event needs a room")?.to_string();
        let author_kind = trimmed(author_kind, "room event needs an author kind")?.to_string();
        let author_id = trimmed(author_id, "room event needs an author")?.to_string();
        let kind = trimmed(kind, "room event needs a kind")?.to_string();
        let tx = self.conn.unchecked_transaction()?;
        let seq: i64 = tx.query_row(
            "SELECT COALESCE(MAX(seq),0)+1 FROM room_events WHERE room_uid=?1",
            [&room_uid],
            |r| r.get(0),
        )?;
        let event_id = new_id().to_hyphenated();
        let created_at = now();
        tx.execute(
            "INSERT INTO room_events(event_id, room_uid, seq, author_kind, author_id, kind, payload_json, created_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                &event_id,
                &room_uid,
                seq,
                &author_kind,
                &author_id,
                &kind,
                payload_json,
                created_at
            ],
        )?;
        tx.commit()?;
        Ok(RoomEventRecord {
            event_id,
            room_uid,
            seq,
            author_kind,
            author_id,
            kind,
            payload_json: payload_json.to_string(),
            created_at,
        })
    }

    /// Insert the event when no row in this room already carries `payload_json.message_id`.
    /// `message_id` is text and must be that same field. A repeat returns `None`.
    pub fn append_room_event_once(
        &self,
        room_uid: &str,
        author_kind: &str,
        author_id: &str,
        kind: &str,
        message_id: &str,
        payload_json: &str,
    ) -> Result<Option<RoomEventRecord>> {
        let message_id = trimmed(message_id, "room event needs a message id")?;
        let payload: serde_json::Value = serde_json::from_str(payload_json)
            .map_err(|_| bad_arg("room event payload is not json"))?;
        if payload.get("message_id").and_then(|v| v.as_str()) != Some(message_id) {
            return Err(bad_arg("room event payload message_id does not match"));
        }
        let room_uid = trimmed(room_uid, "room event needs a room")?.to_string();
        let author_kind = trimmed(author_kind, "room event needs an author kind")?.to_string();
        let author_id = trimmed(author_id, "room event needs an author")?.to_string();
        let kind = trimmed(kind, "room event needs a kind")?.to_string();
        let message_id = message_id.to_string();
        let tx = self.conn.unchecked_transaction()?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM room_events WHERE room_uid=?1 AND json_valid(payload_json) \
             AND json_extract(payload_json,'$.message_id')=?2)",
            params![room_uid, message_id],
            |r| r.get(0),
        )?;
        if exists {
            tx.commit()?;
            return Ok(None);
        }
        let seq: i64 = tx.query_row(
            "SELECT COALESCE(MAX(seq),0)+1 FROM room_events WHERE room_uid=?1",
            [&room_uid],
            |r| r.get(0),
        )?;
        let event_id = new_id().to_hyphenated();
        let created_at = now();
        tx.execute(
            "INSERT INTO room_events(event_id, room_uid, seq, author_kind, author_id, kind, payload_json, created_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                &event_id,
                &room_uid,
                seq,
                &author_kind,
                &author_id,
                &kind,
                payload_json,
                created_at
            ],
        )?;
        tx.commit()?;
        Ok(Some(RoomEventRecord {
            event_id,
            room_uid,
            seq,
            author_kind,
            author_id,
            kind,
            payload_json: payload_json.to_string(),
            created_at,
        }))
    }

    /// The owner's user line `text` in `thread_id`, once. The message id is that `messages` row.
    /// No thread, or no matching user text row, writes nothing.
    pub fn log_owner_thread_message(&self, thread_id: i64, text: &str) -> Result<bool> {
        if text.trim().is_empty() {
            return Ok(false);
        }
        let Some(thread) = self.thread(thread_id)? else {
            return Ok(false);
        };
        let row: Option<(i64, Option<String>)> = self
            .conn
            .query_row(
                "SELECT id, author FROM messages WHERE thread_id=?1 AND role='user' AND kind='text' AND body=?2 \
                 ORDER BY id DESC LIMIT 1",
                params![thread_id, text],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((id, author)) = row else {
            return Ok(false);
        };
        let author_id = match author {
            Some(id) if !id.trim().is_empty() => id,
            _ => "me".to_string(),
        };
        let kind = RoomKind::from_thread_kind(&thread.kind);
        let room = resolve_or_create_room(self, thread_id, None, kind, None, None)?;
        let message_id = id.to_string();
        let payload = serde_json::json!({ "message_id": message_id, "text": text }).to_string();
        Ok(self
            .append_room_event_once(
                &room.room_uid,
                "person",
                &author_id,
                "message",
                &message_id,
                &payload,
            )?
            .is_some())
    }

    /// A line `from` sent in peer chat `chat_id`, delivered here: one `message` event in that chat's room (an `n<id>`
    /// chat's thread room), keyed `peer:<host_seq>` so a second delivery writes nothing. A blank line writes nothing.
    pub fn log_peer_chat_message(
        &self,
        chat_id: &str,
        host_seq: u64,
        from: &str,
        text: &str,
    ) -> Result<bool> {
        let chat_id = trimmed(chat_id, "room message needs a chat")?;
        let from = trimmed(from, "room message needs a sender")?;
        if text.trim().is_empty() {
            return Ok(false);
        }
        let room = room_for_chat(self, chat_id)?;
        let message_id = format!("peer:{host_seq}");
        let payload = serde_json::json!({
            "message_id": message_id,
            "host_seq": host_seq,
            "text": text,
        })
        .to_string();
        Ok(self
            .append_room_event_once(
                &room.room_uid,
                "person",
                from,
                "message",
                &message_id,
                &payload,
            )?
            .is_some())
    }

    /// The Pilot's finished reply to the newest prompt in `thread_id` as one `message` event in the thread's room, by
    /// the row's author (a Pilot kept in a room) or the thread's agent. Keyed `reply:<id>` by the reply's newest row,
    /// which a fold keeps, so a replayed turn end, a second ask or a restart writes nothing. No words since the prompt
    /// write nothing. Called where a turn ends: a run's `done` or `exit`, a kept Pilot's `done`, a remote receipt.
    pub fn log_pilot_reply(&self, thread_id: i64) -> Result<bool> {
        let row: Option<(i64, Option<String>)> = self
            .conn
            .query_row(
                "SELECT id, author FROM messages WHERE thread_id=?1 AND role='agent' AND kind='text' AND id>COALESCE(
                   (SELECT MAX(id) FROM messages WHERE thread_id=?1 AND role='user' AND kind='text'),0)
                 ORDER BY id DESC LIMIT 1",
                [thread_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((id, author)) = row else {
            return Ok(false);
        };
        let Some(text) = self
            .last_answer(thread_id)?
            .filter(|t| !t.trim().is_empty())
        else {
            return Ok(false);
        };
        let Some(thread) = self.thread(thread_id)? else {
            return Ok(false);
        };
        let author_id = author
            .filter(|a| !a.trim().is_empty())
            .unwrap_or_else(|| thread.agent.clone());
        self.log_pilot_line(&thread, id, &author_id, &text)
    }

    /// Pilot `author_id`'s line `text` (message row `id`) in `thread_id`'s room, once: a line a Pilot posts to a group
    /// chat with its thread tool.
    pub(crate) fn log_pilot_post(
        &self,
        thread_id: i64,
        id: i64,
        author_id: &str,
        text: &str,
    ) -> Result<bool> {
        let Some(thread) = self.thread(thread_id)? else {
            return Ok(false);
        };
        self.log_pilot_line(&thread, id, author_id, text)
    }

    fn log_pilot_line(
        &self,
        thread: &crate::store::Thread,
        id: i64,
        author_id: &str,
        text: &str,
    ) -> Result<bool> {
        let kind = RoomKind::from_thread_kind(&thread.kind);
        let room = resolve_or_create_room(self, thread.id, None, kind, None, None)?;
        let message_id = format!("reply:{id}");
        let payload = serde_json::json!({ "message_id": message_id, "text": text }).to_string();
        Ok(self
            .append_room_event_once(
                &room.room_uid,
                "pilot",
                author_id,
                "message",
                &message_id,
                &payload,
            )?
            .is_some())
    }

    /// One guest row and one invite event for this person in this chat. A repeat writes nothing new.
    pub fn log_chat_invite(
        &self,
        chat_id: &str,
        member_id: &str,
        name: &str,
        invited_by: &str,
    ) -> Result<bool> {
        let chat_id = trimmed(chat_id, "room invite needs a chat")?.to_string();
        let member_id = trimmed(member_id, "room invite needs a member")?.to_string();
        let invited_by = trimmed(invited_by, "room invite needs an inviter")?.to_string();
        let room = room_for_chat(self, &chat_id)?;
        self.add_room_member(
            &room.room_uid,
            "person",
            &member_id,
            RoomRole::Guest,
            Some(&invited_by),
        )?;
        let message_id = format!("invite:{member_id}");
        let payload = serde_json::json!({
            "message_id": message_id,
            "member_id": member_id,
            "name": name.trim(),
        })
        .to_string();
        Ok(self
            .append_room_event_once(
                &room.room_uid,
                "person",
                &invited_by,
                "invite",
                &message_id,
                &payload,
            )?
            .is_some())
    }

    /// One member row and one `join` event for a Pilot `by` added to this chat. A repeat writes nothing new.
    pub fn log_pilot_join(
        &self,
        chat_id: &str,
        member_id: &str,
        name: &str,
        by: &str,
    ) -> Result<bool> {
        let chat_id = trimmed(chat_id, "room join needs a chat")?.to_string();
        let member_id = trimmed(member_id, "room join needs a member")?.to_string();
        let by = trimmed(by, "room join needs who added it")?.to_string();
        let room = room_for_chat(self, &chat_id)?;
        self.add_room_member(
            &room.room_uid,
            "pilot",
            &member_id,
            RoomRole::Member,
            Some(&by),
        )?;
        let message_id = format!("join:{member_id}");
        let payload = serde_json::json!({
            "message_id": message_id,
            "member_id": member_id,
            "name": name.trim(),
        })
        .to_string();
        Ok(self
            .append_room_event_once(&room.room_uid, "person", &by, "join", &message_id, &payload)?
            .is_some())
    }

    /// The invited person accepted: their guest row becomes `member`. No new event, and no row is created.
    pub fn promote_chat_invite(&self, chat_id: &str, member_id: &str) -> Result<()> {
        let Some(room) = chat_room(self, chat_id)? else {
            return Ok(());
        };
        let member_id = member_id.trim();
        if member_id.is_empty() {
            return Ok(());
        }
        if self
            .room_member_role(&room.room_uid, "person", member_id)?
            .is_none()
        {
            return Ok(());
        }
        self.conn.execute(
            "UPDATE room_members SET role=?3 WHERE room_uid=?1 AND member_kind='person' AND member_id=?2",
            params![room.room_uid, member_id, RoomRole::Member.as_str()],
        )?;
        Ok(())
    }

    /// One room for `chat_id`, plus its members. The room is new only the first time.
    pub fn import_peer_chat(&self, chat_id: &str, members: &[ImportedMember]) -> Result<bool> {
        let chat_id = trimmed(chat_id, "peer chat needs an id")?;
        let (fresh, room) = if self.shared_thread(chat_id)?.is_some() {
            (false, room_for_chat(self, chat_id)?)
        } else {
            let fresh = get_by_room_uid_conn(&self.conn, &peer_chat_room_uid(chat_id))?.is_none();
            (fresh, ensure_peer_room(self, chat_id)?)
        };
        for member in members {
            let kind = member.member_kind.trim();
            let id = member.member_id.trim();
            if kind.is_empty() || id.is_empty() {
                continue;
            }
            self.add_room_member(&room.room_uid, kind, id, member.role, None)?;
        }
        Ok(fresh)
    }

    /// Events in `seq` order.
    pub fn room_events(&self, room_uid: &str) -> Result<Vec<RoomEventRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT event_id, room_uid, seq, author_kind, author_id, kind, payload_json, created_at \
             FROM room_events WHERE room_uid=?1 ORDER BY seq",
        )?;
        let rows = stmt
            .query_map([room_uid], |r| {
                Ok(RoomEventRecord {
                    event_id: r.get(0)?,
                    room_uid: r.get(1)?,
                    seq: r.get(2)?,
                    author_kind: r.get(3)?,
                    author_id: r.get(4)?,
                    kind: r.get(5)?,
                    payload_json: r.get(6)?,
                    created_at: r.get(7)?,
                })
            })?
            .collect();
        rows
    }

    /// Members of one room, ordered by kind then id.
    pub fn room_member_rows(&self, room_uid: &str) -> Result<Vec<RoomMemberRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT room_uid, member_kind, member_id, role, added_by, added_at \
             FROM room_members WHERE room_uid=?1 ORDER BY member_kind, member_id",
        )?;
        let rows = stmt
            .query_map([room_uid], |r| {
                Ok(RoomMemberRecord {
                    room_uid: r.get(0)?,
                    member_kind: r.get(1)?,
                    member_id: r.get(2)?,
                    role: r.get(3)?,
                    added_by: r.get(4)?,
                    added_at: r.get(5)?,
                })
            })?
            .collect();
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::is_valid_uuid_v7;
    use crate::store::Store;
    use rusqlite::params;

    /// A Pilot added to a channel is a member of the chat and of its room, and one `join` event in the room's log
    /// says who added it; adding it again writes nothing new. A teammate the store does not hold adds nothing.
    #[test]
    fn a_pilot_added_to_a_chat_joins_its_room_once() {
        let store = Store::memory_db().expect("memory store");
        let mate: crate::teammates::Teammate = serde_json::from_value(
            serde_json::json!({ "id": "scout", "name": "Scout", "agent": "claude" }),
        )
        .unwrap();
        store.put_teammate(&mate).unwrap();
        store.create_chat("c1", "launch").unwrap();
        assert!(store
            .add_chat_teammate("c1", "nobody", "me")
            .unwrap()
            .is_none());
        let room = peer_chat_room_uid("c1");
        assert!(
            store.room_events(&room).unwrap().is_empty(),
            "control: nothing logged for nobody"
        );
        let m = store
            .add_chat_teammate("c1", "scout", "me")
            .unwrap()
            .expect("the Pilot joins");
        assert_eq!((m.id.as_str(), m.name.as_str()), ("mate:scout", "Scout"));
        assert!(store
            .chat_members("c1")
            .unwrap()
            .iter()
            .any(|x| x.id == "mate:scout"));
        store.add_chat_teammate("c1", "scout", "me").unwrap();
        let events = store.room_events(&room).unwrap();
        assert_eq!(events.len(), 1, "one join, however often it is added");
        assert_eq!(
            (
                events[0].kind.as_str(),
                events[0].author_kind.as_str(),
                events[0].author_id.as_str()
            ),
            ("join", "person", "me")
        );
        let payload: serde_json::Value = serde_json::from_str(&events[0].payload_json).unwrap();
        assert_eq!(
            (
                payload["message_id"].as_str(),
                payload["member_id"].as_str(),
                payload["name"].as_str()
            ),
            (Some("join:mate:scout"), Some("mate:scout"), Some("Scout"))
        );
        let members = store.room_member_rows(&room).unwrap();
        assert_eq!(members.len(), 1);
        assert_eq!(
            (
                members[0].member_kind.as_str(),
                members[0].member_id.as_str(),
                members[0].role.as_str(),
                members[0].added_by.as_deref()
            ),
            ("pilot", "mate:scout", "member", Some("me"))
        );
    }

    /// A friend's delivered line in a peer chat is one `message` event in that chat's room, keyed by its host
    /// sequence: a second delivery of the same line writes nothing, and an `n<id>` chat logs into its thread's room.
    #[test]
    fn a_friends_delivered_line_is_one_room_event_once() {
        let store = Store::memory_db().expect("memory store");
        assert!(store
            .log_peer_chat_message("c1", 7, "bo", "hi all")
            .unwrap());
        assert!(!store
            .log_peer_chat_message("c1", 7, "bo", "hi all")
            .unwrap());
        assert!(store.log_peer_chat_message("c1", 8, "bo", "again").unwrap());
        let room = peer_chat_room_uid("c1");
        let events = store.room_events(&room).unwrap();
        assert_eq!(events.len(), 2, "{events:?}");
        assert_eq!(events[0].kind, "message");
        assert_eq!(events[0].author_kind, "person");
        assert_eq!(events[0].author_id, "bo");
        let payload: serde_json::Value = serde_json::from_str(&events[0].payload_json).unwrap();
        assert_eq!(payload["text"], "hi all");
        assert_eq!(payload["host_seq"], 7);

        let t = store.create_thread("Shared", "claude", None).unwrap();
        assert!(store
            .log_peer_chat_message(&format!("n{t}"), 1, "bo", "in the thread")
            .unwrap());
        let thread_room = store
            .room_by_thread_id(t)
            .unwrap()
            .expect("the thread's room");
        assert_eq!(store.room_events(&thread_room.room_uid).unwrap().len(), 1);

        assert!(
            !store.log_peer_chat_message("c1", 9, "bo", "   ").unwrap(),
            "a blank line writes nothing"
        );
        assert!(
            store.log_peer_chat_message("c1", 10, " ", "x").is_err(),
            "a line needs its sender"
        );
    }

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

        // Schema 56 checks `tab_kind` against the Stage's kinds, so a page tab is `artifact` (the kind the app writes);
        // `page` and `html` were free text before and are refused now. The tab names its artifact by a given id.
        let tabs = vec![
            StageTabRecord {
                tab_key: "artifact:page-1".into(),
                tab_kind: "artifact".into(),
                artifact_id: Some(crate::ids::ArtifactId::new().0),
                title: "Plan".into(),
                position: 0,
                active: false,
            },
            StageTabRecord {
                tab_key: "artifact:page-2".into(),
                tab_kind: "artifact".into(),
                artifact_id: Some(crate::ids::ArtifactId::new().0),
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

    fn summary_of(store: &Store, thread_id: i64) -> RoomSummaryRow {
        store
            .list_room_summaries()
            .expect("list")
            .into_iter()
            .find(|r| r.thread_id == Some(thread_id))
            .expect("summary for thread")
    }

    fn insert_line(
        store: &Store,
        thread_id: i64,
        role: &str,
        kind: &str,
        body: &str,
        author: Option<&str>,
    ) {
        store
            .conn
            .execute(
                "INSERT INTO messages(thread_id,role,kind,body,author,created_at) VALUES(?1,?2,?3,?4,?5,?6)",
                params![thread_id, role, kind, body, author, crate::store::now()],
            )
            .expect("insert message");
    }

    #[test]
    fn room_v55_member_role_none_denies() {
        assert!(RoomRole::parse("admin").is_none());
        assert!(!allows_room_write(None));
        assert!(!allows_room_write(Some(RoomRole::Guest)));
        assert!(allows_room_write(Some(RoomRole::Owner)));
        assert!(allows_room_write(Some(RoomRole::Member)));
        assert!(!RoomRole::Guest.can_write());

        let store = Store::memory_db().expect("memory store");
        let tid = store
            .create_thread("Members", "claude", None)
            .expect("thread");
        let uid = store
            .room_by_thread_id(tid)
            .expect("lookup")
            .expect("room")
            .room_uid;

        assert_eq!(
            store
                .room_member_role(&uid, "person", "missing")
                .expect("lookup"),
            None
        );
        assert!(!allows_room_write(
            store
                .room_member_role(&uid, "person", "missing")
                .expect("lookup")
        ));
        assert_eq!(
            store
                .room_member_role("", "person", "ana")
                .expect("blank room"),
            None
        );
        assert_eq!(
            store
                .room_member_role(&uid, "person", "  ")
                .expect("blank id"),
            None
        );
        assert_eq!(
            store
                .room_member_role(&uid, "Person", "ana")
                .expect("wrong case"),
            None
        );
        assert_eq!(
            store
                .room_member_role(&uid, "stranger", "ana")
                .expect("unknown kind"),
            None
        );
        assert!(store
            .add_room_member("no-such-room", "person", "ana", RoomRole::Owner, None)
            .is_err());
        assert_eq!(
            store
                .room_member_role("no-such-room", "person", "ana")
                .expect("still none"),
            None
        );

        store
            .add_room_member(&uid, " person ", " ana ", RoomRole::Guest, Some(" "))
            .expect("grant guest");
        assert_eq!(
            store
                .room_member_role(&uid, "person", "ana")
                .expect("guest"),
            Some(RoomRole::Guest)
        );
        assert!(!allows_room_write(
            store
                .room_member_role(&uid, "person", "ana")
                .expect("guest")
        ));
        store
            .add_room_member(&uid, "person", "ana", RoomRole::Owner, Some("sam"))
            .expect("promote");
        assert_eq!(
            store
                .room_member_role(&uid, "person", "ana")
                .expect("owner"),
            Some(RoomRole::Owner)
        );
        let n: i64 = store
            .conn
            .query_row(
                "SELECT COUNT(*) FROM room_members WHERE room_uid=?1",
                [&uid],
                |r| r.get(0),
            )
            .expect("count");
        assert_eq!(
            n, 1,
            "re-grant replaces the role, it does not add a second row"
        );

        assert!(store
            .conn
            .execute(
                "INSERT INTO room_members(room_uid, member_kind, member_id, role, added_at) VALUES(?1,'person','x','admin',1)",
                [&uid],
            )
            .is_err());
        assert!(store
            .conn
            .execute(
                "INSERT INTO room_members(room_uid, member_kind, member_id, role, added_at) VALUES(?1,'bot','x','member',1)",
                [&uid],
            )
            .is_err());
        assert_eq!(
            store
                .room_member_role(&uid, "person", "x")
                .expect("no admin row"),
            None
        );

        let first = store
            .append_room_event(&uid, "person", "ana", "note", "{\"text\":\"hi\"}")
            .expect("event 1");
        let second = store
            .append_room_event(&uid, "pilot", "p1", "note", "{}")
            .expect("event 2");
        assert_eq!((first.seq, second.seq), (1, 2));
        assert!(is_valid_uuid_v7(&first.event_id));
        assert!(store
            .conn
            .execute(
                "INSERT INTO room_events(event_id, room_uid, seq, author_kind, author_id, kind, payload_json, created_at)
                 VALUES('dup',?1,1,'person','ana','note','{}',1)",
                [&uid],
            )
            .is_err());

        let plan = query_plan(
            &store,
            "SELECT role FROM room_members WHERE room_uid='x' AND member_kind='person' AND member_id='ana'",
        );
        assert!(
            plan.contains("sqlite_autoindex_room_members_1"),
            "membership lookup uses the primary key index: {plan}"
        );
    }

    #[test]
    fn room_v55_summary_tracks_and_backfills() {
        let store = Store::memory_db().expect("memory store");
        let tid = store
            .create_thread("Preview", "claude", None)
            .expect("thread");
        assert_eq!(summary_of(&store, tid).state, "idle");
        assert_eq!(summary_of(&store, tid).unread_count, 0);

        insert_line(
            &store,
            tid,
            "agent",
            "text",
            r#"{"type":"text","delta":"A"}"#,
            Some("a"),
        );
        assert_eq!(summary_of(&store, tid).unread_count, 1);
        assert_eq!(summary_of(&store, tid).last_preview, "A");
        insert_line(
            &store,
            tid,
            "agent",
            "text",
            r#"{"type":"text","delta":"AA"}"#,
            Some("a"),
        );
        assert_eq!(
            summary_of(&store, tid).unread_count,
            1,
            "same author continues"
        );
        insert_line(
            &store,
            tid,
            "agent",
            "text",
            r#"{"type":"text","delta":"B"}"#,
            Some("b"),
        );
        assert_eq!(summary_of(&store, tid).unread_count, 2);
        assert_eq!(summary_of(&store, tid).last_preview, "B");
        insert_line(&store, tid, "user", "text", "mine", None);
        assert_eq!(
            summary_of(&store, tid).unread_count,
            2,
            "own words are not news"
        );
        assert_eq!(summary_of(&store, tid).last_preview, "mine");
        insert_line(&store, tid, "user", "text", "Sam", Some("sam"));
        assert_eq!(summary_of(&store, tid).unread_count, 3);
        insert_line(&store, tid, "agent", "exit", "0", Some("b"));
        assert_eq!(
            summary_of(&store, tid).unread_count,
            3,
            "exit closes, it does not count"
        );
        insert_line(
            &store,
            tid,
            "agent",
            "text",
            r#"{"type":"text","delta":"C"}"#,
            Some("b"),
        );
        assert_eq!(summary_of(&store, tid).unread_count, 4);
        assert_eq!(summary_of(&store, tid).last_preview, "C");

        store.thread_mark_seen(tid, None).expect("seen");
        assert_eq!(summary_of(&store, tid).unread_count, 0);
        insert_line(
            &store,
            tid,
            "agent",
            "text",
            r#"{"type":"text","delta":"D"}"#,
            Some("b"),
        );
        assert_eq!(summary_of(&store, tid).unread_count, 1);

        let long = "y".repeat(180);
        insert_line(
            &store,
            tid,
            "agent",
            "text",
            &format!(r#"{{"type":"text","delta":"{long}"}}"#),
            Some("b"),
        );
        assert_eq!(
            summary_of(&store, tid).last_preview.len(),
            super::PREVIEW_CHARS
        );
        assert!(summary_of(&store, tid)
            .last_preview
            .chars()
            .all(|c| c == 'y'));

        insert_line(
            &store,
            tid,
            "agent",
            "teammate",
            r#"{"id":"lead","pilot_uid":"018f6b3a-7c2e-7b1a-8d4e-0a1b2c3d4e5f"}"#,
            None,
        );
        assert_eq!(
            summary_of(&store, tid).active_pilot_id.as_deref(),
            Some("018f6b3a-7c2e-7b1a-8d4e-0a1b2c3d4e5f")
        );
        assert_eq!(
            summary_of(&store, tid).unread_count,
            1,
            "a pilot marker is not unread text"
        );

        let uid = summary_of(&store, tid).room_uid.clone();
        let unread = summary_of(&store, tid).unread_count;
        let preview = summary_of(&store, tid).last_preview.clone();
        store
            .conn
            .execute("DELETE FROM room_summary WHERE room_uid=?1", [&uid])
            .expect("drop summary");
        assert_eq!(store.backfill_room_summaries().expect("fill"), 1);
        assert_eq!(store.backfill_room_summaries().expect("again"), 0);
        let rebuilt = summary_of(&store, tid);
        assert_eq!(rebuilt.unread_count, unread);
        assert_eq!(rebuilt.last_preview, preview);
        assert_eq!(
            rebuilt.active_pilot_id.as_deref(),
            Some("018f6b3a-7c2e-7b1a-8d4e-0a1b2c3d4e5f")
        );

        let work = store.create_thread("Work", "claude", None).expect("work");
        store
            .conn
            .execute(
                "INSERT INTO artifacts(thread_id,key,version,title,kind,language,content,added,removed,created_at)
                 VALUES(?1,'d',1,'D','file','','',3,1,1)",
                [work],
            )
            .expect("diff 1");
        store
            .conn
            .execute(
                "INSERT INTO artifacts(thread_id,key,version,title,kind,language,content,added,removed,created_at)
                 VALUES(?1,'d',2,'D','file','','',4,0,2)",
                [work],
            )
            .expect("diff 2");
        assert_eq!(
            (
                summary_of(&store, work).diff_added,
                summary_of(&store, work).diff_removed
            ),
            (7, 1)
        );

        store
            .set_session_pr(work, "https://github.com/acme/nova/pull/42")
            .expect("pr");
        store
            .set_session_pr_state(work, Some("open"))
            .expect("pr state");
        assert_eq!(summary_of(&store, work).pr_number, Some(42));
        assert_eq!(summary_of(&store, work).pr_state.as_deref(), Some("open"));

        store
            .conn
            .execute(
                "INSERT INTO held_approvals(ask_id,run_id,thread_id,tool,label,asked_at,deadline,state)
                 VALUES('ask','run',?1,'bash','Run',1,9,'pending')",
                [work],
            )
            .expect("approval");
        assert_eq!(summary_of(&store, work).waiting_count, 1);
        store
            .conn
            .execute(
                "UPDATE held_approvals SET state='allowed' WHERE thread_id=?1",
                [work],
            )
            .expect("decide");
        assert_eq!(summary_of(&store, work).waiting_count, 0);

        store
            .set_thread_status(work, crate::store::ThreadStatus::Failed, 1_700_000_000_000)
            .expect("fail");
        assert_eq!(summary_of(&store, work).state, "failed");
        assert_eq!(summary_of(&store, work).failed_count, 1);
        store
            .conn
            .execute(
                "UPDATE threads SET settled_at=1700000005000, updated_at=1700000005000 WHERE id=?1",
                [work],
            )
            .expect("settle");
        assert_eq!(summary_of(&store, work).state, "settled");
        assert_eq!(summary_of(&store, work).failed_count, 1);
        assert_eq!(summary_of(&store, work).settled_at, Some(1_700_000_005_000));
        store
            .add_message(work, "user", "text", "back")
            .expect("unsettle");
        assert_eq!(summary_of(&store, work).state, "failed");
        assert_eq!(summary_of(&store, work).settled_at, None);

        let child = store
            .create_thread("Child", "claude", Some(work))
            .expect("child");
        assert_eq!(summary_of(&store, work).subagent_count, 1);
        assert_eq!(summary_of(&store, child).subagent_count, 0);
        store
            .conn
            .execute("DELETE FROM threads WHERE id=?1", [child])
            .expect("drop child");
        assert_eq!(summary_of(&store, work).subagent_count, 0);
    }

    #[test]
    fn room_v55_list_is_one_indexed_read() {
        let mut store = Store::memory_db().expect("memory store");
        for i in 1..=3 {
            store
                .conn
                .execute(
                    "INSERT INTO rooms(room_uid, kind, created_at, updated_at) VALUES(?1,'code_thread',?2,?2)",
                    params![format!("r{i:04}"), i],
                )
                .expect("room");
        }
        let cols: Vec<String> = store
            .conn
            .prepare("SELECT name FROM pragma_table_info('rooms') ORDER BY cid")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_>>()
            .unwrap();
        assert_eq!(
            cols,
            vec![
                "room_uid",
                "thread_id",
                "kind",
                "host_device_id",
                "origin_device_id",
                "settled_at",
                "created_at",
                "updated_at"
            ]
        );
        let tabs: Vec<String> = store
            .conn
            .prepare("SELECT name FROM pragma_table_info('room_stage_tabs') ORDER BY cid")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_>>()
            .unwrap();
        assert!(tabs.iter().any(|c| c == "tab_key"));
        assert!(tabs.iter().all(|c| c != "tab_id"));

        let plan = query_plan(&store, LIST_ROOM_SUMMARIES_SQL);
        assert!(
            plan.contains("rooms_updated") && !plan.contains("TEMP B-TREE"),
            "list plan: {plan}"
        );
        assert!(
            !LIST_ROOM_SUMMARIES_SQL.contains(';'),
            "the list is one statement"
        );

        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = hits.clone();
        store
            .conn
            .authorizer(Some(move |ctx: rusqlite::hooks::AuthContext<'_>| {
                if matches!(ctx.action, rusqlite::hooks::AuthAction::Select) {
                    seen.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                rusqlite::hooks::Authorization::Allow
            }))
            .expect("authorizer");
        let before = store.conn.total_changes();
        let rows = store.list_room_summaries().expect("list");
        let after = store.conn.total_changes();
        assert_eq!(after, before, "the list does not write");
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].room_uid, "r0003");
        assert_eq!(rows[0].state, "idle");
        assert_eq!(
            hits.load(std::sync::atomic::Ordering::Relaxed),
            1,
            "one statement for every room"
        );
        let json = serde_json::to_value(&rows[0]).expect("json");
        assert!(json.get("host_device_id").is_none());
        assert!(json.get("active_pilot_id").is_none());
        assert_eq!(json["kind"], "code_thread");
        assert_eq!(json["summary_updated_at"], rows[0].summary_updated_at);
        assert!(json["thread_id"].is_null());
    }

    #[test]
    fn room_v55_side_tables_backfill_existing_store() {
        let doc = include_str!("../../../docs/CORE-API.md");
        assert!(doc.contains("RoomSummaryRow"));
        assert!(doc.contains("CREATE TABLE IF NOT EXISTS room_summary("));
        assert!(doc.contains("list_room_summaries"));
        assert!(doc.contains("room_member_role"));
        assert!(doc.contains("allows_room_write"));

        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("sequence.db");
        let uid = {
            let store = Store::open(&path).expect("open");
            let tid = store.create_thread("Kept", "claude", None).expect("thread");
            store
                .add_message(tid, "agent", "text", r#"{"type":"text","delta":"stay"}"#)
                .expect("message");
            let room = store.room_by_thread_id(tid).expect("lookup").expect("room");
            store
                .save_room_stage_tabs(
                    &room.room_uid,
                    &[StageTabRecord {
                        tab_key: "changes".into(),
                        tab_kind: "changes".into(),
                        artifact_id: None,
                        title: "Changes".into(),
                        position: 0,
                        active: true,
                    }],
                )
                .expect("tabs");
            store
                .add_room_member(&room.room_uid, "person", "ana", RoomRole::Member, None)
                .expect("member");
            let triggers: Vec<String> = store
                .conn
                .prepare(
                    "SELECT name FROM sqlite_master WHERE type='trigger' AND \
                     (sql LIKE '%room_summary%' OR sql LIKE '%room_members%' OR sql LIKE '%room_events%')",
                )
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .collect::<Result<_>>()
                .unwrap();
            assert!(!triggers.is_empty());
            for name in &triggers {
                store
                    .conn
                    .execute_batch(&format!("DROP TRIGGER IF EXISTS \"{name}\""))
                    .expect("drop trigger");
            }
            store
                .conn
                .execute_batch(
                    "DROP TABLE IF EXISTS room_summary; DROP TABLE IF EXISTS room_members; \
                     DROP TABLE IF EXISTS room_events; DROP INDEX IF EXISTS rooms_updated;",
                )
                .expect("drop side");
            room.room_uid
        };
        let store = Store::open(&path).expect("reopen");
        let version: i64 = store
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        // The side tables still need no version of their own; the store is at this build's version. Changed
        // expectation: it pinned 56, which every schema bump broke; the number is pinned once, in store_migrate.rs.
        assert_eq!(version, crate::store::SCHEMA_VERSION);
        let room = store.room_by_uid(&uid).expect("lookup").expect("same room");
        assert_eq!(room.room_uid, uid);
        let tabs = store.room_stage_tabs(&uid).expect("tabs");
        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs[0].tab_key, "changes");
        let row = store
            .list_room_summaries()
            .expect("list")
            .into_iter()
            .find(|r| r.room_uid == uid)
            .expect("backfilled summary");
        assert_eq!(row.last_preview, "stay");
        assert_eq!(
            store
                .room_member_role(&uid, "person", "ana")
                .expect("dropped with the table"),
            None
        );
        let sql: String = store
            .conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type='table' AND name='rooms'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(sql.contains("room_uid"));
        assert!(sql.contains("thread_id"));
        assert!(!sql.contains("legacy_thread_id"));
    }

    /// An up-to-date file opens while another connection holds `BEGIN IMMEDIATE`. A write on that
    /// open waits out the busy timeout and returns `SQLITE_BUSY`.
    #[test]
    fn room_v55_current_open_does_not_take_the_write_lock() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("sequence.db");
        drop(Store::open(&path).expect("first open"));
        let writer = Connection::open(&path).expect("writer");
        writer.execute_batch("BEGIN IMMEDIATE").expect("write lock");
        let opened = Store::open(&path);
        writer.execute_batch("COMMIT").expect("release");
        assert!(
            opened.is_ok(),
            "an up-to-date store must open without the write lock: {:?}",
            opened.err()
        );
    }

    /// A room left without a summary is filled on the next open. The ready check must not skip that write.
    #[test]
    fn room_v55_missing_summary_backfills_on_open() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("sequence.db");
        let uid = {
            let store = Store::open(&path).expect("open");
            let tid = store.create_thread("Kept", "claude", None).expect("thread");
            store
                .add_message(tid, "agent", "text", r#"{"type":"text","delta":"stay"}"#)
                .expect("message");
            let room = store.room_by_thread_id(tid).expect("lookup").expect("room");
            store
                .conn
                .execute(
                    "DELETE FROM room_summary WHERE room_uid=?1",
                    [&room.room_uid],
                )
                .expect("drop summary");
            room.room_uid
        };
        let store = Store::open(&path).expect("reopen");
        let row = store
            .list_room_summaries()
            .expect("list")
            .into_iter()
            .find(|r| r.room_uid == uid)
            .expect("backfilled summary");
        assert_eq!(row.last_preview, "stay");
    }

    /// A dropped summary trigger is installed again. Tables and summaries being present is not enough.
    #[test]
    fn room_v55_missing_trigger_is_restored_on_open() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("sequence.db");
        {
            let store = Store::open(&path).expect("open");
            store
                .conn
                .execute_batch("DROP TRIGGER IF EXISTS rooms_summary_ai")
                .expect("drop trigger");
        }
        let store = Store::open(&path).expect("reopen");
        let n: i64 = store
            .conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='trigger' AND name='rooms_summary_ai'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn room_v55_side_check_names_every_trigger() {
        let sql = super::side_triggers();
        let marks = sql.matches("CREATE TRIGGER IF NOT EXISTS ").count();
        assert_eq!(marks, super::SIDE_TRIGGER_NAMES.len());
        for name in super::SIDE_TRIGGER_NAMES {
            assert!(
                sql.contains(&format!("CREATE TRIGGER IF NOT EXISTS {name}\n")),
                "{name}"
            );
        }
    }

    /// Schema 56: a stage tab names the artifact it shows (`artifact_id`), and `tab_kind` is one of the stage's kinds.
    #[test]
    fn stage_tabs_v56_carry_artifact_id_and_check_tab_kind() {
        let store = Store::memory_db().expect("memory store");
        let parent = store.create_thread("Lead", "claude", None).expect("thread");
        let child = store
            .create_thread("Sub", "claude", Some(parent))
            .expect("child");
        let room = store
            .room_by_thread_id(parent)
            .expect("lookup")
            .expect("room");
        let child_room = store
            .room_by_thread_id(child)
            .expect("lookup")
            .expect("child room");
        let cols: Vec<String> = store
            .conn
            .prepare("SELECT name FROM pragma_table_info('room_stage_tabs') ORDER BY cid")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_>>()
            .unwrap();
        assert!(cols.iter().any(|c| c == "artifact_id"), "{cols:?}");
        let tab = |key: &str, kind: &str, artifact_id: Option<String>| StageTabRecord {
            tab_key: key.into(),
            tab_kind: kind.into(),
            artifact_id,
            title: key.into(),
            position: -1,
            active: false,
        };
        store
            .save_room_stage_tabs(
                &room.room_uid,
                &[
                    tab("plan", "artifact", None),
                    tab(&format!("{child}:mock"), "artifact", None),
                    tab("changes", "changes", None),
                ],
            )
            .expect("save");
        let got = store.room_stage_tabs(&room.room_uid).expect("load");
        assert_eq!(got.len(), 3);
        let own = stage_artifact_id(&room.room_uid, "plan");
        assert!(is_valid_uuid_v7(own.as_str()));
        assert_eq!(got[0].artifact_id.as_deref(), Some(own.as_str()));
        assert_eq!(
            got[1].artifact_id.as_deref(),
            Some(stage_artifact_id(&child_room.room_uid, "mock").as_str()),
            "a sub-thread's page is keyed by its own thread's room"
        );
        assert_eq!(got[2].artifact_id, None, "a tool tab shows no artifact");
        assert_eq!(
            stage_artifact_id(&room.room_uid, "plan"),
            own,
            "the same room and key derive the same id"
        );
        assert_ne!(stage_artifact_id(&room.room_uid, "other"), own);

        // A caller's own artifact id is kept.
        let given = crate::ids::ArtifactId::new();
        store
            .save_room_stage_tabs(
                &room.room_uid,
                &[tab("plan", "artifact", Some(given.0.clone()))],
            )
            .expect("save given");
        assert_eq!(
            store.room_stage_tabs(&room.room_uid).expect("load")[0]
                .artifact_id
                .as_deref(),
            Some(given.as_str())
        );

        // Fail closed: a kind the stage does not have is refused, and the tabs stored before stay.
        assert!(store
            .save_room_stage_tabs(&room.room_uid, &[tab("x", "bogus", None)])
            .is_err());
        assert_eq!(
            store.room_stage_tabs(&room.room_uid).expect("load").len(),
            1
        );
        for kind in STAGE_TAB_KINDS {
            store
                .save_room_stage_tabs(&room.room_uid, &[tab("k", kind, None)])
                .unwrap_or_else(|e| panic!("{kind}: {e}"));
        }
    }

    /// A store stamped 55 holds the old `room_stage_tabs` (no `artifact_id`, free-text `tab_kind`). Opening it with
    /// this build rebuilds the table at 56: every row stays readable, a page kind older builds wrote (`page`, `html`)
    /// reads as `artifact`, and each artifact tab gains its derived id.
    #[test]
    fn a_v55_store_upgrades_stage_tabs_to_v56() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("sequence.db");
        let (uid, child_uid, child) = {
            let store = Store::open(&path).expect("open");
            let tid = store.create_thread("Kept", "claude", None).expect("thread");
            let child = store
                .create_thread("Sub", "claude", Some(tid))
                .expect("child");
            let room = store.room_by_thread_id(tid).expect("lookup").expect("room");
            let child_room = store
                .room_by_thread_id(child)
                .expect("lookup")
                .expect("room");
            store
                .conn
                .execute_batch(&format!(
                    "DROP TABLE room_stage_tabs;
                     CREATE TABLE room_stage_tabs(
                       room_uid TEXT NOT NULL REFERENCES rooms(room_uid) ON DELETE CASCADE,
                       tab_key TEXT NOT NULL,
                       tab_kind TEXT NOT NULL,
                       title TEXT NOT NULL,
                       position INTEGER NOT NULL,
                       active INTEGER NOT NULL DEFAULT 0,
                       PRIMARY KEY(room_uid, tab_key)
                     );
                     INSERT INTO room_stage_tabs VALUES
                       ('{u}','plan','artifact','Plan',0,0),
                       ('{u}','{child}:mock','page','Mock',1,1),
                       ('{u}','old','html','Old',2,0),
                       ('{u}','changes','changes','Changes',3,0);
                     PRAGMA user_version=55;",
                    u = room.room_uid
                ))
                .expect("v55 shape");
            (room.room_uid, child_room.room_uid, child)
        };
        let store = Store::open(&path).expect("reopen");
        let version: i64 = store
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        // Changed expectation: it pinned 56; a v55 store upgrades to this build's version (pinned in store_migrate.rs).
        assert_eq!(version, crate::store::SCHEMA_VERSION);
        let tabs = store.room_stage_tabs(&uid).expect("tabs");
        type TabRow<'a> = (&'a str, &'a str, &'a str, i64, bool, Option<&'a str>);
        let got: Vec<TabRow> = tabs
            .iter()
            .map(|t| {
                (
                    t.tab_key.as_str(),
                    t.tab_kind.as_str(),
                    t.title.as_str(),
                    t.position,
                    t.active,
                    t.artifact_id.as_deref(),
                )
            })
            .collect();
        let plan = stage_artifact_id(&uid, "plan");
        let mock = stage_artifact_id(&child_uid, "mock");
        let old = stage_artifact_id(&uid, "old");
        let mock_key = format!("{child}:mock");
        assert_eq!(
            got,
            vec![
                ("plan", "artifact", "Plan", 0, false, Some(plan.as_str())),
                (
                    mock_key.as_str(),
                    "artifact",
                    "Mock",
                    1,
                    true,
                    Some(mock.as_str())
                ),
                ("old", "artifact", "Old", 2, false, Some(old.as_str())),
                ("changes", "changes", "Changes", 3, false, None),
            ]
        );
        assert!(store
            .conn
            .execute(
                "INSERT INTO room_stage_tabs(room_uid, tab_key, tab_kind, title, position) VALUES(?1,'x','bogus','X',9)",
                [&uid],
            )
            .is_err());
        drop(store);
        // A second open is a no-op: same rows, still 56.
        let again = Store::open(&path).expect("third open");
        assert_eq!(again.room_stage_tabs(&uid).expect("tabs"), tabs);
    }

    fn pilot_lines(store: &Store, thread_id: i64) -> Vec<(String, String)> {
        let room = store
            .room_by_thread_id(thread_id)
            .unwrap()
            .expect("the thread has a room");
        store
            .room_events(&room.room_uid)
            .unwrap()
            .into_iter()
            .filter(|e| e.author_kind == "pilot")
            .map(|e| {
                let p: serde_json::Value = serde_json::from_str(&e.payload_json).unwrap();
                (
                    e.author_id,
                    p["text"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect()
    }

    /// A Pilot's finished reply is one `message` event in its thread's room: from a run's events (ended by Done, then
    /// Exit, then both again as a replay), from a Pilot kept in a room under its own name, and from a remote task's
    /// receipt. A reopened store, or a second ask, writes nothing new.
    #[test]
    fn a_pilots_finished_reply_is_one_room_event_once() {
        use crate::event::AgentEvent;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.db");
        let store = Store::open(&path).unwrap();
        let t = store.create_thread("Fix", "claude", None).unwrap();
        store.add_message(t, "user", "text", "fix it").unwrap();
        let text = |d: &str| AgentEvent::Text {
            delta: d.into(),
            phase: None,
        };
        let done = AgentEvent::Done {
            summary: String::new(),
        };
        let exit = AgentEvent::Exit {
            code: Some(0),
            duration_ms: 1,
            stderr_tail: String::new(),
            termination: None,
        };
        for ev in [text("Fixed "), text("the bug."), done.clone(), exit.clone()] {
            store
                .record_run_event_id("r1", t, "claude", "2026-12-11", &ev)
                .unwrap();
        }
        assert_eq!(
            pilot_lines(&store, t),
            vec![("claude".into(), "Fixed the bug.".into())]
        );
        for ev in [done.clone(), exit.clone()] {
            store
                .record_run_event_id("r1", t, "claude", "2026-12-11", &ev)
                .unwrap();
        }
        assert!(
            !store.log_pilot_reply(t).unwrap(),
            "a second ask writes nothing"
        );
        drop(store);
        let store = Store::open(&path).unwrap();
        assert!(
            !store.log_pilot_reply(t).unwrap(),
            "a restart writes nothing"
        );
        assert_eq!(pilot_lines(&store, t).len(), 1);

        // The next turn is its own line.
        store
            .add_message(t, "user", "text", "and the test")
            .unwrap();
        for ev in [text("Added."), done.clone()] {
            store.record_event(t, "claude", "2026-12-11", &ev).unwrap();
        }
        assert_eq!(
            pilot_lines(&store, t)[1],
            ("claude".into(), "Added.".into())
        );

        // A Pilot kept in a room answers under its own name.
        let room = store.create_thread("Room", "claude", None).unwrap();
        store.add_message(room, "user", "text", "ideas?").unwrap();
        for ev in [text("Two ideas."), done.clone()] {
            store.keep_event_by(room, &ev, Some("mate:ada")).unwrap();
        }
        store.keep_event_by(room, &done, Some("mate:ada")).unwrap();
        assert_eq!(
            pilot_lines(&store, room),
            vec![("mate:ada".into(), "Two ideas.".into())]
        );

        // A Pilot's line posted to a group chat, once.
        let scope = crate::threadtools::Scope {
            thread_id: room,
            pilot: "mate:cy".into(),
            read_only: false,
            on_its_own: false,
        };
        store
            .tool_thread_post(&scope, crate::threadtools::Post::Message("Posted.".into()))
            .unwrap();
        assert_eq!(
            pilot_lines(&store, room)[1],
            ("mate:cy".into(), "Posted.".into())
        );

        // A remote task's receipt.
        let (child, task) = store
            .create_remote_task("Remote", "codex", t, None, "go", "mate:bo")
            .unwrap();
        store
            .finish_remote_task(
                &task,
                crate::store::RemoteTaskOutcome::Completed,
                "Done remotely.",
            )
            .unwrap();
        store
            .finish_remote_task(
                &task,
                crate::store::RemoteTaskOutcome::Completed,
                "Done remotely.",
            )
            .unwrap();
        assert_eq!(
            pilot_lines(&store, child),
            vec![("codex".into(), "Done remotely.".into())]
        );

        // A run that said nothing after the prompt logs nothing, not the turn before it.
        store.add_message(t, "user", "text", "quiet").unwrap();
        store
            .record_event(t, "claude", "2026-12-11", &done)
            .unwrap();
        assert_eq!(pilot_lines(&store, t).len(), 2);
    }

    fn query_plan(store: &Store, sql: &str) -> String {
        let mut stmt = store
            .conn
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .expect("explain");
        stmt.query_map([], |r| r.get::<_, String>(3))
            .expect("plan rows")
            .collect::<Result<Vec<_>>>()
            .expect("plan")
            .join(" | ")
    }
}
