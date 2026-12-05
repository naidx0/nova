//! A machine-wide, content-addressed disk cache for peer blobs.
//!
//! This is a storage primitive only; HostSession/MemberSession restart integration remains separate. Bytes and
//! validated metadata live outside signed session snapshots. One exclusive owner per directory shares one payload
//! quota across every chat. Unix I/O is descriptor-relative and no-follow; other platforms fail closed for now.
// The disk store's validation and eviction helpers are reached only from the Unix implementation.
#![cfg_attr(not(unix), allow(dead_code, unused_imports, unused_variables))]
use seq_peer::blob::{self, BlobChunk, BlobMeta, CHUNK, MAX_BLOB};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fmt;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Application-owned adapter: the protocol crate sees only `seq_peer::blob::BlobPersistence`, never filesystem APIs.
pub struct AppBlobStore(sequence_core::sync::Mutex<BlobDiskStore>);

impl AppBlobStore {
    pub fn open(root: impl AsRef<Path>, cap: u64) -> Result<Self, DiskBlobError> {
        Ok(Self(sequence_core::sync::Mutex::new(BlobDiskStore::open(
            root, cap,
        )?)))
    }
}

impl blob::BlobPersistence for AppBlobStore {
    fn contains(&self, hash: &str) -> Result<bool, String> {
        let store = self.0.lock().map_err(|e| e.to_string())?;
        store.ensure_healthy().map_err(|e| e.to_string())?;
        Ok(store.contains(hash))
    }

    fn metadata(&self, hash: &str) -> Result<Option<BlobMeta>, String> {
        let store = self.0.lock().map_err(|e| e.to_string())?;
        store.ensure_healthy().map_err(|e| e.to_string())?;
        Ok(store.metadata(hash).cloned())
    }

    fn put_reader(&self, meta: BlobMeta, reader: &mut dyn Read) -> Result<(), String> {
        self.0
            .lock()
            .map_err(|e| e.to_string())?
            .put_reader(meta, reader)
            .map_err(|e| e.to_string())
    }

    fn read_chunk_frame(&self, hash: &str, index: u32) -> Result<Option<BlobChunk>, String> {
        self.0
            .lock()
            .map_err(|e| e.to_string())?
            .read_chunk_frame(hash, index)
            .map_err(|e| e.to_string())
    }

    fn copy_to_writer(
        &self,
        hash: &str,
        writer: &mut dyn Write,
    ) -> Result<Option<BlobMeta>, String> {
        self.0
            .lock()
            .map_err(|e| e.to_string())?
            .copy_to_writer(hash, writer)
            .map_err(|e| e.to_string())
    }

    fn catalog(&self) -> Result<Vec<(BlobMeta, u64)>, String> {
        let store = self.0.lock().map_err(|e| e.to_string())?;
        store.ensure_healthy().map_err(|e| e.to_string())?;
        Ok(store.catalog())
    }

    fn partial(&self, hash: &str) -> Result<Vec<u8>, String> {
        self.0
            .lock()
            .map_err(|e| e.to_string())?
            .partial(hash)
            .map_err(|e| e.to_string())
    }

    fn put_partial(&self, hash: &str, offset: u64, bytes: &[u8]) -> Result<(), String> {
        self.0
            .lock()
            .map_err(|e| e.to_string())?
            .put_partial(hash, offset, bytes)
            .map_err(|e| e.to_string())
    }

    fn drop_partial(&self, hash: &str) -> Result<(), String> {
        self.0
            .lock()
            .map_err(|e| e.to_string())?
            .drop_partial(hash)
            .map_err(|e| e.to_string())
    }
}

/// Maximum retained metadata records, independently of payload bytes.
pub const MAX_DISK_ENTRIES: usize = 512;
const META_FILE_MAX: u64 = 64 * 1024;

#[derive(Debug)]
pub enum DiskBlobError {
    Io(std::io::Error),
    Metadata(String),
    Integrity(String),
    TooLarge { size: u64, quota: u64 },
    AlreadyOwned(PathBuf),
    UnsafePath(PathBuf),
    UnsupportedPlatform,
    Cleanup(String),
    Poisoned,
}

impl fmt::Display for DiskBlobError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "blob store I/O: {e}"),
            Self::Metadata(e) => write!(f, "invalid blob metadata: {e}"),
            Self::Integrity(e) => write!(f, "blob integrity check failed: {e}"),
            Self::TooLarge { size, quota } => {
                write!(f, "blob size {size} exceeds store quota {quota}")
            }
            Self::AlreadyOwned(p) => write!(f, "blob store is already open: {}", p.display()),
            Self::UnsafePath(p) => write!(f, "unsafe blob store path: {}", p.display()),
            Self::UnsupportedPlatform => {
                f.write_str("safe peer blob storage is unavailable on this platform")
            }
            Self::Cleanup(e) => write!(f, "blob store cleanup failed: {e}"),
            Self::Poisoned => {
                f.write_str("blob store is unsafe to use after a failed cleanup; reopen it")
            }
        }
    }
}
impl std::error::Error for DiskBlobError {}
impl From<std::io::Error> for DiskBlobError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredMeta {
    meta: BlobMeta,
    inserted_ms: u128,
}

#[derive(Debug, Clone)]
struct Entry {
    meta: BlobMeta,
    inserted_ms: u128,
    size: u64,
}

/// A single-writer store. Drop releases its OS lock. Use one instance per machine-wide store directory, not per chat.
pub struct BlobDiskStore {
    #[cfg(unix)]
    dir: SafeDir,
    #[cfg(unix)]
    lock: File,
    cap: u64,
    total: u64,
    entries: HashMap<String, Entry>,
    next_temp: AtomicU64,
    poisoned: bool,
}

