//! Append-only JSONL run log per thread: the source of truth for continue-by-retrieval.
//!
//! One file `{root}/{thread_id}.jsonl`. Each line is a [`Record`]. A tool result larger than
//! [`BLOB_MIN`] is written under `{root}/blobs/{sha256}` and the line keeps only the hash. Text is
//! redacted ([`crate::proof::redact`]) before it is stored. A trailing partial line left by a crash
//! is dropped on the next open.
use crate::event::{AgentEvent, StepStatus};
use crate::proof::{redact, sha256_hex};
use crate::sync::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Tool results at least this long are stored as a blob, not inline.
pub const BLOB_MIN: usize = 8 * 1024;

/// What a log line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    User,
    Assistant,
    ToolCall,
    ToolResult,
    ProviderSwitch,
    /// An approval prompt was raised (`name` the tool, `text` its label, `id` the prompt id).
    Ask,
    /// The prompt `id` was answered (`text` is `allow`, `allow_always` or `deny`).
    Answer,
    Claim,
    Evidence,
    Verdict,
    /// Whose turn it is (`text` `{"whose":"yours"}` or `{"whose":"friend"}`, [`crate::approval::Whose`]). A log from
    /// before keeps the whole policy here (`id` its hash, `text` the record with its `seat`).
    Policy,
    /// This computer sent a connector's call (`id` the stored row, `tool` its server and the tool): written only where
    /// the call is sent ([`dispatch_record`]), never made from an event, so nothing streamed, synced or printed is one.
    Dispatch,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClaimPayload {
    pub claim_id: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidencePayload {
    pub claim_id: String,
    pub action: String,
    pub check: String,
    pub exit_code: Option<i32>,
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerdictPayload {
    pub claim_id: String,
    pub verdict: crate::proof::Verdict,
}

/// One append-only line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub seq: u64,
    pub ts: i64,
    pub kind: Kind,
    pub provider: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// A tool call's MCP server and tool, as its step said them (`AgentEvent::Step` `tool`); `None` for the agent's
    /// own tools and for a record written before the field.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::event::StepTool::read"
    )]
    pub tool: Option<crate::event::StepTool>,
    /// The run the line belongs to: a `dispatch`'s run, and a step's when the store wrote it for a run
    /// ([`sink_run_event`]); `None` otherwise and on a line written before the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
}

/// One search hit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hit {
    pub thread_id: i64,
    pub seq: u64,
    pub kind: Kind,
    pub provider: String,
    pub snippet: String,
}

/// Most records one [`RunLog::read_page`] answers.
pub const PAGE_RECORDS: usize = 50;
/// Most body bytes one [`RunLog::read_page`] answers.
pub const PAGE_BYTES: usize = 16 * 1024;

/// One capped read: blob bodies inlined, `next_from` set when more records remain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    pub records: Vec<Record>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_from: Option<u64>,
}

impl Record {
    fn blank(kind: Kind, provider: &str) -> Self {
        Self {
            seq: 0,
            ts: 0,
            kind,
            provider: provider.to_string(),
            id: String::new(),
            name: String::new(),
            text: String::new(),
            blob: None,
            from: None,
            to: None,
            tool: None,
            run: None,
        }
    }

    /// The line's text, reading a blob when the line only kept the hash.
    pub fn body(&self, root: &Path) -> String {
        if let Some(hash) = &self.blob {
            if let Ok(s) = fs::read_to_string(root.join("blobs").join(hash)) {
                return s;
            }
        }
        self.text.clone()
    }
}

/// What this process knows of each thread's file in one folder: its last seq, and the length the file had then.
type Seqs = Arc<Mutex<HashMap<i64, (u64, u64)>>>;

/// One [`Seqs`] per folder: every sink builds its own `RunLog`, and an append must not read the whole file again.
static SEQS: std::sync::LazyLock<Mutex<HashMap<PathBuf, Seqs>>> =
    std::sync::LazyLock::new(Mutex::default);

/// A directory of per-thread JSONL files.
#[derive(Debug, Clone)]
pub struct RunLog {
    pub root: PathBuf,
    last_seq: Seqs,
    #[cfg(test)]
    recoveries: Arc<std::sync::atomic::AtomicUsize>,
}

impl RunLog {
    /// Create the directory (and `blobs/`) if needed.
    pub fn open(root: impl Into<PathBuf>) -> io::Result<Self> {
        let root = root.into();
        fs::create_dir_all(root.join("blobs"))?;
        Ok(Self::with_root(root))
    }

