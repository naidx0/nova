//! Files members add to a chat (screenshots, logs): content addressed and chunked.
//!
//! A file is announced by a logged [`BlobMeta`] (SHA-256 of the whole file and of every 64 KiB chunk, its size,
//! type, name and an optional small preview) and then pulled: the receiver asks for missing chunks with a
//! [`BlobWant`] (at most [`MAX_WANT`] at a time), so the pull is also the flow control. Every chunk is checked
//! against its hash on arrival and the whole file at the end. Caps: [`MAX_BLOB`] per file, an allow-list of types,
//! [`HOUR_QUOTA`] per member per hour, [`MAX_PREVIEW_BYTES`] per preview, and a shared in-flight budget across every
//! hosted and joined session. Received files are data: the app saves
//! them under its attachments folder with a sanitized name, never executes or opens them by itself.
use crate::id::sha256_hex;
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// Optional machine-owned storage for completed peer blobs.
///
/// The peer protocol crate deliberately has no filesystem or process access. Applications may inject a bounded,
/// integrity-checking implementation; sessions use it only through this interface. Errors are strings so the
/// implementation can live in the application layer without coupling the protocol crate to its storage backend.
pub trait BlobPersistence: Send + Sync {
    fn contains(&self, hash: &str) -> Result<bool, String>;
    fn metadata(&self, hash: &str) -> Result<Option<BlobMeta>, String>;
    fn put_reader(&self, meta: BlobMeta, reader: &mut dyn Read) -> Result<(), String>;
    fn read_chunk_frame(&self, hash: &str, index: u32) -> Result<Option<BlobChunk>, String>;
    fn copy_to_writer(
        &self,
        hash: &str,
        writer: &mut dyn Write,
    ) -> Result<Option<BlobMeta>, String>;
    /// The verified entries and when each was saved (unix ms): the catalog a computer shares with its own devices.
    fn catalog(&self) -> Result<Vec<(BlobMeta, u64)>, String> {
        Ok(vec![])
    }
    /// Bytes of an interrupted pull kept for resume, if any.
    fn partial(&self, _hash: &str) -> Result<Vec<u8>, String> {
        Ok(vec![])
    }
    /// Keep `bytes` (the blob's bytes from `offset` on) under the partial, for a later resume.
    fn put_partial(&self, _hash: &str, _offset: u64, _bytes: &[u8]) -> Result<(), String> {
        Ok(())
    }
    /// Drop a kept partial (it did not check out).
    fn drop_partial(&self, _hash: &str) -> Result<(), String> {
        Ok(())
    }
}

pub const CHUNK: usize = 64 * 1024;
/// Same cap as the composer's attachments (`save_attachment`).
pub const MAX_BLOB: u64 = 25 * 1024 * 1024;
pub const MAX_PREVIEW_BYTES: usize = 16 * 1024;
pub const MAX_WANT: usize = 16;
pub const HOUR_QUOTA: u64 = 100 * 1024 * 1024;
/// Aggregate machine budget for incomplete incoming blobs held by peer sessions.
pub const IN_FLIGHT_BLOB_BUDGET: u64 = 64 * 1024 * 1024;
/// Tiny announced files still consume assembler and hash-map overhead.
pub const MAX_IN_FLIGHT_BLOB_TRANSFERS: usize = 256;
/// Aggregate machine budget for files a member has staged in memory for the host to pull (a chat without the disk
/// store keeps its own shared files' chunks until the session ends or the transfer is cancelled).
pub const OUTBOUND_BLOB_BUDGET: u64 = 128 * 1024 * 1024;
/// Hard lifetime for an incomplete inbound transfer, even if it trickles occasional chunks.
pub const MAX_IN_FLIGHT_TRANSFER_MS: i64 = 30 * 60 * 1_000;
pub const MAX_NAME: usize = 120;
/// Types a member may add. Anything executable or active (HTML, SVG, scripts, archives) is refused.
pub const ALLOWED_MIME: [&str; 9] = [
    "image/png",
    "image/jpeg",
    "image/gif",
    "image/webp",
    "text/plain",
    "text/markdown",
    "text/csv",
    "application/json",
    "application/pdf",
];

