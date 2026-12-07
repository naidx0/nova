//! Files through the chat: a member adds a screenshot, the host pulls and checks it, another member fetches it.
use crate::common::World;
use seq_peer::blob::{self, CHUNK};
use seq_peer::member::MemberEvent;
use seq_peer::transport::Faults;
use seq_peer::wire::{Frame, Payload, Refusal, SignedEnvelope};
use seq_peer::{HostEvent, Policy, ReceiptState};

fn png(n: usize) -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
    v.extend((0..n).map(|i| (i * 31 % 253) as u8));
    v
}

/// What the app keeps between runs: metas and whole files on disk, chunks framed again on the way out.
type Kept = (blob::BlobMeta, Vec<u8>, Vec<blob::BlobChunk>);
#[derive(Default)]
struct Keep(sequence_core::sync::Mutex<std::collections::HashMap<String, Kept>>);
impl blob::BlobPersistence for Keep {
    fn contains(&self, hash: &str) -> Result<bool, String> {
        Ok(self.0.lock().unwrap().contains_key(hash))
    }
    fn metadata(&self, hash: &str) -> Result<Option<blob::BlobMeta>, String> {
        Ok(self.0.lock().unwrap().get(hash).map(|e| e.0.clone()))
    }
    fn put_reader(
        &self,
        meta: blob::BlobMeta,
        reader: &mut dyn std::io::Read,
    ) -> Result<(), String> {
        let mut bytes = vec![];
        reader.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        let (_, chunks) = blob::chunk(
            &meta.name,
            &meta.mime,
            &bytes,
            &meta.from,
            meta.preview.clone(),
        )
        .map_err(|e| e.detail())?;
        self.0
            .lock()
            .unwrap()
            .insert(meta.hash.clone(), (meta, bytes, chunks));
        Ok(())
    }
    fn read_chunk_frame(&self, hash: &str, index: u32) -> Result<Option<blob::BlobChunk>, String> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .get(hash)
            .and_then(|e| e.2.get(index as usize).cloned()))
    }
    fn copy_to_writer(
        &self,
        hash: &str,
        writer: &mut dyn std::io::Write,
    ) -> Result<Option<blob::BlobMeta>, String> {
        let g = self.0.lock().unwrap();
        let Some((meta, bytes, _)) = g.get(hash) else {
            return Ok(None);
        };
        writer.write_all(bytes).map_err(|e| e.to_string())?;
        Ok(Some(meta.clone()))
    }
}

#[test]
fn a_screenshot_goes_from_one_member_through_the_host_to_another() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    w.peers[bo].s.take_events();
    let shot = png(5 * CHUNK + 123);
    let thumb = blob::preview("image/png", &shot[..2000]).unwrap();
    let seq = w.peers[ana]
        .s
        .share(
            "Screen Shot 1.png",
            "image/png",
            &shot,
            Some(thumb.clone()),
            w.now,
        )
        .unwrap();
    w.run_for(5_000, 50);
    assert_eq!(w.peers[ana].s.receipt(seq), Some(&ReceiptState::Stored));
    let hash = blob::file_hash(&shot);
    let ev = w.host.take_events();
    assert!(ev.iter().any(|e| matches!(e, HostEvent::BlobReady { hash: h, from, .. } if *h == hash && from == "ana")), "{ev:?}");
    assert_eq!(w.host.blob(&hash).unwrap().1, &shot[..]);
    // Bo sees the announcement with its preview first, then fetches on demand.
    let bev = w.peers[bo].s.take_events();
    let meta = bev
        .iter()
        .find_map(|e| match e {
            MemberEvent::Artifact { meta, .. } => Some(meta.clone()),
            _ => None,
        })
        .expect("announced");
    assert_eq!(
        (meta.name.as_str(), meta.from.as_str()),
        ("Screen Shot 1.png", "ana")
    );
    assert_eq!(meta.preview, Some(thumb));
    assert!(w.peers[bo].s.file(&hash).is_none());
    w.peers[bo].s.fetch(&hash, w.now).unwrap();
    w.run_for(5_000, 50);
    assert_eq!(w.peers[bo].s.file(&hash).unwrap(), &shot[..]);
    assert!(w.peers[bo]
        .s
        .take_events()
        .contains(&MemberEvent::BlobReady { hash }));
}