    /// Use `root` without creating it until the first append.
    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self::with_root(root.into())
    }

    fn with_root(root: PathBuf) -> Self {
        let mut all = SEQS.lock().unwrap_or_else(|e| e.into_inner());
        let last_seq = all.entry(root.clone()).or_default().clone();
        drop(all);
        Self {
            root,
            last_seq,
            #[cfg(test)]
            recoveries: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        }
    }

    pub fn path(&self, thread_id: i64) -> PathBuf {
        self.root.join(format!("{thread_id}.jsonl"))
    }

    /// Append `rec` (redacted; large text spilled to a blob). Returns the seq that was written.
    pub fn append(&self, thread_id: i64, mut rec: Record) -> io::Result<u64> {
        let mut sequences = self
            .last_seq
            .lock()
            .map_err(|_| io::Error::other("run log sequence lock poisoned"))?;
        fs::create_dir_all(self.root.join("blobs"))?;
        rec.name = redact(&rec.name);
        rec.text = redact(&rec.text);
        let indexed = format!("{} {}", rec.name, rec.text);
        if rec.text.len() >= BLOB_MIN {
            let hash = sha256_hex(rec.text.as_bytes());
            let blob = self.root.join("blobs").join(&hash);
            if !blob.exists() {
                fs::write(&blob, rec.text.as_bytes())?;
            }
            rec.blob = Some(hash);
            rec.text.clear();
        }
        let path = self.path(thread_id);
        // A file of another length was written, cut or removed by something else: it is the truth, so it is read again.
        let len = fs::metadata(&path).map_or(0, |m| m.len());
        let last = match sequences.get(&thread_id) {
            Some((last, at)) if *at == len => *last,
            _ => {
                #[cfg(test)]
                self.recoveries
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                sequences.remove(&thread_id);
                recover(&path)?
            }
        };
        rec.seq = last + 1;
        if rec.ts == 0 {
            rec.ts = now_ms();
        }
        let mut f = OpenOptions::new().create(true).append(true).open(&path)?;
        let mut line = crate::json_to_string(&rec).map_err(io::Error::other)?;
        line.push('\n');
        f.write_all(line.as_bytes())?;
        f.flush()?;
        sequences.insert(thread_id, (rec.seq, f.metadata()?.len()));
        self.index(thread_id, &rec, &indexed);
        drop(sequences);
        Ok(rec.seq)
    }

    /// Replace one record's body while retaining its sequence and JSONL position.
    pub fn redact(&self, thread_id: i64, seq: u64) -> io::Result<()> {
        let _sequences = self
            .last_seq
            .lock()
            .map_err(|_| io::Error::other("run log sequence lock poisoned"))?;
        let path = self.path(thread_id);
        if !path.exists() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "run log thread not found",
            ));
        }
        let original = fs::read(&path)?;
        let mut output = Vec::with_capacity(original.len());
        let mut found = false;
        let mut removed_blob = None;
        for line in original.split_inclusive(|&b| b == b'\n') {
            let (body, newline) = if line.ends_with(b"\n") {
                (&line[..line.len() - 1], &line[line.len() - 1..])
            } else {
                (line, &[][..])
            };
            if let Ok(mut rec) = crate::json_from_slice::<Record>(body) {
                if rec.seq == seq {
                    found = true;
                    removed_blob = rec.blob.take();
                    rec.text = "[redacted]".into();
                    let mut encoded = crate::json_to_vec(&rec).map_err(io::Error::other)?;
                    encoded.extend_from_slice(newline);
                    output.extend_from_slice(&encoded);
                    continue;
                }
            }
            output.extend_from_slice(line);
        }
        if !found {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "run log sequence not found",
            ));
        }
        let tmp = path.with_extension(format!("jsonl.tmp.{}", std::process::id()));
        {
            let mut file = OpenOptions::new()
                .create(true)
                .truncate(true)
                .write(true)
                .open(&tmp)?;
            file.write_all(&output)?;
            file.sync_all()?;
        }
        fs::rename(&tmp, &path)?;
        let db = rusqlite::Connection::open(self.root.join("index.db"));
        if let Ok(db) = db {
            let _ = ensure_fts(&db);
            let _ = db.execute(
                "DELETE FROM fts WHERE thread=?1 AND seq=?2",
                rusqlite::params![thread_id, seq as i64],
            );
        }
        if let Some(hash) = removed_blob {
            let still_referenced = output
                .split(|&b| b == b'\n')
                .filter_map(|line| crate::json_from_slice::<Record>(line).ok())
                .any(|rec| rec.blob.as_deref() == Some(hash.as_str()));
            if !still_referenced {
                let _ = fs::remove_file(self.root.join("blobs").join(hash));
            }
        }
        Ok(())
    }

    pub fn rebuild_index(&self) -> io::Result<()> {
        let _sequences = self
            .last_seq
            .lock()
            .map_err(|_| io::Error::other("run log sequence lock poisoned"))?;
        let tmp = self
            .root
            .join(format!("index.db.rebuild.{}", std::process::id()));
        OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        let result = (|| {
            let mut db = rusqlite::Connection::open(&tmp).map_err(io::Error::other)?;
            ensure_fts(&db).map_err(io::Error::other)?;
            let tx = db.transaction().map_err(io::Error::other)?;
            for entry in fs::read_dir(&self.root)? {
                let entry = entry?;
                let name = entry.file_name();
                let name = name.to_string_lossy();
                let Some(id) = name
                    .strip_suffix(".jsonl")
                    .and_then(|s| s.parse::<i64>().ok())
                else {
                    continue;
                };
                let text = fs::read_to_string(entry.path())?;
                for line in text.lines().filter(|line| !line.is_empty()) {
                    let rec: Record = crate::json_from_str(line).map_err(io::Error::other)?;
                    let body = match &rec.blob {
                        Some(hash) => fs::read_to_string(self.root.join("blobs").join(hash))?,
                        None => rec.text.clone(),
                    };
                    insert_index(&tx, id, &rec, &format!("{} {}", rec.name, body))
                        .map_err(io::Error::other)?;
                }
            }
            tx.commit().map_err(io::Error::other)?;
            db.close().map_err(|(_, e)| io::Error::other(e))?;
            fs::rename(&tmp, self.root.join("index.db"))
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result
    }

    /// Records matching `query` in `thread_id` (or every thread when `None`), restricted to
    /// `kinds` when that slice is not empty. FTS first; only a missing or broken index falls back
    /// to a linear scan of the JSONL files, never an empty answer from a healthy one.
    pub fn search(
        &self,
        query: &str,
        thread_id: Option<i64>,
        kinds: &[Kind],
        limit: usize,
    ) -> io::Result<Vec<Hit>> {
        let limit = limit.clamp(1, 200);
        match self.search_fts(
            query,
            thread_id.as_ref().map(std::slice::from_ref),
            kinds,
            limit,
        ) {
            Ok(hits) => Ok(hits),
            Err(_) => self.search_scan(query, thread_id, kinds, limit),
        }
    }

    /// [`Self::search`] over several threads at once (a Pilot's own sessions), best first; no thread, no hit.
    pub fn search_in(
        &self,
        query: &str,
        threads: &[i64],
        kinds: &[Kind],
        limit: usize,
    ) -> io::Result<Vec<Hit>> {
        let limit = limit.clamp(1, 200);
        if threads.is_empty() {
            return Ok(vec![]);
        }
        if let Ok(hits) = self.search_fts(query, Some(threads), kinds, limit) {
            return Ok(hits);
        }
        let mut hits = vec![];
        for t in threads {
            hits.extend(self.search_scan(query, Some(*t), kinds, limit)?);
        }
        hits.truncate(limit);
        Ok(hits)
    }

    fn search_fts(
        &self,
        query: &str,
        threads: Option<&[i64]>,
        kinds: &[Kind],
        limit: usize,
    ) -> io::Result<Vec<Hit>> {
        let index = self.root.join("index.db");
        // Opening would create an empty index that then answers every query with no hits.
        if !index.exists() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "run log index missing",
            ));
        }
        let db = rusqlite::Connection::open(index).map_err(io::Error::other)?;
        ensure_fts(&db).map_err(io::Error::other)?;
        let matched = fts_match(query);
        let mut sql = String::from("SELECT thread, seq, kind, provider, text FROM fts");
        let mut where_sql = Vec::new();
        if matched.is_some() {
            where_sql.push("fts MATCH ?1".into());
        }
        if let Some(ts) = threads {
            let list: Vec<String> = ts.iter().map(i64::to_string).collect();
            where_sql.push(format!("thread IN ({})", list.join(",")));
        }
        if !kinds.is_empty() {
            let list = kinds
                .iter()
                .filter_map(|k| crate::json_to_string(k).ok())
                // The column holds the JSON form, quotes included; enum names carry no `'`.
                .map(|k| format!("'{k}'"))
                .collect::<Vec<_>>()
                .join(",");
            where_sql.push(format!("kind IN ({list})"));
        }
        if !where_sql.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&where_sql.join(" AND "));
        }
        sql.push_str(if matched.is_some() {
            " ORDER BY rank LIMIT ?99"
        } else {
            " ORDER BY seq DESC LIMIT ?99"
        });
        sql = sql.replace("?99", &format!("?{}", 1 + matched.is_some() as i32));
        let mut stmt = db.prepare(&sql).map_err(io::Error::other)?;
        let map = |r: &rusqlite::Row| -> rusqlite::Result<Hit> {
            Ok(Hit {
                thread_id: r.get(0)?,
                seq: r.get::<_, i64>(1)? as u64,
                kind: crate::json_from_str(&r.get::<_, String>(2)?).unwrap_or(Kind::Assistant),
                provider: r.get(3)?,
                snippet: snippet(&r.get::<_, String>(4)?),
            })
        };
        let rows = match matched.as_deref() {
            Some(q) => stmt
                .query_map(rusqlite::params![q, limit as i64], map)
                .map_err(io::Error::other)?,
            None => stmt
                .query_map(rusqlite::params![limit as i64], map)
                .map_err(io::Error::other)?,
        };
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(io::Error::other)
    }

    fn search_scan(
        &self,
        query: &str,
        thread_id: Option<i64>,
        kinds: &[Kind],
        limit: usize,
    ) -> io::Result<Vec<Hit>> {
        let q = query.to_lowercase();
        let mut hits = Vec::new();
        for (id, recs) in self.scan_threads(thread_id)? {
            for rec in recs.into_iter().rev() {
                if !kinds.is_empty() && !kinds.contains(&rec.kind) {
                    continue;
                }
                let body = rec.body(&self.root);
                let hay = format!("{} {} {}", rec.name, rec.text, body).to_lowercase();
                if !q.is_empty() && !hay.contains(&q) {
                    continue;
                }
                hits.push(Hit {
                    thread_id: id,
                    seq: rec.seq,
                    kind: rec.kind,
                    provider: rec.provider,
                    snippet: snippet(&body),
                });
                if hits.len() >= limit {
                    return Ok(hits);
                }
            }
        }
        Ok(hits)
    }

    fn scan_threads(&self, thread_id: Option<i64>) -> io::Result<Vec<(i64, Vec<Record>)>> {
        let mut ids = match thread_id {
            Some(id) => vec![id],
            None => self.thread_ids()?,
        };
        ids.sort_unstable();
        ids.reverse();
        let mut out = Vec::new();
        for id in ids {
            out.push((id, self.read(id, 1, None)?));
        }
        Ok(out)
    }

    fn thread_ids(&self) -> io::Result<Vec<i64>> {
        let mut ids = Vec::new();
        let Ok(rd) = fs::read_dir(&self.root) else {
            return Ok(ids);
        };
        for ent in rd.flatten() {
            let name = ent.file_name();
            let name = name.to_string_lossy();
            if let Some(stem) = name.strip_suffix(".jsonl") {
                if let Ok(id) = stem.parse::<i64>() {
                    ids.push(id);
                }
            }
        }
        Ok(ids)
    }

    fn index(&self, thread_id: i64, rec: &Record, text: &str) {
        let Ok(db) = self.index_writer() else {
            return;
        };
        if ensure_fts(&db).is_err() {
            return;
        }
        let _ = insert_index(&db, thread_id, rec, text);
    }

    /// The connection an append indexes through. The index is derived from the JSONL, which is the record and is not
    /// synced either: a missing or corrupt index falls back to the scan and `rebuild_index` restores it. So an insert
    /// does not wait for the disk (`synchronous=OFF`); it waited on every event of every run, 2.5 ms each on Linux.
    fn index_writer(&self) -> rusqlite::Result<rusqlite::Connection> {
        let db = rusqlite::Connection::open(self.root.join("index.db"))?;
        db.pragma_update(None, "synchronous", "OFF")?;
        Ok(db)
    }

    /// Like [`Self::read`] but at most [`PAGE_RECORDS`] records and [`PAGE_BYTES`] of body text.
    /// A blob body that does not fit is cut with a marker naming its seq.
    pub fn read_page(&self, thread_id: i64, from: u64, to: Option<u64>) -> io::Result<Page> {
        let mut records = Vec::new();
        let mut used = 0usize;
        let mut next_from = None;
        for mut rec in self.read(thread_id, from, to)? {
            let left = PAGE_BYTES - used;
            let mut body = rec.body(&self.root);
            if records.len() >= PAGE_RECORDS
                || left == 0
                || (rec.blob.is_none() && body.len() > left && !records.is_empty())
            {
                next_from = Some(rec.seq);
                break;
            }
            if body.len() > left {
                let mut cut = left;
                while !body.is_char_boundary(cut) {
                    cut -= 1;
                }
                body.truncate(cut);
                body.push_str(&format!("\n[truncated, read seq {}]", rec.seq));
                used = PAGE_BYTES;
            } else {
                used += body.len();
            }
            rec.text = body;
            records.push(rec);
        }
        Ok(Page { records, next_from })
    }

    pub fn read_recent(&self, thread_id: i64) -> io::Result<Vec<Record>> {
        let mut records = self.read(thread_id, 1, None)?;
        let excess = records.len().saturating_sub(20);
        records.drain(..excess);
        Ok(records)
    }

    /// Records with `from <= seq <= to` (`to` is inclusive; `None` means through the end). A read never writes: a last
    /// line with no newline is one the writer is still writing (or a crash cut), so it is skipped and left for the
    /// writer to repair ([`Self::append`]).
    pub fn read(&self, thread_id: i64, from: u64, to: Option<u64>) -> io::Result<Vec<Record>> {
        let path = self.path(thread_id);
        if !path.exists() {
            return Ok(Vec::new());
        }
        let bytes = fs::read(&path)?;
        let whole = bytes
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(&[][..], |i| &bytes[..=i]);
        let text = std::str::from_utf8(whole)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let mut out = Vec::new();
        for line in text.lines() {
            if line.is_empty() {
                continue;
            }
            let Ok(rec) = crate::json_from_str::<Record>(line) else {
                continue;
            };
            if rec.seq < from {
                continue;
            }
            if to.is_some_and(|end| rec.seq > end) {
                break;
            }
            out.push(rec);
        }
        Ok(out)
    }
}