/// A small inline preview the sender makes (an image thumbnail, the first lines of a text file).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    pub mime: String,
    /// Base64, at most [`MAX_PREVIEW_BYTES`] decoded.
    pub data: String,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlobMeta {
    /// SHA-256 of the whole file, hex: the blob's id.
    pub hash: String,
    /// Display name, sanitized (no separators, no leading dot).
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub chunk_size: u32,
    /// SHA-256 of each chunk, hex, in order.
    pub chunks: Vec<String>,
    #[serde(default)]
    pub preview: Option<Preview>,
    /// The member who added it.
    pub from: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlobChunk {
    pub hash: String,
    pub index: u32,
    /// Base64 of the chunk's bytes.
    pub data: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlobWant {
    pub hash: String,
    /// Chunk indexes wanted, at most [`MAX_WANT`].
    pub missing: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlobError {
    Empty,
    TooLarge {
        size: u64,
    },
    Mime(String),
    Name,
    BadMeta(&'static str),
    Preview,
    WrongBlob,
    ChunkIndex(u32),
    ChunkSize(u32),
    ChunkHash(u32),
    Encoding,
    Incomplete,
    /// The whole file does not match its hash.
    Hash,
    Quota {
        retry_after_ms: u64,
    },
    Persistence(String),
    InFlightLimit {
        size: u64,
        limit: u64,
    },
    InFlightCountLimit {
        limit: usize,
    },
}

impl BlobError {
    pub fn detail(&self) -> String {
        match self {
            BlobError::Empty => "empty file".into(),
            BlobError::TooLarge { size } => format!("{size} B is over the {MAX_BLOB} B cap"),
            BlobError::Mime(m) => format!("type {m} is not allowed"),
            BlobError::Name => "bad file name".into(),
            BlobError::BadMeta(w) => format!("bad metadata: {w}"),
            BlobError::Preview => "bad preview".into(),
            BlobError::WrongBlob => "chunk of another file".into(),
            BlobError::ChunkIndex(i) => format!("no chunk {i}"),
            BlobError::ChunkSize(i) => format!("chunk {i} has the wrong size"),
            BlobError::ChunkHash(i) => format!("chunk {i} does not match its hash"),
            BlobError::Encoding => "chunk is not base64".into(),
            BlobError::Incomplete => "chunks missing".into(),
            BlobError::Hash => "file does not match its hash".into(),
            BlobError::Quota { .. } => "hourly upload quota".into(),
            BlobError::Persistence(e) => format!("blob persistence failed: {e}"),
            BlobError::InFlightLimit { size, limit } => {
                format!("{size} B would exceed the {limit} B in-flight peer file budget")
            }
            BlobError::InFlightCountLimit { limit } => {
                format!("the {limit} in-flight peer file limit has been reached")
            }
        }
    }
}

#[derive(Debug)]
struct InFlightBudgetInner {
    limit: u64,
    reserved: AtomicU64,
    max_transfers: usize,
    active_transfers: std::sync::atomic::AtomicUsize,
}

/// Shared budget for incomplete incoming blobs. Clone this into every session on one machine.
#[derive(Debug, Clone)]
pub struct InFlightBlobBudget(Arc<InFlightBudgetInner>);

impl Default for InFlightBlobBudget {
    fn default() -> Self {
        Self::new(IN_FLIGHT_BLOB_BUDGET)
    }
}

impl InFlightBlobBudget {
    pub fn new(limit: u64) -> Self {
        Self(Arc::new(InFlightBudgetInner {
            limit,
            reserved: AtomicU64::new(0),
            max_transfers: MAX_IN_FLIGHT_BLOB_TRANSFERS,
            active_transfers: std::sync::atomic::AtomicUsize::new(0),
        }))
    }

    pub fn with_limits(limit: u64, max_transfers: usize) -> Self {
        Self(Arc::new(InFlightBudgetInner {
            limit,
            reserved: AtomicU64::new(0),
            max_transfers,
            active_transfers: std::sync::atomic::AtomicUsize::new(0),
        }))
    }

    /// Reserve the full announced size before allocating an assembler. The returned token releases it on drop.
    pub fn reserve(&self, size: u64) -> Result<BlobReservation, BlobError> {
        self.reserve_within(size, self.0.limit)
    }

    /// [`InFlightBlobBudget::reserve`] for a transfer that can wait (a host pulling a file it had before again): only
    /// while half the budget stays free, so a file someone shares now always finds room.
    pub fn reserve_background(&self, size: u64) -> Result<BlobReservation, BlobError> {
        self.reserve_within(size, self.0.limit / 2)
    }

    fn reserve_within(&self, size: u64, limit: u64) -> Result<BlobReservation, BlobError> {
        let mut current = self.0.reserved.load(Ordering::Relaxed);
        loop {
            let Some(next) = current.checked_add(size) else {
                return Err(BlobError::InFlightLimit { size, limit });
            };
            if next > limit {
                return Err(BlobError::InFlightLimit { size, limit });
            }
            match self.0.reserved.compare_exchange_weak(
                current,
                next,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => {
                    break;
                }
                Err(actual) => current = actual,
            }
        }
        let mut active = self.0.active_transfers.load(Ordering::Relaxed);
        loop {
            if active >= self.0.max_transfers {
                self.0.reserved.fetch_sub(size, Ordering::AcqRel);
                return Err(BlobError::InFlightCountLimit {
                    limit: self.0.max_transfers,
                });
            }
            match self.0.active_transfers.compare_exchange_weak(
                active,
                active + 1,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(actual) => active = actual,
            }
        }
        Ok(BlobReservation {
            budget: self.0.clone(),
            size,
        })
    }

    pub fn reserved(&self) -> u64 {
        self.0.reserved.load(Ordering::Acquire)
    }

    pub fn active_transfers(&self) -> usize {
        self.0.active_transfers.load(Ordering::Acquire)
    }
}

/// A reservation lives beside its assembler and releases its bytes on every removal path.
#[derive(Debug)]
pub struct BlobReservation {
    budget: Arc<InFlightBudgetInner>,
    size: u64,
}

impl Drop for BlobReservation {
    fn drop(&mut self) {
        self.budget.reserved.fetch_sub(self.size, Ordering::AcqRel);
        self.budget.active_transfers.fetch_sub(1, Ordering::AcqRel);
    }
}

#[cfg(test)]
mod in_flight_budget_tests {
    use super::{BlobError, InFlightBlobBudget};

    #[test]
    fn reservations_are_shared_checked_and_released_on_drop() {
        let budget = InFlightBlobBudget::new(10);
        let a = budget.reserve(6).unwrap();
        assert_eq!(budget.reserved(), 6);
        let b = budget.reserve(4).unwrap();
        assert!(matches!(
            budget.reserve(1),
            Err(BlobError::InFlightLimit { size: 1, limit: 10 })
        ));
        drop(a);
        assert_eq!(budget.reserved(), 4);
        drop(b);
        assert_eq!(budget.reserved(), 0);
    }

    #[test]
    fn a_background_transfer_leaves_half_the_budget_free() {
        let budget = InFlightBlobBudget::new(10);
        let _pulled = budget.reserve_background(5).unwrap();
        assert!(matches!(
            budget.reserve_background(1),
            Err(BlobError::InFlightLimit { size: 1, limit: 5 })
        ));
        let _shared = budget.reserve(5).unwrap();
    }

    #[test]
    fn overflow_cannot_wrap_the_reserved_count() {
        let budget = InFlightBlobBudget::new(u64::MAX);
        let _all = budget.reserve(u64::MAX).unwrap();
        assert!(matches!(
            budget.reserve(1),
            Err(BlobError::InFlightLimit { .. })
        ));
    }

    #[test]
    fn active_transfer_count_bounds_tiny_announcements() {
        let budget = InFlightBlobBudget::with_limits(100, 1);
        let held = budget.reserve(1).unwrap();
        assert_eq!(budget.reserved(), 1);
        assert_eq!(budget.active_transfers(), 1);
        assert!(matches!(
            budget.reserve(1),
            Err(BlobError::InFlightCountLimit { limit: 1 })
        ));
        drop(held);
        assert_eq!(budget.active_transfers(), 0);
        assert!(budget.reserve(1).is_ok());
    }

    #[test]
    fn concurrent_reservations_cannot_exceed_the_shared_budget() {
        let budget = InFlightBlobBudget::new(100);
        let threads: Vec<_> = (0..10)
            .map(|_| {
                let budget = budget.clone();
                std::thread::spawn(move || budget.reserve(20).ok())
            })
            .collect();
        let held: Vec<_> = threads
            .into_iter()
            .filter_map(|t| t.join().unwrap())
            .collect();
        assert_eq!(held.len(), 5);
        assert_eq!(budget.reserved(), 100);
        drop(held);
        assert_eq!(budget.reserved(), 0);
    }
}

pub(crate) fn b64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

/// A name safe to show and to save: letters, digits, `.`, `_`, `-` and space; everything else becomes `_`;
/// no leading dot, at most [`MAX_NAME`] characters, never empty.
pub fn safe_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let s: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ' ') {
                c
            } else {
                '_'
            }
        })
        .take(MAX_NAME)
        .collect();
    let s = s.trim().trim_start_matches('.').to_string();
    if s.is_empty() {
        "file".into()
    } else {
        s
    }
}

