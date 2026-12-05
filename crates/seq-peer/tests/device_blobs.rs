//! My builds across my own devices (b5, docs/PEER-BLOB-STORE.md): linked computers share the catalog of their
//! device blob store and pull what they lack by byte range, resuming a partial. Two machines on the in-memory
//! hub; a tap on one transport counts the bytes a serve really moves.
use seq_peer::blob::{self, BlobChunk, BlobMeta, BlobPersistence};
use seq_peer::id::{Identity, KeyId};
use seq_peer::social::{DeviceKind, DeviceLink, Friend, Profile, Social, SocialEvent, SocialFrame};
use seq_peer::transport::{LinkStatus, MemHub, Received, Route, Transport, TransportError};
use sequence_core::sync::Mutex;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::Arc;

const T0: i64 = 1_792_600_000_000;

fn id(n: u8) -> Identity {
    let mut seed = [0u8; 32];
    seed[0] = n;
    Identity::from_seed(&seed)
}

type Entry = (BlobMeta, Vec<u8>, u64);

#[derive(Default)]
struct Store {
    entries: Mutex<HashMap<String, Entry>>,
    parts: Mutex<HashMap<String, Vec<u8>>>,
}

impl Store {
    fn put(&self, name: &str, bytes: &[u8], made_at: u64) -> BlobMeta {
        let meta = blob::metadata(name, "text/plain", bytes, "maker", None).unwrap();
        self.entries
            .lock()
            .unwrap()
            .insert(meta.hash.clone(), (meta.clone(), bytes.to_vec(), made_at));
        meta
    }

    fn corrupt(&self, hash: &str) {
        self.entries.lock().unwrap().get_mut(hash).unwrap().1[0] ^= 0xFF;
    }
}

impl BlobPersistence for Store {
    fn contains(&self, hash: &str) -> Result<bool, String> {
        Ok(self.entries.lock().unwrap().contains_key(hash))
    }

    fn metadata(&self, hash: &str) -> Result<Option<BlobMeta>, String> {
        Ok(self
            .entries
            .lock()
            .unwrap()
            .get(hash)
            .map(|(m, _, _)| m.clone()))
    }

    fn put_reader(&self, meta: BlobMeta, reader: &mut dyn Read) -> Result<(), String> {
        let mut bytes = vec![];
        reader.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        if blob::file_hash(&bytes) != meta.hash {
            return Err("the bytes do not match the meta's hash".into());
        }
        self.entries
            .lock()
            .unwrap()
            .insert(meta.hash.clone(), (meta, bytes, 99));
        Ok(())
    }

    fn read_chunk_frame(&self, hash: &str, index: u32) -> Result<Option<BlobChunk>, String> {
        let e = self.entries.lock().unwrap();
        let Some((meta, bytes, _)) = e.get(hash) else {
            return Ok(None);
        };
        if index as usize >= meta.chunks.len() {
            return Ok(None);
        }
        let at = index as usize * blob::CHUNK;
        let end = (at + blob::CHUNK).min(bytes.len());
        Ok(Some(BlobChunk {
            hash: hash.to_string(),
            index,
            data: base64::Engine::encode(
                &base64::engine::general_purpose::STANDARD,
                &bytes[at..end],
            ),
        }))
    }

    fn copy_to_writer(&self, hash: &str, w: &mut dyn Write) -> Result<Option<BlobMeta>, String> {
        let e = self.entries.lock().unwrap();
        let Some((meta, bytes, _)) = e.get(hash) else {
            return Ok(None);
        };
        w.write_all(bytes).map_err(|e| e.to_string())?;
        Ok(Some(meta.clone()))
    }

    fn catalog(&self) -> Result<Vec<(BlobMeta, u64)>, String> {
        Ok(self
            .entries
            .lock()
            .unwrap()
            .values()
            .map(|(m, _, at)| (m.clone(), *at))
            .collect())
    }

    fn partial(&self, hash: &str) -> Result<Vec<u8>, String> {
        Ok(self
            .parts
            .lock()
            .unwrap()
            .get(hash)
            .cloned()
            .unwrap_or_default())
    }

    fn put_partial(&self, hash: &str, offset: u64, bytes: &[u8]) -> Result<(), String> {
        let mut parts = self.parts.lock().unwrap();
        let p = parts.entry(hash.to_string()).or_default();
        if (offset as usize) < p.len() {
            p.truncate(offset as usize);
        }
        p.extend_from_slice(bytes);
        Ok(())
    }

