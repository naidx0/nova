//! Somebody comes back to a page that fell asleep. That it says so is one thing, that it does what they want is another.

use std::time::Duration;

use nova_pages::*;

use crate::world::{Room, World};

const AT: (i32, i32) = (300, 300);

/// How often the page said this to its site.
fn said(w: &World, what: &str) -> usize {
    w.site.asked().iter().filter(|it| it.contains(what)).count()
}

fn sleeps(w: &World, page: PageId) {
    w.until_within(Duration::from_secs(45), "its sleep", || w.heard(page, |n| *n == News::Asleep(true)));
    // What it sent before is heard, and nothing comes any more.
    w.wait(Duration::from_secs(1));
    let drew = said(w, "/drew");
    w.wait(Duration::from_secs(1));
    assert_eq!(said(w, "/drew"), drew, "it runs on");
}

/// Does this once, and the page does `what` and draws from then on.
fn answers(w: &World, what: &str, does: impl FnOnce()) {
    let (did, drew) = (said(w, what), said(w, "/drew"));
    does();
    w.until_within(Duration::from_secs(5), what, || said(w, what) > did);
    w.until_within(Duration::from_secs(5), "its next pictures", || said(w, "/drew") > drew + 2);
}

fn presses(w: &World, page: PageId) {
    crate::touch(w, page, Does::Down(Button::Left), AT);
    crate::touch(w, page, Does::Up(Button::Left), AT);
}

/// It lies in front in a window that others cover until it sleeps. Then they go away, and the window has not heard of that yet:
/// Windows tells nobody.
fn behind_others(does: impl Fn(&World, PageId), what: &str) {
    let (_data, w) = crate::world();
    let room = Room::new(w.window);
    let page = w.open_as(Profile::Mine, "/lives");
    w.pages.place(page, room.place([0, 0, 700, 500], 1.0, false));
    w.until("its first pictures", || said(&w, "/drew") > 2);
    // As it falls asleep the keyboard goes back to the window, and that is nobody who came back.
    w.pages.keyboard(Some(page));
    w.pages.covered(true);
    sleeps(&w, page);
    answers(&w, what, || does(&w, page));
    assert!(w.heard(page, |n| *n == News::Asleep(false)));
    // The window hears of it too, and that changes nothing.
    w.pages.covered(false);
    answers(&w, "/pressed", || presses(&w, page));
}

#[test]
fn a_page_that_slept_behind_other_windows_answers_the_first_press() {
    behind_others(presses, "/pressed");
}

/// A hand that rests on the wheel moves no pointer.
#[test]
fn a_page_that_slept_behind_other_windows_answers_the_first_turn_of_the_wheel() {
    behind_others(|w, page| crate::touch(w, page, Does::Wheel(-120), AT), "/rolled");
}

/// The pointer went from it to what covers it. That is no hand on it.
#[test]
fn a_page_that_the_pointer_leaves_sleeps_on() {
    let (_data, w) = crate::world();
    let room = Room::new(w.window);
    let page = w.open_as(Profile::Mine, "/lives");
    w.pages.place(page, room.place([0, 0, 700, 500], 1.0, false));
    w.pages.covered(true);
    sleeps(&w, page);
    crate::touch(&w, page, Does::Leave, (0, 0));
    w.wait(Duration::from_secs(1));
    assert!(!w.heard(page, |n| *n == News::Asleep(false)));
}

/// In its tab: left for a moment, for longer than it takes to put it out of sight, and until it sleeps.
#[test]
fn a_page_in_a_tab_that_one_comes_back_to_answers_at_once() {
    let (_data, w) = crate::world();
    w.pages.has_memory(crate::world::roomy);
    let room = Room::new(w.window);
    let place = || room.place([0, 0, 700, 500], 1.0, false);
    let page = w.open_as(Profile::Mine, "/lives");
    w.pages.place(page, place());
    w.until("its first pictures", || said(&w, "/drew") > 2);
    for away in [0, 300, 2_000, 7_000] {
        w.pages.place(page, None);
        if away > 0 {
            w.wait(Duration::from_millis(away));
        }
        w.pages.place(page, place());
        answers(&w, "/pressed", || presses(&w, page));
    }
    w.pages.place(page, None);
    sleeps(&w, page);
    w.pages.place(page, place());
    answers(&w, "/pressed", || presses(&w, page));
    answers(&w, "/rolled", || crate::touch(&w, page, Does::Wheel(-120), AT));
}