#[test]
fn files_cross_a_lossy_link_whole() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    w.hub.set_faults(Faults {
        drop_pct: 15,
        dup_pct: 5,
        reorder_pct: 10,
        seed: 7,
    });
    let data = png(3 * CHUNK + 1);
    w.peers[ana]
        .s
        .share("log.png", "image/png", &data, None, w.now)
        .unwrap();
    w.run_for(20_000, 50);
    let hash = blob::file_hash(&data);
    assert!(w.host.blob(&hash).is_some(), "the host has it");
    w.peers[bo].s.fetch(&hash, w.now).unwrap();
    w.run_for(20_000, 50);
    assert_eq!(w.peers[bo].s.file(&hash), Some(&data[..]));
}

#[test]
fn the_owners_own_file_is_served_to_members() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let data = b"cargo test output\nall green\n".to_vec();
    w.host
        .share("test-output.txt", "text/plain", &data, None, w.now)
        .unwrap();
    w.settle();
    let hash = blob::file_hash(&data);
    w.peers[ana].s.fetch(&hash, w.now).unwrap();
    w.run_for(2_000, 50);
    assert_eq!(w.peers[ana].s.file(&hash), Some(&data[..]));
}

#[test]
fn a_file_fetch_gives_up_when_the_host_no_longer_has_the_blob() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let data = b"host lost this file".to_vec();
    w.host
        .share("lost.txt", "text/plain", &data, None, w.now)
        .unwrap();
    w.settle();
    let hash = blob::file_hash(&data);
    w.peers[ana].s.fetch(&hash, w.now).unwrap();

    // The host is unavailable after a restart. The member still has the announcement,
    // but repeated wants receive no chunks.
    for retry in 1..=5 {
        w.now += seq_peer::host::WANT_RETRY_MS;
        w.peers[ana].s.tick(w.now);
        if retry < 5 {
            assert!(!w.peers[ana]
                .s
                .take_events()
                .iter()
                .any(|e| matches!(e, MemberEvent::BlobFailed { .. })));
        }
    }
    assert!(w.peers[ana].s.take_events().iter().any(|e| matches!(e, MemberEvent::BlobFailed { hash: h, detail } if h == &hash && detail.contains("five requests"))));
}

#[test]
fn caps_and_lies_are_refused_before_any_bytes_move() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    assert!(w.peers[ana]
        .s
        .share("page.html", "text/html", b"<script>", None, w.now)
        .is_err());
    assert!(w.peers[ana]
        .s
        .share(
            "big.png",
            "image/png",
            &vec![0u8; blob::MAX_BLOB as usize + 1],
            None,
            w.now
        )
        .is_err());
    // A meta that claims to be from someone else, sent raw.
    let (mut meta, _) = blob::chunk("x.png", "image/png", &png(10), "ana", None).unwrap();
    meta.from = "alex".into();
    let id = seq_peer::Identity::from_seed(&[2; 32]);
    let p = Payload {
        chat: crate::common::CHAT.into(),
        seq: 1,
        sent_at: w.now,
        frame: Frame::ArtifactMeta { meta },
    };
    w.peers[ana]
        .s
        .raw_control(SignedEnvelope::seal(&id, &p).unwrap().to_bytes());
    // A meta whose chunk list does not match its size.
    let (mut bad, _) = blob::chunk("y.png", "image/png", &png(10), "ana", None).unwrap();
    bad.size = 3 * CHUNK as u64;
    let p = Payload {
        chat: crate::common::CHAT.into(),
        seq: 2,
        sent_at: w.now,
        frame: Frame::ArtifactMeta { meta: bad },
    };
    w.peers[ana]
        .s
        .raw_control(SignedEnvelope::seal(&id, &p).unwrap().to_bytes());
    let head = w.host.head();
    w.settle();
    assert_eq!(w.host.head(), head, "nothing announced");
    let refused: Vec<Refusal> = w.peers[ana]
        .s
        .take_events()
        .into_iter()
        .filter_map(|e| match e {
            MemberEvent::Receipt {
                state: ReceiptState::Refused { refusal },
                ..
            } => Some(refusal),
            _ => None,
        })
        .collect();
    assert_eq!(refused.len(), 2, "{refused:?}");
    assert_eq!(refused[0], Refusal::BadSender);
    assert!(matches!(&refused[1], Refusal::Blob { detail } if detail.contains("chunk list")));
}

