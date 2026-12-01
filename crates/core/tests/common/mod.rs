//! Shared by the store's integration tests (`mod common;`): the one source of the current schema version, and the one
//! way to fake an older store by dropping columns (ticket 966).
#![allow(dead_code)]

/// The store's current schema version, read from its declaration in `store.rs`. Tests that mean "an old store ends at
/// the current version" compare with this; only `store_migrate.rs` pins the number.
pub fn current_schema_version() -> i64 {
    let mut versions = include_str!("../../src/store.rs")
        .lines()
        .filter_map(|line| {
            line.strip_prefix("pub(crate) ")
                .unwrap_or(line)
                .strip_prefix("const SCHEMA_VERSION: i64 = ")
        });
    let value = versions.next().expect("SCHEMA_VERSION is missing");
    assert!(versions.next().is_none(), "duplicate SCHEMA_VERSION");
    value
        .split_once(';')
        .expect("SCHEMA_VERSION has no semicolon")
        .0
        .parse()
        .expect("invalid SCHEMA_VERSION")
}

/// Drop `columns` from `table` to fake the store an older build left. SQLite refuses to drop a column a trigger, index
/// or view still reads and names that object in the error: it is dropped first (the upgrade makes it again), so a new
/// trigger on an old column needs no change in any fixture.
pub fn drop_columns(conn: &rusqlite::Connection, table: &str, columns: &[&str]) {
    for column in columns {
        let sql = format!("ALTER TABLE {table} DROP COLUMN {column}");
        while let Err(e) = conn.execute_batch(&sql) {
            let e = e.to_string();
            let (kind, name) = dependent(&e).unwrap_or_else(|| panic!("{sql}: {e}"));
            conn.execute_batch(&format!("DROP {kind} \"{name}\""))
                .unwrap_or_else(|drop| panic!("{sql}: {e}; DROP {kind} {name}: {drop}"));
        }
    }
}

/// The object SQLite blames in "error in trigger NAME after drop column: ...".
fn dependent(error: &str) -> Option<(&'static str, &str)> {
    ["TRIGGER", "INDEX", "VIEW"].into_iter().find_map(|kind| {
        let rest = error
            .split_once(&format!("error in {} ", kind.to_lowercase()))?
            .1;
        Some((kind, rest.split_once(" after drop column")?.0))
    })
}