fn insert_index(
    db: &rusqlite::Connection,
    thread_id: i64,
    rec: &Record,
    text: &str,
) -> rusqlite::Result<usize> {
    let kind = crate::json_to_string(&rec.kind).unwrap_or_default();
    db.execute(
        "INSERT INTO fts(thread, seq, kind, provider, text) VALUES(?1,?2,?3,?4,?5)",
        rusqlite::params![thread_id, rec.seq as i64, kind, rec.provider, text],
    )
}

/// A user line for `provider`.
pub fn claim_record(provider: &str, payload: &ClaimPayload) -> Record {
    let mut rec = Record::blank(Kind::Claim, provider);
    rec.text = crate::json_to_string(payload).expect("claim payload serializes");
    rec
}

pub fn evidence_record(provider: &str, payload: &EvidencePayload) -> Record {
    let mut rec = Record::blank(Kind::Evidence, provider);
    rec.text = crate::json_to_string(payload).expect("evidence payload serializes");
    rec
}

pub fn policy_record(provider: &str, whose: crate::approval::Whose) -> Record {
    let mut rec = Record::blank(Kind::Policy, provider);
    rec.text =
        crate::json_to_string(&serde_json::json!({ "whose": whose })).expect("a name serializes");
    rec
}

/// Whose turn a `policy` record names: its `whose`, or in a log from before, a `peer` seat is a friend's and any other
/// seat the person's own. `None` for a record that names neither.
pub fn policy_whose(rec: &Record) -> Option<crate::approval::Whose> {
    use crate::approval::Whose;
    let v: serde_json::Value = crate::json_from_str(&rec.text).ok()?;
    if let Some(w) = v.get("whose") {
        return serde_json::from_value(w.clone()).ok();
    }
    Some(match v.get("seat")?.as_str()? {
        "peer" => Whose::Friend,
        _ => Whose::Yours,
    })
}