#[test]
fn the_hourly_quota_stops_a_flood_and_frees_up_after_an_hour() {
    let mut w = World::new(Policy::default());
    w.host.set_upload_quota(1024 * 1024);
    let ana = w.add(2, "ana", "Ana");
    let mut states = vec![];
    for i in 0..3u8 {
        let mut data = png(400 * 1024);
        data.push(i);
        let seq = w.peers[ana]
            .s
            .share(&format!("f{i}.png"), "image/png", &data, None, w.now)
            .unwrap();
        w.run_for(3_000, 50);
        states.push(w.peers[ana].s.receipt(seq).cloned());
    }
    assert_eq!(states[0], Some(ReceiptState::Stored));
    assert_eq!(states[1], Some(ReceiptState::Stored));
    assert!(
        matches!(&states[2], Some(ReceiptState::Refused { refusal: Refusal::Blob { detail } }) if detail.contains("quota")),
        "{states:?}"
    );
    w.now += 3_600_000;
    let mut data = png(400 * 1024);
    data.push(9);
    let seq = w.peers[ana]
        .s
        .share("later.png", "image/png", &data, None, w.now)
        .unwrap();
    w.run_for(3_000, 50);
    assert_eq!(
        w.peers[ana].s.receipt(seq),
        Some(&ReceiptState::Stored),
        "an hour later there is room again"
    );
}

/// Ana's announcement reaches the host and the host asks for the first chunks, but Ana has not answered yet.
fn start_share(w: &mut World, ana: usize, data: &[u8]) -> String {
    w.peers[ana]
        .s
        .share("big.png", "image/png", data, None, w.now)
        .unwrap();
    let p = &mut w.peers[ana];
    p.s.pump(&mut p.t, &mut p.sink, w.now);
    w.host.pump(&mut w.ht, &mut w.hsink, w.now);
    blob::file_hash(data)
}

#[test]
fn a_sender_that_cancels_its_share_stops_the_hosts_pull_and_frees_both_budgets() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let incoming = blob::InFlightBlobBudget::default();
    w.host.set_in_flight_blob_budget(incoming.clone()).unwrap();
    let outbound = blob::InFlightBlobBudget::new(blob::OUTBOUND_BLOB_BUDGET);
    w.peers[ana]
        .s
        .set_outbound_blob_budget(outbound.clone())
        .unwrap();
    let data = png(8 * CHUNK);
    let hash = start_share(&mut w, ana, &data);
    assert_eq!(outbound.reserved(), data.len() as u64);
    assert_eq!(
        incoming.reserved(),
        data.len() as u64,
        "the host is pulling"
    );
    assert!(w.peers[ana].s.cancel_share(&hash, w.now));
    w.run_for(2_000, 50);
    assert_eq!(outbound.reserved(), 0, "the staged chunks are gone");
    assert_eq!(incoming.reserved(), 0, "the host stopped assembling");
    assert!(w.host.blob(&hash).is_none());
    let ev = w.host.take_events();
    assert!(
        ev.iter().any(|e| matches!(e, HostEvent::BlobFailed { hash: h, detail } if *h == hash && detail.contains("cancelled"))),
        "{ev:?}"
    );
}

