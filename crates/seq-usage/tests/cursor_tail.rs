//! Cursor memory: the bytes before the offset (not the first bytes of the file) tell a replaced
//! file from a grown one, rows written by earlier builds keep working, and an unchanged file is
//! skipped without being opened.
use seq_usage::*;
use std::io::Write;
use std::path::PathBuf;

fn tmp(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("sequ-tail-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn assistant(id: &str) -> String {
    format!(
        r#"{{"type":"assistant","timestamp":"2026-10-21T10:00:{id:0>2}Z","requestId":"r{id}","message":{{"id":"m{id}","model":"claude-sonnet-4-5","usage":{{"input_tokens":10,"output_tokens":10}}}}}}"#
    )
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

struct Case {
    root: PathBuf,
    file: PathBuf,
    db: PathBuf,
    r: LogRoot,
}

fn case(tag: &str) -> Case {
    let root = tmp(tag);
    let file = root.join("projects/p/s.jsonl");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let r = LogRoot::claude("a", &root);
    Case {
        db: root.join("usage.db"),
        root,
        file,
        r,
    }
}

fn open(c: &Case) -> Usage {
    Usage::open(&c.db, jiff::tz::TimeZone::UTC).unwrap()
}

/// Rewrite the cursor row the way a build before `tail` stored it: first 64 bytes in `head`.
fn make_legacy_row(c: &Case) {
    let bytes = std::fs::read(&c.file).unwrap();
    let db = rusqlite::Connection::open(&c.db).unwrap();
    db.execute(
        "UPDATE ingest_cursors SET head=?1, tail=''",
        [hex(&bytes[..bytes.len().min(64)])],
    )
    .unwrap();
}

#[test]
fn a_same_length_rewrite_with_new_mtime_is_reread_not_skipped() {
    let c = case("samelen");
    let u = open(&c);
    std::fs::write(&c.file, format!("{}\n{}\n", assistant("1"), assistant("2"))).unwrap();
    assert_eq!(u.scan(&c.r).unwrap(), 2);
    // Negative control: untouched, nothing to do.
    assert_eq!(u.scan(&c.r).unwrap(), 0);
    // Same length, different content, later mtime.
    std::thread::sleep(std::time::Duration::from_millis(30));
    std::fs::write(&c.file, format!("{}\n{}\n", assistant("3"), assistant("4"))).unwrap();
    assert_eq!(u.scan(&c.r).unwrap(), 2, "rewritten log must be read again");
    let _ = std::fs::remove_dir_all(&c.root);
}

#[test]
fn rows_from_before_tail_keep_their_offset_when_the_head_matches() {
    let c = case("legacy-ok");
    let u = open(&c);
    std::fs::write(&c.file, format!("{}\n", assistant("1"))).unwrap();
    assert_eq!(u.scan(&c.r).unwrap(), 1);
    make_legacy_row(&c);
    drop(u);
    let u = open(&c);
    // Not fully consumed any more (append), so the legacy head is what gets compared.
    let mut text = std::fs::read_to_string(&c.file).unwrap();
    text.push_str(&format!("{}\n", assistant("2")));
    std::fs::write(&c.file, text).unwrap();
    assert_eq!(u.scan(&c.r).unwrap(), 1, "continues, no replay");
    // The row was upgraded: it carries a tail and no head.
    let db = rusqlite::Connection::open(&c.db).unwrap();
    let (head, tail): (String, String) = db
        .query_row("SELECT head, tail FROM ingest_cursors", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert!(head.is_empty() && tail.ends_with("0a"), "{head:?} {tail:?}");
    let _ = std::fs::remove_dir_all(&c.root);
}

#[test]
fn rows_from_before_tail_notice_a_replaced_file_by_the_head() {
    let c = case("legacy-replaced");
    let u = open(&c);
    std::fs::write(&c.file, format!("{}\n", assistant("1"))).unwrap();
    assert_eq!(u.scan(&c.r).unwrap(), 1);
    make_legacy_row(&c);
    drop(u);
    let u = open(&c);
    std::fs::write(
        &c.file,
        format!(
            "{}\n{}\n{}\n",
            assistant("2"),
            assistant("3"),
            assistant("4")
        ),
    )
    .unwrap();
    assert_eq!(u.scan(&c.r).unwrap(), 3);
    let _ = std::fs::remove_dir_all(&c.root);
}

#[test]
fn a_database_without_the_tail_column_gets_it_and_trusts_the_old_row() {
    let c = case("nocolumn");
    let u = open(&c);
    std::fs::write(&c.file, format!("{}\n", assistant("1"))).unwrap();
    assert_eq!(u.scan(&c.r).unwrap(), 1);
    drop(u);
    let old = rusqlite::Connection::open(&c.db).unwrap();
    old.execute_batch("ALTER TABLE ingest_cursors DROP COLUMN tail")
        .unwrap();
    drop(old);
    let u = open(&c);
    let mut text = std::fs::read_to_string(&c.file).unwrap();
    text.push_str(&format!("{}\n", assistant("2")));
    std::fs::write(&c.file, text).unwrap();
    assert_eq!(u.scan(&c.r).unwrap(), 1);
    let _ = std::fs::remove_dir_all(&c.root);
}

#[test]
fn cursor_rows_from_before_the_head_column_keep_their_offset() {
    let c = case("migrate");
    std::fs::write(&c.file, format!("{}\n", assistant("1"))).unwrap();
    let u = open(&c);
    assert_eq!(u.scan(&c.r).unwrap(), 1);
    drop(u);
    let old = rusqlite::Connection::open(&c.db).unwrap();
    old.execute_batch("ALTER TABLE ingest_cursors DROP COLUMN head")
        .unwrap();
    drop(old);
    let u = open(&c);
    assert_eq!(u.scan(&c.r).unwrap(), 0, "old row trusted: no replay");
    std::fs::OpenOptions::new()
        .append(true)
        .open(&c.file)
        .unwrap()
        .write_all(format!("{}\n", assistant("2")).as_bytes())
        .unwrap();
    assert_eq!(u.scan(&c.r).unwrap(), 1, "continues from the old offset");
    let _ = std::fs::remove_dir_all(&c.root);
}
