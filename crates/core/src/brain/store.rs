//! `brain.db`: one row per file read (`brain_source`, with where the last import stopped), one per stored chunk
//! (`brain_chunk`, with its author and citation) and a porter FTS5 index over the chunks (`brain_fts`), the person's
//! words in their own column.
use super::Author;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, Result};
use std::path::Path;

const SCHEMA: &str = r"
CREATE TABLE IF NOT EXISTS brain_source(
  id INTEGER PRIMARY KEY,
  kind TEXT NOT NULL,
  path TEXT NOT NULL UNIQUE,
  cite TEXT NOT NULL,
  project TEXT NOT NULL DEFAULT '',
  size INTEGER NOT NULL DEFAULT 0,
  mtime INTEGER NOT NULL DEFAULT 0,
  offset INTEGER NOT NULL DEFAULT 0,
  line INTEGER NOT NULL DEFAULT 0,
  head TEXT NOT NULL DEFAULT ''
);
CREATE TABLE IF NOT EXISTS brain_chunk(
  id INTEGER PRIMARY KEY,
  source_id INTEGER NOT NULL,
  session TEXT NOT NULL DEFAULT '',
  line INTEGER NOT NULL,
  part INTEGER NOT NULL DEFAULT 0,
  ts INTEGER NOT NULL DEFAULT 0,
  project TEXT NOT NULL DEFAULT '',
  author TEXT NOT NULL,
  signal TEXT NOT NULL,
  text TEXT NOT NULL,
  redactions INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS brain_chunk_source ON brain_chunk(source_id);
CREATE VIRTUAL TABLE IF NOT EXISTS brain_fts USING fts5(human_text, other_text, tokenize='porter unicode61');
PRAGMA user_version=1;
";

/// A file the brain has read, and where its last import stopped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Source {
    pub id: i64,
    pub kind: String,
    pub path: String,
    pub cite: String,
    /// The project of the file's first line that named one (a transcript), so a memory file beside it can take it.
    pub project: String,
    pub size: i64,
    pub mtime: i64,
    /// Bytes consumed: the end of the last whole line read.
    pub offset: i64,
    /// Lines consumed.
    pub line: i64,
    /// Hash of the file's first bytes (a transcript) or of the whole file (a memory file), to tell an append from a
    /// rewrite.
    pub head: String,
}

/// One chunk to store. `text` is already redacted.
#[derive(Debug, Clone, PartialEq)]
pub struct NewChunk<'a> {
    pub session: &'a str,
    pub line: i64,
    pub part: i64,
    pub ts: i64,
    pub project: &'a str,
    pub author: Author,
    pub signal: &'static str,
    pub text: &'a str,
    pub redactions: u64,
}

pub struct BrainStore {
    pub(crate) conn: Connection,
}

