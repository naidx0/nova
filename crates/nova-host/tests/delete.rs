//! Deleted means gone: at once, for everybody, whatever still runs in it, and whenever the host is killed.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::{puppet::*, *};
use nova_agents::Event;
use nova_model::*;
use std::{path::Path, time::Duration};
use tokio::time::{Instant, sleep};

/// How much of what was deleted is still in the file, and whether the host still works on it.
fn left(folder: &Path) -> (i64, i64) {
    let db = rusqlite::Connection::open(folder.join("nova.db")).unwrap();
    db.busy_timeout(Duration::from_secs(5)).unwrap();
    let items =
        "SELECT count(*) FROM items WHERE key >> 32 NOT IN (SELECT key FROM rows WHERE json LIKE '{\"thing\"%')";
    let count = |sql: &str| db.query_row(sql, [], |r| r.get(0)).unwrap();
    (count(items), count("SELECT count(*) FROM clearing"))
}

async fn until_cleared(folder: &Path) {
    let end = Instant::now() + LONG_ENOUGH;
    while left(folder) != (0, 0) {
        assert!(Instant::now() < end, "still there: {:?}", left(folder));
        sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_left_of_a_thread_that_is_deleted_while_its_agent_talks() {
    let folder = tempfile::tempdir().unwrap();
    let (a, mut programs) = Puppet::new("a", Duration::ZERO);
    let _host = Here::start(folder.path(), &[&a]);
    let mut w = Window::open(folder.path());
    for _ in 0..20 {
        let thing = w.thread_with(pick_of("a")).await;
        w.say(thing, "go").await;
        let mut p = programs.next().await;
        p.begin().await;
        let talk = tokio::spawn(async move {
            for n in 0..2_000 {
                p.words(&format!("p{n}"), "topsecret").await;
                p.tell(Event::Ready { resume: Some(format!("talk {n}")), model: None }).await;
            }
        });
        w.until("words", |w| w.words(thing).len() > 3).await;
        // The window looks for every item that comes after this.
        w.ok(Act::Delete { id: thing }).await;
        w.wait(50).await;
        talk.abort();
    }
    until_cleared(folder.path()).await;
    let found = w.got.len();
    w.send(Up::Get { id: 1, get: Get::Find { text: "topsecret".into(), count: 200 } });
    w.until("an answer", |w| w.got.len() > found).await;
    assert_eq!(w.got.last(), Some(&Got::Find(vec![])));
    let db = rusqlite::Connection::open(folder.path().join("nova.db")).unwrap();
    let count =
        |table: &str| db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get::<_, i64>(0)).unwrap();
    // The one name is that of the main agent.
    assert_eq!(["items", "turns", "talks", "words_docsize"].map(count), [0, 0, 0, 1]);
}

/// A window that opens a thread just as another one deletes it, over and over.
#[tokio::test]
async fn a_window_that_opens_it_too_late_gets_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let _host = Engine::start(folder.path());
    let (mut one, mut two) = (Window::open(folder.path()), Window::open(folder.path()));
    for _ in 0..30 {
        let thing = one.make(Kind::Room).await;
        one.say(thing, "hello").await;
        two.until("the row", |w| w.things.contains_key(&thing)).await;
        two.send(Up::Open { thing, since: None, last: 9 });
        one.ok(Act::Delete { id: thing }).await;
        two.until("that it is gone", |w| w.gone.contains(&thing)).await;
        let before = two.items.remove(&thing).is_some();
        // Asked for only now, after it heard: also nothing.
        two.send(Up::Open { thing, since: None, last: 9 });
        let _ = two.act(Act::Seen { id: thing }).await;
        assert!(!two.items.contains_key(&thing), "answered again (before: {before})");
    }
}

#[tokio::test]
async fn killed_again_and_again_while_it_clears_away_it_goes_on_and_nobody_sees_anything_of_it() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let (thing, stays) = (w.make(Kind::Room).await, w.make(Kind::Room).await);
    for _ in 0..25 {
        w.say(thing, &"unforgettable ".repeat(20_000)).await;
    }
    w.say(stays, "unforgettable too").await;
    w.send(Up::Do(Do { id: ActId::new(), act: Act::Delete { id: thing } }));
    let mut kills = 0;
    while kills < 5 || left(folder.path()) != (0, 0) {
        w.wait(kills * 5 % 23).await;
        host.kill_and_start();
        kills += 1;
        let mut new = Window::open(folder.path());
        new.until("the list", |w| w.things.contains_key(&stays)).await;
        if new.things.contains_key(&thing) {
            // Killed before the act was kept: it comes again by itself.
            continue;
        }
        new.send(Up::Open { thing, since: None, last: 100 });
        new.send(Up::Get { id: 1, get: Get::Find { text: "unforgettable".into(), count: 9 } });
        new.until("both answers", |w| w.got.len() == 1 && w.items.contains_key(&thing)).await;
        assert!(new.items[&thing].is_empty());
        assert!(matches!(&new.got[0], Got::Find(all) if all.len() == 1 && all[0].thing == stays), "{:?}", new.got);
        assert!(kills < 200, "it never gets done: {:?}", left(folder.path()));
    }
    until_cleared(folder.path()).await;
}
