//! The store is opened by the app and by `seqd` at the same time: opening must wait for the other process, and two
//! processes migrating one old database must not collide.
use crate::common::current_schema_version;
use sequence_core::memlayers::{Place, Who};
use sequence_core::Store;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Barrier};

type MemoryEntry = (
    String,
    String,
    String,
    String,
    String,
    i64,
    i64,
    i64,
    i64,
    i64,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    i64,
);

struct Tmp(PathBuf);
impl Tmp {
    fn new(tag: &str) -> Tmp {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "seqmig-{tag}-{}-{}",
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

/// The one place that pins the number (ticket 966): a schema bump edits this line and adds its line to the list, and
/// every other test reads `current_schema_version()`.
/// Changed contract, newest first:
/// - 61 adds an index of the question, form and approval cards; no row changes.
/// - 60 adds an index of each thread's edits (`sequence_core::sessions::edits`); no row changes.
/// - 59 rebuilds turn_queue with AUTOINCREMENT so a stale id cannot claim a later prompt.
/// - 58 makes older routines read only with a notice and records the content hash on new runs.
/// - 57 replaces the unsettle trigger: only a message written after the settle reopens a thread.
/// - 56 rebuilds room_stage_tabs with artifact_id and a tab_kind check; every row is kept.
/// - 55 adds the rooms registry and the channel thread kind.
/// - 54 adds indexes for ranged per-page chat reads (products by time, replies stream, reactions by target message,
///   edited step targets, card answers).
/// - 53 keeps as gone a thread an older build deleted while its portable id stayed mapped, and drops the mapping, once
///   (an up-to-date open writes nothing).
/// - 52 empties invite_links: a join link was known only to the store that made it, and nothing makes one now.
/// - 50 adds threads.settled_at and threads.color, and the trigger that unsettles a thread on a later message (still-open S1).
/// - 49 adds projects.style, a project tile filled or plain.
/// - 48 adds projects.icon and projects.color, the look a person picks for a project (plan section 14, P1).
/// - 47 adds threads.pr_state, the pull request's last read state.
/// - 46 adds messages.uid, the portable id the sync log carries (S10).
/// - 45 adds recalls.of, the store a recalled note's id resolves in (ticket 1556).
/// - 44 adds turn_queue.who and threads.pr (thread sessions as rows, J1).
/// - 43 keeps the keys of imported sessions and seals their messages (836).
/// - 42 adds threads.imported, an imported session's read-only thread (836).
/// - 41 adds threads.workspace and the Personal workspace (spaces slice 2).
/// - 40 adds the memory op log (MEMORY-SYNC S5).
/// - 39 adds the layered memory's topic, aliases and mem_fts (MEMORY-SYNC S1); 38 search and notifications; 37 Home
///   and Factory.
/// - 35 adds threads.pinned; 34 tickets.approvals; 33 tickets.factory_id.
/// - 28 adds memory.aliases and the third column of memory_fts (60); 27 recreates memory_fts with the porter
///   tokenizer (59); 26 adds tickets and ticket_events; 25 is Canvas; 24 adds memory.is_global.
/// - 23 adds threads.worktree and worktree_repo; 22 usage.cache_creation_tokens; 21 memory.kind; 20 the
///   linked-computer terminal outcome identity; 19 run-scoped associations.
/// - 14 adds the artifact size and hash; 13 invite_links; 12 makes a memory key unique per scope and project; 11 adds
///   the workspace and contacts tables; 10 messages.author, threads.location and the member tables.
/// - 9 adds memory.chat_id and memory.thread_id; 8 memory.project; 7 threads.archived; 6 the chat topic column.
#[test]
fn the_schema_version_is_pinned_here_and_nowhere_else() {
    // Nova v2: Schema v55 adds unified `rooms` table and `"channel"` thread kind; 56 gives `room_stage_tabs` its
    // `artifact_id` and `tab_kind` check. The pin moves with each bump.
    assert_eq!(current_schema_version(), 61);
}

/// Positive and negative control for the old-store fixtures' helper: what reads the dropped column goes with it, what
/// reads another column stays.
#[test]
fn dropping_a_column_for_an_old_store_takes_only_the_trigger_and_index_that_read_it() {
    let c = rusqlite::Connection::open_in_memory().unwrap();
    c.execute_batch(
        "CREATE TABLE t(a, b, c); CREATE TABLE log(x);
         CREATE INDEX t_a ON t(a); CREATE INDEX t_b ON t(b);
         CREATE TRIGGER t_a_ai AFTER INSERT ON t BEGIN INSERT INTO log VALUES(new.a); END;
         CREATE TRIGGER t_b_ai AFTER INSERT ON t BEGIN INSERT INTO log VALUES(new.b); END;",
    )
    .unwrap();
    assert!(c.execute_batch("ALTER TABLE t DROP COLUMN b").is_err());
    crate::common::drop_columns(&c, "t", &["b"]);
    let left: Vec<String> = c
        .prepare("SELECT name FROM sqlite_master ORDER BY name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(left, ["log", "t", "t_a", "t_a_ai"]);
    let columns: Vec<String> = c
        .prepare("SELECT name FROM pragma_table_info('t')")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(columns, ["a", "c"]);
}

#[test]
fn current_schema_version_has_no_duplicate_literal() {
    assert!(!include_str!("store_migrate.rs").lines().any(|line| {
        let mut words = line.split_whitespace();
        words.next() == Some("const")
            && words.next().map(|word| word.trim_end_matches(':')) == Some("CURRENT")
    }));
    let t = Tmp::new("current-version");
    let path = t.0.join("sequence.db");
    drop(Store::open(&path).unwrap());
    assert_eq!(version(&path), current_schema_version());
}

fn bot(id: &str, name: &str) -> String {
    serde_json::json!({"id":id,"name":name,"home":null,"schedule":{"kind":"manual"},"sources":["github:o/r"],"budget":{"runs_per_day":3,"facts_per_run":7},"enabled":true,"project":"/repo","agent":null}).to_string()
}

fn seed_bots(path: &std::path::Path, bots: &[(&str, &str)]) {
    drop(Store::open(path).unwrap());
    let c = rusqlite::Connection::open(path).unwrap();
    for (id, name) in bots {
        c.execute(
            "INSERT INTO bots(id,def,created_at,updated_at) VALUES(?1,?2,10,10)",
            rusqlite::params![id, bot(id, name)],
        )
        .unwrap();
    }
    c.execute_batch("PRAGMA user_version=28").unwrap();
}

fn legacy_bot(id: &str, name: &str) -> String {
    serde_json::json!({
        "id": id, "name": name, "home": null,
        "schedule": {"kind":"schedule","freq":"weekdays","time":"09:00"},
        "sources": ["github:acme/app"],
        "budget": {"runs_per_day": 4, "facts_per_run": 12},
        "enabled": true, "project": "/work/app", "agent": null
    })
    .to_string()
}

fn add_legacy_bots(path: &std::path::Path) {
    let c = rusqlite::Connection::open(path).unwrap();
    c.execute(
        "INSERT INTO bots(id,def,created_at,updated_at) VALUES('shared',?1,10,10)",
        [legacy_bot("shared", "Legacy shared")],
    )
    .unwrap();
    c.execute(
        "INSERT INTO bots(id,def,created_at,updated_at) VALUES('missing',?1,11,11)",
        [legacy_bot("missing", "Legacy bot")],
    )
    .unwrap();
    c.execute(
        "INSERT INTO teammates(id,profile,created_at,updated_at) VALUES('shared',?1,2,2)",
        [r##"{"id":"shared","name":"Existing","agent":"codex","color":"#123456","head":"circle","kept":true}"##],
    )
    .unwrap();
    c.execute(
        "INSERT INTO teammates(id,profile,created_at,updated_at) VALUES('other',?1,3,3)",
        [r#"{"id":"other","name":"Other","agent":"claude"}"#],
    )
    .unwrap();
    c.execute_batch("PRAGMA user_version=28").unwrap();
}

#[test]
fn legacy_bots_migrate_to_typed_teammate_routines() {
    let t = Tmp::new("bots");
    let p = t.0.join("sequence.db");
    seed_bots(&p, &[("alpha", "Alpha"), ("shared", "Bot Shared")]);
    let c = rusqlite::Connection::open(&p).unwrap();
    c.execute("INSERT INTO teammates VALUES('shared',?1,20,20)",[r##"{"id":"shared","name":"Teammate Shared","role":"Lead","color":"#112233","head":"diamond","agent":"codex","model":"m","effort":"high","job":"keep","routines":[{"old":true}],"mystery":{"x":1}}"##]).unwrap();
    drop(c);
    let s = Store::open(&p).unwrap();
    for id in ["alpha", "shared"] {
        let v: serde_json::Value = serde_json::from_str(
            &rusqlite::Connection::open(&p)
                .unwrap()
                .query_row::<String, _, _>("SELECT profile FROM teammates WHERE id=?1", [id], |r| {
                    r.get(0)
                })
                .unwrap(),
        )
        .unwrap();
        let rs = v["routines"].as_array().unwrap();
        let r = rs.last().unwrap();
        assert_eq!(r["trigger"]["kind"], "manual");
        assert_eq!(r["watch"][0], "github:o/r");
        assert_eq!(r["may"], "suggest");
        assert_eq!(r["budget"]["runs_per_day"], 3);
        assert_eq!(r["project"], "/repo");
        assert_eq!(r["enabled"], true);
        assert_eq!(s.teammate(id).unwrap().unwrap().id, id);
        if id == "alpha" {
            assert_eq!(v["name"], "Alpha");
            assert_eq!(v["agent"], "claude");
            assert_eq!(v["model"], serde_json::Value::Null);
            assert_eq!(v["effort"], serde_json::Value::Null);
        } else {
            for (k, x) in [
                ("name", "Teammate Shared"),
                ("role", "Lead"),
                ("color", "#112233"),
                ("head", "diamond"),
                ("agent", "codex"),
                ("model", "m"),
                ("effort", "high"),
                ("job", "keep"),
            ] {
                assert_eq!(v[k], x);
            }
            assert_eq!(v["mystery"]["x"], 1);
        }
    }
}

#[test]
fn legacy_bot_migration_preserves_history_and_actions() {
    let t = Tmp::new("bothistory");
    let p = t.0.join("sequence.db");
    seed_bots(&p, &[("alpha", "Alpha")]);
    let c = rusqlite::Connection::open(&p).unwrap();
    c.execute_batch("INSERT INTO bot_runs(id,bot,occurrence,status,started_at) VALUES(41,'alpha','o','done',1); INSERT INTO bot_proposals(id,bot,run_id,fact_key,title,detail,action,created_at) VALUES(42,'alpha',41,'k','t','d','a',1); INSERT INTO bot_actions(proposal_id,thread_id,started_at) VALUES(42,43,1); INSERT INTO bot_outward(proposal_id,plan,updated_at) VALUES(42,'{}',1);").unwrap();
    drop(c);
    drop(Store::open(&p).unwrap());
    let c = rusqlite::Connection::open(&p).unwrap();
    assert_eq!(
        c.query_row::<i64, _, _>("SELECT id FROM bot_runs WHERE bot='alpha'", [], |r| r
            .get(0))
            .unwrap(),
        41
    );
    assert_eq!(
        c.query_row::<i64, _, _>("SELECT id FROM bot_proposals WHERE bot='alpha'", [], |r| r
            .get(0))
            .unwrap(),
        42
    );
    assert_eq!(
        c.query_row::<i64, _, _>(
            "SELECT thread_id FROM bot_actions WHERE proposal_id=42",
            [],
            |r| r.get(0)
        )
        .unwrap(),
        43
    );
    assert_eq!(
        c.query_row::<String, _, _>(
            "SELECT plan FROM bot_outward WHERE proposal_id=42",
            [],
            |r| r.get(0)
        )
        .unwrap(),
        "{}"
    );
}

#[test]
fn legacy_bot_migration_is_idempotent_on_reopen() {
    let t = Tmp::new("botreopen");
    let p = t.0.join("sequence.db");
    seed_bots(&p, &[("alpha", "Alpha")]);
    drop(Store::open(&p).unwrap());
    let c = rusqlite::Connection::open(&p).unwrap();
    let before: String = c
        .query_row("SELECT profile FROM teammates WHERE id='alpha'", [], |r| {
            r.get(0)
        })
        .unwrap();
    let count: i64 = c
        .query_row("SELECT count(*) FROM bot_runs", [], |r| r.get(0))
        .unwrap();
    drop(c);
    drop(Store::open(&p).unwrap());
    let c = rusqlite::Connection::open(&p).unwrap();
    let after: String = c
        .query_row("SELECT profile FROM teammates WHERE id='alpha'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(before, after);
    assert_eq!(
        count,
        c.query_row::<i64, _, _>("SELECT count(*) FROM bot_runs", [], |r| r.get(0))
            .unwrap()
    );
}

#[test]
fn legacy_single_routine_and_schema_29_flattened_routines_survive() {
    let t = Tmp::new("botshape");
    let p = t.0.join("sequence.db");
    seed_bots(&p, &[("old", "Old"), ("flat", "Flat")]);
    let c = rusqlite::Connection::open(&p).unwrap();
    c.execute("INSERT INTO teammates VALUES('old',?1,1,1)",[r#"{"id":"old","name":"Old Mate","agent":"claude","routine":{"prompt":"keep me","enabled":true},"nested":{"keep":7}}"#]).unwrap();
    c.execute("INSERT INTO teammates VALUES('flat',?1,1,1)",[r#"{"id":"flat","name":"Flat Mate","agent":"claude","routines":[{"trigger":{"kind":"once","at":1},"watch":["x"],"may":"read","budget":{"runs_per_day":1,"facts_per_run":1},"project":null,"enabled":false}],"unknown":{"a":[1,2]}}"#]).unwrap();
    drop(c);
    let s = Store::open(&p).unwrap();
    for id in ["old", "flat"] {
        let m = s.teammate(id).unwrap().unwrap();
        let v = serde_json::to_value(m).unwrap();
        assert_eq!(
            v["routines"].as_array().unwrap().len(),
            if id == "flat" { 2 } else { 1 }
        );
        if id == "old" {
            assert_eq!(v["routine"]["prompt"], "keep me");
            assert_eq!(v["nested"]["keep"], 7);
        } else {
            assert_eq!(v["routines"][0]["enabled"], false);
            assert_eq!(v["unknown"]["a"][1], 2);
        }
    }
}

#[test]
fn legacy_bot_migrates_to_teammate_once() {
    let t = Tmp::new("bots-once");
    let path = t.0.join("sequence.db");
    drop(Store::open(&path).unwrap());
    add_legacy_bots(&path);
    let s = Store::open(&path).unwrap();
    let all = s.teammates().unwrap();
    assert_eq!(all.len(), 3);
    let shared = s.teammate("shared").unwrap().unwrap();
    assert_eq!(shared.name, "Existing");
    assert_eq!(shared.agent, "codex");
    assert_eq!(shared.color, "#123456");
    assert!(shared.extra["kept"].as_bool().unwrap());
    let migrated = s.teammate("missing").unwrap().unwrap();
    assert_eq!(
        (
            migrated.id.as_str(),
            migrated.name.as_str(),
            migrated.agent.as_str()
        ),
        ("missing", "Legacy bot", "claude")
    );
    assert_eq!(migrated.color, "#0A84FF");
    assert_eq!(serde_json::to_value(migrated.head).unwrap(), "square");
    assert_eq!(migrated.model, None);
    // Changed contract (ticket 55): routines are typed on read and drop `enabled`, so the stored profile is read raw.
    let raw: String = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row(
            "SELECT profile FROM teammates WHERE id='missing'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let raw: serde_json::Value = serde_json::from_str(&raw).unwrap();
    let routine = &raw["routines"][0];
    assert_eq!(routine["trigger"]["kind"], "schedule");
    assert_eq!(routine["trigger"]["freq"], "weekdays");
    assert_eq!(routine["trigger"]["time"], "09:00");
    assert_eq!(routine["watch"][0], "github:acme/app");
    assert_eq!(routine["may"], "suggest");
    assert_eq!(routine["project"], "/work/app");
    assert_eq!(routine["budget"]["runs_per_day"], 4);
    assert_eq!(routine["budget"]["facts_per_run"], 12);
    assert!(routine["enabled"].as_bool().unwrap());
}

#[test]
fn a_disabled_legacy_bot_migrates_to_a_disabled_routine() {
    let t = Tmp::new("bots-disabled");
    let path = t.0.join("sequence.db");
    drop(Store::open(&path).unwrap());
    let mut bot: serde_json::Value = serde_json::from_str(&legacy_bot("off", "Off")).unwrap();
    bot["enabled"] = false.into();
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute(
        "INSERT INTO bots(id,def,created_at,updated_at) VALUES('off',?1,10,10)",
        [bot.to_string()],
    )
    .unwrap();
    c.execute_batch("PRAGMA user_version=28").unwrap();
    drop(c);
    let s = Store::open(&path).unwrap();
    let routines = s.teammate("off").unwrap().unwrap().routines;
    assert_eq!(routines.len(), 1);
    assert!(!routines[0].enabled);
    s.put_teammate(&s.teammate("off").unwrap().unwrap())
        .unwrap();
    let raw: String = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row("SELECT profile FROM teammates WHERE id='off'", [], |r| {
            r.get(0)
        })
        .unwrap();
    let raw: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(raw["routines"][0]["enabled"], false);
}

#[test]
fn legacy_bot_migration_preserves_history_and_proposals() {
    let t = Tmp::new("bots-history");
    let path = t.0.join("sequence.db");
    drop(Store::open(&path).unwrap());
    add_legacy_bots(&path);
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(
            "INSERT INTO bot_runs(bot,occurrence,status,started_at) VALUES('missing','slot-1','done',20);
             INSERT INTO bot_proposals(bot,run_id,fact_key,title,detail,action,created_at) VALUES('missing',1,'fact-1','Title','Detail','review',21);
             INSERT INTO bot_actions(proposal_id,started_at) VALUES(1,22);",
        )
        .unwrap();
    drop(Store::open(&path).unwrap());
    let c = rusqlite::Connection::open(&path).unwrap();
    assert_eq!(
        c.query_row::<i64, _, _>(
            "SELECT count(*) FROM bot_runs WHERE bot='missing'",
            [],
            |r| r.get(0)
        )
        .unwrap(),
        1
    );
    assert_eq!(
        c.query_row::<String, _, _>("SELECT bot FROM bot_proposals WHERE id=1", [], |r| r.get(0))
            .unwrap(),
        "missing"
    );
    let action_bot: String = c
        .query_row(
            "SELECT bot FROM bot_proposals p JOIN bot_actions a ON a.proposal_id=p.id WHERE p.id=1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(action_bot, "missing");
}

#[test]
fn legacy_bot_migration_is_idempotent() {
    let t = Tmp::new("bots-idempotent");
    let path = t.0.join("sequence.db");
    drop(Store::open(&path).unwrap());
    add_legacy_bots(&path);
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute(
            "INSERT INTO bot_runs(bot,occurrence,status,started_at) VALUES('missing','slot-1','done',20)",
            [],
        )
        .unwrap();
    let first = Store::open(&path).unwrap();
    let profile = serde_json::to_value(first.teammate("missing").unwrap().unwrap()).unwrap();
    drop(first);
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch("PRAGMA user_version=28")
        .unwrap();
    let second = Store::open(&path).unwrap();
    assert_eq!(
        serde_json::to_value(second.teammate("missing").unwrap().unwrap()).unwrap(),
        profile
    );
    assert_eq!(
        rusqlite::Connection::open(&path)
            .unwrap()
            .query_row::<i64, _, _>(
                "SELECT count(*) FROM bot_runs WHERE bot='missing'",
                [],
                |r| r.get(0)
            )
            .unwrap(),
        1
    );
}

#[test]
fn legacy_teammate_extra_fields_round_trip_after_bot_migration() {
    let t = Tmp::new("bots-extra");
    let path = t.0.join("sequence.db");
    drop(Store::open(&path).unwrap());
    add_legacy_bots(&path);
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute(
            "INSERT INTO teammates(id,profile,created_at,updated_at) VALUES('old-shape',?1,4,4)",
            [r#"{"id":"old-shape","name":"Old","agent":"codex","future_field":{"value":7}}"#],
        )
        .unwrap();
    let s = Store::open(&path).unwrap();
    let old = s.teammate("old-shape").unwrap().unwrap();
    assert_eq!(
        serde_json::to_value(old).unwrap()["future_field"]["value"],
        7
    );
}

fn version(path: &std::path::Path) -> i64 {
    rusqlite::Connection::open(path)
        .unwrap()
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap()
}

/// A database as version 3 left it: no `pinned` column.
fn old_db(path: &std::path::Path) {
    drop(Store::open(path).unwrap());
    let c = rusqlite::Connection::open(path).unwrap();
    c.execute_batch(
        "INSERT INTO memory(scope,key,body,source_agent,updated_at) VALUES('p','k','old note','',1);
         PRAGMA user_version=3;",
    )
    .unwrap();
    crate::common::drop_columns(&c, "memory", &["pinned"]);
    assert_eq!(version(path), 3);
}

#[test]
fn many_processes_migrating_one_old_store_all_succeed() {
    let t = Tmp::new("race");
    let path = t.0.join("sequence.db");
    old_db(&path);
    let n = 6;
    let gate = Arc::new(Barrier::new(n));
    let hs: Vec<_> = (0..n)
        .map(|_| {
            let (p, g) = (path.clone(), gate.clone());
            std::thread::spawn(move || {
                g.wait();
                Store::open(&p).map(|_| ()).map_err(|e| e.to_string())
            })
        })
        .collect();
    for h in hs {
        h.join().unwrap().expect("every opener must get through");
    }
    assert_eq!(version(&path), current_schema_version());
    let s = Store::open(&path).unwrap();
    assert!(
        s.pin_memory("p", "k", true).unwrap(),
        "the pinned column exists"
    );
}

#[test]
fn a_migration_that_stopped_after_the_alter_is_finished_not_repeated() {
    // A column that is already there (another process added it) must not be added twice.
    let t = Tmp::new("keep");
    let path = t.0.join("sequence.db");
    old_db(&path);
    drop(Store::open(&path).unwrap());
    assert_eq!(version(&path), current_schema_version());
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute_batch("PRAGMA user_version=3").unwrap();
    drop(Store::open(&path).unwrap());
    assert_eq!(version(&path), current_schema_version());
}

/// Integration of the wave 4 lanes: the only schema change is version 5 (thread kind, folder and the project list).
/// A version 4 database with every other table in place, rows in it, must reach 5 keeping those rows, and an empty
/// database must open straight at 5. The chat lane's cache-write usage fields are event fields only, not columns.
#[test]
fn a_full_version_4_store_chains_to_current_keeping_its_rows_and_an_empty_one_opens_at_current() {
    let t = Tmp::new("v4full");
    let path = t.0.join("sequence.db");
    // An empty database opens at the current version with the new columns and table.
    drop(Store::open(&path).unwrap());
    assert_eq!(version(&path), current_schema_version());
    // Make it what a build before wave 4 left: full schema, rows, no kind or project column and no projects table.
    let (thread, note) = {
        let s = Store::open(&path).unwrap();
        let id = s.create_thread("kept chat", "claude", None).unwrap();
        s.add_message(id, "user", "text", "hello").unwrap();
        (id, "kept note")
    };
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch(&format!(
            "INSERT INTO memory(scope,key,body,source_agent,updated_at) VALUES('p','k','{note}','',1);
             DROP TABLE projects; PRAGMA user_version=4;"
        ))
        .unwrap();
        crate::common::drop_columns(&c, "threads", &["kind", "project"]);
    }
    assert_eq!(version(&path), 4);
    let s = Store::open(&path).unwrap();
    assert_eq!(version(&path), current_schema_version());
    let th = s.thread(thread).unwrap().unwrap();
    assert_eq!(
        (th.title.as_str(), th.kind.as_str(), th.project.as_deref()),
        ("kept chat", "chat", None)
    );
    assert_eq!(
        s.messages(thread, 0, 100).unwrap().len(),
        1,
        "messages survive"
    );
    assert!(
        s.add_project("p", "p", "/p").unwrap(),
        "the projects table exists"
    );
    let c = rusqlite::Connection::open(&path).unwrap();
    let body: String = c
        .query_row("SELECT body FROM memory WHERE key='k'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(body, note, "memory rows survive");
}

/// Wave 61: a version 6 file (no `archived` column) opens, keeps its threads as not archived, and can archive one.
#[test]
fn a_version_6_store_gains_the_archived_column_and_keeps_its_threads() {
    let t = Tmp::new("v6arch");
    let path = t.0.join("sequence.db");
    let id = {
        let s = Store::open(&path).unwrap();
        s.create_thread("kept", "claude", None).unwrap()
    };
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute_batch("PRAGMA user_version=6;").unwrap();
    crate::common::drop_columns(&c, "threads", &["archived"]);
    drop(c);
    assert_eq!(version(&path), 6);
    let s = Store::open(&path).unwrap();
    assert_eq!(version(&path), current_schema_version());
    let th = s.thread(id).unwrap().unwrap();
    assert_eq!(th.title, "kept");
    assert!(!th.archived);
    assert!(s
        .set_archived(id, true, sequence_core::store::ArchiveSource::Menu)
        .unwrap());
    assert!(s.threads().unwrap()[0].archived);
}

#[test]
fn a_version_29_store_gains_routines_on_its_existing_teammates_and_keeps_its_rows() {
    let t = Tmp::new("v29-to-30");
    let p = t.0.join("sequence.db");
    seed_bots(&p, &[("alpha", "Alpha")]);
    let c = rusqlite::Connection::open(&p).unwrap();
    c.execute(
        "INSERT INTO teammates VALUES('alpha',?1,1,1)",
        [r#"{"id":"alpha","name":"Alpha Mate","agent":"codex"}"#],
    )
    .unwrap();
    c.execute(
        "INSERT INTO teammates VALUES('bystander',?1,2,2)",
        [r#"{"id":"bystander","name":"Bystander","agent":"claude"}"#],
    )
    .unwrap();
    c.execute_batch("PRAGMA user_version=29").unwrap();
    drop(c);
    let s = Store::open(&p).unwrap();
    assert_eq!(version(&p), current_schema_version());
    let alpha = s.teammate("alpha").unwrap().unwrap();
    assert_eq!(
        (alpha.name.as_str(), alpha.agent.as_str()),
        ("Alpha Mate", "codex")
    );
    assert_eq!(alpha.routines.len(), 1);
    assert!(s
        .teammate("bystander")
        .unwrap()
        .unwrap()
        .routines
        .is_empty());
}

// valid_until is far in the future: recall hides expired rows.
fn bot_memory_fixture(tag: &str, shared: bool) -> (Tmp, PathBuf) {
    let t = Tmp::new(tag);
    let path = t.0.join("sequence.db");
    drop(Store::open(&path).unwrap());
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute_batch("PRAGMA foreign_keys=OFF;
        INSERT INTO mem_homes(kind,id,home) VALUES('bot','same','ws-bot');
        INSERT INTO mem_entries(id,owner_kind,owner_id,layer,layer_key,home,text,kind,source,pinned,uses,version,created_at,updated_at,valid_until,deleted_at,superseded_by,reviewed)
          VALUES(71,'bot','same','bot','same','ws-bot','bot text','note','run:r',1,3,2,11,12,99999999999999,NULL,NULL,0);
        INSERT INTO mem_history(id,entry_id,version,op,text,by,at) VALUES(81,71,2,'update','prior bot text','bot:same',10);
        INSERT INTO mem_grants(bot,layer,layer_key,granted_by,granted_at) VALUES('same','workspace','ws-x','person',9);")
        .unwrap();
    if shared {
        c.execute_batch("INSERT INTO teammates(id,profile,created_at,updated_at) VALUES('same','profile bytes',1,2);
            INSERT INTO mem_homes(kind,id,home) VALUES('teammate','same','ws-team');
            INSERT INTO mem_entries(id,owner_kind,owner_id,layer,layer_key,home,text,kind,source,pinned,uses,version,created_at,updated_at,reviewed)
              VALUES(72,'teammate','same','person','same',NULL,'teammate text','fact','person',0,0,1,13,14,1);")
            .unwrap();
    }
    c.execute_batch("PRAGMA user_version=28;").unwrap();
    drop(c);
    (t, path)
}

#[test]
fn bot_memory_owner_migrates_to_teammate() {
    let (_t, path) = bot_memory_fixture("bot-owner", false);
    let before = rusqlite::Connection::open(&path).unwrap();
    let old: MemoryEntry = before.query_row("SELECT owner_kind,owner_id,layer,layer_key,home,pinned,uses,version,created_at,updated_at,valid_until,deleted_at,superseded_by,reviewed FROM mem_entries WHERE id=71", [], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?,r.get(8)?,r.get(9)?,r.get(10)?,r.get(11)?,r.get(12)?,r.get(13)?))).unwrap();
    let old_text: String = before
        .query_row("SELECT text FROM mem_entries WHERE id=71", [], |r| r.get(0))
        .unwrap();
    let old_meta: (String, String) = before
        .query_row("SELECT kind,source FROM mem_entries WHERE id=71", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    let old_history: (i64, i64, String, String, String, i64) = before
        .query_row(
            "SELECT id,version,op,text,by,at FROM mem_history WHERE entry_id=71",
            [],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )
        .unwrap();
    drop(before);
    let s = Store::open(&path).unwrap();
    let c = rusqlite::Connection::open(&path).unwrap();
    let current: MemoryEntry = c.query_row("SELECT owner_kind,owner_id,layer,layer_key,home,pinned,uses,version,created_at,updated_at,valid_until,deleted_at,superseded_by,reviewed FROM mem_entries WHERE id=71", [], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?,r.get(7)?,r.get(8)?,r.get(9)?,r.get(10)?,r.get(11)?,r.get(12)?,r.get(13)?))).unwrap();
    assert_eq!(current.0, "teammate");
    assert_eq!(
        (current.1, current.2, current.3, current.4, current.5, current.6, current.7, current.8),
        (old.1, old.2, old.3, old.4, old.5, old.6, old.7, old.8)
    );
    assert_eq!(
        (current.9, current.10, current.11, current.12, current.13),
        (old.9, old.10, old.11, old.12, old.13)
    );
    assert_eq!(
        c.query_row::<String, _, _>("SELECT text FROM mem_entries WHERE id=71", [], |r| r.get(0))
            .unwrap(),
        old_text
    );
    assert_eq!(
        c.query_row::<(String, String), _, _>(
            "SELECT kind,source FROM mem_entries WHERE id=71",
            [],
            |r| Ok((r.get(0)?, r.get(1)?))
        )
        .unwrap(),
        old_meta
    );
    let history: (i64, i64, String, String, String, i64) = c
        .query_row(
            "SELECT id,version,op,text,by,at FROM mem_history WHERE entry_id=71",
            [],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(history, old_history);
    assert_eq!(
        c.query_row::<String, _, _>(
            "SELECT home FROM mem_homes WHERE kind='teammate' AND id='same'",
            [],
            |r| r.get(0)
        )
        .unwrap(),
        "ws-bot"
    );
    assert_eq!(
        c.query_row::<i64, _, _>("SELECT count(*) FROM mem_homes WHERE id='same'", [], |r| r
            .get(0))
            .unwrap(),
        1
    );
    assert_eq!(
        c.query_row::<i64, _, _>(
            "SELECT count(*) FROM mem_grants WHERE bot='same' AND layer_key='ws-x'",
            [],
            |r| r.get(0)
        )
        .unwrap(),
        1
    );
    assert_eq!(s.mem_owned(&Who::Bot("same".into())).unwrap()[0].id, 71);
    assert_eq!(
        s.mem_recall(&Who::Bot("same".into()), &Place::default(), "bot text", 100)
            .unwrap()
            .picked[0]
            .entry
            .id,
        71
    );
}

#[test]
fn bot_memory_migration_preserves_shared_teammate_data() {
    let (_t, path) = bot_memory_fixture("bot-shared", true);
    let s = Store::open(&path).unwrap();
    let c = rusqlite::Connection::open(&path).unwrap();
    assert_eq!(
        c.query_row::<String, _, _>("SELECT profile FROM teammates WHERE id='same'", [], |r| r
            .get(0))
            .unwrap(),
        "profile bytes"
    );
    assert_eq!(
        c.query_row::<String, _, _>(
            "SELECT home FROM mem_homes WHERE kind='teammate' AND id='same'",
            [],
            |r| r.get(0)
        )
        .unwrap(),
        "ws-team"
    );
    let ids: Vec<i64> = s
        .mem_owned(&Who::Teammate("same".into()))
        .unwrap()
        .into_iter()
        .map(|e| e.id)
        .collect();
    assert!(ids.contains(&71) && ids.contains(&72), "{ids:?}");
}

#[test]
fn bot_memory_owner_migration_is_idempotent() {
    let (_t, path) = bot_memory_fixture("bot-idempotent", true);
    let s = Store::open(&path).unwrap();
    let first: Vec<(i64, String, String)> = {
        let c = rusqlite::Connection::open(&path).unwrap();
        let rows = c
            .prepare("SELECT id,owner_kind,text FROM mem_entries ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        rows
    };
    let first_history: Vec<(i64, i64, String, String, String, i64)> = {
        let c = rusqlite::Connection::open(&path).unwrap();
        let rows = c
            .prepare("SELECT id,entry_id,op,text,by,at FROM mem_history ORDER BY id")
            .unwrap()
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        rows
    };
    let first_home: Vec<(String, String, Option<String>)> = {
        let c = rusqlite::Connection::open(&path).unwrap();
        let rows = c
            .prepare("SELECT kind,id,home FROM mem_homes ORDER BY kind,id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        rows
    };
    drop(s);
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch("PRAGMA user_version=28;")
        .unwrap();
    let s = Store::open(&path).unwrap();
    let second: Vec<(i64, String, String)> = {
        let c = rusqlite::Connection::open(&path).unwrap();
        let rows = c
            .prepare("SELECT id,owner_kind,text FROM mem_entries ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        rows
    };
    assert_eq!(first, second);
    let c = rusqlite::Connection::open(&path).unwrap();
    let history: Vec<(i64, i64, String, String, String, i64)> = c
        .prepare("SELECT id,entry_id,op,text,by,at FROM mem_history ORDER BY id")
        .unwrap()
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let homes: Vec<(String, String, Option<String>)> = c
        .prepare("SELECT kind,id,home FROM mem_homes ORDER BY kind,id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(first_history, history);
    assert_eq!(first_home, homes);
    assert_eq!(
        s.mem_recall(&Who::Bot("same".into()), &Place::default(), "bot text", 100)
            .unwrap()
            .picked[0]
            .entry
            .id,
        71
    );
}

#[test]
fn a_version_30_store_moves_bot_memory_owners_to_teammates_keeping_its_rows() {
    let (_t, path) = bot_memory_fixture("bot-v30", true);
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch("PRAGMA user_version=30")
        .unwrap();
    assert_eq!(version(&path), 30);
    drop(Store::open(&path).unwrap());
    assert_eq!(version(&path), current_schema_version());
    let c = rusqlite::Connection::open(&path).unwrap();
    let rows: Vec<(i64, String, String)> = c
        .prepare("SELECT id,owner_kind,text FROM mem_entries ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        rows,
        vec![
            (71, "teammate".into(), "bot text".into()),
            (72, "teammate".into(), "teammate text".into())
        ]
    );
}

#[test]
fn a_version_31_store_gains_ticket_acceptance_keeping_its_tickets() {
    let tmp = Tmp::new("acceptance-v31");
    let path = tmp.0.join("sequence.db");
    drop(Store::open(&path).unwrap());
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute_batch(
        "INSERT INTO tickets(id,type,title,spec,checks,status,created_at,updated_at)
         VALUES(7,'backend','Old','spec','[\"old check\"]','queued',1,1);
         PRAGMA user_version=31;",
    )
    .unwrap();
    crate::common::drop_columns(&c, "tickets", &["acceptance"]);
    drop(c);
    assert_eq!(version(&path), 31);
    drop(Store::open(&path).unwrap());
    assert_eq!(version(&path), current_schema_version());
    let c = rusqlite::Connection::open(&path).unwrap();
    let row: (String, String, String) = c
        .query_row(
            "SELECT title,checks,acceptance FROM tickets WHERE id=7",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(row, ("Old".into(), "[\"old check\"]".into(), "[]".into()));
}

#[test]
fn a_version_32_store_preserves_unscoped_tickets() {
    let tmp = Tmp::new("factory-id-v32");
    let path = tmp.0.join("sequence.db");
    drop(Store::open(&path).unwrap());
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute_batch(
        "INSERT INTO tickets(id,type,title,spec,checks,status,created_at,updated_at)
         VALUES(7,'backend','Old','spec','[]','queued',1,1);
         PRAGMA user_version=32;",
    )
    .unwrap();
    crate::common::drop_columns(&c, "tickets", &["factory_id"]);
    drop(c);
    assert_eq!(version(&path), 32);
    let store = Store::open(&path).unwrap();
    assert_eq!(version(&path), current_schema_version());
    let tickets = store.tickets(None).unwrap();
    assert_eq!(tickets.len(), 1);
    assert_eq!(tickets[0].title, "Old");
    let c = rusqlite::Connection::open(&path).unwrap();
    let scope: Option<String> = c
        .query_row("SELECT factory_id FROM tickets WHERE id=7", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(scope, None);
}

/// 836: a version 41 store (no `threads.imported`, no read-only guard) upgrades keeping its threads and messages; none of
/// them is an imported session, so each still takes a message.
#[test]
fn a_version_41_store_gains_imported_sessions_keeping_its_threads_and_messages() {
    let t = Tmp::new("v41imported");
    let path = t.0.join("sequence.db");
    let id = {
        let s = Store::open(&path).unwrap();
        let id = s.create_thread("kept", "claude", None).unwrap();
        s.add_message(id, "user", "text", "hello").unwrap();
        id
    };
    let made = |c: &rusqlite::Connection| -> i64 {
        c.query_row(
            "SELECT (SELECT count(*) FROM pragma_table_info('threads') WHERE name='imported')
               + (SELECT count(*) FROM sqlite_master WHERE name IN ('threads_imported','imported_read_only'))",
            [],
            |r| r.get(0),
        )
        .unwrap()
    };
    let c = rusqlite::Connection::open(&path).unwrap();
    assert_eq!(
        made(&c),
        3,
        "a current store has the column, its index and the guard"
    );
    c.execute_batch(
        "DROP TRIGGER imported_read_only; DROP INDEX threads_imported;
         DROP TRIGGER imported_sealed; DROP TRIGGER imported_kept; DROP TRIGGER imported_not_replaced;
         DROP TRIGGER imported_stays; DROP TABLE imported_keys;
         PRAGMA user_version=41;",
    )
    .unwrap();
    crate::common::drop_columns(&c, "threads", &["imported"]);
    assert_eq!((version(&path), made(&c)), (41, 0));
    let s = Store::open(&path).unwrap();
    assert_eq!(version(&path), current_schema_version());
    assert!(current_schema_version() >= 42);
    assert_eq!(made(&c), 3);
    assert_eq!(s.thread(id).unwrap().unwrap().title, "kept");
    assert_eq!(s.imported_key(id).unwrap(), None);
    s.add_message(id, "agent", "text", "still writable")
        .unwrap();
    let bodies: Vec<String> = s
        .messages(id, 0, 100)
        .unwrap()
        .into_iter()
        .map(|m| m.body)
        .collect();
    assert_eq!(bodies, ["hello", "still writable"]);
}

/// Upgrade 52: the join links a store kept admit nobody after it (their rows go), and an invitation made for one person
/// (the control) is still there, pending.
#[test]
fn a_version_51_store_loses_its_join_links_and_keeps_its_invitations() {
    let t = Tmp::new("v52-links");
    let path = t.0.join("sequence.db");
    let s = Store::open(&path).unwrap();
    let ws = s.create_workspace("Team", "ana").unwrap().id;
    let inv = s
        .workspace_invite(
            &sequence_core::members::Loopback::default(),
            &ws,
            "ana",
            "kim",
            sequence_core::members::Role::Member,
        )
        .unwrap();
    drop(s);
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute_batch(&format!(
        "INSERT INTO invite_links(code,project,role,invited_by,max_uses,uses,state,created_at,expires_at)
         VALUES('inv_old','workspace:{ws}','member','ana',5,0,'open',1,9999999999999);
         PRAGMA user_version=51;"
    ))
    .unwrap();
    drop(c);
    let s = Store::open(&path).unwrap();
    assert_eq!(version(&path), current_schema_version());
    let c = rusqlite::Connection::open(&path).unwrap();
    let links: i64 = c
        .query_row("SELECT COUNT(*) FROM invite_links", [], |r| r.get(0))
        .unwrap();
    assert_eq!(links, 0, "no join link is left to admit anyone");
    let kept = s
        .invites(&sequence_core::workspaces::member_key(&ws))
        .unwrap();
    assert!(
        kept.iter()
            .any(|i| i.code == inv.code && i.state == "pending"),
        "control: the invitation stays: {kept:?}"
    );
}

#[test]
fn a_version_54_store_creates_rooms_backfills_threads_and_supports_channel() {
    let t = Tmp::new("v55-rooms");
    let path = t.0.join("sequence.db");
    let s = Store::open(&path).unwrap();
    let tid = s.create_thread("Pre-v55 thread", "claude", None).unwrap();
    drop(s);

    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute_batch(
        "DROP TRIGGER IF EXISTS threads_rooms_au;
         DROP TABLE IF EXISTS rooms;
         PRAGMA user_version=54;",
    )
    .unwrap();
    drop(c);

    let migrated = Store::open(&path).unwrap();
    assert_eq!(version(&path), current_schema_version());
    let room = migrated
        .room_by_thread_id(tid)
        .unwrap()
        .expect("v54 thread must backfill into rooms");
    assert!(sequence_core::ids::is_valid_uuid_v7(&room.room_uid));
    assert_eq!(room.thread_id, Some(tid));

    let ch = migrated
        .create_thread_as("Engineering", "claude", None, "channel", Some("/work/app"))
        .unwrap();
    let ch_room = migrated
        .room_by_thread_id(ch)
        .unwrap()
        .expect("channel thread must create a channel room");
    assert_eq!(ch_room.kind, sequence_core::ids::RoomKind::Channel);
}
