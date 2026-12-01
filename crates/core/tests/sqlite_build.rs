// The bundled SQLite is trimmed in .cargo/config.toml (LIBSQLITE3_FLAGS) to keep seqd under its size budget.
// This pins what recall and the brain rely on, and what the trim must keep out.
use rusqlite::Connection;

fn options() -> Vec<String> {
    let c = Connection::open_in_memory().unwrap();
    let mut st = c
        .prepare("SELECT compile_options FROM pragma_compile_options")
        .unwrap();
    let rows = st.query_map([], |r| r.get::<_, String>(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

#[test]
fn keeps_the_features_the_store_uses() {
    let o = options();
    for need in ["ENABLE_FTS5", "DEFAULT_FOREIGN_KEYS", "THREADSAFE=1"] {
        assert!(o.iter().any(|x| x == need), "missing {need} in {o:?}");
    }
    let c = Connection::open_in_memory().unwrap();
    let ok: i64 = c
        .query_row("SELECT json_valid('{}')", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ok, 1);
}

#[test]
fn leaves_out_the_extras_nothing_uses() {
    let o = options();
    for gone in [
        "ENABLE_RTREE",
        "ENABLE_DBSTAT_VTAB",
        "SOUNDEX",
        "ENABLE_FTS3",
        "ENABLE_STAT4",
        "ENABLE_LOAD_EXTENSION=1",
    ] {
        assert!(!o.iter().any(|x| x == gone), "{gone} is back in {o:?}");
    }
}
