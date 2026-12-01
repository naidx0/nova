//! The topic of a chat (wave 27, owner: the chat's icon says what the work is): schema version 6 adds it to threads and to group chats,
//! every chat from before is a plain "chat", only the kinds of `naming::TOPICS` are stored, and a group chat keeps its own.
use sequence_core::naming::{DEFAULT_TOPIC, TOPICS};
use sequence_core::store::Store;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

struct Tmp(PathBuf);
impl Tmp {
    fn new(tag: &str) -> Tmp {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "seqtopic-{tag}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_new_thread_is_a_plain_chat_and_its_topic_can_be_set_to_any_listed_kind_and_nothing_else() {
    let s = Store::memory_db().unwrap();
    let t = s.create_thread("hello", "claude", None).unwrap();
    assert_eq!(s.threads().unwrap()[0].topic, DEFAULT_TOPIC);
    for (id, _) in TOPICS {
        assert!(s.set_thread_topic(t, id).unwrap(), "{id}");
        assert_eq!(s.threads().unwrap()[0].topic, *id);
    }
    // Negative controls: an unknown kind and the group icon are refused and change nothing; an unknown thread is `false`.
    s.set_thread_topic(t, "code").unwrap();
    for bad in ["group", "", "Code", "chat "] {
        assert!(s.set_thread_topic(t, bad).is_err(), "{bad:?}");
    }
    assert_eq!(s.threads().unwrap()[0].topic, "code");
    assert!(!s.set_thread_topic(999, "web").unwrap());
}

#[test]
fn a_group_chat_keeps_its_task_kind() {
    let s = Store::memory_db().unwrap();
    s.create_chat("g1", "Launch room").unwrap();
    assert_eq!(s.chats().unwrap()[0].topic, DEFAULT_TOPIC);
    assert!(s.set_chat_topic("g1", "research").unwrap());
    assert_eq!(
        s.chats().unwrap()[0].topic,
        "research",
        "a research chat with many teammates stays a research chat"
    );
    assert!(s.set_chat_topic("g1", "group").is_err());
    assert!(!s.set_chat_topic("nope", "web").unwrap());
}

#[test]
fn a_version_5_store_gains_the_topic_and_keeps_its_chats_as_plain_chats() {
    let t = Tmp::new("v5");
    let path = t.0.join("sequence.db");
    // A database as version 5 left it: threads with kind and project but no topic, group chats without one.
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch(
            "CREATE TABLE threads(id INTEGER PRIMARY KEY, title TEXT NOT NULL, agent TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'idle',
               parent_id INTEGER REFERENCES threads(id), created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
               kind TEXT NOT NULL DEFAULT 'chat', project TEXT);
             CREATE TABLE chats(id TEXT PRIMARY KEY, title TEXT NOT NULL, created_at INTEGER NOT NULL);
             CREATE TABLE memory(id INTEGER PRIMARY KEY, scope TEXT NOT NULL, key TEXT NOT NULL, body TEXT NOT NULL,
               source_agent TEXT NOT NULL DEFAULT '', updated_at INTEGER NOT NULL, pinned INTEGER NOT NULL DEFAULT 0, UNIQUE(scope, key));
             CREATE TABLE projects(id TEXT PRIMARY KEY, name TEXT NOT NULL, path TEXT NOT NULL, created_at INTEGER NOT NULL);
             INSERT INTO threads(title,agent,created_at,updated_at) VALUES('old chat','claude',1,1);
             INSERT INTO chats(id,title,created_at) VALUES('g0','old group',1);
             PRAGMA user_version=5;",
        )
        .unwrap();
    }
    let s = Store::open(&path).unwrap();
    assert_eq!(s.threads().unwrap()[0].title, "old chat");
    assert_eq!(s.threads().unwrap()[0].topic, DEFAULT_TOPIC);
    assert_eq!(s.chats().unwrap()[0].topic, DEFAULT_TOPIC);
    assert!(s
        .set_thread_topic(s.threads().unwrap()[0].id, "plan")
        .unwrap());
    drop(s);
    let v: i64 = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, crate::common::current_schema_version());
    // Opening it again is a no-op (the columns are not added twice) and keeps what was set.
    let s = Store::open(&path).unwrap();
    assert_eq!(s.threads().unwrap()[0].topic, "plan");
}

/// Wave 28 + 27 combined: one version bump (6) carries the topic columns, and the teammate tables ride in the base schema, so a
/// version-5 file gains both, and a file that already holds teammate rows (written by the teammates build, still version 5) keeps them.
#[test]
fn a_version_5_store_gains_the_teammate_tables_and_keeps_existing_teammate_rows() {
    let t = Tmp::new("v5mates");
    let path = t.0.join("sequence.db");
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch(
            "CREATE TABLE threads(id INTEGER PRIMARY KEY, title TEXT NOT NULL, agent TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'idle',
               parent_id INTEGER REFERENCES threads(id), created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
               kind TEXT NOT NULL DEFAULT 'chat', project TEXT);
             CREATE TABLE chats(id TEXT PRIMARY KEY, title TEXT NOT NULL, created_at INTEGER NOT NULL);
             CREATE TABLE memory(id INTEGER PRIMARY KEY, scope TEXT NOT NULL, key TEXT NOT NULL, body TEXT NOT NULL,
               source_agent TEXT NOT NULL DEFAULT '', updated_at INTEGER NOT NULL, pinned INTEGER NOT NULL DEFAULT 0, UNIQUE(scope, key));
             CREATE TABLE projects(id TEXT PRIMARY KEY, name TEXT NOT NULL, path TEXT NOT NULL, created_at INTEGER NOT NULL);
             CREATE TABLE teammates(id TEXT PRIMARY KEY, profile TEXT NOT NULL, created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL);
             INSERT INTO teammates(id,profile,created_at,updated_at) VALUES('juniper','{}',1,1);
             INSERT INTO threads(title,agent,created_at,updated_at) VALUES('old chat','claude',1,1);
             PRAGMA user_version=5;",
        )
        .unwrap();
    }
    let s = Store::open(&path).unwrap();
    assert_eq!(s.threads().unwrap()[0].topic, DEFAULT_TOPIC);
    drop(s);
    let c = rusqlite::Connection::open(&path).unwrap();
    let has = |n: &str| -> bool {
        c.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table' AND name=?1",
            [n],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
            == 1
    };
    assert!(has("teammates") && has("routine_runs") && has("app_kv"));
    let n: i64 = c
        .query_row(
            "SELECT count(*) FROM teammates WHERE id='juniper'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        n, 1,
        "the teammate written before the upgrade is still there"
    );
    let v: i64 = c
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, crate::common::current_schema_version());
}