#[test]
fn an_expired_pull_tells_the_sender_who_drops_its_staged_chunks() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let outbound = blob::InFlightBlobBudget::new(blob::OUTBOUND_BLOB_BUDGET);
    w.peers[ana]
        .s
        .set_outbound_blob_budget(outbound.clone())
        .unwrap();
    let data = png(8 * CHUNK);
    let hash = start_share(&mut w, ana, &data);
    // Ana's machine does not answer the want before the absolute expiry.
    w.now += blob::MAX_IN_FLIGHT_TRANSFER_MS;
    w.host.tick(w.now);
    w.settle();
    assert_eq!(outbound.reserved(), 0, "the host's cancel reached Ana");
    let ev = w.peers[ana].s.take_events();
    assert!(
        ev.iter()
            .any(|e| matches!(e, MemberEvent::BlobFailed { hash: h, .. } if *h == hash)),
        "{ev:?}"
    );
}

#[test]
fn staged_uploads_share_one_machine_wide_outbound_budget() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    // Two chats on one machine (here two sessions) draw on the same outbound budget.
    let outbound = blob::InFlightBlobBudget::new(10 * CHUNK as u64);
    for p in [ana, bo] {
        w.peers[p]
            .s
            .set_outbound_blob_budget(outbound.clone())
            .unwrap();
    }
    let first = png(8 * CHUNK);
    let second = png(4 * CHUNK);
    w.peers[ana]
        .s
        .share("first.png", "image/png", &first, None, w.now)
        .unwrap();
    let refused = w.peers[bo]
        .s
        .share("second.png", "image/png", &second, None, w.now);
    assert!(
        matches!(refused, Err(blob::BlobError::InFlightLimit { .. })),
        "{refused:?}"
    );
    assert!(w.peers[ana].s.cancel_share(&blob::file_hash(&first), w.now));
    w.peers[bo]
        .s
        .share("second.png", "image/png", &second, None, w.now)
        .unwrap();
    assert_eq!(outbound.reserved(), second.len() as u64);
}

#[test]
fn after_a_host_restart_a_members_file_is_pulled_and_checked_again() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    let data = png(3 * CHUNK + 7);
    w.peers[ana]
        .s
        .share("log.png", "image/png", &data, None, w.now)
        .unwrap();
    w.run_for(5_000, 50);
    let hash = blob::file_hash(&data);
    assert!(w.host.blob(&hash).is_some());
    let saved = serde_json::to_string(&w.host.saved()).unwrap();
    let log = serde_json::to_string(&w.host.log_after(0)).unwrap();
    let id = seq_peer::id::Identity::from_seed(&[1; 32]);
    let consent = seq_peer::Consent::acknowledge(&id, crate::common::T0);
    let restored = seq_peer::HostSession::restore(
        id,
        &consent,
        serde_json::from_str(&saved).unwrap(),
        serde_json::from_str(&log).unwrap(),
        w.now,
    )
    .unwrap();
    let k = w.host.key();
    w.hub.disconnect(k);
    w.host = restored;
    w.ht = w.hub.connect(k);
    assert!(
        w.host.blob(&hash).is_none(),
        "the bytes were in memory only"
    );
    w.reconnect(ana);
    w.reconnect(bo);
    w.run_for(5_000, 50);
    assert_eq!(
        w.host.blob(&hash).map(|(_, b)| b.to_vec()),
        Some(data.clone()),
        "the host pulled the file from Ana again and checked its hash"
    );
    w.peers[bo].s.fetch(&hash, w.now).unwrap();
    w.run_for(5_000, 50);
    assert_eq!(w.peers[bo].s.file(&hash), Some(&data[..]));
}