    fn drop_partial(&self, hash: &str) -> Result<(), String> {
        self.parts.lock().unwrap().remove(hash);
        Ok(())
    }
}

struct Machine {
    s: Social,
    t: Box<dyn Transport>,
    id: Identity,
    store: Arc<Store>,
}

impl Machine {
    fn key(&self) -> KeyId {
        self.id.key()
    }
}

fn machine(hub: &MemHub, n: u8, name: &str) -> Machine {
    let i = id(n);
    let store = Arc::new(Store::default());
    let mut s = Social::new(i.clone(), Profile::new(name, T0), None).unwrap();
    s.set_blob_store(store.clone());
    Machine {
        s,
        t: Box::new(hub.connect(i.key())),
        id: i,
        store,
    }
}

fn link(a: &mut Machine, a_calls_b: &str, b: &mut Machine, b_calls_a: &str) {
    let (ak, bk) = (a.key(), b.key());
    a.s.link_device(DeviceLink {
        key: bk,
        name: a_calls_b.into(),
        since: T0,
        host: true,
        kind: DeviceKind::Computer,
        expires_at: None,
    });
    b.s.link_device(DeviceLink {
        key: ak,
        name: b_calls_a.into(),
        since: T0,
        host: true,
        kind: DeviceKind::Computer,
        expires_at: None,
    });
}

/// Pump every machine until nothing is left in flight and nothing new happened, returning each machine's events.
fn settle(hub: &MemHub, ms: &mut [&mut Machine], mut now: i64) -> Vec<Vec<SocialEvent>> {
    let mut all: Vec<Vec<SocialEvent>> = ms.iter().map(|_| vec![]).collect();
    for _ in 0..80 {
        now += 5;
        for m in ms.iter_mut() {
            m.s.pump(&mut *m.t, now);
        }
        let mut quiet = ms.iter().all(|m| hub.queued(&m.key()) == 0);
        for (i, m) in ms.iter_mut().enumerate() {
            let evs = m.s.take_events();
            quiet &= evs.is_empty();
            all[i].extend(evs);
        }
        if quiet {
            return all;
        }
    }
    panic!("did not settle");
}

fn blob_frames(m: &mut Machine) -> Vec<SocialFrame> {
    let mut v = vec![];
    while let Some(r) = m.t.try_recv() {
        if let Received::Frame { bytes, .. } = r {
            if let Ok(
                f @ (SocialFrame::Blobs { .. }
                | SocialFrame::BlobWant { .. }
                | SocialFrame::BlobData { .. }
                | SocialFrame::BlobRefused { .. }),
            ) = serde_json::from_slice(&bytes)
            {
                v.push(f);
            }
        }
    }
    v
}

/// Counts and may cut the `BlobData` a serve sends, by decoded byte.
#[derive(Default)]
struct Tally {
    moved: Mutex<Vec<u64>>,
    allowed: Mutex<usize>,
}

struct Tap {
    inner: Box<dyn Transport>,
    tally: Arc<Tally>,
}

impl Transport for Tap {
    fn send(&mut self, to: &Route, bytes: Vec<u8>) -> Result<(), TransportError> {
        if let Ok(SocialFrame::BlobData { data, .. }) =
            serde_json::from_slice::<SocialFrame>(&bytes)
        {
            let n = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, &data)
                .map(|b| b.len())
                .unwrap_or(0);
            let mut allowed = self.tally.allowed.lock().unwrap();
            if n > *allowed {
                return Ok(());
            }
            *allowed -= n;
            self.tally.moved.lock().unwrap().push(n as u64);
        }
        self.inner.send(to, bytes)
    }

    fn try_recv(&mut self) -> Option<Received> {
        self.inner.try_recv()
    }

    fn status(&self) -> LinkStatus {
        self.inner.status()
    }

    fn local(&self) -> KeyId {
        self.inner.local()
    }
}

fn pattern(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 31 + 7) as u8).collect()
}

