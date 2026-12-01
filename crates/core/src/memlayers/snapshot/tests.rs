//! #1060: a load from a signed snapshot folds only the tail, and one that does not verify is never trusted.
use super::*;
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};

/// A test key from a fixed seed (never a real machine key).
fn sk(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}
fn pubhex(seed: u8) -> String {
    hex(&sk(seed).verifying_key().to_bytes())
}
/// `seq_peer::id::verify`'s check: strict ed25519 over the message.
fn check(key: &str, msg: &[u8], sig: &[u8; 64]) -> bool {
    let b: Option<[u8; 32]> = (0..32)
        .map(|i| {
            key.get(2 * i..2 * i + 2)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
        })
        .collect::<Option<Vec<u8>>>()
        .and_then(|v| v.try_into().ok());
    b.and_then(|b| VerifyingKey::from_bytes(&b).ok())
        .is_some_and(|vk| vk.verify_strict(msg, &Signature::from_bytes(sig)).is_ok())
}
/// This machine's key is seed 7.
fn trust<R>(f: impl FnOnce(&Trust) -> R) -> R {
    f(&Trust {
        key: &pubhex(7),
        check: &check,
    })
}

fn ann() -> Who {
    Who::Person("ann".into())
}
fn store() -> (Store, Place) {
    let s = Store::memory_db().unwrap();
    let w = s.create_workspace("Acme", "ann").unwrap().id;
    (s, Place::workspace(&w))
}
fn note(s: &Store, at: &Place, text: &str) -> MemEntry {
    s.mem_remember(&ann(), at, Layer::Person, text, &MemOpts::default())
        .unwrap()
}
fn snap(s: &Store) -> bool {
    trust(|t| s.mem_snapshot(t, |m| sk(7).sign(m).to_bytes())).unwrap()
}
/// `n` notes, the tables folded from the log and a snapshot of them.
fn snapped(n: usize) -> (Store, Place) {
    let (s, at) = store();
    for i in 0..n {
        note(&s, &at, &format!("note {i}"));
    }
    s.mem_rebuild().unwrap();
    assert!(snap(&s));
    (s, at)
}
fn tables(s: &Store) -> String {
    state(&s.conn).unwrap()
}
fn ops(s: &Store) -> usize {
    s.conn
        .query_row("SELECT count(*) FROM mem_ops", [], |r| r.get::<_, i64>(0))
        .unwrap() as usize
}
/// A load, with the operations it folded counted through the rebuild's hook.
fn load(s: &Store) -> usize {
    oplog::STEPS.with(|n| n.set(0));
    let n = trust(|t| s.mem_load(t)).unwrap();
    assert_eq!(oplog::STEPS.with(|c| c.get()), n);
    n
}
fn tamper(s: &Store, f: impl FnOnce(&mut SignedSnapshot)) {
    let mut v: SignedSnapshot = crate::json_from_str(&stored(&s.conn).unwrap().unwrap()).unwrap();
    f(&mut v);
    s.conn
        .execute(
            "UPDATE app_kv SET value=?2 WHERE key=?1",
            params![KEY, crate::json_to_string(&v).unwrap()],
        )
        .unwrap();
}
/// Full replay gives `truth`, every operation folded, and the rejected snapshot is gone.
fn rejected(s: &Store, truth: &str) {
    assert_eq!(load(s), ops(s), "a bad snapshot must give a full replay");
    assert_eq!(tables(s), truth);
    assert!(stored(&s.conn).unwrap().is_none());
}

#[test]
fn a_load_from_a_valid_snapshot_folds_only_the_tail() {
    let (s, at) = snapped(SNAPSHOT_EVERY + 3);
    assert!(
        !snap(&s),
        "the next snapshot waits for SNAPSHOT_EVERY more operations"
    );
    let e = note(&s, &at, "after");
    for i in 0..6 {
        s.mem_edit(&ann(), &at, e.id, &format!("after {i}"))
            .unwrap();
    }
    let truth = tables(&s);
    assert_eq!(load(&s), 7);
    assert_eq!(tables(&s), truth);
}