impl BlobDiskStore {
    /// Opens or creates a dedicated directory, verifies retained records without loading their payloads into memory,
    /// recounts actual payload bytes, then evicts oldest-first to satisfy the shared quota and entry cap.
    pub fn open(root: impl AsRef<Path>, cap: u64) -> Result<Self, DiskBlobError> {
        #[cfg(unix)]
        {
            let display_root = absolute(root.as_ref())?;
            let temp_root = std::env::temp_dir();
            let safe_root = match display_root.strip_prefix(&temp_root) {
                Ok(rest) => temp_root.canonicalize()?.join(rest),
                Err(_) => display_root.clone(),
            };
            let dir = SafeDir::open(&safe_root)?;
            let lock = dir.open_rw_create(".blob-store.lock")?;
            if !lock.metadata()?.is_file() {
                return Err(DiskBlobError::UnsafePath(display_root));
            }
            use fs2::FileExt;
            if let Err(e) = FileExt::try_lock_exclusive(&lock) {
                if e.kind() == std::io::ErrorKind::WouldBlock {
                    return Err(DiskBlobError::AlreadyOwned(display_root));
                }
                return Err(e.into());
            }
            let mut store = Self {
                dir,
                lock,
                cap,
                total: 0,
                entries: HashMap::new(),
                next_temp: AtomicU64::new(1),
                poisoned: false,
            };
            store.load_and_reconcile()?;
            store.evict_to_cap(None)?;
            Ok(store)
        }
        #[cfg(not(unix))]
        {
            let _ = (root, cap);
            Err(DiskBlobError::UnsupportedPlatform)
        }
    }