pub(crate) fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn file_hash(bytes: &[u8]) -> String {
    sha256_hex(&[bytes])
}

fn chunk_hash(bytes: &[u8]) -> String {
    sha256_hex(&[b"seq-peer/v1/chunk\n", bytes])
}

fn check_preview(p: &Preview) -> Result<(), BlobError> {
    let ok_mime = matches!(
        p.mime.as_str(),
        "image/png" | "image/jpeg" | "image/webp" | "text/plain"
    );
    let raw = b64().decode(&p.data).map_err(|_| BlobError::Preview)?;
    if !ok_mime || raw.len() > MAX_PREVIEW_BYTES {
        return Err(BlobError::Preview);
    }
    Ok(())
}

/// Split a file into its metadata and chunks. Checks the caps first.
pub fn chunk(
    name: &str,
    mime: &str,
    bytes: &[u8],
    from: &str,
    preview: Option<Preview>,
) -> Result<(BlobMeta, Vec<BlobChunk>), BlobError> {
    let meta = metadata(name, mime, bytes, from, preview)?;
    let chunks = bytes
        .chunks(CHUNK)
        .enumerate()
        .map(|(i, p)| BlobChunk {
            hash: meta.hash.clone(),
            index: i as u32,
            data: b64().encode(p),
        })
        .collect();
    Ok((meta, chunks))
}