#[test]
fn a_tampered_or_foreign_snapshot_is_rejected_and_the_full_replay_is_right() {
    let (s, _) = snapped(SNAPSHOT_EVERY);
    let truth = tables(&s);
    tamper(&s, |v| {
        v.snap.state = v.snap.state.replace("note 3\"", "evil 3\"")
    });
    rejected(&s, &truth);
    assert!(snap(&s));
    tamper(&s, |v| {
        let flip = if v.sig.starts_with('0') { "1" } else { "0" };
        v.sig.replace_range(0..1, flip);
    });
    rejected(&s, &truth);
    // Signed by a key outside the circle, over a state that is not the log's.
    assert!(snap(&s));
    tamper(&s, |v| {
        v.snap.state = v.snap.state.replace("note 3\"", "evil 3\"");
        v.key = pubhex(9);
        v.sig = hex(&sk(9).sign(&v.snap.message()).to_bytes());
    });
    rejected(&s, &truth);
    assert!(!tables(&s).contains("evil 3"));
}

#[test]
fn a_snapshot_whose_prefix_is_not_the_logs_is_rejected() {
    let (s, _) = snapped(SNAPSHOT_EVERY);
    let truth = tables(&s);
    // Correctly signed by the circle's key, but over another prefix (as when an earlier operation arrived late).
    tamper(&s, |v| {
        v.snap.prefix = prefix(&["0".repeat(64)]);
        v.sig = hex(&sk(7).sign(&v.snap.message()).to_bytes());
    });
    rejected(&s, &truth);
}

#[test]
fn snapshot_plus_tail_equals_a_full_replay_for_random_operations() {
    let (s, at) = store();
    let mut seed: u64 = 1060;
    let mut live: Vec<i64> = vec![];
    let mut gone: Vec<i64> = vec![];
    let mut step = |s: &Store, k: usize| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let r = (seed >> 33) as usize;
        match (r % 4, live.is_empty(), gone.is_empty()) {
            (1, false, _) => {
                let id = live[r / 4 % live.len()];
                s.mem_edit(&ann(), &at, id, &format!("edit {k} {r}"))
                    .unwrap();
            }
            (2, false, _) => {
                let id = live.swap_remove(r / 4 % live.len());
                s.mem_forget(&ann(), &at, id).unwrap();
                gone.push(id);
            }
            (3, _, false) => {
                let id = gone.swap_remove(r / 4 % gone.len());
                s.mem_restore(&ann(), &at, id).unwrap();
                live.push(id);
            }
            _ => live.push(note(s, &at, &format!("note {k} {r}")).id),
        }
    };
    for k in 0..SNAPSHOT_EVERY + 40 {
        step(&s, k);
    }
    s.mem_rebuild().unwrap();
    assert!(snap(&s));
    let at_snap = ops(&s);
    for k in 0..90 {
        step(&s, 10_000 + k);
    }
    assert_eq!(load(&s), ops(&s) - at_snap);
    let from_snapshot = tables(&s);
    s.mem_rebuild().unwrap();
    assert_eq!(from_snapshot, tables(&s));
}

/// Review r1 (PR 1203): another key of the device circle signs a snapshot naming this device, over a state no operation
/// made. Only this device writes its snapshot, so it is refused, deleted, and the whole log is replayed.
#[test]
fn a_snapshot_for_this_device_signed_by_a_peers_key_is_rejected() {
    let (s, _) = snapped(SNAPSHOT_EVERY);
    let truth = tables(&s);
    tamper(&s, |v| {
        v.snap.state = v.snap.state.replacen("note 7\"", "INJECTED BY PEER\"", 1);
        v.key = pubhex(8);
        v.sig = hex(&sk(8).sign(&v.snap.message()).to_bytes());
    });
    rejected(&s, &truth);
    assert!(!tables(&s).contains("INJECTED BY PEER"));
}

/// A snapshot naming another device, though signed by this machine's key over this log, is refused (the device check
/// is what refuses it).
#[test]
fn a_snapshot_naming_another_device_is_rejected() {
    let (s, _) = snapped(SNAPSHOT_EVERY);
    let truth = tables(&s);
    tamper(&s, |v| {
        v.snap.device = "0".repeat(32);
        v.sig = hex(&sk(7).sign(&v.snap.message()).to_bytes());
    });
    rejected(&s, &truth);
}

/// Review r9 (PR 1203): a planted snapshot claiming more operations than the log neither overflows the cadence check
/// nor stops the next snapshot, which replaces it.
#[test]
fn a_planted_huge_operation_count_neither_overflows_nor_stops_snapshots() {
    let (s, _) = snapped(SNAPSHOT_EVERY);
    tamper(&s, |v| v.snap.ops = usize::MAX);
    // The cadence reads the count kept beside the snapshot (#1060 slice 2b): planted there too.
    s.conn
        .execute(
            "UPDATE app_kv SET value=?2 WHERE key=?1",
            params![OPS_KEY, usize::MAX.to_string()],
        )
        .unwrap();
    assert!(snap(&s), "a new snapshot replaces the planted one");
    let v: SignedSnapshot = crate::json_from_str(&stored(&s.conn).unwrap().unwrap()).unwrap();
    assert_eq!(v.snap.ops, ops(&s));
    assert_eq!(load(&s), 0);
}

