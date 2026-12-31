//! The file keeps what it was given, once, and says plainly when it cannot.
#![allow(clippy::unwrap_used)]

use nova_model::{
    health::{Spending, Tokens},
    prices::{Price, Prices},
    *,
};
use nova_store::{Error, Keep, Store, no};
use std::path::PathBuf;

/// A folder that is deleted at the end, and the file in it.
struct Place(tempfile::TempDir, PathBuf);

fn place() -> Place {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("nova.db");
    Place(folder, file)
}

fn thread(store: &mut Store, name: &str) -> ThingId {
    let (thing, _) = store
        .write(Keep::Soon, |w| {
            let thing = Thing::new(ThingId::new(), WorkspaceId::new(), Kind::Thread { pick: None }, name.into(), w.now);
            w.put_thing(thing.clone())?;
            Ok(thing.id)
        })
        .unwrap();
    thing
}

fn words(store: &mut Store, thing: ThingId, text: &str, done: bool) -> ItemId {
    let body = Body::Words { text: text.into(), done };
    store.write(Keep::Soon, |w| Ok(w.add(thing, ItemId::new(), None, body)?.id)).unwrap().0
}

fn text(item: &Item) -> &str {
    match &item.body {
        Body::Words { text, .. } => text,
        other => panic!("not words: {other:?}"),
    }
}

/// It is kept with the row, so it is there after a restart and on every other computer.
#[test]
fn a_row_keeps_when_it_was_settled_whatever_happens_in_it_then() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let one = thread(&mut store, "a");
    let does = |store: &mut Store, does: fn(&mut Thing)| {
        std::thread::sleep(std::time::Duration::from_millis(3));
        store.write(Keep::Soon, |w| w.change_thing(one, does)).unwrap();
        store.write(Keep::Soon, |w| w.thing(one)).unwrap().0.unwrap()
    };
    let first = does(&mut store, |it| it.settle(true)).settled_at.expect("when it was put away");
    assert_eq!(does(&mut store, |it| it.settle(true)).settled_at, Some(first), "it was settled already");
    let late = does(&mut store, |it| (it.touched, it.line) = (it.touched + 9_000, "A helper is done".into()));
    assert_eq!((late.settled_at, late.put_away()), (Some(first), first));
    drop(store);
    let mut store = Store::open(&file).unwrap();
    assert_eq!(does(&mut store, |_| ()).settled_at, Some(first), "after a restart");
    let back = does(&mut store, |it| it.settle(false));
    assert_eq!((back.settled_at, back.put_away()), (None, back.touched));
    assert!(does(&mut store, |it| it.settle(true)).settled_at.unwrap() > first, "the last press counts");
}

/// It was put away before anybody wrote down when.
#[test]
fn one_that_was_settled_before_stays_where_it_stood() {
    let now = |it: &mut Thing| (it.settled, it.touched) = (true, 5);
    let mut it = Thing::new(ThingId::new(), WorkspaceId::new(), Kind::Thread { pick: None }, "a".into(), 1);
    now(&mut it);
    let before = it.clone();
    it.line = "Another word".into();
    it.was_settled(Some(&before), 100);
    assert_eq!((it.settled_at, it.put_away()), (None, 5));
    it.touched = 50;
    it.was_settled(Some(&before), 100);
    assert_eq!(it.put_away(), 5);
    // The same through the file, when only its name changes.
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    store.write(Keep::Soon, |w| w.put_thing(before.clone())).unwrap();
    store.write(Keep::Soon, |w| w.change_thing(before.id, |it| it.name = "b".into())).unwrap();
    let it = store.write(Keep::Soon, |w| w.thing(before.id)).unwrap().0.unwrap();
    assert_eq!((&*it.name, it.settled_at, it.put_away()), ("b", None, 5));
}

#[test]
fn what_changed_after_a_rev_is_what_a_window_that_was_away_gets() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let (a, b, c) = (thread(&mut store, "a"), thread(&mut store, "b"), thread(&mut store, "c"));
    let since = store.rev();
    store
        .write(Keep::Soon, |w| {
            let mut thing = w.thing(a)?.unwrap();
            thing.name = "a again".into();
            w.put_thing(thing)
        })
        .unwrap();
    store.write(Keep::Soon, |w| w.delete_thing(c)).unwrap();

    let rows = store.rows(since).unwrap();
    assert!(matches!(&rows[..], [Row::Thing(t), Row::Gone(Gone::Thing(gone))] if t.name == "a again" && *gone == c));
    let all = store.rows(0).unwrap();
    assert!(matches!(&all[..], [Row::Thing(first), Row::Thing(last)] if first.id == b && last.id == a), "{all:?}");
}

#[test]
fn an_act_works_once_and_the_same_id_with_other_content_is_refused() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let thing = thread(&mut store, "one");
    let act = Do { id: ActId::new(), act: Act::Rename { id: thing, name: "two".into() } };
    let mut done = 0;
    let mut count = || {
        done += 1;
        Ok(done)
    };
    for _ in 0..2 {
        let (outcome, _) = store.act(&act, |_| count()).unwrap();
        assert_eq!(outcome, Outcome::Ok);
    }
    drop(store);
    let mut store = Store::open(&file).unwrap();
    assert_eq!(store.act(&act, |_| count()).unwrap().0, Outcome::Ok);

    let other = Do { act: Act::Rename { id: thing, name: "three".into() }, ..act };
    let (outcome, news) = store.act(&other, |_| count()).unwrap();
    assert!(matches!(outcome, Outcome::No(No { code: NoCode::Clash, .. })));
    assert!(news.is_none() && done == 1);
}

#[test]
fn starting_an_older_message_does_not_count_as_sending_a_new_draft() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let thing = thread(&mut store, "a");
    let id = DraftId::of(thing, uuid::Uuid::from_u128(1));
    let message = |sent| {
        Body::Said(Said {
            by: Who::Me,
            text: "Check the hours".into(),
            files: vec![],
            pick: None,
            sent,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        })
    };
    let before = store.rev();
    let (mut old, _) = store.write(Keep::Soon, |w| w.add(thing, ItemId::new(), None, message(Sent::Waiting))).unwrap();
    store
        .write(Keep::Soon, |w| {
            w.put_draft(Draft { id, rev: 0, thing, on: "Desk".into(), text: "Check".into(), at: w.now })
        })
        .unwrap();
    let floor = store.rev();

    // A file from before message_revs already has both the message and the newer draft.
    drop(store);
    rusqlite::Connection::open(&file).unwrap().execute("DROP TABLE message_revs", []).unwrap();
    let mut store = Store::open(&file).unwrap();
    let first_revs = || {
        let db = rusqlite::Connection::open(&file).unwrap();
        let mut query = db.prepare("SELECT first_rev FROM message_revs ORDER BY first_rev").unwrap();
        query.query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<Vec<Rev>>>().unwrap()
    };
    assert!(first_revs().is_empty());
    store
        .write(Keep::Soon, |w| {
            assert_eq!(w.drafts(thing)?[0].rev, floor);
            assert!(w.sent_draft_after(thing, before, "Check the")?);
            assert!(!w.sent_draft_after(thing, old.rev, "Check the")?);
            assert_eq!(w.mine_after(thing, before)?, [(old.id, old.n, "Check the hours".to_owned())]);
            assert!(w.mine_after(thing, old.rev)?.is_empty());
            Ok(())
        })
        .unwrap();

    let waiting = old.clone();
    old.run = Some(RunId::new());
    old.body = message(Sent::Starting);
    let unchanged = store.rev();
    let refused = store.write(Keep::Soon, |w| -> Result<(), Error> {
        w.put_item(old.clone())?;
        Err(no(NoCode::Late, "Too late.").into())
    });
    assert!(matches!(refused, Err(Error::No(No { code: NoCode::Late, .. }))));
    assert_eq!(store.rev(), unchanged);
    assert_eq!(store.write(Keep::Soon, |w| w.item(old.id)).unwrap().0.as_ref(), Some(&waiting));
    assert!(first_revs().is_empty());

    store.write(Keep::Soon, |w| w.put_item(old.clone())).unwrap();
    assert_eq!(first_revs(), [waiting.rev]);
    store
        .write(Keep::Soon, |w| {
            let starting = w.item(old.id)?.unwrap();
            assert_eq!(starting.body, old.body);
            assert!(starting.rev > floor);
            assert!(!w.sent_draft_after(thing, floor, "Check the")?);
            w.delete_draft(id)
        })
        .unwrap();
    old.body = message(Sent::Taken);
    store.write(Keep::Soon, |w| w.put_item(old)).unwrap();
    drop(store);

    let mut store = Store::open(&file).unwrap();
    assert_eq!(first_revs(), [waiting.rev]);
    let other = thread(&mut store, "other");
    let (mut second, _) =
        store.write(Keep::Soon, |w| w.add(other, ItemId::new(), None, message(Sent::Waiting))).unwrap();
    let second_rev = second.rev;
    second.body = message(Sent::Taken);
    store.write(Keep::Soon, |w| w.put_item(second)).unwrap();
    assert_eq!(first_revs(), [waiting.rev, second_rev]);
    store.write(Keep::Soon, |w| w.delete_thing(other)).unwrap();
    while store.clear().unwrap() {}
    assert_eq!(first_revs(), [waiting.rev]);

    store
        .write(Keep::Soon, |w| {
            assert_eq!(w.item(waiting.id)?.unwrap().body, message(Sent::Taken));
            let edit = DoDraft {
                thing,
                draft: id,
                on: "Desk".into(),
                text: "Check the".into(),
                again: true,
                over: vec![(id, floor)],
                last: None,
            };
            assert!(w.sent_draft_after(thing, before, &edit.text)?);
            let all = w.drafts(thing)?;
            assert!(all.is_empty());
            let sent = w.sent_draft_after(thing, floor, &edit.text)?;
            let recovered = edit.does(&all, || sent, w.now);
            assert_eq!(recovered.put.as_ref().map(|it| &it.text), Some(&edit.text));
            assert!(w.mine_after(thing, floor)?.is_empty());

            w.add(thing, ItemId::new(), None, message(Sent::Waiting))?;
            let sent = w.sent_draft_after(thing, floor, &edit.text)?;
            assert!(edit.does(&all, || sent, w.now).put.is_none());
            assert_eq!(w.mine_after(thing, floor)?.len(), 1);
            Ok(())
        })
        .unwrap();
}

fn check_rewritten_draft(legacy: bool, witness: bool) {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let thing = thread(&mut store, "a");
    let draft = DraftId::of(thing, uuid::Uuid::from_u128(1));
    let message = |sent| {
        Body::Said(Said {
            by: Who::Me,
            text: "Check the hours".into(),
            files: vec![],
            pick: Some(Pick { agent: "pretend".into(), model: None, effort: None }),
            sent,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        })
    };
    let (mut old, _) = store.write(Keep::Soon, |w| w.add(thing, ItemId::new(), None, message(Sent::Waiting))).unwrap();
    if witness {
        // An item further down this thread already existed when the draft was saved.
        words(&mut store, thing, "Other words", true);
    }
    store
        .write(Keep::Soon, |w| {
            w.put_draft(Draft { id: draft, rev: 0, thing, on: "Desk".into(), text: "Check".into(), at: w.now })
        })
        .unwrap();
    let floor = store.rev();
    store.write(Keep::Soon, |w| w.delete_draft(draft)).unwrap();
    old.run = Some(RunId::new());
    old.body = message(Sent::Starting);
    store.write(Keep::Soon, |w| w.put_item(old.clone())).unwrap();
    assert!(old.rev < floor && floor < store.rev());
    drop(store);
    if legacy {
        // The old writer had already changed the status before the first upgrade.
        rusqlite::Connection::open(&file).unwrap().execute("DROP TABLE message_revs", []).unwrap();
    }

    let edit = DoDraft {
        thing,
        draft,
        on: "Desk".into(),
        text: "Check the".into(),
        again: true,
        over: vec![(draft, floor)],
        last: None,
    };
    let recover = |w: &mut nova_store::Write<'_>| -> nova_store::Result<_> {
        let all = w.drafts(thing)?;
        assert!(all.is_empty());
        let sent = w.sent_draft_after(thing, floor, &edit.text)?;
        Ok(edit.does(&all, || sent, w.now).put.map(|d| d.text))
    };
    let mut store = Store::open(&file).unwrap();
    let (first, _) = store.write(Keep::Soon, recover).unwrap();
    store
        .write(Keep::Soon, |w| {
            let mut started = w.item(old.id)?.unwrap();
            assert!(started.rev > floor);
            started.body = message(Sent::Taken);
            w.put_item(started)
        })
        .unwrap();
    drop(store);
    let mut store = Store::open(&file).unwrap();
    let (second, _) = store.write(Keep::Soon, recover).unwrap();
    let (mut new, _) = store.write(Keep::Soon, |w| w.add(thing, ItemId::new(), None, message(Sent::Waiting))).unwrap();
    assert_eq!(store.write(Keep::Soon, recover).unwrap().0, None, "a later send settles the edit");
    new.run = Some(RunId::new());
    new.body = message(Sent::Starting);
    store.write(Keep::Soon, |w| w.put_item(new)).unwrap();
    assert_eq!(store.write(Keep::Soon, recover).unwrap().0, None, "also after it starts");
    assert_eq!(first.as_ref(), Some(&edit.text), "first open, legacy={legacy}, witness={witness}");
    assert_eq!(second.as_ref(), Some(&edit.text), "another rewrite and restart");
}

#[test]
fn a_later_item_proves_the_legacy_message_predates_the_draft() {
    check_rewritten_draft(true, true);
}

#[test]
fn an_uncertain_legacy_send_does_not_discard_an_unsent_edit() {
    check_rewritten_draft(false, false);
    check_rewritten_draft(true, false);
}

#[test]
fn a_plain_message_to_people_in_a_shared_thread_counts_on_first_upgrade() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let thing = thread(&mut store, "shared");
    let floor = store.rev();
    // rooms::say stores a plain owner message directly as Taken, even in a Thread.
    let body = Body::Said(Said {
        by: Who::Me,
        text: "Check the hours".into(),
        files: vec![],
        pick: None,
        sent: Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    });
    let (item, _) = store.write(Keep::Soon, |w| w.add(thing, ItemId::new(), None, body)).unwrap();
    drop(store);
    rusqlite::Connection::open(&file).unwrap().execute("DROP TABLE message_revs", []).unwrap();
    let mut store = Store::open(&file).unwrap();
    store
        .write(Keep::Soon, |w| {
            assert!(!w.sent_draft_after(thing, item.rev, "Check")?);
            assert!(w.sent_draft_after(thing, floor, "Check")?);
            assert_eq!(w.mine_after(thing, floor)?, [(item.id, item.n, "Check the hours".to_owned())]);
            Ok(())
        })
        .unwrap();
}