/// Builds validated metadata without allocating the encoded transfer chunks.
pub fn metadata(
    name: &str,
    mime: &str,
    bytes: &[u8],
    from: &str,
    preview: Option<Preview>,
) -> Result<BlobMeta, BlobError> {
    if bytes.is_empty() {
        return Err(BlobError::Empty);
    }
    if bytes.len() as u64 > MAX_BLOB {
        return Err(BlobError::TooLarge {
            size: bytes.len() as u64,
        });
    }
    if !ALLOWED_MIME.contains(&mime) {
        return Err(BlobError::Mime(mime.into()));
    }
    if let Some(p) = &preview {
        check_preview(p)?;
    }
    let hash = file_hash(bytes);
    Ok(BlobMeta {
        hash,
        name: safe_name(name),
        mime: mime.into(),
        size: bytes.len() as u64,
        chunk_size: CHUNK as u32,
        chunks: bytes.chunks(CHUNK).map(chunk_hash).collect(),
        preview,
        from: from.into(),
    })
}

/// Checks a meta from the wire before anything is accepted for it.
pub fn validate_meta(m: &BlobMeta) -> Result<(), BlobError> {
    if m.size == 0 {
        return Err(BlobError::Empty);
    }
    if m.size > MAX_BLOB {
        return Err(BlobError::TooLarge { size: m.size });
    }
    if !ALLOWED_MIME.contains(&m.mime.as_str()) {
        return Err(BlobError::Mime(m.mime.clone()));
    }
    if m.name != safe_name(&m.name) {
        return Err(BlobError::Name);
    }
    if !is_hex64(&m.hash) {
        return Err(BlobError::BadMeta("hash"));
    }
    if m.chunk_size as usize != CHUNK {
        return Err(BlobError::BadMeta("chunk size"));
    }
    let n = m.size.div_ceil(CHUNK as u64) as usize;
    if m.chunks.len() != n || !m.chunks.iter().all(|c| is_hex64(c)) {
        return Err(BlobError::BadMeta("chunk list"));
    }
    if let Some(p) = &m.preview {
        check_preview(p)?;
    }
    Ok(())
}

