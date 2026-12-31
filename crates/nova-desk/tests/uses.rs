//! The computer of a session hears when it was used last, whoever has it open, and never at what time.
#![allow(clippy::unwrap_used)]

use nova_desk::*;
use nova_model::{Uses, drafts::LONG, *};

use crate::sees::World;

const MINUTE: Ms = 60_000;

/// What was told since then.
fn told(w: &World, since: usize) -> Vec<Uses> {
    w.app.ups[since..].iter().filter_map(|up| if let Up::Uses(it) = up { Some(it.clone()) } else { None }).collect()
}

pub fn ago(w: &World, since: usize, thing: ThingId) -> Option<Ms> {
    let all = told(w, since);
    all.iter().rev().flat_map(|it| &it.things).find(|it| it.0 == thing).map(|it| it.1)
}

/// So much later, with all that is due until then.
pub fn later(w: &mut World, time: Ms) {
    let until = w.app.now + time;
    while let Some(due) = w.app.desk.due().filter(|due| *due <= until) {
        w.app.now = w.app.now.max(due);
        w.rest();
    }
    w.app.now = until;
    w.rest();
}

/// Two sessions, the second one in front, and all that was to tell is told.
fn two() -> (World, ThingId, ThingId) {
    let mut w = World::new(1);
    let (a, b) = (w.thread(0, "Till"), w.thread(0, "Shop"));
    later(&mut w, 2 * MINUTE);
    later(&mut w, 2 * MINUTE);
    (w, a, b)
}

#[test]
fn a_window_says_at_once_that_it_tells_what_is_used() {
    let w = World::new(1);
    let all = told(&w, 0);
    assert_eq!(all.len(), 1);
    assert_eq!((all[0].things.len(), all[0].only_here.len()), (0, 0));
}

#[test]
fn what_was_read_is_told_as_so_long_ago_and_at_most_once_a_minute() {
    let (mut w, a, b) = two();
    let since = w.app.ups.len();
    w.app.desk.go(View::Thing(a));
    w.rest();
    // It was in front until now, and the other one is from now on.
    assert_eq!((ago(&w, since, b), ago(&w, since, a)), (Some(0), Some(0)));
    let since = w.app.ups.len();
    later(&mut w, 10_000);
    w.app.desk.go(View::Thing(b));
    w.rest();
    assert_eq!(told(&w, since).len(), 0, "not again so soon");
    later(&mut w, 2 * MINUTE);
    assert_eq!(told(&w, since).len(), 1);
    assert_eq!(ago(&w, since, a), Some(2 * MINUTE));
    // Nobody does anything, so there is nothing to say and nothing to wake up for.
    let since = w.app.ups.len();
    later(&mut w, 60 * MINUTE);
    assert_eq!(told(&w, since).len(), 0);
    assert_eq!(w.app.desk.due(), None);
}

/// That one was here a minute longer is no reason for a picture. Words that only this window has are told at once.
#[test]
fn what_is_used_wakes_no_window_and_words_that_only_it_has_wait_for_nothing() {
    let (mut w, a, _) = two();
    later(&mut w, 60 * MINUTE);
    w.app.desk.somebody_is_here();
    w.rest();
    w.app.now += 10_000;
    w.app.desk.somebody_is_here();
    w.rest();
    assert_eq!(w.app.desk.due(), None, "it wakes only to say that somebody was here");
    let since = w.app.ups.len();
    w.app.desk.attach(a, vec!["C:/shop/till.png".into()]);
    w.rest();
    assert_eq!(told(&w, since).last().map(|it| it.only_here.clone()), Some(vec![a]));
}

#[test]
fn a_press_typing_and_scrolling_are_use() {
    let does: [fn(&mut Desk, ThingId); 3] =
        [|d, _| d.somebody_is_here(), |d, it| d.typed(it, "And"), |d, it| d.scrolled_up(it)];
    for act in does {
        let (mut w, a, b) = two();
        later(&mut w, 60 * MINUTE);
        let since = w.app.ups.len();
        act(&mut w.app.desk, b);
        w.rest();
        assert_eq!((ago(&w, since, b), ago(&w, since, a)), (Some(0), None));
    }
}

