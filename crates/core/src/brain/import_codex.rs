//! Import Codex CLI rollout transcripts under `.codex/sessions` into the Brain index.
use crate::brain::import_claude::{field, is_nova_cwd, read_line, LINE_MAX};
use crate::brain::store::{path_key, BrainStore, NewChunk, Source};
use crate::brain::{mtime_ms, parse_ts, scrub, split, Author, ImportReport};
use crate::history_import::open_session;
use rusqlite::Result;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub const KIND: &str = "codex";
const HEAD_BYTES: u64 = 16 * 1024;
const NOVA_PROJECT_SKIP: &str = "__nova_skip__";

fn hash_head(mut f: &File, len: u64) -> String {
    let mut buf = vec![];
    if f.seek(SeekFrom::Start(0)).is_ok() {
        let _ = f.take(len).read_to_end(&mut buf);
    }
    let mut s = String::new();
    for b in Sha256::digest(&buf).iter().take(16) {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// Imports every Codex rollout `.jsonl` under `<codex_home>/sessions` without following symlinks or
/// reading credential files.
pub fn import_codex(store: &mut BrainStore, codex_home: &Path) -> Result<ImportReport> {
    let start = std::time::Instant::now();
    let mut report = ImportReport::default();
    let full = std::path::absolute(codex_home);
    let root = full.as_deref().unwrap_or(codex_home);
    let sessions = root.join("sessions");
    let files = collect_sessions(&sessions, &mut report);
    for path in &files {
        report.files += 1;
        let rel = path
            .strip_prefix(root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| path.to_string_lossy().into_owned());
        import_file(store, root, path, &rel, &mut report)?;
    }
    report.millis = start.elapsed().as_millis() as u64;
    Ok(report)
}

fn collect_sessions(dir: &Path, report: &mut ImportReport) -> Vec<PathBuf> {
    let Ok(meta) = std::fs::symlink_metadata(dir) else {
        return Vec::new();
    };
    if meta.file_type().is_symlink() {
        report.skip("link");
        return Vec::new();
    }
    if !meta.is_dir() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), 0u32)];
    while let Some((cur, depth)) = stack.pop() {
        if depth > 8 {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&cur) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                report.skip("link");
            } else if ft.is_dir() {
                stack.push((p, depth + 1));
            } else if ft.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("jsonl"))
            {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

pub fn import_file(
    store: &mut BrainStore,
    root: &Path,
    path: &Path,
    cite: &str,
    report: &mut ImportReport,
) -> Result<()> {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        report.skip("unreadable_file");
        return Ok(());
    };
    if meta.file_type().is_symlink() {
        report.skip("link");
        return Ok(());
    }
    if !meta.is_file() {
        report.skip("not_a_file");
        return Ok(());
    }
    let key = path_key(path);
    let (size, mtime) = (meta.len() as i64, mtime_ms(&meta));
    let old = store.source(&key)?;
    if old
        .as_ref()
        .is_some_and(|s| s.size == size && s.mtime == mtime)
    {
        report.unchanged += 1;
        return Ok(());
    }
    let file = match open_session(root, path, u64::MAX) {
        Ok(f) => f,
        Err(why) => {
            report.skip(why);
            return Ok(());
        }
    };
    let mut src = old.clone().unwrap_or(Source {
        kind: KIND.into(),
        path: key.clone(),
        ..Default::default()
    });
    src.cite = cite.to_string();
    let appended = old.as_ref().is_some_and(|s| {
        s.offset <= size && hash_head(&file, (s.offset as u64).min(HEAD_BYTES)) == s.head
    });
    let tx = store.begin()?;
    if !appended && old.is_some() {
        report.rewritten += 1;
        report.chunks_removed += store.drop_chunks(src.id)?;
        src.offset = 0;
        src.line = 0;
        src.project.clear();
    }
    src.size = size;
    src.mtime = mtime;
    src.id = store.put_source(&src)?;

    let session_fallback = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut session_id = session_fallback;

    let read_res = (|| -> std::io::Result<Result<()>> {
        let mut f = &file;
        f.seek(SeekFrom::Start(src.offset as u64))?;
        let mut r = BufReader::with_capacity(1 << 16, f);
        let mut buf: Vec<u8> = Vec::with_capacity(1 << 16);
        loop {
            buf.clear();
            let (n, whole, over) = read_line(&mut r, &mut buf)?;
            if n == 0 || !whole {
                break;
            }
            src.offset += n as i64;
            src.line += 1;
            report.lines += 1;
            report.bytes += n as u64;
            if over || buf.len() > LINE_MAX {
                report.skip("line_too_long");
                continue;
            }
            let Ok(text_line) = std::str::from_utf8(&buf) else {
                report.skip("invalid_utf8");
                continue;
            };
            let trimmed = text_line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(rec) = serde_json::from_str::<Value>(trimmed) else {
                report.skip("bad_json");
                continue;
            };
            let payload = rec.get("payload").unwrap_or(&Value::Null);
            let ts = field(&rec, "timestamp").map_or(mtime, parse_ts);
            match (field(&rec, "type"), field(payload, "type")) {
                (Some("session_meta"), _) => {
                    if let Some(id) = field(payload, "id").filter(|s| !s.is_empty()) {
                        session_id = id.to_string();
                    }
                    if let Some(cwd) = field(payload, "cwd") {
                        src.project = if is_nova_cwd(cwd) {
                            NOVA_PROJECT_SKIP.into()
                        } else {
                            cwd.to_string()
                        };
                    }
                }
                (Some("event_msg"), Some("user_message"))
                    if field(payload, "kind").is_none_or(|k| k == "plain") =>
                {
                    if src.project == NOVA_PROJECT_SKIP {
                        continue;
                    }
                    let msg = field(payload, "message").unwrap_or_default().trim();
                    if msg.is_empty() {
                        continue;
                    }
                    if let Err(e) = push_chunks(
                        store,
                        &src,
                        &session_id,
                        src.line,
                        ts,
                        Author::Human,
                        "codex_user_message",
                        msg,
                        report,
                    ) {
                        return Ok(Err(e));
                    }
                }
                (Some("event_msg"), Some("agent_message")) => {
                    if src.project == NOVA_PROJECT_SKIP {
                        continue;
                    }
                    let msg = field(payload, "message").unwrap_or_default().trim();
                    if msg.is_empty() {
                        continue;
                    }
                    if let Err(e) = push_chunks(
                        store,
                        &src,
                        &session_id,
                        src.line,
                        ts,
                        Author::Assistant,
                        "codex_agent_message",
                        msg,
                        report,
                    ) {
                        return Ok(Err(e));
                    }
                }
                _ => {}
            }
        }
        Ok(Ok(()))
    })();

    if let Ok(Err(e)) = read_res {
        return Err(e);
    }
    src.mtime = mtime;
    src.head = hash_head(&file, (src.offset as u64).min(HEAD_BYTES));
    store.put_source(&src)?;
    tx.commit()
}

