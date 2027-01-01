//! Nothing may take longer because a thread is long or the file is full. A clock cannot say that on a busy computer; the
//! number of steps SQLite takes can.
#![allow(clippy::unwrap_used)]

use crate::{Keep, Store};
use nova_model::*;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

/// What each read and write costs, in steps, in a file with this many threads and items in the long one.
fn steps(threads: usize, items: usize) -> Vec<(&'static str, u64)> {
    let folder = tempfile::tempdir().unwrap();
    let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
    let make = |now| Thing::new(ThingId::new(), WorkspaceId::new(), Kind::Room, "One".into(), now);
    let words = |done| Body::Words { text: "some words".into(), done };
    let ((thing, middle, gone), _) = store
        .write(Keep::Soon, |w| {
            w.put_decision(Decision::new(DecisionId::new(), "test", "Open", "Read", w.now))?;
            let mut passed = Decision::new(DecisionId::new(), "test", "Past", "Read", w.now);
            passed.state = Decided::Passed { at: w.now };
            w.put_decision(passed)?;
            let all: Vec<Thing> = (0..threads).map(|_| make(w.now)).collect();
            for thing in &all {
                w.put_thing(thing.clone())?;
                w.add(thing.id, ItemId::new(), None, words(true))?;
            }
            let thing = all[threads / 2].id;
            let mut middle = ItemId::new();
            for n in 0..items {
                let item = w.add(thing, ItemId::new(), None, words(true))?;
                if n == items / 2 {
                    middle = item.id;
                }
            }
            // Two more long ones, to delete.
            let gone = [make(w.now), make(w.now)];
            for thing in &gone {
                w.put_thing(thing.clone())?;
                for _ in 0..items + 200 {
                    w.add(thing.id, ItemId::new(), None, words(true))?;
                }
            }
            Ok((thing, middle, gone.map(|t| t.id)))
        })
        .unwrap();
    store.indexes(1).unwrap();
    let used = |agent: &str| {
        let spent = Some(Spent { output: Some(5), ..Spent::default() });
        Body::Ended(Ended { agent: agent.into(), spent, ..Ended::default() })
    };
    store.write(Keep::Soon, |w| w.add(thing, ItemId::new(), None, used("a")).map(drop)).unwrap();
    let since = store.rev();
    let change = |w: &mut crate::Write| {
        let mut item = w.item(middle)?.unwrap();
        item.body = words(true);
        w.put_item(item)?;
        w.change_thing(thing, |it| it.touched += 1).map(drop)
    };
    store.write(Keep::Soon, change).unwrap();
    let streams = store.write(Keep::Soon, |w| Ok(w.add(thing, ItemId::new(), None, words(false))?.id)).unwrap().0;

    let count = Arc::new(AtomicU64::new(0));
    let each = count.clone();
    let tick = move || {
        each.fetch_add(1, Ordering::Relaxed);
        false
    };
    store.db.progress_handler(1, Some(tick.clone())).unwrap();
    let mut finder = store.finder().unwrap();
    finder.0.progress_handler(1, Some(tick)).unwrap();
    let mut all = vec![];
    let mut cost = |what, store: &mut Store, f: &mut dyn FnMut(&mut Store)| {
        // The first time also reads the shape of the file.
        f(store);
        count.store(0, Ordering::Relaxed);
        f(store);
        all.push((what, count.load(Ordering::Relaxed)));
    };
    cost("rows that changed", &mut store, &mut |s| assert_eq!(s.rows(since).unwrap().len(), 1));
    // Right at the start, and a window that comes then waits for it.
    cost("cards that stand open", &mut store, &mut |s| assert_eq!(s.open_cards().unwrap().len(), 1));
    cost("open a thread", &mut store, &mut |s| assert_eq!(s.open_thread(thing, 0, None, 50).unwrap().len(), 50));
    cost("catch up in a thread", &mut store, &mut |s| {
        assert_eq!(s.open_thread(thing, since, None, 50).unwrap().len(), 51)
    });
    cost("an older page", &mut store, &mut |s| assert_eq!(s.older(thing, 100, 50).unwrap().len(), 50));
    cost("what was used", &mut store, &mut |_| assert_eq!(finder.spent(0, &|_, _| None).unwrap().len(), 1));
    cost("save words", &mut store, &mut |s| {
        s.grow(streams, "more").unwrap();
        s.save_words().unwrap();
    });
    cost("an act", &mut store, &mut |s| {
        let it = Do { id: ActId::new(), act: Act::Seen { id: thing } };
        s.act(&it, |_| Ok(())).unwrap();
    });
    let mut at = gone.iter();
    cost("delete a long thread", &mut store, &mut |s| {
        let thing = *at.next().unwrap();
        s.write(Keep::Soon, |w| w.delete_thing(thing)).unwrap();
    });
    cost("a step of clearing it away", &mut store, &mut |s| assert!(s.clear().unwrap()));
    let mut write = |what, f: fn(&mut crate::Write, ThingId, ItemId)| {
        cost(what, &mut store, &mut |s| {
            let run = |w: &mut crate::Write| {
                f(w, thing, middle);
                Ok(())
            };
            s.write(Keep::Soon, run).unwrap();
        });
    };
    write("the last place", |w, thing, _| assert!(w.last(thing).unwrap() > 50));
    write("the newest items", |w, thing, _| assert_eq!(w.newest(thing, 0, 50).unwrap().len(), 50));
    write("what changed", |w, thing, middle| {
        let since = w.item(middle).unwrap().unwrap().rev - 1;
        assert_eq!(w.changed(thing, since).unwrap().len(), 2);
    });
    write("what is unfinished", |w, thing, _| assert_eq!(w.unfinished(thing).unwrap().len(), 1));
    write("threads at work", |w, _, _| assert_eq!(w.busy().unwrap().len(), 1));
    write("open decisions", |w, _, _| assert_eq!(w.open_decisions().unwrap().len(), 1));
    write("servers", |w, _, _| assert!(w.servers().unwrap().is_empty()));
    write("rules", |w, _, _| assert!(w.rules().unwrap().is_empty()));
    write("workspaces", |w, _, _| assert!(w.workspaces().unwrap().is_empty()));
    write("one item", |w, _, item| assert!(w.item(item).unwrap().is_some()));
    write("what a thread started", |w, thing, _| assert!(w.started_by(thing).unwrap().is_empty()));
    write("copies", |w, _, _| assert!(w.copied().unwrap().is_empty()));
    write("a new item", |w, thing, _| {
        w.add(thing, ItemId::new(), None, Body::Words { text: "new".into(), done: true }).unwrap();
    });
    write("a thread's row", |w, thing, _| {
        let mut thing = w.thing(thing).unwrap().unwrap();
        thing.touched += 1;
        w.put_thing(thing).unwrap();
    });
    write("a turn and a talk", |w, thing, _| {
        w.set_turn(thing, Some(&crate::Turn { run: RunId::new(), agent: "a".into(), at: 0 })).unwrap();
        w.set_talk(thing, "a", None, 1).unwrap();
        assert!(w.turn(thing).unwrap().is_some() && w.talk(thing, "a").unwrap().1 == 1);
        w.set_turn(thing, None).unwrap();
    });
    all
}