#[test]
fn a_fetched_blob_matches_its_hash() {
    let hub = MemHub::new(4096);
    let (mut a, mut b) = (machine(&hub, 1, "Home"), machine(&hub, 2, "Studio"));
    link(&mut a, "Studio", &mut b, "Home");
    settle(&hub, &mut [&mut a, &mut b], T0 + 1);
    let bytes = pattern(40_000);
    let meta = b.store.put("notes.txt", &bytes, 7);
    b.s.announce_blobs();
    settle(&hub, &mut [&mut a, &mut b], T0 + 2);

    a.s.fetch_blob(&b.key(), &meta.hash, T0 + 3).unwrap();
    let evs = settle(&hub, &mut [&mut a, &mut b], T0 + 4);

    assert!(a.store.contains(&meta.hash).unwrap());
    let mut out = vec![];
    a.store.copy_to_writer(&meta.hash, &mut out).unwrap();
    assert_eq!(out, bytes);
    assert!(evs[0]
        .iter()
        .any(|e| matches!(e, SocialEvent::DeviceBlobReady { hash, .. } if *hash == meta.hash)));
}

#[test]
fn a_corrupted_blob_is_refused_and_leaves_nothing() {
    let hub = MemHub::new(4096);
    let (mut a, mut b) = (machine(&hub, 1, "Home"), machine(&hub, 2, "Studio"));
    link(&mut a, "Studio", &mut b, "Home");
    settle(&hub, &mut [&mut a, &mut b], T0 + 1);
    let meta = b.store.put("build.log", &pattern(90_000), 7);
    b.s.announce_blobs();
    settle(&hub, &mut [&mut a, &mut b], T0 + 2);
    b.store.corrupt(&meta.hash);

    a.s.fetch_blob(&b.key(), &meta.hash, T0 + 3).unwrap();
    let evs = settle(&hub, &mut [&mut a, &mut b], T0 + 4);

    let why = evs[0]
        .iter()
        .find_map(|e| match e {
            SocialEvent::DeviceBlobFailed { hash, why } if *hash == meta.hash => Some(why.clone()),
            _ => None,
        })
        .expect("a refusal event");
    sequence_core::refusal::check(&why).unwrap_or_else(|w| panic!("{why:?} fails the shape: {w}"));
    assert!(!a.store.contains(&meta.hash).unwrap());
    assert!(a.store.partial(&meta.hash).unwrap().is_empty());
}

#[test]
fn an_interrupted_transfer_resumes_from_the_offset() {
    let hub = MemHub::new(4096);
    let (mut a, mut b) = (machine(&hub, 1, "Home"), machine(&hub, 2, "Studio"));
    let tally = Arc::new(Tally {
        moved: Mutex::new(vec![]),
        allowed: Mutex::new(usize::MAX),
    });
    b.t = Box::new(Tap {
        inner: b.t,
        tally: tally.clone(),
    });
    link(&mut a, "Studio", &mut b, "Home");
    settle(&hub, &mut [&mut a, &mut b], T0 + 1);
    let bytes = pattern(2 * blob::CHUNK);
    let meta = b.store.put("build.log", &bytes, 7);
    b.s.announce_blobs();
    settle(&hub, &mut [&mut a, &mut b], T0 + 2);

    *tally.allowed.lock().unwrap() = blob::CHUNK; // the stream dies at half
    a.s.fetch_blob(&b.key(), &meta.hash, T0 + 3).unwrap();
    settle(&hub, &mut [&mut a, &mut b], T0 + 4);
    assert_eq!(
        a.store.partial(&meta.hash).unwrap().len() as u64,
        blob::CHUNK as u64
    );
    assert!(!a.store.contains(&meta.hash).unwrap());

    tally.moved.lock().unwrap().clear();
    *tally.allowed.lock().unwrap() = usize::MAX;
    a.s.fetch_blob(&b.key(), &meta.hash, T0 + 5).unwrap();
    settle(&hub, &mut [&mut a, &mut b], T0 + 6);

    let moved: u64 = tally.moved.lock().unwrap().iter().sum();
    assert_eq!(moved, bytes.len() as u64 - blob::CHUNK as u64);
    let mut out = vec![];
    a.store.copy_to_writer(&meta.hash, &mut out).unwrap();
    assert_eq!(out, bytes);

    // A partial kept from before resumes at its own byte offset, mid-chunk.
    let bytes2 = pattern(140_000);
    let meta2 = b.store.put("other.txt", &bytes2, 9);
    a.store
        .put_partial(&meta2.hash, 0, &bytes2[..70_000])
        .unwrap();
    b.s.announce_blobs();
    settle(&hub, &mut [&mut a, &mut b], T0 + 7);
    tally.moved.lock().unwrap().clear();
    a.s.fetch_blob(&b.key(), &meta2.hash, T0 + 8).unwrap();
    settle(&hub, &mut [&mut a, &mut b], T0 + 9);
    assert_eq!(tally.moved.lock().unwrap().iter().sum::<u64>(), 70_000);
    let mut out2 = vec![];
    a.store.copy_to_writer(&meta2.hash, &mut out2).unwrap();
    assert_eq!(out2, bytes2);
}