#[test]
fn a_restarted_sender_still_serves_its_file_from_its_store() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let keep = std::sync::Arc::new(Keep::default());
    w.peers[ana].s.set_blob_store(keep.clone());
    let data = png(3 * CHUNK + 7);
    w.peers[ana]
        .s
        .share("log.png", "image/png", &data, None, w.now)
        .unwrap();
    w.run_for(5_000, 50);
    let hash = blob::file_hash(&data);
    assert!(w.host.blob(&hash).is_some());
    // Both machines close and open again: the host remembers the file but must take it again, and the
    // sender's restored session stages nothing — its share was receipted before the restart.
    let saved = serde_json::to_string(&w.host.saved()).unwrap();
    let log = serde_json::to_string(&w.host.log_after(0)).unwrap();
    let hid = seq_peer::Identity::from_seed(&[1; 32]);
    let consent = seq_peer::Consent::acknowledge(&hid, crate::common::T0);
    w.host = seq_peer::HostSession::restore(
        hid,
        &consent,
        serde_json::from_str(&saved).unwrap(),
        serde_json::from_str(&log).unwrap(),
        w.now,
    )
    .unwrap();
    let k = w.host.key();
    w.hub.disconnect(k);
    w.ht = w.hub.connect(k);
    let saved = serde_json::to_string(&w.peers[ana].s.saved()).unwrap();
    let aid = seq_peer::Identity::from_seed(&[2; 32]);
    let mut s =
        seq_peer::MemberSession::restore(aid.clone(), serde_json::from_str(&saved).unwrap())
            .unwrap();
    s.set_consent(seq_peer::Consent::acknowledge(&aid, w.now))
        .unwrap();
    s.set_blob_store(keep);
    w.peers[ana].s = s;
    w.reconnect(ana);
    w.run_for(10_000, 50);
    assert_eq!(
        w.host.blob(&hash).map(|(_, b)| b.to_vec()),
        Some(data),
        "the restarted member served it from its store"
    );
}

#[test]
fn a_signed_chunk_that_lies_about_its_bytes_stops_the_pull() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let data = png(8 * CHUNK);
    let hash = start_share(&mut w, ana, &data);
    // A chunk signed by the sender whose bytes are not the announced ones, sent where the real answer belongs.
    let (_, mut chunks) = blob::chunk("big.png", "image/png", &data, "ana", None).unwrap();
    let mut bad = chunks.remove(0);
    bad.data = chunks[1].data.clone();
    let id = seq_peer::Identity::from_seed(&[2; 32]);
    let p = Payload {
        chat: crate::common::CHAT.into(),
        seq: 0,
        sent_at: w.now,
        frame: Frame::BlobChunk { chunk: bad },
    };
    w.peers[ana]
        .s
        .raw_control(SignedEnvelope::seal(&id, &p).unwrap().to_bytes());
    w.settle();
    let ev = w.host.take_events();
    assert!(
        ev.iter().any(|e| matches!(e, HostEvent::BlobFailed { hash: h, detail } if *h == hash && detail.contains("does not match"))),
        "{ev:?}"
    );
    assert!(
        w.host.blob(&hash).is_none(),
        "a bad chunk never assembles a file"
    );
}

/// After a restart the host pulls every file a member shared, past the few it pulls at once, and a file the member no
/// longer has fails once instead of holding a slot or being asked for again and again.
#[test]
fn after_a_host_restart_every_file_a_member_shared_is_pulled_again() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    let mut files = vec![];
    for i in 0..(seq_peer::host::MAX_UPLOADS_PER_MEMBER + 2) {
        let data = png(1_000 + i * 37);
        w.peers[ana]
            .s
            .share(&format!("shot-{i}.png"), "image/png", &data, None, w.now)
            .unwrap();
        w.run_for(1_000, 50);
        files.push((blob::file_hash(&data), data));
    }
    // Ana withdraws her first file: she can no longer give it.
    let (gone, _) = files.remove(0);
    assert!(w.peers[ana].s.cancel_share(&gone, w.now));
    w.restart_host(|_| {});
    w.run_for(40_000, 100);
    let failed = (w.host.take_events().iter())
        .filter(|e| matches!(e, HostEvent::BlobFailed { hash, .. } if *hash == gone))
        .count();
    assert_eq!(failed, 1, "the file Ana no longer has is asked for once");
    assert!(w.host.blob(&gone).is_none());
    for (i, (hash, data)) in files.iter().enumerate() {
        w.peers[bo].s.fetch(hash, w.now).unwrap();
        w.run_for(5_000, 50);
        assert_eq!(
            w.peers[bo].s.file(hash),
            Some(&data[..]),
            "Bo gets Ana's file {i} after the restart"
        );
    }
}