#[test]
fn rewriting_the_next_message_cannot_turn_a_legacy_pick_change_into_a_send() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let thing = thread(&mut store, "a");
    let message = |text: &str, agent: &str, sent| {
        Body::Said(Said {
            by: Who::Me,
            text: text.into(),
            files: vec![],
            pick: Some(Pick { agent: agent.into(), model: None, effort: None }),
            sent,
            answers: vec![],
            left_out: false,
            chosen: vec![],
        })
    };
    let (mut first, _) = store
        .write(Keep::Soon, |w| w.add(thing, ItemId::new(), None, message("Check the hours", "a", Sent::Waiting)))
        .unwrap();
    let (mut next, _) =
        store.write(Keep::Soon, |w| w.add(thing, ItemId::new(), None, message("Other", "b", Sent::Waiting))).unwrap();
    words(&mut store, thing, "A second witness", true);
    let floor = store.rev();
    // turn::waits_for changes the pick in place, keeping Waiting and no run.
    first.body = message("Check the hours", "b", Sent::Waiting);
    store.write(Keep::Soon, |w| w.put_item(first.clone())).unwrap();
    drop(store);
    rusqlite::Connection::open(&file).unwrap().execute("DROP TABLE message_revs", []).unwrap();
    let mut store = Store::open(&file).unwrap();
    let sent = |w: &mut nova_store::Write<'_>| w.sent_draft_after(thing, floor, "Check");
    assert!(!store.write(Keep::Soon, sent).unwrap().0);
    next.body = message("Other", "b", Sent::TakenBack);
    store.write(Keep::Soon, |w| w.put_item(next)).unwrap();
    let after = store.write(Keep::Soon, sent).unwrap().0;
    first.run = Some(RunId::new());
    first.body = message("Check the hours", "b", Sent::Starting);
    store.write(Keep::Soon, |w| w.put_item(first)).unwrap();
    drop(store);
    let mut store = Store::open(&file).unwrap();
    let reopened = store.write(Keep::Soon, sent).unwrap().0;
    assert_eq!((after, reopened), (false, false));
}

fn legacy_message(text: &str, agent: Option<&str>, sent: Sent) -> Body {
    Body::Said(Said {
        by: Who::Me,
        text: text.into(),
        files: vec![],
        pick: agent.map(|agent| Pick { agent: agent.into(), model: None, effort: None }),
        sent,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    })
}

fn save_draft(store: &mut Store, thing: ThingId) -> Rev {
    let id = DraftId::of(thing, uuid::Uuid::from_u128(1));
    store
        .write(Keep::Soon, |w| {
            w.put_draft(Draft { id, rev: 0, thing, on: "Desk".into(), text: "Check".into(), at: w.now })
        })
        .unwrap();
    store.rev()
}

fn first_upgrade(store: Store, file: &std::path::Path) -> Store {
    drop(store);
    rusqlite::Connection::open(file).unwrap().execute("DROP TABLE message_revs", []).unwrap();
    Store::open(file).unwrap()
}

#[test]
fn a_witness_beyond_two_waiting_messages_dates_the_whole_queue_on_first_upgrade() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let thing = thread(&mut store, "queue");
    for text in ["Check the hours", "Other", "Last"] {
        let body = legacy_message(text, Some("a"), Sent::Waiting);
        store.write(Keep::Soon, |w| w.add(thing, ItemId::new(), None, body)).unwrap();
    }
    words(&mut store, thing, "Already here", true);
    let floor = save_draft(&mut store, thing);
    // As in turn::waits_for, all three picks change in one write, leaving the messages waiting.
    store
        .write(Keep::Soon, |w| {
            let queued = w.unfinished(thing)?;
            assert_eq!(queued.len(), 3);
            for mut item in queued {
                let Body::Said(said) = &mut item.body else { panic!("expected a message") };
                said.pick.as_mut().unwrap().agent = "b".into();
                w.put_item(item)?;
            }
            Ok(())
        })
        .unwrap();
    let changed = store.rev();
    assert!(changed > floor);
    let mut store = first_upgrade(store, &file);
    let later = |w: &mut nova_store::Write<'_>| -> nova_store::Result<_> {
        Ok((w.sent_draft_after(thing, floor, "Check")?, w.mine_after(thing, floor)?.len()))
    };
    let first = store.write(Keep::Soon, later).unwrap().0;
    store
        .write(Keep::Soon, |w| {
            let queued = w.unfinished(thing)?;
            assert_eq!(queued.len(), 3);
            for mut item in queued {
                assert_eq!(item.rev, changed);
                let Body::Said(said) = &mut item.body else { panic!("expected a message") };
                said.sent = Sent::NotSent;
                w.put_item(item)?;
            }
            Ok(())
        })
        .unwrap();
    let after = store.write(Keep::Soon, later).unwrap().0;
    drop(store);
    let mut store = Store::open(&file).unwrap();
    let reopened = store.write(Keep::Soon, later).unwrap().0;
    assert_eq!([first, after, reopened], [(false, 0); 3]);
}

#[test]
fn an_unsure_agent_call_does_not_hide_a_plain_shared_message_on_first_upgrade() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let thing = thread(&mut store, "shared");
    let floor = save_draft(&mut store, thing);
    let plain = legacy_message("Check the hours", None, Sent::Taken);
    let (message, _) = store.write(Keep::Soon, |w| w.add(thing, ItemId::new(), None, plain)).unwrap();
    let call = legacy_message("@pretend Help", Some("pretend"), Sent::Waiting);
    let (mut call, _) = store.write(Keep::Soon, |w| w.add(thing, ItemId::new(), None, call)).unwrap();
    call.run = Some(RunId::new());
    call.body = legacy_message("@pretend Help", Some("pretend"), Sent::Starting);
    store.write(Keep::Soon, |w| w.put_item(call.clone())).unwrap();
    let mut store = first_upgrade(store, &file);
    let visible = |w: &mut nova_store::Write<'_>| -> nova_store::Result<_> {
        let mine = w.mine_after(thing, floor)?;
        Ok((w.sent_draft_after(thing, floor, "Check")?, mine.iter().any(|m| m.0 == message.id)))
    };
    let first = store.write(Keep::Soon, visible).unwrap().0;
    call.body = legacy_message("@pretend Help", Some("pretend"), Sent::Unsure);
    store.write(Keep::Soon, |w| w.put_item(call)).unwrap();
    let after = store.write(Keep::Soon, visible).unwrap().0;
    drop(store);
    let mut store = Store::open(&file).unwrap();
    let reopened = store.write(Keep::Soon, visible).unwrap().0;
    assert_eq!([first, after, reopened], [(true, true); 3]);
}

#[test]
fn an_untouched_waiting_message_after_the_draft_counts_on_first_upgrade() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let thing = thread(&mut store, "queue");
    let floor = save_draft(&mut store, thing);
    let body = legacy_message("Check the hours", Some("pretend"), Sent::Waiting);
    let (item, _) = store.write(Keep::Soon, |w| w.add(thing, ItemId::new(), None, body)).unwrap();
    let mut store = first_upgrade(store, &file);
    store
        .write(Keep::Soon, |w| {
            assert!(w.sent_draft_after(thing, floor, "Check")?);
            assert!(!w.sent_draft_after(thing, item.rev, "Check")?);
            assert_eq!(w.mine_after(thing, floor)?, [(item.id, item.n, "Check the hours".to_owned())]);
            Ok(())
        })
        .unwrap();
}

fn check_second_upgrade(saved_witness: bool) {
    let Place(_folder, file) = place();
    let thing = ThingId::new();
    // The old opener installed both tables but its temporary view left no row for the pick change at 80.
    let db = rusqlite::Connection::open(&file).unwrap();
    db.execute_batch(
        "PRAGMA user_version = 1;
         CREATE TABLE host (id BLOB NOT NULL, rev INTEGER NOT NULL);
         CREATE TABLE rows (key INTEGER PRIMARY KEY, id BLOB NOT NULL UNIQUE, rev INTEGER NOT NULL, json TEXT NOT NULL);
         CREATE TABLE items (key INTEGER PRIMARY KEY, id BLOB NOT NULL UNIQUE, rev INTEGER NOT NULL,
                             open INTEGER NOT NULL, json TEXT NOT NULL);
         CREATE TABLE legacy_messages (id INTEGER PRIMARY KEY, last INTEGER NOT NULL);
         INSERT INTO legacy_messages VALUES (1, 100);
         CREATE TABLE message_revs (item INTEGER PRIMARY KEY, first_rev INTEGER);",
    )
    .unwrap();
    db.execute("INSERT INTO host VALUES (?, 120)", [HostId::new().0]).unwrap();
    let mut row = Thing::new(thing, WorkspaceId::new(), Kind::Thread { pick: None }, "queue".into(), 1);
    row.rev = 1;
    let json = serde_json::to_string(&Row::Thing(row)).unwrap();
    db.execute("INSERT INTO rows VALUES (1, ?, 1, ?)", rusqlite::params![thing.0, json]).unwrap();
    let add = |n, rev, open: bool, body| {
        let item = Item { id: ItemId::new(), thing, n, rev, at: 1, run: None, stands: None, body };
        let json = serde_json::to_string(&item).unwrap();
        db.execute(
            "INSERT INTO items VALUES ((1 << 32) + ?, ?, ?, ?, ?)",
            rusqlite::params![n, item.id.0, rev, open, json],
        )
        .unwrap();
        item
    };
    let waiting = |text| legacy_message(text, Some("b"), Sent::Waiting);
    let mut old = add(1, 80, true, waiting("Check the hours"));
    if saved_witness {
        // The later message has itself changed since the upgrade. Only its saved revision predates 80.
        add(2, 120, true, waiting("Other"));
        db.execute("INSERT INTO message_revs VALUES ((1 << 32) + 2, 40)", []).unwrap();
    } else {
        add(2, 40, false, Body::Words { text: "Other".into(), done: true });
    }
    let shared = add(3, 85, false, legacy_message("Shared", None, Sent::Taken));
    add(4, 110, true, waiting("Unknown"));
    db.execute("INSERT INTO message_revs VALUES ((1 << 32) + 4, NULL)", []).unwrap();
    let new = add(5, 115, true, waiting("New"));
    drop(db);

    let check = |w: &mut nova_store::Write<'_>| -> nova_store::Result<_> {
        if saved_witness {
            assert!(w.sent_draft_after(thing, 39, "Other")?);
            assert!(!w.sent_draft_after(thing, 40, "Other")?);
        }
        assert!(w.sent_draft_after(thing, 50, "Shared")?);
        assert!(w.sent_draft_after(thing, 50, "New")?);
        assert!(!w.sent_draft_after(thing, 50, "Unknown")?);
        let mine = w.mine_after(thing, 50)?;
        Ok((w.sent_draft_after(thing, 50, "Check")?, mine))
    };
    let mut store = Store::open(&file).unwrap();
    let first = store.write(Keep::Soon, check).unwrap().0;
    old.run = Some(RunId::new());
    old.body = legacy_message("Check the hours", Some("b"), Sent::Starting);
    store.write(Keep::Soon, |w| w.put_item(old)).unwrap();
    let after = store.write(Keep::Soon, check).unwrap().0;
    drop(store);
    let mut store = Store::open(&file).unwrap();
    let reopened = store.write(Keep::Soon, check).unwrap().0;
    for result in [first, after, reopened] {
        assert_eq!(result, (false, vec![(new.id, new.n, "New".into()), (shared.id, shared.n, "Shared".into())]));
    }
}

#[test]
fn a_later_item_still_dates_a_waiting_rewrite_on_second_upgrade() {
    check_second_upgrade(false);
}

#[test]
fn a_saved_first_rev_still_dates_a_waiting_rewrite_on_second_upgrade() {
    check_second_upgrade(true);
}

#[test]
fn malformed_open_json_does_not_block_draft_recovery_in_another_thread() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let broken = thread(&mut store, "broken");
    let good = thread(&mut store, "good");
    for thing in [broken, good] {
        let body = legacy_message("Check the hours", Some("a"), Sent::Waiting);
        let (mut item, _) = store.write(Keep::Soon, |w| w.add(thing, ItemId::new(), None, body)).unwrap();
        words(&mut store, thing, "Already here", true);
        save_draft(&mut store, thing);
        item.body = legacy_message("Check the hours", Some("b"), Sent::Waiting);
        store.write(Keep::Soon, |w| w.put_item(item)).unwrap();
    }
    drop(store);
    let db = rusqlite::Connection::open(&file).unwrap();
    db.execute("DROP TABLE message_revs", []).unwrap();
    let sql = "UPDATE items SET json = '{' WHERE open = 1 AND key >> 32 = (SELECT key FROM rows WHERE id = ?)";
    assert_eq!(db.execute(sql, [broken.0]).unwrap(), 1);
    drop(db);
    let mut store = Store::open(&file).unwrap();
    store
        .write(Keep::Soon, |w| {
            let draft = &w.drafts(good)?[0];
            assert_eq!(draft.text, "Check");
            assert!(!w.sent_draft_after(good, draft.rev, &draft.text)?);
            assert!(w.mine_after(good, draft.rev)?.is_empty());
            Ok(())
        })
        .unwrap();
}

#[test]
fn a_draft_comes_back_in_its_place_and_an_act_with_an_answer_can_be_forgotten() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let thing = thread(&mut store, "a");
    let id = DraftId::of(thing, uuid::Uuid::from_u128(1));
    let put = |w: &mut nova_store::Write| {
        w.put_draft(Draft { id, rev: 0, thing, on: "Laptop".into(), text: "Half a".into(), at: 1 })
    };
    store.write(Keep::Soon, put).unwrap();
    store.write(Keep::Soon, |w| w.delete_draft(id)).unwrap();
    let since = store.rev();
    store.write(Keep::Soon, put).unwrap();
    assert!(matches!(&store.rows(since).unwrap()[..], [Row::Draft(it)] if it.text == "Half a" && it.rev > since));
    let it = Do { id: ActId::new(), act: Act::Seen { id: thing } };
    let mut times = 0;
    for forget in [false, true, false] {
        store
            .act(&it, |_| {
                times += 1;
                Ok(())
            })
            .unwrap();
        if forget {
            store.write(Keep::Soon, |w| w.forget_act(it.id)).unwrap();
        }
    }
    assert_eq!(times, 2, "once, and once more after it was forgotten");
}

#[test]
fn a_refused_act_changes_nothing_and_stays_refused() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let thing = thread(&mut store, "one");
    let act = Do { id: ActId::new(), act: Act::Delete { id: thing } };
    let refuse = |w: &mut nova_store::Write| -> Result<(), Error> {
        w.delete_thing(thing)?;
        Err(no(NoCode::Late, "Too late.").into())
    };
    assert!(matches!(store.act(&act, refuse).unwrap().0, Outcome::No(_)));
    assert_eq!(store.rows(0).unwrap().len(), 1);
    assert!(matches!(store.act(&act, |_| Ok(())).unwrap(), (Outcome::No(_), None)));
}

#[test]
fn words_grow_and_are_all_there_after_a_kill_and_a_restart() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let thing = thread(&mut store, "one");
    let item = words(&mut store, thing, "Hel", false);
    assert_eq!(store.grow(item, "lo, ").unwrap(), Some(3));
    let since = store.rev();
    assert_eq!(store.grow(item, "you").unwrap(), Some(7));

    // Whoever asks gets every word, also one that says it has seen this rev.
    assert_eq!(text(&store.open_thread(thing, since, None, 0).unwrap()[0]), "Hello, you");
    assert_eq!(text(&store.older(thing, 9, 9).unwrap()[0]), "Hello, you");
    let read = || text(&Store::open(&file).unwrap().open_thread(thing, 0, None, 9).unwrap()[0]).to_owned();
    drop(store);
    let pieces = PathBuf::from(format!("{}-words", file.display()));
    let before = std::fs::read(&pieces).unwrap();
    assert_eq!(read(), "Hello, you");
    assert_eq!(read(), "Hello, you");
    // Killed after they came into their row and before they were wiped, and in the middle of writing one more.
    std::fs::write(&pieces, [&before[..], &before[..before.len() / 2 - 3]].concat()).unwrap();
    assert_eq!(read(), "Hello, you");
    // Saved, more, finished: nothing comes twice.
    let mut store = Store::open(&file).unwrap();
    let next = words(&mut store, thing, "One", false);
    store.grow(next, " two").unwrap();
    store.save_words().unwrap();
    store.grow(next, " three").unwrap();
    drop(store);
    let mut store = Store::open(&file).unwrap();
    let newest = |store: &Store| text(&store.older(thing, 9, 1).unwrap()[0]).to_owned();
    assert_eq!(newest(&store), "One two three");
    store
        .write(Keep::Soon, |w| w.add(thing, ItemId::new(), None, Body::Words { text: "end".into(), done: true }))
        .unwrap();
    drop(store);
    assert_eq!(newest(&Store::open(&file).unwrap()), "end");
}