    pub fn quota(&self) -> u64 {
        self.cap
    }
    pub fn total(&self) -> u64 {
        self.total
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn contains(&self, hash: &str) -> bool {
        self.entries.contains_key(hash)
    }

    pub fn metadata(&self, hash: &str) -> Option<&BlobMeta> {
        self.entries.get(hash).map(|entry| &entry.meta)
    }

    /// Atomically stores a completed blob. Validation and disk writes use bounded chunks; callers provide their input
    /// slice, but the store does not make a second full-sized copy.
    pub fn put(&mut self, meta: BlobMeta, bytes: &[u8]) -> Result<(), DiskBlobError> {
        self.put_reader(meta, &mut std::io::Cursor::new(bytes))
    }

    /// Streams a completed blob to disk using one 64 KiB buffer. `reader` must end immediately after the declared
    /// metadata size; its whole-file and per-chunk hashes are verified before the content-addressed names publish.
    pub fn put_reader(
        &mut self,
        meta: BlobMeta,
        reader: &mut dyn Read,
    ) -> Result<(), DiskBlobError> {
        #[cfg(unix)]
        {
            self.ensure_healthy()?;
            blob::validate_meta(&meta).map_err(|e| DiskBlobError::Metadata(e.detail()))?;
            if meta.size > self.cap {
                return Err(DiskBlobError::TooLarge {
                    size: meta.size,
                    quota: self.cap,
                });
            }
            let replace_existing = if self.entries.contains_key(&meta.hash) {
                match self
                    .dir
                    .open_read(&blob_name(&meta.hash))
                    .and_then(|file| verify_file(file, &meta, meta.size))
                {
                    Ok(true) => {
                        validate_reader(&meta, &mut *reader)?;
                        return Ok(());
                    }
                    Ok(false) => true,
                    Err(e) if proven_invalid(&e) => true,
                    Err(e) => return Err(e),
                }
            } else {
                false
            };
            let inserted_ms = now_ms();
            let data_tmp = self.temp_name("blob");
            let meta_tmp = self.temp_name("meta");
            let data_name = blob_name(&meta.hash);
            let meta_name = meta_name(&meta.hash);
            let raw = crate::json_to_vec(&StoredMeta {
                meta: meta.clone(),
                inserted_ms,
            })
            .map_err(|e| DiskBlobError::Metadata(e.to_string()))?;
            if let Err(e) = self.dir.write_verified_blob(&data_tmp, &meta, &mut *reader) {
                if matches!(&e, DiskBlobError::Cleanup(_)) {
                    self.poison();
                }
                return Err(e);
            }
            if replace_existing {
                if let Err(e) = self.remove_unchecked(&meta.hash) {
                    self.cleanup_unpublished(&[&data_tmp])?;
                    return Err(e);
                }
            }
            if let Err(e) = self.dir.rename(&data_tmp, &data_name) {
                self.cleanup_unpublished(&[&data_tmp])?;
                return Err(e.into());
            }
            if let Err(e) = self.dir.write_new(&meta_tmp, &raw) {
                if matches!(&e, DiskBlobError::Cleanup(_)) {
                    self.poison();
                }
                self.cleanup_unpublished(&[&data_name])?;
                return Err(e);
            }
            if let Err(e) = self.dir.rename(&meta_tmp, &meta_name) {
                self.cleanup_unpublished(&[&meta_tmp, &data_name])?;
                return Err(e.into());
            }
            if let Err(e) = self.dir.sync() {
                self.cleanup_unpublished(&[&meta_name, &data_name])?;
                return Err(e.into());
            }
            let protected_hash = meta.hash.clone();
            self.total = self.total.saturating_add(meta.size);
            self.entries.insert(
                meta.hash.clone(),
                Entry {
                    size: meta.size,
                    meta,
                    inserted_ms,
                },
            );
            self.evict_to_cap(Some(&protected_hash))
        }
        #[cfg(not(unix))]
        {
            let _ = (meta, reader);
            Err(DiskBlobError::UnsupportedPlatform)
        }
    }

    /// Reads one verified chunk only. Chunk hashes are checked after each read, so changed disk bytes are never
    /// returned. A full-file hash and every chunk hash are checked on restart scan.
    pub fn read_chunk(
        &mut self,
        hash: &str,
        index: u32,
    ) -> Result<Option<(BlobMeta, Vec<u8>)>, DiskBlobError> {
        #[cfg(unix)]
        {
            self.ensure_healthy()?;
            if !valid_hash(hash) {
                return Ok(None);
            }
            let Some(entry) = self.entries.get(hash).cloned() else {
                return Ok(None);
            };
            let result = (|| {
                let mut file = self.dir.open_read(&blob_name(hash))?;
                let md = file.metadata()?;
                if !md.is_file() || md.len() != entry.size || md.len() > MAX_BLOB {
                    return Err(DiskBlobError::Integrity(hash.into()));
                }
                let i = index as usize;
                if i >= entry.meta.chunks.len() {
                    return Ok(None);
                }
                let start = i * CHUNK;
                let len = (entry.size as usize - start).min(CHUNK);
                file.seek(SeekFrom::Start(start as u64))?;
                let mut data = vec![0; len];
                file.read_exact(&mut data)?;
                if chunk_hash(&data) != entry.meta.chunks[i] {
                    return Err(DiskBlobError::Integrity(hash.into()));
                }
                Ok(Some((entry.meta.clone(), data)))
            })();
            match result {
                Ok(Some(value)) => Ok(Some(value)),
                Ok(None) => Ok(None),
                Err(e) if proven_invalid(&e) => {
                    self.remove_unchecked(hash)?;
                    Err(e)
                }
                Err(e) => Err(e),
            }
        }
        #[cfg(not(unix))]
        {
            let _ = (hash, index);
            Err(DiskBlobError::UnsupportedPlatform)
        }
    }

    /// Copies a blob to a writer one verified chunk at a time without materializing the full file.
    pub fn copy_to_writer(
        &mut self,
        hash: &str,
        writer: &mut dyn Write,
    ) -> Result<Option<BlobMeta>, DiskBlobError> {
        let Some(meta) = self.metadata(hash).cloned() else {
            return Ok(None);
        };
        for index in 0..meta.chunks.len() {
            let Some((_, bytes)) = self.read_chunk(hash, index as u32)? else {
                return Err(DiskBlobError::Integrity(hash.into()));
            };
            writer.write_all(&bytes)?;
        }
        Ok(Some(meta))
    }

    pub fn read_chunk_frame(
        &mut self,
        hash: &str,
        index: u32,
    ) -> Result<Option<BlobChunk>, DiskBlobError> {
        let Some((meta, bytes)) = self.read_chunk(hash, index)? else {
            return Ok(None);
        };
        use base64::Engine as _;
        Ok(Some(BlobChunk {
            hash: meta.hash,
            index,
            data: base64::engine::general_purpose::STANDARD.encode(bytes),
        }))
    }

    /// Every kept record and when it landed (unix ms): the catalog linked computers see (b5).
    pub fn catalog(&self) -> Vec<(BlobMeta, u64)> {
        self.entries
            .values()
            .map(|e| (e.meta.clone(), e.inserted_ms.min(u64::MAX as u128) as u64))
            .collect()
    }

    /// Bytes of a device pull kept so far, beside the blobs as `<hash>.part`; they survive a restart so the pull
    /// resumes (b5).
    pub fn partial(&self, hash: &str) -> Result<Vec<u8>, DiskBlobError> {
        #[cfg(unix)]
        {
            self.ensure_healthy()?;
            if !valid_hash(hash) {
                return Ok(vec![]);
            }
            match self.dir.read_bounded(&partial_name(hash), MAX_BLOB + 1) {
                Ok(bytes) => Ok(bytes),
                Err(DiskBlobError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
                Err(e) => Err(e),
            }
        }
        #[cfg(not(unix))]
        {
            let _ = hash;
            Err(DiskBlobError::UnsupportedPlatform)
        }
    }

    /// Grow the kept partial at `offset`: an earlier tail is cut first, never overwritten past (b5).
    pub fn put_partial(
        &mut self,
        hash: &str,
        offset: u64,
        bytes: &[u8],
    ) -> Result<(), DiskBlobError> {
        #[cfg(unix)]
        {
            self.ensure_healthy()?;
            if !valid_hash(hash) {
                return Err(DiskBlobError::Integrity(hash.into()));
            }
            let Some(end) = offset.checked_add(bytes.len() as u64) else {
                return Err(DiskBlobError::TooLarge {
                    size: u64::MAX,
                    quota: self.cap,
                });
            };
            if end > MAX_BLOB {
                return Err(DiskBlobError::TooLarge {
                    size: end,
                    quota: self.cap,
                });
            }
            let mut f = self.dir.open_rw_create(&partial_name(hash))?;
            if f.metadata()?.len() > offset {
                f.set_len(offset)?;
            }
            f.seek(SeekFrom::Start(offset))?;
            f.write_all(bytes)?;
            f.sync_all()?;
            Ok(())
        }
        #[cfg(not(unix))]
        {
            let _ = (hash, offset, bytes);
            Err(DiskBlobError::UnsupportedPlatform)
        }
    }

    /// Delete the kept partial: the pull finished or the bytes failed their check (b5).
    pub fn drop_partial(&mut self, hash: &str) -> Result<(), DiskBlobError> {
        #[cfg(unix)]
        {
            self.ensure_healthy()?;
            if valid_hash(hash) {
                self.dir.unlink(&partial_name(hash))?;
            }
            Ok(())
        }
        #[cfg(not(unix))]
        {
            let _ = hash;
            Err(DiskBlobError::UnsupportedPlatform)
        }
    }

    pub fn remove(&mut self, hash: &str) -> Result<bool, DiskBlobError> {
        #[cfg(unix)]
        {
            self.ensure_healthy()?;
            if !valid_hash(hash) {
                return Ok(false);
            }
            let existed = self.entries.contains_key(hash);
            self.remove_unchecked(hash)?;
            Ok(existed)
        }
        #[cfg(not(unix))]
        {
            let _ = hash;
            Err(DiskBlobError::UnsupportedPlatform)
        }
    }

    #[cfg(unix)]
    fn load_and_reconcile(&mut self) -> Result<(), DiskBlobError> {
        let mut sidecars = HashMap::new();
        let mut payloads = HashMap::new();
        for name in self.dir.names()? {
            if name.starts_with(".tmp-") {
                self.dir.unlink(&name)?;
                continue;
            }
            if let Some(hash) = name.strip_suffix(".json").filter(|h| valid_hash(h)) {
                sidecars.insert(hash.to_owned(), name);
            } else if let Some(hash) = name.strip_suffix(".blob").filter(|h| valid_hash(h)) {
                payloads.insert(hash.to_owned(), name);
            }
        }
        for (hash, sidecar) in sidecars {
            let Some(payload) = payloads.remove(&hash) else {
                self.dir.unlink(&sidecar)?;
                continue;
            };
            let record = (|| {
                let raw = self.dir.read_bounded(&sidecar, META_FILE_MAX)?;
                let record: StoredMeta = crate::json_from_slice(&raw)
                    .map_err(|e| DiskBlobError::Metadata(e.to_string()))?;
                blob::validate_meta(&record.meta)
                    .map_err(|e| DiskBlobError::Metadata(e.detail()))?;
                if record.meta.hash != hash {
                    return Err(DiskBlobError::Integrity(hash.clone()));
                }
                let file = self.dir.open_read(&payload)?;
                let size = file.metadata()?.len();
                if size != record.meta.size
                    || size > MAX_BLOB
                    || !verify_file(file, &record.meta, size)?
                {
                    return Err(DiskBlobError::Integrity(hash.clone()));
                }
                Ok((record, size))
            })();
            match record {
                Ok((record, size)) => {
                    self.total = self.total.saturating_add(size);
                    self.entries.insert(
                        hash,
                        Entry {
                            meta: record.meta,
                            inserted_ms: record.inserted_ms,
                            size,
                        },
                    );
                }
                Err(e) if proven_invalid(&e) => {
                    self.dir.unlink(&sidecar)?;
                    self.dir.unlink(&payload)?;
                }
                Err(e) => return Err(e),
            }
        }
        for (_, name) in payloads {
            self.dir.unlink(&name)?;
        }
        Ok(())
    }

    fn evict_to_cap(&mut self, protected: Option<&str>) -> Result<(), DiskBlobError> {
        #[cfg(unix)]
        {
            while self.total > self.cap || self.entries.len() > MAX_DISK_ENTRIES {
                let Some(oldest) = self
                    .entries
                    .iter()
                    .filter(|(hash, _)| protected != Some(hash.as_str()))
                    .min_by_key(|(hash, entry)| (entry.inserted_ms, hash.to_string()))
                    .map(|(hash, _)| hash.clone())
                else {
                    break;
                };
                self.remove_unchecked(&oldest)?;
            }
        }
        Ok(())
    }

    #[cfg(unix)]
    fn remove_unchecked(&mut self, hash: &str) -> Result<(), DiskBlobError> {
        if let Err(e) = self.dir.unlink(&blob_name(hash)) {
            self.poison();
            return Err(e.into());
        }
        if let Err(e) = self.dir.unlink(&meta_name(hash)) {
            self.poison();
            return Err(e.into());
        }
        if let Err(e) = self.dir.sync() {
            self.poison();
            return Err(e.into());
        }
        if let Some(entry) = self.entries.remove(hash) {
            self.total = self.total.saturating_sub(entry.size);
        }
        Ok(())
    }

    fn ensure_healthy(&self) -> Result<(), DiskBlobError> {
        if self.poisoned {
            Err(DiskBlobError::Poisoned)
        } else {
            Ok(())
        }
    }

    #[cfg(unix)]
    fn poison(&mut self) {
        self.poisoned = true;
        self.total = u64::MAX;
    }

    #[cfg(unix)]
    fn cleanup_unpublished(&mut self, names: &[&str]) -> Result<(), DiskBlobError> {
        for name in names {
            if let Err(e) = self.dir.unlink(name) {
                self.poison();
                return Err(DiskBlobError::Cleanup(e.to_string()));
            }
        }
        if let Err(e) = self.dir.sync() {
            self.poison();
            return Err(DiskBlobError::Cleanup(e.to_string()));
        }
        Ok(())
    }

    fn temp_name(&self, kind: &str) -> String {
        let id = self.next_temp.fetch_add(1, Ordering::Relaxed);
        format!(".tmp-{kind}-{}-{id}", std::process::id())
    }
}

impl Drop for BlobDiskStore {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use fs2::FileExt;
            let _ = FileExt::unlock(&self.lock);
        }
    }
}

