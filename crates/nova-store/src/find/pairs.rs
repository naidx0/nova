//! From the repository root in PowerShell, set $env:NOVA_SEARCH_PAIRS = '1' and run
//! cargo test --manifest-path native/Cargo.toml --offline --locked --release -p nova-store --lib
//!     find::pairs::scoped_search_pairs -- --exact --nocapture --test-threads=1
//! (one command). Without the variable, exercise the same controls on a small file.
#![allow(clippy::unwrap_used)]

use super::{Finder, use_ranges};
use crate::{Keep, Store};
use nova_model::{Body, Found, ItemId, Kind, Thing, ThingId, Workspace, WorkspaceId};
use std::cmp::Reverse;
use std::collections::HashMap;
use std::time::{Duration, Instant};

fn seed(store: &mut Store, outside: usize, replies: usize) -> ([ThingId; 9], Found) {
    let (here, away) = (WorkspaceId::new(), WorkspaceId::new());
    let local = std::array::from_fn(|_| ThingId::new());
    let kind = Kind::Thread { pick: None };
    store
        .write(Keep::Soon, |w| {
            for id in [here, away] {
                w.put_workspace(Workspace::new(id, id.to_string(), None, w.now))?;
            }
            w.put_thing(Thing::new(local[0], here, kind.clone(), "Local quartz".into(), w.now))
        })
        .unwrap();

    // Match nova-host's scoped_search_fallback, including the transaction boundaries and interleaved replies.
    let ids: Vec<_> = (0..outside).map(|_| ThingId::new()).collect();
    store
        .write(Keep::Soon, |w| {
            for (n, &id) in ids.iter().enumerate() {
                w.put_thing(Thing::new(id, away, kind.clone(), format!("Outside quartz cobalt {n}"), w.now))?;
            }
            Ok(())
        })
        .unwrap();
    let latest = ItemId::new();
    for start in (0..replies).step_by(500) {
        store
            .write(Keep::Soon, |w| {
                for n in start..(start + 500).min(replies) {
                    let body = Body::Words { text: format!("Outside quartz cobalt reply {n}"), done: true };
                    let id = if n + 1 == replies { latest } else { ItemId::new() };
                    w.add(ids[n % ids.len()], id, None, body)?;
                }
                Ok(())
            })
            .unwrap();
    }
    // The caller and seven peers are real, nonmatching ranges. Only the number of eligible IDs changes.
    store
        .write(Keep::Soon, |w| {
            for (n, &id) in local[1..].iter().enumerate() {
                w.put_thing(Thing::new(id, here, kind.clone(), format!("Caller {n}"), w.now))?;
            }
            Ok(())
        })
        .unwrap();
    let last = replies - 1;
    let reply = Found {
        thing: ids[last % ids.len()],
        item: Some(latest),
        around: format!("Outside quartz cobalt reply {last}"),
    };
    (local, reply)
}

// Only the store part of nova-host's find, including the per-word retries and their ranking.
fn query(
    finder: &Finder,
    ids: &HashMap<ThingId, ()>,
    words: &str,
    bounded: bool,
) -> (Vec<Found>, usize, Duration, Duration) {
    let find = |text: &str, limit| {
        // Force both plans independently of the production cutoff, including on retries.
        let keys = bounded.then(|| ids.keys().copied().collect::<Vec<_>>());
        finder.show(text, &finder.search(text, limit, 0, keys.as_deref(), |id| ids.contains_key(&id)).unwrap()).unwrap()
    };
    let all: Vec<_> = words.split(' ').map(str::to_lowercase).collect();
    let start = Instant::now();
    let mut found = find(words, 1_000);
    let first = start.elapsed();
    let mut calls = 1;
    if found.is_empty() && all.len() > 1 {
        let mut count = HashMap::new();
        for word in &all {
            calls += 1;
            for one in find(word, 200) {
                count.entry(one.thing).or_insert((0_usize, one)).0 += 1;
            }
        }
        let mut most: Vec<_> = count.into_values().collect();
        most.sort_by_key(|(count, one)| (Reverse(*count), Reverse(one.thing)));
        found = most.into_iter().map(|(_, one)| one).collect();
    }
    (found, calls, first, start.elapsed())
}

