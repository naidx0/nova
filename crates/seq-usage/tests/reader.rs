//! The Usage view's reader: `usage.db` held open across reads, so a read does not open the file and warm its pages
//! again. It must still see every commit another connection makes, and follow a file that was replaced.
use seq_usage::*;
use std::path::{Path, PathBuf};

const T0: i64 = 1_800_000_000_000;

fn row(ts: i64, tokens: u64) -> RunUsage {
    RunUsage {
        provider: "claude".into(),
        account_id: "acc".into(),
        session_id: format!("s-{ts}"),
        project: "p".into(),
        model: "claude-sonnet-4-5".into(),
        ts,
        input: tokens,
        output: 0,
        cache_write: 0,
        cache_read: 0,
        reasoning: 0,
        request_id: None,
        task_class: RunClass::ChatTurn,
    }
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("seq-usage-reader-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The tokens of every row the reader sees, `None` while there is no file.
fn tokens(r: &mut Reader) -> Option<u64> {
    let u = r.get()?;
    let mut n = 0;
    u.each_event(0, |e| n += e.tokens).unwrap();
    Some(n)
}

fn tz() -> jiff::tz::TimeZone {
    jiff::tz::TimeZone::UTC
}

#[test]
fn no_file_reads_as_none_until_one_is_written() {
    let d = scratch("none");
    let mut r = Reader::new(d.join("usage.db"), tz());
    assert_eq!(tokens(&mut r), None);
    let w = Usage::open(d.join("usage.db"), tz()).unwrap();
    w.insert_run(row(T0, 5)).unwrap();
    assert_eq!(tokens(&mut r), Some(5));
    drop((r, w));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_held_reader_sees_every_later_commit() {
    let d = scratch("wal");
    let w = Usage::open(d.join("usage.db"), tz()).unwrap();
    w.insert_run(row(T0, 1)).unwrap();
    let mut r = Reader::new(d.join("usage.db"), tz());
    assert_eq!(tokens(&mut r), Some(1));
    for i in 1..=3 {
        w.insert_run(row(T0 + i, 10)).unwrap();
        assert_eq!(tokens(&mut r), Some(1 + 10 * i as u64), "commit {i}");
    }
    drop((r, w));
    let _ = std::fs::remove_dir_all(&d);
}

/// A file nobody had open when the reader opened it (no `-wal` beside it) is not frozen: the writer that opens it
/// later is still seen. A read-only open makes such a file `immutable`, which would never see it.
#[test]
fn a_reader_opened_before_the_writer_sees_its_commits() {
    let d = scratch("late-writer");
    let db = d.join("usage.db");
    {
        let w = Usage::open(&db, tz()).unwrap();
        w.insert_run(row(T0, 2)).unwrap();
    }
    assert!(!wal(&db).exists(), "the last close removes the journal");
    let mut r = Reader::new(&db, tz());
    assert_eq!(tokens(&mut r), Some(2));
    let w = Usage::open(&db, tz()).unwrap();
    w.insert_run(row(T0 + 1, 3)).unwrap();
    assert_eq!(tokens(&mut r), Some(5));
    drop((r, w));
    let _ = std::fs::remove_dir_all(&d);
}

fn wal(db: &Path) -> PathBuf {
    let mut p = db.as_os_str().to_owned();
    p.push("-wal");
    p.into()
}

/// A file deleted or replaced under the reader (possible where an open file can be unlinked) is followed: the reader
/// never keeps reading the old one.
#[cfg(unix)]
#[test]
fn a_replaced_or_removed_file_is_followed() {
    let d = scratch("replaced");
    let db = d.join("usage.db");
    let remove = |db: &Path| {
        for suffix in ["", "-wal", "-shm"] {
            let mut p = db.as_os_str().to_owned();
            p.push(suffix);
            let _ = std::fs::remove_file(PathBuf::from(p));
        }
    };
    {
        let w = Usage::open(&db, tz()).unwrap();
        w.insert_run(row(T0, 7)).unwrap();
    }
    let mut r = Reader::new(&db, tz());
    assert_eq!(tokens(&mut r), Some(7));
    remove(&db);
    assert_eq!(tokens(&mut r), None, "a removed file reads as none");
    {
        let w = Usage::open(&db, tz()).unwrap();
        w.insert_run(row(T0, 40)).unwrap();
    }
    assert_eq!(tokens(&mut r), Some(40), "the new file, not the old one");
    remove(&db);
    {
        let w = Usage::open(&db, tz()).unwrap();
        w.insert_run(row(T0, 900)).unwrap();
    }
    assert_eq!(tokens(&mut r), Some(900), "replaced between two reads");
    drop(r);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn project_history_uses_log_roots_and_the_usage_metadata() {
    let dir = scratch("history");
    for (root, model) in [
        (LogRoot::claude("fixture", &dir), "claude-sonnet-4-5"),
        (LogRoot::codex("fixture", &dir), "gpt-5.4"),
    ] {
        let folder = root.dir.join("folder");
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("sample.jsonl");
        let raw = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../tests/fixtures/sessions/bring-{}.jsonl",
            root.provider
        )))
        .unwrap();
        std::fs::write(&path, &raw).unwrap();
        std::fs::write(folder.join("other.json"), "{}").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&path, folder.join("alias.jsonl")).unwrap();
        assert_eq!(root.transcripts().collect::<Vec<_>>(), [path]);
        let mut meta = sources::SessionMeta::default();
        for line in raw.lines() {
            meta.observe(&root.provider, &serde_json::from_str(line).unwrap());
        }
        assert_eq!(meta.cwd, "FOLDER");
        assert_eq!(meta.model, model);
        assert_eq!(meta.session.len(), 36);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn project_history_does_not_switch_rollout_identity() {
    let mut meta = sources::SessionMeta::default();
    for id in ["first", "later"] {
        meta.observe(
            "codex",
            &serde_json::json!({"type":"session_meta","payload":{"id":id,"cwd":id}}),
        );
    }
    assert_eq!(
        (meta.session.as_str(), meta.cwd.as_str()),
        ("first", "first")
    );
}

#[test]
fn project_history_recognizes_runs_from_before_import_was_available() {
    let d = scratch("old-runs");
    let w = Usage::open(d.join("usage.db"), tz()).unwrap();
    w.insert_run(row(T0, 5)).unwrap();
    assert_eq!(w.nova_sessions().unwrap(), [format!("claude:s-{T0}")]);
    drop(w);
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn project_history_can_stop_after_the_newest_files_and_resume_in_stable_order() {
    let d = scratch("history-order");
    let root = LogRoot::codex("fixture", &d);
    std::fs::create_dir_all(&root.dir).unwrap();
    let paths = ["a.jsonl", "b.jsonl", "c.jsonl"].map(|name| root.dir.join(name));
    for (n, path) in paths.iter().enumerate() {
        let f = std::fs::File::create(path).unwrap();
        f.set_modified(
            std::time::UNIX_EPOCH + std::time::Duration::from_secs(if n == 2 { 10 } else { 5 }),
        )
        .unwrap();
    }
    let mut logs = root.transcripts();
    assert_eq!(logs.next().as_ref(), Some(&paths[2]));
    assert_eq!(logs.collect::<Vec<_>>(), paths[..2]);
    std::fs::remove_dir_all(d).unwrap();
}