/// The host (seed 1) starts again from what it saved, with `store` as its disk. Nothing moves yet.
fn restart_host(w: &mut World, store: Option<std::sync::Arc<Keep>>) {
    let saved = serde_json::to_string(&w.host.saved()).unwrap();
    let log = serde_json::to_string(&w.host.log_after(0)).unwrap();
    let id = seq_peer::Identity::from_seed(&[1; 32]);
    let consent = seq_peer::Consent::acknowledge(&id, crate::common::T0);
    let mut host = seq_peer::HostSession::restore(
        id,
        &consent,
        serde_json::from_str(&saved).unwrap(),
        serde_json::from_str(&log).unwrap(),
        w.now,
    )
    .unwrap();
    if let Some(store) = store {
        host.set_blob_store(store);
    }
    let k = w.host.key();
    w.hub.disconnect(k);
    w.host = host;
    w.ht = w.hub.connect(k);
}

/// Member `i` says Hello to the restarted host and the host answers it (asking for the files it pulls again), and
/// nothing else moves: the member has not answered yet.
fn hello_only(w: &mut World, i: usize) {
    let p = &mut w.peers[i];
    p.s.pump(&mut p.t, &mut p.sink, w.now);
    w.host.pump(&mut w.ht, &mut w.hsink, w.now);
}

/// Member `i` hears nothing and says nothing for `ms`, while everyone else goes on.
fn away(w: &mut World, i: usize, ms: i64) {
    let p = w.peers.remove(i);
    w.run_for(ms, 100);
    w.peers.insert(i, p);
}

fn failed(w: &mut World, hash: &str) -> Vec<String> {
    (w.host.take_events().into_iter())
        .filter_map(|e| match e {
            HostEvent::BlobFailed { hash: h, detail } if h == hash => Some(detail),
            _ => None,
        })
        .collect()
}

/// A member who shares a new file while the host still pulls their earlier ones again gets it stored: the new
/// file takes the place of a pull again, which waits its turn, instead of being refused.
#[test]
fn a_new_share_while_earlier_files_are_pulled_again_is_stored() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    // Each file needs more than one answer, so the pulls are still going when the new file is announced.
    let mut files = vec![];
    for i in 0..(seq_peer::host::MAX_UPLOADS_PER_MEMBER + 2) {
        let data = png((blob::MAX_WANT + 1) * CHUNK + i);
        w.peers[ana]
            .s
            .share(&format!("old-{i}.png"), "image/png", &data, None, w.now)
            .unwrap();
        w.run_for(1_000, 50);
        files.push((blob::file_hash(&data), data));
    }
    restart_host(&mut w, None);
    hello_only(&mut w, ana);
    let new = png(2 * CHUNK + 5);
    w.peers[ana]
        .s
        .share("new.png", "image/png", &new, None, w.now)
        .unwrap();
    w.run_for(20_000, 100);
    let refused: Vec<_> = (w.peers[ana].s.take_events().into_iter())
        .filter(|e| {
            matches!(
                e,
                MemberEvent::Receipt {
                    state: ReceiptState::Refused { .. },
                    ..
                }
            )
        })
        .collect();
    assert!(refused.is_empty(), "{refused:?}");
    files.push((blob::file_hash(&new), new));
    for (i, (hash, data)) in files.iter().enumerate() {
        w.peers[bo].s.fetch(hash, w.now).unwrap();
        w.run_for(5_000, 50);
        assert_eq!(w.peers[bo].s.file(hash), Some(&data[..]), "file {i}");
    }
}