fn p95_ms(values: &mut [Duration]) -> f64 {
    values.sort_unstable();
    values[(values.len() * 95).div_ceil(100) - 1].as_secs_f64() * 1_000.0
}

#[test]
fn scoped_search_plan() {
    assert!(use_ranges(1));
    assert!(use_ranges(2));
    assert!(use_ranges(3));
    assert!(!use_ranges(4));
    assert!(!use_ranges(7));
    assert!(!use_ranges(8));
    assert!(!use_ranges(9));
}

#[test]
fn scoped_search_pairs() {
    let bench = std::env::var("NOVA_SEARCH_PAIRS").as_deref() == Ok("1");
    let (outside, replies, samples) = if bench { (1_001, 98_998, 40) } else { (12, 36, 2) };
    let folder = tempfile::tempdir().unwrap();
    let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
    let (local, reply) = seed(&mut store, outside, replies);
    store.indexes(1).unwrap();
    let finder = store.finder().unwrap();
    let expected = [Found { thing: local[0], item: None, around: "Local quartz".into() }];
    let matches: i64 =
        finder.0.query_row("SELECT count(*) FROM words WHERE words MATCH 'quartz*'", [], |r| r.get(0)).unwrap();
    assert_eq!(matches, (1 + outside + replies) as i64);
    let global = finder.find("quartz", (outside + 1) as u32).unwrap();
    assert_eq!(global.len(), outside + 1);
    assert_eq!(global.last(), expected.first());
    assert_eq!(finder.find("quartz cobalt", 1).unwrap().len(), 1);
    assert!(finder.find("quartz absent", 1).unwrap().is_empty());
    println!("store matches={matches} local_global_rank={} replies={replies}", global.len());

    // Scope in one outside thread to prove that its newest matching message is actually retrievable.
    let one = HashMap::from([(reply.thing, ())]);
    for bounded in [false, true] {
        assert_eq!(query(&finder, &one, "reply", bounded).0, std::slice::from_ref(&reply));
    }

    for size in [1, 2, 3, 4, 7, 8, 9] {
        let ids: HashMap<_, _> = local[..size].iter().map(|&id| (id, ())).collect();
        assert_eq!(ids.len(), size);
        assert_eq!(finder.show("quartz", &finder.find_among("quartz", 1, 0, &ids).unwrap()).unwrap(), expected);
        for bounded in [false, true] {
            assert!(query(&finder, &ids, "cobalt", bounded).0.is_empty());
        }
        for (words, calls) in [("quartz cobalt", 3), ("quartz absent", 3), ("quartz", 1)] {
            let mut total = [vec![], vec![]];
            let mut initial = [vec![], vec![]];
            let mut actual = vec![];
            // Warm each order once. Alternate which path goes first on successive pairs.
            for round in 0..samples + 2 {
                let order = if round % 2 == 0 { [false, true] } else { [true, false] };
                for bounded in order {
                    let (hits, attempts, first, elapsed) = query(&finder, &ids, words, bounded);
                    assert_eq!(attempts, calls, "{words} scope={size} bounded={bounded}");
                    assert_eq!(hits, expected, "{words} scope={size} bounded={bounded}");
                    actual = hits;
                    if round >= 2 {
                        total[bounded as usize].push(elapsed);
                        initial[bounded as usize].push(first);
                    }
                }
            }
            if bench {
                let [full, bounded] = total.each_mut().map(|v| p95_ms(v));
                let [full_first, bounded_first] = initial.each_mut().map(|v| p95_ms(v));
                let production = if use_ranges(size) { "bounded" } else { "full" };
                println!(
                    "scope={size} production={production} query={words:?} calls={calls} pairs={samples} \
                     full_p95_ms={full:.4} bounded_p95_ms={bounded:.4} \
                     full_first_p95_ms={full_first:.4} bounded_first_p95_ms={bounded_first:.4} hits={actual:?}"
                );
            }
        }
    }
}