#[test]
fn a_thread_opens_at_its_end_and_gives_older_pages() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let thing = thread(&mut store, "long");
    let other = thread(&mut store, "other");
    let ids: Vec<ItemId> = (1..=30).map(|n| words(&mut store, thing, &n.to_string(), true)).collect();
    words(&mut store, other, "not mine", true);
    let places = |items: &[Item]| items.iter().map(|i| i.n).collect::<Vec<_>>();

    assert_eq!(places(&store.open_thread(thing, 0, None, 3).unwrap()), [28, 29, 30]);
    assert_eq!(places(&store.older(thing, 28, 3).unwrap()), [27, 26, 25]);
    assert_eq!(places(&store.older(thing, 2, 3).unwrap()), [1]);
    let since = store.rev();
    let change = |w: &mut nova_store::Write| {
        let mut item = w.item(ids[4])?.unwrap();
        item.body = Body::Words { text: "5 again".into(), done: true };
        w.put_item(item)
    };
    store.write(Keep::Soon, change).unwrap();
    assert_eq!(places(&store.open_thread(thing, since, None, 3).unwrap()), [5, 28, 29, 30]);
    // A window that has the answer up to a place: what comes behind that, and what changed before it meanwhile.
    let half = |n, rev| Some(Half { n, rev });
    assert_eq!(places(&store.open_thread(thing, 0, half(28, since), 28).unwrap()), [5, 29, 30]);
    assert_eq!(places(&store.open_thread(thing, 0, half(28, since), 3).unwrap()), [5, 29, 30], "also above the page");
    assert_eq!(places(&store.open_thread(thing, 0, half(28, store.rev()), 28).unwrap()), [29, 30]);
    assert_eq!(
        places(&store.open_thread(thing, 0, half(2, since), 3).unwrap()),
        [28, 29, 30],
        "5 never was in its page"
    );
    assert_eq!(places(&store.open_thread(thing, since, half(2, since), 0).unwrap()), [5]);
    let from = |start| Some(Since { start, rev: 0, half: half(28, since), tail: None });
    assert_eq!(store.half(from(store.start())), half(28, since));
    assert_eq!(store.half(from(StartId::new())), None, "another copy of the file may lie there since");
}

#[test]
fn who_missed_far_more_than_a_page_gets_the_newest_and_all_that_changed_of_what_they_have() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let thing = thread(&mut store, "long");
    let ids: Vec<ItemId> = (1..=10).map(|n| words(&mut store, thing, &n.to_string(), true)).collect();
    let since = store.rev();
    let change = |w: &mut nova_store::Write| {
        let mut item = w.item(ids[4])?.unwrap();
        item.body = Body::Words { text: "5 again".into(), done: true };
        w.put_item(item)
    };
    store.write(Keep::Soon, change).unwrap();
    let tail = |n, last| Some(Tail { n, last });
    let half = |n, rev| Some(Half { n, rev });
    let opens = |store: &Store, since, half, tail| -> Vec<u64> {
        store.open_from(thing, since, half, tail, 0).unwrap().iter().map(|i| i.n).collect()
    };
    (11..=16).for_each(|n| _ = words(&mut store, thing, &n.to_string(), true));
    let all: Vec<u64> = [5].into_iter().chain(11..=16).collect();
    assert_eq!(opens(&store, since, None, tail(10, 3)), all, "twice a page is no hole");
    words(&mut store, thing, "17", true);
    assert_eq!(opens(&store, since, None, tail(10, 3)), [5, 15, 16, 17]);
    assert_eq!(opens(&store, since, None, None).len(), 8, "an older window says no tail and bears no hole");
    assert_eq!(opens(&store, since, None, tail(10, 0)).len(), 8, "nor one that takes nothing");
    assert_eq!(opens(&store, 0, None, tail(10, 3)), [0; 0], "what it has is void, and that is for it to find out");
    // Broken off within that answer: before the page, and in it.
    let then = store.rev();
    assert_eq!(opens(&store, since, half(5, then), tail(10, 3)), [15, 16, 17]);
    assert_eq!(opens(&store, since, half(16, then), tail(16, 3)), [17]);
}

/// Nobody knows what it costs.
fn free(_: &str, _: &str) -> Option<Price> {
    None
}

/// What was kept before a turn said whose it is counts where only one agent ever worked, and is no guess elsewhere.
#[test]
fn what_turns_used_is_told_by_agent_model_and_quarter_and_never_guessed() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let (one, both) = (thread(&mut store, "One"), thread(&mut store, "Both"));
    let mut ends = |thing, agent: &str, model: &str, used: Option<u64>| {
        // Most of what goes in was there before.
        let spent = Some(Spent {
            input: used.map(|n| n + 900_000),
            cached: used.map(|_| 900_000),
            output: used.map(|_| 5),
            kept: used.map(|_| 20),
            thought: used.map(|_| 3),
            ..Spent::default()
        });
        let end = Ended { agent: agent.into(), model: Some(model.into()), spent, ..Ended::default() };
        store.write(Keep::Soon, |w| w.add(thing, ItemId::new(), None, Body::Ended(end))).unwrap().0.at
    };
    let at = ends(one, "", "big", Some(100));
    ends(one, "claude", "big", Some(200));
    ends(one, "claude", "small", None);
    ends(both, "", "big", Some(7_000));
    ends(both, "codex", "sol", Some(30));
    let talks = |w: &mut nova_store::Write| {
        w.set_talk(one, "claude", None, 1)?;
        w.set_talk(both, "claude", None, 1)?;
        w.set_talk(both, "codex", None, 1)
    };
    store.write(Keep::Soon, talks).unwrap();
    let find = store.finder().unwrap();
    let sum = |since| {
        let all = find.spent(since, &free).unwrap();
        assert!(all.iter().all(|it| it.at % health::QUARTER == 0 && it.at > at - health::QUARTER));
        let session = |id| all.iter().filter(|it| it.thing == Some(id)).map(|it| it.tokens).sum::<u64>();
        assert_eq!(
            session(one) + session(both),
            all.iter().map(|it| it.tokens).sum::<u64>(),
            "each says whose session it was"
        );
        assert!(since > at || session(one) == 310, "{all:?}");
        let turns = all.iter().map(|it| it.wrote / 5).sum::<u64>();
        assert!(all.iter().all(|it| (it.kept, it.thought) == (it.wrote * 4, it.wrote / 5 * 3)), "{all:?}");
        assert_eq!(turns, if since > at { 0 } else { 3 });
        let of = |model: &str| all.iter().filter(|it| it.model == model).map(|it| it.tokens).sum::<u64>();
        (of("big"), of("sol"), of("small"))
    };
    assert_eq!(sum(at - 1_000), (310, 35, 0));
    assert_eq!(sum(at + 3_600_000), (0, 0, 0), "older than one asks for");
}