/// A host that checked a member's file before it stopped and still holds the bytes serves it again without asking
/// the member for it (who here no longer has it).
#[test]
fn a_restarted_host_serves_a_members_file_it_still_holds_without_a_pull() {
    let mut w = World::new(Policy::default());
    let keep = std::sync::Arc::new(Keep::default());
    w.host.set_blob_store(keep.clone());
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    let data = png(3 * CHUNK + 7);
    let hash = blob::file_hash(&data);
    w.peers[ana]
        .s
        .share("log.png", "image/png", &data, None, w.now)
        .unwrap();
    w.run_for(5_000, 50);
    assert!(w.peers[ana].s.cancel_share(&hash, w.now));
    w.settle();
    restart_host(&mut w, Some(keep));
    w.run_for(15_000, 100);
    assert_eq!(failed(&mut w, &hash), Vec::<String>::new(), "no pull");
    w.peers[bo].s.fetch(&hash, w.now).unwrap();
    w.run_for(5_000, 50);
    assert_eq!(w.peers[bo].s.file(&hash), Some(&data[..]));
}

/// A pull again that the member does not answer gives up after five requests, starts the next file, and leaves the
/// member its copy (with no store, its only one): the file comes back once the member says Hello again.
#[test]
fn a_pull_again_that_gives_up_starts_the_next_and_leaves_the_member_its_copy() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let bo = w.add(3, "bo", "Bo");
    let mut files = vec![];
    for i in 0..=seq_peer::host::MAX_UPLOADS_PER_MEMBER {
        let data = png(1_000 + i * 37);
        w.peers[ana]
            .s
            .share(&format!("shot-{i}.png"), "image/png", &data, None, w.now)
            .unwrap();
        w.run_for(1_000, 50);
        files.push((blob::file_hash(&data), data));
    }
    restart_host(&mut w, None);
    hello_only(&mut w, ana);
    away(&mut w, ana, 11_000);
    w.run_for(2_000, 50);
    let (last, rest) = files.split_last().unwrap();
    let fetched = |w: &mut World, hash: &str| {
        w.peers[bo].s.fetch(hash, w.now).unwrap();
        w.run_for(3_000, 50);
        w.peers[bo].s.file(hash).map(<[u8]>::to_vec)
    };
    assert_eq!(
        fetched(&mut w, &last.0),
        Some(last.1.clone()),
        "the next one started"
    );
    w.reconnect(ana);
    w.run_for(3_000, 50);
    for (i, (hash, data)) in rest.iter().enumerate() {
        assert_eq!(
            fetched(&mut w, hash),
            Some(data.clone()),
            "file {i} came back"
        );
    }
}

/// A member asked for a file it no longer has says so at once, so the host does not hold a place for it while it
/// asks five times; and it asks that member again only after its next Hello.
#[test]
fn a_file_the_member_no_longer_has_fails_at_once_and_is_asked_again_only_after_a_hello() {
    let mut w = World::new(Policy::default());
    let ana = w.add(2, "ana", "Ana");
    let data = png(2 * CHUNK);
    let hash = blob::file_hash(&data);
    w.peers[ana]
        .s
        .share("gone.png", "image/png", &data, None, w.now)
        .unwrap();
    w.run_for(2_000, 50);
    assert!(w.peers[ana].s.cancel_share(&hash, w.now));
    w.settle();
    restart_host(&mut w, None);
    w.run_for(1_000, 50);
    assert_eq!(failed(&mut w, &hash).len(), 1, "it said so within a second");
    w.run_for(30_000, 500);
    assert!(failed(&mut w, &hash).is_empty(), "not asked again");
    w.reconnect(ana);
    w.run_for(1_000, 50);
    assert_eq!(
        failed(&mut w, &hash).len(),
        1,
        "asked again after its Hello"
    );
}