#[allow(clippy::too_many_arguments)]
fn push_chunks(
    store: &BrainStore,
    src: &Source,
    session: &str,
    line: i64,
    ts: i64,
    author: Author,
    signal: &'static str,
    raw: &str,
    report: &mut ImportReport,
) -> Result<()> {
    let (clean, redactions) = scrub(raw);
    if clean.trim().is_empty() {
        return Ok(());
    }
    for (idx, part) in split(&clean).iter().enumerate() {
        let r = if idx == 0 { redactions } else { 0 };
        store.add_chunk(
            src.id,
            &NewChunk {
                session,
                line,
                part: idx as i64,
                ts,
                project: &src.project,
                author,
                signal,
                text: part,
                redactions: r,
            },
        )?;
        report.added(author, r);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_codex_rollout_incrementally_skips_nova_cwd_and_redacts_secrets() {
        let dir = tempfile::tempdir().unwrap();
        let codex_home = dir.path().join(".codex");
        let day = codex_home.join("sessions/2026/05/01");
        std::fs::create_dir_all(&day).unwrap();

        let rollout = day.join("rollout-1.jsonl");
        let lines = [
            r#"{"timestamp":"2026-05-01T10:00:00Z","type":"session_meta","payload":{"id":"codex-s1","timestamp":"2026-05-01T10:00:00Z","cwd":"/work/nova-app"}}"#,
            r#"{"timestamp":"2026-05-01T10:00:01Z","type":"event_msg","payload":{"type":"user_message","kind":"plain","message":"Keep token sk-ant-api03-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa secret"}}"#,
            r#"{"timestamp":"2026-05-01T10:00:02Z","type":"event_msg","payload":{"type":"agent_message","message":"Using Schema v55 room_uid everywhere."}}"#,
        ];
        std::fs::write(&rollout, format!("{}\n", lines.join("\n"))).unwrap();

        let nova_rollout = day.join("rollout-nova.jsonl");
        let nova_lines = [
            r#"{"timestamp":"2026-05-01T10:01:00Z","type":"session_meta","payload":{"id":"nova-auto","timestamp":"2026-05-01T10:01:00Z","cwd":"/tmp/seq-run-42"}}"#,
            r#"{"timestamp":"2026-05-01T10:01:01Z","type":"event_msg","payload":{"type":"user_message","message":"Do not reindex Nova own harness run"}}"#,
        ];
        std::fs::write(&nova_rollout, format!("{}\n", nova_lines.join("\n"))).unwrap();

        let mut brain = BrainStore::memory().unwrap();
        let first = import_codex(&mut brain, &codex_home).unwrap();
        assert_eq!(first.files, 2);
        assert_eq!(first.authors.get("human").copied(), Some(1));
        assert_eq!(first.authors.get("assistant").copied(), Some(1));
        assert!(first.redactions >= 1);

        let texts = brain.texts().unwrap();
        assert!(texts.iter().any(|t| t.contains("Schema v55 room_uid")));
        assert!(!texts.iter().any(|t| t.contains("sk-ant-api03-aaaa")));
        assert!(!texts.iter().any(|t| t.contains("Do not reindex")));

        // Appending a new turn only imports the appended line.
        let mut content = std::fs::read_to_string(&rollout).unwrap();
        content.push_str(
            r#"{"timestamp":"2026-05-01T10:02:00Z","type":"event_msg","payload":{"type":"user_message","message":"Add UUIDv7 follow-up test."}}"#,
        );
        content.push('\n');
        std::fs::write(&rollout, content).unwrap();

        let second = import_codex(&mut brain, &codex_home).unwrap();
        assert_eq!(second.authors.get("human").copied(), Some(1));
        assert_eq!(second.authors.get("assistant").copied(), None);
        assert!(brain
            .texts()
            .unwrap()
            .iter()
            .any(|t| t.contains("Add UUIDv7 follow-up test.")));
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinks_and_never_reads_codex_auth_file() {
        let dir = tempfile::tempdir().unwrap();
        let codex_home = dir.path().join(".codex");
        let day = codex_home.join("sessions/2026/05/01");
        std::fs::create_dir_all(&day).unwrap();
        std::fs::write(codex_home.join("auth.json"), r#"{"token":"do-not-read"}"#).unwrap();

        let outside = dir.path().join("outside.jsonl");
        std::fs::write(
            &outside,
            r#"{"type":"session_meta","payload":{"id":"ext","cwd":"/tmp/x"}}"#,
        )
        .unwrap();
        std::os::unix::fs::symlink(&outside, day.join("linked.jsonl")).unwrap();

        let mut brain = BrainStore::memory().unwrap();
        let report = import_codex(&mut brain, &codex_home).unwrap();
        assert_eq!(report.chunks_added, 0);
        assert_eq!(report.skipped.get("link").copied(), Some(1));
    }
}
