//! How much of its file the Inbox goes through. There can be a hundred thousand letters in it, and while one looks at it the feed
//! is asked for again with each that comes.
#![allow(clippy::unwrap_used)]

use crate::{Brain, CAME, Came, Look};
use nova_model::brain::{DoTalk, Kind};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering::Relaxed},
};

const NOW: i64 = 1_800_000_000_000;
const HOUR: i64 = 3_600_000;

/// One letter an hour, from a few people to three mailboxes. Some came in one moment, some ask, some were read or cleared and in
/// some the person wrote last.
fn brain(letters: i64) -> (tempfile::TempDir, Brain) {
    let folder = tempfile::tempdir().unwrap();
    let mut it = Brain::open(&folder.path().join("brain.db")).unwrap();
    let feeds = ["home", "work", "club"];
    for feed in feeds {
        it.feed(feed, Kind::Mail, feed, "").unwrap();
    }
    let one = |n: i64| Came {
        ext: n.to_string(),
        talk: n.to_string(),
        title: format!("About {n}"),
        handle: format!("{}@example.com", n % 9),
        at: NOW - (n - i64::from(n % 5 == 0)) * HOUR,
        text: "Shall we?".into(),
        bulk: n % 3 == 0,
        asks: Some(n % 50 == 7),
        mine: n % 11 == 4,
        to: if n % 11 == 4 { vec!["other".into()] } else { vec![] },
        ..Came::default()
    };
    // Each at its time: what is old when it comes is not open.
    for days in (1..=letters).collect::<Vec<_>>().chunks(240).rev() {
        for (at, feed) in feeds.into_iter().enumerate() {
            let all: Vec<_> = days.iter().filter(|n| **n as usize % 3 == at).map(|n| one(*n)).collect();
            it.put(feed, &all, None, NOW - days[0] * HOUR).unwrap();
        }
    }
    let all: Vec<i64> = {
        let mut ids = it.db.prepare("SELECT id FROM talks ORDER BY id").unwrap();
        ids.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
    };
    let some = |part: i64, left: i64| all.iter().copied().filter(|id| id % part == left).collect::<Vec<_>>();
    it.does(&some(3, 1), &DoTalk::Seen, "you", NOW).unwrap();
    it.does(&some(13, 2), &DoTalk::Done, "you", NOW).unwrap();
    it.does(&some(17, 3), &DoTalk::Later(NOW + HOUR), "you", NOW).unwrap();
    (folder, it)
}

/// Who waits stands first, and then it goes by time. Of two that came in one moment the one that was here first is above, and
/// it stays there when it is read.
#[test]
fn everything_has_the_same_letters_in_the_same_order_as_when_all_are_sorted() {
    let (_folder, mut it) = brain(700);
    for away in [false, true] {
        it.is_away("club", away).unwrap();
        let sql = format!(
            "SELECT t.id FROM talks t JOIN feeds f ON f.key = t.feed WHERE t.stand < 2 AND f.away = 0 AND {CAME}
             ORDER BY t.waits DESC, t.at DESC, t.id"
        );
        let mut all = it.db.prepare(&sql).unwrap();
        let all: Vec<i64> = all.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert!(all.len() > 300, "{}", all.len());
        for count in [1, 5, 60, 250, all.len() as u32 - 1, all.len() as u32, 5_000] {
            let seen = it.stream(&Look { count, ..Look::default() }, NOW).unwrap();
            let ids: Vec<i64> = seen.talks.iter().map(|it| it.id).collect();
            assert_eq!(ids, all[..all.len().min(count as usize)], "{count}");
            assert_eq!(seen.more, all.len() > count as usize, "{count}");
        }
    }
}

/// For the sixty that one sees all were put in order each time.
#[test]
fn a_look_at_everything_reads_a_page_and_not_all_there_are() {
    let steps = |letters| {
        let (_folder, mut it) = brain(letters);
        let count = Arc::new(AtomicU64::new(0));
        let each = count.clone();
        let tick = move || {
            each.fetch_add(1, Relaxed);
            false
        };
        it.db.progress_handler(1, Some(tick)).unwrap();
        let mut cost = [0; 2];
        // The first time also reads the shape of the file.
        for cost in &mut cost {
            count.store(0, Relaxed);
            assert_eq!(it.stream(&Look { count: 60, ..Look::default() }, NOW).unwrap().talks.len(), 60);
            *cost = count.load(Relaxed);
        }
        cost[1]
    };
    let (few, many) = (steps(1_000), steps(4_000));
    assert!(many < few * 3 / 2, "{few} steps with a thousand letters, {many} with four thousand");
}
