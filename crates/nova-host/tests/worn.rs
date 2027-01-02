//! A session whose own memory in its program got slow: it begins fresh between two turns, with a summary, and says so once.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::{Engine, Window, told};
use nova_model::*;
use std::path::Path;

const FRESH: &str = "Pretend started fresh with a summary.";

async fn desk() -> (tempfile::TempDir, Engine, Window, ThingId) {
    let folder = tempfile::tempdir().unwrap();
    let host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let thing = w.thread().await;
    w.look_at(thing).await;
    (folder, host, w, thing)
}

fn starts(folder: &Path) -> usize {
    told(folder).iter().filter(|it| it.starts_with("start ")).count()
}

/// It is made shorter, and what is left is more than a third of what it may hold.
async fn shorter(w: &mut Window, thing: ThingId, full: u32, left: u32, nth: usize) {
    w.say(thing, &format!("full {full}\npacks {left}\nshorten\nsay Shorter")).await;
    w.ended(thing, nth).await;
}

#[tokio::test]
async fn one_that_stays_full_twice_in_a_row_begins_fresh_with_the_next_message() {
    let (folder, _host, mut w, thing) = desk().await;
    w.say(thing, "say The till has to round up").await;
    w.ended(thing, 1).await;
    shorter(&mut w, thing, 79, 40, 2).await;
    w.say(thing, "say Once is no sign").await;
    w.ended(thing, 3).await;
    assert_eq!(starts(folder.path()), 1);
    shorter(&mut w, thing, 79, 40, 4).await;
    w.say(thing, "say I go on").await;
    w.ended(thing, 5).await;
    assert_eq!(starts(folder.path()), 2);
    let notes: Vec<_> = w.notes(thing).into_iter().filter(|it| *it != SHORTENED).collect();
    assert_eq!(notes, [FRESH], "one quiet line");
    let about = told(folder.path()).into_iter().rfind(|it| it.starts_with("about ")).unwrap();
    assert!(about.contains("The till has to round up"), "{about}");
    assert_eq!(w.words(thing).last(), Some(&"I go on"));
    // From here on it counts anew.
    w.say(thing, "say And on").await;
    w.ended(thing, 6).await;
    assert_eq!(starts(folder.path()), 2);
}

#[tokio::test]
async fn one_that_has_room_again_stays_and_the_tenth_time_begins_fresh() {
    let (folder, _host, mut w, thing) = desk().await;
    for nth in 1..=10 {
        assert_eq!(starts(folder.path()), usize::from(nth > 1), "{nth}");
        shorter(&mut w, thing, 79, 8, nth).await;
    }
    w.say(thing, "say I go on").await;
    w.ended(thing, 11).await;
    assert_eq!(starts(folder.path()), 2);
    assert_eq!(w.thing(thing).fill.map_or(0, |it| it.shortened), 0);
}

/// What runs on for it would end with its program.
#[tokio::test]
async fn while_something_runs_behind_it_stays_as_it_is() {
    let (folder, _host, mut w, thing) = desk().await;
    for nth in 1..=10 {
        shorter(&mut w, thing, 79, 8, nth).await;
    }
    w.say(thing, "behind npm run watch => it watches\nsay It runs").await;
    w.ended(thing, 11).await;
    let before = starts(folder.path());
    w.say(thing, "full 79\npacks 40\nshorten\nsay One").await;
    w.ended(thing, 12).await;
    w.say(thing, "full 79\npacks 40\nshorten\nsay Two").await;
    w.ended(thing, 13).await;
    w.say(thing, "say I go on").await;
    w.ended(thing, 14).await;
    assert_eq!(starts(folder.path()), before);
}

/// Forty turns that each need an eighth of the memory, in a program that is still two fifths full after it compacted. Before
/// there was a fresh start it compacted nine times.
#[tokio::test]
async fn a_long_session_compacts_less_often() {
    let (_folder, _host, mut w, thing) = desk().await;
    for n in 1..=40 {
        w.say(thing, &format!("packs 40\nsay Turn {n}\ngrows 12")).await;
        w.ended(thing, n).await;
    }
    let notes = w.notes(thing);
    let times = |note: &str| notes.iter().filter(|it| **it == note).count();
    println!("compacted {} times, began fresh {} times", times(SHORTENED), times(FRESH));
    assert_eq!(w.words(thing).len(), 40, "each is answered once");
    assert!(times(SHORTENED) <= 7 && times(FRESH) <= 3, "{notes:?}");
}
