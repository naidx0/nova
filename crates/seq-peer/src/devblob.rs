//! The blob exchange between a person's own linked computers (b5, docs/PEER-BLOB-STORE.md). Rides the `social`
//! channel: [`Social`](crate::social::Social) takes these frames only from a linked computer and sends them only
//! to one, so a stranger, a teammate or a remote can neither read the catalog nor pull a byte.
use crate::blob::{self, BlobPersistence};
use crate::id::KeyId;
use crate::social::{SocialEvent, SocialFrame};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;

/// One `BlobData` carries at most a whole chunk; its base64 stays well inside the social frame ceiling.
const SLICE: u64 = blob::CHUNK as u64;
/// How much an answer to one `BlobWant` may send; the want for the rest goes back on the last slice.
const WINDOW: u64 = 8 * SLICE;
/// A pull that hears nothing for this long asks again, then gives up.
const STALE_MS: i64 = 10_000;
const TRIES: u32 = 5;
/// Pulls at once, machine-wide.
const MAX_FETCH: usize = 8;
const MAX_CATALOG: usize = 512;

/// A blob in a computer's store, as its catalog row travels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevBlob {
    pub hash: String,
    pub name: String,
    pub mime: String,
    pub size: u64,
    /// When that computer's store saved it (unix ms).
    pub made_at: u64,
}

/// One `blobs_mine` row: the catalog entry plus which computer holds it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeviceBlob {
    pub hash: String,
    pub name: String,
    pub size: u64,
    pub device: String,
    /// That computer's key, hex: what `blob_fetch(hash, from_device)` takes.
    pub device_key: String,
    pub made_at: u64,
}

struct DevFetch {
    from: KeyId,
    entry: DevBlob,
    have: u64,
    at: i64,
    tries: u32,
}

/// What a step produced: a frame for a computer, or an event for the app.
pub(crate) enum DevOut {
    To(KeyId, SocialFrame),
    Event(SocialEvent),
}

/// The device-side blob state: the app-injected store, linked computers' catalogs, pulls in flight.
#[derive(Default)]
pub(crate) struct DevBlobs {
    store: Option<Arc<dyn BlobPersistence>>,
    theirs: HashMap<KeyId, Vec<DevBlob>>,
    fetching: HashMap<String, DevFetch>,
}

fn want(hash: &str, offset: u64) -> SocialFrame {
    SocialFrame::BlobWant {
        hash: hash.into(),
        offset,
    }
}

fn failed(hash: &str, why: String) -> SocialEvent {
    SocialEvent::DeviceBlobFailed {
        hash: hash.into(),
        why,
    }
}

fn valid_row(e: &DevBlob) -> bool {
    blob::is_hex64(&e.hash)
        && e.size > 0
        && e.size <= blob::MAX_BLOB
        && e.name == blob::safe_name(&e.name)
        && blob::ALLOWED_MIME.contains(&e.mime.as_str())
}

impl DevBlobs {
    pub fn set_store(&mut self, store: Arc<dyn BlobPersistence>) {
        self.store = Some(store);
    }

    pub fn has_store(&self) -> bool {
        self.store.is_some()
    }

    /// This computer's own store as catalog rows.
    pub fn catalog(&self) -> Vec<DevBlob> {
        let Some(store) = &self.store else {
            return vec![];
        };
        store
            .catalog()
            .unwrap_or_default()
            .into_iter()
            .map(|(m, made_at)| DevBlob {
                hash: m.hash,
                name: m.name,
                mime: m.mime,
                size: m.size,
                made_at,
            })
            .filter(valid_row)
            .collect()
    }

    /// Own rows of `blobs_mine` (the remote half is merged by [`Social`](crate::social::Social)).
    pub fn mine(&self, own_key: &KeyId, own_name: &str) -> Vec<DeviceBlob> {
        self.catalog()
            .into_iter()
            .map(|e| DeviceBlob {
                hash: e.hash,
                name: e.name,
                size: e.size,
                device: own_name.into(),
                device_key: own_key.to_hex(),
                made_at: e.made_at,
            })
            .collect()
    }

    pub fn catalogs(&self) -> &HashMap<KeyId, Vec<DevBlob>> {
        &self.theirs
    }

    /// A linked computer's catalog arrived; whether it changed.
    pub fn on_catalog(&mut self, from: KeyId, entries: Vec<DevBlob>) -> bool {
        let entries: Vec<DevBlob> = entries
            .into_iter()
            .filter(valid_row)
            .take(MAX_CATALOG)
            .collect();
        if self.theirs.get(&from) == Some(&entries) {
            return false;
        }
        self.theirs.insert(from, entries);
        true
    }