fn valid_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn blob_name(hash: &str) -> String {
    format!("{hash}.blob")
}
fn partial_name(hash: &str) -> String {
    format!("{hash}.part")
}
fn meta_name(hash: &str) -> String {
    format!("{hash}.json")
}
fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn proven_invalid(error: &DiskBlobError) -> bool {
    match error {
        DiskBlobError::Metadata(_) | DiskBlobError::Integrity(_) | DiskBlobError::UnsafePath(_) => {
            true
        }
        DiskBlobError::Io(e) => matches!(
            e.kind(),
            std::io::ErrorKind::NotFound | std::io::ErrorKind::UnexpectedEof
        ),
        _ => false,
    }
}

fn validate_reader<R: Read + ?Sized>(meta: &BlobMeta, reader: &mut R) -> Result<(), DiskBlobError> {
    let mut whole = Sha256::new();
    let mut buf = [0u8; CHUNK];
    for (i, expected) in meta.chunks.iter().enumerate() {
        let len = (meta.size as usize - i * CHUNK).min(CHUNK);
        if let Err(e) = reader.read_exact(&mut buf[..len]) {
            if e.kind() == std::io::ErrorKind::UnexpectedEof {
                return Err(DiskBlobError::Integrity(meta.hash.clone()));
            }
            return Err(e.into());
        }
        if chunk_hash(&buf[..len]) != *expected {
            return Err(DiskBlobError::Integrity(meta.hash.clone()));
        }
        whole.update(&buf[..len]);
    }
    let mut extra = [0u8; 1];
    if reader.read(&mut extra)? != 0 || digest_hex(whole.finalize()) != meta.hash {
        return Err(DiskBlobError::Integrity(meta.hash.clone()));
    }
    Ok(())
}

fn read_limited(
    mut reader: impl Read,
    expected_size: u64,
    max: u64,
) -> Result<Vec<u8>, DiskBlobError> {
    if expected_size > max {
        return Err(DiskBlobError::Metadata("sidecar exceeds cap".into()));
    }
    let mut out = Vec::with_capacity(expected_size as usize);
    reader
        .by_ref()
        .take(max.saturating_add(1))
        .read_to_end(&mut out)?;
    if out.len() as u64 > max || out.len() as u64 != expected_size {
        return Err(DiskBlobError::Metadata(
            "sidecar changed while reading".into(),
        ));
    }
    Ok(out)
}

