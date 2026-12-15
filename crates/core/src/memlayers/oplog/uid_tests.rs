//! Portable ids (`sync_uids`) are derived from the record, never random per device (v2 engineering spec, migration
//! invariants): two computers that hold the same record give it the same uid, and a uid already stored stays.
use super::{uid_of, PILOT_KIND};
use crate::ids::{deterministic_uuid, legacy_pilot_id, legacy_thread_room_id, UuidV7};
use crate::store::Store;
use rusqlite::params;

/// Two stores stand for two computers: each has its own `sync.device`.
fn two() -> (Store, Store) {
    let a = Store::memory_db().unwrap();
    let b = Store::memory_db().unwrap();
    assert_ne!(a.mem_device().unwrap(), b.mem_device().unwrap());
    (a, b)
}

fn uid(s: &Store, kind: &str, local: &str) -> String {
    uid_of(&s.conn, kind, local).unwrap()
}

fn hex(u: UuidV7) -> String {
    u.compact_hex()
}

/// The same thread row (id and creation time) on two computers, written raw as an import or an older build would.
fn put_thread(s: &Store, id: i64, created_at: i64) {
    s.conn
        .execute(
            "INSERT INTO threads(id,title,agent,created_at,updated_at) VALUES(?1,'Same','claude',?2,?2)",
            params![id, created_at],
        )
        .unwrap();
}

