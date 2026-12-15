//! Incremental importer from Nova's local SQLite `Store` threads and messages into `BrainStore`.
use crate::brain::store::{BrainStore, NewChunk, Source};
use crate::brain::{scrub, split, Author, ImportReport};
use rusqlite::Result;
use serde_json::Value;

pub const KIND: &str = "store";

fn message_text(body: &str) -> String {
    let trimmed = body.trim();
    if trimmed.starts_with('{') {
        if let Ok(Value::Object(map)) = crate::json_from_str::<Value>(trimmed) {
            if let Some(s) = map
                .get("delta")
                .or_else(|| map.get("text"))
                .and_then(Value::as_str)
            {
                return s.trim().to_string();
            }
        }
    }
    trimmed.to_string()
}

/// Incrementally indexes human and assistant messages from `store` into `brain`.
/// Tracks progress per thread via `brain_source.offset` (`messages.id`) so re-runs are idempotent.
pub fn import_from_store(brain: &mut BrainStore, store: &crate::Store) -> Result<ImportReport> {
    let start = std::time::Instant::now();
    let mut report = ImportReport::default();
    let threads = store.threads()?;
    for thread in threads {
        let key = format!("store:thread:{}", thread.id);
        let old = brain.source(&key)?;
        let cursor = old.as_ref().map_or(0, |s| s.offset);
        let msgs = store.messages_between(thread.id, cursor + 1, i64::MAX)?;
        if msgs.is_empty() {
            if old.is_some() {
                report.unchanged += 1;
            }
            continue;
        }

        let tx = brain.begin()?;
        let last_id = msgs.last().map_or(cursor, |m| m.id);
        let mut src = old.clone().unwrap_or(Source {
            kind: KIND.into(),
            path: key,
            ..Default::default()
        });
        src.cite = format!("thread:{}", thread.id);
        src.project = thread.project.clone().unwrap_or_default();
        src.size = last_id;
        src.mtime = thread.updated_at;
        src.offset = last_id;
        src.line += msgs.len() as i64;
        src.id = brain.put_source(&src)?;
        report.files += 1;

        let session = format!("thread-{}", thread.id);
        for m in &msgs {
            let (author, signal) = match (m.role.as_str(), m.kind.as_str()) {
                ("user", "text") => (Author::Human, "store_user"),
                ("agent", "text") => (Author::Assistant, "store_agent"),
                _ => continue,
            };
            let raw = message_text(&m.body);
            if raw.is_empty() {
                continue;
            }
            report.lines += 1;
            report.bytes += raw.len() as u64;
            let (clean, redactions) = scrub(&raw);
            if clean.trim().is_empty() {
                continue;
            }
            for (idx, part) in split(&clean).iter().enumerate() {
                let r = if idx == 0 { redactions } else { 0 };
                brain.add_chunk(
                    src.id,
                    &NewChunk {
                        session: &session,
                        line: m.id,
                        part: idx as i64,
                        ts: m.created_at,
                        project: &src.project,
                        author,
                        signal,
                        text: part,
                        redactions: r,
                    },
                )?;
                report.added(author, r);
            }
        }
        tx.commit()?;
    }
    report.millis = start.elapsed().as_millis() as u64;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_store_messages_incrementally_and_redacts_secrets() {
        let store = crate::Store::memory_db().unwrap();
        let tid = store
            .create_thread_as("V2 architecture", "claude", None, "chat", Some("/work/app"))
            .unwrap();
        store
            .add_message(
                tid,
                "user",
                "text",
                "Use key sk-ant-api03-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa and add rooms table",
            )
            .unwrap();
        store
            .add_message(
                tid,
                "agent",
                "text",
                r#"{"type":"text","delta":"Implemented Schema v55 room_uid backfill."}"#,
            )
            .unwrap();
        store
            .add_message(tid, "agent", "thinking", "internal chain of thought")
            .unwrap();

        let mut brain = BrainStore::memory().unwrap();
        let first = import_from_store(&mut brain, &store).unwrap();
        assert_eq!(first.files, 1);
        assert_eq!(first.authors.get("human").copied(), Some(1));
        assert_eq!(first.authors.get("assistant").copied(), Some(1));
        assert!(first.redactions >= 1);

        let texts = brain.texts().unwrap();
        assert!(texts
            .iter()
            .any(|t| t.contains("Implemented Schema v55 room_uid backfill.")));
        assert!(!texts.iter().any(|t| t.contains("sk-ant-api03-aaaa")));
        assert!(!texts
            .iter()
            .any(|t| t.contains("internal chain of thought")));

        // Re-running without new messages is a no-op.
        let second = import_from_store(&mut brain, &store).unwrap();
        assert_eq!(second.chunks_added, 0);
        assert_eq!(second.unchanged, 1);

        // Appending a new human turn indexes only the newly added message.
        store
            .add_message(tid, "user", "text", "Verify sidebar snapshot performance.")
            .unwrap();
        let third = import_from_store(&mut brain, &store).unwrap();
        assert_eq!(third.chunks_added, 1);
        assert_eq!(third.authors.get("human").copied(), Some(1));
        assert!(brain
            .texts()
            .unwrap()
            .iter()
            .any(|t| t.contains("Verify sidebar snapshot performance.")));
    }
}