pub fn verdict_record(provider: &str, payload: &VerdictPayload) -> Record {
    let mut rec = Record::blank(Kind::Verdict, provider);
    rec.text = crate::json_to_string(payload).expect("verdict payload serializes");
    rec
}

/// Per-claim verdicts and the "verified N of M" counts of one log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Verdicts {
    pub claims: Vec<(String, crate::proof::Verdict)>,
    pub verified: usize,
    pub total: usize,
}

fn payload<T: serde::de::DeserializeOwned>(rec: &Record) -> Result<T, String> {
    if rec.blob.is_some() && rec.text.is_empty() {
        return Err(format!(
            "record {} keeps only a blob: inline its body first",
            rec.seq
        ));
    }
    crate::json_from_str(&rec.text).map_err(|e| format!("record {}: {e}", rec.seq))
}

fn recorded_error(check: &str) -> bool {
    matches!(crate::json_from_str::<serde_json::Value>(check), Ok(serde_json::Value::Array(a)) if a.len() == 2 && a[1].as_array().is_some_and(|e| !e.is_empty()))
}

/// What the claims and evidence of `records` (bodies already inlined) prove: a nonzero exit or a recorded error contradicts,
/// otherwise exit 0 or a hash verifies, and a claim with neither is unsupported. Stored verdict records do not override this.
pub fn verdicts(records: &[Record]) -> Result<Verdicts, String> {
    use crate::proof::Verdict;
    let mut claims: Vec<(String, Verdict)> = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut proof: HashMap<String, Verdict> = HashMap::new();
    for rec in records {
        match rec.kind {
            Kind::Claim => {
                let c: ClaimPayload = payload(rec)?;
                seen.entry(c.claim_id.clone()).or_insert_with(|| {
                    claims.push((c.claim_id, Verdict::Unsupported));
                    claims.len() - 1
                });
            }
            Kind::Evidence => {
                let e: EvidencePayload = payload(rec)?;
                let v = if e.exit_code.is_some_and(|c| c != 0) || recorded_error(&e.check) {
                    Verdict::Contradicted
                } else if e.exit_code == Some(0)
                    || e.sha256.as_deref().is_some_and(|h| !h.is_empty())
                {
                    Verdict::Verified
                } else {
                    Verdict::Unsupported
                };
                let slot = proof.entry(e.claim_id).or_insert(Verdict::Unsupported);
                *slot = match (*slot, v) {
                    (Verdict::Contradicted, _) | (_, Verdict::Contradicted) => {
                        Verdict::Contradicted
                    }
                    (Verdict::Verified, _) | (_, Verdict::Verified) => Verdict::Verified,
                    _ => Verdict::Unsupported,
                };
            }
            _ => {}
        }
    }
    for (id, v) in &mut claims {
        *v = proof.get(id).copied().unwrap_or(Verdict::Unsupported);
    }
    let verified = claims
        .iter()
        .filter(|(_, v)| *v == Verdict::Verified)
        .count();
    let total = claims.len();
    Ok(Verdicts {
        claims,
        verified,
        total,
    })
}