#[test]
fn nothing_takes_more_steps_in_a_bigger_file() {
    let (small, big) = (steps(10, 200), steps(1_000, 10_000));
    for ((what, a), (_, b)) in small.iter().zip(&big) {
        println!("{what}: {a} to {b} steps");
    }
    let slow: Vec<_> = small
        .iter()
        .zip(&big)
        .filter(|((_, a), (_, b))| *b > a + a / 5 + 20)
        .map(|((what, a), (_, b))| (what, a, b))
        .collect();
    assert!(slow.is_empty(), "more steps than in a small file (what, small, big): {slow:?}");
    assert!(small.iter().all(|(_, steps)| *steps > 0), "nothing was counted: {small:?}");
}

#[test]
fn clearing_one_batch_skips_unrelated_item_markers() {
    use crate::{PLACES, PLAN_CORRECTION, drafts::KEEP_DRAFT};
    use uuid::Uuid;

    fn cost(total: u32) -> crate::Result<u64> {
        let folder = tempfile::tempdir()?;
        let mut store = Store::open(&folder.path().join("nova.db"))?;
        let id = |n: u32| Uuid::from_u128(n.into());
        store.write(Keep::Soon, |w| {
            // One batch and one more item in the deleted thread. The rest belong to another thread.
            w.db.execute("INSERT INTO clearing VALUES (1, 0)", [])?;
            let mut add = w.db.prepare("INSERT INTO items VALUES (?, ?, 1, 0, '{}')")?;
            for n in 1..=total {
                let base = if n <= 51 { PLACES } else { 2 * PLACES };
                add.execute(rusqlite::params![base + i64::from(n), id(n)])?;
            }
            // With many single-use kinds, SQLite can underestimate the two kinds it has to clear.
            w.db.execute("INSERT INTO kept SELECT 'k' || key, id, 'true' FROM items", [])?;
            for kind in [KEEP_DRAFT, PLAN_CORRECTION, "other"] {
                w.db.execute("INSERT INTO kept SELECT ?, id, 'true' FROM items", [kind])?;
            }
            w.db.execute_batch("ANALYZE")?;
            Ok(())
        })?;

        let count = Arc::new(AtomicU64::new(0));
        let each = count.clone();
        let tick = move || {
            each.fetch_add(1, Ordering::Relaxed);
            false
        };
        store.db.progress_handler(1, Some(tick))?;
        assert!(store.clear()?);
        store.db.progress_handler(0, None::<fn() -> bool>)?;
        let steps = count.load(Ordering::Relaxed);
        assert!(steps > 0, "no steps counted for {total} items");

        store.write(Keep::Soon, |w| {
            let mut items = w.db.prepare("SELECT id FROM items ORDER BY id")?;
            let left = items.query_map([], |r| r.get::<_, Uuid>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
            assert!(left.into_iter().eq((51..=total).map(id)), "wrong items after one batch");
            for (kind, first) in [(KEEP_DRAFT, 51), (PLAN_CORRECTION, 51), ("other", 1)] {
                let kept = w.all_kept::<bool>(kind)?;
                assert!(kept.into_iter().eq((first..=total).map(|n| (id(n), true))), "wrong survivors for {kind}");
            }
            Ok(())
        })?;
        Ok(steps)
    }

    let (small, big) = (cost(1_000).unwrap(), cost(8_000).unwrap());
    eprintln!("SQLite steps to clear 50 items, {small} in a small file and {big} in a big one");
    assert!(big <= small + small / 5 + 20, "one batch grew from {small} to {big} steps");
}

#[test]
fn a_small_search_skips_other_threads_without_changing_the_best_hits() {
    use std::collections::HashMap;

    let folder = tempfile::tempdir().unwrap();
    let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
    let (named, body, outside) = (ThingId::new(), ThingId::new(), ThingId::new());
    let latest = ItemId::new();
    store
        .write(Keep::Soon, |w| {
            let space = WorkspaceId::new();
            for (id, name) in [(named, "Quartz"), (outside, "Quartz outside"), (body, "Notes")] {
                w.put_thing(Thing::new(id, space, Kind::Room, name.into(), w.now))?;
            }
            let words = |text: &str| Body::Words { text: text.into(), done: true };
            for id in [named, body] {
                w.add(id, ItemId::new(), None, words("first quartz"))?;
                w.add(id, ItemId::new(), None, words("second quartz"))?;
            }
            w.add(body, latest, None, words("last **quartz**"))?;
            for _ in 0..1_000 {
                w.add(outside, ItemId::new(), None, words("outside quartz"))?;
            }
            Ok(())
        })
        .unwrap();
    store.indexes(1).unwrap();
    let mut finder = store.finder().unwrap();
    let mut ids = HashMap::from([(named, ()), (body, ())]);
    let count = Arc::new(AtomicU64::new(0));
    let each = count.clone();
    finder
        .0
        .progress_handler(
            1,
            Some(move || {
                each.fetch_add(1, Ordering::Relaxed);
                false
            }),
        )
        .unwrap();
    let scan = |text: &str, limit, after, ids: &HashMap<ThingId, ()>| {
        finder.find_after(text, limit, after, |id| ids.contains_key(&id))
    };
    let expected = scan("quartz", 9, 0, &ids).unwrap();
    assert_eq!(expected.iter().map(|f| (f.thing, f.item)).collect::<Vec<_>>(), [(named, None), (body, Some(latest))]);
    count.store(0, Ordering::Relaxed);
    assert_eq!(scan("quartz", 9, 0, &ids).unwrap(), expected);
    let full = count.swap(0, Ordering::Relaxed);
    assert_eq!(finder.show("quartz", &finder.find_among("quartz", 9, 0, &ids).unwrap()).unwrap(), expected);
    count.store(0, Ordering::Relaxed);
    assert_eq!(finder.show("quartz", &finder.find_among("quartz", 9, 0, &ids).unwrap()).unwrap(), expected);
    let small = count.load(Ordering::Relaxed);
    eprintln!("SQLite steps for identical results in two threads, {full} full and {small} bounded");
    assert!(small > 0 && small * 2 < full, "{small} steps among two threads, {full} in the whole file");

    for size in [2, 3, 4, 7, 8, 9, 18] {
        ids.extend((ids.len()..size).map(|_| (ThingId::new(), ())));
        for after in [0, 1, 2, 3, u64::MAX] {
            for limit in [0, 1, 9] {
                assert_eq!(
                    finder.show("quar", &finder.find_among("quar", limit, after, &ids).unwrap()).unwrap(),
                    scan("quar", limit, after, &ids).unwrap()
                );
            }
        }
    }
}

/// So many pages of the big file were written since the last time that this was asked.
fn pages(store: &Store) -> i32 {
    let (mut now, mut most) = (0, 0);
    let what = rusqlite::ffi::SQLITE_DBSTATUS_CACHE_WRITE;
    // SAFETY: the connection is open, and it only fills in two numbers.
    unsafe { rusqlite::ffi::sqlite3_db_status(store.db.handle(), what, &raw mut now, &raw mut most, 1) };
    now
}

/// Agents write a few hundred times a minute each, and the disk gets whole pages of 4 KB. So a change costs the pages of what
/// changed and of its item's place among the changes of its talk, and no other.
#[test]
fn a_step_writes_only_the_pages_of_what_changed() {
    let folder = tempfile::tempdir().unwrap();
    let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
    let thing = Thing::new(ThingId::new(), WorkspaceId::new(), Kind::Room, "One".into(), 1);
    let (id, call) = (thing.id, ItemId::new());
    let body = |target: &str| Body::Call(Call { target: target.into(), ..Call::default() });
    let begins = |w: &mut crate::Write| {
        w.put_thing(thing)?;
        w.add(id, call, None, body("")).map(drop)
    };
    store.write(Keep::Soon, begins).unwrap();
    pages(&store);
    let mut each = vec![];
    for n in 0..200 {
        let step = |w: &mut crate::Write| {
            w.change_thing(id, |it| it.line = format!("Step {n}"))?;
            let mut item = w.item(call)?.unwrap();
            item.body = body(&format!("part {n}"));
            w.put_item(item)
        };
        store.write(Keep::Soon, step).unwrap();
        each.push(pages(&store));
    }
    each.sort_unstable();
    assert_eq!(each[100], 3, "its row, its item, and where that stands among the changes of its talk: {each:?}");
}

/// Each answer wrote its words into the index of the search by itself, and that was half of its pages, in a large index more. They
/// can wait for the next answers, or for who searches.
#[test]
fn an_answer_writes_no_page_of_the_index() {
    let folder = tempfile::tempdir().unwrap();
    let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
    let thing = Thing::new(ThingId::new(), WorkspaceId::new(), Kind::Room, "One".into(), 1);
    let id = thing.id;
    store.write(Keep::Soon, |w| w.put_thing(thing)).unwrap();
    pages(&store);
    let mut each = vec![];
    for n in 0..200 {
        let body = Body::Words { text: format!("Part {n} is done, and its test is green."), done: true };
        store.write(Keep::Soon, |w| w.add(id, ItemId::new(), None, body)).unwrap();
        each.push(pages(&store));
    }
    each.sort_unstable();
    assert_eq!(each[100], 5, "itself, its name, its place among the changes, the counter, and that it waits: {each:?}");
}

/// Until a page of it waits it does nothing, and then all of them go in with hardly more pages than one. What is long goes in with
/// the answer itself, as it would fill a page alone.
#[test]
fn answers_go_into_the_index_together() {
    let folder = tempfile::tempdir().unwrap();
    let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
    let thing = Thing::new(ThingId::new(), WorkspaceId::new(), Kind::Room, "One".into(), 1);
    let id = thing.id;
    store.write(Keep::Soon, |w| w.put_thing(thing)).unwrap();
    let mut all = vec![];
    for n in 1..=320 {
        let body = Body::Words { text: format!("Part {n} is done, and its test is green."), done: true };
        store.write(Keep::Soon, |w| w.add(id, ItemId::new(), None, body)).unwrap();
        pages(&store);
        store.indexes(crate::PAGE).unwrap();
        let wrote = pages(&store);
        assert_eq!(wrote > 0, n % 16 == 0, "{wrote} pages after {n}");
        all.extend((wrote > 0).then_some(wrote));
    }
    all.sort_unstable();
    assert!(all.len() == 20 && all[10] <= 10, "for sixteen: {all:?}");
    let body = Body::Words { text: "This one is long. ".repeat(300), done: true };
    store.write(Keep::Soon, |w| w.add(id, ItemId::new(), None, body)).unwrap();
    pages(&store);
    store.indexes(1).unwrap();
    assert_eq!(pages(&store), 0, "the long one waited");
}

/// What waits is written again with each text that comes to it. A second page of the file would be made, written and cleared again
/// every few texts, and then an answer of a few hundred words costs more than when it goes in at once.
#[test]
fn what_waits_for_the_index_stays_in_one_page_of_the_file() {
    let folder = tempfile::tempdir().unwrap();
    let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
    let thing = Thing::new(ThingId::new(), WorkspaceId::new(), Kind::Room, "One".into(), 1);
    let id = thing.id;
    store.write(Keep::Soon, |w| w.put_thing(thing)).unwrap();
    for n in 0..1_200 {
        // Of every length, one after the other and in a colourful row, up to more than two of these pages.
        let length = if n < 600 { n * 17 } else { n * 7_919 % 5_000 };
        let body = Body::Words { text: "a".repeat(length), done: true };
        store.write(Keep::Soon, |w| w.add(id, ItemId::new(), None, body)).unwrap();
        let pages = "SELECT count(*) FROM dbstat WHERE name = 'words_wait'";
        let pages: i64 = store.db.query_row(pages, [], |r| r.get(0)).unwrap();
        assert_eq!(pages, 1, "text {n} of {length} letters");
        store.indexes(crate::PAGE).unwrap();
    }
}

/// Each step of an agent changes the row of its session a few times.
#[test]
fn a_session_that_changes_is_looked_up_once() {
    let folder = tempfile::tempdir().unwrap();
    let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
    let thing = Thing::new(ThingId::new(), WorkspaceId::new(), Kind::Room, "One".into(), 1);
    let id = thing.id;
    store.write(Keep::Soon, |w| w.put_thing(thing)).unwrap();
    let looks = |store: &Store| {
        let look = store.db.prepare_cached("SELECT json FROM rows WHERE id = ?").unwrap();
        look.reset_status(rusqlite::StatementStatus::Run)
    };
    looks(&store);
    store.write(Keep::Soon, |w| w.change_thing(id, |it| it.line = "Reads the till".into())).unwrap();
    assert_eq!(looks(&store), 1);
}

/// The engine starts again while a window stands open. That has all up to the end of the last run, and waits for the answer.
#[test]
fn who_has_all_up_to_the_end_of_the_last_run_costs_no_look_at_every_row() {
    let folder = tempfile::tempdir().unwrap();
    let steps = [20, 600].map(|many| {
        let file = folder.path().join(format!("{many}.db"));
        let mut store = Store::open(&file).unwrap();
        let new = |n: usize| Thing::new(ThingId::new(), WorkspaceId::new(), Kind::Room, format!("{n}"), 1);
        store.write(Keep::Soon, |w| (0..many).try_for_each(|n| w.put_thing(new(n)))).unwrap();
        let had = Since { start: store.start(), rev: store.rev(), half: None, tail: None };
        drop(store);
        let mut store = Store::open(&file).unwrap();
        let changed = new(many);
        store.write(Keep::Soon, |w| w.put_thing(changed.clone())).unwrap();
        let since = store.from(Some(had)).unwrap();
        let count = Arc::new(AtomicU64::new(0));
        let each = count.clone();
        let tick = move || {
            each.fetch_add(1, Ordering::Relaxed);
            false
        };
        store.db.progress_handler(1, Some(tick)).unwrap();
        let news = store.rows(since).unwrap();
        store.db.progress_handler(0, None::<fn() -> bool>).unwrap();
        assert!(matches!(&news[..], [Row::Thing(it)] if it.id == changed.id), "{news:?}");
        count.load(Ordering::Relaxed)
    });
    assert!(steps[0] > 0 && steps[1] < 2 * steps[0], "steps with 20 rows and with 600: {steps:?}");
}

/// A window that was away hears of each row that changed since, in the order of the changes, and of no other: after a moment,
/// and from before this start. The same as a look at every row says.
#[test]
fn what_changed_since_is_the_same_as_a_look_at_every_row_says() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("nova.db");
    let mut store = Store::open(&file).unwrap();
    let mut ids: Vec<_> = (0..30).map(|_| ThingId::new()).collect();
    let (mut drafts, mut heard, mut luck) = (vec![], 0, 7u64);
    let mut to = |most: usize| {
        luck = luck.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (luck >> 33) as usize % most
    };
    for round in 0..600 {
        let (places, does) = ([to(30), to(30)], to(12));
        let new = |id, n: usize| Thing::new(id, WorkspaceId::new(), Kind::Room, format!("{n}"), 1);
        let some = store.write(Keep::Soon, |w| {
            for place in places {
                match does {
                    0 if w.thing(ids[place])?.is_some() => w.delete_thing(ids[place])?,
                    1 => {
                        let mut it = Decision::new(DecisionId::new(), "test", "Open", "Read", w.now);
                        it.state = if round % 2 == 0 { Decided::Open } else { Decided::Passed { at: w.now } };
                        w.put_decision(it)?;
                    }
                    2 | 3 => {
                        let (id, thing) = (DraftId::new(), ids[place]);
                        drafts.push(id);
                        w.put_draft(Draft { id, rev: 0, thing, on: "Here".into(), text: "Half a".into(), at: 1 })?;
                    }
                    4 if !drafts.is_empty() => w.delete_draft(drafts[place % drafts.len()])?,
                    _ => w.put_thing(new(ids[place], round))?,
                }
            }
            Ok(())
        });
        // What is gone never comes back under its old number.
        if some.is_err() || does == 0 {
            for place in places {
                ids[place] = ThingId::new();
            }
        }
        if round % 200 == 199 {
            drop(store);
            store = Store::open(&file).unwrap();
        }
        let now = store.rev();
        for since in [0, 1, now.saturating_sub(40), now.saturating_sub(5), now.saturating_sub(1), now] {
            let all = "SELECT json FROM rows NOT INDEXED WHERE rev > ? ORDER BY rev, key";
            let mut all = store.db.prepare_cached(all).unwrap();
            let mut all: Vec<Row> = all.query_map([since], crate::column).unwrap().map(Result::unwrap).collect();
            all.retain(|it| since > 0 || !matches!(it, Row::Gone(_)));
            assert_eq!(store.rows(since).unwrap(), all, "since {since} of {now}");
            heard += all.len();
        }
    }
    assert!(heard > 10_000, "{heard}");
}