impl BrainStore {
    /// Open (or make) the brain at `path`.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;")?;
        conn.execute_batch(SCHEMA)?;
        Ok(BrainStore { conn })
    }
    /// Open an existing brain for reading only (a host answering `query_user_brain`).
    pub fn open_read_only(path: impl AsRef<Path>) -> Result<Self> {
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        Ok(BrainStore { conn })
    }
    pub fn memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Ok(BrainStore { conn })
    }

    /// Rows inserted, changed or deleted on this connection since it opened.
    pub fn total_changes(&self) -> u64 {
        self.conn.total_changes()
    }

    /// (sources, chunks) stored.
    pub fn counts(&self) -> Result<(i64, i64)> {
        self.conn.query_row(
            "SELECT (SELECT count(*) FROM brain_source), (SELECT count(*) FROM brain_chunk)",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
    }

    /// Every stored chunk's text, for a re-scan.
    pub fn texts(&self) -> Result<Vec<String>> {
        let mut s = self
            .conn
            .prepare("SELECT text FROM brain_chunk ORDER BY id")?;
        let rows = s.query_map([], |r| r.get(0))?.collect();
        rows
    }

    /// (author, signal, text) of the chunks stored for the line `line` of the file at `path`, first part first.
    pub fn chunks_at(&self, path: &Path, line: i64) -> Result<Vec<(Author, String, String)>> {
        let mut s = self.conn.prepare(
            "SELECT c.author, c.signal, c.text FROM brain_chunk c JOIN brain_source s ON s.id=c.source_id
             WHERE s.path=?1 AND c.line=?2 ORDER BY c.part",
        )?;
        let rows = s
            .query_map(params![path_key(path), line], |r| {
                let a: String = r.get(0)?;
                Ok((
                    Author::parse(&a).unwrap_or(Author::AgentPrompt),
                    r.get(1)?,
                    r.get(2)?,
                ))
            })?
            .collect();
        rows
    }

    pub(crate) fn source(&self, path: &str) -> Result<Option<Source>> {
        self.conn
            .query_row(
                "SELECT id,kind,path,cite,project,size,mtime,offset,line,head FROM brain_source WHERE path=?1",
                params![path],
                |r| {
                    Ok(Source {
                        id: r.get(0)?,
                        kind: r.get(1)?,
                        path: r.get(2)?,
                        cite: r.get(3)?,
                        project: r.get(4)?,
                        size: r.get(5)?,
                        mtime: r.get(6)?,
                        offset: r.get(7)?,
                        line: r.get(8)?,
                        head: r.get(9)?,
                    })
                },
            )
            .optional()
    }

    /// Insert or update a source row; returns its id.
    pub(crate) fn put_source(&self, s: &Source) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO brain_source(kind,path,cite,project,size,mtime,offset,line,head) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)
             ON CONFLICT(path) DO UPDATE SET kind=excluded.kind, cite=excluded.cite, project=excluded.project,
               size=excluded.size, mtime=excluded.mtime, offset=excluded.offset, line=excluded.line, head=excluded.head",
            params![s.kind, s.path, s.cite, s.project, s.size, s.mtime, s.offset, s.line, s.head],
        )?;
        self.conn.query_row(
            "SELECT id FROM brain_source WHERE path=?1",
            params![s.path],
            |r| r.get(0),
        )
    }

    /// Drop every chunk of a source (it was rewritten); returns how many.
    pub(crate) fn drop_chunks(&self, source_id: i64) -> Result<u64> {
        self.conn.execute(
            "DELETE FROM brain_fts WHERE rowid IN (SELECT id FROM brain_chunk WHERE source_id=?1)",
            params![source_id],
        )?;
        Ok(self.conn.execute(
            "DELETE FROM brain_chunk WHERE source_id=?1",
            params![source_id],
        )? as u64)
    }

    pub(crate) fn add_chunk(&self, source_id: i64, c: &NewChunk) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO brain_chunk(source_id,session,line,part,ts,project,author,signal,text,redactions)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![
                source_id,
                c.session,
                c.line,
                c.part,
                c.ts,
                c.project,
                c.author.as_str(),
                c.signal,
                c.text,
                c.redactions as i64
            ],
        )?;
        let id = self.conn.last_insert_rowid();
        let (own, other) = if c.author.is_owner() {
            (c.text, "")
        } else {
            ("", c.text)
        };
        self.conn.execute(
            "INSERT INTO brain_fts(rowid,human_text,other_text) VALUES(?1,?2,?3)",
            params![id, own, other],
        )?;
        Ok(id)
    }

    /// The project a transcript in folder `dir` (a `projects/<p>` folder, path as stored) named, or `None`.
    pub(crate) fn project_of_dir(&self, dir: &str) -> Result<Option<String>> {
        let prefix = format!("{}/", dir.trim_end_matches('/'));
        self.conn
            .query_row(
                "SELECT project FROM brain_source WHERE kind='claude_code' AND project<>''
                 AND substr(path,1,length(?1))=?1 ORDER BY path LIMIT 1",
                params![prefix],
                |r| r.get(0),
            )
            .optional()
    }

    /// One write transaction, rolled back unless committed: an import that fails or panics part way leaves nothing.
    pub(crate) fn begin(&self) -> Result<rusqlite::Transaction<'_>> {
        rusqlite::Transaction::new_unchecked(&self.conn, rusqlite::TransactionBehavior::Deferred)
    }
}

/// A path as the brain stores it: forward slashes.
pub(crate) fn path_key(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}
