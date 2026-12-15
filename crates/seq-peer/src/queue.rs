//! Durable bounded per-peer outbound ring buffer.
//!
//! Frames queued while a peer is offline survive disconnects and process restarts, then flush in
//! strict FIFO order on reconnect (`docs/formal/RoomSync.tla`). Capacity is per peer; a full peer
//! refuses new frames instead of silently dropping the newest.
//!
//! On-disk format is append-only JSONL (one frame per line) so a push is O(frame) rather than
//! rewriting the whole pretty-printed base64 blob under the queue mutex. Compaction rewrites the
//! file on pop/drain when the prefix shrinks. Corrupt peer files are quarantined so one bad file
//! cannot abort endpoint start.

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

/// Legacy whole-file snapshot (pre-JSONL). Still loaded on open for one-release migration.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredPeer {
    next_seq: u64,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
struct LogHeader {
    next_seq: u64,
    #[serde(default)]
    epoch: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct LogFrame {
    seq: u64,
    b64: String,
}

fn fresh_epoch() -> u64 {
    let mut bytes = [0u8; 8];
    if getrandom::fill(&mut bytes).is_ok() {
        let v = u64::from_be_bytes(bytes);
        if v != 0 {
            return v;
        }
    }
    1
}

#[derive(Debug, Clone)]
struct PeerRing {
    next_seq: u64,
    epoch: u64,
    frames: VecDeque<(u64, Vec<u8>)>,
    /// Bytes already appended on disk for this peer (avoids rewriting on every push).
    disk_len: usize,
}

impl Default for PeerRing {
    fn default() -> Self {
        Self {
            next_seq: 1,
            epoch: fresh_epoch(),
            frames: VecDeque::new(),
            disk_len: 0,
        }
    }
}

/// Bounded FIFO outbound queue, optionally persisted under a directory (one JSONL file per peer).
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
    /// Corrupt peer files are renamed aside (`.corrupt`) and skipped so start can continue.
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
            let path = ent.path();
            let name = ent.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let (hex_key, legacy) = if let Some(h) = name.strip_suffix(".jsonl") {
                (h, false)
            } else if let Some(h) = name.strip_suffix(".json") {
                (h, true)
            } else {
                continue;
            };
            let Some(key) = KeyId::from_hex(hex_key) else {
                continue;
            };
            match Self::load_peer_file(&path, legacy) {
                Ok(ring) => {
                    let mut ring = ring;
                    while ring.frames.len() > q.capacity {
                        ring.frames.pop_front();
                    }
                    // Rewrite as JSONL if we loaded the legacy whole-file format.
                    if legacy {
                        let _ = q.compact_peer(&key, &ring);
                        let _ = fs::remove_file(&path);
                        if let Some(p) = q.peer_path(&key) {
                            ring.disk_len = fs::metadata(&p).map(|m| m.len() as usize).unwrap_or(0);
                        }
                    }
                    q.peers.insert(key, ring);
                }
                Err(e) => {
                    let dest = path.with_extension(format!(
                        "{}.corrupt",
                        path.extension().and_then(|e| e.to_str()).unwrap_or("bin")
                    ));
                    let _ = fs::rename(&path, &dest);
                    let _ = e; // quarantined; start continues
                }
            }
        }
        Ok(q)
    }

    fn load_peer_file(path: &Path, legacy: bool) -> Result<PeerRing, QueueError> {
        let raw = fs::read(path)?;
        if raw.is_empty() {
            return Ok(PeerRing::default());
        }
        if legacy || raw.first() == Some(&b'{') && !raw.contains(&b'\n') {
            // Single JSON object (legacy pretty/compact snapshot).
            let stored: StoredPeer = crate::json_from_slice(&raw)
                .map_err(|e| QueueError::Corrupt(format!("{}: {e}", path.display())))?;
            return ring_from_stored(stored);
        }
        // JSONL: first line header, then frames.
        let text = std::str::from_utf8(&raw)
            .map_err(|e| QueueError::Corrupt(format!("{}: {e}", path.display())))?;
        let mut lines = text.lines().filter(|l| !l.trim().is_empty());
        let header_line = lines
            .next()
            .ok_or_else(|| QueueError::Corrupt(format!("{}: empty log", path.display())))?;
        let header: LogHeader = crate::json_from_slice(header_line.as_bytes())
            .map_err(|e| QueueError::Corrupt(format!("{} header: {e}", path.display())))?;
        let mut ring = PeerRing {
            next_seq: header.next_seq.max(1),
            epoch: if header.epoch == 0 { 1 } else { header.epoch },
            frames: VecDeque::new(),
            disk_len: raw.len(),
        };
        for line in lines {
            let fr: LogFrame = crate::json_from_slice(line.as_bytes())
                .map_err(|e| QueueError::Corrupt(format!("{} frame: {e}", path.display())))?;
            let bytes = base64::Engine::decode(
                &base64::engine::general_purpose::STANDARD,
                fr.b64.as_bytes(),
            )
            .map_err(|e| QueueError::Corrupt(format!("{} seq {}: {e}", path.display(), fr.seq)))?;
            ring.frames.push_back((fr.seq, bytes));
        }
        // Header next_seq can lag when frames were appended without rewriting the header.
        if let Some(&(seq, _)) = ring.frames.back() {
            ring.next_seq = ring.next_seq.max(seq.saturating_add(1));
        }
        Ok(ring)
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

    /// True when any peer still holds at least one frame (redial / tick wake).
    pub fn has_frames(&self) -> bool {
        self.peers.values().any(|r| !r.frames.is_empty())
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
        ring.frames.push_back((seq, frame.clone()));
        self.append_frame(&peer, seq, &frame)?;
        Ok(seq)
    }

    /// Oldest frame for `peer`, if any (does not remove it).
    pub fn peek(&self, peer: &KeyId) -> Option<&[u8]> {
        self.peers
            .get(peer)
            .and_then(|r| r.frames.front().map(|(_, b)| b.as_slice()))
    }

    /// Oldest `(seq, frame)` for `peer`, if any (does not remove it).
    pub fn peek_head(&self, peer: &KeyId) -> Option<(u64, &[u8])> {
        self.peers
            .get(peer)
            .and_then(|r| r.frames.front().map(|(seq, b)| (*seq, b.as_slice())))
    }

    /// Stable non-zero epoch for `peer`'s sequence space (0 if the peer has never queued a frame).
    pub fn peer_epoch(&self, peer: &KeyId) -> u64 {
        self.peers.get(peer).map(|r| r.epoch).unwrap_or(0)
    }

    /// Remove and return the oldest frame ONLY if its sequence number matches `seq` (RoomSync G3
    /// receiver-confirmed `AckHead`). Stale or out-of-order acks are ignored without popping.
    pub fn ack_head(&mut self, peer: &KeyId, seq: u64) -> Option<Vec<u8>> {
        let out = {
            let ring = self.peers.get_mut(peer)?;
            if ring
                .frames
                .front()
                .is_some_and(|(head_seq, _)| *head_seq == seq)
            {
                ring.frames.pop_front().map(|(_, b)| b)
            } else {
                None
            }
        };
        if out.is_some() {
            let _ = self.persist_compact(peer);
        }
        out
    }

    /// Remove and return the oldest frame after a successful send or ack.
    pub fn pop_front(&mut self, peer: &KeyId) -> Option<Vec<u8>> {
        let out = {
            let ring = self.peers.get_mut(peer)?;
            ring.frames.pop_front().map(|(_, b)| b)
        };
        if out.is_some() {
            let _ = self.persist_compact(peer);
        }
        out
    }

    /// Take every waiting frame for `peer` in FIFO order (reconnect flush). The peer's queue is
    /// emptied; the caller owns delivery. Persistence is updated.
    ///
    /// Prefer peek + pop_front after a successful write for RoomSync AckHead semantics; `drain`
    /// is for tests and explicit reclaim only.
    pub fn drain(&mut self, peer: &KeyId) -> Vec<Vec<u8>> {
        let frames: Vec<Vec<u8>> = self
            .peers
            .get_mut(peer)
            .map(|r| r.frames.drain(..).map(|(_, b)| b).collect())
            .unwrap_or_default();
        if !frames.is_empty() {
            let _ = self.persist_compact(peer);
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
            .map(|r| r.join(format!("{}.jsonl", hex(&peer.0))))
    }

    fn append_frame(&mut self, peer: &KeyId, seq: u64, frame: &[u8]) -> Result<(), QueueError> {
        let Some(path) = self.peer_path(peer) else {
            return Ok(());
        };
        let b64 = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, frame);
        let line = crate::json_to_vec(&LogFrame { seq, b64 })
            .map_err(|e| QueueError::Io(e.to_string()))?;
        let ring = self.peers.entry(*peer).or_default();
        if ring.disk_len == 0 && !path.exists() {
            // New file: write header then the frame.
            let header = crate::json_to_vec(&LogHeader {
                next_seq: ring.next_seq,
                epoch: ring.epoch,
            })
            .map_err(|e| QueueError::Io(e.to_string()))?;
            let mut f = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)?;
            f.write_all(&header)?;
            f.write_all(b"\n")?;
            f.write_all(&line)?;
            f.write_all(b"\n")?;
            // Durability: flush to OS; avoid sync_all on every frame (compacting pop still rewrites).
            f.flush()?;
            ring.disk_len = header.len() + 1 + line.len() + 1;
            return Ok(());
        }
        if ring.disk_len == 0 {
            // File exists from a prior compact; append frame only after ensuring header matches.
            return self.persist_compact(peer);
        }
        // Update header's next_seq by compacting when it drifts, else append frame line.
        // Cheapest correct path: rewrite header+frames only when disk_len==0; else append and
        // patch next_seq via compact every N pushes is complex — rewrite header in place is unsafe.
        // So: append the frame line, and rewrite the whole file only to refresh next_seq when
        // compacting on pop. On push we also need next_seq durable: include it by rewriting the
        // first line is hard with append-only. Compact when creating; on subsequent pushes append
        // the frame and accept next_seq recovery as max(seq)+1 on open if header is stale.
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)?;
        f.write_all(&line)?;
        f.write_all(b"\n")?;
        f.flush()?;
        ring.disk_len = ring.disk_len.saturating_add(line.len() + 1);
        // Keep header next_seq honest without a full rewrite: compact every push that would leave
        // header stale is still O(N). Instead bump by rewriting only when frames were empty
        // (handled above). On open, next_seq = max(header, max frame seq + 1).
        let _ = peer;
        Ok(())
    }

    fn persist_compact(&mut self, peer: &KeyId) -> Result<(), QueueError> {
        let Some(path) = self.peer_path(peer) else {
            return Ok(());
        };
        let ring = self.peers.get(peer).cloned().unwrap_or_default();
        self.compact_peer(peer, &ring)?;
        if let Some(r) = self.peers.get_mut(peer) {
            // disk_len refreshed by compact_peer via rewrite — re-read size.
            r.disk_len = fs::metadata(&path).map(|m| m.len() as usize).unwrap_or(0);
            if r.frames.is_empty() && r.next_seq <= 1 {
                r.disk_len = 0;
            }
        }
        Ok(())
    }

    fn compact_peer(&self, peer: &KeyId, ring: &PeerRing) -> Result<(), QueueError> {
        let Some(path) = self.peer_path(peer) else {
            return Ok(());
        };
        if ring.frames.is_empty() && ring.next_seq <= 1 {
            if path.exists() {
                fs::remove_file(&path)?;
            }
            return Ok(());
        }
        let mut out = Vec::new();
        let header = crate::json_to_vec(&LogHeader {
            next_seq: ring.next_seq,
            epoch: ring.epoch,
        })
        .map_err(|e| QueueError::Io(e.to_string()))?;
        out.extend_from_slice(&header);
        out.push(b'\n');
        for (seq, b) in &ring.frames {
            let b64 = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, b);
            let line = crate::json_to_vec(&LogFrame { seq: *seq, b64 })
                .map_err(|e| QueueError::Io(e.to_string()))?;
            out.extend_from_slice(&line);
            out.push(b'\n');
        }
        let tmp = path.with_extension("jsonl.tmp");
        {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(&out)?;
            f.flush()?;
        }
        fs::rename(&tmp, &path)?;
        let _ = peer;
        Ok(())
    }
}