/// The message a snapshot was signed over before slice 2b, under the old domain `seq-sync/v1/snapshot`.
fn v1_message(s: &Snapshot) -> Vec<u8> {
    [
        b"seq-sync/v1/snapshot\n".as_slice(),
        &s.message()[DOMAIN.len()..],
    ]
    .concat()
}

/// Review of PR 1219: slice 2a could sign rows no operation made, so a snapshot signed under the old domain, though by
/// this machine's key over this log, is refused, dropped (a full replay), and a fresh one is taken.
#[test]
fn a_snapshot_signed_before_slice_2b_is_refused_and_a_fresh_one_taken() {
    let (s, _) = snapped(SNAPSHOT_EVERY);
    let truth = tables(&s);
    tamper(&s, |v| {
        v.sig = hex(&sk(7).sign(&v1_message(&v.snap)).to_bytes())
    });
    rejected(&s, &truth);
    assert!(snap(&s), "a fresh snapshot is taken");
    assert_eq!(load(&s), 0, "and trusted");
}

#[test]
fn a_purge_drops_the_snapshot() {
    let (s, at) = snapped(SNAPSHOT_EVERY);
    let e = note(&s, &at, "secret");
    s.mem_forget(&ann(), &at, e.id).unwrap();
    assert!(stored(&s.conn).unwrap().is_some());
    assert!(s.mem_purge_forgotten(i64::MAX / 2).unwrap() >= 1);
    assert!(stored(&s.conn).unwrap().is_none());
}

/// Another device's operation that lands among this device's tail in fold order: after the snapshot's last operation and
/// before the newest held, so the apply rebuilds the tables instead of folding onto them.
fn late(s: &Store, covered: usize) -> MemOp {
    let (p, at) = store();
    note(&p, &at, "from the peer");
    let mut o = p
        .mem_ops_since(&p.mem_device().unwrap(), 0)
        .unwrap()
        .remove(0);
    let hlcs: Vec<i64> = s
        .conn
        .prepare(&format!("SELECT hlc FROM mem_ops {ORDER}"))
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    o.hlc = hlcs[hlcs.len() - 1] - 1;
    assert!(o.hlc > hlcs[covered - 1], "it must land after the snapshot");
    o.hash = oplog::op_hash(&o);
    o
}

/// Notes after the snapshot, then a late operation of another device applied: the steps the rebuild folded.
fn apply_late(s: &Store, at: &Place) -> usize {
    for i in 0..4 {
        note(s, at, &format!("tail {i}"));
    }
    let o = late(s, SNAPSHOT_EVERY);
    oplog::STEPS.with(|n| n.set(0));
    assert_eq!(trust(|t| s.mem_apply_with(&[o], t)).unwrap(), 1);
    oplog::STEPS.with(|n| n.get())
}

/// #1060 slice 2b: an apply that must rebuild (an operation arrived out of order) starts from the genuine snapshot and
/// folds only the operations after it, into the tables a full replay makes.
#[test]
fn an_apply_that_rebuilds_starts_from_a_genuine_snapshot_and_folds_only_the_tail() {
    let (s, at) = snapped(SNAPSHOT_EVERY);
    assert_eq!(
        apply_late(&s, &at),
        5,
        "the four notes after the snapshot and the late one"
    );
    let from_snapshot = tables(&s);
    assert!(from_snapshot.contains("from the peer"));
    assert!(
        stored(&s.conn).unwrap().is_some(),
        "a genuine snapshot is kept"
    );
    s.mem_rebuild().unwrap();
    assert_eq!(
        tables(&s),
        from_snapshot,
        "the same tables as the full replay"
    );
}