    /// The answer to `BlobWant { hash, offset }`: data frames, the last flagged, or `BlobRefused`.
    pub fn serve(&self, hash: &str, offset: u64) -> Vec<SocialFrame> {
        let meta = self
            .store
            .as_ref()
            .and_then(|s| s.metadata(hash).ok().flatten());
        let Some(meta) = meta else {
            return vec![SocialFrame::BlobRefused { hash: hash.into() }];
        };
        let end = offset.saturating_add(WINDOW).min(meta.size);
        let (mut pos, mut frames) = (offset, vec![]);
        while pos < end {
            let i = (pos / SLICE) as u32;
            let start = i as u64 * SLICE;
            let len = SLICE.min(meta.size - start);
            let skip = pos - start;
            let chunk = self
                .store
                .as_ref()
                .and_then(|s| s.read_chunk_frame(hash, i).ok().flatten());
            let data = match chunk {
                Some(c) if skip == 0 => c.data,
                Some(c) => match blob::b64().decode(&c.data) {
                    Ok(raw) if raw.len() as u64 > skip => blob::b64().encode(&raw[skip as usize..]),
                    _ => break,
                },
                None => break,
            };
            frames.push(SocialFrame::BlobData {
                hash: hash.into(),
                offset: pos,
                data,
                last: false,
            });
            pos += len - skip;
        }
        match frames.last_mut() {
            Some(SocialFrame::BlobData { last, .. }) => *last = true,
            _ => frames.push(SocialFrame::BlobData {
                hash: hash.into(),
                offset,
                data: String::new(),
                last: true,
            }),
        }
        frames
    }

    /// `fetch_blob` past the device gate: the pull starts, or an in-flight one is asked again.
    pub fn fetch(
        &mut self,
        from: KeyId,
        hash: &str,
        dev_name: &str,
        now: i64,
    ) -> Result<Vec<DevOut>, String> {
        let Some(entry) = self
            .theirs
            .get(&from)
            .and_then(|c| c.iter().find(|e| e.hash == hash).cloned())
        else {
            return Err(format!(
                "{dev_name} has not listed that blob. Refresh the device's blobs, then fetch again."
            ));
        };
        if let Some(f) = self.fetching.get_mut(hash) {
            if f.from != from {
                return Err("That blob is already coming from another device. Wait for it, or fetch after it lands.".into());
            }
            f.tries = 0;
            f.at = now;
            return Ok(vec![DevOut::To(from, want(hash, f.have))]);
        }
        let Some(store) = &self.store else {
            return Err("This computer keeps no blob store. Fetch on a computer that does.".into());
        };
        if store.contains(hash).unwrap_or(false) {
            return Ok(vec![DevOut::Event(SocialEvent::DeviceBlobReady {
                hash: hash.into(),
                from,
            })]);
        }
        let mut have = store
            .partial(hash)
            .map_err(|e| format!("The kept partial could not be read: {e}. Fetch again."))?
            .len() as u64;
        if have >= entry.size {
            if have > entry.size {
                store.drop_partial(hash).map_err(|e| {
                    format!("The kept partial could not be dropped: {e}. Fetch again.")
                })?;
                have = 0;
            } else {
                let ev = self.finish(hash, from, dev_name);
                return Ok(vec![DevOut::Event(ev)]);
            }
        }
        if self.fetching.len() >= MAX_FETCH {
            return Err(format!(
                "Already pulling {MAX_FETCH} blobs. Wait for one, then fetch again."
            ));
        }
        self.fetching.insert(
            hash.into(),
            DevFetch {
                from,
                entry,
                have,
                at: now,
                tries: 0,
            },
        );
        Ok(vec![DevOut::To(from, want(hash, have))])
    }