/// The record of this computer sending stored connector row `c` a call of `tool`, written as it is sent.
pub fn dispatch_record(c: &crate::connectors::Connector, tool: &str) -> Record {
    let mut rec = Record::blank(Kind::Dispatch, "nova");
    rec.id = c.id.clone();
    rec.name = tool.to_string();
    rec.tool = Some(crate::event::StepTool {
        server: c.server.clone(),
        tool: tool.to_string(),
    });
    rec
}

pub fn user_record(provider: &str, text: &str) -> Record {
    user_record_by(provider, text, None)
}

/// `user_record` that names who asked in `from` (a teammate's prompt: its member id, ticket t6), so
/// the run's receipt names them. The person's own prompt names nobody.
pub fn user_record_by(provider: &str, text: &str, by: Option<&str>) -> Record {
    let mut rec = Record::blank(Kind::User, provider);
    rec.text = text.to_string();
    rec.from = by.map(str::to_string);
    rec
}

/// Map a persisted agent event to a log line. `None` for events the log does not keep.
pub fn from_event(provider: &str, ev: &AgentEvent) -> Option<Record> {
    match ev {
        AgentEvent::Text { delta, .. } if !delta.is_empty() => {
            let mut rec = Record::blank(Kind::Assistant, provider);
            rec.text = delta.clone();
            Some(rec)
        }
        AgentEvent::Step {
            status: StepStatus::Running,
            id,
            label,
            target,
            tool,
            ..
        } => {
            let mut rec = Record::blank(Kind::ToolCall, provider);
            rec.tool = tool.clone();
            rec.id = id.clone().unwrap_or_default();
            rec.name = if label.is_empty() {
                target.clone()
            } else {
                label.clone()
            };
            rec.text = target.clone();
            Some(rec)
        }
        AgentEvent::Step {
            status: StepStatus::Done | StepStatus::Failed,
            id,
            label,
            target,
            output,
            detail,
            tool,
            ..
        } => {
            let mut rec = Record::blank(Kind::ToolResult, provider);
            rec.tool = tool.clone();
            rec.id = id.clone().unwrap_or_default();
            rec.name = if label.is_empty() {
                target.clone()
            } else {
                label.clone()
            };
            rec.text = output
                .clone()
                .or_else(|| detail.clone())
                .unwrap_or_default();
            Some(rec)
        }
        AgentEvent::Approval {
            id, label, tool, ..
        } => {
            let mut rec = Record::blank(Kind::Ask, provider);
            rec.id = id.clone();
            rec.name = tool.clone();
            rec.text = label.clone();
            Some(rec)
        }
        AgentEvent::ApprovalResolved { id, decision } => {
            use crate::approval::Decision;
            let mut rec = Record::blank(Kind::Answer, provider);
            rec.id = id.clone();
            rec.text = match decision {
                Decision::Allow => "allow",
                Decision::AllowAlways => "allow_always",
                Decision::Deny => "deny",
            }
            .into();
            Some(rec)
        }
        AgentEvent::Failover { from, to, .. } => {
            let mut rec = Record::blank(Kind::ProviderSwitch, provider);
            rec.from = Some(from.clone());
            rec.to = Some(to.clone());
            rec.provider = to.clone();
            Some(rec)
        }
        _ => None,
    }
}

/// Best-effort append of `from_event` / a user line. Errors are swallowed so a persist never fails
/// because the log could not be written. A context-window error also writes a `provider_switch`
/// so the next fresh session continues by retrieval.
pub fn sink_event(root: &Path, thread_id: i64, provider: &str, ev: &AgentEvent) {
    sink_run_event(root, thread_id, provider, None, ev);
}

/// [`sink_event`] for run `run`: the line it writes says which run it belongs to ([`Record::run`]).
pub fn sink_run_event(
    root: &Path,
    thread_id: i64,
    provider: &str,
    run: Option<&str>,
    ev: &AgentEvent,
) {
    if let Some(mut rec) = from_event(provider, ev) {
        rec.run = run.map(str::to_string);
        let _ = RunLog::at(root).append(thread_id, rec);
    }
    if let AgentEvent::Error { message } = ev {
        if crate::failover::is_context_full_message(message) {
            let _ = RunLog::at(root).append(
                thread_id,
                switch_record(provider, provider, ContinueWhy::Context),
            );
        }
    }
}

/// Why a fresh vendor session continues from the run log instead of a compact digest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContinueWhy {
    Usage,
    Context,
    Model,
}

/// A `provider_switch` line for `why` (`from` -> `to`).
pub fn switch_record(from: &str, to: &str, why: ContinueWhy) -> Record {
    let mut rec = Record::blank(Kind::ProviderSwitch, to);
    rec.from = Some(from.to_string());
    rec.to = Some(to.to_string());
    rec.name = match why {
        ContinueWhy::Usage => String::new(),
        ContinueWhy::Context => "context".into(),
        ContinueWhy::Model => "model".into(),
    };
    rec
}

/// Best-effort end of a session for a provider switch: a `provider_switch` line carrying the error that ended the turn,
/// so the agent taking over finds it verbatim by searching the thread's log.
pub fn sink_switch(root: &Path, thread_id: i64, from: &str, to: &str, message: &str) {
    let mut rec = switch_record(from, to, ContinueWhy::Usage);
    rec.text = message.to_string();
    let _ = RunLog::at(root).append(thread_id, rec);
}

/// The newest switch on `thread_id`, when the log has one.
pub fn last_continue(root: &Path, thread_id: i64) -> Option<(String, ContinueWhy)> {
    let recs = RunLog::at(root).read(thread_id, 1, None).ok()?;
    recs.into_iter().rev().find_map(|r| {
        if r.kind != Kind::ProviderSwitch {
            return None;
        }
        let from = r.from.unwrap_or(r.provider);
        let why = match r.name.as_str() {
            "context" => ContinueWhy::Context,
            "model" => ContinueWhy::Model,
            _ => ContinueWhy::Usage,
        };
        Some((from, why))
    })
}