/// Any snapshot the apply cannot trust gives a full replay and is dropped: another key, another device, forged rows,
/// a count past the log.
#[test]
fn an_apply_that_rebuilds_from_a_bad_snapshot_replays_the_whole_log() {
    let resign = |v: &mut SignedSnapshot| v.sig = hex(&sk(7).sign(&v.snap.message()).to_bytes());
    type Spoil<'a> = (&'a str, &'a dyn Fn(&mut SignedSnapshot));
    let bad: [Spoil; 5] = [
        ("another key", &|v| {
            v.key = pubhex(8);
            v.sig = hex(&sk(8).sign(&v.snap.message()).to_bytes());
        }),
        ("another device", &|v| {
            v.snap.device = "0".repeat(32);
            resign(v);
        }),
        ("forged rows", &|v| {
            v.snap.state = v.snap.state.replace("note 3\"", "evil 3\"")
        }),
        ("a count past the log", &|v| {
            v.snap.ops += 10;
            resign(v);
        }),
        ("signed before slice 2b", &|v| {
            v.sig = hex(&sk(7).sign(&v1_message(&v.snap)).to_bytes())
        }),
    ];
    for (what, f) in bad {
        let (s, at) = snapped(SNAPSHOT_EVERY);
        tamper(&s, f);
        assert_eq!(apply_late(&s, &at), ops(&s), "{what}: a full replay");
        assert!(stored(&s.conn).unwrap().is_none(), "{what}: dropped");
        let got = tables(&s);
        assert!(!got.contains("evil 3"), "{what}");
        s.mem_rebuild().unwrap();
        assert_eq!(tables(&s), got, "{what}");
    }
}

/// Review of PR 1214: a row written into the folded tables some other way than the log is never signed, so no load
/// brings it back.
#[test]
fn a_row_written_straight_into_a_folded_table_is_neither_signed_nor_loaded() {
    let (s, at) = store();
    for i in 0..SNAPSHOT_EVERY {
        note(&s, &at, &format!("note {i}"));
    }
    s.mem_rebuild().unwrap();
    let truth = tables(&s);
    s.conn
        .execute_batch(
            "CREATE TEMP TABLE planted AS SELECT * FROM mem_entries WHERE id=1;
             UPDATE planted SET id=100000, uid='planted', text='PLANTED ROW';
             INSERT INTO mem_entries SELECT * FROM planted;
             UPDATE mem_entries SET text='FORGED TEXT' WHERE id=2;
             INSERT INTO mem_history(entry_id,version,op,text,\"by\",at) VALUES(2,9,'edit','FORGED HISTORY','ann',1);",
        )
        .unwrap();
    assert!(snap(&s));
    let signed = stored(&s.conn).unwrap().unwrap();
    for w in ["PLANTED ROW", "FORGED TEXT", "FORGED HISTORY"] {
        assert!(!signed.contains(w), "{w} was signed");
    }
    assert_eq!(load(&s), 0);
    assert_eq!(tables(&s), truth);
}

/// Review of PR 1203: a snapshot that is replaced or dropped leaves none of its bytes in the database file's free pages.
#[test]
fn a_replaced_or_dropped_snapshot_leaves_no_bytes_in_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("live.db");
    let s = Store::open(&path).unwrap();
    let at = Place::workspace(&s.create_workspace("Acme", "ann").unwrap().id);
    // Two marks of the stored snapshot: its prefix near the start of the JSON (in the row's own page) and its signature
    // at the end (in an overflow page).
    let marks = |s: &Store| {
        let v: SignedSnapshot = crate::json_from_str(&stored(&s.conn).unwrap().unwrap()).unwrap();
        [("prefix", v.snap.prefix), ("signature", v.sig)]
    };
    // Which marks the file holds once the log is checkpointed into it.
    let in_file = |s: &Store, marks: &[(&str, String)]| -> Vec<String> {
        s.conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .unwrap();
        let bytes = std::fs::read(&path).unwrap();
        marks
            .iter()
            .filter(|(_, m)| bytes.windows(m.len()).any(|w| w == m.as_bytes()))
            .map(|(what, _)| what.to_string())
            .collect()
    };
    for i in 0..SNAPSHOT_EVERY {
        note(&s, &at, &format!("note {i}"));
    }
    s.mem_rebuild().unwrap();
    assert!(snap(&s));
    let old = marks(&s);
    assert_eq!(
        in_file(&s, &old).len(),
        2,
        "the scan finds a stored snapshot"
    );
    for i in 0..SNAPSHOT_EVERY {
        note(&s, &at, &format!("more {i}"));
    }
    assert!(snap(&s), "the snapshot is replaced");
    let new = marks(&s);
    assert_eq!(
        in_file(&s, &old),
        Vec::<String>::new(),
        "the replaced snapshot lingers"
    );
    assert_eq!(in_file(&s, &new).len(), 2);
    let e = note(&s, &at, "secret");
    s.mem_forget(&ann(), &at, e.id).unwrap();
    assert!(s.mem_purge_forgotten(i64::MAX / 2).unwrap() >= 1);
    assert!(stored(&s.conn).unwrap().is_none());
    assert_eq!(
        in_file(&s, &new),
        Vec::<String>::new(),
        "the dropped snapshot lingers"
    );
}