/// What lies behind another program is not read. When one looked away counts.
#[test]
fn a_window_that_nobody_looks_at_uses_nothing() {
    let (mut w, a, b) = two();
    later(&mut w, 60 * MINUTE);
    let since = w.app.ups.len();
    w.app.desk.focus(false);
    w.rest();
    assert_eq!(ago(&w, since, b), Some(0));
    let since = w.app.ups.len();
    w.app.desk.somebody_is_here();
    w.app.desk.go(View::Thing(a));
    later(&mut w, 10 * MINUTE);
    assert_eq!(told(&w, since).len(), 0);
}

#[test]
fn after_a_break_a_computer_hears_what_was_used_meanwhile() {
    let (mut w, a, _) = two();
    later(&mut w, 60 * MINUTE);
    w.away(0);
    w.app.desk.go(View::Thing(a));
    w.act();
    w.app.now += 30 * MINUTE;
    w.act();
    w.app.now += 10 * MINUTE;
    let since = w.app.ups.len();
    w.rest();
    assert_eq!(ago(&w, since, a), Some(40 * MINUTE));
}

#[test]
fn what_was_used_is_told_after_the_window_was_closed_too() {
    let (mut w, a, b) = two();
    w.away(0);
    w.app.now += 60 * MINUTE;
    w.app.desk.go(View::Thing(a));
    w.act();
    w.app.now += 5 * MINUTE;
    w.app.close_and_open(&mut w.all);
    w.app.now += 60 * MINUTE;
    let since = w.app.ups.len();
    w.rest();
    // It stands in front again since just now.
    assert_eq!((ago(&w, since, a), ago(&w, since, b)), (Some(0), Some(65 * MINUTE)));
}

#[test]
fn a_clock_that_is_put_back_tells_no_time_to_come() {
    let (mut w, _, b) = two();
    w.app.now -= 24 * 60 * MINUTE;
    let since = w.app.ups.len();
    w.app.desk.somebody_is_here();
    later(&mut w, 2 * MINUTE);
    assert_eq!(ago(&w, since, b), Some(0));
    assert!(told(&w, 0).iter().flat_map(|it| &it.things).all(|it| it.1 >= 0));
}

/// Its computer cannot know of them, and nothing may go where they lie.
#[test]
fn where_words_lie_that_only_this_window_has_is_told() {
    let (mut w, a, b) = two();
    w.app.desk.typed(b, "Short words go to its computer");
    later(&mut w, 2 * MINUTE);
    assert!(told(&w, 0).iter().all(|it| it.only_here.is_empty()));
    w.app.desk.typed(b, &"long ".repeat(LONG / 4));
    w.app.desk.attach(a, vec!["C:/shop/till.png".into()]);
    later(&mut w, 2 * MINUTE);
    let mut both = vec![a, b];
    both.sort_unstable();
    assert_eq!(told(&w, 0).last().unwrap().only_here, both);
    // After a break it hears all of them again, and then that they are gone.
    w.away(0);
    w.act();
    w.app.now += MINUTE;
    let since = w.app.ups.len();
    w.rest();
    assert_eq!(told(&w, since).last().unwrap().only_here, both);
    w.app.desk.typed(b, "");
    later(&mut w, 2 * MINUTE);
    assert_eq!(told(&w, 0).last().unwrap().only_here, [a]);
}

/// It is a session of its own. Nobody closed it, and nobody would find it again.
#[test]
fn a_session_that_was_begun_from_a_page_stays_in_the_list_when_the_page_is_closed() {
    let mut w = World::new(1);
    let (space, at) = (w.all[0].spaces()[0], w.all[0].now);
    let site = Kind::Page { url: "https://shop.example".into(), profile: Profile::Mine };
    let (page, talk) = (ThingId(w.all[0].id()), w.all[0].thread(space, "Prices"));
    w.all[0].put(Thing::new(page, space, site, "Shop".into(), at));
    w.all[0].change(talk, |it| it.from = Some(page));
    w.rest();
    assert!(w.app.desk.threads().contains(&talk));
    w.all[0].change(page, |it| it.settle(true));
    w.rest();
    assert!(w.app.desk.threads().contains(&talk));
}

#[test]
fn each_computer_hears_only_of_its_own_sessions() {
    let mut w = World::new(2);
    let (a, b) = (w.thread(0, "Till"), w.thread(1, "Shop"));
    later(&mut w, 2 * MINUTE);
    assert!(told(&w, 0).iter().all(|it| !(it.things.iter().any(|x| x.0 == a) && it.things.iter().any(|x| x.0 == b))));
    assert!(ago(&w, 0, a).is_some() && ago(&w, 0, b).is_some());
}
