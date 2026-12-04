//! What the device sync asks the log on every exchange: each device's newest operation and the vector of them, which
//! never name the `local` chain and cost the same however long the chains are.
use super::{Head, LOCAL};
use crate::store::Store;
use rusqlite::params;
use std::collections::BTreeMap;

/// Operation `seq` of `device`, with a hash that names it.
fn put(s: &Store, device: &str, seq: i64) {
    s.conn
        .execute(
            "INSERT INTO mem_ops(device,seq,hlc,uid,kind,parent,body,body_hash,prev_hash,hash)
             VALUES(?1,?2,?2,'u','remember','','','','',?3)",
            params![device, seq, format!("{device}-{seq}")],
        )
        .unwrap();
}

fn heads(s: &Store) -> Vec<(String, i64, String)> {
    let mut h: Vec<_> = s
        .mem_heads()
        .unwrap()
        .into_iter()
        .map(|Head { device, seq, hash }| (device, seq, hash))
        .collect();
    h.sort();
    h
}

fn head(device: &str, seq: i64) -> (String, i64, String) {
    (device.into(), seq, format!("{device}-{seq}"))
}

#[test]
fn heads_and_the_vector_name_each_devices_newest_operation_and_never_the_local_chain() {
    let s = Store::memory_db().unwrap();
    assert_eq!(heads(&s), vec![], "an empty log");
    assert_eq!(s.mem_vector().unwrap(), BTreeMap::new());

    for seq in 1..=4 {
        put(&s, LOCAL, seq);
    }
    assert_eq!(heads(&s), vec![], "a log of local operations only");
    assert_eq!(s.mem_vector().unwrap(), BTreeMap::new());

    // One device sorts before `local` and one after; the second's chain has a gap.
    for seq in [1, 2] {
        put(&s, "aaa", seq);
    }
    for seq in [1, 2, 5] {
        put(&s, "zzz", seq);
    }
    assert_eq!(heads(&s), vec![head("aaa", 2), head("zzz", 5)]);
    assert_eq!(
        s.mem_vector().unwrap(),
        BTreeMap::from([("aaa".to_string(), 2), ("zzz".to_string(), 5)])
    );
}

#[test]
fn heads_and_the_vector_cost_the_same_at_twenty_and_two_hundred_operations_a_device() {
    let cost = |n: i64| {
        let mut s = Store::memory_db().unwrap();
        for device in ["aaa", LOCAL, "zzz"] {
            for seq in 1..=n {
                put(&s, device, seq);
            }
        }
        // The first vector logs this computer's threads once (`thread_pending`); every exchange after asks again.
        s.mem_vector().unwrap();
        let steps = s.count_steps().unwrap();
        assert_eq!(heads(&s), vec![head("aaa", n), head("zzz", n)]);
        assert_eq!(s.mem_vector().unwrap().len(), 2);
        steps.get()
    };
    let (small, large) = (cost(20), cost(200));
    assert!(small > 0, "the count counts");
    assert_eq!(small, large);
}

#[test]
fn a_panic_inside_a_counted_block_leaves_a_later_statement_uncounted() {
    let mut s = Store::memory_db().unwrap();
    put(&s, "aaa", 1);
    let steps = s.count_steps().unwrap();
    let counted = steps.n.clone();
    let s = &s;
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let _held = steps;
        s.mem_heads().unwrap();
        panic!("inside the counted block");
    }));
    assert!(r.is_err());
    let at_the_panic = counted.load(std::sync::atomic::Ordering::Relaxed);
    assert!(at_the_panic > 0, "the block was counted");
    s.mem_heads().unwrap();
    assert_eq!(
        counted.load(std::sync::atomic::Ordering::Relaxed),
        at_the_panic
    );
}
