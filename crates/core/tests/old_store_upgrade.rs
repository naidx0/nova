//! A store an older build made, at the schema a real one had (tests/fixtures/old-stores: the DDL of real stores, no rows),
//! with neutral rows in it, upgrades on open to a store holding every table, column, index and trigger a fresh store has,
//! and every command of the JSON surfaces (homeapi, chatapi, settingsapi, memapi) runs on it without a store error.
//! (Nov 5: the factory store, at schema 29, stopped its upgrade on `no such column: reviewed`, so Home and Factory showed
//! that raw SQL and no pilots.) Every store here is a temp file; nothing of the person's is opened.

use rusqlite::Connection;
use sequence_core::{chatapi, homeapi, memapi, settingsapi, Store};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Neutral rows an older build could have written (tests/fixtures/old-store-rows.sql).
const ROWS: &str = include_str!("fixtures/old-store-rows.sql");

fn fixtures() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/old-stores");
    let mut out: Vec<(String, String)> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "sql"))
        .map(|p| {
            (
                p.file_stem().unwrap().to_string_lossy().into_owned(),
                std::fs::read_to_string(&p).unwrap(),
            )
        })
        .collect();
    out.sort();
    out
}

fn temp(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("seq-old-store-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("sequence.db")
}

/// Every table's columns, and every index and trigger, by name.
fn shape(path: &Path) -> (BTreeMap<String, BTreeSet<String>>, BTreeSet<String>) {
    let c = Connection::open(path).unwrap();
    let tables: Vec<String> = c
        .prepare("SELECT name FROM sqlite_master WHERE type='table'")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let cols = tables
        .into_iter()
        .map(|t| {
            let cs = c
                .prepare(&format!("SELECT name FROM pragma_table_info('{t}')"))
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            (t, cs)
        })
        .collect();
    let named = c
        .prepare("SELECT name FROM sqlite_master WHERE type IN ('index','trigger') AND name NOT LIKE 'sqlite_%'")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    (cols, named)
}

/// What a fresh store has that `path` lacks.
fn missing(fresh: &Path, path: &Path) -> Vec<String> {
    let (fc, fi) = shape(fresh);
    let (mc, mi) = shape(path);
    let mut out = Vec::new();
    for (t, cs) in &fc {
        match mc.get(t) {
            None => out.push(format!("table {t}")),
            Some(have) => out.extend(cs.difference(have).map(|c| format!("column {t}.{c}"))),
        }
    }
    out.extend(fi.difference(&mi).map(|n| format!("index or trigger {n}")));
    out
}

/// Every command of every JSON surface, with no arguments: none may fail on the store's schema (a refusal for a
/// missing argument is fine).
fn schema_faults(main: &Store, factory: &Store) -> Vec<String> {
    let ctx = homeapi::Ctx {
        store: main,
        factory,
        now: 86_400_000,
        tz: jiff::tz::TimeZone::UTC,
        spend: Err("not read".into()),
    };
    let mut out = Vec::new();
    let mut check = |surface: &str, cmd: &str, r: Result<serde_json::Value, (&str, String)>| {
        if let Err((code, message)) = r {
            let m = message.to_ascii_lowercase();
            if code == "store" || m.contains("no such column") || m.contains("no such table") {
                out.push(format!("{surface} {cmd}: {code}: {message}"));
            }
        }
    };
    let none = json!({});
    for cmd in homeapi::COMMANDS {
        check(
            "home",
            cmd,
            homeapi::call(&ctx, cmd, &none).map_err(|e| (e.code, e.message)),
        );
    }
    for cmd in chatapi::COMMANDS {
        check(
            "chat",
            cmd,
            chatapi::call(main, cmd, &none).map_err(|e| (e.code, e.message)),
        );
    }
    for cmd in settingsapi::COMMANDS {
        check(
            "settings",
            cmd,
            settingsapi::call(main, cmd, &none).map_err(|e| (e.code, e.message)),
        );
    }
    for cmd in memapi::COMMANDS {
        check(
            "memory",
            cmd,
            memapi::call(main, cmd, &none).map_err(|e| (e.code, e.message)),
        );
    }
    out
}

#[test]
fn every_old_store_upgrades_to_the_fresh_schema_and_every_command_reads_it() {
    let all = fixtures();
    assert!(
        all.len() >= 3,
        "the old-store fixtures are found: {:?}",
        all.iter().map(|f| &f.0).collect::<Vec<_>>()
    );
    let fresh_path = temp("fresh");
    let fresh = Store::open(&fresh_path).unwrap();
    for (name, ddl) in all {
        let path = temp(&name);
        {
            let c = Connection::open(&path).unwrap();
            c.execute_batch(&ddl)
                .unwrap_or_else(|e| panic!("{name}: the fixture builds: {e}"));
            assert!(
                c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                    .unwrap()
                    < 40,
                "{name} is an old store"
            );
            c.execute_batch(ROWS)
                .unwrap_or_else(|e| panic!("{name}: the rows go in: {e}"));
        }
        let s = Store::open(&path)
            .unwrap_or_else(|e| panic!("{name}: an old store opens (it is upgraded): {e}"));
        assert_eq!(
            missing(&fresh_path, &path),
            Vec::<String>::new(),
            "{name}: the upgraded store has everything a fresh one has"
        );
        let ids: Vec<String> = s.teammates().unwrap().into_iter().map(|t| t.id).collect();
        assert_eq!(ids, ["ada", "bo", "cy"], "{name}: every pilot reads");
        assert_eq!(
            s.pilot_cards().unwrap().len(),
            3,
            "{name}: Home's pilots card"
        );
        assert_eq!(
            schema_faults(&s, &s),
            Vec::<String>::new(),
            "{name}: as the app's store"
        );
        // The factory store `factory.json` names, beside a fresh app store (how Home and Factory read it).
        assert_eq!(
            schema_faults(&fresh, &s),
            Vec::<String>::new(),
            "{name}: as the factory store"
        );
        drop(s);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
    drop(fresh);
    let _ = std::fs::remove_dir_all(fresh_path.parent().unwrap());
}

/// The scans see a planted fault: a store that lost a column and a table reports both, and the commands that read them
/// are schema faults, while the same store whole has none.
#[test]
fn the_checks_see_a_planted_fault() {
    let fresh_path = temp("plant-fresh");
    drop(Store::open(&fresh_path).unwrap());
    let path = temp("plant");
    let s = Store::open(&path).unwrap();
    assert_eq!(
        schema_faults(&s, &s),
        Vec::<String>::new(),
        "a whole store has none"
    );
    let c = Connection::open(&path).unwrap();
    c.execute_batch("DROP TABLE notifications;").unwrap();
    crate::common::drop_columns(&c, "goals", &["due_at"]);
    drop(c);
    let gaps = missing(&fresh_path, &path);
    assert!(
        gaps.contains(&"column goals.due_at".to_string())
            && gaps.contains(&"table notifications".to_string()),
        "{gaps:?}"
    );
    let faults = schema_faults(&s, &s);
    assert!(
        faults.iter().any(|f| f.starts_with("home home_overview")),
        "{faults:?}"
    );
    assert!(
        faults
            .iter()
            .any(|f| f.starts_with("settings notifications_list")),
        "{faults:?}"
    );
    drop(s);
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
    let _ = std::fs::remove_dir_all(fresh_path.parent().unwrap());
}