fn ring_from_stored(stored: StoredPeer) -> Result<PeerRing, QueueError> {
    let mut ring = PeerRing {
        next_seq: stored.next_seq.max(1),
        epoch: fresh_epoch(),
        frames: VecDeque::new(),
        disk_len: 0,
    };
    for (seq, b64) in stored.frames {
        let bytes =
            base64::Engine::decode(&base64::engine::general_purpose::STANDARD, b64.as_bytes())
                .map_err(|e| QueueError::Corrupt(format!("seq {seq}: {e}")))?;
        ring.frames.push_back((seq, bytes));
    }
    if let Some(&(seq, _)) = ring.frames.back() {
        ring.next_seq = ring.next_seq.max(seq.saturating_add(1));
    }
    Ok(ring)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::Identity;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn key(seed: u8) -> KeyId {
        Identity::from_seed(&[seed; 32]).key()
    }

    fn tmp() -> PathBuf {
        // Ticket 985: pid+clock alone collide under parallel nextest; add a process-wide counter.
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let mut p = std::env::temp_dir();
        p.push(format!(
            "seq-peer-outbox-{}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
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

    /// RoomSync AckHead: the head stays durable until explicitly acked (pop), never wiped by a peek/send attempt.
    #[test]
    fn peek_leaves_frames_until_pop_ack() {
        let mut q = OutboundQueue::memory(4);
        let a = key(7);
        q.push(a, b"f1".to_vec()).unwrap();
        q.push(a, b"f2".to_vec()).unwrap();
        assert_eq!(q.peek(&a), Some(b"f1".as_slice()));
        assert_eq!(q.len(&a), 2, "peek must not remove anything");
        assert_eq!(q.pop_front(&a), Some(b"f1".to_vec()));
        assert_eq!(q.peek(&a), Some(b"f2".as_slice()));
        assert_eq!(q.len(&a), 1);
    }

    /// A corrupt peer file is quarantined; open still succeeds and other peers load.
    #[test]
    fn corrupt_peer_file_is_quarantined_not_fatal() {
        let dir = tmp();
        fs::create_dir_all(&dir).unwrap();
        let good = key(8);
        let bad_hex = "aa".repeat(32);
        {
            let mut q = OutboundQueue::open(&dir, 8).unwrap();
            q.push(good, b"ok".to_vec()).unwrap();
        }
        fs::write(dir.join(format!("{bad_hex}.json")), b"{not json").unwrap();
        let q = OutboundQueue::open(&dir, 8).unwrap();
        assert_eq!(q.len(&good), 1);
        assert!(q.peers_with_frames().contains(&good));
        let quarantined: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains("corrupt") || n.ends_with(".bad"))
            .collect();
        assert!(
            !quarantined.is_empty(),
            "corrupt file must be renamed aside, got {:?}",
            fs::read_dir(&dir)
                .unwrap()
                .filter_map(|e| e.ok())
                .map(|e| e.file_name())
                .collect::<Vec<_>>()
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn has_frames_reports_any_pending_peer() {
        let mut q = OutboundQueue::memory(4);
        assert!(!q.has_frames());
        let a = key(9);
        q.push(a, b"x".to_vec()).unwrap();
        assert!(q.has_frames());
        q.pop_front(&a);
        assert!(!q.has_frames());
    }

    /// RoomSync G3 AckHead: ack_head pops ONLY when the receiver-confirmed seq matches the current head.
    #[test]
    fn ack_head_pops_only_matching_seq_and_persists() {
        let dir = tmp();
        let peer = key(10);
        let mut q = OutboundQueue::open(&dir, 8).unwrap();
        let s1 = q.push(peer, b"m1".to_vec()).unwrap();
        let s2 = q.push(peer, b"m2".to_vec()).unwrap();
        assert_eq!(q.peek_head(&peer), Some((s1, b"m1".as_slice())));
        assert_ne!(q.peer_epoch(&peer), 0);
        // Wrong/future/stale seq must not pop head.
        assert_eq!(q.ack_head(&peer, s2), None);
        assert_eq!(q.ack_head(&peer, 0), None);
        assert_eq!(q.len(&peer), 2);
        // Matching seq pops head and advances to s2.
        assert_eq!(q.ack_head(&peer, s1), Some(b"m1".to_vec()));
        // Duplicate ack for s1 is a no-op.
        assert_eq!(q.ack_head(&peer, s1), None);
        assert_eq!(q.peek_head(&peer), Some((s2, b"m2".as_slice())));
        // Reopen preserves remaining head and epoch.
        let epoch_before = q.peer_epoch(&peer);
        drop(q);
        let q2 = OutboundQueue::open(&dir, 8).unwrap();
        assert_eq!(q2.peer_epoch(&peer), epoch_before);
        assert_eq!(q2.peek_head(&peer), Some((s2, b"m2".as_slice())));
        let _ = fs::remove_dir_all(&dir);
    }
}