/// The programs write down all sessions, those of Nova too. Those are counted by their threads, as long as these are there.
#[test]
fn what_nova_had_is_not_elsewhere_and_stays_used_when_its_thread_is_deleted() {
    use nova_store::logs::{Answer, Logs, Place as At, Used};
    let Place(folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let thing = thread(&mut store, "One");
    store.write(Keep::Soon, |w| w.set_talk(thing, "claude", Some("ours"), 1)).unwrap();
    let logs = folder.path().join("logs.db");
    std::fs::write(&logs, "no such file as it has to be, and longer than its head would be".repeat(9)).unwrap();
    let mut all = Logs::open(&logs).unwrap();
    let says = |name, session, tokens| Answer {
        name,
        session,
        model: "opus",
        nova: session == "ours",
        maybe: Some(false),
        at: 1_000,
        tokens: Tokens { input: tokens, ..Tokens::default() },
        ..Answer::default()
    };
    let place =
        At { at: 7, changed: 3, session: "theirs".into(), model: "opus".into(), memo: "more".into(), ..At::default() };
    // Theirs goes on from ours and repeats what stood there. It was read first.
    all.read("claude", "/b", &place, [says("a", "theirs", 10), says("b", "theirs", 500)].into_iter()).unwrap();
    all.read("claude", "/a", &At::default(), [says("a", "ours", 40), says("c", "ours", 2)].into_iter()).unwrap();
    let places = all.places().unwrap();
    assert_eq!((places.get("/b"), places.get("/c")), (Some(&place), None));
    let sums = |all: &mut Logs, store: &Store| {
        let finder = store.finder().unwrap();
        all.knows(&finder, &finder.sessions().unwrap()).unwrap();
        let Used { elsewhere, gone, .. } = all.used(0, 0, &free).unwrap();
        [elsewhere, gone].map(|it| it.iter().map(|it| it.tokens).sum::<u64>())
    };
    assert_eq!(sums(&mut all, &store), [500, 0]);
    store.write(Keep::Soon, |w| w.delete_thing(thing)).unwrap();
    assert_eq!(sums(&mut all, &store), [500, 42]);
    assert_eq!(sums(&mut Logs::open(&logs).unwrap(), &store), [500, 42], "and after a start");
    let none = all.used(2_000, 0, &free).unwrap();
    assert!(none.elsewhere.is_empty() && none.gone.is_empty() && none.unsure.is_empty() && none.last.is_empty());
}

/// A talk begins anew under another name, and what stands under the first was used in Nova all the same. So was that of a
/// thread that was deleted before anybody read a log.
#[test]
fn a_session_that_nova_had_before_is_not_counted_a_second_time_as_somebody_elses() {
    use nova_store::logs::{Answer, Logs, Place as At, Used};
    let Place(folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let (one, two) = (thread(&mut store, "One"), thread(&mut store, "Two"));
    let spent = Some(Spent { output: Some(100), ..Spent::default() });
    let end = Body::Ended(Ended { agent: "claude".into(), spent, ..Ended::default() });
    store.write(Keep::Soon, |w| w.set_talk(one, "claude", Some("first"), 0)).unwrap();
    store.write(Keep::Soon, |w| w.add(one, ItemId::new(), None, end)).unwrap();
    store.write(Keep::Soon, |w| w.set_talk(one, "claude", Some("second"), 1)).unwrap();
    store.write(Keep::Soon, |w| w.set_talk(two, "claude", Some("third"), 0)).unwrap();
    store.write(Keep::Soon, |w| w.delete_thing(two)).unwrap();
    let mut logs = Logs::open(&folder.path().join("logs.db")).unwrap();
    let said = |name, session, tokens| Answer {
        name,
        session,
        model: if name == "a" { "sonnet" } else { "opus" },
        nova: false,
        maybe: Some(true),
        at: 1_000,
        tokens: Tokens { input: tokens, ..Tokens::default() },
        ..Answer::default()
    };
    let all = [said("a", "first", 60), said("d", "second", 40), said("b", "third", 30), said("c", "a script", 5)];
    logs.read("claude", "/a", &At::default(), all.into_iter()).unwrap();
    let finder = store.finder().unwrap();
    logs.knows(&finder, &finder.sessions().unwrap()).unwrap();
    let sum = |all: Vec<nova_model::health::Spending>| all.iter().map(|it| it.tokens).sum::<u64>();
    let Used { elsewhere, gone, unsure, last } = logs.used(0, 0, &free).unwrap();
    // Two names of one thread are one session.
    let names = [one.0.to_string(), two.0.to_string(), "a script".into()].map(|it| (("claude".into(), it), 1_000));
    assert_eq!(last, names.into());
    assert_eq!((sum(finder.spent(0, &free).unwrap()), sum(elsewhere), sum(gone)), (100, 5, 30));
    assert_eq!((finder.named_since().unwrap(), sum(unsure)), (0, 0), "a new file misses no name");
}

/// An older file has only the last name of each talk. Of what came before, nobody can say whether Nova had it.
#[test]
fn what_nova_may_have_had_before_it_kept_all_names_is_not_called_somebody_elses() {
    use nova_store::logs::{Answer, Logs, Place as At, Used};
    let Place(folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let one = thread(&mut store, "One");
    store.write(Keep::Soon, |w| w.set_talk(one, "claude", Some("last"), 0)).unwrap();
    drop(store);
    rusqlite::Connection::open(&file).unwrap().execute_batch("DROP TABLE sessions; DROP TABLE named").unwrap();
    let store = Store::open(&file).unwrap();
    let finder = store.finder().unwrap();
    let named = finder.named_since().unwrap();
    assert!(named > 1_700_000_000_000, "{named}");
    drop(store);
    assert_eq!(Store::open(&file).unwrap().finder().unwrap().named_since().unwrap(), named, "once");

    let logs = folder.path().join("logs.db");
    // One of the first day does not say how a session was begun. What it has stays, also when its log is gone.
    let old = "CREATE TABLE files (path TEXT PRIMARY KEY, at INTEGER NOT NULL, session TEXT NOT NULL, model TEXT NOT NULL, nova INTEGER NOT NULL) WITHOUT ROWID;
        CREATE TABLE answers (name BLOB PRIMARY KEY, talk INTEGER NOT NULL, at INTEGER NOT NULL, tokens INTEGER NOT NULL) WITHOUT ROWID;
        INSERT INTO files VALUES ('/a', 90, 'gone', 'opus', 0);
        INSERT INTO answers VALUES (x'0b', 1, 1000, 50000);
        CREATE TABLE talks (id INTEGER PRIMARY KEY, agent TEXT NOT NULL, session TEXT NOT NULL, model TEXT NOT NULL, nova INTEGER NOT NULL, thing BLOB, gone INTEGER NOT NULL DEFAULT 0, UNIQUE (agent, session, model));
        INSERT INTO talks (id, agent, session, model, nova) VALUES (1, 'claude', 'gone', 'opus', 0)";
    rusqlite::Connection::open(&logs).unwrap().execute_batch(old).unwrap();
    let mut logs = Logs::open(&logs).unwrap();
    assert!(logs.places().unwrap().is_empty(), "what still stands in the logs is read once more");
    assert!(!folder.path().join("logs.db-broken").exists());
    let said = |name, session, maybe, at, tokens| Answer {
        name,
        session,
        model: "opus",
        nova: false,
        maybe: Some(maybe),
        at,
        tokens: Tokens { input: tokens, ..Tokens::default() },
        ..Answer::default()
    };
    let all = [
        said("a", "last", true, 1_000, 1),
        said("b", "older", true, 1_000, 10),
        said("c", "typed", false, 1_000, 100),
        said("d", "a script", true, named, 1_000),
    ];
    logs.read("claude", "/a", &At::default(), all.into_iter()).unwrap();
    logs.knows(&finder, &finder.sessions().unwrap()).unwrap();
    let sum = |all: Vec<nova_model::health::Spending>| all.iter().map(|it| it.tokens).sum::<u64>();
    let Used { elsewhere, unsure, .. } = logs.used(0, named, &free).unwrap();
    assert_eq!((sum(elsewhere), sum(unsure)), (51_110, 10));
}

/// One answer as it stands in the log of an agent, and whether Nova asked for it.
struct Line {
    session: String,
    at: Ms,
    tokens: u64,
    nova: bool,
}

/// A file as Nova wrote it before it kept every name, by the schema of that time, with so many threads. Each began under one
/// name and went on under another, and its old engine kept the last one. Besides, the logs of all of it, and of a script that
/// ran as often, at the same time and with other sums.
fn before_names(file: &std::path::Path, many: u64) -> Vec<Line> {
    // One thread and one end give the shape of a row.
    let shape = file.with_file_name("shape.db");
    let mut store = Store::open(&shape).unwrap();
    let one = thread(&mut store, "One");
    let end = Ended { agent: "claude".into(), model: Some("opus".into()), took: 60_000, ..Ended::default() };
    let end = store.write(Keep::Soon, |w| w.add(one, ItemId::new(), None, Body::Ended(end))).unwrap().0;
    let row = store.rows(0).unwrap().into_iter().find(|it| matches!(it, Row::Thing(it) if it.id == one)).unwrap();
    drop(store);

    let mut db = rusqlite::Connection::open(file).unwrap();
    db.execute_batch(include_str!("schema-before-names.sql")).unwrap();
    db.execute("INSERT INTO host VALUES (?, 9)", [HostId::new().0]).unwrap();
    db.pragma_update(None, "user_version", 1).unwrap();
    let tx = db.transaction().unwrap();
    let mut lines = vec![];
    for n in 1..=many {
        let id = ThingId::new();
        let Row::Thing(mut thing) = row.clone() else { panic!() };
        (thing.id, thing.rev) = (id, 1);
        let json = serde_json::to_string(&Row::Thing(thing)).unwrap();
        let mut add = tx.prepare_cached("INSERT INTO rows VALUES (?, ?, 1, ?)").unwrap();
        add.execute(rusqlite::params![n as i64, id.0, json]).unwrap();
        for (turn, name) in ["first", "last"].into_iter().enumerate() {
            let (session, tokens) = (format!("{name} {n}"), 1_000 + 7 * n + turn as u64);
            // Ten threads work at a time, as somebody has it who has many.
            let at = 1_700_000_000_000 + (n / 10) as Ms * 200_000 + turn as Ms * 100_000 + (n % 10) as Ms;
            let mut item = end.clone();
            (item.id, item.thing, item.at, item.n) = (ItemId::new(), id, at, turn as u64 + 1);
            let Body::Ended(ended) = &mut item.body else { panic!() };
            ended.spent = Some(Spent {
                input: Some(90_000),
                cached: Some(89_000),
                output: Some(tokens - 1_000),
                ..Spent::default()
            });
            let mut add = tx.prepare_cached("INSERT INTO items VALUES (?, ?, 1, 0, ?)").unwrap();
            let key = ((n as i64) << 32) + turn as i64 + 1;
            add.execute(rusqlite::params![key, item.id.0, serde_json::to_string(&item).unwrap()]).unwrap();
            let mut talk = tx.prepare_cached("INSERT OR REPLACE INTO talks VALUES (?, 'claude', ?, 1)").unwrap();
            talk.execute(rusqlite::params![id.0, session]).unwrap();
            lines.push(Line { session: session.clone(), at: at - 40_000, tokens: 400, nova: true });
            lines.push(Line { session, at: at - 10, tokens: tokens - 400, nova: true });
        }
        let at = lines[lines.len() - 1].at;
        lines.push(Line { session: format!("script {n}"), at, tokens: 3, nova: false });
    }
    tx.commit().unwrap();
    lines
}

/// Goes through what a look at Usage does: what is Nova's, what is not, and how much of that is of unknown origin.
fn counts(store: &mut Store, logs: &std::path::Path, lines: &[Line]) -> (u64, u64, u64) {
    use nova_store::logs::{Answer, Logs, Place as At, Used};
    let mut logs = Logs::open(logs).unwrap();
    let finder = store.finder().unwrap();
    let named = finder.named_since().unwrap();
    let names: Vec<_> = (0..lines.len()).map(|n| n.to_string()).collect();
    let sessions = finder.sessions().unwrap();
    let said = lines.iter().zip(&names).map(|(it, name)| Answer {
        name,
        session: &it.session,
        model: "opus",
        nova: sessions.contains_key(&it.session),
        maybe: Some(it.at < named),
        at: it.at,
        tokens: Tokens { input: it.tokens, ..Tokens::default() },
        ..Answer::default()
    });
    logs.read("claude", "/a", &At::default(), said).unwrap();
    let old = logs.old_names(&finder, named).unwrap().unwrap();
    store.write(Keep::Soon, |w| w.add_names(&old)).unwrap();
    logs.looked().unwrap();
    assert!(logs.old_names(&finder, named).unwrap().is_none(), "looked for once");
    logs.knows(&finder, &finder.sessions().unwrap()).unwrap();
    let sum = |all: Vec<nova_model::health::Spending>| all.iter().map(|it| it.tokens).sum::<u64>();
    let Used { elsewhere, gone, unsure, .. } = logs.used(0, named, &free).unwrap();
    assert!(gone.is_empty());
    (sum(finder.spent(0, &free).unwrap()), sum(elsewhere), sum(unsure))
}

/// Everything that an upgrade could write, as it lies there.
fn names_in(file: &std::path::Path) -> Vec<String> {
    let db = rusqlite::Connection::open(file).unwrap();
    let mut all = db
        .prepare(
            "SELECT name || hex(thing) FROM sessions UNION ALL SELECT 'since ' || since FROM named
             UNION ALL SELECT 'end ' || item || ' ' || at FROM ends ORDER BY 1",
        )
        .unwrap();
    all.query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap()
}

/// Of a talk that began anew before that, the first half counted twice: in its thread, and as somebody else's.
#[test]
fn an_old_file_counts_a_session_that_was_renewed_once() {
    let Place(folder, file) = place();
    let mut lines = before_names(&file, 300);
    // By hand, over the rows of the old file as they lie there, and over the lines of the logs.
    let ours =
        "SELECT sum(json_extract(json, '$.body.ended.spent.input') - json_extract(json, '$.body.ended.spent.cached')
        + json_extract(json, '$.body.ended.spent.output')) FROM items";
    let ours: u64 = rusqlite::Connection::open(&file).unwrap().query_row(ours, [], |r| r.get(0)).unwrap();
    let of = |lines: &[Line], nova| lines.iter().filter(|it| it.nova == nova).map(|it| it.tokens).sum::<u64>();
    assert_eq!(ours, of(&lines, true));

    let mut store = Store::open(&file).unwrap();
    let logs = folder.path().join("logs.db");
    assert_eq!(counts(&mut store, &logs, &lines), (ours, of(&lines, false), of(&lines, false)));
    let there = names_in(&file);
    assert_eq!(there.iter().filter(|it| it.starts_with("first ")).count(), 300);

    // A second upgrade changes nothing, and neither does it when the logs are read anew.
    drop(store);
    let mut store = Store::open(&file).unwrap();
    assert_eq!(names_in(&file), there);
    std::fs::remove_file(&logs).unwrap();
    assert_eq!(counts(&mut store, &logs, &lines), (ours, of(&lines, false), of(&lines, false)));
    assert_eq!(names_in(&file), there);

    // Two that fit one turn: nobody can tell which is Nova's, so both stay of unknown origin.
    let twin = |session: &str| Line { session: session.into(), at: lines[1].at, tokens: 1_007, nova: false };
    let twins = [twin("twin"), twin("other twin")];
    let before = of(&lines, false);
    lines.extend(twins);
    std::fs::remove_file(&logs).unwrap();
    assert_eq!(counts(&mut store, &logs, &lines).1, before + 2 * 1_007);
}

/// An engine from before writes on in a file that has all names, and none is left out.
#[test]
fn an_older_engine_leaves_no_name_out() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let one = thread(&mut store, "One");
    let db = rusqlite::Connection::open(&file).unwrap();
    // As it says it.
    for (name, n) in [(Some("first"), 0), (None, 1), (Some("second"), 2), (Some("first"), 3)] {
        let sql = "INSERT OR REPLACE INTO talks VALUES (?, 'claude', ?, ?)";
        db.execute(sql, rusqlite::params![one.0, name, n]).unwrap();
    }
    let all = store.finder().unwrap().sessions().unwrap();
    assert_eq!(all, [("first".to_owned(), one.0), ("second".to_owned(), one.0)].into());
}

/// How long the first start with ten thousand sessions takes, and the first look at Usage after it: `cargo test --release
/// -p nova-store --test store -- --ignored --exact --nocapture an_old_file_with_ten_thousand_sessions_opens_in_time`
#[test]
#[ignore = "a measurement"]
fn an_old_file_with_ten_thousand_sessions_opens_in_time() {
    let Place(folder, file) = place();
    let lines = before_names(&file, 10_000);
    let time = |what: &str, does: &mut dyn FnMut()| {
        let began = std::time::Instant::now();
        does();
        println!("{what}: {} ms", began.elapsed().as_millis());
    };
    time("the first start", &mut || drop(Store::open(&file).unwrap()));
    time("the second start", &mut || drop(Store::open(&file).unwrap()));
    let mut store = Store::open(&file).unwrap();
    let mut sums = (0, 0, 0);
    time("the first look, logs and all", &mut || sums = counts(&mut store, &folder.path().join("logs.db"), &lines));
    assert_eq!(sums.1, 30_000);
}

#[test]
fn what_the_file_does_not_take_is_a_fault_and_a_refusal_is_none() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let one = thread(&mut store, "One");
    let cut = "CREATE TRIGGER cut BEFORE INSERT ON items BEGIN SELECT RAISE(ABORT, 'cut off'); END;";
    rusqlite::Connection::open(&file).unwrap().execute_batch(cut).unwrap();
    let secret = |thing| (thing, Body::Words { text: "marzipan".into(), done: true });
    let mut why =
        |(thing, body)| store.write(Keep::Soon, |w| w.add(thing, ItemId::new(), None, body)).unwrap_err().fault();
    assert_eq!(why(secret(ThingId::new())), None);
    let why = why(secret(one)).unwrap();
    assert!(why.contains("cut off") && !why.contains("marzipan"), "{why}");
}

/// What one could say next, or that the work goes on, comes into the end of a turn later than what it used.
#[test]
fn an_end_that_says_what_it_used_can_still_be_changed() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let one = thread(&mut store, "One");
    let spent = Some(Spent { output: Some(7), ..Spent::default() });
    let mut end = Ended { agent: "claude".into(), spent, ..Ended::default() };
    let mut item = store.write(Keep::Soon, |w| w.add(one, ItemId::new(), None, Body::Ended(end.clone()))).unwrap().0;
    end.offers = Some("Try it on a phone".into());
    item.body = Body::Ended(end);
    store.write(Keep::Soon, |w| w.put_item(item.clone())).unwrap();
    let there = store.write(Keep::Soon, |w| w.item(item.id)).unwrap().0.unwrap();
    assert_eq!(there.body, item.body);
    let spent = store.finder().unwrap().spent(0, &free).unwrap();
    assert_eq!(spent.iter().map(|it| it.tokens).collect::<Vec<_>>(), [7], "counted once");
}

/// A file from before the ends of turns were noted by themselves is told of its own once, and an older engine that writes in
/// it meanwhile leaves nothing out.
#[test]
fn what_was_used_before_is_found_in_an_older_file() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let (one, gone) = (thread(&mut store, "One"), thread(&mut store, "Gone"));
    let end = |output| {
        let spent = Some(Spent { output: Some(output), ..Spent::default() });
        Body::Ended(Ended { agent: "claude".into(), spent, ..Ended::default() })
    };
    let mut ends = |thing, body| store.write(Keep::Soon, |w| w.add(thing, ItemId::new(), None, body)).unwrap();
    ends(one, end(7));
    ends(gone, end(100));
    ends(one, Body::Words { text: r#"they say "spent":{ here"#.into(), done: true });
    drop(store);
    let db = rusqlite::Connection::open(&file).unwrap();
    db.execute_batch("DROP TRIGGER ends_new; DROP TRIGGER ends_changed; DROP TABLE ends; DROP TABLE ends_left")
        .unwrap();
    drop(db);

    let mut store = Store::open(&file).unwrap();
    let find = store.finder().unwrap();
    let sum = || find.spent(0, &free).unwrap().iter().map(|it| it.tokens).sum::<u64>();
    store.write(Keep::Soon, |w| w.add(one, ItemId::new(), None, end(1))).unwrap();
    assert_eq!(sum(), 1, "what is new is there by itself");
    let old = find.ends_left().unwrap().unwrap();
    assert_eq!(old.len(), 3);
    store.write(Keep::Soon, |w| w.delete_thing(gone)).unwrap();
    while store.clear().unwrap() {}
    let told = |w: &mut nova_store::Write| {
        w.add_ends(&old)?;
        w.no_ends_left()
    };
    store.write(Keep::Soon, told).unwrap();
    assert_eq!(sum(), 8, "nothing twice, and nothing of what was deleted");
    assert_eq!(find.ends_left().unwrap(), None);
    drop(store);
    let store = Store::open(&file).unwrap();
    assert_eq!(store.finder().unwrap().ends_left().unwrap(), None, "only once");
}

#[test]
fn what_is_found_is_shown_without_markdowns_marks() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let pays = thread(&mut store, "Pays");
    words(&mut store, pays, "Cards are **charged once** now, see [the test](/tmp/twice.rs).", true);
    // What was written around the words of the person for the session of a helper is not theirs.
    let text = nova_model::for_helpers(&["Prices"], true, "leave out the marzipan");
    let by_me = Body::Said(nova_model::Said {
        by: nova_model::Who::Me,
        text,
        files: vec![],
        pick: None,
        sent: nova_model::Sent::Taken,
        answers: vec![],
        left_out: false,
        chosen: vec![],
    });
    store.write(Keep::Soon, |w| w.add(pays, ItemId::new(), None, by_me)).unwrap();
    let find = store.finder().unwrap();
    let around = |words: &str| find.find(words, 9).unwrap().remove(0).around;
    assert_eq!(around("marzipan"), "leave out the marzipan");
    assert!(find.find("pass this on", 9).unwrap().is_empty());
    assert_eq!(around("once now"), "Cards are charged once now, see the test.");
    assert!(around("twice").contains("/tmp/twice.rs"), "what stands only in an address is shown there");
}

