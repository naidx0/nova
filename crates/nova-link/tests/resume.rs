//! An already open page need not cross the line again when only the line changed.
#![allow(clippy::unwrap_used)]

use nova_link::{Door, Local, Out, connect, open};
use nova_model::{Down, Host, HostId, PROTOCOL, Since, StartId, ThingId, Up};
use std::{collections::HashMap, time::Duration};
use tokio::time::timeout;

#[tokio::test]
async fn only_a_complete_page_can_resume_across_restarts_and_a_rejected_cursor_reloads() {
    let folder = tempfile::tempdir().unwrap();
    let local = Local::of(folder.path()).unwrap();
    let mut door = local.listen().unwrap();
    let (up, mut news) = connect(local, "window");
    let host = Host {
        id: HostId::new(),
        name: "test".into(),
        system: "test".into(),
        laptop: false,
        made: None,
        version: "0".into(),
    };
    let [ready, partial, waiting] = std::array::from_fn(|_| ThingId::new());
    let start = StartId::new();
    let since = |rev| Some(Since { start, rev, half: None, tail: None });
    let check = async {
        for (i, engine) in [start, start, StartId::new(), StartId::new()].into_iter().enumerate() {
            let (mut ear, line, send) = open(door.next().await.unwrap());
            let job = tokio::spawn(send);
            assert!(matches!(ear.next::<Up>().await.unwrap(), Up::Hello { .. }));
            let welcome = Down::Welcome { host: host.clone(), start: engine, nova: ThingId::new(), protocol: PROTOCOL };
            line.send(Out::words(&welcome).unwrap());
            assert_eq!(news.recv().await, Some(welcome));
            if i == 0 {
                for (thing, since) in [(ready, None), (partial, None), (waiting, since(3))] {
                    up.send(Up::Open { thing, since, last: 50 }).unwrap();
                }
            }
            let mut requests = HashMap::new();
            for _ in 0..3 {
                let Up::Open { thing, since, last } = ear.next().await.unwrap() else { panic!("expected Open") };
                requests.insert(thing, (since, last));
            }
            assert_eq!(requests[&partial].1, 50);
            assert_eq!(requests[&waiting], (since(3), 50));
            assert_eq!(requests[&ready].1, if matches!(i, 1 | 2) { 0 } else { 50 });
            if i == 3 {
                assert_eq!(requests[&ready], (None, 50));
            } else if i > 0 {
                assert_eq!(requests[&ready].0, since(7));
            } else {
                for (thing, rev) in [(ready, 7), (partial, 0)] {
                    let page = Down::Items { thing, rev, older: Some(false), anew: true, items: vec![] };
                    line.send(Out::words(&page).unwrap());
                    assert_eq!(news.recv().await, Some(page));
                }
            }
            if i == 2 {
                // A restored database cannot vouch for this revision. Do not show a blank page.
                let reset = Down::Items { thing: ready, rev: 2, older: Some(false), anew: true, items: vec![] };
                line.send(Out::words(&reset).unwrap());
                assert!(matches!(news.recv().await, Some(Down::Bye { .. })));
                job.abort();
                continue;
            }
            drop(ear);
            job.abort();
            assert!(matches!(news.recv().await, Some(Down::Bye { .. })));
        }
    };
    timeout(Duration::from_secs(4), check).await.unwrap();
}

#[tokio::test]
async fn a_guests_revision_lasts_for_only_one_connection_even_if_the_engine_stays_up() {
    let folder = tempfile::tempdir().unwrap();
    let local = Local::of(folder.path()).unwrap();
    let mut door = local.listen().unwrap();
    let (up, mut news) = connect(local, "guest");
    let host = Host {
        id: HostId::new(),
        name: "test".into(),
        system: "test".into(),
        laptop: false,
        made: None,
        version: "0".into(),
    };
    let welcome = Down::Welcome { host, start: StartId::new(), nova: ThingId(uuid::Uuid::nil()), protocol: PROTOCOL };
    let thing = ThingId::new();
    let ask = Up::Open { thing, since: None, last: 100 };
    let page = Down::Items { thing, rev: 2, older: Some(false), anew: true, items: vec![] };
    let check = async {
        for visit in 0..3 {
            let (mut ear, line, send) = open(door.next().await.unwrap());
            let job = tokio::spawn(send);
            assert!(matches!(ear.next::<Up>().await.unwrap(), Up::Hello { .. }));
            line.send(Out::words(&welcome).unwrap());
            assert_eq!(news.recv().await, Some(welcome.clone()));
            if visit == 0 {
                up.send(ask.clone()).unwrap();
                up.send(Up::Watch { since: None }).unwrap();
            }
            assert_eq!(ear.next::<Up>().await.unwrap(), ask, "the whole guest page on visit {visit}");
            assert_eq!(ear.next::<Up>().await.unwrap(), Up::Watch { since: None });
            let rows = Down::Rows { rev: 3, anew: true, rows: vec![] };
            for part in [page.clone(), rows] {
                line.send(Out::words(&part).unwrap());
                assert_eq!(news.recv().await, Some(part));
            }
            drop(ear);
            job.abort();
            assert!(matches!(news.recv().await, Some(Down::Bye { .. })));
        }
    };
    timeout(Duration::from_secs(5), check).await.unwrap();
}
