//! A question that the person put aside waits, and nobody hears of it. What was ticked in it stays, also on the disk.
#![allow(clippy::unwrap_used)]

use nova_desk::*;
use nova_model::*;

use crate::sees::World;

const CARD: &str = "```ask\ntitle Before I begin\nWhich boxes? | any of Small, *Family\nOrder until | a day\n```";

fn session() -> (World, ThingId) {
    let mut w = World::new(1);
    let t = w.thread(0, "Uploads");
    w.app.desk.go(View::Thing(t));
    w.rest();
    (w, t)
}

fn asked(w: &mut World, t: ThingId, text: &str) -> AtBox {
    let id = w.asks(0, t, text);
    w.rest();
    AtBox::Asks(id)
}

fn adds(w: &mut World, t: ThingId, body: Body) -> ItemId {
    let id = w.all[0].add(t, body);
    w.rest();
    id
}

fn wrote(text: &str) -> Body {
    Body::Words { text: text.into(), done: true }
}

fn said(w: &mut World, t: ThingId, text: &str) {
    w.app.desk.typed(t, text);
    w.app.desk.send(t, None);
    w.act();
    w.rest();
}

/// Its agent waits on, its session still needs the person, and no computer is told a word.
#[test]
fn put_aside_it_still_waits_and_nobody_hears_of_it() {
    let (mut w, t) = session();
    let one = asked(&mut w, t, "Keep the old page?");
    w.app.ups.clear();
    w.app.desk.puts_aside(t, &[one], true);
    w.act();
    w.rest();
    assert!(w.app.desk.is_put_aside(t, one));
    assert!(!w.app.ups.iter().any(|up| matches!(up, Up::Do(..))), "{:?}", w.app.ups);
    assert_eq!(w.app.desk.questions(t).len(), 1);
    assert_eq!(w.app.desk.thing(t).unwrap().mark, Mark::Asks);
    assert!(w.app.desk.needs().contains(&Need::Asks(t)), "the list says that it needs somebody");
    w.app.desk.puts_aside(t, &[one], false);
    assert!(!w.app.desk.is_put_aside(t, one));
}

/// Nobody has seen the next one yet.
#[test]
fn one_that_comes_later_is_not_put_aside_with_it() {
    let (mut w, t) = session();
    let one = asked(&mut w, t, "Keep the old page?");
    w.app.desk.puts_aside(t, &[one], true);
    let two = asked(&mut w, t, "And the pictures?");
    assert_eq!([one, two].map(|it| w.app.desk.is_put_aside(t, it)), [true, false]);
}

#[test]
fn what_was_ticked_stays_on_the_disk_with_it_until_it_is_answered() {
    let (mut w, t) = session();
    let one = asked(&mut w, t, "Which pages?");
    let AtBox::Asks(id) = one else { unreachable!() };
    w.app.desk.ticks(t, id, vec![1]);
    w.app.desk.puts_aside(t, &[one], true);
    let is = |w: &World| (w.app.desk.is_put_aside(t, one), w.app.desk.ticked(t, id));
    assert_eq!(is(&w), (true, vec![1]));
    w.app.close_and_open(&mut w.all);
    w.app.desk.go(View::Thing(t));
    w.rest();
    assert_eq!(is(&w), (true, vec![1]), "after a new start");
    w.app.desk.puts_aside(t, &[one], false);
    assert_eq!(is(&w), (false, vec![1]), "opened again");
    w.app.desk.puts_aside(t, &[one], true);
    w.app.desk.answer(t, id, Answer::Picked(vec![1]));
    w.act();
    w.rest();
    assert_eq!(is(&w), (false, vec![]), "it is over");
    assert_eq!(w.app.desk.in_cards(t, ItemId(id.0)).count(), 0);
}

/// One question stands on a card only because something was filled in on that card.
#[test]
fn one_question_that_was_put_aside_is_no_card_of_several() {
    let (mut w, t) = session();
    let one = asked(&mut w, t, "Keep the old page?");
    w.app.desk.puts_aside(t, &[one], true);
    assert!(w.app.desk.several(t).is_empty());
    asked(&mut w, t, "And the pictures?");
    assert_eq!(w.app.desk.several(t).len(), 2);
}

/// The card of an answer whose agent went on: with the next message it went, and put aside it waits.
#[test]
fn a_card_that_was_put_aside_waits_also_behind_the_next_message() {
    for aside in [false, true] {
        let (mut w, t) = session();
        said(&mut w, t, "Sell the boxes.");
        let item = adds(&mut w, t, wrote(CARD));
        let card = AtBox::Card(item, 0);
        assert_eq!(w.app.desk.loose(t), None, "as the last word it is in sight");
        w.app.desk.puts_aside(t, &[card], aside);
        adds(&mut w, t, wrote("The page is there."));
        said(&mut w, t, "And the prices?");
        adds(&mut w, t, wrote("They are there too."));
        let is = w.app.desk.loose(t).map(|it| (it.0, it.1));
        assert_eq!(is, aside.then_some((item, 0)), "{aside}");
        w.app.desk.puts_aside(t, &[card], false);
        let is = w.app.desk.loose(t).map(|it| (it.0, it.1));
        assert_eq!(is, aside.then_some((item, 0)), "opened it stays where one opened it");
        said(&mut w, t, "Never mind.");
        assert_eq!(w.app.desk.loose(t), None, "{aside}: who writes on past an open one is done with it");
    }
}

#[test]
fn an_answered_card_waits_no_more() {
    let (mut w, t) = session();
    let item = adds(&mut w, t, wrote(CARD));
    w.app.desk.puts_aside(t, &[AtBox::Card(item, 0)], true);
    said(&mut w, t, "And the prices?");
    assert!(w.app.desk.loose(t).is_some());
    w.app.desk.say_back(t, "Before I begin\nWhich boxes? | Small | changed\nOrder until | | left open", vec![]);
    w.act();
    w.rest();
    assert_eq!(w.app.desk.loose(t), None);
}

/// Its agent asks the same once more, in other words or with more in it: the older one is over, also when the person writes past
/// the newer one. What is about something else waits on.
#[test]
fn a_card_that_was_put_aside_goes_when_its_agent_asks_the_same_anew() {
    const ANEW: &str = "```ask\ntitle Before I begin\nWhich boxes do you want? | any of Small, *Large\n```";
    const SAME: &str = "```ask\ntitle One more time\nWhich boxes? | any of Small, *Family\nOrder until | a day\n```";
    const OTHER: &str = "```ask\ntitle The pictures\nWho takes them? | *You, A friend\n```";
    for (newer, waits) in [(ANEW, false), (SAME, false), (OTHER, true)] {
        let (mut w, t) = session();
        let item = adds(&mut w, t, wrote(CARD));
        w.app.desk.puts_aside(t, &[AtBox::Card(item, 0)], true);
        said(&mut w, t, "And the prices?");
        adds(&mut w, t, wrote(newer));
        said(&mut w, t, "Later.");
        assert_eq!(w.app.desk.loose(t).map(|it| it.0), waits.then_some(item), "{newer}");
    }
}

/// Who settles a session is done with what it asked.
#[test]
fn in_a_settled_session_no_card_waits() {
    let (mut w, t) = session();
    let item = adds(&mut w, t, wrote(CARD));
    w.app.desk.puts_aside(t, &[AtBox::Card(item, 0)], true);
    said(&mut w, t, "And the prices?");
    assert!(w.app.desk.loose(t).is_some());
    w.app.desk.settle(t, true);
    w.act();
    w.rest();
    assert!(w.app.desk.thing(t).unwrap().settled);
    assert_eq!(w.app.desk.loose(t), None);
}