/// The deterministic header a fresh vendor session gets after a provider switch.
/// Same `from` and `log_path` always produce the same bytes. No clock, no seq.
pub fn continue_note(from: &str, log_path: Option<&str>) -> String {
    continue_note_for(from, ContinueWhy::Usage, log_path)
}

/// [`continue_note`] for a usage limit, a full context window, or a model change.
pub fn continue_note_for(from: &str, why: ContinueWhy, log_path: Option<&str>) -> String {
    let body = match why {
        ContinueWhy::Usage => format!(
            "{from} reached its usage limit partway through the last request, so you are \
             taking over the same thread. Continue from where it stopped and do not repeat work \
             that is already done."
        ),
        ContinueWhy::Context => format!(
            "{from} filled its context window. Continue from where it stopped and do not repeat \
             work that is already done."
        ),
        ContinueWhy::Model => format!(
            "The model changed. Continue this thread from {from} and do not repeat work \
             that is already done."
        ),
    };
    let mut s = format!("<continue>{body}");
    if let Some(p) = log_path.filter(|p| !p.is_empty()) {
        s.push_str(" Answer the newest request directly. Older detail is in the run log at ");
        s.push_str(&p.replace('\\', "/"));
        s.push_str(
            "; open it only when the request needs earlier detail, rather than asking the person.",
        );
    }
    s.push_str("</continue>");
    s
}

/// The header a Pilot's fresh session gets to carry on session `thread` (Mainplane's continue, MEMORY-SYNC S4):
/// nothing summarized and no model call; the agent searches its sessions and reads exact lines instead. The same
/// input gives the same bytes.
pub fn session_note(pilot: &str, thread: i64, log_path: Option<&str>) -> String {
    let mut s = format!(
        "<continue>You are {pilot}, carrying on your session {thread}. Nothing was summarized: find what you need \
         with run_search (all_sessions: true searches every session of yours) and read exact lines with run_read \
         before asking."
    );
    if let Some(p) = log_path.filter(|p| !p.is_empty()) {
        s.push_str(" The log is at ");
        s.push_str(&p.replace('\\', "/"));
        s.push('.');
    }
    s.push_str("</continue>");
    s
}

/// Best-effort append of a user prompt.
pub fn sink_user(root: &Path, thread_id: i64, provider: &str, text: &str) {
    sink_user_by(root, thread_id, provider, text, None);
}

/// `sink_user` that names who asked, like [`user_record_by`].
pub fn sink_user_by(root: &Path, thread_id: i64, provider: &str, text: &str, by: Option<&str>) {
    if text.is_empty() {
        return;
    }
    let _ = RunLog::at(root).append(thread_id, user_record_by(provider, text, by));
}

fn recover(path: &Path) -> io::Result<u64> {
    if !path.exists() {
        return Ok(0);
    }
    let mut data = fs::read(path)?;
    if data.is_empty() {
        return Ok(0);
    }
    if !data.ends_with(b"\n") {
        match data.iter().rposition(|&b| b == b'\n') {
            Some(i) => data.truncate(i + 1),
            None => data.clear(),
        }
        fs::write(path, &data)?;
    }
    let mut last = 0u64;
    for line in data.split(|&b| b == b'\n') {
        if line.is_empty() {
            continue;
        }
        if let Ok(rec) = crate::json_from_slice::<Record>(line) {
            last = last.max(rec.seq);
        }
    }
    Ok(last)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn ensure_fts(db: &rusqlite::Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE VIRTUAL TABLE IF NOT EXISTS fts USING fts5(
            thread UNINDEXED, seq UNINDEXED, kind, provider, text,
            tokenize = 'porter unicode61'
        );",
    )
}

fn fts_match(q: &str) -> Option<String> {
    let terms: Vec<String> = q
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| format!("\"{w}\"*"))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" "))
}

fn snippet(s: &str) -> String {
    let s: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.len() <= 200 {
        return s;
    }
    let mut end = 200;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &s[..end])
}