#[test]
fn search_finds_names_then_messages_and_answers_what_was_used_last_first_and_each_thread_once() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let plan = thread(&mut store, "Plan the Zürich trip");
    let trains = thread(&mut store, "Trains");
    for _ in 0..3 {
        words(&mut store, trains, "The night train to Zürich leaves at nine, says the board in the hall.", true);
    }
    let boats = thread(&mut store, "Boats");
    words(&mut store, boats, "The boat on the lake of Zürich.", true);
    words(&mut store, trains, "still writing about Bern", false);
    // Something new in a thread changes its line.
    let used = |w: &mut nova_store::Write| {
        w.thing(trains)?.map_or(Ok(()), |it| w.put_thing(Thing { line: "Bern".into(), ..it }))
    };
    store.write(Keep::Soon, used).unwrap();
    let find = store.finder().unwrap();
    let found = find.find("zurich", 9).unwrap();
    assert_eq!(found.iter().map(|f| f.thing).collect::<Vec<_>>(), [plan, trains, boats]);
    assert!(found[0].item.is_none() && found[1].item.is_some());
    // The newest place in each. One letter is in everything, so it has to be a whole word.
    let newest = words(&mut store, trains, "Is Z the platform in Zürich?", true);
    let trains_have = |text: &str| find.find(text, 9).unwrap().into_iter().find(|f| f.thing == trains).map(|f| f.item);
    assert_eq!((trains_have("zurich"), trains_have("z")), (Some(Some(newest)), Some(Some(newest))));
    assert_eq!(find.find("z", 9).unwrap().len(), 1);
    assert_eq!(find.find("zurich b", 9).unwrap().len(), 2, "behind another word it is the beginning of one");
    assert!(find.find("night zur", 9).unwrap()[0].around.contains("night train to Zürich"));
    assert!(find.find("bern", 9).unwrap().is_empty());
    for odd in ["", "\"", "* OR (", "AND", "-"] {
        find.find(odd, 9).unwrap();
    }
    store
        .write(Keep::Soon, |w| {
            let mut thing = w.thing(plan)?.unwrap();
            thing.name = "Plan the Basel trip".into();
            w.put_thing(thing)
        })
        .unwrap();
    store.write(Keep::Soon, |w| w.delete_thing(trains)).unwrap();
    store.write(Keep::Soon, |w| w.delete_thing(boats)).unwrap();
    assert!(find.find("zurich", 9).unwrap().is_empty());
    assert_eq!(find.find("basel", 9).unwrap().len(), 1);
}

#[test]
fn a_file_from_a_newer_nova_is_refused_and_left_alone() {
    let Place(_folder, file) = place();
    drop(Store::open(&file).unwrap());
    let db = rusqlite::Connection::open(&file).unwrap();
    db.pragma_update(None, "user_version", 99).unwrap();
    drop(db);
    let before = std::fs::read(&file).unwrap();
    let refused = Store::open(&file).err().unwrap();
    assert!(refused.to_string().contains("newer Nova"), "{refused}");
    assert_eq!(std::fs::read(&file).unwrap(), before);
}

/// A newer Nova looks before it takes the place of the older one, whose engine writes on.
#[test]
fn whether_it_could_be_opened_is_tried_on_a_copy() {
    let Place(folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    thread(&mut store, "one");
    let all = || {
        let mut all: Vec<_> = std::fs::read_dir(folder.path()).unwrap().map(|it| it.unwrap().path()).collect();
        all.sort();
        all.into_iter()
            .filter(|it| !it.ends_with("nova.db-shm"))
            .map(|it| (std::fs::read(&it).unwrap(), it))
            .collect::<Vec<_>>()
    };
    let (before, room) = (all(), tempfile::tempdir().unwrap());
    Store::could_open(&file, room.path()).unwrap();
    // It is all there, also what is only in the log.
    let copy = rusqlite::Connection::open(room.path().join("nova.db")).unwrap();
    assert_eq!(
        copy.query_row("SELECT count(*) FROM rows WHERE json LIKE '%one%'", [], |r| r.get::<_, u32>(0)).unwrap(),
        1
    );
    assert!(before == all(), "nothing of it was changed");
    thread(&mut store, "two");
    drop(store);

    let nobody = tempfile::tempdir().unwrap();
    Store::could_open(&nobody.path().join("nova.db"), nobody.path()).unwrap();
    assert_eq!(std::fs::read_dir(nobody.path()).unwrap().count(), 0);
    rusqlite::Connection::open(&file).unwrap().pragma_update(None, "user_version", 99).unwrap();
    let room = tempfile::tempdir().unwrap();
    assert!(Store::could_open(&file, room.path()).unwrap_err().to_string().contains("newer Nova"));
}

#[test]
fn a_damaged_file_is_put_aside_whole() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let host = store.host();
    thread(&mut store, "one");
    drop(store);
    // Once as something else altogether, once with the first page fine and the rest gone.
    let good = std::fs::read(&file).unwrap();
    let torn = good.iter().enumerate().map(|(i, b)| if i < 4096 { *b } else { 0xA5 }).collect::<Vec<u8>>();
    for damaged in [b"these are not the words you look for".repeat(200), torn] {
        std::fs::write(&file, &damaged).unwrap();
        let store = Store::open(&file).unwrap();
        let aside = store.aside().expect("put aside").to_owned();
        assert_eq!(std::fs::read(&aside).unwrap(), damaged);
        assert!(store.rows(0).unwrap().is_empty() && store.host() != host);
    }
}

#[test]
fn a_rev_is_never_given_twice_even_when_the_last_writes_are_gone() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    thread(&mut store, "one");
    let seen = store.rev();
    drop(store);
    assert!(Store::open(&file).unwrap().rev() > seen + 1000);
}

/// Every page of the file goes bad, one at a time. What cannot be read says so; nothing is ever short without a word.
#[test]
fn whichever_page_goes_bad_nothing_is_missing_in_silence() {
    let Place(folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let threads: Vec<ThingId> = (0..12).map(|n| thread(&mut store, &format!("session {n}"))).collect();
    for thing in &threads {
        for n in 0..20 {
            words(&mut store, *thing, &format!("{n} of twenty ").repeat(20), true);
        }
        words(&mut store, *thing, "still coming", false);
    }
    drop(store);
    let good = std::fs::read(&file).unwrap();
    let pages = good.len() / 4096;
    let (mut aside, mut some, mut all) = (0, 0, 0);
    for page in 0..pages {
        let mut bad = good.clone();
        bad[page * 4096..(page + 1) * 4096].fill(0xA5);
        let file = folder.path().join(format!("{page}.db"));
        std::fs::write(&file, &bad).unwrap();
        let store = Store::open(&file).unwrap_or_else(|e| panic!("page {page}: {e}"));
        if let Some(old) = store.aside() {
            assert_eq!(std::fs::read(old).unwrap(), bad, "page {page} was changed");
            aside += 1;
            continue;
        }
        let list = store.rows(0);
        assert!(list.as_ref().map_or(true, |rows| rows.len() == threads.len()), "page {page}: the list is short");
        let opened = threads.iter().filter(|thing| match store.open_thread(**thing, 0, None, 100) {
            Ok(items) => {
                assert_eq!(items.len(), 21, "page {page}: a session is short");
                true
            }
            Err(e) => {
                assert!(e.to_string().contains("damaged"), "page {page}: {e}");
                false
            }
        });
        if opened.count() == threads.len() && list.is_ok() { all += 1 } else { some += 1 }
    }
    println!("{pages} pages: {all} cost nothing a person sees, {some} cost some sessions, {aside} cost the whole file");
}

/// What is still in the file of a thread that is gone, looked at from outside.
fn left(file: &std::path::Path) -> (i64, i64, i64) {
    let db = rusqlite::Connection::open(file).unwrap();
    let count = |sql: &str| db.query_row(sql, [], |r| r.get(0)).unwrap();
    (
        count("SELECT count(*) FROM items"),
        count("SELECT count(*) FROM words_docsize"),
        count("SELECT (SELECT count(*) FROM turns) + (SELECT count(*) FROM talks)"),
    )
}

#[test]
fn nothing_can_be_written_into_what_is_gone() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let thing = thread(&mut store, "one");
    let done = words(&mut store, thing, "said", true);
    let streams = words(&mut store, thing, "still ta", false);
    let mut row = None;
    let mut item = None;
    store
        .write(Keep::Soon, |w| {
            (row, item) = (w.thing(thing)?, w.item(done)?);
            w.set_turn(thing, Some(&turn()))?;
            w.set_talk(thing, "a", Some("talk"), 1)
        })
        .unwrap();
    store.write(Keep::Soon, |w| w.delete_thing(thing)).unwrap();
    let (row, item) = (row.unwrap(), item.unwrap());

    let body = || Body::Words { text: "late".into(), done: true };
    type Way<'a> = &'a dyn Fn(&mut nova_store::Write) -> nova_store::Result<()>;
    let ways: [(&str, Way); 6] = [
        ("a new item", &|w| w.add(thing, ItemId::new(), None, body()).map(drop)),
        ("a known item", &|w| w.put_item(Item { body: body(), ..item.clone() })),
        ("its row", &|w| w.put_thing(row.clone())),
        ("another row in its place", &|w| {
            let id = WorkspaceId(thing.0);
            w.put_workspace(Workspace {
                id,
                rev: 0,
                name: "x".into(),
                folder: None,
                closed: false,
                made: 0,
                skills_off: vec![],
            })
        }),
        ("a turn", &|w| w.set_turn(thing, Some(&turn()))),
        ("a talk", &|w| w.set_talk(thing, "a", None, 1)),
    ];
    for (what, way) in ways {
        let refused = store.write(Keep::Soon, way).err();
        assert!(matches!(&refused, Some(Error::No(No { code: NoCode::Missing, .. }))), "{what}: {refused:?}");
    }
    assert_eq!(store.grow(streams, "lking").unwrap(), None);
    store.save_words().unwrap();
    // Nobody gets anything of it, at once.
    assert!(
        store.open_thread(thing, 0, None, 9).unwrap().is_empty()
            && store.open_thread(thing, 1, None, 9).unwrap().is_empty()
    );
    assert!(store.older(thing, 9, 9).unwrap().is_empty());
    assert!(store.finder().unwrap().find("said", 9).unwrap().is_empty());
    store
        .write(Keep::Soon, |w| {
            assert!(w.item(done)?.is_none() && w.item(streams)?.is_none() && w.thing(thing)?.is_none());
            assert!(w.newest(thing, 0, 9)?.is_empty() && w.unfinished(thing)?.is_empty() && w.busy()?.is_empty());
            assert!(w.turn(thing)?.is_none() && w.talk(thing, "a")? == (None, 0) && w.last(thing)? == 0);
            Ok(())
        })
        .unwrap();
    // It is not in the way of what comes after.
    let new = thread(&mut store, "two");
    words(&mut store, new, "new", true);
    while store.clear().unwrap() {}
    assert_eq!(left(&file), (1, 2, 0));
    assert_eq!(text(&store.open_thread(new, 0, None, 9).unwrap()[0]), "new");
}

fn turn() -> nova_store::Turn {
    nova_store::Turn { run: RunId::new(), agent: "a".into(), at: 0 }
}

fn plan_correction(thing: ThingId) -> serde_json::Value {
    serde_json::json!({ "owner": { "plan": PlanId::of(thing), "step": StepId::new() }, "steer": null })
}

#[test]
fn deleting_a_thread_preserves_a_plan_correction_with_the_same_uuid() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let gone = thread(&mut store, "gone");
    let stays = thread(&mut store, "stays");
    let id = ItemId(gone.0);
    let correction = plan_correction(stays);
    store
        .write(Keep::Soon, |w| {
            w.add(stays, id, None, legacy_message("Check the hours", Some("a"), Sent::NotSent))?;
            w.keep_draft_for(id)?;
            w.keep("plan-correction", id.0, Some(&correction))?;
            w.keep("thread", gone.0, Some(&true))
        })
        .unwrap();
    store.write(Keep::Soon, |w| w.delete_thing(gone)).unwrap();
    let check = |store: &mut Store| {
        store
            .write(Keep::Soon, |w| {
                assert_eq!(w.kept::<bool>("thread", gone.0)?, None);
                assert_eq!(w.item(id)?.unwrap().thing, stays);
                assert_eq!(w.kept::<bool>("keep_draft", id.0)?, Some(true));
                assert_eq!(w.kept::<serde_json::Value>("plan-correction", id.0)?.as_ref(), Some(&correction));
                Ok(())
            })
            .unwrap();
    };
    check(&mut store);
    drop(store);
    let mut store = Store::open(&file).unwrap();
    while store.clear().unwrap() {}
    check(&mut store);
}

/// What the host keeps by the id of an item, besides corrections.
const OF_ITEMS: [&str; 3] = ["again", "continued", "sent-again"];

#[test]
fn plan_corrections_leave_with_each_batch_of_items_across_restart() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let gone = thread(&mut store, "gone");
    let stays = thread(&mut store, "stays");
    let ids: Vec<_> = (0..120).map(|_| ItemId::new()).collect();
    let other = ItemId::new();
    let removed = plan_correction(gone);
    let retained = plan_correction(stays);
    store
        .write(Keep::Soon, |w| {
            for &id in &ids {
                w.add(gone, id, None, legacy_message("Check the hours", Some("a"), Sent::Taken))?;
                w.keep_draft_for(id)?;
                w.keep("plan-correction", id.0, Some(&removed))?;
                for kind in OF_ITEMS {
                    w.keep(kind, id.0, Some(&true))?;
                }
            }
            w.keep("other", ids[0].0, Some(&true))?;
            w.add(stays, other, None, legacy_message("Check the hours", Some("a"), Sent::Unsure))?;
            w.keep_draft_for(other)?;
            w.keep("plan-correction", other.0, Some(&retained))?;
            for kind in OF_ITEMS {
                w.keep(kind, other.0, Some(&true))?;
            }
            w.add(stays, ItemId::new(), None, legacy_message("Try again", Some("a"), Sent::Taken))?;
            Ok(())
        })
        .unwrap();
    store.write(Keep::Soon, |w| w.delete_thing(gone)).unwrap();
    let check = |store: &mut Store| {
        // A deleted thread hides all its items before the first batch leaves the file.
        let db = rusqlite::Connection::open(&file).unwrap();
        let mut item = db.prepare("SELECT EXISTS(SELECT 1 FROM items WHERE id = ?)").unwrap();
        store
            .write(Keep::Soon, |w| {
                assert_eq!(w.kept::<bool>("other", ids[0].0)?, Some(true));
                assert_eq!(w.item(other)?.unwrap().thing, stays);
                assert_eq!(w.kept::<bool>("keep_draft", other.0)?, Some(true));
                assert_eq!(w.kept::<serde_json::Value>("plan-correction", other.0)?.as_ref(), Some(&retained));
                let mut left = 0;
                for id in &ids {
                    let present: bool = item.query_row([id.0], |r| r.get(0)).unwrap();
                    assert_eq!(w.kept::<bool>("keep_draft", id.0)?, present.then_some(true));
                    let correction = w.kept::<serde_json::Value>("plan-correction", id.0)?;
                    assert_eq!(correction.as_ref(), present.then_some(&removed), "{id:?}");
                    for kind in OF_ITEMS {
                        assert_eq!(w.kept::<bool>(kind, id.0)?, present.then_some(true), "{kind} of {id:?}");
                        assert_eq!(w.kept::<bool>(kind, other.0)?, Some(true), "{kind} of a thread that stays");
                    }
                    left += usize::from(present);
                }
                Ok(left)
            })
            .unwrap()
            .0
    };
    assert_eq!(check(&mut store), ids.len());
    assert!(store.clear().unwrap());
    drop(store);
    let mut store = Store::open(&file).unwrap();
    assert!((1..ids.len()).contains(&check(&mut store)));
    while store.clear().unwrap() {
        check(&mut store);
    }
    assert_eq!(check(&mut store), 0);
}