/// Whatever stands in the file, a start goes on behind it, and a window that has all of it gets nothing twice.
#[test]
fn a_start_goes_on_behind_the_last_change_whatever_it_was() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("nova.db");
    let mut store = Store::open(&file).unwrap();
    let mut thing = Thing::new(ThingId::new(), WorkspaceId::new(), Kind::Room, "One".into(), 1);
    store.write(Keep::Soon, |w| w.put_thing(thing.clone())).unwrap();
    for round in 0..4 {
        for n in 0..50 {
            thing.line = format!("{round} {n}");
            store.write(Keep::Soon, |w| w.put_thing(thing.clone())).unwrap();
        }
        // The last change is one of a talk alone in every other round.
        if round % 2 == 0 {
            let said = Body::Words { text: "One more".into(), done: true };
            store.write(Keep::Soon, |w| w.add(thing.id, ItemId::new(), None, said).map(drop)).unwrap();
        }
        let since = Since { start: store.start(), rev: store.rev(), half: None, tail: None };
        drop(store);
        store = Store::open(&file).unwrap();
        assert!(store.rev() > since.rev, "{} after {}", store.rev(), since.rev);
        assert_eq!(store.from(Some(since)).unwrap(), since.rev, "it is from this file's past");
        assert!(store.rows(since.rev).unwrap().is_empty());
        let ahead = Since { rev: since.rev + 1, ..since };
        assert_eq!(store.from(Some(ahead)).unwrap(), 0, "nobody was given that in the last start");
    }
}

