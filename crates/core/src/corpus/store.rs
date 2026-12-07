//! `corpus.db`: sources, documents (one row per external id, with its hash), chunks, a porter FTS5 index over the chunks
//! (title, text and the document's gloss) and one vector per chunk and model.
use super::{chunk, Document};
use crate::memembed::Embedder;
use rusqlite::{params, Connection, OptionalExtension, Result};
use sha2::{Digest, Sha256};
use std::path::Path;

const SCHEMA: &str = r"
CREATE TABLE IF NOT EXISTS corpus_source(
  id INTEGER PRIMARY KEY, kind TEXT NOT NULL, name TEXT NOT NULL UNIQUE, config TEXT NOT NULL DEFAULT '',
  acl TEXT NOT NULL DEFAULT '', cursor TEXT NOT NULL DEFAULT '', last_sync INTEGER NOT NULL DEFAULT 0,
  last_error TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS corpus_doc(
  id INTEGER PRIMARY KEY, source_id INTEGER NOT NULL, ext_id TEXT NOT NULL, hash TEXT NOT NULL, title TEXT NOT NULL,
  author TEXT NOT NULL DEFAULT '', ts INTEGER NOT NULL DEFAULT 0, url TEXT NOT NULL DEFAULT '', acl TEXT NOT NULL DEFAULT '',
  summary TEXT NOT NULL DEFAULT '', gloss TEXT NOT NULL DEFAULT '', summarized INTEGER NOT NULL DEFAULT 0,
  UNIQUE(source_id, ext_id));
CREATE INDEX IF NOT EXISTS corpus_doc_acl ON corpus_doc(acl);
CREATE TABLE IF NOT EXISTS corpus_chunk(
  id INTEGER PRIMARY KEY, doc_id INTEGER NOT NULL, part INTEGER NOT NULL, text TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS corpus_chunk_doc ON corpus_chunk(doc_id, part);
CREATE VIRTUAL TABLE IF NOT EXISTS corpus_fts USING fts5(title, text, gloss, tokenize='porter unicode61');
CREATE TABLE IF NOT EXISTS corpus_vec(
  chunk_id INTEGER NOT NULL, model TEXT NOT NULL, dim INTEGER NOT NULL, vec BLOB NOT NULL, PRIMARY KEY(chunk_id, model));
CREATE TABLE IF NOT EXISTS corpus_grant(
  key TEXT PRIMARY KEY, tags TEXT NOT NULL DEFAULT '[]');
PRAGMA user_version=1;
";

/// What storing a document did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Put {
    New,
    Changed,
    Same,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceRow {
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub config: String,
    pub acl: String,
    pub cursor: String,
    pub last_sync: i64,
    pub last_error: String,
}

pub struct CorpusStore {
    pub(crate) conn: Connection,
}

pub(crate) fn hash(doc: &Document, acl: &str) -> String {
    let mut h = Sha256::new();
    for part in [&doc.title, &doc.author, &doc.url, acl, &doc.text] {
        h.update(part.as_bytes());
        h.update([0]);
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// How long a connection waits on another one's lock.
const BUSY: std::time::Duration = std::time::Duration::from_millis(5000);

/// Runs `f` again while it fails "database is locked", up to [`BUSY`].
fn busy_retry<T>(mut f: impl FnMut() -> Result<T>) -> Result<T> {
    let until = std::time::Instant::now() + BUSY;
    loop {
        match f() {
            Err(rusqlite::Error::SqliteFailure(e, _))
                if e.code == rusqlite::ErrorCode::DatabaseBusy
                    && std::time::Instant::now() < until =>
            {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            other => return other,
        }
    }
}

impl CorpusStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let conn = Connection::open(path)?;
        // The app serves answers on one connection while the sync thread writes on another.
        conn.busy_timeout(BUSY)?;
        // SQLite answers the WAL switch on a fresh file "database is locked" at once, without the busy handler, while
        // another connection is opening it too (the answer thread and the sync thread at start): retry for as long as
        // the busy timeout would have waited.
        busy_retry(|| conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;"))?;
        busy_retry(|| conn.execute_batch(SCHEMA))?;
        Ok(CorpusStore { conn })
    }

    /// A connection that only reads: no journal switch, no schema, no pragma, so it never writes the files. One kept
    /// open sees every later commit; the events poll checks registrations on it each time the folder changes, where a
    /// fresh [`CorpusStore::open`] would write the files and wake its own watcher.
    pub fn open_read_only(path: impl AsRef<Path>) -> Result<Self> {
        let flags =
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
        Ok(CorpusStore {
            conn: Connection::open_with_flags(path, flags)?,
        })
    }

    /// A transaction that holds the write lock from its start. A deferred one reads on the snapshot it began with, and
    /// SQLite refuses to turn that read into a write once another connection has written: "database is locked" at once,
    /// past the busy timeout. Taking the lock first waits for the other write and reads what it wrote.
    fn write_tx(&mut self) -> Result<rusqlite::Transaction<'_>> {
        self.conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
    }

    pub fn memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Ok(CorpusStore { conn })
    }

    /// (sources, documents, chunks, vectors) stored.
    pub fn counts(&self) -> Result<(i64, i64, i64, i64)> {
        self.conn.query_row(
            "SELECT (SELECT count(*) FROM corpus_source), (SELECT count(*) FROM corpus_doc),
                    (SELECT count(*) FROM corpus_chunk), (SELECT count(*) FROM corpus_vec)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
    }

    /// The grants as stored: (key hex, tags), one row per computer the owner let read some of this corpus.
    pub fn corpus_grants(&self) -> Result<Vec<(String, Vec<String>)>> {
        let mut q = self
            .conn
            .prepare("SELECT key, tags FROM corpus_grant ORDER BY key")?;
        let rows = q.query_map([], |r| {
            let tags: String = r.get(1)?;
            Ok((
                r.get::<_, String>(0)?,
                crate::json_from_str(&tags).unwrap_or_default(),
            ))
        })?;
        rows.collect()
    }

    /// The tags `key` (hex) may read, replaced: `[]` means the public documents only. A tag no document uses grants
    /// nothing extra.
    pub fn set_grant(&self, key: &str, tags: &[String]) -> Result<()> {
        self.conn.execute(
            "INSERT INTO corpus_grant(key,tags) VALUES(?1,?2)
             ON CONFLICT(key) DO UPDATE SET tags=?2",
            params![
                key,
                crate::json_to_string(tags).unwrap_or_else(|_| "[]".into())
            ],
        )?;
        Ok(())
    }

    /// Take `key`'s grant away: `true` when it had one.
    pub fn revoke_grant(&self, key: &str) -> Result<bool> {
        Ok(self
            .conn
            .execute("DELETE FROM corpus_grant WHERE key=?1", [key])?
            == 1)
    }

    /// The source called `name`, made when it is new. A changed kind, config or tag updates the row; the cursor stays.
    pub fn source(&self, kind: &str, name: &str, config: &str, acl: &str) -> Result<SourceRow> {
        self.conn.execute(
            "INSERT INTO corpus_source(kind,name,config,acl) VALUES(?1,?2,?3,?4)
             ON CONFLICT(name) DO UPDATE SET kind=?1, config=?3, acl=?4",
            params![kind, name, config, acl],
        )?;
        self.source_named(name).map(|s| s.expect("just written"))
    }

    pub fn source_named(&self, name: &str) -> Result<Option<SourceRow>> {
        self.conn
            .query_row(
                "SELECT id,kind,name,config,acl,cursor,last_sync,last_error FROM corpus_source WHERE name=?1",
                [name],
                |r| {
                    Ok(SourceRow {
                        id: r.get(0)?,
                        kind: r.get(1)?,
                        name: r.get(2)?,
                        config: r.get(3)?,
                        acl: r.get(4)?,
                        cursor: r.get(5)?,
                        last_sync: r.get(6)?,
                        last_error: r.get(7)?,
                    })
                },
            )
            .optional()
    }

    pub fn set_cursor(&self, source_id: i64, cursor: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE corpus_source SET cursor=?2 WHERE id=?1",
            params![source_id, cursor],
        )?;
        Ok(())
    }

    pub fn finish_sync(&self, source_id: i64, at: i64, error: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE corpus_source SET last_sync=?2, last_error=?3 WHERE id=?1",
            params![source_id, at, error],
        )?;
        Ok(())
    }

    /// Store `doc` (already redacted) under `source`. The same hash is no work; a changed document replaces its chunks,
    /// index rows and vectors and is marked for a new summary.
    pub fn put_doc(&mut self, source: &SourceRow, doc: &Document) -> Result<Put> {
        let acl = if doc.acl.is_empty() {
            source.acl.as_str()
        } else {
            doc.acl.as_str()
        };
        let h = hash(doc, acl);
        let tx = self.write_tx()?;
        let old: Option<(i64, String)> = tx
            .query_row(
                "SELECT id, hash FROM corpus_doc WHERE source_id=?1 AND ext_id=?2",
                params![source.id, doc.ext_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (id, put) = match old {
            Some((_, ref oh)) if *oh == h => return Ok(Put::Same),
            Some((id, _)) => {
                purge_chunks(&tx, id)?;
                tx.execute(
                    "UPDATE corpus_doc SET hash=?2,title=?3,author=?4,ts=?5,url=?6,acl=?7,summary='',gloss='',summarized=0 WHERE id=?1",
                    params![id, h, doc.title, doc.author, doc.ts, doc.url, acl],
                )?;
                (id, Put::Changed)
            }
            None => {
                tx.execute(
                    "INSERT INTO corpus_doc(source_id,ext_id,hash,title,author,ts,url,acl) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                    params![source.id, doc.ext_id, h, doc.title, doc.author, doc.ts, doc.url, acl],
                )?;
                (tx.last_insert_rowid(), Put::New)
            }
        };
        for (part, text) in chunk::split(&doc.text).iter().enumerate() {
            tx.execute(
                "INSERT INTO corpus_chunk(doc_id,part,text) VALUES(?1,?2,?3)",
                params![id, part as i64, text],
            )?;
            let cid = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO corpus_fts(rowid,title,text,gloss) VALUES(?1,?2,?3,'')",
                params![cid, doc.title, text],
            )?;
        }
        tx.commit()?;
        Ok(put)
    }

    /// Remove every document of `source` whose external id is not in `keep` (a source that lists everything it holds
    /// each pull: what it no longer lists is gone). Returns how many.
    pub fn drop_missing(&mut self, source_id: i64, keep: &[String]) -> Result<usize> {
        let tx = self.write_tx()?;
        let all: Vec<(i64, String)> = {
            let mut s = tx.prepare("SELECT id, ext_id FROM corpus_doc WHERE source_id=?1")?;
            let rows = s.query_map([source_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<Result<_>>()?
        };
        let mut n = 0;
        for (id, ext) in all {
            if !keep.contains(&ext) {
                purge_chunks(&tx, id)?;
                tx.execute("DELETE FROM corpus_doc WHERE id=?1", [id])?;
                n += 1;
            }
        }
        tx.commit()?;
        Ok(n)
    }

    /// Embed up to `limit` chunks that have no vector under `x`'s model. Best effort: a model that cannot embed now
    /// leaves the chunks for the next call. Returns how many were stored.
    pub fn embed_pending(&mut self, x: &dyn Embedder, limit: usize) -> Result<usize> {
        let rows: Vec<(i64, String)> = {
            let mut s = self.conn.prepare(
                "SELECT c.id, d.title || char(10) || c.text FROM corpus_chunk c JOIN corpus_doc d ON d.id=c.doc_id
                 WHERE c.id NOT IN (SELECT chunk_id FROM corpus_vec WHERE model=?1) ORDER BY c.id LIMIT ?2",
            )?;
            let r = s.query_map(params![x.model(), limit as i64], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
            r.collect::<Result<_>>()?
        };
        if rows.is_empty() {
            return Ok(0);
        }
        let texts: Vec<String> = rows.iter().map(|(_, t)| t.clone()).collect();
        let Some(vecs) = x.embed(&texts) else {
            return Ok(0);
        };
        let mut n = 0;
        let tx = self.write_tx()?;
        for ((id, _), v) in rows.iter().zip(vecs) {
            let bytes: Vec<u8> = v.iter().flat_map(|f| f.to_le_bytes()).collect();
            tx.execute(
                "INSERT OR REPLACE INTO corpus_vec(chunk_id,model,dim,vec) VALUES(?1,?2,?3,?4)",
                params![id, x.model(), v.len() as i64, bytes],
            )?;
            n += 1;
        }
        tx.commit()?;
        Ok(n)
    }
}

fn purge_chunks(tx: &rusqlite::Transaction, doc_id: i64) -> Result<()> {
    tx.execute(
        "DELETE FROM corpus_fts WHERE rowid IN (SELECT id FROM corpus_chunk WHERE doc_id=?1)",
        [doc_id],
    )?;
    tx.execute(
        "DELETE FROM corpus_vec WHERE chunk_id IN (SELECT id FROM corpus_chunk WHERE doc_id=?1)",
        [doc_id],
    )?;
    tx.execute("DELETE FROM corpus_chunk WHERE doc_id=?1", [doc_id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::CorpusStore;

    /// A read-only connection kept open sees what another connection commits later, and cannot write.
    #[test]
    fn a_read_only_store_sees_later_commits_and_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("corpus.db");
        drop(CorpusStore::open(&path).unwrap());
        let reader = CorpusStore::open_read_only(&path).unwrap();
        assert!(reader.sources().unwrap().is_empty());
        let writer = CorpusStore::open(&path).unwrap();
        writer.source("events", "feed", "", "").unwrap();
        assert_eq!(reader.sources().unwrap().len(), 1);
        assert!(reader.source("events", "other", "", "").is_err());
    }

    /// A write that reads first (put_doc asks whether the document is stored already) while another connection writes:
    /// it waits for that write, as the busy timeout says, instead of failing "database is locked" at once. Red before:
    /// a deferred transaction read on the old snapshot, and SQLite refuses to turn a stale read into a write.
    #[test]
    fn a_put_that_reads_first_waits_for_another_connections_write() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("corpus.db");
        let mut store = CorpusStore::open(&path).unwrap();
        let source = store.source("folder", "docs", "", "").unwrap();
        let other = rusqlite::Connection::open(&path).unwrap();
        other
            .execute_batch(
                "BEGIN IMMEDIATE; CREATE TABLE elsewhere(x); INSERT INTO elsewhere VALUES(1);",
            )
            .unwrap();
        let put = std::thread::spawn(move || {
            let doc = super::Document {
                ext_id: "a".into(),
                title: "Refund policy".into(),
                author: String::new(),
                ts: 0,
                url: String::new(),
                acl: String::new(),
                text: "Refunds are paid within five days.".into(),
            };
            store
                .put_doc(&source, &doc)
                .map(|_| ())
                .map_err(|e| e.to_string())
        });
        // The put must wait out its busy timeout, as crates/core/tests/fold_lock.rs does for the fold.
        // wait: a real SQLite write lock, held by another connection while the put reads and then wants to write.
        std::thread::sleep(std::time::Duration::from_millis(300));
        other.execute_batch("COMMIT").unwrap();
        put.join()
            .unwrap()
            .expect("the put waits for the other write");
    }

    /// The parallel case (a full nextest run, the app's answer thread and its sync thread): two connections opening one
    /// fresh store at the same moment both get it; neither fails "database is locked" on the WAL switch.
    #[test]
    fn connections_opening_one_fresh_store_at_once_all_get_it() {
        for round in 0..40 {
            let dir = std::env::temp_dir()
                .join(format!("seq-corpus-busy-{}-{round}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("corpus.db");
            let go = std::sync::Arc::new(std::sync::Barrier::new(8));
            let threads: Vec<_> = (0..8)
                .map(|_| {
                    let (path, go) = (path.clone(), go.clone());
                    std::thread::spawn(move || {
                        go.wait();
                        CorpusStore::open(&path)
                            .map(|_| ())
                            .map_err(|e| e.to_string())
                    })
                })
                .collect();
            for t in threads {
                if let Err(e) = t.join().unwrap() {
                    panic!("round {round}: {e}");
                }
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn grants_roundtrip_replace_and_revoke() {
        let s = CorpusStore::memory().unwrap();
        assert!(s.corpus_grants().unwrap().is_empty());
        let k = "aa".repeat(32);
        s.set_grant(&k, &["slack:leads".to_string()]).unwrap();
        s.set_grant(&"bb".repeat(32), &[]).unwrap();
        assert_eq!(
            s.corpus_grants().unwrap(),
            [
                (k.clone(), vec!["slack:leads".to_string()]),
                ("bb".repeat(32), vec![])
            ]
        );
        // Re-granting replaces the tag list, not add a second row.
        s.set_grant(&k, &["docs".to_string(), "hr".to_string()])
            .unwrap();
        assert_eq!(
            s.corpus_grants().unwrap()[0].1,
            ["docs".to_string(), "hr".to_string()]
        );
        assert!(s.revoke_grant(&k).unwrap());
        assert!(!s.revoke_grant(&k).unwrap(), "second revoke finds nothing");
        assert_eq!(s.corpus_grants().unwrap().len(), 1);
    }
}