    /// One `BlobData` slice: append the prefix it adds, publish at full size, re-ask on `last`.
    #[allow(clippy::too_many_arguments)]
    pub fn on_data(
        &mut self,
        from: KeyId,
        hash: &str,
        offset: u64,
        data: &str,
        last: bool,
        dev_name: &str,
        now: i64,
    ) -> Vec<DevOut> {
        let Some(f) = self.fetching.get_mut(hash) else {
            return vec![];
        };
        if f.from != from {
            return vec![];
        }
        let Ok(raw) = blob::b64().decode(data) else {
            return vec![];
        };
        if raw.len() as u64 > SLICE {
            return vec![];
        }
        if offset > f.have {
            let have = f.have;
            f.at = now;
            return vec![DevOut::To(from, want(hash, have))];
        }
        if offset + raw.len() as u64 > f.have {
            let end = (offset + raw.len() as u64).min(f.entry.size);
            let tail = raw[(f.have - offset) as usize..(end - offset) as usize].to_vec();
            match self
                .store
                .as_ref()
                .map(|s| s.put_partial(hash, f.have, &tail))
            {
                Some(Ok(())) => {
                    f.have = end;
                    f.at = now;
                }
                Some(Err(e)) => {
                    let name = f.entry.name.clone();
                    self.fetching.remove(hash);
                    return vec![DevOut::Event(failed(
                        hash,
                        format!("{name}'s partial could not be kept: {e}. Fetch it again."),
                    ))];
                }
                None => {
                    self.fetching.remove(hash);
                    return vec![];
                }
            }
        }
        let (have, size) = self
            .fetching
            .get(hash)
            .map(|f| (f.have, f.entry.size))
            .unwrap_or_default();
        if have == size {
            return vec![DevOut::Event(self.finish(hash, from, dev_name))];
        }
        if last {
            return vec![DevOut::To(from, want(hash, have))];
        }
        vec![]
    }

    pub fn on_refused(&mut self, from: KeyId, hash: &str, dev_name: &str) -> Vec<DevOut> {
        let Some(f) = self.fetching.get(hash) else {
            return vec![];
        };
        if f.from != from {
            return vec![];
        }
        let name = f.entry.name.clone();
        self.fetching.remove(hash);
        vec![DevOut::Event(failed(
            hash,
            format!("{dev_name} no longer has {name}. Check it there, then fetch again."),
        ))]
    }

    /// Re-ask pulls that went quiet; give up after [`TRIES`] (the partial stays for the next try).
    pub fn retry(&mut self, now: i64) -> Vec<DevOut> {
        let stale: Vec<String> = self
            .fetching
            .iter()
            .filter(|(_, f)| now - f.at >= STALE_MS)
            .map(|(h, _)| h.clone())
            .collect();
        let mut outs = vec![];
        for hash in stale {
            let Some(f) = self.fetching.get_mut(&hash) else {
                continue;
            };
            f.tries += 1;
            f.at = now;
            if f.tries <= TRIES {
                outs.push(DevOut::To(f.from, want(&hash, f.have)));
                continue;
            }
            let name = f.entry.name.clone();
            self.fetching.remove(&hash);
            outs.push(DevOut::Event(failed(
                &hash,
                format!("The pull of {name} stalled. Fetch it again."),
            )));
        }
        outs
    }

    /// The computer unlinked: its catalog goes, its pulls stop.
    pub fn forget(&mut self, key: &KeyId) {
        self.theirs.remove(key);
        self.fetching.retain(|_, f| f.from != *key);
    }

    /// The partial is all there: check it whole, publish it into the store, else refuse and delete it.
    fn finish(&mut self, hash: &str, from: KeyId, dev_name: &str) -> SocialEvent {
        let entry = self.fetching.remove(hash).map(|f| f.entry).or_else(|| {
            self.theirs
                .get(&from)
                .and_then(|c| c.iter().find(|e| e.hash == hash).cloned())
        });
        let (Some(store), Some(entry)) = (self.store.clone(), entry) else {
            return failed(hash, "The pull's record is gone. Fetch it again.".into());
        };
        let done = match store.partial(hash) {
            Ok(b) if b.len() as u64 == entry.size => b,
            _ => {
                let _ = store.drop_partial(hash);
                return failed(
                    hash,
                    format!(
                        "{}'s partial did not check out and was deleted. Fetch it again.",
                        entry.name
                    ),
                );
            }
        };
        if blob::file_hash(&done) != hash {
            let _ = store.drop_partial(hash);
            return failed(
                hash,
                format!(
                    "{} from {dev_name} did not match its hash; the partial copy was deleted. Fetch it again.",
                    entry.name
                ),
            );
        }
        let meta = match blob::metadata(&entry.name, &entry.mime, &done, dev_name, None) {
            Ok(m) => m,
            Err(_) => {
                return failed(
                    hash,
                    format!("{} could not be published. Fetch it again.", entry.name),
                )
            }
        };
        match store.put_reader(meta, &mut Cursor::new(done)) {
            Ok(()) => {
                let _ = store.drop_partial(hash);
                SocialEvent::DeviceBlobReady {
                    hash: hash.into(),
                    from,
                }
            }
            Err(e) => failed(
                hash,
                format!(
                    "{} could not be kept: {e}. Make room, then fetch it again.",
                    entry.name
                ),
            ),
        }
    }
}