/// How sure the last write was must not count for the words: they come once a second, and each would wait for the disk.
#[test]
fn words_that_stream_never_wait_for_the_disk() {
    let folder = tempfile::tempdir().unwrap();
    let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
    let waits = |s: &Store| s.db.pragma_query_value(None, "synchronous", |r| r.get::<_, i64>(0)).unwrap() == 2;
    let body = Body::Words { text: String::new(), done: false };
    let thing = Thing::new(ThingId::new(), WorkspaceId::new(), Kind::Room, "One".into(), 1);
    let begins = |w: &mut crate::Write| {
        w.put_thing(thing.clone())?;
        Ok(w.add(thing.id, ItemId::new(), None, body)?.id)
    };
    let item = store.write(Keep::Disk, begins).unwrap().0;
    assert!(waits(&store));
    store.grow(item, "more").unwrap();
    store.save_words().unwrap();
    assert!(!waits(&store));
    store.write(Keep::Disk, |_| Ok(())).unwrap();
    assert!(waits(&store), "what has to be sure is as sure as before");
}

/// The index says what a look at every row would say, whatever happened to them.
#[test]
fn who_started_what_is_the_same_with_and_without_the_index() {
    let folder = tempfile::tempdir().unwrap();
    let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
    let mut ids: Vec<_> = (0..40).map(|_| ThingId::new()).collect();
    let mut luck = 7u64;
    let mut to = |most: usize| {
        luck = luck.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (luck >> 33) as usize % most
    };
    let (mut started, mut copied) = (0, 0);
    for _ in 0..1_000 {
        let (place, by, does) = (to(40), to(6), to(8));
        let (at, from) = (ids[place], ids[by]);
        store
            .write(Keep::Soon, |w| {
                if does == 0 {
                    return if w.thing(at)?.is_some() { w.delete_thing(at) } else { Ok(()) };
                }
                let new = || Thing::new(at, WorkspaceId::new(), Kind::Room, "One".into(), 1);
                let mut it = w.thing(at)?.unwrap_or_else(new);
                match does {
                    1 | 2 | 3 => it.from = Some(from),
                    4 => it.from = None,
                    5 => it.copy = Some(Default::default()),
                    6 => it.copy = None,
                    _ => it.touched += 1,
                }
                w.put_thing(it)
            })
            .unwrap();
        // What was deleted never comes back under its old number.
        if does == 0 {
            ids[place] = ThingId::new();
        }
        store
            .write(Keep::Soon, |w| {
                let slow = |w: &crate::Write, so: &dyn Fn(&Thing) -> bool| {
                    let mut all =
                        w.found::<Thing>("SELECT json FROM rows NOT INDEXED WHERE json LIKE '{\"thing\"%'", [])?;
                    all.retain(so);
                    crate::Result::Ok(all)
                };
                let (own, theirs) = (w.started_by(from)?, slow(w, &|it| it.from == Some(from))?);
                assert_eq!(own, theirs);
                let (own_copies, copies) = (w.copied()?, slow(w, &|it| it.copy.is_some())?);
                assert_eq!(own_copies, copies);
                (started, copied) = (started + own.len(), copied + copies.len());
                Ok(())
            })
            .unwrap();
    }
    assert!(started > 100 && copied > 100, "there was something to compare: {started} {copied}");
}
