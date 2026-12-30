//! What agents said to each other in one piece of work, found among everything else that was said.
#![allow(clippy::unwrap_used)]

use nova_model::*;
use nova_store::{Chain, Keep, Store};
use std::time::Instant;

fn talk(w: &mut nova_store::Write, name: String, by: Option<ThingId>) -> ThingId {
    let id = ThingId::new();
    w.put_thing(Thing::new(id, WorkspaceId::new(), Kind::Thread { pick: None }, name, w.now)).unwrap();
    w.set_chain(id, Chain { by, depth: 1, hops: 0 }).unwrap();
    id
}

fn said(by: Who, text: String) -> Body {
    Body::Said(Said {
        by,
        text,
        files: vec![],
        pick: None,
        sent: Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    })
}

/// Forty sessions, some of them two deep, each with two hundred messages and five times as much of everything else.
#[test]
fn two_hundred_of_forty_sessions_are_there_at_once_in_the_order_of_time() {
    let folder = tempfile::tempdir().unwrap();
    let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
    let ((boss, all), _) = store
        .write(Keep::Soon, |w| {
            let boss = talk(w, "Boss".into(), None);
            let mut all = vec![];
            for n in 0..40 {
                all.push(talk(w, format!("H{n}"), Some(if n < 30 { boss } else { all[n - 30] })));
            }
            Ok((boss, all))
        })
        .unwrap();
    let long = "The receipt is kept before the till asks for money. ".repeat(30);
    for n in 0..200 {
        store
            .write(Keep::Soon, |w| {
                w.now += n * 1_000;
                for (at, thing) in all.iter().enumerate() {
                    w.add(*thing, ItemId::new(), None, said(Who::Agent(boss), format!("message {n} to {at}\n{long}")))?;
                    // The words look like the mark of a message by an agent, and are none.
                    let quote = format!(r#""by":{{"agent":"x"}} {long}"#);
                    w.add(*thing, ItemId::new(), None, said(Who::Me, quote.clone()))?;
                    for _ in 0..4 {
                        w.add(*thing, ItemId::new(), None, Body::Words { text: quote.clone(), done: true })?;
                    }
                }
                Ok(())
            })
            .unwrap();
    }
    let finder = store.finder().unwrap();
    let mut took = vec![];
    let mut before = None;
    let mut seen = std::collections::HashSet::new();
    for page in 0..5 {
        let began = Instant::now();
        let (hops, older) = finder.hops(boss, before, 200).unwrap();
        took.push(began.elapsed().as_millis());
        // Of those at the end that have the same place none is left behind.
        assert!(hops.len() >= 200 && hops[199..].iter().all(|it| it.n == hops[199].n) && older, "{}", hops.len());
        assert!(hops.windows(2).all(|two| two[0].n >= two[1].n && two[0].at >= two[1].at));
        assert!(hops.iter().all(|it| it.from == boss && !it.answer && seen.insert(it.id)), "one came twice");
        assert!(hops[0].line.starts_with(&format!("message {} to ", 199 - page * 5)), "{}", hops[0].line);
        before = hops.last().map(|it| it.n);
    }
    println!("200 of 40 sessions, page by page: {took:?} ms");
    assert!(took.iter().all(|ms| *ms < 1_000), "{took:?}");
    // Only the work below it.
    assert!(finder.hops(all[0], None, 200).unwrap().0.iter().all(|it| it.to == all[0] || it.to == all[30]));
}

/// Two in the same moment can have the same place. The next page asks for what is before that, so both are on this one.
#[test]
fn a_page_never_ends_between_two_with_the_same_place() {
    let folder = tempfile::tempdir().unwrap();
    let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
    let id = |n: u128| ItemId(uuid::Uuid::from_u128(n << 32 | 7));
    let (boss, _) = store
        .write(Keep::Soon, |w| {
            let boss = talk(w, "Boss".into(), None);
            let one = talk(w, "One".into(), Some(boss));
            w.now -= 1_000;
            w.add(one, id(1), None, said(Who::Agent(boss), "first".into()))?;
            w.now += 1_000;
            w.add(one, id(2), None, said(Who::Agent(boss), "second".into()))?;
            w.add(one, id(3), None, said(Who::Agent(boss), "third".into()))?;
            Ok(boss)
        })
        .unwrap();
    let finder = store.finder().unwrap();
    let (mut seen, mut before) = (vec![], None);
    loop {
        let (hops, older) = finder.hops(boss, before, 1).unwrap();
        before = hops.last().map(|it| it.n);
        seen.extend(hops.into_iter().map(|it| it.line));
        if !older {
            break;
        }
    }
    seen.sort();
    assert_eq!(seen, ["first", "second", "third"]);
}
