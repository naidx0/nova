//! Durable bounded per-peer outbound ring buffer.
//!
//! Frames queued while a peer is offline survive disconnects and process restarts, then flush in
//! strict FIFO order on reconnect (`docs/formal/RoomSync.tla`). Capacity is per peer; a full peer
//! refuses new frames instead of silently dropping the newest.

use crate::id::{hex, KeyId};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Default per-peer capacity (matches `IrohOptions::peer_queue`).
pub const DEFAULT_CAPACITY: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueError {
    Full,
    Io(String),
    Corrupt(String),
}

impl std::fmt::Display for QueueError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            QueueError::Full => f.write_str("outbound queue is full"),
            QueueError::Io(e) | QueueError::Corrupt(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for QueueError {}

impl From<io::Error> for QueueError {
    fn from(e: io::Error) -> Self {
        QueueError::Io(e.to_string())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredPeer {
    /// Monotonic sequence of the next push (1-based for on-disk clarity).
    next_seq: u64,
    /// Frames still waiting, oldest first: `(seq, base64)`.
    frames: Vec<(u64, String)>,
}

impl Default for StoredPeer {
    fn default() -> Self {
        Self {
            next_seq: 1,
            frames: vec![],
        }
    }
}

#[derive(Debug, Clone)]
struct PeerRing {
    next_seq: u64,
    frames: VecDeque<(u64, Vec<u8>)>,
}

impl Default for PeerRing {
    fn default() -> Self {
        Self {
            next_seq: 1,
            frames: VecDeque::new(),
        }
    }
}

/// Bounded FIFO outbound queue, optionally persisted under a directory (one JSON file per peer).
#[derive(Debug)]
pub struct OutboundQueue {
    capacity: usize,
    root: Option<PathBuf>,
    peers: HashMap<KeyId, PeerRing>,
}

impl OutboundQueue {
    /// In-memory only (tests and short-lived endpoints).
    pub fn memory(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            root: None,
            peers: HashMap::new(),
        }
    }

    /// Open or create a durable queue at `root`. Existing peer files are loaded in FIFO order.
    pub fn open(root: impl AsRef<Path>, capacity: usize) -> Result<Self, QueueError> {
        let root = root.as_ref().to_path_buf();
        fs::create_dir_all(&root)?;
        let mut q = Self {
            capacity: capacity.max(1),
            root: Some(root.clone()),
            peers: HashMap::new(),
        };
        for ent in fs::read_dir(&root)? {
            let ent = ent?;
            let name = ent.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            if !name.ends_with(".json") {
                continue;
            }
            let hex_key = &name[..name.len() - 5];
            let Some(key) = KeyId::from_hex(hex_key) else {
                continue;
            };
            let raw = fs::read(ent.path())?;
            let stored: StoredPeer = crate::json_from_slice(&raw)
                .map_err(|e| QueueError::Corrupt(format!("peer {}: {e}", key.short())))?;
            let mut ring = PeerRing {
                next_seq: stored.next_seq.max(1),
                frames: VecDeque::new(),
            };
            for (seq, b64) in stored.frames {
                let bytes = base64::Engine::decode(
                    &base64::engine::general_purpose::STANDARD,
                    b64.as_bytes(),
                )
                .map_err(|e| QueueError::Corrupt(format!("peer {} seq {seq}: {e}", key.short())))?;
                ring.frames.push_back((seq, bytes));
            }
            // Enforce capacity after load (truncate oldest if a prior run had a higher cap).
            while ring.frames.len() > q.capacity {
                ring.frames.pop_front();
            }
            q.peers.insert(key, ring);
        }
        Ok(q)
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self, peer: &KeyId) -> usize {
        self.peers.get(peer).map(|p| p.frames.len()).unwrap_or(0)
    }

    pub fn is_empty(&self, peer: &KeyId) -> bool {
        self.len(peer) == 0
    }

    pub fn peers_with_frames(&self) -> Vec<KeyId> {
        let mut v: Vec<KeyId> = self
            .peers
            .iter()
            .filter(|(_, r)| !r.frames.is_empty())
            .map(|(k, _)| *k)
            .collect();
        v.sort();
        v
    }

    /// Enqueue `frame` for `peer`. Returns its sequence number. Fails with [`QueueError::Full`]
    /// when that peer already holds `capacity` frames.
    pub fn push(&mut self, peer: KeyId, frame: Vec<u8>) -> Result<u64, QueueError> {
        let cap = self.capacity;
        let ring = self.peers.entry(peer).or_default();
        if ring.frames.len() >= cap {
            return Err(QueueError::Full);
        }
        let seq = ring.next_seq;
        ring.next_seq = ring.next_seq.saturating_add(1);
        ring.frames.push_back((seq, frame));
        self.persist_peer(&peer)?;
        Ok(seq)
    }

    /// Oldest frame for `peer`, if any (does not remove it).
    pub fn peek(&self, peer: &KeyId) -> Option<&[u8]> {
        self.peers
            .get(peer)
            .and_then(|r| r.frames.front().map(|(_, b)| b.as_slice()))
    }

    /// Remove and return the oldest frame after a successful send or ack.
    pub fn pop_front(&mut self, peer: &KeyId) -> Option<Vec<u8>> {
        let out = {
            let ring = self.peers.get_mut(peer)?;
            ring.frames.pop_front().map(|(_, b)| b)
        };
        if out.is_some() {
            let _ = self.persist_peer(peer);
        }
        out
    }

    /// Take every waiting frame for `peer` in FIFO order (reconnect flush). The peer's queue is
    /// emptied; the caller owns delivery. Persistence is updated.
    pub fn drain(&mut self, peer: &KeyId) -> Vec<Vec<u8>> {
        let frames: Vec<Vec<u8>> = self
            .peers
            .get_mut(peer)
            .map(|r| r.frames.drain(..).map(|(_, b)| b).collect())
            .unwrap_or_default();
        if !frames.is_empty() {
            let _ = self.persist_peer(peer);
        }
        frames
    }

    /// Append frames already ordered (e.g. hand-off from an in-memory dial buffer) without
    /// renumbering. Stops before exceeding capacity; returns how many were kept.
    pub fn extend_fifo(&mut self, peer: KeyId, frames: impl IntoIterator<Item = Vec<u8>>) -> usize {
        let mut kept = 0;
        for frame in frames {
            if self.push(peer, frame).is_err() {
                break;
            }
            kept += 1;
        }
        kept
    }

    fn peer_path(&self, peer: &KeyId) -> Option<PathBuf> {
        self.root
            .as_ref()
            .map(|r| r.join(format!("{}.json", hex(&peer.0))))
    }

    fn persist_peer(&self, peer: &KeyId) -> Result<(), QueueError> {
        let Some(path) = self.peer_path(peer) else {
            return Ok(());
        };
        let ring = self.peers.get(peer).cloned().unwrap_or_default();
        if ring.frames.is_empty() && ring.next_seq <= 1 {
            if path.exists() {
                fs::remove_file(&path)?;
            }
            return Ok(());
        }
        let stored = StoredPeer {
            next_seq: ring.next_seq,
            frames: ring
                .frames
                .iter()
                .map(|(seq, b)| {
                    (
                        *seq,
                        base64::Engine::encode(&base64::engine::general_purpose::STANDARD, b),
                    )
                })
                .collect(),
        };
        let bytes =
            crate::json_to_vec_pretty(&stored).map_err(|e| QueueError::Io(e.to_string()))?;
        let tmp = path.with_extension("json.tmp");
        {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(&bytes)?;
            f.sync_all()?;
        }
        fs::rename(&tmp, &path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::Identity;

    fn key(seed: u8) -> KeyId {
        Identity::from_seed(&[seed; 32]).key()
    }

    fn tmp() -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "seq-peer-outbox-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        p
    }

    #[test]
    fn fifo_order_per_peer() {
        let mut q = OutboundQueue::memory(8);
        let a = key(1);
        let b = key(2);
        q.push(a, b"a1".to_vec()).unwrap();
        q.push(b, b"b1".to_vec()).unwrap();
        q.push(a, b"a2".to_vec()).unwrap();
        q.push(a, b"a3".to_vec()).unwrap();
        assert_eq!(
            q.drain(&a),
            [b"a1".to_vec(), b"a2".to_vec(), b"a3".to_vec()]
        );
        assert_eq!(q.drain(&b), [b"b1".to_vec()]);
        assert!(q.is_empty(&a));
    }

    #[test]
    fn bounded_capacity_refuses_when_full() {
        let mut q = OutboundQueue::memory(2);
        let a = key(3);
        assert!(q.push(a, b"1".to_vec()).is_ok());
        assert!(q.push(a, b"2".to_vec()).is_ok());
        assert_eq!(q.push(a, b"3".to_vec()), Err(QueueError::Full));
        assert_eq!(q.len(&a), 2);
        assert_eq!(q.peek(&a), Some(b"1".as_slice()));
    }

    #[test]
    fn persists_across_reopen() {
        let dir = tmp();
        let a = key(4);
        {
            let mut q = OutboundQueue::open(&dir, 16).unwrap();
            q.push(a, b"hello".to_vec()).unwrap();
            q.push(a, b"world".to_vec()).unwrap();
            assert_eq!(q.len(&a), 2);
        }
        let mut q = OutboundQueue::open(&dir, 16).unwrap();
        assert_eq!(q.len(&a), 2);
        assert_eq!(q.drain(&a), [b"hello".to_vec(), b"world".to_vec()]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn drain_on_reconnect_empties_in_order_and_clears_disk() {
        let dir = tmp();
        let a = key(5);
        let mut q = OutboundQueue::open(&dir, 8).unwrap();
        q.push(a, b"one".to_vec()).unwrap();
        q.push(a, b"two".to_vec()).unwrap();
        let flushed = q.drain(&a);
        assert_eq!(flushed, [b"one".to_vec(), b"two".to_vec()]);
        assert!(q.is_empty(&a));
        // Reopen: nothing left for that peer.
        let q2 = OutboundQueue::open(&dir, 8).unwrap();
        assert!(q2.is_empty(&a));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pop_front_acks_oldest_only() {
        let mut q = OutboundQueue::memory(4);
        let a = key(6);
        q.push(a, b"x".to_vec()).unwrap();
        q.push(a, b"y".to_vec()).unwrap();
        assert_eq!(q.pop_front(&a), Some(b"x".to_vec()));
        assert_eq!(q.peek(&a), Some(b"y".as_slice()));
        assert_eq!(q.len(&a), 1);
    }
}