#[test]
fn generated_message_markers_go_with_each_batch_of_deleted_items() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let gone = thread(&mut store, "gone");
    let stays = thread(&mut store, "stays");
    // Item and thread ids live in different tables.
    let other = ItemId(gone.0);
    let ids: Vec<_> = (0..120).map(|_| ItemId::new()).collect();
    store
        .write(Keep::Soon, |w| {
            for (thing, id) in ids.iter().map(|&id| (gone, id)).chain([(stays, other)]) {
                let said = Said {
                    by: Who::Me,
                    text: "Go on".into(),
                    files: vec![],
                    pick: None,
                    sent: Sent::Taken,
                    answers: vec![],
                    left_out: false,
                    chosen: vec![],
                };
                w.add(thing, id, None, Body::Said(said))?;
                w.keep_draft_for(id)?;
            }
            w.keep("other", ids[0].0, Some(&true))?;
            w.keep("thread", gone.0, Some(&true))
        })
        .unwrap();
    store.write(Keep::Soon, |w| w.delete_thing(gone)).unwrap();
    let check = |store: &mut Store| {
        let db = rusqlite::Connection::open(&file).unwrap();
        let mut item = db.prepare("SELECT EXISTS(SELECT 1 FROM items WHERE id = ?)").unwrap();
        store
            .write(Keep::Soon, |w| {
                assert_eq!(w.kept::<bool>("other", ids[0].0)?, Some(true));
                assert_eq!(w.kept::<bool>("thread", gone.0)?, None);
                assert!(!w.sent_draft_after(stays, 0, "Go")?);
                assert_eq!(w.kept::<bool>("keep_draft", other.0)?, Some(true));
                let mut left = 0;
                for id in &ids {
                    let present: bool = item.query_row([id.0], |r| r.get(0)).unwrap();
                    assert_eq!(w.kept::<bool>("keep_draft", id.0)?, present.then_some(true));
                    left += usize::from(present);
                }
                Ok(left)
            })
            .unwrap()
            .0
    };
    assert_eq!(check(&mut store), ids.len());
    assert!(store.clear().unwrap());
    drop(store);
    let mut store = Store::open(&file).unwrap();
    assert!((1..ids.len()).contains(&check(&mut store)));
    while store.clear().unwrap() {}
    assert_eq!(check(&mut store), 0);
}

/// Cleared in steps, and each start goes on where the last one was killed.
#[test]
fn what_is_deleted_is_cleared_away_in_steps_also_over_restarts() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let (long, other) = (thread(&mut store, "long"), thread(&mut store, "other"));
    store
        .write(Keep::Soon, |w| {
            for n in 0..2_000 {
                w.add(long, ItemId::new(), None, Body::Words { text: format!("number {n}"), done: true })?;
            }
            Ok(())
        })
        .unwrap();
    words(&mut store, other, "number of others", true);
    store.write(Keep::Soon, |w| w.delete_thing(long)).unwrap();
    // At once for everybody, however much is still in the file.
    assert_eq!(store.rows(0).unwrap().len(), 1);
    assert_eq!(store.finder().unwrap().find("number", 9).unwrap().len(), 1);
    assert!(left(&file).0 > 1_000, "the delete itself did all the work");
    let mut starts = 0;
    let mut before = left(&file).0;
    while before > 1 {
        assert!(store.clear().unwrap());
        drop(store);
        store = Store::open(&file).unwrap();
        let now = left(&file).0;
        assert!(now < before && before - now <= 500, "{before} to {now}");
        (before, starts) = (now, starts + 1);
    }
    while store.clear().unwrap() {}
    assert!(starts > 3 && !store.clear().unwrap());
    assert_eq!(left(&file), (1, 2, 0));
    assert_eq!(store.finder().unwrap().find("number", 9).unwrap().len(), 1);
}

#[test]
fn what_is_deleted_cannot_be_read_in_the_file_any_more() {
    let Place(folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let secret = thread(&mut store, "Zugzwang plans");
    let stays = thread(&mut store, "stays");
    for n in 0..300 {
        words(&mut store, secret, &format!("my password is hunter{n} xylophone{n} {}", "and more ".repeat(400)), true);
        words(&mut store, stays, &format!("quicksilver {n}"), true);
    }
    let streams = words(&mut store, secret, "marzipan", false);
    store.grow(streams, " and more marzipan").unwrap();
    store.save_words().unwrap();
    store.grow(streams, " and marzipan again").unwrap();
    let count = |what: &str| -> usize {
        let files = std::fs::read_dir(folder.path()).unwrap().map(|f| std::fs::read(f.unwrap().path()).unwrap());
        let what = what.as_bytes();
        files.map(|all| all.windows(what.len()).filter(|w| w.eq_ignore_ascii_case(what)).count()).sum()
    };
    let secrets = ["hunter", "xylophone", "zugzwang", "marzipan"];
    assert!(secrets.iter().all(|word| count(word) > 0), "the test looks in the wrong place");
    store.write(Keep::Disk, |w| w.delete_thing(secret)).unwrap();
    while store.clear().unwrap() {}
    // The host does this each second while words come.
    store.save_words().unwrap();
    assert_eq!(secrets.map(count), [0; 4], "still readable: {secrets:?}");
    assert!(count("quicksilver") > 300);
    assert_eq!(store.finder().unwrap().find("quicksilver", 9).unwrap().len(), 1);
}

#[test]
fn the_log_gets_small_again_after_a_big_write() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let thing = thread(&mut store, "big");
    let big = "word ".repeat(200_000);
    let write = |w: &mut nova_store::Write| {
        for _ in 0..30 {
            w.add(thing, ItemId::new(), None, Body::Words { text: big.clone(), done: false })?;
        }
        Ok(())
    };
    store.write(Keep::Soon, write).unwrap();
    let log = || std::fs::metadata(format!("{}-wal", file.display())).unwrap().len() >> 20;
    let before = log();
    for n in 0..20 {
        words(&mut store, thing, &format!("small {n}"), true);
    }
    assert!(before > 25 && log() < 10, "{before} MB, and then still {} MB", log());
}

/// To move the log into the file took a busy disk more than three seconds, and an act of the person waited for the step of
/// the clearing that did it.
#[test]
fn a_step_of_the_clearing_leaves_the_log_to_who_has_time() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let thing = thread(&mut store, "big");
    let text = "word ".repeat(400);
    let add = |w: &mut nova_store::Write| {
        (0..4_000).try_for_each(|_| {
            w.add(thing, ItemId::new(), None, Body::Words { text: text.clone(), done: true }).map(drop)
        })
    };
    store.write(Keep::Soon, add).unwrap();
    store.write(Keep::Disk, |w| w.delete_thing(thing)).unwrap();
    let own = rusqlite::Connection::open(&file).unwrap();
    own.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())).unwrap();
    let log = || std::fs::metadata(format!("{}-wal", file.display())).unwrap().len() >> 20;
    let before = std::fs::read(&file).unwrap();
    while log() < 6 && store.clear().unwrap() {}
    assert!(std::fs::read(&file).unwrap() == before, "a step wrote into the file");
    assert!(log() >= 6, "it was over before that, so this shows nothing");
    store.moves()().unwrap();
    assert!(std::fs::read(&file).unwrap() != before);
    // Whoever writes next begins it anew, so it does not grow.
    while store.clear().unwrap() {
        store.moves()().unwrap();
        assert!(log() < 8, "{} MB in the log", log());
    }
}

/// As on a network drive, where the log cannot work and a kill could damage the file.
#[test]
fn a_place_where_the_log_does_not_work_is_refused() {
    let error = Store::open(std::path::Path::new(":memory:")).err().expect("it was opened");
    assert!(error.to_string().contains("a disk of this computer"), "{error}");
}

/// A window can hear only of a `rev` that is in the file. Else, after a kill, it would have to begin anew.
#[test]
fn a_write_that_changes_nothing_leaves_the_rev() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    thread(&mut store, "one");
    let before = store.rev();
    store.write(Keep::Soon, |w| w.busy()).unwrap();
    let refused = Do { id: ActId::new(), act: Act::Seen { id: ThingId::new() } };
    store.act(&refused, |_| Err::<(), _>(nova_store::no(NoCode::Late, "Too late.").into())).unwrap();
    assert_eq!(store.rev(), before);
    let since = Since { start: store.start(), rev: store.rev(), half: None, tail: None };
    drop(store);
    assert_eq!(Store::open(&file).unwrap().from(Some(since)).unwrap(), before);
}

#[test]
fn an_open_question_comes_with_its_thread_however_far_up_it_stands() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let thing = thread(&mut store, "one");
    let kind = AskKind::Permission { tool: Tool::Run, target: "ls".into(), always: true };
    let ask = |state| {
        Body::Ask(Ask {
            id: AskId::new(),
            kind: kind.clone(),
            text: "?".into(),
            why: String::new(),
            window: None,
            needs: None,
            would: None,
            helper: None,
            wants: nova_model::Wants::Word,
            state,
        })
    };
    for state in [AskState::Over, AskState::Open] {
        store.write(Keep::Soon, |w| w.add(thing, ItemId::new(), None, ask(state.clone()))).unwrap();
    }
    for n in 0..20 {
        words(&mut store, thing, &format!("{n}"), true);
    }
    let since = store.rev();
    let places = |since| store.open_thread(thing, since, None, 3).unwrap().iter().map(|i| i.n).collect::<Vec<_>>();
    assert_eq!((places(0), places(since)), (vec![2, 20, 21, 22], vec![2, 20, 21, 22]));
}

#[test]
fn editing_a_workspace_does_not_change_which_one_is_found_first() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let space = |made| Workspace::new(WorkspaceId::new(), "Project".into(), Some(format!("/projects/{made}")), made);
    let (mut first, second) = (space(1), space(2));
    let ids = [first.id, second.id];
    first.closed = true;
    for row in [first.clone(), second, Workspace { closed: false, ..first }] {
        store.write(Keep::Soon, |w| w.put_workspace(row)).unwrap();
    }
    let (all, _) = store.write(Keep::Soon, |w| w.workspaces()).unwrap();
    assert_eq!(all.iter().map(|it| it.id).collect::<Vec<_>>(), ids);
}

/// Its program knows best what it cost. Else it is the list, and what nobody knows is not said to be nothing.
#[test]
fn what_was_used_says_what_it_costs_at_the_list_prices_or_that_nobody_knows() {
    use nova_store::logs::{Answer, Logs, Place as At};
    let list = r#"{"opus": {"litellm_provider": "anthropic", "mode": "chat", "input_cost_per_token": 1e-3, "output_cost_per_token": 2e-3,
        "cache_read_input_token_cost": 1e-4, "input_cost_per_token_above_1k_tokens": 1e-2}}"#;
    let prices = Prices::of_list(list.as_bytes()).unwrap();
    let price = |agent: &str, model: &str| prices.of(model).filter(|_| agent == "claude");
    let Place(folder, file) = place();
    let mut logs = Logs::open(&folder.path().join("logs.db")).unwrap();
    let said = |name, model, input, cost| {
        let tokens = Tokens { input, cached: 500, wrote: 10, ..Tokens::default() };
        Answer { name, session: "one", model, at: 1_000, tokens, cost, ..Answer::default() }
    };
    // The second one is long, and the first two together are not.
    let all = [
        said("a", "opus", 100, None),
        said("b", "opus", 600, None),
        said("c", "new", 7, None),
        said("d", "new", 8, Some(9)),
    ];
    logs.read("claude", "/a", &At::default(), all.into_iter()).unwrap();
    let says = |all: Vec<Spending>| {
        let mut all: Vec<_> = all.into_iter().map(|it| (it.model, it.tokens, it.price)).collect();
        all.sort();
        all
    };
    let opus = 100_000 + 50_000 + 20_000 + 6_000_000 + 500_000 + 20_000;
    let is = [("new".into(), 17, None), ("new".into(), 18, Some(9)), ("opus".into(), 720, Some(opus))];
    assert_eq!(says(logs.used(0, 0, &price).unwrap().elsewhere), is);

    let mut store = Store::open(&file).unwrap();
    let one = thread(&mut store, "One");
    let mut ends = |model: &str, dollars| {
        let spent = Some(Spent { input: Some(600), cached: Some(500), output: Some(10), dollars, ..Spent::default() });
        let end = Ended { agent: "claude".into(), model: Some(model.into()), spent, ..Ended::default() };
        store.write(Keep::Soon, |w| w.add(one, ItemId::new(), None, Body::Ended(end))).unwrap();
    };
    ends("opus", None);
    ends("paid", Some(0.5));
    ends("new", None);
    let all = store.finder().unwrap().spent(0, &price).unwrap();
    let is = [("new".into(), 110, None), ("opus".into(), 110, Some(170_000)), ("paid".into(), 110, Some(500_000))];
    assert_eq!(says(all), is);
}

/// Some programs delete what they wrote down a month ago, and then it stands only here.
#[test]
fn what_was_read_stays_when_its_file_is_gone_and_when_nova_learns_to_read_more_of_it() {
    use nova_store::logs::{Answer, Logs, Place as At};
    let Place(folder, _file) = place();
    let file = folder.path().join("logs.db");
    // Codex gives its answers no name. The log of the first is still there, compressed since, and will say them anew.
    let there = folder.path().join("rollout-two.jsonl");
    std::fs::write(there.with_extension("jsonl.zst"), "").unwrap();
    // As the version before wrote it, before it kept what came from the cache.
    let old = [
        "CREATE TABLE files (path TEXT PRIMARY KEY, at INTEGER NOT NULL, session TEXT NOT NULL, model TEXT NOT NULL, nova INTEGER NOT NULL) WITHOUT ROWID",
        "CREATE TABLE talks (id INTEGER PRIMARY KEY, agent TEXT NOT NULL, session TEXT NOT NULL, model TEXT NOT NULL, nova INTEGER NOT NULL, maybe INTEGER NOT NULL, thing BLOB, gone INTEGER NOT NULL DEFAULT 0, UNIQUE (agent, session, model))",
        "CREATE TABLE answers (name BLOB PRIMARY KEY, talk INTEGER NOT NULL, at INTEGER NOT NULL, tokens INTEGER NOT NULL) WITHOUT ROWID",
        "INSERT INTO files VALUES ('/a', 90, 'one', 'opus', 0), ('/gone', 90, 'one', 'opus', 0), ('/rollout-gone', 90, 'three', 'sol', 0)",
        &format!("INSERT INTO files VALUES ('{}', 90, 'two', 'sol', 0)", there.display()),
        "INSERT INTO talks (id, agent, session, model, nova, maybe) VALUES (1, 'claude', 'one', 'opus', 0, 0), (2, 'codex', 'two', 'sol', 0, 0), (3, 'codex', 'three', 'sol', 0, 0)",
        "INSERT INTO answers VALUES (x'd720e32d47655177b65b42dd7f6e6445', 1, 1000, 40), (x'0b', 1, 1000, 500), (x'0c', 2, 1000, 7), (x'0d', 3, 1000, 9)",
    ];
    rusqlite::Connection::open(&file).unwrap().execute_batch(&old.join(";")).unwrap();
    let mut logs = Logs::open(&file).unwrap();
    assert!(logs.places().unwrap().is_empty(), "what still stands there is read once more");
    let said = Answer {
        name: "a",
        session: "one",
        model: "opus",
        nova: false,
        maybe: Some(false),
        at: 1_000,
        tokens: Tokens { input: 4, kept: 6, hour: 5, cached: 900, wrote: 30, thought: 20, ..Tokens::default() },
        ..Answer::default()
    };
    logs.read("claude", "/a", &At::default(), [said].into_iter()).unwrap();
    // Of the one whose log is gone, nobody knows any more what of it was written, and that is not said as if it was read.
    let is = |logs: &Logs| {
        let kinds = |it: &Spending| [it.tokens, it.cached, it.kept, it.wrote, it.thought];
        logs.used(0, 0, &free).unwrap().elsewhere.iter().map(kinds).collect::<Vec<_>>()
    };
    let all = vec![[40, 900, 6, 30, 20], [500, 0, 0, 0, 0], [9, 0, 0, 0, 0]];
    assert_eq!(is(&logs), all);
    drop(logs);
    let logs = Logs::open(&file).unwrap();
    assert_eq!((is(&logs), logs.places().unwrap().len()), (all.clone(), 1), "a second start changes nothing");

    // It cannot be written now. That is no reason to lose all of it.
    drop(logs);
    let other = rusqlite::Connection::open(&file).unwrap();
    other.execute_batch("PRAGMA journal_mode = delete; BEGIN EXCLUSIVE").unwrap();
    assert!(Logs::open(&file).is_err());
    drop(other);
    assert_eq!(is(&Logs::open(&file).unwrap()), all);
}