/// Collects one file's chunks in any order, checking each, and the whole file at the end.
#[derive(Debug, Clone)]
pub struct Assembler {
    meta: BlobMeta,
    parts: Vec<Option<Vec<u8>>>,
    have: usize,
}

impl Assembler {
    pub fn new(meta: BlobMeta) -> Result<Assembler, BlobError> {
        validate_meta(&meta)?;
        let n = meta.chunks.len();
        Ok(Assembler {
            meta,
            parts: vec![None; n],
            have: 0,
        })
    }

    pub fn meta(&self) -> &BlobMeta {
        &self.meta
    }

    fn expected_len(&self, i: usize) -> usize {
        if i + 1 < self.parts.len() {
            CHUNK
        } else {
            (self.meta.size as usize) - CHUNK * (self.parts.len() - 1)
        }
    }

    /// `Ok(true)` for a new chunk, `Ok(false)` for one already held.
    pub fn accept(&mut self, c: &BlobChunk) -> Result<bool, BlobError> {
        if c.hash != self.meta.hash {
            return Err(BlobError::WrongBlob);
        }
        let i = c.index as usize;
        if i >= self.parts.len() {
            return Err(BlobError::ChunkIndex(c.index));
        }
        if self.parts[i].is_some() {
            return Ok(false);
        }
        // Base64 of a chunk is at most 4/3 of it: refuse anything longer before decoding.
        if c.data.len() > CHUNK.div_ceil(3) * 4 {
            return Err(BlobError::ChunkSize(c.index));
        }
        let raw = b64().decode(&c.data).map_err(|_| BlobError::Encoding)?;
        if raw.len() != self.expected_len(i) {
            return Err(BlobError::ChunkSize(c.index));
        }
        if chunk_hash(&raw) != self.meta.chunks[i] {
            return Err(BlobError::ChunkHash(c.index));
        }
        self.parts[i] = Some(raw);
        self.have += 1;
        Ok(true)
    }

    pub fn missing(&self, limit: usize) -> Vec<u32> {
        self.parts
            .iter()
            .enumerate()
            .filter(|(_, p)| p.is_none())
            .map(|(i, _)| i as u32)
            .take(limit)
            .collect()
    }

    pub fn complete(&self) -> bool {
        self.have == self.parts.len()
    }

    pub fn received(&self) -> usize {
        self.have
    }

    /// The whole file, after checking it against its hash.
    pub fn finish(&self) -> Result<Vec<u8>, BlobError> {
        if !self.complete() {
            return Err(BlobError::Incomplete);
        }
        let bytes: Vec<u8> = self.parts.iter().flatten().flatten().copied().collect();
        if file_hash(&bytes) != self.meta.hash {
            return Err(BlobError::Hash);
        }
        Ok(bytes)
    }