#[test]
fn two_devices_derive_the_same_uid_for_the_same_record() {
    let (a, b) = two();

    // A Pilot with no valid pilot_uid: its id is the same on every computer, so its uid is derived from it.
    for s in [&a, &b] {
        s.conn
            .execute(
                "INSERT INTO teammates(id,profile,created_at,updated_at) VALUES('rook',?1,1,1)",
                [r#"{"id":"rook","name":"Rook","agent":"codex"}"#],
            )
            .unwrap();
    }
    let rook = uid(&a, PILOT_KIND, "rook");
    assert_eq!(rook, uid(&b, PILOT_KIND, "rook"));
    assert_eq!(
        rook,
        legacy_pilot_id("rook").compact_hex().unwrap(),
        "the same derivation a legacy profile's pilot_uid takes"
    );

    // A Pilot that has a pilot_uid still takes it.
    let given = crate::ids::PilotId::new();
    for s in [&a, &b] {
        s.conn
            .execute(
                "INSERT INTO teammates(id,profile,created_at,updated_at) VALUES('ana',?1,1,1)",
                [format!(
                    r#"{{"id":"ana","name":"Ana","agent":"codex","pilot_uid":"{}"}}"#,
                    given.as_str()
                )],
            )
            .unwrap();
    }
    assert_eq!(uid(&a, PILOT_KIND, "ana"), given.compact_hex().unwrap());
    assert_eq!(uid(&b, PILOT_KIND, "ana"), given.compact_hex().unwrap());

    // A preference key is the person's on every computer.
    assert_eq!(uid(&a, "pref", "theme"), uid(&b, "pref", "theme"));
    assert_eq!(
        uid(&a, "pref", "theme"),
        hex(deterministic_uuid("pref", "theme"))
    );
    assert_ne!(uid(&a, "pref", "theme"), uid(&a, "pref", "font"));

    // A thread: the same row (id, creation time) gives the same uid, for the thread and for chat-scoped memory
    // naming it.
    put_thread(&a, 4242, 1_700_000_000_123);
    put_thread(&b, 4242, 1_700_000_000_123);
    let t = uid(&a, "thread", "4242");
    assert_eq!(t, uid(&b, "thread", "4242"));
    assert_eq!(
        t,
        legacy_thread_room_id(4242, 1_700_000_000_123)
            .as_str()
            .replace('-', "")
    );
    assert_eq!(uid(&a, "chat", "4242"), uid(&b, "chat", "4242"));

    // Equal row numbers and timestamps on separate devices do not identify a new conversation.
    // Fresh threads and chat memory use the room's unique id. Imports above keep their legacy key.
    let made = a.create_thread("Made", "claude", None).unwrap();
    let room = crate::rooms::get_by_thread_id(&a, made).unwrap().unwrap();
    for kind in ["thread", "chat"] {
        assert_eq!(
            uid(&a, kind, &made.to_string()),
            room.room_uid.replace('-', "")
        );
    }

    // A workspace: its id and creation time.
    for s in [&a, &b] {
        s.conn
            .execute(
                "INSERT INTO workspaces(id,name,created_at) VALUES('acme','Acme',77)",
                [],
            )
            .unwrap();
    }
    assert_eq!(uid(&a, "workspace", "acme"), uid(&b, "workspace", "acme"));

    // Every uid is plain (an op with any other uid is refused by the other computer).
    for u in [
        rook,
        t,
        uid(&a, "pref", "theme"),
        uid(&a, "workspace", "acme"),
    ] {
        assert_eq!(u.len(), 32, "{u}");
        assert!(u.chars().all(|c| c.is_ascii_hexdigit()), "{u}");
    }
}

#[test]
fn different_records_on_two_devices_keep_different_uids() {
    let (a, b) = two();
    // Thread 7 here and thread 7 there are two threads (made at different times): their uids differ.
    put_thread(&a, 7, 1_000);
    put_thread(&b, 7, 2_000);
    assert_ne!(uid(&a, "thread", "7"), uid(&b, "thread", "7"));
    // A workspace named the same, made apart, is two workspaces.
    a.conn
        .execute(
            "INSERT INTO workspaces(id,name,created_at) VALUES('acme','Acme',1)",
            [],
        )
        .unwrap();
    b.conn
        .execute(
            "INSERT INTO workspaces(id,name,created_at) VALUES('acme','Acme',2)",
            [],
        )
        .unwrap();
    assert_ne!(uid(&a, "workspace", "acme"), uid(&b, "workspace", "acme"));
    // A record this computer does not hold (a chat reference to a thread that is gone) is derived from this device and
    // the local id: stable here, and never the same as another computer's id for its own row with that number.
    let gone_a = uid(&a, "chat", "999");
    assert_eq!(gone_a, uid(&a, "chat", "999"));
    assert_ne!(gone_a, uid(&b, "chat", "999"));
    let device = a.mem_device().unwrap();
    assert_eq!(
        gone_a,
        hex(deterministic_uuid("chat", &format!("{device}\n999")))
    );
}

/// An upgraded store keeps every uid it already stored (random ones from older builds included), so the ops other
/// computers hold still name the same records.
#[test]
fn a_stored_uid_is_kept_on_upgrade() {
    let s = Store::memory_db().unwrap();
    put_thread(&s, 31, 5);
    s.conn
        .execute(
            "INSERT INTO teammates(id,profile,created_at,updated_at) VALUES('rook',?1,1,1)",
            [r#"{"id":"rook","name":"Rook","agent":"codex"}"#],
        )
        .unwrap();
    let old = "0123456789abcdef0123456789abcdef";
    for (kind, local) in [
        ("thread", "31"),
        ("pref", "theme"),
        (PILOT_KIND, "rook"),
        ("workspace", "w"),
    ] {
        s.conn
            .execute(
                "INSERT OR REPLACE INTO sync_uids(kind,local,uid) VALUES(?1,?2,?3)",
                params![kind, local, old],
            )
            .unwrap();
        assert_eq!(uid(&s, kind, local), old, "{kind} {local}");
    }
}

/// Minting never calls the random source: every kind `uid_of` serves goes through the derivation.
#[test]
fn uid_of_has_no_random_mint() {
    let src = include_str!("../oplog.rs");
    let body = src
        .split("fn uid_of(")
        .nth(1)
        .and_then(|r| r.split("\n}\n").next())
        .expect("uid_of");
    assert!(!body.contains("new_id"), "uid_of mints a random id");
    assert!(!body.contains("randomblob"), "uid_of mints a random id");
    // Positive control: the check reads the real function.
    assert!(body.contains("sync_uids"));
}