#[test]
fn what_nobody_told_stays_untold_until_somebody_tells_it() {
    use nova_model::health::Untold;
    use nova_store::logs::{Answer, Logs, Place as At};
    let Place(folder, _file) = place();
    let mut logs = Logs::open(&folder.path().join("logs.db")).unwrap();
    let mut says = |name: &str, thought: u64, untold: Untold| {
        let tokens = Tokens { input: 4, wrote: 30, thought, untold, ..Tokens::default() };
        let said = Answer { name, session: "one", model: "opus", at: 1_000, tokens, ..Answer::default() };
        logs.read("claude", "/a", &At::default(), [said].into_iter()).unwrap();
        let all = logs.used(0, 0, &free).unwrap().elsewhere;
        assert_eq!(all.len(), 1);
        (all[0].thought, all[0].untold)
    };
    let (thought, told) = (Untold { thought: true, ..Untold::default() }, Untold::default());
    assert_eq!(says("a", 0, thought), (0, thought));
    assert_eq!(says("a", 20, told), (20, told), "another log told it");
    assert_eq!(says("a", 0, thought), (20, told), "and what is known stays known");
    assert_eq!(says("b", 0, thought), (20, thought), "of two, one is not told, so this is a part");
    // An engine from before says nothing of it, and this one says it only where it is so.
    let sent = |untold| serde_json::to_string(&Spending { untold, ..Spending::default() }).unwrap();
    assert!(!sent(told).contains("untold") && sent(thought).contains(r#""untold":{"thought":true}"#));
    assert!((0..16).all(|bits| Untold::of(bits).bits() == bits));
}

#[test]
fn rows_of_another_program_are_read_on_from_the_last_one() {
    let Place(folder, _file) = place();
    let file = folder.path().join("theirs.db");
    let db = rusqlite::Connection::open(&file).unwrap();
    db.execute_batch("CREATE TABLE said (id INTEGER PRIMARY KEY, who TEXT, words TEXT); INSERT INTO said VALUES (1, 'a', 'one'), (2, 'a', 'two'), (5, 'b', 'five')").unwrap();
    let asks = ["SELECT max(id) FROM said", "SELECT id, who, words FROM said WHERE id > ? ORDER BY id"];
    let reads = |after: u64, most: usize| {
        let mut all = vec![];
        let ends = nova_store::logs::rows(&file, true, asks, after, &mut |who, words| {
            all.push(format!("{who} {}", String::from_utf8_lossy(words)));
            all.len() < most
        });
        (all, ends.unwrap())
    };
    assert_eq!(reads(0, 2), (vec!["a one".into(), "a two".into()], [2, 5]), "it stops when there is no more time");
    assert_eq!(reads(2, 9), (vec!["b five".into()], [5, 5]));
    assert_eq!(reads(5, 9), (vec![], [5, 5]));
    assert_eq!(reads(9, 9).0.len(), 3, "it was made anew");
    db.execute_batch("DELETE FROM said").unwrap();
    assert_eq!(reads(5, 9), (vec![], [0, 0]));
}

#[test]
fn what_was_deleted_before_anybody_read_it_is_missing_until_a_day_that_is_known() {
    use nova_store::logs::{Answer, Logs, Place as At};
    let Place(folder, _file) = place();
    let mut logs = Logs::open(&folder.path().join("logs.db")).unwrap();
    let begins = |logs: &Logs| logs.begins(100).unwrap().into_iter().map(|it| it.at).collect::<Vec<_>>();
    logs.whole("claude", 1_000, 300).unwrap();
    assert!(begins(&logs).is_empty(), "it was not at work before, so nothing is missing");
    let tokens = Tokens { input: 40, ..Tokens::default() };
    let old = Answer { name: "a", session: "one", model: "opus", at: 650, tokens, ..Answer::default() };
    logs.read("claude", "/a", &At::default(), [old].into_iter()).unwrap();
    assert_eq!(begins(&logs), [700]);
    logs.whole("claude", 1_300, 300).unwrap();
    assert_eq!(begins(&logs), [700], "read again in time, so nothing was lost in between");
    logs.whole("claude", 1_601, 300).unwrap();
    assert_eq!(begins(&logs), [1_301], "nobody read for longer than it keeps them");
    assert!(logs.begins(1_301).unwrap().is_empty());
    // Another program had read them before. It says from when on, and has nothing that is older than its first one.
    logs.told("claude", 200, 650, 1_300).unwrap();
    assert_eq!(begins(&logs), [1_301], "it stopped before");
    logs.told("claude", 400, 600, 1_301).unwrap();
    assert!(begins(&logs).is_empty(), "nothing is known of a time before that");
    logs.read("claude", "/b", &At::default(), [Answer { name: "b", at: 500, tokens, ..Answer::default() }].into_iter())
        .unwrap();
    assert_eq!(begins(&logs), [600]);
}

#[test]
fn how_often_a_sentence_was_given_is_known_by_day_for_four_weeks_and_then_as_a_sum() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let ids = [MemoryId::new(), MemoryId::new()];
    let write = |store: &mut Store, days: &[i64]| {
        let news = store.write(Keep::Soon, |w| {
            let today = w.now / 86_400_000;
            days.iter().try_for_each(|ago| w.gave(ids[0], today - ago, "a"))?;
            Ok(today)
        });
        let (today, news) = news.unwrap();
        assert!(news.rows.is_empty(), "no window hears of it");
        today
    };
    let given = |store: &mut Store, n: usize| {
        let all = store.write(Keep::Soon, |w| w.given(ids[n])).unwrap().0;
        all.into_iter().filter(|it| it.1 == "a").map(|it| (it.0, it.2)).collect::<Vec<_>>()
    };
    for id in ids {
        let one = |now| Memory::new(id, format!("Tea {}", id.0), None, None, now);
        store.write(Keep::Soon, |w| w.put_memory(one(w.now))).unwrap();
    }
    let today = write(&mut store, &[40, 40, 30, 27, 1, 0, 0, 0]);
    assert_eq!(given(&mut store, 0).len(), 5);
    drop(store);
    let mut store = Store::open(&file).unwrap();
    assert_eq!(given(&mut store, 0), [(0, 3), (today - 27, 1), (today - 1, 1), (today, 3)]);
    assert_eq!(given(&mut store, 1), []);
    write(&mut store, &[35, 0]);
    store.write(Keep::Soon, |w| w.gave(ids[0], today - 35, "b")).unwrap();
    drop(store);
    let mut store = Store::open(&file).unwrap();
    assert_eq!(given(&mut store, 0), [(0, 4), (today - 27, 1), (today - 1, 1), (today, 4)], "the sum grows");
    let all = store.write(Keep::Soon, |w| w.given(ids[0])).unwrap().0;
    assert_eq!(all[1], (0, "b".into(), 1), "each agent has its own");
    // A folder's sentence leaves no row behind, and so no numbers either.
    let id = MemoryId::new();
    store
        .write(Keep::Soon, |w| {
            w.put_memory(Memory::new(id, "Cups are blue".into(), Some("/shop".into()), None, w.now))?;
            w.gave(id, today, "a")?;
            w.delete_memory(id)
        })
        .unwrap();
    drop(store);
    let left = Store::open(&file).unwrap().write(Keep::Soon, |w| w.given(id)).unwrap().0;
    assert_eq!(left, []);
}

/// The lines of the newest moment as one reads them, and which were taken back.
fn reads(store: &mut Store, folder: Option<&str>) -> Vec<Vec<String>> {
    let all = store.write(Keep::Soon, |w| w.moments(folder, None, 50)).unwrap().0;
    let line = |it: &MomentLine| {
        let says = match &it.change {
            MomentChange::Added { text, .. } => format!("+ {text}"),
            MomentChange::Changed { was, text, .. } => format!("{was} > {text}"),
            MomentChange::Lasts { text, until, .. } => format!("{text} until {until:?}"),
            MomentChange::Gone { text, .. } => format!("- {text}"),
            MomentChange::Merged { was, text, .. } => format!("{} > {text}", was.join(" + ")),
            MomentChange::Slept { text, .. } => format!("{text} rests"),
            MomentChange::Woke { text, .. } => format!("{text} is back"),
            MomentChange::Unknown(it) => panic!("{it}"),
        };
        if it.back { format!("({says})") } else { says }
    };
    all.iter().map(|it| it.did.iter().map(line).collect()).collect()
}

/// The newest moment, and the number of this line in it.
fn line(store: &mut Store, at: usize) -> (MomentId, Option<i64>) {
    let it = store.write(Keep::Soon, |w| w.moments(None, None, 9)).unwrap().0.swap_remove(0);
    (it.id, Some(it.did[at].n))
}

/// The person forgets the sentence that says this.
fn forgets(store: &mut Store, text: &str) {
    let all = store.write(Keep::Soon, |w| w.all_memories()).unwrap().0;
    let id = all.into_iter().find(|it| it.text == text).unwrap().id;
    store.write(Keep::Disk, |w| w.delete_memory(id).and_then(|()| w.unsays_memory(id))).unwrap();
}

/// A night makes these one, which keeps the words of the first.
fn merges(store: &mut Store, was: &[Memory]) {
    let is = was[0].clone();
    let texts = was.iter().map(|it| it.text.clone()).collect();
    let change = MomentChange::Merged { id: is.id, was: texts, text: is.text.clone() };
    store.write(Keep::Disk, |w| w.tidies_memory(change, was, is)).unwrap();
}

/// So many days go by, and Nova is started again.
fn later(store: Store, file: &std::path::Path, days: i64) -> Store {
    drop(store);
    let db = rusqlite::Connection::open(file).unwrap();
    db.execute("UPDATE moments SET at = at - ?", [days * 24 * 3_600_000]).unwrap();
    drop(db);
    Store::open(file).unwrap()
}

fn note(store: &mut Store, text: &str, from: Option<ThingId>, over: Option<&Memory>) -> Memory {
    let id = MemoryId::new();
    store
        .write(Keep::Soon, |w| {
            if let Some(old) = over {
                w.delete_memory(old.id)?;
            }
            let over = over.map(|old| Box::new(old.clone()));
            w.put_memory(Memory { over, ..Memory::new(id, text.into(), None, from, w.now) })?;
            Ok(w.memory(id)?.unwrap())
        })
        .unwrap()
        .0
}

fn texts(store: &mut Store) -> Vec<String> {
    store.write(Keep::Soon, |w| Ok(w.all_memories()?.into_iter().map(|it| it.text).collect())).unwrap().0
}

#[test]
fn what_was_learned_stands_by_who_did_it_and_is_taken_back_whole_or_line_by_line() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let (one, two) = (ThingId::new(), ThingId::new());
    let tea = note(&mut store, "Tea is green", Some(one), None);
    let cup = note(&mut store, "Cups are blue", Some(one), Some(&tea));
    note(&mut store, "Never on Sundays", Some(two), None);
    let mine = note(&mut store, "Short answers", None, None);
    store.write(Keep::Soon, |w| w.put_memory(Memory { until: Some(w.now + 9), ..mine.clone() })).unwrap();
    // That an agent was given it is no change.
    store.write(Keep::Soon, |w| w.put_memory(Memory { used: 7, ..w.memory(cup.id)?.unwrap() })).unwrap();
    let mut all = reads(&mut store, None);
    all.sort();
    assert_eq!(all.len(), 3, "each has its own: {all:?}");
    assert_eq!(all[0], ["+ Never on Sundays"]);
    assert_eq!(all[2], ["+ Tea is green", "Tea is green > Cups are blue"]);
    assert!(all[1][0] == "+ Short answers" && all[1][1].starts_with("Short answers until Some"));
    assert_eq!(reads(&mut store, Some("/shop")), Vec::<Vec<String>>::new());

    let moments = store.write(Keep::Soon, |w| w.moments(None, None, 50)).unwrap().0;
    let of = |by| moments.iter().find(|it| it.by == by).unwrap().id;
    let before = store.write(Keep::Soon, |w| w.moments(None, Some((moments[0].at, moments[0].id)), 1)).unwrap().0;
    assert_eq!(before, moments[1..2], "and so on, a few at a time");
    // One line: what was there before is there again.
    let mut back = |id, line| store.write(Keep::Disk, |w| w.take_back_moment(id, line)).map(drop);
    let second = |by| Some(moments.iter().find(|it| it.by == by).unwrap().did[1].n);
    back(of(MomentBy::Session(one)), second(MomentBy::Session(one))).unwrap();
    assert!(back(of(MomentBy::Session(one)), second(MomentBy::Session(one))).is_err(), "only once");
    assert!(back(of(MomentBy::Session(one)), Some(7)).is_err());
    back(of(MomentBy::Person), second(MomentBy::Person)).unwrap();
    let mut left = texts(&mut store);
    left.sort();
    assert_eq!(left, ["Never on Sundays", "Short answers", "Tea is green"]);
    // The rest of it: the sentence has another id by now, and it is still the one that this line is about.
    store.write(Keep::Disk, |w| w.take_back_moment(of(MomentBy::Session(one)), None)).unwrap();
    assert!(!texts(&mut store).contains(&"Tea is green".into()));
    let all = reads(&mut store, None);
    assert!(all.contains(&vec!["(+ Tea is green)".into(), "(Tea is green > Cups are blue)".into()]), "{all:?}");
}