    /// A bounded reader over completed chunks. The consumer is responsible for validating the whole-file hash.
    pub fn reader(&self) -> Result<AssemblerReader<'_>, BlobError> {
        if !self.complete() {
            return Err(BlobError::Incomplete);
        }
        Ok(AssemblerReader {
            assembler: self,
            part: 0,
            offset: 0,
        })
    }
}

pub struct AssemblerReader<'a> {
    assembler: &'a Assembler,
    part: usize,
    offset: usize,
}

impl std::io::Read for AssemblerReader<'_> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if out.is_empty() || self.part >= self.assembler.parts.len() {
            return Ok(0);
        }
        let Some(bytes) = self.assembler.parts[self.part].as_ref() else {
            return Err(std::io::Error::other(
                "completed assembler is missing a chunk",
            ));
        };
        let count = out.len().min(bytes.len().saturating_sub(self.offset));
        if count == 0 {
            self.part += 1;
            self.offset = 0;
            return self.read(out);
        }
        out[..count].copy_from_slice(&bytes[self.offset..self.offset + count]);
        self.offset += count;
        if self.offset == bytes.len() {
            self.part += 1;
            self.offset = 0;
        }
        Ok(count)
    }
}

/// Upload bytes per member in a sliding hour.
#[derive(Debug, Clone)]
pub struct Quota {
    per_hour: u64,
    used: HashMap<String, VecDeque<(i64, u64)>>,
}

impl Default for Quota {
    fn default() -> Quota {
        Quota::new(HOUR_QUOTA)
    }
}

impl Quota {
    pub fn new(per_hour: u64) -> Quota {
        Quota {
            per_hour,
            used: HashMap::new(),
        }
    }

    pub fn charge(&mut self, who: &str, bytes: u64, now: i64) -> Result<(), BlobError> {
        let q = self.used.entry(who.into()).or_default();
        while q.front().is_some_and(|(t, _)| now - t >= 3_600_000) {
            q.pop_front();
        }
        let total: u64 = q.iter().map(|(_, b)| b).sum();
        if total + bytes > self.per_hour {
            let retry = q
                .front()
                .map_or(0, |(t, _)| (t + 3_600_000 - now).max(1) as u64);
            return Err(BlobError::Quota {
                retry_after_ms: retry,
            });
        }
        q.push_back((now, bytes));
        Ok(())
    }
}

/// Finished files held in memory (the host's cache, a member's downloads), oldest dropped past `cap` bytes.
#[derive(Debug, Clone)]
pub struct BlobStore {
    cap: u64,
    total: u64,
    order: VecDeque<String>,
    blobs: HashMap<String, (BlobMeta, Vec<u8>)>,
}

impl BlobStore {
    pub fn new(cap: u64) -> BlobStore {
        BlobStore {
            cap,
            total: 0,
            order: VecDeque::new(),
            blobs: HashMap::new(),
        }
    }

    /// Keep a finished file. Its bytes must match its hash.
    pub fn put(&mut self, meta: BlobMeta, bytes: Vec<u8>) -> Result<(), BlobError> {
        if file_hash(&bytes) != meta.hash || bytes.len() as u64 != meta.size {
            return Err(BlobError::Hash);
        }
        if self.blobs.contains_key(&meta.hash) {
            return Ok(());
        }
        self.total += meta.size;
        self.order.push_back(meta.hash.clone());
        self.blobs.insert(meta.hash.clone(), (meta, bytes));
        while self.total > self.cap && self.order.len() > 1 {
            if let Some(old) = self.order.pop_front() {
                if let Some((m, _)) = self.blobs.remove(&old) {
                    self.total -= m.size;
                }
            }
        }
        Ok(())
    }

    pub fn get(&self, hash: &str) -> Option<(&BlobMeta, &[u8])> {
        self.blobs.get(hash).map(|(m, b)| (m, b.as_slice()))
    }