#[cfg(test)]
mod tests {
    /// An append indexes without waiting for the disk, and still indexes: the index is derived from the JSONL.
    #[test]
    fn an_append_indexes_without_a_disk_sync() {
        let dir = std::env::temp_dir().join(format!("runlog-nosync-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let log = super::RunLog::open(&dir).unwrap();
        log.append(7, claim("c1")).unwrap();
        let sync = |db: &rusqlite::Connection| -> i64 {
            db.query_row("PRAGMA synchronous", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(sync(&log.index_writer().unwrap()), 0, "OFF");
        // Control: a plain connection to the same file syncs (FULL), so the check above reads the writer's setting.
        let plain = rusqlite::Connection::open(dir.join("index.db")).unwrap();
        assert_eq!(sync(&plain), 2);
        let rows: i64 = plain
            .query_row("SELECT count(*) FROM fts WHERE thread=7", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 1, "the append is indexed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn ev(id: &str, check: &str, exit: Option<i32>, sha: Option<&str>) -> super::Record {
        super::evidence_record(
            "t",
            &super::EvidencePayload {
                claim_id: id.into(),
                action: "run".into(),
                check: check.into(),
                exit_code: exit,
                sha256: sha.map(Into::into),
            },
        )
    }

    fn claim(id: &str) -> super::Record {
        super::claim_record(
            "t",
            &super::ClaimPayload {
                claim_id: id.into(),
                text: format!("claim {id}"),
            },
        )
    }

    #[test]
    fn verdicts_classify_and_count() {
        use crate::proof::Verdict::{Unsupported, Verified};
        let r = [
            claim("hash"),
            claim("zero"),
            claim("none"),
            claim("empty"),
            ev("hash", "prose", None, Some("abc")),
            ev("zero", "ok", Some(0), None),
            ev("empty", "prose", None, Some("")),
        ];
        let v = super::verdicts(&r).unwrap();
        assert_eq!(
            v.claims,
            vec![
                ("hash".into(), Verified),
                ("zero".into(), Verified),
                ("none".into(), Unsupported),
                ("empty".into(), Unsupported)
            ]
        );
        assert_eq!((v.verified, v.total), (2, 4));
        assert_eq!(
            super::verdicts(&[]).unwrap(),
            super::Verdicts {
                claims: vec![],
                verified: 0,
                total: 0
            }
        );
    }

    #[test]
    fn verdicts_fail_on_error_or_nonzero_exit() {
        use crate::proof::Verdict::{Contradicted, Verified};
        let r = [
            claim("exit"),
            claim("err"),
            claim("clean"),
            claim("prose"),
            ev("exit", "x", Some(1), Some("abc")),
            ev("err", r#"[[],["gh: not logged in"]]"#, None, Some("abc")),
            ev("clean", "[[\"fact\"],[]]", None, Some("abc")),
            ev("prose", "error: it went badly", Some(0), None),
        ];
        let v = super::verdicts(&r).unwrap();
        let got: Vec<_> = v.claims.iter().map(|c| c.1).collect();
        assert_eq!(got, vec![Contradicted, Contradicted, Verified, Verified]);
        assert_eq!((v.verified, v.total), (2, 4));
    }

    #[test]
    fn verdicts_group_claims_by_id() {
        use crate::proof::Verdict::{Contradicted, Unsupported, Verified};
        let stored = super::verdict_record(
            "t",
            &super::VerdictPayload {
                claim_id: "a".into(),
                verdict: Verified,
            },
        );
        let r = [
            ev("a", "x", Some(0), None),
            claim("a"),
            claim("b"),
            claim("a"),
            ev("orphan", "x", Some(1), None),
            stored,
            ev("b", "x", Some(2), None),
            ev("b", "x", Some(0), None),
        ];
        let v = super::verdicts(&r).unwrap();
        assert_eq!(
            v.claims,
            vec![("a".into(), Verified), ("b".into(), Contradicted)]
        );
        assert_eq!((v.verified, v.total), (1, 2));
        let only_stored = [
            claim("a"),
            super::verdict_record(
                "t",
                &super::VerdictPayload {
                    claim_id: "a".into(),
                    verdict: Verified,
                },
            ),
        ];
        assert_eq!(
            super::verdicts(&only_stored).unwrap().claims,
            vec![("a".into(), Unsupported)]
        );
    }

    #[test]
    fn verdicts_reject_invalid_payloads_and_uninlined_blobs() {
        let mut bad_claim = claim("a");
        bad_claim.text = "not json".into();
        assert!(super::verdicts(&[bad_claim]).is_err());
        let mut bad_ev = ev("a", "x", Some(0), None);
        bad_ev.text = "{".into();
        assert!(super::verdicts(&[claim("a"), bad_ev]).is_err());
        let mut blob = ev("a", "x", Some(0), None);
        blob.text = String::new();
        blob.blob = Some("deadbeef".into());
        assert!(super::verdicts(&[claim("a"), blob])
            .unwrap_err()
            .contains("blob"));
    }

    use super::{user_record, RunLog};
    use std::fs;
    /// The time, then a count that makes the name this test's own: the clock ticks in microseconds on macOS, so two tests
    /// starting in one tick were given the same folder and the first to finish removed it under the other (ticket 985).
    fn uniq() -> u128 {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        (now << 32) | u128::from(n)
    }

    use std::sync::atomic::Ordering;

    #[test]
    fn recent_records_returns_last_twenty_in_sequence_order() {
        let root = std::env::temp_dir().join(format!(
            "seq-runlog-recent-{}-{}",
            std::process::id(),
            uniq()
        ));
        let log = RunLog::at(&root);
        for i in 1..=25 {
            log.append(7, user_record("test", &format!("record {i}")))
                .unwrap();
        }
        let records = log.read_recent(7).unwrap();
        assert_eq!(records, log.read(7, 6, None).unwrap());
        assert_eq!(
            records.iter().map(|r| r.seq).collect::<Vec<_>>(),
            (6..=25).collect::<Vec<_>>()
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recent_records_handles_short_and_missing_logs() {
        let root = std::env::temp_dir().join(format!(
            "seq-runlog-recent-short-{}-{}",
            std::process::id(),
            uniq()
        ));
        let log = RunLog::open(&root).unwrap();
        log.append(7, user_record("test", "short")).unwrap();
        assert_eq!(log.read_recent(7).unwrap(), log.read(7, 1, None).unwrap());
        fs::write(log.path(8), "").unwrap();
        assert!(log.read_recent(8).unwrap().is_empty());
        assert!(log.read_recent(9).unwrap().is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn recent_records_propagates_read_errors() {
        let root = std::env::temp_dir().join(format!(
            "seq-runlog-recent-error-{}-{}",
            std::process::id(),
            uniq()
        ));
        let log = RunLog::open(&root).unwrap();
        fs::create_dir(log.path(7)).unwrap();
        assert!(log.read_recent(7).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn verification_records_round_trip_and_search() {
        use super::{
            claim_record, evidence_record, verdict_record, ClaimPayload, EvidencePayload, Kind,
            VerdictPayload,
        };
        use crate::proof::Verdict;
        let root = std::env::temp_dir().join(format!(
            "seq-runlog-proof-{}-{}",
            std::process::id(),
            uniq()
        ));
        let log = RunLog::open(&root).unwrap();
        let claim = ClaimPayload {
            claim_id: "c1".into(),
            text: "unique claim marker".into(),
        };
        let evidence = EvidencePayload {
            claim_id: "c1".into(),
            action: "run".into(),
            check: "test".into(),
            exit_code: Some(0),
            sha256: Some("abc123".into()),
        };
        let verdict = VerdictPayload {
            claim_id: "c1".into(),
            verdict: Verdict::Unsupported,
        };
        assert_eq!(log.append(7, claim_record("test", &claim)).unwrap(), 1);
        assert_eq!(
            log.append(7, evidence_record("test", &evidence)).unwrap(),
            2
        );
        assert_eq!(log.append(7, verdict_record("test", &verdict)).unwrap(), 3);
        drop(log);
        let log = RunLog::open(&root).unwrap();
        let records = log.read_page(7, 1, None).unwrap().records;
        assert_eq!(
            records.iter().map(|r| (r.seq, r.kind)).collect::<Vec<_>>(),
            vec![(1, Kind::Claim), (2, Kind::Evidence), (3, Kind::Verdict)]
        );
        assert_eq!(
            crate::json_from_str::<ClaimPayload>(&records[0].text).unwrap(),
            claim
        );
        assert_eq!(
            crate::json_from_str::<EvidencePayload>(&records[1].text).unwrap(),
            evidence
        );
        assert_eq!(
            crate::json_from_str::<VerdictPayload>(&records[2].text).unwrap(),
            verdict
        );
        let hits = log
            .search("unique claim marker", Some(7), &[Kind::Claim], 10)
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].seq, hits[0].kind), (1, Kind::Claim));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn verification_records_preserve_existing_logs() {
        use super::{
            claim_record, evidence_record, verdict_record, ClaimPayload, EvidencePayload, Kind,
            VerdictPayload,
        };
        use crate::proof::Verdict;
        let root = std::env::temp_dir().join(format!(
            "seq-runlog-old-proof-{}-{}",
            std::process::id(),
            uniq()
        ));
        let log = RunLog::open(&root).unwrap();
        log.append(8, user_record("test", "old record")).unwrap();
        drop(log);
        let log = RunLog::open(&root).unwrap();
        assert_eq!(
            log.append(
                8,
                claim_record(
                    "test",
                    &ClaimPayload {
                        claim_id: "c1".into(),
                        text: "claim".into()
                    }
                )
            )
            .unwrap(),
            2
        );
        assert_eq!(
            log.append(
                8,
                evidence_record(
                    "test",
                    &EvidencePayload {
                        claim_id: "c1".into(),
                        action: "run".into(),
                        check: "test".into(),
                        exit_code: None,
                        sha256: None
                    }
                )
            )
            .unwrap(),
            3
        );
        assert_eq!(
            log.append(
                8,
                verdict_record(
                    "test",
                    &VerdictPayload {
                        claim_id: "c1".into(),
                        verdict: Verdict::Unsupported
                    }
                )
            )
            .unwrap(),
            4
        );
        let records = log.read(8, 1, None).unwrap();
        assert_eq!(
            records.iter().map(|r| (r.seq, r.kind)).collect::<Vec<_>>(),
            vec![
                (1, Kind::User),
                (2, Kind::Claim),
                (3, Kind::Evidence),
                (4, Kind::Verdict)
            ]
        );
        assert_eq!(records[0].text, "old record");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn appends_read_a_threads_file_once_until_something_else_writes_it() {
        let root = std::env::temp_dir().join(format!(
            "seq-runlog-cache-{}-{}",
            std::process::id(),
            uniq()
        ));
        let log = RunLog::at(&root);
        for _ in 0..3 {
            log.append(7, user_record("claude", "record")).unwrap();
        }
        assert_eq!(log.recoveries.load(Ordering::Relaxed), 1);

        log.append(8, user_record("claude", "another thread"))
            .unwrap();
        assert_eq!(log.recoveries.load(Ordering::Relaxed), 2);
        // Every sink builds its own `RunLog` of the folder: it knows the file already and reads nothing again.
        let again = RunLog::at(&root);
        assert_eq!(again.append(7, user_record("claude", "next")).unwrap(), 4);
        assert_eq!(again.recoveries.load(Ordering::Relaxed), 0);
        // A line something else appended (another process) is seen: the file is the truth and is read again.
        let mut other = user_record("claude", "elsewhere");
        other.seq = 9;
        let line = format!("{}\n", crate::json_to_string(&other).unwrap());
        let mut all = fs::read(log.path(7)).unwrap();
        all.extend_from_slice(line.as_bytes());
        fs::write(log.path(7), all).unwrap();
        assert_eq!(again.append(7, user_record("claude", "after")).unwrap(), 10);
        assert_eq!(again.recoveries.load(Ordering::Relaxed), 1);
        assert_eq!(log.append(7, user_record("claude", "same")).unwrap(), 11);
        assert_eq!(log.recoveries.load(Ordering::Relaxed), 2, "read no more");
        // A removed file starts over.
        fs::remove_file(log.path(7)).unwrap();
        assert_eq!(again.append(7, user_record("claude", "new")).unwrap(), 1);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn redact_removes_record_text_blob_and_search_index_without_renumbering() {
        let root = std::env::temp_dir().join(format!(
            "seq-runlog-redact-{}-{}",
            std::process::id(),
            uniq()
        ));
        let log = RunLog::at(&root);
        let body = format!("forgotten_unique_marker {}", "x".repeat(super::BLOB_MIN));
        assert_eq!(log.append(9, user_record("claude", &body)).unwrap(), 1);
        log.append(9, user_record("claude", "keep this")).unwrap();
        let before = fs::read_to_string(log.path(9)).unwrap();
        let first: super::Record = crate::json_from_str(before.lines().next().unwrap()).unwrap();
        let blob = first.blob.clone().unwrap();
        log.redact(9, 1).unwrap();
        let records = log.read(9, 1, None).unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].text, "[redacted]");
        assert!(records[0].blob.is_none());
        assert!(!root.join("blobs").join(blob).exists());
        assert!(log
            .search("forgotten_unique_marker", Some(9), &[], 10)
            .unwrap()
            .is_empty());
        assert!(log
            .search_scan("forgotten_unique_marker", Some(9), &[], 10)
            .unwrap()
            .is_empty());
        let after = fs::read_to_string(log.path(9)).unwrap();
        assert_eq!(after.lines().count(), before.lines().count());
        for line in after.lines() {
            let _: super::Record = crate::json_from_str(line).unwrap();
        }
        assert_eq!(log.append(9, user_record("claude", "next")).unwrap(), 3);
        let _ = fs::remove_dir_all(root);
    }
}
