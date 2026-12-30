//! One key goes through what waits for the person and back, and a new tab begins work without being left.
#![allow(clippy::unwrap_used)]

use nova_desk::*;
use nova_model::*;

use crate::sees::World;

const NEXT: &str = "Ctrl+Shift+a";

/// Three sessions. The person writes in the first, and the others asked: the last one before the second.
fn two_wait() -> (World, [ThingId; 3], [AskId; 2]) {
    let mut w = World::new(1);
    let all = ["Checkout", "Terms", "Photos"].map(|name| w.thread(0, name));
    let late = w.asks(0, all[2], "Which one?");
    let soon = w.asks(0, all[1], "Who gets the money back?");
    w.app.desk.go(View::Thing(all[0]));
    w.app.desk.typed(all[0], "and look at the pictu");
    w.act();
    w.rest();
    (w, all, [late, soon])
}

fn answers(w: &mut World, thing: ThingId, ask: AskId) {
    w.app.desk.answer(thing, ask, Answer::Picked(vec![0]));
    w.act();
    w.rest();
}

fn front(w: &World) -> View {
    w.app.desk.front()
}

#[test]
fn one_key_goes_to_the_one_that_waited_longest_and_after_the_last_answer_back() {
    let (mut w, [home, terms, photos], [first, second]) = two_wait();
    assert_eq!(w.app.desk.key_leads(), Some(Leads::On(2)));
    assert_eq!(front(&w), View::Thing(home), "nothing goes by itself");
    w.press(NEXT);
    assert_eq!((front(&w), w.app.desk.key_leads()), (View::Thing(photos), Some(Leads::On(1))));
    answers(&mut w, photos, first);
    assert_eq!((front(&w), w.app.desk.key_leads()), (View::Thing(photos), Some(Leads::On(1))), "nor after an answer");
    w.press(NEXT);
    assert_eq!(front(&w), View::Thing(terms));
    answers(&mut w, terms, second);
    assert_eq!(w.app.desk.key_leads(), Some(Leads::Back("Checkout".into())));
    w.press(NEXT);
    assert_eq!((front(&w), w.app.desk.key_leads()), (View::Thing(home), None));
    assert_eq!(w.app.desk.paper(home).text, "and look at the pictu");
    w.press(NEXT);
    assert_eq!(front(&w), View::Thing(home), "nobody waits");
}

/// Whoever looks and answers nothing sees each of them once and is back.
#[test]
fn without_an_answer_the_key_goes_through_all_and_back_as_well() {
    let (mut w, [home, terms, photos], _) = two_wait();
    let went = [(); 4].map(|()| {
        w.press(NEXT);
        front(&w)
    });
    assert_eq!(went, [photos, terms, home, photos].map(View::Thing));
}

/// Whoever goes elsewhere by hand begins there.
#[test]
fn it_leads_back_to_where_the_key_was_pressed_and_not_to_where_one_was_long_ago() {
    let (mut w, [home, terms, photos], _) = two_wait();
    let other = w.thread(0, "Other");
    w.rest();
    w.press(NEXT);
    w.app.desk.go(View::Thing(other));
    w.act();
    assert_eq!(w.app.desk.key_leads(), Some(Leads::On(2)));
    let went = [(); 3].map(|()| {
        w.press(NEXT);
        front(&w)
    });
    assert_eq!(went, [photos, terms, other].map(View::Thing));
    assert_ne!(home, other);
}

/// The one where one stands asks as well: it is where the key leads back to, and is not counted.
#[test]
fn one_that_asks_itself_is_the_way_back() {
    let (mut w, [home, _, photos], _) = two_wait();
    w.asks(0, home, "This too?");
    w.rest();
    assert_eq!(w.app.desk.key_leads(), Some(Leads::On(2)));
    let went = [(); 3].map(|()| {
        w.press(NEXT);
        front(&w)
    });
    assert_eq!((went[0], went[2]), (View::Thing(photos), View::Thing(home)));
}