fn digest_hex(digest: impl AsRef<[u8]>) -> String {
    digest.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}
fn chunk_hash(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(b"seq-peer/v1/chunk\n");
    h.update(bytes);
    digest_hex(h.finalize())
}

/// Verify whole-file and per-chunk identities using one fixed-size buffer.
#[cfg(unix)]
fn verify_file(mut file: File, meta: &BlobMeta, size: u64) -> Result<bool, DiskBlobError> {
    if size != meta.size || size > MAX_BLOB {
        return Ok(false);
    }
    let mut whole = Sha256::new();
    let mut buf = [0u8; CHUNK];
    for (i, expected) in meta.chunks.iter().enumerate() {
        let len = (size as usize - i * CHUNK).min(CHUNK);
        file.read_exact(&mut buf[..len])?;
        whole.update(&buf[..len]);
        if chunk_hash(&buf[..len]) != *expected {
            return Ok(false);
        }
    }
    let mut extra = [0u8; 1];
    if file.read(&mut extra)? != 0 {
        return Ok(false);
    }
    Ok(digest_hex(whole.finalize()) == meta.hash)
}

#[cfg(unix)]
struct SafeDir(File);

#[cfg(unix)]
impl SafeDir {
    fn open(path: &Path) -> Result<Self, DiskBlobError> {
        use std::ffi::CString;
        use std::os::fd::{AsRawFd, FromRawFd};
        use std::os::unix::ffi::OsStrExt;
        let root = CString::new("/").unwrap();
        let fd = unsafe {
            libc::open(
                root.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let mut dir = unsafe { File::from_raw_fd(fd) };
        for component in path.components() {
            match component {
                Component::RootDir => {}
                Component::Normal(part) => {
                    let name = CString::new(part.as_bytes())
                        .map_err(|_| DiskBlobError::UnsafePath(path.into()))?;
                    let mk = unsafe { libc::mkdirat(dir.as_raw_fd(), name.as_ptr(), 0o700) };
                    if mk < 0 {
                        let e = std::io::Error::last_os_error();
                        if e.kind() != std::io::ErrorKind::AlreadyExists {
                            return Err(e.into());
                        }
                    }
                    let fd = unsafe {
                        libc::openat(
                            dir.as_raw_fd(),
                            name.as_ptr(),
                            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                        )
                    };
                    if fd < 0 {
                        return Err(DiskBlobError::UnsafePath(path.into()));
                    }
                    dir = unsafe { File::from_raw_fd(fd) };
                }
                _ => return Err(DiskBlobError::UnsafePath(path.into())),
            }
        }
        if unsafe { libc::fchmod(dir.as_raw_fd(), 0o700) } < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(Self(dir))
    }

    fn open_flags(&self, name: &str, flags: i32, mode: u32) -> Result<File, DiskBlobError> {
        use std::ffi::CString;
        use std::os::fd::{AsRawFd, FromRawFd};
        let label = name.to_owned();
        let name =
            CString::new(name).map_err(|_| DiskBlobError::UnsafePath(self.display_name(&label)))?;
        let fd = unsafe {
            libc::openat(
                self.0.as_raw_fd(),
                name.as_ptr(),
                flags | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK,
                mode,
            )
        };
        if fd < 0 {
            let e = std::io::Error::last_os_error();
            if e.raw_os_error() == Some(libc::ELOOP) || e.kind() == std::io::ErrorKind::IsADirectory
            {
                return Err(DiskBlobError::UnsafePath(self.display_name(&label)));
            }
            return Err(e.into());
        }
        let file = unsafe { File::from_raw_fd(fd) };
        if !file.metadata()?.is_file() {
            return Err(DiskBlobError::UnsafePath(
                self.display_name(name.to_string_lossy().as_ref()),
            ));
        }
        Ok(file)
    }

    fn open_rw_create(&self, name: &str) -> Result<File, DiskBlobError> {
        self.open_flags(name, libc::O_RDWR | libc::O_CREAT, 0o600)
    }
    fn open_read(&self, name: &str) -> Result<File, DiskBlobError> {
        self.open_flags(name, libc::O_RDONLY, 0)
    }
    fn write_new(&self, name: &str, bytes: &[u8]) -> Result<(), DiskBlobError> {
        let mut f = self.open_flags(name, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL, 0o600)?;
        let result = (|| {
            for part in bytes.chunks(CHUNK) {
                f.write_all(part)?;
            }
            f.sync_all()?;
            Ok(())
        })();
        if let Err(error) = result {
            drop(f);
            if let Err(cleanup) = self.unlink(name).and_then(|_| self.sync()) {
                return Err(DiskBlobError::Cleanup(cleanup.to_string()));
            }
            return Err(error);
        }
        Ok(())
    }

    fn write_verified_blob<R: Read + ?Sized>(
        &self,
        name: &str,
        meta: &BlobMeta,
        reader: &mut R,
    ) -> Result<(), DiskBlobError> {
        let mut f = self.open_flags(name, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL, 0o600)?;
        let result = (|| {
            let mut whole = Sha256::new();
            let mut buf = [0u8; CHUNK];
            for (i, expected) in meta.chunks.iter().enumerate() {
                let len = (meta.size as usize - i * CHUNK).min(CHUNK);
                if let Err(e) = reader.read_exact(&mut buf[..len]) {
                    if e.kind() == std::io::ErrorKind::UnexpectedEof {
                        return Err(DiskBlobError::Integrity(meta.hash.clone()));
                    }
                    return Err(e.into());
                }
                if chunk_hash(&buf[..len]) != *expected {
                    return Err(DiskBlobError::Integrity(meta.hash.clone()));
                }
                whole.update(&buf[..len]);
                f.write_all(&buf[..len])?;
            }
            let mut extra = [0u8; 1];
            if reader.read(&mut extra)? != 0 || digest_hex(whole.finalize()) != meta.hash {
                return Err(DiskBlobError::Integrity(meta.hash.clone()));
            }
            f.sync_all()?;
            Ok(())
        })();
        if let Err(error) = result {
            drop(f);
            if let Err(cleanup) = self.unlink(name).and_then(|_| self.sync()) {
                return Err(DiskBlobError::Cleanup(cleanup.to_string()));
            }
            return Err(error);
        }
        Ok(())
    }
    fn read_bounded(&self, name: &str, max: u64) -> Result<Vec<u8>, DiskBlobError> {
        let f = self.open_read(name)?;
        let size = f.metadata()?.len();
        read_limited(f, size, max)
    }
    fn rename(&self, from: &str, to: &str) -> std::io::Result<()> {
        use std::ffi::CString;
        use std::os::fd::AsRawFd;
        let from = CString::new(from).unwrap();
        let to = CString::new(to).unwrap();
        let r = unsafe {
            libc::renameat(
                self.0.as_raw_fd(),
                from.as_ptr(),
                self.0.as_raw_fd(),
                to.as_ptr(),
            )
        };
        if r == 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }
    fn unlink(&self, name: &str) -> std::io::Result<()> {
        use std::ffi::CString;
        use std::os::fd::AsRawFd;
        let name = CString::new(name).unwrap();
        let r = unsafe { libc::unlinkat(self.0.as_raw_fd(), name.as_ptr(), 0) };
        if r == 0 {
            Ok(())
        } else {
            let e = std::io::Error::last_os_error();
            if e.kind() == std::io::ErrorKind::NotFound {
                Ok(())
            } else {
                Err(e)
            }
        }
    }
    fn names(&self) -> Result<Vec<String>, DiskBlobError> {
        use std::ffi::CStr;
        use std::mem::MaybeUninit;
        use std::os::fd::AsRawFd;
        let dup = unsafe { libc::dup(self.0.as_raw_fd()) };
        if dup < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let dir = unsafe { libc::fdopendir(dup) };
        if dir.is_null() {
            unsafe {
                libc::close(dup);
            }
            return Err(std::io::Error::last_os_error().into());
        }
        let mut names = Vec::new();
        loop {
            let mut ent = MaybeUninit::<libc::dirent>::uninit();
            let mut result = std::ptr::null_mut();
            #[allow(deprecated)]
            let rc = unsafe { libc::readdir_r(dir, ent.as_mut_ptr(), &mut result) };
            if rc != 0 {
                unsafe {
                    libc::closedir(dir);
                }
                return Err(std::io::Error::from_raw_os_error(rc).into());
            }
            if result.is_null() {
                break;
            }
            let name = unsafe { CStr::from_ptr((*result).d_name.as_ptr()) }
                .to_string_lossy()
                .into_owned();
            if name != "." && name != ".." {
                names.push(name);
                if names.len() > MAX_DISK_ENTRIES * 2 + 16 {
                    unsafe {
                        libc::closedir(dir);
                    }
                    return Err(DiskBlobError::Metadata(
                        "store directory entry count exceeds scan cap".into(),
                    ));
                }
            }
        }
        unsafe {
            libc::closedir(dir);
        }
        Ok(names)
    }
    fn sync(&self) -> std::io::Result<()> {
        self.0.sync_all()
    }
    fn display_name(&self, name: &str) -> PathBuf {
        PathBuf::from(name)
    }
}

#[cfg(unix)]
fn absolute(path: &Path) -> Result<PathBuf, DiskBlobError> {
    let mut out = if path.is_absolute() {
        PathBuf::new()
    } else {
        std::env::current_dir()?
    };
    let mut has_normal = false;
    for c in path.components() {
        match c {
            Component::RootDir => out.push("/"),
            Component::Normal(p) => {
                out.push(p);
                has_normal = true;
            }
            Component::CurDir => {}
            _ => return Err(DiskBlobError::UnsafePath(path.into())),
        }
    }
    if !has_normal {
        return Err(DiskBlobError::UnsafePath(path.into()));
    }
    Ok(out)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    static ID: AtomicUsize = AtomicUsize::new(1);
    fn temp(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "seq-peer-store-{tag}-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p.canonicalize().unwrap()
    }
    fn meta(name: &str, data: &[u8]) -> BlobMeta {
        blob::chunk(name, "text/plain", data, "ana", None)
            .unwrap()
            .0
    }
    fn read_all(store: &mut BlobDiskStore, meta: &BlobMeta) -> Vec<u8> {
        (0..meta.chunks.len())
            .flat_map(|i| store.read_chunk(&meta.hash, i as u32).unwrap().unwrap().1)
            .collect()
    }

    #[test]
    fn temp_root_has_no_symlink_ancestors() {
        let root = temp("canonical");
        assert_eq!(root, root.canonicalize().unwrap());
        drop(BlobDiskStore::open(&root, 1024).unwrap());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn poisoned_store_queries_do_not_claim_cached_bytes_are_available() {
        let root = temp("poisoned-queries");
        let bytes = b"entry exists but its store is poisoned";
        let meta = meta("notes.txt", bytes);
        let mut store = BlobDiskStore::open(&root, 1024).unwrap();
        store.put(meta.clone(), bytes).unwrap();
        store.poisoned = true;
        let adapter = AppBlobStore(sequence_core::sync::Mutex::new(store));

        assert!(blob::BlobPersistence::contains(&adapter, &meta.hash).is_err());
        assert!(blob::BlobPersistence::metadata(&adapter, &meta.hash).is_err());

        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn persists_real_bytes_and_revalidates_them_on_reopen() {
        let root = temp("restore");
        let bytes = b"saved outside the signed session";
        let m = meta("notes.txt", bytes);
        {
            let mut s = BlobDiskStore::open(&root, 1024).unwrap();
            s.put(m.clone(), bytes).unwrap();
            assert_eq!(s.total(), bytes.len() as u64);
        }
        let mut s = BlobDiskStore::open(&root, 1024).unwrap();
        assert_eq!(read_all(&mut s, &m), bytes);
        assert_eq!(s.total(), bytes.len() as u64);
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn chunk_copy_revalidates_each_chunk_and_streams_to_writer() {
        let root = temp("copy-writer");
        let bytes: Vec<u8> = (0..(CHUNK * 2 + 23)).map(|i| (i % 239) as u8).collect();
        let m = meta("large.txt", &bytes);
        let mut store = BlobDiskStore::open(&root, bytes.len() as u64 + 1).unwrap();
        store.put(m.clone(), &bytes).unwrap();
        let mut copied = Vec::new();
        assert_eq!(
            store.copy_to_writer(&m.hash, &mut copied).unwrap(),
            Some(m.clone())
        );
        assert_eq!(copied, bytes);
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn streaming_put_crosses_chunk_boundaries_without_assembling_a_second_blob() {
        let root = temp("stream-input");
        let bytes: Vec<u8> = (0..(CHUNK * 2 + 19)).map(|i| (i % 251) as u8).collect();
        let m = meta("large.txt", &bytes);
        let mut s = BlobDiskStore::open(&root, bytes.len() as u64 + 1).unwrap();
        s.put_reader(m.clone(), &mut std::io::Cursor::new(&bytes))
            .unwrap();
        assert_eq!(read_all(&mut s, &m), bytes);
        let mut extra = bytes.clone();
        extra.push(0);
        let m = meta("with-extra.txt", &bytes);
        assert!(matches!(
            s.put_reader(m, &mut std::io::Cursor::new(extra)),
            Err(DiskBlobError::Integrity(_))
        ));
        assert_eq!(s.len(), 1);
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn valid_stream_repairs_a_corrupt_existing_payload() {
        let root = temp("repair-corrupt");
        let bytes = b"the correct content-addressed bytes";
        let m = meta("repair.txt", bytes);
        let mut s = BlobDiskStore::open(&root, 1024).unwrap();
        s.put(m.clone(), bytes).unwrap();
        std::fs::write(root.join(format!("{}.blob", m.hash)), b"tampered").unwrap();
        s.put_reader(m.clone(), &mut std::io::Cursor::new(bytes))
            .unwrap();
        assert_eq!(read_all(&mut s, &m), bytes);
        assert_eq!(s.total(), bytes.len() as u64);
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn one_owner_and_restart_recount_enforce_shared_oldest_first_quota() {
        let root = temp("quota");
        let a = b"123456";
        let b = b"abcdef";
        let ma = meta("a.txt", a);
        let mb = meta("b.txt", b);
        {
            let mut s = BlobDiskStore::open(&root, 20).unwrap();
            s.put(ma.clone(), a).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(3));
            s.put(mb.clone(), b).unwrap();
            assert!(matches!(
                BlobDiskStore::open(&root, 20),
                Err(DiskBlobError::AlreadyOwned(_))
            ));
        }
        let mut s = BlobDiskStore::open(&root, 10).unwrap();
        assert_eq!(s.total(), 6);
        assert!(s.read_chunk(&ma.hash, 0).unwrap().is_none());
        assert_eq!(read_all(&mut s, &mb), b);
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn metadata_entry_limit_also_evicts_oldest_records() {
        let root = temp("entry-cap");
        let mut s = BlobDiskStore::open(&root, 10_000).unwrap();
        let mut first = None;
        for n in 0..=MAX_DISK_ENTRIES {
            let data = n.to_string();
            let m = meta(&format!("{n}.txt"), data.as_bytes());
            if n == 0 {
                first = Some(m.hash.clone());
            }
            s.put(m, data.as_bytes()).unwrap();
            if n == 0 {
                std::thread::sleep(std::time::Duration::from_millis(3));
            }
        }
        assert_eq!(s.len(), MAX_DISK_ENTRIES);
        assert_eq!(s.read_chunk(first.as_deref().unwrap(), 0).unwrap(), None);
        drop(s);
        let s = BlobDiskStore::open(&root, 10_000).unwrap();
        assert_eq!(s.len(), MAX_DISK_ENTRIES);
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn insertion_survives_equal_or_coarse_timestamp_eviction_ties() {
        let root = temp("protected-insert");
        let mut store = BlobDiskStore::open(&root, u64::MAX).unwrap();
        for n in 0..MAX_DISK_ENTRIES {
            let data = format!("old-{n}");
            let m = meta("old.txt", data.as_bytes());
            store.put(m, data.as_bytes()).unwrap();
        }
        for entry in store.entries.values_mut() {
            entry.inserted_ms = u128::MAX;
        }
        let data = b"new entry must survive";
        let newest = meta("new.txt", data);
        let newest_hash = newest.hash.clone();
        store.put(newest, data).unwrap();
        assert!(store.contains(&newest_hash));
        assert_eq!(store.len(), MAX_DISK_ENTRIES);
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn missing_and_corrupt_payloads_are_removed_and_oversize_is_refused() {
        let root = temp("integrity");
        let a = b"valid";
        let ma = meta("a.txt", a);
        let mb = meta("b.txt", b"lost");
        {
            let mut s = BlobDiskStore::open(&root, 1024).unwrap();
            s.put(ma.clone(), a).unwrap();
            s.put(mb.clone(), b"lost").unwrap();
        }
        std::fs::remove_file(root.join(format!("{}.blob", mb.hash))).unwrap();
        std::fs::write(root.join(format!("{}.blob", ma.hash)), b"tampered").unwrap();
        let mut s = BlobDiskStore::open(&root, 10).unwrap();
        assert!(s.is_empty());
        assert_eq!(s.total(), 0);
        let big = vec![1; 11];
        assert!(matches!(
            s.put(meta("big.txt", &big), &big),
            Err(DiskBlobError::TooLarge {
                size: 11,
                quota: 10
            })
        ));
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_payload_changed_after_open_is_never_returned() {
        let root = temp("live-corruption");
        let bytes = b"changed after the cache was opened";
        let m = meta("x.txt", bytes);
        let mut s = BlobDiskStore::open(&root, 1024).unwrap();
        s.put(m.clone(), bytes).unwrap();
        std::fs::write(root.join(format!("{}.blob", m.hash)), b"tampered").unwrap();
        assert!(matches!(
            s.read_chunk(&m.hash, 0),
            Err(DiskBlobError::Integrity(_))
        ));
        assert!(s.is_empty());
        assert_eq!(s.total(), 0);
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn wrong_content_and_failed_temp_creation_leave_no_published_entry() {
        let root = temp("failed-write");
        let bytes = b"content";
        let m = meta("x.txt", bytes);
        let mut s = BlobDiskStore::open(&root, 1024).unwrap();
        assert!(matches!(
            s.put(m.clone(), b"wrong"),
            Err(DiskBlobError::Integrity(_))
        ));
        std::fs::write(
            root.join(format!(".tmp-blob-{}-3", std::process::id())),
            b"occupied",
        )
        .unwrap();
        assert!(matches!(s.put(m, bytes), Err(DiskBlobError::Io(_))));
        assert_eq!(s.total(), 0);
        assert_eq!(s.len(), 0);
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_claimed_chunk_hash_must_match_before_any_blob_is_published() {
        let root = temp("bad-chunk-meta");
        let bytes = b"valid whole-file hash, invalid chunk hash";
        let mut m = meta("x.txt", bytes);
        m.chunks[0] = "0".repeat(64);
        let mut s = BlobDiskStore::open(&root, 1024).unwrap();
        assert!(matches!(
            s.put(m.clone(), bytes),
            Err(DiskBlobError::Integrity(_))
        ));
        assert_eq!(s.total(), 0);
        assert_eq!(s.len(), 0);
        assert!(!root.join(format!("{}.blob", m.hash)).exists());
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn failed_unlink_does_not_release_quota_accounting() {
        let root = temp("unlink-fail");
        let bytes = b"retained quota";
        let m = meta("x.txt", bytes);
        let mut s = BlobDiskStore::open(&root, 1024).unwrap();
        s.put(m.clone(), bytes).unwrap();
        let payload = root.join(format!("{}.blob", m.hash));
        std::fs::remove_file(&payload).unwrap();
        std::fs::create_dir(&payload).unwrap();
        assert!(matches!(s.remove(&m.hash), Err(DiskBlobError::Io(_))));
        assert_eq!(
            s.total(),
            u64::MAX,
            "uncertain physical cleanup poisons accounting conservatively"
        );
        assert_eq!(s.len(), 1);
        assert!(matches!(s.remove(&m.hash), Err(DiskBlobError::Poisoned)));
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bounded_sidecar_reader_stops_at_limit_and_transient_io_is_not_corruption() {
        let bytes = vec![b'x'; 40];
        assert!(matches!(
            read_limited(bytes.as_slice(), 8, 8),
            Err(DiskBlobError::Metadata(_))
        ));
        let transient =
            DiskBlobError::Io(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        assert!(!proven_invalid(&transient));
        assert!(proven_invalid(&DiskBlobError::Integrity("hash".into())));
    }

    #[test]
    fn orphan_cleanup_failure_aborts_open_instead_of_undercounting() {
        let root = temp("orphan-fail");
        let hash = "a".repeat(64);
        std::fs::create_dir(root.join(format!("{hash}.blob"))).unwrap();
        assert!(matches!(
            BlobDiskStore::open(&root, 1024),
            Err(DiskBlobError::Io(_))
        ));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejects_symlink_ancestors_and_symlink_payloads_without_following_them() {
        use std::os::unix::fs::symlink;
        let base = temp("symlink");
        let outside = base.join("outside");
        std::fs::create_dir(&outside).unwrap();
        let alias = base.join("alias");
        symlink(&outside, &alias).unwrap();
        assert!(matches!(
            BlobDiskStore::open(alias.join("store"), 1024),
            Err(DiskBlobError::UnsafePath(_))
        ));
        let root = base.join("store");
        std::fs::create_dir(&root).unwrap();
        let bytes = b"outside";
        let m = meta("x.txt", bytes);
        std::fs::write(outside.join("victim"), bytes).unwrap();
        symlink(
            outside.join("victim"),
            root.join(format!("{}.blob", m.hash)),
        )
        .unwrap();
        std::fs::write(
            root.join(format!("{}.json", m.hash)),
            crate::json_to_vec(&StoredMeta {
                meta: m,
                inserted_ms: now_ms(),
            })
            .unwrap(),
        )
        .unwrap();
        let s = BlobDiskStore::open(&root, 1024).unwrap();
        assert!(s.is_empty());
        assert_eq!(std::fs::read(outside.join("victim")).unwrap(), bytes);
        drop(s);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn directory_descriptor_remains_bound_if_the_store_path_is_replaced_by_a_symlink() {
        use std::os::unix::fs::symlink;
        let base = temp("swap");
        let root = base.join("store");
        let outside = base.join("outside");
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("marker"), b"do not touch").unwrap();
        let mut store = BlobDiskStore::open(&root, 1024).unwrap();
        let parked = base.join("parked");
        std::fs::rename(&root, &parked).unwrap();
        symlink(&outside, &root).unwrap();
        let bytes = b"remains in the opened directory";
        let m = meta("x.txt", bytes);
        store.put(m.clone(), bytes).unwrap();
        assert!(parked.join(format!("{}.blob", m.hash)).is_file());
        assert!(!outside.join(format!("{}.blob", m.hash)).exists());
        assert_eq!(
            std::fs::read(outside.join("marker")).unwrap(),
            b"do not touch"
        );
        drop(store);
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn opening_a_fifo_payload_is_nonblocking_and_discards_it() {
        use std::os::unix::ffi::OsStrExt;
        let root = temp("fifo");
        let bytes = b"not a fifo payload";
        let m = meta("x.txt", bytes);
        let fifo = root.join(format!("{}.blob", m.hash));
        let name = std::ffi::CString::new(fifo.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        std::fs::write(
            root.join(format!("{}.json", m.hash)),
            crate::json_to_vec(&StoredMeta {
                meta: m,
                inserted_ms: now_ms(),
            })
            .unwrap(),
        )
        .unwrap();
        let start = std::time::Instant::now();
        let s = BlobDiskStore::open(&root, 1024).unwrap();
        assert!(s.is_empty());
        assert!(start.elapsed() < std::time::Duration::from_millis(500));
        drop(s);
        std::fs::remove_dir_all(root).unwrap();
    }
}
