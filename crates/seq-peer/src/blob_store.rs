//! In-memory mock for session contract tests. Production persistence lives in the application layer.
use crate::blob::{self, BlobChunk, BlobMeta, BlobPersistence, CHUNK};
use sequence_core::sync::Mutex;
use std::collections::HashMap;
use std::io::{Read, Write};

#[derive(Default)]
pub struct MockBlobStore {
    entries: HashMap<String, (BlobMeta, Vec<u8>)>,
    cap: u64,
    total: u64,
}

impl MockBlobStore {
    pub fn new(cap: u64) -> Self {
        Self {
            cap,
            ..Self::default()
        }
    }
    pub fn contains(&self, hash: &str) -> bool {
        self.entries.contains_key(hash)
    }
    pub fn metadata(&self, hash: &str) -> Option<&BlobMeta> {
        self.entries.get(hash).map(|e| &e.0)
    }
    pub fn total(&self) -> u64 {
        self.total
    }
    pub fn put(&mut self, meta: BlobMeta, bytes: &[u8]) -> Result<(), String> {
        if meta.size > self.cap {
            return Err("quota exceeded".into());
        }
        let old = self
            .entries
            .insert(meta.hash.clone(), (meta.clone(), bytes.to_vec()));
        self.total = self
            .total
            .saturating_sub(old.map_or(0, |e| e.0.size))
            .saturating_add(meta.size);
        Ok(())
    }
    pub fn read_chunk(
        &self,
        hash: &str,
        index: u32,
    ) -> Result<Option<(BlobMeta, Vec<u8>)>, String> {
        let Some((meta, bytes)) = self.entries.get(hash) else {
            return Ok(None);
        };
        let start = index as usize * CHUNK;
        if start >= bytes.len() {
            return Ok(None);
        }
        Ok(Some((
            meta.clone(),
            bytes[start..(start + CHUNK).min(bytes.len())].to_vec(),
        )))
    }
}

impl BlobPersistence for Mutex<MockBlobStore> {
    fn contains(&self, hash: &str) -> Result<bool, String> {
        Ok(self.lock().map_err(|e| e.to_string())?.contains(hash))
    }
    fn metadata(&self, hash: &str) -> Result<Option<BlobMeta>, String> {
        Ok(self
            .lock()
            .map_err(|e| e.to_string())?
            .metadata(hash)
            .cloned())
    }
    fn put_reader(&self, meta: BlobMeta, reader: &mut dyn Read) -> Result<(), String> {
        let mut bytes = Vec::new();
        reader
            .take(meta.size.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 != meta.size || blob::file_hash(&bytes) != meta.hash {
            return Err("invalid blob bytes".into());
        }
        self.lock().map_err(|e| e.to_string())?.put(meta, &bytes)
    }
    fn read_chunk_frame(&self, hash: &str, index: u32) -> Result<Option<BlobChunk>, String> {
        let Some((meta, bytes)) = self
            .lock()
            .map_err(|e| e.to_string())?
            .read_chunk(hash, index)?
        else {
            return Ok(None);
        };
        use base64::Engine as _;
        Ok(Some(BlobChunk {
            hash: meta.hash,
            index,
            data: base64::engine::general_purpose::STANDARD.encode(bytes),
        }))
    }
    fn copy_to_writer(
        &self,
        hash: &str,
        writer: &mut dyn Write,
    ) -> Result<Option<BlobMeta>, String> {
        let Some((meta, bytes)) = self
            .lock()
            .map_err(|e| e.to_string())?
            .entries
            .get(hash)
            .cloned()
        else {
            return Ok(None);
        };
        writer.write_all(&bytes).map_err(|e| e.to_string())?;
        Ok(Some(meta))
    }
}

#[derive(Clone, Copy)]
pub struct UnavailableBlobStore;

impl BlobPersistence for UnavailableBlobStore {
    fn contains(&self, _: &str) -> Result<bool, String> {
        Err("store poisoned".into())
    }
    fn metadata(&self, _: &str) -> Result<Option<BlobMeta>, String> {
        Err("store poisoned".into())
    }
    fn put_reader(&self, _: BlobMeta, _: &mut dyn Read) -> Result<(), String> {
        Err("store poisoned".into())
    }
    fn read_chunk_frame(&self, _: &str, _: u32) -> Result<Option<BlobChunk>, String> {
        Err("store poisoned".into())
    }
    fn copy_to_writer(&self, _: &str, _: &mut dyn Write) -> Result<Option<BlobMeta>, String> {
        Err("store poisoned".into())
    }
}