#[test]
fn it_leads_back_into_a_new_tab_with_half_a_sentence_and_into_the_inbox() {
    let (mut w, [.., photos], _) = two_wait();
    let new = w.app.desk.new_tab(Strip::Agent);
    w.app.desk.typed(new, "Close the bo");
    w.act();
    for home in [View::New(new), View::Control] {
        w.app.desk.go(home);
        w.act();
        let went = [(); 3].map(|()| {
            w.press(NEXT);
            front(&w)
        });
        assert_eq!((went[0], went[2]), (View::Thing(photos), home));
    }
    assert_eq!(w.app.desk.paper(new).text, "Close the bo");
}

/// What it would go back to is gone: then it goes on among those that wait, or does nothing.
#[test]
fn a_way_back_that_is_gone_is_none() {
    let (mut w, [home, terms, photos], [first, _]) = two_wait();
    w.press(NEXT);
    w.all[0].delete(home);
    w.rest();
    answers(&mut w, photos, first);
    w.press(NEXT);
    assert_eq!((front(&w), w.app.desk.key_leads()), (View::Thing(terms), None));
    w.press(NEXT);
    assert_eq!(front(&w), View::Thing(terms));
}

/// A new tab in the project of the books, with words in it.
fn new_tab(w: &mut World) -> ThingId {
    let new = w.app.desk.new_tab(Strip::Agent);
    let books = w.all[0].space("Books");
    w.rest();
    w.app.desk.choose_project(new, books);
    w.app.desk.typed(new, "Fix the receipt");
    w.act();
    new
}

#[test]
fn work_begins_behind_a_new_tab_that_stays_empty_with_its_project() {
    let mut w = World::new(1);
    w.rest();
    let first = new_tab(&mut w);
    let (tabs, model) = (w.app.desk.tabs().len(), w.app.desk.paper(first).model.to_owned());
    let mut new = first;
    let mut begun = vec![];
    for says in ["Fix the receipt", "New photos for the site"] {
        w.app.desk.typed(new, says);
        w.app.desk.begins_behind(new, true);
        w.app.desk.send(new, None);
        begun.push(new);
        let View::New(next) = front(&w) else { panic!("{:?}", front(&w)) };
        new = next;
        w.act();
        w.rest();
        let paper = w.app.desk.paper(new);
        assert_eq!((paper.text, paper.project, &*paper.model), ("", Some("Books"), &*model));
    }
    assert_eq!(w.app.desk.tabs().len(), tabs);
    let there = w.app.desk.threads();
    assert!(begun.iter().all(|it| there.contains(it)), "{begun:?} in {there:?}");
    let said = |id: &ThingId| {
        w.all[0].file.items[id]
            .iter()
            .find_map(|it| if let Body::Said(it) = &it.body { Some(it.text.clone()) } else { None })
    };
    assert_eq!(begun.iter().filter_map(said).collect::<Vec<_>>(), ["Fix the receipt", "New photos for the site"]);
}

/// Enter alone, also right after one that began behind.
#[test]
fn without_the_key_the_new_tab_is_its_session() {
    let mut w = World::new(1);
    w.rest();
    let new = new_tab(&mut w);
    w.app.desk.begins_behind(new, true);
    w.app.desk.begins_behind(new, false);
    w.app.desk.send(new, None);
    w.act();
    w.rest();
    assert_eq!(front(&w), View::Thing(new));
}

/// Nothing says that it is on its way to a computer that is away but its own tab.
#[test]
fn what_a_computer_that_is_away_has_not_heard_of_keeps_its_tab() {
    let mut w = World::new(1);
    w.rest();
    let new = new_tab(&mut w);
    w.away(0);
    w.app.desk.begins_behind(new, true);
    w.app.desk.send(new, None);
    w.act();
    assert_eq!(front(&w), View::Thing(new));
}