#[test]
fn of_a_whole_moment_goes_what_did_not_change_since_and_one_press_brings_it_back() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let one = Some(ThingId::new());
    let tea = note(&mut store, "Tea is green", one, None);
    let cup = note(&mut store, "Cups are blue", one, None);
    note(&mut store, "Cups are red", one, Some(&cup));
    let salt = note(&mut store, "Salt is white", one, None);
    store.write(Keep::Soon, |w| w.drops_memory(&salt, MomentBy::Session(one.unwrap()))).unwrap();
    store.write(Keep::Soon, |w| w.put_memory(Memory { text: "Tea is black".into(), ..tea.clone() })).unwrap();
    let of = |store: &mut Store| {
        let all = store.write(Keep::Soon, |w| w.moments(None, None, 9)).unwrap().0;
        all.into_iter().find(|it| it.by == MomentBy::Session(one.unwrap())).unwrap()
    };
    let id = of(&mut store).id;
    let before = texts(&mut store);
    for _ in 0..2 {
        store.write(Keep::Disk, |w| w.take_back_moment(id, None)).unwrap();
        assert_eq!(texts(&mut store), ["Tea is black"], "the person's own words stay");
        let back: Vec<_> = of(&mut store).did.iter().map(|it| it.back).collect();
        assert_eq!(back, [false, true, true, true, true], "and one sees what stayed");
        store.write(Keep::Disk, |w| w.moment_again(id, None)).unwrap();
        assert_eq!(texts(&mut store), before);
        assert!(of(&mut store).did.iter().all(|it| !it.back));
    }
    let first = Some(of(&mut store).did[0].n);
    let no = store.write(Keep::Disk, |w| w.take_back_moment(id, first)).unwrap_err().to_string();
    assert!(no.contains("Tea is green"), "{no}");
    assert!(store.write(Keep::Disk, |w| w.moment_again(id, None)).is_err(), "nothing was taken back");
}

/// After it was taken back, a line still has the words of what stands there again.
#[test]
fn what_the_person_forgets_is_not_in_a_line_that_was_taken_back_either() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let one = Some(ThingId::new());
    let old = note(&mut store, "Plums are sour", one, None);
    note(&mut store, "Plums are sweet", one, Some(&old));
    let (id, second) = line(&mut store, 1);
    store.write(Keep::Disk, |w| w.take_back_moment(id, second)).unwrap();
    assert_eq!(reads(&mut store, None), [["+ Plums are sour", "(Plums are sour > Plums are sweet)"]]);
    forgets(&mut store, "Plums are sour");
    assert!(reads(&mut store, None).is_empty(), "{:?}", reads(&mut store, None));

    // Two that a night made one, and the person made two again: only the one that they forget goes.
    let was = [note(&mut store, "Tea is green", one, None), note(&mut store, "The tea is green", one, None)];
    merges(&mut store, &was);
    let all = store.write(Keep::Soon, |w| w.moments(None, None, 9)).unwrap().0;
    let night = all.iter().find(|it| it.by == MomentBy::Night).unwrap().id;
    store.write(Keep::Disk, |w| w.take_back_moment(night, None)).unwrap();
    forgets(&mut store, "Tea is green");
    assert_eq!(reads(&mut store, None), [["+ The tea is green"]]);
}

/// Three became one, one of them had other words before, and all of it is older than what can be taken back.
#[test]
fn what_became_one_is_forgotten_with_all_that_it_came_from() {
    for (turned, days) in [(false, 0), (true, 0), (false, 40), (true, 40)] {
        let Place(_folder, file) = place();
        let mut store = Store::open(&file).unwrap();
        let one = Some(ThingId::new());
        let old = note(&mut store, "Plums were blue", one, None);
        let mut was = vec![
            note(&mut store, "Plums are red", one, Some(&old)),
            note(&mut store, "The plums are red", one, None),
            note(&mut store, "Red are the plums", one, None),
        ];
        if turned {
            was.reverse();
        }
        note(&mut store, "Tea is green", one, None);
        merges(&mut store, &was);
        let mut store = later(store, &file, days);
        forgets(&mut store, &was[0].text);
        assert_eq!(reads(&mut store, None), [["+ Tea is green"]], "{turned} {days}");
    }
}

/// The person gave it another end since then, or none.
#[test]
fn taking_back_never_undoes_what_the_person_did_later() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let one = Some(ThingId::new());
    let was = [note(&mut store, "Tea is green", one, None), note(&mut store, "The tea is green", one, None)];
    let lamp = note(&mut store, "Lamps cost 20", one, None);
    merges(&mut store, &was);
    store.write(Keep::Disk, |w| w.put_memory(Memory { text: "Lamps cost 30".into(), ..lamp.clone() })).unwrap();
    let ends = |store: &mut Store, until| {
        let set = |w: &mut nova_store::Write| {
            w.memories()?.into_iter().try_for_each(|it| w.put_memory(Memory { until, ..it }))
        };
        store.write(Keep::Disk, set).unwrap();
    };
    let far = Some(4_000_000_000_000);
    ends(&mut store, far);
    let all = store.write(Keep::Soon, |w| w.moments(None, None, 9)).unwrap().0;
    let of = |by: MomentBy| all.iter().find(|it| it.by == by).unwrap();
    let words = of(MomentBy::Person).did.iter().find(|it| matches!(it.change, MomentChange::Changed { .. })).unwrap().n;
    for (id, line) in [(of(MomentBy::Night).id, None), (of(MomentBy::Person).id, Some(words))] {
        assert!(store.write(Keep::Disk, |w| w.take_back_moment(id, line)).is_err());
    }
    let now = store.write(Keep::Soon, |w| w.memories()).unwrap().0;
    assert!(now.len() == 2 && now.iter().all(|it| it.until == far), "{now:?}");
    // As it was right after the night it can be.
    ends(&mut store, None);
    store.write(Keep::Disk, |w| w.take_back_moment(of(MomentBy::Night).id, None)).unwrap();
    assert_eq!(texts(&mut store).len(), 3);
    // The same the other way round.
    ends(&mut store, far);
    assert!(store.write(Keep::Disk, |w| w.moment_again(of(MomentBy::Night).id, None)).is_err());
    assert_eq!(texts(&mut store).len(), 3);
}

#[test]
fn after_a_month_nothing_is_done_once_more() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let old = note(&mut store, "Tea is green", None, None);
    store.write(Keep::Disk, |w| w.put_memory(Memory { text: "Tea is black".into(), ..old.clone() })).unwrap();
    let (id, second) = line(&mut store, 1);
    store.write(Keep::Disk, |w| w.take_back_moment(id, second)).unwrap();
    let mut store = later(store, &file, 40);
    assert!(store.write(Keep::Disk, |w| w.moment_again(id, second)).is_err());
    assert_eq!(texts(&mut store), ["Tea is green"]);
}

/// The window that asks still has the list from before.
#[test]
fn a_line_keeps_its_number_when_another_one_goes() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let one = Some(ThingId::new());
    for text in ["Tea is green", "Cups are blue", "Salt is white"] {
        note(&mut store, text, one, None);
    }
    let (id, cups) = line(&mut store, 1);
    let (_, salt) = line(&mut store, 2);
    forgets(&mut store, "Tea is green");
    store.write(Keep::Disk, |w| w.take_back_moment(id, cups)).unwrap();
    assert_eq!(texts(&mut store), ["Salt is white"]);
    forgets(&mut store, "Salt is white");
    std::thread::sleep(std::time::Duration::from_millis(5));
    note(&mut store, "Rice is dry", one, None);
    assert!(store.write(Keep::Disk, |w| w.take_back_moment(id, salt)).is_err(), "no other line has its number");
    assert_eq!(texts(&mut store), ["Rice is dry"]);
}

/// A project has it otherwise, and for all others the sentence about everything stays.
#[test]
fn what_did_not_go_does_not_come_back_a_second_time() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let all = note(&mut store, "Answer in French", None, None);
    let shop = Some("/shop".to_owned());
    let own = Memory {
        over: Some(Box::new(all.clone())),
        ..Memory::new(MemoryId::new(), "Answer in German".into(), shop, Some(ThingId::new()), all.made)
    };
    store.write(Keep::Disk, |w| w.put_memory(own)).unwrap();
    let id = store.write(Keep::Soon, |w| w.moments(Some("/shop"), None, 9)).unwrap().0[0].id;
    let has = |store: &mut Store| {
        let mut has = texts(store);
        has.sort();
        has
    };
    for _ in 0..2 {
        store.write(Keep::Disk, |w| w.take_back_moment(id, None)).unwrap();
        assert_eq!(has(&mut store), ["Answer in French"]);
        assert!(store.write(Keep::Soon, |w| w.memory(all.id)).unwrap().0.is_some(), "it is the same one");
        store.write(Keep::Disk, |w| w.moment_again(id, None)).unwrap();
        assert_eq!(has(&mut store), ["Answer in French", "Answer in German"]);
    }
    forgets(&mut store, "Answer in German");
    assert_eq!(reads(&mut store, None), [["+ Answer in French"]], "that one holds, and so does its line");
    assert_eq!(reads(&mut store, Some("/shop")), Vec::<Vec<String>>::new());
}

/// The one that stays was there already, also with other words, and the other one had to go for it.
#[test]
fn both_stand_again_when_one_had_to_go_for_the_other() {
    for words in ["We ship on Mondays", "We only ship on Mondays"] {
        let Place(_folder, file) = place();
        let mut store = Store::open(&file).unwrap();
        let mine = note(&mut store, "We only ship on Mondays", None, None);
        let other = note(&mut store, "They ship on Sundays", Some(ThingId::new()), None);
        let over = Some(Box::new(other.clone()));
        let now = Memory { over, text: words.into(), ..mine.clone() };
        store.write(Keep::Disk, |w| w.delete_memory(other.id).and_then(|()| w.put_memory(now))).unwrap();
        let all = store.write(Keep::Soon, |w| w.moments(None, None, 9)).unwrap().0;
        let its = |it: &&Moment| it.did.iter().any(|it| matches!(it.change, MomentChange::Changed { .. }));
        let it = all.iter().find(its).unwrap();
        let line = it.did.iter().find(|it| matches!(it.change, MomentChange::Changed { .. })).map(|it| it.n);
        let both = store.write(Keep::Disk, |w| w.take_back_moment(it.id, line)).unwrap().0;
        assert_eq!((both.len(), &both[0].1.text), (1, &other.text));
        let mut has = texts(&mut store);
        has.sort();
        assert_eq!(has, ["They ship on Sundays", "We only ship on Mondays"], "{words}");
        let mine = store.write(Keep::Soon, |w| w.memory(mine.id)).unwrap().0.unwrap();
        assert!(mine.over.is_none(), "{mine:?}");
    }
}

#[test]
fn what_was_removed_is_not_put_over_what_stands_there_now_and_not_after_a_month() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let tea = note(&mut store, "Tea is green", None, None);
    let (id, first) = line(&mut store, 0);
    store.write(Keep::Disk, |w| w.take_back_moment(id, first)).unwrap();
    store.write(Keep::Disk, |w| w.put_memory(Memory { text: "Tea is black".into(), ..tea.clone() })).unwrap();
    assert!(store.write(Keep::Disk, |w| w.moment_again(id, first)).is_err());
    assert_eq!(texts(&mut store), ["Tea is black"]);
    store.write(Keep::Disk, |w| w.delete_memory(tea.id)).unwrap();
    let mut store = later(store, &file, 40);
    assert!(store.write(Keep::Disk, |w| w.moment_again(id, first)).is_err());
    assert_eq!(texts(&mut store), Vec::<String>::new());
}

/// Whatever took its place names it, also in a line about something else.
#[test]
fn no_word_of_what_is_forgotten_is_left_anywhere_in_the_file() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let all = note(&mut store, "Plums are sour", None, None);
    let over = Some(Box::new(all.clone()));
    let own =
        Memory { over, ..Memory::new(MemoryId::new(), "Tea is green".into(), Some("/shop".into()), None, all.made) };
    store.write(Keep::Disk, |w| w.put_memory(own.clone())).unwrap();
    let until = Some(4_000_000_000_000);
    store.write(Keep::Disk, |w| w.put_memory(Memory { until, ..w.memory(own.id)?.unwrap() })).unwrap();
    forgets(&mut store, "Plums are sour");
    let is = store.write(Keep::Soon, |w| w.memory(own.id)).unwrap().0.unwrap();
    assert!(is.over.is_none() && is.until == until, "{is:?}");
    drop(store);
    let db = rusqlite::Connection::open(&file).unwrap();
    let many = "SELECT (SELECT count(*) FROM rows WHERE instr(json, 'Plums'))
                + (SELECT count(*) FROM moment_lines WHERE instr(json || coalesce(was, '') || coalesce(after, ''), 'Plums'))";
    assert_eq!(db.query_row(many, [], |r| r.get::<_, i64>(0)).unwrap(), 0);
}

#[test]
fn what_the_person_forgets_leaves_no_word_and_what_an_agent_forgot_can_come_back() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let one = ThingId::new();
    let old = note(&mut store, "Plums are sour", Some(one), None);
    let new = note(&mut store, "Plums are sweet", Some(one), Some(&old));
    let tea = note(&mut store, "Tea is green", Some(one), None);
    store.write(Keep::Disk, |w| w.drops_memory(&tea, MomentBy::Session(one))).unwrap();
    assert_eq!(reads(&mut store, None)[0].last().unwrap(), "- Tea is green");
    assert!(store.write(Keep::Disk, |w| w.delete_memory(new.id).and_then(|()| w.unsays_memory(new.id))).unwrap().0);
    assert_eq!(reads(&mut store, None), [["+ Tea is green", "- Tea is green"]], "nor of what it took the place of");
    let (id, gone) = line(&mut store, 1);
    store.write(Keep::Disk, |w| w.take_back_moment(id, gone)).unwrap();
    assert_eq!(texts(&mut store), ["Tea is green"]);
    drop(store);
    let all = [file.clone(), file.with_file_name(format!("{}-wal", file.file_name().unwrap().display()))];
    for file in all.iter().filter_map(|it| std::fs::read(it).ok()) {
        assert!(!file.windows(5).any(|it| it == b"Plums"), "not in the file either");
    }
}

/// A store of a version that knew of no moments, and one whose moments are old.
#[test]
fn older_sentences_have_their_moments_and_old_ones_go() {
    let Place(_folder, file) = place();
    let mut store = Store::open(&file).unwrap();
    let (one, day) = (ThingId::new(), 86_400_000);
    let mut at = |text: &str, ago: i64, from| {
        let new = |now| Memory::new(MemoryId::new(), text.into(), None, from, now - ago * day);
        store.write(Keep::Soon, |w| w.put_memory(new(w.now))).unwrap();
    };
    at("Cups are blue", 40, Some(one));
    at("Tea is green", 40, Some(one));
    at("Never on Sundays", 3, Some(one));
    at("Short answers", 400, None);
    store.write(Keep::Soon, |w| w.put_memory(Memory::new(WANTS, "Be kind".into(), None, None, w.now))).unwrap();
    drop(store);
    let db = rusqlite::Connection::open(&file).unwrap();
    db.execute_batch("DROP TABLE moments; DROP TABLE moment_lines;").unwrap();
    drop(db);
    let mut store = Store::open(&file).unwrap();
    assert_eq!(reads(&mut store, None), [vec!["+ Never on Sundays"], vec!["+ Cups are blue", "+ Tea is green"]]);
    let all = store.write(Keep::Soon, |w| w.moments(None, None, 9)).unwrap().0;
    assert!(all[0].until.is_some() && all[1].until.is_none(), "a month, and not for ever");
    assert_eq!(texts(&mut store).len(), 4, "a sentence stays when its moment goes");
    // What was added can be removed whole, however old. After an hour no word of it is left.
    store.write(Keep::Soon, |w| w.take_back_moment(all[1].id, None)).unwrap();
    assert_eq!((texts(&mut store).len(), reads(&mut store, None).len()), (2, 2));
    rusqlite::Connection::open(&file).unwrap().execute("UPDATE moment_lines SET back = back - 3700000", []).unwrap();
    assert_eq!(reads(&mut store, None), [["+ Never on Sundays"]]);
}