#[test]
fn an_unlinked_device_cannot_fetch() {
    let hub = MemHub::new(4096);
    let (mut a, mut b, mut s) = (
        machine(&hub, 1, "Home"),
        machine(&hub, 2, "Studio"),
        machine(&hub, 3, "Stranger"),
    );
    link(&mut a, "Studio", &mut b, "Home");
    settle(&hub, &mut [&mut a, &mut b, &mut s], T0 + 1);
    let meta = b.store.put("build.log", &pattern(4_000), 7);
    b.s.announce_blobs();
    settle(&hub, &mut [&mut a, &mut b, &mut s], T0 + 2);

    // A stranger is refused before anything moves, in the two-part shape.
    let e = a.s.fetch_blob(&s.key(), &meta.hash, T0 + 2).unwrap_err();
    sequence_core::refusal::check(&e).unwrap_or_else(|w| panic!("{e:?} fails the shape: {w}"));

    // A raw want from the stranger is dropped; nothing is served back to it.
    s.t.send(
        &Route::Peer(a.key()),
        serde_json::to_vec(&SocialFrame::BlobWant {
            hash: meta.hash.clone(),
            offset: 0,
        })
        .unwrap(),
    )
    .unwrap();
    let evs = settle(&hub, &mut [&mut a, &mut b], T0 + 3);
    assert!(evs[0]
        .iter()
        .any(|e| matches!(e, SocialEvent::Dropped { from, .. } if *from == s.key())));
    assert!(blob_frames(&mut s).is_empty());

    // A friend that is not a linked computer is refused the same way.
    a.s.add_friend(Friend {
        key: s.key(),
        person_id: "stranger".into(),
        name: "Stranger".into(),
        since: T0,
        addr: None,
    });
    let e = a.s.fetch_blob(&s.key(), &meta.hash, T0 + 4).unwrap_err();
    sequence_core::refusal::check(&e).unwrap_or_else(|w| panic!("{e:?} fails the shape: {w}"));
    s.t.send(
        &Route::Peer(a.key()),
        serde_json::to_vec(&SocialFrame::BlobWant {
            hash: meta.hash.clone(),
            offset: 0,
        })
        .unwrap(),
    )
    .unwrap();
    settle(&hub, &mut [&mut a, &mut b], T0 + 5);
    assert!(blob_frames(&mut s).is_empty());
}

#[test]
fn blobs_mine_lists_across_two_devices() {
    let hub = MemHub::new(4096);
    let (mut a, mut b) = (machine(&hub, 1, "Home"), machine(&hub, 2, "Studio"));
    link(&mut a, "Studio", &mut b, "Home");
    settle(&hub, &mut [&mut a, &mut b], T0 + 1);
    let ma = a.store.put("home.txt", &pattern(100), 11);
    let mb = b.store.put("studio.txt", &pattern(200), 22);
    a.s.announce_blobs();
    b.s.announce_blobs();
    settle(&hub, &mut [&mut a, &mut b], T0 + 2);

    let mine = a.s.blobs_mine("Home");
    assert!(
        mine.iter().any(|r| r.hash == ma.hash
            && r.name == "home.txt"
            && r.size == 100
            && r.device == "Home"
            && r.made_at == 11),
        "{mine:?}"
    );
    assert!(
        mine.iter().any(|r| r.hash == mb.hash
            && r.name == "studio.txt"
            && r.size == 200
            && r.device == "Studio"
            && r.made_at == 22),
        "{mine:?}"
    );
    assert_eq!(mine.len(), 2);

    let theirs = b.s.blobs_mine("Studio");
    assert!(theirs
        .iter()
        .any(|r| r.hash == ma.hash && r.device == "Home" && r.device_key == a.key().to_hex()));
}