    pub fn chunk(&self, hash: &str, index: u32) -> Option<BlobChunk> {
        let (_, bytes) = self.blobs.get(hash)?;
        let start = index as usize * CHUNK;
        if start >= bytes.len() {
            return None;
        }
        let end = (start + CHUNK).min(bytes.len());
        Some(BlobChunk {
            hash: hash.into(),
            index,
            data: b64().encode(&bytes[start..end]),
        })
    }

    pub fn total(&self) -> u64 {
        self.total
    }
}

/// A preview from raw bytes (the app makes the thumbnail; this only wraps and checks it).
pub fn preview(mime: &str, bytes: &[u8]) -> Result<Preview, BlobError> {
    let p = Preview {
        mime: mime.into(),
        data: b64().encode(bytes),
        width: None,
        height: None,
    };
    check_preview(&p)?;
    Ok(p)
}

/// Short id for labels: the first 12 hex characters of the hash.
pub fn short(hash: &str) -> String {
    hash.chars().take(12).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i * 7 % 251) as u8).collect()
    }

    #[test]
    fn chunks_reassemble_in_any_order_for_every_boundary_size() {
        for n in [1, CHUNK - 1, CHUNK, CHUNK + 1, 3 * CHUNK + 17] {
            let data = bytes(n);
            let (meta, mut chunks) = chunk("shot.png", "image/png", &data, "ana", None).unwrap();
            assert_eq!(meta.chunks.len(), n.div_ceil(CHUNK));
            chunks.reverse();
            let mut a = Assembler::new(meta).unwrap();
            for c in &chunks {
                assert_eq!(a.accept(c), Ok(true));
                assert_eq!(a.accept(c), Ok(false), "a repeat is not counted twice");
            }
            assert_eq!(a.finish().unwrap(), data, "{n} bytes");
        }
    }

    #[test]
    fn complete_assembler_streams_chunks_without_joining_the_whole_file() {
        let data = bytes(CHUNK + 97);
        let (meta, chunks) = chunk("large.bin", "text/plain", &data, "ana", None).unwrap();
        let mut assembler = Assembler::new(meta).unwrap();
        for part in chunks.iter().rev() {
            assembler.accept(part).unwrap();
        }
        let mut reader = assembler.reader().unwrap();
        let mut got = Vec::new();
        std::io::Read::read_to_end(&mut reader, &mut got).unwrap();
        assert_eq!(got, data);
    }

    #[test]
    fn a_tampered_chunk_or_meta_is_refused() {
        let data = bytes(2 * CHUNK + 5);
        let (meta, chunks) = chunk("log.txt", "text/plain", &data, "ana", None).unwrap();
        let mut a = Assembler::new(meta.clone()).unwrap();
        let mut bad = chunks[1].clone();
        let mut raw = base64::engine::general_purpose::STANDARD
            .decode(&bad.data)
            .unwrap();
        raw[0] ^= 1;
        bad.data = base64::engine::general_purpose::STANDARD.encode(&raw);
        assert_eq!(a.accept(&bad), Err(BlobError::ChunkHash(1)));
        let mut short_last = chunks[2].clone();
        short_last.data = base64::engine::general_purpose::STANDARD.encode([1u8, 2]);
        assert_eq!(a.accept(&short_last), Err(BlobError::ChunkSize(2)));
        let mut other = chunks[0].clone();
        other.hash = "0".repeat(64);
        assert_eq!(a.accept(&other), Err(BlobError::WrongBlob));
        let mut far = chunks[0].clone();
        far.index = 9;
        assert_eq!(a.accept(&far), Err(BlobError::ChunkIndex(9)));
        let mut junk = chunks[0].clone();
        junk.data = "!!!".into();
        assert_eq!(a.accept(&junk), Err(BlobError::Encoding));
        assert_eq!(a.finish(), Err(BlobError::Incomplete));
        // A meta whose chunk hashes are right but whose file hash lies: caught at the end.
        let mut liar = meta.clone();
        liar.hash = file_hash(b"something else");
        let mut l = Assembler::new(liar.clone()).unwrap();
        for c in &chunks {
            let mut c = c.clone();
            c.hash = liar.hash.clone();
            l.accept(&c).unwrap();
        }
        assert_eq!(l.finish(), Err(BlobError::Hash));
        // Positive control: the honest chunks finish.
        for c in &chunks {
            a.accept(c).unwrap();
        }
        assert_eq!(a.finish().unwrap(), data);
    }

    #[test]
    fn caps_on_size_type_name_and_preview() {
        assert_eq!(
            chunk("a", "image/png", &[], "ana", None).unwrap_err(),
            BlobError::Empty
        );
        let big = vec![0u8; MAX_BLOB as usize + 1];
        assert!(matches!(
            chunk("a", "image/png", &big, "ana", None),
            Err(BlobError::TooLarge { .. })
        ));
        for m in [
            "text/html",
            "image/svg+xml",
            "application/x-msdownload",
            "application/zip",
        ] {
            assert_eq!(
                chunk("a", m, b"x", "ana", None).unwrap_err(),
                BlobError::Mime(m.into())
            );
        }
        let (meta, _) = chunk("../../.ssh/id_rsa", "text/plain", b"x", "ana", None).unwrap();
        assert_eq!(meta.name, "id_rsa");
        assert_eq!(safe_name("..\\evil.exe"), "evil.exe");
        assert_eq!(safe_name(".bashrc"), "bashrc");
        assert_eq!(safe_name("a:b*c?.png"), "a_b_c_.png");
        assert_eq!(safe_name("///"), "file");
        let mut m = meta.clone();
        m.name = "a/b".into();
        assert_eq!(validate_meta(&m), Err(BlobError::Name));
        let mut m = meta.clone();
        m.size = MAX_BLOB + 1;
        assert!(matches!(validate_meta(&m), Err(BlobError::TooLarge { .. })));
        let mut m = meta.clone();
        m.chunks.push("a".repeat(64));
        assert_eq!(validate_meta(&m), Err(BlobError::BadMeta("chunk list")));
        assert!(preview("image/png", &[0u8; MAX_PREVIEW_BYTES]).is_ok());
        assert_eq!(
            preview("image/png", &[0u8; MAX_PREVIEW_BYTES + 1]),
            Err(BlobError::Preview)
        );
        assert_eq!(preview("text/html", b"<script>"), Err(BlobError::Preview));
        assert_eq!(validate_meta(&meta), Ok(()));
    }

    #[test]
    fn the_quota_slides_over_an_hour() {
        let mut q = Quota::default();
        assert!(q.charge("ana", HOUR_QUOTA - 10, 0).is_ok());
        assert_eq!(
            q.charge("ana", 11, 1000),
            Err(BlobError::Quota {
                retry_after_ms: 3_599_000
            })
        );
        assert!(q.charge("bo", 11, 1000).is_ok(), "per member");
        assert!(q.charge("ana", 11, 3_600_000).is_ok(), "an hour later");
    }

    #[test]
    fn the_store_serves_chunks_and_drops_the_oldest_past_its_cap() {
        let mut s = BlobStore::new(3 * CHUNK as u64);
        let a = bytes(2 * CHUNK);
        let (ma, ca) = chunk("a.png", "image/png", &a, "ana", None).unwrap();
        s.put(ma.clone(), a.clone()).unwrap();
        assert_eq!(s.chunk(&ma.hash, 1).unwrap(), ca[1]);
        assert_eq!(s.chunk(&ma.hash, 2), None);
        assert_eq!(s.put(ma.clone(), b"lie".to_vec()), Err(BlobError::Hash));
        let b = bytes(2 * CHUNK + 1);
        let (mb, _) = chunk("b.png", "image/png", &b, "ana", None).unwrap();
        s.put(mb.clone(), b).unwrap();
        assert!(s.get(&ma.hash).is_none(), "the oldest went");
        assert!(s.get(&mb.hash).is_some());
        assert_eq!(s.total(), mb.size);
    }
}
